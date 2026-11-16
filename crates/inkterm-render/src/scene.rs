//! Renderer-side screen description. In M1 the terminal snapshot is converted into this; in
//! M0 the prototype fills it with sample text.

use crate::model::palette::TermColor;

/// Cell attribute bits.
pub mod attr {
    /// Bold.
    pub const BOLD: u16 = 1 << 0;
    /// Faint (SGR 2).
    pub const FAINT: u16 = 1 << 1;
    /// Italic.
    pub const ITALIC: u16 = 1 << 2;
    /// Single underline.
    pub const UNDERLINE: u16 = 1 << 3;
    /// Reverse video.
    pub const REVERSE: u16 = 1 << 4;
    /// Strikethrough.
    pub const STRIKE: u16 = 1 << 5;
}

/// One grid cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// Character (space = empty).
    pub ch: char,
    /// Foreground.
    pub fg: TermColor,
    /// Background.
    pub bg: TermColor,
    /// [`attr`] bits.
    pub attrs: u16,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: TermColor::Default,
            bg: TermColor::Default,
            attrs: 0,
        }
    }
}

/// Cursor shape (DECSCUSR) and skin (SPEC 3.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    /// The signature type-guide (default shape with `cursor.skin = "guide"`).
    Guide,
    /// Solid block.
    Block,
    /// Underline.
    Underline,
    /// Bar.
    Bar,
}

/// Cursor state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// Column.
    pub col: u32,
    /// Row.
    pub row: u32,
    /// Shape.
    pub shape: CursorShape,
    /// Visible (DECTCEM).
    pub visible: bool,
}

/// A screen of cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    cols: u32,
    rows: u32,
    cells: Vec<Cell>,
    /// Absolute line id of row 0 (seeds use `first_line_id + row`).
    pub first_line_id: u64,
    /// Cursor.
    pub cursor: Cursor,
}

impl Screen {
    /// Blank screen.
    #[must_use]
    pub fn new(cols: u32, rows: u32) -> Self {
        Self {
            cols,
            rows,
            cells: vec![Cell::default(); (cols * rows) as usize],
            first_line_id: 0,
            cursor: Cursor {
                col: 0,
                row: 0,
                shape: CursorShape::Guide,
                visible: true,
            },
        }
    }

    /// Columns.
    #[must_use]
    pub fn cols(&self) -> u32 {
        self.cols
    }

    /// Rows.
    #[must_use]
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// Cell at a position, if inside.
    #[must_use]
    pub fn get(&self, col: u32, row: u32) -> Option<&Cell> {
        if col < self.cols && row < self.rows {
            self.cells.get((row * self.cols + col) as usize)
        } else {
            None
        }
    }

    /// Mutable cell at a position, if inside.
    pub fn get_mut(&mut self, col: u32, row: u32) -> Option<&mut Cell> {
        if col < self.cols && row < self.rows {
            self.cells.get_mut((row * self.cols + col) as usize)
        } else {
            None
        }
    }
}
