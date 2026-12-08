//! Single instance over a Unix domain socket (SPEC FR-CFG-6, SEC-7, SEC-10, SEC-11).
//!
//! **Every primary instance must call [`claim_default`] at startup** (or [`claim`] with an
//! explicit directory), however it was launched: a Finder or Dock launch included. The holder
//! of the exclusive `flock` on `$TMPDIR/inkterm-<uid>/ipc.lock` is the instance, so an instance
//! that never claims is invisible: a later `inkterm` run from a shell would take the lock and
//! start a second instance instead of sending `new_window` here. A process that cannot take
//! the lock gets [`Claim::Running`]: it is a client, connects to `ipc.sock`, sends one request
//! and exits (a Launch Services launch while an instance runs is delivered to that instance as
//! Apple Events by the system, `inkterm_macos::apple_events`, and never reaches this module). A socket
//! file found next to a lock we hold is stale (a crashed instance) and is replaced.
//!
//! Wire format: a 4-byte big-endian length, then that many bytes of JSON, at most
//! [`MAX_REQUEST`] (64 KiB). The only request is `{"verb":"new_window","cwd":...,
//! "profile":...,"command":[...]}`; unknown verbs and fields, oversized frames and invalid
//! values are rejected and the connection closed. The reply is one frame `{"ok":true}` or
//! `{"ok":false,"error":"..."}`.
//!
//! Hardening: the directory is created with mode 0700 and must be a real directory owned by
//! this uid (not a symbolic link); the socket gets mode 0600; both ends check the peer's
//! effective uid with `getpeereid` and close on a mismatch; reads and writes time out after
//! 2 s so a stuck peer cannot block the instance; every descriptor is close-on-exec (the Rust
//! standard library opens all of them with `CLOEXEC`), so shells started by Inkterm never
//! inherit the socket or the lock. Logs carry the verb and outcome, never the command or path.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Largest accepted frame body (request or reply), bytes.
pub const MAX_REQUEST: usize = 64 * 1024;
/// The one verb.
pub const VERB_NEW_WINDOW: &str = "new_window";
/// Socket file name inside the directory.
pub const SOCKET_NAME: &str = "ipc.sock";
/// Lock file name inside the directory.
pub const LOCK_NAME: &str = "ipc.lock";
/// Read / write timeout on a connection.
const IO_TIMEOUT: Duration = Duration::from_secs(2);
/// How long a client retries while the instance is starting (lock taken, not yet bound).
const CONNECT_PATIENCE: Duration = Duration::from_secs(2);
/// Longest profile name accepted.
const MAX_PROFILE: usize = 256;
/// `sun_path` of macOS holds 104 bytes including the terminating NUL.
const MAX_SOCKET_PATH: usize = 103;

/// A `new_window` request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewWindow {
    /// Working directory (absolute).
    pub cwd: Option<PathBuf>,
    /// Profile name.
    pub profile: Option<String>,
    /// Program and arguments instead of the profile's shell.
    pub command: Option<Vec<String>>,
}

impl NewWindow {
    /// The request of a CLI invocation: a relative `--working-directory` is resolved against
    /// the client's current directory, and without one the client's current directory is
    /// used (the new window opens where the command was typed).
    #[must_use]
    pub fn from_cli(
        working_directory: Option<&Path>,
        profile: Option<String>,
        command: Option<Vec<String>>,
        current_dir: &Path,
    ) -> Self {
        let cwd = match working_directory {
            Some(d) if d.is_absolute() => d.to_path_buf(),
            Some(d) => current_dir.join(d),
            None => current_dir.to_path_buf(),
        };
        Self {
            cwd: Some(cwd),
            profile,
            command,
        }
    }

    /// Checks the values (both ends call it).
    ///
    /// # Errors
    /// The reason, as sent back to the client.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(cwd) = &self.cwd {
            let s = cwd.to_str().ok_or("cwd is not UTF-8")?;
            if !cwd.is_absolute() {
                return Err("cwd must be an absolute path".into());
            }
            if s.contains('\0') {
                return Err("cwd contains NUL".into());
            }
        }
        if let Some(p) = &self.profile
            && (p.is_empty() || p.len() > MAX_PROFILE || p.chars().any(char::is_control))
        {
            return Err("invalid profile name".into());
        }
        if let Some(cmd) = &self.command {
            if cmd.is_empty() || cmd[0].is_empty() {
                return Err("command is empty".into());
            }
            if cmd.iter().any(|a| a.contains('\0')) {
                return Err("command contains NUL".into());
            }
        }
        Ok(())
    }

    fn to_wire(&self) -> Result<Wire, Error> {
        self.validate().map_err(Error::Invalid)?;
        Ok(Wire {
            verb: VERB_NEW_WINDOW.to_owned(),
            // `validate` refused non-UTF-8 paths.
            cwd: self
                .cwd
                .as_ref()
                .and_then(|c| c.to_str())
                .map(str::to_owned),
            profile: self.profile.clone(),
            command: self.command.clone(),
        })
    }
}

/// The JSON object on the wire.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    verb: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    command: Option<Vec<String>>,
}

/// The reply object.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Parses and checks one request body.
///
/// # Errors
/// The reason, as sent back to the client.
pub fn parse_request(body: &[u8]) -> Result<NewWindow, String> {
    let wire: Wire = serde_json::from_slice(body).map_err(|e| format!("bad request: {e}"))?;
    if wire.verb != VERB_NEW_WINDOW {
        return Err("unknown verb".into());
    }
    let req = NewWindow {
        cwd: wire.cwd.map(PathBuf::from),
        profile: wire.profile,
        command: wire.command,
    };
    req.validate()?;
    Ok(req)
}

/// IPC failures.
#[derive(Debug)]
pub enum Error {
    /// A system call failed.
    Io(io::Error),
    /// The directory is not a private directory of this uid (or a symbolic link).
    UnsafeDir(PathBuf),
    /// The socket path does not fit `sun_path`.
    PathTooLong(PathBuf),
    /// A frame is larger than [`MAX_REQUEST`].
    TooLarge(usize),
    /// The peer runs under another uid.
    PeerUid(u32),
    /// The request is invalid (client side) or was refused (reply from the instance).
    Invalid(String),
    /// The reply could not be parsed.
    BadReply,
    /// No instance answered within the patience window.
    NoInstance,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::UnsafeDir(p) => write!(
                f,
                "{} is not a private directory owned by this user",
                p.display()
            ),
            Self::PathTooLong(p) => write!(f, "socket path too long: {}", p.display()),
            Self::TooLarge(n) => write!(f, "frame of {n} bytes exceeds {MAX_REQUEST}"),
            Self::PeerUid(u) => write!(f, "peer runs as uid {u}"),
            Self::Invalid(m) => write!(f, "request refused: {m}"),
            Self::BadReply => write!(f, "malformed reply"),
            Self::NoInstance => write!(f, "no running instance answered"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// This process's effective uid.
fn own_uid() -> u32 {
    // SAFETY: `geteuid` has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// The peer's effective uid (`getpeereid`).
///
/// # Errors
/// The system error.
pub fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    // SAFETY: the descriptor is a connected Unix socket owned by `stream` for the duration of
    // the call; `uid` and `gid` are valid out-pointers.
    let rc = unsafe { libc::getpeereid(stream.as_raw_fd(), &raw mut uid, &raw mut gid) };
    if rc == 0 {
        Ok(uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Who sent a request: the connecting process, as the kernel reports it (`LOCAL_PEERPID`).
/// Resolved while the client still waits for its reply, because a CLI client exits right
/// after it (D121).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requester {
    /// The peer's process id; `None` when the kernel did not report one.
    pub pid: Option<u32>,
    /// The peer's executable path (or command name); `None` when it cannot be resolved.
    pub process: Option<String>,
    /// The peer's parent process id (the program that ran `inkterm`); `None` if unknown.
    pub parent_pid: Option<u32>,
    /// The parent's executable path (or command name); `None` when it cannot be resolved.
    pub parent_process: Option<String>,
}

/// The peer's process id (`getsockopt(SOL_LOCAL, LOCAL_PEERPID)`).
///
/// # Errors
/// The system error.
pub fn peer_pid(stream: &UnixStream) -> io::Result<u32> {
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: the descriptor is a connected Unix socket owned by `stream` for the duration of
    // the call; `pid` and `len` are valid out-pointers sized for `LOCAL_PEERPID`'s `pid_t`.
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &raw mut len,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    u32::try_from(pid)
        .ok()
        .filter(|p| *p > 0)
        .ok_or_else(|| io::Error::other("no peer pid"))
}

/// The peer's audit token (`getsockopt(SOL_LOCAL, LOCAL_PEERTOKEN)`); word 5 is the pid.
///
/// # Errors
/// The system error.
pub fn peer_token(stream: &UnixStream) -> io::Result<[u32; 8]> {
    let mut token = [0u32; 8];
    let mut len = std::mem::size_of::<[u32; 8]>() as libc::socklen_t;
    // SAFETY: the descriptor is a connected Unix socket owned by `stream` for the duration of
    // the call; `token` and `len` are valid out-pointers sized for an `audit_token_t`.
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERTOKEN,
            token.as_mut_ptr().cast(),
            &raw mut len,
        )
    };
    if rc == 0 {
        Ok(token)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// The requester behind `stream`: pid and process path, each `None` when unknown. The path
/// comes from the audit token, so a pid reused after the client exited is never named; if
/// the token path is unavailable only the pid is shown. The parent is best-effort and
/// pid-based (a reused parent pid can name the wrong program).
#[must_use]
pub fn requester_of(stream: &UnixStream) -> Requester {
    let name = |p: u32| {
        inkterm_macos::macos::process_path(p).or_else(|| inkterm_macos::macos::process_name(p))
    };
    let (pid, process) = match peer_token(stream) {
        Ok(token) => (
            Some(token[5]).filter(|p| *p > 0),
            inkterm_macos::macos::process_path_by_token(&token),
        ),
        Err(_) => (peer_pid(stream).ok(), None),
    };
    let parent_pid = pid.and_then(inkterm_macos::macos::parent_pid);
    Requester {
        pid,
        process,
        parent_pid,
        parent_process: parent_pid.and_then(name),
    }
}

/// `$TMPDIR/inkterm-<uid>` (`/tmp` when `TMPDIR` is unset).
#[must_use]
pub fn default_dir() -> PathBuf {
    std::env::temp_dir().join(format!("inkterm-{}", own_uid()))
}

/// Creates `dir` (mode 0700) or checks an existing one: a real directory owned by this uid;
/// group / other permission bits are removed. The directory is opened once with
/// `O_NOFOLLOW | O_DIRECTORY` and checked (`fstat`) and tightened (`fchmod`) through that
/// descriptor, so it cannot be swapped for a symbolic link between the check and the change.
///
/// # Errors
/// [`Error::UnsafeDir`] for a symbolic link, a non-directory or a foreign owner.
pub fn ensure_dir(dir: &Path) -> Result<(), Error> {
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let handle = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(dir)
    {
        Ok(f) => f,
        // A symbolic link (ELOOP) or a non-directory (ENOTDIR) in its place.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            return Err(Error::UnsafeDir(dir.to_path_buf()));
        }
        Err(e) => return Err(e.into()),
    };
    let meta = handle.metadata()?;
    if !meta.file_type().is_dir() || meta.uid() != own_uid() {
        return Err(Error::UnsafeDir(dir.to_path_buf()));
    }
    if meta.mode() & 0o077 != 0 {
        handle.set_permissions(std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn socket_path(dir: &Path) -> Result<PathBuf, Error> {
    let path = dir.join(SOCKET_NAME);
    if path.as_os_str().len() > MAX_SOCKET_PATH {
        return Err(Error::PathTooLong(path));
    }
    Ok(path)
}

/// Writes one frame.
///
/// # Errors
/// [`Error::TooLarge`] or the write error.
pub fn write_frame(w: &mut impl Write, body: &[u8]) -> Result<(), Error> {
    if body.len() > MAX_REQUEST {
        return Err(Error::TooLarge(body.len()));
    }
    let len = u32::try_from(body.len()).map_err(|_| Error::TooLarge(body.len()))?;
    w.write_all(&len.to_be_bytes())?;
    w.write_all(body)?;
    w.flush()?;
    Ok(())
}

/// Reads one frame of at most `max` bytes; an oversized length is refused before any body
/// byte is read or allocated.
///
/// # Errors
/// [`Error::TooLarge`] or the read error (including a short frame).
pub fn read_frame(r: &mut impl Read, max: usize) -> Result<Vec<u8>, Error> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > max {
        return Err(Error::TooLarge(len));
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    Ok(body)
}

/// The listening instance.
#[derive(Debug)]
pub struct Server {
    listener: UnixListener,
    path: PathBuf,
    /// Held for the life of the instance; released by the kernel on exit.
    _lock: File,
    /// The uid allowed to connect (this process's; tests substitute another).
    allowed_uid: u32,
    /// Read and write timeout of an accepted connection (`None` only in tests, D256).
    io_timeout: Option<Duration>,
}

/// Outcome of [`claim`].
#[derive(Debug)]
pub enum Claim {
    /// This process is the instance and listens.
    Primary(Server),
    /// Another process holds the instance lock.
    Running,
}

/// Tries to become the instance in `dir` (usually [`default_dir`]).
///
/// # Errors
/// Directory, lock or bind failures.
pub fn claim(dir: &Path) -> Result<Claim, Error> {
    ensure_dir(dir)?;
    let sock = socket_path(dir)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join(LOCK_NAME))?;
    // SAFETY: `flock` on a descriptor owned by `lock`, which outlives the call.
    let rc = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let e = io::Error::last_os_error();
        return if e.raw_os_error() == Some(libc::EWOULDBLOCK) {
            Ok(Claim::Running)
        } else {
            Err(e.into())
        };
    }
    // We hold the lock: any socket file left here belongs to a dead instance.
    match std::fs::symlink_metadata(&sock) {
        Ok(meta) if meta.file_type().is_dir() => return Err(Error::UnsafeDir(sock)),
        Ok(meta) => {
            if meta.file_type().is_socket() {
                tracing::info!("ipc: replacing a stale socket");
            }
            std::fs::remove_file(&sock)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let listener = UnixListener::bind(&sock)?;
    std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600))?;
    Ok(Claim::Primary(Server {
        listener,
        path: sock,
        _lock: lock,
        allowed_uid: own_uid(),
        io_timeout: Some(IO_TIMEOUT),
    }))
}

/// [`claim`] in [`default_dir`]: the call every primary instance makes at startup (see the
/// module documentation), whether it was started from a shell, Finder, the Dock or `open`.
///
/// # Errors
/// As [`claim`].
pub fn claim_default() -> Result<Claim, Error> {
    claim(&default_dir())
}

impl Server {
    /// The socket path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Accepts and answers one connection. `Ok(Some)` for a valid request (already answered
    /// `ok`), `Ok(None)` for a refused one (answered with the reason, or closed without a reply
    /// for a foreign uid).
    ///
    /// # Errors
    /// `accept` failures.
    pub fn accept_one(&self) -> io::Result<Option<NewWindow>> {
        self.accept_one_checked(&|_| Ok(()))
    }

    /// Like [`Server::accept_one`], and `check` may refuse a well-formed request (the reason
    /// goes back to the client in the reply).
    ///
    /// # Errors
    /// `accept` failures.
    pub fn accept_one_checked(
        &self,
        check: &dyn Fn(&NewWindow) -> Result<(), String>,
    ) -> io::Result<Option<NewWindow>> {
        Ok(self.accept_one_from(check)?.map(|(req, _)| req))
    }

    /// Like [`Server::accept_one_checked`], and the request comes with its [`Requester`]
    /// (resolved only for a request that carries a `command`, D121).
    ///
    /// # Errors
    /// `accept` failures.
    pub fn accept_one_from(
        &self,
        check: &dyn Fn(&NewWindow) -> Result<(), String>,
    ) -> io::Result<Option<(NewWindow, Requester)>> {
        let (mut stream, _) = self.listener.accept()?;
        Ok(self.serve(&mut stream, check))
    }

    fn serve(
        &self,
        stream: &mut UnixStream,
        check: &dyn Fn(&NewWindow) -> Result<(), String>,
    ) -> Option<(NewWindow, Requester)> {
        match peer_uid(stream) {
            Ok(uid) if uid == self.allowed_uid => {}
            Ok(uid) => {
                tracing::warn!(uid, "ipc: refused a peer of another user");
                return None;
            }
            Err(e) => {
                tracing::warn!("ipc: getpeereid: {e}");
                return None;
            }
        }
        if stream.set_read_timeout(self.io_timeout).is_err()
            || stream.set_write_timeout(self.io_timeout).is_err()
        {
            return None;
        }
        let outcome = match read_frame(stream, MAX_REQUEST) {
            Ok(body) => parse_request(&body).and_then(|req| check(&req).map(|()| req)),
            Err(Error::TooLarge(n)) => Err(format!("request of {n} bytes exceeds {MAX_REQUEST}")),
            Err(e) => {
                tracing::info!("ipc: read: {e}");
                return None;
            }
        };
        // Before the reply: the client exits right after it and its process would be gone.
        let requester = match &outcome {
            Ok(req) if req.command.is_some() => requester_of(stream),
            _ => Requester::default(),
        };
        let reply = match &outcome {
            Ok(_) => Reply {
                ok: true,
                error: None,
            },
            Err(msg) => Reply {
                ok: false,
                error: Some(msg.clone()),
            },
        };
        tracing::info!(ok = reply.ok, "ipc: {VERB_NEW_WINDOW}");
        if let Ok(body) = serde_json::to_vec(&reply) {
            let _ = write_frame(stream, &body);
        }
        outcome.ok().map(|req| (req, requester))
    }

    /// Serves forever on a background thread, handing each valid request to `sink`.
    ///
    /// # Errors
    /// Thread creation failure.
    pub fn spawn(
        self,
        sink: impl Fn(NewWindow) + Send + 'static,
    ) -> io::Result<std::thread::JoinHandle<()>> {
        self.spawn_checked(|_| Ok(()), sink)
    }

    /// Like [`Server::spawn`], and `check` may refuse a well-formed request before it is
    /// answered `ok` (the client then exits with the reason).
    ///
    /// # Errors
    /// Thread creation failure.
    pub fn spawn_checked(
        self,
        check: impl Fn(&NewWindow) -> Result<(), String> + Send + 'static,
        sink: impl Fn(NewWindow) + Send + 'static,
    ) -> io::Result<std::thread::JoinHandle<()>> {
        self.spawn_from(check, move |req, _| sink(req))
    }

    /// Like [`Server::spawn_checked`], and each request reaches `sink` with its
    /// [`Requester`] (D121).
    ///
    /// # Errors
    /// Thread creation failure.
    pub fn spawn_from(
        self,
        check: impl Fn(&NewWindow) -> Result<(), String> + Send + 'static,
        sink: impl Fn(NewWindow, Requester) + Send + 'static,
    ) -> io::Result<std::thread::JoinHandle<()>> {
        std::thread::Builder::new()
            .name("inkterm-ipc".into())
            .spawn(move || {
                loop {
                    match self.accept_one_from(&check) {
                        Ok(Some((req, requester))) => sink(req, requester),
                        Ok(None) => {}
                        Err(e) => {
                            tracing::warn!("ipc: accept: {e}");
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                }
            })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Sends `req` to the instance in `dir` (client side of the CLI) and waits for its reply.
/// Retries for up to 2 s while the instance is still starting.
///
/// # Errors
/// [`Error::NoInstance`] when nothing answers, [`Error::Invalid`] when the request is refused,
/// I/O and peer-uid failures.
pub fn send(dir: &Path, req: &NewWindow) -> Result<(), Error> {
    send_with(dir, req, Some(IO_TIMEOUT))
}

/// [`send`] with the read and write timeout of the connection as a parameter (tests pass
/// `None`, so no wait depends on a clock, D256).
fn send_with(dir: &Path, req: &NewWindow, io_timeout: Option<Duration>) -> Result<(), Error> {
    let body = serde_json::to_vec(&req.to_wire()?).map_err(|e| Error::Invalid(e.to_string()))?;
    if body.len() > MAX_REQUEST {
        return Err(Error::TooLarge(body.len()));
    }
    let sock = socket_path(dir)?;
    let deadline = Instant::now() + CONNECT_PATIENCE;
    let mut stream = loop {
        match UnixStream::connect(&sock) {
            Ok(s) => break s,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                if Instant::now() >= deadline {
                    return Err(Error::NoInstance);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.into()),
        }
    };
    let uid = peer_uid(&stream)?;
    if uid != own_uid() {
        return Err(Error::PeerUid(uid));
    }
    stream.set_read_timeout(io_timeout)?;
    stream.set_write_timeout(io_timeout)?;
    write_frame(&mut stream, &body)?;
    let reply = read_frame(&mut stream, 4096)?;
    let reply: Reply = serde_json::from_slice(&reply).map_err(|_| Error::BadReply)?;
    if reply.ok {
        Ok(())
    } else {
        Err(Error::Invalid(reply.error.unwrap_or_default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A private directory removed on drop, also on panic (`sun_path` is 104 bytes on macOS, so
    /// the prefix stays short). Declare it first in a test: it is dropped last, after the
    /// `Server` whose `Drop` removes the socket file.
    fn test_dir(name: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("ik-{name}-"))
            .tempdir()
            .unwrap()
    }

    fn primary(dir: &Path) -> Server {
        match claim(dir).unwrap() {
            Claim::Primary(s) => s,
            Claim::Running => panic!("lock already held"),
        }
    }

    /// A primary whose connections have no timeout: every wait ends on a protocol event.
    fn blocking_primary(dir: &Path) -> Server {
        let mut server = primary(dir);
        server.io_timeout = None;
        server
    }

    fn sample() -> NewWindow {
        NewWindow {
            cwd: Some(PathBuf::from("/Users/me/src")),
            profile: Some("work".into()),
            command: Some(vec!["/usr/bin/top".into(), "-o".into(), "cpu".into()]),
        }
    }

    /// Sends `req` on a client thread without timeouts.
    fn send_in_thread(dir: &Path, req: NewWindow) -> std::thread::JoinHandle<Result<(), Error>> {
        let dir = dir.to_path_buf();
        std::thread::spawn(move || send_with(&dir, &req, None))
    }

    #[test]
    fn round_trip_through_a_real_socket() {
        let tmp = test_dir("rt");
        let dir = tmp.path();
        let server = blocking_primary(dir);
        // Directory 0700, socket 0600.
        let dmode = std::fs::metadata(dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(dmode, 0o700);
        let smode = std::fs::symlink_metadata(server.path()).unwrap().mode() & 0o777;
        assert_eq!(smode, 0o600);
        // A second claimant sees the running instance.
        assert!(matches!(claim(dir).unwrap(), Claim::Running));
        let client = send_in_thread(dir, sample());
        assert_eq!(server.accept_one().unwrap(), Some(sample()));
        client.join().unwrap().unwrap();
        // The client refuses an invalid request before it connects.
        let bad = NewWindow {
            cwd: Some(PathBuf::from("relative")),
            ..NewWindow::default()
        };
        assert!(matches!(send_with(dir, &bad, None), Err(Error::Invalid(_))));
        // The server refuses an unknown verb and answers with the reason.
        let mut raw = UnixStream::connect(dir.join(SOCKET_NAME)).unwrap();
        write_frame(&mut raw, br#"{"verb":"run","command":["/bin/sh"]}"#).unwrap();
        assert_eq!(server.accept_one().unwrap(), None);
        let reply: Reply = serde_json::from_slice(&read_frame(&mut raw, 4096).unwrap()).unwrap();
        assert!(!reply.ok);
    }

    #[test]
    fn stale_socket_is_replaced() {
        let tmp = test_dir("stale");
        let dir = tmp.path();
        ensure_dir(dir).unwrap();
        // A dead instance's socket: bound, never unlinked, nobody listening.
        drop(UnixListener::bind(dir.join(SOCKET_NAME)).unwrap());
        assert!(dir.join(SOCKET_NAME).exists());
        assert!(matches!(
            UnixStream::connect(dir.join(SOCKET_NAME)).map_err(|e| e.kind()),
            Err(io::ErrorKind::ConnectionRefused)
        ));
        let server = blocking_primary(dir);
        let client = send_in_thread(dir, NewWindow::default());
        assert_eq!(server.accept_one().unwrap(), Some(NewWindow::default()));
        client.join().unwrap().unwrap();
    }

    #[test]
    fn spawn_delivers_to_the_sink() {
        let tmp = test_dir("spawn");
        let dir = tmp.path();
        let server = blocking_primary(dir);
        let (tx, rx) = mpsc::channel();
        let _h = server.spawn(move |r| tx.send(r).unwrap()).unwrap();
        send_with(dir, &sample(), None).unwrap();
        // The server thread calls the sink right after it wrote the reply.
        assert_eq!(rx.recv().unwrap(), sample());
    }

    #[test]
    fn no_instance_is_reported() {
        let tmp = test_dir("none");
        let dir = tmp.path();
        ensure_dir(dir).unwrap();
        let t = Instant::now();
        assert!(matches!(send(dir, &sample()), Err(Error::NoInstance)));
        assert!(t.elapsed() >= CONNECT_PATIENCE);
    }

    #[test]
    fn size_limit_is_enforced_before_reading_the_body() {
        // Writer side.
        let big = vec![b' '; MAX_REQUEST + 1];
        assert!(matches!(
            write_frame(&mut Vec::new(), &big),
            Err(Error::TooLarge(_))
        ));
        let mut ok = Vec::new();
        write_frame(&mut ok, &vec![b' '; MAX_REQUEST]).unwrap();
        assert_eq!(
            read_frame(&mut ok.as_slice(), MAX_REQUEST).unwrap().len(),
            MAX_REQUEST
        );
        // Reader side: a 4 GiB length is refused from the header alone.
        let header = u32::MAX.to_be_bytes();
        assert!(matches!(
            read_frame(&mut header.as_slice(), MAX_REQUEST),
            Err(Error::TooLarge(_))
        ));
        // A short body is an error, not a hang or a partial request.
        let mut short = 10u32.to_be_bytes().to_vec();
        short.extend_from_slice(b"{}");
        assert!(read_frame(&mut short.as_slice(), MAX_REQUEST).is_err());
        // Through the server: an oversized request is answered with an error.
        let tmp = test_dir("size");
        let dir = tmp.path();
        let server = blocking_primary(dir);
        let mut raw = UnixStream::connect(dir.join(SOCKET_NAME)).unwrap();
        raw.write_all(&u32::try_from(MAX_REQUEST + 1).unwrap().to_be_bytes())
            .unwrap();
        assert_eq!(server.accept_one().unwrap(), None);
        let reply: Reply = serde_json::from_slice(&read_frame(&mut raw, 4096).unwrap()).unwrap();
        assert!(!reply.ok && reply.error.unwrap().contains("exceeds"));
        // The client refuses to build an oversized request, before it connects.
        let huge = NewWindow {
            command: Some(vec!["x".repeat(MAX_REQUEST)]),
            ..NewWindow::default()
        };
        assert!(matches!(
            send_with(dir, &huge, None),
            Err(Error::TooLarge(_))
        ));
    }

    #[test]
    fn peer_uid_is_checked() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(peer_uid(&a).unwrap(), own_uid());
        // A server that only admits another uid closes without a reply and without a request.
        let tmp = test_dir("uid");
        let dir = tmp.path();
        let mut server = blocking_primary(dir);
        server.allowed_uid = own_uid().wrapping_add(1);
        let mut raw = UnixStream::connect(dir.join(SOCKET_NAME)).unwrap();
        // macOS answers EINVAL when the server already closed its end.
        let _ = write_frame(&mut raw, br#"{"verb":"new_window"}"#);
        assert_eq!(server.accept_one().unwrap(), None);
        let mut buf = Vec::new();
        assert_eq!(raw.read_to_end(&mut buf).unwrap_or(0), 0);
    }

    #[test]
    fn protocol_accepts_only_new_window() {
        assert_eq!(
            parse_request(br#"{"verb":"new_window"}"#).unwrap(),
            NewWindow::default()
        );
        let full = br#"{"verb":"new_window","cwd":"/tmp","profile":"p","command":["ls","-l"]}"#;
        assert_eq!(
            parse_request(full).unwrap(),
            NewWindow {
                cwd: Some(PathBuf::from("/tmp")),
                profile: Some("p".into()),
                command: Some(vec!["ls".into(), "-l".into()]),
            }
        );
        for bad in [
            &br#"{"verb":"quit"}"#[..],
            br#"{"verb":"new_window","extra":1}"#,
            br#"{"cwd":"/tmp"}"#,
            br#"{"verb":"new_window","cwd":"tmp"}"#,
            br#"{"verb":"new_window","command":[]}"#,
            br#"{"verb":"new_window","command":["a\u0000b"]}"#,
            br#"{"verb":"new_window","profile":"a\nb"}"#,
            br#"{"verb":"new_window","command":"ls"}"#,
            br"not json",
            br"",
        ] {
            assert!(
                parse_request(bad).is_err(),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
        // Serialisation round trip.
        let body = serde_json::to_vec(&sample().to_wire().unwrap()).unwrap();
        assert_eq!(parse_request(&body).unwrap(), sample());
    }

    #[test]
    fn directory_checks() {
        let tmp = test_dir("dir");
        let dir = tmp.path().join("d");
        ensure_dir(&dir).unwrap();
        // Loose permissions are tightened.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        ensure_dir(&dir).unwrap();
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        // A symbolic link in its place is refused.
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(matches!(ensure_dir(&link), Err(Error::UnsafeDir(_))));
        assert!(matches!(claim(&link), Err(Error::UnsafeDir(_))));
        // So is a regular file.
        let file = tmp.path().join("file");
        std::fs::write(&file, b"x").unwrap();
        assert!(matches!(ensure_dir(&file), Err(Error::UnsafeDir(_))));
        // A path that does not fit sun_path is refused.
        let long = tmp.path().join("d".repeat(120));
        assert!(matches!(socket_path(&long), Err(Error::PathTooLong(_))));
    }

    #[test]
    fn cli_request_resolves_the_working_directory() {
        let here = Path::new("/Users/me");
        assert_eq!(
            NewWindow::from_cli(Some(Path::new("src")), None, None, here).cwd,
            Some(PathBuf::from("/Users/me/src"))
        );
        assert_eq!(
            NewWindow::from_cli(Some(Path::new("/tmp")), None, None, here).cwd,
            Some(PathBuf::from("/tmp"))
        );
        assert_eq!(
            NewWindow::from_cli(None, None, None, here).cwd,
            Some(here.to_path_buf())
        );
    }
}
