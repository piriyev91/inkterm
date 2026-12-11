//! T-SS-E2E, transport cases (WP-SS5a): the real `inkterm` binary, hidden (`--bench-hidden`,
//! D133), with the cargo feature `e2e-hooks` so that `INKTERM_SESSION_E2E` lets the automation run
//! use the session server, and the real `inkterm-mux` binary beside it in the cargo target
//! directory (`cargo build -p inkterm-mux` first; `just e2e-session` does both). Every run is
//! isolated: empty environment, temporary HOME, XDG folders, TMPDIR and server directory
//! (`INKTERM_MUX_DIR`), so the live app and its server are never touched (D-SS-7).
//!
//! Covers: a GUI that finds no server starts one and attaches (D-SS-2); a server that dies at
//! once is started 4 times, then the run shows the notice and keeps a working in-app window
//! (AC-1.8, D-SS-57); a newer GUI takes over and the older one quits without an error (D-SS-54).
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so the
//! tests are ignored by `cargo test`.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

fn mux_exe() -> PathBuf {
    let exe = Path::new(BIN).with_file_name("inkterm-mux");
    assert!(
        exe.exists(),
        "{} is missing: run `cargo build -p inkterm-mux` first (or `just e2e-session`)",
        exe.display()
    );
    exe
}

/// One isolated GUI home.
struct Home {
    dir: PathBuf,
}

impl Home {
    fn new(root: &Path, name: &str) -> Self {
        let dir = root.join(name);
        for sub in ["home", "cfg", "state", "cache", "tmp", "work"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        std::fs::write(
            dir.join("cfg/inkterm.toml"),
            "[shell_integration]\ninject = false\n\n[session]\npersistent = true\n",
        )
        .unwrap();
        Self { dir }
    }

    fn command(&self, mux_dir: &Path, exit_after_ms: u64) -> Command {
        let mut c = Command::new(BIN);
        c.current_dir(self.dir.join("work"))
            .env_clear()
            .env("HOME", self.dir.join("home"))
            .env("XDG_CONFIG_HOME", self.dir.join("cfg"))
            .env("XDG_STATE_HOME", self.dir.join("state"))
            .env("XDG_CACHE_HOME", self.dir.join("cache"))
            .env("TMPDIR", self.dir.join("tmp"))
            .env("INKTERM_TEST_SHELL", "/bin/sh")
            .env("INKTERM_SESSION_E2E", "1")
            .env("INKTERM_MUX_DIR", mux_dir)
            .env("PATH", "/usr/bin:/bin:/usr/sbin")
            .env("RUST_BACKTRACE", "1")
            .env(
                "INKTERM_LOG",
                std::env::var("INKTERM_LOG").unwrap_or_else(|_| "info".into()),
            )
            .arg("--config")
            .arg(self.dir.join("cfg/inkterm.toml"))
            .args([
                "--bench-hidden",
                "--exit-after",
                &exit_after_ms.to_string(),
                "--cursor-blink",
                "off",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        c
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("home/Library/Logs/Inkterm/inkterm.log"))
            .unwrap_or_default()
    }
}

/// A short private directory for the server socket (103-byte limit).
fn mux_root() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("mxe").tempdir().unwrap()
}

fn server_pid(log: &str) -> Option<u32> {
    let at = log.find("session server: attached")?;
    let line = &log[log[..at].rfind('\n').map_or(0, |i| i + 1)..];
    let line = line.lines().next()?;
    let v = line.split("server_pid=").nth(1)?;
    v.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// Stops a server and waits until it is gone, so that its directory is not removed under it.
fn kill(pid: u32) {
    let alive = || {
        Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    let _ = Command::new("/bin/kill")
        .arg(pid.to_string())
        .stderr(Stdio::null())
        .status();
    let end = Instant::now() + Duration::from_secs(5);
    while alive() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn finish(child: Child) -> (std::process::ExitStatus, String) {
    let out = child.wait_with_output().unwrap();
    (
        out.status,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_gui_with_no_server_starts_one_and_attaches() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut cmd = home.command(mux.path(), 2500);
    cmd.env("INKTERM_MUX_EXE", &exe);
    let (status, stderr) = finish(cmd.spawn().unwrap());
    let log = home.log();
    let pid = server_pid(&log);
    if let Some(pid) = pid {
        kill(pid);
    }
    assert_eq!(status.code(), Some(0), "inkterm failed\n{stderr}\n{log}");
    assert!(pid.is_some(), "the GUI never attached\n{log}");
    assert!(
        mux.path().join("mux.lock").exists(),
        "the server did not use INKTERM_MUX_DIR"
    );
}

#[test]
#[ignore = "needs a logged-in GUI session; run with `just e2e-session`"]
fn a_server_that_always_dies_gives_four_starts_a_notice_and_an_in_app_window() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let fake = tmp.path().join("dies");
    let count = tmp.path().join("starts");
    std::fs::write(
        &fake,
        format!("#!/bin/sh\necho start >> '{}'\nexit 1\n", count.display()),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700)).unwrap();
    let home = Home::new(tmp.path(), "a");
    let mut cmd = home.command(mux.path(), 2500);
    cmd.env("INKTERM_MUX_EXE", &fake);
    let (status, stderr) = finish(cmd.spawn().unwrap());
    let log = home.log();
    assert_eq!(status.code(), Some(0), "inkterm failed\n{stderr}\n{log}");
    assert_eq!(
        std::fs::read_to_string(&count)
            .unwrap_or_default()
            .lines()
            .count(),
        4,
        "server starts\n{log}"
    );
    assert!(log.contains("keeps stopping"), "no notice\n{log}");
    assert!(log.contains("pane started"), "no in-app pane\n{log}");
}

#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_newer_gui_takes_over_and_the_older_one_quits_cleanly() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let old = Home::new(tmp.path(), "old");
    let new = Home::new(tmp.path(), "new");
    let mut first = old.command(mux.path(), 20_000);
    first.env("INKTERM_MUX_EXE", &exe);
    let first = first.spawn().unwrap();
    let end = Instant::now() + Duration::from_secs(15);
    while server_pid(&old.log()).is_none() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    let pid = server_pid(&old.log()).expect("the first GUI never attached");
    let started = Instant::now();
    let mut second = new.command(mux.path(), 2500);
    second.env("INKTERM_MUX_EXE", &exe);
    let (status2, stderr2) = finish(second.spawn().unwrap());
    let (status1, stderr1) = finish(first);
    let took = started.elapsed();
    let (log1, log2) = (old.log(), new.log());
    kill(pid);
    assert_eq!(status2.code(), Some(0), "second\n{stderr2}\n{log2}");
    assert_eq!(
        server_pid(&log2),
        Some(pid),
        "the second GUI started another server\n{log2}"
    );
    assert_eq!(status1.code(), Some(0), "first\n{stderr1}\n{log1}");
    assert!(log1.contains("a newer Inkterm took over"), "first\n{log1}");
    assert!(
        took < Duration::from_secs(15),
        "the first GUI ran on to its --exit-after: {took:?}"
    );
}

/// The children of `pid` (`pgrep -P`).
fn children(pid: u32) -> Vec<u32> {
    let out = Command::new("/usr/bin/pgrep")
        .args(["-P", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect()
}

/// WP-SS5b (AC-9.1 shape): the window's pane runs in the server, not in the GUI, and a quit
/// detaches: the shell is still the server's child after the GUI has gone.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn the_first_pane_runs_in_the_server_and_outlives_the_gui() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut cmd = home.command(mux.path(), 2500);
    cmd.env("INKTERM_MUX_EXE", &exe);
    let child = cmd.spawn().unwrap();
    let gui = child.id();
    let (status, stderr) = finish(child);
    let log = home.log();
    let pid = server_pid(&log);
    let kids = pid.map(children).unwrap_or_default();
    if let Some(pid) = pid {
        kill(pid);
    }
    assert_eq!(status.code(), Some(0), "inkterm failed\n{stderr}\n{log}");
    assert!(log.contains("remote pane started"), "no remote pane\n{log}");
    assert!(
        !kids.is_empty(),
        "the server has no shell after the GUI quit\n{log}"
    );
    assert!(!kids.contains(&gui));
}

/// One GUI run of a window scenario (`INKTERM_WINDOW_E2E`), its stderr read line by line.
struct Scripted {
    child: Child,
    lines: std::sync::mpsc::Receiver<String>,
    seen: Vec<String>,
}

impl Scripted {
    fn start(home: &Home, mux: &Path, exe: &Path, scenario: &str) -> Self {
        let mut cmd = home.command(mux, 60_000);
        cmd.env("INKTERM_MUX_EXE", exe)
            .env("INKTERM_WINDOW_E2E", scenario);
        let mut child = cmd.spawn().unwrap();
        let err = child.stderr.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::BufRead as _;
            for line in std::io::BufReader::new(err).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            lines,
            seen: Vec::new(),
        }
    }

    /// Waits for the report line `label` and returns it.
    fn report(&mut self, label: &str) -> String {
        let prefix = format!("window e2e: {label} ");
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end {
            if let Ok(line) = self.lines.recv_timeout(Duration::from_millis(100)) {
                let hit = line.starts_with(&prefix);
                self.seen.push(line.clone());
                if hit {
                    return line;
                }
            }
        }
        panic!("no report {label:?}\n{}", self.seen.join("\n"));
    }

    /// SIGKILL, as a crash would end the GUI.
    fn kill9(mut self) {
        self.child.kill().unwrap();
        let _ = self.child.wait();
    }

    fn wait(mut self) -> std::process::ExitStatus {
        let status = self.child.wait().unwrap();
        // The reader thread ends with the pipe; drain what it read.
        while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(200)) {
            self.seen.push(line);
        }
        status
    }
}

fn field(line: &str, key: &str) -> String {
    line.split_whitespace()
        .find_map(|f| f.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("no {key}= in {line:?}"))
        .to_owned()
}

/// A crash run, then a relaunch that reports what it restored: the log of the relaunch only,
/// its `restored` report line, and the server pid.
fn crash_then_relaunch(scenario: &str, label: &str, pause: Duration) -> (String, String, u32) {
    crash_then(scenario, label, pause, "session-report")
}

fn crash_then(scenario: &str, label: &str, pause: Duration, report: &str) -> (String, String, u32) {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut first = Scripted::start(&home, mux.path(), &exe, scenario);
    first.report(label);
    first.kill9();
    let pid = server_pid(&home.log()).expect("the first GUI never attached");
    std::thread::sleep(pause);
    let before = home.log().len();
    let mut second = Scripted::start(&home, mux.path(), &exe, report);
    let restored = second.report("restored");
    let status = second.wait();
    let log = home.log()[before..].to_owned();
    if std::env::var_os("SS_E2E_FULL_LOG").is_some() {
        eprintln!(
            "FULL LOG\n{}\nSERVER LOG\n{}",
            home.log(),
            std::fs::read_to_string(mux.path().join("mux.log")).unwrap_or_default()
        );
    }
    kill(pid);
    assert_eq!(status.code(), Some(0), "relaunch failed\n{log}");
    // The relaunch went to the same server (a GUI crash leaves it running, AC-2.4).
    assert_eq!(server_pid(&log), Some(pid), "another server\n{log}");
    (log, restored, pid)
}

/// AC-2.4 (WP-SS6, D-SS-10): a split made right before the GUI is killed is not in the model the
/// server holds; the relaunch attaches to every pane and the unreferenced one becomes a tab.
/// No pane is started anew.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_split_made_just_before_a_crash_comes_back_as_a_tab() {
    let (log, restored, _) =
        crash_then_relaunch("session-split-kill", "split", Duration::from_millis(200));
    assert_eq!(field(&restored, "panes"), "2", "{restored}\n{log}");
    assert_eq!(field(&restored, "tabs"), "2", "{restored}\n{log}");
    assert_eq!(log.matches("remote pane attached").count(), 2, "{log}");
    assert_eq!(log.matches("becomes a tab").count(), 1, "{log}");
    assert!(
        !log.contains("remote pane started"),
        "a pane restarted\n{log}"
    );
}

/// AC-2.5 (WP-SS6, D-SS-53): a tab closed (Pane.Kill) right before the GUI is killed is still in
/// the server's model; the relaunch finds its tombstone and does not start it again.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_pane_killed_just_before_a_crash_is_not_restarted() {
    let (log, restored, _) =
        crash_then_relaunch("session-close-kill", "closed", Duration::from_millis(200));
    assert_eq!(field(&restored, "tabs"), "1", "{restored}\n{log}");
    assert!(
        !log.contains("remote pane started"),
        "a pane restarted\n{log}"
    );
    assert!(!log.contains("becomes a tab"), "{log}");
}

/// AC-2.5 (WP-SS6, D-SS-74.18): a shell that exits while no GUI is attached is held by the
/// server; the relaunch applies the on-exit rule (the tab closes) and does not start it again.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_shell_that_exits_while_detached_is_not_restarted() {
    let (log, restored, _) = crash_then_relaunch(
        "session-exit-detached",
        "saved",
        Duration::from_millis(3000),
    );
    assert_eq!(field(&restored, "tabs"), "1", "{restored}\n{log}");
    assert!(
        !log.contains("remote pane started"),
        "a pane restarted\n{log}"
    );
}

/// AC-2.3 (WP-SS6b, D-SS-11, D-SS-12): a command that fails and rings in a tab the relaunch never
/// shows sets that pane's sidebar mark and rings the bell, with no mirror made for the pane.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_command_in_a_never_shown_tab_sets_its_mark_without_a_mirror() {
    let (log, restored, _) = crash_then(
        "session-hidden-finish",
        "saved",
        Duration::from_millis(200),
        "session-report-late",
    );
    assert_eq!(field(&restored, "tabs"), "2", "{restored}\n{log}");
    assert_eq!(field(&restored, "active"), "0", "{restored}\n{log}");
    assert_eq!(field(&restored, "mirrors"), "1", "{restored}\n{log}");
    let marks = field(&restored, "marks");
    assert!(marks.contains("Some(Bell)"), "{restored}\n{log}");
    assert_ne!(field(&restored, "bells"), "0", "{restored}\n{log}");
    assert!(
        !log.contains("remote pane started"),
        "a pane restarted\n{log}"
    );
}
