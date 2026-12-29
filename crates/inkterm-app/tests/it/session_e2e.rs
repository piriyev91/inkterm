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

pub(super) fn mux_exe() -> PathBuf {
    let exe = Path::new(BIN).with_file_name("inkterm-mux");
    assert!(
        exe.exists(),
        "{} is missing: run `cargo build -p inkterm-mux` first (or `just e2e-session`)",
        exe.display()
    );
    exe
}

/// One isolated GUI home.
pub(super) struct Home {
    pub(super) dir: PathBuf,
}

impl Home {
    pub(super) fn new(root: &Path, name: &str) -> Self {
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

    pub(super) fn command(&self, mux_dir: &Path, exit_after_ms: u64) -> Command {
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

    pub(super) fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("home/Library/Logs/Inkterm/inkterm.log"))
            .unwrap_or_default()
    }
}

/// A short private directory for the server socket (103-byte limit).
pub(super) fn mux_root() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("mxe").tempdir().unwrap()
}

pub(super) fn server_pid(log: &str) -> Option<u32> {
    let at = log.find("session server: attached")?;
    let line = &log[log[..at].rfind('\n').map_or(0, |i| i + 1)..];
    let line = line.lines().next()?;
    let v = line.split("server_pid=").nth(1)?;
    v.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// Stops a server and waits until it is gone, so that its directory is not removed under it.
pub(super) fn kill(pid: u32) {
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

/// The clips a hidden run played with a shell that reports working, blocked and then `last`, and
/// those of a second GUI that attaches to the same pane of the server.
fn actor_runs(last: &str) -> [Vec<String>; 2] {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let shell = home.dir.join("shell");
    // Only the first pane reports: a hidden second run opens one of its own as well.
    let script = format!(
        r#"#!/bin/sh
say() {{ printf '\033]7501;state=%s\033\\' "$1"; }}
mkdir '{}' || exec sleep 60
sleep 1; say working; sleep 2; say blocked; sleep 2; say {last}; sleep 60
"#,
        home.dir.join("first").display()
    );
    std::fs::write(&shell, script).unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    let run = |ms| {
        let mut cmd = home.command(mux.path(), ms);
        cmd.env("INKTERM_MUX_EXE", &exe)
            .env("INKTERM_TEST_SHELL", &shell)
            .env("INKTERM_ACTOR_E2E", "1");
        let (_, err) = finish(cmd.spawn().unwrap());
        err.lines()
            .filter_map(|l| l.strip_prefix("actor e2e: started group="))
            .map(|l| l.split(' ').next().unwrap().to_owned())
            .collect()
    };
    let runs = [run(9000), run(3000)];
    let log = home.log();
    if let Some(pid) = server_pid(&log) {
        kill(pid);
    }
    assert!(log.contains("remote pane attached"), "{log}");
    runs
}

/// T-ACT with a pane of the session server (docs/specs/ai-motion.md FR-PS-2, FR-ACT-2): the states
/// play like in an in-app pane; after a reattach a result that was seen does not play again, a
/// program that still works does.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_server_pane_plays_the_status_and_a_reattach_does_not_repeat_the_result() {
    let [first, again] = actor_runs("done");
    assert_eq!(first, ["Working", "Blocked", "Done"]);
    assert!(again.is_empty(), "{again:?}");
    let [first, again] = actor_runs("working");
    assert_eq!(first, ["Working", "Blocked", "Working"]);
    assert_eq!(again, ["Working"]);
}

/// One GUI run of a window scenario (`INKTERM_WINDOW_E2E`), its stderr read line by line.
struct Scripted {
    child: Child,
    lines: std::sync::mpsc::Receiver<String>,
    seen: Vec<String>,
}

impl Scripted {
    fn start(home: &Home, mux: &Path, exe: &Path, scenario: &str) -> Self {
        Self::start_env(home, mux, exe, scenario, &[])
    }

    /// [`Scripted::start`] with extra environment (it wins over the defaults).
    fn start_env(
        home: &Home,
        mux: &Path,
        exe: &Path,
        scenario: &str,
        env: &[(&str, &Path)],
    ) -> Self {
        let mut cmd = home.command(mux, 60_000);
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.env("INKTERM_MUX_EXE", exe)
            .env("INKTERM_WINDOW_E2E", scenario)
            // A close dialog is answered "Close" and reported (a hidden run cannot click).
            .env("INKTERM_E2E_CONFIRM", "yes");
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

    /// [`Self::wait`], with every stderr line the run printed.
    fn wait_lines(mut self) -> (std::process::ExitStatus, Vec<String>) {
        let status = self.child.wait().unwrap();
        while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(200)) {
            self.seen.push(line);
        }
        (status, self.seen)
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

/// FR-SP-3, FR-SP-4 (docs/specs/sidebar-program-status.md): a program that waits in a tab the
/// relaunch never showed is known to the sidebar, and Cmd+J goes to it. The server knows nothing
/// of it: `INKTERM_E2E_MUX` runs this with the server of an older release.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_program_waiting_in_a_never_shown_tab_is_known_and_cmd_j_goes_there() {
    let exe = std::env::var_os("INKTERM_E2E_MUX").map_or_else(mux_exe, PathBuf::from);
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut first = Scripted::start(&home, mux.path(), &exe, "session-hidden-waiting");
    first.report("saved");
    first.kill9();
    let pid = server_pid(&home.log()).expect("the first GUI never attached");
    let mut second = Scripted::start(&home, mux.path(), &exe, "session-report-jump");
    let restored = second.report("restored");
    let jumped = second.report("jumped");
    let status = second.wait();
    kill(pid);
    let log = home.log();
    assert_eq!(status.code(), Some(0), "{log}");
    assert_eq!(field(&restored, "active"), "0", "{restored}\n{log}");
    let marks = field(&restored, "marks");
    assert!(marks.contains("Some(Waiting)"), "{restored}\n{log}");
    assert_eq!(field(&jumped, "active"), "1", "{jumped}\n{log}");
    assert!(
        field(&jumped, "marks").contains("Some(Waiting)"),
        "{jumped}"
    );
}

/// AC-2.3 (WP-SS6b, D-SS-11, D-SS-12): a command that fails and rings in a tab the relaunch never
/// shows sets that pane's sidebar mark and rings the bell.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_command_in_a_never_shown_tab_sets_its_mark() {
    let (log, restored, _) = crash_then(
        "session-hidden-finish",
        "saved",
        Duration::from_millis(200),
        "session-report-late",
    );
    assert_eq!(field(&restored, "tabs"), "2", "{restored}\n{log}");
    assert_eq!(field(&restored, "active"), "0", "{restored}\n{log}");
    // The shown tab's mirror and, as a command runs there, the hidden one's (D361).
    assert_eq!(field(&restored, "mirrors"), "2", "{restored}\n{log}");
    let marks = field(&restored, "marks");
    assert!(marks.contains("Some(Bell)"), "{restored}\n{log}");
    assert_ne!(field(&restored, "bells"), "0", "{restored}\n{log}");
    assert!(
        !log.contains("remote pane started"),
        "a pane restarted\n{log}"
    );
}

/// The working directory of process `pid` (`lsof`), empty when unknown.
fn cwd_of(pid: u32) -> String {
    let out = Command::new("/usr/sbin/lsof")
        .args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    out.lines()
        .find_map(|l| l.strip_prefix('n'))
        .unwrap_or_default()
        .to_owned()
}

pub(super) fn alive(pid: u32) -> bool {
    Command::new("/bin/kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn gone_soon(pid: u32) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
    while alive(pid) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    !alive(pid)
}

/// The shells of a server and the programs they run.
fn shells_and_programs(server: u32) -> (Vec<u32>, Vec<u32>) {
    let shells = children(server);
    let programs = shells.iter().flat_map(|s| children(*s)).collect();
    (shells, programs)
}

fn dialogs(seen: &[String]) -> Vec<&String> {
    seen.iter()
        .filter(|l| l.starts_with("window e2e: dialog"))
        .collect()
}

/// AC-9.1 (WP-SS7, D-SS-40): Cmd+Q with a program running asks nothing and the GUI is gone in
/// under 1 s; the relaunch attaches to the same shell, whose program still runs.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_quit_with_a_running_program_detaches_without_a_dialog() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut first = Scripted::start(&home, mux.path(), &exe, "session-quit");
    first.report("saved");
    let server = server_pid(&home.log()).expect("never attached");
    let (shells, programs) = shells_and_programs(server);
    first.report("quit");
    let asked = Instant::now();
    let (status, seen) = first.wait_lines();
    let took = asked.elapsed();
    let before = home.log().len();
    let mut second = Scripted::start(&home, mux.path(), &exe, "session-report");
    let restored = second.report("restored");
    let again = second.wait();
    let log = home.log()[before..].to_owned();
    let shells_after = children(server);
    kill(server);
    assert_eq!(status.code(), Some(0), "{}", seen.join("\n"));
    assert!(dialogs(&seen).is_empty(), "a dialog\n{}", seen.join("\n"));
    assert!(took < Duration::from_secs(1), "the GUI took {took:?} to go");
    // D-SS-66: the ending Quit sits under Quit as its Option alternate.
    assert!(
        home.log()
            .contains("the ending Quit is the Option alternate of Quit"),
        "no Quit alternate"
    );
    assert!(!programs.is_empty(), "no program ran");
    assert!(programs.iter().all(|p| alive(*p)) || shells_after == shells);
    assert_eq!(again.code(), Some(0), "{log}");
    assert_eq!(field(&restored, "panes"), "1", "{restored}");
    assert_eq!(shells_after, shells, "other shells\n{log}");
    assert!(log.contains("remote pane attached"), "{log}");
    assert!(
        !log.contains("remote pane started"),
        "a pane restarted\n{log}"
    );
}

/// AC-9.4 (D-SS-42): "Quit and End All Sessions" asks once, naming both programs; no pane
/// process and no server stays; the state says `ended`; the relaunch has the layout with new
/// shells.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn ending_all_sessions_asks_once_and_leaves_no_process() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut first = Scripted::start(&home, mux.path(), &exe, "session-end-all");
    first.report("saved");
    let server = server_pid(&home.log()).expect("never attached");
    let (shells, programs) = shells_and_programs(server);
    let (status, seen) = first.wait_lines();
    let server_gone = gone_soon(server);
    let file = std::fs::read(mux.path().join("session.json")).unwrap_or_default();
    let before = home.log().len();
    let mut second = Scripted::start(&home, mux.path(), &exe, "session-report");
    let restored = second.report("restored");
    let again = second.wait();
    let log = home.log()[before..].to_owned();
    if let Some(p) = server_pid(&log) {
        kill(p);
    }
    let asked = dialogs(&seen);
    assert_eq!(status.code(), Some(0), "{}", seen.join("\n"));
    assert_eq!(asked.len(), 1, "{}", seen.join("\n"));
    assert!(
        asked[0].contains("scope=App") && asked[0].matches("\"sleep\"").count() == 2,
        "{}",
        asked[0]
    );
    assert!(server_gone, "the server still runs");
    assert_eq!(shells.len(), 2);
    assert_eq!(programs.len(), 2);
    for pid in shells.iter().chain(&programs) {
        assert!(gone_soon(*pid), "pid {pid} still runs");
    }
    let file: serde_json::Value = serde_json::from_slice(&file).expect("state file");
    assert_eq!(file["mux"]["ended"], serde_json::json!(true), "{file}");
    assert_eq!(again.code(), Some(0), "{log}");
    assert_eq!(field(&restored, "tabs"), "2", "{restored}\n{log}");
    assert_ne!(server_pid(&log), Some(server));
    assert_eq!(log.matches("remote pane started").count(), 2, "{log}");
}

/// AC-9.5: Cmd+W on a pane running `sleep` asks with the pane's program (from `Pane.Procs`)
/// and ends only that pane.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn closing_a_busy_pane_asks_and_ends_only_that_pane() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut first = Scripted::start(&home, mux.path(), &exe, "session-close-busy");
    first.report("split");
    let server = server_pid(&home.log()).expect("never attached");
    let (shells, _) = shells_and_programs(server);
    let closed = first.report("closed");
    let left = children(server);
    let (status, seen) = first.wait_lines();
    let mux_log = std::fs::read_to_string(mux.path().join("mux.log")).unwrap_or_default();
    kill(server);
    let asked = dialogs(&seen);
    assert_eq!(status.code(), Some(0), "{}", seen.join("\n"));
    assert_eq!(asked.len(), 1, "{}", seen.join("\n"));
    assert!(
        asked[0].contains("scope=Pane") && asked[0].contains("programs=[\"sleep\"]"),
        "{}",
        asked[0]
    );
    assert_eq!(field(&closed, "panes"), "1", "{closed}");
    assert_eq!(shells.len(), 2);
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(mux_log.matches("pane killed").count(), 1, "{mux_log}");
}

/// AC-9.6 (D-SS-64, D-SS-45): a quit event with a logout reason while `sleep` runs asks, and
/// `Server.Freeze` is sent before the GUI exits; the same event without a reason (Dock Quit)
/// asks nothing and detaches.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_logout_asks_then_freezes_and_a_dock_quit_detaches() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    // Logout.
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut first = Scripted::start(&home, mux.path(), &exe, "session-logout");
    first.report("saved");
    let server = server_pid(&home.log()).expect("never attached");
    let (status, seen) = first.wait_lines();
    let log = home.log();
    let mux_log = std::fs::read_to_string(mux.path().join("mux.log")).unwrap_or_default();
    kill(server);
    let asked = dialogs(&seen);
    assert_eq!(status.code(), Some(0), "{}\n{log}", seen.join("\n"));
    assert_eq!(asked.len(), 1, "{}", seen.join("\n"));
    assert!(
        asked[0].contains("scope=App") && asked[0].contains("\"sleep\""),
        "{}",
        asked[0]
    );
    assert!(log.contains("session server: frozen ok=true"), "{log}");
    assert!(mux_log.contains("state frozen"), "{mux_log}");
    // Dock Quit.
    let mux2 = mux_root();
    let home2 = Home::new(tmp.path(), "b");
    let mut dock = Scripted::start(&home2, mux2.path(), &exe, "session-dock-quit");
    dock.report("saved");
    let server2 = server_pid(&home2.log()).expect("never attached");
    let (shells, programs) = shells_and_programs(server2);
    let (status2, seen2) = dock.wait_lines();
    let log2 = home2.log();
    let still = shells.iter().chain(&programs).all(|p| alive(*p));
    kill(server2);
    assert_eq!(status2.code(), Some(0), "{}\n{log2}", seen2.join("\n"));
    assert!(dialogs(&seen2).is_empty(), "{}", seen2.join("\n"));
    assert!(!log2.contains("session server: frozen"), "{log2}");
    assert!(!programs.is_empty() && still, "the sessions ended\n{log2}");
}

/// AC-9.2 (D-SS-41): the red X with a running program hides the window with no dialog; the
/// program keeps running; the Dock click shows the same window again, with the same pane.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn the_red_x_hides_the_window_and_the_dock_click_shows_it() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut first = Scripted::start(&home, mux.path(), &exe, "session-hide");
    let saved = first.report("saved");
    let server = server_pid(&home.log()).expect("never attached");
    let (shells, programs) = shells_and_programs(server);
    let hidden = first.report("hidden");
    let running = programs.iter().all(|p| alive(*p));
    let shown = first.report("shown");
    let (status, seen) = first.wait_lines();
    let log = home.log();
    let after = children(server);
    kill(server);
    assert_eq!(status.code(), Some(0), "{}", seen.join("\n"));
    assert!(dialogs(&seen).is_empty(), "a dialog\n{}", seen.join("\n"));
    // The run is off screen (`visible` stays false); the window's own state says hidden.
    assert_eq!(field(&saved, "hidden"), "false", "{saved}");
    assert_eq!(field(&hidden, "hidden"), "true", "{hidden}");
    assert_eq!(field(&hidden, "windows"), "1", "{hidden}");
    assert!(!programs.is_empty(), "no program ran");
    assert!(running, "the program ended with the hidden window");
    assert_eq!(field(&shown, "hidden"), "false", "{shown}");
    assert_eq!(field(&shown, "panes"), field(&saved, "panes"), "{shown}");
    assert_eq!(after, shells, "the pane changed\n{log}");
    assert!(log.contains("session server: a window is hidden"), "{log}");
    assert!(
        log.contains("session server: a hidden window is shown"),
        "{log}"
    );
    // D-SS-83: "Close Window and End Sessions" sits under Close Window as its Option alternate.
    assert!(
        !log.contains("the Close Window alternate was not found"),
        "no Close Window alternate\n{log}"
    );
}

/// AC-9.3 (D-SS-41): "Close Window and End Sessions" asks once for the window, naming both
/// programs, then every pane of the window ends.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn closing_a_window_and_its_sessions_asks_once_and_ends_its_panes() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut first = Scripted::start(&home, mux.path(), &exe, "session-close-end");
    first.report("saved");
    let server = server_pid(&home.log()).expect("never attached");
    let (shells, programs) = shells_and_programs(server);
    let (status, seen) = first.wait_lines();
    let mux_log = std::fs::read_to_string(mux.path().join("mux.log")).unwrap_or_default();
    let left: Vec<u32> = shells
        .iter()
        .chain(&programs)
        .copied()
        .filter(|p| !gone_soon(*p))
        .collect();
    kill(server);
    let asked = dialogs(&seen);
    assert_eq!(status.code(), Some(0), "{}", seen.join("\n"));
    assert_eq!(asked.len(), 1, "{}", seen.join("\n"));
    assert!(
        asked[0].contains("scope=Window")
            && asked[0].contains("sleep")
            && asked[0].matches("sleep").count() == 2,
        "{}",
        asked[0]
    );
    assert_eq!(shells.len(), 2, "{shells:?}");
    assert_eq!(programs.len(), 2, "{programs:?}");
    assert!(left.is_empty(), "still running: {left:?}");
    assert_eq!(mux_log.matches("pane killed").count(), 2, "{mux_log}");
}

/// AC-1.4 (WP-SS8, D-SS-5): `kill -9` of the server while a GUI is attached: within 2 s a new
/// server runs, every pane of the window is back in the same layout with a new shell, and the
/// window shows the notice.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_server_crash_restarts_every_pane_in_place_with_a_notice() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let home = Home::new(tmp.path(), "a");
    let mut first = Scripted::start(&home, mux.path(), &exe, "session-server-crash");
    let saved = first.report("saved");
    let server = server_pid(&home.log()).expect("never attached");
    let (shells, _) = shells_and_programs(server);
    let crashed = Instant::now();
    let _ = Command::new("/bin/kill")
        .args(["-9", &server.to_string()])
        .status();
    let recovered = first.report("recovered");
    let took = crashed.elapsed();
    let (status, seen) = first.wait_lines();
    let log = home.log();
    let pids: Vec<u32> = log
        .lines()
        .filter(|l| l.contains("session server: attached"))
        .filter_map(|l| l.split("server_pid=").nth(1))
        .filter_map(|r| r.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok())
        .collect();
    let second = pids.last().copied();
    let new_shells = second.map(children).unwrap_or_default();
    let cwds: Vec<String> = new_shells.iter().map(|p| cwd_of(*p)).collect();
    if let Some(p) = second.filter(|p| *p != server) {
        kill(p);
    }
    assert_eq!(status.code(), Some(0), "{}", seen.join("\n"));
    assert!(took < Duration::from_secs(5), "took {took:?}");
    assert_ne!(second, Some(server), "no new server\n{log}");
    assert_eq!(
        field(&recovered, "tabs"),
        field(&saved, "tabs"),
        "{recovered}"
    );
    assert_eq!(field(&recovered, "windows"), "1", "{recovered}");
    assert_eq!(shells.len(), 3, "{shells:?}");
    assert_eq!(new_shells.len(), 3, "{new_shells:?}\n{log}");
    assert!(new_shells.iter().all(|p| !shells.contains(p)));
    // The pane that was in /usr/bin starts there again; a new pane inherits it (Cmd+D).
    assert!(
        cwds.iter().filter(|c| c.as_str() == "/usr/bin").count() >= 1,
        "{cwds:?}\n{log}"
    );
    assert!(
        log.contains("The session server stopped; sessions were restarted."),
        "no notice\n{log}"
    );
    // AC-6.3: the file the killed server left loads (atomic writes): never set aside as bad.
    assert!(
        !mux.path().join("session.json.bad").exists(),
        "the killed server left a broken file"
    );
}

/// A server's state file after a reboot: two windows, three workspaces in the first, nested
/// splits, a renamed tab and named panes, each row with its server key and folder.
fn reboot_fixture() -> serde_json::Value {
    let pane = |key: u64, cwd: &str, name: Option<&str>| {
        let mut p = serde_json::json!({ "type": "pane", "key": key, "cwd": cwd });
        if let Some(n) = name {
            p["name"] = n.into();
        }
        p
    };
    serde_json::json!({
        "version": 1,
        "windows": [
            {
                "frame": { "x": 80.0, "y": 60.0, "width": 900.0, "height": 600.0 },
                "fullscreen": false,
                "active_tab": 0,
                "spaces": [
                    { "name": "api", "tabs": [0, 1], "active_tab": 0, "expanded": true },
                    { "tabs": [2], "active_tab": 2, "expanded": true },
                    { "name": "docs", "tabs": [3], "active_tab": 3, "expanded": true }
                ],
                "active_space": 0,
                "sidebar": { "shown": false, "width_pt": 260.0 },
                "tabs": [
                    {
                        "title": "build",
                        "focused": 1,
                        "zoomed": false,
                        "layout": {
                            "type": "split", "axis": "x", "ratios": [0.5, 0.5],
                            "children": [
                                pane(1, "/usr/bin", None),
                                {
                                    "type": "split", "axis": "y", "ratios": [0.5, 0.5],
                                    "children": [
                                        pane(2, "/usr/lib", Some("logs")),
                                        pane(3, "/bin", None)
                                    ]
                                }
                            ]
                        }
                    },
                    { "focused": 0, "zoomed": false, "layout": pane(4, "/usr/sbin", None) },
                    { "focused": 0, "zoomed": false, "layout": pane(5, "/usr/share", None) },
                    {
                        "title": "notes",
                        "focused": 0,
                        "zoomed": false,
                        "layout": pane(6, "/usr", Some("scratch"))
                    }
                ]
            },
            {
                "frame": { "x": 200.0, "y": 120.0, "width": 800.0, "height": 500.0 },
                "fullscreen": false,
                "active_tab": 0,
                "tabs": [
                    { "focused": 0, "zoomed": false, "layout": pane(7, "/usr/libexec", None) }
                ]
            }
        ],
        "mux": { "next_key": 8 }
    })
}

/// AC-6.4 (D-SS-35): a reboot (the server and its panes are gone, the state file stays): the
/// launch starts a server that loads the file, and the GUI rebuilds both windows, the three
/// workspaces, the nested splits, the tab and pane names and the focus, and starts every row
/// cold, under its key, in its folder.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_reboot_brings_back_windows_workspaces_splits_names_and_folders() {
    use std::os::unix::fs::PermissionsExt as _;
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let mux = mux_root();
    let state = mux.path().join("session.json");
    std::fs::write(&state, serde_json::to_vec(&reboot_fixture()).unwrap()).unwrap();
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o600)).unwrap();
    let home = Home::new(tmp.path(), "a");
    let mut run = Scripted::start(&home, mux.path(), &exe, "session-report");
    let restored = run.report("restored");
    let log = home.log();
    let server = server_pid(&log).expect("never attached");
    let mut cwds: Vec<String> = children(server).into_iter().map(cwd_of).collect();
    cwds.sort();
    let status = run.wait();
    let log = home.log();
    kill(server);
    assert_eq!(status.code(), Some(0), "{log}");
    assert_eq!(field(&restored, "windows"), "2", "{restored}");
    assert_eq!(field(&restored, "tabs"), "4", "{restored}");
    assert_eq!(field(&restored, "titles"), "build,-,-,notes", "{restored}");
    assert_eq!(field(&restored, "panes"), "6", "{restored}");
    assert_eq!(field(&restored, "active"), "0", "{restored}");
    assert_eq!(
        field(&restored, "names"),
        "-,logs,-,-,-,scratch",
        "{restored}"
    );
    let spaces = field(&restored, "spaces");
    assert_eq!(spaces.split(',').count(), 3, "{restored}");
    assert!(
        spaces.starts_with("api,") && spaces.ends_with(",docs"),
        "{restored}"
    );
    for key in 1..=7 {
        assert!(
            log.contains(&format!("remote pane started key={key}\n"))
                || log.contains(&format!("remote pane started key={key} ")),
            "key {key} not started cold\n{log}"
        );
    }
    assert!(!log.contains("remote pane attached"), "{log}");
    let mut want: Vec<String> = [
        "/bin",
        "/usr",
        "/usr/bin",
        "/usr/lib",
        "/usr/libexec",
        "/usr/sbin",
        "/usr/share",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    want.sort();
    assert_eq!(cwds, want, "{log}");
}

/// D-SS-38, D-SS-65, AC-7.1 and AC-7.2 through the real GUI: a reboot fixture whose row 4 (a
/// tab not shown at launch) carries an agent note. With the default `resume_agents = "auto"`
/// the GUI starts that row cold with its resume, and the server types `claude --resume <id>`
/// at the first prompt, in the note's folder; with `"off"` the stub never runs.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn a_reboot_resumes_the_agent_row_unless_resume_agents_is_off() {
    use std::os::unix::fs::PermissionsExt as _;
    const ID: &str = "0123abcd-0000-4000-8000-00000000beef";
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    let proj = tmp.path().join("proj");
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    let stub_log = tmp.path().join("stub.log");
    let exec = |path: &Path, body: String| {
        std::fs::write(path, body).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    exec(
        &bin.join("claude"),
        format!(
            "#!/bin/sh\necho \"ARGS=$*|CWD=$(pwd)\" >> '{}'\nexec sleep 30\n",
            stub_log.display()
        ),
    );
    // The test shell with the stub on PATH and an OSC 133 `A` prompt (shell integration).
    let shell = tmp.path().join("shell.sh");
    exec(
        &shell,
        format!(
            "#!/bin/sh\nexport PATH='{}':/usr/bin:/bin\nexport PS1=\"$(printf '\\033]133;A\\007')$ \"\nexec /bin/sh -i\n",
            bin.display()
        ),
    );
    let mut fixture = reboot_fixture();
    fixture["windows"][0]["tabs"][1]["layout"]["agent"] = serde_json::json!({
        "name": "claude", "session_id": ID, "cwd": proj.to_string_lossy()
    });
    for (name, off) in [("auto", false), ("off", true)] {
        let _ = std::fs::remove_file(&stub_log);
        let mux = mux_root();
        let state = mux.path().join("session.json");
        std::fs::write(&state, serde_json::to_vec(&fixture).unwrap()).unwrap();
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o600)).unwrap();
        let home = Home::new(tmp.path(), name);
        if off {
            std::fs::write(
                home.dir.join("cfg/inkterm.toml"),
                "[shell_integration]\ninject = false\n\n[session]\npersistent = true\nresume_agents = \"off\"\n",
            )
            .unwrap();
        }
        let mut run = Scripted::start_env(
            &home,
            mux.path(),
            &exe,
            "session-report",
            &[("INKTERM_TEST_SHELL", shell.as_path())],
        );
        let _ = run.report("restored");
        let end = Instant::now() + Duration::from_secs(if off { 4 } else { 15 });
        while Instant::now() < end && !stub_log.exists() {
            std::thread::sleep(Duration::from_millis(100));
        }
        let status = run.wait();
        let log = home.log();
        if let Some(server) = server_pid(&log) {
            kill(server);
        }
        assert_eq!(status.code(), Some(0), "{log}");
        let lines = std::fs::read_to_string(&stub_log).unwrap_or_default();
        if off {
            assert!(
                lines.is_empty(),
                "resume_agents = off still resumed: {lines}"
            );
        } else {
            let line = lines
                .lines()
                .next()
                .unwrap_or_else(|| panic!("not resumed\n{log}"));
            assert_eq!(lines.lines().count(), 1, "{lines}");
            assert!(
                line.starts_with(&format!("ARGS=--resume {ID}|CWD=")),
                "{line}"
            );
            let cwd = line.split("|CWD=").nth(1).unwrap();
            assert_eq!(
                Path::new(cwd).canonicalize().unwrap(),
                proj.canonicalize().unwrap()
            );
        }
    }
}

/// The pid of the older server, from the GUI's warning (D-SS-88).
fn old_server_pid(log: &str) -> Option<u32> {
    let line = log
        .lines()
        .find(|l| l.contains("an older Inkterm's server runs"))?;
    let v = line.split("pid=").nth(1)?;
    v.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// AC-8.2 (D-SS-39, D-SS-88) through the real GUI: a server of an older protocol runs (a real
/// `inkterm-mux` playing protocol 0). The GUI asks; **Later** ends nothing (the older server
/// still runs after the GUI quit, the window ran in-app), **Restart Sessions** stops it and the
/// GUI attaches to a new server of this build.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-session`"]
fn an_older_server_is_kept_on_later_and_replaced_on_restart() {
    let exe = mux_exe();
    let tmp = tempfile::Builder::new()
        .prefix("ik-ss-e2e-")
        .tempdir()
        .unwrap();
    for answer in ["later", "restart"] {
        let mux = mux_root();
        let started = Command::new(&exe)
            .arg("--detach")
            .env_clear()
            .env("INKTERM_MUX_DIR", mux.path())
            .env("INKTERM_MUX_TEST_PROTO", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(started.success());
        let sock = mux.path().join("mux.sock");
        let end = Instant::now() + Duration::from_secs(10);
        while std::os::unix::net::UnixStream::connect(&sock).is_err() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        let home = Home::new(tmp.path(), answer);
        let mut run = Scripted::start_env(
            &home,
            mux.path(),
            &exe,
            "session-report",
            &[("INKTERM_E2E_OLD_SERVER", Path::new(answer))],
        );
        let _ = run.report("restored");
        let asked = run
            .seen
            .iter()
            .any(|l| l == &format!("window e2e: old server prompt answer={answer}"));
        let seen = run.seen.clone();
        let status = run.wait();
        let log = home.log();
        let old = old_server_pid(&log);
        let new = server_pid(&log);
        let old_alive = old.is_some_and(alive);
        if let Some(p) = old {
            kill(p);
        }
        if let Some(p) = new {
            kill(p);
        }
        assert_eq!(status.code(), Some(0), "{log}");
        assert!(asked, "no prompt: {seen:?}\n{log}");
        assert!(old.is_some(), "the older server was not named: {log}");
        if answer == "later" {
            assert!(old_alive, "Later ended the older server: {log}");
            assert!(new.is_none(), "Later attached somewhere: {log}");
            assert!(log.contains("older sessions kept (Later)"), "{log}");
        } else {
            assert!(!old_alive, "Restart left the older server running: {log}");
            assert!(log.contains("the older server ended"), "{log}");
            assert!(new.is_some_and(|n| Some(n) != old), "no new server: {log}");
        }
    }
}
