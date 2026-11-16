//! File logging for `tracing` (SPEC 5.1, SEC-10): `~/Library/Logs/Inkterm/inkterm.log`, the
//! directory created `0700`, the file `0600`. Level from `INKTERM_LOG`
//! (`error|warn|info|debug|trace`, default `info`).
//!
//! A small subscriber of our own: `tracing-subscriber` is not in the pinned dependency set.
//! Rules for callers: never log terminal content (output, titles, keys, pasted text) at
//! `info` or above; titles and other content may appear only at `trace`, which the user sets
//! explicitly (SEC-10).

use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Log rotation threshold: a larger file is renamed to `inkterm.log.1` at start.
const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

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
    let path = dir.join("inkterm.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let _ = std::fs::rename(&path, dir.join("inkterm.log.1"));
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let dir = std::env::temp_dir().join(format!("inkterm-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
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
        let _ = std::fs::remove_dir_all(&dir);
    }
}
