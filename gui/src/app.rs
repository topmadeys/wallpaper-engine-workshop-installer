//! Main GUI application: state, event handling, and layout.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use eframe::egui;
use egui::{Align, Button, Color32, Frame, Id, Layout, Margin, RichText, Stroke, TextEdit, Vec2};
use wallpaper_workshop_installer::config::{self, AppConfig, ConfigFile};
use wallpaper_workshop_installer::credentials;
use wallpaper_workshop_installer::workshop;

use crate::bridge::{Bridge, BridgeEvent, JobOutcome, JobRequest};
use crate::errors::friendly_anyhow;
use crate::health::{self, HealthFix, HealthReport};
use crate::i18n::{self, Language};
use crate::installed::{self, InstalledItem};
use crate::model::{
    now_unix_seconds, single_line, truncate_chars, FailureKind, FriendlyError, HistoryEntry,
    HistoryFilter, LogEntry, LogFilter, LogLevel, PersistedState, QueueItem, QueueStatus,
    SettingsDraft, Tab, TestState, ThemeMode, ThemePreference, Toast, ToastAction, ToastKind,
};
use crate::shortcut;
use crate::taskbar::{ProgressState, TaskbarProgress};
use crate::theme::{self, Palette};
use crate::ui::{
    browse, drag_overlay, header, history, installed as installed_tab, logs, queue, settings,
    toasts, widgets,
};
use crate::updater::{self, UpdateEvent, UpdateInfo, UpdateState};
use crate::workshop_browser::{self, BrowserHandle};
use crate::workshop_meta::{self, WorkshopMeta};

/// A link captured from the Workshop browser, with lazily fetched metadata.
struct CapturedItem {
    id: String,
    title: Option<String>,
    texture: Option<egui::TextureHandle>,
    loading: bool,
    error: Option<String>,
}

/// A background myprojects scan: generation plus the receiver that carries
/// the result back to the UI thread.
type InstalledScan = (u64, mpsc::Receiver<Result<Vec<InstalledItem>, String>>);

struct SteamGuardPrompt {
    job_id: u64,
    workshop_id: String,
    code: String,
    focused: bool,
}

pub struct App {
    bridge: Bridge,
    bridge_error: Option<String>,
    pause_flag: Arc<AtomicBool>,
    paused: bool,
    browser: Option<BrowserHandle>,
    captured: Vec<CapturedItem>,
    captured_selected: HashSet<String>,
    meta_sender: mpsc::Sender<(String, WorkshopMeta)>,
    meta_events: mpsc::Receiver<(String, WorkshopMeta)>,
    meta_requested: HashSet<String>,
    health: Option<HealthReport>,
    health_events: mpsc::Receiver<HealthReport>,
    installed_items: Vec<InstalledItem>,
    installed_previews: HashMap<PathBuf, Option<egui::TextureHandle>>,
    installed_root: Option<PathBuf>,
    installed_loaded_for: Option<PathBuf>,
    installed_error: Option<String>,
    installed_delete_confirm: Option<PathBuf>,
    installed_search: String,
    installed_sort: installed_tab::InstalledSort,
    installed_generation: u64,
    installed_scan: Option<InstalledScan>,
    history_previews: HashMap<PathBuf, Option<egui::TextureHandle>>,
    update_events: mpsc::Receiver<UpdateEvent>,
    update_sender: mpsc::Sender<UpdateEvent>,
    update_info: Option<UpdateInfo>,
    update_state: UpdateState,
    update_cancel: Option<Arc<AtomicBool>>,
    pending_update: Option<UpdateInfo>,
    update_dismissed: bool,
    shortcut_prompted: bool,
    shortcut_desktop: bool,
    shortcut_start_menu: bool,
    logo: egui::TextureHandle,
    config_path: PathBuf,
    config: Option<AppConfig>,
    shared_config: Arc<Mutex<Option<AppConfig>>>,
    config_file: ConfigFile,
    config_error: Option<FriendlyError>,

    settings: SettingsDraft,
    saved_settings: SettingsDraft,
    settings_test: TestState,
    show_password: bool,
    theme_preference: ThemePreference,
    language: Language,
    log_filter: LogFilter,

    url_input: String,
    input_error: Option<String>,

    queue: Vec<QueueItem>,
    cancel_flags: HashMap<u64, Arc<AtomicBool>>,
    stdin_senders: HashMap<u64, mpsc::Sender<String>>,
    steam_guard: Option<SteamGuardPrompt>,
    next_job_id: u64,

    history: Vec<HistoryEntry>,
    history_search: String,
    history_filter: HistoryFilter,

    logs: VecDeque<LogEntry>,
    log_visible: bool,
    auto_scroll: bool,

    theme: ThemeMode,
    applied_theme: Option<ThemeMode>,
    tab: Tab,

    toasts: Vec<Toast>,
    next_toast_id: u64,

    drag_hover: bool,
    animation_time: f32,

    closing: bool,
    close_started_at: Option<f64>,
    close_dialog: bool,
    taskbar: Option<TaskbarProgress>,
    taskbar_error_until: f64,
    last_title: String,
    last_progress: (ProgressState, u32),
    focus_url: bool,

    focus_requested: Arc<AtomicBool>,
    window_checked: bool,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        instance_listener: std::net::TcpListener,
        focus_requested: Arc<AtomicBool>,
    ) -> Self {
        crate::single_instance::serve(
            instance_listener,
            cc.egui_ctx.clone(),
            Arc::clone(&focus_requested),
        );
        crate::theme::install_fonts(&cc.egui_ctx);
        let logo = load_logo(&cc.egui_ctx);

        let persisted: PersistedState = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, eframe::APP_KEY))
            .unwrap_or_default();
        i18n::set_language(persisted.language);

        let config_path = config::default_config_path();
        let loaded = load_configuration(&config_path);
        let settings = SettingsDraft::from_config_file(&loaded.file);

        let shared_config = Arc::new(Mutex::new(loaded.resolved.clone()));
        let pause_flag = Arc::new(AtomicBool::new(false));
        let bridge = Bridge::new(
            cc.egui_ctx.clone(),
            Arc::clone(&shared_config),
            Arc::clone(&pause_flag),
        );
        let bridge_error = bridge.startup_error().map(str::to_string);
        let theme_preference = persisted.theme;
        let theme = theme_preference.resolve(cc.egui_ctx.system_theme());

        let (meta_sender, meta_events) = mpsc::channel();
        let (health_sender, health_events) = mpsc::channel();
        health::probe_async(health_sender, loaded.resolved.clone());

        let (update_sender, update_events) = mpsc::channel();
        updater::spawn_check(
            env!("CARGO_PKG_VERSION"),
            update_sender.clone(),
            cc.egui_ctx.clone(),
        );

        let mut app = Self {
            bridge,
            bridge_error,
            pause_flag,
            paused: false,
            browser: None,
            captured: Vec::new(),
            captured_selected: HashSet::new(),
            meta_sender,
            meta_events,
            meta_requested: HashSet::new(),
            health: None,
            health_events,
            installed_items: Vec::new(),
            installed_previews: HashMap::new(),
            installed_root: None,
            installed_loaded_for: None,
            installed_error: None,
            installed_delete_confirm: None,
            installed_search: String::new(),
            installed_sort: installed_tab::InstalledSort::Newest,
            installed_generation: 0,
            installed_scan: None,
            history_previews: HashMap::new(),
            update_events,
            update_sender,
            update_info: None,
            update_state: UpdateState::Available,
            update_cancel: None,
            pending_update: None,
            update_dismissed: false,
            shortcut_prompted: persisted.shortcut_prompted,
            shortcut_desktop: true,
            shortcut_start_menu: true,
            logo,
            config_path,
            config: loaded.resolved,
            shared_config,
            config_file: loaded.file,
            config_error: loaded.error,
            settings: settings.clone(),
            saved_settings: settings,
            settings_test: TestState::None,
            show_password: false,
            theme_preference,
            language: persisted.language,
            log_filter: LogFilter::All,
            url_input: String::new(),
            input_error: None,
            queue: persisted.queue,
            cancel_flags: HashMap::new(),
            stdin_senders: HashMap::new(),
            steam_guard: None,
            next_job_id: 1,
            history: persisted.history,
            history_search: String::new(),
            history_filter: HistoryFilter::All,
            logs: VecDeque::new(),
            log_visible: persisted.log_visible,
            auto_scroll: persisted.auto_scroll,
            theme,
            applied_theme: None,
            tab: persisted.tab,
            toasts: Vec::new(),
            next_toast_id: 1,
            drag_hover: false,
            animation_time: 0.0,
            closing: false,
            close_started_at: None,
            close_dialog: false,
            taskbar: None,
            taskbar_error_until: 0.0,
            last_title: String::new(),
            last_progress: (ProgressState::None, u32::MAX),
            focus_url: false,
            focus_requested,
            window_checked: false,
        };

        // Jobs cannot survive a process restart. Keep the cards visible but
        // mark them as interrupted instead of leaving them permanently queued.
        for item in &mut app.queue {
            if item.status.is_active() {
                item.status = QueueStatus::Cancelled;
                item.phase = "Interrupted when the app closed".to_string();
                item.error = None;
                item.finished_at = Some(now_unix_seconds());
            }
            item.shown_progress = item.progress.clamp(0.0, 1.0);
        }

        app.next_job_id = app
            .queue
            .iter()
            .map(|item| item.job_id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);

        app.history.sort_by_key(|entry| entry.finished_at);

        match &app.config_error {
            Some(error) => {
                app.push_log(
                    LogLevel::Error,
                    "Settings",
                    format!("{}: {}", error.title, single_line(&error.detail)),
                );
            }
            None => {
                app.push_log(
                    LogLevel::Success,
                    "Settings",
                    format!("Loaded configuration from `{}`", app.config_path.display()),
                );
            }
        }
        app.push_log(
            LogLevel::Info,
            "App",
            "Downloads run one at a time in the background.",
        );

        if let Some(message) = app.bridge_error.clone() {
            app.push_log(LogLevel::Error, "App", message);
        }

        if let Some(error) = app.config_error.clone() {
            app.show_error_toast(&error, Some(ToastAction::OpenSettings));
        }
        if let Some(message) = app.bridge_error.clone() {
            let error = FriendlyError::new(
                FailureKind::Unknown,
                "Background worker unavailable",
                message,
                Some("Restart the GUI and try again.".to_string()),
            );
            app.show_error_toast(&error, None);
        }

        theme::apply(&cc.egui_ctx, app.theme);
        app.applied_theme = Some(app.theme);
        updater::cleanup_stale_stages();
        app.refresh_installed();

        app
    }

    fn active_jobs(&self) -> usize {
        self.queue
            .iter()
            .filter(|item| item.status.is_active())
            .count()
    }

    fn push_log(&mut self, level: LogLevel, source: impl Into<String>, message: impl Into<String>) {
        let source = source.into();
        let message = message.into();

        for line in message.lines() {
            let line = line.trim_end();
            if line.trim().is_empty() {
                continue;
            }

            self.logs.push_back(LogEntry {
                level,
                source: source.clone(),
                message: line.to_string(),
            });

            if self.logs.len() > 2_500 {
                self.logs.pop_front();
            }
        }
    }

    fn push_toast(
        &mut self,
        kind: ToastKind,
        title: impl Into<String>,
        message: impl Into<String>,
        action: Option<ToastAction>,
    ) {
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.saturating_add(1);

        let ttl = match kind {
            ToastKind::Success => 7.0,
            ToastKind::Error => 10.0,
            ToastKind::Info => 5.0,
        };

        if self.toasts.len() >= 4 {
            self.toasts.remove(0);
        }

        self.toasts.push(Toast {
            id,
            kind,
            title: title.into(),
            message: truncate_chars(&single_line(&message.into()), 240),
            action,
            age: 0.0,
            ttl,
        });
    }

    fn show_error_toast(&mut self, error: &FriendlyError, action: Option<ToastAction>) {
        self.push_toast(
            ToastKind::Error,
            error.title.clone(),
            error.detail.clone(),
            action,
        );
    }

    /// Keeps the background worker's copy of the configuration in step with
    /// the UI. Queued jobs read it when they start, so later edits apply.
    fn set_config(&mut self, config: Option<AppConfig>) {
        match self.shared_config.lock() {
            Ok(mut guard) => *guard = config.clone(),
            Err(poisoned) => *poisoned.into_inner() = config.clone(),
        }
        self.config = config;
    }

    fn refresh_resolved_config(&mut self) -> Result<AppConfig, FriendlyError> {
        match config::read_file(&self.config_path) {
            Ok(file) => {
                self.config_file = file.clone();
                match resolve_config_file(&file, &self.config_path) {
                    Ok(resolved) => {
                        self.set_config(Some(resolved.clone()));
                        self.config_error = None;
                        Ok(resolved)
                    }
                    Err(error) => {
                        let friendly = friendly_anyhow(&error);
                        self.set_config(None);
                        self.config_error = Some(friendly.clone());
                        Err(friendly)
                    }
                }
            }
            Err(error) => {
                let friendly = friendly_anyhow(&error);
                self.set_config(None);
                self.config_error = Some(friendly.clone());
                Err(friendly)
            }
        }
    }

    fn add_from_input(&mut self) {
        let ids = parse_workshop_ids(&self.url_input);
        if ids.is_empty() {
            self.input_error = Some(
                "Paste a Steam Workshop link or a numeric ID, for example \
                 https://steamcommunity.com/sharedfiles/filedetails/?id=123456789."
                    .to_string(),
            );
            return;
        }

        self.input_error = None;
        if self.enqueue(ids, "input", false) > 0 {
            self.url_input.clear();
        }
    }

    fn enqueue(&mut self, ids: Vec<String>, origin: &str, allow_installed: bool) -> usize {
        if ids.is_empty() {
            return 0;
        }

        if let Err(error) = self.refresh_resolved_config() {
            self.tab = Tab::Settings;
            self.show_error_toast(&error, Some(ToastAction::OpenSettings));
            return 0;
        }

        let mut added = 0_usize;
        let mut duplicates = 0_usize;
        let mut already_installed = 0_usize;

        for workshop_id in ids {
            if !allow_installed {
                if let Some(target) = self.installed_target(&workshop_id) {
                    already_installed = already_installed.saturating_add(1);
                    self.push_log(
                        LogLevel::Info,
                        "Queue",
                        format!(
                            "Workshop item #{workshop_id} is already installed at `{}`; use Install again to refresh it.",
                            target.display()
                        ),
                    );
                    continue;
                }
            }

            if self
                .queue
                .iter()
                .any(|item| item.workshop_id == workshop_id && item.status.is_active())
            {
                duplicates = duplicates.saturating_add(1);
                continue;
            }

            let job_id = self.next_job_id;
            self.next_job_id = self.next_job_id.saturating_add(1);

            let cancel = Arc::new(AtomicBool::new(false));
            let (stdin_sender, stdin_receiver) = mpsc::channel();
            self.queue.push(QueueItem::new(
                job_id,
                workshop_id.clone(),
                now_unix_seconds(),
            ));
            self.cancel_flags.insert(job_id, Arc::clone(&cancel));
            self.stdin_senders.insert(job_id, stdin_sender);

            let request = JobRequest {
                job_id,
                workshop_id: workshop_id.clone(),
                cancel,
                stdin_lines: Arc::new(Mutex::new(stdin_receiver)),
            };

            match self.bridge.submit(request) {
                Ok(()) => {
                    added = added.saturating_add(1);
                    self.push_log(
                        LogLevel::Info,
                        "Queue",
                        format!("Queued workshop item #{workshop_id}"),
                    );
                }
                Err(message) => {
                    self.cancel_flags.remove(&job_id);
                    self.stdin_senders.remove(&job_id);
                    let error = FriendlyError::new(
                        FailureKind::Settings,
                        "Background worker unavailable",
                        message,
                        Some("Restart the GUI and try again.".to_string()),
                    );
                    if let Some(item) = self.queue.iter_mut().find(|item| item.job_id == job_id) {
                        item.status = QueueStatus::Failed;
                        item.phase = "Failed".to_string();
                        item.error = Some(error.clone());
                        item.finished_at = Some(now_unix_seconds());
                    }
                    self.push_log(
                        LogLevel::Error,
                        "Queue",
                        format!(
                            "Could not queue workshop item #{workshop_id}: {}",
                            single_line(&error.detail)
                        ),
                    );
                    self.show_error_toast(&error, None);
                }
            }
        }

        if added > 0 {
            // Stay on the current tab; the toast and the queue badge already
            // confirm the item was accepted.
            self.push_toast(
                ToastKind::Info,
                "Added to queue",
                format!(
                    "{added} item{} waiting to download.",
                    if added == 1 { "" } else { "s" }
                ),
                None,
            );
            self.push_log(
                LogLevel::Info,
                "Queue",
                format!("{added} item(s) added from {origin}."),
            );
        }

        if duplicates > 0 {
            self.push_toast(
                ToastKind::Info,
                "Already queued",
                format!(
                    "{duplicates} item{} skipped because the same workshop item is already active.",
                    if duplicates == 1 { "" } else { "s" }
                ),
                None,
            );
        }

        if already_installed > 0 {
            self.push_toast(
                ToastKind::Info,
                "Already installed",
                format!(
                    "{already_installed} item{} skipped; use Install again on its card to refresh.",
                    if already_installed == 1 { "" } else { "s" }
                ),
                None,
            );
        }

        added
    }

    fn installed_target(&self, workshop_id: &str) -> Option<PathBuf> {
        self.history
            .iter()
            .rev()
            .find(|entry| entry.installed && entry.workshop_id == workshop_id)
            .and_then(|entry| entry.target.as_ref())
            .filter(|target| target.is_dir())
            .cloned()
    }

    fn restart_job(&mut self, job_id: u64) {
        let index = match self.queue.iter().position(|item| item.job_id == job_id) {
            Some(index) => index,
            None => return,
        };
        if self.queue[index].status.is_active() {
            return;
        }

        let workshop_id = self.queue[index].workshop_id.clone();
        if let Err(error) = self.refresh_resolved_config() {
            self.tab = Tab::Settings;
            self.show_error_toast(&error, Some(ToastAction::OpenSettings));
            return;
        }

        let cancel = Arc::new(AtomicBool::new(false));
        let (stdin_sender, stdin_receiver) = mpsc::channel();
        if let Some(item) = self.queue.get_mut(index) {
            item.status = QueueStatus::Queued;
            item.progress = 0.0;
            item.shown_progress = 0.0;
            item.phase = "Waiting in queue".to_string();
            item.error = None;
            item.target = None;
            item.finished_at = None;
            item.attempts = item.attempts.saturating_add(1);
            item.reset_transfer();
        }
        self.cancel_flags.insert(job_id, Arc::clone(&cancel));
        self.stdin_senders.insert(job_id, stdin_sender);

        let request = JobRequest {
            job_id,
            workshop_id: workshop_id.clone(),
            cancel,
            stdin_lines: Arc::new(Mutex::new(stdin_receiver)),
        };

        if let Err(message) = self.bridge.submit(request) {
            self.cancel_flags.remove(&job_id);
            self.stdin_senders.remove(&job_id);
            let error = FriendlyError::new(
                FailureKind::Settings,
                "Background worker unavailable",
                message,
                Some("Restart the GUI and try again.".to_string()),
            );
            if let Some(item) = self.queue.get_mut(index) {
                item.status = QueueStatus::Failed;
                item.phase = "Failed".to_string();
                item.error = Some(error.clone());
                item.finished_at = Some(now_unix_seconds());
            }
            self.push_log(LogLevel::Error, "Queue", single_line(&error.detail));
            self.show_error_toast(&error, None);
            return;
        }

        self.tab = Tab::Queue;
        self.push_log(
            LogLevel::Info,
            "Queue",
            format!("Re-queuing workshop item #{workshop_id}"),
        );
    }

    fn cancel_job(&mut self, job_id: u64) {
        let Some(cancel) = self.cancel_flags.get(&job_id) else {
            self.push_log(
                LogLevel::Warning,
                "Queue",
                format!("No cancellation handle is available for job {job_id}."),
            );
            return;
        };
        cancel.store(true, Ordering::Relaxed);

        let mut cancelled_id = None;
        if let Some(item) = self
            .queue
            .iter_mut()
            .find(|item| item.job_id == job_id && item.status.is_cancelable())
        {
            item.status = QueueStatus::Cancelling;
            item.phase = "Stopping download...".to_string();
            cancelled_id = Some(item.workshop_id.clone());
        }

        if let Some(workshop_id) = cancelled_id {
            self.push_log(
                LogLevel::Info,
                "Queue",
                format!("Cancellation requested for workshop item #{workshop_id}"),
            );
        }
    }

    fn remove_job(&mut self, job_id: u64) {
        let removable = self
            .queue
            .iter()
            .find(|item| item.job_id == job_id)
            .map(|item| !item.status.is_active())
            .unwrap_or(false);

        if removable {
            self.queue.retain(|item| item.job_id != job_id);
            self.cancel_flags.remove(&job_id);
            self.stdin_senders.remove(&job_id);
            if self
                .steam_guard
                .as_ref()
                .is_some_and(|prompt| prompt.job_id == job_id)
            {
                self.steam_guard = None;
            }
        }
    }

    fn clear_finished(&mut self) {
        self.queue.retain(|item| item.status.is_active());
        let active: Vec<u64> = self.queue.iter().map(|item| item.job_id).collect();
        self.cancel_flags
            .retain(|job_id, _| active.contains(job_id));
        self.stdin_senders
            .retain(|job_id, _| active.contains(job_id));
        if self
            .steam_guard
            .as_ref()
            .is_some_and(|prompt| !active.contains(&prompt.job_id))
        {
            self.steam_guard = None;
        }
    }

    fn finish_job(&mut self, job_id: u64, outcome: JobOutcome) {
        self.cancel_flags.remove(&job_id);
        self.stdin_senders.remove(&job_id);
        if self
            .steam_guard
            .as_ref()
            .is_some_and(|prompt| prompt.job_id == job_id)
        {
            self.steam_guard = None;
        }
        let now = now_unix_seconds();

        let workshop_id = match self.queue.iter().find(|item| item.job_id == job_id) {
            Some(item) => item.workshop_id.clone(),
            None => return,
        };

        match outcome {
            JobOutcome::Installed { title, target } => {
                if let Some(item) = self.queue.iter_mut().find(|item| item.job_id == job_id) {
                    item.status = QueueStatus::Installed;
                    item.title = Some(title.clone());
                    item.target = Some(target.clone());
                    item.progress = 1.0;
                    item.phase = "Installed".to_string();
                    item.error = None;
                    item.finished_at = Some(now);
                }

                self.history.push(HistoryEntry {
                    workshop_id,
                    title: title.clone(),
                    target: Some(target.clone()),
                    installed: true,
                    finished_at: now,
                    message: None,
                });
                self.trim_history();

                self.push_log(
                    LogLevel::Success,
                    "App",
                    format!("Installed `{title}` to `{}`", target.display()),
                );
                self.push_toast(
                    ToastKind::Success,
                    i18n::t("toast.installed_title"),
                    i18n::t("toast.installed_body").replace("{}", &title),
                    Some(ToastAction::OpenFolder(target)),
                );
            }
            JobOutcome::Failed { error } => {
                self.taskbar_error_until = self.animation_time as f64 + 12.0;
                if let Some(item) = self.queue.iter_mut().find(|item| item.job_id == job_id) {
                    item.status = QueueStatus::Failed;
                    item.phase = "Failed".to_string();
                    item.error = Some(error.clone());
                    item.finished_at = Some(now);
                }

                if error.kind == FailureKind::Settings {
                    self.config_error = Some(error.clone());
                }

                let title = self
                    .queue
                    .iter()
                    .find(|item| item.job_id == job_id)
                    .and_then(|item| item.title.clone())
                    .unwrap_or_else(|| format!("Workshop item {workshop_id}"));

                self.history.push(HistoryEntry {
                    workshop_id: workshop_id.clone(),
                    title,
                    target: None,
                    installed: false,
                    finished_at: now,
                    message: Some(single_line(&error.detail)),
                });
                self.trim_history();

                self.push_log(
                    LogLevel::Error,
                    "App",
                    format!("{}: {}", error.title, single_line(&error.detail)),
                );
                if let Some(hint) = &error.hint {
                    self.push_log(LogLevel::Muted, "Hint", hint.clone());
                }

                let action = match error.kind {
                    FailureKind::Settings | FailureKind::AccessDenied | FailureKind::Login => {
                        Some(ToastAction::OpenSettings)
                    }
                    FailureKind::InvalidItem => None,
                    _ => Some(ToastAction::Retry(workshop_id)),
                };
                self.show_error_toast(&error, action);
            }
            JobOutcome::Cancelled => {
                if let Some(item) = self.queue.iter_mut().find(|item| item.job_id == job_id) {
                    item.status = QueueStatus::Cancelled;
                    item.phase = "Cancelled".to_string();
                    item.error = None;
                    item.finished_at = Some(now);
                }
                self.push_log(
                    LogLevel::Info,
                    "App",
                    format!("Download cancelled for workshop item #{workshop_id}"),
                );
            }
        }

        self.trim_queue();
    }

    fn trim_history(&mut self) {
        while self.history.len() > 500 {
            self.history.remove(0);
        }
    }

    fn trim_queue(&mut self) {
        const MAX_FINISHED: usize = 200;

        while self
            .queue
            .iter()
            .filter(|item| !item.status.is_active())
            .count()
            > MAX_FINISHED
        {
            let Some(index) = self.queue.iter().position(|item| !item.status.is_active()) else {
                break;
            };
            let job_id = self.queue.remove(index).job_id;
            self.cancel_flags.remove(&job_id);
            self.stdin_senders.remove(&job_id);
        }
    }

    fn drain_bridge(&mut self) {
        while let Some(event) = self.bridge.try_recv() {
            match event {
                BridgeEvent::Started { job_id } => {
                    if let Some(item) = self.queue.iter_mut().find(|item| item.job_id == job_id) {
                        if item.status != QueueStatus::Cancelling {
                            item.status = QueueStatus::Preparing;
                            item.phase = "Preparing".to_string();
                        }
                        item.error = None;
                    }
                }
                BridgeEvent::Phase {
                    job_id,
                    status,
                    detail,
                } => {
                    if let Some(item) = self.queue.iter_mut().find(|item| item.job_id == job_id) {
                        if item.status == QueueStatus::Cancelling && status.is_active() {
                            item.phase = "Stopping download...".to_string();
                        } else {
                            item.status = status;
                            item.phase = detail;
                        }
                    }
                }
                BridgeEvent::Progress { job_id, percent } => {
                    if let Some(item) = self
                        .queue
                        .iter_mut()
                        .find(|item| item.job_id == job_id && item.status.is_active())
                    {
                        item.observe_progress(percent);
                    }
                }
                BridgeEvent::Transfer {
                    job_id,
                    bytes_per_second,
                } => {
                    if let Some(item) = self
                        .queue
                        .iter_mut()
                        .find(|item| item.job_id == job_id && item.status.is_active())
                    {
                        item.rate_bps = Some(bytes_per_second);
                    }
                }
                BridgeEvent::SteamGuard { job_id } => {
                    if let Some(item) = self.queue.iter_mut().find(|item| item.job_id == job_id) {
                        if item.status.is_active() {
                            item.phase = "Steam Guard code required".to_string();

                            let workshop_id = item.workshop_id.clone();
                            let already_open = self
                                .steam_guard
                                .as_ref()
                                .is_some_and(|prompt| prompt.job_id == job_id);
                            if !already_open {
                                self.steam_guard = Some(SteamGuardPrompt {
                                    job_id,
                                    workshop_id,
                                    code: String::new(),
                                    focused: false,
                                });
                            }
                        }
                    }
                }
                BridgeEvent::Log {
                    level,
                    source,
                    message,
                } => self.push_log(level, source, message),
                BridgeEvent::Finished { job_id, outcome } => {
                    self.finish_job(job_id, outcome);
                }
            }
        }
    }

    fn tick(&mut self, context: &egui::Context) {
        let dt = context.input(|input| input.stable_dt).clamp(0.0, 0.1);
        self.animation_time += dt;

        for item in &mut self.queue {
            let target = item.progress.clamp(0.0, 1.0);
            if (target - item.shown_progress).abs() < 0.0005 {
                item.shown_progress = target;
            } else {
                item.shown_progress += (target - item.shown_progress) * (1.0 - (-dt * 9.0).exp());
            }
        }

        self.toasts.retain_mut(|toast| {
            toast.age += dt;
            toast.age < toast.ttl
        });
    }

    fn handle_close_request(&mut self, context: &egui::Context) {
        let close_requested = context.input(|input| input.viewport().close_requested());
        let active: Vec<String> = self
            .queue
            .iter()
            .filter(|item| item.status.is_active())
            .map(QueueItem::display_title)
            .collect();

        if close_requested && !self.closing && !active.is_empty() {
            // Ask first: cancelling six seconds of download silently is worse
            // than one dialog. The jobs keep running while it is open.
            self.close_dialog = true;
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }

        if self.closing {
            let still_active = self.queue.iter().any(|item| item.status.is_active());
            // An install is already moving files. Killing the process in the
            // middle of that swap can leave the user without a wallpaper, so
            // never force a close until the worker reports done.
            let installing = self
                .queue
                .iter()
                .any(|item| item.status == QueueStatus::Installing);
            let elapsed = context.input(|input| input.time) - self.close_started_at.unwrap_or(0.0);

            if installing || (still_active && elapsed < 6.0) {
                context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else {
                context.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn stop_and_close(&mut self, context: &egui::Context) {
        self.close_dialog = false;
        self.closing = true;
        self.close_started_at = Some(context.input(|input| input.time));
        self.cancel_all();
        self.push_log(
            LogLevel::Info,
            "App",
            "Stopping active downloads before closing...",
        );
    }

    fn draw_close_dialog(&mut self, context: &egui::Context, palette: &Palette) {
        if !self.close_dialog {
            return;
        }

        let active: Vec<QueueItem> = self
            .queue
            .iter()
            .filter(|item| item.status.is_active())
            .cloned()
            .collect();
        let installing = active
            .iter()
            .any(|item| item.status == QueueStatus::Installing);
        let mut keep = false;
        let mut stop = false;

        egui::Window::new(i18n::t("dialog.close_title"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                ui.set_width(400.0);
                ui.label(
                    RichText::new(i18n::t("dialog.close_body"))
                        .size(12.0)
                        .color(palette.muted),
                );
                ui.add_space(6.0);
                for item in &active {
                    ui.label(
                        RichText::new(format!("#{}  {}", item.workshop_id, item.display_title()))
                            .size(11.5)
                            .color(palette.text),
                    );
                }
                if installing {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(i18n::t("dialog.close_installing"))
                            .size(11.5)
                            .color(palette.warning),
                    );
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(i18n::t("dialog.close_keep")).clicked() {
                        keep = true;
                    }
                    if !installing
                        && ui
                            .add(
                                Button::new(i18n::t("dialog.close_stop"))
                                    .fill(palette.error)
                                    .stroke(Stroke::NONE),
                            )
                            .clicked()
                    {
                        stop = true;
                    }
                });
            });

        if keep {
            self.close_dialog = false;
        }
        if stop {
            self.stop_and_close(context);
        }
    }

    fn cancel_all(&mut self) {
        if let Some(browser) = &self.browser {
            browser.close();
        }
        for cancel in self.cancel_flags.values() {
            cancel.store(true, Ordering::Relaxed);
        }
        for item in &mut self.queue {
            if item.status.is_active() {
                item.status = QueueStatus::Cancelling;
                item.phase = "Stopping before exit...".to_string();
            }
        }
    }

    fn poll_browser(&mut self) {
        let (ids, is_alive, error) = match &self.browser {
            Some(browser) => (
                browser.drain_pending(),
                browser.is_alive(),
                browser.take_error(),
            ),
            None => return,
        };

        if let Some(err) = error {
            self.push_log(LogLevel::Error, "Browser", &err);
            let title = i18n::t("toast.failed_title").to_string();
            self.push_toast(ToastKind::Error, title, err, None);
        }

        let mut added = 0;
        for id in ids {
            if self.captured.iter().any(|item| item.id == id) {
                continue;
            }
            self.push_log(
                LogLevel::Info,
                "Browser",
                format!("Captured workshop item #{id}"),
            );
            self.captured.push(CapturedItem {
                id,
                title: None,
                texture: None,
                loading: false,
                error: None,
            });
            added += 1;
        }
        if added > 0 {
            self.captured_selected.clear();
        }

        if !is_alive {
            self.browser = None;
            self.push_log(LogLevel::Info, "Browser", "Workshop browser window closed.");
        }
    }

    /// Starts metadata fetches for captured links, off the UI thread.
    fn request_captured_metadata(&mut self) {
        for item in &mut self.captured {
            if item.title.is_some() || item.loading || item.error.is_some() {
                continue;
            }
            if self.meta_requested.contains(&item.id) {
                continue;
            }
            self.meta_requested.insert(item.id.clone());
            item.loading = true;

            let sender = self.meta_sender.clone();
            let id = item.id.clone();
            thread::spawn(move || {
                let meta = workshop_meta::fetch(&id);
                let _ = sender.send((id, meta));
            });
        }
    }

    /// Picks up finished metadata fetches and uploads their preview exactly once.
    fn drain_captured_metadata(&mut self, context: &egui::Context) {
        while let Ok((id, meta)) = self.meta_events.try_recv() {
            let texture = meta
                .image
                .and_then(|bytes| decode_texture(context, &id, &bytes));
            if let Some(item) = self.captured.iter_mut().find(|item| item.id == id) {
                item.title = meta.title;
                item.texture = texture;
                item.loading = false;
                item.error = meta.error;
            }
        }
    }

    fn clear_captured(&mut self) {
        self.captured.clear();
        self.captured_selected.clear();
    }

    fn handle_browse_action(&mut self, action: browse::BrowseAction) {
        match action {
            browse::BrowseAction::OpenBrowser => {
                if self.browser.as_ref().is_some_and(|b| b.is_alive()) {
                    self.push_toast(
                        ToastKind::Info,
                        "Browser already open",
                        "The Workshop browser window is already running.",
                        None,
                    );
                } else {
                    let handle = workshop_browser::spawn();
                    self.browser = Some(handle);
                    self.push_log(LogLevel::Info, "Browser", "Opened Workshop browser window.");
                    self.push_toast(
                        ToastKind::Info,
                        "Workshop browser opened",
                        "Browse or click any wallpaper in the new window.",
                        None,
                    );
                }
            }
            browse::BrowseAction::CloseBrowser => {
                if let Some(browser) = &self.browser {
                    browser.close();
                    self.push_log(
                        LogLevel::Info,
                        "Browser",
                        "Closing Workshop browser window...",
                    );
                }
            }
            browse::BrowseAction::Enqueue(id) => {
                self.captured.retain(|item| item.id != id);
                self.captured_selected.remove(&id);
                self.enqueue(vec![id], "browser", false);
            }
            browse::BrowseAction::EnqueueAll => {
                let ids: Vec<String> = self.captured.iter().map(|item| item.id.clone()).collect();
                self.clear_captured();
                self.enqueue(ids, "browser", false);
            }
            browse::BrowseAction::EnqueueSelected => {
                let ids: Vec<String> = self
                    .captured
                    .iter()
                    .filter(|item| self.captured_selected.contains(&item.id))
                    .map(|item| item.id.clone())
                    .collect();
                self.captured
                    .retain(|item| !self.captured_selected.contains(&item.id));
                self.captured_selected.clear();
                self.enqueue(ids, "browser", false);
            }
            browse::BrowseAction::ToggleSelect(id) => {
                if !self.captured_selected.insert(id.clone()) {
                    self.captured_selected.remove(&id);
                }
            }
            browse::BrowseAction::ClearCaptured => self.clear_captured(),
        }
    }

    fn handle_drop(&mut self, context: &egui::Context) {
        let hovered = context.input(|input| input.raw.hovered_files.clone());
        self.drag_hover = !hovered.is_empty();

        let dropped = context.input(|input| input.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }

        self.drag_hover = false;
        if self.closing {
            return;
        }

        let mut text = String::new();
        for file in &dropped {
            text.push_str(&dropped_file_text(file));
            text.push('\n');
        }

        let ids = parse_workshop_ids(&text);
        if ids.is_empty() {
            let error = FriendlyError::new(
                FailureKind::InvalidItem,
                "No Workshop link found",
                "The dropped item did not contain a Steam Workshop link or numeric ID.",
                Some(
                    "Drop a Steam Community workshop link, a steam:// link, or a text file \
                     containing one."
                        .to_string(),
                ),
            );
            self.push_log(
                LogLevel::Warning,
                "Drop",
                "Dropped content did not contain a workshop ID.",
            );
            self.show_error_toast(&error, None);
            return;
        }

        self.enqueue(ids, "drop", false);
    }

    fn handle_queue_action(&mut self, context: &egui::Context, action: queue::QueueAction) {
        match action {
            queue::QueueAction::Cancel(job_id) => self.cancel_job(job_id),
            queue::QueueAction::Retry(job_id) => self.restart_job(job_id),
            queue::QueueAction::Remove(job_id) => self.remove_job(job_id),
            queue::QueueAction::OpenFolder(path) => self.open_folder(&path),
            queue::QueueAction::OpenWorkshop(id) => self.open_workshop_page(&id),
            queue::QueueAction::CopyId(id) => self.copy_workshop_id(context, &id),
            queue::QueueAction::ClearFinished => self.clear_finished(),
            queue::QueueAction::RetryFailed => self.retry_failed_jobs(),
            queue::QueueAction::TogglePause => self.toggle_pause(),
        }
    }

    /// Flips the pause switch. A running job always finishes; only the start of
    /// the next job waits.
    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        self.pause_flag.store(self.paused, Ordering::Relaxed);
        self.push_log(
            LogLevel::Info,
            "Queue",
            if self.paused {
                "Queue paused; the running job continues."
            } else {
                "Queue resumed."
            },
        );
    }

    fn retry_failed_jobs(&mut self) {
        let failed: Vec<u64> = self
            .queue
            .iter()
            .filter(|item| matches!(item.status, QueueStatus::Failed | QueueStatus::Cancelled))
            .map(|item| item.job_id)
            .collect();

        for job_id in failed {
            self.restart_job(job_id);
        }
    }

    fn handle_history_action(&mut self, context: &egui::Context, action: history::HistoryAction) {
        match action {
            history::HistoryAction::OpenFolder(path) => self.open_folder(&path),
            history::HistoryAction::Retry(workshop_id) => {
                self.enqueue(vec![workshop_id], "history", true);
            }
            history::HistoryAction::Clear => {
                if !self.history.is_empty() {
                    self.history.clear();
                    self.history_previews.clear();
                    self.push_log(LogLevel::Info, "History", "Cleared download history.");
                    self.push_toast(
                        ToastKind::Info,
                        "History cleared",
                        "Previously recorded downloads were removed from this list.",
                        None,
                    );
                }
            }
            history::HistoryAction::OpenWorkshop(id) => self.open_workshop_page(&id),
            history::HistoryAction::CopyId(id) => self.copy_workshop_id(context, &id),
        }
    }

    fn open_workshop_page(&mut self, workshop_id: &str) {
        let url = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={workshop_id}");
        match open_in_browser(&url) {
            Ok(()) => {
                self.push_log(
                    LogLevel::Info,
                    "Workshop",
                    format!("Opened workshop page for #{workshop_id} in browser"),
                );
            }
            Err(error) => {
                self.push_log(
                    LogLevel::Warning,
                    "Workshop",
                    format!("Could not open browser: {error}"),
                );
            }
        }
    }

    fn copy_workshop_id(&mut self, context: &egui::Context, workshop_id: &str) {
        context.copy_text(workshop_id.to_string());
        self.push_toast(
            ToastKind::Info,
            "Copied ID",
            format!("Workshop ID #{workshop_id} copied to clipboard."),
            None,
        );
    }

    fn handle_header_action(&mut self, action: header::HeaderAction) {
        match action {
            header::HeaderAction::ToggleTheme => {
                let target = self.theme.toggled();
                self.theme = target;
                self.theme_preference = ThemePreference::from_mode(target);
            }
            header::HeaderAction::ToggleLogs => {
                self.log_visible = !self.log_visible;
            }
            header::HeaderAction::OpenSettings => {
                self.tab = Tab::Settings;
            }
            header::HeaderAction::OpenMyProjects => self.open_myprojects(),
        }
    }

    fn forget_saved_password(&mut self) {
        let username = self.settings.username.trim().to_string();
        if username.is_empty() {
            return;
        }

        match credentials::delete_password(&username) {
            Ok(()) => self.push_log(
                LogLevel::Success,
                "Settings",
                "Removed the saved password from Windows Credential Manager.",
            ),
            Err(error) => self.push_log(
                LogLevel::Warning,
                "Settings",
                format!("Could not remove the saved password: {error:#}"),
            ),
        }

        // A password that fell back to config.toml must go too, or the next
        // download would find it again.
        let mut file = self.config_file.clone();
        file.password = None;
        match config::save_file(&self.config_path, &file) {
            Ok(()) => {
                self.config_file = file;
                self.settings.password.clear();
                self.saved_settings.password.clear();
                match self.refresh_resolved_config() {
                    Ok(_) => {
                        self.push_toast(
                            ToastKind::Success,
                            "Saved password removed",
                            "The next download will ask for the password again.",
                            None,
                        );
                    }
                    Err(error) => self.show_error_toast(&error, Some(ToastAction::OpenSettings)),
                }
            }
            Err(error) => self.show_error_toast(&friendly_anyhow(&error), None),
        }
    }

    fn handle_settings_action(&mut self, action: settings::SettingsAction) {
        match action {
            settings::SettingsAction::Save => self.save_settings(),
            settings::SettingsAction::Test => self.test_settings(),
            settings::SettingsAction::Reload => self.reload_settings(),
            settings::SettingsAction::Revert => {
                self.settings = self.saved_settings.clone();
                self.settings_test = TestState::None;
                self.push_log(LogLevel::Info, "Settings", "Reverted unsaved changes.");
            }
            settings::SettingsAction::OpenConfig => self.open_config_file(),
            settings::SettingsAction::PickDepot => self.pick_depot_executable(),
            settings::SettingsAction::PickProjects => self.pick_myprojects_folder(),
            settings::SettingsAction::RevealDepot => {
                let base = self.config_path.parent().unwrap_or_else(|| Path::new("."));
                let path = config::resolve_path(base, self.settings.depot_downloader_path.trim());
                self.reveal_file(&path);
            }
            settings::SettingsAction::RevealProjects => {
                let base = self.config_path.parent().unwrap_or_else(|| Path::new("."));
                let path = config::resolve_path(base, self.settings.myprojects_path.trim());
                self.open_folder(&path);
            }
            settings::SettingsAction::ForgetPassword => self.forget_saved_password(),
        }
    }

    fn handle_log_action(&mut self, context: &egui::Context, action: logs::LogAction) {
        match action {
            logs::LogAction::Copy => {
                let mut text = String::new();
                for entry in self
                    .logs
                    .iter()
                    .filter(|entry| self.log_filter.accepts(entry.level))
                {
                    text.push_str(&entry.source);
                    text.push_str(": ");
                    text.push_str(&entry.message);
                    text.push('\n');
                }
                context.copy_text(text);
                self.push_toast(
                    ToastKind::Info,
                    i18n::t("toast.copied"),
                    "The activity log is on the clipboard.",
                    None,
                );
            }
            logs::LogAction::Save => self.save_log(),
            logs::LogAction::Clear => {
                self.logs.clear();
            }
            logs::LogAction::Hide => {
                self.log_visible = false;
            }
        }
    }

    /// Writes the full log next to config.toml and tells the user where.
    fn save_log(&mut self) {
        let mut text = String::new();
        for entry in &self.logs {
            text.push_str(&entry.source);
            text.push_str(": ");
            text.push_str(&entry.message);
            text.push('\n');
        }

        let folder = self
            .config_path
            .parent()
            .filter(|path| path.is_dir())
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir);
        let path = folder.join(format!("wallpaper-workshop-log-{}.txt", now_unix_seconds()));

        match fs::write(&path, text) {
            Ok(()) => {
                self.push_log(
                    LogLevel::Info,
                    "Activity",
                    format!("Saved the activity log to `{}`", path.display()),
                );
                self.push_toast(
                    ToastKind::Success,
                    "Log saved",
                    path.display().to_string(),
                    None,
                );
            }
            Err(error) => {
                self.show_error_toast(&friendly_anyhow(&anyhow::Error::new(error)), None);
            }
        }
    }

    fn handle_toast_response(&mut self, response: toasts::ToastResponse) {
        match response {
            toasts::ToastResponse::Dismiss(toast_id) => {
                self.toasts.retain(|toast| toast.id != toast_id);
            }
            toasts::ToastResponse::Action { toast_id, action } => {
                self.toasts.retain(|toast| toast.id != toast_id);
                match action {
                    ToastAction::OpenFolder(path) => self.open_folder(&path),
                    ToastAction::Retry(workshop_id) => {
                        if let Some(item) = self.queue.iter().find(|item| {
                            item.workshop_id == workshop_id
                                && matches!(
                                    item.status,
                                    QueueStatus::Failed | QueueStatus::Cancelled
                                )
                        }) {
                            let job_id = item.job_id;
                            self.restart_job(job_id);
                        } else {
                            self.enqueue(vec![workshop_id], "toast", true);
                        }
                    }
                    ToastAction::OpenSettings => {
                        self.tab = Tab::Settings;
                    }
                }
            }
        }
    }

    fn test_settings(&mut self) {
        let file = self.settings.to_config_file();
        match resolve_config_file(&file, &self.config_path) {
            Ok(resolved) => {
                if let Err(error) = resolved.validate_myprojects_writable() {
                    let message = format!("{error:#}");
                    self.settings_test = TestState::Err(message.clone());
                    self.push_log(LogLevel::Error, "Settings", message);
                    return;
                }

                let has_username = resolved.username.is_some();
                let has_password = resolved.password.is_some();

                if has_username && has_password {
                    self.settings_test = TestState::Ok(
                        "Paths are valid and a username/password are set. The actual Steam \
                         login is checked on the first download."
                            .to_string(),
                    );
                } else if has_username {
                    self.settings_test = TestState::Warning(
                        "Paths are valid, but no password is set. The GUI pipes the password \
                         and any Steam Guard code through stdin; without a password it cannot \
                         answer either prompt. Use the CLI or save a password."
                            .to_string(),
                    );
                } else if has_password {
                    self.settings_test = TestState::Err(
                        "A password is set without a username. Add a username or clear the \
                         password."
                            .to_string(),
                    );
                } else {
                    self.settings_test = TestState::Warning(
                        "Paths are valid. Anonymous sessions usually cannot download a paid \
                         app's workshop items (AccessDenied). Add an account that owns Wallpaper \
                         Engine if downloads fail."
                            .to_string(),
                    );
                }

                self.push_log(LogLevel::Info, "Settings", "Configuration test passed.");
            }
            Err(error) => {
                let message = format!("{error:#}");
                self.settings_test = TestState::Err(message.clone());
                self.push_log(LogLevel::Error, "Settings", message);
            }
        }
    }

    fn save_settings(&mut self) {
        let mut file = self.settings.to_config_file();
        let resolved = match resolve_config_file(&file, &self.config_path) {
            Ok(resolved) => resolved,
            Err(error) => {
                let message = format!("{error:#}");
                self.settings_test = TestState::Err(message.clone());
                self.push_log(LogLevel::Error, "Settings", message.clone());
                let friendly = friendly_anyhow(&error);
                self.show_error_toast(&friendly, None);
                return;
            }
        };

        if let Err(error) = resolved.validate_myprojects_writable() {
            let message = format!("{error:#}");
            self.settings_test = TestState::Err(message.clone());
            self.push_log(LogLevel::Error, "Settings", message);
            self.show_error_toast(&friendly_anyhow(&error), None);
            return;
        }

        // Keep the password out of config.toml when the OS credential store
        // accepts it. Plain text in the file stays the fallback.
        let typed_password = file.password.clone();
        let mut password_saved = false;
        if let (Some(username), Some(password)) =
            (file.username.as_deref(), file.password.as_deref())
        {
            match credentials::save_password(username, password) {
                Ok(()) => {
                    file.password = None;
                    password_saved = true;
                    self.push_log(
                        LogLevel::Info,
                        "Settings",
                        "Steam password saved to Windows Credential Manager.",
                    );
                }
                Err(error) => {
                    self.push_log(
                        LogLevel::Warning,
                        "Settings",
                        format!(
                            "Could not save the password to Windows Credential Manager; keeping it in config.toml: {error:#}"
                        ),
                    );
                }
            }
        }

        match config::save_file(&self.config_path, &file) {
            Ok(()) => {
                self.config_file = match config::read_file(&self.config_path) {
                    Ok(saved) => saved,
                    Err(_) => file,
                };
                self.settings = SettingsDraft::from_config_file(&self.config_file);
                self.saved_settings = self.settings.clone();
                if password_saved {
                    self.settings.password = typed_password.unwrap_or_default();
                    self.saved_settings = self.settings.clone();
                }
                self.set_config(Some(resolved));
                self.config_error = None;
                self.settings_test = TestState::Ok(
                    "Settings saved and paths validated. New downloads use them immediately."
                        .to_string(),
                );
                self.push_log(
                    LogLevel::Success,
                    "Settings",
                    format!("Saved configuration to `{}`", self.config_path.display()),
                );
                self.push_toast(
                    ToastKind::Success,
                    "Settings saved",
                    "New downloads will use the updated configuration.",
                    None,
                );
            }
            Err(error) => {
                let message = format!("{error:#}");
                self.settings_test = TestState::Err(message.clone());
                self.push_log(LogLevel::Error, "Settings", message);
                let friendly = friendly_anyhow(&error);
                self.show_error_toast(&friendly, None);
            }
        }
    }

    fn reload_settings(&mut self) {
        match config::read_file(&self.config_path) {
            Ok(file) => {
                self.config_file = file.clone();
                self.settings = SettingsDraft::from_config_file(&file);
                self.saved_settings = self.settings.clone();
                self.settings_test = TestState::None;

                match resolve_config_file(&file, &self.config_path) {
                    Ok(resolved) => {
                        self.set_config(Some(resolved));
                        self.config_error = None;
                        self.push_log(
                            LogLevel::Success,
                            "Settings",
                            format!(
                                "Reloaded configuration from `{}`",
                                self.config_path.display()
                            ),
                        );
                    }
                    Err(error) => {
                        let friendly = friendly_anyhow(&error);
                        self.set_config(None);
                        self.config_error = Some(friendly);
                        self.push_log(
                            LogLevel::Warning,
                            "Settings",
                            format!("Configuration reloaded but needs attention: {error:#}"),
                        );
                    }
                }
            }
            Err(error) => {
                let message = format!("{error:#}");
                let friendly = friendly_anyhow(&error);
                self.config_error = Some(friendly);
                self.settings_test = TestState::Err(message.clone());
                self.push_log(LogLevel::Error, "Settings", message);
            }
        }
    }

    fn open_myprojects(&mut self) {
        match self.refresh_resolved_config() {
            Ok(config) => self.open_folder(&config.myprojects_path),
            Err(error) => {
                self.tab = Tab::Settings;
                self.show_error_toast(&error, Some(ToastAction::OpenSettings));
            }
        }
    }

    fn pick_depot_executable(&mut self) {
        let base = self.config_path.parent().unwrap_or_else(|| Path::new("."));
        let current = config::resolve_path(base, &self.settings.depot_downloader_path);
        let mut dialog = rfd::FileDialog::new()
            .set_title("Select DepotDownloaderMod.exe")
            .add_filter("Executable", &["exe"]);
        if let Some(directory) = current.parent().filter(|path| path.is_dir()) {
            dialog = dialog.set_directory(directory);
        } else if base.is_dir() {
            dialog = dialog.set_directory(base);
        }

        if let Some(path) = dialog.pick_file() {
            self.settings.depot_downloader_path = path.display().to_string();
        }
    }

    fn pick_myprojects_folder(&mut self) {
        let base = self.config_path.parent().unwrap_or_else(|| Path::new("."));
        let current = config::resolve_path(base, &self.settings.myprojects_path);
        let mut dialog =
            rfd::FileDialog::new().set_title("Select Wallpaper Engine myprojects folder");
        if current.is_dir() {
            dialog = dialog.set_directory(&current);
        } else if base.is_dir() {
            dialog = dialog.set_directory(base);
        }

        if let Some(path) = dialog.pick_folder() {
            self.settings.myprojects_path = path.display().to_string();
        }
    }

    fn refresh_installed(&mut self) {
        let root = self
            .config
            .as_ref()
            .map(|config| config.myprojects_path.clone())
            .filter(|path| !path.as_os_str().is_empty());

        if self.installed_root != root {
            self.installed_previews.clear();
            self.installed_items.clear();
        }
        self.installed_root = root.clone();
        self.installed_error = None;
        self.installed_generation = self.installed_generation.wrapping_add(1);
        let generation = self.installed_generation;

        // A large myprojects folder takes seconds to walk, so the scan runs on
        // a worker and the tiles refresh when it reports back.
        match root {
            Some(root) => {
                let (sender, receiver) = mpsc::channel();
                thread::spawn(move || {
                    let _ = sender.send(installed::scan(&root));
                });
                self.installed_scan = Some((generation, receiver));
            }
            None => {
                self.installed_scan = None;
                self.installed_items.clear();
                self.installed_error =
                    Some("Set the myprojects folder in Settings first.".to_string());
            }
        }

        self.installed_loaded_for = self.installed_root.clone();
    }

    fn poll_installed_scan(&mut self) {
        let Some((generation, receiver)) = &self.installed_scan else {
            return;
        };
        let generation = *generation;
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.installed_scan = None;
                return;
            }
        };
        self.installed_scan = None;
        if generation != self.installed_generation {
            return;
        }
        match result {
            Ok(items) => self.installed_items = items,
            Err(error) => self.installed_error = Some(error),
        }
    }

    fn ensure_installed_loaded(&mut self) {
        let root = self
            .config
            .as_ref()
            .map(|config| config.myprojects_path.clone())
            .filter(|path| !path.as_os_str().is_empty());
        if self.installed_loaded_for != root || (root.is_none() && self.installed_error.is_none()) {
            self.refresh_installed();
        }
    }

    fn draw_installed(&mut self, ui: &mut egui::Ui, context: &egui::Context, palette: &Palette) {
        self.ensure_installed_loaded();
        let root = self.installed_root.clone();
        let error = self.installed_error.clone();
        let view = installed_tab::InstalledView {
            items: &self.installed_items,
            previews: &mut self.installed_previews,
            error: error.as_deref(),
            root: root.as_deref(),
            search: &mut self.installed_search,
            sort: &mut self.installed_sort,
        };
        if let Some(action) = installed_tab::show(ui, view, palette) {
            self.handle_installed_action(context, action);
        }
    }

    fn handle_installed_action(
        &mut self,
        _context: &egui::Context,
        action: installed_tab::InstalledAction,
    ) {
        match action {
            installed_tab::InstalledAction::OpenFolder(path) => self.open_folder(&path),
            installed_tab::InstalledAction::OpenRoot => {
                if let Some(root) = self.installed_root.clone() {
                    self.open_folder(&root);
                }
            }
            installed_tab::InstalledAction::Delete(path) => {
                self.installed_delete_confirm = Some(path);
            }
            installed_tab::InstalledAction::OpenWorkshop(id) => self.open_workshop_page(&id),
            installed_tab::InstalledAction::Refresh => self.refresh_installed(),
        }
    }

    fn draw_installed_delete_confirm(&mut self, context: &egui::Context, palette: &Palette) {
        let Some(path) = self.installed_delete_confirm.clone() else {
            return;
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());

        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Delete wallpaper")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                ui.set_width(340.0);
                ui.label(
                    RichText::new(i18n::t("dialog.delete_title"))
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(&name).size(12.5).color(palette.text));
                ui.label(
                    RichText::new(i18n::t("dialog.delete_body"))
                        .size(11.5)
                        .color(palette.muted),
                );
                ui.label(
                    RichText::new(path.display().to_string())
                        .size(11.0)
                        .color(palette.muted),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let delete = ui.add(
                        Button::new(
                            RichText::new(i18n::t("dialog.delete_confirm"))
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(palette.error)
                        .stroke(Stroke::NONE),
                    );
                    if delete.clicked() {
                        confirm = true;
                    }
                    if ui.button(i18n::t("common.cancel")).clicked() {
                        cancel = true;
                    }
                });
            });

        if confirm {
            self.installed_delete_confirm = None;
            self.delete_installed_item(&path);
        } else if cancel {
            self.installed_delete_confirm = None;
        }
    }

    fn delete_installed_item(&mut self, path: &Path) {
        let Some(root) = self.installed_root.clone() else {
            self.installed_delete_error("No myprojects folder is configured.".to_string());
            return;
        };
        if path.parent() != Some(root.as_path()) || !path.is_dir() {
            self.installed_delete_error(format!(
                "`{}` is not a direct wallpaper folder inside myprojects.",
                path.display()
            ));
            return;
        }

        match trash::delete(path) {
            Ok(()) => {
                self.installed_items.retain(|item| item.path != path);
                self.installed_previews.remove(path);
                for entry in &mut self.history {
                    if entry.target.as_deref() == Some(path) {
                        entry.installed = false;
                        entry.message = Some("Deleted from the Installed tab".to_string());
                    }
                }
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                self.push_log(
                    LogLevel::Success,
                    "Installed",
                    format!("Moved `{}` to the Recycle Bin", path.display()),
                );
                self.push_toast(
                    ToastKind::Success,
                    i18n::t("toast.deleted_title"),
                    format!("`{name}` can be restored from the Recycle Bin."),
                    None,
                );
                self.refresh_installed();
            }
            Err(error) => {
                self.installed_delete_error(format!(
                    "Could not delete `{}`: {error}. Close Wallpaper Engine and try again.",
                    path.display()
                ));
            }
        }
    }

    fn installed_delete_error(&mut self, detail: String) {
        let error = FriendlyError::new(
            FailureKind::Disk,
            "Could not delete wallpaper",
            detail,
            Some("Close Wallpaper Engine if the folder is in use.".to_string()),
        );
        self.push_log(
            LogLevel::Error,
            "Installed",
            format!("{}: {}", error.title, single_line(&error.detail)),
        );
        self.show_error_toast(&error, None);
    }

    fn open_folder(&mut self, path: &Path) {
        match open_in_explorer(path) {
            Ok(()) => {}
            Err(message) => self.folder_error(message),
        }
    }

    /// Opens Explorer with the file already selected.
    fn reveal_file(&mut self, path: &Path) {
        let Ok(absolute) = explorer_argument(path) else {
            self.open_folder(path.parent().unwrap_or(path));
            return;
        };
        let mut command = Command::new("explorer");
        command.arg(format!("/select,{}", absolute.display()));
        match command.spawn() {
            Ok(_) => {}
            Err(message) => self.folder_error(format!("Explorer could not be started: {message}")),
        }
    }

    fn folder_error(&mut self, message: String) {
        let error = FriendlyError::new(
            FailureKind::Disk,
            "Could not open folder",
            message,
            Some("Check that the path still exists and try again.".to_string()),
        );
        self.push_log(
            LogLevel::Error,
            "Explorer",
            format!("{}: {}", error.title, single_line(&error.detail)),
        );
        self.show_error_toast(&error, None);
    }

    fn open_config_file(&mut self) {
        match Command::new("notepad").arg(&self.config_path).spawn() {
            Ok(_) => {
                self.push_log(
                    LogLevel::Info,
                    "Settings",
                    format!("Opened `{}` in Notepad", self.config_path.display()),
                );
            }
            Err(error) => {
                let friendly = FriendlyError::new(
                    FailureKind::Settings,
                    "Could not open config.toml",
                    format!("Notepad could not be started: {error}"),
                    Some(format!(
                        "Open `{}` manually with a text editor.",
                        self.config_path.display()
                    )),
                );
                self.show_error_toast(&friendly, None);
            }
        }
    }

    fn poll_health(&mut self) {
        while let Ok(report) = self.health_events.try_recv() {
            for check in report.problems() {
                self.push_log(
                    LogLevel::Warning,
                    "Health",
                    format!("{}: {}", check.label, check.detail),
                );
            }
            self.health = Some(report);
        }
    }

    fn draw_health_strip(&mut self, context: &egui::Context, palette: &Palette) {
        let Some(report) = self.health.clone() else {
            return;
        };
        let mut open_settings = false;

        egui::TopBottomPanel::top("health_strip")
            .frame(
                Frame::new()
                    .fill(palette.panel)
                    .inner_margin(Margin::symmetric(18, 5)),
            )
            .show(context, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if report.all_ok() {
                        widgets::badge(ui, i18n::t("health.all_ok"), palette.success);
                    } else {
                        for check in &report.checks {
                            let (color, text) = if check.ok {
                                (palette.success, format!("{} ok", check.label))
                            } else {
                                (palette.error, check.label.to_string())
                            };
                            let response = ui
                                .add(egui::Label::new(
                                    RichText::new(text).size(11.0).color(color),
                                ))
                                .on_hover_text(&check.detail);
                            let clickable = matches!(
                                check.fix,
                                HealthFix::Settings
                                    | HealthFix::InstallDotnet
                                    | HealthFix::InstallWebview2
                            );
                            if clickable {
                                let response = response
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .interact(egui::Sense::click());
                                if response.clicked() {
                                    match check.fix {
                                        HealthFix::Settings => open_settings = true,
                                        HealthFix::InstallDotnet => {
                                            let _ = open_in_browser(
                                                "https://dotnet.microsoft.com/download/dotnet/9.0",
                                            );
                                        }
                                        HealthFix::InstallWebview2 => {
                                            let _ = open_in_browser(
                                                "https://developer.microsoft.com/microsoft-edge/webview2/",
                                            );
                                        }
                                        HealthFix::None => {}
                                    }
                                }
                            }
                        }
                        if ui.small_button(i18n::t("health.fix")).clicked() {
                            open_settings = true;
                        }
                    }
                });
            });

        if open_settings {
            self.tab = Tab::Settings;
        }
    }

    /// Global keyboard layer. Text fields keep their own editing keys; only
    /// shortcuts that egui has not consumed fire here.
    fn handle_keyboard(&mut self, context: &egui::Context) {
        let escape = context.input(|input| input.key_pressed(egui::Key::Escape));
        if escape {
            if self.steam_guard.is_some() {
                if let Some(prompt) = self.steam_guard.take() {
                    self.cancel_job(prompt.job_id);
                }
                return;
            }
            if self.installed_delete_confirm.is_some() {
                self.installed_delete_confirm = None;
                return;
            }
            if !self.shortcut_prompted {
                self.shortcut_prompted = true;
                return;
            }
            if self.update_info.is_some() {
                self.cancel_update();
                return;
            }
            if self.close_dialog {
                self.close_dialog = false;
                return;
            }
        }

        if context.wants_keyboard_input() {
            return;
        }

        let (open_browser, focus_link, focus_history, open_settings, paste) =
            context.input(|input| {
                let command = input.modifiers.command;
                let paste = input.events.iter().rev().find_map(|event| match event {
                    egui::Event::Paste(text) => Some(text.clone()),
                    _ => None,
                });
                (
                    command && input.key_pressed(egui::Key::O),
                    command && input.key_pressed(egui::Key::L),
                    command && input.key_pressed(egui::Key::F),
                    command
                        && (input.key_pressed(egui::Key::Comma) || input.key_pressed(egui::Key::S)),
                    paste,
                )
            });

        if open_browser {
            self.handle_browse_action(browse::BrowseAction::OpenBrowser);
        }
        if focus_link {
            self.tab = Tab::Queue;
            self.focus_url = true;
        }
        if focus_history {
            self.tab = Tab::History;
        }
        if open_settings {
            if self.tab == Tab::Settings {
                self.save_settings();
            } else {
                self.tab = Tab::Settings;
            }
        }
        if let Some(text) = paste {
            let ids = parse_workshop_ids(&text);
            if !ids.is_empty() {
                self.enqueue(ids, "paste", false);
            }
        }
    }

    /// Keeps the window title and the Windows taskbar progress in step with
    /// the queue. Title updates only on change; taskbar calls only when the
    /// fraction actually moved.
    fn update_window_chrome(&mut self, context: &egui::Context, frame: &mut eframe::Frame) {
        if self.taskbar.is_none() {
            self.taskbar = Some(TaskbarProgress::new(frame));
        }

        let active: Vec<&QueueItem> = self
            .queue
            .iter()
            .filter(|item| item.status.is_active())
            .collect();
        let running = active
            .iter()
            .find(|item| item.status == QueueStatus::Downloading)
            .copied();

        let title = if !active.is_empty() {
            format!("{} downloading - Wallpaper Workshop", active.len())
        } else {
            "Wallpaper Workshop".to_string()
        };
        if title != self.last_title {
            context.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }

        let now = context.input(|input| input.time);
        let (state, fraction) = if let Some(item) = running {
            (ProgressState::Normal, item.progress)
        } else if !active.is_empty() {
            (ProgressState::Paused, 0.0)
        } else if now < self.taskbar_error_until {
            (ProgressState::Error, 1.0)
        } else {
            (ProgressState::None, 0.0)
        };

        let bucket = (fraction.clamp(0.0, 1.0) * 1_000.0) as u32;
        if self.last_progress != (state, bucket) {
            if let Some(taskbar) = &mut self.taskbar {
                taskbar.set(state, Some(fraction));
            }
            self.last_progress = (state, bucket);
        }
    }

    fn draw(&mut self, context: &egui::Context) {
        let resolved_theme = self.theme_preference.resolve(context.system_theme());
        if self.theme != resolved_theme {
            self.theme = resolved_theme;
        }
        let palette = theme::palette(self.theme);

        egui::TopBottomPanel::top("app_header")
            .frame(
                Frame::new()
                    .fill(palette.panel)
                    .inner_margin(Margin::symmetric(18, 10)),
            )
            .show(context, |ui| {
                let action = header::show(
                    ui,
                    header::HeaderState {
                        theme: self.theme,
                        theme_follows_system: self.theme_preference == ThemePreference::System,
                        active_jobs: self.active_jobs(),
                        log_visible: self.log_visible,
                        logo: &self.logo,
                        myprojects: self
                            .config
                            .as_ref()
                            .map(|config| config.myprojects_path.as_path()),
                    },
                    &palette,
                );
                if let Some(action) = action {
                    self.handle_header_action(action);
                }
                ui.add_space(2.0);
                ui.separator();
            });

        self.draw_health_strip(context, &palette);

        if self.log_visible {
            egui::TopBottomPanel::bottom("activity_panel")
                .resizable(true)
                .default_height(190.0)
                .min_height(80.0)
                .frame(
                    Frame::new()
                        .fill(palette.panel)
                        .inner_margin(Margin::symmetric(16, 10)),
                )
                .show(context, |ui| {
                    let action = logs::show(
                        ui,
                        &self.logs,
                        &mut self.auto_scroll,
                        &mut self.log_filter,
                        &palette,
                    );
                    if let Some(action) = action {
                        self.handle_log_action(context, action);
                    }
                });
        } else {
            egui::TopBottomPanel::bottom("activity_collapsed")
                .exact_height(42.0)
                .frame(
                    Frame::new()
                        .fill(palette.panel)
                        .inner_margin(Margin::symmetric(16, 6)),
                )
                .show(context, |ui| {
                    if logs::show_collapsed(ui, self.logs.len(), &palette) {
                        self.log_visible = true;
                    }
                });
        }

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(palette.bg)
                    .inner_margin(Margin::symmetric(20, 12)),
            )
            .show(context, |ui| {
                self.draw_tabs(ui, &palette);
                ui.add_space(6.0);

                match self.tab {
                    Tab::Queue => self.draw_queue(ui, context, &palette),
                    Tab::History => self.draw_history(ui, context, &palette),
                    Tab::Browse => self.draw_browse(ui, context, &palette),
                    Tab::Installed => self.draw_installed(ui, context, &palette),
                    Tab::Settings => self.draw_settings(ui, &palette),
                }
            });

        let responses = toasts::show(context, &self.toasts, &palette);
        for response in responses {
            self.handle_toast_response(response);
        }

        self.draw_steam_guard(context, &palette);
        self.draw_installed_delete_confirm(context, &palette);
        self.draw_close_dialog(context, &palette);

        if self.drag_hover {
            drag_overlay::show(context, &palette);
        }

        self.draw_update_prompt(context, &palette);
        if self.update_info.is_none() {
            self.draw_shortcut_prompt(context, &palette);
        }
    }

    fn draw_tabs(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        ui.horizontal(|ui| {
            Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(egui::CornerRadius::same(9))
                .inner_margin(Margin::symmetric(4, 4))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);

                    let queue_badge = if !self.queue.is_empty() {
                        Some(self.queue.len().to_string())
                    } else {
                        None
                    };
                    if widgets::tab_button(
                        ui,
                        self.tab == Tab::Queue,
                        Tab::Queue.label(),
                        queue_badge.as_deref(),
                        palette,
                    ) {
                        self.tab = Tab::Queue;
                    }

                    let history_badge = if !self.history.is_empty() {
                        Some(self.history.len().to_string())
                    } else {
                        None
                    };
                    if widgets::tab_button(
                        ui,
                        self.tab == Tab::History,
                        Tab::History.label(),
                        history_badge.as_deref(),
                        palette,
                    ) {
                        self.tab = Tab::History;
                    }

                    let browse_badge = if !self.captured.is_empty() {
                        Some(self.captured.len().to_string())
                    } else if self.browser.as_ref().is_some_and(|b| b.is_alive()) {
                        Some("open".to_string())
                    } else {
                        None
                    };
                    if widgets::tab_button(
                        ui,
                        self.tab == Tab::Browse,
                        Tab::Browse.label(),
                        browse_badge.as_deref(),
                        palette,
                    ) {
                        self.tab = Tab::Browse;
                    }

                    let installed_badge = if self.installed_items.is_empty() {
                        None
                    } else {
                        Some(self.installed_items.len().to_string())
                    };
                    if widgets::tab_button(
                        ui,
                        self.tab == Tab::Installed,
                        Tab::Installed.label(),
                        installed_badge.as_deref(),
                        palette,
                    ) {
                        self.tab = Tab::Installed;
                        self.refresh_installed();
                    }
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let active = self.active_jobs();
                if active > 0 {
                    widgets::badge(ui, &format!("{active} downloading"), palette.accent);
                }
            });
        });
        ui.add_space(4.0);
    }

    fn draw_queue(&mut self, ui: &mut egui::Ui, context: &egui::Context, palette: &Palette) {
        if let Some(message) = self.bridge_error.clone() {
            widgets::callout(
                ui,
                palette.error,
                "Background worker unavailable",
                &message,
                palette,
            );
            ui.add_space(8.0);
        }

        self.draw_input(ui, palette);
        ui.add_space(6.0);

        let total = self.queue.len();
        let finished = self
            .queue
            .iter()
            .filter(|item| !item.status.is_active())
            .count();
        let failed = self
            .queue
            .iter()
            .filter(|item| matches!(item.status, QueueStatus::Failed | QueueStatus::Cancelled))
            .count();

        if let Some(action) = queue::toolbar(
            ui,
            queue::QueueToolbar {
                total,
                finished,
                failed,
                paused: self.paused,
            },
            palette,
        ) {
            self.handle_queue_action(context, action);
        }

        ui.add_space(4.0);

        egui::ScrollArea::vertical()
            .id_salt("queue_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(action) = queue::show(ui, &self.queue, palette, self.animation_time) {
                    self.handle_queue_action(context, action);
                }
            });
    }

    fn draw_input(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let mut submit = false;
        let detected_ids = parse_workshop_ids(&self.url_input);
        let count = detected_ids.len();

        widgets::card_frame(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(i18n::t("queue.add_title"))
                        .size(15.0)
                        .strong()
                        .color(palette.text),
                );
                if count > 0 {
                    let text = if count == 1 {
                        i18n::t("queue.detected_one").replace("{}", &detected_ids[0])
                    } else {
                        i18n::t("queue.detected_many").replace("{}", &count.to_string())
                    };
                    widgets::badge(ui, &text, palette.success);
                }
            });
            ui.label(
                RichText::new(
                    "Paste a Steam Community link, a steam:// link, or a numeric \
                     Workshop ID.",
                )
                .size(11.5)
                .color(palette.muted),
            );
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                let button_width = 126.0;
                let has_text = !self.url_input.is_empty();
                let clear_width = if has_text { 52.0 } else { 0.0 };
                let input_width =
                    (ui.available_width() - button_width - clear_width - 12.0).max(160.0);
                let focus = std::mem::take(&mut self.focus_url);

                let response = ui.add_sized(
                    [input_width, 32.0],
                    TextEdit::singleline(&mut self.url_input)
                        .id(Id::new("workshop_input"))
                        .hint_text(i18n::t("queue.placeholder")),
                );
                if focus {
                    response.request_focus();
                }
                if response.changed() {
                    self.input_error = None;
                }
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }

                if has_text
                    && ui
                        .button(i18n::t("common.clear"))
                        .on_hover_text(i18n::t("queue.clear_input"))
                        .clicked()
                {
                    self.url_input.clear();
                    self.input_error = None;
                }

                let btn_text = if count > 1 {
                    i18n::t("queue.add_many").replace("{}", &count.to_string())
                } else {
                    i18n::t("queue.add").to_string()
                };

                let add = ui.add(
                    Button::new(RichText::new(btn_text).strong().color(Color32::WHITE))
                        .fill(palette.accent)
                        .stroke(Stroke::NONE)
                        .min_size(Vec2::new(button_width, 32.0)),
                );
                if add.clicked() {
                    submit = true;
                }
            });

            if let Some(error) = &self.input_error {
                ui.label(RichText::new(error).size(11.5).color(palette.error));
            }

            ui.label(
                RichText::new(
                    "Tip: you can drag a link, a URL shortcut, or a text file \
                     anywhere onto this window.",
                )
                .size(11.0)
                .color(palette.muted),
            );
        });

        if submit {
            self.add_from_input();
        }
    }

    fn draw_history(&mut self, ui: &mut egui::Ui, context: &egui::Context, palette: &Palette) {
        egui::ScrollArea::vertical()
            .id_salt("history_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let action = history::show(
                    ui,
                    history::HistoryView {
                        entries: &self.history,
                        search: &mut self.history_search,
                        filter: &mut self.history_filter,
                        previews: &mut self.history_previews,
                    },
                    palette,
                );
                if let Some(action) = action {
                    self.handle_history_action(context, action);
                }
            });
    }

    fn draw_browse(&mut self, ui: &mut egui::Ui, context: &egui::Context, palette: &Palette) {
        egui::ScrollArea::vertical()
            .id_salt("browse_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let browser_open = self.browser.as_ref().is_some_and(|b| b.is_alive());

                let entries: Vec<browse::BrowseEntry<'_>> = self
                    .captured
                    .iter()
                    .map(|item| browse::BrowseEntry {
                        id: &item.id,
                        title: item.title.as_deref(),
                        preview: item.texture.as_ref(),
                        loading: item.loading,
                    })
                    .collect();

                let action = browse::show(
                    ui,
                    browse::BrowseView {
                        browser_open,
                        entries: &entries,
                        selected: &self.captured_selected,
                        history: &self.history,
                    },
                    palette,
                );
                if let Some(action) = action {
                    self.handle_browse_action(action);
                }
            });

        if self.captured.iter().any(|item| item.loading) {
            context.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn draw_settings(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        egui::ScrollArea::vertical()
            .id_salt("settings_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let action = settings::show(
                    ui,
                    settings::SettingsView {
                        draft: &mut self.settings,
                        saved: &self.saved_settings,
                        config_path: &self.config_path,
                        test_state: &self.settings_test,
                        show_password: &mut self.show_password,
                        theme_preference: &mut self.theme_preference,
                        language: &mut self.language,
                        config_error: self.config_error.as_ref(),
                    },
                    palette,
                );
                if let Some(action) = action {
                    self.handle_settings_action(action);
                }
            });
    }

    fn drain_update_events(&mut self, _context: &egui::Context) {
        while let Ok(event) = self.update_events.try_recv() {
            match event {
                UpdateEvent::Available(info) => {
                    if self.update_info.is_some() || self.update_dismissed {
                        continue;
                    }
                    self.push_log(
                        LogLevel::Info,
                        "Update",
                        format!("Version {} is available", info.version),
                    );
                    if self.active_jobs() == 0 {
                        self.update_info = Some(info);
                        self.update_state = UpdateState::Available;
                    } else {
                        self.pending_update = Some(info);
                    }
                }
                UpdateEvent::CheckFailed(error) => {
                    self.push_log(LogLevel::Muted, "Update", error);
                }
                UpdateEvent::Progress(progress) => {
                    if matches!(self.update_state, UpdateState::Downloading(_)) {
                        self.update_state = UpdateState::Downloading(progress);
                    }
                }
                UpdateEvent::Downloaded(info) => {
                    self.update_info = Some(info.clone());
                    self.update_state = UpdateState::Ready;
                    if self.active_jobs() == 0 {
                        self.install_downloaded_update(&info);
                    }
                }
                UpdateEvent::Failed(error) => {
                    self.update_state = UpdateState::Error(error.clone());
                    self.push_log(LogLevel::Error, "Update", error);
                }
            }
        }
    }

    fn maybe_show_pending_update(&mut self) {
        if self.pending_update.is_none()
            || self.update_info.is_some()
            || self.update_dismissed
            || self.active_jobs() > 0
        {
            return;
        }

        if let Some(info) = self.pending_update.take() {
            self.update_info = Some(info);
            self.update_state = UpdateState::Available;
        }
    }

    fn start_update_download(&mut self, context: &egui::Context) {
        let Some(info) = self.update_info.clone() else {
            return;
        };
        if matches!(self.update_state, UpdateState::Downloading(_)) {
            return;
        }

        let cancel = Arc::new(AtomicBool::new(false));
        self.update_cancel = Some(Arc::clone(&cancel));
        self.update_state = UpdateState::Downloading(None);
        updater::spawn_download(info, cancel, self.update_sender.clone(), context.clone());
    }

    fn cancel_update(&mut self) {
        if let Some(cancel) = self.update_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.update_info = None;
        self.pending_update = None;
        self.update_state = UpdateState::Available;
        self.update_dismissed = true;
    }

    fn install_downloaded_update(&mut self, info: &UpdateInfo) {
        // The browser is the same exe running as a child. Windows locks a
        // running exe, so it must be closed before the helper replaces it.
        if let Some(browser) = self.browser.take() {
            browser.close();
            self.push_log(
                LogLevel::Info,
                "Update",
                "Closed the Workshop browser for the update.",
            );
        }
        match updater::apply_update(&info.version) {
            Ok(()) => {
                self.push_log(
                    LogLevel::Success,
                    "Update",
                    format!("Restarting to install version {}", info.version),
                );
                std::process::exit(0);
            }
            Err(error) => {
                self.update_state = UpdateState::Error(error.clone());
                self.push_log(LogLevel::Error, "Update", error);
            }
        }
    }

    fn draw_shortcut_prompt(&mut self, context: &egui::Context, palette: &Palette) {
        if self.shortcut_prompted {
            return;
        }
        let screen = context.screen_rect();

        egui::Area::new(Id::new("shortcut_dim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(context, |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_black_alpha(190));
            });

        let mut create = false;
        let mut skip = false;

        egui::Window::new("Create shortcuts")
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                ui.set_width(430.0);
                ui.label(
                    RichText::new("Add Wallpaper Workshop to your Desktop or Start menu?")
                        .size(17.0)
                        .strong()
                        .color(palette.text),
                );
                ui.label(
                    RichText::new(
                        "Shortcuts open the app directly. This prompt appears once; you can skip it.",
                    )
                    .size(12.0)
                    .color(palette.muted),
                );
                ui.add_space(8.0);
                ui.checkbox(&mut self.shortcut_desktop, "Desktop shortcut");
                ui.checkbox(&mut self.shortcut_start_menu, "Start menu shortcut");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let any = self.shortcut_desktop || self.shortcut_start_menu;
                    let create_button = Button::new(
                        RichText::new("Create shortcuts")
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(palette.accent)
                    .stroke(Stroke::NONE)
                    .min_size(Vec2::new(150.0, 30.0));
                    if ui.add_enabled(any, create_button).clicked() {
                        create = true;
                    }
                    if ui.button("Not now").clicked() {
                        skip = true;
                    }
                });
            });

        if create {
            self.shortcut_prompted = true;
            match shortcut::create_shortcuts(self.shortcut_desktop, self.shortcut_start_menu) {
                Ok(paths) => {
                    let places = paths
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.push_log(LogLevel::Success, "Shortcuts", format!("Created {places}"));
                    self.push_toast(
                        ToastKind::Success,
                        "Shortcuts created",
                        "Launch Wallpaper Workshop from the Desktop or Start menu.",
                        None,
                    );
                }
                Err(error) => {
                    let error = FriendlyError::new(
                        FailureKind::Disk,
                        "Could not create shortcuts",
                        error,
                        None,
                    );
                    self.push_log(
                        LogLevel::Error,
                        "Shortcuts",
                        format!("{}: {}", error.title, single_line(&error.detail)),
                    );
                    self.show_error_toast(&error, None);
                }
            }
        } else if skip {
            self.shortcut_prompted = true;
        }
    }

    fn draw_update_prompt(&mut self, context: &egui::Context, palette: &Palette) {
        let Some(info) = self.update_info.clone() else {
            return;
        };
        let state = self.update_state.clone();
        let busy = self.active_jobs() > 0;
        let screen = context.screen_rect();

        egui::Area::new(Id::new("update_dim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(context, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_black_alpha(190));
                response.on_hover_cursor(egui::CursorIcon::NotAllowed);
            });

        let mut start = false;
        let mut cancel = false;
        let mut restart = false;
        let mut open_release = false;

        egui::Window::new("New update available")
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                ui.set_width(430.0);
                ui.label(
                    RichText::new(i18n::t("dialog.update_title"))
                        .size(17.0)
                        .strong()
                        .color(palette.text),
                );
                ui.label(
                    RichText::new(
                        i18n::t("dialog.update_body").replace("{}", &info.version),
                    )
                    .size(12.0)
                    .color(palette.muted),
                );
                if let Some(size) = info.asset_size {
                    ui.label(
                        RichText::new(
                            i18n::t("dialog.update_size")
                                .replace("{}", &crate::model::format_size(size)),
                        )
                        .size(11.5)
                        .color(palette.muted),
                    );
                }

                if let Some(body) = info.body.as_deref().filter(|body| !body.trim().is_empty()) {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(i18n::t("dialog.update_notes"))
                            .size(12.0)
                            .strong()
                            .color(palette.text),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("update_notes")
                        .max_height(150.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(body).size(11.5).color(palette.muted),
                                )
                                .wrap(),
                            );
                        });
                }

                ui.add_space(8.0);

                match &state {
                    UpdateState::Available => {
                        if busy {
                            ui.label(
                                RichText::new(i18n::t("dialog.update_busy"))
                                    .size(12.0)
                                    .color(palette.warning),
                            );
                        } else {
                            ui.label(
                                RichText::new(
                                    "Update now? The app will restart when the download finishes.",
                                )
                                .size(12.5)
                                .color(palette.text),
                            );
                        }
                    }
                    UpdateState::Downloading(progress) => {
                        ui.label(
                            RichText::new("Downloading update...")
                                .size(12.5)
                                .strong()
                                .color(palette.text),
                        );
                        ui.add_space(4.0);
                        widgets::progress_bar(
                            ui,
                            progress.unwrap_or(0.0),
                            palette.accent,
                            palette,
                        );
                        if let Some(progress) = progress {
                            ui.label(
                                RichText::new(format!("{:.0}%", progress * 100.0))
                                    .size(11.5)
                                    .color(palette.muted),
                            );
                        }
                    }
                    UpdateState::Ready => {
                        ui.label(
                            RichText::new(
                                "The update is downloaded. Finish or cancel active downloads, then restart to install it.",
                            )
                            .size(12.5)
                            .color(palette.text),
                        );
                    }
                    UpdateState::Error(error) => {
                        widgets::callout(
                            ui,
                            palette.error,
                            "Update failed",
                            error,
                            palette,
                        );
                    }
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    match &state {
                        UpdateState::Available => {
                            let update = ui.add_enabled(
                                !busy,
                                Button::new(
                                    RichText::new(i18n::t("dialog.update_now"))
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.accent)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(108.0, 30.0)),
                            );
                            if update.clicked() {
                                start = true;
                            }
                        }
                        UpdateState::Downloading(_) => {}
                        UpdateState::Ready => {
                            if ui
                                .add(
                                    Button::new(
                                        RichText::new("Restart & install")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(palette.accent)
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(150.0, 30.0)),
                                )
                                .clicked()
                            {
                                restart = true;
                            }
                        }
                        UpdateState::Error(_) => {
                            if ui
                                .add(
                                    Button::new(
                                        RichText::new("Retry").strong().color(Color32::WHITE),
                                    )
                                    .fill(palette.accent)
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(92.0, 30.0)),
                                )
                                .clicked()
                            {
                                start = true;
                            }
                            if ui.button("Open release page").clicked() {
                                open_release = true;
                            }
                        }
                    }

                    if ui.button(i18n::t("common.cancel")).clicked() {
                        cancel = true;
                    }
                });
            });

        if cancel {
            self.cancel_update();
            return;
        }
        if open_release {
            if let Err(error) = open_in_browser(&info.release_url) {
                self.push_log(LogLevel::Warning, "Update", error);
            }
        }
        if start {
            self.start_update_download(context);
        }
        if restart {
            self.install_downloaded_update(&info);
        }
    }

    fn draw_steam_guard(&mut self, context: &egui::Context, palette: &Palette) {
        let action = {
            let Some(prompt) = &mut self.steam_guard else {
                return;
            };

            let mut submit = false;
            let mut cancel = false;

            egui::Window::new(i18n::t("dialog.guard_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(context, |ui| {
                    ui.set_width(340.0);
                    ui.label(format!(
                        "Steam wants a code for workshop item #{}.",
                        prompt.workshop_id
                    ));
                    ui.label(
                        RichText::new("Use the code from the Steam mobile app or email.")
                            .size(11.5)
                            .color(palette.muted),
                    );
                    ui.add_space(6.0);

                    let field = ui.add(
                        TextEdit::singleline(&mut prompt.code)
                            .id(Id::new("steam_guard_code"))
                            .hint_text("Steam Guard code")
                            .desired_width(f32::INFINITY),
                    );
                    if !prompt.focused {
                        field.request_focus();
                        prompt.focused = true;
                    }
                    if field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let submit_button = Button::new(
                            RichText::new("Submit code").strong().color(Color32::WHITE),
                        )
                        .fill(palette.accent)
                        .stroke(Stroke::NONE);
                        if ui.add(submit_button).clicked() {
                            submit = true;
                        }
                        if ui.button("Cancel download").clicked() {
                            cancel = true;
                        }
                    });
                });

            if submit && !prompt.code.trim().is_empty() {
                Some((prompt.job_id, prompt.code.trim().to_string(), false))
            } else if cancel {
                Some((prompt.job_id, String::new(), true))
            } else {
                None
            }
        };

        let Some((job_id, code, cancel_job)) = action else {
            return;
        };
        self.steam_guard = None;
        if cancel_job {
            self.cancel_job(job_id);
            return;
        }

        if let Some(sender) = self.stdin_senders.get(&job_id) {
            let _ = sender.send(code);
        }
        if let Some(item) = self.queue.iter_mut().find(|item| item.job_id == job_id) {
            item.phase = "Checking Steam Guard code".to_string();
        }
    }

    /// A restored window can end up entirely off-screen after a monitor
    /// change. Only move it when no useful part is visible, so normal
    /// multi-monitor positions are left alone.
    fn clamp_window_to_monitor(&mut self, context: &egui::Context) {
        if self.window_checked {
            return;
        }

        let viewport = context.input(|input| input.viewport().clone());
        let (Some(outer), Some(monitor)) = (viewport.outer_rect, viewport.monitor_size) else {
            return;
        };
        self.window_checked = true;

        let visible_x = outer.max.x > 40.0 && outer.min.x < monitor.x - 40.0;
        let visible_y = outer.max.y > 40.0 && outer.min.y < monitor.y - 40.0;
        if visible_x && visible_y {
            return;
        }

        let x = ((monitor.x - outer.width()) / 2.0).max(0.0);
        let y = ((monitor.y - outer.height()) / 2.0).max(0.0);
        context.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(x, y)));
    }

    fn request_repaint(&self, context: &egui::Context) {
        let animating = self.closing
            || !self.toasts.is_empty()
            || self.queue.iter().any(|item| {
                item.status.is_running()
                    || item.status == QueueStatus::Cancelling
                    || (item.progress - item.shown_progress).abs() > 0.001
            });

        if animating {
            context.request_repaint_after(Duration::from_millis(16));
        } else if self.browser.as_ref().is_some_and(|b| b.is_alive()) {
            context.request_repaint_after(Duration::from_millis(200));
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, context: &egui::Context, frame: &mut eframe::Frame) {
        self.poll_installed_scan();
        self.poll_health();
        if self.installed_scan.is_some() {
            context.request_repaint_after(Duration::from_millis(120));
        }

        if self.applied_theme != Some(self.theme) {
            theme::apply(context, self.theme);
            self.applied_theme = Some(self.theme);
        }

        if self.focus_requested.swap(false, Ordering::Relaxed) {
            context.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        self.clamp_window_to_monitor(context);

        self.handle_close_request(context);
        self.handle_keyboard(context);
        self.tick(context);
        self.handle_drop(context);
        self.drain_bridge();
        self.drain_update_events(context);
        self.maybe_show_pending_update();
        self.poll_browser();
        self.request_captured_metadata();
        self.drain_captured_metadata(context);
        self.update_window_chrome(context, frame);
        self.draw(context);
        self.request_repaint(context);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let state = PersistedState {
            theme: self.theme_preference,
            language: self.language,
            tab: self.tab,
            log_visible: self.log_visible,
            auto_scroll: self.auto_scroll,
            queue: self.queue.clone(),
            history: self.history.clone(),
            shortcut_prompted: self.shortcut_prompted,
        };
        eframe::set_value(storage, eframe::APP_KEY, &state);
    }

    fn auto_save_interval(&self) -> Duration {
        Duration::from_secs(5)
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(browser) = self.browser.take() {
            browser.close();
        }
        self.cancel_all();
    }
}

/// Shared by startup, Settings test/save/reload, and queue submission so every
/// entry point applies the same validation.
fn resolve_config_file(file: &ConfigFile, config_path: &Path) -> anyhow::Result<AppConfig> {
    file.resolve(config_path).and_then(|resolved| {
        resolved.validate()?;
        Ok(resolved)
    })
}

struct LoadedConfiguration {
    file: ConfigFile,
    resolved: Option<AppConfig>,
    error: Option<FriendlyError>,
}

fn load_configuration(config_path: &Path) -> LoadedConfiguration {
    let file = match config::read_file(config_path) {
        Ok(file) => file,
        Err(error) => {
            if !config_path.exists() {
                if let Err(create_error) = config::ensure_template(config_path) {
                    return LoadedConfiguration {
                        file: ConfigFile::suggested(config_path),
                        resolved: None,
                        error: Some(friendly_anyhow(&create_error)),
                    };
                }

                match config::read_file(config_path) {
                    Ok(file) => file,
                    Err(retry_error) => {
                        return LoadedConfiguration {
                            file: ConfigFile::suggested(config_path),
                            resolved: None,
                            error: Some(friendly_anyhow(&retry_error)),
                        };
                    }
                }
            } else {
                return LoadedConfiguration {
                    file: ConfigFile::suggested(config_path),
                    resolved: None,
                    error: Some(friendly_anyhow(&error)),
                };
            }
        }
    };

    match resolve_config_file(&file, config_path) {
        Ok(resolved) => LoadedConfiguration {
            file,
            resolved: Some(resolved),
            error: None,
        },
        Err(error) => LoadedConfiguration {
            file,
            resolved: None,
            error: Some(friendly_anyhow(&error)),
        },
    }
}

fn parse_workshop_ids(text: &str) -> Vec<String> {
    let mut ids = Vec::new();

    for line in text.lines() {
        for token in line
            .split_whitespace()
            .flat_map(|token| token.split([',', ';']))
        {
            let token = token.trim();
            if token.is_empty() {
                continue;
            }

            if let Some(id) = workshop::extract_workshop_id(token) {
                push_unique(&mut ids, id);
            }

            if ids.len() >= 50 {
                return ids;
            }
        }
    }

    ids
}

fn push_unique(ids: &mut Vec<String>, id: String) {
    if !ids.contains(&id) {
        ids.push(id);
    }
}

fn dropped_file_text(file: &egui::DroppedFile) -> String {
    const MAX_TEXT_BYTES: u64 = 1024 * 1024;

    if let Some(bytes) = &file.bytes {
        if bytes.len() as u64 <= MAX_TEXT_BYTES {
            return String::from_utf8_lossy(bytes).into_owned();
        }
    }

    if let Some(path) = &file.path {
        if let Ok(metadata) = fs::metadata(path) {
            if metadata.is_file() && metadata.len() <= MAX_TEXT_BYTES {
                if let Ok(text) = fs::read_to_string(path) {
                    return text;
                }
            }
        }
        return path.display().to_string();
    }

    file.name.clone()
}

fn open_in_explorer(path: &Path) -> Result<(), String> {
    let argument = explorer_argument(path)?;

    Command::new("explorer.exe")
        .arg(argument)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Explorer could not be started: {error}"))
}

fn open_in_browser(url: &str) -> Result<(), String> {
    let mut command = Command::new("cmd");
    command.args(["/c", "start", "", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Browser could not be opened: {error}"))
}

/// Returns the absolute, native-separator path Explorer expects.
///
/// Explorer treats forward-slash or relative arguments as shell locations and
/// can silently fall back to the user's Documents folder. Resolving to an
/// absolute path with backslashes avoids that.
fn explorer_argument(path: &Path) -> Result<PathBuf, String> {
    if !path.exists() {
        return Err(format!("`{}` does not exist.", path.display()));
    }

    let absolute = fs::canonicalize(path)
        .map_err(|error| format!("Could not resolve `{}`: {error}", path.display()))?;
    let text = absolute.to_string_lossy();
    let text = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text.into_owned()
    };

    Ok(PathBuf::from(text.replace('/', "\\")))
}

/// Decodes a small preview image into a texture. Oversized or undecodable
/// images return `None` so the UI falls back to the letter placeholder.
fn decode_texture(context: &egui::Context, id: &str, bytes: &[u8]) -> Option<egui::TextureHandle> {
    const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
    const MAX_DIMENSION: u32 = 4096;

    if bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }

    let image = image::load_from_memory(bytes).ok()?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return None;
    }

    let pixels =
        egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], rgba.as_raw());
    Some(context.load_texture(
        format!("workshop-preview-{id}"),
        pixels,
        egui::TextureOptions::LINEAR,
    ))
}

/// Decodes the app icon once and uploads it as a texture for the header.
fn load_logo(context: &egui::Context) -> egui::TextureHandle {
    let fallback = || {
        context.load_texture(
            "logo-fallback",
            egui::ColorImage::new([1, 1], Color32::from_rgb(106, 75, 240)),
            egui::TextureOptions::LINEAR,
        )
    };

    let Ok(image) = image::load_from_memory(include_bytes!("../../assets/logo.png")) else {
        return fallback();
    };
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let color =
        egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], rgba.as_raw());
    context.load_texture("logo", color, egui::TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MemoryStorage(Option<String>);

    impl eframe::Storage for MemoryStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            if key == eframe::APP_KEY {
                self.0.clone()
            } else {
                None
            }
        }

        fn set_string(&mut self, key: &str, value: String) {
            if key == eframe::APP_KEY {
                self.0 = Some(value);
            }
        }

        fn flush(&mut self) {}
    }

    fn sample_persisted_state() -> PersistedState {
        PersistedState {
            theme: ThemePreference::Light,
            language: Language::English,
            tab: Tab::Queue,
            log_visible: true,
            auto_scroll: true,
            queue: vec![
                QueueItem {
                    job_id: 1,
                    workshop_id: "555555555".to_string(),
                    title: Some("Cancelled Test Wallpaper".to_string()),
                    status: QueueStatus::Cancelled,
                    progress: 0.42,
                    shown_progress: 0.42,
                    phase: "Cancelled".to_string(),
                    error: None,
                    target: Some(PathBuf::from(
                        "D:/Games/SteamLibrary/steamapps/common/wallpaper_engine/projects/myprojects/555555555",
                    )),
                    added_at: 1_794_400_000,
                    finished_at: Some(1_794_400_100),
                    attempts: 1,
                    rate_bps: None,
                    eta_seconds: None,
                    eta_sample: None,
                },
                QueueItem {
                    job_id: 2,
                    workshop_id: "666666666".to_string(),
                    title: Some("Failed Test Wallpaper".to_string()),
                    status: QueueStatus::Failed,
                    progress: 0.0,
                    shown_progress: 0.0,
                    phase: "Failed".to_string(),
                    error: Some(FriendlyError::new(
                        FailureKind::Login,
                        "Steam sign-in failed",
                        "DepotDownloaderMod could not sign in.",
                        Some("Check your Steam username and password in Settings.".to_string()),
                    )),
                    target: None,
                    added_at: 1_794_400_000,
                    finished_at: Some(1_794_400_200),
                    attempts: 2,
                    rate_bps: None,
                    eta_seconds: None,
                    eta_sample: None,
                },
            ],
            history: vec![
                HistoryEntry {
                    workshop_id: "123456789".to_string(),
                    title: "Neon City Loop".to_string(),
                    target: Some(PathBuf::from(
                        "D:/Games/SteamLibrary/steamapps/common/wallpaper_engine/projects/myprojects/123456789",
                    )),
                    installed: true,
                    finished_at: 1_794_400_000,
                    message: None,
                },
                HistoryEntry {
                    workshop_id: "987654321".to_string(),
                    title: "Aurora Over Mountains".to_string(),
                    target: None,
                    installed: false,
                    finished_at: 1_794_300_000,
                    message: Some("DepotDownloaderMod could not sign in. Check Settings.".to_string()),
                },
            ],
            shortcut_prompted: false,
        }
    }

    #[test]
    fn persisted_state_round_trips_through_eframe_storage() {
        let state = sample_persisted_state();
        let mut storage = MemoryStorage::default();
        eframe::set_value(&mut storage, eframe::APP_KEY, &state);

        let encoded = storage.0.as_ref().expect("state is encoded");
        assert!(!encoded.is_empty());
        let decoded: PersistedState =
            eframe::get_value(&storage, eframe::APP_KEY).expect("persisted state can be decoded");

        assert_eq!(decoded.theme, ThemePreference::Light);
        assert_eq!(decoded.tab, Tab::Queue);
        assert_eq!(decoded.queue.len(), 2);
        assert_eq!(decoded.queue[0].status, QueueStatus::Cancelled);
        assert_eq!(decoded.queue[1].status, QueueStatus::Failed);
        assert!(decoded.queue[1].error.is_some());
        assert_eq!(decoded.history.len(), 2);
        assert!(decoded.history[0].installed);
    }

    #[test]
    fn system_theme_preference_resolves_against_windows_theme() {
        assert_eq!(
            ThemePreference::System.resolve(Some(egui::Theme::Light)),
            ThemeMode::Light
        );
        assert_eq!(
            ThemePreference::System.resolve(Some(egui::Theme::Dark)),
            ThemeMode::Dark
        );
        assert_eq!(ThemePreference::System.resolve(None), ThemeMode::Dark);
        assert_eq!(
            ThemePreference::Dark.resolve(Some(egui::Theme::Light)),
            ThemeMode::Dark
        );
        assert_eq!(
            ThemePreference::Light.resolve(Some(egui::Theme::Dark)),
            ThemeMode::Light
        );

        assert_eq!(ThemePreference::default(), ThemePreference::System);
    }

    #[test]
    fn explorer_arguments_are_absolute_native_paths() {
        let directory = std::env::temp_dir().join("wallpaper-workshop-gui-explorer-test");
        fs::create_dir_all(&directory).expect("test directory can be created");

        let forward_slashes = directory.to_string_lossy().replace('\\', "/");
        let argument =
            explorer_argument(Path::new(&forward_slashes)).expect("existing folder resolves");

        assert!(argument.is_absolute());
        assert!(!argument.to_string_lossy().contains('/'));
        assert!(argument.is_dir());

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn parses_workshop_links_ids_and_steam_urls() {
        let ids = parse_workshop_ids(
            "https://steamcommunity.com/sharedfiles/filedetails/?id=123456789&searchtext=\n\
             steam://url/CommunityFilePage/987654321\n\
             555\n\
             not a link",
        );
        assert_eq!(ids, vec!["123456789", "987654321", "555"]);
    }

    #[test]
    fn extracts_multiple_ids_from_one_line_and_deduplicates() {
        let ids = parse_workshop_ids(
            "https://steamcommunity.com/sharedfiles/filedetails/?id=111 \
             https://steamcommunity.com/sharedfiles/filedetails/?id=222 111",
        );
        assert_eq!(ids, vec!["111", "222"]);
    }

    #[test]
    fn rejects_text_without_a_valid_id() {
        assert!(parse_workshop_ids("").is_empty());
        assert!(parse_workshop_ids("just some words").is_empty());
        assert!(parse_workshop_ids("0").is_empty());
    }

    #[test]
    fn caps_dropped_input_at_fifty_unique_ids() {
        let text = (1..=80)
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let ids = parse_workshop_ids(&text);
        assert_eq!(ids.len(), 50);
        assert_eq!(ids.first().map(String::as_str), Some("1"));
        assert_eq!(ids.last().map(String::as_str), Some("50"));
    }

    #[test]
    fn settings_draft_normalizes_credentials() {
        let draft = SettingsDraft {
            depot_downloader_path: "  DepotDownloaderMod/DepotDownloaderMod.exe  ".to_string(),
            myprojects_path: "  D:/projects  ".to_string(),
            username: "  account  ".to_string(),
            password: "  secret  ".to_string(),
        };

        let file = draft.to_config_file();
        assert_eq!(
            file.depot_downloader_path,
            "DepotDownloaderMod/DepotDownloaderMod.exe"
        );
        assert_eq!(file.myprojects_path, "D:/projects");
        assert_eq!(file.username.as_deref(), Some("account"));
        assert_eq!(file.password.as_deref(), Some("  secret  "));
    }

    #[test]
    fn blank_credentials_are_omitted_from_the_config() {
        let draft = SettingsDraft {
            depot_downloader_path: "tool.exe".to_string(),
            myprojects_path: "D:/projects".to_string(),
            username: "   ".to_string(),
            password: String::new(),
        };

        let file = draft.to_config_file();
        assert_eq!(file.username, None);
        assert_eq!(file.password, None);
    }
}
