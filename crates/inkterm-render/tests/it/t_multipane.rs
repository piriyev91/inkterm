//! Multi-pane scene (SPEC 3.2, 4.5, 5.6): T-GOLD `bottom_split_2pane`, `split_spill` and
//! `split_2x2`, T-CONTRAST `bottom_2x2_split`, T-LAMP `crossfade_on_pane_focus_change` and
//! `fixture_clamped_to_focused_pane`, the chrome layer and the frame time with four panes.
//!
//! Goldens live in `tests/golden/*.png` with the T-GOLD tolerance (per-channel delta <= 2 on
//! 99.9% of pixels); regenerate with `INKTERM_UPDATE_GOLDEN=1`. GPU tests skip with a message
//! when no Metal adapter is available.

#![allow(
    clippy::float_cmp,
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test harness: setup failures must fail the test"
)]

use crate::common;

use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use inkterm_render::chrome::{AMBER, RED, TabBarSpec, TabSpec, tab_bar_scheme};
use inkterm_render::gpu::{Gpu, Offscreen, Renderer, Strikes};
use inkterm_render::grid::{CursorStyle, GridCell, GridCursor, GridRow};
use inkterm_render::images::RenderImage;
use inkterm_render::model::color::{Rgb, linear_to_srgb};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, Rect};
use inkterm_render::model::ink::{InkLuma, InkStateMap, STATE_EMISSIVE};
use inkterm_render::model::lamp::{LampField, LampPose, LightState};
use inkterm_render::model::look::{
    BOTTOM_HEIGHT_FRAC, EffectiveLook, InkStyle, LampModel, Look, Preset, RELAXED_GATES, Scheme,
};
use inkterm_render::model::palette::{ColorMode, TermColor};
use inkterm_render::skin::{PaneFocus, Skin};
use inkterm_render::text::{TextSystem, bundled_family};
use inkterm_render::window::{Chrome, ChromeRect, ChromeText, PaneFrame, PaneId, SceneParams};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Divider width: 6 pt of desk (SPEC 3.2) at 2x.
const GAP: f32 = 12.0;
const SCALE: f32 = 2.0;
const TOLERANCE: u8 = 2;
const MIN_MATCH: f64 = 0.999;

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

/// Courier Prime at 15 pt, 2x: 18 x 38 px cells.
const CELL: (u32, u32) = (18, 38);

fn opts() -> LayoutOpts {
    LayoutOpts::default()
}

/// Which panes a window holds: side by side, or 2 x 2.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Split {
    Two,
    Quad,
}

/// Window size and pane rectangles (window px) of a split with `cols` x `rows` per pane.
fn layout(split: Split, cols: u32, rows: u32) -> ((u32, u32), Vec<Rect>) {
    let (pw, ph) = Geometry::window_for_grid_with(cols, rows, SCALE, CELL.0, CELL.1, opts());
    let (pw, ph) = (pw as f32, ph as f32);
    let w = 2.0 * pw + GAP;
    match split {
        Split::Two => (
            (w as u32, ph as u32),
            vec![
                Rect {
                    x0: 0.0,
                    y0: 0.0,
                    x1: pw,
                    y1: ph,
                },
                Rect {
                    x0: pw + GAP,
                    y0: 0.0,
                    x1: w,
                    y1: ph,
                },
            ],
        ),
        Split::Quad => {
            let h = 2.0 * ph + GAP;
            let mut r = Vec::new();
            for y in [0.0, ph + GAP] {
                for x in [0.0, pw + GAP] {
                    r.push(Rect {
                        x0: x,
                        y0: y,
                        x1: x + pw,
                        y1: y + ph,
                    });
                }
            }
            ((w as u32, h as u32), r)
        }
    }
}

fn pane_geo(window: (u32, u32), rect: Rect) -> Geometry {
    Geometry::for_pane(window.0, window.1, rect, SCALE, CELL.0, CELL.1, opts())
}

/// A pane with sample text; the letter tells the panes apart.
fn fill_pane(row: &mut GridRow, r: usize, letter: char) {
    let text = match r {
        1 => format!("pane {letter}: user@inkterm ~ % ls -l"),
        2 => "-rw-r--r--  1 user  1204 README.md".to_owned(),
        3 => "drwxr-xr-x  5 user   160 src".to_owned(),
        4 => "The quick brown fox jumps over".to_owned(),
        5 => "the lazy dog 0123456789 {}[]()".to_owned(),
        8 => format!("user@inkterm ~ % make {letter}"),
        _ => String::new(),
    };
    for (c, ch) in text.chars().enumerate().take(row.cells.len()) {
        row.cells[c] = GridCell {
            ch,
            ..GridCell::default()
        };
    }
}

/// One window under test: panes, their skins, the focus and the lamp.
struct Window {
    r: Renderer,
    size: (u32, u32),
    rects: Vec<Rect>,
    geos: Vec<Geometry>,
    skins: Vec<Skin>,
    focus: PaneFocus,
    eff: EffectiveLook,
}

impl Window {
    fn new(gpu: &Gpu, split: Split, look: Look, focused: usize, cursors: &[(u32, u32)]) -> Self {
        Self::new_below(gpu, split, look, focused, cursors, 0.0)
    }

    /// As [`Window::new`] with the panes `top` px lower (a tab bar above them).
    fn new_below(
        gpu: &Gpu,
        split: Split,
        look: Look,
        focused: usize,
        cursors: &[(u32, u32)],
        top: f32,
    ) -> Self {
        let text = TextSystem::with_chain(&bundled_family(), None, 15.0, SCALE).expect("fonts");
        let mut r = Renderer::with_text(gpu, FORMAT, text);
        let m = r.cell_metrics();
        assert_eq!((m.cell_w, m.cell_h), CELL, "cell metrics of Courier Prime");
        let eff = look.effective();
        r.set_look(&eff, ColorMode::Ink);
        let (window, mut rects) = layout(split, 48, 12);
        let window = (window.0, window.1 + top as u32);
        for rc in &mut rects {
            rc.y0 += top;
            rc.y1 += top;
        }
        let geos: Vec<Geometry> = rects.iter().map(|&rc| pane_geo(window, rc)).collect();
        let mut skins = Vec::new();
        let mut focus = PaneFocus::new();
        for (i, geo) in geos.iter().enumerate() {
            let id = PaneId(i as u32);
            r.add_pane(id);
            let content = r.pane_mut(id).expect("pane");
            content.set_layout(geo);
            for row in 0..geo.rows as usize {
                let out = content.row_mut(row).expect("row");
                out.reset(geo.cols as usize, 1000 * (i as u64 + 1) + row as u64);
                fill_pane(out, row, char::from(b'A' + i as u8));
            }
            let (c, rw) = cursors[i];
            content.set_cursor(Some(GridCursor {
                col: c,
                row: rw,
                style: CursorStyle::IBeam,
                wide: false,
                focused: i == focused,
            }));
            let mut skin = Skin::new();
            skin.set_layout(geo, &eff);
            skin.set_cursor(geo, &eff, Some((c, rw)));
            skin.snap();
            skins.push(skin);
        }
        focus.set_focused(PaneId(focused as u32), None, &eff);
        Self {
            r,
            size: window,
            rects,
            geos,
            skins,
            focus,
            eff,
        }
    }

    fn light(&self) -> LightState {
        let f = self.focus.focused().expect("focused").0 as usize;
        self.focus
            .light(self.skins[f].light_state(&self.geos[f], &self.eff))
    }

    fn frames(&self) -> Vec<PaneFrame> {
        self.geos
            .iter()
            .enumerate()
            .map(|(i, &geo)| PaneFrame {
                id: PaneId(i as u32),
                geo,
                dim: self
                    .focus
                    .dim(PaneId(i as u32), self.eff.lamp.unfocused_dim),
            })
            .collect()
    }

    fn scene(&self) -> SceneParams {
        SceneParams {
            eff: self.eff,
            light: self.light(),
            flicker: 1.0,
            dim: 1.0,
            time: 0.0,
            dither: true,
            guide_dots: None,
            strikes: Strikes::default(),
        }
    }

    fn render(&mut self, chrome: &Chrome) -> RgbaImage {
        self.render_with(chrome, true)
    }

    /// `force`: repaint every pane's pass A (otherwise only what changed).
    fn render_with(&mut self, chrome: &Chrome, force: bool) -> RgbaImage {
        let light = self.light();
        for (i, skin) in self.skins.iter_mut().enumerate() {
            skin.set_lamp_dim(
                self.focus
                    .dim(PaneId(i as u32), self.eff.lamp.unfocused_dim),
            );
            skin.update_map_with(&self.geos[i], &self.eff, &light);
            self.r.upload_pane_ink_map(PaneId(i as u32), skin.map());
        }
        let off = Offscreen::new(self.r.device(), self.size.0, self.size.1, FORMAT);
        let scene = self.scene();
        let frames = self.frames();
        if force {
            self.r.force_pass_a();
        }
        self.r.render_scene(&off.view, &scene, &frames, chrome);
        let bytes = off.read(self.r.device(), self.r.queue()).expect("readback");
        RgbaImage::from_raw(self.size.0, self.size.1, bytes).expect("image")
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

/// Mean luminance (sRGB bytes, Rec. 709 weights) of a pixel box.
fn mean_luma(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> f32 {
    let mut sum = 0.0;
    for yy in y..y + h {
        for xx in x..x + w {
            let p = img.get_pixel(xx, yy);
            sum += 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]);
        }
    }
    sum / (w * h) as f32
}

// ---- T-GOLD ----------------------------------------------------------------------------

/// Two panes side by side, focus on the right: the fixture sits at the bottom centre of the
/// right pane, the left pane is lit by the spill across the divider and by the ambient.
#[test]
fn bottom_split_2pane() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut w = Window::new(&gpu, Split::Two, Look::default(), 1, &[(20, 8), (31, 8)]);
    let img = w.render(&Chrome::new());
    // The divider is desk: darker than either sheet along its whole height.
    let gap_x = w.rects[0].x1 as u32 + 2;
    let desk = mean_luma(&img, gap_x, 100, 8, 400);
    let left = mean_luma(&img, 20, 100, 60, 60);
    let right = mean_luma(&img, w.rects[1].x0 as u32 + 20, 100, 60, 60);
    assert!(
        desk < 0.5 * left.min(right),
        "desk {desk}, sheets {left} / {right}"
    );
    golden("bottom_split_2pane", &img);
}

/// Light crossing a divider: with the fixture in the left pane the cone's straight edge
/// continues over the 6 pt divider onto the right pane, which is lit inside the cone and
/// dark outside it; mirrored when the focus moves to the right pane.
#[test]
fn split_spill() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut w = Window::new(&gpu, Split::Two, Look::default(), 0, &[(40, 8), (5, 8)]);
    let img = w.render(&Chrome::new());
    // Probe the right pane's top edge strip (above the text rows): near the divider the
    // cone covers it, at the far right it does not.
    let g = w.geos[1];
    let y = (g.grid_y - 12.0) as u32;
    let near = mean_luma(&img, g.sheet.x0 as u32 + 4, y, 40, 8);
    let far = mean_luma(&img, g.sheet.x1 as u32 - 60, y, 40, 8);
    assert!(
        near > far * 1.3,
        "light crosses the divider: near {near}, far {far}"
    );
    // The model agrees: light at the probe from the left fixture, window coordinates.
    let field = LampField::new(&w.geos[0], &w.eff);
    let l = w.light();
    let probe = |x: f32| field.light_v(&l, [x, y as f32 + 4.0]);
    assert!(probe(g.sheet.x0 + 24.0) > probe(g.sheet.x1 - 40.0));
    golden("split_spill", &img);
}

/// 2 x 2 split, focus on the bottom-right pane.
#[test]
fn split_2x2() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut w = Window::new(
        &gpu,
        Split::Quad,
        Look::default(),
        3,
        &[(12, 8), (30, 8), (12, 8), (22, 8)],
    );
    let img = w.render(&Chrome::new());
    golden("split_2x2", &img);
}

/// Dividers are desk-coloured gaps with a contact shadow, the sheets' outer edges reach the
/// window edge with no radius and no darker edge (SPEC 3.2): the window corners are paper.
#[test]
fn sheets_reach_the_window_edges_and_dividers_are_desk() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut w = Window::new(&gpu, Split::Two, Look::default(), 1, &[(20, 8), (31, 8)]);
    let img = w.render(&Chrome::new());
    let (iw, ih) = img.dimensions();
    for (x, y) in [(0, 0), (iw - 1, 0), (0, ih - 1), (iw - 1, ih - 1)] {
        let p = img.get_pixel(x, y);
        // The vignette darkens the far corners, but they are paper tones (R > B), not desk.
        assert!(p[0] > 10, "corner ({x},{y}) {p:?}");
    }
    // Inside the divider, mid-height: desk, no paper.
    let mid = (w.rects[0].x1 + GAP / 2.0) as u32;
    let p = img.get_pixel(mid, ih / 2);
    assert!(p[0] < 60, "divider {p:?}");
}

// ---- chrome ----------------------------------------------------------------------------

/// The chrome layer draws rectangles (lit and unlit) and text over the sheets.
#[test]
fn chrome_rects_and_text_are_drawn_after_the_sheets() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut w = Window::new(&gpu, Split::Two, Look::default(), 1, &[(20, 8), (31, 8)]);
    let base = w.render(&Chrome::new());
    let mut chrome = Chrome::new();
    // An unlit pill like the quick bar (#1E1815) and a lit tab pill with a label.
    chrome.rect(ChromeRect {
        rect: Rect {
            x0: 300.0,
            y0: 300.0,
            x1: 700.0,
            y1: 340.0,
        },
        radius: 20.0,
        colour: [0.013, 0.0091, 0.0075, 1.0],
        lit: false,
        floor: None,
        shade: false,
    });
    chrome.rect(ChromeRect {
        rect: Rect {
            x0: 100.0,
            y0: 40.0,
            x1: 500.0,
            y1: 70.0,
        },
        radius: 6.0,
        colour: [0.5, 0.4, 0.3, 0.8],
        lit: true,
        floor: None,
        shade: false,
    });
    chrome.text(ChromeText {
        x: 120.0,
        y: 38.0,
        text: "zsh - inkterm".to_owned(),
        colour: [0.02, 0.015, 0.012, 1.0],
        lit: true,
        bold: false,
        max_cols: Some(8),
    });
    let img = w.render(&chrome);
    // Inside the unlit pill the colour is the element's, whatever the lamp does.
    let p = img.get_pixel(500, 320);
    let q = base.get_pixel(500, 320);
    assert_ne!(p, q);
    assert!(p[0] <= 31 && p[1] <= 25 && p[2] <= 22, "pill {p:?}");
    // The lit pill changes the sheet under it; the label (max 8 cells) draws dark glyphs.
    assert_ne!(img.get_pixel(480, 55), base.get_pixel(480, 55));
    let mut dark = 0;
    for y in 40..70 {
        for x in 120..120 + 8 * 18 {
            if img.get_pixel(x, y)[0] < base.get_pixel(x, y)[0].saturating_sub(40) {
                dark += 1;
            }
        }
    }
    assert!(dark > 40, "label pixels {dark}");
    // Nothing outside the elements changed.
    assert_eq!(img.get_pixel(1700, 460), base.get_pixel(1700, 460));
}

// ---- T-LAMP ----------------------------------------------------------------------------

fn two_pane_geos() -> (Vec<Geometry>, EffectiveLook) {
    let (window, rects) = layout(Split::Two, 48, 12);
    (
        rects.iter().map(|&r| pane_geo(window, r)).collect(),
        Look::default().effective(),
    )
}

/// The fixture belongs to the focused pane and stays inside it: at the bottom of that pane's
/// padding, `x` under the cursor column clamped so the whole fixture is inside the pane's
/// sheet (also the divider side), whichever pane is focused.
#[test]
fn fixture_clamped_to_focused_pane() {
    let (geos, eff) = two_pane_geos();
    for (i, g) in geos.iter().enumerate() {
        for col in [0.0, 24.0, (g.cols - 1) as f32] {
            let pose = LampPose::for_cursor(g, &eff, col, 5.0);
            let half = g.fixture_w() * 0.5;
            assert!(
                pose.origin[0] - half >= g.sheet.x0 + g.pad - 0.5,
                "pane {i} col {col}"
            );
            assert!(
                pose.origin[0] + half <= g.sheet.x1 - g.pad + 0.5,
                "pane {i} col {col}"
            );
            assert_eq!(
                pose.origin[1],
                g.fixture_y(),
                "pane {i}: fixture rests in its padding"
            );
            assert!(g.fixture_y() > g.sheet.y1 - g.pad_bottom);
        }
    }
    // The right pane's fixture is nowhere near the left pane.
    let left = LampPose::for_cursor(&geos[0], &eff, 47.0, 5.0);
    let right = LampPose::for_cursor(&geos[1], &eff, 0.0, 5.0);
    assert!(left.origin[0] < geos[0].sheet.x1);
    assert!(right.origin[0] > geos[1].sheet.x0);
}

/// Focus change: the lamp crossfades from the old pane's light to the new one (150 ms,
/// 100 ms under reduced motion, SPEC 3.3 / 3.11); the first focus and a repeat do not fade.
#[test]
fn crossfade_on_pane_focus_change() {
    let (geos, eff) = two_pane_geos();
    let mut skins: Vec<Skin> = geos
        .iter()
        .map(|g| {
            let mut s = Skin::new();
            s.set_layout(g, &eff);
            s.set_cursor(g, &eff, Some((20, 5)));
            s.snap();
            s
        })
        .collect();
    let light =
        |f: &PaneFocus, i: usize, skins: &mut [Skin]| f.light(skins[i].light_state(&geos[i], &eff));
    let mut focus = PaneFocus::new();
    focus.set_focused(PaneId(0), None, &eff);
    assert!(!focus.animating(), "the first focus does not fade");
    let l0 = light(&focus, 0, &mut skins);
    assert_eq!(l0.mix, 0.0);
    // Focus moves to the right pane: the light starts at the left pane's pose.
    focus.set_focused(PaneId(1), Some(l0), &eff);
    assert!(focus.animating());
    let start = light(&focus, 1, &mut skins);
    assert_eq!(start.mix, 0.0);
    assert_eq!(start.a, l0.a, "fades from where the lamp was");
    assert!(
        start.b.origin[0] > geos[1].sheet.x0,
        "towards the new pane's fixture"
    );
    // Half way: both poses contribute; the light is monotone between them.
    focus.step(0.075);
    let mid = light(&focus, 1, &mut skins);
    assert!(mid.mix > 0.3 && mid.mix < 0.7, "mix {}", mid.mix);
    let field = LampField::new(&geos[0], &eff);
    let p = [geos[0].sheet.x1 - 40.0, geos[0].sheet.y0 + 300.0];
    let (s, m, e) = {
        let end = LightState::single(skins[1].light_state(&geos[1], &eff).a);
        (
            field.light(&start, p),
            field.light(&mid, p),
            field.light(&end, p),
        )
    };
    assert!(
        (s.min(e) - 1e-4..=s.max(e) + 1e-4).contains(&m),
        "{s} {m} {e}"
    );
    // After 150 ms it is the new pane's light alone.
    focus.step(0.1);
    assert!(!focus.animating());
    let end = light(&focus, 1, &mut skins);
    assert_eq!(end.mix, 0.0);
    assert_eq!(end.a, skins[1].light_state(&geos[1], &eff).a);
    // Focusing the same pane again does nothing.
    focus.set_focused(PaneId(1), Some(end), &eff);
    assert!(!focus.animating());
    // Reduced motion: a 100 ms crossfade.
    let reduced = Look {
        reduce_motion: true,
        ..Look::default()
    }
    .effective();
    let mut f = PaneFocus::new();
    f.set_focused(PaneId(0), None, &reduced);
    f.set_focused(PaneId(1), Some(l0), &reduced);
    f.step(0.05);
    assert!(f.animating());
    f.step(0.06);
    assert!(!f.animating(), "100 ms under reduced motion");
}

// ---- T-CONTRAST ------------------------------------------------------------------------

/// `bottom_2x2_split`: a 2 x 2 split of a 100 x 30 window (default look, no floor), every
/// pane focused in turn with the cursor at the centre and in the corners: the relaxed gates
/// hold on every cell of every sheet (focused and unfocused) and no cell is emissive. The
/// unfocused sheets see the cone across the dividers plus the ambient light only.
#[test]
fn bottom_2x2_split() {
    let (cw, ch) = CELL;
    let (w, h) = Geometry::window_for_grid(100, 30, SCALE, cw, ch);
    let half_w = (w as f32 - GAP) / 2.0;
    let half_h = (h as f32 - GAP) / 2.0;
    let mut rects: Vec<Rect> = Vec::new();
    for y in [0.0, half_h + GAP] {
        for x in [0.0, half_w + GAP] {
            rects.push(Rect {
                x0: x,
                y0: y,
                x1: x + half_w,
                y1: y + half_h,
            });
        }
    }
    let geos: Vec<Geometry> = rects
        .iter()
        .map(|&r| Geometry::for_pane(w, h, r, SCALE, cw, ch, opts()))
        .collect();
    let mut worst_g1 = (f32::MAX, String::new());
    let mut worst: [(f32, String); 4] = std::array::from_fn(|_| (f32::MAX, String::new()));
    for style in [
        InkStyle::Fresh,
        InkStyle::Seasoned,
        InkStyle::Worn,
        InkStyle::Clean,
    ] {
        let look = Look {
            style,
            ..Look::preset(Preset::Spec)
        };
        let eff = look.effective();
        assert_eq!(eff.lamp.model, LampModel::Bottom);
        let field = LampField::new(&geos[0], &eff);
        let field_dim = field.with_lamp_dim(eff.lamp.unfocused_dim);
        let luma = InkLuma::for_default_fg(&eff);
        let dmin = (eff.style.params().density_min * eff.darkness).min(1.0);
        let g2_floor = if style == InkStyle::Worn {
            RELAXED_GATES.2
        } else {
            RELAXED_GATES.1
        };
        for (fi, fg) in geos.iter().enumerate() {
            for (c, r) in [
                (fg.cols / 2, fg.rows / 2),
                (0, 0),
                (fg.cols - 1, 0),
                (0, fg.rows - 1),
                (fg.cols - 1, fg.rows - 1),
            ] {
                let light = LightState::single(LampPose::for_cursor(fg, &eff, c as f32, r as f32));
                for (pi, pg) in geos.iter().enumerate() {
                    let mut map = InkStateMap::new(pg.cols, pg.rows);
                    map.update(pg, &eff, &field, &light);
                    for row in 0..pg.rows {
                        for col in 0..pg.cols {
                            assert_ne!(map.get(col, row), STATE_EMISSIVE);
                            // Unfocused sheets: `lamp.unfocused_dim` on the lamp term only.
                            let lv = if pi == fi { &field } else { &field_dim }
                                .light_v(&light, pg.cell_centre(col, row));
                            let g1 = luma.contrast_at(lv, false, 1.0);
                            let g2 = luma.contrast_at(lv, false, dmin);
                            let at = format!(
                                "{style:?} focus {fi} cursor ({c},{r}) pane {pi} cell ({col},{row})"
                            );
                            let (f1, f2) = (RELAXED_GATES.0, g2_floor);
                            assert!(g1 >= f1, "G1 {g1} {at}");
                            assert!(g2 >= f2, "G2 {g2} {at}");
                            if pi != fi && g1 < worst_g1.0 {
                                worst_g1 = (g1, at.clone());
                            }
                            let k = style as usize % 4;
                            if g2 < worst[k].0 {
                                worst[k] = (g2, at);
                            }
                        }
                    }
                }
            }
        }
    }
    println!(
        "bottom_2x2_split: worst G1 on an unfocused sheet {:.3} at {}",
        worst_g1.0, worst_g1.1
    );
    for (i, w) in worst.iter().enumerate() {
        println!(
            "bottom_2x2_split: style {i}: worst G2 {:.2} at {}",
            w.0, w.1
        );
    }
}

// ---- performance -----------------------------------------------------------------------

/// Frame CPU time with four panes (SPEC 9: full-screen damage <= 4 ms for pass A + B encode,
/// lamp-only <= 1 ms). Prints the numbers; asserts only in release builds, with a CI margin.
/// Reference: 200 x 60 cells in total, 2x scale.
#[test]
#[allow(clippy::too_many_lines, reason = "one scripted frame loop")]
fn four_pane_frame_time() {
    let Some(gpu) = gpu() else { return };
    let text = TextSystem::with_chain(&bundled_family(), None, 15.0, SCALE).expect("fonts");
    let mut r = Renderer::with_text(&gpu, FORMAT, text);
    let eff = Look::default().effective();
    r.set_look(&eff, ColorMode::Ink);
    let (window, rects) = layout(Split::Quad, 100, 30);
    let geos: Vec<Geometry> = rects.iter().map(|&rc| pane_geo(window, rc)).collect();
    let mut skins: Vec<Skin> = Vec::new();
    for (i, g) in geos.iter().enumerate() {
        let id = PaneId(i as u32);
        r.add_pane(id);
        let content = r.pane_mut(id).expect("pane");
        content.set_layout(g);
        let mut skin = Skin::new();
        skin.set_layout(g, &eff);
        skin.set_cursor(g, &eff, Some((40, 10)));
        skin.snap();
        skins.push(skin);
    }
    let off = Offscreen::new(r.device(), window.0, window.1, FORMAT);
    let frames: Vec<PaneFrame> = geos
        .iter()
        .enumerate()
        .map(|(i, &geo)| PaneFrame {
            id: PaneId(i as u32),
            geo,
            dim: if i == 0 { 1.0 } else { eff.lamp.unfocused_dim },
        })
        .collect();
    let mut focus = PaneFocus::new();
    focus.set_focused(PaneId(0), None, &eff);
    let mut frame = |r: &mut Renderer, seed: u32, full: bool| {
        if full {
            for (i, g) in geos.iter().enumerate() {
                let content = r.pane_mut(PaneId(i as u32)).expect("pane");
                for row in 0..g.rows as usize {
                    let out = content.row_mut(row).expect("row");
                    out.reset(g.cols as usize, u64::from(seed) * 1000 + row as u64);
                    for (c, cell) in out.cells.iter_mut().enumerate() {
                        let k = (c as u32 + row as u32 * 7 + seed + i as u32) % 94;
                        *cell = GridCell {
                            ch: char::from(33 + k as u8),
                            fg: if k.is_multiple_of(5) {
                                TermColor::Indexed(2)
                            } else {
                                TermColor::Default
                            },
                            ..GridCell::default()
                        };
                    }
                }
            }
        }
        let light = focus.light(skins[0].light_state(&geos[0], &eff));
        for (i, skin) in skins.iter_mut().enumerate() {
            skin.set_lamp_dim(if i == 0 { 1.0 } else { eff.lamp.unfocused_dim });
            if skin.update_map_with(&geos[i], &eff, &light) {
                r.upload_pane_ink_map(PaneId(i as u32), skin.map());
            }
        }
        let scene = SceneParams {
            eff,
            light,
            flicker: 1.0,
            dim: 1.0,
            time: 0.0,
            dither: true,
            guide_dots: None,
            strikes: Strikes::default(),
        };
        let t0 = std::time::Instant::now();
        let t = r.render_scene(&off.view, &scene, &frames, &Chrome::new());
        let cpu = t0.elapsed().as_secs_f64() * 1e6;
        // Wait for the GPU outside the measurement so the next frame is not throttled by
        // the queue's in-flight limit.
        let _ = r.device().poll(wgpu::PollType::wait_indefinitely());
        let _ = t;
        cpu
    };
    // Warm up the atlas and pipelines.
    for s in 0..3 {
        frame(&mut r, s, true);
    }
    let mut full: Vec<f64> = (3..13).map(|s| frame(&mut r, s, true)).collect();
    // A damaged row in one pane only: the other three keep their pass A.
    let mut one: Vec<f64> = (0..10)
        .map(|s| {
            let content = r.pane_mut(PaneId(2)).expect("pane");
            content.row_mut(5).expect("row").cells[3].ch = char::from(65 + s as u8);
            frame(&mut r, 100, false)
        })
        .collect();
    let mut lamp: Vec<f64> = (0..10).map(|_| frame(&mut r, 100, false)).collect();
    let med = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let (f, o, l) = (med(&mut full), med(&mut one), med(&mut lamp));
    // GPU time of the last frame from timestamp queries (full damage frame).
    frame(&mut r, 200, true);
    let _ = r.device().poll(wgpu::PollType::wait_indefinitely());
    match r.read_gpu_times(true) {
        Some((a, b)) => println!(
            "four panes GPU time (timestamps), full damage: pass A {:?} ms, pass B {:?} ms",
            a.map(|n| n / 1e6),
            b.map(|n| n / 1e6)
        ),
        None => println!("four panes GPU time: timestamps not supported"),
    }
    println!(
        "four panes ({}x{} px, 4 x 100x30 cells, release={}): full damage {:.2} ms, one pane damaged {:.2} ms, no damage {:.2} ms (frame CPU: content + pass A + B encode)",
        window.0,
        window.1,
        !cfg!(debug_assertions),
        f / 1000.0,
        o / 1000.0,
        l / 1000.0
    );
    if !cfg!(debug_assertions) {
        // Budgets of SPEC 9 are for one 200 x 60 window; four 100 x 30 panes hold the same
        // number of cells.
        assert!(f / 1000.0 < 4.0, "full damage {:.2} ms", f / 1000.0);
        assert!(
            o / 1000.0 < f / 1000.0,
            "per-pane damage skips pass A of the others"
        );
        assert!(l / 1000.0 < 1.0, "no content damage {:.2} ms", l / 1000.0);
    }
}

/// The source height is one named factor of `rx`.
#[test]
fn height_factor_is_the_named_constant() {
    let (geos, eff) = two_pane_geos();
    let f = LampField::new(&geos[0], &eff);
    assert!((f.height - BOTTOM_HEIGHT_FRAC * f.rx).abs() < 1e-3);
}

/// `lamp.unfocused_dim` (SPEC 3.3): an unfocused sheet is multiplied by it, the focused one
/// and the desk are not; the multiplier crossfades with the focus.
#[test]
fn unfocused_sheets_are_dimmed_and_fade_with_the_focus() {
    let eff = Look::default().effective();
    let d = eff.lamp.unfocused_dim;
    assert!((d - 0.85).abs() < 1e-6, "default 0.85");
    let mut f = PaneFocus::new();
    f.set_focused(PaneId(0), None, &eff);
    assert_eq!(f.dim(PaneId(0), d), 1.0);
    assert_eq!(f.dim(PaneId(1), d), d);
    let light = LightState::single(LampPose::reading(&pane_geo(
        layout(Split::Two, 48, 12).0,
        layout(Split::Two, 48, 12).1[0],
    )));
    f.set_focused(PaneId(1), Some(light), &eff);
    assert_eq!(f.dim(PaneId(0), d), 1.0, "starts where it was");
    assert_eq!(f.dim(PaneId(1), d), d);
    f.step(0.075);
    let (a, b) = (f.dim(PaneId(0), d), f.dim(PaneId(1), d));
    assert!(a < 1.0 && a > d && b > d && b < 1.0, "{a} {b}");
    f.step(0.2);
    assert_eq!((f.dim(PaneId(0), d), f.dim(PaneId(1), d)), (d, 1.0));
}

/// `lamp.unfocused_dim` multiplies the lamp term only: outside the cone (no spill) the light
/// is the ambient light alone, and an unfocused pane renders exactly like the focused one
/// (rendered, vignette off); the model agrees, and the lamp term scales by the dim.
#[test]
fn ambient_is_the_same_on_unfocused_and_focused_panes() {
    let (geos, eff) = two_pane_geos();
    let d = eff.lamp.unfocused_dim;
    let field = LampField::new(&geos[0], &eff);
    let dimmed = field.with_lamp_dim(d);
    let state = LightState::single(LampPose::for_cursor(&geos[1], &eff, 20.0, 5.0));
    for p in [[100.0, 100.0], [1500.0, 300.0], [900.0, 480.0]] {
        let (a, b) = (field.light(&state, p), dimmed.light(&state, p));
        assert!(
            ((b - field.ambient) - d * (a - field.ambient)).abs() < 1e-6,
            "lamp term scales by the dim, ambient does not"
        );
    }
    let flat = LampField {
        brightness: 0.0,
        ..field
    };
    assert_eq!(
        flat.with_lamp_dim(d).light(&state, [10.0, 10.0]),
        flat.light(&state, [10.0, 10.0])
    );
    let Some(gpu) = gpu() else { return };
    let mut look = Look::default();
    // Outside a narrow cone with no spill the lamp term is 0: only the ambient light is left.
    look.lamp.bottom.half_angle = 20.0;
    look.lamp.spill = 0.0;
    look.vignette = Some(0.0);
    let mut w = Window::new(&gpu, Split::Two, look, 1, &[(20, 8), (31, 8)]);
    let img = w.render(&Chrome::new());
    let (a, b) = (
        img.get_pixel(w.rects[0].x0 as u32 + 300, 480),
        img.get_pixel(w.rects[1].x0 as u32 + 300, 480),
    );
    for k in 0..3 {
        assert!(a[k].abs_diff(b[k]) <= 1, "ambient {a:?} vs {b:?}");
    }
    // More than 16 panes are reported, not dropped silently.
    let frames: Vec<PaneFrame> = (0..18)
        .map(|i| PaneFrame {
            id: PaneId(i),
            geo: w.geos[0],
            dim: 1.0,
        })
        .collect();
    let off = Offscreen::new(w.r.device(), w.size.0, w.size.1, FORMAT);
    let scene = w.scene();
    let t = w.r.render_scene(&off.view, &scene, &frames, &Chrome::new());
    assert_eq!(t.panes_dropped, 2);
}

// ---- chrome elements (SPEC 3.9, P9) ------------------------------------------------------

fn chrome_metrics() -> inkterm_render::chrome::Metrics {
    inkterm_render::chrome::Metrics {
        scale: SCALE,
        cell_w: CELL.0 as f32,
        cell_h: CELL.1 as f32,
    }
}

/// The tab bar on the sheet: paper-tone strip, three tabs (active, hovered, one with an
/// activity dot), hairline under the bar.
#[test]
fn tabbar_paper() {
    use inkterm_render::chrome::{TabBarSpec, TabSpec, tab_bar};
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut w = Window::new(&gpu, Split::Two, Look::default(), 1, &[(20, 8), (31, 8)]);
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect { x0, y0, x1, y1 };
    let tab = |i: f32, label: &str, active: bool, hover: bool, dot: Option<u32>| {
        let x0 = 156.0 + i * 308.0;
        TabSpec {
            rect: r(x0, 66.0, x0 + 300.0, 114.0),
            close: r(x0 + 300.0 - 48.0, 66.0, x0 + 300.0 - 8.0, 114.0),
            label: label.to_owned(),
            active,
            hover,
            dot,
        }
    };
    let spec = TabBarSpec {
        bar: r(0.0, 60.0, w.size.0 as f32, 120.0),
        paper: 0xEA_DB_D0,
        ink: 0x1A_14_12,
        tabs: vec![
            tab(0.0, "zsh - inkterm", true, false, None),
            tab(1.0, "cargo test", false, true, Some(0xE8_B4_5A)),
            tab(2.0, "a long tab title that is cut", false, false, None),
        ],
    };
    let mut chrome = Chrome::new();
    tab_bar(&mut chrome, &chrome_metrics(), &spec);
    let img = w.render(&chrome);
    golden("tabbar_paper", &img);
}

/// The search pill at the top right of the focused pane: a query, "3/17", the case switch on.
#[test]
fn search_pill() {
    use inkterm_render::chrome::{SearchPill, pill_layout, search_pill};
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut w = Window::new(&gpu, Split::Two, Look::default(), 1, &[(20, 8), (31, 8)]);
    let m = chrome_metrics();
    let l = pill_layout(&w.rects[1], 0.0, &m);
    let mut chrome = Chrome::new();
    search_pill(
        &mut chrome,
        &m,
        &l,
        &SearchPill {
            query: "fox".to_owned(),
            count: "3/17".to_owned(),
            regex: false,
            case_sensitive: true,
            problem: false,
        },
        None,
    );
    let img = w.render(&chrome);
    golden("search_pill", &img);
    // Inside the pill the colour is its own: dark, whatever the lamp does.
    let [cx, cy] = l.pill.centre();
    let p = img.get_pixel(l.pill.x0 as u32 + 4, cy as u32);
    assert!(p[0] < 60 && p[1] < 50, "pill {p:?} at {cx}");
}

/// An error banner at the top of the window, the quick bar at the bottom centre and the link
/// tip at the bottom left.
#[test]
fn banner() {
    use inkterm_render::chrome::{BannerKind, QuickState, banner, quick_bar, quick_layout, tip};
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut w = Window::new(&gpu, Split::Two, Look::default(), 1, &[(20, 8), (31, 8)]);
    let m = chrome_metrics();
    let area = Rect {
        x0: 0.0,
        y0: 0.0,
        x1: w.size.0 as f32,
        y1: w.size.1 as f32,
    };
    let mut chrome = Chrome::new();
    banner(
        &mut chrome,
        &m,
        &area,
        20.0,
        " inkterm.toml:4:8: error: unknown key ink.stile ",
        BannerKind::Error,
    );
    let l = quick_layout(area.x1, area.y1, &m);
    quick_bar(
        &mut chrome,
        &m,
        &l,
        &QuickState {
            lamp: true,
            style: 2,
            daylight: false,
            sound: true,
            plain: false,
        },
        None,
    );
    tip(&mut chrome, &m, &area, " https://example.com/a/b ");
    let img = w.render(&chrome);
    golden("banner", &img);
}

/// An image of the left pane that overhangs its right edge is clipped by the sheet: the
/// divider (desk) and the right pane stay pixel-identical to the frame without the image,
/// while the image is visible (lit) inside the left pane.
#[test]
fn image_is_clipped_by_the_split() {
    let Some(gpu) = gpu() else { return };
    let mut w = Window::new(&gpu, Split::Two, Look::default(), 1, &[(20, 8), (31, 8)]);
    let without = w.render(&Chrome::new());
    let geo = w.geos[0];
    // Opaque magenta block, 20 x 8 cells, starting 12 columns before the pane's right edge.
    let (iw, ih) = (4u32, 4u32);
    let pixels: Vec<u8> = (0..iw * ih).flat_map(|_| [230, 20, 200, 255]).collect();
    let image = RenderImage {
        image_id: 1,
        generation: 1,
        pixels: pixels.into(),
        width: iw,
        height: ih,
        row: 2,
        col: geo.cols.cast_signed() - 12,
        offset_x: 0,
        offset_y: 0,
        dest_w: 20 * CELL.0,
        dest_h: 8 * CELL.1,
        crop: [0, 0, iw, ih],
        z: 0,
    };
    w.r.pane_mut(PaneId(0)).expect("pane").set_images(&[image]);
    let with = w.render(&Chrome::new());
    let sheet = w.geos[0].sheet;
    let mut inside = 0u32;
    for y in 0..with.height() {
        for x in 0..with.width() {
            let (a, b) = (with.get_pixel(x, y), without.get_pixel(x, y));
            if (x as f32) < sheet.x1 - 1.0 && (x as f32) >= sheet.x0 {
                inside += u32::from(a != b);
            } else if (x as f32) >= sheet.x1 + 1.0 {
                assert_eq!(a, b, "pixel ({x},{y}) outside the sheet changed");
            }
        }
    }
    assert!(
        inside > 10_000,
        "image not drawn inside the sheet: {inside}"
    );
    if !common::skip_pixel_goldens() {
        golden("image_split_clipped", &with);
    }
}

/// D132 in a split at 2x (offset sheets, wide and last-cell cursors, a selection): frames where
/// only a cursor or selection changed repaint just the overlay box of that pane and must
/// match a full repaint bit for bit.
#[test]
fn cursor_only_frames_match_full_repaints_in_a_split() {
    type Step = fn(&mut Window);
    let Some(gpu) = gpu() else { return };
    let start = [(20, 8), (31, 8)];
    let mut live = Window::new(&gpu, Split::Two, Look::default(), 1, &start);
    live.render(&Chrome::new());
    let steps: [Step; 4] = [
        |w| set_cursor(w, 1, (47, 11), false),
        |w| set_cursor(w, 1, (10, 3), true),
        |w| set_cursor(w, 0, (0, 0), false),
        |w| {
            w.r.pane_mut(PaneId(1))
                .expect("pane")
                .set_selection(&[(2, 3, 12)]);
        },
    ];
    for (i, step) in steps.iter().enumerate() {
        let before = live.r.patched_frames();
        step(&mut live);
        let a = live.render_with(&Chrome::new(), false);
        assert!(
            live.r.patched_frames() > before,
            "step {i} took the patch path"
        );
        for id in [PaneId(0), PaneId(1)] {
            let rows = live.r.pane(id).expect("pane").stats().rows_rebuilt;
            assert_eq!(rows, 0, "step {i}: pane {id:?} rebuilt rows");
        }
        let mut reference = Window::new(&gpu, Split::Two, Look::default(), 1, &start);
        for s in &steps[..=i] {
            s(&mut reference);
        }
        let b = reference.render(&Chrome::new());
        let same = a.pixels().zip(b.pixels()).filter(|(x, y)| x == y).count();
        assert_eq!(
            same,
            (a.width() * a.height()) as usize,
            "step {i}: pixels differ"
        );
    }
}

fn set_cursor(w: &mut Window, pane: u32, (col, row): (u32, u32), wide: bool) {
    let focused = pane == 1;
    w.r.pane_mut(PaneId(pane))
        .expect("pane")
        .set_cursor(Some(GridCursor {
            col,
            row,
            style: if wide {
                CursorStyle::Block
            } else {
                CursorStyle::IBeam
            },
            wide,
            focused,
        }));
}

// ---- result marks under a tab bar (M9 WP1e) ----------------------------------------------

/// T-GOLD `mark_split_tabbar`: two panes under the tab bar, a mark in each (the OK clip in the
/// left pane, the failure clip in the right one), 24 pt tall, extending below the ink (the 14 pt
/// padding band, D237); they change only pixels below the bar and inside their own sheets.
#[test]
fn mark_split_tabbar() {
    use inkterm_render::chrome::{TabBarSpec, TabSpec, tab_bar};
    use inkterm_render::lottie::{self, ColourMode, Flattener, Place};
    use inkterm_render::mark::{self, PaneBand};
    use inkterm_render::stroke::FigureDraw;
    use std::sync::Arc;
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut w = Window::new_below(
        &gpu,
        Split::Two,
        Look::default(),
        1,
        &[(20, 8), (31, 8)],
        120.0,
    );
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect { x0, y0, x1, y1 };
    let spec = TabBarSpec {
        bar: r(0.0, 60.0, w.size.0 as f32, 120.0),
        paper: 0xEA_DB_D0,
        ink: 0x1A_14_12,
        tabs: vec![TabSpec {
            rect: r(156.0, 66.0, 456.0, 114.0),
            close: r(408.0, 66.0, 448.0, 114.0),
            label: "zsh - inkterm".to_owned(),
            active: true,
            hover: false,
            dot: None,
        }],
    };
    let mut chrome = Chrome::new();
    tab_bar(&mut chrome, &chrome_metrics(), &spec);
    let bare = w.render(&chrome);
    let mut figs = Vec::new();
    for (i, name) in ["mark-ok", "mark-fail"].into_iter().enumerate() {
        let (clip, frame) = if i == 0 {
            (lottie::mark_ok().expect("clip"), 100.0)
        } else {
            (lottie::mark_fail().expect("clip"), 59.0)
        };
        let bounds = mark::recorded_bounds(name).expect("bounds");
        let g = w.geos[i];
        let sheet = [g.sheet.x0, g.sheet.y0, g.sheet.x1, g.sheet.y1];
        let band = PaneBand {
            scale: SCALE,
            sheet,
            grid_y: g.grid_y,
            strip: 0.0,
            obstacles: &[],
            search_open: false,
        };
        let l = mark::layout(&band, &bounds).expect("layout");
        assert!(l.below_ink && (l.h_pt - 24.0).abs() < 1e-4, "{l:?}");
        let m = (mark::SLOT_MARGIN_PT * SCALE).ceil();
        let place = Place {
            scale: l.factor,
            offset: [
                f64::from(m) - bounds.drawing[0] * l.factor,
                f64::from(m) - bounds.drawing[1] * l.factor,
            ],
        };
        let geometry = Flattener::new()
            .flatten(clip, frame, place, ColourMode::Own)
            .geometry;
        figs.push(FigureDraw {
            pane: PaneId(i as u32),
            origin: [l.origin[0] - m as i32, l.origin[1] - m as i32],
            clip: mark::clip(&l, sheet),
            colour: [1.0; 3],
            fade: 1.0,
            geometry: Arc::new(geometry),
            version: 1,
        });
    }
    w.r.set_figures(&figs);
    let img = w.render(&chrome);
    let mut n = 0;
    for (x, y, p) in img.enumerate_pixels() {
        let q = bare.get_pixel(x, y);
        if (0..3).any(|k| p[k] != q[k]) {
            n += 1;
            assert!(y >= 120, "({x}, {y}) is above the panes (tab bar)");
            let inside = w.geos.iter().any(|g| {
                (x as f32) >= g.sheet.x0 && (x as f32) < g.sheet.x1 && (y as f32) < g.sheet.y1
            });
            assert!(inside, "({x}, {y}) outside the sheets");
        }
    }
    assert!(n > 1000, "both marks are visible ({n} pixels)");
    golden("mark_split_tabbar", &img);
    w.r.set_figures(&[]);
    assert_eq!(
        w.render(&chrome).as_raw(),
        bare.as_raw(),
        "gone after the end"
    );
}

// ---- tab bar, night scheme (SPEC WP-N3, D311) ---------------------------------------------

/// Packed sRGB `0xRRGGBB` of a linear colour, as `win/mod.rs` `srgb_u32` (the app's helper is
/// not reachable from the render crate's tests).
fn srgb_u32(c: Rgb) -> u32 {
    let ch = |v: f32| (linear_to_srgb(v) * 255.0).round() as u32;
    ch(c[0]) << 16 | ch(c[1]) << 8 | ch(c[2])
}

/// Rec. 709 luminance of a packed sRGB colour (bytes).
fn luma_of(c: u32) -> f32 {
    0.2126 * ((c >> 16) & 0xFF) as f32
        + 0.7152 * ((c >> 8) & 0xFF) as f32
        + 0.0722 * (c & 0xFF) as f32
}

/// Rec. 709 luminance of one rendered pixel (bytes).
fn pixel_luma(img: &RgbaImage, (x, y): (u32, u32)) -> f32 {
    let p = img.get_pixel(x, y);
    0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
}

/// The window under `look` with its tab bar: three tabs, the first active, the second hovered
/// with the activity dot, the third with the bell dot. Paper and ink come from the effective
/// look, as the app passes them (`win/tabbar.rs`).
fn tabbar_window(gpu: &Gpu, look: Look) -> (Window, TabBarSpec) {
    let w = Window::new_below(gpu, Split::Two, look, 1, &[(20, 8), (31, 8)], 120.0);
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect { x0, y0, x1, y1 };
    let tab = |i: f32, label: &str, active: bool, hover: bool, dot: Option<u32>| {
        let x0 = 156.0 + i * 308.0;
        TabSpec {
            rect: r(x0, 66.0, x0 + 300.0, 114.0),
            close: r(x0 + 252.0, 66.0, x0 + 292.0, 114.0),
            label: label.to_owned(),
            active,
            hover,
            dot,
        }
    };
    let spec = TabBarSpec {
        bar: r(0.0, 60.0, w.size.0 as f32, 120.0),
        paper: srgb_u32(w.eff.theme.paper),
        ink: srgb_u32(w.eff.default_ink()),
        tabs: vec![
            tab(0.0, "zsh - inkterm", true, false, None),
            tab(1.0, "cargo test", false, true, Some(AMBER)),
            tab(2.0, "make", false, false, Some(RED)),
        ],
    };
    (w, spec)
}

/// A pixel inside a tab's pill, left of its label and clear of the rounded corners.
fn pill_point(t: &TabSpec) -> (u32, u32) {
    (t.rect.x0 as u32 + 8, (t.rect.y0 + t.rect.h() / 2.0) as u32)
}

/// The centre of a tab's activity or bell dot (10 pt inset, 7 pt disc, SPEC 3.9).
fn dot_point(t: &TabSpec) -> (u32, u32) {
    (
        (t.rect.x0 + 20.0 + 7.0) as u32,
        (t.rect.y0 + t.rect.h() / 2.0) as u32,
    )
}

/// The tab bar of `spec` under `scheme`, rendered on `w`.
fn render_tabbar(w: &mut Window, spec: &TabBarSpec, scheme: Scheme) -> RgbaImage {
    let mut chrome = Chrome::new();
    tab_bar_scheme(&mut chrome, &chrome_metrics(), spec, scheme);
    w.render(&chrome)
}

/// The same bar with tab `i` deactivated (or un-hovered): the pill is then compared at the same
/// place under the same lamp light, since the lamp falls off across the bar.
fn with_tab_plain(spec: &TabBarSpec, i: usize) -> TabBarSpec {
    let mut plain = spec.clone();
    plain.tabs[i].active = false;
    plain.tabs[i].hover = false;
    plain
}

/// The paper tab bar is unchanged by the scheme split: `tab_bar_scheme(Paper)` renders the
/// same pixels as `tab_bar`, and the paper factors keep the active pill darker than the plain one.
#[test]
fn tabbar_paper_scheme_unchanged() {
    use inkterm_render::chrome::tab_bar;
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let (mut w, spec) = tabbar_window(&gpu, Look::default());
    assert_eq!(w.eff.scheme(), Scheme::Paper);
    let img = render_tabbar(&mut w, &spec, Scheme::Paper);
    let mut by_default = Chrome::new();
    tab_bar(&mut by_default, &chrome_metrics(), &spec);
    assert!(
        img.as_raw() == w.render(&by_default).as_raw(),
        "tab_bar_scheme(Paper) renders the paper tab_bar"
    );
    let plain = render_tabbar(&mut w, &with_tab_plain(&spec, 0), Scheme::Paper);
    let active = pixel_luma(&img, pill_point(&spec.tabs[0]));
    let inactive = pixel_luma(&plain, pill_point(&spec.tabs[0]));
    let bar = mean_luma(&img, 0, 60, w.size.0, 60);
    assert!(
        active < inactive,
        "paper: active {active} < plain {inactive}"
    );
    assert!(bar > 120.0, "paper bar is light (mean {bar})");
}

/// The night tab bar (WP-N3, D311): a dark bar, light label, the active pill lifted (x 2.0)
/// above the plain one (x 1.5), the hovered pill lifted (x 1.75), and the activity and bell dots
/// visible on their pills.
#[test]
fn tabbar_night() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let (mut w, spec) = tabbar_window(
        &gpu,
        Look {
            scheme: Scheme::Night,
            ..Look::default()
        },
    );
    assert_eq!(w.eff.scheme(), Scheme::Night);
    // D295: the dots take the night palette (activity yellow 3, bell red 1).
    let mut spec = spec;
    spec.tabs[1].dot = Some(inkterm_render::chrome::tab_dot_ink(Scheme::Night, false));
    spec.tabs[2].dot = Some(inkterm_render::chrome::tab_dot_ink(Scheme::Night, true));
    let img = render_tabbar(&mut w, &spec, Scheme::Night);

    // (b) the bar is dark, and dark in absolute terms (mean over the whole strip).
    let bar = mean_luma(&img, 0, 60, w.size.0, 60);
    assert!(bar < 64.0, "night bar is dark (mean {bar})");

    // The active label: its brightest glyph pixel reaches half the ink's luminance.
    let ink = luma_of(spec.ink);
    let t = &spec.tabs[0];
    let (x0, x1) = (t.rect.x0 as u32 + 20, t.rect.x0 as u32 + 244);
    let (y0, y1) = (t.rect.y0 as u32 + 5, t.rect.y0 as u32 + 43);
    let label = (x0..x1)
        .flat_map(|x| (y0..y1).map(move |y| (x, y)))
        .map(|p| pixel_luma(&img, p))
        .fold(0.0f32, f32::max);
    assert!(label > 0.5 * ink, "night label light: {label} vs ink {ink}");

    // The active pill is lifted above the same pill when it is not active.
    let plain = render_tabbar(&mut w, &with_tab_plain(&spec, 0), Scheme::Night);
    let active = pixel_luma(&img, pill_point(&spec.tabs[0]));
    let inactive = pixel_luma(&plain, pill_point(&spec.tabs[0]));
    assert!(
        active > inactive,
        "night: active {active} > plain {inactive}"
    );

    // The hovered pill is lifted above the same pill when it is not hovered.
    let unhovered = render_tabbar(&mut w, &with_tab_plain(&spec, 1), Scheme::Night);
    let hover = pixel_luma(&img, pill_point(&spec.tabs[1]));
    let flat = pixel_luma(&unhovered, pill_point(&spec.tabs[1]));
    assert!(hover > flat, "night: hover {hover} > plain {flat}");

    // The dots stand out from their pills: the activity dot amber, the bell dot red.
    for (i, colour) in [(1, "amber"), (2, "red")] {
        let (dx, dy) = dot_point(&spec.tabs[i]);
        let dot = img.get_pixel(dx, dy);
        let gap = pixel_luma(&img, (dx, dy)) - pixel_luma(&img, pill_point(&spec.tabs[i]));
        assert!(
            gap.abs() >= 40.0,
            "{colour} dot visible on its pill ({gap})"
        );
        let (r, g, b) = (dot[0], dot[1], dot[2]);
        // The dots are lit (D296): the lamp darkens them, so only the hue is checked.
        match colour {
            "amber" => assert!(r > b + 40, "amber dot {dot:?}"),
            _ => assert!(r > g + 30, "red dot {dot:?}"),
        }
    }
    golden("tabbar_night", &img);
}

// ---- render gallery (not a gate) ------------------------------------------------------------

/// The sidebar of the gallery: synthetic names only, one row per state. `hover` is the row
/// under the pointer; `ic` turns Increase Contrast on.
#[allow(clippy::too_many_lines, reason = "one row after the other")]
fn gallery_sidebar(
    w: &Window,
    scheme: Scheme,
    ic: bool,
    hover: Option<usize>,
) -> inkterm_render::chrome::SidebarSpec {
    use inkterm_render::chrome::{SidebarBody, SidebarHeader, SidebarRow, SidebarSpec, StatusMark};
    let row = |i: usize, label: &str, active: bool| {
        let y0 = 25.0 + 25.0 * i as f32;
        SidebarRow {
            rect: Rect {
                x0: 0.0,
                y0,
                x1: 220.0,
                y1: y0 + 25.0,
            },
            indent: 0.0,
            disclosure: None,
            label: label.to_owned(),
            secondary: None,
            plus: None,
            close: Rect {
                x0: 190.0,
                y0: y0 + 3.0,
                x1: 208.0,
                y1: y0 + 21.0,
            },
            mark: None,
            unseen: false,
            elapsed: None,
            exit_text: None,
            program: None,
            active,
            current: false,
            divider: false,
            tile: None,
            count: None,
            chip: None,
            glow: 0.0,
        }
    };
    let mut rows = vec![row(0, "api-server", false), row(1, "docs", false)];
    rows[1].secondary = Some("app".to_owned());
    let mut build = row(2, "build", false);
    build.mark = Some(StatusMark::Failed(1));
    build.exit_text = Some("1".to_owned());
    rows.push(build);
    rows.push(row(3, "tests", true));
    let mut deploy = row(4, "deploy", false);
    deploy.mark = Some(StatusMark::Bell);
    rows.push(deploy);
    let mut worker = row(5, "worker", false);
    worker.mark = Some(StatusMark::Running);
    worker.elapsed = Some("0:42".to_owned());
    rows.push(worker);
    let mut lint = row(6, "lint", false);
    lint.unseen = true;
    rows.push(lint);
    let mut cache = row(7, "cache", false);
    cache.mark = Some(StatusMark::Ok);
    rows.push(cache);
    // The active workspace: bold label only, no pill, no accent.
    rows[0].current = true;
    rows[0].disclosure = Some((
        Rect {
            x0: 0.0,
            y0: 29.5,
            x1: 16.0,
            y1: 45.5,
        },
        true,
    ));
    SidebarSpec {
        scheme,
        paper: srgb_u32(w.eff.theme.paper),
        ink: srgb_u32(w.eff.default_ink()),
        increase_contrast: ic,
        rect: Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 220.0,
            y1: w.size.1 as f32 / SCALE,
        },
        right: false,
        step: None,
        ready: None,
        body: SidebarBody::Expanded {
            header: SidebarHeader {
                rect: Rect {
                    x0: 0.0,
                    y0: 0.0,
                    x1: 220.0,
                    y1: 25.0,
                },
                title: "Workspaces".to_owned(),
                plus: Rect {
                    x0: 190.0,
                    y0: 3.0,
                    x1: 208.0,
                    y1: 21.0,
                },
                waiting: None,
            },
            rows,
            hover,
        },
        hosts: None,
    }
}

/// The collapsed strip with eight cells: letters, a shared-letter digit, marks and the
/// shown cell.
fn gallery_strip(w: &Window, scheme: Scheme) -> inkterm_render::chrome::SidebarSpec {
    use inkterm_render::chrome::{SidebarBody, SidebarCell, SidebarSpec, StatusMark};
    let letters = ['a', '1', 'd', 'b', '2', 'c', 'e', 'f'];
    let marks = [
        Some(StatusMark::Ok),
        Some(StatusMark::Failed(2)),
        None,
        Some(StatusMark::Running),
        None,
        Some(StatusMark::Bell),
        None,
        Some(StatusMark::Ok),
    ];
    let cells = (0..8)
        .map(|i| SidebarCell {
            rect: Rect {
                x0: 0.0,
                y0: 44.0 * i as f32,
                x1: 40.0,
                y1: 44.0 * i as f32 + 40.0,
            },
            letter: letters[i],
            mark: marks[i],
            active: i == 0,
        })
        .collect();
    SidebarSpec {
        scheme,
        paper: srgb_u32(w.eff.theme.paper),
        ink: srgb_u32(w.eff.default_ink()),
        increase_contrast: false,
        rect: Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 40.0,
            y1: w.size.1 as f32 / SCALE,
        },
        right: false,
        step: None,
        ready: None,
        body: SidebarBody::Strip { cells },
        hosts: None,
    }
}

/// Render gallery, not a gate: the sidebar in the lamp (light) and night (dark) schemes,
/// expanded (normal, hover, selected, failed, running, unseen, bell, OK rows) and as the
/// collapsed strip, plus a list scrolled 10 pt so the top row is half hidden under the
/// header. Written to `INKTERM_GALLERY_DIR`.
///
/// Needs a Metal GPU adapter, like the golden tests; without one it prints and returns.
/// Run: `INKTERM_GALLERY_DIR=<dir> cargo test -p inkterm-render --test t_multipane gallery -- --ignored --nocapture`
#[test]
#[ignore = "render gallery: writes PNGs to INKTERM_GALLERY_DIR (needs a GPU)"]
#[allow(
    clippy::too_many_lines,
    reason = "gallery: one render per state, kept in one place"
)]
fn gallery() {
    use inkterm_render::chrome::{TabBarSpec, TabSpec, sidebar, tab_bar, tab_dot_ink};
    let Ok(dir) = std::env::var("INKTERM_GALLERY_DIR") else {
        eprintln!("INKTERM_GALLERY_DIR is not set; nothing written");
        return;
    };
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("gallery dir");
    let Some(gpu) = gpu() else {
        eprintln!("no GPU adapter; gallery skipped");
        return;
    };
    let save = |name: &str, img: &RgbaImage| {
        img.save(dir.join(format!("{name}.png"))).expect("save png");
    };
    let variants = [
        ("lamp", Look::default(), Scheme::Paper),
        (
            "night",
            Look {
                scheme: Scheme::Night,
                ..Look::default()
            },
            Scheme::Night,
        ),
    ];
    for (name, look, scheme) in variants {
        let mut ws = Window::new(&gpu, Split::Two, look, 1, &[(20, 8), (31, 8)]);
        let mut c = Chrome::new();
        sidebar(
            &mut c,
            &chrome_metrics(),
            &gallery_sidebar(&ws, scheme, false, Some(1)),
        );
        save(&format!("sidebar_{name}_expanded"), &ws.render(&c));
        let mut c = Chrome::new();
        sidebar(&mut c, &chrome_metrics(), &gallery_strip(&ws, scheme));
        save(&format!("sidebar_{name}_strip"), &ws.render(&c));
        if scheme == Scheme::Paper {
            let mut scrolled = gallery_sidebar(&ws, scheme, false, None);
            if let inkterm_render::chrome::SidebarBody::Expanded { rows, .. } = &mut scrolled.body {
                for row in rows.iter_mut() {
                    row.rect.y0 -= 10.0;
                    row.rect.y1 -= 10.0;
                    row.close.y0 -= 10.0;
                    row.close.y1 -= 10.0;
                }
            }
            let mut c = Chrome::new();
            sidebar(&mut c, &chrome_metrics(), &scrolled);
            save("sidebar_lamp_scrolled_half_row", &ws.render(&c));
        }
    }
    // Narrow window: the last tab runs past the bar's right edge; it is clipped to the bar.
    let mut ws = Window::new(&gpu, Split::Two, Look::default(), 1, &[(20, 8), (31, 8)]);
    let w_pt = ws.size.0 as f32 / SCALE;
    let narrow = TabBarSpec {
        bar: Rect {
            x0: 0.0,
            y0: 60.0,
            x1: w_pt,
            y1: 120.0,
        },
        paper: srgb_u32(ws.eff.theme.paper),
        ink: srgb_u32(ws.eff.default_ink()),
        tabs: vec![
            TabSpec {
                rect: Rect {
                    x0: 0.0,
                    y0: 66.0,
                    x1: w_pt * 0.45,
                    y1: 114.0,
                },
                close: Rect {
                    x0: w_pt * 0.45 - 40.0,
                    y0: 66.0,
                    x1: w_pt * 0.45 - 8.0,
                    y1: 114.0,
                },
                label: "zsh - inkterm".to_owned(),
                active: true,
                hover: false,
                dot: None,
            },
            TabSpec {
                rect: Rect {
                    x0: w_pt * 0.5,
                    y0: 66.0,
                    x1: w_pt * 0.95,
                    y1: 114.0,
                },
                close: Rect {
                    x0: w_pt * 0.95 - 40.0,
                    y0: 66.0,
                    x1: w_pt * 0.95 - 8.0,
                    y1: 114.0,
                },
                label: "cargo test --workspace".to_owned(),
                active: false,
                hover: false,
                dot: Some(tab_dot_ink(Scheme::Paper, false)),
            },
            TabSpec {
                rect: Rect {
                    x0: w_pt * 0.97,
                    y0: 66.0,
                    x1: w_pt * 1.4,
                    y1: 114.0,
                },
                close: Rect {
                    x0: w_pt * 1.4 - 40.0,
                    y0: 66.0,
                    x1: w_pt * 1.4 - 8.0,
                    y1: 114.0,
                },
                label: "deploy-production".to_owned(),
                active: false,
                hover: false,
                dot: None,
            },
        ],
    };
    let mut c = Chrome::new();
    tab_bar(&mut c, &chrome_metrics(), &narrow);
    save("tabbar_narrow_window", &ws.render(&c));
    eprintln!("gallery written to {}", dir.display());
}
