//! The AI status actor through the production path (docs/specs/ai-motion.md section 5): the real
//! debug binary runs HIDDEN (`--bench-hidden`: no window is ever shown), a shell reports states
//! with OSC 7501 and the debug-only hook `INKTERM_ACTOR_E2E` tells what the window played.
//!
//! Needs a logged-in GUI session, so it is ignored by `cargo test` and run with `just e2e-actor`
//! (cargo feature `e2e-hooks`). Temporary HOME / XDG / TMPDIR; no installed Inkterm is touched.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::Command;

/// Runs `script` in a hidden window for `ms`; its stderr.
pub(crate) fn run(script: &str, ms: u32, hook: bool, config: &str) -> String {
    let tmp = tempfile::Builder::new()
        .prefix("ik-act-")
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "config/inkterm", "state", "tmp"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(dir.join("config/inkterm/inkterm.toml"), config).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_inkterm"));
    if hook {
        cmd.env("INKTERM_ACTOR_E2E", "1");
    }
    let out = cmd
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("TMPDIR", dir.join("tmp"))
        .args(["--bench-hidden", "--exit-after", &ms.to_string()])
        .args(["--no-flicker", "--cursor-blink", "off"])
        .args(["-e", "/bin/sh", "-c", script])
        .output()
        .expect("start inkterm");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
    stderr
}

pub(crate) fn field(text: &str, key: &str) -> u64 {
    text.split(&format!("{key}="))
        .nth(1)
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("no {key} in\n{text}"))
}

fn episodes(stderr: &str) -> Vec<&str> {
    stderr
        .lines()
        .filter_map(|l| l.strip_prefix("actor e2e: started group="))
        .map(|l| l.split(' ').next().unwrap())
        .collect()
}

const SCRIPT: &str = "say() { printf '\\033]7501;%s\\033\\\\' \"$1\"; }; sleep 1; \
    say state=working; sleep 2; say state=blocked:kind=question; sleep 2; say state=done; sleep 20";

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-actor"]
fn the_states_play_and_the_window_is_idle_after_the_last() {
    let err = run(SCRIPT, 11_000, true, "");
    assert_eq!(episodes(&err), ["Working", "Blocked", "Done"], "{err}");
    // About 7.5 s of clips of 15 to 40 frames a second.
    let drawn = field(err.rsplit("ended").next().unwrap(), "drawn");
    assert!((90..=330).contains(&drawn), "{drawn}\n{err}");
    // The frame that removes the picture, and none after it.
    assert!(field(&err, "frames_after_end") <= 1, "{err}");
}

/// Reports that show nothing (idle after the result, the end of the session) ask for no frames: a
/// deadline left behind would spin the event loop.
#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-actor"]
fn reports_that_show_nothing_leave_the_window_asleep() {
    let script = SCRIPT.replace(
        "say state=done; sleep 20",
        "say state=done; sleep 4; say state=idle; sleep 2; say state=clear; sleep 20",
    );
    let err = run(&script, 14_000, true, "[effects]\nai_motion_mood = false\n");
    assert_eq!(episodes(&err), ["Working", "Blocked", "Done"], "{err}");
    assert!(field(&err, "calls_after_end") <= 12, "{err}");
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-actor"]
fn the_configuration_pins_and_switches_off() {
    let err = run(
        SCRIPT,
        3000,
        true,
        "[effects]\nai_motion_working = \"robot\"\n",
    );
    assert!(err.contains("group=Working clip=robot"), "{err}");
    let err = run(SCRIPT, 7000, true, "[effects]\nai_motion = false\n");
    assert!(episodes(&err).is_empty(), "{err}");
}
