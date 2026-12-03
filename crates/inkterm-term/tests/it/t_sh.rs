//! WP5: shell integration on the terminal side (OSC 133 marks, command output ranges,
//! `CommandFinished`, OSC 7 / 1337 working directory, `prompt_marks = false`, reflow) and the
//! shipped zsh / bash / fish scripts driven through a real PTY (skipped when a shell is
//! not installed).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use inkterm_term::{
    LineId, LineRange, PromptMarkKind, PtyOptions, Screen, TermEvent, TermSize, Terminal,
    TerminalConfig,
};

const A: &str = "\x1b]133;A\x07";
const B: &str = "\x1b]133;B\x07";
const C: &str = "\x1b]133;C\x07";

fn d(status: i32) -> String {
    format!("\x1b]133;D;{status}\x07")
}

fn term(rows: u16, cols: u16) -> Terminal {
    Terminal::headless(TermSize::new(rows, cols), TerminalConfig::default())
}

/// One finished command: prompt, input, `out` lines of output, the end mark.
fn command(input: &str, out: &[&str], status: i32) -> String {
    let mut s = format!("{A}$ {B}{input}\r\n{C}");
    for line in out {
        s.push_str(line);
        s.push_str("\r\n");
    }
    s.push_str(&d(status));
    s
}

fn row_ids(t: &Terminal) -> Vec<LineId> {
    t.snapshot().lines.iter().map(|l| l.id).collect()
}

fn row_of(t: &Terminal, text: &str) -> usize {
    let s = t.snapshot();
    (0..s.rows)
        .find(|&r| s.row_text(r) == text)
        .unwrap_or_else(|| panic!("no row {text:?}"))
}

fn cwd_events(t: &Terminal) -> Vec<(Option<String>, String)> {
    t.take_events()
        .into_iter()
        .filter_map(|e| match e {
            TermEvent::Cwd { host, path } => Some((host, path)),
            _ => None,
        })
        .collect()
}

fn kinds(events: &[TermEvent]) -> Vec<PromptMarkKind> {
    events
        .iter()
        .filter_map(|e| match e {
            TermEvent::PromptMark(m) => Some(m.kind),
            _ => None,
        })
        .collect()
}

fn finished(events: &[TermEvent]) -> Vec<(Option<i32>, Duration)> {
    events
        .iter()
        .filter_map(|e| match e {
            TermEvent::CommandFinished {
                status, duration, ..
            } => Some((*status, *duration)),
            _ => None,
        })
        .collect()
}

// ---------- marks, jump targets, output ranges ----------

/// Walks the prompts upwards from the live view; returns the number N of every `$ cmdN`
/// prompt that reached the top row.
fn walk_up(t: &Terminal, prefix: &str) -> Vec<usize> {
    t.scroll(inkterm_term::Scroll::Bottom);
    let mut seen = Vec::new();
    while t.jump_to_prompt(true) {
        let s = t.snapshot();
        let top = s.row_text(0);
        let n = top
            .strip_prefix(prefix)
            .unwrap_or_else(|| panic!("top row {top:?}"))
            .parse()
            .unwrap();
        seen.push(n);
        assert!(seen.len() < 200);
    }
    seen
}

fn contiguous_down(seen: &[usize]) -> bool {
    seen.windows(2).all(|w| w[0] == w[1] + 1)
}

#[test]
fn marks_jump_targets_and_scrollback() {
    let t = term(5, 30);
    for i in 0..6 {
        t.feed(command(&format!("cmd{i}"), &["out"], i32::from(i == 2)).as_bytes());
    }
    t.feed(format!("{A}$ {B}").as_bytes());
    let s = t.snapshot();
    assert_eq!(s.row_text(s.cursor.row.unwrap()), "$");
    assert!(s.history_size > 0);
    // Prompts above the view, newest first, none skipped, down to the first one.
    let seen = walk_up(&t, "$ cmd");
    assert_eq!(seen, [3, 2, 1, 0]);
    // And back down to the bottom of the view.
    let mut down = 0;
    while t.jump_to_prompt(false) {
        down += 1;
        assert!(down < 20);
    }
    assert_eq!(down, 4);
    assert_eq!(t.snapshot().display_offset, 0);
}

#[test]
fn snapshot_rows_carry_kind_and_failed_flag() {
    let t = term(12, 30);
    t.feed(command("ok", &["fine"], 0).as_bytes());
    t.feed(b"\r\n");
    t.feed(command("bad", &["boom"], 2).as_bytes());
    t.feed(format!("\r\n{A}$ {B}").as_bytes());
    let s = t.snapshot();
    let ok_row = row_of(&t, "$ ok");
    let bad_row = row_of(&t, "$ bad");
    let cur = s.cursor.row.unwrap();
    let kind_at = |row: usize| s.prompt_rows.iter().find(|r| r.row == row).copied();
    let ok = kind_at(ok_row).expect("mark on the ok prompt");
    assert_eq!(ok.kind, PromptMarkKind::PromptStart);
    assert!(!ok.failed);
    let bad = kind_at(bad_row).expect("mark on the bad prompt");
    assert_eq!(bad.kind, PromptMarkKind::PromptStart);
    assert!(bad.failed);
    let live = kind_at(cur).expect("mark on the live prompt");
    assert!(
        !live.failed,
        "a prompt without a finished command is not failed"
    );
    let mut rows: Vec<usize> = s.prompt_rows.iter().map(|r| r.row).collect();
    let sorted = {
        let mut r = rows.clone();
        r.sort_unstable();
        r.dedup();
        r
    };
    assert_eq!(rows.len(), sorted.len(), "one entry per row");
    rows.sort_unstable();
    assert_eq!(rows, sorted);
}

fn range_rows(t: &Terminal, range: &LineRange) -> (usize, usize) {
    let ids = row_ids(t);
    let find = |id: LineId| {
        ids.iter()
            .position(|i| *i == id)
            .expect("range row visible")
    };
    (find(range.start.line), find(range.end.line))
}

#[test]
fn command_output_ranges() {
    let t = term(14, 30);
    t.feed(command("ls", &["one", "two", "three"], 0).as_bytes());
    t.feed(b"\r\n");
    t.feed(command("true", &[], 0).as_bytes());
    t.feed(b"\r\n");
    t.feed(format!("{A}$ {B}cat\r\n{C}run1\r\nrun2\r\n").as_bytes());
    let one = row_of(&t, "one");
    let three = row_of(&t, "three");

    // The last finished command is `true`: no output.
    assert_eq!(t.command_output(None), None);
    // The first command, addressed by its prompt, an output row and the D row.
    let ids = row_ids(&t);
    for row in [one - 1, one, one + 1, three] {
        let range = t.command_output(Some(ids[row])).expect("ls output");
        assert_eq!(range_rows(&t, &range), (one, three), "at row {row}");
        assert_eq!(range.start.col, 0);
        assert_eq!(range.end.col, 29);
        assert_eq!(range.start.line.screen, Screen::Primary);
    }
    // The D-only row below the output belongs to no command.
    assert_eq!(t.command_output(Some(ids[three + 1])), None);
    // The running command reaches up to the cursor.
    let run1 = row_of(&t, "run1");
    let range = t.command_output(Some(ids[run1])).expect("running output");
    let cursor_row = t.snapshot().cursor.row.unwrap();
    assert_eq!(range_rows(&t, &range), (run1, cursor_row - 1));

    // Finish it: now it is the last finished command.
    t.feed(d(0).as_bytes());
    let range = t.command_output(None).expect("last finished");
    assert_eq!(range_rows(&t, &range), (run1, run1 + 1));
}

#[test]
fn command_output_d_and_next_prompt_on_one_row() {
    let t = term(10, 30);
    t.feed(command("ls", &["one", "two"], 0).as_bytes());
    t.feed(format!("{A}$ {B}pwd").as_bytes());
    let ids = row_ids(&t);
    let (one, two) = (row_of(&t, "one"), row_of(&t, "two"));
    let prompt = row_of(&t, "$ pwd");
    assert_eq!(prompt, two + 1, "D and the next A share a row");
    let range = t.command_output(Some(ids[two])).expect("ls output");
    assert_eq!(range_rows(&t, &range), (one, two));
    // The live prompt row (input of the next command) has no output.
    assert_eq!(t.command_output(Some(ids[prompt])), None);
    // Once the next command runs and finishes, its own output is found there.
    t.feed(format!("\r\n{C}/tmp\r\n{}", d(0)).as_bytes());
    let ids = row_ids(&t);
    let range = t.command_output(Some(ids[prompt])).expect("pwd output");
    assert_eq!(range_rows(&t, &range).0, prompt + 1);
}

#[test]
fn command_output_ends_mid_row_without_trailing_newline() {
    let t = term(6, 30);
    t.feed(format!("{A}$ {B}printf hi\r\n{C}hi{}", d(0)).as_bytes());
    let range = t.command_output(None).expect("output");
    assert_eq!(range.start.line, range.end.line);
    assert_eq!((range.start.col, range.end.col), (0, 1));
}

#[test]
fn command_output_ends_at_the_next_prompt_without_d() {
    let t = term(8, 30);
    t.feed(format!("{A}$ {B}x\r\n{C}a\r\nb\r\n{A}$ {B}").as_bytes());
    let range = t.command_output(None).expect("output up to the prompt");
    let (s, e) = range_rows(&t, &range);
    assert_eq!(e - s, 1);
}

#[test]
fn no_output_without_marks_and_on_the_alternate_screen() {
    let t = term(5, 20);
    t.feed(b"plain\r\n");
    assert_eq!(t.command_output(None), None);
    t.feed(command("a", &["o"], 0).as_bytes());
    assert!(t.command_output(None).is_some());
    t.feed(b"\x1b[?1049h");
    assert_eq!(t.command_output(None), None);
    assert!(!t.jump_to_prompt(true));
}

// ---------- CommandFinished ----------

/// `(status, ran)` of every `CommandFinished` (FR-MARK-1).
fn ran_flags(events: &[TermEvent]) -> Vec<(Option<i32>, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            TermEvent::CommandFinished { status, ran, .. } => Some((*status, *ran)),
            _ => None,
        })
        .collect()
}

/// T-MARK `mark_cycle`: `ran` is true exactly when a `C` arrived since the latest `A`.
#[test]
fn mark_cycle() {
    for prompt_marks in [true, false] {
        let config = TerminalConfig {
            prompt_marks,
            ..TerminalConfig::default()
        };
        let t = Terminal::headless(TermSize::new(8, 40), config);
        let run = |input: &str| {
            t.feed(input.as_bytes());
            ran_flags(&t.take_events())
        };
        // A B C D;0 -> ran.
        assert_eq!(
            run(&format!("{A}$ {B}x\r\n{C}o\r\n{}", d(0))),
            [(Some(0), true)]
        );
        // A B D;0 (empty Enter, or a third-party script): reported, but not ran.
        assert_eq!(run(&format!("{A}$ {B}\r\n{}", d(0))), [(Some(0), false)]);
        // D without a status: still an event, the app finds no status to show.
        assert_eq!(
            run(&format!("{A}$ {B}x\r\n{C}\x1b]133;D\x07")),
            [(None, true)]
        );
        assert_eq!(
            run(&format!("{A}$ {B}x\r\n{C}\x1b]133;D;zz\x07")),
            [(None, true)]
        );
        // A second D for the same C: nothing.
        assert_eq!(
            run(&format!("{A}$ {B}x\r\n{C}{}{}", d(0), d(0))),
            [(Some(0), true)]
        );
        // A, B or C alone: nothing.
        assert!(run(&format!("{A}{B}")).is_empty());
        assert!(run(C).is_empty());
        // A new prompt discards a pending C.
        assert!(run(&format!("{C}{A}$ {B}")).is_empty());
        assert_eq!(run(&d(2)), [(Some(2), false)]);
        // Nested shell: outer C, inner A B C D;0 (mark), inner A B ...
        assert_eq!(
            run(&format!("{A}$ {B}sh\r\n{C}{A}$ {B}x\r\n{C}{}", d(0))),
            [(Some(0), true)]
        );
        // ... Ctrl+D variant: the outer D comes without a C -> not ran.
        assert_eq!(run(&format!("{A}$ {B}{}", d(0))), [(Some(0), false)]);
        // ... `exit` variant: the inner shell sends C for the line -> the outer D is ran.
        assert_eq!(
            run(&format!(
                "{A}$ {B}sh\r\n{C}{A}$ {B}x\r\n{C}{}{A}$ {B}exit\r\n{C}{}",
                d(0),
                d(3)
            )),
            [(Some(0), true), (Some(3), true)]
        );
    }
}

#[test]
fn command_finished_carries_status_and_duration() {
    let t = term(6, 40);
    t.feed(format!("{A}$ {B}sleep\r\n{C}").as_bytes());
    std::thread::sleep(Duration::from_millis(80));
    t.feed(d(7).as_bytes());
    let events = t.take_events();
    let done = finished(&events);
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].0, Some(7));
    assert!(done[0].1 >= Duration::from_millis(70), "{:?}", done[0].1);
    assert!(done[0].1 < Duration::from_secs(5));
}

#[test]
fn command_finished_edge_cases() {
    let t = term(6, 40);
    // A D without a start (first prompt, empty line) reports nothing.
    t.feed(d(0).as_bytes());
    assert!(finished(&t.take_events()).is_empty());
    // B starts the clock when the shell sends no C.
    t.feed(format!("{A}$ {B}x\r\n").as_bytes());
    std::thread::sleep(Duration::from_millis(40));
    t.feed(b"\x1b]133;D\x07");
    let done = finished(&t.take_events());
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].0, None, "no status given");
    assert!(done[0].1 >= Duration::from_millis(30));
    // A second D reports nothing again; a new prompt discards a stale start.
    t.feed(format!("{C}{A}{}", d(1)).as_bytes());
    assert!(finished(&t.take_events()).is_empty());
}

#[test]
fn duplicate_marks_are_recorded_once() {
    let t = term(6, 40);
    t.feed(format!("{A}{A}{A}$ {B}{B}").as_bytes());
    let k = kinds(&t.take_events());
    assert_eq!(
        k,
        [PromptMarkKind::PromptStart, PromptMarkKind::CommandStart]
    );
}

// ---------- working directory ----------

fn local_hostname() -> String {
    let out = std::process::Command::new("hostname")
        .output()
        .expect("hostname");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn osc7_accepts_only_local_hosts() {
    let t = term(4, 40);
    let host = local_hostname();
    let ok = [
        "file:///tmp/a".to_owned(),
        "file://localhost/tmp/b".to_owned(),
        "file://LOCALHOST/tmp/c".to_owned(),
        format!("file://{host}/tmp/d"),
        format!("file://{}/tmp/e", host.to_uppercase()),
    ];
    for (i, url) in ok.iter().enumerate() {
        t.feed(format!("\x1b]7;{url}\x07").as_bytes());
        let ev = cwd_events(&t);
        assert_eq!(ev.len(), 1, "{url}");
        assert_eq!(
            ev[0].1,
            format!("/tmp/{}", (b'a' + u8::try_from(i).unwrap()) as char)
        );
    }
    let before = t.cwd();
    for url in [
        "file://evil.example.com/tmp/x",
        "file://other-host/tmp/x",
        "file://localhost.evil.com/tmp/x",
        "file://user@localhost/tmp/x",
        "http://localhost/tmp/x",
        "file:///tmp/x%00y",
        "file:///tmp/x%0Ay",
        "file:///tmp/x%zz",
        "file://localhost",
    ] {
        t.feed(format!("\x1b]7;{url}\x07").as_bytes());
        assert!(cwd_events(&t).is_empty(), "accepted {url}");
        assert_eq!(t.cwd(), before, "{url}");
    }
    // A foreign host named like the local first label plus a domain is still foreign.
    if let Some((label, _)) = host.split_once('.') {
        t.feed(format!("\x1b]7;file://{label}.evil.com/tmp/x\x07").as_bytes());
        assert!(cwd_events(&t).is_empty());
    }
}

#[test]
fn osc7_percent_decoding() {
    let t = term(4, 40);
    t.feed(b"\x1b]7;file:///tmp/a%20b%E2%82%AC/%25x\x07");
    let ev = cwd_events(&t);
    assert_eq!(ev, [(None, "/tmp/a b\u{20ac}/%x".to_owned())]);
    // Invalid UTF-8 after decoding is refused.
    t.feed(b"\x1b]7;file:///tmp/%FF\x07");
    assert!(cwd_events(&t).is_empty());
}

#[test]
fn current_dir_osc_1337_needs_an_absolute_path() {
    let t = term(4, 40);
    t.feed(b"\x1b]1337;CurrentDir=/var/tmp\x07");
    assert_eq!(cwd_events(&t), [(None, "/var/tmp".to_owned())]);
    t.feed(b"\x1b]1337;CurrentDir=relative/dir\x07\x1b]1337;CurrentDir=\x07");
    assert!(cwd_events(&t).is_empty());
    assert_eq!(t.cwd(), Some((None, "/var/tmp".to_owned())));
}

// ---------- prompt_marks = false ----------

#[test]
fn prompt_marks_false_records_and_emits_nothing() {
    let config = TerminalConfig {
        prompt_marks: false,
        ..TerminalConfig::default()
    };
    let t = Terminal::headless(TermSize::new(6, 30), config.clone());
    t.feed(format!("{A}$ {B}x\r\n{C}out\r\n").as_bytes());
    std::thread::sleep(Duration::from_millis(30));
    t.feed(d(1).as_bytes());
    let events = t.take_events();
    assert!(kinds(&events).is_empty());
    let s = t.snapshot();
    assert!(s.prompt_marks.is_empty() && s.prompt_rows.is_empty());
    assert_eq!(t.command_output(None), None);
    assert!(!t.jump_to_prompt(true));
    // The notification event does not depend on the marks.
    assert_eq!(finished(&events).len(), 1);

    // Switching on records from then on; switching off drops what was recorded.
    t.set_config(TerminalConfig::default());
    t.feed(command("y", &["o"], 0).as_bytes());
    assert!(!t.snapshot().prompt_marks.is_empty());
    t.set_config(config);
    assert!(t.snapshot().prompt_marks.is_empty());
    assert_eq!(t.command_output(None), None);
}

// ---------- reflow ----------

#[test]
fn marks_survive_scrollback_and_reflow() {
    let t = Terminal::headless(
        TermSize::new(6, 40),
        TerminalConfig {
            scrollback: 500,
            ..TerminalConfig::default()
        },
    );
    for i in 0..30 {
        let long = format!("{i:02} {}", "w".repeat(35));
        t.feed(command(&format!("run{i}"), &[&long], 0).as_bytes());
        t.feed(b"\r\n");
    }
    t.feed(format!("{A}$ {B}").as_bytes());
    let before = walk_up(&t, "$ run");
    assert!(before.len() >= 20 && contiguous_down(&before), "{before:?}");
    assert_eq!(*before.last().unwrap(), 0);
    t.scroll(inkterm_term::Scroll::Bottom);
    let out_before = t.command_output(None).expect("last output");
    assert_eq!(out_before.start.col, 0);

    // Narrower: the 38-column output lines wrap; wider again: they unwrap.
    for cols in [20u16, 33, 80, 40] {
        t.resize(TermSize::new(6, cols));
        t.feed(b"");
        let seen = walk_up(&t, "$ run");
        assert!(
            seen.len() >= 10 && contiguous_down(&seen) && *seen.last().unwrap() == 0,
            "after resize to {cols} columns: {seen:?}"
        );
        t.scroll(inkterm_term::Scroll::Bottom);
        let out = t.command_output(None).expect("output after reflow");
        let ids = row_ids(&t);
        // The range text still starts at the last command's output.
        let first = ids.iter().position(|i| *i == out.start.line);
        assert!(first.is_some(), "output start visible at {cols} columns");
    }
}

// ---------- PTY: the shipped scripts ----------

fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/shell-integration")
        .join(name)
}

fn find_shell(name: &str) -> Option<PathBuf> {
    ["/bin", "/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"]
        .iter()
        .map(|d| Path::new(d).join(name))
        .find(|p| p.exists())
}

struct Session {
    events: Vec<TermEvent>,
    term: Terminal,
}

/// Runs `inputs` one by one in an interactive shell (each after the previous prompt was
/// marked), then `exit`. `None` if the shell is missing.
fn run_shell(shell: &str, args: &[&str], env: Vec<(String, String)>, inputs: &[&str]) -> Session {
    let program = find_shell(shell).expect("shell present");
    let mut command = vec![program.to_string_lossy().into_owned()];
    command.extend(args.iter().map(|s| (*s).to_owned()));
    let options = PtyOptions {
        command: Some(command),
        env,
        pane_id: 7,
        ..PtyOptions::default()
    };
    let t = Terminal::spawn(
        TermSize::new(30, 100),
        TerminalConfig::default(),
        &options,
        || {},
    )
    .expect("spawn");
    let mut events: Vec<TermEvent> = Vec::new();
    let start = Instant::now();
    let prompts = |events: &[TermEvent]| {
        kinds(events)
            .iter()
            .filter(|k| **k == PromptMarkKind::CommandStart)
            .count()
    };
    let dump = |t: &Terminal, events: &[TermEvent]| {
        let s = t.snapshot();
        let text: Vec<String> = (0..s.rows).map(|r| s.row_text(r)).collect();
        format!("{:?}\n{}", kinds(events), text.join("\n"))
    };
    let mut sent = 0;
    let all: Vec<&str> = inputs.iter().copied().chain(["exit"]).collect();
    loop {
        events.extend(t.take_events());
        if events.iter().any(|e| matches!(e, TermEvent::ChildExit(_))) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "timeout in {shell}: {}",
            dump(&t, &events)
        );
        if sent < all.len() && prompts(&events) > sent {
            t.write_input(format!("{}\n", all[sent]).as_bytes())
                .unwrap();
            sent += 1;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // Give the pane thread a moment to publish the final output.
    std::thread::sleep(Duration::from_millis(100));
    events.extend(t.take_events());
    Session { events, term: t }
}

/// A directory whose name has non-ASCII characters and a space, removed on drop.
fn temp_dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("inkterm-sh-{tag}-\u{e9}\u{20ac} d-"))
        .tempdir()
        .unwrap()
}

fn check_session(s: &Session, cwd: &Path) {
    use PromptMarkKind::{CommandEnd, CommandStart, OutputStart, PromptStart};
    let k = kinds(&s.events);
    let expected = [
        PromptStart,
        CommandStart,
        OutputStart,
        CommandEnd(Some(0)),
        PromptStart,
        CommandStart,
        OutputStart,
        CommandEnd(Some(1)),
        PromptStart,
        CommandStart,
        OutputStart,
        CommandEnd(Some(0)),
        PromptStart,
        CommandStart,
    ];
    assert_eq!(&k[..expected.len()], &expected, "{k:?}");
    let done = finished(&s.events);
    let statuses: Vec<Option<i32>> = done.iter().map(|d| d.0).collect();
    assert_eq!(statuses[..3], [Some(0), Some(1), Some(0)], "{statuses:?}");
    // OSC 7 carried the temp directory (a symlinked /var is resolved by the shell).
    let want = cwd.canonicalize().unwrap();
    let got = s.term.cwd().expect("OSC 7 cwd");
    assert_eq!(Path::new(&got.1).canonicalize().unwrap(), want, "{got:?}");
    // The failed command's prompt is flagged in the snapshot, the others are not.
    let snap = s.term.snapshot();
    let failed: Vec<bool> = snap
        .prompt_rows
        .iter()
        .filter(|r| r.kind == PromptMarkKind::PromptStart)
        .map(|r| r.failed)
        .collect();
    assert_eq!(failed.iter().filter(|f| **f).count(), 1, "{failed:?}");
    // `echo hello` is the last finished command; its output range is the `hello` row.
    let range = s.term.command_output(None).expect("output of echo hello");
    let row = (0..snap.rows)
        .find(|&r| snap.row_text(r) == "hello")
        .expect("hello row");
    assert_eq!(range.start.line, snap.lines[row].id);
    assert_eq!(range.end.line, snap.lines[row].id);
}

#[test]
fn zsh_script_marks_commands() {
    if find_shell("zsh").is_none() {
        eprintln!("skipped: zsh not installed");
        return;
    }
    let tmp = temp_dir("zsh");
    let dir = tmp.path().to_path_buf();
    std::fs::write(
        dir.join(".zshrc"),
        format!(
            "PS1='$ '\nHISTFILE=/dev/null\ncd '{}'\nsource '{}'\nsource '{}'\n",
            dir.display(),
            script("inkterm.zsh").display(),
            script("inkterm.zsh").display(),
        ),
    )
    .unwrap();
    let env = vec![("ZDOTDIR".to_owned(), dir.to_string_lossy().into_owned())];
    let s = run_shell("zsh", &["-i"], env, &["true", "false", "echo hello"]);
    check_session(&s, &dir);
    // Sourced twice, still one mark per prompt (checked by the exact sequence above).
}

#[test]
fn bash_script_marks_commands_and_keeps_prompt_command_and_status() {
    if find_shell("bash").is_none() {
        eprintln!("skipped: bash not installed");
        return;
    }
    let tmp = temp_dir("bash");
    let dir = tmp.path().to_path_buf();
    let rc = dir.join("rc");
    std::fs::write(
        &rc,
        format!(
            "PS1='[$?]\\$ '\nPROMPT_COMMAND='echo PCMARK'\ncd '{}'\nsource '{}'\nsource '{}'\n",
            dir.display(),
            script("inkterm.bash").display(),
            script("inkterm.bash").display(),
        ),
    )
    .unwrap();
    let rc_arg = rc.to_string_lossy().into_owned();
    let s = run_shell(
        "bash",
        &["--noprofile", "--rcfile", &rc_arg, "-i"],
        Vec::new(),
        &["true", "false", "echo hello"],
    );
    check_session(&s, &dir);
    let snap = s.term.snapshot();
    let text: String = (0..snap.rows)
        .map(|r| snap.row_text(r))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains("PCMARK"),
        "existing PROMPT_COMMAND still runs:\n{text}"
    );
    // The user's own prompt sees the failed status although PROMPT_COMMAND ran `echo`.
    assert!(text.contains("[1]$ "), "$? preserved:\n{text}");
}

#[test]
fn fish_script_marks_commands() {
    if find_shell("fish").is_none() {
        eprintln!("skipped: fish not installed");
        return;
    }
    let tmp = temp_dir("fish");
    let dir = tmp.path().to_path_buf();
    let cfg = dir.join("fish");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(
        cfg.join("config.fish"),
        format!(
            "function fish_prompt; printf '$ '; end\ncd '{}'\nsource '{}'\nsource '{}'\n",
            dir.display(),
            script("inkterm.fish").display(),
            script("inkterm.fish").display(),
        ),
    )
    .unwrap();
    let env = vec![(
        "XDG_CONFIG_HOME".to_owned(),
        dir.to_string_lossy().into_owned(),
    )];
    let s = run_shell("fish", &["-i"], env, &["true", "false", "echo hello"]);
    check_session(&s, &dir);
}

// ---------- OSC 7 emitters with hostile directory names (SEC-4, GHSA-2r63-vmw6-3m3c) ----------

/// Starts `shell` with the shipped script, `cd`s into `cwd` before the first prompt and runs
/// one command. `None` (skipped) when the shell is not installed.
fn session_in(shell: &str, cwd: &Path) -> Option<Session> {
    find_shell(shell)?;
    let tag = format!("{shell}-cfg");
    let cfg_tmp = temp_dir(&tag);
    let cfg = cfg_tmp.path().to_path_buf();
    let cd = cwd.to_string_lossy().into_owned();
    assert!(!cd.contains('\''), "the rc file quotes the path with '");
    let si = script(&format!("inkterm.{shell}"));
    let (args, env): (Vec<String>, Vec<(String, String)>) = match shell {
        "zsh" => {
            std::fs::write(
                cfg.join(".zshrc"),
                format!(
                    "PS1='$ '\nHISTFILE=/dev/null\ncd '{cd}'\nsource '{}'\n",
                    si.display()
                ),
            )
            .unwrap();
            (
                vec!["-i".into()],
                vec![("ZDOTDIR".into(), cfg.to_string_lossy().into_owned())],
            )
        }
        "bash" => {
            let rc = cfg.join("rc");
            std::fs::write(
                &rc,
                format!("PS1='\\$ '\ncd '{cd}'\nsource '{}'\n", si.display()),
            )
            .unwrap();
            (
                vec![
                    "--noprofile".into(),
                    "--rcfile".into(),
                    rc.to_string_lossy().into_owned(),
                    "-i".into(),
                ],
                Vec::new(),
            )
        }
        _ => {
            let fish = cfg.join("fish");
            std::fs::create_dir_all(&fish).unwrap();
            std::fs::write(
                fish.join("config.fish"),
                format!(
                    "function fish_prompt; printf '$ '; end\ncd '{cd}'\nsource '{}'\n",
                    si.display()
                ),
            )
            .unwrap();
            (
                vec!["-i".into()],
                vec![("XDG_CONFIG_HOME".into(), cfg.to_string_lossy().into_owned())],
            )
        }
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let s = run_shell_with(shell, &args, env, &["true"]);
    Some(s)
}

/// Like [`run_shell`], with `TERM_PROGRAM=Inkterm` (the scripts are inert without it).
fn run_shell_with(
    shell: &str,
    args: &[&str],
    mut env: Vec<(String, String)>,
    inputs: &[&str],
) -> Session {
    env.push(("TERM_PROGRAM".into(), "Inkterm".into()));
    run_shell(shell, args, env, inputs)
}

fn screen_text(t: &Terminal) -> String {
    let s = t.snapshot();
    (0..s.rows)
        .map(|r| s.row_text(r))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The OSC 7 emitters of the zsh, bash and fish scripts percent-encode a hostile directory
/// name. (a) A name with ESC, BEL, newline, a literal `\e` and `%`: the receiver refuses the
/// decoded control characters (no cwd event), no `Title` / `ClipboardStore` / `Cwd` event
/// appears, the OSC is not cut short (no tail of the name on the screen) and the next prompt
/// is still marked. (b) A name with `\e`, `%`, `$`, spaces and quotes but no control
/// character: the cwd event equals the path exactly.
#[test]
fn sh_osc7_hostile_directory_name_is_percent_encoded() {
    let mut ran = 0;
    for shell in ["zsh", "bash", "fish"] {
        if find_shell(shell).is_none() {
            eprintln!("skipped: {shell} not installed");
            continue;
        }
        ran += 1;
        let base_tmp = temp_dir(&format!("{shell}-hostile"));
        let base = base_tmp.path().to_path_buf();

        // (a) control characters in the name.
        let evil = base.join("a\x1b]0;PWNED\x07b\nc\\e%41%1b]52;c;ZXZpbA==\x07ZQTAIL");
        std::fs::create_dir_all(&evil).unwrap();
        let s = session_in(shell, &evil).expect("shell present");
        for e in &s.events {
            assert!(
                !matches!(
                    e,
                    TermEvent::Title(_) | TermEvent::ClipboardStore(..) | TermEvent::Cwd { .. }
                ),
                "{shell}: injected or accepted {e:?}"
            );
        }
        let text = screen_text(&s.term);
        assert!(
            !text.contains("ZQTAIL") && !text.contains("PWNED"),
            "{shell}:\n{text}"
        );
        assert!(
            kinds(&s.events).contains(&PromptMarkKind::CommandStart),
            "{shell}: prompt marks still arrive"
        );

        // (b) no control characters: the decoded path is exact.
        // The rc file quotes the path with `'`, so the name has none; every other shell
        // special character is present.
        let plain = base.join("sp ace \\e %41 $HOME `x` \"q\" \u{e9}\u{20ac}");
        std::fs::create_dir_all(&plain).unwrap();
        let s = session_in(shell, &plain).expect("shell present");
        let got = s
            .term
            .cwd()
            .unwrap_or_else(|| panic!("{shell}: no OSC 7 cwd"));
        assert_eq!(
            Path::new(&got.1).canonicalize().unwrap(),
            plain.canonicalize().unwrap(),
            "{shell}: {got:?}"
        );
        assert!(
            !s.events
                .iter()
                .any(|e| matches!(e, TermEvent::Title(_) | TermEvent::ClipboardStore(..)))
        );
    }
    assert!(ran > 0, "no shell available");
}
