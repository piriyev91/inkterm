//! The wanderer: in winter, Father Frost sometimes falls into the dark corner of the focused pane,
//! lands on his back, gets up, dusts himself off, straightens his hat and walks out to the right
//! (FR-WAN-1 .. FR-WAN-4). Pure geometry, timing and simulation; no GPU, AppKit or rasteriser.
//!
//! The motion is a faithful port of the owner's prototype (`docs/specs/wanderer.md` section 1):
//! a jointed figure whose pose is [`fall_pose`] while falling, Hermite keyframes ([`Keys`]) on
//! the ground with two-bone leg IK ([`ik`]), and a walk with planted feet ([`Walk`]). The hat
//! tail is a damped spring and the snow is a handful of particles; both are simulated with a
//! fixed step from `T = 0` with a seeded generator ([`Santa`] caches the state), so every frame
//! is fully determined by its index and the anchor.
//!
//! [`Santa::frame`] returns the figure as a list of filled and stroked [`Shape`]s in window
//! points (sRGB colours, the rasteriser converts them) and the top-left of the fixed bitmap box
//! that follows him ([`BOX_PT`]). Coordinates: the prototype's figure units are points at
//! [`SCALE`]; its floor (`y = 0`) is the sheet's bottom edge and its landing x (`XL`) is
//! [`LAND_X`] pt left of the sheet's right edge. Whatever part of him touches the ground rests
//! on it: the body is raised by the [`Figure::lift`] of the frame, so nothing of it is below the
//! floor while he lands, lies and sits up. [`sched`] holds the pure scheduler.

pub mod raster;
pub mod sched;

use std::f64::consts::{PI, TAU};

use crate::fall::splitmix64;

/// Points per prototype figure unit: the standing figure is about 120 pt from sole to hat top.
pub const SCALE: f64 = 1.0;
/// Frame rate of an appearance.
pub const FPS: f64 = 24.0;
/// Length of the fall (s), fixed whatever the pane height: the gravity of each appearance is
/// computed from its drop height.
pub const FALL: f64 = 1.2;
/// Time on the ground from the landing to the first step (s), the prototype's `TW`.
pub const GROUND: f64 = 8.2;
/// Length of an appearance (s); nothing is drawn from here on. The last frame shows him just
/// past the sheet's right edge.
pub const DURATION: f64 = 13.1;
/// Time of the walk out (s): from the first step until he is past the right edge.
pub const WALK: f64 = DURATION - FALL - GROUND;
/// Number of frames of one appearance, `n = 0 .. FRAMES` (`T = n / 24`; the last is
/// `T = 314 / 24 = 13.083`).
pub const FRAMES: u32 = 315;
/// Landing x left of the sheet's right edge (pt).
pub const LAND_X: f64 = 160.0;
/// The hip starts this far above the sheet's top edge (pt): the whole figure is above it.
pub const START_ABOVE: f64 = 70.0;
/// Shortest drop of the hip (figure units), for very short panes.
const MIN_DROP: f64 = 60.0;

/// Content of the bitmap box (pt): the lying figure with the landing snow, the standing figure
/// with its hat, and the falling figure in any rotation.
pub const CONTENT_PT: [f64; 2] = [210.0, 160.0];
/// Margin around the content (pt).
pub const MARGIN_PT: f64 = 4.0;
/// Box size (pt): the content plus the margin on every side.
pub const BOX_PT: [f64; 2] = [
    CONTENT_PT[0] + 2.0 * MARGIN_PT,
    CONTENT_PT[1] + 2.0 * MARGIN_PT,
];
/// Content below the floor line (figure units): the soles and the resting snow sit on it, and
/// a toe dips below it as he pushes off.
const BOX_BELOW: f64 = 20.0;
/// Content below the hip while falling (figure units).
const BOX_BELOW_HIP: f64 = 60.0;
/// Content left of the box's x reference (figure units).
const BOX_LEFT: f64 = 105.0;

// Prototype constants (figure units, seconds).
/// Gravity of the snow particles.
const GR: f64 = 530.0;
/// Landing x of the hip.
const XL: f64 = 200.0;
/// Initial x of the near and far foot at the first step.
const NX: f64 = XL + 18.0;
const FX: f64 = XL + 12.0;
/// Walk speed, step cycle and speed-up time constant.
const V: f64 = 50.0;
const TC: f64 = 1.05;
const TR: f64 = 0.3;
/// Hip y of the landing (the prototype's `-9`).
const LAND_Y: f64 = -9.0;

/// Simulation steps per frame: the spring and the particles run at 120 Hz.
const SUBSTEPS: u32 = 5;
/// Chance per 120 Hz step that a fast hand sheds a snow flake while he dusts himself off (the
/// prototype's 0.6 per frame at 60 Hz).
const DUST_CHANCE: f64 = 0.3;
/// Seed of the particle generator: every appearance looks the same.
const SEED: u64 = 0x5A17_A5F0_2026_1214;

/// Time of frame `n` (s).
#[must_use]
pub fn frame_time(n: u32) -> f64 {
    f64::from(n) / FPS
}

/// The latest due frame at `elapsed` seconds since the appearance started: `None` before the
/// start and from [`DURATION`] on. Frames may be skipped under load, never interpolated.
#[must_use]
pub fn frame_at(elapsed: f64) -> Option<u32> {
    if !(0.0..DURATION).contains(&elapsed) {
        return None;
    }
    let n = (elapsed * FPS + 1e-9).floor();
    (n < f64::from(FRAMES)).then_some(n as u32)
}

/// Is Father Frost in season? Local month 1..=12: December, January and February.
#[must_use]
pub fn in_season(month: u32) -> bool {
    matches!(month, 12 | 1 | 2)
}

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}

/// The prototype's smoothstep `sm`.
#[must_use]
pub fn smooth(t: f64) -> f64 {
    let t = clamp(t, 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---------------------------------------------------------------------------------------
// Pose

/// Number of pose parameters.
pub const N: usize = 18;

/// Indices of the pose parameters (the prototype's `P` list): hip position, body rotation and
/// joint angles in degrees, the torso squash, the eye opening and the hat tilt.
#[allow(missing_docs, reason = "the names are the prototype's parameter names")]
pub mod j {
    pub const X: usize = 0;
    pub const Y: usize = 1;
    pub const ROT: usize = 2;
    pub const TORSO: usize = 3;
    pub const HEAD: usize = 4;
    pub const SH_F: usize = 5;
    pub const EL_F: usize = 6;
    pub const SH_B: usize = 7;
    pub const EL_B: usize = 8;
    pub const HIP_F: usize = 9;
    pub const KN_F: usize = 10;
    pub const HIP_B: usize = 11;
    pub const KN_B: usize = 12;
    pub const FT_F: usize = 13;
    pub const FT_B: usize = 14;
    pub const SQ: usize = 15;
    pub const EYE: usize = 16;
    pub const HAT: usize = 17;
}

/// One pose: the parameters indexed by [`j`], in figure units (y down, the floor at 0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose(pub [f64; N]);

impl std::ops::Index<usize> for Pose {
    type Output = f64;
    fn index(&self, k: usize) -> &f64 {
        &self.0[k]
    }
}

impl std::ops::IndexMut<usize> for Pose {
    fn index_mut(&mut self, k: usize) -> &mut f64 {
        &mut self.0[k]
    }
}

/// Two-bone leg IK (thigh and shin 20 units each) from the hip `(hx, hy)` to the ankle
/// `(ax, ay)`: hip, knee and foot angles in degrees (the prototype's `ik`).
#[must_use]
pub fn ik(hx: f64, hy: f64, ax: f64, ay: f64, rot: f64, pitch: f64) -> [f64; 3] {
    let (dx, dy) = (ax - hx, ay - hy);
    let d = clamp(dx.hypot(dy), 4.0, 39.8);
    let th = dx.atan2(dy).to_degrees();
    let al = (d / 40.0).acos().to_degrees();
    [th + al + rot, 2.0 * al, pitch + th - al]
}

/// Sets both legs of `p` by IK to the near ankle `n` and the far ankle `f` (`[x, y, pitch]`).
fn legs(p: &mut Pose, n: [f64; 3], f: [f64; 3]) {
    let a = ik(p[j::X], p[j::Y], n[0], n[1], p[j::ROT], n[2]);
    (p[j::HIP_F], p[j::KN_F], p[j::FT_F]) = (a[0], a[1], a[2]);
    let a = ik(p[j::X], p[j::Y], f[0], f[1], p[j::ROT], f[2]);
    (p[j::HIP_B], p[j::KN_B], p[j::FT_B]) = (a[0], a[1], a[2]);
}

/// The fall of one appearance: the hip starts at `y0` and reaches the landing y after `tf`
/// seconds under the gravity `g` (figure units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fall {
    /// Hip y at `T = 0`.
    pub y0: f64,
    /// Gravity.
    pub g: f64,
    /// Fall time.
    pub tf: f64,
}

impl Fall {
    /// The fall from `y0` that lands after `tf` seconds.
    #[must_use]
    pub fn new(y0: f64, tf: f64) -> Self {
        Self {
            y0,
            g: 2.0 * (LAND_Y - y0) / (tf * tf),
            tf,
        }
    }
}

/// The tumbling pose while falling (the prototype's `fallPose`).
#[must_use]
pub fn fall_pose(t: f64, f: &Fall) -> Pose {
    let u = t / f.tf;
    Pose([
        XL - 12.0 + 12.0 * u,
        f.y0 + 0.5 * f.g * t * t,
        30.0 - 110.0 * u,
        8.0 * (9.0 * t).sin(),
        -10.0,
        150.0 + 35.0 * (17.0 * t).sin(),
        25.0 + 20.0 * (13.0 * t + 1.0).sin(),
        160.0 + 30.0 * (15.0 * t + 2.0).sin(),
        20.0 + 18.0 * (11.0 * t).sin(),
        25.0 + 30.0 * (12.0 * t).sin(),
        35.0 + 25.0 * (12.0 * t - 1.2).sin(),
        20.0 - 30.0 * (12.0 * t).sin(),
        35.0 - 25.0 * (12.0 * t - 1.2).sin(),
        0.0,
        0.0,
        1.0,
        1.0,
        0.0,
    ])
}

/// The ground keyframes after the landing (the prototype's `build` list): time, the parameters
/// that change. From [`IK_FROM`] on the legs follow the planted feet by IK.
const RAW: &[(f64, &[(usize, f64)])] = {
    use j::{
        EL_B, EL_F, EYE, HAT, HEAD, HIP_B, HIP_F, KN_B, KN_F, ROT, SH_B, SH_F, SQ, TORSO, X, Y,
    };
    &[
        (
            0.07,
            &[
                (X, XL),
                (Y, -9.0),
                (ROT, -90.0),
                (SQ, 0.88),
                (TORSO, -4.0),
                (HEAD, -15.0),
                (SH_F, 60.0),
                (EL_F, 20.0),
                (SH_B, 120.0),
                (EL_B, 20.0),
                (HIP_F, 12.0),
                (KN_F, 5.0),
                (HIP_B, 18.0),
                (KN_B, 8.0),
                (EYE, 0.1),
                (HAT, -28.0),
            ],
        ),
        (
            0.2,
            &[
                (Y, -14.0),
                (SQ, 1.03),
                (HIP_F, 30.0),
                (KN_F, 25.0),
                (HIP_B, 38.0),
                (KN_B, 30.0),
                (SH_F, 75.0),
                (SH_B, 135.0),
                (HEAD, 6.0),
                (TORSO, 0.0),
            ],
        ),
        (
            0.36,
            &[
                (Y, -9.0),
                (SQ, 0.96),
                (HIP_F, 4.0),
                (KN_F, 2.0),
                (HIP_B, 8.0),
                (KN_B, 10.0),
                (SH_F, 22.0),
                (EL_F, 6.0),
                (SH_B, 162.0),
                (EL_B, 10.0),
                (HEAD, -10.0),
            ],
        ),
        (0.46, &[(Y, -10.2), (SQ, 1.0)]),
        (
            0.56,
            &[
                (Y, -9.0),
                (HIP_F, 0.0),
                (KN_F, 0.0),
                (HIP_B, 6.0),
                (KN_B, 10.0),
                (SH_F, 5.0),
                (EL_F, 8.0),
                (SH_B, 172.0),
                (EL_B, 12.0),
                (HEAD, -8.0),
            ],
        ),
        (1.5, &[]),
        (1.8, &[(EYE, 1.0), (HEAD, 14.0), (SH_B, 150.0)]),
        (
            2.15,
            &[
                (HEAD, 28.0),
                (TORSO, 12.0),
                (SH_B, 70.0),
                (EL_B, 25.0),
                (SH_F, 30.0),
                (EL_F, 20.0),
            ],
        ),
        (
            2.8,
            &[
                (TORSO, 72.0),
                (HEAD, 12.0),
                (SH_F, 55.0),
                (EL_F, 25.0),
                (SH_B, 50.0),
                (EL_B, 25.0),
                (HIP_F, 22.0),
                (KN_F, 50.0),
                (HIP_B, 18.0),
                (KN_B, 44.0),
            ],
        ),
        (
            3.3,
            &[
                (TORSO, 98.0),
                (HEAD, 0.0),
                (SH_F, 78.0),
                (EL_F, 28.0),
                (SH_B, 72.0),
                (EL_B, 30.0),
            ],
        ),
        (
            3.85,
            &[
                (X, XL + 5.0),
                (Y, -27.0),
                (ROT, 15.0),
                (TORSO, 30.0),
                (HEAD, -25.0),
                (SH_F, 48.0),
                (EL_F, 45.0),
                (SH_B, 44.0),
                (EL_B, 45.0),
            ],
        ),
        (
            4.3,
            &[
                (X, XL + 10.0),
                (Y, -36.0),
                (ROT, 8.0),
                (TORSO, 32.0),
                (HEAD, -18.0),
                (SH_F, 38.0),
                (EL_F, 30.0),
                (SH_B, 34.0),
                (EL_B, 30.0),
            ],
        ),
        (
            4.85,
            &[
                (X, XL + 15.0),
                (Y, -43.0),
                (ROT, 0.0),
                (TORSO, 2.0),
                (HEAD, 0.0),
                (SH_F, 4.0),
                (EL_F, 10.0),
                (SH_B, -4.0),
                (EL_B, 10.0),
            ],
        ),
        (5.1, &[(TORSO, -3.0), (Y, -43.3), (HEAD, 6.0)]),
        (
            5.4,
            &[
                (HEAD, 24.0),
                (TORSO, 5.0),
                (SH_F, -12.0),
                (EL_F, 60.0),
                (Y, -43.0),
            ],
        ),
        (5.55, &[(SH_F, -15.0), (EL_F, 125.0)]),
        (5.66, &[(SH_F, -10.0), (EL_F, 80.0)]),
        (5.85, &[(SH_F, -15.0), (EL_F, 125.0)]),
        (5.96, &[(SH_F, -10.0), (EL_F, 80.0)]),
        (6.15, &[(SH_F, -15.0), (EL_F, 125.0)]),
        (6.26, &[(SH_F, -10.0), (EL_F, 80.0)]),
        (
            6.5,
            &[
                (SH_B, 55.0),
                (EL_B, 25.0),
                (SH_F, 5.0),
                (EL_F, 110.0),
                (HEAD, 18.0),
                (TORSO, 6.0),
            ],
        ),
        (6.65, &[(SH_F, 35.0), (EL_F, 61.0)]),
        (6.85, &[(SH_F, 5.0), (EL_F, 110.0)]),
        (7.0, &[(SH_F, 35.0), (EL_F, 61.0)]),
        (
            7.35,
            &[
                (SH_F, 140.0),
                (EL_F, 100.0),
                (HEAD, 4.0),
                (TORSO, 0.0),
                (SH_B, 0.0),
                (EL_B, 10.0),
            ],
        ),
        (
            7.55,
            &[(HAT, 0.0), (SH_F, 136.0), (EL_F, 108.0), (HEAD, 9.0)],
        ),
        (7.75, &[(SH_F, 140.0), (EL_F, 100.0), (HEAD, 0.0)]),
        (GROUND, &[(SH_F, 5.0), (EL_F, 12.0), (HEAD, -3.0)]),
    ]
};

/// From this key time on the legs of the keys follow the planted feet by IK.
const IK_FROM: f64 = 3.3;

/// Ankle targets of the legs on the ground (planted feet, IK).
const PLANTED: ([f64; 3], [f64; 3]) = ([NX, -5.0, 0.0], [FX, -5.0, 0.0]);

/// One ground keyframe: its time, the pose, and whether its legs are solved by IK.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Key {
    t: f64,
    p: Pose,
    ik: bool,
}

/// The ground keyframes of one appearance (the prototype's `build(k0)`), sampled by
/// cubic Hermite interpolation ([`Keys::sample`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Keys(Vec<Key>);

impl Keys {
    /// The keys starting at the landing pose `k0` (`T = 0` on the ground).
    #[must_use]
    pub fn build(k0: Pose) -> Self {
        let mut keys = vec![Key {
            t: 0.0,
            p: k0,
            ik: false,
        }];
        let mut cur = k0;
        for &(t, part) in RAW {
            for &(k, v) in part {
                cur[k] = v;
            }
            let mut p = cur;
            let ik = t >= IK_FROM;
            if ik {
                legs(&mut p, PLANTED.0, PLANTED.1);
            }
            keys.push(Key { t, p, ik });
        }
        Self(keys)
    }

    /// The pose `tau` seconds after the landing (the prototype's `sample`).
    #[must_use]
    pub fn sample(&self, tau: f64) -> Pose {
        let keys = &self.0;
        let n = keys.len();
        if tau >= keys[n - 1].t {
            return keys[n - 1].p;
        }
        let mut i = 0;
        while i < n - 2 && keys[i + 1].t <= tau {
            i += 1;
        }
        let (a, b) = (&keys[i], &keys[i + 1]);
        let (pa, pb) = (&keys[i.saturating_sub(1)], &keys[(i + 2).min(n - 1)]);
        let dt = b.t - a.t;
        let s = (tau - a.t) / dt;
        let (s2, s3) = (s * s, s * s * s);
        let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
        let h10 = s3 - 2.0 * s2 + s;
        let h01 = -2.0 * s3 + 3.0 * s2;
        let h11 = s3 - s2;
        let span = |d: f64| if d == 0.0 { dt } else { d };
        let mut o = Pose([0.0; N]);
        for k in 0..N {
            let m0 = (b.p[k] - pa.p[k]) / span(b.t - pa.t);
            let m1 = (pb.p[k] - a.p[k]) / span(pb.t - a.t);
            o[k] = h00 * a.p[k] + h10 * dt * m0 + h01 * b.p[k] + h11 * dt * m1;
        }
        o[j::Y] = o[j::Y].min(-8.6);
        o[j::EYE] = clamp(o[j::EYE], 0.1, 1.0);
        if a.ik && b.ik {
            legs(&mut o, PLANTED.0, PLANTED.1);
        }
        if tau > 0.6 && tau < 2.1 {
            o[j::SQ] +=
                0.018 * (tau * 4.4).sin() * smooth((tau - 0.6) / 0.3) * smooth((2.1 - tau) / 0.3);
        }
        o
    }
}

/// The walk out: it starts from the last ground pose `b`, speeds up to 50 pt/s and plants the
/// feet (the prototype's `walkPose` and `foot`, as pure functions of the walk time).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walk {
    b: Pose,
}

/// One foot of the walk: its phase at the walk start and its planted x before the first step.
#[derive(Debug, Clone, Copy)]
struct Foot {
    p0: f64,
    x0: f64,
}

impl Walk {
    /// The walk that starts from the pose `b`.
    #[must_use]
    pub fn new(b: Pose) -> Self {
        Self { b }
    }

    /// Hip x `t` seconds into the walk (`XW`).
    fn xw(&self, t: f64) -> f64 {
        self.b[j::X] + V * (t - TR * (1.0 - (-t / TR).exp()))
    }

    /// Hip speed `t` seconds into the walk (`VW`).
    fn vw(t: f64) -> f64 {
        V * (1.0 - (-t / TR).exp())
    }

    /// Where the step that ends at `tl` puts the foot down.
    fn target(&self, tl: f64) -> f64 {
        self.xw(tl) + 0.3 * Self::vw(tl) * TC
    }

    /// The ankle `[x, y, pitch]` of `foot` at phase `p` and walk time `t`. A step starts when
    /// the phase reaches 0.6 and lasts 0.4 of a cycle; the foot is planted in between. The
    /// prototype keeps this as state updated per frame; its values do not depend on the frame
    /// times (a step's target only depends on when it ends), so here they are computed directly.
    fn foot(&self, foot: Foot, p: f64, t: f64) -> [f64; 3] {
        // First step start and the number of cycles since.
        let t0 = (0.6 - foot.p0).rem_euclid(1.0) * TC;
        let cycles = (t - t0) / TC;
        let swing = p >= 0.6;
        let since = if swing { p - 0.6 } else { p + 0.4 };
        let k = (cycles - since).round();
        let planted = |k: f64| {
            if k < 0.0 {
                foot.x0
            } else {
                self.target(t0 + k * TC + 0.4 * TC)
            }
        };
        let (x, mut pitch, lift);
        if swing {
            let s = (p - 0.6) / 0.4;
            let (sx, tx) = (planted(k - 1.0), planted(k));
            x = sx + (tx - sx) * smooth(s);
            pitch = 28.0 - 42.0 * smooth(s);
            lift = 4.5 * (PI * s).sin();
        } else {
            x = planted(k);
            pitch = if p < 0.1 {
                -14.0 * (1.0 - p / 0.1)
            } else if p > 0.42 {
                28.0 * smooth((p - 0.42) / 0.18)
            } else {
                0.0
            };
            lift = 0.0;
        }
        pitch *= smooth(t / 0.3);
        [x, -5.0 - lift - 0.1 * pitch.abs(), pitch]
    }

    /// The pose `t` seconds into the walk (the prototype's `walkPose`).
    #[must_use]
    pub fn pose(&self, t: f64) -> Pose {
        let b = &self.b;
        let pn = (0.6 + t / TC) % 1.0;
        let pf = (pn + 0.5) % 1.0;
        let k = smooth(t / 0.6);
        let c = (2.0 * PI * pn).cos();
        let w = (4.0 * PI * pn + 0.6).sin();
        let yw = -39.5 - 2.2 * (1.0 - (4.0 * PI * pn).cos()) / 2.0;
        let ease = |from: f64, to: f64| from + (to - from) * k;
        let mut p = Pose([0.0; N]);
        p[j::X] = self.xw(t);
        p[j::Y] = b[j::Y] + (yw - b[j::Y]) * smooth(t / 0.45);
        p[j::ROT] = 0.0;
        p[j::TORSO] = ease(b[j::TORSO], 5.0 + 1.5 * w);
        p[j::HEAD] = ease(b[j::HEAD], -2.0 - 1.2 * w);
        p[j::SH_F] = ease(b[j::SH_F], -24.0 * c);
        p[j::EL_F] = ease(b[j::EL_F], 22.0 - 10.0 * c);
        p[j::SH_B] = ease(b[j::SH_B], 24.0 * c);
        p[j::EL_B] = ease(b[j::EL_B], 22.0 + 10.0 * c);
        p[j::SQ] = 1.0;
        p[j::EYE] = 1.0;
        p[j::HAT] = 0.0;
        let near = self.foot(Foot { p0: 0.6, x0: NX }, pn, t);
        let far = self.foot(Foot { p0: 0.1, x0: FX }, pf, t);
        legs(&mut p, near, far);
        p
    }
}

/// The front hand's position (the prototype's `hand`), figure units.
#[must_use]
pub fn hand(p: &Pose) -> [f64; 2] {
    let w = (p[j::ROT] + p[j::TORSO]).to_radians();
    let sx = p[j::X] + 32.0 * p[j::SQ] * w.sin();
    let sy = p[j::Y] - 32.0 * p[j::SQ] * w.cos();
    let a = p[j::SH_F].to_radians() - w;
    let a2 = a + p[j::EL_F].to_radians();
    [
        sx + 17.0 * a.sin() + 16.0 * a2.sin(),
        sy + 17.0 * a.cos() + 16.0 * a2.cos(),
    ]
}

// ---------------------------------------------------------------------------------------
// Timeline

/// The part of the appearance a time falls in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Falling from above the sheet.
    Fall,
    /// On the ground: lying, getting up, dusting off, the hat.
    Ground,
    /// Walking out past the right edge.
    Walk,
}

/// The phase at `t` seconds.
#[must_use]
pub fn phase(t: f64) -> Phase {
    if t < FALL {
        Phase::Fall
    } else if t < FALL + GROUND {
        Phase::Ground
    } else {
        Phase::Walk
    }
}

/// Where an appearance is drawn: the sheet's right, bottom and top edges (pt, window).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    /// Right edge.
    pub right: f64,
    /// Bottom edge.
    pub bottom: f64,
    /// Top edge.
    pub top: f64,
}

impl Anchor {
    /// Figure units to window points: the floor is the bottom edge, the landing x [`LAND_X`]
    /// left of the right edge.
    #[must_use]
    pub fn base(&self) -> Mat {
        Mat([
            SCALE,
            0.0,
            0.0,
            SCALE,
            self.right - LAND_X - SCALE * XL,
            self.bottom,
        ])
    }

    /// The fall that starts [`START_ABOVE`] pt above the top edge.
    #[must_use]
    pub fn fall(&self) -> Fall {
        let y0 = (self.top - START_ABOVE - self.bottom) / SCALE;
        Fall::new(y0.min(LAND_Y - MIN_DROP), FALL)
    }
}

/// The pure (unsimulated) motion of one appearance.
#[derive(Debug, Clone, PartialEq)]
pub struct Motion {
    fall: Fall,
    keys: Keys,
    walk: Walk,
}

impl Motion {
    /// The motion with the fall `fall` (its time is the landing time).
    #[must_use]
    pub fn new(fall: Fall) -> Self {
        let mut k0 = fall_pose(fall.tf, &fall);
        k0[j::Y] = LAND_Y;
        k0[j::X] = XL;
        let keys = Keys::build(k0);
        let walk = Walk::new(keys.sample(GROUND));
        Self { fall, keys, walk }
    }

    /// The fall.
    #[must_use]
    pub fn fall(&self) -> &Fall {
        &self.fall
    }

    /// The ground keys.
    #[must_use]
    pub fn keys(&self) -> &Keys {
        &self.keys
    }

    /// The walk.
    #[must_use]
    pub fn walk(&self) -> &Walk {
        &self.walk
    }

    /// The pose at `t` seconds from the appearance start.
    #[must_use]
    pub fn pose(&self, t: f64) -> Pose {
        let tf = self.fall.tf;
        if t < tf {
            fall_pose(t, &self.fall)
        } else if t < tf + GROUND {
            self.keys.sample(t - tf)
        } else {
            self.walk.pose(t - tf - GROUND)
        }
    }
}

// ---------------------------------------------------------------------------------------
// Simulation: the hat tail spring and the snow

/// One snow flake (figure units, floor coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Particle {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    r: f64,
    kd: f64,
    /// 1 while in the air, fading to 0 over 1.8 s once it rests on the floor.
    life: f64,
    rest: bool,
}

/// The simulated state after a whole number of 120 Hz steps.
#[derive(Debug, Clone, PartialEq)]
struct Sim {
    /// Steps done: the state is at `T = steps / 120`.
    steps: u64,
    tail: f64,
    tail_v: f64,
    prev: [f64; 2],
    prev_hand: Option<[f64; 2]>,
    parts: Vec<Particle>,
    rng: u64,
    landed: bool,
}

impl Sim {
    fn new(motion: &Motion) -> Self {
        let p = motion.pose(0.0);
        Self {
            steps: 0,
            tail: 0.0,
            tail_v: 0.0,
            prev: [p[j::X], p[j::Y]],
            prev_hand: None,
            parts: Vec::new(),
            rng: SEED,
            landed: false,
        }
    }

    /// Uniform in `[0, 1)` (the prototype's `Math.random`).
    fn random(&mut self) -> f64 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        (splitmix64(self.rng) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn emit(&mut self, x: f64, y: f64, v: [f64; 2], r: f64, kd: f64) {
        self.parts.push(Particle {
            x,
            y,
            vx: v[0],
            vy: v[1],
            r,
            kd,
            life: 1.0,
            rest: false,
        });
    }

    /// The landing puff (the prototype's `impact`).
    fn impact(&mut self, x: f64) {
        for _ in 0..26 {
            let px = x - 45.0 + self.random() * 60.0;
            let vx = (self.random() - 0.5) * 280.0;
            let vy = -(20.0 + self.random() * 95.0);
            let r = 0.8 + self.random() * 1.3;
            self.emit(px, -2.0, [vx, vy], r, 2.5);
        }
    }

    /// One 120 Hz step to `T = (steps + 1) / 120`, in the prototype's frame order: the landing,
    /// the dust from the hand, the tail spring, then the particles.
    fn step(&mut self, motion: &Motion) {
        let dt = 1.0 / (FPS * f64::from(SUBSTEPS));
        self.steps += 1;
        let t = self.steps as f64 * dt;
        let p = motion.pose(t);
        let tf = motion.fall.tf;
        if !self.landed && t >= tf {
            self.landed = true;
            self.impact(XL);
        }
        if (tf..tf + GROUND).contains(&t) {
            let tau = t - tf;
            let h = hand(&p);
            if let Some(ph) = self.prev_hand
                && tau > 5.45
                && tau < 7.05
            {
                let sp = (h[0] - ph[0]).hypot(h[1] - ph[1]) / dt;
                if sp > 70.0 && self.random() < DUST_CHANCE {
                    let vx = (self.random() - 0.3) * 30.0;
                    let vy = self.random() * 20.0;
                    let r = 0.6 + self.random() * 0.6;
                    self.emit(h[0] + 2.0, h[1], [vx, vy], r, 5.0);
                }
            }
            self.prev_hand = Some(h);
        }
        // The hat tail: a damped spring towards hanging down, swung by the motion.
        let (vx, vy) = ((p[j::X] - self.prev[0]) / dt, (p[j::Y] - self.prev[1]) / dt);
        let wr = p[j::ROT] + p[j::TORSO] + p[j::HEAD] + p[j::HAT];
        let tgt = clamp(
            -wr - 20.0 + clamp(vy * 0.12, 0.0, 90.0) - vx * 0.25,
            -70.0,
            115.0,
        );
        self.tail_v += (120.0 * (tgt - self.tail) - 10.0 * self.tail_v) * dt;
        self.tail += self.tail_v * dt;
        self.prev = [p[j::X], p[j::Y]];
        // The snow: falls with drag, rests on the floor and fades out.
        self.parts.retain_mut(|q| {
            if q.rest {
                q.life -= dt / 1.8;
            } else {
                q.vy += (GR - q.kd * q.vy) * dt;
                q.vx -= q.kd * q.vx * dt;
                q.x += q.vx * dt;
                q.y += q.vy * dt;
                if q.y >= -q.r * 0.6 {
                    q.y = -q.r * 0.6;
                    q.rest = true;
                }
            }
            q.life > 0.0
        });
    }
}

// ---------------------------------------------------------------------------------------
// Drawing

/// Affine transform in canvas order: `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat(pub [f64; 6]);

impl Mat {
    /// The identity.
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// `self * other` (`other` applied first), as SVG transform composition.
    #[must_use]
    pub fn then(self, o: Self) -> Self {
        let (a, b) = (self.0, o.0);
        Self([
            a[0] * b[0] + a[2] * b[1],
            a[1] * b[0] + a[3] * b[1],
            a[0] * b[2] + a[2] * b[3],
            a[1] * b[2] + a[3] * b[3],
            a[0] * b[4] + a[2] * b[5] + a[4],
            a[1] * b[4] + a[3] * b[5] + a[5],
        ])
    }

    /// Then translate by `(x, y)`.
    #[must_use]
    pub fn translate(self, x: f64, y: f64) -> Self {
        self.then(Self([1.0, 0.0, 0.0, 1.0, x, y]))
    }

    /// Then rotate by `deg` degrees (clockwise on screen, as SVG `rotate`).
    #[must_use]
    pub fn rotate(self, deg: f64) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        self.then(Self([c, s, -s, c, 0.0, 0.0]))
    }

    /// Then scale.
    #[must_use]
    pub fn scale(self, x: f64, y: f64) -> Self {
        self.then(Self([x, 0.0, 0.0, y, 0.0, 0.0]))
    }

    /// Maps a point.
    #[must_use]
    pub fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        let m = &self.0;
        [
            m[0] * p[0] + m[2] * p[1] + m[4],
            m[1] * p[0] + m[3] * p[1] + m[5],
        ]
    }

    /// The largest stretch of a unit length.
    #[must_use]
    pub fn stretch(&self) -> f64 {
        let m = &self.0;
        m[0].hypot(m[1]).max(m[2].hypot(m[3]))
    }
}

/// One path segment, in the coordinates of the shape's transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    /// Start a subpath.
    Move([f64; 2]),
    /// Straight line.
    Line([f64; 2]),
    /// Quadratic curve: control point, end point.
    Quad([f64; 2], [f64; 2]),
    /// Cubic curve: two control points, end point.
    Cubic([f64; 2], [f64; 2], [f64; 2]),
    /// Elliptical arc without rotation, clockwise on screen from `a0` to `a1` (`a1 > a0`);
    /// joined to the current point by a line, or starting a subpath.
    Arc {
        /// Centre.
        c: [f64; 2],
        /// Radii.
        r: [f64; 2],
        /// Start angle (rad).
        a0: f64,
        /// End angle (rad).
        a1: f64,
    },
    /// Close the subpath.
    Close,
}

/// What a [`Shape`] does with its path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Paint {
    /// Fill (non-zero).
    Fill,
    /// Stroke with round caps and joins, `width` in the shape's units (under its transform).
    Stroke {
        /// Line width.
        width: f64,
    },
}

/// One filled or stroked shape of the figure.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Fill or stroke.
    pub paint: Paint,
    /// Path in the shape's coordinates.
    pub path: Vec<Seg>,
    /// Transform to window points.
    pub m: Mat,
    /// sRGB colour.
    pub rgb: [u8; 3],
    /// Opacity.
    pub alpha: f64,
}

impl Shape {
    /// Conservative bounds `[x0, y0, x1, y1]` in window points: the control points and whole
    /// ellipses of the arcs, widened by half the line width.
    #[must_use]
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let pad = match self.paint {
            Paint::Fill => 0.0,
            Paint::Stroke { width } => width * 0.5 * self.m.stretch(),
        };
        let mut b: Option<[f64; 4]> = None;
        let mut add = |p: [f64; 2]| {
            let p = self.m.apply(p);
            let bb = b.get_or_insert([p[0], p[1], p[0], p[1]]);
            bb[0] = bb[0].min(p[0]);
            bb[1] = bb[1].min(p[1]);
            bb[2] = bb[2].max(p[0]);
            bb[3] = bb[3].max(p[1]);
        };
        for seg in &self.path {
            match *seg {
                Seg::Move(p) | Seg::Line(p) => add(p),
                Seg::Quad(c, e) => {
                    add(c);
                    add(e);
                }
                Seg::Cubic(c1, c2, e) => {
                    add(c1);
                    add(c2);
                    add(e);
                }
                Seg::Arc { c, r, .. } => {
                    for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                        add([c[0] + dx * r[0], c[1] + dy * r[1]]);
                    }
                }
                Seg::Close => {}
            }
        }
        b.map(|b| [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad])
    }

    /// The lowest point of the shape (its largest `y`, window points): the curves themselves,
    /// closely sampled, widened by half the line width. [`Self::bounds`] overshoots it by up to
    /// a point (control points and whole ellipses lie outside their curves).
    #[must_use]
    pub fn low(&self) -> Option<f64> {
        const STEPS: u32 = 16;
        let pad = match self.paint {
            Paint::Fill => 0.0,
            Paint::Stroke { width } => width * 0.5 * self.m.stretch(),
        };
        let mut low: Option<f64> = None;
        let mut add = |p: [f64; 2]| {
            let y = self.m.apply(p)[1];
            low = Some(low.map_or(y, |l| l.max(y)));
        };
        let mix =
            |a: [f64; 2], b: [f64; 2], t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        let mut at = [0.0, 0.0];
        for seg in &self.path {
            match *seg {
                Seg::Move(p) | Seg::Line(p) => {
                    add(p);
                    at = p;
                }
                Seg::Quad(c, e) => {
                    for k in 1..=STEPS {
                        let t = f64::from(k) / f64::from(STEPS);
                        add(mix(mix(at, c, t), mix(c, e, t), t));
                    }
                    at = e;
                }
                Seg::Cubic(c1, c2, e) => {
                    for k in 1..=STEPS {
                        let t = f64::from(k) / f64::from(STEPS);
                        let (p, q, r) = (mix(at, c1, t), mix(c1, c2, t), mix(c2, e, t));
                        add(mix(mix(p, q, t), mix(q, r, t), t));
                    }
                    at = e;
                }
                Seg::Arc { c, r, a0, a1 } => {
                    let steps = (((a1 - a0).abs() / 0.1).ceil() as u32).clamp(1, 64);
                    for k in 0..=steps {
                        let a = a0 + (a1 - a0) * f64::from(k) / f64::from(steps);
                        at = [c[0] + r[0] * a.cos(), c[1] + r[1] * a.sin()];
                        add(at);
                    }
                }
                Seg::Close => {}
            }
        }
        low.map(|l| l + pad)
    }
}

/// One frame of the figure.
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    /// Frame time (s).
    pub t: f64,
    /// The part of the appearance.
    pub phase: Phase,
    /// The pose it was drawn from (figure units).
    pub pose: Pose,
    /// The hat tail angle (degrees).
    pub tail: f64,
    /// Snow flakes alive.
    pub particles: usize,
    /// Shapes in paint order: the shadow, the figure, the snow.
    pub shapes: Vec<Shape>,
    /// Top-left of the bitmap box in window points ([`BOX_PT`] large).
    pub box_pt: [f64; 2],
    /// How far the body is raised above its pose (figure units), so that its lowest point rests
    /// on the floor ([`Santa::lift`]); 0 while he stands and walks.
    pub lift: f64,
    /// How much he lies or sits on the ground rather than stands on it, `0..=1`
    /// ([`Santa::lying`]).
    pub lying: f64,
}

impl Figure {
    /// Bounds of every shape (window points), see [`Shape::bounds`].
    #[must_use]
    pub fn bounds(&self) -> Option<[f64; 4]> {
        self.shapes.iter().filter_map(Shape::bounds).reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
    }
}

/// Colours of the prototype (sRGB).
mod rgb {
    pub const LEG_B: [u8; 3] = [0x7c, 0x20, 0x1d];
    pub const LEG_F: [u8; 3] = [0xa0, 0x2a, 0x26];
    pub const FUR_B: [u8; 3] = [0xcf, 0xcb, 0xc2];
    pub const FUR: [u8; 3] = [0xf1, 0xee, 0xe8];
    pub const BOOT_B: [u8; 3] = [0x17, 0x14, 0x12];
    pub const BOOT_F: [u8; 3] = [0x26, 0x21, 0x1d];
    pub const ARM_B: [u8; 3] = [0x98, 0x27, 0x1f];
    pub const ARM_F: [u8; 3] = [0xb1, 0x2e, 0x28];
    pub const COAT: [u8; 3] = [0xc2, 0x33, 0x2d];
    pub const BELT: [u8; 3] = [0x22, 0x1d, 0x1a];
    pub const BUCKLE: [u8; 3] = [0xdf, 0xb0, 0x40];
    pub const HAIR: [u8; 3] = [0xe9, 0xe5, 0xdd];
    pub const SKIN: [u8; 3] = [0xee, 0xc4, 0xa0];
    pub const MOUSTACHE: [u8; 3] = [0xfb, 0xf9, 0xf4];
    pub const NOSE: [u8; 3] = [0xe2, 0xa0, 0x8c];
    pub const EYE: [u8; 3] = [0x2a, 0x24, 0x20];
    pub const POMPOM: [u8; 3] = [0xf6, 0xf3, 0xec];
    pub const SHADOW: [u8; 3] = [0, 0, 0];
}

/// The red of the coat (sRGB), for tests that look for it.
pub const COAT_RGB: [u8; 3] = rgb::COAT;

/// Collects the shapes in paint order.
struct Pen {
    shapes: Vec<Shape>,
}

impl Pen {
    fn fill(&mut self, m: Mat, path: Vec<Seg>, rgb: [u8; 3], alpha: f64) {
        self.shapes.push(Shape {
            paint: Paint::Fill,
            path,
            m,
            rgb,
            alpha,
        });
    }

    fn stroke(&mut self, m: Mat, path: Vec<Seg>, width: f64, rgb: [u8; 3]) {
        self.shapes.push(Shape {
            paint: Paint::Stroke { width },
            path,
            m,
            rgb,
            alpha: 1.0,
        });
    }
}

const QUARTER: f64 = PI / 2.0;

/// SVG `rect` with corner radius `r` (clamped to half the sides).
fn rrect(x: f64, y: f64, w: f64, h: f64, r: f64) -> Vec<Seg> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let arc = |cx: f64, cy: f64, a0: f64| Seg::Arc {
        c: [cx, cy],
        r: [r, r],
        a0,
        a1: a0 + QUARTER,
    };
    vec![
        Seg::Move([x + r, y]),
        Seg::Line([x + w - r, y]),
        arc(x + w - r, y + r, -QUARTER),
        Seg::Line([x + w, y + h - r]),
        arc(x + w - r, y + h - r, 0.0),
        Seg::Line([x + r, y + h]),
        arc(x + r, y + h - r, QUARTER),
        Seg::Line([x, y + r]),
        arc(x + r, y + r, PI),
        Seg::Close,
    ]
}

/// SVG `ellipse` (a `circle` with equal radii).
fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<Seg> {
    vec![
        Seg::Arc {
            c: [cx, cy],
            r: [rx, ry],
            a0: 0.0,
            a1: TAU,
        },
        Seg::Close,
    ]
}

/// The boot: `M-5,-5 h9.5 v4 q8,0.5 8,6 h-17.5 z`.
fn boot() -> Vec<Seg> {
    vec![
        Seg::Move([-5.0, -5.0]),
        Seg::Line([4.5, -5.0]),
        Seg::Line([4.5, -1.0]),
        Seg::Quad([12.5, -0.5], [12.5, 5.0]),
        Seg::Line([-5.0, 5.0]),
        Seg::Close,
    ]
}

/// Colours of one limb: cloth, fur band and boot (unused by the arms).
struct Limb {
    cloth: [u8; 3],
    fur: [u8; 3],
    boot: [u8; 3],
}

/// One leg: thigh, shin with the fur band, boot (groups `hF`/`hB`, `kF`/`kB`, `fF`/`fB`).
fn leg(pen: &mut Pen, root: Mat, ang: [f64; 3], c: &Limb) {
    let hip = root.rotate(-ang[0]);
    pen.fill(hip, rrect(-5.0, -3.0, 10.0, 25.0, 5.0), c.cloth, 1.0);
    let knee = hip.translate(0.0, 20.0).rotate(ang[1]);
    pen.fill(knee, rrect(-4.5, -3.0, 9.0, 22.0, 4.5), c.cloth, 1.0);
    pen.fill(knee, rrect(-5.2, 11.0, 10.4, 4.0, 2.0), c.fur, 1.0);
    let foot = knee.translate(0.0, 20.0).rotate(ang[2]);
    pen.fill(foot, boot(), c.boot, 1.0);
}

/// One arm: upper arm, forearm with the cuff and the mitten (groups `sF`/`sB`, `eF`/`eB`).
fn arm(pen: &mut Pen, torso: Mat, ang: [f64; 2], c: &Limb) {
    let sh = torso.translate(0.0, -32.0).rotate(-ang[0]);
    pen.fill(sh, rrect(-4.5, -4.0, 9.0, 22.0, 4.5), c.cloth, 1.0);
    let el = sh.translate(0.0, 17.0).rotate(-ang[1]);
    pen.fill(el, rrect(-4.0, -3.0, 8.0, 16.0, 4.0), c.cloth, 1.0);
    pen.fill(el, rrect(-4.6, 9.5, 9.2, 4.0, 2.0), c.fur, 1.0);
    pen.fill(el, ellipse(0.0, 16.0, 4.0, 4.0), c.fur, 1.0);
}

/// The head with the beard, the face and the hat (group `hd`).
fn head(pen: &mut Pen, torso: Mat, p: &Pose, tail: f64) {
    let hd = torso.translate(0.0, -38.0).rotate(p[j::HEAD]);
    pen.fill(hd, ellipse(-5.0, -7.0, 6.0, 6.0), rgb::HAIR, 1.0);
    pen.fill(hd, ellipse(1.0, -10.0, 9.0, 9.0), rgb::SKIN, 1.0);
    pen.fill(
        hd,
        vec![
            Seg::Move([-3.0, -9.0]),
            Seg::Cubic([-6.0, 2.0], [-2.0, 12.0], [6.0, 13.0]),
            Seg::Cubic([12.0, 12.0], [13.0, 2.0], [11.0, -6.0]),
            Seg::Cubic([9.0, -5.0], [7.0, -6.0], [6.0, -8.0]),
            Seg::Cubic([3.0, -6.0], [0.0, -7.0], [-3.0, -9.0]),
            Seg::Close,
        ],
        rgb::FUR,
        1.0,
    );
    pen.fill(hd, ellipse(8.6, -6.4, 4.0, 2.0), rgb::MOUSTACHE, 1.0);
    pen.fill(hd, ellipse(10.8, -10.0, 2.1, 2.1), rgb::NOSE, 1.0);
    let ry = 1.2 * clamp(p[j::EYE], 0.12, 1.0);
    pen.fill(hd, ellipse(6.0, -12.6, 1.1, ry), rgb::EYE, 1.0);
    let ht = hd.translate(1.0, -17.0).rotate(p[j::HAT]);
    let tl = ht.translate(5.0, -15.0).rotate(tail);
    pen.fill(
        tl,
        vec![
            Seg::Move([2.0, -2.0]),
            Seg::Cubic([-4.0, -7.0], [-12.0, -4.0], [-15.0, 2.0]),
            Seg::Line([-11.0, 4.0]),
            Seg::Cubic([-9.0, 1.0], [-4.0, 0.0], [1.0, 3.0]),
            Seg::Close,
        ],
        rgb::COAT,
        1.0,
    );
    pen.fill(tl, ellipse(-14.0, 4.0, 3.6, 3.6), rgb::POMPOM, 1.0);
    pen.fill(
        ht,
        vec![
            Seg::Move([-9.0, -1.0]),
            Seg::Cubic([-8.0, -14.0], [0.0, -20.0], [8.0, -17.0]),
            Seg::Line([9.5, -1.0]),
            Seg::Close,
        ],
        rgb::COAT,
        1.0,
    );
    pen.fill(ht, rrect(-10.0, -3.5, 20.0, 6.5, 3.2), rgb::POMPOM, 1.0);
}

/// The torso: back arm, coat with the fur trim, belt, buckle and hem, head, front arm
/// (group `to`, `rotate(torso) scale(1, sq)`).
fn torso(pen: &mut Pen, root: Mat, p: &Pose, tail: f64) {
    let to = root.rotate(p[j::TORSO]).scale(1.0, p[j::SQ]);
    let back = Limb {
        cloth: rgb::ARM_B,
        fur: rgb::FUR_B,
        boot: rgb::BOOT_B,
    };
    arm(pen, to, [p[j::SH_B], p[j::EL_B]], &back);
    pen.fill(
        to,
        vec![
            Seg::Move([-9.0, 4.0]),
            Seg::Line([-9.0, -28.0]),
            Seg::Quad([-9.0, -38.0], [0.0, -38.0]),
            Seg::Quad([9.0, -38.0], [10.0, -28.0]),
            Seg::Quad([14.5, -14.0], [11.5, 4.0]),
            Seg::Close,
        ],
        rgb::COAT,
        1.0,
    );
    pen.stroke(
        to,
        vec![
            Seg::Move([10.2, -30.0]),
            Seg::Quad([14.0, -14.0], [11.6, 2.0]),
        ],
        2.6,
        rgb::FUR,
    );
    pen.fill(
        to,
        vec![
            Seg::Move([-9.0, -14.0]),
            Seg::Line([12.6, -14.0]),
            Seg::Line([12.4, -9.5]),
            Seg::Line([-9.0, -9.5]),
            Seg::Close,
        ],
        rgb::BELT,
        1.0,
    );
    pen.stroke(to, rrect(7.0, -15.0, 5.0, 6.5, 1.0), 1.4, rgb::BUCKLE);
    pen.fill(
        to,
        vec![
            Seg::Move([-10.0, 1.0]),
            Seg::Line([12.0, 1.0]),
            Seg::Arc {
                c: [12.0, 3.6],
                r: [2.6, 2.6],
                a0: -QUARTER,
                a1: QUARTER,
            },
            Seg::Line([-10.0, 6.2]),
            Seg::Arc {
                c: [-10.0, 3.6],
                r: [2.6, 2.6],
                a0: QUARTER,
                a1: 3.0 * QUARTER,
            },
            Seg::Close,
        ],
        rgb::FUR,
        1.0,
    );
    head(pen, to, p, tail);
    let front = Limb {
        cloth: rgb::ARM_F,
        fur: rgb::FUR,
        boot: rgb::BOOT_F,
    };
    arm(pen, to, [p[j::SH_F], p[j::EL_F]], &front);
}

/// The shapes of pose `p` with the hat tail at `tail` and the snow `parts`, under `base`
/// (figure units to window points), in the prototype's paint order.
/// The shadow and the snow are drawn on the floor; the body `lift` figure units above its pose.
fn draw(base: Mat, p: &Pose, tail: f64, parts: &[Particle], lift: f64) -> Vec<Shape> {
    let mut pen = Pen { shapes: Vec::new() };
    // The shadow on the floor, darker as he comes close to it.
    let lean = (p[j::ROT] + p[j::TORSO]).to_radians().sin();
    let shade = 0.32 * clamp(1.0 - (-p[j::Y] - 9.0) / 200.0, 0.0, 1.0);
    if shade > 0.0 {
        pen.fill(
            base,
            ellipse(p[j::X] + 18.0 * lean, 0.5, 13.0 + 22.0 * lean.abs(), 2.6),
            rgb::SHADOW,
            shade,
        );
    }
    let root = base.translate(p[j::X], p[j::Y] - lift).rotate(p[j::ROT]);
    let back = Limb {
        cloth: rgb::LEG_B,
        fur: rgb::FUR_B,
        boot: rgb::BOOT_B,
    };
    leg(&mut pen, root, [p[j::HIP_B], p[j::KN_B], p[j::FT_B]], &back);
    let front = Limb {
        cloth: rgb::LEG_F,
        fur: rgb::FUR,
        boot: rgb::BOOT_F,
    };
    leg(
        &mut pen,
        root,
        [p[j::HIP_F], p[j::KN_F], p[j::FT_F]],
        &front,
    );
    torso(&mut pen, root, p, tail);
    for q in parts {
        pen.fill(base, ellipse(q.x, q.y, q.r, q.r), rgb::FUR, 0.85 * q.life);
    }
    pen.shapes
}

/// Top-left of the bitmap box (figure units) for the hip at `(x, y)`: it follows him in x once
/// he walks off and in y while he falls, and keeps the floor and the landing snow inside
/// while he is on the ground.
fn box_origin(x: f64, y: f64) -> [f64; 2] {
    let cx = (XL - 15.0).max(x - 60.0);
    let bottom = BOX_BELOW.min(y + BOX_BELOW_HIP);
    [
        cx - BOX_LEFT - MARGIN_PT / SCALE,
        bottom + MARGIN_PT / SCALE - BOX_PT[1] / SCALE,
    ]
}

// ---- standing on the snow ------------------------------------------------------------------

/// Where he lies after the landing, relative to the sheet's right edge (pt): the snow under
/// this span is his landing target while he falls.
const LYING_SPAN: [f64; 2] = [-250.0, -115.0];

impl Figure {
    /// The horizontal span (window pt) of the snow he stands, lies or lands on: while he falls,
    /// the place he will lie at; afterwards the bounds of his body (without the shadow and the
    /// flakes), so the average over it does not jump from one snow column to the next.
    #[must_use]
    pub fn ground_span(&self, anchor: &Anchor) -> [f64; 2] {
        if self.phase == Phase::Fall {
            return LYING_SPAN.map(|d| anchor.right + d);
        }
        self.body_span()
            .unwrap_or(LYING_SPAN.map(|d| anchor.right + d))
    }

    /// The horizontal span (window pt) of his body as it is drawn, without the shadow and the
    /// flakes.
    #[must_use]
    pub fn body_span(&self) -> Option<[f64; 2]> {
        let body = &self.shapes[..self.shapes.len().saturating_sub(self.particles)];
        body.iter()
            .filter(|s| s.rgb != rgb::SHADOW)
            .filter_map(Shape::bounds)
            .fold(None, |acc: Option<[f64; 2]>, b| {
                Some(acc.map_or([b[0], b[2]], |a| [a[0].min(b[0]), a[1].max(b[2])]))
            })
    }

    /// The horizontal span (window pt) he takes up on the ground, for whatever must keep out of
    /// his way: the place he will lie at while he is in the air, joined with his body.
    #[must_use]
    pub fn way_span(&self, anchor: &Anchor) -> [f64; 2] {
        let body = self.body_span();
        if self.phase == Phase::Fall {
            let l = landing_span(anchor);
            return body.map_or(l, |b| [l[0].min(b[0]), l[1].max(b[1])]);
        }
        body.unwrap_or_else(|| landing_span(anchor))
    }
}

/// The span (window pt) he lands and lies on at `anchor`.
#[must_use]
pub fn landing_span(anchor: &Anchor) -> [f64; 2] {
    LYING_SPAN.map(|d| anchor.right + d)
}

/// Does he stand on the weather's snow? `depth` is the snow height under him (pt) and
/// `area_bottom` the bottom edge of the area the snow lies on (window pt): there is snow and its
/// surface is not below his own sheet (a pane that does not reach the bottom).
#[must_use]
pub fn on_snow(anchor: &Anchor, depth: f64, area_bottom: f64) -> bool {
    depth.is_finite()
        && area_bottom.is_finite()
        && depth > 0.0
        && area_bottom - depth <= anchor.bottom
}

/// How deep he presses into snow `depth` pt deep (pt): a boot print ([`PRINT_BOOT`]) while he
/// stands, his body's dent ([`PRINT_BODY`]) while he lies or sits (`lying`, `0..=1`), and
/// never more than half the snow.
#[must_use]
pub fn snow_sink(depth: f64, lying: f64) -> f64 {
    if !(depth.is_finite() && depth > 0.0) {
        return 0.0;
    }
    let print = PRINT_BOOT + (PRINT_BODY - PRINT_BOOT) * clamp(lying, 0.0, 1.0);
    print.min(0.5 * depth)
}

/// The shift (pt, negative: up) that puts his ground on the weather's snow: `depth` is the mean
/// snow height under him without his own prints (pt), `area_bottom` the bottom edge of the area
/// the snow lies on (window pt), `lying` how much he lies ([`Figure::lying`]). He rests on the
/// bottom of the print he presses, [`snow_sink`] below the surface. No snow, or a surface below
/// his own sheet (a pane that does not reach the bottom), leaves him on his sheet's bottom
/// edge (0).
#[must_use]
pub fn snow_floor(anchor: &Anchor, depth: f64, area_bottom: f64, lying: f64) -> f64 {
    if !on_snow(anchor, depth, area_bottom) {
        return 0.0;
    }
    (area_bottom - (depth - snow_sink(depth, lying)) - anchor.bottom).min(0.0)
}

// ---- what he leaves in the snow -------------------------------------------------------------

/// Depth of a boot print in the weather's snow (pt).
pub const PRINT_BOOT: f64 = 3.5;
/// Depth of the dent his body leaves where he lay (pt).
pub const PRINT_BODY: f64 = 5.0;
/// Heel and toe ends of the sole in the boot's own coordinates: the bottom edge of [`boot`].
const SOLE: [[f64; 2]; 2] = [[-5.0, 5.0], [12.5, 5.0]];
/// A sole is planted while both its ends are within this of the floor line (pt).
const PLANT_TOL: f64 = 0.25;
/// A sole has lifted off once its lowest point is this far above the floor line (pt).
const LIFT_TOL: f64 = 0.6;
/// He lies on his back while the body rotation is below this (degrees; -90 is flat).
const LYING_ROT: f64 = -45.0;

/// The sole of one boot at a frame: its heel and toe ends, x in window pt and y in pt below
/// the floor line (negative: above it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sole {
    /// Heel end.
    pub heel: [f64; 2],
    /// Toe end.
    pub toe: [f64; 2],
}

impl Sole {
    /// The sole of the leg with the joint angles `ang` under `root` (the body's transform), as
    /// [`leg`] places the boot; `floor` is the floor line (window pt).
    fn of(root: Mat, ang: [f64; 3], floor: f64) -> Self {
        let foot = root
            .rotate(-ang[0])
            .translate(0.0, 20.0)
            .rotate(ang[1])
            .translate(0.0, 20.0)
            .rotate(ang[2]);
        let [heel, toe] = SOLE.map(|p| {
            let q = foot.apply(p);
            [q[0], q[1] - floor]
        });
        Self { heel, toe }
    }

    /// It stands flat on the floor.
    #[must_use]
    pub fn planted(&self) -> bool {
        self.heel[1].abs() <= PLANT_TOL && self.toe[1].abs() <= PLANT_TOL
    }

    /// The whole sole is off the floor.
    #[must_use]
    pub fn lifted(&self) -> bool {
        self.heel[1].max(self.toe[1]) < -LIFT_TOL
    }

    /// Its horizontal span (window pt): the sole's length while planted.
    #[must_use]
    pub fn span(&self) -> [f64; 2] {
        [self.heel[0].min(self.toe[0]), self.heel[0].max(self.toe[0])]
    }
}

/// What touches the ground at one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    /// The soles of the near (front) and the far (back) boot.
    pub soles: [Sole; 2],
    /// The span (window pt) of his body while he lies on his back; `None` otherwise.
    pub body: Option<[f64; 2]>,
}

impl Figure {
    /// Where he touches the ground in this frame: the soles from the pose (the boots as they
    /// are drawn) and, while he lies on his back, the bounds of his body.
    #[must_use]
    pub fn contact(&self, anchor: &Anchor) -> Contact {
        let p = &self.pose;
        let root = anchor
            .base()
            .translate(p[j::X], p[j::Y] - self.lift)
            .rotate(p[j::ROT]);
        let floor = anchor.bottom;
        let lying = self.phase == Phase::Ground && p[j::ROT] < LYING_ROT;
        Contact {
            soles: [
                Sole::of(root, [p[j::HIP_F], p[j::KN_F], p[j::FT_F]], floor),
                Sole::of(root, [p[j::HIP_B], p[j::KN_B], p[j::FT_B]], floor),
            ],
            body: lying.then(|| self.ground_span(anchor)),
        }
    }
}

/// One appearance: the motion for its anchor and the simulated state of the latest frame
/// (stepping forward reuses it; an earlier frame simulates again from `T = 0`).
#[derive(Debug, Clone)]
pub struct Santa {
    anchor: Anchor,
    motion: Motion,
    sim: Sim,
    /// Per frame: the body's lift and how much he lies ([`Santa::lift`]); built on first use.
    ground: Option<Vec<[f64; 2]>>,
}

/// The lowest point of the body counts as touching the floor when it is this far below the
/// floor line (figure units).
const TOUCH: f64 = 0.05;
/// A stretch of frames without a touch between two touches is a bounce (he is in the air) when
/// it is at most this long.
const BOUNCE_FRAMES: usize = 12;
/// He lies or sits while the body is lifted at least this much (figure units); below it he is
/// getting onto his feet.
const LYING_LIFT: f64 = 3.0;

/// The lift of the body and how much he lies, per frame, for the motion drawn at `anchor`.
///
/// The pose puts the soles on the floor line, but the lying body below it (the prototype's
/// soft ground). The lift of a frame is how far the lowest point of the body is below the
/// floor line in that frame, so the body rests on the floor with that point; it follows from
/// the frames alone. Through a bounce (no touch between two touches) it is interpolated; from
/// the first step on it is 0: flat soles stand on the floor line and a toe dips below it at
/// push-off.
fn ground_table(anchor: &Anchor, motion: &Motion) -> Vec<[f64; 2]> {
    let walk = ((motion.fall.tf + GROUND) * FPS).ceil().max(0.0) as usize;
    let walk = walk.min(FRAMES as usize);
    let base = anchor.base();
    let mut sim = Sim::new(motion);
    let mut lift = vec![0.0; FRAMES as usize];
    let mut touches = Vec::new();
    for (n, l) in lift.iter_mut().enumerate().take(walk) {
        while sim.steps < n as u64 * u64::from(SUBSTEPS) {
            sim.step(motion);
        }
        let p = motion.pose(frame_time(n as u32));
        // Far above the floor nothing can touch it (the figure is under 150 units long).
        if p[j::Y] < -150.0 {
            continue;
        }
        let low = draw(base, &p, sim.tail, &[], 0.0)
            .iter()
            .filter(|s| s.rgb != rgb::SHADOW)
            .filter_map(Shape::low)
            .fold(f64::NEG_INFINITY, f64::max);
        let below = (low - anchor.bottom) / SCALE;
        if below > TOUCH {
            *l = below;
            touches.push(n);
        }
    }
    for w in touches.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b - a > 1 && b - a <= BOUNCE_FRAMES {
            for k in a + 1..b {
                let u = smooth((k - a) as f64 / (b - a) as f64);
                lift[k] = lift[a] + (lift[b] - lift[a]) * u;
            }
        }
    }
    // He lies (or sits) until the lift last drops below `LYING_LIFT`, then gets onto his feet
    // by the frame the body no longer touches the floor.
    let last = touches.last().copied().unwrap_or(0);
    let down = (0..=last).rev().find(|&n| lift[n] >= LYING_LIFT);
    (0..FRAMES as usize)
        .map(|n| {
            let lying = match down {
                Some(d) if n <= d => 1.0,
                Some(d) if n <= last => 1.0 - smooth((n - d) as f64 / (last + 1 - d) as f64),
                _ => 0.0,
            };
            [lift[n], lying]
        })
        .collect()
}

impl Santa {
    /// The appearance drawn at `anchor`.
    #[must_use]
    pub fn new(anchor: Anchor) -> Self {
        let motion = Motion::new(anchor.fall());
        let sim = Sim::new(&motion);
        Self {
            anchor,
            motion,
            sim,
            ground: None,
        }
    }

    fn ground(&mut self, n: u32) -> [f64; 2] {
        let (anchor, motion) = (&self.anchor, &self.motion);
        self.ground
            .get_or_insert_with(|| ground_table(anchor, motion))
            .get(n as usize)
            .copied()
            .unwrap_or([0.0; 2])
    }

    /// How far the body is raised above its pose in frame `n` (figure units): its lowest point
    /// rests on the floor while he lands, lies and sits up; 0 while he stands and walks.
    pub fn lift(&mut self, n: u32) -> f64 {
        self.ground(n)[0]
    }

    /// How much he lies or sits on the ground in frame `n`: 1 from the fall until he starts to
    /// get onto his feet, then smoothly 0 by the time he stands.
    pub fn lying(&mut self, n: u32) -> f64 {
        self.ground(n)[1]
    }

    /// Where it is drawn.
    #[must_use]
    pub fn anchor(&self) -> Anchor {
        self.anchor
    }

    /// Its motion.
    #[must_use]
    pub fn motion(&self) -> &Motion {
        &self.motion
    }

    /// Frame `n` (`T = n / 24`); `None` past the last frame.
    pub fn frame(&mut self, n: u32) -> Option<Figure> {
        if n >= FRAMES {
            return None;
        }
        let steps = u64::from(n) * u64::from(SUBSTEPS);
        if self.sim.steps > steps {
            self.sim = Sim::new(&self.motion);
        }
        while self.sim.steps < steps {
            self.sim.step(&self.motion);
        }
        let [lift, lying] = self.ground(n);
        let t = frame_time(n);
        let p = self.motion.pose(t);
        let base = self.anchor.base();
        let o = box_origin(p[j::X], p[j::Y] - lift);
        Some(Figure {
            t,
            phase: phase(t),
            pose: p,
            tail: self.sim.tail,
            particles: self.sim.parts.len(),
            shapes: draw(base, &p, self.sim.tail, &self.sim.parts, lift),
            box_pt: base.apply(o),
            lift,
            lying,
        })
    }
}

/// Frame `n` of a fresh appearance at `anchor` (simulated from `T = 0`).
#[must_use]
pub fn frame(n: u32, anchor: Anchor) -> Option<Figure> {
    Santa::new(anchor).frame(n)
}

// ---------------------------------------------------------------------------------------
// Where he may appear (FR-WAN-3).

/// Panes narrower than this (pt) never qualify.
pub const MIN_PANE_WIDTH: f64 = 300.0;
/// Highest `light * vignette` allowed at any sample of the landing box.
pub const MAX_LIGHT: f32 = 0.25;
/// Samples per axis of the check grid.
pub const GRID: u32 = 6;

/// The landing box `[x0, y0, x1, y1]` in points for the sheet edges `(right, bottom)`: where he
/// lies, gets up and stands.
#[must_use]
pub fn standing_box(right: f64, bottom: f64) -> [f64; 4] {
    [right - 250.0, bottom - 126.0, right - 125.0, bottom]
}

/// FR-WAN-3: is the unlit right area of a pane wide enough?
///
/// `lamp_on` is the lamp's on state (`LampField::on`): with the lamp off the check fails whatever
/// `light` returns, because the user's vignette can still darken the corner. `pane_w` is the pane
/// sheet width (pt), `right` / `bottom` its right and bottom edges (pt, window coordinates),
/// `scale` the device scale. `light` returns `L = light * vignette` (before
/// the bottom-model floor, unflickered, at the lamp pose of the moment) for a point in window
/// device px; it must return 1.0 while the lamp is off, which fails the check (there is no dark
/// corner). True when every sample of the `GRID` x `GRID` grid over [`standing_box`] has
/// `L <= MAX_LIGHT`; false for a pane narrower than [`MIN_PANE_WIDTH`].
#[must_use]
pub fn unlit_ok(
    lamp_on: bool,
    pane_w: f64,
    right: f64,
    bottom: f64,
    scale: f64,
    light: impl Fn([f32; 2]) -> f32,
) -> bool {
    let area = standing_box(right, bottom);
    area_unlit(lamp_on, pane_w, MIN_PANE_WIDTH, area, scale, light)
}

/// [`unlit_ok`] for the `area` (pt) somebody needs unlit and the least width `min_w` (pt) of the
/// pane they come to (FR-VIS-5).
#[must_use]
pub fn area_unlit(
    lamp_on: bool,
    pane_w: f64,
    min_w: f64,
    [x0, y0, x1, y1]: [f64; 4],
    scale: f64,
    light: impl Fn([f32; 2]) -> f32,
) -> bool {
    if !lamp_on || pane_w.is_nan() || pane_w < min_w {
        return false;
    }
    let step = f64::from(GRID - 1);
    (0..GRID).all(|j| {
        let y = y0 + (y1 - y0) * f64::from(j) / step;
        (0..GRID).all(|i| {
            let x = x0 + (x1 - x0) * f64::from(i) / step;
            light([(x * scale) as f32, (y * scale) as f32]) <= MAX_LIGHT
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::geometry::Geometry;
    use crate::model::lamp::{LampField, LampPose, LightState};
    use crate::model::look::Look;
    use std::fmt::Write as _;

    const A: Anchor = Anchor {
        right: 800.0,
        bottom: 600.0,
        top: 40.0,
    };

    /// The floor line of `A` (pt): the sheet's bottom edge.
    const FLOOR_Y: f64 = 600.0;

    fn union(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    }

    /// Bounds of the figure itself and its snow, without the floor shadow.
    fn body(f: &Figure) -> [f64; 4] {
        f.shapes
            .iter()
            .filter(|s| s.rgb != rgb::SHADOW)
            .filter_map(Shape::bounds)
            .reduce(union)
            .expect("shapes")
    }

    fn hip(f: &Figure) -> [f64; 2] {
        A.base().apply([f.pose[j::X], f.pose[j::Y]])
    }

    fn n_of(t: f64) -> u32 {
        (t * FPS).round() as u32
    }

    #[test]
    fn wan_frame_timing() {
        assert_eq!(FRAMES, (DURATION * FPS).ceil() as u32);
        assert!((DURATION - (FALL + GROUND + WALK)).abs() < 1e-12);
        assert!((1.1..=1.3).contains(&FALL));
        assert_eq!(frame_at(-0.1), None);
        assert_eq!(frame_at(0.0), Some(0));
        assert_eq!(frame_at(1.0 / 24.0), Some(1));
        assert_eq!(frame_at(DURATION - 1e-6), Some(FRAMES - 1));
        assert_eq!(frame_at(DURATION), None);
        assert!(frame(FRAMES - 1, A).is_some());
        assert!(frame(FRAMES, A).is_none());
    }

    #[test]
    fn wan_season_months() {
        let winter: Vec<u32> = (1..=12).filter(|&m| in_season(m)).collect();
        assert_eq!(winter, vec![1, 2, 12]);
        assert!(!in_season(0) && !in_season(13));
    }

    #[test]
    fn wan_timeline_phases_and_poses() {
        let mut s = Santa::new(A);
        // T = 0: he is entirely above the sheet's top edge.
        let f = s.frame(0).expect("frame");
        assert_eq!(f.phase, Phase::Fall);
        assert!(body(&f)[3] < A.top, "{:?}", body(&f));
        // The fall takes FALL seconds and lands at R - 160 on the floor.
        let land = (FALL * FPS).ceil() as u32;
        assert_eq!(s.frame(land - 1).expect("frame").phase, Phase::Fall);
        let f = s.frame(land).expect("frame");
        assert_eq!(f.phase, Phase::Ground);
        let h = hip(&f);
        assert!(
            (h[0] - (A.right - LAND_X)).abs() < 0.5,
            "landing x {}",
            h[0]
        );
        assert!(
            (h[1] - (FLOOR_Y + LAND_Y)).abs() < 1.0,
            "landing y {}",
            h[1]
        );
        // Lying on his back one second later: flat, on the floor, head to the left.
        let f = s.frame(n_of(FALL + 1.0)).expect("frame");
        assert!((f.pose[j::ROT] + 90.0).abs() < 1.0);
        let b = body(&f);
        // (The bounds overshoot his curves by about a point.)
        assert!(b[3] - b[1] < 50.0 && (b[3] - FLOOR_Y).abs() < 1.2, "{b:?}");
        assert!(b[0] < A.right - 230.0, "head to the left: {b:?}");
        // Sitting up at 3.3 s on the ground.
        let f = s.frame(n_of(FALL + 3.3)).expect("frame");
        assert!((f.pose[j::TORSO] - 98.0).abs() < 1.0);
        // Standing at 5 s: about 120 pt from sole to hat top, soles on the floor.
        let f = s.frame(n_of(FALL + 5.0)).expect("frame");
        let b = body(&f);
        assert!(
            (112.0..=128.0).contains(&(b[3] - b[1])),
            "height {}",
            b[3] - b[1]
        );
        assert!((b[3] - FLOOR_Y).abs() < 1.5, "soles {}", b[3] - FLOOR_Y);
        assert!((hip(&f)[0] - (A.right - LAND_X + 15.0)).abs() < 0.5);
        // Dusting off: the front forearm swings between 80 and 125 degrees.
        let el: Vec<f64> = (n_of(FALL + 5.45)..n_of(FALL + 6.3))
            .map(|n| s.frame(n).expect("frame").pose[j::EL_F])
            .collect();
        let (lo, hi) = el
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(lo < 85.0 && hi > 120.0, "{lo}..{hi}");
        // The hat sits askew until he straightens it (7.35 .. 7.55 s on the ground; the keys
        // overshoot a little and settle by 7.75 s).
        assert!((s.frame(n_of(FALL + 7.0)).expect("f").pose[j::HAT] + 28.0).abs() < 0.5);
        assert!(s.frame(n_of(FALL + 8.0)).expect("f").pose[j::HAT].abs() < 1e-9);
        // Walking out: the hip moves right, ever faster at first, then at 50 pt/s.
        let w0 = n_of(FALL + GROUND + 0.5);
        let xs: Vec<f64> = (w0..w0 + 48)
            .map(|n| hip(&s.frame(n).expect("frame"))[0])
            .collect();
        assert!(xs.windows(2).all(|w| w[1] > w[0]));
        let f = s.frame(n_of(FALL + GROUND + 2.0)).expect("frame");
        assert_eq!(f.phase, Phase::Walk);
        // The last frame: he is past the sheet's right edge.
        let f = s.frame(FRAMES - 1).expect("frame");
        assert!(body(&f)[0] > A.right, "{:?}", body(&f));
    }

    #[test]
    fn wan_fall_time_is_fixed_whatever_the_pane_height() {
        for top in [-400.0, 0.0, 40.0, 300.0, 520.0] {
            let a = Anchor { top, ..A };
            let mut s = Santa::new(a);
            let land = (FALL * FPS).ceil() as u32;
            assert_eq!(s.frame(land - 1).expect("f").phase, Phase::Fall);
            let f = s.frame(land).expect("f");
            let h = a.base().apply([f.pose[j::X], f.pose[j::Y]]);
            assert!((h[1] - (FLOOR_Y + LAND_Y)).abs() < 1.0, "top {top}: {h:?}");
            // He starts above the top edge (or at least MIN_DROP above the landing).
            let f0 = s.frame(0).expect("f");
            let h0 = a.base().apply([f0.pose[j::X], f0.pose[j::Y]]);
            assert!(h0[1] <= (top - START_ABOVE).max(f64::MIN) + 1e-9 || top > 500.0);
            assert!(h0[1] <= FLOOR_Y + LAND_Y - MIN_DROP + 1e-9);
        }
    }

    #[test]
    fn wan_box_contains_every_frame() {
        // Everything but the floor shadow of the fall lies inside the box with a margin, and
        // the box follows him: down while he falls, right while he walks.
        let mut s = Santa::new(A);
        let mut boxes = Vec::new();
        for n in 0..FRAMES {
            let f = s.frame(n).expect("frame");
            for sh in &f.shapes {
                if f.phase == Phase::Fall && sh.rgb == rgb::SHADOW {
                    continue;
                }
                let b = sh.bounds().expect("bounds");
                let (x0, y0) = (f.box_pt[0], f.box_pt[1]);
                let (x1, y1) = (x0 + BOX_PT[0], y0 + BOX_PT[1]);
                assert!(
                    b[0] >= x0 + 1.0 && b[1] >= y0 + 1.0 && b[2] <= x1 - 1.0 && b[3] <= y1 - 1.0,
                    "frame {n}: {b:?} outside the box {:?}",
                    f.box_pt
                );
            }
            boxes.push(f.box_pt);
        }
        assert!(
            boxes[0][1] < A.top - BOX_PT[1] + 20.0,
            "starts above the sheet"
        );
        let land = (FALL * FPS).ceil() as usize;
        assert!(boxes[..land].windows(2).all(|w| w[1][1] >= w[0][1]));
        assert!(boxes[FRAMES as usize - 1][0] > boxes[land][0] + 100.0);
    }

    #[test]
    fn wan_snow_particles() {
        let mut s = Santa::new(A);
        let land = (FALL * FPS).ceil() as u32;
        assert_eq!(s.frame(land - 1).expect("f").particles, 0);
        assert_eq!(s.frame(land).expect("f").particles, 26, "the landing puff");
        // The puff has settled and faded before he sits up.
        assert_eq!(s.frame(n_of(FALL + 3.5)).expect("f").particles, 0);
        // Dusting off sheds flakes from the hand.
        let dust = s.frame(n_of(FALL + 7.1)).expect("f").particles;
        assert!(dust >= 15, "{dust} flakes");
        // All gone well before the end.
        assert_eq!(s.frame(n_of(FALL + GROUND + 2.0)).expect("f").particles, 0);
        assert_eq!(s.frame(FRAMES - 1).expect("f").particles, 0);
    }

    #[test]
    fn wan_hat_tail_swings() {
        let mut s = Santa::new(A);
        let tails: Vec<f64> = (0..FRAMES).map(|n| s.frame(n).expect("f").tail).collect();
        assert!(tails.iter().all(|t| t.is_finite() && t.abs() < 200.0));
        // Streaming up while he falls, hanging back while he walks.
        assert!(tails[n_of(FALL - 0.1) as usize] > 80.0);
        assert!(tails[n_of(FALL + GROUND + 2.0) as usize] < -20.0);
    }

    #[test]
    fn wan_coat_is_red() {
        let f = frame(n_of(FALL + 5.0), A).expect("frame");
        let red = f.shapes.iter().filter(|s| s.rgb == COAT_RGB).count();
        assert!(red >= 3, "coat, hat and tail: {red}");
        assert!(f.shapes.iter().all(|s| (0.0..=1.0).contains(&s.alpha)));
    }

    fn summary(f: &Figure) -> String {
        let mut s = format!(
            "t={:.4} {:?} tail={:.3} snow={} shapes={} box=[{:.2}, {:.2}]\n  pose",
            f.t,
            f.phase,
            f.tail,
            f.particles,
            f.shapes.len(),
            f.box_pt[0],
            f.box_pt[1]
        );
        for v in f.pose.0 {
            let _ = write!(s, " {v:.3}");
        }
        let b = f.bounds().expect("bounds");
        let _ = write!(
            s,
            "\n  bounds [{:.2}, {:.2}, {:.2}, {:.2}]\n",
            b[0], b[1], b[2], b[3]
        );
        s
    }

    #[test]
    fn wan_frames_deterministic() {
        let frames = [12, 29, 60, 100, 150, 175, 200, 230, 270, 314];
        let mut out = String::new();
        for &n in &frames {
            let _ = writeln!(out, "frame {n}");
            out.push_str(&summary(&frame(n, A).expect("frame")));
        }
        insta::assert_snapshot!(out);
        // The cached appearance equals a fresh one at every frame, in order, skipping frames
        // (load) and going back.
        let mut s = Santa::new(A);
        for n in 0..FRAMES {
            assert_eq!(s.frame(n), frame(n, A), "frame {n}");
        }
        let mut s = Santa::new(A);
        for n in [0, 7, 8, 30, 31, 200, 100, 314, 3] {
            assert_eq!(s.frame(n), frame(n, A), "frame {n}");
        }
    }

    #[test]
    fn wan_nothing_of_him_is_below_the_floor() {
        // Whatever touches the ground rests on it, in every frame, for a tall and a short pane
        // (the short one touches down a frame early).
        let short = Anchor {
            right: 500.0,
            bottom: 300.0,
            top: 100.0,
        };
        for a in [A, short] {
            let mut s = Santa::new(a);
            let (mut lifts, mut lyings) = (Vec::new(), Vec::new());
            let mut touched = 0;
            for n in 0..FRAMES {
                let f = s.frame(n).expect("frame");
                let low = f.shapes[..f.shapes.len() - f.particles]
                    .iter()
                    .filter(|sh| sh.rgb != rgb::SHADOW)
                    .filter_map(Shape::low)
                    .fold(f64::MIN, f64::max);
                let below = low - a.bottom;
                if f.phase == Phase::Walk {
                    // Flat soles stand on the line; a toe dips below it at push-off.
                    assert!(f.lift == 0.0 && below < 2.6, "frame {n}: {below}");
                } else {
                    assert!(below < TOUCH + 1e-9, "frame {n}: {below} below the floor");
                }
                if f.lift > 0.0 && below.abs() < 1e-9 {
                    touched += 1;
                }
                // The shadow and the snow he threw up stay on the floor.
                let shadow = f.shapes.iter().find(|sh| sh.rgb == rgb::SHADOW);
                if let Some(b) = shadow.and_then(Shape::bounds) {
                    assert!((b[3] - (a.bottom + 3.1)).abs() < 1e-6, "frame {n}: {b:?}");
                }
                for sh in &f.shapes[f.shapes.len() - f.particles..] {
                    let b = sh.bounds().expect("bounds");
                    assert!(b[3] <= a.bottom + 0.9, "frame {n}: a flake at {b:?}");
                }
                assert_eq!(f.lift.to_bits(), s.lift(n).to_bits());
                assert_eq!(f.lying.to_bits(), s.lying(n).to_bits());
                lifts.push(f.lift);
                lyings.push(f.lying);
            }
            // He touches down, lies (about 10.6 pt of lift) and has it all off by the time he
            // stands; the lift never leaves a bounce in one step.
            let land = (FALL * FPS).ceil() as usize;
            assert!(touched > 60, "{touched} frames on the floor with a lift");
            assert!(lifts[..land - 1].iter().all(|l| *l == 0.0));
            assert!(lifts[land] > 10.0 && lifts[land + 2] > 15.0, "the impact");
            let lying = n_of(FALL + 1.0) as usize;
            assert!((lifts[lying] - 10.6).abs() < 0.2, "{}", lifts[lying]);
            assert!(
                lifts[land + 4..land + 7].iter().all(|l| *l > 4.5),
                "the bounce"
            );
            let stands = n_of(FALL + 3.4) as usize;
            assert!(lifts[stands..].iter().all(|l| *l == 0.0));
            // Lying from the start, then smoothly onto his feet.
            assert!(
                lyings[..n_of(FALL + 2.5) as usize]
                    .iter()
                    .all(|w| *w >= 1.0)
            );
            assert!(
                lyings
                    .windows(2)
                    .all(|w| w[1] <= w[0] && w[0] - w[1] < 0.15)
            );
            assert!(lyings[stands..].iter().all(|w| *w == 0.0));
        }
    }

    #[test]
    fn wan_stands_on_the_bottom_edge_and_sinks_a_print_into_the_snow() {
        // No snow: his ground is the sheet's bottom edge.
        assert!(snow_floor(&A, 0.0, A.bottom, 0.0).abs() < 1e-12);
        assert!(snow_sink(0.0, 1.0).abs() < 1e-12 && snow_sink(f64::NAN, 0.0).abs() < 1e-12);
        // On snow he rests on the bottom of his print: a boot print standing, his body's dent
        // lying, never more than half the snow.
        for depth in [0.5, 2.0, 6.0, 7.0, 12.0, 18.0] {
            for (lying, print) in [(0.0, PRINT_BOOT), (1.0, PRINT_BODY)] {
                let sink = snow_sink(depth, lying);
                assert!(
                    (sink - print.min(depth / 2.0)).abs() < 1e-12,
                    "{depth} {lying}"
                );
                let dy = snow_floor(&A, depth, A.bottom, lying);
                assert!((A.bottom + dy - (A.bottom - depth + sink)).abs() < 1e-9);
                assert!(on_snow(&A, depth, A.bottom) && dy < 0.0);
            }
        }
        assert!(
            (snow_sink(18.0, 0.5) - 4.25).abs() < 1e-12,
            "between the two"
        );
        // Continuous in depth and in how much he lies: no jump when the snow starts or he
        // gets up.
        let dys: Vec<f64> = (0..=1800)
            .map(|k| snow_floor(&A, f64::from(k) * 0.01, A.bottom, 0.0))
            .collect();
        assert!(dys[0].abs() < 1e-12);
        assert!(
            dys.windows(2)
                .all(|w| w[1] <= w[0] && w[0] - w[1] <= 0.0101)
        );
        // A pane that does not reach the snow (the layer is below its sheet) keeps its own
        // bottom edge; one that reaches into it stands on whichever is higher.
        assert!(snow_floor(&A, 10.0, A.bottom + 200.0, 0.0).abs() < 1e-12);
        assert!(snow_floor(&A, f64::NAN, A.bottom, 0.0).abs() < 1e-12);
        assert!(!on_snow(&A, 10.0, A.bottom + 200.0));
        assert!(!on_snow(&A, 0.0, A.bottom) && !on_snow(&A, f64::NAN, A.bottom));
        assert!(snow_floor(&A, 10.0, A.bottom + 8.0, 0.0).abs() < 1e-12);
        assert!((snow_floor(&A, 18.0, A.bottom + 8.0, 0.0) + 6.5).abs() < 1e-12);
    }

    #[test]
    fn wan_ground_span_is_under_him() {
        let mut s = Santa::new(A);
        // Falling: the place he will lie at.
        let f = s.frame(10).expect("f");
        let sp = f.ground_span(&A);
        assert!(
            (sp[0] - (A.right - 250.0)).abs() < 1e-9 && (sp[1] - (A.right - 115.0)).abs() < 1e-9
        );
        // Lying: his body, about where the fall promised.
        let f = s.frame(n_of(FALL + 1.0)).expect("f");
        let sp = f.ground_span(&A);
        assert!(sp[0] > A.right - 260.0 && sp[1] < A.right - 100.0, "{sp:?}");
        // Standing: a narrow span around the hip.
        let f = s.frame(n_of(FALL + 5.0)).expect("f");
        let (sp, h) = (f.ground_span(&A), hip(&f)[0]);
        assert!(sp[0] < h && sp[1] > h && sp[1] - sp[0] < 60.0, "{sp:?} {h}");
        assert_eq!(f.way_span(&A).map(f64::to_bits), sp.map(f64::to_bits));
        assert_eq!(f.body_span(), Some(sp));
        // What must keep out of his way: the landing place while he is in the air (and his
        // body, should it reach beyond it), his body afterwards.
        let lands = landing_span(&A);
        assert!(
            (lands[0] - (A.right - 250.0)).abs() < 1e-9
                && (lands[1] - (A.right - 115.0)).abs() < 1e-9
        );
        for n in 0..FRAMES {
            let f = s.frame(n).expect("f");
            let (way, body) = (f.way_span(&A), f.body_span().expect("body"));
            assert!(way[0] <= body[0] && way[1] >= body[1], "frame {n}");
            if f.phase == Phase::Fall {
                assert!(way[0] <= A.right - 250.0 && way[1] >= A.right - 115.0);
            } else {
                assert_eq!(way.map(f64::to_bits), body.map(f64::to_bits));
            }
        }
    }

    /// The contact of every frame of the appearance at `A`.
    fn contacts() -> Vec<(Figure, Contact)> {
        let mut s = Santa::new(A);
        (0..FRAMES)
            .map(|n| {
                let f = s.frame(n).expect("frame");
                let c = f.contact(&A);
                (f, c)
            })
            .collect()
    }

    #[test]
    fn wan_contact_soles_are_the_drawn_boots() {
        // The sole of each boot is the bottom edge of the boot that is drawn, in every frame.
        for (n, (f, c)) in contacts().iter().enumerate() {
            for (sole, colour) in c.soles.iter().zip([rgb::BOOT_F, rgb::BOOT_B]) {
                let boot = f
                    .shapes
                    .iter()
                    .find(|s| s.rgb == colour && s.path.first() == Some(&Seg::Move([-5.0, -5.0])))
                    .expect("boot");
                assert_eq!(boot.path[4], Seg::Line([-5.0, 5.0]), "the heel end");
                assert_eq!(boot.path[3], Seg::Quad([12.5, -0.5], [12.5, 5.0]));
                let (heel, toe) = (boot.m.apply([-5.0, 5.0]), boot.m.apply([12.5, 5.0]));
                for (got, want) in [(sole.heel, heel), (sole.toe, toe)] {
                    assert!(
                        (got[0] - want[0]).abs() < 1e-9
                            && (got[1] + FLOOR_Y - want[1]).abs() < 1e-9,
                        "frame {n}: {got:?} vs {want:?}"
                    );
                }
            }
            // Lying on his back: the bounds of his body, the ground he lies on.
            let lying = f.phase == Phase::Ground && f.pose[j::ROT] < -45.0;
            assert_eq!(c.body, lying.then(|| f.ground_span(&A)), "frame {n}");
        }
    }

    #[test]
    fn wan_contact_over_the_appearance() {
        let all = contacts();
        let at = |t: f64| &all[n_of(t) as usize].1;
        // Falling and lying: no sole stands on the floor, his body does from the landing on.
        let land = (FALL * FPS).ceil() as usize;
        assert!(all[..land].iter().all(|(_, c)| c.body.is_none()));
        assert!(
            all[..land]
                .iter()
                .all(|(_, c)| c.soles.iter().all(Sole::lifted))
        );
        let lying = at(FALL + 1.0);
        let body = lying.body.expect("lying");
        assert!(lying.soles.iter().all(|s| !s.planted()));
        assert!(
            body[0] > A.right - 255.0 && body[0] < A.right - 240.0 && body[1] > A.right - 120.0,
            "{body:?}"
        );
        // Standing: both soles flat on the floor at the planted feet (NX and FX), 17.5 pt long.
        let standing = at(FALL + 5.0);
        assert!(standing.body.is_none());
        let land_x = A.right - LAND_X - XL;
        for (sole, x) in standing.soles.iter().zip([NX, FX]) {
            assert!(sole.planted() && !sole.lifted());
            let sp = sole.span();
            assert!((sp[0] - (land_x + x - 5.0)).abs() < 1e-6, "{sp:?}");
            assert!((sp[1] - sp[0] - 17.5).abs() < 1e-6, "{sp:?}");
            assert!(sole.heel[1].abs() < 1e-6 && sole.toe[1].abs() < 1e-6);
        }
        // Walking: each boot stands flat, rolls off its toe (neither planted nor lifted) and
        // swings; one of them is always on the ground.
        let walk = &all[n_of(FALL + GROUND + 0.6) as usize..n_of(DURATION - 0.3) as usize];
        for k in 0..2 {
            let planted = walk.iter().filter(|(_, c)| c.soles[k].planted()).count();
            let lifted = walk.iter().filter(|(_, c)| c.soles[k].lifted()).count();
            assert!(planted > walk.len() / 4 && lifted > walk.len() / 5);
            assert!(
                planted + lifted < walk.len(),
                "the roll and the heel strike"
            );
        }
        assert!(
            walk.iter()
                .all(|(_, c)| c.soles.iter().any(|s| !s.lifted()))
        );
    }

    fn arr(v: &serde_json::Value) -> Vec<f64> {
        v.as_array()
            .expect("array")
            .iter()
            .map(|x| x.as_f64().expect("number"))
            .collect()
    }

    fn assert_pose(got: &Pose, want: &[f64], what: &str) {
        assert_eq!(want.len(), N, "{what}");
        for (k, (g, w)) in got.0.iter().zip(want).enumerate() {
            assert!((g - w).abs() < 1e-6, "{what}: parameter {k}: {g} vs {w}");
        }
    }

    #[test]
    fn wan_pose_port() {
        // Poses recorded from the owner's prototype itself (scripts/santa-vectors.mjs) with its
        // own fall (Y0 = -260, GR = 530): the fall, the Hermite keys with IK, the hand, the walk.
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/santa_poses.json");
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("read")).expect("json");
        let tf = v["tf"].as_f64().expect("tf");
        let fall = Fall::new(-260.0, tf);
        assert!((fall.g - GR).abs() < 1e-9);
        let m = Motion::new(fall);
        for r in v["fall"].as_array().expect("fall") {
            let t = r["t"].as_f64().expect("t");
            assert_pose(&fall_pose(t, &fall), &arr(&r["p"]), &format!("fall {t}"));
        }
        for r in v["ground"].as_array().expect("ground") {
            let tau = r["tau"].as_f64().expect("tau");
            let p = m.keys().sample(tau);
            assert_pose(&p, &arr(&r["p"]), &format!("ground {tau}"));
            let (h, want) = (hand(&p), arr(&r["hand"]));
            assert!((h[0] - want[0]).abs() < 1e-6 && (h[1] - want[1]).abs() < 1e-6);
        }
        let walks = v["walk"].as_array().expect("walk");
        assert!(walks.len() > 10);
        for r in walks {
            let t = r["t"].as_f64().expect("t");
            assert_pose(&m.walk().pose(t), &arr(&r["p"]), &format!("walk {t}"));
        }
    }

    fn lamp_setup(
        cols: u32,
        rows: u32,
        cursor: (f32, f32),
    ) -> (f64, f64, f64, impl Fn([f32; 2]) -> f32) {
        let (w, h) = Geometry::window_for_grid(cols, rows, 2.0, 18, 38);
        let geo = Geometry::fit(w, h, 2.0, 18, 38);
        let eff = Look::default().effective();
        let field = LampField::new(&geo, &eff);
        let state = LightState::single(LampPose::for_cursor(&geo, &eff, cursor.0, cursor.1));
        let pane_w = f64::from(geo.sheet.x1 - geo.sheet.x0) / 2.0;
        let (r, b) = (f64::from(geo.sheet.x1) / 2.0, f64::from(geo.sheet.y1) / 2.0);
        (pane_w, r, b, move |p| {
            field.light(&state, p) * field.vignette(p)
        })
    }

    #[test]
    fn wan_unlit_area() {
        // Default lamp (bottom model, prompt at the left of the last row), 80x24 pane: dark right.
        let (pane_w, r, b, light) = lamp_setup(80, 24, (2.0, 23.0));
        assert!(pane_w >= MIN_PANE_WIDTH);
        assert!(unlit_ok(true, pane_w, r, b, 2.0, &light));
        // Lamp carried to the right edge: his corner is lit.
        let (pane_w, r, b, carried) = lamp_setup(80, 24, (79.0, 12.0));
        assert!(!unlit_ok(true, pane_w, r, b, 2.0, carried));
        // Narrow pane: never, even with a dark corner.
        assert!(!unlit_ok(true, 280.0, r, b, 2.0, |_| 0.0));
        assert!(!unlit_ok(true, 299.9, r, b, 2.0, |_| 0.0));
        assert!(unlit_ok(true, 300.0, r, b, 2.0, |_| 0.0));
        // Lamp off: the sheet is evenly lit (light = 1), no dark corner.
        assert!(!unlit_ok(true, pane_w, r, b, 2.0, |_| 1.0));
        // Lamp off with the vignette at 1.0: the light is 1.0 but the vignette darkens the corner;
        // the check still fails because the lamp is off.
        let (w, h) = Geometry::window_for_grid(80, 24, 2.0, 18, 38);
        let geo = Geometry::fit(w, h, 2.0, 18, 38);
        let eff = Look {
            lamp_enabled: Some(false),
            vignette: Some(1.0),
            ..Look::default()
        }
        .effective();
        let field = LampField::new(&geo, &eff);
        assert!(!field.on);
        let state = LightState::single(LampPose::for_cursor(&geo, &eff, 2.0, 23.0));
        let dark = |p: [f32; 2]| field.light(&state, p) * field.vignette(p);
        let corner_l = dark([(r * 2.0 - 180.0) as f32, (b * 2.0 - 100.0) as f32]);
        assert!(corner_l > 0.0, "light is 1.0, vignette applies");
        assert!(!unlit_ok(field.on, pane_w, r, b, 2.0, dark));
        assert!(!unlit_ok(false, pane_w, r, b, 2.0, |_| 0.0));
        // One lit sample anywhere on the grid fails; the threshold is inclusive.
        let [x0, y0, x1, y1] = standing_box(r, b);
        let corner = move |p: [f32; 2]| {
            let hit = (f64::from(p[0]) - x1 * 2.0).abs() < 1e-3
                && (f64::from(p[1]) - y1 * 2.0).abs() < 1e-3;
            if hit { 0.26 } else { 0.0 }
        };
        assert!(!unlit_ok(true, pane_w, r, b, 2.0, corner));
        assert!(unlit_ok(true, pane_w, r, b, 2.0, |_| MAX_LIGHT));
        assert!(x0 < x1 && y0 < y1);
    }

    #[test]
    fn wan_unlit_box_samples() {
        // 6 x 6 samples over [R-250, R-125] x [B-126, B], in device px.
        let seen = std::cell::RefCell::new(Vec::new());
        assert!(unlit_ok(true, 400.0, 400.0, 300.0, 2.0, |p| {
            seen.borrow_mut().push(p);
            0.0
        }));
        let s = seen.into_inner();
        assert_eq!(s.len(), 36);
        let xs: Vec<f32> = s.iter().map(|p| p[0]).collect();
        let ys: Vec<f32> = s.iter().map(|p| p[1]).collect();
        assert!((xs.iter().copied().fold(f32::MAX, f32::min) - 2.0 * 150.0).abs() < 1e-3);
        assert!((xs.iter().copied().fold(f32::MIN, f32::max) - 2.0 * 275.0).abs() < 1e-3);
        assert!((ys.iter().copied().fold(f32::MAX, f32::min) - 2.0 * 174.0).abs() < 1e-3);
        assert!((ys.iter().copied().fold(f32::MIN, f32::max) - 2.0 * 300.0).abs() < 1e-3);
    }
}
