//! The sidebar view model and its pure geometry (FR-SB-5, FR-SB-8, T-SB-HIT).
//!
//! All values are in points, with the origin at the top-left of the window content. The
//! renderer draws the rectangles it is given; it does not compute layout itself.

use crate::command::RowTarget;
use crate::config::Presentation;
use crate::status::Mark;

/// Width of the disclosure triangle's drawn area and hit area, in points.
pub const DISCLOSURE_PT: f64 = 16.0;
/// Indent of each depth (space 0, tab 1, pane 2), in points.
pub const INDENT_PT: f64 = 12.0;
/// Drawn size of `+` and close buttons, in points.
pub const BUTTON_DRAW_PT: f64 = 18.0;
/// Hit size of `+` and close buttons, in points.
pub const BUTTON_HIT_PT: f64 = 22.0;
/// Smallest row height, in points.
pub const ROW_MIN_PT: f64 = 22.0;
/// Padding added to the cell height for a row, in points.
pub const ROW_PAD_PT: f64 = 6.0;
/// Smallest height of a collapsed strip cell, in points: 2 pt margin, the letter (19 pt), 2 pt
/// gap and the status mark (9 pt), so a marked cell never overlaps its letter (FR-SB-5, FR-SB-7).
pub const STRIP_CELL_MIN_PT: f64 = 32.0;
/// Gap above each space row after the first, in points.
pub const ROW_GAP_PT: f64 = 4.0;
/// Width of the resize handle's hit area, centred on the sidebar's right edge (points).
pub const HANDLE_HIT_PT: f64 = 10.0;
/// Pointer travel that starts a drag, in points.
pub const DRAG_THRESHOLD_PT: f64 = 4.0;
/// The header text.
pub const HEADER_TITLE: &str = "Workspaces";

/// Height of one row for a cell height: `max(22, cell_h + 6)` points (FR-SB-5).
#[must_use]
pub fn row_height(cell_h: f64) -> f64 {
    (cell_h + ROW_PAD_PT).max(ROW_MIN_PT)
}

/// A rectangle in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl Rect {
    /// A rectangle from its origin and size.
    #[must_use]
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    /// Whether a point lies inside (left and top edges included, right and bottom excluded).
    #[must_use]
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// A button: what is drawn and what is hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Button {
    /// The drawn rectangle (18 x 18 pt).
    pub draw: Rect,
    /// The hit rectangle (22 x 22 pt).
    pub hit: Rect,
}

/// The disclosure triangle of a row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Disclosure {
    /// The drawn rectangle (16 pt).
    pub draw: Rect,
    /// The hit rectangle: the whole indent area of the row.
    pub hit: Rect,
    /// Whether the row shows its children.
    pub expanded: bool,
}

/// The header row (`Workspaces` and the `+` button).
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    /// The row rectangle.
    pub rect: Rect,
    /// The title text.
    pub title: &'static str,
    /// The button that adds a space.
    pub plus: Button,
}

/// One row of the list, already scrolled into view.
#[derive(Debug, Clone, PartialEq)]
pub struct RowView {
    /// What the row is.
    pub target: RowTarget,
    /// Indent of the row: 0, 12 or 24 points.
    pub indent: f64,
    /// The row rectangle, full sidebar width.
    pub rect: Rect,
    /// The main label.
    pub label: String,
    /// The secondary text (a pane's cwd basename, standard detail only).
    pub secondary: Option<String>,
    /// The disclosure triangle, for rows that have children.
    pub disclosure: Option<Disclosure>,
    /// The close button (drawn on hover).
    pub close: Button,
    /// The `+` button of a space row (new tab).
    pub plus: Option<Button>,
    /// The left mark.
    pub mark: Option<Mark>,
    /// Whether unseen output sits below this row (a dot at its right end).
    pub unseen: bool,
    /// Running time beside a running pane (standard detail and `elapsed` on).
    pub elapsed: Option<String>,
    /// The exit status of a failed pane (standard detail only).
    pub exit_text: Option<String>,
    /// Whether this row is the shown space, the shown tab or the focused pane.
    pub active: bool,
}

/// One cell of the collapsed strip.
#[derive(Debug, Clone, PartialEq)]
pub struct StripCell {
    /// The cell rectangle.
    pub rect: Rect,
    /// The space the cell switches to.
    pub space: crate::ids::SpaceId,
    /// The letter, or a digit `1`..`8` when two names share a letter (1..8 match Cmd+Ctrl+1..8;
    /// positions 9 and later keep their letter).
    pub letter: char,
    /// The space's aggregate mark.
    pub mark: Option<Mark>,
    /// Whether the space is shown.
    pub active: bool,
}

/// Everything the renderer draws for the sidebar of one window.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarView {
    /// How the sidebar is drawn now.
    pub presentation: Presentation,
    /// Width taken from the left of the content (0 when hidden).
    pub width: f64,
    /// The sidebar rectangle.
    pub rect: Rect,
    /// Where the pane area starts (`x = sidebar_w`, FR-SB-5).
    pub pane_origin_x: f64,
    /// Whether the tab bar is hidden (expanded sidebar, D297).
    pub tab_bar_hidden: bool,
    /// The resize handle's hit area (expanded only).
    pub handle: Option<Rect>,
    /// The header (expanded only).
    pub header: Option<Header>,
    /// The rows in view, top to bottom.
    pub rows: Vec<RowView>,
    /// The strip cells (strip only).
    pub strip: Vec<StripCell>,
    /// The scroll offset used, clamped to `0..=max_scroll`.
    pub scroll: f64,
    /// The largest useful scroll offset.
    pub max_scroll: f64,
}

/// What a point of the window hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// Outside the sidebar.
    Outside,
    /// The resize handle.
    Handle,
    /// The header's `+`: add a space.
    NewSpace,
    /// A strip cell: switch to this space.
    Strip(crate::ids::SpaceId),
    /// Inside a row.
    Row {
        /// The row.
        target: RowTarget,
        /// The part of the row.
        part: RowPart,
    },
    /// Inside the sidebar, on nothing.
    Empty,
}

/// The part of a row a point hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowPart {
    /// The label area: select the row.
    Label,
    /// The disclosure triangle or its indent: expand or collapse.
    Disclosure,
    /// The `+` of a space row: new tab.
    Plus,
    /// The close button.
    Close,
}

/// Where a dragged row would land (FR-SB-10): before `before`, or at the end when `None`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropPosition {
    /// The row the dragged item goes before; `None` for the end of the list.
    pub before: Option<RowTarget>,
    /// The y of the insertion line.
    pub line_y: f64,
}

impl SidebarView {
    /// What a point hits. Points outside the sidebar hit [`Hit::Outside`].
    #[must_use]
    pub fn hit_test(&self, x: f64, y: f64) -> Hit {
        // The resize handle is 10 pt wide, centred on the right edge, so its last 3 pt overlap
        // the close button's 22 pt hit area: the handle wins there (checked first).
        if let Some(handle) = self.handle
            && handle.contains(x, y)
        {
            return Hit::Handle;
        }
        if self.presentation == Presentation::Hidden || x < 0.0 || x >= self.width {
            return Hit::Outside;
        }
        // The header is fixed above the scrolling rows: a point in it never reaches a row,
        // even when a scrolled row is drawn under it.
        if let Some(header) = &self.header
            && header.rect.contains(x, y)
        {
            return if header.plus.hit.contains(x, y) {
                Hit::NewSpace
            } else {
                Hit::Empty
            };
        }
        if let Some(cell) = self.strip.iter().find(|cell| cell.rect.contains(x, y)) {
            return Hit::Strip(cell.space);
        }
        for row in &self.rows {
            if !row.rect.contains(x, y) {
                continue;
            }
            let part = if row.close.hit.contains(x, y) {
                RowPart::Close
            } else if row.plus.is_some_and(|plus| plus.hit.contains(x, y)) {
                RowPart::Plus
            } else if row
                .disclosure
                .is_some_and(|disclosure| disclosure.hit.contains(x, y))
            {
                RowPart::Disclosure
            } else {
                RowPart::Label
            };
            return Hit::Row {
                target: row.target,
                part,
            };
        }
        Hit::Empty
    }

    /// The insertion point for a drag at height `y`: before the first row whose middle lies
    /// below `y`, else at the end. `None` when the list has no rows.
    #[must_use]
    pub fn drop_position(&self, y: f64) -> Option<DropPosition> {
        let last = self.rows.last()?;
        for row in &self.rows {
            if y < row.rect.y + row.rect.h / 2.0 {
                return Some(DropPosition {
                    before: Some(row.target),
                    line_y: row.rect.y,
                });
            }
        }
        Some(DropPosition {
            before: None,
            line_y: last.rect.y + last.rect.h,
        })
    }
}

/// Whether a drag has travelled far enough to start (4 pt, FR-SB-10).
#[must_use]
pub fn drag_started(dx: f64, dy: f64) -> bool {
    dx.hypot(dy) >= DRAG_THRESHOLD_PT
}
