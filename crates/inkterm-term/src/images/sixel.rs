//! Own sixel decoder (FR-IMG-3). Input is the data after `DCS P1;P2;P3 q`, fed in any number
//! of pieces; the output is a premultiplied RGBA image.
//!
//! Supported: colour registers (default 256, configurable, wrapping modulo the register
//! count), colour definitions in RGB and HLS, raster attributes `" Pan;Pad;Ph;Pv`, repeat
//! `!`, carriage return `$`, new line `-`, both pixel-aspect sources (the `P1` parameter of
//! the DCS and the raster attributes, the latter winning) and background select `P2`
//! (1 = unset pixels stay transparent). Output size is bounded by the image limits before any
//! row is allocated; over-limit input is an error at [`SixelDecoder::finish`].

use super::decode::DecodedImage;
use super::limits::{ImageError, ImageLimits};

/// Number of default (VT340) colours; the remaining registers start black.
const DEFAULT_COLORS: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (20, 20, 80),
    (80, 13, 13),
    (20, 80, 20),
    (80, 20, 80),
    (20, 80, 80),
    (80, 80, 20),
    (53, 53, 53),
    (26, 26, 26),
    (33, 33, 60),
    (60, 26, 26),
    (33, 60, 33),
    (60, 33, 60),
    (33, 60, 60),
    (60, 60, 33),
    (80, 80, 80),
];

/// Largest numeric parameter kept (anything larger is clamped, never overflows).
const NUM_CAP: u32 = 1_000_000;

fn pct(v: u32) -> u8 {
    ((v.min(100) * 255 + 50) / 100) as u8
}

/// DEC HLS (hue 0 = blue, lightness and saturation in percent) to RGB.
fn hls_to_rgb(h: u32, l: u32, s: u32) -> (u8, u8, u8) {
    let h = f64::from((h % 360 + 240) % 360) / 360.0;
    let l = f64::from(l.min(100)) / 100.0;
    let s = f64::from(s.min(100)) / 100.0;
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let chan = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (chan(h + 1.0 / 3.0), chan(h), chan(h - 1.0 / 3.0))
}

fn pack(r: u8, g: u8, b: u8) -> u32 {
    // Alpha 255 keeps every drawn pixel non-zero (0 = unset).
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16) | (0xff << 24)
}

/// Pixel aspect of the DCS `P1` parameter as (horizontal, vertical) pixel shape.
fn aspect_from_p1(p1: u32) -> (u32, u32) {
    match p1 {
        2 => (1, 5),
        3 | 4 => (1, 3),
        7..=9 => (1, 1),
        // 0, 1, 5, 6: 2:1 (vertical : horizontal), the DEC default.
        _ => (1, 2),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    None,
    Color,
    Raster,
    Repeat,
}

/// Sixel decoder state.
#[derive(Debug)]
pub struct SixelDecoder {
    limits: ImageLimits,
    palette: Vec<u32>,
    color: usize,
    /// Pixel rows, each as long as its furthest written column.
    rows: Vec<Vec<u32>>,
    x: usize,
    /// Top row of the current sixel band.
    band: usize,
    max_x: usize,
    /// Declared size from the raster attributes.
    declared: Option<(u32, u32)>,
    aspect: (u32, u32),
    transparent: bool,
    pending: Pending,
    params: Vec<u32>,
    cur: Option<u32>,
    repeat: usize,
    bytes: usize,
    overflow: Option<ImageError>,
}

impl SixelDecoder {
    /// `p1` and `p2` are the first two DCS parameters (0 when absent).
    pub fn new(limits: ImageLimits, p1: u32, p2: u32) -> Self {
        let n = usize::from(limits.sixel_color_registers.clamp(2, 1024));
        let mut palette = vec![pack(0, 0, 0); n];
        for (slot, (r, g, b)) in palette.iter_mut().zip(DEFAULT_COLORS) {
            *slot = pack(pct(r.into()), pct(g.into()), pct(b.into()));
        }
        Self {
            limits,
            palette,
            color: 0,
            rows: Vec::new(),
            x: 0,
            band: 0,
            max_x: 0,
            declared: None,
            aspect: aspect_from_p1(p1),
            transparent: p2 == 1,
            pending: Pending::None,
            params: Vec::new(),
            cur: None,
            repeat: 1,
            bytes: 0,
            overflow: None,
        }
    }

    /// Whether the DCS `P2` asked for transparent unset pixels. When false, callers may
    /// paint unset pixels (alpha 0 in the result) with the terminal background.
    pub fn transparent_background(&self) -> bool {
        self.transparent
    }

    /// Feeds sixel data. Returns an error as soon as the limits are exceeded (the decoder
    /// then ignores further input; [`Self::finish`] reports the same error).
    pub fn feed(&mut self, data: &[u8]) -> Result<(), ImageError> {
        for &b in data {
            if let Some(e) = self.overflow {
                return Err(e);
            }
            self.bytes += 1;
            if self.bytes > self.limits.max_payload_bytes() {
                self.overflow = Some(ImageError::TooLarge);
                return Err(ImageError::TooLarge);
            }
            self.byte(b);
        }
        self.overflow.map_or(Ok(()), Err)
    }

    fn flush_number(&mut self) {
        if let Some(n) = self.cur.take()
            && self.params.len() < 8
        {
            self.params.push(n);
        }
    }

    fn apply_pending(&mut self) {
        self.flush_number();
        match self.pending {
            Pending::None => {}
            Pending::Color => self.apply_color(),
            Pending::Raster => self.apply_raster(),
            Pending::Repeat => {
                self.repeat = self.params.first().copied().unwrap_or(1).max(1) as usize;
            }
        }
        self.pending = Pending::None;
        self.params.clear();
    }

    fn apply_color(&mut self) {
        let n = self.palette.len();
        let Some(&idx) = self.params.first() else {
            return;
        };
        let idx = idx as usize % n;
        if self.params.len() >= 5 {
            let (u, a, b, c) = (
                self.params[1],
                self.params[2],
                self.params[3],
                self.params[4],
            );
            let (r, g, bl) = match u {
                1 => hls_to_rgb(a, b, c),
                2 => (pct(a), pct(b), pct(c)),
                _ => return,
            };
            self.palette[idx] = pack(r, g, bl);
        }
        self.color = idx;
    }

    fn apply_raster(&mut self) {
        let p = &self.params;
        if p.len() >= 2 && p[0] > 0 && p[1] > 0 {
            // Pan:Pad is the vertical:horizontal shape of one pixel.
            self.aspect = (p[1], p[0]);
        }
        if p.len() >= 4 && p[2] > 0 && p[3] > 0 {
            let (w, h) = (p[2], p[3]);
            // Refuse an oversize declaration before drawing anything.
            if let Err(e) = self.limits.check_dims(w, h) {
                self.overflow = Some(e);
                return;
            }
            self.declared = Some((w, h));
        }
    }

    fn byte(&mut self, b: u8) {
        match b {
            b'0'..=b'9' => {
                let d = u32::from(b - b'0');
                if matches!(self.pending, Pending::None) {
                    return;
                }
                self.cur = Some((self.cur.unwrap_or(0).saturating_mul(10) + d).min(NUM_CAP));
            }
            b';' => {
                if matches!(self.pending, Pending::None) {
                    return;
                }
                let n = self.cur.take().unwrap_or(0);
                if self.params.len() < 8 {
                    self.params.push(n);
                }
            }
            b'#' => {
                self.apply_pending();
                self.pending = Pending::Color;
            }
            b'"' => {
                self.apply_pending();
                self.pending = Pending::Raster;
            }
            b'!' => {
                self.apply_pending();
                self.pending = Pending::Repeat;
            }
            b'$' => {
                self.apply_pending();
                self.x = 0;
            }
            b'-' => {
                self.apply_pending();
                self.x = 0;
                self.band += 6;
            }
            b'?'..=b'~' => {
                self.apply_pending();
                let n = std::mem::replace(&mut self.repeat, 1);
                self.draw(b - b'?', n);
            }
            // Whitespace and anything else inside the data is ignored.
            _ => {}
        }
    }

    fn draw(&mut self, bits: u8, count: usize) {
        if self.overflow.is_some() {
            return;
        }
        let (clip_w, clip_h) = self.declared.map_or(
            (
                self.limits.max_dimension as usize,
                self.limits.max_dimension as usize,
            ),
            |(w, h)| (w as usize, h as usize),
        );
        if self.band >= clip_h || self.x >= clip_w {
            // Clipped by the declared size; a band past the limit without a declared size
            // is an over-limit image.
            if self.declared.is_none() && bits != 0 {
                self.overflow = Some(ImageError::TooLarge);
            }
            self.x = self.x.saturating_add(count);
            return;
        }
        let x_end = self.x.saturating_add(count).min(clip_w);
        if bits == 0 {
            self.x = self.x.saturating_add(count);
            return;
        }
        let band_end = (self.band + 6).min(clip_h);
        let new_w = self.max_x.max(x_end);
        // Bound the pixel count (width x rows) before allocating anything.
        if (new_w as u64) * (band_end as u64) > self.limits.max_pixels {
            self.overflow = Some(ImageError::TooLarge);
            return;
        }
        if self.rows.len() < band_end {
            self.rows.resize_with(band_end, Vec::new);
        }
        let color = self.palette[self.color];
        for bit in 0..6usize {
            if bits & (1 << bit) == 0 {
                continue;
            }
            let y = self.band + bit;
            if y >= band_end {
                break;
            }
            let row = &mut self.rows[y];
            if row.len() < x_end {
                row.resize(x_end, 0);
            }
            row[self.x..x_end].fill(color);
        }
        self.max_x = new_w;
        self.x = self.x.saturating_add(count);
    }

    /// Ends the data and returns the image, scaled for the pixel aspect.
    pub fn finish(mut self) -> Result<DecodedImage, ImageError> {
        self.apply_pending();
        if let Some(e) = self.overflow {
            return Err(e);
        }
        let (mut w, mut h) = (self.max_x, self.rows.len());
        if let Some((dw, dh)) = self.declared {
            (w, h) = (dw as usize, dh as usize);
        }
        if w == 0 || h == 0 {
            return Err(ImageError::Invalid);
        }
        // Pixel aspect (vertical : horizontal) as integer replication factors.
        let (ah, av) = self.aspect;
        let v_scale = ((f64::from(av) / f64::from(ah.max(1))).round() as usize).max(1);
        let h_scale = ((f64::from(ah) / f64::from(av.max(1))).round() as usize).max(1);
        let out_w = w.checked_mul(h_scale).ok_or(ImageError::TooLarge)?;
        let out_h = h.checked_mul(v_scale).ok_or(ImageError::TooLarge)?;
        let (ow, oh) = (
            u32::try_from(out_w).map_err(|_| ImageError::TooLarge)?,
            u32::try_from(out_h).map_err(|_| ImageError::TooLarge)?,
        );
        // Dimension and pixel limits are checked before the output buffer exists.
        self.limits.check_dims(ow, oh)?;
        let mut rgba = Vec::with_capacity(out_w * out_h * 4);
        for y in 0..h {
            let row = self.rows.get(y).map_or(&[][..], Vec::as_slice);
            let mut line = Vec::with_capacity(out_w * 4);
            for x in 0..w {
                let px = row.get(x).copied().unwrap_or(0);
                let bytes = if px == 0 { [0u8; 4] } else { px.to_le_bytes() };
                for _ in 0..h_scale {
                    line.extend_from_slice(&bytes);
                }
            }
            for _ in 0..v_scale {
                rgba.extend_from_slice(&line);
            }
        }
        Ok(DecodedImage {
            width: ow,
            height: oh,
            rgba,
        })
    }
}

/// Convenience: decodes a whole sixel string with default DCS parameters.
pub fn decode(
    data: &[u8],
    limits: ImageLimits,
    p1: u32,
    p2: u32,
) -> Result<DecodedImage, ImageError> {
    let mut d = SixelDecoder::new(limits, p1, p2);
    d.feed(data)?;
    d.finish()
}
