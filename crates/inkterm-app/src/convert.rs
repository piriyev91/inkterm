//! Terminal snapshot -> render-side cell model (SPEC 5.6 "Collect"). Keeps `inkterm-render`
//! free of `inkterm-term` types.

use inkterm_render::grid::{CursorStyle, GridCell, GridCursor, GridRow, flags};
use inkterm_render::model::palette::TermColor;
use inkterm_term::{
    Cell, CellFlags, Color, CursorShape, Damage, LineId, NamedColor, Screen, Snapshot,
};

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

fn convert_cell(cell: &Cell, zw_start: u32) -> GridCell {
    let (fg, dim_fg) = color(cell.fg);
    let (bg, _) = color(cell.bg);
    let mut f = cell_flags(cell.flags);
    if dim_fg {
        f |= flags::FAINT;
    }
    GridCell {
        ch: cell.ch,
        fg,
        bg,
        underline: cell.underline_color.map(|c| color(c).0),
        flags: f,
        zw_start,
        zw_len: cell.zw_len,
    }
}

/// Copies viewport row `row` of `snap` into `out` (sized to `cols`).
pub fn row_into(snap: &Snapshot, row: usize, cols: usize, out: &mut GridRow) {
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
        *dst = convert_cell(cell, start);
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

/// Cursor to draw, if visible in the viewport.
#[must_use]
pub fn cursor(snap: &Snapshot, focused: bool) -> Option<GridCursor> {
    let c = snap.cursor;
    let row = c.row?;
    if !c.visible {
        return None;
    }
    let (style, focused) = match c.shape {
        CursorShape::Block => (CursorStyle::Block, focused),
        CursorShape::HollowBlock => (CursorStyle::Block, false),
        CursorShape::Underline => (CursorStyle::Underline, focused),
        CursorShape::Beam => (CursorStyle::Bar, focused),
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

/// Removes control characters and caps the length of a window title (SEC-8).
#[must_use]
pub fn sanitize_title(title: &str) -> String {
    title
        .chars()
        .filter(|c| !c.is_control())
        .take(256)
        .collect()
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
        row_into(&snap, 0, 20, &mut row);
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
    fn screen_reverse_video_toggles_every_cell() {
        let snap = term(b"\x1b[?5ha\x1b[7mb");
        assert!(snap.modes.reverse_video);
        let mut row = GridRow::default();
        row_into(&snap, 0, 20, &mut row);
        assert_ne!(row.cells[0].flags & flags::REVERSE, 0);
        assert_eq!(row.cells[1].flags & flags::REVERSE, 0);
        assert_ne!(row.cells[5].flags & flags::REVERSE, 0);
    }

    #[test]
    fn cursor_shapes_and_visibility() {
        let snap = term(b"\x1b[5 q");
        let c = cursor(&snap, true).unwrap();
        assert_eq!(c.style, CursorStyle::Bar);
        assert!(c.focused);
        assert!(cursor(&term(b"\x1b[?25l"), true).is_none());
        assert!(!cursor(&term(b""), false).unwrap().focused);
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

    #[test]
    fn titles_are_sanitised() {
        assert_eq!(sanitize_title("a\x07b\u{9b}c\nd"), "abcd");
        assert_eq!(sanitize_title(&"x".repeat(5000)).len(), 256);
    }
}
