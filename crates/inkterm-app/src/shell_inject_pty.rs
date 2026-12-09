//! `shell_inject_pty` (`shell_integration.inject`): the shipped zsh and bash injection
//! through a real PTY and the real engine, with no hand-fed OSC. The user's startup files are
//! temporary and carry no Inkterm line; the shell gets the variables the app gives it.
//!
//! The injection folder is a read-only copy of the shipped files (no write bit anywhere). zsh
//! must never write into it: each test checks that nothing under it was created or changed and
//! that zsh printed no permission error. The user's `HISTFILE` must resolve to the user's own
//! folder, so each test prints `$HISTFILE` from the running shell.
//!
//! A profile command (`/bin/zsh -l -i` with a temporary `HOME`) runs a real login interactive
//! zsh, so the system `/etc/zshrc` (which sets `HISTFILE` from `ZDOTDIR`) really runs. The
//! default command (`login(1)`) needs a custom `ZDOTDIR`: `login(1)` resets `HOME` for the
//! shell, and the real home's rc files must never be read. The tests need `ZDOTDIR` unset in
//! the test environment (run them with `env -i`); they skip with a message otherwise.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use inkterm_term::{
    PromptMarkKind, PtyOptions, ShellInjection, TermEvent, TermSize, Terminal, TerminalConfig,
};
use std::fmt::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// The files of the shipped injection folder the tests need (`zsh/` holds only `.zshenv`).
const SHIPPED: [&str; 6] = [
    "inkterm.zsh",
    "inkterm.bash",
    "zsh/.zshenv",
    "bash/bashrc",
    "vim/vimrc",
    "vim/colors/inkterm.vim",
];

fn shipped_scripts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/shell-integration")
}

fn temp_dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("inkterm-si-{tag}-"))
        .tempdir()
        .unwrap()
}

/// Sets or clears the write bits of `path` and, for a folder, everything under it.
fn set_writable(path: &Path, writable: bool) {
    let meta = std::fs::symlink_metadata(path).unwrap();
    let mode = meta.permissions().mode();
    let mode = if writable {
        mode | if meta.is_dir() { 0o700 } else { 0o600 }
    } else {
        mode & !0o222
    };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    if meta.is_dir() {
        for entry in std::fs::read_dir(path).unwrap() {
            set_writable(&entry.unwrap().path(), writable);
        }
    }
}

/// A temporary copy of the shipped injection files with no write bit anywhere. Its write bits
/// come back on drop, so the temporary folder can be removed.
struct ReadOnlyScripts {
    dir: tempfile::TempDir,
}

impl ReadOnlyScripts {
    fn new() -> Self {
        let dir = temp_dir("ro");
        for file in SHIPPED {
            let to = dir.path().join(file);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(shipped_scripts().join(file), &to).unwrap();
        }
        set_writable(dir.path(), false);
        Self { dir }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }
}

impl Drop for ReadOnlyScripts {
    fn drop(&mut self) {
        set_writable(self.dir.path(), true);
    }
}

/// One entry under a folder: its path, whether it is a folder, its mode and its modification time.
type Entry = (PathBuf, bool, u32, Option<SystemTime>);

/// Every entry under `root`, sorted, so two snapshots compare equal only when nothing changed.
fn snapshot(root: &Path) -> Vec<Entry> {
    fn walk(root: &Path, path: &Path, out: &mut Vec<Entry>) {
        let meta = std::fs::metadata(path).unwrap();
        out.push((
            path.strip_prefix(root).unwrap().to_path_buf(),
            meta.is_dir(),
            meta.permissions().mode(),
            meta.modified().ok(),
        ));
        if meta.is_dir() {
            for entry in std::fs::read_dir(path).unwrap() {
                walk(root, &entry.unwrap().path(), out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

/// What the run showed: the exit status of each command's `D` mark, the number of prompt starts
/// (`A`) and input starts (`B`) seen in total, and the screen text at the end.
#[derive(Debug, Default)]
struct Run {
    statuses: Vec<Option<i32>>,
    prompt_starts: usize,
    input_starts: usize,
    exited: bool,
    screen: String,
}

/// Types `lines` one per prompt (a new prompt is a new `A`), then `exit`, and collects the marks
/// until the child exits. Gives up after `limit` (a shell with no marks never gets a prompt) and
/// then ends the shell.
fn run(options: &PtyOptions, lines: &[String], limit: Duration) -> Run {
    let t = Terminal::spawn(
        TermSize::new(30, 100),
        TerminalConfig::default(),
        options,
        || {},
    )
    .expect("spawn");
    let start = Instant::now();
    let mut run = Run::default();
    let mut typed = 0_usize;
    loop {
        for ev in t.take_events() {
            match ev {
                TermEvent::PromptMark(m) if m.kind == PromptMarkKind::PromptStart => {
                    run.prompt_starts += 1;
                }
                TermEvent::PromptMark(m) if m.kind == PromptMarkKind::CommandStart => {
                    run.input_starts += 1;
                }
                TermEvent::CommandFinished { status, .. } => run.statuses.push(status),
                TermEvent::ChildExit(_) => {
                    run.exited = true;
                    return finish(run, &t);
                }
                _ => {}
            }
        }
        if start.elapsed() > limit {
            // Stop the shell before the temporary folders go away.
            t.write_input(b"exit\n").unwrap();
            let end = Instant::now();
            while end.elapsed() < Duration::from_secs(10) {
                for ev in t.take_events() {
                    match ev {
                        TermEvent::CommandFinished { status, .. } => run.statuses.push(status),
                        TermEvent::ChildExit(_) => {
                            run.exited = true;
                            return finish(run, &t);
                        }
                        _ => {}
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            return finish(run, &t);
        }
        // One prompt per line: type the next line, or `exit` after the last one.
        if run.prompt_starts > typed {
            typed = run.prompt_starts;
            match lines.get(typed - 1) {
                Some(line) => t.write_input(format!("{line}\n").as_bytes()).unwrap(),
                None => t.write_input(b"exit\n").unwrap(),
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Adds the screen text to the run.
fn finish(mut run: Run, t: &Terminal) -> Run {
    run.screen = t
        .buffer_rows()
        .into_iter()
        .map(|(text, _)| text)
        .collect::<Vec<_>>()
        .join("\n");
    run
}

/// The lines typed at the prompts: `true`, `false`, the shell's `HISTFILE` written to `out`, and
/// the user's function and alias (both touch a file in the user's folder).
fn lines(out: &Path) -> Vec<String> {
    vec![
        "true".to_owned(),
        "false".to_owned(),
        format!("print -r -- \"$HISTFILE\" > '{}'", out.display()),
        "inkterm_probe".to_owned(),
        "probe_alias".to_owned(),
    ]
}

/// The status of each line of [`lines`].
const STATUSES: [Option<i32>; 5] = [Some(0), Some(1), Some(0), Some(0), Some(0)];

/// Prompts: one per line, and the one before `exit`.
const PROMPTS: usize = 6;

/// A login zsh through the default command (`login(1)`) with the user's `ZDOTDIR` in `zdotdir`.
fn login_zsh(scripts: &ReadOnlyScripts, zdotdir: &Path) -> PtyOptions {
    PtyOptions {
        command: None,
        inject: Some(ShellInjection {
            scripts: scripts.path(),
            zdotdir: Some(zdotdir.to_string_lossy().into_owned()),
        }),
        pane_id: 11,
        ..PtyOptions::default()
    }
}

/// A login interactive zsh (`zsh -l -i`) with a temporary `HOME` and, when given, the user's
/// `ZDOTDIR` (the app's own, as the injection reads it). `/etc/zshrc` runs as it does for a user.
fn profile_zsh(scripts: &ReadOnlyScripts, home: &Path, zdotdir: Option<&Path>) -> PtyOptions {
    PtyOptions {
        command: Some(vec!["/bin/zsh".into(), "-l".into(), "-i".into()]),
        env: vec![("HOME".into(), home.to_string_lossy().into_owned())],
        inject: Some(ShellInjection {
            scripts: scripts.path(),
            zdotdir: zdotdir.map(|z| z.to_string_lossy().into_owned()),
        }),
        pane_id: 12,
        ..PtyOptions::default()
    }
}

/// A profile command (`-e`) with a temporary `HOME` and no `ZDOTDIR`, with or without injection.
fn profile_command(home: &Path, command: &[&str], scripts: Option<&ReadOnlyScripts>) -> PtyOptions {
    PtyOptions {
        command: Some(command.iter().map(|c| (*c).to_owned()).collect()),
        env: vec![("HOME".into(), home.to_string_lossy().into_owned())],
        inject: scripts.map(|s| ShellInjection {
            scripts: s.path(),
            zdotdir: None,
        }),
        pane_id: 13,
        ..PtyOptions::default()
    }
}

/// The user's `.zshrc`: a prompt theme that rebuilds `PS1` on every prompt, an alias and a
/// function that touch files, and (when `manual`) the line a user adds by hand.
fn user_zshrc(dir: &Path, scripts: &ReadOnlyScripts, manual: bool) -> String {
    let mut rc = format!(
        "precmd() {{ PS1='theme> ' }}\n\
         alias probe_alias='touch \"{d}/alias\"'\n\
         inkterm_probe() {{ touch \"{d}/function\"; }}\n",
        d = dir.display()
    );
    if manual {
        writeln!(rc, "source '{}/inkterm.zsh'", scripts.path().display()).unwrap();
    }
    rc
}

/// An oh-my-zsh style `.zshrc`: the shell options a user sets (history is not set by a variable
/// here, so `HISTFILE` comes from the shell's own default), `compinit` (it writes `.zcompdump`
/// in `ZDOTDIR`; `-u` skips the insecure-folder prompt, which would wait for a key), a theme that
/// rebuilds `PS1` in `precmd`, a `precmd` hook added with `add-zsh-hook`, and the user's
/// function and alias.
fn omz_zshrc(dir: &Path) -> String {
    format!(
        "setopt SHARE_HISTORY HIST_IGNORE_DUPS\n\
         autoload -Uz compinit && compinit -u\n\
         autoload -Uz add-zsh-hook\n\
         precmd() {{ PS1='omz> ' }}\n\
         _omz_extra() {{ :; }}\n\
         add-zsh-hook precmd _omz_extra\n\
         alias probe_alias='touch \"{d}/alias\"'\n\
         inkterm_probe() {{ touch \"{d}/function\"; }}\n",
        d = dir.display()
    )
}

/// Checks a run of [`lines`] against what the shell must do: the marks, one `A` and one `B` per
/// prompt, no permission error on screen, the shipped folder unchanged, and `HISTFILE` in the
/// user's folder.
fn assert_run(
    run: &Run,
    scripts: &ReadOnlyScripts,
    before: &[Entry],
    histfile_out: &Path,
    expected_histfile: &Path,
) {
    assert!(run.exited, "{run:?}");
    assert_eq!(run.statuses, STATUSES, "{run:?}");
    assert_eq!(run.prompt_starts, PROMPTS, "{run:?}");
    assert_eq!(run.input_starts, PROMPTS, "one B per prompt: {run:?}");
    let screen = run.screen.to_lowercase();
    assert!(
        !screen.contains("permission denied") && !screen.contains("read-only file system"),
        "zsh printed a permission error:\n{}",
        run.screen
    );
    assert_eq!(
        snapshot(&scripts.path()),
        before,
        "the shipped injection folder was changed"
    );
    let histfile = std::fs::read_to_string(histfile_out).unwrap();
    assert_eq!(
        histfile.trim_end(),
        expected_histfile.display().to_string(),
        "HISTFILE is not in the user's folder"
    );
}

/// False when the test environment sets `ZDOTDIR`: the unset case cannot be tested then.
fn zdotdir_unset_in_test_env() -> bool {
    if std::env::var_os("ZDOTDIR").is_some() {
        eprintln!("skipped: ZDOTDIR is set in the test environment (run with env -i)");
        return false;
    }
    true
}

#[test]
fn login_zsh_with_a_custom_zdotdir_reports_the_marks() {
    let login = inkterm_term::login_shell_program();
    if !login.ends_with("/zsh") {
        eprintln!("skipped: the login shell is {login}, not zsh");
        return;
    }
    let scripts = ReadOnlyScripts::new();
    let zdot = temp_dir("zdot");
    std::fs::write(
        zdot.path().join(".zshrc"),
        user_zshrc(zdot.path(), &scripts, false),
    )
    .unwrap();
    let before = snapshot(&scripts.path());
    let out = zdot.path().join("histfile.txt");
    let run = run(
        &login_zsh(&scripts, zdot.path()),
        &lines(&out),
        Duration::from_secs(40),
    );
    assert_run(
        &run,
        &scripts,
        &before,
        &out,
        &zdot.path().join(".zsh_history"),
    );
    // The user's own function and alias are loaded (and run inside the shell).
    assert!(zdot.path().join("function").is_file());
    assert!(zdot.path().join("alias").is_file());
}

/// The environment a command of the shell gets: the injection variables are gone once the
/// startup files are done, and the user's `ZDOTDIR` is back (or unset).
#[test]
fn the_user_environment_is_restored_after_startup() {
    if !inkterm_term::login_shell_program().ends_with("/zsh") {
        return;
    }
    let scripts = ReadOnlyScripts::new();
    let zdot = temp_dir("env");
    std::fs::write(
        zdot.path().join(".zshrc"),
        user_zshrc(zdot.path(), &scripts, false),
    )
    .unwrap();
    let dump = zdot.path().join("env.txt");
    let line = format!("/usr/bin/env > '{}'", dump.display());
    let run = run(
        &login_zsh(&scripts, zdot.path()),
        &[line],
        Duration::from_secs(40),
    );
    assert_eq!(run.statuses, [Some(0)], "{run:?}");
    let env = std::fs::read_to_string(&dump).unwrap();
    assert!(
        env.lines()
            .any(|l| l == format!("ZDOTDIR={}", zdot.path().display())),
        "the user's ZDOTDIR is not restored:\n{env}"
    );
    assert!(
        env.lines().any(|l| l == "INKTERM_SHELL_INTEGRATION=1"),
        "{env}"
    );
    assert!(!env.contains("INKTERM_ORIG_ZDOTDIR"), "{env}");
    assert!(!env.contains("INKTERM_SHELL_INTEGRATION_DIR"), "{env}");
    assert!(
        !env.contains("shell-integration"),
        "no injection folder left:\n{env}"
    );
    assert!(
        !scripts.path().join("zsh/.zsh_history").exists(),
        "a history file was written into the injection folder"
    );
}

#[test]
fn zsh_with_no_zdotdir_keeps_history_and_rc_in_home() {
    if !zdotdir_unset_in_test_env() {
        return;
    }
    let scripts = ReadOnlyScripts::new();
    let home = temp_dir("home");
    std::fs::write(
        home.path().join(".zshrc"),
        user_zshrc(home.path(), &scripts, false),
    )
    .unwrap();
    let before = snapshot(&scripts.path());
    let out = home.path().join("histfile.txt");
    let run = run(
        &profile_zsh(&scripts, home.path(), None),
        &lines(&out),
        Duration::from_secs(30),
    );
    assert_run(
        &run,
        &scripts,
        &before,
        &out,
        &home.path().join(".zsh_history"),
    );
    assert!(home.path().join("function").is_file());
    assert!(home.path().join("alias").is_file());
}

#[test]
fn zsh_with_a_custom_zdotdir_keeps_history_in_zdotdir() {
    let scripts = ReadOnlyScripts::new();
    let home = temp_dir("home");
    let zdot = temp_dir("zdot");
    std::fs::write(
        zdot.path().join(".zshrc"),
        user_zshrc(zdot.path(), &scripts, false),
    )
    .unwrap();
    let before = snapshot(&scripts.path());
    let out = zdot.path().join("histfile.txt");
    let run = run(
        &profile_zsh(&scripts, home.path(), Some(zdot.path())),
        &lines(&out),
        Duration::from_secs(30),
    );
    assert_run(
        &run,
        &scripts,
        &before,
        &out,
        &zdot.path().join(".zsh_history"),
    );
    assert!(zdot.path().join("function").is_file());
    assert!(!home.path().join(".zsh_history").exists());
}

#[test]
fn oh_my_zsh_style_rc_keeps_history_and_dump_in_zdotdir() {
    let scripts = ReadOnlyScripts::new();
    let home = temp_dir("home");
    let zdot = temp_dir("omz");
    std::fs::write(zdot.path().join(".zshrc"), omz_zshrc(zdot.path())).unwrap();
    let before = snapshot(&scripts.path());
    let out = zdot.path().join("histfile.txt");
    let run = run(
        &profile_zsh(&scripts, home.path(), Some(zdot.path())),
        &lines(&out),
        Duration::from_secs(40),
    );
    assert_run(
        &run,
        &scripts,
        &before,
        &out,
        &zdot.path().join(".zsh_history"),
    );
    assert!(zdot.path().join("function").is_file());
    assert!(zdot.path().join("alias").is_file());
    assert!(
        zdot.path().join(".zcompdump").is_file(),
        "compinit did not write its dump into the user's ZDOTDIR"
    );
}

#[test]
fn a_manual_source_line_adds_no_second_set_of_markers() {
    let login = inkterm_term::login_shell_program();
    if !login.ends_with("/zsh") {
        eprintln!("skipped: the login shell is {login}, not zsh");
        return;
    }
    let scripts = ReadOnlyScripts::new();
    let zdot = temp_dir("manual");
    std::fs::write(
        zdot.path().join(".zshrc"),
        user_zshrc(zdot.path(), &scripts, true),
    )
    .unwrap();
    let before = snapshot(&scripts.path());
    let out = zdot.path().join("histfile.txt");
    let run = run(
        &login_zsh(&scripts, zdot.path()),
        &lines(&out),
        Duration::from_secs(40),
    );
    assert_run(
        &run,
        &scripts,
        &before,
        &out,
        &zdot.path().join(".zsh_history"),
    );
    assert!(zdot.path().join("function").is_file());
}

/// A zsh started from inside the session (`zsh -c`) gets the user's `ZDOTDIR` back and not the
/// injection folder, so it is not injected again.
#[test]
fn a_nested_zsh_is_not_injected_again() {
    let scripts = ReadOnlyScripts::new();
    let home = temp_dir("home");
    let zdot = temp_dir("nested");
    std::fs::write(
        zdot.path().join(".zshrc"),
        user_zshrc(zdot.path(), &scripts, false),
    )
    .unwrap();
    let out = zdot.path().join("nested.txt");
    let line = format!(
        "/bin/zsh -c 'print -r -- \"[$ZDOTDIR][${{INKTERM_SHELL_INTEGRATION_DIR-}}]\" > {}'",
        out.display()
    );
    let run = run(
        &profile_zsh(&scripts, home.path(), Some(zdot.path())),
        &[line],
        Duration::from_secs(30),
    );
    assert_eq!(run.statuses, [Some(0)], "{run:?}");
    assert_eq!(run.prompt_starts, 2, "{run:?}");
    assert_eq!(
        std::fs::read_to_string(&out).unwrap().trim_end(),
        format!("[{}][]", zdot.path().display())
    );
}

#[test]
fn without_injection_a_zsh_reports_no_marks() {
    let home = temp_dir("plain");
    let scripts = ReadOnlyScripts::new();
    std::fs::write(
        home.path().join(".zshrc"),
        user_zshrc(home.path(), &scripts, false),
    )
    .unwrap();
    let options = profile_command(home.path(), &["/bin/zsh", "-i"], None);
    let run = run(&options, &["true".to_owned()], Duration::from_secs(5));
    assert!(run.statuses.is_empty(), "{run:?}");
    assert_eq!(run.prompt_starts, 0, "{run:?}");
}

#[test]
fn bare_bash_reports_the_marks_through_rcfile() {
    let home = temp_dir("bash");
    let scripts = ReadOnlyScripts::new();
    std::fs::write(
        home.path().join(".bashrc"),
        format!(
            "inkterm_probe() {{ touch \"{}/function\"; }}\n",
            home.path().display()
        ),
    )
    .unwrap();
    let before = snapshot(&scripts.path());
    let options = profile_command(home.path(), &["bash"], Some(&scripts));
    let run = run(
        &options,
        &[
            "true".to_owned(),
            "false".to_owned(),
            "inkterm_probe".to_owned(),
        ],
        Duration::from_secs(30),
    );
    assert_eq!(run.statuses, [Some(0), Some(1), Some(0)], "{run:?}");
    assert!(home.path().join("function").is_file());
    assert_eq!(snapshot(&scripts.path()), before);
}

/// The shipped `zsh/` folder holds only `.zshenv`: zsh reads the other startup files from the
/// user's `ZDOTDIR`, so a file here would never run and could only be written by mistake.
#[test]
fn the_shipped_zsh_folder_holds_only_zshenv() {
    let names: Vec<String> = std::fs::read_dir(shipped_scripts().join("zsh"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [".zshenv"]);
}

/// The options of a shell that gets the vim defaults of the injection (`shell_integration.editor_defaults`),
/// with a temporary `XDG_CONFIG_HOME` so that no vimrc of the real home is looked for.
fn with_editor_defaults(mut options: PtyOptions, xdg: &Path) -> PtyOptions {
    options.editor_defaults = true;
    options
        .env
        .push(("XDG_CONFIG_HOME".into(), xdg.to_string_lossy().into_owned()));
    options
}

/// False when the test environment already sets `VIMINIT`: the unset case cannot be tested then.
fn viminit_unset_in_test_env() -> bool {
    if std::env::var_os("VIMINIT").is_some() {
        eprintln!("skipped: VIMINIT is set in the test environment (run with env -i)");
        return false;
    }
    true
}

/// The `VIMINIT` a new shell exports, as the shell writes it to a file in `dir`.
fn viminit_seen(options: &PtyOptions, dir: &Path) -> String {
    let out = dir.join("viminit.txt");
    let line = format!("printf '%s' \"$VIMINIT\" > '{}'", out.display());
    let run = run(options, &[line], Duration::from_secs(30));
    assert_eq!(run.statuses, [Some(0)], "{run:?}");
    std::fs::read_to_string(&out).unwrap()
}

/// zsh exports `VIMINIT` for the bundled vimrc (in the folder `vim/` of the injection folder).
#[test]
fn zsh_viminit_points_at_the_bundled_vimrc() {
    if !viminit_unset_in_test_env() {
        return;
    }
    let scripts = ReadOnlyScripts::new();
    let home = temp_dir("vim-zsh");
    let xdg = temp_dir("vim-zsh-xdg");
    let options = with_editor_defaults(profile_zsh(&scripts, home.path(), None), xdg.path());
    let viminit = viminit_seen(&options, home.path());
    let expected = scripts.path().canonicalize().unwrap().join("vim/vimrc");
    assert_eq!(
        viminit,
        format!("execute 'source ' . fnameescape('{}')", expected.display())
    );
}

/// bash exports `VIMINIT` for the bundled vimrc too (a bare interactive bash).
#[test]
fn bash_viminit_points_at_the_bundled_vimrc() {
    if !viminit_unset_in_test_env() {
        return;
    }
    let scripts = ReadOnlyScripts::new();
    let home = temp_dir("vim-bash");
    let xdg = temp_dir("vim-bash-xdg");
    let options = with_editor_defaults(
        profile_command(home.path(), &["bash"], Some(&scripts)),
        xdg.path(),
    );
    let viminit = viminit_seen(&options, home.path());
    let expected = scripts.path().canonicalize().unwrap().join("vim/vimrc");
    assert_eq!(
        viminit,
        format!("execute 'source ' . fnameescape('{}')", expected.display())
    );
}

/// With a vimrc of the user (`~/.vimrc`, `~/.vim/vimrc` or the XDG one) or with the option off,
/// no `VIMINIT` is set. The user's own vimrc is then the one vim reads.
#[test]
fn zsh_viminit_stays_unset_for_a_user_vimrc_or_the_option_off() {
    if !viminit_unset_in_test_env() {
        return;
    }
    let scripts = ReadOnlyScripts::new();
    let home = temp_dir("vim-zsh-user");
    let xdg = temp_dir("vim-zsh-user-xdg");
    std::fs::write(home.path().join(".vimrc"), "let g:user_rc = 1\n").unwrap();
    let options = with_editor_defaults(profile_zsh(&scripts, home.path(), None), xdg.path());
    assert_eq!(viminit_seen(&options, home.path()), "");
    std::fs::remove_file(home.path().join(".vimrc")).unwrap();

    std::fs::create_dir_all(xdg.path().join("vim")).unwrap();
    std::fs::write(xdg.path().join("vim/vimrc"), "let g:user_rc = 1\n").unwrap();
    assert_eq!(viminit_seen(&options, home.path()), "");
    std::fs::remove_file(xdg.path().join("vim/vimrc")).unwrap();

    let mut off = options;
    off.editor_defaults = false;
    assert_eq!(viminit_seen(&off, home.path()), "");
}

/// The same for bash: a user vimrc in `~/.vim/vimrc` and the option off set no `VIMINIT`.
#[test]
fn bash_viminit_stays_unset_for_a_user_vimrc_or_the_option_off() {
    if !viminit_unset_in_test_env() {
        return;
    }
    let scripts = ReadOnlyScripts::new();
    let home = temp_dir("vim-bash-user");
    let xdg = temp_dir("vim-bash-user-xdg");
    std::fs::create_dir_all(home.path().join(".vim")).unwrap();
    std::fs::write(home.path().join(".vim/vimrc"), "let g:user_rc = 1\n").unwrap();
    let options = with_editor_defaults(
        profile_command(home.path(), &["bash"], Some(&scripts)),
        xdg.path(),
    );
    assert_eq!(viminit_seen(&options, home.path()), "");
    std::fs::remove_file(home.path().join(".vim/vimrc")).unwrap();

    let mut off = options;
    off.editor_defaults = false;
    assert_eq!(viminit_seen(&off, home.path()), "");
}

/// neovim reads `VIMINIT` too and then skips its own `init.lua` / `init.vim`: with either config
/// present no `VIMINIT` is set (zsh and bash).
#[test]
fn a_neovim_config_leaves_viminit_unset() {
    if !viminit_unset_in_test_env() {
        return;
    }
    let scripts = ReadOnlyScripts::new();
    let home = temp_dir("vim-nvim");
    let xdg = temp_dir("vim-nvim-xdg");
    std::fs::create_dir_all(xdg.path().join("nvim")).unwrap();
    let zsh = with_editor_defaults(profile_zsh(&scripts, home.path(), None), xdg.path());
    let bash = with_editor_defaults(
        profile_command(home.path(), &["bash"], Some(&scripts)),
        xdg.path(),
    );
    for name in ["init.lua", "init.vim"] {
        std::fs::write(xdg.path().join("nvim").join(name), "\n").unwrap();
        assert_eq!(viminit_seen(&zsh, home.path()), "", "zsh with nvim/{name}");
        assert_eq!(
            viminit_seen(&bash, home.path()),
            "",
            "bash with nvim/{name}"
        );
        std::fs::remove_file(xdg.path().join("nvim").join(name)).unwrap();
    }
    // Without a neovim config the bundled vimrc is exported again.
    assert!(viminit_seen(&zsh, home.path()).contains("/vim/vimrc"));
}
