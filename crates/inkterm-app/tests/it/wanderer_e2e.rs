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
    appearance("1", 13.1);
}

/// The same for the visitors drawn on the GPU (FR-VIS-7): the longest and the largest one.
#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-wanderer"]
fn visitors_run_at_24_fps_and_then_nothing_renders() {
    std::thread::scope(|s| {
        s.spawn(|| appearance("raccoon", 14.6));
        s.spawn(|| appearance("ninja", 13.4));
        s.spawn(|| appearance("hunter", 19.0));
    });
}

/// The page (window without the visitor's corner) `ms` after the start of a run with `who`, whose
/// shell runs `then` after it has printed the text.
fn page(who: &str, ms: u32, then: &str) -> Vec<u8> {
    let tmp = tempfile::Builder::new()
        .prefix("ik-wan-e2e-")
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "config", "state", "tmp"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let shot = dir.join("shot.png");
    let out = Command::new(env!("CARGO_BIN_EXE_inkterm"))
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_WANDERER_E2E", who)
        .args(["--bench-hidden", "--no-flicker", "--cursor-blink", "off"])
        .args(["--shot-after", &ms.to_string()])
        .arg(&shot)
        .args(["--exit-after", &(ms + 1000).to_string()])
        .args(["-e", "/bin/sh", "-c"])
        .arg(format!(
            "i=0; while [ $i -lt 20 ]; do \
             echo \"row $i sphinx of black quartz judge my vow and pack my box with five dozen jugs\"; \
             i=$((i+1)); done; {then} sleep 30"
        ))
        .output()
        .expect("start inkterm");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(stderr.contains("wanderer e2e: started"), "{stderr}");
    let img = image::open(&shot).expect("the shot").to_rgba8();
    // He stands in the lowest quarter; the text ends above it.
    let (w, h) = img.dimensions();
    image::imageops::crop_imm(&img, 0, 0, w, h * 7 / 10)
        .to_image()
        .into_raw()
}

/// FR-VIS-10 through the production path: letters leave the page; output that leaves the page
/// as it was does not call the hunter off (D402); after the appearance it is the page it was,
/// pixel for pixel.
#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-wanderer"]
fn the_hunters_letters_come_home() {
    // An output that leaves the page as it was.
    let blank = "sleep 7; printf ' \\b';";
    let [untouched, shot, after, called_off] = std::thread::scope(|s| {
        [
            ("duck", 10_800, ""),
            ("hunter", 10_800, ""),
            ("hunter", 24_000, ""),
            ("hunter", 10_800, blank),
        ]
        .map(|(who, ms, then)| s.spawn(move || page(who, ms, then)))
        .map(|run| run.join().expect("a run"))
    });
    let differ = |a: &[u8], b: &[u8]| {
        assert_eq!(a.len(), b.len());
        a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count()
    };
    assert!(
        differ(&untouched, &shot) > 1000,
        "letters are away: {}",
        differ(&untouched, &shot)
    );
    assert_eq!(differ(&untouched, &after), 0, "after he has left");
    assert!(
        differ(&untouched, &called_off) > 1000,
        "output that left the page as it was called him off: {}",
        differ(&untouched, &called_off)
    );
}

/// One appearance of `who`, `secs` long.
fn appearance(who: &str, secs: f64) {
    let (ms_due, n) = ((secs * 1000.0) as u64, (secs * 24.0).ceil() as u64);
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
        .env("INKTERM_WANDERER_E2E", who)
        .env("RUST_BACKTRACE", "1")
        .args([
            "--bench-hidden",
            // Started after ~1 s, 13 to 15 s long, then more than 5 s of quiet.
            "--exit-after",
            "32000",
            "--no-flicker",
            "--cursor-blink",
            "off",
            "-e",
            "/bin/sh",
            "-c",
            // Enough text for the hunter's letters.
            "i=0; while [ $i -lt 20 ]; do \
             echo \"row $i sphinx of black quartz judge my vow and pack my box with five dozen jugs\"; \
             i=$((i+1)); done; sleep 30",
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
    eprintln!("wanderer e2e {who}: {ms} ms, {drawn} wanderer frames, {frames} frames");
    assert!(
        (ms_due - 200..=ms_due + 1000).contains(&ms),
        "the appearance of {who} lasts {secs} s: {ms} ms\n{stderr}"
    );
    // Every frame at 24 fps (315 of Father Frost); frames may be skipped under load, never invented.
    assert!(
        (n - 50..=n).contains(&drawn),
        "about 24 fps for {secs} s: {drawn} wanderer frames\n{stderr}"
    );
    assert!(
        (n - 50..=n + 15).contains(&frames),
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
