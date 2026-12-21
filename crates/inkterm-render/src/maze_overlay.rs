//! The Games window's overlay painter (docs/specs/maze-game.md, D342): rounded panels, rings
//! and monospace text drawn on the CPU into premultiplied RGBA at the window's pixel size, then
//! composited over the maze scene by `MazeGpu`.

use std::collections::HashMap;

use crate::text::{FontFamily, GlyphBitmap, TextError, TextSystem};

/// Text sizes of the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Size {
    /// 11 pt: hints.
    Tiny,
    /// 13 pt: HUD, tile times, buttons.
    Small,
    /// 22 pt: titles and level numbers.
    Large,
}

impl Size {
    fn pt(self) -> f32 {
        match self {
            Self::Tiny => 11.0,
            Self::Small => 13.0,
            Self::Large => 22.0,
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// A straight-alpha colour: sRGB bytes and an alpha 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    /// sRGB colour.
    pub rgb: [u8; 3],
    /// Opacity.
    pub a: f32,
}

impl Rgba {
    /// `0xRRGGBB` at alpha `a`.
    #[must_use]
    pub fn hex(rgb: u32, a: f32) -> Self {
        Self {
            rgb: [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8],
            a,
        }
    }
}

/// A rectangle in window pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Px {
    /// Left.
    pub x: f32,
    /// Top.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Px {
    /// Whether the point lies inside.
    #[must_use]
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[0] < self.x + self.w && p[1] >= self.y && p[1] < self.y + self.h
    }
}

/// A rasterised glyph of a character: pen x offset, baseline y offset (px) and the bitmap.
type Placed = (i32, f32, GlyphBitmap);

/// Paints the overlay of one window.
pub struct Painter {
    w: u32,
    h: u32,
    px: Vec<u8>,
    text: [TextSystem; 3],
    glyphs: HashMap<(usize, char), Vec<Placed>>,
}

impl std::fmt::Debug for Painter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Painter")
            .field("w", &self.w)
            .field("h", &self.h)
            .finish_non_exhaustive()
    }
}

impl Painter {
    /// A painter at backing `scale` (pixels per point) with `family`'s fonts.
    ///
    /// # Errors
    /// When the font cannot be loaded.
    pub fn new(family: &FontFamily, scale: f32) -> Result<Self, TextError> {
        Ok(Self {
            w: 0,
            h: 0,
            px: Vec::new(),
            text: [
                TextSystem::new(family, Size::Tiny.pt(), scale)?,
                TextSystem::new(family, Size::Small.pt(), scale)?,
                TextSystem::new(family, Size::Large.pt(), scale)?,
            ],
            glyphs: HashMap::new(),
        })
    }

    /// Follows a new backing scale.
    ///
    /// # Errors
    /// When the font cannot be loaded at that size.
    pub fn set_scale(&mut self, scale: f32) -> Result<(), TextError> {
        for (t, s) in self
            .text
            .iter_mut()
            .zip([Size::Tiny, Size::Small, Size::Large])
        {
            t.set_size(s.pt(), scale)?;
        }
        self.glyphs.clear();
        Ok(())
    }

    /// Starts a frame of `w` x `h` pixels, all transparent.
    pub fn begin(&mut self, w: u32, h: u32) {
        self.w = w;
        self.h = h;
        self.px.clear();
        self.px.resize((w as usize) * (h as usize) * 4, 0);
    }

    /// The pixels: premultiplied RGBA, row-major.
    pub fn pixels(&self) -> &[u8] {
        &self.px
    }

    /// Size in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }

    /// Height of a text line of `size` in pixels.
    pub fn line_h(&self, size: Size) -> f32 {
        self.text[size.index()].metrics().cell_h as f32
    }

    /// Width of `s` at `size` in pixels (monospace).
    pub fn text_w(&self, s: &str, size: Size) -> f32 {
        s.chars().count() as f32 * self.text[size.index()].metrics().cell_w as f32
    }

    fn blend(&mut self, x: i32, y: i32, c: Rgba, cov: f32) {
        if x < 0 || y < 0 || x >= self.w.cast_signed() || y >= self.h.cast_signed() {
            return;
        }
        let a = (c.a * cov).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let i = ((y as usize) * (self.w as usize) + x as usize) * 4;
        let keep = 1.0 - a;
        for k in 0..3 {
            let v = f32::from(c.rgb[k]) * a + f32::from(self.px[i + k]) * keep;
            self.px[i + k] = v.round().clamp(0.0, 255.0) as u8;
        }
        let va = 255.0 * a + f32::from(self.px[i + 3]) * keep;
        self.px[i + 3] = va.round().clamp(0.0, 255.0) as u8;
    }

    /// Fills a rounded rectangle (anti-aliased edge).
    pub fn fill(&mut self, r: Px, radius: f32, c: Rgba) {
        self.shape(r, radius, None, c);
    }

    /// Strokes a rounded rectangle's outline `width` pixels wide, inside its edge.
    pub fn ring(&mut self, r: Px, radius: f32, width: f32, c: Rgba) {
        self.shape(r, radius, Some(width), c);
    }

    fn shape(&mut self, r: Px, radius: f32, ring: Option<f32>, c: Rgba) {
        let rad = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
        let (x0, y0) = (r.x.floor() as i32 - 1, r.y.floor() as i32 - 1);
        let (x1, y1) = ((r.x + r.w).ceil() as i32 + 1, (r.y + r.h).ceil() as i32 + 1);
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (hx, hy) = (r.w / 2.0 - rad, r.h / 2.0 - rad);
        for y in y0..y1 {
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let (qx, qy) = (px.abs() - hx, py.abs() - hy);
                let outside = qx.max(0.0).hypot(qy.max(0.0));
                let d = outside + qx.max(qy).min(0.0) - rad;
                let mut cov = (0.5 - d).clamp(0.0, 1.0);
                if let Some(wd) = ring {
                    cov *= (d + wd + 0.5).clamp(0.0, 1.0);
                }
                if cov > 0.0 {
                    self.blend(x, y, c, cov);
                }
            }
        }
    }

    /// Draws `s` with its top-left corner at (x, y) in pixels; returns its width.
    pub fn text(&mut self, x: f32, y: f32, s: &str, size: Size, c: Rgba) -> f32 {
        let m = self.text[size.index()].metrics();
        let (cw, base) = (m.cell_w as f32, m.baseline);
        for (i, ch) in s.chars().enumerate() {
            if ch == ' ' {
                continue;
            }
            let key = (size.index(), ch);
            if !self.glyphs.contains_key(&key) {
                let ts = &mut self.text[size.index()];
                let shaped = ts.shape_cell(ch, &[], false, false, false);
                let mut out = Vec::new();
                for pg in shaped.iter() {
                    let (ix, sub) = TextSystem::subpixel(pg.x);
                    let rk = ts.raster_key(pg, sub);
                    if let Some(img) = ts.rasterize(&rk, 0.0, false)
                        && !img.color
                    {
                        out.push((ix, pg.y.round(), img.bitmap));
                    }
                }
                self.glyphs.insert(key, out);
            }
            let Some(list) = self.glyphs.get(&key).cloned() else {
                continue;
            };
            let ax = (x + i as f32 * cw).round() as i32;
            let ay = (y + base).round() as i32;
            for (ix, gy, b) in list {
                let gx0 = ax + ix + b.left;
                let gy0 = ay + gy as i32 + b.top;
                let (bw, bh) = (b.width.cast_signed(), b.height.cast_signed());
                for row in 0..bh {
                    for col in 0..bw {
                        let cov =
                            f32::from(b.data[(row * bw + col).cast_unsigned() as usize]) / 255.0;
                        if cov > 0.0 {
                            self.blend(gx0 + col, gy0 + row, c, cov);
                        }
                    }
                }
            }
        }
        self.text_w(s, size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::bundled_family;

    fn alpha(p: &Painter, x: u32, y: u32) -> u8 {
        p.pixels()[((y * p.size().0 + x) * 4 + 3) as usize]
    }

    #[test]
    fn panels_and_rings_cover_what_they_should() {
        let mut p = Painter::new(&bundled_family(), 1.0).expect("font");
        p.begin(100, 60);
        p.fill(
            Px {
                x: 10.0,
                y: 10.0,
                w: 40.0,
                h: 20.0,
            },
            6.0,
            Rgba::hex(0x00_FF_00, 1.0),
        );
        assert_eq!(alpha(&p, 30, 20), 255);
        assert_eq!(alpha(&p, 5, 5), 0);
        // The corner is rounded: its very tip stays clear.
        assert!(alpha(&p, 10, 10) < 128);
        p.begin(100, 60);
        p.ring(
            Px {
                x: 10.0,
                y: 10.0,
                w: 40.0,
                h: 20.0,
            },
            4.0,
            2.0,
            Rgba::hex(0xFF_00_00, 0.5),
        );
        assert_eq!(alpha(&p, 30, 20), 0, "a ring leaves its middle clear");
        assert!(alpha(&p, 30, 10) > 100);
        // Premultiplied: red at half alpha is about 128 red.
        let i = ((10 * 100 + 30) * 4) as usize;
        assert!((i32::from(p.pixels()[i]) - i32::from(p.pixels()[i + 3])).abs() <= 1);
    }

    #[test]
    fn text_draws_inside_its_line_and_reports_its_width() {
        let mut p = Painter::new(&bundled_family(), 2.0).expect("font");
        p.begin(400, 100);
        let w = p.text(
            10.0,
            10.0,
            "level 3",
            Size::Small,
            Rgba::hex(0xFF_FF_FF, 1.0),
        );
        assert!((w - p.text_w("level 3", Size::Small)).abs() < 1e-3);
        let lh = p.line_h(Size::Small) as u32;
        let (mut inside, mut outside) = (0u32, 0u32);
        for y in 0..100 {
            for x in 0..400 {
                if alpha(&p, x, y) > 0 {
                    if (10..10 + w as u32 + 2).contains(&x) && (8..12 + lh).contains(&y) {
                        inside += 1;
                    } else {
                        outside += 1;
                    }
                }
            }
        }
        assert!(inside > 50, "{inside}");
        assert_eq!(outside, 0);
    }
}
