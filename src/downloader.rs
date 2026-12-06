//! Launching DepotDownloaderMod, streaming its output, and reporting typed
//! progress and failure information to the CLI and GUI.

use std::fs;
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime};

use anyhow::{bail, Context, Result};
use colored::Colorize;
use regex::Regex;

use crate::workshop;

/// Where a line of downloader output came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputSource {
    Stdout,
    Stderr,
}

/// Receives live downloader output and progress.
///
/// Observers must be thread-safe because stdout and stderr are pumped by two
/// threads. A GUI bridge typically forwards these events into a channel; the
/// CLI lets the downloader print directly instead.
pub trait DownloadObserver: Send + Sync {
    /// Called once per complete output line. Progress-only lines are also
    /// delivered here, so callers may choose to filter them.
    fn on_output(&self, line: &str, source: OutputSource);

    /// Called when a `NN.NN%` progress marker is found in the output.
    fn on_progress(&self, _percent: f32) {}

    /// Called when Steam asks for a code that has to be typed on stdin.
    fn on_steam_guard(&self) {}
}

/// Options for one download.
#[derive(Clone)]
pub struct DownloadOptions {
    /// Inherit stdin so the CLI can answer DepotDownloader's password and
    /// Steam Guard prompts. The GUI disables this and pipes the password and
    /// code lines through `stdin_lines` instead.
    pub interactive_stdin: bool,
    /// Echo lines to the process console. The CLI wants this; the GUI does not.
    pub echo_output: bool,
    /// Optional live output/progress observer.
    pub observer: Option<Arc<dyn DownloadObserver>>,
    /// Optional cooperative cancellation flag. Setting it to `true` stops the
    /// child process, usually within a few dozen milliseconds.
    pub cancel: Option<Arc<AtomicBool>>,
    /// Extra lines for the child's stdin, used for Steam Guard codes. When set
    /// and stdin is non-interactive, the pipe stays open until the sender drops.
    pub stdin_lines: Option<Arc<Mutex<Receiver<String>>>>,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            interactive_stdin: true,
            echo_output: true,
            observer: None,
            cancel: None,
            stdin_lines: None,
        }
    }
}

/// Typed failures the GUI can map to friendly messages without parsing text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    /// The user requested cancellation.
    Cancelled,
    /// Steam denied the app's depot key, which normally means the account does
    /// not own Wallpaper Engine (or family sharing is being used).
    AccessDenied(String),
    /// Steam rejected the account login or Steam Guard could not be completed.
    Authentication(String),
    /// DepotDownloaderMod finished with a non-zero exit status.
    ProcessFailed(String),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(formatter, "Download cancelled."),
            Self::AccessDenied(message)
            | Self::Authentication(message)
            | Self::ProcessFailed(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for DownloadError {}

/// DepotDownloaderMod executable and the settings needed to run it.
#[derive(Debug, Clone)]
pub struct Downloader {
    executable: PathBuf,
    /// Optional diagnostic about which local Steam account owns Wallpaper
    /// Engine, included when Steam denies a depot key.
    local_owner_note: Option<String>,
}

/// Optional Steam credentials. Both values are `None` for an anonymous login.
#[derive(Debug, Clone, Default)]
pub struct Credentials {
    pub username: Option<String>,
    pub password: Option<String>,
}

impl Credentials {
    /// Normalizes blank values and rejects a password without a username.
    pub fn new(username: Option<String>, password: Option<String>) -> Result<Self> {
        let username = username.and_then(|value| {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        });
        // Passwords may legitimately contain leading or trailing spaces, so
        // only a completely empty value is discarded.
        let password = password.filter(|value| !value.is_empty());

        if password.is_some() && username.is_none() {
            bail!(
                "a Steam password was provided without a username.\n\
                 Pass `--username <NAME>` too, or set `username` in config.toml."
            );
        }

        Ok(Self { username, password })
    }
}

impl Downloader {
    pub fn new(executable: PathBuf, local_owner_note: Option<String>) -> Self {
        Self {
            executable,
            local_owner_note,
        }
    }

    /// Downloads one published workshop file into `staging`.
    ///
    /// stdout and stderr are pumped by dedicated threads so long downloads
    /// cannot fill a pipe buffer and deadlock the child process. Cancellation is
    /// cooperative: the child is killed when the optional flag becomes `true`.
    pub fn download_with_options(
        &self,
        workshop_id: &str,
        staging: &Path,
        credentials: &Credentials,
        options: &DownloadOptions,
    ) -> Result<()> {
        workshop::validate_id(workshop_id)?;

        if cancel_requested(&options.cancel) {
            return Err(DownloadError::Cancelled.into());
        }

        fs::create_dir_all(staging).with_context(|| {
            format!(
                "could not create the staging directory `{}`",
                staging.display()
            )
        })?;

        // A configured password is always fed through stdin instead of the
        // command line, where any local process can read it from the child's
        // arguments. Steam Guard codes use the same pipe.
        //
        // A Steam Guard code only makes sense after the password line. With no
        // password the downloader would read the code as the password, so the
        // pipe stays closed and the login fails fast instead.
        let stdin_piped = credentials.password.is_some();

        let mut command = Command::new(&self.executable);
        command
            .arg("-app")
            .arg(crate::APP_ID.to_string())
            .arg("-pubfile")
            .arg(workshop_id)
            .arg("-dir")
            .arg(staging)
            .stdin(if stdin_piped {
                Stdio::piped()
            } else if options.interactive_stdin {
                Stdio::inherit()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        if !options.interactive_stdin {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        if let Some(username) = &credentials.username {
            command.arg("-username").arg(username);
        }

        // Run from DepotDownloaderMod's own directory so its .NET dependencies
        // resolve correctly even when the program is started elsewhere.
        if let Some(directory) = self.executable.parent() {
            if !directory.as_os_str().is_empty() {
                command.current_dir(directory);
            }
        }

        let mut child = command.spawn().with_context(|| {
            format!(
                "failed to launch DepotDownloaderMod at `{}`.\n\
                 Check `depot_downloader_path` in config.toml.",
                self.executable.display()
            )
        })?;

        if stdin_piped {
            if let Some(mut stdin) = child.stdin.take() {
                let password = credentials.password.clone();
                let lines = options.stdin_lines.clone();
                let interactive = options.interactive_stdin;
                thread::spawn(move || {
                    if let Some(password) = password {
                        let _ = stdin.write_all(password.as_bytes());
                        let _ = stdin.write_all(b"\n");
                    }

                    // The CLI still needs to answer Steam Guard prompts typed
                    // by the user, so forward this process's stdin lines.
                    if interactive {
                        let mut input = String::new();
                        loop {
                            input.clear();
                            match io::stdin().read_line(&mut input) {
                                Ok(0) | Err(_) => break,
                                Ok(_) => {}
                            }
                            if stdin.write_all(input.as_bytes()).is_err() {
                                break;
                            }
                        }
                        return;
                    }

                    let Some(lines) = lines else {
                        return;
                    };
                    loop {
                        let line = match lines.lock() {
                            Ok(guard) => guard.recv(),
                            Err(poisoned) => poisoned.into_inner().recv(),
                        };
                        let Ok(line) = line else {
                            break;
                        };
                        if stdin.write_all(line.as_bytes()).is_err()
                            || stdin.write_all(b"\n").is_err()
                        {
                            break;
                        }
                    }
                });
            }
        }

        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                stop_child(&mut child);
                bail!("could not capture DepotDownloaderMod stdout");
            }
        };
        let stderr = match child.stderr.take() {
            Some(stderr) => stderr,
            None => {
                stop_child(&mut child);
                bail!("could not capture DepotDownloaderMod stderr");
            }
        };

        let signals = Arc::new(SteamSignals::default());

        let stdout_thread = {
            let signals = Arc::clone(&signals);
            let observer = options.observer.clone();
            let echo_output = options.echo_output;
            thread::spawn(move || {
                let _ = pump_output(
                    stdout,
                    OutputSource::Stdout,
                    &signals,
                    observer.as_deref(),
                    echo_output,
                );
            })
        };
        let stderr_thread = {
            let signals = Arc::clone(&signals);
            let observer = options.observer.clone();
            let echo_output = options.echo_output;
            thread::spawn(move || {
                let _ = pump_output(
                    stderr,
                    OutputSource::Stderr,
                    &signals,
                    observer.as_deref(),
                    echo_output,
                );
            })
        };

        let status = loop {
            if cancel_requested(&options.cancel) {
                stop_child(&mut child);
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(DownloadError::Cancelled.into());
            }

            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => thread::sleep(Duration::from_millis(80)),
                Err(error) => {
                    stop_child(&mut child);
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(error)
                        .context("failed while waiting for DepotDownloaderMod to finish");
                }
            }
        };

        // The reader threads end when the child closes its pipes; this normally
        // happens before wait() returns, but joining makes the ordering explicit.
        let _ = stdout_thread.join();
        let _ = stderr_thread.join();

        if cancel_requested(&options.cancel) {
            return Err(DownloadError::Cancelled.into());
        }

        let depot_denied = signals.depot_denied.load(Ordering::Relaxed);
        let login_failed = signals.login_failed.load(Ordering::Relaxed);
        let steam_guard = signals.steam_guard.load(Ordering::Relaxed);

        if depot_denied {
            return Err(
                DownloadError::AccessDenied(self.access_denied_message(workshop_id)).into(),
            );
        }

        if login_failed {
            return Err(DownloadError::Authentication(self.authentication_message(
                workshop_id,
                credentials,
                steam_guard,
                options,
            ))
            .into());
        }

        if !status.success() {
            let reason = status
                .code()
                .map(|code| format!("exit code {code}"))
                .unwrap_or_else(|| "terminated without an exit code".to_string());
            return Err(DownloadError::ProcessFailed(format!(
                "DepotDownloaderMod failed ({reason}). See the downloader output for details."
            ))
            .into());
        }

        // A Steam Guard prompt can appear even when the process eventually
        // succeeds (for example, the mobile app approved it). Do not fail in
        // that case; the download completed.
        Ok(())
    }

    fn access_denied_message(&self, workshop_id: &str) -> String {
        let mut message = format!(
            "Steam denied the depot key for workshop item {workshop_id}.\n\
             Wallpaper Engine is a paid app: the signed-in account must own it. \
             Family-shared licenses normally do not grant workshop depot keys."
        );
        if let Some(note) = &self.local_owner_note {
            message.push('\n');
            message.push_str(note);
        }
        message
    }

    fn authentication_message(
        &self,
        workshop_id: &str,
        credentials: &Credentials,
        steam_guard: bool,
        options: &DownloadOptions,
    ) -> String {
        let mut message = match &credentials.username {
            Some(username) => format!(
                "Steam rejected the login for account `{username}` while downloading workshop \
                 item {workshop_id}.\nCheck the username and password in the settings."
            ),
            None => format!(
                "Steam rejected the anonymous login while downloading workshop item \
                 {workshop_id}.\nSet a Steam account that owns Wallpaper Engine in the settings."
            ),
        };

        if steam_guard {
            message.push_str(
                "\nSteam Guard was requested. Install the item again and enter the new code in \
                 the GUI dialog (or the CLI prompt). Codes expire quickly.",
            );
        } else if !options.interactive_stdin {
            message.push_str(
                "\nThe GUI pipes the configured password and Steam Guard codes through stdin; \
                 without a password it cannot answer either prompt. Set a username and password \
                 in Settings, or use the CLI.",
            );
        }

        message
    }
}

/// Builds a unique, path-safe staging folder for one workshop item.
///
/// The ID is validated first, so the generated path can never escape the
/// system temporary directory. The process id keeps a second instance of the
/// GUI (or the CLI) from deleting this process's files mid-download.
pub fn staging_path(workshop_id: &str) -> Result<PathBuf> {
    workshop::validate_id(workshop_id)?;
    let temp = std::env::temp_dir();
    sweep_stale_staging(&temp);
    Ok(temp.join(format!(
        "wallpaper_workshop_{}_{workshop_id}",
        std::process::id()
    )))
}

/// Removes abandoned staging folders from crashed runs. A week is old enough
/// that no live download can own the folder.
fn sweep_stale_staging(temp: &Path) {
    const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

    let Ok(entries) = fs::read_dir(temp) else {
        return;
    };

    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with("wallpaper_workshop_")
        {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        let Ok(age) = SystemTime::now().duration_since(modified) else {
            continue;
        };
        if age < MAX_AGE {
            continue;
        }

        let path = entry.path();
        let _ = if metadata.is_dir() {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        };
    }
}

fn cancel_requested(cancel: &Option<Arc<AtomicBool>>) -> bool {
    cancel
        .as_ref()
        .map(|flag| flag.load(Ordering::Relaxed))
        .unwrap_or(false)
}

fn stop_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[derive(Default)]
struct SteamSignals {
    depot_denied: AtomicBool,
    login_failed: AtomicBool,
    steam_guard: AtomicBool,
}

/// Reads a child stream and emits complete lines as soon as the delimiter is
/// seen. Both `\n` and `\r` are delimiters because DepotDownloaderMod rewrites
/// its progress line with carriage returns.
fn pump_output<R: Read>(
    reader: R,
    source: OutputSource,
    signals: &SteamSignals,
    observer: Option<&dyn DownloadObserver>,
    echo_output: bool,
) -> io::Result<()> {
    const MAX_LINE_BYTES: usize = 32 * 1024;

    let mut reader = BufReader::new(reader);
    let mut chunk = [0_u8; 8192];
    let mut line = Vec::with_capacity(256);
    // DepotDownloaderMod writes the Steam Guard prompt without a newline and
    // then blocks on stdin. Detect the partial line so the GUI can answer it.
    let mut guard_announced = false;

    loop {
        let read = reader.read(&mut chunk)?;
        if read == 0 {
            break;
        }

        for &byte in &chunk[..read] {
            match byte {
                b'\n' | b'\r' => {
                    emit_line(
                        &line,
                        source,
                        signals,
                        observer,
                        echo_output,
                        !guard_announced,
                    );
                    guard_announced = false;
                    line.clear();
                }
                _ if line.len() < MAX_LINE_BYTES => line.push(byte),
                _ => {
                    emit_line(
                        &line,
                        source,
                        signals,
                        observer,
                        echo_output,
                        !guard_announced,
                    );
                    guard_announced = false;
                    line.clear();
                }
            }
        }

        if !guard_announced && !line.is_empty() {
            let text = String::from_utf8_lossy(&line);
            if wants_steam_guard_code(&text) {
                guard_announced = true;
                record_signals(&text, signals);
                if let Some(observer) = observer {
                    observer.on_steam_guard();
                }
            }
        }
    }

    if !line.is_empty() {
        emit_line(
            &line,
            source,
            signals,
            observer,
            echo_output,
            !guard_announced,
        );
    }

    Ok(())
}

fn emit_line(
    bytes: &[u8],
    source: OutputSource,
    signals: &SteamSignals,
    observer: Option<&dyn DownloadObserver>,
    echo_output: bool,
    notify_guard: bool,
) {
    if bytes.is_empty() {
        return;
    }

    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_end();
    if text.trim().is_empty() {
        return;
    }

    record_signals(text, signals);
    let guard_prompt = wants_steam_guard_code(text);

    if let Some(observer) = observer {
        observer.on_output(text, source);
        if let Some(percent) = parse_progress_percent(text) {
            observer.on_progress(percent);
        }
        if guard_prompt && notify_guard {
            observer.on_steam_guard();
        }
    }

    if echo_output {
        let rendered: colored::ColoredString = match source {
            OutputSource::Stderr => text.red(),
            OutputSource::Stdout => colorize_output_line(text),
        };

        let mut output: Box<dyn Write> = match source {
            OutputSource::Stderr => Box::new(io::stderr()),
            OutputSource::Stdout => Box::new(io::stdout()),
        };
        // Console write failures should not abort a download.
        let _ = writeln!(output, "{rendered}");
        let _ = output.flush();
    }
}

/// True for the prompts that read a code from stdin. The mobile-app prompt
/// only waits for approval, so it must not open the GUI code dialog.
fn wants_steam_guard_code(text: &str) -> bool {
    let lowercase = text.to_ascii_lowercase();
    let mentions_guard = lowercase.contains("steam guard")
        || lowercase.contains("steamguard")
        || lowercase.contains("2-factor")
        || lowercase.contains("2 factor");
    mentions_guard && (lowercase.contains("code") || lowercase.contains("enter"))
}

fn record_signals(text: &str, signals: &SteamSignals) {
    let lowercase = text.to_ascii_lowercase();

    if lowercase.contains("accessdenied")
        || lowercase.contains("access denied")
        || lowercase.contains("no valid depot key")
    {
        signals.depot_denied.store(true, Ordering::Relaxed);
    }

    if lowercase.contains("invalid password")
        || lowercase.contains("invalidpassword")
        || lowercase.contains("invalid login")
        || lowercase.contains("login failed")
        || lowercase.contains("account logon denied")
        || lowercase.contains("invalid credentials")
    {
        signals.login_failed.store(true, Ordering::Relaxed);
    }

    if lowercase.contains("steam guard")
        || lowercase.contains("steamguard")
        || lowercase.contains("two-factor")
        || lowercase.contains("two factor")
    {
        signals.steam_guard.store(true, Ordering::Relaxed);
    }
}

/// Parses DepotDownloaderMod's `NN.NN%` progress markers.
pub fn parse_progress_percent(line: &str) -> Option<f32> {
    static PROGRESS: OnceLock<Regex> = OnceLock::new();
    let progress = PROGRESS.get_or_init(|| {
        // The leading guard prevents a four-digit number such as `1000.00%`
        // from being read as `000.00%` starting at its decimal point.
        Regex::new(r"(?:^|[^\d.])(\d{1,3}(?:\.\d+)?)\s*%")
            .expect("the built-in progress regex is valid")
    });

    let captures = progress.captures(line)?;
    let raw = captures.get(1)?.as_str();
    let value = raw.parse::<f32>().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some((value / 100.0).clamp(0.0, 1.0))
}

/// Lightweight coloring for the downloader's own log lines. Unknown lines are
/// printed unchanged so tool output stays readable.
fn colorize_output_line(line: &str) -> colored::ColoredString {
    let lowercase = line.to_ascii_lowercase();

    if lowercase.contains("error")
        || lowercase.contains("failed")
        || lowercase.contains("exception")
        || lowercase.contains("accessdenied")
    {
        line.red()
    } else if lowercase.contains("downloading")
        || lowercase.contains("connecting")
        || lowercase.contains("logging")
        || lowercase.contains("validating")
        || lowercase.contains('%')
    {
        line.yellow()
    } else if lowercase.contains("completed")
        || lowercase.contains("success")
        || lowercase.contains("done!")
    {
        line.green()
    } else {
        line.normal()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::Mutex;

    #[test]
    fn credentials_reject_password_without_username() {
        let result = Credentials::new(None, Some("secret".to_string()));
        assert!(result.is_err());

        let result = Credentials::new(Some("   ".to_string()), Some("secret".to_string()));
        assert!(result.is_err());
    }

    #[test]
    fn credentials_trim_username_and_keep_password() {
        let credentials =
            Credentials::new(Some("  user  ".to_string()), Some(" pass ".to_string())).unwrap();
        assert_eq!(credentials.username.as_deref(), Some("user"));
        assert_eq!(credentials.password.as_deref(), Some(" pass "));
    }

    #[test]
    fn staging_path_is_built_under_temp_dir() {
        let path = staging_path("123456789").unwrap();
        assert_eq!(path.parent(), Some(std::env::temp_dir().as_path()));
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with(&format!("wallpaper_workshop_{}_", std::process::id())));
        assert!(name.ends_with("_123456789"));
        assert!(staging_path("../escape").is_err());
    }

    #[test]
    fn parses_progress_markers() {
        assert_eq!(parse_progress_percent(" 10.00% Downloading"), Some(0.10));
        assert_eq!(parse_progress_percent("100.00% done"), Some(1.0));
        assert_eq!(parse_progress_percent(" 42.5%"), Some(0.425));
        assert_eq!(parse_progress_percent("no progress here"), None);
        assert_eq!(parse_progress_percent("1000.00%"), None);
    }

    #[derive(Default)]
    struct Collector {
        lines: Mutex<Vec<(String, OutputSource)>>,
        progress: Mutex<Vec<f32>>,
        guards: Mutex<Vec<()>>,
    }

    impl DownloadObserver for Collector {
        fn on_output(&self, line: &str, source: OutputSource) {
            if let Ok(mut lines) = self.lines.lock() {
                lines.push((line.to_string(), source));
            }
        }

        fn on_progress(&self, percent: f32) {
            if let Ok(mut progress) = self.progress.lock() {
                progress.push(percent);
            }
        }

        fn on_steam_guard(&self) {
            if let Ok(mut guards) = self.guards.lock() {
                guards.push(());
            }
        }
    }

    #[test]
    fn detects_steam_guard_code_prompts() {
        assert!(wants_steam_guard_code(
            "STEAM GUARD! Please enter your 2-factor auth code from your authenticator app: "
        ));
        assert!(wants_steam_guard_code(
            "STEAM GUARD! Please enter the auth code sent to the email at a@b: "
        ));
        assert!(!wants_steam_guard_code(
            "STEAM GUARD! Use the Steam Mobile App to confirm your sign in..."
        ));
        assert!(!wants_steam_guard_code("Downloading 10.00%"));
    }

    #[test]
    fn partial_steam_guard_prompt_notifies_once() {
        let collector = Arc::new(Collector::default());
        let signals = SteamSignals::default();
        pump_output(
            Cursor::new(
                b"STEAM GUARD! Please enter your 2-factor auth code from your authenticator app: ",
            ),
            OutputSource::Stdout,
            &signals,
            Some(collector.as_ref()),
            false,
        )
        .unwrap();

        assert_eq!(collector.guards.lock().unwrap().len(), 1);
        assert!(signals.steam_guard.load(Ordering::Relaxed));
    }

    #[test]
    fn output_pump_splits_carriage_returns_and_records_signals() {
        let collector = Arc::new(Collector::default());
        let signals = SteamSignals::default();
        let input =
            b"Connecting...\r 10.00% one\r 20.00% two\nGot depot key result: AccessDenied\n";
        pump_output(
            Cursor::new(input),
            OutputSource::Stdout,
            &signals,
            Some(collector.as_ref()),
            false,
        )
        .unwrap();

        let lines = collector.lines.lock().unwrap();
        assert!(lines.iter().any(|(line, _)| line == "Connecting..."));
        assert!(lines.iter().any(|(line, _)| line.contains("10.00%")));
        assert!(lines.iter().any(|(line, _)| line.contains("AccessDenied")));
        assert!(signals.depot_denied.load(Ordering::Relaxed));

        let progress = collector.progress.lock().unwrap();
        assert_eq!(progress.len(), 2);
        assert!(progress.contains(&0.10));
        assert!(progress.contains(&0.20));
    }

    #[test]
    fn long_output_lines_are_split_safely() {
        let collector = Arc::new(Collector::default());
        let signals = SteamSignals::default();
        let input = vec![b'a'; 40 * 1024];
        pump_output(
            Cursor::new(input),
            OutputSource::Stdout,
            &signals,
            Some(collector.as_ref()),
            false,
        )
        .unwrap();

        let lines = collector.lines.lock().unwrap();
        assert!(lines.len() >= 2);
        assert!(lines.iter().all(|(line, _)| line.len() <= 32 * 1024));
    }
}
