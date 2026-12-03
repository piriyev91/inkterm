//! T-SB-E2E (WP-SB10, FR-SB-7, FR-SB-15, FR-SB-16): the workspace sidebar through the production
//! path. The real debug binary runs HIDDEN (`--bench-hidden`, D133: no window is ever shown; for
//! the sidebar's window inputs it still counts as visible and key, D-SB-s) with the cargo
//! feature `e2e-hooks`. The hook `INKTERM_SIDEBAR_E2E=script:<name>` (`src/win/sidebar_e2e.rs`)
//! scripts the window: workspaces through the real action dispatch, commands typed into real
//! PTYs whose zsh sends OSC 133 marks (the shipped `inkterm.zsh`), and one `sidebar e2e: ...`
//! line on stderr per result (rows with their marks, elapsed text and exit text, counters).
//!
//! Scenarios: `status` (three workspaces, `true` / `false` / `sleep 3`, a switch, 5 s idle with
//! the sidebar shown: 0 frames, 0 applies, 0 deadline recomputes), `status2` (two workspaces),
//! `idle` with the sidebar shown and with `mode = "never"` (no view is built at all, FR-SB-16
//! R2) and `move` (a tab with a long-running child leaves for a new window and the child keeps
//! its process: PTY-ALIVE, D-SB-z).
//!
//! The session file is not written by automation runs (`--exit-after`), so "quit, relaunch,
//! workspaces restored" is covered by T-SB-SESSION (`layout/session.rs`), not here.
//!
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so the
//! tests are ignored by `cargo test` and run with `just e2e-sidebar`. Every run uses `env -i`
//! style isolation: a temporary HOME, XDG folders, ZDOTDIR and TMPDIR; no installed Inkterm, no
//! running instance and none of the user's files is touched.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

/// One run: the scenario, the `[sidebar] mode` of the config file and how it ends.
struct Run<'a> {
    scenario: &'a str,
    mode: &'a str,
    exit_after_ms: u32,
    /// The pane command (`-e`); `None` runs the test zsh with the shipped integration.
    command: Option<&'a str>,
}

/// The shipped zsh integration script.
fn zsh_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/shell-integration/inkterm.zsh")
}

/// Runs the real binary on a scratch HOME and returns its stderr.
fn run(r: &Run<'_>) -> String {
    let tmp = tempfile::Builder::new()
        .prefix(&format!("ik-sb-e2e-{}-", r.scenario))
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "cfg", "state", "cache", "tmp", "zdot", "work"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    // zsh: no global rc files, a neutral prompt and the shipped OSC 133 script, so the marks
    // come from the real shell. Injection is off (the integration is sourced by hand).
    std::fs::write(dir.join("zdot/.zshenv"), "setopt no_global_rcs\n").unwrap();
    std::fs::write(
        dir.join("zdot/.zshrc"),
        format!(
            "PS1='$ '\nHISTFILE=/dev/null\ncd '{}'\nsource '{}'\n",
            dir.join("work").display(),
            zsh_script().display()
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("cfg/inkterm.toml"),
        format!(
            "[sidebar]\nmode = \"{}\"\n[shell_integration]\ninject = false\n",
            r.mode
        ),
    )
    .unwrap();
    let mut cmd = Command::new(BIN);
    cmd.current_dir(dir.join("work"))
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("ZDOTDIR", dir.join("zdot"))
        .env("XDG_CONFIG_HOME", dir.join("cfg"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_TEST_SHELL", "/bin/zsh")
        .env("INKTERM_SIDEBAR_E2E", format!("script:{}", r.scenario))
        .env("PATH", "/usr/bin:/bin:/usr/sbin")
        .env("RUST_BACKTRACE", "1")
        .arg("--config")
        .arg(dir.join("cfg/inkterm.toml"))
        .args([
            "--bench-hidden",
            "--exit-after",
            &r.exit_after_ms.to_string(),
            "--no-flicker",
            "--cursor-blink",
            "off",
        ]);
    if let Some(script) = r.command {
        cmd.args(["-e", "/bin/sh", "-c", script]);
    }
    let out = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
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

/// The `sidebar e2e: <kind> ...` lines of a run, without the prefix.
fn lines<'a>(stderr: &'a str, kind: &str) -> Vec<&'a str> {
    let head = format!("sidebar e2e: {kind}");
    stderr
        .lines()
        .filter_map(|l| l.find(&head).map(|i| &l[i + "sidebar e2e: ".len()..]))
        .collect()
}

/// The number after `name=` in a line.
fn field(line: &str, name: &str) -> u64 {
    let key = format!("{name}=");
    let rest = &line[line
        .find(&key)
        .unwrap_or_else(|| panic!("no {name} in {line}"))
        + key.len()..];
    rest.chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap_or_else(|_| panic!("{name} is not a number in {line}"))
}

/// The row of the line whose text starts with `prefix` (for example `T:zsh`).
fn rows(line: &str) -> Vec<&str> {
    line.trim_start_matches("rows ").split(" | ").collect()
}

fn have_zsh() -> bool {
    Path::new("/bin/zsh").exists()
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-sidebar"]
fn sidebar_statuses_elapsed_switch_and_idle() {
    if !have_zsh() {
        eprintln!("sidebar_e2e: skipped (no /bin/zsh)");
        return;
    }
    let err = run(&Run {
        scenario: "status",
        mode: "always",
        exit_after_ms: 17_000,
        command: None,
    });
    assert!(
        err.contains("sidebar e2e: workspaces=3 tabs=3"),
        "three workspaces were not created\n{err}"
    );
    let all = lines(&err, "rows");
    assert!(!all.is_empty(), "no rows report\n{err}");
    // `sleep 3` runs in the shown (third) workspace: a running mark with elapsed text on its tab.
    let running: Vec<&&str> = all
        .iter()
        .filter(|l| {
            rows(l)
                .iter()
                .any(|r| r.starts_with("T:") && r.contains(":Some(Running):elapsed=Some("))
        })
        .collect();
    assert!(
        !running.is_empty(),
        "no running row with elapsed text\n{}",
        all.join("\n")
    );
    // `false` in the second workspace: failed with status 1 (the tab row carries the mark; the
    // exit text belongs to pane rows); `true` in the first: OK.
    assert!(
        all.iter().any(|l| rows(l)
            .iter()
            .any(|r| r.starts_with("T:") && r.contains(":Some(Failed(1)):"))),
        "no failed row with status 1\n{}",
        all.join("\n")
    );
    assert!(
        all.iter().any(|l| rows(l)
            .iter()
            .any(|r| r.starts_with("T:") && r.contains(":Some(Ok):"))),
        "no OK row\n{}",
        all.join("\n")
    );
    // The command ended: the last report has no running row.
    let last = all.last().unwrap();
    assert!(
        !last.contains("Some(Running)"),
        "still running at the end: {last}"
    );
    // The switch to the first workspace is reported.
    assert!(err.contains("sidebar e2e: shown alpha"), "no switch\n{err}");
    // Idle with the sidebar shown (flicker off): nothing is drawn, applied or recomputed.
    let span = lines(&err, "span idle-shown");
    assert_eq!(span.len(), 1, "no idle span\n{err}");
    let line = span[0];
    assert!(field(line, "ms") >= 4_900, "span too short: {line}");
    for counter in ["frames", "applies", "outputs", "recomputes"] {
        assert_eq!(
            field(line, counter),
            0,
            "{counter} over 5 s idle: {line}\n{err}"
        );
    }
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-sidebar"]
fn sidebar_two_workspaces_keep_their_own_results() {
    if !have_zsh() {
        eprintln!("sidebar_e2e: skipped (no /bin/zsh)");
        return;
    }
    let err = run(&Run {
        scenario: "status2",
        mode: "always",
        exit_after_ms: 8_000,
        command: None,
    });
    assert!(
        err.contains("sidebar e2e: workspaces=2 tabs=2"),
        "two workspaces were not created\n{err}"
    );
    let all = lines(&err, "rows");
    // beta is the shown workspace (its `false` is seen at once, no mark); alpha ran `true` while
    // unseen, so its OK shows on alpha's rows only (FR-SB-7, D281).
    assert!(
        all.iter()
            .any(|l| l.contains("S:alpha:Some(Ok):") && l.contains("S:beta:None:")),
        "alpha's unseen OK never showed next to beta's seen result\n{}",
        all.join("\n")
    );
    // Showing alpha sees its result: no mark is left.
    let last = all.last().unwrap();
    assert!(
        last.contains("S:alpha:None:") && last.contains("S:beta:None:"),
        "marks after the switch: {last}"
    );
    assert!(err.contains("sidebar e2e: shown alpha"), "no switch\n{err}");
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-sidebar"]
fn sidebar_idle_shown_and_hidden_adds_nothing() {
    // Shown (mode always): 0 frames, 0 applies, 0 deadline recomputes over 5 s.
    let shown = run(&Run {
        scenario: "idle",
        mode: "always",
        exit_after_ms: 8_000,
        command: Some("printf ready; sleep 30"),
    });
    let span = lines(&shown, "span idle");
    assert_eq!(span.len(), 1, "no idle span\n{shown}");
    for counter in ["frames", "applies", "outputs", "recomputes"] {
        assert_eq!(
            field(span[0], counter),
            0,
            "shown, {counter}: {}\n{shown}",
            span[0]
        );
    }
    // Hidden (mode never): the same, and no view is built at all (FR-SB-16 R2, R7).
    let hidden = run(&Run {
        scenario: "idle",
        mode: "never",
        exit_after_ms: 8_000,
        command: Some("printf ready; sleep 30"),
    });
    let span = lines(&hidden, "span idle");
    assert_eq!(span.len(), 1, "no idle span\n{hidden}");
    for counter in ["frames", "applies", "outputs", "recomputes", "builds"] {
        assert_eq!(
            field(span[0], counter),
            0,
            "hidden, {counter}: {}\n{hidden}",
            span[0]
        );
    }
    assert_eq!(
        field(span[0], "builds_total"),
        0,
        "a sidebar view was built while hidden: {}\n{hidden}",
        span[0]
    );
}

/// PTY-ALIVE (D-SB-z, B-009): the child of a tab that tears off into a new window keeps running
/// with the same pid. The child appends `<pid> <epoch>` every half second to a file in the
/// temporary folder; the hook reports the pane's child pid, the move and the time.
#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-sidebar"]
fn sidebar_child_survives_a_tab_move_to_another_window() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-sb-e2e-move-")
        .tempdir()
        .unwrap();
    let ticks = tmp.path().join("ticks");
    // The ticks live in a folder the test owns; the hook's run has its own HOME and TMPDIR.
    let script = format!(
        "printf ready; while :; do echo \"$$ $(date +%s)\" >> '{}'; sleep 0.5; done",
        ticks.display()
    );
    let err = run(&Run {
        scenario: "move",
        mode: "always",
        exit_after_ms: 9_000,
        command: Some(&script),
    });
    let mv = lines(&err, "move pid=");
    assert_eq!(mv.len(), 1, "no move line\n{err}");
    let pid: u64 = mv[0]
        .split_whitespace()
        .find_map(|w| w.strip_prefix("pid="))
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| panic!("no child pid in {}\n{err}", mv[0]));
    let moved = lines(&err, "moved");
    assert_eq!(moved.len(), 1, "no report after the move\n{err}");
    // The first tab left: one tab stays in the source window, and the child is alive.
    assert_eq!(
        field(moved[0], "tabs_left"),
        1,
        "the tab did not move: {}\n{err}",
        moved[0]
    );
    assert!(
        moved[0].contains("pid_alive=true"),
        "the child died: {}\n{err}",
        moved[0]
    );
    // The child kept ticking after the move, under the same pid.
    let reported_at = field(moved[0], "epoch");
    let text = std::fs::read_to_string(&ticks).expect("the child wrote no ticks");
    let of_pid: Vec<u64> = text
        .lines()
        .filter_map(|l| {
            let (p, t) = l.split_once(' ')?;
            (p.parse::<u64>().ok()? == pid).then(|| t.parse().ok())?
        })
        .collect();
    assert!(!of_pid.is_empty(), "no ticks of pid {pid}\n{text}");
    let after = of_pid.iter().filter(|t| **t + 1 >= reported_at).count();
    assert!(
        after >= 1,
        "pid {pid} stopped ticking before the move finished (report at {reported_at})\n{text}"
    );
}
