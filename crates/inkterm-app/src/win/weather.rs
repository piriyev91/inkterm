//! The weather (`docs/specs/weather.md`): rain or snow in the dark part of the sheet and the
//! round button at the right edge of the content area that cycles it (clear, rain, snow).
//!
//! Every particle is a chrome rectangle with [`inkterm_render::window::ChromeRect::shade`], so
//! the GPU hides it where the lamp lights the sheet; in daylight (no lamp) it shows everywhere.
//! Drops splash on the bottom edge. A flake stays where it lands: it lies there as a grain and
//! adds its whole volume to a fresh, fluffy top layer that compacts into packed snow; the layer
//! keeps lying while it snows and melts away when the sky clears.
//!
//! Father Frost and the snow plow are bodies in it. He presses the snow down where his body
//! or his boots touch it ([`Sky::meet`]), flakes rest on him. The plow
//! ([`Sky::send_plow`], the second button) is a snow blower with inertia: it collects what its
//! blade removes in a heap, throws the rest out through its chute, carries the snow that falls
//! on it and stops before him.
//!
//! The state is per window and stepped once per drawn frame; sizes and speeds are in points
//! and scaled to device pixels.

use crate::wanderer::Body;
use inkterm_config::schema::Weather;
use inkterm_render::chrome::{self, Metrics};
use inkterm_render::model::geometry::Rect;
use inkterm_render::model::look::Scheme;
use inkterm_render::wanderer::raster::Outline;
use inkterm_render::wanderer::{self, Anchor};
use inkterm_render::window::Chrome;
use std::collections::VecDeque;
use std::f32::consts::PI;

/// Width of one column of the snow layer, pt.
const COL_PT: f32 = 2.0;
/// Contrast the rain keeps against the paper behind it (D338): its blue moves lighter on dark
/// paper and darker on light paper until it reaches this ratio.
const RAIN_CONTRAST: f32 = 3.0;
/// The packed snow of a column is at most this high, pt: packed snow takes no more.
const PACKED_MAX_PT: f32 = 43.0;
/// The surface (packed snow and the fresh snow on it) never passes this, pt.
const SURFACE_MAX_PT: f32 = 45.5;
/// A full layer is never flat: every column of a layer has its own limit, these caps less a
/// smooth relief of up to this many pt ([`relief`]), fixed for the life of the layer.
const RELIEF_PT: f32 = 4.0;
/// The waves of that relief are this long, pt (shortest, longest).
const RELIEF_WAVE_PT: (f32, f32) = (20.0, 60.0);
/// Fresh snow compacts into packed snow with this time constant, s; only [`KEEP`] of its
/// volume stays as packed height.
const TAU_S: f32 = 4.0;
const KEEP: f32 = 0.10;
/// A landed flake lies on the surface as a grain for this long, s, shrinking as it merges; at
/// most [`MAX_GRAINS`] lie at once (the oldest merge early).
const GRAIN_S: f32 = 3.0 * TAU_S;
const MAX_GRAINS: usize = 600;
/// Length of the snow plow (its right end is the front face of the blade), its height with
/// the beacon and the height of its blade, pt: the blade is taller than the fullest layer
/// ([`SURFACE_MAX_PT`]), and the vehicle is twice the size of the first one in every part.
const PLOW_LEN_PT: f32 = 116.0;
const PLOW_TALL_PT: f32 = 84.0;
const BLADE_PT: f32 = 48.0;
const _: () = assert!(BLADE_PT > SURFACE_MAX_PT, "the blade clears a full layer");
/// Seconds the plow takes to cross the visible width at cruise, the limits of its cruise
/// speed, pt/s, and how fast it gains and loses speed, pt/s^2.
const PLOW_CROSS_S: f32 = 7.0;
const PLOW_SPEED_PT: (f32, f32) = (100.0, 300.0);
const PLOW_ACCEL_PT: f32 = 400.0;
/// Radius of its wheels, pt: they turn by the distance driven over it.
const WHEEL_PT: f32 = 13.0;
/// It stops this far before Father Frost, pt (from the toe of its heap).
const GAP_PT: f32 = 12.0;
/// The heap ahead of the blade is this many pt long per pt of height (the slope snow rests
/// at); it is never higher than the blade.
const HEAP_RUN: f32 = 1.5;
/// Snow thrown out of the chute: the volume of one particle, pt^2, how many leave in one step
/// at most (beyond it each carries more), its life, s, the pull on it, pt/s^2, and the most
/// that fly at once.
const JET_PT2: f32 = 12.0;
const JETS_PER_STEP: usize = 4;
const JET_S: f32 = 0.9;
const JET_GRAVITY_PT: f32 = 250.0;
const MAX_JETS: usize = 240;
/// The chute's mouth: pt from the plow's rear end, pt above the bottom edge.
const CHUTE_PT: (f32, f32) = (14.0, 72.0);
/// The snow lying on the plow: at most this high, pt, in columns of [`COL_PT`], less a fixed
/// relief of up to [`CAP_RELIEF_PT`] ([`cap_max`]).
const CAP_MAX_PT: f32 = 3.0;
const CAP_RELIEF_PT: f32 = 1.0;
const CAP_COLS: usize = 58;
/// Blinks of the plow's beacon per second.
const BEACON_HZ: f32 = 2.0;
/// The puff of snow where Father Frost lands: flakes per pt of snow depth, the most of them,
/// the pull on them, pt/s^2, and the speed, pt/s, at which one falls on as a flake.
const PUFF_PER_PT: f32 = 2.4;
const MAX_PUFF: usize = 40;
/// Seconds his landing lasts from the first touch (the impact, the bounce, the flop onto his
/// back): while it does, the snow his body presses throws up the puff.
const IMPACT_S: f32 = 1.0;
/// Radius of a puff flake, pt: in the thinnest snow, and in a full layer.
const PUFF_R_PT: (f32, f32) = (0.7, 1.0);
const PUFF_GRAVITY_PT: f32 = 420.0;
const PUFF_FALL_PT: f32 = 50.0;
/// Flakes resting on Father Frost at once, at most. A flake rides the part of him it lies on
/// while that part drops less than [`RIDE_PT`] in one step, pt; one he walks into is pushed
/// aside by at most [`SIDE_PT`].
const MAX_RESTING: usize = 80;
const RIDE_PT: f32 = 3.0;
const SIDE_PT: f32 = 12.0;
/// New drops per second per point of sheet width (110/s over a 892 pt wide sheet).
const RAIN_RATE: f32 = 110.0 / 892.0;
/// New flakes per second per point of sheet width (40/s over a 892 pt wide sheet).
const SNOW_RATE: f32 = 40.0 / 892.0;
/// Horizontal drift of a drop per unit of fall (a light wind).
const WIND: f32 = 0.13;
/// Pull on the splash droplets, pt/s^2.
const GRAVITY_PT: f32 = 900.0;
/// How long a ripple on the bottom edge lasts, s.
const RIPPLE_S: f32 = 0.3;
/// Upper bounds of live particles per window (a very wide window stays cheap).
const MAX_DROPS: usize = 700;
const MAX_FLAKES: usize = 700;
const MAX_SPRAY: usize = 500;
/// Diameter of the weather button, pt, and its gap to the right edge of the content area.
const BUTTON_PT: f32 = 26.0;
const BUTTON_INSET_PT: f32 = 12.0;
/// Gap between the weather button and the clear button below it, pt.
const BUTTON_GAP_PT: f32 = 8.0;

/// The next random fraction in `0..1` of the xorshift64* sequence in `state`.
fn unit_of(state: &mut u64) -> f32 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
}

/// The relief of a layer of `n` columns: how far each column's limit stands below the caps,
/// pt, in `0..RELIEF_PT`. Three waves [`RELIEF_WAVE_PT`] long with random lengths and phases
/// from `seed`; the same seed gives the same relief. It is never steeper than 0.63 pt per pt,
/// so the settling (1.6 pt between columns) leaves it as it is.
fn relief(seed: u64, n: usize) -> Vec<f32> {
    const AMP: [f32; 3] = [1.0, 0.6, 0.35];
    let mut state = (seed ^ 0x9E37_79B9_7F4A_7C15) | 1;
    let waves = AMP.map(|a| {
        let len = RELIEF_WAVE_PT.0 + (RELIEF_WAVE_PT.1 - RELIEF_WAVE_PT.0) * unit_of(&mut state);
        (a, 2.0 * PI / len, 2.0 * PI * unit_of(&mut state))
    });
    let sum: f32 = AMP.iter().sum();
    (0..n)
        .map(|i| {
            let x = (i as f32 + 0.5) * COL_PT;
            let s: f32 = waves
                .iter()
                .map(|(a, k, phase)| a * (k * x + phase).sin())
                .sum();
            (RELIEF_PT * 0.5 * (1.0 + s / sum)).clamp(0.0, RELIEF_PT)
        })
        .collect()
}

/// The most snow column `i` of the plow holds, pt: [`CAP_MAX_PT`] less a fixed relief of two
/// waves, so that a full load on its roof is not a straight line either.
fn cap_max(i: usize) -> f32 {
    let x = (i as f32 + 0.5) * COL_PT;
    let s = (x * 2.0 * PI / 26.0 + 0.7).sin() + 0.5 * (x * 2.0 * PI / 41.0 + 2.1).sin();
    CAP_MAX_PT - CAP_RELIEF_PT * 0.5 * (1.0 + s / 1.5)
}

/// A seed that differs between windows and launches (the clock's nanoseconds).
#[must_use]
pub(crate) fn seed_of_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0x5EED, |d| d.as_nanos() as u64)
}

/// The weather after `w` on the button's cycle: clear, rain, snow, clear.
#[must_use]
pub(crate) fn next(w: Weather) -> Weather {
    match w {
        Weather::Clear => Weather::Rain,
        Weather::Rain => Weather::Snow,
        Weather::Snow => Weather::Clear,
    }
}

/// What the notice says after a click.
#[must_use]
pub(crate) fn label(w: Weather) -> &'static str {
    match w {
        Weather::Clear => "clear",
        Weather::Rain => "rain",
        Weather::Snow => "snow",
    }
}

#[derive(Debug, Clone, Copy)]
struct RainDrop {
    x: f32,
    y: f32,
    /// Fall speed, px/s.
    v: f32,
    /// Streak length, px.
    len: f32,
}

#[derive(Debug, Clone, Copy)]
struct Flake {
    /// Centre of the sway, px.
    x0: f32,
    /// Where it is now, px.
    x: f32,
    y: f32,
    v: f32,
    /// Radius, px.
    r: f32,
    phase: f32,
    omega: f32,
    sway: f32,
    /// It slid off Father Frost when too many lay on him: it falls past him.
    loose: bool,
}

impl Flake {
    /// Its volume, pt^2.
    fn volume(&self, scale: f32) -> f32 {
        let r = self.r / scale;
        PI * r * r
    }
}

#[derive(Debug, Clone, Copy)]
struct Spray {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    t: f32,
    life: f32,
}

#[derive(Debug, Clone, Copy)]
struct Ripple {
    x: f32,
    y: f32,
    t: f32,
}

/// A landed flake lying on the surface until it has merged into the layer.
#[derive(Debug, Clone, Copy)]
struct Grain {
    /// Where it lies, pt from the left edge of the area.
    x: f32,
    /// Its radius when it landed, pt.
    r: f32,
    /// Seconds it has lain.
    age: f32,
}

impl Grain {
    /// Its radius now, pt: its volume compacts as the fresh snow under it does.
    fn radius(&self) -> f32 {
        self.r * (-self.age / (2.0 * TAU_S)).exp()
    }
}

/// The landing of Father Frost in the snow: the seconds it still lasts, the pressed snow not
/// yet thrown up (pt^2), the puff flakes thrown so far, and what the depth of the snow at the
/// first touch allows: that many flakes of that radius (pt), thrown that hard (`0.5..=1`).
#[derive(Debug, Clone, Copy)]
struct Impact {
    left: f32,
    credit: f32,
    thrown: usize,
    most: usize,
    r: f32,
    strength: f32,
}

/// A flake of the puff thrown up where Father Frost landed: it flies up, and falls on as a
/// flake.
#[derive(Debug, Clone, Copy)]
struct Puff {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    /// Radius, px.
    r: f32,
}

/// Snow thrown out of the plow's chute: it flies up and fades.
#[derive(Debug, Clone, Copy)]
struct Jet {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    t: f32,
    /// The snow it carries, pt^2.
    vol: f32,
}

/// The snow plow on its drive from beyond the left edge of the area to beyond the right one.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Plow {
    /// The front face of the blade, pt from the left edge of the area.
    x: f32,
    /// Its speed, pt/s.
    v: f32,
    /// How far its wheels have turned, rad.
    turn: f32,
    /// Seconds since it set off (the beacon).
    t: f32,
    /// The heap ahead of the blade, pt^2 (height times width).
    carried: f32,
    /// Snow in the blower on its way to the chute, pt^2.
    out: f32,
    /// Snow thrown out of the chute so far, pt^2.
    thrown: f32,
    /// Snow its blade has taken off the ground so far, pt^2.
    removed: f32,
    /// Snow that fell on it or that it ran into, pt^2.
    caught: f32,
    /// The snow lying on it, pt per column from its rear end.
    cap: [f32; CAP_COLS],
}

impl Plow {
    /// Height of the heap at the blade, pt: a triangle [`HEAP_RUN`] times as long as it is
    /// high holds the snow carried.
    fn heap(&self) -> f32 {
        (2.0 * self.carried.max(0.0) / HEAP_RUN).sqrt()
    }

    /// Length of the heap ahead of the blade, pt.
    fn run(&self) -> f32 {
        self.heap() * HEAP_RUN
    }

    /// The snow lying on it, pt^2.
    #[cfg(test)]
    fn cap_volume(&self) -> f32 {
        self.cap.iter().sum::<f32>() * COL_PT
    }

    /// The snow a heap `run` pt long holds, pt^2.
    fn heap_of(run: f32) -> f32 {
        run.max(0.0) * run.max(0.0) / (2.0 * HEAP_RUN)
    }
}

/// The upward face of the plow `u` pt from its rear end: its height above the bottom edge, pt,
/// and whether it is the chute (what falls there leaves with the jet). `None` beyond the plow.
fn face(u: f32) -> Option<(f32, bool)> {
    if !(0.0..PLOW_LEN_PT).contains(&u) {
        return None;
    }
    Some(match u {
        u if u < 12.0 => (46.0, false),
        u if u < 32.0 => (76.0, true),
        u if u < 44.0 => (46.0, false),
        u if u < 88.0 => (74.0, false),
        u if u < 92.0 => (46.0, false),
        u if u < 106.0 => (24.0, false),
        _ => (BLADE_PT, false),
    })
}

/// The face under column `k` of the plow's snow cap.
fn cap_face(k: usize) -> Option<(f32, bool)> {
    face(k as f32 * COL_PT + COL_PT / 2.0)
}

/// What a falling thing meets on the plow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    /// A column of its snow cap.
    Cap(usize),
    Chute,
    Heap,
}

/// Keeps a flake that has just fallen `fall` px out of Father Frost: one that met him from
/// above comes to rest on him (returns `true`); one he moved into is pushed out the shortest
/// way, beside him, below him or onto him.
fn keep_out(o: &Outline, f: &mut Flake, fall: f32, scale: f32) -> bool {
    let col = f.x.floor() as i32;
    let (y0, y1) = (f.y - f.r, f.y + f.r);
    let inside = |c: i32| {
        o.at(c)
            .filter(|[top, bot]| y1 >= *top as f32 && y0 <= *bot as f32)
    };
    let Some([top, bot]) = inside(col) else {
        return false;
    };
    let (up, down) = (y1 - top as f32, bot as f32 - y0);
    if up <= fall + RIDE_PT * scale {
        f.y = top as f32 - f.r;
        return true;
    }
    let reach = (SIDE_PT * scale) as i32;
    let side = (1..=reach).find_map(|k| {
        if inside(col + k).is_none() {
            Some(k)
        } else if inside(col - k).is_none() {
            Some(-k)
        } else {
            None
        }
    });
    match side {
        Some(k) if (k.abs() as f32) <= up.min(down) => {
            f.x += k as f32;
            f.x0 += k as f32;
            false
        }
        _ if down < up => {
            f.y = bot as f32 + f.r;
            false
        }
        _ => {
            f.y = top as f32 - f.r;
            true
        }
    }
}

/// The weather of one window: the falling particles, the splashes, the snow layer, Father
/// Frost as it meets him and the plow.
#[derive(Debug, Clone)]
pub(crate) struct Sky {
    drops: Vec<RainDrop>,
    flakes: Vec<Flake>,
    spray: Vec<Spray>,
    ripples: Vec<Ripple>,
    /// Packed snow per column, pt.
    packed: Vec<f32>,
    /// The fresh, fluffy snow on it per column, pt.
    fresh: Vec<f32>,
    /// Depth of the prints per column below that surface, pt; empty while there are none.
    dents: Vec<f32>,
    /// The landed flakes still lying on the surface, oldest first.
    grains: VecDeque<Grain>,
    /// Seconds since the layer began to melt away, while it does (the snow stopped).
    thaw: Option<f32>,
    /// Father Frost while he is in the window ([`Self::meet`]).
    body: Option<Body>,
    /// He has touched the snow in this appearance (only a landing on his back throws a puff).
    landed: bool,
    /// His landing in the snow while it lasts.
    impact: Option<Impact>,
    /// The flakes resting on him, oldest first.
    resting: Vec<Flake>,
    /// The puff of snow thrown up where he landed.
    puffs: Vec<Puff>,
    /// The snow plow while it drives, and the snow its chute has thrown out.
    plow: Option<Plow>,
    jets: Vec<Jet>,
    /// Fractions of a particle carried to the next step.
    rain_debt: f32,
    snow_debt: f32,
    /// Seconds stepped so far (the flakes' sway).
    t: f32,
    /// Width of the area the layer was built for, px.
    width: f32,
    /// How far each column's limit stands below the caps, pt ([`relief`]).
    relief: Vec<f32>,
    /// The seed of the window's reliefs and the layers built so far (each gets its own).
    relief_seed: u64,
    layers: u64,
    /// The packed snow a new layer starts with, pt ([`Self::sow`]).
    sown: f32,
    rng: u64,
}

impl Default for Sky {
    fn default() -> Self {
        Self::new(0x5EED_CAFE)
    }
}

impl Sky {
    /// An empty sky; `seed` fixes the random sequence (tests).
    #[must_use]
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            drops: Vec::new(),
            flakes: Vec::new(),
            spray: Vec::new(),
            ripples: Vec::new(),
            packed: Vec::new(),
            fresh: Vec::new(),
            dents: Vec::new(),
            grains: VecDeque::new(),
            thaw: None,
            body: None,
            landed: false,
            impact: None,
            resting: Vec::new(),
            puffs: Vec::new(),
            plow: None,
            jets: Vec::new(),
            rain_debt: 0.0,
            snow_debt: 0.0,
            t: 0.0,
            width: 0.0,
            relief: Vec::new(),
            relief_seed: seed,
            layers: 0,
            sown: 0.0,
            rng: seed | 1,
        }
    }

    /// A random fraction in `0..1` (xorshift64*).
    fn unit(&mut self) -> f32 {
        unit_of(&mut self.rng)
    }

    /// The highest the surface of column `i` stands, pt: [`SURFACE_MAX_PT`] less the relief.
    fn surface_max(&self, i: usize) -> f32 {
        SURFACE_MAX_PT - self.relief.get(i).copied().unwrap_or(0.0)
    }

    /// The most packed snow column `i` takes, pt: [`PACKED_MAX_PT`] less the relief.
    fn packed_max(&self, i: usize) -> f32 {
        PACKED_MAX_PT - self.relief.get(i).copied().unwrap_or(0.0)
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }

    /// Whether anything is still on screen or falling (the frames keep coming until it is
    /// gone, also after the sky cleared).
    #[must_use]
    pub(crate) fn busy(&self) -> bool {
        !self.drops.is_empty()
            || !self.flakes.is_empty()
            || !self.spray.is_empty()
            || !self.ripples.is_empty()
            || !self.resting.is_empty()
            || !self.puffs.is_empty()
            || !self.jets.is_empty()
            || self.plow.is_some()
            || self.lies()
    }

    /// Clears everything at once (Reduce Motion, plain mode).
    pub(crate) fn clear(&mut self) {
        self.drops.clear();
        self.flakes.clear();
        self.spray.clear();
        self.ripples.clear();
        self.resting.clear();
        self.puffs.clear();
        self.impact = None;
        self.jets.clear();
        self.packed.iter_mut().for_each(|h| *h = 0.0);
        self.fresh.iter_mut().for_each(|h| *h = 0.0);
        self.plow = None;
        self.no_layer();
    }

    /// The layer is gone, and the prints and the grains with it.
    fn no_layer(&mut self) {
        self.thaw = None;
        self.dents = Vec::new();
        self.grains.clear();
    }

    /// A new layer starts with `pt` of packed snow (the demo hook `INKTERM_SNOW_E2E`); one
    /// that lies already is raised to it.
    #[cfg_attr(
        not(any(test, feature = "e2e-hooks")),
        allow(dead_code, reason = "the demo hook and the tests")
    )]
    pub(crate) fn sow(&mut self, pt: f32) {
        self.sown = if pt.is_finite() {
            pt.clamp(0.0, PACKED_MAX_PT)
        } else {
            0.0
        };
        for i in 0..self.packed.len() {
            self.packed[i] = self.packed[i].max(self.sown.min(self.packed_max(i)));
        }
    }

    /// Whether snow lies in the window (it may be thin).
    #[must_use]
    pub(crate) fn lies(&self) -> bool {
        self.packed.iter().any(|h| *h > 0.0) || self.fresh.iter().any(|h| *h > 0.0)
    }

    /// Father Frost as he is in the window now (`None`: he is not there). While he is, the
    /// snow gives way under him, flakes rest on him and the plow keeps
    /// off him.
    pub(crate) fn meet(&mut self, body: Option<Body>) {
        if body.is_none() {
            self.landed = false;
            self.impact = None;
        }
        self.body = body;
    }

    /// Sends the snow plow: it sets off from beyond the left edge, clears everything its blade
    /// passes (prints included) and leaves past the right edge. Returns `false`, and changes
    /// nothing, while one is driving.
    pub(crate) fn send_plow(&mut self) -> bool {
        if self.plow.is_some() {
            return false;
        }
        self.plow = Some(Plow {
            x: 0.0,
            v: 0.0,
            turn: 0.0,
            t: 0.0,
            carried: 0.0,
            out: 0.0,
            thrown: 0.0,
            removed: 0.0,
            caught: 0.0,
            cap: [0.0; CAP_COLS],
        });
        true
    }

    /// The snow in column `i` without the prints, pt: the packed snow and the fresh snow on it.
    fn base(&self, i: usize) -> f32 {
        self.packed.get(i).copied().unwrap_or(0.0) + self.fresh.get(i).copied().unwrap_or(0.0)
    }

    /// The layer's height in column `i` as it is drawn, pt: the snow less the print there.
    fn surface(&self, i: usize) -> f32 {
        self.base(i) - self.dents.get(i).copied().unwrap_or(0.0)
    }

    /// The surface under `x` (window px), pt above the bottom edge.
    fn surface_at(&self, area: &Rect, scale: f32, x: f32) -> f32 {
        let col = ((x - area.x0) / (COL_PT * scale)).floor();
        if col >= 0.0 {
            self.surface(col as usize)
        } else {
            0.0
        }
    }

    /// The mean height of the snow without the prints, pt.
    #[cfg(test)]
    fn mean(&self) -> f32 {
        if self.packed.is_empty() {
            return 0.0;
        }
        (0..self.packed.len()).map(|i| self.base(i)).sum::<f32>() / self.packed.len() as f32
    }

    /// The state of the layer and of what is on it in one line (the captures' log).
    #[cfg(test)]
    fn report(&self) -> String {
        let n = self.packed.len().max(1) as f32;
        let high = (0..self.packed.len())
            .map(|i| self.base(i))
            .fold(0.0, f32::max);
        let low = (0..self.packed.len())
            .map(|i| self.base(i))
            .fold(high, f32::min);
        format!(
            "packed {:.2} pt + fresh {:.2} pt (lowest {low:.2}, highest {high:.2}), {} grains, \
             {} flakes, {} on him, {} puff, {} print columns, plow {:?}, {} jets",
            self.packed.iter().sum::<f32>() / n,
            self.fresh.iter().sum::<f32>() / n,
            self.grains.len(),
            self.flakes.len(),
            self.resting.len(),
            self.puffs.len(),
            self.dents.iter().filter(|d| **d > 0.0).count(),
            self.plow.map(|p| (p.x, p.v, p.carried, p.thrown)),
            self.jets.len()
        )
    }

    /// The bottom edge under `x` (window px): the sheet's bottom, raised by the snow there.
    fn ground(&self, area: &Rect, scale: f32, x: f32) -> f32 {
        area.y1 - scale - self.surface_at(area, scale, x) * scale
    }

    /// The top of the plow under `x` (window px): the y of the face there, with the snow on it,
    /// or of its heap. `None` where the plow is not.
    fn plow_top(&self, p: &Plow, area: &Rect, scale: f32, x: f32) -> Option<(f32, Face)> {
        let u = (x - area.x0) / scale - (p.x - PLOW_LEN_PT);
        if let Some((v, chute)) = face(u) {
            let k = ((u / COL_PT) as usize).min(CAP_COLS - 1);
            let on = if chute { Face::Chute } else { Face::Cap(k) };
            return Some((area.y1 - (v + p.cap[k]) * scale, on));
        }
        let (d, high) = (u - PLOW_LEN_PT, p.heap());
        let run = high * HEAP_RUN;
        (d >= 0.0 && d < run).then(|| {
            let h = self.surface_at(area, scale, x) + high * (1.0 - d / run);
            (area.y1 - h * scale, Face::Heap)
        })
    }

    /// The mean snow height (pt) over the window px span `[x0, x1]` of `area`, the layer without
    /// the prints in it (0 where there is none): what the wanderer stands on, so his own prints
    /// never move him. Only the part of the span inside the area counts, and beyond the area
    /// its edge column does (he walks out of it on the level he walked on).
    #[must_use]
    pub(crate) fn depth(&self, area: &Rect, scale: f32, x0: f32, x1: f32) -> f32 {
        let col = COL_PT * scale;
        if !(col > 0.0 && x1 > x0) || self.packed.is_empty() {
            return 0.0;
        }
        let n = self.packed.len();
        let first = (((x0 - area.x0) / col).floor().max(0.0) as usize).min(n - 1);
        let last = (((x1 - area.x0) / col).ceil().max(0.0) as usize).clamp(first + 1, n);
        let sum: f32 = (first..last)
            .map(|i| self.base(i))
            .filter(|h| *h > 0.05)
            .sum();
        sum / (last - first) as f32
    }

    /// How far the snow raises a visitor's ground where he stands (pt, negative: up; 0 on
    /// bare ground or below an upper pane): the ground line over the x span `[x0, x1]` (pt) of
    /// the area he needs unlit (`Visitor::unlit_box`) in the pane `anchor`, as he stands on it,
    /// in `area` at `scale` px per pt. That area rises with it.
    #[must_use]
    pub(crate) fn stand_lift(
        &self,
        area: &Rect,
        scale: f32,
        anchor: &Anchor,
        [x0, x1]: [f64; 2],
    ) -> f64 {
        let k = f64::from(scale);
        let depth = self.depth(area, scale, (x0 * k) as f32, (x1 * k) as f32);
        wanderer::snow_floor(anchor, f64::from(depth), f64::from(area.y1) / k, 0.0)
    }

    /// Seconds until the plow is out of the way of a place Father Frost would land on: the
    /// window px span `span` of `area`, his ground line at `floor` (window px). `None` when it
    /// is not in his way: no plow drives, it has passed, it can still stop before the place, or
    /// he is not on its level.
    #[must_use]
    pub(crate) fn plow_blocks(
        &self,
        area: &Rect,
        scale: f32,
        span: [f32; 2],
        floor: f32,
    ) -> Option<f32> {
        let p = self.plow?;
        if scale <= 0.0 || (area.y1 - floor) / scale >= PLOW_TALL_PT {
            return None;
        }
        let (a, b) = ((span[0] - area.x0) / scale, (span[1] - area.x0) / scale);
        let rear = p.x - PLOW_LEN_PT;
        // Where its heap would end if it braked now, with the gap it keeps (the heap may still
        // grow to its full length on the way).
        let reach = p.x + BLADE_PT * HEAP_RUN + GAP_PT + p.v * p.v / (2.0 * PLOW_ACCEL_PT) + 2.0;
        if rear >= b || reach <= a {
            return None;
        }
        let cruise = Self::cruise(area.w() / scale);
        Some(((b - rear) / cruise + (cruise - p.v).max(0.0) / PLOW_ACCEL_PT).max(0.1))
    }

    /// The plow's cruise speed in an area `width_pt` wide, pt/s.
    fn cruise(width_pt: f32) -> f32 {
        (width_pt / PLOW_CROSS_S).clamp(PLOW_SPEED_PT.0, PLOW_SPEED_PT.1)
    }

    /// Moves the weather on by `dt` seconds over `area` (window px, `scale` px per pt):
    /// new particles for `weather`, falls, splashes, the layer growing, compacting or melting,
    /// Father Frost's prints, the plow.
    pub(crate) fn step(&mut self, weather: Weather, area: &Rect, scale: f32, dt: f32) {
        if !(dt.is_finite() && dt > 0.0) || area.w() <= 1.0 || area.h() <= 1.0 || scale <= 0.0 {
            return;
        }
        let dt = dt.min(0.05);
        self.t += dt;
        if (area.w() - self.width).abs() > 0.5 {
            // A resized window starts a fresh layer: the old columns no longer line up. A plow
            // on its way through the old layer is gone with it.
            if self.width > 0.0 {
                self.plow = None;
            }
            self.width = area.w();
            let n = (area.w() / (COL_PT * scale)).ceil() as usize;
            // Each layer gets a relief of its own, fixed until the next one.
            self.layers += 1;
            let seed = self.relief_seed ^ self.layers.wrapping_mul(0xD1B5_4A32_D192_ED03);
            self.relief = relief(seed, n);
            self.packed = (0..n).map(|i| self.sown.min(self.packed_max(i))).collect();
            self.fresh = vec![0.0; n];
            self.no_layer();
        }
        let width_pt = area.w() / scale;
        if weather == Weather::Rain {
            self.rain_debt += dt * RAIN_RATE * width_pt;
            while self.rain_debt >= 1.0 {
                self.rain_debt -= 1.0;
                if self.drops.len() < MAX_DROPS {
                    let drop = RainDrop {
                        x: self.range(area.x0 - 40.0 * scale, area.x1),
                        y: self.range(area.y0 - 30.0 * scale, area.y0),
                        v: self.range(527.0, 697.0) * scale,
                        len: self.range(5.0, 9.0) * scale,
                    };
                    self.drops.push(drop);
                }
            }
        }
        if weather == Weather::Snow {
            self.snow_debt += dt * SNOW_RATE * width_pt;
            while self.snow_debt >= 1.0 {
                self.snow_debt -= 1.0;
                if self.flakes.len() < MAX_FLAKES {
                    let x0 = self.range(area.x0, area.x1);
                    let flake = Flake {
                        x0,
                        x: x0,
                        y: area.y0 - 4.0 * scale,
                        v: self.range(45.0, 80.0) * scale,
                        r: self.range(1.1, 2.5) * scale,
                        phase: self.range(0.0, std::f32::consts::TAU),
                        omega: self.range(0.7, 1.8),
                        sway: self.range(6.0, 16.0) * scale,
                        loose: false,
                    };
                    self.flakes.push(flake);
                }
            }
        }
        self.fall_rain(area, scale, dt);
        self.fall_snow(area, scale, dt);
        self.fly(scale, dt);
        self.imprint(area, scale, dt);
        self.settle(weather, dt);
        self.drive(area, scale, dt);
        self.lie(dt);
        self.trim_prints();
    }

    fn fall_rain(&mut self, area: &Rect, scale: f32, dt: f32) {
        let mut landed = Vec::new();
        let mut drops = std::mem::take(&mut self.drops);
        drops.retain_mut(|d| {
            d.y += d.v * dt;
            d.x += d.v * WIND * dt;
            let g = self.ground(area, scale, d.x);
            if d.y >= g {
                landed.push((d.x, g));
                false
            } else {
                true
            }
        });
        self.drops = drops;
        for (x, g) in landed {
            if x < area.x0 || x > area.x1 {
                continue;
            }
            self.ripples.push(Ripple { x, y: g, t: 0.0 });
            let n = 2 + (self.unit() * 3.0) as usize;
            for _ in 0..n {
                if self.spray.len() >= MAX_SPRAY {
                    break;
                }
                let s = Spray {
                    x,
                    y: g - scale,
                    vx: self.range(-35.0, 35.0) * scale,
                    vy: self.range(-100.0, -50.0) * scale,
                    t: 0.0,
                    life: self.range(0.28, 0.45),
                };
                self.spray.push(s);
            }
        }
        let bottom = area.y1;
        for s in &mut self.spray {
            s.t += dt;
            s.vy += GRAVITY_PT * scale * dt;
            s.x += s.vx * dt;
            s.y += s.vy * dt;
        }
        self.spray.retain(|s| s.t < s.life && s.y <= bottom);
        for r in &mut self.ripples {
            r.t += dt;
        }
        self.ripples.retain(|r| r.t < RIPPLE_S);
    }

    fn fall_snow(&mut self, area: &Rect, scale: f32, dt: f32) {
        let t = self.t;
        let body = self.body.take();
        let outline = body.as_ref().and_then(|b| b.outline.as_ref());
        // The flakes resting on Father Frost ride the part of him they lie on; where he has
        // moved away from under one, it falls on.
        let mut flakes = std::mem::take(&mut self.flakes);
        let mut resting = std::mem::take(&mut self.resting);
        let mut free = |mut f: Flake| {
            f.x0 = f.x - (f.phase + f.omega * t).sin() * f.sway;
            flakes.push(f);
        };
        resting.retain_mut(|f| {
            let top = outline
                .and_then(|o| o.at(f.x.floor() as i32))
                .map(|c| c[0] as f32);
            match top {
                Some(top) if top - (f.y + f.r) <= RIDE_PT * scale => {
                    f.y = top - f.r;
                    true
                }
                _ => {
                    free(*f);
                    false
                }
            }
        });
        let mut plow = self.plow;
        let mut landed = Vec::new();
        flakes.retain_mut(|f| {
            let fall = f.v * dt;
            f.y += fall;
            f.x = f.x0 + (f.phase + f.omega * t).sin() * f.sway;
            // The plow takes up what falls on it and what it runs into.
            if let Some(p) = &mut plow
                && let Some((top, on)) = self.plow_top(p, area, scale, f.x)
                && f.y + f.r >= top
            {
                let volume = f.volume(scale);
                p.caught += volume;
                match on {
                    Face::Cap(k) => Self::cap(p, k, volume),
                    Face::Chute => p.out += volume,
                    Face::Heap => p.carried += volume,
                }
                return false;
            }
            if !f.loose
                && let Some(o) = outline
                && keep_out(o, f, fall, scale)
            {
                resting.push(*f);
                return false;
            }
            if f.y + f.r >= self.ground(area, scale, f.x) {
                landed.push((f.x, f.r));
                false
            } else {
                true
            }
        });
        // Too many on him: the oldest slide off and fall past him.
        while resting.len() > MAX_RESTING {
            let mut f = resting.remove(0);
            f.loose = true;
            f.x0 = f.x - (f.phase + f.omega * t).sin() * f.sway;
            flakes.push(f);
        }
        self.flakes = flakes;
        self.resting = resting;
        self.plow = plow;
        self.body = body;
        let col_px = COL_PT * scale;
        for (x, r) in landed {
            let r_pt = r / scale;
            let c = ((x - area.x0) / col_px).floor() as isize;
            self.deposit(c, PI * r_pt * r_pt);
            if c >= 0 && (c as usize) < self.packed.len() {
                self.grains.push_back(Grain {
                    x: (x - area.x0) / scale,
                    r: r_pt,
                    age: 0.0,
                });
            }
        }
        while self.grains.len() > MAX_GRAINS {
            self.grains.pop_front();
        }
    }

    /// Snow lands on the plow's column `k`: spread over the columns of the same face around it
    /// like a flake on the ground, up to [`cap_max`] high; what does not fit is drawn into
    /// the blower.
    fn cap(p: &mut Plow, k: usize, volume: f32) {
        let level = cap_face(k).map_or(0.0, |f| f.0);
        let same = |i: usize| cap_face(i).is_some_and(|f| !f.1 && (f.0 - level).abs() < 0.5);
        let bell = |i: usize| {
            let d = i as f32 - k as f32;
            (-d * d / 4.0).exp()
        };
        let cols = k.saturating_sub(3)..(k + 4).min(CAP_COLS);
        let total: f32 = cols.clone().filter(|i| same(*i)).map(bell).sum();
        if total <= 0.0 {
            p.out += volume;
            return;
        }
        for i in cols.filter(|i| same(*i)) {
            let add = volume * bell(i) / total / COL_PT;
            let take = add.min(cap_max(i) - p.cap[i]).max(0.0);
            p.cap[i] += take;
            p.out += (add - take) * COL_PT;
        }
    }

    /// A landed flake stays where it landed: its whole `volume` (pt^2) joins the fresh snow of
    /// the columns around column `c`, as a bell over +-3 columns, so that the added heights
    /// times the column width add up to the volume. In a print it fills the print first. What
    /// would stand above its limit ([`Self::surface_max`]) is pressed into the packed snow at
    /// once.
    fn deposit(&mut self, c: isize, volume: f32) {
        let bell = |i: usize| {
            let k = i as f32 - c as f32;
            (-k * k / 4.0).exp()
        };
        let cols = (c - 3).max(0) as usize..((c + 4).max(0) as usize).min(self.packed.len());
        let total: f32 = cols.clone().map(bell).sum();
        if total <= 0.0 {
            return;
        }
        for i in cols {
            let mut add = volume * bell(i) / total / COL_PT;
            if let Some(d) = self.dents.get_mut(i) {
                let fill = add.min(*d);
                *d -= fill;
                add -= fill;
            }
            self.fresh[i] += add;
            self.press(i);
        }
    }

    /// No column stands above its limit ([`Self::surface_max`]): the fresh snow beyond it
    /// compacts at once.
    fn press(&mut self, i: usize) {
        let over = self.packed[i] + self.fresh[i] - self.surface_max(i);
        if over > 0.0 {
            // A tenth of what compacts stays as height while the packed snow has room for it,
            // so a little more than the excess goes.
            let room = (self.packed_max(i) - self.packed[i]).max(0.0);
            let mut gone = over / (1.0 - KEEP);
            if KEEP * gone > room {
                gone = over + room;
            }
            let gone = gone.min(self.fresh[i]);
            self.fresh[i] -= gone;
            self.packed[i] = (self.packed[i] + KEEP * gone).min(self.packed_max(i));
        }
    }

    /// The puff of Father Frost's landing flies up and falls on as flakes; the snow out of the
    /// plow's chute flies up and fades.
    fn fly(&mut self, scale: f32, dt: f32) {
        let mut down = Vec::new();
        self.puffs.retain_mut(|p| {
            p.vy += PUFF_GRAVITY_PT * scale * dt;
            p.vx *= (-2.5 * dt).exp();
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            if p.vy >= PUFF_FALL_PT * scale {
                down.push(*p);
                false
            } else {
                true
            }
        });
        for p in down {
            self.flakes.push(Flake {
                x0: p.x,
                x: p.x,
                y: p.y,
                v: p.vy,
                r: p.r,
                phase: 0.0,
                omega: 0.0,
                sway: 0.0,
                loose: false,
            });
        }
        for j in &mut self.jets {
            j.t += dt;
            j.vy += JET_GRAVITY_PT * scale * dt;
            j.x += j.vx * dt;
            j.y += j.vy * dt;
        }
        self.jets.retain(|j| j.t < JET_S);
    }

    /// The snow gives way under Father Frost: wherever his body or a boot reaches below the
    /// surface, the snow is pressed down to it, at once and no deeper than the line his soles
    /// stand on, so he always rests on the bottom of his own print. While he lands on his back,
    /// the snow his body presses throws up a puff.
    fn imprint(&mut self, area: &Rect, scale: f32, dt: f32) {
        let Some(body) = self.body.take() else {
            return;
        };
        if let Some(o) = &body.outline
            && !self.packed.is_empty()
        {
            let col = COL_PT * scale;
            let line = ((area.y1 - body.floor as f32) / scale).max(0.0);
            // His lowest point over each column of the layer, pt above the bottom edge.
            let first = ((o.x0 as f32 - area.x0) / col).floor().max(0.0) as usize;
            let mut low: Vec<f32> = Vec::new();
            for (k, c) in o.cols.iter().enumerate() {
                let x = o.x0 as f32 + k as f32 + 0.5 - area.x0;
                let Some([_, bot]) = c.filter(|_| x >= 0.0) else {
                    continue;
                };
                let i = (x / col) as usize;
                if i >= self.packed.len() {
                    break;
                }
                if low.len() <= i - first {
                    low.resize(i - first + 1, f32::INFINITY);
                }
                low[i - first] = low[i - first].min((area.y1 - bot as f32) / scale);
            }
            let (mut pressed, mut depth, mut cols) = (0.0, 0.0, 0.0);
            let mut span = (usize::MAX, 0);
            for (k, h) in low.iter().enumerate() {
                let i = first + k;
                let (base, had) = (self.base(i), self.dents.get(i).copied().unwrap_or(0.0));
                let d = base - h.max(line);
                if !h.is_finite() {
                    continue;
                }
                if d <= had + 0.01 {
                    // Where he stands in a print deeper than he sinks now (he lay there a
                    // moment ago), the pressed snow under him is where his soles are.
                    if had > 0.0 && *h <= line + 0.25 && d < had - 0.01 {
                        self.dents[i] = d.max(0.0);
                    }
                    continue;
                }
                if self.dents.is_empty() {
                    self.dents = vec![0.0; self.packed.len()];
                }
                self.dents[i] = d;
                pressed += (d - had) * COL_PT;
                depth += base;
                cols += 1.0;
                span = (span.0.min(i), span.1.max(i));
            }
            if cols > 0.0 {
                // The grains lying there are pressed into the print.
                let under = |x: f32| {
                    let i = (x / COL_PT) as usize;
                    i >= first && low.get(i - first).is_some_and(|h| h.is_finite())
                };
                self.grains.retain(|g| !under(g.x));
                if !self.landed && body.lying {
                    let deep = (depth / cols / PACKED_MAX_PT).clamp(0.0, 1.0);
                    self.impact = Some(Impact {
                        left: IMPACT_S,
                        credit: 0.0,
                        thrown: 0,
                        most: ((depth / cols * PUFF_PER_PT) as usize).min(MAX_PUFF),
                        r: PUFF_R_PT.0 + (PUFF_R_PT.1 - PUFF_R_PT.0) * deep,
                        strength: 0.5 + 0.5 * deep,
                    });
                }
                self.landed = true;
                // The snow that gives way under his landing body is thrown up.
                if let Some(mut hit) = self.impact {
                    hit.credit += pressed;
                    self.puff(area, scale, span, &mut hit);
                    self.impact = Some(hit);
                }
            }
        }
        if let Some(hit) = &mut self.impact {
            hit.left -= dt;
            if hit.left <= 0.0 {
                self.impact = None;
            }
        }
        self.body = Some(body);
    }

    /// Throws up the snow his landing body has just pressed out of the columns `span`: flakes
    /// out of the landing's credit (never more snow than gave way), and over the whole landing
    /// no more of them than the depth of the snow allows (none without snow).
    fn puff(&mut self, area: &Rect, scale: f32, span: (usize, usize), hit: &mut Impact) {
        let (r, strength) = (hit.r, hit.strength);
        let n = (hit.most - hit.thrown).min((hit.credit / (PI * r * r)).max(0.0) as usize);
        hit.thrown += n;
        hit.credit -= n as f32 * PI * r * r;
        let col = COL_PT * scale;
        let (x0, x1) = (
            area.x0 + span.0 as f32 * col,
            area.x0 + (span.1 + 1) as f32 * col,
        );
        for j in hit.thrown - n..hit.thrown {
            // Half of it bursts out at the two ends of the place, the rest all along it.
            let (x, vx) = match j % 4 {
                0 => (
                    self.range(x0 - 3.0 * scale, x0 + 6.0 * scale),
                    -self.range(30.0, 110.0),
                ),
                1 => (
                    self.range(x1 - 6.0 * scale, x1 + 3.0 * scale),
                    self.range(30.0, 110.0),
                ),
                _ => (self.range(x0, x1), self.range(-45.0, 45.0)),
            };
            let i = ((x - area.x0) / col).max(0.0) as usize;
            let puff = Puff {
                x,
                y: area.y1 - (self.base(i) + r) * scale,
                vx: vx * scale,
                vy: -self.range(70.0, 190.0) * strength * scale,
                r: r * scale,
            };
            self.puffs.push(puff);
        }
    }

    /// Moves `m` pt of snow from column `from` to its neighbour `to`: the fresh snow first.
    fn slide(&mut self, from: usize, to: usize, m: f32) {
        let fresh = m.min(self.fresh[from]);
        self.fresh[from] -= fresh;
        self.fresh[to] += fresh;
        let packed = (m - fresh).min(self.packed[from]);
        if packed > 0.0 {
            self.packed[from] -= packed;
            let fits = packed.min((self.packed_max(to) - self.packed[to]).max(0.0));
            self.packed[to] += fits;
            self.fresh[to] += packed - fits;
        }
    }

    /// The layer settles (no column stands much above its neighbours) and its fresh snow
    /// compacts. It stays while it snows and melts away, ever faster, once the snow has
    /// stopped.
    fn settle(&mut self, weather: Weather, dt: f32) {
        // No snow slides through the blade of the plow.
        let wall = self.plow.map(|p| (p.x / COL_PT).floor().max(0.0) as usize);
        for _ in 0..2 {
            for i in 0..self.packed.len().saturating_sub(1) {
                if wall == Some(i + 1) {
                    continue;
                }
                let d = self.base(i) - self.base(i + 1);
                if d.abs() > 1.6 {
                    let m = (d.abs() - 1.6) * 0.25;
                    if d > 0.0 {
                        self.slide(i, i + 1, m);
                    } else {
                        self.slide(i + 1, i, m);
                    }
                }
            }
        }
        // Fresh snow compacts: a tenth of what goes stays as packed height, while there is
        // room for it.
        let k = 1.0 - (-dt / TAU_S).exp();
        for i in 0..self.packed.len() {
            let mut df = self.fresh[i] * k;
            if self.fresh[i] - df < 1e-3 {
                df = self.fresh[i];
            }
            self.fresh[i] -= df;
            self.packed[i] = (self.packed[i] + KEEP * df).min(self.packed_max(i));
            self.press(i);
        }
        if weather == Weather::Snow {
            // It never melts while it snows; a thaw that had begun stops where it is.
            self.thaw = None;
        } else if self.thaw.is_some() || self.lies() {
            let m = self.thaw.unwrap_or(0.0) + dt;
            let rate = 1.2 + m * 1.4;
            let mut left = false;
            for i in 0..self.packed.len() {
                let melt = rate * dt;
                let fresh = melt.min(self.fresh[i]);
                self.fresh[i] -= fresh;
                self.packed[i] = (self.packed[i] - (melt - fresh)).max(0.0);
                left |= self.packed[i] > 0.0 || self.fresh[i] > 0.0;
            }
            if left {
                self.thaw = Some(m);
            } else {
                self.no_layer();
            }
        }
    }

    /// Where the blade's front face must stop for Father Frost, pt from the left edge of the
    /// area, and where his span begins: `None` while he is not in the plow's way (he is not
    /// there, not on its level, or behind it).
    fn stop_for(&self, p: &Plow, area: &Rect, scale: f32) -> Option<(f32, f32)> {
        let b = self.body.as_ref()?;
        if (area.y1 - b.floor as f32) / scale >= PLOW_TALL_PT {
            return None;
        }
        let edge = |x: f64| x as f32 - area.x0 / scale;
        let (from, to) = (edge(b.way[0]), edge(b.way[1]));
        (p.x - PLOW_LEN_PT < to).then(|| (from - GAP_PT - p.run(), from))
    }

    /// The plow drives on: it gains speed up to its cruise speed and brakes in time to stop
    /// [`GAP_PT`] before Father Frost, where it waits until he has gone. What the front face of
    /// its blade passes is cleared to the bare edge, prints included, and joins the heap ahead
    /// of it; what the heap cannot hold is thrown out through the chute. It is gone once its
    /// rear end has passed the right edge of the area.
    fn drive(&mut self, area: &Rect, scale: f32, dt: f32) {
        let Some(mut p) = self.plow else {
            return;
        };
        let width_pt = area.w() / scale;
        let stop = self.stop_for(&p, area, scale);
        let mut v = (p.v + PLOW_ACCEL_PT * dt).min(Self::cruise(width_pt));
        let mut dx = v * dt;
        if let Some((at, _)) = stop {
            let room = (at - p.x).max(0.0);
            v = v.min((2.0 * PLOW_ACCEL_PT * room).sqrt());
            dx = (v * dt).min(room);
            v = dx / dt;
        }
        let col = |x: f32| (x / COL_PT).floor().max(0.0) as usize;
        let from = col(p.x);
        p.x += dx;
        p.v = v;
        p.turn += dx / WHEEL_PT;
        p.t += dt;
        let to = col(p.x).min(self.packed.len());
        for i in from.min(to)..to {
            let took = self.surface(i).max(0.0) * COL_PT;
            p.removed += took;
            p.carried += took;
            self.packed[i] = 0.0;
            self.fresh[i] = 0.0;
            if let Some(d) = self.dents.get_mut(i) {
                *d = 0.0;
            }
        }
        // The heap stands on the snow ahead, never above the blade, and keeps the gap to
        // Father Frost; the blower takes the rest.
        let ahead = self.surface(to + 1).clamp(0.0, BLADE_PT);
        let mut holds = Plow::heap_of((BLADE_PT - ahead) * HEAP_RUN);
        if let Some((_, from)) = stop {
            holds = holds.min(Plow::heap_of(from - GAP_PT - p.x));
        }
        if p.carried > holds {
            p.out += p.carried - holds;
            p.carried = holds;
        }
        self.blow(&mut p, area, scale);
        self.plow = (p.x - PLOW_LEN_PT < width_pt).then_some(p);
    }

    /// The blower throws what waits in it out of the chute: particles that carry all of it
    /// between them.
    fn blow(&mut self, p: &mut Plow, area: &Rect, scale: f32) {
        if p.out < JET_PT2 {
            return;
        }
        let n = ((p.out / JET_PT2) as usize).clamp(1, JETS_PER_STEP);
        let each = p.out / n as f32;
        let (x, y) = (
            area.x0 + (p.x - PLOW_LEN_PT + CHUTE_PT.0) * scale,
            area.y1 - CHUTE_PT.1 * scale,
        );
        for _ in 0..n {
            let full = self.jets.len() >= MAX_JETS;
            if let Some(j) = self.jets.last_mut().filter(|_| full) {
                // Too many in the air: the newest carries this share too.
                j.vol += each;
            } else {
                let jet = Jet {
                    x,
                    y,
                    vx: (p.v - self.range(70.0, 150.0)) * scale,
                    vy: -self.range(235.0, 300.0) * scale,
                    t: 0.0,
                    vol: each,
                };
                self.jets.push(jet);
            }
        }
        p.thrown += p.out;
        p.out = 0.0;
    }

    /// The grains lie on: they age, and are gone once they have merged into the layer or the
    /// snow under them has gone.
    fn lie(&mut self, dt: f32) {
        if self.grains.is_empty() {
            return;
        }
        for g in &mut self.grains {
            g.age += dt;
        }
        let grains = std::mem::take(&mut self.grains);
        self.grains = grains
            .into_iter()
            .filter(|g| g.age < GRAIN_S && self.surface((g.x / COL_PT) as usize) > 0.05)
            .collect();
    }

    /// No print is deeper than the snow where it is (a layer that melts takes its prints with
    /// it); the print state goes when the last one has gone.
    fn trim_prints(&mut self) {
        if self.dents.is_empty() {
            return;
        }
        let mut any = false;
        for i in 0..self.dents.len() {
            self.dents[i] = self.dents[i].min(self.base(i));
            any |= self.dents[i] > 0.0;
        }
        if !any {
            self.dents = Vec::new();
        }
    }

    /// Adds the weather to the chrome layer (shade rectangles: hidden under the lamp).
    pub(crate) fn chrome(&self, ch: &mut Chrome, m: &Metrics, area: &Rect, scheme: Scheme) {
        let pal = Palette::of(scheme);
        let s = m.scale;
        let thin = (0.8 * s).max(1.0);
        for d in &self.drops {
            // The streak in two halves, the upper one shifted against the wind: a slant
            // without rotated rectangles.
            let top = (d.y - d.len).max(area.y0);
            if d.y <= top {
                continue;
            }
            let mid = f32::midpoint(top, d.y);
            let dx = d.len * WIND / 2.0;
            for (x, y0, y1) in [(d.x, mid, d.y), (d.x - dx, top, mid)] {
                if y1 > y0 {
                    let r = Rect {
                        x0: x - thin / 2.0,
                        y0,
                        x1: x + thin / 2.0,
                        y1,
                    };
                    chrome::fill_shaded_contrast(ch, r, thin / 2.0, pal.rain, RAIN_CONTRAST);
                }
            }
        }
        for sp in &self.spray {
            let a = 1.0 - sp.t / sp.life;
            rain_dot(ch, sp.x, sp.y, 1.3 * s, with_alpha(pal.rain, a));
        }
        for r in &self.ripples {
            let k = r.t / RIPPLE_S;
            let half = (1.2 + 12.0 * r.t) * s;
            let h = thin;
            let rect = Rect {
                x0: r.x - half,
                y0: r.y - h / 2.0,
                x1: r.x + half,
                y1: r.y + h / 2.0,
            };
            chrome::fill_shaded_contrast(
                ch,
                rect,
                h / 2.0,
                with_alpha(pal.rain, 0.6 * (1.0 - k)),
                RAIN_CONTRAST,
            );
        }
        let flake = |ch: &mut Chrome, x: f32, y: f32, r: f32| {
            dot(ch, x, y, 2.0 * r + 2.0 * s, pal.rim);
            dot(ch, x, y, 2.0 * r, pal.snow);
        };
        for f in self.flakes.iter().chain(&self.resting) {
            if f.y + f.r >= area.y0 {
                flake(ch, f.x, f.y, f.r);
            }
        }
        for p in &self.puffs {
            flake(ch, p.x, p.y, p.r);
        }
        let col = COL_PT * s;
        let (fill, rim) = self.layer_colours(&pal);
        for i in 0..self.packed.len() {
            let h = self.surface(i);
            if h <= 0.05 {
                continue;
            }
            let x0 = area.x0 + i as f32 * col;
            let x1 = (x0 + col + 0.5).min(area.x1);
            let top = area.y1 - h * s;
            let edge = Rect {
                x0,
                y0: top - s,
                x1,
                y1: area.y1,
            };
            chrome::fill_shaded(ch, edge, 0.0, rim);
            let body = Rect {
                x0,
                y0: top,
                x1,
                y1: area.y1,
            };
            chrome::fill_shaded(ch, body, 0.0, fill);
        }
        // The landed flakes lie on the surface, a little sunk into it, and shrink as they
        // merge; they sink with it.
        for g in &self.grains {
            let h = self.surface((g.x / COL_PT) as usize);
            let (r, k) = (g.radius() * s, g.radius() / g.r.max(f32::EPSILON));
            let (x, y) = (area.x0 + g.x * s, area.y1 - h * s - 0.6 * r);
            dot(ch, x, y, 2.0 * r + 2.0 * s * k, rim);
            dot(ch, x, y, 2.0 * r, fill);
        }
        if let Some(p) = &self.plow {
            self.plow_chrome(ch, s, area, &pal, p);
        }
        if !self.jets.is_empty() {
            ch.clip(Some(*area));
            for j in &self.jets {
                let d = 2.0 * (j.vol / PI).sqrt().min(4.0) * s;
                dot(ch, j.x, j.y, d, with_alpha(fill, 1.0 - j.t / JET_S));
            }
            ch.clip(None);
        }
    }

    /// The layer's body and rim colours: snow, or slush while it melts away.
    fn layer_colours(&self, pal: &Palette) -> ([f32; 4], [f32; 4]) {
        if self.thaw.is_some() {
            (pal.slush, with_alpha(pal.rain, 0.7))
        } else {
            (pal.snow, pal.rim)
        }
    }

    /// Adds the plow, clipped to `area`: the heap it pushes ahead of the blade (columns like the
    /// layer's, standing on the snow there and falling to its surface), then the vehicle with
    /// its wheels on the bottom edge, its chute and the snow lying on it.
    fn plow_chrome(&self, ch: &mut Chrome, s: f32, area: &Rect, pal: &Palette, p: &Plow) {
        ch.clip(Some(*area));
        let (fill, rim) = self.layer_colours(pal);
        let high = p.heap();
        let run = high * HEAP_RUN;
        // Columns on whole pixels from the blade on, so no seam shows between them; the first
        // one carries the rim down its back, where the heap stands above the blade.
        let edge = |k: f32| (area.x0 + (p.x + k * COL_PT) * s).round();
        let mut k = 0.0;
        while k * COL_PT < run {
            let under = self.surface_at(area, s, area.x0 + (p.x + (k + 0.5) * COL_PT) * s);
            let h = under.max(0.0) + high * (1.0 - (k + 0.5) * COL_PT / run);
            let top = area.y1 - h * s;
            let back = if k == 0.0 { s } else { 0.0 };
            for (x0, y0, colour) in [(edge(k) - back, top - s, rim), (edge(k), top, fill)] {
                let column = Rect {
                    x0,
                    y0,
                    x1: edge(k + 1.0),
                    y1: area.y1,
                };
                chrome::fill_shaded(ch, column, 0.0, colour);
            }
            k += 1.0;
        }
        // A part of the vehicle: `u` pt from its rear end, `v` pt above the bottom edge.
        let rear = area.x0 + (p.x - PLOW_LEN_PT) * s;
        let mut part = |u: [f32; 2], v: [f32; 2], radius: f32, colour: [f32; 4]| {
            let r = Rect {
                x0: rear + u[0] * s,
                y0: area.y1 - v[1] * s,
                x1: rear + u[1] * s,
                y1: area.y1 - v[0] * s,
            };
            chrome::fill_shaded(ch, r, radius * s, colour);
        };
        part([88.0, 108.0], [18.0, 24.0], 0.0, pal.tyre);
        // The chute: a pipe out of the body behind the cabin, its hood and its mouth.
        part([18.0, 28.0], [42.0, 68.0], 0.0, pal.cabin);
        part([12.0, 32.0], [64.0, 76.0], 4.0, pal.body);
        part([12.0, 18.0], [68.0, 74.0], 2.0, pal.tyre);
        part([44.0, 88.0], [42.0, 74.0], 6.0, pal.cabin);
        part([58.0, 82.0], [50.0, 68.0], 3.0, pal.glass);
        part([0.0, 92.0], [14.0, 46.0], 6.0, pal.body);
        for u in [22.0, 72.0] {
            part(
                [u - WHEEL_PT, u + WHEEL_PT],
                [0.0, 2.0 * WHEEL_PT],
                WHEEL_PT,
                pal.tyre,
            );
            part([u - 5.0, u + 5.0], [8.0, 18.0], 5.0, pal.hub);
            // Two marks on the tyre turn with the wheel.
            for side in [1.0, -1.0] {
                let (du, dv) = (side * 8.8 * p.turn.cos(), -side * 8.8 * p.turn.sin());
                part(
                    [u + du - 2.0, u + du + 2.0],
                    [WHEEL_PT + dv - 2.0, WHEEL_PT + dv + 2.0],
                    2.0,
                    pal.hub,
                );
            }
        }
        part([106.0, PLOW_LEN_PT], [0.0, BLADE_PT], 4.0, pal.blade);
        part([106.0, PLOW_LEN_PT], [0.0, 4.0], 0.0, pal.tyre);
        // The snow that has fallen on it lies on its roof, its body and its blade.
        for (k, h) in p.cap.iter().enumerate() {
            if let Some((v, false)) = cap_face(k).filter(|_| *h > 0.05) {
                let u = k as f32 * COL_PT;
                part([u, u + COL_PT], [v, v + h], 0.0, fill);
            }
        }
        let lit = (p.t * BEACON_HZ).fract() < 0.5;
        part(
            [60.0, 72.0],
            [72.0, PLOW_TALL_PT],
            4.0,
            if lit { pal.beacon } else { pal.beacon_off },
        );
        ch.clip(None);
    }
}

/// A shade disc.
fn dot(ch: &mut Chrome, cx: f32, cy: f32, d: f32, colour: [f32; 4]) {
    let r = Rect {
        x0: cx - d / 2.0,
        y0: cy - d / 2.0,
        x1: cx + d / 2.0,
        y1: cy + d / 2.0,
    };
    chrome::fill_shaded(ch, r, d / 2.0, colour);
}

/// A rain dot (spray): like [`dot`], with the colour adapted to the paper behind it.
fn rain_dot(ch: &mut Chrome, cx: f32, cy: f32, d: f32, colour: [f32; 4]) {
    let r = Rect {
        x0: cx - d / 2.0,
        y0: cy - d / 2.0,
        x1: cx + d / 2.0,
        y1: cy + d / 2.0,
    };
    chrome::fill_shaded_contrast(ch, r, d / 2.0, colour, RAIN_CONTRAST);
}

fn with_alpha(c: [f32; 4], k: f32) -> [f32; 4] {
    [c[0], c[1], c[2], c[3] * k.clamp(0.0, 1.0)]
}

/// The weather's colours on a colour scheme: light rain and a faint dark rim on the dark
/// sheet, deep blue rain and a stronger rim on light paper, so both read on either. The plow
/// is orange on both; its blade is light on the dark sheet and darker on light paper, its tyres
/// the other way round.
struct Palette {
    rain: [f32; 4],
    snow: [f32; 4],
    slush: [f32; 4],
    rim: [f32; 4],
    /// The plow: body, cabin, window, tyres (and the dark fittings), hubs, blade, the beacon
    /// lit and unlit.
    body: [f32; 4],
    cabin: [f32; 4],
    glass: [f32; 4],
    tyre: [f32; 4],
    hub: [f32; 4],
    blade: [f32; 4],
    beacon: [f32; 4],
    beacon_off: [f32; 4],
}

impl Palette {
    fn of(scheme: Scheme) -> Self {
        let plow = Self {
            rain: [0.0; 4],
            snow: chrome::colour(0xFF_FF_FF, 1.0, 0.95),
            slush: chrome::colour(0xEC_F4_FF, 1.0, 0.9),
            rim: [0.0; 4],
            body: chrome::colour(0xF2_8A_1E, 1.0, 1.0),
            cabin: chrome::colour(0xB4_56_10, 1.0, 1.0),
            glass: chrome::colour(0xDC_EE_FF, 1.0, 1.0),
            tyre: chrome::colour(0x1A_1A_1E, 1.0, 1.0),
            hub: chrome::colour(0x9A_A0_A8, 1.0, 1.0),
            blade: chrome::colour(0xC2_C8_D0, 1.0, 1.0),
            beacon: chrome::colour(0xFF_C8_3A, 1.0, 1.0),
            beacon_off: chrome::colour(0x8A_56_0C, 1.0, 1.0),
        };
        match scheme {
            Scheme::Night => Self {
                rain: chrome::colour(0xA8_D0_FF, 1.0, 0.85),
                rim: chrome::colour(0x00_00_00, 1.0, 0.35),
                ..plow
            },
            Scheme::Paper => Self {
                rain: chrome::colour(0x24_60_C4, 1.0, 0.85),
                rim: chrome::colour(0x32_3C_50, 1.0, 0.8),
                tyre: chrome::colour(0x2C_2C_30, 1.0, 1.0),
                blade: chrome::colour(0x7E_86_90, 1.0, 1.0),
                ..plow
            },
        }
    }
}

/// The weather button's circle in window px: at the right edge of the content area, centred
/// on its height.
#[must_use]
pub(crate) fn button_rect(area: &Rect, scale: f32) -> Rect {
    let d = BUTTON_PT * scale;
    let x1 = area.x1 - BUTTON_INSET_PT * scale;
    let cy = f32::midpoint(area.y0, area.y1);
    Rect {
        x0: (x1 - d).round(),
        y0: (cy - d / 2.0).round(),
        x1: x1.round(),
        y1: (cy + d / 2.0).round(),
    }
}

/// The clear button's circle in window px: directly below the weather button ([`BUTTON_GAP_PT`]
/// apart), the same size and at the same distance from the right edge. `None` when the area is
/// too low for it.
#[must_use]
pub(crate) fn clear_rect(area: &Rect, scale: f32) -> Option<Rect> {
    let w = button_rect(area, scale);
    let y0 = w.y1 + (BUTTON_GAP_PT * scale).round();
    let r = Rect {
        y0,
        y1: y0 + w.h(),
        ..w
    };
    (r.y1 <= area.y1).then_some(r)
}

/// Whether a window px position is in the circle of the button rectangle `r` (not its corners).
fn in_circle(r: &Rect, x: f32, y: f32) -> bool {
    let (cx, cy) = (f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1));
    let rad = r.w() / 2.0;
    (x - cx).powi(2) + (y - cy).powi(2) <= rad * rad
}

/// Whether a window px position is on the weather button.
#[must_use]
pub(crate) fn button_hit(area: &Rect, scale: f32, x: f32, y: f32) -> bool {
    in_circle(&button_rect(area, scale), x, y)
}

/// Whether a window px position is on the clear button.
#[must_use]
pub(crate) fn clear_hit(area: &Rect, scale: f32, x: f32, y: f32) -> bool {
    clear_rect(area, scale).is_some_and(|r| in_circle(&r, x, y))
}

/// Adds the disc of a button (a translucent dark disc with a light ring; it comes forward
/// while the pointer is on it) and returns the opacity of its icon.
fn button_disc(ch: &mut Chrome, r: &Rect, s: f32, hover: bool) -> f32 {
    let (cx, cy) = (f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1));
    let d = r.w();
    let (ring_a, fill_a, icon_a) = if hover {
        (0.6, 0.72, 1.0)
    } else {
        (0.32, 0.42, 0.8)
    };
    chrome::disc(ch, cx, cy, d, chrome::colour(0xFF_FF_FF, 1.0, ring_a));
    chrome::disc(
        ch,
        cx,
        cy,
        d - 2.0 * s,
        chrome::colour(0x1C_1C_1E, 1.0, fill_a),
    );
    icon_a
}

/// Adds the clear button (shown while it snows): the weather button's disc with a plow blade
/// on its arm, seen from the side, and a little snow before it.
pub(crate) fn clear_chrome(ch: &mut Chrome, m: &Metrics, area: &Rect, hover: bool) {
    let Some(r) = clear_rect(area, m.scale) else {
        return;
    };
    let s = m.scale;
    let c = chrome::colour(0xFF_FF_FF, 1.0, button_disc(ch, &r, s, hover));
    let (cx, cy) = (f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1));
    // The arm, and the blade it pushes: an arc of dots, hollow towards the front.
    let arm = Rect {
        x0: cx - 7.0 * s,
        y0: cy - 0.8 * s,
        x1: cx - 0.4 * s,
        y1: cy + 0.8 * s,
    };
    chrome::bar(ch, arm, 0.8 * s, c);
    for k in 0..8 {
        let a = (110.0 + 20.0 * k as f32).to_radians();
        chrome::disc(
            ch,
            cx + (5.5 + 6.5 * a.cos()) * s,
            cy + 6.5 * a.sin() * s,
            2.0 * s,
            c,
        );
    }
    // The snow before it.
    chrome::disc(ch, cx + 4.4 * s, cy + 2.6 * s, 2.6 * s, c);
    chrome::disc(ch, cx + 6.9 * s, cy + 3.6 * s, 1.8 * s, c);
}

/// Adds the button: a translucent dark disc with a light ring and the icon of the current
/// weather (sun, drop, flake). Unlit, so it reads under the lamp and in the dark alike; it
/// comes forward while the pointer is on it.
pub(crate) fn button_chrome(
    ch: &mut Chrome,
    m: &Metrics,
    area: &Rect,
    weather: Weather,
    hover: bool,
) {
    let r = button_rect(area, m.scale);
    let s = m.scale;
    let (cx, cy) = (f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1));
    let icon_a = button_disc(ch, &r, s, hover);
    match weather {
        Weather::Clear => {
            let c = chrome::colour(0xFF_D6_6B, 1.0, icon_a);
            chrome::disc(ch, cx, cy, 6.0 * s, c);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                chrome::disc(
                    ch,
                    cx + 5.6 * s * a.cos(),
                    cy + 5.6 * s * a.sin(),
                    1.7 * s,
                    c,
                );
            }
        }
        Weather::Rain => {
            let c = chrome::colour(0x7D_B8_FF, 1.0, icon_a);
            chrome::disc(ch, cx, cy + 1.6 * s, 7.4 * s, c);
            chrome::disc(ch, cx, cy - 1.4 * s, 4.6 * s, c);
            chrome::disc(ch, cx, cy - 3.6 * s, 2.6 * s, c);
            chrome::disc(ch, cx, cy - 5.2 * s, 1.3 * s, c);
        }
        Weather::Snow => {
            let c = chrome::colour(0xFF_FF_FF, 1.0, icon_a);
            let (len, w) = (12.0 * s, 1.5 * s);
            chrome::bar(
                ch,
                Rect {
                    x0: cx - w / 2.0,
                    y0: cy - len / 2.0,
                    x1: cx + w / 2.0,
                    y1: cy + len / 2.0,
                },
                w / 2.0,
                c,
            );
            chrome::bar(
                ch,
                Rect {
                    x0: cx - len / 2.0,
                    y0: cy - w / 2.0,
                    x1: cx + len / 2.0,
                    y1: cy + w / 2.0,
                },
                w / 2.0,
                c,
            );
            for k in 0..4 {
                let a = std::f32::consts::FRAC_PI_4 + k as f32 * std::f32::consts::FRAC_PI_2;
                for rad in [2.4, 4.3] {
                    chrome::disc(
                        ch,
                        cx + rad * s * a.cos(),
                        cy + rad * s * a.sin(),
                        1.6 * s,
                        c,
                    );
                }
            }
        }
    }
}

/// The weather's two round buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SkyButton {
    /// Cycles the weather.
    Weather,
    /// Sends the snow plow (shown while it snows).
    Clear,
}

/// The button at a window px position of `area`, if any. The clear button is there only while
/// it snows: `weather` is the weather in effect.
fn sky_button(area: &Rect, scale: f32, weather: Weather, x: f32, y: f32) -> Option<SkyButton> {
    if button_hit(area, scale, x, y) {
        Some(SkyButton::Weather)
    } else if weather == Weather::Snow && clear_hit(area, scale, x, y) {
        Some(SkyButton::Clear)
    } else {
        None
    }
}

/// What the focused pane says when the clear button sends the plow.
const CLEAR_NOTICE: &str = " clear the snow ";

impl super::Win {
    /// Where the weather falls: the content area below the title strip (window px).
    pub(crate) fn weather_area(&self) -> Option<Rect> {
        let (area, top) = self.content_area()?;
        (area.y1 - top > 1.0).then_some(Rect { y0: top, ..area })
    }

    /// Whether the clear button is shown: only while it snows (so not with Reduce Motion or
    /// plain mode, where the weather is off).
    pub(crate) fn clear_shown(&self) -> bool {
        self.weather_now() == Weather::Snow
    }

    /// The weather's button at a window px position, if any.
    fn sky_button_at(&self, x: f32, y: f32) -> Option<SkyButton> {
        let scale = self.panes.active().geo.scale;
        sky_button(&self.weather_area()?, scale, self.weather_now(), x, y)
    }

    /// Whether a window px position is on one of the weather's buttons.
    pub(crate) fn weather_contains(&self, x: f32, y: f32) -> bool {
        self.sky_button_at(x, y).is_some()
    }

    /// A press on one of the buttons. The weather button: the application cycles the weather
    /// of every window and writes it to the config file. The clear button: the snow plow sets
    /// off in this window, and the focused pane says so; nothing while one is driving. Returns
    /// `true` when the press landed on a button.
    pub(crate) fn weather_press(&mut self, pos: winit::dpi::PhysicalPosition<f64>) -> bool {
        match self.sky_button_at(pos.x as f32, pos.y as f32) {
            None => return false,
            Some(SkyButton::Weather) => {
                self.run_shortcut(inkterm_config::keys::Action::CycleWeather);
            }
            Some(SkyButton::Clear) => {
                if self.sky.send_plow() {
                    self.show_notice(self.panes.active_id(), CLEAR_NOTICE);
                    self.redraw_overlays();
                }
            }
        }
        true
    }

    /// The pointer moved: updates the buttons' hover. Returns `true` while it is on one.
    pub(crate) fn weather_hover_at(&mut self, pos: winit::dpi::PhysicalPosition<f64>) -> bool {
        let on = self.sky_button_at(pos.x as f32, pos.y as f32);
        let hover = (on == Some(SkyButton::Weather), on == Some(SkyButton::Clear));
        if hover != (self.weather_hover, self.clear_hover) {
            (self.weather_hover, self.clear_hover) = hover;
            self.redraw_overlays();
        }
        on.is_some()
    }

    /// The weather changed (the button, the menu or a reload): the window draws it at once and
    /// says it in the focused pane when `say` is set.
    pub(crate) fn set_weather(&mut self, w: Weather, say: bool) {
        self.opts_layout.effects.weather = w;
        if say {
            let msg = if self.look.reduce_motion && w != Weather::Clear {
                format!(" weather: {} (off while Reduce Motion is on) ", label(w))
            } else {
                format!(" weather: {} ", label(w))
            };
            self.show_notice(self.panes.active_id(), &msg);
        }
        self.redraw_overlays();
    }
}

/// Hook `INKTERM_SNOW_E2E=<pt>` (builds with `e2e-hooks` only; demos and captures): the snow
/// weather is in effect from the start, as a press on the weather button would put it (the
/// application's weather, so the next press goes on to clear, and every window), and a window
/// starts with a packed snow layer `<pt>` deep (at most [`PACKED_MAX_PT`]) while it snows, so the
/// snow, Father Frost on it and the plow can be shown at once. Nothing is read from or written
/// to the config file for it. Use it beside `INKTERM_WANDERER_E2E` (`win/wanderer.rs`) to bring
/// him in after a second. A window that goes away reports its frames (`snow e2e: frames=`) for
/// `tests/it/snow_e2e.rs`.
#[cfg(feature = "e2e-hooks")]
mod snow_e2e {
    use std::cell::Cell;

    const ENV: &str = "INKTERM_SNOW_E2E";

    thread_local! {
        static DEPTH: Option<f32> = std::env::var(ENV)
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|d| d.is_finite() && *d >= 0.0);
        static FIRST: Cell<bool> = const { Cell::new(true) };
    }

    pub(super) fn depth() -> Option<f32> {
        DEPTH.with(|d| *d)
    }

    /// Whether this is the first window of the run (the application's weather is set then).
    pub(super) fn first() -> bool {
        FIRST.with(|f| f.replace(false))
    }

    /// The window goes away: the frames it rendered and how long it lived.
    pub(crate) fn finish(win: &super::super::Win) {
        if depth().is_some() {
            eprintln!(
                "snow e2e: frames={} ms={}",
                win.frames,
                win.sky_epoch.elapsed().as_millis()
            );
        }
    }
}

#[cfg(not(feature = "e2e-hooks"))]
mod snow_e2e {
    pub(super) fn depth() -> Option<f32> {
        None
    }

    pub(super) fn first() -> bool {
        false
    }

    pub(crate) fn finish(_: &super::super::Win) {}
}

pub(super) use snow_e2e::finish as e2e_finish;

/// The demo hook `INKTERM_SNOW_E2E` at a new window: with the hook's `depth`, the first window
/// (`first`) turns the application's weather `app` to snow (as the weather button would, but
/// nothing is written to the config file), and every window starts with the application's
/// weather. Returns that weather and the packed snow the window starts with (the hook's depth
/// while it is snow, else none); `None` without the hook.
fn snow_e2e_start(depth: Option<f32>, first: bool, app: &mut Weather) -> Option<(Weather, f32)> {
    let depth = depth?;
    if first {
        *app = Weather::Snow;
    }
    Some((*app, if *app == Weather::Snow { depth } else { 0.0 }))
}

impl super::Win {
    /// Applies the demo hook `INKTERM_SNOW_E2E` to a new window; `app` is the application's
    /// weather, which the first window turns to snow.
    pub(crate) fn snow_e2e(&mut self, app: &mut Weather) {
        let Some(depth) = snow_e2e::depth() else {
            return;
        };
        if let Some((w, packed)) = snow_e2e_start(Some(depth), snow_e2e::first(), app) {
            self.set_weather(w, false);
            if packed > 0.0 {
                self.sky.sow(packed);
            }
        }
    }
}

#[cfg(test)]
mod shots;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::tab::TabId;
    use crate::wanderer::{Ctx, FROST, Out, WandererDriver, reset_app_clock};
    use inkterm_render::wanderer::sched::{Action, Conditions};
    use inkterm_render::wanderer::{self, Anchor, FALL, GROUND, Phase, Santa};
    use inkterm_render::window::ChromeItem;
    use std::time::Instant;

    /// Every condition of the wanderer's scheduler met.
    pub(super) const OK: Conditions = Conditions {
        enabled: true,
        somebody: true,
        plain: false,
        daylight: false,
        reduce_motion: false,
        visible: true,
        hotkey_window: false,
        unlit: true,
        app_until: None,
        plow_until: None,
    };

    /// Father Frost from the real driver on the snow of a sky: what the window glue
    /// (`win/wanderer.rs`) does each frame, without the window.
    pub(super) struct Stage {
        pub d: WandererDriver,
        pub ctx: Ctx,
        pub anchor: Anchor,
        pub area: Rect,
        pub scale: f32,
    }

    impl Stage {
        /// His pane is `sheet` (window px) over the weather `area`; he is due at `due` s.
        pub(super) fn new(area: Rect, sheet: Rect, scale: f32, due: f64) -> Self {
            reset_app_clock();
            let mut d = WandererDriver::new(FROST, 7, 0.0, Instant::now());
            d.force_due(due);
            let k = f64::from(scale);
            Self {
                d,
                ctx: Ctx {
                    tab: TabId(1),
                    pane: 0,
                    scale,
                    cell: (18, 38),
                    focused: 0,
                    sheet: [sheet.x0, sheet.y0, sheet.x1, sheet.y1],
                    window: (sheet.x1 as u32, sheet.y1 as u32),
                },
                anchor: Anchor {
                    right: f64::from(sheet.x1) / k,
                    bottom: f64::from(sheet.y1) / k,
                    top: f64::from(sheet.y0) / k,
                },
                area,
                scale,
            }
        }

        /// The scheduler's step at `t`: he starts when he is due, unless the plow is in the
        /// way of his landing place.
        pub(super) fn tick(&mut self, sky: &mut Sky, t: f64) -> Action {
            let k = f64::from(self.scale);
            let span = wanderer::landing_span(&self.anchor).map(|x| (x * k) as f32);
            let floor = (self.anchor.bottom * k) as f32;
            let cond = Conditions {
                plow_until: sky
                    .plow_blocks(&self.area, self.scale, span, floor)
                    .map(|wait| t + f64::from(wait)),
                ..OK
            };
            let _ = self.d.choose(Some(1), |_| true);
            let action = self.d.tick(t, Some(self.ctx), || cond);
            if action == Action::Start {
                sky.meet(self.d.body().cloned());
            }
            action
        }

        /// One frame step at `t`; `draw` gets what the renderer would get.
        pub(super) fn frame(&mut self, sky: &mut Sky, t: f64, mut draw: impl FnMut(Out<'_>)) {
            if !self.d.running() {
                return;
            }
            let (area, anchor, scale) = (self.area, self.anchor, self.scale);
            let k = f64::from(scale);
            let depths = &*sky;
            let ground = |span: [f64; 2], lying: f64| {
                let depth = depths.depth(&area, scale, (span[0] * k) as f32, (span[1] * k) as f32);
                wanderer::snow_floor(&anchor, f64::from(depth), f64::from(area.y1) / k, lying)
            };
            self.d.set_weather(true);
            let out = self.d.frame(t, Some(&self.ctx), anchor, ground);
            let drawn = !matches!(out, Out::Idle);
            draw(out);
            if drawn {
                sky.meet(self.d.body().cloned());
            }
        }
    }

    fn area() -> Rect {
        Rect {
            x0: 0.0,
            y0: 40.0,
            x1: 1600.0,
            y1: 1040.0,
        }
    }

    /// The pane that fills the window over [`area`].
    fn sheet() -> Rect {
        Rect { y0: 0.0, ..area() }
    }

    const DT: f32 = 1.0 / 60.0;

    fn run(sky: &mut Sky, w: Weather, secs: f32) {
        let a = area();
        for _ in 0..(secs * 60.0) as usize {
            sky.step(w, &a, 2.0, DT);
        }
    }

    /// An area `w` px wide and 500 pt high at `scale`.
    fn area_of(w: f32, scale: f32) -> Rect {
        Rect {
            x0: 0.0,
            y0: 40.0,
            x1: w,
            y1: 40.0 + 500.0 * scale,
        }
    }

    fn metrics() -> Metrics {
        Metrics {
            scale: 2.0,
            cell_w: 16.0,
            cell_h: 34.0,
        }
    }

    /// A sky over [`area`] at scale 2 (400 columns) with an even layer of packed snow `h` pt
    /// high, on which it snows without a new flake ever coming ([`Weather::Snow`] steps keep
    /// it from melting).
    fn layer(h: f32) -> Sky {
        let mut sky = Sky::new(1);
        sky.width = area().w();
        sky.packed = vec![h; 400];
        sky.fresh = vec![0.0; 400];
        sky.snow_debt = f32::NEG_INFINITY;
        sky
    }

    /// The deepest print of `sky`, pt.
    fn deepest(sky: &Sky) -> f32 {
        sky.dents.iter().copied().fold(0.0, f32::max)
    }

    /// The snow that lies, prints taken off, pt^2 (height times width).
    fn volume(sky: &Sky) -> f32 {
        (0..sky.packed.len()).map(|i| sky.surface(i) * COL_PT).sum()
    }

    fn total(v: &[f32]) -> f32 {
        v.iter().sum::<f32>() * COL_PT
    }

    /// A flake of radius `r` px at `(x, y)` px that falls straight down.
    fn flake(x: f32, y: f32, r: f32) -> Flake {
        Flake {
            x0: x,
            x,
            y,
            v: 120.0,
            r,
            phase: 0.0,
            omega: 0.0,
            sway: 0.0,
            loose: false,
        }
    }

    /// The rectangles of the weather's chrome.
    fn rects(ch: &Chrome) -> Vec<&inkterm_render::window::ChromeRect> {
        ch.items
            .iter()
            .filter_map(|i| match i {
                ChromeItem::Rect(r) => Some(r),
                _ => None,
            })
            .collect()
    }

    fn drawn(sky: &Sky, scheme: Scheme) -> Chrome {
        let mut ch = Chrome::new();
        sky.chrome(&mut ch, &metrics(), &area(), scheme);
        ch
    }

    fn same(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn the_button_cycles_clear_rain_snow() {
        assert_eq!(next(Weather::Clear), Weather::Rain);
        assert_eq!(next(Weather::Rain), Weather::Snow);
        assert_eq!(next(Weather::Snow), Weather::Clear);
    }

    #[test]
    fn rain_falls_and_splashes_without_a_snow_layer() {
        let mut sky = Sky::new(7);
        run(&mut sky, Weather::Rain, 3.0);
        assert!(!sky.drops.is_empty());
        assert!(
            !sky.spray.is_empty() || !sky.ripples.is_empty(),
            "drops splash"
        );
        assert!(!sky.lies() && sky.grains.is_empty(), "rain leaves no layer");
        // About 110 drops per second per 892 pt of width: 800 pt wide, so ~99/s.
        let per_s = RAIN_RATE * 800.0;
        assert!((80.0..120.0).contains(&per_s), "{per_s}");
    }

    /// The demo hook sets the snow as the weather button would: the application's weather too,
    /// so the next press goes on to clear and then to rain, and rain then falls and is drawn on
    /// the sky the hook sowed (D333).
    #[test]
    fn the_demo_hook_snows_like_the_button_and_the_presses_go_on_to_rain() {
        let mut app = Weather::Clear;
        assert_eq!(
            snow_e2e_start(None, true, &mut app),
            None,
            "no hook, no change"
        );
        assert_eq!(app, Weather::Clear);
        assert_eq!(
            snow_e2e_start(Some(10.0), true, &mut app),
            Some((Weather::Snow, 10.0))
        );
        assert_eq!(app, Weather::Snow, "the application snows too");
        assert_eq!(
            snow_e2e_start(Some(10.0), false, &mut app),
            Some((Weather::Snow, 10.0))
        );
        // The presses: snow -> clear -> rain, every window with the application.
        app = next(app);
        assert_eq!(app, Weather::Clear);
        assert_eq!(
            snow_e2e_start(Some(10.0), false, &mut app),
            Some((Weather::Clear, 0.0))
        );
        app = next(app);
        assert_eq!(app, Weather::Rain);
        // On the window's sky: it snowed on the sown layer, then cleared, then it rains.
        let mut sky = Sky::new(7);
        sky.sow(10.0);
        run(&mut sky, Weather::Snow, 20.0);
        assert!(sky.lies() && !sky.flakes.is_empty());
        run(&mut sky, Weather::Clear, 2.0);
        run(&mut sky, Weather::Rain, 2.0);
        assert!(sky.drops.len() > 50, "{} drops", sky.drops.len());
        assert!(
            !sky.ripples.is_empty() && !sky.spray.is_empty(),
            "drops splash"
        );
        let rain = Palette::of(Scheme::Night).rain;
        let streaks = rects(&drawn(&sky, Scheme::Night))
            .iter()
            .filter(|r| same(r.colour, rain))
            .count();
        assert!(streaks > 100, "{streaks} rain streaks drawn");
    }

    #[test]
    fn a_landed_flake_adds_its_whole_volume_to_the_fresh_snow() {
        // Its volume over the columns around it: a bell over +-3, nothing further away.
        let mut sky = layer(0.0);
        sky.deposit(200, 1.5);
        assert!((volume(&sky) - 1.5).abs() < 1e-5, "{}", volume(&sky));
        assert!((total(&sky.fresh) - 1.5).abs() < 1e-5 && total(&sky.packed) == 0.0);
        let f = &sky.fresh;
        assert!(f[..197].iter().chain(&f[204..]).all(|h| *h == 0.0));
        assert!(f[197..=203].iter().all(|h| *h > 0.0));
        assert!(f[197..=200].windows(2).all(|w| w[1] > w[0]));
        assert!((197..200).all(|i| (f[i] - f[400 - i]).abs() < 1e-6));
        // Every flake adds up, wherever it lands; at the edges all of it stays inside.
        for (n, c) in [(2.0, 0), (3.0, -2), (4.0, 399), (5.0, 402), (6.0, 120)] {
            sky.deposit(c, 1.5);
            assert!((volume(&sky) - 1.5 * n).abs() < 1e-4, "column {c}");
        }
        // Too far outside the area to reach a column: nothing.
        sky.deposit(-4, 1.5);
        sky.deposit(403, 1.5);
        assert!((volume(&sky) - 9.0).abs() < 1e-4);
        // In a print it fills the print first: the surface rises by the same volume.
        let mut sky = layer(10.0);
        sky.dents = vec![0.0; 400];
        sky.dents[200] = 3.0;
        let before = volume(&sky);
        sky.deposit(200, 4.0);
        assert!((volume(&sky) - before - 4.0).abs() < 1e-4);
        assert!(sky.dents[200] < 3.0 && sky.fresh[200] == 0.0 && sky.fresh[199] > 0.0);
        // The surface never passes 45.5 pt: what would stand above it is pressed into the
        // packed snow at once, and packed snow that is full takes no more.
        let mut sky = layer(PACKED_MAX_PT);
        sky.fresh = vec![2.4; 400];
        sky.deposit(200, 19.0);
        assert!((0..400).all(|i| sky.base(i) <= SURFACE_MAX_PT + 1e-4));
        assert!((sky.base(200) - SURFACE_MAX_PT).abs() < 1e-4);
        assert!(sky.packed.iter().all(|h| *h <= PACKED_MAX_PT));
    }

    #[test]
    fn a_landed_flake_lies_as_a_grain_and_compacts_to_a_tenth() {
        let a = area();
        let mut sky = layer(0.0);
        sky.flakes.push(flake(801.0, a.y1 - 5.0, 4.0));
        sky.step(Weather::Snow, &a, 2.0, DT);
        // It landed with all of its volume (PI r^2, r = 2 pt) ...
        let full = PI * 4.0;
        assert!(sky.flakes.is_empty());
        assert!((volume(&sky) - full).abs() < 0.06, "{}", volume(&sky));
        let top = sky.fresh.iter().copied().fold(0.0, f32::max);
        assert!((sky.fresh[200] - top).abs() < 1e-6 && top > 1.5, "{top}");
        // ... and is still there to see: a grain where it landed, drawn like a flake (a disc of
        // its size on the surface).
        assert_eq!(sky.grains.len(), 1);
        let g = sky.grains[0];
        assert!((g.x - 400.5).abs() < 1e-3 && (g.r - 2.0).abs() < 1e-6);
        let ch = drawn(&sky, Scheme::Night);
        let surface = a.y1 - sky.surface(200) * 2.0;
        let lies = |r: &&&inkterm_render::window::ChromeRect| {
            (f32::midpoint(r.rect.x0, r.rect.x1) - 801.0).abs() < 0.01
                && (r.rect.w() - 8.0).abs() < 0.1
                && r.radius > 3.9
                && r.rect.y1 > surface
                && r.rect.y0 < surface
        };
        assert_eq!(
            rects(&ch).iter().filter(lies).count(),
            1,
            "the grain's disc"
        );
        // The fresh snow compacts with TAU = 4 s; a tenth of what goes stays as packed height.
        // The grain shrinks with it and sinks with the surface.
        run(&mut sky, Weather::Snow, TAU_S);
        let gone = 1.0 - (-1.0_f32).exp();
        assert!((total(&sky.fresh) / full - (1.0 - gone)).abs() < 0.01);
        assert!((total(&sky.packed) / full - KEEP * gone).abs() < 0.002);
        let g = sky.grains[0];
        assert!((g.radius() / g.r - (-0.5_f32).exp()).abs() < 0.01);
        // After about 3 TAU it has merged: the grain is gone, a tenth of it is left.
        run(&mut sky, Weather::Snow, 2.0 * TAU_S + 0.1);
        assert!(sky.grains.is_empty());
        run(&mut sky, Weather::Snow, 60.0);
        assert!(total(&sky.fresh) <= 0.0);
        assert!((total(&sky.packed) / full - KEEP).abs() < 0.002);
        assert!((volume(&sky) / full - KEEP).abs() < 0.002);
    }

    #[test]
    fn snow_grows_to_the_cap_in_about_fifteen_minutes_whatever_the_window() {
        // The expected growth: the flakes' mean volume per second and point of width.
        let r2 = (2.5_f32.powi(3) - 1.1_f32.powi(3)) / (3.0 * (2.5 - 1.1));
        let rate = SNOW_RATE * PI * r2;
        assert!((rate * KEEP - 0.048).abs() < 0.001, "{rate} pt/s");
        // Width (px), scale, seed.
        for (w, scale, seed) in [(1600.0, 2.0, 11), (900.0, 1.0, 5)] {
            let (a, dt) = (area_of(w, scale), 1.0 / 30.0);
            let mut sky = Sky::new(seed);
            let packed = |s: &Sky| s.packed.iter().sum::<f32>() / s.packed.len().max(1) as f32;
            // The caps of the columns on average (each stands its relief below the constants).
            let cap = |s: &Sky| {
                let n = s.packed.len().max(1);
                (0..n).map(|i| s.packed_max(i)).sum::<f32>() / n as f32
            };
            let mut t = 0.0;
            let mut until = |sky: &mut Sky, done: &dyn Fn(&Sky) -> bool| {
                while !done(sky) {
                    sky.step(Weather::Snow, &a, scale, dt);
                    t += dt;
                    assert!(t < 2400.0, "{w}: never done");
                }
                t
            };
            let first = until(&mut sky, &Sky::lies);
            assert!(
                (3.0..12.0).contains(&first),
                "{w}: first flake after {first} s"
            );
            // The packed snow grows at a tenth of what falls ...
            let p1 = until(&mut sky, &|s| packed(s) >= 1.0);
            let p4 = until(&mut sky, &|s| packed(s) >= 4.0);
            let got = 3.0 / (p4 - p1);
            assert!((got / (rate * KEEP) - 1.0).abs() < 0.12, "{w}: {got} pt/s");
            // ... under about 2 pt of fresh snow (what falls in one TAU) ...
            let fresh = sky.mean() - packed(&sky);
            assert!(
                (fresh / (rate * TAU_S) - 1.0).abs() < 0.2,
                "{w}: {fresh} pt fresh"
            );
            // ... half way after about seven and a half minutes, full after about fifteen.
            let half = until(&mut sky, &|s| packed(s) >= cap(s) / 2.0);
            assert!((390.0..520.0).contains(&half), "{w}: half after {half} s");
            let whole = until(&mut sky, &|s| packed(s) >= cap(s) - 0.05);
            assert!(
                (780.0..1050.0).contains(&whole),
                "{w}: full after {whole} s"
            );
            let top = cap(&sky) + SURFACE_MAX_PT - PACKED_MAX_PT;
            assert!(
                (top - 1.3..=top + 1e-3).contains(&sky.mean()),
                "{} of {top}",
                sky.mean()
            );
        }
    }

    #[test]
    fn every_layer_has_a_smooth_relief_of_its_own_and_keeps_it() {
        let a = area();
        let mut sky = Sky::new(21);
        sky.sow(PACKED_MAX_PT);
        sky.step(Weather::Snow, &a, 2.0, DT);
        let r = sky.relief.clone();
        assert_eq!(r.len(), 400);
        // 0 to 4 pt below the caps, most of that range used, never steeper than the settling
        // lets stand (1.6 pt between columns), smooth (waves 20 to 60 pt long).
        let (low, high) = r
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
        assert!(
            low >= 0.0 && high <= RELIEF_PT && high - low > 2.0,
            "{low}..{high}"
        );
        assert!(r.windows(2).all(|w| (w[1] - w[0]).abs() < 1.3));
        assert!(r.windows(3).all(|w| (w[2] - 2.0 * w[1] + w[0]).abs() < 0.8));
        // A sown layer stands at its columns' caps: uneven, packed and surface alike.
        assert!((0..400).all(|i| (sky.packed[i] - (PACKED_MAX_PT - r[i])).abs() < 1e-6));
        assert!((0..400).all(|i| (sky.surface_max(i) - (SURFACE_MAX_PT - r[i])).abs() < 1e-6));
        // It stays the same while the layer lives, however long it snows.
        run(&mut sky, Weather::Snow, 30.0);
        assert_eq!(sky.relief, r);
        // The same seed gives the same relief; another window another one; a resized window a
        // fresh one with its fresh layer.
        let mut twin = Sky::new(21);
        twin.step(Weather::Snow, &a, 2.0, DT);
        assert_eq!(twin.relief, r);
        let mut other = Sky::new(22);
        other.step(Weather::Snow, &a, 2.0, DT);
        assert_ne!(other.relief, r);
        sky.step(Weather::Snow, &area_of(900.0, 2.0), 2.0, DT);
        assert_eq!(sky.relief.len(), 225);
        assert_ne!(sky.relief[..], r[..225]);
        // A full load on the plow is not flat either: 2 to 3 pt, smooth.
        let caps: Vec<f32> = (0..CAP_COLS).map(cap_max).collect();
        let (low, high) = caps
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
        assert!(low >= CAP_MAX_PT - CAP_RELIEF_PT - 1e-4 && high <= CAP_MAX_PT + 1e-4);
        assert!(high - low > 0.6 && caps.windows(2).all(|w| (w[1] - w[0]).abs() < 0.3));
    }

    #[test]
    fn the_surface_stays_under_45_5_pt_for_half_an_hour_and_the_grains_stay_bounded() {
        let a = area();
        let mut sky = Sky::new(3);
        let (mut most, mut shapes) = (0, 0);
        for k in 0..(1800.0 * 20.0) as usize {
            sky.step(Weather::Snow, &a, 2.0, 0.05);
            let over = (0..400)
                .map(|i| sky.base(i) - sky.surface_max(i))
                .fold(f32::MIN, f32::max);
            assert!(over <= 1e-3, "step {k}: {over} pt over");
            assert!((0..400).all(|i| sky.packed[i] <= sky.packed_max(i)));
            assert!(sky.grains.len() <= MAX_GRAINS && sky.flakes.len() <= MAX_FLAKES);
            most = most.max(sky.grains.len());
            if k % 600 == 0 {
                shapes = shapes.max(rects(&drawn(&sky, Scheme::Night)).len());
            }
        }
        // At the cap it stands about at the limits of its columns, 41.5 to 45.5 pt; flakes
        // still land, lie and settle away. It is not flat: it follows the relief.
        let top = (0..400).map(|i| sky.surface_max(i)).sum::<f32>() / 400.0;
        assert!(
            (top - 1.2..=top).contains(&sky.mean()),
            "{} of {top}",
            sky.mean()
        );
        let below = (0..400)
            .map(|i| sky.surface_max(i) - sky.base(i))
            .sum::<f32>()
            / 400.0;
        let (low, high) = (0..400).fold((f32::MAX, f32::MIN), |(l, h), i| {
            (l.min(sky.base(i)), h.max(sky.base(i)))
        });
        assert!(
            below < 1.2 && high - low > 2.0,
            "{below} below, {low}..{high}"
        );
        assert!(
            most > 300 && !sky.grains.is_empty(),
            "{most} grains at most"
        );
        eprintln!("800 pt wide: at most {most} grains, {shapes} shapes in a frame");
        // A very wide window: more flakes land than may lie; the oldest merge early.
        let wide = area_of(4000.0, 1.0);
        let mut sky = Sky::new(4);
        for _ in 0..(60.0 * 30.0) as usize {
            sky.step(Weather::Snow, &wide, 1.0, 1.0 / 30.0);
            assert!(sky.grains.len() <= MAX_GRAINS);
        }
        assert_eq!(sky.grains.len(), MAX_GRAINS);
        assert!(sky.grains.iter().all(|g| g.age < GRAIN_S));
        assert!(sky.grains.front().expect("grain").age >= sky.grains.back().expect("grain").age);
    }

    #[test]
    fn the_layer_melts_away_when_the_snow_stops_and_the_window_goes_idle() {
        let pal = Palette::of(Scheme::Night);
        for after in [Weather::Clear, Weather::Rain] {
            let mut sky = layer(PACKED_MAX_PT);
            sky.fresh = vec![2.0; 400];
            sky.deposit(100, 12.0);
            sky.dents = vec![0.0; 400];
            sky.dents[150] = 3.5;
            run(&mut sky, Weather::Snow, 1.0);
            assert!(!sky.dents.is_empty() && sky.thaw.is_none());
            // The snow stops: slush at once, and everything melts away within seconds.
            run(&mut sky, after, DT);
            assert!(sky.thaw.is_some());
            let (fill, rim) = sky.layer_colours(&pal);
            assert!(same(fill, pal.slush) && same(rim, with_alpha(pal.rain, 0.7)));
            // 45 pt melt in about 7 s (1.2 + 1.4 t pt/s).
            run(&mut sky, after, 9.0);
            assert!(sky.mean() < 0.1, "{after:?}: {}", sky.mean());
            assert!(deepest(&sky) == 0.0, "{after:?}: the prints went with it");
            run(&mut sky, Weather::Clear, 30.0);
            assert!(!sky.busy(), "{after:?}: nothing left to draw");
            assert!(!sky.lies() && sky.grains.is_empty());
            assert!(sky.dents.is_empty() && sky.thaw.is_none());
        }
        // Reduce Motion or plain mode empties the sky at once, the plow included.
        let mut sky = layer(PACKED_MAX_PT);
        sky.fresh = vec![2.0; 400];
        sky.flakes.push(flake(801.0, 1030.0, 4.0));
        run(&mut sky, Weather::Snow, 1.0);
        assert!(sky.send_plow() && !sky.grains.is_empty());
        sky.clear();
        assert!(!sky.busy() && !sky.lies() && sky.grains.is_empty() && sky.plow.is_none());
    }

    #[test]
    fn snow_that_returns_stops_the_thaw() {
        let pal = Palette::of(Scheme::Night);
        let mut sky = layer(12.0);
        run(&mut sky, Weather::Clear, 1.0);
        let left = sky.mean();
        assert!((1.0..11.0).contains(&left) && sky.thaw.is_some(), "{left}");
        // It snows again: what is left stays, in the snow colour, and grows from there.
        run(&mut sky, Weather::Snow, DT);
        assert!(sky.thaw.is_none());
        assert!((sky.mean() - left).abs() < 1e-3);
        assert!(same(sky.layer_colours(&pal).0, pal.snow));
        sky.snow_debt = 0.0;
        run(&mut sky, Weather::Snow, 30.0);
        assert!(sky.mean() > left + 0.5, "{} vs {left}", sky.mean());
    }

    #[test]
    fn a_resized_window_starts_a_fresh_layer_and_the_demo_hook_sows_one() {
        let mut sky = Sky::new(4);
        run(&mut sky, Weather::Snow, 30.0);
        assert!(sky.lies() && !sky.grains.is_empty() && sky.send_plow());
        let wider = Rect {
            x1: 1800.0,
            ..area()
        };
        // No flake reaches the new bottom edge within one step.
        sky.flakes.clear();
        sky.step(Weather::Snow, &wider, 2.0, DT);
        assert_eq!((sky.packed.len(), sky.fresh.len()), (450, 450));
        assert!(!sky.lies() && sky.dents.is_empty() && sky.grains.is_empty());
        assert!(sky.plow.is_none(), "the drive ends with the layer");
        // `INKTERM_SNOW_E2E=<pt>`: the layer starts packed that deep, also after a resize, and
        // never deeper than packed snow gets.
        let mut sky = Sky::new(4);
        sky.sow(10.0);
        assert!(!sky.lies());
        sky.step(Weather::Snow, &area(), 2.0, DT);
        assert!(sky.packed.iter().all(|h| (*h - 10.0).abs() < 1e-6) && sky.lies());
        sky.step(Weather::Snow, &wider, 2.0, DT);
        assert!(sky.packed.len() == 450 && (sky.mean() - 10.0).abs() < 1e-3);
        sky.sow(99.0);
        assert!((0..450).all(|i| (sky.packed[i] - sky.packed_max(i)).abs() < 1e-6));
        sky.sow(f32::NAN);
        sky.step(Weather::Snow, &area(), 2.0, DT);
        assert!(!sky.lies());
    }

    /// Father Frost and the snow under him in one drawn frame.
    struct Seen {
        n: u32,
        phase: Phase,
        /// The line his soles stand on, pt above the bottom edge, and the same in window px.
        line: f32,
        floor: f64,
        /// His lowest point, pt above the bottom edge (negative: below it).
        low: f32,
        /// The most the snow stands above his underside, pt, and the least distance between
        /// his underside (no lower than his ground line) and the snow below it.
        over: f32,
        gap: f32,
        /// How much he lies (`0..=1`).
        lying: f64,
    }

    fn seen(n: u32, sky: &Sky, santa: &mut Santa) -> Seen {
        let a = area();
        let b = sky.body.as_ref().expect("he is there");
        let line = ((a.y1 - b.floor as f32) / 2.0).max(0.0);
        let mut low = vec![f32::INFINITY; sky.packed.len()];
        let o = b.outline.as_ref().expect("outline");
        for (x, c) in (o.x0..).zip(&o.cols) {
            if let (Some([_, bot]), true) = (c, (0..1600).contains(&x)) {
                let i = x as usize / 4;
                low[i] = low[i].min((a.y1 - *bot as f32) / 2.0);
            }
        }
        let under = || low.iter().enumerate().filter(|(_, h)| h.is_finite());
        Seen {
            n,
            phase: wanderer::phase(wanderer::frame_time(n)),
            line,
            floor: b.floor,
            low: under().map(|(_, h)| *h).fold(f32::INFINITY, f32::min),
            over: under()
                .map(|(i, h)| sky.surface(i) - h.max(line))
                .fold(f32::NEG_INFINITY, f32::max),
            gap: under()
                .map(|(i, h)| h.max(line) - sky.surface(i))
                .fold(f32::INFINITY, f32::min),
            lying: santa.lying(n),
        }
    }

    /// One whole appearance on `sky` (stepped at 60 fps in `weather`): `each` sees every drawn
    /// frame after the sky has met him in it. Returns the stage when he has gone.
    fn appear(sky: &mut Sky, weather: Weather, mut each: impl FnMut(&Seen, &Sky)) -> Stage {
        let a = area();
        let mut st = Stage::new(a, sheet(), 2.0, 1.0);
        let mut santa = Santa::new(st.anchor);
        assert_eq!(st.tick(sky, 1.0), Action::Start);
        let mut k = 0_u32;
        while st.d.running() {
            let t = f64::from(k) / 60.0;
            let mut drew = false;
            st.frame(sky, 1.0 + t, |o| drew = matches!(o, Out::Draw { .. }));
            sky.step(weather, &a, 2.0, DT);
            if let (true, Some(n)) = (drew, wanderer::frame_at(t)) {
                each(&seen(n, sky, &mut santa), sky);
            }
            k += 1;
        }
        assert!(sky.body.is_none() && k > 700, "{k} steps");
        st
    }

    #[test]
    fn without_snow_he_stands_on_the_bottom_edge_in_every_phase() {
        let mut sky = layer(0.0);
        let mut frames = 0;
        appear(&mut sky, Weather::Clear, |s, sky| {
            frames += 1;
            // His ground is the sheet's bottom edge, in every frame.
            assert!(
                (s.floor - 1040.0).abs() < 1e-9 && s.line == 0.0,
                "frame {}",
                s.n
            );
            let what = format!("frame {} ({:?}): lowest point {} pt", s.n, s.phase, s.low);
            match (s.phase, s.n) {
                // Falling: above it.
                (Phase::Fall, n) if n < 27 => assert!(s.low > 5.0, "{what}"),
                (Phase::Fall, _) => assert!(s.low > -0.3, "{what}"),
                // The impact: his underside rests on the edge while he is squashed onto it;
                // the bounce takes him off it; then he lies on it.
                (_, 29..=32) => assert!(s.low.abs() <= 0.3, "{what}"),
                (_, 33..=35) => assert!(s.low > 3.0, "{what}"),
                (Phase::Ground, n) if n >= 38 => assert!(s.low.abs() <= 0.3, "{what}"),
                (Phase::Ground, _) => assert!(s.low > -0.3, "{what}"),
                // Walking: flat soles on the edge; a toe dips below it at push-off.
                // (Once he walks out of the sheet, less and less of him is left to see.)
                (Phase::Walk, n) if n < 300 => assert!((-2.9..=0.3).contains(&s.low), "{what}"),
                (Phase::Walk, _) => {}
            }
            // No snow: no print, no puff.
            assert!(sky.dents.is_empty() && sky.puffs.is_empty() && !sky.lies());
        });
        assert!(frames > 300, "{frames} frames");
    }

    /// The puff flakes a landing in snow `depth` pt deep (and `fresh` pt of fresh snow on it)
    /// throws up, and the most of them in the air at once.
    fn puff_of(depth: f32, fresh: f32) -> (usize, usize) {
        let mut sky = layer(depth);
        sky.fresh = vec![fresh; 400];
        let (mut thrown, mut most) = (0, 0);
        let before = volume(&sky);
        appear(&mut sky, Weather::Snow, |s, sky| {
            thrown = thrown.max(sky.impact.map_or(0, |h| h.thrown));
            most = most.max(sky.puffs.len());
            // Only the landing throws snow up: the impact, the bounce, the flop onto his back.
            assert!(
                sky.impact.is_none() || (27..=56).contains(&s.n),
                "frame {}",
                s.n
            );
            assert!(
                sky.puffs.is_empty() || (27..=75).contains(&s.n),
                "frame {}",
                s.n
            );
        });
        assert!(sky.puffs.is_empty() && sky.impact.is_none());
        // It is snow that was there: none is made by throwing it up.
        assert!(
            volume(&sky) <= before + 1e-2,
            "{} after {before}",
            volume(&sky)
        );
        (thrown, most)
    }

    #[test]
    fn a_landing_throws_up_more_snow_the_deeper_it_lies() {
        let got = [0.0, 0.3, 2.0, 6.0, 12.0, 16.0].map(|d| puff_of(d, 0.0));
        // None without snow; 2.4 flakes per pt of depth.
        assert_eq!(got.map(|g| g.0), [0, 0, 4, 14, 28, 38]);
        assert!(got.windows(2).all(|w| w[0].1 <= w[1].1), "{got:?}");
        assert!(got[5].1 >= 12, "{got:?}: a burst, not a trickle");
        // A full layer under its fresh top: no more than 40.
        assert_eq!(puff_of(PACKED_MAX_PT, 2.0).0, MAX_PUFF);
    }

    #[test]
    fn on_snow_he_rests_on_the_bottom_of_his_print_in_every_frame() {
        use inkterm_render::wanderer::{PRINT_BODY, PRINT_BOOT, snow_sink};
        for depth in [2.0_f32, 6.0, 12.0, 16.0, PACKED_MAX_PT] {
            let (body, boot) = (
                (PRINT_BODY as f32).min(depth / 2.0),
                (PRINT_BOOT as f32).min(depth / 2.0),
            );
            let mut sky = layer(depth);
            let (mut touched, mut contacts, mut walk) = (None, 0, Vec::new());
            let st = appear(&mut sky, Weather::Snow, |s, sky| {
                let what = format!("{depth} pt, frame {} ({:?})", s.n, s.phase);
                // He stands on the snow less his print: the body's dent while he lies, a boot
                // print once he is on his feet, never more than half the snow.
                let b = sky.body.as_ref().expect("body");
                let way = b.way.map(|x| (x * 2.0) as f32);
                let under = f64::from(sky.depth(&area(), 2.0, way[0], way[1].min(1600.0)));
                let want = under - snow_sink(under, s.lying);
                // (While he gets up, the eased line is up to 0.7 pt behind.)
                if s.phase != Phase::Fall && s.n < 300 {
                    assert!(
                        (f64::from(s.line) - want).abs() < 0.8,
                        "{what}: {} vs {want}",
                        s.line
                    );
                }
                // The snow is never above his underside ...
                assert!(
                    s.over <= 0.02,
                    "{what}: snow {} pt above his underside",
                    s.over
                );
                // ... and wherever he touches it, it is right under him: no gap.
                if s.low <= s.line + 0.5 {
                    assert!(s.gap <= 0.3, "{what}: a gap of {} pt", s.gap);
                    contacts += 1;
                    // The print is there the moment he touches down, as deep as he sinks.
                    if touched.is_none() {
                        touched = Some(s.n);
                        assert!(
                            (deepest(sky) - body).abs() < 0.4,
                            "{what}: {}",
                            deepest(sky)
                        );
                    }
                } else {
                    // In the air: falling, in the bounce, or a lifted boot as he leaves.
                    let air = s.phase == Phase::Fall || (33..=37).contains(&s.n) || s.n >= 300;
                    assert!(air, "{what}");
                }
                if s.phase == Phase::Walk {
                    walk.push(s.floor);
                }
            });
            assert!(
                (27..=30).contains(&touched.expect("touch-down")),
                "{touched:?}"
            );
            assert!(contacts > 270, "{depth}: {contacts} frames on the snow");
            // Walking, his ground does not jitter: on an even layer it never moves back.
            let turns = walk
                .windows(3)
                .filter(|w| (w[1] - w[0]) * (w[2] - w[1]) < 0.0)
                .count();
            let range = walk.iter().fold(f64::MIN, |m, f| m.max(*f))
                - walk.iter().fold(f64::MAX, |m, f| m.min(*f));
            assert!(
                turns == 0 && range <= 2.0,
                "{depth}: {turns} turns over {range} px"
            );
            assert!(!st.d.running());
            // What he leaves: the dent of his body where he lay, and behind him the flat
            // prints of his boots.
            let lay = &sky.dents[275..343];
            let dent = lay.iter().copied().fold(0.0, f32::max);
            assert!((dent - body).abs() < 0.4, "{depth}: body dent {dent} pt");
            let steps = &sky.dents[350..400];
            let deep = steps.iter().copied().fold(0.0, f32::max);
            assert!(deep > boot - 0.4, "{depth}: boot print {deep} pt");
            // No print reaches below his soles (where the puff came down again the snow is
            // deeper, and so is the print in it).
            let soles = depth - boot;
            let bottom = (350..400)
                .map(|i| sky.base(i) - sky.dents[i])
                .fold(f32::MAX, f32::min);
            assert!(bottom > soles - 0.4, "{depth}: a print down to {bottom} pt");
            // The prints are flat, and between them the snow stands higher (untouched in thin
            // snow; a boot swinging through deeper snow leaves a shallow drag mark).
            let flat = steps.iter().filter(|d| (**d - deep).abs() < 0.35).count();
            let between = steps.iter().filter(|d| **d < 0.75 * deep).count();
            assert!(
                flat >= 8 && between >= 6,
                "{depth}: {flat} flat, {between} between"
            );
        }
    }

    #[test]
    fn he_goes_down_with_the_snow_that_thaws_under_him() {
        let mut sky = layer(12.0);
        let mut lines = Vec::new();
        appear(&mut sky, Weather::Clear, |s, _| {
            assert!(
                s.over <= 0.02,
                "frame {}: {} pt of snow over him",
                s.n,
                s.over
            );
            lines.push((s.line, s.floor));
        });
        assert!(
            lines[0].0 > 5.0,
            "he falls towards the snow: {:?}",
            lines[0]
        );
        assert!(
            lines.windows(2).all(|w| w[1].0 <= w[0].0 + 0.3),
            "never up again"
        );
        let last = lines.last().expect("frames");
        assert!(
            last.0 == 0.0 && (last.1 - 1040.0).abs() < 1e-9,
            "on the bottom edge: {last:?}"
        );
        assert!(!sky.lies() && sky.dents.is_empty());
    }

    #[test]
    fn flakes_rest_on_him_and_fall_on_when_he_moves_away() {
        let a = area();
        let (mut sky, mut st) = (layer(0.0), Stage::new(a, sheet(), 2.0, 1.0));
        assert_eq!(st.tick(&mut sky, 1.0), Action::Start);
        let t = std::cell::Cell::new(1.0);
        let go = |sky: &mut Sky, st: &mut Stage, secs: f64| {
            for _ in 0..(secs * 60.0).round() as usize {
                st.frame(sky, t.get(), |_| {});
                sky.step(Weather::Snow, &a, 2.0, DT);
                t.set(t.get() + 1.0 / 60.0);
            }
        };
        // He lies on his back. One flake falls onto the middle of him, one past his feet.
        go(&mut sky, &mut st, FALL + 1.0);
        let o = sky
            .body
            .as_ref()
            .and_then(|b| b.outline.clone())
            .expect("outline");
        let over: Vec<(i32, i32)> = (o.x0..)
            .zip(&o.cols)
            .filter_map(|(x, c)| c.map(|c| (x, c[0])))
            .collect();
        let (col, top) = over[over.len() / 2];
        let x = col as f32 + 0.5;
        sky.flakes.push(flake(x, top as f32 - 12.0, 3.0));
        let past = over.last().expect("his feet").0 as f32 + 40.5;
        sky.flakes.push(flake(past, a.y1 - 100.0, 3.0));
        go(&mut sky, &mut st, 0.25);
        assert_eq!((sky.resting.len(), sky.flakes.len()), (1, 1), "one on him");
        let on = sky.resting[0];
        let under = sky
            .body
            .as_ref()
            .and_then(|b| b.outline.as_ref())
            .expect("outline");
        let top = under.at(on.x.floor() as i32).expect("under it")[0] as f32;
        assert!(
            (on.y + on.r - top).abs() < 0.01,
            "it lies on him: {} vs {top}",
            on.y
        );
        // It is drawn where it lies, like a flake.
        let ch = drawn(&sky, Scheme::Night);
        let disc = |r: &&&inkterm_render::window::ChromeRect| {
            (r.rect.w() - 6.0).abs() < 0.01 && (r.rect.y1 - top).abs() < 0.01
        };
        assert_eq!(rects(&ch).iter().filter(disc).count(), 1);
        // The other one went past him to the ground; the first still lies on him.
        go(&mut sky, &mut st, 0.8);
        assert_eq!((sky.resting.len(), sky.flakes.len()), (1, 0));
        assert!(sky.grains.len() == 1 && (sky.grains[0].x - past / 2.0).abs() < 1.0);
        // He sits up and gets onto his feet, away from under it: it falls on, and lands where
        // he lay.
        let mut fell = None;
        while st.d.running() && fell.is_none() {
            go(&mut sky, &mut st, 1.0 / 60.0);
            if sky.resting.is_empty() {
                fell = Some((sky.flakes.len(), t.get() - 1.0 - FALL));
            }
        }
        let (falling, at) = fell.expect("it falls on while he is still there");
        assert!(
            falling == 1 && (2.0..4.5).contains(&at),
            "{falling} at {at} s"
        );
        // Whatever it does on its way down (it may come to lie on another part of him), it
        // is on the ground when he has gone, no further left than where it lay on him.
        while st.d.running() {
            go(&mut sky, &mut st, 0.1);
        }
        go(&mut sky, &mut st, 2.0);
        assert!(sky.flakes.is_empty() && sky.resting.is_empty());
        let lies = sky.grains.back().expect("it has landed");
        assert!(
            lies.x > x / 2.0 - 13.0 && (lies.x - past / 2.0).abs() > 1.0,
            "{lies:?} vs {x}"
        );
    }

    #[test]
    fn he_carries_a_bounded_number_of_flakes() {
        let a = area();
        let (mut sky, mut st) = (layer(0.0), Stage::new(a, sheet(), 2.0, 1.0));
        assert_eq!(st.tick(&mut sky, 1.0), Action::Start);
        // He lies on his back.
        let mut t = 1.0;
        while t < 1.0 + FALL + 1.5 {
            st.frame(&mut sky, t, |_| {});
            sky.step(Weather::Snow, &a, 2.0, DT);
            t += 1.0 / 60.0;
        }
        let o = sky
            .body
            .as_ref()
            .and_then(|b| b.outline.clone())
            .expect("outline");
        let over: Vec<(f32, f32)> = (o.x0..)
            .zip(&o.cols)
            .filter_map(|(x, c)| c.map(|c| (x as f32 + 0.5, c[0] as f32)))
            .collect();
        assert!(over.len() > 150, "{} px wide", over.len());
        // 200 flakes come down on him at once: 80 lie on him, the others slide off and fall
        // past him to the ground.
        for j in 0..200 {
            let (x, top) = over[(j * 7) % over.len()];
            sky.flakes.push(flake(x, top - 4.0, 2.0));
        }
        sky.step(Weather::Snow, &a, 2.0, DT);
        assert_eq!(sky.resting.len(), MAX_RESTING);
        assert_eq!(sky.flakes.len(), 120);
        assert!(sky.flakes.iter().all(|f| f.loose));
        for _ in 0..60 {
            sky.step(Weather::Snow, &a, 2.0, DT);
        }
        assert!(sky.flakes.is_empty() && sky.resting.len() == MAX_RESTING);
        // He is gone: everything that lay on him falls on.
        assert!(st.d.end_now(t));
        sky.meet(None);
        sky.step(Weather::Snow, &a, 2.0, DT);
        assert!(sky.resting.is_empty() && sky.flakes.len() > MAX_RESTING - 10);
    }

    #[test]
    fn a_flake_he_moves_into_is_pushed_out_the_shortest_way() {
        // His silhouette: columns 100..140, rows 500..600.
        let narrow = Outline {
            x0: 100,
            cols: vec![Some([500, 600]); 40],
        };
        let at = |o: &Outline, x: f32, y: f32| {
            let mut f = flake(x, y, 4.0);
            let rests = keep_out(o, &mut f, 6.0, 2.0);
            (rests, f.x, f.y)
        };
        // From above (it fell 6 px in this step): it comes to rest on him.
        assert_eq!(at(&narrow, 120.5, 498.0), (true, 120.5, 496.0));
        // Beside him, above him or below him: untouched.
        assert_eq!(at(&narrow, 90.5, 550.0), (false, 90.5, 550.0));
        assert_eq!(at(&narrow, 120.5, 480.0), (false, 120.5, 480.0));
        assert_eq!(at(&narrow, 120.5, 610.0), (false, 120.5, 610.0));
        // He walked into it: beside him is nearest.
        assert_eq!(at(&narrow, 103.5, 550.0), (false, 99.5, 550.0));
        assert_eq!(at(&narrow, 120.5, 540.0), (false, 140.5, 540.0));
        // He fell onto it: below him is nearest.
        assert_eq!(at(&narrow, 120.5, 590.0), (false, 120.5, 604.0));
        // Deep in a wide body, nearer its top: onto him.
        let wide = Outline {
            x0: 0,
            cols: vec![Some([500, 600]); 400],
        };
        assert_eq!(at(&wide, 200.5, 530.0), (true, 200.5, 496.0));
        assert_eq!(at(&wide, 200.5, 580.0), (false, 200.5, 604.0));
        // The centre of its sway moves with it.
        let mut f = flake(103.5, 550.0, 4.0);
        f.x0 = 95.0;
        assert!(!keep_out(&narrow, &mut f, 6.0, 2.0));
        assert!((f.x0 - 91.0).abs() < 1e-6);
    }

    /// What the plow has taken up less what it holds or has thrown out, pt^2: nothing.
    fn unaccounted(p: &Plow) -> f32 {
        p.removed + p.caught - (p.carried + p.out + p.thrown + p.cap_volume())
    }

    #[test]
    fn the_plow_gains_speed_brakes_never_and_its_wheels_turn_with_the_way() {
        assert!(
            (Sky::cruise(400.0) - 100.0).abs() < 1e-6,
            "narrow: 100 pt/s"
        );
        assert!(
            (Sky::cruise(1400.0) - 200.0).abs() < 1e-4,
            "7 s for the width"
        );
        assert!((Sky::cruise(4000.0) - 300.0).abs() < 1e-6, "wide: 300 pt/s");
        let a = area();
        let cruise = Sky::cruise(800.0);
        let mut sky = layer(0.0);
        assert!(sky.send_plow());
        let start = sky.plow.expect("plow");
        assert!(
            start.x == 0.0 && start.v == 0.0,
            "it sets off from rest beyond the edge"
        );
        let (mut last, mut t) = (start, 0.0);
        while let Some(p) = sky.plow {
            // It gains 400 pt/s^2 up to its cruise speed and never jumps.
            let dv = p.v - last.v;
            assert!(
                (-1e-3..=PLOW_ACCEL_PT * DT + 1e-3).contains(&dv),
                "{t}: {dv}"
            );
            assert!(p.v <= cruise + 1e-3 && p.x >= last.x);
            if t > 0.0 && p.v < cruise - 1e-3 {
                assert!((dv - PLOW_ACCEL_PT * DT).abs() < 1e-3, "{t}: {dv}");
            }
            // Its wheels turn by the way driven over their radius.
            assert!(
                (p.turn - p.x / WHEEL_PT).abs() < 1e-2,
                "{t}: {} rad",
                p.turn
            );
            last = p;
            sky.step(Weather::Snow, &a, 2.0, DT);
            t += DT;
        }
        assert!((last.v - cruise).abs() < 1e-3);
        // 7 s for the width, its own length and the start-up on top.
        let want = (800.0 + PLOW_LEN_PT) / cruise + cruise / (2.0 * PLOW_ACCEL_PT);
        assert!((t - want).abs() < 0.05, "{t} s vs {want} s");
        // The marks on its tyres are drawn where the wheels have turned to.
        let pal = Palette::of(Scheme::Night);
        let mut sky = layer(0.0);
        assert!(sky.send_plow());
        let marks = |sky: &Sky| -> Vec<(f32, f32)> {
            let p = sky.plow.expect("plow");
            let rear = (p.x - PLOW_LEN_PT) * 2.0;
            rects(&drawn(sky, Scheme::Night))
                .iter()
                .filter(|r| same(r.colour, pal.hub) && (r.rect.w() - 8.0).abs() < 0.01)
                .map(|r| {
                    (
                        (f32::midpoint(r.rect.x0, r.rect.x1) - rear) / 2.0,
                        (a.y1 - f32::midpoint(r.rect.y0, r.rect.y1)) / 2.0,
                    )
                })
                .collect()
        };
        run(&mut sky, Weather::Snow, 1.0);
        let (p, m) = (sky.plow.expect("plow"), marks(&sky));
        assert_eq!(m.len(), 4, "two on each wheel");
        let (c, s) = (p.turn.cos(), p.turn.sin());
        assert!(
            (m[0].0 - (22.0 + 8.8 * c)).abs() < 0.01 && (m[0].1 - (13.0 - 8.8 * s)).abs() < 0.01
        );
        assert!(
            (m[1].0 - (22.0 - 8.8 * c)).abs() < 0.01 && (m[3].0 - (72.0 - 8.8 * c)).abs() < 0.01
        );
        run(&mut sky, Weather::Snow, DT);
        assert!((marks(&sky)[0].0 - m[0].0).abs() > 0.05, "they turn");
    }

    #[test]
    fn what_the_blade_removes_is_in_the_heap_or_thrown_out_of_the_chute() {
        let a = area();
        let mut sky = layer(PACKED_MAX_PT - 0.5);
        sky.dents = vec![0.0; 400];
        for d in &mut sky.dents[100..110] {
            *d = 3.0;
        }
        let start = volume(&sky);
        assert!(sky.send_plow());
        let (mut last, mut jets) = (sky.plow.expect("plow"), 0.0);
        let mut most = 0;
        while let Some(p) = sky.plow {
            // The books close: removed = heap + in the blower + thrown.
            assert!(
                unaccounted(&p).abs() < 0.02 + 2e-4 * p.removed,
                "{}",
                unaccounted(&p)
            );
            assert!(p.caught == 0.0 && p.cap_volume() == 0.0);
            // What it removed is what is gone from the ground, prints counted.
            let gone = start - volume(&sky);
            assert!(
                (p.removed - gone).abs() < 0.02 + 2e-4 * start,
                "{} vs {gone}",
                p.removed
            );
            let col = (p.x / COL_PT) as usize;
            assert!(
                (0..col.min(400)).all(|i| sky.base(i) == 0.0),
                "bare behind the blade"
            );
            // The heap stands on the snow ahead and is never higher than the blade.
            let ahead = sky.surface(col + 1);
            assert!(
                p.heap() + ahead <= BLADE_PT + 1e-3,
                "{} on {ahead}",
                p.heap()
            );
            // The rest leaves through the chute: every particle carries its share, flies up
            // and fades before it could come down.
            jets += sky
                .jets
                .iter()
                .filter(|j| j.t == 0.0)
                .map(|j| j.vol)
                .sum::<f32>();
            assert!(
                (jets - p.thrown).abs() < 0.05 + 2e-4 * p.thrown,
                "{jets} vs {}",
                p.thrown
            );
            assert!(sky.jets.len() <= MAX_JETS);
            assert!(
                sky.jets
                    .iter()
                    .all(|j| j.vy < 0.0 && j.y <= a.y1 - CHUTE_PT.1 * 2.0)
            );
            most = most.max(sky.jets.len());
            last = p;
            sky.step(Weather::Snow, &a, 2.0, DT);
        }
        // All of it was taken, most of it thrown; the heap left with the plow.
        assert!(
            (last.removed - start).abs() < 0.5,
            "{} of {start}",
            last.removed
        );
        assert!(last.thrown > 0.9 * start && last.carried > 10.0);
        assert!(most > 80, "{most} particles in the air at most");
        // Nothing of it lands again.
        run(&mut sky, Weather::Snow, JET_S + 0.1);
        assert!(sky.jets.is_empty() && !sky.lies() && sky.grains.is_empty() && !sky.busy());
        // Without snow ahead the heap may grow as high as the blade: 1728 pt^2.
        assert!((Plow::heap_of(BLADE_PT * HEAP_RUN) - 1728.0).abs() < 1e-3);
    }

    /// A plow two seconds into its drive over bare ground, and the window px of the point
    /// `u` pt from its rear end, `v` pt above the bottom edge.
    fn plow_on_bare_ground() -> (Sky, impl Fn(&Sky, f32, f32) -> (f32, f32)) {
        let mut sky = layer(0.0);
        assert!(sky.send_plow());
        run(&mut sky, Weather::Snow, 2.0);
        let at = |sky: &Sky, u: f32, v: f32| {
            let p = sky.plow.expect("plow");
            ((p.x - PLOW_LEN_PT + u) * 2.0, area().y1 - v * 2.0)
        };
        (sky, at)
    }

    #[test]
    fn flakes_land_on_the_plow_and_leave_with_it() {
        let a = area();
        let (mut sky, at) = plow_on_bare_ground();
        let one = PI * 1.5 * 1.5;
        // A flake falls onto the cabin roof (74 pt up): it lies there, on the roof only.
        let (x, y) = at(&sky, 68.0, 74.0);
        sky.flakes.push(flake(x, y - 4.0, 3.0));
        sky.step(Weather::Snow, &a, 2.0, DT);
        let p = sky.plow.expect("plow");
        assert!(sky.flakes.is_empty() && sky.grains.is_empty() && !sky.lies());
        assert!((p.caught - one).abs() < 1e-3 && (p.cap_volume() - one).abs() < 1e-3);
        assert!(p.cap[22..44].iter().any(|h| *h > 0.5));
        assert!(p.cap[..22].iter().chain(&p.cap[44..]).all(|h| *h == 0.0));
        // One on the blade's top (48 pt), one on the body behind the cabin (46 pt); one into
        // the chute's mouth, which blows it out again.
        for (u, v) in [(111.0, 48.0), (38.0, 46.0), (20.0, 76.0)] {
            let (x, y) = at(&sky, u, v);
            sky.flakes.push(flake(x, y - 4.0, 3.0));
        }
        sky.step(Weather::Snow, &a, 2.0, DT);
        let p = sky.plow.expect("plow");
        assert!(sky.flakes.is_empty() && (p.caught - 4.0 * one).abs() < 1e-3);
        assert!(p.cap[53..].iter().any(|h| *h > 0.5) && p.cap[16..22].iter().any(|h| *h > 0.5));
        assert!(
            p.cap[6..16].iter().all(|h| *h == 0.0),
            "nothing lies on the chute"
        );
        assert!((p.cap_volume() - 3.0 * one).abs() < 1e-3 && (p.out - one).abs() < 1e-3);
        // The plow runs into a flake hanging in its way, ahead of the cabin: taken up too.
        let (x, y) = at(&sky, 89.5, 60.0);
        let mut hangs = flake(x, y, 3.0);
        hangs.v = 0.0;
        sky.flakes.push(hangs);
        sky.step(Weather::Snow, &a, 2.0, DT);
        assert_eq!(sky.flakes.len(), 1, "not yet reached");
        sky.step(Weather::Snow, &a, 2.0, DT);
        let p = sky.plow.expect("plow");
        assert!(sky.flakes.is_empty() && (p.caught - 5.0 * one).abs() < 1e-3);
        // However much falls on it, the cap is never higher than its column's limit (3 pt less
        // the relief); the rest goes through the blower. The books still close.
        for _ in 0..40 {
            let (x, y) = at(&sky, 60.0, 74.0 + CAP_MAX_PT);
            sky.flakes.push(flake(x, y - 4.0, 5.0));
            sky.step(Weather::Snow, &a, 2.0, DT);
        }
        let p = sky.plow.expect("plow");
        assert!(
            p.cap
                .iter()
                .enumerate()
                .all(|(i, h)| *h <= cap_max(i) + 1e-4)
        );
        assert!((28..32).all(|i| (p.cap[i] - cap_max(i)).abs() < 1e-3));
        assert!(
            p.thrown > 100.0 && unaccounted(&p).abs() < 0.05,
            "{}",
            unaccounted(&p)
        );
        assert!(sky.flakes.is_empty() && sky.grains.is_empty() && !sky.lies());
        // The cap is drawn on it and travels with it.
        let pal = Palette::of(Scheme::Night);
        let cap = |sky: &Sky| {
            let top = at(sky, 0.0, 74.0 + CAP_MAX_PT).1;
            let low = top + CAP_RELIEF_PT * 2.0;
            rects(&drawn(sky, Scheme::Night))
                .iter()
                .filter(|r| {
                    same(r.colour, pal.snow) && r.rect.y0 > top - 0.01 && r.rect.y0 < low + 0.01
                })
                .map(|r| r.rect.x0)
                .fold(f32::MAX, f32::min)
        };
        let (x0, p0) = (cap(&sky), sky.plow.expect("plow").x);
        run(&mut sky, Weather::Snow, 0.5);
        let (x1, p1) = (cap(&sky), sky.plow.expect("plow").x);
        assert!(x0 < f32::MAX && ((x1 - x0) - (p1 - p0) * 2.0).abs() < 0.01);
        // It leaves, and its snow with it: nothing of it is left on the ground.
        while sky.plow.is_some() {
            sky.step(Weather::Snow, &a, 2.0, DT);
        }
        run(&mut sky, Weather::Snow, 1.0);
        assert!(!sky.busy() && !sky.lies() && sky.grains.is_empty());
    }

    #[test]
    fn flakes_that_land_on_the_heap_join_the_snow_it_carries() {
        let a = area();
        let mut sky = layer(6.0);
        assert!(sky.send_plow());
        run(&mut sky, Weather::Snow, 3.0);
        let p = sky.plow.expect("plow");
        assert!(p.run() > 20.0, "a heap {} pt long", p.run());
        // On the heap, a third of its length ahead of the blade.
        let x = (p.x + p.run() / 3.0) * 2.0;
        let (top, on) = sky.plow_top(&p, &a, 2.0, x).expect("the heap is there");
        assert_eq!(on, Face::Heap);
        assert!(
            top < sky.ground(&a, 2.0, x) - 10.0,
            "it stands on the snow ahead"
        );
        sky.flakes.push(flake(x, top - 4.0, 3.0));
        let ground = volume(&sky);
        sky.step(Weather::Snow, &a, 2.0, DT);
        let q = sky.plow.expect("plow");
        assert!(sky.flakes.is_empty() && sky.grains.is_empty());
        assert!((q.caught - PI * 2.25).abs() < 1e-3 && unaccounted(&q).abs() < 0.05);
        assert!((ground - volume(&sky) - (q.removed - p.removed)).abs() < 0.05);
    }

    #[test]
    fn a_second_press_while_the_plow_drives_is_ignored() {
        let mut sky = layer(10.0);
        assert!(sky.send_plow());
        run(&mut sky, Weather::Snow, 1.0);
        let before = sky.plow;
        assert!(!sky.send_plow(), "one is driving");
        assert_eq!(sky.plow, before);
        while sky.plow.is_some() {
            run(&mut sky, Weather::Snow, 0.1);
        }
        assert!(sky.send_plow(), "the next one may set off");
    }

    #[test]
    fn the_plow_finishes_its_drive_when_the_snow_stops_and_new_snow_lies_behind_it() {
        // The weather leaves Snow mid-drive: the plow drives on through the thaw.
        let mut sky = layer(12.0);
        assert!(sky.send_plow());
        run(&mut sky, Weather::Snow, 2.0);
        let x = sky.plow.expect("plow").x;
        run(&mut sky, Weather::Clear, 1.0);
        assert!(sky.plow.expect("plow").x > x + 100.0);
        run(&mut sky, Weather::Clear, 8.0);
        assert!(sky.plow.is_none());
        run(&mut sky, Weather::Clear, 2.0);
        assert!(!sky.busy());
        // It goes on snowing: new snow lies behind it at once.
        let mut sky = Sky::new(8);
        run(&mut sky, Weather::Snow, 40.0);
        assert!(sky.send_plow());
        run(&mut sky, Weather::Snow, 5.0);
        let p = sky.plow.expect("plow");
        let behind = (p.x - PLOW_LEN_PT - 40.0) / COL_PT;
        assert!(
            (0..behind as usize).any(|i| sky.base(i) > 0.0),
            "new snow behind it"
        );
        assert!(sky.grains.iter().any(|g| g.x < p.x - PLOW_LEN_PT));
    }

    /// The plow and Father Frost in one window: the plow is sent `off` s after he is due
    /// (before, when negative). What happened, with the invariant checked in every step.
    #[derive(Debug, Default)]
    struct Met {
        /// The scheduler put his start off for the plow; when he started, s after he was due.
        deferred: bool,
        started: Option<f64>,
        /// The plow stood still before him: the gap from the toe of its heap to him then, pt.
        waited: Option<f32>,
        /// The least distance between them while both were there, pt.
        nearest: f32,
        /// How far it drove while he walked out, pt, and its speed a second after he had gone.
        followed: f32,
        after: f32,
    }

    fn meeting(off: f64) -> Met {
        let a = area();
        let due = 20.0;
        let (mut sky, mut st) = (layer(12.0), Stage::new(a, sheet(), 2.0, due));
        let mut met = Met {
            nearest: f32::MAX,
            ..Met::default()
        };
        let (mut sent, mut walk, mut gone) = (false, None, None);
        for k in 0..(60.0 * 60.0) as u32 {
            let t = due - 10.0 + f64::from(k) / 60.0;
            if !sent && t >= due + off {
                sent = sky.send_plow();
            }
            match st.tick(&mut sky, t) {
                Action::Deferred => met.deferred = true,
                Action::Start => met.started = Some(t - due),
                Action::Skipped(why) => panic!("{off}: skipped ({why:?})"),
                Action::Idle => {}
            }
            st.frame(&mut sky, t, |_| {});
            sky.step(Weather::Snow, &a, 2.0, DT);
            let since = met.started.map(|s| t - due - s);
            if let (Some(b), Some(p)) = (&sky.body, sky.plow) {
                // Never in his span: neither the vehicle nor its heap.
                let (from, to) = (b.way[0] as f32, b.way[1] as f32);
                let (rear, front) = (p.x - PLOW_LEN_PT, p.x + p.run());
                assert!(
                    front <= from + 0.01 || rear >= to - 0.01,
                    "{off} s, t {t:.2}: the plow {rear:.1}..{front:.1} in his span {from:.1}..{to:.1}"
                );
                let apart = if front <= from {
                    from - front
                } else {
                    rear - to
                };
                met.nearest = met.nearest.min(apart);
                if p.v == 0.0 && p.t > 1.0 && met.waited.is_none() && front <= from {
                    met.waited = Some(apart);
                }
                if since.is_some_and(|s| s >= FALL + GROUND) && front <= from {
                    let x0 = *walk.get_or_insert(p.x);
                    met.followed = p.x - x0;
                }
            }
            if met.started.is_some() && sky.body.is_none() {
                let at = *gone.get_or_insert(t);
                if t >= at + 1.0 && met.after == 0.0 {
                    met.after = sky.plow.map_or(f32::MAX, |p| p.v);
                }
            }
        }
        assert!(
            sent && sky.plow.is_none() && !st.d.running(),
            "{off}: both are through"
        );
        assert!(
            (350..400).all(|i| sky.base(i) == 0.0),
            "{off}: cleared to the right edge"
        );
        met
    }

    #[test]
    fn the_plow_never_drives_into_father_frost() {
        let cruise = Sky::cruise(800.0);
        let (mut deferred, mut waited) = (0, 0);
        let mut off = -9.0;
        while off <= 13.5 {
            let m = meeting(off);
            let started = m.started.expect("he appears");
            assert!(m.nearest >= 0.0, "{off}: {m:?}");
            if m.deferred {
                // The plow was in the way of his landing place when he was due: he waited
                // for it to pass, and then it was gone before he could meet it.
                deferred += 1;
                assert!(
                    (0.1..8.0).contains(&started) && m.waited.is_none(),
                    "{off}: {m:?}"
                );
            } else {
                assert!(started.abs() < 0.02, "{off}: {m:?}");
            }
            if let Some(gap) = m.waited {
                // It braked to a stop 12 pt before him and waited; when he walked out it
                // followed him, and once he had gone it drove on, gaining speed.
                waited += 1;
                assert!(
                    (gap - GAP_PT).abs() < 0.5,
                    "{off}: stopped {gap} pt before him"
                );
                assert!(
                    m.followed > 60.0,
                    "{off}: it followed him {} pt",
                    m.followed
                );
                assert!(
                    m.after > 0.5 * cruise,
                    "{off}: {} pt/s a second later",
                    m.after
                );
                assert!(
                    m.nearest > GAP_PT - 4.0,
                    "{off}: {} pt at the nearest",
                    m.nearest
                );
            }
            off += 0.75;
        }
        assert!(
            deferred >= 2 && waited >= 12,
            "{deferred} deferred, {waited} waited"
        );
    }

    #[test]
    fn the_plow_is_in_his_way_only_while_it_cannot_stop_before_his_landing_place() {
        let a = area();
        let mut sky = layer(12.0);
        // His landing place 550..685 pt, on the bottom edge.
        let (span, floor) = ([1100.0, 1370.0], a.y1);
        assert_eq!(sky.plow_blocks(&a, 2.0, span, floor), None, "no plow");
        assert!(sky.send_plow());
        let cruise = Sky::cruise(800.0);
        let mut states = Vec::new();
        while let Some(p) = sky.plow {
            let wait = sky.plow_blocks(&a, 2.0, span, floor);
            // Free while it can still stop with its full heap and the gap before him, and
            // once its rear end has passed him; in between it is in the way.
            let reach = p.x + BLADE_PT * HEAP_RUN + GAP_PT + p.v * p.v / (2.0 * PLOW_ACCEL_PT);
            let rear = p.x - PLOW_LEN_PT;
            if reach < 550.0 - 2.5 || rear >= 685.0 {
                assert_eq!(wait, None, "at {} pt", p.x);
            } else if reach > 550.0 && rear < 685.0 {
                // About the time it needs to pass, at its cruise speed.
                let wait = wait.expect("in the way");
                let need = (685.0 - rear) / cruise;
                assert!(
                    (need.max(0.1)..need + 0.5).contains(&wait),
                    "{wait} vs {need}"
                );
            }
            // A pane that ends above the plow (he would stand 84 pt or more over the bottom
            // edge) is never in its way.
            assert_eq!(
                sky.plow_blocks(&a, 2.0, span, a.y1 - 2.0 * PLOW_TALL_PT),
                None
            );
            states.push(wait.is_some());
            sky.step(Weather::Snow, &a, 2.0, DT);
        }
        // Free, then in the way, then free again: once each.
        let changes = states.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(!states[0] && changes == 2, "{changes} changes");
    }

    /// The unlit corner his appearance needs rises with the snow he would stand on: by the
    /// depth under his standing box less his boots' sink, nothing on bare ground or in an
    /// upper pane (D335).
    #[test]
    fn the_corner_he_needs_unlit_rises_with_the_snow_under_his_standing_box() {
        let a = area();
        let bottom = Anchor {
            right: f64::from(a.x1) / 2.0,
            bottom: f64::from(a.y1) / 2.0,
            top: 0.0,
        };
        let [x0, _, x1, _] = wanderer::standing_box(bottom.right, bottom.bottom);
        assert!(layer(0.0).stand_lift(&a, 2.0, &bottom, [x0, x1]).abs() < 1e-9);
        let full = layer(PACKED_MAX_PT);
        assert!(
            (full.stand_lift(&a, 2.0, &bottom, [x0, x1]) + f64::from(PACKED_MAX_PT) - 3.5).abs()
                < 1e-3
        );
        let mut uneven = layer(0.0);
        // Snow only under the right half of his box: the mean over the box.
        let mid = (f64::midpoint(x0, x1) / f64::from(COL_PT)) as usize;
        for h in &mut uneven.packed[mid..(x1 / f64::from(COL_PT)) as usize] {
            *h = 20.0;
        }
        let lift = uneven.stand_lift(&a, 2.0, &bottom, [x0, x1]);
        assert!(
            (-10.0 + 3.5 - 0.5..=-10.0 + 3.5 + 0.5).contains(&lift),
            "{lift}"
        );
        let upper = Anchor {
            bottom: bottom.bottom - 200.0,
            ..bottom
        };
        assert!(full.stand_lift(&a, 2.0, &upper, [x0, x1]).abs() < 1e-9);
    }

    /// On a full layer (45.5 pt) he stands 42 pt over the bottom edge: still on the plow's
    /// level (it is 84 pt high), so he stops it; only a figure in an upper pane does not (D335).
    #[test]
    fn on_a_full_layer_he_still_stops_the_plow_and_only_an_upper_pane_does_not() {
        let a = area();
        let mut sky = layer(PACKED_MAX_PT);
        sky.fresh = vec![SURFACE_MAX_PT - PACKED_MAX_PT; 400];
        let stands = a.y1 - 2.0 * (SURFACE_MAX_PT - 3.5);
        let him = |floor: f32| Body {
            way: [550.0, 685.0],
            outline: None,
            floor: f64::from(floor),
            lying: false,
        };
        // Its blade over his landing place, at cruise speed: in the way on the full layer,
        // as on the bare edge; never below an upper pane.
        assert!(sky.send_plow());
        let p = sky.plow.expect("plow");
        sky.plow = Some(Plow {
            x: 500.0,
            v: Sky::cruise(800.0),
            ..p
        });
        let span = [1100.0, 1370.0];
        let bare = sky.plow_blocks(&a, 2.0, span, a.y1);
        assert!(bare.is_some());
        assert_eq!(sky.plow_blocks(&a, 2.0, span, stands), bare);
        assert_eq!(
            sky.plow_blocks(&a, 2.0, span, a.y1 - 2.0 * PLOW_TALL_PT),
            None
        );
        // A drive from the left edge: it clears the full layer, carries a heap no higher than
        // the blade and stops 12 pt before him.
        sky.plow = Some(p);
        sky.body = Some(him(stands));
        let (mut t, mut last) = (0.0, p);
        while t < 12.0 {
            run(&mut sky, Weather::Snow, DT);
            t += DT;
            let q = sky.plow.expect("it waits for him");
            let ahead = sky.surface((q.x / COL_PT) as usize + 1);
            assert!(
                q.heap() + ahead <= BLADE_PT + 1e-3,
                "{} on {ahead}",
                q.heap()
            );
            assert!(q.x + q.run() + GAP_PT <= 550.0 + 0.5, "{t}: {}", q.x);
            last = q;
        }
        assert!(last.v == 0.0, "it stopped");
        assert!(
            (last.x + last.run() + GAP_PT - 550.0).abs() < 0.5,
            "{} pt before him",
            550.0 - last.x - last.run()
        );
        let col = (last.x / COL_PT) as usize;
        assert!(
            (4..col).all(|i| sky.base(i) < 3.0),
            "cleared behind the blade"
        );
        assert!(unaccounted(&last).abs() < 0.05 + 2e-4 * last.removed);
        // In an upper pane he does not stop it.
        sky.body = Some(him(a.y1 - 2.0 * PLOW_TALL_PT));
        run(&mut sky, Weather::Snow, 1.0);
        assert!(sky.plow.is_some_and(|q| q.v > 0.0), "it drives on");
    }

    #[test]
    fn the_plow_is_drawn_clipped_with_its_heap_its_chute_and_its_beacon() {
        let a = area();
        let pal = Palette::of(Scheme::Night);
        let mut sky = layer(10.0);
        assert!(sky.send_plow());
        run(&mut sky, Weather::Snow, 3.0);
        let p = sky.plow.expect("plow");
        let ch = drawn(&sky, Scheme::Night);
        // Everything of it is clipped to the area (it enters and leaves through the edges).
        let clips: Vec<_> = ch
            .items
            .iter()
            .filter_map(|i| match i {
                ChromeItem::Clip(c) => Some(*c),
                _ => None,
            })
            .collect();
        assert_eq!(
            clips,
            [Some(a), None, Some(a), None],
            "the plow, then the jets"
        );
        let all = rects(&ch);
        let rear = (p.x - PLOW_LEN_PT) * 2.0;
        let part = |u: [f32; 2], v: [f32; 2], colour: [f32; 4]| {
            all.iter()
                .filter(|r| {
                    same(r.colour, colour)
                        && (r.rect.x0 - (rear + u[0] * 2.0)).abs() < 0.01
                        && (r.rect.x1 - (rear + u[1] * 2.0)).abs() < 0.01
                        && (r.rect.y0 - (a.y1 - v[1] * 2.0)).abs() < 0.01
                        && (r.rect.y1 - (a.y1 - v[0] * 2.0)).abs() < 0.01
                })
                .count()
        };
        // The vehicle as before: body, cabin, window, two wheels, the arm, the blade.
        // Every part twice the size of the first plow (D335): 116 x 84 pt, the blade 48 pt.
        assert_eq!(part([0.0, 92.0], [14.0, 46.0], pal.body), 1);
        assert_eq!(part([44.0, 88.0], [42.0, 74.0], pal.cabin), 1);
        assert_eq!(part([58.0, 82.0], [50.0, 68.0], pal.glass), 1);
        assert_eq!(part([9.0, 35.0], [0.0, 26.0], pal.tyre), 1);
        assert_eq!(part([59.0, 85.0], [0.0, 26.0], pal.tyre), 1);
        assert_eq!(part([88.0, 108.0], [18.0, 24.0], pal.tyre), 1);
        assert_eq!(part([106.0, 116.0], [0.0, 48.0], pal.blade), 1);
        // The chute behind the cabin: its pipe, its hood and its mouth, where the jet starts.
        assert_eq!(part([18.0, 28.0], [42.0, 68.0], pal.cabin), 1);
        assert_eq!(part([12.0, 32.0], [64.0, 76.0], pal.body), 1);
        assert_eq!(part([12.0, 18.0], [68.0, 74.0], pal.tyre), 1);
        let newest = sky.jets.last().expect("it throws snow");
        assert!(newest.t == 0.0 && (newest.x - (rear + CHUTE_PT.0 * 2.0)).abs() < 0.01);
        assert!((newest.y - (a.y1 - CHUTE_PT.1 * 2.0)).abs() < 0.01 && newest.vy < 0.0);
        // The beacon blinks twice a second.
        let lit = (p.t * BEACON_HZ).fract() < 0.5;
        let lamp = if lit { pal.beacon } else { pal.beacon_off };
        assert_eq!(part([60.0, 72.0], [72.0, 84.0], lamp), 1);
        // The heap: columns from the blade on, standing on the snow ahead and falling to it,
        // none above the blade.
        let front = (p.x * 2.0).round();
        let heap: Vec<_> = all
            .iter()
            .filter(|r| same(r.colour, pal.snow) && r.radius == 0.0 && r.rect.w() <= 4.5)
            .filter(|r| r.rect.x0 >= front - 0.01 && r.rect.x0 < front + p.run() * 2.0)
            .filter(|r| r.rect.y0 < a.y1 - 10.0 * 2.0 - 0.5)
            .map(|r| (a.y1 - r.rect.y0) / 2.0)
            .collect();
        assert!(heap.len() >= 8, "{} columns", heap.len());
        assert!(
            heap.iter().all(|h| *h <= BLADE_PT + 1e-3 && *h > 10.0),
            "{heap:?}"
        );
        assert!(
            (heap[0] - (10.0 + p.heap())).abs() < 1.2,
            "{} vs {}",
            heap[0],
            p.heap()
        );
        // Its colours are the same on paper but for the blade and the tyres.
        let paper = Palette::of(Scheme::Paper);
        assert!(same(paper.body, pal.body) && !same(paper.blade, pal.blade));
        assert!(!same(paper.tyre, pal.tyre) && same(paper.cabin, pal.cabin));
    }

    #[test]
    fn particles_stay_inside_their_limits_for_a_huge_window() {
        let mut sky = Sky::new(5);
        let a = Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 20_000.0,
            y1: 1000.0,
        };
        for _ in 0..600 {
            sky.step(Weather::Rain, &a, 1.0, DT);
        }
        assert!(sky.drops.len() <= MAX_DROPS);
        assert!(sky.spray.len() <= MAX_SPRAY);
        let mut sky = Sky::new(5);
        assert!(sky.send_plow());
        for _ in 0..1800 {
            sky.step(Weather::Snow, &a, 1.0, DT);
            assert!(sky.flakes.len() <= MAX_FLAKES && sky.grains.len() <= MAX_GRAINS);
            assert!(sky.jets.len() <= MAX_JETS);
        }
        // What a frame draws at most: two rectangles per flake, grain and layer column, one
        // per particle of the jet, the plow.
        let shapes = rects(&drawn(&sky, Scheme::Night)).len();
        let bound = 2 * (MAX_FLAKES + MAX_PUFF + MAX_RESTING + MAX_GRAINS)
            + 2 * sky.packed.len()
            + MAX_JETS
            + 2 * (BLADE_PT * HEAP_RUN / COL_PT) as usize
            + 22
            + CAP_COLS;
        assert!(shapes <= bound, "{shapes} shapes, at most {bound}");
        eprintln!("20000 pt wide: {shapes} shapes in a frame, at most {bound}");
    }

    #[test]
    fn a_bad_step_changes_nothing() {
        let mut sky = Sky::new(9);
        let a = area();
        sky.step(Weather::Rain, &a, 2.0, f32::NAN);
        sky.step(Weather::Rain, &a, 2.0, -1.0);
        sky.step(Weather::Rain, &a, 0.0, 0.1);
        assert!(!sky.busy());
    }

    #[test]
    fn the_button_sits_at_the_right_edge_mid_height_and_hits_its_circle() {
        let a = area();
        let r = button_rect(&a, 2.0);
        assert!((r.x1 - (1600.0 - 24.0)).abs() < 0.01);
        assert!((r.w() - 52.0).abs() < 0.01);
        assert!((f32::midpoint(r.y0, r.y1) - 540.0).abs() <= 1.0);
        let (cx, cy) = (f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1));
        assert!(button_hit(&a, 2.0, cx, cy));
        assert!(
            !button_hit(&a, 2.0, r.x0 + 1.0, r.y0 + 1.0),
            "a corner is not the circle"
        );
    }

    #[test]
    fn the_clear_button_sits_below_the_weather_button_while_it_snows() {
        let a = area();
        for scale in [1.0, 2.0] {
            let w = button_rect(&a, scale);
            let c = clear_rect(&a, scale).expect("room below");
            // Directly below it: the same circle, the same distance from the right edge, 8 pt
            // lower than its bottom.
            assert!((c.x0 - w.x0).abs() < 1e-6 && (c.x1 - w.x1).abs() < 1e-6);
            assert!((c.w() - w.w()).abs() < 1e-6 && (c.h() - w.h()).abs() < 1e-6);
            assert!(
                (c.y0 - w.y1 - BUTTON_GAP_PT * scale).abs() < 1e-6,
                "no overlap"
            );
            // Each is hit on its own circle only; the clear button only while it snows.
            let mid = |r: &Rect| (f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1));
            let ((wx, wy), (cx, cy)) = (mid(&w), mid(&c));
            assert!(clear_hit(&a, scale, cx, cy) && !button_hit(&a, scale, cx, cy));
            assert!(!clear_hit(&a, scale, wx, wy));
            assert!(!clear_hit(&a, scale, c.x0 + 1.0, c.y0 + 1.0), "a corner");
            assert!(
                !clear_hit(&a, scale, cx, f32::midpoint(w.y1, c.y0)),
                "the gap"
            );
            let at = |weather, x, y| sky_button(&a, scale, weather, x, y);
            assert_eq!(at(Weather::Snow, cx, cy), Some(SkyButton::Clear));
            assert_eq!(at(Weather::Rain, cx, cy), None);
            assert_eq!(at(Weather::Clear, cx, cy), None);
            for weather in [Weather::Clear, Weather::Rain, Weather::Snow] {
                assert_eq!(at(weather, wx, wy), Some(SkyButton::Weather));
                assert_eq!(at(weather, cx, f32::midpoint(w.y1, c.y0)), None);
            }
        }
        // Drawn like the weather button: its disc and ring, brighter under the pointer, and a
        // glyph of unlit bars and dots inside the circle.
        let (mut plain, mut hover) = (Chrome::new(), Chrome::new());
        clear_chrome(&mut plain, &metrics(), &a, false);
        clear_chrome(&mut hover, &metrics(), &a, true);
        let c = clear_rect(&a, 2.0).expect("room below");
        let (p, h) = (rects(&plain), rects(&hover));
        assert_eq!(
            p.len(),
            13,
            "ring, disc, the arm, eight dots of blade, two of snow"
        );
        assert_eq!(p[0].rect, c);
        assert!(p.iter().all(|r| !r.shade && !r.lit));
        let (mx, my) = (f32::midpoint(c.x0, c.x1), f32::midpoint(c.y0, c.y1));
        for r in &p[2..] {
            for (x, y) in [(r.rect.x0, r.rect.y0), (r.rect.x1, r.rect.y1)] {
                assert!(
                    (x - mx).hypot(y - my) < c.w() / 2.0 - 4.0,
                    "inside the disc"
                );
            }
        }
        assert!(p.iter().zip(&h).all(|(a, b)| b.colour[3] > a.colour[3]));
        let mut weather = Chrome::new();
        button_chrome(&mut weather, &metrics(), &a, Weather::Snow, false);
        let w = rects(&weather);
        assert!(same(w[0].colour, p[0].colour) && same(w[1].colour, p[1].colour));
        // An area too low for a second button below the first: none, and no hit.
        let low = Rect {
            y1: a.y0 + 150.0,
            ..a
        };
        assert!(clear_rect(&low, 2.0).is_none());
        let (lx, ly) = mid_of(&button_rect(&low, 2.0));
        assert_eq!(sky_button(&low, 2.0, Weather::Snow, lx, ly + 68.0), None);
        let mut none = Chrome::new();
        clear_chrome(&mut none, &metrics(), &low, false);
        assert!(none.is_empty());
    }

    fn mid_of(r: &Rect) -> (f32, f32) {
        (f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1))
    }

    #[test]
    fn every_particle_is_a_shade_rectangle() {
        let mut sky = Sky::new(1);
        run(&mut sky, Weather::Snow, 20.0);
        assert!(sky.send_plow());
        run(&mut sky, Weather::Snow, 2.0);
        run(&mut sky, Weather::Rain, 0.5);
        let ch = drawn(&sky, Scheme::Night);
        let all = rects(&ch);
        assert!(sky.plow.is_some() && !sky.grains.is_empty() && !sky.jets.is_empty());
        assert!(!sky.drops.is_empty() && !sky.flakes.is_empty());
        assert!(all.len() > 500 && all.iter().all(|r| r.shade && !r.lit));
    }
}
