//! M3 protocol features of the core through the public API: OSC 52 (SEC-2), OSC 8 and URL
//! detection (FR-LNK-1, SEC-4, SEC-6), colour queries (FR-VT-5), focus reporting and mouse
//! modes (FR-VT-4), search (FR-SEA-1).

use inkterm_term::{
    ClipboardKind, Direction, LinkPolicy, LinkSource, LinkTarget, MouseEncoding, MouseMode,
    NamedColor, Palette, Rgb, SearchQuery, TermEvent, TermSize, Terminal, TerminalConfig,
    ViewportPoint, check_link,
};

fn term(rows: u16, cols: u16) -> Terminal {
    Terminal::headless(TermSize::new(rows, cols), TerminalConfig::default())
}

fn term_with(rows: u16, cols: u16, config: TerminalConfig) -> Terminal {
    Terminal::headless(TermSize::new(rows, cols), config)
}

fn replies(t: &Terminal, input: &[u8]) -> Vec<u8> {
    let _ = t.take_pty_output();
    t.feed(input);
    t.take_pty_output()
}

fn clipboard_stores(t: &Terminal) -> Vec<(ClipboardKind, String)> {
    t.take_events()
        .into_iter()
        .filter_map(|e| match e {
            TermEvent::ClipboardStore(kind, text) => Some((kind, text)),
            _ => None,
        })
        .collect()
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

// ---- OSC 52 (SEC-2) ----

#[test]
fn osc52_store_maps_every_selector_to_the_system_clipboard() {
    let t = term(4, 20);
    assert_eq!(base64(b"hello"), "aGVsbG8=");
    for selector in ["c", "p", "s", "", "pc"] {
        t.feed(format!("\x1b]52;{selector};aGVsbG8=\x07").as_bytes());
        assert_eq!(
            clipboard_stores(&t),
            vec![(ClipboardKind::Clipboard, "hello".to_owned())],
            "selector {selector:?}"
        );
    }
}

#[test]
fn osc52_store_respects_the_size_limit() {
    let config = TerminalConfig {
        osc52_max_bytes: 4,
        ..TerminalConfig::default()
    };
    let t = term_with(4, 20, config);
    t.feed(b"\x1b]52;c;aGVsbG8=\x07");
    assert!(clipboard_stores(&t).is_empty(), "5 bytes > 4");
    t.feed(b"\x1b]52;c;aGV5\x07");
    assert_eq!(
        clipboard_stores(&t),
        vec![(ClipboardKind::Clipboard, "hey".to_owned())]
    );
    // A payload far over the limit is dropped while streaming; the text after it prints.
    let mut big = b"\x1b]52;c;".to_vec();
    big.extend(base64(&[b'a'; 4096]).bytes());
    big.extend_from_slice(b"\x07ok");
    t.feed(&big);
    assert!(clipboard_stores(&t).is_empty());
    assert_eq!(t.snapshot().row_text(0), "ok");
}

#[test]
fn osc52_store_of_half_a_mebibyte_passes_with_the_default_limit() {
    let t = term(4, 20);
    let text = vec![b'x'; 512 * 1024];
    t.feed(format!("\x1b]52;c;{}\x07", base64(&text)).as_bytes());
    let stores = clipboard_stores(&t);
    assert_eq!(stores.len(), 1);
    assert_eq!(stores[0].1.len(), 512 * 1024);
}

#[test]
fn osc52_default_limit_is_the_most_that_fits_in_one_mebibyte_of_base64() {
    assert_eq!(TerminalConfig::default().osc52_max_bytes, 786_432);
    let t = term(4, 20);
    let text = vec![b'x'; 786_432];
    t.feed(format!("\x1b]52;c;{}\x07", base64(&text)).as_bytes());
    assert_eq!(clipboard_stores(&t).len(), 1);
    let text = vec![b'x'; 786_433];
    t.feed(format!("\x1b]52;c;{}\x07ok", base64(&text)).as_bytes());
    assert!(clipboard_stores(&t).is_empty());
    assert_eq!(t.snapshot().row_text(0), "ok");
}

#[test]
fn osc52_invalid_base64_or_utf8_is_ignored() {
    let t = term(4, 20);
    t.feed(b"\x1b]52;c;!!!not-base64\x07");
    t.feed(b"\x1b]52;c;/w==\x07"); // 0xFF: not UTF-8
    t.feed(b"\x1b]52;x;aGVsbG8=\x07"); // unknown selector
    assert!(clipboard_stores(&t).is_empty());
}

#[test]
fn osc52_write_can_be_disabled() {
    let config = TerminalConfig {
        osc52_write: false,
        ..TerminalConfig::default()
    };
    let t = term_with(4, 20, config);
    t.feed(b"\x1b]52;c;aGVsbG8=\x07");
    assert!(clipboard_stores(&t).is_empty());
}

#[test]
fn osc52_read_is_an_event_answered_only_after_confirmation() {
    let config = TerminalConfig {
        osc52_read: true,
        ..TerminalConfig::default()
    };
    let t = term_with(4, 20, config);
    assert_eq!(replies(&t, b"\x1b]52;c;?\x07"), b"");
    assert_eq!(
        t.take_events(),
        vec![TermEvent::ClipboardLoadRequest(ClipboardKind::Clipboard)]
    );
    assert_eq!(t.pending_clipboard_loads(), 1);
    t.answer_clipboard_load("hello");
    assert_eq!(t.take_pty_output(), b"\x1b]52;c;aGVsbG8=\x07");
    assert_eq!(t.pending_clipboard_loads(), 0);

    // Declined: nothing is written, and a later answer has nothing to answer.
    assert_eq!(replies(&t, b"\x1b]52;s;?\x1b\\"), b"");
    let _ = t.take_events();
    t.deny_clipboard_load();
    t.answer_clipboard_load("secret");
    assert_eq!(t.take_pty_output(), b"");

    // Turning reading off drops pending requests.
    t.feed(b"\x1b]52;c;?\x07");
    t.set_config(TerminalConfig::default());
    t.answer_clipboard_load("secret");
    assert_eq!(t.take_pty_output(), b"");
}

// ---- OSC 8 and URL detection (FR-LNK-1, SEC-4, SEC-6) ----

#[test]
fn osc8_ids_and_uris_are_in_the_snapshot() {
    let t = term(3, 30);
    t.feed(b"\x1b]8;id=doc1;https://example.com/a\x1b\\A\x1b]8;;\x1b\\ ");
    t.feed(b"\x1b]8;;https://example.com/b\x07B\x1b]8;;\x07");
    let s = t.snapshot();
    let a = s.cell(0, 0).copied().unwrap_or_default();
    let b = s.cell(0, 2).copied().unwrap_or_default();
    let info_a = s.hyperlink_of(&a).cloned();
    let info_b = s.hyperlink_of(&b).cloned();
    assert_eq!(s.hyperlinks.len(), 2);
    let info_a = info_a.unwrap_or_else(|| panic!("link a"));
    assert_eq!(info_a.id.as_deref(), Some("doc1"));
    assert_eq!(info_a.uri, "https://example.com/a");
    let info_b = info_b.unwrap_or_else(|| panic!("link b"));
    assert_eq!(info_b.id, None, "no id= given");
    assert_eq!(info_b.uri, "https://example.com/b");
    assert_eq!(t.hyperlink_info(a.hyperlink), Some(info_a));
}

#[test]
fn hyperlink_limits_are_enforced() {
    let t = term(3, 10);
    let ok_uri = format!("http://x/{}", "u".repeat(2083 - 9));
    let long_uri = format!("{ok_uri}u");
    let ok_id = "i".repeat(250);
    let long_id = "i".repeat(251);
    let row = |id: &str, uri: &str| -> bool {
        t.feed(format!("\x1b[H\x1b[2J\x1b]8;id={id};{uri}\x1b\\L\x1b]8;;\x1b\\").as_bytes());
        t.snapshot().cell(0, 0).is_some_and(|c| c.hyperlink != 0)
    };
    assert!(row(&ok_id, &ok_uri));
    assert!(!row(&ok_id, &long_uri));
    assert!(!row(&long_id, &ok_uri));
}

#[test]
fn urls_are_detected_over_wrapped_rows_with_their_cell_range() {
    let t = term(4, 20);
    // 30 characters on 20 columns: the URL wraps onto the second row.
    t.feed(b"see https://example.com/abcdef.");
    let links = t.detect_links(&LinkPolicy::default());
    assert_eq!(links.len(), 1);
    let link = &links[0];
    assert_eq!(link.uri, "https://example.com/abcdef");
    assert_eq!(link.start, ViewportPoint { row: 0, col: 4 });
    assert_eq!(link.end, ViewportPoint { row: 1, col: 9 });
    assert_eq!(link.source, LinkSource::Detected);
    assert_eq!(
        link.target,
        LinkTarget::Url("https://example.com/abcdef".to_owned())
    );
}

#[test]
fn url_detection_follows_the_scheme_list() {
    let t = term(4, 60);
    t.feed(b"http://a.example ftp://b.example mailto:me@example.com (http://c.example/x)");
    let all: Vec<String> = t
        .detect_links(&LinkPolicy::default())
        .into_iter()
        .map(|l| l.uri)
        .collect();
    assert_eq!(
        all,
        vec![
            "http://a.example",
            "mailto:me@example.com",
            "http://c.example/x"
        ]
    );
    let only_https = LinkPolicy {
        schemes: vec!["https".to_owned()],
        local_hosts: Vec::new(),
        detect_urls: true,
    };
    assert!(t.detect_links(&only_https).is_empty());
    let none = LinkPolicy {
        schemes: Vec::new(),
        local_hosts: Vec::new(),
        detect_urls: true,
    };
    assert!(t.detect_links(&none).is_empty());
}

#[test]
fn url_followed_by_a_long_bracket_run_is_detected_quickly() {
    // Regression: trimming used to be quadratic in the closing brackets (4 s for 200 000).
    let t = Terminal::headless(
        TermSize::new(24, 80),
        TerminalConfig {
            scrollback: 2000,
            ..TerminalConfig::default()
        },
    );
    let mut line = b"http://a".to_vec();
    line.extend(std::iter::repeat_n(b']', 100 * 1024));
    t.feed(&line);
    let started = std::time::Instant::now();
    let links = t.detect_links(&LinkPolicy::default());
    let elapsed = started.elapsed();
    let bound = if cfg!(debug_assertions) { 500 } else { 100 };
    assert!(elapsed.as_millis() < bound, "took {elapsed:?}");
    assert!(
        links.is_empty(),
        "over the URL length limit before trimming"
    );
    // A short run is trimmed as before.
    t.feed(b"\r\nhttp://b]]]");
    let uris: Vec<String> = t
        .detect_links(&LinkPolicy::default())
        .into_iter()
        .map(|l| l.uri)
        .collect();
    assert_eq!(uris, vec!["http://b"]);
}

#[test]
fn detected_url_overlapping_an_osc8_run_is_skipped() {
    let t = term(3, 60);
    t.feed(b"http://plain.example/\x1b]8;;https://other.example\x1b\\tail\x1b]8;;\x1b\\");
    let links = t.detect_links(&LinkPolicy::default());
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].source, LinkSource::Osc8);
}

#[test]
fn file_links_only_for_the_local_host() {
    let t = term(4, 80);
    t.feed(b"file:///tmp/a%20b file://mac.local/etc/hosts file://evil.example/x");
    let policy = LinkPolicy {
        local_hosts: vec!["mac.local".to_owned()],
        ..LinkPolicy::default()
    };
    let targets: Vec<LinkTarget> = t
        .detect_links(&policy)
        .into_iter()
        .map(|l| l.target)
        .collect();
    assert_eq!(
        targets,
        vec![
            LinkTarget::File("/tmp/a b".into()),
            LinkTarget::File("/etc/hosts".into())
        ]
    );
}

#[test]
fn osc8_links_are_reported_only_with_an_allowed_scheme() {
    let t = term(3, 40);
    t.feed(b"\x1b]8;;https://ok.example\x1b\\good\x1b]8;;\x1b\\ ");
    t.feed(b"\x1b]8;;javascript:alert(1)\x1b\\bad\x1b]8;;\x1b\\");
    let links = t.detect_links(&LinkPolicy::default());
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].source, LinkSource::Osc8);
    assert_eq!(links[0].uri, "https://ok.example");
    assert_eq!(links[0].start, ViewportPoint { row: 0, col: 0 });
    assert_eq!(links[0].end, ViewportPoint { row: 0, col: 3 });
}

// ---- Colour queries (FR-VT-5) ----

#[test]
fn colour_queries_reply_with_the_palette_and_overrides_and_resets() {
    let t = term(3, 20);
    let palette = Palette {
        foreground: Rgb::new(0x10, 0x20, 0x30),
        background: Rgb::new(0xf0, 0xe0, 0xd0),
        cursor: Rgb::new(0xaa, 0xbb, 0xcc),
        ..Palette::default()
    };
    t.set_palette(palette);
    assert_eq!(
        replies(&t, b"\x1b]10;?\x07\x1b]11;?\x07\x1b]12;?\x07"),
        b"\x1b]10;rgb:1010/2020/3030\x07\x1b]11;rgb:f0f0/e0e0/d0d0\x07\x1b]12;rgb:aaaa/bbbb/cccc\x07"
    );
    // OSC 10/11/12 set, then 110/111/112 reset to the palette.
    t.feed(b"\x1b]10;#010203\x07\x1b]11;rgb:04/05/06\x07\x1b]12;#070809\x07");
    assert_eq!(t.color(NamedColor::Foreground.index()), Rgb::new(1, 2, 3));
    assert_eq!(
        replies(&t, b"\x1b]10;?\x07\x1b]11;?\x07\x1b]12;?\x07"),
        b"\x1b]10;rgb:0101/0202/0303\x07\x1b]11;rgb:0404/0505/0606\x07\x1b]12;rgb:0707/0808/0909\x07"
    );
    t.feed(b"\x1b]110\x07\x1b]111\x07\x1b]112\x07");
    assert_eq!(
        replies(&t, b"\x1b]10;?\x07\x1b]11;?\x07\x1b]12;?\x07"),
        b"\x1b]10;rgb:1010/2020/3030\x07\x1b]11;rgb:f0f0/e0e0/d0d0\x07\x1b]12;rgb:aaaa/bbbb/cccc\x07"
    );
    // OSC 4 set / query / OSC 104 reset (one index and all).
    let red = Palette::default().ansi[1];
    t.feed(b"\x1b]4;1;rgb:12/34/56;2;#abcdef\x07");
    assert_eq!(
        replies(&t, b"\x1b]4;1;?\x07"),
        b"\x1b]4;1;rgb:1212/3434/5656\x07"
    );
    t.feed(b"\x1b]104;1\x07");
    assert_eq!(t.color(1), red);
    assert_eq!(t.color(2), Rgb::new(0xab, 0xcd, 0xef));
    t.feed(b"\x1b]104\x07");
    assert_eq!(t.color(2), Palette::default().ansi[2]);
    // Cube and grey ramp come from the palette's 256-colour table.
    assert_eq!(
        replies(&t, b"\x1b]4;196;?\x07"),
        b"\x1b]4;196;rgb:ffff/0000/0000\x07"
    );
}

// ---- Focus reporting and mouse modes (FR-VT-4) ----

#[test]
fn focus_reports_only_when_mode_1004_is_set() {
    let t = term(3, 20);
    t.focus_changed(true);
    assert_eq!(t.take_pty_output(), b"");
    t.feed(b"\x1b[?1004h");
    assert!(t.input_modes().focus_reporting);
    t.focus_changed(true);
    t.focus_changed(false);
    assert_eq!(t.take_pty_output(), b"\x1b[I\x1b[O");
    t.feed(b"\x1b[?1004l");
    t.focus_changed(false);
    assert_eq!(t.take_pty_output(), b"");
}

#[test]
fn mouse_modes_and_encodings_are_exposed() {
    let t = term(3, 20);
    let m = |t: &Terminal| (t.input_modes().mouse, t.input_modes().mouse_encoding);
    assert_eq!(m(&t), (MouseMode::None, MouseEncoding::Default));
    for (set, mode) in [
        (&b"\x1b[?9h"[..], MouseMode::X10),
        (b"\x1b[?1000h", MouseMode::Click),
        (b"\x1b[?1002h", MouseMode::Drag),
        (b"\x1b[?1003h", MouseMode::Motion),
    ] {
        t.feed(set);
        assert_eq!(t.input_modes().mouse, mode);
    }
    t.feed(b"\x1b[?1003l");
    assert_eq!(t.input_modes().mouse, MouseMode::None);
    for (set, encoding) in [
        (&b"\x1b[?1005h"[..], MouseEncoding::Utf8),
        (b"\x1b[?1006h", MouseEncoding::Sgr),
        (b"\x1b[?1016h", MouseEncoding::SgrPixels),
    ] {
        t.feed(set);
        assert_eq!(t.input_modes().mouse_encoding, encoding);
    }
    t.feed(b"\x1b[?1016l\x1b[?1006l\x1b[?1005l");
    assert_eq!(t.input_modes().mouse_encoding, MouseEncoding::Default);
}

// ---- Search (FR-SEA-1) ----

fn query(pattern: &str, regex: bool, case_sensitive: bool) -> SearchQuery {
    SearchQuery {
        pattern: pattern.to_owned(),
        regex,
        case_sensitive,
    }
}

#[test]
fn search_literal_regex_and_case() {
    let t = term(4, 30);
    t.feed(b"a.b axb\r\nFoo foo FOO");
    t.set_search_query(Some(&query("a.b", false, false)))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.search_status().total, 1, "literal: the dot is a dot");
    t.set_search_query(Some(&query("a.b", true, false)))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.search_status().total, 2);
    t.set_search_query(Some(&query("foo", false, false)))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.search_status().total, 3);
    t.set_search_query(Some(&query("foo", false, true)))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.search_status().total, 1);
    t.set_search_query(Some(&query("Foo", false, false)))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.search_status().total, 3, "insensitive despite upper case");
    assert!(t.set_search_query(Some(&query("(", true, false))).is_err());
    assert!(t.set_search_query(Some(&query("(", false, false))).is_ok());
    t.set_search_query(None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.search_status().total, 0);
}

#[test]
fn search_matches_span_wrapped_rows() {
    let t = term(4, 10);
    t.feed(b"xxxxxxxhello world");
    t.set_search_query(Some(&query("hello", false, false)))
        .unwrap_or_else(|e| panic!("{e}"));
    let matches = t.search_viewport_matches();
    assert_eq!(matches.len(), 1);
    let s = t.snapshot();
    assert_eq!(matches[0].start.line, s.lines[0].id);
    assert_eq!(matches[0].start.col, 7);
    assert_eq!(matches[0].end.line, s.lines[1].id);
    assert_eq!(matches[0].end.col, 1);
    assert_eq!(s.search_matches.len(), 1);
    assert_eq!(s.search_matches[0].end, ViewportPoint { row: 1, col: 1 });
}

#[test]
fn search_next_previous_wrap_and_counter() {
    let t = term(5, 20);
    t.feed(b"foo 1\r\nfoo 2\r\nfoo 3\r\n");
    t.set_search_query(Some(&query("foo", false, false)))
        .unwrap_or_else(|e| panic!("{e}"));
    let rows = |t: &Terminal| -> Vec<usize> {
        let s = t.snapshot();
        t.search_viewport_matches()
            .iter()
            .map(|m| {
                s.lines
                    .iter()
                    .position(|l| l.id == m.start.line)
                    .unwrap_or(99)
            })
            .collect()
    };
    assert_eq!(rows(&t), vec![0, 1, 2]);
    let status = t.search_status();
    assert_eq!(
        (status.total, status.capped, status.focused),
        (3, false, None)
    );
    // The cursor is below every match: forward wraps to the first.
    let mut seen = Vec::new();
    for _ in 0..4 {
        let _ = t.search_next_range(Direction::Forward);
        seen.push(t.search_status().focused);
    }
    assert_eq!(seen, vec![Some(0), Some(1), Some(2), Some(0)]);
    let _ = t.search_next_range(Direction::Backward);
    assert_eq!(t.search_status().focused, Some(2), "backward wraps too");
}

#[test]
fn search_focus_and_counter_are_stable_across_new_output() {
    let config = TerminalConfig {
        scrollback: 100,
        ..TerminalConfig::default()
    };
    let t = term_with(4, 20, config);
    t.feed(b"one needle\r\ntwo needle\r\n");
    t.set_search_query(Some(&query("needle", false, false)))
        .unwrap_or_else(|e| panic!("{e}"));
    let first = t.search_next_range(Direction::Forward);
    assert!(first.is_some());
    assert_eq!(t.search_status().focused, Some(0));
    // New output scrolls both matches into history.
    for i in 0..10 {
        t.feed(format!("line {i}\r\n").as_bytes());
    }
    assert_eq!(t.search_focused(), first);
    let status = t.search_status();
    assert_eq!((status.total, status.focused), (2, Some(0)));
    let second = t.search_next_range(Direction::Forward);
    assert_ne!(second, first);
    assert_eq!(t.search_status().focused, Some(1));
    // The focused match was scrolled into view.
    let s = t.snapshot();
    assert!(s.focused_match.is_some());
    assert!(s.display_offset > 0);
}

#[test]
fn detect_urls_false_finds_no_plain_url_but_keeps_osc8() {
    // `links.detect_urls = false`: plain text is no link; an explicit OSC 8 link still is.
    let t = term(4, 80);
    t.feed(b"see http://a.example now \x1b]8;;https://b.example\x07link\x1b]8;;\x07");
    let off = LinkPolicy {
        detect_urls: false,
        ..LinkPolicy::default()
    };
    let links = t.detect_links(&off);
    assert_eq!(links.len(), 1, "{links:?}");
    assert_eq!(links[0].uri, "https://b.example");
    assert!(matches!(links[0].source, LinkSource::Osc8));
    assert_eq!(t.detect_links(&LinkPolicy::default()).len(), 2);
}

#[test]
fn activation_rejects_a_scheme_removed_after_detection() {
    // A link detected under the old policy is checked again against the current one at click.
    let t = term(4, 80);
    t.feed(b"http://a.example");
    let links = t.detect_links(&LinkPolicy::default());
    assert_eq!(links.len(), 1, "{links:?}");
    let only_https = LinkPolicy {
        schemes: vec!["https".to_owned()],
        ..LinkPolicy::default()
    };
    assert_eq!(check_link(&links[0].uri, &only_https), None);
}
