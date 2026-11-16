//! Window, sheet and grid geometry in device pixels (SPEC 3.2).

/// Desk margin around a single sheet in points. SPEC 3.2 defines the sheet and the desk but
/// not a margin for a single pane; the prototype uses a small one so the desk and the paper
/// edge are visible (to be confirmed at the M0 review).
pub const DESK_MARGIN_PT: f32 = 8.0;
/// Sheet inner padding in points (SPEC 3.2, `window.padding`).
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
}

impl Geometry {
    /// Lays out a sheet filling the window minus the desk margin, with as many cells as fit.
    #[must_use]
    pub fn fit(window_w: u32, window_h: u32, scale: f32, cell_w: u32, cell_h: u32) -> Self {
        let margin = (DESK_MARGIN_PT * scale).round();
        let pad = (PADDING_PT * scale).round();
        let sheet = Rect {
            x0: margin,
            y0: margin,
            x1: (window_w as f32 - margin).max(margin + 1.0),
            y1: (window_h as f32 - margin).max(margin + 1.0),
        };
        let cell_w = cell_w.max(1);
        let cell_h = cell_h.max(1);
        let cols = ((sheet.w() - 2.0 * pad).max(0.0) as u32 / cell_w).max(1);
        let rows = ((sheet.h() - 2.0 * pad).max(0.0) as u32 / cell_h).max(1);
        // Remaining pixels become padding: centre the grid inside the sheet (FR-WIN-1).
        let used_w = (cols * cell_w) as f32;
        let used_h = (rows * cell_h) as f32;
        let grid_x = (sheet.x0 + ((sheet.w() - used_w) * 0.5).max(pad)).floor();
        let grid_y = (sheet.y0 + ((sheet.h() - used_h) * 0.5).max(pad)).floor();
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
        }
    }

    /// Window size in px that holds exactly `cols` x `rows` cells.
    #[must_use]
    pub fn window_for_grid(
        cols: u32,
        rows: u32,
        scale: f32,
        cell_w: u32,
        cell_h: u32,
    ) -> (u32, u32) {
        let margin = (DESK_MARGIN_PT * scale).round() as u32;
        let pad = (PADDING_PT * scale).round() as u32;
        (
            cols * cell_w + 2 * (margin + pad),
            rows * cell_h + 2 * (margin + pad),
        )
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
