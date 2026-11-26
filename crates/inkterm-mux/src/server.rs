//! The server: accept loop, client registry, lifetime (D-SS-4), takeover (D-SS-54), pane table,
//! spawn and kill, pane events (WP-SS3 scope: no model, no state file, no agent notes).
//!
//! Threads, no timers: an accept thread, one thread per connection (plus a writer thread per
//! data connection) and one event thread for all panes. Everything blocks; nothing polls on a
//! clock (D-SS-23). Lock order: `State` before a pane's locks is never taken together; the
//! pane lock rules are in `pane.rs`.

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
    PROTO_MAX, PROTO_MIN, PaneEventKind, Size, answer_hello, decode_control,
};
use inkterm_term::{OutputTap, PtyOptions, TermEvent, TermSize, Terminal, TerminalConfig};

use crate::dir::{self, Claim, DirError};
use crate::log::Log;
use crate::pane::{Hub, Pane, Sub, run_writer};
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
const ACCEPT_BACKOFF: Duration = Duration::from_millis(50);
/// Pause between retries while a pane's input queue is full (only while blocked).
const INPUT_RETRY: Duration = Duration::from_millis(5);
/// Default idle grace (D-SS-74).
pub const DEFAULT_IDLE_GRACE: Duration = Duration::from_secs(30);
/// Sentinel key that stops the event thread.
const STOP_EVENTS: u64 = u64::MAX;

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
}

/// Why the server stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// No live pane and no client (D-SS-4).
    Empty,
    /// `SIGTERM` or an explicit [`Handle::shutdown`]: every pane was hung up.
    Terminated,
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
        *lock(&self.inner.reason)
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

struct Inner {
    socket_path: PathBuf,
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
    events: Sender<u64>,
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
    let inner = Arc::new(Inner {
        socket_path,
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
            next_key: 1,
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
        let (panes, conns) = {
            let st = lock(&self.state);
            (
                st.panes.values().cloned().collect::<Vec<_>>(),
                st.conns.values().cloned().collect::<Vec<_>>(),
            )
        };
        if reason == StopReason::Terminated {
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
        let _ = self.events.send(STOP_EVENTS);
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
    for incoming in listener.incoming() {
        if inner.stopping.load(Ordering::Acquire) {
            break;
        }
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
    let answer = answer_hello(
        &hello,
        PROTO_MIN,
        PROTO_MAX,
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

fn err(id: u64, code: &str) -> Control {
    Control::Err {
        id,
        code: code.to_owned(),
    }
}

/// Answers one request; `false` closes the connection.
fn handle_request(inner: &Arc<Inner>, conn: &Arc<Conn>, kind: ClientKind, msg: Control) -> bool {
    if kind == ClientKind::Note {
        // An interface limit (D-SS-26, FR-SS-7): a note client may send `Agent.Note` only.
        return match msg {
            Control::AgentNote {
                id, pane, token, ..
            } => {
                let known = lock(&inner.state).panes.get(&pane).cloned();
                let reply = match known {
                    Some(p) if token.matches(p.token()) => err(id, ErrCode::UNSUPPORTED),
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
        };
    }
    match msg {
        Control::PaneSpawn {
            id,
            key,
            options,
            env,
            config,
            size,
            ..
        } => {
            let (reply, fault) = spawn_pane(inner, id, key, &options, &env.0, &config, size);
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
                Control::Ok {
                    id,
                    data: serde_json::Value::Null,
                }
            })
        }
        // Later packages: model (WP-SS4), `Pane.Procs` / `Pane.Config` / `Pane.Seen` / shutdown /
        // freeze (WP-SS6, WP-SS7). Answered, never fatal (D-SS-16).
        Control::ModelGet { id }
        | Control::ModelPut { id, .. }
        | Control::PaneProcs { id, .. }
        | Control::PaneConfig { id, .. }
        | Control::PaneSeen { id, .. }
        | Control::ServerShutdown { id, .. }
        | Control::ServerFreeze { id } => conn.send(&err(id, ErrCode::UNSUPPORTED)),
        // `Agent.Note` is for `kind = note` only; the rest are server-to-client messages.
        Control::AgentNote { id, .. } => conn.send(&err(id, ErrCode::BAD_REQUEST)),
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
    Ok((opts, cfg, TermSize::new(size.rows, size.cols)))
}

fn spawn_pane(
    inner: &Arc<Inner>,
    id: u64,
    key: Option<u64>,
    options: &serde_json::Value,
    env: &std::collections::BTreeMap<String, String>,
    config: &serde_json::Value,
    size: Size,
) -> (Control, Option<(u64, &'static str)>) {
    let Ok((opts, cfg, term_size)) = parse_spawn(options, config, env, size) else {
        return (err(id, ErrCode::BAD_REQUEST), None);
    };
    let key = {
        let mut st = lock(&inner.state);
        let live = st.panes.len() + st.reserved.len();
        let key = key.unwrap_or(st.next_key);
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
    let result = spawn_reserved(inner, id, key, opts, cfg, term_size);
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
    let hub = Hub::new(term_size.cols, term_size.rows);
    let tx = inner.events.clone();
    let request = SpawnRequest {
        size: term_size,
        config: cfg,
        options: opts,
        wakeup: Box::new(move || {
            let _ = tx.send(key);
        }),
        tap: Arc::clone(&hub) as Arc<dyn OutputTap>,
    };
    let Ok(terminal) = (inner.spawner)(request) else {
        return fault(ErrCode::FAULT_SPAWN_FAILED);
    };
    let pane = Arc::new(Pane::new(key, terminal, hub, token));
    lock(&inner.state).panes.insert(key, pane);
    inner.log.line(format_args!("pane spawned key={key}"));
    (reply, None)
}

/// Hangs a pane up and removes it; `false` when there is no such pane.
fn kill_pane(inner: &Arc<Inner>, key: u64) -> bool {
    let Some(pane) = lock(&inner.state).panes.remove(&key) else {
        return false;
    };
    hangup(&pane);
    pane.hub.finish(
        ExitStatus {
            code: None,
            signal: Some(libc::SIGHUP),
        },
        true,
    );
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

fn event_loop(inner: &Arc<Inner>, rx: &Receiver<u64>) {
    while let Ok(key) = rx.recv() {
        if key == STOP_EVENTS {
            break;
        }
        let Some(pane) = lock(&inner.state).panes.get(&key).cloned() else {
            continue;
        };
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
        TermEvent::CommandFinished { status, .. } => {
            PaneEventKind::CommandFinished { exit: *status }
        }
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
            pane.hub.finish(
                ExitStatus {
                    code: *code,
                    signal: None,
                },
                false,
            );
            inner
                .log
                .line(format_args!("pane exit key={} code={code:?}", pane.key));
        }
        TermEvent::Fault(_) => {
            pane.mark_dead();
            pane.hub.finish(ExitStatus::default(), false);
            inner.log.line(format_args!(
                "pane fault key={} code={}",
                pane.key,
                ErrCode::FAULT_PANIC
            ));
        }
        _ => {}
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
                        Some(77),
                        &opts,
                        &BTreeMap::new(),
                        &serde_json::Value::Null,
                        size(80, 24),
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
