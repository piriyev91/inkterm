//! The audited `unsafe` of the server (D-SS-30): peer credentials, the account record, the
//! per-user temp directory, the process environment and signal handlers. Everything else in
//! the crate is safe code (`flock`, `kill` and `setsid`-class calls go through `rustix`).

use std::ffi::{CStr, OsStr, OsString};
use std::io;
use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// This process's effective uid.
#[must_use]
pub fn own_uid() -> u32 {
    // SAFETY: `geteuid` has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// The peer's effective uid (`getpeereid`, D-SS-24).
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

/// The pid of the process at the other end of a connected Unix socket (`LOCAL_PEERPID`).
///
/// # Errors
/// The `getsockopt` failure.
pub fn peer_pid(stream: &UnixStream) -> io::Result<i32> {
    let mut pid: libc::pid_t = 0;
    let mut len = libc::socklen_t::try_from(std::mem::size_of::<libc::pid_t>()).unwrap_or(4);
    // SAFETY: the descriptor is a connected Unix socket owned by `stream`; `pid` and `len` are
    // valid out-pointers of the sizes passed.
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &raw mut len,
        )
    };
    if rc == 0 {
        Ok(pid)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Sends `SIGTERM` to `pid`; `Ok(false)` when no such process exists.
///
/// # Errors
/// The `kill` failure other than `ESRCH` (`EPERM`: not this user's process).
pub fn terminate(pid: i32) -> io::Result<bool> {
    // SAFETY: `kill` has no memory preconditions.
    if unsafe { libc::kill(pid, libc::SIGTERM) } == 0 {
        return Ok(true);
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::ESRCH) {
        Ok(false)
    } else {
        Err(e)
    }
}

/// Whether a process `pid` exists (signal 0).
#[must_use]
pub fn exists(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    let rc = unsafe { libc::kill(pid, 0) };
    rc == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// The account record of a uid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Login name.
    pub user: String,
    /// Home directory.
    pub home: PathBuf,
    /// Login shell.
    pub shell: String,
}

/// The account of `uid` from the directory service (`getpwuid_r`), never from the environment
/// (D-SS-46).
#[must_use]
pub fn account(uid: u32) -> Option<Account> {
    // SAFETY: `sysconf` only reads a system limit.
    let hint = unsafe { libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX) };
    let size = usize::try_from(hint)
        .ok()
        .filter(|n| *n > 0)
        .unwrap_or(16 * 1024);
    let mut buf = vec![0 as libc::c_char; size];
    // SAFETY: an all-zero `passwd` is a valid out-parameter for `getpwuid_r`.
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut result: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: `pwd`, `buf` and `result` are valid for the whole call and `buf.len()` is its
    // real size; on success the string pointers of `pwd` point into `buf`.
    let rc = unsafe {
        libc::getpwuid_r(
            uid,
            &raw mut pwd,
            buf.as_mut_ptr(),
            buf.len(),
            &raw mut result,
        )
    };
    if rc != 0 || result.is_null() {
        return None;
    }
    let text = |p: *const libc::c_char| -> Option<OsString> {
        if p.is_null() {
            return None;
        }
        // SAFETY: a non-null string pointer of a successful `getpwuid_r` is NUL-terminated and
        // lives in `buf`, which is still alive here.
        let bytes = unsafe { CStr::from_ptr(p) }.to_bytes().to_vec();
        Some(OsString::from_vec(bytes))
    };
    let user = text(pwd.pw_name)?.into_string().ok()?;
    let home = PathBuf::from(text(pwd.pw_dir)?);
    let shell = text(pwd.pw_shell)?.into_string().ok()?;
    Some(Account { user, home, shell })
}

/// The per-user temporary directory (`confstr(_CS_DARWIN_USER_TEMP_DIR)`), the `$TMPDIR` of a
/// login session, without a trailing slash (D-SS-46).
#[must_use]
pub fn user_temp_dir() -> Option<PathBuf> {
    let mut buf = vec![0u8; 1024];
    // SAFETY: `buf` is valid for `buf.len()` bytes; `confstr` writes at most that many,
    // NUL-terminated, and returns the length it needed (including the NUL).
    let needed = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    if needed == 0 || needed > buf.len() {
        return None;
    }
    buf.truncate(needed - 1);
    while buf.len() > 1 && buf.last() == Some(&b'/') {
        buf.pop();
    }
    Some(PathBuf::from(OsString::from_vec(buf)))
}

/// Set once the environment was replaced; a second call is refused.
static ENV_REPLACED: AtomicBool = AtomicBool::new(false);

/// Replaces the whole process environment with `vars` (D-SS-46: an empty environment plus an
/// allow-list). Every child the server starts inherits it. Runs at most once; later calls do
/// nothing and return `false`.
///
/// Contract, NOT mechanically verified: call it only from `run_main`, before this process has
/// started any thread. `run_main` runs `getpwuid_r`, `confstr` and `launchctl` (a child process
/// polled with `try_wait`, no helper thread) first and starts its first thread only after this
/// call, so the process is single-threaded here. It is crate-private for that reason.
pub(crate) fn replace_environment_once(vars: &[(String, String)]) -> bool {
    if ENV_REPLACED.swap(true, Ordering::AcqRel) {
        return false;
    }
    let old: Vec<OsString> = std::env::vars_os().map(|(k, _)| k).collect();
    for key in old {
        // SAFETY: single-threaded by the contract above (no other thread reads or writes the
        // environment concurrently).
        unsafe { std::env::remove_var(&key) };
    }
    for (key, value) in vars {
        if key.is_empty() || key.contains(['=', '\0']) || value.contains('\0') {
            continue;
        }
        // SAFETY: as above.
        unsafe { std::env::set_var(OsStr::new(key), OsStr::new(value)) };
    }
    true
}

/// Raises the soft limit on open descriptors toward `min(hard, 10240)` (a pane costs about 5
/// descriptors, a connection 3). Returns the soft limit in force afterwards.
#[must_use]
pub fn raise_nofile_limit() -> Option<u64> {
    let mut lim = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `lim` is a valid out-pointer for `getrlimit`.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut lim) } != 0 {
        return None;
    }
    let want = lim.rlim_max.min(10_240);
    if lim.rlim_cur < want {
        let new = libc::rlimit {
            rlim_cur: want,
            rlim_max: lim.rlim_max,
        };
        // SAFETY: `new` is a valid, initialised `rlimit`; raising the soft limit up to the hard
        // limit is always permitted.
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raw const new) } == 0 {
            return Some(want);
        }
    }
    Some(lim.rlim_cur)
}

static SIGNAL_FD: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(sig: libc::c_int) {
    // `write` can set errno; the interrupted code may be in the middle of using it.
    // SAFETY: `__error` returns the calling thread's errno slot, always valid.
    let saved = unsafe { *libc::__error() };
    let fd = SIGNAL_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        let byte = u8::try_from(sig).unwrap_or(0);
        // SAFETY: `write` is async-signal-safe; `fd` is the write end of the signal pipe,
        // which stays open for the life of the process; the pointer is to one valid byte.
        unsafe { libc::write(fd, (&raw const byte).cast(), 1) };
    }
    // SAFETY: as above.
    unsafe { *libc::__error() = saved };
}

extern "C" fn on_hup(_sig: libc::c_int) {}

fn install(sig: libc::c_int, handler: extern "C" fn(libc::c_int)) -> io::Result<()> {
    // SAFETY: an all-zero `sigaction` is valid; the fields set below make it a plain handler.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = handler as usize;
    action.sa_flags = libc::SA_RESTART;
    // SAFETY: `sa_mask` is a valid out-pointer for `sigemptyset`.
    unsafe { libc::sigemptyset(&raw mut action.sa_mask) };
    // SAFETY: `action` is fully initialised and `handler` is an async-signal-safe function.
    // A handler (not `SIG_IGN`) so that it is reset to the default on `exec`: a pane's shell
    // must still receive the `SIGHUP` that ends it.
    let rc = unsafe { libc::sigaction(sig, &raw const action, std::ptr::null_mut()) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// `SIGTERM` and `SIGINT` are reported as one byte each on the returned stream; `SIGHUP` is
/// ignored (D-SS-4). `SIGPIPE` is already ignored by the Rust runtime. A pane's child gets the
/// default dispositions back on `exec`.
///
/// # Errors
/// The system error.
pub fn install_signal_handlers() -> io::Result<UnixStream> {
    let (read, write) = UnixStream::pair()?;
    // The write end lives for the rest of the process; the handler reads its number.
    SIGNAL_FD.store(write.into_raw_fd(), Ordering::Relaxed);
    install(libc::SIGTERM, on_signal)?;
    install(libc::SIGINT, on_signal)?;
    install(libc::SIGHUP, on_hup)?;
    Ok(read)
}

/// Waits at most `timeout` for `fd` to become readable (a listener: a connection is waiting).
/// `false` on timeout or error; the caller looks at its own state and asks again.
pub fn wait_readable(fd: &impl std::os::fd::AsRawFd, timeout: std::time::Duration) -> bool {
    let mut pfd = libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let ms = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
    // SAFETY: `pfd` is one valid `pollfd` for the duration of the call.
    let rc = unsafe { libc::poll(&raw mut pfd, 1, ms) };
    rc > 0 && pfd.revents & libc::POLLIN != 0
}

/// Command name of a process (`proc_name`; the app's `inkterm_macos::macos::process_name`,
/// which this crate cannot depend on); `None` if it is gone.
#[must_use]
pub fn process_name(pid: u32) -> Option<String> {
    let pid = libc::c_int::try_from(pid).ok()?;
    let mut buf = [0u8; 128];
    // SAFETY: `buf` is writable for the `buf.len()` bytes passed; `proc_name` writes at most
    // that many and returns the length (0 on failure).
    let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), 128) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
    let name = String::from_utf8_lossy(&buf[..n.min(buf.len())])
        .trim()
        .to_owned();
    (!name.is_empty()).then_some(name)
}

/// Current directory of a process (`proc_pidinfo`, `PROC_PIDVNODEPATHINFO`; the app's
/// `inkterm_macos::macos::process_cwd`, which this crate cannot depend on, AC-1.5); `None` if
/// it is gone or the call is refused.
#[must_use]
pub fn process_cwd(pid: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt as _;
    let pid = libc::c_int::try_from(pid).ok()?;
    // SAFETY: an all-zero `proc_vnodepathinfo` is a valid value (integers and byte arrays).
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_vnodepathinfo>()).ok()?;
    // SAFETY: `info` is a writable buffer of exactly `size` bytes, as `proc_pidinfo` requires
    // for `PROC_PIDVNODEPATHINFO`; the call only writes inside it.
    let got = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            std::ptr::addr_of_mut!(info).cast(),
            size,
        )
    };
    if got != size {
        return None;
    }
    let bytes: Vec<u8> = info
        .pvi_cdir
        .vip_path
        .iter()
        .flatten()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(&bytes));
    path.is_absolute().then_some(path)
}

/// The middle process of the double fork (D-SS-2, D-SS-56). Forks once: the parent waits until
/// the child reports, with one byte on a pipe, that it serves or that another server already
/// does, then leaves at once (`_exit`, no destructors) with status 0, or 3 when the pipe closed
/// without a report (the start failed). The child starts a new session, moves to `/` and
/// returns the write end of the pipe for [`report_ready`]. The GUI waits for the parent, so the
/// server is never the GUI's child and its socket is up when that wait returns.
///
/// Call it while the process has one thread (first thing in `main`).
///
/// # Errors
/// The pipe or the fork failed.
pub fn detach() -> io::Result<std::io::PipeWriter> {
    let (mut reader, writer) = std::io::pipe()?;
    // SAFETY: the process is single-threaded here (documented precondition), so the child may
    // run any code after `fork`.
    match unsafe { libc::fork() } {
        -1 => Err(io::Error::last_os_error()),
        0 => {
            drop(reader);
            // SAFETY: plain syscall; a failure (already a group leader) leaves the session as is.
            unsafe { libc::setsid() };
            let _ = std::env::set_current_dir("/");
            Ok(writer)
        }
        _ => {
            drop(writer);
            let mut byte = [0u8; 1];
            let reported = matches!(std::io::Read::read(&mut reader, &mut byte), Ok(1));
            // SAFETY: ends this process at once; nothing of it is needed any more.
            unsafe { libc::_exit(if reported { 0 } else { 3 }) }
        }
    }
}

/// Tells the waiting parent of [`detach`] that the server serves (or another one does).
pub fn report_ready(mut writer: std::io::PipeWriter) {
    let _ = std::io::Write::write_all(&mut writer, &[1]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_account_comes_from_the_directory_service() {
        let a = account(own_uid()).expect("passwd entry of this user");
        assert!(!a.user.is_empty());
        assert!(a.home.is_absolute());
        assert!(a.shell.starts_with('/'));
        assert!(account(u32::MAX - 7).is_none());
    }

    #[test]
    fn the_user_temp_directory_is_absolute_without_a_trailing_slash() {
        let t = user_temp_dir().expect("confstr");
        assert!(t.is_absolute());
        assert!(!t.to_string_lossy().ends_with('/'));
    }

    #[test]
    fn the_descriptor_limit_is_raised_toward_10240() {
        let now = raise_nofile_limit().expect("limit");
        assert!(now >= 256);
    }

    #[test]
    fn peer_credentials_of_a_socket_pair_are_this_user() {
        let (a, b) = UnixStream::pair().expect("pair");
        assert_eq!(peer_uid(&a).expect("uid"), own_uid());
        assert_eq!(peer_uid(&b).expect("uid"), own_uid());
    }
}
