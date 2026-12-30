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
use crate::pane::{self, OutputTap, QueueFull, Shared};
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
    /// A mirror of a server pane (D-SS-8): fed by the caller, never answers a query. The
    /// writer carries the caller's own input and a confirmed OSC 52 answer, nothing else.
    Mirror {
        writer: Arc<Mutex<Box<dyn Write + Send>>>,
        /// Reflow bookkeeping and the replay engine, shared with the [`MirrorFeed`].
        state: Arc<MirrorState>,
        /// A remote pane's far end (WP-SS5b); `None` for a plain mirror.
        sink: Option<Arc<dyn RemoteSink>>,
    },
}

/// The far end of a remote pane (session server, WP-SS5b): what a pane would write to its PTY or
/// apply to it goes here instead, as data-connection frames. Calls come from the owner's thread
/// and must not block.
pub trait RemoteSink: Send + Sync {
    /// Input bytes (keys, paste, a confirmed OSC 52 answer), taken whole or not at all: `false`
    /// when they do not fit the input queue (16 MiB, D-SS-74).
    fn input(&self, bytes: &[u8]) -> bool;
    /// The pane gained or lost the keyboard focus (the server writes the mode-1004 report).
    fn focus(&self, focused: bool);
    /// The pane was reflowed to `size` locally; the server reflows too (D-SS-69). `false` when
    /// the request was merged into one not sent yet (coalesced, D-SS-79): no new `Sized` will
    /// answer it.
    fn resize(&self, size: TermSize) -> bool;
    /// Palette or policy change (`Pane.Config`).
    fn config(&self, config: &TerminalConfig);
}

/// The mirror's side of the concurrent reflow and the replay (D-SS-69, D-SS-70).
#[derive(Default)]
pub(crate) struct MirrorState {
    /// Bookkeeping of the concurrent reflow (D-SS-69).
    sync: Mutex<ResizeSync>,
    /// The engine a replay is being built in (D-SS-70): the live engine keeps serving frames
    /// and local resizes, `end_replay` puts this one in its place.
    replay: Mutex<Option<Box<Engine>>>,
}

/// The data-stream side of a mirror (WP-SS5b): the thread that reads a pane's data connection
/// applies the server's frames through it while the owner keeps the [`Terminal`].
pub struct MirrorFeed {
    shared: Arc<Shared>,
    state: Arc<MirrorState>,
}

impl std::fmt::Debug for MirrorFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MirrorFeed").finish_non_exhaustive()
    }
}

impl MirrorFeed {
    /// See [`Terminal::feed`].
    pub fn feed(&self, bytes: &[u8]) {
        mirror_feed(&self.shared, &self.state, bytes);
    }

    /// See [`Terminal::begin_replay`].
    pub fn begin_replay(&self, size: TermSize) {
        mirror_begin_replay(&self.shared, &self.state, size);
    }

    /// See [`Terminal::end_replay`].
    pub fn end_replay(&self) {
        mirror_end_replay(&self.shared, &self.state);
    }

    /// See [`Terminal::sized_with`].
    #[must_use]
    pub fn sized(&self, cols: u16, rows: u16, digest: Option<u64>) -> SizedVerdict {
        mirror_sized(&self.shared, &self.state, cols, rows, digest)
    }

    /// The server reported that the child ended (`Exit`): the pane reports it as a PTY pane
    /// whose child exited (`ChildExit`, [`Terminal::is_alive`] false). Only the first call
    /// counts.
    pub fn exited(&self, code: Option<i32>) {
        if self.shared.alive.swap(false, Ordering::AcqRel) {
            self.shared.post_event(TermEvent::ChildExit(code));
        }
    }
}

/// Writes go to the sink as input.
struct SinkWriter(Arc<dyn RemoteSink>);

impl Write for SinkWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.0.input(buf) {
            Ok(buf.len())
        } else {
            Err(io::ErrorKind::WouldBlock.into())
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn mirror_feed(shared: &Shared, state: &MirrorState, bytes: &[u8]) {
    let mut outputs = Vec::new();
    // A replay is built in its own engine: the frame engine is not locked while it is parsed
    // (D-SS-70).
    if let Some(built) = state.replay.lock().as_mut() {
        for chunk in bytes.chunks(pane::LOCK_CHUNK) {
            built.advance(chunk, Instant::now(), &mut outputs);
            outputs.clear();
        }
        return;
    }
    // Bytes parsed while the grid is not the size the server has are the ones the two engines
    // may read differently (D-SS-69). Per chunk the sync lock is held from the check to the end
    // of the parse (lock order: sync, then engine), so a `resize_local` cannot land in between
    // and the GUI thread waits for at most one chunk.
    for chunk in bytes.chunks(pane::LOCK_CHUNK) {
        let mut sync = state.sync.lock();
        let size = shared.engine.lock().size();
        if sync.server.is_some_and(|s| s != (size.cols, size.rows)) {
            sync.diverged = true;
        }
        #[cfg(test)]
        window_hook();
        if shared.process(chunk, &mut outputs) {
            drop(sync);
            shared.wake();
        }
    }
}

fn mirror_begin_replay(shared: &Shared, state: &MirrorState, size: TermSize) {
    let size = size.sanitized();
    let built = shared.engine.lock().build_replay_engine(size);
    *state.replay.lock() = Some(Box::new(built));
    let mut sync = state.sync.lock();
    sync.server = Some((size.cols, size.rows));
    sync.diverged = false;
    sync.steps = 0;
    sync.in_flight = 0;
}

fn mirror_end_replay(shared: &Shared, state: &MirrorState) {
    let Some(mut built) = state.replay.lock().take() else {
        return;
    };
    let status = built.finish_replay();
    // The window may have moved on while the image was on its way: the engine is reflowed to
    // it here, outside the frame engine's lock, so that no frame of the server's size is shown
    // in between.
    {
        let mut sync = state.sync.lock();
        if let Some(want) = sync.wanted
            && (want.cols, want.rows) != (built.size().cols, built.size().rows)
        {
            built.resize(want);
            sync.steps = 1;
        }
    }
    // The old engine (tens of MB for a long scrollback) is freed outside the lock.
    let old = std::mem::replace(&mut *shared.engine.lock(), *built);
    let had = old.has_program_status();
    drop(old);
    // `None` too when the replaced engine reported one: it is gone.
    if had || status.is_some() {
        shared.post_event(TermEvent::ProgramStatus(status));
    }
    // The pane shows the new engine, whether or not a status came with it.
    shared.wake();
}

fn mirror_sized(
    shared: &Shared,
    state: &MirrorState,
    cols: u16,
    rows: u16,
    digest: Option<u64>,
) -> SizedVerdict {
    let mut sync = state.sync.lock();
    let asked = sync.in_flight > 0;
    sync.in_flight = sync.in_flight.saturating_sub(1);
    sync.server = Some((cols, rows));
    let engine = shared.engine.lock();
    let local = engine.size();
    let same_size = (local.cols, local.rows) == (cols, rows);
    // Resync avoidance (D-SS-73 b, D-SS-79): at the same size and stream position, equal digests
    // mean equal grids, whatever the reflow path or the bytes parsed in between.
    if same_size && let Some(theirs) = digest {
        if engine.grid_digest() == Some(theirs) {
            sync.steps = 0;
            sync.diverged = false;
            return SizedVerdict::Confirmed;
        }
        return SizedVerdict::Resync;
    }
    drop(engine);
    if sync.diverged || !asked {
        return SizedVerdict::Resync;
    }
    if same_size {
        if sync.steps <= 1 {
            sync.steps = 0;
            return SizedVerdict::Confirmed;
        }
        // The mirror took more reflow steps than the server (steps in between were not sent):
        // reflowing is not path independent, so only a replay makes sure.
        return SizedVerdict::Resync;
    }
    if sync.in_flight > 0 {
        SizedVerdict::Ahead
    } else {
        SizedVerdict::Resync
    }
}

/// What a mirror does with a `Sized` marker of the data stream (D-SS-69).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizedVerdict {
    /// The server reached the size this mirror already reflowed to, at the same stream
    /// position and by the same steps: both engines are the same. Nothing to do.
    Confirmed,
    /// The mirror has reflowed further (a newer `Resize` is in flight) and nothing was lost
    /// so far; the next `Sized` decides.
    Ahead,
    /// The engines may differ (bytes were parsed at different sizes, a different path of
    /// reflows, or a `Sized` nobody asked for): ask the server for a resync (`Sized` +
    /// `Replay` + `Live`, D-SS-20). The mirror keeps showing its last frame until the replay
    /// ends.
    Resync,
}

/// Mirror side of the concurrent reflow (D-SS-69).
///
/// The GUI reflows its mirror at once and sends a `Resize`; the server reflows in parallel and
/// answers with `Sized` in the stream. The engines agree at a `Sized` only if the same bytes
/// were parsed at the same sizes and the grid took the same steps. The wire form carries
/// neither a sequence number nor a byte offset, so the mirror records what it needs itself:
/// `server` is the size the server is known to have, `diverged` is set when bytes were fed
/// while the mirror's grid had another size, `steps` counts the reflows since the last
/// agreement and `in_flight` the `Resize` frames sent and not yet answered.
#[derive(Debug, Default)]
pub(crate) struct ResizeSync {
    /// The last size the GUI asked for with [`Terminal::resize_local`]; a replay that ends
    /// while the window is another size than the server's is reflowed to it before it is shown.
    wanted: Option<TermSize>,
    server: Option<(u16, u16)>,
    diverged: bool,
    steps: u32,
    in_flight: u32,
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
        Self::spawn_inner(size, config, options, wakeup, None)
    }

    /// [`Terminal::spawn`] for the session server: every chunk the pane thread parses, and every
    /// resize, is also handed to `tap` under the pane lock (D-SS-73 gap 4, see [`OutputTap`]).
    ///
    /// # Errors
    /// PTY creation or spawning the child failed.
    pub fn spawn_tapped(
        size: TermSize,
        config: TerminalConfig,
        options: &PtyOptions,
        wakeup: impl Fn() + Send + Sync + 'static,
        tap: Arc<dyn OutputTap>,
    ) -> io::Result<Self> {
        Self::spawn_inner(size, config, options, wakeup, Some(tap))
    }

    fn spawn_inner(
        size: TermSize,
        config: TerminalConfig,
        options: &PtyOptions,
        wakeup: impl Fn() + Send + Sync + 'static,
        tap: Option<Arc<dyn OutputTap>>,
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
        let mut shared = Shared::new(Engine::new(size, config), Box::new(wakeup));
        shared.tap = tap;
        let shared = Arc::new(shared);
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
        Self::source_pane(size, config, reader, writer, wakeup, false)
    }

    /// [`Terminal::with_source`] as a mirror (D-SS-9): the engine never writes a reply to
    /// `writer`; only [`Terminal::write_input`] and [`Terminal::answer_clipboard_load`] do.
    ///
    /// # Errors
    /// The thread could not be started.
    pub fn mirror_with_source(
        size: TermSize,
        config: TerminalConfig,
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
        wakeup: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::source_pane(size, config, reader, writer, wakeup, true)
    }

    fn source_pane(
        size: TermSize,
        config: TerminalConfig,
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
        wakeup: impl Fn() + Send + Sync + 'static,
        mirror: bool,
    ) -> io::Result<Self> {
        let mut engine = Engine::new(size, config);
        engine.set_mirror(mirror);
        let shared = Arc::new(Shared::new(engine, Box::new(wakeup)));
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

    /// A mirror of a server pane (D-SS-8, D-SS-9) with no thread of its own: the caller (the
    /// GUI's data-connection thread) feeds the bytes with [`Terminal::feed`] and frames a
    /// replay with [`Terminal::begin_replay`] / [`Terminal::end_replay`]. The whole public
    /// surface works as on any pane. The engine never writes a reply; `writer` receives only
    /// [`Terminal::write_input`] and a confirmed [`Terminal::answer_clipboard_load`] (the
    /// GUI sends them on as `Input`). `wakeup` is called (coalesced) when there is something
    /// new to draw.
    #[must_use]
    pub fn mirror(
        size: TermSize,
        config: TerminalConfig,
        writer: impl Write + Send + 'static,
        wakeup: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::mirror_inner(size, config, Box::new(writer), None, Box::new(wakeup))
    }

    /// A remote pane (WP-SS5b): a mirror whose input, focus reports, resizes and configuration
    /// go to `sink`, fed by the data connection through [`Terminal::mirror_feed`]. Every other
    /// method works as on a PTY pane; there is no child pid or PTY descriptor here.
    #[must_use]
    pub fn remote(
        size: TermSize,
        config: TerminalConfig,
        sink: Arc<dyn RemoteSink>,
        wakeup: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let writer = Box::new(SinkWriter(Arc::clone(&sink)));
        Self::mirror_inner(size, config, writer, Some(sink), Box::new(wakeup))
    }

    fn mirror_inner(
        size: TermSize,
        config: TerminalConfig,
        writer: Box<dyn Write + Send>,
        sink: Option<Arc<dyn RemoteSink>>,
        wakeup: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        let mut engine = Engine::new(size, config);
        engine.set_mirror(true);
        let shared = Arc::new(Shared::new(engine, wakeup));
        Self {
            shared,
            backend: Backend::Mirror {
                writer: Arc::new(Mutex::new(writer)),
                state: Arc::default(),
                sink,
            },
        }
    }

    /// The data-stream side of a mirror (`None` for other panes).
    #[must_use]
    pub fn mirror_feed(&self) -> Option<MirrorFeed> {
        match &self.backend {
            Backend::Mirror { state, .. } => Some(MirrorFeed {
                shared: Arc::clone(&self.shared),
                state: Arc::clone(state),
            }),
            _ => None,
        }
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

    /// Feeds child output synchronously (headless and mirror panes; ignored otherwise). A
    /// mirror posts its coalesced wakeup when the bytes changed what is drawn.
    pub fn feed(&self, bytes: &[u8]) {
        match &self.backend {
            Backend::Headless => {
                self.shared.process(bytes, &mut Vec::new());
            }
            Backend::Mirror { state, .. } => mirror_feed(&self.shared, state, bytes),
            _ => {}
        }
    }

    /// The attach image of this pane (D-SS-18): a VT byte stream that rebuilds, in an empty
    /// engine of the same size and configuration, the scrollback and both screens (text,
    /// attributes, wide and zero-width characters, soft-wrap flags), the cursor and its style,
    /// the input modes, scroll region, tab stops, title, colour overrides, OSC 8 links, OSC 133
    /// marks with their exit status and the OSC 7 directory. Images are not covered. The
    /// engine lock is held while it is built.
    #[must_use]
    pub fn replay(&self) -> Vec<u8> {
        self.shared.engine.lock().replay()
    }

    /// [`Terminal::replay`] with the stream handed to `f` while the engine lock is still held,
    /// so that the caller can register a subscriber at exactly this stream position: bytes the
    /// pane parses afterwards are not in the replay, bytes before it are.
    pub fn replay_with<T>(&self, f: impl FnOnce(&[u8]) -> T) -> T {
        let mut engine = self.shared.engine.lock();
        let bytes = engine.replay();
        f(&bytes)
    }

    /// Starts a replay on a mirror (a `Sized` marker and `Replay` frames follow): the bytes fed
    /// from now on build an empty engine of `size` with every side effect (bell, clipboard,
    /// notifications, effects, status events) suppressed, until [`Terminal::end_replay`]
    /// (D-SS-18). The mirror keeps serving frames and local resizes from the engine it has, so
    /// a frame is never blank or of the wrong size (D-SS-70). Config and the clear-fall switches
    /// carry over.
    pub fn begin_replay(&self, size: TermSize) {
        if let Backend::Mirror { state, .. } = &self.backend {
            mirror_begin_replay(&self.shared, state, size);
        }
    }

    /// Ends a replay (the `Live` frame): the engine built from it replaces the mirror's, reflowed
    /// to the size of the last [`Terminal::resize_local`] when that differs from the size the
    /// replay was produced for (the GUI then sends the `Resize` it has not sent, see
    /// [`Terminal::size`]); events are delivered again. The selection and the search of the
    /// replaced engine are gone.
    pub fn end_replay(&self) {
        if let Backend::Mirror { state, .. } = &self.backend {
            mirror_end_replay(&self.shared, state);
        }
    }

    /// Mirror: the local half of a live resize (D-SS-69): reflows now, so that the frame of
    /// the new size can be drawn at once; the GUI sends the `Resize` and calls
    /// [`Terminal::resize_sent`] for each one it sends. On any other pane this is
    /// [`Terminal::resize`].
    pub fn resize_local(&self, size: TermSize) {
        if let Backend::Mirror { state, .. } = &self.backend {
            // Held across the engine resize (lock order: sync, then engine): `feed` sees the
            // bookkeeping and the grid change together.
            let mut sync = state.sync.lock();
            // A mirror that has not been told the server's size yet takes its own as the
            // server's: it was created at the size the pane was spawned with.
            let cur = self.shared.engine.lock().size();
            sync.server.get_or_insert((cur.cols, cur.rows));
            self.resize_engine(size);
            sync.steps += 1;
            sync.wanted = Some(size.sanitized());
        } else {
            self.resize(size);
        }
    }

    /// Mirror: a `Resize` frame went out (D-SS-69, at most one in flight, latest wins).
    pub fn resize_sent(&self) {
        if let Backend::Mirror { state, .. } = &self.backend {
            state.sync.lock().in_flight += 1;
        }
    }

    /// Mirror: a `Sized { cols, rows }` marker was read from the data stream (D-SS-69). The
    /// mirror does not resize here (it already did): it only decides whether the engines can
    /// still be the same.
    #[must_use]
    pub fn sized(&self, cols: u16, rows: u16) -> SizedVerdict {
        self.sized_with(cols, rows, None)
    }

    /// [`Terminal::sized`] with the server's grid digest of that stream position (D-SS-79): at
    /// the same size, equal digests confirm and different ones ask for a resync, whatever
    /// happened in between.
    #[must_use]
    pub fn sized_with(&self, cols: u16, rows: u16, digest: Option<u64>) -> SizedVerdict {
        match &self.backend {
            Backend::Mirror { state, .. } => mirror_sized(&self.shared, state, cols, rows, digest),
            _ => SizedVerdict::Confirmed,
        }
    }

    /// The grid digest of this pane (D-SS-79); `None` on the alternate screen.
    #[must_use]
    pub fn grid_digest(&self) -> Option<u64> {
        self.shared.engine.lock().grid_digest()
    }

    /// Current grid size, columns and rows (the cell size is the last one given).
    #[must_use]
    pub fn size(&self) -> TermSize {
        self.shared.engine.lock().size()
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
            Backend::Source { writer } | Backend::Mirror { writer, .. } => {
                pane::flush_source(&self.shared, writer);
            }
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
        // A remote pane's input is queued by its sink, whole or not at all (D-SS-74).
        if let Backend::Mirror {
            sink: Some(sink), ..
        } = &self.backend
        {
            return if bytes.is_empty() || sink.input(bytes) {
                Ok(())
            } else {
                Err(QueueFull)
            };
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

    /// Resizes the grid and the PTY (rows, columns and pixel size, FR-PTY-3). A remote pane
    /// reflows at once and asks the server to follow (D-SS-69).
    pub fn resize(&self, size: TermSize) {
        if let Backend::Mirror {
            sink: Some(sink), ..
        } = &self.backend
        {
            self.resize_local(size);
            if sink.resize(size.sanitized()) {
                self.resize_sent();
            }
            return;
        }
        self.resize_engine(size);
    }

    fn resize_engine(&self, size: TermSize) {
        let size = size.sanitized();
        {
            let mut engine = self.shared.engine.lock();
            engine.resize(size);
            // Same stream position as the reflow (session server, D-SS-69).
            if let Some(tap) = &self.shared.tap {
                tap.resized(size.cols, size.rows, &|| engine.grid_digest());
            }
        }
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

    /// The screen for a reader that draws nothing: the next snapshot of the renderer shows
    /// everything as changed, so nothing is lost to it.
    #[must_use]
    pub fn peek(&self) -> Snapshot {
        let out = self.snapshot();
        self.shared.engine.lock().invalidate_damage();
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
        // A mirror sends a `Focus` frame instead; the server writes the report.
        if let Backend::Mirror {
            sink: Some(sink), ..
        } = &self.backend
        {
            sink.focus(focused);
            return;
        }
        if matches!(self.backend, Backend::Mirror { .. })
            || !self.shared.engine.lock().input_modes().focus_reporting
        {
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
        if let Backend::Mirror {
            sink: Some(sink), ..
        } = &self.backend
        {
            sink.config(&config);
        }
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

impl Terminal {
    /// Ends the child now, without dropping the pane (session server `Pane.Kill`): asks the
    /// pane thread to stop; it drops the PTY, whose `Drop` sends SIGHUP to the child it still
    /// owns and waits for it. No pid is signalled from outside, so a reaped and reused pid is
    /// never hit.
    pub fn hangup(&self) {
        self.shared.shutdown.store(true, Ordering::Release);
        if let Backend::Pty { poller, .. } = &self.backend {
            let _ = poller.notify();
        }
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

#[cfg(test)]
thread_local! {
    /// Test hook of the feeding thread: called between the divergence check and the parse of a
    /// mirror chunk, where a `resize_local` must not be able to land.
    static WINDOW_HOOK: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn window_hook() {
    WINDOW_HOOK.with(|h| {
        if let Some(f) = h.borrow().as_ref() {
            f();
        }
    });
}

/// Sets the hook of the calling thread (crate tests).
#[cfg(test)]
pub(crate) fn set_window_hook(hook: Option<Box<dyn Fn()>>) {
    WINDOW_HOOK.with(|h| *h.borrow_mut() = hook);
}
