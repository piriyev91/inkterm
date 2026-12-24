//! The visitors of the dark corner, rendering (FR-VIS-5, 7, 8): goldens of every figure in the
//! default scene, `visitor_cost` (a frame on the CPU, release), `visitor_gpu` (the stroke passes,
//! timestamp queries) and the captures (env `INKTERM_VISITOR_CAPTURES=<dir>`, offscreen only).

#![allow(
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test harness: setup failures must fail the test"
)]

use crate::t_wanderer::{SCALE, Scene, differing, golden, gpu};
use image::RgbaImage;
use inkterm_render::model::look::InkStyle;
use inkterm_render::stroke::VisitorDraw;
use inkterm_render::visitor::Visitor;
use inkterm_render::wanderer::{Anchor, FPS};
use inkterm_render::window::PaneId;

/// The figures the stroke layer draws, each with a telling moment (s).
const FIGURES: [(Visitor, f64); 8] = [
    (Visitor::Astronaut, 8.8),
    (Visitor::Robot, 10.9),
    (Visitor::Ninja, 5.62),
    (Visitor::Duck, 8.0),
    (Visitor::Snail, 5.2),
    (Visitor::Raccoon, 5.5),
    (Visitor::Imp, 10.0),
    (Visitor::Hunter, 6.05),
];

fn scene(gpu: &inkterm_render::gpu::Gpu) -> Scene {
    let mut s = Scene::new(gpu, 1, 80, 24, InkStyle::Seasoned);
    s.set_text(&[]);
    s
}

/// Frame `n` of `v` as the window glue hands it over.
fn draw(v: Visitor, n: u32, anchor: &Anchor) -> VisitorDraw {
    let scale = f64::from(SCALE);
    let f = v.frame(n, anchor).expect("frame");
    let region = v.region_px(scale).expect("region");
    let (origin, size) = f.box_px(scale, region);
    VisitorDraw {
        pane: PaneId(0),
        region,
        origin,
        size,
        draws: f.draws(scale, origin),
        fade: f.fade,
        soft: f.soft_px(scale),
    }
}

/// The right corner of the sheet, 370 x 210 pt.
fn corner(s: &Scene, img: &RgbaImage) -> RgbaImage {
    let a = s.anchor(0);
    let k = f64::from(SCALE);
    let (x, y) = ((a.right - 370.0) * k, (a.bottom - 200.0) * k);
    image::imageops::crop_imm(img, x as u32, y as u32, 760, 420).to_image()
}

#[test]
fn visitor_goldens() {
    if crate::common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut s = scene(&gpu);
    let bare = s.render();
    for (v, t) in FIGURES {
        s.r.set_visitor(draw(v, (t * FPS) as u32, &s.anchor(0)));
        let img = s.render();
        golden(&format!("visitor_{}", v.name()), &corner(&s, &img));
        assert!(differing(&img, &bare, 8) > 2000, "{}", v.name());
        // The fade is the composite's: nothing is left at 0.
        let mut gone = draw(v, (t * FPS) as u32, &s.anchor(0));
        gone.fade = 0.0;
        s.r.set_visitor(gone);
        assert_eq!(differing(&s.render(), &bare, 0), 0, "{} faded", v.name());
        s.r.wanderer_release();
        assert!(!s.r.wanderer_live());
        assert_eq!(differing(&s.render(), &bare, 0), 0, "{} gone", v.name());
    }
}

/// FR-VIS-9: nothing of a new figure is drawn over the actor's place, in any frame.
#[test]
fn visitor_keeps_off_the_actor() {
    let Some(gpu) = gpu() else { return };
    let mut s = scene(&gpu);
    let bare = s.render();
    let a = s.anchor(0);
    let x = ((a.right - 68.0) * f64::from(SCALE)) as u32;
    let edge = |img: &RgbaImage| {
        let (w, h) = (img.width() - x, img.height());
        image::imageops::crop_imm(img, x, 0, w, h).to_image()
    };
    for (v, _) in FIGURES {
        for n in (0..(v.duration() * FPS) as u32).step_by(24) {
            s.r.set_visitor(draw(v, n, &a));
            let img = s.render();
            assert_eq!(
                differing(&edge(&img), &edge(&bare), 0),
                0,
                "{} {n}",
                v.name()
            );
        }
        s.r.wanderer_release();
    }
}

#[test]
fn visitor_captures() {
    let Some(dir) = std::env::var_os("INKTERM_VISITOR_CAPTURES").map(std::path::PathBuf::from)
    else {
        eprintln!("skipped: INKTERM_VISITOR_CAPTURES is not set");
        return;
    };
    let Some(gpu) = gpu() else { return };
    std::fs::create_dir_all(&dir).expect("capture dir");
    let mut s = scene(&gpu);
    for (v, _) in FIGURES {
        const COLS: u32 = 5;
        let mut sheet = RgbaImage::new(760 * COLS, 420 * 4);
        for i in 0..COLS * 4 {
            let t = v.duration() * (f64::from(i) + 0.5) / f64::from(COLS * 4);
            s.r.set_visitor(draw(v, (t * FPS) as u32, &s.anchor(0)));
            let img = s.render();
            let part = corner(&s, &img);
            let (x, y) = (i % COLS * 760, i / COLS * 420);
            image::imageops::replace(&mut sheet, &part, i64::from(x), i64::from(y));
        }
        s.r.wanderer_release();
        sheet
            .save(dir.join(format!("{}.png", v.name())))
            .expect("save");
    }
}

fn stats(mut ms: Vec<f64>) -> (f64, f64) {
    ms.sort_by(f64::total_cmp);
    let mean = ms.iter().sum::<f64>() / ms.len() as f64;
    (mean, ms[ms.len() * 99 / 100])
}

/// FR-VIS-8: pose, flattening and hand-over of a frame, over every frame of every figure.
#[test]
fn visitor_cost() {
    let Some(gpu) = gpu() else { return };
    let mut s = scene(&gpu);
    let a = s.anchor(0);
    for (v, _) in FIGURES {
        let mut ms = Vec::new();
        for round in 0..3 {
            for n in 0..(v.duration() * FPS) as u32 {
                let t = std::time::Instant::now();
                let d = draw(v, n, &a);
                s.r.set_visitor(d);
                if round > 0 {
                    ms.push(t.elapsed().as_secs_f64() * 1e3);
                }
            }
        }
        let (mean, p99) = stats(ms);
        eprintln!(
            "visitor cost {} (2x): mean {mean:.3} ms, p99 {p99:.3} ms",
            v.name()
        );
        if !cfg!(debug_assertions) {
            assert!(mean <= 0.3, "{}: {mean:.3} ms", v.name());
        }
    }
}

/// The GPU time of the stroke passes of every third frame.
#[test]
#[ignore = "release measurement: just bench-visitors"]
fn visitor_gpu() {
    let Some(gpu) = gpu() else { return };
    let mut s = scene(&gpu);
    s.r.time_stroke_passes();
    let a = s.anchor(0);
    for (v, _) in FIGURES {
        let mut ms = Vec::new();
        for n in (0..(v.duration() * FPS) as u32).step_by(3) {
            s.r.set_visitor(draw(v, n, &a));
            s.render();
            if let Some(ns) = s.r.stroke_gpu_ns() {
                ms.push(ns / 1e6);
            }
        }
        assert!(!ms.is_empty(), "no timestamp queries");
        let (mean, p99) = stats(ms);
        eprintln!(
            "visitor gpu {} (2x): mean {mean:.3} ms, p99 {p99:.3} ms",
            v.name()
        );
    }
}
