//! Workshop browser - WebView2 window that intercepts Workshop item URLs
//! and forwards the extracted IDs back to the egui app.
//!
//! winit allows exactly one event loop per process, so the loop is built once
//! and kept alive for the whole app. Opening and closing the browser creates
//! and drops only the window and webview, not the loop.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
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
    /// True while the browser window is alive.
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

/// Shared state for one browser window.
struct SessionState {
    pending_ids: Arc<Mutex<Vec<String>>>,
    close_requested: Arc<AtomicBool>,
    is_open: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
}

enum Command {
    Open(SessionState),
}

struct Service {
    commands: Sender<Command>,
    proxy: EventLoopProxy<()>,
}

static SERVICE: OnceLock<Result<Service, String>> = OnceLock::new();

/// Builds the one event loop this process may have, or returns its error.
///
/// winit's \`EventLoop\` is not \`Send\`, so it is built inside the browser thread
/// and the thread hands back only the command sender and wake-up proxy.
fn service() -> Result<&'static Service, String> {
    SERVICE
        .get_or_init(|| {
            let (ready, started) = mpsc::channel();

            thread::spawn(move || {
                let mut builder = winit::event_loop::EventLoop::<()>::builder();
                #[cfg(target_os = "windows")]
                builder.with_any_thread(true);

                let event_loop = match builder.build() {
                    Ok(event_loop) => event_loop,
                    Err(error) => {
                        let _ = ready.send(Err(format!("EventLoop creation failed: {error}")));
                        return;
                    }
                };

                let proxy = event_loop.create_proxy();
                let (commands, receiver) = mpsc::channel();
                let _ = ready.send(Ok(Service {
                    commands: commands.clone(),
                    proxy,
                }));
                run_browser(event_loop, receiver);
            });

            started
                .recv()
                .unwrap_or_else(|_| Err("browser thread exited before starting".to_string()))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Opens the browser window, starting the shared event loop on first use.
pub fn spawn() -> BrowserHandle {
    let state = SessionState {
        pending_ids: Arc::new(Mutex::new(Vec::new())),
        close_requested: Arc::new(AtomicBool::new(false)),
        is_open: Arc::new(AtomicBool::new(true)),
        error: Arc::new(Mutex::new(None)),
    };

    let handle = BrowserHandle {
        pending_ids: Arc::clone(&state.pending_ids),
        close_requested: Arc::clone(&state.close_requested),
        is_open: Arc::clone(&state.is_open),
        error: Arc::clone(&state.error),
    };

    match service() {
        Ok(service) => {
            let _ = service.commands.send(Command::Open(state));
            let _ = service.proxy.send_event(());
        }
        Err(message) => {
            handle.is_open.store(false, Ordering::Relaxed);
            if let Ok(mut guard) = handle.error.lock() {
                *guard = Some(message);
            }
        }
    }

    handle
}

struct Session {
    state: SessionState,
    // Order matters: wry wants the webview gone before its window.
    _webview: wry::WebView,
    _window: Window,
}

impl Drop for Session {
    fn drop(&mut self) {
        // wry requires the webview to go before the window.
        self.state.is_open.store(false, Ordering::Relaxed);
    }
}

struct BrowserApp {
    receiver: Receiver<Command>,
    session: Option<Session>,
}

impl BrowserApp {
    fn handle_commands(&mut self, event_loop: &ActiveEventLoop) {
        while let Ok(command) = self.receiver.try_recv() {
            match command {
                Command::Open(state) => self.open(event_loop, state),
            }
        }

        if self
            .session
            .as_ref()
            .is_some_and(|session| session.state.close_requested.load(Ordering::Relaxed))
        {
            self.session = None;
        }
    }

    fn open(&mut self, event_loop: &ActiveEventLoop, state: SessionState) {
        self.session = None;

        let attrs = WindowAttributes::default()
            .with_title("Workshop Browser - Wallpaper Engine")
            .with_inner_size(winit::dpi::LogicalSize::new(1_100u32, 760u32))
            .with_min_inner_size(winit::dpi::LogicalSize::new(640u32, 480u32));

        let window = match event_loop.create_window(attrs) {
            Ok(window) => window,
            Err(error) => {
                fail(&state, format!("Failed to create window: {error}"));
                return;
            }
        };

        let pending_ids = Arc::clone(&state.pending_ids);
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
            Ok(webview) => {
                self.session = Some(Session {
                    state,
                    _webview: webview,
                    _window: window,
                });
            }
            Err(error) => fail(
                &state,
                format!(
                    "WebView2 failed to initialize: {error}. Check if Microsoft Edge WebView2 Runtime is installed."
                ),
            ),
        }
    }
}

fn fail(state: &SessionState, message: String) {
    eprintln!("[BrowserThread] {message}");
    if let Ok(mut guard) = state.error.lock() {
        *guard = Some(message);
    }
    state.is_open.store(false, Ordering::Relaxed);
}

impl ApplicationHandler<()> for BrowserApp {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {}

    fn window_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        if let WindowEvent::CloseRequested = event {
            self.session = None;
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, _event: ()) {
        self.handle_commands(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.handle_commands(event_loop);
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.session = None;
    }
}

fn run_browser(event_loop: winit::event_loop::EventLoop<()>, receiver: Receiver<Command>) {
    let mut app = BrowserApp {
        receiver,
        session: None,
    };

    if let Err(error) = event_loop.run_app(&mut app) {
        eprintln!("[BrowserThread] Browser event loop error: {error}");
    }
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
