//! Live reload (FR-CFG-1): a watcher thread that reloads the file 200 ms after the last change
//! and hands the result to a callback, and [`LiveConfig`], which keeps the last good
//! configuration when a reload is rejected.
//!
//! The watch is on the file's directory, not the file: editors that save atomically (write a
//! temporary file, rename it over the original; vim's backup-and-write; `sed -i`) replace the
//! inode, which a watch on the file itself would lose. When the directory does not exist yet,
//! the nearest existing ancestor is watched and the watch moves down as directories appear, so
//! a file created later is picked up. A symlinked file also watches its target's directory.
//! Every change in a watched directory schedules a reload; the reload compares the file's
//! bytes with the last delivered ones, so unrelated changes and repeated saves of the same
//! content deliver nothing. A deleted file keeps the current configuration.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};

use crate::diag::Diagnostic;
use crate::parse::{LoadResult, Loaded, parse_sized, read_capped};
use crate::schema::Config;

/// Quiet time after the last change before the file is read (FR-CFG-1).
pub const DEBOUNCE: Duration = Duration::from_millis(200);
/// Longest delay of a reload while changes keep arriving.
pub const MAX_DELAY: Duration = Duration::from_secs(1);

enum Msg {
    Changed,
    Stop,
}

/// Watches one config file; dropping it stops the thread.
pub struct ConfigWatcher {
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
    last: Delivered,
}

/// The bytes of the file the watcher last delivered (shared with its thread).
type Delivered = Arc<Mutex<Option<Vec<u8>>>>;

/// A handle that tells the watcher the Settings window wrote the file ([`ConfigWatcher::note`]).
#[derive(Clone)]
pub struct WatchNote(Delivered);

impl std::fmt::Debug for WatchNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WatchNote")
    }
}

impl WatchNote {
    /// The window wrote `bytes` and reloads at once: the watcher's event for that write finds
    /// the same bytes as already delivered and skips it (FR-SET-4), so the file is loaded once
    /// per write. The note is delivered when the window handles the write's completion (on the
    /// main thread), so a main thread blocked for more than the watcher's debounce (200 ms) can
    /// see the event first: that gives one benign duplicate reload of the same bytes.
    pub fn written(&self, bytes: &[u8]) {
        if let Ok(mut last) = self.0.lock() {
            *last = Some(bytes.to_vec());
        }
    }
}

impl std::fmt::Debug for ConfigWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConfigWatcher")
    }
}

impl ConfigWatcher {
    /// Starts watching `path`. `on_reload` runs on the watcher thread with each new result
    /// (forward it to the UI thread, e.g. through an event-loop proxy). The file's current
    /// content counts as already delivered.
    ///
    /// # Errors
    /// The file-system watcher or the thread could not be created.
    pub fn spawn<F>(path: PathBuf, mut on_reload: F) -> std::io::Result<Self>
    where
        F: FnMut(LoadResult) + Send + 'static,
    {
        let file = path.clone();
        Self::spawn_raw(path, move |read| {
            on_reload(match read {
                Ok((bytes, size)) => parse_sized(&bytes, size, Some(&file)),
                Err(e) => Err(vec![Diagnostic::unplaced(
                    Some(&file),
                    format!("cannot read: {e}"),
                )]),
            });
        })
    }

    /// As [`Self::spawn`] for any other text file (`hosts.toml`): `on_change` gets the bytes, at
    /// most [`crate::MAX_CONFIG_BYTES`] of them, and the size of the file.
    ///
    /// # Errors
    /// The file-system watcher or the thread could not be created.
    pub fn spawn_raw<F>(path: PathBuf, on_change: F) -> std::io::Result<Self>
    where
        F: FnMut(std::io::Result<(Vec<u8>, u64)>) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let fs_tx = tx.clone();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            // Errors (e.g. dropped events) also trigger a reload check.
            let _ = res;
            let _ = fs_tx.send(Msg::Changed);
        })
        .map_err(std::io::Error::other)?;
        let last: Delivered = Arc::new(Mutex::new(read_capped(&path).ok().map(|(bytes, _)| bytes)));
        let mut worker = Worker {
            path,
            watcher,
            watched: Vec::new(),
            last: Arc::clone(&last),
            on_change,
        };
        worker.rewatch();
        let thread = std::thread::Builder::new()
            .name("config-watch".into())
            .spawn(move || worker.run(&rx))?;
        Ok(Self {
            tx,
            thread: Some(thread),
            last,
        })
    }

    /// A handle for [`WatchNote::written`] that can move to another thread.
    #[must_use]
    pub fn note(&self) -> WatchNote {
        WatchNote(Arc::clone(&self.last))
    }

    /// The Settings window wrote `bytes` and reloads at once (see [`WatchNote::written`]).
    pub fn note_written(&self, bytes: &[u8]) {
        self.note().written(bytes);
    }
}

impl Drop for ConfigWatcher {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Worker<F> {
    path: PathBuf,
    watcher: RecommendedWatcher,
    watched: Vec<PathBuf>,
    last: Delivered,
    on_change: F,
}

/// The nearest existing directory at or above `dir`.
fn nearest_existing(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .map(|d| {
            if d.as_os_str().is_empty() {
                Path::new(".")
            } else {
                d
            }
        })
        .find(|d| d.is_dir())
        .map(Path::to_path_buf)
}

impl<F: FnMut(std::io::Result<(Vec<u8>, u64)>)> Worker<F> {
    fn targets(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let parent = self.path.parent().unwrap_or(Path::new("."));
        if let Some(d) = nearest_existing(parent) {
            out.push(d);
        }
        if let Ok(real) = std::fs::canonicalize(&self.path)
            && let Some(d) = real.parent()
            && !out.iter().any(|o| o == d)
            && std::fs::canonicalize(parent).ok().as_deref() != Some(d)
        {
            out.push(d.to_path_buf());
        }
        out
    }

    /// Moves the watches to the current targets (directories may have appeared).
    fn rewatch(&mut self) {
        let targets = self.targets();
        let old = std::mem::take(&mut self.watched);
        for d in &old {
            if !targets.contains(d) {
                let _ = self.watcher.unwatch(d);
            }
        }
        for d in targets {
            if old.contains(&d) || self.watcher.watch(&d, RecursiveMode::NonRecursive).is_ok() {
                self.watched.push(d);
            }
        }
    }

    fn run(&mut self, rx: &mpsc::Receiver<Msg>) {
        // (first change, deadline) of a pending reload.
        let mut pending: Option<(Instant, Instant)> = None;
        loop {
            let msg = match pending {
                Some((_, deadline)) => {
                    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                        Ok(m) => Some(m),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                None => match rx.recv() {
                    Ok(m) => Some(m),
                    Err(_) => return,
                },
            };
            match msg {
                Some(Msg::Stop) => return,
                Some(Msg::Changed) => {
                    self.rewatch();
                    let now = Instant::now();
                    let first = pending.map_or(now, |(f, _)| f);
                    pending = Some((first, (now + DEBOUNCE).min(first + MAX_DELAY)));
                }
                None => {
                    pending = None;
                    self.check();
                }
            }
        }
    }

    fn check(&mut self) {
        match read_capped(&self.path) {
            Ok((bytes, size)) => {
                {
                    let Ok(mut last) = self.last.lock() else {
                        return;
                    };
                    if last.as_deref() == Some(bytes.as_slice()) {
                        return;
                    }
                    *last = Some(bytes.clone());
                }
                (self.on_change)(Ok((bytes, size)));
            }
            // Deleted (or not created yet): keep the current configuration.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                if let Ok(mut last) = self.last.lock() {
                    *last = None;
                }
                (self.on_change)(Err(e));
            }
        }
    }
}

/// The active configuration and the banner: a rejected reload keeps the last good
/// configuration and shows its errors; a good one replaces it and shows its warnings.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveConfig {
    config: Config,
    banner: Vec<Diagnostic>,
}

impl LiveConfig {
    /// Starts from the result of the first load (defaults with the errors when rejected).
    #[must_use]
    pub fn new(first: LoadResult) -> Self {
        let mut live = Self {
            config: Config::default(),
            banner: Vec::new(),
        };
        live.apply(first);
        live
    }

    /// Applies a reload; returns whether the configuration changed.
    pub fn apply(&mut self, result: LoadResult) -> bool {
        match result {
            Ok(Loaded {
                config, warnings, ..
            }) => {
                self.banner = warnings;
                let changed = config != self.config;
                self.config = config;
                changed
            }
            Err(diags) => {
                self.banner = diags;
                false
            }
        }
    }

    /// The active configuration.
    #[must_use]
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Diagnostics to show (errors of a rejected reload, else warnings); empty = no banner.
    #[must_use]
    pub fn banner(&self) -> &[Diagnostic] {
        &self.banner
    }
}
