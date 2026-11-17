//! T-CONTRAST model-vs-render check (SPEC 3.11): rendered paper luminance at every cell centre
//! matches the CPU lamp model within 2%. Renders headless through Metal into a linear
//! `Rgba16Float` target (no sRGB encode, no dither), paper texture 0, flicker frozen.
//! Skips with a message when no Metal adapter is available.

use std::path::PathBuf;
use std::sync::Arc;

use inkterm_render::gpu::{FrameParams, Gpu, Offscreen, Renderer};
use inkterm_render::model::color::luminance;
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::ink::InkLuma;
use inkterm_render::model::lamp::{LampField, LampPose, LightState};
use inkterm_render::model::look::{BottomGates, LampModel, Look, ThemeKind};
use inkterm_render::model::palette::ColorMode;
use inkterm_render::scene::Screen;
use inkterm_render::text::FontFamily;

fn f16_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((h >> 10) & 0x1F);
    let frac = f32::from(h & 0x3FF);
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        31 => f32::NAN,
        e => sign * (1.0 + frac / 1024.0) * 2f32.powi(e - 15),
    }
}

#[allow(
    clippy::expect_used,
    reason = "test helper: a missing bundled font must fail the test"
)]
fn courier() -> FontFamily {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/courier-prime");
    let data = std::fs::read(dir.join("CourierPrime-Regular.ttf")).expect("bundled font");
    FontFamily {
        family: "Courier Prime".to_owned(),
        files: vec![Arc::new(data)],
    }
}

/// Cursor of the scene that also turns the bottom cone (half angle 44, tilt -16).
const TILTED_CURSOR: (f32, f32) = (30.0, 10.0);

#[allow(clippy::too_many_lines, reason = "one table of scenes and its checks")]
#[test]
fn rendered_paper_matches_model() {
    let Ok(gpu) = Gpu::new(Gpu::instance(), None) else {
        eprintln!("skipped: no Metal adapter");
        return;
    };
    let format = wgpu::TextureFormat::Rgba16Float;
    let scale = 2.0;
    let mut r = Renderer::new(&gpu, format, &courier(), 15.0, scale).expect("renderer");
    let m = r.cell_metrics();
    let (w, h) = Geometry::window_for_grid(100, 30, scale, m.cell_w, m.cell_h);
    let geo = Geometry::fit(w, h, scale, m.cell_w, m.cell_h);
    let mut worst: f32 = 0.0;
    // (theme, plain, cursor, soft, model, floor)
    let gates = BottomGates::Strict;
    for (theme, plain, cursor, soft, model, floor) in [
        (
            ThemeKind::Lamp,
            false,
            (50.0, 15.0),
            false,
            LampModel::Fan,
            gates,
        ),
        (
            ThemeKind::Lamp,
            false,
            (3.0, 28.0),
            false,
            LampModel::Fan,
            gates,
        ),
        (
            ThemeKind::Daylight,
            false,
            (50.0, 15.0),
            false,
            LampModel::Fan,
            gates,
        ),
        (
            ThemeKind::Lamp,
            true,
            (50.0, 15.0),
            false,
            LampModel::Fan,
            gates,
        ),
        (
            ThemeKind::Lamp,
            false,
            (50.0, 15.0),
            true,
            LampModel::Fan,
            gates,
        ),
        (
            ThemeKind::Lamp,
            false,
            (70.0, 8.0),
            true,
            LampModel::Fan,
            gates,
        ),
        // Bottom model (SPEC 3.3.2): floor and dim-paper tint included in the model.
        (
            ThemeKind::Lamp,
            false,
            (50.0, 15.0),
            true,
            LampModel::Bottom,
            gates,
        ),
        (
            ThemeKind::Lamp,
            false,
            (2.0, 0.0),
            true,
            LampModel::Bottom,
            gates,
        ),
        (
            ThemeKind::Lamp,
            false,
            (80.0, 29.0),
            true,
            LampModel::Bottom,
            BottomGates::Mock,
        ),
        (
            ThemeKind::Daylight,
            false,
            (50.0, 15.0),
            true,
            LampModel::Bottom,
            gates,
        ),
        // Narrow tilted cone; see `TILTED_CURSOR` below.
        (
            ThemeKind::Lamp,
            false,
            TILTED_CURSOR,
            true,
            LampModel::Bottom,
            BottomGates::Mock,
        ),
    ] {
        let mut look = Look {
            theme,
            plain,
            texture: 0.0,
            ..Look::default()
        };
        look.lamp.soft = soft;
        look.lamp.model = model;
        look.lamp.bottom.gates = floor;
        if cursor == TILTED_CURSOR {
            look.lamp.bottom.half_angle = 44.0;
            look.lamp.bottom.tilt = -16.0;
        }
        let eff = look.effective();
        let mut screen = Screen::new(geo.cols, geo.rows);
        screen.cursor.visible = false;
        r.set_content(&screen, &geo, &eff, ColorMode::Ink);
        let light = LightState::single(LampPose::for_cursor(&geo, &eff, cursor.0, cursor.1));
        let frame = FrameParams {
            geo,
            eff,
            light,
            flicker: 1.0,
            dim: 1.0,
            time: 0.0,
            dither: false,
            guide_dots: None,
            strikes: inkterm_render::gpu::Strikes::default(),
        };
        let off = Offscreen::new(r.device(), geo.window_w, geo.window_h, format);
        r.render(&off.view, &frame);
        let bytes = off.read(r.device(), r.queue()).expect("readback");
        let field = LampField::new(&geo, &eff);
        let luma = InkLuma::for_default_fg(&eff);
        for row in 0..geo.rows {
            for col in 0..geo.cols {
                let c = geo.cell_centre(col, row);
                let (px, py) = (c[0].floor(), c[1].floor());
                // Evaluate the model at the sampled pixel's centre.
                let model = luma.yp(field.light_v(&light, [px + 0.5, py + 0.5]));
                let i = ((py as u32 * geo.window_w + px as u32) * 8) as usize;
                let ch = |k: usize| {
                    f16_to_f32(u16::from_ne_bytes([bytes[i + 2 * k], bytes[i + 2 * k + 1]]))
                };
                let rendered = luminance([ch(0), ch(1), ch(2)]);
                let err = (rendered - model).abs() / model;
                worst = worst.max(err);
                assert!(
                    err <= 0.02,
                    "{theme:?} {model:?} plain={plain} soft={soft} cell ({col},{row}): model {model} rendered {rendered}"
                );
            }
        }
    }
    println!("worst relative paper error: {:.4}%", worst * 100.0);
}

/// Regression: on the pixel row through the lamp origin (`w.y == 0` at pixel centres, 1x
/// scale) the shader once took a negative fan angle and lit the whole row. Every pixel of
/// that row must match the model within 2%.
#[test]
fn lamp_origin_row_matches_model() {
    let Ok(gpu) = Gpu::new(Gpu::instance(), None) else {
        eprintln!("skipped: no Metal adapter");
        return;
    };
    let format = wgpu::TextureFormat::Rgba16Float;
    let scale = 1.0;
    let mut r = Renderer::new(&gpu, format, &courier(), 15.0, scale).expect("renderer");
    let m = r.cell_metrics();
    let (w, h) = Geometry::window_for_grid(100, 30, scale, m.cell_w, m.cell_h);
    let geo = Geometry::fit(w, h, scale, m.cell_w, m.cell_h);
    let mut look = Look {
        texture: 0.0,
        ..Look::default()
    };
    // The regression is about the fan model's own origin row.
    look.lamp.model = LampModel::Fan;
    let eff = look.effective();
    let mut screen = Screen::new(geo.cols, geo.rows);
    screen.cursor.visible = false;
    r.set_content(&screen, &geo, &eff, ColorMode::Ink);
    let pose = LampPose::for_cursor(&geo, &eff, 50.0, 10.0);
    assert!(
        (pose.origin[1].fract() - 0.5).abs() < 1e-4,
        "origin on a pixel centre"
    );
    let light = LightState::single(pose);
    let frame = FrameParams {
        geo,
        eff,
        light,
        flicker: 1.0,
        dim: 1.0,
        time: 0.0,
        dither: false,
        guide_dots: None,
        strikes: inkterm_render::gpu::Strikes::default(),
    };
    let off = Offscreen::new(r.device(), geo.window_w, geo.window_h, format);
    r.render(&off.view, &frame);
    let bytes = off.read(r.device(), r.queue()).expect("readback");
    let field = LampField::new(&geo, &eff);
    let luma = InkLuma::for_default_fg(&eff);
    let py = pose.origin[1].floor();
    let mut x = geo.sheet.x0 + 4.0;
    while x < geo.sheet.x1 - 4.0 {
        let model = luma.yp(field.light_v(&light, [x + 0.5, py + 0.5]));
        let i = ((py as u32 * geo.window_w + x as u32) * 8) as usize;
        let ch =
            |k: usize| f16_to_f32(u16::from_ne_bytes([bytes[i + 2 * k], bytes[i + 2 * k + 1]]));
        let rendered = luminance([ch(0), ch(1), ch(2)]);
        assert!(
            (rendered - model).abs() / model <= 0.02,
            "x {x}: model {model} rendered {rendered}"
        );
        x += 7.0;
    }
}
