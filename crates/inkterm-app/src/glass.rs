//! Break (`docs/specs/break-glass.md`): the window as a pane of glass, how it cracks and how its
//! pieces fall, lie down and come back. Free of window state, so it is tested headless; the glue is
//! `win/glass.rs`, the drawing `inkterm_render::glass`.
//!
//! The room's units: the window has the area of the design window, 928 x 626 (FR-BG-10). Cracks are
//! cut in page coordinates (origin top left, y down); the pieces move in the room (origin in the
//! middle of the window, x right, y up, z towards the viewer).

use inkterm_render::glass::{DUST_WORDS, Dust, Mesh, POSE_WORDS, Pose, THICK, WALL, side};
use std::f32::consts::{PI, TAU};

type V2 = [f32; 2];
type V3 = [f32; 3];
/// A rotation: x, y, z, w.
type Quat = [f32; 4];
type Poly = Vec<V2>;

/// Area of the window in the room's units.
const DESIGN: f32 = 928.0 * 626.0;
/// Fall (units/s^2) and the friction of a piece that slides on the floor.
const GRAVITY: f32 = 1650.0;
const SLIDE: f32 = 720.0;
/// Step of the simulation (s), and the longest time one frame moves it on.
const STEP: f32 = 1.0 / 240.0;
const MAX_DT: f32 = 0.05;
/// How fast the cracks run (units/s).
const CRACK_SPEED: f32 = 2600.0;
/// Rays of the cracks.
const RAYS: usize = 23;
/// Cells of the heap's height map.
const CELL: f32 = 16.0;
const CELLS_Z: usize = 60;
/// Highest heap (units).
const HEAP_MAX: f32 = 46.0;
/// Most splinters.
const DUST_MAX: usize = 1500;
/// Speed of a landing that breaks a piece again.
const BREAK_AT: f32 = 330.0;
/// A landing slower than this ends the hopping.
const CALM: f32 = 150.0;
/// Flight of a piece back to its place, and the closing of the cracks (s).
const FLY: f32 = 0.95;
const HEAL: f32 = 0.55;
/// When the help shows (s after the hit), and how long it fades in.
const HELP_AT: f32 = 2.2;

const NO_TURN: Quat = [0.0, 0.0, 0.0, 1.0];

/// Seeded random numbers in 0..1 (mulberry32).
#[derive(Debug, Clone)]
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let s = self.0;
        let mut t = (s ^ (s >> 15)).wrapping_mul(1 | s);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(0x3D | t)) ^ t;
        ((t ^ (t >> 14)) >> 8) as f32 / (1_u32 << 24) as f32
    }

    /// A number in -0.5..0.5.
    fn mid(&mut self) -> f32 {
        self.next() - 0.5
    }

    fn pick(&mut self, n: usize) -> usize {
        ((self.next() * n as f32) as usize).min(n.saturating_sub(1))
    }
}

fn lerp(a: f32, b: f32, u: f32) -> f32 {
    a + (b - a) * u
}

fn smooth(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

fn dir(a: f32) -> V2 {
    [a.cos(), a.sin()]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `a + b * k`.
fn add(a: V3, b: V3, k: f32) -> V3 {
    std::array::from_fn(|i| a[i] + b[i] * k)
}

fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}

fn qmul(a: Quat, b: Quat) -> Quat {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn qnorm(q: Quat) -> Quat {
    let l = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    q.map(|x| x / l)
}

/// `v` turned by `q`.
fn turn(q: Quat, v: V3) -> V3 {
    let u = [q[0], q[1], q[2]];
    let t = cross(u, v).map(|x| 2.0 * x);
    add(add(v, t, q[3]), cross(u, t), 1.0)
}

/// `v` turned back by `q`.
fn turn_back(q: Quat, v: V3) -> V3 {
    turn([-q[0], -q[1], -q[2], q[3]], v)
}

/// The rotation by `angle` around `axis`.
fn around(axis: V3, angle: f32) -> Quat {
    let l = len(axis);
    if l < 1e-9 {
        return NO_TURN;
    }
    let (s, c) = (angle / 2.0).sin_cos();
    [axis[0] / l * s, axis[1] / l * s, axis[2] / l * s, c]
}

/// From `a` to `b` the short way; `u` past 1 goes on in the same direction.
fn nlerp(a: Quat, b: Quat, u: f32) -> Quat {
    let near = a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>();
    let s = if near < 0.0 { -1.0 } else { 1.0 };
    qnorm(std::array::from_fn(|i| lerp(a[i] * s, b[i], u)))
}

/// The two sides of a convex polygon along the line through `p` in direction `d`.
fn split(poly: &[V2], p: V2, d: V2) -> [Poly; 2] {
    let side = |q: V2| (q[0] - p[0]) * d[1] - (q[1] - p[1]) * d[0];
    let mut out = [Vec::new(), Vec::new()];
    for (i, &q) in poly.iter().enumerate() {
        let r = poly[(i + 1) % poly.len()];
        let (s, t) = (side(q), side(r));
        out[usize::from(s < 0.0)].push(q);
        if s * t < 0.0 {
            let u = s / (s - t);
            let m = [lerp(q[0], r[0], u), lerp(q[1], r[1], u)];
            out[0].push(m);
            out[1].push(m);
        }
    }
    out
}

/// Twice the signed area under each edge, with the edge.
fn edges(p: &[V2]) -> impl Iterator<Item = (V2, V2, f32)> + '_ {
    (0..p.len()).map(move |i| {
        let (q, r) = (p[i], p[(i + 1) % p.len()]);
        (q, r, q[0] * r[1] - r[0] * q[1])
    })
}

fn area(p: &[V2]) -> f32 {
    edges(p).map(|(_, _, c)| c).sum::<f32>().abs() / 2.0
}

/// The centre of mass. Taken from the first corner: far from the origin `f32` is too coarse.
fn middle(p: &[V2]) -> V2 {
    let o = p[0];
    let near: Poly = p.iter().map(|q| [q[0] - o[0], q[1] - o[1]]).collect();
    let (mut s, mut x, mut y) = (0.0, 0.0, 0.0);
    for (q, r, c) in edges(&near) {
        s += c;
        x += (q[0] + r[0]) * c;
        y += (q[1] + r[1]) * c;
    }
    if s.abs() < 1e-6 {
        return o;
    }
    [o[0] + x / 3.0 / s, o[1] + y / 3.0 / s]
}

/// One piece as it leaves the frame, and the smaller ones it breaks into on the floor.
#[derive(Debug, Clone)]
struct Cut {
    whole: Poly,
    parts: Vec<Poly>,
}

/// Cuts the sheet: rays from the hit, crossed by shorter cracks.
struct Cutter {
    rng: Rng,
    hit: V2,
    out: Vec<Poly>,
}

impl Cutter {
    fn keep(&mut self, p: Poly) {
        if p.len() > 2 && area(&p) > 0.5 {
            self.out.push(p);
        }
    }

    fn off(&self, a: f32, r: f32) -> V2 {
        let d = dir(a);
        [self.hit[0] + d[0] * r, self.hit[1] + d[1] * r]
    }

    /// The wedge `poly` around the angle `a`, `width` wide, cut from the distance `r` outwards.
    fn carve(&mut self, mut poly: Poly, a: f32, mut r: f32, width: f32, deep: u8) {
        for _ in 0..12 {
            if area(&poly) < 60.0 {
                break;
            }
            let across = dir(a + PI / 2.0 + self.rng.mid() * 0.95);
            let [far, near] = split(&poly, self.off(a, r), across);
            if area(&near) < 1.0 || area(&far) < 1.0 {
                break;
            }
            self.keep(near);
            poly = far;
            if width * r > 70.0 && deep < 4 && self.rng.next() < 0.75 {
                // The crack forks.
                let b = a + self.rng.mid() * width * 0.35;
                let along = dir(b + self.rng.mid() * 0.22);
                let halves = split(&poly, self.off(b, r), along);
                if halves.iter().all(|h| area(h) > 60.0) {
                    for h in halves {
                        let m = middle(&h);
                        let to = (m[1] - self.hit[1]).atan2(m[0] - self.hit[0]);
                        let next = r * (1.25 + 0.5 * self.rng.next());
                        self.carve(h, to, next, width * 0.55, deep + 1);
                    }
                    return;
                }
            }
            r *= 1.7 + 1.1 * self.rng.next();
        }
        self.keep(poly);
    }
}

/// The pieces of a sheet of `size` hit at `hit`.
fn cut(size: V2, hit: V2, seed: u32) -> Vec<Cut> {
    let mut c = Cutter {
        rng: Rng(seed),
        hit,
        out: Vec::new(),
    };
    let sheet = [[0.0, 0.0], [size[0], 0.0], size, [0.0, size[1]]];
    let rays: Vec<f32> = (0..RAYS)
        .map(|i| (i as f32 + 0.5 + c.rng.mid() * 0.75) / RAYS as f32 * TAU)
        .collect();
    for (i, &a) in rays.iter().enumerate() {
        let b = rays.get(i + 1).copied().unwrap_or(rays[0] + TAU);
        let [_, half] = split(&sheet, hit, dir(a));
        if half.len() < 3 {
            continue;
        }
        let [wedge, _] = split(&half, hit, dir(b));
        if wedge.len() > 2 {
            let from = 11.0 + 9.0 * c.rng.next();
            c.carve(wedge, f32::midpoint(a, b), from, b - a, 0);
        }
    }
    let mut rng = c.rng;
    c.out
        .into_iter()
        .map(|whole| {
            let goal = match area(&whole) {
                a if a > 9000.0 => 4,
                a if a > 2600.0 => 3,
                a if a > 900.0 => 2,
                _ => 1,
            };
            let mut parts = vec![whole.clone()];
            for _ in 0..9 {
                if parts.len() >= goal {
                    break;
                }
                parts.sort_by(|a, b| area(b).total_cmp(&area(a)));
                let big = parts.remove(0);
                let m = middle(&big);
                let at = [m[0] + rng.mid() * 12.0, m[1] + rng.mid() * 12.0];
                let halves = split(&big, at, dir(rng.next() * TAU));
                if halves.iter().all(|h| area(h) > 90.0) {
                    parts.extend(halves);
                } else {
                    parts.push(big);
                }
            }
            Cut { whole, parts }
        })
        .collect()
}

/// A slow wave through the sheet, the same on both sides of a crack: glass does not crack along a
/// ruler. The frame and the hit stay where they are.
fn bend(size: V2, hit: V2, q: V2) -> V2 {
    let rim = q[0].min(size[0] - q[0]).min(q[1]).min(size[1] - q[1]);
    let m = smooth(rim / 40.0) * smooth((q[0] - hit[0]).hypot(q[1] - hit[1]) / 90.0);
    let (x, y) = (q[0], q[1]);
    [
        x + m * (5.0 * (y * 0.013 + 1.3).sin() + 1.6 * (x * 0.021 + y * 0.029).sin()),
        y + m * (5.0 * (x * 0.012 + 0.4).sin() + 1.6 * (y * 0.023 - x * 0.027).sin()),
    ]
}

/// Whether `q` lies on the outline of `poly`.
fn on_rim(q: V2, poly: &[V2]) -> bool {
    edges(poly).any(|(a, b, _)| {
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let l = ex.hypot(ey).max(1e-6);
        let off = ((q[0] - a[0]) * ey - (q[1] - a[1]) * ex) / l;
        let along = ((q[0] - a[0]) * ex + (q[1] - a[1]) * ey) / l;
        off.abs() < 0.03 && along > -0.03 && along < l + 0.03
    })
}

/// The bent outline of a part: its points, and whether the edge from each is a flaw inside `whole`.
fn outline(size: V2, hit: V2, part: &[V2], whole: &[V2]) -> Vec<(V2, bool)> {
    let mut out = Vec::new();
    for (q, r, _) in edges(part) {
        let n = ((r[0] - q[0]).hypot(r[1] - q[1]) / 9.0).ceil().max(1.0) as usize;
        let mid = [f32::midpoint(q[0], r[0]), f32::midpoint(q[1], r[1])];
        let flaw = !on_rim(mid, whole);
        for k in 0..n {
            let u = k as f32 / n as f32;
            let p = [lerp(q[0], r[0], u), lerp(q[1], r[1], u)];
            out.push((bend(size, hit, p), flaw));
        }
    }
    out
}

/// A part of the sheet that is drawn as one: a body carries one, or several until it breaks.
#[derive(Debug, Clone)]
struct Part {
    /// Its middle on the page, and in the room at home.
    centre: V2,
    home: V3,
    /// Its outline around the middle (x right, y up) with the flaws.
    rim: Vec<(V2, bool)>,
    area: f32,
    seed: f32,
    /// Still one with its neighbours.
    whole: bool,
    /// From the middle of its body.
    off: V3,
    pos: V3,
    q: Quat,
    /// How far it has left the sheet (0..1): lit as part of the window, or as a body in the room.
    loose: f32,
}

/// A part's flight home.
#[derive(Debug, Clone, Copy)]
struct Flight {
    pos: V3,
    q: Quat,
    loose: f32,
    at: f32,
    arc: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// In the frame.
    Held,
    /// In the air, hopping.
    Free,
    /// On the floor, lying down.
    Lying,
    Still,
}

/// A rigid piece.
#[derive(Debug, Clone)]
struct Body {
    parts: Vec<usize>,
    home: V3,
    area: f32,
    /// The points of its outline that can touch something.
    pts: Vec<V2>,
    /// Inverse inertia around its axes, per mass.
    inertia: V3,
    pos: V3,
    q: Quat,
    v: V3,
    w: V3,
    loose: f32,
    state: State,
    /// Distance from the hit, when it lets go, how it leans and stands back until then.
    dist: f32,
    at: f32,
    lean: Quat,
    dent: f32,
    landed: Option<f32>,
    lie: Lie,
}

/// How a piece lies down.
#[derive(Debug, Clone, Copy, Default)]
struct Lie {
    /// The face that ends on top: 1 the page, -1 its back.
    up: f32,
    /// Speed of the tipping and of the turn around the vertical (rad/s).
    tip: f32,
    yaw: f32,
    /// The angle it stops at, the height it lies on, and what is left of the height it began at.
    tilt: f32,
    base: f32,
    off: f32,
    /// It has rocked back once; it is down.
    rocked: bool,
    down: bool,
}

/// A splinter.
#[derive(Debug, Clone, Copy)]
struct Splinter {
    p: V3,
    v: V3,
    turn: V3,
    spin: V3,
    size: f32,
    still: bool,
}

/// The broken window.
#[derive(Debug, Clone)]
pub(crate) struct Pane {
    size: V2,
    hit: V2,
    rng: Rng,
    parts: Vec<Part>,
    bodies: Vec<Body>,
    dust: Vec<Splinter>,
    heap: Vec<f32>,
    cells_x: usize,
    /// Seconds since the hit, and what a frame left over of a step.
    t: f32,
    rest: f32,
    /// The repair: seconds since Esc, the flights, seconds since the last piece came home.
    back: Option<f32>,
    flights: Vec<Flight>,
    healing: f32,
}

/// Points per unit of the room in a window of `size` points.
pub(crate) fn unit(size: V2) -> f32 {
    (size[0] * size[1] / DESIGN).sqrt().max(1e-3)
}

impl Pane {
    /// A window of `size` points, hit at `hit` (points).
    pub(crate) fn new(size: V2, hit: V2, seed: u32) -> Self {
        let k = unit(size);
        let size = size.map(|x| x / k);
        let hit = [
            (hit[0] / k).clamp(1.0, size[0] - 1.0),
            (hit[1] / k).clamp(1.0, size[1] - 1.0),
        ];
        let cells_x = (2.0 * side(size[0]) / CELL).ceil() as usize;
        let mut pane = Self {
            size,
            hit,
            rng: Rng(seed.wrapping_add(9)),
            parts: Vec::new(),
            bodies: Vec::new(),
            dust: Vec::new(),
            heap: vec![0.0; cells_x * CELLS_Z],
            cells_x,
            t: 0.0,
            rest: 0.0,
            back: None,
            flights: Vec::new(),
            healing: 0.0,
        };
        for c in cut(size, hit, seed) {
            pane.take(&c);
        }
        pane.pose();
        pane
    }

    /// One cut piece becomes a body with its parts.
    fn take(&mut self, c: &Cut) {
        let first = self.parts.len();
        let [w, h] = self.size;
        let mut rim = false;
        for p in &c.parts {
            let o = outline(self.size, self.hit, p, &c.whole);
            let plain: Poly = o.iter().map(|(q, _)| *q).collect();
            rim |= p
                .iter()
                .any(|q| q[0] < 1.0 || q[1] < 1.0 || q[0] > w - 1.0 || q[1] > h - 1.0);
            let m = middle(&plain);
            self.parts.push(Part {
                centre: m,
                home: [m[0] - w / 2.0, h / 2.0 - m[1], 0.0],
                rim: o
                    .into_iter()
                    .map(|(q, flaw)| ([q[0] - m[0], m[1] - q[1]], flaw))
                    .collect(),
                area: area(&plain).max(0.01),
                seed: self.rng.next(),
                whole: c.parts.len() > 1,
                off: [0.0; 3],
                pos: [0.0; 3],
                q: NO_TURN,
                loose: 0.0,
            });
        }
        let mut b = self.body((first..self.parts.len()).collect());
        let r = &mut self.rng;
        let at = [b.home[0] + w / 2.0, h / 2.0 - b.home[1]];
        b.dist = (at[0] - self.hit[0]).hypot(at[1] - self.hit[1]);
        // The frame holds its pieces a little longer.
        b.at = 0.34 + b.dist / 2000.0 + r.next() * 0.34;
        if rim {
            b.at += 0.1 + r.next() * 0.95;
        }
        let much = (0.004 + 0.012 * r.next()) * (1.0 + 2.0 * (-b.dist / 90.0).exp());
        b.lean = around([r.mid(), r.mid(), 0.0], much);
        b.dent = -13.0 * (-b.dist / 80.0).exp() - 1.6 * r.next();
        self.bodies.push(b);
    }

    /// A body of `parts` at home; their places in it are set.
    fn body(&mut self, parts: Vec<usize>) -> Body {
        let area: f32 = parts.iter().map(|&i| self.parts[i].area).sum();
        let home: V3 = std::array::from_fn(|k| {
            let sum = parts.iter().map(|&i| &self.parts[i]);
            sum.map(|p| p.home[k] * p.area).sum::<f32>() / area
        });
        let mut pts: Vec<V2> = Vec::new();
        for &i in &parts {
            let p = &mut self.parts[i];
            p.off = add(p.home, home, -1.0);
            pts.extend(
                p.rim
                    .iter()
                    .map(|(q, _)| [q[0] + p.off[0], q[1] + p.off[1]]),
            );
        }
        let n = pts.len() as f32;
        let xx = pts.iter().map(|p| p[0] * p[0]).sum::<f32>() / n;
        let yy = pts.iter().map(|p| p[1] * p[1]).sum::<f32>() / n;
        // The farthest points in sixteen directions are enough for the contacts.
        let mut far: Vec<V2> = Vec::new();
        for i in 0..16 {
            let d = dir(i as f32 / 16.0 * TAU);
            let reach = |p: &V2| p[0] * d[0] + p[1] * d[1];
            if let Some(p) = pts.iter().max_by(|a, b| reach(a).total_cmp(&reach(b)))
                && !far.contains(p)
            {
                far.push(*p);
            }
        }
        let plate = THICK * THICK / 12.0;
        Body {
            parts,
            home,
            area,
            pts: far,
            inertia: [
                1.0 / (0.55 * yy + plate),
                1.0 / (0.55 * xx + plate),
                1.0 / (0.55 * (xx + yy) + plate),
            ],
            pos: home,
            q: NO_TURN,
            v: [0.0; 3],
            w: [0.0; 3],
            loose: 0.0,
            state: State::Held,
            dist: 0.0,
            at: 0.0,
            lean: NO_TURN,
            dent: 0.0,
            landed: None,
            lie: Lie::default(),
        }
    }

    /// Height of the floor.
    fn floor(&self) -> f32 {
        -self.size[1] / 2.0
    }

    fn cell(&self, x: f32, z: f32) -> Option<usize> {
        let i = ((x + side(self.size[0])) / CELL).floor();
        let k = ((z - WALL) / CELL).floor();
        let inside = i >= 0.0 && k >= 0.0 && i < self.cells_x as f32 && k < CELLS_Z as f32;
        inside.then(|| i as usize + k as usize * self.cells_x)
    }

    fn ground(&self, x: f32, z: f32) -> f32 {
        self.floor() + self.cell(x, z).map_or(0.0, |c| self.heap[c])
    }

    /// Esc: the pieces fly home, those at the frame first.
    pub(crate) fn repair(&mut self) {
        if self.back.is_some() {
            return;
        }
        self.pose();
        self.back = Some(0.0);
        let hit = self.hit;
        let dist = |p: &Part| (p.centre[0] - hit[0]).hypot(p.centre[1] - hit[1]);
        let far = self.parts.iter().map(dist).fold(1.0, f32::max);
        let rng = &mut self.rng;
        self.flights = self
            .parts
            .iter()
            .map(|p| Flight {
                pos: p.pos,
                q: p.q,
                loose: p.loose,
                at: 0.1 + 0.95 * (1.0 - dist(p) / far) + 0.25 * rng.next(),
                arc: 60.0 + 190.0 * rng.next(),
            })
            .collect();
    }

    /// The pieces are on their way home.
    pub(crate) fn repairing(&self) -> bool {
        self.back.is_some()
    }

    /// The window is whole again.
    pub(crate) fn done(&self) -> bool {
        self.healing > HEAL
    }

    /// Something still moves.
    pub(crate) fn moving(&self) -> bool {
        self.repairing()
            || self.t < HELP_AT + 1.2
            || self.bodies.iter().any(|b| b.state != State::Still)
            || self.dust.iter().any(|d| !d.still)
    }

    /// How far the help has faded in (0..1).
    pub(crate) fn help(&self) -> f32 {
        if self.repairing() {
            return 0.0;
        }
        (self.t - HELP_AT).clamp(0.0, 1.0)
    }

    /// Moves on by `dt` seconds.
    pub(crate) fn step(&mut self, dt: f32) {
        self.rest += dt.clamp(0.0, MAX_DT);
        while self.rest >= STEP {
            self.rest -= STEP;
            self.t += STEP;
            if self.back.is_some() {
                self.homeward(STEP);
            } else {
                self.tick(STEP);
            }
        }
        self.pose();
    }

    fn tick(&mut self, dt: f32) {
        let mut broken = Vec::new();
        for i in 0..self.bodies.len() {
            match self.bodies[i].state {
                State::Held if self.t >= self.bodies[i].at => self.release(i),
                State::Held => self.hang(i),
                State::Free => {
                    if let Some(at) = self.fly(i, dt) {
                        broken.push((i, at));
                    }
                }
                State::Lying => self.lie_down(i, dt),
                State::Still => {}
            }
        }
        // From the last one: the places of the others stay.
        for (i, at) in broken.into_iter().rev() {
            self.shatter(i, at);
        }
        self.step_dust(dt);
    }

    /// A cracked piece in the frame: pressed in and tilted by the hit, it sags before it goes.
    fn hang(&mut self, i: usize) {
        let t = self.t;
        let b = &mut self.bodies[i];
        let u = smooth((t - b.dist / CRACK_SPEED) / 0.09);
        let sag = 1.0 + 3.0 * smooth(1.0 - (b.at - t) / 0.45);
        b.q = nlerp(NO_TURN, b.lean, u * sag);
        b.pos = add(
            b.home,
            [0.0, 0.0, 1.0],
            b.dent * u * (1.0 + 0.25 * t.min(1.0)),
        );
    }

    /// The frame lets go of a piece.
    fn release(&mut self, i: usize) {
        let r = &mut self.rng;
        let b = &mut self.bodies[i];
        let near = (-b.dist / 170.0).exp();
        let dx = b.home[0] + self.size[0] / 2.0 - self.hit[0];
        let dy = self.size[1] / 2.0 - b.home[1] - self.hit[1];
        let l = dx.hypot(dy).max(1.0);
        // Most fall into the room, some towards the viewer.
        let front = r.next() < 0.24;
        b.state = State::Free;
        b.v = [
            dx / l * (30.0 + 170.0 * near) + 50.0 * r.mid(),
            -dy / l * (20.0 + 120.0 * near) + 30.0 * r.mid(),
            if front {
                60.0 + 330.0 * r.next()
            } else {
                -(50.0 + 170.0 * r.next() + 420.0 * near * r.next())
            },
        ];
        // It tips over the edge that held it last; small ones spin faster.
        let s = (60.0 / b.area.sqrt()).clamp(0.35, 3.0);
        let over = if front { 1.0 } else { -1.0 };
        b.w = [
            (over * (0.5 + 1.5 * r.next()) + r.mid() * 2.0) * s,
            r.mid() * 2.6 * s,
            r.mid() * 1.5 * s,
        ];
        let (home, v, n) = (b.home, b.v, 2 + (b.area / 900.0) as usize);
        let pts = b.pts.clone();
        for _ in 0..n {
            let p = pts[self.rng.pick(pts.len())];
            let u = self.rng.next().sqrt();
            self.speck([home[0] + p[0] * u, home[1] + p[1] * u, 0.0], v, 60.0);
        }
    }

    fn speck(&mut self, p: V3, v: V3, spread: f32) {
        if self.dust.len() >= DUST_MAX {
            return;
        }
        let r = &mut self.rng;
        self.dust.push(Splinter {
            p,
            v: v.map(|x| x * 0.7 + r.mid() * 2.0 * spread),
            turn: std::array::from_fn(|_| r.next() * 6.0),
            spin: std::array::from_fn(|_| r.mid() * 24.0),
            size: 1.0 + 3.6 * r.next().powi(3),
            still: false,
        });
    }

    /// One step of a piece in the air. Returns where it hit the floor so hard that it breaks.
    fn fly(&mut self, i: usize, dt: f32) -> Option<V3> {
        let mut b = std::mem::replace(&mut self.bodies[i], NOWHERE);
        b.loose = (b.loose + dt * 4.0).min(1.0);
        b.v[1] -= GRAVITY * dt;
        b.v = b.v.map(|x| x * (-0.12 * dt).exp());
        b.pos = add(b.pos, b.v, dt);
        b.q = qnorm(qmul(around(b.w, len(b.w) * dt), b.q));
        if b.pos[2] > 700.0 || b.pos[1] < self.floor() - 900.0 {
            // Past the viewer.
            b.state = State::Still;
            self.bodies[i] = b;
            return None;
        }
        let touch = self.contacts(&mut b);
        let breaks = touch.hard > BREAK_AT && b.parts.len() > 1;
        if !breaks && let Some(at) = touch.at {
            if touch.hard > 200.0 {
                for _ in 0..4 {
                    self.speck(at, [0.0, 90.0, 0.0], 130.0);
                }
            }
            let since = self.t - *b.landed.get_or_insert(self.t);
            // One that only slides or rocks any more leaves the free flight and lies down.
            if touch.hard < CALM || since > 0.45 {
                self.settle(&mut b);
            }
        }
        self.bodies[i] = b;
        touch.at.filter(|_| breaks)
    }

    /// The floor, the wall and the sides push a piece back.
    fn contacts(&mut self, b: &mut Body) -> Touch {
        let side = side(self.size[0]);
        let reach = b.area.sqrt() * 3.0 + 40.0;
        let mut out = Touch::default();
        let near = b.pos[1] < self.floor() + reach + 60.0
            || b.pos[2] < WALL + reach
            || b.pos[0].abs() > side - reach;
        if !near {
            return out;
        }
        let (mut sink, mut wall, mut out_of) = (0.0_f32, 0.0_f32, 0.0_f32);
        for k in 0..b.pts.len() {
            for z in [0.0, -THICK] {
                let r = turn(b.q, [b.pts[k][0], b.pts[k][1], z]);
                let p = add(b.pos, r, 1.0);
                let ground = self.ground(p[0], p[2]);
                if p[1] < ground {
                    let h = b.push(r, [0.0, 1.0, 0.0], 0.16, 0.5);
                    if h > out.hard {
                        out.hard = h;
                        out.at = Some([p[0], ground, p[2]]);
                    }
                    sink = sink.max(ground - p[1]);
                }
                if p[2] < WALL {
                    b.push(r, [0.0, 0.0, 1.0], 0.2, 0.2);
                    wall = wall.max(WALL - p[2]);
                }
                if p[0].abs() > side {
                    b.push(r, [-p[0].signum(), 0.0, 0.0], 0.2, 0.2);
                    out_of = out_of.max(p[0].abs() - side);
                }
            }
        }
        b.pos[1] += sink * 0.5;
        b.pos[2] += wall;
        b.pos[0] -= out_of * b.pos[0].signum();
        out
    }

    /// From here on a piece tips over the edge it stands on until its face is on the heap, and slides
    /// out. Its height follows from its lowest corner, so it cannot tremble (FR-BG-3).
    fn settle(&mut self, b: &mut Body) {
        let n = turn(b.q, [0.0, 0.0, 1.0]);
        let up = if n[1] < 0.0 { -1.0 } else { 1.0 };
        let axis = cross(n, [0.0, up, 0.0]);
        let v = b.v[0].hypot(b.v[2]);
        // Where it will come to a stop.
        let far = v / (2.0 * SLIDE);
        let mut cells: Vec<usize> = Vec::new();
        for p in &b.pts {
            for u in [0.0, 0.35, 0.7, 1.0] {
                let r = turn(b.q, [p[0] * u, p[1] * u, 0.0]);
                let x = b.pos[0] + b.v[0] * far + r[0];
                cells.extend(self.cell(x, b.pos[2] + b.v[2] * far + r[2]));
            }
        }
        cells.sort_unstable();
        cells.dedup();
        let mut under: Vec<f32> = cells.iter().map(|&c| self.heap[c]).collect();
        under.sort_by(f32::total_cmp);
        let heap = under
            .get(((under.len().max(1) - 1) as f32 * 0.8) as usize)
            .copied()
            .unwrap_or(0.0);
        let low = b.pos[1] + b.lowest();
        let floor = self.floor();
        let r = &mut self.rng;
        // Never above where it is now: it would jump up.
        let base = (floor + heap + 0.3 + 0.5 * r.next())
            .min(low + 2.5)
            .max(floor + 0.3);
        for c in cells {
            self.heap[c] = (base - floor + THICK).min(HEAP_MAX);
        }
        b.lie = Lie {
            up,
            tip: (dot(b.w, axis) / len(axis).max(1e-6)).clamp(-1.5, 9.0),
            yaw: b.w[1].clamp(-5.0, 5.0),
            tilt: 0.055 * r.next() * (45.0 / b.area.sqrt()).min(1.0),
            base,
            off: low - base,
            rocked: false,
            down: false,
        };
        b.state = State::Lying;
    }

    fn lie_down(&mut self, i: usize, dt: f32) {
        let side = side(self.size[0]);
        let b = &mut self.bodies[i];
        let l = &mut b.lie;
        b.loose = (b.loose + dt * 4.0).min(1.0);
        let n = turn(b.q, [0.0, 0.0, 1.0]);
        let axis = cross(n, [0.0, l.up, 0.0]);
        let angle = (n[1] * l.up).clamp(-1.0, 1.0).acos();
        let size = (b.area.sqrt() * 0.5).max(8.0);
        let mut by = 0.0;
        if !l.down {
            l.tip += 1.1 * GRAVITY / size * angle.cos().max(0.3) * dt;
            by = l.tip * dt;
            if angle - by <= l.tilt {
                by = (angle - l.tilt).max(0.0);
                l.down = l.rocked || l.tip < 3.0;
                l.tip *= if l.down { 0.0 } else { -0.16 };
                l.rocked = true;
            }
        }
        b.q = qnorm(qmul(around(axis, by), b.q));
        b.q = qnorm(qmul(around([0.0, 1.0, 0.0], l.yaw * dt), b.q));
        l.yaw *= (-6.0 * dt).exp();
        let v = b.v[0].hypot(b.v[2]);
        let k = if v > SLIDE * dt {
            1.0 - SLIDE * dt / v
        } else {
            0.0
        };
        b.v = [b.v[0] * k, 0.0, b.v[2] * k];
        b.pos = add(b.pos, b.v, dt);
        l.off *= (-16.0 * dt).exp();
        let (height, ends) = (l.base + l.off, l.down && k == 0.0 && l.yaw.abs() < 0.02);
        let ends = ends && l.off.abs() < 0.03;
        b.pos[1] = height - b.lowest();
        let (mut x, mut z) = (0.0_f32, 0.0_f32);
        for p in &b.pts {
            let r = turn(b.q, [p[0], p[1], 0.0]);
            x = x.max(r[0].abs());
            z = z.max(-r[2]);
        }
        let room = (side - x).max(0.0);
        b.pos[0] = b.pos[0].clamp(-room, room);
        b.pos[2] = b.pos[2].max(WALL + z);
        if ends {
            b.state = State::Still;
        }
    }

    /// A piece breaks into its parts on the floor.
    fn shatter(&mut self, i: usize, at: V3) {
        let old = self.bodies.swap_remove(i);
        for &k in &old.parts {
            let r = turn(old.q, self.parts[k].off);
            let mut b = self.body(vec![k]);
            self.parts[k].whole = false;
            let rng = &mut self.rng;
            b.pos = add(old.pos, r, 1.0);
            b.q = old.q;
            b.v = add(old.v, cross(old.w, r), 1.0).map(|x| x + rng.mid() * 110.0);
            b.v[1] += 40.0 * rng.next();
            b.w = old.w.map(|x| x + rng.mid() * 5.0);
            (b.state, b.loose, b.dist) = (State::Free, old.loose, old.dist);
            self.bodies.push(b);
        }
        for _ in 0..8 + (old.area / 500.0) as usize {
            self.speck(at, [0.0, 110.0, 0.0], 190.0);
        }
    }

    fn step_dust(&mut self, dt: f32) {
        for i in 0..self.dust.len() {
            let mut d = self.dust[i];
            if d.still {
                continue;
            }
            d.v[1] -= GRAVITY * dt;
            d.p = add(d.p, d.v, dt);
            d.turn = add(d.turn, d.spin, dt);
            if d.p[2] < WALL + 1.0 {
                d.p[2] = WALL + 1.0;
                d.v[2] *= -0.3;
            }
            let ground = self.ground(d.p[0], d.p[2]) + 1.0;
            if d.p[1] < ground {
                d.p[1] = ground;
                if d.v[1] > -90.0 {
                    d.still = true;
                    (d.turn[0], d.turn[1]) = (PI / 2.0, 0.0);
                }
                d.v = [d.v[0] * 0.6, -d.v[1] * 0.3, d.v[2] * 0.6];
                d.spin = d.spin.map(|x| x * 0.6);
            }
            self.dust[i] = d;
        }
    }

    fn homeward(&mut self, dt: f32) {
        let Some(back) = &mut self.back else {
            return;
        };
        *back += dt;
        let t = *back;
        let mut home = true;
        for (p, f) in self.parts.iter_mut().zip(&self.flights) {
            let u = ((t - f.at) / FLY).clamp(0.0, 1.0);
            home &= u >= 1.0;
            let e = smooth(u);
            p.pos = std::array::from_fn(|i| lerp(f.pos[i], p.home[i], e));
            p.pos[2] += f.arc * (PI * e).sin() * f.loose;
            p.q = nlerp(f.q, NO_TURN, smooth(u * 1.1));
            p.loose = f.loose * (1.0 - smooth(u * 1.5 - 0.5));
        }
        for d in &mut self.dust {
            d.size *= (-5.0 * dt).exp();
        }
        if home {
            self.healing += dt;
            self.dust.clear();
        }
    }

    /// The parts follow their bodies.
    fn pose(&mut self) {
        if self.back.is_some() {
            return;
        }
        for b in &self.bodies {
            for &k in &b.parts {
                let p = &mut self.parts[k];
                p.pos = add(b.pos, turn(b.q, p.off), 1.0);
                p.q = b.q;
                p.loose = b.loose;
            }
        }
    }

    /// The sheet's size in the room.
    pub(crate) fn size(&self) -> V2 {
        self.size
    }

    /// The hit on the page.
    pub(crate) fn hit(&self) -> V2 {
        self.hit
    }

    /// How far from the hit the cracks show.
    pub(crate) fn front(&self) -> f32 {
        if self.healing > 0.0 {
            1500.0 * (1.0 - smooth(self.healing / 0.5)) - 60.0
        } else {
            self.t * CRACK_SPEED
        }
    }

    /// The blow shakes the view for a moment.
    pub(crate) fn shake(&self) -> V2 {
        let s = if self.repairing() {
            0.0
        } else {
            5.0 * (-self.t * 11.0).exp()
        };
        [s * (self.t * 95.0).sin(), s * (self.t * 81.0).cos()]
    }

    /// Where every part is.
    pub(crate) fn poses(&self) -> Vec<Pose> {
        let pose = |p: &Part| -> [f32; POSE_WORDS] {
            [
                p.pos[0],
                p.pos[1],
                p.pos[2],
                p.loose,
                p.q[0],
                p.q[1],
                p.q[2],
                p.q[3],
                p.centre[0],
                p.centre[1],
                f32::from(u8::from(p.whole)),
                p.seed,
            ]
        };
        self.parts.iter().map(pose).collect()
    }

    /// The splinters.
    pub(crate) fn dust(&self) -> Vec<Dust> {
        let word = |d: &Splinter| -> [f32; DUST_WORDS] {
            [
                d.p[0], d.p[1], d.p[2], d.size, d.turn[0], d.turn[1], d.turn[2],
            ]
        };
        self.dust.iter().map(word).collect()
    }

    /// The solid shape of every part, around its middle.
    pub(crate) fn mesh(&self) -> Mesh {
        let mut mesh = Mesh::default();
        for p in &self.parts {
            mesh.piece(&p.rim);
        }
        mesh
    }
}

/// What a piece touched in a step.
#[derive(Debug, Default)]
struct Touch {
    /// Speed of the hardest landing, and where.
    hard: f32,
    at: Option<V3>,
}

/// Stands in for a body that is being moved.
const NOWHERE: Body = Body {
    parts: Vec::new(),
    home: [0.0; 3],
    area: 1.0,
    pts: Vec::new(),
    inertia: [0.0; 3],
    pos: [0.0; 3],
    q: NO_TURN,
    v: [0.0; 3],
    w: [0.0; 3],
    loose: 0.0,
    state: State::Still,
    dist: 0.0,
    at: 0.0,
    lean: NO_TURN,
    dent: 0.0,
    landed: None,
    lie: Lie {
        up: 1.0,
        tip: 0.0,
        yaw: 0.0,
        tilt: 0.0,
        base: 0.0,
        off: 0.0,
        rocked: false,
        down: false,
    },
};

impl Body {
    /// Height of its lowest corner over its middle.
    fn lowest(&self) -> f32 {
        let y = |p: &V2, z: f32| turn(self.q, [p[0], p[1], z])[1];
        self.pts
            .iter()
            .map(|p| y(p, 0.0).min(y(p, -THICK)))
            .fold(f32::MAX, f32::min)
    }

    /// How an angular impulse turns it (per mass).
    fn spin(&self, t: V3) -> V3 {
        let l = turn_back(self.q, t);
        turn(self.q, std::array::from_fn(|i| l[i] * self.inertia[i]))
    }

    fn kick(&mut self, r: V3, d: V3, j: f32) {
        self.v = add(self.v, d, j);
        self.w = add(self.w, self.spin(cross(r, d)), j);
    }

    /// Something with the normal `n` stops the corner `r` (from the middle), with the bounce `e` and
    /// the friction `mu`. Returns the speed of the hit.
    fn push(&mut self, r: V3, n: V3, e: f32, mu: f32) -> f32 {
        let v = add(self.v, cross(self.w, r), 1.0);
        let into = dot(v, n);
        if into >= 0.0 {
            return 0.0;
        }
        let ease = |b: &Self, d: V3| 1.0 + dot(cross(b.spin(cross(r, d)), r), d);
        let e = if into < -70.0 { e } else { 0.0 };
        let j = -(1.0 + e) * into / ease(self, n);
        self.kick(r, n, j);
        let along = add(v, n, -into);
        let l = len(along);
        if l > 1.0 {
            let d = along.map(|x| -x / l);
            let most = l / ease(self, d);
            self.kick(r, d, (mu * j).min(most));
        }
        -into
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const SIZE: V2 = [928.0, 626.0];
    const HIT: V2 = [626.0, 58.0];

    fn run(p: &mut Pane, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            p.step(1.0 / 60.0);
        }
    }

    #[test]
    fn the_pieces_cover_the_window() {
        for size in [SIZE, [1800.0, 1100.0], [300.0, 900.0], [2400.0, 500.0]] {
            for hit in [HIT, [0.0, 0.0], [size[0], size[1]]] {
                let p = Pane::new(size, hit, 5);
                let all: f32 = p.parts.iter().map(|k| k.area).sum();
                assert!((all / DESIGN - 1.0).abs() < 2e-3, "{size:?} {all}");
                assert!((90..500).contains(&p.parts.len()), "{}", p.parts.len());
            }
        }
    }

    #[test]
    fn everything_falls_and_comes_to_rest() {
        for seed in 1..9 {
            let mut p = Pane::new(SIZE, HIT, seed);
            run(&mut p, 1.0);
            assert!(p.moving());
            run(&mut p, 5.0);
            assert!(!p.moving(), "seed {seed}");
            // On the floor or past the viewer, none in the frame.
            for b in &p.bodies {
                assert!(b.pos[1] < p.floor() + 80.0, "seed {seed}: {:?}", b.pos);
                assert!(b.pos.iter().chain(&b.q).all(|x| x.is_finite()));
            }
            let before = p.poses();
            run(&mut p, 1.0);
            assert_eq!(before, p.poses(), "at rest nothing moves");
        }
    }

    /// The pieces of the first mock-up trembled on the floor. A piece that lies down turns over
    /// once, rocks back once and stops.
    #[test]
    fn a_piece_on_the_floor_does_not_tremble() {
        for seed in 1..5 {
            let mut p = Pane::new(SIZE, HIT, seed);
            // Per piece (its first part): the last angle, the last direction, the turns.
            let mut seen: HashMap<usize, (f32, f32, u32)> = HashMap::new();
            for _ in 0..360 {
                p.step(1.0 / 60.0);
                for b in p.bodies.iter().filter(|b| b.state == State::Lying) {
                    let up = turn(b.q, [0.0, 0.0, 1.0])[1] * b.lie.up;
                    let a = up.clamp(-1.0, 1.0).acos();
                    let s = seen.entry(b.parts[0]).or_insert((a, 0.0, 0));
                    let d = a - s.0;
                    if d.abs() > 2e-3 {
                        if d * s.1 < 0.0 {
                            s.2 += 1;
                        }
                        s.1 = d;
                    }
                    s.0 = a;
                }
            }
            assert!(seen.len() > 100);
            let worst = seen.values().map(|s| s.2).max();
            assert!(worst <= Some(3), "seed {seed}: {worst:?}");
        }
    }

    #[test]
    fn repair_brings_every_piece_back() {
        for after in [0.1, 0.8, 5.0] {
            let mut p = Pane::new(SIZE, HIT, 3);
            run(&mut p, after);
            p.repair();
            assert!(p.repairing() && p.moving() && !p.done());
            run(&mut p, 3.0);
            assert!(p.done(), "after {after}");
            for k in &p.parts {
                assert!(len(add(k.pos, k.home, -1.0)) < 1e-3 && k.loose < 1e-6);
                assert!((k.q[3].abs() - 1.0).abs() < 1e-5);
            }
            assert!(p.front() < 0.0, "no crack is left");
        }
    }

    #[test]
    fn a_break_is_the_same_for_a_seed_and_differs_between_seeds() {
        let at = |seed| {
            let mut p = Pane::new(SIZE, HIT, seed);
            run(&mut p, 1.5);
            p.poses()
        };
        assert_eq!(at(7), at(7));
        assert_ne!(at(7), at(8));
    }

    #[test]
    fn a_long_pause_does_not_drop_everything_at_once() {
        let mut p = Pane::new(SIZE, HIT, 1);
        p.step(30.0);
        assert!(p.t <= MAX_DT + STEP);
    }

    /// One frame's motion, over a whole break and its repair.
    #[test]
    #[ignore = "release measurement: cargo test --release -p inkterm-app --lib -- --ignored --nocapture glass::tests::cost"]
    fn cost() {
        let cut = std::time::Instant::now();
        let mut p = Pane::new(SIZE, HIT, 1);
        let mesh = p.mesh();
        let cut = cut.elapsed().as_secs_f64() * 1e3;
        let mut ms = Vec::new();
        for n in 0..500 {
            let t = std::time::Instant::now();
            if n == 300 {
                p.repair();
            }
            p.step(1.0 / 60.0);
            std::hint::black_box((p.poses(), p.dust()));
            ms.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let mean = ms.iter().sum::<f64>() / ms.len() as f64;
        let worst = ms.iter().copied().fold(0.0, f64::max);
        eprintln!(
            "glass: {} parts, {} vertices, cut {cut:.2} ms; a frame {mean:.3} ms, worst {worst:.3} ms",
            p.parts.len(),
            mesh.vertices()
        );
        assert!(worst < 4.0, "{worst:.3} ms");
    }

    /// The shapes: a front, a back and the edges, all of them triangles.
    #[test]
    fn the_mesh_has_every_part() {
        let p = Pane::new(SIZE, HIT, 1);
        let rim: usize = p.parts.iter().map(|k| k.rim.len()).sum();
        assert_eq!(p.mesh().vertices(), rim * 12);
        assert_eq!(p.poses().len(), p.parts.len());
    }
}
