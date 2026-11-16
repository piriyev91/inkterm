//! Render-side cell model (SPEC 5.6 "Collect"): what the renderer needs of a terminal row,
//! independent of `inkterm-term` (the application converts its snapshot into this).

use crate::model::palette::TermColor;

/// Cell attribute bits of [`GridCell::flags`].
pub mod flags {
    /// Bold face (+6% density).
    pub const BOLD: u16 = 1 << 0;
    /// Faint (SGR 2): density x 0.6.
    pub const FAINT: u16 = 1 << 1;
    /// Italic face.
    pub const ITALIC: u16 = 1 << 2;
    /// Single underline.
    pub const UNDERLINE: u16 = 1 << 3;
    /// Double underline.
    pub const DOUBLE_UNDERLINE: u16 = 1 << 4;
    /// Curly underline.
    pub const CURLY_UNDERLINE: u16 = 1 << 5;
    /// Dotted underline.
    pub const DOTTED_UNDERLINE: u16 = 1 << 6;
    /// Dashed underline.
    pub const DASHED_UNDERLINE: u16 = 1 << 7;
    /// Reverse video.
    pub const REVERSE: u16 = 1 << 8;
    /// Hidden (SGR 8): no ink.
    pub const HIDDEN: u16 = 1 << 9;
    /// Strikethrough.
    pub const STRIKE: u16 = 1 << 10;
    /// First cell of a double-width character.
    pub const WIDE: u16 = 1 << 11;
    /// Second cell of a double-width character, or the empty cell left when a wide character
    /// wrapped: draws nothing but its background.
    pub const SPACER: u16 = 1 << 12;
    /// Every underline style.
    pub const ANY_UNDERLINE: u16 =
        UNDERLINE | DOUBLE_UNDERLINE | CURLY_UNDERLINE | DOTTED_UNDERLINE | DASHED_UNDERLINE;
}

/// One cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridCell {
    /// Base character (`' '` = empty).
    pub ch: char,
    /// Foreground.
    pub fg: TermColor,
    /// Background.
    pub bg: TermColor,
    /// Underline colour (SGR 58); `None` = foreground.
    pub underline: Option<TermColor>,
    /// [`flags`] bits.
    pub flags: u16,
    /// Zero-width characters of this cell: `GridRow::zerowidth[zw_start .. zw_start + zw_len]`.
    pub zw_start: u32,
    /// Number of zero-width characters.
    pub zw_len: u16,
}

impl Default for GridCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: TermColor::Default,
            bg: TermColor::Default,
            underline: None,
            flags: 0,
            zw_start: 0,
            zw_len: 0,
        }
    }
}

/// One row of cells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GridRow {
    /// Cells, one per column.
    pub cells: Vec<GridCell>,
    /// Zero-width characters referenced by the cells.
    pub zerowidth: Vec<char>,
    /// Absolute line id (ink seeds, SPEC 3.5).
    pub line_id: u64,
}

impl GridRow {
    /// Clears the row to `cols` blank cells, keeping the allocations.
    pub fn reset(&mut self, cols: usize, line_id: u64) {
        self.cells.clear();
        self.cells.resize(cols, GridCell::default());
        self.zerowidth.clear();
        self.line_id = line_id;
    }

    /// Zero-width characters of `cell`.
    #[must_use]
    pub fn zerowidth_of(&self, cell: &GridCell) -> &[char] {
        let start = cell.zw_start as usize;
        self.zerowidth
            .get(start..start + usize::from(cell.zw_len))
            .unwrap_or_default()
    }

    /// Writes `text` from column `col` with the given colours and flags (overlay messages);
    /// characters past the end are dropped. Every character takes one cell.
    pub fn write_str(&mut self, col: usize, text: &str, fg: TermColor, flags: u16) {
        for (cell, ch) in self.cells.iter_mut().skip(col).zip(text.chars()) {
            *cell = GridCell {
                ch,
                fg,
                flags,
                ..GridCell::default()
            };
        }
    }
}

/// Cursor shape (DECSCUSR) and skin (SPEC 3.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorStyle {
    /// The signature type-guide (default shape with `cursor.skin = "guide"`, M2).
    Guide,
    /// Solid block; the glyph under it is drawn in paper colour.
    Block,
    /// Underline.
    Underline,
    /// Bar.
    Bar,
}

/// Cursor to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridCursor {
    /// Column.
    pub col: u32,
    /// Row.
    pub row: u32,
    /// Shape.
    pub style: CursorStyle,
    /// The cursor sits on a double-width character (block and outline cover two cells).
    pub wide: bool,
    /// Pane focused; an unfocused pane draws a hollow outline (SPEC 3.8).
    pub focused: bool,
}
