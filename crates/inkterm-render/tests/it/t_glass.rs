//! The broken window (`docs/specs/break-glass.md`), rendering: a pane whose pieces are all at home
//! looks like the window itself, the room shows where a piece is missing, the elements after
//! `ChromeItem::Over` stay above the glass, and `glass_gpu` measures a frame (release).

#![allow(
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test harness: setup failures must fail the test"
)]

use crate::t_wanderer::{Scene, differing, gpu};
use image::{Rgba, RgbaImage};
use inkterm_render::chrome;
use inkterm_render::glass::{Frame, Mesh, Pose, WALL};
use inkterm_render::gpu::Gpu;
use inkterm_render::model::geometry::Rect;
use inkterm_render::model::look::InkStyle;
use inkterm_render::window::Chrome;
use std::sync::Arc;

/// Pieces across and down.
const N: [usize; 2] = [20, 15];

fn scene(gpu: &Gpu) -> Scene {
    let mut s = Scene::new(gpu, 1, 80, 24, InkStyle::Seasoned);
    s.set_text(&[]);
    s
}

/// The window of `img` as a grid of rectangles at home, without a crack yet.
fn whole(img: &RgbaImage) -> Frame {
    let k = (img.width() as f32 * img.height() as f32 / (928.0 * 626.0)).sqrt();
    let size = [img.width() as f32 / k, img.height() as f32 / k];
    let cell = [size[0] / N[0] as f32, size[1] / N[1] as f32];
    let (x, y) = (cell[0] / 2.0, cell[1] / 2.0);
    let rim = [[-x, -y], [x, -y], [x, y], [-x, y]].map(|p| (p, false));
    let mut mesh = Mesh::default();
    let mut poses: Vec<Pose> = Vec::new();
    for i in 0..N[0] * N[1] {
        let at = [
            ((i % N[0]) as f32 + 0.5) * cell[0],
            ((i / N[0]) as f32 + 0.5) * cell[1],
        ];
        mesh.piece(&rim);
        poses.push([
            at[0] - size[0] / 2.0,
            size[1] / 2.0 - at[1],
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            at[0],
            at[1],
            0.0,
            0.5,
        ]);
    }
    Frame {
        mesh: Arc::new(mesh),
        poses,
        dust: Vec::new(),
        size,
        hit: [size[0] / 2.0, size[1] / 2.0],
        front: -60.0,
        shake: [0.0; 2],
        unit: k / 2.0,
    }
}

fn mean(img: &RgbaImage, x: u32, y: u32) -> f32 {
    let part = image::imageops::crop_imm(img, x - 8, y - 8, 16, 16).to_image();
    let sum: u32 = part
        .pixels()
        .map(|Rgba([r, g, b, _])| u32::from(*r) + u32::from(*g) + u32::from(*b))
        .sum();
    sum as f32 / (256.0 * 3.0)
}

#[test]
fn a_pane_without_a_crack_is_the_window() {
    let Some(gpu) = gpu() else { return };
    let mut s = scene(&gpu);
    let bare = s.render();
    let mut f = whole(&bare);
    s.r.set_glass(Some(f.clone()));
    // One step of rounding is left between the shader's own encoding and the page's.
    assert_eq!(differing(&s.render(), &bare, 1), 0, "a whole pane shows");
    f.front = 5000.0;
    s.r.set_glass(Some(f));
    assert!(
        differing(&s.render(), &bare, 8) > 20_000,
        "no cracks to see"
    );
    s.r.set_glass(None);
    assert_eq!(differing(&s.render(), &bare, 0), 0, "the glass is gone");
}

#[test]
fn the_dark_room_shows_where_a_piece_is_missing() {
    let Some(gpu) = gpu() else { return };
    let mut s = scene(&gpu);
    let bare = s.render();
    let mut f = whole(&bare);
    // The piece right of the middle lies far down at the wall.
    let gone = N[0] * (N[1] / 2) + N[0] / 2 + 1;
    let at = [f.poses[gone][8], f.poses[gone][9]];
    f.poses[gone][1] = -f.size[1] / 2.0 + 20.0;
    f.poses[gone][2] = WALL + 60.0;
    f.poses[gone][3] = 1.0;
    let k = f.unit * 2.0;
    let (x, y) = ((at[0] * k) as u32, (at[1] * k) as u32);
    s.r.set_glass(Some(f));
    let img = s.render();
    assert!(
        mean(&img, x, y) < 0.6 * mean(&bare, x, y),
        "{} {}",
        mean(&img, x, y),
        mean(&bare, x, y)
    );
}

/// The elements before `Over` fall with the window, those after it stay; without a break the
/// marker changes nothing.
#[test]
fn an_element_over_the_glass_stays() {
    let Some(gpu) = gpu() else { return };
    let mut s = scene(&gpu);
    let mut f = whole(&s.render());
    let bar = |x0: f32| Rect {
        x0,
        y0: 300.0,
        x1: x0 + 200.0,
        y1: 400.0,
    };
    let red = chrome::colour(0xFF_00_00, 1.0, 1.0);
    let chrome = |marked: bool| {
        let mut ch = Chrome::new();
        chrome::bar(&mut ch, bar(300.0), 0.0, red);
        if marked {
            ch.over();
        }
        chrome::bar(&mut ch, bar(700.0), 0.0, red);
        ch
    };
    let marked = s.render_with(&chrome(true));
    assert_eq!(differing(&marked, &s.render_with(&chrome(false)), 0), 0);
    // Every piece is gone: past the viewer.
    for p in &mut f.poses {
        p[2] = 5000.0;
    }
    s.r.set_glass(Some(f));
    let img = s.render_with(&chrome(true));
    assert_eq!(img.get_pixel(800, 350), marked.get_pixel(800, 350));
    assert_ne!(img.get_pixel(400, 350), marked.get_pixel(400, 350));
}

/// The time of a frame on the GPU with every piece loose, against a frame of the whole window.
#[test]
#[ignore = "release measurement: cargo test --release -p inkterm-render --test it -- --ignored --nocapture t_glass::glass_gpu"]
fn glass_gpu() {
    let Some(gpu) = gpu() else { return };
    let mut s = scene(&gpu);
    let mut f = whole(&s.render());
    f.front = 5000.0;
    let mut time = |f: Option<&Frame>| {
        let mut ms: Vec<f64> = (0..60_i16)
            .map(|n| {
                let f = f.cloned().map(|mut f| {
                    for p in &mut f.poses {
                        (p[2], p[3]) = (-f32::from(n), 1.0);
                    }
                    f
                });
                s.r.set_glass(f);
                let t = std::time::Instant::now();
                s.render();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        ms[ms.len() / 2]
    };
    let (bare, broken) = (time(None), time(Some(&f)));
    eprintln!("glass frame: {broken:.2} ms, whole window {bare:.2} ms");
    assert!(broken - bare < 8.0, "{broken:.2} ms");
}
