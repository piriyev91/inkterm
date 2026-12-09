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
    _dir: tempfile::TempDir,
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
    Ran { stderr, _dir: tmp }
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
