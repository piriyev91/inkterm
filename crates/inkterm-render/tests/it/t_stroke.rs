//! The GPU stroke layer (M9 WP1, FR-MARK-5): `stroke_layer` unit tests (capsule AA, max blending,
//! glow extent, atlas placement, the slot cache), the neutral T-GOLD `stroke_figure` (a synthetic
//! ring and two lines, white with glow, in the dark corner) and the ignored T-BENCH `stroke_gpu`
//! (`just bench-stroke-gpu`).
//!
//! The scene is built the way the application will: `Renderer::set_figures` hands a capsule
//! figure over and `render_scene` composites it between the lit paper and the ink. The golden is a
//! crop (`tests/golden/stroke_figure.png`, T-GOLD tolerance: per-channel delta <= 2 on 99.9% of
//! pixels); regenerate with `INKTERM_UPDATE_GOLDEN=1`. Pixel comparisons honour
//! `INKTERM_SKIP_PIXEL_GOLDENS` (D135); GPU tests skip with a message when no Metal adapter exists.

#![allow(
    clippy::float_cmp,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::print_stderr,
    reason = "test harness: setup failures must fail the test"
)]

use crate::common;

use std::path::PathBuf;
use std::sync::Arc;

use image::{Rgba, RgbaImage};
use inkterm_render::gpu::{Gpu, Offscreen, Renderer, Strikes, read_buffer};
use inkterm_render::grid::{CursorStyle, GridCell, GridCursor, GridRow};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, Rect};
use inkterm_render::model::look::{EffectiveLook, InkStyle, Look};
use inkterm_render::model::palette::ColorMode;
use inkterm_render::skin::{PaneFocus, Skin};
use inkterm_render::stroke::{
    ActorDraw, Atlas, AtlasLayout, Draw, FanBuilder, FigBox, FigureDraw, FigureGeometry, Figures,
    Job, MARK_RANGE, Paint, Seg, StrokeLayer, VisitorDraw, set_cap_assert,
};
use inkterm_render::text::{TextSystem, bundled_family};
use inkterm_render::visitor::Visitor;
use inkterm_render::wanderer::Anchor;
use inkterm_render::window::{Chrome, PaneFrame, PaneId, SceneParams};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const TOLERANCE: u8 = 2;
const MIN_MATCH: f64 = 0.999;
const TITLEBAR_PT: f32 = 28.0;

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

// ---- the stroke layer on its own ---------------------------------------------------------

struct Layer {
    gpu: Gpu,
    layout: AtlasLayout,
    atlas: Atlas,
    stroke: StrokeLayer,
}

impl Layer {
    fn new(gpu: Gpu) -> Self {
        let layout = AtlasLayout::for_scale(2.0);
        let atlas = Atlas::new(&gpu.device, layout);
        let stroke = StrokeLayer::new(&gpu.device, &gpu.queue);
        Self {
            gpu,
            layout,
            atlas,
            stroke,
        }
    }

    /// Renders `jobs` and reads the whole atlas back (`w` x `h`, RGBA8).
    fn render(&mut self, jobs: &[Job<'_>]) -> (Vec<u8>, u32, u32) {
        let mut enc = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let _ = self.stroke.encode(&mut enc, &self.atlas, jobs);
        read_atlas(&self.gpu, enc, &self.atlas)
    }
}

/// Appends the readback of the whole `atlas` to `enc`, submits it and returns the RGBA8 pixels.
fn read_atlas(gpu: &Gpu, mut enc: wgpu::CommandEncoder, atlas: &Atlas) -> (Vec<u8>, u32, u32) {
    let [w, h] = atlas.layout.size();
    let row = (w * 4).div_ceil(256) * 256;
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &atlas.tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([enc.finish()]);
    let raw = read_buffer(&gpu.device, &buf).expect("readback");
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let o = (y * row) as usize;
        out.extend_from_slice(&raw[o..o + (w * 4) as usize]);
    }
    (out, w, h)
}

const fn seg_c(a: [f32; 2], b: [f32; 2], hw: f32, alpha: f32) -> Seg {
    Seg { a, b, hw, alpha }
}

fn seg(a: [f32; 2], b: [f32; 2], hw: f32, alpha: f32) -> Seg {
    seg_c(a, b, hw, alpha)
}

/// Coverage (the alpha byte) at atlas pixel (x, y).
fn cov(px: &[u8], w: u32, x: u32, y: u32) -> u8 {
    px[((y * w + x) * 4 + 3) as usize]
}

/// A horizontal segment's coverage profile follows `clamp(0.5 - d, 0, 1)` with `d` the distance of
/// the pixel centre to the segment minus the half width: full inside, 0.5 on the edge, 0 one
/// pixel beyond; the cap is round.
#[test]
fn stroke_capsule_aa_profile() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let r = l.layout.region(1);
    let segs = [seg([10.5, 20.5], [30.5, 20.5], 2.0, 1.0)];
    let (px, w, _) = l.render(&[Job {
        region: r,
        segs: &segs,
        draws: &[],
        glow: 0.0,
        radius_px: 0.0,
    }]);
    let at = |x: u32, y: u32| cov(&px, w, r[0] + x, r[1] + y);
    // Column 20: rows 18..22 -> 0.5, 1, 1, 1, 0.5; 17 and 23 -> 0.
    let col: Vec<u8> = (16..25).map(|y| at(20, y)).collect();
    let want = [0u8, 0, 128, 255, 255, 255, 128, 0, 0];
    for (i, (g, e)) in col.iter().zip(want).enumerate() {
        assert!(g.abs_diff(e) <= 1, "row {}: {g} vs {e} ({col:?})", 16 + i);
    }
    // Round cap: on the axis the edge is at x = 10.5 - 2 = 8.5 -> pixel 8 is half covered.
    assert!(at(8, 20).abs_diff(128) <= 1 && at(7, 20) == 0 && at(9, 20) == 255);
    // At 45 degrees from the cap centre the round cap's edge is at the radius: pixel (9, 19)
    // has its centre at (9.5, 19.5), distance sqrt(2) = 1.41 from (10.5, 20.5), inside the cap.
    assert_eq!(at(9, 19), 255);
    // Pixel (8, 18): centre (8.5, 18.5), distance sqrt(8) = 2.83 -> d = 0.83 -> 0.
    assert_eq!(at(8, 18), 0);
    // Alpha scales the coverage.
    let half = [seg([10.5, 20.5], [30.5, 20.5], 2.0, 0.5)];
    let (px, w, _) = l.render(&[Job {
        region: r,
        segs: &half,
        draws: &[],
        glow: 0.0,
        radius_px: 0.0,
    }]);
    assert!(cov(&px, w, r[0] + 20, r[1] + 20).abs_diff(128) <= 1);
}

static ONE: [Seg; 1] = [seg_c([10.5, 20.5], [30.5, 20.5], 2.0, 0.94)];
static TWO: [Seg; 2] = [
    seg_c([10.5, 20.5], [30.5, 20.5], 2.0, 0.94),
    seg_c([10.5, 20.5], [30.5, 20.5], 2.0, 0.94),
];
static ELL: [Seg; 2] = [
    seg_c([10.5, 10.5], [30.5, 10.5], 2.0, 0.94),
    seg_c([30.5, 10.5], [30.5, 30.5], 2.0, 0.94),
];

/// `Max` blending: overlapping segments of one figure never add up.
#[test]
fn stroke_max_blend_does_not_double() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let r = l.layout.region(1);
    let (one, two, ell) = (&ONE, &TWO, &ELL);
    let job = |segs: &'static [Seg]| Job {
        region: r,
        segs,
        draws: &[],
        glow: 0.0,
        radius_px: 0.0,
    };
    let (a, w, _) = l.render(&[job(one)]);
    let (b, _, _) = l.render(&[job(two)]);
    let (c, _, _) = l.render(&[job(ell)]);
    let region = |px: &[u8]| -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..r[3] {
            for x in 0..r[2] {
                v.push(cov(px, w, r[0] + x, r[1] + y));
            }
        }
        v
    };
    assert_eq!(region(&a), region(&b), "two identical strokes equal one");
    let peak = *region(&a).iter().max().unwrap();
    assert_eq!(
        peak,
        (0.94f32 * 255.0).round() as u8,
        "0.94, not the 1.88 of an add"
    );
    // The join of the L: nothing above the single stroke's value.
    assert_eq!(*region(&c).iter().max().unwrap(), peak);
    assert_eq!(cov(&c, w, r[0] + 30, r[1] + 10), peak);
}

/// Distance of pixel (x, y)'s centre to the horizontal axis segment (10.5..30.5, 20.5).
fn dist_to_axis(x: u32, y: u32) -> f32 {
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let cx = px.clamp(10.5, 30.5);
    ((px - cx).powi(2) + (py - 20.5).powi(2)).sqrt()
}

/// The glow reaches at most `3 r` beyond the edge (three box passes), is monotone, and a glow-less
/// stroke has no halo.
#[test]
fn stroke_glow_extent_is_within_three_radii() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let r = l.layout.region(1);
    let segs = [seg([10.5, 20.5], [30.5, 20.5], 1.0, 0.94)];
    let radius = 2.4;
    let (with, w, _) = l.render(&[Job {
        region: r,
        segs: &segs,
        draws: &[],
        glow: 0.4,
        radius_px: radius,
    }]);
    let (bare, _, _) = l.render(&[Job {
        region: r,
        segs: &segs,
        draws: &[],
        glow: 0.0,
        radius_px: radius,
    }]);
    let mut reach = 0.0f32;
    let mut halo = 0u32;
    for y in 0..r[3] {
        for x in 0..r[2] {
            let (g, b) = (
                cov(&with, w, r[0] + x, r[1] + y),
                cov(&bare, w, r[0] + x, r[1] + y),
            );
            assert!(g >= b, "the glow only adds");
            let d = dist_to_axis(x, y);
            if d > 1.0 + 1.0 {
                // Beyond the stroke edge and its AA pixel: bare is empty.
                assert_eq!(b, 0, "no halo without glow at ({x}, {y})");
            }
            if g > 0 {
                reach = reach.max(d - 1.0);
            }
            if g > b {
                halo += 1;
            }
        }
    }
    assert!(halo > 40, "a visible halo: {halo}");
    // 3 passes of tap radius floor(r + 0.5) = 2 each, plus the pixel centre and AA edge.
    assert!(reach <= 3.0 * radius + 1.0, "reach {reach}");
    assert!(reach >= radius, "reach {reach}");
    // Monotone away from the line at the middle column.
    let col: Vec<u8> = (21..30)
        .map(|y| cov(&with, w, r[0] + 20, r[1] + y))
        .collect();
    assert!(col.windows(2).all(|p| p[0] >= p[1]), "{col:?}");
    // At the stroke centre `a + g * blur * (1 - a)` adds at most `0.4 * 0.06` to a = 0.94.
    let (c_with, c_bare) = (
        cov(&with, w, r[0] + 20, r[1] + 20),
        cov(&bare, w, r[0] + 20, r[1] + 20),
    );
    assert!(
        c_with >= c_bare && c_with - c_bare <= 7,
        "{c_with} vs {c_bare}"
    );
}

/// Jobs land in their own region and nowhere else.
#[test]
fn stroke_atlas_placement() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let segs = [seg([6.5, 23.5], [40.5, 23.5], 2.0, 1.0)];
    let (r1, r3) = (l.layout.region(1), l.layout.region(3));
    let jobs = [
        Job {
            region: r1,
            segs: &segs,
            draws: &[],
            glow: 0.4,
            radius_px: 1.0,
        },
        Job {
            region: r3,
            segs: &segs,
            draws: &[],
            glow: 0.0,
            radius_px: 0.0,
        },
    ];
    let (px, w, h) = l.render(&jobs);
    let inside =
        |r: [u32; 4], x: u32, y: u32| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3];
    let (mut n1, mut n3, mut stray) = (0, 0, 0);
    for y in 0..h {
        for x in 0..w {
            let a = cov(&px, w, x, y);
            if a == 0 {
                continue;
            }
            if inside(r1, x, y) {
                n1 += 1;
            } else if inside(r3, x, y) {
                n3 += 1;
            } else {
                stray += 1;
            }
        }
    }
    assert_eq!(stray, 0, "pixels outside the regions");
    assert!(n1 > 100 && n3 > 100, "{n1} {n3}");
    // Region 2 (between them) and region 0 stay empty; the same stroke sits at the same place in
    // both regions (the glow makes region 1 a superset).
    let r2 = l.layout.region(2);
    assert!((0..r2[3]).all(|y| (0..r2[2]).all(|x| cov(&px, w, r2[0] + x, r2[1] + y) == 0)));
    assert_eq!(
        cov(&px, w, r1[0] + 20, r1[1] + 23),
        cov(&px, w, r3[0] + 20, r3[1] + 23)
    );
}

// ---- scenes through the renderer ---------------------------------------------------------

fn screen_text(r: usize, rows: usize) -> String {
    match r {
        0 => "user@inkterm ~ % make test".to_owned(),
        1 => "   Compiling inkterm-render v0.1.0".to_owned(),
        2 => "    Finished `test` profile in 3.1s".to_owned(),
        3 => "test result: ok. 112 passed; 0 failed".to_owned(),
        r if r + 1 == rows => "user@inkterm ~ % ".to_owned(),
        r if r % 3 == 0 => format!("row {r:02}: sphinx of black quartz, judge my vow"),
        r if r % 3 == 1 => format!("  [{r:02}] ok  42 passed; 0 failed; 3 ignored"),
        _ => String::new(),
    }
}

const SCALE: f32 = 2.0;
/// Side of the synthetic figure's art in px.
const ART_PX: u32 = 47;

/// One pane under the title-bar strip, lamp theme (the top-right corner is dark).
struct Scene {
    r: Renderer,
    size: (u32, u32),
    geo: Geometry,
    skin: Skin,
    focus: PaneFocus,
    eff: EffectiveLook,
}

impl Scene {
    fn new(gpu: &Gpu) -> Self {
        let text = TextSystem::with_chain(&bundled_family(), None, 15.0, SCALE).expect("fonts");
        let mut r = Renderer::with_text(gpu, FORMAT, text);
        let m = r.cell_metrics();
        let eff = Look {
            style: InkStyle::Seasoned,
            ..Look::default()
        }
        .effective();
        r.set_look(&eff, ColorMode::Ink);
        let opts = LayoutOpts {
            top_inset_pt: TITLEBAR_PT,
            ..LayoutOpts::default()
        };
        let (w, h) = Geometry::window_for_grid_with(80, 24, SCALE, m.cell_w, m.cell_h, opts);
        let rc = Rect {
            x0: 0.0,
            y0: 0.0,
            x1: w as f32,
            y1: h as f32,
        };
        let geo = Geometry::for_pane(w, h, rc, SCALE, m.cell_w, m.cell_h, opts);
        r.add_pane(PaneId(0)).set_layout(&geo);
        let mut skin = Skin::new();
        skin.set_layout(&geo, &eff);
        skin.set_cursor(&geo, &eff, Some((17, geo.rows - 1)));
        skin.snap();
        let mut focus = PaneFocus::new();
        focus.set_focused(PaneId(0), None, &eff);
        let mut s = Self {
            r,
            size: (w, h),
            geo,
            skin,
            focus,
            eff,
        };
        s.set_text();
        s
    }

    fn set_text(&mut self) {
        let geo = self.geo;
        let content = self.r.pane_mut(PaneId(0)).expect("pane");
        for row in 0..geo.rows as usize {
            let out: &mut GridRow = content.row_mut(row).expect("row");
            out.reset(geo.cols as usize, 1000 + row as u64);
            for (c, ch) in screen_text(row, geo.rows as usize)
                .chars()
                .enumerate()
                .take(out.cells.len())
            {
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
            focused: true,
        }));
    }

    fn render(&mut self) -> RgbaImage {
        let light = self
            .focus
            .light(self.skin.light_state(&self.geo, &self.eff));
        let frame = PaneFrame {
            id: PaneId(0),
            geo: self.geo,
            dim: self.focus.dim(PaneId(0), self.eff.lamp.unfocused_dim),
        };
        self.skin.set_lamp_dim(frame.dim);
        self.skin.update_map_with(&self.geo, &self.eff, &light);
        self.r.upload_pane_ink_map(PaneId(0), self.skin.map());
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
            .render_scene(&off.view, &scene, &[frame], &Chrome::new());
        let bytes = off.read(self.r.device(), self.r.queue()).expect("readback");
        RgbaImage::from_raw(self.size.0, self.size.1, bytes).expect("image")
    }

    fn passes(&self) -> u64 {
        self.r.figures().layer().map_or(0, StrokeLayer::passes)
    }

    /// The band above the grid (strip + padding), where the figure is clipped to.
    fn band(&self) -> [f32; 4] {
        let s = self.geo.sheet;
        [s.x0, s.y0, s.x1, self.geo.grid_y]
    }

    /// A synthetic figure in the top-right band: a ring and two lines (a plus), white, with glow.
    fn figure(&self, version: u64, fade: f32, glow: f32) -> FigureDraw {
        // The art is 47 px square in the top-left of the (72 px, D238) slot; the slot's overhang
        // past the sheet is clipped, so the golden of the former 47 px slot stays valid.
        let side = ART_PX;
        FigureDraw {
            pane: PaneId(0),
            origin: [self.geo.sheet.x1 as i32 - 12 - side as i32, 18],
            clip: self.band(),
            colour: [1.0; 3],
            fade,
            geometry: Arc::new(synthetic(side as f32, glow)),
            version,
        }
    }
}

/// A ring (48 capsules) and two crossing lines, centred in a `side` px square.
fn synthetic(side: f32, glow: f32) -> FigureGeometry {
    let c = side / 2.0;
    let r = side * 0.3;
    let pt = |i: usize| {
        let a = std::f32::consts::TAU * (i % 48) as f32 / 48.0;
        [c + r * a.cos(), c + r * a.sin()]
    };
    let mut capsules: Vec<Seg> = (0..48).map(|i| seg(pt(i), pt(i + 1), 0.9, 0.94)).collect();
    let k = r * 0.5;
    capsules.push(seg([c - k, c - k], [c + k, c + k], 0.9, 0.94));
    capsules.push(seg([c + k, c - k], [c - k, c + k], 0.9, 0.94));
    FigureGeometry {
        capsules,
        draws: Vec::new(),
        glow,
        radius_px: 1.2,
    }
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

fn crop(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> RgbaImage {
    image::imageops::crop_imm(img, x, y, w.min(img.width() - x), h.min(img.height() - y)).to_image()
}

/// Pixels (x, y) that differ by more than `tol` in some colour channel.
fn changed(a: &RgbaImage, b: &RgbaImage, tol: u8) -> Vec<(u32, u32)> {
    a.enumerate_pixels()
        .filter(|(x, y, p)| {
            let q = b.get_pixel(*x, *y);
            (0..3).any(|k| p[k].abs_diff(q[k]) > tol)
        })
        .map(|(x, y, _)| (x, y))
        .collect()
}

/// T-ACT `t_actor`: a solid actor covers its box and nothing else, next to a mark in the same
/// pane; the fade mixes it with the paper; a slot given to another bitmap shows no old pixel;
/// without actors the atlas is released.
#[test]
fn actors_are_composited_like_the_other_figures() {
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu);
    let clean = s.render();
    let side = AtlasLayout::for_scale(SCALE).a;
    let at = [s.size.0 as i32 - side as i32 - 60, 300];
    let actor = |rgba: [u8; 4], fade: f32, version: u64| ActorDraw {
        pane: PaneId(0),
        origin: at,
        fade,
        rgba: Arc::new(rgba.repeat((side * side) as usize)),
        version,
    };
    let inside = |(x, y): (u32, u32)| {
        let (dx, dy) = (x as i32 - at[0], y as i32 - at[1]);
        (0..side as i32).contains(&dx) && (0..side as i32).contains(&dy)
    };
    // Blank paper in the box, so that no ink covers the actor.
    let centre = (at[0] as u32 + side / 2, at[1] as u32 + side / 2);

    s.r.set_figures(&[s.figure(1, 1.0, 0.0)]);
    let marked = s.render();
    s.r.set_actors(&[actor([0, 255, 0, 255], 1.0, 1)]);
    let both = s.render();
    let diff = changed(&marked, &both, 1);
    assert!(diff.iter().all(|&p| inside(p)), "only the box changes");
    assert!(diff.len() as u32 > side * side * 9 / 10);
    let green = both.get_pixel(centre.0, centre.1).0;
    assert!(green[1] > 250 && green[0] < 5 && green[2] < 5, "{green:?}");

    // Half faded: between the paper and the full colour.
    s.r.set_actors(&[actor([0, 255, 0, 255], 0.5, 1)]);
    let half = s.render().get_pixel(centre.0, centre.1).0;
    let paper = marked.get_pixel(centre.0, centre.1).0;
    assert!(
        half[0] > 5 && half[0] < paper[0].max(6),
        "{half:?} {paper:?}"
    );

    // A new version replaces every pixel, transparent ones too.
    s.r.set_actors(&[actor([0; 4], 1.0, 2)]);
    assert!(changed(&marked, &s.render(), 1).is_empty());

    s.r.set_figures(&[]);
    assert!(s.r.figure_atlas().is_some(), "an actor still needs it");
    s.r.set_actors(&[]);
    assert!(s.r.figure_atlas().is_none());
    assert!(changed(&clean, &s.render(), 1).is_empty());
}

/// T-GOLD `stroke_figure`: the synthetic figure in the dark top-right corner pins the whole
/// pipeline (coverage, glow, atlas, composite). The figure only changes pixels inside its clip
/// band, and ending it removes every trace and releases the atlas.
#[test]
fn stroke_figure() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu);
    let bare = s.render();
    let f = s.figure(1, 1.0, 0.4);
    s.r.set_figures(std::slice::from_ref(&f));
    let img = s.render();
    let px = changed(&img, &bare, 0);
    assert!(
        px.len() > 150,
        "the figure is visible ({} pixels)",
        px.len()
    );
    let band = s.band();
    for (x, y) in px {
        let (fx, fy) = (x as f32, y as f32);
        assert!(
            fx >= band[0] && fy >= band[1] && fx < band[2] && fy < band[3],
            "({x}, {y}) outside the band {band:?}"
        );
    }
    let x1 = s.geo.sheet.x1 as u32;
    golden("stroke_figure", &crop(&img, x1 - 300, 0, 300, 120));
    s.r.set_figures(&[]);
    assert_eq!(
        changed(&s.render(), &bare, 0).len(),
        0,
        "gone after the end"
    );
    assert!(s.r.figure_atlas().is_none());
}

/// A slot is rendered once per geometry version; the fade and colour only change the composite;
/// no glow skips the blur passes; the end releases the atlas.
#[test]
fn stroke_slot_cache_and_passes() {
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu);
    let _ = s.render();
    assert!(
        s.r.figure_atlas().is_none() && s.passes() == 0,
        "idle: nothing allocated"
    );
    let mut f = s.figure(1, 0.0, 0.4);
    s.r.set_figures(std::slice::from_ref(&f));
    let first = s.render();
    // Coverage + 6 blur + combine.
    assert_eq!(s.passes(), 8);
    assert_eq!(
        s.r.figure_atlas().expect("atlas").layout,
        AtlasLayout::for_scale(SCALE)
    );
    f.fade = 1.0;
    s.r.set_figures(std::slice::from_ref(&f));
    let a = s.render();
    f.fade = 0.5;
    s.r.set_figures(std::slice::from_ref(&f));
    let b = s.render();
    f.fade = 1.0;
    s.r.set_figures(std::slice::from_ref(&f));
    let c = s.render();
    assert_eq!(s.passes(), 8, "fade changes only the composite");
    assert!(!changed(&a, &b, 0).is_empty() && !changed(&b, &c, 0).is_empty());
    assert_eq!(changed(&a, &c, 0).len(), 0, "same state, same pixels");
    assert!(!changed(&first, &a, 0).is_empty());
    // A colour change: composite only.
    f.colour = [0.5; 3];
    s.r.set_figures(std::slice::from_ref(&f));
    let _ = s.render();
    assert_eq!(s.passes(), 8);
    // A new version renders again; without glow: coverage + combine only.
    let g = s.figure(2, 1.0, 0.0);
    s.r.set_figures(&[g]);
    let _ = s.render();
    assert_eq!(s.passes(), 10);
    s.r.set_figures(&[]);
    let _ = s.render();
    assert!(s.r.figure_atlas().is_none());
    assert_eq!(s.passes(), 10);
}

/// The composite uses the atlas colour: a grey texel (0.5, 0.5, 0.5, 1) over the paper with a
/// white box colour gives mid grey, not white (`c.rgb * t.rgb * c.a`).
#[test]
fn stroke_composite_uses_the_atlas_colour() {
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu);
    let bare = s.render();
    let layout = AtlasLayout::for_scale(SCALE);
    let (w, h) = (layout.w0, layout.h0);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 40..80 {
        for x in 40..80 {
            let o = ((y * w + x) * 4) as usize;
            rgba[o..o + 4].copy_from_slice(&[128, 128, 128, 255]);
        }
    }
    let sheet = s.geo.sheet;
    let origin = [
        sheet.x1 as i32 - w as i32 - 20,
        sheet.y1 as i32 - h as i32 - 20,
    ];
    s.r.set_wanderer(PaneId(0), origin, [w, h], &rgba, None);
    let img = s.render();
    // Inside the square: alpha 1 replaces the paper by colour x texel = linear 0.5 -> sRGB ~188.
    let p = img.get_pixel((origin[0] + 60) as u32, (origin[1] + 60) as u32);
    assert!(p[0].abs_diff(188) <= 3 && p[1].abs_diff(188) <= 3, "{p:?}");
    assert!(!changed(&img, &bare, 8).is_empty());
}

/// The wanderer's CPU upload and a figure share the atlas: both show, neither disturbs the other,
/// and the atlas stays until the last one ends.
#[test]
fn stroke_wanderer_region_and_figures_coexist() {
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu);
    let bare = s.render();
    let layout = AtlasLayout::for_scale(SCALE);
    // A white square in region 0, near the bottom-right of the sheet.
    let (w, h) = (layout.w0, layout.h0);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 40..80 {
        for x in 40..80 {
            let o = ((y * w + x) * 4) as usize;
            rgba[o..o + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    let sheet = s.geo.sheet;
    let origin = [
        sheet.x1 as i32 - w as i32 - 20,
        sheet.y1 as i32 - h as i32 - 20,
    ];
    s.r.set_wanderer(PaneId(0), origin, [w, h], &rgba, None);
    assert!(s.r.wanderer_live());
    let wan = s.render();
    assert!(
        changed(&wan, &bare, 8).len() > 1000,
        "the wanderer's square shows"
    );
    let f = s.figure(1, 1.0, 0.4);
    s.r.set_figures(std::slice::from_ref(&f));
    let both = s.render();
    let more = changed(&both, &wan, 0);
    assert!(more.len() > 40);
    assert!(more.iter().all(|&(_, y)| (y as f32) < f.clip[3]));
    // The figure ends: the wanderer stays, the atlas stays.
    s.r.set_figures(&[]);
    assert!(s.r.figure_atlas().is_some());
    assert_eq!(changed(&s.render(), &wan, 0).len(), 0);
    // The wanderer ends too: everything is released.
    s.r.wanderer_release();
    assert!(s.r.figure_atlas().is_none() && !s.r.wanderer_live());
    assert_eq!(changed(&s.render(), &bare, 0).len(), 0);
}

/// A visitor resizes region 0 when it comes and when it goes, so the atlas is made anew under a
/// living mark and a living actor: both are there on the very frame of either change, and the
/// visitor on top of them changes no pixel of theirs (FR-VIS-7, D390).
#[test]
fn stroke_visitor_comes_and_goes_beside_a_mark_and_an_actor() {
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu);
    let sheet = s.geo.sheet;
    let k = f64::from(SCALE);
    let anchor = Anchor {
        right: f64::from(sheet.x1) / k,
        bottom: f64::from(sheet.y1) / k,
        top: f64::from(sheet.y0) / k,
    };
    let draw = |v: Visitor, n: u32| {
        let f = v.frame(n, &anchor).expect("frame");
        let region = v.region_px(k).expect("region");
        let (origin, size) = f.box_px(k, region);
        VisitorDraw {
            pane: PaneId(0),
            region,
            origin,
            size,
            draws: f.draws(k, origin),
            fade: f.fade,
            soft: f.soft_px(k),
        }
    };
    let side = AtlasLayout::for_scale(SCALE).a;
    let actor = ActorDraw {
        pane: PaneId(0),
        origin: [sheet.x0 as i32 + 40, sheet.y1 as i32 - side as i32 - 40],
        rgba: Arc::new([0u8, 255, 0, 255].repeat((side * side) as usize)),
        fade: 1.0,
        version: 1,
    };
    let bare = s.render();
    let mark = s.figure(1, 1.0, 0.4);
    s.r.set_figures(std::slice::from_ref(&mark));
    s.r.set_actors(std::slice::from_ref(&actor));
    let before = s.render();
    assert!(changed(&before, &bare, 8).len() > 1000, "mark and actor");
    // One after the other without a release between them, then the end.
    for (v, n) in [(Visitor::Duck, 150), (Visitor::Imp, 200)] {
        s.r.set_visitor(draw(v, n));
        let d = draw(v, n);
        let with = s.render();
        let more = changed(&with, &before, 0);
        assert!(more.len() > 1000, "{v:?} shows");
        let inside = |&(x, y): &(u32, u32)| {
            let (x, y) = (x as i32 - d.origin[0], y as i32 - d.origin[1]);
            (0..d.size[0] as i32).contains(&x) && (0..d.size[1] as i32).contains(&y)
        };
        assert!(more.iter().all(inside), "{v:?}: only its box changes");
    }
    s.r.wanderer_release();
    assert_eq!(changed(&s.render(), &before, 0).len(), 0, "both stay");
    // Father Frost's bitmap after a visitor: region 0 has his size again.
    let l = AtlasLayout::for_scale(SCALE);
    s.r.set_visitor(draw(Visitor::Duck, 150));
    let _ = s.render();
    let white = vec![255u8; (l.w0 * l.h0 * 4) as usize];
    let at = [
        sheet.x1 as i32 - l.w0 as i32 - 20,
        sheet.y1 as i32 - l.h0 as i32 - 20,
    ];
    s.r.set_wanderer(PaneId(0), at, [l.w0, l.h0], &white, None);
    let frost = changed(&s.render(), &before, 0);
    assert!(frost.len() > (l.w0 * l.h0 / 2) as usize);
    s.r.wanderer_release();
    assert_eq!(changed(&s.render(), &before, 0).len(), 0);
}

// ---- slot lifecycle (stale pixels, duplicate draws, caps) ------------------------------------

fn mark_draw(pane: u32, origin: [i32; 2], capsules: Vec<Seg>, version: u64) -> FigureDraw {
    FigureDraw {
        pane: PaneId(pane),
        origin,
        clip: [0.0, 0.0, 4000.0, 4000.0],
        colour: [1.0; 3],
        fade: 1.0,
        geometry: Arc::new(FigureGeometry {
            capsules,
            draws: Vec::new(),
            glow: 0.0,
            radius_px: 0.0,
        }),
        version,
    }
}

/// A horizontal bar across a slot, `y` px from its top, from `x0` to `x1`.
fn bar(y: f32, x0: f32, x1: f32) -> Seg {
    seg([x0, y], [x1, y], 2.0, 1.0)
}

/// Drives `Figures` the way the renderer does: `set_figures`, then `prepare`, then reads the atlas.
struct Fig {
    gpu: Gpu,
    figs: Figures,
}

impl Fig {
    fn new(gpu: Gpu) -> Self {
        let figs = Figures::new(&gpu.device, &gpu.queue);
        Self { gpu, figs }
    }

    fn encoder(&self) -> wgpu::CommandEncoder {
        self.gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None })
    }

    /// One frame; `None` when nothing is alive (no atlas).
    fn frame(&mut self, marks: &[FigureDraw]) -> Option<(Vec<u8>, AtlasLayout)> {
        self.figs.set_figures(marks);
        let mut enc = self.encoder();
        self.figs
            .prepare(&mut enc, SCALE, (4000, 4000), &|_| Some(0));
        let atlas = self.figs.atlas()?;
        let layout = atlas.layout;
        let (px, _, _) = read_atlas(&self.gpu, enc, atlas);
        Some((px, layout))
    }
}

/// Number of pixels with coverage in atlas region `k` (`[x, y, w, h]` from the layout).
fn region_cov(px: &[u8], layout: &AtlasLayout, k: usize) -> usize {
    let [rx, ry, rw, rh] = layout.region(k);
    let w = layout.size()[0];
    (0..rh)
        .flat_map(|y| (0..rw).map(move |x| (x, y)))
        .filter(|&(x, y)| cov(px, w, rx + x, ry + y) != 0)
        .count()
}

/// Pane A's mark ends, pane B takes the slot with an empty geometry: no pixel of A remains.
#[test]
fn stroke_slot_reuse_across_panes_is_clear() {
    let Some(gpu) = gpu() else { return };
    let mut f = Fig::new(gpu);
    let a = mark_draw(1, [10, 10], vec![bar(20.0, 6.0, 60.0)], 1);
    let (px, l) = f.frame(&[a]).expect("atlas");
    assert!(region_cov(&px, &l, 1) > 100, "A is drawn");
    let b = mark_draw(2, [300, 10], Vec::new(), 1);
    let (px, l) = f.frame(&[b]).expect("atlas");
    assert_eq!(region_cov(&px, &l, 1), 0, "no A pixels at B's slot");
}

/// The same pane's geometry changes to nothing (a version bump): the slot is cleared.
#[test]
fn stroke_version_bump_to_empty_geometry_clears() {
    let Some(gpu) = gpu() else { return };
    let mut f = Fig::new(gpu);
    let (px, l) = f
        .frame(&[mark_draw(1, [10, 10], vec![bar(20.0, 6.0, 60.0)], 1)])
        .expect("atlas");
    assert!(region_cov(&px, &l, 1) > 100);
    let (px, l) = f
        .frame(&[mark_draw(1, [10, 10], Vec::new(), 2)])
        .expect("atlas");
    assert_eq!(region_cov(&px, &l, 1), 0);
}

/// A slot freed without a new owner is cleared too, and its neighbour keeps its pixels.
#[test]
fn stroke_freed_slot_is_cleared() {
    let Some(gpu) = gpu() else { return };
    let mut f = Fig::new(gpu);
    let a = mark_draw(1, [10, 10], vec![bar(20.0, 6.0, 60.0)], 1);
    let b = mark_draw(2, [300, 10], vec![bar(30.0, 6.0, 60.0)], 1);
    let (px, l) = f.frame(&[a, b.clone()]).expect("atlas");
    let kept = region_cov(&px, &l, 2);
    assert!(region_cov(&px, &l, 1) > 100 && kept > 100);
    let (px, l) = f.frame(&[b]).expect("atlas");
    assert_eq!(region_cov(&px, &l, 1), 0, "the freed slot is clear");
    assert_eq!(region_cov(&px, &l, 2), kept, "B is untouched");
}

/// A pane that lists two draws shows the last one only, in one slot.
#[test]
fn stroke_duplicate_pane_draws_keep_the_last() {
    let Some(gpu) = gpu() else { return };
    let mut f = Fig::new(gpu);
    let first = mark_draw(1, [10, 10], vec![bar(10.0, 4.0, 20.0)], 1);
    let last = mark_draw(1, [200, 10], vec![bar(40.0, 40.0, 66.0)], 2);
    let (px, l) = f.frame(&[first, last]).expect("atlas");
    let (boxes, count) = f.figs.boxes();
    assert_eq!(count, 2, "one slot in use");
    assert_eq!(boxes[1].dst[0], 200.0, "the last draw is composited");
    assert_eq!(boxes[2], FigBox::NONE);
    let [rx, ry, rw, rh] = l.region(1);
    let w = l.size()[0];
    for y in 0..rh {
        for x in 0..rw {
            let c = cov(&px, w, rx + x, ry + y);
            let in_last = (38..=42).contains(&y) && (36..=70).contains(&x);
            assert!(
                c == 0 || in_last,
                "stray pixel ({x}, {y}) of the first draw"
            );
        }
    }
    assert!(region_cov(&px, &l, 1) > 50, "the last draw is drawn");
}

fn overflow_segs() -> Vec<Seg> {
    vec![bar(20.0, 6.0, 60.0); MARK_RANGE.len() + 1]
}

/// Turns the cap debug assertion off for this test's thread (it is per thread, so it cannot leak
/// into parallel tests) and back on when dropped.
struct NoCapAssert;

impl NoCapAssert {
    fn new() -> Self {
        set_cap_assert(false);
        Self
    }
}

impl Drop for NoCapAssert {
    fn drop(&mut self) {
        set_cap_assert(true);
    }
}

/// By default a frame over the instance cap is a debug assertion.
#[test]
fn stroke_cap_overflow_asserts_by_default() {
    let Some(gpu) = gpu() else { return };
    let mut f = Fig::new(gpu);
    f.figs
        .set_figures(&[mark_draw(1, [10, 10], overflow_segs(), 1)]);
    let mut enc = f.encoder();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        f.figs.prepare(&mut enc, SCALE, (4000, 4000), &|_| Some(0));
    }));
    assert_eq!(r.is_err(), cfg!(debug_assertions));
}

/// Over the cap nothing is drawn for the offending figure and it is not marked rendered: it is
/// not composited, and retried (and drawn) once it fits.
#[test]
fn stroke_cap_overflow_leaves_no_stale_key() {
    let _off = NoCapAssert::new();
    let Some(gpu) = gpu() else { return };
    let mut f = Fig::new(gpu);
    let (px, l) = f
        .frame(&[mark_draw(1, [10, 10], overflow_segs(), 1)])
        .expect("atlas");
    assert_eq!(region_cov(&px, &l, 1), 0, "nothing drawn");
    assert_eq!(f.figs.boxes().0[1], FigBox::NONE, "not composited");
    assert_eq!(f.figs.boxes().1, 0);
    // Still over the cap: still hidden (the key was not recorded, it is retried).
    f.frame(&[mark_draw(1, [10, 10], overflow_segs(), 1)]);
    assert_eq!(f.figs.boxes().0[1], FigBox::NONE);
    // The same version now fits: it is drawn, which a stale key would have prevented.
    let ok = mark_draw(1, [10, 10], vec![bar(20.0, 6.0, 60.0)], 1);
    let (px, l) = f.frame(&[ok]).expect("atlas");
    assert!(region_cov(&px, &l, 1) > 100, "same version, now drawn");
    assert_ne!(f.figs.boxes().0[1], FigBox::NONE);
    assert_eq!(f.figs.boxes().1, 2);
}

/// Only the offending job is dropped; the others are drawn.
#[test]
fn stroke_cap_overflow_drops_only_the_offender() {
    let _off = NoCapAssert::new();
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let good = [bar(20.0, 6.0, 60.0)];
    let big = overflow_segs();
    let job = |k: usize, segs| Job {
        glow: 0.0,
        ..glow_job(l.layout.region(k), segs)
    };
    let jobs = [job(1, &good), job(2, &big), job(3, &good)];
    let mut enc = l
        .gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    let done = l.stroke.encode(&mut enc, &l.atlas, &jobs);
    assert_eq!(done, [true, false, true]);
    let (px, w, _) = read_atlas(&l.gpu, enc, &l.atlas);
    let any = |k: usize| {
        let r = l.layout.region(k);
        (0..r[3]).any(|y| (0..r[2]).any(|x| cov(&px, w, r[0] + x, r[1] + y) != 0))
    };
    assert!(any(1) && any(3) && !any(2));
}

fn glow_job(region: [u32; 4], segs: &[Seg]) -> Job<'_> {
    Job {
        region,
        segs,
        draws: &[],
        glow: 0.4,
        radius_px: 1.0,
    }
}

/// Zero-segment jobs still run (coverage, combine) and clear their region.
#[test]
fn stroke_empty_job_clears_its_region() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let segs = [bar(20.0, 6.0, 60.0)];
    let r = l.layout.region(2);
    let job = |segs| glow_job(r, segs);
    let (px, w, _) = l.render(&[job(&segs)]);
    assert!((0..r[3]).any(|y| (0..r[2]).any(|x| cov(&px, w, r[0] + x, r[1] + y) != 0)));
    let (px, w, _) = l.render(&[job(&[])]);
    assert!((0..r[3]).all(|y| (0..r[2]).all(|x| cov(&px, w, r[0] + x, r[1] + y) == 0)));
}

// ---- the fill layer and source-over capsules (WP1c, FR-MARK-5, D230) ------------------------------

fn rgba(px: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let o = ((y * w + x) * 4) as usize;
    [px[o], px[o + 1], px[o + 2], px[o + 3]]
}

/// Each channel within `tol` of `want`.
fn near(got: [u8; 4], want: [u8; 4], tol: u8) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= tol)
}

fn paint(rgb: [f32; 3], opacity: f32) -> Paint {
    Paint { rgb, opacity }
}

/// The premultiplied linear bytes of an opaque or translucent paint.
fn bytes(rgb: [f32; 3], opacity: f32) -> [u8; 4] {
    let q = paint(rgb, opacity).premultiplied();
    q.map(|v| (v * 255.0).round() as u8)
}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<[f32; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn fill(points: Vec<[f32; 2]>, rgb: [f32; 3], opacity: f32) -> Draw {
    Draw::Fill {
        points,
        paint: paint(rgb, opacity),
    }
}

fn stroke(segs: Vec<Seg>, rgb: [f32; 3], opacity: f32) -> Draw {
    Draw::Stroke {
        segs,
        paint: paint(rgb, opacity),
    }
}

/// A closed regular polygon of `n` vertices (the first one at angle `a0`), counter-clockwise on
/// screen when `ccw`.
fn ngon(c: [f32; 2], r: f32, n: usize, a0: f32, ccw: bool) -> Vec<[f32; 2]> {
    (0..n)
        .map(|i| {
            let t = if ccw { i } else { n - i } as f32;
            let a = a0 + std::f32::consts::TAU * t / n as f32;
            [c[0] + r * a.cos(), c[1] - r * a.sin()]
        })
        .collect()
}

/// The pentagram `{5/2}`: five points joined every second one (self-overlapping).
fn pentagram(c: [f32; 2], r: f32, cw: bool) -> Vec<[f32; 2]> {
    let v = ngon(c, r, 5, std::f32::consts::FRAC_PI_2, true);
    let mut out: Vec<[f32; 2]> = [0, 2, 4, 1, 3].iter().map(|&i| v[i]).collect();
    if cw {
        out.reverse();
    }
    out
}

/// Adds `pts` to `b` as one subpath (not yet closed).
fn add_path(b: &mut FanBuilder, pts: Vec<[f32; 2]>) {
    for (i, p) in pts.into_iter().enumerate() {
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
}

/// Renders one job into region `k` of a fresh layer's atlas; returns the region's pixels.
fn render_draws(l: &mut Layer, k: usize, draws: &[Draw]) -> Vec<u8> {
    let r = l.layout.region(k);
    let job = Job {
        region: r,
        segs: &[],
        draws,
        glow: 0.0,
        radius_px: 0.0,
    };
    let (px, w, _) = l.render(&[job]);
    let mut out = Vec::new();
    for y in 0..r[3] {
        for x in 0..r[2] {
            out.extend_from_slice(&rgba(&px, w, r[0] + x, r[1] + y));
        }
    }
    out
}

/// Pixel (x, y) of a region's pixels (`render_draws`), `w` the region width.
fn at(reg: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    rgba(reg, w, x, y)
}

const SLOT_W: u32 = 72;

/// An axis-aligned fill is exact: the interior and only the interior carries the premultiplied
/// linear colour, edges on pixel boundaries have no partial pixels.
#[test]
fn fill_rect_is_exact() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let c = [1.0, 0.5, 0.25];
    let reg = render_draws(&mut l, 1, &[fill(rect(10.0, 12.0, 30.0, 40.0), c, 1.0)]);
    let want = bytes(c, 1.0);
    assert_eq!(want, [255, 128, 64, 255]);
    let mut inside = 0;
    for y in 0..SLOT_W {
        for x in 0..SLOT_W {
            let p = at(&reg, SLOT_W, x, y);
            if (10..30).contains(&x) && (12..40).contains(&y) {
                assert!(near(p, want, 1), "({x}, {y}): {p:?}");
                inside += 1;
            } else {
                assert_eq!(p, [0; 4], "({x}, {y}) outside");
            }
        }
    }
    assert_eq!(inside, 20 * 28);
}

/// The fill rule is non-zero: a pentagram's centre pentagon (winding 2) is filled, in either
/// orientation and identically; a compound ring with opposite windings has a hole, with equal
/// windings none.
#[test]
fn fill_is_non_zero() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let c = [0.2, 0.7, 0.4];
    let star = render_draws(
        &mut l,
        1,
        &[fill(pentagram([36.0, 36.0], 28.0, false), c, 1.0)],
    );
    let want = bytes(c, 1.0);
    assert!(
        near(at(&star, SLOT_W, 36, 36), want, 1),
        "centre pentagon is filled"
    );
    // An arm tip (winding 1) is filled too; outside the star it is empty.
    assert!(near(at(&star, SLOT_W, 36, 14), want, 1), "arm");
    assert_eq!(at(&star, SLOT_W, 3, 3), [0; 4]);
    let cw = render_draws(
        &mut l,
        1,
        &[fill(pentagram([36.0, 36.0], 28.0, true), c, 1.0)],
    );
    assert_eq!(star, cw, "orientation does not matter");

    let ring = |inner_ccw: bool| {
        let mut b = FanBuilder::new();
        add_path(&mut b, ngon([36.0, 36.0], 28.0, 48, 0.0, true));
        b.close();
        add_path(&mut b, ngon([36.0, 36.0], 14.0, 48, 0.0, inner_ccw));
        fill(b.finish(), c, 1.0)
    };
    let hole = render_draws(&mut l, 1, &[ring(false)]);
    assert_eq!(
        at(&hole, SLOT_W, 36, 36),
        [0; 4],
        "opposite windings: a hole"
    );
    assert!(near(at(&hole, SLOT_W, 36, 14), want, 1), "the band between");
    let solid = render_draws(&mut l, 1, &[ring(true)]);
    assert!(
        near(at(&solid, SLOT_W, 36, 36), want, 1),
        "equal windings: winding 2, filled"
    );
}

/// A compound path (three separate squares in one fan) fills exactly the three squares: the
/// connecting triangles of the fan have no area.
#[test]
fn fill_compound_has_no_stray_triangles() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let mut b = FanBuilder::new();
    for (x, y) in [(4.0, 4.0), (40.0, 4.0), (22.0, 44.0)] {
        add_path(&mut b, rect(x, y, x + 20.0, y + 20.0));
        b.close();
    }
    let reg = render_draws(&mut l, 1, &[fill(b.finish(), [1.0; 3], 1.0)]);
    let full = reg.chunks(4).filter(|p| p[3] == 255).count();
    let any = reg.chunks(4).filter(|p| p[3] != 0).count();
    assert_eq!((full, any), (3 * 400, 3 * 400), "exactly the three squares");
}

/// The cover pass clears the winding it used: a second fill whose bounding box covers the first
/// fill must not paint over it.
#[test]
fn fill_clears_the_stencil() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let (a, b) = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let tri = vec![[66.0, 5.0], [66.0, 66.0], [5.0, 66.0]];
    let reg = render_draws(
        &mut l,
        1,
        &[
            fill(rect(10.0, 10.0, 30.0, 30.0), a, 1.0),
            fill(tri, b, 1.0),
        ],
    );
    assert!(
        near(at(&reg, SLOT_W, 20, 20), bytes(a, 1.0), 1),
        "A kept its colour"
    );
    assert!(near(at(&reg, SLOT_W, 55, 55), bytes(b, 1.0), 1), "B drew");
    assert_eq!(
        at(&reg, SLOT_W, 40, 10),
        [0; 4],
        "B's box outside B's triangle"
    );
}

/// A fill's edge is MSAA-resolved (4 levels): an edge through the middle of a pixel column gives
/// half coverage; whole-pixel edges stay exact.
#[test]
fn fill_edge_is_four_level_msaa() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let reg = render_draws(
        &mut l,
        1,
        &[fill(rect(10.0, 10.0, 20.5, 30.5), [1.0; 3], 1.0)],
    );
    let a = |x, y| at(&reg, SLOT_W, x, y)[3];
    assert_eq!(a(19, 20), 255);
    assert!(a(20, 20).abs_diff(128) <= 2, "half: {}", a(20, 20));
    assert_eq!(a(21, 20), 0);
    assert!(a(15, 30).abs_diff(128) <= 2, "half: {}", a(15, 30));
    assert_eq!(a(15, 31), 0);
    // The corner pixel is a quarter (one sample of four).
    assert!(a(20, 30).abs_diff(64) <= 2, "quarter: {}", a(20, 30));
}

/// A zero-length capsule (a round-capped dot, `a == b`) draws a disc of radius `hw`: covered at
/// about `hw / 2` from the centre, empty beyond `hw + 1.5`.
#[test]
fn zero_length_capsule_is_a_disc() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let hw = 3.0;
    let c = [36.5, 36.5];
    let reg = render_draws(
        &mut l,
        1,
        &[stroke(vec![seg(c, c, hw, 1.0)], [1.0; 3], 1.0)],
    );
    // Pixel centres are at +0.5: x = 38 is 2.0 from the dot, y = 36 is level with it.
    let near_a = at(&reg, SLOT_W, 38, 36)[3];
    assert!(near_a > 230, "covered at about hw/2: alpha {near_a}");
    let far_a = at(&reg, SLOT_W, 42, 36)[3]; // 6.0 away, above hw + 1.5
    assert_eq!(far_a, 0, "empty beyond hw + 1.5");
    assert_eq!(at(&reg, SLOT_W, 36, 42)[3], 0);
}

/// Source-over capsules (D230): a dark stroke over a light fill stays dark where the `Max`
/// pipeline would give the light value; the later shape covers the earlier one in either order;
/// a translucent fill blends with what is below.
#[test]
fn source_over_stroke_and_fill_order() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let (light, dark) = ([0.8; 3], [0.05; 3]);
    let bar = |y: f32| vec![seg([4.5, y], [60.5, y], 2.0, 1.0)];
    // Fill, then a dark stroke across it (and past its edge).
    let a = render_draws(
        &mut l,
        1,
        &[
            fill(rect(20.0, 8.0, 50.0, 60.0), light, 1.0),
            stroke(bar(30.5), dark, 1.0),
        ],
    );
    assert!(
        near(at(&a, SLOT_W, 35, 30), bytes(dark, 1.0), 1),
        "dark over light stays dark"
    );
    assert!(at(&a, SLOT_W, 35, 30)[0] < 20);
    assert!(
        near(at(&a, SLOT_W, 35, 15), bytes(light, 1.0), 1),
        "the fill elsewhere"
    );
    assert!(
        near(at(&a, SLOT_W, 8, 30), bytes(dark, 1.0), 1),
        "the stroke outside the fill"
    );
    // A stroke, then a light fill over it: the fill covers the stroke.
    let b = render_draws(
        &mut l,
        1,
        &[
            stroke(bar(30.5), dark, 1.0),
            fill(rect(20.0, 8.0, 50.0, 60.0), light, 1.0),
        ],
    );
    assert!(
        near(at(&b, SLOT_W, 35, 30), bytes(light, 1.0), 1),
        "the later fill covers the stroke"
    );
    assert!(near(at(&b, SLOT_W, 8, 30), bytes(dark, 1.0), 1));
    // A translucent green fill over an opaque red one: premultiplied source-over.
    let (red, green) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let c = render_draws(
        &mut l,
        1,
        &[
            fill(rect(10.0, 10.0, 40.0, 40.0), red, 1.0),
            fill(rect(25.0, 25.0, 60.0, 60.0), green, 0.5),
        ],
    );
    assert!(near(at(&c, SLOT_W, 15, 15), [255, 0, 0, 255], 1));
    assert!(
        near(at(&c, SLOT_W, 30, 30), [128, 128, 0, 255], 2),
        "{:?}",
        at(&c, SLOT_W, 30, 30)
    );
    assert!(
        near(at(&c, SLOT_W, 50, 50), [0, 128, 0, 128], 2),
        "{:?}",
        at(&c, SLOT_W, 50, 50)
    );
    // A translucent stroke over a fill blends too (the paint opacity, not the segment alpha).
    let d = render_draws(
        &mut l,
        1,
        &[
            fill(rect(10.0, 10.0, 60.0, 60.0), red, 1.0),
            stroke(bar(35.5), green, 0.5),
        ],
    );
    assert!(
        near(at(&d, SLOT_W, 35, 35), [128, 128, 0, 255], 2),
        "{:?}",
        at(&d, SLOT_W, 35, 35)
    );
}

/// A figure made of draws for every region at once (region 0 and the seven mark slots, so every
/// sub-range of both buffers), rendered together, equals each region rendered alone: no region
/// reads or overwrites another's instances or fan vertices.
#[test]
fn fill_regions_use_their_own_buffer_ranges() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let geom = |k: usize| -> Vec<Draw> {
        let v = k as f32;
        let c = [0.1 + 0.1 * v, 0.9 - 0.1 * v, 0.5];
        vec![
            fill(pentagram([30.0, 30.0], 14.0 + v, false), c, 1.0),
            stroke(
                vec![
                    seg([4.5, 50.5], [20.5 + 4.0 * v, 50.5], 1.5, 1.0),
                    seg([20.5 + 4.0 * v, 50.5], [40.5, 60.5], 1.5, 1.0),
                ],
                [1.0 - 0.1 * v, 0.2, 0.9],
                1.0,
            ),
            fill(
                ngon([55.0, 20.0], 8.0, 16 + k, 0.3, true),
                [0.9, 0.9, 0.1 * v],
                0.75,
            ),
        ]
    };
    let all: Vec<Vec<Draw>> = (0..8).map(geom).collect();
    let jobs: Vec<Job<'_>> = (0..8)
        .map(|k| Job {
            region: l.layout.region(k),
            segs: &[],
            draws: &all[k],
            glow: 0.0,
            radius_px: 0.0,
        })
        .collect();
    let (together, w, h) = l.render(&jobs);
    let layout = l.layout;
    let region = |px: &[u8], k: usize| -> Vec<u8> {
        let r = layout.region(k);
        let mut v = Vec::new();
        for y in 0..r[3] {
            for x in 0..r[2] {
                v.extend_from_slice(&rgba(px, w, r[0] + x, r[1] + y));
            }
        }
        v
    };
    for k in 0..8 {
        assert!(
            region(&together, k).chunks(4).filter(|p| p[3] != 0).count() > 300,
            "region {k} is drawn"
        );
    }
    for (k, alone_draws) in all.iter().enumerate() {
        // Clear every region (empty jobs), then draw only region k.
        let clear: Vec<Job<'_>> = (0..8)
            .map(|i| Job {
                region: l.layout.region(i),
                segs: &[],
                draws: &[],
                glow: 0.0,
                radius_px: 0.0,
            })
            .collect();
        let _ = l.render(&clear);
        let alone = Job {
            region: l.layout.region(k),
            segs: &[],
            draws: alone_draws,
            glow: 0.0,
            radius_px: 0.0,
        };
        let (px, w2, h2) = l.render(&[alone]);
        assert_eq!((w, h), (w2, h2));
        assert_eq!(
            region(&px, k),
            region(&together, k),
            "region {k} alone vs together"
        );
        for i in (0..8).filter(|&i| i != k) {
            assert!(
                region(&px, i).iter().all(|&b| b == 0),
                "region {i} untouched"
            );
        }
    }
}

fn stroke_n(n: usize) -> Draw {
    stroke(
        vec![seg([4.5, 20.5], [60.5, 20.5], 1.0, 1.0); n],
        [1.0; 3],
        1.0,
    )
}

fn fan_n(n: usize) -> Draw {
    fill(ngon([36.0, 36.0], 30.0, n, 0.0, true), [1.0; 3], 1.0)
}

/// Caps are per region (D238): 292 instances, 585 fan vertices and 64 draws for a mark slot fit
/// exactly and one more of any drops the job; region 0 takes 4096 instances, 4096 fan vertices
/// and 384 draws. The other jobs of the call are drawn.
#[test]
fn fill_caps_are_per_region() {
    let _off = NoCapAssert::new();
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let try_one = |l: &mut Layer, k: usize, draws: &[Draw]| -> (bool, bool) {
        let job = Job {
            region: l.layout.region(k),
            segs: &[],
            draws,
            glow: 0.0,
            radius_px: 0.0,
        };
        let mut enc = l
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let done = l.stroke.encode(&mut enc, &l.atlas, &[job]);
        let (px, w, _) = read_atlas(&l.gpu, enc, &l.atlas);
        let r = l.layout.region(k);
        let drawn = (0..r[3]).any(|y| (0..r[2]).any(|x| cov(&px, w, r[0] + x, r[1] + y) != 0));
        (done[0], drawn)
    };
    // Mark slot: instances.
    assert_eq!(try_one(&mut l, 3, &[stroke_n(292)]), (true, true));
    assert!(!try_one(&mut l, 3, &[stroke_n(293)]).0);
    // The Max run counts with the strokes.
    let run = [seg([4.5, 40.5], [60.5, 40.5], 1.0, 1.0); 200];
    let job = |extra: usize| {
        Job {
            region: l.layout.region(2),
            segs: &run,
            draws: &[],
            glow: 0.0,
            radius_px: 0.0,
        }
        .counts()
        .instances
            + extra
    };
    assert_eq!(job(92), 292);
    // Fan vertices.
    assert_eq!(try_one(&mut l, 4, &[fan_n(585)]), (true, true));
    assert!(!try_one(&mut l, 4, &[fan_n(586)]).0);
    // Draws: 32 fills are 64 draws, one more stroke is 65.
    let fills: Vec<Draw> = (0..32).map(|_| fan_n(4)).collect();
    assert_eq!(try_one(&mut l, 5, &fills), (true, true));
    let mut one_more = fills.clone();
    one_more.push(stroke_n(1));
    assert!(!try_one(&mut l, 5, &one_more).0);
    // Region 0: 4096 instances, 4096 fan vertices, 384 draws.
    assert_eq!(try_one(&mut l, 0, &[stroke_n(4096)]), (true, true));
    assert!(!try_one(&mut l, 0, &[stroke_n(4097)]).0);
    assert_eq!(try_one(&mut l, 0, &[fan_n(4096)]), (true, true));
    assert!(!try_one(&mut l, 0, &[fan_n(4097)]).0);
    let many = |n: usize| -> Vec<Draw> { (0..n).map(|_| stroke_n(1)).collect() };
    assert_eq!(try_one(&mut l, 0, &many(384)), (true, true));
    assert!(!try_one(&mut l, 0, &many(385)).0);
    // One region may not be used twice in a call: the second job is dropped.
    let r1 = l.layout.region(1);
    let g = [stroke_n(3)];
    let two = [
        Job {
            region: r1,
            segs: &[],
            draws: &g,
            glow: 0.0,
            radius_px: 0.0,
        },
        Job {
            region: r1,
            segs: &[],
            draws: &g,
            glow: 0.0,
            radius_px: 0.0,
        },
    ];
    let mut enc = l
        .gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    assert_eq!(l.stroke.encode(&mut enc, &l.atlas, &two), [true, false]);
    let _ = enc.finish();
}

/// The parameter buffer is allocated once at the fixed worst case (896 slots x 256 B, D247):
/// after a small job created the scratch, a 384-draw region-0 job and a full 64-draw slot job in
/// one frame keep their own colours and the buffer never changes size.
#[test]
fn fill_param_buffer_is_fixed_for_384_plus_64_draws() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    assert_eq!(l.stroke.param_buffer_bytes(), 896 * 256);
    let dot = |i: usize| {
        let (x, y) = (6.0 + (i % 50) as f32 * 4.0, 6.0 + (i / 50) as f32 * 8.0);
        let v = if i.is_multiple_of(2) { 1.0 } else { 0.5 };
        stroke(vec![seg([x, y], [x, y], 1.5, 1.0)], [v, 0.0, 1.0 - v], 1.0)
    };
    let small = [stroke_n(3)];
    let r1 = l.layout.region(1);
    let first = Job {
        region: r1,
        segs: &[],
        draws: &small,
        glow: 0.0,
        radius_px: 0.0,
    };
    let _ = l.render(&[first]);
    assert_eq!(l.stroke.param_buffer_bytes(), 896 * 256);
    let draws: Vec<Draw> = (0..384).map(dot).collect();
    let marks: Vec<Draw> = (0..64)
        .map(|i| {
            let y = 4.5 + i as f32;
            let v = if i % 2 == 0 { 0.25 } else { 0.75 };
            stroke(vec![seg([4.5, y], [30.5, y], 0.5, 1.0)], [v, v, 0.0], 1.0)
        })
        .collect();
    let r0 = l.layout.region(0);
    let job = |region, draws| Job {
        region,
        segs: &[],
        draws,
        glow: 0.0,
        radius_px: 0.0,
    };
    let (px, w, _) = l.render(&[job(r0, &draws), job(r1, &marks)]);
    assert_eq!(l.stroke.param_buffer_bytes(), 896 * 256);
    for i in [0usize, 1, 2, 49, 50, 383] {
        let (x, y) = (6 + (i % 50) as u32 * 4, 6 + (i / 50) as u32 * 8);
        let v = if i.is_multiple_of(2) { 1.0 } else { 0.5 };
        let want = bytes([v, 0.0, 1.0 - v], 1.0);
        assert!(
            near(rgba(&px, w, r0[0] + x, r0[1] + y), want, 1),
            "draw {i}"
        );
    }
    for i in [0usize, 1, 62, 63] {
        let v = if i % 2 == 0 { 0.25 } else { 0.75 };
        let got = rgba(&px, w, r1[0] + 15, r1[1] + 4 + i as u32);
        assert!(
            near(got, bytes([v, v, 0.0], 1.0), 1),
            "mark draw {i}: {got:?}"
        );
    }
}

/// Glow blurs the red channel and is only valid for the white `Max` run: a job with both glow and
/// source-over draws is a cap error (debug assertion by default; dropped when it is off).
#[test]
fn fill_glow_with_draws_is_rejected() {
    let Some(gpu) = gpu() else { return };
    let mut l = Layer::new(gpu);
    let draws = [stroke_n(3)];
    let job = Job {
        region: l.layout.region(1),
        segs: &[],
        draws: &draws,
        glow: 0.4,
        radius_px: 1.0,
    };
    let mut enc = l
        .gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        l.stroke.encode(&mut enc, &l.atlas, &[job])
    }));
    assert_eq!(r.is_err(), cfg!(debug_assertions));
    set_cap_assert(false);
    let done = l.stroke.encode(&mut enc, &l.atlas, &[job]);
    set_cap_assert(true);
    assert_eq!(done, [false]);
}

/// A figure whose new version is over its cap keeps its previous frame (FR-MARK-5): the box stays
/// and the pixels stay; only a slot with nothing of its own to show is hidden.
#[test]
fn stroke_cap_overflow_keeps_the_previous_frame() {
    let _off = NoCapAssert::new();
    let Some(gpu) = gpu() else { return };
    let mut f = Fig::new(gpu);
    let (px, l) = f
        .frame(&[mark_draw(1, [10, 10], vec![bar(20.0, 6.0, 60.0)], 1)])
        .expect("atlas");
    let before = region_cov(&px, &l, 1);
    assert!(before > 100);
    let (px, l) = f
        .frame(&[mark_draw(1, [10, 10], overflow_segs(), 2)])
        .expect("atlas");
    assert_eq!(region_cov(&px, &l, 1), before, "previous pixels stay");
    assert_ne!(f.figs.boxes().0[1], FigBox::NONE, "previous box stays");
    assert_eq!(f.figs.boxes().1, 2);
}

/// `Job::counts` and `FigureGeometry::counts` agree with what the caps check.
#[test]
fn fill_counts_for_the_lottie_sink() {
    let g = FigureGeometry {
        capsules: vec![seg([0.0; 2], [1.0; 2], 1.0, 1.0); 3],
        draws: vec![fan_n(20), stroke_n(7), fan_n(2)],
        glow: 0.0,
        radius_px: 0.0,
    };
    let c = g.counts();
    // 3 run capsules + 7 stroke capsules; 20 vertices; 1 run + 2 (fill) + 1 (stroke); the
    // two-vertex fill draws nothing.
    assert_eq!((c.instances, c.fan_vertices, c.draws), (10, 20, 4));
}

/// The synthetic coloured figure of the T-GOLD `fill_figure`, in a 47 px square: a pentagram
/// (non-zero), a ring with a hole, a light disc under a dark stroke (source-over), a translucent
/// disc over an opaque one.
fn fill_art() -> Vec<Draw> {
    let mut ring = FanBuilder::new();
    add_path(&mut ring, ngon([35.0, 12.0], 10.0, 40, 0.0, true));
    ring.close();
    add_path(&mut ring, ngon([35.0, 12.0], 5.0, 32, 0.0, false));
    vec![
        fill(pentagram([12.0, 12.0], 11.5, false), [1.0, 0.25, 0.02], 1.0),
        fill(ring.finish(), [0.0, 0.55, 0.45], 1.0),
        fill(
            ngon([12.0, 35.0], 10.0, 40, 0.0, true),
            [0.85, 0.85, 0.85],
            1.0,
        ),
        stroke(
            vec![
                seg([3.0, 40.0], [12.0, 33.0], 1.6, 1.0),
                seg([12.0, 33.0], [22.0, 38.0], 1.6, 1.0),
            ],
            [0.02, 0.02, 0.05],
            1.0,
        ),
        fill(ngon([32.0, 36.0], 9.0, 40, 0.0, true), [1.0, 0.6, 0.0], 1.0),
        fill(ngon([38.0, 32.0], 8.0, 40, 0.0, true), [0.1, 0.3, 1.0], 0.5),
    ]
}

impl Scene {
    /// The coloured fill figure in the same place as [`Scene::figure`], drawn at full colour.
    fn fill_figure(&self, version: u64) -> FigureDraw {
        FigureDraw {
            pane: PaneId(0),
            origin: [self.geo.sheet.x1 as i32 - 12 - ART_PX as i32, 18],
            clip: self.band(),
            colour: [1.0; 3],
            fade: 1.0,
            geometry: Arc::new(FigureGeometry {
                capsules: Vec::new(),
                draws: fill_art(),
                glow: 0.0,
                radius_px: 0.0,
            }),
            version,
        }
    }
}

/// T-GOLD `fill_figure`: the coloured fill figure through the real path (`set_figures`,
/// `render_scene`, the atlas, pass B) in the dark top-right corner. Two passes only (coverage and
/// combine), only pixels inside the band change, ending it removes every trace.
#[test]
fn fill_figure() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu);
    let bare = s.render();
    let f = s.fill_figure(1);
    s.r.set_figures(std::slice::from_ref(&f));
    let img = s.render();
    assert_eq!(s.passes(), 2, "coverage + combine, no blur");
    let px = changed(&img, &bare, 0);
    assert!(
        px.len() > 1000,
        "the figure is visible ({} pixels)",
        px.len()
    );
    let band = s.band();
    for (x, y) in px {
        let (fx, fy) = (x as f32, y as f32);
        assert!(
            fx >= band[0] && fy >= band[1] && fx < band[2] && fy < band[3],
            "({x}, {y}) outside the band {band:?}"
        );
    }
    let ox = f.origin[0] as u32;
    golden("fill_figure", &crop(&img, ox - 6, 12, 59, 59));
    s.r.set_figures(&[]);
    assert_eq!(
        changed(&s.render(), &bare, 0).len(),
        0,
        "gone after the end"
    );
    assert!(s.r.figure_atlas().is_none());
}

// ---- T-BENCH stroke_gpu --------------------------------------------------------------------

/// GPU time of a frame that renders the synthetic figure (stroke passes + the composite) minus a
/// plain frame at 2x (budget <= 0.10 ms, FR-MARK-9). Every frame re-renders the slot (a new
/// version), the worst case. Needs `TIMESTAMP_QUERY` (skipped and reported without).
/// `just bench-stroke-gpu`.
#[test]
#[ignore = "benchmark: needs the GPU timestamp queries; run with `just bench-stroke-gpu`"]
fn stroke_gpu() {
    let Some(gpu) = gpu() else { return };
    if !gpu.timestamps {
        eprintln!("stroke_gpu: skipped, the adapter has no TIMESTAMP_QUERY");
        return;
    }
    let mut s = Scene::new(&gpu);
    s.r.time_stroke_passes();
    let median = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let mut base = Vec::new();
    for _ in 0..8 {
        let _ = s.render();
    }
    for _ in 0..60 {
        let _ = s.render();
        if let Some((_, Some(b))) = s.r.read_gpu_times(true) {
            base.push(b);
        }
    }
    let mut with = Vec::new();
    let mut stroke = Vec::new();
    for i in 0..60 {
        let f = s.figure(i + 1, 1.0, 0.4);
        s.r.set_figures(&[f]);
        let _ = s.render();
        if let (Some((_, Some(b))), Some(st)) = (s.r.read_gpu_times(true), s.r.stroke_gpu_ns()) {
            with.push(b);
            stroke.push(st);
        }
    }
    if base.len() < 10 || with.len() < 10 || stroke.len() < 10 {
        // Apple GPUs often return begin/end stamps out of order: report the wall-clock proxy
        // (submit to readback of the whole frame, the same readback in both runs) instead.
        let wall = |s: &mut Scene, figure: bool| {
            let mut v = Vec::new();
            for i in 0..60 {
                if figure {
                    let f = s.figure(1000 + i, 1.0, 0.4);
                    s.r.set_figures(&[f]);
                } else {
                    s.r.set_figures(&[]);
                }
                let t = std::time::Instant::now();
                let _ = s.render();
                v.push(t.elapsed().as_secs_f64() * 1e9);
            }
            median(&mut v)
        };
        let (plain, fig) = (wall(&mut s, false), wall(&mut s, true));
        eprintln!(
            "stroke_gpu: skipped, unusable timestamps ({} / {} / {} samples); wall-clock proxy: plain frame {:.2} ms, figure frame {:.2} ms, +{:.3} ms",
            base.len(),
            with.len(),
            stroke.len(),
            plain / 1e6,
            fig / 1e6,
            (fig - plain) / 1e6
        );
        return;
    }
    let (b, w, st) = (median(&mut base), median(&mut with), median(&mut stroke));
    let delta_ms = ((w - b).max(0.0) + st) / 1e6;
    eprintln!(
        "stroke_gpu: pass B plain {:.1} us, with a figure {:.1} us, stroke passes {:.1} us -> +{delta_ms:.3} ms (budget 0.10 ms)",
        b / 1e3,
        w / 1e3,
        st / 1e3
    );
    assert!(
        delta_ms <= 0.10,
        "a figure frame costs {delta_ms:.3} ms over a plain frame"
    );
}

// ---- the result marks in a pane (M9 WP1e, T-GOLD mark_*) --------------------------------------

use inkterm_render::lottie::{self, ColourMode, Flattener, Place};
use inkterm_render::mark::{self, PaneBand};

impl Scene {
    /// The cursor (and so the lamp) moves to `(col, row)`: the paper there is lit.
    fn relight(&mut self, col: u32, row: u32) {
        self.skin.set_cursor(&self.geo, &self.eff, Some((col, row)));
        self.skin.snap();
    }

    /// The real mark figure: layout of D237 under the title strip, the clip at composition
    /// `frame`, the slot placed as the application does.
    fn mark_figure(&self, name: &str, frame: f64, fade: f32, version: u64) -> FigureDraw {
        let clip = if name == "mark-ok" {
            lottie::mark_ok()
        } else {
            lottie::mark_fail()
        }
        .expect("clip");
        let bounds = mark::recorded_bounds(name).expect("bounds");
        let s = self.geo.sheet;
        let band = PaneBand {
            scale: SCALE,
            sheet: [s.x0, s.y0, s.x1, self.geo.sheet.y1],
            grid_y: self.geo.grid_y,
            strip: TITLEBAR_PT * SCALE,
            obstacles: &[],
            search_open: false,
        };
        let l = mark::layout(&band, &bounds).expect("layout");
        let m = (mark::SLOT_MARGIN_PT * SCALE).ceil();
        let place = Place {
            scale: l.factor,
            offset: [
                f64::from(m) - bounds.drawing[0] * l.factor,
                f64::from(m) - bounds.drawing[1] * l.factor,
            ],
        };
        let g = Flattener::new()
            .flatten(clip, frame, place, ColourMode::Own)
            .geometry;
        FigureDraw {
            pane: PaneId(0),
            origin: [l.origin[0] - m as i32, l.origin[1] - m as i32],
            clip: mark::clip(&l, [s.x0, s.y0, s.x1, s.y1]),
            colour: [1.0; 3],
            fade,
            geometry: Arc::new(g),
            version,
        }
    }
}

/// One mark golden: the clip at composition `frame` composited in the pane, only inside the
/// pane's top band, gone after the end; the crop is saved as `tests/golden/<golden_name>.png`.
fn mark_golden(golden_name: &str, clip: &str, frame: f64, lit: bool) {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu);
    if lit {
        let cols = s.geo.cols;
        s.relight(cols - 3, 0);
    }
    let bare = s.render();
    let f = s.mark_figure(clip, frame, 1.0, 1);
    s.r.set_figures(std::slice::from_ref(&f));
    let img = s.render();
    let px = changed(&img, &bare, 0);
    assert!(px.len() > 500, "the mark is visible ({} pixels)", px.len());
    let band = s.band();
    for (x, y) in px {
        let (fx, fy) = (x as f32, y as f32);
        assert!(
            fx >= band[0] && fy >= band[1] && fx < band[2] && fy < band[3],
            "({x}, {y}) outside the band {band:?}"
        );
    }
    let x1 = s.geo.sheet.x1 as u32;
    golden(golden_name, &crop(&img, x1 - 160, 0, 160, 96));
    s.r.set_figures(&[]);
    assert_eq!(
        changed(&s.render(), &bare, 0).len(),
        0,
        "gone after the end"
    );
    assert!(s.r.figure_atlas().is_none());
}

/// T-GOLD `mark_ok_mid`: the OK clip at 1.0 s (composition frame 60) on the dark corner.
#[test]
fn mark_ok_mid() {
    mark_golden("mark_ok_mid", "mark-ok", 60.0, false);
}

/// T-GOLD `mark_fail_mid`: the failure clip at 1.0 s (composition frame 30).
#[test]
fn mark_fail_mid() {
    mark_golden("mark_fail_mid", "mark-fail", 30.0, false);
}

/// T-GOLD `mark_ok_end`: the OK clip's final pose (the Reduce Motion frame, frame 119).
#[test]
fn mark_ok_end() {
    mark_golden("mark_ok_end", "mark-ok", 119.0, false);
}

/// T-GOLD `mark_lit`: the failure clip on lit paper (the accepted D236 case, no plate).
#[test]
fn mark_lit() {
    mark_golden("mark_lit", "mark-fail", 59.0, true);
}

/// T-BENCH `mark_gpu` (FR-MARK-9, D241): GPU time of a frame that renders the real OK clip (a new
/// geometry every frame) minus a plain frame at 2x, <= 0.15 ms (timestamp queries; reports the
/// wall-clock proxy when the adapter's stamps are unusable). `just bench-stroke-gpu`.
#[test]
#[ignore = "benchmark: needs the GPU timestamp queries; run with `just bench-stroke-gpu`"]
fn mark_gpu() {
    let Some(gpu) = gpu() else { return };
    if !gpu.timestamps {
        eprintln!("mark_gpu: skipped, the adapter has no TIMESTAMP_QUERY");
        return;
    }
    let mut s = Scene::new(&gpu);
    s.r.time_stroke_passes();
    let median = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    for _ in 0..8 {
        let _ = s.render();
    }
    let mut base = Vec::new();
    for _ in 0..60 {
        let _ = s.render();
        if let Some((_, Some(b))) = s.r.read_gpu_times(true) {
            base.push(b);
        }
    }
    let (mut with, mut stroke) = (Vec::new(), Vec::new());
    let mut wall = Vec::new();
    for i in 0..60 {
        let f = s.mark_figure("mark-ok", (i * 2) as f64 % 119.0, 1.0, i + 1);
        s.r.set_figures(&[f]);
        let t = std::time::Instant::now();
        let _ = s.render();
        wall.push(t.elapsed().as_secs_f64() * 1e9);
        if let (Some((_, Some(b))), Some(st)) = (s.r.read_gpu_times(true), s.r.stroke_gpu_ns()) {
            with.push(b);
            stroke.push(st);
        }
    }
    if base.len() < 10 || with.len() < 10 || stroke.len() < 10 {
        eprintln!(
            "mark_gpu: unusable timestamps ({} / {} / {} samples); wall-clock frame with the OK mark {:.2} ms",
            base.len(),
            with.len(),
            stroke.len(),
            median(&mut wall) / 1e6
        );
        return;
    }
    let (b, w, st) = (median(&mut base), median(&mut with), median(&mut stroke));
    let delta_ms = ((w - b).max(0.0) + st) / 1e6;
    eprintln!(
        "mark_gpu: pass B plain {:.1} us, with the OK mark {:.1} us, stroke passes {:.1} us -> +{delta_ms:.3} ms (budget 0.15 ms)",
        b / 1e3,
        w / 1e3,
        st / 1e3
    );
    assert!(
        delta_ms <= 0.15,
        "a mark frame costs {delta_ms:.3} ms over a plain frame"
    );
}

/// T-BENCH `mark_cpu` (FR-MARK-9): the mark's own code per frame (velato evaluate + flatten +
/// atlas encode input) in a tight loop at 2x, both clips, every 30 fps sample; <= 0.30 ms per
/// frame. Measures flatten only (no GPU). `just bench-stroke-gpu` runs it with the GPU bench.
#[test]
#[ignore = "release measurement: just bench-stroke-gpu"]
fn mark_cpu() {
    if cfg!(debug_assertions) {
        eprintln!("mark_cpu: skipped, measure the release build");
        return;
    }
    for (name, n) in [("mark-ok", 61), ("mark-fail", 61)] {
        let clip = if name == "mark-ok" {
            lottie::mark_ok()
        } else {
            lottie::mark_fail()
        }
        .expect("clip");
        let b = mark::recorded_bounds(name).expect("bounds");
        let f = 64.0 / (b.drawing[3] - b.drawing[1]);
        let place = Place {
            scale: f,
            offset: [4.0 - b.drawing[0] * f, 4.0 - b.drawing[1] * f],
        };
        let mut fl = Flattener::new();
        let run = |fl: &mut Flattener| {
            for i in 0..n {
                let fr = clip.frame_at(f64::from(i) / 30.0);
                std::hint::black_box(fl.flatten(clip, fr, place, ColourMode::Own));
            }
        };
        for _ in 0..20 {
            run(&mut fl);
        }
        let t = std::time::Instant::now();
        for _ in 0..200 {
            run(&mut fl);
        }
        let per = t.elapsed().as_secs_f64() * 1e3 / f64::from(200 * n);
        eprintln!("mark_cpu {name}: {per:.4} ms per frame (budget 0.30 ms)");
        assert!(per <= 0.30, "{name}: {per:.4} ms per frame");
    }
}
