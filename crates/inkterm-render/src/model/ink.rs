//! Ink-state decision with hysteresis (SPEC 3.5 "Ink in shadow") and the per-cell contrast
//! model of SPEC 3.11. The same code builds the one-byte-per-cell map that pass B samples and
//! drives the T-CONTRAST tests.

use super::color::{Rgb, contrast, luminance, mul};
use super::geometry::Geometry;
use super::lamp::{LampField, LightState};
use super::look::{EffectiveLook, emissive_for_y};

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
    /// Bottom-model dim-paper tint (SPEC 3.3.2): paper luminance per unit of `L` gains
    /// `tint * m`, `m = clamp(1 - L, 0, 1)`, from `R x (1 + 0.10 m)`, `B x (1 - 0.20 m)`.
    pub tint: f32,
    /// Night scheme (SPEC 2.1, D307): the paper responds to the light as `L^2`; the ink stays
    /// linear. The dim-paper tint is off.
    pub night: bool,
}

impl InkLuma {
    /// Luminances for the default foreground under the effective look.
    #[must_use]
    pub fn for_default_fg(eff: &EffectiveLook) -> Self {
        Self::for_ink(eff, eff.default_ink())
    }

    /// Luminances for an arbitrary ink colour.
    #[must_use]
    pub fn for_ink(eff: &EffectiveLook, ink: Rgb) -> Self {
        let lit_paper = mul(eff.theme.paper, eff.light_colour);
        Self {
            paper: luminance(lit_paper),
            ink: luminance(mul(ink, eff.light_colour)),
            glow: luminance(emissive_for_y(ink, eff.emissive_y)),
            tint: if eff.bottom && !eff.night {
                0.2126 * 0.10 * lit_paper[0] - 0.0722 * 0.20 * lit_paper[2]
            } else {
                0.0
            },
            night: eff.night,
        }
    }

    /// `Yp` for a `light * v` value (with the bottom model's dim-paper tint). Night: `L^2`.
    #[must_use]
    pub fn yp(&self, lv: f32) -> f32 {
        let response = if self.night { lv * lv } else { lv };
        (self.paper + self.tint * (1.0 - lv).clamp(0.0, 1.0)) * response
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

/// The decisions of [`best_state`] and [`next_state`] as `light * v` thresholds. `C_dark`
/// rises and `C_glow` falls with `light * v`, so each decision is one comparison per cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    /// Fresh decision: emissive below this.
    pub best: f32,
    /// A dark cell turns emissive below this (`C_glow > C_dark * factor`).
    pub to_emissive: f32,
    /// An emissive cell turns dark above this (`C_dark > C_glow * factor`).
    pub to_dark: f32,
}

impl Thresholds {
    /// Solves the three switch points by bisection on `0..=4` (well past any `light * v`).
    #[must_use]
    pub fn new(luma: &InkLuma, factor: f32) -> Self {
        // Smallest lv where `pred` is false, for `pred` true at 0 and monotone.
        let solve = |pred: &dyn Fn(f32) -> bool| {
            let (mut lo, mut hi) = (0.0f32, 4.0f32);
            if !pred(lo) {
                return 0.0;
            }
            if pred(hi) {
                return hi;
            }
            for _ in 0..40 {
                let mid = f32::midpoint(lo, hi);
                if pred(mid) { lo = mid } else { hi = mid }
            }
            hi
        };
        Self {
            best: solve(&|lv| {
                let (d, g) = luma.contrasts(lv);
                g > d
            }),
            to_emissive: solve(&|lv| {
                let (d, g) = luma.contrasts(lv);
                g > d * factor
            }),
            to_dark: solve(&|lv| {
                let (d, g) = luma.contrasts(lv);
                d <= g * factor
            }),
        }
    }

    /// Fresh (`current = None`) or hysteresis decision for one cell.
    #[must_use]
    pub fn decide(&self, lv: f32, current: Option<u8>, glow_allowed: bool) -> u8 {
        if !glow_allowed {
            return STATE_DARK;
        }
        let emissive = match current {
            None => lv < self.best,
            Some(STATE_EMISSIVE) => lv < self.to_dark,
            Some(_) => lv < self.to_emissive,
        };
        if emissive { STATE_EMISSIVE } else { STATE_DARK }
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
///
/// The state belongs to the cell's content: when the viewport scrolls, [`sync_lines`]
/// moves each row's states with its line, and rows showing a line that was not on screen
/// before start in the better state (SPEC 3.5 "a new or scrolled-in cell starts in the better
/// state").
///
/// [`sync_lines`]: InkStateMap::sync_lines
#[derive(Debug, Clone, PartialEq)]
pub struct InkStateMap {
    cols: u32,
    rows: u32,
    states: Vec<u8>,
    /// Per row: the next update makes a fresh decision.
    fresh: Vec<bool>,
    /// Per row: the line id shown there (`None` = unknown).
    lines: Vec<Option<u64>>,
    /// Vignette per cell centre for the geometry and strength in `vignette_key`.
    vignette: Vec<f32>,
    vignette_key: Option<(Geometry, u32, u32)>,
    /// Light per cell of the last update (reused allocation).
    scratch: Vec<f32>,
}

impl InkStateMap {
    /// Empty map; the first [`update`](Self::update) makes fresh decisions.
    #[must_use]
    pub fn new(cols: u32, rows: u32) -> Self {
        Self {
            cols,
            rows,
            states: vec![STATE_DARK; (cols * rows) as usize],
            fresh: vec![true; rows as usize],
            lines: vec![None; rows as usize],
            vignette: Vec::new(),
            vignette_key: None,
            scratch: Vec::new(),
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

    /// Resizes; on a change every cell makes a fresh decision (SPEC 3.5).
    pub fn resize(&mut self, cols: u32, rows: u32) {
        if cols != self.cols || rows != self.rows {
            *self = Self::new(cols, rows);
        }
    }

    /// Moves row states with their lines after a scroll. `lines[row]` is the line id now shown
    /// on viewport row `row`. A row whose line was shown before takes that row's states; any
    /// other row is marked for a fresh decision. Returns `true` when anything moved or was
    /// marked (the map then needs an [`update`](Self::update)).
    pub fn sync_lines(&mut self, lines: &[u64]) -> bool {
        let rows = self.rows as usize;
        let cols = self.cols as usize;
        if lines.len() != rows {
            return false;
        }
        if self.lines.iter().zip(lines).all(|(a, b)| *a == Some(*b)) {
            return false;
        }
        let old_states = self.states.clone();
        let old_fresh = self.fresh.clone();
        let mut changed = false;
        for (row, &id) in lines.iter().enumerate() {
            if self.lines[row] == Some(id) {
                continue;
            }
            changed = true;
            match self.lines.iter().position(|l| *l == Some(id)) {
                Some(src) => {
                    self.states[row * cols..(row + 1) * cols]
                        .copy_from_slice(&old_states[src * cols..(src + 1) * cols]);
                    self.fresh[row] = old_fresh[src];
                }
                None => self.fresh[row] = true,
            }
        }
        for (dst, &id) in self.lines.iter_mut().zip(lines) {
            *dst = Some(id);
        }
        changed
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
        let key = (*geo, field.vignette.to_bits(), field.vignette_r.to_bits());
        if self.vignette_key != Some(key) {
            self.vignette.clear();
            for row in 0..self.rows {
                for col in 0..self.cols {
                    self.vignette
                        .push(field.vignette(geo.cell_centre(col, row)));
                }
            }
            self.vignette_key = Some(key);
        }
        let th = Thresholds::new(&InkLuma::for_default_fg(eff), eff.hysteresis);
        let xs: Vec<f32> = (0..self.cols).map(|c| geo.cell_centre(c, 0)[0]).collect();
        let ys: Vec<f32> = (0..self.rows).map(|r| geo.cell_centre(0, r)[1]).collect();
        let mut lights = std::mem::take(&mut self.scratch);
        field.light_grid(light, &xs, &ys, &mut lights);
        let mut changed = false;
        for row in 0..self.rows {
            let fresh = self.fresh[row as usize];
            for col in 0..self.cols {
                let i = (row * self.cols + col) as usize;
                let lv = field.floored(lights[i] * self.vignette[i]);
                let old = self.states[i];
                let new = th.decide(lv, (!fresh).then_some(old), eff.glow);
                if new != old || fresh {
                    changed = true;
                }
                self.states[i] = new;
            }
            self.fresh[row as usize] = false;
        }
        self.scratch = lights;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::look::{Look, Scheme};

    #[test]
    fn night_paper_responds_as_l_squared_and_ink_stays_linear() {
        let eff = Look {
            scheme: Scheme::Night,
            ..Look::default()
        }
        .effective();
        let luma = InkLuma::for_default_fg(&eff);
        assert!(luma.night);
        assert!(
            luma.tint.abs() < f32::EPSILON,
            "dim-paper tint is off at night"
        );
        for lv in [0.2f32, 0.5, 1.0, 1.5] {
            let want = luma.paper * lv * lv;
            assert!((luma.yp(lv) - want).abs() < 1e-7, "L {lv}");
        }
        // Light ink on dark paper: the lit ink is brighter than the lit paper.
        assert!(luma.ink * 1.0 > luma.paper);
        // The paper scheme keeps the linear response.
        let paper = InkLuma::for_default_fg(
            &Look {
                plain: true,
                ..Look::default()
            }
            .effective(),
        );
        assert!(!paper.night);
        assert!((paper.yp(0.5) - paper.paper * 0.5).abs() < 1e-7);
    }

    #[test]
    fn switch_point_matches_spec() {
        // SPEC 3.5 (fan model, warmth lamp colour): fresh switch point at light*v about
        // 0.23, contrast about 3.3:1.
        let mut look = Look::default();
        look.lamp.model = crate::model::look::LampModel::Fan;
        let eff = look.effective();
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

    #[test]
    fn thresholds_agree_with_the_contrast_decisions() {
        for look in [
            Look::default(),
            Look::preset(crate::model::look::Preset::Ref),
        ] {
            let eff = look.effective();
            let luma = InkLuma::for_default_fg(&eff);
            let th = Thresholds::new(&luma, 1.10);
            let mut lv = 0.0;
            while lv < 2.0 {
                // Away from the switch points by more than float noise.
                let near = [th.best, th.to_emissive, th.to_dark]
                    .iter()
                    .any(|t| (lv - t).abs() < 1e-4);
                if !near {
                    assert_eq!(
                        th.decide(lv, None, true),
                        best_state(&luma, lv, true),
                        "{lv}"
                    );
                    for cur in [STATE_DARK, STATE_EMISSIVE] {
                        assert_eq!(
                            th.decide(lv, Some(cur), true),
                            next_state(&luma, lv, cur, 1.10, true),
                            "{lv} {cur}"
                        );
                    }
                }
                lv += 0.0007;
            }
        }
    }

    #[test]
    fn states_follow_their_lines_on_scroll() {
        let mut m = InkStateMap::new(2, 3);
        assert!(m.sync_lines(&[10, 11, 12]));
        m.states = vec![1, 2, 3, 4, 5, 6];
        m.fresh = vec![false; 3];
        // Scroll by one: line 11 moves to row 0, line 13 is new.
        assert!(m.sync_lines(&[11, 12, 13]));
        assert_eq!(&m.states[..4], &[3, 4, 5, 6]);
        assert_eq!(m.fresh, vec![false, false, true]);
        assert!(!m.sync_lines(&[11, 12, 13]));
    }
}
