//! Father Frost in the dark corner through the production path (T-WAN `wan_e2e`): the real debug
//! binary runs HIDDEN (`--bench-hidden`, D133: no window is ever shown). The debug-only hook
//! `INKTERM_WANDERER_E2E` makes the first appearance due one second after start and treats the
//! hidden window as visible with an unlit corner and in season (whatever today's date);
//! everything else is the real path (scheduler deadline, 24 fps frames, release). The test
//! asserts that one appearance ran, that it rendered about 24 frames per second for 13.1 s
//! (`wanderer::DURATION`, 315 frames), and that no further frame was rendered over the 5 s that
//! follow (SPEC 9 idle row, `wan_idle_after_end`).
//!
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so it is
//! ignored by `cargo test` and run with `just e2e-wanderer` (needs the cargo feature `e2e-hooks`). Everything runs from `target/` with
//! a temporary HOME / XDG / TMPDIR; no installed Inkterm and no running instance is touched.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::process::ExitStatusExt as _;
use std::process::Command;

/// Value of `key=` in the first stderr line that starts with `prefix`.
fn field(stderr: &str, prefix: &str, key: &str) -> Option<u64> {
    let line = stderr.lines().find(|l| l.contains(prefix))?;
    let rest = line.split(&format!("{key}=")).nth(1)?;
    rest.split_whitespace().next()?.parse().ok()
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-wanderer"]
fn one_appearance_runs_at_24_fps_and_then_nothing_renders() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-wan-e2e-")
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "config", "state", "tmp"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let out = Command::new(env!("CARGO_BIN_EXE_inkterm"))
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_WANDERER_E2E", "1")
        .env("RUST_BACKTRACE", "1")
        .args([
            "--bench-hidden",
            // Started after ~1 s, 13.1 s long, then more than 5 s of quiet.
            "--exit-after",
            "21000",
            "--no-flicker",
            "--cursor-blink",
            "off",
            "-e",
            "/bin/sh",
            "-c",
            "printf 'hello world\\n'; sleep 30",
        ])
        .output()
        .expect("start inkterm");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.signal().is_none() && out.status.code() == Some(0),
        "inkterm ended with {:?} (signal {:?})\n{stderr}",
        out.status.code(),
        out.status.signal()
    );
    assert!(!stderr.contains("panicked"), "panic\n{stderr}");
    assert!(
        stderr.contains("wanderer e2e: started"),
        "no appearance started\n{stderr}"
    );
    let frames = field(&stderr, "wanderer e2e: ended", "frames")
        .unwrap_or_else(|| panic!("the appearance never ended\n{stderr}"));
    let ms = field(&stderr, "wanderer e2e: ended", "ms").expect("duration");
    let drawn = field(&stderr, "wanderer e2e: ended", "wanderer_frames").expect("wanderer frames");
    eprintln!("wanderer e2e: {ms} ms, {drawn} wanderer frames, {frames} frames");
    assert!(
        (12900..=14100).contains(&ms),
        "the appearance lasts 13.1 s: {ms} ms\n{stderr}"
    );
    // 315 frames at 24 fps; frames may be skipped under load, never invented.
    assert!(
        (265..=315).contains(&drawn),
        "about 24 fps for 13.1 s: {drawn} wanderer frames\n{stderr}"
    );
    assert!(
        (265..=330).contains(&frames),
        "rendered frames follow the wanderer's: {frames}\n{stderr}"
    );
    let after = field(
        &stderr,
        "wanderer e2e: frames_after_end",
        "frames_after_end",
    )
    .unwrap_or_else(|| panic!("no idle report\n{stderr}"));
    // The frame that takes him away may follow the report; then no frame and no timer for the
    // rest of the run (more than 5 s).
    assert!(
        after <= 1,
        "{after} frames rendered after the appearance ended\n{stderr}"
    );
}
