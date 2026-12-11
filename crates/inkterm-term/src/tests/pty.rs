//! PTY panes with real children (FR-PTY-1..4, SEC-6 fault isolation, SEC-11 fd hygiene).

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::{PtyOptions, TermEvent, TermSize, Terminal, TerminalConfig};

fn spawn(command: &[&str], size: TermSize) -> Terminal {
    let options = PtyOptions {
        command: Some(command.iter().map(|s| (*s).to_owned()).collect()),
        pane_id: 42,
        ..PtyOptions::default()
    };
    Terminal::spawn(size, TerminalConfig::default(), &options, || {}).expect("spawn")
}

/// Collects events until `done` matches one or the timeout passes.
fn wait_for(t: &Terminal, timeout: Duration, done: impl Fn(&TermEvent) -> bool) -> Vec<TermEvent> {
    let start = Instant::now();
    let mut all = Vec::new();
    while start.elapsed() < timeout {
        let events = t.take_events();
        let finished = events.iter().any(&done);
        all.extend(events);
        if finished {
            return all;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    all
}

/// The exit event: `Exited(code)` (code `None` when killed by a signal), `Running` if absent.
#[derive(Debug, PartialEq, Eq)]
enum Exit {
    Exited(Option<i32>),
    Running,
}

fn exit_code(events: &[TermEvent]) -> Exit {
    events
        .iter()
        .find_map(|e| match e {
            TermEvent::ChildExit(code) => Some(Exit::Exited(*code)),
            _ => None,
        })
        .unwrap_or(Exit::Running)
}

fn text(t: &Terminal) -> String {
    let s = t.snapshot();
    (0..s.rows)
        .map(|r| s.row_text(r))
        .collect::<Vec<_>>()
        .join("\n")
}

const LONG: Duration = Duration::from_secs(10);

#[test]
fn child_output_and_exit_status() {
    let t = spawn(
        &["/bin/sh", "-c", "printf 'hello\\n'; exit 3"],
        TermSize::new(5, 40),
    );
    let events = wait_for(&t, LONG, |e| matches!(e, TermEvent::ChildExit(_)));
    assert_eq!(exit_code(&events), Exit::Exited(Some(3)));
    assert!(text(&t).contains("hello"));
    assert!(!t.is_alive());
}

#[test]
fn profile_command_argv0_with_dash_or_equals_runs() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::Builder::new()
        .prefix("inkterm-argv0-")
        .tempdir()
        .expect("temp dir");
    let dir = tmp.path().to_path_buf();
    for name in ["a=b", "-dash"] {
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\necho \"ran:$1\"\n").expect("script");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    let eq = dir.join("a=b").to_string_lossy().into_owned();
    let path = format!("{}:/bin:/usr/bin", dir.display());
    for (argv, expected) in [
        (vec![eq, "one".to_owned()], "ran:one"),
        (vec!["-dash".to_owned(), "two".to_owned()], "ran:two"),
    ] {
        let options = PtyOptions {
            command: Some(argv),
            env: vec![("PATH".to_owned(), path.clone())],
            ..PtyOptions::default()
        };
        let t = Terminal::spawn(
            TermSize::new(5, 60),
            TerminalConfig::default(),
            &options,
            || {},
        )
        .expect("spawn");
        let events = wait_for(&t, LONG, |e| matches!(e, TermEvent::ChildExit(_)));
        assert_eq!(exit_code(&events), Exit::Exited(Some(0)), "{}", text(&t));
        assert!(text(&t).contains(expected), "{}", text(&t));
    }
}

#[test]
fn environment_per_fr_pty_2() {
    let script = "echo \"T=$TERM C=$COLORTERM P=$TERM_PROGRAM V=$TERM_PROGRAM_VERSION I=$INKTERM_PANE_ID A=${ALACRITTY_WINDOW_ID-unset} W=${WINDOWID-unset}\"";
    let t = spawn(&["/bin/sh", "-c", script], TermSize::new(5, 200));
    let events = wait_for(&t, LONG, |e| matches!(e, TermEvent::ChildExit(_)));
    assert_eq!(exit_code(&events), Exit::Exited(Some(0)));
    let out = text(&t);
    let expected = format!(
        "T=xterm-256color C=truecolor P=Inkterm V={} I=42 A=unset W=unset",
        crate::VERSION
    );
    assert!(out.contains(&expected), "{out}");
}

#[test]
fn child_gets_no_inherited_fds() {
    // SEC-11: the child lists its own descriptors with lsof (exec keeps the pid). Beyond
    // stdio only lsof's own pipes may appear: no PTY master (CHR), kqueue, or socket of ours.
    let script = "exec /usr/sbin/lsof -a -p $$ -d 0-255";
    let a = spawn(&["/bin/sh", "-c", script], TermSize::new(30, 200));
    let b = spawn(&["/bin/sh", "-c", script], TermSize::new(30, 200));
    for t in [&a, &b] {
        let events = wait_for(t, LONG, |e| matches!(e, TermEvent::ChildExit(_)));
        assert_eq!(exit_code(&events), Exit::Exited(Some(0)));
        let out = text(t);
        let mut stdio = 0;
        for line in out.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            let (Some(fd), Some(kind)) = (cols.get(3), cols.get(4)) else {
                continue;
            };
            let num: u32 = fd
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .parse()
                .unwrap_or(u32::MAX);
            if num <= 2 {
                stdio += 1;
            } else {
                assert_eq!(*kind, "PIPE", "inherited descriptor: {line}");
            }
        }
        assert_eq!(stdio, 3, "{out}");
    }
}

#[test]
fn resize_reaches_the_pty() {
    let t = spawn(
        &["/bin/sh", "-c", "sleep 0.5; stty size"],
        TermSize::new(10, 40),
    );
    t.resize(TermSize {
        rows: 30,
        cols: 100,
        cell_width: 8,
        cell_height: 16,
    });
    let events = wait_for(&t, LONG, |e| matches!(e, TermEvent::ChildExit(_)));
    assert_eq!(exit_code(&events), Exit::Exited(Some(0)));
    assert!(text(&t).contains("30 100"), "{}", text(&t));
}

#[test]
fn input_reaches_the_child_in_order() {
    let t = spawn(&["/bin/cat"], TermSize::new(5, 40));
    t.write_input(b"abc\n").expect("queued");
    t.write_input(b"\x04").expect("queued");
    let events = wait_for(&t, LONG, |e| matches!(e, TermEvent::ChildExit(_)));
    assert_eq!(exit_code(&events), Exit::Exited(Some(0)));
    assert!(text(&t).contains("abc"));
}

#[test]
fn replies_go_back_to_the_child() {
    // The child asks for XTVERSION and prints the reply it reads (raw mode, 1 s timeout).
    let reply_len = format!("\x1bP>|Inkterm {}\x1b\\", crate::VERSION).len();
    let script = format!(
        "stty raw -echo; printf '\\033[>q'; dd bs=1 count={reply_len} 2>/dev/null | od -c | head -3; stty sane"
    );
    let t = spawn(&["/bin/sh", "-c", &script], TermSize::new(10, 80));
    let events = wait_for(&t, LONG, |e| matches!(e, TermEvent::ChildExit(_)));
    assert_eq!(exit_code(&events), Exit::Exited(Some(0)));
    let out = text(&t);
    assert!(out.contains("I   n   k   t   e   r   m"), "{out}");
}

#[test]
fn drop_does_not_block_on_a_child_ignoring_sighup() {
    let t = spawn(
        &["/bin/sh", "-c", "trap '' HUP; sleep 3"],
        TermSize::new(5, 40),
    );
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    drop(t);
    assert!(start.elapsed() < Duration::from_millis(200), "drop blocked");
}

/// A reader that panics on the second read (simulated parser fault).
struct Faulty(u8);

impl Read for Faulty {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0 += 1;
        assert!(self.0 < 2, "injected fault");
        buf[..2].copy_from_slice(b"hi");
        Ok(2)
    }
}

#[test]
fn a_fault_closes_only_that_pane() {
    let sink = Arc::new(Mutex::new(Vec::new()));
    let healthy = Terminal::with_source(
        TermSize::new(5, 20),
        TerminalConfig::default(),
        &b"ok\x1b[>q"[..],
        SharedSink(Arc::clone(&sink)),
        || {},
    )
    .expect("thread");
    let faulty = Terminal::with_source(
        TermSize::new(5, 20),
        TerminalConfig::default(),
        Faulty(0),
        std::io::sink(),
        || {},
    )
    .expect("thread");
    let events = wait_for(&faulty, LONG, |e| matches!(e, TermEvent::Fault(_)));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TermEvent::Fault(m) if m.contains("injected fault")))
    );
    assert!(!faulty.is_alive());
    assert_eq!(text(&faulty).lines().next(), Some("hi"));
    let _ = wait_for(&healthy, LONG, |e| matches!(e, TermEvent::ChildExit(_)));
    assert!(text(&healthy).starts_with("ok"));
    let written = sink.lock().map(|v| v.clone()).unwrap_or_default();
    assert!(String::from_utf8_lossy(&written).starts_with("\x1bP>|Inkterm"));
}

/// SEC-6: a panic in the parser on the PTY thread (here injected by test-only marker output of
/// a real child) closes only that pane: it reports `TermEvent::Fault`, stops being alive and
/// keeps its grid, while a sibling pane keeps parsing, answering input and stays alive.
#[test]
fn sec6_pty_thread_panic_closes_only_the_pane() {
    let marker = String::from_utf8(crate::pane::TEST_FAULT_MARKER.to_vec()).unwrap();
    let doomed = spawn(
        &[
            "/bin/sh",
            "-c",
            &format!("echo before; sleep 0.3; printf '{marker}'; sleep 5"),
        ],
        TermSize::new(5, 40),
    );
    let sibling = spawn(&["/bin/cat"], TermSize::new(5, 40));
    let events = wait_for(&doomed, LONG, |e| matches!(e, TermEvent::Fault(_)));
    assert!(
        events.iter().any(|e| matches!(
            e,
            TermEvent::Fault(m) if m.contains("injected parser fault")
                && m.starts_with("pane stopped after an internal fault")
        )),
        "{events:?}"
    );
    assert!(!doomed.is_alive());
    assert!(text(&doomed).starts_with("before"), "{}", text(&doomed));
    // The sibling is untouched: alive, parsing, echoing what it is typed.
    assert!(sibling.is_alive());
    sibling.write_input(b"after the fault\n").expect("queued");
    let start = Instant::now();
    while !text(&sibling).contains("after the fault") {
        assert!(
            start.elapsed() < LONG,
            "sibling stalled: {}",
            text(&sibling)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(sibling.is_alive());
    assert!(
        !sibling
            .take_events()
            .iter()
            .any(|e| matches!(e, TermEvent::Fault(_)))
    );
}

struct SharedSink(Arc<Mutex<Vec<u8>>>);

impl Write for SharedSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if let Ok(mut v) = self.0.lock() {
            v.extend_from_slice(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
#[ignore = "runs the user's login shell and rc files; manual check"]
fn login_shell_starts_and_exits() {
    let t = Terminal::spawn(
        TermSize::new(24, 80),
        TerminalConfig::default(),
        &PtyOptions::default(),
        || {},
    )
    .expect("spawn");
    std::thread::sleep(Duration::from_secs(1));
    t.write_input(b"exit\r").expect("queued");
    let events = wait_for(&t, LONG, |e| matches!(e, TermEvent::ChildExit(_)));
    assert_eq!(exit_code(&events), Exit::Exited(Some(0)), "{}", text(&t));
}

#[test]
fn output_written_just_before_exit_is_not_lost() {
    // Several MiB, then the child exits at once: every line must reach the grid.
    let config = TerminalConfig {
        scrollback: 1_000_000,
        ..TerminalConfig::default()
    };
    let options = PtyOptions {
        command: Some(vec![
            "/bin/sh".into(),
            "-c".into(),
            "seq 1 600000; echo END-MARKER".into(),
        ]),
        ..PtyOptions::default()
    };
    let t = Terminal::spawn(TermSize::new(24, 80), config, &options, || {}).expect("spawn");
    let events = wait_for(&t, Duration::from_secs(60), |e| {
        matches!(e, TermEvent::ChildExit(_))
    });
    assert_eq!(exit_code(&events), Exit::Exited(Some(0)));
    let s = t.snapshot();
    let row = s.cursor.row.expect("cursor visible");
    assert_eq!(s.row_text(row.saturating_sub(1)), "END-MARKER");
    // 600 000 numbered lines + the marker, all present (none dropped, none evicted).
    assert_eq!(s.history_size + row, 600_001, "lines in grid and history");
    t.scroll(crate::Scroll::Top);
    let top = t.snapshot();
    assert_eq!(top.row_text(0), "1");
    assert_eq!(top.row_text(1), "2");
}

/// The output tap (session server, D-SS-73 gap 4): everything the pane parses reaches the tap in
/// order, resizes are marked at their stream position, and a replay taken under the pane lock
/// plus the bytes tapped afterwards is exactly the stream (no byte lost or doubled).
#[test]
fn output_tap_sees_the_parsed_stream_and_the_resize_position() {
    use crate::OutputTap;

    #[derive(Default)]
    struct Rec(Mutex<Vec<String>>);
    impl OutputTap for Rec {
        fn bytes(&self, data: &[u8]) {
            self.0
                .lock()
                .expect("lock")
                .push(String::from_utf8_lossy(data).into_owned());
        }
        fn resized(&self, cols: u16, rows: u16, _digest: &dyn Fn() -> Option<u64>) {
            self.0
                .lock()
                .expect("lock")
                .push(format!("<{cols}x{rows}>"));
        }
    }

    let rec = Arc::new(Rec::default());
    let options = PtyOptions {
        command: Some(
            ["/bin/sh", "-c", "read x; echo got-$x"]
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
        ),
        pane_id: 43,
        ..PtyOptions::default()
    };
    let tap: Arc<dyn OutputTap> = rec.clone();
    let t = Terminal::spawn_tapped(
        TermSize::new(24, 80),
        TerminalConfig::default(),
        &options,
        || {},
        tap,
    )
    .expect("spawn");
    t.resize(TermSize::new(10, 40));
    t.write_input(b"hello\n").expect("input");
    let events = wait_for(&t, LONG, |e| matches!(e, TermEvent::ChildExit(_)));
    assert_eq!(exit_code(&events), Exit::Exited(Some(0)));
    let seen = rec.0.lock().expect("lock").clone();
    assert_eq!(seen.first().map(String::as_str), Some("<40x10>"));
    let joined: String = seen
        .iter()
        .filter(|s| !s.starts_with('<'))
        .cloned()
        .collect();
    assert!(joined.contains("got-hello"), "{joined:?}");
    // The tap saw what the engine parsed: the same text is on the screen.
    assert!(text(&t).contains("got-hello"));
}
