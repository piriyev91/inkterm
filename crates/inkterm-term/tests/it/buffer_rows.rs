//! `Terminal::buffer_rows`: whole buffer under one lock, viewport untouched.

use inkterm_term::{Scroll, TermSize, Terminal, TerminalConfig};

fn term(rows: u16, cols: u16) -> Terminal {
    Terminal::headless(TermSize::new(rows, cols), TerminalConfig::default())
}

#[test]
fn history_then_screen_with_wrap_flags_and_no_scroll() {
    let t = term(3, 6);
    for i in 0..8 {
        t.feed(format!("l{i}\r\n").as_bytes());
    }
    t.feed(b"abcdefgh");
    t.scroll(Scroll::Lines(2));
    let before = t.snapshot().display_offset;
    let rows = t.buffer_rows();
    assert_eq!(t.snapshot().display_offset, before);
    assert_eq!(rows.len(), t.snapshot().history_size + 3);
    assert_eq!(rows[0].0.trim_end(), "l0");
    assert!(!rows[0].1);
    let n = rows.len();
    assert_eq!(rows[n - 2].0, "abcdef");
    assert!(rows[n - 2].1, "soft-wrapped row");
    assert_eq!(rows[n - 1].0.trim_end(), "gh");
}

#[test]
fn tabs_wide_and_combining() {
    let t = term(2, 16);
    t.feed("a\tb \u{4e2d}e\u{301}".as_bytes());
    let rows = t.buffer_rows();
    let first = rows[0].0.trim_end();
    assert!(!first.contains('\t'));
    assert!(first.starts_with("a "));
    assert!(first.ends_with("b \u{4e2d}e\u{301}"));
}
