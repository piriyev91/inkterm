//! The GUI side of the transport (WP-SS5a): find the server or start it (D-SS-2, D-SS-56), the
//! crash-loop cap (D-SS-57), the handshake (D-SS-17) and a control connection that matches
//! replies to request ids and hands server pushes (`PaneEvent`, `PaneFacts`, `Bye`) to a
//! callback. No GUI type appears here, so the whole path is tested against the real server
//! binary without a window.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use inkterm_mux_proto::{
    ClientKind, Control, Decoder, Facts, Incoming, PROTO_MAX, PROTO_MIN, PaneEventKind,
    RefuseReason, decode_control,
};

use crate::dir::{DirError, SOCKET_NAME, resolve_dir};
use crate::sys;

/// Respawns allowed in [`RESPAWN_WINDOW`] after the first start of a run (D-SS-57).
pub const MAX_RESPAWNS: usize = 3;
/// The window of [`MAX_RESPAWNS`].
pub const RESPAWN_WINDOW: Duration = Duration::from_secs(60);
/// How long the handshake may take before the server counts as hung.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// The crash-loop cap of one GUI run (D-SS-57): the first start is free, then at most
/// [`MAX_RESPAWNS`] in any [`RESPAWN_WINDOW`]. Once refused, every later start of the run is
/// refused too: the run stays monolithic until the next launch.
#[derive(Debug, Default)]
pub struct StartBudget {
    first_done: bool,
    respawns: Vec<Instant>,
    exhausted: bool,
}

impl StartBudget {
    /// Whether one more server start is allowed at `now`; an allowed start is counted.
    pub fn take(&mut self, now: Instant) -> bool {
        if self.exhausted {
            return false;
        }
        if !self.first_done {
            self.first_done = true;
            return true;
        }
        self.respawns
            .retain(|t| now.saturating_duration_since(*t) < RESPAWN_WINDOW);
        if self.respawns.len() >= MAX_RESPAWNS {
            self.exhausted = true;
            return false;
        }
        self.respawns.push(now);
        true
    }

    /// The cap was reached in this run.
    #[must_use]
    pub fn exhausted(&self) -> bool {
        self.exhausted
    }
}

/// Where the server is and how to start it.
#[derive(Debug, Clone)]
pub struct Endpoint {
    /// The server directory (D-SS-3).
    pub dir: PathBuf,
    /// The `inkterm-mux` binary.
    pub exe: PathBuf,
    /// `INKTERM_MUX_DIR` handed to a started server (it resolves the same directory).
    pub dir_override: Option<PathBuf>,
    /// More variables for a started server (tests: `INKTERM_MUX_IDLE_GRACE_MS`). Every other
    /// variable of the GUI is withheld: the server builds its own environment (D-SS-46).
    pub extra_env: Vec<(OsString, OsString)>,
}

impl Endpoint {
    /// The endpoint the server itself would choose: `dir_override`, else the default directory
    /// of this user's account record (not `$HOME`, so the GUI and the server agree).
    ///
    /// # Errors
    /// No account record, or no directory whose socket path fits.
    pub fn resolve(exe: PathBuf, dir_override: Option<PathBuf>) -> Result<Self, DirError> {
        let uid = sys::own_uid();
        let home = sys::account(uid)
            .map(|a| a.home)
            .ok_or_else(|| DirError::Io(io::Error::other("no account record")))?;
        let tmp = sys::user_temp_dir();
        let dir = resolve_dir(dir_override.clone(), &home, tmp.as_deref(), uid)?;
        Ok(Self {
            dir,
            exe,
            dir_override,
            extra_env: Vec::new(),
        })
    }

    /// The control socket.
    #[must_use]
    pub fn socket(&self) -> PathBuf {
        self.dir.join(SOCKET_NAME)
    }

    /// Starts a server (D-SS-2): `inkterm-mux --detach` with an empty environment, stdio on
    /// `/dev/null`, working directory `/`, the default `QoS`. Returns when the middle process of the
    /// double fork has exited (it is reaped here, so no zombie stays), which is after the new
    /// server bound its socket or gave up. `Ok(true)`: a server serves now.
    ///
    /// # Errors
    /// The binary could not be run.
    pub fn start_server(&self) -> io::Result<bool> {
        let mut cmd = Command::new(&self.exe);
        cmd.arg("--detach")
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(dir) = &self.dir_override {
            cmd.env("INKTERM_MUX_DIR", dir);
        }
        for (k, v) in &self.extra_env {
            cmd.env(k, v);
        }
        Ok(cmd.status()?.success())
    }
}

/// The server's answer to `Hello`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Welcome {
    /// Negotiated protocol.
    pub proto: u32,
    /// Server build string.
    pub build: String,
    /// Server pid.
    pub server_pid: u32,
    /// Server start time, unix seconds.
    pub started: u64,
    /// Capability names.
    pub caps: Vec<String>,
}

/// A connection the server welcomed, with whatever it already sent after `Welcome`.
#[derive(Debug)]
pub struct Welcomed {
    /// The connection.
    pub stream: UnixStream,
    /// The server's `Welcome`.
    pub welcome: Welcome,
    decoder: Decoder,
}

/// Why no session is available.
#[derive(Debug)]
pub enum ConnectError {
    /// The crash-loop cap refused another start (D-SS-57).
    Exhausted,
    /// The server refused the handshake (`Refuse { reason }`).
    Refused(String),
    /// A server of an older Inkterm runs: its protocols all lie below this build's (D-SS-39).
    /// `pid` is the socket peer's (0 when unknown).
    OldServer {
        /// The server's pid.
        pid: i32,
        /// The newest protocol it speaks.
        proto_max: u32,
    },
    /// The socket belongs to another user.
    ForeignPeer(u32),
    /// The server closed or sent something else than `Welcome` / `Refuse`.
    Protocol(String),
    /// The directory cannot be used.
    Dir(DirError),
    /// Any other I/O failure.
    Io(io::Error),
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exhausted => write!(f, "the session server keeps stopping"),
            Self::Refused(r) => write!(f, "the session server refused this client: {r}"),
            Self::OldServer { pid, proto_max } => write!(
                f,
                "the session server (pid {pid}, protocol {proto_max}) is from an older Inkterm"
            ),
            Self::ForeignPeer(uid) => write!(f, "the session socket belongs to uid {uid}"),
            Self::Protocol(m) => write!(f, "session server protocol: {m}"),
            Self::Dir(e) => write!(f, "{e}"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ConnectError {}

impl From<io::Error> for ConnectError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Connects to the server of `ep`, starting one while none answers and `budget` allows it, and
/// says `Hello` as a `gui` client. Each start waits for the started server's report, so there
/// is no retry timer: a start whose server does not come up counts against the budget and the
/// next attempt starts again (AC-1.8: a server that dies at once is started 4 times).
///
/// # Errors
/// See [`ConnectError`].
pub fn connect(
    ep: &Endpoint,
    budget: &mut StartBudget,
    build: &str,
) -> Result<Welcomed, ConnectError> {
    connect_as(ep, budget, build, ClientKind::Gui)
}

/// [`connect`] with another client kind (`note`, FR-SS-7).
///
/// # Errors
/// See [`ConnectError`].
pub fn connect_as(
    ep: &Endpoint,
    budget: &mut StartBudget,
    build: &str,
    kind: ClientKind,
) -> Result<Welcomed, ConnectError> {
    loop {
        match UnixStream::connect(ep.socket()) {
            Ok(stream) => return handshake(stream, build, kind),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                if !budget.take(Instant::now()) {
                    return Err(ConnectError::Exhausted);
                }
                // The exit status is advisory: the next connect decides.
                let _ = ep.start_server()?;
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// `Hello` -> `Welcome` / `Refuse` on a fresh connection (D-SS-17), after checking that the
/// peer runs as this user.
///
/// # Errors
/// See [`ConnectError`].
pub fn handshake(
    mut stream: UnixStream,
    build: &str,
    kind: ClientKind,
) -> Result<Welcomed, ConnectError> {
    let peer = sys::peer_uid(&stream)?;
    if peer != sys::own_uid() {
        return Err(ConnectError::ForeignPeer(peer));
    }
    // Read now: after a `Refuse` the server closes, and macOS then fails socket options.
    let peer_pid = sys::peer_pid(&stream).unwrap_or(0);
    write_control(
        &mut stream,
        &Control::Hello {
            proto_min: PROTO_MIN,
            proto_max: PROTO_MAX,
            build: build.to_owned(),
            kind,
        },
    )?;
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
    let mut decoder = Decoder::new();
    let first = read_control(&mut stream, &mut decoder)?;
    if matches!(first, Some(Control::Welcome { .. })) {
        stream.set_read_timeout(None)?;
    }
    match first {
        Some(Control::Welcome {
            proto,
            build,
            server_pid,
            started,
            caps,
        }) => Ok(Welcomed {
            stream,
            welcome: Welcome {
                proto,
                build,
                server_pid,
                started,
                caps,
            },
            decoder,
        }),
        Some(Control::Refuse {
            reason, proto_max, ..
        }) => Err(refused(peer_pid, reason, proto_max)),
        Some(other) => Err(ConnectError::Protocol(format!(
            "expected Welcome, got {other:?}"
        ))),
        None => Err(ConnectError::Protocol("closed before Welcome".into())),
    }
}

/// A `Refuse`: [`ConnectError::OldServer`] when the server speaks only protocols older than
/// this build's, else [`ConnectError::Refused`].
fn refused(pid: i32, reason: String, proto_max: u32) -> ConnectError {
    if reason == RefuseReason::NoCommonProtocol.as_str() && proto_max < PROTO_MIN {
        ConnectError::OldServer { pid, proto_max }
    } else {
        ConnectError::Refused(reason)
    }
}

/// Restart Sessions (D-SS-39, D-SS-88): `SIGTERM` to the old server `pid` (what a logout does:
/// panes hung up, the state kept for a cold restore), then waits up to `wait` for it to end.
/// `true` when it is gone.
#[must_use]
pub fn stop_old_server(pid: i32, wait: Duration) -> bool {
    let Ok(upid) = u32::try_from(pid) else {
        return false;
    };
    if pid <= 1 || upid == std::process::id() {
        return false;
    }
    // The pid was read at the refused handshake, maybe minutes ago behind the alerts: the
    // server may have ended and the pid gone to another program since. Only an `inkterm-mux`
    // gets the signal; any other name means the old server is gone.
    match sys::process_name(upid) {
        Some(name) if name == "inkterm-mux" => {}
        _ => return true,
    }
    match sys::terminate(pid) {
        Ok(true) => {}
        Ok(false) => return true,
        Err(_) => return false,
    }
    let end = Instant::now() + wait;
    while Instant::now() < end {
        if !sys::exists(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// One request on a fresh connection of `kind`, without starting a server (the note shim,
/// D-SS-49): connect, handshake, send `msg`, read one reply. `timeout` bounds each read and
/// write.
///
/// # Errors
/// See [`ConnectError`].
pub fn send_once(
    socket: &Path,
    kind: ClientKind,
    msg: &Control,
    timeout: Duration,
) -> Result<Option<Control>, ConnectError> {
    let stream = UnixStream::connect(socket)?;
    stream.set_write_timeout(Some(timeout))?;
    let mut w = handshake(stream, crate::server::BUILD, kind)?;
    w.stream.set_read_timeout(Some(timeout))?;
    write_control(&mut w.stream, msg)?;
    Ok(read_control(&mut w.stream, &mut w.decoder)?)
}

fn write_control(stream: &mut UnixStream, msg: &Control) -> io::Result<()> {
    let mut buf = Vec::new();
    msg.to_frame()
        .and_then(|f| f.encode(&mut buf))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    stream.write_all(&buf)
}

/// The next control message; `None` at the end of the stream. Messages of unknown kinds are
/// skipped (additive protocol, D-SS-17).
fn read_control(stream: &mut UnixStream, dec: &mut Decoder) -> io::Result<Option<Control>> {
    let mut buf = [0u8; 16 * 1024];
    loop {
        match dec.next_frame() {
            Ok(Some(f)) => match decode_control(&f.payload) {
                Ok(Incoming::Message(m)) => return Ok(Some(m)),
                Ok(Incoming::Unsupported { .. }) => continue,
                Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
            },
            Ok(None) => {}
            Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
        }
        let n = stream.read(&mut buf)?;
        if n == 0 {
            return Ok(None);
        }
        dec.push(&buf[..n]);
    }
}

/// A server message that is not a reply.
#[derive(Debug, Clone, PartialEq)]
pub enum Push {
    /// `PaneEvent`.
    Event {
        /// Pane key.
        key: u64,
        /// What happened.
        event: PaneEventKind,
    },
    /// `PaneFacts`.
    Facts {
        /// Pane key.
        key: u64,
        /// The changed facts.
        facts: Facts,
    },
    /// `Bye { reason }`: the server ends this connection (`replaced`: a newer GUI took over,
    /// D-SS-54).
    Bye(String),
    /// The connection ended (after a `Bye`, or the server went away). Always the last push.
    Closed,
}

/// Why a request got no reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    /// The connection is closed.
    Closed,
    /// No reply within the given time.
    Timeout,
}

type Pending = Arc<Mutex<HashMap<u64, mpsc::SyncSender<Control>>>>;

/// A live control connection of a GUI: requests with ids, replies routed back to the caller,
/// pushes delivered on the reader thread `mux-control`.
pub struct ControlClient {
    writer: Mutex<UnixStream>,
    next_id: AtomicU64,
    pending: Pending,
    welcome: Welcome,
    reader: Option<JoinHandle<()>>,
}

impl fmt::Debug for ControlClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ControlClient")
            .field("welcome", &self.welcome)
            .finish_non_exhaustive()
    }
}

impl ControlClient {
    /// Wraps a welcomed connection. `on_push` runs on the reader thread for every push, in
    /// order, and once more with [`Push::Closed`] at the end; it must not block for long.
    ///
    /// # Errors
    /// The stream could not be cloned or the thread not started.
    pub fn new(conn: Welcomed, on_push: impl Fn(Push) + Send + 'static) -> io::Result<Self> {
        let Welcomed {
            stream,
            welcome,
            decoder,
        } = conn;
        let mut read = stream.try_clone()?;
        let pending: Pending = Arc::default();
        let thread_pending = Arc::clone(&pending);
        let reader = std::thread::Builder::new()
            .name("mux-control".into())
            .spawn(move || {
                let mut dec = decoder;
                while let Ok(Some(msg)) = read_control(&mut read, &mut dec) {
                    match msg {
                        Control::Ok { id, .. } | Control::Err { id, .. } => {
                            let waiter = thread_pending.lock().ok().and_then(|mut p| p.remove(&id));
                            if let Some(tx) = waiter {
                                let _ = tx.try_send(msg);
                            }
                        }
                        Control::PaneEvent { key, event } => on_push(Push::Event { key, event }),
                        Control::PaneFacts { key, facts } => on_push(Push::Facts { key, facts }),
                        Control::Bye { reason } => on_push(Push::Bye(reason)),
                        // Anything else from a server is ignored (additive protocol).
                        _ => {}
                    }
                }
                // Waiters see a closed channel at once.
                if let Ok(mut p) = thread_pending.lock() {
                    p.clear();
                }
                on_push(Push::Closed);
            })?;
        Ok(Self {
            writer: Mutex::new(stream),
            next_id: AtomicU64::new(1),
            pending,
            welcome,
            reader: Some(reader),
        })
    }

    /// The server's `Welcome`.
    #[must_use]
    pub fn welcome(&self) -> &Welcome {
        &self.welcome
    }

    /// Sends a request built from a fresh id and waits up to `timeout` for its `Ok` / `Err`.
    ///
    /// # Errors
    /// [`RequestError::Closed`] when the connection is gone, [`RequestError::Timeout`].
    pub fn request(
        &self,
        build: impl FnOnce(u64) -> Control,
        timeout: Duration,
    ) -> Result<Control, RequestError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(1);
        self.pending
            .lock()
            .map_err(|_| RequestError::Closed)?
            .insert(id, tx);
        let sent = self
            .writer
            .lock()
            .map_err(|_| RequestError::Closed)
            .and_then(|mut w| write_control(&mut w, &build(id)).map_err(|_| RequestError::Closed));
        if let Err(e) = sent {
            self.forget(id);
            return Err(e);
        }
        match rx.recv_timeout(timeout) {
            Ok(reply) => Ok(reply),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.forget(id);
                Err(RequestError::Timeout)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(RequestError::Closed),
        }
    }

    /// Sends a request built from a fresh id without waiting: its reply is dropped. For
    /// requests whose answer changes nothing here (`Pane.Kill` of a closed pane, `Pane.Config`).
    /// Returns `false` when the connection is gone.
    pub fn send_request(&self, build: impl FnOnce(u64) -> Control) -> bool {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.writer
            .lock()
            .is_ok_and(|mut w| write_control(&mut w, &build(id)).is_ok())
    }

    fn forget(&self, id: u64) {
        if let Ok(mut p) = self.pending.lock() {
            p.remove(&id);
        }
    }

    /// Closes the connection (the server keeps every pane); the reader ends with
    /// [`Push::Closed`].
    pub fn close(&self) {
        if let Ok(w) = self.writer.lock() {
            let _ = w.shutdown(std::net::Shutdown::Both);
        }
    }
}

impl Drop for ControlClient {
    fn drop(&mut self) {
        self.close();
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
    }
}

/// The server binary beside `gui_exe` (`Contents/MacOS/inkterm-mux` in the bundle, the cargo
/// target directory in development).
#[must_use]
pub fn sibling_exe(gui_exe: &Path) -> PathBuf {
    gui_exe.with_file_name("inkterm-mux")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_start_and_three_respawns_in_a_minute_then_none_for_the_run() {
        let t0 = Instant::now();
        let mut b = StartBudget::default();
        let starts = (0..10)
            .filter(|i| b.take(t0 + Duration::from_millis(i * 10)))
            .count();
        assert_eq!(starts, 4);
        assert!(b.exhausted());
        // Latched: even long after the window, the run stays without a server.
        assert!(!b.take(t0 + Duration::from_secs(600)));
    }

    #[test]
    fn respawns_older_than_the_window_do_not_count() {
        let t0 = Instant::now();
        let mut b = StartBudget::default();
        assert!(b.take(t0));
        for i in 0..6u64 {
            // One respawn every 25 s: never more than 3 within 60 s.
            let ok = b.take(t0 + Duration::from_secs(25 * (i + 1)));
            assert!(ok, "respawn {i} was refused");
        }
        assert!(!b.exhausted());
    }
}
