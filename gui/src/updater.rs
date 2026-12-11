//! Update check, download, and self-replacement.
//!
//! The running executable cannot overwrite itself on Windows, so the update is
//! downloaded and extracted into a temporary folder, then a small batch helper
//! waits for this process to exit, copies the new files into the install
//! folder, and starts the new executable.

use std::fs;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

const API_URL: &str =
    "https://api.github.com/repos/topmadeys/wallpaper-engine-workshop-installer/releases/latest";
const USER_AGENT: &str = "wallpaper-workshop-updater";
const RELEASE_DOWNLOAD_PREFIX: &str =
    "https://github.com/topmadeys/wallpaper-engine-workshop-installer/releases/download/";
// Update payloads are ~10 MB; these ceilings exist only to stop ZIP bombs.
const MAX_ARCHIVE_ENTRIES: usize = 10_000;
const MAX_EXTRACTED_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub zip_url: String,
    pub release_url: String,
    /// `sha256:<hex>` from the GitHub release asset, when present.
    pub digest: Option<String>,
    /// Release notes as written on GitHub.
    pub body: Option<String>,
    /// ZIP size in bytes, when GitHub reports it.
    pub asset_size: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Available,
    Downloading(Option<f32>),
    Ready,
    Error(String),
}

#[derive(Debug)]
pub enum UpdateEvent {
    Available(UpdateInfo),
    CheckFailed(String),
    Progress(Option<f32>),
    Downloaded(UpdateInfo),
    Failed(String),
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
    #[serde(default)]
    body: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

/// Debug builds only check when explicitly asked, so development runs do not
/// prompt or replace the debug executable.
pub fn enabled() -> bool {
    !cfg!(debug_assertions) || std::env::var_os("WALLPAPER_WORKSHOP_FORCE_UPDATE_CHECK").is_some()
}

pub fn spawn_check(current: &str, events: Sender<UpdateEvent>, context: egui::Context) {
    if !enabled() {
        return;
    }

    let current = current.to_string();
    thread::spawn(move || {
        let result = check_latest(&current);
        let event = match result {
            Ok(Some(info)) => UpdateEvent::Available(info),
            Ok(None) => return,
            Err(error) => UpdateEvent::CheckFailed(error),
        };
        let _ = events.send(event);
        context.request_repaint();
    });
}

fn check_latest(current: &str) -> Result<Option<UpdateInfo>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .build();
    let response = agent
        .get(API_URL)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| format!("Update check failed: {error}"))?;
    let release: Release = response
        .into_json()
        .map_err(|error| format!("Update check returned invalid data: {error}"))?;

    let latest = release.tag_name.trim_start_matches('v').to_string();
    if !version_is_newer(&latest, current) {
        return Ok(None);
    }

    let asset = release
        .assets
        .iter()
        .find(|asset| {
            asset.name.starts_with("wallpaper-workshop-")
                && asset.name.ends_with(".zip")
                && asset
                    .browser_download_url
                    .starts_with(RELEASE_DOWNLOAD_PREFIX)
        })
        .ok_or_else(|| format!("Release v{latest} has no trusted Windows ZIP asset."))?;

    Ok(Some(UpdateInfo {
        version: latest,
        zip_url: asset.browser_download_url.clone(),
        release_url: release.html_url.clone(),
        digest: asset.digest.clone(),
        body: release.body.clone(),
        asset_size: asset.size,
    }))
}

/// Downloads the release ZIP, extracts it into the temp stage, and reports
/// progress. Returns without an event when the user cancels.
pub fn spawn_download(
    info: UpdateInfo,
    cancel: Arc<AtomicBool>,
    events: Sender<UpdateEvent>,
    context: egui::Context,
) {
    thread::spawn(move || {
        let result = download_and_stage(&info, &cancel, &events, &context);
        match result {
            Ok(()) => {
                let _ = events.send(UpdateEvent::Downloaded(info));
            }
            Err(DownloadError::Cancelled) => {}
            Err(DownloadError::Failed(error)) => {
                let _ = events.send(UpdateEvent::Failed(error));
            }
        }
        context.request_repaint();
    });
}

enum DownloadError {
    Cancelled,
    Failed(String),
}

impl From<std::io::Error> for DownloadError {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

fn download_and_stage(
    info: &UpdateInfo,
    cancel: &AtomicBool,
    events: &Sender<UpdateEvent>,
    context: &egui::Context,
) -> Result<(), DownloadError> {
    let stage = stage_root(&info.version);
    let payload = stage.join("payload");
    let zip_path = stage.join("update.zip");
    let part_path = stage.join("update.zip.part");

    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&payload).map_err(|error| {
        DownloadError::Failed(format!(
            "Could not create the update folder `{}`: {error}",
            stage.display()
        ))
    })?;

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout(Duration::from_secs(30 * 60))
        .build();
    let response = agent
        .get(&info.zip_url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|error| DownloadError::Failed(format!("Update download failed: {error}")))?;

    let total = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0);

    let mut reader = response.into_reader();
    let mut writer = BufWriter::new(fs::File::create(&part_path)?);
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut written = 0_u64;
    let mut last_fraction = -1.0_f32;

    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(writer);
            let _ = fs::remove_file(&part_path);
            let _ = fs::remove_dir_all(&stage);
            return Err(DownloadError::Cancelled);
        }

        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read])?;
        hasher.update(&buffer[..read]);
        written += read as u64;

        let fraction = total.map(|total| (written as f32 / total as f32).clamp(0.0, 1.0));
        if let Some(fraction) = fraction {
            if (fraction - last_fraction).abs() >= 0.01 || fraction >= 1.0 {
                last_fraction = fraction;
                let _ = events.send(UpdateEvent::Progress(Some(fraction)));
                context.request_repaint();
            }
        } else if written % (1024 * 1024) < read as u64 {
            let _ = events.send(UpdateEvent::Progress(None));
            context.request_repaint();
        }
    }

    writer.flush()?;
    drop(writer);

    let Some(expected) = expected_sha256(&info.digest) else {
        let _ = fs::remove_file(&part_path);
        let _ = fs::remove_dir_all(&stage);
        return Err(DownloadError::Failed(
            "The update cannot be verified: the release has no SHA256 digest. Update cancelled."
                .to_string(),
        ));
    };
    let actual = hex_bytes(&hasher.finalize());
    if actual != expected {
        let _ = fs::remove_file(&part_path);
        let _ = fs::remove_dir_all(&stage);
        return Err(DownloadError::Failed(format!(
            "The update download failed its SHA256 check (expected {expected}, got {actual}). Try again."
        )));
    }

    fs::rename(&part_path, &zip_path)?;

    extract_zip(&zip_path, &payload)?;
    let _ = fs::remove_file(&zip_path);

    if !payload.join("wallpaper-workshop-gui.exe").is_file() {
        let _ = fs::remove_dir_all(&stage);
        return Err(DownloadError::Failed(
            "The update ZIP did not contain wallpaper-workshop-gui.exe.".to_string(),
        ));
    }

    Ok(())
}

fn extract_zip(zip_path: &Path, destination: &Path) -> Result<(), DownloadError> {
    let file = fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(BufReader::new(file))
        .map_err(|error| DownloadError::Failed(format!("Could not read update ZIP: {error}")))?;

    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(DownloadError::Failed(format!(
            "The update ZIP has more than {MAX_ARCHIVE_ENTRIES} entries. Update cancelled."
        )));
    }

    let mut extracted = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| {
            DownloadError::Failed(format!("Could not read update ZIP entry: {error}"))
        })?;
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let output = destination.join(relative);

        if entry.is_dir() {
            fs::create_dir_all(&output)?;
            continue;
        }

        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut writer = BufWriter::new(fs::File::create(&output)?);
        let remaining = MAX_EXTRACTED_BYTES.saturating_sub(extracted);
        let copied = std::io::copy(&mut (&mut entry).take(remaining + 1), &mut writer)?;
        if copied > remaining {
            return Err(DownloadError::Failed(format!(
                "The update ZIP expands past {MAX_EXTRACTED_BYTES} bytes. Update cancelled."
            )));
        }
        extracted = extracted.saturating_add(copied);
        writer.flush()?;
    }

    Ok(())
}

fn expected_sha256(digest: &Option<String>) -> Option<String> {
    let digest = digest.as_deref()?.trim();
    let hex = digest.strip_prefix("sha256:")?;
    (!hex.is_empty()).then(|| hex.to_ascii_lowercase())
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Removes update folders left by earlier runs or cancelled downloads.
pub fn cleanup_stale_stages() {
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("wallpaper-workshop-update-")
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

pub fn stage_root(version: &str) -> PathBuf {
    let safe: String = version
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        })
        .collect();
    std::env::temp_dir().join(format!("wallpaper-workshop-update-{safe}"))
}

/// Writes and launches the helper that replaces the running EXE after exit.
/// The caller must exit immediately after this succeeds.
pub fn apply_update(version: &str) -> Result<(), String> {
    let stage = stage_root(version);
    let payload = stage.join("payload");
    if !payload.join("wallpaper-workshop-gui.exe").is_file() {
        return Err("The downloaded update is incomplete. Try again.".to_string());
    }

    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not locate the running executable: {error}"))?;
    let install = executable
        .parent()
        .ok_or_else(|| "The running executable has no parent folder.".to_string())?
        .to_path_buf();

    let probe = install.join(format!(".update-write-test-{}", std::process::id()));
    fs::write(&probe, b"test").map_err(|error| {
        format!(
            "The install folder `{}` is not writable: {error}. Move the app to a writable folder.",
            install.display()
        )
    })?;
    let _ = fs::remove_file(&probe);

    let helper = stage.join("apply-update.cmd");
    let script = format!(
        r#"@echo off
setlocal
set tries=0
:wait
tasklist /FI "PID eq {pid}" /NH 2>nul | find "{pid}" >nul
if not errorlevel 1 (
  ping 127.0.0.1 -n 2 >nul
  goto wait
)
:copy
robocopy "{payload}" "{install}" /E /R:1 /W:1 /NFL /NDL /NJH /NJS /NP >nul
if errorlevel 8 goto retry
goto copied
:retry
set /a tries+=1
if %tries% GEQ 3 goto failed
ping 127.0.0.1 -n 3 >nul
goto copy
:failed
start "" /D "{install}" "{install}\wallpaper-workshop-gui.exe"
del "%~f0" >nul 2>nul
endlocal
exit /b 1
:copied
start "" /D "{install}" "{install}\wallpaper-workshop-gui.exe"
rmdir /s /q "{payload}"
del "%~f0" >nul 2>nul
endlocal
"#,
        pid = std::process::id(),
        payload = payload.display(),
        install = install.display()
    )
    .replace('\n', "\r\n");
    fs::write(&helper, script)
        .map_err(|error| format!("Could not write the update helper: {error}"))?;

    let mut command = Command::new("cmd.exe");
    command
        .arg("/C")
        .arg(&helper)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .map_err(|error| format!("Could not start the update helper: {error}"))?;

    Ok(())
}

fn version_is_newer(latest: &str, current: &str) -> bool {
    let Some(latest) = parse_version(latest) else {
        return false;
    };
    let Some(current) = parse_version(current) else {
        return false;
    };

    let length = latest.len().max(current.len());
    for index in 0..length {
        let left = latest.get(index).copied().unwrap_or(0);
        let right = current.get(index).copied().unwrap_or(0);
        if left != right {
            return left > right;
        }
    }
    false
}

fn parse_version(version: &str) -> Option<Vec<u64>> {
    let version = version.trim().trim_start_matches('v');
    let parts: Option<Vec<u64>> = version
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect();
    let parts = parts?;
    (!parts.is_empty()).then_some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_numerically() {
        assert!(version_is_newer("1.10.0", "1.9.9"));
        assert!(version_is_newer("2.0", "1.99.99"));
        assert!(version_is_newer("1.2.1", "1.2.0"));
        assert!(!version_is_newer("1.2.0", "1.2.0"));
        assert!(!version_is_newer("1.2", "1.2.0"));
        assert!(!version_is_newer("v1.1.9", "1.2.0"));
        assert!(!version_is_newer("not-a-version", "1.2.0"));
    }

    #[test]
    #[ignore = "hits the GitHub API"]
    fn live_check_finds_latest_release() {
        let info = check_latest("1.1.9").expect("check should reach GitHub");
        let info = info.expect("1.2.0 should be newer than 1.1.9");
        assert_eq!(info.version, "1.2.0");
        assert!(info.zip_url.ends_with(".zip"));
    }

    #[test]
    fn parses_sha256_digests() {
        assert_eq!(
            expected_sha256(&Some("sha256:ABC123".to_string())).as_deref(),
            Some("abc123")
        );
        assert!(expected_sha256(&Some("md5:abc".to_string())).is_none());
        assert!(expected_sha256(&None).is_none());
        assert_eq!(hex_bytes(&[0xab, 0x01]), "ab01");
    }

    #[test]
    fn rejects_a_missing_downloaded_payload() {
        let version = format!(
            "test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let error = apply_update(&version).unwrap_err();
        assert!(error.contains("incomplete"));
        let _ = fs::remove_dir_all(stage_root(&version));
    }

    #[test]
    fn builds_safe_stage_path() {
        let path = stage_root("v1.2.3/../../evil");
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("wallpaper-workshop-update-"));
        assert!(!name.contains('/'));
        assert!(!name.contains('\\'));
    }
}
