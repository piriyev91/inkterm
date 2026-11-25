//! The panes of a window: parked slots, loading one into the working fields, focus, and the
//! workspace operations (tabs, splits, closes) behind the actions of [`crate::act`].
//!
//! The per-pane code of the single-pane days (`self.pane`, `self.geo`, `self.skin`) keeps
//! working on the **loaded** pane. Outside [`Win::with_pane`] the loaded pane is the focused
//! one, so keyboard, IME and menu actions reach it unchanged; drawing and pointer routing
//! load the pane they need for the length of the call.

use super::{Win, terminal_config};
use crate::app::UserEvent;
use crate::close::{self, ProcTable, Scope};
use crate::layout::geom::Direction;
use crate::layout::model::{Relayout, SplitRefused, inherit_cwd};
use crate::layout::session::PaneState;
use crate::layout::tree::PaneId;
use crate::layout::window::{Closed, Window as LayoutWindow};
use crate::macos;
use crate::pane::Pane;
use inkterm_render::model::blink::{BlinkConfig, CursorBlink};
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::lamp::LightState;
use inkterm_render::skin::Skin;
use inkterm_render::window::PaneId as RPaneId;
use inkterm_term::{PtyOptions, TermSize, Terminal};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How often the fallback title of a focused pane without OSC 133 marks is looked at again.
const TITLE_POLL: Duration = Duration::from_secs(1);
/// Step of the overlay scrollbar fade (B-013): about 60 frames per second.
const SCROLLBAR_FRAME: Duration = Duration::from_millis(16);

/// The renderer's id of a layout pane.
pub(crate) fn rid(id: PaneId) -> RPaneId {
    RPaneId(u32::try_from(id.0).unwrap_or(u32::MAX))
}

/// Per-pane state of a pane that is not loaded.
pub(crate) struct Slot {
    pub(crate) pane: Pane,
    pub(crate) geo: Geometry,
    pub(crate) skin: Skin,
}

/// Loads the previous pane again when it drops, also while a panic unwinds.
struct Restore<'a> {
    win: &'a mut Win,
    prev: PaneId,
}
impl Drop for Restore<'_> {
    fn drop(&mut self) {
        self.win.load(self.prev);
    }
}

impl Win {
    /// Every pane of the window, loaded one first.
    pub(crate) fn all_panes(&self) -> impl Iterator<Item = &Pane> {
        std::iter::once(&self.pane).chain(self.parked.values().map(|s| &s.pane))
    }

    pub(crate) fn all_panes_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        std::iter::once(&mut self.pane).chain(self.parked.values_mut().map(|s| &mut s.pane))
    }

    pub(crate) fn has_pane(&self, id: PaneId) -> bool {
        id == self.loaded || self.parked.contains_key(&id)
    }

    pub(crate) fn pane_ref(&self, id: PaneId) -> Option<&Pane> {
        if id == self.loaded {
            Some(&self.pane)
        } else {
            self.parked.get(&id).map(|s| &s.pane)
        }
    }

    pub(crate) fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        if id == self.loaded {
            Some(&mut self.pane)
        } else {
            self.parked.get_mut(&id).map(|s| &mut s.pane)
        }
    }

    /// Pane and skin of pane `id`, read only.
    pub(crate) fn slot_view(&self, id: PaneId) -> Option<(&Pane, &Skin)> {
        if id == self.loaded {
            Some((&self.pane, &self.skin))
        } else {
            self.parked.get(&id).map(|s| (&s.pane, &s.skin))
        }
    }

    /// Geometry and skin of pane `id`.
    pub(crate) fn slot_geo(&self, id: PaneId) -> Option<(Geometry, &Skin)> {
        if id == self.loaded {
            Some((self.geo, &self.skin))
        } else {
            self.parked.get(&id).map(|s| (s.geo, &s.skin))
        }
    }

    /// Runs `f` on the skin and geometry of every pane (look changes reach all of them).
    pub(crate) fn each_skin(&mut self, mut f: impl FnMut(&mut Skin, &Geometry)) {
        f(&mut self.skin, &self.geo);
        for s in self.parked.values_mut() {
            f(&mut s.skin, &s.geo);
        }
    }

    /// The loaded pane is the one with the keys (the window has key status too).
    pub(crate) fn pane_focused(&self) -> bool {
        self.focused && self.loaded == self.model.focused()
    }

    /// Swaps the parked pane `id` into the working fields.
    fn load(&mut self, id: PaneId) {
        if id == self.loaded {
            return;
        }
        let Some(slot) = self.parked.remove(&id) else {
            return;
        };
        let old = Slot {
            pane: std::mem::replace(&mut self.pane, slot.pane),
            geo: std::mem::replace(&mut self.geo, slot.geo),
            skin: std::mem::replace(&mut self.skin, slot.skin),
        };
        self.parked.insert(self.loaded, old);
        self.loaded = id;
    }

    /// Runs `f` with pane `id` loaded; the previous pane is loaded again afterwards. `None`
    /// when the pane does not exist.
    pub(crate) fn with_pane<R>(&mut self, id: PaneId, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        if !self.has_pane(id) {
            return None;
        }
        let prev = self.loaded;
        self.load(id);
        let guard = Restore { win: self, prev };
        Some(f(&mut *guard.win))
    }

    /// The light the window shows now (the focused pane's, or the focus crossfade).
    pub(crate) fn window_light(&self) -> LightState {
        let eff = self.eff();
        self.pane_focus
            .light(self.skin.light_state(&self.geo, &eff))
    }

    /// A pane of this window around a new terminal in `cwd`.
    fn spawn_slot(&self, id: PaneId, cwd: Option<PathBuf>, size: TermSize) -> Result<Slot, String> {
        let o = &self.opts_layout;
        let proxy = self.proxy.clone();
        let wakeup = move || {
            let _ = proxy.send_event(UserEvent::Wakeup);
        };
        let pty = PtyOptions {
            command: super::test_shell(None),
            cwd,
            env: super::pty_env(o),
            pane_id: id.0,
            locale: None,
            inject: super::shell_injection(o),
            night_scheme: o.tuning.scheme == inkterm_render::model::look::Scheme::Night,
            editor_defaults: o.editor_defaults,
        };
        let term = Terminal::spawn(size, terminal_config(o), &pty, wakeup)
            .map_err(|e| format!("cannot start the child process: {e}"))?;
        let pane = Pane::new(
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
        let mut skin = Skin::new();
        skin.set_focused(self.focused);
        Ok(Slot {
            pane,
            geo: self.geo,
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
        let reported = self.pane.term.cwd();
        if reported.is_none()
            && let Some(dir) = crate::session_glue::process_cwd(&self.pane.term)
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
        self.load(new);
        if prev == new {
            return;
        }
        if self.has_pane(prev) {
            self.with_pane(prev, |w| {
                w.end_carry();
                w.pane.term.focus_changed(false);
                w.pane.snapshot_due = true;
                w.set_drawn_cursor();
            });
        }
        let eff = self.eff();
        self.pane.term.focus_changed(self.focused);
        self.pane.snapshot_due = true;
        self.pane.lamp_reset = true;
        self.pane.reconvert = true;
        self.set_drawn_cursor();
        self.pane_focus.set_focused(rid(new), Some(shown), &eff);
        self.refresh_title();
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// The title poll (B-002): while this window is focused and its focused pane shows no OSC 0/2
    /// title and has no OSC 133 mark, the fallback title is recomputed once a second. A changed
    /// title asks for one frame; an unchanged one draws nothing.
    pub(crate) fn poll_title(&mut self, now: Instant) {
        if self.title_poll_due().is_none_or(|due| now < due) {
            return;
        }
        self.title_poll_at = now + TITLE_POLL;
        let before = self.pane.auto_title.clone();
        self.refresh_title();
        if self.pane.auto_title != before {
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

    /// When the next title poll is due, if this window needs one (for the event loop wait).
    pub(crate) fn title_poll_due(&self) -> Option<Instant> {
        (self.focused && self.pane.title.is_none() && !self.pane.shell_marks_seen)
            .then_some(self.title_poll_at)
    }

    /// The window title follows the focused pane (OSC 0/2, else the fallback of D-FIX-13:
    /// `<foreground process> — <cwd basename>`, the process alone when the folder is unknown,
    /// `DEFAULT_TITLE` when the process is). Called on OSC 7, focus change and tab rename.
    pub(crate) fn refresh_title(&mut self) {
        let term = &self.pane.term;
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
        self.pane.auto_title = match (process, folder) {
            (Some(p), Some(f)) => crate::convert::sanitize_title(&format!("{p} \u{2014} {f}")),
            (Some(p), None) => crate::convert::sanitize_title(&p),
            (None, _) => super::DEFAULT_TITLE.to_owned(),
        };
        let title = self.pane.title.as_deref().unwrap_or(&self.pane.auto_title);
        self.window.set_title(title);
    }

    /// Applies a relayout: geometry and skin of every visible pane, PTY sizes.
    fn apply_relayout(&mut self, r: &Relayout) {
        let eff = self.eff();
        for pg in &r.geos {
            let geo = pg.geo;
            let id = rid(pg.id);
            self.with_pane(pg.id, |w| {
                let changed = w.geo != geo || w.pane.fresh_layout;
                w.pane.fresh_layout = false;
                if std::mem::take(&mut w.pane.hidden) {
                    w.pane.reconvert = true;
                    w.pane.snapshot_due = true;
                    w.pane.lamp_reset = true;
                }
                w.geo = geo;
                w.renderer.add_pane(id).set_layout(&geo);
                if changed {
                    w.skin.set_layout(&geo, &eff);
                    w.pane.snapshot_due = true;
                    // The grid was reflowed: place the lamp from the fresh snapshot.
                    w.pane.lamp_reset = true;
                    w.set_drawn_cursor();
                }
            });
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
        self.mark_sync();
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
        let slot = self.spawn_slot(id, cwd, size)?;
        r.resize.retain(|(p, _)| *p != id);
        Ok((slot, r))
    }

    fn insert_slot(&mut self, id: PaneId, slot: Slot) {
        self.renderer.add_pane(rid(id));
        self.parked.insert(id, slot);
    }

    fn drop_pane(&mut self, id: PaneId) {
        self.parked.remove(&id);
        self.fall.end_pane(rid(id).0);
        self.renderer.remove_pane(rid(id));
        self.model.forget(id);
        self.map_queue.retain(|p| *p != id);
        if self.capture == Some(id) {
            self.capture = None;
        }
    }

    // ---- close confirmations (FR-PTY-5) -------------------------------------------------

    /// The programs running in `panes` (a foreground process other than the shell).
    pub(crate) fn running_programs(&self, panes: &[PaneId]) -> Vec<String> {
        close::running(self, panes)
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
        let last_in_tab = self
            .model
            .window
            .tab_of(id)
            .is_none_or(|t| t.panes().len() == 1);
        let scope = match (last_in_tab, self.model.window.tabs().len()) {
            (false, _) => Scope::Pane,
            (true, 1) => Scope::Window,
            (true, _) => Scope::Tab,
        };
        self.confirm_close(scope, &[id])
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
        let shown = self.window_light();
        let prev = self.model.focused();
        let Ok(id) = self.model.new_tab() else {
            self.show_notice(&Self::too_many_notice());
            return;
        };
        match self.spawn_laid_out(id, cwd) {
            Ok((slot, r)) => {
                self.insert_slot(id, slot);
                self.sync_palette();
                self.settle_focus(prev, shown);
                self.apply_relayout(&r);
                self.force_frame = true;
                self.window.request_redraw();
            }
            Err(e) => {
                tracing::error!("new tab: {e}");
                self.model.close_pane(id);
                self.relayout_panes();
                self.show_notice(&format!(" {e} "));
            }
        }
    }

    fn too_many_notice() -> String {
        format!(
            " at most {} panes per window ",
            inkterm_render::window::MAX_PANES
        )
    }

    /// Splits the focused pane toward `dir` (Cmd+D / Cmd+Shift+D); the new pane inherits the
    /// directory and takes the focus.
    pub(crate) fn split(&mut self, dir: Direction) {
        let shown = self.window_light();
        let prev = self.model.focused();
        let cwd = self.inherited_cwd();
        let id = match self.model.split(dir) {
            Ok(id) => id,
            Err(SplitRefused::TooMany) => {
                self.show_notice(&Self::too_many_notice());
                return;
            }
            Err(SplitRefused::TooSmall) => {
                self.show_notice(" the pane is too small to split ");
                return;
            }
        };
        match self.spawn_laid_out(id, cwd) {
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
                self.model.window.active_tab_mut().map(|t| t.focus(prev));
                self.relayout_panes();
                self.show_notice(&format!(" {e} "));
            }
        }
    }

    /// Closes pane `id`; an emptied tab closes, the window's last tab closes the window
    /// (`close_requested`). Returns what closed.
    pub(crate) fn close_pane_id(&mut self, id: PaneId) -> Option<Closed> {
        if !self.has_pane(id) {
            return None;
        }
        let shown = self.window_light();
        let prev = self.model.focused();
        let tab_panes = self
            .model
            .window
            .tab_of(id)
            .map(crate::layout::tab::Tab::panes);
        let closed = self.model.close_pane(id)?;
        match closed {
            Closed::Window(_) => {
                self.close_requested = true;
                return Some(closed);
            }
            Closed::Pane(_) | Closed::Tab(_) => {}
        }
        let gone: Vec<PaneId> = match closed {
            Closed::Tab(_) => tab_panes.unwrap_or_default(),
            _ => vec![id],
        };
        // Load the survivor before the closed pane's slot is dropped.
        let new = self.model.focused();
        if gone.contains(&self.loaded) {
            self.load(new);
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
        let Some(tab) = self.model.window.tabs().get(index).map(|t| t.id) else {
            return;
        };
        let panes = self
            .model
            .window
            .tab(tab)
            .map(crate::layout::tab::Tab::panes)
            .unwrap_or_default();
        let scope = if self.model.window.tabs().len() == 1 {
            Scope::Window
        } else {
            Scope::Tab
        };
        if !self.confirm_close(scope, &panes) {
            return;
        }
        if self.model.window.tabs().len() == 1 {
            self.close_requested = true;
            return;
        }
        let shown = self.window_light();
        let prev = self.model.focused();
        let Some(panes) = self
            .model
            .window
            .tab(tab)
            .map(crate::layout::tab::Tab::panes)
        else {
            return;
        };
        if self.model.close_tab(tab).is_none() {
            return;
        }
        let new = self.model.focused();
        if panes.contains(&self.loaded) {
            self.load(new);
        }
        for p in panes {
            self.drop_pane(p);
        }
        self.settle_focus(prev, shown);
        self.relayout_panes();
    }

    /// Selects tab `index`.
    pub(crate) fn select_tab(
        &mut self,
        f: impl FnOnce(&mut crate::layout::window::Window) -> bool,
    ) {
        let shown = self.window_light();
        let prev = self.model.focused();
        if !f(&mut self.model.window) {
            return;
        }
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
        if self
            .model
            .window
            .active_tab_mut()
            .is_some_and(|t| t.focus(id))
        {
            self.settle_focus(prev, shown);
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
        if self
            .model
            .window
            .active_tab_mut()
            .is_some_and(|t| f(t, &vp))
        {
            self.settle_focus(prev, shown);
        }
    }

    /// Runs a layout change of the active tab (resize, zoom, equalise) and lays out again.
    pub(crate) fn change_layout(
        &mut self,
        f: impl FnOnce(&mut crate::layout::tab::Tab, &crate::layout::tab::Viewport) -> bool,
    ) {
        let vp = self.model.viewport();
        if self
            .model
            .window
            .active_tab_mut()
            .is_some_and(|t| f(t, &vp))
        {
            self.relayout_panes();
        }
    }
}

impl ProcTable for Win {
    fn foreground(&self, pane: PaneId) -> Option<u32> {
        let p = self.pane_ref(pane)?;
        // A held pane's child has exited: nothing runs in it.
        if p.hold.is_some() {
            return None;
        }
        p.term.foreground_job()
    }

    fn name(&self, pgid: u32) -> Option<String> {
        macos::process_name(pgid)
    }
}

impl Win {
    /// This window as the session file keeps it (FR-WIN-2): its layout with the current frame
    /// and full screen state, and each pane's profile and folder. While the window is full
    /// screen the last windowed frame stays.
    pub(crate) fn session_state(&mut self) -> (LayoutWindow, HashMap<PaneId, PaneState>) {
        let full = self.window.fullscreen().is_some();
        if !full && let Some(f) = crate::session_glue::window_frame(&self.window) {
            self.model.window.frame = Some(f);
        }
        self.model.window.fullscreen = full;
        let hosts: Vec<String> = macos::host_name().into_iter().collect();
        let mut info = HashMap::new();
        for id in self.model.all_panes() {
            if let Some(p) = self.pane_ref(id) {
                info.insert(
                    id,
                    PaneState {
                        profile: self.profile.clone(),
                        cwd: crate::session_glue::pane_cwd(&p.term, &hosts),
                    },
                );
            }
        }
        (self.model.window.clone(), info)
    }

    /// Replaces the window's single start-up pane by a restored layout (FR-WIN-2): every pane
    /// of `window` gets a shell at its laid-out size in its saved folder (a missing folder
    /// means the home folder). On an error the window keeps what it had.
    pub(crate) fn restore_layout(
        &mut self,
        window: LayoutWindow,
        panes: &[(PaneId, PaneState)],
    ) -> Result<(), String> {
        let old_window = self.model.window.clone();
        let old_ids = self.model.all_panes();
        self.model.window = window;
        let r = self.layout_now();
        let mut slots = Vec::with_capacity(panes.len());
        let mut failed = None;
        for (id, state) in panes {
            let Some((_, (cols, rows, cw, ch))) = r.resize.iter().find(|(p, _)| p == id) else {
                failed = Some("a restored pane has no room".to_owned());
                break;
            };
            let size = TermSize {
                rows: *rows,
                cols: *cols,
                cell_width: *cw,
                cell_height: *ch,
            };
            match self.spawn_slot(
                *id,
                crate::session_glue::restore_cwd(state.cwd.as_deref()),
                size,
            ) {
                Ok(slot) => slots.push((*id, slot)),
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        if let Some(e) = failed {
            for (id, _) in panes {
                self.model.forget(*id);
            }
            self.model.window = old_window;
            self.relayout_panes();
            return Err(e);
        }
        for (id, slot) in slots {
            self.insert_slot(id, slot);
        }
        // The focused pane of the active tab takes the working fields; the start-up pane
        // (parked by the swap) and any other old pane go.
        let focus = self.model.focused();
        self.load(focus);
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
        self.pane.term.focus_changed(self.focused);
        self.pane.snapshot_due = true;
        self.pane.reconvert = true;
        self.set_drawn_cursor();
        self.refresh_title();
        self.force_frame = true;
        self.window.request_redraw();
        Ok(())
    }
}
