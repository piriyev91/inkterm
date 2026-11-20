//! The Lottie layer (M9 `WP1d`, `docs/specs/lottie.md` FR-LOT-1, FR-LOT-9, `docs/specs/result-mark.md`
//! FR-MARK-4/5): `velato` parses a clip and evaluates it at a frame, and [`Flattener`] is the
//! flattening `velato::RenderSink` that turns every shape it is handed into the geometry of the GPU
//! stroke layer ([`FigureGeometry`]): strokes as capsules (one source-over instanced draw per stroke
//! shape, round caps and joins always), fills as non-zero stencil fans ([`FanBuilder`]). No CPU
//! raster and no second renderer.
//!
//! Sink rules (FR-LOT-1, velato 0.12.0):
//! - the composition rectangle that `Renderer::append` pushes first is ignored (the actor box
//!   scissor replaces it); any other clip, any `push_layer` and any `draw_image` is counted in
//!   [`Anomalies`] (the shipped files never trigger one, `lottie_features`);
//! - trim paths are applied by velato before the sink sees the path; expressions are not
//!   evaluated (no shipped file carries one);
//! - strokes must be opaque (D248): a stroke whose brush opacity is below 1 is counted;
//! - flattening is `kurbo::flatten` with a fixed tolerance of [`TOLERANCE_PX`] device px, applied
//!   after the transform, so a frame is a pure function of (clip, frame, [`Place`], mode).
//!
//! Two colour modes (D242): [`ColourMode::Own`] keeps the clip's colours (sRGB to linear, D235);
//! [`ColourMode::Tones`] maps every colour to one of three opaque grey tones by relative luminance
//! (FR-LOT-3, D218, D243). A gradient counts as the mean of its stops (taken in linear light).
//!
//! The two mark clips ship embedded ([`MARK_OK_JSON`], [`MARK_FAIL_JSON`]) and are parsed once per
//! process on first use ([`mark_ok`], [`mark_fail`]); nothing is read from disk or the network.

use std::hash::Hasher;
use std::sync::OnceLock;

use kurbo::{Affine, PathEl, Shape};
use velato::model::ImageAsset;
use velato::{Composition, RenderSink, Renderer};

use crate::fxhash::FxHasher;
use crate::stroke::{Draw, FanBuilder, FigureGeometry, Paint, Seg};

/// Flattening tolerance in device px (FR-LOT-1).
pub const TOLERANCE_PX: f64 = 0.15;

/// The shipped OK mark clip (`assets/lottie/mark-ok.json`, byte-identical to `like button.json`).
pub const MARK_OK_JSON: &[u8] = include_bytes!("../../../assets/lottie/mark-ok.json");
/// The shipped failure mark clip (`assets/lottie/mark-fail.json`, baked, D246).
pub const MARK_FAIL_JSON: &[u8] = include_bytes!("../../../assets/lottie/mark-fail.json");

/// Why a clip did not load.
#[derive(Debug, thiserror::Error)]
pub enum LottieError {
    /// velato could not parse the file.
    #[error("{0}")]
    Parse(#[from] velato::Error),
    /// The clip uses raster images (FR-LOT-1: never in a shipped file).
    #[error("the clip carries raster images")]
    Images,
    /// velato cannot import the clip (it panicked on an unsupported construct).
    #[error("velato cannot import the clip")]
    Unsupported,
    /// The clip has no frames or no size.
    #[error("the clip has no frames or an empty artboard")]
    Empty,
}

/// A parsed clip.
pub struct Clip {
    comp: Composition,
    rotations_inserted: usize,
}

impl Clip {
    /// Parses a Lottie file.
    ///
    /// Only parsing is guarded: `catch_unwind` covers `Composition::from_json`, where velato
    /// 0.12.0 can still panic (`todo!`) on a construct it does not import. [`Renderer::append`]
    /// (the per-frame evaluation in [`Flattener`]) is not guarded; the embedded clips are swept at
    /// every whole and half frame in both colour modes by the `lottie_features` test.
    ///
    /// A caught panic still writes one record through the app's panic hook
    /// (`inkterm-app` `logging.rs`), then returns [`LottieError::Unsupported`].
    /// [`normalise_rotation`] inserts the missing `r` that triggers the known `todo!`, but a 3D
    /// layer fails to load with [`LottieError::Parse`] or [`LottieError::Unsupported`]; for some 3D
    /// layers a caught velato panic (one panic-hook record) is possible.
    ///
    /// # Errors
    /// [`LottieError`] for malformed JSON, raster images or an empty composition.
    pub fn parse(bytes: &[u8]) -> Result<Self, LottieError> {
        let mut json: serde_json::Value =
            serde_json::from_slice(bytes).map_err(velato::Error::from)?;
        let rotations_inserted = normalise_rotation(&mut json);
        // velato 0.12.0 still panics (`todo!`) on other constructs it does not import; a panic
        // must never take the app down (parsing only, see the doc above).
        let comp = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            Composition::from_json(json)
        }))
        .map_err(|_| LottieError::Unsupported)??;
        if !comp.images.is_empty() {
            return Err(LottieError::Images);
        }
        if comp.frames.end <= comp.frames.start
            || comp.frame_rate <= 0.0
            || comp.width == 0
            || comp.height == 0
        {
            return Err(LottieError::Empty);
        }
        Ok(Self {
            comp,
            rotations_inserted,
        })
    }

    /// How many layer transforms had no rotation `r` and got `r = 0` inserted at parse (D265).
    #[must_use]
    pub fn rotations_inserted(&self) -> usize {
        self.rotations_inserted
    }

    /// Frames per second.
    #[must_use]
    pub fn frame_rate(&self) -> f64 {
        self.comp.frame_rate
    }

    /// First frame (`ip`).
    #[must_use]
    pub fn in_frame(&self) -> f64 {
        self.comp.frames.start
    }

    /// One past the last frame (`op`).
    #[must_use]
    pub fn out_frame(&self) -> f64 {
        self.comp.frames.end
    }

    /// The last frame inside the clip, `op - 1` (the final pose, FR-MARK-6).
    #[must_use]
    pub fn last_frame(&self) -> f64 {
        self.comp.frames.end - 1.0
    }

    /// Length in seconds, `(op - ip) / fr`.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        (self.comp.frames.end - self.comp.frames.start) / self.comp.frame_rate
    }

    /// Artboard size in composition units.
    #[must_use]
    pub fn size(&self) -> [f64; 2] {
        [self.comp.width as f64, self.comp.height as f64]
    }

    /// The composition frame at `t` seconds after the start: `ip + t x fr`, clamped to the last
    /// frame (`min(t x fr, op - 1)`, FR-MARK-6) and not below the first.
    #[must_use]
    pub fn frame_at(&self, t: f64) -> f64 {
        (self.comp.frames.start + t.max(0.0) * self.comp.frame_rate)
            .min(self.last_frame())
            .max(self.comp.frames.start)
    }
}

/// In-memory normalisation at load (D265): velato 0.12.0 panics on a layer transform without `r`
/// (rotation is optional in Lottie, default 0), so every layer of the composition and of its
/// precomps gets `r = 0` inserted. A 3D layer (its `ks` has `rx`, `ry` or `rz`) is left alone, so
/// its rotation is never silently dropped: a 3D layer fails to load with [`LottieError::Parse`] or
/// [`LottieError::Unsupported`]; for some 3D layers a caught velato panic (one panic-hook record)
/// is possible. The shipped file stays byte-identical. Returns the number of insertions.
///
/// Public only for the integration tests (`lottie_sources_parse`).
#[doc(hidden)]
pub fn normalise_rotation(json: &mut serde_json::Value) -> usize {
    fn layers(list: Option<&mut Vec<serde_json::Value>>) -> usize {
        let mut n = 0;
        for l in list.into_iter().flatten() {
            if let Some(ks) = l.get_mut("ks").and_then(serde_json::Value::as_object_mut)
                && !ks.contains_key("r")
                && !["rx", "ry", "rz"].iter().any(|k| ks.contains_key(*k))
            {
                ks.insert("r".into(), serde_json::json!({"a": 0, "k": 0}));
                n += 1;
            }
        }
        n
    }
    let mut n = layers(
        json.get_mut("layers")
            .and_then(serde_json::Value::as_array_mut),
    );
    for a in json
        .get_mut("assets")
        .and_then(serde_json::Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        n += layers(
            a.get_mut("layers")
                .and_then(serde_json::Value::as_array_mut),
        );
    }
    n
}

static MARK_OK: OnceLock<Option<Clip>> = OnceLock::new();
static MARK_FAIL: OnceLock<Option<Clip>> = OnceLock::new();

/// The OK mark clip, parsed once on first use; `None` only if the embedded file were broken
/// (`lottie_features` asserts it parses).
#[must_use]
pub fn mark_ok() -> Option<&'static Clip> {
    MARK_OK
        .get_or_init(|| Clip::parse(MARK_OK_JSON).ok())
        .as_ref()
}

/// The failure mark clip, parsed once on first use.
#[must_use]
pub fn mark_fail() -> Option<&'static Clip> {
    MARK_FAIL
        .get_or_init(|| Clip::parse(MARK_FAIL_JSON).ok())
        .as_ref()
}

/// How colours leave the sink (D242).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourMode {
    /// The clip's own colours, sRGB converted to linear (the M9 mark clips, D235).
    Own,
    /// Opaque grey tones by relative luminance (the M10 corner actors, FR-LOT-3).
    Tones,
}

/// Composition units to region px: `p' = scale x p + offset`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub scale: f64,
    pub offset: [f64; 2],
}

impl Place {
    /// Composition units unchanged.
    pub const IDENTITY: Place = Place {
        scale: 1.0,
        offset: [0.0, 0.0],
    };

    /// The place that draws `rect` (`[x0, y0, x1, y1]` in composition units) `height_px` tall with
    /// its top-left corner at `origin` (region px), aspect kept.
    #[must_use]
    pub fn fit(rect: [f64; 4], height_px: f64, origin: [f64; 2]) -> Self {
        let h = (rect[3] - rect[1]).max(f64::EPSILON);
        let scale = height_px / h;
        Place {
            scale,
            offset: [origin[0] - rect[0] * scale, origin[1] - rect[1] * scale],
        }
    }

    fn affine(&self) -> Affine {
        Affine::new([
            self.scale,
            0.0,
            0.0,
            self.scale,
            self.offset[0],
            self.offset[1],
        ])
    }
}

/// What the sink saw that the shipped files must never produce (`lottie_features`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Anomalies {
    /// Clips pushed after the top-level composition clip.
    pub extra_clips: u32,
    /// `push_layer` calls (masks, mattes, repeaters).
    pub layers: u32,
    /// `draw_image` calls.
    pub images: u32,
    /// Strokes drawn with an opacity below 1 (D248).
    pub translucent_strokes: u32,
    /// Draws with an image brush (not supported, nothing drawn).
    pub image_brushes: u32,
}

impl Anomalies {
    /// Nothing out of the ordinary happened.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        *self == Anomalies::default()
    }
}

/// One flattened frame.
#[derive(Debug, Clone)]
pub struct Frame {
    pub geometry: FigureGeometry,
    pub anomalies: Anomalies,
}

/// One draw as the sink received it, for bounds measurement (composition units, `Place::IDENTITY`).
/// Tooling and test helper (see [`measure_bounds`]); the app never records a trace.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Traced {
    /// Index of the top-level layer the draw belongs to.
    pub layer: usize,
    /// Brush opacity after layer, group and paint opacity (not the parent layers').
    pub alpha: f32,
    /// Bounding box of the drawn pixels, strokes widened by half their width.
    pub bbox: [f64; 4],
}

/// The flattening sink plus the velato renderer it drives. Keep one per window: the velato
/// renderer (and its internal buffers) is reused between frames.
pub struct Flattener {
    renderer: Renderer,
    tolerance: f64,
}

impl Default for Flattener {
    fn default() -> Self {
        Self::new()
    }
}

impl Flattener {
    /// A flattener with the fixed device-px tolerance.
    #[must_use]
    pub fn new() -> Self {
        Self {
            renderer: Renderer::new(),
            tolerance: TOLERANCE_PX,
        }
    }

    /// A flattener with another tolerance (bounds measurement works in composition units).
    /// Tooling and test helper; the app uses [`Flattener::new`].
    #[must_use]
    pub fn with_tolerance(tolerance: f64) -> Self {
        Self {
            renderer: Renderer::new(),
            tolerance,
        }
    }

    /// Evaluates `clip` at composition `frame` and flattens it into stroke-layer geometry.
    pub fn flatten(&mut self, clip: &Clip, frame: f64, place: Place, mode: ColourMode) -> Frame {
        self.run(clip, frame, place, mode, None)
    }

    /// As [`Flattener::flatten`], also recording every draw in `trace`. Tooling and test helper
    /// (bounds measurement); the app uses [`Flattener::flatten`].
    pub fn flatten_traced(
        &mut self,
        clip: &Clip,
        frame: f64,
        place: Place,
        mode: ColourMode,
        trace: &mut Vec<Traced>,
    ) -> Frame {
        self.run(clip, frame, place, mode, Some(trace))
    }

    fn run(
        &mut self,
        clip: &Clip,
        frame: f64,
        place: Place,
        mode: ColourMode,
        trace: Option<&mut Vec<Traced>>,
    ) -> Frame {
        let mut sink = Sink {
            mode,
            tolerance: self.tolerance,
            draws: Vec::new(),
            anomalies: Anomalies::default(),
            clips: 0,
            depth: 0,
            layer: 0,
            trace,
        };
        self.renderer
            .append(&clip.comp, frame, place.affine(), 1.0, &mut sink);
        Frame {
            geometry: FigureGeometry {
                capsules: Vec::new(),
                draws: sink.draws,
                glow: 0.0,
                radius_px: 0.0,
            },
            anomalies: sink.anomalies,
        }
    }
}

struct Sink<'a> {
    mode: ColourMode,
    tolerance: f64,
    draws: Vec<Draw>,
    anomalies: Anomalies,
    clips: u32,
    /// Nesting of `begin_layer_group` (precomps nest).
    depth: usize,
    /// Index of the current top-level layer.
    layer: usize,
    trace: Option<&'a mut Vec<Traced>>,
}

impl RenderSink for Sink<'_> {
    fn push_layer(
        &mut self,
        _blend: impl Into<peniko::BlendMode>,
        _alpha: f32,
        _transform: Affine,
        _shape: &impl Shape,
    ) {
        self.anomalies.layers += 1;
    }

    fn push_clip_layer(&mut self, _transform: Affine, _shape: &impl Shape) {
        // The first clip is the composition rectangle of `Renderer::append`: ignored.
        self.clips += 1;
        if self.clips > 1 {
            self.anomalies.extra_clips += 1;
        }
    }

    fn pop_layer(&mut self) {}

    fn draw(
        &mut self,
        stroke: Option<&kurbo::Stroke>,
        transform: Affine,
        brush: &peniko::Brush,
        shape: &impl Shape,
    ) {
        let Some((rgb, opacity)) = self.colour(brush) else {
            self.anomalies.image_brushes += 1;
            return;
        };
        if opacity <= 0.0 {
            return;
        }
        let paint = Paint { rgb, opacity };
        let tol = self.tolerance;
        let flat = flat_path(shape, transform, tol);
        let draw = if let Some(st) = stroke {
            if opacity < OPAQUE {
                self.anomalies.translucent_strokes += 1;
            }
            let [a, b, c, d, ..] = transform.as_coeffs();
            let mean = f64::midpoint(a.hypot(b), c.hypot(d));
            let hw = (st.width * mean * 0.5) as f32;
            let segs = stroke_segs(&flat, hw);
            self.trace_draw(opacity, &flat, f64::from(hw), true);
            Draw::Stroke { segs, paint }
        } else {
            let points = fill_points(&flat);
            self.trace_draw(opacity, &flat, 0.0, false);
            Draw::Fill { points, paint }
        };
        if draw.counts().draws > 0 {
            self.draws.push(draw);
        }
    }

    fn draw_image(&mut self, _image: &ImageAsset, _transform: Affine, _alpha: f64) {
        self.anomalies.images += 1;
    }

    fn begin_layer_group(&mut self, _name: &str, index: usize) {
        if self.depth == 0 {
            self.layer = index;
        }
        self.depth += 1;
    }

    fn end_layer_group(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
}

/// Opacity from which a stroke counts as opaque (rounding of `alpha x 100 / 100`).
const OPAQUE: f32 = 0.9999;

impl Sink<'_> {
    /// Linear RGB and opacity of a brush in this sink's colour mode; `None` for an image brush.
    fn colour(&self, brush: &peniko::Brush) -> Option<([f32; 3], f32)> {
        let (lin, alpha) = match brush {
            peniko::Brush::Solid(c) => {
                let [r, g, b, a] = c.components;
                ([srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b)], a)
            }
            peniko::Brush::Gradient(g) => {
                let n = g.stops.len().max(1) as f32;
                let mut sum = [0.0f32; 4];
                for s in g.stops.iter() {
                    let [r, gg, b, a] = s.color.to_alpha_color::<peniko::color::Srgb>().components;
                    sum[0] += srgb_to_linear(r);
                    sum[1] += srgb_to_linear(gg);
                    sum[2] += srgb_to_linear(b);
                    sum[3] += a;
                }
                ([sum[0] / n, sum[1] / n, sum[2] / n], sum[3] / n)
            }
            peniko::Brush::Image(_) => return None,
        };
        let rgb = match self.mode {
            ColourMode::Own => lin,
            ColourMode::Tones => {
                let v = tone_linear(luminance(lin));
                [v; 3]
            }
        };
        Some((rgb, alpha.clamp(0.0, 1.0)))
    }

    fn trace_draw(&mut self, alpha: f32, flat: &[Flat], hw: f64, stroke: bool) {
        let Some(trace) = self.trace.as_deref_mut() else {
            return;
        };
        let mut bb = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for f in flat {
            let p = match f {
                Flat::Move(p) | Flat::Line(p) => *p,
                Flat::Close => continue,
            };
            bb = [
                bb[0].min(p[0]),
                bb[1].min(p[1]),
                bb[2].max(p[0]),
                bb[3].max(p[1]),
            ];
        }
        if bb[0] > bb[2] {
            return;
        }
        let g = if stroke { hw } else { 0.0 };
        trace.push(Traced {
            layer: self.layer,
            alpha,
            bbox: [bb[0] - g, bb[1] - g, bb[2] + g, bb[3] + g],
        });
    }
}

/// A flattened path element in device px (f64 for the bounds measurement).
#[derive(Debug, Clone, Copy)]
enum Flat {
    Move([f64; 2]),
    Line([f64; 2]),
    Close,
}

/// The shape's path under `transform`, flattened to lines with `tolerance`.
fn flat_path(shape: &impl Shape, transform: Affine, tolerance: f64) -> Vec<Flat> {
    let mut out = Vec::new();
    let els = shape.path_elements(0.1).map(|e| transform * e);
    kurbo::flatten(els, tolerance, |e| match e {
        PathEl::MoveTo(p) => out.push(Flat::Move([p.x, p.y])),
        PathEl::LineTo(p) => out.push(Flat::Line([p.x, p.y])),
        PathEl::ClosePath => out.push(Flat::Close),
        // `flatten` emits lines only.
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    out
}

/// Exactly equal points (a zero-length segment adds nothing).
fn same(a: [f32; 2], b: [f32; 2]) -> bool {
    a[0].to_bits() == b[0].to_bits() && a[1].to_bits() == b[1].to_bits()
}

fn px(p: [f64; 2]) -> [f32; 2] {
    [p[0] as f32, p[1] as f32]
}

/// Round-capped capsules for every segment of every subpath (a closed subpath adds its closing
/// segment). Zero-length segments add nothing: the round caps of their neighbours cover the point.
/// A subpath whose points are all equal (a round-capped dot) emits one zero-length capsule, so the
/// dot is still drawn.
fn stroke_segs(flat: &[Flat], hw: f32) -> Vec<Seg> {
    let mut segs = Vec::new();
    let mut start = [0.0f64; 2];
    let mut cur = [0.0f64; 2];
    // Whether the current subpath had a Line or Close, and whether one of them emitted a capsule.
    let (mut had_segment, mut emitted) = (false, false);
    let capsule = |a: [f32; 2], b: [f32; 2]| Seg {
        a,
        b,
        hw,
        alpha: 1.0,
    };
    for f in flat {
        let (from, to) = match *f {
            Flat::Move(p) => {
                if had_segment && !emitted {
                    segs.push(capsule(px(start), px(start)));
                }
                (had_segment, emitted) = (false, false);
                start = p;
                cur = p;
                continue;
            }
            Flat::Line(p) => (cur, p),
            Flat::Close => (cur, start),
        };
        had_segment = true;
        let (a, b) = (px(from), px(to));
        if !same(a, b) {
            segs.push(capsule(a, b));
            emitted = true;
        }
        cur = to;
    }
    if had_segment && !emitted {
        segs.push(capsule(px(start), px(start)));
    }
    segs
}

/// The fan of a fill: all subpaths in one non-zero compound path (`FanBuilder`).
fn fill_points(flat: &[Flat]) -> Vec<[f32; 2]> {
    let mut b = FanBuilder::new();
    let mut last: Option<[f32; 2]> = None;
    for f in flat {
        match *f {
            Flat::Move(p) => {
                let p = px(p);
                b.move_to(p);
                last = Some(p);
            }
            Flat::Line(p) => {
                let p = px(p);
                if last != Some(p) {
                    b.line_to(p);
                    last = Some(p);
                }
            }
            Flat::Close => {
                b.close();
                last = None;
            }
        }
    }
    b.finish()
}

// ---- colour ------------------------------------------------------------------------------

/// sRGB-encoded 0..1 to linear.
#[must_use]
pub fn srgb_to_linear(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Relative luminance of linear RGB.
#[must_use]
pub fn luminance(lin: [f32; 3]) -> f32 {
    0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2]
}

/// The tone of FR-LOT-3 for a relative luminance `y`, converted from its sRGB value to linear
/// (D243): `y >= 0.60` 0.94, `0.25 <= y < 0.60` 0.62, below 0.30.
#[must_use]
pub fn tone_linear(y: f32) -> f32 {
    let srgb = if y >= 0.60 {
        0.94
    } else if y >= 0.25 {
        0.62
    } else {
        0.30
    };
    srgb_to_linear(srgb)
}

// ---- bounds (FR-MARK-3, D237) -------------------------------------------------------------

/// The two rectangles recorded per clip (`tests/data/lottie_bounds.json`), composition units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Union over all frames of the layers whose effective opacity at the final pose is at least
    /// 0.5 (a layer that fades away, like the fail clip's pulse ring, is left out; so are null
    /// layers).
    pub visible: [f64; 4],
    /// Union over all frames of every drawn layer.
    pub drawing: [f64; 4],
}

impl Bounds {
    /// Drawing box height over visible bounds height (`k`, FR-MARK-3).
    #[must_use]
    pub fn k(&self) -> f64 {
        (self.drawing[3] - self.drawing[1]) / (self.visible[3] - self.visible[1])
    }
}

fn union(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

const EMPTY: [f64; 4] = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];

/// Measures the recorded bounds of `clip` over every whole composition frame `ip..op`, in
/// composition units. `None` when nothing is drawn. Tooling and test helper (it regenerates
/// `tests/data/lottie_bounds.json`); the app does not call it.
#[must_use]
pub fn measure_bounds(clip: &Clip) -> Option<Bounds> {
    let mut fl = Flattener::with_tolerance(0.05);
    let (ip, op) = (clip.in_frame(), clip.out_frame());
    let mut trace = Vec::new();
    // The layers visible at the final pose.
    fl.flatten_traced(
        clip,
        clip.last_frame(),
        Place::IDENTITY,
        ColourMode::Own,
        &mut trace,
    );
    let mut visible_layers: Vec<usize> = trace
        .iter()
        .filter(|t| t.alpha >= 0.5)
        .map(|t| t.layer)
        .collect();
    visible_layers.sort_unstable();
    visible_layers.dedup();
    let (mut visible, mut drawing) = (EMPTY, EMPTY);
    let mut f = ip;
    while f < op {
        trace.clear();
        fl.flatten_traced(clip, f, Place::IDENTITY, ColourMode::Own, &mut trace);
        for t in &trace {
            drawing = union(drawing, t.bbox);
            if visible_layers.binary_search(&t.layer).is_ok() {
                visible = union(visible, t.bbox);
            }
        }
        f += 1.0;
    }
    (drawing[0] <= drawing[2] && visible[0] <= visible[2]).then_some(Bounds { visible, drawing })
}

// ---- determinism (FR-LOT-9) ----------------------------------------------------------------

/// A hash of the flattened geometry (counts and the bits of every coordinate and colour), for the
/// `lottie_frames` / `mark_clips` snapshots. Deterministic for a given frame, place and mode.
#[must_use]
pub fn geometry_hash(g: &FigureGeometry) -> u64 {
    let mut h = FxHasher::default();
    let f = |h: &mut FxHasher, v: f32| h.write_u32(v.to_bits());
    h.write_usize(g.capsules.len());
    for s in &g.capsules {
        for v in [s.a[0], s.a[1], s.b[0], s.b[1], s.hw, s.alpha] {
            f(&mut h, v);
        }
    }
    h.write_usize(g.draws.len());
    for d in &g.draws {
        match d {
            Draw::Fill { points, paint } => {
                h.write_u8(1);
                h.write_usize(points.len());
                for p in points {
                    f(&mut h, p[0]);
                    f(&mut h, p[1]);
                }
                for v in [paint.rgb[0], paint.rgb[1], paint.rgb[2], paint.opacity] {
                    f(&mut h, v);
                }
            }
            Draw::Stroke { segs, paint } => {
                h.write_u8(2);
                h.write_usize(segs.len());
                for s in segs {
                    for v in [s.a[0], s.a[1], s.b[0], s.b[1], s.hw, s.alpha] {
                        f(&mut h, v);
                    }
                }
                for v in [paint.rgb[0], paint.rgb[1], paint.rgb[2], paint.opacity] {
                    f(&mut h, v);
                }
            }
        }
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_follow_the_luminance_tiers() {
        let lin = |s: f32| srgb_to_linear(s);
        assert!((tone_linear(0.9) - lin(0.94)).abs() < 1e-6);
        assert!((tone_linear(0.60) - lin(0.94)).abs() < 1e-6);
        assert!((tone_linear(0.59) - lin(0.62)).abs() < 1e-6);
        assert!((tone_linear(0.25) - lin(0.62)).abs() < 1e-6);
        assert!((tone_linear(0.24) - lin(0.30)).abs() < 1e-6);
        // 0.869 / 0.343 / 0.073 linear (D243)
        assert!((lin(0.94) - 0.869).abs() < 1e-3);
        assert!((lin(0.62) - 0.343).abs() < 1e-3);
        assert!((lin(0.30) - 0.073).abs() < 1e-3);
    }

    #[test]
    fn place_fit_maps_the_rect() {
        let p = Place::fit([10.0, 20.0, 30.0, 60.0], 80.0, [5.0, 7.0]);
        assert!((p.scale - 2.0).abs() < 1e-12);
        assert!((p.scale * 10.0 + p.offset[0] - 5.0).abs() < 1e-9);
        assert!((p.scale * 60.0 + p.offset[1] - 87.0).abs() < 1e-9);
    }

    #[test]
    fn embedded_marks_parse() {
        assert!(mark_ok().is_some());
        assert!(mark_fail().is_some());
    }

    #[test]
    fn rotation_is_inserted_but_never_into_a_3d_layer() {
        let mut v = serde_json::json!({
            "layers": [
                {"ks": {"o": {"a": 0, "k": 100}}},
                {"ks": {"rx": {"a": 0, "k": 10}}},
                {"ks": {"rz": {"a": 0, "k": 10}, "ry": {"a": 0, "k": 1}}},
                {"ks": {"r": {"a": 0, "k": 5}}}
            ],
            "assets": [{"layers": [{"ks": {}}, {"ks": {"ry": {"a": 0, "k": 1}}}]}]
        });
        assert_eq!(normalise_rotation(&mut v), 2);
        assert_eq!(v["layers"][0]["ks"]["r"]["k"], 0);
        assert!(v["layers"][1]["ks"].get("r").is_none());
        assert!(v["layers"][2]["ks"].get("r").is_none());
        assert_eq!(v["layers"][3]["ks"]["r"]["k"], 5);
        assert_eq!(v["assets"][0]["layers"][0]["ks"]["r"]["k"], 0);
        assert!(v["assets"][0]["layers"][1]["ks"].get("r").is_none());
    }

    #[test]
    fn a_dot_subpath_emits_one_zero_length_capsule() {
        let p = |x: f64, y: f64| [x, y];
        // Move + Line to the same point, and Move + Close: dots; a plain Move: nothing.
        let flat = [
            Flat::Move(p(3.0, 4.0)),
            Flat::Line(p(3.0, 4.0)),
            Flat::Move(p(9.0, 9.0)),
            Flat::Close,
            Flat::Move(p(20.0, 20.0)),
            Flat::Move(p(1.0, 1.0)),
            Flat::Line(p(5.0, 1.0)),
        ];
        let segs = stroke_segs(&flat, 2.0);
        assert_eq!(segs.len(), 3, "{segs:?}");
        assert_eq!((segs[0].a, segs[0].b), ([3.0, 4.0], [3.0, 4.0]));
        assert_eq!((segs[1].a, segs[1].b), ([9.0, 9.0], [9.0, 9.0]));
        assert_eq!((segs[2].a, segs[2].b), ([1.0, 1.0], [5.0, 1.0]));
        assert!(
            segs.iter()
                .all(|s| (s.hw - 2.0).abs() < 1e-6 && (s.alpha - 1.0).abs() < 1e-6)
        );
    }
}
