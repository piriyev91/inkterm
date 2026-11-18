//! D119 regression: the hotkey window (winit window whose class is swapped to an `NSPanel`
//! subclass) is shown, hidden and then dropped through the production paths: Cmd+Q
//! (`App::exiting` clears the windows) and closing the panel (`App::close_win`). Before the
//! fix winit's `WindowDelegate::drop` aborted the process (SIGABRT, "panic in a function that
//! cannot unwind") when it removed its KVO observer from the swapped window.
//!
//! Runs the real debug binary with real windows, so it needs a logged-in GUI session; it is
//! ignored by `cargo test` and run with `just e2e-hotkey`. The debug-only hook
//! `INKTERM_HOTKEY_LIFECYCLE` drives the panel without any key press; `--exit-after` makes it
//! an automation run (no single-instance forwarding, no session file).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::process::ExitStatusExt as _;
use std::process::Command;

fn run(mode: &str) {
    let dir = std::env::temp_dir().join(format!("ik-hk-life-{}-{mode}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("inkterm.toml");
    // A chord nobody else holds: the panel is created whether or not it registers.
    std::fs::write(
        &config,
        "[hotkey_window]\nenabled = true\nkey = \"ctrl+alt+shift+f12\"\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_inkterm"))
        .env("INKTERM_HOTKEY_LIFECYCLE", mode)
        .env("RUST_BACKTRACE", "1")
        .arg("--config")
        .arg(&config)
        .args(["--exit-after", "20000", "-e", "/bin/sh", "-c", "sleep 60"])
        .output()
        .expect("start inkterm");
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.signal().is_none() && out.status.code() == Some(0),
        "{mode}: inkterm ended with {:?} (signal {:?})\n{stderr}",
        out.status.code(),
        out.status.signal()
    );
    assert!(!stderr.contains("panicked"), "{mode}: panic\n{stderr}");
    // The panel really was shown (the swapped window went through AppKit's ordering paths).
    assert!(
        stderr.contains("hotkey self-test: status visible=true"),
        "{mode}: the panel never showed\n{stderr}"
    );
    if mode.starts_with("close") {
        assert!(
            stderr.contains("hotkey self-test: closed the hotkey window"),
            "{mode}: the panel was not closed\n{stderr}"
        );
    }
}

#[test]
#[ignore = "opens real windows: needs a GUI session (just e2e-hotkey)"]
fn hotkey_panel_quit_while_shown() {
    run("quit-shown");
}

#[test]
#[ignore = "opens real windows: needs a GUI session (just e2e-hotkey)"]
fn hotkey_panel_quit_while_hidden() {
    run("quit-hidden");
}

#[test]
#[ignore = "opens real windows: needs a GUI session (just e2e-hotkey)"]
fn hotkey_panel_quit_while_sliding() {
    run("quit-sliding");
}

#[test]
#[ignore = "opens real windows: needs a GUI session (just e2e-hotkey)"]
fn hotkey_panel_close_while_shown() {
    run("close-shown");
}

#[test]
#[ignore = "opens real windows: needs a GUI session (just e2e-hotkey)"]
fn hotkey_panel_close_while_sliding() {
    run("close-sliding");
}
