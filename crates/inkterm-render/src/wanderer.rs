//! The wanderer: a white line-art figure that sometimes walks into the dark corner (FR-WAN-1
//! .. FR-WAN-4, D183 .. D187). Pure geometry and timing; no GPU, AppKit or rasteriser.
//!
//! [`frame`] / [`figure`] return the figure as a list of strokes and fills: each [`Item`] holds
//! its path in figure coordinates, the full canvas transform, the line width in **figure units**
//! (stroked under that transform, so it squashes with the turn), and the alpha. The port is a
//! faithful transcription of the prototype's `drawMan()` with its helpers; `drawStick()` is not
//! ported, and there is no line boil. Everything is determined by `T` (and the anchor), so
//! `tests::wan_geometry_port` can compare it against vectors recorded from the prototype
//! (`scripts/wanderer-vectors.mjs`).
//!
//! Coordinates: the prototype canvas is 920 x 600 pt. The figure is drawn at an anchor `(R, B)`,
//! the sheet's right and bottom edges in points: prototype `(920, 600)` maps to `(R, B)`.
//! [`sched`] holds the pure scheduler state machine.

pub mod raster;
pub mod sched;

use std::f64::consts::PI;

/// Figure scale of the prototype (D183).
pub const SCALE: f64 = 0.625;
/// Frame rate of an appearance (D185).
pub const FPS: f64 = 24.0;
/// Number of frames of one appearance, `n = 0 ..= 201` (T = 8.375 is the last).
pub const FRAMES: u32 = 202;
/// Length of an appearance (s); nothing is drawn from here on.
pub const DURATION: f64 = 8.4;
/// Figure alpha of the stroke and fill colour.
pub const COLOR_ALPHA: f64 = 0.94;
/// Alpha of the thought dots.
pub const DOT_ALPHA: f64 = 0.85;
/// Prototype canvas size in points.
pub const CANVAS: [f64; 2] = [920.0, 600.0];

/// Time of frame `n` (s).
#[must_use]
pub fn frame_time(n: u32) -> f64 {
    f64::from(n) / FPS
}

/// The latest due frame at `elapsed` seconds since the appearance started: `None` before the
/// start and from [`DURATION`] on (the last frame is n = 201, T = 8.375). Frames may be skipped under load, never interpolated.
#[must_use]
pub fn frame_at(elapsed: f64) -> Option<u32> {
    if !(0.0..DURATION).contains(&elapsed) {
        return None;
    }
    let n = (elapsed * FPS + 1e-9).floor();
    (n < f64::from(FRAMES)).then_some(n as u32)
}

/// The smoothstep of the prototype's `ease`.
#[must_use]
pub fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Timeline state at one `T` (FR-WAN-1), before any drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Figure x relative to the sheet's right edge `R` (pt).
    pub x: f64,
    /// Facing: -1 left, +1 right, in between during the turn.
    pub facing: f64,
    /// Walk amount 0..=1.
    pub walking: f64,
    /// Walk phase (rad).
    pub ph: f64,
    /// Think pose amount 0..=1.
    pub think: f64,
    /// Eyes closed.
    pub blink: bool,
    /// Thought dots shown (0..=3).
    pub dots: u32,
}

impl Pose {
    /// The pose at `t` seconds from the appearance start (prototype formulas).
    #[must_use]
    pub fn at(t: f64) -> Self {
        const X0: f64 = 990.0;
        const XS: f64 = 740.0;
        let (x, facing, walking, ph);
        if t < 2.6 {
            let u = t / 2.6;
            x = X0 + (XS - X0) * (1.0 - (1.0 - u) * (1.0 - u));
            facing = -1.0;
            walking = 1.0 - ease((t - 2.2) / 0.4);
            ph = t * 7.2;
        } else if t < 5.8 {
            (x, facing, walking, ph) = (XS, -1.0, 0.0, 0.0);
        } else if t < 6.0 {
            (x, facing, walking, ph) = (XS, ease((t - 5.8) / 0.2) * 2.0 - 1.0, 0.0, 0.0);
        } else {
            let w = (t - 6.0) / 2.3;
            x = XS + (X0 + 20.0 - XS) * w * w;
            facing = 1.0;
            walking = ease((t - 6.0) / 0.3);
            ph = (t - 6.0) * 7.2;
        }
        let think = ease((t - 2.6) / 0.55) * (1.0 - ease((t - 5.3) / 0.45));
        let dots = if think > 0.7 {
            (((t - 3.0) / 0.45).floor() as i64 + 1).clamp(0, 3) as u32
        } else {
            0
        };
        Self {
            x: x - CANVAS[0],
            facing,
            walking,
            ph,
            think,
            blink: t > 3.9 && t < 4.0,
            dots,
        }
    }
}

/// Affine transform in canvas order: `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat(pub [f64; 6]);

impl Mat {
    /// The identity.
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// `self * other` (`other` applied first), as canvas `transform` composition.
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

    /// Maps a point.
    #[must_use]
    pub fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        let m = &self.0;
        [
            m[0] * p[0] + m[2] * p[1] + m[4],
            m[1] * p[0] + m[3] * p[1] + m[5],
        ]
    }
}

/// One path segment, in the coordinates of the item's transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    /// Start a subpath.
    Move([f64; 2]),
    /// Straight line.
    Line([f64; 2]),
    /// Quadratic curve: control point, end point.
    Quad([f64; 2], [f64; 2]),
    /// Elliptical arc (canvas `arc` / `ellipse` without rotation): centre, radii, angles.
    Arc {
        /// Centre.
        c: [f64; 2],
        /// Radii.
        r: [f64; 2],
        /// Start angle.
        a0: f64,
        /// End angle.
        a1: f64,
    },
    /// Close the subpath.
    Close,
}

/// Segments of a flattened quadratic curve.
pub const QUAD_STEPS: u32 = 16;
/// Segments of a full flattened ellipse turn.
pub const ARC_STEPS_PER_TURN: f64 = 32.0;

/// Flattens a path to polylines in the coordinates given by `m` (the same rules as
/// `scripts/wanderer-vectors.mjs`): quadratics in [`QUAD_STEPS`] steps, arcs in steps of
/// 1/[`ARC_STEPS_PER_TURN`] turn, `Close` appends the subpath's first point.
#[must_use]
pub fn flatten(path: &[Seg], m: &Mat) -> Vec<Vec<[f64; 2]>> {
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut cur: Vec<[f64; 2]> = Vec::new();
    let flush = |cur: &mut Vec<[f64; 2]>, out: &mut Vec<Vec<[f64; 2]>>| {
        if !cur.is_empty() {
            out.push(std::mem::take(cur));
        }
    };
    for seg in path {
        match *seg {
            Seg::Move(p) => {
                flush(&mut cur, &mut out);
                cur.push(m.apply(p));
            }
            Seg::Line(p) => cur.push(m.apply(p)),
            Seg::Quad(c, e) => {
                let (c, e) = (m.apply(c), m.apply(e));
                if cur.is_empty() {
                    cur.push(c);
                }
                let p0 = cur[cur.len() - 1];
                for i in 1..=QUAD_STEPS {
                    let t = f64::from(i) / f64::from(QUAD_STEPS);
                    let u = 1.0 - t;
                    cur.push([
                        u * u * p0[0] + 2.0 * u * t * c[0] + t * t * e[0],
                        u * u * p0[1] + 2.0 * u * t * c[1] + t * t * e[1],
                    ]);
                }
            }
            Seg::Arc { c, r, a0, a1 } => {
                let sweep = (a1 - a0).min(2.0 * PI);
                let n = ((sweep / (2.0 * PI) * ARC_STEPS_PER_TURN).ceil() as u32).max(1);
                for i in 0..=n {
                    let a = a0 + sweep * f64::from(i) / f64::from(n);
                    cur.push(m.apply([c[0] + r[0] * a.cos(), c[1] + r[1] * a.sin()]));
                }
            }
            Seg::Close => {
                if let Some(&first) = cur.first() {
                    cur.push(first);
                    flush(&mut cur, &mut out);
                }
            }
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// What an [`Item`] does with its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    /// Stroke with round caps and joins, width `line_width` in figure units.
    Stroke,
    /// Fill (non-zero).
    Fill,
}

/// A path under a clip: the torso's check pattern is clipped to the torso outline.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// Outline, in the coordinates of `m`.
    pub path: Vec<Seg>,
    /// Transform at the time of the clip.
    pub m: Mat,
}

/// One stroke or fill of the figure.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Stroke or fill.
    pub paint: Paint,
    /// Path in figure coordinates.
    pub path: Vec<Seg>,
    /// Full transform from figure to canvas (points): anchor, walk bob, scale, facing.
    pub m: Mat,
    /// `lineWidth` in figure units (stroked under `m`).
    pub line_width: f64,
    /// `globalAlpha`; the colour's own alpha is [`COLOR_ALPHA`].
    pub alpha: f64,
    /// Index into [`Figure::clips`].
    pub clip: Option<usize>,
}

impl Item {
    /// The flattened path in canvas coordinates.
    #[must_use]
    pub fn canvas_polylines(&self) -> Vec<Vec<[f64; 2]>> {
        flatten(&self.path, &self.m)
    }
}

/// A thought dot: drawn in points, not scaled by [`SCALE`] and not moved by the walk bob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dot {
    /// Centre in canvas coordinates (pt).
    pub centre: [f64; 2],
    /// Radius (pt).
    pub radius: f64,
    /// Alpha of the fill ([`DOT_ALPHA`]).
    pub alpha: f64,
}

impl Dot {
    /// The dot as a one-arc path (centre and radius in the same coordinates as the path).
    #[must_use]
    pub fn path(&self) -> Vec<Seg> {
        vec![Seg::Arc {
            c: self.centre,
            r: [self.radius; 2],
            a0: 0.0,
            a1: 7.0,
        }]
    }
}

/// Joints of the front (thinking) arm in canvas points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Joints {
    /// Shoulder.
    pub shoulder: [f64; 2],
    /// Elbow.
    pub elbow: [f64; 2],
    /// Hand (wrist end of the forearm).
    pub hand: [f64; 2],
}

/// One frame of the figure.
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    /// The timeline state it was built from.
    pub pose: Pose,
    /// Strokes and fills in paint order.
    pub items: Vec<Item>,
    /// Clip outlines the items refer to.
    pub clips: Vec<Clip>,
    /// Thought dots (above the figure, in paint order after it).
    pub dots: Vec<Dot>,
    /// The front arm's joints (the thinking arm).
    pub front_arm: Joints,
}

impl Figure {
    /// Bounding box `[x0, y0, x1, y1]` of the flattened figure items (dots excluded; line
    /// widths and glow not included), canvas points.
    #[must_use]
    pub fn extent(&self) -> Option<[f64; 4]> {
        let mut b: Option<[f64; 4]> = None;
        for it in &self.items {
            for p in it.canvas_polylines().iter().flatten() {
                let bb = b.get_or_insert([p[0], p[1], p[0], p[1]]);
                bb[0] = bb[0].min(p[0]);
                bb[1] = bb[1].min(p[1]);
                bb[2] = bb[2].max(p[0]);
                bb[3] = bb[3].max(p[1]);
            }
        }
        b
    }
}

/// The frame `n` (T = n / 24) at anchor `(right, bottom)`; `None` past the last frame.
#[must_use]
pub fn frame(n: u32, right: f64, bottom: f64) -> Option<Figure> {
    (n < FRAMES).then(|| figure(frame_time(n), right, bottom))
}

/// The figure at `t` seconds for the sheet edges `(right, bottom)` (pt).
#[must_use]
pub fn figure(t: f64, right: f64, bottom: f64) -> Figure {
    let pose = Pose::at(t);
    let mut r = Rec::new(Mat([
        1.0,
        0.0,
        0.0,
        1.0,
        right - CANVAS[0],
        bottom - CANVAS[1],
    ]));
    let front_arm = draw_man(&mut r, t, &pose);
    let (ox, oy) = (right - CANVAS[0], bottom - CANVAS[1]);
    let dots = (0..pose.dots)
        .map(|d| {
            let d = f64::from(d);
            Dot {
                centre: [
                    pose.x + CANVAS[0] - 16.0 - d * 8.0 + ox,
                    576.0 - 122.0 - d * 6.0 + oy,
                ],
                radius: 1.4 + d * 0.8,
                alpha: DOT_ALPHA,
            }
        })
        .collect();
    Figure {
        pose,
        items: r.items,
        clips: r.clips,
        dots,
        front_arm,
    }
}

// ---------------------------------------------------------------------------------------
// Recorder: the subset of the canvas 2D context the prototype uses.

#[derive(Clone, Copy)]
struct State {
    m: Mat,
    alpha: f64,
    line_width: f64,
    clip: Option<usize>,
}

struct Rec {
    st: State,
    stack: Vec<State>,
    path: Vec<Seg>,
    items: Vec<Item>,
    clips: Vec<Clip>,
}

impl Rec {
    fn new(base: Mat) -> Self {
        Self {
            st: State {
                m: base,
                alpha: 1.0,
                line_width: 1.0,
                clip: None,
            },
            stack: Vec::new(),
            path: Vec::new(),
            items: Vec::new(),
            clips: Vec::new(),
        }
    }

    fn save(&mut self) {
        self.stack.push(self.st);
    }
    fn restore(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.st = s;
        }
    }
    fn translate(&mut self, x: f64, y: f64) {
        self.st.m = self.st.m.then(Mat([1.0, 0.0, 0.0, 1.0, x, y]));
    }
    fn scale(&mut self, x: f64, y: f64) {
        self.st.m = self.st.m.then(Mat([x, 0.0, 0.0, y, 0.0, 0.0]));
    }
    fn rotate(&mut self, a: f64) {
        let (s, c) = a.sin_cos();
        self.st.m = self.st.m.then(Mat([c, s, -s, c, 0.0, 0.0]));
    }
    fn begin(&mut self) {
        self.path.clear();
    }
    fn mv(&mut self, x: f64, y: f64) {
        self.path.push(Seg::Move([x, y]));
    }
    fn ln(&mut self, x: f64, y: f64) {
        self.path.push(Seg::Line([x, y]));
    }
    fn qd(&mut self, cx: f64, cy: f64, x: f64, y: f64) {
        self.path.push(Seg::Quad([cx, cy], [x, y]));
    }
    fn arc(&mut self, x: f64, y: f64, r: f64, a0: f64, a1: f64) {
        self.ellipse(x, y, r, r, a0, a1);
    }
    fn ellipse(&mut self, x: f64, y: f64, rx: f64, ry: f64, a0: f64, a1: f64) {
        self.path.push(Seg::Arc {
            c: [x, y],
            r: [rx, ry],
            a0,
            a1,
        });
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.path.push(Seg::Move([x, y]));
        self.path.push(Seg::Line([x + w, y]));
        self.path.push(Seg::Line([x + w, y + h]));
        self.path.push(Seg::Line([x, y + h]));
        self.path.push(Seg::Close);
    }
    fn close(&mut self) {
        self.path.push(Seg::Close);
    }
    fn push(&mut self, paint: Paint) {
        self.items.push(Item {
            paint,
            path: self.path.clone(),
            m: self.st.m,
            line_width: self.st.line_width,
            alpha: self.st.alpha,
            clip: self.st.clip,
        });
    }
    fn stroke(&mut self) {
        self.push(Paint::Stroke);
    }
    fn fill(&mut self) {
        self.push(Paint::Fill);
    }
    fn clip(&mut self) {
        self.clips.push(Clip {
            path: self.path.clone(),
            m: self.st.m,
        });
        self.st.clip = Some(self.clips.len() - 1);
    }
}

// ---------------------------------------------------------------------------------------
// Port of the prototype's helpers.

type P = [f64; 2];

fn pt(o: P, ang: f64, len: f64) -> P {
    [o[0] + ang.sin() * len, o[1] + ang.cos() * len]
}

#[allow(clippy::many_single_char_names, clippy::similar_names)]
fn cap(c: &mut Rec, a: P, b: P, wa: f64, wb: f64, bf: f64, bb: f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    let len = if len == 0.0 { 1.0 } else { len };
    let (nx, ny) = (-dy / len, dx / len);
    let (mx, my) = (f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1]));
    let wm = f64::midpoint(wa, wb);
    c.begin();
    c.mv(a[0] + nx * wa, a[1] + ny * wa);
    c.qd(
        mx + nx * (wm + bf),
        my + ny * (wm + bf),
        b[0] + nx * wb,
        b[1] + ny * wb,
    );
    c.mv(a[0] - nx * wa, a[1] - ny * wa);
    c.qd(
        mx - nx * (wm + bb),
        my - ny * (wm + bb),
        b[0] - nx * wb,
        b[1] - ny * wb,
    );
    c.stroke();
}

fn shoe(c: &mut Rec, ank: P, ang: f64) {
    c.save();
    c.translate(ank[0], ank[1]);
    c.rotate(ang);
    c.begin();
    c.mv(-5.0, -7.0);
    c.qd(-7.0, -2.0, -5.0, 2.0);
    c.ln(12.0, 2.0);
    c.qd(17.0, 2.0, 16.0, -2.0);
    c.qd(14.0, -5.0, 7.0, -6.0);
    c.qd(3.0, -9.0, -1.0, -8.0);
    c.stroke();
    c.begin();
    c.mv(-5.0, 0.5);
    c.ln(14.0, 0.5);
    c.st.alpha *= 0.6;
    c.stroke();
    c.restore();
}

fn hand(c: &mut Rec, at: P, ang: f64) {
    c.save();
    c.translate(at[0], at[1]);
    c.rotate(ang);
    c.begin();
    c.mv(-3.2, 0.0);
    c.qd(-4.4, 5.0, -2.8, 9.6);
    c.qd(-1.0, 12.4, 1.4, 11.6);
    c.qd(3.4, 10.4, 3.4, 7.4);
    c.qd(3.8, 3.0, 3.2, 0.0);
    c.stroke();
    c.begin();
    c.mv(3.2, 2.4);
    c.qd(6.4, 3.6, 6.0, 6.4);
    c.qd(5.4, 7.6, 3.6, 6.6);
    c.stroke();
    c.save();
    c.st.line_width = 0.8;
    c.st.alpha *= 0.6;
    c.begin();
    c.mv(-1.6, 7.6);
    c.ln(-1.2, 11.4);
    c.mv(0.4, 7.8);
    c.ln(0.6, 11.6);
    c.mv(-2.8, 5.6);
    c.qd(-1.0, 6.6, 2.6, 5.8);
    c.stroke();
    c.restore();
    c.restore();
}

/// Runs `body` with `lineWidth = 0.8` and `globalAlpha *= 0.6` (the prototype's `thin`).
fn thin(c: &mut Rec, body: impl FnOnce(&mut Rec)) {
    c.save();
    c.st.line_width = 0.8;
    c.st.alpha *= 0.6;
    body(c);
    c.restore();
}

#[allow(clippy::too_many_lines)]
fn head(c: &mut Rec, blink: bool) {
    c.begin();
    c.mv(-8.0, 14.0);
    c.ln(-11.6, 6.0);
    c.qd(-13.4, -2.0, -12.6, -8.0);
    c.qd(-11.0, -14.6, -3.0, -15.6);
    c.ln(5.0, -15.4);
    c.qd(9.6, -14.4, 10.4, -9.5);
    c.ln(11.2, -5.2);
    c.qd(12.2, -3.8, 11.4, -2.6);
    c.ln(11.2, -1.2);
    c.qd(13.6, 1.6, 15.1, 4.2);
    c.qd(14.6, 5.6, 12.7, 5.6);
    c.qd(13.4, 6.6, 13.0, 7.4);
    c.ln(12.2, 8.5);
    c.qd(13.1, 9.2, 12.8, 10.1);
    c.ln(12.6, 12.6);
    c.qd(12.4, 14.6, 10.4, 15.2);
    c.ln(2.6, 15.2);
    c.qd(0.6, 15.0, -0.4, 13.2);
    c.ln(-2.2, 8.6);
    c.stroke();
    c.begin();
    c.mv(10.2, -9.8);
    c.qd(10.6, -15.8, 4.6, -17.2);
    c.ln(-4.4, -17.4);
    c.qd(-13.4, -16.4, -14.0, -6.6);
    c.ln(-13.4, 0.6);
    c.stroke();
    c.begin();
    c.mv(-0.8, -6.0);
    c.ln(-0.6, 2.4);
    c.stroke();
    thin(c, |c| {
        c.begin();
        c.mv(-9.0, -15.0);
        c.qd(-3.0, -13.6, 4.0, -16.0);
        c.mv(-12.0, -9.5);
        c.qd(-7.0, -11.0, -3.0, -14.2);
        c.mv(2.0, -14.6);
        c.qd(6.0, -13.2, 9.0, -12.4);
        c.mv(-12.6, -3.0);
        c.qd(-11.0, -6.0, -8.0, -8.0);
        c.stroke();
    });
    c.begin();
    c.mv(-3.6, -1.6);
    c.qd(-6.4, -1.8, -6.6, 1.6);
    c.qd(-6.6, 5.4, -3.8, 6.2);
    c.qd(-2.6, 6.2, -2.6, 4.6);
    c.stroke();
    thin(c, |c| {
        c.begin();
        c.mv(-4.4, 0.6);
        c.qd(-5.4, 2.4, -4.0, 4.0);
        c.stroke();
    });
    c.save();
    c.st.line_width = 1.6;
    c.begin();
    c.mv(6.2, -4.4);
    c.qd(8.8, -5.4, 11.2, -4.4);
    c.stroke();
    c.restore();
    let lid = if blink { 0.2 } else { 1.0 };
    c.begin();
    c.mv(7.2, -1.2);
    c.qd(9.0, -2.2 * lid, 10.6, -1.1);
    c.stroke();
    c.begin();
    c.ellipse(9.4, -0.6, 0.9, 0.8 * lid, 0.0, 2.0 * PI);
    c.fill();
    thin(c, |c| {
        c.begin();
        c.mv(7.6, 0.4);
        c.qd(9.0, 0.8, 10.4, 0.2);
        c.mv(11.6, 2.6);
        c.qd(12.2, 4.6, 12.8, 5.4);
        c.mv(12.4, 8.5);
        c.ln(10.6, 8.5);
        c.mv(11.4, 11.6);
        c.qd(9.4, 12.2, 8.6, 13.6);
        c.mv(7.4, 3.0);
        c.qd(8.2, 6.0, 10.4, 7.2);
        c.stroke();
    });
}

struct Leg {
    p: f64,
    knee: P,
    ank: P,
    th: f64,
    bend: f64,
}

const HIP: P = [0.0, -90.0];
const SH: P = [0.0, -144.0];

fn draw_leg(c: &mut Rec, l: &Leg, alpha: f64, walking: f64) {
    c.save();
    c.st.alpha = alpha;
    cap(c, [l.ank[0], l.ank[1] - 6.0], l.knee, 5.6, 6.6, 0.4, 1.6);
    cap(c, l.knee, [HIP[0] + 1.0, HIP[1] + 4.0], 6.6, 9.4, 2.2, 1.4);
    c.save();
    c.st.line_width = 0.8;
    c.st.alpha = alpha * 0.4;
    c.begin();
    c.mv(HIP[0] + 3.0, HIP[1] + 8.0);
    c.ln(l.knee[0] + 2.0, l.knee[1]);
    c.ln(l.ank[0] + 2.0, l.ank[1] - 7.0);
    c.stroke();
    c.restore();
    c.save();
    c.st.alpha = alpha * 0.55;
    c.begin();
    c.mv(l.knee[0] - 3.0, l.knee[1] - 4.0);
    c.qd(
        l.knee[0] + 1.0,
        l.knee[1] - 1.0,
        l.knee[0] + 4.0,
        l.knee[1] - 3.0,
    );
    c.mv(l.knee[0] - 2.0, l.knee[1] + 3.0);
    c.qd(
        l.knee[0] + 2.0,
        l.knee[1] + 5.0,
        l.knee[0] + 5.0,
        l.knee[1] + 2.0,
    );
    c.stroke();
    c.restore();
    let toe = (l.p - 0.6).sin().max(0.0) * 0.35 * walking;
    shoe(c, l.ank, -toe + (l.th - l.bend) * 0.25);
    c.restore();
}

fn draw_arm(c: &mut Rec, front: bool, alpha: f64, arm_angles: [f64; 2], pose: &Pose) -> (P, P) {
    let (walking, think) = (pose.walking, pose.think);
    c.save();
    c.st.alpha = alpha;
    let aw = if front { arm_angles[1] } else { arm_angles[0] };
    let el0 = pt(SH, aw, 31.0);
    let ha0 = pt(el0, aw + 0.18 + 0.22 * walking + aw.max(0.0) * 0.6, 27.0);
    let (el_t, ha_t) = if front {
        ([15.0, -114.0], [12.0, -150.0])
    } else {
        ([-2.0, -112.0], [13.0, -114.0])
    };
    let el = [
        el0[0] + (el_t[0] - el0[0]) * think,
        el0[1] + (el_t[1] - el0[1]) * think,
    ];
    let ha = [
        ha0[0] + (ha_t[0] - ha0[0]) * think,
        ha0[1] + (ha_t[1] - ha0[1]) * think,
    ];
    cap(
        c,
        [SH[0] + if front { 2.0 } else { -2.0 }, SH[1] + 2.0],
        el,
        7.0,
        5.6,
        1.8,
        0.9,
    );
    cap(c, el, ha, 5.0, 3.4, 1.2, 0.4);
    c.begin();
    let n = [ha[0] - el[0], ha[1] - el[1]];
    let l2 = n[0].hypot(n[1]);
    let l2 = if l2 == 0.0 { 1.0 } else { l2 };
    let (cx2, cy2) = (el[0] + n[0] * 0.45, el[1] + n[1] * 0.45);
    let (px, py) = (-n[1] / l2 * 5.4, n[0] / l2 * 5.4);
    c.mv(cx2 + px, cy2 + py);
    c.ln(cx2 - px, cy2 - py);
    c.mv(cx2 + px + n[0] / l2 * 3.0, cy2 + py + n[1] / l2 * 3.0);
    c.ln(cx2 - px + n[0] / l2 * 3.0, cy2 - py + n[1] / l2 * 3.0);
    c.stroke();
    c.save();
    c.st.line_width = 0.8;
    c.st.alpha *= 0.55;
    let (ex, ey) = (el[0], el[1]);
    c.begin();
    c.mv(ex - 3.0, ey - 6.0);
    c.qd(ex + 1.0, ey - 3.0, ex + 3.0, ey - 7.0);
    c.mv(ex - 2.0, ey - 11.0);
    c.qd(ex + 1.0, ey - 9.0, ex + 4.0, ey - 12.0);
    c.stroke();
    c.restore();
    let hang = (-(ha[0] - el[0])).atan2(ha[1] - el[1]);
    hand(c, ha, hang);
    c.restore();
    (el, ha)
}

fn torso(c: &mut Rec) {
    c.begin();
    c.mv(-9.0, -150.0);
    c.qd(-14.0, -128.0, -11.0, -106.0);
    c.qd(-10.0, -96.0, -9.0, -92.0);
    c.ln(10.0, -92.0);
    c.qd(13.0, -104.0, 12.0, -116.0);
    c.qd(14.0, -134.0, 7.0, -151.0);
    c.close();
}

#[allow(clippy::too_many_lines)]
fn draw_man(c: &mut Rec, t: f64, pose: &Pose) -> Joints {
    let Pose {
        x,
        facing,
        walking,
        ph,
        think,
        blink,
        ..
    } = *pose;
    let bob = ph.cos().abs() * 2.5 * walking;
    c.save();
    c.st.line_width = 1.4;
    c.translate(x + CANVAS[0], 576.0 - bob * SCALE);
    let sx = facing.abs().max(0.12);
    c.scale(SCALE * sx * if facing < 0.0 { -1.0 } else { 1.0 }, SCALE);
    c.st.line_width = 1.5;
    let legs = [ph, ph + PI].map(|p| {
        let s = p.sin();
        let th = 0.42 * s * walking;
        let bend = (0.15 + 0.85 * (p + 1.3).sin().max(0.0)) * walking;
        let knee = pt(HIP, th, 47.0);
        let ank = pt(knee, th - bend, 45.0);
        (
            Leg {
                p,
                knee,
                ank,
                th,
                bend,
            },
            -0.38 * s * walking,
        )
    });
    let arm_angles = [legs[0].1, legs[1].1];
    let _ = draw_arm(c, false, 0.55, arm_angles, pose);
    draw_leg(c, &legs[0].0, 0.6, walking);
    draw_leg(c, &legs[1].0, 1.0, walking);

    c.save();
    torso(c);
    c.save();
    c.clip();
    c.st.alpha = 0.32;
    c.st.line_width = 1.0;
    let mut gx = -16.0;
    while gx <= 16.0 {
        c.begin();
        c.mv(gx, -154.0);
        c.qd(gx + 1.5, -120.0, gx, -88.0);
        c.stroke();
        gx += 5.0;
    }
    let mut gy = -150.0;
    while gy <= -90.0 {
        c.begin();
        c.mv(-16.0, gy);
        c.qd(0.0, gy + 1.2, 16.0, gy);
        c.stroke();
        gy += 5.0;
    }
    c.restore();
    torso(c);
    c.stroke();
    c.save();
    c.st.line_width = 0.8;
    c.st.alpha = 0.55;
    c.begin();
    c.mv(-9.0, -100.0);
    c.qd(-3.0, -97.0, 2.0, -99.0);
    c.mv(-10.0, -108.0);
    c.qd(-5.0, -104.0, 0.0, -106.0);
    c.mv(-7.0, -146.0);
    c.qd(-3.0, -140.0, -8.0, -132.0);
    c.stroke();
    c.restore();
    c.begin();
    c.mv(1.0, -151.0);
    c.ln(8.0, -146.0);
    c.ln(3.0, -143.0);
    c.mv(1.0, -151.0);
    c.ln(-3.0, -144.0);
    c.stroke();
    c.begin();
    c.mv(6.5, -144.0);
    c.qd(11.0, -120.0, 9.5, -93.0);
    c.save();
    c.st.alpha *= 0.6;
    c.stroke();
    c.restore();
    for b in 0..4 {
        let b = f64::from(b);
        c.begin();
        c.arc(8.6 + b * 0.5, -137.0 + b * 12.0, 0.9, 0.0, 7.0);
        c.fill();
    }
    c.begin();
    c.mv(-10.0, -92.0);
    c.ln(11.0, -92.0);
    c.ln(11.0, -88.0);
    c.ln(-10.0, -88.0);
    c.close();
    c.stroke();
    c.begin();
    c.rect(7.0, -93.0, 4.0, 6.0);
    c.stroke();
    c.begin();
    c.mv(-9.0, -88.0);
    c.qd(-12.0, -78.0, -9.0, -70.0);
    c.mv(10.0, -88.0);
    c.qd(13.0, -80.0, 10.0, -72.0);
    c.stroke();
    c.begin();
    c.mv(4.0, -86.0);
    c.qd(8.0, -80.0, 9.0, -76.0);
    c.save();
    c.st.alpha *= 0.55;
    c.stroke();
    c.restore();
    c.restore();

    c.begin();
    c.mv(3.0, -152.0);
    c.ln(4.0, -158.0);
    c.mv(-5.0, -151.0);
    c.ln(-5.0, -157.0);
    c.stroke();
    c.save();
    c.translate(1.0, -171.0);
    c.rotate(0.16 * think + (t * 1.9).sin() * 0.025 * think - 0.03 * walking * (ph * 2.0).sin());
    head(c, blink);
    c.restore();
    let (el, ha) = draw_arm(c, true, 1.0, arm_angles, pose);
    let m = c.st.m;
    c.restore();
    Joints {
        shoulder: m.apply(SH),
        elbow: m.apply(el),
        hand: m.apply(ha),
    }
}

// ---------------------------------------------------------------------------------------
// Where he may appear (FR-WAN-3, D186).

/// Panes narrower than this (pt) never qualify.
pub const MIN_PANE_WIDTH: f64 = 300.0;
/// Highest `light * vignette` allowed at any sample of the standing box.
pub const MAX_LIGHT: f32 = 0.25;
/// Samples per axis of the check grid.
pub const GRID: u32 = 6;

/// The standing box `[x0, x1] x [y0, y1]` in points for the sheet edges `(right, bottom)`:
/// the standing figure plus its thought dots.
#[must_use]
pub fn standing_box(right: f64, bottom: f64) -> [f64; 4] {
    [right - 215.0, bottom - 165.0, right - 140.0, bottom - 20.0]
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
    if !lamp_on || pane_w.is_nan() || pane_w < MIN_PANE_WIDTH {
        return false;
    }
    let [x0, y0, x1, y1] = standing_box(right, bottom);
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

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn wan_timeline_positions() {
        // (T, x rel R, facing, walking, think, blink, dots)
        let w = 1.0 / 2.3;
        let leave = |t: f64| 740.0 + 270.0 * ((t - 6.0) / 2.3).powi(2) - 920.0;
        let rows: [(f64, f64, f64, f64, f64, bool, u32); 9] = [
            (0.0, 70.0, -1.0, 1.0, 0.0, false, 0),
            (1.3, 990.0 - 250.0 * 0.75 - 920.0, -1.0, 1.0, 0.0, false, 0),
            (2.6, -180.0, -1.0, 0.0, 0.0, false, 0),
            (3.5, -180.0, -1.0, 0.0, 1.0, false, 2),
            (3.95, -180.0, -1.0, 0.0, 1.0, true, 3),
            (4.5, -180.0, -1.0, 0.0, 1.0, false, 3),
            (5.9, -180.0, 0.0, 0.0, 0.0, false, 0),
            (7.0, 740.0 + 270.0 * w * w - 920.0, 1.0, 1.0, 0.0, false, 0),
            (8.3, leave(8.3), 1.0, 1.0, 0.0, false, 0),
        ];
        for (t, x, facing, walking, think, blink, dots) in rows {
            let p = Pose::at(t);
            assert!(close(p.x, x), "x at {t}: {} vs {x}", p.x);
            assert!(close(p.facing, facing), "facing at {t}: {}", p.facing);
            assert!(close(p.walking, walking), "walking at {t}: {}", p.walking);
            assert!(close(p.think, think), "think at {t}: {}", p.think);
            assert_eq!(p.blink, blink, "blink at {t}");
            assert_eq!(p.dots, dots, "dots at {t}");
        }
        // Leaving towards R + 90 (D184).
        assert!(close(Pose::at(8.3).x, leave(8.3)) && (Pose::at(8.3).x - 90.0).abs() < 3.0);
        assert!(Pose::at(2.5999).walking < 1e-3);
        // The walk phase and the walking amount fade as in the prototype.
        assert!(close(Pose::at(1.0).ph, 7.2));
        assert!(close(Pose::at(7.0).ph, 7.2));
    }

    #[test]
    fn wan_frame_timing() {
        assert_eq!(FRAMES, 202);
        assert!(close(frame_time(201), 8.375));
        assert_eq!(frame_at(-0.1), None);
        assert_eq!(frame_at(0.0), Some(0));
        assert_eq!(frame_at(1.0), Some(24));
        assert_eq!(frame_at(8.375), Some(201));
        assert_eq!(frame_at(8.4), None);
        assert!(frame(201, 100.0, 100.0).is_some() && frame(202, 100.0, 100.0).is_none());
        let blink: Vec<u32> = (0..FRAMES)
            .filter(|&n| frame(n, 920.0, 600.0).is_some_and(|f| f.pose.blink))
            .collect();
        assert_eq!(blink, [94, 95]);
    }

    /// One line per item: paint, width, alpha, clip, segment count and the flattened bounding box.
    fn summary(f: &Figure) -> String {
        let mut s = String::new();
        let p = &f.pose;
        writeln!(
            s,
            "pose x={:.3} facing={:.3} walking={:.3} think={:.3} blink={} dots={}",
            p.x, p.facing, p.walking, p.think, p.blink, p.dots
        )
        .unwrap();
        for (i, it) in f.items.iter().enumerate() {
            let pts: Vec<[f64; 2]> = it.canvas_polylines().into_iter().flatten().collect();
            let bb = pts
                .iter()
                .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, q| {
                    [
                        b[0].min(q[0]),
                        b[1].min(q[1]),
                        b[2].max(q[0]),
                        b[3].max(q[1]),
                    ]
                });
            writeln!(
                s,
                "{i:3} {:?} lw={:.3} a={:.3} clip={:?} segs={} bbox=({:.2},{:.2},{:.2},{:.2})",
                it.paint,
                it.line_width,
                it.alpha,
                it.clip,
                it.path.len(),
                bb[0],
                bb[1],
                bb[2],
                bb[3]
            )
            .unwrap();
        }
        for d in &f.dots {
            writeln!(
                s,
                "dot ({:.2},{:.2}) r={:.2} a={}",
                d.centre[0], d.centre[1], d.radius, d.alpha
            )
            .unwrap();
        }
        s
    }

    #[test]
    fn wan_frames_deterministic() {
        let mut all = String::new();
        for n in [24, 108, 168] {
            let a = frame(n, 748.0, 484.0).unwrap();
            let b = frame(n, 748.0, 484.0).unwrap();
            assert_eq!(a, b, "frame {n} must be identical on every call");
            writeln!(all, "== frame {n} (T={:.4})", frame_time(n)).unwrap();
            all.push_str(&summary(&a));
        }
        insta::assert_snapshot!("wan_frames_deterministic", all);
    }

    fn arr2(v: &serde_json::Value) -> [f64; 2] {
        [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
    }

    fn polylines(v: &serde_json::Value) -> Vec<Vec<[f64; 2]>> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_array().unwrap().iter().map(arr2).collect())
            .collect()
    }

    fn assert_polylines(got: &[Vec<[f64; 2]>], want: &[Vec<[f64; 2]>], what: &str) {
        assert_eq!(got.len(), want.len(), "{what}: subpath count");
        for (k, (g, w)) in got.iter().zip(want).enumerate() {
            assert_eq!(g.len(), w.len(), "{what}: subpath {k} length");
            for (a, b) in g.iter().zip(w) {
                assert!(
                    (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3,
                    "{what}: subpath {k}: {a:?} vs {b:?}"
                );
            }
        }
    }

    #[test]
    fn wan_geometry_port() {
        let json = include_str!("../tests/data/wanderer_vectors.json");
        let v: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(
            v["source_sha256"],
            "dfeef56a648c5f50847e6bfe41f432c7b9732ab70638a13f5d1934a2c03bce16"
        );
        assert_eq!(v["anchor"]["right"], 920.0);
        assert_eq!(v["anchor"]["bottom"], 600.0);
        let frames = v["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 3);
        for fr in frames {
            let t = fr["t"].as_f64().unwrap();
            let fig = figure(t, 920.0, 600.0);
            let ops = fr["ops"].as_array().unwrap();
            assert_eq!(
                ops.len(),
                fig.items.len() + fig.dots.len(),
                "T={t}: op count"
            );
            let clips = fr["clips"].as_array().unwrap();
            assert_eq!(clips.len(), fig.clips.len(), "T={t}: clip count");
            for (k, (c, want)) in fig.clips.iter().zip(clips).enumerate() {
                assert_polylines(
                    &flatten(&c.path, &c.m),
                    &polylines(&want["paths"]),
                    &format!("T={t} clip {k}"),
                );
            }
            for (k, (op, it)) in ops.iter().zip(&fig.items).enumerate() {
                let what = format!("T={t} item {k}");
                let kind = match it.paint {
                    Paint::Stroke => "stroke",
                    Paint::Fill => "fill",
                };
                assert_eq!(op["op"], kind, "{what}");
                if it.paint == Paint::Stroke {
                    assert!(
                        (op["lineWidth"].as_f64().unwrap() - it.line_width).abs() < 1e-9,
                        "{what}: lineWidth"
                    );
                }
                assert!(
                    (op["alpha"].as_f64().unwrap() - it.alpha).abs() < 1e-9,
                    "{what}: alpha"
                );
                assert!(
                    (op["colorAlpha"].as_f64().unwrap() - COLOR_ALPHA).abs() < 1e-9,
                    "{what}: colour alpha"
                );
                assert_eq!(
                    op["clip"].as_u64().map(|c| c as usize),
                    it.clip,
                    "{what}: clip"
                );
                for (a, b) in op["transform"].as_array().unwrap().iter().zip(it.m.0) {
                    assert!((a.as_f64().unwrap() - b).abs() < 1e-9, "{what}: transform");
                }
                assert_polylines(&it.canvas_polylines(), &polylines(&op["paths"]), &what);
            }
            for (k, (op, d)) in ops[fig.items.len()..].iter().zip(&fig.dots).enumerate() {
                let what = format!("T={t} dot {k}");
                assert_eq!(op["op"], "fill", "{what}");
                assert!(
                    (op["colorAlpha"].as_f64().unwrap() - d.alpha).abs() < 1e-9,
                    "{what}: alpha"
                );
                assert_polylines(
                    &flatten(&d.path(), &Mat::IDENTITY),
                    &polylines(&op["paths"]),
                    &what,
                );
            }
        }
    }

    #[test]
    fn wan_geometry_height_and_elbow() {
        // Standing and thinking: about 120 pt tall (sole to hair), D183.
        let f = figure(4.5, 920.0, 600.0);
        let [_, y0, _, y1] = f.extent().unwrap();
        let h = y1 - y0;
        assert!((112.0..=128.0).contains(&h), "height {h}");
        // The floor: soles land near B - 21.5.
        assert!((y1 - 578.0).abs() < 3.0, "sole at {y1}");
        // The thinking arm's elbow is ahead of the shoulder in the facing direction.
        let a = f.front_arm;
        assert!(
            (a.elbow[0] - a.shoulder[0]) * f.pose.facing > 5.0,
            "elbow {a:?}"
        );
        // Hand at the chin: above the elbow.
        assert!(a.hand[1] < a.elbow[1]);
        // A different anchor only translates the figure.
        let g = figure(4.5, 748.0, 484.0);
        let [gx0, gy0, ..] = g.extent().unwrap();
        let [fx0, fy0, ..] = f.extent().unwrap();
        assert!(close(fx0 - gx0, 920.0 - 748.0) && close(fy0 - gy0, 600.0 - 484.0));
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
        // 6 x 6 samples over [R-215, R-140] x [B-165, B-20], in device px.
        let seen = std::cell::RefCell::new(Vec::new());
        assert!(unlit_ok(true, 400.0, 400.0, 300.0, 2.0, |p| {
            seen.borrow_mut().push(p);
            0.0
        }));
        let s = seen.into_inner();
        assert_eq!(s.len(), 36);
        let xs: Vec<f32> = s.iter().map(|p| p[0]).collect();
        let ys: Vec<f32> = s.iter().map(|p| p[1]).collect();
        assert!((xs.iter().copied().fold(f32::MAX, f32::min) - 2.0 * 185.0).abs() < 1e-3);
        assert!((xs.iter().copied().fold(f32::MIN, f32::max) - 2.0 * 260.0).abs() < 1e-3);
        assert!((ys.iter().copied().fold(f32::MAX, f32::min) - 2.0 * 135.0).abs() < 1e-3);
        assert!((ys.iter().copied().fold(f32::MIN, f32::max) - 2.0 * 280.0).abs() < 1e-3);
    }
}
