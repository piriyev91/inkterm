//! T-CONTRAST gate evaluation (SPEC 3.11): per cell, from the model, for the default
//! foreground. Flicker is frozen at 1.0 and dimming is excluded by construction (the model
//! never sees either).

use super::geometry::Geometry;
use super::ink::{InkLuma, InkStateMap, STATE_EMISSIVE};
use super::lamp::{LampField, LightState};
use super::look::{EffectiveLook, GateSet, InkStyle, NIGHT_RELAXED_GATES, RELAXED_GATES};

/// Minimum contrasts found per region, and the thresholds they are held to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateReport {
    /// G1 (density 1.0) minimum inside the fan within `d <= 0.5`; `None` if no such cell.
    pub g1_fan: Option<f32>,
    /// G1 minimum everywhere else.
    pub g1_else: Option<f32>,
    /// G2 (style minimum density) minimum inside the fan.
    pub g2_fan: Option<f32>,
    /// G2 minimum everywhere else.
    pub g2_else: Option<f32>,
    /// Thresholds `[g1_fan, g1_else, g2_fan, g2_else]`.
    pub thresholds: [f32; 4],
    /// Cells evaluated.
    pub cells: u32,
    /// Cells in emissive state.
    pub emissive_cells: u32,
}

impl GateReport {
    /// True when every region meets its threshold.
    #[must_use]
    pub fn pass(&self) -> bool {
        let vals = [self.g1_fan, self.g1_else, self.g2_fan, self.g2_else];
        vals.iter()
            .zip(self.thresholds)
            .all(|(v, t)| v.is_none_or(|v| v >= t))
    }

    /// Merges two reports (minimum per region).
    #[must_use]
    pub fn merge(self, o: Self) -> Self {
        fn m(a: Option<f32>, b: Option<f32>) -> Option<f32> {
            match (a, b) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, None) => a,
                (None, b) => b,
            }
        }
        Self {
            g1_fan: m(self.g1_fan, o.g1_fan),
            g1_else: m(self.g1_else, o.g1_else),
            g2_fan: m(self.g2_fan, o.g2_fan),
            g2_else: m(self.g2_else, o.g2_else),
            thresholds: self.thresholds,
            cells: self.cells + o.cells,
            emissive_cells: self.emissive_cells + o.emissive_cells,
        }
    }
}

/// Gate thresholds `[g1_fan, g1_else, g2_fan, g2_else]` of the SPEC 3.11 table.
#[must_use]
pub fn thresholds(eff: &EffectiveLook, style: InkStyle) -> [f32; 4] {
    // The lamp-theme column applies while the fan model shapes the light; daylight, plain
    // mode (lamp off) and the bottom model (one gate everywhere, SPEC 3.11 "Bottom lamp
    // gates") use the "everywhere" column.
    let worn = style == InkStyle::Worn;
    match eff.gates {
        GateSet::Strict => {
            return if worn {
                [7.0, 7.0, 3.0, 3.0]
            } else {
                [7.0, 7.0, 4.5, 4.5]
            };
        }
        GateSet::Midway => {
            return if worn {
                [4.5, 4.5, 2.0, 2.0]
            } else {
                [4.5, 4.5, 3.0, 3.0]
            };
        }
        GateSet::Relaxed => {
            let (g1, g2, g2w) = RELAXED_GATES;
            let g2 = if worn { g2w } else { g2 };
            return [g1, g1, g2, g2];
        }
        GateSet::NightRelaxed => {
            let (g1, g2, g2w) = NIGHT_RELAXED_GATES;
            let g2 = if worn { g2w } else { g2 };
            return [g1, g1, g2, g2];
        }
        GateSet::Table => {}
    }
    let lamp_column = eff.lamp_on && eff.glow && !eff.bottom;
    match (lamp_column, worn) {
        (true, false) => [7.0, 3.0, 4.5, 2.5],
        (true, true) => [7.0, 3.0, 3.0, 2.0],
        (false, false) => [7.0, 7.0, 4.5, 4.5],
        (false, true) => [7.0, 7.0, 3.0, 3.0],
    }
}

/// Evaluates the gates for the current map. `pose` region classification uses pose `a`
/// (the gates are defined for a settled, non-reading lamp).
#[must_use]
pub fn evaluate(
    geo: &Geometry,
    eff: &EffectiveLook,
    field: &LampField,
    light: &LightState,
    map: &InkStateMap,
) -> GateReport {
    let style = eff.style;
    let luma = InkLuma::for_default_fg(eff);
    // `ink.darkness` scales the ink alpha (capped at full density).
    let density_min = (style.params().density_min * eff.darkness).min(1.0);
    let fan_limit = field.half_angle - field.edge;
    let mut r = GateReport {
        g1_fan: None,
        g1_else: None,
        g2_fan: None,
        g2_else: None,
        thresholds: thresholds(eff, style),
        cells: 0,
        emissive_cells: 0,
    };
    let lamp_column = eff.lamp_on && eff.glow && !eff.bottom;
    for row in 0..geo.rows {
        for col in 0..geo.cols {
            let p = geo.cell_centre(col, row);
            let lv = field.light_v(light, p);
            let emissive = map.get(col, row) == STATE_EMISSIVE;
            let g1 = luma.contrast_at(lv, emissive, 1.0);
            let g2 = luma.contrast_at(lv, emissive, density_min);
            let in_fan = lamp_column
                && !light.a.reading
                && LampField::theta(&light.a, p) <= fan_limit
                && field.d(&light.a, p) <= 0.5;
            let (s1, s2) = if in_fan {
                (&mut r.g1_fan, &mut r.g2_fan)
            } else {
                (&mut r.g1_else, &mut r.g2_else)
            };
            *s1 = Some(s1.map_or(g1, |v: f32| v.min(g1)));
            *s2 = Some(s2.map_or(g2, |v: f32| v.min(g2)));
            r.cells += 1;
            r.emissive_cells += u32::from(emissive);
        }
    }
    r
}
