//! One GUI instance per user. A second launch asks the first window to focus,
//! then exits. The TCP socket is only a local handshake; it never leaves the
//! machine and does not carry data.

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Fixed loopback port. A stale process releases it automatically.
const PORT: u16 = 47_831;

pub enum Instance {
    Primary(TcpListener),
    Secondary,
}

/// Tries to become the only GUI instance. A second instance asks the first to
/// focus and returns `Secondary`.
pub fn claim() -> Instance {
    match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(listener) => Instance::Primary(listener),
        Err(_) => {
            if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", PORT)) {
                let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
                let _ = stream.write_all(b"focus\n");
                Instance::Secondary
            } else {
                // The port is owned by something that is not accepting
                // connections. Start, but skip the guard instead of blocking.
                match TcpListener::bind(("127.0.0.1", 0)) {
                    Ok(listener) => Instance::Primary(listener),
                    Err(_) => Instance::Secondary,
                }
            }
        }
    }
}

/// Accepts focus requests until the process exits.
pub fn serve(listener: TcpListener, context: egui::Context, focus: Arc<AtomicBool>) {
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            focus.store(true, Ordering::Relaxed);
            context.request_repaint();
            let _ = (&stream).write_all(b"wallpaper-workshop\n");
        }
    });
}
