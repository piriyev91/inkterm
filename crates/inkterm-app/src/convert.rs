//! Terminal snapshot -> render-side cell model (SPEC 5.6 "Collect"). Keeps `inkterm-render`
//! free of `inkterm-term` types.

use inkterm_render::grid::{CursorStyle, GridCell, GridCursor, GridRow, flags};
use inkterm_render::model::blink::BlinkInputs;
use inkterm_render::model::palette::TermColor;

use crate::cli::CursorSkin;
use inkterm_term::{
    Cell, CellFlags, Color, CursorShape, Damage, LineId, NamedColor, Screen, Snapshot,
};

/// How the configuration recolours cells (`font.bold_is_bright`, `colors.palette`,
/// `colors.foreground`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ColorPolicy {
    /// Bold text in ANSI colours 0..7 uses the bright 8..15.
    pub bold_is_bright: bool,
    /// Replacement of the 16 ANSI colours, `0xRRGGBB`.
    pub palette: Option<[u32; 16]>,
    /// Replacement of the default foreground, `0xRRGGBB`.
    pub foreground: Option<u32>,
}

fn rgb_of(v: u32) -> TermColor {
    TermColor::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl ColorPolicy {
    fn apply(&self, c: TermColor, bold: bool, is_fg: bool) -> TermColor {
        match c {
            TermColor::Indexed(i) if i < 16 => {
                let i = if self.bold_is_bright && bold && is_fg && i < 8 {
                    i + 8
                } else {
                    i
                };
                self.palette
                    .map_or(TermColor::Indexed(i), |p| rgb_of(p[usize::from(i)]))
            }
            TermColor::Default if is_fg => self.foreground.map_or(c, rgb_of),
            _ => c,
        }
    }
}

/// Resolves a cell colour to the renderer's colour; `true` when the colour is a dim variant
/// (drawn as faint).
#[must_use]
pub fn color(c: Color) -> (TermColor, bool) {
    match c {
        Color::Indexed(i) => (TermColor::Indexed(i), false),
        Color::Rgb(rgb) => (TermColor::Rgb(rgb.r, rgb.g, rgb.b), false),
        Color::Named(n) => named(n),
    }
}

fn named(n: NamedColor) -> (TermColor, bool) {
    let idx = n.index();
    match n {
        NamedColor::Foreground
        | NamedColor::Background
        | NamedColor::Cursor
        | NamedColor::BrightForeground => (TermColor::Default, false),
        NamedColor::DimForeground => (TermColor::Default, true),
        NamedColor::DimBlack
        | NamedColor::DimRed
        | NamedColor::DimGreen
        | NamedColor::DimYellow
        | NamedColor::DimBlue
        | NamedColor::DimMagenta
        | NamedColor::DimCyan
        | NamedColor::DimWhite => (
            TermColor::Indexed(u8::try_from(idx.saturating_sub(259)).unwrap_or(0)),
            true,
        ),
        // ANSI 0..15.
        _ => (TermColor::Indexed(u8::try_from(idx).unwrap_or(0)), false),
    }
}

const FLAG_MAP: [(CellFlags, u16); 13] = [
    (CellFlags::BOLD, flags::BOLD),
    (CellFlags::DIM, flags::FAINT),
    (CellFlags::ITALIC, flags::ITALIC),
    (CellFlags::UNDERLINE, flags::UNDERLINE),
    (CellFlags::DOUBLE_UNDERLINE, flags::DOUBLE_UNDERLINE),
    (CellFlags::UNDERCURL, flags::CURLY_UNDERLINE),
    (CellFlags::DOTTED_UNDERLINE, flags::DOTTED_UNDERLINE),
    (CellFlags::DASHED_UNDERLINE, flags::DASHED_UNDERLINE),
    (CellFlags::INVERSE, flags::REVERSE),
    (CellFlags::HIDDEN, flags::HIDDEN),
    (CellFlags::STRIKEOUT, flags::STRIKE),
    (CellFlags::WIDE_CHAR, flags::WIDE),
    (CellFlags::WIDE_CHAR_SPACER, flags::SPACER),
];

/// Renderer flags of a terminal cell.
#[must_use]
pub fn cell_flags(f: CellFlags) -> u16 {
    let mut out = 0;
    for (from, to) in FLAG_MAP {
        if f.contains(from) {
            out |= to;
        }
    }
    if f.contains(CellFlags::LEADING_WIDE_CHAR_SPACER) {
        out |= flags::SPACER;
    }
    out
}

/// Seed line id: primary ids as they are, alternate-screen ids in their own space.
#[must_use]
pub fn line_id(id: LineId) -> u64 {
    match id.screen {
        Screen::Primary => id.value,
        Screen::Alternate => id.value | (1 << 63),
    }
}

fn convert_cell(cell: &Cell, zw_start: u32, policy: &ColorPolicy) -> GridCell {
    let bold = cell.flags.contains(CellFlags::BOLD);
    let (fg, dim_fg) = color(cell.fg);
    let (bg, _) = color(cell.bg);
    let (fg, bg) = (policy.apply(fg, bold, true), policy.apply(bg, bold, false));
    let mut f = cell_flags(cell.flags);
    if dim_fg {
        f |= flags::FAINT;
    }
    GridCell {
        ch: cell.ch,
        fg,
        bg,
        underline: cell
            .underline_color
            .map(|c| policy.apply(color(c).0, false, false)),
        flags: f,
        zw_start,
        zw_len: cell.zw_len,
    }
}

/// Copies viewport row `row` of `snap` into `out` (sized to `cols`), recoloured by `policy`.
pub fn row_into(snap: &Snapshot, row: usize, cols: usize, out: &mut GridRow, policy: &ColorPolicy) {
    let id = snap.lines.get(row).map_or(row as u64, |l| line_id(l.id));
    out.reset(cols, id);
    if row >= snap.rows {
        return;
    }
    for (c, dst) in out.cells.iter_mut().enumerate().take(snap.cols) {
        let Some(cell) = snap.cell(row, c) else {
            continue;
        };
        let zw = snap.zerowidth_of(cell);
        let start = u32::try_from(out.zerowidth.len()).unwrap_or(u32::MAX);
        *dst = convert_cell(cell, start, policy);
        if zw.is_empty() {
            dst.zw_len = 0;
        } else {
            out.zerowidth.extend_from_slice(zw);
            dst.zw_len = u16::try_from(zw.len()).unwrap_or(0);
        }
    }
    if snap.modes.reverse_video {
        // DECSCNM: the whole screen in reverse video (cells only; the sheet padding keeps
        // its paper colour, docs/DEVIATIONS.md D37).
        for cell in &mut out.cells {
            cell.flags ^= flags::REVERSE;
        }
    }
}

/// Viewport rows changed by `damage`, clipped to `rows`.
#[must_use]
pub fn damaged_rows(damage: &Damage, rows: usize) -> Vec<usize> {
    match damage {
        Damage::Full => (0..rows).collect(),
        Damage::Rows(ranges) => ranges
            .iter()
            .flat_map(|r| r.start.min(rows)..r.end.min(rows))
            .collect(),
    }
}

/// Cursor to draw, if visible in the viewport. Shapes requested with DECSCUSR 1..6 are always
/// honoured; the default shape (DECSCUSR 0) is the skin's (SPEC 3.8).
#[must_use]
pub fn cursor(snap: &Snapshot, focused: bool, skin: CursorSkin) -> Option<GridCursor> {
    let c = snap.cursor;
    let row = c.row?;
    if !c.visible {
        return None;
    }
    let (style, focused) = if snap.cursor_style_requested {
        match c.shape {
            CursorShape::Block => (CursorStyle::Block, focused),
            CursorShape::HollowBlock => (CursorStyle::Block, false),
            CursorShape::Underline => (CursorStyle::Underline, focused),
            CursorShape::Beam => (CursorStyle::Bar, focused),
        }
    } else {
        match skin {
            CursorSkin::Guide => (CursorStyle::Guide, focused),
            CursorSkin::Classic => (CursorStyle::Block, focused),
        }
    };
    let wide = snap
        .cell(row, c.col)
        .is_some_and(|cell| cell.flags.contains(CellFlags::WIDE_CHAR));
    Some(GridCursor {
        col: u32::try_from(c.col).ok()?,
        row: u32::try_from(row).ok()?,
        style,
        wide,
        focused,
    })
}

/// Selected cells of the viewport as `(row, first column, last column)` spans for the
/// highlighter (SPEC 3.9); rows of the range outside the viewport are skipped.
#[must_use]
pub fn selection_spans(snap: &Snapshot) -> Vec<(u32, u32, u32)> {
    let Some(sel) = snap.selection else {
        return Vec::new();
    };
    let last_col = snap.cols.saturating_sub(1);
    let rows = i64::try_from(snap.rows).unwrap_or(0);
    let mut out = Vec::new();
    for r in sel.start.row.max(0)..=sel.end.row.min(rows - 1) {
        let (c0, c1) = if sel.block {
            (
                sel.start.col.min(sel.end.col),
                sel.start.col.max(sel.end.col),
            )
        } else {
            (
                if r == sel.start.row { sel.start.col } else { 0 },
                if r == sel.end.row {
                    sel.end.col
                } else {
                    last_col
                },
            )
        };
        if let (Ok(r), Ok(c0), Ok(c1)) = (
            u32::try_from(r),
            u32::try_from(c0),
            u32::try_from(c1.min(last_col)),
        ) {
            out.push((r, c0, c1));
        }
    }
    out
}

/// Blink inputs of a pane (SPEC 3.8): the application's choice (DECSCUSR, mode 12) and
/// whether the cursor is drawn at all (not hidden, in view, no hold message `held`) from the
/// snapshot; focus, drawability and Reduce motion from `window`.
#[must_use]
pub fn blink_inputs(snap: &Snapshot, held: bool, window: BlinkInputs) -> BlinkInputs {
    BlinkInputs {
        requested: snap.cursor_blink_requested,
        shown: snap.cursor.visible && snap.cursor.row.is_some() && !held,
        ..window
    }
}

/// Where the FR-PTY-4 hold message of `len` cells goes: after the cursor on its row when it
/// fits, else at the start of the next row, else at the end of the last row.
#[must_use]
pub fn hold_position(
    cursor_row: Option<usize>,
    cursor_col: usize,
    rows: usize,
    cols: usize,
    len: usize,
) -> (usize, usize) {
    let last = rows.saturating_sub(1);
    let row = cursor_row.unwrap_or(last).min(last);
    if cursor_col == 0 {
        (row, 0)
    } else if cursor_col + 1 + len <= cols {
        (row, cursor_col + 1)
    } else if row < last {
        (row + 1, 0)
    } else {
        (row, cols.saturating_sub(len))
    }
}

/// Title byte cap (SEC-6 / SEC-8 display text).
pub const TITLE_MAX_BYTES: usize = 1024;

/// Removes control and bidi override characters and caps the length of a window title
/// (SEC-8; `inkterm_term::sanitize_text`).
#[must_use]
pub fn sanitize_title(title: &str) -> String {
    inkterm_term::sanitize_text(title, TITLE_MAX_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_term::{TermSize, Terminal, TerminalConfig};

    fn term(bytes: &[u8]) -> Snapshot {
        let t = Terminal::headless(TermSize::new(4, 20), TerminalConfig::default());
        t.feed(bytes);
        t.snapshot()
    }

    #[test]
    fn colours() {
        assert_eq!(
            color(Color::Named(NamedColor::Red)),
            (TermColor::Indexed(1), false)
        );
        assert_eq!(
            color(Color::Named(NamedColor::BrightCyan)),
            (TermColor::Indexed(14), false)
        );
        assert_eq!(
            color(Color::Named(NamedColor::DimBlue)),
            (TermColor::Indexed(4), true)
        );
        assert_eq!(
            color(Color::Named(NamedColor::Foreground)),
            (TermColor::Default, false)
        );
        assert_eq!(
            color(Color::Named(NamedColor::Background)),
            (TermColor::Default, false)
        );
        assert_eq!(color(Color::Indexed(200)), (TermColor::Indexed(200), false));
    }

    #[test]
    fn sgr_wide_and_combining_reach_the_grid() {
        let snap = term("\x1b[1;4:3;7;31mA\x1b[0m\u{4e2d}e\u{301}".as_bytes());
        let mut row = GridRow::default();
        row_into(&snap, 0, 20, &mut row, &ColorPolicy::default());
        let a = row.cells[0];
        assert_eq!(a.ch, 'A');
        assert_eq!(a.fg, TermColor::Indexed(1));
        assert_eq!(
            a.flags & (flags::BOLD | flags::CURLY_UNDERLINE | flags::REVERSE),
            flags::BOLD | flags::CURLY_UNDERLINE | flags::REVERSE
        );
        assert_ne!(row.cells[1].flags & flags::WIDE, 0);
        assert_ne!(row.cells[2].flags & flags::SPACER, 0);
        let e = row.cells[3];
        assert_eq!(e.ch, 'e');
        assert_eq!(row.zerowidth_of(&e), &['\u{301}']);
    }

    #[test]
    fn colour_policy_recolours_palette_foreground_and_bold() {
        let snap = term(b"\x1b[1;31mA\x1b[0mB\x1b[44mC");
        let row_of = |policy: &ColorPolicy| {
            let mut row = GridRow::default();
            row_into(&snap, 0, 20, &mut row, policy);
            row
        };
        // font.bold_is_bright: bold red is bright red; plain text is untouched.
        let bright = row_of(&ColorPolicy {
            bold_is_bright: true,
            ..ColorPolicy::default()
        });
        assert_eq!(bright.cells[0].fg, TermColor::Indexed(9));
        assert_eq!(bright.cells[1].fg, TermColor::Default);
        assert_eq!(
            row_of(&ColorPolicy::default()).cells[0].fg,
            TermColor::Indexed(1)
        );
        // colors.palette and colors.foreground.
        let mut palette = [0u32; 16];
        palette[1] = 0x11_22_33;
        palette[4] = 0x44_55_66;
        let custom = row_of(&ColorPolicy {
            palette: Some(palette),
            foreground: Some(0xAA_BB_CC),
            ..ColorPolicy::default()
        });
        assert_eq!(custom.cells[0].fg, TermColor::Rgb(0x11, 0x22, 0x33));
        assert_eq!(custom.cells[1].fg, TermColor::Rgb(0xAA, 0xBB, 0xCC));
        assert_eq!(custom.cells[2].bg, TermColor::Rgb(0x44, 0x55, 0x66));
        // The default background stays the paper.
        assert_eq!(custom.cells[1].bg, TermColor::Default);
    }

    #[test]
    fn screen_reverse_video_toggles_every_cell() {
        let snap = term(b"\x1b[?5ha\x1b[7mb");
        assert!(snap.modes.reverse_video);
        let mut row = GridRow::default();
        row_into(&snap, 0, 20, &mut row, &ColorPolicy::default());
        assert_ne!(row.cells[0].flags & flags::REVERSE, 0);
        assert_eq!(row.cells[1].flags & flags::REVERSE, 0);
        assert_ne!(row.cells[5].flags & flags::REVERSE, 0);
    }

    #[test]
    fn selection_spans_cover_rows_in_view() {
        use inkterm_term::{SelectionKind, Side, ViewportPoint};
        let t = Terminal::headless(TermSize::new(4, 20), TerminalConfig::default());
        t.feed(b"hello world\r\nsecond line\r\nthird");
        assert!(selection_spans(&t.snapshot()).is_empty());
        t.start_selection(
            SelectionKind::Simple,
            ViewportPoint { row: 0, col: 6 },
            Side::Left,
        );
        t.update_selection(ViewportPoint { row: 2, col: 2 }, Side::Right);
        assert_eq!(
            selection_spans(&t.snapshot()),
            [(0, 6, 19), (1, 0, 19), (2, 0, 2)]
        );
        // Starting above the viewport (select all): clipped to row 0.
        t.start_selection(
            SelectionKind::Simple,
            ViewportPoint { row: -50, col: 0 },
            Side::Left,
        );
        t.update_selection(ViewportPoint { row: 99, col: 19 }, Side::Right);
        assert_eq!(selection_spans(&t.snapshot()).len(), 4);
    }

    /// Window state for blink inputs: focused or not, drawable, no Reduce motion.
    fn win(focused: bool) -> BlinkInputs {
        BlinkInputs {
            requested: None,
            focused,
            shown: true,
            drawable: true,
            reduce_motion: false,
        }
    }

    #[test]
    fn blink_follows_decscusr_and_mode_12() {
        use inkterm_render::model::blink::{BlinkConfig, CursorBlink};
        use std::time::{Duration, Instant};
        let req = |seq: &[u8]| blink_inputs(&term(seq), false, win(true)).requested;
        // DECSCUSR 0 / RIS / nothing: the configured `cursor.blink`.
        assert_eq!(req(b""), None);
        assert_eq!(req(b"\x1b[2 q\x1b[0 q"), None);
        assert_eq!(req(b"\x1b[2 q\x1bc"), None);
        // DECSCUSR 1, 3, 5 blink; 2, 4, 6 are steady.
        for (ps, blink) in [
            (1, true),
            (2, false),
            (3, true),
            (4, false),
            (5, true),
            (6, false),
        ] {
            assert_eq!(req(format!("\x1b[{ps} q").as_bytes()), Some(blink), "{ps}");
        }
        // Mode 12: set blinks; reset stops a chosen blink and otherwise returns to the
        // default, since terminfo `cnorm` (every curses exit) is `CSI ? 12 l CSI ? 25 h`.
        assert_eq!(req(b"\x1b[?12h"), Some(true));
        assert_eq!(req(b"\x1b[2 q\x1b[?12h"), Some(true));
        assert_eq!(req(b"\x1b[1 q\x1b[?12l"), Some(false));
        assert_eq!(req(b"\x1b[?12h\x1b[?12l\x1b[?25h"), None);
        assert_eq!(req(b"\x1b[?12l"), None);
        // Not shown: hidden, held, or scrolled out of view.
        assert!(!blink_inputs(&term(b"\x1b[?25l"), false, win(true)).shown);
        assert!(!blink_inputs(&term(b""), true, win(true)).shown);

        // Phases with a frozen clock, end to end: snapshot -> inputs -> overlay.
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let overlay = |snap: &Snapshot, focused: bool, now: Instant, b: &mut CursorBlink| {
            b.update(now, blink_inputs(snap, false, win(focused)));
            cursor(snap, focused, CursorSkin::Guide).filter(|_| b.visible())
        };
        let default = term(b"");
        let mut b = CursorBlink::new(BlinkConfig::default(), t0);
        let phases: Vec<bool> = [0, 499, 500, 1099, 1100, 1700]
            .into_iter()
            .map(|t| overlay(&default, true, at(t), &mut b).is_some())
            .collect();
        assert_eq!(phases, [true, true, false, false, true, false]);
        // The type-guide I-beam is what blinks.
        assert_eq!(
            overlay(&default, true, at(1100), &mut b).map(|c| c.style),
            Some(CursorStyle::Guide)
        );
        // Unfocused: steady hollow outline.
        let c = overlay(&default, false, at(1700), &mut b).unwrap();
        assert!(!c.focused);
        assert_eq!(b.deadline(), None);
        // DECSCUSR 2 (steady block) with blinking configured on: never off.
        let steady = term(b"\x1b[2 q");
        let mut b = CursorBlink::new(BlinkConfig::default(), t0);
        for t in [0, 500, 1100, 1700] {
            assert!(overlay(&steady, true, at(t), &mut b).is_some());
        }
        assert_eq!(b.deadline(), None);
        // DECSCUSR 5 (blinking bar) with blinking configured off: blinks.
        let off = BlinkConfig {
            enabled: false,
            ..BlinkConfig::default()
        };
        let bar = term(b"\x1b[5 q");
        let mut b = CursorBlink::new(off, t0);
        assert!(overlay(&bar, true, at(0), &mut b).is_some());
        assert!(overlay(&bar, true, at(600), &mut b).is_none());
        let mut b = CursorBlink::new(off, t0);
        assert!(overlay(&default, true, at(600), &mut b).is_some());
        assert_eq!(
            b.deadline(),
            None,
            "blink off: an idle cursor schedules no frames"
        );
    }

    #[test]
    fn cursor_shapes_and_visibility() {
        let g = CursorSkin::Guide;
        let snap = term(b"\x1b[5 q");
        let c = cursor(&snap, true, g).unwrap();
        assert_eq!(c.style, CursorStyle::Bar);
        assert!(c.focused);
        for (seq, style) in [
            (&b"\x1b[1 q"[..], CursorStyle::Block),
            (b"\x1b[2 q", CursorStyle::Block),
            (b"\x1b[3 q", CursorStyle::Underline),
            (b"\x1b[4 q", CursorStyle::Underline),
            (b"\x1b[6 q", CursorStyle::Bar),
            (b"\x1b[2 q\x1b[0 q", CursorStyle::Guide),
        ] {
            assert_eq!(cursor(&term(seq), true, g).unwrap().style, style, "{seq:?}");
        }
        assert_eq!(
            cursor(&term(b""), true, g).unwrap().style,
            CursorStyle::Guide
        );
        assert_eq!(
            cursor(&term(b""), true, CursorSkin::Classic).unwrap().style,
            CursorStyle::Block
        );
        assert!(cursor(&term(b"\x1b[?25l"), true, g).is_none());
        assert!(!cursor(&term(b""), false, g).unwrap().focused);
    }

    #[test]
    fn damage_rows_are_clipped() {
        assert_eq!(
            damaged_rows(&Damage::Rows(vec![1..3, 5..9]), 6),
            vec![1, 2, 5]
        );
        assert_eq!(damaged_rows(&Damage::Full, 2), vec![0, 1]);
    }

    #[test]
    fn hold_message_never_hides_the_last_output() {
        assert_eq!(hold_position(Some(3), 0, 24, 80, 31), (3, 0));
        assert_eq!(hold_position(Some(23), 25, 24, 80, 31), (23, 26));
        assert_eq!(hold_position(Some(5), 60, 24, 80, 31), (6, 0));
        assert_eq!(hold_position(Some(23), 60, 24, 80, 31), (23, 49));
        assert_eq!(hold_position(None, 0, 24, 80, 31), (23, 0));
    }

    mod t_seed {
        //! T-SEED (SPEC 10, 3.5): redrawing, scrolling (output and viewport) and resizing
        //! without reflow (rows only) never change the ink seed of an unchanged cell. Lines
        //! are tagged so the same line is recognised wherever it is shown; the seeds come from
        //! the production path (snapshot -> `row_into` -> `GridRow::seed`).

        use std::collections::HashMap;
        use std::fmt::Write as _;

        use inkterm_render::grid::GridRow;
        use inkterm_term::{Scroll, TermSize, Terminal, TerminalConfig};
        use proptest::prelude::*;

        use super::super::row_into;

        const COLS: u16 = 40;

        /// Seeds of every tagged line in the viewport.
        fn seeds(t: &Terminal) -> HashMap<String, Vec<u32>> {
            let snap = t.snapshot();
            let mut out = HashMap::new();
            let mut row = GridRow::default();
            for r in 0..snap.rows {
                let text = snap.row_text(r);
                if !text.starts_with('L') || text.len() < 5 {
                    continue;
                }
                row_into(
                    &snap,
                    r,
                    snap.cols,
                    &mut row,
                    &super::super::ColorPolicy::default(),
                );
                out.insert(text, (0..snap.cols).map(|c| row.seed(c)).collect());
            }
            out
        }

        fn check(seen: &mut HashMap<String, Vec<u32>>, now: &HashMap<String, Vec<u32>>, op: &str) {
            for (tag, s) in now {
                match seen.get(tag) {
                    Some(first) => assert_eq!(first, s, "{op}: seeds of {tag:?} changed"),
                    None => {
                        seen.insert(tag.clone(), s.clone());
                    }
                }
            }
        }

        proptest! {
            #[test]
            fn unchanged_cells_keep_their_seed(
                words in proptest::collection::vec("[a-z]{1,6}( [a-z]{1,6}){0,4}", 4..40),
                more in 0usize..30,
                back in 0i32..40,
                rows2 in 3u16..20,
                attrs in proptest::collection::vec(0u8..4, 4..40),
            ) {
                let t = Terminal::headless(
                    TermSize::new(8, COLS),
                    TerminalConfig { scrollback: 1000, ..TerminalConfig::default() },
                );
                let sgr = ["", "\x1b[1m", "\x1b[7m", "\x1b[31;4m"];
                let mut n = 0;
                let mut emit = |count: usize| {
                    let mut s = String::new();
                    for k in 0..count {
                        let w = &words[(n + k) % words.len()];
                        let a = sgr[usize::from(attrs[(n + k) % attrs.len()])];
                        let _ = write!(s, "L{:04} {a}{w}\x1b[0m\r\n", n + k);
                    }
                    n += count;
                    s
                };
                let mut seen = HashMap::new();
                t.feed(emit(words.len()).as_bytes());
                check(&mut seen, &seeds(&t), "first draw");
                check(&mut seen, &seeds(&t), "redraw");
                t.feed(emit(more).as_bytes());
                check(&mut seen, &seeds(&t), "output scroll");
                t.scroll(Scroll::Lines(back));
                check(&mut seen, &seeds(&t), "viewport scroll back");
                t.scroll(Scroll::Bottom);
                t.resize(TermSize::new(rows2, COLS));
                check(&mut seen, &seeds(&t), "row-only resize");
                t.scroll(Scroll::Lines(back));
                check(&mut seen, &seeds(&t), "scroll back after resize");
                t.scroll(Scroll::Bottom);
                t.resize(TermSize::new(8, COLS));
                check(&mut seen, &seeds(&t), "resize back");
                prop_assert!(!seen.is_empty());
            }
        }
    }

    #[test]
    fn titles_are_sanitised() {
        assert_eq!(sanitize_title("a\x07b\u{9b}c\nd"), "abcd");
        assert_eq!(sanitize_title(&"x".repeat(5000)).len(), TITLE_MAX_BYTES);
        assert_eq!(sanitize_title("a\u{202E}b"), "ab", "bidi override removed");
    }
}
