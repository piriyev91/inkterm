//! Render APIs behind config keys (SPEC 7): `colors.background` / `paper.color`,
//! `colors.cursor`, `colors.selection`, `font.line_height`, `font.letter_spacing` and
//! `font.ligatures`. Headless; the pixel tests skip when no Metal adapter is available.

#![allow(
    clippy::float_cmp,
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test harness: setup failures must fail the test"
)]

use crate::common;

use std::sync::Arc;

use image::RgbaImage;
use inkterm_render::chrome::{contrast_shift, luma};
use inkterm_render::content::{SELECTION_CONTRAST, SELECTION_MIX};
use inkterm_render::gpu::{Gpu, Offscreen, Renderer};
use inkterm_render::grid::{CursorStyle, GridCell, GridCursor};
use inkterm_render::model::color::hex;
use inkterm_render::model::geometry::{Geometry, LayoutOpts};
use inkterm_render::model::look::Look;
use inkterm_render::model::palette::ColorMode;
use inkterm_render::skin::Skin;
use inkterm_render::text::{FontFamily, TextSystem, bundled_family};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn gpu() -> Option<Gpu> {
    match Gpu::new(Gpu::instance(), None) {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped: no Metal adapter ({e})");
            None
        }
    }
}

fn plain() -> Look {
    Look {
        plain: true,
        ..Look::default()
    }
}

/// Renders a 20 x 4 cell window of the primary pane after `setup`; returns the image and
/// the geometry. Plain mode: neutral light, no vignette or texture, so a pixel is the
/// colour the model says.
fn render(
    gpu: &Gpu,
    look: Look,
    setup: impl FnOnce(&mut Renderer),
    fonts: Option<(&FontFamily, f32, f32)>,
) -> (RgbaImage, Geometry) {
    let (family, lh, ls) = fonts.map_or((bundled_family(), 1.25, 0.0), |(f, lh, ls)| {
        (f.clone(), lh, ls)
    });
    let mut text = TextSystem::with_chain(&family, None, 15.0, 1.0).expect("fonts");
    text.set_spacing(lh, ls).expect("spacing");
    let mut r = Renderer::with_text(gpu, FORMAT, text);
    let eff = look.effective();
    r.set_look(&eff, ColorMode::Ink);
    let m = r.cell_metrics();
    let opts = LayoutOpts {
        fixture: eff.bottom,
        ..LayoutOpts::default()
    };
    let (w, h) = Geometry::window_for_grid_with(20, 4, 1.0, m.cell_w, m.cell_h, opts);
    let geo = Geometry::fit_with(w, h, 1.0, m.cell_w, m.cell_h, opts);
    r.set_layout(&geo);
    for row in 0..geo.rows as usize {
        r.row_mut(row)
            .expect("row")
            .reset(geo.cols as usize, row as u64);
    }
    setup(&mut r);
    let mut skin = Skin::new();
    skin.set_layout(&geo, &eff);
    skin.set_cursor(&geo, &eff, Some((0, 0)));
    skin.snap();
    skin.update_map(&geo, &eff);
    r.upload_ink_map(skin.map());
    let frame = skin.frame(&geo, &eff, false, None);
    let off = Offscreen::new(r.device(), geo.window_w, geo.window_h, FORMAT);
    r.force_pass_a();
    r.render(&off.view, &frame);
    let bytes = off.read(r.device(), r.queue()).expect("readback");
    (
        RgbaImage::from_raw(geo.window_w, geo.window_h, bytes).expect("image"),
        geo,
    )
}

fn srgb_byte(lin: f32) -> f32 {
    let c = lin.clamp(0.0, 1.0);
    let v = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    v * 255.0
}

fn close(p: image::Rgba<u8>, want: [f32; 3], tol: f32) -> bool {
    (0..3).all(|k| (f32::from(p[k]) - want[k]).abs() <= tol)
}

fn cell_px(geo: &Geometry, col: u32, row: u32) -> (u32, u32) {
    let c = geo.cell_centre(col, row);
    (c[0] as u32, c[1] as u32)
}

// ---- colors.background / paper.color ---------------------------------------------------

#[test]
fn paper_colour_replaces_the_theme_paper() {
    let base = Look::default().effective();
    assert_eq!(base.theme.paper, hex(0xEA_DB_D0));
    // A light colour: a dark one is drawn as the night scheme (`dark_paper_colour_draws_as_night`).
    let look = Look {
        paper_colour: Some(0xD8_D0_C0),
        ..Look::default()
    };
    let eff = look.effective();
    assert_eq!(eff.theme.paper, hex(0xD8_D0_C0));
    // The desk, the lamp and everything else stay.
    assert_eq!(eff.theme.desk, base.theme.desk);
    assert_eq!(eff.light_colour, base.light_colour);
    // Daylight too; the alpha byte is ignored.
    let day = Look {
        theme: inkterm_render::model::look::ThemeKind::Daylight,
        paper_colour: Some(0xFF_10_20_30),
        ..Look::default()
    }
    .effective();
    assert_eq!(day.theme.paper, hex(0x10_20_30));
}

#[test]
fn paper_colour_is_the_rendered_sheet() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let look = Look {
        paper_colour: Some(0x20_30_40),
        ..plain()
    };
    let (img, geo) = render(&gpu, look, |_| {}, None);
    let (x, y) = cell_px(&geo, 10, 2);
    assert!(
        close(*img.get_pixel(x, y), [32.0, 48.0, 64.0], 2.0),
        "{:?}",
        img.get_pixel(x, y)
    );
    let (img, geo) = render(&gpu, plain(), |_| {}, None);
    let (x, y) = cell_px(&geo, 10, 2);
    assert!(
        close(*img.get_pixel(x, y), [234.0, 219.0, 208.0], 2.0),
        "{:?}",
        img.get_pixel(x, y)
    );
}

// ---- colors.cursor ---------------------------------------------------------------------

#[test]
fn cursor_colour_recolours_the_cursor() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let block = |r: &mut Renderer| {
        r.set_cursor(Some(GridCursor {
            col: 4,
            row: 1,
            style: CursorStyle::Block,
            wide: false,
            focused: true,
        }));
    };
    let (img, geo) = render(&gpu, plain(), block, None);
    let (x, y) = cell_px(&geo, 4, 1);
    let ink = img.get_pixel(x, y);
    assert!(ink[0] < 40 && ink[1] < 40, "ink block {ink:?}");
    let (img, geo) = render(
        &gpu,
        plain(),
        |r| {
            r.set_cursor_colour(Some(0xCC_33_22));
            block(r);
        },
        None,
    );
    let (x, y) = cell_px(&geo, 4, 1);
    assert!(
        close(*img.get_pixel(x, y), [204.0, 51.0, 34.0], 2.0),
        "{:?}",
        img.get_pixel(x, y)
    );
    // Back to ink with `None`.
    let (img, geo) = render(
        &gpu,
        plain(),
        |r| {
            r.set_cursor_colour(Some(0xCC_33_22));
            r.set_cursor_colour(None);
            block(r);
        },
        None,
    );
    let (x, y) = cell_px(&geo, 4, 1);
    assert!(img.get_pixel(x, y)[0] < 40);
}

// ---- colors.selection ------------------------------------------------------------------

#[test]
fn selection_colour_is_the_highlighter() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let paper = hex(0xEA_DB_D0);
    let want = |sel: u32| {
        // The highlighter mixes 38% of its colour over the paper (SPEC 3.9), in linear light,
        // then keeps 1.5:1 against the paper with its hue (D338).
        let s = hex(sel);
        let mixed =
            [0, 1, 2].map(|k| paper[k] * (1.0 - SELECTION_MIX) + paper[k] * s[k] * SELECTION_MIX);
        contrast_shift(mixed, 1.0, luma(paper), SELECTION_CONTRAST).map(srgb_byte)
    };
    let sel = |colour: Option<u32>| {
        move |r: &mut Renderer| {
            r.set_selection_colour(colour);
            r.set_selection(&[(2, 3, 8)]);
        }
    };
    let (img, geo) = render(&gpu, plain(), sel(None), None);
    let (x, y) = cell_px(&geo, 5, 2);
    assert!(
        close(*img.get_pixel(x, y), want(0xE8_B4_5A), 3.0),
        "{:?} vs {:?}",
        img.get_pixel(x, y),
        want(0xE8_B4_5A)
    );
    let (img, geo) = render(&gpu, plain(), sel(Some(0x33_66_CC)), None);
    let (x, y) = cell_px(&geo, 5, 2);
    assert!(
        close(*img.get_pixel(x, y), want(0x33_66_CC), 3.0),
        "{:?} vs {:?}",
        img.get_pixel(x, y),
        want(0x33_66_CC)
    );
    // Outside the span the paper is untouched.
    let (x, y) = cell_px(&geo, 12, 2);
    assert!(close(*img.get_pixel(x, y), [234.0, 219.0, 208.0], 2.0));
}

// ---- font.line_height / font.letter_spacing --------------------------------------------

#[test]
fn spacing_changes_the_cell_metrics() {
    let mut t = TextSystem::with_chain(&bundled_family(), None, 15.0, 2.0).expect("fonts");
    let m0 = t.metrics();
    assert_eq!((m0.cell_w, m0.cell_h), (18, 38));
    // 1.5 x 15 pt x 2 = 45 px lines; 3 pt x 2 = 6 px added to every cell.
    t.set_spacing(1.5, 3.0).expect("spacing");
    let m1 = t.metrics();
    assert_eq!((m1.cell_w, m1.cell_h), (24, 45));
    assert!(
        m1.baseline > m0.baseline,
        "glyphs stay centred in the taller line"
    );
    // Negative spacing narrows; both are clamped to the SPEC 7 ranges.
    t.set_spacing(0.1, -50.0).expect("spacing");
    let m2 = t.metrics();
    assert_eq!(m2.cell_h, (15.0f32 * 0.8 * 2.0).round() as u32);
    assert_eq!(m2.cell_w, 18 - 4);
    t.set_spacing(99.0, 99.0).expect("spacing");
    assert_eq!(t.spacing(), (3.0, 10.0));
    // Back to the defaults.
    t.set_spacing(1.25, 0.0).expect("spacing");
    assert_eq!((t.metrics().cell_w, t.metrics().cell_h), (18, 38));
}

#[test]
fn renderer_applies_the_spacing_and_still_draws_glyphs() {
    let Some(gpu) = gpu() else { return };
    let (_, geo) = render(&gpu, plain(), |_| {}, None);
    let (img, geo2) = render(
        &gpu,
        plain(),
        |r| {
            r.row_mut(1).expect("row").cells[2] = GridCell {
                ch: 'M',
                ..GridCell::default()
            };
        },
        Some((&bundled_family(), 1.8, 4.0)),
    );
    assert!(geo2.cell_h > geo.cell_h && geo2.cell_w > geo.cell_w);
    assert!(geo2.cols < 20 + 1);
    // The 'M' is inked inside its (wider, taller) cell and the cell next to it is not.
    let x0 = geo2.grid_x as u32 + 2 * geo2.cell_w as u32;
    let y0 = geo2.grid_y as u32 + geo2.cell_h as u32;
    let dark = |x: u32| {
        (y0..y0 + geo2.cell_h as u32)
            .flat_map(|y| (x..x + geo2.cell_w as u32).map(move |x| (x, y)))
            .filter(|&(x, y)| img.get_pixel(x, y)[0] < 120)
            .count()
    };
    assert!(dark(x0) > 20, "M drawn: {}", dark(x0));
    assert_eq!(dark(x0 + geo2.cell_w as u32), 0);
    // Renderer::set_cell_spacing changes the metrics the app lays out with.
    let text = TextSystem::with_chain(&bundled_family(), None, 15.0, 1.0).expect("fonts");
    let mut r = Renderer::with_text(&gpu, FORMAT, text);
    let before = r.cell_metrics();
    r.set_cell_spacing(1.6, 2.0).expect("spacing");
    let after = r.cell_metrics();
    assert!(after.cell_h > before.cell_h && after.cell_w == before.cell_w + 2);
}

// ---- font.ligatures --------------------------------------------------------------------

fn monaspace() -> FontFamily {
    let bytes: &[u8] =
        include_bytes!("../../../../assets/fonts/monaspace-xenon/MonaspaceXenon-Regular.otf");
    FontFamily {
        family: "Monaspace Xenon".to_owned(),
        files: vec![Arc::new(bytes.to_vec())],
    }
}

/// Ligatures are off by default (cells are shaped one by one: the font's contextual
/// alternates never see their neighbours); on, a run of symbol cells is shaped as one string
/// and the cells draw what the font substitutes.
#[test]
fn ligatures_shape_across_cells_only_when_on() {
    let mut t = TextSystem::with_chain(&monaspace(), None, 15.0, 2.0).expect("fonts");
    assert_eq!(t.family(), "Monaspace Xenon");
    assert!(!t.ligatures(), "off by default (SPEC 3.7)");
    let run = ['!', '='];
    assert!(
        t.shape_run(&run, false, false).is_none(),
        "off: no run shaping"
    );
    assert!(t.set_ligatures(true));
    assert!(!t.set_ligatures(true), "no change the second time");
    let cells = t.shape_run(&run, false, false);
    let cells = cells.expect("Monaspace substitutes `!=`");
    assert_eq!(cells.len(), 2);
    // The arrow is drawn: at least one cell carries glyphs, and they differ from the glyphs
    // of `-` and `>` alone.
    let alone: Vec<Vec<u16>> = run
        .iter()
        .map(|c| {
            t.shape_cell(*c, &[], false, false, false)
                .iter()
                .map(|g| g.glyph_id)
                .collect()
        })
        .collect();
    let in_run: Vec<Vec<u16>> = cells
        .iter()
        .map(|c| c.iter().map(|g| g.glyph_id).collect())
        .collect();
    assert_ne!(alone, in_run);
    // Letters are never shaped as runs; a single symbol is not a run.
    assert!(t.shape_run(&['a', 'b'], false, false).is_none());
    assert!(t.shape_run(&['-'], false, false).is_none());
    // Per-cell shaping is unchanged by the setting.
    assert_eq!(
        t.shape_cell('!', &[], false, false, false)
            .iter()
            .map(|g| g.glyph_id)
            .collect::<Vec<_>>(),
        alone[0]
    );
}

#[test]
fn ligatures_change_the_rendered_cells() {
    let Some(gpu) = gpu() else { return };
    let put = |r: &mut Renderer| {
        for (i, ch) in "a != b ... c".chars().enumerate() {
            r.row_mut(1).expect("row").cells[i] = GridCell {
                ch,
                ..GridCell::default()
            };
        }
    };
    let fam = monaspace();
    let (off, _) = render(&gpu, plain(), put, Some((&fam, 1.25, 0.0)));
    let (on, _) = render(
        &gpu,
        plain(),
        |r| {
            r.set_ligatures(true);
            put(r);
        },
        Some((&fam, 1.25, 0.0)),
    );
    assert_ne!(
        off.as_raw(),
        on.as_raw(),
        "`!=` and `...` draw as ligatures"
    );
}

// ---- inline IME composition ------------------------------------------------------------

/// The preedit run draws underlined text at a cell: ASCII takes one cell, a wide character
/// two; the ink under it is knocked out; clearing it restores the pane.
#[test]
fn preedit_is_drawn_underlined_at_its_cell() {
    use inkterm_render::content::Preedit;
    let Some(gpu) = gpu() else { return };
    let under = |r: &mut Renderer| {
        // Existing text under the composition.
        for (i, ch) in "XXXXXXXX".chars().enumerate() {
            r.row_mut(1).expect("row").cells[i] = GridCell {
                ch,
                ..GridCell::default()
            };
        }
    };
    let (base, geo) = render(&gpu, plain(), under, None);
    let (img, _) = render(
        &gpu,
        plain(),
        |r| {
            under(r);
            r.pane_mut(inkterm_render::window::PaneId::PRIMARY)
                .expect("pane")
                .set_preedit(Some(Preedit {
                    row: 1,
                    col: 2,
                    text: "a\u{4e2d}b".to_owned(),
                    selected: Some((1, 2)),
                }));
        },
        None,
    );
    assert_ne!(base.as_raw(), img.as_raw());
    let y0 = geo.grid_y as u32 + geo.cell_h as u32;
    let cell_x = |c: u32| geo.grid_x as u32 + c * geo.cell_w as u32;
    // Columns 2..6 hold "a", the wide character (2 cells), "b": the X under them is gone
    // in the cells the glyphs do not cover, and the underline sits near the cell bottom.
    let rows = |x: u32, w: u32| -> Vec<u32> {
        (y0..y0 + geo.cell_h as u32)
            .map(|y| {
                (x..x + w)
                    .filter(|&xx| img.get_pixel(xx, y)[1] < 150)
                    .count() as u32
            })
            .collect()
    };
    let wide = rows(cell_x(3), 2 * geo.cell_w as u32);
    assert!(wide.iter().sum::<u32>() > 30, "the wide glyph is drawn");
    let underline_rows = wide.iter().filter(|&&n| n >= geo.cell_w as u32).count();
    assert!(
        underline_rows >= 1,
        "underline across both cells of the wide character"
    );
    // Cells after the composition are untouched.
    for dx in 0..geo.cell_w as u32 {
        assert_eq!(
            img.get_pixel(cell_x(6) + dx, y0 + 5),
            base.get_pixel(cell_x(6) + dx, y0 + 5)
        );
    }
}

/// The renderer's paper per scheme (SPEC 1.2, D298, D302, D313): the paper scheme keeps
/// `#EADBD0`, the night scheme uses the night albedo, lamp off the night colour itself,
/// daylight ignores the scheme, and each colour key reaches only its own scheme.
#[test]
fn renderer_paper_per_scheme() {
    use inkterm_render::model::color::{luminance, mul};
    use inkterm_render::model::look::{NIGHT_PAPER, Scheme, ThemeKind, night_albedo};

    let paper_scheme = Look::default().effective();
    assert_eq!(paper_scheme.theme.paper, hex(0xEA_DB_D0));
    assert!(!paper_scheme.night);

    let night = Look {
        scheme: Scheme::Night,
        ..Look::default()
    }
    .effective();
    assert!(night.night);
    assert_eq!(
        night.theme.paper,
        night_albedo(hex(NIGHT_PAPER), night.light_colour)
    );
    let lit = luminance(mul(night.theme.paper, night.light_colour));
    assert!((lit - luminance(hex(NIGHT_PAPER))).abs() / lit < 0.01);

    let lamp_off = Look {
        scheme: Scheme::Night,
        plain: true,
        ..Look::default()
    }
    .effective();
    assert_eq!(lamp_off.theme.paper, hex(NIGHT_PAPER));

    let day = Look {
        theme: ThemeKind::Daylight,
        ..Look::default()
    };
    assert_eq!(
        Look {
            scheme: Scheme::Night,
            ..day
        }
        .effective(),
        day.effective(),
        "daylight ignores the scheme"
    );

    // `paper.color` reaches the paper scheme only; `paper.night_color` the night scheme only.
    let paper_key = Look {
        paper_colour: Some(0xD8_D0_C0),
        ..Look::default()
    }
    .effective();
    assert_eq!(paper_key.theme.paper, hex(0xD8_D0_C0));
    let night_key = Look {
        scheme: Scheme::Night,
        night_paper: Some(0x20_30_40),
        ..Look::default()
    }
    .effective();
    assert_eq!(
        night_key.theme.paper,
        night_albedo(hex(0x20_30_40), night_key.light_colour)
    );
    let cross = Look {
        scheme: Scheme::Night,
        paper_colour: Some(0x20_30_40),
        ..Look::default()
    }
    .effective();
    assert_eq!(
        cross.theme.paper, night.theme.paper,
        "paper.color stays out of night"
    );
}

// ---- ink.lit_clean ---------------------------------------------------------------------

/// Mean absolute difference of two images over one cell.
fn cell_diff(a: &RgbaImage, b: &RgbaImage, geo: &Geometry, col: u32, row: u32) -> f32 {
    let c = geo.cell_centre(col, row);
    let (hw, hh) = (geo.cell_w * 0.5, geo.cell_h * 0.5);
    let (x0, y0) = ((c[0] - hw).max(0.0) as u32, (c[1] - hh).max(0.0) as u32);
    let (x1, y1) = (
        ((c[0] + hw) as u32).min(a.width()),
        ((c[1] + hh) as u32).min(a.height()),
    );
    let (mut sum, mut n) = (0.0f32, 0u32);
    for y in y0..y1 {
        for x in x0..x1 {
            let (p, q) = (a.get_pixel(x, y), b.get_pixel(x, y));
            for k in 0..3 {
                sum += (f32::from(p[k]) - f32::from(q[k])).abs();
            }
            n += 3;
        }
    }
    sum / n.max(1) as f32
}

#[test]
fn lit_clean_draws_the_lit_glyphs_clean_and_keeps_the_shadow_perturbed() {
    use inkterm_render::model::look::InkStyle;
    let Some(gpu) = gpu() else { return };
    let fill = |r: &mut Renderer| {
        for row in 0..4 {
            for col in 0..20 {
                r.row_mut(row).expect("row").cells[col] = GridCell {
                    ch: 'H',
                    ..GridCell::default()
                };
            }
        }
    };
    let lamp = |style, lit_clean| Look {
        style,
        lit_clean,
        ..Look::default()
    };
    let (mixed, geo) = render(&gpu, lamp(InkStyle::Worn, true), fill, None);
    let (worn, _) = render(&gpu, lamp(InkStyle::Worn, false), fill, None);
    let (clean, _) = render(&gpu, lamp(InkStyle::Clean, false), fill, None);
    let (mut lit, mut shadow) = (0, 0);
    for row in 0..geo.rows {
        for col in 0..geo.cols {
            let to_clean = cell_diff(&mixed, &clean, &geo, col, row);
            let to_worn = cell_diff(&mixed, &worn, &geo, col, row);
            if to_clean < 0.5 && to_worn > 0.5 {
                lit += 1;
            }
            if to_worn < 0.5 && to_clean > 0.5 {
                shadow += 1;
            }
        }
    }
    assert!(
        lit > 0,
        "no glyph in the light is drawn clean (shadow {shadow})"
    );
    assert!(
        shadow > 0,
        "no glyph in the shadow keeps the style (lit {lit})"
    );
}
