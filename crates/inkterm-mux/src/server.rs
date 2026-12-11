//! The server: accept loop, client registry, lifetime (D-SS-4), takeover (D-SS-54), pane table,
//! spawn and kill, pane events (WP-SS3); the model document, pane status, tombstones, freeze and
//! the debounced state file (WP-SS4). No agent notes yet.
//!
//! Threads, no polling: an accept thread, one thread per connection (plus a writer thread per
//! data connection), one event thread for all panes and one state writer that sleeps until its
//! debounce deadline (D-SS-23, D-SS-34). Lock order: `State`, then `ModelState`, then a pane's
//! small mutexes (`cwd`, `status`, `exit`); the engine lock rules are in `pane.rs`.

use std::collections::HashMap;
use std::io::{self, Read};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use inkterm_mux_proto::{
    ClientKind, Control, DataFrame, Decoder, ErrCode, ExitStatus, Frame, FrameType, Incoming,
    PROTO_MAX, PROTO_MIN, PaneEventKind, Resume, Size, answer_hello, decode_control,
};
use inkterm_term::{
    OutputTap, PromptMarkKind, PtyOptions, TermEvent, TermSize, Terminal, TerminalConfig,
};

use inkterm_mux_proto::{Facts, KeyedFacts, ModelSnapshot};
use inkterm_workspace::Event as StatusEvent;

use crate::dir::{self, Claim, DirError};
use crate::log::Log;
use crate::model::{AgentRow, Model, Overlay, PutError};
use crate::pane::{Hold, Hub, Pane, Sub, run_writer};
use crate::state::{self, StatePaths};
use crate::sys;

/// Build string in `Hello` / `Welcome`.
pub const BUILD: &str = env!("CARGO_PKG_VERSION");
/// Capability names in `Welcome`.
pub const CAPS: &[&str] = &["spawn", "kill", "replay", "resync"];
/// The first frame of a connection must arrive within this long.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);
/// A control connection that cannot be written for this long is closed (D-SS-20).
const CONTROL_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Most simultaneous connections and panes; beyond this a connection is dropped and a spawn
/// answered `bad_request` (fd and memory bounds, SEC-6 spirit).
const MAX_CONNS: usize = 512;
const MAX_PANES: usize = 512;
/// Largest grid a client may ask for.
pub const MAX_DIM: u16 = 1024;
/// Most environment additions and their total size in one spawn.
const MAX_ENV_ENTRIES: usize = 1024;
const MAX_ENV_BYTES: usize = 1 << 20;
/// Pause after a failed `accept` (descriptor exhaustion).
/// How often the accept loop looks at `stopping` while no client connects.
const ACCEPT_POLL: Duration = Duration::from_millis(500);
const ACCEPT_BACKOFF: Duration = Duration::from_millis(50);
/// Pause between retries while a pane's input queue is full (only while blocked).
const INPUT_RETRY: Duration = Duration::from_millis(5);
/// How long a resume line waits for the shell's first prompt (D-SS-51).
pub const RESUME_WAIT: Duration = Duration::from_secs(5);
/// Default idle grace (D-SS-74).
pub const DEFAULT_IDLE_GRACE: Duration = Duration::from_secs(30);
/// Sentinel key, never a pane key.
const STOP_EVENTS: u64 = u64::MAX;
/// State file debounce (D-SS-34).
const STATE_DEBOUNCE: Duration = Duration::from_secs(1);

/// A message to the event thread.
enum Msg {
    /// The pane has terminal events to take.
    Wake(u64),
    /// The pane produced its first output since `Pane.Seen` (D-SS-11).
    Output(u64),
    /// Stop the thread.
    Stop,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Everything [`Terminal::spawn_tapped`] needs; a test replaces the spawner to inject faults
/// (D-SS-58).
pub struct SpawnRequest {
    /// Initial size.
    pub size: TermSize,
    /// Terminal configuration.
    pub config: TerminalConfig,
    /// Child command, folder and environment.
    pub options: PtyOptions,
    /// Called (coalesced) when the pane has something to report.
    pub wakeup: Box<dyn Fn() + Send + Sync>,
    /// The output tap.
    pub tap: Arc<dyn OutputTap>,
}

/// Starts a pane's terminal.
pub type SpawnFn = dyn Fn(SpawnRequest) -> io::Result<Terminal> + Send + Sync;

/// Server settings.
pub struct Config {
    /// The server directory (already resolved, D-SS-3).
    pub dir: PathBuf,
    /// The only peer uid served (this process's; tests inject another, AC-5.2).
    pub allowed_uid: u32,
    /// The log file; `None` logs nothing.
    pub log_path: Option<PathBuf>,
    /// With no client and no pane the server exits after this long, counted from start or from
    /// the last connection closing (D-SS-74). `INKTERM_MUX_IDLE_GRACE_MS` sets it (test only).
    pub idle_grace: Duration,
    /// Replaces the real PTY spawn (tests).
    pub spawner: Option<Arc<SpawnFn>>,
    /// The state file; `None` keeps the model in memory only (tests).
    pub state: Option<StatePaths>,
}

/// Why the server stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// No live pane and no client (D-SS-4).
    Empty,
    /// `SIGTERM` or an explicit [`Handle::shutdown`]: every pane was hung up.
    Terminated,
    /// `Server.Shutdown` from the GUI (D-SS-42): every pane was hung up.
    Requested,
}

/// Result of [`start`].
pub enum Start {
    /// Another process holds `mux.lock`; this one has nothing to do (exit 0).
    Running,
    /// This process is the server.
    Started(Handle),
}

/// A running server.
pub struct Handle {
    inner: Arc<Inner>,
    accept: std::thread::JoinHandle<()>,
    events: std::thread::JoinHandle<()>,
}

impl Handle {
    /// The socket path.
    #[must_use]
    pub fn socket_path(&self) -> &std::path::Path {
        &self.inner.socket_path
    }

    /// Hangs up every pane and stops (what `SIGTERM` does).
    pub fn shutdown(&self) {
        self.inner.begin_shutdown(StopReason::Terminated);
    }

    /// A closure that stops the server like [`Handle::shutdown`] (for a signal thread).
    pub fn shutdown_handle(&self) -> impl Fn() + Send + 'static {
        let inner = Arc::clone(&self.inner);
        move || inner.begin_shutdown(StopReason::Terminated)
    }

    /// A pane, for tests and diagnostics.
    #[must_use]
    pub fn pane(&self, key: u64) -> Option<Arc<Pane>> {
        lock(&self.inner.state).panes.get(&key).cloned()
    }

    /// Blocks until the server has stopped and its socket is removed.
    #[must_use]
    pub fn wait(self) -> StopReason {
        let _ = self.accept.join();
        let _ = self.events.join();
        let writer = lock(&self.inner.writer).take();
        if let Some(w) = writer {
            let _ = w.join();
        }
        *lock(&self.inner.reason)
    }

    /// Writes the state file now (tests and diagnostics); nothing while frozen.
    pub fn write_state(&self) {
        self.inner.write_state();
    }
}

/// Test only (debug builds): the one protocol this server claims, to play an older server
/// (WP-SS10). `u32::MAX`: the build's own range.
static TEST_PROTO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// Debug builds: makes this server speak only protocol `proto` (an older server, WP-SS10).
pub fn set_test_proto(proto: u32) {
    TEST_PROTO.store(proto, Ordering::Relaxed);
}

/// The protocols this server answers `Hello` with.
fn proto_range() -> (u32, u32) {
    match TEST_PROTO.load(Ordering::Relaxed) {
        u32::MAX => (PROTO_MIN, PROTO_MAX),
        p => (p, p),
    }
}

struct Conn {
    id: u64,
    stream: UnixStream,
    writer: Mutex<UnixStream>,
    closed: AtomicBool,
    children: Mutex<Vec<Arc<Conn>>>,
    sub: Mutex<Option<Arc<Sub>>>,
}

impl Conn {
    fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
        if let Some(sub) = lock(&self.sub).take() {
            sub.close();
        }
        let children: Vec<_> = lock(&self.children).drain(..).collect();
        for child in children {
            child.close();
        }
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    fn set_sub(&self, sub: &Arc<Sub>) {
        let mut slot = lock(&self.sub);
        *slot = Some(Arc::clone(sub));
        if self.is_closed() {
            sub.close();
        }
    }

    /// Writes one control message; a failing or stalled write closes the connection.
    fn send(&self, message: &Control) -> bool {
        let Ok(frame) = message.to_frame() else {
            return false;
        };
        let mut buf = Vec::new();
        if frame.encode(&mut buf).is_err() {
            return false;
        }
        let ok = io::Write::write_all(&mut &*lock(&self.writer), &buf).is_ok();
        if !ok {
            self.close();
        }
        ok
    }
}

struct State {
    panes: HashMap<u64, Arc<Pane>>,
    /// Keys of spawns in progress: a key is reserved here under the lock before the (slow)
    /// spawn, so two concurrent spawns of one key cannot both pass (D-SS-74.19).
    reserved: std::collections::HashSet<u64>,
    next_key: u64,
    conns: HashMap<u64, Arc<Conn>>,
    gui: Option<Arc<Conn>>,
}

/// The model and the writer's bookkeeping.
struct ModelState {
    model: Model,
    /// After `Server.Freeze`, nothing is persisted until a GUI attaches (D-SS-45).
    frozen: bool,
    /// The debounce deadline of the next write (D-SS-34).
    due: Option<Instant>,
    /// The writer thread ends.
    stop: bool,
}

struct Inner {
    socket_path: PathBuf,
    /// The clock origin of every pane status.
    epoch: Instant,
    paths: Option<StatePaths>,
    model: Mutex<ModelState>,
    model_cv: Condvar,
    /// Serialises file writes.
    write_lock: Mutex<()>,
    writer: Mutex<Option<std::thread::JoinHandle<()>>>,
    allowed_uid: u32,
    started: u64,
    log: Log,
    spawner: Arc<SpawnFn>,
    idle_grace: Duration,
    /// The armed idle deadline, if any (one timer thread waits on it).
    idle: Mutex<Option<Instant>>,
    idle_cv: Condvar,
    state: Mutex<State>,
    next_conn: AtomicU64,
    stopping: AtomicBool,
    reason: Mutex<StopReason>,
    events: Sender<Msg>,
}

/// Claims the directory and the lock, binds the socket and starts serving.
///
/// # Errors
/// An unsafe directory, a path that is too long, or an I/O failure; "another server holds the
/// lock" is [`Start::Running`], not an error.
pub fn start(config: Config) -> Result<Start, DirError> {
    // The directory must belong to this process's user; `allowed_uid` is only the peer check.
    dir::ensure_dir(&config.dir, sys::own_uid())?;
    let lock_file = match dir::claim_lock(&config.dir)? {
        Claim::Primary(f) => f,
        Claim::Running => return Ok(Start::Running),
    };
    let (listener, socket_path) = dir::bind_socket(&config.dir)?;
    let log = config.log_path.as_deref().map_or_else(Log::none, Log::open);
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (tx, rx) = channel();
    let spawner = config.spawner.unwrap_or_else(|| Arc::new(real_spawn));
    let (model, next_key) = config
        .state
        .as_ref()
        .map_or_else(|| (Model::default(), 1), |p| state::load(p, &log));
    let inner = Arc::new(Inner {
        socket_path,
        epoch: Instant::now(),
        paths: config.state,
        model: Mutex::new(ModelState {
            model,
            frozen: false,
            due: None,
            stop: false,
        }),
        model_cv: Condvar::new(),
        write_lock: Mutex::new(()),
        writer: Mutex::new(None),
        allowed_uid: config.allowed_uid,
        started,
        log,
        spawner,
        idle_grace: config.idle_grace,
        idle: Mutex::new(None),
        idle_cv: Condvar::new(),
        state: Mutex::new(State {
            panes: HashMap::new(),
            reserved: std::collections::HashSet::new(),
            next_key,
            conns: HashMap::new(),
            gui: None,
        }),
        next_conn: AtomicU64::new(1),
        stopping: AtomicBool::new(false),
        reason: Mutex::new(StopReason::Empty),
        events: tx,
    });
    inner.arm_idle();
    inner.log.line(format_args!(
        "server start pid={} build={BUILD}",
        std::process::id()
    ));
    {
        let inner = Arc::clone(&inner);
        std::thread::Builder::new()
            .name("mux-idle".into())
            .spawn(move || idle_loop(&inner))
            .map_err(DirError::Io)?;
    }
    {
        let w = Arc::clone(&inner);
        let handle = std::thread::Builder::new()
            .name("mux-state".into())
            .spawn(move || writer_loop(&w))
            .map_err(DirError::Io)?;
        *lock(&inner.writer) = Some(handle);
    }
    let events = {
        let inner = Arc::clone(&inner);
        std::thread::Builder::new()
            .name("mux-events".into())
            .spawn(move || event_loop(&inner, &rx))
            .map_err(DirError::Io)?
    };
    let accept = {
        let inner = Arc::clone(&inner);
        std::thread::Builder::new()
            .name("mux-accept".into())
            .spawn(move || {
                // The lock lives as long as the accept loop; the kernel also drops it on exit.
                let _lock = lock_file;
                accept_loop(&inner, &listener);
            })
            .map_err(DirError::Io)?
    };
    Ok(Start::Started(Handle {
        inner,
        accept,
        events,
    }))
}

/// The live panes' folders and agent notes, for the file and `Model.Get` (D-SS-10, FR-SS-7).
fn overlay_of(panes: &HashMap<u64, Arc<Pane>>) -> Overlay {
    let mut overlay = Overlay::default();
    for (&key, pane) in panes {
        if let Some(cwd) = pane.cwd() {
            overlay.cwds.insert(key, cwd);
        }
        overlay.agents.insert(key, pane.file_note());
    }
    overlay
}

fn real_spawn(req: SpawnRequest) -> io::Result<Terminal> {
    Terminal::spawn_tapped(req.size, req.config, &req.options, req.wakeup, req.tap)
}

impl Inner {
    fn begin_shutdown(&self, reason: StopReason) {
        if self.stopping.swap(true, Ordering::AcqRel) {
            return;
        }
        *lock(&self.reason) = reason;
        self.log
            .line(format_args!("server stopping reason={reason:?}"));
        // The final write, before any pane is hung up (D-SS-34); `stopping` is already set, so
        // the exits this causes make no tombstone (D-SS-4, D-SS-53).
        self.write_state();
        lock(&self.model).stop = true;
        self.model_cv.notify_all();
        let (panes, conns) = {
            let st = lock(&self.state);
            (
                st.panes.values().cloned().collect::<Vec<_>>(),
                st.conns.values().cloned().collect::<Vec<_>>(),
            )
        };
        if reason != StopReason::Empty {
            for pane in &panes {
                hangup(pane);
            }
            for conn in &conns {
                conn.send(&Control::Bye {
                    reason: "shutdown".to_owned(),
                });
            }
        }
        for conn in &conns {
            conn.close();
        }
        let _ = self.events.send(Msg::Stop);
        self.idle_cv.notify_all();
        // Wake the accept loop, which is blocked in `accept`.
        let _ = UnixStream::connect(&self.socket_path);
    }

    /// D-SS-74: arms (or moves) the single idle deadline; the one timer thread ends the server
    /// only if there is still no client and no live pane when it fires.
    fn arm_idle(&self) {
        *lock(&self.idle) = Some(Instant::now() + self.idle_grace);
        self.idle_cv.notify_all();
    }

    /// D-SS-4: no live pane and no connected client. Checked on each pane exit and client
    /// disconnect, never on a clock.
    fn check_lifetime(&self) {
        let empty = {
            let st = lock(&self.state);
            st.conns.is_empty() && st.panes.values().all(|p| p.is_dead())
        };
        if empty {
            self.begin_shutdown(StopReason::Empty);
        }
    }

    /// Arms the debounced state write (D-SS-34); nothing while frozen or without a file.
    fn mark_dirty(&self) {
        if self.paths.is_none() {
            return;
        }
        let mut ms = lock(&self.model);
        if ms.frozen || ms.stop {
            return;
        }
        if ms.due.is_none() {
            ms.due = Some(Instant::now() + STATE_DEBOUNCE);
            self.model_cv.notify_all();
        }
    }

    /// Writes the state file now: the document with the panes' folders overlaid, the next key
    /// and the tombstones. Nothing while frozen (D-SS-45).
    fn write_state(&self) {
        let Some(paths) = &self.paths else { return };
        let (overlay, next_key) = {
            let st = lock(&self.state);
            (overlay_of(&st.panes), st.next_key)
        };
        let bytes = {
            let mut ms = lock(&self.model);
            if ms.frozen {
                return;
            }
            ms.due = None;
            ms.model.file_bytes(&overlay, next_key)
        };
        // Never a file the next start could not read: the last good one stays.
        if bytes.len() as u64 > crate::model::MAX_FILE_BYTES {
            self.log.line(format_args!(
                "state write skipped: too large bytes={}",
                bytes.len()
            ));
            return;
        }
        let _guard = lock(&self.write_lock);
        if let Err(e) = state::write_atomic(&paths.file, &bytes) {
            self.log
                .line(format_args!("state write failed: {}", e.kind()));
        }
    }

    /// Records that a pane ended (D-SS-53), unless the server is stopping or frozen.
    fn tombstone(&self, key: u64, status: ExitStatus) {
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        {
            let mut ms = lock(&self.model);
            if ms.frozen {
                return;
            }
            ms.model.tombstone(key, status);
        }
        self.mark_dirty();
    }

    /// The status clock: time since the server started.
    fn now(&self) -> Duration {
        self.epoch.elapsed()
    }

    /// The document (folders overlaid), its revision and the facts of every pane and tombstone
    /// (`Model.Get`).
    fn snapshot(&self) -> ModelSnapshot {
        let now = self.now();
        let (mut facts, overlay) = {
            let st = lock(&self.state);
            let mut facts = Vec::new();
            for (&key, pane) in &st.panes {
                let cwd = pane.cwd();
                facts.push(KeyedFacts {
                    key,
                    facts: Facts {
                        alive: Some(!pane.is_dead()),
                        exit_status: *lock(&pane.exit),
                        cwd,
                        status: serde_json::to_value(pane.status().snapshot(now)).ok(),
                        ..Facts::default()
                    },
                });
            }
            (facts, overlay_of(&st.panes))
        };
        let ms = lock(&self.model);
        for (&key, &status) in &ms.model.tombstones {
            if !facts.iter().any(|f| f.key == key) {
                facts.push(KeyedFacts {
                    key,
                    facts: Facts {
                        alive: Some(false),
                        exit_status: Some(status),
                        ..Facts::default()
                    },
                });
            }
        }
        facts.sort_by_key(|f| f.key);
        ModelSnapshot {
            rev: ms.model.rev,
            doc: crate::model::overlaid(&ms.model.doc, &overlay),
            facts,
        }
    }

    fn broadcast_gui(&self, message: &Control) {
        let gui = lock(&self.state).gui.clone();
        if let Some(gui) = gui {
            gui.send(message);
        }
    }
}

/// Hangs the pane's child up through the terminal (the pane thread signals the child it still
/// owns); the server never signals a pid itself, so a reaped and reused pid cannot be hit.
fn hangup(pane: &Pane) {
    pane.terminal.hangup();
    pane.mark_dead();
}

/// The state writer (D-SS-34): sleeps until the debounce deadline, writes, repeats; ends when
/// the server stops (the final write is done by `begin_shutdown`).
fn writer_loop(inner: &Arc<Inner>) {
    let mut ms = lock(&inner.model);
    loop {
        if ms.stop {
            return;
        }
        match ms.due {
            Some(due) if Instant::now() >= due => {
                drop(ms);
                inner.write_state();
                ms = lock(&inner.model);
            }
            Some(due) => {
                let wait = due.saturating_duration_since(Instant::now());
                ms = inner
                    .model_cv
                    .wait_timeout(ms, wait)
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .0;
            }
            None => {
                ms = inner
                    .model_cv
                    .wait(ms)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        }
    }
}

/// The single timer thread of D-SS-74: sleeps until the armed deadline, then re-checks.
fn idle_loop(inner: &Arc<Inner>) {
    loop {
        {
            let mut guard = lock(&inner.idle);
            loop {
                if inner.stopping.load(Ordering::Acquire) {
                    return;
                }
                match *guard {
                    None => {
                        guard = inner
                            .idle_cv
                            .wait(guard)
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                    }
                    Some(deadline) => {
                        let now = Instant::now();
                        if now >= deadline {
                            *guard = None;
                            break;
                        }
                        guard = inner
                            .idle_cv
                            .wait_timeout(guard, deadline - now)
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .0;
                    }
                }
            }
        }
        inner.check_lifetime();
    }
}

fn accept_loop(inner: &Arc<Inner>, listener: &UnixListener) {
    let mut failing = false;
    loop {
        // Polled, not only woken by a connect to our own socket: if the socket file was removed
        // (a temp-dir clean-up), that connect fails and a blocked `accept` would never return.
        let ready = sys::wait_readable(listener, ACCEPT_POLL);
        if inner.stopping.load(Ordering::Acquire) {
            break;
        }
        if !ready {
            continue;
        }
        let incoming = listener.accept().map(|(s, _)| s);
        let Ok(stream) = incoming else {
            // EMFILE and friends: back off instead of spinning, log once per burst.
            if !failing {
                failing = true;
                inner.log.line(format_args!("accept failing: backing off"));
            }
            std::thread::sleep(ACCEPT_BACKOFF);
            continue;
        };
        failing = false;
        match sys::peer_uid(&stream) {
            Ok(uid) if uid == inner.allowed_uid => {}
            _ => {
                inner.log.line(format_args!("connection refused: peer uid"));
                continue;
            }
        }
        let Ok(reader) = stream.try_clone() else {
            continue;
        };
        let Ok(writer) = stream.try_clone() else {
            continue;
        };
        let conn = Arc::new(Conn {
            id: inner.next_conn.fetch_add(1, Ordering::Relaxed),
            stream,
            writer: Mutex::new(writer),
            closed: AtomicBool::new(false),
            children: Mutex::new(Vec::new()),
            sub: Mutex::new(None),
        });
        {
            let mut st = lock(&inner.state);
            if st.conns.len() >= MAX_CONNS {
                drop(st);
                inner.log.line(format_args!("connection refused: too many"));
                continue;
            }
            st.conns.insert(conn.id, Arc::clone(&conn));
        }
        let inner2 = Arc::clone(inner);
        let conn2 = Arc::clone(&conn);
        let spawned = std::thread::Builder::new()
            .name(format!("mux-conn-{}", conn.id))
            .spawn(move || serve(&inner2, &conn2, reader));
        if spawned.is_err() {
            conn.close();
            lock(&inner.state).conns.remove(&conn.id);
        }
    }
    let _ = std::fs::remove_file(&inner.socket_path);
    inner.log.line(format_args!("server stopped"));
}

/// Reads one frame, feeding `dec` from `stream`. `None` on EOF, an error or a bad frame.
fn read_frame(stream: &mut UnixStream, dec: &mut Decoder, buf: &mut [u8]) -> Option<Frame> {
    loop {
        match dec.next_frame() {
            Ok(Some(frame)) => return Some(frame),
            Ok(None) => {}
            Err(_) => return None,
        }
        match stream.read(buf) {
            Ok(0) => return None,
            Ok(n) => dec.push(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

fn serve(inner: &Arc<Inner>, conn: &Arc<Conn>, mut stream: UnixStream) {
    let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let mut dec = Decoder::new();
    let mut buf = vec![0u8; 64 * 1024];
    // Only a connection that got through its first frame is a client; a probe that connects and
    // leaves must not end a server that has no pane yet (D-SS-4 speaks of clients).
    let mut was_client = false;
    if let Some(first) = read_frame(&mut stream, &mut dec, &mut buf) {
        was_client = match first.ty {
            FrameType::Control => {
                control_session(inner, conn, &mut stream, &mut dec, &mut buf, &first)
            }
            FrameType::Subscribe => {
                data_session(inner, conn, &mut stream, &mut dec, &mut buf, &first)
            }
            _ => false,
        };
    }
    conn.close();
    {
        let mut st = lock(&inner.state);
        st.conns.remove(&conn.id);
        if st.gui.as_ref().is_some_and(|g| g.id == conn.id) {
            st.gui = None;
        }
        if let Some(gui) = &st.gui {
            lock(&gui.children).retain(|c| c.id != conn.id);
        }
    }
    if was_client {
        inner.check_lifetime();
    } else {
        inner.arm_idle();
    }
}

fn control_session(
    inner: &Arc<Inner>,
    conn: &Arc<Conn>,
    stream: &mut UnixStream,
    dec: &mut Decoder,
    buf: &mut [u8],
    first: &Frame,
) -> bool {
    let Ok(Incoming::Message(hello @ Control::Hello { .. })) = decode_control(&first.payload)
    else {
        return false;
    };
    let Control::Hello { kind, .. } = &hello else {
        return false;
    };
    let kind = *kind;
    let (proto_min, proto_max) = proto_range();
    let answer = answer_hello(
        &hello,
        proto_min,
        proto_max,
        BUILD,
        std::process::id(),
        inner.started,
        CAPS,
    );
    if !conn.send(&answer) {
        return false;
    }
    if matches!(answer, Control::Refuse { .. }) {
        // Nothing else follows a Refuse (AC-3.5).
        inner.log.line(format_args!(
            "client refused conn={} kind={kind:?}",
            conn.id
        ));
        return false;
    }
    let _ = stream.set_read_timeout(None);
    let _ = conn.stream.set_write_timeout(Some(CONTROL_WRITE_TIMEOUT));
    inner.log.line(format_args!(
        "client welcomed conn={} kind={kind:?}",
        conn.id
    ));
    if kind == ClientKind::Gui {
        // A GUI attaching lifts a freeze (D-SS-45: e.g. a cancelled logout).
        lock(&inner.model).frozen = false;
        // The newest GUI takes over (D-SS-54): the old one is told and cut off, every pane stays.
        let old = lock(&inner.state).gui.replace(Arc::clone(conn));
        if let Some(old) = old {
            inner
                .log
                .line(format_args!("takeover old={} new={}", old.id, conn.id));
            old.send(&Control::Bye {
                reason: "replaced".to_owned(),
            });
            old.close();
        }
    }
    while let Some(frame) = read_frame(stream, dec, buf) {
        if frame.ty != FrameType::Control {
            return true;
        }
        let msg = match decode_control(&frame.payload) {
            Ok(Incoming::Message(m)) => m,
            Ok(Incoming::Unsupported { id, .. }) => {
                if let Some(id) = id {
                    conn.send(&Control::unsupported(id));
                }
                continue;
            }
            Err(_) => return true,
        };
        if !handle_request(inner, conn, kind, msg) {
            return true;
        }
    }
    true
}

fn ok(id: u64) -> Control {
    Control::Ok {
        id,
        data: serde_json::Value::Null,
    }
}

fn err(id: u64, code: &str) -> Control {
    Control::Err {
        id,
        code: code.to_owned(),
    }
}

/// Applies an `Agent.Note` from a pane whose token matched (D-SS-36..D-SS-37, D-SS-50,
/// D-SS-52): a session end clears the note (in memory first, D-SS-44); any other event sets
/// it. `Ok(true)` when the file must be written; `Err` names the failed check.
fn agent_note(
    pane: &Pane,
    agent: &str,
    event: &str,
    session_id: Option<String>,
    cwd: Option<String>,
) -> Result<bool, &'static str> {
    if !crate::agent::known_agent(agent) {
        return Err("agent");
    }
    if event == crate::agent::SESSION_END {
        pane.note_left();
        return Ok(false);
    }
    let Some(session_id) = session_id.filter(|id| crate::agent::valid_session_id(id)) else {
        return Err("id");
    };
    let Some(cwd) = cwd.filter(|c| crate::agent::valid_folder(c)) else {
        return Err("cwd");
    };
    pane.set_note(AgentRow {
        name: agent.to_owned(),
        session_id,
        cwd: Some(cwd),
    });
    Ok(true)
}

/// A `note` client's request: `Agent.Note` only (FR-SS-7); `false` closes the connection.
fn note_request(inner: &Arc<Inner>, conn: &Arc<Conn>, msg: Control) -> bool {
    // An interface limit (D-SS-26, FR-SS-7): a note client may send `Agent.Note` only.
    match msg {
        Control::AgentNote {
            id,
            pane,
            token,
            agent,
            event,
            session_id,
            cwd,
        } => {
            let known = lock(&inner.state).panes.get(&pane).cloned();
            let reply = match known {
                Some(p) if token.matches(p.token()) && !p.is_dead() => {
                    match agent_note(&p, &agent, &event, session_id, cwd) {
                        Ok(write) => {
                            inner
                                .log
                                .line(format_args!("agent note key={pane} write={write}"));
                            if write {
                                inner.mark_dirty();
                            }
                            ok(id)
                        }
                        Err(why) => {
                            // Outcome only: never the id, the folder or the token (D-SS-28).
                            inner.log.line(format_args!("agent note rejected: {why}"));
                            err(id, ErrCode::BAD_REQUEST)
                        }
                    }
                }
                _ => {
                    inner.log.line(format_args!("agent note rejected: token"));
                    err(id, ErrCode::BAD_REQUEST)
                }
            };
            conn.send(&reply)
        }
        other => {
            inner
                .log
                .line(format_args!("note client sent another message: closed"));
            if let Some(id) = other.id() {
                conn.send(&err(id, ErrCode::BAD_REQUEST));
            }
            false
        }
    }
}

/// Answers one request; `false` closes the connection.
fn handle_request(inner: &Arc<Inner>, conn: &Arc<Conn>, kind: ClientKind, msg: Control) -> bool {
    if kind == ClientKind::Note {
        return note_request(inner, conn, msg);
    }
    match msg {
        Control::PaneSpawn {
            id,
            key,
            options,
            env,
            config,
            size,
            resume,
        } => {
            let resume = resume.and_then(|r| match checked_resume(&r) {
                Ok(line) => Some((r, line)),
                Err(why) => {
                    // A hand-edited file (D-SS-52): one warning, by outcome only.
                    inner.log.line(format_args!("agent resume rejected: {why}"));
                    None
                }
            });
            let (reply, fault) = spawn_pane(
                inner,
                id,
                SpawnArgs {
                    key,
                    options: &options,
                    env: &env.0,
                    config: &config,
                    size,
                    resume,
                },
            );
            let sent = conn.send(&reply);
            // The fault follows the reply, so the client knows the key first (D-SS-74.4).
            if let Some((key, code)) = fault {
                inner
                    .log
                    .line(format_args!("pane fault key={key} code={code}"));
                inner.broadcast_gui(&Control::PaneEvent {
                    key,
                    event: PaneEventKind::Fault {
                        code: code.to_owned(),
                    },
                });
            }
            sent
        }
        Control::PaneKill { id, keys } => {
            let mut missing = false;
            for key in keys {
                missing |= !kill_pane(inner, key);
            }
            conn.send(&if missing {
                err(id, ErrCode::NO_SUCH_PANE)
            } else {
                ok(id)
            })
        }
        Control::ModelGet { .. }
        | Control::ModelPut { .. }
        | Control::PaneSeen { .. }
        | Control::ServerFreeze { .. } => model_request(inner, conn, msg),
        // Palette and policy changes (live reload, scheme switch; WP-SS5b).
        Control::PaneConfig { id, key, config } => {
            let pane = lock(&inner.state).panes.get(&key).cloned();
            let reply = match (pane, serde_json::from_value::<TerminalConfig>(config)) {
                (None, _) => err(id, ErrCode::NO_SUCH_PANE),
                (Some(_), Err(_)) => err(id, ErrCode::BAD_REQUEST),
                (Some(p), Ok(cfg)) => {
                    p.terminal.set_config(cfg);
                    ok(id)
                }
            };
            conn.send(&reply)
        }
        // The close dialogs' programs (WP-SS7): sampled now, never on a clock (D-SS-74).
        Control::PaneProcs { id, keys } => conn.send(&Control::Ok {
            id,
            data: pane_procs(inner, &keys),
        }),
        // "Quit and End All Sessions" (D-SS-42): the state is written with `mux.ended` (when
        // asked), every pane is hung up without a tombstone, and the server exits.
        Control::ServerShutdown { id, end_sessions } => {
            lock(&inner.model).model.ended = end_sessions;
            inner.log.line(format_args!(
                "shutdown requested end_sessions={end_sessions}"
            ));
            let sent = conn.send(&ok(id));
            inner.begin_shutdown(StopReason::Requested);
            sent
        }
        // `Agent.Note` is for `kind = note` only; the rest are server-to-client messages.
        Control::AgentNote { id, .. } => conn.send(&err(id, ErrCode::BAD_REQUEST)),
        _ => false,
    }
}

/// `Model.Get`, `Model.Put`, `Pane.Seen` and `Server.Freeze` (WP-SS4).
fn model_request(inner: &Arc<Inner>, conn: &Arc<Conn>, msg: Control) -> bool {
    match msg {
        Control::ModelGet { id } => conn.send(&Control::Ok {
            id,
            data: serde_json::to_value(inner.snapshot()).unwrap_or(serde_json::Value::Null),
        }),
        Control::ModelPut { id, rev, doc } => {
            let result = lock(&inner.model).model.put(rev, doc);
            match result {
                Ok(rev) => {
                    inner.mark_dirty();
                    conn.send(&Control::Ok {
                        id,
                        data: serde_json::json!({ "rev": rev }),
                    })
                }
                Err(PutError::Stale) => conn.send(&err(id, ErrCode::STALE_REV)),
                Err(PutError::Bad) => conn.send(&err(id, ErrCode::BAD_REQUEST)),
            }
        }
        Control::PaneSeen { id, key } => {
            let pane = lock(&inner.state).panes.get(&key).cloned();
            conn.send(&match pane {
                Some(p) => {
                    lock(&p.status).mark_seen();
                    p.hub.rearm_output();
                    ok(id)
                }
                None => err(id, ErrCode::NO_SUCH_PANE),
            })
        }
        Control::ServerFreeze { id } => {
            inner.write_state();
            lock(&inner.model).frozen = true;
            inner.log.line(format_args!("state frozen"));
            conn.send(&ok(id))
        }
        _ => false,
    }
}

/// A random 128-bit token as 32 hex digits (D-SS-27).
fn new_token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().fold(String::with_capacity(32), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    }))
}

/// The wire inputs of a spawn, validated (pure: unit-tested).
///
/// # Errors
/// A fixed reason for `bad_request`.
pub fn parse_spawn(
    options: &serde_json::Value,
    config: &serde_json::Value,
    env: &std::collections::BTreeMap<String, String>,
    size: Size,
) -> Result<(PtyOptions, TerminalConfig, TermSize), &'static str> {
    let mut opts: PtyOptions = if options.is_null() {
        PtyOptions::default()
    } else {
        serde_json::from_value(options.clone()).map_err(|_| "options")?
    };
    let cfg: TerminalConfig = if config.is_null() {
        TerminalConfig::default()
    } else {
        serde_json::from_value(config.clone()).map_err(|_| "config")?
    };
    if size.cols == 0 || size.rows == 0 || size.cols > MAX_DIM || size.rows > MAX_DIM {
        return Err("size");
    }
    if env.len() > MAX_ENV_ENTRIES
        || env.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>() > MAX_ENV_BYTES
    {
        return Err("env");
    }
    for (k, v) in env {
        if k.is_empty() || k.contains(['=', '\0']) || v.contains('\0') {
            return Err("env");
        }
        // The server owns these three (D-SS-27).
        if matches!(
            k.as_str(),
            "INKTERM_PANE_ID" | "INKTERM_PANE_TOKEN" | "INKTERM_MUX_SOCKET"
        ) {
            continue;
        }
        opts.env.push((k.clone(), v.clone()));
    }
    // ... also inside `options` (profile env, D-SS-78).
    opts.env.retain(|(k, _)| {
        !matches!(
            k.as_str(),
            "INKTERM_PANE_ID" | "INKTERM_PANE_TOKEN" | "INKTERM_MUX_SOCKET"
        )
    });
    Ok((opts, cfg, TermSize::new(size.rows, size.cols)))
}

/// A `Pane.Spawn`'s arguments.
struct SpawnArgs<'a> {
    key: Option<u64>,
    options: &'a serde_json::Value,
    env: &'a std::collections::BTreeMap<String, String>,
    config: &'a serde_json::Value,
    size: Size,
    /// A checked agent resume and its line (D-SS-38).
    resume: Option<(Resume, String)>,
}

/// D-SS-38, D-SS-50, D-SS-52: the resume line of a cold agent row, built from the built-in
/// template only; `Err` names the failed check.
fn checked_resume(r: &Resume) -> Result<String, &'static str> {
    if !crate::agent::known_agent(&r.agent) {
        return Err("agent");
    }
    if !r.cwd.as_deref().is_some_and(crate::agent::valid_folder) {
        return Err("cwd");
    }
    crate::agent::resume_line(&r.agent, &r.session_id).ok_or("id")
}

fn spawn_pane(
    inner: &Arc<Inner>,
    id: u64,
    args: SpawnArgs<'_>,
) -> (Control, Option<(u64, &'static str)>) {
    let Ok((mut opts, cfg, term_size)) =
        parse_spawn(args.options, args.config, args.env, args.size)
    else {
        return (err(id, ErrCode::BAD_REQUEST), None);
    };
    // The resumed agent's shell starts in the agent's folder (D-SS-38, D-SS-50).
    if let Some(cwd) = args.resume.as_ref().and_then(|(r, _)| r.cwd.as_ref()) {
        opts.cwd = Some(PathBuf::from(cwd));
    }
    let key = {
        let mut st = lock(&inner.state);
        let live = st.panes.len() + st.reserved.len();
        let key = args.key.unwrap_or(st.next_key);
        if live >= MAX_PANES
            || key == 0
            || key == STOP_EVENTS
            || st.panes.contains_key(&key)
            || !st.reserved.insert(key)
        {
            return (err(id, ErrCode::BAD_REQUEST), None);
        }
        st.next_key = st.next_key.max(key.saturating_add(1));
        key
    };
    let result = spawn_reserved(inner, id, key, opts, cfg, term_size, args.resume);
    lock(&inner.state).reserved.remove(&key);
    result
}

/// The slow half of a spawn, with `key` reserved; the pane is inserted before the reservation
/// is released.
fn spawn_reserved(
    inner: &Arc<Inner>,
    id: u64,
    key: u64,
    mut opts: PtyOptions,
    cfg: TerminalConfig,
    term_size: TermSize,
    resume: Option<(Resume, String)>,
) -> (Control, Option<(u64, &'static str)>) {
    let reply = Control::Ok {
        id,
        data: serde_json::json!({ "key": key }),
    };
    let fault = |code: &'static str| (reply.clone(), Some((key, code)));
    if opts.cwd.as_ref().is_some_and(|c| !c.is_dir()) {
        return fault(ErrCode::FAULT_BAD_CWD);
    }
    let Ok(token) = new_token() else {
        return fault(ErrCode::FAULT_SPAWN_FAILED);
    };
    opts.pane_id = key;
    opts.env
        .push(("INKTERM_PANE_TOKEN".to_owned(), token.clone()));
    opts.env.push((
        "INKTERM_MUX_SOCKET".to_owned(),
        inner.socket_path.to_string_lossy().into_owned(),
    ));
    let cwd = opts
        .cwd
        .as_ref()
        .and_then(|c| c.to_str())
        .map(str::to_owned);
    let output_tx = Mutex::new(inner.events.clone());
    let hub = Hub::with_notify(
        term_size.cols,
        term_size.rows,
        Box::new(move || {
            let _ = lock(&output_tx).send(Msg::Output(key));
        }),
    );
    let tx = inner.events.clone();
    let request = SpawnRequest {
        size: term_size,
        config: cfg,
        options: opts,
        wakeup: Box::new(move || {
            let _ = tx.send(Msg::Wake(key));
        }),
        tap: Arc::clone(&hub) as Arc<dyn OutputTap>,
    };
    let Ok(terminal) = (inner.spawner)(request) else {
        return fault(ErrCode::FAULT_SPAWN_FAILED);
    };
    let pane = Arc::new(Pane::new(key, terminal, hub, token, cwd));
    if let Some((r, line)) = resume {
        // The note is the resumed agent's from the start (D-SS-37); the line waits for the
        // first prompt, at most `RESUME_WAIT` (D-SS-51).
        pane.set_note(AgentRow {
            name: r.agent,
            session_id: r.session_id,
            cwd: r.cwd,
        });
        pane.arm_resume(&line);
        let (p, i) = (Arc::clone(&pane), Arc::clone(inner));
        let _ = std::thread::Builder::new()
            .name(format!("mux-resume-{key}"))
            .spawn(move || {
                std::thread::sleep(RESUME_WAIT);
                if p.finish_resume(false) {
                    p.drain_resume(|b| write_input_all(&p, b));
                    p.note_left();
                    i.log
                        .line(format_args!("agent resume: no prompt key={}", p.key));
                    i.broadcast_gui(&Control::PaneEvent {
                        key: p.key,
                        event: PaneEventKind::Notice {
                            code: ErrCode::NOTICE_RESUME_NO_PROMPT.to_owned(),
                        },
                    });
                }
            });
    }
    lock(&inner.state).panes.insert(key, pane);
    // A key started again is no longer ended.
    lock(&inner.model).model.tombstones.remove(&key);
    inner.log.line(format_args!("pane spawned key={key}"));
    (reply, None)
}

/// Writes `bytes` to the pane's PTY, waiting while its input queue is full (never dropped,
/// D-SS-74); gives up when the pane ends.
fn write_input_all(pane: &Pane, bytes: &[u8]) {
    while !pane.is_dead() && pane.terminal.write_input(bytes).is_err() {
        std::thread::sleep(INPUT_RETRY);
    }
}

/// Hangs a pane up and removes it; `false` when there is no such pane.
fn kill_pane(inner: &Arc<Inner>, key: u64) -> bool {
    let Some(pane) = lock(&inner.state).panes.remove(&key) else {
        return false;
    };
    hangup(&pane);
    let status = lock(&pane.exit).unwrap_or(ExitStatus {
        code: None,
        signal: Some(libc::SIGHUP),
    });
    pane.hub.finish(status, true);
    inner.tombstone(key, status);
    inner.log.line(format_args!("pane killed key={key}"));
    true
}

fn data_session(
    inner: &Arc<Inner>,
    conn: &Arc<Conn>,
    stream: &mut UnixStream,
    dec: &mut Decoder,
    buf: &mut [u8],
    first: &Frame,
) -> bool {
    let Ok(DataFrame::Subscribe(req)) = DataFrame::from_frame(first) else {
        return false;
    };
    // `req.cols` / `req.rows` are the client's size; the server keeps its own and sends it in
    // `Sized`, the client sends `Resize` if it differs (D-SS-69).
    let Some(pane) = lock(&inner.state).panes.get(&req.key).cloned() else {
        return false;
    };
    let _ = stream.set_read_timeout(None);
    {
        // The data connection belongs to the GUI that is current now (D-SS-54).
        let st = lock(&inner.state);
        if let Some(gui) = &st.gui {
            lock(&gui.children).push(Arc::clone(conn));
            // A takeover may have drained the children just before this push.
            if gui.is_closed() {
                conn.close();
            }
        }
    }
    let sub = Sub::new();
    conn.set_sub(&sub);
    pane.hub.add(&sub);
    inner
        .log
        .line(format_args!("subscribed conn={} key={}", conn.id, pane.key));
    let writer = {
        let (sub, pane, conn2) = (Arc::clone(&sub), Arc::clone(&pane), Arc::clone(conn));
        std::thread::Builder::new()
            .name(format!("mux-data-{}", conn.id))
            .spawn(move || {
                // Closed on `Ok` too: after the `Exit` of a killed pane nothing else is coming.
                let _ = run_writer(&sub, &pane, &conn2.stream);
                conn2.close();
            })
    };
    if writer.is_ok() {
        while let Some(frame) = read_frame(stream, dec, buf) {
            let Ok(data) = DataFrame::from_frame(&frame) else {
                break;
            };
            match data {
                DataFrame::Input(bytes) => {
                    // Held, in order, while a resume line waits for its prompt (D-SS-51); while
                    // its writer drains, a full hold makes this connection wait (D-SS-74).
                    let direct = loop {
                        match pane.hold_input(&bytes) {
                            Hold::Held => break false,
                            Hold::Direct => break true,
                            Hold::Full if pane.is_dead() || conn.is_closed() => break false,
                            Hold::Full => std::thread::sleep(INPUT_RETRY),
                        }
                    };
                    if !direct {
                        continue;
                    }
                    // Typing is liveness evidence for a waiting note clear (D-SS-44).
                    if pane.note_liveness() {
                        inner.mark_dirty();
                    }
                    // Input is never dropped (D-SS-74): while the PTY write queue is full this
                    // connection's thread stops reading, so the kernel socket buffer fills and the
                    // client's writes block. Only this connection waits.
                    while !pane.is_dead()
                        && !conn.is_closed()
                        && pane.terminal.write_input(&bytes).is_err()
                    {
                        std::thread::sleep(INPUT_RETRY);
                    }
                }
                DataFrame::Resize(r) => {
                    if (1..=MAX_DIM).contains(&r.cols) && (1..=MAX_DIM).contains(&r.rows) {
                        let mut size = TermSize::new(r.rows, r.cols);
                        if let Some(px) = r.px {
                            let w = u16::try_from(px.w / u32::from(r.cols)).unwrap_or(0);
                            let h = u16::try_from(px.h / u32::from(r.rows)).unwrap_or(0);
                            if w > 0 && h > 0 {
                                size.cell_width = w;
                                size.cell_height = h;
                            }
                        }
                        pane.terminal.resize(size);
                    }
                }
                DataFrame::Focus { focused } => pane.terminal.focus_changed(focused),
                DataFrame::Resync => sub.request_resync(),
                _ => break,
            }
        }
    }
    pane.hub.remove(&sub);
    sub.close();
    true
}

fn event_loop(inner: &Arc<Inner>, rx: &Receiver<Msg>) {
    while let Ok(msg) = rx.recv() {
        let (key, output) = match msg {
            Msg::Stop => break,
            Msg::Wake(key) => (key, false),
            Msg::Output(key) => (key, true),
        };
        let Some(pane) = lock(&inner.state).panes.get(&key).cloned() else {
            continue;
        };
        if output {
            lock(&pane.status).apply(StatusEvent::Output, inner.now(), false);
            inner.broadcast_gui(&Control::PaneEvent {
                key,
                event: PaneEventKind::Output,
            });
            continue;
        }
        for event in pane.terminal.take_events() {
            handle_event(inner, &pane, &event);
        }
    }
}

/// Maps a terminal event to the wire (fixed codes only, never free text).
#[must_use]
pub fn map_event(event: &TermEvent) -> Option<PaneEventKind> {
    Some(match event {
        TermEvent::Title(title) => PaneEventKind::Title {
            title: title.clone(),
        },
        TermEvent::ResetTitle => PaneEventKind::Title {
            title: String::new(),
        },
        TermEvent::Bell => PaneEventKind::Bell,
        TermEvent::Cwd { path, .. } => PaneEventKind::Cwd { cwd: path.clone() },
        TermEvent::CommandRunning { running } => {
            PaneEventKind::CommandRunning { running: *running }
        }
        TermEvent::CommandFinished {
            status,
            ran,
            duration,
        } => PaneEventKind::CommandFinished {
            exit: *status,
            ran: *ran,
            duration_ms: Some(u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)),
        },
        // TODO(D-SS-74 item 13, owning WP not assigned): reap the child ourselves to learn the
        // exit signal; the terminal event carries only a code.
        TermEvent::ChildExit(code) => PaneEventKind::Exit {
            status: ExitStatus {
                code: *code,
                signal: None,
            },
        },
        TermEvent::Fault(_) => PaneEventKind::Fault {
            code: ErrCode::FAULT_PANIC.to_owned(),
        },
        _ => return None,
    })
}

fn handle_event(inner: &Arc<Inner>, pane: &Arc<Pane>, event: &TermEvent) {
    match event {
        // Never answered by the server (D-SS-9, D-SS-73 gap 6): the GUI's mirror asks the user
        // and answers through `Input`. Declining only drops the engine's own pending request.
        TermEvent::ClipboardLoadRequest(_) => {
            pane.terminal.deny_clipboard_load();
            return;
        }
        TermEvent::ChildExit(code) => {
            pane.mark_dead();
            let status = ExitStatus {
                code: *code,
                signal: None,
            };
            *lock(&pane.exit) = Some(status);
            pane.hub.finish(status, false);
            inner.tombstone(pane.key, status);
            inner
                .log
                .line(format_args!("pane exit key={} code={code:?}", pane.key));
        }
        TermEvent::Fault(_) => {
            pane.mark_dead();
            *lock(&pane.exit) = Some(ExitStatus::default());
            pane.hub.finish(ExitStatus::default(), false);
            inner.tombstone(pane.key, ExitStatus::default());
            inner.log.line(format_args!(
                "pane fault key={} code={}",
                pane.key,
                ErrCode::FAULT_PANIC
            ));
        }
        TermEvent::Cwd { path, .. } => set_cwd(inner, pane, path.clone()),
        // The shell is back in the foreground (D-SS-37), or runs the next command: liveness
        // evidence for a waiting clear (D-SS-44).
        TermEvent::CommandRunning { running: false } => pane.note_left(),
        // The shell's first prompt: the waiting resume line is typed (D-SS-38).
        TermEvent::PromptMark(m) if m.kind == PromptMarkKind::PromptStart => {
            if pane.finish_resume(true) {
                inner
                    .log
                    .line(format_args!("agent resumed key={}", pane.key));
                // Off the event thread: the writes may wait on a full PTY queue.
                let p = Arc::clone(pane);
                let spawned = std::thread::Builder::new()
                    .name(format!("mux-resume-write-{}", pane.key))
                    .spawn(move || p.drain_resume(|b| write_input_all(&p, b)));
                if spawned.is_err() {
                    pane.drain_resume(|b| write_input_all(pane, b));
                }
            }
        }
        TermEvent::CommandRunning { running: true } => {
            if pane.note_liveness() {
                inner.mark_dirty();
            }
        }
        TermEvent::CommandFinished { .. } => {
            // The process folder, for shells that report none through OSC 7 (D-SS-34).
            let pid = pane
                .terminal
                .foreground_job()
                .or_else(|| pane.terminal.child_pid());
            if let Some(path) = pid.and_then(sys::process_cwd)
                && pane.terminal.cwd().is_none()
            {
                set_cwd(inner, pane, path.to_string_lossy().into_owned());
            }
        }
        _ => {}
    }
    if let Some(ev) = status_event(event) {
        lock(&pane.status).apply(ev, inner.now(), false);
    }
    if let Some(kind) = map_event(event) {
        inner.broadcast_gui(&Control::PaneEvent {
            key: pane.key,
            event: kind,
        });
    }
    if matches!(event, TermEvent::ChildExit(_) | TermEvent::Fault(_)) {
        inner.check_lifetime();
    }
}

/// The `Pane.Procs` answer: `{"procs": [{"key", "foreground"}]}` for the known panes of `keys`.
fn pane_procs(inner: &Inner, keys: &[u64]) -> serde_json::Value {
    let panes: Vec<_> = {
        let st = lock(&inner.state);
        keys.iter()
            .filter_map(|k| st.panes.get(k).map(|p| (*k, Arc::clone(p))))
            .collect()
    };
    let procs: Vec<serde_json::Value> = panes
        .iter()
        .map(|(key, p)| serde_json::json!({ "key": key, "foreground": foreground_name(p) }))
        .collect();
    serde_json::json!({ "procs": procs })
}

/// The name of the program in the foreground of a live pane's PTY when it is not the shell
/// (`Pane.Procs`, the GUI's `close.rs` rule); `None` for an idle shell or an ended pane.
fn foreground_name(pane: &Pane) -> Option<String> {
    if pane.is_dead() {
        return None;
    }
    let pgid = pane.terminal.foreground_job()?;
    Some(sys::process_name(pgid).unwrap_or_default())
}

/// The status machine's event for a terminal event (D-SS-11); the server never knows whether a
/// pane is shown, so every event is applied as unseen and `Pane.Seen` clears the flags.
fn status_event(event: &TermEvent) -> Option<StatusEvent> {
    Some(match event {
        TermEvent::CommandRunning { running } => StatusEvent::CommandRunning { running: *running },
        TermEvent::CommandFinished { status, ran, .. } => StatusEvent::CommandFinished {
            ran: *ran,
            status: *status,
        },
        TermEvent::Bell => StatusEvent::Bell,
        TermEvent::ChildExit(_) => StatusEvent::ChildExit,
        _ => return None,
    })
}

/// Records a pane's folder; a change arms the state write.
fn set_cwd(inner: &Inner, pane: &Pane, path: String) {
    let changed = {
        let mut cwd = lock(&pane.cwd);
        let changed = cwd.as_deref() != Some(path.as_str());
        *cwd = Some(path);
        changed
    };
    if changed {
        inner.mark_dirty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn size(cols: u16, rows: u16) -> Size {
        Size { cols, rows }
    }

    #[test]
    fn spawn_inputs_are_validated() {
        let env = BTreeMap::new();
        let ok = parse_spawn(
            &serde_json::Value::Null,
            &serde_json::Value::Null,
            &env,
            size(80, 24),
        )
        .expect("defaults");
        assert_eq!((ok.2.cols, ok.2.rows), (80, 24));
        for bad in [
            size(0, 24),
            size(80, 0),
            size(MAX_DIM + 1, 24),
            size(80, MAX_DIM + 1),
        ] {
            assert!(
                parse_spawn(
                    &serde_json::Value::Null,
                    &serde_json::Value::Null,
                    &env,
                    bad
                )
                .is_err()
            );
        }
        assert!(
            parse_spawn(
                &serde_json::json!({ "command": 5 }),
                &serde_json::Value::Null,
                &env,
                size(80, 24)
            )
            .is_err()
        );
        assert!(
            parse_spawn(
                &serde_json::Value::Null,
                &serde_json::json!("nope"),
                &env,
                size(80, 24)
            )
            .is_err()
        );
        // Unknown members are ignored (builds a version apart still understand each other).
        assert!(
            parse_spawn(
                &serde_json::json!({ "future": 1 }),
                &serde_json::json!({ "x": 2 }),
                &env,
                size(80, 24)
            )
            .is_ok()
        );
    }

    #[test]
    fn environment_additions_are_checked_and_the_servers_own_keys_cannot_be_set() {
        let mut env = BTreeMap::new();
        env.insert("FOO".to_owned(), "bar".to_owned());
        env.insert("INKTERM_PANE_TOKEN".to_owned(), "guess".to_owned());
        env.insert("INKTERM_PANE_ID".to_owned(), "99".to_owned());
        env.insert("INKTERM_MUX_SOCKET".to_owned(), "/elsewhere".to_owned());
        let (opts, _, _) = parse_spawn(
            &serde_json::Value::Null,
            &serde_json::Value::Null,
            &env,
            size(80, 24),
        )
        .expect("ok");
        assert_eq!(opts.env, [("FOO".to_owned(), "bar".to_owned())]);
        for (k, v) in [("", "x"), ("A=B", "x"), ("A\0", "x"), ("A", "x\0")] {
            let mut e = BTreeMap::new();
            e.insert(k.to_owned(), v.to_owned());
            assert!(
                parse_spawn(
                    &serde_json::Value::Null,
                    &serde_json::Value::Null,
                    &e,
                    size(80, 24)
                )
                .is_err(),
                "{k:?}"
            );
        }
        let many: BTreeMap<String, String> = (0..=MAX_ENV_ENTRIES)
            .map(|i| (format!("K{i}"), String::new()))
            .collect();
        assert!(
            parse_spawn(
                &serde_json::Value::Null,
                &serde_json::Value::Null,
                &many,
                size(80, 24)
            )
            .is_err()
        );
    }

    #[test]
    fn events_map_to_the_wire_with_fixed_codes() {
        assert_eq!(map_event(&TermEvent::Bell), Some(PaneEventKind::Bell));
        assert_eq!(
            map_event(&TermEvent::Title("t".into())),
            Some(PaneEventKind::Title { title: "t".into() })
        );
        assert_eq!(
            map_event(&TermEvent::Cwd {
                host: None,
                path: "/x".into()
            }),
            Some(PaneEventKind::Cwd { cwd: "/x".into() })
        );
        assert_eq!(
            map_event(&TermEvent::CommandRunning { running: true }),
            Some(PaneEventKind::CommandRunning { running: true })
        );
        assert_eq!(
            map_event(&TermEvent::ChildExit(Some(3))),
            Some(PaneEventKind::Exit {
                status: ExitStatus {
                    code: Some(3),
                    signal: None
                }
            })
        );
        // The message of a fault is free text and never goes on the wire.
        assert_eq!(
            map_event(&TermEvent::Fault("secret text".into())),
            Some(PaneEventKind::Fault {
                code: "panic".into()
            })
        );
        assert_eq!(map_event(&TermEvent::CursorBlinkingChange), None);
    }

    #[test]
    fn concurrent_spawns_of_one_key_let_exactly_one_through() {
        let dir = tempfile::Builder::new()
            .prefix("mx")
            .tempdir()
            .expect("dir");
        let spawner: Arc<SpawnFn> = Arc::new(|req: SpawnRequest| {
            // A slow spawn widens the window between the check and the insert.
            std::thread::sleep(Duration::from_millis(150));
            Terminal::spawn_tapped(req.size, req.config, &req.options, req.wakeup, req.tap)
        });
        let Start::Started(handle) = start(Config {
            dir: dir.path().to_path_buf(),
            allowed_uid: sys::own_uid(),
            idle_grace: DEFAULT_IDLE_GRACE,
            log_path: None,
            spawner: Some(spawner),
            state: None,
        })
        .expect("start") else {
            panic!("running");
        };
        let opts = serde_json::json!({ "command": ["/bin/sh", "-c", "sleep 5"], "cwd": "/" });
        let threads: Vec<_> = (0..6)
            .map(|_| {
                let inner = Arc::clone(&handle.inner);
                let opts = opts.clone();
                std::thread::spawn(move || {
                    spawn_pane(
                        &inner,
                        1,
                        SpawnArgs {
                            key: Some(77),
                            options: &opts,
                            env: &BTreeMap::new(),
                            config: &serde_json::Value::Null,
                            size: size(80, 24),
                            resume: None,
                        },
                    )
                    .0
                })
            })
            .collect();
        let replies: Vec<Control> = threads
            .into_iter()
            .map(|t| t.join().expect("thread"))
            .collect();
        let ok = replies
            .iter()
            .filter(|r| matches!(r, Control::Ok { .. }))
            .count();
        let bad = replies
            .iter()
            .filter(|r| matches!(r, Control::Err { code, .. } if code == ErrCode::BAD_REQUEST))
            .count();
        assert_eq!((ok, bad), (1, 5), "{replies:?}");
        let st = lock(&handle.inner.state);
        assert_eq!(st.panes.len(), 1);
        assert!(st.reserved.is_empty(), "a reservation leaked");
        drop(st);
        handle.shutdown();
        let _ = handle.wait();
    }
}
