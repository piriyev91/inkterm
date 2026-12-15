//! The weather's own frames through the production path (`docs/specs/weather.md`, D333): the
//! real binary runs HIDDEN (`--bench-hidden`, D133: no window is ever shown) with the demo hook
//! `INKTERM_SNOW_E2E`, so it snows from the start on a packed layer. Nothing else animates: no
//! flicker, no cursor blink, no output after the first line, no Father Frost. The weather alone
//! must then render about 60 frames a second (its tick on a 1/60 s grid; a debug build drops
//! some, the bound is 20); before D333 its deadline was always ahead of the clock, the event
//! loop never drew it, and the window showed about one frame a second (a click to rain then
//! showed no rain at all).
//!
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so it is
//! ignored by `cargo test` and run with `just e2e-snow` (needs the cargo feature `e2e-hooks`).
//! Everything runs from `target/` with a temporary HOME / XDG / TMPDIR; no installed Inkterm and
//! no running instance is touched.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::process::ExitStatusExt as _;
use std::process::Command;

/// Value of `key=` in the first stderr line that contains `prefix`.
fn field(stderr: &str, prefix: &str, key: &str) -> Option<u64> {
    let line = stderr.lines().find(|l| l.contains(prefix))?;
    let rest = line.split(&format!("{key}=")).nth(1)?;
    rest.split_whitespace().next()?.parse().ok()
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-snow"]
fn the_weather_alone_renders_its_60_frames_a_second() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-snow-e2e-")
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
        .env("INKTERM_MUX_DIR", dir.join("tmp"))
        .env("INKTERM_SNOW_E2E", "4")
        .env("RUST_BACKTRACE", "1")
        .args([
            "--bench-hidden",
            "--exit-after",
            "6000",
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
    let frames = field(&stderr, "snow e2e:", "frames")
        .unwrap_or_else(|| panic!("no frame report\n{stderr}"));
    let ms = field(&stderr, "snow e2e:", "ms").expect("lifetime");
    let per_s = frames as f64 * 1000.0 / ms.max(1) as f64;
    eprintln!("snow e2e: {frames} frames in {ms} ms, {per_s:.1} per second");
    // 60 a second; frames may be skipped under load (a debug build drops some), never
    // invented. The deadline that was never drawn gave about one a second.
    assert!(
        (20.0..=62.0).contains(&per_s),
        "the weather renders about 60 frames a second: {per_s:.1}\n{stderr}"
    );
}
