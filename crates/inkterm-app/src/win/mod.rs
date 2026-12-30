//! One window: surface, renderer, geometry, chrome state, and the pane(s) it holds (one
//! today). Frame scheduling lives in [`frame`], keyboard / mouse / wheel in [`input`], input
//! method handling in [`ime`]; the shortcut actions are in [`crate::act`].

/// The renderer content of pane `$id` of window `$s`.
macro_rules! content {
    ($s:expr, $id:expr) => {
        $s.renderer.add_pane($crate::win::rid($id))
    };
}

mod acquire;
mod actor;
mod banner;
pub(crate) mod blast;
mod config;
mod events;
mod fall;
mod fall_e2e;
mod frame;
mod game;
mod games_button;
pub(crate) mod glass;
mod host_auto;
mod hosts;
mod hosts_panel;
mod ime;
mod input;
#[cfg(feature = "e2e-hooks")]
pub(crate) mod key_e2e;
mod lamp_e2e;
mod latency;
#[cfg(feature = "e2e-hooks")]
mod latency_e2e;
mod mark;
mod pace;
mod panes;
mod picture;
mod point;
mod quickbar;
mod remote_glue;
mod shell_e2e;
pub(crate) mod sidebar;
#[cfg(feature = "e2e-hooks")]
mod sidebar_e2e;
pub(crate) mod sidebar_focus;
pub(crate) mod sidebar_glue;
mod sidebar_input;
mod sidebar_menu;
mod sidebar_rename;
pub(crate) mod tabbar;
mod volley;
#[cfg(feature = "e2e-hooks")]
pub(crate) mod wake_e2e;
mod wanderer;
pub(crate) mod weather;
#[cfg(feature = "e2e-hooks")]
pub(crate) mod window_e2e;

pub(crate) use events::Outcome;
pub(crate) use panes::{Adopted, Panes, Slot, Taken, rid};

use crate::a11y;
use crate::app::UserEvent;
use crate::cli::{CursorSkin, Options};
use crate::config_bridge;
use crate::layout::model::{Metrics, Model};
use crate::layout::tree::PaneId;
use crate::pane::Pane;
use crate::shortcuts::Bindings;
use inkterm_macos::macos;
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
use inkterm_term::{PtyOptions, TermSize, TerminalConfig};
use std::collections::VecDeque;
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
/// How long the copied pill stays at the bottom of the sheet (docs/specs/copied-toast.md).
const TOAST_FOR: Duration = Duration::from_millis(inkterm_render::chrome::TOAST_MS);
/// Minimum spacing of audible bells (a burst of BELs beeps once).
const BEEP_EVERY: Duration = Duration::from_millis(150);
/// Length of the visual bell pulse (SPEC 3.9, D-FIX-03).
const BELL_PULSE: Duration = Duration::from_millis(120);
/// Bells this process handled (the bell sound's e2e counter, AC-2.3).
pub(crate) static BELLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The Dock badge of the bells rung while the app is inactive (D-FIX-18), one for the app.
static BELL_BADGE: std::sync::Mutex<BellBadge> = std::sync::Mutex::new(BellBadge { count: 0 });

/// Counts the bells rung while the app is inactive (D-FIX-18).
#[derive(Debug)]
pub(crate) struct BellBadge {
    count: u32,
}

impl BellBadge {
    /// A bell rang; `active` says whether the app is active. Returns the badge text to show
    /// when the app is inactive.
    pub(crate) fn on_bell(&mut self, active: bool) -> Option<String> {
        if active {
            return None;
        }
        self.count = self.count.saturating_add(1);
        Some(self.count.to_string())
    }

    /// The app became active: the count restarts. `true` when a badge was shown and must clear.
    pub(crate) fn on_activate(&mut self) -> bool {
        std::mem::take(&mut self.count) > 0
    }
}

/// The e2e test shell (D-FIX-22): with the `e2e-hooks` feature and `INKTERM_TEST_SHELL` set to an
/// absolute path, a pane without a profile command runs that program directly (no `login(1)`).
/// Release builds ignore the variable.
#[cfg(feature = "e2e-hooks")]
pub(crate) fn test_shell(command: Option<Vec<String>>) -> Option<Vec<String>> {
    if command.is_some() {
        return command;
    }
    let path = std::path::PathBuf::from(std::env::var_os("INKTERM_TEST_SHELL")?);
    path.is_absolute()
        .then(|| vec![path.to_string_lossy().into_owned()])
}

/// Release build: the profile command as it is.
#[cfg(not(feature = "e2e-hooks"))]
pub(crate) fn test_shell(command: Option<Vec<String>>) -> Option<Vec<String>> {
    command
}

/// Hook `INKTERM_PERF_E2E` for the live-settings measurement: counts the scale changes, the
/// re-layouts and the look applications, and prints the counts to stderr after each config
/// apply. Only with the `e2e-hooks` feature; release builds have none of it.
#[cfg(feature = "e2e-hooks")]
pub(crate) mod perf_counts {
    use std::sync::atomic::{AtomicU64, Ordering};

    pub(crate) static SCALE_CHANGED: AtomicU64 = AtomicU64::new(0);
    pub(crate) static RELAYOUT: AtomicU64 = AtomicU64::new(0);
    pub(crate) static APPLY_LOOK: AtomicU64 = AtomicU64::new(0);
    /// The Settings window's `update_all` calls (P-1 gate counter).
    pub(crate) static UPDATE_ALL: AtomicU64 = AtomicU64::new(0);
    /// The `fit_document` calls of the Settings views (P-1 gate counter).
    pub(crate) static FIT_DOCUMENT: AtomicU64 = AtomicU64::new(0);
    /// The Settings writes that replaced the file (P-3 gate counter).
    pub(crate) static FILE_WRITES: AtomicU64 = AtomicU64::new(0);
    /// A reload after the window's own write that re-applied a changed configuration (P-5).
    pub(crate) static OWN_WRITE_REAPPLY: AtomicU64 = AtomicU64::new(0);
    /// The drag previews the app re-parsed and applied (P-2 gate counter).
    pub(crate) static PREVIEW_APPLIED: AtomicU64 = AtomicU64::new(0);
    /// Frames the window rendered (a redraw that paced out or had nothing to draw is not one).
    pub(crate) static RENDERED: AtomicU64 = AtomicU64::new(0);
    /// Wall time of each rendered frame in ms, from the start of `Win::redraw` to the end of the
    /// frame's GPU wait (the offscreen fallback waits for the device).
    static FRAME_MS: std::sync::Mutex<Vec<(std::time::Instant, f64)>> =
        std::sync::Mutex::new(Vec::new());

    /// Records one rendered frame that started at `start` and ends now.
    pub(crate) fn note_frame(start: std::time::Instant) {
        if let Ok(mut v) = FRAME_MS.lock() {
            v.push((start, start.elapsed().as_secs_f64() * 1000.0));
        }
    }

    /// Takes the rendered frames recorded since the last reset, in order: (start, ms).
    pub(crate) fn take_frames() -> Vec<(std::time::Instant, f64)> {
        FRAME_MS
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default()
    }

    pub(crate) fn bump(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    /// Zeroes every counter (the start of a measured burst).
    pub(crate) fn reset() {
        for c in [
            &SCALE_CHANGED,
            &RELAYOUT,
            &APPLY_LOOK,
            &UPDATE_ALL,
            &FIT_DOCUMENT,
            &FILE_WRITES,
            &OWN_WRITE_REAPPLY,
            &PREVIEW_APPLIED,
            &RENDERED,
        ] {
            c.store(0, Ordering::Relaxed);
        }
        if let Ok(mut v) = FRAME_MS.lock() {
            v.clear();
        }
        inkterm_render::perf::reset();
    }

    pub(crate) fn get(counter: &AtomicU64) -> u64 {
        counter.load(Ordering::Relaxed)
    }

    pub(crate) fn report() {
        if std::env::var_os("INKTERM_PERF_E2E").is_none() {
            return;
        }
        eprintln!(
            "INKTERM_PERF scale_changed={} relayout={} apply_look={}",
            SCALE_CHANGED.load(Ordering::Relaxed),
            RELAYOUT.load(Ordering::Relaxed),
            APPLY_LOOK.load(Ordering::Relaxed),
        );
    }
}

/// The app became active: clears the bell badge (D-FIX-18).
pub(crate) fn app_activated() {
    if BELL_BADGE.lock().is_ok_and(|mut b| b.on_activate()) {
        macos::set_dock_badge(None);
    }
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

/// The display link of `window` (refactor step 9): each tick posts [`UserEvent::FrameTick`].
fn frame_link(
    window: &Window,
    proxy: &EventLoopProxy<UserEvent>,
) -> Option<inkterm_macos::display_link::DisplayLink> {
    let mtm = objc2::MainThreadMarker::new()?;
    let ns = crate::hotkey_panel::ns_window(window)?;
    let (proxy, id) = (proxy.clone(), window.id());
    inkterm_macos::display_link::DisplayLink::new(
        mtm,
        &ns,
        Box::new(move || {
            let _ = proxy.send_event(UserEvent::FrameTick(id));
        }),
    )
}

impl Drop for Win {
    fn drop(&mut self) {
        // The window is gone: its pressed-key set must not outlive it.
        ime::forget_window(self.window.id());
        fall_e2e::finish(self);
        wanderer::e2e_finish(self);
        mark::e2e_finish(self);
        actor::e2e_finish(self);
        weather::e2e_finish(self);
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
    /// The waits in `get_current_texture` (refactor step 9).
    acquire: acquire::Acquire,
}

impl Bench {
    /// One `get_current_texture` call of the run returned after `wait`.
    pub(crate) fn acquire(&mut self, wait: Duration) {
        self.acquire.note(wait);
    }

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
            "bench-cat: {:.1} MB in {:.3} s = {:.1} MB/s; frames {}; max frame gap {:.1} ms\n{}",
            mb,
            secs,
            mb / secs,
            self.frames,
            self.max_gap.max(tail).as_secs_f64() * 1e3,
            self.acquire.line()
        )
    }
}

/// Everything that exists while the window is open.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent window states (focus, occlusion, forced frame, fallback switch)"
)]
pub(crate) struct Win {
    /// Every pane of the window with its geometry and skin, keyed by `PaneId`; one of them is
    /// the active pane (the pane with the keys).
    pub(crate) panes: Panes,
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
    /// Where the tab press that set `tab_drag` landed (px) until the pointer has moved 4 pt:
    /// the in-bar reorder waits for it (B-009); `None` once the drag started.
    pub(crate) tab_press: Option<(f64, f64)>,
    /// The open inline tab rename (D-FIX-15).
    pub(crate) tab_rename: Option<crate::layout::window::TabRename>,
    /// The last press on a tab label: its index and time (double-click, D-FIX-15).
    pub(crate) last_tab_click: Option<(usize, Instant)>,
    /// The last press on the empty part of the title-bar band (double-click, bugfix-1 D-BF1-42).
    pub(crate) last_band_click: Option<Instant>,
    /// Presses the band took and double-click actions it ran, for the real-window probe.
    #[cfg(feature = "e2e-hooks")]
    pub(crate) band_counts: (u32, u32),
    /// Auto-scroll steps of selection drags, for the real-window probe.
    #[cfg(feature = "e2e-hooks")]
    pub(crate) autoscroll_steps: u32,
    /// The open inline editor over the tab label (B-008).
    pub(crate) tab_editor: Option<crate::tab_editor::TabEditor>,
    /// Generation of the last editor opened (see `is_tab_editor`).
    pub(crate) tab_editor_gen: u64,
    /// The open inline rename of a sidebar row (FR-SB-9); its field is `tab_editor`.
    pub(crate) sidebar_rename: Option<inkterm_core::sidebar::rename::Open>,
    /// When the focused pane's fallback title is next looked at (`poll_title`, B-002).
    pub(crate) title_poll_at: Instant,
    pub(crate) region_icon: Option<CursorIcon>,
    pub(crate) swallow_release: bool,
    /// Keys whose press Inkterm consumed: the window owns the set, so a release or a repeat of
    /// one is swallowed whatever pane has the focus (D-BF2-3).
    pub(crate) consumed: crate::keys::Consumed,
    /// The window asked to be closed (the app closes it after the event).
    pub(crate) close_requested: bool,
    /// Bumped whenever the native window title is set (the Dock menu list refreshes on it).
    pub(crate) title_rev: std::cell::Cell<u64>,
    pub(crate) window: Arc<Window>,
    pub(crate) surface: wgpu::Surface<'static>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) gpu: Gpu,
    pub(crate) renderer: Renderer,
    /// The theme picture the renderer has.
    picture: picture::Loaded,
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
    map_worker: MapWorker,
    /// Flicker clock origin.
    pub(crate) clock0: Instant,
    /// The weather of this window (`effects.weather`, `docs/specs/weather.md`).
    pub(crate) sky: weather::Sky,
    /// When the weather was last stepped (the next step's time step).
    pub(crate) sky_at: Option<Instant>,
    /// The origin of the weather's 1/60 s tick grid.
    pub(crate) sky_epoch: Instant,
    /// The pointer is on the weather button.
    pub(crate) weather_hover: bool,
    /// The pointer is over the Games pill (docs/specs/maze-game.md).
    pub(crate) games_hover: bool,
    /// The pointer is on the clear button below it (shown while it snows).
    pub(crate) clear_hover: bool,
    /// The letter blast of this window (`docs/specs/letter-blast.md`).
    pub(crate) blast: blast::BlastWin,
    /// The broken window (`docs/specs/break-glass.md`).
    pub(crate) glass: glass::GlassWin,
    /// The lamp game of this window (`docs/specs/lamp-game.md`).
    pub(crate) game: crate::game::Game,
    /// When the game was last stepped.
    pub(crate) game_at: Option<Instant>,
    /// The pane whose lamp the game has.
    pub(crate) game_pane: Option<crate::layout::tree::PaneId>,
    /// The playing lamp is being dragged.
    pub(crate) game_drag: bool,
    /// The game's button under the pointer.
    pub(crate) game_hover: Option<crate::game::Button>,
    /// The lamp that points to a waiting session (docs/specs/lamp-points.md).
    pub(crate) pointing: point::Pointing,
    /// Time of the last skin step.
    pub(crate) last_step: Instant,
    /// The skin was animating after the last rendered frame.
    pub(crate) was_animating: bool,
    /// The surface had no drawable at the last attempt (cleared by the next presented frame).
    pub(crate) no_drawable: bool,
    /// When a window without a drawable tries again (`frame.rs` `DRAWABLE_RETRY`).
    pub(crate) drawable_retry: Option<Instant>,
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
    /// The key handler's quit was "Quit and End All Sessions" (taken by the app, WP-SS7).
    pub(crate) quit_end: bool,
    /// Hidden by its red X or Close Window in session mode (D-SS-41).
    pub(crate) hidden: bool,
    /// Close Window asked to hide the window (taken by the app's reap, D-SS-41).
    pub(crate) hide_requested: bool,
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
    /// Pending paced redraw: of the offscreen fallback, or the latest start of a frame that
    /// waits for the display link (refactor step 9).
    pub(crate) paced_redraw: Option<Instant>,
    /// Display-link pacing of the on-screen frames (refactor step 9); `None` in a hidden
    /// automation run, in the hotkey window and when the window has no display link.
    pub(crate) pacer: Option<pace::Pacer>,
    /// Process start (cold-start measurement).
    pub(crate) started: Instant,
    pub(crate) atlas_overflow_logged: bool,
    /// System clipboard (created on first use).
    pub(crate) clipboard: Option<arboard::Clipboard>,
    pub(crate) copy_on_select: bool,
    /// When the last copy wrote to the clipboard: the "Copied" pill shows for [`TOAST_FOR`]
    /// from it (`win/banner.rs`, docs/specs/copied-toast.md).
    pub(crate) copied_at: Option<Instant>,
    /// When Command went down alone (with Control at most) and no key followed: the sidebar's
    /// shortcut chips show once it has been held for `CHIPS_AFTER` (`win/sidebar.rs`).
    pub(crate) cmd_down: Option<Instant>,
    /// The shortcut chips the sidebar shows now.
    pub(crate) chips: sidebar::Chips,
    pub(crate) bell_audio: bool,
    pub(crate) last_beep: Option<Instant>,
    /// Start of the visual bell pulse; `None` when no pulse runs (no idle frames).
    pub(crate) bell_pulse_start: Option<Instant>,
    /// The application's sound front end (replaced by the shared one after creation).
    pub(crate) sounds: std::rc::Rc<crate::sound::Sounds>,
    /// The hosts and gateways, shared with the application.
    pub(crate) hosts: std::rc::Rc<crate::hosts::Hub>,
    /// HOSTS and GATEWAYS in the sidebar.
    pub(crate) hosts_ui: hosts_panel::HostsUi,
    /// Font size of the options (Cmd+0 returns to it).
    pub(crate) base_font_size: f32,
    /// The options in force (command line over the configuration file, see
    /// [`Win::apply_options`]); also what shapes the layout.
    pub(crate) opts_layout: Options,
    /// The bottom model (fixture padding) the grid was last laid out with; [`Win::apply_look`]
    /// re-lays out only when the look changes it.
    pub(crate) laid_out_fixture: bool,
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
    /// Notes from fitting the grid to the window size limit (B-005): shown in the banner.
    pub(crate) grid_notes: Vec<String>,
    /// `Some` for the hotkey window (FR-HK): its panel state (`hotkey_panel.rs`).
    pub(crate) hotkey: Option<crate::hotkey_panel::Panel>,
    /// The app's feed of the window's sidebar model (`Model::sidebar`): the `[sidebar]` values,
    /// the cached deadline and the output gate (`win/sidebar_glue.rs`, FR-SB-7, FR-SB-16).
    pub(crate) sidebar: sidebar_glue::SidebarFeed,
    /// Server panes that run a command and have no mirror yet (`win/remote_glue.rs`, FR-SP-3).
    pub(crate) mirrors_wanted: std::collections::VecDeque<PaneId>,
    /// The sidebar's cached view and its dirty state (`win/sidebar.rs`, FR-SB-16 R1, R2).
    pub(crate) sidebar_paint: sidebar::SidebarPaint,
    /// The clear-screen letter fall of this window (`win/fall.rs`).
    pub(crate) fall: crate::fall::FallDriver,
    /// Where Reduce Motion is read for the fall (FR-FX-7): the system setting in production.
    pub(crate) motion: Box<dyn crate::fall::MotionPolicy>,
    /// [`Renderer::glyph_rebuilds`] as of the last frame.
    pub(crate) fall_rebuilds: u64,
    /// The visitors of the dark corner of this window (`win/wanderer.rs`).
    pub(crate) wan: crate::wanderer::WandererDriver,
    /// The pane the appearance in progress is in.
    pub(crate) wan_pane: Option<PaneId>,
    /// The letters the hunter shoots at while he is there (`win/volley.rs`).
    pub(crate) volley: Option<crate::volley::Volley>,
    /// Last write to a pane and last content-changing snapshot of it while it was the
    /// focused pane (the scheduler's soft conditions, FR-WAN-4); drained by `wan_tick`.
    pub(crate) wan_input: std::cell::Cell<Option<Instant>>,
    pub(crate) wan_output: std::cell::Cell<Option<Instant>>,
    /// Mark drawing state (flattener, per-pane figure cache; `win/mark.rs`).
    pub(crate) gfx: mark::MarkGfx,
    /// Mark frames drawn (every due frame of every pane; the e2e report and tests).
    pub(crate) mark_frames: u64,
    /// The AI status actors: picks, places, pixels (`win/actor.rs`).
    pub(crate) actors: actor::ActorGfx,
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
        word_separators: o.word_separators.clone(),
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

/// Whether the grid must be laid out again for the bottom model `bottom` (SPEC 3.3.3): the layout
/// last used `laid_out` for its fixture padding.
pub(crate) fn fixture_relayout_needed(laid_out: bool, bottom: bool) -> bool {
    laid_out != bottom
}

/// Layout options from the command line (SPEC 3.2 `window.desk_margin`, 3.9 title bar
/// strip, 3.3.3 fixture padding while the bottom model's fixture is shown).
pub(crate) fn layout_opts(o: &Options, font_pt: f32, fixture: bool) -> LayoutOpts {
    LayoutOpts {
        desk_margin_pt: o.desk_margin,
        top_inset_pt: TITLEBAR_PT,
        font_pt,
        fixture,
        padding_pt: o.padding_pt,
    }
}

/// Brightness multiplier of the visual bell at `now` (SPEC 3.9): 1.25 at the bell, easing to 1.0
/// over [`BELL_PULSE`].
pub(crate) fn bell_boost(start: Option<Instant>, now: Instant) -> f32 {
    let Some(start) = start else {
        return 1.0;
    };
    let t = now.saturating_duration_since(start).as_secs_f32() / BELL_PULSE.as_secs_f32();
    if t < 1.0 {
        1.0 + 0.25 * (1.0 - t).powi(2)
    } else {
        1.0
    }
}

/// The bell limiter (D-FIX-03): one rate limit ([`BEEP_EVERY`]) for the audio bell and the visual
/// pulse. A bell at `now` that passes sets `last` and, with `pulse` on, starts the pulse at `now`.
/// Returns whether the bell passed.
fn bell_limiter(
    last: &mut Option<Instant>,
    pulse_start: &mut Option<Instant>,
    now: Instant,
    pulse: bool,
) -> bool {
    if !last.is_none_or(|t| now >= t + BEEP_EVERY) {
        return false;
    }
    *last = Some(now);
    if pulse {
        *pulse_start = Some(now);
    }
    true
}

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

/// Prefix of a start-up error that is a usage error (exit 2, B-005): `App::fail` strips it.
pub(crate) const USAGE_ERROR: &str = "usage error: ";

/// Largest window side a new window is created with (B-005, D-FIX-14): the texture limit the
/// GPU device is requested with.
pub(crate) const MAX_WINDOW_SIDE_PX: u32 = 8192;

/// The grid a new window opens with (B-005). `px` gives the window size of a grid. A grid that
/// fits `MAX_WINDOW_SIDE_PX` per side is kept. Otherwise a side given on the command line
/// (`cli` = cols, rows; `font` = `--font-size`) is a usage error, and a configured side is
/// reduced to the largest that fits, with the normal out-of-range note.
///
/// # Errors
/// A usage error (prefixed by [`USAGE_ERROR`]) for a command-line value that does not fit.
pub(crate) fn fit_grid(
    grid: (u16, u16),
    font: Option<f32>,
    cli: (bool, bool),
    px: impl Fn(u16, u16) -> (u32, u32),
) -> Result<((u16, u16), Vec<String>), String> {
    let max = MAX_WINDOW_SIDE_PX;
    let fits = |cols: u16, rows: u16| {
        let (w, h) = px(cols, rows);
        w <= max && h <= max
    };
    let (cols, rows) = grid;
    if fits(cols, rows) {
        return Ok((grid, Vec::new()));
    }
    if let Some(size) = font {
        let (w, h) = px(cols, rows);
        return Err(format!(
            "{USAGE_ERROR}--font-size {size} with {cols}x{rows} needs a {w}x{h} px window; the maximum is {max} px per side"
        ));
    }
    let mut notes = Vec::new();
    let (mut c, mut r) = (cols, rows);
    if px(c, r).0 > max {
        let best = (2..=cols).rev().find(|&x| px(x, r).0 <= max).unwrap_or(2);
        if cli.0 {
            return Err(format!(
                "{USAGE_ERROR}--cols {cols} exceeds the maximum {best} for this font size"
            ));
        }
        notes.push(inkterm_config::out_of_range_message(
            "window.columns",
            &cols.to_string(),
            "2",
            &best.to_string(),
            &best.to_string(),
        ));
        c = best;
    }
    if px(c, r).1 > max {
        let best = (1..=rows).rev().find(|&y| px(c, y).1 <= max).unwrap_or(1);
        if cli.1 {
            return Err(format!(
                "{USAGE_ERROR}--rows {rows} exceeds the maximum {best} for this font size"
            ));
        }
        notes.push(inkterm_config::out_of_range_message(
            "window.rows",
            &rows.to_string(),
            "1",
            &best.to_string(),
            &best.to_string(),
        ));
        r = best;
    }
    if !fits(c, r) {
        return Err(format!(
            "{USAGE_ERROR}the window does not fit {max} px per side even at {c}x{r}"
        ));
    }
    Ok(((c, r), notes))
}

/// The surface size to configure: each side limited to the GPU's largest 2D texture (B-005,
/// D-FIX-14), and at least 1. A window larger than that draws into the visible part only.
/// Room the tab bar keeps for the Games pill in a window `width_pt` wide (pt): none where
/// the window is too narrow to show it.
pub(crate) fn games_room_pt(width_pt: f64) -> f64 {
    if width_pt >= f64::from(games_button::MIN_WINDOW_PT) {
        games_button::PILL_ROOM_PT
    } else {
        0.0
    }
}

pub(crate) fn clamp_surface(w: u32, h: u32, max: u32) -> (u32, u32) {
    (w.clamp(1, max.max(1)), h.clamp(1, max.max(1)))
}

/// Theme for a macOS appearance (`appearance.follow_system`, SPEC 3.10).
fn theme_for(t: Option<Theme>) -> ThemeKind {
    match t {
        Some(Theme::Light) => ThemeKind::Daylight,
        _ => ThemeKind::Lamp,
    }
}

/// The window appearance to ask AppKit for: `None` keeps the system one (`--follow-system`).
/// The native title text and the traffic lights are painted from it, so the night sheet needs
/// the dark appearance; the light one draws a near-black title on the dark paper.
#[must_use]
fn window_theme(follow_system: bool, night: bool) -> Option<Theme> {
    if follow_system {
        None
    } else if night {
        Some(Theme::Dark)
    } else {
        Some(Theme::Light)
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
        Self::new_with(el, opts, proxy, started, cwd, None, &mut None)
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
        adopt: &mut Option<panes::Adopted>,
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
        // `font.line_height`, `font.letter_spacing`, `font.ligatures` (SPEC 3.7). Set on the text
        // system before the cell metrics below, so the first window is sized for them.
        text.set_spacing(opts.line_height, opts.letter_spacing)
            .map_err(|e| format!("fonts: {e}"))?;
        text.set_ligatures(opts.ligatures);
        tracing::debug!(
            ligatures = opts.ligatures,
            "text system: font.ligatures set"
        );
        tracing::info!(chain = ?text.chain(), ms = t0.elapsed().as_millis(), "fonts loaded");
        let m = text.metrics();
        let bottom_guess = opts.lamp_model.unwrap_or(LampModel::Bottom) == LampModel::Bottom
            && opts.lamp != Some(false)
            && !opts.plain;
        let px = |cols: u16, rows: u16| {
            Geometry::window_for_grid_with(
                u32::from(cols),
                u32::from(rows),
                assumed_scale,
                m.cell_w,
                m.cell_h,
                layout_opts(opts, font_size, bottom_guess),
            )
        };
        let font_flag = opts.given.contains("--font-size").then_some(font_size);
        let cli_grid = (opts.given.contains("--cols"), opts.given.contains("--rows"));
        let ((cols, rows), grid_notes) = fit_grid((opts.cols, opts.rows), font_flag, cli_grid, px)?;
        let (w, h) = px(cols, rows);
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
        if let Some(theme) = window_theme(opts.follow_system, opts.tuning.night_in_effect()) {
            attrs = attrs.with_theme(Some(theme));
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
        if let Some(a) = &adopt {
            // A window opened by a tab move appears where the tab was dropped (B-009).
            attrs = attrs.with_position(a.position);
        }
        let window = Arc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        window.set_ime_allowed(true);
        // The tab bar lies in the title-bar band: its presses are the view's, not the title
        // bar's (bugfix-1 D-BF1-40).
        if let Some(view) = crate::responder::ns_view(&window) {
            // SAFETY: winit's AppKit content view of the window just made, alive with it; this
            // is the main thread's event loop.
            let view: &objc2_app_kit::NSView = unsafe { view.cast().as_ref() };
            if !inkterm_macos::titlebar::claim_presses(view) {
                tracing::warn!("title bar: the content view does not keep its presses");
            }
        }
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
        let (width, height) = clamp_surface(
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
                padding_pt: o.padding_pt,
            },
            o.tab_bar,
        );
        // A window opened by a tab move starts with that tab; its focused pane is the active one
        // and no shell is spawned for it (B-009).
        // The taken tab stays in `adopt` until the last step that can fail has passed, so a
        // failed start hands it back to the caller with its PTYs.
        let first = match adopt.as_ref() {
            Some(a) => {
                let first = a.taken.tab.focused();
                model
                    .adopt_window(a.taken.tab.clone(), &a.taken.statuses)
                    .map_err(|e| e.to_string())?;
                first
            }
            None => first,
        };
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
        let mut shown = None;
        picture::sync(&mut renderer, &mut shown, &eff);
        renderer.set_cursor_colour(o.cursor_colour);
        renderer.set_selection_colour(o.selection_colour);
        let mut skin = Skin::new();
        skin.set_focused(o.focus.unwrap_or(true));
        skin.set_layout(&geo, &eff);
        skin.update_map(&geo, &eff);
        renderer.upload_pane_ink_map(rid(first), skin.map());
        let mut pane_focus = PaneFocus::new();
        pane_focus.set_focused(rid(first), None, &eff);

        let bench = match &opts.bench_cat {
            Some(file) => Some(Bench {
                bytes: std::fs::metadata(file)
                    .map_err(|e| format!("{}: {e}", file.display()))?
                    .len(),
                start: Instant::now(),
                last_frame: None,
                max_gap: Duration::ZERO,
                frames: 0,
                acquire: acquire::Acquire::default(),
            }),
            None => None,
        };
        let mut adopted_rest = Vec::new();
        let pane = if let Some(a) = adopt.take() {
            let panes::Taken { mut slots, .. } = a.taken;
            let loaded = panes::take_slot(&mut slots, first)
                .ok_or("the adopted tab has no slot for its focused pane")?;
            adopted_rest = slots;
            let mut pane = loaded.pane;
            pane.snapshot_due = true;
            pane.reconvert = true;
            pane.term.focus_changed(false);
            pane
        } else {
            let term_size = term_size(&geo);
            let wakeup_proxy = proxy.clone();
            let wakeup = crate::app::pane_waker(
                move |event| {
                    let _ = wakeup_proxy.send_event(event);
                },
                first,
            );
            let pty = PtyOptions {
                command: test_shell(opts.command.clone()),
                cwd: cwd.map(std::path::Path::to_path_buf),
                env: pty_env(opts),
                pane_id: first.0,
                locale: None,
                inject: shell_injection(opts),
                night_scheme: opts.tuning.night_in_effect(),
                editor_defaults: opts.editor_defaults,
            };
            let (term, remote) =
                crate::mux_link::spawn_terminal(term_size, terminal_config(opts), &pty, wakeup)?;
            tracing::info!(
                cols = geo.cols,
                rows = geo.rows,
                scale,
                startup_ms = started.elapsed().as_millis(),
                "pane started"
            );
            let mut p = Pane::new(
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
                    schemes: opts.link_schemes.clone(),
                    detect_urls: opts.detect_urls,
                },
            );
            p.remote = remote;
            p
        };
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
        let pacer = if opts.bench_hidden || panel.is_some() {
            None
        } else {
            frame_link(&window, proxy).map(pace::Pacer::new)
        };
        let mut win = Self {
            panes: Panes::new(first, Slot { pane, geo, skin }),
            model,
            pane_focus,
            map_queue: VecDeque::new(),
            proxy: proxy.clone(),
            drag: None,
            capture: None,
            ptr: winit::dpi::PhysicalPosition::new(0.0, 0.0),
            hover_tab: None,
            overlays: quickbar::Overlays {
                quick: opts.quick_bar,
                ..quickbar::Overlays::default()
            },
            hover_pane: None,
            tab_drag: None,
            tab_press: None,
            tab_rename: None,
            last_tab_click: None,
            last_band_click: None,
            #[cfg(feature = "e2e-hooks")]
            band_counts: (0, 0),
            #[cfg(feature = "e2e-hooks")]
            autoscroll_steps: 0,
            tab_editor: None,
            tab_editor_gen: 0,
            sidebar_rename: None,
            title_poll_at: Instant::now(),
            region_icon: None,
            swallow_release: false,
            consumed: crate::keys::Consumed::default(),
            close_requested: false,
            title_rev: std::cell::Cell::new(0),
            window,
            surface,
            config,
            gpu,
            renderer,
            picture: shown,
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
            map_worker: MapWorker::spawn(proxy.clone())?,
            clock0,
            sky: weather::Sky::new(weather::seed_of_now()),
            sky_at: None,
            sky_epoch: Instant::now(),
            weather_hover: false,
            games_hover: false,
            clear_hover: false,
            blast: blast::BlastWin::default(),
            glass: glass::GlassWin::default(),
            game: crate::game::Game::default(),
            game_at: None,
            game_pane: None,
            game_drag: false,
            game_hover: None,
            pointing: point::Pointing::default(),
            last_step: Instant::now(),
            was_animating: false,
            last_flicker: 1.0,
            no_drawable: false,
            drawable_retry: None,
            next_flicker: None,
            font_size,
            modifiers: WinitModifiers::default(),
            focused: opts.focus.unwrap_or(true),
            occluded: false,
            force_frame: true,
            quit_end: false,
            hidden: false,
            hide_requested: false,
            frames: 0,
            bench,
            latency: latency::Probe::from_env(),
            output_seen: false,
            output_logged: false,
            render_occluded: opts.render_occluded,
            fallback: None,
            last_frame: None,
            paced_redraw: None,
            pacer,
            started,
            atlas_overflow_logged: false,
            clipboard: None,
            copy_on_select: opts.copy_on_select,
            copied_at: None,
            cmd_down: None,
            chips: sidebar::Chips::Off,
            bell_audio: opts.bell_audio,
            last_beep: None,
            bell_pulse_start: None,
            sounds: std::rc::Rc::new(crate::sound::Sounds::with_factory(Box::new(|| None))),
            hosts: std::rc::Rc::default(),
            hosts_ui: hosts_panel::HostsUi::default(),
            base_font_size: font_size,
            opts_layout: opts.clone(),
            // The first layout above used `eff.bottom` (layout_opts): the flag must say so, or the
            // first look change away from the bottom model would skip the relayout.
            laid_out_fixture: eff.bottom,
            bindings: Bindings::new(&opts.keybindings),
            option_as_meta: opts.option_as_meta,
            color_policy: opts.color_policy,
            paste_confirm: opts.paste_confirm,
            profile: None,
            grid_notes,
            hotkey: None,
            fall,
            motion,
            fall_rebuilds,
            wan: wanderer::driver(opts.effects.visitors, 0.0, clock0),
            wan_pane: None,
            volley: None,
            wan_input: std::cell::Cell::new(None),
            wan_output: std::cell::Cell::new(None),
            gfx: mark::MarkGfx::default(),
            mark_frames: 0,
            actors: actor::ActorGfx::new(wanderer::seed()),
            sidebar: sidebar_glue::SidebarFeed::new(opts.bench_hidden),
            mirrors_wanted: std::collections::VecDeque::new(),
            sidebar_paint: sidebar::SidebarPaint::default(),
        };
        for (id, slot) in adopted_rest {
            win.insert_slot(id, slot);
        }
        win.fall_sync();
        win.wan_sync();
        win.actor_config();
        win.wan_force_due();
        // A new window is visible; it is key when it is bench-hidden or pinned key (D-SB-s).
        win.sidebar_visible(true);
        win.sidebar_key(opts.bench_hidden || opts.focus == Some(true));
        #[cfg(feature = "e2e-hooks")]
        latency_e2e::start(&win, opts.bench_hidden);
        Ok(win)
    }

    /// The effective look (theme, plain mode and accessibility overrides resolved).
    pub(crate) fn eff(&self) -> EffectiveLook {
        self.look.effective()
    }

    /// Applies a changed look: pass A is rebuilt if the effective look changed, the ink-state
    /// map is recomputed, a frame is drawn.
    pub(crate) fn apply_look(&mut self) {
        #[cfg(feature = "e2e-hooks")]
        perf_counts::bump(&perf_counts::APPLY_LOOK);
        self.sync_palette();
        // The sidebar takes the scheme and the contrast of the look (FR-SB-6).
        self.sidebar_paint.mark_dirty();
        // Plain mode or the daylight theme switch the visitor off (FR-WAN-4/5).
        self.wan_sync();
        // Lamp off or plain mode ends a carry (SPEC 3.3 Carry "Ends immediately").
        if !self.carry_enabled() {
            self.end_carry(self.panes.active_id());
        }
        let eff = self.eff();
        // The native title and the traffic lights are painted from the window appearance, and
        // AppKit keeps the old one after a live theme switch: the night sheet takes the dark
        // appearance, so a title drawn for the light one cannot stay unreadable on it.
        if let Some(theme) = window_theme(self.follow_system, eff.night)
            && self.window.theme() != Some(theme)
        {
            self.window.set_theme(Some(theme));
        }
        self.renderer.set_look(&eff, self.mode);
        picture::sync(&mut self.renderer, &mut self.picture, &eff);
        self.each_skin(|s, _| s.settings_changed());
        self.force_frame = true;
        // The bottom padding holds the fixture only while it is shown (SPEC 3.3.3): the grid is
        // laid out again only when the bottom model changes, not on every colour or ink change.
        if fixture_relayout_needed(self.laid_out_fixture, eff.bottom) {
            self.relayout();
        }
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
    pub(crate) fn show_notice(&mut self, pn: PaneId, msg: &str) {
        self.show_notice_for(pn, msg, NOTICE_FOR);
    }

    /// Shows `msg` in the banner for `duration` (config banners stay longer).
    pub(crate) fn show_notice_for(&mut self, pn: PaneId, msg: &str, duration: Duration) {
        self.show_banner(pn, msg, duration, BannerKind::Info);
    }

    /// Shows `msg` in the banner for `duration` with an explicit severity.
    pub(crate) fn show_banner(
        &mut self,
        pn: PaneId,
        msg: &str,
        duration: Duration,
        kind: BannerKind,
    ) {
        let now = Instant::now();
        if !replaces_notice(self.panes.at(pn).pane.notice.as_ref(), kind, now) {
            return;
        }
        self.panes.at_mut(pn).pane.notice = Some((msg.to_owned(), now + duration, kind));
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// BEL: the synthesised bell at `bell.strength` whatever `sound.enabled` says (BEL-1,
    /// rate-limited; the system beep when no audio engine could be made) and a Dock bounce
    /// when inactive (BEL-3).
    pub(crate) fn bell(&mut self) {
        BELLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = Instant::now();
        // Dock badge while the app is inactive (D-FIX-18); every BEL counts.
        let badge = BELL_BADGE
            .lock()
            .ok()
            .and_then(|mut b| b.on_bell(crate::notify::app_active()));
        if let Some(text) = badge {
            macos::set_dock_badge(Some(&text));
        }
        // One rate limiter for both outputs: the audio bell and the visual pulse (D-FIX-03).
        let pulse = self.opts_layout.bell_visual && !self.look.reduce_motion;
        if bell_limiter(&mut self.last_beep, &mut self.bell_pulse_start, now, pulse) {
            if self.bell_audio && !self.sounds.bell() {
                macos::beep();
            }
            if pulse {
                self.force_frame = true;
                self.window.request_redraw();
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
        // OSC 12 answers the effective cursor colour: `colors.cursor`, else the default ink.
        let cursor = self.opts_layout.cursor_colour.unwrap_or(ink);
        let palette = inkterm_term::Palette {
            foreground: rgb(fg),
            background: rgb(paper),
            cursor: rgb(cursor),
            ansi: self.color_policy.palette.unwrap_or(XTERM_16).map(rgb),
        };
        for p in self.all_panes() {
            p.term.set_palette(palette.clone());
        }
    }

    pub(crate) fn focus(&mut self, focused: bool) {
        let focused = self.pinned_focus.unwrap_or(focused);
        self.focused = focused;
        self.sidebar_key(focused);
        // Focus events (mode 1004) through the core, ordered with its replies; only the
        // focused pane of the window has the keys.
        self.panes.active().pane.term.focus_changed(focused);
        // Losing key status dims the scene to 70% over 200 ms and stops the flicker; it ends
        // a carry (SPEC 3.3 Carry "Ends immediately").
        if !focused {
            // No pointer capture outlives the key status (SK-5, D-BF2-4).
            self.capture = input::capture_after(self.capture, input::CaptureStep::ResignKey);
            self.sidebar_cancel_drags();
            self.cancel_sidebar_rename();
            self.wan_hide();
            self.end_carry(self.panes.active_id());
            // A key released while another window has the keys is silent (FR-SND-7).
            self.sounds.clear_pressed();
        }
        for (_, slot) in self.panes.each_mut() {
            slot.skin.set_focused(focused);
        }
        // The cursor of every pane follows the window's key state (hollow when unfocused).
        for id in self.model.all_panes() {
            if self.panes.has(id) {
                self.set_drawn_cursor(id);
            }
        }
        self.window.request_redraw();
    }
}

#[cfg(test)]
mod fixture_layout_tests {
    use super::fixture_relayout_needed;

    /// The grid laid out with the bottom model's padding (start-up on the bottom model) must be
    /// laid out again when the model changes away from it, and a layout that already matches
    /// must not be laid out again (the regression: the start-up flag was false).
    #[test]
    fn leaving_the_bottom_model_relays_out_the_grid() {
        // Start-up on the bottom model: the first layout had the padding.
        let start_bottom = true;
        assert!(fixture_relayout_needed(start_bottom, false));
        assert!(!fixture_relayout_needed(start_bottom, true));
        // Start-up without it: no padding, and a switch to the bottom model lays out.
        assert!(!fixture_relayout_needed(false, false));
        assert!(fixture_relayout_needed(false, true));
    }
}

#[cfg(test)]
mod notice_tests {
    use super::*;

    #[test]
    fn grid_that_does_not_fit_is_a_usage_error_from_the_command_line() {
        // 18 px per column, 40 px per row: 1000x500 is 18000x20000 px.
        let px = |c: u16, r: u16| (u32::from(c) * 18, u32::from(r) * 40);
        let err = fit_grid((1000, 500), None, (true, false), px).unwrap_err();
        assert!(
            err.starts_with(USAGE_ERROR) && err.contains("--cols 1000"),
            "{err}"
        );
        let err = fit_grid((80, 500), None, (false, true), px).unwrap_err();
        assert!(err.contains("--rows 500 exceeds the maximum 204"), "{err}");
        let err = fit_grid((80, 24), Some(96.0), (false, false), |_, _| (9216, 600)).unwrap_err();
        assert!(
            err.contains("--font-size 96") && err.contains("8192"),
            "{err}"
        );
    }

    #[test]
    fn configured_grid_is_reduced_to_fit_with_a_note() {
        let px = |c: u16, r: u16| (u32::from(c) * 18, u32::from(r) * 40);
        let ((cols, rows), notes) = fit_grid((1000, 500), None, (false, false), px).unwrap();
        assert_eq!((cols, rows), (455, 204));
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(notes[0].contains("`window.columns` = 1000"), "{}", notes[0]);
        assert!(notes[1].contains("`window.rows` = 500"), "{}", notes[1]);
        // A grid that fits is untouched and has no note.
        assert_eq!(
            fit_grid((80, 24), None, (false, false), px).unwrap(),
            ((80, 24), vec![])
        );
    }

    #[test]
    fn surface_is_clamped_to_the_gpu_texture_limit() {
        // B-005 / D-FIX-14: a side never exceeds the limit, and never drops below 1.
        assert_eq!(clamp_surface(800, 600, 8192), (800, 600));
        assert_eq!(clamp_surface(9216, 600, 8192), (8192, 600));
        assert_eq!(clamp_surface(100, 20000, 8192), (100, 8192));
        assert_eq!(clamp_surface(0, 0, 8192), (1, 1));
        assert_eq!(clamp_surface(10, 10, 0), (1, 1));
    }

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
        // Daylight ignores the scheme; paper.color is its sheet (D302), and a dark one takes
        // the light ink.
        look.theme = ThemeKind::Daylight;
        assert_eq!(
            answer_colours(&look.effective(), None),
            (NIGHT_INK, 0x10_20_30, NIGHT_INK)
        );
        look.paper_colour = Some(0xF0_E8_D8);
        assert_eq!(
            answer_colours(&look.effective(), None),
            (INK_BLACK, 0xF0_E8_D8, INK_BLACK)
        );
    }

    /// A program picks its light or dark colours from these answers.
    #[test]
    fn osc_answers_follow_a_ready_made_theme() {
        use inkterm_render::model::color::{hex, luminance};
        use inkterm_render::model::look::Scheme;
        for t in &inkterm_render::model::ready::READY {
            let look = Look {
                ready: Some(t),
                ..Look::default()
            };
            let (fg, bg, cursor) = answer_colours(&look.effective(), None);
            assert_eq!((fg, cursor), (t.ink, t.ink));
            let dark = luminance(hex(bg)) < 0.18;
            assert_eq!(dark, t.scheme == Scheme::Night, "{} {bg:06x}", t.name);
        }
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

#[cfg(test)]
mod bell_tests {
    use super::*;

    #[test]
    fn the_window_appearance_follows_the_sheet() {
        // The night sheet takes the dark appearance; AppKit's light one draws a near-black
        // title on it. `--follow-system` keeps the owner's appearance on both.
        assert_eq!(window_theme(false, true), Some(Theme::Dark));
        assert_eq!(window_theme(false, false), Some(Theme::Light));
        assert_eq!(window_theme(true, true), None);
        assert_eq!(window_theme(true, false), None);
    }

    #[test]
    fn bell_badge_counts_while_inactive_and_clears_on_activate() {
        let mut b = BellBadge { count: 0 };
        assert_eq!(b.on_bell(true), None);
        assert_eq!(b.on_bell(false), Some("1".to_owned()));
        assert_eq!(b.on_bell(false), Some("2".to_owned()));
        assert!(b.on_activate());
        assert!(!b.on_activate(), "nothing left to clear");
        assert_eq!(b.on_bell(false), Some("1".to_owned()), "the count restarts");
    }

    #[test]
    fn visual_bell_starts_at_1_25_and_is_back_to_1_after_120_ms() {
        let t0 = Instant::now();
        assert!((bell_boost(Some(t0), t0) - 1.25).abs() < 1e-6);
        assert!((bell_boost(Some(t0), t0 + Duration::from_millis(120)) - 1.0).abs() < 1e-6);
        assert!((bell_boost(Some(t0), t0 + Duration::from_millis(500)) - 1.0).abs() < 1e-6);
        assert!((bell_boost(None, t0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_bell_within_the_limit_does_not_restart_the_pulse() {
        let t0 = Instant::now();
        let (mut last, mut pulse) = (None, None);
        assert!(bell_limiter(&mut last, &mut pulse, t0, true));
        assert_eq!(pulse, Some(t0));
        // A second bell 100 ms later is inside BEEP_EVERY (150 ms): no restart, no beep.
        let t1 = t0 + Duration::from_millis(100);
        assert!(!bell_limiter(&mut last, &mut pulse, t1, true));
        assert_eq!(pulse, Some(t0));
        assert_eq!(last, Some(t0));
        // At 150 ms the limit has passed and the pulse restarts.
        let t2 = t0 + BEEP_EVERY;
        assert!(bell_limiter(&mut last, &mut pulse, t2, true));
        assert_eq!(pulse, Some(t2));
    }

    #[test]
    fn a_bell_with_the_visual_bell_off_starts_no_pulse() {
        let t0 = Instant::now();
        let (mut last, mut pulse) = (None, None);
        assert!(bell_limiter(&mut last, &mut pulse, t0, false));
        assert_eq!(pulse, None);
        assert_eq!(last, Some(t0));
    }
}
