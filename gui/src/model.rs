//! GUI data model and persisted state.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use wallpaper_workshop_installer::config::ConfigFile;

use crate::i18n;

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
            Self::Queue => i18n::t("tab.queue"),
            Self::History => i18n::t("tab.history"),
            Self::Browse => i18n::t("tab.browse"),
            Self::Installed => i18n::t("tab.installed"),
            Self::Settings => i18n::t("tab.settings"),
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
            Self::Queued => i18n::t("queue.status.queued"),
            Self::Preparing => i18n::t("queue.status.preparing"),
            Self::Downloading => i18n::t("queue.status.downloading"),
            Self::Inspecting => i18n::t("queue.status.inspecting"),
            Self::Installing => i18n::t("queue.status.installing"),
            Self::Cancelling => i18n::t("queue.status.cancelling"),
            Self::Installed => i18n::t("queue.status.done"),
            Self::Failed => i18n::t("queue.status.failed"),
            Self::Cancelled => i18n::t("queue.status.cancelled"),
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
    /// Smoothed transfer rate from the downloader's byte output. Not persisted:
    /// it describes the running process, not the queue.
    #[serde(skip)]
    pub rate_bps: Option<f64>,
    /// Remaining time derived from the percent slope. Not persisted.
    #[serde(skip)]
    pub eta_seconds: Option<u64>,
    /// Last `(instant, percent)` used for the ETA slope. Not persisted.
    #[serde(skip)]
    pub eta_sample: Option<(std::time::Instant, f32)>,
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
            rate_bps: None,
            eta_seconds: None,
            eta_sample: None,
        }
    }

    /// Records a progress sample and refreshes the ETA. The slope needs at
    /// least two seconds of movement; a stalled download keeps the last ETA
    /// instead of showing infinity.
    pub fn observe_progress(&mut self, percent: f32) {
        self.progress = percent.clamp(0.0, 1.0);
        let now = std::time::Instant::now();

        match self.eta_sample {
            None => self.eta_sample = Some((now, self.progress)),
            Some((at, previous)) => {
                let elapsed = now.duration_since(at).as_secs_f32();
                if elapsed < 2.0 {
                    return;
                }
                let advanced = self.progress - previous;
                self.eta_sample = Some((now, self.progress));
                if advanced > 0.001 {
                    let rate = advanced / elapsed;
                    let remaining = (1.0 - self.progress).max(0.0) / rate;
                    if remaining.is_finite() {
                        self.eta_seconds = Some(remaining.round() as u64);
                    }
                }
            }
        }
    }

    pub fn reset_transfer(&mut self) {
        self.rate_bps = None;
        self.eta_seconds = None;
        self.eta_sample = None;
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

    /// `12.4 MB/s · 3 min left`, or `estimating...` while the slope is too
    /// young to trust.
    pub fn transfer_text(&self) -> Option<String> {
        if self.status != QueueStatus::Downloading {
            return None;
        }
        let mut parts = Vec::new();
        if let Some(rate) = self.rate_bps.filter(|rate| *rate > 0.0) {
            parts.push(format_rate(rate));
        }
        match self.eta_seconds {
            Some(seconds) => {
                parts.push(i18n::t("queue.eta_left").replace("{}", &format_duration(seconds)))
            }
            None => parts.push(i18n::t("queue.estimating").to_string()),
        }
        Some(parts.join(" · "))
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogFilter {
    #[default]
    All,
    Warning,
    Error,
}

impl LogFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => i18n::t("common.all"),
            Self::Warning => i18n::t("common.warnings"),
            Self::Error => i18n::t("common.errors"),
        }
    }

    pub fn accepts(self, level: LogLevel) -> bool {
        match self {
            Self::All => true,
            Self::Warning => matches!(level, LogLevel::Warning | LogLevel::Error),
            Self::Error => level == LogLevel::Error,
        }
    }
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
    pub language: i18n::Language,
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
            language: i18n::Language::English,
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

/// Human rate from the downloader's byte counter.
pub fn format_rate(bytes_per_second: f64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    if bytes_per_second >= GB {
        format!("{:.1} GB/s", bytes_per_second / GB)
    } else if bytes_per_second >= MB {
        format!("{:.1} MB/s", bytes_per_second / MB)
    } else if bytes_per_second >= KB {
        format!("{:.0} KB/s", bytes_per_second / KB)
    } else {
        format!("{bytes_per_second:.0} B/s")
    }
}

/// Compact remaining time. Rounds up so "1 min" never means 5 seconds.
pub fn format_duration(seconds: u64) -> String {
    if seconds < 60 {
        "<1 min".to_string()
    } else if seconds < 3_600 {
        format!("{} min", seconds.div_ceil(60))
    } else {
        let hours = seconds / 3_600;
        let minutes = (seconds % 3_600).div_ceil(60);
        format!("{hours} h {minutes} min")
    }
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let bytes = bytes as f64;
    if bytes >= GB {
        format!("{:.2} GB", bytes / GB)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{:.0} KB", bytes / KB)
    } else {
        format!("{bytes:.0} B")
    }
}

/// Day header for the history list. Recent days use words; older ones use the
/// UTC date so the header never depends on the machine's timezone database.
pub fn day_label(finished_at: u64, now: u64) -> String {
    let age = now.saturating_sub(finished_at);
    if age < 86_400 {
        i18n::t("history.today").to_string()
    } else if age < 172_800 {
        i18n::t("history.yesterday").to_string()
    } else {
        let (year, month, day) = civil_from_unix_days(finished_at / 86_400);
        format!("{year:04}-{month:02}-{day:02}")
    }
}

fn civil_from_unix_days(days: u64) -> (i64, u32, u32) {
    // Howard Hinnant's civil-from-days algorithm, shifted to the Unix epoch.
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = (z - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_rates_with_units() {
        assert_eq!(format_rate(500.0), "500 B/s");
        assert_eq!(format_rate(5.0 * 1024.0), "5 KB/s");
        assert_eq!(format_rate(12.4 * 1024.0 * 1024.0), "12.4 MB/s");
    }

    #[test]
    fn formats_short_durations() {
        assert_eq!(format_duration(5), "<1 min");
        assert_eq!(format_duration(61), "2 min");
        assert_eq!(format_duration(3_900), "1 h 5 min");
    }

    #[test]
    fn formats_folder_sizes() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2 * 1024 * 1024), "2.0 MB");
        assert_eq!(format_size(3 * 1024 * 1024 * 1024), "3.00 GB");
    }

    #[test]
    fn labels_recent_days() {
        let now = 1_765_000_000;
        assert_eq!(day_label(now - 60, now), i18n::t("history.today"));
        assert_eq!(day_label(now - 90_000, now), i18n::t("history.yesterday"));
        assert_eq!(day_label(now - 4 * 86_400, now).len(), 10);
    }

    #[test]
    fn civil_dates_match_known_epochs() {
        assert_eq!(civil_from_unix_days(0), (1970, 1, 1));
        assert_eq!(civil_from_unix_days(20_000), (2024, 10, 4));
    }
}
