//! The panes of a window: the per-pane store [`Panes`] (one [`Slot`] per `PaneId`), focus, and
//! the workspace operations (tabs, splits, closes) behind the actions of [`crate::act`].
//!
//! Per-pane code names its pane (refactor step 5): a method that works on one pane takes the
//! pane's id as `pn` and reads it with `self.panes.at(pn)`. Keyboard, IME and menu actions
//! pass the **active** pane (`self.panes.active_id()`, the pane with the keys); drawing, the
//! event path and pointer routing pass the pane they work on. No pane is moved to be used.

use super::{Win, terminal_config};
use crate::close::{self, ProcTable, Scope};
use crate::hosts::Start;
use crate::layout::geom::Direction;
use crate::layout::model::{Relayout, SplitRefused, inherit_cwd};
use crate::layout::session::{PaneState, WindowState};
use crate::layout::space::{PaneDrop, TabNav};
use crate::layout::tab::{Tab, TabId};
use crate::layout::tree::PaneId;
use crate::layout::window::{Closed, StoredWindow, WindowId as LayoutWindowId};
use crate::pane::Pane;
use inkterm_core::sidebar::drop::{Dragged, DropTarget};
use inkterm_macos::macos;
use inkterm_render::model::blink::{BlinkConfig, CursorBlink};
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::lamp::LightState;
use inkterm_render::skin::Skin;
use inkterm_render::window::PaneId as RPaneId;
use inkterm_term::{PtyOptions, TermSize};
use inkterm_workspace::{PaneRef, PaneStatus};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How often the fallback title of a focused pane without OSC 133 marks is looked at again.
const TITLE_POLL: Duration = Duration::from_secs(1);
/// How long after its shell started a new pane's label is read even without output (TS-5).
const TITLE_FIRST: Duration = Duration::from_millis(300);
/// Step of the overlay scrollbar fade (B-013): about 60 frames per second.
const SCROLLBAR_FRAME: Duration = Duration::from_millis(16);

/// The renderer's id of a layout pane.
pub(crate) fn rid(id: PaneId) -> RPaneId {
    RPaneId(u32::try_from(id.0).unwrap_or(u32::MAX))
}

/// The state of one pane of a window: the pane, its geometry and its skin.
pub(crate) struct Slot {
    pub(crate) pane: Pane,
    pub(crate) geo: Geometry,
    pub(crate) skin: Skin,
}

/// A tab taken out of a window on its way to another one (B-009): the tab, the window index it
/// left, the sidebar statuses of its panes and their slots (PTY, renderer state, geometry).
pub(crate) struct Taken {
    pub(crate) tab: Tab,
    pub(crate) index: usize,
    pub(crate) statuses: Vec<(PaneRef, PaneStatus)>,
    pub(crate) slots: Vec<(PaneId, Slot)>,
}

/// A window opened by a tab move (B-009, tear-off): its first tab is `taken`, its frame starts
/// at `position`. No shell is spawned: the tab's panes keep their processes.
pub(crate) struct Adopted {
    pub(crate) position: winit::dpi::PhysicalPosition<i32>,
    pub(crate) taken: Taken,
}

/// An inert pane for a window that gave away its only pane (B-009): a headless terminal, with no
/// child process and no thread, so dropping it ends nothing.
fn tombstone_pane() -> Pane {
    Pane::new(
        inkterm_term::Terminal::headless(
            inkterm_term::TermSize::new(1, 1),
            inkterm_term::TerminalConfig::default(),
        ),
        CursorBlink::new(BlinkConfig::default(), Instant::now()),
        inkterm_term::LinkPolicy {
            schemes: Vec::new(),
            local_hosts: Vec::new(),
            detect_urls: false,
        },
    )
}

/// Removes and returns the slot of pane `id` from `slots`.
pub(crate) fn take_slot(slots: &mut Vec<(PaneId, Slot)>, id: PaneId) -> Option<Slot> {
    let at = slots.iter().position(|(p, _)| *p == id)?;
    Some(slots.remove(at).1)
}

/// When a new pane's label is read early (TS-5): its first output, else [`TITLE_FIRST`] after
/// its shell started, whichever comes first.
fn title_at(started: Instant, first_output: Option<Instant>) -> Instant {
    first_output.unwrap_or(started + TITLE_FIRST)
}

/// Whether a new pane's label is read at `now` (TS-5).
fn title_due(started: Instant, first_output: Option<Instant>, now: Instant) -> bool {
    now >= title_at(started, first_output)
}

/// Gives every pane of a moved tab the profile of the window it came from (SS-5): the pane
/// keeps the profile it was created with, and the target window's other panes keep theirs.
fn carry_profile(slots: &mut [(PaneId, Slot)], profile: Option<&str>) {
    for (_, slot) in slots.iter_mut() {
        slot.pane.profile = profile.map(str::to_owned);
    }
}

/// What a pane is saved as (SS-5): the profile it was created with, its folder and its name.
fn pane_state(p: &Pane, hosts: &[String]) -> PaneState {
    PaneState {
        profile: p.profile.clone(),
        cwd: crate::session_glue::pane_cwd(&p.term, hosts),
        name: p.name.clone(),
        key: p.remote.as_ref().map(inkterm_mux::remote::RemotePane::key),
        host: p.host.as_ref().map(|h| h.id.clone()),
        connect: p.host.as_ref().and_then(|h| h.nonce.clone()),
    }
}

/// The panes of one window, each with its geometry and skin, keyed by [`PaneId`] (refactor
/// step 5). One of them is the **active** pane: the pane with the keys, the one keyboard, IME
/// and menu actions work on; it follows the model's focused pane (`Win::settle_focus`). No
/// pane is moved to be used: code names the pane it works on and reads its slot here.
pub(crate) struct Panes {
    /// Id of the active pane; always one of `slots`.
    active: PaneId,
    /// Every pane of the window, in the order they joined it.
    slots: Vec<(PaneId, Slot)>,
    /// An inert slot (a tombstone pane) that [`Panes::at`] and [`Panes::at_mut`] hand out for
    /// an id this window does not hold, so that they never fail. Reaching it is a bug.
    void: Slot,
}

impl Panes {
    /// A store whose only pane, `active`, is the active one.
    pub(crate) fn new(active: PaneId, slot: Slot) -> Self {
        let void = Slot {
            pane: tombstone_pane(),
            geo: slot.geo,
            skin: Skin::new(),
        };
        Self {
            active,
            slots: vec![(active, slot)],
            void,
        }
    }

    pub(crate) fn active_id(&self) -> PaneId {
        self.active
    }

    pub(crate) fn has(&self, id: PaneId) -> bool {
        self.slots.iter().any(|(p, _)| *p == id)
    }

    pub(crate) fn get(&self, id: PaneId) -> Option<&Slot> {
        self.slots.iter().find(|(p, _)| *p == id).map(|(_, s)| s)
    }

    pub(crate) fn get_mut(&mut self, id: PaneId) -> Option<&mut Slot> {
        self.slots
            .iter_mut()
            .find(|(p, _)| *p == id)
            .map(|(_, s)| s)
    }

    /// The slot of pane `id`, which the caller knows this window holds.
    pub(crate) fn at(&self, id: PaneId) -> &Slot {
        debug_assert!(self.has(id), "pane {} is not in this window", id.0);
        self.get(id).unwrap_or(&self.void)
    }

    /// The slot of pane `id`, which the caller knows this window holds.
    pub(crate) fn at_mut(&mut self, id: PaneId) -> &mut Slot {
        debug_assert!(self.has(id), "pane {} is not in this window", id.0);
        if let Some(at) = self.slots.iter().position(|(p, _)| *p == id) {
            &mut self.slots[at].1
        } else {
            &mut self.void
        }
    }

    pub(crate) fn active(&self) -> &Slot {
        self.at(self.active)
    }

    pub(crate) fn active_mut(&mut self) -> &mut Slot {
        self.at_mut(self.active)
    }

    /// Makes pane `id` the active one; nothing changes when this window does not hold it.
    pub(crate) fn activate(&mut self, id: PaneId) {
        if self.has(id) {
            self.active = id;
        }
    }

    /// Adds pane `id`. An id already held gets the new slot (ids never repeat, so that does
    /// not happen).
    pub(crate) fn insert(&mut self, id: PaneId, slot: Slot) {
        if let Some(old) = self.get_mut(id) {
            *old = slot;
        } else {
            self.slots.push((id, slot));
        }
    }

    /// Takes pane `id` out. The active pane stays (`None`), and so does an id not held.
    pub(crate) fn remove(&mut self, id: PaneId) -> Option<Slot> {
        if id == self.active {
            return None;
        }
        let at = self.slots.iter().position(|(p, _)| *p == id)?;
        Some(self.slots.remove(at).1)
    }

    /// Puts `slot` in the active pane's place under the same id and returns what was there
    /// (a window that gives away or takes back its only tab, B-009).
    pub(crate) fn swap_active(&mut self, slot: Slot) -> Slot {
        std::mem::replace(self.active_mut(), slot)
    }

    /// Every slot with its id, the active pane first.
    pub(crate) fn each(&self) -> impl Iterator<Item = (PaneId, &Slot)> {
        let active = self.active;
        self.slots
            .iter()
            .filter(move |(p, _)| *p == active)
            .chain(self.slots.iter().filter(move |(p, _)| *p != active))
            .map(|(p, s)| (*p, s))
    }

    /// Every slot with its id, in no particular order.
    pub(crate) fn each_mut(&mut self) -> impl Iterator<Item = (PaneId, &mut Slot)> {
        self.slots.iter_mut().map(|(p, s)| (*p, s))
    }
}

impl Win {
    /// Every pane of the window, the active one first.
    pub(crate) fn all_panes(&self) -> impl Iterator<Item = &Pane> {
        self.panes.each().map(|(_, s)| &s.pane)
    }

    /// Every pane of the window, in no particular order.
    pub(crate) fn all_panes_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        self.panes.each_mut().map(|(_, s)| &mut s.pane)
    }

    pub(crate) fn has_pane(&self, id: PaneId) -> bool {
        self.panes.has(id)
    }

    pub(crate) fn pane_ref(&self, id: PaneId) -> Option<&Pane> {
        self.panes.get(id).map(|s| &s.pane)
    }

    pub(crate) fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        self.panes.get_mut(id).map(|s| &mut s.pane)
    }

    /// Pane and skin of pane `id`, read only.
    pub(crate) fn slot_view(&self, id: PaneId) -> Option<(&Pane, &Skin)> {
        self.panes.get(id).map(|s| (&s.pane, &s.skin))
    }

    /// Geometry and skin of pane `id`.
    pub(crate) fn slot_geo(&self, id: PaneId) -> Option<(Geometry, &Skin)> {
        self.panes.get(id).map(|s| (s.geo, &s.skin))
    }

    /// Runs `f` on the skin and geometry of every pane (look changes reach all of them).
    pub(crate) fn each_skin(&mut self, mut f: impl FnMut(&mut Skin, &Geometry)) {
        for (_, s) in self.panes.each_mut() {
            f(&mut s.skin, &s.geo);
        }
    }

    /// Pane `pn` is the one with the keys (the window has key status too, and the sidebar
    /// does not hold the keyboard focus, FR-SB-11).
    pub(crate) fn pane_focused(&self, pn: PaneId) -> bool {
        self.focused && pn == self.model.focused() && !self.sidebar_focus_active()
    }

    /// The light the window shows now (the focused pane's, or the focus crossfade).
    pub(crate) fn window_light(&self) -> LightState {
        let eff = self.eff();
        self.pane_focus.light(
            self.panes
                .active()
                .skin
                .light_state(&self.panes.active().geo, &eff),
        )
    }

    /// A pane of this window around a new terminal in `cwd`: the shell, or the connection `start`.
    fn spawn_slot(
        &self,
        id: PaneId,
        cwd: Option<PathBuf>,
        size: TermSize,
        start: Option<&Start>,
    ) -> Result<Slot, String> {
        let o = &self.opts_layout;
        let proxy = self.proxy.clone();
        let wakeup = crate::app::pane_waker(
            move |event| {
                let _ = proxy.send_event(event);
            },
            id,
        );
        let mut env = super::pty_env(o);
        env.extend(start.iter().flat_map(|s| s.env.iter().cloned()));
        let pty = PtyOptions {
            command: start.map_or_else(|| super::test_shell(None), |s| Some(s.command.clone())),
            cwd,
            env,
            pane_id: id.0,
            locale: None,
            inject: if start.is_some() {
                None
            } else {
                super::shell_injection(o)
            },
            night_scheme: o.tuning.night_in_effect(),
            editor_defaults: o.editor_defaults,
        };
        let (term, remote) =
            crate::mux_link::spawn_terminal(size, terminal_config(o), &pty, wakeup)?;
        let mut pane = Pane::new(
            term,
            CursorBlink::new(
                BlinkConfig {
                    enabled: o.cursor_blink,
                    idle_timeout: o.cursor_blink_timeout,
                    half_period: o.blink_half_period,
                    ..BlinkConfig::default()
                },
                Instant::now(),
            ),
            inkterm_term::LinkPolicy {
                local_hosts: macos::host_name().into_iter().collect(),
                schemes: o.link_schemes.clone(),
                detect_urls: o.detect_urls,
            },
        );
        pane.remote = remote;
        // The pane's own profile (SS-5): it keeps this one if its tab moves to another window.
        pane.profile.clone_from(&self.profile);
        if let Some(s) = start {
            pane.host = Some(s.pane.clone());
            pane.name = Some(s.name.clone());
        }
        let mut skin = Skin::new();
        skin.set_focused(self.focused);
        Ok(Slot {
            pane,
            geo: self.panes.active().geo,
            skin,
        })
    }

    /// Working directory a new tab or split starts in (`window.new_tab_cwd`): the home folder,
    /// or the focused pane's OSC 7 report, else the cwd of its foreground process
    /// (`proc_pidinfo`, FR-PTY-6), else the home folder.
    pub(crate) fn inherited_cwd(&self) -> Option<PathBuf> {
        let home = || {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|h| h.is_absolute())
        };
        if self.opts_layout.new_tab_home {
            return home();
        }
        let hosts: Vec<String> = macos::host_name().into_iter().collect();
        let reported = self.panes.active().pane.term.cwd();
        if reported.is_none()
            && let Some(dir) = crate::session_glue::process_cwd(&self.panes.active().pane.term)
            && dir.is_dir()
        {
            return Some(dir);
        }
        inherit_cwd(reported, &hosts)
    }

    /// Moves the keys to the model's focused pane after a change of the model. `prev` is the
    /// pane that had them, `shown` the light shown before the change.
    fn settle_focus(&mut self, prev: PaneId, shown: LightState) {
        let new = self.model.focused();
        self.panes.activate(new);
        if prev == new {
            return;
        }
        if self.panes.has(prev) {
            self.end_carry(prev);
            let pane = &mut self.panes.at_mut(prev).pane;
            pane.term.focus_changed(false);
            pane.snapshot_due = true;
            self.set_drawn_cursor(prev);
        }
        let eff = self.eff();
        self.panes.active().pane.term.focus_changed(self.focused);
        self.panes.active_mut().pane.snapshot_due = true;
        self.panes.active_mut().pane.lamp_reset = true;
        self.panes.active_mut().pane.reconvert = true;
        self.set_drawn_cursor(self.panes.active_id());
        self.pane_focus.set_focused(rid(new), Some(shown), &eff);
        self.refresh_title(self.panes.active_id());
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// The title poll (B-002): while this window is focused and its focused pane shows no OSC 0/2
    /// title and has no OSC 133 mark, the fallback title is recomputed once a second. A changed
    /// title asks for one frame; an unchanged one draws nothing.
    pub(crate) fn poll_title(&mut self, now: Instant) {
        self.poll_new_titles(now);
        let Some(due) = self.focused_title_due() else {
            return;
        };
        if now < due {
            return;
        }
        self.title_poll_at = now + TITLE_POLL;
        let before = self.panes.active().pane.auto_title.clone();
        self.refresh_title(self.panes.active_id());
        if self.panes.active().pane.auto_title != before {
            self.sidebar_paint.mark_dirty();
            self.force_frame = true;
            self.window.request_redraw();
        }
    }

    /// TS-5: a pane whose shell has just started reads its label once more, on its first output
    /// or [`TITLE_FIRST`] after the spawn, whichever comes first, in a tab behind too.
    fn poll_new_titles(&mut self, now: Instant) {
        let due: Vec<PaneId> = self
            .panes
            .each()
            .filter(|(_, s)| {
                let p = &s.pane;
                !p.title_read && title_due(p.started, p.first_output, now)
            })
            .map(|(id, _)| id)
            .collect();
        let mut changed = false;
        for id in due {
            let p = &mut self.panes.at_mut(id).pane;
            p.title_read = true;
            p.first_output = None;
            let before = p.auto_title.clone();
            self.refresh_title(id);
            changed |= self.panes.at(id).pane.auto_title != before;
        }
        if changed {
            self.sidebar_paint.mark_dirty();
            self.force_frame = true;
            self.window.request_redraw();
        }
    }

    /// Overlay scrollbar tick (B-013): notes each pane's scroll (a change of its display offset)
    /// and its opacity. `true` when a visible pane's opacity changed, so a frame is requested;
    /// an unchanged opacity draws nothing.
    pub(crate) fn scrollbar_tick(&mut self, now: Instant) -> bool {
        // Only the panes on screen: a hidden pane draws no track, and its offset is read again
        // when it is shown.
        let visible = self.visible_panes();
        let mut changed = false;
        for id in visible.iter().copied() {
            let Some(p) = self.pane_mut(id) else { continue };
            let Some(offset) = p.term.try_display_offset() else {
                continue;
            };
            if offset != p.scroll_offset {
                p.scroll_offset = offset;
                p.scrolled_at = Some(now);
            }
            let since = p
                .scrolled_at
                .map(|t| now.saturating_duration_since(t).as_secs_f64() * 1000.0);
            let alpha = inkterm_render::mark::scrollbar_alpha(offset, since);
            if (alpha - p.track_alpha).abs() > 1e-4 {
                p.track_alpha = alpha;
                changed |= visible.contains(&id);
            }
        }
        if changed {
            self.force_frame = true;
            self.window.request_redraw();
        }
        changed
    }

    /// When the overlay scrollbar next changes: the end of the hold of a pane scrolled back to
    /// the live view, then one step per fade frame. `None` when nothing is shown or fading.
    pub(crate) fn scrollbar_deadline(&self, now: Instant) -> Option<Instant> {
        self.visible_panes()
            .into_iter()
            .filter_map(|id| self.pane_ref(id))
            .filter(|p| p.scroll_offset == 0)
            .filter_map(|p| {
                let at = p.scrolled_at?;
                let since = now.saturating_duration_since(at).as_secs_f64() * 1000.0;
                if since < inkterm_render::mark::SCROLLBAR_HOLD_MS {
                    Some(
                        at + Duration::from_secs_f64(
                            inkterm_render::mark::SCROLLBAR_HOLD_MS / 1000.0,
                        ),
                    )
                } else if since
                    < inkterm_render::mark::SCROLLBAR_HOLD_MS
                        + inkterm_render::mark::SCROLLBAR_FADE_MS
                {
                    Some(now + SCROLLBAR_FRAME)
                } else {
                    None
                }
            })
            .min()
    }

    /// The overlay scrollbars of the visible panes (B-013), at their last ticked opacity.
    pub(crate) fn scrollbar_chrome(&self, ch: &mut inkterm_render::window::Chrome) {
        for id in self.visible_panes() {
            let (Some(p), Some((geo, _))) = (self.pane_ref(id), self.slot_geo(id)) else {
                continue;
            };
            let track = inkterm_render::mark::scrollbar_track(
                geo.sheet.x1,
                geo.grid_y,
                geo.rows as f32 * geo.cell_h,
                geo.scale,
            );
            inkterm_render::chrome::scrollbar(ch, track, p.track_alpha);
        }
    }

    /// When the next title poll is due, if this window needs one (for the event loop wait): the
    /// early read of a new pane (TS-5) or the focused pane's one-second poll.
    pub(crate) fn title_poll_due(&self) -> Option<Instant> {
        let early = self
            .panes
            .each()
            .filter(|(_, s)| !s.pane.title_read)
            .map(|(_, s)| title_at(s.pane.started, s.pane.first_output))
            .min();
        match (early, self.focused_title_due()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// When the focused pane's one-second title poll is next due, if this window needs one.
    fn focused_title_due(&self) -> Option<Instant> {
        (self.focused
            && self.panes.active().pane.title.is_none()
            && !self.panes.active().pane.shell_marks_seen)
            .then_some(self.title_poll_at)
    }

    /// The window title follows the focused pane (OSC 0/2, else the fallback of D-FIX-13:
    /// `<foreground process> — <cwd basename>`, the process alone when the folder is unknown,
    /// `DEFAULT_TITLE` when the process is). Called on OSC 7, focus change and tab rename.
    pub(crate) fn refresh_title(&mut self, pn: PaneId) {
        let term = &self.panes.at(pn).pane.term;
        let process = term
            .foreground_job()
            .or_else(|| term.child_pid())
            .and_then(macos::process_name);
        let hosts: Vec<String> = macos::host_name().into_iter().collect();
        let folder = crate::session_glue::pane_cwd(term, &hosts).and_then(|p| {
            std::path::Path::new(&p)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        });
        self.panes.at_mut(pn).pane.auto_title = match (process, folder) {
            (Some(p), Some(f)) => crate::convert::sanitize_title(&format!("{p} \u{2014} {f}")),
            (Some(p), None) => crate::convert::sanitize_title(&p),
            (None, _) => super::DEFAULT_TITLE.to_owned(),
        };
        self.sync_window_title();
    }

    /// Applies a relayout: geometry and skin of every visible pane, PTY sizes.
    fn apply_relayout(&mut self, r: &Relayout) {
        self.sync_title_text();
        let eff = self.eff();
        for pg in &r.geos {
            let geo = pg.geo;
            let id = rid(pg.id);
            let Some(slot) = self.panes.get_mut(pg.id) else {
                continue;
            };
            let changed = slot.geo != geo || slot.pane.fresh_layout;
            slot.pane.fresh_layout = false;
            if std::mem::take(&mut slot.pane.hidden) {
                slot.pane.reconvert = true;
                slot.pane.snapshot_due = true;
                slot.pane.lamp_reset = true;
            }
            slot.geo = geo;
            self.renderer.add_pane(id).set_layout(&geo);
            if changed {
                slot.skin.set_layout(&geo, &eff);
                slot.pane.snapshot_due = true;
                // The grid was reflowed: place the lamp from the fresh snapshot.
                slot.pane.lamp_reset = true;
                self.set_drawn_cursor(pg.id);
            }
        }
        for (id, (cols, rows, cw, ch)) in &r.resize {
            if let Some(p) = self.pane_ref(*id) {
                // FR-PTY-3: rows, columns and pixel size reach the PTY on every change.
                p.term.resize(TermSize {
                    rows: *rows,
                    cols: *cols,
                    cell_width: *cw,
                    cell_height: *ch,
                });
                tracing::debug!(cols, rows, pane = id.0, "resize");
            }
        }
        // Tab switch, zoom, split, close: hooks and live falls follow what is drawn.
        self.fall_sync();
    }

    /// Lays every tab out from the window size and returns what changed (not yet applied).
    fn layout_now(&mut self) -> Relayout {
        let m = self.renderer.cell_metrics();
        let scale = f64::from(self.window.scale_factor() as f32);
        self.model.metrics.scale = scale;
        self.model.metrics.width_px = self.config.width;
        self.model.metrics.height_px = self.config.height;
        self.model.metrics.cell_w = m.cell_w;
        self.model.metrics.cell_h = m.cell_h;
        self.model.metrics.desk_margin_pt = f64::from(self.opts_layout.desk_margin);
        let fixture = self.eff().bottom;
        self.laid_out_fixture = fixture;
        let opts = super::layout_opts(&self.opts_layout, self.font_size, fixture);
        self.model.relayout(opts)
    }

    /// Lays the tabs out and applies it.
    pub(crate) fn relayout_panes(&mut self) {
        #[cfg(feature = "e2e-hooks")]
        super::perf_counts::bump(&super::perf_counts::RELAYOUT);
        let r = self.layout_now();
        self.apply_relayout(&r);
        self.mark_sync(self.panes.active_id());
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Lays out with the new pane `id` in the model and spawns its child at the size its
    /// rectangle gives (no start-up resize, so the shell never draws at a wrong size).
    /// Returns the layout to apply once the slot is inserted.
    fn spawn_laid_out(
        &mut self,
        id: PaneId,
        cwd: Option<PathBuf>,
        start: Option<&Start>,
    ) -> Result<(Slot, Relayout), String> {
        let mut r = self.layout_now();
        let size = r
            .resize
            .iter()
            .find(|(p, _)| *p == id)
            .map(|(_, (cols, rows, cw, ch))| TermSize {
                rows: *rows,
                cols: *cols,
                cell_width: *cw,
                cell_height: *ch,
            })
            .ok_or_else(|| "the new pane has no room".to_owned())?;
        let slot = self.spawn_slot(id, cwd, size, start)?;
        r.resize.retain(|(p, _)| *p != id);
        Ok((slot, r))
    }

    /// Starts the connection `start` in the place of the ended pane `id`: same size, profile and
    /// name.
    pub(super) fn respawn_host(&mut self, id: PaneId, start: &Start) -> Result<(), String> {
        let old = &self.panes.at(id).pane;
        let (size, profile, name) = (old.term.size(), old.profile.clone(), old.name.clone());
        let mut slot = self.spawn_slot(id, None, size, Some(start))?;
        slot.pane.profile = profile;
        slot.pane.name = name;
        if let Some(remote) = &self.panes.at(id).pane.remote {
            remote.kill();
        }
        self.panes.insert(id, slot);
        self.relayout_panes();
        self.subscribe_shown();
        self.force_frame = true;
        self.window.request_redraw();
        Ok(())
    }

    pub(crate) fn insert_slot(&mut self, id: PaneId, slot: Slot) {
        self.renderer.add_pane(rid(id));
        self.panes.insert(id, slot);
    }

    fn drop_pane(&mut self, id: PaneId) {
        // A closed remote pane ends in the server too (explicit close path, D-SS-74.18).
        if let Some(mut slot) = self.panes.remove(id) {
            if let Some(remote) = &slot.pane.remote {
                remote.kill();
            }
            if let Some(host) = &mut slot.pane.host {
                self.hosts.end(host);
            }
        }
        self.release_pane(id);
    }

    /// Ends every remote pane of this window in the server (the window is closed, not the app
    /// quit: a quit detaches).
    pub(crate) fn kill_remote_panes(&mut self) {
        let hosts = std::rc::Rc::clone(&self.hosts);
        for pane in self.all_panes_mut() {
            if let Some(remote) = &pane.remote {
                remote.kill();
            }
            if let Some(host) = &mut pane.host {
                hosts.end(host);
            }
        }
    }

    /// Drops the window's state of pane `id` that leaves this window (its content, fall, size,
    /// ink-map queue, capture and hover). The pane's slot is the caller's to keep or drop.
    fn release_pane(&mut self, id: PaneId) {
        self.fall.end_pane(rid(id).0);
        self.renderer.remove_pane(rid(id));
        self.model.forget(id);
        self.map_queue.retain(|p| *p != id);
        if self.capture == Some(id) {
            self.capture = None;
        }
        if self.hover_pane == Some(id) {
            self.hover_pane = None;
        }
    }

    /// Takes tab `tab` out of this window, with its slots and the sidebar statuses of its panes
    /// (B-009, D-SB-z). The PTYs are not touched. Refused, with nothing changed, when the tab is
    /// unknown or it is the window's only tab (the window would close; see the notice).
    pub(crate) fn take_tab(&mut self, tab: TabId) -> Result<Taken, SplitRefused> {
        let panes = self
            .model
            .tab(tab)
            .map(Tab::panes)
            .ok_or(SplitRefused::TooSmall)?;
        let index = self.model.index_of(tab).ok_or(SplitRefused::TooSmall)?;
        // An open rename of the moved tab would name a tab that is no longer here.
        if self.tab_rename.as_ref().is_some_and(|r| r.tab == tab) {
            self.cancel_tab_rename();
        }
        let statuses = self.model.tab_statuses(tab);
        let shown = self.window_light();
        let prev = self.model.focused();
        let Some(moved) = self.model.detach_tab(tab) else {
            return Err(SplitRefused::TooSmall);
        };
        let emptied = self.model.tab_count() == 0;
        let mut slots = Vec::with_capacity(panes.len());
        if emptied {
            // The window's only tab left. The store always has an active pane, so a tombstone
            // (a headless pane: no child, no thread) takes its place; the window closes after
            // the move and the tombstone is dropped with it, so no PTY is ended here.
            let geo = self.panes.active().geo;
            let taken = self.panes.swap_active(Slot {
                pane: tombstone_pane(),
                geo,
                skin: Skin::new(),
            });
            slots.push((self.panes.active_id(), taken));
        } else {
            // The active pane must stay here: a survivor becomes the active pane before the
            // moved slots are taken.
            let new = self.model.focused();
            if panes.contains(&self.panes.active_id()) {
                self.panes.activate(new);
            }
        }
        for id in &panes {
            if let Some(slot) = self.panes.remove(*id) {
                slots.push((*id, slot));
            }
            self.release_pane(*id);
        }
        if !emptied {
            self.settle_focus(prev, shown);
            self.relayout_panes();
            self.sidebar_model_moved(Instant::now());
        }
        Ok(Taken {
            tab: moved,
            index,
            statuses,
            slots,
        })
    }

    /// Adds a tab taken from another window at window index `index`, with its slots (B-009).
    /// The window's shown tab stays shown (D-SB-g). Refused, with nothing changed, when this
    /// window has no room; the taken tab comes back in the error.
    pub(crate) fn receive_tab(
        &mut self,
        taken: Taken,
        index: usize,
    ) -> Result<(), (SplitRefused, Box<Taken>)> {
        let Taken {
            tab,
            index: from,
            statuses,
            slots,
        } = taken;
        if let Err((e, tab)) = self.model.receive_tab(tab, index, &statuses) {
            return Err((
                e,
                Box::new(Taken {
                    tab: *tab,
                    index: from,
                    statuses,
                    slots,
                }),
            ));
        }
        self.end_carry(self.panes.active_id());
        for (id, mut slot) in slots {
            slot.pane.snapshot_due = true;
            slot.pane.reconvert = true;
            // Only the shown pane of a window holds the focus; the moved panes never do here.
            slot.pane.term.focus_changed(false);
            self.insert_slot(id, slot);
        }
        self.relayout_panes();
        self.sidebar_model_moved(Instant::now());
        self.force_frame = true;
        self.window.request_redraw();
        Ok(())
    }

    /// Puts a tab taken out of this window back at its index and shows it again (after a
    /// refused move, B-009).
    pub(crate) fn restore_tab(&mut self, taken: Taken) {
        if self.model.tab_count() == 0 {
            self.restore_only_tab(taken);
            return;
        }
        let from = taken.index;
        if let Err((e, _)) = self.receive_tab(taken, from) {
            tracing::error!("tab move: cannot restore the tab: {e:?}");
            return;
        }
        self.select_tab(TabNav::Index(from));
    }

    /// Puts back the window's only tab after [`Self::take_tab`] emptied it (a tear-off that
    /// could not open its window): the window is rebuilt from the tab, and the tombstone
    /// pane gives way to the active pane that was taken with it.
    fn restore_only_tab(&mut self, taken: Taken) {
        let Taken {
            tab,
            statuses,
            mut slots,
            ..
        } = taken;
        if let Err(e) = self.model.adopt_window(tab, &statuses) {
            tracing::error!("tab move: cannot restore the only tab: {e}");
            return;
        }
        if let Some(slot) = take_slot(&mut slots, self.panes.active_id()) {
            self.panes.swap_active(slot);
        }
        for (id, slot) in slots {
            self.insert_slot(id, slot);
        }
        self.end_carry(self.panes.active_id());
        self.relayout_panes();
        self.sidebar_model_moved(Instant::now());
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Moves tab `tab` of this window into `to` at window index `index` (B-009, D-SB-z). The
    /// tab's panes keep their processes: slots, PTYs, scrollback, names, statuses and the
    /// profile they were created with move (SS-5). The target's shown tab stays shown. Refused,
    /// with nothing changed, when `to` has no room (a notice in this window); the other refusals
    /// are those of [`Self::take_tab`].
    pub(crate) fn move_tab(
        &mut self,
        tab: TabId,
        to: &mut Win,
        index: usize,
    ) -> Result<(), SplitRefused> {
        let panes = self.model.tab(tab).map_or(0, |t| t.panes().len());
        if let Err(e) = to.model.can_receive_tab(panes) {
            self.show_notice(self.panes.active_id(), &Self::too_many_notice(e));
            return Err(e);
        }
        let mut taken = self.take_tab(tab)?;
        carry_profile(&mut taken.slots, self.profile.as_deref());
        match to.receive_tab(taken, index) {
            Ok(()) => Ok(()),
            Err((e, taken)) => {
                self.restore_tab(*taken);
                Err(e)
            }
        }
    }

    // ---- close confirmations (FR-PTY-5) -------------------------------------------------

    /// The programs running in `panes` (a foreground process other than the shell).
    pub(crate) fn running_programs(&self, panes: &[PaneId]) -> Vec<String> {
        // Session-server panes are asked of the server, all in one `Pane.Procs` (WP-SS7).
        let keys: Vec<u64> = panes
            .iter()
            .filter_map(|p| {
                self.pane_ref(*p)?
                    .remote
                    .as_ref()
                    .map(inkterm_mux::remote::RemotePane::key)
            })
            .collect();
        let remote = if keys.is_empty() {
            std::collections::BTreeMap::new()
        } else {
            crate::mux_link::pane_procs(&keys)
        };
        close::running(&Procs { win: self, remote }, panes)
    }

    /// The server keys of this window's session-server panes that are not held.
    pub(crate) fn remote_keys(&self) -> Vec<u64> {
        self.all_panes()
            .filter(|p| p.hold.is_none())
            .filter_map(|p| p.remote.as_ref().map(inkterm_mux::remote::RemotePane::key))
            .collect()
    }

    /// Starts every server pane of this window again in place after the server went away
    /// (D-SS-5): same pane, size, name and profile, the folder it was in (home when gone),
    /// cold under its old key in the new server, or in the app when there is none; the folder
    /// falls back to the row of `saved` (the new server's document). A pane that
    /// had really ended (held) stays as it is. Returns how many started.
    pub(crate) fn recover_remote_panes(
        &mut self,
        saved: Option<&crate::layout::session::Session>,
    ) -> usize {
        let hosts: Vec<String> = macos::host_name().into_iter().collect();
        let lost: Vec<(PaneId, u64, TermSize, PaneState)> = self
            .panes
            .each()
            .filter(|(_, s)| s.pane.hold.is_none())
            .filter_map(|(id, s)| {
                let key = s.pane.remote.as_ref()?.key();
                Some((id, key, s.pane.term.size(), pane_state(&s.pane, &hosts)))
            })
            .collect();
        let mut started = 0;
        for (id, key, size, state) in lost {
            if state.host.is_some() {
                // A host never connects by itself (FR-HOST-10).
                self.offer_connect(id);
                continue;
            }
            crate::mux_link::plan_cold(key);
            // The GUI's folder (OSC 7), else the one the server saved for the row.
            let folder = state
                .cwd
                .as_deref()
                .or_else(|| saved.and_then(|d| d.row_cwd(key)));
            let cwd = crate::session_glue::restore_cwd(folder);
            match self.spawn_slot(id, cwd, size, None) {
                Ok(mut slot) => {
                    slot.pane.name = state.name;
                    slot.pane.profile = state.profile;
                    self.panes.insert(id, slot);
                    started += 1;
                }
                Err(e) => {
                    tracing::warn!(
                        pane = id.0,
                        "session server: a pane did not start again: {e}"
                    );
                    self.panes.at_mut(id).pane.hold = Some("[session server stopped]".to_owned());
                    self.actor_child_exited(id);
                }
            }
        }
        crate::mux_link::clear_plan();
        if started > 0 {
            self.relayout_panes();
            self.subscribe_shown();
            self.force_frame = true;
            self.window.request_redraw();
        }
        tracing::info!(started, "session server: panes started again");
        started
    }

    /// `(PTY master fd, shell pid)` of every pane that is not held.
    pub(crate) fn pty_list(&self) -> Vec<(i32, u32)> {
        self.all_panes()
            .filter(|p| p.hold.is_none())
            .filter_map(|p| Some((p.term.pty_fd()?, p.term.child_pid()?)))
            .collect()
    }

    /// The programs running anywhere in this window (the Quit dialog adds up the windows).
    pub(crate) fn running_all(&self) -> Vec<String> {
        if !self.opts_layout.confirm_close_running {
            return Vec::new();
        }
        self.running_programs(&self.model.all_panes())
    }

    /// Asks before `panes` close when a program runs in them; `true` closes.
    pub(crate) fn confirm_close(&self, scope: Scope, panes: &[PaneId]) -> bool {
        let enabled = self.opts_layout.confirm_close_running;
        let programs = if enabled {
            self.running_programs(panes)
        } else {
            Vec::new()
        };
        close::confirm(scope, &programs, enabled)
    }

    /// Cmd+W on pane `id`: the dialog names the tab or window when it is the last of it.
    pub(crate) fn confirm_close_pane(&self, id: PaneId) -> bool {
        self.confirm_close(self.model.pane_close_scope(id), &[id])
    }

    /// Close Window / the red button: asks for every pane of the window.
    pub(crate) fn confirm_close_window(&self) -> bool {
        self.confirm_close(Scope::Window, &self.model.all_panes())
    }

    // ---- operations ---------------------------------------------------------------------

    /// Cmd+T: a new tab in the focused pane's directory.
    pub(crate) fn new_tab(&mut self) {
        let cwd = self.inherited_cwd();
        self.new_tab_at(cwd);
    }

    /// A new tab starting in `cwd` (Cmd+T inherits, "New Tab at Folder" names one).
    pub(crate) fn new_tab_at(&mut self, cwd: Option<PathBuf>) {
        self.new_tab_with(cwd, None);
    }

    /// A new tab with the shell, or with the connection `start`. Returns whether it opened.
    pub(super) fn new_tab_with(&mut self, cwd: Option<PathBuf>, start: Option<&Start>) -> bool {
        let shown = self.window_light();
        let prev = self.model.focused();
        let id = match self.model.new_tab() {
            Ok(id) => id,
            Err(e) => {
                self.show_notice(self.panes.active_id(), &Self::too_many_notice(e));
                return false;
            }
        };
        match self.spawn_laid_out(id, cwd, start) {
            Ok((slot, r)) => {
                self.insert_slot(id, slot);
                self.sync_palette();
                self.settle_focus(prev, shown);
                self.apply_relayout(&r);
                self.force_frame = true;
                self.window.request_redraw();
                true
            }
            Err(e) => {
                tracing::error!("new tab: {e}");
                self.model.close_pane(id);
                // The focus settles as it does after a spawn that worked (SK-7, D-BF2-6): the
                // keys and the light go back to the pane that had them.
                self.settle_focus(prev, shown);
                self.relayout_panes();
                self.show_notice(self.panes.active_id(), &format!(" {e} "));
                false
            }
        }
    }

    /// New workspace (header `+`, the context menu, the new-workspace action; D274): a space
    /// after the shown one with one tab and a shell in the focused pane's directory, shown. The
    /// model is asked first, so a full window refuses before any PTY starts; when the shell
    /// cannot start, the empty space is removed again and the old space is shown.
    pub(crate) fn new_workspace(&mut self) {
        let cwd = self.inherited_cwd();
        let shown = self.window_light();
        let prev = self.model.focused();
        let before = self.model.space_id();
        let name = cwd.as_ref().map(|p| p.to_string_lossy().into_owned());
        let id = match self.model.new_space(name) {
            Ok(id) => id,
            Err(e) => {
                self.show_notice(self.panes.active_id(), &Self::too_many_notice(e));
                return;
            }
        };
        self.space_may_have_changed(before);
        match self.spawn_laid_out(id, cwd, None) {
            Ok((slot, r)) => {
                self.insert_slot(id, slot);
                self.sync_palette();
                self.settle_focus(prev, shown);
                self.apply_relayout(&r);
                self.force_frame = true;
                self.window.request_redraw();
            }
            Err(e) => {
                tracing::error!("new workspace: {e}");
                // The pane's tab is its space's only one: closing it removes the space.
                self.model.close_pane(id);
                if let Some(space) = before {
                    self.model.select_space(space);
                }
                self.settle_focus(prev, shown);
                self.relayout_panes();
                self.show_notice(self.panes.active_id(), &format!(" {e} "));
            }
        }
    }

    /// The common end of a sidebar drop that changed the model: drops stale tab-bar state,
    /// follows the focus, converts the shown tab's rows again and lays out.
    fn after_model_move(
        &mut self,
        prev: PaneId,
        shown: LightState,
        space: Option<inkterm_workspace::SpaceId>,
    ) {
        self.cancel_tab_rename();
        self.hover_tab = None;
        self.last_tab_click = None;
        self.tab_drag = None;
        self.space_may_have_changed(space);
        self.settle_focus(prev, shown);
        for id in self.model.active().panes() {
            if let Some(p) = self.pane_mut(id) {
                p.reconvert = true;
                p.snapshot_due = true;
                p.lamp_reset = true;
            }
        }
        self.relayout_panes();
        self.sidebar_paint.mark_dirty();
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Moves workspace `space` to position `to` of the list (FR-SB-10). `false` when nothing
    /// moves.
    #[allow(dead_code, reason = "called by the sidebar input and menus (P7b-2)")]
    pub(crate) fn move_space(&mut self, space: inkterm_workspace::SpaceId, to: usize) -> bool {
        let (shown, prev, before) = (
            self.window_light(),
            self.model.focused(),
            self.model.space_id(),
        );
        if !self.model.move_space(space, to) {
            return false;
        }
        self.after_model_move(prev, shown, before);
        true
    }

    /// Moves tab `tab` to `index` of workspace `space` (FR-SB-10; see
    /// [`crate::layout::model::Model::move_tab_to_space`]). `false` when nothing moves.
    #[allow(dead_code, reason = "called by the sidebar input and menus (P7b-2)")]
    pub(crate) fn move_tab_to_space(
        &mut self,
        tab: TabId,
        space: inkterm_workspace::SpaceId,
        index: usize,
    ) -> bool {
        let (shown, prev, before) = (
            self.window_light(),
            self.model.focused(),
            self.model.space_id(),
        );
        if !self.model.move_tab_to_space(tab, space, index) {
            return false;
        }
        self.after_model_move(prev, shown, before);
        true
    }

    /// Moves pane `pane` into another tab or a new tab (FR-SB-10). A refusal shows the notice
    /// and changes nothing. `false` when nothing moved.
    #[allow(dead_code, reason = "called by the sidebar input and menus (P7b-2)")]
    pub(crate) fn move_pane(&mut self, pane: PaneId, drop: PaneDrop) -> bool {
        let (shown, prev, before) = (
            self.window_light(),
            self.model.focused(),
            self.model.space_id(),
        );
        match self.model.move_pane(pane, drop) {
            Ok(moved) if moved.moved => {
                self.after_model_move(prev, shown, before);
                true
            }
            Ok(_) => false,
            Err(SplitRefused::TooSmall) => {
                self.show_notice(self.panes.active_id(), " the pane is too small to split ");
                false
            }
            Err(e) => {
                self.show_notice(self.panes.active_id(), &Self::too_many_notice(e));
                false
            }
        }
    }

    /// Moves tab `tab` into a new workspace after the shown one, which is shown (the tab
    /// menu's "Move to New Workspace"). No shell starts: the tab keeps its panes. `false`
    /// when nothing moves (the tab is its workspace's only one).
    pub(crate) fn move_tab_to_new_space(&mut self, tab: TabId) -> bool {
        let (shown, prev, before) = (
            self.window_light(),
            self.model.focused(),
            self.model.space_id(),
        );
        if !self.model.move_tab_to_new_space(tab, None) {
            return false;
        }
        self.after_model_move(prev, shown, before);
        true
    }

    /// Carries out a resolved sidebar drop (see [`inkterm_core::sidebar::drop`]).
    pub(crate) fn apply_drop(&mut self, dragged: Dragged, target: DropTarget) -> bool {
        match (dragged, target) {
            (Dragged::Space(space), DropTarget::Space { to }) => self.move_space(space, to),
            (Dragged::Tab(tab), DropTarget::Tab { space, index }) => {
                self.move_tab_to_space(TabId(tab.get()), space, index)
            }
            (Dragged::Pane(pane), DropTarget::PaneIntoTab { tab }) => {
                self.move_pane(PaneId(pane.get()), PaneDrop::IntoTab(TabId(tab.get())))
            }
            (Dragged::Pane(pane), DropTarget::PaneNewTab { space, index }) => {
                self.move_pane(PaneId(pane.get()), PaneDrop::NewTab { space, index })
            }
            _ => false,
        }
    }

    /// The notice for a refused pane: the tab is full, or the window is (D272). `TooSmall` gets
    /// a neutral notice of its own.
    pub(crate) fn too_many_notice(refused: SplitRefused) -> String {
        match refused {
            SplitRefused::TabFull => format!(
                " at most {} panes per tab ",
                inkterm_workspace::space::MAX_PANES_PER_TAB
            ),
            SplitRefused::WindowFull => format!(
                " at most {} panes per window ",
                inkterm_workspace::space::MAX_PANES_PER_WINDOW
            ),
            SplitRefused::TooSmall => " no room for the pane here ".to_string(),
        }
    }

    /// Splits the focused pane toward `dir` (Cmd+D / Cmd+Shift+D); the new pane inherits the
    /// directory and takes the focus.
    pub(crate) fn split(&mut self, dir: Direction) {
        let shown = self.window_light();
        let prev = self.model.focused();
        let cwd = self.inherited_cwd();
        let id = match self.model.split(dir) {
            Ok(id) => id,
            Err(SplitRefused::TooSmall) => {
                self.show_notice(self.panes.active_id(), " the pane is too small to split ");
                return;
            }
            Err(e) => {
                self.show_notice(self.panes.active_id(), &Self::too_many_notice(e));
                return;
            }
        };
        match self.spawn_laid_out(id, cwd, None) {
            Ok((slot, r)) => {
                self.insert_slot(id, slot);
                self.sync_palette();
                self.settle_focus(prev, shown);
                self.apply_relayout(&r);
                self.force_frame = true;
                self.window.request_redraw();
            }
            Err(e) => {
                tracing::error!("split: {e}");
                self.model.close_pane(id);
                self.model.active_tab_mut().map(|t| t.focus(prev));
                self.relayout_panes();
                self.show_notice(self.panes.active_id(), &format!(" {e} "));
            }
        }
    }

    /// Closes the active pane, which shows its exit message (FR-PTY-4): the key press that
    /// ends the hold closes this pane only (D-BF1-1).
    pub(crate) fn close_held_pane(&mut self) {
        let id = self.panes.active_id();
        self.close_pane_id(id);
    }

    /// Closes pane `id`; an emptied tab closes, the window's last tab closes the window
    /// (`close_requested`). Returns what closed.
    pub(crate) fn close_pane_id(&mut self, id: PaneId) -> Option<Closed> {
        if !self.has_pane(id) {
            return None;
        }
        let shown = self.window_light();
        let prev = self.model.focused();
        let tab_panes = self.model.tab_of(id).map(crate::layout::tab::Tab::panes);
        let space = self.model.space_id();
        let closed = self.model.close_pane(id)?;
        self.space_may_have_changed(space);
        self.sidebar_cancel_drags();
        match closed {
            Closed::Window(_) => {
                self.close_requested = true;
                return Some(closed);
            }
            Closed::Pane(_) | Closed::Tab(_) | Closed::Space => {}
        }
        let gone: Vec<PaneId> = match closed {
            Closed::Space => {
                // A closed workspace took its tabs with it: an open rename names none of them.
                self.cancel_tab_rename();
                tab_panes.unwrap_or_default()
            }
            Closed::Tab(tab) => {
                // An open rename of the closed tab would name a tab that is no longer here.
                if self.tab_rename.as_ref().is_some_and(|r| r.tab == tab) {
                    self.cancel_tab_rename();
                }
                tab_panes.unwrap_or_default()
            }
            _ => vec![id],
        };
        // The survivor becomes the active pane before the closed pane's slot is dropped.
        let new = self.model.focused();
        if gone.contains(&self.panes.active_id()) {
            self.panes.activate(new);
        }
        for g in gone {
            self.drop_pane(g);
        }
        self.settle_focus(prev, shown);
        self.relayout_panes();
        Some(closed)
    }

    /// Closes tab `index` (tab bar close button).
    pub(crate) fn close_tab_at(&mut self, index: usize) {
        let Some(tab) = self.model.tab_at(index).map(|t| t.id) else {
            return;
        };
        let panes = self
            .model
            .tab(tab)
            .map(crate::layout::tab::Tab::panes)
            .unwrap_or_default();
        // The window closes with its last tab; the last tab of a space closes the space.
        if !self.confirm_close(self.model.tab_close_scope(tab), &panes) {
            return;
        }
        if self.model.tab_count() == 1 {
            self.close_requested = true;
            return;
        }
        self.close_tab_now(tab);
    }

    /// Closes tab `tab` without asking (the callers confirmed, or the tab is a fresh shell).
    /// The window's only tab is left to the caller (it closes the window).
    pub(crate) fn close_tab_now(&mut self, tab: TabId) {
        if self.model.tab_count() <= 1 {
            return;
        }
        let shown = self.window_light();
        let prev = self.model.focused();
        let Some(panes) = self.model.tab(tab).map(crate::layout::tab::Tab::panes) else {
            return;
        };
        let space = self.model.space_id();
        if self.model.close_tab(tab).is_none() {
            return;
        }
        self.space_may_have_changed(space);
        self.sidebar_cancel_drags();
        // An open rename of the closed tab would name a tab that is no longer here.
        if self.tab_rename.as_ref().is_some_and(|r| r.tab == tab) {
            self.cancel_tab_rename();
        }
        let new = self.model.focused();
        if panes.contains(&self.panes.active_id()) {
            self.panes.activate(new);
        }
        for p in panes {
            self.drop_pane(p);
        }
        self.settle_focus(prev, shown);
        self.relayout_panes();
    }

    /// Drops the tab-bar state that names tabs of the space that was shown (flat indices of
    /// hidden tabs): the drag, the hover, the double-click memory and an open rename. Called
    /// whenever the shown space may have changed.
    pub(crate) fn space_may_have_changed(&mut self, before: Option<inkterm_workspace::SpaceId>) {
        if self.model.space_id() == before {
            return;
        }
        self.tab_drag = None;
        self.hover_tab = None;
        self.last_tab_click = None;
        self.cancel_tab_rename();
        self.sidebar_cancel_drags();
    }

    /// Selects tab `index`.
    pub(crate) fn select_tab(&mut self, nav: TabNav) {
        let shown = self.window_light();
        let prev = self.model.focused();
        let space = self.model.space_id();
        if !self.model.navigate(nav) {
            return;
        }
        self.space_may_have_changed(space);
        self.settle_focus(prev, shown);
        // The tab's panes were not drawn while hidden: convert every row again.
        for id in self.model.active().panes() {
            if let Some(p) = self.pane_mut(id) {
                p.reconvert = true;
                p.snapshot_due = true;
                p.lamp_reset = true;
            }
        }
        self.relayout_panes();
    }

    /// Gives pane `id` of the active tab the focus (click, focus actions).
    pub(crate) fn focus_pane(&mut self, id: PaneId) {
        let shown = self.window_light();
        let prev = self.model.focused();
        let zoomed = self.model.active().is_zoomed();
        if self.model.active_tab_mut().is_some_and(|t| t.focus(id)) {
            self.settle_focus(prev, shown);
            self.relayout_after_zoom(zoomed);
        }
    }

    /// Lays out again when a focus change ended the zoom of the active tab (`Tab::focus`): the
    /// panes the zoom hid are back on screen (bugfix-1 D-BF1-50). `zoomed` is the state before
    /// the change.
    fn relayout_after_zoom(&mut self, zoomed: bool) {
        if zoomed && !self.model.active().is_zoomed() {
            self.relayout_panes();
        }
    }

    /// Runs a focus change of the active tab (`Tab::focus_direction`, `focus_cycle`).
    pub(crate) fn change_focus(
        &mut self,
        f: impl FnOnce(&mut crate::layout::tab::Tab, &crate::layout::tab::Viewport) -> bool,
    ) {
        let vp = self.model.viewport();
        let shown = self.window_light();
        let prev = self.model.focused();
        let zoomed = self.model.active().is_zoomed();
        if self.model.active_tab_mut().is_some_and(|t| f(t, &vp)) {
            self.settle_focus(prev, shown);
            self.relayout_after_zoom(zoomed);
        }
    }

    /// Runs a layout change of the active tab (resize, zoom, equalise) and lays out again.
    pub(crate) fn change_layout(
        &mut self,
        f: impl FnOnce(&mut crate::layout::tab::Tab, &crate::layout::tab::Viewport) -> bool,
    ) {
        let vp = self.model.viewport();
        if self.model.active_tab_mut().is_some_and(|t| f(t, &vp)) {
            self.relayout_panes();
        }
    }
}

/// The process facts of a window's panes: its own PTYs, and the server's answer for its
/// session-server panes.
struct Procs<'a> {
    win: &'a Win,
    remote: std::collections::BTreeMap<u64, Option<String>>,
}

impl ProcTable for Procs<'_> {
    fn foreground(&self, pane: PaneId) -> Option<u32> {
        let p = self.win.pane_ref(pane)?;
        // A held pane's child has exited: nothing runs in it.
        if p.hold.is_some() {
            return None;
        }
        p.term.foreground_job()
    }

    fn name(&self, pgid: u32) -> Option<String> {
        macos::process_name(pgid)
    }

    fn owner(&self, pane: PaneId) -> close::Owner {
        let Some(p) = self.win.pane_ref(pane) else {
            return close::Owner::Here;
        };
        let Some(key) = p.remote.as_ref().map(inkterm_mux::remote::RemotePane::key) else {
            return close::Owner::Here;
        };
        if p.hold.is_some() {
            return close::Owner::Server(None);
        }
        close::Owner::Server(self.remote.get(&key).cloned().flatten())
    }
}

impl Win {
    /// Gives the window `profile` and every pane of it the same saved profile (SS-5): a pane
    /// that later moves to another window keeps this one.
    pub(crate) fn set_profile(&mut self, profile: Option<String>) {
        for p in self.all_panes_mut() {
            p.profile.clone_from(&profile);
        }
        self.profile = profile;
    }

    /// The display name of the shown workspace (the "Hidden Windows" item, FR-SS-9).
    pub(crate) fn workspace_name(&self) -> String {
        self.model
            .sidebar
            .workspaces()
            .active_space()
            .map(inkterm_workspace::Space::display_name)
            .unwrap_or_default()
    }

    /// This window as the session file keeps it (FR-WIN-2): its id in the session order, and
    /// its layout with the current frame and full screen state, its spaces and each pane's
    /// profile, folder and name. While the window is full screen the last windowed frame stays.
    pub(crate) fn session_state(&mut self) -> (LayoutWindowId, WindowState) {
        let full = self.window.fullscreen().is_some();
        if !full && let Some(f) = crate::session_glue::window_frame(&self.window) {
            self.model.set_frame(f);
        }
        self.model.set_fullscreen(full);
        let hosts: Vec<String> = macos::host_name().into_iter().collect();
        let mut info = HashMap::new();
        for id in self.model.all_panes() {
            if let Some(p) = self.pane_ref(id) {
                info.insert(id, pane_state(p, &hosts));
            }
        }
        let mut state = self
            .model
            .session_window(|p| info.get(&p).cloned().unwrap_or_default());
        state.hidden = self.hidden;
        (self.model.window_id(), state)
    }

    /// Replaces the window's single start-up pane by a restored layout (FR-WIN-2): every pane
    /// of `window` gets a shell at its laid-out size in its saved folder (a missing folder
    /// means the home folder). On an error the window keeps what it had.
    pub(crate) fn restore_layout(
        &mut self,
        window: StoredWindow,
        panes: &[(PaneId, PaneState)],
    ) -> Result<(), String> {
        let old_ids = self.model.all_panes();
        let old = self
            .model
            .replace_window(window)
            .map_err(|e| format!("the saved layout is not valid: {e}"))?;
        // The rebuilt sidebar starts not key and not visible: send the window's state again.
        self.sidebar_sync_window();
        let r = self.layout_now();
        let mut slots = Vec::with_capacity(panes.len());
        let mut failed = None;
        for (id, state) in panes {
            // A pane starts at its own size. A pane behind the zoomed pane of its tab is not laid
            // out: it starts at the zoomed pane's size and gets its own with the layout that ends
            // the zoom (bugfix-1 D-BF1-20).
            let own = r.resize.iter().find(|(p, _)| p == id);
            let found = own.or_else(|| {
                let tab = self.model.tab_of(*id).filter(|t| t.is_zoomed())?;
                r.resize.iter().find(|(p, _)| *p == tab.focused())
            });
            let Some((_, (cols, rows, cw, ch))) = found else {
                failed = Some("a restored pane has no room".to_owned());
                break;
            };
            let size = TermSize {
                rows: *rows,
                cols: *cols,
                cell_width: *cw,
                cell_height: *ch,
            };
            // Session mode: a row with a key attaches to the server's pane (D-SS-10).
            let live = if state.host.is_some() {
                crate::mux_link::plan_host(state.key)
            } else {
                crate::mux_link::plan_for(state.key)
            };
            match self.spawn_slot(
                *id,
                crate::session_glue::restore_cwd(state.cwd.as_deref()),
                size,
                None,
            ) {
                Ok(mut slot) => {
                    // The saved pane name (FR-SB-2) and profile (SS-5) go back onto the pane
                    // they belong to.
                    slot.pane.name.clone_from(&state.name);
                    slot.pane.profile.clone_from(&state.profile);
                    if let Some(host) = &state.host {
                        let mut host = crate::hosts::HostPane {
                            id: host.clone(),
                            nonce: state.connect.clone(),
                            retry: !live,
                        };
                        if !live {
                            // It ended while nobody looked, or the Mac was restarted.
                            let refused = self.hosts.end(&mut host);
                            slot.pane.hold = Some(crate::hosts::hold_text(None, refused));
                        }
                        slot.pane.host = Some(host);
                    }
                    slots.push((*id, slot));
                }
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        crate::mux_link::clear_plan();
        if let Some(e) = failed {
            for (id, _) in panes {
                self.model.forget(*id);
            }
            self.model.restore_window(old);
            self.sidebar_sync_window();
            self.relayout_panes();
            return Err(e);
        }
        for (id, slot) in slots {
            self.insert_slot(id, slot);
        }
        // The focused pane of the active tab becomes the active pane; the start-up pane and
        // any other old pane go.
        let focus = self.model.focused();
        self.panes.activate(focus);
        for id in old_ids {
            self.drop_pane(id);
        }
        let eff = self.eff();
        self.pane_focus.set_focused(rid(focus), None, &eff);
        self.sync_palette();
        // The shells were started at their size: no resize follows.
        let mut r = r;
        r.resize.clear();
        self.apply_relayout(&r);
        self.panes.active().pane.term.focus_changed(self.focused);
        self.panes.active_mut().pane.snapshot_due = true;
        self.panes.active_mut().pane.reconvert = true;
        self.set_drawn_cursor(self.panes.active_id());
        self.refresh_title(self.panes.active_id());
        self.force_frame = true;
        self.window.request_redraw();
        Ok(())
    }
}

#[cfg(test)]
mod tombstone_tests {
    /// B-009 only-tab move: the pane that takes the active pane's place has no child process
    /// and no PTY, so the window that holds it can close without ending a shell.
    #[test]
    fn the_tombstone_has_no_child_process_or_pty() {
        let pane = super::tombstone_pane();
        assert_eq!(pane.term.child_pid(), None);
        assert_eq!(pane.term.pty_fd(), None);
    }
}

#[cfg(test)]
mod title_tests {
    use super::{TITLE_FIRST, title_due};
    use std::time::{Duration, Instant};

    /// TS-5: a new pane's label is read on its first output, else 300 ms after its shell
    /// started, whichever comes first.
    #[test]
    fn a_new_pane_reads_its_label_early() {
        let started = Instant::now();
        let early = started + Duration::from_millis(20);
        // No output yet: the read waits for the 300 ms.
        assert!(!title_due(started, None, early));
        assert!(title_due(started, None, started + TITLE_FIRST));
        // The first output reads it at once, before the 300 ms is over.
        assert!(title_due(started, Some(early), early));
        assert!(!title_due(started, Some(early), started));
        // Output after the 300 ms does not move the read back.
        assert!(title_due(
            started,
            Some(started + TITLE_FIRST),
            started + TITLE_FIRST
        ));
    }
}

#[cfg(test)]
mod profile_tests {
    use super::{Slot, carry_profile, pane_state, tombstone_pane};
    use crate::layout::tree::PaneId;
    use inkterm_render::model::geometry::Geometry;
    use inkterm_render::skin::Skin;

    /// A slot of a pane created in a window with `profile`.
    fn slot(profile: &str) -> Slot {
        let mut pane = tombstone_pane();
        pane.profile = Some(profile.to_owned());
        Slot {
            pane,
            geo: Geometry::fit(800, 600, 1.0, 8, 16),
            skin: Skin::new(),
        }
    }

    /// SS-5: the panes of a moved tab take the profile of the window they came from, and the
    /// target window's other panes keep theirs.
    #[test]
    fn a_moved_tab_keeps_the_profile_of_its_window() {
        let mut moved = vec![(PaneId(1), slot("source"))];
        let other = slot("target");
        carry_profile(&mut moved, Some("source"));
        assert_eq!(moved[0].1.pane.profile.as_deref(), Some("source"));
        assert_eq!(other.pane.profile.as_deref(), Some("target"));
    }

    /// SS-5: the session saves the profile the pane was created with, not the window's.
    #[test]
    fn a_pane_is_saved_with_its_own_profile() {
        let state = pane_state(&slot("api").pane, &[]);
        assert_eq!(state.profile.as_deref(), Some("api"));
    }
}

#[cfg(test)]
mod store_tests {
    use super::{Panes, Slot, tombstone_pane};
    use crate::layout::tree::PaneId;
    use inkterm_render::model::geometry::Geometry;
    use inkterm_render::skin::Skin;

    /// A slot told apart by its pane name and its window width.
    fn slot(name: &str, width: u32) -> Slot {
        let mut pane = tombstone_pane();
        pane.name = Some(name.to_owned());
        Slot {
            pane,
            geo: Geometry::fit(width, 600, 1.0, 8, 16),
            skin: Skin::new(),
        }
    }

    fn name(slot: &Slot) -> &str {
        slot.pane.name.as_deref().unwrap_or("")
    }

    /// Panes 1 (active), 2 and 3.
    fn three() -> Panes {
        let mut panes = Panes::new(PaneId(1), slot("one", 801));
        panes.insert(PaneId(2), slot("two", 802));
        panes.insert(PaneId(3), slot("three", 803));
        panes
    }

    fn ids(panes: &Panes) -> Vec<u64> {
        panes.each().map(|(id, _)| id.0).collect()
    }

    #[test]
    fn a_new_store_holds_its_first_pane_as_the_active_one() {
        let panes = Panes::new(PaneId(7), slot("seven", 807));
        assert_eq!(panes.active_id(), PaneId(7));
        assert!(panes.has(PaneId(7)));
        assert!(!panes.has(PaneId(8)));
        assert!(panes.get(PaneId(8)).is_none());
        assert_eq!(name(panes.active()), "seven");
        assert_eq!(ids(&panes), [7]);
    }

    #[test]
    fn every_id_reads_its_own_slot() {
        let panes = three();
        for (id, want, width) in [(1, "one", 801), (2, "two", 802), (3, "three", 803)] {
            let slot = panes.at(PaneId(id));
            assert_eq!(name(slot), want);
            assert_eq!(slot.geo.window_w, width);
            assert_eq!(panes.get(PaneId(id)).map(name), Some(want));
        }
    }

    #[test]
    fn activating_a_pane_moves_no_slot() {
        let mut panes = three();
        panes.activate(PaneId(3));
        assert_eq!(panes.active_id(), PaneId(3));
        assert_eq!(name(panes.active()), "three");
        assert_eq!(name(panes.at(PaneId(1))), "one");
        assert_eq!(panes.at(PaneId(1)).geo.window_w, 801);
        // A pane this window does not hold cannot become the active one.
        panes.activate(PaneId(9));
        assert_eq!(panes.active_id(), PaneId(3));
    }

    #[test]
    fn a_write_through_one_id_reaches_only_that_pane() {
        let mut panes = three();
        panes.at_mut(PaneId(2)).geo = Geometry::fit(1202, 600, 1.0, 8, 16);
        panes.active_mut().pane.name = Some("uno".to_owned());
        assert_eq!(name(panes.at(PaneId(1))), "uno");
        assert_eq!(name(panes.at(PaneId(2))), "two");
        assert_eq!(panes.at(PaneId(1)).geo.window_w, 801);
        assert_eq!(panes.at(PaneId(2)).geo.window_w, 1202);
        assert_eq!(panes.at(PaneId(3)).geo.window_w, 803);
        if let Some(slot) = panes.get_mut(PaneId(3)) {
            slot.pane.name = None;
        }
        assert_eq!(name(panes.at(PaneId(3))), "");
    }

    #[test]
    fn the_active_pane_is_never_removed() {
        let mut panes = three();
        assert!(panes.remove(PaneId(1)).is_none());
        assert!(panes.has(PaneId(1)));
        assert!(panes.remove(PaneId(9)).is_none());
        let gone = panes.remove(PaneId(2));
        assert_eq!(gone.as_ref().map(name), Some("two"));
        assert!(!panes.has(PaneId(2)));
        assert_eq!(ids(&panes), [1, 3]);
        // After the keys moved, the pane that had them can go.
        panes.activate(PaneId(3));
        let gone = panes.remove(PaneId(1));
        assert_eq!(gone.as_ref().map(name), Some("one"));
        assert_eq!(ids(&panes), [3]);
    }

    #[test]
    fn swapping_the_active_slot_keeps_its_id() {
        let mut panes = three();
        let old = panes.swap_active(slot("stand-in", 899));
        assert_eq!(name(&old), "one");
        assert_eq!(panes.active_id(), PaneId(1));
        assert_eq!(name(panes.active()), "stand-in");
        assert_eq!(ids(&panes), [1, 2, 3]);
        let stand_in = panes.swap_active(old);
        assert_eq!(name(&stand_in), "stand-in");
        assert_eq!(name(panes.active()), "one");
    }

    #[test]
    fn the_active_pane_comes_first() {
        let mut panes = three();
        assert_eq!(ids(&panes), [1, 2, 3]);
        panes.activate(PaneId(2));
        assert_eq!(ids(&panes), [2, 1, 3]);
        let mut seen: Vec<u64> = panes.each_mut().map(|(id, _)| id.0).collect();
        seen.sort_unstable();
        assert_eq!(seen, [1, 2, 3]);
    }

    #[test]
    fn inserting_a_held_id_replaces_its_slot() {
        let mut panes = three();
        panes.insert(PaneId(2), slot("deux", 902));
        assert_eq!(ids(&panes), [1, 2, 3]);
        assert_eq!(name(panes.at(PaneId(2))), "deux");
        assert_eq!(panes.at(PaneId(2)).geo.window_w, 902);
    }
}
