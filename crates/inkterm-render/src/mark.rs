//! The command-result mark, pure helpers (M9, `docs/specs/result-mark.md` Part A): the band layout
//! of FR-MARK-3 (D237). No GPU types: the window glue (`inkterm-app` `win/mark.rs`) places the
//! figure with these and hands it to the renderer. The mark artwork is a Lottie clip (owner
//! decision 2026-11-20), the artboard stroke geometry was dropped.
//!
//! The stroke layer's slot size is no longer derived from these constants (D238).

/// No mark in a band below this height (points, FR-MARK-3).
pub const MIN_BAND_PT: f32 = 12.0;
/// Bands from this height up keep the whole drawing box inside the band (points).
pub const INSIDE_BAND_PT: f32 = 18.0;
/// Largest visible-bounds height (points) and largest drawing-box height (points, D237).
pub const MAX_H_PT: f32 = 24.0;
pub const MAX_BOX_PT: f32 = 32.0;
/// Smallest and largest `D_min` of the band rule (points).
pub const MIN_D_PT: f32 = 10.0;
pub const MAX_D_PT: f32 = 18.0;
/// Room the band rule keeps around the box (points).
pub const BAND_ROOM_PT: f32 = 4.0;
/// Distance of the drawing box's right edge from the sheet's right edge (points, D237).
pub const RIGHT_INSET_PT: f32 = 7.0;
/// Top of the box below the band top when the box extends below the ink (points).
pub const TOP_GAP_PT: f32 = 2.0;
/// Margin between the drawing box and its atlas slot (points, D238: slot 36 pt, box <= 32 pt).
pub const SLOT_MARGIN_PT: f32 = 2.0;
/// Scrollbar track width and inset from the sheet's right edge (points).
pub const TRACK_W_PT: f32 = 4.0;
pub const TRACK_INSET_PT: f32 = 2.0;
/// Rectangle `[x0, y0, x1, y1]` in window device px.
pub type Rect4 = [f32; 4];

/// The recorded rectangles of one clip in composition units (`tests/data/lottie_bounds.json`,
/// D237).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipBounds {
    pub visible: [f64; 4],
    pub drawing: [f64; 4],
}

impl ClipBounds {
    /// Drawing box height over visible bounds height.
    #[must_use]
    pub fn k(&self) -> f64 {
        (self.drawing[3] - self.drawing[1]) / (self.visible[3] - self.visible[1])
    }
}

const RECORDED: &str = include_str!("../tests/data/lottie_bounds.json");

fn rect_of(v: &serde_json::Value) -> Option<[f64; 4]> {
    let a = v.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
        a.get(3)?.as_f64()?,
    ])
}

/// The recorded bounds of a shipped mark clip (`"mark-ok"` or `"mark-fail"`).
#[must_use]
pub fn recorded_bounds(name: &str) -> Option<ClipBounds> {
    use std::sync::OnceLock;
    static DATA: OnceLock<Option<serde_json::Value>> = OnceLock::new();
    let v = DATA
        .get_or_init(|| serde_json::from_str(RECORDED).ok())
        .as_ref()?
        .get(name)?;
    Some(ClipBounds {
        visible: rect_of(v.get("visible")?)?,
        drawing: rect_of(v.get("drawing")?)?,
    })
}

/// What the layout needs of one pane, in window device px.
#[derive(Debug, Clone, Copy)]
pub struct PaneBand<'a> {
    /// Backing scale (px per point).
    pub scale: f32,
    /// The pane's sheet.
    pub sheet: Rect4,
    /// Top of the first grid row.
    pub grid_y: f32,
    /// Height of the title-bar strip at the top of the sheet that has no cells (0: none, the
    /// pane is not under the title bar). The band is then the strip plus the padding.
    pub strip: f32,
    /// What the strip must keep clear while the band includes it: the drawn window title and
    /// the traffic lights. Used only when `strip > 0`.
    pub obstacles: &'a [Rect4],
    /// The search pill is open in this pane: no mark (FR-MARK-3).
    pub search_open: bool,
}

/// Where the mark goes (D237).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkLayout {
    /// Height of the visible bounds in points.
    pub h_pt: f32,
    /// Drawing box size in px.
    pub box_px: [f32; 2],
    /// Drawing box top-left in window px, whole pixels (floored).
    pub origin: [i32; 2],
    /// The band the mark lives in, px.
    pub band: Rect4,
    /// The band included the title strip.
    pub with_strip: bool,
    /// The box extends below the ink (band of 12..18 pt).
    pub below_ink: bool,
    /// Composition units to box px: `p' = f x p + offset` (visible bounds drawn `h_pt` tall).
    pub factor: f64,
}

impl MarkLayout {
    /// The drawing box, px.
    #[must_use]
    pub fn box_rect(&self) -> Rect4 {
        let [x, y] = self.origin;
        [
            x as f32,
            y as f32,
            x as f32 + self.box_px[0],
            y as f32 + self.box_px[1],
        ]
    }
}

fn hits(a: Rect4, b: Rect4) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// `D_min` of the band rule for a band of `band_pt` and a clip with factor `k`.
#[must_use]
pub fn d_min_pt(band_pt: f32, k: f32) -> f32 {
    MIN_D_PT.max(MAX_D_PT.min((band_pt - BAND_ROOM_PT) / k))
}

fn place(band: Rect4, sheet: Rect4, scale: f32, b: &ClipBounds) -> Option<MarkLayout> {
    let band_pt = (band[3] - band[1]) / scale;
    if band_pt.is_nan() || band_pt < MIN_BAND_PT {
        return None;
    }
    let k = b.k() as f32;
    let inside = band_pt >= INSIDE_BAND_PT;
    let h_pt = if inside {
        MAX_H_PT
            .min((band_pt - BAND_ROOM_PT) / k)
            .min(MAX_BOX_PT / k)
            .max(d_min_pt(band_pt, k))
    } else {
        MAX_H_PT.min(MAX_BOX_PT / k)
    };
    let vis_h = b.visible[3] - b.visible[1];
    let factor = f64::from(h_pt * scale) / vis_h;
    let box_px = [
        ((b.drawing[2] - b.drawing[0]) * factor) as f32,
        ((b.drawing[3] - b.drawing[1]) * factor) as f32,
    ];
    let top = if inside {
        band[1] + ((band[3] - band[1]) - box_px[1]) * 0.5
    } else {
        band[1] + TOP_GAP_PT * scale
    };
    let ox = (sheet[2] - RIGHT_INSET_PT * scale - box_px[0]).floor();
    let oy = top.floor();
    (ox >= sheet[0]).then_some(MarkLayout {
        h_pt,
        box_px,
        origin: [ox as i32, oy as i32],
        band,
        with_strip: false,
        below_ink: !inside,
        factor,
    })
}

/// Placement of the mark of one pane (FR-MARK-3, D237): `None` when the band is below 12 pt, the
/// box does not fit inside the sheet sideways or search is open in the pane. With a title strip
/// the band is the strip plus the padding unless the box would touch an obstacle; then it is the
/// padding alone.
#[must_use]
pub fn layout(p: &PaneBand<'_>, b: &ClipBounds) -> Option<MarkLayout> {
    if p.search_open {
        return None;
    }
    let s = p.scale;
    let [x0, y0, x1, _] = p.sheet;
    if p.strip > 0.0 {
        let full = [x0, y0, x1, p.grid_y];
        if let Some(mut l) = place(full, p.sheet, s, b)
            && !p.obstacles.iter().any(|o| hits(l.box_rect(), *o))
        {
            l.with_strip = true;
            return Some(l);
        }
    }
    place([x0, y0 + p.strip, x1, p.grid_y], p.sheet, s, b)
}

/// The clip rectangle of the mark's pixels: its band inside the sheet, or, when the box extends
/// below the ink, from the band top to the sheet's bottom, px.
#[must_use]
pub fn clip(l: &MarkLayout, sheet: Rect4) -> Rect4 {
    [
        l.band[0].max(sheet[0]),
        l.band[1].max(sheet[1]),
        l.band[2].min(sheet[2]),
        if l.below_ink {
            sheet[3]
        } else {
            l.band[3].min(sheet[3])
        },
    ]
}

/// The scrollbar track of a pane (FR-MARK-3): 4 pt wide, 2 pt inside the sheet's right edge, the
/// grid's height only.
#[must_use]
pub fn scrollbar_track(sheet_x1: f32, grid_y: f32, grid_h: f32, scale: f32) -> Rect4 {
    let right = sheet_x1 - TRACK_INSET_PT * scale;
    [right - TRACK_W_PT * scale, grid_y, right, grid_y + grid_h]
}

/// The overlay scrollbar stays at full strength this long after a scroll (SPEC 3.9, B-013).
pub const SCROLLBAR_HOLD_MS: f64 = 1000.0;
/// The overlay scrollbar fades out over this long after the hold (SPEC 3.9, B-013).
pub const SCROLLBAR_FADE_MS: f64 = 300.0;

/// Opacity of the overlay scrollbar (SPEC 3.9, B-013): 1 while the pane is scrolled back or
/// within [`SCROLLBAR_HOLD_MS`] of a scroll, fading to 0 over [`SCROLLBAR_FADE_MS`], else 0.
/// `since_scroll_ms`: milliseconds since the last scroll, `None` when the pane never scrolled.
#[must_use]
pub fn scrollbar_alpha(display_offset: usize, since_scroll_ms: Option<f64>) -> f32 {
    if display_offset > 0 {
        return 1.0;
    }
    match since_scroll_ms {
        Some(t) if t < SCROLLBAR_HOLD_MS => 1.0,
        Some(t) if t < SCROLLBAR_HOLD_MS + SCROLLBAR_FADE_MS => {
            (1.0 - (t - SCROLLBAR_HOLD_MS) / SCROLLBAR_FADE_MS) as f32
        }
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_alpha_holds_then_fades_then_hides() {
        assert!(
            (scrollbar_alpha(5, None) - 1.0).abs() < 1e-6,
            "scrolled back"
        );
        assert!((scrollbar_alpha(0, Some(0.0)) - 1.0).abs() < 1e-6);
        assert!((scrollbar_alpha(0, Some(999.0)) - 1.0).abs() < 1e-6);
        assert!(
            (scrollbar_alpha(0, Some(1150.0)) - 0.5).abs() < 1e-6,
            "mid fade"
        );
        assert!(scrollbar_alpha(0, Some(1300.0)).abs() < 1e-6);
        assert!(scrollbar_alpha(0, None).abs() < 1e-6, "never scrolled");
    }

    #[test]
    fn recorded_bounds_load() {
        let ok = recorded_bounds("mark-ok").unwrap();
        let fail = recorded_bounds("mark-fail").unwrap();
        assert!((ok.k() - 1.0).abs() < 1e-9);
        assert!((fail.k() - 1.168).abs() < 1e-3);
    }

    #[test]
    fn d_min_rule() {
        assert!((d_min_pt(18.0, 1.4) - 10.0).abs() < 1e-5);
        assert!((d_min_pt(42.0, 1.0) - 18.0).abs() < 1e-5);
    }
}
