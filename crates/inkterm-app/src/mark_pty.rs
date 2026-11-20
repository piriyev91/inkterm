//! T-MARK `mark_pty_real` (FR-MARK-1, -2): a real PTY through the real engine and the real
//! [`crate::mark::MarkDriver`] on a fake clock (no window). The shipped integration scripts
//! drive zsh and `/bin/bash` (the 3.2 DEBUG-trap path); Homebrew bash >= 4.4 (the `PS0` path)
//! and fish run only when installed and are reported as skipped otherwise.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::mark::{Gate, MarkDriver, MarkKind, Started};
use inkterm_term::{PromptMarkKind, PtyOptions, TermEvent, TermSize, Terminal, TerminalConfig};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const GATE: Gate = Gate {
    cfg: true,
    plain: false,
    visible: true,
    search: false,
    band_ok: true,
};

/// One line typed into the shell.
enum Input {
    /// Typed at the next prompt; its result is what the case checks.
    Cmd(&'static str),
    /// Typed to a program the previous line started (no prompt in between).
    Inner(&'static str),
}

fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/shell-integration")
        .join(name)
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("inkterm-mark-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Types `inputs` into the shell and returns, per `Cmd` input, what the mark driver did for the
/// qualifying `D`s that arrived before the next prompt: the shown kind, or `None`.
fn run(
    program: &Path,
    args: &[String],
    env: Vec<(String, String)>,
    inputs: &[Input],
) -> Vec<Option<MarkKind>> {
    let mut env = env;
    env.push(("TERM_PROGRAM".into(), "Inkterm".into()));
    let mut command = vec![program.to_string_lossy().into_owned()];
    command.extend(args.iter().cloned());
    let options = PtyOptions {
        command: Some(command),
        env,
        pane_id: 9,
        ..PtyOptions::default()
    };
    let t = Terminal::spawn(
        TermSize::new(30, 100),
        TerminalConfig::default(),
        &options,
        || {},
    )
    .expect("spawn");

    let mut driver = MarkDriver::default();
    // The fake clock: one second per OSC 133 `D`, so no debounce ever applies.
    let mut clock = 0.0_f64;
    let mut prompts = 0_usize;
    let mut results: Vec<Option<MarkKind>> = Vec::new();
    let mut cmd_idx: Option<usize> = None;
    let start = Instant::now();
    let mut sent = 0;
    let mut typed = 0_usize;
    let mut exit_sent = false;
    loop {
        for ev in t.take_events() {
            match ev {
                TermEvent::PromptMark(m) if m.kind == PromptMarkKind::CommandStart => prompts += 1,
                TermEvent::CommandFinished { status, ran, .. } => {
                    clock += 1.0;
                    let what = driver.finished(clock, status, ran, GATE, false);
                    if what == Started::Pop
                        && let Some(i) = cmd_idx
                    {
                        let kind = driver.state(clock).map(|s| s.0);
                        results[i] = kind;
                    }
                    // The timeline of the mark runs to its end before the next command.
                    driver.end_now();
                }
                TermEvent::ChildExit(_) => return results,
                _ => {}
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "timeout in {program:?}"
        );
        // The first prompt gives `prompts == 1`; each typed command waits for its prompt.
        if sent < inputs.len() {
            match &inputs[sent] {
                Input::Cmd(line) if prompts > typed => {
                    typed += 1;
                    cmd_idx = Some(results.len());
                    results.push(None);
                    t.write_input(format!("{line}\n").as_bytes()).unwrap();
                    sent += 1;
                }
                Input::Inner(line) => {
                    std::thread::sleep(Duration::from_millis(400));
                    t.write_input(format!("{line}\n").as_bytes()).unwrap();
                    sent += 1;
                }
                Input::Cmd(_) => {}
            }
        } else if !exit_sent && prompts > typed {
            exit_sent = true;
            cmd_idx = None;
            t.write_input(b"exit\n").unwrap();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `true` -> OK, `false` -> X, Ctrl+C status -> none, an empty Enter -> none, `exit 3` in a
/// nested `sh` -> X; and the shell's own `exit` shows nothing the case could miss.
fn cases() -> (Vec<Input>, Vec<Option<MarkKind>>) {
    (
        vec![
            Input::Cmd("true"),
            Input::Cmd("false"),
            Input::Cmd("sh -c 'kill -INT $$'"),
            Input::Cmd(""),
            Input::Cmd("sh"),
            Input::Inner("exit 3"),
        ],
        vec![
            Some(MarkKind::Ok),
            Some(MarkKind::Fail),
            None,
            None,
            Some(MarkKind::Fail),
        ],
    )
}

fn check(name: &str, program: &Path, args: &[String], env: Vec<(String, String)>) {
    let (inputs, want) = cases();
    let got = run(program, args, env, &inputs);
    assert_eq!(got, want, "{name}");
}

fn find(name: &str) -> Option<PathBuf> {
    ["/bin", "/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"]
        .iter()
        .map(|d| Path::new(d).join(name))
        .find(|p| p.exists())
}

#[test]
fn mark_pty_real() {
    // zsh: an empty startup (no global rc files, as `-f`) plus the shipped script.
    if let Some(zsh) = find("zsh") {
        let dir = temp_dir("zsh");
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
        check("zsh", &zsh, &["-i".to_owned()], env);
        let _ = std::fs::remove_dir_all(&dir);
    } else {
        eprintln!("mark_pty_real: skipped zsh (not installed)");
    }

    // /bin/bash 3.2 (DEBUG-trap path): no rc file but one that sources the shipped script.
    let bash32 = Path::new("/bin/bash");
    if bash32.exists() {
        bash_case("/bin/bash", bash32);
    } else {
        eprintln!("mark_pty_real: skipped /bin/bash (not installed)");
    }

    // Homebrew bash >= 4.4 (PS0 path).
    match homebrew_bash() {
        Some(b) => bash_case("homebrew bash", &b),
        None => eprintln!("mark_pty_real: skipped Homebrew bash >= 4.4 (not installed)"),
    }

    // fish.
    if let Some(fish) = find("fish").filter(|p| !p.starts_with("/bin")) {
        let dir = temp_dir("fish");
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
        check("fish", &fish, &["-i".to_owned()], env);
        let _ = std::fs::remove_dir_all(&dir);
    } else {
        eprintln!("mark_pty_real: skipped fish (not installed)");
    }
}

fn bash_case(name: &str, bash: &Path) {
    let dir = temp_dir("bash");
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
    check(name, bash, &args, Vec::new());
    let _ = std::fs::remove_dir_all(&dir);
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
