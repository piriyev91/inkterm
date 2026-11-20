//! The command-result mark, pure helpers (M9, `docs/specs/result-mark.md` Part A): the band layout
//! of FR-MARK-3 and the white-or-ink contrast rule of FR-MARK-5. No GPU types, not wired to the
//! renderer: the mark artwork is a Lottie clip (owner decision 2026-11-20), the artboard stroke
//! geometry was dropped.
//!
//! The stroke layer's slot size is no longer derived from these constants (D238).

use crate::model::color::{Rgb, contrast, hex, luminance};

// Superseded by Amendment 2 (D234..D241); removed in WP1c.
/// Largest figure box side in points.
pub const MAX_D_PT: f32 = 18.0;
/// Smallest figure box side in points (a smaller result is raised to it).
pub const MIN_D_PT: f32 = 10.0;
/// No mark in a band below this height (points).
pub const MIN_BAND_PT: f32 = 12.0;
// Superseded by Amendment 2 (D234..D241); removed in WP1c.
/// Room left for the pop overshoot (scale 1.062) in the size rule.
pub const POP_ROOM: f32 = 1.07;
/// Distance of the figure box's right edge from the sheet's right edge (points).
pub const RIGHT_INSET_PT: f32 = 6.0;
// Superseded by Amendment 2 (D234..D241); removed in WP1c.
/// Glow margin around the figure box that the layout keeps clear (points).
pub const GLOW_MARGIN_PT: f32 = 2.0;
/// Scrollbar track width and inset from the sheet's right edge (points).
pub const TRACK_W_PT: f32 = 4.0;
pub const TRACK_INSET_PT: f32 = 2.0;
/// Alpha of the white mode and of the ink modes (Increase Contrast uses 1.0).
pub const WHITE_ALPHA: f32 = 0.94;
pub const INK_ALPHA: f32 = 0.90;
// Superseded by Amendment 2 (D234..D241); removed in WP1c.
/// Glow of the white mode: strength; the radius is [`glow_radius_pt`].
pub const GLOW_G: f32 = 0.4;
/// Ink colour (`#2a2420`, FR-MARK-4), sRGB.
pub const INK_SRGB: u32 = 0x2A_24_20;

/// Glow box-blur radius in points for a figure box of `d_pt` (FR-MARK-5): `0.6 pt x min(D, 12) / 12`.
#[must_use]
pub fn glow_radius_pt(d_pt: f32) -> f32 {
    0.6 * d_pt.min(12.0) / 12.0
}

// ---- layout (FR-MARK-3) -----------------------------------------------------------------

/// Rectangle `[x0, y0, x1, y1]` in window device px.
pub type Rect4 = [f32; 4];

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

/// Where the mark goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkLayout {
    /// Figure box side in points and in px.
    pub d_pt: f32,
    pub d_px: f32,
    /// Box top-left in window px, whole pixels.
    pub origin: [i32; 2],
    /// The band the mark lives in (the glow and the figure are clipped to it), px.
    pub band: Rect4,
    /// The band included the title strip.
    pub with_strip: bool,
}

impl MarkLayout {
    /// Box centre in window px.
    #[must_use]
    pub fn centre(&self) -> [f32; 2] {
        [
            self.origin[0] as f32 + self.d_px * 0.5,
            self.origin[1] as f32 + self.d_px * 0.5,
        ]
    }

    /// The figure box (no pop, no glow), px.
    #[must_use]
    pub fn box_rect(&self) -> Rect4 {
        let [x, y] = self.origin;
        [
            x as f32,
            y as f32,
            x as f32 + self.d_px,
            y as f32 + self.d_px,
        ]
    }
}

/// `D` in points for a band of `band_pt` (FR-MARK-3): `min(18, (band - 4) / 1.07)` raised to 10;
/// `None` below a 12 pt band.
#[must_use]
pub fn size_pt(band_pt: f32) -> Option<f32> {
    if band_pt.is_nan() || band_pt < MIN_BAND_PT {
        return None;
    }
    Some(MAX_D_PT.min((band_pt - 4.0) / POP_ROOM).max(MIN_D_PT))
}

fn place(band: Rect4, sheet: Rect4, scale: f32) -> Option<MarkLayout> {
    let d_pt = size_pt((band[3] - band[1]) / scale)?;
    let d_px = d_pt * scale;
    let ox = (sheet[2] - RIGHT_INSET_PT * scale - d_px).round();
    let oy = (band[1] + ((band[3] - band[1]) - d_px) * 0.5).round();
    let l = MarkLayout {
        d_pt,
        d_px,
        origin: [ox as i32, oy as i32],
        band,
        with_strip: false,
    };
    // The whole figure (pop overshoot and glow margin) must lie inside the sheet sideways.
    let half = reach(&l, scale);
    (l.centre()[0] - half >= sheet[0]).then_some(l)
}

/// Half side of the box with the pop overshoot and the glow margin, px.
fn reach(l: &MarkLayout, scale: f32) -> f32 {
    0.5 * POP_ROOM * l.d_px + GLOW_MARGIN_PT * scale
}

fn hits(a: Rect4, b: Rect4) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Placement of the mark of one pane (FR-MARK-3): `None` when the band is below 12 pt or the
/// figure does not fit inside the sheet sideways or search is open in the pane. With a title strip the band is the strip plus
/// the padding unless the figure (with pop overshoot and glow margin) would touch an obstacle;
/// then it is the padding alone.
#[must_use]
pub fn layout(p: &PaneBand<'_>) -> Option<MarkLayout> {
    if p.search_open {
        return None;
    }
    let s = p.scale;
    let [x0, y0, x1, _] = p.sheet;
    if p.strip > 0.0 {
        let full = [x0, y0, x1, p.grid_y];
        if let Some(mut l) = place(full, p.sheet, s) {
            let c = l.centre();
            let h = reach(&l, s);
            let ext = [c[0] - h, c[1] - h, c[0] + h, c[1] + h];
            if !p.obstacles.iter().any(|o| hits(ext, *o)) {
                l.with_strip = true;
                return Some(l);
            }
        }
    }
    place([x0, y0 + p.strip, x1, p.grid_y], p.sheet, s)
}

/// The clip rectangle of the mark's pixels: its band inside the sheet, px.
#[must_use]
pub fn clip(l: &MarkLayout, sheet: Rect4) -> Rect4 {
    [
        l.band[0].max(sheet[0]),
        l.band[1].max(sheet[1]),
        l.band[2].min(sheet[2]),
        l.band[3].min(sheet[3]),
    ]
}

/// The scrollbar track of a pane (FR-MARK-3): 4 pt wide, 2 pt inside the sheet's right edge, the
/// grid's height only.
#[must_use]
pub fn scrollbar_track(sheet_x1: f32, grid_y: f32, grid_h: f32, scale: f32) -> Rect4 {
    let right = sheet_x1 - TRACK_INSET_PT * scale;
    [right - TRACK_W_PT * scale, grid_y, right, grid_y + grid_h]
}

// Superseded by Amendment 2 (D234..D241); removed in WP1c.
// ---- contrast (FR-MARK-5, D202) ---------------------------------------------------------

/// White or ink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    White,
    Ink,
}

/// The look of a mark, fixed for its life.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub mode: Mode,
    /// Stroke alpha (coverage maximum).
    pub alpha: f32,
    /// Glow strength (0 in ink mode).
    pub glow: f32,
    /// Linear RGB of the figure.
    pub colour: Rgb,
}

/// On-screen paper luminance for a floored `light x vignette` value `lv` (the model of
/// SPEC 3.3, as `InkLuma::yp` of the effective look, flicker frozen at 1.0).
#[must_use]
pub fn paper_luminance(luma: &crate::model::ink::InkLuma, lv: f32) -> f32 {
    luma.yp(lv)
}

/// Picks the mark's look (D202): daylight and Increase Contrast always ink (Increase Contrast at
/// alpha 1.0); otherwise the mode whose composite over the paper has the higher WCAG contrast
/// against `paper_y`. The composite of a colour of luminance `y` at alpha `a` is
/// `a * y + (1 - a) * paper_y`.
#[must_use]
pub fn choose(paper_y: f32, daylight: bool, increase_contrast: bool) -> Style {
    let ink = hex(INK_SRGB);
    let ink_style = |alpha| Style {
        mode: Mode::Ink,
        alpha,
        glow: 0.0,
        colour: ink,
    };
    if increase_contrast {
        return ink_style(1.0);
    }
    if daylight {
        return ink_style(INK_ALPHA);
    }
    let over = |y: f32, a: f32| a * y + (1.0 - a) * paper_y;
    let white = contrast(over(1.0, WHITE_ALPHA), paper_y);
    let dark = contrast(over(luminance(ink), INK_ALPHA), paper_y);
    if white >= dark {
        Style {
            mode: Mode::White,
            alpha: WHITE_ALPHA,
            glow: GLOW_G,
            colour: [1.0; 3],
        }
    } else {
        ink_style(INK_ALPHA)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_rule() {
        assert_eq!(size_pt(11.9), None);
        assert_eq!(size_pt(14.0), Some(10.0));
        assert_eq!(size_pt(42.0), Some(18.0));
        let d = size_pt(20.0).unwrap();
        assert!((d - 16.0 / 1.07).abs() < 1e-5);
    }
}
