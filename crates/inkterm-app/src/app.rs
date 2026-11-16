//! The application: one window with one pane (SPEC 11, M1).
//!
//! Frame scheduling (SPEC 5.6): the pane thread posts a coalesced wakeup through an
//! [`EventLoopProxy`]; the main thread takes the pane's events and asks for a redraw. A redraw
//! copies the snapshot, converts damaged rows only, and renders only when something changed,
//! so an idle window renders no frames.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use inkterm_input::{
    MouseButton, MouseEvent, MouseEventKind, MousePosition, OptionAsMeta, WheelAction,
    WheelDirection, alt_screen_wheel_arrows, encode_key, encode_mouse, wheel_action,
};
use inkterm_render::gpu::{FrameParams, Gpu, Offscreen, Renderer};
use inkterm_render::grid::flags;
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::ink::InkStateMap;
use inkterm_render::model::look::{EffectiveLook, Look};
use inkterm_render::model::palette::{ColorMode, TermColor};
use inkterm_render::text::{TextSystem, bundled_family};
use inkterm_term::{PtyOptions, Scroll, Snapshot, TermEvent, TermSize, Terminal, TerminalConfig};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{
    ElementState, Ime, KeyEvent, Modifiers as WinitModifiers, MouseScrollDelta, StartCause,
    WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key as WKey, NamedKey as WNamed};
use winit::platform::macos::{OptionAsAlt, WindowAttributesExtMacOS as _};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement as _;
use winit::window::{Window, WindowId};

use crate::cli::{OnExit, Options};
use crate::convert;
use crate::keys::{self, WheelAccumulator};

/// Messages from other threads to the event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserEvent {
    /// A pane has a new snapshot or events.
    Wakeup,
}

/// `option_as_meta` default (FR-IN-2); configurable in M4.
const OPTION_AS_META: OptionAsMeta = OptionAsMeta::Left;
const DEFAULT_TITLE: &str = "Inkterm";
/// Frame interval of the `--render-occluded` fallback (a 60 Hz display).
const FALLBACK_FRAME: Duration = Duration::from_micros(16_667);

/// Throughput measurement of `--bench-cat`.
#[derive(Debug)]
struct Bench {
    bytes: u64,
    start: Instant,
    last_frame: Option<Instant>,
    max_gap: Duration,
    frames: u64,
}

impl Bench {
    fn frame(&mut self, now: Instant) {
        let since = self.last_frame.unwrap_or(self.start);
        self.max_gap = self.max_gap.max(now - since);
        self.last_frame = Some(now);
        self.frames += 1;
    }

    fn report(&self, end: Instant) -> String {
        let secs = (end - self.start).as_secs_f64().max(1e-9);
        let mb = self.bytes as f64 / 1e6;
        // The gap up to the end counts too (the UI must keep drawing until the child exits).
        let tail = end - self.last_frame.unwrap_or(self.start);
        format!(
            "bench-cat: {:.1} MB in {:.3} s = {:.1} MB/s; frames {}; max frame gap {:.1} ms",
            mb,
            secs,
            mb / secs,
            self.frames,
            self.max_gap.max(tail).as_secs_f64() * 1e3
        )
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Mouse {
    pos: PhysicalPosition<f64>,
    cell: (u32, u32),
    held: Option<MouseButton>,
    wheel: WheelAccumulator,
}

/// Everything that exists while the window is open.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent window states (focus, occlusion, forced frame, fallback switch)"
)]
struct Running {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,
    geo: Geometry,
    eff: EffectiveLook,
    font_size: f32,
    term: Terminal,
    snap: Snapshot,
    modifiers: WinitModifiers,
    focused: bool,
    occluded: bool,
    /// Something outside the snapshot changed (resize, focus): render even without damage.
    force_frame: bool,
    /// FR-PTY-4 hold message, shown until a key press.
    hold: Option<String>,
    frames: u64,
    mouse: Mouse,
    bench: Option<Bench>,
    /// `--render-occluded`: offscreen target used while the surface has no drawable.
    render_occluded: bool,
    fallback: Option<Offscreen>,
    last_frame: Option<Instant>,
    /// Pending paced redraw of the offscreen fallback.
    paced_redraw: Option<Instant>,
    /// Process start (cold-start measurement).
    started: Instant,
    /// DECSCNM state of the rows last converted.
    reverse_video: bool,
    atlas_overflow_logged: bool,
}

/// The winit application.
pub struct App {
    opts: Options,
    proxy: EventLoopProxy<UserEvent>,
    run: Option<Running>,
    started: Instant,
    /// Process exit code.
    pub exit_code: i32,
    /// Fatal error to report after the loop ends.
    pub error: Option<String>,
}

impl App {
    /// A new application; the window is created on `resumed`. `started` is the process start
    /// (deadlines and cold-start timing count from it).
    #[must_use]
    pub fn new(opts: Options, proxy: EventLoopProxy<UserEvent>, started: Instant) -> Self {
        Self {
            opts,
            proxy,
            run: None,
            started,
            exit_code: 0,
            error: None,
        }
    }

    fn fail(&mut self, el: &ActiveEventLoop, msg: String) {
        tracing::error!("{msg}");
        self.error = Some(msg);
        self.exit_code = 1;
        el.exit();
    }

    #[allow(
        clippy::too_many_lines,
        reason = "linear start-up: fonts, window, GPU, renderer, child"
    )]
    fn init(&mut self, el: &ActiveEventLoop) -> Result<Running, String> {
        let t0 = Instant::now();
        let assumed_scale = el
            .primary_monitor()
            .map_or(2.0, |m| m.scale_factor() as f32);
        let font_size = self.opts.font_size;
        let text = TextSystem::with_chain(
            &bundled_family(),
            self.opts.font.as_deref(),
            font_size,
            assumed_scale,
        )
        .map_err(|e| format!("fonts: {e}"))?;
        if let Some(f) = &self.opts.font
            && !text.chain().iter().any(|c| c.eq_ignore_ascii_case(f))
        {
            tracing::warn!(family = %f, "configured font family not found; using the fallback chain");
        }
        tracing::info!(chain = ?text.chain(), ms = t0.elapsed().as_millis(), "fonts loaded");
        let m = text.metrics();
        let (w, h) = Geometry::window_for_grid(
            u32::from(self.opts.cols),
            u32::from(self.opts.rows),
            assumed_scale,
            m.cell_w,
            m.cell_h,
        );
        let attrs = Window::default_attributes()
            .with_title(DEFAULT_TITLE)
            .with_inner_size(LogicalSize::new(
                f64::from(w) / f64::from(assumed_scale),
                f64::from(h) / f64::from(assumed_scale),
            ))
            .with_option_as_alt(OptionAsAlt::OnlyLeft);
        let window = Arc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        window.set_ime_allowed(true);
        let instance = Gpu::instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let gpu = Gpu::new(instance, Some(&surface)).map_err(|e| e.to_string())?;
        gpu.device.on_uncaptured_error(Arc::new(|e| {
            tracing::error!("wgpu: {e}");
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
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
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
        let mut renderer = Renderer::with_text(&gpu, format, text);
        let scale = window.scale_factor() as f32;
        if (scale - assumed_scale).abs() > f32::EPSILON {
            renderer
                .set_font_size(font_size, scale)
                .map_err(|e| e.to_string())?;
        }
        // M1: the clean (un-skinned) path. Plain mode = neutral light, no lamp, texture,
        // vignette, flicker or ink perturbation; pass A / pass B stay as in M2.
        let eff = Look {
            plain: true,
            ..Look::default()
        }
        .effective();
        let m = renderer.cell_metrics();
        let geo = Geometry::fit(config.width, config.height, scale, m.cell_w, m.cell_h);
        renderer.set_layout(&geo);
        renderer.set_look(&eff, ColorMode::Ink);
        renderer.upload_ink_map(&InkStateMap::new(geo.cols, geo.rows));

        let term_size = term_size(&geo);
        let proxy = self.proxy.clone();
        let wakeup = move || {
            let _ = proxy.send_event(UserEvent::Wakeup);
        };
        let pty = PtyOptions {
            command: self.opts.command.clone(),
            cwd: None,
            env: Vec::new(),
            pane_id: 1,
            locale: None,
        };
        let bench = match &self.opts.bench_cat {
            Some(file) => Some(Bench {
                bytes: std::fs::metadata(file)
                    .map_err(|e| format!("{}: {e}", file.display()))?
                    .len(),
                start: Instant::now(),
                last_frame: None,
                max_gap: Duration::ZERO,
                frames: 0,
            }),
            None => None,
        };
        let term = Terminal::spawn(term_size, TerminalConfig::default(), &pty, wakeup)
            .map_err(|e| format!("cannot start the child process: {e}"))?;
        tracing::info!(
            cols = geo.cols,
            rows = geo.rows,
            scale,
            startup_ms = self.started.elapsed().as_millis(),
            "pane started"
        );
        Ok(Running {
            window,
            surface,
            config,
            gpu,
            renderer,
            geo,
            eff,
            font_size,
            term,
            snap: Snapshot::default(),
            modifiers: WinitModifiers::default(),
            focused: true,
            occluded: false,
            force_frame: true,
            hold: None,
            frames: 0,
            mouse: Mouse::default(),
            bench,
            render_occluded: self.opts.render_occluded,
            fallback: None,
            last_frame: None,
            paced_redraw: None,
            started: self.started,
            reverse_video: false,
            atlas_overflow_logged: false,
        })
    }

    fn next_deadline(&self) -> Option<Instant> {
        let shot = self.opts.shot.as_ref().map(|(d, _)| self.started + *d);
        let exit = self.opts.exit_after.map(|d| self.started + d);
        let paced = self.run.as_ref().and_then(|r| r.paced_redraw);
        [shot, exit, paced].into_iter().flatten().min()
    }

    fn handle_deadlines(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if let Some(r) = &mut self.run
            && r.paced_redraw.is_some_and(|t| now >= t)
        {
            r.paced_redraw = None;
            r.redraw();
        }
        if let Some((d, path)) = self.opts.shot.clone()
            && now >= self.started + d
        {
            self.opts.shot = None;
            if let Some(r) = &mut self.run {
                match r.shot(&path) {
                    Ok(()) => println!("wrote {}", path.display()),
                    Err(e) => {
                        let msg = format!("shot failed: {e}");
                        self.fail(el, msg);
                        return;
                    }
                }
            }
            self.finish(el);
            return;
        }
        if self
            .opts
            .exit_after
            .is_some_and(|d| now >= self.started + d)
        {
            self.finish(el);
        }
    }

    fn finish(&mut self, el: &ActiveEventLoop) {
        if let Some(r) = &self.run
            && !el.exiting()
        {
            tracing::info!(frames = r.frames, "session end");
        }
        el.exit();
    }

    fn pane_events(&mut self, el: &ActiveEventLoop) {
        let Some(r) = &mut self.run else { return };
        for ev in r.term.take_events() {
            match ev {
                TermEvent::Title(t) => {
                    tracing::trace!(title = %t, "title");
                    r.window.set_title(&convert::sanitize_title(&t));
                }
                TermEvent::ResetTitle => r.window.set_title(DEFAULT_TITLE),
                TermEvent::Bell => tracing::debug!("bell"),
                TermEvent::ChildExit(status) => {
                    tracing::info!(?status, "child exited");
                    if let Some(b) = &r.bench {
                        println!("{}", b.report(Instant::now()));
                        el.exit();
                        return;
                    }
                    let close = match self.opts.on_exit {
                        OnExit::Close => true,
                        OnExit::Hold => false,
                        OnExit::Auto => status == Some(0),
                    };
                    if close {
                        self.exit_code = status.unwrap_or(1);
                        self.finish(el);
                        return;
                    }
                    r.hold = Some(match status {
                        Some(n) => format!("[process exited with status {n}]"),
                        None => "[process exited]".to_owned(),
                    });
                    r.force_frame = true;
                }
                TermEvent::Fault(msg) => {
                    tracing::error!(%msg, "pane fault");
                    r.hold = Some(format!(
                        "[terminal fault: {}]",
                        convert::sanitize_title(&msg)
                    ));
                    r.force_frame = true;
                }
                TermEvent::ClipboardStore(..)
                | TermEvent::ClipboardLoadRequest(_)
                | TermEvent::Cwd { .. }
                | TermEvent::PromptMark(_)
                | TermEvent::CursorBlinkingChange
                | TermEvent::MouseCursorDirty
                | TermEvent::ImageDiscarded(_) => {}
            }
        }
        if !r.occluded || r.render_occluded {
            r.window.request_redraw();
        }
    }
}

fn term_size(geo: &Geometry) -> TermSize {
    TermSize {
        rows: u16::try_from(geo.rows).unwrap_or(u16::MAX),
        cols: u16::try_from(geo.cols).unwrap_or(u16::MAX),
        cell_width: geo.cell_w as u16,
        cell_height: geo.cell_h as u16,
    }
}

impl Running {
    /// Copies the snapshot and converts damaged rows. Returns `true` if anything changed.
    fn update_content(&mut self) {
        if self.term.snapshot_into(&mut self.snap) {
            let cols = self.geo.cols as usize;
            let mut damage = convert::damaged_rows(&self.snap.damage, self.geo.rows as usize);
            if self.snap.modes.reverse_video != self.reverse_video {
                // DECSCNM changes every row, whatever the core reports as damaged.
                self.reverse_video = self.snap.modes.reverse_video;
                damage = (0..self.geo.rows as usize).collect();
            }
            for row in damage {
                if let Some(out) = self.renderer.row_mut(row) {
                    convert::row_into(&self.snap, row, cols, out);
                }
            }
            self.renderer
                .set_cursor(convert::cursor(&self.snap, self.focused));
        }
        if let Some(msg) = &self.hold {
            let len = msg.chars().count();
            let (row, col) = convert::hold_position(
                self.snap.cursor.row,
                self.snap.cursor.col,
                self.geo.rows as usize,
                self.geo.cols as usize,
                len,
            );
            if let Some(out) = self.renderer.row_mut(row) {
                out.write_str(col, msg, TermColor::Default, flags::REVERSE);
            }
            self.renderer.set_cursor(None);
        }
    }

    fn frame_params(&self) -> FrameParams {
        FrameParams::clean(&self.geo, &self.eff)
    }

    fn redraw(&mut self) {
        if self.occluded && !self.render_occluded {
            return;
        }
        self.update_content();
        if !self.renderer.needs_frame() && !self.force_frame {
            return;
        }
        let frame = self.frame_params();
        let tex = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Some(t),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.gpu.device, &self.config);
                self.window.request_redraw();
                return;
            }
            other => {
                tracing::debug!(?other, "no surface texture");
                if !self.render_occluded {
                    return;
                }
                None
            }
        };
        let timing = if let Some(tex) = tex {
            let view = tex
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let timing = self.renderer.render(&view, &frame);
            self.window.pre_present_notify();
            self.gpu.queue.present(tex);
            timing
        } else {
            // No drawable (locked screen): render offscreen at no more than 60 Hz, as vsync
            // would, and wait for the GPU so the frame's cost is real.
            let now = Instant::now();
            if let Some(last) = self.last_frame
                && now < last + FALLBACK_FRAME
            {
                self.paced_redraw = Some(last + FALLBACK_FRAME);
                return;
            }
            let (w, h) = (self.geo.window_w, self.geo.window_h);
            if self
                .fallback
                .as_ref()
                .is_none_or(|o| o.width != w || o.height != h)
            {
                self.fallback = Some(Offscreen::new(&self.gpu.device, w, h, self.config.format));
            }
            let Some(off) = &self.fallback else { return };
            let timing = self.renderer.render(&off.view, &frame);
            let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
            timing
        };
        let now = Instant::now();
        self.last_frame = Some(now);
        self.force_frame = false;
        self.frames += 1;
        if self.renderer.prepare_stats().atlas_overflow && !self.atlas_overflow_logged {
            self.atlas_overflow_logged = true;
            tracing::warn!(
                "glyph atlas overflow: more distinct glyphs in one frame than 4 pages hold"
            );
        }
        if self.frames == 1 {
            tracing::info!(
                ms = (now - self.started).as_millis(),
                "first frame after process start"
            );
        }
        if let Some(b) = &mut self.bench {
            b.frame(now);
        }
        tracing::debug!(
            frame = self.frames,
            rows = self.renderer.prepare_stats().rows_rebuilt,
            pass_a_us = timing.cpu_pass_a_us as u64,
            "frame"
        );
    }

    fn relayout(&mut self) {
        let scale = self.window.scale_factor() as f32;
        let m = self.renderer.cell_metrics();
        let geo = Geometry::fit(
            self.config.width,
            self.config.height,
            scale,
            m.cell_w,
            m.cell_h,
        );
        if geo == self.geo {
            return;
        }
        let grid_changed = (geo.cols, geo.rows, geo.cell_w, geo.cell_h)
            != (
                self.geo.cols,
                self.geo.rows,
                self.geo.cell_w,
                self.geo.cell_h,
            );
        self.geo = geo;
        self.renderer.set_layout(&geo);
        if grid_changed {
            self.renderer
                .upload_ink_map(&InkStateMap::new(geo.cols, geo.rows));
            // FR-PTY-3: rows, columns and pixel size reach the PTY on every change.
            self.term.resize(term_size(&geo));
            tracing::debug!(cols = geo.cols, rows = geo.rows, "resize");
        }
        self.force_frame = true;
        self.window.request_redraw();
    }

    fn resized(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.gpu.device, &self.config);
        self.relayout();
    }

    fn scale_changed(&mut self, scale: f32) {
        // HiDPI change: re-rasterise at the new backing scale (SPEC 5.6).
        if let Err(e) = self.renderer.set_font_size(self.font_size, scale) {
            tracing::error!("font size: {e}");
        }
        let size = self.window.inner_size();
        self.resized(size.width, size.height);
    }

    /// Typed text (IME commit): like a key, it returns the viewport to the bottom first.
    fn commit(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.snap.display_offset > 0 {
            self.term.scroll(Scroll::Bottom);
        }
        self.write(text.as_bytes());
    }

    fn write(&self, bytes: &[u8]) {
        if self.term.write_input(bytes).is_err() {
            tracing::warn!("input queue full; key dropped");
        }
    }

    /// Key press. Returns `true` if the app should quit.
    fn key(&mut self, event: &KeyEvent) -> bool {
        let mods = keys::modifiers(self.modifiers);
        let modifier_only = matches!(
            event.logical_key,
            WKey::Named(WNamed::Shift | WNamed::Control | WNamed::Alt | WNamed::Super)
        );
        if event.state == ElementState::Pressed {
            if self.hold.is_some() && !modifier_only {
                return true;
            }
            if mods.super_key() {
                // Cmd shortcuts belong to the app (menus arrive in M4).
                if let WKey::Character(s) = &event.logical_key
                    && s.eq_ignore_ascii_case("q")
                {
                    return true;
                }
                return false;
            }
        }
        if mods.super_key() || modifier_only || self.hold.is_some() {
            return false;
        }
        let base = event.key_without_modifiers();
        let Some(key) = keys::map_key(
            &event.logical_key,
            &base,
            event.physical_key,
            event.location,
        ) else {
            return false;
        };
        let ev = keys::key_event(key, mods, event.state, event.repeat);
        let modes = self.term.input_modes();
        if let Some(bytes) = encode_key(&ev, &keys::key_modes(&modes), OPTION_AS_META) {
            if self.snap.display_offset > 0 {
                self.term.scroll(Scroll::Bottom);
            }
            self.write(&bytes);
        }
        false
    }

    fn cell_at(&self, pos: PhysicalPosition<f64>) -> (u32, u32, u32, u32) {
        let x = (pos.x as f32 - self.geo.grid_x).max(0.0);
        let y = (pos.y as f32 - self.geo.grid_y).max(0.0);
        let col = ((x / self.geo.cell_w) as u32).min(self.geo.cols.saturating_sub(1));
        let row = ((y / self.geo.cell_h) as u32).min(self.geo.rows.saturating_sub(1));
        (col, row, x as u32, y as u32)
    }

    fn report_mouse(&self, kind: MouseEventKind) -> bool {
        let modes = self.term.input_modes();
        let Some((mode, enc)) = keys::mouse_mode(&modes) else {
            return false;
        };
        let mods = keys::modifiers(self.modifiers);
        if mods.shift() {
            // Shift forces local selection (FR-IN-5; selection arrives in M3).
            return false;
        }
        let (col, row, x, y) = self.cell_at(self.mouse.pos);
        let ev = MouseEvent {
            kind,
            modifiers: mods,
            position: MousePosition { col, row, x, y },
        };
        if let Some(bytes) = encode_mouse(&ev, mode, enc) {
            self.write(&bytes);
        }
        true
    }

    fn mouse_button(&mut self, state: ElementState, button: winit::event::MouseButton) {
        let b = match button {
            winit::event::MouseButton::Left => MouseButton::Left,
            winit::event::MouseButton::Middle => MouseButton::Middle,
            winit::event::MouseButton::Right => MouseButton::Right,
            winit::event::MouseButton::Back => MouseButton::Back,
            winit::event::MouseButton::Forward => MouseButton::Forward,
            winit::event::MouseButton::Other(_) => return,
        };
        let kind = match state {
            ElementState::Pressed => {
                self.mouse.held = Some(b);
                MouseEventKind::Press(b)
            }
            ElementState::Released => {
                if self.mouse.held == Some(b) {
                    self.mouse.held = None;
                }
                MouseEventKind::Release(b)
            }
        };
        self.report_mouse(kind);
    }

    fn mouse_moved(&mut self, pos: PhysicalPosition<f64>) {
        self.mouse.pos = pos;
        let (col, row, ..) = self.cell_at(pos);
        let pixel_mode = keys::mouse_mode(&self.term.input_modes())
            .is_some_and(|(_, e)| e == inkterm_input::MouseEncoding::SgrPixels);
        if (col, row) != self.mouse.cell || pixel_mode {
            self.mouse.cell = (col, row);
            self.report_mouse(MouseEventKind::Motion(self.mouse.held));
        }
    }

    fn wheel(&mut self, delta: MouseScrollDelta) {
        // Positive = towards history (wheel away from the user).
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => y * 3.0,
            MouseScrollDelta::PixelDelta(p) => p.y as f32 / self.geo.cell_h,
        };
        let modes = self.term.input_modes();
        let mouse = keys::mouse_mode(&modes).map(|(m, _)| m);
        let shift = keys::modifiers(self.modifiers).shift();
        let action = wheel_action(mouse.filter(|_| !shift), modes.alt_screen, true);
        match action {
            WheelAction::Scrollback => {
                let n = self.mouse.wheel.take(lines, 1.0);
                if n != 0 {
                    self.term.scroll(Scroll::Lines(n));
                }
            }
            WheelAction::Arrows => {
                let n = self.mouse.wheel.take(lines, 3.0);
                if n != 0 {
                    let dir = if n > 0 {
                        WheelDirection::Up
                    } else {
                        WheelDirection::Down
                    };
                    self.write(&alt_screen_wheel_arrows(
                        dir,
                        n.unsigned_abs(),
                        modes.app_cursor,
                    ));
                }
            }
            WheelAction::Report => {
                let n = self.mouse.wheel.take(lines, 3.0);
                let b = if n > 0 {
                    MouseButton::WheelUp
                } else {
                    MouseButton::WheelDown
                };
                for _ in 0..n.unsigned_abs().min(inkterm_input::MAX_WHEEL_NOTCHES) {
                    self.report_mouse(MouseEventKind::Press(b));
                }
            }
        }
    }

    fn focus(&mut self, focused: bool) {
        self.focused = focused;
        if self.term.input_modes().focus_reporting {
            self.write(if focused { b"\x1b[I" } else { b"\x1b[O" });
        }
        self.renderer
            .set_cursor(convert::cursor(&self.snap, focused).filter(|_| self.hold.is_none()));
        self.window.request_redraw();
    }

    /// Renders the current content offscreen and writes a PNG.
    fn shot(&mut self, path: &Path) -> Result<(), String> {
        self.update_content();
        let off = Offscreen::new(
            &self.gpu.device,
            self.geo.window_w,
            self.geo.window_h,
            self.config.format,
        );
        let frame = self.frame_params();
        self.renderer.force_pass_a();
        self.renderer.render(&off.view, &frame);
        let mut bytes = off
            .read(&self.gpu.device, &self.gpu.queue)
            .map_err(|e| e.to_string())?;
        if matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for px in bytes.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        let img = image::RgbaImage::from_raw(self.geo.window_w, self.geo.window_h, bytes)
            .ok_or("bad image size")?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        img.save(path).map_err(|e| e.to_string())
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            self.handle_deadlines(el);
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.run.is_some() {
            return;
        }
        match self.init(el) {
            Ok(r) => {
                r.window.request_redraw();
                self.run = Some(r);
            }
            Err(e) => self.fail(el, e),
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Wakeup => self.pane_events(el),
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(r) = &mut self.run else { return };
        match event {
            WindowEvent::CloseRequested => self.finish(el),
            WindowEvent::RedrawRequested => r.redraw(),
            WindowEvent::Resized(size) => r.resized(size.width, size.height),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                r.scale_changed(scale_factor as f32);
            }
            WindowEvent::Focused(f) => r.focus(f),
            WindowEvent::Occluded(o) => {
                r.occluded = o;
                if !o {
                    r.force_frame = true;
                    r.window.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(m) => r.modifiers = m,
            WindowEvent::KeyboardInput { event, .. } => {
                if r.key(&event) {
                    self.finish(el);
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                if r.hold.is_some() {
                    self.finish(el);
                } else {
                    // IME commit text is sent as UTF-8 (FR-IN-3; pre-edit drawing is M4).
                    r.commit(&text);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => r.wheel(delta),
            WindowEvent::MouseInput { state, button, .. } => r.mouse_button(state, button),
            WindowEvent::CursorMoved { position, .. } => r.mouse_moved(position),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        match self.next_deadline() {
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        // Dropping the terminal asks its thread to hang up the child; it never blocks here.
        self.run = None;
    }
}
