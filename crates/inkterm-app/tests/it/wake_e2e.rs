//! T-WAKE (refactor step 3, `docs/specs/refactor-step3.md`): pane wakeups through the real
//! event path. The real debug binary runs HIDDEN (`--bench-hidden`, D133) with the cargo
//! feature `e2e-hooks`; the hook `INKTERM_WAKE_E2E=two-windows` (`src/win/wake_e2e.rs`) opens a
//! second window, types an `echo` loop into the first window's real `/bin/sh` and reports, per
//! window, how many pane wakeups it was served in 5 s.
//!
//! Needs a logged-in GUI session, so the test is ignored by `cargo test` and runs with
//! `just e2e-wake`. The run is isolated like the others: cleared environment, temporary HOME,
//! XDG folders and TMPDIR.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::process::ExitStatusExt as _;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

/// `key=<n>` of the report line of window `role`.
fn count(stderr: &str, role: &str, key: &str) -> u64 {
    let prefix = format!("wake e2e: window={role} ");
    let line = stderr
        .lines()
        .find(|l| l.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no report line of the {role} window\n{stderr}"));
    line.split_whitespace()
        .find_map(|f| f.strip_prefix(&format!("{key}=")))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("no {key}= in {line:?}"))
}

#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-wake`"]
fn a_pane_wakeup_serves_its_window() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-wake-e2e-")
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
        .env("INKTERM_WAKE_E2E", "two-windows")
        .env("PATH", "/usr/bin:/bin:/usr/sbin")
        .env("RUST_BACKTRACE", "1")
        .arg("--config")
        .arg(dir.join("cfg/inkterm.toml"))
        .args([
            "--bench-hidden",
            "--exit-after",
            "30000",
            "--cursor-blink",
            "off",
            "--no-flicker",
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
    for l in stderr.lines().filter(|l| l.starts_with("wake e2e:")) {
        println!("{l}");
    }
    assert!(
        stderr.contains("wake e2e: done events=") && stderr.contains(" windows=2"),
        "no summary line of two windows\n{stderr}"
    );
    let busy = count(&stderr, "busy", "wakes");
    assert!(
        busy >= 20,
        "the busy window was served {busy} wakeups\n{stderr}"
    );
    assert!(
        count(&stderr, "busy", "redraws") >= 1,
        "the busy window got no redraw\n{stderr}"
    );
    // The idle window's count is printed above; refactor step 3 Part B asserts it.
    let _ = count(&stderr, "idle", "wakes");
}
