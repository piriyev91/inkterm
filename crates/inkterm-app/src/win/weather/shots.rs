//! Reviewer captures of the snow physics (`INKTERM_SNOW_CAPTURES=<dir>`, offscreen only;
//! nothing is written without the variable): the real [`Sky`] with Father Frost from the real
//! driver on it (the loop of the window glue, [`Stage`]) and the snow plow, drawn by the real
//! renderer the way the window draws them (the figure composited by pass B, the weather on the
//! chrome layer above it).
//!
//! Every moment is written as the whole frame, as a close-up of the bottom edge around the
//! subject (`_crop`) and as the surface there three times enlarged (`_zoom`), in the night
//! scheme under the lamp; `_daylight` is the same moment in daylight (where the weather shows
//! everywhere; Father Frost himself never appears in daylight in the product, so he is in
//! those frames only to show the snow around him). The moments:
//!
//! - `1_fresh_grains_half_grown`, `2_full_layer`: the layer with the landed flakes on it (full:
//!   every column at its own limit, 41.5 to 45.5 pt with the fresh top, D335, D336);
//!   `2_full_layer` also as `_paper` (the default paper scheme under the lamp) and as `_strip`
//!   (the bottom of the frame across its whole width, night and paper);
//! - `3_stands_no_snow`, `10_impact_no_snow`, `10_lies_no_snow`: his footing on the bare edge;
//! - `4_lies_in_his_dent_puff`, `5_walks_prints`, `8_flakes_resting_on_him`: on a full layer;
//! - `6_plow_mid_drive`, `7_plow_stopped_before_him`: the plow in a full layer;
//! - `9_rain_after_snow`: rain falling and splashing after the snow (the layer thaws);
//! - contact sheets of twelve frames: `sheet_landing_no_snow`, `sheet_landing_puff` (the
//!   frames around the impact) and `sheet_plow_meets_him` (the plow meets him, waits, follows
//!   him out and drives on).

use super::Sky;
use super::tests::Stage;
use crate::wanderer::Out;
use image::RgbaImage;
use inkterm_config::schema::Weather;
use inkterm_render::chrome::Metrics;
use inkterm_render::gpu::{Gpu, Offscreen, Renderer, Strikes};
use inkterm_render::grid::{CursorStyle, GridCell, GridCursor};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, Rect, TITLEBAR_PT};
use inkterm_render::model::look::{EffectiveLook, Look, Scheme, ThemeKind};
use inkterm_render::model::palette::ColorMode;
use inkterm_render::skin::{PaneFocus, Skin};
use inkterm_render::text::{TextSystem, bundled_family};
use inkterm_render::wanderer::sched::Action;
use inkterm_render::wanderer::{FALL, FPS, GROUND};
use inkterm_render::window::{Chrome, PaneFrame, PaneId, SceneParams};
use std::path::Path;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SCALE: f32 = 2.0;
/// Courier Prime at 15 pt, 2x.
const CELL: (u32, u32) = (18, 38);
const DT: f32 = 1.0 / 60.0;

/// One 80 x 24 pane filling its window, the prompt in the last row.
struct Scene {
    r: Renderer,
    geo: Geometry,
    skin: Skin,
    focus: PaneFocus,
    eff: EffectiveLook,
}

impl Scene {
    fn new(gpu: &Gpu, look: &Look) -> Self {
        let text = TextSystem::with_chain(&bundled_family(), None, 15.0, SCALE).expect("fonts");
        let mut r = Renderer::with_text(gpu, FORMAT, text);
        let eff = look.effective();
        r.set_look(&eff, ColorMode::Ink);
        let opts = LayoutOpts::default();
        let (w, h) = Geometry::window_for_grid_with(80, 24, SCALE, CELL.0, CELL.1, opts);
        let sheet = Rect {
            x0: 0.0,
            y0: 0.0,
            x1: w as f32,
            y1: h as f32,
        };
        let geo = Geometry::for_pane(w, h, sheet, SCALE, CELL.0, CELL.1, opts);
        r.add_pane(PaneId(0)).set_layout(&geo);
        let mut skin = Skin::new();
        skin.set_layout(&geo, &eff);
        skin.set_cursor(&geo, &eff, Some((17, geo.rows - 1)));
        skin.snap();
        let mut focus = PaneFocus::new();
        focus.set_focused(PaneId(0), None, &eff);
        let mut s = Self {
            r,
            geo,
            skin,
            focus,
            eff,
        };
        s.set_text(false);
        s
    }

    /// A shell session; `status` fills the whole last row with text (a full-screen program).
    fn set_text(&mut self, status: bool) {
        let (cols, rows) = (self.geo.cols as usize, self.geo.rows as usize);
        let content = self.r.pane_mut(PaneId(0)).expect("pane");
        for row in 0..rows {
            let text = match row {
                0 => "user@inkterm ~ % ls -l".to_owned(),
                1 => "-rw-r--r--  1 user  1204 README.md".to_owned(),
                2 => "drwxr-xr-x  5 user   160 src".to_owned(),
                r if r + 1 == rows && status => {
                    "-- INSERT --  notes.txt [+]  jumps quickly over the lazy dog, gyp  42,17  All"
                        .to_owned()
                }
                r if r + 1 == rows => "user@inkterm ~ % ".to_owned(),
                r if r % 3 == 0 => format!("row {r:02}: sphinx of black quartz, judge my vow"),
                _ => String::new(),
            };
            let out = content.row_mut(row).expect("row");
            out.reset(cols, 1000 + row as u64 + u64::from(status));
            for (c, ch) in text.chars().enumerate().take(cols) {
                out.cells[c] = GridCell {
                    ch,
                    ..GridCell::default()
                };
            }
        }
        content.set_cursor(Some(GridCursor {
            col: 17,
            row: self.geo.rows - 1,
            style: CursorStyle::IBeam,
            wide: false,
            focused: true,
        }));
    }

    /// Where the weather falls: the sheet below the title strip (window px).
    fn area(&self) -> Rect {
        Rect {
            y0: self.geo.sheet.y0 + TITLEBAR_PT * SCALE,
            ..self.geo.sheet
        }
    }

    /// The frame with the weather of `sky` on the chrome layer in the look's colour scheme.
    fn render(&mut self, sky: &Sky) -> RgbaImage {
        let mut ch = Chrome::new();
        let m = Metrics {
            scale: SCALE,
            cell_w: CELL.0 as f32,
            cell_h: CELL.1 as f32,
        };
        let area = self.area();
        sky.chrome(&mut ch, &m, &area, self.eff.scheme());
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
        let (w, h) = (self.geo.window_w, self.geo.window_h);
        let off = Offscreen::new(self.r.device(), w, h, FORMAT);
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
        self.r.render_scene(&off.view, &scene, &[frame], &ch);
        let bytes = off.read(self.r.device(), self.r.queue()).expect("readback");
        RgbaImage::from_raw(w, h, bytes).expect("image")
    }

    /// Writes the frame as `<name>.png`, the bottom edge around window px `focus` as
    /// `<name>_crop.png` and the surface there, three times enlarged, as `<name>_zoom.png`.
    fn shoot(&mut self, sky: &Sky, dir: &Path, name: &str, focus: f32) {
        let img = self.render(sky);
        img.save(dir.join(format!("{name}.png"))).expect("save");
        let cut = |w: u32, h: u32| {
            let (w, h) = (w.min(img.width()), h.min(img.height()));
            let x = (focus as u32).saturating_sub(w / 2).min(img.width() - w);
            image::imageops::crop_imm(&img, x, img.height() - h, w, h).to_image()
        };
        cut(900, 400)
            .save(dir.join(format!("{name}_crop.png")))
            .expect("save");
        let edge = cut(560, 300);
        let (w, h) = edge.dimensions();
        image::imageops::resize(&edge, 3 * w, 3 * h, image::imageops::FilterType::Nearest)
            .save(dir.join(format!("{name}_zoom.png")))
            .expect("save");
        eprintln!("{name} ({:?}): {}", self.eff.scheme(), sky.report());
    }

    /// The bottom `h` px of the frame across its whole width, as `<name>_strip.png`.
    fn strip(&mut self, sky: &Sky, dir: &Path, name: &str, h: u32) {
        let img = self.render(sky);
        let h = h.min(img.height());
        image::imageops::crop_imm(&img, 0, img.height() - h, img.width(), h)
            .to_image()
            .save(dir.join(format!("{name}_strip.png")))
            .expect("save");
    }

    /// The bottom `h` px of the frame, `w` px wide around window px `focus`: one tile of a
    /// contact sheet.
    fn tile(&mut self, sky: &Sky, focus: f32, w: u32, h: u32) -> RgbaImage {
        let img = self.render(sky);
        let (w, h) = (w.min(img.width()), h.min(img.height()));
        let x = (focus as u32).saturating_sub(w / 2).min(img.width() - w);
        image::imageops::crop_imm(&img, x, img.height() - h, w, h).to_image()
    }
}

/// Writes `tiles` as one image, `cols` to a row.
fn sheet(dir: &Path, name: &str, tiles: &[RgbaImage], cols: u32) {
    let (w, h) = tiles[0].dimensions();
    let rows = (tiles.len() as u32).div_ceil(cols);
    let mut all = RgbaImage::from_pixel(
        cols * (w + 4),
        rows * (h + 4),
        image::Rgba([255, 0, 255, 255]),
    );
    for (k, t) in tiles.iter().enumerate() {
        let (c, r) = (k as u32 % cols, k as u32 / cols);
        image::imageops::replace(&mut all, t, i64::from(c * (w + 4)), i64::from(r * (h + 4)));
    }
    all.save(dir.join(format!("{name}.png"))).expect("save");
    eprintln!(
        "{name}: {} tiles of {w} x {h} px, {cols} to a row",
        tiles.len()
    );
}

/// The scenes (night under the lamp first, then daylight), the sky and Father Frost on one
/// clock.
struct Play {
    scenes: Vec<Scene>,
    sky: Sky,
    st: Option<Stage>,
    weather: Weather,
    /// Seconds on the play's clock, and when his appearance started.
    t: f64,
    start: Option<f64>,
}

impl Play {
    /// Father Frost is due now, in the first scene's pane.
    fn call_him(&mut self) {
        let (area, sheet) = (self.scenes[0].area(), self.scenes[0].geo.sheet);
        self.st = Some(Stage::new(area, sheet, SCALE, self.t));
        self.start = None;
    }

    /// Seconds since his appearance started (negative before it).
    fn since(&self) -> f64 {
        self.start.map_or(-1.0, |s| self.t - s)
    }

    fn here(&self) -> bool {
        self.st.as_ref().is_some_and(|st| st.d.running())
    }

    /// One 60 fps step: the scheduler, his frame into every scene, the weather.
    fn step(&mut self) {
        let area = self.scenes[0].area();
        if let Some(st) = &mut self.st {
            if st.tick(&mut self.sky, self.t) == Action::Start {
                self.start = Some(self.t);
            }
            let scenes = &mut self.scenes;
            st.frame(&mut self.sky, self.t, |out| match out {
                Out::Draw {
                    pane,
                    origin,
                    size,
                    rgba,
                    dirty,
                } => {
                    for s in scenes.iter_mut() {
                        s.r.set_wanderer(PaneId(pane), origin, size, rgba, dirty);
                    }
                }
                Out::End => scenes.iter_mut().for_each(|s| s.r.wanderer_release()),
                Out::Idle | Out::Drawn(_) => {}
            });
        }
        self.sky.step(self.weather, &area, SCALE, DT);
        self.t += f64::from(DT);
    }

    /// Steps until `done`.
    fn until(&mut self, done: impl Fn(&Self) -> bool) {
        let mut steps = 0;
        while !done(self) {
            self.step();
            steps += 1;
            assert!(steps < 200_000, "never done");
        }
    }

    /// The middle of him (window px): his way span, or his landing place.
    fn him(&self) -> f32 {
        let right = self.scenes[0].geo.sheet.x1;
        self.sky.body.as_ref().map_or(right - 190.0 * SCALE, |b| {
            (b.way[0] + b.way[1]) as f32 * SCALE / 2.0
        })
    }

    fn shoot(&mut self, dir: &Path, name: &str, focus: f32) {
        self.scenes[0].shoot(&self.sky, dir, name, focus);
    }

    fn shoot_daylight(&mut self, dir: &Path, name: &str, focus: f32) {
        self.scenes[1].shoot(&self.sky, dir, &format!("{name}_daylight"), focus);
    }

    /// The same moment in the default look: the paper scheme under the lamp.
    fn shoot_paper(&mut self, dir: &Path, name: &str, focus: f32) {
        self.scenes[2].shoot(&self.sky, dir, &format!("{name}_paper"), focus);
    }

    /// The bottom of the frame across its whole width, at night and on paper.
    fn strips(&mut self, dir: &Path, name: &str) {
        self.scenes[0].strip(&self.sky, dir, name, 260);
        self.scenes[2].strip(&self.sky, dir, &format!("{name}_paper"), 260);
    }

    /// Twelve tiles around his landing place, one for each frame 26..=37 (the impact).
    fn landing_sheet(&mut self, dir: &Path, name: &str) {
        let focus = self.scenes[0].geo.sheet.x1 - 185.0 * SCALE;
        let mut tiles = Vec::new();
        for n in 26..38 {
            self.until(|p| p.since() >= (f64::from(n) + 0.5) / FPS);
            tiles.push(self.scenes[0].tile(&self.sky, focus, 420, 400));
        }
        sheet(dir, name, &tiles, 4);
    }
}

/// His whole appearance on the bare edge: the landing sheet, the impact, lying, standing.
fn on_the_bare_edge(p: &mut Play, dir: &Path) {
    p.weather = Weather::Clear;
    p.call_him();
    p.until(|p| p.since() >= 0.0);
    // Frames 26..=31 of the sheet; the impact frame (30) on its way.
    let focus = p.him();
    p.landing_sheet(dir, "sheet_landing_no_snow");
    p.call_him();
    p.until(|p| p.since() >= 30.5 / FPS);
    p.shoot(dir, "10_impact_no_snow", focus);
    p.until(|p| p.since() >= FALL + 2.0);
    p.shoot(dir, "10_lies_no_snow", focus);
    p.until(|p| p.since() >= FALL + 6.0);
    let him = p.him();
    p.shoot(dir, "3_stands_no_snow", him);
    p.until(|p| !p.here());
}

/// His appearance on the full layer while it snows: the puff, the flakes on him, his prints.
fn on_the_full_layer(p: &mut Play, dir: &Path) {
    p.weather = Weather::Snow;
    p.call_him();
    p.until(|p| p.since() >= 0.0);
    let focus = p.him();
    p.landing_sheet(dir, "sheet_landing_puff");
    p.shoot(dir, "4_lies_in_his_dent_puff", focus);
    p.shoot_daylight(dir, "4_lies_in_his_dent_puff", focus);
    p.until(|p| p.since() >= FALL + 2.0 && (p.sky.resting.len() >= 5 || p.since() >= FALL + 3.2));
    p.shoot(dir, "8_flakes_resting_on_him", focus);
    p.until(|p| p.since() >= FALL + 6.5);
    let him = p.him();
    p.shoot(dir, "8_flakes_resting_on_him_standing", him);
    p.until(|p| p.since() >= FALL + GROUND + 2.5);
    let him = p.him() - 60.0 * SCALE;
    p.shoot(dir, "5_walks_prints", him);
    p.shoot_daylight(dir, "5_walks_prints", him);
    p.until(|p| !p.here());
    let right = p.scenes[0].geo.sheet.x1 - 150.0 * SCALE;
    p.shoot(dir, "5_prints_after_he_left", right);
}

/// The plow meets him: sent half a second after he started, it stops before him, waits,
/// follows him out and drives on.
fn the_plow_meets_him(p: &mut Play, dir: &Path) {
    p.weather = Weather::Snow;
    p.call_him();
    p.until(|p| p.since() >= 0.5);
    assert!(p.sky.send_plow());
    let width = p.scenes[0].geo.sheet.x1;
    let mut tiles = Vec::new();
    let mut stopped = false;
    for at in [
        1.6, 3.0, 4.2, 5.2, 6.6, 8.2, 9.7, 10.6, 11.5, 12.4, 13.4, 14.4,
    ] {
        p.until(|p| p.since() >= at || (!p.here() && p.t >= p.start.unwrap_or(0.0) + at));
        tiles.push(p.scenes[0].tile(&p.sky, width / 2.0, width as u32, 400));
        if !stopped && p.sky.plow.is_some_and(|plow| plow.v == 0.0 && plow.t > 1.0) {
            stopped = true;
            let focus = p.him() - 110.0 * SCALE;
            p.shoot(dir, "7_plow_stopped_before_him", focus);
            p.shoot_daylight(dir, "7_plow_stopped_before_him", focus);
        }
    }
    assert!(stopped, "the plow waited for him");
    sheet(dir, "sheet_plow_meets_him", &tiles, 1);
    p.until(|p| !p.here() && p.sky.plow.is_none());
}

#[test]
fn snow_captures() {
    let Some(dir) = std::env::var_os("INKTERM_SNOW_CAPTURES").map(std::path::PathBuf::from) else {
        eprintln!("skipped: INKTERM_SNOW_CAPTURES is not set");
        return;
    };
    let gpu = match Gpu::new(Gpu::instance(), None) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("skipped: no Metal adapter ({e})");
            return;
        }
    };
    std::fs::create_dir_all(&dir).expect("capture dir");
    // The night scheme under the lamp (the wanderer's scene), and daylight.
    let night = Look {
        scheme: Scheme::Night,
        ..Look::default()
    };
    let daylight = Look {
        theme: ThemeKind::Daylight,
        ..Look::default()
    };
    let paper = Look::default();
    let mut p = Play {
        scenes: vec![
            Scene::new(&gpu, &night),
            Scene::new(&gpu, &daylight),
            Scene::new(&gpu, &paper),
        ],
        sky: Sky::new(0x5EED_2026),
        st: None,
        weather: Weather::Clear,
        t: 0.0,
        start: None,
    };
    assert_eq!(p.scenes[0].eff.scheme(), Scheme::Night);
    let packed = |p: &Play| p.sky.packed.iter().sum::<f32>() / p.sky.packed.len().max(1) as f32;
    // The packed caps of the columns on average (each its relief below the constant, D336).
    let cap = |p: &Play| {
        let n = p.sky.packed.len().max(1);
        (0..n).map(|i| p.sky.packed_max(i)).sum::<f32>() / n as f32
    };
    let right = p.scenes[0].geo.sheet.x1 - 230.0 * SCALE;

    on_the_bare_edge(&mut p, &dir);

    // It snows: the layer half grown, then full, with the landed flakes lying on it.
    p.weather = Weather::Snow;
    p.until(|p| packed(p) >= cap(p) / 2.0);
    p.shoot(&dir, "1_fresh_grains_half_grown", right);
    p.shoot_daylight(&dir, "1_fresh_grains_half_grown", right);
    p.until(|p| packed(p) >= cap(p) - 0.05);
    p.shoot(&dir, "2_full_layer", right);
    p.shoot_daylight(&dir, "2_full_layer", right);
    p.shoot_paper(&dir, "2_full_layer", right);
    p.strips(&dir, "2_full_layer");

    on_the_full_layer(&mut p, &dir);

    // The plow alone, two thirds of the way across with its beacon lit: its heap, the arc out
    // of its chute and the snow that has fallen on its roof.
    p.until(|p| p.sky.dents.iter().all(|d| *d < 1.0));
    assert!(p.sky.send_plow());
    let width = p.scenes[0].geo.sheet.x1 / SCALE;
    p.until(|p| {
        p.sky
            .plow
            .is_none_or(|plow| plow.x >= 0.66 * width && (plow.t * 2.0).fract() < 0.4)
    });
    let at = p.sky.plow.expect("the plow is still there").x * SCALE;
    p.shoot(&dir, "6_plow_mid_drive", at - 60.0);
    p.shoot_daylight(&dir, "6_plow_mid_drive", at - 60.0);
    p.until(|p| p.sky.plow.is_none());

    // The layer grows back; then the plow meets him.
    p.until(|p| packed(p) >= cap(p) - 0.05);
    the_plow_meets_him(&mut p, &dir);

    // Two presses on: clear, then rain, which falls and splashes while the layer thaws.
    p.weather = Weather::Clear;
    let t0 = p.t;
    p.until(|p| p.t >= t0 + 0.5);
    p.weather = Weather::Rain;
    p.until(|p| p.t >= t0 + 3.0);
    assert!(p.sky.drops.len() > 50, "{} drops", p.sky.drops.len());
    p.shoot(&dir, "9_rain_after_snow", right);
    p.shoot_daylight(&dir, "9_rain_after_snow", right);
}
