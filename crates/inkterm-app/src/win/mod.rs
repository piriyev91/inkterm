//! One window: surface, renderer, geometry, chrome state, and the pane(s) it holds (one
//! today). Frame scheduling lives in [`frame`], keyboard / mouse / wheel in [`input`], input
//! method handling in [`ime`]; the shortcut actions are in [`crate::act`].

/// The renderer content of the loaded pane.
macro_rules! content {
    ($s:expr) => {
        $s.renderer.add_pane($crate::win::rid($s.loaded))
    };
}

mod banner;
mod config;
mod events;
mod fall;
mod fall_e2e;
mod frame;
mod ime;
mod input;
mod lamp_e2e;
mod latency;
mod mark;
mod panes;
mod quickbar;
mod shell_e2e;
mod tabbar;
mod wanderer;

pub(crate) use events::Outcome;
pub(crate) use panes::{Slot, rid};

use crate::a11y;
use crate::app::UserEvent;
use crate::cli::{CursorSkin, Options};
use crate::config_bridge;
use crate::layout::model::{Metrics, Model};
use crate::layout::tree::PaneId;
use crate::layout::window::TabBarMode;
use crate::macos;
use crate::pane::Pane;
use crate::shortcuts::Bindings;
use inkterm_render::chrome::BannerKind;
use inkterm_render::gpu::{Gpu, Offscreen, Renderer};
use inkterm_render::model::blink::{BlinkConfig, CursorBlink};
use inkterm_render::model::color::{Rgb, linear_to_srgb};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, TITLEBAR_PT};
use inkterm_render::model::look::{
    EffectiveLook, LampCandidate, LampModel, LampParams, Look, ThemeKind,
};
use inkterm_render::model::palette::ColorMode;
use inkterm_render::skin::{MapJob, MapResult, PaneFocus, Skin};
use inkterm_render::text::{TextSystem, bundled_family};
use inkterm_term::{PtyOptions, TermSize, Terminal, TerminalConfig};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use winit::dpi::LogicalSize;
use winit::event::Modifiers as WinitModifiers;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::platform::macos::{OptionAsAlt, WindowAttributesExtMacOS as _};
use winit::window::{CursorIcon, Theme, UserAttentionType, Window};

pub(crate) const DEFAULT_TITLE: &str = "Inkterm";
/// How long a notice (refused paste) stays in the banner.
const NOTICE_FOR: Duration = Duration::from_secs(4);
/// Minimum spacing of audible bells (a burst of BELs beeps once).
const BEEP_EVERY: Duration = Duration::from_millis(150);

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

/// Whether a new notice of `kind` may replace `current`: an info notice never replaces a live
/// error banner.
fn replaces_notice(
    current: Option<&(String, Instant, BannerKind)>,
    kind: BannerKind,
    now: Instant,
) -> bool {
    !matches!(
        current,
        Some((_, until, BannerKind::Error)) if kind == BannerKind::Info && now < *until
    )
}

impl Drop for Win {
    fn drop(&mut self) {
        // The window is gone: its pressed-key set must not outlive it.
        ime::forget_window(self.window.id());
        fall_e2e::finish(self);
        wanderer::e2e_finish(self);
        mark::e2e_finish(self);
        // The hotkey panel gets its original class back before winit releases the window.
        self.restore_class();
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

/// Throughput measurement of `--bench-cat`.
#[derive(Debug)]
pub(crate) struct Bench {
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

    pub(crate) fn report(&self, end: Instant) -> String {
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

/// Everything that exists while the window is open.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent window states (focus, occlusion, forced frame, fallback switch)"
)]
pub(crate) struct Win {
    /// The pane currently loaded into `pane` / `geo` / `skin` (the focused pane except inside
    /// [`Win::with_pane`]); every other pane of the window is parked in `parked`.
    pub(crate) pane: Pane,
    pub(crate) loaded: PaneId,
    pub(crate) parked: HashMap<PaneId, Slot>,
    /// Tabs, split trees and the geometry derived from the window size.
    pub(crate) model: Model,
    /// The window's lamp across panes (FR-SPL-2).
    pub(crate) pane_focus: PaneFocus,
    /// Panes of the in-flight ink-map jobs, in submission order (the worker is FIFO).
    pub(crate) map_queue: VecDeque<PaneId>,
    pub(crate) proxy: EventLoopProxy<UserEvent>,
    /// A divider drag in progress.
    pub(crate) drag: Option<crate::layout::tab::DividerDrag>,
    /// Pane that owns the mouse until the button is released (selection drag).
    pub(crate) capture: Option<PaneId>,
    /// Last pointer position in window px.
    pub(crate) ptr: winit::dpi::PhysicalPosition<f64>,
    /// Tab under the pointer (close button hover).
    pub(crate) hover_tab: Option<usize>,
    /// Quick bar and search pill state (`quickbar.rs`, `banner.rs`).
    pub(crate) overlays: quickbar::Overlays,
    /// Pane the pointer was last over, tab being dragged, chrome pointer shape, a press the
    /// chrome took (its release is swallowed).
    pub(crate) hover_pane: Option<PaneId>,
    pub(crate) tab_drag: Option<usize>,
    pub(crate) region_icon: Option<CursorIcon>,
    pub(crate) swallow_release: bool,
    /// The window asked to be closed (the app closes it after the event).
    pub(crate) close_requested: bool,
    pub(crate) window: Arc<Window>,
    pub(crate) surface: wgpu::Surface<'static>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) gpu: Gpu,
    pub(crate) renderer: Renderer,
    pub(crate) geo: Geometry,
    /// Look settings (theme, plain mode, style, lamp, accessibility overrides).
    pub(crate) look: Look,
    /// Lamp parameters of the preset (and `--lamp-follow-ms`) before the candidate and the
    /// `--lamp-set` overrides.
    pub(crate) base_lamp: LampParams,
    pub(crate) lamp_candidate: LampCandidate,
    pub(crate) lamp_set: Vec<(String, f32)>,
    /// `colors.mode`.
    pub(crate) mode: ColorMode,
    pub(crate) cursor_skin: CursorSkin,
    /// Forced by `--reduce-motion` / `--increase-contrast` (OR with the system setting).
    pub(crate) force_reduce_motion: bool,
    pub(crate) force_increase_contrast: bool,
    pub(crate) follow_system: bool,
    /// `--focus on|off`: key status pinned.
    pub(crate) pinned_focus: Option<bool>,
    pub(crate) skin: Skin,
    map_worker: MapWorker,
    /// Flicker clock origin.
    pub(crate) clock0: Instant,
    /// Time of the last skin step.
    pub(crate) last_step: Instant,
    /// The skin was animating after the last rendered frame.
    pub(crate) was_animating: bool,
    /// The surface had no drawable at the last attempt (cleared by the next presented frame).
    pub(crate) no_drawable: bool,
    /// Flicker multiplier of the last rendered frame.
    pub(crate) last_flicker: f32,
    /// Next time the flicker is evaluated (30 fps cap).
    pub(crate) next_flicker: Option<Instant>,
    pub(crate) font_size: f32,
    pub(crate) modifiers: WinitModifiers,
    pub(crate) focused: bool,
    pub(crate) occluded: bool,
    /// Something outside the snapshot changed (resize, focus): render even without damage.
    pub(crate) force_frame: bool,
    pub(crate) frames: u64,
    pub(crate) bench: Option<Bench>,
    /// `INKTERM_LATENCY_LOG`: key latency probe (SPEC 9, D105).
    pub(crate) latency: Option<latency::Probe>,
    /// Cold start (SPEC 9): a snapshot with visible text was taken (`output_seen`) and the
    /// frame that shows it was logged (`output_logged`).
    pub(crate) output_seen: bool,
    pub(crate) output_logged: bool,
    /// `--render-occluded`: offscreen target used while the surface has no drawable.
    pub(crate) render_occluded: bool,
    pub(crate) fallback: Option<Offscreen>,
    pub(crate) last_frame: Option<Instant>,
    /// Pending paced redraw of the offscreen fallback.
    pub(crate) paced_redraw: Option<Instant>,
    /// Process start (cold-start measurement).
    pub(crate) started: Instant,
    pub(crate) atlas_overflow_logged: bool,
    /// System clipboard (created on first use).
    pub(crate) clipboard: Option<arboard::Clipboard>,
    pub(crate) copy_on_select: bool,
    pub(crate) bell_audio: bool,
    pub(crate) last_beep: Option<Instant>,
    /// The application's sound front end (replaced by the shared one after creation).
    pub(crate) sounds: std::rc::Rc<crate::sound::Sounds>,
    /// Font size of the options (Cmd+0 returns to it).
    pub(crate) base_font_size: f32,
    /// The options in force (command line over the configuration file, see
    /// [`Win::apply_options`]); also what shapes the layout.
    pub(crate) opts_layout: Options,
    /// The effective key bindings (SPEC 6).
    pub(crate) bindings: Bindings,
    /// `input.option_as_meta`.
    pub(crate) option_as_meta: inkterm_input::OptionAsMeta,
    /// `font.bold_is_bright`, `colors.palette`, `colors.foreground`.
    pub(crate) color_policy: crate::convert::ColorPolicy,
    /// `paste.confirm_*`.
    pub(crate) paste_confirm: crate::paste::Confirm,
    /// Profile of this window when it was opened with one (`None` = the application's).
    pub(crate) profile: Option<String>,
    /// `Some` for the hotkey window (FR-HK): its panel state (`hotkey_panel.rs`).
    pub(crate) hotkey: Option<crate::hotkey_panel::Panel>,
    /// The clear-screen letter fall of this window (`win/fall.rs`).
    pub(crate) fall: crate::fall::FallDriver,
    /// Where Reduce Motion is read for the fall (FR-FX-7): the system setting in production.
    pub(crate) motion: Box<dyn crate::fall::MotionPolicy>,
    /// [`Renderer::glyph_rebuilds`] as of the last frame.
    pub(crate) fall_rebuilds: u64,
    /// The visitor in the dark corner of this window (`win/wanderer.rs`).
    pub(crate) wan: crate::wanderer::WandererDriver,
    /// The pane the appearance in progress is in.
    pub(crate) wan_pane: Option<PaneId>,
    /// Last write to the loaded pane and last content-changing snapshot of it while it was the
    /// focused pane (the scheduler's soft conditions, FR-WAN-4); drained by `wan_tick`.
    pub(crate) wan_input: std::cell::Cell<Option<Instant>>,
    pub(crate) wan_output: std::cell::Cell<Option<Instant>>,
    /// Mark drawing state (flattener, per-pane figure cache; `win/mark.rs`).
    pub(crate) gfx: mark::MarkGfx,
    /// Mark frames drawn (every due frame of every pane; the e2e report and tests).
    pub(crate) mark_frames: u64,
}

/// Size of a window that is not sized by a grid: the hotkey window (full width of a screen,
/// `hotkey_window.height` of its height), in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PanelSpec {
    pub(crate) width_pt: f64,
    pub(crate) height_pt: f64,
}

/// Environment entries of a pane's child: the profile's, with the automation hook and latency
/// probe variables blanked so shells and programs started in a pane never see its list.
pub(crate) fn pty_env(o: &Options) -> Vec<(String, String)> {
    let mut env = o.env.clone();
    if std::env::var_os(crate::app::SETUP_ENV).is_some() {
        env.push((crate::app::SETUP_ENV.to_owned(), String::new()));
    }
    if std::env::var_os(latency::ENV).is_some() {
        env.push((latency::ENV.to_owned(), String::new()));
    }
    env
}

/// The shell injection of a new pane (`shell_integration.inject`): the integration folder of
/// the bundle (or repository) and the app's own `ZDOTDIR`. `None` when the option is off, or
/// when the injection files are missing (logged; the shell then starts without the integration).
pub(crate) fn shell_injection(o: &Options) -> Option<inkterm_term::ShellInjection> {
    if !o.shell_inject {
        return None;
    }
    let Some(scripts) = crate::cli::injection_scripts() else {
        tracing::warn!(
            "shell integration: the injection files were not found; no shell is injected"
        );
        return None;
    };
    // The app's ZDOTDIR is passed on as it is: a value that is not UTF-8 is not injected.
    let zdotdir = match std::env::var_os("ZDOTDIR") {
        None => None,
        Some(value) => match value.into_string() {
            Ok(value) => Some(value),
            Err(_) => return None,
        },
    };
    Some(inkterm_term::ShellInjection { scripts, zdotdir })
}

/// The winit setting for `input.option_as_meta`: the Option keys that do not compose.
pub(crate) fn option_as_alt(m: inkterm_input::OptionAsMeta) -> OptionAsAlt {
    use inkterm_input::OptionAsMeta as M;
    match m {
        M::None => OptionAsAlt::None,
        M::Left => OptionAsAlt::OnlyLeft,
        M::Right => OptionAsAlt::OnlyRight,
        M::Both => OptionAsAlt::Both,
    }
}

/// The terminal core's settings from the options (`scrollback`, `clipboard`, `shell_integration`, `images`).
fn terminal_config(o: &Options) -> TerminalConfig {
    TerminalConfig {
        scrollback: o.scrollback,
        osc52_read: o.osc52_read,
        osc52_write: o.osc52_write,
        osc52_max_bytes: o.osc52_max_bytes,
        prompt_marks: o.prompt_marks,
        images: o.images,
        ..TerminalConfig::default()
    }
}

pub(crate) fn term_size(geo: &Geometry) -> TermSize {
    TermSize {
        rows: u16::try_from(geo.rows).unwrap_or(u16::MAX),
        cols: u16::try_from(geo.cols).unwrap_or(u16::MAX),
        cell_width: geo.cell_w as u16,
        cell_height: geo.cell_h as u16,
    }
}

/// Lamp parameters: preset, then the cone candidate, then explicit `--lamp-set` values.
pub(crate) fn lamp_params(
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
pub(crate) fn layout_opts(o: &Options, font_pt: f32, fixture: bool) -> LayoutOpts {
    LayoutOpts {
        desk_margin_pt: o.desk_margin,
        top_inset_pt: TITLEBAR_PT,
        font_pt,
        fixture,
    }
}

/// Theme for a macOS appearance (`appearance.follow_system`, SPEC 3.10).
/// The sRGB `0xRRGGBB` of a linear colour: the inverse of `hex`, rounded to 8 bits. The chrome
/// and the palette answers take sRGB, the look works in linear light.
pub(crate) fn srgb_u32(c: Rgb) -> u32 {
    let ch = |v: f32| (linear_to_srgb(v) * 255.0).round() as u32;
    ch(c[0]) << 16 | ch(c[1]) << 8 | ch(c[2])
}

/// The colours the OSC 10/11/12 answers report as `(foreground, background, cursor)` (FR-VT-5,
/// D314): the default ink as foreground and cursor, the sheet as background. The night scheme
/// answers its own grey (`paper.night_color`) and light ink, so dark variants get picked.
pub(crate) fn answer_colours(eff: &EffectiveLook, foreground: Option<u32>) -> (u32, u32, u32) {
    let ink = srgb_u32(eff.default_ink());
    let paper = if eff.night {
        srgb_u32(eff.night_paper)
    } else {
        srgb_u32(eff.theme.paper)
    };
    (foreground.unwrap_or(ink), paper, ink)
}

fn theme_for(t: Option<Theme>) -> ThemeKind {
    match t {
        Some(Theme::Light) => ThemeKind::Daylight,
        _ => ThemeKind::Lamp,
    }
}

impl Win {
    pub(crate) fn new(
        el: &ActiveEventLoop,
        opts: &Options,
        proxy: &EventLoopProxy<UserEvent>,
        started: Instant,
        cwd: Option<&std::path::Path>,
    ) -> Result<Self, String> {
        Self::new_with(el, opts, proxy, started, cwd, None)
    }

    /// As [`Win::new`]; `panel` makes a borderless, initially hidden window of that size (the
    /// hotkey window, turned into a panel by `install_panel` afterwards).
    #[allow(
        clippy::too_many_lines,
        reason = "linear start-up: fonts, window, GPU, renderer, child"
    )]
    pub(crate) fn new_with(
        el: &ActiveEventLoop,
        opts: &Options,
        proxy: &EventLoopProxy<UserEvent>,
        started: Instant,
        cwd: Option<&std::path::Path>,
        panel: Option<PanelSpec>,
    ) -> Result<Self, String> {
        let t0 = Instant::now();
        let assumed_scale = el
            .primary_monitor()
            .map_or(2.0, |m| m.scale_factor() as f32);
        let font_size = opts.font_size;
        let mut family = bundled_family();
        for path in &opts.font_files {
            let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            family.files.push(Arc::new(data));
        }
        let mut text =
            TextSystem::with_chain(&family, opts.font.as_deref(), font_size, assumed_scale)
                .map_err(|e| format!("fonts: {e}"))?;
        if let Some(f) = &opts.font
            && !text.chain().iter().any(|c| c.eq_ignore_ascii_case(f))
        {
            tracing::warn!(family = %f, "configured font family not found; using the fallback chain");
        }
        text.set_weight(opts.font_weight, opts.font_embolden);
        tracing::info!(chain = ?text.chain(), ms = t0.elapsed().as_millis(), "fonts loaded");
        let m = text.metrics();
        let bottom_guess = opts.lamp_model.unwrap_or(LampModel::Bottom) == LampModel::Bottom
            && opts.lamp != Some(false)
            && !opts.plain;
        let (w, h) = Geometry::window_for_grid_with(
            u32::from(opts.cols),
            u32::from(opts.rows),
            assumed_scale,
            m.cell_w,
            m.cell_h,
            layout_opts(opts, font_size, bottom_guess),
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
            .with_option_as_alt(option_as_alt(opts.option_as_meta));
        if !opts.follow_system {
            attrs = attrs.with_theme(Some(Theme::Light));
        }
        if opts.bench_hidden {
            // D133: automation never shows a window.
            attrs = attrs.with_visible(false);
        }
        if let Some(p) = panel {
            // The hotkey window: no title bar, ordered out until the first show.
            attrs = attrs
                .with_decorations(false)
                .with_resizable(false)
                .with_visible(false)
                .with_inner_size(LogicalSize::new(p.width_pt, p.height_pt));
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
        let o = opts;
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
        o.tuning.apply_look(&mut look, &Look::preset(o.preset));
        let base_lamp = config_bridge::base_lamp(o);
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
        let (mut model, first) = Model::new(
            Metrics {
                scale: f64::from(scale),
                width_px: config.width,
                height_px: config.height,
                cell_w: m.cell_w,
                cell_h: m.cell_h,
                desk_margin_pt: f64::from(o.desk_margin),
                title_inset_pt: f64::from(TITLEBAR_PT),
            },
            TabBarMode::Auto,
        );
        let lo = layout_opts(o, font_size, eff.bottom);
        let geo = model.relayout(lo).geos.first().map_or_else(
            || Geometry::fit_with(config.width, config.height, scale, m.cell_w, m.cell_h, lo),
            |g| g.geo,
        );
        tracing::info!(
            floor = eff.floor,
            model = look.lamp.model.name(),
            "lamp model"
        );
        renderer.add_pane(rid(first)).set_layout(&geo);
        renderer.set_look(&eff, o.colors);
        let mut skin = Skin::new();
        skin.set_focused(o.focus.unwrap_or(true));
        skin.set_layout(&geo, &eff);
        skin.update_map(&geo, &eff);
        renderer.upload_pane_ink_map(rid(first), skin.map());
        let mut pane_focus = PaneFocus::new();
        pane_focus.set_focused(rid(first), None, &eff);

        let term_size = term_size(&geo);
        let wakeup_proxy = proxy.clone();
        let wakeup = move || {
            let _ = wakeup_proxy.send_event(UserEvent::Wakeup);
        };
        let pty = PtyOptions {
            command: opts.command.clone(),
            cwd: cwd.map(std::path::Path::to_path_buf),
            env: pty_env(opts),
            pane_id: first.0,
            locale: None,
            inject: shell_injection(opts),
        };
        let bench = match &opts.bench_cat {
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
        let term = Terminal::spawn(term_size, terminal_config(opts), &pty, wakeup)
            .map_err(|e| format!("cannot start the child process: {e}"))?;
        tracing::info!(
            cols = geo.cols,
            rows = geo.rows,
            scale,
            startup_ms = started.elapsed().as_millis(),
            "pane started"
        );
        let pane = Pane::new(
            term,
            CursorBlink::new(
                BlinkConfig {
                    enabled: opts.cursor_blink,
                    idle_timeout: opts.cursor_blink_timeout,
                    half_period: opts.blink_half_period,
                    ..BlinkConfig::default()
                },
                Instant::now(),
            ),
            inkterm_term::LinkPolicy {
                local_hosts: macos::host_name().into_iter().collect(),
                ..inkterm_term::LinkPolicy::default()
            },
        );
        let mut pane = pane;
        pane.fresh_layout = false;
        let motion = Box::new(a11y::SystemMotion {
            forced: opts.reduce_motion,
        });
        let fall = crate::fall::FallDriver::new(
            opts.effects,
            crate::fall::MotionPolicy::reduce_motion(&*motion),
        );
        let fall_rebuilds = renderer.glyph_rebuilds();
        let clock0 = Instant::now();
        let mut win = Self {
            loaded: first,
            parked: HashMap::new(),
            model,
            pane_focus,
            map_queue: VecDeque::new(),
            proxy: proxy.clone(),
            drag: None,
            capture: None,
            ptr: winit::dpi::PhysicalPosition::new(0.0, 0.0),
            hover_tab: None,
            overlays: quickbar::Overlays::default(),
            hover_pane: None,
            tab_drag: None,
            region_icon: None,
            swallow_release: false,
            close_requested: false,
            window,
            surface,
            config,
            gpu,
            renderer,
            geo,
            look,
            base_lamp,
            lamp_candidate: opts.lamp_candidate,
            lamp_set: opts.lamp_set.clone(),
            mode: opts.colors,
            cursor_skin: opts.cursor_skin,
            force_reduce_motion: opts.reduce_motion,
            force_increase_contrast: opts.increase_contrast,
            follow_system: opts.follow_system,
            pinned_focus: opts.focus,
            skin,
            map_worker: MapWorker::spawn(proxy.clone())?,
            clock0,
            last_step: Instant::now(),
            was_animating: false,
            last_flicker: 1.0,
            no_drawable: false,
            next_flicker: None,
            font_size,
            pane,
            modifiers: WinitModifiers::default(),
            focused: opts.focus.unwrap_or(true),
            occluded: false,
            force_frame: true,
            frames: 0,
            bench,
            latency: latency::Probe::from_env(),
            output_seen: false,
            output_logged: false,
            render_occluded: opts.render_occluded,
            fallback: None,
            last_frame: None,
            paced_redraw: None,
            started,
            atlas_overflow_logged: false,
            clipboard: None,
            copy_on_select: opts.copy_on_select,
            bell_audio: opts.bell_audio,
            last_beep: None,
            sounds: std::rc::Rc::new(crate::sound::Sounds::with_factory(Box::new(|| None))),
            base_font_size: font_size,
            opts_layout: opts.clone(),
            bindings: Bindings::new(&opts.keybindings),
            option_as_meta: opts.option_as_meta,
            color_policy: opts.color_policy,
            paste_confirm: opts.paste_confirm,
            profile: None,
            hotkey: None,
            fall,
            motion,
            fall_rebuilds,
            wan: wanderer::driver(opts.effects.wanderer, 0.0, clock0),
            wan_pane: None,
            wan_input: std::cell::Cell::new(None),
            wan_output: std::cell::Cell::new(None),
            gfx: mark::MarkGfx::default(),
            mark_frames: 0,
        };
        win.fall_sync();
        win.wan_sync();
        win.wan_force_due();
        Ok(win)
    }

    /// The effective look (theme, plain mode and accessibility overrides resolved).
    pub(crate) fn eff(&self) -> EffectiveLook {
        self.look.effective()
    }

    /// Applies a changed look: pass A is rebuilt if the effective look changed, the ink-state
    /// map is recomputed, a frame is drawn.
    pub(crate) fn apply_look(&mut self) {
        self.sync_palette();
        // Plain mode or the daylight theme switch the visitor off (FR-WAN-4/5).
        self.wan_sync();
        // Lamp off or plain mode ends a carry (SPEC 3.3 Carry "Ends immediately").
        if !self.carry_enabled() {
            self.end_carry();
        }
        let eff = self.eff();
        self.renderer.set_look(&eff, self.mode);
        self.each_skin(|s, _| s.settings_changed());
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

    /// The macOS accessibility display options changed.
    pub(crate) fn accessibility_changed(&mut self) {
        let sys = a11y::read();
        let reduce = self.force_reduce_motion || sys.reduce_motion;
        let contrast = self.force_increase_contrast || sys.increase_contrast;
        // The letter fall asks its own seam (it freezes mid-fall, FR-FX-7).
        self.fall_motion_changed();
        self.wan_sync();
        if (reduce, contrast) != (self.look.reduce_motion, self.look.increase_contrast) {
            self.look.reduce_motion = reduce;
            self.look.increase_contrast = contrast;
            self.apply_look();
        }
    }

    /// macOS appearance changed (`--follow-system`).
    pub(crate) fn system_theme(&mut self, theme: Theme) {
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

    /// Shows `msg` in the banner for a few seconds.
    pub(crate) fn show_notice(&mut self, msg: &str) {
        self.show_notice_for(msg, NOTICE_FOR);
    }

    /// Shows `msg` in the banner for `duration` (config banners stay longer).
    pub(crate) fn show_notice_for(&mut self, msg: &str, duration: Duration) {
        self.show_banner(msg, duration, BannerKind::Info);
    }

    /// Shows `msg` in the banner for `duration` with an explicit severity.
    pub(crate) fn show_banner(&mut self, msg: &str, duration: Duration, kind: BannerKind) {
        let now = Instant::now();
        if !replaces_notice(self.pane.notice.as_ref(), kind, now) {
            return;
        }
        self.pane.notice = Some((msg.to_owned(), now + duration, kind));
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// BEL: the synthesised bell at `bell.strength` whatever `sound.enabled` says (BEL-1,
    /// rate-limited; the system beep when no audio engine could be made) and a Dock bounce
    /// when inactive (BEL-3).
    pub(crate) fn bell(&mut self) {
        let now = Instant::now();
        if self.bell_audio && self.last_beep.is_none_or(|t| now >= t + BEEP_EVERY) {
            self.last_beep = Some(now);
            if !self.sounds.bell() {
                macos::beep();
            }
        }
        if !self.focused {
            self.window
                .request_user_attention(Some(UserAttentionType::Informational));
        }
    }

    pub(crate) fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            match arboard::Clipboard::new() {
                Ok(c) => self.clipboard = Some(c),
                Err(e) => tracing::warn!("clipboard: {e}"),
            }
        }
        self.clipboard.as_mut()
    }

    /// Colour queries (OSC 4/10/11/12) answer with the exact-mode colours of the theme
    /// (FR-VT-5): xterm's 16 colours, ink as foreground and cursor, the paper as background.
    pub(crate) fn sync_palette(&self) {
        use inkterm_render::model::palette::XTERM_16;
        let rgb = |v: u32| inkterm_term::Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8);
        let (fg, paper, ink) = answer_colours(&self.eff(), self.color_policy.foreground);
        let palette = inkterm_term::Palette {
            foreground: rgb(fg),
            background: rgb(paper),
            cursor: rgb(ink),
            ansi: self.color_policy.palette.unwrap_or(XTERM_16).map(rgb),
        };
        for p in self.all_panes() {
            p.term.set_palette(palette.clone());
        }
    }

    pub(crate) fn focus(&mut self, focused: bool) {
        let focused = self.pinned_focus.unwrap_or(focused);
        self.focused = focused;
        // Focus events (mode 1004) through the core, ordered with its replies; only the
        // focused pane of the window has the keys.
        self.pane.term.focus_changed(focused);
        // Losing key status dims the scene to 70% over 200 ms and stops the flicker; it ends
        // a carry (SPEC 3.3 Carry "Ends immediately").
        if !focused {
            self.wan_hide();
            self.end_carry();
            // A key released while another window has the keys is silent (FR-SND-7).
            self.sounds.clear_pressed();
        }
        self.skin.set_focused(focused);
        for slot in self.parked.values_mut() {
            slot.skin.set_focused(focused);
        }
        // The cursor of every pane follows the window's key state (hollow when unfocused).
        for id in self.model.all_panes() {
            self.with_pane(id, Self::set_drawn_cursor);
        }
        self.window.request_redraw();
    }
}

#[cfg(test)]
mod notice_tests {
    use super::*;

    #[test]
    fn osc_answers_follow_the_scheme() {
        use inkterm_render::model::look::{INK_BLACK, NIGHT_INK, ThemeKind};
        let mut look = Look {
            theme: ThemeKind::Lamp,
            ..Look::default()
        };
        // Paper: dark ink on the sheet (the answers are unchanged for the paper scheme).
        assert_eq!(
            answer_colours(&look.effective(), None),
            (INK_BLACK, 0xEA_DB_D0, INK_BLACK)
        );
        // Night: the grey and the light ink; paper.color never reaches the answer (D302).
        look.scheme = inkterm_render::model::look::Scheme::Night;
        look.paper_colour = Some(0x10_20_30);
        assert_eq!(
            answer_colours(&look.effective(), None),
            (NIGHT_INK, 0x3A_3A_3A, NIGHT_INK)
        );
        look.night_paper = Some(0x44_55_66);
        assert_eq!(
            answer_colours(&look.effective(), None),
            (NIGHT_INK, 0x44_55_66, NIGHT_INK)
        );
        // A configured foreground still wins over the default ink.
        assert_eq!(
            answer_colours(&look.effective(), Some(0x00_FF_00)).0,
            0x00_FF_00
        );
        // Daylight ignores the scheme; paper.color is its sheet (D302).
        look.theme = ThemeKind::Daylight;
        assert_eq!(
            answer_colours(&look.effective(), None),
            (INK_BLACK, 0x10_20_30, INK_BLACK)
        );
    }

    #[test]
    fn info_does_not_replace_a_live_error_banner() {
        let now = Instant::now();
        let live = (
            String::new(),
            now + Duration::from_secs(5),
            BannerKind::Error,
        );
        let expired = (String::new(), now, BannerKind::Error);
        let info = (
            String::new(),
            now + Duration::from_secs(5),
            BannerKind::Info,
        );
        assert!(!replaces_notice(Some(&live), BannerKind::Info, now));
        assert!(replaces_notice(Some(&live), BannerKind::Error, now));
        assert!(replaces_notice(Some(&expired), BannerKind::Info, now));
        assert!(replaces_notice(Some(&info), BannerKind::Info, now));
        assert!(replaces_notice(None, BannerKind::Info, now));
    }
}
