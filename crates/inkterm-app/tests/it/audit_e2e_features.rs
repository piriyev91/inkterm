//! Functional audit, area B (2026-11): user-facing features outside the Settings window, through
//! the real binary.
//!
//! Two kinds of test live here:
//!
//! * Plain tests (no window): the command line (`--help`, usage errors, exit codes, the printed
//!   configuration and action list, `shell-integration`). They run in `just test`.
//! * `#[ignore]`d tests that start the real debug binary HIDDEN (`--bench-hidden`, D133: no
//!   window is ever shown) with a child shell that talks to the terminal (writes a query, reads
//!   the reply from the tty, writes what it saw to `$OUT`). They need a logged-in GUI session
//!   (a hidden window still talks to the window server) and run with `just e2e-audit`.
//!
//! A test named `bug_b_NNN_*` asserts the CORRECT behaviour of a bug that is still open and is
//! `#[ignore = "BUG B-NNN: ..."]`d, so it fails today; `just e2e-audit` skips those with
//! `--skip bug_`. The hidden-window tests named `audit_b_NNN_*` are `#[ignore]`d only for the
//! GUI session and do run in `just e2e-audit`. Run one `bug_b_NNN_*` test with
//! `cargo test --release --features e2e-hooks -p inkterm-app --test audit_e2e_features -- --ignored bug_b_NNN`
//! (or without `--release` / `--features`: no test here needs the hooks).
//!
//! Isolation: every run gets a fresh HOME / XDG_* / TMPDIR under the test's own temp dir and an
//! emptied environment. The app is started with `-e` (never the default login shell, which goes
//! through `login(1)` and would read the real home, see B-017). The IPC lock is never taken in
//! an automation run (`instance::is_automation`), so no socket is created anywhere.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// A sandbox: HOME, XDG_*, TMPDIR and the `$OUT` file the child writes to.
struct Sandbox {
    tmp: tempfile::TempDir,
}

impl Sandbox {
    fn new(tag: &str) -> Self {
        let tmp = tempfile::Builder::new()
            .prefix(&format!("ik-audit-b-{tag}-"))
            .tempdir()
            .unwrap();
        for sub in ["home", "config/inkterm", "state", "cache", "tmp"] {
            std::fs::create_dir_all(tmp.path().join(sub)).unwrap();
        }
        Self { tmp }
    }

    fn path(&self, sub: &str) -> PathBuf {
        self.tmp.path().join(sub)
    }

    fn write_config(&self, toml: &str) {
        std::fs::write(self.path("config/inkterm/inkterm.toml"), toml).unwrap();
    }

    fn log_dir(&self) -> PathBuf {
        self.path("home/Library/Logs/Inkterm")
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.log_dir().join("inkterm.log")).unwrap_or_default()
    }

    /// The common command: emptied environment, sandboxed dirs.
    fn command(&self) -> Command {
        let mut c = Command::new(BIN);
        c.env_clear()
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/opt/homebrew/bin")
            .env("HOME", self.path("home"))
            .env("XDG_CONFIG_HOME", self.path("config"))
            .env("XDG_STATE_HOME", self.path("state"))
            .env("XDG_CACHE_HOME", self.path("cache"))
            .env("TMPDIR", self.path("tmp"))
            .env("INKTERM_TEST_SHELL", "/bin/sh")
            .env("OUT", self.path("out"))
            .env("RUST_BACKTRACE", "1");
        c
    }
}

struct Run {
    code: Option<i32>,
    signal: Option<i32>,
    stderr: String,
    /// What the child wrote to `$OUT`.
    out: String,
}

/// Runs the binary HIDDEN with `args` and a `/bin/sh -c script` child.
fn hidden(sb: &Sandbox, exit_ms: u32, args: &[&str], script: &str) -> Run {
    hidden_env(sb, exit_ms, args, script, &[])
}

fn hidden_env(
    sb: &Sandbox,
    exit_ms: u32,
    args: &[&str],
    script: &str,
    env: &[(&str, &str)],
) -> Run {
    let mut c = sb.command();
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c
        .args(["--bench-hidden", "--exit-after", &exit_ms.to_string()])
        .args(args)
        .args(["-e", "/bin/sh", "-c", script])
        .output()
        .expect("start inkterm");
    Run {
        code: o.status.code(),
        signal: o.status.signal(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        out: std::fs::read_to_string(sb.path("out")).unwrap_or_default(),
    }
}

impl Run {
    fn assert_clean_exit(&self) {
        assert!(
            self.signal.is_none() && self.code == Some(0) && !self.stderr.contains("panicked"),
            "inkterm ended with {:?} (signal {:?})\n{}",
            self.code,
            self.signal,
            self.stderr
        );
    }
}

/// Shell prelude: raw tty and `ask QUERY ENDREGEX`, which sends QUERY and appends what the
/// terminal answered (ESC shown as `<ESC>`) to `$OUT`, one line per query.
const PRELUDE: &str = r#"stty raw -echo
ask() {
  printf "$1"
  perl -e '$SIG{ALRM}=sub{print "<timeout>"; exit}; alarm 3; my $re=shift; my $s="";
    while (sysread(STDIN,my $c,1)) { $s.=$c; last if $s =~ /$re/; }
    $s =~ s/\e/<ESC>/g; $s =~ s/\a/<BEL>/g; print $s' "$2" >> "$OUT"
  echo >> "$OUT"
}
ST='(\e\\|\a)\z'
"#;

fn out_lines(r: &Run) -> Vec<&str> {
    r.out.lines().collect()
}

// ---------------------------------------------------------------------------------------------
// 1. CLI (no window): exit codes, messages, printed text
// ---------------------------------------------------------------------------------------------

fn cli(args: &[&str]) -> (Option<i32>, String, String) {
    let sb = Sandbox::new("cli");
    let o = sb.command().args(args).output().expect("start inkterm");
    (
        o.status.code(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

#[test]
fn cli_help_and_version_exit_zero() {
    let (code, out, err) = cli(&["--help"]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(out.starts_with("usage: inkterm"), "{out}");
    let (code, out, _) = cli(&["-h"]);
    assert_eq!(code, Some(0));
    assert!(out.contains("--print-default-config"));
    let (code, out, _) = cli(&["--version"]);
    assert_eq!(code, Some(0));
    assert_eq!(out.trim(), format!("inkterm {}", env!("CARGO_PKG_VERSION")));
    assert_eq!(cli(&["-V"]).1.trim(), out.trim());
}

#[test]
fn cli_every_documented_flag_appears_in_the_help_text() {
    let (_, help, _) = cli(&["--help"]);
    for flag in [
        "--config",
        "--profile",
        "--working-directory",
        "--print-default-config",
        "--list-actions",
        "shell-integration",
        "--font",
        "--font-size",
        "--font-file",
        "--font-weight",
        "--font-embolden",
        "--cols",
        "--rows",
        "--hold",
        "--close",
        "--bench-cat",
        "--shot-after",
        "--exit-after",
        "--select",
        "--render-occluded",
        "--bench-hidden",
        "--look-preset",
        "--theme",
        "--scheme",
        "--follow-system",
        "--plain",
        "--ink-style",
        "--colors",
        "--cursor-skin",
        "--copy-on-select",
        "--bell-audio",
        "--cursor-blink",
        "--cursor-blink-timeout",
        "--lamp",
        "--lamp-model",
        "--lamp-gates",
        "--lamp-floor",
        "--desk-margin",
        "--lamp-follow-ms",
        "--lamp-candidate",
        "--lamp-soft",
        "--lamp-half-angle",
        "--lamp-set",
        "--no-flicker",
        "--vignette",
        "--emissive-y",
        "--reduce-motion",
        "--increase-contrast",
        "--focus",
    ] {
        assert!(help.contains(flag), "{flag} missing from --help");
    }
}

#[test]
fn cli_bad_values_and_unknown_flags_exit_two_with_a_message() {
    for (args, needle) in [
        (&["--nope"][..], "unknown argument"),
        (&["--theme", "dark"], "--theme: unknown value"),
        (&["--scheme"], "--scheme needs a value"),
        (&["--scheme", "dark"], "--scheme: unknown value"),
        (&["--cols", "x"], "--cols: not a valid number"),
        (&["--rows", "-1"], "--rows: not a valid number"),
        (
            &["--font-size", "3"],
            "--font-size must be between 4 and 96",
        ),
        (
            &["--font-size", "97"],
            "--font-size must be between 4 and 96",
        ),
        (
            &["--font-size", "nan"],
            "--font-size must be between 4 and 96",
        ),
        (&["--vignette", "2"], "--vignette must be between 0 and 1"),
        (&["--emissive-y", "0.1"], "--emissive-y must be between"),
        (
            &["--desk-margin", "41"],
            "--desk-margin must be between 0 and 40",
        ),
        (
            &["--lamp-follow-ms", "401"],
            "--lamp-follow-ms must be between",
        ),
        (
            &["--lamp-floor", "1.5"],
            "--lamp-floor must be between 0 and 1",
        ),
        (
            &["--lamp-half-angle", "19"],
            "--lamp-half-angle must be between",
        ),
        (&["--lamp-set", "nope=1"], "unknown lamp parameter"),
        (&["--lamp-set", "drop=abc"], "not a valid number"),
        (&["--lamp-set", "drop"], "expected NAME=VALUE"),
        (&["--select", "1-2"], "--select: expected R1,C1-R2,C2"),
        (
            &["--shot-after", "100"],
            "--shot-after needs MS and a PNG path",
        ),
        (&["--exit-after", "abc"], "--exit-after: not a valid number"),
        (&["--focus", "maybe"], "--focus: unknown value"),
        (&["-e"], "-e needs a command"),
        (&["--bench-hidden"], "--bench-hidden needs --exit-after"),
        (
            &["--bench-hidden", "--exit-after", "600001"],
            "at most 600000 ms",
        ),
        (&["--bench-cat", "/x", "-e", "ls"], "exclusive"),
        (&["--config", "/nonexistent/inkterm.toml"], "no such file"),
        (&["--profile", "nope"], "no profile named"),
        (&["--look-preset", "x"], "--look-preset: unknown value"),
        (&["shell-integration"], "needs a shell"),
        (&["shell-integration", "nu"], "unknown shell"),
        (
            &["shell-integration", "zsh", "extra"],
            "unexpected argument",
        ),
    ] {
        let (code, out, err) = cli(args);
        assert_eq!(code, Some(2), "{args:?}: stdout {out:?} stderr {err:?}");
        assert!(err.contains(needle), "{args:?}: {err:?} lacks {needle:?}");
        assert!(out.is_empty(), "{args:?}: nothing on stdout, got {out:?}");
    }
}

#[test]
fn cli_print_default_config_is_valid_and_lists_no_error() {
    let (code, out, err) = cli(&["--print-default-config"]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    let errors: Vec<String> = match inkterm_config::parse(&out, None) {
        Ok(loaded) => loaded
            .warnings
            .iter()
            .map(|d| format!("warning: {}", d.message))
            .collect(),
        Err(diags) => diags.iter().map(|d| d.message.clone()).collect(),
    };
    assert!(
        errors.is_empty(),
        "the default config has errors: {errors:?}"
    );
}

#[test]
fn cli_list_actions_matches_the_default_binding_table() {
    let (code, out, _) = cli(&["--list-actions"]);
    assert_eq!(code, Some(0));
    for (chord, action) in inkterm_config::keys::default_bindings() {
        let line = out
            .lines()
            .find(|l| l.starts_with(action.name()))
            .unwrap_or_else(|| panic!("{} not listed", action.name()));
        assert!(
            line.contains(chord),
            "{} lacks {chord}: {line}",
            action.name()
        );
    }
    assert!(
        out.contains("Fixed shortcuts"),
        "fixed chords are listed too"
    );
}

#[test]
fn cli_shell_integration_prints_one_source_line_for_each_shell() {
    for shell in ["zsh", "bash", "fish"] {
        let (code, out, err) = cli(&["shell-integration", shell]);
        assert_eq!((code, err.as_str()), (Some(0), ""), "{shell}");
        assert_eq!(out.lines().count(), 1, "{out}");
        let path = out
            .trim()
            .strip_prefix("source '")
            .and_then(|r| r.strip_suffix('\''))
            .unwrap_or_else(|| panic!("not a quoted source line: {out}"));
        assert!(path.ends_with(&format!("inkterm.{shell}")), "{path}");
        assert!(Path::new(path).is_file(), "{path}");
    }
}

// ---------------------------------------------------------------------------------------------
// 2. Real path, hidden window (needs a GUI session)
// ---------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn pty_environment_and_size_of_the_child() {
    // FR-PTY-2 (environment), FR-PTY-3 (size).
    let sb = Sandbox::new("env");
    let script = r#"{ echo "TERM=$TERM"; echo "COLORTERM=$COLORTERM"; echo "TERM_PROGRAM=$TERM_PROGRAM";
 echo "TERM_PROGRAM_VERSION=$TERM_PROGRAM_VERSION"; echo "PANE=$INKTERM_PANE_ID"; echo "LANG=$LANG";
 echo "SIZE=$(stty size)"; } > "$OUT""#;
    let r = hidden(&sb, 2500, &[], script);
    r.assert_clean_exit();
    for want in [
        "TERM=xterm-256color",
        "COLORTERM=truecolor",
        "TERM_PROGRAM=Inkterm",
    ] {
        assert!(r.out.contains(want), "{want} missing:\n{}", r.out);
    }
    assert!(
        r.out.contains(&format!(
            "TERM_PROGRAM_VERSION={}",
            env!("CARGO_PKG_VERSION")
        )),
        "{}",
        r.out
    );
    assert!(r.out.contains("PANE=1"), "{}", r.out);
    assert!(
        r.out.contains("LANG=en_US.UTF-8"),
        "LANG set to a UTF-8 locale: {}",
        r.out
    );
    assert!(
        r.out.contains("SIZE=30 100"),
        "default grid 100x30: {}",
        r.out
    );
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn cols_and_rows_flags_win_over_the_file_and_the_file_over_the_default() {
    // FR-CFG-5 / SPEC 7: command-line flags override the file; [window] columns / rows apply.
    let toml = "[window]\ncolumns = 90\nrows = 25\n";
    let size = |flags: &[&str], file: Option<&str>| {
        let sb = Sandbox::new("size");
        if let Some(f) = file {
            sb.write_config(f);
        }
        let r = hidden(&sb, 2500, flags, r#"stty size > "$OUT""#);
        r.assert_clean_exit();
        r.out.trim().to_owned()
    };
    assert_eq!(size(&["--cols", "70", "--rows", "20"], None), "20 70");
    assert_eq!(size(&[], Some(toml)), "25 90");
    assert_eq!(
        size(&["--cols", "70"], Some(toml)),
        "25 70",
        "flag wins per key"
    );
    assert_eq!(size(&["--rows", "12"], Some(toml)), "12 90");
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn working_directory_flag_sets_the_child_cwd_and_a_missing_one_falls_back_to_home() {
    let sb = Sandbox::new("cwd");
    let dir = sb.path("work dir");
    std::fs::create_dir_all(&dir).unwrap();
    let want = std::fs::canonicalize(&dir).unwrap();
    let r = hidden(
        &sb,
        2500,
        &["--working-directory", dir.to_str().unwrap()],
        r#"pwd -P > "$OUT""#,
    );
    r.assert_clean_exit();
    assert_eq!(r.out.trim(), want.to_str().unwrap());
    // A directory that does not exist: the pane starts in the home folder (and logs a warning).
    let sb = Sandbox::new("cwd2");
    let r = hidden(
        &sb,
        2500,
        &["--working-directory", "/nonexistent/dir"],
        r#"pwd -P > "$OUT""#,
    );
    r.assert_clean_exit();
    let home = std::fs::canonicalize(sb.path("home")).unwrap();
    assert_eq!(r.out.trim(), home.to_str().unwrap());
    // B-018 (WP-5): a notice in the window and a log warning naming the path and the home folder.
    assert!(
        sb.log()
            .contains("working directory /nonexistent/dir not found; using"),
        "{}",
        sb.log()
    );
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn reports_da1_dsr_xtversion_and_decrqm_are_answered_and_title_reports_are_not() {
    // FR-VT-5 / SEC-1 through the real PTY: the reply travels app -> PTY -> child.
    let sb = Sandbox::new("reports");
    let script = format!(
        r#"{PRELUDE}
ask '\033[c' 'c\z'
ask '\033[5n' 'n\z'
ask '\033[>0q' "$ST"
ask '\033[?2004$p' 'y\z'
ask '\033[18t' 't\z'
printf '\033[21t'; perl -e '$SIG{{ALRM}}=sub{{print "<silent>";exit}}; alarm 1; sysread(STDIN,my $c,1); print "<got>"' >> "$OUT"; echo >> "$OUT"
"#
    );
    let r = hidden(&sb, 9000, &[], &script);
    r.assert_clean_exit();
    let l = out_lines(&r);
    assert_eq!(l[0], "<ESC>[?62;4;22c", "DA1 with images on: {l:?}");
    assert_eq!(l[1], "<ESC>[0n", "DSR 5");
    assert_eq!(
        l[2],
        format!("<ESC>P>|Inkterm {}<ESC>\\", env!("CARGO_PKG_VERSION")),
        "XTVERSION"
    );
    assert_eq!(l[3], "<ESC>[?2004;2$y", "DECRQM 2004 reset");
    assert_eq!(l[4], "<ESC>[8;30;100t", "18 t reports characters");
    assert_eq!(
        l[5], "<silent>",
        "CSI 21 t (title report) must stay unanswered"
    );
}

/// OSC 10 / 11 / 12 / 4 answers in the three looks: `(args, config, fg, bg, cursor)`.
#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn osc_colour_queries_answer_the_exact_colours_of_each_scheme() {
    // FR-VT-5: the effective exact-mode colour; night-scheme.md 2.5 / D314: night answers the
    // night ink and `night_color`; daylight and paper answer ink and paper.
    let script = format!(
        r#"{PRELUDE}
ask '\033]10;?\033\\' "$ST"
ask '\033]11;?\033\\' "$ST"
ask '\033]12;?\033\\' "$ST"
ask '\033]4;1;?\033\\' "$ST"
ask '\033]4;15;?\033\\' "$ST"
"#
    );
    let osc = |n: &str, rgb: &str| format!("<ESC>]{n};rgb:{rgb}<ESC>\\");
    // (flags, config, ink, paper)
    let cases: [(&[&str], &str, &str, &str); 5] = [
        (&[], "", "1a1a/1212/1010", "eaea/dbdb/d0d0"),
        (
            &["--scheme", "night"],
            "",
            "f0f0/e6e6/d8d8",
            "3a3a/3a3a/3a3a",
        ),
        (
            &["--theme", "daylight"],
            "",
            "1a1a/1212/1010",
            "efef/e6e6/d6d6",
        ),
        (
            &["--theme", "daylight", "--scheme", "night"],
            "",
            "1a1a/1212/1010",
            "efef/e6e6/d6d6",
        ),
        // The file's scheme applies when no flag is given; the flag wins over the file.
        (
            &[],
            "[appearance]\nscheme = \"night\"\n",
            "f0f0/e6e6/d8d8",
            "3a3a/3a3a/3a3a",
        ),
    ];
    for (flags, cfg, ink, paper) in cases {
        let sb = Sandbox::new("osc");
        if !cfg.is_empty() {
            sb.write_config(cfg);
        }
        let r = hidden(&sb, 9000, flags, &script);
        r.assert_clean_exit();
        let l = out_lines(&r);
        assert_eq!(l[0], osc("10", ink), "fg {flags:?} {cfg:?}\n{}", r.out);
        assert_eq!(l[1], osc("11", paper), "bg {flags:?} {cfg:?}\n{}", r.out);
        assert_eq!(l[2], osc("12", ink), "cursor {flags:?} {cfg:?}\n{}", r.out);
        assert_eq!(
            l[3],
            osc("4;1", "cdcd/0000/0000"),
            "ansi 1 is the exact xterm red"
        );
        assert_eq!(l[4], osc("4;15", "ffff/ffff/ffff"), "ansi 15");
    }
    let sb = Sandbox::new("osc-flag-over-file");
    sb.write_config("[appearance]\nscheme = \"paper\"\n");
    let r = hidden(&sb, 9000, &["--scheme", "night"], &script);
    r.assert_clean_exit();
    assert_eq!(
        out_lines(&r)[1],
        osc("11", "3a3a/3a3a/3a3a"),
        "--scheme night beats the file"
    );
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn colors_foreground_and_palette_overrides_are_what_the_queries_answer_in_both_schemes() {
    // night-scheme.md 1.1: `colors.foreground/palette` apply in both schemes unchanged, and
    // FR-VT-5 says the answer is the effective colour.
    let script = format!(
        r#"{PRELUDE}
ask '\033]10;?\033\\' "$ST"
ask '\033]4;1;?\033\\' "$ST"
"#
    );
    for flags in [&[][..], &["--scheme", "night"]] {
        let sb = Sandbox::new("osc-colors");
        sb.write_config(
            "[colors]\nforeground = \"#102030\"\npalette = [\"#000001\", \"#aa0000\", \"#00aa00\", \"#aaaa00\", \"#0000aa\", \"#aa00aa\", \"#00aaaa\", \"#aaaaaa\", \"#555555\", \"#ff0000\", \"#00ff00\", \"#ffff00\", \"#0000ff\", \"#ff00ff\", \"#00ffff\", \"#ffffff\"]\n",
        );
        let r = hidden(&sb, 9000, flags, &script);
        r.assert_clean_exit();
        let l = out_lines(&r);
        assert_eq!(
            l[0], "<ESC>]10;rgb:1010/2020/3030<ESC>\\",
            "{flags:?}\n{}",
            r.out
        );
        assert_eq!(
            l[1], "<ESC>]4;1;rgb:aaaa/0000/0000<ESC>\\",
            "{flags:?}\n{}",
            r.out
        );
    }
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn audit_b_006_osc_11_and_12_answer_the_configured_background_and_cursor() {
    // FR-VT-5: colour queries reply with the effective colour; SPEC 7 `[colors]` lists
    // background and cursor as settable. OSC 11 answers the unlit sheet colour (D-FIX-04).
    let script = format!(
        r#"{PRELUDE}
ask '\033]11;?\033\\' "$ST"
ask '\033]12;?\033\\' "$ST"
"#
    );
    let sb = Sandbox::new("osc-bg");
    sb.write_config("[colors]\nbackground = \"#405060\"\ncursor = \"#708090\"\n");
    let r = hidden(&sb, 9000, &[], &script);
    r.assert_clean_exit();
    let l = out_lines(&r);
    assert_eq!(l[0], "<ESC>]11;rgb:4040/5050/6060<ESC>\\", "{}", r.out);
    assert_eq!(l[1], "<ESC>]12;rgb:7070/8080/9090<ESC>\\", "{}", r.out);
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn live_reload_of_the_file_changes_the_colour_answers_and_a_flag_wins_after_it() {
    // FR-CFG-1: live reload; the Settings help text: every flag overrides the same setting of
    // the file "also after a live reload". The child rewrites the config file while the app
    // runs, waits past the 200 ms debounce and asks for the background again.
    let script = format!(
        r#"{PRELUDE}
ask '\033]11;?\033\\' "$ST"
printf '[appearance]\nscheme = "night"\n' > "$XDG_CONFIG_HOME/inkterm/inkterm.toml"
sleep 1.5
ask '\033]11;?\033\\' "$ST"
"#
    );
    let sb = Sandbox::new("reload");
    sb.write_config("[appearance]\nscheme = \"paper\"\n");
    let r = hidden(&sb, 12000, &[], &script);
    r.assert_clean_exit();
    let l = out_lines(&r);
    assert_eq!(
        l[0], "<ESC>]11;rgb:eaea/dbdb/d0d0<ESC>\\",
        "before the edit\n{}",
        r.out
    );
    assert_eq!(
        l[1], "<ESC>]11;rgb:3a3a/3a3a/3a3a<ESC>\\",
        "after the live reload\n{}",
        r.out
    );
    let sb = Sandbox::new("reload-flag");
    sb.write_config("[appearance]\nscheme = \"paper\"\n");
    let r = hidden(&sb, 12000, &["--scheme", "paper"], &script);
    r.assert_clean_exit();
    assert_eq!(
        out_lines(&r)[1],
        "<ESC>]11;rgb:eaea/dbdb/d0d0<ESC>\\",
        "--scheme paper still wins after the file changed\n{}",
        r.out
    );
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn a_font_family_that_is_not_installed_falls_back_with_a_warning() {
    // FR / SPEC 3.7: fallback Courier Prime, Menlo, system.
    let sb = Sandbox::new("font");
    let r = hidden(&sb, 2000, &["--font", "NoSuchFontFamilyXYZ"], "true");
    r.assert_clean_exit();
    let log = sb.log();
    assert!(log.contains("configured font family not found"), "{log}");
    assert!(
        log.contains("fonts loaded chain=[\"Courier Prime\", \"Menlo\"]"),
        "{log}"
    );
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn profile_env_and_cwd_reach_the_child_and_the_flag_selects_the_profile() {
    // FR-CFG-2: named profiles override command, env and cwd; `--profile` selects one.
    let sb = Sandbox::new("profile");
    let dir = sb.path("pcwd");
    std::fs::create_dir_all(&dir).unwrap();
    sb.write_config(&format!(
        "[profiles.work]\ncwd = \"{}\"\nenv = {{ AUDIT_B = \"from-profile\" }}\n",
        dir.display()
    ));
    let r = hidden(
        &sb,
        2500,
        &["--profile", "work"],
        r#"{ echo "V=$AUDIT_B"; pwd -P; } > "$OUT""#,
    );
    r.assert_clean_exit();
    assert!(r.out.contains("V=from-profile"), "{}", r.out);
    let want = std::fs::canonicalize(&dir).unwrap();
    assert!(r.out.contains(want.to_str().unwrap()), "{}", r.out);
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn a_malformed_or_unknown_config_never_stops_the_start() {
    // FR-CFG-1: invalid config never crashes; the defaults start.
    for (tag, cfg) in [
        ("garbage", "this is = = not toml [[["),
        (
            "unknown",
            "[appearance]\nbogus_key = 1\n[nonsense]\nx = 1\n",
        ),
        ("type", "[font]\nsize = \"big\"\n"),
        ("enum", "[appearance]\nscheme = \"purple\"\n"),
        ("range", "[scrollback]\nlines = -5\n"),
        ("empty", ""),
    ] {
        let sb = Sandbox::new(tag);
        sb.write_config(cfg);
        let r = hidden(&sb, 2000, &[], r#"stty size > "$OUT""#);
        r.assert_clean_exit();
        assert_eq!(r.out.trim(), "30 100", "{tag}: defaults after a bad file");
    }
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn audit_b_003_config_errors_are_written_to_the_log() {
    // FR-CFG-1: "an in-window banner shows file, line and message" - and a hidden, ssh or
    // crash-report situation has only the log. Expected: the first load names the problem.
    let sb = Sandbox::new("cfglog");
    sb.write_config("[appearance]\nscheme = \"purple\"\n");
    let r = hidden(&sb, 2000, &[], "true");
    r.assert_clean_exit();
    let log = sb.log();
    assert!(
        log.contains("scheme") && (log.contains("WARN") || log.contains("ERROR")),
        "no config diagnostic in the log:\n{log}"
    );
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn log_file_is_private_rotated_and_holds_no_terminal_content_below_trace() {
    // SEC-10 / SPEC 5.1: 0600 file, rotation at 8 MiB, no titles or output at info and debug.
    let sb = Sandbox::new("log");
    let dir = sb.log_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("inkterm.log"), vec![b'x'; 9_000_000]).unwrap();
    let script = r"printf '\033]2;SECRET-TITLE\007'; echo typed-secret-output; sleep 0.3";
    for level in ["info", "debug"] {
        let r = hidden_env(&sb, 1800, &[], script, &[("INKTERM_LOG", level)]);
        r.assert_clean_exit();
        let log = sb.log();
        assert!(!log.contains("SECRET-TITLE"), "{level}: title in the log");
        assert!(
            !log.contains("typed-secret-output"),
            "{level}: output in the log"
        );
    }
    assert!(
        dir.join("inkterm.log.1").is_file(),
        "the 9 MB log was rotated"
    );
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir.join("inkterm.log")), 0o600);
    // `trace` is the explicit opt-in: the title appears.
    let r = hidden_env(&sb, 1800, &[], script, &[("INKTERM_LOG", "trace")]);
    r.assert_clean_exit();
    assert!(
        sb.log().contains("SECRET-TITLE"),
        "trace logs titles (SEC-10 opt-in)"
    );
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn audit_b_004_existing_log_dir_and_rotated_file_are_made_private() {
    let sb = Sandbox::new("logmode");
    let dir = sb.log_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let old = dir.join("inkterm.log");
    std::fs::write(&old, vec![b'x'; 9_000_000]).unwrap();
    std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o644)).unwrap();
    let r = hidden(&sb, 1500, &[], "true");
    r.assert_clean_exit();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700, "log directory");
    assert_eq!(mode(&dir.join("inkterm.log.1")), 0o600, "rotated log");
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn an_automation_run_takes_no_instance_lock_and_writes_no_session() {
    // FR-CFG-6 / instance::is_automation: a timed-exit run neither claims the lock nor
    // forwards; FR-WIN-2: a `-e` / automation run writes no session. Nothing may appear under
    // $TMPDIR/inkterm-<uid> or Application Support.
    let sb = Sandbox::new("lock");
    let r = hidden(&sb, 2000, &[], "true");
    r.assert_clean_exit();
    let entries: Vec<_> = std::fs::read_dir(sb.path("tmp"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        entries.iter().all(|n| !n.starts_with("inkterm-")),
        "an IPC directory appeared in the sandbox TMPDIR: {entries:?}"
    );
    assert!(!sb.path("home/Library/Application Support/Inkterm").exists());
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn audit_b_005_documented_maximum_font_size_and_grid_start_without_aborting() {
    // The documented maximum (96 pt, 1000x500) and twice that: the app never aborts. A command-line
    // size that does not fit exits 2 with the message (`maximum`); otherwise it starts (exit 0).
    for args in [
        &["--font-size", "96"][..],
        &["--cols", "1000", "--rows", "500"],
        &["--font-size", "96", "--cols", "1000", "--rows", "500"],
        &["--font-size", "192"],
    ] {
        let sb = Sandbox::new("big");
        let r = hidden(&sb, 2000, args, "true");
        assert!(
            r.signal.is_none() && matches!(r.code, Some(0 | 2)) && !r.stderr.contains("panicked"),
            "{args:?}: ended with {:?} (signal {:?})\n{}",
            r.code,
            r.signal,
            r.stderr
        );
        if r.code == Some(2) {
            assert!(
                r.stderr.contains("maximum") || r.stderr.contains("between"),
                "{args:?}: {}",
                r.stderr
            );
        }
    }
    // The same sizes from the configuration file: the grid is clamped, the app starts.
    let sb = Sandbox::new("bigcfg");
    sb.write_config("[font]\nsize = 96\n[window]\ncolumns = 1000\nrows = 500\n");
    let r = hidden(&sb, 2000, &[], "true");
    r.assert_clean_exit();
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn mouse_alt_screen_and_bracketed_paste_modes_are_set_by_the_child_without_a_crash() {
    // FR-VT-4 through the real binary: a program flips the modes on and off quickly and issues
    // ED 2 / RIS / alt-screen cycles; the app must survive and exit 0 (the term crate's
    // `audit_b_protocols` asserts the resulting states).
    let sb = Sandbox::new("modes");
    let script = r#"for m in 9 1000 1002 1003 1005 1006 1016 2004 1004 1049 47 1047 25 12 2026; do
  printf "\033[?${m}h"; printf "\033[?${m}l"; done
printf '\033[2J\033[3J\033c\033[5 q\033[0 q'
printf '\033]52;c;?\007\033]8;;https://example.com\033\\x\033]8;;\033\\\033]133;A\007$ \033]133;D;1\007'
echo done > "$OUT""#;
    let r = hidden(&sb, 3500, &[], script);
    r.assert_clean_exit();
    assert_eq!(r.out.trim(), "done");
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-audit"]
fn audit_b_007_child_inherits_no_descriptor_beyond_stdio() {
    // SEC-11: "The child gets no Inkterm-internal file descriptors (all CLOEXEC)". The term
    // crate's own test (`child_gets_no_inherited_fds`) runs without a GPU device in the
    // process; the real app has one, and Metal opens its cache files without O_CLOEXEC.
    // (`lsof` run through `exec` closes inherited descriptors itself, so the list comes from
    // perl, a plain child of the shell, and lsof only names the files afterwards.)
    let sb = Sandbox::new("fds");
    let r = hidden(
        &sb,
        3000,
        &[],
        r#"/usr/bin/perl -e 'opendir(D,"/dev/fd"); print join(" ", sort { $a <=> $b } grep {/^\d+$/} readdir D), "\n"' > "$OUT"
/usr/sbin/lsof -a -p $$ -d 3-255 >> "$OUT" 2>&1"#,
    );
    r.assert_clean_exit();
    let fds: Vec<u32> = r
        .out
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    // 0, 1, 2 and perl's own directory handle (3).
    assert!(
        fds.iter().all(|n| *n <= 3),
        "the child inherited descriptors {fds:?}\n{}",
        r.out
    );
}

// ---------------------------------------------------------------------------------------------
// Command-line consistency (design questions recorded as bug tests)
// ---------------------------------------------------------------------------------------------

#[test]
fn bug_b_016_cols_and_rows_out_of_range_are_rejected_like_the_other_numeric_flags() {
    for args in [
        &["--cols", "1"][..],
        &["--rows", "0"],
        &["--cols", "1001"],
        &["--rows", "501"],
    ] {
        let sb = Sandbox::new("colsrange");
        let r = hidden(&sb, 1500, args, "true");
        assert_eq!(r.code, Some(2), "{args:?}: stderr {}", r.stderr);
        assert!(r.stderr.contains(args[0]), "{args:?}: {}", r.stderr);
    }
}

#[test]
fn bug_b_017_missing_font_file_is_a_usage_error() {
    let sb = Sandbox::new("fontfile");
    let r = hidden(&sb, 1500, &["--font-file", "/nonexistent/none.ttf"], "true");
    assert_eq!(r.code, Some(2), "{}", r.stderr);
    assert!(r.stderr.contains("--font-file"), "{}", r.stderr);
    // A file that is not a font is the same usage error.
    let text = sb.path("not-a-font.ttf");
    std::fs::write(&text, "this is plain text, not a font\n").unwrap();
    let r = hidden(&sb, 1500, &["--font-file", text.to_str().unwrap()], "true");
    assert_eq!(r.code, Some(2), "{}", r.stderr);
    assert!(r.stderr.contains("not a font"), "{}", r.stderr);
}

#[test]
fn bug_b_018_missing_working_directory_is_reported_to_the_user() {
    // D-FIX-20: the window starts in the home folder and shows the notice for 4 s. The notice
    // text is the one logged here (the on-screen notice is not readable from a test).
    let sb = Sandbox::new("wdmsg");
    let r = hidden(
        &sb,
        1500,
        &["--working-directory", "/nonexistent/dir"],
        "true",
    );
    r.assert_clean_exit();
    let log = sb.log();
    let home = sb.path("home").display().to_string();
    let notice = format!("working directory /nonexistent/dir not found; using {home}");
    assert!(log.contains(&notice), "no notice in the log: {log}");
}

#[test]
fn bug_b_019_lamp_set_rejects_what_the_dedicated_flags_reject() {
    for args in [
        &["--lamp-set", "follow_ms=500"][..],
        &["--lamp-set", "bottom.half_angle=5"],
        &["--lamp-set", "bottom.tilt=40"],
    ] {
        let sb = Sandbox::new("lampset");
        let r = hidden(&sb, 1500, args, "true");
        assert_eq!(r.code, Some(2), "{args:?}: {}", r.stderr);
    }
}

#[test]
fn bug_b_026_the_ci_spec_table_lists_every_full_stage() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let run = std::fs::read_to_string(root.join("scripts/ci/run.sh")).unwrap();
    let doc = std::fs::read_to_string(root.join("docs/specs/ci.md")).unwrap();
    let line = run.lines().find(|l| l.starts_with("FULL_STAGES=")).unwrap();
    let missing: Vec<&str> = line
        .trim_start_matches("FULL_STAGES=")
        .trim_matches('"')
        .split_whitespace()
        .filter(|s| !doc.contains(&format!("| `{s}` |")))
        .collect();
    assert!(
        missing.is_empty(),
        "stages missing from the table: {missing:?}"
    );
}
