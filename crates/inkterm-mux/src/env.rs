//! The server's own environment (D-SS-46): empty plus an allow-list built from the login
//! environment, never copied from the process that started the server.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::sys::Account;

/// Variables read from launchd's user environment (`launchctl getenv`).
const LAUNCHD_VARS: [&str; 2] = ["SSH_AUTH_SOCK", "__CF_USER_TEXT_ENCODING"];
/// Longest `launchctl` call waited for.
const LAUNCHCTL_PATIENCE: Duration = Duration::from_millis(500);
/// The path a login shell starts from; it builds the rest (`path_helper`).
pub const BASE_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// `launchctl getenv NAME`, bounded in time; `None` when unset, failing or slow.
#[must_use]
pub fn launchd_getenv(name: &str) -> Option<String> {
    let mut child = Command::new("/bin/launchctl")
        .args(["getenv", name])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let end = Instant::now() + LAUNCHCTL_PATIENCE;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if Instant::now() >= end => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    let value = out.trim_end_matches('\n');
    (!value.is_empty() && !value.contains('\0')).then(|| value.to_owned())
}

/// The allow-list: `HOME`, `USER`, `LOGNAME`, `SHELL` from the account record, `TMPDIR` from the
/// per-user temp directory, a minimal `PATH`, and what `launchd` returns for the two
/// session variables (`uid` supplies the `__CF_USER_TEXT_ENCODING` fallback).
#[must_use]
pub fn allow_list(
    account: &Account,
    uid: u32,
    tmpdir: Option<&Path>,
    launchd: &dyn Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    let mut vars = vec![
        (
            "HOME".to_owned(),
            account.home.to_string_lossy().into_owned(),
        ),
        ("USER".to_owned(), account.user.clone()),
        ("LOGNAME".to_owned(), account.user.clone()),
        ("SHELL".to_owned(), account.shell.clone()),
        ("PATH".to_owned(), BASE_PATH.to_owned()),
    ];
    if let Some(tmp) = tmpdir {
        vars.push(("TMPDIR".to_owned(), format!("{}/", tmp.to_string_lossy())));
    }
    for name in LAUNCHD_VARS {
        match launchd(name) {
            Some(value) => vars.push((name.to_owned(), value)),
            // launchd derives it from the uid when nothing sets it (0x1F5:0:0 for uid 501).
            None if name == "__CF_USER_TEXT_ENCODING" => {
                vars.push((name.to_owned(), format!("0x{uid:X}:0:0")));
            }
            None => {}
        }
    }
    vars
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn account() -> Account {
        Account {
            user: "u".into(),
            home: PathBuf::from("/Users/u"),
            shell: "/bin/zsh".into(),
        }
    }

    #[test]
    fn the_allow_list_has_only_the_named_keys() {
        let vars = allow_list(&account(), 501, Some(Path::new("/var/folders/x/T")), &|n| {
            (n == "SSH_AUTH_SOCK").then(|| "/s".to_owned())
        });
        let mut names: Vec<&str> = vars.iter().map(|(k, _)| k.as_str()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "HOME",
                "LOGNAME",
                "PATH",
                "SHELL",
                "SSH_AUTH_SOCK",
                "TMPDIR",
                "USER",
                "__CF_USER_TEXT_ENCODING"
            ]
        );
        let get = |k: &str| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("PATH"), Some(BASE_PATH));
        assert_eq!(get("TMPDIR"), Some("/var/folders/x/T/"));
        assert_eq!(get("__CF_USER_TEXT_ENCODING"), Some("0x1F5:0:0"));
    }

    #[test]
    fn nothing_comes_from_the_calling_environment() {
        // The function takes no environment at all: a lookup closure that panics is never
        // asked for anything but the two launchd names.
        let vars = allow_list(&account(), 1, None, &|n| {
            assert!(LAUNCHD_VARS.contains(&n));
            None
        });
        assert!(vars.iter().all(|(k, _)| k != "TMPDIR"));
    }
}
