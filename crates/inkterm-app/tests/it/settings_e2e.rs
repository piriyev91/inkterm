//! T-SET through the real AppKit path (FR-SET-1, FR-SET-7).
//!
//! `set_offscreen_window_writes_file`: the real debug binary builds the real Settings window in
//! an `NSWindow` that is never ordered front (`--settings-selftest`, debug builds), on a temp
//! config file, and drives its controls with `sendAction`: a switch and a slider each change the
//! file by exactly one line and fire the reload once, every control carries its row label, and so
//! on (the checks print `PASS name` / `FAIL name: why`). It needs a window-server connection (an
//! offscreen window still talks to it), like any test that creates an `NSWindow`.
//!
//! `set_no_webkit`: no web view anywhere (SEC-7, D162): no `WebKit` source API, no
//! `objc2-web-kit` in the lock file, no `WebKit` in the binary's load commands.
//!
//! Everything runs from `target/` with a temporary HOME / XDG / TMPDIR; no installed Inkterm,
//! config, session or socket is touched.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["home", "config", "tmp", "out"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    dir
}

fn isolated(dir: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_inkterm"));
    c.env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("TMPDIR", dir.join("tmp"));
    c
}

/// The checks the self-test must report, by name.
const EXPECTED: &[&str] = &[
    "accessibility_labels",
    "switch_writes_one_line",
    "switch_reloads_once",
    "slider_writes_stepped_value",
    "slider_reloads_once_more",
    "typed_value_is_clamped_with_the_loader_warning",
    "not_a_number_is_not_written",
    "dimmed_row_is_disabled",
    "focus_ring_follows_the_section",
    "play_sample_uses_the_shown_pack_and_volume",
    "weather_row_writes_effects_weather",
    "kitty_cancel_writes_nothing",
    "kitty_turn_on_writes",
    "kitty_off_needs_no_confirmation",
    "default_removes_the_key",
    "open_config_file_button",
    "claude_resume_button_switches",
    "recorder_suspends_and_restores_hotkey",
    "recorded_chord_is_written",
    "profile_override_is_read_only",
    "missing_font_family_stays_shown_and_marked",
    "colour_is_converted_to_srgb",
    "perform_close_closes_the_window",
    "switch_draws_the_design_colours",
    "switch_off_border_colour",
    "switch_accessibility_role_and_value",
    "space_toggles_the_switch_and_writes",
    "segments_draw_ink_selection",
    "segments_children_roles_values_and_press",
    "segments_keys_and_mouse_hit_testing",
    "switch_mouse_up_and_disabled_state",
    "switch_renders_at_2x",
    "tab_reaches_the_switch",
    "no_stray_files",
];

#[test]
#[cfg(debug_assertions)]
#[ignore = "needs a window-server connection: just e2e-settings"]
fn set_offscreen_window_writes_file() {
    let dir = scratch("settings-selftest");
    let out = isolated(&dir)
        .arg("--settings-selftest")
        .arg(dir.join("out"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "self-test failed ({:?}):\n{stdout}\n{stderr}",
        out.status
    );
    for name in EXPECTED {
        assert!(
            stdout.lines().any(|l| l == format!("PASS {name}")),
            "no `PASS {name}` in:\n{stdout}\n{stderr}"
        );
    }
    assert!(!stdout.contains("FAIL"), "{stdout}");
    // Nothing escaped the temp directory: the user's config directory was not created.
    assert!(!dir.join("home").join(".config").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn set_no_webkit() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // No WebKit source API in non-test source (the net-guard grep of `just net-guard`).
    let mut hits = Vec::new();
    let mut stack = vec![root.join("crates")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if !matches!(name.as_str(), "tests" | "benches" | "target") {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "rs") && name != "tests.rs" {
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                for word in ["WKWebView", "NSURLRequest", "NSURLSession"] {
                    if text.contains(word) {
                        hits.push(format!("{}: {word}", p.display()));
                    }
                }
            }
        }
    }
    assert!(hits.is_empty(), "{hits:?}");
    // No web-kit binding in the dependency graph.
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
    assert!(
        !lock.contains("objc2-web-kit"),
        "objc2-web-kit is in Cargo.lock"
    );
    // The binary does not link WebKit.
    let otool = Command::new("/usr/bin/otool")
        .arg("-L")
        .arg(env!("CARGO_BIN_EXE_inkterm"))
        .output()
        .unwrap();
    let libs = String::from_utf8_lossy(&otool.stdout);
    assert!(
        otool.status.success() && !libs.is_empty(),
        "otool -L failed"
    );
    assert!(!libs.contains("WebKit"), "the binary links WebKit:\n{libs}");
}
