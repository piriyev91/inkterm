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
    DetectedLink, Direction, HyperlinkInfo, InputModes, LineId, LineRange, LinkPolicy, Palette,
    PtyOptions, Rgb, Scroll, SearchMatch, SearchQuery, SearchStatus, SelectionKind, Side,
    TermEvent, TermSize, TerminalConfig, ViewportPoint,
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
            sys::set_cloexec_above_stdio();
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

    /// Queues input bytes (keys, paste) for the PTY, ordered with the pane's replies. The
    /// first call arms the pane for the clear-screen letter fall (D144); engine replies never
    /// do.
    ///
    /// # Errors
    /// [`QueueFull`] when more than 16 MiB are waiting (the child does not read its input).
    pub fn write_input(&self, bytes: &[u8]) -> Result<(), QueueFull> {
        self.write_input_at(bytes, Instant::now())
    }

    /// [`Terminal::write_input`] with the input time given (tests with a fake clock).
    pub(crate) fn write_input_at(&self, bytes: &[u8], at: Instant) -> Result<(), QueueFull> {
        // Arm before the bytes can reach the PTY: once queued, the child may answer with an
        // ED 2 that the PTY thread parses before this thread would have armed the pane. A
        // refused write (`QueueFull`) leaves the pane armed, which is harmless.
        if !bytes.is_empty() {
            self.shared.fall.note_input(at);
        }
        self.shared.writes.lock().push_input(bytes)?;
        self.notify();
        Ok(())
    }

    /// Tells the pane whether the clear-screen letter fall is wanted (`effects.enabled` and
    /// Reduce Motion off). While `false` (the initial value) the engine hook returns at the
    /// first atomic load and builds nothing (FR-FX-2). Takes effect for the next ED 2.
    pub fn set_fall_wanted(&self, wanted: bool) {
        self.shared.fall.set_wanted(wanted);
    }

    /// Sets `effects.max_glyphs`, the most glyphs one clear snapshot may hold (FR-FX-8,
    /// default [`crate::DEFAULT_MAX_GLYPHS`]). Whole top rows are dropped until the rest fits;
    /// the engine reads it while building. The app passes the window's remaining room.
    pub fn set_fall_max_glyphs(&self, max: usize) {
        self.shared.fall.set_max_glyphs(max);
    }

    /// Drops the clear snapshots waiting for the next publish (a pane that was not drawn
    /// while they arrived: the clear stays instant, FR-FX-9). Does not touch damage or the
    /// snapshot itself.
    pub fn discard_fall_pending(&self) {
        self.shared.engine.lock().drain_clears(&mut Vec::new());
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
        self.shared.tick(Instant::now());
        let mut engine = self.shared.engine.lock();
        if engine.hold_active() {
            return false;
        }
        engine.snapshot_into(out);
        engine.drain_clears(&mut out.full_clears);
        true
    }

    /// Blocks until the image decodes in flight are finished and applied, at most `timeout`
    /// (headless panes and tests; a live pane applies them from its own thread). Returns
    /// `false` on timeout.
    #[must_use]
    pub fn wait_images(&self, timeout: std::time::Duration) -> bool {
        let end = Instant::now() + timeout;
        loop {
            self.shared.tick(Instant::now());
            if !self.shared.engine.lock().images_waiting() {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Pixel memory held by the pane's images in bytes (`images.memory_limit_mb` bounds it).
    #[must_use]
    pub fn image_bytes(&self) -> usize {
        self.shared.engine.lock().image_bytes()
    }

    /// Convenience: a fresh snapshot (ignores the synchronized-output hold).
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let mut out = Snapshot::default();
        self.shared.tick(Instant::now());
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

    /// Rows scrolled back into history (0 = live view).
    #[must_use]
    pub fn display_offset(&self) -> usize {
        self.shared.engine.lock().display_offset()
    }

    /// [`Self::display_offset`] without waiting: `None` while the engine is busy (the caller
    /// keeps its last value and asks again on the next tick).
    #[must_use]
    pub fn try_display_offset(&self) -> Option<usize> {
        self.shared.engine.try_lock().map(|e| e.display_offset())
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

    /// Output range of a command (OSC 133 `C` up to `D` / the next `A`): the last finished
    /// command (`at` = `None`) or the one containing row `at`; `None` when unknown.
    #[must_use]
    pub fn command_output(&self, at: Option<LineId>) -> Option<LineRange> {
        self.shared.engine.lock().command_output(at)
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

    /// Sets (or clears with `None` or an empty pattern) a literal or regex search with an
    /// explicit case mode (FR-SEA-1). Clears the focused match.
    ///
    /// # Errors
    /// The regex is invalid or the pattern is longer than 4096 bytes.
    pub fn set_search_query(&self, query: Option<&SearchQuery>) -> Result<(), SearchError> {
        let result = self.shared.engine.lock().set_search_query(query);
        self.shared.wake();
        result
    }

    /// Focuses the next match in `direction` (wrapping around screen and scrollback) and
    /// scrolls it into view.
    #[must_use]
    pub fn search_next(&self, direction: Direction) -> Option<SearchMatch> {
        let found = self.shared.engine.lock().search_next(direction);
        self.shared.wake();
        found
    }

    /// As [`Terminal::search_next`], returning the match in absolute line ids.
    #[must_use]
    pub fn search_next_range(&self, direction: Direction) -> Option<LineRange> {
        let found = self.shared.engine.lock().search_next_range(direction);
        self.shared.wake();
        found
    }

    /// The focused match in absolute line ids (unchanged by new output until its line is
    /// evicted from history).
    #[must_use]
    pub fn search_focused(&self) -> Option<LineRange> {
        self.shared.engine.lock().search_focused()
    }

    /// Every match intersecting the viewport, in absolute line ids, reading order (at most
    /// 1000). A match may span soft-wrapped rows.
    #[must_use]
    pub fn search_viewport_matches(&self) -> Vec<LineRange> {
        self.shared.engine.lock().search_viewport_matches()
    }

    /// Match counter over screen and scrollback (cached until new output arrives).
    #[must_use]
    pub fn search_status(&self) -> SearchStatus {
        self.shared.engine.lock().search_status()
    }

    /// URI of a hyperlink id from a snapshot cell.
    #[must_use]
    pub fn hyperlink(&self, id: u32) -> Option<String> {
        self.shared.engine.lock().hyperlink(id)
    }

    /// Id and URI of a hyperlink number from a snapshot cell.
    #[must_use]
    pub fn hyperlink_info(&self, number: u32) -> Option<HyperlinkInfo> {
        self.shared.engine.lock().hyperlink_info(number)
    }

    /// Clickable links in the viewport (FR-LNK-1): OSC 8 links and URLs detected over
    /// logical lines, each with its cell range and its target, filtered by `policy`
    /// (SEC-4). Call it for Cmd-hover; nothing is opened here.
    #[must_use]
    pub fn detect_links(&self, policy: &LinkPolicy) -> Vec<DetectedLink> {
        self.shared.engine.lock().detect_links(policy)
    }

    /// Replaces the palette used to answer colour queries (OSC 4/10/11/12, FR-VT-5). Pass
    /// the effective exact-mode colours, not tone-mapped ones.
    pub fn set_palette(&self, palette: Palette) {
        self.shared.engine.lock().set_palette(palette);
    }

    /// Effective exact-mode colour of a colour slot (see [`crate::NamedColor::index`]): an
    /// OSC 4/10/11/12 override if set, else the palette.
    #[must_use]
    pub fn color(&self, index: usize) -> Rgb {
        self.shared.engine.lock().color(index)
    }

    /// Reports a focus change: writes `CSI I` (focused) or `CSI O` when the application
    /// enabled focus reporting (mode 1004); nothing otherwise.
    pub fn focus_changed(&self, focused: bool) {
        if !self.shared.engine.lock().input_modes().focus_reporting {
            return;
        }
        let report: &[u8] = if focused { b"\x1b[I" } else { b"\x1b[O" };
        self.shared.writes.lock().push_reply(report);
        self.notify();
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

    /// Declines the oldest OSC 52 read request (SEC-2): nothing is sent to the program.
    pub fn deny_clipboard_load(&self) {
        self.shared.engine.lock().deny_clipboard_load();
    }

    /// OSC 52 read requests waiting for the user's decision.
    #[must_use]
    pub fn pending_clipboard_loads(&self) -> usize {
        self.shared.engine.lock().pending_clipboard_loads()
    }

    /// Answers the oldest OSC 52 read request after the user confirmed it (SEC-2). Does
    /// nothing when reading is disabled or no request is pending.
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

    /// Raw descriptor of the PTY master (PTY panes), for a `tcgetpgrp` probe from outside
    /// the pane's owner; valid only while this terminal lives.
    #[must_use]
    pub fn pty_fd(&self) -> Option<std::os::fd::RawFd> {
        use std::os::fd::AsRawFd as _;
        match &self.backend {
            Backend::Pty { master, .. } => Some(master.as_raw_fd()),
            _ => None,
        }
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

    /// The whole buffer (scrollback then screen) as (text, soft-wraps) rows, read under one
    /// lock; the viewport is not moved (Export Text, Print).
    #[must_use]
    pub fn buffer_rows(&self) -> Vec<(String, bool)> {
        self.shared.engine.lock().buffer_rows()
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
