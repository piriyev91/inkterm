//! T-GOLD (SPEC 10): golden images of the skin rendered headless through Metal (pass A + pass
//! B, `Rgba8Unorm`, sRGB encode and dither as on screen) with shader time, flicker and every
//! animation frozen. The look state comes from [`Skin`], the same code the application uses.
//!
//! Tolerance: per-channel delta <= 2 on at least 99.9% of the pixels. Goldens live in
//! `tests/golden/*.png`; regenerate after an intended change with
//! `INKTERM_UPDATE_GOLDEN=1 cargo test -p inkterm-render --test t_gold` and review the
//! images. On a mismatch the rendered image and a difference map are written to
//! `target/golden-diff/`. Skips with a message when no Metal adapter is available.
//!
//! Determinism: the grid font is the bundled Courier Prime (compiled in); fixed grid sizes
//! and scales. Only the wide/emoji scene depends on macOS system fonts (`PingFang` for CJK,
//! Apple Color Emoji), see docs/TESTING.md.

#![allow(
    clippy::float_cmp,
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test harness: setup failures must fail the test"
)]

use crate::common;

use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use inkterm_render::gpu::{Gpu, Offscreen, Renderer};
use inkterm_render::grid::{CursorStyle, GridCell, GridCursor, GridRow, flags};
use inkterm_render::images::RenderImage;
use inkterm_render::model::geometry::{Geometry, LayoutOpts};
use inkterm_render::model::look::{
    BottomGates, InkStyle, LampModel, Look, Preset, Scheme, ThemeKind,
};
use inkterm_render::model::palette::{ColorMode, TermColor};
use inkterm_render::skin::{LampTarget, Skin};
use inkterm_render::text::{TextSystem, bundled_family};
use inkterm_render::window::{GutterMark, PaneId};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const COLS: u32 = 48;
const ROWS: u32 = 12;
/// Share of pixels that must be within the per-channel tolerance.
const MIN_MATCH: f64 = 0.999;
const TOLERANCE: u8 = 2;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Text with attributes written into a row.
fn put(row: &mut GridRow, col: usize, text: &str, fg: TermColor, bg: TermColor, f: u16) {
    let mut c = col;
    for ch in text.chars() {
        let wide = matches!(ch as u32, 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFF00..=0xFF60 | 0x1F300..=0x1FAFF);
        if c >= row.cells.len() {
            break;
        }
        row.cells[c] = GridCell {
            ch,
            fg,
            bg,
            flags: f | if wide { flags::WIDE } else { 0 },
            ..GridCell::default()
        };
        c += 1;
        if wide && c < row.cells.len() {
            row.cells[c] = GridCell {
                ch: ' ',
                fg,
                bg,
                flags: flags::SPACER,
                ..GridCell::default()
            };
            c += 1;
        }
    }
}

type Fill = fn(&mut [GridRow]);

const D: TermColor = TermColor::Default;

/// A shell session with every SGR attribute; the prompt ends at row 8.
fn shell(rows: &mut [GridRow]) {
    let i = TermColor::Indexed;
    put(&mut rows[0], 0, "user@inkterm ~ % ls -l", D, D, 0);
    put(
        &mut rows[1],
        0,
        "-rw-r--r--  1 user  1204 Nov 16 README.md",
        D,
        D,
        0,
    );
    put(&mut rows[2], 0, "drwxr-xr-x  5 user   160 Nov 16 ", D, D, 0);
    put(&mut rows[2], 32, "src", i(4), D, flags::BOLD);
    put(&mut rows[3], 0, "bold", D, D, flags::BOLD);
    put(&mut rows[3], 5, "faint", D, D, flags::FAINT);
    put(&mut rows[3], 11, "italic", D, D, flags::ITALIC);
    put(&mut rows[3], 18, "under", D, D, flags::UNDERLINE);
    put(&mut rows[3], 24, "curly", i(1), D, flags::CURLY_UNDERLINE);
    put(&mut rows[3], 30, "reverse", D, D, flags::REVERSE);
    put(&mut rows[3], 38, "strike", D, D, flags::STRIKE);
    put(&mut rows[4], 0, "On branch main; ", D, D, 0);
    put(&mut rows[4], 16, "modified:", i(2), D, 0);
    put(&mut rows[4], 26, "src/app.rs", i(1), D, 0);
    put(
        &mut rows[5],
        0,
        "The quick brown fox jumps over the lazy dog.",
        D,
        D,
        0,
    );
    put(&mut rows[6], 0, "warning: ", i(3), D, flags::BOLD);
    put(&mut rows[6], 9, "unused variable `x`", D, i(11), 0);
    put(
        &mut rows[7],
        0,
        "0123456789 {}[]()<>=+-*/ ~!@#$%^&|",
        D,
        D,
        0,
    );
    put(&mut rows[8], 0, "user@inkterm ~ % make", D, D, 0);
}

/// 16 ANSI colours as ink and as washes, 256-colour cube and greys, truecolor ramps.
fn colours(rows: &mut [GridRow]) {
    for k in 0..16u8 {
        let col = usize::from(k) * 3;
        put(
            &mut rows[0],
            col,
            &format!("{k:>2}"),
            TermColor::Indexed(k),
            D,
            0,
        );
        put(
            &mut rows[1],
            col,
            "##",
            TermColor::Indexed(k),
            D,
            flags::BOLD,
        );
        put(&mut rows[2], col, "bg", D, TermColor::Indexed(k), 0);
    }
    for k in 0..48u32 {
        let idx = u8::try_from(16 + k * 4).unwrap_or(16);
        put(&mut rows[3], k as usize, "#", TermColor::Indexed(idx), D, 0);
        put(&mut rows[4], k as usize, " ", D, TermColor::Indexed(idx), 0);
        let g = u8::try_from(232 + k / 2).unwrap_or(232);
        put(&mut rows[5], k as usize, " ", D, TermColor::Indexed(g), 0);
        let v = u8::try_from(k * 255 / 47).unwrap_or(255);
        put(
            &mut rows[6],
            k as usize,
            "#",
            TermColor::Rgb(v, 80, 255 - v),
            D,
            0,
        );
        put(
            &mut rows[7],
            k as usize,
            " ",
            D,
            TermColor::Rgb(255 - v, v, 120),
            0,
        );
    }
    put(
        &mut rows[8],
        0,
        "guard: same fg and bg",
        TermColor::Indexed(231),
        TermColor::Indexed(231),
        0,
    );
    put(&mut rows[9], 0, "user@inkterm ~ % ", D, D, 0);
}

/// Box drawing as tmux and mc draw it.
fn boxes(rows: &mut [GridRow]) {
    let lines = [
        "┌──────────┬──────────┐ ╔════╦════╗ ╭────╮",
        "│ left     │ right    │ ║ mc ║ ok ║ │ rd │",
        "├──────────┼──────────┤ ╠════╬════╣ ╰────╯",
        "│ ▀▄█▌▐░▒▓ │ ⠿⠇⠸ ╱╲╳  │ ║    ║    ║ ┏━━━━┓",
        "└──────────┴──────────┘ ╚════╩════╝ ┗━━━━┛",
        "────────────────────────────────────────────",
        "user@inkterm ~ % ",
    ];
    for (r, l) in lines.iter().enumerate() {
        put(&mut rows[r + 1], 1, l, D, D, 0);
    }
}

fn wide(rows: &mut [GridRow]) {
    put(&mut rows[1], 0, "CJK: 中文字符 日本語 한국어", D, D, 0);
    put(&mut rows[2], 0, "emoji: 🙂 🚀 🌍 ok", D, D, 0);
    put(&mut rows[3], 0, "combining: e\u{301} a\u{308}", D, D, 0);
    put(&mut rows[4], 0, "user@inkterm ~ % ", D, D, 0);
}

struct Scene {
    name: &'static str,
    look: Look,
    mode: ColorMode,
    scale: f32,
    fill: Fill,
    cursor: Option<(u32, u32, CursorStyle)>,
    focused: bool,
    reading: bool,
    /// `window.desk_margin` in points (0 = paper edge to edge).
    margin: f32,
    /// Carried lamp at this pointer position (fraction of the window), SPEC 3.3 Carry.
    carry: Option<(f32, f32)>,
    /// Per-pane content beyond the rows (images, gutter marks), set after the rows.
    extra: Option<fn(&mut Renderer, &Geometry)>,
    /// Applied on every frame after the cursor (selection, marks, preedit, image removal).
    overlay: Option<fn(&mut Renderer, &Geometry)>,
    /// Grid size (`None` = the golden grid).
    grid: Option<(u32, u32)>,
    /// Font size in points (`None` = unchanged).
    font_pt: Option<f32>,
    /// A wide (2 cell) cursor.
    wide: bool,
}

impl Scene {
    fn new(name: &'static str, fill: Fill) -> Self {
        Self {
            name,
            look: Look::default(),
            mode: ColorMode::Ink,
            scale: 1.0,
            fill,
            cursor: Some((21, 8, CursorStyle::Guide)),
            focused: true,
            reading: false,
            margin: 0.0,
            carry: None,
            extra: None,
            overlay: None,
            grid: None,
            font_pt: None,
            wide: false,
        }
    }
}

/// A premultiplied RGBA8 test image: a diagonal colour ramp with a half-transparent rim and a
/// fully transparent corner square (alpha, straight-to-premultiplied conversion included).
fn ramp(w: u32, h: u32) -> Vec<u8> {
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let rim = x < 3 || y < 3 || x + 3 >= w || y + 3 >= h;
            let corner = x < w / 6 && y < h / 6;
            let a: u32 = if corner {
                0
            } else if rim {
                128
            } else {
                255
            };
            let c = [
                x * 255 / (w - 1),
                y * 255 / (h - 1),
                255 - (x + y) * 255 / (w + h - 2),
            ];
            for v in c {
                px.push(((v * a + 127) / 255) as u8);
            }
            px.push(a as u8);
        }
    }
    px
}

/// Horizontal colour bands as a sixel image would decode: opaque, hard edges.
fn bands(w: u32, h: u32) -> Vec<u8> {
    const PALETTE: [[u8; 3]; 6] = [
        [220, 40, 40],
        [240, 160, 30],
        [230, 220, 60],
        [60, 170, 70],
        [50, 100, 220],
        [140, 60, 180],
    ];
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let c = PALETTE[(y * 6 / h) as usize];
        for _ in 0..w {
            px.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    px
}

#[allow(clippy::too_many_arguments, reason = "one placement = these fields")]
fn placed(
    id: u32,
    pixels: Vec<u8>,
    (w, h): (u32, u32),
    (row, col): (i32, i32),
    (dest_w, dest_h): (u32, u32),
    crop: [u32; 4],
    z: i32,
) -> RenderImage {
    RenderImage {
        image_id: id,
        generation: 1,
        pixels: pixels.into(),
        width: w,
        height: h,
        row,
        col,
        offset_x: 0,
        offset_y: 0,
        dest_w,
        dest_h,
        crop,
        z,
    }
}

fn set_images(r: &mut Renderer, images: &[RenderImage]) {
    r.pane_mut(PaneId::PRIMARY)
        .expect("primary pane")
        .set_images(images);
}

/// Kitty-style: stretched to a cell span (8 x 4 cells), cropped to the lower right 3/4,
/// below the text (z < 0), with half-transparent edges.
fn img_kitty(r: &mut Renderer, g: &Geometry) {
    let (cw, ch) = (g.cell_w as u32, g.cell_h as u32);
    set_images(
        r,
        &[placed(
            1,
            ramp(64, 48),
            (64, 48),
            (1, 24),
            (8 * cw, 4 * ch),
            [16, 12, 48, 36],
            -1,
        )],
    );
}

/// Sixel-style: natural size anchored mid-grid, opaque bands, sharp edges.
fn img_sixel(r: &mut Renderer, g: &Geometry) {
    let _ = g;
    set_images(
        r,
        &[placed(
            2,
            bands(120, 60),
            (120, 60),
            (5, 20),
            (120, 60),
            [0, 0, 120, 60],
            0,
        )],
    );
}

/// Anchor above the viewport (row -2): only the lower part shows.
fn img_scrolled(r: &mut Renderer, g: &Geometry) {
    let (cw, ch) = (g.cell_w as u32, g.cell_h as u32);
    set_images(
        r,
        &[placed(
            3,
            ramp(64, 48),
            (64, 48),
            (-2, 6),
            (6 * cw, 6 * ch),
            [0, 0, 64, 48],
            0,
        )],
    );
}

/// Hangs over the right and bottom edge of the sheet: clipped by it.
fn img_clipped(r: &mut Renderer, g: &Geometry) {
    let (cw, ch) = (g.cell_w as u32, g.cell_h as u32);
    set_images(
        r,
        &[placed(
            4,
            ramp(64, 48),
            (64, 48),
            (g.rows.cast_signed() - 4, g.cols.cast_signed() - 6),
            (12 * cw, 8 * ch),
            [0, 0, 64, 48],
            0,
        )],
    );
}

/// Kitty `z >= 0`: drawn above the text. A half-transparent ramp over rows 1..3 of the shell
/// text (the text shows through the transparent rim and corner), next to a `z < 0` copy
/// below the text for comparison.
fn img_z_above(r: &mut Renderer, g: &Geometry) {
    let (cw, ch) = (g.cell_w as u32, g.cell_h as u32);
    set_images(
        r,
        &[
            placed(
                5,
                ramp(64, 48),
                (64, 48),
                (1, 2),
                (8 * cw, 3 * ch),
                [0, 0, 64, 48],
                0,
            ),
            placed(
                6,
                ramp(64, 48),
                (64, 48),
                (1, 26),
                (8 * cw, 3 * ch),
                [0, 0, 64, 48],
                -1,
            ),
        ],
    );
}

/// A selection over an image: the highlighter wash must show on the image cells.
fn img_selected(r: &mut Renderer, g: &Geometry) {
    let (cw, ch) = (g.cell_w as u32, g.cell_h as u32);
    set_images(
        r,
        &[placed(
            7,
            bands(120, 60),
            (120, 60),
            (5, 4),
            (12 * cw, 4 * ch),
            [0, 0, 120, 60],
            -1,
        )],
    );
    r.pane_mut(PaneId::PRIMARY)
        .expect("primary pane")
        .set_selection(&[(6, 6, 20), (7, 6, 20)]);
}

/// Three prompts: plain, plain, failed.
fn prompt_marks(r: &mut Renderer, g: &Geometry) {
    let _ = g;
    let marks = [
        GutterMark {
            row: 0,
            failed: false,
        },
        GutterMark {
            row: 4,
            failed: false,
        },
        GutterMark {
            row: 8,
            failed: true,
        },
    ];
    r.pane_mut(PaneId::PRIMARY)
        .expect("primary pane")
        .set_prompt_marks(&marks);
}

fn fan() -> Look {
    let mut l = Look::default();
    l.lamp.model = LampModel::Fan;
    l
}

/// The default lamp theme in the night scheme.
fn night() -> Look {
    Look {
        scheme: Scheme::Night,
        ..Look::default()
    }
}

#[allow(clippy::too_many_lines, reason = "one table of scenes and its checks")]
fn scenes() -> Vec<Scene> {
    let style = |name, style| Scene {
        look: Look {
            style,
            ..Look::default()
        },
        ..Scene::new(name, shell)
    };
    let cursor = |name, s| Scene {
        cursor: Some((21, 8, s)),
        ..Scene::new(name, shell)
    };
    vec![
        Scene::new("default", shell),
        Scene {
            scale: 2.0,
            ..Scene::new("default_2x", shell)
        },
        style("style_seasoned", InkStyle::Seasoned),
        style("style_worn", InkStyle::Worn),
        style("style_clean", InkStyle::Clean),
        Scene {
            look: Look {
                theme: ThemeKind::Daylight,
                ..Look::default()
            },
            ..Scene::new("daylight", shell)
        },
        Scene {
            look: Look {
                plain: true,
                ..Look::default()
            },
            ..Scene::new("plain", shell)
        },
        Scene {
            look: Look {
                theme: ThemeKind::Daylight,
                plain: true,
                ..Look::default()
            },
            ..Scene::new("plain_daylight", shell)
        },
        Scene {
            look: Look::preset(Preset::Ref),
            ..Scene::new("ref_preset", shell)
        },
        Scene {
            look: Look {
                increase_contrast: true,
                ..Look::default()
            },
            ..Scene::new("increase_contrast", shell)
        },
        Scene {
            cursor: Some((17, 9, CursorStyle::Guide)),
            ..Scene::new("colors_ink", colours)
        },
        Scene {
            mode: ColorMode::Exact,
            cursor: Some((17, 9, CursorStyle::Guide)),
            ..Scene::new("colors_exact", colours)
        },
        Scene {
            cursor: Some((18, 7, CursorStyle::Guide)),
            ..Scene::new("boxdraw", boxes)
        },
        Scene {
            cursor: Some((17, 4, CursorStyle::Guide)),
            ..Scene::new("wide_emoji", wide)
        },
        Scene {
            cursor: None,
            reading: true,
            ..Scene::new("reading_mode", shell)
        },
        // Fan model (SPEC 3.3): type-guide cursor with its amber dots.
        Scene {
            look: fan(),
            ..Scene::new("fan_default", shell)
        },
        Scene {
            look: fan(),
            margin: 8.0,
            ..Scene::new("fan_desk_margin", shell)
        },
        // Bottom model with the strict gate floor (the default has none, Q17) and with a desk
        // frame (spill and contact shadow, SPEC 3.3.2).
        Scene {
            look: {
                let mut l = Look::default();
                l.lamp.bottom.gates = BottomGates::Strict;
                l
            },
            ..Scene::new("bottom_strict", shell)
        },
        Scene {
            margin: 8.0,
            ..Scene::new("bottom_desk_margin", shell)
        },
        Scene {
            cursor: Some((0, 11, CursorStyle::Guide)),
            ..Scene::new("bottom_cursor_corner", shell)
        },
        // Lamp carry (SPEC 3.3 Carry, Q15): the detached fixture 1.5 cell heights below the
        // pointer in the upper middle of the sheet, light rising from it; and the fan model's
        // carried source.
        Scene {
            carry: Some((0.62, 0.30)),
            ..Scene::new("carried", shell)
        },
        Scene {
            look: fan(),
            carry: Some((0.62, 0.30)),
            ..Scene::new("carried_fan", shell)
        },
        // Images (FR-IMG-4) and prompt gutter marks (FR-SH-2).
        Scene {
            extra: Some(img_kitty),
            ..Scene::new("image_kitty", shell)
        },
        Scene {
            extra: Some(img_sixel),
            ..Scene::new("image_sixel", shell)
        },
        Scene {
            extra: Some(img_scrolled),
            ..Scene::new("image_scrolled", shell)
        },
        Scene {
            extra: Some(img_clipped),
            ..Scene::new("image_clipped", shell)
        },
        Scene {
            extra: Some(img_z_above),
            ..Scene::new("image_z_above", shell)
        },
        Scene {
            extra: Some(img_selected),
            ..Scene::new("image_selection", shell)
        },
        Scene {
            extra: Some(prompt_marks),
            ..Scene::new("prompt_marks", shell)
        },
        // Night scheme (SPEC 1.1, 2.1-2.4; D298, D307, D309): the lamp theme with dark grey
        // paper under the lamp, black outside it and light ink.
        Scene {
            look: night(),
            ..Scene::new("night", shell)
        },
        Scene {
            look: {
                let mut l = night();
                l.lamp.bottom.gates = BottomGates::Strict;
                l
            },
            ..Scene::new("night_strict", shell)
        },
        Scene {
            look: Look {
                plain: true,
                ..night()
            },
            ..Scene::new("plain_night", shell)
        },
        Scene {
            look: night(),
            extra: Some(img_selected),
            ..Scene::new("night_image_selection", shell)
        },
        Scene {
            look: night(),
            extra: Some(img_z_above),
            ..Scene::new("night_image_z_above", shell)
        },
        Scene {
            look: night(),
            cursor: Some((17, 4, CursorStyle::Guide)),
            ..Scene::new("night_wide", wide)
        },
        cursor("cursor_block", CursorStyle::Block),
        cursor("cursor_underline", CursorStyle::Underline),
        cursor("cursor_bar", CursorStyle::Bar),
        Scene {
            focused: false,
            cursor: Some((21, 8, CursorStyle::Block)),
            ..Scene::new("cursor_unfocused", shell)
        },
        Scene {
            cursor: Some((33, 3, CursorStyle::Block)),
            ..Scene::new("cursor_on_reverse", shell)
        },
        // Search marks and the selection of an overlay persist in the shared renderer (the
        // harness resets only images, prompt marks and the selection per scene), so this scene
        // stays last: nothing after it would inherit its marks.
        Scene {
            look: night(),
            overlay: Some(marks),
            ..Scene::new("night_selected", shell)
        },
    ]
}

struct Golden {
    gpu: Gpu,
    renderers: Vec<(f32, Renderer)>,
}

impl Golden {
    fn renderer(&mut self, scale: f32) -> &mut Renderer {
        if !self.renderers.iter().any(|(s, _)| *s == scale) {
            let text = TextSystem::with_chain(&bundled_family(), None, 15.0, scale).expect("fonts");
            self.renderers
                .push((scale, Renderer::with_text(&self.gpu, FORMAT, text)));
        }
        &mut self
            .renderers
            .iter_mut()
            .find(|(s, _)| *s == scale)
            .expect("renderer")
            .1
    }

    fn render(&mut self, sc: &Scene) -> RgbaImage {
        self.render_mode(sc, true)
    }

    /// `first`: set layout, look and rows and repaint everything (pass A forced). Otherwise
    /// only the cursor of the previous `render_mode(.., true)` of this scale changes, so the
    /// renderer takes its overlay-only path (D132).
    fn render_mode(&mut self, sc: &Scene, first: bool) -> RgbaImage {
        let r = self.renderer(sc.scale);
        if first && let Some(pt) = sc.font_pt {
            r.set_font_size(pt, sc.scale).expect("font size");
        }
        let m = r.cell_metrics();
        let eff = sc.look.effective();
        let opts = LayoutOpts {
            desk_margin_pt: sc.margin,
            fixture: eff.bottom,
            ..LayoutOpts::default()
        };
        let (cols, rows) = sc.grid.unwrap_or((COLS, ROWS));
        let (w, h) = Geometry::window_for_grid_with(cols, rows, sc.scale, m.cell_w, m.cell_h, opts);
        let geo = Geometry::fit_with(w, h, sc.scale, m.cell_w, m.cell_h, opts);
        if first {
            r.set_layout(&geo);
            r.set_look(&eff, sc.mode);
            let mut rows: Vec<GridRow> = (0..geo.rows)
                .map(|i| {
                    let mut row = GridRow::default();
                    row.reset(geo.cols as usize, 1000 + u64::from(i));
                    row
                })
                .collect();
            (sc.fill)(&mut rows);
            for (i, src) in rows.into_iter().enumerate() {
                *r.row_mut(i).expect("row") = src;
            }
        }
        // As the app: the bottom model's default cursor is the plain I-beam (SPEC 3.8).
        let bottom = sc.look.lamp.model == LampModel::Bottom;
        let cursor = sc.cursor.map(|(col, row, style)| GridCursor {
            col,
            row,
            style: if bottom && style == CursorStyle::Guide {
                CursorStyle::IBeam
            } else {
                style
            },
            wide: sc.wide,
            focused: sc.focused,
        });
        r.set_cursor(cursor);
        // Renderers are shared between scenes of one scale: start from no images or marks.
        if first {
            let pane = r.pane_mut(PaneId::PRIMARY).expect("primary pane");
            pane.set_images(&[]);
            pane.set_prompt_marks(&[]);
            pane.set_selection(&[]);
            if let Some(extra) = sc.extra {
                extra(r, &geo);
            }
        }
        if let Some(overlay) = sc.overlay {
            overlay(r, &geo);
        }
        let mut skin = Skin::new();
        skin.set_focused(sc.focused);
        skin.set_layout(&geo, &eff);
        // Reading scenes keep the lamp's last position (cursor hidden).
        let lamp_cell = sc.cursor.map_or((21, 8), |(c, r, _)| (c, r));
        skin.set_cursor(&geo, &eff, Some(lamp_cell));
        if let Some((fx, fy)) = sc.carry {
            skin.set_target(
                &geo,
                &eff,
                LampTarget::Point {
                    x: geo.window_w as f32 * fx,
                    y: geo.window_h as f32 * fy,
                },
            );
        }
        skin.set_reading(sc.reading);
        skin.snap();
        skin.update_map(&geo, &eff);
        r.upload_ink_map(skin.map());
        let dots = cursor
            .filter(|c| c.style == CursorStyle::Guide && c.focused)
            .map(|c| (c.col, c.row));
        let frame = skin.frame(&geo, &eff, false, dots);
        let off = Offscreen::new(r.device(), geo.window_w, geo.window_h, FORMAT);
        if first {
            r.force_pass_a();
        }
        r.render(&off.view, &frame);
        let bytes = off.read(r.device(), r.queue()).expect("readback");
        RgbaImage::from_raw(geo.window_w, geo.window_h, bytes).expect("image")
    }
}

/// Fraction of pixels whose every channel is within the tolerance, and a difference map.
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

fn gpu() -> Option<Gpu> {
    match Gpu::new(Gpu::instance(), None) {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped: no Metal adapter ({e})");
            None
        }
    }
}

#[test]
fn golden_images() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut g = Golden {
        gpu,
        renderers: Vec::new(),
    };
    let update = std::env::var("INKTERM_UPDATE_GOLDEN").is_ok_and(|v| v == "1");
    let dir = repo().join("tests/golden");
    let out = repo().join("target/golden-diff");
    let mut failures = Vec::new();
    for sc in scenes() {
        let img = g.render(&sc);
        let path = dir.join(format!("{}.png", sc.name));
        if update {
            std::fs::create_dir_all(&dir).expect("golden dir");
            img.save(&path).expect("write golden");
            println!("updated {}", path.display());
            continue;
        }
        let Ok(golden) = image::open(&path).map(|i| i.to_rgba8()) else {
            failures.push(format!(
                "{}: golden missing ({}); run with INKTERM_UPDATE_GOLDEN=1",
                sc.name,
                path.display()
            ));
            continue;
        };
        let (share, diff) = compare(&img, &golden);
        println!("{:<20} {:.4}% within +-{TOLERANCE}", sc.name, share * 100.0);
        if share < MIN_MATCH {
            std::fs::create_dir_all(&out).expect("diff dir");
            img.save(out.join(format!("{}.actual.png", sc.name)))
                .expect("save");
            diff.save(out.join(format!("{}.diff.png", sc.name)))
                .expect("save");
            failures.push(format!(
                "{}: only {:.3}% of pixels within +-{TOLERANCE} (see {})",
                sc.name,
                share * 100.0,
                out.display()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Rendering the same scene twice gives identical pixels (frozen time, stable seeds).
#[test]
fn rendering_is_deterministic() {
    let Some(gpu) = gpu() else { return };
    let mut g = Golden {
        gpu,
        renderers: Vec::new(),
    };
    let sc = Scene::new("default", shell);
    let a = g.render(&sc);
    let b = g.render(&sc);
    assert_eq!(compare(&a, &b).0, 1.0);
}

/// Every ready-made theme draws its own picture, and an effect changes only some of its pixels
/// (`docs/specs/ready-themes.md`).
#[test]
fn ready_themes_draw_and_their_effects_are_sparse() {
    use inkterm_render::model::ready::{Effect, READY, ReadyTheme};
    let Some(gpu) = gpu() else { return };
    let mut g = Golden {
        gpu,
        renderers: Vec::new(),
    };
    let mut draw = |t: &'static ReadyTheme| {
        let look = Look {
            ready: Some(t),
            ..Look::default()
        };
        g.render(&Scene {
            look,
            ..Scene::new(t.name, shell)
        })
    };
    let changed = |a: &RgbaImage, b: &RgbaImage| {
        let n = a.pixels().zip(b.pixels()).filter(|(x, y)| x != y).count();
        n as f32 / (a.width() * a.height()) as f32
    };
    let images: Vec<RgbaImage> = READY.iter().map(&mut draw).collect();
    for (i, a) in images.iter().enumerate() {
        for b in &images[i + 1..] {
            assert!(changed(a, b) > 0.9);
        }
        let t = &READY[i];
        let bare = draw(Box::leak(Box::new(ReadyTheme {
            effect: Effect::None,
            ..*t
        })));
        let share = changed(a, &bare);
        let range = match t.effect {
            Effect::None => 0.0..=0.0,
            Effect::Grid => 0.02..=0.15,
            Effect::Scan => 0.2..=0.4,
            Effect::Stars => 0.000_02..=0.01,
            Effect::Dots => 0.02..=0.3,
        };
        assert!(range.contains(&share), "{}: {share}", t.name);
    }
}

/// Text cells everywhere, without ink: what is behind text is seen bare.
fn blank_text(rows: &mut [GridRow]) {
    for row in rows {
        for cell in &mut row.cells {
            cell.ch = '\u{A0}';
        }
    }
}

fn no_text(_: &mut [GridRow]) {}

/// FR-RT-9: behind text no picture is brighter (dark themes) or darker (light ones) than the
/// theme's plain paper there, which is what the inks are tested on. Without text it is seen.
#[test]
fn a_picture_never_costs_the_text_its_contrast() {
    use inkterm_render::model::color::{hex, luminance};
    use inkterm_render::model::look::{Background, Scheme};
    use inkterm_render::model::ready::READY;
    use inkterm_render::picture::Picture;
    let Some(gpu) = gpu() else { return };
    let mut g = Golden {
        gpu,
        renderers: Vec::new(),
    };
    let lum = |p: &image::Rgba<u8>| {
        luminance(hex(u32::from(p[0]) << 16
            | u32::from(p[1]) << 8
            | u32::from(p[2])))
    };
    // The text cells of the window the scenes are drawn in.
    let m = g.renderer(1.0).cell_metrics();
    let opts = LayoutOpts {
        desk_margin_pt: 0.0,
        fixture: true,
        ..LayoutOpts::default()
    };
    let (w, h) = Geometry::window_for_grid_with(COLS, ROWS, 1.0, m.cell_w, m.cell_h, opts);
    let geo = Geometry::fit_with(w, h, 1.0, m.cell_w, m.cell_h, opts);
    let in_text = |x: u32, y: u32| {
        let (x, y) = (x as f32 + 0.5 - geo.grid_x, y as f32 + 0.5 - geo.grid_y);
        x > 0.0 && y > 0.0 && x < geo.cols as f32 * geo.cell_w && y < geo.rows as f32 * geo.cell_h
    };
    for t in READY.iter().filter(|t| t.picture) {
        let webp = std::fs::read(repo().join(format!("assets/themes/{}.webp", t.name))).unwrap();
        let picture = Picture::decode(&webp).unwrap();
        g.renderer(1.0).set_picture(Some((&picture, 0.0)));
        let mut draw = |fill: Fill, strength: f32, shadow: f32| {
            let look = Look {
                ready: Some(t),
                texture: 0.0,
                background: Background {
                    strength,
                    shadow,
                    ..Background::default()
                },
                ..Look::default()
            };
            g.render(&Scene {
                look,
                cursor: Some((21, 8, CursorStyle::IBeam)),
                ..Scene::new(t.name, fill)
            })
        };
        for shadow in [0.5, 1.0] {
            let (plain, behind) = (draw(blank_text, 0.0, shadow), draw(blank_text, 1.0, shadow));
            let worst = plain
                .enumerate_pixels()
                .zip(behind.pixels())
                .filter(|((x, y, _), _)| in_text(*x, *y))
                .map(|((_, _, p), b)| {
                    let (p, b) = (lum(p) + 0.05, lum(b) + 0.05);
                    if t.scheme == Scheme::Night {
                        b / p
                    } else {
                        p / b
                    }
                })
                .fold(0.0, f32::max);
            // About one step of the 8-bit output.
            assert!(worst < 1.02, "{} at shadow {shadow}: {worst:.3}", t.name);
        }
        let (plain, seen) = (draw(no_text, 0.0, 0.5), draw(no_text, 1.0, 0.5));
        let differ = plain
            .pixels()
            .zip(seen.pixels())
            .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 3))
            .count() as f32
            / (plain.width() * plain.height()) as f32;
        assert!(differ > 0.5, "{}: the picture shows on {differ:.2}", t.name);
    }
}

/// Box drawing tiles with no gaps (M2 acceptance): along the full-width `U+2500` row of the
/// box scene the stroke's darkest row stays equally dark across every cell boundary.
#[test]
fn box_drawing_lines_have_no_gaps() {
    let Some(gpu) = gpu() else { return };
    let mut g = Golden {
        gpu,
        renderers: Vec::new(),
    };
    for scale in [1.0, 2.0] {
        let sc = Scene {
            look: Look {
                plain: true,
                ..Look::default()
            },
            scale,
            ..Scene::new("boxdraw_plain", boxes)
        };
        let img = g.render(&sc);
        let r = g.renderer(scale);
        let m = r.cell_metrics();
        let (w, h) = Geometry::window_for_grid(COLS, ROWS, scale, m.cell_w, m.cell_h);
        let geo = Geometry::fit(w, h, scale, m.cell_w, m.cell_h);
        // Row 6 holds 44 x U+2500 from column 1.
        let (x0, x1) = (
            (geo.grid_x + geo.cell_w) as u32,
            (geo.grid_x + 45.0 * geo.cell_w) as u32,
        );
        let y0 = (geo.grid_y + 6.0 * geo.cell_h) as u32;
        let darkest_y = (y0..y0 + geo.cell_h as u32)
            .min_by_key(|&y| {
                (x0..x1)
                    .map(|x| u32::from(img.get_pixel(x, y)[1]))
                    .sum::<u32>()
            })
            .expect("rows");
        let values: Vec<u8> = (x0..x1).map(|x| img.get_pixel(x, darkest_y)[1]).collect();
        let lo = *values.iter().min().expect("values");
        let hi = *values.iter().max().expect("values");
        assert!(
            hi - lo <= 4,
            "scale {scale}: stroke varies {lo}..{hi} along the line (gap at a cell edge)"
        );
    }
}

fn primary(g: &mut Golden, scale: f32) -> &mut inkterm_render::content::Content {
    g.renderer(scale)
        .pane_mut(PaneId::PRIMARY)
        .expect("primary pane")
}

fn sel_a(r: &mut Renderer, _: &Geometry) {
    r.pane_mut(PaneId::PRIMARY)
        .expect("pane")
        .set_selection(&[(2, 3, 12), (3, 0, 5)]);
}
fn sel_b(r: &mut Renderer, _: &Geometry) {
    r.pane_mut(PaneId::PRIMARY)
        .expect("pane")
        .set_selection(&[(6, 10, 30)]);
}
fn marks(r: &mut Renderer, g: &Geometry) {
    use inkterm_render::content::{Mark, MarkKind};
    // A full repaint resets the selection: keep it the same as the step before.
    sel_b(r, g);
    r.pane_mut(PaneId::PRIMARY).expect("pane").set_marks(&[
        Mark {
            row: 1,
            c0: 2,
            c1: 9,
            kind: MarkKind::Match,
        },
        Mark {
            row: 4,
            c0: 0,
            c1: 40,
            kind: MarkKind::FocusedMatch,
        },
        Mark {
            row: 5,
            c0: 3,
            c1: 20,
            kind: MarkKind::Link,
        },
    ]);
}
fn preedit(r: &mut Renderer, g: &Geometry) {
    use inkterm_render::content::Preedit;
    sel_b(r, g);
    r.pane_mut(PaneId::PRIMARY)
        .expect("pane")
        .set_preedit(Some(Preedit {
            row: 8,
            col: 14,
            text: "\u{3042}\u{3044}abc".to_owned(),
            selected: Some((1, 3)),
        }));
}

/// D132: frames where only the overlay changed repaint only its box and must give the pixels
/// of a full repaint. One sequence of (scene, full first frame?) steps per scale; a cursor-only
/// step must take the patch path and rebuild no row.
fn cursor_only_sequence(scale: f32, steps: Vec<(Scene, bool)>) {
    let Some(gpu) = gpu() else { return };
    let mut patched = Golden {
        gpu,
        renderers: Vec::new(),
    };
    let Some(gpu) = self::gpu() else { return };
    let mut full = Golden {
        gpu,
        renderers: Vec::new(),
    };
    for (i, (sc, first)) in steps.into_iter().enumerate() {
        let before = patched.renderer(scale).patched_frames();
        let a = patched.render_mode(&sc, first);
        let b = full.render(&sc);
        let frac = compare_exact(&a, &b);
        if frac != 1.0 {
            let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
            for (x, y, p) in a.enumerate_pixels() {
                if p != b.get_pixel(x, y) {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
            eprintln!(
                "diff box {x0},{y0}-{x1},{y1} of {}x{}",
                a.width(),
                a.height()
            );
        }
        assert!(frac == 1.0, "step {i} ({}): {frac}", sc.name);
        if !first {
            let taken = patched.renderer(scale).patched_frames() - before;
            assert_eq!(taken, 1, "step {i} ({}) took the patch path", sc.name);
            let rows = primary(&mut patched, scale).stats().rows_rebuilt;
            assert_eq!(rows, 0, "step {i} ({}) rebuilt rows", sc.name);
        }
    }
}

fn cur(name: &'static str, c: (u32, u32, CursorStyle), focused: bool, scale: f32) -> Scene {
    Scene {
        cursor: Some(c),
        focused,
        scale,
        ..Scene::new(name, shell)
    }
}

#[test]
#[allow(clippy::too_many_lines, reason = "one scenario list")]
fn cursor_only_frames_match_full_repaints() {
    let b = CursorStyle::Block;
    cursor_only_sequence(
        1.0,
        vec![
            (cur("start", (21, 8, b), true, 1.0), true),
            (cur("move", (33, 3, b), true, 1.0), false),
            (
                cur("underline", (2, 5, CursorStyle::Underline), true, 1.0),
                false,
            ),
            (cur("bar", (9, 9, CursorStyle::Bar), true, 1.0), false),
            (cur("unfocused", (33, 3, b), false, 1.0), false),
            (
                Scene {
                    cursor: None,
                    ..cur("hidden", (0, 0, b), true, 1.0)
                },
                false,
            ),
            (cur("guide", (21, 8, CursorStyle::Guide), true, 1.0), false),
            (cur("ibeam", (4, 2, CursorStyle::IBeam), true, 1.0), false),
            // Last column and last row, plain and wide (a wide cursor on the last column
            // stays one cell).
            (cur("last_cell", (COLS - 1, ROWS - 1, b), true, 1.0), false),
            (
                Scene {
                    wide: true,
                    ..cur("wide", (10, 3, b), true, 1.0)
                },
                false,
            ),
            (
                Scene {
                    wide: true,
                    ..cur("wide_last", (COLS - 1, 4, b), true, 1.0)
                },
                false,
            ),
            // Overlay items next to the cursor.
            (
                Scene {
                    overlay: Some(sel_a),
                    ..cur("sel_a", (5, 5, b), true, 1.0)
                },
                false,
            ),
            (
                Scene {
                    overlay: Some(sel_b),
                    ..cur("sel_b", (5, 5, b), true, 1.0)
                },
                false,
            ),
            (
                Scene {
                    overlay: Some(marks),
                    ..cur("marks", (6, 5, b), true, 1.0)
                },
                false,
            ),
            (
                Scene {
                    overlay: Some(preedit),
                    ..cur("preedit", (14, 8, b), true, 1.0)
                },
                false,
            ),
            // Scroll (other rows), resize and font size between cursor-only frames.
            (
                Scene {
                    fill: colours,
                    ..cur("scroll", (7, 7, b), true, 1.0)
                },
                true,
            ),
            (
                Scene {
                    fill: colours,
                    ..cur("after_scroll", (8, 7, b), true, 1.0)
                },
                false,
            ),
            (
                Scene {
                    grid: Some((60, 16)),
                    ..cur("resize", (7, 7, b), true, 1.0)
                },
                true,
            ),
            (
                Scene {
                    grid: Some((60, 16)),
                    ..cur("after_resize", (9, 7, b), true, 1.0)
                },
                false,
            ),
            (
                Scene {
                    font_pt: Some(19.0),
                    ..cur("font", (7, 7, b), true, 1.0)
                },
                true,
            ),
            (
                Scene {
                    font_pt: Some(19.0),
                    ..cur("after_font", (9, 7, b), true, 1.0)
                },
                false,
            ),
        ],
    );
}

#[test]
fn cursor_only_frames_match_full_repaints_at_2x() {
    let b = CursorStyle::Block;
    cursor_only_sequence(
        2.0,
        vec![
            (cur("start", (21, 8, b), true, 2.0), true),
            (cur("move", (33, 3, b), true, 2.0), false),
            (cur("guide", (1, 1, CursorStyle::Guide), true, 2.0), false),
            (cur("unfocused", (47, 11, b), false, 2.0), false),
            (
                Scene {
                    overlay: Some(preedit),
                    ..cur("preedit", (14, 8, b), true, 2.0)
                },
                false,
            ),
        ],
    );
}

/// Image states of the layer-stays-alive test: two same-z placements, one removed, the
/// survivor moved, the survivor replaced by another handle.
fn imgs(r: &mut Renderer, g: &Geometry, ids: &[(u32, i32)]) {
    let (cw, ch) = (g.cell_w as u32, g.cell_h as u32);
    let list: Vec<RenderImage> = ids
        .iter()
        .map(|&(id, col)| {
            placed(
                id,
                if id == 3 { bands(32, 24) } else { ramp(32, 24) },
                (32, 24),
                (2, col),
                (4 * cw, 3 * ch),
                [0, 0, 32, 24],
                -1,
            )
        })
        .collect();
    set_images(r, &list);
}
fn imgs_two(r: &mut Renderer, g: &Geometry) {
    imgs(r, g, &[(1, 4), (2, 20)]);
}
fn imgs_one(r: &mut Renderer, g: &Geometry) {
    imgs(r, g, &[(1, 4)]);
}
fn imgs_moved(r: &mut Renderer, g: &Geometry) {
    imgs(r, g, &[(1, 9)]);
}
fn imgs_replaced(r: &mut Renderer, g: &Geometry) {
    imgs(r, g, &[(3, 9)]);
}

/// An image-only change that leaves the image layer alive (so nothing else forces a repaint)
/// must take the full pass A path, not the overlay patch: one of two placements removed, the
/// survivor moved, then replaced by another handle. Each frame equals a fresh full render.
#[test]
fn image_changes_repaint_while_the_layer_stays_alive() {
    type Put = fn(&mut Renderer, &Geometry);
    let Some(gpu) = gpu() else { return };
    let mut patched = Golden {
        gpu,
        renderers: Vec::new(),
    };
    let Some(gpu) = self::gpu() else { return };
    let mut full = Golden {
        gpu,
        renderers: Vec::new(),
    };
    let states: [(&'static str, Put); 4] = [
        ("two", imgs_two),
        ("removed_one", imgs_one),
        ("moved", imgs_moved),
        ("replaced", imgs_replaced),
    ];
    let mut prev: Option<RgbaImage> = None;
    for (i, (name, put)) in states.into_iter().enumerate() {
        let before = patched.renderer(1.0).patched_frames();
        let a = if i == 0 {
            let sc = Scene {
                extra: Some(put),
                ..Scene::new(name, shell)
            };
            patched.render_mode(&sc, true)
        } else {
            let sc = Scene {
                overlay: Some(put),
                ..Scene::new(name, shell)
            };
            patched.render_mode(&sc, false)
        };
        let reference = full.render(&Scene {
            extra: Some(put),
            ..Scene::new(name, shell)
        });
        assert_eq!(
            patched.renderer(1.0).patched_frames(),
            before,
            "{name}: full repaint"
        );
        assert!(
            compare_exact(&a, &reference) == 1.0,
            "{name}: stale image left"
        );
        if let Some(p) = &prev {
            assert!(compare_exact(&a, p) < 1.0, "{name}: nothing changed");
        }
        prev = Some(a);
    }
}

/// Fraction of pixels that are bit-identical.
fn compare_exact(a: &RgbaImage, b: &RgbaImage) -> f64 {
    let same = a.pixels().zip(b.pixels()).filter(|(x, y)| x == y).count();
    same as f64 / f64::from(a.width() * a.height())
}
