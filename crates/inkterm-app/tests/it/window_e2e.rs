//! T-WIN (`docs/specs/bugfix-1.md` section 4): regression tests through a real window. The real
//! debug binary runs with the cargo feature `e2e-hooks`; the hook `INKTERM_WINDOW_E2E=<scenario>`
//! (`src/win/window_e2e.rs`) runs a fixed script of actions and AppKit input events against the
//! first window and prints one `window e2e:` line per report step.
//!
//! - `hidden_*`: the window is hidden (`--bench-hidden`, D133); the events go to the content
//!   view and the first responder. Needs a logged-in GUI session.
//! - `visible_*`: the window is on screen, in front and key for a few seconds; the mouse events
//!   travel through the application's event queue and the window's hit test, so the title bar
//!   takes part. These run only with `CI_VISIBLE=1 just ci full e2e-window`, on an unlocked
//!   screen, and never touch the pointer or the keyboard of the machine.
//!
//! Both kinds are ignored by `cargo test` and run with `just e2e-window`. Every run is isolated
//! like the other real-path tests: cleared environment, temporary HOME, XDG folders and TMPDIR,
//! its own configuration file, an automation run (`--exit-after`) that takes no instance lock.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::process::ExitStatusExt as _;
use std::path::Path;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

/// One run of the binary with a scenario.
struct Run {
    scenario: &'static str,
    /// `[sidebar] mode` of the configuration file.
    sidebar: &'static str,
    /// `[sidebar] side` of the configuration file.
    side: &'static str,
    /// On screen (`visible_*` tests) or hidden.
    visible: bool,
    /// Further command-line arguments.
    args: &'static [&'static str],
}

impl Run {
    fn hidden(scenario: &'static str) -> Self {
        Self {
            scenario,
            sidebar: "auto",
            side: "left",
            visible: false,
            args: &[],
        }
    }

    fn visible(scenario: &'static str) -> Self {
        Self {
            visible: true,
            ..Self::hidden(scenario)
        }
    }
}

/// What a run left: its stderr, and the folder it ran in (kept until dropped).
struct Ran {
    stderr: String,
    dir: tempfile::TempDir,
}

impl Ran {
    /// `key=<value>` of the report line with `label`.
    fn field(&self, label: &str, key: &str) -> String {
        let prefix = format!("window e2e: {label} ");
        let line = self
            .stderr
            .lines()
            .find(|l| l.starts_with(&prefix))
            .unwrap_or_else(|| panic!("no report line {label:?}\n{}", self.stderr));
        line.split_whitespace()
            .find_map(|f| f.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("no {key}= in {line:?}"))
            .to_owned()
    }

    /// The session file of the run's home folder.
    fn session_file(&self) -> std::path::PathBuf {
        session_file(self.dir.path())
    }

    /// Another run in the same folders (a relaunch).
    fn again(self, run: &Run) -> Self {
        launch(run, self.dir)
    }
}

/// The session file under the home folder of the run folder `dir`.
fn session_file(dir: &Path) -> std::path::PathBuf {
    dir.join("home/Library/Application Support/Inkterm/session.json")
}

/// Lays out the folders of a run in a new temporary folder; `prepare` may add files to it
/// (it gets the folder; the home folder is `home` in it).
fn start(run: &Run, prepare: impl FnOnce(&Path)) -> Ran {
    let tmp = tempfile::Builder::new()
        .prefix("ik-win-e2e-")
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "cfg", "state", "cache", "tmp", "work"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(
        dir.join("cfg/inkterm.toml"),
        format!(
            "[sidebar]\nmode = \"{}\"\nside = \"{}\"\n[shell_integration]\ninject = false\n",
            run.sidebar, run.side
        ),
    )
    .unwrap();
    prepare(dir);
    launch(run, tmp)
}

/// Runs the binary in the run folder `tmp`.
fn launch(run: &Run, tmp: tempfile::TempDir) -> Ran {
    let dir = tmp.path();
    let mut cmd = Command::new(BIN);
    cmd.current_dir(dir.join("work"))
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("cfg"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_TEST_SHELL", "/bin/sh")
        .env("INKTERM_WINDOW_E2E", run.scenario)
        .env("PATH", "/usr/bin:/bin:/usr/sbin")
        .env("RUST_BACKTRACE", "1")
        .arg("--config")
        .arg(dir.join("cfg/inkterm.toml"));
    if !run.visible {
        cmd.arg("--bench-hidden");
    }
    let out = cmd
        .args([
            "--exit-after",
            "30000",
            "--cursor-blink",
            "off",
            "--no-flicker",
        ])
        .args(run.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("start inkterm");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    for l in stderr.lines().filter(|l| l.starts_with("window e2e:")) {
        println!("{l}");
    }
    assert!(
        out.status.signal().is_none() && out.status.code() == Some(0),
        "inkterm ended with {:?}\n{stderr}",
        out.status.code()
    );
    assert!(!stderr.contains("panicked"), "panic\n{stderr}");
    assert!(
        !stderr.contains("window e2e: error="),
        "the script could not run\n{stderr}"
    );
    assert!(
        stderr.lines().any(|l| l == "window e2e: done"),
        "the script did not reach its end: the application ended early\n{stderr}"
    );
    Ran { stderr, dir: tmp }
}

/// SK-1 (D-BF1-1): a key typed into a pane that shows its exit message closes that pane only.
/// Before the fix the key ended the whole application.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_key_in_an_exited_pane_closes_only_that_pane() {
    let ran = start(&Run::hidden("hold-key"), |_| {});
    assert_eq!(ran.field("held", "tabs"), "2");
    assert_eq!(ran.field("held", "hold"), "true", "the shell did not exit");
    assert_eq!(ran.field("keyed", "windows"), "1", "the window is gone");
    assert_eq!(ran.field("keyed", "tabs"), "1", "the exited pane's tab");
    assert_eq!(ran.field("keyed", "hold"), "false");
    assert_eq!(ran.field("alive", "tabs"), "2", "the window takes actions");
}

/// The letter blast (`docs/specs/letter-blast.md`): Option+click offers it, a click drops a few
/// letters, a held button fires after 2 s every 0.4 s, the keys do not reach the program, and
/// after Escape everybody flies home.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_letter_blast_drops_letters_and_escape_sends_them_home() {
    let run = Run {
        args: &[
            "--focus",
            "on",
            "-e",
            "/bin/sh",
            "-c",
            "i=0; while [ $i -lt 14 ]; do i=$((i+1)); \
             echo sphinx_of_black_quartz_judge_my_vow_and_pack_my_box_with_jugs; done; \
             stty raw -echo; head -c 1 > key",
        ],
        ..Run::hidden("letter-blast")
    };
    let ran = start(&run, |_| {});
    let n = |label: &str, key: &str| -> u32 { ran.field(label, key).parse().unwrap() };
    assert_eq!(ran.field("offer", "game"), "Offer");
    assert_eq!(ran.field("playing", "game"), "Off");
    assert_eq!(ran.field("playing", "blast"), "true");
    assert_eq!((n("playing", "down"), n("playing", "booms")), (0, 0));
    // One click: a handful of letters, which lie still after a while.
    assert_eq!(n("one", "booms"), 1);
    assert!((5..=9).contains(&n("one", "down")));
    assert_eq!(ran.field("one", "moving"), "false");
    // The key was not the program's and did nothing here; the press fired at once.
    assert_eq!(
        (n("two", "booms"), ran.field("two", "blast").as_str()),
        (2, "true")
    );
    let two = n("two", "down");
    assert!(two > n("one", "down"));
    // Held for 2.8 s: shots at 2.0, 2.4 and 2.8 s, the last one at the edge.
    assert!(
        (4..=5).contains(&n("held", "booms")),
        "{}",
        n("held", "booms")
    );
    assert_eq!(ran.field("held", "moving"), "false");
    assert_eq!(ran.field("escaped", "blast"), "false");
    assert_eq!(ran.field("escaped", "moving"), "true");
    assert_eq!(n("escaped", "down"), n("held", "down"));
    assert_eq!(
        (n("home", "down"), ran.field("home", "moving").as_str()),
        (0, "false")
    );
    let key = std::fs::read(ran.dir.path().join("work/key")).unwrap();
    assert!(key.is_empty(), "the program got {key:?}");
}

/// Break (`docs/specs/break-glass.md`): Option+click offers it, the click breaks the window, all
/// pieces lie still after a while, keys and clicks do not reach the program, and Escape brings the
/// whole window back.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_broken_window_comes_to_rest_and_escape_repairs_it() {
    let run = Run {
        args: &[
            "--focus",
            "on",
            "-e",
            "/bin/sh",
            "-c",
            "echo sphinx_of_black_quartz; stty raw -echo; head -c 1 > key",
        ],
        ..Run::hidden("break-glass")
    };
    let ran = start(&run, |_| {});
    let glass = |label: &str| ran.field(label, "glass");
    assert_eq!(
        (ran.field("offer", "game").as_str(), glass("offer").as_str()),
        ("Offer", "whole")
    );
    assert_eq!(ran.field("broken", "game"), "Off");
    assert_eq!(glass("broken"), "falling");
    assert_eq!(glass("lying"), "still");
    assert_eq!(glass("escaped"), "repairing");
    assert_eq!(glass("home"), "whole");
    let key = std::fs::read(ran.dir.path().join("work/key")).unwrap();
    assert!(key.is_empty(), "the program got {key:?}");
}

/// SK-2 (D-BF1-3): Escape during a drag of the sidebar's width handle ends the drag and
/// nothing else. Before the fix it ended the whole application.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_escape_during_a_sidebar_drag_only_ends_the_drag() {
    let run = Run {
        sidebar: "always",
        ..Run::hidden("esc-drag")
    };
    let ran = start(&run, |_| {});
    let width = ran.field("start", "sidebar");
    assert_eq!(ran.field("dragging", "ghost"), "true", "no drag started");
    assert_eq!(ran.field("escaped", "ghost"), "false");
    assert_eq!(ran.field("escaped", "windows"), "1", "the window is gone");
    assert_eq!(ran.field("released", "sidebar"), width, "the width changed");
    assert_eq!(ran.field("released", "tabs"), "2");
}

/// D460, D461: the handle of a sidebar at either side makes it wider when it is dragged away from
/// its window edge.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_handle_drag_widens_the_sidebar_at_either_side() {
    for side in ["left", "right"] {
        let run = Run {
            sidebar: "always",
            side,
            ..Run::hidden("side-drag")
        };
        let ran = start(&run, |_| {});
        let width = |at| ran.field(at, "sidebar").parse::<f64>().unwrap();
        assert!(
            (width("released") - width("start") - 40.0).abs() < 0.6,
            "{side}: {} to {}",
            width("start"),
            width("released")
        );
    }
}

/// SS-1 (D-BF1-20): a tab with a zoomed pane comes back from the session file. Before the fix
/// the whole window failed to restore and the file was overwritten by a fresh window.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_zoomed_tab_comes_back_from_the_session() {
    let ran = start(&Run::hidden("session-zoom"), |_| {});
    assert_eq!(ran.field("saved", "panes"), "2");
    assert_eq!(ran.field("saved", "tab_zoomed"), "true");
    let ran = ran.again(&Run::hidden("session-report"));
    assert!(!ran.stderr.contains("session restore:"), "{}", ran.stderr);
    assert_eq!(ran.field("restored", "panes"), "2", "the split is gone");
    assert_eq!(ran.field("restored", "tab_zoomed"), "true");
}

/// SS-2 (D-BF1-21): a launch that names a folder restores the session and opens its own window
/// next to it. Before the fix it skipped the restore and wrote its one window over the file.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_folder_launch_keeps_the_saved_session() {
    let ran = start(&Run::hidden("session-tabs"), |_| {});
    assert_eq!(ran.field("saved", "tabs"), "2");
    let folder = Run {
        args: &["--working-directory", "."],
        ..Run::hidden("session-report")
    };
    let ran = ran.again(&folder);
    assert_eq!(
        ran.field("restored", "windows"),
        "2",
        "restored + the folder"
    );
    let ran = ran.again(&Run::hidden("session-report"));
    assert_eq!(
        ran.field("restored", "windows"),
        "2",
        "the file lost a window"
    );
}

/// SS-3 (D-BF1-22): a change made just before the last window closes is in the session file.
/// Before the fix the debounced write came after the window and was dropped.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_change_just_before_the_last_window_closes_is_saved() {
    let ran = start(&Run::hidden("session-last-close"), |_| {});
    assert_eq!(ran.field("closed", "windows"), "0", "the window stayed");
    let ran = ran.again(&Run::hidden("session-report"));
    assert_eq!(
        ran.field("restored", "tabs"),
        "2",
        "the second tab was lost"
    );
}

/// SS-4 (D-BF1-23): a session file this build cannot read is kept as `session.json.bad`.
/// Before the fix the saver replaced it one second after the start.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_an_unreadable_session_file_is_kept_aside() {
    let newer = br#"{"version": 99, "windows": []}"#;
    let ran = start(&Run::hidden("session-report"), |dir| {
        let file = session_file(dir);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, newer).unwrap();
    });
    assert_eq!(ran.field("restored", "tabs"), "1");
    let kept = ran.session_file().with_file_name("session.json.bad");
    assert_eq!(std::fs::read(kept).unwrap(), newer);
}

/// SS-1 (D-BF1-20): every restored pane starts at its own size. A restore that gave every pane
/// the focused pane's size left the shells at a wrong size until the next window resize.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_restored_panes_start_at_their_own_sizes() {
    let ran = start(&Run::hidden("session-split"), |_| {});
    assert_eq!(ran.field("saved", "panes"), "3");
    let ran = ran.again(&Run::hidden("session-report"));
    assert_eq!(ran.field("restored", "panes"), "3");
    let sizes = ran.field("restored", "sizes");
    let mut distinct = std::collections::BTreeSet::new();
    for pane in sizes.split(',') {
        let (_, pair) = pane.split_once(':').unwrap();
        let (term, laid) = pair.split_once('/').unwrap();
        assert_eq!(term, laid, "a pane's terminal has another size: {sizes}");
        distinct.insert(term.to_owned());
    }
    assert!(distinct.len() >= 2, "the panes do not differ: {sizes}");
}

/// SS-9 (D-BF1-24): a session file that reads but whose window cannot be restored is kept as a
/// copy in `session.json.bad` before the saver writes the new session over it.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_session_that_is_not_fully_restored_is_kept_as_a_copy() {
    // One window, one tab, and a split whose ratios do not match its children: the tab is
    // skipped and nothing is left to restore.
    let lost = br#"{"version": 1, "windows": [{"tabs": [{"focused": 0, "zoomed": false,
        "layout": {"type": "split", "axis": "x", "ratios": [], "children": [{"type": "pane"}]}}]}]}"#;
    let ran = start(&Run::hidden("session-report"), |dir| {
        let file = session_file(dir);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, lost).unwrap();
    });
    assert_eq!(ran.field("restored", "tabs"), "1");
    let kept = ran.session_file().with_file_name("session.json.bad");
    assert_eq!(std::fs::read(kept).unwrap(), lost);
}

/// TS-2, TS-3 (D-BF1-30, D-BF1-31): Rename Tab with one tab (no tab bar) opens an editor, the
/// editor stays open, takes a letter and commits it. Before the fix the action did nothing
/// without a bar, and every editor cancelled itself as it opened.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_rename_tab_works_with_one_tab_and_no_bar() {
    let ran = start(&Run::hidden("rename-one-tab"), |_| {});
    assert_eq!(ran.field("open", "tabs"), "1");
    assert_eq!(ran.field("open", "rename"), "true", "no rename is open");
    assert_eq!(ran.field("open", "editor"), "true", "the editor is gone");
    assert_eq!(ran.field("named", "editor"), "false");
    assert_eq!(ran.field("named", "titles"), "x", "the typed title");
}

/// TS-3, TS-8 (D-BF1-30, D-BF1-32): the editor over a tab stays open, and Return on the text it
/// opened with keeps the automatic title. Before the fix that text became a fixed title.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_return_on_an_untouched_rename_keeps_the_automatic_title() {
    let ran = start(&Run::hidden("rename-untouched"), |_| {});
    assert_eq!(ran.field("open", "editor"), "true", "the editor is gone");
    assert_eq!(
        ran.field("kept", "editor"),
        "false",
        "Return did not end it"
    );
    assert_eq!(ran.field("kept", "titles"), "-,-", "a title was stored");
}

/// docs/specs/copied-toast.md: a copy shows the "Copied" pill, and the pill is gone after its
/// 1.2 s without another event: the state line reports `toast=shown` right after the copy and
/// `toast=none` once the deadline frame ran.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_copied_pill_appears_and_goes_away() {
    let ran = start(&Run::hidden("copied-toast"), |_| {});
    assert_eq!(
        ran.field("start", "toast"),
        "none",
        "a pill before the copy"
    );
    assert_eq!(
        ran.field("copied", "toast"),
        "shown",
        "no pill after the copy"
    );
    assert_eq!(ran.field("gone", "toast"), "none", "the pill stayed");
}

/// MR-4 (D-BF2-12): auto-scroll steps while the drag is held above the top and output
/// streams, on the frame tick. The scenario presses in the pane's first row, drags above the
/// grid top and lets the probe run 300 ms: at least two 50 ms steps must have happened.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_autoscroll_steps_while_output_streams() {
    let ran = start(&Run::hidden("autoscroll-stream"), |_| {});
    assert_eq!(ran.field("start", "autoscroll"), "0", "nothing stepped yet");
    assert_eq!(
        ran.field("start", "sel"),
        "-",
        "a selection before the press"
    );
    let steps: u32 = ran
        .field("held", "autoscroll")
        .parse()
        .expect("a step count");
    assert!(
        steps >= 2,
        "the drag above the top did not step while output streamed: {steps}\n{}",
        ran.stderr
    );
    assert_ne!(ran.field("held", "scroll"), "0", "the pane did not scroll");
    assert_ne!(ran.field("held", "sel"), "-", "the drag took no selection");
    assert_eq!(
        ran.field("streaming", "autoscroll"),
        "0",
        "a step before the press"
    );
}

/// SK-3 (D-BF1-50): a focus change in a zoomed tab ends the zoom on screen as well as in the
/// model. Before the fix the screen kept the zoomed pane and keys went to a hidden one.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_focus_change_in_a_zoomed_tab_shows_every_pane_again() {
    let ran = start(&Run::hidden("zoom-focus"), |_| {});
    let zoomed = ran.field("zoomed", "focused");
    assert_eq!(ran.field("zoomed", "tab_zoomed"), "true");
    assert_eq!(ran.field("zoomed", "shown"), zoomed, "only the zoomed pane");
    let focused = ran.field("moved", "focused");
    assert_ne!(focused, zoomed, "the focus did not move");
    assert_eq!(ran.field("moved", "tab_zoomed"), "false");
    let shown = ran.field("moved", "shown");
    assert_eq!(shown.split(',').count(), 2, "shown={shown}");
    assert!(shown.split(',').any(|p| p == focused), "shown={shown}");
}

/// FR-SP-2, FR-SP-4 (docs/specs/sidebar-program-status.md): the states programs report in
/// background tabs, and what Cmd+J visits.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_every_program_state_has_a_mark_and_cmd_j_visits_them() {
    let ran = start(
        &Run {
            sidebar: "always",
            ..Run::hidden("program-states")
        },
        |_| {},
    );
    let marks = ran.field("states", "marks");
    for mark in ["Working", "Waiting", "ProgramDone", "ProgramError"] {
        assert!(marks.contains(mark), "no {mark}: {marks}\n{}", ran.stderr);
    }
    // Longest waiting first (deploy, then schema), then the error (api), then the done one (docs).
    let active = |label| ran.field(label, "active");
    assert_eq!(active("states"), "6");
    let visited = ["jump1", "jump2", "jump3", "jump4"].map(active);
    assert_eq!(visited, ["1", "5", "3", "2"], "{}", ran.stderr);
    // The done one was looked at and left: its mark is gone. The waiting ones still wait.
    let after = ran.field("after", "marks");
    assert!(!after.contains("ProgramDone"), "{after}");
    assert!(after.contains("Waiting"), "{after}");
}

/// FR-SP-4, FR-SP-5: the pill of each window counts both windows, and Cmd+J goes from one window
/// to the other and back.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_cmd_j_and_the_pill_span_two_windows() {
    let ran = start(
        &Run {
            sidebar: "always",
            ..Run::hidden("program-windows")
        },
        |_| {},
    );
    assert_eq!(ran.field("states", "windows"), "2");
    assert_eq!(ran.field("states", "pills"), "2,2", "{}", ran.stderr);
    let [a, b, c] = ["jump1", "jump2", "jump3"].map(|l| ran.field(l, "target"));
    assert_ne!(a, b, "{}", ran.stderr);
    assert_eq!(a, c, "{}", ran.stderr);
}

/// The title-bar band, hidden part (D-BF1-41 to D-BF1-43): the window logic. The same scripts
/// run on a visible window in the `visible_*` tests below, where AppKit's title bar takes part.
fn band_double(run: &Run) {
    let ran = start(run, |_| {});
    assert_eq!(ran.field("start", "band"), "0");
    assert_eq!(ran.field("double", "band"), "2", "the band took no press");
    assert_eq!(ran.field("double", "band_actions"), "1", "no double-click");
    assert_eq!(ran.field("double", "tabs"), ran.field("start", "tabs"));
    assert_eq!(ran.field("double", "active"), ran.field("start", "active"));
    assert_eq!(ran.field("double", "rename"), "false");
    if run.visible {
        // What the user's setting asks for happened to the window.
        let action = ran.field("double", "dbl");
        assert_eq!(ran.field("double", "zoomed") == "true", action == "zoom");
        assert_eq!(ran.field("double", "mini") == "true", action == "minimize");
    }
}

/// A click on a tab selects it, a double-click renames it, and neither zooms the window.
fn tab_double(run: &Run) {
    let ran = start(run, |_| {});
    assert_eq!(ran.field("start", "active"), "1");
    assert_eq!(
        ran.field("start", "title_text"),
        "false",
        "VS-1: the title text"
    );
    assert_eq!(
        ran.field("clicked", "active"),
        "0",
        "the click did not select"
    );
    assert_eq!(ran.field("double", "rename"), "true", "no rename opened");
    assert_eq!(ran.field("double", "editor"), "true");
    for label in ["clicked", "double"] {
        assert_eq!(ran.field(label, "zoomed"), "false", "the window zoomed");
        assert_eq!(ran.field(label, "mini"), "false");
        assert_eq!(ran.field(label, "frame"), ran.field("start", "frame"));
        assert_eq!(
            ran.field(label, "band"),
            "0",
            "a tab press went to the band"
        );
    }
}

/// A drag from one tab to the next reorders them and leaves the window where it is.
fn tab_drag(run: &Run) {
    let ran = start(run, |_| {});
    let order = ran.field("start", "order");
    let (a, b) = order.split_once(',').unwrap();
    assert_eq!(
        ran.field("dragged", "order"),
        format!("{b},{a}"),
        "no reorder"
    );
    assert_eq!(ran.field("dragged", "origin"), ran.field("start", "origin"));
    assert_eq!(ran.field("dragged", "frame"), ran.field("start", "frame"));
    assert_eq!(ran.field("dragged", "band"), "0");
}

#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_the_empty_tab_bar_is_the_title_bar() {
    band_double(&Run::hidden("band-double"));
}

#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_the_title_strip_without_a_bar_is_the_title_bar() {
    let ran = start(&Run::hidden("strip-double"), |_| {});
    assert_eq!(
        ran.field("start", "title_text"),
        "false",
        "the title text is never drawn"
    );
    band_double(&Run::hidden("strip-double"));
}

/// The run of `strip-side`: one tab, the sidebar expanded.
fn strip_side(visible: bool) -> Run {
    Run {
        sidebar: "always",
        visible,
        ..Run::hidden("strip-side")
    }
}

/// D-BF1-45: the title strip over the expanded sidebar is the title bar too. Before the fix the
/// sidebar took the press and nothing happened.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_the_title_strip_over_the_sidebar_is_the_title_bar() {
    band_double(&strip_side(false));
}

#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-window`"]
fn hidden_a_tab_takes_its_click_double_click_and_drag() {
    tab_double(&Run::hidden("tab-double"));
    tab_drag(&Run::hidden("tab-drag"));
}

/// TS-1, VS-1 on a real title bar: before the fix the double-click zoomed the window and the
/// click on the first tab went to the window's title text.
#[test]
#[ignore = "a window on an unlocked screen; run with `CI_VISIBLE=1 just ci full e2e-window`"]
fn visible_a_tab_takes_its_click_and_double_click_from_the_title_bar() {
    tab_double(&Run::visible("tab-double"));
}

/// TS-4 on a real title bar: before the fix a drag that started on a tab was the title bar's.
#[test]
#[ignore = "a window on an unlocked screen; run with `CI_VISIBLE=1 just ci full e2e-window`"]
fn visible_a_tab_drag_reorders_and_never_moves_the_window() {
    tab_drag(&Run::visible("tab-drag"));
}

/// D-BF1-42 on a real title bar: a double-click on the empty bar and on the title strip runs
/// the action of System Settings.
#[test]
#[ignore = "a window on an unlocked screen; run with `CI_VISIBLE=1 just ci full e2e-window`"]
fn visible_a_double_click_on_the_empty_band_runs_the_system_action() {
    band_double(&Run::visible("band-double"));
    band_double(&Run::visible("strip-double"));
    band_double(&strip_side(true));
}
