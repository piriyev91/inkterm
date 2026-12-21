//! The emerald maze shader (docs/specs/maze-game.md): it builds on the Metal device and draws
//! a corridor with emerald walls, a black sky and the gold exit light where they belong.
//! `INKTERM_MAZE_SHOT=<path>` also writes the frame as a PNG for a look by eye.

#![allow(
    clippy::expect_used,
    reason = "test harness: setup failures must fail the test"
)]

use crate::common;

use image::RgbaImage;
use inkterm_render::gpu::{Gpu, Offscreen};
use inkterm_render::maze::{MazeFrame, MazeGpu};

const W: u32 = 256;
const H: u32 = 160;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn gpu() -> Option<Gpu> {
    match Gpu::new(Gpu::instance(), None) {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped: no Metal adapter ({e})");
            None
        }
    }
}

/// 9 x 9 cells, all wall but a corridor along +z at x = 1 (z = 1..=7) with a side opening.
fn corridor() -> Vec<u8> {
    let n = 9;
    let mut t = vec![255u8; n * n];
    for z in 1..=7 {
        t[z * n + 1] = 0;
    }
    t[3 * n + 2] = 0;
    t[3 * n + 3] = 0;
    t
}

fn render(scale: f32) -> Option<RgbaImage> {
    let g = gpu()?;
    let mut maze = MazeGpu::new(&g.device, FORMAT);
    maze.set_maze(&g.device, &g.queue, 9, &corridor());
    let off = Offscreen::new(&g.device, W, H, FORMAT);
    let mut enc = g
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("maze"),
        });
    let frame = MazeFrame {
        eye: [1.5, 0.5, 1.5],
        yaw: 0.0,
        pitch: 0.0,
        exit: [1.5, 0.45, 6.5],
        exit_light: 1.0,
        map: [W as f32 - 40.0, 4.0, 36.0, 2.0],
        veil: 0.0,
    };
    maze.render(
        &g.device,
        &g.queue,
        &mut enc,
        &off.view,
        (W, H),
        scale,
        &frame,
    );
    g.queue.submit([enc.finish()]);
    let bytes = off.read(&g.device, &g.queue).expect("readback");
    let img = RgbaImage::from_raw(W, H, bytes).expect("image");
    if let Ok(path) = std::env::var("INKTERM_MAZE_SHOT") {
        img.save(format!("{path}-{scale}.png")).expect("shot");
    }
    Some(img)
}

fn mean(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> [f32; 3] {
    let mut s = [0.0f32; 3];
    for yy in y..y + h {
        for xx in x..x + w {
            let p = img.get_pixel(xx, yy).0;
            for c in 0..3 {
                s[c] += f32::from(p[c]);
            }
        }
    }
    let k = (w * h) as f32;
    s.map(|v| v / k)
}

#[test]
fn the_maze_shader_builds_and_draws_the_corridor() {
    if common::skip_pixel_goldens() {
        // The pipelines are still built: a shader error fails here too.
        let _ = gpu().map(|g| MazeGpu::new(&g.device, FORMAT));
        return;
    }
    let Some(img) = render(1.0) else {
        return;
    };
    // Sky straight above the corridor: black.
    let sky = mean(&img, W / 2 - 4, 2, 8, 4);
    assert!(sky.iter().all(|&c| c < 20.0), "sky {sky:?}");
    // The exit light at the end of the corridor: a bright warm core (red over blue).
    let exit = mean(&img, W / 2 - 2, H / 2 - 2, 4, 4);
    assert!(
        exit.iter().all(|&c| c > 180.0) && exit[0] > exit[2],
        "exit {exit:?}"
    );
    // The side walls near the eye: emerald (green over red and blue).
    let wall = mean(&img, 6, H / 2 - 4, 8, 8);
    assert!(wall[1] > wall[0] && wall[1] > wall[2], "wall {wall:?}");
}

#[test]
fn the_mini_map_and_the_overlay_are_composited() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(g) = gpu() else {
        return;
    };
    let mut maze = MazeGpu::new(&g.device, FORMAT);
    maze.set_maze(&g.device, &g.queue, 9, &corridor());
    // A half-transparent red square, premultiplied, at the bottom left.
    let mut over = vec![0u8; (W * H * 4) as usize];
    for y in H - 20..H - 4 {
        for x in 4..20 {
            let i = ((y * W + x) * 4) as usize;
            over[i..i + 4].copy_from_slice(&[128, 0, 0, 128]);
        }
    }
    maze.set_overlay(&g.device, &g.queue, (W, H), &over);
    let off = Offscreen::new(&g.device, W, H, FORMAT);
    let mut enc = g
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("maze"),
        });
    let frame = MazeFrame {
        eye: [1.5, 0.5, 1.5],
        yaw: 0.0,
        pitch: 0.0,
        exit: [1.5, 0.45, 6.5],
        exit_light: 1.0,
        map: [W as f32 - 40.0, 4.0, 36.0, 2.0],
        veil: 0.0,
    };
    maze.render(
        &g.device,
        &g.queue,
        &mut enc,
        &off.view,
        (W, H),
        1.0,
        &frame,
    );
    g.queue.submit([enc.finish()]);
    let img = RgbaImage::from_raw(W, H, off.read(&g.device, &g.queue).expect("read")).expect("img");
    // Map: a wall cell (top left corner of the map) is emerald.
    let wall = mean(&img, W - 39, 5, 2, 2);
    assert!(
        wall[1] > wall[0] + 20.0 && wall[1] > wall[2],
        "map wall {wall:?}"
    );
    // Seen from above with +z up (not mirrored against the view): the exit cell (7, 7) of the
    // 9-cell map is gold near the top right, 4 px cells.
    let ex = mean(&img, W - 40 + 29, 4 + 5, 2, 2);
    assert!(ex[0] > 150.0 && ex[0] > ex[2], "map exit {ex:?}");
    // The player at (1.5, 1.5) is a cream dot near the bottom left.
    let me = mean(&img, W - 40 + 5, 4 + 29, 2, 2);
    assert!(me[0] > 150.0 && me[1] > 140.0, "map player {me:?}");
    // The corridor runs up from the player along x = 1: passage (dark) above the dot.
    let up = mean(&img, W - 40 + 5, 4 + 13, 2, 2);
    assert!(up[1] < 40.0, "map corridor {up:?}");
    // The overlay square is red over the dark floor.
    let o = mean(&img, 8, H - 14, 6, 6);
    assert!(o[0] > 100.0 && o[0] > o[1] + 60.0, "overlay {o:?}");
}

fn render_frame(frame: &MazeFrame) -> Option<RgbaImage> {
    let g = gpu()?;
    let mut maze = MazeGpu::new(&g.device, FORMAT);
    maze.set_maze(&g.device, &g.queue, 9, &corridor());
    let off = Offscreen::new(&g.device, W, H, FORMAT);
    let mut enc = g
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("maze"),
        });
    maze.render(&g.device, &g.queue, &mut enc, &off.view, (W, H), 1.0, frame);
    g.queue.submit([enc.finish()]);
    RgbaImage::from_raw(W, H, off.read(&g.device, &g.queue).expect("read"))
}

/// The view's right is +x when facing +z (the map's up): a light in the side opening at +x
/// shows on the right half, so the map (+x right, +z up) is not a mirror image of the view.
#[test]
fn the_view_turns_the_same_way_as_the_map() {
    if common::skip_pixel_goldens() {
        return;
    }
    let frame = MazeFrame {
        eye: [1.5, 0.5, 3.2],
        yaw: 0.6,
        pitch: 0.0,
        exit: [3.5, 0.45, 3.5],
        exit_light: 1.0,
        map: [0.0; 4],
        veil: 0.0,
    };
    let Some(img) = render_frame(&frame) else {
        return;
    };
    let brightest = (0..W)
        .max_by_key(|&x| {
            (H / 2 - 10..H / 2 + 10)
                .map(|y| u32::from(img.get_pixel(x, y).0[0]))
                .sum::<u32>()
        })
        .unwrap_or(0);
    assert!(
        brightest > W / 2 + 40,
        "the light is at column {brightest} of {W}"
    );
}

#[test]
fn a_lower_quality_scale_draws_the_same_scene() {
    if common::skip_pixel_goldens() {
        return;
    }
    let (Some(full), Some(half)) = (render(1.0), render(0.5)) else {
        return;
    };
    let a = mean(&full, W / 2 - 8, H / 2 - 8, 16, 16);
    let b = mean(&half, W / 2 - 8, H / 2 - 8, 16, 16);
    for c in 0..3 {
        assert!((a[c] - b[c]).abs() < 25.0, "{a:?} vs {b:?}");
    }
}

/// Frame cost on this machine (run by hand: `cargo test -p inkterm-render --test it
/// maze_frame_cost -- --ignored --nocapture`): the GPU time of one 2x Retina frame of a
/// 1920 x 1200 px window at each quality scale.
#[test]
#[ignore = "measurement, not a check"]
fn maze_frame_cost() {
    let Some(g) = gpu() else {
        return;
    };
    let (w, h) = (1920, 1200);
    let mut maze = MazeGpu::new(&g.device, FORMAT);
    maze.set_maze(&g.device, &g.queue, 9, &corridor());
    let off = Offscreen::new(&g.device, w, h, FORMAT);
    for scale in inkterm_render::maze::SCALES {
        let mut times = Vec::new();
        for i in 0..12 {
            let mut enc = g
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            let frame = MazeFrame {
                eye: [1.5, 0.5, 1.5],
                yaw: 0.05 * i as f32,
                pitch: 0.0,
                exit: [1.5, 0.45, 6.5],
                exit_light: 1.0,
                map: [0.0; 4],
                veil: 0.0,
            };
            let t = std::time::Instant::now();
            maze.render(
                &g.device,
                &g.queue,
                &mut enc,
                &off.view,
                (w, h),
                scale,
                &frame,
            );
            g.queue.submit([enc.finish()]);
            g.device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
            if i >= 2 {
                times.push(t.elapsed().as_secs_f64() * 1000.0);
            }
        }
        times.sort_by(f64::total_cmp);
        println!(
            "maze frame at scale {scale}: median {:.2} ms",
            times[times.len() / 2]
        );
    }
}
