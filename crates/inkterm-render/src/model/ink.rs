//! Ink-state decision with hysteresis (SPEC 3.5 "Ink in shadow") and the per-cell contrast
//! model of SPEC 3.11. The same code builds the one-byte-per-cell map that pass B samples and
//! drives the T-CONTRAST tests.

use super::color::{Rgb, contrast, hex, luminance, mul};
use super::geometry::Geometry;
use super::lamp::{LampField, LightState};
use super::look::{EffectiveLook, INK_BLACK, emissive_for};

/// Byte value of a cell drawn with dark (lit) ink.
pub const STATE_DARK: u8 = 0;
/// Byte value of a cell drawn with emissive ink.
pub const STATE_EMISSIVE: u8 = 255;

/// Luminances that do not depend on the cell position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkLuma {
    /// `Y(paper * light_colour)`: paper luminance per unit of `light * v`.
    pub paper: f32,
    /// `Y(ink * light_colour)`: dark ink luminance per unit of `light * v`.
    pub ink: f32,
    /// Emissive ink luminance (not lit).
    pub glow: f32,
}

impl InkLuma {
    /// Luminances for the default foreground under the effective look.
    #[must_use]
    pub fn for_default_fg(eff: &EffectiveLook) -> Self {
        Self::for_ink(eff, hex(INK_BLACK))
    }

    /// Luminances for an arbitrary ink colour.
    #[must_use]
    pub fn for_ink(eff: &EffectiveLook, ink: Rgb) -> Self {
        Self {
            paper: luminance(mul(eff.theme.paper, eff.light_colour)),
            ink: luminance(mul(ink, eff.light_colour)),
            glow: luminance(emissive_for(ink)),
        }
    }

    /// `Yp` for a `light * v` value.
    #[must_use]
    pub fn yp(&self, lv: f32) -> f32 {
        self.paper * lv
    }

    /// `C_dark` and `C_glow` at density 1.0 (SPEC 3.5).
    #[must_use]
    pub fn contrasts(&self, lv: f32) -> (f32, f32) {
        let yp = self.yp(lv);
        let c_dark = (yp + 0.05) / (self.ink * lv + 0.05);
        let c_glow = (self.glow + 0.05) / (yp + 0.05);
        (c_dark, c_glow)
    }

    /// Contrast of a glyph pixel at `density` against the paper, for a given state.
    /// Glyph pixel luminance is `(1 - a) * Yp + a * Y_ink` (SPEC 3.5).
    #[must_use]
    pub fn contrast_at(&self, lv: f32, emissive: bool, density: f32) -> f32 {
        let yp = self.yp(lv);
        let y_ink = if emissive { self.glow } else { self.ink * lv };
        let y_px = (1.0 - density) * yp + density * y_ink;
        contrast(yp, y_px)
    }
}

/// Better state for a fresh decision.
#[must_use]
pub fn best_state(luma: &InkLuma, lv: f32, glow_allowed: bool) -> u8 {
    if !glow_allowed {
        return STATE_DARK;
    }
    let (d, g) = luma.contrasts(lv);
    if g > d { STATE_EMISSIVE } else { STATE_DARK }
}

/// Hysteresis decision: keep `current` unless the other state's contrast exceeds the current
/// one by more than `factor`.
#[must_use]
pub fn next_state(luma: &InkLuma, lv: f32, current: u8, factor: f32, glow_allowed: bool) -> u8 {
    if !glow_allowed {
        return STATE_DARK;
    }
    let (d, g) = luma.contrasts(lv);
    match current {
        STATE_EMISSIVE if d > g * factor => STATE_DARK,
        STATE_EMISSIVE => STATE_EMISSIVE,
        _ if g > d * factor => STATE_EMISSIVE,
        _ => STATE_DARK,
    }
}

/// The per-pane ink-state map: one byte per cell, uploaded as an `R8Unorm` texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InkStateMap {
    cols: u32,
    rows: u32,
    states: Vec<u8>,
    fresh: bool,
}

impl InkStateMap {
    /// Empty map; the first [`update`](Self::update) makes fresh decisions.
    #[must_use]
    pub fn new(cols: u32, rows: u32) -> Self {
        Self {
            cols,
            rows,
            states: vec![STATE_DARK; (cols * rows) as usize],
            fresh: true,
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

    /// Raw bytes, row-major.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.states
    }

    /// State of one cell.
    #[must_use]
    pub fn get(&self, col: u32, row: u32) -> u8 {
        self.states
            .get((row * self.cols + col) as usize)
            .copied()
            .unwrap_or(STATE_DARK)
    }

    /// Resizes; new or re-laid-out cells start in the better state (SPEC 3.5). The prototype
    /// has no scrollback, so a resize simply makes fresh decisions for every cell.
    pub fn resize(&mut self, cols: u32, rows: u32) {
        if cols != self.cols || rows != self.rows {
            *self = Self::new(cols, rows);
        }
    }

    /// Re-evaluates every cell for the current (unflickered, undimmed) light.
    /// Returns true when any byte changed.
    pub fn update(
        &mut self,
        geo: &Geometry,
        eff: &EffectiveLook,
        field: &LampField,
        light: &LightState,
    ) -> bool {
        self.resize(geo.cols, geo.rows);
        let luma = InkLuma::for_default_fg(eff);
        let mut changed = false;
        for row in 0..self.rows {
            for col in 0..self.cols {
                let p = geo.cell_centre(col, row);
                let lv = field.light_v(light, p);
                let i = (row * self.cols + col) as usize;
                let old = self.states[i];
                let new = if self.fresh {
                    best_state(&luma, lv, eff.glow)
                } else {
                    next_state(&luma, lv, old, eff.hysteresis, eff.glow)
                };
                if new != old || self.fresh {
                    changed = true;
                }
                self.states[i] = new;
            }
        }
        self.fresh = false;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::look::Look;

    #[test]
    fn switch_point_matches_spec() {
        // SPEC 3.5: fresh switch point at light*v about 0.23, contrast about 3.3:1.
        let eff = Look::default().effective();
        let luma = InkLuma::for_default_fg(&eff);
        let mut lv = 0.05;
        while best_state(&luma, lv, true) == STATE_EMISSIVE {
            lv += 0.0005;
        }
        let (d, _) = luma.contrasts(lv);
        assert!((lv - 0.23).abs() < 0.02, "switch at {lv}");
        assert!((d - 3.3).abs() < 0.15, "contrast {d}");
    }

    #[test]
    fn hysteresis_keeps_state_inside_band() {
        let eff = Look::default().effective();
        let luma = InkLuma::for_default_fg(&eff);
        // Exactly at the switch point both states are kept.
        let mut lv = 0.05;
        while best_state(&luma, lv, true) == STATE_EMISSIVE {
            lv += 0.0005;
        }
        assert_eq!(next_state(&luma, lv, STATE_DARK, 1.10, true), STATE_DARK);
        assert_eq!(
            next_state(&luma, lv, STATE_EMISSIVE, 1.10, true),
            STATE_EMISSIVE
        );
        // Far away, both flip to the better one.
        assert_eq!(
            next_state(&luma, 1.0, STATE_EMISSIVE, 1.10, true),
            STATE_DARK
        );
        assert_eq!(
            next_state(&luma, 0.05, STATE_DARK, 1.10, true),
            STATE_EMISSIVE
        );
    }
}
