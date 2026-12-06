//! Run logs for the CLI.
//!
//! Downloads append to `out.txt` and `err.txt` in the working directory. The
//! files are opened once per process; if either cannot be created the CLI keeps
//! running without logging.

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use wallpaper_workshop_installer::downloader::{DownloadObserver, OutputSource};

struct Files {
    out: Mutex<BufWriter<File>>,
    err: Mutex<BufWriter<File>>,
}

static LOG: OnceLock<Files> = OnceLock::new();

fn open(dir: &Path, name: &str) -> std::io::Result<File> {
    fs::create_dir_all(dir)?;
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name))
}

/// Opens the two log files. Returns `false` when they are unavailable; the
/// caller still works, just without a log.
pub fn init(dir: &Path) -> bool {
    let (Ok(out), Ok(err)) = (open(dir, "out.txt"), open(dir, "err.txt")) else {
        return false;
    };

    LOG.set(Files {
        out: Mutex::new(BufWriter::new(out)),
        err: Mutex::new(BufWriter::new(err)),
    })
    .is_ok()
}

fn write(slot: fn(&Files) -> &Mutex<BufWriter<File>>, line: &str) {
    let Some(files) = LOG.get() else {
        return;
    };
    let Ok(mut writer) = slot(files).lock() else {
        return;
    };
    // Flushed per line so a crash or a killed process still leaves the last
    // output on disk.
    let _ = writeln!(writer, "{line}");
    let _ = writer.flush();
}

/// Appends one line to `out.txt`.
pub fn out(line: &str) {
    write(|files| &files.out, line);
}

/// Appends one line to `err.txt`.
pub fn err(line: &str) {
    write(|files| &files.err, line);
}

/// True for the downloader's bare `12.34%` progress lines, which would flood
/// the log without telling a reader anything a later line does not.
fn progress_only(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed
        .strip_suffix('%')
        .is_some_and(|value| value.trim().parse::<f32>().is_ok())
}

/// Mirrors downloader output into the log files. Console echo stays on; this
/// only adds the files.
pub struct FileObserver;

impl DownloadObserver for FileObserver {
    fn on_output(&self, line: &str, source: OutputSource) {
        if progress_only(line) {
            return;
        }
        match source {
            OutputSource::Stdout => out(line),
            OutputSource::Stderr => err(line),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::progress_only;

    #[test]
    fn skips_bare_progress_lines_only() {
        assert!(progress_only("12.34%"));
        assert!(progress_only("  100.00%  "));
        assert!(!progress_only("Downloading 12.34%"));
        assert!(!progress_only("12.34"));
        assert!(!progress_only("%"));
    }
}
