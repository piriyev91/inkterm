//! Config file location (SPEC 7) and creation of the default file (FR-CFG-3). `--config PATH`
//! is handled by the caller.

use std::ffi::OsStr;
use std::io::{self, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

/// `$XDG_CONFIG_HOME/inkterm/inkterm.toml` when that variable is an absolute path (the XDG
/// base directory spec ignores relative values), else `$HOME/.config/inkterm/inkterm.toml`;
/// `None` without either.
#[must_use]
pub fn config_path_from(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let base = match xdg_config_home.map(Path::new) {
        Some(x) if x.is_absolute() => x.to_path_buf(),
        _ => {
            let home = Path::new(home.filter(|h| !h.is_empty())?);
            home.join(".config")
        }
    };
    Some(base.join("inkterm").join("inkterm.toml"))
}

/// [`config_path_from`] with the process environment.
#[must_use]
pub fn default_config_path() -> Option<PathBuf> {
    config_path_from(
        std::env::var_os("XDG_CONFIG_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

/// Writes the commented default file at `path` unless a file exists there (parent
/// directories are created). Returns whether it was written. Never overwrites: the file is
/// opened with `create_new` (mode 0600), so a file created concurrently is kept.
///
/// # Errors
/// Directory creation or writing failed.
pub fn create_default_file(path: &Path) -> io::Result<bool> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Mode 0600: profiles may hold secrets in `env`.
    let mut f = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(e),
    };
    f.write_all(crate::template::default_config_toml().as_bytes())?;
    f.sync_all()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_file_is_created_private() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("ik-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("d").join("inkterm.toml");
        assert!(create_default_file(&file).unwrap());
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!create_default_file(&file).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn xdg_then_home() {
        let p = |x: Option<&str>, h: Option<&str>| {
            config_path_from(x.map(OsStr::new), h.map(OsStr::new))
        };
        assert_eq!(
            p(Some("/x"), Some("/h")),
            Some(PathBuf::from("/x/inkterm/inkterm.toml"))
        );
        assert_eq!(
            p(None, Some("/h")),
            Some(PathBuf::from("/h/.config/inkterm/inkterm.toml"))
        );
        // Relative and empty XDG values are ignored.
        assert_eq!(
            p(Some("rel"), Some("/h")),
            Some(PathBuf::from("/h/.config/inkterm/inkterm.toml"))
        );
        assert_eq!(
            p(Some(""), Some("/h")),
            Some(PathBuf::from("/h/.config/inkterm/inkterm.toml"))
        );
        assert_eq!(p(None, None), None);
        assert_eq!(p(None, Some("")), None);
    }
}
