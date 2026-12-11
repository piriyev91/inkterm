//! The GUI's transport (WP-SS5a) against the real `inkterm-mux` binary: start on demand through
//! the double fork (AC-1.7), the crash-loop cap (AC-1.8), the handshake, requests and pushes,
//! the takeover `Bye { replaced }` (D-SS-54).
// Test code: a failed expectation is the failure (`clippy.toml` exempts unit tests only).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use crate::common::*;
use inkterm_mux::client::{ConnectError, ControlClient, Endpoint, Push, StartBudget, connect};
use inkterm_mux_proto::Control;

fn endpoint(dir: &Path, exe: &Path) -> Endpoint {
    Endpoint::resolve(exe.to_path_buf(), Some(dir.to_path_buf())).expect("endpoint")
}

fn real(dir: &Path) -> Endpoint {
    endpoint(dir, Path::new(env!("CARGO_BIN_EXE_inkterm-mux")))
}

/// Ends a server this test started (it is not our child, so only by pid).
struct Kill(u32);
impl Drop for Kill {
    fn drop(&mut self) {
        kill_pid(self.0);
    }
}

fn parent_of(pid: u32) -> Option<u32> {
    let out = std::process::Command::new("/bin/ps")
        .args(["-o", "ppid=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

fn client(conn: inkterm_mux::client::Welcomed) -> (ControlClient, mpsc::Receiver<Push>) {
    let (tx, rx) = mpsc::channel();
    let c = ControlClient::new(conn, move |p| {
        let _ = tx.send(p);
    })
    .expect("client");
    (c, rx)
}

/// AC-1.7 / D-SS-56: the server a GUI starts is never its child (the middle process is reaped
/// at once), so when it exits under a live GUI nothing is left to reap: no zombie.
#[test]
fn a_started_server_is_never_the_guis_child_and_leaves_no_zombie() {
    let td = TestDir::new();
    let ep = real(td.path());
    let mut budget = StartBudget::default();
    let conn = connect(&ep, &mut budget, "test").expect("connect");
    let pid = conn.welcome.server_pid;
    let _kill = Kill(pid);
    assert_ne!(parent_of(pid), Some(std::process::id()));
    let (c, pushes) = client(conn);
    assert!(matches!(
        c.request(|id| Control::ModelGet { id }, patience()),
        Ok(Control::Ok { .. })
    ));
    kill_pid(pid);
    assert_eq!(
        pushes.recv_timeout(patience()).expect("pushes end"),
        Push::Closed
    );
    assert!(wait_for(Duration::from_secs(10), || !alive(pid)));
    // Not our child: there is nothing to wait for, so no zombie can exist.
    // SAFETY: plain syscall with a null status pointer (allowed by `waitpid`).
    let waited = unsafe { libc::waitpid(pid.cast_signed(), std::ptr::null_mut(), libc::WNOHANG) };
    assert_eq!(waited, -1);
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ECHILD)
    );
}

/// AC-1.8 / D-SS-57: a server that dies at once on every start is started exactly 4 times (the
/// first start and 3 respawns), then the run gives up.
#[test]
fn a_server_that_always_dies_is_started_four_times_then_never_again() {
    let td = TestDir::new();
    let exe = td.path().join("dies");
    let count = td.path().join("starts");
    std::fs::write(&exe, "#!/bin/sh\necho start >> \"$COUNT\"\nexit 1\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut ep = endpoint(td.path(), &exe);
    ep.extra_env.push(("COUNT".into(), count.clone().into()));
    let mut budget = StartBudget::default();
    assert!(matches!(
        connect(&ep, &mut budget, "test"),
        Err(ConnectError::Exhausted)
    ));
    assert!(matches!(
        connect(&ep, &mut budget, "test"),
        Err(ConnectError::Exhausted)
    ));
    let starts = std::fs::read_to_string(&count).unwrap();
    assert_eq!(starts.lines().count(), 4);
}

/// A second GUI finds the running server without starting one and takes over: the first gets
/// `Bye { replaced }` and then the end of its connection (D-SS-54).
#[test]
fn a_second_gui_reuses_the_server_and_the_first_is_told_it_was_replaced() {
    let td = TestDir::new();
    let ep = real(td.path());
    let mut budget = StartBudget::default();
    let first = connect(&ep, &mut budget, "test").expect("first");
    let pid = first.welcome.server_pid;
    let _kill = Kill(pid);
    let (_first, pushes) = client(first);
    // An exhausted budget proves that no start is needed.
    let mut none = StartBudget::default();
    for _ in 0..4 {
        none.take(std::time::Instant::now());
    }
    let second = connect(&ep, &mut none, "test").expect("second");
    assert_eq!(second.welcome.server_pid, pid);
    let got: Vec<Push> = (0..2)
        .map(|_| pushes.recv_timeout(patience()).expect("push"))
        .collect();
    assert_eq!(got, vec![Push::Bye("replaced".into()), Push::Closed]);
}
