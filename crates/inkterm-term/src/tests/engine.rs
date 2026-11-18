//! Engine behaviour through the headless `Terminal`: reports, modes, side stores, SEC-1,
//! SEC-6, synchronized output.

use std::time::{Duration, Instant};

use super::{headless, headless_with_history, replies, screen_text};
use crate::engine::{Engine, Output, SYNC_TIMEOUT};
use crate::{
    Damage, ImageProtocol, MouseEncoding, MouseMode, PromptMarkKind, Rgb, Screen, TermEvent,
    TermSize, TerminalConfig,
};

#[test]
fn xtversion_cell_size_and_native_size_reports() {
    let size = TermSize {
        rows: 24,
        cols: 80,
        cell_width: 9,
        cell_height: 18,
    };
    let t = crate::Terminal::headless(size, TerminalConfig::default());
    let version = format!("\x1bP>|Inkterm {}\x1b\\", crate::VERSION);
    assert_eq!(replies(&t, b"\x1b[>q"), version.as_bytes());
    assert_eq!(replies(&t, b"\x1b[16t"), b"\x1b[6;18;9t");
    // Native in the core; the 14 t callback is answered by us in stream order.
    assert_eq!(
        replies(&t, b"\x1b[14t\x1b[18t"),
        b"\x1b[4;432;720t\x1b[8;24;80t"
    );
}

#[test]
fn replies_keep_stream_order() {
    let t = headless(24, 80);
    // DSR 6 (ours), XTVERSION (ours), DA1 (ours: sixel and colour while images are on),
    // DECRQM 2026 (ours).
    let out = replies(&t, b"\x1b[6n\x1b[>q\x1b[c\x1b[?2026$p");
    let expected = format!(
        "\x1b[1;1R\x1bP>|Inkterm {}\x1b\\\x1b[?62;4;22c\x1b[?2026;2$y",
        crate::VERSION
    );
    assert_eq!(String::from_utf8_lossy(&out), expected);
}

/// vttest 6.3: CPR with DECOM set is relative to the top of the scroll region (xterm); with
/// DECOM reset it is absolute.
#[test]
fn cpr_in_origin_mode_is_relative_to_the_scroll_region() {
    let t = headless(24, 80);
    // Region rows 5-10; DECOM set homes the cursor to the region top (row 5, shown as 1).
    assert_eq!(replies(&t, b"\x1b[5;10r\x1b[?6h\x1b[6n"), b"\x1b[1;1R");
    assert_eq!(replies(&t, b"\x1b[3;7H\x1b[6n"), b"\x1b[3;7R");
    // DECXCPR (`CSI ? 6 n`) is origin-relative the same way.
    assert_eq!(replies(&t, b"\x1b[?6n"), b"\x1b[?3;7R");
    // DECOM reset: rows are absolute again.
    assert_eq!(replies(&t, b"\x1b[?6l\x1b[7;9H\x1b[6n"), b"\x1b[7;9R");
}

#[test]
fn decrqss_answers_only_three_and_never_echoes() {
    let t = headless(24, 80);
    assert_eq!(
        replies(&t, b"\x1b[1;31m\x1bP$qm\x1b\\"),
        b"\x1bP1$r0;1;31m\x1b\\"
    );
    assert_eq!(
        replies(&t, b"\x1b[0m\x1b[38;2;1;2;3m\x1bP$qm\x1b\\"),
        b"\x1bP1$r0;38:2::1:2:3m\x1b\\"
    );
    assert_eq!(
        replies(&t, b"\x1b[5 q\x1bP$q q\x1b\\"),
        b"\x1bP1$r5 q\x1b\\"
    );
    assert_eq!(
        replies(&t, b"\x1b[3;10r\x1bP$qr\x1b\\"),
        b"\x1bP1$r3;10r\x1b\\"
    );
    // SEC-1: anything else gets the invalid reply without the request text.
    let evil = replies(&t, b"\x1bP$q\x1b]0;pwned\x07\x1b\\");
    assert!(!String::from_utf8_lossy(&evil).contains("pwned"));
    assert_eq!(replies(&t, b"\x1bP$qXYZ\x1b\\"), b"\x1bP0$r\x1b\\");
}

#[test]
fn sec1_unanswered_reports() {
    let t = headless(24, 80);
    // Title report, icon label report, ENQ answerback, DA3.
    assert_eq!(
        replies(&t, b"\x1b]0;secret\x07\x1b[21t\x1b[20t\x05\x1b[=c"),
        b""
    );
    // XTGETTCAP of an unknown name: invalid reply, no echo.
    assert_eq!(
        replies(&t, b"\x1bP+q73656372657421\x1b\\"),
        b"\x1bP0+r\x1b\\"
    );
}

#[test]
fn sec6_oversized_strings_are_dropped_without_panic() {
    let t = headless(24, 80);
    let mut big = b"\x1b]0;".to_vec();
    big.extend(std::iter::repeat_n(b'x', 5000));
    big.extend_from_slice(b"\x07ok");
    t.feed(&big);
    assert!(
        !t.take_events()
            .iter()
            .any(|e| matches!(e, TermEvent::Title(_)))
    );
    assert_eq!(screen_text(&t)[0], "ok");
    let mut link = b"\x1b]8;id=".to_vec();
    link.extend(std::iter::repeat_n(b'i', 300));
    link.extend_from_slice(b";http://x\x1b\\L");
    t.feed(&link);
    let s = t.snapshot();
    assert_eq!(s.cell(0, 2).map(|c| c.hyperlink), Some(0));
    // 2 MiB OSC 52 and 2 MiB APC / DCS: dropped in bounded memory.
    let mut osc = b"\x1b]52;c;".to_vec();
    osc.extend(std::iter::repeat_n(b'A', 2 << 20));
    osc.push(0x07);
    t.feed(&osc);
    let mut apc = b"\x1b_Ga=T;".to_vec();
    apc.extend(std::iter::repeat_n(b'A', 2 << 20));
    apc.extend_from_slice(b"\x1b\\");
    t.feed(&apc);
    assert!(
        !t.take_events()
            .iter()
            .any(|e| matches!(e, TermEvent::ClipboardStore(..)))
    );
}

#[test]
fn kitty_keyboard_stack_is_ours_and_bounded() {
    let t = headless(24, 80);
    assert_eq!(replies(&t, b"\x1b[>1u\x1b[>5u\x1b[?u"), b"\x1b[?5u");
    // `CSI = u` updates the top (core bug A).
    assert_eq!(replies(&t, b"\x1b[=10u\x1b[?u"), b"\x1b[?10u");
    assert_eq!(t.input_modes().kitty_flags, 10);
    // Separate stack on the alternate screen.
    assert_eq!(
        replies(&t, b"\x1b[?1049h\x1b[?u\x1b[>3u\x1b[?u"),
        b"\x1b[?0u\x1b[?3u"
    );
    assert_eq!(
        replies(&t, b"\x1b[?1049l\x1b[?u\x1b[<u\x1b[?u"),
        b"\x1b[?10u\x1b[?1u"
    );
    // Core bug B: 4097+ pushes panicked inside the core. Ours stays bounded.
    let flood = b"\x1b[>1u".repeat(5000);
    t.feed(&flood);
    assert_eq!(
        t.with_engine(|e| e.kitty_depth()),
        crate::modes::KITTY_STACK_MAX
    );
    assert_eq!(replies(&t, b"\x1b[<100u\x1b[?u"), b"\x1b[?0u");
}

#[test]
fn modify_other_keys_and_extra_modes() {
    let t = headless(24, 80);
    assert_eq!(replies(&t, b"\x1b[>4;2m\x1b[?4m"), b"\x1b[>4;2m");
    assert_eq!(t.input_modes().modify_other_keys, 2);
    assert_eq!(replies(&t, b"\x1b[>4;0m\x1b[?4m"), b"\x1b[>4;0m");

    assert_eq!(replies(&t, b"\x1b[?1016$p"), b"\x1b[?1016;2$y");
    t.feed(b"\x1b[?1006h\x1b[?1016h");
    assert_eq!(t.input_modes().mouse_encoding, MouseEncoding::SgrPixels);
    assert_eq!(replies(&t, b"\x1b[?1016$p"), b"\x1b[?1016;1$y");
    t.feed(b"\x1b[?1016l");
    assert_eq!(t.input_modes().mouse_encoding, MouseEncoding::Sgr);

    t.feed(b"\x1b[?1000h");
    assert_eq!(t.input_modes().mouse, MouseMode::Click);
    t.feed(b"\x1b[?9h");
    assert_eq!(t.input_modes().mouse, MouseMode::X10);
    assert_eq!(
        replies(&t, b"\x1b[?9$p\x1b[?1000$p"),
        b"\x1b[?9;1$y\x1b[?1000;2$y"
    );
    t.feed(b"\x1b[?1002h");
    assert_eq!(t.input_modes().mouse, MouseMode::Drag);
}

#[test]
fn modes_47_and_1047_switch_screens() {
    let t = headless(5, 20);
    t.feed(b"main");
    t.feed(b"\x1b[?47h");
    assert!(t.input_modes().alt_screen);
    assert_eq!(replies(&t, b"\x1b[?47$p"), b"\x1b[?47;1$y");
    t.feed(b"\r\nalt");
    t.feed(b"\x1b[?47l");
    assert!(!t.input_modes().alt_screen);
    assert_eq!(screen_text(&t)[0], "main");
    t.feed(b"\x1b[?1047hX\x1b[?1047l\x1b[?1047h");
    assert_eq!(
        screen_text(&t)[0],
        "",
        "1047 clears the alternate screen on leaving"
    );
    t.feed(b"\x1b[?1047l");
    assert_eq!(replies(&t, b"\x1b[?1047$p"), b"\x1b[?1047;2$y");
}

#[test]
fn osc7_and_osc133_become_events_and_marks() {
    let t = headless(5, 20);
    t.feed(
        b"\x1b]7;file://localhost/tmp/a%20b\x07\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;D;3\x1b\\",
    );
    let events = t.take_events();
    assert!(events.contains(&TermEvent::Cwd {
        host: Some("localhost".into()),
        path: "/tmp/a b".into()
    }));
    let marks: Vec<PromptMarkKind> = events
        .iter()
        .filter_map(|e| match e {
            TermEvent::PromptMark(m) => Some(m.kind),
            _ => None,
        })
        .collect();
    assert_eq!(
        marks,
        [
            PromptMarkKind::PromptStart,
            PromptMarkKind::CommandStart,
            PromptMarkKind::CommandEnd(Some(3))
        ]
    );
    let s = t.snapshot();
    assert_eq!(s.prompt_marks.len(), 3);
    assert_eq!(s.prompt_marks[0].line, s.lines[0].id);
    assert_eq!(s.prompt_marks[1].col, 2);
    assert_eq!(s.prompt_marks[2].line, s.lines[1].id);
    assert_eq!(t.cwd(), Some((Some("localhost".into()), "/tmp/a b".into())));
}

#[test]
fn prompt_marks_follow_scrolling_and_are_dropped_with_evicted_lines() {
    let t = headless_with_history(3, 10, 2);
    t.feed(b"\x1b]133;A\x07p0\r\n");
    let id = t.snapshot().lines[0].id;
    t.feed(b"a\r\nb\r\n");
    // The mark row is in history now; its id is unchanged.
    assert_eq!(t.with_engine(|e| e.mark_positions()), vec![(0, 0)]);
    t.feed(b"c\r\nd\r\ne\r\n");
    assert!(
        t.with_engine(|e| e.mark_positions()).is_empty(),
        "evicted with its line"
    );
    assert_eq!(id.screen, Screen::Primary);
}

#[test]
fn images_are_recognised_and_discarded() {
    // With `images.enabled = false` the M1 behaviour stays: discarded in O(1) memory.
    let t = crate::Terminal::headless(
        crate::TermSize::new(5, 20),
        crate::TerminalConfig {
            images: crate::ImageConfig {
                enabled: false,
                ..crate::ImageConfig::default()
            },
            ..crate::TerminalConfig::default()
        },
    );
    t.feed(b"\x1b_Gf=24,s=1,v=1;AAAA\x1b\\\x1bPq#0~\x1b\\\x1b]1337;File=inline=1:AAAA\x07ok");
    let events = t.take_events();
    for p in [
        ImageProtocol::Kitty,
        ImageProtocol::Sixel,
        ImageProtocol::Iterm2,
    ] {
        assert!(events.contains(&TermEvent::ImageDiscarded(p)));
    }
    assert_eq!(screen_text(&t)[0], "ok");
}

#[test]
fn colour_queries_answer_the_exact_palette_colour() {
    let mut config = TerminalConfig::default();
    config.palette.background = Rgb::new(0x12, 0x34, 0x56);
    let t = crate::Terminal::headless(TermSize::new(5, 20), config);
    assert_eq!(
        replies(&t, b"\x1b]11;?\x07"),
        b"\x1b]11;rgb:1212/3434/5656\x07"
    );
    assert_eq!(
        replies(&t, b"\x1b]4;1;rgb:ff/00/00\x07\x1b]4;1;?\x1b\\"),
        b"\x1b]4;1;rgb:ffff/0000/0000\x1b\\"
    );
}

fn engine(rows: u16, cols: u16) -> Engine {
    Engine::new(TermSize::new(rows, cols), TerminalConfig::default())
}

#[test]
fn synchronized_output_hold_and_timeout() {
    let mut e = engine(5, 20);
    let t0 = Instant::now();
    let mut out = Vec::new();
    e.advance(b"\x1b[?2026hab", t0, &mut out);
    assert!(e.hold_active());
    // The grid keeps updating during the hold (side events see the true cursor).
    let mut s = crate::Snapshot::default();
    e.snapshot_into(&mut s);
    assert_eq!(s.row_text(0), "ab");
    // Nested BSU restarts nothing.
    e.advance(b"\x1b[?2026h", t0 + Duration::from_millis(100), &mut out);
    assert!(!e.tick(t0 + Duration::from_millis(140)));
    assert!(e.tick(t0 + SYNC_TIMEOUT));
    assert!(!e.hold_active());
    // ESU ends a hold; a second ESU is ignored.
    e.advance(b"\x1bP=1s\x1b\\", t0, &mut out);
    assert!(e.hold_active());
    e.advance(b"\x1b[?2026l\x1b[?2026l", t0, &mut out);
    assert!(!e.hold_active());
    // Resize ends a hold.
    e.advance(b"\x1b[?2026h", t0, &mut out);
    e.resize(TermSize::new(6, 20));
    assert!(!e.hold_active());
    out.clear();
    e.advance(b"\x1b[?2026h\x1b[?2026$p", t0, &mut out);
    assert_eq!(out, vec![Output::Pty(b"\x1b[?2026;1$y".to_vec())]);
}

#[test]
fn snapshot_is_held_during_synchronized_output() {
    let t = headless(5, 20);
    let mut s = crate::Snapshot::default();
    t.feed(b"one");
    assert!(t.snapshot_into(&mut s));
    t.feed(b"\x1b[?2026h two");
    assert!(!t.snapshot_into(&mut s), "held");
    assert_eq!(s.row_text(0), "one", "last published snapshot stays");
    t.feed(b"\x1b[?2026l");
    assert!(t.snapshot_into(&mut s));
    assert_eq!(s.row_text(0), "one two");
}

#[test]
fn damage_reports_changed_rows_only() {
    let t = headless(5, 20);
    let mut s = crate::Snapshot::default();
    t.feed(b"a\r\nb\r\nc");
    assert!(t.snapshot_into(&mut s));
    assert_eq!(s.damage, Damage::Full);
    t.feed(b"\x1b[2;1Hx");
    assert!(t.snapshot_into(&mut s));
    assert_eq!(s.damage, Damage::Rows(std::iter::once(1..2).collect()));
    assert!(t.snapshot_into(&mut s));
    assert_eq!(s.damage, Damage::Rows(vec![]));
    t.feed(b"\r\nd\r\ne\r\nf\r\ng\r\nh\r\ni");
    assert!(t.snapshot_into(&mut s));
    t.scroll(crate::Scroll::Lines(1));
    assert!(t.snapshot_into(&mut s));
    assert_eq!(s.damage, Damage::Full, "viewport scroll");
}

#[test]
fn snapshot_cells_wide_combining_and_hyperlinks() {
    let t = headless(3, 10);
    t.feed("e\u{301}界\x1b]8;;http://example.com\x1b\\L\x1b]8;;\x1b\\".as_bytes());
    let s = t.snapshot();
    let e = s.cell(0, 0).copied().unwrap_or_default();
    assert_eq!(s.zerowidth_of(&e), &['\u{301}']);
    let wide = s.cell(0, 1).copied().unwrap_or_default();
    assert!(wide.flags.contains(crate::CellFlags::WIDE_CHAR));
    let link = s.cell(0, 3).copied().unwrap_or_default();
    assert_ne!(link.hyperlink, 0);
    assert_eq!(
        t.hyperlink(link.hyperlink).as_deref(),
        Some("http://example.com")
    );
    assert_eq!(s.row_text(0), "e\u{301}界L");
}

#[test]
fn selection_and_search() {
    let t = headless(3, 20);
    t.feed(b"hello world\r\nfoo bar foo");
    t.start_selection(
        crate::SelectionKind::Simple,
        crate::ViewportPoint { row: 0, col: 0 },
        crate::Side::Left,
    );
    t.update_selection(crate::ViewportPoint { row: 0, col: 4 }, crate::Side::Right);
    assert_eq!(t.selection_text().as_deref(), Some("hello"));
    assert!(t.snapshot().selection.is_some());
    t.set_search(Some("foo")).expect("valid regex");
    let s = t.snapshot();
    assert_eq!(s.search_matches.len(), 2);
    assert!(t.search_next(crate::Direction::Backward).is_some());
    assert!(t.set_search(Some("(")).is_err());
}

#[test]
fn decrqca_only_with_the_harness_feature() {
    let t = headless(24, 80);
    let out = replies(&t, b"AB\x1b[3;1H  \x1b[7;0;1;1;1;2*y\x1b[8;0;3;1;3;3*y");
    if cfg!(feature = "esctest-harness") {
        // Plain sums (xterm >= 279): 'A' + 'B' = 0x83; three blanks = 0x60.
        assert_eq!(out, b"\x1bP7!~0083\x1b\\\x1bP8!~0060\x1b\\");
    } else {
        // The shipped build never discloses screen content (SEC-1, SPEC 10).
        assert_eq!(out, b"");
    }
}

#[test]
fn vertical_moves_stop_at_margins_like_xterm() {
    let t = headless(24, 80);
    // xterm CursorUp / CursorDown: the margin stops the cursor whenever it is on its side of
    // the margin, also when it started outside the region.
    let out = replies(
        &t,
        b"\x1b[5;10r\x1b[20;1H\x1b[100A\x1b[6n\x1b[2;1H\x1b[100B\x1b[6n",
    );
    assert_eq!(out, b"\x1b[5;1R\x1b[10;1R");
    let out = replies(&t, b"\x1b[20;3H\x1b[100F\x1b[6n\x1b[2;3H\x1b[100E\x1b[6n");
    assert_eq!(out, b"\x1b[5;1R\x1b[10;1R");
    // Above the region CUU stops at the screen top, below it CUD at the screen bottom.
    let out = replies(
        &t,
        b"\x1b[3;1H\x1b[100A\x1b[6n\x1b[15;1H\x1b[100B\x1b[6n\x1b[r",
    );
    assert_eq!(out, b"\x1b[1;1R\x1b[24;1R");
}

#[test]
fn decxcpr_decnkm_decscnm() {
    let t = headless(24, 80);
    assert_eq!(replies(&t, b"\x1b[5;6H\x1b[?6n"), b"\x1b[?5;6R");
    assert_eq!(
        replies(&t, b"\x1b[?66$p\x1b[?66h\x1b[?66$p"),
        b"\x1b[?66;2$y\x1b[?66;1$y"
    );
    assert!(t.input_modes().app_keypad);
    t.feed(b"\x1b[?66l");
    assert!(!t.input_modes().app_keypad);
    assert_eq!(replies(&t, b"\x1b[?5h\x1b[?5$p"), b"\x1b[?5;1$y");
    assert!(t.snapshot().modes.reverse_video);
    t.feed(b"\x1b[?5l");
    assert!(!t.input_modes().reverse_video);
}

#[test]
fn leaving_47_and_1047_keeps_the_alternate_cursor_position() {
    let t = headless(10, 20);
    for mode in ["47", "1047"] {
        let input = format!("\x1b[1;1H\x1b[?{mode}h\x1b[4;7H\x1b[?{mode}l\x1b[6n");
        assert_eq!(replies(&t, input.as_bytes()), b"\x1b[4;7R", "mode {mode}");
    }
}

#[test]
fn cursor_style_requested_follows_decscusr_and_ris() {
    let t = crate::Terminal::headless(TermSize::new(4, 20), TerminalConfig::default());
    assert!(!t.snapshot().cursor_style_requested);
    t.feed(b"\x1b[2 q");
    assert!(t.snapshot().cursor_style_requested);
    t.feed(b"\x1b[0 q");
    assert!(!t.snapshot().cursor_style_requested);
    t.feed(b"\x1b[6 q");
    assert!(t.snapshot().cursor_style_requested);
    t.feed(b"\x1bc");
    assert!(!t.snapshot().cursor_style_requested);
}

#[test]
fn cursor_blink_requested_follows_decscusr_mode_12_and_ris() {
    let t = crate::Terminal::headless(TermSize::new(4, 20), TerminalConfig::default());
    let blink = |seq: &[u8]| {
        t.feed(seq);
        t.snapshot().cursor_blink_requested
    };
    assert_eq!(blink(b""), None);
    assert_eq!(blink(b"\x1b[1 q"), Some(true));
    assert_eq!(
        blink(b"\x1b[?12l"),
        Some(false),
        "mode 12 reset after DECSCUSR 1..6"
    );
    assert_eq!(blink(b"\x1b[?12h"), Some(true));
    assert_eq!(blink(b"\x1b[6 q"), Some(false));
    assert_eq!(blink(b"\x1b[0 q"), None);
    assert_eq!(blink(b"\x1b[?12h"), Some(true));
    assert_eq!(blink(b"\x1b[?12l"), None, "cnorm on the default cursor");
    assert_eq!(blink(b"\x1b[3 q\x1bc"), None);
    // DECRQM still reports the core's mode 12 state.
    assert!(!t.snapshot().cursor_style_requested);
}

#[test]
fn clear_history_drops_scrollback_and_keeps_the_screen() {
    let t = crate::Terminal::headless(TermSize::new(4, 20), TerminalConfig::default());
    for i in 0..10 {
        t.feed(format!("line {i}\r\n").as_bytes());
    }
    assert!(t.snapshot().history_size > 0);
    t.clear_history();
    let s = t.snapshot();
    assert_eq!(s.history_size, 0);
    assert_eq!(s.cell(0, 5).map(|c| c.ch), Some('7'));
}

#[test]
fn double_click_word_uses_spec_separators() {
    use crate::{SelectionKind, Side, ViewportPoint};
    let t = crate::Terminal::headless(TermSize::new(2, 40), TerminalConfig::default());
    t.feed(b"cd foo/bar-baz.txt;ls (x)");
    t.start_selection(
        SelectionKind::Semantic,
        ViewportPoint { row: 0, col: 8 },
        Side::Left,
    );
    assert_eq!(t.selection_text().as_deref(), Some("foo/bar-baz.txt"));
    t.start_selection(
        SelectionKind::Semantic,
        ViewportPoint { row: 0, col: 23 },
        Side::Left,
    );
    assert_eq!(t.selection_text().as_deref(), Some("x"));
}

#[test]
fn line_selection_joins_wrapped_lines_and_trims() {
    use crate::{SelectionKind, Side, ViewportPoint};
    let t = crate::Terminal::headless(TermSize::new(4, 10), TerminalConfig::default());
    t.feed(b"0123456789abc\r\nend   ");
    t.start_selection(
        SelectionKind::Lines,
        ViewportPoint { row: 0, col: 0 },
        Side::Left,
    );
    t.update_selection(ViewportPoint { row: 2, col: 0 }, Side::Left);
    // Rows 0-1 are one wrapped line (joined), row 2 ends with trailing spaces (trimmed).
    assert_eq!(t.selection_text().as_deref(), Some("0123456789abc\nend\n"));
}

#[test]
fn jump_to_prompt_scrolls_between_osc_133_marks() {
    let t = crate::Terminal::headless(TermSize::new(4, 20), TerminalConfig::default());
    assert!(!t.jump_to_prompt(true), "no marks: caller falls back");
    for i in 0..3 {
        t.feed(format!("\x1b]133;A\x07p{i}\r\nout\r\nout\r\nout\r\n").as_bytes());
    }
    t.feed(b"\x1b]133;A\x07p3");
    let top = |t: &crate::Terminal| {
        let s = t.snapshot();
        (0..4)
            .map(|c| s.cell(0, c).map_or(' ', |x| x.ch))
            .collect::<String>()
    };
    assert!(t.jump_to_prompt(true));
    assert_eq!(top(&t), "p2  ");
    assert!(t.jump_to_prompt(true));
    assert_eq!(top(&t), "p1  ");
    assert!(t.jump_to_prompt(false));
    assert_eq!(top(&t), "p2  ");
}

/// D123: the grid has at least 2 columns (Alacritty's `MIN_COLUMNS`); a wide character can
/// not fit a 1-column grid (fuzz `pty_stream` crash-f0d851a7: out-of-bounds write in the
/// core). The PTY sees the clamped size too.
#[test]
fn one_column_resize_clamps_to_two_and_wide_char_fits() {
    for size in [TermSize::new(0, 0), TermSize::new(5, 1)] {
        let t = headless(4, 20);
        t.resize(size);
        let s = t.snapshot();
        assert_eq!((s.rows, s.cols), (usize::from(size.rows.max(1)), 2));
        t.feed("a\u{4FA3}b\u{4FA3}\u{4FA3}".as_bytes());
        assert_eq!(t.snapshot().cols, 2);
        let fresh = crate::Terminal::headless(size, TerminalConfig::default());
        fresh.feed("\u{4FA3}".as_bytes());
        assert_eq!(fresh.snapshot().cols, 2);
    }
}
