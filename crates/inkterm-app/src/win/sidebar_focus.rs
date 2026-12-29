//! The sidebar's keyboard side in one window (FR-SB-11, D286, D287): Cmd+B, the workspace
//! chords, rename by key and the focus mode with its selection ring. What each key means is
//! decided by the pure functions of [`inkterm_core::sidebar::keys`]; the glue here calls the flows that
//! exist (the tab switch with its focus settling, the close confirmations, the move operations,
//! the inline rename), so a key never does what a click would not.

use std::time::Instant;

use inkterm_config::keys::Mods;
use inkterm_render::model::color::srgb_to_linear;
use inkterm_render::model::geometry::Rect;
use inkterm_render::window::ChromeRect;
use inkterm_workspace::view::Rect as PtRect;
use inkterm_workspace::{Command, Presentation, RowTarget, SpaceId};
use winit::keyboard::{Key as WKey, NamedKey as WNamed};

use super::Win;
use crate::layout::tab::TabId;
use crate::shortcuts::chord_mods;
use inkterm_core::sidebar::keys::{
    FocusKey, FocusRoute, Logical, Named, NavRow, SpaceNav, Step, focus_survives, move_index,
    reveal_scroll, route_in_focus, space_target, step, toggled_shown,
};

/// The route of a `winit` press while the sidebar has the keyboard focus (FR-SB-11, D287): the
/// logical key goes to the sidebar's own key rules.
#[must_use]
pub(crate) fn focus_route(key: &WKey, mods: Mods, bound: bool) -> FocusRoute {
    route_in_focus(logical(key), mods, bound)
}

/// The logical key of a `winit` key as the sidebar's key rules read it: the eleven named keys
/// they have a use for, the text of a key that produces text, and `Other` for the rest (any
/// other named key, a dead key, an unknown key).
fn logical(key: &WKey) -> Logical<'_> {
    match key {
        WKey::Named(named) => match named {
            WNamed::ArrowUp => Logical::Named(Named::ArrowUp),
            WNamed::ArrowDown => Logical::Named(Named::ArrowDown),
            WNamed::ArrowLeft => Logical::Named(Named::ArrowLeft),
            WNamed::ArrowRight => Logical::Named(Named::ArrowRight),
            WNamed::Home => Logical::Named(Named::Home),
            WNamed::End => Logical::Named(Named::End),
            WNamed::Enter => Logical::Named(Named::Enter),
            WNamed::Space => Logical::Named(Named::Space),
            WNamed::Escape => Logical::Named(Named::Escape),
            WNamed::F2 => Logical::Named(Named::F2),
            WNamed::Backspace => Logical::Named(Named::Backspace),
            _ => Logical::Other,
        },
        WKey::Character(text) => Logical::Text(text.as_str()),
        _ => Logical::Other,
    }
}

/// The focus ring's line width in points (FR-SB-11: a 1.5 pt ink outline).
pub(crate) const RING_PT: f64 = 1.5;

/// The focus ring around a row: four ink edges of [`RING_PT`] inside `row` (points), as window
/// pixel rectangles. Lit like every sidebar item (FR-SB-6).
#[must_use]
pub(crate) fn focus_ring(row: PtRect, scale: f64, ink: u32) -> [ChromeRect; 4] {
    let channel = |shift: u32| srgb_to_linear(((ink >> shift) & 0xff) as f32 / 255.0);
    let colour = [channel(16), channel(8), channel(0), 1.0];
    let t = RING_PT.min(row.h / 2.0).min(row.w / 2.0);
    let edge = |x0: f64, y0: f64, x1: f64, y1: f64| ChromeRect {
        rect: Rect {
            x0: (x0 * scale) as f32,
            y0: (y0 * scale) as f32,
            x1: (x1 * scale) as f32,
            y1: (y1 * scale) as f32,
        },
        radius: 0.0,
        colour,
        lit: true,
        floor: None,
        shade: false,
    };
    let (x, y, w, h) = (row.x, row.y, row.w, row.h);
    [
        edge(x, y, x + w, y + t),
        edge(x, y + h - t, x + w, y + h),
        edge(x, y + t, x + t, y + h - t),
        edge(x + w - t, y + t, x + w, y + h - t),
    ]
}

/// The rows of the sidebar as the keys walk them, with where each sits.
struct Nav {
    /// The rows in list order.
    rows: Vec<NavRow>,
    /// `(y, height)` of each row, unscrolled, in points.
    places: Vec<(f64, f64)>,
    /// The rows area: below the header, to the bottom of the window content.
    area: (f64, f64),
}

impl Nav {
    fn index_of(&self, target: RowTarget) -> Option<usize> {
        self.rows.iter().position(|r| r.target == target)
    }
}

impl Win {
    /// Whether workspace actions work here: the hotkey window has none (FR-SB-4, D-SB-t).
    pub(crate) fn workspace_actions_enabled(&self) -> bool {
        !self.is_hotkey()
    }

    /// What the menu's workspace items need of this window (their enabled state).
    pub(crate) fn workspace_menu(&self) -> crate::menu::WorkspaceMenu {
        crate::menu::WorkspaceMenu {
            available: self.workspace_actions_enabled(),
            several: self.model.sidebar.workspaces().len() > 1,
            can_show: self.sidebar_can_show(),
        }
    }

    /// The sidebar can be expanded here: `sidebar.mode` is not "never" and the window is wide
    /// enough (a narrow window draws the strip whatever the saved choice).
    fn sidebar_can_show(&self) -> bool {
        self.sidebar_config_here().mode != inkterm_workspace::Mode::Never
            && !self.model.sidebar_narrow()
    }

    /// The sidebar is expanded (View > Show Sidebar is checked).
    pub(crate) fn sidebar_expanded(&self) -> bool {
        self.model.sidebar_presentation() == Presentation::Expanded
    }

    /// The sidebar has the keyboard focus (focus mode) and is expanded to take it.
    pub(crate) fn sidebar_focus_active(&self) -> bool {
        self.sidebar_paint.focus().is_some() && focus_survives(self.model.sidebar_presentation())
    }

    /// A click on a row in focus mode also moves the selection to it; focus mode stays on
    /// (FR-SB-11). A no-op outside focus mode.
    pub(crate) fn sidebar_focus_follow(&mut self, row: RowTarget) {
        if self.sidebar_paint.focus().is_some() {
            self.hosts_ui.drop_keys();
            self.sidebar_paint.set_focus(Some(row));
        }
    }

    /// Up from the hosts: `row` is selected and scrolled into view.
    pub(super) fn sidebar_select_key_row(&mut self, row: RowTarget) {
        self.sidebar_paint.set_focus(Some(row));
        if let Some(nav) = self.sidebar_nav() {
            self.sidebar_reveal(&nav, row);
        }
    }

    /// Ends focus mode when the sidebar stopped being expanded (a collapse, a narrow window, a
    /// config reload). Cheap; the key handler calls it before routing a press.
    pub(crate) fn sidebar_focus_validate(&mut self, pn: crate::layout::tree::PaneId) {
        if self.sidebar_paint.focus().is_some()
            && !focus_survives(self.model.sidebar_presentation())
        {
            self.sidebar_leave_focus(pn);
        }
    }

    /// Returns the keyboard focus to the terminal. A no-op outside focus mode.
    pub(crate) fn sidebar_leave_focus(&mut self, pn: crate::layout::tree::PaneId) {
        if self.sidebar_paint.focus().is_none() {
            return;
        }
        self.sidebar_paint.set_focus(None);
        self.hosts_ui.drop_keys();
        self.focus_mode_redraw(pn);
    }

    /// The terminal cursor follows the focus (unfocused while the sidebar has it) and the ring
    /// is drawn or removed.
    fn focus_mode_redraw(&mut self, pn: crate::layout::tree::PaneId) {
        self.panes.at_mut(pn).pane.snapshot_due = true;
        self.set_drawn_cursor(pn);
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// The rows as the keys walk them; `None` while the sidebar is not expanded.
    fn sidebar_nav(&self) -> Option<Nav> {
        if self.model.sidebar_presentation() != Presentation::Expanded {
            return None;
        }
        let (view, content_h) = self.build_full_sidebar_view(Instant::now());
        let header = view.header.as_ref()?;
        let top = header.rect.y + header.rect.h;
        let mut rows = Vec::with_capacity(view.rows.len());
        let mut places = Vec::with_capacity(view.rows.len());
        for r in &view.rows {
            rows.push(NavRow {
                target: r.target,
                depth: match r.target {
                    RowTarget::Space(_) => 0,
                    RowTarget::Tab(_) => 1,
                    RowTarget::Pane(_) => 2,
                },
                expanded: r.disclosure.map(|d| d.expanded),
                label: r.label.clone(),
            });
            places.push((r.rect.y, r.rect.h));
        }
        Some(Nav {
            rows,
            places,
            area: (top, content_h),
        })
    }

    /// The row focus mode starts on: the shown tab's, else its workspace's.
    fn sidebar_start_row(&self, nav: &Nav) -> Option<RowTarget> {
        let ws = self.model.sidebar.workspaces();
        ws.shown_tab()
            .map(RowTarget::Tab)
            .filter(|t| nav.index_of(*t).is_some())
            .or_else(|| ws.active_space().map(|s| RowTarget::Space(s.id())))
            .filter(|t| nav.index_of(*t).is_some())
    }

    /// Scrolls the rows so `row` is fully in view.
    fn sidebar_reveal(&mut self, nav: &Nav, row: RowTarget) {
        let Some(&(y, h)) = nav.index_of(row).and_then(|i| nav.places.get(i)) else {
            return;
        };
        let now = self.sidebar_paint.scroll();
        let to = reveal_scroll(now, y, h, nav.area.0, nav.area.1);
        if (to - now).abs() > f64::EPSILON {
            self.sidebar_paint.set_scroll(to);
        }
    }

    /// Makes the sidebar expanded in this window: a collapsed or hidden one expands through the
    /// Cmd+B override. `false` when it cannot be (`sidebar.mode = "never"`, a narrow window).
    fn sidebar_show(&mut self) -> bool {
        if self.model.sidebar_presentation() == Presentation::Expanded {
            return true;
        }
        // Nothing would become visible: store no override (FR-SB-4, D-SB-i).
        if !self.sidebar_can_show() {
            return false;
        }
        if self.sidebar_send(Command::SetShown(Some(true))) {
            self.sidebar_changed(self.panes.active_id());
        }
        self.sidebar_relayout();
        self.force_frame = true;
        self.window.request_redraw();
        self.model.sidebar_presentation() == Presentation::Expanded
    }

    /// Cmd+B: flips this window between expanded and collapsed and stores the override
    /// (FR-SB-4). The panes relayout when the sidebar's pixel width changed.
    pub(crate) fn toggle_sidebar(&mut self) {
        let config = self.sidebar_config_here();
        let shown = self.model.sidebar.shown_override();
        let spaces = self.model.sidebar.workspaces().len();
        let Some(next) = toggled_shown(&config, shown, spaces) else {
            return;
        };
        if self.sidebar_send(Command::SetShown(Some(next))) {
            self.sidebar_changed(self.panes.active_id());
        }
        self.sidebar_relayout();
        self.sidebar_focus_validate(self.panes.active_id());
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Cmd+Shift+E: shows the sidebar if it is hidden and gives it the keyboard focus on the
    /// shown tab's row; pressed again it returns the focus to the terminal (FR-SB-11).
    pub(crate) fn focus_sidebar(&mut self) {
        if !self.workspace_actions_enabled() {
            return;
        }
        if self.sidebar_paint.focus().is_some() {
            self.sidebar_leave_focus(self.panes.active_id());
            return;
        }
        if !self.sidebar_show() {
            return;
        }
        let Some(nav) = self.sidebar_nav() else {
            return;
        };
        let Some(start) = self.sidebar_start_row(&nav) else {
            return;
        };
        self.sidebar_paint.set_focus(Some(start));
        self.sidebar_reveal(&nav, start);
        self.focus_mode_redraw(self.panes.active_id());
    }

    /// `rename_workspace`: the inline editor on the shown workspace's row, showing the sidebar
    /// first when it is hidden (FR-SB-11).
    pub(crate) fn rename_workspace(&mut self) {
        if !self.workspace_actions_enabled() {
            return;
        }
        let Some(space) = self.model.space_id() else {
            return;
        };
        if !self.sidebar_show() {
            return;
        }
        self.sidebar_rename_row(RowTarget::Space(space));
    }

    /// Opens the rename of `row` after scrolling it into view (the editor needs the row fully
    /// in view).
    fn sidebar_rename_row(&mut self, row: RowTarget) {
        if let Some(nav) = self.sidebar_nav() {
            self.sidebar_reveal(&nav, row);
        }
        self.sidebar_begin_rename(row);
    }

    /// `close_workspace`: the shown workspace, with its confirmation.
    pub(crate) fn close_shown_workspace(&mut self) {
        if !self.workspace_actions_enabled() {
            return;
        }
        if let Some(space) = self.model.space_id() {
            self.close_workspace(space);
        }
    }

    /// The workspace chords and `next_workspace` / `previous_workspace`: the switch is the tab
    /// switch to the target's remembered tab, so the focus, the title and the tab bar settle
    /// exactly as for a click (never a raw `select_space`).
    pub(crate) fn select_workspace(&mut self, nav: SpaceNav) {
        if !self.workspace_actions_enabled() {
            return;
        }
        let ws = self.model.sidebar.workspaces();
        let ids: Vec<SpaceId> = ws
            .spaces()
            .iter()
            .map(inkterm_workspace::Space::id)
            .collect();
        if let Some(target) = space_target(&ids, ws.active_index(), nav) {
            self.show_sidebar_space(target);
        }
    }

    /// A key press while the sidebar may have the keyboard focus (FR-SB-11, D287): its keys act
    /// on the sidebar, an unbound key is dropped, and only a bound app shortcut goes on to the
    /// bindings. Returns `true` when the press was consumed; nothing reaches the PTY.
    pub(crate) fn sidebar_focus_press(
        &mut self,
        event: &winit::event::KeyEvent,
        mods: inkterm_input::Modifiers,
    ) -> bool {
        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement as _;
        self.sidebar_focus_validate(self.panes.active_id());
        if !self.sidebar_focus_active() {
            return false;
        }
        let base = event.key_without_modifiers();
        let bound = self
            .bindings
            .route(&base, &event.logical_key, event.physical_key, mods)
            .is_some();
        if self.hosts_ui.has_keys() {
            let cmd = mods.super_key();
            let plain = !cmd && !mods.ctrl();
            if !self.host_key(&event.logical_key, plain, cmd) && bound {
                return false;
            }
            self.consumed.press(event.physical_key);
            return true;
        }
        match focus_route(&event.logical_key, chord_mods(mods), bound) {
            FocusRoute::Focus(key) => {
                self.consumed.press(event.physical_key);
                if key.repeats() || !event.repeat {
                    self.sidebar_focus_key(key);
                }
                true
            }
            FocusRoute::Swallow => {
                self.consumed.press(event.physical_key);
                true
            }
            FocusRoute::App => false,
        }
    }

    /// A key of focus mode (D287). The sidebar acts on the selected row.
    pub(crate) fn sidebar_focus_key(&mut self, key: FocusKey) {
        let Some(nav) = self.sidebar_nav() else {
            self.sidebar_leave_focus(self.panes.active_id());
            return;
        };
        let selected = self
            .sidebar_paint
            .focus()
            .filter(|t| nav.index_of(*t).is_some())
            .or_else(|| self.sidebar_start_row(&nav));
        // Down on the last workspace row goes on into the hosts (FR-HOST-1).
        if key == FocusKey::Down
            && selected.is_some()
            && selected == nav.rows.last().map(|r| r.target)
            && self.focus_hosts_from_above()
        {
            return;
        }
        match step(&nav.rows, selected, key) {
            Step::Stay => {
                // A stale selection is replaced even when the key changes nothing.
                if selected != self.sidebar_paint.focus() {
                    self.sidebar_paint.set_focus(selected);
                    self.focus_mode_redraw(self.panes.active_id());
                }
            }
            Step::Select(row) => {
                self.sidebar_paint.set_focus(Some(row));
                self.sidebar_reveal(&nav, row);
                self.focus_mode_redraw(self.panes.active_id());
            }
            Step::SetExpanded(target, expanded) => {
                if self.sidebar_send(Command::SetExpanded { target, expanded }) {
                    self.sidebar_changed(self.panes.active_id());
                    self.focus_mode_redraw(self.panes.active_id());
                }
            }
            Step::Activate(row) => {
                self.sidebar_leave_focus(self.panes.active_id());
                self.select_sidebar_row(row);
            }
            Step::Leave => self.sidebar_leave_focus(self.panes.active_id()),
            Step::Rename(row) => self.sidebar_rename_row(row),
            Step::Close(row) => self.sidebar_focus_close(&nav, row),
            Step::Move(row, down) => self.sidebar_focus_move(row, down),
        }
    }

    /// Cmd+Backspace: closes the row with its confirmation; the selection stays near it.
    fn sidebar_focus_close(&mut self, nav: &Nav, row: RowTarget) {
        let at = nav.index_of(row).unwrap_or(0);
        self.close_sidebar_row(row);
        if self.close_requested {
            return;
        }
        let Some(after) = self.sidebar_nav() else {
            self.sidebar_leave_focus(self.panes.active_id());
            return;
        };
        if after.index_of(row).is_some() {
            return;
        }
        // The row went: the selection takes the row now at its place.
        let next = after.rows.get(at.min(after.rows.len().saturating_sub(1)));
        self.sidebar_paint.set_focus(next.map(|r| r.target));
        self.focus_mode_redraw(self.panes.active_id());
    }

    /// Cmd+Option+Up / Down: moves the workspace or tab one place; the selection follows it.
    fn sidebar_focus_move(&mut self, row: RowTarget, down: bool) {
        let ws = self.model.sidebar.workspaces();
        match row {
            RowTarget::Space(space) => {
                let Some(from) = ws.spaces().iter().position(|s| s.id() == space) else {
                    return;
                };
                if let Some(to) = move_index(ws.len(), from, down) {
                    self.move_space(space, to);
                }
            }
            RowTarget::Tab(tab) => {
                let Some(space) = ws.space_of_tab(tab).and_then(|id| ws.space(id)) else {
                    return;
                };
                let Some(from) = space.tabs().iter().position(|t| t.id() == tab) else {
                    return;
                };
                let (id, len) = (space.id(), space.tabs().len());
                if let Some(to) = move_index(len, from, down) {
                    self.move_tab_to_space(TabId(tab.get()), id, to);
                }
            }
            RowTarget::Pane(_) => return,
        }
        if let Some(nav) = self.sidebar_nav() {
            self.sidebar_reveal(&nav, row);
        }
        self.sidebar_paint.mark_dirty();
        self.window.request_redraw();
    }
}

#[cfg(test)]
#[allow(
    clippy::float_cmp,
    reason = "the inputs are exact binary fractions, so the results compare exactly"
)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_is_four_ink_edges_of_one_and_a_half_points_inside_the_row() {
        let row = PtRect::new(0.0, 100.0, 220.0, 24.0);
        let edges = focus_ring(row, 2.0, 0x001a_1210);
        // Top and bottom span the row; the sides sit between them, so nothing overlaps.
        assert_eq!(edges[0].rect.y1 - edges[0].rect.y0, 3.0);
        assert_eq!(edges[1].rect.y1 - edges[1].rect.y0, 3.0);
        assert_eq!(edges[0].rect.x1, 440.0);
        assert_eq!(edges[2].rect.y0, edges[0].rect.y1);
        assert_eq!(edges[2].rect.y1, edges[1].rect.y0);
        assert_eq!(edges[3].rect.x1, 440.0);
        assert_eq!(edges[3].rect.x1 - edges[3].rect.x0, 3.0);
        // Inside the row: no edge leaves it.
        for e in &edges {
            assert!(e.rect.x0 >= 0.0 && e.rect.x1 <= 440.0);
            assert!(e.rect.y0 >= 200.0 && e.rect.y1 <= 248.0);
            assert!(e.lit && e.colour[3] == 1.0);
        }
    }

    #[test]
    fn a_tiny_row_never_gets_edges_wider_than_half_of_it() {
        let edges = focus_ring(PtRect::new(0.0, 0.0, 2.0, 2.0), 1.0, 0x00ff_ffff);
        for e in &edges {
            assert!(e.rect.x1 >= e.rect.x0 && e.rect.y1 >= e.rect.y0);
        }
    }

    #[test]
    fn every_path_that_changes_the_sidebar_rechecks_the_focus_mode() {
        // Every path that changes the sidebar re-checks it, and a swallowed focus key leaves a
        // carried lamp alone.
        let glue = include_str!("sidebar_glue.rs");
        let at = glue.find("pub(crate) fn sidebar_changed").unwrap();
        assert!(glue[at..at + 600].contains("sidebar_focus_validate("));
        let input = include_str!("input.rs");
        let at = input.find("// shortcuts are classified below.").unwrap();
        assert!(input[at..at + 250].contains("carry.held()"));
        assert!(input[at..at + 250].contains("!self.sidebar_focus_active()"));
    }

    #[test]
    fn the_ime_entry_points_are_gated_by_focus_mode() {
        // `ime_commit` and `ime_preedit_sel` are the only ways composed text reaches the PTY
        // (the key handler sends nothing in focus mode): both must test the focus first.
        let src = include_str!("ime.rs");
        for name in ["fn ime_preedit_sel(", "fn ime_commit("] {
            let at = src.find(name).expect(name);
            let body = &src[at..at + 600];
            assert!(
                body.contains("sidebar_focus_active()"),
                "{name} is not gated by the sidebar's focus mode"
            );
        }
    }
}
