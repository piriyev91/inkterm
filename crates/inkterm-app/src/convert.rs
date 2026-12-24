//! Terminal snapshot -> render-side cell model (SPEC 5.6 "Collect"). Keeps `inkterm-render`
//! free of `inkterm-term` types.

use inkterm_render::grid::{CursorStyle, GridCell, GridCursor, GridRow, flags};
use inkterm_render::images::RenderImage;
use inkterm_render::model::blink::BlinkInputs;
use inkterm_render::model::palette::TermColor;

use crate::cli::CursorSkin;
use inkterm_term::{
    Cell, CellFlags, Color, CursorShape, Damage, LineId, NamedColor, Screen, SelectionRange,
    Snapshot,
};
use std::sync::Arc;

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

pub(crate) fn convert_cell(cell: &Cell, zw_start: u32, policy: &ColorPolicy) -> GridCell {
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
/// With `selection_invert` the cells inside the row's selection span carry `REVERSE` (the
/// selection is the cells' own colours inverted, SPEC 3.9); the flag is set after the DECSCNM
/// XOR, so a cell that is already reversed keeps one inversion.
pub fn row_into(
    snap: &Snapshot,
    row: usize,
    cols: usize,
    out: &mut GridRow,
    policy: &ColorPolicy,
    selection_invert: bool,
) {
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
    if selection_invert
        && let Some(sel) = snap.selection
        && let Ok(row) = i64::try_from(row)
        && let Some((c0, c1)) = selection_row_span(snap, sel, row)
        && let Some(cells) = out.cells.get_mut(c0..=c1)
    {
        // OR, never XOR: a cell that already carries SGR 7 shows one inversion, not two.
        for cell in cells {
            cell.flags |= flags::REVERSE;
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

/// Selected columns of viewport row `row`, first and last inclusive; `None` when the row has no
/// selected cell. The one place a [`SelectionRange`] becomes per-row bounds, used by the
/// highlighter spans and by the cell conversion so they cannot drift.
pub(crate) fn selection_row_span(
    snap: &Snapshot,
    sel: SelectionRange,
    row: i64,
) -> Option<(usize, usize)> {
    let rows = i64::try_from(snap.rows).unwrap_or(0);
    if row < sel.start.row.max(0) || row > sel.end.row.min(rows - 1) {
        return None;
    }
    let last_col = snap.cols.saturating_sub(1);
    let (c0, c1) = if sel.block {
        (
            sel.start.col.min(sel.end.col),
            sel.start.col.max(sel.end.col),
        )
    } else {
        (
            if row == sel.start.row {
                sel.start.col
            } else {
                0
            },
            if row == sel.end.row {
                sel.end.col
            } else {
                last_col
            },
        )
    };
    Some((c0, c1.min(last_col)))
}

/// Selected cells of the viewport as `(row, first column, last column)` spans for the
/// highlighter (SPEC 3.9); rows of the range outside the viewport are skipped.
#[must_use]
pub fn selection_spans(snap: &Snapshot) -> Vec<(u32, u32, u32)> {
    let Some(sel) = snap.selection else {
        return Vec::new();
    };
    let rows = i64::try_from(snap.rows).unwrap_or(0);
    let mut out = Vec::new();
    for r in sel.start.row.max(0)..=sel.end.row.min(rows - 1) {
        if let (Ok(row), Some((c0, c1))) = (u32::try_from(r), selection_row_span(snap, sel, r))
            && let (Ok(c0), Ok(c1)) = (u32::try_from(c0), u32::try_from(c1))
        {
            out.push((row, c0, c1));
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

/// Viewport row of the placement anchored at `line`: the index of the viewport row with that
/// id, else (anchor above or below the rows shown) the id distance to the first viewport row,
/// which is negative for an image partly scrolled above the top. `None` when the snapshot has
/// no row of the placement's screen, or when the distance lands inside the viewport although the
/// anchor is not one of its rows (an IL-inserted line that scrolled into history, D98): the
/// placement is not drawn that frame.
pub(crate) fn image_row(snap: &Snapshot, line: LineId) -> Option<i64> {
    let first = snap.lines.first()?.id;
    if first.screen != line.screen {
        return None;
    }
    if let Some(i) = snap.lines.iter().position(|l| l.id == line) {
        return i64::try_from(i).ok();
    }
    let d = i64::try_from(line.value).ok()? - i64::try_from(first.value).ok()?;
    let rows = i64::try_from(snap.rows).unwrap_or(i64::MAX);
    (!(0..rows).contains(&d)).then_some(d)
}

/// The largest size with the aspect of a `w` x `h` source that fits in the `bw` x `bh` box
/// (never stretched beyond the box, at least 1 x 1), anchored top-left by the caller.
fn fit(w: u32, h: u32, bw: u32, bh: u32) -> (u32, u32) {
    let (w, h) = (w.max(1), h.max(1));
    let scale = (f64::from(bw) / f64::from(w)).min(f64::from(bh) / f64::from(h));
    let size = |v: u32, limit: u32| ((f64::from(v) * scale).round() as u32).clamp(1, limit.max(1));
    (size(w, bw), size(h, bh))
}

/// The snapshot's image placements as render images on the viewport grid (FR-IMG-4, SEC-5
/// limits were applied by the terminal): the anchor row is relative to the viewport and
/// negative while the image is partly scrolled above the top; placements that touch no
/// viewport row or column are left out, the sheet clips the rest. Offsets are device pixels as
/// the terminal measured them. The destination of a placement with an explicit span in cells
/// is the box `span_cols * cell.0` by `span_rows * cell.1` with the live cell size `cell` (D97): filled
/// exactly, or with `preserve_aspect` the image aspect-fitted inside it, top-left;
/// a natural-size placement keeps its pixel destination. The pixel data is shared, not copied.
pub fn images_into(snap: &Snapshot, cell: (u32, u32), out: &mut Vec<RenderImage>) {
    out.clear();
    for p in &snap.images {
        let Some(row) = image_row(snap, p.line) else {
            continue;
        };
        let rows = i64::from(p.rows.max(1));
        let cols = i64::from(p.cols.max(1));
        let Ok(col) = i32::try_from(p.col) else {
            continue;
        };
        let viewport_rows = i64::try_from(snap.rows).unwrap_or(i64::MAX);
        let visible = row + rows > 0
            && row < viewport_rows
            && i64::from(col) + cols > 0
            && (col as usize) < snap.cols;
        let (Ok(row), Ok(ox), Ok(oy)) = (
            i32::try_from(row),
            i32::try_from(p.offset_x),
            i32::try_from(p.offset_y),
        ) else {
            continue;
        };
        if !visible {
            continue;
        }
        let (dest_w, dest_h) = match p.span {
            Some((c, r)) => {
                let bw = u32::from(c).saturating_mul(cell.0.max(1));
                let bh = u32::from(r).saturating_mul(cell.1.max(1));
                if p.preserve_aspect {
                    fit(p.crop.w, p.crop.h, bw, bh)
                } else {
                    (bw, bh)
                }
            }
            None => (p.dest_w, p.dest_h),
        };
        out.push(RenderImage {
            image_id: p.image_id,
            generation: p.generation,
            pixels: Arc::clone(&p.pixels),
            width: p.width,
            height: p.height,
            row,
            col,
            offset_x: ox,
            offset_y: oy,
            dest_w,
            dest_h,
            crop: [p.crop.x, p.crop.y, p.crop.w, p.crop.h],
            z: p.z,
        });
    }
}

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
        row_into(&snap, 0, 20, &mut row, &ColorPolicy::default(), false);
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
            row_into(&snap, 0, 20, &mut row, policy, false);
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
        row_into(&snap, 0, 20, &mut row, &ColorPolicy::default(), false);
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

    /// A 4 x 20 headless terminal that printed `text` on row 0, with columns `c0..=c1` of that
    /// row selected.
    fn selected(text: &str, c0: usize, c1: usize) -> Snapshot {
        use inkterm_term::{SelectionKind, Side, ViewportPoint};
        let t = Terminal::headless(TermSize::new(4, 20), TerminalConfig::default());
        t.feed(text.as_bytes());
        t.start_selection(
            SelectionKind::Simple,
            ViewportPoint { row: 0, col: c0 },
            Side::Left,
        );
        t.update_selection(ViewportPoint { row: 0, col: c1 }, Side::Right);
        t.snapshot()
    }

    /// Whether the converted cell at `col` is drawn in reverse video.
    fn reversed(row: &GridRow, col: usize) -> bool {
        row.cells[col].flags & flags::REVERSE != 0
    }

    #[test]
    fn a_selected_cell_is_reversed_and_the_neighbour_is_not() {
        let snap = selected("hello world", 2, 5);
        let mut row = GridRow::default();
        row_into(&snap, 0, 20, &mut row, &ColorPolicy::default(), true);
        assert!(!reversed(&row, 1), "the cell before the span");
        for col in 2..=5 {
            assert!(reversed(&row, col), "column {col} of the span");
        }
        assert!(!reversed(&row, 6), "the cell after the span");
        // The cell is otherwise untouched: the renderer swaps fg and bg at draw time.
        assert_eq!(row.cells[3].ch, 'l');
        assert_eq!(row.cells[3].fg, TermColor::Default);
        assert_eq!(row.cells[3].bg, TermColor::Default);
    }

    #[test]
    fn an_sgr_7_cell_in_the_selection_keeps_one_inversion() {
        // "a" plain, "b" reversed by SGR 7, "c" plain; all three selected.
        let snap = selected("a\x1b[7mb\x1b[0mc", 0, 2);
        let mut row = GridRow::default();
        row_into(&snap, 0, 20, &mut row, &ColorPolicy::default(), false);
        let sgr7 = row.cells[1];
        assert!(reversed(&row, 1), "SGR 7 without a selection");
        row_into(&snap, 0, 20, &mut row, &ColorPolicy::default(), true);
        assert!(reversed(&row, 0), "the plain cell is inverted");
        assert!(
            reversed(&row, 1),
            "the SGR 7 cell keeps its inversion, it is not cancelled"
        );
        assert_eq!(
            row.cells[1], sgr7,
            "one inversion: the same cell as the SGR 7 cell"
        );
        assert!(reversed(&row, 2), "the plain cell after it is inverted");
        assert!(!reversed(&row, 3), "the cell after the span is not");
    }

    #[test]
    fn a_selection_colour_override_keeps_the_wash() {
        // `colors.selection` set: no cell is inverted and the spans still reach the
        // highlighter, which paints the wash (SPEC 3.9).
        let snap = selected("hello world", 2, 5);
        let mut row = GridRow::default();
        row_into(&snap, 0, 20, &mut row, &ColorPolicy::default(), false);
        for col in 0..20 {
            assert!(!reversed(&row, col), "column {col} is inverted");
        }
        assert_eq!(selection_spans(&snap), [(0, 2, 5)]);
    }

    #[test]
    fn a_selection_on_a_reversed_screen_sets_the_flag_after_the_xor() {
        // DECSCNM XORs every cell, so the screen is reversed except for an SGR 7 cell, which
        // comes out upright. The selection then ORs REVERSE into its cells: the rule is "the
        // selected cell is reversed", so the upright SGR 7 cell inside the selection is
        // reversed and one outside the selection is left as the XOR made it.
        let snap = selected("\x1b[?5ha\x1b[7mb\x1b[0mc", 0, 1);
        assert!(snap.modes.reverse_video);
        let mut row = GridRow::default();
        row_into(&snap, 0, 20, &mut row, &ColorPolicy::default(), true);
        assert!(reversed(&row, 0), "reversed by the screen, kept reversed");
        assert!(
            reversed(&row, 1),
            "upright on the reversed screen, the selection reverses it"
        );
        assert!(reversed(&row, 2), "outside the span: the screen XOR only");
        // Without the selection the SGR 7 cell stays upright on the reversed screen.
        row_into(&snap, 0, 20, &mut row, &ColorPolicy::default(), false);
        assert!(!reversed(&row, 1));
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
                    false,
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
    mod images {
        use super::*;
        use inkterm_term::{ImageCrop, ImagePlacement, LineInfo};

        const CELL: (u32, u32) = (8, 16);

        /// A 4 x 10 snapshot whose rows carry the ids `first..first + 4`.
        fn snap(screen: Screen, first: u64) -> Snapshot {
            Snapshot {
                rows: 4,
                cols: 10,
                lines: (0..4)
                    .map(|i| LineInfo {
                        id: LineId {
                            screen,
                            value: first + i,
                        },
                        generation: 0,
                    })
                    .collect(),
                ..Snapshot::default()
            }
        }

        fn placement(line: u64, col: usize, rows: u16) -> ImagePlacement {
            ImagePlacement {
                image_id: 7,
                generation: 3,
                pixels: vec![255; 16 * 32 * 4].into(),
                width: 16,
                height: 32,
                line: LineId {
                    screen: Screen::Primary,
                    value: line,
                },
                col,
                cols: 2,
                rows,
                offset_x: 3,
                offset_y: 5,
                crop: ImageCrop {
                    x: 0,
                    y: 0,
                    w: 16,
                    h: 32,
                },
                dest_w: 16,
                dest_h: 32,
                span: None,
                preserve_aspect: false,
                z: -1,
            }
        }

        fn convert(s: &Snapshot) -> Vec<RenderImage> {
            let mut out = Vec::new();
            images_into(s, CELL, &mut out);
            out
        }

        #[test]
        fn row_is_relative_to_the_viewport_and_fields_carry_over() {
            let mut s = snap(Screen::Primary, 100);
            let p = placement(102, 4, 2);
            s.images = vec![p.clone()];
            let out = convert(&s);
            assert_eq!(out.len(), 1);
            let im = &out[0];
            assert_eq!((im.row, im.col), (2, 4));
            assert_eq!((im.offset_x, im.offset_y), (3, 5));
            assert_eq!((im.dest_w, im.dest_h), (16, 32));
            assert_eq!(im.crop, [0, 0, 16, 32]);
            assert_eq!((im.image_id, im.generation, im.z), (7, 3, -1));
            assert!(Arc::ptr_eq(&im.pixels, &p.pixels), "pixels are shared");
            assert!(im.is_valid());
        }

        #[test]
        fn partly_scrolled_off_top_has_a_negative_row() {
            // The anchor line 98 is two rows above the first viewport row (100).
            let mut s = snap(Screen::Primary, 100);
            s.images = vec![placement(98, 0, 3)];
            let out = convert(&s);
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].row, -2, "one image row stays visible");
        }

        #[test]
        fn anchor_outside_the_viewport_with_an_in_range_distance_is_not_drawn() {
            // Viewport ids 100..104 with id 102 missing (an IL line that went to history):
            // the anchor 102 is not a viewport row but its distance (2) lands inside 0..4.
            let mut s = snap(Screen::Primary, 100);
            s.lines[2].id.value = 150;
            s.images = vec![placement(102, 0, 1)];
            assert!(convert(&s).is_empty());
            // A negative distance still gives the negative row.
            s.images = vec![placement(99, 0, 2)];
            assert_eq!(convert(&s)[0].row, -1);
        }

        #[test]
        fn clipping_keeps_partial_and_drops_outside_placements() {
            let mut s = snap(Screen::Primary, 100);
            // Last row visible only.
            let mut below = placement(103, 0, 2);
            below.cols = 2;
            // Entirely above: rows 96..98 against a viewport starting at 100.
            let above = placement(96, 0, 4);
            // Starts below the last row.
            let past = placement(104, 0, 1);
            // Starts right of the last column.
            let right = placement(101, 10, 1);
            // Touches the top row exactly (rows 99..=100).
            let edge = placement(99, 0, 2);
            s.images = vec![below, above, past, right, edge];
            let rows: Vec<i32> = convert(&s).iter().map(|i| i.row).collect();
            assert_eq!(rows, vec![3, -1]);
        }

        #[test]
        fn placement_of_another_screen_is_left_out() {
            let mut s = snap(Screen::Alternate, 0);
            s.images = vec![placement(1, 0, 1)];
            assert!(
                convert(&s).is_empty(),
                "primary placement on the alt screen"
            );
            let mut p = placement(1, 0, 1);
            p.line.screen = Screen::Alternate;
            s.images = vec![p];
            assert_eq!(convert(&s)[0].row, 1);
        }

        #[test]
        fn explicit_span_is_re_measured_with_the_live_cell_size() {
            let mut s = snap(Screen::Primary, 0);
            let mut spanned = placement(0, 0, 2);
            spanned.span = Some((4, 2));
            spanned.dest_w = 32;
            spanned.dest_h = 32;
            let natural = placement(2, 0, 2);
            s.images = vec![spanned, natural];
            let mut out = Vec::new();
            images_into(&s, (8, 16), &mut out);
            assert_eq!((out[0].dest_w, out[0].dest_h), (32, 32));
            assert_eq!((out[1].dest_w, out[1].dest_h), (16, 32));
            // The cell size doubles (scale factor 2): the span follows, natural stays.
            images_into(&s, (16, 32), &mut out);
            assert_eq!((out[0].dest_w, out[0].dest_h), (64, 64));
            assert_eq!(
                (out[1].dest_w, out[1].dest_h),
                (16, 32),
                "natural size keeps pixels"
            );
        }

        #[test]
        fn preserve_aspect_fits_inside_the_box_and_follows_the_cell_size() {
            let mut s = snap(Screen::Primary, 0);
            // 16 x 32 source (1:2) in a 4 x 2 cell box.
            let mut p = placement(0, 0, 2);
            p.span = Some((4, 2));
            p.preserve_aspect = true;
            s.images = vec![p];
            let mut out = Vec::new();
            images_into(&s, (8, 16), &mut out); // box 32 x 32
            assert_eq!(
                (out[0].dest_w, out[0].dest_h),
                (16, 32),
                "fitted, not stretched"
            );
            images_into(&s, (16, 32), &mut out); // box 64 x 64
            assert_eq!((out[0].dest_w, out[0].dest_h), (32, 64));
            assert!(out[0].dest_w <= 64 && out[0].dest_h <= 64);
            // The same placement with preserve off fills the box.
            s.images[0].preserve_aspect = false;
            images_into(&s, (16, 32), &mut out);
            assert_eq!((out[0].dest_w, out[0].dest_h), (64, 64));
        }

        #[test]
        fn converting_again_replaces_the_list_and_follows_new_sizes() {
            // After a scale-factor change the terminal reports the placement with the new
            // device-pixel size and offsets; the next conversion carries them over.
            let mut s = snap(Screen::Primary, 10);
            s.images = vec![placement(11, 1, 2)];
            let mut out = Vec::new();
            images_into(&s, CELL, &mut out);
            assert_eq!((out[0].dest_w, out[0].offset_x), (16, 3));
            s.images[0].dest_w = 32;
            s.images[0].dest_h = 64;
            s.images[0].offset_x = 6;
            images_into(&s, CELL, &mut out);
            assert_eq!(out.len(), 1);
            assert_eq!((out[0].dest_w, out[0].dest_h, out[0].offset_x), (32, 64, 6));
            s.images.clear();
            images_into(&s, CELL, &mut out);
            assert!(out.is_empty());
        }
    }
}
