//! Interactive window (winit 0.30 + wgpu Metal) with live keys.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::RgbaImage;
use inkterm_render::gpu::{Gpu, Offscreen, Renderer};
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::look::{InkStyle, Preset};
use inkterm_render::model::palette::ColorMode;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey, SmolStr};
use winit::window::{Window, WindowId};

use crate::fonts;
use crate::headless::{FONT_SIZE_PT, save};
use crate::state::Proto;

/// Flicker frames are capped at 30 fps (SPEC 3.3).
const FLICKER_FRAME: Duration = Duration::from_millis(33);

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,
    geo: Geometry,
}

struct App {
    proto: Proto,
    gfx: Option<Gfx>,
    content_dirty: bool,
    last_frame: Instant,
    shots: u32,
    error: Option<String>,
    occluded: bool,
    /// Scripted keys (`--keys`), replayed once after start-up.
    script: Vec<String>,
}

pub fn run(proto: Proto, script: Vec<String>) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let mut app = App {
        proto,
        gfx: None,
        content_dirty: true,
        last_frame: Instant::now(),
        shots: 0,
        error: None,
        occluded: false,
        script,
    };
    print_help();
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    app.error.map_or(Ok(()), Err)
}

fn print_help() {
    println!(
        "keys: arrows/Home/End move cursor | 1-4 ink style | T theme | P plain | F flicker | L lamp | R reading mode\n      \
         0 preset spec/ref | F1/F2 font | S screenshot | M dump params.toml | Esc quit\n      \
         decrease/increase: [ ] coverage | -/= brightness | ,/. warmth | ;/' half_angle | z/x drop | c/v core_radius\n      \
         b/n band_height | q/w ambient | j/k vignette | u/i edge | y/o tail | g/h spill | 5/6 follow_ms"
    );
}

impl App {
    fn init(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let attrs = Window::default_attributes()
            .with_title("Inkterm look prototype")
            .with_inner_size(winit::dpi::LogicalSize::new(960.0, 640.0));
        let window = Arc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        let instance = Gpu::instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let gpu = Gpu::new(instance, Some(&surface)).map_err(|e| e.to_string())?;
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| *f == wgpu::TextureFormat::Bgra8Unorm)
            .or_else(|| caps.formats.first().copied())
            .ok_or("surface has no formats")?;
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::default(),
        };
        surface.configure(&gpu.device, &config);
        let scale = window.scale_factor() as f32;
        let family = fonts::load(self.proto.font_idx)?;
        let renderer =
            Renderer::new(&gpu, format, &family, FONT_SIZE_PT, scale).map_err(|e| e.to_string())?;
        let m = renderer.cell_metrics();
        let geo = Geometry::fit(config.width, config.height, scale, m.cell_w, m.cell_h);
        self.proto.layout(&geo, false);
        self.proto.snap(&geo);
        println!("adapter: {}", gpu.adapter.get_info().name);
        self.gfx = Some(Gfx {
            window,
            surface,
            config,
            gpu,
            renderer,
            geo,
        });
        self.content_dirty = true;
        self.report();
        Ok(())
    }

    fn report(&self) {
        if let Some(g) = &self.gfx {
            println!("{}", self.proto.describe(g.renderer.font_family()));
        }
    }

    fn relayout(&mut self) {
        let Some(g) = &mut self.gfx else { return };
        let scale = g.window.scale_factor() as f32;
        let m = g.renderer.cell_metrics();
        g.geo = Geometry::fit(g.config.width, g.config.height, scale, m.cell_w, m.cell_h);
        self.proto.layout(&g.geo, true);
        self.content_dirty = true;
    }

    fn set_font(&mut self, idx: usize) {
        let Some(g) = &mut self.gfx else { return };
        let scale = g.window.scale_factor() as f32;
        match fonts::load(idx).and_then(|f| {
            g.renderer
                .set_font(&f, FONT_SIZE_PT, scale)
                .map_err(|e| e.to_string())
        }) {
            Ok(()) => self.proto.font_idx = idx,
            Err(e) => eprintln!("font: {e}"),
        }
        self.relayout();
    }

    fn key(&mut self, key: &Key) {
        let Some(geo) = self.gfx.as_ref().map(|g| g.geo) else {
            return;
        };
        let p = &mut self.proto;
        let (c, r) = p.cursor;
        match key {
            Key::Named(NamedKey::ArrowLeft) => p.move_cursor(&geo, c.saturating_sub(1), r),
            Key::Named(NamedKey::ArrowRight) => p.move_cursor(&geo, c + 1, r),
            Key::Named(NamedKey::ArrowUp) => p.move_cursor(&geo, c, r.saturating_sub(1)),
            Key::Named(NamedKey::ArrowDown) => p.move_cursor(&geo, c, r + 1),
            Key::Named(NamedKey::Home) => p.move_cursor(&geo, 0, 0),
            Key::Named(NamedKey::End) => p.move_cursor(&geo, geo.cols - 1, geo.rows - 1),
            Key::Named(NamedKey::F1) => {
                let n = fonts::CANDIDATES.len();
                self.set_font((self.proto.font_idx + n - 1) % n);
                self.report();
                return;
            }
            Key::Named(NamedKey::F2) => {
                self.set_font((self.proto.font_idx + 1) % fonts::CANDIDATES.len());
                self.report();
                return;
            }
            Key::Character(s) => match s.as_str() {
                "1" | "2" | "3" | "4" => {
                    let i = s.parse::<usize>().unwrap_or(2) - 1;
                    p.set_style(InkStyle::ALL[i.min(3)]);
                }
                "t" | "T" => p.toggle_theme(),
                "p" | "P" => {
                    p.look.plain = !p.look.plain;
                }
                "f" | "F" => p.look.flicker_on = !p.look.flicker_on,
                "l" | "L" => p.toggle_lamp(),
                "r" | "R" => p.reading = !p.reading,
                "[" => p.look.lamp.coverage -= 0.05,
                "]" => p.look.lamp.coverage += 0.05,
                "-" => p.look.lamp.brightness -= 0.05,
                "=" | "+" => p.look.lamp.brightness += 0.05,
                "," => p.look.lamp.warmth -= 0.05,
                "." => p.look.lamp.warmth += 0.05,
                ";" => p.look.lamp.half_angle -= 2.0,
                "'" => p.look.lamp.half_angle += 2.0,
                "z" => p.look.lamp.drop -= 0.25,
                "x" => p.look.lamp.drop += 0.25,
                "c" => p.look.lamp.core_radius -= 0.25,
                "v" => p.look.lamp.core_radius += 0.25,
                "b" => p.look.lamp.band_height -= 0.1,
                "n" => p.look.lamp.band_height += 0.1,
                "q" => p.look.lamp.ambient -= 0.01,
                "w" => p.look.lamp.ambient += 0.01,
                "j" => p.adjust_vignette(-0.05),
                "k" => p.adjust_vignette(0.05),
                "u" => p.look.lamp.edge -= 1.0,
                "i" => p.look.lamp.edge += 1.0,
                "y" => p.look.lamp.tail -= 0.05,
                "o" => p.look.lamp.tail += 0.05,
                "g" => p.look.lamp.spill -= 0.01,
                "h" => p.look.lamp.spill += 0.01,
                "5" => p.look.lamp.follow_ms -= 20.0,
                "6" => p.look.lamp.follow_ms += 20.0,
                "0" => {
                    let next = match p.preset {
                        Preset::Spec => Preset::Ref,
                        Preset::Ref => Preset::Spec,
                    };
                    p.set_preset(next);
                }
                "m" | "M" => {
                    self.dump_params();
                    return;
                }
                "s" | "S" => {
                    self.screenshot();
                    return;
                }
                _ => return,
            },
            _ => return,
        }
        p.look.lamp.clamp();
        p.apply_cursor();
        // The cursor glyph is part of pass A content.
        self.content_dirty = true;
        self.report();
        if let Some(g) = &self.gfx {
            g.window.request_redraw();
        }
    }

    fn shots_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/proto-shots")
    }

    /// Prints the parameters as a TOML snippet and writes `target/proto-shots/params.toml`.
    fn dump_params(&self) {
        let Some(g) = &self.gfx else { return };
        let toml = self.proto.to_toml(g.renderer.font_family());
        println!("{toml}");
        let dir = Self::shots_dir();
        let path = dir.join("params.toml");
        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &toml)) {
            Ok(()) => println!("wrote {}", path.display()),
            Err(e) => eprintln!("params.toml: {e}"),
        }
    }

    fn screenshot(&mut self) {
        let Some(g) = &mut self.gfx else { return };
        let off = Offscreen::new(
            &g.gpu.device,
            g.geo.window_w,
            g.geo.window_h,
            g.config.format,
        );
        let frame = self.proto.frame(&g.geo, false);
        g.renderer.render(&off.view, &frame);
        let result = off
            .read(&g.gpu.device, &g.gpu.queue)
            .map_err(|e| e.to_string())
            .and_then(|mut bytes| {
                if g.config.format == wgpu::TextureFormat::Bgra8Unorm {
                    for px in bytes.as_chunks_mut::<4>().0 {
                        px.swap(0, 2);
                    }
                }
                let img =
                    RgbaImage::from_raw(g.geo.window_w, g.geo.window_h, bytes).ok_or("bad size")?;
                self.shots += 1;
                let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/proto-shots")
                    .join(format!("shot-{}-{:03}.png", std::process::id(), self.shots));
                save(&img, &path).map(|()| path)
            });
        match result {
            Ok(p) => println!("saved {}", p.display()),
            Err(e) => eprintln!("screenshot failed: {e}"),
        }
    }

    fn redraw(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let Some(g) = &mut self.gfx else { return };
        let moving = self.proto.step(&g.geo, dt);
        if self.proto.update_map(&g.geo) {
            g.renderer.upload_ink_map(&self.proto.map);
        }
        if self.content_dirty {
            let eff = self.proto.look.effective();
            g.renderer
                .set_content(&self.proto.screen, &g.geo, &eff, ColorMode::Ink);
            self.content_dirty = false;
        }
        let tex = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                g.surface.configure(&g.gpu.device, &g.config);
                g.window.request_redraw();
                return;
            }
            _ => return,
        };
        let view = tex
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let frame = self.proto.frame(&g.geo, true);
        g.renderer.render(&view, &frame);
        g.window.pre_present_notify();
        g.gpu.queue.present(tex);
        if moving {
            g.window.request_redraw();
        }
    }
}

fn parse_key(name: &str) -> Key {
    match name {
        "Left" => Key::Named(NamedKey::ArrowLeft),
        "Right" => Key::Named(NamedKey::ArrowRight),
        "Up" => Key::Named(NamedKey::ArrowUp),
        "Down" => Key::Named(NamedKey::ArrowDown),
        "Home" => Key::Named(NamedKey::Home),
        "End" => Key::Named(NamedKey::End),
        "F1" => Key::Named(NamedKey::F1),
        "F2" => Key::Named(NamedKey::F2),
        "Esc" => Key::Named(NamedKey::Escape),
        "comma" => Key::Character(SmolStr::new(",")),
        other => Key::Character(SmolStr::new(other)),
    }
}

impl App {
    /// Replays `--keys` through the same handler as real key presses, rendering a frame
    /// after each key (with 50 ms of animation time), so the key paths can be exercised
    /// without a person at the keyboard.
    fn replay(&mut self, el: &ActiveEventLoop) {
        for name in std::mem::take(&mut self.script) {
            let key = parse_key(&name);
            if key == Key::Named(NamedKey::Escape) {
                el.exit();
                return;
            }
            println!("key {name}");
            self.key(&key);
            for _ in 0..3 {
                let now = Instant::now();
                self.last_frame = now.checked_sub(Duration::from_millis(17)).unwrap_or(now);
                self.redraw();
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_none() {
            if let Err(e) = self.init(el) {
                self.error = Some(e);
                el.exit();
                return;
            }
            self.replay(el);
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Occluded(o) => self.occluded = o,
            WindowEvent::Resized(PhysicalSize { width, height }) => {
                if let Some(g) = &mut self.gfx {
                    g.config.width = width.max(1);
                    g.config.height = height.max(1);
                    g.surface.configure(&g.gpu.device, &g.config);
                }
                self.relayout();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let idx = self.proto.font_idx;
                self.set_font(idx);
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                if logical_key == Key::Named(NamedKey::Escape) {
                    el.exit();
                } else {
                    self.key(&logical_key);
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // Flicker needs frames at <= 30 fps; nothing else animates when settled. No frames
        // while occluded (SPEC 3.11).
        let flicker = self.proto.look.effective().flicker_amp > 0.0;
        if flicker && !self.occluded {
            let next = self.last_frame + FLICKER_FRAME;
            if Instant::now() >= next
                && let Some(g) = &self.gfx
            {
                g.window.request_redraw();
            }
            el.set_control_flow(ControlFlow::WaitUntil(next));
        } else {
            el.set_control_flow(ControlFlow::Wait);
        }
    }
}
