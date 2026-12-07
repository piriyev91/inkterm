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
    let idle = count(&stderr, "idle", "wakes");
    assert_eq!(
        idle, 0,
        "the idle window was served {idle} wakeups of the other window's pane\n{stderr}"
    );
}

/// `key=<n>` of the key report line of `src/win/key_e2e.rs`.
fn key_count(stderr: &str, key: &str) -> u64 {
    let line = stderr
        .lines()
        .find(|l| l.starts_with("key e2e: focused_marks="))
        .unwrap_or_else(|| panic!("no key report line\n{stderr}"));
    line.split_whitespace()
        .find_map(|f| f.strip_prefix(&format!("{key}=")))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("no {key}= in {line:?}"))
}

/// T-KEY (refactor step 3): a real key (`keyDown:` / `keyUp:` on the window's content view, the
/// path of the step 0 latency harness) in a window with two panes, the first one focused, marks
/// only the focused pane for a snapshot. The hook `INKTERM_KEY_E2E=split`
/// (`src/win/key_e2e.rs`) splits the window, focuses the first pane again, types the key and
/// prints the mark changes of both panes across it.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-wake`"]
fn a_key_marks_only_the_focused_pane() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-key-e2e-")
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
        .env("INKTERM_KEY_E2E", "split")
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
    for l in stderr.lines().filter(|l| l.starts_with("key e2e:")) {
        println!("{l}");
    }
    let focused = key_count(&stderr, "focused_marks");
    assert!(
        focused >= 1,
        "the key did not mark the focused pane\n{stderr}"
    );
    let other = key_count(&stderr, "other_marks");
    assert_eq!(
        other, 0,
        "the key marked the other pane {other} times\n{stderr}"
    );
}
