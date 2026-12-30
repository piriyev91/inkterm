//! The application: windows with tabs and split panes (SPEC 11, M1; skin of SPEC 3 from M2;
//! layout of SPEC 3.2 / 4.5 from M4).
//!
//! Frame scheduling (SPEC 5.6): the pane thread posts a coalesced wakeup through an
//! [`EventLoopProxy`] with its pane id; the main thread takes that pane's events and asks the
//! pane's window for a redraw. A redraw
//! copies the snapshot, converts damaged rows only, and renders only when something changed,
//! so an idle window renders no frames. Skin animations (lamp follow, crossfades, reading
//! mode, focus dim, strikes) advance by the real frame interval and request the next frame
//! (vsync paced) until they settle; flicker frames are capped at 30 fps and stop while the
//! window is inactive or occluded. A lamp-only frame re-runs pass B only. A cursor blink
//! phase (on by default, hard on/off, steady while typing, unfocused or occluded) redraws the
//! cursor overlay only: no row is rebuilt.

mod host_ask;
mod host_form;
mod hosts;

use crate::a11y;
use crate::cli::Options;
use crate::close::{self, Scope};
use crate::config_bridge::{self, ConfigState};
use crate::hotkey::{self, selftest};
use crate::hotkey_panel;
use crate::instance::Intake;
use crate::layout::model::TabHit;
use crate::layout::session::Session;
use crate::layout::tree::PaneId;
use crate::layout::window::StoredWindow;
use crate::menu_glue::{self, Checks, Dispatch, MenuBar, MenuPick};
use crate::paste;
use crate::responder::{self, Edit};
use crate::session_glue::{self, Saver};
use crate::win::tabbar::{DropFrame, DropTarget, local_point, pick_drop_target, screen_points};
use crate::win::{Adopted, Outcome, Taken, Win};
use inkterm_config::schema::Val;
use inkterm_macos::dock;
use inkterm_render::chrome::BannerKind;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, Ime, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::WindowId;

/// Messages from other threads to the event loop.
#[derive(Debug, Clone, PartialEq)]
pub enum UserEvent {
    /// A pane has a new snapshot or events; the id names the pane (refactor step 3).
    Wakeup(PaneId),
    /// The macOS accessibility display options changed.
    Accessibility,
    /// The map thread finished an ink-state map.
    MapReady,
    /// A tick of a window's display link while a frame waits for it (refactor step 9,
    /// `win/pace.rs`).
    FrameTick(WindowId),
    /// An open request from the IPC socket or an Apple Event (`instance::Intake`).
    Open(OpenRequest),
    /// The watcher queued a reload of the configuration file (`config_bridge`).
    ConfigReloaded,
    /// A menu item (bar or context menu) was chosen (`menu_glue`).
    Menu(MenuPick),
    /// The Edit menu's `copy:` / `paste:` / `selectAll:` reached a window's responder.
    MenuEdit(WindowId, Edit),
    /// A quit Apple Event (Dock menu Quit, logout, `AppleScript`) found a program running: ask
    /// once for every window, then quit (`apple_events::QuitReply::Ask`).
    QuitRequested(close::QuitKind),
    /// The global hotkey was pressed (`id`: the registered key) or the menu / shortcut action
    /// asked for the hotkey window (`id: None`); `at` is the press time (`hotkey.rs`).
    Hotkey { id: Option<u32>, at: Instant },
    /// A bell found the audio device unusable: ring the system beep instead (`sound.rs`).
    BellFallback,
    /// The Games pill of window `0` was pressed: open the Games window or bring it forward
    /// (docs/specs/maze-game.md).
    OpenGames(WindowId),
    /// A tab drag released outside its window (B-009): `point` is the screen point in physical
    /// px. The app moves the tab into the window under the point, if there is one.
    TabDragReleased {
        window: WindowId,
        tab: crate::layout::tab::TabId,
        point: (f64, f64),
    },
    /// The inline tab editor ended (B-008): Enter commits `text`; Escape and focus loss cancel.
    TabRenameEnd {
        window: WindowId,
        generation: u64,
        commit: bool,
        text: String,
    },
    /// A Settings write finished on the writer thread: the window applies it here (the reload
    /// hand-off, the preview end of a drag, the banner) (P-3).
    SettingsWrote(Box<crate::settings::writer::Completed>),
    /// The Settings window wrote this config key (after its `ConfigReloaded`): the run-time
    /// override of a lamp or theme key goes in every window (FR-SET-4).
    SettingsKeyWritten(String),
    /// The Settings shortcut recorder started (`true`) or stopped (`false`) recording: the
    /// global hotkey is released while it records (FR-SET-2).
    SettingsRecording(bool),
    /// The session server link (`mux_link`, WP-SS5a): a connect attempt ended or a push came.
    Mux(crate::mux_link::MuxSignal),
    /// A Settings drag moved `key` to `value`: the windows show it, the file is not written
    /// during the drag (FR-SET-4 live preview).
    SettingsPreview { key: String, value: Val },
    /// Hosts and gateways: a click in a window, the menu, the file or the helper.
    Host(Option<WindowId>, crate::hosts::HostEvent),
    /// The Settings drag ended: `Some(reason)` when its write was refused or failed (the file
    /// value is shown again and the reason is banner text), `None` otherwise.
    SettingsPreviewEnd(Option<String>),
}

pub(crate) use crate::instance::OpenRequest;

/// The shortest gap between two applications of a Settings preview (one frame at 60 Hz).
const PREVIEW_EVERY: Duration = Duration::from_millis(16);

/// The shortest gap while the preview re-rasterises the glyphs (font size, padding, line height):
/// about 20 to 30 ms a frame, so at most ten a second (P-2).
const PREVIEW_RERASTER_EVERY: Duration = Duration::from_millis(125);

/// Environment variable of the automation hook (a comma separated list of layout actions).
pub(crate) const SETUP_ENV: &str = "INKTERM_SETUP_ACTIONS";

/// The actions of the automation hook: nothing unless `enabled` (debug build and a
/// `--shot-after` run), and only layout actions (tabs, splits, pane focus).
fn setup_actions(enabled: bool, list: Option<&str>) -> Option<Vec<inkterm_config::keys::Action>> {
    use inkterm_config::keys::Action;
    if !enabled {
        return None;
    }
    let actions = list?
        .split(',')
        .filter_map(|n| Action::parse(n.trim()))
        .filter(|a| {
            matches!(
                a,
                Action::NewTab
                    | Action::SplitRight
                    | Action::SplitDown
                    | Action::FocusPaneLeft
                    | Action::FocusPaneRight
                    | Action::FocusPaneUp
                    | Action::FocusPaneDown
                    | Action::NextPane
                    | Action::PreviousPane
            )
        })
        .collect();
    Some(actions)
}

/// The wakeup callback of pane `id` for `Terminal::spawn`: posts [`UserEvent::Wakeup`] with
/// the pane's id through `send` (the event-loop proxy). The pane thread calls it, coalesced
/// per pane (refactor step 3).
pub(crate) fn pane_waker(
    send: impl Fn(UserEvent) + Send + Sync + 'static,
    id: PaneId,
) -> impl Fn() + Send + Sync + 'static {
    move || send(UserEvent::Wakeup(id))
}

/// The window a pane wakeup is for: the one that holds the pane. `wins` gives every window
/// with whether it holds the pane; pane ids are process wide (`layout::model::alloc_id`), so
/// at most one does. `None`: no window holds it (the pane closed while the event was queued).
fn wake_owner<K>(wins: impl IntoIterator<Item = (K, bool)>) -> Option<K> {
    wins.into_iter()
        .find_map(|(window, holds)| holds.then_some(window))
}

/// Which panes of its window a window event marks `snapshot_due` (refactor step 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marks {
    /// None (`RedrawRequested`).
    Nothing,
    /// The focused pane only: a key or an input-method event reaches no other pane.
    Focused,
    /// Every pane of the window: focus, resize, scroll and pointer events may change what any
    /// pane shows.
    Every,
}

/// The [`Marks`] of `event`.
fn snapshot_marks(event: &WindowEvent) -> Marks {
    match event {
        WindowEvent::RedrawRequested => Marks::Nothing,
        WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_) => Marks::Focused,
        _ => Marks::Every,
    }
}

/// Marks `snapshot_due` on the panes of `w` that `marks` names; with `e2e-hooks` it also
/// counts each mark for the key probe (`win/key_e2e.rs`).
fn mark_snapshots(w: &mut Win, marks: Marks) {
    match marks {
        Marks::Nothing => {}
        // The active pane is the focused one (`win/panes.rs` header); an action that shows
        // another pane marks it itself (refactor step 3).
        Marks::Focused => {
            w.panes.active_mut().pane.snapshot_due = true;
            #[cfg(feature = "e2e-hooks")]
            crate::win::key_e2e::note_mark(w.panes.active_id());
        }
        Marks::Every => {
            for p in w.all_panes_mut() {
                p.snapshot_due = true;
            }
            #[cfg(feature = "e2e-hooks")]
            for id in w.model.all_panes() {
                crate::win::key_e2e::note_mark(id);
            }
        }
    }
}

/// PTY quiet time after which a finished output burst releases free memory.
const BURST_QUIET: Duration = Duration::from_secs(1);
/// Wakeups that make an output run a bulk burst (a typed key is one or two).
const BURST_WAKEUPS: u32 = 64;

/// Tracks bulk PTY output so the allocator's free pages are returned once it ends (D132 note).
#[derive(Debug, Default)]
struct Burst {
    wakeups: u32,
    last: Option<Instant>,
}

impl Burst {
    fn wakeup(&mut self, now: Instant) {
        if self.last.is_some_and(|t| now >= t + BURST_QUIET) {
            // The previous run was quiet in between and (if bulk) is handled by `due`.
            self.wakeups = 0;
        }
        self.wakeups = self.wakeups.saturating_add(1);
        self.last = Some(now);
    }

    /// When the relief is due (only while a bulk burst is pending).
    fn deadline(&self) -> Option<Instant> {
        self.last
            .filter(|_| self.wakeups >= BURST_WAKEUPS)
            .map(|t| t + BURST_QUIET)
    }

    /// `true` once, when the burst has been quiet long enough; resets the tracker. A small
    /// burst is forgotten without a call.
    fn due(&mut self, now: Instant) -> bool {
        let Some(last) = self.last else { return false };
        if now < last + BURST_QUIET {
            return false;
        }
        let bulk = self.wakeups >= BURST_WAKEUPS;
        *self = Self::default();
        bulk
    }
}

/// What opening the Settings window does before it shows (FR-SET-1): the hotkey panel sits at
/// the status window level, above a normal window, so a panel that is shown and key goes first;
/// then the app is activated (the panel is non-activating, Inkterm may not be the active app)
/// and the Settings window is made key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SettingsOpen {
    /// Hide the hotkey panel first.
    hide_panel: bool,
}

fn settings_open(panel_visible: bool, panel_is_key: bool) -> SettingsOpen {
    SettingsOpen {
        hide_panel: panel_visible && panel_is_key,
    }
}

/// What a menu action does while the Settings window is key (FR-SET-1): Close and Close Window
/// send `performClose:` to it, the pane steppers change its section; nothing reaches a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsMenu {
    Close,
    Step(isize),
}

fn settings_menu_action(action: inkterm_config::keys::Action) -> Option<SettingsMenu> {
    use inkterm_config::keys::Action as A;
    match action {
        A::ClosePane | A::CloseWindow => Some(SettingsMenu::Close),
        A::NextPane => Some(SettingsMenu::Step(1)),
        A::PreviousPane => Some(SettingsMenu::Step(-1)),
        _ => None,
    }
}

/// The winit application.
pub struct App {
    opts: Options,
    proxy: EventLoopProxy<UserEvent>,
    /// The open windows.
    wins: HashMap<WindowId, Win>,
    started: Instant,
    /// Accessibility display options observer (kept alive while the app runs).
    a11y_observer: Option<a11y::Observer>,
    /// Open requests from the IPC socket and Apple Events (armed on `resumed`).
    intake: Option<Intake>,
    /// The window that was key last (Reopen brings it forward).
    front: Option<WindowId>,
    /// The last left-button press in a window: the tab drag threshold starts here (B-009).
    press: Option<(WindowId, (f64, f64))>,
    /// The configuration file: profiles, live reload (`config_bridge`).
    config: Option<ConfigState>,
    /// The installed menu bar (`menu_glue`).
    menu: Option<MenuBar>,
    /// The Edit-menu responder of each window (kept alive while the window is open).
    responders: HashMap<WindowId, responder::Installed>,
    /// Layout actions of the automation hook, run once on the first window.
    setup_actions: Option<Vec<inkterm_config::keys::Action>>,
    /// The session file writer (FR-WIN-2).
    saver: Saver,
    /// The PTYs of every window, probed by the quit Apple Event (`close::Ptys`).
    ptys: std::sync::Arc<close::Ptys>,
    /// One audio engine for every window, created only when a sound can be wanted (FR-SND).
    sounds: std::rc::Rc<crate::sound::Sounds>,
    /// Hosts and gateways, shared with the windows (`docs/specs/hosts.md`).
    pub(crate) hosts: std::rc::Rc<crate::hosts::Hub>,
    /// Watches `hosts.toml`.
    pub(crate) hosts_watch: Option<inkterm_config::ConfigWatcher>,
    /// What to say about `hosts.toml` once a window is there, and whether it is an error.
    hosts_banner: Option<(String, bool)>,
    /// The open form of a host or a gateway.
    host_form: Option<host_form::OpenForm>,
    /// The window with the question of a server.
    host_ask: Option<host_ask::OpenAsk>,
    /// The global hotkey of the hotkey window (FR-HK-2).
    hotkeys: hotkey::Registry,
    /// The Secure Input note of the hotkey was shown.
    secure_noted: bool,
    /// A refused registration of the global hotkey, shown as a banner once windows exist.
    hotkey_error: Option<String>,
    /// The hotkey window (a `Win` with `hotkey` set), created ahead when the hotkey is on.
    hotkey_win: Option<WindowId>,
    /// Signature of the windows the Dock menu last got (`dock::signature`).
    dock_sig: std::cell::Cell<Option<u64>>,
    /// Automation hook of the hotkey window (debug builds, `INKTERM_HOTKEY_SELFTEST`).
    hotkey_selftest: Option<selftest::SelfTest>,
    /// The Settings window: created on the first Cmd+, and kept (FR-SET-1).
    settings: Option<crate::settings::SettingsWindow>,
    /// The Games window, while it is open (docs/specs/maze-game.md).
    games: Option<crate::games_win::GamesWin>,
    /// The guide window, built the first time it opens.
    guide: Option<crate::guide::GuideWindow>,
    /// Sparkle's updater; `None` in a build without the framework and in automation runs.
    updater: Option<crate::update::Updater>,
    /// A preview of a Settings drag waits for the next frame (`apply_preview`).
    preview_pending: bool,
    /// When the windows last applied a preview.
    preview_last: Option<Instant>,
    /// The P-5 perf gate burst (`INKTERM_PERF_SETTINGS_BURST`, `e2e-hooks` only).
    #[cfg(feature = "e2e-hooks")]
    perf_burst: Option<crate::settings::burst::Burst>,
    /// The wake probe (`INKTERM_WAKE_E2E`, `e2e-hooks` only; `win/wake_e2e.rs`).
    #[cfg(feature = "e2e-hooks")]
    wake_probe: Option<crate::win::wake_e2e::Probe>,
    /// The key-mark probe (`INKTERM_KEY_E2E`, `e2e-hooks` only; `win/key_e2e.rs`).
    #[cfg(feature = "e2e-hooks")]
    key_probe: Option<crate::win::key_e2e::Probe>,
    /// The real-window probe (`INKTERM_WINDOW_E2E`, `e2e-hooks` only; `win/window_e2e.rs`).
    #[cfg(feature = "e2e-hooks")]
    window_probe: Option<crate::win::window_e2e::Probe>,
    /// Slide timings collected for the self-test summary.
    slide_log: Vec<hotkey_panel::SlideStats>,
    /// A bulk output burst is running or just ended: when the PTYs have been quiet for
    /// [`BURST_QUIET`] after at least [`BURST_WAKEUPS`] wakeups, free memory is released once.
    burst: Burst,
    /// T-SOAK driver (D112, feature `soak`; active when `INKTERM_SOAK_SECS` is set).
    #[cfg(feature = "soak")]
    soak: Option<crate::soak::Soak>,
    /// The session server link (`None`: in-app panes for this run, D-SS-6).
    mux: Option<crate::mux_link::Link>,
    /// A link notice that came before the first window (D-SS-57).
    mux_notice: Option<&'static str>,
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
        let setup_actions = setup_actions(
            cfg!(debug_assertions) && opts.shot.is_some(),
            std::env::var(SETUP_ENV).ok().as_deref(),
        );
        let saver = Saver::new(
            crate::layout::session::default_path(),
            session_enabled(&opts),
        );
        let sounds = std::rc::Rc::new(crate::sound::Sounds::new({
            let proxy = proxy.clone();
            std::sync::Arc::new(move || {
                let _ = proxy.send_event(UserEvent::BellFallback);
            })
        }));
        sounds.configure(crate::sound::SoundConfig::of(&opts));
        Self {
            opts,
            proxy,
            sounds,
            wins: HashMap::new(),
            started,
            burst: Burst::default(),
            a11y_observer: None,
            intake: None,
            front: None,
            press: None,
            config: None,
            menu: None,
            responders: HashMap::new(),
            setup_actions,
            saver,
            ptys: std::sync::Arc::default(),
            hosts: std::rc::Rc::default(),
            hosts_watch: None,
            hosts_banner: None,
            host_form: None,
            host_ask: None,
            hotkeys: hotkey::Registry::new(),
            hotkey_error: None,
            secure_noted: false,
            hotkey_win: None,
            dock_sig: std::cell::Cell::new(None),
            hotkey_selftest: selftest::SelfTest::from_env(started),
            settings: None,
            games: None,
            guide: None,
            updater: None,
            preview_pending: false,
            preview_last: None,
            #[cfg(feature = "e2e-hooks")]
            #[cfg(feature = "e2e-hooks")]
            perf_burst: crate::settings::burst::Burst::from_env(Instant::now()),
            #[cfg(feature = "e2e-hooks")]
            wake_probe: crate::win::wake_e2e::Probe::from_env(Instant::now()),
            #[cfg(feature = "e2e-hooks")]
            key_probe: crate::win::key_e2e::Probe::from_env(Instant::now()),
            #[cfg(feature = "e2e-hooks")]
            window_probe: crate::win::window_e2e::Probe::from_env(Instant::now()),
            slide_log: Vec::new(),
            #[cfg(feature = "soak")]
            soak: crate::soak::Soak::from_env(),
            exit_code: 0,
            mux: None,
            mux_notice: None,
            error: None,
        }
    }

    /// Sets the configuration whose reloads the event loop applies (`UserEvent::ConfigReloaded`)
    /// and whose profiles new windows use.
    pub(crate) fn set_config(&mut self, config: ConfigState) {
        self.config = Some(config);
    }

    /// The PTY list the quit Apple Event handler probes.
    pub(crate) fn ptys(&self) -> std::sync::Arc<close::Ptys> {
        self.ptys.clone()
    }

    /// Refreshes the PTY list for the quit Apple Event: descriptors and shell pids only.
    fn refresh_ptys(&self) {
        let list = self.wins.values().flat_map(Win::pty_list).collect();
        let remote = self.wins.values().flat_map(Win::remote_keys).collect();
        self.ptys.set(self.opts.confirm_close_running, list, remote);
    }

    /// A mouse button of window `id`. A tab drag released outside the window's frame, after 4 pt
    /// of movement from its press, is sent to the app as `TabDragReleased` (B-009); the window's
    /// own handling runs first.
    fn mouse_input(
        &mut self,
        id: WindowId,
        state: ElementState,
        button: winit::event::MouseButton,
    ) {
        let Some(r) = self.wins.get_mut(&id) else {
            return;
        };
        // A tab drag ends here; a release outside the window's frame moves the tab.
        let dragged = match (state, r.tab_drag) {
            (ElementState::Released, Some(i)) => r.model.tab_at(i).map(|t| t.id),
            _ => None,
        };
        let (x, y) = (r.ptr.x, r.ptr.y);
        r.mouse_button(state, button);
        let size = r.window.inner_size();
        let outside =
            x < 0.0 || y < 0.0 || x >= f64::from(size.width) || y >= f64::from(size.height);
        let origin = r.window.inner_position().ok();
        let scale = r.window.scale_factor();
        let (x2, y2) = (r.ptr.x, r.ptr.y);
        let tab_drag_active = r.tab_drag.is_none();
        let press = match state {
            ElementState::Pressed => {
                self.press = Some((id, (x, y)));
                None
            }
            ElementState::Released => self.press.take().filter(|(w, _)| *w == id).map(|(_, p)| p),
        };
        if let Some(tab) = dragged
            && tab_drag_active
            && outside
            && let Some(origin) = origin
            && press.is_some_and(|p| crate::win::tabbar::tab_drag_started(p, (x2, y2), scale))
        {
            let point = (f64::from(origin.x) + x2, f64::from(origin.y) + y2);
            let _ = self.proxy.send_event(UserEvent::TabDragReleased {
                window: id,
                tab,
                point,
            });
        }
    }

    /// Moves a tab released outside window `from` (B-009, D-SB-z). A point over another usable
    /// window moves the tab into it, at the tab-bar slot under the point (else the end). A point
    /// over no usable window tears the tab off into a new window placed at the point. The point
    /// arrives in the source window's physical px and is compared as screen points (D-BF2-13);
    /// targets are the windows other than the source, in id order; the key window wins.
    fn tab_dropped(
        &mut self,
        el: &ActiveEventLoop,
        from: WindowId,
        tab: crate::layout::tab::TabId,
        point: (f64, f64),
    ) {
        // The drop point arrives in the source window's physical px: taken to screen points once,
        // so it compares with every frame in points whatever the windows' scales (D-BF2-13).
        let source_scale = self
            .wins
            .get(&from)
            .map_or(1.0, |w| w.window.scale_factor());
        let point_pt = screen_points(point, source_scale);
        let mut ids: Vec<WindowId> = self
            .wins
            .iter()
            .filter(|(id, w)| **id != from && !w.is_hotkey())
            .map(|(id, _)| *id)
            .collect();
        ids.sort();
        let frames: Vec<DropFrame> = ids
            .iter()
            .map(|id| {
                let w = &self.wins[id];
                let at = w.window.inner_position().ok();
                let size = w.window.inner_size();
                let scale = w.window.scale_factor();
                let (px, py) = screen_points(
                    at.map_or((0.0, 0.0), |p| (f64::from(p.x), f64::from(p.y))),
                    scale,
                );
                let (pw, ph) =
                    screen_points((f64::from(size.width), f64::from(size.height)), scale);
                DropFrame {
                    // The frame in screen points, at the window's own scale (D-BF2-13).
                    rect: (px, py, pw, ph),
                    scale,
                    usable: at.is_some() && !w.occluded && w.window.is_minimized() != Some(true),
                    key: w.focused,
                }
            })
            .collect();
        let target = pick_drop_target(&frames, point_pt);
        let Some(mut src) = self.wins.remove(&from) else {
            return;
        };
        let mut moved = false;
        let mut torn = None;
        match target {
            DropTarget::Window(i) => {
                let to = ids[i];
                let frame = frames[i];
                if let Some(dst) = self.wins.get_mut(&to) {
                    let (lx, ly) = local_point(point_pt, (frame.rect.0, frame.rect.1), frame.scale);
                    let index = match dst.model.tab_hit(lx, ly) {
                        Some(TabHit::Select(i) | TabHit::Close(i)) => i,
                        None => dst.model.tab_count(),
                    };
                    moved = src.move_tab(tab, dst, index).is_ok();
                }
            }
            DropTarget::NewWindow => torn = src.take_tab(tab).ok(),
        }
        // The source window closes when the move took its only tab (no confirmation).
        if let Some(taken) = torn {
            let position = PhysicalPosition::new(point.0.round() as i32, point.1.round() as i32);
            match self.open_adopted(el, taken, position) {
                Ok(()) => moved = true,
                // The new window could not open: the tab, with its PTYs, goes back.
                Err((e, back)) => {
                    tracing::error!("tab tear-off: cannot open a window: {e}");
                    restore_after_failed_open(&mut src, back);
                }
            }
        }
        let emptied = src.model.tab_count() == 0;
        self.wins.insert(from, src);
        if emptied {
            self.remove_win(from);
        }
        if moved {
            self.refresh_ptys();
            self.sync_menu(false);
        }
    }

    /// A sidebar context-menu item for window `id`. "Move to New Window" needs the whole app
    /// (it opens a window), every other verb is the window's own ([`Win::sidebar_menu_run`]).
    fn sidebar_menu_pick(
        &mut self,
        el: &ActiveEventLoop,
        id: WindowId,
        cmd: inkterm_core::sidebar::menu::Cmd,
    ) {
        match (cmd.verb, cmd.target) {
            (
                inkterm_core::sidebar::menu::Verb::MoveToNewWindow,
                Some(inkterm_workspace::RowTarget::Space(space)),
            ) => {
                self.space_to_new_window(el, id, space);
            }
            (inkterm_core::sidebar::menu::Verb::MoveToNewWindow, _) => {}
            _ => {
                if let Some(w) = self.wins.get_mut(&id) {
                    w.sidebar_menu_run(cmd);
                }
            }
        }
    }

    /// Moves every tab of workspace `space` of window `from` into one new window (FR-SB-8):
    /// the first tab tears off as in [`Self::tab_dropped`], the others follow it, so the new
    /// window holds one workspace. Refused when `space` is the window's only workspace (the
    /// source would be left empty); a tab that is refused stays where it is.
    fn space_to_new_window(
        &mut self,
        el: &ActiveEventLoop,
        from: WindowId,
        space: inkterm_workspace::SpaceId,
    ) {
        let Some(mut src) = self.wins.remove(&from) else {
            return;
        };
        let tabs: Vec<crate::layout::tab::TabId> = src
            .model
            .sidebar
            .workspaces()
            .space(space)
            .map(|s| {
                s.tabs()
                    .iter()
                    .map(|t| crate::layout::tab::TabId(t.id().get()))
                    .collect()
            })
            .unwrap_or_default();
        let others = src.model.sidebar.workspaces().len() > 1;
        let mut opened = None;
        if others && let Some((first, rest)) = tabs.split_first() {
            let at = src.window.inner_position().unwrap_or_default();
            let position = PhysicalPosition::new(at.x + 48, at.y + 48);
            if let Ok(taken) = src.take_tab(*first) {
                match self.open_adopted(el, taken, position) {
                    Ok(()) => opened = self.front,
                    Err((e, back)) => {
                        tracing::error!("workspace move: cannot open a window: {e}");
                        restore_after_failed_open(&mut src, back);
                    }
                }
            }
            if let Some(dst) = opened.and_then(|id| self.wins.get_mut(&id)) {
                for tab in rest {
                    let end = dst.model.tab_count();
                    if src.move_tab(*tab, dst, end).is_err() {
                        tracing::warn!("workspace move: a tab stayed in its window");
                        src.show_notice(
                            src.panes.active_id(),
                            " some tabs could not move and stayed ",
                        );
                    }
                }
            }
        }
        self.wins.insert(from, src);
        if opened.is_some() {
            self.refresh_ptys();
            self.sync_menu(false);
        }
    }

    /// Opens a window that starts with `taken`, a tab moved out of another window, with its
    /// frame at `position` (B-009 tear-off). No shell is spawned: the panes keep their processes.
    fn open_adopted(
        &mut self,
        el: &ActiveEventLoop,
        taken: Taken,
        position: PhysicalPosition<i32>,
    ) -> Result<(), (String, Option<Box<Taken>>)> {
        self.mux_settle();
        let mut adopt = Some(Adopted { position, taken });
        let mut r = match Win::new_with(
            el,
            &self.opts,
            &self.proxy,
            self.started,
            None,
            None,
            &mut adopt,
        ) {
            Ok(r) => r,
            // The tab was not used yet: it goes back to the caller with its PTYs.
            Err(e) => return Err((e, adopt.take().map(|a| Box::new(a.taken)))),
        };
        if let Some(state) = self.config.as_ref() {
            r.sidebar_init(state.sidebar_settings());
        }
        r.sounds = std::rc::Rc::clone(&self.sounds);
        r.hosts = std::rc::Rc::clone(&self.hosts);
        r.sync_palette();
        r.window.request_redraw();
        if !self.opts.bench_hidden {
            r.window.focus_window();
        }
        let id = r.window.id();
        self.front = Some(id);
        if self.menu.is_some()
            && let Some(installed) = responder::install(&r.window, self.proxy.clone())
        {
            self.responders.insert(id, installed);
        }
        self.wins.insert(id, r);
        self.sync_menu(false);
        self.flush_mux_notice();
        Ok(())
    }

    /// Sets the installed menu bar whose events, check marks and shortcuts the app drives.
    pub(crate) fn set_menu(&mut self, menu: MenuBar) {
        self.menu = Some(menu);
    }

    /// The profile names of the configuration in force.
    fn profile_names(&self) -> Vec<String> {
        self.config
            .as_ref()
            .and_then(|c| c.profile_names().lock().ok().map(|n| n.clone()))
            .unwrap_or_default()
    }

    /// Sets the intake of open requests; its queue is drained when the event loop resumes.
    pub fn set_intake(&mut self, intake: Intake) {
        self.intake = Some(intake);
    }

    /// Opens one more window with `opts`, starting in `cwd`.
    fn add_win(
        &mut self,
        el: &ActiveEventLoop,
        opts: &Options,
        cwd: Option<&Path>,
        profile: Option<String>,
    ) -> Result<(), String> {
        self.add_win_with(el, opts, cwd, profile, None)
    }

    /// As [`Self::add_win`]; `restored` replaces the start-up pane by a saved layout and
    /// puts the window at its saved frame (FR-WIN-2).
    fn add_win_with(
        &mut self,
        el: &ActiveEventLoop,
        opts: &Options,
        cwd: Option<&Path>,
        profile: Option<String>,
        restored: Option<RestoredWindow>,
    ) -> Result<(), String> {
        self.mux_settle();
        let raw = cwd.or(opts.cwd.as_deref());
        let cwd = crate::instance::resolve_cwd(raw);
        if restored.is_some() {
            // The restored layout replaces the start-up pane at once: it starts nothing.
            crate::mux_link::plan_placeholder();
        }
        let r = Win::new(el, opts, &self.proxy, self.started, cwd.as_deref());
        crate::mux_link::clear_plan();
        let mut r = r?;
        r.set_profile(profile);
        if let Some(state) = self.config.as_ref() {
            r.sidebar_init(state.sidebar_settings());
        }
        r.sounds = std::rc::Rc::clone(&self.sounds);
        r.hosts = std::rc::Rc::clone(&self.hosts);
        if let Some((window, panes, sidebar)) = restored {
            session_glue::apply_frame(el, &r.window, window.frame, window.fullscreen);
            r.restore_layout(window, &panes)?;
            // The spaces, names and shown tab of the session (FR-SB-3), not the one tab list.
            if !r.model.install_restored_sidebar(sidebar) {
                tracing::warn!("session: spaces do not match the tabs; one space kept");
            }
            // The installed sidebar starts not key and not visible: send the window's state.
            r.sidebar_sync_window();
            // The marks the server kept for the restored panes (AC-2.3).
            r.import_server_status();
        }
        // Grid notes (B-005) join the configuration notes in the banner.
        let grid_notes = std::mem::take(&mut r.grid_notes);
        if let Some(banner) = self
            .config
            .as_ref()
            .and_then(|c| c.banner_with(&grid_notes))
        {
            // The configuration in force has errors or warnings (a rejected file, or one with
            // clamped values): every new window shows them until a good reload clears them.
            let kind = if self
                .config
                .as_ref()
                .is_some_and(ConfigState::banner_is_error)
            {
                BannerKind::Error
            } else {
                BannerKind::Info
            };
            r.show_banner(
                r.panes.active_id(),
                &banner,
                config_bridge::BANNER_FOR,
                kind,
            );
        }
        // B-018: a working directory that is missing is said on screen for 4 s; the pane starts
        // in the home folder.
        if let Some(notice) = crate::instance::cwd_notice(raw) {
            r.show_notice_for(
                r.panes.active_id(),
                &notice,
                std::time::Duration::from_secs(4),
            );
        }
        r.sync_palette();
        // Automation hook (debug builds, `--shot-after` runs only): layout actions run once on
        // the first window.
        for a in self.setup_actions.take().unwrap_or_default() {
            r.run_shortcut(a);
        }
        #[cfg(feature = "e2e-hooks")]
        r.sidebar_e2e_setup();
        // Demo hook `INKTERM_SNOW_E2E` (`e2e-hooks` builds; nothing without it): the snow
        // weather as the weather button would set it, for the application and the window.
        r.snow_e2e(&mut self.opts.effects.weather);
        r.window.request_redraw();
        if !self.opts.bench_hidden {
            r.window.focus_window();
        }
        self.front = Some(r.window.id());
        let id = r.window.id();
        if self.menu.is_some()
            && let Some(installed) = responder::install(&r.window, self.proxy.clone())
        {
            self.responders.insert(id, installed);
        }
        self.wins.insert(id, r);
        self.sync_menu(false);
        self.flush_mux_notice();
        if self.a11y_observer.is_none() {
            let proxy = self.proxy.clone();
            self.a11y_observer = Some(a11y::observe(move || {
                let _ = proxy.send_event(UserEvent::Accessibility);
            }));
        }
        Ok(())
    }

    /// A Dock click or relaunch (D-APP-REOPEN-1), decided by [`dock::reopen_action`] from the
    /// terminal windows (the hotkey panel never counts). With none, the saved layout comes back
    /// through the path a normal launch uses ([`Self::restore_session`]), else one fresh window.
    fn reopen(&mut self, el: &ActiveEventLoop) {
        let infos: Vec<dock::WinInfo> = self
            .wins
            .values()
            .map(|w| dock::WinInfo {
                hotkey: w.is_hotkey(),
                minimised: w.window.is_minimized() == Some(true),
                hidden: w.hidden,
            })
            .collect();
        match dock::reopen_action(&infos) {
            dock::ReopenAction::Nothing => {
                let front = self
                    .front
                    .and_then(|id| self.wins.get(&id).map(|w| (id, w)))
                    .filter(|(_, w)| {
                        !w.is_hotkey() && !w.hidden && w.window.is_minimized() != Some(true)
                    })
                    .map(|(id, _)| id)
                    .or_else(|| {
                        self.wins
                            .iter()
                            .find(|(_, w)| {
                                !w.is_hotkey() && !w.hidden && w.window.is_minimized() != Some(true)
                            })
                            .map(|(id, _)| *id)
                    });
                if let Some(id) = front {
                    self.show_window(id);
                }
            }
            dock::ReopenAction::ShowMinimised => {
                let id = self
                    .front
                    .filter(|id| {
                        self.wins.get(id).is_some_and(|w| {
                            !w.is_hotkey() && w.window.is_minimized() == Some(true)
                        })
                    })
                    .or_else(|| {
                        self.wins
                            .iter()
                            .find(|(_, w)| !w.is_hotkey())
                            .map(|(id, _)| *id)
                    });
                if let Some(id) = id {
                    self.show_window(id);
                }
            }
            dock::ReopenAction::ShowHidden => self.show_all_hidden(),
            dock::ReopenAction::OpenWindow => {
                if self.restore_session(el) {
                    return;
                }
                let mut opts = self.opts.clone();
                opts.command = None;
                if let Err(e) = self.add_win(el, &opts, None, None) {
                    tracing::error!("reopen: {e}");
                }
            }
        }
    }

    /// `INKTERM_REOPEN_E2E=1` (`e2e-hooks` only, D-APP-REOPEN-1): closes every window the way
    /// the red X of a normal run does (the window goes, the app stays; an automation run would
    /// otherwise end) and sends the Dock's reopen request through the proxy, as the Apple Event
    /// handler does.
    #[cfg(feature = "e2e-hooks")]
    fn reopen_e2e_start(&mut self) {
        if std::env::var_os("INKTERM_REOPEN_E2E").is_none() {
            return;
        }
        let ids: Vec<WindowId> = self.wins.keys().copied().collect();
        for id in ids {
            self.remove_win(id);
        }
        eprintln!("reopen e2e: closed windows={}", self.wins.len());
        let _ = self.proxy.send_event(UserEvent::Open(OpenRequest::Reopen));
    }

    /// The result line of the reopen scenario, after the request ran.
    #[cfg(feature = "e2e-hooks")]
    fn reopen_e2e_report(&self, request: &OpenRequest) {
        if matches!(request, OpenRequest::Reopen)
            && std::env::var_os("INKTERM_REOPEN_E2E").is_some()
        {
            let regular = self.regular_wins();
            eprintln!("reopen e2e: reopened windows={regular}");
        }
    }

    /// Brings terminal window `id` forward (a Dock menu pick or a reopen): a minimised window
    /// is deminiaturised first. Unknown ids (the window closed meanwhile) and the hotkey window
    /// are ignored.
    fn show_window(&mut self, id: WindowId) {
        let Some(w) = self.wins.get_mut(&id).filter(|w| !w.is_hotkey()) else {
            return;
        };
        if w.hidden {
            // A hidden window comes back on its frame, with its tabs and contents (AC-9.2).
            w.hidden = false;
            // An automation run keeps its windows off screen.
            if !self.opts.bench_hidden {
                w.window.set_visible(true);
            }
            w.window.request_redraw();
            tracing::info!("session server: a hidden window is shown");
        }
        let w = &self.wins[&id];
        if w.window.is_minimized() == Some(true) {
            w.window.set_minimized(false);
        }
        if !self.opts.bench_hidden {
            // Another app may be in front (a Dock menu pick): come forward first, then key.
            inkterm_macos::macos::activate_app();
            w.window.focus_window();
        }
        self.front = Some(id);
        self.sync_menu(false);
    }

    /// Go to Waiting Session (Cmd+J, FR-SP-4): the session of any window that waits for the
    /// user the longest, then one that failed, then one that is done; from such a session, the
    /// next one. The hotkey window has no sidebar and is left out.
    fn go_to_waiting(&mut self) {
        let from = self.target_win();
        let here = from.and_then(|id| Some((self.wins.get(&id)?.focused_pane_ref(), id)));
        let mut list: Vec<_> = self
            .wins
            .iter()
            .filter(|(_, w)| !w.is_hotkey())
            .flat_map(|(id, w)| w.model.sidebar.attention().into_iter().map(|a| (a, *id)))
            .collect();
        let Some((pane, id)) = inkterm_workspace::Attention::next(&mut list, here) else {
            if let Some(w) = from.and_then(|id| self.wins.get_mut(&id)) {
                w.show_notice(
                    w.panes.active_id(),
                    " No other session is waiting for you. ",
                );
            }
            return;
        };
        if from != Some(id) || !self.wins.get(&id).is_some_and(|w| w.focused) {
            self.show_window(id);
        }
        if let Some(w) = self.wins.get_mut(&id) {
            w.select_sidebar_row(inkterm_workspace::RowTarget::Pane(pane));
        }
    }

    /// The red X of window `id`: in session mode the window hides, no dialog (D-SS-41);
    /// otherwise it asks for its running programs, then closes.
    fn close_requested(&mut self, el: &ActiveEventLoop, id: WindowId) {
        let Some(w) = self.wins.get(&id) else {
            return;
        };
        if crate::mux_link::connected() && !w.is_hotkey() {
            self.hide_win(id);
        } else if w.confirm_close_window() {
            self.close_win(el, id);
        }
    }

    /// Hides window `id` (its red X or Close Window in session mode, D-SS-41): its panes keep
    /// running in the server, it is listed under "Hidden Windows" and saved with `hidden`.
    fn hide_win(&mut self, id: WindowId) {
        let Some(w) = self.wins.get_mut(&id) else {
            return;
        };
        w.hide_requested = false;
        if w.hidden || w.is_hotkey() {
            return;
        }
        w.hidden = true;
        w.window.set_visible(false);
        tracing::info!("session server: a window is hidden");
        if self.front == Some(id) {
            self.front = None;
        }
        self.sync_menu(false);
    }

    /// Shows every hidden window (Show All Windows, a Dock click with none shown).
    fn show_all_hidden(&mut self) {
        let ids: Vec<WindowId> = self
            .wins
            .iter()
            .filter(|(_, w)| w.hidden)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.show_window(id);
        }
    }

    /// Handles an open request (IPC socket, Apple Event). A request never runs anything but
    /// the shell (or the explicit `-e` command of a socket request), whatever path it names.
    /// A tab request opens a tab in the front window (a window when none is open). A profile
    /// of the request applies through the configuration.
    pub(crate) fn open(&mut self, el: &ActiveEventLoop, request: &OpenRequest) {
        // D121: a command named over the socket runs only after the user said yes.
        if !crate::instance::command_allowed(request, &inkterm_macos::macos::confirm_ipc_command) {
            return;
        }
        match request {
            OpenRequest::Reopen => {
                self.reopen(el);
                return;
            }
            OpenRequest::ShowWindow(id) => {
                self.show_window(WindowId::from(*id));
                return;
            }
            OpenRequest::ShowAllWindows => {
                self.show_all_hidden();
                return;
            }
            OpenRequest::QuitEndSessions => {
                self.quit_all(el, close::QuitKind::EndSessions);
                return;
            }
            _ => {}
        }
        let Some(params) = request.spawn_params() else {
            return;
        };
        // "New Tab at Folder": a tab of the front window (a window when none is open).
        if matches!(request, OpenRequest::Tab { .. })
            && params.profile.is_none()
            && params.command.is_none()
            && let Some(id) = self
                .front
                .filter(|id| self.wins.contains_key(id))
                .or_else(|| self.focused_win())
                .or_else(|| self.wins.keys().next().copied())
            && let Some(w) = self.wins.get_mut(&id)
        {
            let cwd =
                crate::instance::resolve_cwd(params.cwd.as_deref().or(self.opts.cwd.as_deref()));
            w.new_tab_at(cwd);
            if !self.opts.bench_hidden {
                w.window.focus_window();
            }
            self.front = Some(id);
            return;
        }
        // A profile of the request: its settings, its command unless the request names one.
        let mut opts = self.opts.clone();
        let mut profile = None;
        if let Some(name) = params.profile.as_deref() {
            match self
                .config
                .as_ref()
                .map(|c| c.options_for(Some(name), false))
            {
                Some(Ok(o)) => {
                    opts = o;
                    profile = Some(name.to_owned());
                }
                Some(Err(e)) => tracing::warn!("open request: {e}; using the default profile"),
                None => tracing::warn!("open request: profile {name:?} without a configuration"),
            }
        }
        if params.command.is_some() || profile.is_none() {
            opts.command = params.command;
        }
        if let Err(e) = self.add_win(el, &opts, params.cwd.as_deref(), profile) {
            tracing::error!("open request: {e}");
        }
    }

    /// Applies the reloads the watcher queued: a changed configuration moves every window to
    /// its new options; a rejected one keeps the last good configuration. The banner (located
    /// diagnostics, or "config reloaded") shows on every window's notice row.
    fn config_reloaded(&mut self, el: &ActiveEventLoop) {
        let Some(state) = self.config.as_mut() else {
            return;
        };
        let Some(reloaded) = state.poll() else {
            return;
        };
        // What each window adds to the banner: notes of its own (font family, a profile that
        // is gone), so the reload message is not overwritten by a second notice.
        let mut extra: Vec<(WindowId, Vec<String>)> = Vec::new();
        if reloaded.changed {
            let shot = self.opts.shot.take();
            match state.options_for(None, true) {
                Ok(opts) => self.opts = opts,
                Err(e) => tracing::warn!("config: {e}; keeping the previous settings"),
            }
            self.opts.shot = shot;
            // One engine for all windows: sound and bell settings follow the file.
            self.sounds
                .configure(crate::sound::SoundConfig::of(&self.opts));
            let sidebar_cfg = state.sidebar_settings();
            for (id, win) in &mut self.wins {
                // `[sidebar]` live (FR-SB-13): a changed mode or width clears the overrides.
                win.sidebar_set_config(sidebar_cfg);
                let inherit = win.profile.is_none();
                let notes = match state.options_for(win.profile.as_deref(), inherit) {
                    Ok(mut o) => {
                        // The command and directory only matter when a pane starts.
                        o.command.clone_from(&win.opts_layout.command);
                        o.cwd.clone_from(&win.opts_layout.cwd);
                        win.apply_options(&o)
                            .into_iter()
                            .map(str::to_owned)
                            .collect()
                    }
                    Err(e) => {
                        tracing::warn!("config: {e}; keeping the window's settings");
                        vec![format!(
                            "profile {:?} is no longer defined, window settings kept",
                            win.profile.as_deref().unwrap_or_default()
                        )]
                    }
                };
                extra.push((*id, notes));
            }
        }
        tracing::info!(banner = %reloaded.banner.trim(), rejected = reloaded.rejected, "config reload");
        for (id, win) in &mut self.wins {
            let notes = extra
                .iter()
                .find(|(i, _)| i == id)
                .map_or(&[][..], |(_, n)| n.as_slice());
            let banner = config_bridge::with_notes(&reloaded.banner, notes);
            let kind = if reloaded.error || reloaded.rejected {
                BannerKind::Error
            } else {
                BannerKind::Info
            };
            win.show_banner(
                win.panes.active_id(),
                &banner,
                config_bridge::BANNER_FOR,
                kind,
            );
        }
        // Menu titles, key equivalents, profile submenus and the Edit selectors follow the new
        // effective bindings (FR-MENU-2).
        self.saver.set_enabled(session_enabled(&self.opts));
        if reloaded.changed
            && let Some(menu) = &self.menu
        {
            menu.refresh(&self.opts.keybindings, &self.profile_names());
        }
        // Live reload of `hotkey_window.enabled` / `key` / `height` (FR-HK-1).
        self.apply_hotkey(el);
        self.refresh_settings();
    }

    /// Whether the application stays open with no window (as Terminal.app, iTerm2 and
    /// Ghostty do; SPEC is silent): Dock click or New Window opens one, Cmd+Q quits. Runs
    /// that name a command (`-e`) or are automation end with their last window, which keeps
    /// the exit code of the command.
    fn keeps_running(&self) -> bool {
        #[cfg(feature = "e2e-hooks")]
        if crate::win::window_e2e::session_run() {
            return true;
        }
        self.opts.command.is_none() && !crate::instance::is_automation(&self.opts)
    }

    /// Closes window `id`; the last one ends the application unless [`Self::keeps_running`].
    fn close_win(&mut self, el: &ActiveEventLoop, id: WindowId) {
        // A closed window ends its remote panes; a quit does not (it detaches).
        if let Some(w) = self.wins.get_mut(&id) {
            w.kill_remote_panes();
        }
        if self.hotkey_win == Some(id) {
            // Closing the hotkey window ends its session; the next show starts a new one.
            self.drop_hotkey_win();
            self.apply_hotkey(el);
            return;
        }
        if self.regular_wins() > 1 || self.keeps_running() {
            self.remove_win(id);
        } else {
            self.finish(el);
        }
    }

    /// Quit (Cmd+Q, menu, Dock, the system; FR-SS-9): one dialog for the programs running in
    /// every window (FR-PTY-5), then the application ends. In session mode a plain quit is a
    /// detach with no dialog (D-SS-40); "Quit and End All Sessions" asks, then ends the server
    /// and every pane (D-SS-42); the system's quit asks, then freezes the state (D-SS-64).
    fn quit_all(&mut self, el: &ActiveEventLoop, kind: close::QuitKind) {
        let session = crate::mux_link::connected();
        if close::quit_asks(kind, session) {
            let enabled = self.opts.confirm_close_running;
            let programs = if enabled {
                close::aggregate(self.wins.values().map(Win::running_all))
            } else {
                Vec::new()
            };
            if !close::confirm(Scope::App, &programs, enabled) {
                return;
            }
        }
        if session {
            match kind {
                close::QuitKind::Plain => tracing::info!("session server: quit detaches"),
                close::QuitKind::EndSessions => {
                    // The state is written with the windows of this moment first (D-SS-42).
                    let wins = &mut self.wins;
                    self.saver.flush(|| snapshot(wins));
                    crate::mux_link::end_all_sessions();
                }
                close::QuitKind::System => {
                    let wins = &mut self.wins;
                    self.saver.flush(|| snapshot(wins));
                    crate::mux_link::freeze();
                }
            }
        }
        self.finish(el);
    }

    /// Looks for a session change and writes it when the debounce ran out (FR-WIN-2).
    fn session_tick(&mut self) {
        let now = Instant::now();
        let wins = &mut self.wins;
        self.saver.observe(now, || snapshot(wins));
        self.saver.poll(now, || snapshot(wins));
    }

    /// Drops window `id` and its Edit-menu responder (taken out of the chain first).
    fn remove_win(&mut self, id: WindowId) {
        // The last regular window takes the session with it: a state without windows is never
        // written (`session_glue::should_write`), so what changed since the last write goes to
        // the file now, while the window is still there (bugfix-1 D-BF1-22).
        if self.hotkey_win != Some(id) && self.regular_wins() == 1 && self.wins.contains_key(&id) {
            let wins = &mut self.wins;
            self.saver.flush(|| snapshot(wins));
        }
        self.responders.remove(&id);
        self.wins.remove(&id);
        if self.hotkey_win == Some(id) {
            self.hotkey_win = None;
        }
        if self.front == Some(id) {
            self.front = None;
        }
        self.sync_menu(false);
    }

    /// Refreshes the Dock menu's window list (changed titles, opened or closed windows); a
    /// no-op when nothing changed.
    fn sync_dock(&self) {
        let key = self.target_win();
        let sig = dock::signature(self.wins.iter().filter(|(_, w)| !w.is_hotkey()).map(
            |(id, w)| {
                (
                    u64::from(*id),
                    w.title_rev.get(),
                    Some(*id) == key && !w.hidden,
                    w.hidden,
                )
            },
        ));
        if self.dock_sig.replace(Some(sig)) == Some(sig) {
            return;
        }
        let mut list: Vec<dock::DockWindow> = self
            .wins
            .iter()
            .filter(|(_, w)| !w.is_hotkey())
            .map(|(id, w)| dock::DockWindow {
                id: u64::from(*id),
                title: w.window.title(),
                key: Some(*id) == key && !w.hidden,
                hidden: w.hidden,
            })
            .collect();
        // Oldest first would need a counter; the id order is stable between rebuilds.
        list.sort_by_key(|w| w.id);
        // The Window menu's "Hidden Windows" group: workspace name - title (FR-SS-9).
        let hidden: Vec<(u64, String)> = list
            .iter()
            .filter(|d| d.hidden)
            .map(|d| {
                let w = &self.wins[&WindowId::from(d.id)];
                (d.id, hidden_window_title(&w.workspace_name(), &d.title))
            })
            .collect();
        if let Some(menu) = &self.menu {
            menu.set_hidden_windows(&hidden);
        }
        dock::set_end_sessions_item(crate::mux_link::connected());
        dock::set_windows(list);
    }

    /// The window with the keys, if a terminal window has them.
    fn focused_win(&self) -> Option<WindowId> {
        self.wins.iter().find(|(_, w)| w.focused).map(|(id, _)| *id)
    }

    /// The window the look-driven check marks follow: the focused one, else the one that was
    /// key last.
    fn target_win(&self) -> Option<WindowId> {
        self.wins
            .iter()
            .find(|(_, w)| w.focused)
            .map(|(id, _)| *id)
            .or_else(|| self.front.filter(|id| self.wins.contains_key(id)))
            .or_else(|| {
                // A hidden window is never the menu's target while a shown one exists.
                self.wins
                    .iter()
                    .find(|(_, w)| !w.hidden)
                    .or_else(|| self.wins.iter().next())
                    .map(|(id, _)| *id)
            })
    }

    /// Brings the menu bar in line with the windows: the items for the key window, Copy's
    /// selection state and the check marks of the target window's look. A click flips a check item by itself,
    /// so `force` rewrites them after a menu choice.
    fn sync_menu(&self, force: bool) {
        // The notes next to the Settings rows follow the window the shortcuts act on.
        if let Some(sw) = &self.settings {
            sw.set_notes(self.settings_notes());
        }
        self.sync_dock();
        let Some(menu) = &self.menu else {
            return;
        };
        let focused = self.target_win().and_then(|id| self.wins.get(&id));
        menu.sync_key_window(
            focused.is_some_and(|w| w.panes.active().pane.snap.selection.is_some()),
            focused.map_or_else(Default::default, crate::win::Win::workspace_menu),
        );
        let checks = self
            .target_win()
            .and_then(|id| self.wins.get(&id))
            .map_or_else(Checks::default, |w| Checks {
                lamp: w.eff().lamp_on,
                theme: w.look.theme == inkterm_render::model::look::ThemeKind::Daylight,
                plain: w.look.plain,
                quick_bar: w.overlays.quick,
                sidebar: w.sidebar_expanded(),
            });
        menu.set_checks(checks, force);
    }

    /// Brings the saved session back (FR-WIN-2): its windows, tabs, splits and folders, no
    /// scrollback. Returns whether a window opened. A corrupt or missing file starts fresh.
    fn restore_session(&mut self, el: &ActiveEventLoop) -> bool {
        if !session_enabled(&self.opts) {
            return false;
        }
        // Session mode: the server's document is the session (D-SS-10, D-SS-33); the file is
        // the server's own.
        self.mux_settle();
        if crate::mux_link::model_in_server() {
            // A new server's model has no windows: nothing to restore, nothing to report.
            let Some(restored) = crate::mux_link::take_restore_doc()
                .filter(|d| !d.windows.is_empty())
                .and_then(|d| session_glue::restore_doc(&d))
            else {
                return false;
            };
            return self.open_restored(el, &restored) > 0;
        }
        let Some(path) = crate::layout::session::default_path() else {
            return false;
        };
        let Some(restored) = session_glue::load_restored(&path) else {
            // A file this build cannot read is kept under another name before the saver writes
            // a new one (bugfix-1 D-BF1-23).
            // A file that reads but gives nothing to restore is kept as a copy (D-BF1-24).
            if session_glue::keep_unreadable(&path).is_none() {
                session_glue::keep_if_incomplete(&path, 0);
            }
            return false;
        };
        let opened = self.open_restored(el, &restored);
        // A saved window that did not come back is gone from the next write: the file as it
        // was is kept as a copy first (bugfix-1 D-BF1-24).
        session_glue::keep_if_incomplete(&path, opened);
        opened > 0
    }

    /// Opens the windows of a restore; returns how many opened.
    fn open_restored(
        &mut self,
        el: &ActiveEventLoop,
        restored: &crate::layout::session::Restored,
    ) -> usize {
        let mut opened = 0;
        for window in &restored.windows {
            let panes: Vec<_> = restored
                .panes
                .iter()
                .filter(|(id, _)| window.tabs().iter().any(|t| t.tree().contains(*id)))
                .cloned()
                .collect();
            // The window's profile is its first pane's, when the configuration still has it.
            let mut opts = self.opts.clone();
            let mut profile = None;
            if let Some(name) = panes.first().and_then(|(_, s)| s.profile.clone())
                && let Some(Ok(o)) = self
                    .config
                    .as_ref()
                    .map(|c| c.options_for(Some(&name), false))
            {
                opts = o;
                profile = Some(name);
            }
            // Built by the restore with the window's spaces; an empty one is never installed
            // as it does not match the window's tabs.
            let sidebar = restored
                .sidebars
                .get(&window.id)
                .cloned()
                .unwrap_or_default();
            let restored_window = Some((window.clone(), panes, sidebar));
            match self.add_win_with(el, &opts, None, profile, restored_window) {
                Ok(()) => opened += 1,
                Err(e) => tracing::warn!("session restore: {e}"),
            }
        }
        opened
    }

    /// A new window with `profile` (`None` = the application's), as the Dock's New Window does.
    fn open_window(&mut self, el: &ActiveEventLoop, profile: Option<String>) {
        let request = OpenRequest::Window {
            origin: crate::instance::Origin::Ipc,
            cwd: None,
            profile,
            command: None,
            requester: crate::ipc::Requester::default(),
        };
        self.open(el, &request);
    }

    /// Runs a chosen menu item (bar or context menu).
    fn menu_pick(&mut self, el: &ActiveEventLoop, pick: &MenuPick) {
        // While the Settings window is key, Close sends `performClose:` to it and the pane
        // steppers change its section (FR-SET-1); no terminal acts.
        if let crate::menu::Command::Action(a) = &pick.command
            && responder::key_window() == crate::menu::KeyWindow::Games
        {
            if crate::menu::GAMES_ACTIONS.contains(a) {
                self.close_games();
            }
            self.sync_menu(true);
            return;
        }
        if let crate::menu::Command::Action(a) = &pick.command
            && responder::key_window() == crate::menu::KeyWindow::Settings
            && self.settings_menu(*a)
        {
            self.sync_menu(true);
            return;
        }
        let target = pick
            .context
            .as_ref()
            .map(|c| c.window)
            .filter(|id| self.wins.contains_key(id))
            // Never a window that is not key: a panel in front means no terminal acts.
            .or_else(|| self.focused_win());
        match menu_glue::dispatch(&pick.command) {
            Dispatch::OpenWindow(profile) => self.open_window(el, profile),
            Dispatch::NewTab => {
                // A tab of the target window (P3); a window when none is open.
                match target.and_then(|id| self.wins.get_mut(&id)) {
                    Some(w) => w.menu_action(inkterm_config::keys::Action::NewTab),
                    None => self.open_window(el, None),
                }
            }
            Dispatch::Quit => self.quit_all(el, close::QuitKind::Plain),
            Dispatch::QuitEndSessions => self.quit_all(el, close::QuitKind::EndSessions),
            Dispatch::ShowWindow(id) => self.show_window(WindowId::from(id)),
            Dispatch::ShowAllWindows => self.show_all_hidden(),
            Dispatch::Settings => self.open_settings_window(),
            Dispatch::Guide => self.open_guide_window(),
            Dispatch::Weather => self.cycle_weather(),
            Dispatch::NextWaiting => self.go_to_waiting(),
            Dispatch::CheckUpdates => {
                if let Some(u) = &self.updater {
                    u.check();
                } else {
                    tracing::info!("update: no updater in this build");
                }
            }
            Dispatch::ConfigFile => self.open_config_file(),
            Dispatch::SecureKeyboardEntry => {
                if let Some(menu) = &self.menu {
                    menu.toggle_secure();
                }
            }
            Dispatch::Window(action) => {
                if let Some(w) = target.and_then(|id| self.wins.get_mut(&id)) {
                    w.menu_action(action);
                }
            }
            Dispatch::Sidebar(cmd) => {
                // A workspace id belongs to one window: only the window the menu was opened
                // in may act, never the focused one.
                let origin = sidebar_pick_window(pick.context.as_ref().map(|c| c.window), |id| {
                    self.wins.contains_key(id)
                });
                if let Some(id) = origin {
                    self.sidebar_menu_pick(el, id, cmd);
                }
            }
            Dispatch::Host(cmd) => self.host_command(el, target, &cmd),
            Dispatch::Context(item) => {
                if let (Some(w), Some(data)) = (
                    target.and_then(|id| self.wins.get_mut(&id)),
                    pick.context.as_ref(),
                ) {
                    w.run_context(item, data);
                }
            }
        }
        self.sync_menu(true);
    }

    /// A menu action for the Settings window; `false` when it is not one of its own.
    fn settings_menu(&mut self, action: inkterm_config::keys::Action) -> bool {
        if let Some(ask) = self.host_ask.as_ref().filter(|a| a.is_key()) {
            if settings_menu_action(action) == Some(SettingsMenu::Close) {
                ask.close();
            }
            return true;
        }
        if let Some(form) = self.host_form.as_ref().filter(|f| f.is_key()) {
            if settings_menu_action(action) == Some(SettingsMenu::Close) {
                form.close();
            }
            return true;
        }
        let (Some(sw), Some(what)) = (&self.settings, settings_menu_action(action)) else {
            return false;
        };
        match what {
            SettingsMenu::Close => sw.perform_close(),
            SettingsMenu::Step(delta) => sw.step_section(delta),
        }
        true
    }

    /// Open Config File (`open_config_file`): the file in the default editor.
    fn open_config_file(&mut self) {
        let path = self
            .config
            .as_ref()
            .and_then(|c| c.path().map(std::path::Path::to_path_buf))
            .or_else(|| self.opts.config.clone());
        match menu_glue::open_settings_file(path.as_deref()) {
            Ok(p) => tracing::info!(path = %p.display(), "config file opened"),
            Err(e) => {
                tracing::warn!(error = %e, "open config file");
                if let Some(w) = self.focused_win().and_then(|i| self.wins.get_mut(&i)) {
                    w.show_notice(w.panes.active_id(), &format!(" {e} "));
                }
            }
        }
    }

    /// The facts the Settings window shows next to a row when the effective value differs from
    /// the file's (FR-SET-4).
    fn settings_notes(&self) -> inkterm_config::settings::Notes {
        let win = self.target_win().and_then(|id| self.wins.get(&id));
        inkterm_config::settings::Notes {
            command_line: self
                .config
                .as_ref()
                .map(ConfigState::command_line_keys)
                .unwrap_or_default(),
            changed_here: win
                .map(|w| {
                    w.runtime_overrides()
                        .into_iter()
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            increase_contrast: win.is_some_and(|w| w.look.increase_contrast),
        }
    }

    /// Cmd+, : brings the one Settings window to the front and makes it key (FR-SET-1). The
    /// hotkey panel, a non-activating panel above normal windows, is hidden first (and the
    /// app activated, as D121 does before its alert) so the window is not behind it.
    /// Help > Inkterm Guide (Cmd+Shift+/), and the very first launch: the guide window.
    /// Change Weather (the windows' button, View > Change Weather; `docs/specs/weather.md`): the
    /// next weather goes to every window at once and is written to `effects.weather` on a
    /// worker thread (the reload that follows carries the same value).
    fn cycle_weather(&mut self) {
        let next = crate::win::weather::next(self.opts.effects.weather);
        tracing::info!(from = ?self.opts.effects.weather, to = ?next, "weather: changed");
        self.opts.effects.weather = next;
        let focused = self.focused_win();
        for (id, w) in &mut self.wins {
            w.set_weather(next, Some(*id) == focused);
        }
        let Some(path) = self
            .config
            .as_ref()
            .and_then(ConfigState::path)
            .map(std::path::Path::to_path_buf)
        else {
            return;
        };
        let policy = inkterm_config::store::Policy {
            uid: inkterm_macos::macos::effective_uid(),
        };
        let spawned = std::thread::Builder::new()
            .name("weather-write".into())
            .spawn(move || {
                let change = inkterm_config::store::Change::Set {
                    section: "effects".to_owned(),
                    key: "weather".to_owned(),
                    value: inkterm_config::schema::Val::Str(next.name().to_owned()),
                };
                let mut real = inkterm_config::store::Real;
                if let Err(e) = inkterm_config::store::save(&path, &change, None, policy, &mut real)
                {
                    tracing::warn!("weather: not written to {}: {e:?}", path.display());
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("weather: no writer thread: {e}");
        }
    }

    fn open_guide_window(&mut self) {
        let Some(mtm) = objc2::MainThreadMarker::new() else {
            return;
        };
        if self.opts.bench_hidden {
            return;
        }
        inkterm_macos::macos::activate_app();
        self.guide
            .get_or_insert_with(|| crate::guide::GuideWindow::new(mtm))
            .show();
    }

    /// The guide on the very first launch of an interactive start (no automation flags, no
    /// command): once, recorded next to the session file.
    fn guide_on_first_launch(&mut self) {
        let automated = self.opts.bench_hidden
            || self.opts.shot.is_some()
            || self.opts.exit_after.is_some()
            || self.opts.command.is_some();
        let Some(dir) = crate::layout::session::default_path()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        else {
            return;
        };
        if automated || !crate::guide::first_launch(&dir) {
            return;
        }
        crate::guide::mark_seen(&dir);
        self.open_guide_window();
    }

    /// A display link tick of window `id` (a terminal window or the Games window).
    fn frame_tick(&mut self, id: WindowId) {
        if let Some(g) = self.games.as_mut().filter(|g| g.id() == id) {
            g.tick();
        } else if self.wins.get_mut(&id).is_some_and(Win::frame_tick) {
            // As after `RedrawRequested`: the snapshot's selection decides Copy.
            self.sync_menu(false);
        }
    }

    /// Opens the Games window near window `from`, or brings it forward when it is open.
    fn open_games(&mut self, el: &ActiveEventLoop, from: Option<WindowId>) {
        if let Some(g) = &self.games {
            g.focus();
            return;
        }
        let near = from
            .or(self.front)
            .and_then(|id| self.wins.get(&id))
            .map(|w| w.window.clone());
        let hidden = self.opts.bench_hidden;
        #[cfg(feature = "e2e-hooks")]
        let hooked = crate::games_win::e2e_hook().is_some();
        #[cfg(not(feature = "e2e-hooks"))]
        let hooked = false;
        let save = !crate::instance::is_automation(&self.opts) && !hooked;
        match crate::games_win::GamesWin::open(el, &self.proxy, near.as_deref(), hidden, save) {
            Ok(g) => {
                responder::set_games_window(Some(g.window()));
                if !hidden {
                    inkterm_macos::macos::activate_app();
                    g.focus();
                }
                self.games = Some(g);
            }
            Err(e) => tracing::error!("games window: {e}"),
        }
    }

    /// The maze game's demo hook (`INKTERM_MAZE_E2E`): the Games window opens at start.
    #[cfg(feature = "e2e-hooks")]
    fn games_e2e_start(&mut self, el: &ActiveEventLoop) {
        if let Some((level, yaw)) = crate::games_win::e2e_hook() {
            self.open_games(el, None);
            if let Some(g) = self.games.as_mut().filter(|_| level > 0) {
                g.start_at(level, yaw);
            }
        }
    }

    /// Closes the Games window (its progress is already saved).
    fn close_games(&mut self) {
        if self.games.take().is_some() {
            responder::set_games_window(None);
            self.sync_menu(true);
        }
    }

    fn open_settings_window(&mut self) {
        let Some(mtm) = objc2::MainThreadMarker::new() else {
            return;
        };
        if let Some(w) = self.hotkey_win.and_then(|i| self.wins.get_mut(&i))
            && settings_open(w.hotkey_visible(), w.hotkey_is_key()).hide_panel
        {
            w.hotkey_hide(None);
        }
        // A hidden automation run neither activates the app nor shows the window (D133).
        if !self.opts.bench_hidden {
            inkterm_macos::macos::activate_app();
        }
        let notes = self.settings_notes();
        let Some(state) = self.config.as_ref() else {
            return;
        };
        let last_good = state.config().clone();
        if self.settings.is_none() {
            let Some(path) = state.path().map(std::path::Path::to_path_buf) else {
                tracing::warn!("settings: no config location (HOME is not set)");
                if let Some(w) = self.focused_win().and_then(|i| self.wins.get_mut(&i)) {
                    w.show_notice(
                        w.panes.active_id(),
                        " no config location (HOME is not set) ",
                    );
                }
                return;
            };
            let proxy = self.proxy.clone();
            let reload = {
                let proxy = proxy.clone();
                state.reload_sink(move || {
                    let _ = proxy.send_event(UserEvent::ConfigReloaded);
                })
            };
            let wrote = {
                let proxy = proxy.clone();
                Box::new(move |key: &str| {
                    let _ = proxy.send_event(UserEvent::SettingsKeyWritten(key.to_owned()));
                })
            };
            let post = {
                let proxy = proxy.clone();
                Box::new(move |done: crate::settings::writer::Completed| {
                    let _ = proxy.send_event(UserEvent::SettingsWrote(Box::new(done)));
                })
            };
            let suspend = {
                let proxy = proxy.clone();
                Box::new(move |on: bool| {
                    let _ = proxy.send_event(UserEvent::SettingsRecording(on));
                })
            };
            let preview = {
                let proxy = proxy.clone();
                Box::new(move |key: &str, value: &Val| {
                    let _ = proxy.send_event(UserEvent::SettingsPreview {
                        key: key.to_owned(),
                        value: value.clone(),
                    });
                })
            };
            let preview_end = {
                let proxy = proxy.clone();
                Box::new(move |error: Option<String>| {
                    let _ = proxy.send_event(UserEvent::SettingsPreviewEnd(error));
                })
            };
            let config_path = path.clone();
            let sounds = std::rc::Rc::clone(&self.sounds);
            let deps = crate::settings::Deps {
                path,
                policy: inkterm_config::store::Policy {
                    uid: inkterm_macos::macos::effective_uid(),
                },
                last_good: last_good.clone(),
                reload,
                wrote,
                preview,
                preview_end,
                open_config: Box::new(move || {
                    if let Err(e) = menu_glue::open_settings_file(Some(&config_path)) {
                        tracing::warn!(error = %e, "open config file");
                    }
                }),
                play_sample: Box::new(move |pack, volume| sounds.play_sample(pack, volume)),
                suspend_hotkey: suspend,
                confirm_kitty: Box::new(move |w, done| crate::settings::kitty_sheet(mtm, w, done)),
                claude_resume: Box::new(crate::claude_hooks::settings_action),
                post: Some(post),
            };
            self.settings = Some(crate::settings::SettingsWindow::new(mtm, deps));
        }
        if let (Some(sw), false) = (&self.settings, self.opts.bench_hidden) {
            sw.show(&last_good, notes);
        }
        self.sync_menu(true);
    }

    /// After a reload: the Settings window re-reads the file (an outside edit refreshes its
    /// rows) and the facts next to the rows.
    fn refresh_settings(&self) {
        if let (Some(sw), Some(state)) = (&self.settings, &self.config) {
            sw.refresh(state.config(), self.settings_notes());
        }
    }

    /// Windows other than the hotkey window.
    fn regular_wins(&self) -> usize {
        self.wins.values().filter(|w| !w.is_hotkey()).count()
    }

    /// `[hotkey_window]` of the configuration in force.
    fn hotkey_settings(&self) -> inkterm_config::schema::HotkeyWindow {
        self.config
            .as_ref()
            .map_or_else(Default::default, ConfigState::hotkey_settings)
    }

    /// Brings the hotkey registration and the hotkey window in line with `[hotkey_window]`
    /// (start-up and every reload): registers or releases the key, creates the hidden window
    /// ahead (pre-warm) or drops it. A refused registration shows as an error banner.
    /// Registers the global hotkey for `[hotkey_window]` (no window needed): releases the old
    /// key, registers the new one, keeps a refusal for [`Self::apply_hotkey`]. `main` calls it
    /// before the event loop runs, as the spike that received hotkey events did: Carbon
    /// handlers installed after `applicationDidFinishLaunching` were never seen to fire.
    pub(crate) fn register_hotkey(&mut self) {
        if self.opts.bench_hidden {
            return; // D133: an automation run registers no global hotkey
        }
        let settings = self.hotkey_settings();
        let proxy = self.proxy.clone();
        let notify: hotkey::Notify = Arc::new(move |id, at| {
            let _ = proxy.send_event(UserEvent::Hotkey { id: Some(id), at });
        });
        if let Err(msg) = self.hotkeys.apply(&settings, &notify) {
            tracing::warn!("{msg}");
            self.hotkey_error = Some(msg);
        }
    }

    /// Brings the hotkey registration and the hotkey window in line with `[hotkey_window]`
    /// (start-up and every reload): registers or releases the key, creates the hidden window
    /// ahead (pre-warm) or drops it. A refused registration shows as an error banner.
    fn apply_hotkey(&mut self, el: &ActiveEventLoop) {
        if self.opts.bench_hidden {
            return; // D133: no hotkey, so no pre-warmed panel either
        }
        self.register_hotkey();
        let settings = self.hotkey_settings();
        if let Some(sw) = &self.settings {
            // The recorder row shows the refusal too (FR-SET-4).
            sw.set_message("hotkey_window.key", self.hotkey_error.clone());
        }
        if let Some(msg) = self.hotkey_error.take() {
            for w in self.wins.values_mut() {
                w.show_banner(
                    w.panes.active_id(),
                    &msg,
                    config_bridge::BANNER_FOR,
                    BannerKind::Error,
                );
            }
        } else if settings.enabled
            && !self.secure_noted
            && self.hotkeys.is_registered()
            && inkterm_macos::secure_input::system_enabled()
        {
            // As iTerm2 says: Secure Input hides key events from other processes.
            self.secure_noted = true;
            let note = " Secure Input is on: the hotkey may not fire until it is off ";
            tracing::info!("hotkey registered while Secure Input is on");
            for w in self.wins.values_mut() {
                w.show_banner(
                    w.panes.active_id(),
                    note,
                    config_bridge::BANNER_FOR,
                    BannerKind::Info,
                );
            }
        }
        if !settings.enabled {
            self.drop_hotkey_win();
            return;
        }
        // A changed profile applies its look to the open panel now, without a new shell (D-FIX-06).
        let changed = self
            .hotkey_win
            .and_then(|id| self.wins.get(&id))
            .is_some_and(|w| w.profile.as_deref() != Some(settings.profile.as_str()));
        let look = match self.config.as_ref() {
            Some(c) if changed => match c.hotkey_panel_options(&settings.profile) {
                Ok(o) => Some(o),
                Err(e) => {
                    tracing::warn!("hotkey window: {e}");
                    None
                }
            },
            _ => None,
        };
        match self.hotkey_win.and_then(|id| self.wins.get_mut(&id)) {
            Some(w) => {
                if let Some(p) = w.hotkey.as_mut() {
                    p.height = settings.height;
                    p.hide_on_blur = settings.hide_on_blur;
                }
                if let Some(o) = look {
                    for note in w.apply_options(&o) {
                        tracing::info!("hotkey window: {note}");
                    }
                    w.set_profile(Some(settings.profile.clone()));
                }
            }
            None => {
                if let Err(e) = self.create_hotkey_win(el, &settings) {
                    tracing::warn!("hotkey window: {e}");
                }
            }
        }
    }

    /// Creates the hotkey window hidden: a normal window with the profile of
    /// `hotkey_window.profile`, turned into a non-activating panel, pre-rendering its first
    /// frame (FR-HK-1, FR-HK-3).
    fn create_hotkey_win(
        &mut self,
        el: &ActiveEventLoop,
        settings: &inkterm_config::schema::HotkeyWindow,
    ) -> Result<(), String> {
        self.mux_settle();
        let mut opts = match self
            .config
            .as_ref()
            .map(|c| c.options_for(Some(&settings.profile), false))
        {
            Some(Ok(o)) => o,
            Some(Err(e)) => {
                tracing::warn!("hotkey window: {e}; using the default profile");
                self.opts.clone()
            }
            None => self.opts.clone(),
        };
        opts.command = None;
        opts.shot = None;
        let spec = hotkey_panel::panel_spec(settings.height).ok_or("no screen")?;
        let cwd = crate::instance::resolve_cwd(opts.cwd.as_deref());
        let mut r = Win::new_with(
            el,
            &opts,
            &self.proxy,
            self.started,
            cwd.as_deref(),
            Some(spec),
            &mut None,
        )?;
        r.set_profile(Some(settings.profile.clone()));
        r.sounds = std::rc::Rc::clone(&self.sounds);
        r.hosts = std::rc::Rc::clone(&self.hosts);
        r.install_panel(settings.height, settings.hide_on_blur)?;
        r.sync_palette();
        let id = r.window.id();
        if self.menu.is_some()
            && let Some(installed) = responder::install(&r.window, self.proxy.clone())
        {
            self.responders.insert(id, installed);
        }
        self.wins.insert(id, r);
        self.hotkey_win = Some(id);
        Ok(())
    }

    /// Drops the hotkey window and its session (the key was switched off, or its shell ended).
    fn drop_hotkey_win(&mut self) {
        if let Some(id) = self.hotkey_win.take() {
            hotkey_panel::stop_slide();
            self.responders.remove(&id);
            self.wins.remove(&id);
        }
    }

    /// The hotkey (or the menu action): show the hotkey window, or hide it when it is shown.
    fn hotkey_event(&mut self, el: &ActiveEventLoop, id: Option<u32>, at: Instant) {
        tracing::info!(id = ?id, "hotkey event received by the app");
        if let Some(id) = id {
            if !self.hotkeys.owns(id) {
                tracing::warn!(id, registered = ?self.hotkeys.ids(), "hotkey event is not one of ours");
                return;
            }
            tracing::debug!(id, key = ?self.hotkeys.key_of(id), "hotkey fired");
        }
        let settings = self.hotkey_settings();
        if !settings.enabled {
            // The menu item with the switch off: say why nothing happens.
            if let Some(w) = self.focused_win().and_then(|i| self.wins.get_mut(&i)) {
                w.show_notice(
                    w.panes.active_id(),
                    " hotkey window is off (hotkey_window.enabled) ",
                );
            }
            return;
        }
        if self.hotkey_win.and_then(|i| self.wins.get(&i)).is_none()
            && let Err(e) = self.create_hotkey_win(el, &settings)
        {
            tracing::warn!("hotkey window: {e}");
            return;
        }
        let Some(w) = self.hotkey_win.and_then(|i| self.wins.get_mut(&i)) else {
            return;
        };
        if w.hotkey_visible() && !w.hotkey_is_key() {
            // Shown but without the keyboard (another window took it): bring the keys back.
            w.hotkey_make_key();
        } else if w.hotkey_visible() {
            w.hotkey_hide(Some(at));
        } else {
            w.hotkey_show(Some(at));
        }
    }

    /// Hide-slide completions, collected timings, the end of the pre-warm.
    fn hotkey_housekeeping(&mut self) {
        let hidden = hotkey_panel::take_hidden();
        let shown = hotkey_panel::take_shown();
        let now = Instant::now();
        if let Some(w) = self.hotkey_win.and_then(|i| self.wins.get_mut(&i)) {
            if hidden {
                w.hotkey_hidden();
            }
            if shown && w.hotkey_visible() {
                w.hotkey_shown();
            }
            w.hotkey_tick(now);
        }
        self.slide_log.extend(hotkey_panel::take_slide_stats());
    }

    /// Runs the due steps of the hotkey automation hook.
    fn hotkey_selftest_tick(&mut self, el: &ActiveEventLoop) {
        use selftest::Cmd;
        let now = Instant::now();
        while let Some(cmd) = self.hotkey_selftest.as_mut().and_then(|s| s.due(now)) {
            let Some(id) = self.hotkey_win else {
                tracing::warn!("hotkey self-test: no hotkey window (hotkey_window.enabled?)");
                self.finish(el);
                return;
            };
            match cmd {
                Cmd::FrontApp => {
                    let _ = std::process::Command::new("/usr/bin/open")
                        .args(["-a", "TextEdit"])
                        .spawn();
                    eprintln!("hotkey self-test: opened TextEdit");
                }
                Cmd::CgPress(code) => {
                    selftest::post_cg_key(code);
                    eprintln!("hotkey self-test: posted a real Ctrl+{code:#x} key press");
                }
                Cmd::CarbonPress => {
                    let status = self.hotkeys.first_id().map(selftest::post_carbon_hotkey);
                    eprintln!(
                        "hotkey self-test: Carbon hot key event dispatched, status {status:?}, registered {:?}",
                        self.hotkeys.ids()
                    );
                }
                Cmd::Key => {
                    if let Some(w) = self.wins.get(&id) {
                        w.hotkey_post_key();
                        eprintln!("hotkey self-test: posted a key event");
                    }
                }
                Cmd::Status => {
                    if let Some(w) = self.wins.get(&id) {
                        eprintln!("hotkey self-test: status {}", w.hotkey_status());
                    }
                }
                Cmd::Show => {
                    if let Some(w) = self.wins.get_mut(&id) {
                        w.hotkey_show(Some(Instant::now()));
                    }
                }
                Cmd::Hide => {
                    if let Some(w) = self.wins.get_mut(&id) {
                        w.hotkey_hide(Some(Instant::now()));
                    }
                }
                Cmd::Type(bytes) => {
                    if let Some(w) = self.wins.get_mut(&id) {
                        let _ = w.panes.active().pane.term.write_input(&bytes);
                    }
                }
                Cmd::Shot(path) => {
                    if let Some(w) = self.wins.get_mut(&id) {
                        match w.shot(&path, None) {
                            Ok(()) => eprintln!("hotkey self-test: wrote {}", path.display()),
                            Err(e) => eprintln!("hotkey self-test: shot failed: {e}"),
                        }
                    }
                }
                Cmd::Close => {
                    self.close_win(el, id);
                    eprintln!("hotkey self-test: closed the hotkey window");
                }
                Cmd::Exit => {
                    self.hotkey_housekeeping();
                    for s in &self.slide_log {
                        eprintln!("hotkey self-test: {}", s.line());
                    }
                    eprintln!(
                        "hotkey self-test: {}",
                        hotkey_panel::summary(&self.slide_log)
                    );
                    #[cfg(debug_assertions)]
                    if let Some(dir) = std::env::var_os(selftest::ENV) {
                        let (height, offsets) =
                            hotkey_panel::first_show_offsets().unwrap_or_default();
                        match selftest::compose(std::path::Path::new(&dir), height, &offsets) {
                            Ok(()) => eprintln!("hotkey self-test: composed 8 slide frames"),
                            Err(e) => eprintln!("hotkey self-test: compose failed: {e}"),
                        }
                    }
                    self.finish(el);
                    return;
                }
            }
        }
    }

    fn fail(&mut self, el: &ActiveEventLoop, msg: String) {
        tracing::error!("{msg}");
        // A usage error (a command-line value the window cannot take, B-005) exits 2 like the
        // other flag errors.
        let (msg, code) = match msg.strip_prefix(crate::win::USAGE_ERROR) {
            Some(usage) => (usage.to_owned(), 2),
            None => (msg, 1),
        };
        self.error = Some(msg);
        self.exit_code = code;
        el.exit();
    }

    fn next_deadline(&self) -> Option<Instant> {
        let shot = self.opts.shot.as_ref().map(|(d, _)| self.started + *d);
        let exit = self.opts.exit_after.map(|d| self.started + d);
        let paced = self.wins.values().filter_map(|r| r.paced_redraw).min();
        let skin = self.wins.values().filter_map(Win::skin_deadline).min();
        let session = self.saver.deadline();
        let relief = self.burst.deadline();
        let prewarm = self
            .hotkey_win
            .and_then(|i| self.wins.get(&i))
            .and_then(Win::hotkey_deadline);
        let selftest = self
            .hotkey_selftest
            .as_ref()
            .and_then(selftest::SelfTest::deadline);
        let soak = self.soak_deadline();
        let wanderer = self.wins.values().filter_map(Win::wan_deadline).min();
        let mark = self.wins.values().filter_map(Win::mark_deadline).min();
        let actor = self.wins.values().filter_map(Win::actor_deadline).min();
        let title = self.wins.values().filter_map(Win::title_poll_due).min();
        // The window's cached sidebar deadline (FR-SB-16 R3); never recomputed here.
        let sidebar = self.wins.values().filter_map(Win::sidebar_deadline).min();
        let moving = self
            .wins
            .values()
            .filter_map(Win::sidebar_motion_deadline)
            .min();
        let hosts = self.wins.values().filter_map(Win::hosts_deadline).min();
        let now = Instant::now();
        // The next background mirror, right after the events that are waiting (FR-SP-3).
        let mirrors = self.wins.values().any(Win::mirrors_due).then_some(now);
        let preview = self
            .preview_pending
            .then(|| self.preview_last.map(|t| t + self.preview_gap()))
            .flatten();
        #[cfg(feature = "e2e-hooks")]
        let burst = self.perf_burst.as_ref().and_then(|b| b.next_due(now));
        #[cfg(not(feature = "e2e-hooks"))]
        let burst = None;
        #[cfg(feature = "e2e-hooks")]
        let wake = self
            .wake_probe
            .as_ref()
            .and_then(crate::win::wake_e2e::Probe::next_due);
        #[cfg(not(feature = "e2e-hooks"))]
        let wake = None;
        #[cfg(feature = "e2e-hooks")]
        let key = self
            .key_probe
            .as_ref()
            .and_then(crate::win::key_e2e::Probe::next_due);
        #[cfg(not(feature = "e2e-hooks"))]
        let key = None;
        #[cfg(feature = "e2e-hooks")]
        let window = self
            .window_probe
            .as_ref()
            .and_then(crate::win::window_e2e::Probe::next_due);
        #[cfg(not(feature = "e2e-hooks"))]
        let window = None;
        let scroll = self
            .wins
            .values()
            .filter_map(|w| w.scrollbar_deadline(now))
            .min();
        [
            shot, exit, paced, skin, session, relief, prewarm, selftest, soak, wanderer, mark,
            actor, title, scroll, preview, burst, sidebar, moving, mirrors, wake, key, window,
            hosts,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn handle_deadlines(&mut self, el: &ActiveEventLoop) {
        self.session_tick();
        self.hotkey_housekeeping();
        self.hotkey_selftest_tick(el);
        self.soak_tick(el);
        let now = Instant::now();
        if self.burst.due(now) {
            let freed = inkterm_macos::macos::release_free_memory();
            tracing::debug!(freed, "memory relief after an output burst");
        }
        for r in self.wins.values_mut() {
            r.hosts_tick(now);
            if r.paced_redraw.is_some_and(|t| now >= t) {
                r.paced_redraw = None;
                r.redraw();
            }
            if r.panes
                .active()
                .pane
                .mouse
                .autoscroll_at
                .is_some_and(|t| now >= t)
            {
                r.autoscroll_step();
            }
            if r.skin_deadline().is_some_and(|t| now >= t) {
                r.redraw();
            }
            if r.wan_deadline().is_some_and(|t| now >= t) {
                // A skipped or deferred cycle has nothing to draw; frames of a running
                // appearance (and the start) do.
                let was = r.wan.running();
                r.wan_tick(now);
                if was || r.wan.running() {
                    r.redraw();
                }
            }
            if r.mark_deadline().is_some_and(|t| now >= t)
                || r.actor_deadline().is_some_and(|t| now >= t)
            {
                r.redraw();
            }
            if r.sidebar_motion_deadline().is_some_and(|t| now >= t) {
                r.force_frame = true;
                r.redraw();
            }
            r.sidebar_tick(now);
        }
        if let Some((d, path)) = self.opts.shot.clone()
            && now >= self.started + d
        {
            self.opts.shot = None;
            for r in self.wins.values_mut() {
                match r.shot(&path, self.opts.select) {
                    Ok(()) => println!("wrote {}", path.display()),
                    Err(e) => {
                        let msg = format!("shot failed: {e}");
                        self.fail(el, msg);
                        return;
                    }
                }
            }
            if let Some(g) = &mut self.games {
                let games = crate::games_win::shot_path(&path);
                match g.shot(&games) {
                    Ok(()) => println!("wrote {}", games.display()),
                    Err(e) => {
                        let msg = format!("games shot failed: {e}");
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

    /// Next step of the T-SOAK driver.
    #[cfg(feature = "soak")]
    fn soak_deadline(&self) -> Option<Instant> {
        self.soak.as_ref().map(crate::soak::Soak::deadline)
    }

    #[cfg(not(feature = "soak"))]
    #[allow(
        clippy::unused_self,
        reason = "the soak feature reads the driver's state"
    )]
    fn soak_deadline(&self) -> Option<Instant> {
        None
    }

    /// Runs one step of the T-SOAK driver on the first ordinary window; ends the run when the
    /// soak is over (a failed verdict sets exit code 1).
    #[cfg(feature = "soak")]
    fn soak_tick(&mut self, el: &ActiveEventLoop) {
        let Some(soak) = self.soak.as_mut() else {
            return;
        };
        let Some(win) = self.wins.values_mut().find(|w| !w.is_hotkey()) else {
            return;
        };
        if let Some(verdict) = soak.tick(Instant::now(), win) {
            self.soak = None;
            if !verdict.pass {
                self.exit_code = 1;
            }
            self.finish(el);
        }
    }

    #[cfg(not(feature = "soak"))]
    #[allow(clippy::unused_self, reason = "the soak feature runs the driver here")]
    fn soak_tick(&mut self, _el: &ActiveEventLoop) {}

    fn finish(&mut self, el: &ActiveEventLoop) {
        self.close_games();
        // A staged Settings write is queued and the queued writes finish before the process ends.
        if let Some(sw) = &self.settings
            && !sw.shutdown()
        {
            tracing::warn!("settings: a config write may not have finished at quit");
        }
        if !el.exiting() {
            for r in self.wins.values() {
                tracing::info!(frames = r.frames, "session end");
                if let Some([now, ticked, waits, ticks]) = r.pace_counts() {
                    tracing::info!(now, ticked, waits, ticks, "frame pacing");
                }
            }
        }
        el.exit();
    }

    /// A wakeup of pane `pane`: the window that holds it takes that pane's events and is
    /// asked for a frame; no other window is touched (refactor step 3). A pane no window
    /// holds is ignored.
    fn pane_wakeup(&mut self, el: &ActiveEventLoop, pane: PaneId) {
        let owner = wake_owner(self.wins.iter().map(|(id, w)| (*id, w.has_pane(pane))));
        let Some(id) = owner else {
            tracing::trace!(pane = pane.0, "wakeup of a pane no window holds");
            return;
        };
        let Some(r) = self.wins.get_mut(&id) else {
            return;
        };
        match r.process_pane_events(pane, self.opts.on_exit) {
            Outcome::None => {}
            Outcome::Bench(report) => {
                println!("{report}");
                el.exit();
                return;
            }
            Outcome::WindowClosed(status) => {
                if self.hotkey_win == Some(id) {
                    // The hotkey window's shell ended: a new session on the next show.
                    self.drop_hotkey_win();
                    self.apply_hotkey(el);
                } else if self.regular_wins() > 1 || self.keeps_running() {
                    // Only this window closes.
                    self.remove_win(id);
                } else {
                    self.exit_code = status.unwrap_or(1);
                    self.finish(el);
                    return;
                }
                self.reap_closed(el);
                return;
            }
        }
        r.on_pane_wakeup();
        #[cfg(feature = "e2e-hooks")]
        if let Some(p) = self.wake_probe.as_mut() {
            p.note_wake(id);
        }
        self.reap_closed(el);
    }

    /// Closes the windows that asked for it (Cmd+W on the last pane, the last tab's close
    /// button, Close Window). The last window follows [`Self::close_win`].
    fn reap_closed(&mut self, el: &ActiveEventLoop) {
        let ids: Vec<WindowId> = self
            .wins
            .iter()
            .filter(|(_, w)| w.close_requested)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.close_win(el, id);
        }
        let hide: Vec<WindowId> = self
            .wins
            .iter()
            .filter(|(_, w)| w.hide_requested)
            .map(|(id, _)| *id)
            .collect();
        for id in hide {
            self.hide_win(id);
        }
    }
}

/// A "Hidden Windows" item: the window's workspace name, a dash, its title (FR-SS-9); the
/// title alone when the workspace has no name.
fn hidden_window_title(workspace: &str, title: &str) -> String {
    let workspace = workspace.trim();
    if workspace.is_empty() {
        title.to_owned()
    } else {
        format!("{workspace} - {title}")
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            self.handle_deadlines(el);
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.wins.is_empty() {
            return;
        }
        // Before the session is restored, which writes the session file.
        let first = !self.opts.bench_hidden
            && crate::layout::session::default_path()
                .and_then(|p| p.parent().map(crate::guide::first_launch))
                .unwrap_or(false);
        // Requests that arrived before the loop was ready (the launch `odoc` of
        // `open -a Inkterm DIR`): they open the windows, so no default window is added
        // unless they only ask to reopen.
        let proxy = self.proxy.clone();
        let queued = self.intake.as_ref().map_or_else(Vec::new, |i| {
            i.ready(move |r| {
                let _ = proxy.send_event(UserEvent::Open(r));
            })
        });
        // The saved session comes back first (FR-WIN-2); a launch that names a command, and
        // automation runs, start as asked. A launch that names a folder opens its window next
        // to the restored ones (bugfix-1 D-BF1-21).
        let restored = self.restore_session(el);
        if (!restored || self.opts.working_directory.is_some())
            && !crate::instance::replaces_default_window(self.opts.command.is_some(), &queued)
        {
            let opts = self.opts.clone();
            if let Err(e) = self.add_win(el, &opts, None, None) {
                self.fail(el, e);
                return;
            }
        }
        self.adopt_orphans();
        self.hosts_sweep();
        for r in &queued {
            self.open(el, r);
        }
        if self.wins.is_empty() {
            // Every queued request failed: the primary still shows its own window.
            let opts = self.opts.clone();
            if let Err(e) = self.add_win(el, &opts, None, None) {
                self.fail(el, e);
            }
        }
        // The hotkey and its pre-warmed window come after the first window (FR-HK-1).
        self.apply_hotkey(el);
        if first {
            self.guide_on_first_launch();
        }
        // Updates: interactive starts of the bundled app only (never automation runs).
        let automated =
            self.opts.bench_hidden || self.opts.shot.is_some() || self.opts.exit_after.is_some();
        if !automated && self.updater.is_none() {
            self.updater = crate::update::Updater::start();
        }
        #[cfg(feature = "e2e-hooks")]
        self.reopen_e2e_start();
        #[cfg(feature = "e2e-hooks")]
        self.games_e2e_start(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        #[cfg(feature = "e2e-hooks")]
        let t_event = Instant::now();
        match event {
            UserEvent::TabDragReleased { window, tab, point } => {
                self.tab_dropped(el, window, tab, point);
            }
            UserEvent::TabRenameEnd {
                window,
                generation,
                commit,
                text,
            } => {
                if let Some(r) = self.wins.get_mut(&window)
                    && r.is_tab_editor(generation)
                {
                    if commit {
                        r.commit_tab_rename(&text);
                    } else {
                        r.cancel_tab_rename();
                    }
                }
            }
            UserEvent::Wakeup(pane) => {
                self.burst.wakeup(Instant::now());
                #[cfg(feature = "e2e-hooks")]
                if let Some(p) = self.wake_probe.as_mut() {
                    p.note_event();
                }
                self.pane_wakeup(el, pane);
                self.session_tick();
            }
            UserEvent::Host(window, event) => self.host_event(el, window, event),
            UserEvent::QuitRequested(kind) => self.quit_all(el, kind),
            UserEvent::Hotkey { id, at } => self.hotkey_event(el, id, at),
            UserEvent::Open(r) => {
                self.open(el, &r);
                self.session_tick();
                #[cfg(feature = "e2e-hooks")]
                self.reopen_e2e_report(&r);
            }
            UserEvent::ConfigReloaded => self.config_reloaded(el),
            UserEvent::Menu(pick) => {
                self.menu_pick(el, &pick);
                self.reap_closed(el);
            }
            UserEvent::MenuEdit(id, edit) => {
                if let Some(w) = self.wins.get_mut(&id) {
                    w.menu_edit(edit);
                }
            }
            UserEvent::MapReady => {
                for r in self.wins.values_mut() {
                    if !r.occluded || r.render_occluded {
                        r.window.request_redraw();
                    }
                }
            }
            UserEvent::OpenGames(from) => self.open_games(el, Some(from)),
            UserEvent::FrameTick(id) => self.frame_tick(id),
            UserEvent::BellFallback => inkterm_macos::macos::beep(),
            UserEvent::Mux(signal) => self.mux_signal(el, signal),
            UserEvent::SettingsWrote(done) => {
                if let Some(sw) = &self.settings {
                    sw.write_done(*done);
                }
            }
            UserEvent::SettingsKeyWritten(key) => {
                // After the `ConfigReloaded` of the same write: the written value is what every
                // window shows, even when the file value did not change (FR-SET-4).
                for w in self.wins.values_mut() {
                    w.clear_runtime_override(&key);
                }
                self.refresh_settings();
                self.sync_menu(true);
            }
            UserEvent::SettingsRecording(on) => {
                if on {
                    self.hotkeys.suspend();
                } else {
                    self.apply_hotkey(el);
                }
            }
            UserEvent::SettingsPreview { key, value } => {
                if let Some(state) = self.config.as_mut() {
                    state.set_preview(&key, value);
                    self.preview_pending = true;
                }
            }
            UserEvent::SettingsPreviewEnd(error) => self.end_preview(el, error),
            UserEvent::Accessibility => {
                for r in self.wins.values_mut() {
                    r.accessibility_changed();
                }
            }
        }
        #[cfg(feature = "e2e-hooks")]
        self.burst_timed(t_event);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(g) = self.games.as_mut().filter(|g| g.id() == id) {
            let focused = matches!(event, WindowEvent::Focused(true));
            if g.event(event) == crate::games_win::Outcome::Close {
                self.close_games();
            }
            if focused {
                self.sync_menu(false);
            }
            return;
        }
        let Some(r) = self.wins.get_mut(&id) else {
            return;
        };
        mark_snapshots(r, snapshot_marks(&event));
        match event {
            WindowEvent::CloseRequested => self.close_requested(el, id),
            WindowEvent::DroppedFile(path) => {
                // Drag-and-drop (SEL-15): shell-escaped path through the paste path.
                r.paste_text(&paste::dropped_text(&path));
            }
            WindowEvent::RedrawRequested => {
                #[cfg(feature = "e2e-hooks")]
                if let Some(p) = self.wake_probe.as_mut() {
                    p.note_redraw(id);
                }
                r.redraw();
                // The snapshot's selection decides Copy's enabled state (cached, cheap).
                self.sync_menu(false);
            }
            WindowEvent::Resized(size) => r.resized(size.width, size.height),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                r.scale_changed(scale_factor as f32);
            }
            WindowEvent::Focused(f) => {
                if f {
                    crate::win::app_activated();
                }
                r.focus(f);
                if r.is_hotkey() {
                    r.hotkey_note_focus(f);
                    // hide_on_blur (FR-HK-2); the hotkey window never is the "front" window.
                    if !f {
                        r.hotkey_blur();
                    }
                } else if f {
                    self.front = Some(id);
                    self.sync_menu(false);
                }
            }
            // The hotkey window renders nothing while its sheet slides (hotkey_panel.rs).
            WindowEvent::Occluded(_) if r.is_hotkey() && hotkey_panel::sliding() => {}
            WindowEvent::Occluded(o) => {
                if o {
                    r.sidebar_cancel_drags();
                    r.end_carry(r.panes.active_id());
                }
                r.set_occluded(o);
                r.no_drawable = false;
                if !o {
                    r.force_frame = true;
                    r.window.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                r.modifiers = m;
                r.chips_modifiers(m.state());
                // The pane under the pointer, not the focused one (SK-6, D-BF2-5).
                let pn = r.modifier_target();
                r.update_pointer_icon(pn);
                r.update_link_hover(pn);
            }
            WindowEvent::ThemeChanged(t) => r.system_theme(t),
            WindowEvent::KeyboardInput { event, .. } => {
                if r.is_hotkey() {
                    r.hotkey_note_key();
                }
                if let Some(menu) = &self.menu {
                    self.sounds.set_secure(menu.secure_applied());
                }
                if r.key(&event) {
                    let kind = if std::mem::take(&mut r.quit_end) {
                        close::QuitKind::EndSessions
                    } else {
                        close::QuitKind::Plain
                    };
                    self.quit_all(el, kind);
                }
                // A shortcut may have flipped the lamp, theme or plain mode.
                self.sync_menu(false);
            }
            WindowEvent::Ime(Ime::Preedit(text, cursor)) => r.ime_preedit_sel(&text, cursor),
            WindowEvent::Ime(Ime::Enabled) => r.ime_enabled(true),
            WindowEvent::Ime(Ime::Disabled) => r.ime_enabled(false),
            WindowEvent::Ime(Ime::Commit(text)) => r.ime_commit(&text),
            WindowEvent::MouseWheel { delta, .. } => r.wheel(delta),
            WindowEvent::MouseInput { state, button, .. } => self.mouse_input(id, state, button),
            WindowEvent::CursorMoved { position, .. } => r.mouse_moved(position),
            WindowEvent::CursorLeft { .. } => r.sidebar_pointer_left(),
            _ => {}
        }
        self.reap_closed(el);
        self.session_tick();
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        #[cfg(feature = "e2e-hooks")]
        let t_event = Instant::now();
        self.hotkey_housekeeping();
        self.refresh_ptys();
        self.hosts_settle();
        self.host_ask_settle();
        let now = Instant::now();
        self.apply_preview(now);
        #[cfg(feature = "e2e-hooks")]
        self.burst_poll(el);
        #[cfg(feature = "e2e-hooks")]
        self.wake_poll(el);
        #[cfg(feature = "e2e-hooks")]
        self.key_poll(el);
        #[cfg(feature = "e2e-hooks")]
        self.window_poll(el);
        // A probe step may have asked to close its window; no event follows a hidden window.
        #[cfg(feature = "e2e-hooks")]
        self.reap_closed(el);
        for w in self.wins.values_mut() {
            w.poll_title(now);
            w.scrollbar_tick(now);
            w.sidebar_model_moved(now);
            w.subscribe_wanted();
        }
        // The header's pill counts what Cmd+J visits: every window's waiting sessions (FR-SP-5).
        let waiting = self
            .wins
            .values()
            .filter(|w| !w.is_hotkey())
            .map(|w| w.model.sidebar.waiting())
            .sum();
        for w in self.wins.values_mut() {
            w.sidebar_waiting(waiting);
            w.point_refresh();
        }
        #[cfg(feature = "e2e-hooks")]
        self.burst_timed(t_event);
        // A quit Apple Event that arrived while an alert held its modal session (MR-2,
        // D-BF2-2): the alert has returned, so quit now. The request is taken, so a retry the
        // user cancels does not loop.
        if inkterm_macos::apple_events::take_quit_asked() {
            let kind = if inkterm_macos::apple_events::take_quit_system() {
                close::QuitKind::System
            } else {
                close::QuitKind::Plain
            };
            self.quit_all(el, kind);
        }
        // The GPU device was lost (MR-6, D-BF2-11): no recovery is attempted and the window
        // keeps its last frame. The loss is logged once and the session goes to the file, so a
        // relaunch restores the layout.
        if inkterm_render::gpu::take_device_lost() {
            tracing::error!("gpu: device lost");
            let wins = &mut self.wins;
            self.saver.flush(|| snapshot(wins));
        }
        match self.next_deadline() {
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        self.games = None;
        responder::set_games_window(None);
        // The last state goes to the session file before the windows go (Cmd+Q, the Dock's
        // Quit, the last window of a run that ends with it never writes: see `session_enabled`).
        let wins = &mut self.wins;
        self.saver.flush(|| snapshot(wins));
        // A staged Settings write and the queued ones finish here too: the Dock's Quit, logout and
        // AppleScript quit end the loop without `finish` (F1). Safe to call twice.
        if let Some(sw) = &self.settings
            && !sw.shutdown()
        {
            tracing::warn!("settings: a config write may not have finished at exit");
        }
        // Dropping the terminal asks its thread to hang up the child; it never blocks here.
        self.a11y_observer = None;
        self.responders.clear();
        self.wins.clear();
    }
}

impl App {
    /// The Settings drag ended: the preview goes, a held reload is applied, the windows show the
    /// file again, and a refused write shows its reason.
    fn end_preview(&mut self, el: &ActiveEventLoop, error: Option<String>) {
        self.preview_pending = false;
        if let Some(state) = self.config.as_mut() {
            state.end_preview();
        }
        self.sync_app_options();
        self.config_reloaded(el);
        self.apply_windows();
        if let Some(reason) = error {
            self.show_config_banner(&reason, true);
        }
        #[cfg(feature = "e2e-hooks")]
        self.burst_finish(el);
    }

    /// The P-5 burst steps due now (`INKTERM_PERF_SETTINGS_BURST`): opens Settings, starts the
    /// counters, drags the key, releases it. Only with `e2e-hooks`.
    #[cfg(feature = "e2e-hooks")]
    fn burst_poll(&mut self, el: &ActiveEventLoop) {
        use crate::settings::burst::Act;
        let Some(mut burst) = self.perf_burst.take() else {
            return;
        };
        for act in burst.poll(Instant::now(), self.settings.is_some()) {
            match act {
                Act::Open => self.open_settings_window(),
                Act::Start => crate::win::perf_counts::reset(),
                Act::Drag { value, final_step } => {
                    if let Some(sw) = &self.settings {
                        sw.e2e_drag(burst.key(), value, final_step);
                    }
                }
                Act::Timeout => {
                    eprintln!("{}", burst.failed("drain-timeout"));
                    el.exit();
                }
            }
        }
        self.perf_burst = Some(burst);
    }

    /// Records the main-thread time `t0 ..` of an event (`frame`: a window draw) while the burst runs.
    #[cfg(feature = "e2e-hooks")]
    fn burst_timed(&mut self, t0: Instant) {
        if let Some(burst) = self.perf_burst.as_mut() {
            burst.record_tick(t0.elapsed());
        }
    }

    /// The release of the burst ended its preview: prints the report and leaves.
    #[cfg(feature = "e2e-hooks")]
    fn burst_finish(&mut self, el: &ActiveEventLoop) {
        if let Some(line) = self
            .perf_burst
            .as_mut()
            .and_then(|b| b.finish(Instant::now()))
        {
            eprintln!("{line}");
            el.exit();
        }
    }

    /// The key-mark probe's step due now (`INKTERM_KEY_E2E`): splits the first window and gives
    /// its first pane the focus again, schedules the key, or leaves. Only with `e2e-hooks`.
    #[cfg(feature = "e2e-hooks")]
    fn key_poll(&mut self, el: &ActiveEventLoop) {
        use crate::win::key_e2e::{self, Act};
        let Some(mut probe) = self.key_probe.take() else {
            return;
        };
        let first_win = self.wins.keys().next().copied();
        match probe.poll(Instant::now()) {
            Some(Act::Split) => {
                if let Some(w) = first_win.and_then(|id| self.wins.get_mut(&id)) {
                    let one = w.model.focused();
                    probe.set_first(one);
                    w.split(crate::layout::geom::Direction::Right);
                    w.focus_pane(one);
                }
            }
            Some(Act::Key) => {
                let ready = first_win.and_then(|id| self.wins.get(&id)).and_then(|w| {
                    let panes = w.model.all_panes();
                    let one = probe.first()?;
                    let other = panes.iter().copied().find(|p| *p != one)?;
                    let ok = panes.len() == 2 && w.model.focused() == one;
                    ok.then(|| crate::hotkey_panel::ns_window(&w.window))
                        .flatten()
                        .map(|window| (window, one, other))
                });
                if let Some((window, one, other)) = ready {
                    key_e2e::schedule_key(window, one, other);
                } else {
                    eprintln!("key e2e: error=setup");
                    el.exit();
                }
            }
            Some(Act::Exit) => el.exit(),
            None => {}
        }
        self.key_probe = Some(probe);
    }

    /// The real-window probe's step due now (`INKTERM_WINDOW_E2E`): runs it on the first
    /// window, prints a report line, or leaves. Only with `e2e-hooks`.
    #[cfg(feature = "e2e-hooks")]
    fn window_poll(&mut self, el: &ActiveEventLoop) {
        use crate::win::window_e2e::Step;
        use inkterm_config::keys::Action;
        let Some(mut probe) = self.window_probe.take() else {
            return;
        };
        let first = self.window_probe_first();
        let windows = self.wins.len();
        if probe.at_start()
            && let Some(w) = first.and_then(|id| self.wins.get(&id))
        {
            w.window_e2e_front();
        }
        match probe.poll(Instant::now()) {
            Some(Step::Exit) => {
                eprintln!("window e2e: done");
                el.exit();
            }
            Some(Step::Act(action @ (Action::Quit | Action::QuitEndSessions))) => {
                let kind = if action == Action::Quit {
                    close::QuitKind::Plain
                } else {
                    close::QuitKind::EndSessions
                };
                eprintln!("window e2e: quit kind={kind:?}");
                self.window_probe = Some(probe);
                self.quit_all(el, kind);
                return;
            }
            Some(Step::TearOff) => {
                if let Some((id, tab)) =
                    first.and_then(|id| Some((id, self.wins.get(&id)?.model.tab_at(0)?.id)))
                {
                    let _ = self.proxy.send_event(UserEvent::TabDragReleased {
                        window: id,
                        tab,
                        point: (-1.0e7, -1.0e7),
                    });
                }
            }
            Some(Step::RedX) => {
                if let Some(id) = first {
                    self.window_probe = Some(probe);
                    self.close_requested(el, id);
                    return;
                }
            }
            Some(Step::Reopen) => {
                let _ = self.proxy.send_event(UserEvent::Open(OpenRequest::Reopen));
            }
            Some(Step::QuitEvent(reason)) => {
                eprintln!("window e2e: quit event reason={reason:?}");
                self.window_probe = Some(probe);
                inkterm_macos::apple_events::simulate_quit(reason);
                return;
            }
            Some(Step::Report(label)) => {
                let state = first
                    .and_then(|id| self.wins.get(&id))
                    .map_or_else(String::new, Win::window_e2e_state);
                let pills: Vec<String> = self
                    .wins
                    .values()
                    .map(|w| w.sidebar.waiting().to_string())
                    .collect();
                let target = self
                    .target_win()
                    .and_then(|id| Some(self.wins.get(&id)?.model.focused().0));
                eprintln!(
                    "window e2e: {label} windows={windows} pills={} target={} {state}",
                    pills.join(","),
                    target.unwrap_or(0)
                );
            }
            Some(step) => {
                let ran = first
                    .and_then(|id| self.wins.get_mut(&id))
                    .is_some_and(|w| w.window_e2e_step(step));
                if !ran {
                    eprintln!("window e2e: error=step");
                    el.exit();
                }
            }
            None => {}
        }
        self.window_probe = Some(probe);
    }

    /// The window the real-window probe drives: the oldest regular window.
    #[cfg(feature = "e2e-hooks")]
    fn window_probe_first(&self) -> Option<WindowId> {
        self.wins
            .iter()
            .filter(|(_, w)| !w.is_hotkey())
            .min_by_key(|(_, w)| w.model.window_id())
            .map(|(id, _)| *id)
    }

    /// The wake probe's step due now (`INKTERM_WAKE_E2E`): opens the second window, starts the
    /// counters and types the input, or prints the report and leaves. Only with `e2e-hooks`.
    #[cfg(feature = "e2e-hooks")]
    fn wake_poll(&mut self, el: &ActiveEventLoop) {
        use crate::win::wake_e2e::{Act, INPUT};
        let Some(mut probe) = self.wake_probe.take() else {
            return;
        };
        match probe.poll(Instant::now(), self.wins.len()) {
            Some(Act::OpenWindow) => {
                probe.set_busy(self.wins.keys().next().copied());
                let _ = self
                    .proxy
                    .send_event(UserEvent::Open(OpenRequest::NewWindow));
            }
            Some(Act::Start) => {
                probe.start(self.wins.iter().map(|(id, w)| (*id, w.frames)));
                if let Some(w) = probe.busy().and_then(|id| self.wins.get(&id)) {
                    let _ = w.panes.active().pane.term.write_input(INPUT);
                }
            }
            Some(Act::Report) => {
                for (id, w) in &self.wins {
                    eprintln!("{}", probe.line(*id, w.frames));
                }
                eprintln!("{}", probe.summary(self.wins.len()));
                el.exit();
            }
            None => {}
        }
        self.wake_probe = Some(probe);
    }

    /// Uses `link` for this run's panes (WP-SS5a).
    pub fn set_mux(&mut self, link: crate::mux_link::Link) {
        self.mux = Some(link);
    }

    fn mux_signal(&mut self, el: &ActiveEventLoop, signal: crate::mux_link::MuxSignal) {
        use crate::mux_link::Outcome;
        let Some(link) = self.mux.as_mut() else {
            return;
        };
        match link.on_signal(signal) {
            Outcome::None => {}
            Outcome::Notice(text) => {
                self.mux_notice = Some(text);
                self.flush_mux_notice();
            }
            Outcome::Recover(text) => {
                // The new server's document only names folders here: the windows are already
                // open, so it is taken and never restored as new windows.
                let saved = crate::mux_link::take_restore_doc();
                for w in self.wins.values_mut() {
                    w.recover_remote_panes(saved.as_ref());
                }
                tracing::info!(notice = text, "session server: windows recovered");
                self.mux_notice = Some(text);
                self.flush_mux_notice();
            }
            Outcome::OldServer => {
                // Found after the windows opened: they run without the server; the banner
                // says how to finish (the next launch asks).
                self.mux_notice = Some(crate::mux_link::OLD_SERVER);
                self.flush_mux_notice();
            }
            Outcome::Quit => {
                // D-SS-54: a newer GUI owns the sessions now; nothing is ended here.
                tracing::info!("session server: a newer Inkterm took over; quitting");
                el.exit();
            }
            Outcome::Pane { key, event } => {
                for w in self.wins.values_mut() {
                    if let Some(id) = w.pane_of_key(key) {
                        w.server_event(id, &event);
                        break;
                    }
                }
            }
        }
    }

    /// Before a window's panes are made: the launch's connect attempt has ended (D-SS-2).
    fn mux_settle(&mut self) {
        let Some(link) = self.mux.as_mut() else {
            return;
        };
        match link.settle(crate::mux_link::SETTLE_WAIT) {
            crate::mux_link::Outcome::Notice(text) => self.mux_notice = Some(text),
            // D-SS-39 / D-SS-88: before the first window, so that a restart opens it on the
            // new server with the older sessions' windows restored.
            crate::mux_link::Outcome::OldServer => {
                if !session_glue::ask_restart_old_sessions() {
                    tracing::info!("session server: older sessions kept (Later)");
                    self.mux_notice = Some(crate::mux_link::OLD_SERVER);
                } else if link.restart_old() {
                    if let crate::mux_link::Outcome::Notice(text) =
                        link.settle(crate::mux_link::SETTLE_WAIT)
                    {
                        self.mux_notice = Some(text);
                    }
                } else {
                    self.mux_notice = Some(crate::mux_link::OLD_SERVER_STAYS);
                }
            }
            _ => {}
        }
        if crate::mux_link::model_in_server() {
            self.saver.use_server();
        }
    }

    /// Live server panes that no restored row took (a split made just before the GUI was
    /// killed, D-SS-10, AC-2.4) become tabs of the front window; never ended silently.
    fn adopt_orphans(&mut self) {
        let orphans = crate::mux_link::orphans();
        tracing::debug!(?orphans, "session server: orphans");
        if orphans.is_empty() {
            return;
        }
        let front = self
            .front
            .filter(|id| self.wins.contains_key(id))
            .or_else(|| {
                self.wins
                    .iter()
                    .find(|(_, w)| !w.is_hotkey())
                    .map(|(id, _)| *id)
            });
        let Some(win) = front.and_then(|id| self.wins.get_mut(&id)) else {
            return;
        };
        for key in orphans {
            tracing::info!(key, "session server: an unreferenced pane becomes a tab");
            crate::mux_link::plan_attach(key);
            win.new_tab_at(None);
            crate::mux_link::clear_plan();
        }
        win.import_server_status();
    }

    /// Shows a waiting link notice once a window exists.
    fn flush_mux_notice(&mut self) {
        if self.wins.is_empty() {
            return;
        }
        if let Some(text) = self.mux_notice.take() {
            for w in self.wins.values_mut() {
                w.show_banner(
                    w.panes.active_id(),
                    &format!(" {text} "),
                    config_bridge::BANNER_FOR,
                    BannerKind::Info,
                );
            }
        }
    }

    /// Shows `text` as the config banner of every open window.
    fn show_config_banner(&mut self, text: &str, error: bool) {
        let kind = if error {
            BannerKind::Error
        } else {
            BannerKind::Info
        };
        for w in self.wins.values_mut() {
            w.show_banner(
                w.panes.active_id(),
                &format!(" {text} "),
                config_bridge::BANNER_FOR,
                kind,
            );
        }
    }

    /// The app's options follow the configuration the windows show (the drag's preview
    /// included), so a window opened during a drag starts from it. Keeps the shot option.
    fn sync_app_options(&mut self) {
        let Some(state) = self.config.as_ref() else {
            return;
        };
        let shot = self.opts.shot.take();
        match state.options_for(None, true) {
            Ok(o) => self.opts = o,
            Err(e) => tracing::warn!("config: {e}; keeping the previous settings"),
        }
        self.opts.shot = shot;
    }

    /// Applies the configuration the windows show (the file's, or the drag's preview) to every
    /// open window. A window whose options do not change gets no frame.
    fn apply_windows(&mut self) {
        let Some(state) = self.config.as_ref() else {
            return;
        };
        let sidebar_cfg = state.sidebar_settings();
        for win in self.wins.values_mut() {
            // `[sidebar]` follows the preview too (a width drag), before the options check.
            win.sidebar_preview_config(sidebar_cfg);
            let inherit = win.profile.is_none();
            match state.options_for(win.profile.as_deref(), inherit) {
                Ok(mut o) => {
                    // The command and directory only matter when a pane starts.
                    o.command.clone_from(&win.opts_layout.command);
                    o.cwd.clone_from(&win.opts_layout.cwd);
                    if win.opts_layout == o {
                        continue;
                    }
                    let _ = win.apply_options(&o);
                    win.force_frame = true;
                    win.window.request_redraw();
                }
                Err(e) => tracing::warn!("config: {e}; keeping the window's settings"),
            }
        }
    }

    /// The gap between two applications of the preview: a frame, or 125 ms for re-raster keys.
    fn preview_gap(&self) -> Duration {
        match self.config.as_ref() {
            Some(state) if state.preview_reraster() => PREVIEW_RERASTER_EVERY,
            _ => PREVIEW_EVERY,
        }
    }

    /// Re-parses the preview at most once per frame (`PREVIEW_EVERY`) and applies it to the
    /// windows; a preview that waits keeps its wake-up in `next_deadline`.
    fn apply_preview(&mut self, now: Instant) {
        if !self.preview_pending {
            return;
        }
        if self
            .preview_last
            .is_some_and(|t| now.duration_since(t) < self.preview_gap())
        {
            return;
        }
        self.preview_pending = false;
        self.preview_last = Some(now);
        let Some(state) = self.config.as_mut() else {
            return;
        };
        if !state.preview_dirty() {
            return;
        }
        state.rebuild_preview();
        #[cfg(feature = "e2e-hooks")]
        crate::win::perf_counts::bump(&crate::win::perf_counts::PREVIEW_APPLIED);
        let notice = state.take_preview_notice();
        self.sync_app_options();
        self.apply_windows();
        if let Some((text, error)) = notice {
            self.show_config_banner(&text, error);
        }
    }
}

/// A window of the saved session: its layout, its panes and its sidebar (spaces, names, shown
/// tab), as `add_win_with` installs them.
type RestoredWindow = (
    StoredWindow,
    Vec<(PaneId, crate::layout::session::PaneState)>,
    inkterm_workspace::Sidebar,
);

/// Whether this run writes the session file: `window.restore` on, and not a run that ends with
/// its window (`-e` command, screenshot, benchmark, timed exit).
fn session_enabled(opts: &Options) -> bool {
    #[cfg(feature = "e2e-hooks")]
    if crate::win::window_e2e::session_run() {
        return opts.restore;
    }
    opts.restore && opts.command.is_none() && !crate::instance::is_automation(opts)
}

/// The session of the open windows.
fn snapshot(wins: &mut HashMap<WindowId, Win>) -> Session {
    // The hotkey window is not part of the session (its shell restarts with the app).
    session_glue::capture(
        wins.values_mut()
            .filter(|w| !w.is_hotkey())
            .map(Win::session_state)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::setup_actions;
    use inkterm_config::keys::Action;

    #[test]
    fn wake_owner_is_the_window_that_holds_the_pane() {
        use super::wake_owner;
        assert_eq!(wake_owner([(1, false), (2, true), (3, false)]), Some(2));
        assert_eq!(wake_owner([(7, true)]), Some(7));
    }

    #[test]
    fn wake_owner_of_a_pane_no_window_holds_is_none() {
        use super::wake_owner;
        assert_eq!(wake_owner([(1, false), (2, false)]), None);
        assert_eq!(wake_owner(std::iter::empty::<(u8, bool)>()), None);
    }

    /// Two panes on their real pane threads (`Terminal::with_source`): each posts
    /// `Wakeup` with its own id, once, however many times it wakes before it is taken.
    #[test]
    fn pane_waker_posts_its_pane_id_once_until_taken() {
        use super::{UserEvent, pane_waker};
        use crate::layout::tree::PaneId;
        use inkterm_term::{TermEvent, TermSize, Terminal, TerminalConfig};
        use std::time::{Duration, Instant};

        let (tx, rx) = std::sync::mpsc::channel::<UserEvent>();
        let spawn = |id: u64| {
            let tx = tx.clone();
            Terminal::with_source(
                TermSize::new(4, 20),
                TerminalConfig::default(),
                std::io::Cursor::new(b"hello".to_vec()),
                std::io::sink(),
                pane_waker(
                    move |event| {
                        let _ = tx.send(event);
                    },
                    PaneId(id),
                ),
            )
            .expect("source pane")
        };
        let (a, b) = (spawn(7), spawn(9));
        // Each pane wakes twice (its output, then the end of its source) before anything is taken.
        let start = Instant::now();
        while a.is_alive() || b.is_alive() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "panes never ended"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        // The end-of-source event is queued right after `alive` clears.
        std::thread::sleep(Duration::from_millis(200));
        let mut got: Vec<UserEvent> = rx.try_iter().collect();
        got.sort_by_key(|e| match e {
            UserEvent::Wakeup(p) => p.0,
            _ => u64::MAX,
        });
        assert_eq!(
            got,
            vec![UserEvent::Wakeup(PaneId(7)), UserEvent::Wakeup(PaneId(9))]
        );
        // Both wakes of a pane were one event; after the take nothing is pending.
        for t in [&a, &b] {
            assert!(
                t.take_events()
                    .iter()
                    .any(|e| matches!(e, TermEvent::ChildExit(None)))
            );
        }
        assert!(rx.try_recv().is_err());
    }

    /// A key reaches only the focused pane: every input-method event marks only that pane
    /// (refactor step 3). A `KeyboardInput` event cannot be built outside winit (spec 1.7).
    #[test]
    fn an_input_method_event_marks_only_the_focused_pane() {
        use super::{Marks, snapshot_marks};
        use winit::event::{Ime, WindowEvent};
        for ime in [
            Ime::Enabled,
            Ime::Preedit("k".into(), Some((0, 1))),
            Ime::Commit("k".into()),
            Ime::Disabled,
        ] {
            assert_eq!(snapshot_marks(&WindowEvent::Ime(ime)), Marks::Focused);
        }
    }

    #[test]
    fn other_window_events_mark_every_pane_and_a_redraw_marks_none() {
        use super::{Marks, snapshot_marks};
        use winit::dpi::PhysicalSize;
        use winit::event::{Modifiers, WindowEvent};
        assert_eq!(
            snapshot_marks(&WindowEvent::RedrawRequested),
            Marks::Nothing
        );
        assert_eq!(snapshot_marks(&WindowEvent::Focused(true)), Marks::Every);
        assert_eq!(
            snapshot_marks(&WindowEvent::Resized(PhysicalSize::new(800, 600))),
            Marks::Every
        );
        assert_eq!(
            snapshot_marks(&WindowEvent::ModifiersChanged(Modifiers::default())),
            Marks::Every
        );
    }

    #[test]
    fn setup_hook_is_off_without_the_automation_gate() {
        assert_eq!(setup_actions(false, Some("new_tab")), None);
        assert_eq!(setup_actions(true, None), None);
    }

    #[test]
    fn set_menu_and_actions_settings_hides_the_hotkey_panel_first() {
        use super::settings_open;
        // Opened from the key hotkey panel: it goes first.
        assert!(settings_open(true, true).hide_panel);
        // A panel that is hidden, or visible without the keys, stays as it is.
        assert!(!settings_open(false, false).hide_panel);
        assert!(!settings_open(true, false).hide_panel);
        // Cmd+, opens Settings; Open Config File has no default chord and is bindable.
        let bindings = inkterm_config::keys::default_bindings();
        assert!(bindings.contains(&("cmd+,", Action::OpenSettings)));
        assert!(!bindings.iter().any(|(_, a)| *a == Action::OpenConfigFile));
        assert_eq!(
            Action::parse("open_config_file"),
            Some(Action::OpenConfigFile)
        );
        assert_eq!(
            Action::OpenSettings.description(),
            "Open the Settings window"
        );
        assert_eq!(
            Action::OpenConfigFile.description(),
            "Open the config file in the default editor"
        );
    }

    #[test]
    fn set_menu_and_actions_settings_key_window_routes_close_and_steppers() {
        use super::{SettingsMenu, settings_menu_action};
        assert_eq!(
            settings_menu_action(Action::ClosePane),
            Some(SettingsMenu::Close)
        );
        assert_eq!(
            settings_menu_action(Action::CloseWindow),
            Some(SettingsMenu::Close)
        );
        assert_eq!(
            settings_menu_action(Action::NextPane),
            Some(SettingsMenu::Step(1))
        );
        assert_eq!(
            settings_menu_action(Action::PreviousPane),
            Some(SettingsMenu::Step(-1))
        );
        // Everything else is not Settings' business and never reaches a terminal from there.
        assert_eq!(settings_menu_action(Action::Paste), None);
        // The routed actions are the ones the menu enables for the Settings window.
        for &a in Action::ALL {
            assert_eq!(
                settings_menu_action(a).is_some(),
                crate::menu::SETTINGS_ACTIONS.contains(&a),
                "{}",
                a.name()
            );
        }
    }

    #[test]
    fn setup_hook_allows_layout_actions_only() {
        assert_eq!(
            setup_actions(
                true,
                Some("new_tab, split_right,quit,paste,bogus,focus_pane_left")
            ),
            Some(vec![
                Action::NewTab,
                Action::SplitRight,
                Action::FocusPaneLeft
            ])
        );
    }
}

#[cfg(test)]
mod burst_tests {
    use super::*;

    #[test]
    fn a_bulk_burst_releases_memory_once_after_the_quiet_time() {
        let t0 = Instant::now();
        let mut b = Burst::default();
        assert_eq!(b.deadline(), None);
        for i in 0..BURST_WAKEUPS {
            b.wakeup(t0 + Duration::from_millis(u64::from(i)));
        }
        let last = t0 + Duration::from_millis(u64::from(BURST_WAKEUPS - 1));
        assert_eq!(b.deadline(), Some(last + BURST_QUIET));
        assert!(!b.due(last + BURST_QUIET.saturating_sub(Duration::from_millis(1))));
        assert!(b.due(last + BURST_QUIET));
        assert!(!b.due(last + BURST_QUIET * 2), "once per burst");
        assert_eq!(b.deadline(), None);
    }

    #[test]
    fn typing_never_counts_as_a_burst() {
        let t0 = Instant::now();
        let mut b = Burst::default();
        // Many wakeups, each more than the quiet time apart: never bulk.
        for i in 0..200u64 {
            b.wakeup(t0 + Duration::from_secs(i * 2));
            assert_eq!(b.deadline(), None);
        }
        assert!(!b.due(t0 + Duration::from_secs(1000)));
    }
}

/// The window a sidebar menu item acts in: the window the menu was opened in, while it is still
/// open. `None` drops the pick (its workspace and tab ids are per window).
fn sidebar_pick_window<T: Copy>(opened_in: Option<T>, is_open: impl Fn(&T) -> bool) -> Option<T> {
    opened_in.filter(|id| is_open(id))
}

/// After a window for a torn-off tab could not open: puts the tab back in its window with a
/// notice, so its shells keep running.
fn restore_after_failed_open(src: &mut Win, back: Option<Box<Taken>>) {
    match back {
        Some(taken) => {
            src.restore_tab(*taken);
            src.show_notice(
                src.panes.active_id(),
                " cannot open a window: the tab stays here ",
            );
        }
        None => src.show_notice(src.panes.active_id(), " cannot open a window "),
    }
}

#[cfg(test)]
mod sidebar_pick_tests {
    use super::sidebar_pick_window;

    #[test]
    fn a_sidebar_pick_acts_only_in_the_window_it_was_opened_in() {
        let open = |id: &u32| *id == 1 || *id == 2;
        assert_eq!(sidebar_pick_window(Some(2), open), Some(2));
        // The window closed meanwhile: the pick is dropped, not sent to another window.
        assert_eq!(sidebar_pick_window(Some(9), open), None);
        assert_eq!(sidebar_pick_window(None, open), None);
    }
}
