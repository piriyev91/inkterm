//! T-R7-REC (refactor step 7): recordings of three sidebar decisions, made from the code before
//! the sidebar's pure modules moved to `inkterm-core`: the route of a key press in the sidebar's
//! focus mode (from the `winit` logical key), the name a committed rename stores, and the
//! double-click rule of a row. The recorded files are `tests/data/r7/*.txt`; a mismatch writes
//! what the code produced to `target/r7-actual/<name>` and fails. A recorded file is never
//! rewritten by a test.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use inkterm_config::keys::Mods;
use inkterm_workspace::{PaneRef, RowTarget, SpaceId, TabRef};
use winit::keyboard::{Key as WKey, NamedKey as WNamed, NativeKey};

use crate::win::sidebar_focus::focus_route;
use inkterm_core::sidebar::keys::commit_focus_key;
use inkterm_core::sidebar::rename::{DOUBLE_CLICK, committed_name, is_row_double};

/// Compares `actual` with the recorded text; on a difference writes `actual` to
/// `target/r7-actual/<name>` (the repository's `target/`) and fails with the first differing line.
fn check(name: &str, recorded: &str, actual: &str) {
    if recorded == actual {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/r7-actual");
    std::fs::create_dir_all(&dir).expect("target/r7-actual is creatable");
    std::fs::write(dir.join(name), actual).expect("the actual output is writable");
    let line = recorded
        .lines()
        .zip(actual.lines())
        .position(|(a, b)| a != b)
        .unwrap_or_else(|| recorded.lines().count().min(actual.lines().count()));
    panic!(
        "{name}: differs from the recording at line {} (recorded {} lines, produced {}); see target/r7-actual/{name}",
        line + 1,
        recorded.lines().count(),
        actual.lines().count()
    );
}

/// The logical keys of the recording, each with its label.
fn keys() -> Vec<(String, WKey)> {
    let named = [
        WNamed::ArrowUp,
        WNamed::ArrowDown,
        WNamed::ArrowLeft,
        WNamed::ArrowRight,
        WNamed::Home,
        WNamed::End,
        WNamed::Enter,
        WNamed::Space,
        WNamed::Escape,
        WNamed::F2,
        WNamed::Backspace,
        WNamed::Tab,
        WNamed::F1,
        WNamed::F5,
        WNamed::Delete,
        WNamed::PageUp,
        WNamed::PageDown,
        WNamed::Insert,
        WNamed::Shift,
        WNamed::CapsLock,
    ];
    let text = [
        "a",
        "A",
        "z",
        "0",
        "9",
        "-",
        " ",
        "",
        "ab",
        "\u{e9}",
        "\u{444}",
        "\u{df}",
        "\u{130}",
        "\u{ff11}",
        "\u{301}",
        "\u{1f600}",
    ];
    let mut out: Vec<(String, WKey)> = named
        .iter()
        .map(|n| (format!("named:{n:?}"), WKey::Named(*n)))
        .collect();
    out.extend(text.iter().map(|t| {
        (
            format!("text:{}", t.escape_unicode()),
            WKey::Character((*t).into()),
        )
    }));
    out.push(("dead:some".to_owned(), WKey::Dead(Some('\u{b4}'))));
    out.push(("dead:none".to_owned(), WKey::Dead(None)));
    out.push((
        "unidentified".to_owned(),
        WKey::Unidentified(NativeKey::Unidentified),
    ));
    out
}

#[test]
fn the_focus_mode_routes_every_key_as_recorded() {
    let mut actual = String::new();
    for (label, key) in keys() {
        for bits in 0..16u8 {
            let mods = Mods {
                cmd: bits & 1 != 0,
                ctrl: bits & 2 != 0,
                opt: bits & 4 != 0,
                shift: bits & 8 != 0,
            };
            for bound in [false, true] {
                let route = focus_route(&key, mods, bound);
                writeln!(
                    actual,
                    "{label} cmd={} ctrl={} opt={} shift={} bound={} -> {route:?}",
                    u8::from(mods.cmd),
                    u8::from(mods.ctrl),
                    u8::from(mods.opt),
                    u8::from(mods.shift),
                    u8::from(bound),
                )
                .expect("writing to a String");
            }
        }
    }
    for text in [
        "a", "A", "7", "", " ", "ab", "\u{e9}", "\u{444}", "\u{130}", "-", "\u{301}", "\n",
    ] {
        writeln!(
            actual,
            "commit:{} -> {:?}",
            text.escape_unicode(),
            commit_focus_key(text)
        )
        .expect("writing to a String");
    }
    check(
        "focus-keys.txt",
        include_str!("../tests/data/r7/focus-keys.txt"),
        &actual,
    );
}

#[test]
fn a_committed_rename_stores_the_recorded_name() {
    let long = "x".repeat(300);
    let edge = format!("{}y", "x".repeat(256));
    let padded = format!("{}ab", " ".repeat(255));
    let mixed = format!("{}\u{7}{}", "a".repeat(200), "b".repeat(100));
    let inputs: Vec<&str> = vec![
        "",
        " ",
        "abc",
        "  abc  ",
        "a\tb",
        "a\nb",
        "\u{7}",
        "\u{1b}[31mred",
        "\u{1}\u{2}",
        "a\u{0}b",
        "\u{85}",
        "\u{200b}",
        "\u{a0}abc\u{a0}",
        "\u{130}stanbul",
        "\u{1f600} build",
        "tab\u{9}",
        &long,
        &edge,
        &padded,
        &mixed,
    ];
    let mut actual = String::new();
    for input in inputs {
        let name = committed_name(input);
        writeln!(
            actual,
            "{} -> {}",
            input.escape_unicode(),
            name.map_or_else(
                || "None".to_owned(),
                |n| format!("Some({})", n.escape_unicode())
            )
        )
        .expect("writing to a String");
    }
    check(
        "names.txt",
        include_str!("../tests/data/r7/names.txt"),
        &actual,
    );
}

#[test]
fn a_row_double_click_is_the_recorded_interval() {
    let rows = [
        RowTarget::Space(SpaceId::new(1)),
        RowTarget::Tab(TabRef::new(1)),
        RowTarget::Tab(TabRef::new(2)),
        RowTarget::Pane(PaneRef::new(1)),
    ];
    let t0 = Instant::now();
    let mut actual = String::new();
    for (i, first) in rows.iter().enumerate() {
        for (j, second) in rows.iter().enumerate() {
            for ms in [0u64, 1, 499, 500, 501, 5000] {
                let double = is_row_double(
                    Some((*first, t0)),
                    *second,
                    t0 + Duration::from_millis(ms),
                    DOUBLE_CLICK,
                );
                writeln!(actual, "first={i} second={j} after_ms={ms} -> {double}")
                    .expect("writing to a String");
            }
        }
    }
    writeln!(
        actual,
        "no earlier press -> {}",
        is_row_double(None, rows[0], t0, DOUBLE_CLICK)
    )
    .expect("writing to a String");
    writeln!(
        actual,
        "clock went back -> {}",
        is_row_double(
            Some((rows[0], t0 + Duration::from_secs(1))),
            rows[0],
            t0,
            DOUBLE_CLICK
        )
    )
    .expect("writing to a String");
    check(
        "double-click.txt",
        include_str!("../tests/data/r7/double-click.txt"),
        &actual,
    );
}
