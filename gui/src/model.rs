//! GUI data model and persisted state.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use wallpaper_workshop_installer::config::ConfigFile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

/// The user's saved appearance choice.
///
/// `System` is the default and resolves to the current Windows app theme at
/// startup (and whenever Windows reports a theme change). Choosing a fixed
/// mode in Settings stores an explicit preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemePreference {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemePreference {
    pub fn resolve(self, system_theme: Option<egui::Theme>) -> ThemeMode {
        match self {
            Self::System => match system_theme {
                Some(egui::Theme::Light) => ThemeMode::Light,
                Some(egui::Theme::Dark) | None => ThemeMode::Dark,
            },
            Self::Dark => ThemeMode::Dark,
            Self::Light => ThemeMode::Light,
        }
    }

    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::Dark,
            ThemeMode::Light => Self::Light,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Tab {
    #[default]
    Queue,
    History,
    Browse,
    Installed,
    Settings,
}

impl Tab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queue => "Queue",
            Self::History => "History",
            Self::Browse => "Browse",
            Self::Installed => "Installed",
            Self::Settings => "Settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueueStatus {
    Queued,
    Preparing,
    Downloading,
    Inspecting,
    Installing,
    Cancelling,
    Installed,
    Failed,
    Cancelled,
}

impl QueueStatus {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Queued
                | Self::Preparing
                | Self::Downloading
                | Self::Inspecting
                | Self::Installing
                | Self::Cancelling
        )
    }

    pub fn is_cancelable(self) -> bool {
        matches!(self, Self::Queued | Self::Preparing | Self::Downloading)
    }

    pub fn is_running(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Downloading | Self::Inspecting | Self::Installing
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Preparing => "Preparing",
            Self::Downloading => "Downloading",
            Self::Inspecting => "Reading metadata",
            Self::Installing => "Installing",
            Self::Cancelling => "Cancelling",
            Self::Installed => "Installed",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueItem {
    pub job_id: u64,
    pub workshop_id: String,
    pub title: Option<String>,
    pub status: QueueStatus,
    pub progress: f32,
    #[serde(skip)]
    pub shown_progress: f32,
    pub phase: String,
    pub error: Option<FriendlyError>,
    pub target: Option<PathBuf>,
    pub added_at: u64,
    pub finished_at: Option<u64>,
    pub attempts: u32,
}

impl QueueItem {
    pub fn new(job_id: u64, workshop_id: String, now: u64) -> Self {
        Self {
            job_id,
            workshop_id,
            title: None,
            status: QueueStatus::Queued,
            progress: 0.0,
            shown_progress: 0.0,
            phase: "Waiting in queue".to_string(),
            error: None,
            target: None,
            added_at: now,
            finished_at: None,
            attempts: 1,
        }
    }

    pub fn display_title(&self) -> String {
        match &self.title {
            Some(title) if !title.trim().is_empty() => title.clone(),
            _ => "Workshop item".to_string(),
        }
    }

    pub fn progress_text(&self) -> String {
        if self.status == QueueStatus::Queued {
            "-".to_string()
        } else {
            format!("{:.0}%", (self.shown_progress * 100.0).clamp(0.0, 100.0))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureKind {
    Settings,
    AccessDenied,
    Login,
    InvalidItem,
    Disk,
    Network,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendlyError {
    pub kind: FailureKind,
    pub title: String,
    pub detail: String,
    pub hint: Option<String>,
}

impl FriendlyError {
    pub fn new(
        kind: FailureKind,
        title: impl Into<String>,
        detail: impl Into<String>,
        hint: Option<String>,
    ) -> Self {
        Self {
            kind,
            title: title.into(),
            detail: detail.into(),
            hint,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Muted,
    Accent,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub level: LogLevel,
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Info,
}

#[derive(Debug, Clone)]
pub enum ToastAction {
    OpenFolder(PathBuf),
    Retry(String),
    OpenSettings,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub message: String,
    pub action: Option<ToastAction>,
    pub age: f32,
    pub ttl: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub workshop_id: String,
    pub title: String,
    pub target: Option<PathBuf>,
    pub installed: bool,
    pub finished_at: u64,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryFilter {
    All,
    Installed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SettingsDraft {
    pub depot_downloader_path: String,
    pub myprojects_path: String,
    pub username: String,
    pub password: String,
}

impl SettingsDraft {
    pub fn from_config_file(file: &ConfigFile) -> Self {
        Self {
            depot_downloader_path: file.depot_downloader_path.clone(),
            myprojects_path: file.myprojects_path.clone(),
            username: file.username.clone().unwrap_or_default(),
            password: file.password.clone().unwrap_or_default(),
        }
    }

    pub fn to_config_file(&self) -> ConfigFile {
        let username = self.username.trim();
        ConfigFile {
            depot_downloader_path: self.depot_downloader_path.trim().to_string(),
            myprojects_path: self.myprojects_path.trim().to_string(),
            username: if username.is_empty() {
                None
            } else {
                Some(username.to_string())
            },
            password: if self.password.is_empty() {
                None
            } else {
                Some(self.password.clone())
            },
        }
    }

    pub fn matches(&self, other: &Self) -> bool {
        self.to_config_file() == other.to_config_file()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TestState {
    #[default]
    None,
    Ok(String),
    Warning(String),
    Err(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedState {
    pub theme: ThemePreference,
    pub tab: Tab,
    pub log_visible: bool,
    pub auto_scroll: bool,
    pub queue: Vec<QueueItem>,
    pub history: Vec<HistoryEntry>,
    pub shortcut_prompted: bool,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            tab: Tab::Queue,
            log_visible: true,
            auto_scroll: true,
            queue: Vec::new(),
            history: Vec::new(),
            shortcut_prompted: false,
        }
    }
}

pub fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub fn relative_time(seconds: u64) -> String {
    let now = now_unix_seconds();
    if now <= seconds {
        return "just now".to_string();
    }

    let elapsed = now - seconds;
    if elapsed < 60 {
        "just now".to_string()
    } else if elapsed < 3_600 {
        format!("{}m ago", elapsed / 60)
    } else if elapsed < 86_400 {
        format!("{}h ago", elapsed / 3_600)
    } else if elapsed < 2_592_000 {
        format!("{}d ago", elapsed / 86_400)
    } else {
        format!("{}mo ago", elapsed / 2_592_000)
    }
}

pub fn truncate_chars(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_string();
    }

    let mut truncated: String = value.chars().take(limit.saturating_sub(1)).collect();
    truncated.push_str("...");
    truncated
}

pub fn single_line(value: &str) -> String {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" - ")
}
