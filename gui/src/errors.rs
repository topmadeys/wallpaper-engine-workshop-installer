//! Conversion of backend failures and downloader output into UI-friendly data.

use std::io;

use wallpaper_workshop_installer::downloader::DownloadError;

use crate::model::{FailureKind, FriendlyError, LogLevel};

/// Returns `true` when an error in the chain represents a user cancellation.
pub fn is_cancelled_error(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<DownloadError>(),
            Some(DownloadError::Cancelled)
        )
    })
}

/// Maps any backend error to a message the GUI can present without exposing
/// process details or raw exit codes as the primary explanation.
pub fn friendly_anyhow(error: &anyhow::Error) -> FriendlyError {
    for cause in error.chain() {
        if let Some(download_error) = cause.downcast_ref::<DownloadError>() {
            return from_download_error(download_error);
        }
    }

    let detail = format!("{error:#}");
    for cause in error.chain() {
        if let Some(io_error) = cause.downcast_ref::<io::Error>() {
            return from_io_error(io_error, &detail);
        }
    }

    from_text(&detail)
}

fn from_download_error(error: &DownloadError) -> FriendlyError {
    match error {
        DownloadError::Cancelled => FriendlyError::new(
            FailureKind::Unknown,
            "Download cancelled",
            "The download was stopped before it finished.",
            None,
        ),
        DownloadError::AccessDenied(message) => FriendlyError::new(
            FailureKind::AccessDenied,
            "Steam denied access",
            message.clone(),
            Some(
                "Sign in with the Steam account that owns Wallpaper Engine. Family sharing \
                 normally does not grant workshop depot keys."
                    .to_string(),
            ),
        ),
        DownloadError::Authentication(message) => FriendlyError::new(
            FailureKind::Login,
            "Steam sign-in failed",
            message.clone(),
            Some(
                "Open Settings and check the username and password. Steam Guard prompts can \
                 only be answered in the CLI."
                    .to_string(),
            ),
        ),
        DownloadError::ProcessFailed(message) => FriendlyError::new(
            FailureKind::Unknown,
            "DepotDownloaderMod failed",
            message.clone(),
            Some("Open the activity log for the downloader's output, then retry.".to_string()),
        ),
    }
}

fn from_io_error(error: &io::Error, detail: &str) -> FriendlyError {
    let hint = match error.kind() {
        io::ErrorKind::NotFound => {
            "Check that the configured folder or executable still exists, then try again."
        }
        io::ErrorKind::PermissionDenied => {
            "Close the file in other programs and check folder permissions, then retry."
        }
        _ => "Check free disk space and folder permissions, then retry.",
    };

    FriendlyError::new(
        FailureKind::Disk,
        "File operation failed",
        detail,
        Some(hint.to_string()),
    )
}

fn from_text(detail: &str) -> FriendlyError {
    let lowercase = detail.to_ascii_lowercase();

    if contains_any(
        &lowercase,
        &["no `project.json`", "not a wallpaper engine wallpaper"],
    ) {
        return FriendlyError::new(
            FailureKind::InvalidItem,
            "This item cannot be installed",
            detail,
            Some(
                "Check that the link points to a Wallpaper Engine workshop item that contains \
                 a project.json file."
                    .to_string(),
            ),
        );
    }

    if contains_any(
        &lowercase,
        &[
            "depot_downloader_path",
            "myprojects_path",
            "could not parse `",
            "could not read config",
            "config.toml",
            "not found at `",
            "configuration",
        ],
    ) {
        return FriendlyError::new(
            FailureKind::Settings,
            "Check your settings",
            detail,
            Some("Open Settings and make sure both paths point to existing locations.".to_string()),
        );
    }

    if contains_any(
        &lowercase,
        &[
            "no space",
            "os error 112",
            "disk full",
            "permission denied",
            "access is denied",
            "could not write",
            "could not copy",
            "could not create",
        ],
    ) {
        return FriendlyError::new(
            FailureKind::Disk,
            "File operation failed",
            detail,
            Some("Check free disk space and folder permissions, then retry.".to_string()),
        );
    }

    if contains_any(
        &lowercase,
        &[
            "timed out",
            "connection",
            "network",
            "dns",
            "socket",
            "internet",
        ],
    ) {
        return FriendlyError::new(
            FailureKind::Network,
            "Network problem",
            detail,
            Some("Check your internet connection and retry.".to_string()),
        );
    }

    FriendlyError::new(
        FailureKind::Unknown,
        "Download failed",
        detail,
        Some("Retry the item, or open the activity log for the downloader's output.".to_string()),
    )
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

/// Picks a color category for a raw downloader output line.
pub fn classify_log_line(line: &str) -> LogLevel {
    let lowercase = line.to_ascii_lowercase();

    if contains_any(
        &lowercase,
        &[
            "error",
            "failed",
            "exception",
            "accessdenied",
            "fatal",
            "denied",
        ],
    ) {
        LogLevel::Error
    } else if contains_any(&lowercase, &["warning", "warn:", "deprecated"]) {
        LogLevel::Warning
    } else if contains_any(
        &lowercase,
        &["completed", "success", "done!", "installed", "finished"],
    ) {
        LogLevel::Success
    } else if wallpaper_workshop_installer::downloader::parse_progress_percent(line).is_some()
        || contains_any(
            &lowercase,
            &[
                "downloading",
                "connecting",
                "logging in",
                "validating",
                "checking",
            ],
        )
    {
        LogLevel::Accent
    } else {
        LogLevel::Info
    }
}
