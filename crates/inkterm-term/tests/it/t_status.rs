//! T-ACT `t_status`: OSC 7501 through the public `Terminal` (docs/specs/ai-motion.md FR-PS-1..3):
//! the reply and its order, the events, the lifetime of the records and the replay to a mirror.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use inkterm_term::{ProgramState, ProgramStatus, TermEvent, TermSize, Terminal, TerminalConfig};

const REPLY: &[u8] =
    b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";

fn term() -> Terminal {
    Terminal::headless(TermSize::new(6, 40), TerminalConfig::default())
}

fn report(body: &str) -> String {
    format!("\x1b]7501;{body}\x1b\\")
}

fn statuses(t: &Terminal) -> Vec<Option<ProgramStatus>> {
    t.take_events()
        .into_iter()
        .filter_map(|e| match e {
            TermEvent::ProgramStatus(s) => Some(s),
            _ => None,
        })
        .collect()
}

/// The states of the events since the last call (`None`: no record left).
fn states(t: &Terminal) -> Vec<Option<ProgramState>> {
    statuses(t)
        .iter()
        .map(|s| s.as_ref().map(|s| s.state))
        .collect()
}

/// The way out of a mirror: nothing may ever be written to it.
struct NoOutput;

impl std::io::Write for NoOutput {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        panic!("a mirror wrote {bytes:?}");
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn the_query_is_answered_before_device_attributes() {
    let t = term();
    t.feed(b"\x1b]7501;?\x1b\\\x1b[c");
    let out = t.take_pty_output();
    assert!(
        out.starts_with(REPLY),
        "{:?}",
        String::from_utf8_lossy(&out)
    );
    assert!(
        out[REPLY.len()..].starts_with(b"\x1b[?"),
        "then the DA reply"
    );
    // BEL ends it too; nothing is printed and no event is sent.
    t.feed(b"\x1b]7501;?\x07");
    assert_eq!(t.take_pty_output(), REPLY);
    assert_eq!(statuses(&t), []);
    assert_eq!(t.snapshot().row_text(0), "");
}

#[test]
fn reports_become_events() {
    let t = term();
    t.feed(report("state=working:app=claude-code:msg=b2s=").as_bytes());
    let got = statuses(&t);
    assert_eq!(got.len(), 1);
    let s = got[0].as_ref().unwrap();
    assert_eq!(
        (s.state, s.app.as_deref()),
        (ProgramState::Working, Some("claude-code"))
    );
    assert!(!s.replayed);
    // A discarded report changes nothing; a split one is one report.
    t.feed(report("state=done:msg=!!:title=YQpi").as_bytes());
    assert_eq!(states(&t), []);
    t.feed(b"\x1b]7501;state=blo");
    t.feed(b"cked:kind=question\x07");
    assert_eq!(states(&t), [Some(ProgramState::Blocked)]);
    t.feed(report("state=clear").as_bytes());
    assert_eq!(states(&t), [None]);
    assert!(t.take_pty_output().is_empty(), "reports are never answered");
}

#[test]
fn the_sequence_limit_is_4096_bytes() {
    let t = term();
    let of = |len: usize| {
        let head = "state=done:x=";
        report(&format!("{head}{}", "a".repeat(len - report(head).len())))
    };
    assert_eq!(of(4096).len(), 4096);
    t.feed(of(4097).as_bytes());
    assert_eq!(states(&t), []);
    t.feed(of(4096).as_bytes());
    assert_eq!(states(&t), [Some(ProgramState::Done)]);
    assert_eq!(t.snapshot().row_text(0), "");
}

#[test]
fn records_end_with_the_prompt_and_with_ris() {
    let t = Terminal::headless(
        TermSize::new(6, 40),
        TerminalConfig {
            prompt_marks: false,
            ..TerminalConfig::default()
        },
    );
    t.feed(report("state=done:id=a").as_bytes());
    t.feed(report("state=working").as_bytes());
    // The alternate screen and a soft reset keep them, the end of a command too.
    t.feed(b"\x1b[?1049h\x1b[!p\x1b[?1049l\x1b]133;D;0\x07");
    assert_eq!(
        states(&t),
        [Some(ProgramState::Done), Some(ProgramState::Working)]
    );
    // The next prompt drops what was running, with prompt marks off as well.
    t.feed(b"\x1b]133;A\x07");
    assert_eq!(states(&t), [Some(ProgramState::Done)]);
    t.feed(b"\x1bc");
    assert_eq!(states(&t), [None]);
}

#[test]
fn a_replay_carries_the_status_to_a_mirror() {
    let size = TermSize::new(6, 40);
    let server = term();
    let mirror = Terminal::mirror(size, TerminalConfig::default(), NoOutput, || {});
    let attach = || {
        mirror.begin_replay(size);
        mirror.feed(&server.replay());
        mirror.end_replay();
    };
    server.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07claude\r\n\x1b]133;C\x07");
    server.feed(report("state=working:app=claude-code").as_bytes());
    attach();
    let got = statuses(&mirror);
    let s = got.last().unwrap().clone().expect("known after the replay");
    assert_eq!((s.state, s.replayed), (ProgramState::Working, true));
    // Live again: a new report has a new serial and is not replayed.
    mirror.feed(report("state=done").as_bytes());
    let live = statuses(&mirror).pop().flatten().unwrap();
    assert!(live.serial > s.serial && !live.replayed);
    // The server's records are gone: the next replay clears the mirror's.
    server.feed(report("state=clear").as_bytes());
    attach();
    assert_eq!(states(&mirror).last(), Some(&None));
    // A mirror never answers the query (its output panics on a write).
    mirror.feed(b"\x1b]7501;?\x1b\\");
}

/// The end of a replay wakes the pane also when no program reported anything: it has to draw the
/// engine that took the old one's place.
#[test]
fn a_replay_without_a_status_wakes_the_pane() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let size = TermSize::new(6, 40);
    let woken = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&woken);
    let mirror = Terminal::mirror(size, TerminalConfig::default(), NoOutput, move || {
        count.fetch_add(1, Ordering::SeqCst);
    });
    let server = term();
    server.feed(b"$ ls\r\n");
    mirror.begin_replay(size);
    mirror.feed(&server.replay());
    let _ = mirror.snapshot();
    let before = woken.load(Ordering::SeqCst);
    mirror.end_replay();
    assert!(woken.load(Ordering::SeqCst) > before);
    assert!(statuses(&mirror).is_empty());
}
