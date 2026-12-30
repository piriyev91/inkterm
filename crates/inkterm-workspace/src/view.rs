//! The sidebar view model and its pure geometry (FR-SB-5, FR-SB-8, T-SB-HIT).
//!
//! All values are in points, with the origin at the top-left of the window content. The
//! renderer draws the rectangles it is given; it does not compute layout itself.

use crate::command::RowTarget;
use crate::config::Presentation;
use crate::status::Mark;

/// Width of the disclosure triangle's drawn area and hit area, in points.
pub const DISCLOSURE_PT: f64 = 14.0;
/// Indent of each depth (space 0, tab 1, pane 2), in points.
pub const INDENT_PT: f64 = 10.0;
/// Drawn size of `+` and close buttons, in points.
pub const BUTTON_DRAW_PT: f64 = 18.0;
/// Hit size of `+` and close buttons, in points.
pub const BUTTON_HIT_PT: f64 = 22.0;
/// Smallest row height, in points.
pub const ROW_MIN_PT: f64 = 20.0;
/// Padding added to the cell height for a row, in points.
pub const ROW_PAD_PT: f64 = 2.0;
/// Smallest height of a collapsed strip cell, in points: 2 pt margin, the letter (19 pt), 2 pt
/// gap and the status mark (9 pt), so a marked cell never overlaps its letter (FR-SB-5, FR-SB-7).
pub const STRIP_CELL_MIN_PT: f64 = 32.0;
/// Gap above each space row after the first, in points.
pub const ROW_GAP_PT: f64 = 2.0;
/// Width of the resize handle's hit area (points). At the left side it is centred on the
/// sidebar's inner edge.
pub const HANDLE_HIT_PT: f64 = 10.0;
/// How far the handle of a sidebar at the right side reaches into the sidebar (points): the rule
/// only, so the disclosure triangles at that edge keep their clicks (D461).
pub const HANDLE_INSIDE_RIGHT_PT: f64 = 2.0;
/// Pointer travel that starts a drag, in points.
pub const DRAG_THRESHOLD_PT: f64 = 4.0;
/// Where the header's title starts, in points.
pub const TITLE_X_PT: f64 = 14.0;
/// Gap between the header's title, its pill and its `+`, in points.
pub const PILL_GAP_PT: f64 = 2.0;
/// Horizontal padding inside the header's pill, in points.
pub const PILL_PAD_PT: f64 = 4.0;
/// Space above and below the header's pill, in points.
pub const PILL_V_PT: f64 = 3.0;
/// The header text.
pub const HEADER_TITLE: &str = "Workspaces";

/// Height of one row for a cell height: `max(20, cell_h + 2)` points (FR-SB-5).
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

    /// The rectangle `dx` points further right.
    #[must_use]
    pub const fn right_by(self, dx: f64) -> Self {
        Self {
            x: self.x + dx,
            ..self
        }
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

impl Button {
    const fn right_by(self, dx: f64) -> Self {
        Self {
            draw: self.draw.right_by(dx),
            hit: self.hit.right_by(dx),
        }
    }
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
    /// How many sessions wait for the user (FR-SP-5); `None` when the header has no room.
    pub waiting: Option<WaitingPill>,
}

/// The header's `N waiting` pill: a click goes to the next session that needs the user.
#[derive(Debug, Clone, PartialEq)]
pub struct WaitingPill {
    /// The pill's rectangle, drawn and hit.
    pub rect: Rect,
    /// `2 waiting`, or the number alone in a narrow header.
    pub text: String,
    /// Someone waits: the pill is amber.
    pub any: bool,
}

/// A program's text at the right end of its row (FR-SP-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramText {
    /// Why it waits; `None` while it works.
    pub reason: Option<&'static str>,
    /// How long; `None` when the start is not known.
    pub time: Option<String>,
}

/// One row of the list, already scrolled into view.
#[derive(Debug, Clone, PartialEq)]
pub struct RowView {
    /// What the row is.
    pub target: RowTarget,
    /// Indent of the row: 0, 10 or 20 points.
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
    /// The waiting reason and time of the row's program (standard detail and `status_detail`).
    pub program: Option<ProgramText>,
    /// Whether this row is the shown space, the shown tab or the focused pane.
    pub active: bool,
    /// A group separator above this row: set on a space row after the first, so a workspace is
    /// told apart from the children of the one before it.
    pub divider: bool,
    /// The number of tabs of a space row (`None` on tab and pane rows).
    pub count: Option<usize>,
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
    /// Width taken from the content at the sidebar's side (0 when hidden).
    pub width: f64,
    /// The sidebar rectangle.
    pub rect: Rect,
    /// Where the pane area starts: `x = sidebar_w`, or 0 with the sidebar at the right side
    /// (FR-SB-5).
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
    /// The header's `N waiting` pill: go to the next session that needs the user.
    Waiting,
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
    /// Moves everything drawn and hit `dx` points to the right: the view is laid out at the
    /// window's left edge, a sidebar at the right side is that view moved (D460).
    pub(crate) fn move_right(&mut self, dx: f64) {
        self.rect = self.rect.right_by(dx);
        self.handle = self.handle.map(|r| r.right_by(dx));
        if let Some(header) = &mut self.header {
            header.rect = header.rect.right_by(dx);
            header.plus = header.plus.right_by(dx);
            if let Some(pill) = &mut header.waiting {
                pill.rect = pill.rect.right_by(dx);
            }
        }
        for row in &mut self.rows {
            row.rect = row.rect.right_by(dx);
            row.close = row.close.right_by(dx);
            row.plus = row.plus.map(|b| b.right_by(dx));
            if let Some(d) = &mut row.disclosure {
                d.draw = d.draw.right_by(dx);
                d.hit = d.hit.right_by(dx);
            }
        }
        for cell in &mut self.strip {
            cell.rect = cell.rect.right_by(dx);
        }
    }

    /// What a point hits. Points outside the sidebar hit [`Hit::Outside`].
    #[must_use]
    pub fn hit_test(&self, x: f64, y: f64) -> Hit {
        // The resize handle at the left side is 10 pt wide, centred on the right edge, so its last
        // 3 pt overlap the close button's 22 pt hit area: the handle wins there (checked first).
        if let Some(handle) = self.handle
            && handle.contains(x, y)
        {
            return Hit::Handle;
        }
        if self.presentation == Presentation::Hidden
            || x < self.rect.x
            || x >= self.rect.x + self.width
        {
            return Hit::Outside;
        }
        // The header is fixed above the scrolling rows: a point in it never reaches a row,
        // even when a scrolled row is drawn under it.
        if let Some(header) = &self.header
            && header.rect.contains(x, y)
        {
            return if header.plus.hit.contains(x, y) {
                Hit::NewSpace
            } else if header
                .waiting
                .as_ref()
                .is_some_and(|p| p.rect.contains(x, y))
            {
                Hit::Waiting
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::config::SidebarConfig;
    use crate::ids::{PaneRef, TabRef};
    use crate::sidebar::{Labels, Sidebar, ViewInput};

    /// `v` is `want` (the geometry values are exact).
    fn is(v: f64, want: f64) -> bool {
        (v - want).abs() < f64::EPSILON
    }

    /// Rows are compact: `max(20, cell + 2)`, a 10 pt indent per depth and a 2 pt space gap.
    #[test]
    fn the_rows_are_compact() {
        assert!(is(row_height(19.0), 21.0), "a 19 pt cell gives a 21 pt row");
        assert!(is(row_height(12.0), 20.0), "a short cell keeps the floor");
        assert!(is(ROW_MIN_PT, 20.0));
        assert!(is(INDENT_PT, 10.0), "one depth is 10 pt");
        assert!(is(2.0 * INDENT_PT, 20.0), "two depths are 20 pt");
        assert!(is(ROW_GAP_PT, 2.0), "the space gap is 2 pt");
        assert!(is(DISCLOSURE_PT, 14.0));
    }

    struct Names;

    impl Labels for Names {
        fn tab_label(&self, _tab: TabRef) -> String {
            String::new()
        }
        fn pane_label(&self, _pane: PaneRef) -> String {
            String::new()
        }
        fn pane_detail(&self, _pane: PaneRef) -> Option<String> {
            None
        }
    }

    /// Two workspaces with children: the divider sits above the second space row only.
    #[test]
    fn only_the_space_rows_after_the_first_carry_a_divider() {
        let mut sb = Sidebar::new();
        sb.apply(Command::AddSpace {
            cwd: Some("/x/api".to_owned()),
            tab: TabRef::new(1),
            pane: PaneRef::new(1),
        })
        .expect("space 1");
        sb.apply(Command::AddPane {
            tab: TabRef::new(1),
            pane: PaneRef::new(2),
        })
        .expect("split tab 1");
        sb.apply(Command::AddSpace {
            cwd: Some("/x/web".to_owned()),
            tab: TabRef::new(2),
            pane: PaneRef::new(3),
        })
        .expect("space 2");
        let config = SidebarConfig::default();
        let input = ViewInput {
            config: &config,
            window_w: 1200.0,
            content_h: 800.0,
            cell_h: 16.0,
            cell_w: 8.0,
            waiting: 0,
            title_inset: 28.0,
            pane_area_min_w: 300.0,
            narrow: None,
            scroll: 0.0,
            now: std::time::Duration::ZERO,
        };
        let view = sb.view(&input, &Names);
        let spaces: Vec<&RowView> = view
            .rows
            .iter()
            .filter(|row| matches!(row.target, RowTarget::Space(_)))
            .collect();
        assert_eq!(spaces.len(), 2, "two space rows");
        assert!(
            !spaces[0].divider,
            "the first space row has no line above it"
        );
        assert!(spaces[1].divider, "the second space row carries the line");
        assert!(
            view.rows
                .iter()
                .filter(|row| !matches!(row.target, RowTarget::Space(_)))
                .all(|row| !row.divider),
            "a tab or pane row never carries the line"
        );
    }
}
