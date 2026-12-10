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
/// The banner text and its hashed class names change per locale and per Steam
/// build, so the script keys off the stable `cookiepreferences` link: it walks
/// up to the overlay root, clicks the reject button, and then hides the root so
/// a Steam build that ignores the click still cannot block the page.
const DISMISS_COOKIES_JS: &str = r#"
(function () {
    'use strict';
    if (window.__wwCookieGuard) return;
    window.__wwCookieGuard = true;

    // Reject labels across the locales Steam serves. The last button is the
    // reject button in every locale seen so far, so it stays the fallback.
    var REJECT = /(reject|decline|deny|refuse|necessary|essential|ablehnen|notwendig|refuser|nécessaire|rechazar|necesarias|rifiuta|necessari|recusar|necessários|отклон|отказ|необходим|odrzu|niezbędn|reddet|gerekli|拒绝|拒絕|拒否|거부|필수|kun nødvendige|endast nödvändiga|vain tarpeelliset|alleen noodzakelijke|samo neophodn|csak a szükséges|hanya yang diperlukan|chỉ cần thiết)/i;

    function bannerLink() {
        return document.querySelector('a[href*="cookiepreferences" i]');
    }

    // The banner is not always a <dialog> and its class names are hashed, so
    // find the overlay by walking up from the stable cookie-settings link.
    function bannerRoot(link) {
        var dialog = link.closest('dialog');
        if (dialog) return dialog;

        var node = link;
        var withButtons = null;
        while (node && node !== document.body && node !== document.documentElement) {
            var style = getComputedStyle(node);
            var rect = node.getBoundingClientRect();
            var overlay = style.position === 'fixed' || style.position === 'sticky';
            var wide = rect.width >= innerWidth * 0.5 && rect.height >= 60;
            var hasButtons = node.querySelector('button, [role="button"]');
            if ((overlay || wide) && hasButtons) {
                return node;
            }
            if (hasButtons) {
                withButtons = node;
            }
            node = node.parentElement;
        }
        return withButtons || link.parentElement;
    }

    function clickReject(root) {
        var buttons = root.querySelectorAll('button, [role="button"]');
        var fallback = null;
        for (var i = 0; i < buttons.length; i++) {
            var button = buttons[i];
            if (button.disabled) continue;
            if (REJECT.test((button.textContent || '').trim())) {
                button.click();
                return true;
            }
            fallback = button;
        }
        if (fallback) {
            fallback.click();
            return true;
        }
        return false;
    }

    function dismiss() {
        var link = bannerLink();
        var root = null;

        if (link) {
            root = bannerRoot(link);
        } else {
            var dialogs = document.querySelectorAll('dialog[open], [role="dialog"]');
            for (var i = 0; i < dialogs.length; i++) {
                if (/cookie/i.test(dialogs[i].textContent || '')) {
                    root = dialogs[i];
                    break;
                }
            }
        }
        if (!root) return false;

        clickReject(root);
        if (root.tagName === 'DIALOG') {
            try { root.close(); } catch (error) {}
        }

        // Some Steam builds keep the overlay in the top layer after a failed
        // click, so hide it and release any scroll lock it applied. Never hide
        // a node that also carries the page: an inline banner can share a
        // wrapper with the content, and the click above is enough there.
        var carriesPage = root.querySelector(
            '#application_config, #mainContents, #workshop_browse, .workshopBrowseItems'
        );
        if (!carriesPage) {
            root.style.setProperty('display', 'none', 'important');
            root.setAttribute('aria-hidden', 'true');
        }
        document.documentElement.style.setProperty('overflow', 'auto', 'important');
        if (document.body) {
            document.body.style.setProperty('overflow', 'auto', 'important');
        }
        return true;
    }

    function sweep() {
        try { dismiss(); } catch (error) {}
    }

    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', sweep, { once: true });
    } else {
        sweep();
    }
    window.addEventListener('load', sweep, { once: true });
    window.addEventListener('pageshow', sweep);

    // The banner can arrive after first paint or return after a soft
    // navigation. Watch additions cheaply, with a slow timer as a backstop.
    var pending = false;
    var observer = new MutationObserver(function (records) {
        if (pending) return;
        for (var i = 0; i < records.length; i++) {
            var added = records[i].addedNodes;
            for (var j = 0; j < added.length; j++) {
                var node = added[j];
                if (node.nodeType !== 1) continue;
                if ((node.matches && node.matches('dialog, [role="dialog"]')) ||
                    (node.querySelector &&
                        node.querySelector('a[href*="cookiepreferences" i], dialog, [role="dialog"]'))) {
                    pending = true;
                    setTimeout(function () { pending = false; sweep(); }, 100);
                    return;
                }
            }
        }
    });
    function observe() {
        if (document.documentElement) {
            observer.observe(document.documentElement, { childList: true, subtree: true });
        }
    }
    if (document.documentElement) {
        observe();
    } else {
        document.addEventListener('DOMContentLoaded', observe, { once: true });
    }
    setInterval(sweep, 1500);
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
            .with_initialization_script_for_main_only(DISMISS_COOKIES_JS, false)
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
