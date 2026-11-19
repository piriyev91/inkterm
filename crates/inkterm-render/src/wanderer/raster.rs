//! CPU rasterisation of the wanderer (FR-WAN-6, D189, D190): the [`Figure`](super::Figure) items
//! are stroked with `tiny-skia` under their full transforms and clips into a fixed-size,
//! premultiplied bitmap at the device scale, the thought dots are filled, and the glow is a
//! three-pass box blur of the coverage at alpha 0.4 under the strokes.
//!
//! The bitmap holds white line art only, so every pixel is `(a, a, a, a)`: premultiplied and
//! linear (the alpha is a coverage). Pass B composites it as `paper * (1 - a) + rgb`.

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

use super::{COLOR_ALPHA, Figure, Mat, Paint as ItemPaint, Seg};

/// Content size of the bitmap box (pt): at least 80 x 150, with room for the arm swing and the
/// thought dots.
pub const CONTENT_PT: [f64; 2] = [100.0, 150.0];
/// Glow margin around the content (pt).
pub const MARGIN_PT: f64 = 6.0;
/// Box size in points: the content plus the margin on every side, plus the 6 pt the soles sit
/// below the floor line (their line width and the margin below them need 6 pt).
pub const BOX_PT: [f64; 2] = [
    CONTENT_PT[0] + 2.0 * MARGIN_PT,
    CONTENT_PT[1] + 2.0 * MARGIN_PT + 6.0,
];
/// Floor line above the sheet's bottom edge (pt): the figure origin.
const FLOOR: f64 = 24.0;
/// Glow alpha.
pub const GLOW_ALPHA: f32 = 0.4;
/// Glow box-blur radius (pt) and number of passes.
pub const GLOW_RADIUS_PT: f64 = 2.0;
/// Box-blur passes of the glow.
pub const GLOW_PASSES: usize = 3;
/// Segments per turn of a filled or stroked arc.
const ARC_STEPS_PER_TURN: f64 = 64.0;

/// Box origin in window device px for a figure at `x` (pt, absolute) on a sheet whose bottom edge
/// is `bottom` (pt): the box follows the figure's x and keeps its size.
#[must_use]
pub fn box_origin_px(x: f64, bottom: f64, scale: f64) -> [i32; 2] {
    let ox = ((x - BOX_PT[0] / 2.0) * scale).round();
    let oy = ((bottom - FLOOR - CONTENT_PT[1] - MARGIN_PT) * scale).round();
    [ox as i32, oy as i32]
}

/// Box size in device px at `scale`.
#[must_use]
pub fn box_size_px(scale: f64) -> [u32; 2] {
    [
        (BOX_PT[0] * scale).ceil() as u32,
        (BOX_PT[1] * scale).ceil() as u32,
    ]
}

/// An axis-aligned pixel rectangle `[x0, y0, x1, y1)` inside the box.
pub type Rect = [u32; 4];

fn union(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        (a, b) => a.or(b),
    }
}

/// The rasteriser: one bitmap and its scratch planes, created per appearance and dropped at its
/// end (FR-WAN-8 memory row). Each frame touches only the figure's current tight bounds plus the
/// glow margin (the dirty rectangle) and clears only the previous one; the pixmap, the clip
/// masks and the planes are reused across frames.
pub struct Raster {
    scale: f64,
    w: u32,
    h: u32,
    pix: Pixmap,
    masks: Vec<Mask>,
    /// Blur planes (`alpha * 257`, 0..=65535) and the premultiplied RGBA8 output.
    plane: Vec<u16>,
    tmp: Vec<u16>,
    out: Vec<u8>,
    /// Dirty rectangle of the previous frame (to clear) and the upload rectangle of this one.
    prev: Option<Rect>,
}

impl Raster {
    /// A rasteriser for the device `scale`; `None` for a non-finite or non-positive scale.
    #[must_use]
    pub fn new(scale: f64) -> Option<Self> {
        if !(scale.is_finite() && scale > 0.0) {
            return None;
        }
        let [w, h] = box_size_px(scale);
        let n = (w as usize) * (h as usize);
        Some(Self {
            scale,
            w,
            h,
            pix: Pixmap::new(w, h)?,
            masks: Vec::new(),
            plane: vec![0; n],
            tmp: vec![0; n],
            out: vec![0; n * 4],
            prev: None,
        })
    }

    /// Bitmap size in px.
    #[must_use]
    pub fn size(&self) -> [u32; 2] {
        [self.w, self.h]
    }

    /// Heap bytes held (bitmap, planes, masks, output).
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.pix.data().len()
            + (self.plane.len() + self.tmp.len()) * 2
            + self.out.len()
            + self.masks.iter().map(|m| m.data().len()).sum::<usize>()
    }

    /// The figure's tight bounds in box px: control points under the item transforms, widened by
    /// the round caps, the dots, and the glow reach and anti-aliasing margin.
    fn dirty(&self, fig: &Figure, origin_px: [i32; 2]) -> Option<Rect> {
        let mut b: Option<[f64; 4]> = None;
        let mut add = |p: [f64; 2], pad: f64| {
            let bb = b.get_or_insert([p[0] - pad, p[1] - pad, p[0] + pad, p[1] + pad]);
            bb[0] = bb[0].min(p[0] - pad);
            bb[1] = bb[1].min(p[1] - pad);
            bb[2] = bb[2].max(p[0] + pad);
            bb[3] = bb[3].max(p[1] + pad);
        };
        for it in &fig.items {
            let m = &it.m.0;
            let stretch = (m[0].hypot(m[1])).max(m[2].hypot(m[3]));
            let pad = it.line_width * 0.5 * stretch;
            for seg in &it.path {
                match *seg {
                    Seg::Move(p) | Seg::Line(p) => add(it.m.apply(p), pad),
                    Seg::Quad(c, e) => {
                        add(it.m.apply(c), pad);
                        add(it.m.apply(e), pad);
                    }
                    Seg::Arc { c, r, .. } => {
                        for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                            add(it.m.apply([c[0] + dx * r[0], c[1] + dy * r[1]]), pad);
                        }
                    }
                    Seg::Close => {}
                }
            }
        }
        for d in &fig.dots {
            add(d.centre, d.radius + 1.0);
        }
        let b = b?;
        let reach = (GLOW_RADIUS_PT * self.scale).round().max(1.0) * GLOW_PASSES as f64 + 2.0;
        let (ox, oy) = (f64::from(origin_px[0]), f64::from(origin_px[1]));
        let clamp = |v: f64, hi: u32| v.clamp(0.0, f64::from(hi)) as u32;
        let r = [
            clamp((b[0] * self.scale - ox - reach).floor(), self.w),
            clamp((b[1] * self.scale - oy - reach).floor(), self.h),
            clamp((b[2] * self.scale - ox + reach).ceil(), self.w),
            clamp((b[3] * self.scale - oy + reach).ceil(), self.h),
        ];
        (r[0] < r[2] && r[1] < r[3]).then_some(r)
    }

    /// Renders `fig` with the box origin `origin_px` (window device px) at `opacity` (1.0; the
    /// 150 ms fade-out lowers it). Returns the premultiplied RGBA8 bitmap (`size()`, row-major,
    /// stride `4 * width`) and the rectangle that changed since the previous call (what has to
    /// be uploaded; `None`: nothing changed, the bitmap is and was empty).
    pub fn render(
        &mut self,
        fig: &Figure,
        origin_px: [i32; 2],
        opacity: f32,
    ) -> (&[u8], Option<Rect>) {
        let cur = self.dirty(fig, origin_px);
        // Clear only what the previous frame touched.
        if let Some(r) = self.prev {
            self.clear(r);
        }
        let base = Transform::from_translate(-(origin_px[0] as f32), -(origin_px[1] as f32))
            .pre_scale(self.scale as f32, self.scale as f32);
        let (w, h) = (self.w, self.h);
        while self.masks.len() < fig.clips.len() {
            if let Some(m) = Mask::new(w, h) {
                self.masks.push(m);
            } else {
                break;
            }
        }
        let mut have = vec![false; fig.clips.len()];
        for (k, c) in fig.clips.iter().enumerate() {
            if let (Some(path), Some(m)) = (build(&c.path), self.masks.get_mut(k)) {
                m.clear();
                m.fill_path(&path, FillRule::Winding, true, base.pre_concat(mat(&c.m)));
                have[k] = true;
            }
        }
        for it in &fig.items {
            let Some(path) = build(&it.path) else {
                continue;
            };
            let mask = match it.clip {
                Some(k) if have.get(k).copied().unwrap_or(false) => self.masks.get(k),
                Some(_) => continue,
                None => None,
            };
            let paint = white((COLOR_ALPHA * it.alpha) as f32);
            let ts = base.pre_concat(mat(&it.m));
            match it.paint {
                ItemPaint::Stroke => {
                    let stroke = Stroke {
                        width: it.line_width as f32,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    };
                    self.pix.stroke_path(&path, &paint, &stroke, ts, mask);
                }
                ItemPaint::Fill => {
                    self.pix
                        .fill_path(&path, &paint, FillRule::Winding, ts, mask);
                }
            }
        }
        for d in &fig.dots {
            if let Some(path) = build(&d.path()) {
                let paint = white(d.alpha as f32);
                self.pix
                    .fill_path(&path, &paint, FillRule::Winding, base, None);
            }
        }
        if let Some(r) = cur {
            self.compose(r, (opacity.clamp(0.0, 1.0) * 256.0) as u32);
        }
        let upload = union(self.prev, cur);
        self.prev = cur;
        (&self.out, upload)
    }

    /// Zeroes `r` in the pixmap, the planes and the output.
    fn clear(&mut self, r: Rect) {
        let w = self.w as usize;
        let (x0, x1) = (r[0] as usize, r[2] as usize);
        for y in r[1] as usize..r[3] as usize {
            self.pix.data_mut()[(y * w + x0) * 4..(y * w + x1) * 4].fill(0);
            self.out[(y * w + x0) * 4..(y * w + x1) * 4].fill(0);
            self.plane[y * w + x0..y * w + x1].fill(0);
            self.tmp[y * w + x0..y * w + x1].fill(0);
        }
    }

    /// Glow under the strokes inside `r`: `out = a + glow * (1 - a)` with
    /// `glow = 0.4 * blur(a)`, scaled by `opacity` (0..=256). Integer arithmetic throughout.
    fn compose(&mut self, r: Rect, opacity: u32) {
        let w = self.w as usize;
        let (x0, y0, x1, y1) = (r[0] as usize, r[1] as usize, r[2] as usize, r[3] as usize);
        for y in y0..y1 {
            let src = &self.pix.data()[(y * w + x0) * 4..(y * w + x1) * 4];
            for (p, px) in self.plane[y * w + x0..y * w + x1]
                .iter_mut()
                .zip(src.as_chunks::<4>().0)
            {
                *p = u16::from(px[3]) * 257;
            }
        }
        let rad = (GLOW_RADIUS_PT * self.scale).round().max(1.0) as usize;
        for _ in 0..GLOW_PASSES {
            blur_rows(&self.plane, &mut self.tmp, w, r, rad);
            blur_cols(&self.tmp, &mut self.plane, w, r, rad);
        }
        for y in y0..y1 {
            let src = &self.pix.data()[(y * w + x0) * 4..(y * w + x1) * 4];
            let dst = &mut self.out[(y * w + x0) * 4..(y * w + x1) * 4];
            let glow = &self.plane[y * w + x0..y * w + x1];
            for ((o, px), g) in dst
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<4>().0)
                .zip(glow)
            {
                let a = u32::from(px[3]);
                let g8 = (u32::from(*g) + 128) >> 8;
                let gl = (g8 * 102 + 127) / 255;
                let v = a + (gl * (255 - a) + 127) / 255;
                o.fill(((v * opacity + 128) >> 8).min(255) as u8);
            }
        }
    }
}

fn white(alpha: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba(1.0, 1.0, 1.0, alpha.clamp(0.0, 1.0)).unwrap_or(Color::WHITE));
    p.anti_alias = true;
    p
}

fn mat(m: &Mat) -> Transform {
    let a = &m.0;
    Transform::from_row(
        a[0] as f32,
        a[1] as f32,
        a[2] as f32,
        a[3] as f32,
        a[4] as f32,
        a[5] as f32,
    )
}

/// The figure path as a tiny-skia path (arcs flattened finely; the rest exact).
fn build(segs: &[Seg]) -> Option<Path> {
    let mut b = PathBuilder::new();
    let mut open = false;
    let f = |p: [f64; 2]| (p[0] as f32, p[1] as f32);
    for seg in segs {
        match *seg {
            Seg::Move(p) => {
                let (x, y) = f(p);
                b.move_to(x, y);
                open = true;
            }
            Seg::Line(p) => {
                let (x, y) = f(p);
                if open {
                    b.line_to(x, y);
                } else {
                    b.move_to(x, y);
                    open = true;
                }
            }
            Seg::Quad(c, e) => {
                let ((cx, cy), (x, y)) = (f(c), f(e));
                if !open {
                    b.move_to(cx, cy);
                    open = true;
                }
                b.quad_to(cx, cy, x, y);
            }
            Seg::Arc { c, r, a0, a1 } => {
                let sweep = (a1 - a0).min(std::f64::consts::TAU);
                let n = ((sweep / std::f64::consts::TAU * ARC_STEPS_PER_TURN).ceil() as u32).max(1);
                for i in 0..=n {
                    let a = a0 + sweep * f64::from(i) / f64::from(n);
                    let (x, y) = f([c[0] + r[0] * a.cos(), c[1] + r[1] * a.sin()]);
                    if open {
                        b.line_to(x, y);
                    } else {
                        b.move_to(x, y);
                        open = true;
                    }
                }
            }
            Seg::Close => {
                // Differs from the canvas: after `closePath` a canvas `lineTo` continues from the
                // subpath's start point, here the next `Line` starts a new subpath at its own
                // point. No path of the prototype's `drawMan` hits this (a `Close` is always
                // followed by `Move` or the end of the path).
                b.close();
                open = false;
            }
        }
    }
    b.finish()
}

/// Box blur along the rows of `r` (window `2 rad + 1`, zero outside `r`, integer sliding sum).
fn blur_rows(src: &[u16], dst: &mut [u16], w: usize, r: Rect, rad: usize) {
    let (x0, x1) = (r[0] as usize, r[2] as usize);
    let recip = 65_536 / (2 * rad as u32 + 1);
    for y in r[1] as usize..r[3] as usize {
        let row = &src[y * w + x0..y * w + x1];
        let out = &mut dst[y * w + x0..y * w + x1];
        let n = row.len();
        let mut sum: u32 = row.iter().take(rad).map(|&v| u32::from(v)).sum();
        for x in 0..n {
            if x + rad < n {
                sum += u32::from(row[x + rad]);
            }
            if x > rad {
                sum -= u32::from(row[x - rad - 1]);
            }
            out[x] = ((sum * recip + 32_768) >> 16).min(65_535) as u16;
        }
    }
}

/// Box blur along the columns of `r` (the same window), a running sum per column.
fn blur_cols(src: &[u16], dst: &mut [u16], w: usize, r: Rect, rad: usize) {
    let (x0, x1) = (r[0] as usize, r[2] as usize);
    let (y0, y1) = (r[1] as usize, r[3] as usize);
    let recip = 65_536 / (2 * rad as u32 + 1);
    let mut sum = vec![0u32; x1 - x0];
    for y in y0..(y0 + rad).min(y1) {
        for (s, &v) in sum.iter_mut().zip(&src[y * w + x0..y * w + x1]) {
            *s += u32::from(v);
        }
    }
    for y in y0..y1 {
        if y + rad < y1 {
            for (s, &v) in sum
                .iter_mut()
                .zip(&src[(y + rad) * w + x0..(y + rad) * w + x1])
            {
                *s += u32::from(v);
            }
        }
        if y > y0 + rad {
            let yy = y - rad - 1;
            for (s, &v) in sum.iter_mut().zip(&src[yy * w + x0..yy * w + x1]) {
                *s -= u32::from(v);
            }
        }
        for (d, &s) in dst[y * w + x0..y * w + x1].iter_mut().zip(&sum) {
            *d = ((s * recip + 32_768) >> 16).min(65_535) as u16;
        }
    }
}
