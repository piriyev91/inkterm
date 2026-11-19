//! Clear-screen letter fall through the production path (T-FALL real-path test): the real debug
//! binary runs HIDDEN (`--bench-hidden`, D133: no window is ever shown) on a real PTY whose
//! child prints text and then clears the screen the way `clear` does. The debug-only hook
//! `INKTERM_FALL_E2E` arms the pane (the first user byte, FR-FX-1) and reports to stderr; the
//! test asserts that a fall started with glyphs, ended within the effect's length, and that
//! after it ended no further frame was rendered over the rest of the run (SPEC 9 idle row,
//! `fall_idle_after_end`).
//!
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so it is
//! ignored by `cargo test` and run with `just e2e-fall`. Everything runs from `target/` with a
//! temporary HOME / XDG / TMPDIR; no installed Inkterm and no running instance is touched.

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
#[ignore = "needs a GUI session (a hidden window): just e2e-fall"]
fn clear_makes_the_letters_fall_and_then_nothing_renders() {
    let dir = std::env::temp_dir().join(format!("ik-fall-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for sub in ["home", "config", "state", "tmp"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    // Text, then (after the hook armed the pane) a full clear written by the child on its own
    // (`CSI H CSI 2 J CSI 3 J`, the bytes of ncurses `clear`), then quiet until the end.
    let script = r"printf 'hello world\nsecond line\nthird line\n'; sleep 1.5; printf '\033[H\033[2J\033[3J'; sleep 12";
    let out = Command::new(env!("CARGO_BIN_EXE_inkterm"))
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_FALL_E2E", "1")
        .env("RUST_BACKTRACE", "1")
        .args([
            "--bench-hidden",
            "--exit-after",
            "11000",
            "--no-flicker",
            "--cursor-blink",
            "off",
            "-e",
            "/bin/sh",
            "-c",
            script,
        ])
        .output()
        .expect("start inkterm");
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.signal().is_none() && out.status.code() == Some(0),
        "inkterm ended with {:?} (signal {:?})\n{stderr}",
        out.status.code(),
        out.status.signal()
    );
    assert!(!stderr.contains("panicked"), "panic\n{stderr}");
    assert!(
        stderr.contains("fall e2e: armed"),
        "pane never armed\n{stderr}"
    );
    let glyphs = field(&stderr, "fall e2e: started", "glyphs")
        .unwrap_or_else(|| panic!("no fall started\n{stderr}"));
    // "hello world" (10 glyphs), "second line" (10), "third line" (9).
    assert_eq!(glyphs, 29, "glyphs of the three lines\n{stderr}");
    let frames = field(&stderr, "fall e2e: ended", "frames")
        .unwrap_or_else(|| panic!("the fall never ended\n{stderr}"));
    let ms = field(&stderr, "fall e2e: ended", "ms").expect("duration");
    assert!(frames >= 30, "a fall renders frames: {frames}");
    assert!(
        (2400..=3600).contains(&ms),
        "the effect lasts about 2.6 s: {ms} ms\n{stderr}"
    );
    let after = field(&stderr, "fall e2e: frames_after_end", "frames_after_end")
        .unwrap_or_else(|| panic!("no idle report\n{stderr}"));
    // The one frame that takes the last glyphs away may follow the report; then no frame and
    // no timer for the rest of the run (more than 5 s).
    assert!(
        after <= 1,
        "{after} frames rendered after the fall ended\n{stderr}"
    );
}
