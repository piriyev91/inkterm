//! T-SB-PTY `sidebar_pty_real` (FR-SB-7, D294): a real PTY through the real engine feeds the
//! workspace crate's [`Sidebar`] the way `win/events.rs` does (`CommandRunning`,
//! `CommandFinished`, `Cwd`), on a real clock and with no window. The shipped integration
//! scripts drive zsh and `/bin/bash` (the 3.2 DEBUG-trap path); Homebrew bash >= 4.4 (the `PS0`
//! path) and fish run only when installed and are reported as skipped otherwise. Every shell
//! runs with the prompt marks on and off: `CommandRunning` must arrive in both (D294); the
//! results (OK, failed `1`, Ctrl+C -> none) are checked with the marks on, where the engine
//! reports the finished commands.
//!
//! Cases per shell: `sleep 1` shows running, then OK; `false` -> failed `1`; Ctrl+C -> no mark;
//! an empty Enter changes nothing; a `cd` emits `Cwd` and the automatic workspace name follows;
//! `yes | head -1000` while the window is unseen sets the unseen output flag once (the app's
//! gate, [`SidebarFeed::wants_output`], sends one output event per unseen transition).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::win::sidebar_glue::SidebarFeed;
use inkterm_term::{PtyOptions, TermEvent, TermSize, Terminal, TerminalConfig};
use inkterm_workspace::{Command, Event, Mark, PaneRef, PaneStatus, Sidebar, SpaceId, TabRef};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The terminal, the sidebar it feeds and what the cases observed.
struct Rig {
    term: Terminal,
    sidebar: Sidebar,
    space: SpaceId,
    pane: PaneRef,
    start: Instant,
    /// A running mark was seen on the pane at some point since the last reset.
    saw_running: bool,
    /// Output events the app's gate let through.
    outputs: u32,
    /// Whether to emulate the app's output feed (the gate is asked at every poll).
    feed_output: bool,
    /// The child exited.
    exited: bool,
}

impl Rig {
    fn new(
        program: &Path,
        args: &[String],
        env: Vec<(String, String)>,
        prompt_marks: bool,
    ) -> Self {
        let mut env = env;
        env.push(("TERM_PROGRAM".into(), "Inkterm".into()));
        let mut command = vec![program.to_string_lossy().into_owned()];
        command.extend(args.iter().cloned());
        let options = PtyOptions {
            command: Some(command),
            env,
            pane_id: 11,
            ..PtyOptions::default()
        };
        let config = TerminalConfig {
            prompt_marks,
            ..TerminalConfig::default()
        };
        let term = Terminal::spawn(TermSize::new(30, 100), config, &options, || {}).expect("spawn");
        let mut sidebar = Sidebar::new();
        let (tab, pane) = (TabRef::new(1), PaneRef::new(1));
        sidebar
            .apply(Command::AddSpace {
                cwd: None,
                tab,
                pane,
            })
            .unwrap();
        let space = sidebar.workspaces().space_of_tab(tab).unwrap();
        // A key, visible window: statuses are seen unless a case says otherwise (D281).
        sidebar.apply(Command::SetWindowKey(true)).unwrap();
        sidebar.apply(Command::SetWindowVisible(true)).unwrap();
        Self {
            term,
            sidebar,
            space,
            pane,
            start: Instant::now(),
            saw_running: false,
            outputs: 0,
            feed_output: false,
            exited: false,
        }
    }

    fn status(&self) -> PaneStatus {
        self.sidebar.status().pane(self.pane)
    }

    fn name(&self) -> String {
        self.sidebar
            .workspaces()
            .space(self.space)
            .unwrap()
            .display_name()
    }

    fn send(&mut self, event: Event) {
        let now = self.start.elapsed();
        let pane = self.pane;
        let _ = self.sidebar.apply(Command::Status { pane, event, now });
        if self.status().mark() == Some(Mark::Running) {
            self.saw_running = true;
        }
    }

    /// Takes the terminal's events for one poll and feeds them to the sidebar.
    fn poll(&mut self) {
        for ev in self.term.take_events() {
            match ev {
                TermEvent::CommandRunning { running } => {
                    self.send(Event::CommandRunning { running });
                }
                TermEvent::CommandFinished { status, ran, .. } => {
                    self.send(Event::CommandFinished { ran, status });
                }
                TermEvent::Cwd { host, path } => {
                    let hosts: Vec<String> =
                        inkterm_macos::macos::host_name().into_iter().collect();
                    if let Some(dir) = crate::session_glue::local_path(Some((host, path)), &hosts) {
                        let cwd = Some(dir.to_string_lossy().into_owned());
                        let space = self.space;
                        let _ = self.sidebar.apply(Command::SetSpaceCwd { space, cwd });
                    }
                }
                TermEvent::ChildExit(_) => self.exited = true,
                _ => {}
            }
        }
        // The app's output feed: asked per snapshot with damage, sends once per unseen transition.
        if self.feed_output
            && self.status().running_since().is_some()
            && SidebarFeed::wants_output(&self.sidebar, self.pane)
        {
            self.outputs += 1;
            self.send(Event::Output);
        }
    }

    /// Polls until `done` holds (true) or `limit` passes (false).
    fn until(&mut self, limit: Duration, done: impl Fn(&Self) -> bool) -> bool {
        let end = Instant::now() + limit;
        loop {
            self.poll();
            if done(self) {
                return true;
            }
            if self.exited || Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Polls for `span` whatever happens.
    fn pump(&mut self, span: Duration) {
        self.until(span, |_| false);
    }

    fn type_line(&self, line: &str) {
        self.term
            .write_input(format!("{line}\n").as_bytes())
            .unwrap();
    }
}

fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/shell-integration")
        .join(name)
}

fn temp_dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("inkterm-sbpty-{tag}-"))
        .tempdir()
        .unwrap()
}

fn find(name: &str) -> Option<PathBuf> {
    ["/bin", "/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"]
        .iter()
        .map(|d| Path::new(d).join(name))
        .find(|p| p.exists())
}

/// The cases of one shell. `proj` is an existing folder the `cd` case enters.
fn cases(name: &str, mut rig: Rig, proj: &Path, marks: bool) {
    let tag = format!("{name} (prompt marks {})", if marks { "on" } else { "off" });
    // The first prompt: the shell has started and is idle.
    rig.pump(Duration::from_millis(2500));
    assert!(rig.status().mark().is_none(), "{tag}: a mark at start");

    // `sleep 1`: running while it runs (also with the marks off, D294), then it ends.
    rig.type_line("sleep 1");
    assert!(
        rig.until(Duration::from_secs(15), |r| r.saw_running),
        "{tag}: no running mark for `sleep 1`"
    );
    assert!(
        rig.until(Duration::from_secs(15), |r| r
            .status()
            .running_since()
            .is_none()),
        "{tag}: `sleep 1` never ended"
    );
    if marks {
        rig.pump(Duration::from_millis(300));
        assert_eq!(rig.status().result(), Some(Mark::Ok), "{tag}: sleep 1");
    }

    // `false`: failed with status 1 (the previous result stays until the command starts).
    if marks {
        rig.saw_running = false;
        rig.type_line("false");
        assert!(
            rig.until(Duration::from_secs(15), |r| r.saw_running),
            "{tag}: `false` never showed running"
        );
        assert!(
            rig.until(Duration::from_secs(15), |r| r
                .status()
                .running_since()
                .is_none()),
            "{tag}: `false` never ended"
        );
        rig.pump(Duration::from_millis(300));
        assert_eq!(rig.status().result(), Some(Mark::Failed(1)), "{tag}: false");
    }

    // Ctrl+C: the command ends with no result.
    rig.saw_running = false;
    rig.type_line("sleep 30");
    assert!(
        rig.until(Duration::from_secs(15), |r| r
            .status()
            .running_since()
            .is_some()),
        "{tag}: `sleep 30` never ran"
    );
    rig.term.write_input(&[0x03]).unwrap();
    assert!(
        rig.until(Duration::from_secs(15), |r| r
            .status()
            .running_since()
            .is_none()),
        "{tag}: Ctrl+C did not end the command"
    );
    rig.pump(Duration::from_millis(500));
    assert_eq!(rig.status().result(), None, "{tag}: Ctrl+C left a result");
    assert_eq!(rig.status().mark(), None, "{tag}: Ctrl+C left a mark");

    // An empty Enter changes nothing.
    let before = rig.status();
    rig.term.write_input(b"\n").unwrap();
    rig.pump(Duration::from_millis(800));
    assert_eq!(
        rig.status(),
        before,
        "{tag}: an empty Enter changed the status"
    );

    // `cd`: the cwd reaches the sidebar and the automatic name follows.
    rig.type_line(&format!("cd '{}'", proj.display()));
    assert!(
        rig.until(Duration::from_secs(15), |r| r.name() == "proj"),
        "{tag}: the workspace name did not follow the cd, it is {:?}",
        rig.name()
    );

    // Output while the window is unseen: the unseen flag is set once, not per poll.
    rig.sidebar.apply(Command::SetWindowKey(false)).unwrap();
    rig.feed_output = true;
    rig.outputs = 0;
    // The sleep keeps the command running across several polls (the output feed needs one).
    rig.type_line("{ yes | head -1000; sleep 1; }");
    assert!(
        rig.until(Duration::from_secs(15), |r| r.outputs > 0),
        "{tag}: no output reached the sidebar"
    );
    assert!(
        rig.until(Duration::from_secs(15), |r| r
            .status()
            .running_since()
            .is_none()),
        "{tag}: `yes | head -1000` never ended"
    );
    rig.pump(Duration::from_millis(300));
    assert_eq!(
        rig.outputs, 1,
        "{tag}: the unseen flag was set more than once"
    );
    assert!(rig.status().output_unseen(), "{tag}: no unseen flag");
}

fn check(name: &str, program: &Path, args: &[String], env: &[(String, String)], proj: &Path) {
    for marks in [true, false] {
        let rig = Rig::new(program, args, env.to_vec(), marks);
        cases(name, rig, proj, marks);
    }
}

#[test]
fn sidebar_pty_real() {
    // zsh: an empty startup (no global rc files) plus the shipped script.
    if let Some(zsh) = find("zsh") {
        let tmp = temp_dir("zsh");
        let dir = tmp.path().to_path_buf();
        let proj = dir.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::write(dir.join(".zshenv"), "setopt no_global_rcs\n").unwrap();
        std::fs::write(
            dir.join(".zshrc"),
            format!(
                "PS1='$ '\nHISTFILE=/dev/null\ncd '{}'\nsource '{}'\n",
                dir.display(),
                script("inkterm.zsh").display()
            ),
        )
        .unwrap();
        let env = vec![("ZDOTDIR".to_owned(), dir.to_string_lossy().into_owned())];
        check("zsh", &zsh, &["-i".to_owned()], &env, &proj);
    } else {
        eprintln!("sidebar_pty_real: skipped zsh (not installed)");
    }

    // /bin/bash 3.2 (DEBUG-trap path).
    let bash32 = Path::new("/bin/bash");
    if bash32.exists() {
        bash_case("/bin/bash", bash32);
    } else {
        eprintln!("sidebar_pty_real: skipped /bin/bash (not installed)");
    }

    // Homebrew bash >= 4.4 (PS0 path).
    match homebrew_bash() {
        Some(b) => bash_case("homebrew bash", &b),
        None => eprintln!("sidebar_pty_real: skipped Homebrew bash >= 4.4 (not installed)"),
    }

    // fish.
    if let Some(fish) = find("fish").filter(|p| !p.starts_with("/bin")) {
        let tmp = temp_dir("fish");
        let dir = tmp.path().to_path_buf();
        let proj = dir.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let cfg = dir.join("fish");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(
            cfg.join("config.fish"),
            format!(
                "function fish_prompt; printf '$ '; end\ncd '{}'\nsource '{}'\n",
                dir.display(),
                script("inkterm.fish").display()
            ),
        )
        .unwrap();
        let env = vec![(
            "XDG_CONFIG_HOME".to_owned(),
            dir.to_string_lossy().into_owned(),
        )];
        check("fish", &fish, &["-i".to_owned()], &env, &proj);
    } else {
        eprintln!("sidebar_pty_real: skipped fish (not installed)");
    }
}

fn bash_case(name: &str, bash: &Path) {
    let tmp = temp_dir("bash");
    let dir = tmp.path().to_path_buf();
    let proj = dir.join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    let rc = dir.join("rc");
    std::fs::write(
        &rc,
        format!(
            "PS1='\\$ '\nHISTFILE=/dev/null\ncd '{}'\nsource '{}'\n",
            dir.display(),
            script("inkterm.bash").display()
        ),
    )
    .unwrap();
    let args = [
        "--noprofile".to_owned(),
        "--rcfile".to_owned(),
        rc.to_string_lossy().into_owned(),
        "-i".to_owned(),
    ];
    check(name, bash, &args, &[], &proj);
}

/// A Homebrew bash of version 4.4 or newer, if one is installed.
fn homebrew_bash() -> Option<PathBuf> {
    ["/opt/homebrew/bin/bash", "/usr/local/bin/bash"]
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .find(|p| {
            std::process::Command::new(p)
                .args(["-c", "(( BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4) ))"])
                .status()
                .is_ok_and(|s| s.success())
        })
}
