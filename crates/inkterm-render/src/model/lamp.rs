//! The lamp light field of SPEC 3.3, evaluated on the CPU. `shaders/pass_b.wgsl` contains
//! the same formula (`lamp_light`); `tests/model_vs_render.rs` checks that both agree.
//!
//! All lengths are device pixels; the formula is scale invariant, so lengths given in points
//! by the spec are multiplied by [`Geometry::scale`] once, in [`LampField::new`].

use super::geometry::Geometry;
use super::look::EffectiveLook;

/// Reading-mode radius multiplier (SPEC 3.3).
pub const READING_RADIUS_SCALE: f32 = 2.5;
/// Jumps longer than this fraction of the window diagonal crossfade (SPEC 3.3).
pub const CROSSFADE_JUMP: f32 = 0.40;
/// Crossfade duration for long jumps in seconds.
pub const CROSSFADE_S: f32 = 0.150;
/// Ease duration when entering or leaving reading mode in seconds.
pub const READING_EASE_S: f32 = 0.200;

/// Where one lamp configuration sits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LampPose {
    /// Lamp origin `o` (px).
    pub origin: [f32; 2],
    /// Centre y of the cursor row (px), for the band term.
    pub row_centre_y: f32,
    /// Reading mode: wide round light (`shape = 1`, `below_ratio = 1`, radii x 2.5).
    pub reading: bool,
}

impl LampPose {
    /// Pose for a cursor cell: origin = bottom-centre of the cell + `drop` cell heights.
    #[must_use]
    pub fn for_cursor(geo: &Geometry, eff: &EffectiveLook, col: f32, row: f32) -> Self {
        let x = geo.grid_x + (col + 0.5) * geo.cell_w;
        let bottom = geo.grid_y + (row + 1.0) * geo.cell_h;
        Self {
            origin: [x, bottom + eff.lamp.drop * geo.cell_h],
            row_centre_y: bottom - 0.5 * geo.cell_h,
            reading: false,
        }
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

/// Precomputed lamp constants for one frame (px units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LampField {
    /// Light active; when false `light = 1`.
    pub on: bool,
    /// `ambient`.
    pub ambient: f32,
    /// `brightness` (flicker excluded: the model never sees flicker).
    pub brightness: f32,
    /// `rx` in px.
    pub rx: f32,
    /// `ry` in px.
    pub ry: f32,
    /// Fan half angle (radians).
    pub half_angle: f32,
    /// Fan edge (radians).
    pub edge: f32,
    /// Core radius in px.
    pub core: f32,
    /// Band half-height in px.
    pub band: f32,
    /// `spill`.
    pub spill: f32,
    /// `below_ratio`.
    pub below_ratio: f32,
    /// `tail`.
    pub tail: f32,
    /// Vignette strength.
    pub vignette: f32,
    /// Window centre (px).
    pub centre: [f32; 2],
    /// Window half size (px), vignette normalisation.
    pub half: [f32; 2],
}

/// GLSL-style smoothstep.
#[must_use]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl LampField {
    /// Builds the field constants for a geometry and look.
    #[must_use]
    pub fn new(geo: &Geometry, eff: &EffectiveLook) -> Self {
        let l = &eff.lamp;
        let rx = l.rx_pt() * geo.scale;
        Self {
            on: eff.lamp_on,
            ambient: l.ambient,
            brightness: l.brightness,
            rx,
            ry: 0.8 * rx,
            half_angle: l.half_angle.to_radians(),
            edge: l.edge.to_radians(),
            core: l.core_radius * geo.cell_h,
            band: l.band_height * geo.cell_h,
            spill: l.spill,
            below_ratio: l.below_ratio,
            tail: l.tail,
            vignette: eff.vignette,
            centre: geo.window_centre(),
            half: [geo.window_w as f32 * 0.5, geo.window_h as f32 * 0.5],
        }
    }

    /// Normalised radial distance `d` of SPEC 3.3 for a pose (non-reading).
    #[must_use]
    pub fn d(&self, pose: &LampPose, p: [f32; 2]) -> f32 {
        let w = [p[0] - pose.origin[0], p[1] - pose.origin[1]];
        let ry = if w[1] < 0.0 {
            self.ry
        } else {
            self.ry * self.below_ratio
        };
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

    /// `f` of SPEC 3.3 (radial times shape) for one pose.
    #[must_use]
    pub fn f(&self, pose: &LampPose, p: [f32; 2]) -> f32 {
        let w = [p[0] - pose.origin[0], p[1] - pose.origin[1]];
        let (shape, rx, ry_up, ry_down) = if pose.reading {
            let rx = self.rx * READING_RADIUS_SCALE;
            let ry = self.ry * READING_RADIUS_SCALE;
            (1.0, rx, ry, ry)
        } else {
            let theta = w[0].abs().atan2(-w[1]);
            let cone = 1.0
                - smoothstep(
                    self.half_angle - self.edge,
                    self.half_angle + self.edge,
                    theta,
                );
            let len = (w[0] * w[0] + w[1] * w[1]).sqrt();
            let core = if self.core > 0.0 {
                let q = len / self.core;
                (-(q * q)).exp()
            } else {
                0.0
            };
            let band = if self.band > 0.0 {
                let q = (p[1] - pose.row_centre_y) / self.band;
                (-(q * q)).exp()
            } else {
                0.0
            };
            (
                cone.max(core).max(band),
                self.rx,
                self.ry,
                self.ry * self.below_ratio,
            )
        };
        let u = [w[0] / rx, w[1] / if w[1] < 0.0 { ry_up } else { ry_down }];
        let d2 = u[0] * u[0] + u[1] * u[1];
        let gauss = (-2.0 * d2).exp();
        let rational = 1.0 / (1.0 + 4.0 * d2);
        let radial = gauss + (rational - gauss) * self.tail;
        radial * (self.spill + (1.0 - self.spill) * shape)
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
        self.ambient + self.brightness * f
    }

    /// Vignette `v` (theme property). `r` is the distance from the window centre normalised
    /// per axis by the window half size, so the window corners sit at `r = sqrt(2)`.
    #[must_use]
    pub fn vignette(&self, p: [f32; 2]) -> f32 {
        let x = (p[0] - self.centre[0]) / self.half[0];
        let y = (p[1] - self.centre[1]) / self.half[1];
        let r = (x * x + y * y).sqrt();
        1.0 - self.vignette * smoothstep(0.55, 1.15, r)
    }

    /// `light * v`: the scalar that multiplies the light colour at `p`.
    #[must_use]
    pub fn light_v(&self, state: &LightState, p: [f32; 2]) -> f32 {
        self.light(state, p) * self.vignette(p)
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
            *pos = target + (c1 + c2 * dt) * e;
            *vel = (c2 - omega * (c1 + c2 * dt)) * e;
        }
    }

    /// True when within a tenth of a pixel and nearly still.
    #[must_use]
    pub fn settled(&self, target: [f32; 2]) -> bool {
        let dx = self.pos[0] - target[0];
        let dy = self.pos[1] - target[1];
        dx * dx + dy * dy < 0.01 && self.vel[0].abs() + self.vel[1].abs() < 1.0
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
    use super::*;
    use crate::model::look::Look;

    fn setup() -> (Geometry, EffectiveLook) {
        // 100x30 at 15 pt Courier Prime, 1x: cell 9 x 19 px.
        let (w, h) = Geometry::window_for_grid(100, 30, 1.0, 9, 19);
        (Geometry::fit(w, h, 1.0, 9, 19), Look::default().effective())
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
    fn worked_numbers_of_spec() {
        // d = 0.5 inside the fan: light 0.73; d = 2 window centre-ish: about 0.18.
        let (geo, eff) = setup();
        let field = LampField::new(&geo, &eff);
        let pose = LampPose::for_cursor(&geo, &eff, 50.0, 15.0);
        let s = LightState::single(pose);
        let up = [pose.origin[0], pose.origin[1] - 0.5 * field.ry];
        assert!((field.light(&s, up) - 0.729).abs() < 0.005);
        let far = [pose.origin[0], pose.origin[1] - 2.0 * field.ry];
        assert!((field.light(&s, far) - 0.181).abs() < 0.005);
    }

    #[test]
    fn far_below_is_ambient() {
        let (geo, eff) = setup();
        let field = LampField::new(&geo, &eff);
        let pose = LampPose::for_cursor(&geo, &eff, 50.0, 5.0);
        let s = LightState::single(pose);
        let below = [pose.origin[0], pose.origin[1] + 0.5 * field.ry];
        assert!(field.light(&s, below) < 0.17);
    }

    #[test]
    fn vignette_corner() {
        let (geo, eff) = setup();
        let field = LampField::new(&geo, &eff);
        assert!((field.vignette([0.0, 0.0]) - 0.45).abs() < 1e-4);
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
}
