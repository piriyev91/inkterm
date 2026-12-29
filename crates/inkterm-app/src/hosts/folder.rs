//! The folder of each connection and the items on hold (FR-HOST-4, FR-HOST-7).
//!
//! ```text
//! $TMPDIR/inkterm-<uid>/connect/        0700
//!     hold.<item>                       the item's password is not sent by itself
//!     <nonce>/                          0700, one connection
//!         config  owner                 the generated file, the process that made it
//!         ticket.<n>  sent.<n>          the marks of the helper
//! ```
//!
//! A connection that ends with a `sent` mark was not let in after the password went out: its item
//! goes on hold, or a stale password would lock the account. `$TMPDIR` may be emptied by macOS, so
//! the holds are kept beside the session file as well and written again before every connect.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use inkterm_config::hosts::valid_id;
use inkterm_core::hosts::connect::{Hop, config_text, tickets, usable_path};

/// Most hops the helper knows.
const HOPS: usize = 9;

/// The connect folders of this user and the holds.
#[derive(Debug)]
pub(crate) struct Folders {
    root: PathBuf,
    /// Where the holds are kept for good; `None` keeps them for this run only.
    state: Option<PathBuf>,
    held: BTreeSet<String>,
}

/// Whether `s` is a name [`Folders::make`] gives.
pub(crate) fn valid_nonce(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn nonce() -> io::Result<String> {
    let mut raw = [0u8; 16];
    io::Read::read_exact(&mut fs::File::open("/dev/urandom")?, &mut raw)?;
    Ok(raw.iter().flat_map(|b| [b >> 4, b & 15]).map(hex).collect())
}

fn hex(b: u8) -> char {
    char::from(b"0123456789abcdef"[usize::from(b & 15)])
}

fn write(path: &Path, text: &str) -> io::Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(text.as_bytes())
}

impl Folders {
    /// The folders under `root`; the holds of earlier runs are read from `state`.
    pub(crate) fn new(root: PathBuf, state: Option<PathBuf>) -> Self {
        let held = state
            .as_deref()
            .and_then(|p| fs::read_to_string(p).ok())
            .map(|t| {
                t.lines()
                    .filter(|l| valid_item(l))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Self { root, state, held }
    }

    /// Whether the password of `item` is on hold.
    pub(crate) fn is_held(&self, item: &str) -> bool {
        self.held.contains(item)
    }

    /// Makes the folder of a connection over `hops`; returns its name.
    ///
    /// # Errors
    /// The folder cannot be made, or its path cannot stand in the generated file.
    pub(crate) fn make(&self, hops: &[Hop]) -> io::Result<String> {
        self.ready()?;
        let name = nonce()?;
        let dir = self.root.join(&name);
        let text = dir
            .to_str()
            .filter(|d| usable_path(d))
            .ok_or_else(|| io::Error::other("the path of the temporary folder is not usable"))?;
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let fill = || {
            write(&dir.join("owner"), &std::process::id().to_string())?;
            write(&dir.join("config"), &config_text(hops, text))?;
            for (n, ticket) in tickets(hops) {
                write(&dir.join(format!("ticket.{n}")), &ticket)?;
            }
            Ok::<(), io::Error>(())
        };
        fill().inspect_err(|_| {
            let _ = fs::remove_dir_all(&dir);
        })?;
        Ok(name)
    }

    /// The folder `name`.
    pub(crate) fn dir(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// The root, closed to others, with the holds in it.
    fn ready(&self) -> io::Result<()> {
        if let Some(parent) = self.root.parent() {
            crate::ipc::ensure_dir(parent).map_err(io::Error::other)?;
        }
        crate::ipc::ensure_dir(&self.root).map_err(io::Error::other)?;
        self.held
            .iter()
            .try_for_each(|i| write(&self.root.join(format!("hold.{i}")), ""))
    }

    /// The connection `name` is over. Returns the items that went on hold.
    pub(crate) fn end(&mut self, name: &str) -> Vec<String> {
        if !valid_nonce(name) {
            return Vec::new();
        }
        let dir = self.dir(name);
        let mut refused: Vec<String> = (1..=HOPS)
            .filter_map(|n| fs::read_to_string(dir.join(format!("sent.{n}"))).ok())
            .filter_map(|t| t.lines().next().map(str::to_owned))
            .filter(|i| valid_item(i))
            .collect();
        refused.dedup();
        if !refused.is_empty() {
            self.held.extend(refused.iter().cloned());
            // The hold is there before the mark goes: another connection's helper looks in the
            // other order (`ticket.rs`).
            if let Err(e) = self.ready() {
                tracing::warn!("hosts: a hold could not be written: {e}");
                return refused;
            }
            self.save();
        }
        if let Err(e) = fs::remove_dir_all(&dir)
            && e.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!("hosts: a connect folder stays: {e}");
        }
        refused
    }

    /// The person wants the password of `item` sent again, or gave a new one.
    pub(crate) fn release(&mut self, item: &str) {
        if !valid_item(item) {
            return;
        }
        self.held.remove(item);
        let _ = fs::remove_file(self.root.join(format!("hold.{item}")));
        self.save();
    }

    /// Ends every connection that no pane has: `live` names the folders in use. A folder of
    /// another Inkterm that still runs is not touched.
    pub(crate) fn sweep(&mut self, live: &BTreeSet<String>) {
        let Ok(list) = fs::read_dir(&self.root) else {
            return;
        };
        for d in list.flatten() {
            let name = d.file_name().to_string_lossy().into_owned();
            if !valid_nonce(&name) || live.contains(&name) || self.is_of_another(&name) {
                continue;
            }
            self.end(&name);
        }
    }

    fn is_of_another(&self, name: &str) -> bool {
        let owner = fs::read_to_string(self.dir(name).join("owner"))
            .ok()
            .and_then(|t| t.trim().parse::<libc::pid_t>().ok())
            .filter(|p| *p > 1);
        owner.is_some_and(|pid| {
            u32::try_from(pid) != Ok(std::process::id())
                // SAFETY: signal 0 only asks whether the process is there.
                && unsafe { libc::kill(pid, 0) } == 0
        })
    }

    fn save(&self) {
        let Some(path) = &self.state else { return };
        let mut text: String = self.held.iter().flat_map(|i| [i.as_str(), "\n"]).collect();
        if text.is_empty() {
            text.push('\n');
        }
        if let Err(e) = crate::layout::session::write_atomic(path, text.as_bytes()) {
            tracing::warn!("hosts: the holds could not be saved: {e}");
        }
    }
}

/// An item id of `inkterm_core::hosts::connect`.
fn valid_item(s: &str) -> bool {
    s.strip_prefix("gw-")
        .or_else(|| s.strip_prefix("host-"))
        .is_some_and(valid_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    fn hops() -> Vec<Hop> {
        ["jump.example", "db.example"]
            .map(|a| Hop {
                address: a.into(),
                port: 22,
                user: Some("ink".into()),
                item: Some("gw-jump".into()),
            })
            .into()
    }

    struct Rig {
        dir: tempfile::TempDir,
    }

    impl Rig {
        fn new() -> Self {
            let dir = tempfile::Builder::new().prefix("ikh").tempdir().unwrap();
            Self { dir }
        }
        fn folders(&self) -> Folders {
            Folders::new(
                self.dir.path().join("inkterm-1").join("connect"),
                Some(self.dir.path().join("state").join("holds")),
            )
        }
    }

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    /// What the helper does when it answers hop `n`.
    fn answer(f: &Folders, name: &str, n: u8) {
        let d = f.dir(name);
        fs::rename(d.join(format!("ticket.{n}")), d.join(format!("sent.{n}"))).unwrap();
    }

    #[test]
    fn a_folder_is_private_and_goes() {
        let rig = Rig::new();
        let mut f = rig.folders();
        let name = f.make(&hops()).unwrap();
        assert!(valid_nonce(&name));
        let d = f.dir(&name);
        assert_eq!((mode(&d), mode(d.parent().unwrap())), (0o700, 0o700));
        for file in ["config", "owner", "ticket.1", "ticket.2"] {
            assert_eq!(mode(&d.join(file)), 0o600, "{file}");
        }
        assert_ne!(name, f.make(&hops()).unwrap());
        assert!(f.end(&name).is_empty());
        assert!(!d.exists() && !f.is_held("gw-jump"));
        assert!(f.end("../../x").is_empty());
    }

    #[test]
    fn a_refused_password_goes_on_hold_until_released() {
        let rig = Rig::new();
        let mut f = rig.folders();
        let name = f.make(&hops()).unwrap();
        answer(&f, &name, 1);
        assert_eq!(f.end(&name), ["gw-jump"]);
        let mark = f.dir("hold.gw-jump");
        assert!(mark.exists());
        // macOS emptied the temporary folder and the app started again: the hold comes back
        // before the next connection can ask.
        fs::remove_dir_all(f.dir("")).unwrap();
        let mut f = rig.folders();
        assert!(f.is_held("gw-jump"));
        f.make(&hops()).unwrap();
        assert!(mark.exists());
        f.release("gw-jump");
        assert!(!mark.exists());
        assert!(!rig.folders().is_held("gw-jump"));
    }

    #[test]
    fn a_sweep_holds_what_ended_unseen_and_leaves_the_rest() {
        let rig = Rig::new();
        let mut f = rig.folders();
        let (live, dead, other) = (
            f.make(&hops()).unwrap(),
            f.make(&hops()).unwrap(),
            f.make(&hops()).unwrap(),
        );
        answer(&f, &dead, 1);
        // SAFETY: no arguments, cannot fail.
        let parent = unsafe { libc::getppid() };
        write(&f.dir(&other).join("owner"), &parent.to_string()).unwrap();
        f.sweep(&[live.clone()].into());
        assert!(f.dir(&live).exists() && f.dir(&other).exists());
        assert!(!f.dir(&dead).exists() && f.is_held("gw-jump"));
    }

    #[test]
    fn a_path_that_ssh_would_expand_is_refused() {
        let rig = Rig::new();
        let f = Folders::new(rig.dir.path().join("a%h").join("connect"), None);
        assert!(f.make(&hops()).is_err());
    }
}
