//! Control for the standalone Workshop browser process.
//!
//! The browser runs as `wallpaper-workshop-browser.exe` next to the GUI. It
//! prints intercepted Workshop IDs to stdout and the GUI reads them here.
//! A separate process is required because winit allows one event loop per
//! process and eframe already owns the GUI's loop.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// Handle returned to the egui app after the browser process starts.
#[derive(Clone)]
pub struct BrowserHandle {
    /// Workshop IDs that the browser has intercepted, not yet enqueued.
    pub pending_ids: Arc<Mutex<Vec<String>>>,
    /// True while the browser process is alive.
    pub is_open: Arc<AtomicBool>,
    /// Last error encountered by the browser process, if any.
    pub error: Arc<Mutex<Option<String>>>,
    child: Arc<Mutex<Option<Child>>>,
}

impl BrowserHandle {
    /// Drain and return all pending IDs collected since the last call.
    pub fn drain_pending(&self) -> Vec<String> {
        let mut guard = self.pending_ids.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    }

    /// True if the browser OS window is still alive.
    pub fn is_alive(&self) -> bool {
        self.is_open.load(Ordering::Relaxed)
    }

    /// Ends the browser process.
    pub fn close(&self) {
        self.is_open.store(false, Ordering::Relaxed);
        let child = self.child.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Takes the error if one occurred.
    pub fn take_error(&self) -> Option<String> {
        let mut guard = self.error.lock().unwrap_or_else(|e| e.into_inner());
        guard.take()
    }
}

fn browser_program() -> Option<PathBuf> {
    let path = std::env::current_exe()
        .ok()?
        .parent()?
        .join("wallpaper-workshop-browser.exe");
    path.is_file().then_some(path)
}

/// Starts the browser process. Returns a handle immediately.
pub fn spawn() -> BrowserHandle {
    let pending_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let is_open = Arc::new(AtomicBool::new(false));
    let error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));

    let handle = BrowserHandle {
        pending_ids: Arc::clone(&pending_ids),
        is_open: Arc::clone(&is_open),
        error: Arc::clone(&error),
        child: Arc::clone(&child_slot),
    };

    let Some(program) = browser_program() else {
        set_error(
            &error,
            "wallpaper-workshop-browser.exe is missing. Build the workspace or place it next to the GUI."
                .to_string(),
        );
        return handle;
    };

    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    // No console window flash on Windows.
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(spawn_error) => {
            set_error(
                &error,
                format!("Could not start the Workshop browser: {spawn_error}"),
            );
            return handle;
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    *child_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
    is_open.store(true, Ordering::Relaxed);

    if let Some(stdout) = stdout {
        let ids = Arc::clone(&pending_ids);
        let alive = Arc::clone(&is_open);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else {
                    break;
                };
                let id = line.trim();
                if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                let mut guard = ids.lock().unwrap_or_else(|e| e.into_inner());
                if !guard.iter().any(|known| known == id) {
                    guard.push(id.to_string());
                }
            }
            alive.store(false, Ordering::Relaxed);
        });
    }

    if let Some(stderr) = stderr {
        let slot = Arc::clone(&error);
        thread::spawn(move || {
            let mut last = None;
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let line = line.trim().to_string();
                if !line.is_empty() {
                    last = Some(line);
                }
            }
            if let Some(line) = last {
                set_error(&slot, line);
            }
        });
    }

    handle
}

fn set_error(slot: &Arc<Mutex<Option<String>>>, message: String) {
    eprintln!("[Browser] {message}");
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(message);
    }
}

#[cfg(test)]
mod tests {
    use super::BrowserHandle;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    #[test]
    fn drains_pending_ids() {
        let pending = Arc::new(Mutex::new(vec!["123".to_string(), "456".to_string()]));
        let handle = BrowserHandle {
            pending_ids: Arc::clone(&pending),
            is_open: Arc::new(AtomicBool::new(true)),
            error: Arc::new(Mutex::new(None)),
            child: Arc::new(Mutex::new(None)),
        };
        assert!(handle.is_alive());
        assert_eq!(handle.drain_pending(), vec!["123", "456"]);
        assert!(handle.drain_pending().is_empty());
        handle.close();
        assert!(!handle.is_alive());
    }
}
