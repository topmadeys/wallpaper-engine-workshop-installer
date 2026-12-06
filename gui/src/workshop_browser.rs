//! Workshop browser — WebView2 window that intercepts Workshop item URLs
//! and forwards the extracted IDs back to the egui app.
//!
//! The browser runs on its own OS thread with its own winit event loop.
//! Communication with egui happens through shared thread-safe objects:
//!   - `pending_ids`: IDs intercepted by JS -> app calls `enqueue()`
//!   - `close_requested`: set to `true` by the app when it wants the window closed
//!   - `is_open`: `true` while the browser thread and window are alive
//!   - `error`: captures initialization or runtime errors for the GUI log

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes, WindowId};
use wry::WebViewBuilder;

#[cfg(target_os = "windows")]
use winit::platform::windows::EventLoopBuilderExtWindows;

/// Handle returned to the egui app after the browser thread is spawned.
#[derive(Clone)]
pub struct BrowserHandle {
    /// Workshop IDs that the browser has intercepted, not yet enqueued.
    pub pending_ids: Arc<Mutex<Vec<String>>>,
    /// Set to true to request the browser window close.
    pub close_requested: Arc<AtomicBool>,
    /// True while the browser thread is alive.
    pub is_open: Arc<AtomicBool>,
    /// Last error encountered by the browser thread, if any.
    pub error: Arc<Mutex<Option<String>>>,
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

    /// Ask the browser thread to close its window.
    pub fn close(&self) {
        self.close_requested.store(true, Ordering::Relaxed);
    }

    /// Takes the error if one occurred.
    pub fn take_error(&self) -> Option<String> {
        let mut guard = self.error.lock().unwrap_or_else(|e| e.into_inner());
        guard.take()
    }
}

/// URL to open in the Workshop browser.
const WORKSHOP_URL: &str =
    "https://steamcommunity.com/workshop/browse/?appid=431960&browsesort=trend";

/// Extracts a Workshop item ID from a Steam Community item URL.
///
/// Collections and guides share this URL shape; those fail later with the
/// normal "no project.json" message instead of being mistaken for a profile.
fn item_id_from_url(url: &str) -> Option<String> {
    let lowered = url.to_ascii_lowercase();
    if !lowered.starts_with("https://steamcommunity.com/")
        && !lowered.starts_with("http://steamcommunity.com/")
    {
        return None;
    }
    if !lowered.contains("/sharedfiles/filedetails/") {
        return None;
    }
    wallpaper_workshop_installer::workshop::extract_workshop_id(url)
}

/// Spawn the browser window on a background thread. Returns a [`BrowserHandle`]
/// immediately; the window appears asynchronously.
pub fn spawn() -> BrowserHandle {
    let pending_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let close_requested = Arc::new(AtomicBool::new(false));
    let is_open = Arc::new(AtomicBool::new(true));
    let error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    let handle = BrowserHandle {
        pending_ids: Arc::clone(&pending_ids),
        close_requested: Arc::clone(&close_requested),
        is_open: Arc::clone(&is_open),
        error: Arc::clone(&error),
    };

    thread::spawn(move || {
        run_browser(pending_ids, close_requested, is_open, error);
    });

    handle
}

// ── Internal: browser event loop ────────────────────────────────────────────

struct BrowserApp {
    pending_ids: Arc<Mutex<Vec<String>>>,
    close_requested: Arc<AtomicBool>,
    is_open: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    window: Option<Window>,
    webview: Option<wry::WebView>,
}

impl ApplicationHandler for BrowserApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let attrs = WindowAttributes::default()
            .with_title("Workshop Browser — Wallpaper Engine")
            .with_inner_size(winit::dpi::LogicalSize::new(1_100u32, 760u32))
            .with_min_inner_size(winit::dpi::LogicalSize::new(640u32, 480u32));

        let window = match event_loop.create_window(attrs) {
            Ok(w) => w,
            Err(e) => {
                let msg = format!("Failed to create window: {e}");
                eprintln!("[BrowserThread] {msg}");
                if let Ok(mut guard) = self.error.lock() {
                    *guard = Some(msg);
                }
                self.is_open.store(false, Ordering::Relaxed);
                event_loop.exit();
                return;
            }
        };

        let pending_ids = Arc::clone(&self.pending_ids);

        let webview = WebViewBuilder::new()
            .with_url(WORKSHOP_URL)
            .with_navigation_handler(move |url| {
                let Some(id) = item_id_from_url(&url) else {
                    return true;
                };
                let mut guard = pending_ids.lock().unwrap_or_else(|e| e.into_inner());
                if !guard.contains(&id) {
                    guard.push(id);
                }
                // Keep the browse page open; the item is queued instead.
                false
            })
            .build(&window);

        match webview {
            Ok(wv) => {
                self.webview = Some(wv);
                self.window = Some(window);
            }
            Err(e) => {
                let msg = format!("WebView2 failed to initialize: {e}. Check if Microsoft Edge WebView2 Runtime is installed.");
                eprintln!("[BrowserThread] {msg}");
                if let Ok(mut guard) = self.error.lock() {
                    *guard = Some(msg);
                }
                self.is_open.store(false, Ordering::Relaxed);
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::RedrawRequested => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            _ => {}
        }

        // Check if the egui side requested a close.
        if self.close_requested.load(Ordering::Relaxed) {
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.close_requested.load(Ordering::Relaxed) {
            event_loop.exit();
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // Drop the webview before the window; wry requires this ordering.
        self.webview = None;
        self.window = None;
        self.is_open.store(false, Ordering::Relaxed);
    }
}

fn run_browser(
    pending_ids: Arc<Mutex<Vec<String>>>,
    close_requested: Arc<AtomicBool>,
    is_open: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
) {
    let mut builder = winit::event_loop::EventLoop::builder();
    #[cfg(target_os = "windows")]
    builder.with_any_thread(true);

    let event_loop = match builder.build() {
        Ok(el) => el,
        Err(e) => {
            let msg = format!("EventLoop creation failed: {e}");
            eprintln!("[BrowserThread] {msg}");
            if let Ok(mut guard) = error.lock() {
                *guard = Some(msg);
            }
            is_open.store(false, Ordering::Relaxed);
            return;
        }
    };

    let mut app = BrowserApp {
        pending_ids,
        close_requested,
        is_open: Arc::clone(&is_open),
        error: Arc::clone(&error),
        window: None,
        webview: None,
    };

    if let Err(e) = event_loop.run_app(&mut app) {
        let msg = format!("Browser event loop error: {e}");
        eprintln!("[BrowserThread] {msg}");
        if let Ok(mut guard) = error.lock() {
            *guard = Some(msg);
        }
    }

    is_open.store(false, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::item_id_from_url;

    #[test]
    fn parses_workshop_item_urls() {
        assert_eq!(
            item_id_from_url("https://steamcommunity.com/sharedfiles/filedetails/?id=123"),
            Some("123".to_string())
        );
        assert_eq!(
            item_id_from_url(
                "https://steamcommunity.com/sharedfiles/filedetails/?id=987654321&searchtext=space"
            ),
            Some("987654321".to_string())
        );
        assert_eq!(
            item_id_from_url("https://STEAMCOMMUNITY.com/sharedfiles/filedetails/?id=9"),
            Some("9".to_string())
        );
    }

    #[test]
    fn ignores_non_item_urls() {
        assert_eq!(
            item_id_from_url("https://steamcommunity.com/workshop/browse/?appid=431960"),
            None
        );
        assert_eq!(
            item_id_from_url("https://steamcommunity.com/id/someone/?id=123"),
            None
        );
        assert_eq!(
            item_id_from_url("https://example.com/sharedfiles/filedetails/?id=123"),
            None
        );
        assert_eq!(item_id_from_url("steam://url/CommunityFilePage/123"), None);
    }
}
