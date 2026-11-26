//! The server log (D-SS-28): 0600, append only, outcomes and counts, never terminal content,
//! input, a session id or a token (SEC-10).

use std::fmt;
use std::fs::{DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// An append-only log file; a failing log never disturbs the server.
pub struct Log {
    file: Mutex<Option<std::fs::File>>,
}

impl Log {
    /// Opens (creating, mode 0600, never through a symlink) the file at `path`; parents are
    /// created 0700. A failure gives a log that discards its lines.
    #[must_use]
    pub fn open(path: &Path) -> Self {
        if let Some(parent) = path.parent() {
            let _ = DirBuilder::new().recursive(true).mode(0o700).create(parent);
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .ok();
        Self {
            file: Mutex::new(file),
        }
    }

    /// A log that writes nowhere.
    #[must_use]
    pub fn none() -> Self {
        Self {
            file: Mutex::new(None),
        }
    }

    /// Appends one line: unix seconds and the message.
    pub fn line(&self, message: fmt::Arguments<'_>) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Ok(mut guard) = self.file.lock()
            && let Some(file) = guard.as_mut()
        {
            let _ = writeln!(file, "{secs} {message}");
        }
    }
}
