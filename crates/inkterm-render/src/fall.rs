//! Clear-screen letter fall: pure physics (FR-FX-5, FR-FX-8, FR-FX-9, D149, D150, D152).
//!
//! No GPU, AppKit or terminal types. The app converts its clear snapshot into [`GlyphIn`]s,
//! hands them to [`Fall::add_trigger`] together with the frame time at which the cleared screen
//! is first shown (`t0`), and calls [`Fall::advance`] once per frame. The output is an instance
//! list and the floor impacts for the sound layer ([`Frame`]); [`Fall::is_idle`] tells the app
//! when to stop arming frame timers.
//!
//! All lengths are points in pane-local coordinates (origin top-left of the pane sheet, y down),
//! times are seconds on one monotonic clock, angles are radians. Integration is a fixed step
//! of 1/240 s (semi-implicit Euler) counted from `t0`, never accumulated from frame times, so
//! 60 Hz, 120 Hz and irregular frames give identical motion at the same time.

/// Fixed integration step (s).
pub const STEP: f64 = 1.0 / 240.0;
/// Most simulated time per frame (s); beyond it `t0` moves forward (the effect does not slow down).
pub const MAX_CATCHUP: f64 = 0.1;
/// Catch-up limit in whole steps.
const MAX_CATCHUP_STEPS: u64 = 24;
/// Floor impacts slower than this (pt/s) do not bounce and report no impact.
pub const REST_SPEED: f64 = 60.0;
/// Upper bound of the bounce factor.
const MAX_BOUNCE: f64 = 0.95;
/// Length of the freeze fade (FR-FX-7, D152).
pub const FREEZE_FADE: f64 = 0.15;

/// `[effects]` physics keys (FR-FX-5 and section 3 of the spec).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// pt/s^2.
    pub gravity: f64,
    pub restitution: f64,
    /// Relative spread of the bounce factor, `U(1 - jitter, 1 + jitter)`.
    pub jitter: f64,
    /// Fraction of the sideways speed kept per 1/60 s while resting.
    pub friction: f64,
    /// Total delay spread (s); clamped to `duration - fade` at trigger time.
    pub stagger: f64,
    /// Life of a trigger (s).
    pub duration: f64,
    /// Length of the linear fade at the end of `duration` (s).
    pub fade: f64,
    /// Most live glyphs per window (FR-FX-8).
    pub max_glyphs: usize,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            gravity: 2400.0,
            restitution: 0.42,
            jitter: 0.20,
            friction: 0.86,
            stagger: 0.24,
            duration: 2.6,
            fade: 0.6,
            max_glyphs: 4000,
        }
    }
}

/// One glyph of a clear snapshot: its cell box in pane-local points, its row and an opaque
/// handle the app uses to find the atlas entry and colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphIn {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Row index, 0 = top. Input is expected in row-major order.
    pub row: u32,
    pub handle: u64,
}

/// Pane sheet size in points: floor is `h`, walls are `0` and `w`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub w: f32,
    pub h: f32,
}

/// One trigger (one full clear of one pane).
#[derive(Clone, Debug)]
pub struct Trigger<'a> {
    pub pane: u32,
    /// Per-pane trigger counter (RNG seed).
    pub serial: u64,
    /// Frame time (s) at which the cleared screen is first shown.
    pub t0: f64,
    pub rect: Rect,
    /// Screen rows `R` of the pane (stagger denominator).
    pub rows: u32,
    pub glyphs: &'a [GlyphIn],
    pub params: Params,
}

/// A glyph to draw this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    pub pane: u32,
    /// Centre of the glyph box, pane-local points.
    pub x: f32,
    pub y: f32,
    /// Box size in points.
    pub w: f32,
    pub h: f32,
    pub rotation: f32,
    pub opacity: f32,
    pub handle: u64,
}

/// A floor bounce for the sound layer (FR-FX-6): the impact speed, always above 60 pt/s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact {
    pub pane: u32,
    pub handle: u64,
    pub vy: f32,
}

/// Output of one [`Fall::advance`].
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub instances: Vec<Instance>,
    pub impacts: Vec<Impact>,
}

/// Test-only switches (FR-FX-5 analytic test). `Default` is the production behaviour.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Knobs {
    /// No sideways kick and no new spin on bounce.
    pub no_kick_spin: bool,
    /// Initial vx = vy = 0, spin 0 and delay 0 (the draws are still made).
    pub zero_init: bool,
}

/// `SplitMix64` output function: `mix(x + gamma)`.
#[must_use]
pub fn splitmix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The per-trigger seed of FR-FX-5.
#[must_use]
pub fn seed_for(pane: u32, serial: u64) -> u64 {
    splitmix64((u64::from(pane) << 32) ^ serial)
}

#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[a, b)`.
    fn uni(&mut self, a: f64, b: f64) -> f64 {
        let u = (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64);
        a + (b - a) * u
    }
}

#[derive(Clone, Debug)]
struct Glyph {
    handle: u64,
    w: f64,
    h: f64,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    rot: f64,
    spin: f64,
    delay: f64,
}

#[derive(Clone, Copy, Debug)]
struct Frozen {
    at: f64,
    opacity: f64,
}

#[derive(Clone, Debug)]
struct Live {
    pane: u32,
    t0: f64,
    params: Params,
    w: f64,
    h: f64,
    rng: Rng,
    steps: u64,
    glyphs: Vec<Glyph>,
    frozen: Option<Frozen>,
    knobs: Knobs,
}

impl Live {
    fn opacity(&self, now: f64) -> f64 {
        let t = now - self.t0;
        let start = self.params.duration - self.params.fade;
        if t < start || self.params.fade <= 0.0 {
            1.0
        } else {
            ((self.params.duration - t) / self.params.fade).clamp(0.0, 1.0)
        }
    }

    fn step(&mut self, k: u64, impacts: &mut Vec<Impact>) {
        let time = k as f64 * STEP;
        let p = self.params;
        let centre_x = self.w * 0.5;
        let rest_vx = p.friction.powf(STEP * 60.0);
        let rest_w = 0.8f64.powf(STEP * 60.0);
        for g in &mut self.glyphs {
            if time < g.delay {
                continue;
            }
            g.vy += p.gravity * STEP;
            g.y += g.vy * STEP;
            g.x += g.vx * STEP;
            g.rot += g.spin * STEP;
            if g.y + g.h * 0.5 >= self.h {
                g.y = self.h - g.h * 0.5;
                if g.vy > REST_SPEED {
                    let impact = g.vy;
                    let e = (p.restitution * self.rng.uni(1.0 - p.jitter, 1.0 + p.jitter))
                        .min(MAX_BOUNCE);
                    g.vy = -impact * e;
                    let kick = self.rng.uni(-130.0, 130.0);
                    let spin = self.rng.uni(-4.5, 4.5);
                    if !self.knobs.no_kick_spin {
                        let side = if g.x > centre_x {
                            1.0
                        } else if g.x < centre_x {
                            -1.0
                        } else {
                            0.0
                        };
                        g.vx += kick + 40.0 * side;
                        g.spin = spin;
                    }
                    impacts.push(Impact {
                        pane: self.pane,
                        handle: g.handle,
                        vy: impact as f32,
                    });
                } else {
                    g.vy = 0.0;
                    g.vx *= rest_vx;
                    g.spin *= rest_w;
                }
            }
            let half_w = g.w * 0.5;
            if g.w >= self.w {
                // Wider than the pane: centred, as `clamp_into` does.
                g.x = self.w * 0.5;
                g.vx = 0.0;
            } else if g.x - half_w < 0.0 {
                g.x = half_w;
                g.vx = g.vx.abs() * p.restitution;
            } else if g.x + half_w > self.w {
                g.x = self.w - half_w;
                g.vx = -g.vx.abs() * p.restitution;
            }
        }
    }

    fn clamp_into(&mut self) {
        for g in &mut self.glyphs {
            let half_w = g.w * 0.5;
            g.x = if g.w >= self.w {
                self.w * 0.5
            } else {
                g.x.clamp(half_w, self.w - half_w)
            };
            g.y = g.y.min(self.h - g.h * 0.5);
        }
    }
}

/// All falls of one window (every pane, every trigger).
#[derive(Clone, Debug, Default)]
pub struct Fall {
    triggers: Vec<Live>,
    impacts: Vec<Impact>,
}

impl Fall {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// True when nothing is falling: the app arms no frame timer (SPEC 9 idle).
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.triggers.is_empty()
    }

    /// Live glyphs in the window (all panes).
    #[must_use]
    pub fn glyph_count(&self) -> usize {
        self.triggers.iter().map(|t| t.glyphs.len()).sum()
    }

    /// Start a trigger seeded from `(pane, serial)` (FR-FX-5). Merges with running falls (D145).
    pub fn add_trigger(&mut self, trig: &Trigger<'_>) {
        self.add_seeded(trig, seed_for(trig.pane, trig.serial), Knobs::default());
    }

    /// As [`Fall::add_trigger`] with an injected seed (tests).
    pub fn add_trigger_seeded(&mut self, trig: &Trigger<'_>, seed: u64) {
        self.add_seeded(trig, seed, Knobs::default());
    }

    pub(crate) fn add_seeded(&mut self, trig: &Trigger<'_>, seed: u64, knobs: Knobs) {
        let mut params = trig.params;
        params.stagger = params.stagger.min(params.duration - params.fade).max(0.0);
        let cap = params.max_glyphs;

        // Row-major order is the draw order; sort is stable so row-major input is unchanged.
        let mut input: Vec<GlyphIn> = trig.glyphs.to_vec();
        input.sort_by_key(|g| g.row);
        // Defensive: the engine already drops top rows (FR-FX-8); never hold more than the cap.
        if input.len() > cap {
            input.drain(..input.len() - cap);
        }

        let mut rng = Rng(seed);
        let rows = trig.rows.max(1);
        let half = params.stagger * 0.5;
        let mut glyphs = Vec::with_capacity(input.len());
        for gi in &input {
            let frac = if rows > 1 {
                f64::from(rows - 1 - gi.row.min(rows - 1)) / f64::from(rows - 1)
            } else {
                0.0
            };
            let mut delay = half * frac + rng.uni(0.0, half);
            let mut vx = rng.uni(-60.0, 60.0);
            let mut vy = -rng.uni(0.0, 60.0);
            let mut spin = rng.uni(-1.5, 1.5);
            if knobs.zero_init {
                delay = 0.0;
                vx = 0.0;
                vy = 0.0;
                spin = 0.0;
            }
            glyphs.push(Glyph {
                handle: gi.handle,
                w: f64::from(gi.w),
                h: f64::from(gi.h),
                x: f64::from(gi.x) + f64::from(gi.w) * 0.5,
                y: f64::from(gi.y) + f64::from(gi.h) * 0.5,
                vx,
                vy,
                rot: 0.0,
                spin,
                delay,
            });
        }

        // Make room: oldest trigger first, top rows first (D150).
        let total: usize = self.glyph_count() + glyphs.len();
        let mut over = total.saturating_sub(cap);
        for t in &mut self.triggers {
            if over == 0 {
                break;
            }
            let n = over.min(t.glyphs.len());
            t.glyphs.drain(..n);
            over -= n;
        }
        self.triggers.retain(|t| !t.glyphs.is_empty());

        if glyphs.is_empty() {
            return;
        }
        self.triggers.push(Live {
            pane: trig.pane,
            t0: trig.t0,
            params,
            w: f64::from(trig.rect.w),
            h: f64::from(trig.rect.h),
            rng,
            steps: 0,
            glyphs,
            frozen: None,
            knobs,
        });
    }

    /// Advance every trigger to frame time `now` and fill `out` (cleared first).
    pub fn advance(&mut self, now: f64, out: &mut Frame) {
        out.instances.clear();
        out.impacts.clear();
        self.impacts.clear();
        let impacts = &mut self.impacts;
        self.triggers.retain_mut(|t| {
            if let Some(fz) = t.frozen {
                let k = (now - fz.at) / FREEZE_FADE;
                if k >= 1.0 {
                    return false;
                }
                let op = (fz.opacity * (1.0 - k.max(0.0))) as f32;
                push_instances(t, op, out);
                return true;
            }
            let mut due = ((now - t.t0) / STEP).floor().max(0.0) as u64;
            if due > t.steps + MAX_CATCHUP_STEPS {
                t.t0 += (due - t.steps - MAX_CATCHUP_STEPS) as f64 * STEP;
                due = t.steps + MAX_CATCHUP_STEPS;
            }
            if now - t.t0 >= t.params.duration {
                return false;
            }
            for k in t.steps..due {
                t.step(k, impacts);
            }
            t.steps = t.steps.max(due);
            let op = t.opacity(now) as f32;
            push_instances(t, op, out);
            true
        });
        out.impacts.extend_from_slice(&self.impacts);
    }

    /// Reduce Motion or `effects.enabled = false` mid-fall: every live glyph stops at once and
    /// fades out in place over 150 ms (FR-FX-7). Later triggers are unaffected.
    pub fn freeze(&mut self, now: f64) {
        for t in &mut self.triggers {
            if t.frozen.is_none() {
                t.frozen = Some(Frozen {
                    at: now,
                    opacity: t.opacity(now),
                });
            }
        }
    }

    /// Tab switch, occlusion, font zoom, scale change, atlas rebuild: remove everything (FR-FX-9).
    pub fn end_all(&mut self) {
        self.triggers.clear();
    }

    /// Pane closed or hidden: remove its glyphs at once.
    pub fn end_pane(&mut self, pane: u32) {
        self.triggers.retain(|t| t.pane != pane);
    }

    /// Pane sheet resized: floor and walls follow from the next step; glyphs outside are moved
    /// inside now, velocities kept (FR-FX-9).
    pub fn resize(&mut self, pane: u32, rect: Rect) {
        // A degenerate rect (NaN, infinite, zero or negative) is ignored: `f64::clamp` would
        // panic on it and there is no box to move into.
        let ok = |v: f32| v.is_finite() && v > 0.0;
        if !ok(rect.w) || !ok(rect.h) {
            return;
        }
        for t in self.triggers.iter_mut().filter(|t| t.pane == pane) {
            t.w = f64::from(rect.w);
            t.h = f64::from(rect.h);
            t.clamp_into();
        }
    }

    /// Snapshot of internal state per glyph `(pane, handle, x, y, vx, vy, rot)` (tests).
    #[cfg(test)]
    fn state(&self) -> Vec<(u32, u64, f64, f64, f64, f64, f64)> {
        let mut v = Vec::new();
        for t in &self.triggers {
            for g in &t.glyphs {
                v.push((t.pane, g.handle, g.x, g.y, g.vx, g.vy, g.rot));
            }
        }
        v
    }
}

fn push_instances(t: &Live, opacity: f32, out: &mut Frame) {
    out.instances.extend(t.glyphs.iter().map(|g| Instance {
        pane: t.pane,
        x: g.x as f32,
        y: g.y as f32,
        w: g.w as f32,
        h: g.h as f32,
        rotation: g.rot as f32,
        opacity,
        handle: g.handle,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::fmt::Write as _;

    fn grid(rows: u32, cols: u32, cw: f32, ch: f32) -> Vec<GlyphIn> {
        let mut v = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                v.push(GlyphIn {
                    x: c as f32 * cw,
                    y: r as f32 * ch,
                    w: cw,
                    h: ch,
                    row: r,
                    handle: u64::from(r * 1000 + c),
                });
            }
        }
        v
    }

    fn trig(g: &[GlyphIn], rows: u32, rect: Rect, params: Params) -> Trigger<'_> {
        Trigger {
            pane: 1,
            serial: 1,
            t0: 0.0,
            rect,
            rows,
            glyphs: g,
            params,
        }
    }

    /// Time that lands inside step `k` (avoids float rounding at exact multiples).
    fn at_step(k: u64) -> f64 {
        (k as f64 + 0.5) * STEP
    }

    #[test]
    fn fall_physics_deterministic() {
        let g = grid(3, 4, 8.0, 16.0);
        let rect = Rect { w: 120.0, h: 120.0 };
        let mut f = Fall::new();
        f.add_trigger_seeded(&trig(&g, 3, rect, Params::default()), 0xDEAD_BEEF);
        let mut out = Frame::default();
        let mut s = String::new();
        for t in [0.1, 0.5, 1.0, 2.0] {
            f.advance(t, &mut out);
            writeln!(s, "t={t}").unwrap();
            for i in &out.instances {
                writeln!(
                    s,
                    "{} {:.4} {:.4} {:.4} {:.4}",
                    i.handle, i.x, i.y, i.rotation, i.opacity
                )
                .unwrap();
            }
        }
        insta::assert_snapshot!("fall_physics_deterministic", s);

        // Different frame schedules give bit-identical state at the same t.
        let run = |frames: &[f64]| {
            let mut f = Fall::new();
            f.add_trigger_seeded(&trig(&g, 3, rect, Params::default()), 7);
            let mut out = Frame::default();
            for &t in frames {
                f.advance(t, &mut out);
            }
            (f.state(), out.instances.clone())
        };
        let end = 1.2345;
        let hz = |hz: f64| {
            let mut v: Vec<f64> = (1..10_000u32)
                .map(|i| f64::from(i) / hz)
                .take_while(|t| *t < end)
                .collect();
            v.push(end);
            v
        };
        let reference = run(&hz(60.0));
        assert_eq!(reference, run(&hz(120.0)));
        let mut seed = 99u64;
        let mut t = 0.0;
        let mut random = Vec::new();
        while t < end {
            seed = splitmix64(seed);
            t = (t + 0.001 + (seed >> 40) as f64 / (1u64 << 24) as f64 * 0.09).min(end);
            random.push(t);
        }
        assert_eq!(reference, run(&random));
    }

    #[test]
    fn fall_physics_analytic() {
        let h_drop = 400.0f32;
        let params = Params {
            jitter: 0.0,
            ..Params::default()
        };
        let (gh, floor) = (10.0f32, 600.0f32);
        let g = [GlyphIn {
            x: 50.0,
            y: floor - h_drop - gh,
            w: 8.0,
            h: gh,
            row: 0,
            handle: 1,
        }];
        let rect = Rect { w: 100.0, h: floor };
        let mut f = Fall::new();
        f.add_seeded(
            &trig(&g, 1, rect, params),
            1,
            Knobs {
                no_kick_spin: true,
                zero_init: true,
            },
        );
        let mut out = Frame::default();
        let mut impact_step = None;
        let mut u = 0.0;
        let mut apex = f64::MAX;
        for k in 0..400u64 {
            f.advance(at_step(k), &mut out);
            let st = f.state()[0];
            if impact_step.is_none() {
                if !out.impacts.is_empty() {
                    impact_step = Some(k);
                    u = -st.5;
                }
            } else {
                if !out.impacts.is_empty() {
                    break;
                }
                apex = apex.min(st.3);
            }
        }
        let k = impact_step.expect("no impact");
        let expect = (2.0 * f64::from(h_drop) / params.gravity).sqrt();
        let got = k as f64 * STEP;
        assert!((got - expect).abs() <= STEP, "impact {got} vs {expect}");
        let apex_h = f64::from(floor - gh * 0.5) - apex;
        let pred = u * u / (2.0 * params.gravity);
        assert!(
            (apex_h - pred).abs() <= u / 480.0 + 0.5,
            "apex {apex_h} vs {pred}"
        );
    }

    fn bounds_case(w: f32, h: f32, cw: f32, ch: f32, rows: u32, cols: u32, seed: u64) {
        let g = grid(rows, cols, cw, ch);
        let rect = Rect { w, h };
        let mut f = Fall::new();
        let params = Params::default();
        f.add_trigger_seeded(&trig(&g, rows, rect, params), seed);
        let mut out = Frame::default();
        let mut t = 0.0;
        while t < params.duration + 0.1 {
            t += 1.0 / 60.0;
            f.advance(t, &mut out);
            for i in &out.instances {
                let (hw, hh) = (f64::from(i.w) * 0.5, f64::from(i.h) * 0.5);
                if hw * 2.0 >= f64::from(w) {
                    // Wider than the pane: centred.
                    assert!(
                        (f64::from(i.x) - f64::from(w) * 0.5).abs() <= 1e-3,
                        "centred"
                    );
                } else {
                    assert!(f64::from(i.x) - hw >= -1e-3, "left wall");
                    assert!(f64::from(i.x) + hw <= f64::from(w) + 1e-3, "right wall");
                }
                assert!(f64::from(i.y) + hh <= f64::from(h) + 1e-3, "floor");
            }
        }
        assert!(out.instances.is_empty());
        assert!(f.is_idle());
        assert_eq!(f.glyph_count(), 0);
    }

    #[test]
    fn resize_ignores_degenerate_rects() {
        let g = grid(2, 2, 8.0, 16.0);
        let mut f = Fall::new();
        f.add_trigger_seeded(
            &trig(&g, 2, Rect { w: 50.0, h: 60.0 }, Params::default()),
            3,
        );
        let before = f.state();
        for (w, h) in [
            (f32::NAN, 60.0),
            (50.0, f32::NAN),
            (0.0, 60.0),
            (50.0, 0.0),
            (-1.0, 60.0),
            (f32::INFINITY, 60.0),
        ] {
            f.resize(1, Rect { w, h });
        }
        assert_eq!(f.state(), before);
    }

    #[test]
    fn a_glyph_wider_than_the_pane_is_centred_with_no_sideways_speed() {
        // w = 10, one 12 pt wide glyph starting in the pane: centred on every step, vx = 0.
        let g = [GlyphIn {
            x: 0.0,
            y: 10.0,
            w: 12.0,
            h: 16.0,
            row: 0,
            handle: 7,
        }];
        let mut f = Fall::new();
        f.add_trigger_seeded(
            &trig(&g, 1, Rect { w: 10.0, h: 100.0 }, Params::default()),
            5,
        );
        let mut out = Frame::default();
        let mut t = 0.0;
        while t < 1.0 {
            t += 1.0 / 60.0;
            f.advance(t, &mut out);
            // Past the longest delay (stagger / 2 = 0.12 s) the glyph moves.
            if t < 0.15 {
                continue;
            }
            for (_, _, x, _, vx, _, _) in f.state() {
                assert!((x - 5.0).abs() < 1e-12, "x = {x}");
                assert!(vx == 0.0, "vx = {vx}");
            }
        }
        assert!(!f.state().is_empty(), "stepped while alive");
    }

    #[test]
    fn fall_physics_end_opacity_zero() {
        let g = grid(2, 2, 8.0, 16.0);
        let mut f = Fall::new();
        f.add_trigger_seeded(
            &trig(&g, 2, Rect { w: 50.0, h: 60.0 }, Params::default()),
            3,
        );
        let mut out = Frame::default();
        let mut t = 0.0f64;
        while t < 2.5999 {
            t = (t + 1.0 / 60.0).min(2.5999);
            f.advance(t, &mut out);
        }
        assert!(out.instances.iter().all(|i| i.opacity < 0.001));
        f.advance(2.6, &mut out);
        assert!(out.instances.is_empty() && f.is_idle());
    }

    proptest! {
        #[test]
        fn fall_physics_bounds_and_end(
            w in 60.0f32..600.0, h in 60.0f32..500.0,
            cw in 4.0f32..14.0, ch in 8.0f32..28.0,
            rows in 1u32..4, cols in 1u32..6, seed in any::<u64>(),
        ) {
            prop_assume!(ch * rows as f32 <= h);
            // The grid lies inside its sheet (the app guarantees it): a glyph waiting for its
            // delay sits in its cell, so a grid wider than the pane would start outside the walls.
            prop_assume!(cw * cols as f32 <= w);
            bounds_case(w, h, cw, ch, rows, cols, seed);
        }
    }

    #[test]
    fn fall_cap_drops_top_rows() {
        // Merge eviction: oldest trigger first, top rows first.
        let params = Params {
            max_glyphs: 10,
            ..Params::default()
        };
        let rect = Rect { w: 200.0, h: 200.0 };
        let a = grid(4, 2, 8.0, 16.0); // handles r*1000+c, 8 glyphs
        let mut f = Fall::new();
        f.add_trigger_seeded(&trig(&a, 4, rect, params), 1);
        let b: Vec<GlyphIn> = grid(2, 2, 8.0, 16.0)
            .into_iter()
            .map(|mut g| {
                g.handle += 100_000;
                g
            })
            .collect();
        let mut tb = trig(&b, 2, rect, params);
        tb.t0 = 0.5;
        f.add_trigger_seeded(&tb, 2); // 8 + 4 = 12 > 10: two oldest glyphs go
        assert_eq!(f.glyph_count(), 10);
        let mut out = Frame::default();
        f.advance(0.6, &mut out);
        let a_left: Vec<u64> = out
            .instances
            .iter()
            .map(|i| i.handle)
            .filter(|h| *h < 100_000)
            .collect();
        assert_eq!(a_left, vec![1000, 1001, 2000, 2001, 3000, 3001]); // row 0 dropped
        // Over-cap input keeps the bottom rows only.
        let big = grid(10, 1, 8.0, 16.0);
        let mut f = Fall::new();
        f.add_trigger_seeded(
            &trig(
                &big,
                10,
                rect,
                Params {
                    max_glyphs: 4,
                    ..params
                },
            ),
            1,
        );
        f.advance(0.01, &mut out);
        let rows: Vec<u64> = out.instances.iter().map(|i| i.handle / 1000).collect();
        assert_eq!(rows, vec![6, 7, 8, 9]);
        // A merge larger than the whole older trigger removes it entirely.
        let mut f = Fall::new();
        f.add_trigger_seeded(
            &trig(
                &a,
                4,
                rect,
                Params {
                    max_glyphs: 9,
                    ..params
                },
            ),
            1,
        );
        f.add_trigger_seeded(
            &trig(
                &b,
                2,
                rect,
                Params {
                    max_glyphs: 9,
                    ..params
                },
            ),
            2,
        );
        assert_eq!(f.glyph_count(), 9);
    }

    #[test]
    fn fall_lifecycle() {
        let g = grid(3, 3, 8.0, 16.0);
        let rect = Rect { w: 100.0, h: 100.0 };
        let mk = || {
            let mut f = Fall::new();
            f.add_trigger_seeded(&trig(&g, 3, rect, Params::default()), 5);
            f
        };
        let mut out = Frame::default();

        // end-all and pane close remove at once.
        let mut f = mk();
        f.advance(0.3, &mut out);
        f.end_all();
        assert!(f.is_idle());
        let mut f = mk();
        f.end_pane(2);
        assert!(!f.is_idle());
        f.end_pane(1);
        assert!(f.is_idle());

        // freeze: no motion afterwards, opacity 0 after 150 ms, then gone.
        let mut f = mk();
        f.advance(0.3, &mut out);
        f.freeze(0.3);
        let before: Vec<(f32, f32, f32)> = out
            .instances
            .iter()
            .map(|i| (i.x, i.y, i.rotation))
            .collect();
        f.advance(0.3 + 0.075, &mut out);
        let mid: Vec<(f32, f32, f32)> = out
            .instances
            .iter()
            .map(|i| (i.x, i.y, i.rotation))
            .collect();
        assert_eq!(before, mid);
        assert!(out.instances.iter().all(|i| (i.opacity - 0.5).abs() < 1e-5));
        f.advance(0.3 + FREEZE_FADE + 0.01, &mut out);
        assert!(out.instances.is_empty() && f.is_idle());

        // resize: glyphs moved inside the new box, velocity kept.
        let mut f = mk();
        f.advance(0.05, &mut out);
        let v0: Vec<(f64, f64)> = f.state().iter().map(|s| (s.4, s.5)).collect();
        f.resize(1, Rect { w: 20.0, h: 30.0 });
        for s in f.state() {
            assert!(s.2 >= 4.0 - 1e-9 && s.2 <= 16.0 + 1e-9, "x {}", s.2);
            assert!(s.3 <= 30.0 - 8.0 + 1e-9, "y {}", s.3);
        }
        let v1: Vec<(f64, f64)> = f.state().iter().map(|s| (s.4, s.5)).collect();
        assert_eq!(v0, v1);
    }

    #[test]
    fn fall_catchup_skips_time() {
        let g = grid(1, 1, 8.0, 16.0);
        let mut f = Fall::new();
        f.add_trigger_seeded(
            &trig(&g, 1, Rect { w: 50.0, h: 500.0 }, Params::default()),
            1,
        );
        let mut out = Frame::default();
        f.advance(1.0, &mut out); // 1 s jump: only 0.1 s simulated, t0 moves forward
        assert_eq!(f.triggers[0].steps, 24);
        assert!((f.triggers[0].t0 - 0.9).abs() < 1e-9);
    }
}
