//! Procedural geometry-critical glyphs (SPEC 3.5): box drawing `U+2500..257F`, block elements
//! `U+2580..259F`, braille `U+2800..28FF`, legacy computing sextants `U+1FB00..1FB3B` and the
//! Powerline separators `U+E0B0..E0B3`, rasterised at exactly one cell so they tile with no
//! gaps. Also the type-guide cursor bitmap of SPEC 3.8.

use crate::text::GlyphBitmap;

/// True when `ch` is drawn procedurally (and is therefore exempt from offset, rotation, bleed).
#[must_use]
pub fn is_procedural(ch: char) -> bool {
    matches!(ch as u32,
        0x2500..=0x259F | 0x2800..=0x28FF | 0x1FB00..=0x1FB3B | 0xE0B0..=0xE0B3)
}

/// Geometry-critical glyphs of SPEC 3.5: exempt from offset, rotation and bleed, density at
/// 30%. Powerline `U+E0A0..E0AF` come from fonts but are exempt too.
#[must_use]
pub fn is_geometry_critical(ch: char) -> bool {
    is_procedural(ch) || matches!(ch as u32, 0xE0A0..=0xE0B3)
}

struct Canvas {
    w: u32,
    h: u32,
    a: Vec<f32>,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            a: vec![0.0; (w * h) as usize],
        }
    }

    /// Fills a rectangle with fractional (anti-aliased) edges.
    fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, alpha: f32) {
        let (w, h) = (self.w as f32, self.h as f32);
        let (x0, x1) = (x0.clamp(0.0, w), x1.clamp(0.0, w));
        let (y0, y1) = (y0.clamp(0.0, h), y1.clamp(0.0, h));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        for py in y0.floor() as u32..(y1.ceil() as u32).min(self.h) {
            let cy = ((py + 1) as f32).min(y1) - (py as f32).max(y0);
            for px in x0.floor() as u32..(x1.ceil() as u32).min(self.w) {
                let cx = ((px + 1) as f32).min(x1) - (px as f32).max(x0);
                let i = (py * self.w + px) as usize;
                self.a[i] = (self.a[i] + cx * cy * alpha).min(1.0);
            }
        }
    }

    /// Fills where `inside(x, y)` holds, 4x4 supersampled.
    fn shape(&mut self, inside: impl Fn(f32, f32) -> bool) {
        for py in 0..self.h {
            for px in 0..self.w {
                let mut n = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let x = px as f32 + (sx as f32 + 0.5) / 4.0;
                        let y = py as f32 + (sy as f32 + 0.5) / 4.0;
                        n += u32::from(inside(x, y));
                    }
                }
                let i = (py * self.w + px) as usize;
                self.a[i] = (self.a[i] + n as f32 / 16.0).min(1.0);
            }
        }
    }

    fn into_bitmap(self) -> GlyphBitmap {
        GlyphBitmap {
            width: self.w,
            height: self.h,
            left: 0,
            top: 0,
            data: self.a.iter().map(|v| (v * 255.0).round() as u8).collect(),
        }
    }
}

/// Arm weights `[up, right, down, left]`: 0 none, 1 light, 2 heavy, 3 double.
#[allow(
    clippy::match_same_arms,
    clippy::too_many_lines,
    reason = "one arm per code point mirrors the Unicode chart"
)]
fn lines(cp: u32) -> Option<[u8; 4]> {
    Some(match cp {
        0x2500 => [0, 1, 0, 1],
        0x2501 => [0, 2, 0, 2],
        0x2502 => [1, 0, 1, 0],
        0x2503 => [2, 0, 2, 0],
        0x250C => [0, 1, 1, 0],
        0x250D => [0, 2, 1, 0],
        0x250E => [0, 1, 2, 0],
        0x250F => [0, 2, 2, 0],
        0x2510 => [0, 0, 1, 1],
        0x2511 => [0, 0, 1, 2],
        0x2512 => [0, 0, 2, 1],
        0x2513 => [0, 0, 2, 2],
        0x2514 => [1, 1, 0, 0],
        0x2515 => [1, 2, 0, 0],
        0x2516 => [2, 1, 0, 0],
        0x2517 => [2, 2, 0, 0],
        0x2518 => [1, 0, 0, 1],
        0x2519 => [1, 0, 0, 2],
        0x251A => [2, 0, 0, 1],
        0x251B => [2, 0, 0, 2],
        0x251C => [1, 1, 1, 0],
        0x251D => [1, 2, 1, 0],
        0x251E => [2, 1, 1, 0],
        0x251F => [1, 1, 2, 0],
        0x2520 => [2, 1, 2, 0],
        0x2521 => [2, 2, 1, 0],
        0x2522 => [1, 2, 2, 0],
        0x2523 => [2, 2, 2, 0],
        0x2524 => [1, 0, 1, 1],
        0x2525 => [1, 0, 1, 2],
        0x2526 => [2, 0, 1, 1],
        0x2527 => [1, 0, 2, 1],
        0x2528 => [2, 0, 2, 1],
        0x2529 => [2, 0, 1, 2],
        0x252A => [1, 0, 2, 2],
        0x252B => [2, 0, 2, 2],
        0x252C => [0, 1, 1, 1],
        0x252D => [0, 1, 1, 2],
        0x252E => [0, 2, 1, 1],
        0x252F => [0, 2, 1, 2],
        0x2530 => [0, 1, 2, 1],
        0x2531 => [0, 1, 2, 2],
        0x2532 => [0, 2, 2, 1],
        0x2533 => [0, 2, 2, 2],
        0x2534 => [1, 1, 0, 1],
        0x2535 => [1, 1, 0, 2],
        0x2536 => [1, 2, 0, 1],
        0x2537 => [1, 2, 0, 2],
        0x2538 => [2, 1, 0, 1],
        0x2539 => [2, 1, 0, 2],
        0x253A => [2, 2, 0, 1],
        0x253B => [2, 2, 0, 2],
        0x253C => [1, 1, 1, 1],
        0x253D => [1, 1, 1, 2],
        0x253E => [1, 2, 1, 1],
        0x253F => [1, 2, 1, 2],
        0x2540 => [2, 1, 1, 1],
        0x2541 => [1, 1, 2, 1],
        0x2542 => [2, 1, 2, 1],
        0x2543 => [2, 1, 1, 2],
        0x2544 => [2, 2, 1, 1],
        0x2545 => [1, 1, 2, 2],
        0x2546 => [1, 2, 2, 1],
        0x2547 => [2, 2, 1, 2],
        0x2548 => [1, 2, 2, 2],
        0x2549 => [2, 1, 2, 2],
        0x254A => [2, 2, 2, 1],
        0x254B => [2, 2, 2, 2],
        0x2550 => [0, 3, 0, 3],
        0x2551 => [3, 0, 3, 0],
        0x2552 => [0, 3, 1, 0],
        0x2553 => [0, 1, 3, 0],
        0x2554 => [0, 3, 3, 0],
        0x2555 => [0, 0, 1, 3],
        0x2556 => [0, 0, 3, 1],
        0x2557 => [0, 0, 3, 3],
        0x2558 => [1, 3, 0, 0],
        0x2559 => [3, 1, 0, 0],
        0x255A => [3, 3, 0, 0],
        0x255B => [1, 0, 0, 3],
        0x255C => [3, 0, 0, 1],
        0x255D => [3, 0, 0, 3],
        0x255E => [1, 3, 1, 0],
        0x255F => [3, 1, 3, 0],
        0x2560 => [3, 3, 3, 0],
        0x2561 => [1, 0, 1, 3],
        0x2562 => [3, 0, 3, 1],
        0x2563 => [3, 0, 3, 3],
        0x2564 => [0, 3, 1, 3],
        0x2565 => [0, 1, 3, 1],
        0x2566 => [0, 3, 3, 3],
        0x2567 => [1, 3, 0, 3],
        0x2568 => [3, 1, 0, 1],
        0x2569 => [3, 3, 0, 3],
        0x256A => [1, 3, 1, 3],
        0x256B => [3, 1, 3, 1],
        0x256C => [3, 3, 3, 3],
        0x2574 => [0, 0, 0, 1],
        0x2575 => [1, 0, 0, 0],
        0x2576 => [0, 1, 0, 0],
        0x2577 => [0, 0, 1, 0],
        0x2578 => [0, 0, 0, 2],
        0x2579 => [2, 0, 0, 0],
        0x257A => [0, 2, 0, 0],
        0x257B => [0, 0, 2, 0],
        0x257C => [0, 2, 0, 1],
        0x257D => [1, 0, 2, 0],
        0x257E => [0, 1, 0, 2],
        0x257F => [2, 0, 1, 0],
        _ => return None,
    })
}

/// Light stroke width and the pixel-aligned centre of the light lines, shared by every line
/// glyph so that solid, dashed and rounded glyphs meet exactly at cell edges.
fn line_metrics(w: f32, h: f32) -> (f32, f32, f32) {
    let light = (w * 0.11).round().max(1.0);
    let cx = ((w - light) * 0.5).floor() + light * 0.5;
    let cy = ((h - light) * 0.5).floor() + light * 0.5;
    (light, cx, cy)
}

/// Dashed lines `U+2504..250B`, `U+254C..254F`: (segments, heavy, vertical).
fn dashes(cp: u32) -> Option<(u32, bool, bool)> {
    Some(match cp {
        0x2504 => (3, false, false),
        0x2505 => (3, true, false),
        0x2506 => (3, false, true),
        0x2507 => (3, true, true),
        0x2508 => (4, false, false),
        0x2509 => (4, true, false),
        0x250A => (4, false, true),
        0x250B => (4, true, true),
        0x254C => (2, false, false),
        0x254D => (2, true, false),
        0x254E => (2, false, true),
        0x254F => (2, true, true),
        _ => return None,
    })
}

/// `n` dashes along the cell; each period has its gap split over both ends, so neighbouring
/// cells continue the same rhythm and the line stays on the solid line's centre.
fn draw_dashes(c: &mut Canvas, n: u32, heavy: bool, vertical: bool) {
    let (w, h) = (c.w as f32, c.h as f32);
    let (light, cx, cy) = line_metrics(w, h);
    let t = if heavy { light * 2.0 } else { light };
    let len = if vertical { h } else { w };
    let period = len / n as f32;
    let gap = (period * 0.35).max(1.0);
    for i in 0..n {
        let a = (i as f32 * period + gap * 0.5).round();
        let b = ((i + 1) as f32 * period - gap * 0.5).round();
        if vertical {
            c.rect(cx - t * 0.5, a, cx + t * 0.5, b, 1.0);
        } else {
            c.rect(a, cy - t * 0.5, b, cy + t * 0.5, 1.0);
        }
    }
}

/// Rounded corners `U+256D..2570`: a quarter circle joining the two light arms, which end on
/// the cell edges exactly where the straight lines of `U+2500` / `U+2502` do.
fn draw_arc(c: &mut Canvas, cp: u32) {
    let (w, h) = (c.w as f32, c.h as f32);
    let (light, cx, cy) = line_metrics(w, h);
    // (sx, sy): +1 when the arm goes right / down.
    let (sx, sy) = match cp {
        0x256D => (1.0, 1.0),
        0x256E => (-1.0, 1.0),
        0x256F => (-1.0, -1.0),
        _ => (1.0, -1.0),
    };
    let room_x = if sx > 0.0 { w - cx } else { cx };
    let room_y = if sy > 0.0 { h - cy } else { cy };
    let r = room_x.min(room_y).max(light);
    let (ax, ay) = (cx + sx * r, cy + sy * r);
    let half = light * 0.5;
    c.shape(|x, y| {
        if (x - ax) * sx > 0.0 || (y - ay) * sy > 0.0 {
            return false;
        }
        let d = ((x - ax).powi(2) + (y - ay).powi(2)).sqrt();
        (d - r).abs() <= half
    });
    // Straight remainders to the cell edges.
    if sx > 0.0 {
        c.rect(ax, cy - half, w, cy + half, 1.0);
    } else {
        c.rect(0.0, cy - half, ax, cy + half, 1.0);
    }
    if sy > 0.0 {
        c.rect(cx - half, ay, cx + half, h, 1.0);
    } else {
        c.rect(cx - half, 0.0, cx + half, ay, 1.0);
    }
}

fn draw_lines(c: &mut Canvas, arms: [u8; 4]) {
    let (w, h) = (c.w as f32, c.h as f32);
    let (light, cx, cy) = line_metrics(w, h);
    let thick = |k: u8| match k {
        1 => light,
        2 => light * 2.0,
        3 => light * 3.0,
        _ => 0.0,
    };
    let horiz = thick(arms[1]).max(thick(arms[3]));
    let vert = thick(arms[0]).max(thick(arms[2]));
    let draw_arm = |c: &mut Canvas, dir: usize, k: u8| {
        if k == 0 {
            return;
        }
        let strokes: Vec<(f32, f32)> = if k == 3 {
            vec![(-light, light), (light, light)]
        } else {
            vec![(0.0, thick(k))]
        };
        for (off, t) in strokes {
            match dir {
                0 => c.rect(
                    cx + off - t * 0.5,
                    0.0,
                    cx + off + t * 0.5,
                    cy + horiz * 0.5,
                    1.0,
                ),
                2 => c.rect(
                    cx + off - t * 0.5,
                    cy - horiz * 0.5,
                    cx + off + t * 0.5,
                    h,
                    1.0,
                ),
                1 => c.rect(
                    cx - vert * 0.5,
                    cy + off - t * 0.5,
                    w,
                    cy + off + t * 0.5,
                    1.0,
                ),
                _ => c.rect(
                    0.0,
                    cy + off - t * 0.5,
                    cx + vert * 0.5,
                    cy + off + t * 0.5,
                    1.0,
                ),
            }
        }
    };
    for (dir, &k) in arms.iter().enumerate() {
        draw_arm(c, dir, k);
    }
}

fn draw_block(c: &mut Canvas, cp: u32) -> bool {
    let (w, h) = (c.w as f32, c.h as f32);
    let (hw, hh) = ((w * 0.5).round(), (h * 0.5).round());
    let quad = |c: &mut Canvas, q: [bool; 4]| {
        // [upper-left, upper-right, lower-left, lower-right]
        if q[0] {
            c.rect(0.0, 0.0, hw, hh, 1.0);
        }
        if q[1] {
            c.rect(hw, 0.0, w, hh, 1.0);
        }
        if q[2] {
            c.rect(0.0, hh, hw, h, 1.0);
        }
        if q[3] {
            c.rect(hw, hh, w, h, 1.0);
        }
    };
    match cp {
        0x2580 => c.rect(0.0, 0.0, w, hh, 1.0),
        0x2581..=0x2588 => {
            let n = (cp - 0x2580) as f32;
            c.rect(0.0, (h * (1.0 - n / 8.0)).round(), w, h, 1.0);
        }
        0x2589..=0x258F => {
            let n = (0x2590 - cp) as f32;
            c.rect(0.0, 0.0, (w * n / 8.0).round(), h, 1.0);
        }
        0x2590 => c.rect(hw, 0.0, w, h, 1.0),
        0x2591 => c.rect(0.0, 0.0, w, h, 0.25),
        0x2592 => c.rect(0.0, 0.0, w, h, 0.50),
        0x2593 => c.rect(0.0, 0.0, w, h, 0.75),
        0x2594 => c.rect(0.0, 0.0, w, (h / 8.0).round(), 1.0),
        0x2595 => c.rect((w * 7.0 / 8.0).round(), 0.0, w, h, 1.0),
        0x2596 => quad(c, [false, false, true, false]),
        0x2597 => quad(c, [false, false, false, true]),
        0x2598 => quad(c, [true, false, false, false]),
        0x2599 => quad(c, [true, false, true, true]),
        0x259A => quad(c, [true, false, false, true]),
        0x259B => quad(c, [true, true, true, false]),
        0x259C => quad(c, [true, true, false, true]),
        0x259D => quad(c, [false, true, false, false]),
        0x259E => quad(c, [false, true, true, false]),
        0x259F => quad(c, [false, true, true, true]),
        _ => return false,
    }
    true
}

fn draw_braille(c: &mut Canvas, bits: u32) {
    let (w, h) = (c.w as f32, c.h as f32);
    let r = (w * 0.13).max(0.8);
    // (bit, column, row) per the Unicode braille dot numbering.
    let dots = [
        (0, 0, 0),
        (1, 0, 1),
        (2, 0, 2),
        (3, 1, 0),
        (4, 1, 1),
        (5, 1, 2),
        (6, 0, 3),
        (7, 1, 3),
    ];
    for (bit, col, row) in dots {
        if bits & (1 << bit) != 0 {
            let x = w * (0.28 + 0.44 * col as f32);
            let y = h * (0.14 + 0.24 * row as f32);
            c.shape(|px, py| (px - x).powi(2) + (py - y).powi(2) <= r * r);
        }
    }
}

fn draw_sextant(c: &mut Canvas, cp: u32) {
    let mut pattern = cp - 0x1FB00 + 1;
    if pattern >= 21 {
        pattern += 1;
    }
    if pattern >= 42 {
        pattern += 1;
    }
    let (w, h) = (c.w as f32, c.h as f32);
    let hw = (w * 0.5).round();
    let ys = [0.0, (h / 3.0).round(), (h * 2.0 / 3.0).round(), h];
    for i in 0..6 {
        if pattern & (1 << i) != 0 {
            let (col, row) = (i % 2, i / 2);
            let (x0, x1) = if col == 0 { (0.0, hw) } else { (hw, w) };
            c.rect(x0, ys[row as usize], x1, ys[row as usize + 1], 1.0);
        }
    }
}

fn draw_powerline(c: &mut Canvas, cp: u32) {
    let (w, h) = (c.w as f32, c.h as f32);
    let t = (w * 0.11).max(1.0);
    match cp {
        0xE0B0 => c.shape(|x, y| x <= w * (1.0 - (2.0 * y / h - 1.0).abs())),
        0xE0B2 => c.shape(|x, y| x >= w * (2.0 * y / h - 1.0).abs()),
        0xE0B1 => c.shape(|x, y| {
            let edge = w * (1.0 - (2.0 * y / h - 1.0).abs());
            (x - edge).abs() <= t * 0.7
        }),
        _ => c.shape(|x, y| {
            let edge = w * (2.0 * y / h - 1.0).abs();
            (x - edge).abs() <= t * 0.7
        }),
    }
}

fn draw_diagonal(c: &mut Canvas, cp: u32) {
    let (w, h) = (c.w as f32, c.h as f32);
    let t = (w * 0.11).round().max(1.0);
    let len = (w * w + h * h).sqrt();
    // Distance from the line through (0, h)-(w, 0) and through (0, 0)-(w, h).
    let rising = move |x: f32, y: f32| ((h * x + w * y - w * h) / len).abs() <= t * 0.5;
    let falling = move |x: f32, y: f32| ((h * x - w * y) / len).abs() <= t * 0.5;
    match cp {
        0x2571 => c.shape(rising),
        0x2572 => c.shape(falling),
        _ => c.shape(|x, y| rising(x, y) || falling(x, y)),
    }
}

/// Rasterises a procedural glyph at exactly `cell_w` x `cell_h`. `None` for blank patterns.
#[must_use]
pub fn rasterize(ch: char, cell_w: u32, cell_h: u32) -> Option<GlyphBitmap> {
    let cp = ch as u32;
    let mut c = Canvas::new(cell_w, cell_h);
    if let Some(arms) = lines(cp) {
        draw_lines(&mut c, arms);
    } else if let Some((n, heavy, vertical)) = dashes(cp) {
        draw_dashes(&mut c, n, heavy, vertical);
    } else if (0x256D..=0x2570).contains(&cp) {
        draw_arc(&mut c, cp);
    } else if (0x2571..=0x2573).contains(&cp) {
        draw_diagonal(&mut c, cp);
    } else if (0x2580..=0x259F).contains(&cp) {
        draw_block(&mut c, cp);
    } else if (0x2800..=0x28FF).contains(&cp) {
        draw_braille(&mut c, cp - 0x2800);
    } else if (0x1FB00..=0x1FB3B).contains(&cp) {
        draw_sextant(&mut c, cp);
    } else if (0xE0B0..=0xE0B3).contains(&cp) {
        draw_powerline(&mut c, cp);
    } else {
        return None;
    }
    let bmp = c.into_bitmap();
    bmp.data.iter().any(|&v| v > 0).then_some(bmp)
}

/// Underline pattern of [`underline`]: curly.
pub const UNDERLINE_CURLY: u8 = 1;
/// Underline pattern: dotted.
pub const UNDERLINE_DOTTED: u8 = 2;
/// Underline pattern: dashed.
pub const UNDERLINE_DASHED: u8 = 3;

/// One cell of a patterned underline stroke of thickness `t` px. The bitmap is `cell_w` wide;
/// curly is `4 t` high and centred on the underline position (its `top` is `-1.5 t`), dotted
/// and dashed are `t` high. Patterns repeat with the cell width, so they tile across cells.
#[must_use]
pub fn underline(kind: u8, cell_w: u32, t: u32) -> Option<GlyphBitmap> {
    let t = t.max(1);
    let w = cell_w as f32;
    let tf = t as f32;
    let mut c;
    match kind {
        UNDERLINE_CURLY => {
            c = Canvas::new(cell_w, 4 * t);
            let amp = 1.5 * tf;
            let mid = 2.0 * tf;
            c.shape(|x, y| {
                let phase = x / w * std::f32::consts::TAU;
                let cy = mid - amp * phase.sin();
                // Distance to the curve, approximated through its slope.
                let slope = amp * std::f32::consts::TAU / w * phase.cos();
                (y - cy).abs() / (1.0 + slope * slope).sqrt() <= tf * 0.5
            });
        }
        UNDERLINE_DOTTED => {
            c = Canvas::new(cell_w, t);
            // Two dots per cell.
            let period = w * 0.5;
            let mut x = period * 0.25;
            while x < w {
                c.rect(x, 0.0, (x + period * 0.5).min(w), tf, 1.0);
                x += period;
            }
        }
        UNDERLINE_DASHED => {
            c = Canvas::new(cell_w, t);
            c.rect(w * 0.15, 0.0, w * 0.85, tf, 1.0);
        }
        _ => return None,
    }
    let mut bmp = c.into_bitmap();
    if kind == UNDERLINE_CURLY {
        bmp.top = -(3 * i32::try_from(t).unwrap_or(1)) / 2;
    }
    bmp.data.iter().any(|&v| v > 0).then_some(bmp)
}

/// The type-guide cursor (SPEC 3.8): a serifed I-beam inside its cell, from near the cell top
/// down to the baseline, and under it, in the descender area, a small dark lamp housing (the
/// reference's "small dark lamp housing", SPEC 3.1) that carries the two amber dots. The dots
/// themselves are drawn by pass B because they are emissive.
#[must_use]
pub fn guide_cursor(cell_w: u32, cell_h: u32, baseline: f32, scale: f32) -> GlyphBitmap {
    let mut c = Canvas::new(cell_w, cell_h);
    let (w, h) = (cell_w as f32, cell_h as f32);
    let stem = (w * 0.16).round().max(1.0);
    let serif_w = (w * 0.70).round().max(3.0);
    let serif_t = (stem * 0.9).round().max(1.0);
    let top = (h * 0.06).round();
    let bottom = baseline.min(h - 1.0);
    let x = ((w - stem) * 0.5).round();
    let sx = ((w - serif_w) * 0.5).round();
    c.rect(x, top, x + stem, bottom, 1.0);
    c.rect(sx, top, sx + serif_w, top + serif_t, 1.0);
    c.rect(sx, bottom - serif_t, sx + serif_w, bottom, 1.0);
    // Housing: a rounded bar around both dots, kept inside the cell.
    let (d1, d2, r) = guide_dots(cell_w, cell_h, baseline, scale);
    let (hx0, hx1) = (d1[0] - 2.2 * r, d2[0] + 2.2 * r);
    let (hy0, hy1) = (
        (d1[1] - 2.0 * r).max(bottom + 1.0),
        (d1[1] + 2.0 * r).min(h),
    );
    let rad = ((hy1 - hy0) * 0.5).max(0.5);
    c.shape(|px, py| {
        if py < hy0 || py > hy1 || px < hx0 || px > hx1 {
            return false;
        }
        let cx = px.clamp(hx0 + rad, hx1 - rad);
        let cy = f32::midpoint(hy0, hy1);
        (px - cx).powi(2) + (py - cy).powi(2) <= rad * rad
    });
    c.into_bitmap()
}

/// The plain serifed I-beam of the bottom lamp model (SPEC 3.8, 1.1 update), from the design
/// mock and scaled with the font size `fs` (px): stem `0.12 fs` wide, centred, from `0.133 fs`
/// below the cell top to `0.133 fs` above the cell bottom; serifs `0.533 fs` wide (never wider
/// than the cell) and `0.107 fs` thick at both ends. No dots: they belong to the fixture.
#[must_use]
pub fn ibeam_cursor(cell_w: u32, cell_h: u32, fs: f32) -> GlyphBitmap {
    let mut c = Canvas::new(cell_w, cell_h);
    let (w, h) = (cell_w as f32, cell_h as f32);
    let stem = (0.12 * fs).round().max(1.0);
    let serif_w = (0.533 * fs).round().clamp(stem, w);
    let serif_t = (0.107 * fs).round().max(1.0);
    let inset = (0.133 * fs).round();
    let top = inset.min(h * 0.25);
    let bottom = (h - inset).max(h * 0.75);
    let x = ((w - stem) * 0.5).round();
    let sx = ((w - serif_w) * 0.5).round();
    c.rect(x, top, x + stem, bottom, 1.0);
    c.rect(sx, top, sx + serif_w, top + serif_t, 1.0);
    c.rect(sx, bottom - serif_t, sx + serif_w, bottom, 1.0);
    c.into_bitmap()
}

/// Positions of the two amber dots (1.5 pt diameter, SPEC 3.8) relative to the cell top-left
/// (px), and their radius. They sit in the descender area, far enough apart to read as two.
#[must_use]
pub fn guide_dots(
    cell_w: u32,
    cell_h: u32,
    baseline: f32,
    scale: f32,
) -> ([f32; 2], [f32; 2], f32) {
    let (w, h) = (cell_w as f32, cell_h as f32);
    let r = 0.75 * scale;
    let y = (baseline + (h - baseline) * 0.55).min(h - 2.0 * r);
    let dx = (w * 0.22).max(2.0 * r);
    ([w * 0.5 - dx, y], [w * 0.5 + dx, y], r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_line_tiles() {
        // The left and right columns of U+2500 must be identical so cells join with no gap.
        let b = rasterize('\u{2500}', 18, 38).unwrap();
        for y in 0..38 {
            assert_eq!(b.data[y * 18], b.data[y * 18 + 17]);
        }
    }

    #[test]
    fn vertical_line_tiles() {
        let b = rasterize('\u{2502}', 18, 38).unwrap();
        assert_eq!(&b.data[0..18], &b.data[37 * 18..38 * 18]);
    }

    #[test]
    fn underline_patterns_draw_and_tile() {
        for kind in [UNDERLINE_CURLY, UNDERLINE_DOTTED, UNDERLINE_DASHED] {
            let b = underline(kind, 18, 2).unwrap();
            assert_eq!(b.width, 18);
        }
        // Curly: left and right columns join (sine starts and ends at the same height).
        let b = underline(UNDERLINE_CURLY, 18, 2).unwrap();
        let col = |x: usize| {
            (0..b.height as usize)
                .map(|y| b.data[y * 18 + x])
                .collect::<Vec<_>>()
        };
        let (l, r) = (col(0), col(17));
        let peak = |v: &[u8]| {
            v.iter()
                .enumerate()
                .max_by_key(|(_, a)| **a)
                .map(|(i, _)| i)
        };
        assert!(peak(&l).unwrap().abs_diff(peak(&r).unwrap()) <= 1);
        assert!(underline(0, 18, 2).is_none());
    }

    fn runs(row: &[u8]) -> usize {
        let mut n = 0;
        let mut on = false;
        for &v in row {
            if v > 127 && !on {
                n += 1;
            }
            on = v > 127;
        }
        n
    }

    #[test]
    fn dashes_have_their_segment_count_and_tile() {
        let (w, h) = (18usize, 38usize);
        for (cp, n) in [
            (0x2504, 3),
            (0x2505, 3),
            (0x2508, 4),
            (0x2509, 4),
            (0x254C, 2),
            (0x254D, 2),
        ] {
            let b = rasterize(char::from_u32(cp).unwrap(), 18, 38).unwrap();
            let solid = rasterize('\u{2500}', 18, 38).unwrap();
            // The dash row is the solid line's row.
            let row = (0..h).find(|&y| solid.data[y * w + 9] == 255).unwrap();
            assert_eq!(runs(&b.data[row * w..(row + 1) * w]), n, "U+{cp:04X}");
            // Gap halves at both ends: the rhythm continues across cells.
            assert_eq!(b.data[row * w], b.data[row * w + w - 1], "U+{cp:04X}");
        }
        for (cp, n) in [
            (0x2506, 3),
            (0x2507, 3),
            (0x250A, 4),
            (0x250B, 4),
            (0x254E, 2),
            (0x254F, 2),
        ] {
            let b = rasterize(char::from_u32(cp).unwrap(), 18, 38).unwrap();
            let col: Vec<u8> = (0..h).map(|y| b.data[y * w + 8]).collect();
            assert_eq!(runs(&col), n, "U+{cp:04X}");
        }
    }

    #[test]
    fn rounded_corners_join_straight_lines() {
        let (w, h) = (18usize, 38usize);
        let hline = rasterize('\u{2500}', 18, 38).unwrap();
        let vline = rasterize('\u{2502}', 18, 38).unwrap();
        // (code point, joins right edge, joins bottom edge)
        for (cp, right, down) in [
            (0x256D, true, true),
            (0x256E, false, true),
            (0x256F, false, false),
            (0x2570, true, false),
        ] {
            let b = rasterize(char::from_u32(cp).unwrap(), 18, 38).unwrap();
            let edge_x = if right { w - 1 } else { 0 };
            for y in 0..h {
                assert_eq!(
                    b.data[y * w + edge_x],
                    hline.data[y * w + edge_x],
                    "U+{cp:04X} x edge"
                );
            }
            let edge_y = if down { h - 1 } else { 0 };
            assert_eq!(
                &b.data[edge_y * w..(edge_y + 1) * w],
                &vline.data[edge_y * w..(edge_y + 1) * w],
                "U+{cp:04X} y edge"
            );
            // The opposite edges stay empty (it is a corner, not a cross).
            let far_x = if right { 0 } else { w - 1 };
            assert!((0..h).all(|y| b.data[y * w + far_x] == 0), "U+{cp:04X}");
        }
    }

    #[test]
    fn diagonals_reach_their_corners() {
        let (w, h) = (18usize, 38usize);
        let at = |b: &GlyphBitmap, x: usize, y: usize| b.data[y * w + x];
        let rising = rasterize('\u{2571}', 18, 38).unwrap();
        assert!(at(&rising, w - 1, 0) > 0 && at(&rising, 0, h - 1) > 0 && at(&rising, 0, 0) == 0);
        let falling = rasterize('\u{2572}', 18, 38).unwrap();
        assert!(
            at(&falling, 0, 0) > 0 && at(&falling, w - 1, h - 1) > 0 && at(&falling, w - 1, 0) == 0
        );
        let cross = rasterize('\u{2573}', 18, 38).unwrap();
        assert!(at(&cross, 0, 0) > 0 && at(&cross, w - 1, 0) > 0);
    }

    #[test]
    fn half_lines_cover_only_their_half() {
        let (w, h) = (18usize, 38usize);
        let solid_h = rasterize('\u{2500}', 18, 38).unwrap();
        let row = (0..h).find(|&y| solid_h.data[y * w + 9] == 255).unwrap();
        let left = rasterize('\u{2574}', 18, 38).unwrap();
        assert!(left.data[row * w] == 255 && left.data[row * w + w - 1] == 0);
        let right = rasterize('\u{2576}', 18, 38).unwrap();
        assert!(right.data[row * w] == 0 && right.data[row * w + w - 1] == 255);
        let up = rasterize('\u{2575}', 18, 38).unwrap();
        assert!(up.data[8] == 255 && up.data[(h - 1) * w + 8] == 0);
        let down = rasterize('\u{2577}', 18, 38).unwrap();
        assert!(down.data[8] == 0 && down.data[(h - 1) * w + 8] == 255);
        // Light left, heavy right: the right half is thicker.
        let mixed = rasterize('\u{257C}', 18, 38).unwrap();
        let thick = |x: usize| (0..h).filter(|&y| mixed.data[y * w + x] > 127).count();
        assert!(thick(w - 1) > thick(0));
    }

    #[test]
    fn whole_box_range_is_procedural_and_distinct_from_solid() {
        for cp in 0x2500..=0x257F_u32 {
            let ch = char::from_u32(cp).unwrap();
            assert!(is_procedural(ch));
            assert!(rasterize(ch, 18, 38).is_some(), "U+{cp:04X}");
        }
        let solid = rasterize('\u{2500}', 18, 38).unwrap();
        for cp in [0x2504, 0x2508, 0x254C] {
            assert_ne!(
                rasterize(char::from_u32(cp).unwrap(), 18, 38).unwrap(),
                solid
            );
        }
        let square = rasterize('\u{250C}', 18, 38).unwrap();
        assert_ne!(rasterize('\u{256D}', 18, 38).unwrap(), square);
    }

    #[test]
    fn full_block_is_full() {
        let b = rasterize('\u{2588}', 9, 19).unwrap();
        assert!(b.data.iter().all(|&v| v == 255));
    }

    #[test]
    fn every_code_point_in_range_draws() {
        for cp in (0x2500..=0x259F)
            .chain(0x2801..=0x28FF)
            .chain(0x1FB00..=0x1FB3B)
        {
            let ch = char::from_u32(cp).unwrap();
            assert!(rasterize(ch, 18, 38).is_some(), "U+{cp:04X}");
        }
    }
}
