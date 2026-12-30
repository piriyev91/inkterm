//! Writing the config file for the Settings window (FR-SET-3, D157): the pre-write refusals, the
//! atomic replace and the re-read that keeps an outside edit.
//!
//! One call, [`save`], does it all for one change:
//! 1. resolve a symlinked config path to its target (the link survives),
//! 2. read the file again (the change is applied to what is on disk now, never to a stale copy),
//! 3. refuse a file that must not be replaced ([`check`]),
//! 4. write the edited text to `.inkterm.toml.<random>` in the **target's** directory
//!    (`O_CREAT | O_EXCL`, mode 0600), `fsync` it,
//! 5. `fstat` the target again; when `(dev, ino, size, mtime)` moved since the read, rebuild from
//!    the new text (3 tries, then [`SaveError::Changing`]),
//! 6. `rename` over the target and `fsync` the directory.
//!
//! No `unsafe` here: the current user id is a parameter ([`Policy::uid`]) that the app supplies.

use std::fmt;
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::{
    DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::edit::{self, EditError};
use crate::parse::MAX_CONFIG_BYTES;
use crate::schema::Val;

/// How many times a change is rebuilt when the file changes under the write.
pub const TRIES: u32 = 3;

/// One change of the file.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// `section.key = value` (`section` may be `lamp.bottom`).
    Set {
        /// Table.
        section: String,
        /// Key.
        key: String,
        /// Value.
        value: Val,
    },
    /// The key is removed ("Default").
    Remove {
        /// Table.
        section: String,
        /// Key.
        key: String,
    },
}

impl Change {
    /// A change of `path` (`section.key`).
    #[must_use]
    pub fn set(path: &str, value: Val) -> Self {
        let (section, key) = path.rsplit_once('.').unwrap_or(("", path));
        Self::Set {
            section: section.to_owned(),
            key: key.to_owned(),
            value,
        }
    }

    /// The removal of `path` (`section.key`).
    #[must_use]
    pub fn remove(path: &str) -> Self {
        let (section, key) = path.rsplit_once('.').unwrap_or(("", path));
        Self::Remove {
            section: section.to_owned(),
            key: key.to_owned(),
        }
    }

    /// `section.key`, for logs (never the value, SEC-10).
    #[must_use]
    pub fn path(&self) -> String {
        match self {
            Self::Set { section, key, .. } | Self::Remove { section, key } => {
                format!("{section}.{key}")
            }
        }
    }

    fn apply(&self, text: &str) -> Result<String, EditError> {
        match self {
            Self::Set {
                section,
                key,
                value,
            } => edit::set_key(text, section, key, value),
            Self::Remove { section, key } => edit::remove_key(text, section, key),
        }
    }
}

/// Why a file must not be replaced; the text is the banner's reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The owner has no write permission (`rename` would replace it anyway).
    ReadOnly,
    /// The `uchg` or `schg` flag is set.
    Immutable,
    /// A directory, FIFO, socket or device.
    NotRegular,
    /// Larger than [`MAX_CONFIG_BYTES`].
    TooLarge,
    /// More than one hard link (a rename would split it).
    HardLinked,
    /// The file or its directory belongs to another user.
    ForeignOwner,
    /// The file is not UTF-8 or cannot be read.
    Unreadable(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadOnly => f.write_str("The config file is read-only."),
            Self::Immutable => f.write_str("The config file is locked (uchg or schg flag)."),
            Self::NotRegular => f.write_str("The config path is not a regular file."),
            Self::TooLarge => f.write_str("The config file is larger than 1 MiB."),
            Self::HardLinked => {
                f.write_str("The config file has more than one hard link; saving would split it.")
            }
            Self::ForeignOwner => {
                f.write_str("The config file or its folder belongs to another user.")
            }
            Self::Unreadable(why) => write!(f, "The config file cannot be read: {why}"),
        }
    }
}

/// What the checks look at; a plain value so a test can inject cases it cannot create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    /// Owner.
    pub uid: u32,
    /// `st_mode`.
    pub mode: u32,
    /// Hard link count.
    pub nlink: u64,
    /// Size, bytes.
    pub size: u64,
    /// `st_flags` (`UF_IMMUTABLE` / `SF_IMMUTABLE`); 0 where the platform has none.
    pub flags: u32,
    /// A regular file.
    pub regular: bool,
}

impl Stat {
    /// From file metadata.
    #[must_use]
    pub fn of(m: &Metadata) -> Self {
        Self {
            uid: m.uid(),
            mode: m.mode(),
            nlink: m.nlink(),
            size: m.len(),
            flags: flags(m),
            regular: m.is_file(),
        }
    }
}

#[cfg(target_os = "macos")]
fn flags(m: &Metadata) -> u32 {
    use std::os::macos::fs::MetadataExt as _;
    m.st_flags()
}

#[cfg(not(target_os = "macos"))]
fn flags(_: &Metadata) -> u32 {
    0
}

/// `UF_IMMUTABLE | SF_IMMUTABLE`.
const IMMUTABLE: u32 = 0x0000_0002 | 0x0002_0000;

/// Who is writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// The effective user id of the process.
    pub uid: u32,
}

/// The refusal for `file` in a directory owned by `dir_uid`, if any.
///
/// # Errors
/// The first [`Refusal`] that applies.
pub fn check(file: &Stat, dir_uid: u32, policy: Policy) -> Result<(), Refusal> {
    if !file.regular {
        return Err(Refusal::NotRegular);
    }
    if file.uid != policy.uid || dir_uid != policy.uid {
        return Err(Refusal::ForeignOwner);
    }
    if file.flags & IMMUTABLE != 0 {
        return Err(Refusal::Immutable);
    }
    if file.mode & 0o200 == 0 {
        return Err(Refusal::ReadOnly);
    }
    if file.size > MAX_CONFIG_BYTES {
        return Err(Refusal::TooLarge);
    }
    if file.nlink > 1 {
        return Err(Refusal::HardLinked);
    }
    Ok(())
}

/// The file `path` really is: a symlink is followed (relative targets against the link's
/// directory) up to 16 hops. A dangling link resolves to its missing target.
#[must_use]
pub fn resolve(path: &Path) -> PathBuf {
    let mut cur = path.to_path_buf();
    for _ in 0..16 {
        let Ok(meta) = std::fs::symlink_metadata(&cur) else {
            break;
        };
        if !meta.file_type().is_symlink() {
            break;
        }
        let Ok(target) = std::fs::read_link(&cur) else {
            break;
        };
        cur = if target.is_absolute() {
            target
        } else {
            cur.parent().unwrap_or(Path::new(".")).join(target)
        };
    }
    cur
}

fn parent_of(path: &Path) -> &Path {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}

/// Whether the window may write the config at `path` at all, before any change: `Ok` for a
/// file that does not exist yet (the first change creates it).
///
/// # Errors
/// The [`Refusal`] to show in the banner.
pub fn probe(path: &Path, policy: Policy) -> Result<(), Refusal> {
    let target = resolve(path);
    let dir = std::fs::metadata(parent_of(&target));
    match std::fs::metadata(&target) {
        Ok(meta) => {
            let dir_uid = dir.map_or(policy.uid, |d| d.uid());
            check(&Stat::of(&meta), dir_uid, policy)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            match dir {
                // The folder is there: it must be ours and writable.
                Ok(d) if d.uid() != policy.uid => Err(Refusal::ForeignOwner),
                Ok(d) if d.permissions().mode() & 0o200 == 0 => Err(Refusal::ReadOnly),
                _ => Ok(()),
            }
        }
        Err(e) => Err(Refusal::Unreadable(e.to_string())),
    }
}

/// `(dev, ino, size, mtime_ns)`: what "the file changed" means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    dev: u64,
    ino: u64,
    size: u64,
    mtime_ns: i128,
}

impl Identity {
    fn of(m: &Metadata) -> Self {
        Self {
            dev: m.dev(),
            ino: m.ino(),
            size: m.size(),
            mtime_ns: i128::from(m.mtime()) * 1_000_000_000 + i128::from(m.mtime_nsec()),
        }
    }
}

/// Points where a test can change the world between the steps of [`save`].
pub trait Hooks {
    /// After the file was read, before the temporary file is written.
    fn after_read(&mut self, _target: &Path) {}
    /// After the temporary file is complete, before the `fstat` re-check.
    fn before_rename(&mut self, _target: &Path) {}
    /// The stat the checks use for the open file (the real `fstat` by default).
    fn stat(&mut self, real: Stat) -> Stat {
        real
    }
}

/// No injection: the real file system.
#[derive(Debug, Default, Clone, Copy)]
pub struct Real;

impl Hooks for Real {}

/// Why [`save`] wrote nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// The file must not be replaced.
    Refused(Refusal),
    /// The file is not TOML (never overwritten); the text is the parser's message.
    Syntax(String),
    /// The change cannot be made in this file's shape.
    Edit(String),
    /// The file changed under the write on every try.
    Changing,
    /// The temporary file could not be written or renamed (for example `EACCES` in the
    /// directory); nothing was changed.
    Io(String),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(r) => r.fmt(f),
            Self::Syntax(m) => write!(f, "The config file is not valid TOML: {m}"),
            Self::Edit(m) | Self::Io(m) => f.write_str(m),
            Self::Changing => f.write_str("The config file is changing; try again"),
        }
    }
}

impl std::error::Error for SaveError {}

/// What a successful [`save`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// The text that was replaced (empty when the file was created), for Revert.
    pub old: String,
    /// The text now in the file.
    pub new: String,
    /// The file differed from `last_read` (an outside edit was kept).
    pub rebased: bool,
    /// The file that was written (the symlink target).
    pub target: PathBuf,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A fresh temporary name next to `target`: `.inkterm.toml.<hex>`.
fn temp_name(target: &Path) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let mix =
        (u64::from(std::process::id()) << 32) ^ u64::from(nanos) ^ n.wrapping_mul(0x9E37_79B9);
    parent_of(target).join(format!(".inkterm.toml.{mix:012x}"))
}

/// Reads the target through one open file: the text, its `fstat` and its identity.
fn read_target(path: &Path) -> io::Result<(String, Stat, Identity)> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)?;
    let meta = file.metadata()?;
    let stat = Stat::of(&meta);
    let id = Identity::of(&meta);
    if !stat.regular || stat.size > MAX_CONFIG_BYTES {
        return Ok((String::new(), stat, id));
    }
    let mut bytes = Vec::new();
    (&file).take(MAX_CONFIG_BYTES + 1).read_to_end(&mut bytes)?;
    let text = String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not valid UTF-8"))?;
    Ok((text, stat, id))
}

fn io_text(what: &str, path: &Path, e: &io::Error) -> String {
    format!("Cannot {what} {}: {e}", path.display())
}

/// Applies `change` to the config file at `path` (see the module docs). `last_read` is the text
/// the window last showed; the result says whether the file had moved on.
///
/// A missing file is created from the commented default first.
///
/// # Errors
/// [`SaveError`]; the file is untouched and no temporary file is left.
pub fn save(
    path: &Path,
    change: &Change,
    last_read: Option<&str>,
    policy: Policy,
    hooks: &mut dyn Hooks,
) -> Result<Saved, SaveError> {
    let target = resolve(path);
    for attempt in 1..=TRIES {
        let (old, stat, id) = match read_target(&target) {
            Ok(r) => r,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                crate::path::create_default_file(&target)
                    .map_err(|e| SaveError::Io(io_text("create", &target, &e)))?;
                read_target(&target).map_err(|e| SaveError::Io(io_text("read", &target, &e)))?
            }
            Err(e) => return Err(SaveError::Refused(Refusal::Unreadable(e.to_string()))),
        };
        let dir_uid = std::fs::metadata(parent_of(&target)).map_or(policy.uid, |d| d.uid());
        check(&hooks.stat(stat), dir_uid, policy).map_err(SaveError::Refused)?;
        let new = change.apply(&old).map_err(|e| match e {
            EditError::Syntax(m) => SaveError::Syntax(m),
            other => SaveError::Edit(other.to_string()),
        })?;
        hooks.after_read(&target);
        let rebased = last_read.is_some_and(|l| l != old);
        let tmp = write_temp(&target, &new)?;
        hooks.before_rename(&target);
        let now = std::fs::metadata(&target).map(|m| Identity::of(&m));
        if now.as_ref().ok() != Some(&id) {
            let _ = std::fs::remove_file(&tmp);
            if attempt == TRIES {
                return Err(SaveError::Changing);
            }
            continue;
        }
        if let Err(e) = std::fs::rename(&tmp, &target) {
            let _ = std::fs::remove_file(&tmp);
            return Err(SaveError::Io(io_text("replace", &target, &e)));
        }
        // A crash after the rename keeps the new file; the directory entry is made durable.
        if let Ok(dir) = File::open(parent_of(&target)) {
            let _ = dir.sync_all();
        }
        return Ok(Saved {
            old,
            new,
            rebased,
            target,
        });
    }
    Err(SaveError::Changing)
}

/// Writes `text` to a new private temporary file next to `target`.
fn write_temp(target: &Path, text: &str) -> Result<PathBuf, SaveError> {
    for _ in 0..16 {
        let tmp = temp_name(target);
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_CLOEXEC)
            .open(&tmp);
        let mut file = match file {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(SaveError::Io(io_text("write in", parent_of(target), &e))),
        };
        let written = file
            .write_all(text.as_bytes())
            .and_then(|()| file.sync_all());
        if let Err(e) = written {
            drop(file);
            let _ = std::fs::remove_file(&tmp);
            return Err(SaveError::Io(io_text("write", &tmp, &e)));
        }
        return Ok(tmp);
    }
    Err(SaveError::Io("no free temporary file name".to_owned()))
}

/// Restores `text` as the whole file (Revert, FR-SET-5), by the same atomic replace.
///
/// # Errors
/// As [`save`].
pub fn restore(
    path: &Path,
    text: &str,
    expected: &str,
    policy: Policy,
    hooks: &mut dyn Hooks,
) -> Result<(), SaveError> {
    let target = resolve(path);
    let (current, stat, id) =
        read_target(&target).map_err(|e| SaveError::Io(io_text("read", &target, &e)))?;
    let dir_uid = std::fs::metadata(parent_of(&target)).map_or(policy.uid, |d| d.uid());
    check(&hooks.stat(stat), dir_uid, policy).map_err(SaveError::Refused)?;
    // Only the text the window wrote is replaced: an outside edit since then survives.
    if current != expected {
        return Err(SaveError::Edit(
            "The config file changed since the write; Revert would lose that edit".to_owned(),
        ));
    }
    let tmp = write_temp(&target, text)?;
    hooks.before_rename(&target);
    let unchanged = std::fs::metadata(&target).is_ok_and(|m| Identity::of(&m) == id);
    if !unchanged {
        let _ = std::fs::remove_file(&tmp);
        return Err(SaveError::Changing);
    }
    std::fs::rename(&tmp, &target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        SaveError::Io(io_text("replace", &target, &e))
    })?;
    if let Ok(dir) = File::open(parent_of(&target)) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// Changes a whole text file (`hosts.toml`) with `edit`, by the same checks and atomic replace as
/// [`save`]. A missing file reads as an empty text and is made, with its folder (0700), only when
/// `edit` succeeds. Returns the new text.
///
/// # Errors
/// [`SaveError`]; an error of `edit` is [`SaveError::Edit`]. The file is untouched then.
pub fn edit_text(
    path: &Path,
    policy: Policy,
    mut edit: impl FnMut(&str) -> Result<String, String>,
) -> Result<String, SaveError> {
    let target = resolve(path);
    for _ in 0..TRIES {
        let (old, id) = match read_target(&target) {
            Ok((text, stat, id)) => {
                let dir_uid = std::fs::metadata(parent_of(&target)).map_or(policy.uid, |d| d.uid());
                check(&stat, dir_uid, policy).map_err(SaveError::Refused)?;
                (text, Some(id))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (String::new(), None),
            Err(e) => return Err(SaveError::Refused(Refusal::Unreadable(e.to_string()))),
        };
        let new = edit(&old).map_err(SaveError::Edit)?;
        if id.is_none() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent_of(&target))
                .map_err(|e| SaveError::Io(io_text("create", parent_of(&target), &e)))?;
        } else if new == old {
            return Ok(new);
        }
        let tmp = write_temp(&target, &new)?;
        let now = std::fs::metadata(&target).ok().map(|m| Identity::of(&m));
        if now != id {
            let _ = std::fs::remove_file(&tmp);
            continue;
        }
        std::fs::rename(&tmp, &target).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            SaveError::Io(io_text("replace", &target, &e))
        })?;
        if let Ok(dir) = File::open(parent_of(&target)) {
            let _ = dir.sync_all();
        }
        return Ok(new);
    }
    Err(SaveError::Changing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A scratch directory removed at the end: the path, and the guard that removes it (its
    /// `Drop` below first undoes any flags and modes a test set).
    struct Dir(PathBuf, tempfile::TempDir);

    impl Dir {
        fn new(name: &str) -> Self {
            let guard = tempfile::Builder::new()
                .prefix(&format!("ik-store-{name}-"))
                .tempdir()
                .unwrap();
            Self(guard.path().to_path_buf(), guard)
        }
        fn file(&self, name: &str, text: &str, mode: u32) -> PathBuf {
            let p = self.0.join(name);
            std::fs::write(&p, text).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
            p
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::process::Command::new("/usr/bin/chflags")
                .args(["-R", "nouchg"])
                .arg(&self.0)
                .status();
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
            // The guard removes the directory when the struct's fields drop; do it here first so
            // a failure of the chflags / chmod steps above cannot leave it behind.
            let _ = std::fs::remove_dir_all(self.1.path());
        }
    }

    fn me(dir: &Dir) -> Policy {
        Policy {
            uid: std::fs::metadata(&dir.0).unwrap().uid(),
        }
    }

    /// Changes the file again just before every rename.
    struct Churn(u32);

    impl Hooks for Churn {
        fn before_rename(&mut self, t: &Path) {
            self.0 += 1;
            let mut s = std::fs::read_to_string(t).unwrap();
            s.push_str("# x\n");
            std::fs::write(t, s).unwrap();
        }
    }

    /// Changes the file once, between the re-read and the rename.
    struct Once(bool);

    impl Hooks for Once {
        fn before_rename(&mut self, t: &Path) {
            if !self.0 {
                self.0 = true;
                let mut s = std::fs::read_to_string(t).unwrap();
                s.push_str("[font]\nsize = 20\n");
                std::fs::write(t, s).unwrap();
            }
        }
    }

    fn tilt(v: f32) -> Change {
        Change::set("lamp.bottom.tilt", Val::Float(v))
    }

    fn leftovers(dir: &Dir) -> Vec<String> {
        std::fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".inkterm.toml."))
            .collect()
    }

    #[test]
    fn set_atomic_write() {
        let d = Dir::new("atomic");
        let f = d.file("c.toml", "# top\n[lamp.bottom]\nedge = 8\n", 0o644);
        let saved = save(&f, &tilt(5.0), None, me(&d), &mut Real).unwrap();
        assert_eq!(saved.new, "# top\n[lamp.bottom]\nedge = 8\ntilt = 5.0\n");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), saved.new);
        // 0600, tightened from 0644; no temporary left.
        assert_eq!(
            std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(leftovers(&d).is_empty());

        // The temporary file: same directory, exclusive, 0600.
        let a = write_temp(&f, "x").unwrap();
        assert_eq!(a.parent(), f.parent());
        assert_eq!(
            std::fs::metadata(&a).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(
            a.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(".inkterm.toml.")
        );
        // `O_EXCL`: an existing name is never reused.
        let again = OpenOptions::new().write(true).create_new(true).open(&a);
        assert_eq!(again.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        std::fs::remove_file(a).unwrap();

        // A failure before the rename (the file changes on every try) leaves the target
        // byte-identical and no temporary file.
        let mut churn = Churn(0);
        let before_churn = std::fs::read(&f).unwrap();
        let e = save(&f, &tilt(6.0), None, me(&d), &mut churn).unwrap_err();
        assert_eq!(e, SaveError::Changing);
        assert_eq!(churn.0, TRIES);
        assert_eq!(e.to_string(), "The config file is changing; try again");
        assert!(leftovers(&d).is_empty());
        // Only the churn changed the file: the window wrote none of its text.
        let after = std::fs::read_to_string(&f).unwrap();
        assert!(after.starts_with(std::str::from_utf8(&before_churn).unwrap()));
        assert!(!after.contains("6.0"), "the stale document was written");
    }

    #[test]
    fn set_symlink_kept() {
        let d = Dir::new("link");
        let other = d.0.join("dotfiles");
        std::fs::create_dir(&other).unwrap();
        let real = other.join("inkterm.toml");
        std::fs::write(&real, "[lamp.bottom]\nedge = 8\n").unwrap();
        let link = d.0.join("inkterm.toml");
        symlink(&real, &link).unwrap();
        save(&link, &tilt(2.5), None, me(&d), &mut Real).unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read_link(&link).unwrap(), real);
        assert_eq!(
            std::fs::read_to_string(&real).unwrap(),
            "[lamp.bottom]\nedge = 8\ntilt = 2.5\n"
        );
        assert!(leftovers(&d).is_empty());
        assert!(std::fs::read_dir(&other).unwrap().all(|e| {
            !e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".inkterm.toml.")
        }));
        // A relative link resolves against its own directory.
        let rel = d.0.join("rel.toml");
        symlink("dotfiles/inkterm.toml", &rel).unwrap();
        assert_eq!(resolve(&rel), d.0.join("dotfiles/inkterm.toml"));
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one scenario per refusal, on a real file system"
    )]
    fn set_refuses_foreign_owner_and_bad_file() {
        let d = Dir::new("refuse");
        let policy = me(&d);
        let ok = Stat {
            uid: policy.uid,
            mode: 0o100_600,
            nlink: 1,
            size: 10,
            flags: 0,
            regular: true,
        };
        assert_eq!(check(&ok, policy.uid, policy), Ok(()));
        // Injected cases the test cannot create.
        let bad = |s: Stat| check(&s, policy.uid, policy).unwrap_err();
        assert_eq!(
            bad(Stat {
                uid: policy.uid + 1,
                ..ok
            }),
            Refusal::ForeignOwner
        );
        assert_eq!(
            check(&ok, policy.uid + 1, policy),
            Err(Refusal::ForeignOwner)
        );
        assert_eq!(
            bad(Stat {
                flags: 0x20000,
                ..ok
            }),
            Refusal::Immutable
        ); // schg
        assert_eq!(bad(Stat { flags: 0x2, ..ok }), Refusal::Immutable); // uchg
        assert_eq!(
            bad(Stat {
                mode: 0o100_400,
                ..ok
            }),
            Refusal::ReadOnly
        );
        assert_eq!(
            bad(Stat {
                mode: 0o100_444,
                ..ok
            }),
            Refusal::ReadOnly
        );
        assert_eq!(
            bad(Stat {
                regular: false,
                ..ok
            }),
            Refusal::NotRegular
        );
        assert_eq!(
            bad(Stat {
                size: MAX_CONFIG_BYTES + 1,
                ..ok
            }),
            Refusal::TooLarge
        );
        assert_eq!(bad(Stat { nlink: 2, ..ok }), Refusal::HardLinked);

        // Real files: nothing is written, nothing is left behind.
        let never = |path: &Path, want: &Refusal| {
            let before = std::fs::read(path).ok();
            assert_eq!(
                probe(path, policy).unwrap_err(),
                *want,
                "probe of {}",
                path.display()
            );
            let e = save(path, &tilt(1.0), None, policy, &mut Real).unwrap_err();
            assert_eq!(e, SaveError::Refused(want.clone()));
            assert_eq!(std::fs::read(path).ok(), before);
        };
        let ro = d.file("ro.toml", "a = 1\n", 0o400);
        never(&ro, &Refusal::ReadOnly);
        let ro444 = d.file("ro444.toml", "a = 1\n", 0o444);
        never(&ro444, &Refusal::ReadOnly);
        let big = d.file("big.toml", &"#".repeat(1_100_000), 0o600);
        never(&big, &Refusal::TooLarge);
        let linked = d.file("linked.toml", "a = 1\n", 0o600);
        std::fs::hard_link(&linked, d.0.join("linked2.toml")).unwrap();
        never(&linked, &Refusal::HardLinked);
        let fifo = d.0.join("fifo.toml");
        assert!(
            std::process::Command::new("/usr/bin/mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(probe(&fifo, policy).unwrap_err(), Refusal::NotRegular);
        let e = save(&fifo, &tilt(1.0), None, policy, &mut Real).unwrap_err();
        assert!(
            matches!(e, SaveError::Refused(Refusal::NotRegular)),
            "{e:?}"
        );
        let locked = d.file("locked.toml", "a = 1\n", 0o600);
        let chflags = std::process::Command::new("/usr/bin/chflags")
            .arg("uchg")
            .arg(&locked)
            .status()
            .unwrap();
        assert!(chflags.success());
        never(&locked, &Refusal::Immutable);
        // A TOML syntax error is never overwritten.
        let broken = d.file("broken.toml", "[lamp\nx = \n", 0o600);
        let e = save(&broken, &tilt(1.0), None, policy, &mut Real).unwrap_err();
        assert!(matches!(e, SaveError::Syntax(_)), "{e:?}");
        assert_eq!(std::fs::read_to_string(&broken).unwrap(), "[lamp\nx = \n");
        // A directory that is not writable: EACCES, shown as the banner text.
        let sub = d.0.join("locked-dir");
        std::fs::create_dir(&sub).unwrap();
        let cfg = sub.join("c.toml");
        std::fs::write(&cfg, "a = 1\n").unwrap();
        std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o500)).unwrap();
        let e = save(&cfg, &tilt(1.0), None, policy, &mut Real).unwrap_err();
        std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o700)).unwrap();
        match e {
            SaveError::Io(m) => assert!(m.contains("Permission denied"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(std::fs::read_to_string(&cfg).unwrap(), "a = 1\n");
        // A foreign owner on a real file: pretend to be another uid.
        let mine = d.file("mine.toml", "a = 1\n", 0o600);
        let stranger = Policy {
            uid: policy.uid + 1,
        };
        assert_eq!(probe(&mine, stranger).unwrap_err(), Refusal::ForeignOwner);
        assert_eq!(
            save(&mine, &tilt(1.0), None, stranger, &mut Real).unwrap_err(),
            SaveError::Refused(Refusal::ForeignOwner)
        );
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), "a = 1\n");
    }

    #[test]
    fn set_rebases_external_edit() {
        let d = Dir::new("rebase");
        let f = d.file("c.toml", "[window]\ncolumns = 80\n", 0o600);
        // The file changed on disk between the window's read and its write.
        std::fs::write(&f, "# edited elsewhere\n[window]\ncolumns = 120\n").unwrap();
        let saved = save(
            &f,
            &Change::set("window.rows", Val::Int(30)),
            Some("[window]\ncolumns = 80\n"),
            me(&d),
            &mut Real,
        )
        .unwrap();
        assert!(saved.rebased);
        assert_eq!(
            std::fs::read_to_string(&f).unwrap(),
            "# edited elsewhere\n[window]\ncolumns = 120\nrows = 30\n"
        );
        // A change injected between the re-read and the rename: rebuilt from the new text.
        let saved = save(
            &f,
            &Change::set("window.columns", Val::Int(100)),
            None,
            me(&d),
            &mut Once(false),
        )
        .unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(
            text.contains("columns = 100") && text.contains("size = 20"),
            "{text}"
        );
        assert_eq!(saved.new, text);
        assert!(leftovers(&d).is_empty());
    }

    #[test]
    fn a_missing_file_is_created_from_the_default() {
        let d = Dir::new("create");
        let f = d.0.join("sub").join("inkterm.toml");
        let saved = save(
            &f,
            &Change::set("bell.visual", Val::Bool(false)),
            None,
            me(&d),
            &mut Real,
        )
        .unwrap();
        assert!(saved.new.contains("# Inkterm configuration") || saved.new.contains("[bell]"));
        let loaded = crate::load_file(&f).unwrap();
        assert!(!loaded.config.bell.visual);
        assert_eq!(
            std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(probe(&d.0.join("none.toml"), me(&d)), Ok(()));
    }

    #[test]
    fn restore_puts_the_old_text_back() {
        let d = Dir::new("restore");
        let f = d.file("c.toml", "a = 1\n", 0o600);
        let saved = save(&f, &tilt(3.0), None, me(&d), &mut Real).unwrap();
        restore(&f, &saved.old, &saved.new, me(&d), &mut Real).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "a = 1\n");
        // An outside edit after the write survives a Revert.
        let saved = save(&f, &tilt(4.0), None, me(&d), &mut Real).unwrap();
        std::fs::write(&f, format!("{}# mine\n", saved.new)).unwrap();
        let e = restore(&f, &saved.old, &saved.new, me(&d), &mut Real).unwrap_err();
        assert!(matches!(e, SaveError::Edit(_)), "{e:?}");
        assert!(std::fs::read_to_string(&f).unwrap().ends_with("# mine\n"));
    }

    #[test]
    fn edit_text_makes_and_changes_a_private_file() {
        let tmp = tempfile::Builder::new()
            .prefix("ik-edit-")
            .tempdir()
            .unwrap();
        let file = tmp.path().join("new").join("hosts.toml");
        let policy = Policy {
            uid: std::fs::metadata(tmp.path()).unwrap().uid(),
        };
        let refused = edit_text(&file, policy, |_| Err("no".to_owned()));
        assert!(matches!(refused, Err(SaveError::Edit(m)) if m == "no"));
        assert!(!file.exists(), "a refused edit makes nothing");
        assert_eq!(
            edit_text(&file, policy, |t| Ok(format!("{t}a"))).unwrap(),
            "a"
        );
        assert_eq!(
            edit_text(&file, policy, |t| Ok(format!("{t}b"))).unwrap(),
            "ab"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "ab");
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // An outside edit between the read and the replace is read again, not lost.
        let mut first = true;
        let text = edit_text(&file, policy, |t| {
            if std::mem::take(&mut first) {
                std::fs::write(&file, "outside").unwrap();
            }
            Ok(format!("{t}+"))
        });
        assert_eq!(text.unwrap(), "outside+");
        assert_eq!(
            std::fs::read_dir(file.parent().unwrap()).unwrap().count(),
            1
        );
    }
}
