//! Drawing and motion kit of the visitors (FR-VIS-5): the helpers of the approved mock-up, so a
//! figure reads the same in both. Units are points, y down; the floor is y = 0 and x = 0 is the
//! right edge of the sheet.

use crate::wanderer::{Mat, Paint, Seg, Shape};
use std::f64::consts::{PI, TAU};

/// A point.
pub(super) type P2 = [f64; 2];

pub(super) const INK: u32 = 0x0017_120f;
pub(super) const SKIN: u32 = 0x00ee_c4a0;
pub(super) const WHITE: u32 = 0x00ff_ffff;

// ---- motion ------------------------------------------------------------------------------------

pub(super) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Between two points.
pub(super) fn mix(a: P2, b: P2, q: f64) -> P2 {
    [lerp(a[0], b[0], q), lerp(a[1], b[1], q)]
}

pub(super) fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The share of the way from `a` to `b` at `t`, `0..=1`.
pub(super) fn prog(t: f64, a: f64, b: f64) -> f64 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

pub(super) fn ease(t: f64, a: f64, b: f64) -> f64 {
    smooth(prog(t, a, b))
}

/// Up and down again between `a` and `b`.
pub(super) fn bump(t: f64, a: f64, b: f64) -> f64 {
    (PI * prog(t, a, b)).sin()
}

pub(super) fn frac(x: f64) -> f64 {
    x - x.floor()
}

/// A fixed "random" number in `0..1` for the index `i`.
pub(super) fn hash(i: f64) -> f64 {
    frac((i * 127.1 + 11.7).sin() * 43758.5453)
}

/// Keyframes `(time, value)` with a smooth step between neighbours.
pub(super) fn key(t: f64, ks: &[(f64, f64)]) -> f64 {
    if t <= ks[0].0 {
        return ks[0].1;
    }
    for w in ks.windows(2) {
        if t < w[1].0 {
            return lerp(w[0].1, w[1].1, ease(t, w[0].0, w[1].0));
        }
    }
    ks[ks.len() - 1].1
}

/// Knee or elbow of a limb from `a` to `b` with the bone lengths `l1` and `l2`; `bend` is 1 or -1.
pub(super) fn joint(a: P2, b: P2, l1: f64, l2: f64, bend: f64) -> P2 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let d = dx.hypot(dy).max(1e-6);
    let m = d.min(l1 + l2 - 0.01);
    let c = ((l1 * l1 + m * m - l2 * l2) / (2.0 * l1 * m)).clamp(-1.0, 1.0);
    let (h, k) = (l1 * (1.0 - c * c).sqrt(), l1 * c);
    let (dx, dy) = (dx / d, dy / d);
    [a[0] + dx * k - dy * h * bend, a[1] + dy * k + dx * h * bend]
}

/// A foot of a walk with the stride `s`: x offset and lift; `u` is the distance over the stride.
pub(super) fn step(u: f64, s: f64, lift: f64) -> P2 {
    const DUTY: f64 = 0.6;
    let (f, a) = (frac(u), DUTY * s / 2.0);
    if f < DUTY {
        return [a - s * f, 0.0];
    }
    let g = (f - DUTY) / (1.0 - DUTY);
    [lerp(-a, a, smooth(g)), -lift * (PI * g).sin()]
}

/// A flat figure turns like a card around the time `at`: -1 to 1 through a thin edge.
pub(super) fn turn(t: f64, at: f64, w: f64) -> f64 {
    let q = lerp(-1.0, 1.0, ease(t, at - w / 2.0, at + w / 2.0));
    if q.abs() >= 0.12 {
        q
    } else if q < 0.0 {
        -0.12
    } else {
        0.12
    }
}

/// `n` equal hops between `a` and `b`: share of the way, height and squash, each `0..=1`.
pub(super) fn hops(t: f64, a: f64, b: f64, n: f64) -> [f64; 3] {
    let u = prog(t, a, b) * n;
    if u <= 0.0 || u >= n {
        return [if u <= 0.0 { 0.0 } else { 1.0 }, 0.0, 0.0];
    }
    let f = frac(u);
    let g = prog(f, 0.18, 0.9);
    let squash = if f < 0.18 {
        bump(f, 0.0, 0.18)
    } else if f > 0.9 {
        0.5 * bump(f, 0.9, 1.0)
    } else {
        0.0
    };
    [(u.floor() + g) / n, (PI * g).sin(), squash]
}

// ---- paths -------------------------------------------------------------------------------------

/// A path under construction.
#[derive(Debug, Clone, Default)]
pub(super) struct Path {
    segs: Vec<Seg>,
    at: P2,
}

/// Starts a path at `(x, y)`.
pub(super) fn mv(x: f64, y: f64) -> Path {
    Path::default().m(x, y)
}

impl Path {
    fn push(mut self, s: Seg, at: P2) -> Self {
        self.segs.push(s);
        self.at = at;
        self
    }
    pub fn m(self, x: f64, y: f64) -> Self {
        self.push(Seg::Move([x, y]), [x, y])
    }
    pub fn l(self, x: f64, y: f64) -> Self {
        self.push(Seg::Line([x, y]), [x, y])
    }
    pub fn h(self, x: f64) -> Self {
        let y = self.at[1];
        self.l(x, y)
    }
    pub fn v(self, y: f64) -> Self {
        let x = self.at[0];
        self.l(x, y)
    }
    pub fn q(self, cx: f64, cy: f64, x: f64, y: f64) -> Self {
        self.push(Seg::Quad([cx, cy], [x, y]), [x, y])
    }
    pub fn c(self, a: P2, b: P2, e: P2) -> Self {
        self.push(Seg::Cubic(a, b, e), e)
    }
    pub fn z(self) -> Self {
        let at = self.at;
        self.push(Seg::Close, at)
    }
    /// The subpaths of `o` after its own.
    pub fn and(mut self, o: Self) -> Self {
        self.segs.extend(o.segs);
        self.at = o.at;
        self
    }
}

/// A path in SVG notation with the absolute commands `M L H V Q C Z` (the constant outlines).
pub(super) fn svg(d: &str) -> Path {
    let mut p = Path::default();
    let mut rest = d;
    while let Some(cmd) = rest.chars().next() {
        rest = &rest[cmd.len_utf8()..];
        let end = rest
            .find(|c: char| c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        let (args, tail) = rest.split_at(end);
        rest = tail;
        let mut n = args
            .split_ascii_whitespace()
            .map(|v| v.parse().unwrap_or(0.0));
        let mut next = || n.next().unwrap_or(0.0);
        p = match cmd {
            'M' => p.m(next(), next()),
            'L' => p.l(next(), next()),
            'H' => p.h(next()),
            'V' => p.v(next()),
            'Q' => p.q(next(), next(), next(), next()),
            'C' => p.c([next(), next()], [next(), next()], [next(), next()]),
            _ => p.z(),
        };
    }
    p
}

/// An open run of straight lines.
pub(super) fn pl(pts: &[P2]) -> Path {
    let mut p = Path::default();
    for (i, q) in pts.iter().enumerate() {
        p = if i == 0 {
            p.m(q[0], q[1])
        } else {
            p.l(q[0], q[1])
        };
    }
    p
}

/// A polygon.
pub(super) fn pg(pts: &[P2]) -> Path {
    pl(pts).z()
}

/// An ellipse.
pub(super) fn el(x: f64, y: f64, a: f64, b: f64) -> Path {
    let arc = Seg::Arc {
        c: [x, y],
        r: [a, b],
        a0: 0.0,
        a1: TAU,
    };
    Path::default().push(arc, [x + a, y]).z()
}

/// A circle.
pub(super) fn ci(x: f64, y: f64, r: f64) -> Path {
    el(x, y, r, r)
}

/// A rectangle with rounded corners.
pub(super) fn rr(x: f64, y: f64, w: f64, h: f64, r: f64) -> Path {
    let r = r.min(w / 2.0).min(h / 2.0);
    let arc = |p: Path, cx: f64, cy: f64, a0: f64, at: P2| {
        p.push(
            Seg::Arc {
                c: [cx, cy],
                r: [r, r],
                a0,
                a1: a0 + PI / 2.0,
            },
            at,
        )
    };
    let p = mv(x + r, y).h(x + w - r);
    let p = arc(p, x + w - r, y + r, -PI / 2.0, [x + w, y + r]).v(y + h - r);
    let p = arc(p, x + w - r, y + h - r, 0.0, [x + w - r, y + h]).h(x + r);
    let p = arc(p, x + r, y + h - r, PI / 2.0, [x, y + h - r]).v(y + r);
    arc(p, x + r, y + r, PI, [x + r, y]).z()
}

/// A point of the cubic `c` at `t`.
pub(super) fn cubic(c: &[P2; 4], t: f64) -> P2 {
    let u = 1.0 - t;
    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    [0, 1].map(|i| (0..4).map(|j| k[j] * c[j][i]).sum())
}

/// A band along the cubic `c` whose half width goes from `w0` to `w1`; `wob` pushes it sideways.
pub(super) fn band(c: &[P2; 4], w0: f64, w1: f64, wob: impl Fn(f64) -> f64) -> Path {
    const N: u32 = 22;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for i in 0..=N {
        let t = f64::from(i) / f64::from(N);
        let u = 1.0 - t;
        let [x, y] = cubic(c, t);
        let e = |k: usize| {
            3.0 * u * u * (c[1][k] - c[0][k])
                + 6.0 * u * t * (c[2][k] - c[1][k])
                + 3.0 * t * t * (c[3][k] - c[2][k])
        };
        let (dx, dy) = (e(0), e(1));
        let d = dx.hypot(dy).max(1e-9);
        let (dx, dy) = (dx / d, dy / d);
        let (w, s) = (lerp(w0, w1, t), wob(t));
        let (x, y) = (x - dy * s, y + dx * s);
        left.push([x - dy * w, y + dx * w]);
        right.push([x + dy * w, y - dx * w]);
    }
    left.extend(right.into_iter().rev());
    pg(&left)
}

// ---- the pen -----------------------------------------------------------------------------------

/// A shape of a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// What is drawn, in window points.
    pub shape: Shape,
    /// Not part of the figure's body (shadow, dust, letters, sparks): the weather passes it.
    pub loose: bool,
}

/// Collects the shapes of a frame in paint order under a stack of transforms.
pub(super) struct Pen {
    pub parts: Vec<Part>,
    /// The top edge of the sheet (negative: above the floor).
    pub sky: f64,
    /// What the hunter shoots at, in his coordinates ([`super::hunt`]).
    pub targets: Vec<P2>,
    m: Mat,
    a: f64,
    stack: Vec<(Mat, f64)>,
    loose: bool,
}

impl Pen {
    /// A pen under `base` (figure points to window points).
    pub fn new(base: Mat, sky: f64) -> Self {
        Self {
            parts: Vec::with_capacity(80),
            sky,
            targets: Vec::new(),
            m: base,
            a: 1.0,
            stack: Vec::new(),
            loose: false,
        }
    }

    /// What follows is (not) loose, see [`Part::loose`].
    pub fn loose(&mut self, on: bool) -> &mut Self {
        self.loose = on;
        self
    }
    pub fn save(&mut self) -> &mut Self {
        self.stack.push((self.m, self.a));
        self
    }
    pub fn restore(&mut self) -> &mut Self {
        if let Some((m, a)) = self.stack.pop() {
            (self.m, self.a) = (m, a);
        }
        self
    }
    pub fn at(&mut self, x: f64, y: f64) -> &mut Self {
        self.m = self.m.translate(x, y);
        self
    }
    pub fn rot(&mut self, deg: f64) -> &mut Self {
        self.m = self.m.rotate(deg);
        self
    }
    pub fn scale(&mut self, x: f64, y: f64) -> &mut Self {
        self.m = self.m.scale(x, y);
        self
    }
    /// The opacity of what follows, until `restore`.
    pub fn opacity(&mut self, a: f64) -> &mut Self {
        self.a = a;
        self
    }

    fn part(&mut self, path: Path, paint: Paint, c: u32, a: f64) -> &mut Self {
        let alpha = a * self.a;
        if alpha > 0.004 {
            let [_, r, g, b] = c.to_be_bytes();
            self.parts.push(Part {
                shape: Shape {
                    paint,
                    path: path.segs,
                    m: self.m,
                    rgb: [r, g, b],
                    alpha: alpha.min(1.0),
                },
                loose: self.loose,
            });
        }
        self
    }
    pub fn fill(&mut self, d: Path, c: u32) -> &mut Self {
        self.part(d, Paint::Fill, c, 1.0)
    }
    pub fn fill_a(&mut self, d: Path, c: u32, a: f64) -> &mut Self {
        self.part(d, Paint::Fill, c, a)
    }
    pub fn line(&mut self, d: Path, width: f64, c: u32) -> &mut Self {
        self.part(d, Paint::Stroke { width }, c, 1.0)
    }
    pub fn line_a(&mut self, d: Path, width: f64, c: u32, a: f64) -> &mut Self {
        self.part(d, Paint::Stroke { width }, c, a)
    }

    /// The shadow on the floor of something `r` wide and `h` above it.
    pub fn shadow(&mut self, x: f64, r: f64, h: f64) -> &mut Self {
        let k = 0.3 * (1.0 - h / 160.0).clamp(0.0, 1.0);
        let was = std::mem::replace(&mut self.loose, true);
        self.fill_a(el(x, 0.5, r * (1.0 - h / 500.0), 2.6), 0, k);
        self.loose = was;
        self
    }

    /// One typewriter letter with its middle at `at`, scaled by `s`.
    pub fn glyph(&mut self, g: char, at: P2, deg: f64, c: u32, a: f64, s: f64) -> &mut Self {
        self.save().at(at[0], at[1]).rot(deg).scale(s, s);
        self.line_a(svg(letter(g)), 1.9, c, a).restore()
    }

    /// A word in those letters with its middle at the origin.
    pub fn word(&mut self, s: &str, c: u32, k: f64, w: f64) -> &mut Self {
        let mid = (s.chars().count() as f64 - 1.0) / 2.0;
        for (i, g) in s.chars().enumerate() {
            let d = letter(g);
            if !d.is_empty() {
                self.save().scale(k, k).at((i as f64 - mid) * 13.0, 0.0);
                self.line(svg(d), w, c).restore();
            }
        }
        self
    }
}

/// The strokes of a typewriter letter in a box about 14 wide and 18 high around the origin; empty
/// for one the figures do not use.
#[rustfmt::skip]
pub(super) fn letter(g: char) -> &'static str {
    match g {
        'e' => "M-5 0.5H5Q5 -5 0 -5Q-5 -5 -5 0.5Q-5 6 0.5 6Q3.5 6 5 4",
        'r' => "M-5 -4.6H-2V6M-5 6H2M-2 -1Q0.5 -5 5 -4.6V-3",
        'o' => "M0 -5Q-5 -5 -5 0.5Q-5 6 0 6Q5 6 5 0.5Q5 -5 0 -5Z",
        'k' => "M-5 -9H-3V6M-5 6H-1M-3 1.5L4 -4.6M1.5 -4.6H5.5M-1 0L4 6M2 6H6",
        'n' => "M-6 -4.6H-3.4V6M-6 6H-1M-3.4 -1.6Q-1 -5 1 -5Q4 -5 4 -1.6V6M2 6H6.4",
        'w' => "M-7.4 -4.6H-3.6M3.6 -4.6H7.4M-5.4 -4.6L-3 6L0 -3L3 6L5.4 -4.6",
        'j' => "M-2 -4.6H2V5Q2 10 -3.6 9M2 -9V-8.8",
        'z' => "M-4 -4.6H4L-4 6H4",
        'm' => "M-7 -4.6H-5.4V6M-5.4 -2Q-4 -5 -2.4 -5Q0 -5 0 -2V6M0 -2Q1.4 -5 3 -5Q5.4 -5 5.4 -2V6",
        'f' => "M5 -8Q4 -9 2 -9Q-1 -9 -1 -6V6M-4.6 -4.6H4M-4 6H3",
        '0' => "M0 -9Q-5 -9 -5 -1.5Q-5 6 0 6Q5 6 5 -1.5Q5 -9 0 -9Z",
        '1' => "M-4 -6L0.5 -9V6M-4 6H5",
        '2' => "M-4.6 -5.6Q-4 -9 0 -9Q4.8 -9 4.8 -5Q4.8 -2 -4.8 6H5",
        '3' => "M-4.6 -7Q-3 -9 0 -9Q4.4 -9 4.4 -5.4Q4.4 -2 -1 -2Q5 -2 5 2Q5 6 0 6Q-3.6 6 -5 3.6",
        '4' => "M3 6V-9L-5 2H5.4",
        '5' => "M4.4 -9H-3.8L-4.4 -2.6Q-2 -4 0.4 -4Q5 -4 5 0.8Q5 6 0 6Q-3.4 6 -5 3.8",
        '6' => "M-4.6 1.6Q-4.6 -2.6 0 -2.6Q4.6 -2.6 4.6 1.6Q4.6 6 0 6Q-4.6 6 -4.6 1.6Q-4.8 -6 2 -9",
        '7' => "M-5 -9H5L-1 6",
        '8' => "M0 -2Q-4.4 -2.4 -4.4 -5.6Q-4.4 -9 0 -9Q4.4 -9 4.4 -5.6Q4.4 -2.4 0 -2Q-5 -1.6 -5 2Q-5 6 0 6Q5 6 5 2Q5 -1.6 0 -2Z",
        '9' => "M4.6 -4.6Q4.6 -0.4 0 -0.4Q-4.6 -0.4 -4.6 -4.6Q-4.6 -9 0 -9Q4.6 -9 4.6 -4.6Q4.8 3 -2 6",
        '%' => "M-5.4 -6Q-5.4 -9 -3.2 -9Q-1 -9 -1 -6Q-1 -3.4 -3.2 -3.4Q-5.4 -3.4 -5.4 -6ZM1 3Q1 0.4 3.2 0.4Q5.4 0.4 5.4 3Q5.4 6 3.2 6Q1 6 1 3ZM4 -9L-4 6",
        '/' => "M4.6 -10L-4.6 8",
        '-' => "M-4 0H4",
        ':' => "M0 -3.4V-3.2M0 4.6V4.8",
        ')' => "M-2 -10Q5 -1.5 -2 7",
        _ => "",
    }
}
