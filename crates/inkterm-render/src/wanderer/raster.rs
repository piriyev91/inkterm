//! CPU rasterisation of the wanderer (FR-WAN-6): the [`Figure`] shapes are filled
//! and stroked with `tiny-skia` under their full transforms into a fixed-size bitmap box at the
//! device scale that follows him ([`super::BOX_PT`]); everything outside the box is clipped.
//!
//! The figure is in full colour: the sRGB colours of the prototype are converted to linear light
//! before they are painted, so the bitmap is premultiplied LINEAR RGBA8, as pass B composites it
//! (`paper * (1 - a) + rgb`, unlit). No glow.

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

use super::{BOX_PT, Figure, Mat, Paint as ShapePaint, Seg};

/// Segments per turn of a filled or stroked arc.
const ARC_STEPS_PER_TURN: f64 = 64.0;
/// Anti-aliasing reach around the shapes' bounds (px).
const AA_PX: f64 = 2.0;

/// Box origin in window device px for the box's top-left `box_pt` (pt, window): rounded to whole
/// pixels; the box keeps its size.
#[must_use]
pub fn box_origin_px(box_pt: [f64; 2], scale: f64) -> [i32; 2] {
    [
        (box_pt[0] * scale).round() as i32,
        (box_pt[1] * scale).round() as i32,
    ]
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

/// The silhouette of a rendered frame as the weather meets it: for every device-pixel column,
/// the first and the last row his body covers (window px). A coarse outline: what lies between
/// the two rows of a column counts as him (a flake does not fall between his arm and his
/// coat). The floor shadow and the glow are too faint to count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outline {
    /// Window px of the first column.
    pub x0: i32,
    /// Per column: the top row and the row below the last one, `None` where he is not.
    pub cols: Vec<Option<[i32; 2]>>,
}

/// Alpha from which a pixel is part of him (the shadow is at most 0.32 opaque).
const BODY_ALPHA: u8 = 128;

impl Outline {
    /// The outline of the bitmap `rgba` (`size` px, stride `4 * width`) drawn with its box at
    /// `origin` (window px), over the window px columns `[span[0], span[1])` only (the span of
    /// his body: the snow he threw up lies outside it).
    #[must_use]
    pub fn of(rgba: &[u8], size: [u32; 2], origin: [i32; 2], span: [i32; 2]) -> Self {
        let (w, h) = (size[0] as usize, size[1] as usize);
        if rgba.len() != w * h * 4 {
            return Self::default();
        }
        let wide = i32::try_from(size[0]).unwrap_or(i32::MAX);
        let first = (span[0] - origin[0]).clamp(0, wide);
        let from = first as usize;
        let to = (span[1] - origin[0]).clamp(0, wide) as usize;
        let mut cols = vec![None::<[i32; 2]>; to.saturating_sub(from)];
        for (y, row) in (origin[1]..).zip(rgba.chunks_exact(w * 4)) {
            for (x, col) in cols.iter_mut().enumerate() {
                if row[(from + x) * 4 + 3] >= BODY_ALPHA {
                    *col = Some(col.map_or([y, y + 1], |c| [c[0], y + 1]));
                }
            }
        }
        Self {
            x0: origin[0] + first,
            cols,
        }
    }

    /// The rows he covers in the window px column `x`.
    #[must_use]
    pub fn at(&self, x: i32) -> Option<[i32; 2]> {
        usize::try_from(x - self.x0)
            .ok()
            .and_then(|i| self.cols.get(i).copied().flatten())
    }

    /// Moves it down by `dy` px.
    pub fn shift(&mut self, dy: i32) {
        for c in self.cols.iter_mut().flatten() {
            c[0] += dy;
            c[1] += dy;
        }
    }
}

/// sRGB 8-bit to linear light (the sRGB transfer function).
#[must_use]
pub fn srgb_to_linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// The rasteriser: one bitmap, created per appearance and dropped at its end (FR-WAN-8 memory
/// row). Each frame paints only the shapes that reach into the box, within their bounds (the
/// dirty rectangle), and clears only the previous one; the pixmap is reused across frames.
pub struct Raster {
    scale: f64,
    w: u32,
    h: u32,
    pix: Pixmap,
    /// Dirty rectangle of the previous frame (to clear).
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
        Some(Self {
            scale,
            w,
            h,
            pix: Pixmap::new(w, h)?,
            prev: None,
        })
    }

    /// Bitmap size in px.
    #[must_use]
    pub fn size(&self) -> [u32; 2] {
        [self.w, self.h]
    }

    /// Heap bytes held (the bitmap).
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.pix.data().len()
    }

    /// The bounds of `b` (window pt) in box px, widened by the anti-aliasing reach and clipped
    /// to the box; `None` when nothing of it is inside.
    fn clip(&self, b: [f64; 4], origin_px: [i32; 2]) -> Option<Rect> {
        let (ox, oy) = (f64::from(origin_px[0]), f64::from(origin_px[1]));
        let clamp = |v: f64, hi: u32| v.clamp(0.0, f64::from(hi)) as u32;
        let r = [
            clamp((b[0] * self.scale - ox - AA_PX).floor(), self.w),
            clamp((b[1] * self.scale - oy - AA_PX).floor(), self.h),
            clamp((b[2] * self.scale - ox + AA_PX).ceil(), self.w),
            clamp((b[3] * self.scale - oy + AA_PX).ceil(), self.h),
        ];
        (r[0] < r[2] && r[1] < r[3]).then_some(r)
    }

    /// Renders `fig` with the box origin `origin_px` (window device px) at `opacity` (1.0; the
    /// 150 ms fade-out lowers it). Returns the premultiplied linear RGBA8 bitmap (`size()`,
    /// row-major, stride `4 * width`) and the rectangle that changed since the previous call
    /// (what has to be uploaded; `None`: nothing changed, the bitmap is and was empty).
    pub fn render(
        &mut self,
        fig: &Figure,
        origin_px: [i32; 2],
        opacity: f32,
    ) -> (&[u8], Option<Rect>) {
        let (rgba, dirty, _) = self.render_outlined(fig, origin_px, opacity, None);
        (rgba, dirty)
    }

    /// [`Self::render`], and with it his [`Outline`] over the window px columns `span`: his body
    /// alone, taken before the snow he throws up and dusts off is painted (his particles are
    /// not part of him).
    pub fn render_outlined(
        &mut self,
        fig: &Figure,
        origin_px: [i32; 2],
        opacity: f32,
        span: Option<[i32; 2]>,
    ) -> (&[u8], Option<Rect>, Option<Outline>) {
        // Clear only what the previous frame touched.
        if let Some(r) = self.prev {
            self.clear(r);
        }
        let base = Transform::from_translate(-(origin_px[0] as f32), -(origin_px[1] as f32))
            .pre_scale(self.scale as f32, self.scale as f32);
        // Paint the shapes that reach into the box; the dirty rectangle is their union.
        let mut cur = None;
        let body = fig.shapes.len().saturating_sub(fig.particles);
        let size = [self.pix.width(), self.pix.height()];
        let mut outline = None;
        for (k, s) in fig.shapes.iter().enumerate() {
            if let (true, Some(span)) = (k == body, span) {
                outline = Some(Outline::of(self.pix.data(), size, origin_px, span));
            }
            let Some(r) = s.bounds().and_then(|b| self.clip(b, origin_px)) else {
                continue;
            };
            let Some(path) = build(&s.path) else {
                continue;
            };
            cur = union(cur, Some(r));
            let paint = paint(s.rgb, s.alpha as f32);
            let ts = base.pre_concat(mat(&s.m));
            match s.paint {
                ShapePaint::Stroke { width } => {
                    let stroke = Stroke {
                        width: width as f32,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    };
                    self.pix.stroke_path(&path, &paint, &stroke, ts, None);
                }
                ShapePaint::Fill => {
                    self.pix
                        .fill_path(&path, &paint, FillRule::Winding, ts, None);
                }
            }
        }
        if let Some(r) = cur
            && opacity < 1.0
        {
            self.fade(r, (opacity.clamp(0.0, 1.0) * 256.0) as u32);
        }
        if let (None, Some(span)) = (&outline, span) {
            outline = Some(Outline::of(self.pix.data(), size, origin_px, span));
        }
        let upload = union(self.prev, cur);
        self.prev = cur;
        (self.pix.data(), upload, outline)
    }

    /// Zeroes `r`.
    fn clear(&mut self, r: Rect) {
        let w = self.w as usize;
        let (x0, x1) = (r[0] as usize, r[2] as usize);
        let data = self.pix.data_mut();
        for y in r[1] as usize..r[3] as usize {
            data[(y * w + x0) * 4..(y * w + x1) * 4].fill(0);
        }
    }

    /// Scales `r` by `opacity` (0..=256): the premultiplied texels stay premultiplied.
    fn fade(&mut self, r: Rect, opacity: u32) {
        let w = self.w as usize;
        let (x0, x1) = (r[0] as usize, r[2] as usize);
        let data = self.pix.data_mut();
        for y in r[1] as usize..r[3] as usize {
            for v in &mut data[(y * w + x0) * 4..(y * w + x1) * 4] {
                *v = ((u32::from(*v) * opacity + 128) >> 8).min(255) as u8;
            }
        }
    }
}

/// A solid paint of the sRGB colour `rgb` in linear light at `alpha`.
fn paint(rgb: [u8; 3], alpha: f32) -> Paint<'static> {
    let mut p = Paint::default();
    let [r, g, b] = rgb.map(srgb_to_linear);
    p.set_color(Color::from_rgba(r, g, b, alpha.clamp(0.0, 1.0)).unwrap_or(Color::TRANSPARENT));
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

/// The shape path as a tiny-skia path (arcs flattened finely; the rest exact).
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
            Seg::Cubic(c1, c2, e) => {
                let ((ax, ay), (bx, by), (x, y)) = (f(c1), f(c2), f(e));
                if !open {
                    b.move_to(ax, ay);
                    open = true;
                }
                b.cubic_to(ax, ay, bx, by, x, y);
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
                // Every `Close` of the figure ends its path or is followed by a `Move`.
                b.close();
                open = false;
            }
        }
    }
    b.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wan_outline_is_the_first_and_last_row_he_covers() {
        // A 6 x 5 bitmap at (100, 50): column 1 opaque in rows 1..=3, column 2 only faintly
        // (the shadow), column 4 in rows 0 and 4 with a hole between.
        let (w, h) = (6usize, 5usize);
        let mut rgba = vec![0u8; w * h * 4];
        let mut set = |x: usize, y: usize, a: u8| rgba[(y * w + x) * 4 + 3] = a;
        for y in 1..=3 {
            set(1, y, 255);
        }
        set(2, 2, 80);
        set(4, 0, 200);
        set(4, 4, 128);
        let o = Outline::of(&rgba, [6, 5], [100, 50], [100, 106]);
        assert_eq!(o.x0, 100);
        assert_eq!(o.cols.len(), 6);
        assert_eq!(o.at(101), Some([51, 54]));
        assert_eq!(o.at(102), None, "too faint to be him");
        assert_eq!(o.at(104), Some([50, 55]), "what lies between counts as him");
        assert_eq!(o.at(99), None);
        assert_eq!(o.at(106), None);
        // Only the columns of the span asked for.
        let part = Outline::of(&rgba, [6, 5], [100, 50], [101, 103]);
        assert_eq!((part.x0, part.cols.len()), (101, 2));
        assert_eq!(part.at(101), Some([51, 54]));
        assert_eq!(part.at(104), None);
        let mut moved = part.clone();
        moved.shift(7);
        assert_eq!(moved.at(101), Some([58, 61]));
        // A span outside the bitmap, or a bitmap of the wrong size: nothing.
        assert!(
            Outline::of(&rgba, [6, 5], [100, 50], [10, 20])
                .cols
                .is_empty()
        );
        assert_eq!(
            Outline::of(&rgba, [7, 5], [100, 50], [100, 106]),
            Outline::default()
        );
    }

    #[test]
    fn wan_outline_of_a_frame_is_his_body_without_his_particles() {
        use crate::wanderer::{Anchor, Santa};
        let anchor = Anchor {
            right: 900.0,
            bottom: 600.0,
            top: 60.0,
        };
        let mut santa = Santa::new(anchor);
        let mut seen = 0;
        for n in [20, 34, 40, 150, 200, 280] {
            let fig = santa.frame(n).expect("frame");
            let origin = box_origin_px(fig.box_pt, 2.0);
            let span = [origin[0], origin[0] + box_size_px(2.0)[0].cast_signed()];
            let mut r = Raster::new(2.0).expect("raster");
            let size = r.size();
            let (rgba, dirty, outline) = r.render_outlined(&fig, origin, 1.0, Some(span));
            let (all, outline) = (
                Outline::of(rgba, size, origin, span),
                outline.expect("asked"),
            );
            // The same bitmap and dirty rectangle as without the outline.
            let rgba = rgba.to_vec();
            let mut plain = Raster::new(2.0).expect("raster");
            let (same, same_dirty) = plain.render(&fig, origin, 1.0);
            assert!(same == rgba.as_slice() && same_dirty == dirty, "frame {n}");
            // His body alone gives the same outline.
            let mut body = fig.clone();
            body.shapes.truncate(fig.shapes.len() - fig.particles);
            body.particles = 0;
            let mut alone = Raster::new(2.0).expect("raster");
            let (bare, _) = alone.render(&body, origin, 1.0);
            assert_eq!(outline, Outline::of(bare, size, origin, span), "frame {n}");
            assert!(outline.cols.iter().flatten().count() > 20, "frame {n}");
            if fig.particles > 0 && all != outline {
                seen += 1;
            }
        }
        assert!(
            seen >= 2,
            "frames whose particles would have counted: {seen}"
        );
        // Not asked for: none.
        let fig = santa.frame(40).expect("frame");
        let mut r = Raster::new(2.0).expect("raster");
        let origin = box_origin_px(fig.box_pt, 2.0);
        assert!(r.render_outlined(&fig, origin, 1.0, None).2.is_none());
    }
}
