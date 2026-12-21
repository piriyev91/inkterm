//! The Games window (docs/specs/maze-game.md, D340-D342): the emerald maze in its own winit
//! window with its own GPU device, surface and display link. Screens: Levels (the picker over
//! the turning maze), Play (HUD, mini map) and Done; Play pauses when the window loses focus or
//! is hidden. `App` routes the window's events and display link ticks here.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use inkterm_macos::display_link::DisplayLink;
use inkterm_render::gpu::{Gpu, Offscreen};
use inkterm_render::maze::{MazeFrame, MazeGpu, Quality, TARGET_MS};
use inkterm_render::maze_overlay::{Painter, Px, Rgba, Size};
use inkterm_render::text::bundled_family;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{CursorIcon, Window, WindowId};

use crate::app::UserEvent;
use crate::maze::{self, Held, LEVELS, Play, Progress};

/// Window title.
const TITLE: &str = "Games";
/// First size and smallest size of the window (pt).
const FIRST_PT: (f64, f64) = (960.0, 640.0);
const MIN_PT: (f64, f64) = (640.0, 420.0);
/// Colours of the menus (sRGB).
const GOLD: u32 = 0xE8_B4_5A;
const CREAM: u32 = 0xE6_DA_C6;
const PANEL: u32 = 0x1E_18_15;
const EMERALD: u32 = 0x2F_A6_6B;
/// Level tiles: size, gap and columns (pt).
const TILE: (f32, f32) = (96.0, 64.0);
const TILE_GAP: f32 = 12.0;
const COLS: u8 = 5;
/// Done screen buttons (pt).
const BUTTON: (f32, f32) = (132.0, 34.0);
const BUTTON_GAP: f32 = 16.0;
/// Mini map side and inset (pt).
const MAP_PT: f32 = 120.0;
const MAP_INSET_PT: f32 = 12.0;
/// The controls hint shows for this long at the start of a level (s).
const HINT_SECS: f32 = 6.0;
/// The Levels backdrop turns this fast (rad/s).
const BACKDROP_TURN: f32 = 0.15;
/// Display link ticks sooner than this after the last frame are skipped (60 frames a second
/// on faster screens).
const MIN_GAP: Duration = Duration::from_micros((TARGET_MS * 1000.0) as u64 - 2000);

/// What the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Levels,
    Play,
    Done { ms: u32, best: bool },
}

/// A clickable part of a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Tile(u8),
    Next,
    Levels,
}

/// What an input asks of the window's owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Keep,
    Close,
}

/// The movement keys held.
#[allow(clippy::struct_excessive_bools, reason = "four independent keys")]
#[derive(Debug, Clone, Copy, Default)]
struct Keys {
    fwd: bool,
    back: bool,
    left: bool,
    right: bool,
}

impl Keys {
    fn held(self) -> Held {
        Held {
            walk: i8::from(self.fwd) - i8::from(self.back),
            turn: i8::from(self.right) - i8::from(self.left),
        }
    }
}

/// The Games window.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent window states: focus, occlusion, pause, map"
)]
pub(crate) struct GamesWin {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    gpu: Gpu,
    config: wgpu::SurfaceConfiguration,
    maze_gpu: MazeGpu,
    painter: Painter,
    link: Option<DisplayLink>,
    quality: Quality,
    screen: Screen,
    progress: Progress,
    /// Where progress is saved; `None` never saves (automation).
    path: Option<PathBuf>,
    play: Play,
    /// The level whose maze the GPU holds (0: none).
    loaded: u8,
    keys: Keys,
    drag: Option<PhysicalPosition<f64>>,
    cursor: PhysicalPosition<f64>,
    hover: Option<Hit>,
    modifiers: ModifiersState,
    focused: bool,
    occluded: bool,
    /// Opened hidden (automation): never shown, so hiding does not pause.
    hidden: bool,
    paused: bool,
    show_map: bool,
    /// The Levels backdrop's view direction.
    spin: f32,
    /// Start of the last frame while frames run.
    last: Option<Instant>,
    /// What the overlay shows now; a change repaints it.
    overlay_key: Option<String>,
}

impl std::fmt::Debug for GamesWin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GamesWin")
            .field("screen", &self.screen)
            .field("level", &self.play.level())
            .finish_non_exhaustive()
    }
}

/// Where `--shot-after PATH` writes the Games window: `-games` before the extension.
pub(crate) fn shot_path(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = match path.extension() {
        Some(e) => format!("{stem}-games.{}", e.to_string_lossy()),
        None => format!("{stem}-games"),
    };
    path.with_file_name(name)
}

/// The progress file: `games.json` next to the session file.
pub(crate) fn progress_path() -> Option<PathBuf> {
    crate::layout::session::default_path().map(|p| p.with_file_name("games.json"))
}

impl GamesWin {
    /// Opens the window centred on the screen of `near`; `hidden` keeps it off screen
    /// (automation); `save` says whether progress is written.
    pub(crate) fn open(
        el: &ActiveEventLoop,
        proxy: &EventLoopProxy<UserEvent>,
        near: Option<&Window>,
        hidden: bool,
        save: bool,
    ) -> Result<Self, String> {
        let mut attrs = Window::default_attributes()
            .with_title(TITLE)
            .with_inner_size(LogicalSize::new(FIRST_PT.0, FIRST_PT.1))
            .with_min_inner_size(LogicalSize::new(MIN_PT.0, MIN_PT.1))
            .with_visible(!hidden);
        if let Some(m) = near.and_then(Window::current_monitor) {
            let k = m.scale_factor();
            let (w, h) = (FIRST_PT.0 * k, FIRST_PT.1 * k);
            let (mw, mh) = (f64::from(m.size().width), f64::from(m.size().height));
            attrs = attrs.with_position(PhysicalPosition::new(
                f64::from(m.position().x) + ((mw - w) / 2.0).max(0.0),
                f64::from(m.position().y) + ((mh - h) / 2.0).max(0.0),
            ));
        }
        let window = Arc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        let scale = window.scale_factor() as f32;
        let painter = Painter::new(&bundled_family(), scale).map_err(|e| e.to_string())?;
        let instance = Gpu::instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let gpu = Gpu::new(instance, Some(&surface)).map_err(|e| e.to_string())?;
        gpu.device.on_uncaptured_error(Arc::new(|e| {
            tracing::error!("wgpu (games): {e}");
        }));
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| *f == wgpu::TextureFormat::Bgra8Unorm)
            .or_else(|| caps.formats.first().copied())
            .ok_or("surface has no formats")?;
        let size = window.inner_size();
        let (width, height) = crate::win::clamp_surface(
            size.width,
            size.height,
            gpu.device.limits().max_texture_dimension_2d,
        );
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
                wgpu::CompositeAlphaMode::Opaque
            } else {
                caps.alpha_modes
                    .first()
                    .copied()
                    .unwrap_or(wgpu::CompositeAlphaMode::Auto)
            },
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::default(),
        };
        surface.configure(&gpu.device, &config);
        let maze_gpu = MazeGpu::new(&gpu.device, format);
        let link = display_link(&window, proxy);
        let path = if save { progress_path() } else { None };
        let progress = path.as_deref().map(Progress::load).unwrap_or_default();
        let play = Play::new(progress.unlocked);
        let spin = play.yaw();
        let mut g = Self {
            window,
            surface,
            gpu,
            config,
            maze_gpu,
            painter,
            link,
            quality: Quality::default(),
            screen: Screen::Levels,
            progress,
            path,
            play,
            loaded: 0,
            keys: Keys::default(),
            drag: None,
            cursor: PhysicalPosition::new(0.0, 0.0),
            hover: None,
            modifiers: ModifiersState::empty(),
            focused: !hidden,
            occluded: hidden,
            hidden,
            paused: false,
            show_map: true,
            spin,
            last: None,
            overlay_key: None,
        };
        g.load_maze();
        g.sync_link();
        g.window.request_redraw();
        Ok(g)
    }

    /// The winit window.
    pub(crate) fn window(&self) -> &Window {
        &self.window
    }

    /// The window's id.
    pub(crate) fn id(&self) -> WindowId {
        self.window.id()
    }

    /// Brings the window to the front.
    pub(crate) fn focus(&self) {
        self.window.set_visible(true);
        self.window.focus_window();
    }

    /// Starts `level` at once (the demo hook, which never saves), looking along `yaw` when
    /// given.
    #[cfg(feature = "e2e-hooks")]
    pub(crate) fn start_at(&mut self, level: u8, yaw: Option<f32>) {
        self.progress.unlocked = self.progress.unlocked.max(level.clamp(1, LEVELS));
        self.start(level);
        if let Some(y) = yaw {
            self.play.look((y - self.play.yaw()) / maze::DRAG_YAW, 0.0);
        }
    }

    /// A window event; `Close` asks the owner to drop the window.
    pub(crate) fn event(&mut self, event: WindowEvent) -> Outcome {
        match event {
            WindowEvent::CloseRequested => return Outcome::Close,
            WindowEvent::RedrawRequested => self.frame(false),
            WindowEvent::Resized(size) => self.resized(size),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Err(e) = self.painter.set_scale(scale_factor as f32) {
                    tracing::error!("games font: {e}");
                }
                self.resized(self.window.inner_size());
            }
            WindowEvent::Focused(f) => {
                self.focused = f;
                if !f && !self.hidden {
                    self.drop_input();
                }
                self.sync_link();
                self.window.request_redraw();
            }
            WindowEvent::Occluded(o) => {
                self.occluded = o;
                if o && !self.hidden {
                    self.drop_input();
                }
                self.sync_link();
                if !o {
                    self.window.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } => return self.key(&event),
            WindowEvent::MouseInput { state, button, .. } => return self.mouse(state, button),
            WindowEvent::CursorMoved { position, .. } => self.moved(position),
            WindowEvent::CursorLeft { .. } if self.hover.is_some() => {
                self.hover = None;
                self.window.request_redraw();
            }
            _ => {}
        }
        Outcome::Keep
    }

    /// A tick of the display link.
    pub(crate) fn tick(&mut self) {
        self.frame(true);
    }

    /// Draws one frame offscreen into a PNG at `path` (`--shot-after`).
    pub(crate) fn shot(&mut self, path: &Path) -> Result<(), String> {
        self.paint_overlay();
        let (w, h) = (self.config.width, self.config.height);
        let off = Offscreen::new(&self.gpu.device, w, h, self.config.format);
        let mut enc = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("games_shot"),
            });
        let frame = self.maze_frame();
        self.maze_gpu.render(
            &self.gpu.device,
            &self.gpu.queue,
            &mut enc,
            &off.view,
            (w, h),
            self.quality.scale(),
            &frame,
        );
        self.gpu.queue.submit([enc.finish()]);
        let mut bytes = off
            .read(&self.gpu.device, &self.gpu.queue)
            .map_err(|e| e.to_string())?;
        if matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for p in bytes.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
        }
        let img = image::RgbaImage::from_raw(w, h, bytes).ok_or("bad image size")?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        img.save(path).map_err(|e| e.to_string())
    }

    // ---- state ----

    fn running(&self) -> bool {
        self.focused
            && !self.occluded
            && match self.screen {
                Screen::Levels => true,
                Screen::Play => !self.paused,
                Screen::Done { .. } => false,
            }
    }

    fn sync_link(&mut self) {
        let on = self.running();
        if !on {
            self.last = None;
        }
        match &self.link {
            Some(l) => l.set_running(on),
            None if on => self.window.request_redraw(),
            None => {}
        }
    }

    fn drop_input(&mut self) {
        self.keys = Keys::default();
        self.drag = None;
        if self.screen == Screen::Play {
            self.paused = true;
        }
    }

    fn load_maze(&mut self) {
        if self.loaded == self.play.level() {
            return;
        }
        let m = self.play.maze();
        self.maze_gpu.set_maze(
            &self.gpu.device,
            &self.gpu.queue,
            m.size() as u32,
            &m.texels(),
        );
        self.loaded = self.play.level();
    }

    fn start(&mut self, level: u8) {
        if !self.progress.open(level) {
            return;
        }
        self.play = Play::new(level);
        self.load_maze();
        self.screen = Screen::Play;
        self.paused = false;
        self.keys = Keys::default();
        self.drag = None;
        self.hover = None;
        self.last = None;
        self.sync_link();
        self.window.request_redraw();
    }

    fn show_levels(&mut self) {
        self.play = Play::new(self.play.level());
        self.spin = self.play.yaw();
        self.screen = Screen::Levels;
        self.paused = false;
        self.keys = Keys::default();
        self.drag = None;
        self.hover = None;
        self.sync_link();
        self.window.request_redraw();
    }

    fn finish(&mut self, ms: u32) {
        let level = self.play.level();
        let best = self.progress.record(level, ms);
        if let Some(path) = &self.path
            && let Err(e) = self.progress.save(path)
        {
            tracing::warn!("games progress: {e}");
        }
        self.screen = Screen::Done { ms, best };
        self.keys = Keys::default();
        self.drag = None;
        self.sync_link();
    }

    fn resized(&mut self, size: PhysicalSize<u32>) {
        let (w, h) = crate::win::clamp_surface(
            size.width,
            size.height,
            self.gpu.device.limits().max_texture_dimension_2d,
        );
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&self.gpu.device, &self.config);
        self.overlay_key = None;
        self.window.request_redraw();
    }

    // ---- input ----

    fn key(&mut self, event: &KeyEvent) -> Outcome {
        let PhysicalKey::Code(code) = event.physical_key else {
            return Outcome::Keep;
        };
        let down = event.state == ElementState::Pressed;
        let slot = match code {
            KeyCode::KeyW | KeyCode::ArrowUp => Some(&mut self.keys.fwd),
            KeyCode::KeyS | KeyCode::ArrowDown => Some(&mut self.keys.back),
            KeyCode::KeyA | KeyCode::ArrowLeft => Some(&mut self.keys.left),
            KeyCode::KeyD | KeyCode::ArrowRight => Some(&mut self.keys.right),
            _ => None,
        };
        if !down {
            if let Some(s) = slot {
                *s = false;
            }
            return Outcome::Keep;
        }
        if self.modifiers.super_key() {
            // Cmd+W closes (also when the menu does not take it); other chords are the menu's.
            return if code == KeyCode::KeyW && !event.repeat {
                Outcome::Close
            } else {
                Outcome::Keep
            };
        }
        if self.screen == Screen::Play && self.paused {
            if !event.repeat {
                self.resume();
            }
            return Outcome::Keep;
        }
        if self.screen == Screen::Play
            && let Some(s) = slot
        {
            *s = true;
            return Outcome::Keep;
        }
        if event.repeat {
            return Outcome::Keep;
        }
        match (self.screen, code) {
            (Screen::Levels, KeyCode::Escape) => return Outcome::Close,
            (Screen::Levels, KeyCode::Enter | KeyCode::NumpadEnter) => {
                self.start(self.progress.unlocked);
            }
            (Screen::Play | Screen::Done { .. }, KeyCode::Escape) => self.show_levels(),
            (Screen::Play, KeyCode::KeyM) => {
                self.show_map = !self.show_map;
                self.window.request_redraw();
            }
            (Screen::Done { .. }, KeyCode::Enter | KeyCode::NumpadEnter) => self.next(),
            _ => {}
        }
        Outcome::Keep
    }

    fn resume(&mut self) {
        self.paused = false;
        self.last = None;
        self.sync_link();
        self.window.request_redraw();
    }

    fn next(&mut self) {
        let level = self.play.level();
        if level < LEVELS {
            self.start(level + 1);
        } else {
            self.show_levels();
        }
    }

    fn mouse(&mut self, state: ElementState, button: MouseButton) -> Outcome {
        if button != MouseButton::Left {
            return Outcome::Keep;
        }
        if state == ElementState::Released {
            self.drag = None;
            return Outcome::Keep;
        }
        match self.screen {
            Screen::Play if self.paused => self.resume(),
            Screen::Play => self.drag = Some(self.cursor),
            Screen::Levels | Screen::Done { .. } => match self.hit(self.cursor) {
                Some(Hit::Tile(level)) => self.start(level),
                Some(Hit::Next) => self.next(),
                Some(Hit::Levels) => self.show_levels(),
                None => {}
            },
        }
        Outcome::Keep
    }

    fn moved(&mut self, pos: PhysicalPosition<f64>) {
        let was = self.cursor;
        self.cursor = pos;
        if self.screen == Screen::Play {
            if self.drag.is_some() && !self.paused {
                let s = self.window.scale_factor();
                self.play
                    .look(((pos.x - was.x) / s) as f32, ((pos.y - was.y) / s) as f32);
                if !self.running() {
                    self.window.request_redraw();
                }
            }
            return;
        }
        let hover = self.hit(pos);
        if hover != self.hover {
            self.hover = hover;
            self.window.set_cursor(if hover.is_some() {
                CursorIcon::Pointer
            } else {
                CursorIcon::Default
            });
            self.window.request_redraw();
        }
    }

    // ---- layout (px) ----

    fn scale(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    fn size(&self) -> (f32, f32) {
        (self.config.width as f32, self.config.height as f32)
    }

    /// The title's top and the tiles' top-left corner (px).
    fn levels_layout(&self) -> (f32, f32, f32) {
        let s = self.scale();
        let (w, h) = self.size();
        let rows = f32::from(LEVELS.div_ceil(COLS));
        let cols = f32::from(COLS);
        let grid_w = (cols * TILE.0 + (cols - 1.0) * TILE_GAP) * s;
        let grid_h = (rows * TILE.1 + (rows - 1.0) * TILE_GAP) * s;
        let title_h = self.painter.line_h(Size::Large) + 24.0 * s;
        let top = ((h - grid_h - title_h) / 2.0).max(8.0 * s);
        (top, (w - grid_w) / 2.0, top + title_h)
    }

    fn tile_rect(&self, level: u8) -> Px {
        let s = self.scale();
        let (_, x0, y0) = self.levels_layout();
        let i = level - 1;
        let (c, r) = (f32::from(i % COLS), f32::from(i / COLS));
        Px {
            x: x0 + c * (TILE.0 + TILE_GAP) * s,
            y: y0 + r * (TILE.1 + TILE_GAP) * s,
            w: TILE.0 * s,
            h: TILE.1 * s,
        }
    }

    fn done_buttons(&self) -> Vec<(Hit, Px)> {
        let s = self.scale();
        let (w, h) = self.size();
        let (bw, bh) = (BUTTON.0 * s, BUTTON.1 * s);
        let y = h / 2.0 + 40.0 * s;
        let hits: &[Hit] = if self.play.level() < LEVELS {
            &[Hit::Next, Hit::Levels]
        } else {
            &[Hit::Levels]
        };
        let n = hits.len() as f32;
        let total = n * bw + (n - 1.0) * BUTTON_GAP * s;
        let mut x = (w - total) / 2.0;
        hits.iter()
            .map(|&hit| {
                let r = Px { x, y, w: bw, h: bh };
                x += bw + BUTTON_GAP * s;
                (hit, r)
            })
            .collect()
    }

    fn hit(&self, pos: PhysicalPosition<f64>) -> Option<Hit> {
        let p = [pos.x as f32, pos.y as f32];
        match self.screen {
            Screen::Levels => (1..=LEVELS)
                .find(|&l| self.progress.open(l) && self.tile_rect(l).contains(p))
                .map(Hit::Tile),
            Screen::Done { .. } => self
                .done_buttons()
                .into_iter()
                .find(|(_, r)| r.contains(p))
                .map(|(h, _)| h),
            Screen::Play => None,
        }
    }

    // ---- drawing ----

    fn frame(&mut self, from_tick: bool) {
        let now = Instant::now();
        let running = self.running();
        if from_tick && !running {
            return;
        }
        if from_tick && self.last.is_some_and(|l| now - l < MIN_GAP) {
            return;
        }
        let dt = if running {
            self.last.map_or(0.0, |l| (now - l).as_secs_f32())
        } else {
            0.0
        };
        if running {
            if self.last.is_some() {
                self.quality.frame(dt * 1000.0);
            }
            self.last = Some(now);
        }
        match self.screen {
            Screen::Levels => self.spin += BACKDROP_TURN * dt,
            Screen::Play if !self.paused && !self.play.done() => {
                if let Some(ms) = self.play.step(dt, self.keys.held()) {
                    self.finish(ms);
                }
            }
            _ => {}
        }
        if self.occluded {
            return;
        }
        self.draw();
    }

    fn maze_frame(&self) -> MazeFrame {
        let s = self.scale();
        let (w, _) = self.size();
        let level = self.play.level();
        let (eye, yaw, pitch) = match self.screen {
            Screen::Levels => ([1.5, maze::EYE, 1.5], self.spin, 0.0),
            _ => (self.play.pos(), self.play.yaw(), self.play.pitch()),
        };
        let map = if self.screen == Screen::Play && self.show_map && maze::map_shown(level) {
            [
                w - (MAP_PT + MAP_INSET_PT) * s,
                MAP_INSET_PT * s,
                MAP_PT * s,
                3.0 * s,
            ]
        } else {
            [0.0; 4]
        };
        let veil = match self.screen {
            Screen::Levels => 0.7,
            Screen::Done { .. } => 0.6,
            Screen::Play if self.paused => 0.35,
            Screen::Play => 0.0,
        };
        MazeFrame {
            eye,
            yaw,
            pitch,
            exit: self.play.exit_light_pos(),
            exit_light: maze::exit_light(level),
            map,
            veil,
        }
    }

    fn draw(&mut self) {
        self.paint_overlay();
        let tex = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.gpu.device, &self.config);
                self.window.request_redraw();
                return;
            }
            other => {
                tracing::debug!(?other, "games: no surface texture");
                return;
            }
        };
        let view = tex
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut enc = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("games"),
            });
        let frame = self.maze_frame();
        self.maze_gpu.render(
            &self.gpu.device,
            &self.gpu.queue,
            &mut enc,
            &view,
            (self.config.width, self.config.height),
            self.quality.scale(),
            &frame,
        );
        self.gpu.queue.submit([enc.finish()]);
        self.window.pre_present_notify();
        self.gpu.queue.present(tex);
    }

    /// What the overlay shows: equal keys draw the same pixels.
    fn overlay_state(&self) -> String {
        let secs = self.play.elapsed() as u32;
        let hint = self.screen == Screen::Play && self.play.elapsed() < HINT_SECS;
        format!(
            "{:?}|{:?}|{}|{}|{}|{}|{}|{:?}|{}x{}@{}",
            self.screen,
            self.hover,
            self.play.level(),
            secs,
            self.paused,
            hint,
            self.progress.unlocked,
            self.progress.best_ms,
            self.config.width,
            self.config.height,
            self.scale(),
        )
    }

    fn paint_overlay(&mut self) {
        let key = self.overlay_state();
        if self.overlay_key.as_deref() == Some(key.as_str()) {
            return;
        }
        let (w, h) = (self.config.width, self.config.height);
        self.painter.begin(w, h);
        match self.screen {
            Screen::Levels => self.paint_levels(),
            Screen::Play => self.paint_play(),
            Screen::Done { ms, best } => self.paint_done(ms, best),
        }
        self.maze_gpu.set_overlay(
            &self.gpu.device,
            &self.gpu.queue,
            (w, h),
            self.painter.pixels(),
        );
        self.overlay_key = Some(key);
    }

    fn centred(&mut self, cy_top: f32, text: &str, size: Size, c: Rgba) {
        let (w, _) = self.size();
        let tw = self.painter.text_w(text, size);
        self.painter.text((w - tw) / 2.0, cy_top, text, size, c);
    }

    fn paint_levels(&mut self) {
        let s = self.scale();
        let (title_top, _, _) = self.levels_layout();
        self.centred(title_top, "Emerald maze", Size::Large, Rgba::hex(GOLD, 1.0));
        for level in 1..=LEVELS {
            let r = self.tile_rect(level);
            let open = self.progress.open(level);
            let a = if open { 1.0 } else { 0.35 };
            let radius = 10.0 * s;
            self.painter.fill(r, radius, Rgba::hex(PANEL, 0.9 * a));
            if open {
                let hover = self.hover == Some(Hit::Tile(level));
                let ring = if hover { 2.0 } else { 1.0 } * s;
                self.painter.ring(
                    r,
                    radius,
                    ring,
                    Rgba::hex(EMERALD, if hover { 1.0 } else { 0.8 }),
                );
            }
            let num = level.to_string();
            let lh = self.painter.line_h(Size::Large);
            let sh = self.painter.line_h(Size::Small);
            let top = r.y + (r.h - lh - sh) / 2.0;
            let nw = self.painter.text_w(&num, Size::Large);
            self.painter.text(
                r.x + (r.w - nw) / 2.0,
                top,
                &num,
                Size::Large,
                Rgba::hex(GOLD, a),
            );
            let time = match self.progress.best(level) {
                Some(ms) => maze::clock(ms as f32 / 1000.0),
                None => "--:--".to_owned(),
            };
            let tw = self.painter.text_w(&time, Size::Small);
            self.painter.text(
                r.x + (r.w - tw) / 2.0,
                top + lh,
                &time,
                Size::Small,
                Rgba::hex(CREAM, 0.85 * a),
            );
        }
        let (_, h) = self.size();
        self.centred(
            h - self.painter.line_h(Size::Tiny) - 14.0 * s,
            "click a level or press Enter, Esc closes",
            Size::Tiny,
            Rgba::hex(CREAM, 0.55),
        );
    }

    fn paint_play(&mut self) {
        let s = self.scale();
        let (_, h) = self.size();
        let hud = format!(
            "level {}   {}",
            self.play.level(),
            maze::clock(self.play.elapsed())
        );
        self.painter.text(
            14.0 * s,
            12.0 * s,
            &hud,
            Size::Small,
            Rgba::hex(CREAM, 0.85),
        );
        if self.play.elapsed() < HINT_SECS {
            self.centred(
                h - self.painter.line_h(Size::Tiny) - 14.0 * s,
                "W A S D or arrows to move, drag to look, M map, Esc levels",
                Size::Tiny,
                Rgba::hex(CREAM, 0.55),
            );
        }
        if self.paused {
            let lh = self.painter.line_h(Size::Large);
            self.centred(h / 2.0 - lh, "Paused", Size::Large, Rgba::hex(GOLD, 1.0));
            self.centred(
                h / 2.0 + 6.0 * s,
                "press a key or click to go on",
                Size::Small,
                Rgba::hex(CREAM, 0.8),
            );
        }
    }

    fn paint_done(&mut self, ms: u32, best: bool) {
        let s = self.scale();
        let (_, h) = self.size();
        let lh = self.painter.line_h(Size::Large);
        let sh = self.painter.line_h(Size::Small);
        let title = format!("Level {} done", self.play.level());
        let top = h / 2.0 - lh - sh - 24.0 * s;
        self.centred(top, &title, Size::Large, Rgba::hex(GOLD, 1.0));
        let mut line = maze::clock(ms as f32 / 1000.0);
        if best {
            line.push_str("   new best");
        }
        self.centred(
            top + lh + 8.0 * s,
            &line,
            Size::Small,
            Rgba::hex(CREAM, 0.95),
        );
        for (hit, r) in self.done_buttons() {
            let hover = self.hover == Some(hit);
            let radius = r.h / 2.0;
            self.painter.fill(r, radius, Rgba::hex(PANEL, 0.96));
            self.painter.ring(
                r,
                radius,
                if hover { 2.0 } else { 1.2 } * s,
                Rgba::hex(GOLD, if hover { 1.0 } else { 0.85 }),
            );
            let label = match hit {
                Hit::Next => "Next level",
                _ => "Levels",
            };
            let tw = self.painter.text_w(label, Size::Small);
            self.painter.text(
                r.x + (r.w - tw) / 2.0,
                r.y + (r.h - sh) / 2.0,
                label,
                Size::Small,
                Rgba::hex(CREAM, 1.0),
            );
        }
    }
}

/// Hook `INKTERM_MAZE_E2E=<level>[:<yaw>]` (builds with `e2e-hooks` only; demos and
/// captures): the Games window opens at start, on Levels for 0, else playing `<level>` looking
/// along `<yaw>` radians. Progress is never written while it is set.
#[cfg(feature = "e2e-hooks")]
pub(crate) fn e2e_hook() -> Option<(u8, Option<f32>)> {
    parse_hook(&std::env::var("INKTERM_MAZE_E2E").ok()?)
}

#[cfg_attr(not(any(test, feature = "e2e-hooks")), allow(dead_code))]
fn parse_hook(v: &str) -> Option<(u8, Option<f32>)> {
    let mut it = v.trim().splitn(2, ':');
    let level = it.next()?.trim().parse::<u8>().ok()?.min(LEVELS);
    let yaw = it
        .next()
        .and_then(|y| y.trim().parse::<f32>().ok())
        .filter(|y| y.is_finite());
    Some((level, yaw))
}

/// The display link of the Games window: each tick posts a frame tick for it.
fn display_link(window: &Window, proxy: &EventLoopProxy<UserEvent>) -> Option<DisplayLink> {
    let mtm = objc2::MainThreadMarker::new()?;
    let ns = crate::hotkey_panel::ns_window(window)?;
    let (proxy, id) = (proxy.clone(), window.id());
    DisplayLink::new(
        mtm,
        &ns,
        Box::new(move || {
            let _ = proxy.send_event(UserEvent::FrameTick(id));
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_shot_sits_next_to_the_window_shot() {
        assert_eq!(
            shot_path(Path::new("/tmp/a/shot.png")),
            PathBuf::from("/tmp/a/shot-games.png")
        );
        assert_eq!(shot_path(Path::new("shot")), PathBuf::from("shot-games"));
    }

    #[test]
    fn the_demo_hook_reads_a_level_and_a_view() {
        assert_eq!(parse_hook("0"), Some((0, None)));
        assert_eq!(parse_hook(" 7:1.5 "), Some((7, Some(1.5))));
        assert_eq!(parse_hook("99"), Some((LEVELS, None)));
        assert_eq!(parse_hook("3:x"), Some((3, None)));
        assert_eq!(parse_hook("x"), None);
    }

    #[test]
    fn keys_turn_into_walk_and_turn() {
        let k = Keys {
            fwd: true,
            back: false,
            left: true,
            right: true,
        };
        assert_eq!(k.held(), Held { walk: 1, turn: 0 });
        assert_eq!(Keys::default().held(), Held::default());
    }

    #[test]
    fn frames_aim_at_sixty_a_second() {
        assert!(MIN_GAP < Duration::from_secs_f32(TARGET_MS / 1000.0));
        assert!(
            MIN_GAP > Duration::from_millis(12),
            "120 Hz ticks are skipped"
        );
    }

    #[test]
    fn the_progress_file_sits_next_to_the_session() {
        if let (Some(p), Some(s)) = (progress_path(), crate::layout::session::default_path()) {
            assert_eq!(p.parent(), s.parent());
            assert_eq!(p.file_name().and_then(|n| n.to_str()), Some("games.json"));
        }
    }
}
