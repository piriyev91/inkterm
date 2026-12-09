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
            visible: false,
            args: &[],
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
            "[sidebar]\nmode = \"{}\"\n[shell_integration]\ninject = false\n",
            run.sidebar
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
