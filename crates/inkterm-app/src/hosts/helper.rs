//! The calls to `inkterm-askpass`, the only program that touches the saved passwords
//! (FR-HOST-8). Each call runs on a thread of its own: the helper may ask for Touch ID.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};

/// Longest answer of the helper.
const ANSWER: usize = 4096;

/// One order for the helper.
pub(crate) enum Order {
    /// Saves an item; the bytes are the whole payload.
    Set(String, Secret),
    /// Whether there is an item.
    Has(String),
    /// Removes an item.
    Delete(String),
    /// Touch ID before use.
    Touch(String, bool),
}

/// A payload with a password in it: never printed, cleared when dropped.
pub(crate) struct Secret(Vec<u8>);

impl Secret {
    /// `head` and the password behind it. The buffer has its final size from the start, so no
    /// copy of the password is left behind by a growing one.
    pub(crate) fn new(head: &str, password: &str) -> Self {
        let mut v = Vec::with_capacity(head.len() + password.len());
        v.extend_from_slice(head.as_bytes());
        v.extend_from_slice(password.as_bytes());
        Self(v)
    }

    /// The bytes; they are text of the person or of the Keychain.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// `head` and this secret behind it.
    pub(crate) fn behind(&self, head: &str) -> Self {
        let mut v = Vec::with_capacity(head.len() + self.0.len());
        v.extend_from_slice(head.as_bytes());
        v.extend_from_slice(&self.0);
        Self(v)
    }

    /// This secret as a typed line.
    pub(crate) fn line(&self) -> Self {
        let mut v = Vec::with_capacity(self.0.len() + 1);
        v.extend_from_slice(&self.0);
        v.push(b'\r');
        Self(v)
    }
}

/// Never shows the content.
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        zero(&mut self.0);
    }
}

fn zero(bytes: &mut [u8]) {
    for b in bytes {
        // SAFETY: `b` is a valid, exclusive reference; volatile keeps the write.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
}

/// Clears a password that was read from its field.
pub(crate) fn wipe(password: &mut String) {
    let mut bytes = std::mem::take(password).into_bytes();
    zero(&mut bytes);
}

impl std::fmt::Debug for Order {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// How a call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Done, or yes.
    Done,
    /// There is no such item.
    Missing,
    /// The person refused Touch ID.
    Cancelled,
    /// The helper is not there, or the Keychain refused.
    Failed,
}

impl Order {
    fn name(&self) -> &'static str {
        match self {
            Self::Set(..) => "set",
            Self::Has(_) => "has",
            Self::Delete(_) => "delete",
            Self::Touch(..) => "touch",
        }
    }

    /// Runs the helper and waits for it.
    pub(crate) fn run(&self, helper: &Path) -> Answer {
        let mut cmd = Command::new(helper);
        cmd.arg(self.name());
        match self {
            Self::Set(id, _) | Self::Has(id) | Self::Delete(id) => cmd.arg(id),
            Self::Touch(id, on) => cmd.args([id.as_str(), if *on { "on" } else { "off" }]),
        };
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
        cmd.stdin(if matches!(self, Self::Set(..)) {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        let status = cmd.spawn().and_then(|mut child| {
            let mut sent = Ok(());
            if let (Self::Set(_, secret), Some(mut pipe)) = (self, child.stdin.take()) {
                sent = pipe.write_all(&secret.0);
            }
            let status = child.wait()?;
            sent.map(|()| status)
        });
        let answer = match status.as_ref().map(std::process::ExitStatus::code) {
            Ok(Some(0)) => Answer::Done,
            Ok(Some(1)) => Answer::Missing,
            Ok(Some(4)) => Answer::Cancelled,
            _ => Answer::Failed,
        };
        if answer == Answer::Failed {
            // The status only: neither the item nor its content is logged (SEC-10).
            tracing::warn!(
                order = self.name(),
                ?status,
                "hosts: the password helper failed"
            );
        }
        answer
    }
}

/// Asks the helper on a thread for the saved password of the typed command `n` of the connection
/// in `dir` (D447). `None` comes back when the person has to type it.
pub(crate) fn give(helper: &Path, dir: &Path, n: usize) -> Receiver<Option<Secret>> {
    let (tx, rx) = channel();
    let mut cmd = Command::new(helper);
    cmd.args(["give", &n.to_string()])
        .env("INKTERM_CONNECT_DIR", dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let spawned = std::thread::Builder::new()
        .name("hosts-helper".into())
        .spawn(move || {
            let _ = tx.send(given(&mut cmd));
        });
    if let Err(e) = spawned {
        tracing::warn!("hosts: no thread for the password helper: {e}");
    }
    rx
}

fn given(cmd: &mut Command) -> Option<Secret> {
    let mut child = cmd.spawn().ok()?;
    // Larger than any answer: a buffer that grows would leave a copy behind.
    let mut out = Secret(Vec::with_capacity(ANSWER));
    let read = child
        .stdout
        .take()
        .map(|p| p.take(ANSWER as u64 - 1).read_to_end(&mut out.0));
    let ok = child.wait().is_ok_and(|s| s.success());
    if out.0.last() == Some(&b'\n') {
        out.0.pop();
    }
    (ok && matches!(read, Some(Ok(_))) && !out.0.is_empty()).then_some(out)
}

/// Runs `orders` in turn on a thread and gives the first answer that is not [`Answer::Done`], or
/// `Done`, to `then` (on that thread).
pub(crate) fn run_all(
    helper: PathBuf,
    orders: Vec<Order>,
    then: impl FnOnce(Answer) + Send + 'static,
) {
    let spawned = std::thread::Builder::new()
        .name("hosts-helper".into())
        .spawn(move || {
            let bad = orders
                .iter()
                .map(|o| o.run(&helper))
                .find(|a| *a != Answer::Done);
            then(bad.unwrap_or(Answer::Done));
        });
    if let Err(e) = spawned {
        tracing::warn!("hosts: no thread for the password helper: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    #[test]
    fn the_orders_and_answers() {
        let dir = tempfile::tempdir().unwrap();
        let stub = dir.path().join("helper");
        std::fs::write(
            &stub,
            "#!/bin/sh\necho \"$@\" >> \"$0.log\"\ncase $1 in\nset) cat > \"$0.in\";;\nhas) exit 1;;\n\
             delete) exit 3;;\ntouch) exit 4;;\n\
             give) echo \"$INKTERM_CONNECT_DIR p w\";;\nesac\n",
        )
        .unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o700)).unwrap();
        let id = || "login-a".to_owned();
        for (order, want) in [
            (
                Order::Set(id(), Secret::new("v1\npassword=", "a b\u{e9}")),
                Answer::Done,
            ),
            (Order::Has(id()), Answer::Missing),
            (Order::Delete(id()), Answer::Failed),
            (Order::Touch(id(), false), Answer::Cancelled),
        ] {
            assert_eq!(order.run(&stub), want, "{order:?}");
        }
        assert_eq!(
            std::fs::read_to_string(dir.path().join("helper.log")).unwrap(),
            "set login-a\nhas login-a\ndelete login-a\ntouch login-a off\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("helper.in")).unwrap(),
            "v1\npassword=a b\u{e9}"
        );
        assert_eq!(
            Order::Has(id()).run(&dir.path().join("missing")),
            Answer::Failed
        );
        let got = give(&stub, Path::new("/d"), 2).recv().unwrap().unwrap();
        assert_eq!(got.bytes(), b"/d p w");
        assert_eq!(got.line().bytes(), b"/d p w\r");
        assert_eq!(format!("{got:?}"), "Secret(..)");
        let none = give(&dir.path().join("missing"), Path::new("/d"), 2);
        assert!(none.recv().unwrap().is_none());
    }
}
