//! The app side of the sidebar's status and window inputs (FR-SB-7, FR-SB-16, D-SB-k, D-SB-l,
//! D-SB-q, D-SB-s, D-SB-t, D-SB-ab).
//!
//! The crate's [`Sidebar`] (one per window, in `Model`) is the source of every pane status. The
//! app sends it events and window inputs here, never per PTY chunk: an output event goes out once
//! per unseen transition, and the sidebar's next elapsed-text deadline is cached on the window and
//! recomputed only when the sidebar is dirty or the deadline fires (R3).

use std::time::{Duration, Instant};

use inkterm_workspace::config::{Detail, Mode, SidebarConfig};
use inkterm_workspace::{Command, Event, Labels, PaneRef, Sidebar, TabRef, ViewInput};

use super::Win;
use crate::layout::space::pane_ref;
use crate::layout::tree::PaneId;
use inkterm_render::model::geometry::TITLEBAR_PT;

/// One step of the working and waiting marks (FR-SP-6).
const STEP: Duration = Duration::from_millis(125);

/// The texts of rows are not needed for the next deadline: it depends on rows and their states
/// only. The rows are drawn by the view (FR-SB-5), which reads the real labels.
struct NoLabels;

impl Labels for NoLabels {
    fn tab_label(&self, _tab: TabRef) -> String {
        String::new()
    }

    fn pane_label(&self, _pane: PaneRef) -> String {
        String::new()
    }

    fn pane_detail(&self, _pane: PaneRef) -> Option<String> {
        None
    }
}

/// The sidebar config a window's model takes: the hotkey window never shows the sidebar
/// (`Mode::Never`, D-SB-t), whatever the user's `sidebar.mode`.
#[must_use]
pub(crate) fn effective_config(config: SidebarConfig, hotkey: bool) -> SidebarConfig {
    if hotkey {
        SidebarConfig {
            mode: Mode::Never,
            ..config
        }
    } else {
        config
    }
}

/// Which per-window overrides a `[sidebar]` change clears (FR-SB-4, FR-SB-13, D-SB-ab): the
/// Cmd+B override on a changed `mode`, the width override on a changed `width`; any other key
/// clears nothing. The decision of a reload, of a Settings preview step and of its cancel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ConfigChange {
    pub(crate) clear_shown: bool,
    pub(crate) clear_width: bool,
}

impl ConfigChange {
    pub(crate) fn between(old: SidebarConfig, new: SidebarConfig) -> Self {
        Self {
            clear_shown: old.mode != new.mode,
            clear_width: (old.width_pt - new.width_pt).abs() > f64::EPSILON,
        }
    }
}

/// The app's feed of one window's sidebar: the `[sidebar]` values it reads, the cached deadline
/// (FR-SB-16 R3) and the counters the e2e perf report reads (R1, R4).
#[derive(Debug, Default)]
pub(crate) struct SidebarFeed {
    /// `[sidebar]` as the window's model takes it (the hotkey rule is applied on top).
    pub(crate) config: SidebarConfig,
    /// Calls of `Sidebar::apply` by the app. Zero while the window is idle.
    #[cfg_attr(
        not(feature = "e2e-hooks"),
        allow(dead_code, reason = "read by the e2e perf report")
    )]
    pub(crate) applies: u64,
    /// Output events sent: one per unseen transition (FR-SB-16 R4).
    #[cfg_attr(
        not(feature = "e2e-hooks"),
        allow(dead_code, reason = "read by the e2e perf report")
    )]
    pub(crate) outputs: u64,
    /// Recomputes of the next deadline (FR-SB-16 R3).
    #[cfg_attr(
        not(feature = "e2e-hooks"),
        allow(dead_code, reason = "read by the e2e perf report")
    )]
    pub(crate) recomputes: u64,
    /// The sidebar changed since the deadline was computed.
    dirty: bool,
    /// The next elapsed-text change of a visible running row; `None` when there is none.
    next: Option<Instant>,
    /// `--bench-hidden`: the window counts as visible and key for the sidebar (D-SB-s).
    bench_hidden: bool,
    /// The key state the OS reported through `focus`, without the bench rule (L4).
    key_reported: bool,
    /// Sessions of all windows that wait for the user (FR-SP-5).
    waiting: usize,
    /// The model's sidebar revision the cached deadline was computed for (M2).
    model_rev: u64,
}

/// What a pane wake-up does with its window (D-SB-al).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WakeStep {
    /// The window is drawn: request a frame.
    Draw,
    /// The window is occluded and not rendered: feed its output to the sidebar, draw nothing.
    OccludedFeed,
}

/// The wake-up decision of a window: an occluded window that is not rendered takes the gated
/// sidebar feed instead of a frame request (D-SB-al).
#[must_use]
pub(crate) fn wake_step(occluded: bool, render_occluded: bool) -> WakeStep {
    if occluded && !render_occluded {
        WakeStep::OccludedFeed
    } else {
        WakeStep::Draw
    }
}

impl SidebarFeed {
    /// The number in the header's pill, for the e2e report.
    #[cfg(feature = "e2e-hooks")]
    pub(crate) fn waiting(&self) -> usize {
        self.waiting
    }

    /// The feed of a window; `bench_hidden` is `--bench-hidden` (D-SB-s).
    pub(crate) fn new(bench_hidden: bool) -> Self {
        Self {
            bench_hidden,
            ..Self::default()
        }
    }

    /// The window's key state as the OS reports it; `--bench-hidden` counts as key (D-SB-s).
    pub(crate) fn window_key(&mut self, sidebar: &mut Sidebar, key: bool) -> bool {
        self.key_reported = key;
        self.apply(sidebar, Command::SetWindowKey(self.bench_input(key)))
    }

    /// The window's visible state; `--bench-hidden` counts as visible, so a later occlusion or
    /// hide does not override it (D-SB-s).
    pub(crate) fn window_visible(&mut self, sidebar: &mut Sidebar, visible: bool) -> bool {
        self.apply(
            sidebar,
            Command::SetWindowVisible(self.bench_input(visible)),
        )
    }

    fn bench_input(&self, requested: bool) -> bool {
        requested || self.bench_hidden
    }

    /// Whether the model's sidebar revision moved since the deadline was computed (M2). Marks
    /// the cached deadline stale when it did.
    pub(crate) fn model_moved(&mut self, model_rev: u64) -> bool {
        if self.model_rev == model_rev {
            return false;
        }
        self.model_rev = model_rev;
        self.dirty = true;
        true
    }

    /// Applies a command to the window's sidebar. Returns whether the model changed (`changed`
    /// of [`inkterm_workspace::Applied`]). A refused command changes nothing and returns `false`.
    pub(crate) fn apply(&mut self, sidebar: &mut Sidebar, command: Command) -> bool {
        self.applies += 1;
        match sidebar.apply(command) {
            Ok(applied) => {
                if applied.changed {
                    self.dirty = true;
                }
                applied.changed
            }
            Err(e) => {
                tracing::trace!("sidebar: {e}");
                false
            }
        }
    }

    /// Whether a changed sidebar status asks for a frame: not while the window is occluded and
    /// not drawn, unless `--render-occluded` draws it anyway (D-SB-al).
    #[must_use]
    pub(crate) fn frame_wanted(occluded: bool, render_occluded: bool) -> bool {
        !occluded || render_occluded
    }

    /// Whether an output event of `pane` must go to the sidebar now: the pane is known, not
    /// seen (D281, D-SB-h: key and visible and shown) and has no unseen output yet. Called per
    /// output snapshot; the answer is `true` once per unseen transition (FR-SB-16 R4).
    #[must_use]
    pub(crate) fn wants_output(sidebar: &Sidebar, pane: PaneRef) -> bool {
        let workspaces = sidebar.workspaces();
        let Some(tab) = workspaces.tab_of_pane(pane) else {
            return false;
        };
        let seen = sidebar.window_seen() && workspaces.is_shown(tab);
        !seen && !sidebar.status().pane(pane).output_unseen()
    }

    /// Marks the cached deadline stale (a status, window, size or config change).
    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// The cached deadline, as last computed. Never recomputes.
    #[must_use]
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.next
    }

    /// The cached deadline. It is recomputed only when the sidebar is dirty or the cached
    /// deadline has passed (`now >= deadline`), never on any other call (FR-SB-16 R3). `quiet`
    /// (hidden, occluded, minimal or no elapsed text) has no deadline and asks the model not at all.
    pub(crate) fn refresh(
        &mut self,
        sidebar: &Sidebar,
        input: &ViewInput<'_>,
        quiet: bool,
        origin: Instant,
        now: Instant,
    ) -> Option<Instant> {
        let fired = self.next.is_some_and(|at| now >= at);
        if self.dirty || fired {
            self.dirty = false;
            self.next = if quiet {
                None
            } else {
                self.recomputes += 1;
                sidebar
                    .next_deadline(input, &NoLabels)
                    .map(|since| origin + since)
            };
        }
        self.next
    }
}

#[cfg(feature = "e2e-hooks")]
impl SidebarFeed {
    /// Prints the sidebar counters to stderr with the `INKTERM_PERF_E2E` hook (T-SB-E2E).
    pub(crate) fn report(&self) {
        if std::env::var_os("INKTERM_PERF_E2E").is_none() {
            return;
        }
        eprintln!(
            "INKTERM_SIDEBAR applies={} outputs={} deadline_recomputes={}",
            self.applies, self.outputs, self.recomputes
        );
    }
}

impl Win {
    /// The sidebar state of a window, after the hotkey rule (D-SB-t).
    pub(crate) fn sidebar_config_here(&self) -> SidebarConfig {
        effective_config(self.sidebar.config, self.is_hotkey())
    }

    /// Sends a window input or a status change to the sidebar. Returns whether it changed.
    pub(crate) fn sidebar_send(&mut self, command: Command) -> bool {
        let changed = self.sidebar.apply(&mut self.model.sidebar, command);
        self.settle_seen();
        changed
    }

    /// The inputs of the sidebar's view and deadline for this window at `now` (FR-SB-5). The
    /// narrow state is the layout's own (D-SB-v), so the drawn presentation matches the panes.
    pub(crate) fn sidebar_view_input<'a>(
        &self,
        pn: PaneId,
        config: &'a SidebarConfig,
        now: Instant,
    ) -> ViewInput<'a> {
        let scale = f64::from(self.panes.at(pn).geo.scale);
        let cell_w = f64::from(self.panes.at(pn).geo.cell_w) / scale;
        let cell_h = f64::from(self.panes.at(pn).geo.cell_h) / scale;
        let pad = f64::from(self.panes.at(pn).geo.pad) / scale;
        ViewInput {
            config,
            window_w: f64::from(self.panes.at(pn).geo.window_w) / scale,
            content_h: f64::from(self.panes.at(pn).geo.window_h) / scale - self.hosts_ui.reserve(),
            cell_h,
            cell_w,
            waiting: self.sidebar.waiting,
            title_inset: f64::from(TITLEBAR_PT),
            pane_area_min_w: crate::layout::min_pane_size(cell_w, cell_h, pad).0 + 20.0 * cell_w,
            narrow: Some(self.model.sidebar_narrow()),
            scroll: self.sidebar_paint.scroll(),
            now: now.saturating_duration_since(self.started),
        }
    }

    /// Recomputes the cached deadline when the sidebar is dirty or the deadline fired.
    pub(crate) fn sidebar_refresh(&mut self, pn: PaneId, now: Instant) {
        let config = self.sidebar_config_here();
        let input = self.sidebar_view_input(pn, &config, now);
        let quiet = config.mode == Mode::Never
            || self.occluded
            || config.detail == Detail::Minimal
            || !(config.elapsed || config.status_detail);
        self.sidebar
            .refresh(&self.model.sidebar, &input, quiet, self.started, now);
    }

    /// The cached deadline of the sidebar: the earliest elapsed-text change (FR-SB-7, D280).
    /// Read only; it never asks the sidebar (FR-SB-16 R3).
    pub(crate) fn sidebar_deadline(&self) -> Option<Instant> {
        self.sidebar.deadline()
    }

    /// The next step of the working and waiting marks (FR-SP-6): only while the drawn sidebar
    /// shows one and may move it. None while the window's frames are gated.
    pub(crate) fn sidebar_motion_deadline(&self) -> Option<Instant> {
        let step = self.sidebar_paint.moving()?;
        self.gated(Some(self.started + STEP * (step + 1)))
    }

    /// The step the marks are drawn in at `now`; `None` when they stand still.
    pub(crate) fn sidebar_step(&self, now: Instant) -> Option<u32> {
        let config = &self.sidebar.config;
        (config.status_motion && !self.look.reduce_motion).then(|| {
            let steps = now.saturating_duration_since(self.started).as_millis() / STEP.as_millis();
            u32::try_from(steps).unwrap_or(0)
        })
    }

    /// How many sessions of all windows wait for the user (FR-SP-5).
    pub(crate) fn sidebar_waiting(&mut self, waiting: usize) {
        if self.sidebar.waiting == waiting {
            return;
        }
        self.sidebar.waiting = waiting;
        self.sidebar_paint.mark_dirty();
        if SidebarFeed::frame_wanted(self.occluded, self.render_occluded) {
            self.force_frame = true;
            self.window.request_redraw();
        }
    }

    /// The pane with the focus, as the sidebar names it.
    pub(crate) fn focused_pane_ref(&self) -> PaneRef {
        pane_ref(self.model.focused())
    }

    /// The deadline passed: the elapsed text changes, so the window redraws.
    pub(crate) fn sidebar_tick(&mut self, now: Instant) {
        if self.sidebar_deadline().is_some_and(|at| now >= at) {
            self.sidebar_paint.mark_dirty();
            self.sidebar_refresh(self.panes.active_id(), now);
            self.force_frame = true;
            self.window.request_redraw();
        }
    }

    /// The sidebar changed in a way the deadline or the view depends on.
    pub(crate) fn sidebar_changed(&mut self, pn: PaneId) {
        self.sidebar.mark_dirty();
        self.sidebar_paint.mark_dirty();
        self.sidebar_refresh(pn, Instant::now());
        self.sync_window_title();
        self.validate_sidebar_rename(pn);
        // Focus mode must not survive the sidebar hiding and come back on re-expansion.
        self.sidebar_focus_validate(pn);
    }

    /// Feeds a status event of pane `id` (FR-SB-7). A changed status requests a redraw and
    /// refreshes the cached deadline. The running start of pane `pn` mirrors the crate's value
    /// (D-SB-k).
    pub(crate) fn sidebar_status(&mut self, pn: PaneId, id: PaneId, event: Event) {
        let pane = pane_ref(id);
        let now = Instant::now().saturating_duration_since(self.started);
        let changed = self.sidebar_send(Command::Status { pane, event, now });
        if pn == id {
            self.panes.at_mut(pn).pane.running_since =
                self.model.sidebar.status().pane(pane).running_since();
        }
        if changed {
            self.sidebar_changed(pn);
            // An occluded window requests no frame (D-SB-al); it is drawn again on un-occlusion.
            if SidebarFeed::frame_wanted(self.occluded, self.render_occluded) {
                self.force_frame = true;
                self.window.request_redraw();
            }
        }
    }

    /// Output of pane `id` as seen by the snapshot of this frame. Sent to the sidebar once per
    /// unseen transition only (D-SB-q, FR-SB-16 R4); `output` is whether the snapshot had damage.
    pub(crate) fn sidebar_output(&mut self, pn: PaneId, id: PaneId, output: bool) {
        if !output {
            return;
        }
        let pane = pane_ref(id);
        if !SidebarFeed::wants_output(&self.model.sidebar, pane) {
            return;
        }
        self.sidebar.outputs += 1;
        self.sidebar_status(pn, id, Event::Output);
    }

    /// The working directory of the focused pane names its workspace (D-SB-m). A remote or
    /// unknown cwd changes nothing.
    pub(crate) fn sidebar_cwd(
        &mut self,
        pn: PaneId,
        id: PaneId,
        host: Option<String>,
        path: String,
    ) {
        let hosts: Vec<String> = inkterm_macos::macos::host_name().into_iter().collect();
        let Some(dir) = crate::session_glue::local_path(Some((host, path)), &hosts) else {
            return;
        };
        let workspaces = self.model.sidebar.workspaces();
        let Some(space) = workspaces
            .tab_of_pane(pane_ref(id))
            .and_then(|tab| workspaces.space_of_tab(tab))
        else {
            return;
        };
        let cwd = Some(dir.to_string_lossy().into_owned());
        if self.sidebar_send(Command::SetSpaceCwd { space, cwd }) {
            self.sidebar_changed(pn);
        }
    }

    /// The window is key or not (D281): the sidebar's seen rule.
    pub(crate) fn sidebar_key(&mut self, key: bool) {
        if self.sidebar.window_key(&mut self.model.sidebar, key) {
            self.sidebar_changed(self.panes.active_id());
        }
    }

    /// The window is drawn or occluded (minimised, hidden by the hotkey): running time and
    /// deadlines need it (D280).
    pub(crate) fn sidebar_visible(&mut self, visible: bool) {
        if self
            .sidebar
            .window_visible(&mut self.model.sidebar, visible)
        {
            self.sidebar_changed(self.panes.active_id());
        }
    }

    /// Whether an output event of pane `pn` would reach the sidebar now (D-SB-al): the
    /// gate is open. Read only.
    pub(crate) fn sidebar_output_wanted(&self, pn: PaneId) -> bool {
        SidebarFeed::wants_output(&self.model.sidebar, pane_ref(pn))
    }

    /// Recomputes the cached deadline when the model's sidebar changed since the last check
    /// (M2): a new space, a closed pane, a restore. Called before the deadline is read.
    pub(crate) fn sidebar_model_moved(&mut self, now: Instant) {
        if self.sidebar.model_moved(self.model.sidebar_rev) {
            self.sidebar_paint.mark_dirty();
            self.sidebar_refresh(self.panes.active_id(), now);
            self.sync_window_title();
        }
    }

    /// A pane wake-up: a drawn window asks for a frame; an occluded one (not rendered) feeds
    /// its output to the sidebar only, with no frame request (D-SB-al).
    pub(crate) fn on_pane_wakeup(&mut self) {
        match wake_step(self.occluded, self.render_occluded) {
            WakeStep::Draw => self.window.request_redraw(),
            WakeStep::OccludedFeed => self.occluded_output(),
        }
    }

    /// Sends the window's key and visible state to the sidebar again. Needed after the sidebar
    /// is replaced (a session restore installs a new one, which starts not key and not visible).
    pub(crate) fn sidebar_sync_window(&mut self) {
        // The key state the OS reported, not the initial `focused` (L4).
        let key = self.sidebar.key_reported;
        let visible = !self.occluded;
        self.sidebar_key(key);
        self.sidebar_visible(visible);
    }

    /// Installs the `[sidebar]` values of a new window (no overrides to clear yet).
    pub(crate) fn sidebar_init(&mut self, config: SidebarConfig) {
        self.sidebar.config = config;
        self.model.set_sidebar_config(self.sidebar_config_here());
        self.sidebar_changed(self.panes.active_id());
    }

    /// A config reload (FR-SB-13): a changed `sidebar.mode` clears the Cmd+B overrides of the
    /// window, a changed `sidebar.width` clears its width override (FR-SB-4, D-SB-ab).
    pub(crate) fn sidebar_set_config(&mut self, config: SidebarConfig) {
        let change = ConfigChange::between(self.sidebar.config, config);
        self.sidebar.config = config;
        if change.clear_shown {
            self.sidebar_send(Command::SetShown(None));
        }
        if change.clear_width {
            self.sidebar_send(Command::SetWidth(None));
        }
        self.model.set_sidebar_config(self.sidebar_config_here());
        // The panes move only when the sidebar's pixel width does (FR-SB-16 R5).
        if self.model.sync_sidebar() {
            self.relayout_panes();
        }
        self.sidebar_changed(self.panes.active_id());
        #[cfg(feature = "e2e-hooks")]
        self.sidebar.report();
    }

    /// A Settings preview step (FR-SB-13): applies `config` when it differs from the window's, as
    /// a reload does (overrides cleared on a changed mode or width, D-SB-ab). The panes move only
    /// on a real pixel change of the sidebar width (FR-SB-16 R5); an unchanged config costs
    /// nothing, so a drag of any other key never reaches the sidebar.
    pub(crate) fn sidebar_preview_config(&mut self, config: SidebarConfig) {
        if self.sidebar.config != config {
            self.sidebar_set_config(config);
        }
    }

    /// Sets this window's sidebar width override (`None` follows `sidebar.width`, FR-SB-5).
    /// The panes follow on the next relayout; P7 calls this at the handle drag's release, so no
    /// relayout or PTY resize happens during the drag (D-SB-u).
    pub(crate) fn sidebar_set_width(&mut self, width: Option<f64>) {
        if self.sidebar_send(Command::SetWidth(width)) {
            self.sidebar_changed(self.panes.active_id());
        }
    }

    /// The window was resized or re-scaled: its rows and deadline depend on the size.
    pub(crate) fn sidebar_resized(&mut self) {
        self.sidebar_changed(self.panes.active_id());
    }
}

#[cfg(test)]
mod tests {
    //! T-SB-STATUS (app side): the glue on a fake clock. The model is the crate's `Sidebar`;
    //! the feed is the app's code that decides what to send.

    use super::*;
    use crate::layout::model::{Metrics, Model};
    use crate::layout::window::TabBarMode;

    fn cfg(mode: Mode, width: f64) -> SidebarConfig {
        SidebarConfig {
            mode,
            width_pt: width,
            ..SidebarConfig::default()
        }
    }

    #[test]
    fn a_changed_width_or_mode_clears_its_override_and_nothing_else_does() {
        let base = cfg(Mode::Auto, 220.0);
        let none = ConfigChange {
            clear_shown: false,
            clear_width: false,
        };
        assert_eq!(ConfigChange::between(base, base), none);
        let wider = ConfigChange::between(base, cfg(Mode::Auto, 300.0));
        assert!(wider.clear_width && !wider.clear_shown);
        let never = ConfigChange::between(base, cfg(Mode::Never, 220.0));
        assert!(never.clear_shown && !never.clear_width);
        // An unrelated key (detail, collapsed, elapsed) changes neither.
        let other = SidebarConfig {
            detail: Detail::Minimal,
            elapsed: false,
            ..base
        };
        assert_eq!(ConfigChange::between(base, other), none);
        // A cancelled drag goes back to the file's width: the override clears again.
        let back = ConfigChange::between(cfg(Mode::Auto, 300.0), base);
        assert!(back.clear_width);
    }

    fn model(config: SidebarConfig) -> Model {
        let metrics = Metrics {
            scale: 2.0,
            width_px: 3200,
            height_px: 2000,
            cell_w: 16,
            cell_h: 32,
            desk_margin_pt: 12.0,
            title_inset_pt: 0.0,
            padding_pt: 8.0,
        };
        let (mut m, _) = Model::new(metrics, TabBarMode::Auto);
        m.set_sidebar_config(config);
        m.sync_sidebar();
        m
    }

    #[test]
    fn the_panes_relayout_only_when_the_sidebar_pixel_width_changes() {
        // Always shown: a width step moves the pane origin once, and a repeat moves nothing.
        let mut m = model(cfg(Mode::Always, 220.0));
        assert_eq!(m.sidebar_offset_px(), 440);
        m.set_sidebar_config(cfg(Mode::Always, 300.0));
        assert!(m.sync_sidebar(), "a real pixel change relayouts");
        assert_eq!(m.sidebar_offset_px(), 600);
        m.set_sidebar_config(cfg(Mode::Always, 300.0));
        assert!(!m.sync_sidebar(), "the same width relayouts nothing");
        // Cancel: back to the file's width is one more change.
        m.set_sidebar_config(cfg(Mode::Always, 220.0));
        assert!(m.sync_sidebar());
        // Auto with one workspace shows no sidebar: a width change moves no pixel.
        let mut m = model(cfg(Mode::Auto, 220.0));
        assert_eq!(m.sidebar_offset_px(), 0);
        m.set_sidebar_config(cfg(Mode::Auto, 300.0));
        assert!(!m.sync_sidebar(), "a hidden sidebar has no pixel to move");
    }

    /// A sidebar with one space, one tab and one pane (ids 1), shown and key-visible when asked.
    fn one_pane(seen: bool) -> Sidebar {
        let mut s = Sidebar::new();
        s.apply(Command::AddSpace {
            cwd: None,
            tab: TabRef::new(1),
            pane: PaneRef::new(1),
        })
        .expect("first space");
        s.apply(Command::SetWindowVisible(true)).expect("visible");
        s.apply(Command::SetWindowKey(seen)).expect("key");
        s
    }

    fn pane() -> PaneRef {
        PaneRef::new(1)
    }

    fn status(sidebar: &Sidebar) -> inkterm_workspace::PaneStatus {
        sidebar.status().pane(pane())
    }

    fn at(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    #[test]
    fn running_starts_once_and_clears_on_end_and_child_exit() {
        let mut feed = SidebarFeed::default();
        let mut s = one_pane(true);
        assert!(feed.apply(
            &mut s,
            Command::Status {
                pane: pane(),
                event: Event::CommandRunning { running: true },
                now: at(5),
            }
        ));
        assert_eq!(status(&s).running_since(), Some(at(5)));
        // A second start while running keeps the first time and changes nothing (D-SB-aj).
        assert!(!feed.apply(
            &mut s,
            Command::Status {
                pane: pane(),
                event: Event::CommandRunning { running: true },
                now: at(9),
            }
        ));
        assert_eq!(status(&s).running_since(), Some(at(5)));
        assert!(feed.apply(
            &mut s,
            Command::Status {
                pane: pane(),
                event: Event::CommandRunning { running: false },
                now: at(12),
            }
        ));
        assert_eq!(status(&s).running_since(), None);
        feed.apply(
            &mut s,
            Command::Status {
                pane: pane(),
                event: Event::CommandRunning { running: true },
                now: at(20),
            },
        );
        feed.apply(
            &mut s,
            Command::Status {
                pane: pane(),
                event: Event::ChildExit,
                now: at(21),
            },
        );
        assert_eq!(
            status(&s).running_since(),
            None,
            "child exit clears running"
        );
        assert_eq!(feed.applies, 5);
    }

    #[test]
    fn a_finished_command_is_an_unseen_result_when_the_window_is_not_key() {
        let mut feed = SidebarFeed::default();
        let mut s = one_pane(false);
        feed.apply(
            &mut s,
            Command::Status {
                pane: pane(),
                event: Event::CommandFinished {
                    ran: true,
                    status: Some(1),
                },
                now: at(3),
            },
        );
        assert!(status(&s).result_unseen());
        assert_eq!(status(&s).mark(), Some(inkterm_workspace::Mark::Failed(1)));
    }

    #[test]
    fn a_bell_while_unseen_sets_the_flag_and_seeing_clears_it() {
        let mut feed = SidebarFeed::default();
        let mut s = one_pane(false);
        assert!(feed.apply(
            &mut s,
            Command::Status {
                pane: pane(),
                event: Event::Bell,
                now: at(1),
            }
        ));
        assert!(status(&s).bell_unseen());
        feed.apply(&mut s, Command::SetWindowKey(true));
        assert!(
            !status(&s).bell_unseen(),
            "the shown pane of a key window is seen"
        );
    }

    #[test]
    fn output_is_sent_once_per_unseen_transition() {
        let mut feed = SidebarFeed::default();
        let mut s = one_pane(false);
        // Idle: no calls at all.
        assert_eq!(feed.applies, 0);
        // 1000 output snapshots of an unseen pane: one transition, one event.
        for _ in 0..1000 {
            if SidebarFeed::wants_output(&s, pane()) {
                feed.outputs += 1;
                feed.apply(
                    &mut s,
                    Command::Status {
                        pane: pane(),
                        event: Event::Output,
                        now: at(1),
                    },
                );
            }
        }
        assert_eq!(feed.outputs, 1);
        assert_eq!(feed.applies, 1);
        assert!(status(&s).output_unseen());
        // Seen clears the flag; the next output is a new transition.
        feed.apply(&mut s, Command::SetWindowKey(true));
        assert!(!wants_output_after_seen(&s));
        feed.apply(&mut s, Command::SetWindowKey(false));
        assert!(SidebarFeed::wants_output(&s, pane()));
    }

    /// Whether output of the shown pane of a key window would be sent (it is seen: never).
    fn wants_output_after_seen(s: &Sidebar) -> bool {
        SidebarFeed::wants_output(s, pane())
    }

    /// D-SB-al: output in an occluded window counts as unseen once per transition, with one
    /// apply and no frame request, however many chunks arrive while it is occluded.
    #[test]
    fn occluded_output_is_one_event_and_no_frame_request() {
        let mut feed = SidebarFeed::default();
        let mut s = one_pane(false);
        s.apply(Command::SetWindowVisible(false)).expect("occluded");
        let mut frame_requests = 0;
        for _ in 0..1000 {
            if SidebarFeed::wants_output(&s, pane()) {
                feed.outputs += 1;
                let changed = feed.apply(
                    &mut s,
                    Command::Status {
                        pane: pane(),
                        event: Event::Output,
                        now: at(1),
                    },
                );
                if changed && SidebarFeed::frame_wanted(true, false) {
                    frame_requests += 1;
                }
            }
        }
        assert_eq!(feed.outputs, 1);
        assert_eq!(feed.applies, 1);
        assert_eq!(frame_requests, 0, "no frame while occluded");
        assert!(status(&s).output_unseen());
        // Drawn again, or with --render-occluded, a change asks for a frame.
        assert!(SidebarFeed::frame_wanted(false, false));
        assert!(SidebarFeed::frame_wanted(true, true));
    }

    #[test]
    fn output_of_a_shown_pane_in_a_key_window_is_never_sent() {
        let s = one_pane(true);
        assert!(!SidebarFeed::wants_output(&s, pane()));
    }

    #[test]
    fn a_pane_the_window_does_not_hold_gets_no_output() {
        let s = one_pane(false);
        assert!(!SidebarFeed::wants_output(&s, PaneRef::new(99)));
    }

    #[test]
    fn the_deadline_is_recomputed_only_when_dirty_or_fired() {
        let origin = Instant::now();
        let config = SidebarConfig {
            mode: inkterm_workspace::config::Mode::Always,
            detail: Detail::Standard,
            elapsed: true,
            ..SidebarConfig::default()
        };
        let mut feed = SidebarFeed::default();
        let mut s = one_pane(true);
        // Pane rows show for a tab with two or more panes, when the tab is expanded.
        s.apply(Command::AddPane {
            tab: TabRef::new(1),
            pane: PaneRef::new(2),
        })
        .expect("second pane");
        s.apply(Command::SetExpanded {
            target: inkterm_workspace::RowTarget::Tab(TabRef::new(1)),
            expanded: true,
        })
        .expect("tab exists");
        s.apply(Command::Status {
            pane: pane(),
            event: Event::CommandRunning { running: true },
            now: at(0),
        })
        .ok();
        let input = |now: Duration| ViewInput {
            config: &config,
            window_w: 1200.0,
            content_h: 800.0,
            cell_h: 16.0,
            cell_w: 8.0,
            waiting: 0,
            title_inset: 28.0,
            pane_area_min_w: 400.0,
            narrow: None,
            scroll: 0.0,
            now,
        };
        // Dirty at start: one recompute.
        feed.mark_dirty();
        let first = feed.refresh(
            &s,
            &input(Duration::from_millis(100)),
            false,
            origin,
            origin,
        );
        assert_eq!(feed.recomputes, 1);
        assert!(first.is_some(), "a running row in view has a deadline");
        // Not dirty, not fired: the cached value, no recompute, however often it is asked.
        for ms in [150_u64, 300, 600, 900] {
            let now = origin + Duration::from_millis(ms);
            let again = feed.refresh(&s, &input(Duration::from_millis(ms)), false, origin, now);
            assert_eq!(again, first);
        }
        assert_eq!(feed.recomputes, 1);
        // The deadline passes: one recompute, a later deadline.
        let fired = first.expect("deadline");
        let next = feed.refresh(
            &s,
            &input(fired.duration_since(origin)),
            false,
            origin,
            fired,
        );
        assert_eq!(feed.recomputes, 2);
        assert!(next.is_some_and(|t| t > fired));
    }

    #[test]
    fn a_hotkey_window_reads_the_sidebar_as_never() {
        let config = SidebarConfig {
            mode: Mode::Always,
            ..SidebarConfig::default()
        };
        assert_eq!(effective_config(config, true).mode, Mode::Never);
        assert_eq!(effective_config(config, false).mode, Mode::Always);
    }

    #[test]
    fn the_next_deadline_is_never_asked_from_app_next_deadline() {
        // A hook-guard style check on the source: App::next_deadline reads the cached Win value.
        let src = include_str!("../app.rs");
        let start = src
            .find("fn next_deadline(&self)")
            .expect("App::next_deadline exists");
        let body = &src[start..];
        let end = body[1..].find("\n    fn ").map_or(body.len(), |e| e + 1);
        let body = &body[..end];
        assert!(!body.contains("Sidebar::next_deadline"));
        assert!(!body.contains(".next_deadline("));
        assert!(body.contains("Win::sidebar_deadline"));
    }

    /// A rebuilt sidebar as `Model::replace_window` derives it: the same tabs, no key and no
    /// visible state.
    fn rebuilt_after_replace() -> Sidebar {
        let mut s = Sidebar::new();
        s.apply(Command::AddSpace {
            cwd: None,
            tab: TabRef::new(1),
            pane: PaneRef::new(1),
        })
        .expect("first space");
        s
    }

    /// A restore-style replace loses key and visible; the sync sequence sent after the swap
    /// (`Win::sidebar_sync_window`: key, then visible) brings both back, so the window is seen
    /// and its running time is shown again.
    #[test]
    fn key_and_visible_survive_a_restore_style_replace() {
        let mut feed = SidebarFeed::default();
        let before = one_pane(true);
        assert!(before.window_seen());

        let mut after = rebuilt_after_replace();
        assert!(
            !after.window_seen(),
            "the swap starts not key and not visible"
        );
        feed.apply(&mut after, Command::SetWindowKey(true));
        feed.apply(&mut after, Command::SetWindowVisible(true));
        assert!(
            after.window_seen(),
            "key and visible are sent again after the swap"
        );

        // The rollback path puts the old sidebar back; sending the state again changes nothing.
        let mut rolled_back = before;
        assert!(!feed.apply(&mut rolled_back, Command::SetWindowKey(true)));
        assert!(!feed.apply(&mut rolled_back, Command::SetWindowVisible(true)));
        assert!(rolled_back.window_seen());
    }

    /// H1 (D-SB-al): a pane wake-up of an occluded window that is not rendered takes the gated
    /// feed and requests no frame; a drawn window (visible, or `--render-occluded`) requests one.
    #[test]
    fn a_wakeup_of_an_occluded_window_feeds_the_sidebar_and_draws_nothing() {
        assert_eq!(wake_step(true, false), WakeStep::OccludedFeed);
        assert_eq!(
            wake_step(true, true),
            WakeStep::Draw,
            "--render-occluded draws"
        );
        assert_eq!(wake_step(false, false), WakeStep::Draw);
        assert_eq!(wake_step(false, true), WakeStep::Draw);
    }

    /// M3 (D-SB-s): with `--bench-hidden` the window stays visible and key, so a later focus
    /// loss or occlusion does not override it; without it both follow the reports.
    #[test]
    fn bench_hidden_stays_visible_and_key_against_later_reports() {
        let mut bench = SidebarFeed::new(true);
        let mut s = one_pane(false);
        bench.window_key(&mut s, false);
        bench.window_visible(&mut s, false);
        assert!(s.window_seen(), "bench-hidden is key and visible");

        let mut plain = SidebarFeed::new(false);
        let mut t = one_pane(false);
        plain.window_key(&mut t, false);
        plain.window_visible(&mut t, true);
        assert!(!t.window_seen(), "a window that is not key is not seen");
    }

    /// L4: the key state a restore re-sends is the one the OS reported. A window that never
    /// got `Focused` is not key after the sidebar is rebuilt.
    #[test]
    fn restore_does_not_report_key_for_a_window_that_never_got_focus() {
        let mut feed = SidebarFeed::new(false);
        assert!(!feed.key_reported, "no Focused event yet");
        let mut rebuilt = rebuilt_after_replace();
        feed.window_key(&mut rebuilt, feed.key_reported);
        feed.window_visible(&mut rebuilt, true);
        assert!(!rebuilt.window_seen());

        feed.window_key(&mut rebuilt, true);
        assert!(
            rebuilt.window_seen(),
            "a reported focus is kept after a restore"
        );
    }

    /// M2: a structure change recomputes the cached deadline, once; without a change nothing is
    /// recomputed.
    #[test]
    fn a_second_space_recomputes_the_cached_deadline_once() {
        let origin = Instant::now();
        let config = SidebarConfig {
            mode: inkterm_workspace::config::Mode::Always,
            detail: Detail::Standard,
            elapsed: true,
            ..SidebarConfig::default()
        };
        let input = |now: Duration| ViewInput {
            config: &config,
            window_w: 1200.0,
            content_h: 800.0,
            cell_h: 16.0,
            cell_w: 8.0,
            waiting: 0,
            title_inset: 28.0,
            pane_area_min_w: 400.0,
            narrow: None,
            scroll: 0.0,
            now,
        };
        let mut feed = SidebarFeed::default();
        let mut s = one_pane(true);
        s.apply(Command::Status {
            pane: pane(),
            event: Event::CommandRunning { running: true },
            now: at(0),
        })
        .expect("running");
        feed.mark_dirty();
        assert!(
            feed.refresh(
                &s,
                &input(Duration::from_millis(100)),
                false,
                origin,
                origin
            )
            .is_some()
        );
        let before = feed.recomputes;

        s.apply(Command::AddSpace {
            cwd: None,
            tab: TabRef::new(2),
            pane: PaneRef::new(2),
        })
        .expect("second space");
        assert!(feed.model_moved(1), "the model revision moved");
        assert!(!feed.model_moved(1), "the same revision asks for nothing");
        feed.refresh(
            &s,
            &input(Duration::from_millis(200)),
            false,
            origin,
            origin + Duration::from_millis(200),
        );
        assert_eq!(feed.recomputes, before + 1, "one recompute for the change");
        feed.refresh(
            &s,
            &input(Duration::from_millis(300)),
            false,
            origin,
            origin + Duration::from_millis(300),
        );
        assert_eq!(feed.recomputes, before + 1, "no change, no recompute");
    }

    /// M2: closing the running pane clears the cached deadline that it set.
    #[test]
    fn closing_a_running_pane_clears_the_cached_deadline() {
        let origin = Instant::now();
        let config = SidebarConfig {
            mode: inkterm_workspace::config::Mode::Always,
            detail: Detail::Standard,
            elapsed: true,
            ..SidebarConfig::default()
        };
        let input = |now: Duration| ViewInput {
            config: &config,
            window_w: 1200.0,
            content_h: 800.0,
            cell_h: 16.0,
            cell_w: 8.0,
            waiting: 0,
            title_inset: 28.0,
            pane_area_min_w: 400.0,
            narrow: None,
            scroll: 0.0,
            now,
        };
        let mut feed = SidebarFeed::default();
        let mut s = one_pane(true);
        s.apply(Command::AddPane {
            tab: TabRef::new(1),
            pane: PaneRef::new(2),
        })
        .expect("second pane");
        s.apply(Command::SetExpanded {
            target: inkterm_workspace::RowTarget::Tab(TabRef::new(1)),
            expanded: true,
        })
        .expect("expand");
        s.apply(Command::Status {
            pane: pane(),
            event: Event::CommandRunning { running: true },
            now: at(0),
        })
        .expect("running");
        feed.mark_dirty();
        assert!(
            feed.refresh(
                &s,
                &input(Duration::from_millis(100)),
                false,
                origin,
                origin
            )
            .is_some()
        );

        s.apply(Command::RemovePane(pane()))
            .expect("close the running pane");
        assert!(feed.model_moved(1));
        assert_eq!(
            feed.refresh(
                &s,
                &input(Duration::from_millis(200)),
                false,
                origin,
                origin + Duration::from_millis(200)
            ),
            None,
            "the cached deadline is cleared"
        );
    }
}
