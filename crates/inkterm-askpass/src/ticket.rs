//! One saved answer for each hop of a connection, and no second one while the first may have been
//! refused (FR-HOST-7): a stale password must not lock the account.
//!
//! The app makes a folder for each connection, `.../connect/<nonce>/` (0700), with one file
//! `ticket.<n>` for each hop that has a saved password, in the order of the hops: three lines, the
//! item's id, the user and the host. Answering renames it to `sent.<n>`. A login removes the mark
//! (`LocalCommand`), and so does the question of a later hop. While a mark of an item is there, in
//! any connection's folder, nothing is sent for that item.
//!
//! When a pane ends with its mark still there, the app writes `hold.<item>` beside the folders and
//! only then removes the folder. While that file is there the person types the password. The app
//! keeps the hold in its own state as well and writes the file again after a restart.

use std::fs::{self, File};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::item::{valid_host, valid_user};

/// Longest wait for another connection's answer to be accepted.
pub const PATIENCE: Duration = Duration::from_secs(if cfg!(feature = "test-keychain") {
    1
} else {
    20
});
/// Most hops of a connection.
const HOPS: u8 = 9;

/// A login that still may get its saved password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    /// Place of the hop, from 1.
    pub n: u8,
    /// The Keychain item's id.
    pub item: String,
    /// As in `ssh`'s question.
    pub user: String,
    /// As in `ssh`'s question.
    pub host: String,
}

/// An item id: what the app makes, a short name without a path in it.
#[must_use]
pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn parse(n: u8, text: &str) -> Option<Ticket> {
    let mut l = text.lines();
    let (item, user, host) = (l.next()?, l.next()?, l.next()?);
    (l.next().is_none() && valid_id(item) && valid_user(user) && valid_host(host)).then(|| Ticket {
        n,
        item: item.to_owned(),
        user: user.to_owned(),
        host: host.to_owned(),
    })
}

/// The folder of one connection.
#[derive(Debug)]
pub struct Connection {
    dir: PathBuf,
}

impl Connection {
    /// Opens the folder: absolute, ours, closed to others, as its parent.
    ///
    /// # Errors
    /// The folder is missing or open to other users.
    pub fn open(dir: &Path) -> io::Result<Self> {
        let parent = dir.parent().filter(|_| dir.is_absolute());
        let parent = parent.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        for d in [dir, parent] {
            let m = fs::symlink_metadata(d)?;
            // SAFETY: `geteuid` has no arguments and cannot fail.
            let me = unsafe { libc::geteuid() };
            if !m.is_dir() || m.uid() != me || m.mode() & 0o077 != 0 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
        }
        Ok(Self {
            dir: dir.to_owned(),
        })
    }

    fn file(&self, kind: &str, n: u8) -> PathBuf {
        self.dir.join(format!("{kind}.{n}"))
    }

    /// The tickets that are left, in the order of the hops. A faulty one counts as none.
    #[must_use]
    pub fn tickets(&self) -> Vec<Ticket> {
        (1..=HOPS)
            .filter_map(|n| parse(n, &fs::read_to_string(self.file("ticket", n)).ok()?))
            .collect()
    }

    /// A question of hop `n` shows that the hops before it have let the person in.
    pub fn passed_before(&self, n: u8) {
        for k in 1..n {
            let _ = fs::remove_file(self.file("sent", k));
        }
    }

    /// Whether an answer for `item` is open in any connection. Unreadable folders count as open:
    /// the question then goes to the person.
    fn is_open(&self, item: &str) -> bool {
        let root = self.dir.parent().unwrap_or(&self.dir);
        let Ok(list) = fs::read_dir(root) else {
            return true;
        };
        for d in list {
            let Ok(d) = d else { return true };
            if !d.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            for n in 1..=HOPS {
                match fs::read_to_string(d.path().join(format!("sent.{n}"))) {
                    Ok(t) if t.lines().next() == Some(item) => return true,
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => return true,
                }
            }
        }
        false
    }

    /// Whether the item is on hold. Anything but "no such file" counts as a hold.
    fn is_held(&self, item: &str) -> bool {
        let f = self.dir.with_file_name(format!("hold.{item}"));
        !fs::symlink_metadata(f).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    }

    /// Waits until no answer for the item is open. `false` = one still is, or the item is on hold.
    #[must_use]
    pub fn wait_clear(&self, item: &str, patience: Duration) -> bool {
        let end = Instant::now() + patience;
        loop {
            // In this order: the hold is written before the mark goes away.
            let open = self.is_open(item);
            if self.is_held(item) {
                return false;
            }
            if !open {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            sleep(Duration::from_millis(100));
        }
    }

    /// Uses the ticket up: from now on its answer is open. `false` = it is gone, or another
    /// connection's answer is open; nothing may be sent then.
    #[must_use]
    pub fn claim(&self, t: &Ticket, patience: Duration) -> bool {
        let end = Instant::now() + patience;
        loop {
            {
                // One helper at a time looks and marks.
                let Some(_lock) = self.lock() else {
                    return false;
                };
                let open = self.is_open(&t.item);
                if self.is_held(&t.item) {
                    return false;
                }
                if !open {
                    return fs::rename(self.file("ticket", t.n), self.file("sent", t.n)).is_ok();
                }
            }
            if Instant::now() >= end {
                return false;
            }
            sleep(Duration::from_millis(100));
        }
    }

    /// The lock shared by all connections; released when the file is closed.
    fn lock(&self) -> Option<File> {
        let f = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.parent()?.join("lock"))
            .ok()?;
        // SAFETY: the descriptor is open for as long as `f` lives.
        (unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } == 0).then_some(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const NOW: Duration = Duration::ZERO;

    fn root() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        fs::set_permissions(t.path(), fs::Permissions::from_mode(0o700)).unwrap();
        t
    }

    fn conn(root: &Path, name: &str, tickets: &[&str]) -> Connection {
        let d = root.join(name);
        fs::create_dir(&d).unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
        for (i, t) in tickets.iter().enumerate() {
            fs::write(d.join(format!("ticket.{}", i + 1)), t).unwrap();
        }
        Connection::open(&d).unwrap()
    }

    #[test]
    fn a_ticket_works_once() {
        let r = root();
        let c = conn(r.path(), "a", &["pam\nink\npam.example\n"]);
        let t = c.tickets().remove(0);
        assert_eq!((t.n, t.user.as_str()), (1, "ink"));
        assert!(c.claim(&t, NOW));
        assert!(c.tickets().is_empty());
        assert!(!c.claim(&t, NOW));
    }

    #[test]
    fn an_open_answer_holds_every_connection_with_the_item() {
        let r = root();
        let a = conn(r.path(), "a", &["pam\nink\npam.example\n"]);
        let b = conn(r.path(), "b", &["pam\nink\npam.example\n"]);
        let other = conn(r.path(), "c", &["jump\nink\njump.example\n"]);
        assert!(a.claim(&a.tickets()[0], NOW));
        assert!(!b.wait_clear("pam", NOW));
        assert!(!b.claim(&b.tickets()[0], NOW));
        assert_eq!(b.tickets().len(), 1, "a refused claim keeps the ticket");
        assert!(other.claim(&other.tickets()[0], NOW));
        // The login of `a` removes its mark.
        fs::remove_file(r.path().join("a/sent.1")).unwrap();
        assert!(b.wait_clear("pam", NOW));
        assert!(b.claim(&b.tickets()[0], NOW));
    }

    #[test]
    fn a_hold_outlives_the_connection() {
        let r = root();
        let a = conn(r.path(), "a", &["pam\nink\npam.example\n"]);
        assert!(a.claim(&a.tickets()[0], NOW));
        fs::write(r.path().join("hold.pam"), "").unwrap();
        fs::remove_dir_all(r.path().join("a")).unwrap();
        let b = conn(
            r.path(),
            "b",
            &["pam\nink\npam.example\n", "jump\nink\nj\n"],
        );
        assert!(!b.wait_clear("pam", PATIENCE), "a hold is not waited for");
        assert!(!b.claim(&b.tickets()[0], PATIENCE));
        assert!(b.claim(&b.tickets()[1], NOW), "another item is free");
        fs::remove_file(r.path().join("hold.pam")).unwrap();
        assert!(b.claim(&b.tickets()[0], NOW));
    }

    #[test]
    fn a_later_hop_clears_the_earlier_ones() {
        let r = root();
        let c = conn(
            r.path(),
            "a",
            &["pam\nink\njump.example\n", "pam\nink\n10.0.0.11\n"],
        );
        let t = c.tickets();
        assert!(c.claim(&t[0], NOW));
        assert!(!c.claim(&t[1], NOW));
        c.passed_before(2);
        assert!(c.claim(&t[1], NOW));
    }

    #[test]
    fn many_at_once_send_one() {
        let r = root();
        let all: Vec<_> = (0..8)
            .map(|i| conn(r.path(), &format!("c{i}"), &["pam\nink\npam.example\n"]))
            .collect();
        let sent = std::thread::scope(|s| {
            let h: Vec<_> = all
                .iter()
                .map(|c| s.spawn(|| c.claim(&c.tickets()[0], NOW)))
                .collect();
            h.into_iter()
                .filter(|_| true)
                .map(|h| h.join().unwrap())
                .filter(|x| *x)
                .count()
        });
        assert_eq!(sent, 1);
    }

    #[test]
    fn faulty_tickets_and_open_folders_count_as_none() {
        let r = root();
        let c = conn(
            r.path(),
            "a",
            &[
                "../x\nink\nh\n",
                "pam\n-x\nh\n",
                "pam\nink\n",
                "pam\nink\nh\nmore\n",
            ],
        );
        assert!(c.tickets().is_empty());
        fs::set_permissions(r.path().join("a"), fs::Permissions::from_mode(0o750)).unwrap();
        assert!(Connection::open(&r.path().join("a")).is_err());
        assert!(Connection::open(Path::new("a")).is_err());
        assert!(Connection::open(&r.path().join("missing")).is_err());
    }
}
