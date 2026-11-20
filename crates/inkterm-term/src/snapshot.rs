//! Renderable copy of a pane (SPEC 5.3 "Public surface", 5.5 snapshot budget).

use crate::fall::ClearSnapshot;
use crate::types::{
    Cell, CursorState, Damage, HyperlinkInfo, ImagePlacement, InputModes, LineInfo, PromptMark,
    PromptRowMark, Rgb, SearchMatch, SelectionRange,
};

/// Everything the renderer needs for one frame, copied under the pane lock.
///
/// Reuse one `Snapshot` per pane: [`crate::Terminal::snapshot_into`] overwrites it in place
/// without reallocating once the vectors have grown to the grid size.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub rows: usize,
    pub cols: usize,
    /// `rows * cols` cells, row-major, viewport order.
    pub cells: Vec<Cell>,
    /// Zero-width characters referenced by [`Cell::zw_start`] / [`Cell::zw_len`].
    pub zerowidth: Vec<char>,
    /// One entry per viewport row.
    pub lines: Vec<LineInfo>,
    pub cursor: CursorState,
    /// The application chose the cursor shape with DECSCUSR 1..6 (`false` after DECSCUSR 0
    /// or RIS: the terminal's own cursor skin applies, SPEC 3.8).
    pub cursor_style_requested: bool,
    /// Cursor blink chosen by the application: DECSCUSR 1/3/5 and mode 12 set give
    /// `Some(true)`, DECSCUSR 2/4/6 and mode 12 reset after DECSCUSR 1..6 give `Some(false)`;
    /// `None` (DECSCUSR 0, RIS, mode 12 reset on the default cursor) = the configured
    /// `cursor.blink` (SPEC 3.8).
    pub cursor_blink_requested: Option<bool>,
    pub modes: InputModes,
    /// Changed rows since the previous snapshot of this pane.
    pub damage: Damage,
    pub selection: Option<SelectionRange>,
    /// Search matches intersecting the viewport.
    pub search_matches: Vec<SearchMatch>,
    pub focused_match: Option<SearchMatch>,
    /// Rows scrolled back into history (0 = live view).
    pub display_offset: usize,
    pub history_size: usize,
    /// Prompt marks on viewport rows.
    pub prompt_marks: Vec<PromptMark>,
    /// One entry per viewport row that carries a prompt mark, top to bottom, with the exit
    /// status flag the gutter mark needs.
    pub prompt_rows: Vec<PromptRowMark>,
    /// Image placements on viewport rows (from M5).
    pub images: Vec<ImagePlacement>,
    /// Colours set by OSC 4/10/11/12, indexed by colour slot (`None` = palette default).
    pub color_overrides: Vec<Option<Rgb>>,
    /// OSC 8 hyperlinks referenced by [`Cell::hyperlink`] in this snapshot (id and URI,
    /// SEC-6 limits applied), in order of first appearance.
    pub hyperlinks: Vec<HyperlinkInfo>,
    /// Full clears of the primary screen since the previous publish, oldest first (FR-FX-2).
    /// Filled by [`crate::Terminal::snapshot_into`] on every publish (replaced, empty when
    /// there is none); [`crate::Terminal::snapshot`] never fills it.
    pub full_clears: Vec<ClearSnapshot>,
    /// Wrapping count of ED 2 (erase the whole display) and RIS parsed in this pane, either
    /// screen, whatever the letter-fall gates say. The lamp compares it with the value it saw
    /// when it last targeted a cell (SPEC 3.3, D245).
    pub erase_serial: u32,
}

impl Snapshot {
    /// Cell at a viewport position.
    #[must_use]
    pub fn cell(&self, row: usize, col: usize) -> Option<&Cell> {
        if row >= self.rows || col >= self.cols {
            return None;
        }
        self.cells.get(row * self.cols + col)
    }

    /// The OSC 8 hyperlink of `cell`, if any.
    #[must_use]
    pub fn hyperlink_of(&self, cell: &Cell) -> Option<&HyperlinkInfo> {
        if cell.hyperlink == 0 {
            return None;
        }
        self.hyperlinks.iter().find(|h| h.number == cell.hyperlink)
    }

    /// Zero-width characters attached to `cell`.
    #[must_use]
    pub fn zerowidth_of(&self, cell: &Cell) -> &[char] {
        let start = cell.zw_start as usize;
        self.zerowidth
            .get(start..start + usize::from(cell.zw_len))
            .unwrap_or_default()
    }

    /// Text of a viewport row (trailing blanks trimmed, wide-char spacers skipped).
    #[must_use]
    pub fn row_text(&self, row: usize) -> String {
        use crate::types::CellFlags;
        let mut out = String::new();
        if row >= self.rows {
            return out;
        }
        for cell in &self.cells[row * self.cols..(row + 1) * self.cols] {
            if cell
                .flags
                .intersects(CellFlags::WIDE_CHAR_SPACER | CellFlags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            out.push(cell.ch);
            out.extend(self.zerowidth_of(cell));
        }
        out.truncate(out.trim_end_matches(' ').len());
        out
    }
}
