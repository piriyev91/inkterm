//! T-REF, own fixtures: recorded byte streams in `tests/ref/ours/*.bin` (size in `*.size`)
//! replayed into a headless `Terminal` through the public API; grid (history and screen),
//! attributes, cursor, modes and PTY replies are compared with `insta` snapshots.
//!
//! Update after an intended change: `INSTA_UPDATE=always cargo test -p inkterm-term --test
//! t_ref`, then review the diff of `tests/snapshots/`.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use inkterm_term::{CellFlags, Color, Scroll, Snapshot, TermSize, Terminal, TerminalConfig};

fn flags_text(f: CellFlags) -> String {
    let names = [
        (CellFlags::BOLD, "bold"),
        (CellFlags::DIM, "dim"),
        (CellFlags::ITALIC, "italic"),
        (CellFlags::UNDERLINE, "underline"),
        (CellFlags::DOUBLE_UNDERLINE, "double"),
        (CellFlags::UNDERCURL, "curl"),
        (CellFlags::DOTTED_UNDERLINE, "dotted"),
        (CellFlags::DASHED_UNDERLINE, "dashed"),
        (CellFlags::INVERSE, "inverse"),
        (CellFlags::HIDDEN, "hidden"),
        (CellFlags::STRIKEOUT, "strike"),
        (CellFlags::WIDE_CHAR, "wide"),
        (CellFlags::WIDE_CHAR_SPACER, "spacer"),
        (CellFlags::LEADING_WIDE_CHAR_SPACER, "lead-spacer"),
        (CellFlags::WRAPLINE, "wrap"),
    ];
    names
        .iter()
        .filter(|(f2, _)| f.contains(*f2))
        .map(|(_, n)| *n)
        .collect::<Vec<_>>()
        .join("+")
}

fn color_text(c: Color) -> String {
    match c {
        Color::Named(n) => format!("{n:?}"),
        Color::Indexed(i) => format!("#{i}"),
        Color::Rgb(c) => format!("rgb({},{},{})", c.r, c.g, c.b),
    }
}

/// Text rows plus runs of non-default attributes for one snapshot (viewport).
fn dump_rows(t: &Terminal, s: &Snapshot, out: &mut String, label: &str) {
    let _ = writeln!(out, "--- {label}");
    for row in 0..s.rows {
        let _ = writeln!(out, "{row:02}|{}|", s.row_text(row));
    }
    for row in 0..s.rows {
        let mut col = 0;
        while col < s.cols {
            let Some(cell) = s.cell(row, col) else { break };
            let key = (
                cell.fg,
                cell.bg,
                cell.flags,
                cell.underline_color,
                cell.hyperlink,
            );
            let mut end = col + 1;
            while end < s.cols
                && s.cell(row, end)
                    .is_some_and(|c| (c.fg, c.bg, c.flags, c.underline_color, c.hyperlink) == key)
            {
                end += 1;
            }
            let plain_fg = matches!(cell.fg, Color::Named(inkterm_term::NamedColor::Foreground));
            let plain_bg = matches!(cell.bg, Color::Named(inkterm_term::NamedColor::Background));
            if !plain_fg
                || !plain_bg
                || cell.flags != CellFlags::empty()
                || cell.underline_color.is_some()
                || cell.hyperlink != 0
            {
                let link = if cell.hyperlink == 0 {
                    String::new()
                } else {
                    format!(" link={}", t.hyperlink(cell.hyperlink).unwrap_or_default())
                };
                let ul = cell
                    .underline_color
                    .map(|c| format!(" ul={}", color_text(c)))
                    .unwrap_or_default();
                let _ = writeln!(
                    out,
                    "  r{row} c{col}-{} fg={} bg={} [{}]{ul}{link}",
                    end - 1,
                    color_text(cell.fg),
                    color_text(cell.bg),
                    flags_text(cell.flags)
                );
            }
            col = end;
        }
    }
}

fn replay(name: &str) -> std::io::Result<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ref/ours");
    let bytes = fs::read(dir.join(format!("{name}.bin")))?;
    let size = fs::read_to_string(dir.join(format!("{name}.size")))?;
    let mut it = size
        .split_whitespace()
        .filter_map(|v| v.parse::<u16>().ok());
    let (rows, cols) = (it.next().unwrap_or(24), it.next().unwrap_or(80));
    let t = Terminal::headless(
        TermSize::new(rows, cols),
        TerminalConfig {
            scrollback: 100,
            ..TerminalConfig::default()
        },
    );
    t.feed(&bytes);

    let mut out = String::new();
    let s = t.snapshot();
    let _ = writeln!(
        out,
        "size {}x{} cursor {:?} history {}",
        s.rows, s.cols, s.cursor, s.history_size
    );
    let _ = writeln!(out, "modes {:?}", s.modes);
    // The version is a build fact, not behaviour: masking it keeps this snapshot stable across
    // a version bump (the DCS reply carries `inkterm_term::VERSION`).
    let replies = String::from_utf8_lossy(&t.take_pty_output()).replace(
        &format!("Inkterm {}", inkterm_term::VERSION),
        "Inkterm <version>",
    );
    let _ = writeln!(out, "pty replies {replies:?}");
    let events: Vec<String> = t.take_events().iter().map(|e| format!("{e:?}")).collect();
    let _ = writeln!(out, "events {events:?}");
    dump_rows(&t, &s, &mut out, "screen");
    if s.history_size > 0 {
        t.scroll(Scroll::Top);
        let h = t.snapshot();
        dump_rows(&t, &h, &mut out, "top of history");
    }
    Ok(out)
}

macro_rules! ref_tests {
    ($($name:ident)*) => {
        $(
            #[test]
            fn $name() {
                insta::assert_snapshot!(stringify!($name), replay(stringify!($name)).expect("fixture"));
            }
        )*
    };
}

ref_tests! {
    scroll_region
    scroll_region_reverse_index
    alt_screen
    alt_screen_47_1047
    autowrap
    wide_chars
    combining_and_emoji
    tabs
    charsets
    sgr
    erase
    insert_delete_lines
    origin_mode
    save_restore_cursor
    decaln_and_ris
    hyperlinks
    history_scroll
    consumed_protocols
}
