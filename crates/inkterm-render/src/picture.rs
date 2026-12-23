//! The pictures of the ready-made themes (docs/specs/ready-themes.md FR-RT-7, FR-RT-8): decoding,
//! blurring on the CPU when the theme or `background.blur` changes, and the two textures pass B
//! reads. A file holds two layers one above the other: what the lamp lights, and what shines by
//! itself on black.

/// Width the blur and the calm copy are measured on, in points of the design mock.
const DESIGN_W: f32 = 1360.0;
/// Standard deviation of the blur at `background.blur = 1`, on [`DESIGN_W`].
const BLUR_MAX: f32 = 36.0;
/// How much softer the copy behind text is, and its limit.
const CALM_EXTRA: f32 = 9.0;
const CALM_MAX: f32 = 60.0;
/// Width of the copy behind text.
const CALM_W: u32 = 340;

/// A decoded picture: two layers of sRGB RGBA, each `w` x `h`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    w: u32,
    h: u32,
    data: Vec<u8>,
}

impl Picture {
    /// Decodes a theme's `WebP` file.
    ///
    /// # Errors
    /// Not a `WebP` image, or its height is not two layers.
    pub fn decode(webp: &[u8]) -> Result<Self, String> {
        let img = image::load_from_memory_with_format(webp, image::ImageFormat::WebP)
            .map_err(|e| e.to_string())?
            .into_rgba8();
        let (w, both) = img.dimensions();
        if w == 0 || both == 0 || both % 2 != 0 {
            return Err(format!("not two layers: {w} x {both}"));
        }
        Ok(Self {
            w,
            h: both / 2,
            data: img.into_raw(),
        })
    }

    /// Width and height of a layer.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }

    /// A copy `f` times smaller (box average).
    fn shrunk(&self, f: u32) -> Self {
        let (w, h) = ((self.w / f).max(1), (self.h / f).max(1));
        let mut data = Vec::with_capacity((w * h * 8) as usize);
        for layer in 0..2 {
            for y in 0..h {
                for x in 0..w {
                    let mut sum = [0u32; 3];
                    for yy in 0..f {
                        let row = layer * self.h + (y * f + yy).min(self.h - 1);
                        for xx in 0..f {
                            let i = ((row * self.w + (x * f + xx).min(self.w - 1)) * 4) as usize;
                            for (s, v) in sum.iter_mut().zip(&self.data[i..i + 3]) {
                                *s += u32::from(*v);
                            }
                        }
                    }
                    data.extend(sum.map(|s| ((s + f * f / 2) / (f * f)) as u8));
                    data.push(255);
                }
            }
        }
        Self { w, h, data }
    }

    /// Blurs each layer with a standard deviation of about `sigma` px: three box passes each way.
    fn blur(&mut self, sigma: f32) {
        let r = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as usize;
        if r == 0 {
            return;
        }
        let (w, h) = (self.w as usize, self.h as usize);
        let mut line = vec![[0u8; 3]; w.max(h)];
        for layer in self.data.chunks_exact_mut(w * h * 4) {
            for _ in 0..3 {
                for y in 0..h {
                    box_line(layer, y * w, 1, w, r, &mut line);
                }
                for x in 0..w {
                    box_line(layer, x, w, h, r, &mut line);
                }
            }
        }
    }

    /// The picture as drawn at `background.blur` = `blur`, and its copy behind text.
    fn drawn(&self, blur: f32) -> (Option<Self>, Self) {
        let on_design = self.w as f32 / DESIGN_W;
        let sigma = blur * BLUR_MAX * on_design;
        let sharp = (sigma >= 0.5).then(|| {
            // A blurred picture needs fewer pixels: at least two per standard deviation stay.
            let f = [8, 4, 2].into_iter().find(|f| *f as f32 * 2.0 <= sigma);
            let f = f.unwrap_or(1);
            let mut p = self.shrunk(f);
            p.blur(sigma / f as f32);
            p
        });
        let f = (self.w / CALM_W).max(1);
        let mut calm = self.shrunk(f);
        calm.blur((blur * BLUR_MAX + CALM_EXTRA).min(CALM_MAX) * on_design / f as f32);
        (sharp, calm)
    }
}

/// One pass of a box filter with radius `r` over `n` pixels of `layer` from `start` by `step`.
fn box_line(layer: &mut [u8], start: usize, step: usize, n: usize, r: usize, line: &mut [[u8; 3]]) {
    for (i, px) in line[..n].iter_mut().enumerate() {
        let at = (start + i * step) * 4;
        px.copy_from_slice(&layer[at..at + 3]);
    }
    // The first and the last pixel go on past the ends.
    let get = |i: usize| line[i.min(n - 1)].map(u32::from);
    let len = 2 * r as u32 + 1;
    let mut sum = get(0).map(|v| v * r as u32);
    for i in 0..=r {
        let v = get(i);
        for (s, v) in sum.iter_mut().zip(v) {
            *s += v;
        }
    }
    for i in 0..n {
        let at = (start + i * step) * 4;
        for (d, s) in layer[at..at + 3].iter_mut().zip(sum) {
            *d = ((s + len / 2) / len) as u8;
        }
        let (add, drop) = (get(i + r + 1), get(i.saturating_sub(r)));
        for k in 0..3 {
            sum[k] = sum[k] + add[k] - drop[k];
        }
    }
}

/// The textures of the picture drawn now.
#[derive(Debug)]
pub(crate) struct PictureTex {
    pub(crate) sharp: wgpu::TextureView,
    pub(crate) calm: wgpu::TextureView,
    size: (u32, u32),
}

impl PictureTex {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        picture: &Picture,
        blur: f32,
    ) -> Self {
        let (sharp, calm) = picture.drawn(blur);
        Self {
            sharp: upload(device, queue, sharp.as_ref().unwrap_or(picture)),
            calm: upload(device, queue, &calm),
            size: picture.size(),
        }
    }

    /// Scale and offset from window pixels to picture coordinates: the picture covers a `w` x
    /// `h` window, centred, its bottom edge on the window's.
    pub(crate) fn uv(&self, w: f32, h: f32) -> [f32; 4] {
        cover(self.size, w, h)
    }
}

fn cover(size: (u32, u32), w: f32, h: f32) -> [f32; 4] {
    let (pw, ph) = (size.0 as f32, size.1 as f32);
    let zoom = (w / pw).max(h / ph).max(1e-6);
    let (sx, sy) = (1.0 / (zoom * pw), 1.0 / (zoom * ph));
    [sx, sy, 0.5 - 0.5 * w * sx, 1.0 - h * sy]
}

/// A two-layer texture of `p`.
pub(crate) fn upload(device: &wgpu::Device, queue: &wgpu::Queue, p: &Picture) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: p.w,
        height: p.h,
        depth_or_array_layers: 2,
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("theme_picture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        tex.as_image_copy(),
        &p.data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(p.w * 4),
            rows_per_image: Some(p.h),
        },
        size,
    );
    tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

/// Bound while no picture is drawn: two black layers of one pixel.
pub(crate) fn stand_in(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let black = Picture {
        w: 1,
        h: 1,
        data: vec![0; 8],
    };
    upload(device, queue, &black)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ready::READY;

    /// Every theme with a picture has its file, big enough for a window, and no file is left over.
    #[test]
    fn every_picture_theme_has_its_file() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/themes");
        let mut want: Vec<String> = Vec::new();
        for t in READY.iter().filter(|t| t.picture) {
            let file = format!("{}.webp", t.name);
            let webp = std::fs::read(dir.join(&file)).unwrap_or_else(|e| panic!("{file}: {e}"));
            let p = Picture::decode(&webp).unwrap_or_else(|e| panic!("{file}: {e}"));
            assert_eq!(p.size(), (2040, 1200), "{file}");
            want.push(file);
        }
        let mut have: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .filter(|f| !f.starts_with('.'))
            .collect();
        want.sort();
        have.sort();
        assert_eq!(want, have);
    }

    fn step() -> Picture {
        let (w, h) = (64, 16);
        let mut data = Vec::new();
        for y in 0..2 * h {
            for x in 0..w {
                let v = if y < h && x >= w / 2 { 200 } else { 0 };
                data.extend([v, v, v, 255]);
            }
        }
        Picture { w, h, data }
    }

    #[test]
    fn blur_spreads_a_step_and_keeps_the_layers_apart() {
        let mut p = step();
        p.blur(3.0);
        let at = |x: usize, y: usize| p.data[(y * 64 + x) * 4];
        assert_eq!((at(0, 8), at(63, 8)), (0, 200));
        assert!(
            at(31, 8) > 60 && at(32, 8) < 140,
            "{} {}",
            at(31, 8),
            at(32, 8)
        );
        assert!((0..63).all(|x| at(x, 8) <= at(x + 1, 8)));
        assert!(
            p.data
                .chunks(64 * 16 * 4)
                .nth(1)
                .unwrap()
                .chunks(4)
                .all(|c| c[0] == 0)
        );
    }

    #[test]
    fn no_blur_draws_the_file_and_shrinking_averages() {
        let (sharp, _) = step().drawn(0.0);
        assert!(sharp.is_none());
        let s = step().shrunk(4);
        assert_eq!((s.w, s.h, s.data[0], s.data[15 * 4]), (16, 4, 0, 200));
    }

    #[test]
    fn a_picture_that_is_no_picture_is_an_error() {
        assert!(Picture::decode(b"RIFF").is_err());
    }

    #[test]
    fn the_picture_covers_the_window_from_the_bottom() {
        let at = |m: [f32; 4], x: f32, y: f32| (x * m[0] + m[2], y * m[1] + m[3]);
        for (w, h) in [(1000.0, 200.0), (300.0, 900.0)] {
            let m = cover((2040, 1200), w, h);
            let (a, b) = (at(m, 0.0, 0.0), at(m, w, h));
            assert!((b.1 - 1.0).abs() < 1e-5 && (a.0 + b.0 - 1.0).abs() < 1e-5);
            assert!(a.0 > -1e-5 && a.1 > -1e-5, "{a:?}");
            assert!((m[0] * 2040.0 - m[1] * 1200.0).abs() < 1e-5, "stretched");
        }
    }
}
