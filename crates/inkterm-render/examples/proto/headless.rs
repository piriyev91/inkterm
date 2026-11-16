//! Offscreen rendering to PNG, font comparison, reference comparison and the pass timing
//! benchmark. No window is created.

use std::path::Path;
use std::time::Instant;

use image::{Rgba, RgbaImage, imageops};
use inkterm_render::gpu::{Gpu, Offscreen, Renderer};
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::palette::ColorMode;
use inkterm_render::text::LINE_HEIGHT;

use crate::fonts;
use crate::state::Proto;

pub const FONT_SIZE_PT: f32 = 15.0;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub struct Headless {
    gpu: Gpu,
    renderer: Renderer,
    scale: f32,
}

impl Headless {
    pub fn new(font_idx: usize, scale: f32) -> Result<Self, String> {
        let gpu = Gpu::new(Gpu::instance(), None).map_err(|e| e.to_string())?;
        let family = fonts::load(font_idx)?;
        let renderer =
            Renderer::new(&gpu, FORMAT, &family, FONT_SIZE_PT, scale).map_err(|e| e.to_string())?;
        Ok(Self {
            gpu,
            renderer,
            scale,
        })
    }

    pub fn geometry(&self, cols: u32, rows: u32) -> Geometry {
        let m = self.renderer.cell_metrics();
        let (w, h) = Geometry::window_for_grid(cols, rows, self.scale, m.cell_w, m.cell_h);
        Geometry::fit(w, h, self.scale, m.cell_w, m.cell_h)
    }

    /// Lays out, snaps the lamp to the cursor and renders one still frame (flicker frozen).
    pub fn render(
        &mut self,
        proto: &mut Proto,
        cols: u32,
        rows: u32,
        keep_cursor: bool,
    ) -> Result<RgbaImage, String> {
        let geo = self.geometry(cols, rows);
        proto.layout(&geo, keep_cursor);
        proto.snap(&geo);
        proto.update_map(&geo);
        self.renderer.upload_ink_map(&proto.map);
        let eff = proto.look.effective();
        self.renderer
            .set_content(&proto.screen, &geo, &eff, ColorMode::Ink);
        let off = Offscreen::new(self.renderer.device(), geo.window_w, geo.window_h, FORMAT);
        let frame = proto.frame(&geo, false);
        self.renderer.render(&off.view, &frame);
        let bytes = off
            .read(self.renderer.device(), self.renderer.queue())
            .map_err(|e| e.to_string())?;
        RgbaImage::from_raw(geo.window_w, geo.window_h, bytes)
            .ok_or_else(|| "bad readback size".to_owned())
    }

    /// Pass timings at the configured scale: lamp-only frames (map update + upload + pass B)
    /// and full redraws (instance rebuild + pass A + pass B). Prints a Markdown table.
    pub fn bench(&mut self, proto: &mut Proto, cols: u32, rows: u32, frames: usize) {
        let geo = self.geometry(cols, rows);
        proto.layout(&geo, false);
        proto.snap(&geo);
        let eff = proto.look.effective();
        let off = Offscreen::new(self.renderer.device(), geo.window_w, geo.window_h, FORMAT);
        self.renderer
            .set_content(&proto.screen, &geo, &eff, ColorMode::Ink);
        proto.update_map(&geo);
        self.renderer.upload_ink_map(&proto.map);
        self.renderer.render(&off.view, &proto.frame(&geo, true));
        let _ = self.renderer.read_gpu_times(true);

        let mut lamp_cpu = Vec::new();
        let mut lamp_map = Vec::new();
        let mut lamp_gpu = Vec::new();
        for i in 0..frames {
            // Sweep the cursor along its row so the lamp moves every frame.
            let col = (i as u32 * 2) % geo.cols;
            proto.cursor.0 = col;
            proto.apply_cursor();
            let t0 = Instant::now();
            proto.step(&geo, 1.0 / 60.0);
            proto.update_map(&geo);
            self.renderer.upload_ink_map(&proto.map);
            let map_us = t0.elapsed().as_secs_f64() * 1e6;
            let timing = self.renderer.render(&off.view, &proto.frame(&geo, true));
            lamp_cpu.push(map_us + timing.cpu_pass_b_us);
            lamp_map.push(map_us);
            if let Some((_, Some(b))) = self.renderer.read_gpu_times(false) {
                lamp_gpu.push(b / 1000.0);
            }
        }
        let mut full_cpu = Vec::new();
        let mut full_gpu = Vec::new();
        for _ in 0..frames {
            let t0 = Instant::now();
            self.renderer
                .set_content(&proto.screen, &geo, &eff, ColorMode::Ink);
            let build_us = t0.elapsed().as_secs_f64() * 1e6;
            let timing = self.renderer.render(&off.view, &proto.frame(&geo, true));
            full_cpu.push(build_us + timing.cpu_pass_a_us + timing.cpu_pass_b_us);
            if let Some((Some(a), b)) = self.renderer.read_gpu_times(true) {
                // Pass B's own span is unreliable on this GPU (see gpu.rs); count pass A only
                // when B is missing, and say so in docs/PERF.md.
                full_gpu.push((a + b.unwrap_or(0.0)) / 1000.0);
            }
        }
        // Throughput: back-to-back frames, then wait for the GPU. An upper bound on GPU time per
        // frame when the timestamps are unusable (it includes CPU submission).
        let throughput = |h: &mut Self, proto: &mut Proto, full: bool| -> f64 {
            let t0 = Instant::now();
            for i in 0..frames {
                proto.cursor.0 = (i as u32 * 2) % geo.cols;
                proto.apply_cursor();
                proto.step(&geo, 1.0 / 60.0);
                proto.update_map(&geo);
                h.renderer.upload_ink_map(&proto.map);
                if full {
                    h.renderer
                        .set_content(&proto.screen, &geo, &eff, ColorMode::Ink);
                }
                h.renderer.render(&off.view, &proto.frame(&geo, true));
            }
            let _ = h
                .renderer
                .device()
                .poll(wgpu::PollType::wait_indefinitely());
            t0.elapsed().as_secs_f64() * 1000.0 / frames as f64
        };
        let tp_lamp = throughput(self, proto, false);
        let tp_full = throughput(self, proto, true);
        let stats = |v: &mut Vec<f64>| -> String {
            if v.is_empty() {
                return "n/a".to_owned();
            }
            v.sort_by(f64::total_cmp);
            let med = v[v.len() / 2];
            let p95 = v[(v.len() * 95 / 100).min(v.len() - 1)];
            format!("{:.3} / {:.3}", med / 1000.0, p95 / 1000.0)
        };
        println!(
            "| {cols}x{rows} @{}x ({}x{} px) | {} | {} | {} | {tp_lamp:.3} | {} | {} | {tp_full:.3} |",
            self.scale,
            geo.window_w,
            geo.window_h,
            stats(&mut lamp_cpu),
            stats(&mut lamp_map),
            stats(&mut lamp_gpu),
            stats(&mut full_cpu),
            stats(&mut full_gpu),
        );
    }

    pub fn adapter_info(&self) -> String {
        let i = self.gpu.adapter.get_info();
        format!(
            "{} ({:?}), timestamps: {}",
            i.name, i.backend, self.gpu.timestamps
        )
    }
}

pub fn save(img: &RgbaImage, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    img.save(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Renders every font candidate with the same scene and tiles them 2x2.
pub fn fonts_side_by_side(
    base: &Proto,
    scale: f32,
    cols: u32,
    rows: u32,
    out: &Path,
) -> Result<(), String> {
    let mut tiles = Vec::new();
    for (i, c) in fonts::CANDIDATES.iter().enumerate() {
        let mut h = Headless::new(i, scale)?;
        let mut p = Proto::new();
        p.look = base.look;
        p.title = Some(format!(
            "# font: {} ({} pt, line height {LINE_HEIGHT}) - the quick brown fox jumps over the lazy dog 0O1lI",
            c.name, FONT_SIZE_PT
        ));
        tiles.push(h.render(&mut p, cols, rows, false)?);
    }
    let (tw, th) = (
        tiles.iter().map(RgbaImage::width).max().unwrap_or(1),
        tiles.iter().map(RgbaImage::height).max().unwrap_or(1),
    );
    let gap = 16;
    let mut out_img = RgbaImage::from_pixel(tw * 2 + gap, th * 2 + gap, Rgba([10, 8, 7, 255]));
    for (i, t) in tiles.iter().enumerate() {
        let x = (i as u32 % 2) * (tw + gap);
        let y = (i as u32 / 2) * (th + gap);
        imageops::overlay(&mut out_img, t, i64::from(x), i64::from(y));
    }
    save(&out_img, out)
}

/// Places the reference screenshot and the prototype images side by side at a common height
/// (reference first, then the prototype images in order).
pub fn compare(protos: &[RgbaImage], reference: &Path, out: &Path) -> Result<(), String> {
    let r = image::open(reference)
        .map_err(|e| format!("{}: {e}", reference.display()))?
        .to_rgba8();
    let h = 1000u32;
    let scale_to = |img: &RgbaImage| {
        let w = (img.width() as f32 * h as f32 / img.height() as f32).round() as u32;
        imageops::resize(img, w.max(1), h, imageops::FilterType::Lanczos3)
    };
    let mut parts = vec![scale_to(&r)];
    parts.extend(protos.iter().map(scale_to));
    let gap = 24;
    let width = parts.iter().map(RgbaImage::width).sum::<u32>() + gap * (parts.len() as u32 - 1);
    let mut img = RgbaImage::from_pixel(width, h, Rgba([10, 8, 7, 255]));
    let mut x = 0;
    for part in &parts {
        imageops::overlay(&mut img, part, i64::from(x), 0);
        x += part.width() + gap;
    }
    save(&img, out)
}
