//! Clear-screen letter fall, rendering (FR-FX-4, D148): T-GOLD `fall_render_mid_frame` (the
//! default scene after a clear at a frozen time, the t = 0 frame against the frame before the
//! clear, a two-pane split clipped to its own sheets) and the reviewer captures.
//!
//! The scene is built the way the application does it: the pre-clear cells become registered
//! glyphs and physics inputs, the cleared screen (a prompt and a cursor, or nothing) is the
//! pane content, and the fall layer is drawn by `render_scene` in pass B. Goldens live in
//! `tests/golden/*.png` (T-GOLD tolerance: per-channel delta <= 2 on 99.9% of pixels);
//! regenerate with `INKTERM_UPDATE_GOLDEN=1`. Pixel comparisons honour
//! `INKTERM_SKIP_PIXEL_GOLDENS` (D135); GPU tests skip with a message when no Metal adapter
//! exists.

#![allow(
    clippy::float_cmp,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::too_many_lines,
    reason = "test harness: setup failures must fail the test"
)]

use crate::common;

use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use inkterm_render::fall::{Fall, Frame, GlyphIn, Params, Rect as FRect, Trigger};
use inkterm_render::fall_gpu::{FallGlyph, FallItem};
use inkterm_render::gpu::{Gpu, Offscreen, Renderer, Strikes};
use inkterm_render::grid::{CursorStyle, GridCell, GridCursor, GridRow, flags};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, Rect};
use inkterm_render::model::look::{EffectiveLook, Look, Scheme};
use inkterm_render::model::palette::{ColorMode, TermColor};
use inkterm_render::skin::{PaneFocus, Skin};
use inkterm_render::text::{TextSystem, bundled_family};
use inkterm_render::window::{Chrome, PaneFrame, PaneId, SceneParams};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const GAP: f32 = 12.0;
const SCALE: f32 = 2.0;
const TOLERANCE: u8 = 2;
const MIN_MATCH: f64 = 0.999;
/// Courier Prime at 15 pt, 2x.
const CELL: (u32, u32) = (18, 38);
/// Fixed seeds of the scene (the same per pane id).
const SEED: u64 = 0x5EED_F411;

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

fn opts() -> LayoutOpts {
    LayoutOpts::default()
}

/// Sample screen text of a pane: a short session on a full screen.
fn screen_text(r: usize, letter: char) -> String {
    match r {
        0 => format!("user@inkterm ~ % ls -l   # pane {letter}"),
        1 => "-rw-r--r--  1 user  1204 README.md".to_owned(),
        2 => "drwxr-xr-x  5 user   160 src".to_owned(),
        3 => "drwxr-xr-x  3 user    96 docs".to_owned(),
        4 => "user@inkterm ~ % cat notes.txt".to_owned(),
        5 => "The quick brown fox jumps over".to_owned(),
        6 => "the lazy dog 0123456789 {}[]()".to_owned(),
        7 => "user@inkterm ~ % git status".to_owned(),
        8 => "On branch main, nothing to commit".to_owned(),
        r if r % 3 == 0 => format!("row {r:02}: sphinx of black quartz, judge my vow"),
        r if r % 3 == 1 => format!("  [{r:02}] ok  42 passed; 0 failed; 3 ignored"),
        _ => String::new(),
    }
}

fn write_row(row: &mut GridRow, text: &str) {
    for (c, ch) in text.chars().enumerate().take(row.cells.len()) {
        row.cells[c] = GridCell {
            ch,
            ..GridCell::default()
        };
    }
}

/// What the pane shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    /// The text before the clear.
    Full,
    /// Right after the clear: a blank screen (the "blank-after-clear child").
    Blank,
    /// After the clear with the new prompt and the cursor on it.
    Prompt,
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
    fn new(gpu: &Gpu, panes: usize, cols: u32, rows: u32) -> Self {
        Self::new_with(gpu, panes, cols, rows, Look::default())
    }

    fn new_with(gpu: &Gpu, panes: usize, cols: u32, rows: u32, look: Look) -> Self {
        let text = TextSystem::with_chain(&bundled_family(), None, 15.0, SCALE).expect("fonts");
        let mut r = Renderer::with_text(gpu, FORMAT, text);
        let m = r.cell_metrics();
        assert_eq!((m.cell_w, m.cell_h), CELL, "cell metrics of Courier Prime");
        let eff = look.effective();
        r.set_look(&eff, ColorMode::Ink);
        let (pw, ph) = Geometry::window_for_grid_with(cols, rows, SCALE, CELL.0, CELL.1, opts());
        let (pw, ph) = (pw as f32, ph as f32);
        let w = pw * panes as f32 + GAP * (panes as f32 - 1.0);
        let size = (w as u32, ph as u32);
        let rects: Vec<Rect> = (0..panes)
            .map(|i| {
                let x0 = i as f32 * (pw + GAP);
                Rect {
                    x0,
                    y0: 0.0,
                    x1: x0 + pw,
                    y1: ph,
                }
            })
            .collect();
        let geos: Vec<Geometry> = rects
            .iter()
            .map(|&rc| Geometry::for_pane(size.0, size.1, rc, SCALE, CELL.0, CELL.1, opts()))
            .collect();
        let mut skins = Vec::new();
        for (i, geo) in geos.iter().enumerate() {
            r.add_pane(PaneId(i as u32)).set_layout(geo);
            let mut skin = Skin::new();
            skin.set_layout(geo, &eff);
            skin.set_cursor(geo, &eff, Some((0, 0)));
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

    fn set_screen(&mut self, screen: Screen) {
        for (i, geo) in self.geos.clone().iter().enumerate() {
            let id = PaneId(i as u32);
            let content = self.r.pane_mut(id).expect("pane");
            for row in 0..geo.rows as usize {
                let out = content.row_mut(row).expect("row");
                out.reset(geo.cols as usize, 1000 * (i as u64 + 1) + row as u64);
                let text = match screen {
                    Screen::Full => screen_text(row, char::from(b'A' + i as u8)),
                    Screen::Prompt if row == 0 => "user@inkterm ~ % ".to_owned(),
                    Screen::Blank | Screen::Prompt => String::new(),
                };
                write_row(out, &text);
            }
            let cursor = match screen {
                // Blank: the lamp has not moved yet, so the frame is lit like the one before.
                Screen::Full | Screen::Blank => (20, 8),
                Screen::Prompt => (17, 0),
            };
            content.set_cursor((screen != Screen::Blank).then_some(GridCursor {
                col: cursor.0,
                row: cursor.1,
                style: CursorStyle::IBeam,
                wide: false,
                focused: i == 0,
            }));
            self.skins[i].set_cursor(geo, &self.eff, Some(cursor));
            self.skins[i].snap();
        }
    }

    /// Registers the glyphs of the full screen of every pane and starts one trigger each at
    /// `t0 = 0` with the fixed seed.
    fn trigger(&mut self) -> Fall {
        self.trigger_with(
            &|pane, row| screen_text(row, char::from(b'A' + pane as u8)),
            0,
        )
    }

    /// As [`Scene::trigger`] with the text of each (pane, row) and the first row that falls.
    fn trigger_with(&mut self, text: &dyn Fn(usize, usize) -> String, first_row: usize) -> Fall {
        let mut fall = Fall::new();
        self.add_triggers(&mut fall, text, first_row, 0.0, 0);
        fall
    }

    /// Registers the glyphs and adds one trigger per pane to `fall` at time `t0`.
    fn add_triggers(
        &mut self,
        fall: &mut Fall,
        text: &dyn Fn(usize, usize) -> String,
        first_row: usize,
        t0: f64,
        serial: u64,
    ) {
        for (i, geo) in self.geos.clone().iter().enumerate() {
            let id = PaneId(i as u32);
            let mut glyphs = Vec::new();
            for row in first_row..geo.rows as usize {
                for (col, ch) in text(i, row).chars().enumerate().take(geo.cols as usize) {
                    if ch == ' ' {
                        continue;
                    }
                    let handle = self.r.fall_register(
                        id,
                        FallGlyph {
                            cell: GridCell {
                                ch,
                                ..GridCell::default()
                            },
                            zerowidth: Vec::new(),
                            line_id: 1000 * (i as u64 + 1) + row as u64,
                            col: col as u32,
                        },
                    );
                    glyphs.push(GlyphIn {
                        x: (geo.grid_x + col as f32 * geo.cell_w - geo.sheet.x0) / SCALE,
                        y: (geo.grid_y + row as f32 * geo.cell_h - geo.sheet.y0) / SCALE,
                        w: geo.cell_w / SCALE,
                        h: geo.cell_h / SCALE,
                        row: row as u32,
                        handle,
                    });
                }
            }
            fall.add_trigger_seeded(
                &Trigger {
                    pane: id.0,
                    serial,
                    t0,
                    rect: FRect {
                        w: geo.sheet.w() / SCALE,
                        h: geo.sheet.h() / SCALE,
                    },
                    rows: geo.rows,
                    glyphs: &glyphs,
                    params: Params::default(),
                },
                SEED ^ u64::from(id.0) ^ serial,
            );
        }
    }

    /// The fall layer at time `t` (`None`: no glyphs).
    fn set_fall_at(&mut self, fall: Option<&mut Fall>, t: f64) {
        let mut items = Vec::new();
        if let Some(fall) = fall {
            let mut frame = Frame::default();
            // Frames at 60 Hz up to `t` (a single jump would be cut to 0.1 s of catch-up); the
            // state at `t` does not depend on the frame times.
            let mut k = 1.0;
            while k / 60.0 < t {
                fall.advance(k / 60.0, &mut frame);
                k += 1.0;
            }
            fall.advance(t, &mut frame);
            for i in &frame.instances {
                let geo = &self.geos[i.pane as usize];
                items.push(FallItem {
                    pane: PaneId(i.pane),
                    x: geo.sheet.x0 + i.x * SCALE,
                    y: geo.sheet.y0 + i.y * SCALE,
                    rotation: i.rotation,
                    opacity: i.opacity,
                    glyph: i.handle,
                });
            }
        }
        self.r.set_fall(&items);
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

/// Pixels that differ by more than `tol` in any channel.
fn differing(a: &RgbaImage, b: &RgbaImage, tol: u8) -> usize {
    a.pixels()
        .zip(b.pixels())
        .filter(|(pa, pb)| (0..3).any(|k| pa[k].abs_diff(pb[k]) > tol))
        .count()
}

// ---- T-GOLD ----------------------------------------------------------------------------

/// The default scene after a clear at t = 0.8 s (fixed seed), the t = 0 frame, and a split.
#[test]
fn fall_render_mid_frame() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };

    // Mid-frame: the new prompt underneath, the letters in the air and on the floor.
    let mut s = Scene::new(&gpu, 1, 48, 12);
    s.set_screen(Screen::Prompt);
    let mut fall = s.trigger();
    s.set_fall_at(Some(&mut fall), 0.8);
    let mid = s.render();
    golden("fall_mid_frame", &mid);
    // The fall changed the frame, and pass A was not needed for it (the layer is pass B).
    let mut no_fall = Scene::new(&gpu, 1, 48, 12);
    no_fall.set_screen(Screen::Prompt);
    let bare = no_fall.render();
    assert!(
        differing(&mid, &bare, 8) > 2000,
        "glyphs in the air change the frame"
    );
    // Glyphs never leave the sheet: the desk margin (outside the sheet) is untouched.
    let sheet = s.geos[0].sheet;
    for (x, y, p) in mid.enumerate_pixels() {
        let (fx, fy) = (x as f32, y as f32);
        if fx < sheet.x0 - 1.0 || fx > sheet.x1 + 1.0 || fy < sheet.y0 - 1.0 || fy > sheet.y1 + 1.0
        {
            assert_eq!(p, bare.get_pixel(x, y), "({x}, {y}) outside the sheet");
        }
    }

    // t = 1.2 s: the pile has reached the lamp fixture in the bottom padding; the fixture is
    // drawn above the letters (they land behind it), so its dots and body are untouched.
    let mut s1 = Scene::new(&gpu, 1, 48, 12);
    s1.set_screen(Screen::Prompt);
    let bare1 = s1.render();
    let mut fall1 = s1.trigger();
    s1.set_fall_at(Some(&mut fall1), 1.2);
    let pile = s1.render();
    golden("fall_fixture_t1_2", &pile);
    let fy = s1.geos[0].fixture_y();
    let amber: Vec<(u32, u32)> = bare1
        .enumerate_pixels()
        .filter(|(_, y, p)| (*y as f32 - fy).abs() < 20.0 && p[0] > 200 && p[1] > 120 && p[2] < 110)
        .map(|(x, y, _)| (x, y))
        .collect();
    assert!(amber.len() > 20, "the fixture's dots are in the frame");
    for &(x, y) in &amber {
        let (a, b) = (bare1.get_pixel(x, y), pile.get_pixel(x, y));
        assert!(
            (0..3).all(|k| a[k].abs_diff(b[k]) <= 8),
            "fixture dot pixel ({x}, {y}) changed: {a:?} -> {b:?}"
        );
    }
    // The letters did reach the fixture's row.
    let fixture_row_changed = pile
        .enumerate_pixels()
        .filter(|(x, y, p)| (*y as f32 - fy).abs() < 20.0 && p.0 != bare1.get_pixel(*x, *y).0)
        .count();
    assert!(fixture_row_changed > 200, "{fixture_row_changed}");

    // t = 0 with a blank screen after the clear: the glyphs are exactly where the cells were.
    let mut s0 = Scene::new(&gpu, 1, 48, 12);
    s0.set_screen(Screen::Full);
    // The cursor vanishes with the clear (it is not a falling glyph): leave it out of the
    // frame before, so the comparison is glyph against glyph.
    s0.r.pane_mut(PaneId(0)).expect("pane").set_cursor(None);
    let before0 = s0.render();
    s0.set_screen(Screen::Blank);
    let mut fall0 = s0.trigger();
    s0.set_fall_at(Some(&mut fall0), 0.0);
    let t0 = s0.render();
    golden("fall_t0", &t0);
    let (share, diff) = compare(&t0, &before0);
    if share < MIN_MATCH {
        let out = repo().join("target/golden-diff");
        std::fs::create_dir_all(&out).expect("dir");
        t0.save(out.join("fall_t0.actual.png")).expect("save");
        diff.save(out.join("fall_t0_vs_before.png")).expect("save");
    }
    assert!(
        share >= MIN_MATCH,
        "t = 0 against the frame before the clear: only {:.3}% of pixels within +-{TOLERANCE}",
        share * 100.0
    );

    // Two panes: each pane's glyphs stay on its own sheet, none cross the divider.
    let mut s2 = Scene::new(&gpu, 2, 40, 10);
    s2.set_screen(Screen::Prompt);
    let bare2 = s2.render();
    let mut fall2 = s2.trigger();
    s2.set_fall_at(Some(&mut fall2), 0.8);
    let split = s2.render();
    golden("fall_split", &split);
    assert!(differing(&split, &bare2, 8) > 1500);
    let (a, b) = (s2.geos[0].sheet, s2.geos[1].sheet);
    for (x, y, p) in split.enumerate_pixels() {
        let fx = x as f32;
        let in_gap = fx > a.x1 + 1.0 && fx < b.x0 - 1.0;
        if in_gap {
            assert_eq!(p, bare2.get_pixel(x, y), "({x}, {y}) in the divider");
        }
    }
}

/// Night scheme (SPEC 2.2): the glyphs in the air stay inside the sheet, the bare paper under
/// them is lit by `L^2` as the sheet is, and the frame is pinned by a golden.
#[test]
fn fall_night_mid_frame() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let night = Look {
        scheme: Scheme::Night,
        ..Look::default()
    };
    let mut s = Scene::new_with(&gpu, 1, 48, 12, night);
    s.set_screen(Screen::Prompt);
    let mut fall = s.trigger();
    s.set_fall_at(Some(&mut fall), 0.8);
    let mid = s.render();
    golden("fall_night_mid_frame", &mid);
    let mut no_fall = Scene::new_with(&gpu, 1, 48, 12, night);
    no_fall.set_screen(Screen::Prompt);
    let bare = no_fall.render();
    assert!(
        differing(&mid, &bare, 8) > 2000,
        "night glyphs in the air change the frame"
    );
    let sheet = s.geos[0].sheet;
    for (x, y, p) in mid.enumerate_pixels() {
        let (fx, fy) = (x as f32, y as f32);
        if fx < sheet.x0 - 1.0 || fx > sheet.x1 + 1.0 || fy < sheet.y0 - 1.0 || fy > sheet.y1 + 1.0
        {
            assert_eq!(p, bare.get_pixel(x, y), "({x}, {y}) outside the sheet");
        }
    }
}

/// FR-VIS-10: a letter drawn by the fall layer in its own cell is the letter of the page, so
/// nothing jumps when the hunter's letters leave and come back.
#[test]
fn fall_letter_at_home_is_the_letter_of_the_page() {
    let Some(gpu) = gpu() else { return };
    for scheme in [Scheme::default(), Scheme::Night] {
        let look = Look {
            scheme,
            ..Look::default()
        };
        let mut s = Scene::new_with(&gpu, 1, 48, 12, look);
        s.set_screen(Screen::Full);
        let geo = s.geos[0];
        let id = PaneId(0);
        let cells: Vec<(usize, usize)> = (0..12).map(|k| (1 + k % 10, 5 + 3 * k)).collect();
        // Every other one is bold, italic and red.
        for &(row, col) in cells.iter().step_by(2) {
            let cell = &mut s.r.add_pane(id).row_mut(row).expect("row").cells[col];
            cell.fg = TermColor::Indexed(1);
            cell.flags |= flags::BOLD | flags::ITALIC;
        }
        let page = s.render();
        let mut items = Vec::new();
        for &(row, col) in &cells {
            let r = s.r.add_pane(id).row_mut(row).expect("row");
            let cell = std::mem::take(&mut r.cells[col]);
            if cell.ch == ' ' {
                continue;
            }
            let glyph = FallGlyph {
                cell,
                zerowidth: Vec::new(),
                line_id: r.line_id,
                col: col as u32,
            };
            items.push(FallItem {
                pane: id,
                x: geo.grid_x + (col as f32 + 0.5) * geo.cell_w,
                y: geo.grid_y + (row as f32 + 0.5) * geo.cell_h,
                rotation: 0.0,
                opacity: 1.0,
                glyph: s.r.fall_register(id, glyph),
            });
        }
        assert!(items.len() >= 6, "{} letters", items.len());
        let bare = s.render();
        assert!(differing(&bare, &page, 8) > 300, "their cells are blank");
        s.r.set_fall(&items);
        let home = s.render();
        let ink = differing(&bare, &page, 24);
        let [off, far] = [24, 40].map(|by| differing(&home, &page, by));
        eprintln!("{scheme:?}: of {ink} px of ink {off} are off by more than 24, {far} by 40");
        // The layer fits its alpha to the paper without its texture (`fs_fall`), so the soft
        // edges of a letter are a shade off, never a whole stroke.
        assert!(
            far == 0 && off * 10 < ink,
            "{scheme:?}: {off} and {far} of {ink} px"
        );
    }
}

// ---- reviewer captures -----------------------------------------------------------------

/// `INKTERM_FALL_CAPTURES=<dir>`: PNG frames of the default scene after `clear` at a series of
/// times (fixed seed) and a two-pane split at 0.8 s, named `NN_t<seconds>.png`. Not part of
/// the default run.
#[test]
fn fall_captures() {
    let Some(dir) = std::env::var_os("INKTERM_FALL_CAPTURES").map(PathBuf::from) else {
        eprintln!("skipped: INKTERM_FALL_CAPTURES is not set");
        return;
    };
    let Some(gpu) = gpu() else { return };
    std::fs::create_dir_all(&dir).expect("capture dir");
    let times = [0.0, 0.1, 0.2, 0.4, 0.6, 0.8, 1.0, 1.4, 1.8, 2.2, 2.6];
    let mut s = Scene::new(&gpu, 1, 80, 24);
    s.set_screen(Screen::Prompt);
    // t = 0 shows the glyphs where the cells were: a blank screen underneath.
    for (i, &t) in times.iter().enumerate() {
        s.set_screen(if i == 0 {
            Screen::Blank
        } else {
            Screen::Prompt
        });
        let mut fall = s.trigger();
        s.set_fall_at(Some(&mut fall), t);
        let img = s.render();
        img.save(dir.join(format!("{i:02}_t{t}.png")))
            .expect("save");
    }
    let mut s2 = Scene::new(&gpu, 2, 60, 20);
    s2.set_screen(Screen::Prompt);
    let mut fall = s2.trigger();
    s2.set_fall_at(Some(&mut fall), 0.8);
    let img = s2.render();
    img.save(dir.join(format!("{:02}_t0.8.png", times.len())))
        .expect("save");
}

/// `INKTERM_FALL_BENCH=1` (run in release): the CPU cost of the fall at the glyph cap on a
/// 200 x 60 grid at 2x: registering 4000 glyphs (the trigger frame), then per frame the
/// physics, the instance build and upload, and the pass B encode, against the same frames
/// without the fall. Not part of the default run.
#[test]
fn fall_frame_cost() {
    if std::env::var_os("INKTERM_FALL_BENCH").is_none() {
        eprintln!("skipped: INKTERM_FALL_BENCH is not set");
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu, 1, 200, 60);
    s.set_screen(Screen::Prompt);
    let line =
        |_: usize, r: usize| format!("{r:02} {}", "the quick brown fox 0123456789 ".repeat(7));
    let t = std::time::Instant::now();
    let mut fall = s.trigger_with(&line, 40);
    let register_ms = t.elapsed().as_secs_f64() * 1e3;
    let n = fall.glyph_count();
    let mut frame = Frame::default();
    let (mut phys, mut cpu_b, mut total) = (Vec::new(), Vec::new(), Vec::new());
    let light = s.light();
    let geo = s.geos[0];
    let frames = [PaneFrame {
        id: PaneId(0),
        geo,
        dim: 1.0,
    }];
    s.skins[0].update_map_with(&geo, &s.eff, &light);
    s.r.upload_pane_ink_map(PaneId(0), s.skins[0].map());
    let off = Offscreen::new(s.r.device(), s.size.0, s.size.1, FORMAT);
    let scene = SceneParams {
        eff: s.eff,
        light,
        flicker: 1.0,
        dim: 1.0,
        time: 0.0,
        dither: true,
        guide_dots: None,
        strikes: Strikes::default(),
    };
    s.r.force_pass_a();
    s.r.render_scene(&off.view, &scene, &frames, &Chrome::new());
    for k in 1..=150 {
        let now = f64::from(k) / 60.0;
        let t = std::time::Instant::now();
        fall.advance(now, &mut frame);
        phys.push(t.elapsed().as_secs_f64() * 1e3);
        let items: Vec<FallItem> = frame
            .instances
            .iter()
            .map(|i| FallItem {
                pane: PaneId(i.pane),
                x: geo.sheet.x0 + i.x * SCALE,
                y: geo.sheet.y0 + i.y * SCALE,
                rotation: i.rotation,
                opacity: i.opacity,
                glyph: i.handle,
            })
            .collect();
        let t = std::time::Instant::now();
        s.r.set_fall(&items);
        let timing = s.r.render_scene(&off.view, &scene, &frames, &Chrome::new());
        total.push(t.elapsed().as_secs_f64() * 1e3);
        cpu_b.push(timing.cpu_pass_b_us / 1e3);
        let _ = s.r.device().poll(wgpu::PollType::wait_indefinitely());
    }
    let mut base = Vec::new();
    s.r.set_fall(&[]);
    for _ in 0..60 {
        let t = std::time::Instant::now();
        s.r.render_scene(&off.view, &scene, &frames, &Chrome::new());
        base.push(t.elapsed().as_secs_f64() * 1e3);
        let _ = s.r.device().poll(wgpu::PollType::wait_indefinitely());
    }
    let med = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    eprintln!(
        "fall bench: {n} glyphs; register {register_ms:.2} ms (trigger frame); per frame median: physics {:.3} ms, render_scene CPU {:.3} ms (pass B part {:.3} ms) vs {:.3} ms without the fall",
        med(&mut phys),
        med(&mut total),
        med(&mut cpu_b),
        med(&mut base)
    );
}

/// FR-FX-8: a clear loop (`while :; do clear; ls -la; sleep 1; done`, 60 clears 1.1 s apart)
/// never grows the glyph templates: they are freed per trigger as it finishes or is evicted,
/// stay within three triggers' worth (`max_glyphs` x 3) and under 1 MB at the default cap, and
/// all go (with the instance buffer) when the last glyph is gone.
#[test]
fn fall_templates_are_freed_per_trigger() {
    let Some(gpu) = gpu() else { return };
    let mut s = Scene::new(&gpu, 1, 200, 60);
    s.set_screen(Screen::Prompt);
    let line =
        |_: usize, r: usize| format!("{r:02} {}", "the quick brown fox 0123456789 ".repeat(7));
    let cap = Params::default().max_glyphs;
    let geo = s.geos[0];
    let mut fall = Fall::new();
    let mut frame = Frame::default();
    let (mut max_n, mut max_bytes) = (0, 0);
    let mut now = 0.0;
    let mut serial = 0;
    let mut next = 0.0;
    while now < 60.0 * 1.1 + 3.0 {
        if now >= next && serial < 60 {
            s.add_triggers(&mut fall, &line, 40, now, serial);
            serial += 1;
            next += 1.1;
        }
        fall.advance(now, &mut frame);
        let items: Vec<FallItem> = frame
            .instances
            .iter()
            .map(|i| FallItem {
                pane: PaneId(i.pane),
                x: geo.sheet.x0 + i.x * SCALE,
                y: geo.sheet.y0 + i.y * SCALE,
                rotation: i.rotation,
                opacity: i.opacity,
                glyph: i.handle,
            })
            .collect();
        s.r.set_fall(&items);
        let (n, bytes) = s.r.fall_stats();
        assert_eq!(n, items.len(), "exactly the live glyphs are registered");
        max_n = max_n.max(n);
        max_bytes = max_bytes.max(bytes);
        now += 1.0 / 60.0;
    }
    eprintln!("templates: at most {max_n}, {max_bytes} bytes");
    assert!(max_n <= cap * 3, "{max_n} templates");
    assert!(max_bytes < 1 << 20, "{max_bytes} bytes");
    assert!(fall.is_idle());
    assert_eq!(
        s.r.fall_stats().0,
        0,
        "all freed when the last glyph is gone"
    );
    assert!(!s.r.fall_live());
}
