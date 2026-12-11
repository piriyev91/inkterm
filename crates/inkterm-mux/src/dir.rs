//! The server directory, the lock and the socket (D-SS-3, D-SS-24): created 0700, a real
//! directory owned by the uid (never a symlink), `mux.lock` decides who is the server, the
//! socket is 0600 and its path fits `sun_path`.

use std::fmt;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};

use rustix::fs::{FlockOperation, flock};

/// Socket file name inside the directory.
pub const SOCKET_NAME: &str = "mux.sock";
/// Lock file name inside the directory.
pub const LOCK_NAME: &str = "mux.lock";
/// Log file name when the directory is overridden (D-SS-28; the default log is in
/// `~/Library/Logs/Inkterm`).
pub const LOG_NAME: &str = "mux.log";
/// `sun_path` of macOS holds 104 bytes including the terminating NUL.
pub const MAX_SOCKET_PATH: usize = 103;

/// Why the directory, lock or socket cannot be used.
#[derive(Debug)]
pub enum DirError {
    /// A symlink, a non-directory, or a directory owned by another uid.
    UnsafeDir(PathBuf),
    /// The socket path would exceed [`MAX_SOCKET_PATH`].
    PathTooLong(PathBuf),
    /// Another I/O failure.
    Io(io::Error),
}

impl fmt::Display for DirError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsafeDir(p) => {
                write!(f, "{} is not a private directory of this user", p.display())
            }
            Self::PathTooLong(p) => write!(
                f,
                "socket path {} is longer than {MAX_SOCKET_PATH} bytes",
                p.display()
            ),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for DirError {}

impl From<io::Error> for DirError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

fn fits(dir: &Path) -> bool {
    dir.join(SOCKET_NAME).as_os_str().len() <= MAX_SOCKET_PATH
}

/// Where the server directory is (D-SS-3): `INKTERM_MUX_DIR` when given (tests; never replaced
/// by a fallback), else `<home>/Library/Application Support/Inkterm/mux`, else, when that socket
/// path would be too long, `<user temp>/inkterm-<uid>`.
///
/// # Errors
/// [`DirError::PathTooLong`] when no candidate fits.
pub fn resolve_dir(
    override_dir: Option<PathBuf>,
    home: &Path,
    user_tmp: Option<&Path>,
    uid: u32,
) -> Result<PathBuf, DirError> {
    if let Some(dir) = override_dir {
        return if fits(&dir) {
            Ok(dir)
        } else {
            Err(DirError::PathTooLong(dir.join(SOCKET_NAME)))
        };
    }
    let default = home.join("Library/Application Support/Inkterm/mux");
    if fits(&default) {
        return Ok(default);
    }
    if let Some(tmp) = user_tmp {
        let fallback = tmp.join(format!("inkterm-{uid}"));
        if fits(&fallback) {
            return Ok(fallback);
        }
    }
    Err(DirError::PathTooLong(default.join(SOCKET_NAME)))
}

/// Creates `dir` (mode 0700, parents too) or checks an existing one: a real directory owned by
/// `uid`, opened once with `O_NOFOLLOW | O_DIRECTORY` and checked and tightened through that
/// descriptor, so it cannot be swapped for a symlink in between (the `ipc.rs` rule).
///
/// # Errors
/// [`DirError::UnsafeDir`] for a symlink, a non-directory or a foreign owner.
pub fn ensure_dir(dir: &Path, uid: u32) -> Result<(), DirError> {
    match DirBuilder::new().recursive(true).mode(0o700).create(dir) {
        Ok(()) => {}
        // A symlink at the leaf makes `create_dir_all` fail the "is a directory" check or
        // succeed through it; the NOFOLLOW open below decides.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let handle = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(dir)
    {
        Ok(f) => f,
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            return Err(DirError::UnsafeDir(dir.to_path_buf()));
        }
        Err(e) => return Err(e.into()),
    };
    let meta = handle.metadata()?;
    if !meta.file_type().is_dir() || meta.uid() != uid {
        return Err(DirError::UnsafeDir(dir.to_path_buf()));
    }
    if meta.mode() & 0o077 != 0 {
        handle.set_permissions(std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Checks an existing server directory without creating or changing it (the note shim,
/// D-SS-49): a real directory (never through a symlink) owned by `uid` with no group or other
/// access (D-SS-24).
///
/// # Errors
/// [`DirError::UnsafeDir`] for anything else, I/O errors (a missing directory) as they are.
pub fn check_dir(dir: &Path, uid: u32) -> Result<(), DirError> {
    let handle = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(dir)
    {
        Ok(f) => f,
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            return Err(DirError::UnsafeDir(dir.to_path_buf()));
        }
        Err(e) => return Err(e.into()),
    };
    let meta = handle.metadata()?;
    if !meta.file_type().is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(DirError::UnsafeDir(dir.to_path_buf()));
    }
    Ok(())
}

/// Result of [`claim_lock`].
#[derive(Debug)]
pub enum Claim {
    /// This process is the server; keep the lock for its whole life.
    Primary(File),
    /// Another process holds the lock.
    Running,
}

/// Takes the exclusive `flock` on `mux.lock` (0600, never through a symlink).
///
/// # Errors
/// I/O failures other than "lock held".
pub fn claim_lock(dir: &Path) -> Result<Claim, DirError> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join(LOCK_NAME))?;
    match flock(&lock, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(Claim::Primary(lock)),
        Err(e) if e == rustix::io::Errno::WOULDBLOCK => Ok(Claim::Running),
        Err(e) => Err(io::Error::from(e).into()),
    }
}

/// Binds `mux.sock`. The caller holds the lock, so a socket file already there belongs to a
/// dead server and is replaced (D-SS-3). The socket is 0600.
///
/// # Errors
/// [`DirError::UnsafeDir`] when a directory sits in the socket's place, else I/O failures.
pub fn bind_socket(dir: &Path) -> Result<(UnixListener, PathBuf), DirError> {
    let path = dir.join(SOCKET_NAME);
    if path.as_os_str().len() > MAX_SOCKET_PATH {
        return Err(DirError::PathTooLong(path));
    }
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_dir() => return Err(DirError::UnsafeDir(path)),
        Ok(meta) => {
            if !meta.file_type().is_socket() {
                return Err(DirError::UnsafeDir(path));
            }
            std::fs::remove_file(&path)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok((listener, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long_home() -> PathBuf {
        PathBuf::from(format!("/Users/{}", "x".repeat(90)))
    }

    #[test]
    fn the_default_directory_is_under_application_support() {
        let d = resolve_dir(None, Path::new("/Users/u"), None, 501).unwrap();
        assert_eq!(
            d,
            Path::new("/Users/u/Library/Application Support/Inkterm/mux")
        );
    }

    #[test]
    fn a_long_default_falls_back_to_the_user_temp_directory() {
        let d = resolve_dir(
            None,
            &long_home(),
            Some(Path::new("/var/folders/ab/cd/T")),
            501,
        )
        .unwrap();
        assert_eq!(d, Path::new("/var/folders/ab/cd/T/inkterm-501"));
        assert!(resolve_dir(None, &long_home(), None, 501).is_err());
    }

    #[test]
    fn an_override_is_never_replaced_by_the_fallback() {
        let long = PathBuf::from(format!("/tmp/{}", "y".repeat(100)));
        assert!(matches!(
            resolve_dir(
                Some(long),
                Path::new("/Users/u"),
                Some(Path::new("/tmp")),
                1
            ),
            Err(DirError::PathTooLong(_))
        ));
        let ok = resolve_dir(
            Some(PathBuf::from("/tmp/m")),
            Path::new("/Users/u"),
            None,
            1,
        )
        .unwrap();
        assert_eq!(ok, Path::new("/tmp/m"));
    }

    #[test]
    fn the_103_byte_limit_is_exact() {
        // "/mux.sock" is 9 bytes: a 94-byte directory gives exactly 103.
        let dir = PathBuf::from(format!("/{}", "a".repeat(93)));
        assert_eq!(dir.join(SOCKET_NAME).as_os_str().len(), 103);
        assert!(fits(&dir));
        let dir = PathBuf::from(format!("/{}", "a".repeat(94)));
        assert!(!fits(&dir));
    }
}
