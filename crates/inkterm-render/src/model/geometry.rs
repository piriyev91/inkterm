//! Window, sheet and grid geometry in device pixels (SPEC 3.2).

/// `window.desk_margin` default in points (SPEC 3.2, 1.1 update: paper edge to edge). The
/// earlier look used 8.
pub const DESK_MARGIN_PT: f32 = 0.0;
/// Height of the macOS title bar strip the content extends under (full-size content view),
/// in points. No text cell lies under it (SPEC 3.9).
pub const TITLEBAR_PT: f32 = 28.0;
/// Fixture height and clearance as fractions of the font size (SPEC 3.3.3): the bottom
/// padding is at least `(0.667 + 2 * 0.133) * fs`.
pub const FIXTURE_PAD_FS: f32 = 0.667 + 2.0 * 0.133;
/// Font size the default layout assumes (points).
pub const DEFAULT_FONT_PT: f32 = 15.0;
/// Minimum grid width in cells (D123). Equal to `inkterm_term::MIN_COLS` (the renderer does
/// not depend on the terminal crate; `inkterm-app` checks both at compile time).
pub const MIN_GRID_COLS: u32 = 2;

/// Layout options of [`Geometry::fit_with`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutOpts {
    /// `window.desk_margin` in points (0..40).
    pub desk_margin_pt: f32,
    /// Strip at the top with no cells (title bar), in points.
    pub top_inset_pt: f32,
    /// Font size in points (fixture size, minimum bottom padding).
    pub font_pt: f32,
    /// The bottom-model fixture is shown: raise the bottom padding to hold it.
    pub fixture: bool,
    /// `window.padding`: sheet inner padding in points.
    pub padding_pt: f32,
}

impl Default for LayoutOpts {
    fn default() -> Self {
        Self {
            desk_margin_pt: DESK_MARGIN_PT,
            top_inset_pt: 0.0,
            font_pt: DEFAULT_FONT_PT,
            fixture: true,
            padding_pt: PADDING_PT,
        }
    }
}
/// Sheet inner padding in points (SPEC 3.2, `window.padding`): the default.
pub const PADDING_PT: f32 = 14.0;
/// Sheet corner radius in points (SPEC 3.2).
pub const CORNER_RADIUS_PT: f32 = 3.0;

/// Axis-aligned rectangle in device pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub x0: f32,
    /// Top.
    pub y0: f32,
    /// Right.
    pub x1: f32,
    /// Bottom.
    pub y1: f32,
}

impl Rect {
    /// Width.
    #[must_use]
    pub fn w(&self) -> f32 {
        self.x1 - self.x0
    }
    /// Height.
    #[must_use]
    pub fn h(&self) -> f32 {
        self.y1 - self.y0
    }
    /// Centre.
    #[must_use]
    pub fn centre(&self) -> [f32; 2] {
        [
            f32::midpoint(self.x0, self.x1),
            f32::midpoint(self.y0, self.y1),
        ]
    }
}

/// Geometry of one window with one sheet, all in device pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    /// Backing scale factor (device px per point).
    pub scale: f32,
    /// Window width in px.
    pub window_w: u32,
    /// Window height in px.
    pub window_h: u32,
    /// The sheet (paper) rectangle.
    pub sheet: Rect,
    /// Top-left of cell (0, 0), integer px.
    pub grid_x: f32,
    /// Top-left of cell (0, 0), integer px.
    pub grid_y: f32,
    /// Cell width in px (integer).
    pub cell_w: f32,
    /// Cell height in px (integer).
    pub cell_h: f32,
    /// Grid columns.
    pub cols: u32,
    /// Grid rows.
    pub rows: u32,
    /// Desk margin around the sheet in px (0 = paper to the window edges).
    pub desk_margin: f32,
    /// Bottom padding in px (holds the bottom-model fixture, SPEC 3.3.3).
    pub pad_bottom: f32,
    /// Side padding in px (`window.padding`).
    pub pad: f32,
    /// Font size in px.
    pub font_px: f32,
}

impl Geometry {
    /// Lays out a sheet filling the window minus the desk margin, with as many cells as fit
    /// (default layout options).
    #[must_use]
    pub fn fit(window_w: u32, window_h: u32, scale: f32, cell_w: u32, cell_h: u32) -> Self {
        Self::fit_with(
            window_w,
            window_h,
            scale,
            cell_w,
            cell_h,
            LayoutOpts::default(),
        )
    }

    /// Bottom padding in px for the options (SPEC 3.3.3 minimum).
    fn bottom_pad(scale: f32, opts: LayoutOpts) -> f32 {
        let pad = opts.padding_pt * scale;
        if opts.fixture {
            pad.max(FIXTURE_PAD_FS * opts.font_pt * scale).round()
        } else {
            pad.round()
        }
    }

    /// [`fit`](Self::fit) with explicit layout options.
    #[must_use]
    pub fn fit_with(
        window_w: u32,
        window_h: u32,
        scale: f32,
        cell_w: u32,
        cell_h: u32,
        opts: LayoutOpts,
    ) -> Self {
        let margin = (opts.desk_margin_pt.clamp(0.0, 40.0) * scale).round();
        let sheet = Rect {
            x0: margin,
            y0: margin,
            x1: (window_w as f32 - margin).max(margin + 1.0),
            y1: (window_h as f32 - margin).max(margin + 1.0),
        };
        Self::for_pane(window_w, window_h, sheet, scale, cell_w, cell_h, opts)
    }

    /// Lays out one pane's sheet `sheet` (window px, from the split layout) inside a window
    /// of `window_w` x `window_h`, with as many cells as fit. All coordinates stay in window
    /// px, so the lamp (one per window) and every pane share one frame of reference. The
    /// title-bar strip with no cells applies to the panes in the top row only (their top
    /// edge at the desk margin); every pane keeps the bottom padding that holds the fixture,
    /// so a focus change never reflows a grid. `desk_margin` and `window.padding` come from
    /// `opts`.
    #[must_use]
    pub fn for_pane(
        window_w: u32,
        window_h: u32,
        sheet: Rect,
        scale: f32,
        cell_w: u32,
        cell_h: u32,
        opts: LayoutOpts,
    ) -> Self {
        let margin = (opts.desk_margin_pt.clamp(0.0, 40.0) * scale).round();
        let pad = (opts.padding_pt * scale).round();
        let pad_b = Self::bottom_pad(scale, opts);
        let top = if sheet.y0 <= margin + 0.5 {
            (opts.top_inset_pt * scale).round()
        } else {
            0.0
        };
        let cell_w = cell_w.max(1);
        let cell_h = cell_h.max(1);
        let cols = ((sheet.w() - 2.0 * pad).max(0.0) as u32 / cell_w).max(MIN_GRID_COLS);
        let avail_h = (sheet.h() - top - pad - pad_b).max(0.0);
        let rows = (avail_h as u32 / cell_h).max(1);
        // Remaining pixels become padding: centre the grid inside the sheet (FR-WIN-1).
        let used_w = (cols * cell_w) as f32;
        let used_h = (rows * cell_h) as f32;
        let grid_x = (sheet.x0 + ((sheet.w() - used_w) * 0.5).max(pad)).floor();
        let grid_y = (sheet.y0 + top + pad + ((avail_h - used_h) * 0.5).max(0.0)).floor();
        Self {
            scale,
            window_w,
            window_h,
            sheet,
            grid_x,
            grid_y,
            cell_w: cell_w as f32,
            cell_h: cell_h as f32,
            cols,
            rows,
            desk_margin: margin,
            pad_bottom: pad_b,
            pad,
            font_px: opts.font_pt * scale,
        }
    }

    /// Window size in px that holds exactly `cols` x `rows` cells (default layout options).
    #[must_use]
    pub fn window_for_grid(
        cols: u32,
        rows: u32,
        scale: f32,
        cell_w: u32,
        cell_h: u32,
    ) -> (u32, u32) {
        Self::window_for_grid_with(cols, rows, scale, cell_w, cell_h, LayoutOpts::default())
    }

    /// [`window_for_grid`](Self::window_for_grid) with explicit layout options.
    #[must_use]
    pub fn window_for_grid_with(
        cols: u32,
        rows: u32,
        scale: f32,
        cell_w: u32,
        cell_h: u32,
        opts: LayoutOpts,
    ) -> (u32, u32) {
        let margin = (opts.desk_margin_pt.clamp(0.0, 40.0) * scale).round() as u32;
        let pad = (opts.padding_pt * scale).round() as u32;
        let pad_b = Self::bottom_pad(scale, opts) as u32;
        let top = (opts.top_inset_pt * scale).round() as u32;
        (
            cols * cell_w + 2 * (margin + pad),
            rows * cell_h + 2 * margin + top + pad + pad_b,
        )
    }

    /// Which sides of the sheet face desk (a divider or the desk margin) rather than the
    /// window edge: `[left, top, right, bottom]` (SPEC 3.2: radius, darker edge and contact
    /// shadow exist only on those sides).
    #[must_use]
    pub fn faces_desk(&self) -> [bool; 4] {
        [
            self.sheet.x0 > 0.5,
            self.sheet.y0 > 0.5,
            self.sheet.x1 < self.window_w as f32 - 0.5,
            self.sheet.y1 < self.window_h as f32 - 0.5,
        ]
    }

    /// Centre `y` of the bottom padding: the resting fixture (SPEC 3.3.2 `o.y`).
    #[must_use]
    pub fn fixture_y(&self) -> f32 {
        self.sheet.y1 - self.pad_bottom * 0.5
    }

    /// Fixture width in px (`2.0 * fs`, SPEC 3.3.3).
    #[must_use]
    pub fn fixture_w(&self) -> f32 {
        2.0 * self.font_px
    }

    /// Centre of a cell in px.
    #[must_use]
    pub fn cell_centre(&self, col: u32, row: u32) -> [f32; 2] {
        [
            self.grid_x + (col as f32 + 0.5) * self.cell_w,
            self.grid_y + (row as f32 + 0.5) * self.cell_h,
        ]
    }

    /// Window centre in px.
    #[must_use]
    pub fn window_centre(&self) -> [f32; 2] {
        [self.window_w as f32 * 0.5, self.window_h as f32 * 0.5]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D123: a sheet narrower than two cells still gets the 2 x 1 minimum grid.
    #[test]
    fn tiny_sheet_gets_the_minimum_grid() {
        let g = Geometry::fit_with(1, 1, 1.0, 9, 18, LayoutOpts::default());
        assert_eq!((g.cols, g.rows), (MIN_GRID_COLS, 1));
    }

    /// T-LAMP: the resting fixture (height `0.667 fs` centred in the bottom padding, width
    /// `2 fs`) never intersects a grid cell, for every font size, scale, window size and desk
    /// margin (SPEC 3.3.3 minimum bottom padding).
    #[test]
    fn resting_fixture_never_intersects_the_grid() {
        for scale in [1.0f32, 2.0] {
            for font_pt in (6..=48).map(|f| f as f32) {
                // Courier-like cell: 0.6 em wide, 1.27 em high (integer px).
                let cell_w = (0.6 * font_pt * scale).round().max(1.0) as u32;
                let cell_h = (1.27 * font_pt * scale).round().max(1.0) as u32;
                for margin in [0.0, 8.0] {
                    let opts = LayoutOpts {
                        desk_margin_pt: margin,
                        top_inset_pt: TITLEBAR_PT,
                        font_pt,
                        fixture: true,
                        padding_pt: PADDING_PT,
                    };
                    for (cols, rows) in [(80, 24), (100, 30), (20, 3)] {
                        let (w, h) =
                            Geometry::window_for_grid_with(cols, rows, scale, cell_w, cell_h, opts);
                        for extra in [0, 1, 7, cell_h - 1] {
                            let g = Geometry::fit_with(w, h + extra, scale, cell_w, cell_h, opts);
                            let grid_bottom = g.grid_y + g.rows as f32 * g.cell_h;
                            let half_h = 0.667 * g.font_px * 0.5;
                            let top = g.fixture_y() - half_h;
                            assert!(
                                top >= grid_bottom,
                                "fs {font_pt} @{scale}x margin {margin} {cols}x{rows}+{extra}: \
                                 fixture top {top} above grid bottom {grid_bottom}"
                            );
                            assert!(g.fixture_y() + half_h <= g.sheet.y1);
                            assert!(g.fixture_w() <= g.sheet.w() - 2.0 * g.pad);
                        }
                    }
                }
            }
        }
    }
}
