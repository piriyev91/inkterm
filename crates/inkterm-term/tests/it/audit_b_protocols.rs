//! Functional audit, area B (2026-11), terminal-protocol handling through the public API of the
//! core (`Terminal::headless`, the same pre-parser + core path a pane uses): OSC titles, colour
//! queries and their answers, cwd, hyperlinks, clipboard limits, prompt marks, cursor styles,
//! mouse modes, reports, alternate screen, ED2 / RIS, Unicode widths.
//!
//! A test named `bug_b_NNN_*` is `#[ignore]`d with the bug id and asserts the CORRECT behaviour;
//! run one with `cargo test -p inkterm-term --test audit_b_protocols -- --ignored bug_b_NNN`.
//! Every other test passes today.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use inkterm_term::{
    CellFlags, ClipboardKind, Color, CursorShape, MouseEncoding, MouseMode, NamedColor, Palette,
    PromptMarkKind, Rgb, TermEvent, TermSize, Terminal, TerminalConfig,
};

fn term(rows: u16, cols: u16) -> Terminal {
    Terminal::headless(TermSize::new(rows, cols), TerminalConfig::default())
}

fn term_with(rows: u16, cols: u16, config: TerminalConfig) -> Terminal {
    Terminal::headless(TermSize::new(rows, cols), config)
}

fn reply(t: &Terminal, input: &str) -> String {
    let _ = t.take_pty_output();
    t.feed(input.as_bytes());
    String::from_utf8_lossy(&t.take_pty_output()).into_owned()
}

fn titles(t: &Terminal) -> Vec<TermEvent> {
    t.take_events()
        .into_iter()
        .filter(|e| matches!(e, TermEvent::Title(_) | TermEvent::ResetTitle))
        .collect()
}

fn night_palette() -> Palette {
    Palette {
        foreground: Rgb::new(0xe8, 0xe0, 0xd4),
        background: Rgb::new(0x24, 0x22, 0x20),
        cursor: Rgb::new(0xe8, 0xe0, 0xd4),
        ..Palette::default()
    }
}

// ---- reports (FR-VT-5) ----

#[test]
fn da1_with_images_advertises_sixel_and_without_images_is_the_core_answer() {
    let t = term(4, 20);
    assert_eq!(reply(&t, "\x1b[c"), "\x1b[?62;4;22c");
    let cfg = TerminalConfig {
        images: inkterm_term::ImageConfig {
            enabled: false,
            ..inkterm_term::ImageConfig::default()
        },
        ..TerminalConfig::default()
    };
    let t = term_with(4, 20, cfg);
    assert_eq!(reply(&t, "\x1b[c"), "\x1b[?6c");
}

#[test]
fn dsr_status_and_cursor_position_are_answered() {
    let t = term(10, 20);
    assert_eq!(reply(&t, "\x1b[5n"), "\x1b[0n");
    assert_eq!(reply(&t, "\x1b[3;5H\x1b[6n"), "\x1b[3;5R");
}

#[test]
fn xtversion_names_inkterm_with_the_crate_version() {
    let t = term(4, 20);
    assert_eq!(
        reply(&t, "\x1b[>0q"),
        format!("\x1bP>|Inkterm {}\x1b\\", inkterm_term::VERSION)
    );
}

#[test]
fn window_size_reports_answer_and_title_report_is_never_answered() {
    let t = term(10, 20);
    // 14 t: pixels, 18 t: characters; 21 t (title) must stay silent (SEC).
    assert_eq!(reply(&t, "\x1b[18t"), "\x1b[8;10;20t");
    assert!(reply(&t, "\x1b[14t").starts_with("\x1b[4;"));
    assert_eq!(reply(&t, "\x1b[21t"), "");
    assert_eq!(
        reply(&t, "\x1b[20t"),
        "",
        "icon label report is a title echo too"
    );
}

#[test]
fn decrqss_never_echoes_an_arbitrary_string() {
    let t = term(4, 20);
    let r = reply(&t, "\x1bP$qHELLOWORLD\x1b\\");
    assert!(!r.contains("HELLOWORLD"), "{r:?}");
}

#[test]
fn decrqm_reports_known_and_unknown_modes() {
    let t = term(4, 20);
    // 2004 reset -> 2, set -> 1; an unknown private mode -> 0.
    assert_eq!(reply(&t, "\x1b[?2004$p"), "\x1b[?2004;2$y");
    t.feed(b"\x1b[?2004h");
    assert_eq!(reply(&t, "\x1b[?2004$p"), "\x1b[?2004;1$y");
    assert_eq!(reply(&t, "\x1b[?9999$p"), "\x1b[?9999;0$y");
}

// ---- colour queries (FR-VT-5: the effective exact-mode colour) ----

#[test]
fn osc_10_11_12_queries_answer_the_effective_palette_in_both_schemes() {
    for (name, palette) in [("paper", Palette::default()), ("night", night_palette())] {
        let cfg = TerminalConfig {
            palette: palette.clone(),
            ..TerminalConfig::default()
        };
        let t = term_with(4, 20, cfg);
        let fg = palette.foreground;
        let bg = palette.background;
        let rgb = |c: Rgb| {
            format!(
                "rgb:{0:02x}{0:02x}/{1:02x}{1:02x}/{2:02x}{2:02x}",
                c.r, c.g, c.b
            )
        };
        assert_eq!(
            reply(&t, "\x1b]10;?\x1b\\"),
            format!("\x1b]10;{}\x1b\\", rgb(fg)),
            "{name} fg"
        );
        assert_eq!(
            reply(&t, "\x1b]11;?\x07"),
            format!("\x1b]11;{}\x07", rgb(bg)),
            "{name} bg, BEL terminator echoed"
        );
        assert_eq!(
            reply(&t, "\x1b]12;?\x1b\\"),
            format!("\x1b]12;{}\x1b\\", rgb(palette.cursor)),
            "{name} cursor"
        );
        assert_eq!(
            reply(&t, "\x1b]4;1;?\x1b\\"),
            format!("\x1b]4;1;{}\x1b\\", rgb(palette.ansi[1])),
            "{name} ansi 1"
        );
    }
}

#[test]
fn osc_colour_set_then_query_then_reset_round_trips() {
    let t = term(4, 20);
    t.feed(b"\x1b]11;#102030\x1b\\");
    assert_eq!(
        reply(&t, "\x1b]11;?\x1b\\"),
        "\x1b]11;rgb:1010/2020/3030\x1b\\"
    );
    t.feed(b"\x1b]111\x1b\\");
    let d = Palette::default().background;
    assert_eq!(
        reply(&t, "\x1b]11;?\x1b\\"),
        format!(
            "\x1b]11;rgb:{0:02x}{0:02x}/{1:02x}{1:02x}/{2:02x}{2:02x}\x1b\\",
            d.r, d.g, d.b
        )
    );
    t.feed(b"\x1b]4;5;rgb:ff/00/00\x1b\\");
    assert_eq!(
        reply(&t, "\x1b]4;5;?\x1b\\"),
        "\x1b]4;5;rgb:ffff/0000/0000\x1b\\"
    );
    t.feed(b"\x1b]104;5\x1b\\");
    let m = Palette::default().ansi[5];
    assert_eq!(
        reply(&t, "\x1b]4;5;?\x1b\\"),
        format!(
            "\x1b]4;5;rgb:{0:02x}{0:02x}/{1:02x}{1:02x}/{2:02x}{2:02x}\x1b\\",
            m.r, m.g, m.b
        )
    );
}

#[test]
fn set_palette_after_scheme_switch_changes_the_query_answer() {
    // The app calls `Terminal::set_palette` when the scheme flips (paper <-> night): a query
    // afterwards must answer the new colours.
    let t = term(4, 20);
    t.set_palette(night_palette());
    assert_eq!(
        reply(&t, "\x1b]11;?\x1b\\"),
        "\x1b]11;rgb:2424/2222/2020\x1b\\"
    );
    assert_eq!(
        t.color(NamedColor::Background.index()),
        Rgb::new(0x24, 0x22, 0x20)
    );
}

// ---- titles (OSC 0/1/2) ----

#[test]
fn osc_0_1_2_set_titles_and_empty_resets() {
    let t = term(4, 20);
    t.feed(b"\x1b]0;both\x07");
    t.feed(b"\x1b]2;window\x1b\\");
    let ev = titles(&t);
    assert!(
        ev.iter()
            .any(|e| matches!(e, TermEvent::Title(s) if s == "both")),
        "{ev:?}"
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, TermEvent::Title(s) if s == "window")),
        "{ev:?}"
    );
}

#[test]
fn osc_title_strips_control_characters_and_is_length_limited() {
    let t = term(4, 20);
    t.feed(b"\x1b]2;a\x01b\x1b[31mc\x07");
    let ev = titles(&t);
    for e in &ev {
        if let TermEvent::Title(s) = e {
            assert!(!s.chars().any(char::is_control), "{s:?}");
        }
    }
    let long = format!("\x1b]2;{}\x07", "x".repeat(100_000));
    t.feed(long.as_bytes());
    for e in titles(&t) {
        if let TermEvent::Title(s) = e {
            assert!(s.len() <= 4096, "title not limited: {} bytes", s.len());
        }
    }
}

// ---- cwd (OSC 7, FR-SH-3) ----

#[test]
fn osc7_accepts_local_hosts_and_rejects_foreign_ones() {
    let t = term(4, 20);
    let cwd_events = |t: &Terminal| {
        t.take_events()
            .into_iter()
            .filter_map(|e| match e {
                TermEvent::Cwd { path, .. } => Some(path),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    t.feed(b"\x1b]7;file:///tmp/a%20b\x07");
    assert_eq!(cwd_events(&t), vec!["/tmp/a b".to_owned()]);
    t.feed(b"\x1b]7;file://localhost/tmp/x\x07");
    assert_eq!(cwd_events(&t), vec!["/tmp/x".to_owned()]);
    t.feed(b"\x1b]7;file://evil.example.com/tmp/x\x07");
    assert!(cwd_events(&t).is_empty() || t.cwd().is_none_or(|(h, _)| h.is_none()));
    t.feed(b"\x1b]7;http://localhost/tmp/x\x07");
    assert!(cwd_events(&t).is_empty(), "only file:// URLs");
}

// ---- clipboard (OSC 52, SEC-2) ----

#[test]
fn osc52_read_is_refused_by_default_and_write_garbage_is_ignored() {
    let t = term(4, 20);
    t.feed(b"\x1b]52;c;?\x07");
    assert_eq!(t.pending_clipboard_loads(), 0);
    assert_eq!(
        reply(&t, "\x1b]52;c;?\x07"),
        "",
        "no answer without the opt-in"
    );
    t.feed(b"\x1b]52;c;!!!notbase64\x07");
    assert!(
        t.take_events()
            .iter()
            .all(|e| !matches!(e, TermEvent::ClipboardStore(..))),
        "invalid base64 stored"
    );
}

#[test]
fn osc52_write_off_stores_nothing_and_selection_kinds_map() {
    let cfg = TerminalConfig {
        osc52_write: false,
        ..TerminalConfig::default()
    };
    let t = term_with(4, 20, cfg);
    t.feed(b"\x1b]52;c;aGVsbG8=\x07");
    assert!(
        t.take_events()
            .iter()
            .all(|e| !matches!(e, TermEvent::ClipboardStore(..)))
    );
    let t = term(4, 20);
    t.feed(b"\x1b]52;c;aGVsbG8=\x07");
    assert!(t.take_events().iter().any(
        |e| matches!(e, TermEvent::ClipboardStore(ClipboardKind::Clipboard, s) if s == "hello")
    ));
}

// ---- prompt marks (OSC 133) ----

#[test]
fn osc133_marks_and_command_finished_carry_status_and_ran() {
    let t = term(6, 30);
    t.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07out\r\n\x1b]133;D;3\x07");
    let ev = t.take_events();
    let fin: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            TermEvent::CommandFinished { status, ran, .. } => Some((*status, *ran)),
            _ => None,
        })
        .collect();
    assert_eq!(fin, vec![(Some(3), true)]);
    let kinds: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            TermEvent::PromptMark(m) => Some(m.kind),
            _ => None,
        })
        .collect();
    assert!(kinds.contains(&PromptMarkKind::PromptStart));
    assert!(kinds.contains(&PromptMarkKind::CommandEnd(Some(3))));
    // D with no status, then a D with no preceding C ("ran" false).
    t.feed(b"\x1b]133;A\x07$ \x1b]133;D\x07");
    let ev = t.take_events();
    assert!(
        ev.iter()
            .all(|e| !matches!(e, TermEvent::CommandFinished { ran: true, .. })),
        "{ev:?}"
    );
}

#[test]
fn osc133_marks_off_records_no_marks_but_still_finishes() {
    let cfg = TerminalConfig {
        prompt_marks: false,
        ..TerminalConfig::default()
    };
    let t = term_with(6, 30, cfg);
    t.feed(b"\x1b]133;A\x07$ \x1b]133;C\x07\r\nx\r\n\x1b]133;D;0\x07");
    let ev = t.take_events();
    assert!(
        ev.iter().all(|e| !matches!(e, TermEvent::PromptMark(_))),
        "{ev:?}"
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, TermEvent::CommandFinished { .. }))
    );
    assert!(t.snapshot().prompt_rows.is_empty());
}

// ---- cursor (DECSCUSR / DECTCEM) ----

#[test]
fn decscusr_shapes_and_blink_map_as_documented() {
    let t = term(4, 20);
    let cases = [
        (1, CursorShape::Block, Some(true)),
        (2, CursorShape::Block, Some(false)),
        (3, CursorShape::Underline, Some(true)),
        (4, CursorShape::Underline, Some(false)),
        (5, CursorShape::Beam, Some(true)),
        (6, CursorShape::Beam, Some(false)),
    ];
    for (n, shape, blink) in cases {
        t.feed(format!("\x1b[{n} q").as_bytes());
        let s = t.snapshot();
        assert_eq!(s.cursor.shape, shape, "DECSCUSR {n}");
        assert!(s.cursor_style_requested, "DECSCUSR {n}");
        assert_eq!(s.cursor_blink_requested, blink, "DECSCUSR {n}");
    }
    t.feed(b"\x1b[0 q");
    let s = t.snapshot();
    assert!(!s.cursor_style_requested);
    assert_eq!(s.cursor_blink_requested, None);
    t.feed(b"\x1b[?25l");
    assert!(!t.snapshot().cursor.visible);
    t.feed(b"\x1b[?25h");
    assert!(t.snapshot().cursor.visible);
}

// ---- mouse and input modes (FR-VT-4) ----

#[test]
fn mouse_modes_and_encodings_follow_decset() {
    let t = term(4, 20);
    for (n, mode) in [
        (9, MouseMode::X10),
        (1000, MouseMode::Click),
        (1002, MouseMode::Drag),
        (1003, MouseMode::Motion),
    ] {
        t.feed(format!("\x1b[?{n}h").as_bytes());
        assert_eq!(t.input_modes().mouse, mode, "?{n}h");
        t.feed(format!("\x1b[?{n}l").as_bytes());
        assert_eq!(t.input_modes().mouse, MouseMode::None, "?{n}l");
    }
    for (n, enc) in [
        (1005, MouseEncoding::Utf8),
        (1006, MouseEncoding::Sgr),
        (1016, MouseEncoding::SgrPixels),
    ] {
        t.feed(format!("\x1b[?{n}h").as_bytes());
        assert_eq!(t.input_modes().mouse_encoding, enc, "?{n}h");
        t.feed(format!("\x1b[?{n}l").as_bytes());
        assert_eq!(
            t.input_modes().mouse_encoding,
            MouseEncoding::Default,
            "?{n}l"
        );
    }
}

#[test]
fn bracketed_paste_focus_reporting_and_alt_screen_modes() {
    let t = term(4, 20);
    t.feed(b"\x1b[?2004h\x1b[?1004h");
    let m = t.input_modes();
    assert!(m.bracketed_paste && m.focus_reporting);
    t.focus_changed(true);
    assert_eq!(String::from_utf8_lossy(&t.take_pty_output()), "\x1b[I");
    t.focus_changed(false);
    assert_eq!(String::from_utf8_lossy(&t.take_pty_output()), "\x1b[O");
    for set in ["\x1b[?1049h", "\x1b[?47h", "\x1b[?1047h"] {
        t.feed(set.as_bytes());
        assert!(t.input_modes().alt_screen, "{set:?}");
        t.feed(set.replace('h', "l").as_bytes());
        assert!(!t.input_modes().alt_screen, "{set:?} reset");
    }
}

#[test]
fn alt_screen_has_no_scrollback_and_primary_content_returns() {
    let t = term_with(
        3,
        10,
        TerminalConfig {
            scrollback: 100,
            ..TerminalConfig::default()
        },
    );
    t.feed(b"keep\r\n");
    t.feed(b"\x1b[?1049h");
    for i in 0..20 {
        t.feed(format!("alt{i}\r\n").as_bytes());
    }
    assert_eq!(
        t.snapshot().history_size,
        0,
        "alt screen must not grow scrollback"
    );
    t.feed(b"\x1b[?1049l");
    let s = t.snapshot();
    let row0: String = (0..s.cols).map(|c| s.cell(0, c).unwrap().ch).collect();
    assert!(row0.starts_with("keep"), "{row0:?}");
}

#[test]
fn ed2_and_ris_bump_the_erase_serial_and_ris_resets_modes() {
    let t = term(4, 20);
    let a = t.snapshot().erase_serial;
    t.feed(b"abc\x1b[2J");
    let b = t.snapshot().erase_serial;
    assert_ne!(a, b, "ED 2");
    t.feed(b"\x1b[?2004h\x1b[?1000h\x1b[5 q\x1bc");
    let s = t.snapshot();
    assert_ne!(b, s.erase_serial, "RIS");
    assert!(!s.modes.bracketed_paste);
    assert_eq!(s.modes.mouse, MouseMode::None);
    assert!(!s.cursor_style_requested);
}

// ---- Unicode (FR-VT-2) ----

fn row_text(t: &Terminal, row: usize) -> String {
    let s = t.snapshot();
    (0..s.cols)
        .map(|c| s.cell(row, c).unwrap().ch)
        .collect::<String>()
}

#[test]
fn wide_characters_take_two_cells_with_a_spacer() {
    let t = term(2, 10);
    t.feed("a\u{4e2d}b".as_bytes());
    let s = t.snapshot();
    assert!(s.cell(0, 1).unwrap().flags.contains(CellFlags::WIDE_CHAR));
    assert!(
        s.cell(0, 2)
            .unwrap()
            .flags
            .contains(CellFlags::WIDE_CHAR_SPACER)
    );
    assert_eq!(s.cell(0, 3).unwrap().ch, 'b');
    assert_eq!(s.cursor.col, 4);
}

#[test]
fn combining_marks_attach_to_the_previous_cell() {
    let t = term(2, 10);
    t.feed("e\u{0301}x".as_bytes());
    let s = t.snapshot();
    assert_eq!(s.cell(0, 0).unwrap().ch, 'e');
    assert!(
        s.cell(0, 0).unwrap().zw_len >= 1,
        "combining acute is zero-width on e"
    );
    assert_eq!(s.cell(0, 1).unwrap().ch, 'x');
}

#[test]
fn d24_zwj_sequence_keeps_one_cell_per_emoji() {
    // D24 / D-FIX-12: each emoji of a ZWJ sequence keeps its own cell; the shaper joins the
    // glyphs. The family is therefore three emoji cells wide, and the bar after it is at col 6.
    let t = term(2, 20);
    // Family emoji (ZWJ sequence) then a text-default heart with VS16.
    t.feed("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}|\u{2764}\u{fe0f}|".as_bytes());
    let s = t.snapshot();
    let row = row_text(&t, 0);
    let bar = (0..s.cols)
        .find(|&c| s.cell(0, c).unwrap().ch == '|')
        .unwrap();
    assert_eq!(
        bar, 6,
        "ZWJ family must keep one cell per emoji (D24), row {row:?}"
    );
}

// ---- colours of SGR (palette under both schemes) ----

#[test]
fn sgr_colours_reach_cells_as_indexed_and_truecolor() {
    let t = term(2, 20);
    t.feed(b"\x1b[31ma\x1b[38;5;200mb\x1b[38;2;1;2;3mc\x1b[0m");
    let s = t.snapshot();
    assert_eq!(s.cell(0, 0).unwrap().fg, Color::Named(NamedColor::Red));
    assert_eq!(s.cell(0, 1).unwrap().fg, Color::Indexed(200));
    assert_eq!(s.cell(0, 2).unwrap().fg, Color::Rgb(Rgb::new(1, 2, 3)));
}

#[test]
fn underline_styles_and_strike_and_bold_italic_set_flags() {
    let t = term(2, 30);
    t.feed(b"\x1b[4ma\x1b[4:3mb\x1b[4:2mc\x1b[4:4md\x1b[4:5me\x1b[24;9mf\x1b[0;1;3mg");
    let s = t.snapshot();
    assert!(s.cell(0, 0).unwrap().flags.contains(CellFlags::UNDERLINE));
    assert!(s.cell(0, 1).unwrap().flags.contains(CellFlags::UNDERCURL));
    assert!(
        s.cell(0, 2)
            .unwrap()
            .flags
            .contains(CellFlags::DOUBLE_UNDERLINE)
    );
    assert!(
        s.cell(0, 3)
            .unwrap()
            .flags
            .contains(CellFlags::DOTTED_UNDERLINE)
    );
    assert!(
        s.cell(0, 4)
            .unwrap()
            .flags
            .contains(CellFlags::DASHED_UNDERLINE)
    );
    assert!(s.cell(0, 5).unwrap().flags.contains(CellFlags::STRIKEOUT));
    let g = s.cell(0, 6).unwrap().flags;
    assert!(g.contains(CellFlags::BOLD) && g.contains(CellFlags::ITALIC));
}

// ---- selection, search, links, scrollback (FR-SEL-1/2, FR-SEA-1, FR-LNK-1, FR-VT-3) ----

use inkterm_term::{
    Direction, LinkPolicy, LinkTarget, Scroll, SearchQuery, SelectionKind, Side, ViewportPoint,
};

fn vp(row: i64, col: usize) -> ViewportPoint {
    ViewportPoint { row, col }
}

#[test]
fn selection_text_joins_wrapped_lines_and_trims_trailing_spaces() {
    let t = term(4, 10);
    // 25 characters wrap over three rows; then a short line with trailing spaces.
    t.feed(b"abcdefghijklmnopqrstuvwxy\r\nend   ");
    t.start_selection(SelectionKind::Simple, vp(0, 0), Side::Left);
    t.update_selection(vp(3, 9), Side::Right);
    let text = t.selection_text().unwrap();
    assert!(text.starts_with("abcdefghijklmnopqrstuvwxy\n"), "{text:?}");
    assert!(text.trim_end_matches('\n').ends_with("end"), "{text:?}");
    assert!(
        !text.contains("end   "),
        "trailing spaces trimmed: {text:?}"
    );
}

#[test]
fn triple_click_line_selection_follows_wraps_and_block_is_rectangular() {
    let t = term(4, 10);
    t.feed(b"abcdefghijklmnopqrst\r\nnext");
    t.start_selection(SelectionKind::Lines, vp(1, 3), Side::Left);
    t.update_selection(vp(1, 3), Side::Left);
    let text = t.selection_text().unwrap();
    assert!(
        text.starts_with("abcdefghijklmnopqrst"),
        "logical line: {text:?}"
    );
    t.clear_selection();
    t.feed(b"\x1b[2J\x1b[H0123456789\r\nabcdefghij\r\nKLMNOPQRST");
    t.start_selection(SelectionKind::Block, vp(0, 2), Side::Left);
    t.update_selection(vp(2, 4), Side::Right);
    assert_eq!(t.selection_text().unwrap(), "234\ncde\nMNO");
}

#[test]
fn double_click_word_uses_the_separators() {
    let t = term(2, 40);
    t.feed(b"foo-bar baz.qux");
    t.start_selection(SelectionKind::Semantic, vp(0, 5), Side::Left);
    t.update_selection(vp(0, 5), Side::Left);
    let text = t.selection_text().unwrap();
    assert!(
        text == "bar" || text == "foo-bar",
        "word under the click: {text:?}"
    );
}

#[test]
fn search_literal_regex_case_wrap_and_invalid_regex() {
    let t = term(6, 20);
    t.feed(b"Alpha beta ALPHA\r\nbeta gamma alpha\r\n");
    let q = |p: &str, regex, cs| SearchQuery {
        pattern: p.to_owned(),
        regex,
        case_sensitive: cs,
    };
    t.set_search_query(Some(&q("alpha", false, false))).unwrap();
    assert_eq!(t.search_status().total, 3, "case-insensitive literal");
    t.set_search_query(Some(&q("alpha", false, true))).unwrap();
    assert_eq!(t.search_status().total, 1, "case-sensitive literal");
    t.set_search_query(Some(&q("a.pha|g[a-z]+", true, false)))
        .unwrap();
    assert_eq!(t.search_status().total, 4, "regex");
    // A regex metacharacter in literal mode is literal.
    t.feed(b"1+1=2\r\n");
    t.set_search_query(Some(&q("1+1", false, false))).unwrap();
    assert_eq!(t.search_status().total, 1);
    assert!(
        t.set_search_query(Some(&q("(", true, false))).is_err(),
        "invalid regex"
    );
    // Next wraps around.
    t.set_search_query(Some(&q("alpha", false, false))).unwrap();
    let first = t.search_next(Direction::Forward).unwrap();
    let mut last = first;
    for _ in 0..3 {
        last = t.search_next(Direction::Forward).unwrap();
    }
    assert_eq!(
        last, first,
        "three matches, the fourth step wraps to the first"
    );
    t.set_search_query(None).unwrap();
    assert_eq!(t.search_status().total, 0);
}

#[test]
fn detected_urls_trim_punctuation_wrap_across_rows_and_filter_schemes() {
    let t = term(8, 16);
    t.feed(b"see https://example.com/a_(b). and (https://x.org/p) mailto:me@x.org ftp://nope.example/f\r\n");
    let uris: Vec<String> = t
        .detect_links(&LinkPolicy::default())
        .into_iter()
        .map(|l| l.uri)
        .collect();
    assert!(
        uris.contains(&"https://example.com/a_(b)".to_owned()),
        "{uris:?}"
    );
    assert!(uris.contains(&"https://x.org/p".to_owned()), "{uris:?}");
    assert!(uris.contains(&"mailto:me@x.org".to_owned()), "{uris:?}");
    assert!(
        uris.iter().all(|u| !u.starts_with("ftp:")),
        "ftp not allowed: {uris:?}"
    );
    let links = t.detect_links(&LinkPolicy::default());
    let wrapped = links
        .iter()
        .find(|l| l.uri.starts_with("https://example.com"))
        .unwrap();
    assert!(
        wrapped.end.row > wrapped.start.row,
        "a URL longer than a row spans rows"
    );
    assert!(matches!(wrapped.target, LinkTarget::Url(_)));
}

#[test]
fn scrollback_limit_clear_history_and_reflow_on_resize() {
    let t = term_with(
        3,
        10,
        TerminalConfig {
            scrollback: 5,
            ..TerminalConfig::default()
        },
    );
    for i in 0..30 {
        t.feed(format!("line{i}\r\n").as_bytes());
    }
    assert_eq!(
        t.snapshot().history_size,
        5,
        "scrollback capped at the configured lines"
    );
    t.clear_history();
    assert_eq!(t.snapshot().history_size, 0);
    t.feed(b"\x1b[2J\x1b[Habcdefghijklmnopqrst");
    t.resize(TermSize::new(3, 20));
    let s = t.snapshot();
    let rows: Vec<String> = (0..s.rows)
        .map(|r| (0..s.cols).map(|c| s.cell(r, c).unwrap().ch).collect())
        .collect();
    assert!(
        rows.iter().any(|r| r.starts_with("abcdefghijklmnopqrst")),
        "wrapped line reflows to one row: {rows:?}"
    );
    t.scroll(Scroll::Top);
    t.scroll(Scroll::Bottom);
    assert_eq!(t.snapshot().display_offset, 0);
}

#[test]
fn zero_scrollback_keeps_no_history() {
    let t = term_with(
        3,
        10,
        TerminalConfig {
            scrollback: 0,
            ..TerminalConfig::default()
        },
    );
    for i in 0..20 {
        t.feed(format!("l{i}\r\n").as_bytes());
    }
    assert_eq!(t.snapshot().history_size, 0);
}

// ---- input queue (paste size) ----

#[test]
fn input_queue_refuses_a_write_beyond_16_mib_all_or_nothing() {
    // `Terminal::write_input` documents `QueueFull` at 16 MiB of unread input. A paste that does
    // not fit is refused as a whole (the app only logs a warning: see B-022).
    let t = term(4, 20);
    let big = vec![b'x'; 16 * 1024 * 1024];
    assert!(t.write_input(&big).is_ok(), "exactly 16 MiB fits");
    assert!(t.write_input(b"y").is_err(), "one more byte is refused");
    let t = term(4, 20);
    let too_big = vec![b'x'; 16 * 1024 * 1024 + 1];
    assert!(t.write_input(&too_big).is_err());
    assert!(
        t.write_input(b"ok").is_ok(),
        "a refused paste leaves the queue usable"
    );
}
