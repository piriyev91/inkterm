//! The result mark through the production path (T-MARK `mark_idle`): the real debug binary runs
//! HIDDEN (`--bench-hidden`, D133: no window is ever shown). A shell command prints OSC 133 `C`
//! then `D;0` (an OK mark) and, three seconds later, `C` then `D;1` (a failure mark); the
//! debug-only hook `INKTERM_MARK_E2E` reports each mark's start and end to stderr. The test
//! asserts that both clips showed a figure for about 2.0 s with at most 61 drawn frames each,
//! and that no frame was rendered after the last end (SPEC 9 idle row).
//!
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so it is
//! ignored by `cargo test` and run with `just e2e-mark` (cargo feature `e2e-hooks`). Everything
//! runs from `target/` with a temporary HOME / XDG / TMPDIR; no installed Inkterm is touched.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::process::ExitStatusExt as _;
use std::process::Command;

fn field(line: &str, key: &str) -> Option<u64> {
    line.split(&format!("{key}="))
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-mark"]
fn ok_and_fail_marks_show_a_figure_and_end() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-mark-e2e-")
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "config", "state", "tmp"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let script = "sleep 1; \
        printf '\\033]133;A\\007\\033]133;B\\007\\033]133;C\\007\\033]133;D;0\\007'; sleep 3; \
        printf '\\033]133;A\\007\\033]133;B\\007\\033]133;C\\007\\033]133;D;1\\007'; sleep 20";
    let out = Command::new(env!("CARGO_BIN_EXE_inkterm"))
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_MARK_E2E", "1")
        .env("RUST_BACKTRACE", "1")
        .args([
            "--bench-hidden",
            // OK at ~1 s .. 3 s, failure at ~4 s .. 6 s, then more than 5 s of quiet.
            "--exit-after",
            "12500",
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
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.signal().is_none() && out.status.code() == Some(0),
        "inkterm ended with {:?}\n{stderr}",
        out.status.code()
    );
    assert!(!stderr.contains("panicked"), "panic\n{stderr}");
    for kind in ["Ok", "Fail"] {
        assert!(
            stderr.contains(&format!("mark e2e: started kind=Some({kind})")),
            "no {kind} mark started\n{stderr}"
        );
        let line = stderr
            .lines()
            .find(|l| l.contains(&format!("mark e2e: ended kind={kind}")))
            .unwrap_or_else(|| panic!("the {kind} mark never ended\n{stderr}"));
        let ms = field(line, "ms").unwrap();
        let drawn = field(line, "mark_frames").unwrap();
        assert!(
            (1900..=2600).contains(&ms),
            "{kind}: 2.0 s, got {ms} ms\n{stderr}"
        );
        // 30 fps for 2.0 s: at most 61 frames; frames may be skipped under load, never invented.
        assert!(
            (40..=61).contains(&drawn),
            "{kind}: {drawn} mark frames\n{stderr}"
        );
    }
    let after = stderr
        .lines()
        .find(|l| l.contains("mark e2e: frames_after_end"))
        .and_then(|l| field(l, "frames_after_end"))
        .unwrap_or_else(|| panic!("no idle report\n{stderr}"));
    assert!(
        after <= 1,
        "{after} frames rendered after the last mark ended\n{stderr}"
    );
}
