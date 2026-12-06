//! One GUI instance per user. A second launch asks the first window to focus,
//! then exits. The TCP socket is only a local handshake; it never leaves the
//! machine and does not carry data.

use std::io::{BufRead, BufReader, Write};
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
            // Only treat the running server as our window when it answers with
            // the expected reply; another program may hold the port instead.
            if ask_existing_instance() {
                return Instance::Secondary;
            }
            // The port is owned by something that is not our GUI. Start, but
            // skip the guard instead of blocking.
            match TcpListener::bind(("127.0.0.1", 0)) {
                Ok(listener) => Instance::Primary(listener),
                Err(_) => Instance::Secondary,
            }
        }
    }
}

/// Asks the process holding the port to focus its window. Returns true only
/// when it answers with the expected line.
fn ask_existing_instance() -> bool {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", PORT)) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    if stream.write_all(b"focus\n").is_err() {
        return false;
    }
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).is_ok() && reply.trim() == "wallpaper-workshop"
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
