//! File logging for `tracing` (SPEC 5.1, SEC-10): `~/Library/Logs/Inkterm/inkterm.log`, the
//! directory created `0700`, the file `0600`. Level from `INKTERM_LOG`
//! (`error|warn|info|debug|trace`, default `info`).
//!
//! A small subscriber of our own: `tracing-subscriber` is not in the pinned dependency set.
//! Rules for callers: never log terminal content (output, titles, keys, pasted text) at
//! `info` or above; titles and other content may appear only at `trace`, which the user sets
//! explicitly (SEC-10).
//!
//! A panic hook (D120) writes the panic message, location and a backtrace to the same file
//! before the default hook runs (and before an abort), through its own handle of the file:
//! never through the subscriber's lock, which the panicking thread may hold.

use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Log rotation threshold: a larger file is renamed to `inkterm.log.1` at start.
const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

/// Longest panic record the hook writes (message plus backtrace); the rest is cut.
const MAX_PANIC_BYTES: usize = 64 * 1024;

/// Longest panic message the hook writes: a message can carry runtime or terminal text
/// (a failed `str` slice, an `expect` on parsed input; SEC-10), so only its start is kept.
const MAX_PANIC_MESSAGE_BYTES: usize = 512;

/// The panic hook's own handle of the log file (D120).
static PANIC_LOG: OnceLock<File> = OnceLock::new();

/// Parses `INKTERM_LOG`.
#[must_use]
pub fn parse_level(value: Option<&str>) -> Level {
    match value.map(str::to_ascii_lowercase).as_deref() {
        Some("error") => Level::ERROR,
        Some("warn") => Level::WARN,
        Some("debug") => Level::DEBUG,
        Some("trace") => Level::TRACE,
        _ => Level::INFO,
    }
}

/// SEC-10: events of other crates (winit logs whole queued window events, which can carry
/// typed text) are capped at `warn` unless the user asked for `trace`.
#[must_use]
pub fn enabled_for(max: Level, target: &str, level: Level) -> bool {
    if level > max {
        return false;
    }
    let ours =
        target == "inkterm" || target.starts_with("inkterm::") || target.starts_with("inkterm_");
    ours || max == Level::TRACE || level <= Level::WARN
}

/// Default log directory.
#[must_use]
pub fn log_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Logs/Inkterm"))
}

/// Opens (creating with private modes) the log file inside `dir`.
///
/// # Errors
/// The directory or file cannot be created.
pub fn open_log(dir: &Path) -> std::io::Result<(File, PathBuf)> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    // A directory created earlier with wider permissions is tightened too (SEC-10).
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    let path = dir.join("inkterm.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        // The file being rotated keeps its mode through the rename, so it is made private first.
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        let rotated = dir.join("inkterm.log.1");
        if std::fs::rename(&path, &rotated).is_ok() {
            let _ = std::fs::set_permissions(&rotated, std::fs::Permissions::from_mode(0o600));
        }
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)?;
    // A file created earlier with wider permissions is tightened.
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    Ok((file, path))
}

/// The subscriber: one line per event, `secs.millis +elapsed LEVEL target: message k=v`.
pub struct FileSubscriber {
    level: Level,
    out: Mutex<File>,
    start: Instant,
    next_span: AtomicU64,
    echo_errors: bool,
}

impl FileSubscriber {
    /// A subscriber writing events at `level` and above to `file`; errors are also echoed to
    /// stderr when `echo_errors`.
    #[must_use]
    pub fn new(file: File, level: Level, echo_errors: bool) -> Self {
        Self {
            level,
            out: Mutex::new(file),
            start: Instant::now(),
            next_span: AtomicU64::new(1),
            echo_errors,
        }
    }
}

struct Fields(String);

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, " {value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            let _ = write!(self.0, " {value}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }
}

impl Subscriber for FileSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        enabled_for(self.level, metadata.target(), *metadata.level())
    }

    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(tracing::level_filters::LevelFilter::from_level(self.level))
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(self.next_span.fetch_add(1, Ordering::Relaxed).max(1))
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        let line = format!(
            "{}.{:03} +{:.3}s {:5} {}:{}\n",
            wall.as_secs(),
            wall.subsec_millis(),
            self.start.elapsed().as_secs_f64(),
            meta.level(),
            meta.target(),
            fields.0
        );
        if let Ok(mut f) = self.out.lock() {
            let _ = f.write_all(line.as_bytes());
        }
        if self.echo_errors && *meta.level() == Level::ERROR {
            eprint!("inkterm: {line}");
        }
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

/// Installs the file subscriber. Returns the log path, or `None` when logging could not be
/// set up (the app runs without logs then; the reason goes to stderr).
pub fn init() -> Option<PathBuf> {
    let level = parse_level(std::env::var("INKTERM_LOG").ok().as_deref());
    let dir = log_dir()?;
    match open_log(&dir) {
        Ok((file, path)) => {
            match file.try_clone() {
                Ok(dup) => install_panic_hook(dup),
                Err(e) => eprintln!("inkterm: no panic record in the log: {e}"),
            }
            let sub = FileSubscriber::new(file, level, true);
            if tracing::subscriber::set_global_default(sub).is_err() {
                eprintln!("inkterm: a log subscriber is already installed");
            }
            Some(path)
        }
        Err(e) => {
            eprintln!("inkterm: cannot open the log in {}: {e}", dir.display());
            None
        }
    }
}

/// Installs the panic hook (D120): the record goes to `file`, then the previous hook (the
/// default one prints to stderr) runs. Installed once; later calls do nothing.
fn install_panic_hook(file: File) {
    if PANIC_LOG.set(file).is_err() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(mut f) = PANIC_LOG.get() {
            let payload = info.payload();
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("Box<dyn Any>");
            let location = info
                .location()
                .map_or_else(|| "?".to_owned(), ToString::to_string);
            let thread = std::thread::current();
            let backtrace = std::backtrace::Backtrace::force_capture().to_string();
            let wall = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let record = panic_record(
                wall,
                thread.name().unwrap_or("<unnamed>"),
                &location,
                message,
                &backtrace,
            );
            // `&File` writes without a lock; the file is opened in append mode.
            let _ = f.write_all(record.as_bytes());
        }
        previous(info);
    }));
}

/// One panic record: a log-style first line, then the backtrace, at most
/// [`MAX_PANIC_BYTES`] long.
fn panic_record(
    wall: std::time::Duration,
    thread: &str,
    location: &str,
    message: &str,
    backtrace: &str,
) -> String {
    let message = cap_message(message);
    let mut out = format!(
        "{}.{:03} PANIC thread '{thread}' panicked at {location}: {message}\nbacktrace:\n{backtrace}",
        wall.as_secs(),
        wall.subsec_millis(),
    );
    if out.len() > MAX_PANIC_BYTES {
        let mut cut = MAX_PANIC_BYTES;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push_str("\n[panic record cut]");
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// `message` cut to [`MAX_PANIC_MESSAGE_BYTES`] on a character boundary, with a marker.
fn cap_message(message: &str) -> std::borrow::Cow<'_, str> {
    if message.len() <= MAX_PANIC_MESSAGE_BYTES {
        return std::borrow::Cow::Borrowed(message);
    }
    let mut cut = MAX_PANIC_MESSAGE_BYTES;
    while !message.is_char_boundary(cut) {
        cut -= 1;
    }
    std::borrow::Cow::Owned(format!("{} [message cut]", &message[..cut]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panic_record_has_message_location_and_backtrace() {
        let r = panic_record(
            std::time::Duration::from_millis(1_500),
            "main",
            "src/x.rs:1:2",
            "boom",
            "   0: frame",
        );
        assert_eq!(
            r,
            "1.500 PANIC thread 'main' panicked at src/x.rs:1:2: boom\nbacktrace:\n   0: frame\n"
        );
    }

    #[test]
    fn panic_message_is_capped_on_a_char_boundary() {
        assert_eq!(cap_message("short"), "short");
        let long = "é".repeat(MAX_PANIC_MESSAGE_BYTES);
        let c = cap_message(&long);
        assert!(c.ends_with(" [message cut]"));
        let kept = c.trim_end_matches(" [message cut]");
        assert!(kept.len() <= MAX_PANIC_MESSAGE_BYTES);
        assert!(kept.chars().all(|ch| ch == 'é'));
        let r = panic_record(std::time::Duration::ZERO, "t", "l", &long, "bt");
        assert!(r.contains("[message cut]"));
    }

    #[test]
    fn panic_record_is_bounded() {
        let huge = "é".repeat(MAX_PANIC_BYTES);
        let r = panic_record(std::time::Duration::ZERO, "t", "l", "m", &huge);
        assert!(r.len() <= MAX_PANIC_BYTES + "\n[panic record cut]\n".len());
        assert!(r.ends_with("[panic record cut]\n"));
    }

    #[test]
    fn levels() {
        assert_eq!(parse_level(None), Level::INFO);
        assert_eq!(parse_level(Some("DEBUG")), Level::DEBUG);
        assert_eq!(parse_level(Some("trace")), Level::TRACE);
        assert_eq!(parse_level(Some("bogus")), Level::INFO);
    }

    #[test]
    fn third_party_targets_are_capped_at_warn_unless_trace() {
        assert!(enabled_for(Level::DEBUG, "inkterm::app", Level::DEBUG));
        assert!(enabled_for(
            Level::DEBUG,
            "inkterm_render::gpu",
            Level::DEBUG
        ));
        assert!(!enabled_for(
            Level::DEBUG,
            "winit::platform_impl::macos::app_state",
            Level::DEBUG
        ));
        assert!(!enabled_for(Level::INFO, "wgpu_core", Level::INFO));
        assert!(enabled_for(Level::DEBUG, "winit::x", Level::WARN));
        assert!(enabled_for(Level::TRACE, "winit::x", Level::DEBUG));
        assert!(!enabled_for(Level::INFO, "inkterm::app", Level::DEBUG));
    }

    #[test]
    fn log_file_is_private() {
        let tmp = tempfile::Builder::new()
            .prefix("inkterm-log-test-")
            .tempdir()
            .unwrap();
        // `open_log` creates its directory (0700): give it one inside the temp directory.
        let dir = tmp.path().join("logs");
        let (file, path) = open_log(&dir).unwrap();
        drop(file);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let dmode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(dmode, 0o700);
        // Re-opening a file with wider permissions tightens it.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let _ = open_log(&dir).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
