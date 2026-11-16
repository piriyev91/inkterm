//! The application: one window with one pane (SPEC 11, M1; skin of SPEC 3 from M2).
//!
//! Frame scheduling (SPEC 5.6): the pane thread posts a coalesced wakeup through an
//! [`EventLoopProxy`]; the main thread takes the pane's events and asks for a redraw. A redraw
//! copies the snapshot, converts damaged rows only, and renders only when something changed,
//! so an idle window renders no frames. Skin animations (lamp follow, crossfades, reading
//! mode, focus dim, strikes) advance by the real frame interval and request the next frame
//! (vsync paced) until they settle; flicker frames are capped at 30 fps and stop while the
//! window is inactive or occluded. A lamp-only frame re-runs pass B only. A cursor blink
//! phase (on by default, hard on/off, steady while typing, unfocused or occluded) redraws the
//! cursor overlay only: no row is rebuilt.

use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use inkterm_input::{
    MouseButton, MouseEvent, MouseEventKind, MousePosition, OptionAsMeta, WheelAction,
    WheelDirection, alt_screen_wheel_arrows, encode_key, encode_mouse, wheel_action,
};
use inkterm_render::gpu::{FrameParams, Gpu, Offscreen, Renderer};
use inkterm_render::grid::{CursorStyle, GridCell, GridCursor, flags};
use inkterm_render::model::blink::{BlinkConfig, BlinkInputs, CursorBlink};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, TITLEBAR_PT};
use inkterm_render::model::ink::STATE_DARK;
use inkterm_render::model::look::{
    EffectiveLook, LampCandidate, LampModel, LampParams, Look, ThemeKind,
};
use inkterm_render::model::palette::{ColorMode, TermColor};
use inkterm_render::skin::{
    FLICKER_FPS, FLICKER_MIN_STEP, LampTarget, MapJob, MapResult, Skin, Transition,
};
use inkterm_render::text::{TextSystem, bundled_family};
use inkterm_term::{
    Direction, PtyOptions, Scroll, Snapshot, TermEvent, TermSize, Terminal, TerminalConfig,
    ViewportPoint,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{
    ElementState, Ime, KeyEvent, Modifiers as WinitModifiers, MouseScrollDelta, StartCause,
    WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key as WKey, NamedKey as WNamed};
use winit::platform::macos::{OptionAsAlt, WindowAttributesExtMacOS as _};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement as _;
use winit::window::{CursorIcon, Fullscreen, Theme, UserAttentionType, Window, WindowId};

use crate::a11y;
use crate::carry::{Carry, CarryState, Gesture, KeyKind, PressCtx, PressRoute};
use crate::cli::{CursorSkin, OnExit, Options};
use crate::convert;
use crate::keys::{self, WheelAccumulator};
use crate::macos;
use crate::paste;
use crate::search::{self, SearchUi};
use crate::select::{self, Clicks};
use crate::shortcuts::{self, Shortcut};

/// Messages from other threads to the event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserEvent {
    /// A pane has a new snapshot or events.
    Wakeup,
    /// The macOS accessibility display options changed.
    Accessibility,
    /// The map thread finished an ink-state map.
    MapReady,
}

/// The thread that computes ink-state maps off the render thread (D56).
struct MapWorker {
    jobs: Option<mpsc::Sender<MapJob>>,
    results: mpsc::Receiver<MapResult>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl MapWorker {
    fn spawn(proxy: EventLoopProxy<UserEvent>) -> Result<Self, String> {
        let (job_tx, job_rx) = mpsc::channel::<MapJob>();
        let (res_tx, res_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("ink-map".to_owned())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    if res_tx.send(job.run()).is_err() {
                        break;
                    }
                    let _ = proxy.send_event(UserEvent::MapReady);
                }
            })
            .map_err(|e| format!("cannot start the ink-map thread: {e}"))?;
        Ok(Self {
            jobs: Some(job_tx),
            results: res_rx,
            thread: Some(thread),
        })
    }

    fn submit(&self, job: MapJob) {
        if let Some(tx) = &self.jobs
            && tx.send(job).is_err()
        {
            tracing::warn!("ink-map thread gone");
        }
    }
}

impl Drop for MapWorker {
    fn drop(&mut self) {
        // Closing the job channel ends the thread after its current job (a few ms at most).
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// `option_as_meta` default (FR-IN-2); configurable in M4.
const OPTION_AS_META: OptionAsMeta = OptionAsMeta::Left;
const DEFAULT_TITLE: &str = "Inkterm";
/// Frame interval of the `--render-occluded` fallback (a 60 Hz display).
const FALLBACK_FRAME: Duration = Duration::from_micros(16_667);
/// A hidden cursor turns reading mode on after this long (SPEC 3.3 trigger b).
const HIDDEN_CURSOR_READING: Duration = Duration::from_millis(500);
/// How long a notice (refused paste) stays on the last row.
const NOTICE_FOR: Duration = Duration::from_secs(4);
/// Minimum spacing of audible bells (a burst of BELs beeps once).
const BEEP_EVERY: Duration = Duration::from_millis(150);
/// Font zoom step and range (SPEC 3.7: 1 pt steps).
const ZOOM_STEP: f32 = 1.0;
const ZOOM_RANGE: (f32, f32) = (4.0, 96.0);
/// Cells on each side of the cursor whose printing starts a strike animation (SPEC 3.5).
const STRIKE_REACH: usize = 1;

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

#[allow(
    clippy::struct_excessive_bools,
    reason = "independent pointer states (selection drag, hidden, icon)"
)]
#[derive(Debug, Default, Clone, Copy)]
struct Mouse {
    pos: PhysicalPosition<f64>,
    cell: (u32, u32),
    held: Option<MouseButton>,
    wheel: WheelAccumulator,
    /// Click counter for word / line selection.
    clicks: Clicks,
    /// A left-button selection drag is in progress.
    selecting: bool,
    /// Next auto-scroll step while dragging past the grid edge.
    autoscroll_at: Option<Instant>,
    /// Press point of an undecided Option gesture (rectangular selection start).
    rect_start: Option<(ViewportPoint, inkterm_term::Side)>,
    /// Pointer hidden while typing (KEY-5).
    hidden: bool,
    /// Pointer shape last set (I-beam, arrow in a mouse mode, open / closed hand for carry).
    icon: Option<CursorIcon>,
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
    /// Look settings (theme, plain mode, style, lamp, accessibility overrides).
    look: Look,
    /// Lamp parameters of the preset (and `--lamp-follow-ms`) before the candidate and the
    /// `--lamp-set` overrides.
    base_lamp: LampParams,
    lamp_candidate: LampCandidate,
    lamp_set: Vec<(String, f32)>,
    /// `colors.mode`.
    mode: ColorMode,
    cursor_skin: CursorSkin,
    /// Forced by `--reduce-motion` / `--increase-contrast` (OR with the system setting).
    force_reduce_motion: bool,
    force_increase_contrast: bool,
    follow_system: bool,
    /// `--focus on|off`: key status pinned.
    pinned_focus: Option<bool>,
    skin: Skin,
    map_worker: MapWorker,
    /// Flicker clock origin.
    clock0: Instant,
    /// Time of the last skin step.
    last_step: Instant,
    /// The skin was animating after the last rendered frame.
    was_animating: bool,
    /// The pane may have changed (wakeup, input, resize): take a snapshot on the next redraw.
    snapshot_due: bool,
    /// The surface had no drawable at the last attempt (cleared by the next presented frame).
    no_drawable: bool,
    /// Flicker multiplier of the last rendered frame.
    last_flicker: f32,
    /// Next time the flicker is evaluated (30 fps cap).
    next_flicker: Option<Instant>,
    /// Since when DECTCEM has hidden the cursor.
    cursor_hidden_since: Option<Instant>,
    /// Cursor blink phase (SPEC 3.8; docs/STACK.md "Cursor blink").
    blink: CursorBlink,
    /// Cursor position of the last snapshot (a move counts as activity for the blink).
    blink_pos: (Option<usize>, usize),
    /// Cursor shape and position, whatever the blink phase (the type-guide dots stay lit
    /// while the I-beam blinks); the renderer gets it only in visible phases.
    drawn_cursor: Option<GridCursor>,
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
    /// System clipboard (created on first use).
    clipboard: Option<arboard::Clipboard>,
    copy_on_select: bool,
    bell_audio: bool,
    last_beep: Option<Instant>,
    /// Font size of the options (Cmd+0 returns to it).
    base_font_size: f32,
    /// Command-line options that shape the layout.
    opts_layout: Options,
    /// Lamp carry (SPEC 3.3 Carry, 3.3.1).
    carry: Carry,
    /// Keys whose press Inkterm consumed (their releases are swallowed).
    consumed: keys::Consumed,
    /// The open search overlay (FR-SEA-1) and whether its bar is drawn on the current rows.
    search: Option<SearchUi>,
    search_drawn: bool,
    /// Link policy (SEC-4) with this machine's host name for `file://` links.
    link_policy: inkterm_term::LinkPolicy,
    /// Links of the current snapshot (computed on Cmd-hover) and the hovered one.
    links: Option<Vec<inkterm_term::DetectedLink>>,
    hover_link: Option<usize>,
    /// Short message on the last row (refused paste) and when it ends.
    notice: Option<(String, Instant)>,
    notice_drawn: bool,
}

/// The winit application.
pub struct App {
    opts: Options,
    proxy: EventLoopProxy<UserEvent>,
    run: Option<Running>,
    started: Instant,
    /// Accessibility display options observer (kept alive while the app runs).
    a11y_observer: Option<a11y::Observer>,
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
            a11y_observer: None,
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
        let mut family = bundled_family();
        for path in &self.opts.font_files {
            let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            family.files.push(Arc::new(data));
        }
        let mut text =
            TextSystem::with_chain(&family, self.opts.font.as_deref(), font_size, assumed_scale)
                .map_err(|e| format!("fonts: {e}"))?;
        if let Some(f) = &self.opts.font
            && !text.chain().iter().any(|c| c.eq_ignore_ascii_case(f))
        {
            tracing::warn!(family = %f, "configured font family not found; using the fallback chain");
        }
        text.set_weight(self.opts.font_weight, self.opts.font_embolden);
        tracing::info!(chain = ?text.chain(), ms = t0.elapsed().as_millis(), "fonts loaded");
        let m = text.metrics();
        let bottom_guess = self.opts.lamp_model.unwrap_or(LampModel::Bottom) == LampModel::Bottom
            && self.opts.lamp != Some(false)
            && !self.opts.plain;
        let (w, h) = Geometry::window_for_grid_with(
            u32::from(self.opts.cols),
            u32::from(self.opts.rows),
            assumed_scale,
            m.cell_w,
            m.cell_h,
            layout_opts(&self.opts, font_size, bottom_guess),
        );
        // Content under a transparent title bar (SPEC 3.9): the strip is the top of the
        // sheet. A light window appearance keeps the native title text dark on the paper
        // (docs/STACK.md "Bottom lamp"); with `--follow-system` the system appearance is kept.
        let mut attrs = Window::default_attributes()
            .with_title(DEFAULT_TITLE)
            .with_inner_size(LogicalSize::new(
                f64::from(w) / f64::from(assumed_scale),
                f64::from(h) / f64::from(assumed_scale),
            ))
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_option_as_alt(OptionAsAlt::OnlyLeft);
        if !self.opts.follow_system {
            attrs = attrs.with_theme(Some(Theme::Light));
        }
        let window = Arc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        window.set_ime_allowed(true);
        // I-beam over the sheet (KEY-6); key repeat instead of the accent chooser (KEY-4).
        window.set_cursor(CursorIcon::Text);
        macos::disable_press_and_hold();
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
        // The skin (SPEC 3) with the spec defaults, or the "ref" preset (D17).
        let o = &self.opts;
        let mut look = Look::preset(o.preset);
        look.theme = if o.follow_system {
            theme_for(window.theme())
        } else {
            o.theme
        };
        look.plain = o.plain;
        look.style = o.ink_style;
        look.lamp_enabled = o.lamp;
        look.flicker_on = !o.no_flicker;
        look.emissive_y = o.emissive_y;
        look.vignette = o.vignette;
        if let Some(ms) = o.follow_ms {
            look.lamp.follow_ms = ms;
        }
        if let Some(soft) = o.lamp_soft {
            look.lamp.soft = soft;
        }
        if let Some(model) = o.lamp_model {
            look.lamp.model = model;
        }
        if let Some(gates) = o.lamp_gates {
            look.lamp.bottom.gates = gates;
        }
        if let Some(floor) = o.lamp_floor {
            look.lamp.bottom.floor = Some(floor);
        }
        let base_lamp = look.lamp;
        look.lamp = lamp_params(base_lamp, o.lamp_candidate, &o.lamp_set)?;
        let sys = a11y::read();
        look.reduce_motion = o.reduce_motion || sys.reduce_motion;
        look.increase_contrast = o.increase_contrast || sys.increase_contrast;
        let eff = look.effective();
        tracing::info!(
            preset = o.preset.name(),
            theme = look.theme.name(),
            style = eff.style.name(),
            plain = look.plain,
            colors = o.colors.name(),
            reduce_motion = look.reduce_motion,
            increase_contrast = look.increase_contrast,
            "look"
        );
        let m = renderer.cell_metrics();
        let geo = Geometry::fit_with(
            config.width,
            config.height,
            scale,
            m.cell_w,
            m.cell_h,
            layout_opts(o, font_size, eff.bottom),
        );
        tracing::info!(
            floor = eff.floor,
            model = look.lamp.model.name(),
            "lamp model"
        );
        renderer.set_layout(&geo);
        renderer.set_look(&eff, o.colors);
        let mut skin = Skin::new();
        skin.set_focused(o.focus.unwrap_or(true));
        skin.set_layout(&geo, &eff);
        skin.update_map(&geo, &eff);
        renderer.upload_ink_map(skin.map());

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
            look,
            base_lamp,
            lamp_candidate: self.opts.lamp_candidate,
            lamp_set: self.opts.lamp_set.clone(),
            mode: self.opts.colors,
            cursor_skin: self.opts.cursor_skin,
            force_reduce_motion: self.opts.reduce_motion,
            force_increase_contrast: self.opts.increase_contrast,
            follow_system: self.opts.follow_system,
            pinned_focus: self.opts.focus,
            skin,
            map_worker: MapWorker::spawn(self.proxy.clone())?,
            clock0: Instant::now(),
            last_step: Instant::now(),
            was_animating: false,
            last_flicker: 1.0,
            no_drawable: false,
            snapshot_due: true,
            next_flicker: None,
            cursor_hidden_since: None,
            blink: CursorBlink::new(
                BlinkConfig {
                    enabled: self.opts.cursor_blink,
                    idle_timeout: self.opts.cursor_blink_timeout,
                    ..BlinkConfig::default()
                },
                Instant::now(),
            ),
            blink_pos: (None, 0),
            drawn_cursor: None,
            font_size,
            term,
            snap: Snapshot::default(),
            modifiers: WinitModifiers::default(),
            focused: self.opts.focus.unwrap_or(true),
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
            clipboard: None,
            copy_on_select: self.opts.copy_on_select,
            bell_audio: self.opts.bell_audio,
            last_beep: None,
            base_font_size: font_size,
            opts_layout: self.opts.clone(),
            carry: Carry::default(),
            consumed: keys::Consumed::default(),
            search: None,
            search_drawn: false,
            link_policy: inkterm_term::LinkPolicy {
                local_hosts: macos::host_name().into_iter().collect(),
                ..inkterm_term::LinkPolicy::default()
            },
            links: None,
            hover_link: None,
            notice: None,
            notice_drawn: false,
        })
    }

    fn next_deadline(&self) -> Option<Instant> {
        let shot = self.opts.shot.as_ref().map(|(d, _)| self.started + *d);
        let exit = self.opts.exit_after.map(|d| self.started + d);
        let paced = self.run.as_ref().and_then(|r| r.paced_redraw);
        let skin = self.run.as_ref().and_then(Running::skin_deadline);
        [shot, exit, paced, skin].into_iter().flatten().min()
    }

    fn handle_deadlines(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if let Some(r) = &mut self.run
            && r.paced_redraw.is_some_and(|t| now >= t)
        {
            r.paced_redraw = None;
            r.redraw();
        }
        if let Some(r) = &mut self.run
            && r.mouse.autoscroll_at.is_some_and(|t| now >= t)
        {
            r.autoscroll_step();
        }
        if let Some(r) = &mut self.run
            && r.skin_deadline().is_some_and(|t| now >= t)
        {
            r.redraw();
        }
        if let Some((d, path)) = self.opts.shot.clone()
            && now >= self.started + d
        {
            self.opts.shot = None;
            if let Some(r) = &mut self.run {
                match r.shot(&path, self.opts.select) {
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
        r.snapshot_due = true;
        for ev in r.term.take_events() {
            match ev {
                TermEvent::Title(t) => {
                    tracing::trace!(title = %t, "title");
                    r.window.set_title(&convert::sanitize_title(&t));
                }
                TermEvent::ResetTitle => r.window.set_title(DEFAULT_TITLE),
                TermEvent::Bell => r.bell(),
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
                TermEvent::ClipboardStore(_, text) => {
                    // OSC 52 write (SEC-2: allowed by default, size-capped by the core).
                    if let Some(cb) = r.clipboard()
                        && let Err(e) = cb.set_text(text)
                    {
                        tracing::warn!("clipboard: {e}");
                    }
                }
                TermEvent::ClipboardLoadRequest(_) => r.clipboard_load_request(),
                TermEvent::Cwd { .. }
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

/// Cells `col - 1 ..= col + 1` of a row (`None` outside it), compared before and after a
/// snapshot to find freshly printed cells next to the cursor.
fn strike_window(cells: &[GridCell], col: usize) -> [Option<GridCell>; 2 * STRIKE_REACH + 1] {
    std::array::from_fn(|k| {
        (col + k)
            .checked_sub(STRIKE_REACH)
            .and_then(|c| cells.get(c).copied())
    })
}

/// Interval of flicker-only frames (30 fps cap, SPEC 3.3).
fn flicker_interval() -> Duration {
    Duration::from_secs_f32(1.0 / FLICKER_FPS)
}

/// Lamp parameters: preset, then the cone candidate, then explicit `--lamp-set` values.
fn lamp_params(
    base: LampParams,
    candidate: LampCandidate,
    overrides: &[(String, f32)],
) -> Result<LampParams, String> {
    let mut lamp = candidate.apply(base);
    for (name, value) in overrides {
        lamp.set(name, *value)?;
    }
    Ok(lamp)
}

/// Layout options from the command line (SPEC 3.2 `window.desk_margin`, 3.9 title bar
/// strip, 3.3.3 fixture padding while the bottom model's fixture is shown).
fn layout_opts(o: &Options, font_pt: f32, fixture: bool) -> LayoutOpts {
    LayoutOpts {
        desk_margin_pt: o.desk_margin,
        top_inset_pt: TITLEBAR_PT,
        font_pt,
        fixture,
    }
}

/// Theme for a macOS appearance (`appearance.follow_system`, SPEC 3.10).
fn theme_for(t: Option<Theme>) -> ThemeKind {
    match t {
        Some(Theme::Light) => ThemeKind::Daylight,
        _ => ThemeKind::Lamp,
    }
}

impl Running {
    /// The effective look (theme, plain mode and accessibility overrides resolved).
    fn eff(&self) -> EffectiveLook {
        self.look.effective()
    }

    /// Applies a changed look: pass A is rebuilt if the effective look changed, the ink-state
    /// map is recomputed, a frame is drawn.
    fn apply_look(&mut self) {
        self.sync_palette();
        // Lamp off or plain mode ends a carry (SPEC 3.3 Carry "Ends immediately").
        if !self.carry_enabled() {
            self.end_carry();
        }
        let eff = self.eff();
        self.renderer.set_look(&eff, self.mode);
        self.skin.settings_changed();
        self.force_frame = true;
        // The bottom padding holds the fixture only while it is shown (SPEC 3.3.3).
        self.relayout();
        tracing::info!(
            theme = self.look.theme.name(),
            lamp = eff.lamp_on,
            plain = self.look.plain,
            style = eff.style.name(),
            reduce_motion = self.look.reduce_motion,
            increase_contrast = self.look.increase_contrast,
            "look changed"
        );
        self.window.request_redraw();
    }

    /// Cmd+L: lamp on / off.
    fn toggle_lamp(&mut self) {
        let notice = shortcuts::toggle_lamp(&mut self.look);
        self.apply_look();
        self.show_notice(notice);
    }

    /// Cmd+Shift+L: lamp / daylight theme (the lamp switch returns to the theme default).
    fn toggle_theme(&mut self) {
        self.look.theme = match self.look.theme {
            ThemeKind::Lamp => ThemeKind::Daylight,
            ThemeKind::Daylight => ThemeKind::Lamp,
        };
        self.look.lamp_enabled = None;
        self.apply_look();
        self.show_notice(match self.look.theme {
            ThemeKind::Daylight => " daylight theme (Cmd+Shift+L: lamp theme) ",
            ThemeKind::Lamp => " lamp theme ",
        });
    }

    /// Cmd+Option+Shift+1 / 2 / 9 / 0: lamp cone candidate a / b / spec / default (D52,
    /// temporary).
    fn set_lamp_candidate(&mut self, candidate: LampCandidate) {
        match lamp_params(self.base_lamp, candidate, &self.lamp_set) {
            Ok(lamp) => {
                self.lamp_candidate = candidate;
                self.look.lamp = lamp;
                tracing::info!(
                    candidate = candidate.name(),
                    half_angle = lamp.half_angle,
                    band_height = lamp.band_height,
                    "lamp candidate"
                );
                self.apply_look();
            }
            Err(e) => tracing::warn!("lamp candidate: {e}"),
        }
    }

    /// Cmd+Option+Shift+M: lamp model bottom / fan (temporary comparison shortcut).
    fn cycle_lamp_model(&mut self) {
        self.look.lamp.model = match self.look.lamp.model {
            LampModel::Bottom => LampModel::Fan,
            LampModel::Fan => LampModel::Bottom,
        };
        self.base_lamp.model = self.look.lamp.model;
        self.apply_look();
        // The pose and the cursor shape depend on the model.
        let eff = self.eff();
        self.skin.set_layout(&self.geo, &eff);
        self.set_drawn_cursor();
        tracing::info!(model = self.look.lamp.model.name(), "lamp model");
    }

    /// Cmd+Option+Shift+G: bottom gates mock / midway / strict (temporary).
    fn cycle_bottom_gates(&mut self) {
        self.look.lamp.bottom.gates = self.look.lamp.bottom.gates.next();
        self.base_lamp.bottom.gates = self.look.lamp.bottom.gates;
        self.apply_look();
        tracing::info!(
            gates = self.look.lamp.bottom.gates.name(),
            floor = self.eff().floor,
            "bottom gates"
        );
    }

    /// Cmd+Option+Shift+B: cursor blink on / off (temporary).
    fn toggle_blink(&mut self) {
        let mut cfg = self.blink.config();
        cfg.enabled = !cfg.enabled;
        self.blink.set_config(cfg, Instant::now());
        self.set_drawn_cursor();
        self.window.request_redraw();
        tracing::info!(blink = cfg.enabled, "cursor blink");
    }

    /// Cmd+Option+Shift+S: soft lamp on / off (D55, temporary).
    fn toggle_soft_lamp(&mut self) {
        self.base_lamp.soft = !self.base_lamp.soft;
        self.set_lamp_candidate(self.lamp_candidate);
    }

    /// Cmd+Shift+P: plain mode; the underlying settings are kept and restored on exit.
    fn toggle_plain(&mut self) {
        self.look.plain = !self.look.plain;
        self.apply_look();
        self.show_notice(if self.look.plain {
            " plain mode on (Cmd+Shift+P or Cmd+L: back to the lamp) "
        } else {
            " plain mode off "
        });
    }

    /// The macOS accessibility display options changed.
    fn accessibility_changed(&mut self) {
        let sys = a11y::read();
        let reduce = self.force_reduce_motion || sys.reduce_motion;
        let contrast = self.force_increase_contrast || sys.increase_contrast;
        if (reduce, contrast) != (self.look.reduce_motion, self.look.increase_contrast) {
            self.look.reduce_motion = reduce;
            self.look.increase_contrast = contrast;
            self.apply_look();
        }
    }

    /// macOS appearance changed (`--follow-system`).
    fn system_theme(&mut self, theme: Theme) {
        if !self.follow_system {
            return;
        }
        let kind = theme_for(Some(theme));
        if kind != self.look.theme {
            self.look.theme = kind;
            self.look.lamp_enabled = None;
            self.apply_look();
        }
    }

    /// When the skin needs a frame without other input: flicker (30 fps), the end of the
    /// hidden-cursor delay, the next blink phase (none while steady, so an idle window with
    /// a steady cursor renders no frames).
    fn skin_deadline(&self) -> Option<Instant> {
        if (self.occluded || self.no_drawable) && !self.render_occluded {
            return None;
        }
        let flicker = (self.flicker_running() && !self.was_animating)
            .then(|| self.next_flicker.unwrap_or_else(Instant::now));
        let hidden = self
            .cursor_hidden_since
            .filter(|_| self.look.lamp.reading_mode && !self.skin.reading())
            .map(|t| t + HIDDEN_CURSOR_READING);
        let notice = self.notice.as_ref().map(|(_, until)| *until);
        [
            flicker,
            hidden,
            self.blink.deadline(),
            notice,
            self.mouse.autoscroll_at,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn flicker_running(&self) -> bool {
        self.skin.flickering(&self.eff())
            && (self.render_occluded || !(self.occluded || self.no_drawable))
    }

    /// Copies the snapshot and converts damaged rows; starts strike animations for cells
    /// printed next to the cursor and moves ink states with their lines.
    fn update_content(&mut self, now: Instant) {
        let eff = self.eff();
        let mut cursor_changed = false;
        // The snapshot is copied only after a pane wakeup or input: flicker and animation
        // frames reuse it (idle CPU, SPEC 9).
        if self.snapshot_due && self.term.snapshot_into(&mut self.snap) {
            self.snapshot_due = false;
            let cols = self.geo.cols as usize;
            let mut damage = convert::damaged_rows(&self.snap.damage, self.geo.rows as usize);
            if self.snap.modes.reverse_video != self.reverse_video {
                // DECSCNM changes every row, whatever the core reports as damaged.
                self.reverse_video = self.snap.modes.reverse_video;
                damage = (0..self.geo.rows as usize).collect();
            }
            let cur = self.snap.cursor;
            let watch_row = cur
                .row
                .filter(|_| eff.strike && self.snap.display_offset == 0);
            for row in damage {
                let before = (watch_row == Some(row))
                    .then(|| self.renderer.row(row))
                    .flatten()
                    .map(|r| (r.line_id, strike_window(&r.cells, cur.col)));
                if let Some(out) = self.renderer.row_mut(row) {
                    convert::row_into(&self.snap, row, cols, out);
                }
                if let (Some((id, old)), Some(new)) = (before, self.renderer.row(row))
                    && id == new.line_id
                {
                    let new_cells = strike_window(&new.cells, cur.col);
                    for (k, (o, n)) in old.iter().zip(new_cells).enumerate() {
                        if let Some(n) = n
                            && *o != Some(n)
                            && n.ch != ' '
                            && let Some(col) = (cur.col + k).checked_sub(STRIKE_REACH)
                        {
                            let col = u32::try_from(col).unwrap_or(u32::MAX);
                            self.skin.strike(&eff, col, u32::try_from(row).unwrap_or(0));
                        }
                    }
                }
            }
            let ids: Vec<u64> = (0..self.geo.rows as usize)
                .map(|r| self.renderer.row(r).map_or(r as u64, |row| row.line_id))
                .collect();
            self.skin.sync_lines(&ids);
            self.renderer
                .set_selection(&convert::selection_spans(&self.snap));
            self.notice_drawn = false;
            self.search_drawn = false;
            self.links = None;
            self.refresh_marks();
            cursor_changed = true;
            let pos = (cur.row, cur.col);
            if pos != self.blink_pos {
                // Output moved the cursor (echo, a program redrawing): steady for a moment.
                self.blink_pos = pos;
                self.blink.activity(now);
            }
        }
        self.update_lamp(now);
        // Blink: the application's choice (DECSCUSR, mode 12), else `cursor.blink`.
        let inputs = convert::blink_inputs(
            &self.snap,
            self.hold.is_some(),
            BlinkInputs {
                requested: None,
                focused: self.focused,
                shown: true,
                drawable: self.render_occluded || !(self.occluded || self.no_drawable),
                reduce_motion: self.look.reduce_motion,
            },
        );
        if self.blink.update(now, inputs) {
            cursor_changed = true;
        }
        if cursor_changed {
            self.set_drawn_cursor();
        }
        self.update_notice(now);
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
            self.drawn_cursor = None;
            self.renderer.set_cursor(None);
        }
    }

    fn set_drawn_cursor(&mut self) {
        let bottom = self.look.lamp.model == LampModel::Bottom;
        let c = convert::cursor(&self.snap, self.focused, self.cursor_skin)
            .filter(|_| self.hold.is_none())
            .map(|mut c| {
                // The bottom model's cursor is a plain I-beam; its dots are on the fixture.
                if bottom && c.style == CursorStyle::Guide {
                    c.style = CursorStyle::IBeam;
                }
                c
            });
        self.drawn_cursor = c;
        // Only the overlay changes: the renderer rebuilds the cursor instances, no row.
        self.renderer.set_cursor(c.filter(|_| self.blink.visible()));
        if let Some(c) = c {
            // IME candidate window at the cursor cell (WIN-14).
            let x = f64::from(self.geo.grid_x + c.col as f32 * self.geo.cell_w);
            let y = f64::from(self.geo.grid_y + c.row as f32 * self.geo.cell_h);
            self.window.set_ime_cursor_area(
                PhysicalPosition::new(x, y),
                PhysicalSize::new(f64::from(self.geo.cell_w), f64::from(self.geo.cell_h)),
            );
        }
    }

    /// Draws, keeps or removes the notice on the last row.
    fn update_notice(&mut self, now: Instant) {
        let row = self.geo.rows.saturating_sub(1) as usize;
        let cols = self.geo.cols as usize;
        match &self.notice {
            Some((_, until)) if now >= *until => {
                self.notice = None;
                if let Some(out) = self.renderer.row_mut(row) {
                    convert::row_into(&self.snap, row, cols, out);
                }
            }
            Some((msg, _)) if !self.notice_drawn => {
                let len = msg.chars().count().min(cols);
                if let Some(out) = self.renderer.row_mut(row) {
                    convert::row_into(&self.snap, row, cols, out);
                    out.write_str(cols - len, msg, TermColor::Default, flags::REVERSE);
                }
                self.notice_drawn = true;
            }
            _ => {}
        }
        // The search bar on the top row (FR-SEA-1; interim text bar until the M4 overlay
        // layer draws the 3.9 pill).
        if let Some(ui) = &self.search
            && !self.search_drawn
        {
            let bar = ui.bar(self.term.search_status());
            let len = bar.chars().count().min(cols);
            if let Some(out) = self.renderer.row_mut(0) {
                convert::row_into(&self.snap, 0, cols, out);
                out.write_str(cols - len, &bar, TermColor::Default, flags::REVERSE);
            }
            self.search_drawn = true;
        }
    }

    /// Removes the notice now (hover target overlay).
    fn clear_notice(&mut self) {
        if self.notice.take().is_some() {
            let row = self.geo.rows.saturating_sub(1) as usize;
            let cols = self.geo.cols as usize;
            if let Some(out) = self.renderer.row_mut(row) {
                convert::row_into(&self.snap, row, cols, out);
            }
            self.force_frame = true;
            self.window.request_redraw();
        }
    }

    /// Search highlights and the hovered link as renderer marks (SPEC 3.9, FR-LNK-1).
    fn refresh_marks(&mut self) {
        use inkterm_render::content::MarkKind;
        let mut marks = Vec::new();
        let cols = self.snap.cols;
        if self.search.is_some() {
            let focused = self.term.search_focused();
            for m in self.term.search_viewport_matches() {
                if Some(m) == focused {
                    continue;
                }
                if let Some(r) = search::range_rows(&self.snap, &m) {
                    search::push_marks(&mut marks, r, cols, MarkKind::Match);
                }
            }
            if let Some(r) = focused.and_then(|f| search::range_rows(&self.snap, &f)) {
                search::push_marks(&mut marks, r, cols, MarkKind::FocusedMatch);
            }
        }
        if let (Some(i), Some(links)) = (self.hover_link, &self.links)
            && let Some(l) = links.get(i)
        {
            search::push_viewport(
                &mut marks,
                l.start,
                l.end,
                self.snap.rows,
                cols,
                MarkKind::Link,
            );
        }
        self.renderer.set_marks(&marks);
    }

    /// Cmd+F: opens the search overlay (reading-mode light while open, SPEC 3.3).
    fn open_search(&mut self) {
        self.end_carry();
        if self.search.is_none() {
            self.search = Some(SearchUi {
                saved_offset: self.snap.display_offset,
                ..SearchUi::default()
            });
        }
        self.search_changed();
    }

    /// Esc: closes the overlay and restores the viewport it opened on.
    fn close_search(&mut self) {
        let Some(ui) = self.search.take() else { return };
        let _ = self.term.set_search_query(None);
        self.term.scroll(Scroll::Bottom);
        if ui.saved_offset > 0 {
            self.term.scroll(Scroll::Lines(
                i32::try_from(ui.saved_offset).unwrap_or(i32::MAX),
            ));
        }
        let cols = self.geo.cols as usize;
        if let Some(out) = self.renderer.row_mut(0) {
            convert::row_into(&self.snap, 0, cols, out);
        }
        self.search_changed();
    }

    /// The query or its switches changed: re-run it and focus the nearest match above.
    fn search_edit(&mut self) {
        let Some(ui) = &mut self.search else { return };
        let q = ui.query();
        ui.invalid = self.term.set_search_query(q.as_ref()).is_err();
        if q.is_some() && !ui.invalid {
            let _ = self.term.search_next_range(Direction::Backward);
        }
        self.search_changed();
    }

    /// Enter / Cmd+G (older, `Backward`) and Shift+Enter / Cmd+Shift+G (newer), wrapping.
    fn search_step(&mut self, older: bool) {
        if self.search.is_some() {
            let dir = if older {
                Direction::Backward
            } else {
                Direction::Forward
            };
            let _ = self.term.search_next_range(dir);
            self.search_changed();
        }
    }

    fn search_changed(&mut self) {
        self.search_drawn = false;
        self.snapshot_due = true;
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Keys while the search overlay is open: they edit the query and never reach the PTY.
    /// Returns `true` when the key was handled.
    fn search_key(&mut self, event: &KeyEvent, mods: inkterm_input::Modifiers) -> bool {
        if self.search.is_none() || mods.super_key() || mods.ctrl() {
            return false;
        }
        match &event.logical_key {
            WKey::Named(WNamed::Escape) => self.close_search(),
            WKey::Named(WNamed::Enter) => self.search_step(!mods.shift()),
            WKey::Named(WNamed::Backspace) => {
                if let Some(ui) = &mut self.search {
                    ui.query.pop();
                }
                self.search_edit();
            }
            WKey::Named(WNamed::Shift | WNamed::Alt | WNamed::Control | WNamed::Super) => {}
            _ => {
                if let Some(text) = event
                    .text
                    .as_ref()
                    .filter(|t| !t.chars().any(char::is_control))
                {
                    self.search_type(text);
                }
            }
        }
        true
    }

    /// Text typed into the search field (keys or IME commit).
    fn search_type(&mut self, text: &str) {
        if let Some(ui) = &mut self.search
            && ui.query.len() + text.len() <= 4096
        {
            ui.query.push_str(text);
        }
        self.search_edit();
    }

    /// Cmd-hover over links (FR-LNK-1): underline and show the target; nothing opens.
    fn update_link_hover(&mut self) {
        let mods = keys::modifiers(self.modifiers);
        // Links work while the lamp is held too (SPEC 3.3 Carry).
        let hover = if mods.super_key() {
            if self.links.is_none() {
                self.links = Some(self.term.detect_links(&self.link_policy));
            }
            let (p, _) = self.pointer_point();
            self.links.as_ref().and_then(|ls| {
                ls.iter()
                    .position(|l| search::contains(l.start, l.end, p.row, p.col))
            })
        } else {
            None
        };
        if hover == self.hover_link {
            return;
        }
        self.hover_link = hover;
        match hover.and_then(|i| self.links.as_ref().and_then(|l| l.get(i))) {
            Some(l) => {
                let target = match &l.target {
                    inkterm_term::LinkTarget::Url(u) => u.clone(),
                    inkterm_term::LinkTarget::File(p) => {
                        format!("reveal in Finder: {}", p.display())
                    }
                };
                let msg = format!(" {} ", convert::sanitize_title(&target));
                self.notice = Some((msg, Instant::now() + Duration::from_secs(3600)));
                self.notice_drawn = false;
            }
            None => self.clear_notice(),
        }
        self.refresh_marks();
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Cmd-click on the hovered link: opens it (SEC-4: allowed scheme, `file://` revealed in
    /// Finder, never executed). Returns `true` when a link was under the pointer.
    fn click_link(&mut self) -> bool {
        let Some(link) = self
            .hover_link
            .and_then(|i| self.links.as_ref().and_then(|l| l.get(i)))
        else {
            return false;
        };
        macos::open_link(&link.target);
        true
    }

    /// Shows `msg` on the last row for a few seconds.
    fn show_notice(&mut self, msg: &str) {
        self.notice = Some((msg.to_owned(), Instant::now() + NOTICE_FOR));
        self.notice_drawn = false;
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// BEL: system beep (BEL-1, rate-limited) and a Dock bounce when inactive (BEL-3).
    fn bell(&mut self) {
        let now = Instant::now();
        if self.bell_audio && self.last_beep.is_none_or(|t| now >= t + BEEP_EVERY) {
            self.last_beep = Some(now);
            macos::beep();
        }
        if !self.focused {
            self.window
                .request_user_attention(Some(UserAttentionType::Informational));
        }
    }

    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            match arboard::Clipboard::new() {
                Ok(c) => self.clipboard = Some(c),
                Err(e) => tracing::warn!("clipboard: {e}"),
            }
        }
        self.clipboard.as_mut()
    }

    /// Cmd+C and copy-on-select: the selection as text (wrapped lines joined, trailing
    /// spaces trimmed by the core).
    fn copy_selection(&mut self) {
        let Some(text) = self.term.selection_text().filter(|t| !t.is_empty()) else {
            return;
        };
        if let Some(cb) = self.clipboard()
            && let Err(e) = cb.set_text(text)
        {
            tracing::warn!("clipboard: {e}");
        }
    }

    /// OSC 52 read (SEC-2): asks, naming the pane's program, then answers with the clipboard
    /// or declines. Nothing is sent without the user's yes.
    fn clipboard_load_request(&mut self) {
        let who = self
            .term
            .foreground_job()
            .or_else(|| self.term.child_pid())
            .and_then(macos::process_name)
            .map(|n| inkterm_term::sanitize_text(&n, 256))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "the program".to_owned());
        let title = convert::sanitize_title(&self.window.title());
        if macos::confirm_clipboard_read(&who, &title) {
            let text = self
                .clipboard()
                .and_then(|cb| cb.get_text().ok())
                .unwrap_or_default();
            self.term.answer_clipboard_load(&text);
        } else {
            self.term.deny_clipboard_load();
        }
    }

    /// Colour queries (OSC 4/10/11/12) answer with the exact-mode colours of the theme
    /// (FR-VT-5): xterm's 16 colours, ink as foreground and cursor, the paper as background.
    fn sync_palette(&self) {
        use inkterm_render::model::palette::XTERM_16;
        let rgb = |v: u32| inkterm_term::Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8);
        let paper = match self.look.theme {
            ThemeKind::Lamp => 0xEA_DB_D0,
            ThemeKind::Daylight => 0xEF_E6_D6,
        };
        let ink = inkterm_render::model::look::INK_BLACK;
        self.term.set_palette(inkterm_term::Palette {
            foreground: rgb(ink),
            background: rgb(paper),
            cursor: rgb(ink),
            ansi: XTERM_16.map(rgb),
        });
    }

    /// Cmd+V.
    fn paste_clipboard(&mut self) {
        let text = self.clipboard().and_then(|cb| cb.get_text().ok());
        if let Some(text) = text {
            self.paste_text(&text);
        }
    }

    /// Paste and drag-and-drop (SEC-3): bracketed when the application asked for it.
    fn paste_text(&mut self, text: &str) {
        if let Some(line) = paste::into_search(text, self.search.is_some()) {
            self.search_type(&line);
            return;
        }
        // Paste into the PTY returns a carried lamp (SPEC 3.3 Carry "Release" b).
        if self.carry.paste() {
            self.return_lamp();
        }
        let bracketed = self.term.input_modes().bracketed_paste;
        let bytes = match paste::plan(text, bracketed) {
            paste::Plan::Empty => return,
            paste::Plan::Send(bytes) => bytes,
            paste::Plan::Confirm {
                preview,
                bytes,
                reason,
            } => {
                // SEC-3: show the text with control characters made visible, paste only on
                // confirmation.
                let message = match reason {
                    paste::Reason::MultiLine => {
                        "Paste several lines? The shell runs each line as a command."
                    }
                    paste::Reason::Controls => "Paste text that contains control characters?",
                };
                if !macos::confirm_paste(message, &preview) {
                    return;
                }
                bytes
            }
        };
        self.typed();
        if self.snap.display_offset > 0 {
            self.term.scroll(Scroll::Bottom);
        }
        self.write(&bytes);
    }

    /// Selects everything, history included (Cmd+A).
    fn select_all(&mut self) {
        use inkterm_term::{SelectionKind, Side};
        let last = self.geo.cols.saturating_sub(1) as usize;
        self.term.start_selection(
            SelectionKind::Simple,
            ViewportPoint {
                row: i64::MIN / 4,
                col: 0,
            },
            Side::Left,
        );
        self.term.update_selection(
            ViewportPoint {
                row: i64::MAX / 4,
                col: last,
            },
            Side::Right,
        );
        self.selection_changed();
    }

    fn selection_changed(&mut self) {
        self.snapshot_due = true;
        self.window.request_redraw();
    }

    /// Cmd+= / Cmd+- / Cmd+0 (WIN-7): `None` returns to the configured size.
    fn zoom(&mut self, delta: Option<f32>) {
        let size = delta
            .map_or(self.base_font_size, |d| self.font_size + d)
            .clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
        if (size - self.font_size).abs() < f32::EPSILON {
            return;
        }
        self.font_size = size;
        let scale = self.window.scale_factor() as f32;
        self.scale_changed(scale);
        tracing::info!(size, "font size");
    }

    /// Cmd+Ctrl+F: native fullscreen (WIN-8).
    fn toggle_fullscreen(&self) {
        let full = self.window.fullscreen().is_some();
        self.window
            .set_fullscreen((!full).then_some(Fullscreen::Borderless(None)));
    }

    /// Whether the window may close: asks when a program other than the shell runs in the
    /// foreground (FR-PTY-5).
    fn may_close(&self) -> bool {
        if self.hold.is_some() {
            return true;
        }
        match self.term.foreground_job() {
            Some(pgid) => {
                let name = macos::process_name(pgid).unwrap_or_else(|| "a program".to_owned());
                macos::confirm_close(&name)
            }
            None => true,
        }
    }

    /// Shows the pointer again after typing hid it.
    fn show_pointer(&mut self) {
        if self.mouse.hidden {
            self.mouse.hidden = false;
            self.window.set_cursor_visible(true);
        }
    }

    /// I-beam over the text, arrow while an application has the mouse and Shift is up.
    fn update_pointer_icon(&mut self) {
        let mods = keys::modifiers(self.modifiers);
        let app_mouse = keys::mouse_mode(&self.term.input_modes()).is_some();
        let icon = if self.carry.held() {
            // Closed hand while carried (SPEC 3.3 Carry).
            CursorIcon::Grabbing
        } else if self.carry_enabled()
            && mods.alt()
            && !mods.ctrl()
            && !mods.super_key()
            && (!app_mouse || mods.shift())
            && self.pointer_on_lit()
        {
            // Open hand over the lit area while the carry modifier is held.
            CursorIcon::Grab
        } else if app_mouse && !mods.shift() {
            CursorIcon::Default
        } else {
            CursorIcon::Text
        };
        if self.mouse.icon != Some(icon) {
            self.mouse.icon = Some(icon);
            self.window.set_cursor(icon);
        }
    }

    /// Carry is possible: lamp on (not plain mode, not lamp off) (SPEC 3.3 Carry "Disabled").
    fn carry_enabled(&self) -> bool {
        self.eff().lamp_on
    }

    /// The pointer is on the lit area: a grid cell of the focused sheet whose ink state is
    /// dark (SPEC 3.3 Carry "Lit area"; the whole sheet with the bottom model).
    fn pointer_on_lit(&self) -> bool {
        let x = self.mouse.pos.x as f32 - self.geo.grid_x;
        let y = self.mouse.pos.y as f32 - self.geo.grid_y;
        if x < 0.0 || y < 0.0 {
            return false;
        }
        let (col, row) = ((x / self.geo.cell_w) as u32, (y / self.geo.cell_h) as u32);
        col < self.geo.cols && row < self.geo.rows && self.skin.map().get(col, row) == STATE_DARK
    }

    /// The carried lamp's target: the pointer (px).
    fn carry_follow(&mut self, transition: Transition) {
        let eff = self.eff();
        let (x, y) = (self.mouse.pos.x as f32, self.mouse.pos.y as f32);
        self.skin
            .move_target(&self.geo, &eff, LampTarget::Point { x, y }, transition);
        self.window.request_redraw();
    }

    /// Returns the lamp to the text cursor: always eased (SPEC 3.3 Carry "Return").
    fn return_lamp(&mut self) {
        let eff = self.eff();
        let c = self.snap.cursor;
        if let Some(row) = c.row {
            let col = u32::try_from(c.col)
                .unwrap_or(0)
                .min(self.geo.cols.saturating_sub(1));
            let row = u32::try_from(row).unwrap_or(0);
            self.skin.move_target(
                &self.geo,
                &eff,
                LampTarget::Cell { col, row },
                Transition::Sweep,
            );
        }
        self.update_pointer_icon();
        self.window.request_redraw();
    }

    /// Ends a carry without a key ("Ends immediately"): the lamp returns, eased.
    fn end_carry(&mut self) {
        if self.carry.end() {
            self.return_lamp();
        }
    }

    /// Viewport point and cell side under the pointer, clamped to the grid.
    fn pointer_point(&self) -> (ViewportPoint, inkterm_term::Side) {
        let x = (self.mouse.pos.x as f32 - self.geo.grid_x).max(0.0);
        let y = self.mouse.pos.y as f32 - self.geo.grid_y;
        let col = ((x / self.geo.cell_w) as usize).min(self.geo.cols.saturating_sub(1) as usize);
        let row = ((y / self.geo.cell_h).floor() as i64).clamp(0, i64::from(self.geo.rows) - 1);
        (ViewportPoint { row, col }, select::side(x, self.geo.cell_w))
    }

    /// One auto-scroll step while a selection drag is past the top or bottom edge.
    fn autoscroll_step(&mut self) {
        let now = Instant::now();
        if !self.mouse.selecting {
            self.mouse.autoscroll_at = None;
            return;
        }
        let top = self.geo.grid_y;
        let bottom = top + self.geo.rows as f32 * self.geo.cell_h;
        match select::autoscroll(self.mouse.pos.y as f32, top, bottom) {
            Some(n) => {
                self.term.scroll(Scroll::Lines(n));
                let (p, side) = self.pointer_point();
                self.term.update_selection(p, side);
                self.mouse.autoscroll_at = Some(now + select::AUTOSCROLL_EVERY);
                self.selection_changed();
            }
            None => self.mouse.autoscroll_at = None,
        }
    }

    /// Typing: the cursor is shown at once and stays steady while keys arrive (SPEC 3.8).
    fn typed(&mut self) {
        if self.blink.activity(Instant::now()) {
            self.set_drawn_cursor();
            self.window.request_redraw();
        }
        // Typing clears the selection (SEL-10) and hides the pointer (KEY-5).
        if self.snap.selection.is_some() {
            self.term.clear_selection();
            self.selection_changed();
        }
        if !self.mouse.hidden {
            self.mouse.hidden = true;
            self.window.set_cursor_visible(false);
        }
    }

    /// Lamp target and reading mode (SPEC 3.3): the lamp follows the visible cursor; it reads
    /// when the viewport is scrolled back past the cursor or the cursor has been hidden for
    /// more than 500 ms.
    fn update_lamp(&mut self, now: Instant) {
        let c = self.snap.cursor;
        if c.visible {
            self.cursor_hidden_since = None;
        } else if self.cursor_hidden_since.is_none() {
            self.cursor_hidden_since = Some(now);
        }
        let hidden_long = self
            .cursor_hidden_since
            .is_some_and(|t| now >= t + HIDDEN_CURSOR_READING);
        let scrolled_away = self.snap.display_offset > 0 && c.row.is_none();
        // While carried the reading-mode triggers are suspended and the lamp stays with the
        // pointer (SPEC 3.3 Carry).
        let held = self.carry.held();
        let reading = !held
            && self.look.lamp.reading_mode
            && (scrolled_away || hidden_long || self.search.is_some());
        self.skin.set_reading(reading);
        if !held
            && c.visible
            && let Some(row) = c.row
        {
            let eff = self.eff();
            let col = u32::try_from(c.col)
                .unwrap_or(0)
                .min(self.geo.cols.saturating_sub(1));
            let row = u32::try_from(row).unwrap_or(0);
            self.skin.set_cursor(&self.geo, &eff, Some((col, row)));
        }
    }

    fn frame_params(&self) -> FrameParams {
        let dots = self
            .drawn_cursor
            .filter(|c| c.style == CursorStyle::Guide && c.focused)
            .map(|c| (c.col, c.row));
        self.skin
            .frame(&self.geo, &self.eff(), self.flicker_running(), dots)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one frame: content, skin step, map, present or offscreen fallback, stats"
    )]
    fn redraw(&mut self) {
        if self.occluded && !self.render_occluded {
            // No animation runs while occluded (SPEC 3.11); it resumes from here.
            self.was_animating = false;
            return;
        }
        let now = Instant::now();
        self.update_content(now);
        let eff = self.eff();
        // The skin advances by real frame time; the first frame after an idle period starts
        // the motion from where it is (dt = 0) instead of jumping by the idle time.
        let dt = if self.was_animating {
            (now - self.last_step).as_secs_f32()
        } else {
            0.0
        };
        self.last_step = now;
        self.skin.set_clock((now - self.clock0).as_secs_f32());
        self.skin.step(&eff, dt);
        // Ink-state map: computed on the map thread from the light of an earlier frame and
        // uploaded here when it arrives (one frame of latency, D56).
        let t_map = Instant::now();
        let mut map_changed = false;
        while let Ok(result) = self.map_worker.results.try_recv() {
            if self.skin.finish_map_job(result) {
                map_changed = true;
            }
        }
        if map_changed {
            self.renderer.upload_ink_map(self.skin.map());
        }
        let map_us = t_map.elapsed().as_secs_f64() * 1e6;
        let animating = self.skin.animating();
        // Flicker: evaluated at most every 1/30 s; a frame is drawn only when the brightness
        // moved by a visible step.
        let mut flicker_due = false;
        if !self.flicker_running() {
            self.next_flicker = None;
        } else if self
            .next_flicker
            .is_none_or(|t| now + Duration::from_millis(2) >= t)
        {
            self.next_flicker = Some(now + flicker_interval());
            flicker_due =
                (self.skin.flicker_value(&eff, true) - self.last_flicker).abs() >= FLICKER_MIN_STEP;
        }
        if !self.renderer.needs_frame()
            && !self.force_frame
            && !map_changed
            && !self.was_animating
            && !animating
            && !flicker_due
        {
            // Nothing to draw: a dropped (stale) map result is recomputed now rather than at
            // the next input.
            if let Some(job) = self.skin.map_job_after_redraw(&self.geo, &eff, false) {
                self.map_worker.submit(job);
            }
            return;
        }
        self.was_animating = animating;
        let frame = self.frame_params();
        self.last_flicker = frame.flicker;
        // While occluded (`--render-occluded` only) there is no drawable: skip the attempt.
        let current = if self.occluded {
            wgpu::CurrentSurfaceTexture::Occluded
        } else {
            self.surface.get_current_texture()
        };
        let tex = match current {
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
                    // No drawable (display asleep, hidden): no animation frames until an
                    // event (occlusion, focus, resize, output) brings the window back.
                    self.no_drawable = true;
                    self.was_animating = false;
                    return;
                }
                None
            }
        };
        self.no_drawable = false;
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
        // At most one map job per rendered frame: its result wakes the loop (MapReady), so
        // submitting on frames that were not drawn would spin through the map thread.
        let eff = self.eff();
        if let Some(job) = self.skin.map_job_after_redraw(&self.geo, &eff, true) {
            self.map_worker.submit(job);
        }
        if animating {
            self.window.request_redraw();
        }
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
            pass_b_us = timing.cpu_pass_b_us as u64,
            map_us = map_us as u64,
            animating,
            "frame"
        );
    }

    fn relayout(&mut self) {
        let scale = self.window.scale_factor() as f32;
        let m = self.renderer.cell_metrics();
        let geo = Geometry::fit_with(
            self.config.width,
            self.config.height,
            scale,
            m.cell_w,
            m.cell_h,
            layout_opts(&self.opts_layout, self.font_size, self.eff().bottom),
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
        self.skin.set_layout(&geo, &self.eff());
        if grid_changed {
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
    fn commit(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.typed();
        if self.snap.display_offset > 0 {
            self.term.scroll(Scroll::Bottom);
        }
        self.write(text.as_bytes());
    }

    fn write(&self, bytes: &[u8]) {
        // Nothing reaches the PTY while the search overlay has the input (keys, paste, drops,
        // Cmd+K, mouse reports).
        if self.search.is_some() {
            return;
        }
        if self.term.write_input(bytes).is_err() {
            tracing::warn!("input queue full; key dropped");
        }
    }

    /// Key press. Returns `true` if the app should quit.
    #[allow(
        clippy::too_many_lines,
        reason = "one routing order: consumed releases, carry, search, Cmd shortcuts, PTY"
    )]
    fn key(&mut self, event: &KeyEvent) -> bool {
        let mods = keys::modifiers(self.modifiers);
        let modifier_only = matches!(
            event.logical_key,
            WKey::Named(WNamed::Shift | WNamed::Control | WNamed::Alt | WNamed::Super)
        );
        // The release of a key whose press Inkterm consumed is swallowed too (kitty flag 2
        // must never see a release without its press).
        if event.state == ElementState::Released && self.consumed.release(event.physical_key) {
            return false;
        }
        if event.state == ElementState::Pressed {
            if self.hold.is_some() && !modifier_only {
                return true;
            }
            // Keys while the lamp is carried (SPEC 3.3.1 e): a key delivered to the PTY
            // releases it, Esc releases it and is consumed, modifier-only keys never do; Cmd
            // shortcuts are classified below.
            if self.carry.held() && !mods.super_key() {
                let kind = if modifier_only {
                    KeyKind::ModifierOnly
                } else if event.logical_key == WKey::Named(WNamed::Escape) {
                    KeyKind::Esc
                } else {
                    KeyKind::Delivered
                };
                let route = self.carry.key(kind);
                if route.release {
                    self.return_lamp();
                }
                if route.consume {
                    self.consumed.press(event.physical_key);
                    return false;
                }
            }
            if self.search_key(event, mods) {
                self.consumed.press(event.physical_key);
                return false;
            }
            if mods.super_key() {
                // Every Cmd key press is Inkterm's (SPEC 6), its release too.
                self.consumed.press(event.physical_key);
                // Cmd shortcuts belong to the app and never reach the PTY. Temporary look
                // shortcuts until the M4 menus: Cmd+L lamp, Cmd+Shift+L theme, Cmd+Shift+P
                // plain mode.
                if self.cmd_named_key(&event.logical_key, mods.shift()) {
                    return false;
                }
                // Matched on the layout-independent shortcut character (Latin letter of
                // the key, or its US position on non-Latin layouts and with Option).
                let base = event.key_without_modifiers();
                let ch = keys::shortcut_char(&base, event.physical_key);
                let action = ch.and_then(|c| shortcuts::resolve(c, mods));
                tracing::debug!(
                    ?ch,
                    ?action,
                    logical = ?event.logical_key,
                    physical = ?event.physical_key,
                    "cmd shortcut"
                );
                if let Some(action) = action
                    && (action.repeats() || !event.repeat)
                {
                    // Shortcuts that end a carry: lamp off, theme, plain mode, paste (3.3.1 e).
                    let ends = matches!(
                        action,
                        Shortcut::ToggleLamp
                            | Shortcut::ToggleTheme
                            | Shortcut::TogglePlain
                            | Shortcut::Paste
                            | Shortcut::CycleLampModel
                            | Shortcut::Find
                    );
                    if self.carry.key(KeyKind::Shortcut { ends }).release {
                        self.return_lamp();
                    }
                    if action == Shortcut::Quit {
                        return true;
                    }
                    self.run_shortcut(action);
                }
                return false;
            }
        }
        // Cmd keys are Inkterm's even with the kitty protocol active (SPEC 6); nothing goes to
        // the PTY while the search field has the keyboard.
        if mods.super_key() || self.hold.is_some() || self.search.is_some() {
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
        let modes = self.term.input_modes();
        if event.state == ElementState::Pressed
            && self.plain_named_key(&event.logical_key, mods, &modes)
        {
            return false;
        }
        // Modifier keys (kitty "report all keys") carry the state after the event; releases
        // and repeats are encoded too and the encoder drops them unless kitty flag 2 asks.
        let pressed = event.state == ElementState::Pressed;
        let mods = keys::modifiers_after(mods, &key, pressed);
        let ev = keys::key_event(key, mods, event.state, event.repeat);
        if let Some(bytes) = encode_key(&ev, &keys::key_modes(&modes), OPTION_AS_META) {
            if pressed && !modifier_only {
                self.typed();
            }
            if self.snap.display_offset > 0 {
                self.term.scroll(Scroll::Bottom);
            }
            self.write(&bytes);
        }
        false
    }

    /// Runs an app shortcut (everything but Quit, which the caller handles).
    fn run_shortcut(&mut self, action: Shortcut) {
        match action {
            Shortcut::Quit => {}
            Shortcut::Copy => self.copy_selection(),
            Shortcut::Paste => self.paste_clipboard(),
            Shortcut::SelectAll => self.select_all(),
            Shortcut::ClearBuffer if self.search.is_some() => {}
            Shortcut::ClearBuffer => {
                // Clear buffer (SCR-10, Alacritty): history, then ^L so the shell clears the
                // screen and redraws its prompt.
                self.term.clear_selection();
                self.term.clear_history();
                self.write(b"\x0c");
                self.selection_changed();
            }
            Shortcut::Fullscreen => self.toggle_fullscreen(),
            Shortcut::ZoomIn => self.zoom(Some(ZOOM_STEP)),
            Shortcut::ZoomOut => self.zoom(Some(-ZOOM_STEP)),
            Shortcut::ZoomReset => self.zoom(None),
            Shortcut::ToggleLamp => self.toggle_lamp(),
            Shortcut::ToggleTheme => self.toggle_theme(),
            Shortcut::TogglePlain => self.toggle_plain(),
            Shortcut::ToggleSoftLamp => self.toggle_soft_lamp(),
            Shortcut::LampCandidate(c) => self.set_lamp_candidate(c),
            Shortcut::CycleLampModel => self.cycle_lamp_model(),
            Shortcut::CycleBottomGates => self.cycle_bottom_gates(),
            Shortcut::ToggleBlink => self.toggle_blink(),
            Shortcut::Find => self.open_search(),
            Shortcut::FindNext => self.search_step(true),
            Shortcut::FindPrev => self.search_step(false),
            Shortcut::SearchRegex => {
                if let Some(ui) = &mut self.search {
                    ui.regex = !ui.regex;
                    self.search_edit();
                }
            }
            Shortcut::SearchCase => {
                if let Some(ui) = &mut self.search {
                    ui.case_sensitive = !ui.case_sensitive;
                    self.search_edit();
                }
            }
        }
    }

    /// Cmd + named key (SCR-8, KEY-3, SCR-11 owner decision). Returns `true` when handled.
    fn cmd_named_key(&mut self, key: &WKey, shift: bool) -> bool {
        let WKey::Named(named) = key else {
            return false;
        };
        match named {
            WNamed::Home => self.term.scroll(Scroll::Top),
            WNamed::End => self.term.scroll(Scroll::Bottom),
            WNamed::PageUp => self.term.scroll(Scroll::PageUp),
            WNamed::PageDown => self.term.scroll(Scroll::PageDown),
            // Cmd+Shift+Up/Down: one line. Cmd+Up/Down: previous / next prompt (OSC 133),
            // one line while the shell sends no marks.
            WNamed::ArrowUp => {
                if shift || !self.term.jump_to_prompt(true) {
                    self.term.scroll(Scroll::Lines(1));
                }
            }
            WNamed::ArrowDown => {
                if shift || !self.term.jump_to_prompt(false) {
                    self.term.scroll(Scroll::Lines(-1));
                }
            }
            // Line start / end / kill line, as Ghostty's macOS defaults (KEY-3).
            WNamed::ArrowLeft | WNamed::ArrowRight | WNamed::Backspace if !shift => {
                let bytes: &[u8] = match named {
                    WNamed::ArrowLeft => b"\x01",
                    WNamed::ArrowRight => b"\x05",
                    _ => b"\x15",
                };
                self.send_typed(bytes);
            }
            _ => return false,
        }
        self.snapshot_due = true;
        self.window.request_redraw();
        true
    }

    /// Non-Cmd keys the app handles itself: Shift+PageUp/Down scroll (SCR-8); Option+Left /
    /// Right send `ESC b` / `ESC f` in the legacy protocol only (KEY-2, Ghostty).
    fn plain_named_key(
        &mut self,
        key: &WKey,
        mods: inkterm_input::Modifiers,
        modes: &inkterm_term::InputModes,
    ) -> bool {
        let WKey::Named(named) = key else {
            return false;
        };
        let only_shift = mods.shift() && !mods.ctrl() && !mods.alt();
        let only_alt = mods.alt() && !mods.ctrl() && !mods.shift();
        match named {
            WNamed::PageUp if only_shift => self.term.scroll(Scroll::PageUp),
            WNamed::PageDown if only_shift => self.term.scroll(Scroll::PageDown),
            WNamed::ArrowLeft if only_alt && modes.kitty_flags == 0 => self.send_typed(b"\x1bb"),
            WNamed::ArrowRight if only_alt && modes.kitty_flags == 0 => self.send_typed(b"\x1bf"),
            _ => return false,
        }
        self.snapshot_due = true;
        self.window.request_redraw();
        true
    }

    /// Bytes from a key binding: like a typed key (viewport to the bottom, blink pause).
    fn send_typed(&mut self, bytes: &[u8]) {
        self.typed();
        if self.snap.display_offset > 0 {
            self.term.scroll(Scroll::Bottom);
        }
        self.write(bytes);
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
        // Shift forces local selection (FR-IN-5); nothing is forwarded while the lamp is
        // carried or during a carry gesture (SPEC 3.3 Carry).
        if !self
            .carry
            .forwards_mouse(true, mods.shift(), self.search.is_some())
        {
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

    #[allow(
        clippy::too_many_lines,
        reason = "one routing table: application report, carry gesture, link click, selection"
    )]
    fn mouse_button(&mut self, state: ElementState, button: winit::event::MouseButton) {
        let b = match button {
            winit::event::MouseButton::Left => MouseButton::Left,
            winit::event::MouseButton::Middle => MouseButton::Middle,
            winit::event::MouseButton::Right => MouseButton::Right,
            winit::event::MouseButton::Back => MouseButton::Back,
            winit::event::MouseButton::Forward => MouseButton::Forward,
            winit::event::MouseButton::Other(_) => return,
        };
        self.show_pointer();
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
        if b != MouseButton::Left {
            self.report_mouse(kind);
            return;
        }
        let mods = keys::modifiers(self.modifiers);
        let pos_pt = [
            self.mouse.pos.x as f32 / self.geo.scale,
            self.mouse.pos.y as f32 / self.geo.scale,
        ];
        match state {
            ElementState::Pressed => {
                if mods.super_key() && self.click_link() {
                    return;
                }
                let ctx = PressCtx {
                    mouse_mode: keys::mouse_mode(&self.term.input_modes()).is_some(),
                    shift: mods.shift(),
                    alt: mods.alt(),
                    ctrl: mods.ctrl(),
                    cmd: mods.super_key(),
                    on_lit: self.pointer_on_lit(),
                    enabled: self.carry_enabled(),
                };
                match self.carry.press(pos_pt, ctx) {
                    PressRoute::App => {
                        self.report_mouse(kind);
                        return;
                    }
                    PressRoute::Pending => {
                        // Decided on mouse-up (carry) or past 4 pt (rectangular selection).
                        self.mouse.rect_start = Some(self.pointer_point());
                        return;
                    }
                    PressRoute::Select => {}
                }
            }
            ElementState::Released => {
                let was_rect = matches!(self.carry.state(), CarryState::Rect { .. });
                let pending = matches!(self.carry.state(), CarryState::Pending { .. });
                match self.carry.release() {
                    Gesture::Grab => {
                        // Picked up: the lamp jumps or crossfades to the pointer (40% rule).
                        self.mouse.rect_start = None;
                        self.carry_follow(Transition::Auto);
                        self.update_pointer_icon();
                        return;
                    }
                    Gesture::None | Gesture::StartRect if pending => {
                        // An Option+click that did not grab: nothing (no selection, no copy).
                        self.mouse.rect_start = None;
                        return;
                    }
                    _ => {}
                }
                if !was_rect && self.report_mouse(kind) {
                    return;
                }
                self.mouse.rect_start = None;
            }
        }
        // Local selection (FR-SEL-1): drag = characters, double click = word, triple click
        // = logical line, Shift-click extends.
        match state {
            ElementState::Pressed => {
                let (p, side) = self.pointer_point();
                let cell = (
                    u32::try_from(p.col).unwrap_or(0),
                    u32::try_from(p.row).unwrap_or(0),
                );
                let count = self.mouse.clicks.press(Instant::now(), cell);
                if keys::modifiers(self.modifiers).shift() && self.snap.selection.is_some() {
                    self.term.update_selection(p, side);
                } else {
                    self.term.start_selection(select::kind_for(count), p, side);
                }
                self.mouse.selecting = true;
                self.selection_changed();
            }
            ElementState::Released => {
                self.mouse.selecting = false;
                self.mouse.autoscroll_at = None;
                if self.copy_on_select {
                    // Copy-on-select (owner decision, iTerm2 / WezTerm style).
                    self.copy_selection();
                }
            }
        }
    }

    fn mouse_moved(&mut self, pos: PhysicalPosition<f64>) {
        self.mouse.pos = pos;
        self.show_pointer();
        self.update_pointer_icon();
        self.update_link_hover();
        if self.carry.held() {
            // The carried lamp follows the pointer (eased; never a crossfade).
            self.carry_follow(Transition::Follow);
        }
        if self.mouse.held == Some(MouseButton::Left)
            && self
                .carry
                .drag([pos.x as f32 / self.geo.scale, pos.y as f32 / self.geo.scale])
                == Gesture::StartRect
            && let Some((start, side)) = self.mouse.rect_start.take()
        {
            // Option+drag past 4 pt: rectangular selection from the press point (FR-SEL-1).
            self.term
                .start_selection(inkterm_term::SelectionKind::Block, start, side);
            self.mouse.selecting = true;
        }
        if self.mouse.selecting && self.mouse.held == Some(MouseButton::Left) {
            let (p, side) = self.pointer_point();
            self.term.update_selection(p, side);
            let top = self.geo.grid_y;
            let bottom = top + self.geo.rows as f32 * self.geo.cell_h;
            if select::autoscroll(pos.y as f32, top, bottom).is_some()
                && self.mouse.autoscroll_at.is_none()
            {
                self.mouse.autoscroll_at = Some(Instant::now() + select::AUTOSCROLL_EVERY);
            }
            self.selection_changed();
            return;
        }
        let (col, row, ..) = self.cell_at(pos);
        let pixel_mode = keys::mouse_mode(&self.term.input_modes())
            .is_some_and(|(_, e)| e == inkterm_input::MouseEncoding::SgrPixels);
        if (col, row) != self.mouse.cell || pixel_mode {
            self.mouse.cell = (col, row);
            self.report_mouse(MouseEventKind::Motion(self.mouse.held));
        }
    }

    fn wheel(&mut self, delta: MouseScrollDelta) {
        self.show_pointer();
        // Positive = towards history (wheel away from the user).
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => y * 3.0,
            MouseScrollDelta::PixelDelta(p) => p.y as f32 / self.geo.cell_h,
        };
        let modes = self.term.input_modes();
        let mouse = keys::mouse_mode(&modes).map(|(m, _)| m);
        let shift = keys::modifiers(self.modifiers).shift();
        // While the lamp is carried the wheel scrolls scrollback only (SPEC 3.3 Carry).
        let held = self.carry.held();
        let action = wheel_action(
            mouse.filter(|_| !shift && !held),
            modes.alt_screen && !held,
            true,
        );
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
        let focused = self.pinned_focus.unwrap_or(focused);
        self.focused = focused;
        // Focus events (mode 1004) through the core, ordered with its replies.
        self.term.focus_changed(focused);
        // Losing key status dims the scene to 70% over 200 ms and stops the flicker; it ends
        // a carry (SPEC 3.3 Carry "Ends immediately").
        if !focused {
            self.end_carry();
        }
        self.skin.set_focused(focused);
        self.set_drawn_cursor();
        self.window.request_redraw();
    }

    /// Renders the current content offscreen and writes a PNG.
    fn shot(&mut self, path: &Path, select: Option<crate::cli::SelectArg>) -> Result<(), String> {
        if let Some(((r1, c1), (r2, c2))) = select {
            use inkterm_term::{SelectionKind, Side};
            self.term.start_selection(
                SelectionKind::Simple,
                ViewportPoint { row: r1, col: c1 },
                Side::Left,
            );
            self.term
                .update_selection(ViewportPoint { row: r2, col: c2 }, Side::Right);
            self.snapshot_due = true;
        }
        self.update_content(Instant::now());
        let eff = self.eff();
        if self.skin.update_map(&self.geo, &eff) {
            self.renderer.upload_ink_map(self.skin.map());
        }
        let off = Offscreen::new(
            &self.gpu.device,
            self.geo.window_w,
            self.geo.window_h,
            self.config.format,
        );
        // Screenshots show the cursor whatever the blink phase (deterministic shots).
        self.renderer.set_cursor(self.drawn_cursor);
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
                r.sync_palette();
                r.window.request_redraw();
                self.run = Some(r);
                let proxy = self.proxy.clone();
                self.a11y_observer = Some(a11y::observe(move || {
                    let _ = proxy.send_event(UserEvent::Accessibility);
                }));
            }
            Err(e) => self.fail(el, e),
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Wakeup => self.pane_events(el),
            UserEvent::MapReady => {
                if let Some(r) = &mut self.run
                    && (!r.occluded || r.render_occluded)
                {
                    r.window.request_redraw();
                }
            }
            UserEvent::Accessibility => {
                if let Some(r) = &mut self.run {
                    r.accessibility_changed();
                }
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(r) = &mut self.run else { return };
        if !matches!(event, WindowEvent::RedrawRequested) {
            // Input, focus, resize and scroll may change what the snapshot shows.
            r.snapshot_due = true;
        }
        match event {
            WindowEvent::CloseRequested => {
                if r.may_close() {
                    self.finish(el);
                }
            }
            WindowEvent::DroppedFile(path) => {
                // Drag-and-drop (SEL-15): shell-escaped path through the paste path.
                r.paste_text(&paste::shell_escape_path(&path.to_string_lossy()));
            }
            WindowEvent::RedrawRequested => r.redraw(),
            WindowEvent::Resized(size) => r.resized(size.width, size.height),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                r.scale_changed(scale_factor as f32);
            }
            WindowEvent::Focused(f) => r.focus(f),
            WindowEvent::Occluded(o) => {
                if o {
                    r.end_carry();
                }
                r.occluded = o;
                r.no_drawable = false;
                if !o {
                    r.force_frame = true;
                    r.window.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                r.modifiers = m;
                r.update_pointer_icon();
                r.update_link_hover();
            }
            WindowEvent::ThemeChanged(t) => r.system_theme(t),
            WindowEvent::KeyboardInput { event, .. } => {
                if r.key(&event) && r.may_close() {
                    self.finish(el);
                }
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                // The start of marked text releases a carried lamp (SPEC 3.3 Carry).
                if r.carry.ime(&text) {
                    r.return_lamp();
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                if r.carry.ime(&text) {
                    r.return_lamp();
                }
                if r.hold.is_some() {
                    self.finish(el);
                } else {
                    // IME commit text is sent as UTF-8 (FR-IN-3; pre-edit drawing is M4);
                    // into the search field while it is open.
                    if r.search.is_some() {
                        r.search_type(&text);
                    } else {
                        r.commit(&text);
                    }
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
        self.a11y_observer = None;
        self.run = None;
    }
}
