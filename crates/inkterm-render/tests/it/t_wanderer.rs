//! The visitor in the dark corner, rendering (FR-WAN-6, 8, D189): T-GOLD `wan_goldens` (the
//! default scene at T = 1.0, 4.5, 7.0, the below-ink check, a split clipped to its sheet), the
//! box containment of every frame, `wan_cost` (rasterise + upload per frame, release) and the
//! reviewer captures (env `INKTERM_WAN_CAPTURES=<dir>`, offscreen only).
//!
//! The scene is built the way the application does it: the figure is stroked by
//! `wanderer::raster` into the fixed box bitmap, uploaded with `Renderer::set_wanderer` and
//! composited by pass B between the lit paper and the ink. Goldens live in `tests/golden/*.png`
//! (T-GOLD tolerance: per-channel delta <= 2 on 99.9% of pixels); regenerate with
//! `INKTERM_UPDATE_GOLDEN=1`. Pixel comparisons honour `INKTERM_SKIP_PIXEL_GOLDENS` (D135); GPU
//! tests skip with a message when no Metal adapter exists.

#![allow(
    clippy::float_cmp,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "test harness: setup failures must fail the test"
)]

use crate::common;

use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use inkterm_render::gpu::{Gpu, Offscreen, Renderer, Strikes};
use inkterm_render::grid::{CursorStyle, GridCell, GridCursor, GridRow};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, Rect};
use inkterm_render::model::lamp::LampField;
use inkterm_render::model::look::{EffectiveLook, InkStyle, Look};
use inkterm_render::model::palette::ColorMode;
use inkterm_render::skin::{PaneFocus, Skin};
use inkterm_render::text::{TextSystem, bundled_family};
use inkterm_render::wanderer::raster::{self, Raster};
use inkterm_render::wanderer::{self, FRAMES};
use inkterm_render::window::{Chrome, PaneFrame, PaneId, SceneParams};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const GAP: f32 = 12.0;
const SCALE: f32 = 2.0;
const TOLERANCE: u8 = 2;
const MIN_MATCH: f64 = 0.999;
/// Courier Prime at 15 pt, 2x.
const CELL: (u32, u32) = (18, 38);

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn gpu() -> Option<Gpu> {
    match Gpu::new(Gpu::instance(), None) {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped: no Metal adapter ({e})");
            None
        }
    }
}

fn screen_text(r: usize, rows: usize) -> String {
    match r {
        0 => "user@inkterm ~ % ls -l".to_owned(),
        1 => "-rw-r--r--  1 user  1204 README.md".to_owned(),
        2 => "drwxr-xr-x  5 user   160 src".to_owned(),
        3 => "drwxr-xr-x  3 user    96 docs".to_owned(),
        4 => "user@inkterm ~ % cat notes.txt".to_owned(),
        5 => "The quick brown fox jumps over".to_owned(),
        6 => "the lazy dog 0123456789 {}[]()".to_owned(),
        r if r + 1 == rows => "user@inkterm ~ % ".to_owned(),
        r if r % 3 == 0 => format!("row {r:02}: sphinx of black quartz, judge my vow"),
        r if r % 3 == 1 => format!("  [{r:02}] ok  42 passed; 0 failed; 3 ignored"),
        _ => String::new(),
    }
}

struct Scene {
    r: Renderer,
    size: (u32, u32),
    geos: Vec<Geometry>,
    skins: Vec<Skin>,
    focus: PaneFocus,
    eff: EffectiveLook,
}

impl Scene {
    fn new(gpu: &Gpu, panes: usize, cols: u32, rows: u32, style: InkStyle) -> Self {
        let text = TextSystem::with_chain(&bundled_family(), None, 15.0, SCALE).expect("fonts");
        let mut r = Renderer::with_text(gpu, FORMAT, text);
        let m = r.cell_metrics();
        assert_eq!((m.cell_w, m.cell_h), CELL, "cell metrics of Courier Prime");
        let eff = Look {
            style,
            ..Look::default()
        }
        .effective();
        r.set_look(&eff, ColorMode::Ink);
        let opts = LayoutOpts::default();
        let (pw, ph) = Geometry::window_for_grid_with(cols, rows, SCALE, CELL.0, CELL.1, opts);
        let (pw, ph) = (pw as f32, ph as f32);
        let w = pw * panes as f32 + GAP * (panes as f32 - 1.0);
        let size = (w as u32, ph as u32);
        let geos: Vec<Geometry> = (0..panes)
            .map(|i| {
                let x0 = i as f32 * (pw + GAP);
                let rc = Rect {
                    x0,
                    y0: 0.0,
                    x1: x0 + pw,
                    y1: ph,
                };
                Geometry::for_pane(size.0, size.1, rc, SCALE, CELL.0, CELL.1, opts)
            })
            .collect();
        let mut skins = Vec::new();
        for (i, geo) in geos.iter().enumerate() {
            r.add_pane(PaneId(i as u32)).set_layout(geo);
            let mut skin = Skin::new();
            skin.set_layout(geo, &eff);
            skin.set_cursor(geo, &eff, Some((17, geo.rows - 1)));
            skin.snap();
            skins.push(skin);
        }
        let mut focus = PaneFocus::new();
        focus.set_focused(PaneId(0), None, &eff);
        Self {
            r,
            size,
            geos,
            skins,
            focus,
            eff,
        }
    }

    /// Fills every pane with text; `blocks` are (row, first col, last col) of full-block cells.
    fn set_text(&mut self, blocks: &[(usize, usize, usize)]) {
        for (i, geo) in self.geos.clone().iter().enumerate() {
            let content = self.r.pane_mut(PaneId(i as u32)).expect("pane");
            for row in 0..geo.rows as usize {
                let out: &mut GridRow = content.row_mut(row).expect("row");
                out.reset(geo.cols as usize, 1000 * (i as u64 + 1) + row as u64);
                let mut chars: Vec<char> = screen_text(row, geo.rows as usize).chars().collect();
                for &(r, c0, c1) in blocks {
                    if r == row && i == 0 {
                        chars.resize(chars.len().max(c1 + 1), ' ');
                        for ch in &mut chars[c0..=c1] {
                            *ch = '\u{2588}';
                        }
                    }
                }
                for (c, ch) in chars.into_iter().enumerate().take(row_len(out)) {
                    out.cells[c] = GridCell {
                        ch,
                        ..GridCell::default()
                    };
                }
            }
            content.set_cursor(Some(GridCursor {
                col: 17,
                row: geo.rows - 1,
                style: CursorStyle::IBeam,
                wide: false,
                focused: i == 0,
            }));
        }
    }

    /// The wanderer of frame `n` in pane 0 (`None`: none), as the window glue does it.
    fn set_wanderer(&mut self, n: Option<u32>, rast: &mut Raster) {
        let Some(n) = n else {
            self.r.wanderer_release();
            return;
        };
        let geo = self.geos[0];
        let (right, bottom) = (
            f64::from(geo.sheet.x1) / f64::from(SCALE),
            f64::from(geo.sheet.y1) / f64::from(SCALE),
        );
        let fig = wanderer::frame(n, right, bottom).expect("frame");
        let origin = raster::box_origin_px(right + fig.pose.x, bottom, f64::from(SCALE));
        let size = rast.size();
        let (rgba, dirty) = rast.render(&fig, origin, 1.0);
        self.r.set_wanderer(PaneId(0), origin, size, rgba, dirty);
    }

    fn light(&self) -> inkterm_render::model::lamp::LightState {
        let f = self.focus.focused().expect("focused").0 as usize;
        self.focus
            .light(self.skins[f].light_state(&self.geos[f], &self.eff))
    }

    fn render(&mut self) -> RgbaImage {
        let light = self.light();
        let frames: Vec<PaneFrame> = self
            .geos
            .iter()
            .enumerate()
            .map(|(i, &geo)| PaneFrame {
                id: PaneId(i as u32),
                geo,
                dim: self
                    .focus
                    .dim(PaneId(i as u32), self.eff.lamp.unfocused_dim),
            })
            .collect();
        for (i, skin) in self.skins.iter_mut().enumerate() {
            skin.set_lamp_dim(frames[i].dim);
            skin.update_map_with(&self.geos[i], &self.eff, &light);
            self.r.upload_pane_ink_map(PaneId(i as u32), skin.map());
        }
        let off = Offscreen::new(self.r.device(), self.size.0, self.size.1, FORMAT);
        let scene = SceneParams {
            eff: self.eff,
            light,
            flicker: 1.0,
            dim: 1.0,
            time: 0.0,
            dither: true,
            guide_dots: None,
            strikes: Strikes::default(),
        };
        self.r.force_pass_a();
        self.r
            .render_scene(&off.view, &scene, &frames, &Chrome::new());
        let bytes = off.read(self.r.device(), self.r.queue()).expect("readback");
        RgbaImage::from_raw(self.size.0, self.size.1, bytes).expect("image")
    }

    /// FR-WAN-3 for pane 0 at the scene's lamp pose.
    fn unlit(&self) -> bool {
        let geo = self.geos[0];
        let field = LampField::new(&geo, &self.eff);
        let state = self.light();
        let s = f64::from(SCALE);
        wanderer::unlit_ok(
            field.on,
            f64::from(geo.sheet.w()) / s,
            f64::from(geo.sheet.x1) / s,
            f64::from(geo.sheet.y1) / s,
            s,
            |p| field.light(&state, p) * field.vignette(p),
        )
    }
}

fn row_len(row: &GridRow) -> usize {
    row.cells.len()
}

fn frame_of(t: f64) -> u32 {
    (t * wanderer::FPS).round() as u32
}

fn compare(a: &RgbaImage, b: &RgbaImage) -> (f64, RgbaImage) {
    let mut diff = RgbaImage::new(a.width(), a.height());
    if a.dimensions() != b.dimensions() {
        return (0.0, diff);
    }
    let mut ok = 0u64;
    for ((pa, pb), pd) in a.pixels().zip(b.pixels()).zip(diff.pixels_mut()) {
        let d = (0..3).map(|k| pa[k].abs_diff(pb[k])).max().unwrap_or(0);
        if d <= TOLERANCE {
            ok += 1;
        }
        let v = d.saturating_mul(16);
        *pd = Rgba([v, v, v, 255]);
    }
    (ok as f64 / f64::from(a.width() * a.height()), diff)
}

/// Compares (or with `INKTERM_UPDATE_GOLDEN=1` writes) a golden image.
fn golden(name: &str, img: &RgbaImage) {
    let dir = repo().join("tests/golden");
    let path = dir.join(format!("{name}.png"));
    if std::env::var("INKTERM_UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(&dir).expect("golden dir");
        img.save(&path).expect("write golden");
        return;
    }
    let golden = image::open(&path)
        .unwrap_or_else(|_| panic!("{name}: golden missing; run with INKTERM_UPDATE_GOLDEN=1"))
        .to_rgba8();
    let (share, diff) = compare(img, &golden);
    if share < MIN_MATCH {
        let out = repo().join("target/golden-diff");
        std::fs::create_dir_all(&out).expect("diff dir");
        img.save(out.join(format!("{name}.actual.png")))
            .expect("save");
        diff.save(out.join(format!("{name}.diff.png")))
            .expect("save");
    }
    assert!(
        share >= MIN_MATCH,
        "{name}: only {:.3}% of pixels within +-{TOLERANCE}",
        share * 100.0
    );
}

fn differing(a: &RgbaImage, b: &RgbaImage, tol: u8) -> usize {
    a.pixels()
        .zip(b.pixels())
        .filter(|(pa, pb)| (0..3).any(|k| pa[k].abs_diff(pb[k]) > tol))
        .count()
}

// ---- containment (no GPU) ---------------------------------------------------------------

/// Every frame's strokes, widths and dots stay inside the fixed bitmap box with the glow margin
/// to spare, at both common scales: the box never has to change size during an appearance.
#[test]
fn wan_box_contains_every_frame() {
    for scale in [1.0, 2.0] {
        let mut rast = Raster::new(scale).expect("raster");
        let [w, h] = rast.size();
        assert!(f64::from(w) >= (80.0 + 12.0) * scale && f64::from(h) >= (150.0 + 12.0) * scale);
        let (right, bottom) = (700.0, 480.0);
        for n in 0..FRAMES {
            let fig = wanderer::frame(n, right, bottom).expect("frame");
            let origin = raster::box_origin_px(right + fig.pose.x, bottom, scale);
            let px = rast.render(&fig, origin, 1.0).0;
            // The outermost 2 pt ring of the box stays empty (the glow reaches 6 pt at most).
            let ring = (2.0 * scale) as usize;
            for y in 0..h as usize {
                for x in 0..w as usize {
                    if x < ring || y < ring || x + ring >= w as usize || y + ring >= h as usize {
                        assert_eq!(
                            px[(y * w as usize + x) * 4 + 3],
                            0,
                            "frame {n} at ({x},{y})"
                        );
                    }
                }
            }
        }
    }
}

/// The bitmap is premultiplied white: `(a, a, a, a)`, and the figure leaves ink in it.
#[test]
fn wan_bitmap_is_white_line_art() {
    let mut rast = Raster::new(2.0).expect("raster");
    let fig = wanderer::frame(108, 700.0, 480.0).expect("frame");
    let origin = raster::box_origin_px(700.0 + fig.pose.x, 480.0, 2.0);
    let px = rast.render(&fig, origin, 1.0).0.to_vec();
    let mut solid = 0;
    for p in px.as_chunks::<4>().0 {
        assert!(p[0] == p[3] && p[1] == p[3] && p[2] == p[3]);
        solid += usize::from(p[3] > 200);
    }
    assert!(solid > 150, "strokes reach about 0.94 alpha: {solid}");
    // Opacity scales it.
    let half = rast.render(&fig, origin, 0.5).0.to_vec();
    let sum = |v: &[u8]| v.iter().map(|&b| u64::from(b)).sum::<u64>();
    let (a, b) = (sum(&px), sum(&half));
    assert!(b * 100 < a * 55 && b * 100 > a * 45, "{b} vs {a}");
}

/// The dirty-rectangle rendering equals a fresh full render of every frame (nothing is left
/// behind outside the rectangles), and the rectangles are what changed.
#[test]
fn wan_dirty_rect_matches_full_render() {
    for scale in [1.0, 2.0] {
        let mut inc = Raster::new(scale).expect("raster");
        let (right, bottom) = (700.0, 480.0);
        let mut area = 0u64;
        for n in 0..FRAMES {
            let fig = wanderer::frame(n, right, bottom).expect("frame");
            let origin = raster::box_origin_px(right + fig.pose.x, bottom, scale);
            let a = inc.render(&fig, origin, 1.0).0.to_vec();
            let mut fresh = Raster::new(scale).expect("raster");
            let (b, rect) = fresh.render(&fig, origin, 1.0);
            assert!(a == b, "frame {n} at {scale}x differs from a fresh render");
            if let Some(r) = rect {
                area += u64::from((r[2] - r[0]) * (r[3] - r[1]));
            }
        }
        let [w, h] = inc.size();
        let full = u64::from(w * h) * u64::from(FRAMES);
        assert!(area * 10 < full * 7, "tight bounds: {area} of {full}");
    }
}

/// Every `Close` of the figure is followed by a `Move` or the end of its path (the canvas and
/// the tiny-skia builder differ for `Close` + `Line`, raster.rs `build`).
#[test]
fn wan_no_line_after_close() {
    use inkterm_render::wanderer::Seg;
    for n in 0..FRAMES {
        let fig = wanderer::frame(n, 700.0, 480.0).expect("frame");
        let paths = fig
            .items
            .iter()
            .map(|i| &i.path)
            .chain(fig.clips.iter().map(|c| &c.path));
        for p in paths {
            for w in p.windows(2) {
                if w[0] == Seg::Close {
                    assert!(matches!(w[1], Seg::Move(_)), "frame {n}: {:?}", w[1]);
                }
            }
        }
    }
}

// ---- T-GOLD -----------------------------------------------------------------------------

/// The default scene (80 x 24, fixed text, the lamp at the prompt) with the wanderer at
/// T = 1.0 (walk), 4.5 (think, dots) and 7.0 (leave).
#[test]
fn wan_goldens() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu, 1, 80, 24, InkStyle::Seasoned);
    s.set_text(&[]);
    assert!(s.unlit(), "the default scene has a dark right corner");
    let mut rast = Raster::new(f64::from(SCALE)).expect("raster");
    s.set_wanderer(None, &mut rast);
    let bare = s.render();
    for (name, t) in [("wan_t1.0", 1.0), ("wan_t4.5", 4.5), ("wan_t7.0", 7.0)] {
        s.set_wanderer(Some(frame_of(t)), &mut rast);
        let img = s.render();
        golden(name, &img);
        assert!(
            differing(&img, &bare, 8) > 300,
            "{name}: he changes the frame"
        );
    }
    // He is gone from the frame when the texture is released.
    s.set_wanderer(None, &mut rast);
    assert!(!s.r.wanderer_live());
    assert_eq!(differing(&s.render(), &bare, 0), 0);
}

/// Text over him keeps the same pixels as without him wherever the ink coverage is >= 0.999:
/// the clean style over full-block cells is exactly opaque, so every block pixel under a stroke
/// equals the frame without him, while the paper beside the blocks shows him.
#[test]
fn wan_goldens_below_ink() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu, 1, 80, 24, InkStyle::Clean);
    // Blocks over his torso at T = 4.5 (standing at R - 180).
    let geo = s.geos[0];
    let cx = (f64::from(geo.sheet.x1) / 2.0 - 180.0) * 2.0;
    let col = ((cx - f64::from(geo.grid_x)) / f64::from(geo.cell_w)) as usize;
    let rows = [17usize, 18, 19];
    let blocks: Vec<(usize, usize, usize)> = rows.iter().map(|&r| (r, col - 3, col + 2)).collect();
    s.set_text(&blocks);
    let mut rast = Raster::new(f64::from(SCALE)).expect("raster");
    s.set_wanderer(None, &mut rast);
    let bare = s.render();
    s.set_wanderer(Some(frame_of(4.5)), &mut rast);
    let with = s.render();
    // Pixels of the interior of the block cells (2 px erosion).
    let (x0, x1) = (
        geo.grid_x + (col - 3) as f32 * geo.cell_w + 2.0,
        geo.grid_x + (col + 3) as f32 * geo.cell_w - 2.0,
    );
    let (y0, y1) = (
        geo.grid_y + rows[0] as f32 * geo.cell_h + 2.0,
        geo.grid_y + (rows[2] + 1) as f32 * geo.cell_h - 2.0,
    );
    // Where the figure is drawn (alpha of the bitmap) inside the blocks.
    let fig = wanderer::frame(
        frame_of(4.5),
        f64::from(geo.sheet.x1) / 2.0,
        f64::from(geo.sheet.y1) / 2.0,
    )
    .expect("frame");
    let origin = raster::box_origin_px(
        f64::from(geo.sheet.x1) / 2.0 + fig.pose.x,
        f64::from(geo.sheet.y1) / 2.0,
        2.0,
    );
    let bmp = rast.render(&fig, origin, 1.0).0.to_vec();
    let [bw, _] = rast.size();
    let (mut under, mut bad) = (0usize, 0usize);
    for y in y0 as u32..y1 as u32 {
        for x in x0 as u32..x1 as u32 {
            let (bx, by) = (x as i32 - origin[0], y as i32 - origin[1]);
            if bx < 0 || by < 0 || bx >= bw as i32 {
                continue;
            }
            let Some(&a) = bmp.get(((by as u32 * bw + bx as u32) * 4 + 3) as usize) else {
                continue;
            };
            if a > 128 {
                under += 1;
                let (p, q) = (with.get_pixel(x, y), bare.get_pixel(x, y));
                if (0..3).any(|k| p[k].abs_diff(q[k]) > TOLERANCE) {
                    bad += 1;
                }
            }
        }
    }
    assert!(under > 80, "strokes pass over the blocks: {under}");
    assert_eq!(bad, 0, "{bad} of {under} pixels under ink changed");
    // And the paper beside the blocks does show him.
    assert!(differing(&with, &bare, 8) > 300);
}

/// In a split he is clipped to his own sheet: while he enters (T = 0.45 he is half past the right
/// edge) nothing changes in the neighbour pane or the gap, and some pixels of his pane do.
#[test]
fn wan_split_is_clipped_to_the_sheet() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu, 2, 60, 20, InkStyle::Seasoned);
    s.set_text(&[]);
    let mut rast = Raster::new(f64::from(SCALE)).expect("raster");
    s.set_wanderer(None, &mut rast);
    let bare = s.render();
    s.set_wanderer(Some(frame_of(0.45)), &mut rast);
    let with = s.render();
    golden("wan_split_enter", &with);
    let sheet = s.geos[0].sheet;
    let (mut inside, mut outside) = (0usize, 0usize);
    for (x, y, p) in with.enumerate_pixels() {
        let q = bare.get_pixel(x, y);
        if (0..3).any(|k| p[k].abs_diff(q[k]) > 0) {
            if (x as f32) < sheet.x1 {
                inside += 1;
            } else {
                outside += 1;
            }
        }
    }
    assert!(inside > 50, "he is drawn in his pane: {inside}");
    assert_eq!(outside, 0, "{outside} pixels changed past his sheet");
}

// ---- cost -------------------------------------------------------------------------------

/// FR-WAN-8 (T-BENCH): rasterise + upload per frame at 2x over a whole appearance; asserted
/// at 1.0 ms in release builds, reported in debug builds.
#[test]
fn wan_cost() {
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu, 1, 80, 24, InkStyle::Seasoned);
    s.set_text(&[]);
    let mut rast = Raster::new(f64::from(SCALE)).expect("raster");
    let geo = s.geos[0];
    let (right, bottom) = (f64::from(geo.sheet.x1) / 2.0, f64::from(geo.sheet.y1) / 2.0);
    // Warm up (texture creation, pipelines).
    s.set_wanderer(Some(100), &mut rast);
    let mut ms = Vec::new();
    for round in 0..3 {
        for n in 0..FRAMES {
            let t = std::time::Instant::now();
            let fig = wanderer::frame(n, right, bottom).expect("frame");
            let origin = raster::box_origin_px(right + fig.pose.x, bottom, 2.0);
            let size = rast.size();
            let (rgba, dirty) = rast.render(&fig, origin, 1.0);
            s.r.set_wanderer(PaneId(0), origin, size, rgba, dirty);
            if round > 0 {
                ms.push(t.elapsed().as_secs_f64() * 1e3);
            }
        }
    }
    ms.sort_by(f64::total_cmp);
    let mean = ms.iter().sum::<f64>() / ms.len() as f64;
    let (med, p99) = (ms[ms.len() / 2], ms[ms.len() * 99 / 100]);
    eprintln!(
        "wan cost (2x, {}): mean {mean:.3} ms, median {med:.3} ms, p99 {p99:.3} ms, bitmap {} bytes",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        rast.bytes()
    );
    if !cfg!(debug_assertions) {
        assert!(mean <= 1.0, "rasterise + upload {mean:.3} ms > 1.0 ms");
    }
}

// ---- captures ---------------------------------------------------------------------------

/// `INKTERM_WAN_CAPTURES=<dir>`: the default scene with the wanderer at the reviewer's times,
/// a split, and a frame with text over him. Offscreen only.
#[test]
fn wan_captures() {
    let Some(dir) = std::env::var_os("INKTERM_WAN_CAPTURES").map(PathBuf::from) else {
        eprintln!("skipped: INKTERM_WAN_CAPTURES is not set");
        return;
    };
    let Some(gpu) = gpu() else { return };
    std::fs::create_dir_all(&dir).expect("capture dir");
    let mut rast = Raster::new(f64::from(SCALE)).expect("raster");
    let mut s = Scene::new(&gpu, 1, 80, 24, InkStyle::Seasoned);
    s.set_text(&[]);
    let times = [0.5, 1.5, 2.6, 3.5, 4.0, 4.5, 5.5, 5.9, 6.5, 7.5];
    for (i, &t) in times.iter().enumerate() {
        s.set_wanderer(Some(frame_of(t)), &mut rast);
        s.render()
            .save(dir.join(format!("{i:02}_t{t}.png")))
            .expect("save");
    }
    // A split pane: he stands in the left pane and is clipped at its sheet while entering.
    let mut sp = Scene::new(&gpu, 2, 60, 20, InkStyle::Seasoned);
    sp.set_text(&[]);
    for (k, t) in [0.45, 4.5].into_iter().enumerate() {
        sp.set_wanderer(Some(frame_of(t)), &mut rast);
        sp.render()
            .save(dir.join(format!("{:02}_split_t{t}.png", times.len() + k)))
            .expect("save");
    }
    // Text over him: full-block bars across his torso and plain text lines through him.
    let geo = s.geos[0];
    let cx = (f64::from(geo.sheet.x1) / 2.0 - 180.0) * 2.0;
    let col = ((cx - f64::from(geo.grid_x)) / f64::from(geo.cell_w)) as usize;
    let mut o = Scene::new(&gpu, 1, 80, 24, InkStyle::Seasoned);
    o.set_text(&[(17, col - 6, col + 5), (19, col - 4, col + 2)]);
    o.set_wanderer(Some(frame_of(4.5)), &mut rast);
    o.render()
        .save(dir.join(format!("{:02}_text_over_t4.5.png", times.len() + 2)))
        .expect("save");
}
