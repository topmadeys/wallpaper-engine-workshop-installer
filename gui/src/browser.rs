//! Embedded Workshop browser window.
//!
//! The GUI re-launches its own executable with `--workshop-browser` and talks
//! to this window over stdout. winit allows one event loop per process and
//! eframe already owns the GUI's loop, so the browser still needs a separate
//! process even though it ships inside the same executable.
//!
//! Prints each intercepted Workshop ID to stdout, one per line, and exits when
//! the window closes.

use std::io::Write;

use wallpaper_workshop_installer::workshop;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};
use wry::WebViewBuilder;

const WORKSHOP_URL: &str =
    "https://steamcommunity.com/workshop/browse/?appid=431960&browsesort=trend";

/// Steam's cookie banner sits over the page and its buttons are hard to hit in
/// the embedded webview. Reject optional cookies as soon as the banner shows.
///
/// The banner text is localized, so the script finds it by the stable
/// `cookiepreferences` link instead of English button labels, then clicks the
/// last button (Reject All in every Steam locale).
const DISMISS_COOKIES_JS: &str = r#"
(function () {
    function cookieDialog() {
        var link = document.querySelector('a[href*="cookiepreferences"]');
        if (link) {
            var dialog = link.closest('dialog');
            if (dialog) return dialog;
        }

        var dialogs = document.querySelectorAll('dialog');
        for (var i = 0; i < dialogs.length; i++) {
            var text = (dialogs[i].textContent || '').toLowerCase();
            if (text.indexOf('cookie') >= 0 && dialogs[i].querySelector('button')) {
                return dialogs[i];
            }
        }
        return null;
    }

    function dismiss() {
        var dialog = cookieDialog();
        if (dialog) {
            var buttons = dialog.querySelectorAll('button');
            if (buttons.length > 0) {
                buttons[buttons.length - 1].click();
            }
            try { dialog.close(); } catch (error) {}
            dialog.style.display = 'none';
            return true;
        }

        var nodes = document.querySelectorAll('button, [role="button"]');
        for (var i = 0; i < nodes.length; i++) {
            var text = (nodes[i].textContent || '').trim().toLowerCase();
            if (text === 'reject all' || text === 'accept all') {
                nodes[i].click();
                return true;
            }
        }
        return false;
    }

    if (dismiss()) return;
    var tries = 0;
    var timer = setInterval(function () {
        tries += 1;
        if (dismiss() || tries > 150) clearInterval(timer);
    }, 400);
})();
"#;

/// Runs the browser event loop. Called before the GUI initializes.
pub fn run() {
    let mut builder = winit::event_loop::EventLoop::<()>::builder();
    #[cfg(target_os = "windows")]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        builder.with_any_thread(true);
    }

    let event_loop = match builder.build() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            eprintln!("EventLoop creation failed: {error}");
            std::process::exit(1);
        }
    };

    let mut app = BrowserApp {
        window: None,
        webview: None,
    };
    if let Err(error) = event_loop.run_app(&mut app) {
        eprintln!("Browser event loop error: {error}");
    }
}

struct BrowserApp {
    window: Option<Window>,
    webview: Option<wry::WebView>,
}

impl ApplicationHandler<()> for BrowserApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let attrs = WindowAttributes::default()
            .with_title("Workshop Browser - Wallpaper Engine")
            .with_inner_size(winit::dpi::LogicalSize::new(1_100u32, 760u32))
            .with_min_inner_size(winit::dpi::LogicalSize::new(640u32, 480u32));

        let window = match event_loop.create_window(attrs) {
            Ok(window) => window,
            Err(error) => {
                eprintln!("Failed to create window: {error}");
                event_loop.exit();
                return;
            }
        };

        // Keep WebView2's profile out of the install folder.
        let data_dir = std::env::var_os("LOCALAPPDATA").map(|base| {
            std::path::PathBuf::from(base)
                .join("wallpaper-workshop")
                .join("WebView2")
        });
        if let Some(dir) = &data_dir {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut context = wry::WebContext::new(data_dir);

        let webview = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(WORKSHOP_URL)
            .with_initialization_script(DISMISS_COOKIES_JS)
            .with_navigation_handler(|url| {
                if let Some(id) = workshop::item_id_from_url(&url) {
                    let stdout = std::io::stdout();
                    let mut lock = stdout.lock();
                    let _ = writeln!(lock, "{id}");
                    let _ = lock.flush();
                }
                // Keep the browse page open; the item is queued by the GUI.
                workshop::item_id_from_url(&url).is_none()
            })
            .build(&window);

        match webview {
            Ok(webview) => {
                self.webview = Some(webview);
                // Clicks only reach WebView2 once its host window has focus.
                window.focus_window();
                self.window = Some(window);
            }
            Err(error) => {
                eprintln!(
                    "WebView2 failed to initialize: {error}. Check if Microsoft Edge WebView2 Runtime is installed."
                );
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        if let WindowEvent::CloseRequested = event {
            event_loop.exit();
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // wry wants the webview dropped before its window.
        self.webview = None;
        self.window = None;
    }
}
