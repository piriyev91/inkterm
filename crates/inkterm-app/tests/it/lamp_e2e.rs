//! Lamp follow through the production path (T-LAMP real-binary tests, D245): the real debug
//! binary runs HIDDEN (`--bench-hidden`, D133: no window is ever shown) on a real PTY whose
//! child types, presses Enter, clears and prints while its tab is hidden. The debug-only hook
//! `INKTERM_LAMP_E2E` (`win/lamp_e2e.rs`) switches panes and tabs on a script and reports every
//! lamp move that is not a slide on the same line to stderr:
//! `lamp e2e: move pane=N kind=first|place|slide|crossfade line=L alt=A fading=F moving=M` and
//! `lamp e2e: switch to=N focus_fade=F`.
//!
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so it is
//! ignored by `cargo test` and run with `just e2e-lamp`. Everything runs from `target/` with a
//! temporary HOME / XDG / TMPDIR; no installed Inkterm and no running instance is touched.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::process::ExitStatusExt as _;
use std::process::Command;

/// Runs the real binary on `script` with the hook scenario `scenario`; returns its stderr.
fn run(scenario: &str, script: &str, exit_after_ms: &str) -> String {
    let tmp = tempfile::Builder::new()
        .prefix(&format!("ik-lamp-e2e-{scenario}-"))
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
        .env("INKTERM_LAMP_E2E", scenario)
        .env("RUST_BACKTRACE", "1")
        .args([
            "--bench-hidden",
            "--exit-after",
            exit_after_ms,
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
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.signal().is_none() && out.status.code() == Some(0),
        "inkterm ended with {:?} (signal {:?})\n{stderr}",
        out.status.code(),
        out.status.signal()
    );
    assert!(!stderr.contains("panicked"), "panic\n{stderr}");
    stderr
}

/// One `lamp e2e:` line, as key=value pairs after the kind of line.
struct Line {
    what: String,
    fields: Vec<(String, String)>,
}

impl Line {
    fn get(&self, key: &str) -> &str {
        let Some((_, v)) = self.fields.iter().find(|(k, _)| k == key) else {
            panic!("no field {key} in {:?}", self.what)
        };
        v
    }
}

fn lines(stderr: &str) -> Vec<Line> {
    stderr
        .lines()
        .filter_map(|l| l.split_once("lamp e2e: ").map(|(_, rest)| rest))
        .map(|rest| {
            let mut words = rest.split_whitespace();
            let what = words.next().unwrap_or_default().to_owned();
            let fields = words
                .filter_map(|w| w.split_once('='))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect();
            Line { what, fields }
        })
        .collect()
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-lamp"]
fn enter_slides_clear_and_pane_switch_crossfade() {
    // A prompt, a long line, Enter (slide), a short line, Enter (slide), typed text and a
    // full clear with the cursor at another column (crossfade). The hook then splits (the new
    // pane takes the focus) and focuses the first pane again.
    let script = r"printf 'K> '; sleep 0.4
printf 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx'; sleep 0.4
printf '\n'; sleep 0.4
printf 'K> ab'; sleep 0.4
printf '\nK> '; sleep 0.4
printf 'cdefghij'; sleep 0.4
printf '\033[H\033[2J\033[3J'; sleep 0.4
printf 'K> '; sleep 0.4
printf 'a\nb\nc\nd\ne\nK> '; sleep 0.4
printf '\033[4A'; sleep 0.4
printf '\033[?1049h'; sleep 0.4
printf '\033[?1049l'; sleep 2.5
printf '\033[?25l'; sleep 0.8
printf '\033[?25h\n'; sleep 0.4
printf '\033[?25l'; sleep 0.4
printf '\033[2J'; sleep 0.4
printf '\033[?25h'; sleep 14";
    let stderr = run("basic", script, "13000");
    let all = lines(&stderr);
    let first_pane = all
        .iter()
        .find(|l| l.what == "move" && l.get("kind") == "first")
        .unwrap_or_else(|| panic!("the lamp never targeted a cell\n{stderr}"))
        .get("pane")
        .to_owned();
    let moves: Vec<&Line> = all
        .iter()
        .filter(|l| l.what == "move" && l.get("pane") == first_pane)
        .collect();
    let kinds: Vec<(&str, &str)> = moves
        .iter()
        .map(|l| (l.get("kind"), l.get("line")))
        .collect();
    assert_eq!(
        &kinds[..9],
        &[
            ("first", "0"),
            ("slide", "1"),
            ("slide", "2"),
            ("crossfade", "0"),
            ("slide", "5"),
            ("crossfade", "1"),
            ("crossfade", "1"),
            ("crossfade", "1"),
            // The split placed the first pane's lamp after the reflow.
            ("place", kinds[8].1),
        ],
        "Enter slides; clear, up by 4, alt-screen enter and exit crossfade\n{stderr}"
    );
    assert_eq!(
        moves[6].get("alt"),
        "1",
        "alternate screen entered\n{stderr}"
    );
    assert_eq!(moves[7].get("alt"), "0", "alternate screen left\n{stderr}");
    assert_eq!(moves[1].get("fading"), "false", "a slide has no crossfade");
    assert_eq!(moves[2].get("fading"), "false", "a slide has no crossfade");
    assert_eq!(
        moves[3].get("fading"),
        "true",
        "the clear starts a crossfade\n{stderr}"
    );

    // Pane switch: the split focuses the new pane (the pane focus crossfade runs), focusing the
    // first pane again crossfades back and places its lamp at its cursor at once.
    let switches: Vec<&Line> = all.iter().filter(|l| l.what == "switch").collect();
    assert_eq!(switches.len(), 2, "split and focus back\n{stderr}");
    assert_ne!(
        switches[0].get("to"),
        first_pane,
        "the split focused a new pane"
    );
    assert_eq!(switches[0].get("focus_fade"), "true", "{stderr}");
    // The split reflowed the first pane: its lamp is placed from the fresh snapshot, at once.
    let split_place = all
        .iter()
        .skip_while(|l| l.what != "switch")
        .skip(1)
        .take_while(|l| l.what != "switch")
        .find(|l| l.what == "move" && l.get("pane") == first_pane)
        .unwrap_or_else(|| panic!("the split did not place the old pane's lamp\n{stderr}"));
    assert_eq!(split_place.get("kind"), "place", "{stderr}");
    assert_eq!(split_place.get("fading"), "false", "{stderr}");
    assert_eq!(split_place.get("moving"), "false", "{stderr}");
    assert_eq!(switches[1].get("to"), first_pane);
    assert_eq!(switches[1].get("focus_fade"), "true", "{stderr}");
    // The cursor was hidden when the focus came back: nothing moved then. The reveal (with a
    // newline) is classified against the stored cell: a slide, never a placement.
    let reveal = all
        .iter()
        .skip_while(|l| !(l.what == "switch" && l.get("to") == first_pane))
        .find(|l| l.what == "move" && l.get("pane") == first_pane)
        .unwrap_or_else(|| panic!("no move after the focus returned\n{stderr}"));
    assert_eq!(reveal.get("kind"), "slide", "no instant jump\n{stderr}");
    assert_eq!(reveal.get("fading"), "false", "{stderr}");
    // A hidden ED 2 then a reveal crossfades (the erase count changed).
    assert_eq!(
        moves.get(10).map(|l| l.get("kind")),
        Some("crossfade"),
        "hidden ED 2, then the reveal\n{stderr}"
    );
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-lamp"]
fn hidden_tab_output_then_switch_does_not_sweep() {
    // The child types a prompt; the hook opens a second tab (the first is hidden); the child
    // then prints 60 lines while hidden; the hook selects the first tab again.
    let script = r"printf 'K> typed'; sleep 2.5; seq 1 60; printf 'K> '; sleep 12";
    let stderr = run("hidden", script, "9000");
    let all = lines(&stderr);
    let first_pane = all
        .iter()
        .find(|l| l.what == "move" && l.get("kind") == "first")
        .unwrap_or_else(|| panic!("the lamp never targeted a cell\n{stderr}"))
        .get("pane")
        .to_owned();
    let at: Vec<usize> = all
        .iter()
        .enumerate()
        .filter(|(_, l)| l.what == "switch")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(at.len(), 2, "new tab and back to the first\n{stderr}");
    assert_ne!(all[at[0]].get("to"), first_pane);
    assert_eq!(all[at[1]].get("to"), first_pane);
    // While hidden the pane's lamp is not updated at all.
    assert!(
        !all[at[0]..at[1]]
            .iter()
            .any(|l| l.what == "move" && l.get("pane") == first_pane),
        "a hidden pane moved its lamp\n{stderr}"
    );
    // The first update after the switch places the lamp at the cursor: no sweep, no crossfade.
    let back = all[at[1]..]
        .iter()
        .find(|l| l.what == "move" && l.get("pane") == first_pane)
        .unwrap_or_else(|| panic!("no move after the switch back\n{stderr}"));
    assert_eq!(back.get("kind"), "place", "{stderr}");
    assert_eq!(back.get("fading"), "false", "{stderr}");
    assert_eq!(
        back.get("moving"),
        "false",
        "no sweep across the sheet\n{stderr}"
    );
    // The output of the hidden tab did arrive: the cursor is far below where it was.
    assert_ne!(back.get("line"), "0", "{stderr}");
}

/// Idle with the lamp flicker ON draws only the frames the flicker gate asks for (a visible
/// brightness step, about 10 fps at the default amplitude), not one per 1/30 s tick. A pane the
/// renderer holds but the window does not draw (its built-in pane 0, a hidden tab) must not
/// keep the "needs a frame" gate open (`Renderer::needs_frame_in`, `Win::redraw`).
#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-lamp"]
fn idle_flicker_draws_only_gated_frames() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-lamp-e2e-flicker-")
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
        .env("INKTERM_LOG", "debug")
        .args([
            "--bench-hidden",
            "--focus",
            "on",
            "--exit-after",
            "10000",
            "--cursor-blink",
            "off",
            "-e",
            "/bin/sh",
            "-c",
            "sleep 20",
        ])
        .output()
        .expect("start inkterm");
    assert_eq!(out.status.code(), Some(0));
    let log = std::fs::read_to_string(dir.join("home/Library/Logs/Inkterm/inkterm.log")).unwrap();
    // Frames after a 4 s warm-up, up to the exit at 10 s: `... +4.123s DEBUG ...: frame frame=N`.
    let frames = log
        .lines()
        .filter(|l| l.contains(" frame="))
        .filter_map(|l| {
            let t = l.split_whitespace().nth(1)?;
            t.strip_prefix('+')?.strip_suffix('s')?.parse::<f64>().ok()
        })
        .filter(|t| *t >= 4.0)
        .count();
    // Gate alone: about 11 fps (66 over 6 s); one frame per 30 Hz tick would be 180.
    assert!(
        (10..=110).contains(&frames),
        "{frames} frames in 6 s of idle flicker (gated: ~66, ungated 30 fps: ~180)"
    );
}
