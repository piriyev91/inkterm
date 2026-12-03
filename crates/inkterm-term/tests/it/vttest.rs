//! vttest sections 1, 2, 3, 6, 8 and 10 (M1 acceptance, SPEC 11, D109) driven automatically: vttest runs as
//! the child of a PTY pane at 80x24 through the production path, every screen that waits for
//! <RETURN> is captured as text and compared with an `insta` snapshot that was checked by hand
//! against vttest's own stated expectation (docs/TESTING.md lists the verdict per screen).
//! Sections 4, 5, 7, 9 and 11 (and the key part of 3.13) are a manual checklist (D109).
//!
//! Needs the vttest binary (`vttest` on `PATH` or `/opt/homebrew/bin/vttest`); run with
//! `just vttest`. Ignored in `cargo test` so `just check` does not depend on it.

#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use inkterm_term::{PtyOptions, Snapshot, TermEvent, TermSize, Terminal, TerminalConfig};

fn vttest_binary() -> Option<PathBuf> {
    let candidates = std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join("vttest"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    candidates
        .into_iter()
        .chain(std::iter::once(PathBuf::from("/opt/homebrew/bin/vttest")))
        .find(|p| p.is_file())
}

fn screen(t: &Terminal) -> (Snapshot, String) {
    let s = t.snapshot();
    let text = (0..s.rows)
        .map(|r| format!("{:02}|{}|", r, s.row_text(r)))
        .collect::<Vec<_>>();
    let cursor = format!("cursor {:?} {:?}", s.cursor.row, s.cursor.col);
    (s, format!("{cursor}\n{}", text.join("\n")))
}

/// Waits until the screen has not changed for `quiet` and `ready` holds.
fn settle(t: &Terminal, ready: impl Fn(&str) -> bool) -> String {
    let quiet = Duration::from_millis(400);
    let start = Instant::now();
    let mut last = String::new();
    let mut since = Instant::now();
    loop {
        let _ = t.take_events();
        let (_, text) = screen(t);
        if text != last {
            last = text;
            since = Instant::now();
        } else if since.elapsed() >= quiet && ready(&last) {
            return last;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "vttest did not settle:\n{last}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn is_menu(text: &str) -> bool {
    text.contains("Enter choice number")
}

/// Runs one menu section: captures every screen until vttest is back at the main menu.
fn run_section(t: &Terminal, section: u32) -> Vec<String> {
    assert!(
        t.write_input(format!("{section}\r").as_bytes()).is_ok(),
        "input"
    );
    let mut screens = Vec::new();
    for _ in 0..60 {
        let text = settle(t, |s| s.contains("RETURN") || is_menu(s));
        if is_menu(&text) && !screens.is_empty() {
            return screens;
        }
        if is_menu(&text) {
            // Still the main menu (input not seen yet): wait for the section to start.
            continue;
        }
        screens.push(text);
        assert!(t.write_input(b"\r").is_ok(), "input");
    }
    panic!("section {section} did not return to the menu");
}

/// Spawns vttest as the child of an 80x24 PTY pane and waits for its main menu.
fn spawn_vttest() -> Option<Terminal> {
    let Some(binary) = vttest_binary() else {
        eprintln!("vttest: SKIPPED - vttest is not installed");
        return None;
    };
    let options = PtyOptions {
        command: Some(vec![binary.to_string_lossy().into_owned()]),
        ..PtyOptions::default()
    };
    let size = TermSize {
        rows: 24,
        cols: 80,
        cell_width: 8,
        cell_height: 16,
    };
    let t = Terminal::spawn(size, TerminalConfig::default(), &options, || {}).expect("spawn");
    settle(&t, is_menu);
    Some(t)
}

fn quit(t: &Terminal) {
    t.write_input(b"0\r").expect("input");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if t.take_events()
            .iter()
            .any(|e| matches!(e, TermEvent::ChildExit(_)))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "needs the vttest binary; run with `just vttest`"]
fn vttest_sections_1_2_8() {
    let Some(t) = spawn_vttest() else {
        return;
    };
    for section in [1, 2, 8] {
        let screens = run_section(&t, section);
        for (i, text) in screens.iter().enumerate() {
            insta::assert_snapshot!(format!("vttest_s{section}_{:02}", i + 1), text);
        }
    }
    quit(&t);
}

/// Settles after `input` was written: waits for the screen to leave `prev` (a menu that is
/// redrawn identically never does, hence the cap) and then until `ready` holds.
fn settle_after(t: &Terminal, prev: &str, ready: impl Fn(&str) -> bool) -> String {
    let start = Instant::now();
    loop {
        let (_, text) = screen(t);
        if text != prev || start.elapsed() > Duration::from_secs(2) {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    settle(t, ready)
}

fn is_main_menu(text: &str) -> bool {
    text.contains("Test of cursor movements")
}

/// Runs one item of a sub-menu (`section` then `item`): captures every screen up to the
/// sub-menu and returns to the main menu. Return is sent as the app's
/// encoder does (CR, or CR LF while LNM is set).
fn run_item(t: &Terminal, section: u32, item: u32) -> Vec<String> {
    let (_, mut prev) = screen(t);
    assert!(
        t.write_input(format!("{section}\r").as_bytes()).is_ok(),
        "input"
    );
    prev = settle_after(t, &prev, is_menu);
    assert!(
        prev.contains(&format!("Menu {section}:")),
        "sub-menu:\n{prev}"
    );
    assert!(
        t.write_input(format!("{item}\r").as_bytes()).is_ok(),
        "input"
    );
    let mut screens = Vec::new();
    for _ in 0..20 {
        let text = settle_after(t, &prev, |s| s.contains("RETURN") || is_menu(s));
        if is_menu(&text) {
            break;
        }
        prev.clone_from(&text);
        screens.push(text);
        // Return as the app's encoder sends it: CR, or CR LF while LNM is set.
        let ret: &[u8] = if t.snapshot().modes.line_feed_new_line {
            b"\r\n"
        } else {
            b"\r"
        };
        assert!(t.write_input(ret).is_ok(), "input");
    }
    assert!(!screens.is_empty(), "item {section}.{item} showed nothing");
    // Leave the sub-menu.
    assert!(t.write_input(b"0\r").is_ok(), "input");
    settle(t, is_main_menu);
    screens
}

#[test]
#[ignore = "needs the vttest binary; run with `just vttest`"]
fn vttest_sections_3_6_10() {
    let Some(t) = spawn_vttest() else {
        return;
    };
    // 3.12 is "not implemented" by vttest itself and 3.13 needs real key presses (manual).
    let plan: [(u32, &[u32]); 3] = [
        (3, &[8, 9, 10, 11]),
        (6, &[1, 2, 3, 4, 5, 6, 7]),
        (10, &[1, 2, 3]),
    ];
    for (section, items) in plan {
        for &item in items {
            for (i, text) in run_item(&t, section, item).iter().enumerate() {
                insta::assert_snapshot!(format!("vttest_s{section}_{item:02}_{:02}", i + 1), text);
            }
        }
    }
    quit(&t);
}
