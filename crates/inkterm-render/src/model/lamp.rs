//! The lamp light field of SPEC 3.3, evaluated on the CPU. `shaders/lamp_common.wgsl` contains
//! the same formula (`lamp_light`); `tests/model_vs_render.rs` checks that both agree.
//!
//! All lengths are device pixels; the formula is scale invariant, so lengths given in points
//! by the spec are multiplied by [`Geometry::scale`] once, in [`LampField::new`].

use super::geometry::Geometry;
use super::look::{
    BOTTOM_HEIGHT_FRAC, BOTTOM_READING_HEIGHT_SCALE, BOTTOM_VIGNETTE_R, EffectiveLook, LampModel,
};

/// Reading-mode radius multiplier (SPEC 3.3).
pub const READING_RADIUS_SCALE: f32 = 2.5;
/// Carry grabs longer than this fraction of the window diagonal crossfade (SPEC 3.3 Carry);
/// cursor moves do not use it (D245).
pub const CROSSFADE_JUMP: f32 = 0.40;
/// Crossfade duration for far jumps and grabs in seconds.
pub const CROSSFADE_S: f32 = 0.150;
/// Ease duration when entering or leaving reading mode in seconds.
pub const READING_EASE_S: f32 = 0.200;
/// Crossfade that replaces the follow motion under "Reduce motion" (SPEC 3.11), seconds.
pub const REDUCED_MOTION_FADE_S: f32 = 0.100;
/// The follower counts as settled within this distance of its target (px); then it snaps to
/// the target and no further frames are rendered for the lamp. 0.3 px of a lamp hundreds of
/// pixels wide is invisible; a tighter value only adds frames nobody sees.
pub const SETTLE_PX: f32 = 0.3;
/// ... and below this speed (px/s).
pub const SETTLE_SPEED: f32 = 3.0;

/// Where one lamp configuration sits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LampPose {
    /// Lamp origin `o` (px).
    pub origin: [f32; 2],
    /// Centre y of the cursor row (px), for the band term (fan model only).
    pub row_centre_y: f32,
    /// Reading mode: wide round light (fan: `shape = 1`, radii x 2.5; bottom model: `E` with
    /// the height x 2.5).
    pub reading: bool,
}

impl LampPose {
    /// Pose for a cursor cell. Fan model: origin = bottom-centre of the cell + `drop` cell
    /// heights. Bottom model (SPEC 3.3.2): the fixture in the bottom padding under the cell
    /// centre, `x` clamped so the fixture stays inside the padding.
    #[must_use]
    pub fn for_cursor(geo: &Geometry, eff: &EffectiveLook, col: f32, row: f32) -> Self {
        let x = geo.grid_x + (col + 0.5) * geo.cell_w;
        let bottom = geo.grid_y + (row + 1.0) * geo.cell_h;
        let row_centre_y = bottom - 0.5 * geo.cell_h;
        if eff.lamp.model == LampModel::Bottom {
            return Self {
                origin: [Self::fixture_x(geo, x), geo.fixture_y()],
                row_centre_y,
                reading: false,
            };
        }
        Self {
            origin: [x, bottom + eff.lamp.drop * geo.cell_h],
            row_centre_y,
            reading: false,
        }
    }

    /// Bottom model: the fixture `x` for a target `x`, clamped inside the sheet padding.
    #[must_use]
    pub fn fixture_x(geo: &Geometry, x: f32) -> f32 {
        let lo = geo.sheet.x0 + geo.pad + geo.fixture_w() * 0.5;
        let hi = (geo.sheet.x1 - geo.pad - geo.fixture_w() * 0.5).max(lo);
        x.clamp(lo, hi)
    }

    /// Carried lamp at pointer `m` (SPEC 3.3 Carry). Fan: `m` is the bottom-centre of a
    /// virtual cursor cell. Bottom model: the fixture sits 1.5 cell heights below the pointer,
    /// clamped to the window, and the cursor-row band is off.
    #[must_use]
    pub fn carried(geo: &Geometry, eff: &EffectiveLook, m: [f32; 2]) -> Self {
        if eff.lamp.model == LampModel::Bottom {
            return Self {
                origin: [
                    m[0].clamp(0.0, geo.window_w as f32),
                    (m[1] + 1.5 * geo.cell_h).clamp(0.0, geo.window_h as f32),
                ],
                // Far away: the band term is 0.
                row_centre_y: -1.0e6,
                reading: false,
            };
        }
        Self {
            origin: [m[0], m[1] + eff.lamp.drop * geo.cell_h],
            row_centre_y: m[1] - 0.5 * geo.cell_h,
            reading: false,
        }
    }

    /// Reading pose of the active model: fan centred on the sheet; bottom model from the
    /// fixture at the horizontal centre of the bottom padding (SPEC 3.3.2).
    #[must_use]
    pub fn reading_for(geo: &Geometry, eff: &EffectiveLook) -> Self {
        if eff.lamp.model == LampModel::Bottom {
            let c = geo.sheet.centre();
            return Self {
                origin: [c[0], geo.fixture_y()],
                row_centre_y: c[1],
                reading: true,
            };
        }
        Self::reading(geo)
    }

    /// Reading pose: centred on the sheet.
    #[must_use]
    pub fn reading(geo: &Geometry) -> Self {
        let c = geo.sheet.centre();
        Self {
            origin: c,
            row_centre_y: c[1],
            reading: true,
        }
    }
}

/// The light state of a frame: one pose, or a crossfade between two.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightState {
    /// First pose.
    pub a: LampPose,
    /// Second pose.
    pub b: LampPose,
    /// 0 = only `a`, 1 = only `b`.
    pub mix: f32,
}

impl LightState {
    /// The pose the light mostly shows (`a` below half way through a crossfade, else `b`).
    #[must_use]
    pub fn dominant(&self) -> LampPose {
        if self.mix < 0.5 { self.a } else { self.b }
    }

    /// A single pose.
    #[must_use]
    pub fn single(pose: LampPose) -> Self {
        Self {
            a: pose,
            b: pose,
            mix: 0.0,
        }
    }
}

/// Half angle of the lamp game's beam (degrees, bottom model).
pub const GAME_HALF_ANGLE_DEG: f32 = 9.0;
/// Penumbra half-width of the lamp game's beam (degrees).
pub const GAME_EDGE_DEG: f32 = 3.0;

/// A beam over the bottom cone ([`LampField::with_beam`]): the lamp game's gun or the lamp
/// that points to a waiting session. Angles in radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beam {
    /// 0 = the lamp's own cone, 1 = the beam's.
    pub mix: f32,
    /// Half angle of the beam; it never widens the lamp's own cone.
    pub half_angle: f32,
    /// Penumbra half-width; `None` = the lamp's own.
    pub edge: Option<f32>,
    /// 0 = the lamp's own tilt, 1 = [`tilt`](Self::tilt).
    pub turn: f32,
    /// Aim of the beam from up, positive to the right.
    pub tilt: f32,
    /// Turn of the drawn fixture, positive clockwise.
    pub fixture: f32,
}

impl Beam {
    /// The lamp game's narrow beam: `mix` narrows and turns it together.
    #[must_use]
    pub fn game(mix: f32, tilt: f32) -> Self {
        Self {
            mix,
            half_angle: GAME_HALF_ANGLE_DEG.to_radians(),
            edge: Some(GAME_EDGE_DEG.to_radians()),
            turn: mix,
            tilt,
            fixture: 0.0,
        }
    }
}

/// Precomputed lamp constants for one frame (px units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LampField {
    /// Light active; when false `light = 1`.
    pub on: bool,
    /// `ambient`.
    pub ambient: f32,
    /// `brightness` (flicker excluded: the model never sees flicker).
    pub brightness: f32,
    /// Multiplier of the lamp term `brightness * f` (1.0; an unfocused pane's
    /// `lamp.unfocused_dim`). Ambient is never scaled.
    pub lamp_dim: f32,
    /// `rx` in px (fan model).
    pub rx: f32,
    /// `ry` in px (fan model).
    pub ry: f32,
    /// Source height `h` of the bottom model in px (`BOTTOM_HEIGHT_FRAC * rx`; coverage
    /// drives it).
    pub height: f32,
    /// Cone / fan half angle (radians).
    pub half_angle: f32,
    /// Penumbra half-width / fan edge (radians).
    pub edge: f32,
    /// Core radius in px (fan model).
    pub core: f32,
    /// Band half-height in px (fan model).
    pub band: f32,
    /// `spill`.
    pub spill: f32,
    /// `below_ratio` (fan model).
    pub below_ratio: f32,
    /// `tail` (fan model).
    pub tail: f32,
    /// Soft lamp (D55, fan model): smooth union of the shape terms and a smooth change of reach.
    pub soft: bool,
    /// Half-width of the soft change of reach (px, fan model).
    pub soft_band: f32,
    /// Bottom model (SPEC 3.3.2): the physical cone instead of the fan.
    pub bottom: bool,
    /// Tilt of the beam axis from "up", radians (bottom model; positive = to the right).
    pub tilt: f32,
    /// `sin` / `cos` of [`tilt`](Self::tilt).
    pub tilt_sc: [f32; 2],
    /// `cos(half_angle - edge)` (2 = the cone has no fully lit part) and
    /// `cos(half_angle + edge)` (-2 = never fully dark): the cone is exactly 1 / 0 beyond them
    /// (precomputed for the per-cell map).
    pub cos_lo: f32,
    /// See [`cos_lo`](Self::cos_lo).
    pub cos_hi: f32,
    /// Vignette strength.
    pub vignette: f32,
    /// Vignette radius factor (bottom model 0.77, fan 1.0).
    pub vignette_r: f32,
    /// Soft light floor on sheets (0 = none).
    pub floor: f32,
    /// Window centre (px).
    pub centre: [f32; 2],
    /// Window half size (px), vignette normalisation.
    pub half: [f32; 2],
}

/// Per-column parts of the fan field for one pose (see [`LampField::light_grid`]).
struct ColumnTerms {
    wx: Vec<f32>,
    ux2: Vec<f32>,
    gx: Vec<f32>,
}

/// Gaussian terms with `q^2` beyond this are taken as 0 (`exp(-16)` is about 1e-7).
const GAUSS_CUTOFF: f32 = 16.0;

/// Share of the sheet width the bottom cone aims to reach at the top edge from a lamp at the
/// far side of a wide sheet (see [`wide_sheet_half_angle`]).
pub const WIDE_REACH_FRAC: f32 = 0.7;
/// Aspect ratio (width / height) up to which windows keep the configured cone.
pub const WIDE_FROM_ASPECT: f32 = 2.0;
/// Largest half angle the wide-sheet widening gives (degrees).
pub const WIDE_MAX_HALF_ANGLE: f32 = 85.0;

/// Half angle of the bottom cone for a window of `w` x `h` px: the configured angle, plus the
/// extra angle a wide, short sheet needs (the hotkey window is 3.5:1) for the cone to keep
/// reaching [`WIDE_REACH_FRAC`] of the width at the top edge from a lamp near a side. The
/// extra is `atan(0.7 a) - atan(0.7 a0)` for aspect `a` beyond `a0` =
/// [`WIDE_FROM_ASPECT`]; windows up to 2:1 (ordinary ones are about 1.5:1) are unchanged
/// whatever the configured angle, and the angle never shrinks.
#[must_use]
pub fn wide_sheet_half_angle(configured_deg: f32, w: f32, h: f32) -> f32 {
    if w <= 0.0 || h <= 0.0 || w / h <= WIDE_FROM_ASPECT {
        return configured_deg;
    }
    let reach = |a: f32| (WIDE_REACH_FRAC * a).atan().to_degrees();
    let extra = reach(w / h) - reach(WIDE_FROM_ASPECT);
    (configured_deg + extra)
        .min(WIDE_MAX_HALF_ANGLE)
        .max(configured_deg)
}

/// GLSL-style smoothstep.
#[must_use]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Illuminance `E = (1 + r^2 / h^2)^(-3/2)` of a point source at height `h` over the surface
/// (`cos(incidence) / dist^2`, `E(0) = 1`), `r2 = r^2`.
#[must_use]
pub fn illuminance(r2: f32, h: f32) -> f32 {
    let q = 1.0 + r2 / (h * h);
    1.0 / (q * q.sqrt())
}

impl LampField {
    /// Builds the field constants for a geometry and look.
    #[must_use]
    pub fn new(geo: &Geometry, eff: &EffectiveLook) -> Self {
        let l = &eff.lamp;
        let rx = l.rx_pt() * geo.scale;
        let bottom = l.model == LampModel::Bottom;
        let (half_angle, edge, band) = l.cone();
        let half_angle = if bottom {
            wide_sheet_half_angle(half_angle, geo.window_w as f32, geo.window_h as f32)
        } else {
            half_angle
        };
        let tilt = l.tilt_deg().to_radians();
        let (lo, hi) = (half_angle - edge, half_angle + edge);
        Self {
            on: eff.lamp_on,
            ambient: l.ambient,
            brightness: l.brightness,
            lamp_dim: 1.0,
            rx,
            ry: 0.8 * rx,
            height: BOTTOM_HEIGHT_FRAC * rx,
            half_angle: half_angle.to_radians(),
            edge: edge.to_radians(),
            core: l.core_radius * geo.cell_h,
            band: band * geo.cell_h,
            spill: l.spill,
            below_ratio: l.below_ratio,
            tail: l.tail,
            soft: l.soft,
            soft_band: crate::model::look::SOFT_REACH_CELLS * geo.cell_h,
            bottom,
            tilt,
            tilt_sc: [tilt.sin(), tilt.cos()],
            cos_lo: if lo > 0.0 { lo.to_radians().cos() } else { 2.0 },
            cos_hi: if hi < 180.0 {
                hi.to_radians().cos()
            } else {
                -2.0
            },
            vignette: eff.vignette,
            vignette_r: if bottom { BOTTOM_VIGNETTE_R } else { 1.0 },
            floor: eff.floor,
            centre: geo.window_centre(),
            half: [geo.window_w as f32 * 0.5, geo.window_h as f32 * 0.5],
        }
    }

    /// The field with a beam (`docs/specs/lamp-game.md`, `docs/specs/lamp-points.md`): the bottom
    /// cone narrowed to `beam.half_angle` by `beam.mix` and turned to `beam.tilt` by
    /// `beam.turn` (0 = the lamp's own). The fan model has no beam and is returned unchanged.
    #[must_use]
    pub fn with_beam(mut self, beam: Beam) -> Self {
        if !self.bottom {
            return self;
        }
        let k = beam.mix.clamp(0.0, 1.0);
        let lerp = |a: f32, b: f32| a + (b - a) * k;
        self.half_angle = lerp(self.half_angle, beam.half_angle.min(self.half_angle));
        self.edge = lerp(self.edge, beam.edge.unwrap_or(self.edge));
        self.tilt += (beam.tilt - self.tilt) * beam.turn.clamp(0.0, 1.0);
        self.tilt_sc = [self.tilt.sin(), self.tilt.cos()];
        let (lo, hi) = (self.half_angle - self.edge, self.half_angle + self.edge);
        self.cos_lo = if lo > 0.0 { lo.cos() } else { 2.0 };
        self.cos_hi = if hi < std::f32::consts::PI {
            hi.cos()
        } else {
            -2.0
        };
        self
    }

    /// The same field for an unfocused pane: the lamp term is multiplied by `dim`
    /// (`lamp.unfocused_dim`, SPEC 3.3), the ambient light is not.
    #[must_use]
    pub fn with_lamp_dim(mut self, dim: f32) -> Self {
        self.lamp_dim = dim;
        self
    }

    /// Normalised radial distance `d` of the fan model (SPEC 3.3) for a pose (non-reading).
    #[must_use]
    pub fn d(&self, pose: &LampPose, p: [f32; 2]) -> f32 {
        let w = [p[0] - pose.origin[0], p[1] - pose.origin[1]];
        let ry = self.reach(w[1], self.ry, self.ry * self.below_ratio);
        let u = [w[0] / self.rx, w[1] / ry];
        (u[0] * u[0] + u[1] * u[1]).sqrt()
    }

    /// Angle `theta` between `w` and up, radians in `0..=pi`.
    #[must_use]
    pub fn theta(pose: &LampPose, p: [f32; 2]) -> f32 {
        let w = [p[0] - pose.origin[0], p[1] - pose.origin[1]];
        // atan2(|w.x|, -w.y): 0 straight up, pi straight down.
        w[0].abs().atan2(-w[1])
    }

    /// `f` for one pose: the bottom cone (SPEC 3.3.2) or the fan (SPEC 3.3).
    ///
    /// Evaluated for every cell on every lamp frame (ink-state map), so the terms skip their
    /// transcendental functions where the result is fixed: the cone / fan is exactly 1 or 0
    /// outside its soft edge, and the core and band Gaussians are below `exp(-16)` (1e-7)
    /// beyond four radii, where they are taken as 0.
    #[must_use]
    pub fn f(&self, pose: &LampPose, p: [f32; 2]) -> f32 {
        let w = [p[0] - pose.origin[0], p[1] - pose.origin[1]];
        if self.bottom {
            return self.bottom_f(pose.reading, w);
        }
        let (shape, rx, ry_up, ry_down) = if pose.reading {
            let rx = self.rx * READING_RADIUS_SCALE;
            let ry = self.ry * READING_RADIUS_SCALE;
            (1.0, rx, ry, ry)
        } else {
            let len2 = w[0] * w[0] + w[1] * w[1];
            let cone = self.cone(w, len2);
            let core = if self.core > 0.0 && (cone < 1.0 || self.soft) {
                let q2 = len2 / (self.core * self.core);
                if q2 < GAUSS_CUTOFF { (-q2).exp() } else { 0.0 }
            } else {
                0.0
            };
            let band = if self.band > 0.0 && (cone < 1.0 || self.soft) {
                let q = (p[1] - pose.row_centre_y) / self.band;
                let q2 = q * q;
                if q2 < GAUSS_CUTOFF { (-q2).exp() } else { 0.0 }
            } else {
                0.0
            };
            (
                self.combine(cone, core, band),
                self.rx,
                self.ry,
                self.ry * self.below_ratio,
            )
        };
        let u = [w[0] / rx, w[1] / self.reach(w[1], ry_up, ry_down)];
        let d2 = u[0] * u[0] + u[1] * u[1];
        let gauss = (-2.0 * d2).exp();
        let rational = 1.0 / (1.0 + 4.0 * d2);
        let radial = gauss + (rational - gauss) * self.tail;
        radial * (self.spill + (1.0 - self.spill) * shape)
    }

    /// The bottom model for the offset `w` from the fixture (SPEC 3.3.2):
    /// `E * (spill + (1 - spill) * cone * P)` with `E` the illuminance of a source at height
    /// `h`, `cone` the angular edge (fixed penumbra angle, so the linear width grows with the
    /// distance) and `P = cos^2(phi / 2)` the mild beam profile. Reading mode (lamp lifted
    /// overhead): `E` alone with `2.5 h`, a round pool.
    fn bottom_f(&self, reading: bool, w: [f32; 2]) -> f32 {
        let r2 = w[0] * w[0] + w[1] * w[1];
        if reading {
            return illuminance(r2, self.height * BOTTOM_READING_HEIGHT_SCALE);
        }
        let e = illuminance(r2, self.height);
        // cos(phi) between `w` and the beam axis (sin tilt, -cos tilt); phi = 0 at the fixture.
        let [s, c] = self.tilt_sc;
        let cos_p = if r2 > 1e-12 {
            ((w[0] * s - w[1] * c) / r2.sqrt()).clamp(-1.0, 1.0)
        } else {
            1.0
        };
        let cone = if cos_p >= self.cos_lo {
            1.0
        } else if cos_p <= self.cos_hi {
            0.0
        } else {
            1.0 - smoothstep(
                self.half_angle - self.edge,
                self.half_angle + self.edge,
                cos_p.acos(),
            )
        };
        // pow(cos(phi / 2), 2) = (1 + cos phi) / 2.
        let profile = f32::midpoint(1.0, cos_p);
        e * (self.spill + (1.0 - self.spill) * cone * profile)
    }

    /// `f` for every point of one pixel row (`y`, `xs`), added to `out` with weight `k`.
    /// Same values as [`f`](Self::f) (to float rounding). Fan model: the separable parts are
    /// hoisted (the Gaussian falloff is `exp(-2 ux^2) * exp(-2 uy^2)` with the `x` factor
    /// computed once per column set and the `y` factor and the band once per row).
    fn f_row_add(&self, pose: &LampPose, cols: &ColumnTerms, y: f32, k: f32, out: &mut [f32]) {
        let wy = y - pose.origin[1];
        if self.bottom {
            for (wx, o) in cols.wx.iter().zip(out.iter_mut()) {
                *o += k * self.bottom_f(pose.reading, [*wx, wy]);
            }
            return;
        }
        let ry = if pose.reading {
            self.ry * READING_RADIUS_SCALE
        } else {
            self.reach(wy, self.ry, self.ry * self.below_ratio)
        };
        let uy = wy / ry;
        let uy2 = uy * uy;
        let gy = (-2.0 * uy2).exp();
        let band = if !pose.reading && self.band > 0.0 {
            let q = (y - pose.row_centre_y) / self.band;
            let q2 = q * q;
            if q2 < GAUSS_CUTOFF { (-q2).exp() } else { 0.0 }
        } else {
            0.0
        };
        let wy2 = wy * wy;
        for (((wx, ux2), gx), o) in cols
            .wx
            .iter()
            .zip(&cols.ux2)
            .zip(&cols.gx)
            .zip(out.iter_mut())
        {
            let (wx, ux2) = (*wx, *ux2);
            let shape = if pose.reading {
                1.0
            } else {
                let len2 = wx * wx + wy2;
                let cone = self.cone([wx, wy], len2);
                let core = if self.core > 0.0 && (cone < 1.0 || self.soft) {
                    let q2 = len2 / (self.core * self.core);
                    if q2 < GAUSS_CUTOFF { (-q2).exp() } else { 0.0 }
                } else {
                    0.0
                };
                self.combine(cone, core, band)
            };
            let d2 = ux2 + uy2;
            let gauss = gx * gy;
            let rational = 1.0 / (1.0 + 4.0 * d2);
            let radial = gauss + (rational - gauss) * self.tail;
            *o += k * radial * (self.spill + (1.0 - self.spill) * shape);
        }
    }

    /// Per-column terms of one pose for the points `xs`: `w.x`, `u.x^2`, `exp(-2 u.x^2)`
    /// (the last two are the fan model's; the bottom model needs `w.x` only).
    fn columns(&self, pose: &LampPose, xs: &[f32]) -> ColumnTerms {
        let rx = if pose.reading {
            self.rx * READING_RADIUS_SCALE
        } else {
            self.rx
        };
        let wx: Vec<f32> = xs.iter().map(|x| x - pose.origin[0]).collect();
        if self.bottom {
            return ColumnTerms {
                wx,
                ux2: Vec::new(),
                gx: Vec::new(),
            };
        }
        let ux2: Vec<f32> = wx.iter().map(|w| (w / rx) * (w / rx)).collect();
        let gx = ux2.iter().map(|u| (-2.0 * u).exp()).collect();
        ColumnTerms { wx, ux2, gx }
    }

    /// `light` (without flicker or vignette) on a grid: `out[row * xs.len() + col]` for the
    /// points `(xs[col], ys[row])`. The per-column and per-row parts of the field are
    /// computed once (ink-state map, D43).
    pub fn light_grid(&self, state: &LightState, xs: &[f32], ys: &[f32], out: &mut Vec<f32>) {
        out.clear();
        out.resize(xs.len() * ys.len(), if self.on { 0.0 } else { 1.0 });
        if !self.on || xs.is_empty() {
            return;
        }
        let mix = state.mix;
        let ca = self.columns(&state.a, xs);
        let cb = (mix > 0.0).then(|| self.columns(&state.b, xs));
        for (y, row) in ys.iter().zip(out.chunks_mut(xs.len())) {
            self.f_row_add(&state.a, &ca, *y, 1.0 - mix, row);
            if let Some(cb) = &cb {
                self.f_row_add(&state.b, cb, *y, mix, row);
            }
            for o in row.iter_mut() {
                *o = self.ambient + self.brightness * self.lamp_dim * *o;
            }
        }
    }

    /// `light` (without flicker or vignette) for every point of one pixel row.
    pub fn light_row(&self, state: &LightState, y: f32, xs: &[f32], out: &mut [f32]) {
        let n = xs.len().min(out.len());
        let out = &mut out[..n];
        if !self.on {
            out.fill(1.0);
            return;
        }
        out.fill(0.0);
        let mix = state.mix;
        let xs = &xs[..n];
        self.f_row_add(&state.a, &self.columns(&state.a, xs), y, 1.0 - mix, out);
        if mix > 0.0 {
            self.f_row_add(&state.b, &self.columns(&state.b, xs), y, mix, out);
        }
        for o in out.iter_mut() {
            *o = self.ambient + self.brightness * self.lamp_dim * *o;
        }
    }

    /// `shape` of SPEC 3.3 (fan model): `max(cone, core, band)`, or with the soft lamp (D55)
    /// the smooth union `1 - (1 - cone)(1 - core)(1 - band)` (no kink where two terms cross).
    fn combine(&self, cone: f32, core: f32, band: f32) -> f32 {
        if self.soft {
            1.0 - (1.0 - cone) * (1.0 - core) * (1.0 - band)
        } else {
            cone.max(core).max(band)
        }
    }

    /// Vertical reach for an offset `wy` from the lamp (fan model): `ry_up` above, `ry_down`
    /// below; with the soft lamp (D55) the two are blended by a smoothstep over `+-soft_band`.
    fn reach(&self, wy: f32, ry_up: f32, ry_down: f32) -> f32 {
        if self.soft {
            ry_up + (ry_down - ry_up) * smoothstep(-self.soft_band, self.soft_band, wy)
        } else if wy < 0.0 {
            ry_up
        } else {
            ry_down
        }
    }

    /// The angular term `1 - smoothstep(ha - edge, ha + edge, theta)` for one pose
    /// (non-reading), `theta` measured from the axis ("up" turned by `tilt`), for tests and
    /// tools. The angle itself is only computed inside the soft edge.
    #[must_use]
    pub fn fan(&self, pose: &LampPose, p: [f32; 2]) -> f32 {
        let w = [p[0] - pose.origin[0], p[1] - pose.origin[1]];
        self.cone(w, w[0] * w[0] + w[1] * w[1])
    }

    /// The angular term at offset `w`, `len2 = |w|^2`.
    fn cone(&self, w: [f32; 2], len2: f32) -> f32 {
        if len2 <= 0.0 {
            return 1.0;
        }
        let lo = self.half_angle - self.edge;
        let hi = self.half_angle + self.edge;
        // Components of `w` along the axis (s, -c) and across it.
        let [s, c] = self.tilt_sc;
        let along = w[0] * s - w[1] * c;
        let across = w[0] * c + w[1] * s;
        // cos(theta) = along / |w|, decreasing in theta on 0..pi.
        let cos_t = along / len2.sqrt();
        if cos_t >= self.cos_lo {
            return 1.0;
        }
        if cos_t <= self.cos_hi {
            return 0.0;
        }
        let theta = across.abs().atan2(along);
        1.0 - smoothstep(lo, hi, theta)
    }

    /// `light` of SPEC 3.3 without flicker (flicker frozen at 1.0).
    #[must_use]
    pub fn light(&self, state: &LightState, p: [f32; 2]) -> f32 {
        if !self.on {
            return 1.0;
        }
        let fa = self.f(&state.a, p);
        let f = if state.mix > 0.0 {
            let fb = self.f(&state.b, p);
            fa + (fb - fa) * state.mix
        } else {
            fa
        };
        self.ambient + self.brightness * self.lamp_dim * f
    }

    /// Vignette `v` (theme property). `r` is the distance from the window centre normalised
    /// per axis by the window half size, so the window corners sit at `r = sqrt(2)`.
    #[must_use]
    pub fn vignette(&self, p: [f32; 2]) -> f32 {
        let x = (p[0] - self.centre[0]) / self.half[0];
        let y = (p[1] - self.centre[1]) / self.half[1];
        let r = (x * x + y * y).sqrt() * self.vignette_r;
        1.0 - self.vignette * smoothstep(0.55, 1.15, r)
    }

    /// The soft light floor of the bottom model on a sheet: `(L^8 + floor^8)^(1/8)`
    /// (SPEC 3.3.2); `L` unchanged without a floor.
    #[must_use]
    pub fn floored(&self, l: f32) -> f32 {
        if self.floor > 0.0 {
            let (l2, f2) = (l * l, self.floor * self.floor);
            let (l4, f4) = (l2 * l2, f2 * f2);
            // p = 8 (docs/STACK.md "Mock match"): closer to max(L, floor) than p = 4, so the
            // falloff toward the corners keeps its shape down to the floor.
            (l4 * l4 + f4 * f4).sqrt().sqrt().sqrt()
        } else {
            l
        }
    }

    /// `L_s` on a sheet: `light * v` with the light floor (unflickered: `L_map` of SPEC
    /// 3.3.2), the scalar that multiplies the light colour at `p`.
    #[must_use]
    pub fn light_v(&self, state: &LightState, p: [f32; 2]) -> f32 {
        self.floored(self.light(state, p) * self.vignette(p))
    }
}

/// Critically damped follower for the lamp origin (SPEC 3.3 "Follow").
///
/// The time constant `tau = follow_ms` is `1 / omega` of the critically damped second order
/// system `x'' = -2 omega x' - omega^2 (x - target)`, integrated in closed form, so there is
/// no overshoot and the step size does not affect the result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Follower {
    /// Current position.
    pub pos: [f32; 2],
    /// Current velocity (px/s).
    pub vel: [f32; 2],
}

impl Follower {
    /// At rest at `pos`.
    #[must_use]
    pub fn new(pos: [f32; 2]) -> Self {
        Self { pos, vel: [0.0; 2] }
    }

    /// Advances by `dt` seconds toward `target`.
    pub fn step(&mut self, target: [f32; 2], dt: f32, follow_ms: f32) {
        if follow_ms <= 0.0 {
            self.pos = target;
            self.vel = [0.0; 2];
            return;
        }
        let omega = 1000.0 / follow_ms;
        let e = (-omega * dt).exp();
        for ((pos, vel), target) in self.pos.iter_mut().zip(self.vel.iter_mut()).zip(target) {
            let c1 = *pos - target;
            let c2 = *vel + omega * c1;
            let next = target + (c1 + c2 * dt) * e;
            // A retarget against the current velocity (e.g. backspace while the lamp still
            // moves right) could carry the lamp past its new target: it stops on the target
            // instead, so the path never overshoots.
            if c1 != 0.0 && (next - target).signum() != c1.signum() {
                *pos = target;
                *vel = 0.0;
            } else {
                *pos = next;
                *vel = (c2 - omega * (c1 + c2 * dt)) * e;
            }
        }
    }

    /// True when within [`SETTLE_PX`] of `target` and nearly still.
    #[must_use]
    pub fn settled(&self, target: [f32; 2]) -> bool {
        let dx = self.pos[0] - target[0];
        let dy = self.pos[1] - target[1];
        dx.hypot(dy) < SETTLE_PX && self.vel[0].hypot(self.vel[1]) < SETTLE_SPEED
    }
}

fn hash_f(n: i64) -> f32 {
    let mut x = n as u64;
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Smooth noise `n(t)` in `-1..1` with energy between 2 and 9 Hz: two incommensurate sines
/// plus smoothly interpolated value noise at 6.1 Hz (SPEC 3.3 "Flicker").
#[must_use]
pub fn flicker_noise(t: f32) -> f32 {
    use std::f32::consts::TAU;
    let s1 = (TAU * 2.3 * t).sin();
    let s2 = (TAU * 5.7 * t + 1.7).sin();
    let vt = t * 6.1;
    let i = vt.floor();
    let fr = vt - i;
    let k = fr * fr * (3.0 - 2.0 * fr);
    let i = i as i64;
    let vn = hash_f(i) + (hash_f(i + 1) - hash_f(i)) * k;
    (0.40 * s1 + 0.25 * s2 + 0.35 * vn).clamp(-1.0, 1.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn wide_sheets_widen_the_cone_and_ordinary_windows_keep_it() {
        // Ordinary windows (about 1.5:1, up to 2:1) keep the configured angle.
        for (w, h) in [
            (850.0, 560.0),
            (1700.0, 1100.0),
            (2000.0, 1000.0),
            (1000.0, 1000.0),
        ] {
            assert!(
                (wide_sheet_half_angle(56.0, w, h) - 56.0).abs() < 1e-3,
                "{w}x{h}"
            );
        }
        // The hotkey sheet (3.5:1) widens the cone; it never narrows and is capped.
        let wide = wide_sheet_half_angle(56.0, 3456.0, 972.0);
        assert!(wide > 66.0 && wide < 75.0, "{wide}");
        // A narrow configured cone stays narrower than a wide one; ordinary windows keep it.
        assert!((wide_sheet_half_angle(40.0, 900.0, 570.0) - 40.0).abs() < 1e-3);
        assert!(wide_sheet_half_angle(40.0, 3456.0, 972.0) < wide);
        assert!((wide_sheet_half_angle(56.0, 10_000.0, 100.0) - WIDE_MAX_HALF_ANGLE).abs() < 1e-3);
        assert!((wide_sheet_half_angle(56.0, 0.0, 100.0) - 56.0).abs() < 1e-3);
    }

    use super::*;
    use crate::model::look::Look;

    fn setup() -> (Geometry, EffectiveLook) {
        // 100x30 at 15 pt Courier Prime, 1x: cell 9 x 19 px.
        let (w, h) = Geometry::window_for_grid(100, 30, 1.0, 9, 19);
        (Geometry::fit(w, h, 1.0, 9, 19), Look::default().effective())
    }

    #[test]
    fn the_game_beam_narrows_and_turns_the_bottom_cone() {
        let (geo, eff) = setup();
        let own = LampField::new(&geo, &eff);
        assert!(own.bottom);
        assert_eq!(own.with_beam(Beam::game(0.0, 0.7)), own);
        let tilt = 0.6_f32;
        let beam = own.with_beam(Beam::game(1.0, tilt));
        assert!((beam.half_angle - GAME_HALF_ANGLE_DEG.to_radians()).abs() < 1e-6);
        assert!((beam.tilt - tilt).abs() < 1e-6);
        assert!((beam.tilt_sc[0] - tilt.sin()).abs() < 1e-6);
        assert!(beam.cos_lo > beam.cos_hi);
        // Along the aim it is lit, straight up (outside the narrow beam) it is not.
        let pose = LampPose::carried(&geo, &eff, [geo.window_w as f32 * 0.5, geo.fixture_y()]);
        let state = LightState::single(pose);
        let o = pose.origin;
        let along = [o[0] + 200.0 * tilt.sin(), o[1] - 200.0 * tilt.cos()];
        let up = [o[0], o[1] - 200.0];
        assert!(beam.light(&state, along) > beam.light(&state, up) + 0.2);
        assert!(own.light(&state, up) > beam.light(&state, up));
        // The fan model has no beam.
        let mut fan = Look::default();
        fan.lamp.model = crate::model::look::LampModel::Fan;
        let ff = LampField::new(&geo, &fan.effective());
        assert_eq!(ff.with_beam(Beam::game(1.0, tilt)), ff);
    }

    #[test]
    fn a_pointing_beam_turns_without_narrowing_and_never_widens() {
        let (geo, eff) = setup();
        let own = LampField::new(&geo, &eff);
        let beam = Beam {
            mix: 0.0,
            half_angle: 0.5,
            edge: None,
            turn: 1.0,
            tilt: -0.6,
            fixture: -0.3,
        };
        let shaken = own.with_beam(beam);
        assert_eq!((shaken.half_angle, shaken.edge), (own.half_angle, own.edge));
        assert!((shaken.tilt + 0.6).abs() < 1e-6);
        let narrow = own.with_beam(Beam { mix: 1.0, ..beam });
        assert!((narrow.half_angle - 0.5).abs() < 1e-6 && (narrow.edge - own.edge).abs() < 1e-6);
        let wide = own.with_beam(Beam {
            mix: 1.0,
            half_angle: 1.5,
            ..beam
        });
        assert!((wide.half_angle - own.half_angle).abs() < 1e-6);
    }

    #[test]
    fn origin_is_brightest_point() {
        let (geo, eff) = setup();
        let field = LampField::new(&geo, &eff);
        let pose = LampPose::for_cursor(&geo, &eff, 50.0, 15.0);
        let s = LightState::single(pose);
        let at = field.light(&s, pose.origin);
        assert!((at - 1.16).abs() < 1e-4, "{at}");
        for dx in [-200.0, -20.0, 20.0, 200.0] {
            for dy in [-200.0, -20.0, 5.0, 40.0] {
                assert!(field.light(&s, [pose.origin[0] + dx, pose.origin[1] + dy]) < at);
            }
        }
    }

    #[test]
    fn illuminance_is_the_inverse_square_cosine_law() {
        // E(0) = 1; E(h) = 2^-1.5; E(2h) = 5^-1.5.
        assert!((illuminance(0.0, 290.0) - 1.0).abs() < 1e-6);
        assert!((illuminance(290.0 * 290.0, 290.0) - 2.0f32.powf(-1.5)).abs() < 1e-6);
        assert!((illuminance(580.0 * 580.0, 290.0) - 5.0f32.powf(-1.5)).abs() < 1e-6);
    }

    #[test]
    fn far_below_is_ambient() {
        let (geo, eff) = setup();
        let field = LampField::new(&geo, &eff);
        let pose = LampPose::for_cursor(&geo, &eff, 50.0, 5.0);
        let s = LightState::single(pose);
        // Straight below the fixture only the spill is left: ambient + brightness * E * spill.
        let below = [pose.origin[0], pose.origin[1] + 0.5 * field.ry];
        let l = field.light(&s, below);
        let r = 0.5 * field.ry;
        let want =
            field.ambient + field.brightness * illuminance(r * r, field.height) * field.spill;
        assert!((l - want).abs() < 1e-5, "{l} vs {want}");
    }

    #[test]
    fn row_evaluation_matches_point_evaluation() {
        let (geo, eff) = setup();
        let field = LampField::new(&geo, &eff);
        let a = LampPose::for_cursor(&geo, &eff, 40.0, 12.0);
        let b = LampPose::reading(&geo);
        let xs: Vec<f32> = (0..geo.cols).map(|c| geo.cell_centre(c, 0)[0]).collect();
        for state in [
            LightState::single(a),
            LightState { a, b, mix: 0.3 },
            LightState::single(b),
        ] {
            for row in 0..geo.rows {
                let y = geo.cell_centre(0, row)[1];
                let mut out = vec![0.0; xs.len()];
                field.light_row(&state, y, &xs, &mut out);
                for (x, v) in xs.iter().zip(&out) {
                    let p = field.light(&state, [*x, y]);
                    assert!((p - v).abs() < 1e-5, "({x},{y}): {p} vs {v}");
                }
            }
        }
    }

    /// Largest change of slope between neighbouring samples of `light` along a vertical
    /// line through the lamp's row, 0.25 px apart (a kink shows as a jump).
    fn max_slope_jump(soft: bool) -> f32 {
        let (geo, _) = setup();
        let mut look = Look::default();
        look.lamp.model = crate::model::look::LampModel::Fan;
        look.lamp.soft = soft;
        let eff = look.effective();
        let field = LampField::new(&geo, &eff);
        let pose = LampPose::for_cursor(&geo, &eff, 30.0, 10.0);
        let s = LightState::single(pose);
        let x = pose.origin[0] + 260.0;
        let h = 0.25;
        let v: Vec<f32> = (0..1200)
            .map(|i| field.light(&s, [x, pose.origin[1] - 150.0 + i as f32 * h]))
            .collect();
        v.windows(3)
            .map(|w| ((w[2] - w[1]) - (w[1] - w[0])).abs() / h)
            .fold(0.0, f32::max)
    }

    #[test]
    fn soft_lamp_has_no_kink_at_the_lamp_row() {
        let hard = max_slope_jump(false);
        let soft = max_slope_jump(true);
        assert!(soft < 0.25 * hard, "soft {soft} vs spec {hard}");
    }

    #[test]
    fn vignette_corner() {
        let (geo, eff) = setup();
        let field = LampField::new(&geo, &eff);
        // Bottom model: `r` scaled by its vignette factor before the smoothstep.
        let r = std::f32::consts::SQRT_2 * BOTTOM_VIGNETTE_R;
        let expected = 1.0 - 0.55 * smoothstep(0.55, 1.15, r);
        assert!((field.vignette([0.0, 0.0]) - expected).abs() < 1e-4);
        // Fan model: the corners sit beyond the smoothstep, v = 1 - 0.55.
        let mut fan = Look::default();
        fan.lamp.model = LampModel::Fan;
        let ff = LampField::new(&geo, &fan.effective());
        assert!((ff.vignette([0.0, 0.0]) - 0.45).abs() < 1e-4);
        assert!((field.vignette(geo.window_centre()) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn lamp_off_is_one() {
        let (geo, _) = setup();
        let look = Look {
            lamp_enabled: Some(false),
            ..Look::default()
        };
        let eff = look.effective();
        let field = LampField::new(&geo, &eff);
        let pose = LampPose::for_cursor(&geo, &eff, 3.0, 3.0);
        assert!((field.light(&LightState::single(pose), [10.0, 10.0]) - 1.0).abs() < 1e-6);
        assert!(eff.light_colour.iter().all(|c| (c - 1.0).abs() < 1e-6));
        assert!(!eff.glow);
    }

    #[test]
    fn follower_never_overshoots() {
        let mut f = Follower::new([0.0, 0.0]);
        let mut last = 0.0;
        for _ in 0..200 {
            f.step([100.0, 0.0], 1.0 / 120.0, 120.0);
            assert!(f.pos[0] <= 100.0 + 1e-3);
            assert!(f.pos[0] >= last - 1e-4);
            last = f.pos[0];
        }
        assert!(f.settled([100.0, 0.0]));
    }

    #[test]
    fn flicker_in_range() {
        for i in 0..10_000 {
            let n = flicker_noise(i as f32 * 0.0137);
            assert!((-1.0..=1.0).contains(&n));
        }
    }

    #[test]
    fn tilt_turns_the_fan() {
        let (geo, _) = setup();
        let mut look = Look::default();
        look.lamp.bottom.tilt = 20.0;
        let eff = look.effective();
        let field = LampField::new(&geo, &eff);
        let pose = LampPose::for_cursor(&geo, &eff, 50.0, 15.0);
        let s = LightState::single(pose);
        // Mirror points left / right of the axis: the right one is lit more with a right tilt.
        let (l, r) = (
            field.light(&s, [pose.origin[0] - 300.0, pose.origin[1] - 400.0]),
            field.light(&s, [pose.origin[0] + 300.0, pose.origin[1] - 400.0]),
        );
        assert!(r > l * 1.2, "{l} {r}");
        // Tilt 0 is symmetric.
        let sym = LampField::new(&geo, &Look::default().effective());
        let (l, r) = (
            sym.light(&s, [pose.origin[0] - 300.0, pose.origin[1] - 400.0]),
            sym.light(&s, [pose.origin[0] + 300.0, pose.origin[1] - 400.0]),
        );
        assert!((l - r).abs() < 1e-5);
    }
}
