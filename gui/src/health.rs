//! Startup environment checks shown as one compact strip.
//!
//! All probes are cheap and tolerant: a missing tool is a warning with a fix
//! link, never a blocking dialog. The GUI can still run and report the same
//! problem when an install actually starts.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::Sender;

use wallpaper_workshop_installer::config::AppConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthFix {
    Settings,
    InstallDotnet,
    InstallWebview2,
    None,
}

#[derive(Debug, Clone)]
pub struct HealthCheck {
    /// i18n key for the short name.
    pub label: &'static str,
    pub ok: bool,
    /// Concrete observed value or error. Not translated: paths and versions.
    pub detail: String,
    pub fix: HealthFix,
}

#[derive(Debug, Clone, Default)]
pub struct HealthReport {
    pub checks: Vec<HealthCheck>,
}

impl HealthReport {
    pub fn all_ok(&self) -> bool {
        !self.checks.is_empty() && self.checks.iter().all(|check| check.ok)
    }

    pub fn problems(&self) -> impl Iterator<Item = &HealthCheck> {
        self.checks.iter().filter(|check| !check.ok)
    }
}

/// Runs the probes on a background thread. Results are best-effort; a dropped
/// receiver is fine.
pub fn probe_async(sender: Sender<HealthReport>, config: Option<AppConfig>) {
    std::thread::spawn(move || {
        let _ = sender.send(probe(config.as_ref()));
    });
}

pub fn probe(config: Option<&AppConfig>) -> HealthReport {
    HealthReport {
        checks: vec![
            check_depot_downloader(config),
            check_dotnet(),
            check_webview2(),
            check_myprojects(config),
        ],
    }
}

fn check_depot_downloader(config: Option<&AppConfig>) -> HealthCheck {
    match config.map(|config| config.depot_downloader_path.as_path()) {
        Some(path) if path.is_file() => HealthCheck {
            label: "health.depot",
            ok: true,
            detail: path.display().to_string(),
            fix: HealthFix::None,
        },
        Some(path) if path.as_os_str().is_empty() => HealthCheck {
            label: "health.depot",
            ok: false,
            detail: "Path is empty".to_string(),
            fix: HealthFix::Settings,
        },
        Some(path) => HealthCheck {
            label: "health.depot",
            ok: false,
            detail: format!("`{}` was not found", path.display()),
            fix: HealthFix::Settings,
        },
        None => HealthCheck {
            label: "health.depot",
            ok: false,
            detail: "No valid config.toml yet".to_string(),
            fix: HealthFix::Settings,
        },
    }
}

fn check_dotnet() -> HealthCheck {
    let output = Command::new("dotnet")
        .args(["--list-runtimes"])
        .output()
        .or_else(|_| {
            std::env::var_os("DOTNET_ROOT")
                .map(|root| Command::new(Path::new(&root).join("dotnet.exe")))
                .ok_or_else(|| {
                    std::io::Error::new(std::io::ErrorKind::NotFound, "DOTNET_ROOT is not set")
                })?
                .arg("--list-runtimes")
                .output()
        });

    let Ok(output) = output else {
        return HealthCheck {
            label: "health.dotnet",
            ok: false,
            detail: "The dotnet launcher was not found".to_string(),
            fix: HealthFix::InstallDotnet,
        };
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let installed = text.lines().any(|line| {
        line.contains("Microsoft.NETCore.App 9.")
            || line.contains("Microsoft.WindowsDesktop.App 9.")
    });

    HealthCheck {
        label: "health.dotnet",
        ok: installed,
        detail: if installed {
            "Microsoft.NETCore.App 9.x".to_string()
        } else {
            "The .NET 9 runtime is not installed".to_string()
        },
        fix: if installed {
            HealthFix::None
        } else {
            HealthFix::InstallDotnet
        },
    }
}

fn check_webview2() -> HealthCheck {
    const KEYS: [&str; 3] = [
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
        r"HKLM\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
        r"HKCU\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
    ];

    for key in KEYS {
        let Ok(output) = Command::new("reg")
            .args(["query", key, "/v", "pv"])
            .output()
        else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        if let Some(version) = text
            .lines()
            .find(|line| line.contains("pv"))
            .and_then(|line| line.split_whitespace().last())
        {
            return HealthCheck {
                label: "health.webview",
                ok: true,
                detail: version.to_string(),
                fix: HealthFix::None,
            };
        }
    }

    HealthCheck {
        label: "health.webview",
        ok: false,
        detail: "The WebView2 runtime was not found".to_string(),
        fix: HealthFix::InstallWebview2,
    }
}

fn check_myprojects(config: Option<&AppConfig>) -> HealthCheck {
    let Some(path) = config.map(|config| config.myprojects_path.as_path()) else {
        return HealthCheck {
            label: "health.projects",
            ok: false,
            detail: "No valid config.toml yet".to_string(),
            fix: HealthFix::Settings,
        };
    };

    if !path.is_dir() {
        return HealthCheck {
            label: "health.projects",
            ok: false,
            detail: format!("`{}` was not found", path.display()),
            fix: HealthFix::Settings,
        };
    }

    let probe = path.join(format!(".wallpaper-workshop-write-{}", std::process::id()));
    let writable = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .and_then(|_| fs::remove_file(&probe));

    match writable {
        Ok(()) => HealthCheck {
            label: "health.projects",
            ok: true,
            detail: path.display().to_string(),
            fix: HealthFix::None,
        },
        Err(error) => HealthCheck {
            label: "health.projects",
            ok: false,
            detail: format!("Not writable: {error}"),
            fix: HealthFix::Settings,
        },
    }
}
