//! T-APP-REOPEN (D-APP-REOPEN-1): the Dock reopen request through the production path. The real
//! debug binary runs HIDDEN (`--bench-hidden`, D133) with the cargo feature `e2e-hooks`; the hook
//! `INKTERM_REOPEN_E2E=1` (`src/app.rs`) removes every window as the red X does and sends the
//! reopen request through the event-loop proxy, the way the Apple Event handler and the delegate
//! method do. The test asserts that one window exists again afterwards.
//!
//! The Dock click itself, the Dock menu and the delegate methods need the real app and a person
//! (the manual check is listed in D-APP-REOPEN-1, docs/DEVIATIONS.md); this covers the app side of the request.
//!
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so the test
//! is ignored by `cargo test` and runs with `just e2e-reopen`. The run is isolated like the
//! others: `env -i` style, temporary HOME, XDG folders and TMPDIR.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::process::ExitStatusExt as _;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

#[test]
#[ignore = "needs a logged-in GUI session (hidden window); run with `just e2e-reopen`"]
fn closing_the_last_window_then_reopen_opens_one() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-reopen-e2e-")
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "cfg", "state", "cache", "tmp", "work"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(
        dir.join("cfg/inkterm.toml"),
        "[shell_integration]\ninject = false\n",
    )
    .unwrap();
    let out = Command::new(BIN)
        .current_dir(dir.join("work"))
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("cfg"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_TEST_SHELL", "/bin/sh")
        .env("INKTERM_REOPEN_E2E", "1")
        .env("PATH", "/usr/bin:/bin:/usr/sbin")
        .env("RUST_BACKTRACE", "1")
        .arg("--config")
        .arg(dir.join("cfg/inkterm.toml"))
        .args([
            "--bench-hidden",
            "--exit-after",
            "2500",
            "--cursor-blink",
            "off",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("start inkterm");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.signal().is_none() && out.status.code() == Some(0),
        "inkterm ended with {:?}\n{stderr}",
        out.status.code()
    );
    assert!(!stderr.contains("panicked"), "panic\n{stderr}");
    assert!(
        stderr.contains("reopen e2e: closed windows=0"),
        "no window was left\n{stderr}"
    );
    assert!(
        stderr.contains("reopen e2e: reopened windows=1"),
        "reopen did not open a window\n{stderr}"
    );
}
