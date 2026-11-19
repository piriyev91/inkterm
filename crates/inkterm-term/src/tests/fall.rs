//! T-FALL, engine side (SPEC 4.12, `docs/specs/clear-fall.md` section 5): when a full clear
//! of the primary screen produces a `ClearSnapshot`, and what it holds.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use crate::engine::Engine;
use crate::fall::{ClearSnapshot, DEFAULT_MAX_GLYPHS};
use crate::{
    CellFlags, PtyOptions, Scroll, Snapshot, TermEvent, TermSize, Terminal, TerminalConfig,
};

const LONG: Duration = Duration::from_secs(10);

/// A headless pane with the fall wanted and the pane armed by one input byte.
fn armed(rows: u16, cols: u16) -> Terminal {
    let t = Terminal::headless(TermSize::new(rows, cols), TerminalConfig::default());
    t.set_fall_wanted(true);
    t.write_input(b"x").expect("input");
    t
}

/// A headless pane with the fall wanted but not armed.
fn unarmed(rows: u16, cols: u16) -> Terminal {
    let t = Terminal::headless(TermSize::new(rows, cols), TerminalConfig::default());
    t.set_fall_wanted(true);
    t
}

/// Publishes and returns the clears delivered with that publish.
fn publish(t: &Terminal) -> Vec<ClearSnapshot> {
    let mut s = Snapshot::default();
    assert!(t.snapshot_into(&mut s), "publishing is held");
    s.full_clears
}

/// `rows` lines of `cols` letters each, written with absolute cursor positions.
fn fill(rows: u16, cols: u16) -> Vec<u8> {
    let mut data = Vec::new();
    for r in 1..=rows {
        data.extend_from_slice(format!("\x1b[{r};1H").as_bytes());
        data.extend(std::iter::repeat_n(
            b'a' + (r % 26) as u8,
            usize::from(cols),
        ));
    }
    data
}

fn letters(s: &ClearSnapshot) -> Vec<(u16, u16, char)> {
    s.glyphs
        .iter()
        .map(|g| (g.line, g.col, g.cell.ch))
        .collect()
}

#[test]
fn fall_excludes_alt_screen() {
    for mode in ["1049", "47", "1047"] {
        let t = armed(5, 20);
        t.feed(format!("\x1b[?{mode}h").as_bytes());
        t.feed(&fill(5, 20));
        t.feed(b"\x1b[2J");
        assert!(publish(&t).is_empty(), "alternate screen {mode}");
        t.feed(format!("\x1b[?{mode}l").as_bytes());
        assert!(publish(&t).is_empty(), "leaving {mode}");
    }
}

#[test]
fn fall_excludes_partial_clears() {
    let cases: &[(&str, &[u8])] = &[
        ("ED 0", b"\x1b[3;3H\x1b[J"),
        ("ED 0 explicit", b"\x1b[3;3H\x1b[0J"),
        ("ED 1", b"\x1b[3;3H\x1b[1J"),
        ("EL 0", b"\x1b[3;3H\x1b[K"),
        ("EL 1", b"\x1b[3;3H\x1b[1K"),
        ("EL 2", b"\x1b[3;3H\x1b[2K"),
        ("DECSEL", b"\x1b[3;3H\x1b[?2K"),
        ("DECSED", b"\x1b[?2J"),
        ("ECH", b"\x1b[3;3H\x1b[5X"),
        ("DL", b"\x1b[3;3H\x1b[2M"),
    ];
    for (name, seq) in cases {
        let t = armed(6, 20);
        t.feed(&fill(6, 20));
        t.feed(seq);
        assert!(publish(&t).is_empty(), "{name}");
    }
}

#[test]
fn fall_excludes_ed3_and_ris() {
    for (name, seq) in [
        ("ED 3", &b"\x1b[3J"[..]),
        ("RIS", b"\x1bc"),
        ("RIS then ED 2", b"\x1bc\x1b[2J"),
    ] {
        let t = armed(6, 20);
        t.feed(&fill(6, 20));
        t.feed(seq);
        assert!(publish(&t).is_empty(), "{name}");
    }
    // Clear Scrollback (Cmd+Option+K) goes through the same ED 3 path and keeps the screen.
    let t = armed(6, 20);
    t.feed(&fill(6, 20));
    t.clear_history();
    assert!(publish(&t).is_empty());
}

#[test]
fn fall_needs_arming() {
    let t = unarmed(5, 20);
    t.feed(&fill(5, 20));
    t.feed(b"\x1b[2J");
    assert!(publish(&t).is_empty(), "disarmed");
    // A PTY reply (DA1) does not arm the pane.
    t.feed(b"\x1b[c");
    assert!(!t.take_pty_output().is_empty(), "DA1 was answered");
    t.feed(&fill(5, 20));
    t.feed(b"\x1b[2J");
    assert!(publish(&t).is_empty(), "still disarmed after a reply");
    // Empty input does not arm either; one byte does, for good.
    t.write_input(b"").expect("input");
    t.feed(&fill(5, 20));
    t.feed(b"\x1b[2J");
    assert!(publish(&t).is_empty(), "empty input");
    t.write_input(b"x").expect("input");
    t.feed(&fill(5, 20));
    t.feed(b"\x1b[2J");
    assert_eq!(publish(&t).len(), 1, "armed");
}

#[test]
fn fall_off_by_default_and_switchable() {
    let t = Terminal::headless(TermSize::new(5, 20), TerminalConfig::default());
    t.write_input(b"x").expect("input");
    t.feed(&fill(5, 20));
    t.feed(b"\x1b[2J");
    assert!(publish(&t).is_empty(), "fall_wanted starts false");
    t.set_fall_wanted(true);
    t.feed(&fill(5, 20));
    t.feed(b"\x1b[2J");
    assert_eq!(publish(&t).len(), 1);
    t.set_fall_wanted(false);
    t.feed(&fill(5, 20));
    t.feed(b"\x1b[2J");
    assert!(publish(&t).is_empty());
}

#[test]
fn fall_empty_screen_emits_nothing() {
    let t = armed(5, 20);
    t.feed(b"\x1b[2J");
    assert!(publish(&t).is_empty());
    // Blanks and spaces only.
    t.feed(b"\x1b[3;3H    \x1b[2J");
    assert!(publish(&t).is_empty());
}

#[test]
fn fall_scrolled_back_emits_nothing() {
    let t = Terminal::headless(
        TermSize::new(5, 20),
        TerminalConfig {
            scrollback: 100,
            ..TerminalConfig::default()
        },
    );
    t.set_fall_wanted(true);
    t.write_input(b"x").expect("input");
    for i in 0..30 {
        t.feed(format!("line {i}\r\n").as_bytes());
    }
    t.scroll(Scroll::Lines(3));
    t.feed(b"\x1b[2J");
    assert!(publish(&t).is_empty(), "viewport scrolled back");
}

#[test]
fn fall_clear_command_bytes_are_one_trigger_any_split() {
    // ncurses `clear`: CSI H CSI 2 J CSI 3 J, delivered in every split.
    let seq = b"\x1b[H\x1b[2J\x1b[3J";
    for split in 0..=seq.len() {
        let t = armed(5, 20);
        t.feed(b"hello\r\nworld");
        t.feed(&seq[..split]);
        t.feed(&seq[split..]);
        let clears = publish(&t);
        assert_eq!(clears.len(), 1, "split {split}");
    }
    // One byte per feed.
    let t = armed(5, 20);
    t.feed(b"hello\r\nworld");
    for b in seq {
        t.feed(&[*b]);
    }
    assert_eq!(publish(&t).len(), 1);
}

#[test]
fn fall_snapshot_content() {
    let t = armed(8, 20);
    // Plain text, a wide CJK character, a combining mark, hidden text, a reverse cell, a
    // box-drawing character, trailing blanks; the cursor ends elsewhere.
    t.feed(
        "\x1b[1;1Hab\x1b[2;1H中x\x1b[3;1He\u{301}\x1b[4;1H\x1b[8mhid\x1b[0m\x1b[5;1H\x1b[7mR\x1b[0m\u{2500}  \x1b[6;1H"
            .as_bytes(),
    );
    // A sixel image does not become a glyph.
    t.feed(b"\x1b[7;10H\x1bPq\"1;1;4;6#0;2;100;0;0#0!4~\x1b\\");
    assert!(t.wait_images(LONG));
    let before = t.snapshot();
    t.feed(b"\x1b[2J");
    let clears = publish(&t);
    assert_eq!(clears.len(), 1);
    let c = &clears[0];
    assert_eq!((c.cols, c.lines), (20, 8));
    assert_eq!(
        letters(c),
        vec![
            (0, 0, 'a'),
            (0, 1, 'b'),
            (1, 0, '中'),
            (1, 2, 'x'),
            (2, 0, 'e'),
            (4, 0, 'R'),
            (4, 1, '\u{2500}'),
        ],
        "wide char once at its leading cell, no spacer, no hidden or blank cells"
    );
    assert!(
        c.glyphs
            .iter()
            .all(|g| g.line_id.screen == crate::Screen::Primary)
    );
    // The row ids are those of the screen rows before the erase.
    for g in &c.glyphs {
        assert_eq!(g.line_id, before.lines[usize::from(g.line)].id);
    }
    // The combining mark stays with its base through the snapshot's own zerowidth list.
    let e = c.glyphs.iter().find(|g| g.cell.ch == 'e').expect("e");
    assert_eq!(e.cell.zw_len, 1);
    assert_eq!(c.zerowidth[e.cell.zw_start as usize..][..1], ['\u{301}']);
    // Raw cells: the reverse cell keeps its flag and its unswapped colours.
    let r = c.glyphs.iter().find(|g| g.cell.ch == 'R').expect("R");
    assert!(r.cell.flags.contains(CellFlags::INVERSE));
    assert_eq!(
        r.cell.fg,
        crate::Color::Named(crate::NamedColor::Foreground)
    );
    assert_eq!(
        r.cell.bg,
        crate::Color::Named(crate::NamedColor::Background)
    );
    let wide = c.glyphs.iter().find(|g| g.cell.ch == '中').expect("wide");
    assert!(wide.cell.flags.contains(CellFlags::WIDE_CHAR));
}

#[test]
fn fall_snapshot_is_replaced_each_publish_and_snapshot_does_not_drain() {
    let t = armed(5, 20);
    t.feed(&fill(5, 20));
    t.feed(b"\x1b[2J");
    // `Terminal::snapshot()` neither drains nor fills the list.
    assert!(t.snapshot().full_clears.is_empty());
    let mut s = Snapshot::default();
    assert!(t.snapshot_into(&mut s));
    assert_eq!(s.full_clears.len(), 1);
    // The next publish replaces it (empty when there is none).
    assert!(t.snapshot_into(&mut s));
    assert!(s.full_clears.is_empty());
}

#[test]
fn fall_sync_output_delivers_at_esu() {
    // ESU ends the hold; the event comes with the publish after it, holding the text.
    let t = armed(5, 20);
    t.feed(b"\x1b[?2026hhello\x1b[2Jprompt");
    let mut s = Snapshot::default();
    assert!(!t.snapshot_into(&mut s), "publishing is held");
    assert!(s.full_clears.is_empty());
    assert!(!t.snapshot_into(&mut s));
    t.feed(b"\x1b[?2026l");
    assert!(t.snapshot_into(&mut s));
    assert_eq!(s.full_clears.len(), 1);
    let letters: String = s.full_clears[0].glyphs.iter().map(|g| g.cell.ch).collect();
    assert_eq!(letters, "hello", "the grid as drawn up to the clear");

    // No ESU: delivered at the 150 ms timeout.
    let t = armed(5, 20);
    t.feed(b"\x1b[?2026hhello\x1b[2Jprompt");
    assert!(!t.snapshot_into(&mut s));
    std::thread::sleep(crate::engine::SYNC_TIMEOUT + Duration::from_millis(60));
    assert!(t.snapshot_into(&mut s));
    assert_eq!(s.full_clears.len(), 1);
}

#[test]
fn fall_cap_drops_top_rows() {
    // 200x60 full screen, cap 4000: the bottom 20 rows (4000 glyphs), whole rows only.
    let t = armed(60, 200);
    t.feed(&fill(60, 200));
    t.feed(b"\x1b[2J");
    let clears = publish(&t);
    assert_eq!(clears.len(), 1);
    let c = &clears[0];
    assert_eq!(c.glyphs.len(), 4000);
    assert_eq!(c.glyphs.first().map(|g| g.line), Some(40));
    assert_eq!(c.glyphs.last().map(|g| g.line), Some(59));

    // A cap that is not a multiple of the row width drops one more whole row.
    let t = armed(60, 200);
    t.set_fall_max_glyphs(3999);
    t.feed(&fill(60, 200));
    t.feed(b"\x1b[2J");
    let c = &publish(&t)[0];
    assert_eq!(c.glyphs.len(), 3800);
    assert_eq!(c.glyphs.first().map(|g| g.line), Some(41));

    // Sparse rows: the kept block is the longest bottom run that fits.
    let t = armed(6, 10);
    t.set_fall_max_glyphs(12);
    t.feed(b"\x1b[1;1HAAAAAAAAAA\x1b[2;1HBBBBBBBBBB\x1b[4;1HCC\x1b[6;1HDDDDDDDDDD");
    t.feed(b"\x1b[2J");
    let c = &publish(&t)[0];
    let rows: Vec<u16> = c.glyphs.iter().map(|g| g.line).collect();
    assert_eq!(rows.iter().copied().min(), Some(3));
    assert_eq!(c.glyphs.len(), 12);

    // A single row larger than the cap leaves nothing: no event.
    let t = armed(2, 200);
    t.set_fall_max_glyphs(100);
    t.feed(&fill(2, 200));
    t.feed(b"\x1b[2J");
    assert!(publish(&t).is_empty());
    assert_eq!(DEFAULT_MAX_GLYPHS, 4000);
}

/// An engine with the fall wanted and the clock started at `t0`.
fn engine(t0: Instant) -> Engine {
    let e = Engine::new(TermSize::new(5, 20), TerminalConfig::default());
    e.fall_control().set_wanted(true);
    e.fall_control().note_input(t0);
    e
}

fn run(e: &mut Engine, bytes: &[u8], at: Instant) -> Vec<ClearSnapshot> {
    let mut out = Vec::new();
    e.advance(bytes, at, &mut out);
    let mut clears = Vec::new();
    e.drain_clears(&mut clears);
    clears
}

#[test]
fn fall_storm_guard() {
    let t0 = Instant::now();
    let mut e = engine(t0);
    let redraw = fill(5, 20);
    let mut events = Vec::new();
    for i in 0..5_u64 {
        let at = t0 + Duration::from_millis(100 * i);
        run(&mut e, &redraw, at);
        events.push(run(&mut e, b"\x1b[2J", at).len());
    }
    assert_eq!(events, [1, 1, 0, 0, 0], "two per rolling 2 s");
    // After 2 s of quiet (counted from the second trigger) the next one triggers.
    let at = t0 + Duration::from_millis(100) + Duration::from_secs(2);
    run(&mut e, &redraw, at);
    assert_eq!(run(&mut e, b"\x1b[2J", at).len(), 1);
    // Rolling window: the oldest trigger (t0 + 0.1 s) is just out of it, so one more passes,
    // then the window holds two again and the next is suppressed.
    let at2 = at + Duration::from_millis(10);
    run(&mut e, &redraw, at2);
    assert_eq!(run(&mut e, b"\x1b[2J", at2).len(), 1);
    let at3 = at + Duration::from_millis(20);
    run(&mut e, &redraw, at3);
    assert!(run(&mut e, b"\x1b[2J", at3).is_empty());
    // A suppressed clear still erases: the screen is blank afterwards.
    assert!(run(&mut e, b"\x1b[2J", at + Duration::from_secs(5)).is_empty());
}

#[test]
fn fall_serial_counts_triggers() {
    let t0 = Instant::now();
    let mut e = engine(t0);
    for i in 0..2_u64 {
        let at = t0 + Duration::from_secs(3 * i);
        run(&mut e, &fill(5, 20), at);
        let c = run(&mut e, b"\x1b[2J", at);
        assert_eq!(c[0].serial, i);
    }
}

#[test]
fn fall_user_caused_window_is_one_second() {
    let text = fill(5, 20);
    // 0.9 s after the input: user-caused.
    let t0 = Instant::now();
    let mut e = engine(t0);
    run(&mut e, &text, t0);
    let at = t0 + Duration::from_millis(900);
    let c = run(&mut e, b"\x1b[2J", at);
    assert!(c[0].user_caused);
    // 1.1 s after the input: a program-written clear, still delivered.
    let mut e = engine(t0);
    run(&mut e, &text, t0);
    let at = t0 + Duration::from_millis(1100);
    let c = run(&mut e, b"\x1b[2J", at);
    assert_eq!(c.len(), 1);
    assert!(!c[0].user_caused);
    // Later input counts again.
    e.fall_control().note_input(at);
    run(&mut e, &text, at + Duration::from_secs(3));
    let c = run(
        &mut e,
        b"\x1b[2J",
        at + Duration::from_secs(3) + Duration::from_millis(0),
    );
    assert!(!c[0].user_caused, "input 3 s ago");
    // No input at all: not user-caused (an armed pane always has some, so use a fresh one).
    let e2 = Engine::new(TermSize::new(5, 20), TerminalConfig::default());
    assert!(!e2.fall_control().user_caused(t0));
}

#[test]
fn fall_pending_list_is_bounded_when_nobody_publishes() {
    let t0 = Instant::now();
    let mut e = engine(t0);
    let mut out = Vec::new();
    for i in 0..40_u64 {
        let at = t0 + Duration::from_secs(3 * i);
        e.advance(&fill(5, 20), at, &mut out);
        e.advance(b"\x1b[2J", at, &mut out);
    }
    let mut clears = Vec::new();
    e.drain_clears(&mut clears);
    assert_eq!(clears.len(), crate::fall::PENDING_MAX);
    assert_eq!(clears.last().map(|c| c.serial), Some(39), "newest kept");
}

// ---- real PTY ----

fn spawn(script: &str, size: TermSize, home: &std::path::Path) -> Terminal {
    let options = PtyOptions {
        command: Some(vec!["/bin/sh".into(), "-c".into(), script.into()]),
        pane_id: 7,
        env: vec![
            ("HOME".into(), home.to_string_lossy().into_owned()),
            ("TMPDIR".into(), home.to_string_lossy().into_owned()),
        ],
        ..PtyOptions::default()
    };
    let t = Terminal::spawn(size, TerminalConfig::default(), &options, || {}).expect("spawn");
    t.set_fall_wanted(true);
    t
}

fn temp_home(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("inkterm-fall-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// Publishes repeatedly for `span`, collecting every clear delivered.
fn collect(t: &Terminal, span: Duration, stop_after_first: bool) -> Vec<ClearSnapshot> {
    let end = Instant::now() + span;
    let mut s = Snapshot::default();
    let mut all = Vec::new();
    while Instant::now() < end {
        if t.snapshot_into(&mut s) {
            all.append(&mut s.full_clears);
            if stop_after_first && !all.is_empty() {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    all
}

/// Waits for the child's OSC 0 "ready" title, so the tty is configured before input arrives.
fn wait_ready(t: &Terminal) {
    let end = Instant::now() + LONG;
    while Instant::now() < end {
        if t.take_events()
            .iter()
            .any(|e| matches!(e, TermEvent::Title(s) if s == "ready"))
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("child never became ready");
}

#[test]
fn fall_pty_ed2_emits_one_event() {
    let home = temp_home("ed2");
    let t = spawn(
        "stty -echo; printf '\\033]0;ready\\007'; read x; printf 'hello\\nworld'; printf '\\033[2J'; sleep 1",
        TermSize::new(10, 40),
        &home,
    );
    wait_ready(&t);
    t.write_input(b"\n").expect("input");
    let first = collect(&t, Duration::from_secs(2), true);
    assert_eq!(first.len(), 1, "exactly one event within 2 s");
    let more = collect(&t, Duration::from_millis(500), false);
    assert!(more.is_empty(), "none in the next 500 ms");
    let c = &first[0];
    let want: Vec<(u16, u16, char)> = "hello"
        .chars()
        .enumerate()
        .map(|(i, ch)| (0, i as u16, ch))
        .chain("world".chars().enumerate().map(|(i, ch)| (1, i as u16, ch)))
        .collect();
    assert_eq!(letters(c), want);
    assert!(c.user_caused);
    let def = crate::Cell::default();
    for g in &c.glyphs {
        assert_eq!(
            (g.cell.fg, g.cell.bg, g.cell.flags),
            (def.fg, def.bg, def.flags)
        );
    }
    let ids: Vec<_> = c.glyphs.iter().map(|g| g.line_id).collect();
    assert_eq!(ids[0], ids[4], "one id per row");
    assert_eq!(ids[5], ids[9]);
    assert_ne!(ids[0], ids[5]);
    drop(t);
    let _ = std::fs::remove_dir_all(&home);
}

/// The bytes of terminfo `clear` for xterm-256color, as the test reads them from `infocmp`.
fn clear_bytes() -> Vec<u8> {
    let out = std::process::Command::new("/usr/bin/infocmp")
        .args(["-1x", "xterm-256color"])
        .env("TERM", "xterm-256color")
        .output()
        .expect("infocmp");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut bytes = Vec::new();
    for key in ["clear=", "E3="] {
        let line = text
            .lines()
            .find_map(|l| l.trim().strip_prefix(key))
            .unwrap_or_else(|| panic!("no {key} in infocmp output"));
        bytes.extend(line.trim_end_matches(',').replace("\\E", "\x1b").bytes());
    }
    assert!(
        bytes.windows(4).any(|w| w == b"\x1b[2J"),
        "clear holds CSI 2 J: {bytes:?}"
    );
    bytes
}

#[test]
fn fall_pty_clear_command_is_one_trigger() {
    let home = temp_home("clear");
    let bytes = clear_bytes();
    // The real `clear` binary.
    let t = spawn(
        "stty -echo; printf '\\033]0;ready\\007'; read x; printf 'hello\\nworld'; clear; sleep 1",
        TermSize::new(10, 40),
        &home,
    );
    wait_ready(&t);
    t.write_input(b"\n").expect("input");
    let got = collect(&t, Duration::from_secs(3), true);
    assert_eq!(got.len(), 1, "clear");
    assert!(collect(&t, Duration::from_millis(500), false).is_empty());
    drop(t);

    // The same bytes, one byte per write.
    let octal = bytes.iter().fold(String::new(), |mut acc, b| {
        let _ = write!(acc, "\\{b:03o}");
        acc
    });
    let script = format!(
        "stty -echo; printf '\\033]0;ready\\007'; read x; printf 'hello\\nworld'; \
         for o in $(printf '{octal}' | od -An -v -to1); do printf \"\\\\$o\"; sleep 0.01; done; \
         sleep 1"
    );
    let t = spawn(&script, TermSize::new(10, 40), &home);
    wait_ready(&t);
    t.write_input(b"\n").expect("input");
    let got = collect(&t, Duration::from_secs(5), true);
    assert_eq!(got.len(), 1, "one byte per write");
    assert!(collect(&t, Duration::from_millis(500), false).is_empty());
    drop(t);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn fall_program_clear_triggers() {
    let home = temp_home("program");
    let t = spawn(
        "stty -echo; printf '\\033]0;ready\\007'; read x; sleep 1.5; printf 'built ok'; printf '\\033[2J'; sleep 1",
        TermSize::new(10, 40),
        &home,
    );
    wait_ready(&t);
    t.write_input(b"\n").expect("input");
    let got = collect(&t, Duration::from_secs(6), true);
    assert_eq!(
        got.len(),
        1,
        "a program-written clear after arming triggers (OQ-FX-1)"
    );
    assert!(!got[0].user_caused, "1.5 s after the input");
    let text: String = got[0].glyphs.iter().map(|g| g.cell.ch).collect();
    assert_eq!(text, "builtok");
    drop(t);
    let _ = std::fs::remove_dir_all(&home);
}
