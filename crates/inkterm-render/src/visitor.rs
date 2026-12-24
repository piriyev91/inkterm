//! The visitors of the dark corner (FR-VIS-5, 7): eight figures beside Father Frost
//! ([`crate::wanderer`]). A frame is a pure function of its number and the sheet: a list of
//! shapes, handed to the GPU stroke layer as draws and to the weather as an outline. Nothing is
//! rasterised here.

mod figures;
pub mod hunt;
mod kit;

use crate::stroke::{self, Draw, FanBuilder};
use crate::wanderer::raster::{Outline, srgb_to_linear};
use crate::wanderer::{self, Anchor, FPS, Mat, Paint, Seg, Shape};
pub use kit::Part;
use kit::{P2, Pen};
use std::f64::consts::{PI, TAU};

/// Who can come into the dark corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Visitor {
    /// Father Frost, drawn by [`crate::wanderer`].
    FatherFrost,
    /// Sinks in, plants a flag, salutes, flies off.
    Astronaut,
    /// The sweeper robot that swallows an "error".
    Robot,
    /// The ninja who hunts a bug.
    Ninja,
    /// The rubber duck that scores you.
    Duck,
    /// The snail that carries a progress bar.
    Snail,
    /// The raccoon that "cracks" the glass.
    Raccoon,
    /// The imp with the crate "rm -rf".
    Imp,
    /// The hunter who shoots letters off the page ([`hunt`]).
    Hunter,
}

/// What is fixed about a drawn figure.
struct Spec {
    draw: fn(f64, &mut Pen),
    /// Length of the appearance (s).
    duration: f64,
    /// How far it gets from the sheet's right edge (pt).
    reach: f64,
    /// The largest frame (pt): the atlas region it is drawn into.
    region: [f64; 2],
    /// Sheets taller than this (pt) see its beginning / its end up in the air: it fades there.
    fades: [f64; 2],
}

/// The fade in the air of a tall sheet (s).
const AIR_FADE: f64 = 0.4;
/// Unlit area: its height and the end nearest to the edge of the sheet (pt), as Father Frost's.
const UNLIT: [f64; 2] = [126.0, 125.0];
/// How far the figures keep from the right edge of the sheet (pt): their drawings begin at an edge
/// that far inside, so the actor at the sheet's own edge stands beside them (FR-VIS-9).
pub const INSET: f64 = 70.0;
/// They come and go through a soft edge: whole up to the first distance from the right edge of the
/// sheet, gone at the second (pt). The actor's box begins at 58.
const SOFT: [f64; 2] = [92.0, 68.0];
/// What a frame may use below the floor line (pt): on the weather's snow it is above the edge.
const BELOW: f64 = 14.0;
/// Room around the shapes of a frame for their soft edge (px).
const EDGE_PX: f64 = 1.0;
/// Largest distance of a flattened curve from the true one (px).
const FLAT_PX: f64 = 0.12;

impl Visitor {
    /// Everybody.
    pub const ALL: [Self; 9] = [
        Self::FatherFrost,
        Self::Astronaut,
        Self::Robot,
        Self::Ninja,
        Self::Duck,
        Self::Snail,
        Self::Raccoon,
        Self::Imp,
        Self::Hunter,
    ];

    /// The key in `[visitors]`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::FatherFrost => "father_frost",
            Self::Astronaut => "astronaut",
            Self::Robot => "robot",
            Self::Ninja => "ninja",
            Self::Duck => "duck",
            Self::Snail => "snail",
            Self::Raccoon => "raccoon",
            Self::Imp => "imp",
            Self::Hunter => "hunter",
        }
    }

    fn spec(self) -> Option<&'static Spec> {
        const TALL: f64 = f64::INFINITY;
        const ASTRONAUT: Spec = Spec {
            draw: figures::astronaut,
            duration: 14.3,
            reach: 324.0,
            region: [180.0, 480.0],
            fades: [320.0, 440.0],
        };
        const ROBOT: Spec = Spec {
            draw: figures::robot,
            duration: 14.6,
            reach: 320.0,
            region: [250.0, 166.0],
            fades: [TALL; 2],
        };
        const NINJA: Spec = Spec {
            draw: figures::ninja,
            duration: 13.4,
            reach: 357.0,
            region: [178.0, 526.0],
            fades: [TALL; 2],
        };
        const DUCK: Spec = Spec {
            draw: figures::duck,
            duration: 13.7,
            reach: 274.0,
            region: [136.0, 152.0],
            fades: [TALL; 2],
        };
        const SNAIL: Spec = Spec {
            draw: figures::snail,
            duration: 13.2,
            reach: 310.0,
            region: [212.0, 130.0],
            fades: [TALL; 2],
        };
        const RACCOON: Spec = Spec {
            draw: figures::raccoon,
            duration: 14.6,
            reach: 358.0,
            region: [232.0, 174.0],
            fades: [TALL; 2],
        };
        const IMP: Spec = Spec {
            draw: figures::imp,
            duration: 14.2,
            reach: 338.0,
            region: [240.0, 142.0],
            fades: [TALL; 2],
        };
        const HUNTER: Spec = Spec {
            draw: figures::hunter,
            duration: 15.4,
            reach: 290.0,
            region: [384.0, 372.0],
            fades: [TALL; 2],
        };
        match self {
            Self::FatherFrost => None,
            Self::Astronaut => Some(&ASTRONAUT),
            Self::Robot => Some(&ROBOT),
            Self::Ninja => Some(&NINJA),
            Self::Duck => Some(&DUCK),
            Self::Snail => Some(&SNAIL),
            Self::Raccoon => Some(&RACCOON),
            Self::Imp => Some(&IMP),
            Self::Hunter => Some(&HUNTER),
        }
    }

    /// Length of the appearance (s).
    #[must_use]
    pub fn duration(self) -> f64 {
        self.spec().map_or(wanderer::DURATION, |s| s.duration)
    }

    /// The latest due frame at `elapsed` seconds since the start (as [`wanderer::frame_at`]).
    #[must_use]
    pub fn frame_at(self, elapsed: f64) -> Option<u32> {
        (0.0..self.duration())
            .contains(&elapsed)
            .then(|| (elapsed * FPS + 1e-9).floor() as u32)
    }

    /// The part of the sheet it needs unlit (`[x0, y0, x1, y1]`, pt) for the edges `right` and
    /// `bottom`.
    #[must_use]
    pub fn unlit_box(self, right: f64, bottom: f64) -> [f64; 4] {
        self.spec().map_or_else(
            || wanderer::standing_box(right, bottom),
            |s| [right - s.reach, bottom - UNLIT[0], right - UNLIT[1], bottom],
        )
    }

    /// The least width of a sheet it comes to (pt).
    #[must_use]
    pub fn min_pane_width(self) -> f64 {
        self.spec()
            .map_or(wanderer::MIN_PANE_WIDTH, |s| s.reach + 50.0)
    }

    /// The span (window pt) the weather keeps free from its start on: the whole stage of a
    /// figure, the place where Father Frost lands.
    #[must_use]
    pub fn stage(self, anchor: &Anchor) -> [f64; 2] {
        self.spec().map_or_else(
            || wanderer::landing_span(anchor),
            |s| [anchor.right - s.reach, anchor.right - SOFT[1]],
        )
    }

    /// The size of the atlas region its frames are drawn into at `scale` (px); `None` for Father
    /// Frost, who is uploaded as a bitmap.
    #[must_use]
    pub fn region_px(self, scale: f64) -> Option<[u32; 2]> {
        self.spec()
            .map(|s| s.region.map(|v| (v * scale).ceil().max(1.0) as u32))
    }

    /// Frame `n` on the sheet `anchor`; `None` for Father Frost and after the end.
    #[must_use]
    pub fn frame(self, n: u32, anchor: &Anchor) -> Option<Frame> {
        self.frame_at_targets(n, anchor, &hunt::SAMPLE)
    }

    /// [`Self::frame`] with what the hunter shoots at (his coordinates, [`hunt::to_figure`]);
    /// nobody else looks at it.
    #[must_use]
    pub fn frame_at_targets(self, n: u32, anchor: &Anchor, targets: &[[f64; 2]]) -> Option<Frame> {
        let s = self.spec()?;
        let t = f64::from(n) / FPS;
        if t >= s.duration {
            return None;
        }
        let sky = anchor.top - anchor.bottom;
        let base = Mat([1.0, 0.0, 0.0, 1.0, anchor.right - INSET, anchor.bottom]);
        let mut pen = Pen::new(base, sky);
        pen.targets = targets.to_vec();
        (s.draw)(t, &mut pen);
        let clip = [
            f64::NEG_INFINITY,
            anchor.top,
            anchor.right - SOFT[1],
            anchor.bottom + BELOW,
        ];
        let mut parts = pen.parts;
        let mut bounds: Option<[f64; 4]> = None;
        parts.retain(|p| {
            let Some(b) = p.shape.bounds() else {
                return false;
            };
            let b = [
                b[0].max(clip[0]),
                b[1].max(clip[1]),
                b[2].min(clip[2]),
                b[3].min(clip[3]),
            ];
            if b[0] >= b[2] || b[1] >= b[3] {
                return false;
            }
            bounds = Some(bounds.map_or(b, |a| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            }));
            true
        });
        let air = |tall: f64, left: f64| if -sky > tall { left / AIR_FADE } else { 1.0 };
        let fade = air(s.fades[0], t).min(air(s.fades[1], s.duration - t));
        Some(Frame {
            parts,
            bounds: bounds.unwrap_or([clip[2], anchor.bottom, clip[2], anchor.bottom]),
            soft: SOFT.map(|d| anchor.right - d),
            fade: fade.clamp(0.0, 1.0) as f32,
        })
    }
}

/// One frame of a figure.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// The shapes in paint order, window points; what lies outside the sheet is left out.
    pub parts: Vec<Part>,
    /// Bounds of the shapes, clipped to the sheet (window points).
    pub bounds: [f64; 4],
    /// Its soft right edge: whole left of the first x, gone at the second (window points).
    pub soft: [f64; 2],
    /// Opacity of the whole frame.
    pub fade: f32,
}

impl Frame {
    /// The rectangle the frame is drawn into: its origin (window px) and size (px), at most
    /// `region`.
    #[must_use]
    pub fn box_px(&self, scale: f64, region: [u32; 2]) -> ([i32; 2], [u32; 2]) {
        let b = self.bounds.map(|v| v * scale);
        let from = [0, 1].map(|i| (b[i] - EDGE_PX).floor() as i32);
        let to = [2, 3].map(|i| (b[i] + EDGE_PX).ceil() as i32);
        let size = [0, 1].map(|i| ((to[i] - from[i]).max(1) as u32).min(region[i]));
        (from, size)
    }

    /// Its soft right edge in window px, as the renderer takes it.
    #[must_use]
    pub fn soft_px(&self, scale: f64) -> [f32; 2] {
        self.soft.map(|x| (x * scale) as f32)
    }

    /// The draws of the stroke layer for a box at `origin` (window px).
    #[must_use]
    pub fn draws(&self, scale: f64, origin: [i32; 2]) -> Vec<Draw> {
        let to_px = Mat([
            scale,
            0.0,
            0.0,
            scale,
            -f64::from(origin[0]),
            -f64::from(origin[1]),
        ]);
        self.parts
            .iter()
            .map(|p| draw(&p.shape, to_px.then(p.shape.m)))
            .collect()
    }

    /// Its body as the weather meets it, over the window px columns up to the middle of its soft
    /// edge: per column the first and the last row it covers. Loose things are left out.
    #[must_use]
    pub fn outline(&self, scale: f64) -> Outline {
        let right = (f64::midpoint(self.soft[0], self.soft[1]) * scale).ceil() as i32;
        let to_px = Mat([scale, 0.0, 0.0, scale, 0.0, 0.0]);
        let polys: Vec<Vec<P2>> = self
            .parts
            .iter()
            .filter(|p| !p.loose && p.shape.alpha >= 0.5)
            .flat_map(|p| polygons(&p.shape, to_px.then(p.shape.m)))
            .collect();
        let xs = polys.iter().flatten().map(|p| p[0]);
        let (lo, hi) = xs.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
            (a.min(x), b.max(x))
        });
        if lo > hi {
            return Outline::default();
        }
        let x0 = lo.floor() as i32;
        let n = (hi.ceil() as i32).min(right) - x0;
        let mut cols = vec![None::<[f64; 2]>; usize::try_from(n).unwrap_or(0)];
        for poly in &polys {
            for (i, a) in poly.iter().enumerate() {
                let b = poly[(i + 1) % poly.len()];
                let (a, b) = if a[0] <= b[0] { (*a, b) } else { (b, *a) };
                let y = |x: f64| {
                    let q = (x - a[0]) / (b[0] - a[0]).max(1e-9);
                    a[1] + (b[1] - a[1]) * q.clamp(0.0, 1.0)
                };
                let first = (a[0].floor() as i32 - x0).max(0) as usize;
                let last = (b[0].ceil() as i32 - x0).max(0) as usize;
                let range = first..last.min(cols.len());
                for (c, col) in cols
                    .iter_mut()
                    .enumerate()
                    .take(range.end)
                    .skip(range.start)
                {
                    let left = f64::from(x0) + c as f64;
                    let (p, q) = (y(left), y(left + 1.0));
                    let c = col.get_or_insert([p.min(q), p.max(q)]);
                    *c = [c[0].min(p.min(q)), c[1].max(p.max(q))];
                }
            }
        }
        Outline {
            x0,
            cols: cols
                .into_iter()
                .map(|c| {
                    c.map(|[a, b]| [a.floor() as i32, b.ceil() as i32])
                        .filter(|c| c[1] > c[0])
                })
                .collect(),
        }
    }
}

// ---- shapes to the stroke layer ----------------------------------------------------------------

/// The draw of `s` under `m` (its coordinates to region px).
fn draw(s: &Shape, m: Mat) -> Draw {
    let paint = stroke::Paint {
        rgb: s.rgb.map(srgb_to_linear),
        opacity: s.alpha as f32,
    };
    let px = |p: P2| p.map(|v| v as f32);
    if let Paint::Stroke { width } = s.paint
        && s.alpha >= 1.0
        && similar(m)
    {
        let hw = (width / 2.0 * m.stretch()) as f32;
        let segs = flatten(&s.path, FLAT_PX / m.stretch())
            .iter()
            .flat_map(|line| line.windows(2))
            .map(|w| stroke::Seg {
                a: px(m.apply(w[0])),
                b: px(m.apply(w[1])),
                hw,
                alpha: 1.0,
            })
            .collect();
        return Draw::Stroke { segs, paint };
    }
    let mut fan = FanBuilder::new();
    for poly in polygons(s, m) {
        for (i, p) in poly.iter().enumerate() {
            if i == 0 {
                fan.move_to(px(*p));
            } else {
                fan.line_to(px(*p));
            }
        }
        fan.close();
    }
    Draw::Fill {
        points: fan.finish(),
        paint,
    }
}

/// `m` keeps circles round (to 2 %), so a stroke has one width.
fn similar(m: Mat) -> bool {
    let m = m.0;
    let (a, b) = (m[0].hypot(m[1]), m[2].hypot(m[3]));
    (a - b).abs() <= 0.02 * a.max(b) && (m[0] * m[2] + m[1] * m[3]).abs() <= 0.02 * a * b
}

/// The outline of `s` under `m` as polygons for one non-zero fill: the path of a fill, a capsule
/// per piece of a stroke, all turning the same way, so what overlaps counts once.
fn polygons(s: &Shape, m: Mat) -> Vec<Vec<P2>> {
    let tol = FLAT_PX / m.stretch().max(1e-6);
    let lines = flatten(&s.path, tol);
    let mut out = match s.paint {
        Paint::Fill => lines,
        Paint::Stroke { width } => {
            let r = width / 2.0;
            let n = arc_steps(r, PI, tol);
            lines
                .iter()
                .flat_map(|line| line.windows(2))
                .map(|w| capsule(w[0], w[1], r, n))
                .collect()
        }
    };
    for p in out.iter_mut().flatten() {
        *p = m.apply(*p);
    }
    out
}

/// The outline of everything within `r` of the line `a b`; `n` steps per half circle.
fn capsule(a: P2, b: P2, r: f64, n: u32) -> Vec<P2> {
    let dir = (b[1] - a[1]).atan2(b[0] - a[0]);
    let half = |c: P2, from: f64| {
        (0..=n).map(move |i| {
            let q = from + PI * f64::from(i) / f64::from(n);
            [c[0] + r * q.cos(), c[1] + r * q.sin()]
        })
    };
    half(b, dir - PI / 2.0)
        .chain(half(a, dir + PI / 2.0))
        .collect()
}

/// Steps that keep an arc of radius `r` within `tol` of the true one.
fn arc_steps(r: f64, sweep: f64, tol: f64) -> u32 {
    let step = 2.0 * (1.0 - (tol / r.max(tol)).min(1.0)).acos();
    ((sweep.abs() / step.max(0.05)).ceil() as u32).clamp(3, 96)
}

/// The subpaths of `path` as lines within `tol` of the curves; a closed one ends where it began.
fn flatten(path: &[Seg], tol: f64) -> Vec<Vec<P2>> {
    let mut out: Vec<Vec<P2>> = Vec::new();
    let mut line: Vec<P2> = Vec::new();
    let bend = |a: P2, b: P2, c: P2| (a[0] - 2.0 * b[0] + c[0]).hypot(a[1] - 2.0 * b[1] + c[1]);
    let steps = |d: f64, k: f64| ((d * k / tol).sqrt().ceil() as u32).clamp(1, 48);
    for seg in path {
        let from = line.last().copied().unwrap_or([0.0; 2]);
        match *seg {
            Seg::Move(p) => {
                if line.len() > 1 {
                    out.push(std::mem::take(&mut line));
                }
                line.clear();
                line.push(p);
            }
            Seg::Line(p) => line.push(p),
            Seg::Quad(c, e) => {
                let n = steps(bend(from, c, e), 0.25);
                line.extend((1..=n).map(|i| {
                    let t = f64::from(i) / f64::from(n);
                    let u = 1.0 - t;
                    [0, 1].map(|k| u * u * from[k] + 2.0 * u * t * c[k] + t * t * e[k])
                }));
            }
            Seg::Cubic(a, b, e) => {
                let n = steps(bend(from, a, b).max(bend(a, b, e)), 0.75);
                let c = [from, a, b, e];
                line.extend((1..=n).map(|i| kit::cubic(&c, f64::from(i) / f64::from(n))));
            }
            Seg::Arc { c, r, a0, a1 } => {
                let sweep = (a1 - a0).min(TAU);
                let n = arc_steps(r[0].max(r[1]), sweep, tol);
                line.extend((0..=n).map(|i| {
                    let q = a0 + sweep * f64::from(i) / f64::from(n);
                    [c[0] + r[0] * q.cos(), c[1] + r[1] * q.sin()]
                }));
            }
            Seg::Close => {
                if let Some(first) = line.first().copied() {
                    line.push(first);
                    out.push(std::mem::take(&mut line));
                }
            }
        }
    }
    if line.len() > 1 {
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests;
