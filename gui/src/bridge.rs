//! Background download/install worker and the event bridge to the GUI.
//!
//! Downloads are run sequentially on a dedicated worker thread. The UI never
//! blocks on filesystem or process work, and it receives typed events instead
//! of scraping the CLI's console output.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use wallpaper_workshop_installer::config::AppConfig;
use wallpaper_workshop_installer::downloader::{
    parse_progress_percent, Credentials, DownloadObserver, DownloadOptions, Downloader,
    OutputSource,
};
use wallpaper_workshop_installer::{installer, local_steam, workshop as workshop_backend};

use regex::Regex;

use crate::errors::{classify_log_line, friendly_anyhow, is_cancelled_error};
use crate::model::{FailureKind, FriendlyError, LogLevel, QueueStatus};

/// One unit of work for the background worker.
pub struct JobRequest {
    pub job_id: u64,
    pub workshop_id: String,
    pub cancel: Arc<AtomicBool>,
    /// Extra lines for DepotDownloaderMod's stdin, used for Steam Guard codes.
    pub stdin_lines: Arc<Mutex<Receiver<String>>>,
}

/// The terminal state of a job.
pub enum JobOutcome {
    Installed { title: String, target: PathBuf },
    Failed { error: FriendlyError },
    Cancelled,
}

/// Events emitted by the worker and consumed by the UI on every frame.
pub enum BridgeEvent {
    Started {
        job_id: u64,
    },
    Phase {
        job_id: u64,
        status: QueueStatus,
        detail: String,
    },
    Progress {
        job_id: u64,
        percent: f32,
    },
    /// Smoothed bytes per second, parsed from the downloader's own counters.
    Transfer {
        job_id: u64,
        bytes_per_second: f64,
    },
    Log {
        level: LogLevel,
        source: String,
        message: String,
    },
    Finished {
        job_id: u64,
        outcome: JobOutcome,
    },
    SteamGuard {
        job_id: u64,
    },
}

/// Handle to the background worker.
pub struct Bridge {
    requests: Option<Sender<JobRequest>>,
    events: Receiver<BridgeEvent>,
    worker: Option<thread::JoinHandle<()>>,
    startup_error: Option<String>,
}

impl Bridge {
    /// `config` is shared with the app so a job starts with the latest saved
    /// settings, even when it was queued before the user edited them.
    ///
    /// `pause` is checked between jobs: a running download always finishes.
    pub fn new(
        context: egui::Context,
        config: Arc<Mutex<Option<AppConfig>>>,
        pause: Arc<AtomicBool>,
    ) -> Self {
        let (request_sender, request_receiver) = channel();
        let (event_sender, event_receiver) = channel();

        // One dedicated thread runs jobs in order; std channels are unbounded.
        let spawn_result = thread::Builder::new()
            .name("wallpaper-installer-worker".to_string())
            .spawn(move || worker_loop(request_receiver, event_sender, context, config, pause));

        match spawn_result {
            Ok(worker) => Self {
                requests: Some(request_sender),
                events: event_receiver,
                worker: Some(worker),
                startup_error: None,
            },
            Err(error) => Self {
                requests: None,
                events: event_receiver,
                worker: None,
                startup_error: Some(format!(
                    "Could not start the background worker: {error}. Restart the GUI and try \
                     again."
                )),
            },
        }
    }

    pub fn startup_error(&self) -> Option<&str> {
        self.startup_error.as_deref()
    }

    pub fn submit(&self, request: JobRequest) -> Result<(), String> {
        if let Some(error) = &self.startup_error {
            return Err(error.clone());
        }

        match &self.requests {
            Some(sender) => sender.send(request).map_err(|_| {
                "The background worker has stopped. Restart the GUI and try again.".to_string()
            }),
            None => Err(
                "The background worker is unavailable. Restart the GUI and try again.".to_string(),
            ),
        }
    }

    pub fn try_recv(&mut self) -> Option<BridgeEvent> {
        self.events.try_recv().ok()
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        // Dropping the request sender asks the worker to finish after the
        // current item. The join handle is intentionally detached so closing
        // the window cannot hang on an in-flight download; the app cancels all
        // active tokens before shutdown.
        self.requests.take();
        self.worker.take();
    }
}

fn worker_loop(
    requests: Receiver<JobRequest>,
    events: Sender<BridgeEvent>,
    context: egui::Context,
    config: Arc<Mutex<Option<AppConfig>>>,
    pause: Arc<AtomicBool>,
) {
    while let Ok(job) = requests.recv() {
        let job_id = job.job_id;

        while pause.load(Ordering::Relaxed) && !job.cancel.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(100));
        }

        if job.cancel.load(Ordering::Relaxed) {
            emit(
                &events,
                &context,
                BridgeEvent::Finished {
                    job_id,
                    outcome: JobOutcome::Cancelled,
                },
            );
            continue;
        }

        let config = match config.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        let Some(config) = config else {
            emit(
                &events,
                &context,
                BridgeEvent::Finished {
                    job_id,
                    outcome: JobOutcome::Failed {
                        error: FriendlyError::new(
                            FailureKind::Settings,
                            "Check your settings",
                            "The configuration is not valid. Set both paths in Settings.",
                            Some("Open Settings and fix the highlighted fields.".to_string()),
                        ),
                    },
                },
            );
            continue;
        };

        run_job(job, &config, &events, &context);
    }
}

fn run_job(
    job: JobRequest,
    config: &AppConfig,
    events: &Sender<BridgeEvent>,
    context: &egui::Context,
) {
    let job_id = job.job_id;
    let outcome = execute_job(&job, config, events, context);
    emit(events, context, BridgeEvent::Finished { job_id, outcome });
}

fn execute_job(
    job: &JobRequest,
    config: &AppConfig,
    events: &Sender<BridgeEvent>,
    context: &egui::Context,
) -> JobOutcome {
    let workshop_id = job.workshop_id.as_str();

    emit(events, context, BridgeEvent::Started { job_id: job.job_id });

    if job.cancel.load(Ordering::Relaxed) {
        return JobOutcome::Cancelled;
    }

    if let Err(error) = workshop_backend::validate_id(workshop_id) {
        return JobOutcome::Failed {
            error: friendly_anyhow(&error),
        };
    }

    emit_phase(
        events,
        context,
        job.job_id,
        QueueStatus::Preparing,
        "Checking configuration",
    );
    log(
        events,
        context,
        LogLevel::Info,
        "App",
        format!("Preparing workshop item #{workshop_id}"),
    );

    if let Err(error) = config.validate() {
        return JobOutcome::Failed {
            error: friendly_anyhow(&error),
        };
    }

    let credentials = match Credentials::new(config.username.clone(), config.password.clone()) {
        Ok(credentials) => credentials,
        Err(error) => {
            return JobOutcome::Failed {
                error: FriendlyError::new(
                    FailureKind::Settings,
                    "Check your Steam credentials",
                    format!("{error:#}"),
                    Some("Open Settings and add a username before a password.".to_string()),
                ),
            };
        }
    };

    let staging = match wallpaper_workshop_installer::downloader::staging_path(workshop_id) {
        Ok(path) => path,
        Err(error) => {
            return JobOutcome::Failed {
                error: friendly_anyhow(&error),
            };
        }
    };

    if staging.exists() {
        if let Err(error) = fs::remove_dir_all(&staging) {
            log(
                events,
                context,
                LogLevel::Warning,
                "App",
                format!(
                    "Could not clear the previous staging folder `{}`: {error}",
                    staging.display()
                ),
            );
        }
    }

    emit_phase(
        events,
        context,
        job.job_id,
        QueueStatus::Downloading,
        "Downloading from Steam",
    );
    log(
        events,
        context,
        LogLevel::Accent,
        "App",
        format!("Starting DepotDownloaderMod for workshop item #{workshop_id}"),
    );

    let observer: Arc<dyn DownloadObserver> = Arc::new(EventObserver::new(
        job.job_id,
        events.clone(),
        context.clone(),
    ));
    let downloader = Downloader::new(
        config.depot_downloader_path.clone(),
        local_steam::local_owner_note(&config.myprojects_path),
    );
    let options = DownloadOptions {
        interactive_stdin: false,
        echo_output: false,
        observer: Some(observer),
        cancel: Some(Arc::clone(&job.cancel)),
        stdin_lines: Some(Arc::clone(&job.stdin_lines)),
    };

    if let Err(error) =
        downloader.download_with_options(workshop_id, &staging, &credentials, &options)
    {
        cleanup_staging(&staging, events, context, job.job_id);
        if is_cancelled_error(&error) {
            return JobOutcome::Cancelled;
        }
        return JobOutcome::Failed {
            error: friendly_anyhow(&error),
        };
    }

    if job.cancel.load(Ordering::Relaxed) {
        cleanup_staging(&staging, events, context, job.job_id);
        return JobOutcome::Cancelled;
    }

    emit_phase(
        events,
        context,
        job.job_id,
        QueueStatus::Inspecting,
        "Reading project metadata",
    );
    log(
        events,
        context,
        LogLevel::Info,
        "App",
        "Download complete; reading project.json",
    );

    let project_json = match installer::find_project_json(&staging, workshop_id) {
        Ok(path) => path,
        Err(error) => {
            cleanup_staging(&staging, events, context, job.job_id);
            return JobOutcome::Failed {
                error: friendly_anyhow(&error),
            };
        }
    };

    let title = match installer::read_title(&project_json) {
        Ok(Some(title)) if !title.trim().is_empty() => title,
        Ok(_) => installer::fallback_title(workshop_id),
        Err(error) => {
            log(
                events,
                context,
                LogLevel::Warning,
                "App",
                format!("Could not read the wallpaper title; using a fallback name: {error:#}"),
            );
            installer::fallback_title(workshop_id)
        }
    };

    let project_directory = match project_json.parent() {
        Some(directory) => directory,
        None => {
            cleanup_staging(&staging, events, context, job.job_id);
            return JobOutcome::Failed {
                error: FriendlyError::new(
                    FailureKind::InvalidItem,
                    "Invalid project layout",
                    format!(
                        "`{}` does not have a parent folder.",
                        project_json.display()
                    ),
                    None,
                ),
            };
        }
    };

    let target = installer::install_target(&config.myprojects_path, &title, workshop_id);

    if target.exists() {
        log(
            events,
            context,
            LogLevel::Warning,
            "App",
            format!(
                "Replacing the existing installation at `{}`",
                target.display()
            ),
        );
    }

    if job.cancel.load(Ordering::Relaxed) {
        cleanup_staging(&staging, events, context, job.job_id);
        return JobOutcome::Cancelled;
    }

    emit_phase(
        events,
        context,
        job.job_id,
        QueueStatus::Installing,
        "Installing into myprojects",
    );
    log(
        events,
        context,
        LogLevel::Info,
        "App",
        format!("Installing `{title}` to `{}`", target.display()),
    );

    if let Err(error) = installer::install(project_directory, &target) {
        cleanup_staging(&staging, events, context, job.job_id);
        return JobOutcome::Failed {
            error: friendly_anyhow(&error),
        };
    }

    cleanup_staging(&staging, events, context, job.job_id);

    log(
        events,
        context,
        LogLevel::Success,
        "App",
        format!("Installed `{title}` to `{}`", target.display()),
    );

    JobOutcome::Installed { title, target }
}

fn cleanup_staging(
    staging: &std::path::Path,
    events: &Sender<BridgeEvent>,
    context: &egui::Context,
    job_id: u64,
) {
    if let Err(error) = installer::cleanup_staging_directory(staging) {
        log(
            events,
            context,
            LogLevel::Warning,
            "App",
            format!(
                "Could not remove the staging folder for job {job_id}: {error} \
                 (it is safe to delete `{}` manually)",
                staging.display()
            ),
        );
    }
}

fn emit_phase(
    events: &Sender<BridgeEvent>,
    context: &egui::Context,
    job_id: u64,
    status: QueueStatus,
    detail: impl Into<String>,
) {
    emit(
        events,
        context,
        BridgeEvent::Phase {
            job_id,
            status,
            detail: detail.into(),
        },
    );
}

fn log(
    events: &Sender<BridgeEvent>,
    context: &egui::Context,
    level: LogLevel,
    source: impl Into<String>,
    message: impl Into<String>,
) {
    emit(
        events,
        context,
        BridgeEvent::Log {
            level,
            source: source.into(),
            message: message.into(),
        },
    );
}

fn emit(events: &Sender<BridgeEvent>, context: &egui::Context, event: BridgeEvent) {
    let _ = events.send(event);
    context.request_repaint();
}

/// Forwards downloader output and progress into the UI event channel.
struct EventObserver {
    job_id: u64,
    events: Sender<BridgeEvent>,
    context: egui::Context,
    last_progress_bucket: AtomicU32,
    last_bytes: Mutex<Option<(Instant, u64)>>,
}

impl EventObserver {
    fn new(job_id: u64, events: Sender<BridgeEvent>, context: egui::Context) -> Self {
        Self {
            job_id,
            events,
            context,
            last_progress_bucket: AtomicU32::new(u32::MAX),
            last_bytes: Mutex::new(None),
        }
    }

    /// Turns the downloader's byte counter into a smoothed rate. Only positive
    /// deltas over at least 400 ms are used, which ignores rewrites of the same
    /// progress line.
    fn observe_transfer(&self, line: &str) {
        let Some(bytes) = parse_transfer_bytes(line) else {
            return;
        };

        let now = Instant::now();
        let mut last = self
            .last_bytes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        match *last {
            None => *last = Some((now, bytes)),
            Some((at, previous)) => {
                let elapsed = now.duration_since(at).as_secs_f64();
                if elapsed < 0.4 {
                    return;
                }
                let delta = bytes.saturating_sub(previous);
                *last = Some((now, bytes));
                if delta == 0 {
                    return;
                }
                let _ = self.events.send(BridgeEvent::Transfer {
                    job_id: self.job_id,
                    bytes_per_second: delta as f64 / elapsed,
                });
                self.context.request_repaint();
            }
        }
    }
}

impl DownloadObserver for EventObserver {
    fn on_output(&self, line: &str, source: OutputSource) {
        self.observe_transfer(line);

        let source_name = match source {
            OutputSource::Stdout => "Downloader",
            OutputSource::Stderr => "Downloader stderr",
        };

        if let Some(percent) = parse_progress_percent(line) {
            // DepotDownloaderMod rewrites its progress line frequently. Keep
            // the log useful by recording only whole-percent changes, while
            // still forwarding every progress update to the queue card.
            let bucket = (percent * 100.0).round().clamp(0.0, 100.0) as u32;
            let previous = self.last_progress_bucket.swap(bucket, Ordering::Relaxed);
            if previous == bucket {
                return;
            }
        }

        let level = classify_log_line(line);
        let _ = self.events.send(BridgeEvent::Log {
            level,
            source: source_name.to_string(),
            message: line.to_string(),
        });
        self.context.request_repaint();
    }

    fn on_progress(&self, percent: f32) {
        let _ = self.events.send(BridgeEvent::Progress {
            job_id: self.job_id,
            percent: percent.clamp(0.0, 1.0),
        });
        self.context.request_repaint();
    }

    fn on_steam_guard(&self) {
        let _ = self.events.send(BridgeEvent::SteamGuard {
            job_id: self.job_id,
        });
        self.context.request_repaint();
    }
}

/// Reads a `transferred / total` pair with optional units. DepotDownloaderMod
/// has used both `12.3 MB / 500 MB` and plain byte counts across versions, so
/// the unit is optional on the left side and inherited from the right.
fn parse_transfer_bytes(line: &str) -> Option<u64> {
    static PAIR: OnceLock<Regex> = OnceLock::new();
    let pair = PAIR.get_or_init(|| {
        Regex::new(
            r"(?i)(\d+(?:\.\d+)?)\s*(bytes?|[kmgt]i?b)?\s*/\s*(\d+(?:\.\d+)?)\s*(bytes?|[kmgt]i?b)\b",
        )
        .expect("the built-in transfer regex is valid")
    });

    let captures = pair.captures(line)?;
    let value = captures.get(1)?.as_str().parse::<f64>().ok()?;
    let unit = captures.get(2).or_else(|| captures.get(4))?.as_str();
    let multiplier = unit_multiplier(unit)?;
    let bytes = value * multiplier;
    if !bytes.is_finite() || bytes < 0.0 {
        return None;
    }
    Some(bytes.round() as u64)
}

fn unit_multiplier(unit: &str) -> Option<f64> {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    match unit.to_ascii_lowercase().as_str() {
        "b" | "byte" | "bytes" => Some(1.0),
        "kb" | "kib" => Some(KB),
        "mb" | "mib" => Some(MB),
        "gb" | "gib" => Some(GB),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_transferred_bytes_from_common_lines() {
        assert_eq!(parse_transfer_bytes("12.5 MB / 500 MB"), Some(13_107_200));
        assert_eq!(
            parse_transfer_bytes("1234567 / 7654321 bytes"),
            Some(1_234_567)
        );
        assert_eq!(
            parse_transfer_bytes("Progress: 42.00% 1.5 GiB / 3 GiB"),
            Some(1_610_612_736)
        );
    }

    #[test]
    fn ignores_percent_only_lines() {
        assert_eq!(parse_transfer_bytes("Downloading 42.00%"), None);
        assert_eq!(parse_transfer_bytes("Steam Guard code required"), None);
    }
}
