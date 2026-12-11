//! The server's state file (WP-SS4: D-SS-32, D-SS-34, D-SS-61): load, import, atomic write.
//!
//! The server writes its own `session.json` inside the server directory, never the top-level
//! file of monolithic runs (D-SS-61). With no file of its own it imports the top-level file
//! once, read-only, as its cold model. A newer-version file is renamed to
//! `session.json.v<N>.bak` before anything is written (D-SS-32); an unreadable one to
//! `session.json.bad`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use crate::log::Log;
use crate::model::{Loaded, MAX_FILE_BYTES, Model, parse_file};

/// The server's state file name inside the server directory.
pub const STATE_NAME: &str = "session.json";

/// Where the state lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatePaths {
    /// The server's own file (D-SS-61).
    pub file: PathBuf,
    /// The monolithic file to import once when `file` does not exist.
    pub import: Option<PathBuf>,
}

impl StatePaths {
    /// The paths for a server directory: `<dir>/session.json`, importing `<dir>/../session.json`
    /// when the directory is the default `.../Inkterm/mux` (an overridden or temp-dir server
    /// imports nothing).
    #[must_use]
    pub fn for_dir(dir: &Path, default_dir: bool) -> Self {
        Self {
            file: dir.join(STATE_NAME),
            import: default_dir
                .then(|| dir.parent().map(|p| p.join(STATE_NAME)))
                .flatten(),
        }
    }
}

/// Reads at most [`MAX_FILE_BYTES`]; `Ok(None)` when the file does not exist.
fn read_capped(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let f = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    f.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "state file too large",
        ));
    }
    Ok(Some(bytes))
}

/// Moves `path` aside to `name`, file 0600 (a downgrade never destroys a newer file).
fn set_aside(path: &Path, name: &str) -> io::Result<()> {
    let to = path.with_file_name(name);
    fs::rename(path, &to)?;
    fs::set_permissions(&to, fs::Permissions::from_mode(0o600))
}

/// Loads the model: the server's own file, else an import of the monolithic file, else empty.
/// Returns the model (revision 0) and the next pane key. Never fails: a bad file is set aside
/// and logged.
#[must_use]
pub fn load(paths: &StatePaths, log: &Log) -> (Model, u64) {
    match read_capped(&paths.file) {
        Ok(Some(bytes)) => match parse_file(&bytes) {
            Loaded::Model(m, next) => {
                log.line(format_args!("state loaded rev=0 next_key={next}"));
                return (m, next);
            }
            Loaded::Newer(v) => {
                let r = set_aside(&paths.file, &format!("{STATE_NAME}.v{v}.bak"));
                log.line(format_args!(
                    "state version {v} is newer: set aside ok={}",
                    r.is_ok()
                ));
                return (Model::default(), 1);
            }
            Loaded::Corrupt => {
                let r = set_aside(&paths.file, &format!("{STATE_NAME}.bad"));
                log.line(format_args!("state unreadable: set aside ok={}", r.is_ok()));
                return (Model::default(), 1);
            }
        },
        Ok(None) => {}
        // Too large: set aside like a corrupt file, never overwritten by the first save.
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            let r = set_aside(&paths.file, &format!("{STATE_NAME}.bad"));
            log.line(format_args!("state too large: set aside ok={}", r.is_ok()));
            return (Model::default(), 1);
        }
        Err(e) => {
            log.line(format_args!("state read failed: {}", e.kind()));
            return (Model::default(), 1);
        }
    }
    let Some(import) = &paths.import else {
        return (Model::default(), 1);
    };
    // Read-only: the monolithic file is never written or renamed by the server (AC-6.5).
    match read_capped(import).ok().flatten().map(|b| parse_file(&b)) {
        Some(Loaded::Model(mut m, next)) => {
            // A monolithic file has no tombstones; anything in it is a cold row.
            m.tombstones.clear();
            log.line(format_args!("state imported next_key={next}"));
            (m, next)
        }
        _ => (Model::default(), 1),
    }
}

/// Temp file + fsync + rename + directory fsync; file 0600 (the app's `write_atomic`). The
/// directory already exists with its checked mode (D-SS-24).
///
/// # Errors
/// Any I/O failure; the old file is then untouched.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let tmp = dir.join(format!(
        ".{}.tmp.{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    match fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let result = (|| {
        // create_new (O_EXCL) never follows a planted symlink.
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)?;
        File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn paths(dir: &Path) -> StatePaths {
        let mux = dir.join("mux");
        fs::create_dir(&mux).unwrap();
        StatePaths::for_dir(&mux, true)
    }

    #[test]
    fn an_absent_file_imports_the_monolithic_one_read_only() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        let mono = br#"{"version":1,"windows":[{"tabs":[{"layout":{"type":"pane","cwd":"/x"}}]}]}"#;
        fs::write(p.import.as_ref().unwrap(), mono).unwrap();
        let (m, next) = load(&p, &Log::none());
        assert_eq!(m.doc["windows"][0]["tabs"][0]["layout"]["cwd"], "/x");
        assert_eq!(next, 1);
        assert_eq!(fs::read(p.import.as_ref().unwrap()).unwrap(), mono);
        assert!(!p.file.exists());
    }

    #[test]
    fn the_own_file_wins_and_newer_or_bad_files_are_set_aside() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        fs::write(p.import.as_ref().unwrap(), br#"{"version":1,"windows":[]}"#).unwrap();
        let own = json!({"version":1,"windows":[{"tabs":[{"layout":{"type":"pane","key":5}}]}]});
        write_atomic(&p.file, &serde_json::to_vec(&own).unwrap()).unwrap();
        assert_eq!(
            fs::metadata(&p.file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let (m, next) = load(&p, &Log::none());
        assert_eq!((m.doc, next), (own, 6));

        fs::write(&p.file, br#"{"version":99,"windows":[]}"#).unwrap();
        let (m, next) = load(&p, &Log::none());
        assert_eq!((m, next), (Model::default(), 1));
        assert!(p.file.with_file_name("session.json.v99.bak").exists());
        assert!(!p.file.exists());

        fs::write(&p.file, b"{ cut").unwrap();
        let _ = load(&p, &Log::none());
        assert!(p.file.with_file_name("session.json.bad").exists());

        // Too large to read: set aside too, so the first save cannot overwrite it.
        let big = usize::try_from(MAX_FILE_BYTES).unwrap() + 1;
        fs::write(&p.file, vec![b' '; big]).unwrap();
        let (m, next) = load(&p, &Log::none());
        assert_eq!((m, next), (Model::default(), 1));
        assert!(!p.file.exists());
        assert_eq!(
            fs::metadata(p.file.with_file_name("session.json.bad"))
                .unwrap()
                .len(),
            MAX_FILE_BYTES + 1
        );
    }

    #[test]
    fn an_overridden_directory_imports_nothing() {
        let d = tempfile::tempdir().unwrap();
        let p = StatePaths::for_dir(d.path(), false);
        assert_eq!(p.import, None);
        assert_eq!(load(&p, &Log::none()).1, 1);
    }
}
