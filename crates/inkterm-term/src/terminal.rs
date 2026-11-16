//! The public `Terminal` (SPEC 5.3 "Public surface").

use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use alacritty_terminal::tty::{self, Options, Shell};
use parking_lot::Mutex;
use polling::Poller;

use crate::engine::{Engine, SearchError, window_size};
use crate::pane::{self, QueueFull, Shared};
use crate::snapshot::Snapshot;
use crate::sys;
use crate::types::{
    Direction, InputModes, PtyOptions, Scroll, SearchMatch, SelectionKind, Side, TermEvent,
    TermSize, TerminalConfig, ViewportPoint,
};

/// Serialises PTY creation: the core sets `FD_CLOEXEC` on the new PTY fds after `openpty`
/// (not atomically on macOS), so two panes created concurrently could leak fds into each
/// other's child (SEC-11). No other code in this crate forks.
static SPAWN_LOCK: Mutex<()> = Mutex::new(());

enum Backend {
    /// A child on a PTY, driven by the pane thread.
    Pty {
        poller: Arc<Poller>,
        master: File,
        pid: u32,
    },
    /// A byte source driven by a thread (headless tests).
    Source {
        writer: Arc<Mutex<Box<dyn Write + Send>>>,
    },
    /// Fed synchronously by the caller (headless tests).
    Headless,
}

/// One terminal pane: the VT core, the pre-parser, line identity, side stores, and (for
/// [`Terminal::spawn`]) the child process on a PTY with its I/O thread.
///
/// All methods take `&self` and are cheap; the pane lock is held only for short copies.
pub struct Terminal {
    shared: Arc<Shared>,
    backend: Backend,
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal")
            .field("alive", &self.is_alive())
            .finish_non_exhaustive()
    }
}

impl Terminal {
    /// Spawns the child (login shell or the profile command) on a new PTY and starts the pane
    /// thread. `wakeup` is called (coalesced) when there is a new snapshot or event; it must
    /// only post a message to the main thread.
    ///
    /// # Errors
    /// PTY creation or spawning the child failed.
    pub fn spawn(
        size: TermSize,
        config: TerminalConfig,
        options: &PtyOptions,
        wakeup: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let size = size.sanitized();
        let (program, args) = sys::command(options);
        let pty_options = Options {
            shell: Some(Shell::new(program, args)),
            working_directory: options.cwd.clone(),
            drain_on_exit: false,
            env: sys::environment(options, std::env::var_os("LANG").is_some()),
        };
        let pty = {
            let _guard = SPAWN_LOCK.lock();
            tty::new(&pty_options, window_size(size), options.pane_id)?
        };
        let master = pty.file().try_clone()?;
        let pid = pty.child().id();
        let poller = Arc::new(Poller::new()?);
        let shared = Arc::new(Shared::new(Engine::new(size, config), Box::new(wakeup)));
        let thread_shared = Arc::clone(&shared);
        let thread_poller = Arc::clone(&poller);
        std::thread::Builder::new()
            .name(format!("inkterm-pty-{}", options.pane_id))
            .spawn(move || {
                let s = Arc::clone(&thread_shared);
                pane::guarded(&s, move || {
                    pane::run_pty(&thread_shared, pty, &thread_poller);
                });
            })?;
        Ok(Self {
            shared,
            backend: Backend::Pty {
                poller,
                master,
                pid,
            },
        })
    }

    /// A pane fed from a byte source on its own thread instead of a PTY (headless tests).
    /// Replies and input go to `writer`.
    ///
    /// # Errors
    /// The thread could not be started.
    pub fn with_source(
        size: TermSize,
        config: TerminalConfig,
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
        wakeup: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared::new(Engine::new(size, config), Box::new(wakeup)));
        let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(Box::new(writer)));
        let thread_shared = Arc::clone(&shared);
        let thread_writer = Arc::clone(&writer);
        std::thread::Builder::new()
            .name("inkterm-source".to_owned())
            .spawn(move || {
                let s = Arc::clone(&thread_shared);
                pane::guarded(&s, move || {
                    pane::run_source(&thread_shared, reader, &thread_writer);
                });
            })?;
        Ok(Self {
            shared,
            backend: Backend::Source { writer },
        })
    }

    /// A pane without a child or thread: bytes are fed with [`Terminal::feed`] and everything
    /// the pane would write to the PTY is collected for [`Terminal::take_pty_output`].
    #[must_use]
    pub fn headless(size: TermSize, config: TerminalConfig) -> Self {
        let shared = Arc::new(Shared::new(Engine::new(size, config), Box::new(|| {})));
        Self {
            shared,
            backend: Backend::Headless,
        }
    }

    /// Feeds child output synchronously (headless panes; ignored otherwise).
    pub fn feed(&self, bytes: &[u8]) {
        if !matches!(self.backend, Backend::Headless) {
            return;
        }
        let mut outputs = Vec::new();
        self.shared.process(bytes, &mut outputs);
    }

    /// Bytes written to the PTY so far (headless panes): replies and input, in order.
    #[must_use]
    pub fn take_pty_output(&self) -> Vec<u8> {
        match self.backend {
            Backend::Headless => self.shared.writes.lock().take_all(),
            _ => Vec::new(),
        }
    }

    fn notify(&self) {
        match &self.backend {
            Backend::Pty { poller, .. } => {
                let _ = poller.notify();
            }
            Backend::Source { writer } => pane::flush_source(&self.shared, writer),
            Backend::Headless => {}
        }
    }

    /// Queues input bytes (keys, paste) for the PTY, ordered with the pane's replies.
    ///
    /// # Errors
    /// [`QueueFull`] when more than 16 MiB are waiting (the child does not read its input).
    pub fn write_input(&self, bytes: &[u8]) -> Result<(), QueueFull> {
        self.shared.writes.lock().push_input(bytes)?;
        self.notify();
        Ok(())
    }

    /// Resizes the grid and the PTY (rows, columns and pixel size, FR-PTY-3).
    pub fn resize(&self, size: TermSize) {
        let size = size.sanitized();
        self.shared.engine.lock().resize(size);
        if let Backend::Pty { master, .. } = &self.backend {
            let ws = rustix::termios::Winsize {
                ws_row: size.rows,
                ws_col: size.cols,
                ws_xpixel: size.cols.saturating_mul(size.cell_width),
                ws_ypixel: size.rows.saturating_mul(size.cell_height),
            };
            // Failure (child gone) is harmless; the core's own `on_resize` would exit the
            // process instead, which is why it is not used.
            let _ = rustix::termios::tcsetwinsize(master, ws);
        }
        self.shared.wake();
    }

    /// Copies the viewport into `out`. Returns `false` (and leaves `out` untouched) while
    /// synchronized output holds publishing (SPEC 5.3): the renderer keeps showing the last
    /// published snapshot.
    pub fn snapshot_into(&self, out: &mut Snapshot) -> bool {
        self.shared.ack_wakeup();
        let mut engine = self.shared.engine.lock();
        engine.tick(Instant::now());
        if engine.hold_active() {
            return false;
        }
        engine.snapshot_into(out);
        true
    }

    /// Convenience: a fresh snapshot (ignores the synchronized-output hold).
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let mut out = Snapshot::default();
        let mut engine = self.shared.engine.lock();
        engine.invalidate_damage();
        engine.snapshot_into(&mut out);
        out
    }

    /// Events since the last call, in stream order.
    #[must_use]
    pub fn take_events(&self) -> Vec<TermEvent> {
        self.shared.ack_wakeup();
        self.shared.events.lock().drain(..).collect()
    }

    /// Modes relevant to input encoding.
    #[must_use]
    pub fn input_modes(&self) -> InputModes {
        self.shared.engine.lock().input_modes()
    }

    /// Scrolls the viewport.
    pub fn scroll(&self, scroll: Scroll) {
        self.shared.engine.lock().scroll(scroll);
        self.shared.wake();
    }

    /// Scrolls the previous / next shell prompt (OSC 133 `A`) to the top of the viewport;
    /// `false` when there is none (the caller falls back to a line scroll).
    #[must_use = "false means no prompt mark: fall back to a line scroll"]
    pub fn jump_to_prompt(&self, up: bool) -> bool {
        let moved = self.shared.engine.lock().jump_to_prompt(up);
        if moved {
            self.shared.wake();
        }
        moved
    }

    /// Clears the scrollback (ED 3 through the wrapper, so line identity stays consistent).
    pub fn clear_history(&self) {
        self.shared.engine.lock().clear_history();
        self.shared.wake();
    }

    pub fn start_selection(&self, kind: SelectionKind, at: ViewportPoint, side: Side) {
        self.shared.engine.lock().start_selection(kind, at, side);
    }

    pub fn update_selection(&self, to: ViewportPoint, side: Side) {
        self.shared.engine.lock().update_selection(to, side);
    }

    pub fn clear_selection(&self) {
        self.shared.engine.lock().clear_selection();
    }

    #[must_use]
    pub fn selection_text(&self) -> Option<String> {
        self.shared.engine.lock().selection_text()
    }

    /// Sets (or clears with `None`) the search pattern (regex, smart case).
    ///
    /// # Errors
    /// The pattern is not a valid regex.
    pub fn set_search(&self, pattern: Option<&str>) -> Result<(), SearchError> {
        self.shared.engine.lock().set_search(pattern)
    }

    /// Focuses the next match in `direction` and scrolls it into view.
    #[must_use]
    pub fn search_next(&self, direction: Direction) -> Option<SearchMatch> {
        self.shared.engine.lock().search_next(direction)
    }

    /// URI of a hyperlink id from a snapshot cell.
    #[must_use]
    pub fn hyperlink(&self, id: u32) -> Option<String> {
        self.shared.engine.lock().hyperlink(id)
    }

    /// Last working directory reported by OSC 7 / OSC 1337 (host, path).
    #[must_use]
    pub fn cwd(&self) -> Option<(Option<String>, String)> {
        self.shared.engine.lock().cwd()
    }

    /// Applies a changed configuration (scrollback, palette, OSC 52 policy).
    pub fn set_config(&self, config: TerminalConfig) {
        self.shared.engine.lock().set_config(config);
    }

    /// Answers the oldest OSC 52 read request after the user confirmed it (SEC-2).
    pub fn answer_clipboard_load(&self, text: &str) {
        let reply = self.shared.engine.lock().answer_clipboard_load(text);
        if let Some(reply) = reply {
            self.shared.writes.lock().push_reply(&reply);
            self.notify();
        }
    }

    /// Rows dropped from the old end of history so far.
    #[must_use]
    pub fn evicted_lines(&self) -> u64 {
        self.shared.engine.lock().evicted()
    }

    /// Whether the pane thread is still running (always `true` for headless panes).
    #[must_use]
    pub fn is_alive(&self) -> bool {
        self.shared.alive.load(Ordering::Acquire)
    }

    /// Process id of the child (PTY panes).
    #[must_use]
    pub fn child_pid(&self) -> Option<u32> {
        match self.backend {
            Backend::Pty { pid, .. } => Some(pid),
            _ => None,
        }
    }

    /// Process group in the foreground of the PTY when it is not the shell itself (the child
    /// started by [`Terminal::spawn`]): FR-PTY-5 asks before closing a pane that runs a
    /// program. `None` for headless panes, when the shell is in the foreground, or when the
    /// PTY is gone.
    #[must_use]
    pub fn foreground_job(&self) -> Option<u32> {
        match &self.backend {
            Backend::Pty { master, pid, .. } => {
                let pgid = rustix::termios::tcgetpgrp(master)
                    .ok()?
                    .as_raw_nonzero()
                    .get();
                let pgid = u32::try_from(pgid).ok()?;
                (pgid != *pid).then_some(pgid)
            }
            _ => None,
        }
    }

    /// Runs `f` on the engine (crate tests).
    #[cfg(test)]
    pub(crate) fn with_engine<T>(&self, f: impl FnOnce(&mut Engine) -> T) -> T {
        f(&mut self.shared.engine.lock())
    }
}

impl Drop for Terminal {
    /// Asks the pane thread to stop and returns at once. The thread drops the PTY, whose
    /// `Drop` sends SIGHUP and waits for the child; that never runs on the caller's thread.
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        if let Backend::Pty { poller, .. } = &self.backend {
            let _ = poller.notify();
        }
    }
}
