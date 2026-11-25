//! The app side of the sidebar model (D-SB-j, FR-SB-1, D-SB-r, D-SB-ai).
//!
//! One `inkterm_workspace::Sidebar` per window is held in [`Model`]. It decides the tab order,
//! the shown tab and the pane limits. [`Window`] keeps its flat tab list as storage for split
//! trees and titles. Every change of tab membership, tab order or shown tab goes through the
//! functions below: they ask the sidebar first (`Sidebar::apply`, `can_add_pane`, `can_add_tab`),
//! then mirror the result into the window, so a refused change touches neither side.
//!
//! Only this module and [`super::window`] (its own storage) call the window's tab mutators
//! outside tests; `hook_guard` below keeps it that way.

use std::ops::Range;

use inkterm_workspace::space::{MAX_PANES_PER_TAB, MAX_PANES_PER_WINDOW};
use inkterm_workspace::space::{PaneTarget, Removal};
use inkterm_workspace::{
    Applied, Command, Error as SidebarError, PaneRef, PaneStatus, Sidebar, SpaceId, TabRef,
};

use crate::close::{self, Scope};

use super::geom::Direction;
use super::model::{Model, SplitRefused, alloc_id};
use super::tab::{PaneClose, Tab, TabId};
use super::tree::PaneId;
use super::window::{Window, WindowId, cycle_target, number_target};

/// The sidebar id of an app tab.
pub(crate) fn tab_ref(id: TabId) -> TabRef {
    TabRef::new(id.0)
}

/// The sidebar id of an app pane.
pub(crate) fn pane_ref(id: PaneId) -> PaneRef {
    PaneRef::new(id.0)
}

/// How a tab is chosen for showing. Every variant resolves to `Command::SelectTab`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabNav {
    /// Next (`true`) or previous tab of the shown space, wrapping (Cmd+Shift+] / [).
    Cycle(bool),
    /// Cmd+1..8 select tabs 1..8 (1-based) of the shown space; Cmd+9 selects its last tab
    /// (`Number(9)`).
    Number(usize),
    /// A tab by its 0-based FLAT index in the window (tab bar clicks, sidebar rows, drops). The
    /// tab may belong to another space: showing it switches the space.
    Index(usize),
}

/// Where a dragged pane goes (FR-SB-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaneDrop {
    /// Into an existing tab, as a split right of its focused pane.
    IntoTab(TabId),
    /// Into a new tab of `space`, before the tab at `index` of that space as it is now (the end
    /// when `index` is past the last tab).
    NewTab { space: SpaceId, index: usize },
}

/// What [`Model::move_pane`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct PaneMoved {
    /// The pane moved (`false`: the drop was onto its own tab, nothing changed).
    pub moved: bool,
    /// The pane was its tab's last one: the source tab closed.
    pub tab_closed: bool,
    /// The source tab was its space's last one: the space closed too.
    pub space_closed: bool,
}

/// Builds the sidebar of a window from its tabs, in order (FR-SB-1). Used when a window is
/// created from a stored layout. The shown tab is the window's active tab.
///
/// # Errors
/// The window holds more than [`MAX_PANES_PER_WINDOW`] panes, or ids repeat.
pub(crate) fn sidebar_from_window(window: &Window) -> Result<Sidebar, SidebarError> {
    let mut sidebar = Sidebar::new();
    for (i, tab) in window.tabs().iter().enumerate() {
        let panes = tab.panes();
        let (first, rest) = panes
            .split_first()
            .ok_or(SidebarError::UnknownTab(tab_ref(tab.id)))?;
        if i == 0 {
            sidebar.apply(Command::AddSpace {
                cwd: None,
                tab: tab_ref(tab.id),
                pane: pane_ref(*first),
            })?;
        } else {
            let space = active_space_of(&sidebar)?;
            sidebar.apply(Command::AddTab {
                space,
                tab: tab_ref(tab.id),
                pane: pane_ref(*first),
            })?;
        }
        for pane in rest {
            sidebar.apply(Command::AddPane {
                tab: tab_ref(tab.id),
                pane: pane_ref(*pane),
            })?;
        }
    }
    if let Some(active) = window.tabs().get(window.active_index()) {
        sidebar.apply(Command::SelectTab(tab_ref(active.id)))?;
    }
    Ok(sidebar)
}

fn active_space_of(sidebar: &Sidebar) -> Result<SpaceId, SidebarError> {
    sidebar
        .workspaces()
        .active_space()
        .map(inkterm_workspace::Space::id)
        .ok_or(SidebarError::UnknownSpace(SpaceId::new(0)))
}

/// Maps a refusal of the sidebar to the app's split refusal.
fn refused(error: SidebarError) -> SplitRefused {
    match error {
        SidebarError::TabFull { .. } => SplitRefused::TabFull,
        SidebarError::WindowFull { .. } => SplitRefused::WindowFull,
        _ => SplitRefused::TooSmall,
    }
}

impl Model {
    /// Applies a command to the window's sidebar.
    fn sidebar_apply(&mut self, command: Command) -> Result<Applied, SidebarError> {
        let applied = self.sidebar.apply(command)?;
        if applied.changed {
            self.sidebar_moved();
        }
        Ok(applied)
    }

    /// Records that the sidebar's structure changed (M2).
    fn sidebar_moved(&mut self) {
        self.sidebar_rev = self.sidebar_rev.wrapping_add(1);
    }

    /// The shown space of the sidebar.
    pub(crate) fn space_id(&self) -> Option<SpaceId> {
        self.sidebar
            .workspaces()
            .active_space()
            .map(inkterm_workspace::Space::id)
    }

    /// The flat index range of the active space's tabs in the window's tab list (FR-SB-1: the
    /// window stores every space's tabs in `flat_tabs()` order, so a space is a contiguous
    /// range). Everything drawn, numbered or cycled uses this range; pane lookup, counts and
    /// scans use the whole list. The one adapter between space-local and flat indices: a
    /// tab's local index is `flat - range.start`.
    ///
    /// The whole list when the sidebar and the window disagree on the tab count (a bug the
    /// mirror check catches in tests), so a bar never reads past the window.
    pub(crate) fn space_range(&self) -> Range<usize> {
        let all = self.window.tabs().len();
        let workspaces = self.sidebar.workspaces();
        if workspaces.tab_count() != all {
            debug_assert_eq!(
                workspaces.tab_count(),
                all,
                "the sidebar and the window disagree on the tab count"
            );
            tracing::error!(
                sidebar_tabs = workspaces.tab_count(),
                window_tabs = all,
                "sidebar and window disagree on the tab count; using the whole list"
            );
            return 0..all;
        }
        let spaces = workspaces.spaces();
        let active = workspaces.active_index().min(spaces.len());
        let start: usize = spaces[..active].iter().map(|s| s.tabs().len()).sum();
        let len = spaces.get(active).map_or(0, |s| s.tabs().len());
        start..start + len
    }

    /// How many tabs the space holding `tab` has (not the shown space's: a tab row of a hidden
    /// space may be closed from the sidebar). 0 for an unknown tab.
    pub(crate) fn tabs_in_space_of(&self, tab: TabId) -> usize {
        let ws = self.sidebar.workspaces();
        ws.space_of_tab(tab_ref(tab))
            .and_then(|s| ws.space(s))
            .map_or(0, |s| s.tabs().len())
    }

    /// The dialog scope of closing `tab` (the tab-bar close button, a tab row): the window when
    /// it is the window's only tab, the workspace when it is its own space's only tab, else
    /// the tab.
    pub(crate) fn tab_close_scope(&self, tab: TabId) -> Scope {
        if self.window.tabs().len() == 1 {
            Scope::Window
        } else if self.tabs_in_space_of(tab) == 1 {
            Scope::Workspace
        } else {
            Scope::Tab
        }
    }

    /// The dialog scope of Cmd+W or a pane row's close button on `pane`, by the pane's own
    /// tab and space (see [`close::pane_scope`]).
    pub(crate) fn pane_close_scope(&self, pane: PaneId) -> Scope {
        let tab = self.window.tab_of(pane);
        close::pane_scope(
            tab.is_none_or(|t| t.panes().len() == 1),
            self.window.tabs().len(),
            tab.map_or(0, |t| self.tabs_in_space_of(t.id)),
        )
    }

    /// A key of the sidebar's structure: which spaces, tabs and panes exist, in which order. It
    /// ignores names, marks and statuses, so a drag in progress can tell that the rows it
    /// resolved against are gone (a shell exited, a tab moved) without a status write cancelling it.
    pub(crate) fn sidebar_structure(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        for space in self.sidebar.workspaces().spaces() {
            space.id().hash(&mut h);
            for tab in space.tabs() {
                tab.id().hash(&mut h);
                tab.panes().hash(&mut h);
            }
            u8::MAX.hash(&mut h);
        }
        h.finish()
    }

    /// The tabs of the active space, in order.
    #[allow(
        dead_code,
        reason = "read by the space tests; the drawn set uses space_range"
    )]
    pub(crate) fn space_tabs(&self) -> &[Tab] {
        self.window.tabs().get(self.space_range()).unwrap_or(&[])
    }

    /// Keeps the window's active tab equal to the sidebar's shown tab (derived, FR-SB-1).
    fn sync_active(&mut self) {
        let Some(shown) = self.sidebar.workspaces().shown_tab() else {
            return;
        };
        let index = self
            .window
            .tabs()
            .iter()
            .position(|t| tab_ref(t.id) == shown);
        if let Some(index) = index.filter(|i| *i != self.window.active_index()) {
            self.window.select(index);
        }
    }

    /// Shows a tab by index through the sidebar. `false` for an unknown index.
    fn show_index(&mut self, index: usize) -> bool {
        let Some(tab) = self.window.tabs().get(index).map(|t| tab_ref(t.id)) else {
            return false;
        };
        if self.sidebar_apply(Command::SelectTab(tab)).is_err() {
            return false;
        }
        self.sync_active();
        true
    }

    /// Chooses the tab a navigation names and shows it (FR-SB-1: cycling and numbering address
    /// the shown space's tabs only). `false` when there is no such tab.
    pub(crate) fn navigate(&mut self, nav: TabNav) -> bool {
        let scope = self.space_range();
        let target = match nav {
            TabNav::Cycle(forward) => cycle_target(&scope, self.window.active_index(), forward),
            TabNav::Number(number) => number_target(&scope, number),
            TabNav::Index(index) => Some(index),
        };
        target.is_some_and(|index| self.show_index(index))
    }

    /// Adds a tab with one pane at the end of the active space and shows it (D272: refused, and
    /// no pane is created, when the window is full).
    pub(crate) fn attach_tab(&mut self, tab: Tab) -> Result<(), SplitRefused> {
        self.sidebar.can_add_tab().map_err(refused)?;
        let space = self.space_id().ok_or(SplitRefused::TooSmall)?;
        // The new tab ends the active space: its flat position is the space's range end.
        let at = self.space_range().end;
        let (id, pane) = (tab.id, tab.focused());
        self.sidebar_apply(Command::AddTab {
            space,
            tab: tab_ref(id),
            pane: pane_ref(pane),
        })
        .map_err(refused)?;
        self.window.insert_tab(at, tab);
        self.sync_active();
        Ok(())
    }

    /// Adds a space after the shown one, holding `tab` with its one pane, and shows it (D274;
    /// refused, and no pane is created, when the window is full). `cwd` names the space until
    /// it is renamed (D273). Returns the new space.
    pub(crate) fn attach_space(
        &mut self,
        tab: Tab,
        cwd: Option<String>,
    ) -> Result<SpaceId, SplitRefused> {
        self.sidebar.can_add_tab().map_err(refused)?;
        // The new space sits right after the shown one, so its tab follows the shown space's.
        let at = self.space_range().end;
        let (id, pane) = (tab.id, tab.focused());
        self.sidebar_apply(Command::AddSpace {
            cwd,
            tab: tab_ref(id),
            pane: pane_ref(pane),
        })
        .map_err(refused)?;
        self.window.insert_tab(at, tab);
        self.sync_active();
        self.space_id().ok_or(SplitRefused::TooSmall)
    }

    /// New workspace: a space after the shown one with one fresh tab and pane, shown (D274).
    /// Refused, with nothing changed and no pane created, when the window is full.
    pub(crate) fn new_space(&mut self, cwd: Option<String>) -> Result<PaneId, SplitRefused> {
        let pane = PaneId(alloc_id());
        self.attach_space(Tab::new(TabId(alloc_id()), pane), cwd)?;
        Ok(pane)
    }

    /// Shows a space, with the tab it last showed. `false` for an unknown space.
    #[allow(
        dead_code,
        reason = "the space switcher is wired in P6/P7; tests drive it"
    )]
    pub(crate) fn select_space(&mut self, space: SpaceId) -> bool {
        if self.sidebar_apply(Command::SelectSpace(space)).is_err() {
            return false;
        }
        self.sync_active();
        true
    }

    /// Adds a pane to the active tab in the split direction (D272: refused, and nothing
    /// changes, when the tab or the window is full). `split` returns `false` when the
    /// geometry refuses.
    pub(crate) fn attach_split(
        &mut self,
        split: impl FnOnce(&mut Tab) -> bool,
        pane: PaneId,
    ) -> Result<(), SplitRefused> {
        let tab = self.window.active_tab().ok_or(SplitRefused::TooSmall)?.id;
        self.sidebar.can_add_pane(tab_ref(tab)).map_err(refused)?;
        // The sidebar goes first: if it refuses, the tab tree is untouched.
        self.sidebar_apply(Command::AddPane {
            tab: tab_ref(tab),
            pane: pane_ref(pane),
        })
        .map_err(refused)?;
        let split_ok = match self.window.active_tab_mut() {
            Some(active) => split(active),
            None => false,
        };
        if !split_ok {
            // Roll the sidebar back so both sides still agree on the pane list.
            self.detach_pane(pane);
            return Err(SplitRefused::TooSmall);
        }
        Ok(())
    }

    /// Removes a pane from its tab through the sidebar. The window's tab tree is updated by
    /// the caller (`Tab::close_pane`). The sidebar refuses only a pane it does not hold, which
    /// is a bug in the caller: the check is a debug assertion, the release build ignores it.
    pub(crate) fn detach_pane(&mut self, pane: PaneId) {
        let result = self.sidebar_apply(Command::RemovePane(pane_ref(pane)));
        debug_assert!(
            result.is_ok(),
            "sidebar RemovePane for pane {pane:?} refused: {result:?}"
        );
    }

    /// Removes a tab through the sidebar and from storage. The window's active tab follows the
    /// sidebar's shown tab (when the tab was its space's last, the space goes with it and the
    /// shown tab may sit in another space). The caller refuses to remove the window's last tab.
    pub(crate) fn detach_tab(&mut self, tab: TabId) -> Option<Tab> {
        self.window.index_of(tab)?;
        self.sidebar_apply(Command::RemoveTab(tab_ref(tab))).ok()?;
        self.remove_tab_storage(tab)
    }

    /// Takes a tab out of the window's storage after the sidebar dropped it, and follows the
    /// sidebar's shown tab. `Window::remove_tab` shows a neighbour and clears its marks; with
    /// several spaces that neighbour may not be the shown tab, so the marks of the others are
    /// put back.
    fn remove_tab_storage(&mut self, tab: TabId) -> Option<Tab> {
        let marks: Vec<(TabId, bool, bool)> = self
            .window
            .tabs()
            .iter()
            .map(|t| (t.id, t.activity, t.bell))
            .collect();
        let removed = self.window.remove_tab(tab);
        self.sync_active();
        let shown = self.window.active_tab().map(|t| t.id);
        for (id, activity, bell) in marks {
            if Some(id) != shown
                && let Some(t) = self.window.tab_mut(id)
            {
                t.activity = activity;
                t.bell = bell;
            }
        }
        removed
    }

    /// Puts the window's tabs in the sidebar's `flat_tabs()` order (after a move of a space or
    /// of a tab between spaces) and keeps the shown tab shown.
    fn mirror_order(&mut self) {
        let order: Vec<TabId> = self
            .sidebar
            .workspaces()
            .flat_tabs()
            .iter()
            .map(|r| TabId(r.get()))
            .collect();
        let arranged = self.window.arrange(&order);
        debug_assert!(arranged, "the sidebar and the window hold different tabs");
        self.sync_active();
    }

    /// Moves a space to position `to` of the space list (clamped), taking its tabs with it in
    /// the window's order (FR-SB-10). The shown space stays shown. `false` when nothing moves.
    pub(crate) fn move_space(&mut self, space: SpaceId, to: usize) -> bool {
        let ws = self.sidebar.workspaces();
        let Some(from) = ws.spaces().iter().position(|s| s.id() == space) else {
            return false;
        };
        if from == to.min(ws.len().saturating_sub(1)) {
            return false;
        }
        if self
            .sidebar_apply(Command::MoveSpace { space, to })
            .is_err()
        {
            return false;
        }
        self.mirror_order();
        true
    }

    /// Moves a tab to `index` of `space` (clamped; `usize::MAX` is the end), within or between
    /// spaces (FR-SB-10). `index` counts the target's tabs as they are once the tab has left
    /// its own space (as `Command::MoveTab`). The target's shown tab stays shown and the moved
    /// tab does not become shown (D-SB-g); a source space left empty closes. `false`, with
    /// nothing changed, for an unknown tab or space or a move that changes nothing.
    pub(crate) fn move_tab_to_space(&mut self, tab: TabId, space: SpaceId, index: usize) -> bool {
        if self.window.index_of(tab).is_none() {
            return false;
        }
        let command = Command::MoveTab {
            tab: tab_ref(tab),
            to_space: space,
            index,
        };
        // `changed` compares the whole sidebar, so a move that changes membership but not the
        // flat order (the last tab of A to the front of B) still counts.
        match self.sidebar_apply(command) {
            Ok(applied) if applied.changed => {}
            _ => return false,
        }
        self.mirror_order();
        true
    }

    /// Renames `space` (FR-SB-9): an empty or control-only name returns it to the automatic
    /// name. `false` for an unknown space or when nothing changed.
    pub(crate) fn rename_space(&mut self, space: SpaceId, name: &str) -> bool {
        let command = Command::RenameSpace {
            space,
            name: name.to_owned(),
        };
        matches!(self.sidebar_apply(command), Ok(applied) if applied.changed)
    }

    /// Moves `tab` into a new workspace after the shown one and shows it, without starting a
    /// shell (the tab keeps its panes). Adds no pane, so the window limit does not apply.
    /// `false`, with nothing changed, for an unknown tab or a space's only tab.
    pub(crate) fn move_tab_to_new_space(&mut self, tab: TabId, cwd: Option<String>) -> bool {
        if self.window.index_of(tab).is_none() {
            return false;
        }
        match self.sidebar_apply(Command::MoveTabToNewSpace {
            tab: tab_ref(tab),
            cwd,
        }) {
            Ok(applied) if applied.changed => {}
            _ => return false,
        }
        self.mirror_order();
        true
    }

    /// Moves `pane` within the window (FR-SB-10, D283): into another tab as a split right of
    /// that tab's focused pane, or into a new tab of a space. The pane keeps its process,
    /// scrollback, name and status (only the model changes). A source tab left empty closes,
    /// and its space with it when it was the space's last tab. Refused, with nothing changed,
    /// when the target tab is full or the split does not fit.
    pub(crate) fn move_pane(
        &mut self,
        pane: PaneId,
        drop: PaneDrop,
    ) -> Result<PaneMoved, SplitRefused> {
        let source = self.window.tab_of(pane).ok_or(SplitRefused::TooSmall)?.id;
        let snapshot = self.sidebar.clone();
        let mut anchor = None;
        let mut fresh = None;
        let target = match drop {
            PaneDrop::IntoTab(dest) => {
                if dest == source {
                    return Ok(PaneMoved::default());
                }
                let dest_tab = self.window.tab(dest).ok_or(SplitRefused::TooSmall)?;
                if dest_tab.panes().len() >= MAX_PANES_PER_TAB {
                    return Err(SplitRefused::TabFull);
                }
                if !dest_tab.can_split(Direction::Right, &self.viewport()) {
                    return Err(SplitRefused::TooSmall);
                }
                PaneTarget::Tab(tab_ref(dest))
            }
            PaneDrop::NewTab { space, index } => {
                let target_space = self
                    .sidebar
                    .workspaces()
                    .space(space)
                    .ok_or(SplitRefused::TooSmall)?;
                anchor = target_space
                    .tabs()
                    .get(index)
                    .map(inkterm_workspace::space::Tab::id);
                let id = TabId(alloc_id());
                fresh = Some((space, id));
                PaneTarget::NewTab {
                    space,
                    tab: tab_ref(id),
                }
            }
        };
        let applied = self
            .sidebar_apply(Command::MovePane {
                pane: pane_ref(pane),
                target,
            })
            .map_err(refused)?;
        // Storage: the pane joins its new tab, then leaves the old one.
        let joined = match (drop, fresh) {
            (PaneDrop::IntoTab(dest), _) => self
                .window
                .tab_mut(dest)
                .is_some_and(|t| t.split(Direction::Right, pane)),
            (PaneDrop::NewTab { .. }, Some((_, id))) => {
                let at = self.window.tabs().len();
                self.window.insert_tab(at, Tab::new(id, pane));
                true
            }
            (PaneDrop::NewTab { .. }, None) => false,
        };
        if !joined {
            self.sidebar = snapshot;
            self.sidebar_moved();
            return Err(SplitRefused::TooSmall);
        }
        let mut moved = PaneMoved {
            moved: true,
            ..PaneMoved::default()
        };
        let closed = self.window.tab_mut(source).map(|t| t.close_pane(pane));
        if closed == Some(PaneClose::LastPane) {
            self.remove_tab_storage(source);
            moved.tab_closed = true;
            moved.space_closed = applied.removal == Removal::Space;
        }
        // A new tab goes where it was dropped, not at the end of its space. When the anchor
        // is the source tab and it closed, its place is still the slot (the tabs before it did
        // not move).
        if let Some((space, new_id)) = fresh
            && let Some(len) = self
                .sidebar
                .workspaces()
                .space(space)
                .map(|s| s.tabs().len())
        {
            let at = match (drop, anchor) {
                (PaneDrop::NewTab { index, .. }, anchor) => anchor
                    .and_then(|a| {
                        self.sidebar
                            .workspaces()
                            .space(space)
                            .and_then(|s| s.tabs().iter().position(|t| t.id() == a))
                    })
                    .unwrap_or_else(|| index.min(len - 1)),
                _ => len - 1,
            };
            if at + 1 < len {
                let _ = self.sidebar_apply(Command::MoveTab {
                    tab: tab_ref(new_id),
                    to_space: space,
                    index: at,
                });
            }
        }
        self.mirror_order();
        Ok(moved)
    }

    /// Moves a tab within the shown space (drag reorder, FR-SB-10). `from` and `to` are flat
    /// window indices; `to` is clamped into the space and `from` must lie in it. The shown tab
    /// stays shown. `false` when nothing moves, as for [`Window::reorder`].
    pub(crate) fn reorder_tabs(&mut self, from: usize, to: usize) -> bool {
        let scope = self.space_range();
        if !scope.contains(&from) {
            return false;
        }
        let to = to.clamp(scope.start, scope.end - 1);
        if from == to {
            return false;
        }
        let Some(space) = self.space_id() else {
            return false;
        };
        let tab = tab_ref(self.window.tabs()[from].id);
        if self
            .sidebar_apply(Command::MoveTab {
                tab,
                to_space: space,
                index: to - scope.start,
            })
            .is_err()
        {
            return false;
        }
        let moved = self.window.reorder(from, to);
        self.sync_active();
        moved
    }

    /// The sidebar statuses of the panes of `tab`, read before the tab leaves this window (B-009,
    /// D-SB-l). Empty when the window has no such tab.
    pub(crate) fn tab_statuses(&self, tab: TabId) -> Vec<(PaneRef, PaneStatus)> {
        let Some(panes) = self.window.tab(tab).map(Tab::panes) else {
            return Vec::new();
        };
        panes
            .iter()
            .map(|p| (pane_ref(*p), self.sidebar.status().pane(pane_ref(*p))))
            .collect()
    }

    /// Whether a tab of `panes` panes fits this window's active space (D272, D-SB-z), without
    /// changing anything. The tab limit is 16 panes, the window limit 64.
    pub(crate) fn can_receive_tab(&self, panes: usize) -> Result<(), SplitRefused> {
        if panes > MAX_PANES_PER_TAB {
            return Err(SplitRefused::TabFull);
        }
        if self.sidebar.workspaces().pane_count() + panes > MAX_PANES_PER_WINDOW {
            return Err(SplitRefused::WindowFull);
        }
        self.space_id().map(|_| ()).ok_or(SplitRefused::TooSmall)
    }

    /// Adds a tab moved in from another window (B-009, D-SB-z). It joins the ACTIVE space at
    /// `index` of the window's tab order (clamped into that space) with the statuses of its
    /// panes; the window's shown tab stays shown (D-SB-g). On error nothing changes and the
    /// tab is handed back.
    pub(crate) fn receive_tab(
        &mut self,
        tab: Tab,
        index: usize,
        statuses: &[(PaneRef, PaneStatus)],
    ) -> Result<(), (SplitRefused, Box<Tab>)> {
        if let Err(e) = self.can_receive_tab(tab.panes().len()) {
            return Err((e, Box::new(tab)));
        }
        let before = self.sidebar.clone();
        match self.add_moved_tab(&tab, index, statuses) {
            Ok(flat) => {
                self.window.insert_tab(flat, tab);
                self.sync_active();
                self.sidebar_moved();
                Ok(())
            }
            Err(e) => {
                self.sidebar = before;
                Err((refused(e), Box::new(tab)))
            }
        }
    }

    /// The sidebar part of [`Self::receive_tab`]. Returns the flat index the tab takes in the
    /// window. The caller restores the sidebar when this fails.
    fn add_moved_tab(
        &mut self,
        tab: &Tab,
        index: usize,
        statuses: &[(PaneRef, PaneStatus)],
    ) -> Result<usize, SidebarError> {
        let id = tab_ref(tab.id);
        let space = self
            .space_id()
            .ok_or(SidebarError::UnknownSpace(SpaceId::new(0)))?;
        let shown = self.sidebar.workspaces().shown_tab();
        let panes = tab.panes();
        let (first, rest) = panes.split_first().ok_or(SidebarError::UnknownTab(id))?;
        self.sidebar.apply(Command::AddTab {
            space,
            tab: id,
            pane: pane_ref(*first),
        })?;
        for pane in rest {
            self.sidebar.apply(Command::AddPane {
                tab: id,
                pane: pane_ref(*pane),
            })?;
        }
        for (pane, status) in statuses {
            self.sidebar.import_status(*pane, *status)?;
        }
        // AddTab shows the new tab; the window's shown tab stays shown (D-SB-g).
        if let Some(shown) = shown {
            self.sidebar.apply(Command::SelectTab(shown))?;
        }
        // The new tab is the last of the active space: its flat offset is the tabs before it.
        let workspaces = self.sidebar.workspaces();
        let active = workspaces.active_index();
        let offset: usize = workspaces.spaces()[..active]
            .iter()
            .map(|s| s.tabs().len())
            .sum();
        let others = workspaces
            .active_space()
            .map_or(0, |s| s.tabs().len().saturating_sub(1));
        let within = index.clamp(offset, offset + others) - offset;
        self.sidebar.apply(Command::MoveTab {
            tab: id,
            to_space: space,
            index: within,
        })?;
        Ok(offset + within)
    }

    /// Replaces the window with one holding `tab` alone, for a window opened by a tab move
    /// (B-009, D-SB-z). The sidebar is rebuilt from it and the statuses of its panes are set.
    /// Nothing changes on error.
    pub(crate) fn adopt_window(
        &mut self,
        tab: Tab,
        statuses: &[(PaneRef, PaneStatus)],
    ) -> Result<(), SidebarError> {
        let window = Window::new(WindowId(alloc_id()), tab);
        let mut sidebar = sidebar_from_window(&window)?;
        for (pane, status) in statuses {
            sidebar.import_status(*pane, *status)?;
        }
        self.window = window;
        self.sidebar = sidebar;
        self.sidebar_moved();
        Ok(())
    }

    /// Replaces the window with a stored layout, rebuilding its sidebar (D-SB-j). Returns the
    /// old window and sidebar for [`Model::restore_window`]. Nothing changes on error.
    pub(crate) fn replace_window(
        &mut self,
        window: Window,
    ) -> Result<(Window, Sidebar), SidebarError> {
        let sidebar = sidebar_from_window(&window)?;
        let old_sidebar = std::mem::replace(&mut self.sidebar, sidebar);
        let old_window = std::mem::replace(&mut self.window, window);
        self.sidebar_moved();
        Ok((old_window, old_sidebar))
    }

    /// Puts back a window and sidebar taken by [`Model::replace_window`].
    pub(crate) fn restore_window(&mut self, old: (Window, Sidebar)) {
        self.window = old.0;
        self.sidebar = old.1;
        self.sidebar_moved();
    }

    /// Installs the sidebar a session restore built (spaces, names, shown tab, overrides) in
    /// place of the one [`Self::replace_window`] derived from the tabs alone. It is kept only
    /// when it lists the window's tabs in the same order, with the same shown tab, the same
    /// pane count and the same pane set in each tab; otherwise the derived sidebar stays.
    /// Returns whether it was installed.
    pub(crate) fn install_restored_sidebar(&mut self, sidebar: Sidebar) -> bool {
        let tabs: Vec<TabRef> = self.window.tabs().iter().map(|t| tab_ref(t.id)).collect();
        let shown = self
            .window
            .tabs()
            .get(self.window.active_index())
            .map(|t| tab_ref(t.id));
        let panes: usize = self.window.tabs().iter().map(|t| t.panes().len()).sum();
        let tab_panes_match = self.window.tabs().iter().all(|t| {
            let app: Vec<PaneRef> = t.panes().iter().map(|p| pane_ref(*p)).collect();
            sidebar.workspaces().tab(tab_ref(t.id)).is_some_and(|st| {
                st.panes().len() == app.len() && app.iter().all(|p| st.panes().contains(p))
            })
        });
        let same = sidebar.workspaces().flat_tabs() == tabs
            && sidebar.workspaces().shown_tab() == shown
            && sidebar.workspaces().pane_count() == panes
            && tab_panes_match;
        if same {
            self.sidebar = sidebar;
            self.sidebar_moved();
        }
        same
    }

    /// Checks the sidebar against the window: the same tabs in the same order, the same shown
    /// tab, and equal pane counts (T-SB-MODEL). Used by tests after every operation.
    #[cfg(test)]
    pub(crate) fn assert_mirror(&self) {
        let flat = self.sidebar.workspaces().flat_tabs();
        let tabs: Vec<TabRef> = self.window.tabs().iter().map(|t| tab_ref(t.id)).collect();
        assert_eq!(tabs, flat, "window order equals flat_tabs");
        assert_eq!(
            self.sidebar.workspaces().shown_tab(),
            self.window.active_tab().map(|t| tab_ref(t.id)),
            "active equals shown_tab"
        );
        let app_panes: usize = self.window.tabs().iter().map(|t| t.panes().len()).sum();
        assert_eq!(
            app_panes,
            self.sidebar.workspaces().pane_count(),
            "pane counts"
        );
        assert!(app_panes <= MAX_PANES_PER_WINDOW);
        for tab in self.window.tabs() {
            assert!(tab.panes().len() <= MAX_PANES_PER_TAB);
        }
        // The shown space is a contiguous flat range holding exactly its tabs, the shown tab
        // among them; every space is non-empty and the spaces partition the list.
        let range = self.space_range();
        let shown_space: Vec<TabRef> = self
            .sidebar
            .workspaces()
            .active_space()
            .map(|s| {
                s.tabs()
                    .iter()
                    .map(inkterm_workspace::space::Tab::id)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            &flat[range.clone()],
            shown_space.as_slice(),
            "range is the space"
        );
        assert!(
            range.contains(&self.window.active_index()),
            "shown tab is in the space"
        );
        for space in self.sidebar.workspaces().spaces() {
            assert!(!space.tabs().is_empty(), "no empty space");
        }
        for cell in self.tab_cells() {
            assert!(range.contains(&cell.index), "only the shown space is drawn");
        }
    }
}

#[cfg(test)]
mod model_tests {
    //! T-SB-MODEL (app side): the window mirrors the sidebar after every operation, the pane
    //! limits hold per tab and per window, and a refused change leaves both sides unchanged.
    use super::*;
    use crate::layout::geom::Direction;
    use crate::layout::model::Metrics;
    use crate::layout::window::TabBarMode;
    use inkterm_workspace::Event;
    use inkterm_workspace::space::{MAX_PANES_PER_TAB, MAX_PANES_PER_WINDOW};
    use proptest::prelude::*;

    fn metrics() -> Metrics {
        Metrics {
            scale: 2.0,
            width_px: 40_000,
            height_px: 40_000,
            cell_w: 4,
            cell_h: 4,
            desk_margin_pt: 0.0,
            title_inset_pt: 28.0,
            padding_pt: 14.0,
        }
    }

    /// Splits the active tab until it holds `n` panes; panics if the model refuses earlier.
    fn fill_active_tab(m: &mut Model, n: usize) {
        let mut right = true;
        while m.active().panes().len() < n {
            let dir = if right {
                Direction::Right
            } else {
                Direction::Down
            };
            m.split(dir).expect("split below the tab limit");
            right = !right;
        }
    }

    #[derive(Debug, Clone)]
    enum Op {
        NewTab,
        Split(bool),
        Close(usize),
        CloseTab(usize),
        Cycle(bool),
        Number(usize),
        Index(usize),
        Reorder(usize, usize),
        AddSpace,
        SelectSpace(usize),
        RemoveSpace(usize),
        MoveSpace(usize, usize),
        MoveTabToSpace(usize, usize, usize),
        MoveTabToNewSpace(usize),
        MovePaneIntoTab(usize, usize),
        MovePaneNewTab(usize, usize, usize),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            3 => Just(Op::NewTab),
            4 => any::<bool>().prop_map(Op::Split),
            1 => (0..64usize).prop_map(Op::Close),
            1 => (0..16usize).prop_map(Op::CloseTab),
            2 => any::<bool>().prop_map(Op::Cycle),
            1 => (1..=9usize).prop_map(Op::Number),
            1 => (0..16usize).prop_map(Op::Index),
            1 => (0..16usize, 0..16usize).prop_map(|(a, b)| Op::Reorder(a, b)),
            2 => Just(Op::AddSpace),
            2 => (0..8usize).prop_map(Op::SelectSpace),
            1 => (0..8usize).prop_map(Op::RemoveSpace),
            2 => (0..8usize, 0..8usize).prop_map(|(a, b)| Op::MoveSpace(a, b)),
            3 => (0..16usize, 0..8usize, 0..6usize).prop_map(|(t, s, i)| Op::MoveTabToSpace(t, s, i)),
            2 => (0..16usize).prop_map(Op::MoveTabToNewSpace),
            2 => (0..64usize, 0..16usize).prop_map(|(p, t)| Op::MovePaneIntoTab(p, t)),
            2 => (0..64usize, 0..8usize, 0..6usize).prop_map(|(p, s, i)| Op::MovePaneNewTab(p, s, i)),
        ]
    }

    fn space_ids_of(m: &Model) -> Vec<SpaceId> {
        m.sidebar
            .workspaces()
            .spaces()
            .iter()
            .map(inkterm_workspace::Space::id)
            .collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(
            std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64)
        ))]

        #[test]
        fn random_sequences_keep_the_window_and_the_sidebar_equal(
            ops in proptest::collection::vec(op(), 1..120),
        ) {
            let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
            m.assert_mirror();
            for op in ops {
                match op {
                    Op::NewTab => {
                        let before = m.all_panes();
                        if m.new_tab().is_err() {
                            prop_assert_eq!(m.all_panes(), before, "a refused tab adds no pane");
                        }
                    }
                    Op::Split(right) => {
                        let dir = if right { Direction::Right } else { Direction::Down };
                        let _ = m.split(dir);
                    }
                    Op::Close(i) => {
                        let panes = m.all_panes();
                        if !panes.is_empty() {
                            let _ = m.close_pane(panes[i % panes.len()]);
                        }
                    }
                    Op::CloseTab(i) => {
                        let tabs: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
                        if tabs.len() > 1 {
                            let _ = m.close_tab(tabs[i % tabs.len()]);
                        }
                    }
                    Op::Cycle(forward) => {
                        let _ = m.navigate(TabNav::Cycle(forward));
                    }
                    Op::Number(n) => {
                        let _ = m.navigate(TabNav::Number(n));
                    }
                    Op::Index(i) => {
                        let _ = m.navigate(TabNav::Index(i));
                    }
                    Op::Reorder(a, b) => {
                        let _ = m.reorder_tabs(a, b);
                    }
                    Op::AddSpace => {
                        let before = m.all_panes();
                        let spaces = m.sidebar.workspaces().len();
                        let tab = Tab::new(TabId(alloc_id()), PaneId(alloc_id()));
                        if m.attach_space(tab, None).is_ok() {
                            prop_assert_eq!(m.sidebar.workspaces().len(), spaces + 1);
                        } else {
                            prop_assert_eq!(m.all_panes(), before, "a refused space adds no pane");
                        }
                    }
                    Op::SelectSpace(i) => {
                        let ids: Vec<SpaceId> = m
                            .sidebar
                            .workspaces()
                            .spaces()
                            .iter()
                            .map(inkterm_workspace::Space::id)
                            .collect();
                        let id = ids[i % ids.len()];
                        prop_assert!(m.select_space(id));
                        prop_assert_eq!(m.space_id(), Some(id));
                    }
                    Op::MoveSpace(a, b) => {
                        let ids = space_ids_of(&m);
                        let _ = m.move_space(ids[a % ids.len()], b);
                    }
                    Op::MoveTabToSpace(t, sp, i) => {
                        let tabs: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
                        let ids = space_ids_of(&m);
                        let shown = m.window.active_tab().map(|t| t.id);
                        let moved = m.move_tab_to_space(tabs[t % tabs.len()], ids[sp % ids.len()], i);
                        if moved && m.window.tab(tabs[t % tabs.len()]).is_some() {
                            // D-SB-g: a moved tab does not become shown unless it was.
                            if shown != Some(tabs[t % tabs.len()]) {
                                prop_assert_eq!(m.window.active_tab().map(|t| t.id), shown);
                            }
                        }
                    }
                    Op::MoveTabToNewSpace(t) => {
                        let tabs: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
                        let (panes, spaces) = (m.all_panes().len(), m.sidebar.workspaces().len());
                        let tab = tabs[t % tabs.len()];
                        let lone = m.tabs_in_space_of(tab) == 1;
                        let moved = m.move_tab_to_new_space(tab, None);
                        prop_assert_eq!(moved, !lone, "only a space's lone tab stays");
                        prop_assert_eq!(m.all_panes().len(), panes, "no pane starts or ends");
                        prop_assert_eq!(
                            m.sidebar.workspaces().len(),
                            spaces + usize::from(moved)
                        );
                    }
                    Op::MovePaneIntoTab(p, t) => {
                        let panes = m.all_panes();
                        let tabs: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
                        let count = panes.len();
                        let _ = m.move_pane(panes[p % count], PaneDrop::IntoTab(tabs[t % tabs.len()]));
                        prop_assert_eq!(m.all_panes().len(), count, "a move adds and drops no pane");
                    }
                    Op::MovePaneNewTab(p, sp, i) => {
                        let panes = m.all_panes();
                        let ids = space_ids_of(&m);
                        let count = panes.len();
                        let _ = m.move_pane(
                            panes[p % count],
                            PaneDrop::NewTab { space: ids[sp % ids.len()], index: i },
                        );
                        prop_assert_eq!(m.all_panes().len(), count, "a move adds and drops no pane");
                    }
                    Op::RemoveSpace(i) => {
                        // Closing every tab of a space removes it; the window keeps one tab.
                        let spaces: Vec<Vec<TabId>> = m
                            .sidebar
                            .workspaces()
                            .spaces()
                            .iter()
                            .map(|s| {
                                s.tabs()
                                    .iter()
                                    .filter_map(|t| {
                                        m.window.tabs().iter().map(|w| w.id).find(|w| tab_ref(*w) == t.id())
                                    })
                                    .collect()
                            })
                            .collect();
                        if spaces.len() > 1 {
                            let count = spaces.len();
                            for tab in &spaces[i % count] {
                                let _ = m.close_tab(*tab);
                            }
                            prop_assert_eq!(m.sidebar.workspaces().len(), count - 1);
                        }
                    }
                }
                m.assert_mirror();
            }
            // A rebuilt sidebar agrees with the window too (restore path, FR-SB-3).
            let rebuilt = sidebar_from_window(&m.window).expect("window within limits");
            prop_assert_eq!(rebuilt.workspaces().flat_tabs(), m.sidebar.workspaces().flat_tabs());
            prop_assert_eq!(rebuilt.workspaces().pane_count(), m.sidebar.workspaces().pane_count());
        }
    }

    #[test]
    fn a_tab_refuses_the_seventeenth_pane_and_nothing_changes() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        fill_active_tab(&mut m, MAX_PANES_PER_TAB);
        let before = m.all_panes();
        assert_eq!(m.split(Direction::Right), Err(SplitRefused::TabFull));
        assert_eq!(
            m.all_panes(),
            before,
            "no pane is added, so no PTY is spawned"
        );
        m.assert_mirror();
    }

    #[test]
    fn the_window_refuses_the_sixty_fifth_pane_across_tabs() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        fill_active_tab(&mut m, MAX_PANES_PER_TAB);
        while m.window.tabs().len() * MAX_PANES_PER_TAB < MAX_PANES_PER_WINDOW {
            m.new_tab().expect("room in the window");
            fill_active_tab(&mut m, MAX_PANES_PER_TAB);
        }
        assert_eq!(m.all_panes().len(), MAX_PANES_PER_WINDOW);
        let before = m.all_panes();
        assert_eq!(m.new_tab(), Err(SplitRefused::WindowFull));
        assert_eq!(m.all_panes(), before, "a refused tab adds no pane");
        assert_eq!(m.split(Direction::Right), Err(SplitRefused::TabFull));
        m.assert_mirror();
    }

    #[test]
    fn four_full_tabs_make_the_window_full() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        // Four full tabs make 64 panes; a fifth tab would pass the window limit.
        for _ in 0..(MAX_PANES_PER_WINDOW / MAX_PANES_PER_TAB) {
            fill_active_tab(&mut m, MAX_PANES_PER_TAB);
            if m.window.tabs().len() < MAX_PANES_PER_WINDOW / MAX_PANES_PER_TAB {
                m.new_tab().expect("room");
            }
        }
        assert_eq!(m.all_panes().len(), MAX_PANES_PER_WINDOW);
        m.navigate(TabNav::Index(0));
        m.assert_mirror();
    }

    #[test]
    fn navigation_follows_the_window_rules() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        assert!(
            !m.navigate(TabNav::Cycle(true)),
            "one tab: nothing to cycle"
        );
        m.new_tab().unwrap();
        m.new_tab().unwrap();
        assert!(m.navigate(TabNav::Number(9)), "Cmd+9 is the last tab");
        assert_eq!(m.window.active_index(), 2);
        assert!(!m.navigate(TabNav::Number(7)), "no tab 7 among 3");
        assert!(m.navigate(TabNav::Cycle(true)));
        assert_eq!(m.window.active_index(), 0, "wraps to the first");
        assert!(!m.navigate(TabNav::Index(5)));
        m.assert_mirror();
    }

    #[test]
    fn structure_changes_move_the_sidebar_revision() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        let before = m.sidebar_rev;
        m.new_tab().expect("second tab");
        assert_ne!(m.sidebar_rev, before, "a new tab is a sidebar change");
    }

    #[test]
    fn a_split_the_geometry_refuses_rolls_the_sidebar_back() {
        // A viewport with no room for a second pane: can_split is false, so attach_split has
        // already added the pane to the sidebar and must take it out again (D272 rollback).
        let (mut m, _) = Model::new(
            Metrics {
                width_px: 8,
                height_px: 8,
                ..metrics()
            },
            TabBarMode::Auto,
        );
        let panes_before: Vec<PaneRef> = m.sidebar.workspaces().panes().collect();
        let count_before = m.all_panes().len();
        assert_eq!(m.split(Direction::Right), Err(SplitRefused::TooSmall));
        assert_eq!(m.all_panes().len(), count_before, "no pane is added");
        assert_eq!(
            m.sidebar.workspaces().panes().collect::<Vec<_>>(),
            panes_before,
            "the sidebar pane list is unchanged"
        );
        assert_eq!(m.sidebar.workspaces().pane_count(), count_before);
        m.assert_mirror();
    }

    #[test]
    fn a_restored_sidebar_is_installed_only_with_the_same_pane_set_per_tab() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        m.new_tab().expect("room");
        let tabs: Vec<TabRef> = m.window.tabs().iter().map(|t| tab_ref(t.id)).collect();
        let panes: Vec<PaneRef> = m
            .window
            .tabs()
            .iter()
            .map(|t| pane_ref(t.focused()))
            .collect();
        let defaults = inkterm_workspace::SpacesSession::default();
        // Same tabs, order, shown tab and pane count, but tab 0 holds a pane the window lacks.
        let wrong = [
            (tabs[0], vec![PaneRef::new(9_999_999)]),
            (tabs[1], vec![panes[1]]),
        ];
        let wrong = Sidebar::from_restored(&Sidebar::restore(&wrong, &defaults, 1));
        let before: Vec<PaneRef> = m.sidebar.workspaces().panes().collect();
        assert!(
            !m.install_restored_sidebar(wrong),
            "a differing pane set is refused"
        );
        assert_eq!(m.sidebar.workspaces().panes().collect::<Vec<_>>(), before);
        m.assert_mirror();
        let right = [(tabs[0], vec![panes[0]]), (tabs[1], vec![panes[1]])];
        let right = Sidebar::from_restored(&Sidebar::restore(&right, &defaults, 1));
        assert!(
            m.install_restored_sidebar(right),
            "the matching sidebar is installed"
        );
        m.assert_mirror();
    }

    /// A window whose second space holds one tab and is shown (the active space).
    fn two_spaces_second_shown() -> (Model, TabId) {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        let (t, p) = (
            TabId(crate::layout::model::alloc_id()),
            PaneId(crate::layout::model::alloc_id()),
        );
        m.sidebar_apply(Command::AddSpace {
            cwd: None,
            tab: tab_ref(t),
            pane: pane_ref(p),
        })
        .expect("second space");
        m.window.push_tab(Tab::new(t, p));
        m.sync_active();
        m.assert_mirror();
        (m, t)
    }

    /// A window of `tabs` tabs with `per_tab` panes each (the first tab shown at the start).
    fn full_window(tabs: usize, per_tab: usize) -> Model {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        fill_active_tab(&mut m, per_tab);
        for _ in 1..tabs {
            m.new_tab().expect("tab below the window limit");
            fill_active_tab(&mut m, per_tab);
        }
        m.assert_mirror();
        m
    }

    #[test]
    fn a_moved_tab_keeps_its_status_and_joins_the_active_space() {
        let (mut to, shown) = two_spaces_second_shown();
        let (mut from, _) = Model::new(metrics(), TabBarMode::Auto);
        from.new_tab().expect("second tab");
        from.split(Direction::Right).expect("two panes");
        let moved_tab = from.window.active_tab().expect("shown tab").id;
        let panes = from.window.active_tab().expect("shown tab").panes();
        from.sidebar_apply(Command::Status {
            pane: pane_ref(panes[0]),
            event: Event::CommandRunning { running: true },
            now: std::time::Duration::from_secs(5),
        })
        .expect("status");
        let statuses = from.tab_statuses(moved_tab);
        assert_eq!(statuses.len(), 2);

        let moved = from.detach_tab(moved_tab).expect("leaves the source");
        from.assert_mirror();
        assert_eq!(
            from.sidebar
                .status()
                .pane(pane_ref(panes[0]))
                .running_since(),
            None,
            "the source drops the status with the tab"
        );
        let first = to.window.tabs()[0].id;
        to.receive_tab(moved, 99, &statuses)
            .expect("the target has room");
        to.assert_mirror();

        assert_eq!(
            to.sidebar.status().pane(pane_ref(panes[0])).running_since(),
            Some(std::time::Duration::from_secs(5)),
            "the running start moves with the pane"
        );
        let space = to.sidebar.workspaces().active_space().expect("space");
        assert!(space.tabs().iter().any(|t| t.id() == tab_ref(moved_tab)));
        assert_eq!(
            to.window.tabs().iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![first, shown, moved_tab],
            "past the end, the tab joins the end of the active space, not the first space"
        );
        assert_eq!(
            to.window.active_tab().map(|t| t.id),
            Some(shown),
            "the target's shown tab stays shown"
        );
    }

    #[test]
    fn a_refused_move_leaves_both_windows_unchanged() {
        let mut from = full_window(2, 2);
        let mut to = full_window(3, 16);
        assert_eq!(to.sidebar.workspaces().pane_count(), 48);
        let moved_tab = from.window.active_tab().expect("shown tab").id;
        let tab_before = from.window.tab(moved_tab).expect("tab").clone();
        let statuses = from.tab_statuses(moved_tab);
        assert_eq!(to.can_receive_tab(2), Ok(()));
        assert_eq!(to.can_receive_tab(17), Err(SplitRefused::TabFull));

        // Fill the target to 64 panes, then refuse the 2-pane tab.
        to.new_tab().expect("tab");
        fill_active_tab(&mut to, 16);
        assert_eq!(to.sidebar.workspaces().pane_count(), 64);
        let to_full = to.sidebar.clone();
        assert_eq!(to.can_receive_tab(1), Err(SplitRefused::WindowFull));

        let moved = from.detach_tab(moved_tab).expect("detach");
        let (e, back) = to
            .receive_tab(moved, 0, &statuses)
            .expect_err("the target is full");
        assert_eq!(e, SplitRefused::WindowFull);
        assert_eq!(*back, tab_before, "the tab comes back unchanged");
        assert_eq!(to.sidebar, to_full, "the refused target keeps its sidebar");
        to.assert_mirror();
        // The source takes the tab back at its place: nothing else changed.
        from.receive_tab(*back, 0, &statuses)
            .expect("the source has room");
        from.assert_mirror();
        assert_eq!(from.window.tab(moved_tab), Some(&tab_before));
    }

    #[test]
    fn the_tab_and_window_limits_hold_for_a_moved_tab() {
        let to = full_window(3, 16);
        assert_eq!(to.sidebar.workspaces().pane_count(), 48);
        assert_eq!(to.can_receive_tab(16), Ok(()), "48 + 16 is the 64 limit");
        assert_eq!(to.can_receive_tab(17), Err(SplitRefused::TabFull));
        let mut fuller = full_window(3, 16);
        fuller.new_tab().expect("tab");
        fill_active_tab(&mut fuller, 1);
        assert_eq!(fuller.sidebar.workspaces().pane_count(), 49);
        assert_eq!(fuller.can_receive_tab(16), Err(SplitRefused::WindowFull));
        assert_eq!(fuller.can_receive_tab(15), Ok(()));
    }

    #[test]
    fn a_window_opened_by_a_tab_move_holds_that_tab_and_its_statuses() {
        let (mut from, _) = Model::new(metrics(), TabBarMode::Auto);
        from.new_tab().expect("second tab");
        from.split(Direction::Right).expect("two panes");
        let moved = from.window.active_tab().expect("shown tab").id;
        let panes = from.window.active_tab().expect("shown tab").panes();
        from.sidebar_apply(Command::Status {
            pane: pane_ref(panes[0]),
            event: Event::CommandRunning { running: true },
            now: std::time::Duration::from_secs(9),
        })
        .expect("status");
        let statuses = from.tab_statuses(moved);
        let tab = from.detach_tab(moved).expect("leaves the source");
        from.assert_mirror();

        let (mut new_window, _) = Model::new(metrics(), TabBarMode::Auto);
        new_window
            .adopt_window(tab, &statuses)
            .expect("the statuses are of its panes");
        new_window.assert_mirror();
        assert_eq!(new_window.window.tabs().len(), 1);
        assert_eq!(new_window.window.tabs()[0].id, moved);
        assert_eq!(
            new_window
                .sidebar
                .status()
                .pane(pane_ref(panes[0]))
                .running_since(),
            Some(std::time::Duration::from_secs(9)),
            "the running start moves with the tab (D-SB-l)"
        );
    }

    #[test]
    fn the_only_tab_leaves_its_window_empty() {
        // The window closes when its only tab leaves (the app's close of an emptied window).
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        let only = m.window.active_tab().expect("shown tab").id;
        let detached = m.detach_tab(only).expect("detached");
        assert_eq!(detached.id, only);
        assert!(m.window.tabs().is_empty(), "no tab is left to show");
        assert_eq!(m.sidebar.workspaces().pane_count(), 0);
    }

    #[test]
    fn restoring_a_taken_tab_keeps_the_order_and_the_shown_tab() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        m.new_tab().expect("tab 2");
        m.new_tab().expect("tab 3");
        m.navigate(TabNav::Index(0));
        let before: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        let shown = m.window.active_tab().expect("shown").id;
        let middle = before[1];
        let statuses = m.tab_statuses(middle);
        let tab = m.detach_tab(middle).expect("out");
        // Taken out of index 1 and put back at index 1: the same tabs, the same shown tab.
        m.receive_tab(tab, 1, &statuses).expect("back");
        m.navigate(TabNav::Index(1));
        m.navigate(TabNav::Index(0));
        m.assert_mirror();
        let after: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        assert_eq!(after, before, "the order is restored");
        assert_eq!(m.window.active_tab().map(|t| t.id), Some(shown));
    }
}

#[cfg(test)]
mod multi_space_tests {
    //! FR-SB-1 with two and three spaces: the tab bar, Cmd+N and cycling address the shown
    //! space only; pane lookup, counts and limits address the whole window; closing a space's
    //! last tab closes the space; a session round trip keeps the spaces.
    use super::*;
    use crate::layout::geom::Direction;
    use crate::layout::model::{Metrics, TabHit};
    use crate::layout::session::{PaneState, Session};
    use crate::layout::window::{TabBarMode, Workspace};
    use inkterm_render::model::geometry::LayoutOpts;
    use inkterm_workspace::config::{Mode, SidebarConfig};

    fn metrics() -> Metrics {
        Metrics {
            scale: 2.0,
            width_px: 40_000,
            height_px: 40_000,
            cell_w: 4,
            cell_h: 4,
            desk_margin_pt: 0.0,
            title_inset_pt: 28.0,
            padding_pt: 14.0,
        }
    }

    fn opts() -> LayoutOpts {
        LayoutOpts {
            desk_margin_pt: 0.0,
            top_inset_pt: 28.0,
            font_pt: 14.0,
            fixture: true,
            padding_pt: 14.0,
        }
    }

    /// An expanded sidebar replaces the tab bar (D297); these tests look at the bar.
    fn no_sidebar(m: &mut Model) {
        m.set_sidebar_config(SidebarConfig {
            mode: Mode::Never,
            ..SidebarConfig::default()
        });
    }

    fn new_tab_value() -> Tab {
        Tab::new(TabId(alloc_id()), PaneId(alloc_id()))
    }

    /// A model with one space per entry of `counts`, holding that many tabs. The last space is
    /// shown, on its last tab.
    fn spaces(counts: &[usize]) -> Model {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Always);
        no_sidebar(&mut m);
        for (i, count) in counts.iter().enumerate() {
            if i > 0 {
                m.attach_space(new_tab_value(), None)
                    .expect("room for a space");
            }
            for _ in 1..*count {
                m.new_tab().expect("room for a tab");
            }
        }
        m.relayout(opts());
        m.assert_mirror();
        m
    }

    fn space_ids(m: &Model) -> Vec<SpaceId> {
        m.sidebar
            .workspaces()
            .spaces()
            .iter()
            .map(inkterm_workspace::Space::id)
            .collect()
    }

    fn drawn(m: &Model) -> Vec<usize> {
        m.tab_cells().iter().map(|c| c.index).collect()
    }

    #[test]
    fn the_shown_space_changes_only_on_a_space_switch_a_removal_or_a_cross_space_index() {
        // `Win::space_may_have_changed` resets the tab-bar state exactly when this id differs.
        let mut m = spaces(&[2, 2]);
        let ids = space_ids(&m);
        let before = m.space_id();
        assert!(m.navigate(TabNav::Cycle(true)));
        assert!(m.navigate(TabNav::Number(1)));
        assert_eq!(m.space_id(), before, "moves inside the space keep it");
        assert!(
            !m.reorder_tabs(2, 2),
            "a no-op reorder reports false: the drag stays put"
        );
        assert!(!m.reorder_tabs(0, 1), "a tab of another space cannot move");
        assert_eq!(m.space_id(), before);
        assert!(m.navigate(TabNav::Index(0)));
        assert_eq!(
            m.space_id(),
            Some(ids[0]),
            "a flat index into another space switches it"
        );
        assert!(m.select_space(ids[1]));
        assert_eq!(m.space_id(), Some(ids[1]));
        let tabs: Vec<TabId> = m.space_tabs().iter().map(|t| t.id).collect();
        for t in tabs {
            m.close_tab(t);
        }
        assert_eq!(
            m.space_id(),
            Some(ids[0]),
            "removing the shown space shows the other"
        );
        m.assert_mirror();
    }

    #[test]
    fn a_new_workspace_is_named_by_its_folder_follows_the_shown_one_and_refuses_when_full() {
        let mut m = spaces(&[2, 1]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[0]));
        let before = m.all_panes().len();
        let pane = m.new_space(Some("/work/api".to_owned())).unwrap();
        assert_eq!(m.all_panes().len(), before + 1);
        assert_eq!(
            m.sidebar.workspaces().active_index(),
            1,
            "after the shown space"
        );
        assert_eq!(
            m.sidebar
                .workspaces()
                .active_space()
                .unwrap()
                .display_name(),
            "api"
        );
        assert_eq!(m.window.active_tab().unwrap().focused(), pane);
        m.assert_mirror();
        // Full window: the model refuses first, so no pane exists to spawn a PTY for.
        let mut full = spaces(&[1, 1, 1, 1]);
        for id in space_ids(&full) {
            assert!(full.select_space(id));
            let mut right = true;
            while full.active().panes().len() < MAX_PANES_PER_TAB {
                let dir = if right {
                    Direction::Right
                } else {
                    Direction::Down
                };
                full.split(dir).unwrap();
                right = !right;
            }
        }
        let panes = full.all_panes();
        assert_eq!(full.new_space(None), Err(SplitRefused::WindowFull));
        assert_eq!(full.all_panes(), panes);
        assert_eq!(full.sidebar.workspaces().len(), 4);
        full.assert_mirror();
    }

    #[test]
    fn moving_a_space_moves_its_tabs_in_the_window_order() {
        let mut m = spaces(&[2, 1, 3]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[1]));
        let shown = m.window.active_tab().unwrap().id;
        let order: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        assert!(m.move_space(ids[2], 0));
        m.assert_mirror();
        let after: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        assert_eq!(&after[..3], &order[3..], "the last space's three tabs lead");
        assert_eq!(&after[3..], &order[..3]);
        assert_eq!(
            m.window.active_tab().unwrap().id,
            shown,
            "the shown tab stays shown"
        );
        assert!(!m.move_space(ids[2], 0), "already there");
        assert!(!m.move_space(SpaceId::new(9_999), 0));
        assert!(m.move_space(ids[2], 99), "clamped to the end");
        assert_eq!(
            m.window.tabs().iter().map(|t| t.id).collect::<Vec<_>>(),
            order
        );
        m.assert_mirror();
    }

    /// The tab ids of every space, in order.
    fn layout_of(m: &Model) -> Vec<Vec<u64>> {
        m.sidebar
            .workspaces()
            .spaces()
            .iter()
            .map(|s| s.tabs().iter().map(|t| t.id().get()).collect())
            .collect()
    }

    /// What `Command::MoveTab` does to a list of spaces: take the tab out (an emptied space
    /// goes), insert it at `index` (clamped) of the target.
    fn expected_move(
        spaces: Vec<Vec<u64>>,
        tab: u64,
        target: usize,
        index: usize,
    ) -> Vec<Vec<u64>> {
        let mut v: Vec<(usize, Vec<u64>)> = spaces.into_iter().enumerate().collect();
        let from = v.iter().position(|(_, s)| s.contains(&tab)).unwrap();
        v[from].1.retain(|t| *t != tab);
        let to = v.iter().position(|(i, _)| *i == target).unwrap();
        let at = index.min(v[to].1.len());
        v[to].1.insert(at, tab);
        v.into_iter()
            .map(|(_, s)| s)
            .filter(|s| !s.is_empty())
            .collect()
    }

    #[test]
    fn every_tab_move_across_the_layouts_matches_the_model_and_reports_changes_exactly() {
        for counts in [&[2, 1][..], &[1, 3, 2], &[3, 3], &[1, 1, 1]] {
            let total: usize = counts.iter().sum();
            for ti in 0..total {
                for target in 0..counts.len() {
                    for index in 0..=4 {
                        let mut m = spaces(counts);
                        let tab = m.window.tabs()[ti].id;
                        let ids = space_ids(&m);
                        let before = layout_of(&m);
                        let moved = m.move_tab_to_space(tab, ids[target], index);
                        m.assert_mirror();
                        let want = expected_move(before.clone(), tab.0, target, index);
                        let case = format!("{counts:?} tab {ti} -> {target} @ {index}");
                        assert_eq!(layout_of(&m), want, "{case}");
                        assert_eq!(moved, want != before, "{case}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_last_tab_of_a_space_moves_to_the_front_of_the_next_and_the_first_to_the_end() {
        // [2, 1]: the flat order does not change, the membership does.
        let mut m = spaces(&[2, 1]);
        let ids = space_ids(&m);
        let t1 = m.window.tabs()[1].id;
        assert!(m.move_tab_to_space(t1, ids[1], 0));
        assert_eq!(
            layout_of(&m).iter().map(Vec::len).collect::<Vec<_>>(),
            vec![1, 2]
        );
        m.assert_mirror();
        // And back: the first tab of B to the end of A.
        assert!(m.move_tab_to_space(t1, ids[0], usize::MAX));
        assert_eq!(
            layout_of(&m).iter().map(Vec::len).collect::<Vec<_>>(),
            vec![2, 1]
        );
        m.assert_mirror();
    }

    #[test]
    fn the_close_dialog_names_the_scope_of_the_tabs_own_space() {
        use crate::close::Scope;
        let mut m = spaces(&[1, 2, 1]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[1]));
        let tabs: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        // The shown space has two tabs; the lone tabs of the hidden spaces are workspaces.
        assert_eq!(m.tab_close_scope(tabs[1]), Scope::Tab);
        assert_eq!(
            m.tab_close_scope(tabs[0]),
            Scope::Workspace,
            "hidden lone tab"
        );
        assert_eq!(m.tab_close_scope(tabs[3]), Scope::Workspace);
        let lone_pane = m.window.tabs()[0].focused();
        assert_eq!(m.pane_close_scope(lone_pane), Scope::Workspace);
        let shown_pane = m.window.tabs()[1].focused();
        assert_eq!(m.pane_close_scope(shown_pane), Scope::Tab);
        // A pane that is not its tab's last one only closes itself.
        m.split(Direction::Right).unwrap();
        let split = m.window.active_tab().unwrap().focused();
        assert_eq!(m.pane_close_scope(split), Scope::Pane);
        // One space, one tab: the window.
        let one = spaces(&[1]);
        let t = one.window.tabs()[0].id;
        assert_eq!(one.tab_close_scope(t), Scope::Window);
        assert_eq!(
            one.pane_close_scope(one.window.tabs()[0].focused()),
            Scope::Window
        );
    }

    #[test]
    fn a_new_tab_from_a_pane_lands_in_its_slot_and_keeps_a_hidden_spaces_shown_tab() {
        // [2, 2]: the second space is shown; drop a pane of the first onto the second space.
        let mut m = spaces(&[2, 2]);
        let ids = space_ids(&m);
        let hidden_shown = {
            assert!(m.select_space(ids[0]));
            assert!(m.navigate(TabNav::Number(1)));
            m.window.active_tab().unwrap().id
        };
        assert!(m.select_space(ids[1]));
        // Split a pane in the hidden first space's tab 0, then show the second space again.
        let tab0 = m.window.tabs()[0].id;
        let extra = {
            assert!(m.select_space(ids[0]));
            assert!(m.navigate(TabNav::Index(0)));
            m.split(Direction::Right).unwrap();
            m.window.tab(tab0).unwrap().focused()
        };
        assert!(m.select_space(ids[1]));
        // Move `extra` (from the hidden space) to the front of the shown second space.
        let moved = m
            .move_pane(
                extra,
                PaneDrop::NewTab {
                    space: ids[1],
                    index: 0,
                },
            )
            .unwrap();
        assert!(moved.moved && !moved.tab_closed);
        m.assert_mirror();
        assert_eq!(m.space_tabs()[0].panes(), vec![extra], "in its slot, first");
        assert_eq!(
            m.window.active_tab().unwrap().id,
            m.space_tabs()[0].id,
            "shown space shows it"
        );
        // Into a HIDDEN space: its remembered tab stays shown.
        assert!(m.select_space(ids[1]));
        let lone = m.space_tabs()[0].focused();
        let result = m
            .move_pane(
                lone,
                PaneDrop::NewTab {
                    space: ids[0],
                    index: 0,
                },
            )
            .unwrap();
        assert!(result.moved);
        m.assert_mirror();
        assert!(m.select_space(ids[0]));
        assert_eq!(
            m.window.active_tab().unwrap().id,
            hidden_shown,
            "the hidden space kept its tab"
        );
        assert_eq!(
            m.space_tabs()[0].panes(),
            vec![lone],
            "dropped at the front"
        );
    }

    #[test]
    fn a_lone_pane_dropped_before_its_own_tab_slot_keeps_that_slot() {
        // A lone pane of tab 1 (of 3) is dropped before tab 3 of the same space: the source
        // tab closes, and the new tab still sits where it was dropped (second place).
        let mut m = spaces(&[3]);
        let tabs: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        let pane = m.window.tab(tabs[0]).unwrap().focused();
        let space = space_ids(&m)[0];
        let moved = m
            .move_pane(pane, PaneDrop::NewTab { space, index: 2 })
            .unwrap();
        assert!(moved.tab_closed);
        m.assert_mirror();
        let order: Vec<Vec<PaneId>> = m.window.tabs().iter().map(Tab::panes).collect();
        assert_eq!(order[1], vec![pane], "new tab before the old tab 3");
        // Anchor is the source: drop before itself (a lone pane): it keeps its place.
        let mut m = spaces(&[3]);
        let pane = m.window.tabs()[1].focused();
        let space = space_ids(&m)[0];
        let moved = m
            .move_pane(pane, PaneDrop::NewTab { space, index: 1 })
            .unwrap();
        assert!(moved.tab_closed);
        m.assert_mirror();
        assert_eq!(m.window.tabs()[1].panes(), vec![pane], "same slot");
    }

    #[test]
    fn a_tab_moves_to_a_new_workspace_without_a_shell() {
        let mut m = spaces(&[2, 1]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[0]));
        let panes = m.all_panes();
        let tab = m.window.tabs()[0].id;
        assert!(m.move_tab_to_new_space(tab, None));
        m.assert_mirror();
        assert_eq!(m.all_panes().len(), panes.len(), "no pane started or ended");
        assert_eq!(m.sidebar.workspaces().len(), 3);
        assert_eq!(
            m.sidebar.workspaces().active_index(),
            1,
            "after the shown space"
        );
        assert_eq!(
            m.window.active_tab().unwrap().id,
            tab,
            "the new space shows its tab"
        );
        // Its only tab cannot move to a new workspace; an unknown tab neither.
        assert!(!m.move_tab_to_new_space(tab, None));
        assert!(!m.move_tab_to_new_space(TabId(9_999), None));
        m.assert_mirror();
    }

    #[test]
    fn rename_space_sets_a_name_and_empty_returns_to_the_automatic_one() {
        let mut m = spaces(&[1, 1]);
        let id = space_ids(&m)[0];
        let rev = m.sidebar_rev;
        assert!(m.rename_space(id, "  api\u{7} "));
        assert_ne!(m.sidebar_rev, rev, "a rename moves the sidebar revision");
        let name = |m: &Model| {
            m.sidebar
                .workspaces()
                .space(id)
                .unwrap()
                .custom_name()
                .map(str::to_owned)
        };
        assert_eq!(name(&m).as_deref(), Some("api"));
        assert!(!m.rename_space(id, "api"), "no change, no revision");
        assert!(m.rename_space(id, ""));
        assert_eq!(name(&m), None);
        assert!(!m.rename_space(SpaceId::new(9_999), "x"), "unknown space");
    }

    #[test]
    fn the_sidebar_structure_key_ignores_names_and_changes_with_membership() {
        let mut m = spaces(&[2, 1]);
        let ids = space_ids(&m);
        let key = m.sidebar_structure();
        m.sidebar_apply(Command::RenameSpace {
            space: ids[0],
            name: "x".to_owned(),
        })
        .unwrap();
        assert_eq!(
            m.sidebar_structure(),
            key,
            "a rename is not a structure change"
        );
        let tab = m.window.tabs()[1].id;
        assert!(m.move_tab_to_space(tab, ids[1], 0));
        assert_ne!(m.sidebar_structure(), key, "membership changed");
    }

    #[test]
    fn a_tab_moves_between_spaces_without_taking_the_focus_and_an_emptied_space_closes() {
        let mut m = spaces(&[2, 1]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[0]));
        let shown = m.window.active_tab().unwrap().id;
        let lone = m.window.tabs()[2].id;
        // The lone tab of space 2 goes to the front of space 1; space 2 closes.
        assert!(m.move_tab_to_space(lone, ids[0], 0));
        m.assert_mirror();
        assert_eq!(m.sidebar.workspaces().len(), 1);
        assert_eq!(m.window.tabs()[0].id, lone);
        assert_eq!(
            m.window.active_tab().unwrap().id,
            shown,
            "D-SB-g: the shown tab stays"
        );
        // No-op and bad targets change nothing.
        let rev = m.sidebar_rev;
        assert!(!m.move_tab_to_space(lone, ids[0], 0));
        assert!(!m.move_tab_to_space(lone, SpaceId::new(9_999), 0));
        assert_eq!(m.sidebar_rev, rev);
        m.assert_mirror();
        // Between two spaces, at a position, with the shown tab of the target unchanged.
        let mut m = spaces(&[2, 2]);
        let ids = space_ids(&m);
        let target_shown = m.window.active_tab().unwrap().id;
        let mover = m.window.tabs()[0].id;
        assert!(m.move_tab_to_space(mover, ids[1], 1));
        m.assert_mirror();
        let order: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        assert_eq!(order.iter().position(|t| *t == mover), Some(2));
        assert_eq!(m.window.active_tab().unwrap().id, target_shown);
        assert_eq!(m.sidebar.workspaces().len(), 2);
    }

    #[test]
    fn a_pane_moves_into_a_tab_or_a_new_tab_and_keeps_its_identity() {
        let mut m = spaces(&[1, 1]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[0]));
        let lone = m.window.tabs()[0].focused();
        let other_tab = m.window.tabs()[1].id;
        let other_pane = m.window.tabs()[1].focused();
        let statuses_before = m.sidebar.status().pane(pane_ref(lone));
        // Into another tab: split right of its focused pane; the source tab and its space close.
        let moved = m.move_pane(lone, PaneDrop::IntoTab(other_tab)).unwrap();
        assert_eq!(
            moved,
            PaneMoved {
                moved: true,
                tab_closed: true,
                space_closed: true
            }
        );
        m.assert_mirror();
        assert_eq!(m.window.tabs().len(), 1);
        assert_eq!(m.sidebar.workspaces().len(), 1);
        assert_eq!(m.window.tab_of(lone).unwrap().id, other_tab);
        assert_eq!(m.window.tabs()[0].panes().len(), 2);
        assert_eq!(
            m.window.tabs()[0].panes()[1],
            lone,
            "right of the focused pane"
        );
        assert_eq!(m.sidebar.status().pane(pane_ref(lone)), statuses_before);
        // Onto its own tab: nothing.
        assert_eq!(
            m.move_pane(lone, PaneDrop::IntoTab(other_tab)).unwrap(),
            PaneMoved::default()
        );
        // Out into a new tab before the first tab of the space.
        let space = space_ids(&m)[0];
        let moved = m
            .move_pane(lone, PaneDrop::NewTab { space, index: 0 })
            .unwrap();
        assert_eq!(
            moved,
            PaneMoved {
                moved: true,
                ..PaneMoved::default()
            }
        );
        m.assert_mirror();
        assert_eq!(m.window.tabs().len(), 2);
        assert_eq!(
            m.window.tabs()[0].panes(),
            vec![lone],
            "the new tab is first"
        );
        assert_eq!(m.window.tabs()[1].panes(), vec![other_pane]);
        // To the end of another space (an unknown space is refused).
        assert_eq!(
            m.move_pane(
                other_pane,
                PaneDrop::NewTab {
                    space: SpaceId::new(9_999),
                    index: 0
                }
            ),
            Err(SplitRefused::TooSmall)
        );
        m.assert_mirror();
    }

    #[test]
    fn a_pane_is_refused_by_a_full_tab_and_nothing_changes() {
        let mut m = spaces(&[1, 1]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[0]));
        fill_tab(&mut m, MAX_PANES_PER_TAB);
        assert!(m.select_space(ids[1]));
        let pane = m.window.active_tab().unwrap().focused();
        let full = m.window.tabs()[0].id;
        let before = (m.all_panes(), m.sidebar.clone());
        assert_eq!(
            m.move_pane(pane, PaneDrop::IntoTab(full)),
            Err(SplitRefused::TabFull)
        );
        assert_eq!((m.all_panes(), m.sidebar.clone()), before);
        m.assert_mirror();
    }

    fn fill_tab(m: &mut Model, n: usize) {
        let mut right = true;
        while m.active().panes().len() < n {
            let dir = if right {
                Direction::Right
            } else {
                Direction::Down
            };
            m.split(dir).expect("below the tab limit");
            right = !right;
        }
    }

    #[test]
    fn a_new_space_follows_the_shown_one_and_takes_its_flat_place() {
        let mut m = spaces(&[2, 1]);
        let ids = space_ids(&m);
        // Back to the first space, then a third: it sits between the two (D274).
        assert!(m.select_space(ids[0]));
        m.attach_space(new_tab_value(), None).unwrap();
        m.assert_mirror();
        assert_eq!(m.sidebar.workspaces().len(), 3);
        assert_eq!(m.sidebar.workspaces().active_index(), 1);
        assert_eq!(
            m.space_range(),
            2..3,
            "the new space's one tab is third in the window"
        );
        assert_eq!(m.window.active_index(), 2);
        // A tab added now joins the shown (middle) space, ahead of the last space's tab.
        m.new_tab().unwrap();
        assert_eq!(m.space_range(), 2..4);
        assert_eq!(m.window.tabs().len(), 5);
        m.assert_mirror();
    }

    #[test]
    fn the_tab_bar_draws_only_the_shown_spaces_tabs() {
        let mut m = spaces(&[2, 3, 1]);
        let ids = space_ids(&m);
        assert_eq!(
            drawn(&m),
            vec![5],
            "the last space holds the sixth tab alone"
        );
        assert!(m.select_space(ids[0]));
        m.relayout(opts());
        assert_eq!(drawn(&m), vec![0, 1]);
        assert!(m.select_space(ids[1]));
        m.relayout(opts());
        assert_eq!(drawn(&m), vec![2, 3, 4]);
        // A hit returns the flat index of a drawn tab, and nothing hits a hidden space's tab.
        let cells = m.tab_cells();
        let c = cells[1];
        assert_eq!(
            m.tab_hit(f64::from(c.rect.x + 2), f64::from(c.rect.y + 2)),
            Some(TabHit::Select(3))
        );
        m.assert_mirror();
    }

    #[test]
    fn the_auto_bar_counts_the_shown_spaces_tabs() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        no_sidebar(&mut m);
        m.attach_space(new_tab_value(), None).unwrap();
        m.new_tab().unwrap();
        m.relayout(opts());
        assert!(m.tab_bar_visible(), "the shown space has two tabs");
        let first = space_ids(&m)[0];
        assert!(m.select_space(first));
        assert_eq!(m.window.tabs().len(), 3);
        assert!(!m.tab_bar_visible(), "the first space has one tab: no bar");
        m.relayout(opts());
        assert!(m.tab_cells().is_empty());
    }

    #[test]
    fn numbers_and_cycling_stay_inside_the_shown_space() {
        let mut m = spaces(&[2, 3, 1]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[1]));
        assert_eq!(m.window.active_index(), 4, "the space showed its last tab");
        assert!(m.navigate(TabNav::Number(1)));
        assert_eq!(
            m.window.active_index(),
            2,
            "Cmd+1 is the first tab of the shown space"
        );
        assert!(m.navigate(TabNav::Number(3)));
        assert_eq!(m.window.active_index(), 4);
        assert!(
            !m.navigate(TabNav::Number(4)),
            "the space has no fourth tab"
        );
        assert!(m.navigate(TabNav::Number(9)));
        assert_eq!(m.window.active_index(), 4, "Cmd+9 is the space's last tab");
        assert!(m.navigate(TabNav::Cycle(true)));
        assert_eq!(m.window.active_index(), 2, "next wraps inside the space");
        assert!(m.navigate(TabNav::Cycle(false)));
        assert_eq!(
            m.window.active_index(),
            4,
            "previous wraps inside the space"
        );
        // A one-tab space has nothing to cycle and no second tab.
        assert!(m.select_space(ids[2]));
        assert!(!m.navigate(TabNav::Cycle(true)));
        assert!(!m.navigate(TabNav::Number(2)));
        assert!(m.navigate(TabNav::Number(1)));
        // A flat index may name a tab of another space: showing it switches the space.
        assert!(m.navigate(TabNav::Index(0)));
        assert_eq!(m.space_id(), Some(ids[0]));
        m.assert_mirror();
    }

    #[test]
    fn switching_space_changes_the_shown_tab_and_keeps_each_spaces_choice() {
        let mut m = spaces(&[3, 2]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[0]));
        assert!(m.navigate(TabNav::Number(2)));
        let remembered = m.window.active_tab().unwrap().id;
        assert!(m.select_space(ids[1]));
        assert_eq!(m.window.active_index(), 4);
        assert!(m.navigate(TabNav::Number(1)));
        assert!(m.select_space(ids[0]));
        assert_eq!(m.window.active_tab().unwrap().id, remembered);
        assert!(
            !m.select_space(SpaceId::new(9_999)),
            "an unknown space shows nothing"
        );
        m.assert_mirror();
    }

    #[test]
    fn a_new_tab_joins_the_shown_space_not_the_window_end() {
        let mut m = spaces(&[2, 2]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[0]));
        let first: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        m.new_tab().unwrap();
        assert_eq!(
            m.window.active_index(),
            2,
            "the new tab ends the first space"
        );
        let after: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        assert_eq!(&after[..2], &first[..2]);
        assert_eq!(
            &after[3..],
            &first[2..],
            "the other space moved one place later"
        );
        m.assert_mirror();
    }

    #[test]
    fn reordering_stays_inside_the_shown_space() {
        let mut m = spaces(&[2, 3]);
        let before: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        assert!(!m.reorder_tabs(0, 4), "a tab of another space cannot move");
        assert!(
            m.reorder_tabs(4, 0),
            "the target is clamped into the shown space"
        );
        let after: Vec<TabId> = m.window.tabs().iter().map(|t| t.id).collect();
        assert_eq!(&after[..2], &before[..2], "the first space is untouched");
        assert_eq!(after[2], before[4], "the moved tab leads its own space");
        m.assert_mirror();
    }

    #[test]
    fn panes_are_found_and_counted_across_every_space() {
        let mut m = spaces(&[1, 2, 1]);
        let ids = space_ids(&m);
        let all = m.all_panes();
        assert_eq!(all.len(), 4);
        // A pane of a hidden space is found, and closing it leaves the shown space alone.
        assert!(m.select_space(ids[0]));
        let hidden = *all.last().unwrap();
        assert!(m.window.tab_of(hidden).is_some());
        let shown = m.window.active_tab().unwrap().id;
        assert!(m.close_pane(hidden).is_some());
        assert_eq!(
            m.sidebar.workspaces().len(),
            2,
            "its space closed with its only tab"
        );
        assert_eq!(m.window.active_tab().unwrap().id, shown);
        m.assert_mirror();
    }

    #[test]
    fn closing_the_last_tab_of_a_space_removes_the_space() {
        let mut m = spaces(&[1, 2, 1]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[1]));
        let second: Vec<TabId> = m.space_tabs().iter().map(|t| t.id).collect();
        let first = m.window.tabs()[0].id;
        assert!(m.close_tab(second[0]).is_some());
        assert_eq!(
            m.sidebar.workspaces().len(),
            3,
            "a tab is left: the space stays"
        );
        assert!(m.close_tab(second[1]).is_some());
        assert_eq!(m.sidebar.workspaces().len(), 2, "the emptied space is gone");
        m.assert_mirror();
        // The space below (here the last one) is shown now, with its own tab.
        assert_eq!(m.space_id(), Some(ids[2]));
        assert_eq!(m.window.tabs().len(), 2);
        // Closing the first space's tab leaves one; the window's last tab closes the window.
        assert!(m.close_tab(first).is_some());
        m.assert_mirror();
        let last = m.window.tabs()[0].id;
        assert!(matches!(
            m.close_tab(last),
            Some(super::super::window::Closed::Window(_))
        ));
    }

    #[test]
    fn a_hidden_spaces_marks_survive_a_close_in_the_shown_space() {
        let mut m = spaces(&[1, 2]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[0]));
        let hidden = m.window.tabs()[1].id;
        m.window.tab_mut(hidden).unwrap().activity = true;
        // Close the first space's tab while it is shown: the right neighbour is a hidden
        // space's tab, which the window briefly shows; its mark must not be lost, because the
        // sidebar decides which tab is shown (the space below, on ITS shown tab).
        let shown_tab = m.window.tabs()[0].id;
        assert!(m.close_tab(shown_tab).is_some());
        m.assert_mirror();
        let flagged: Vec<(TabId, bool)> =
            m.window.tabs().iter().map(|t| (t.id, t.activity)).collect();
        let shown = m.window.active_tab().unwrap().id;
        for (id, activity) in flagged {
            if id == hidden && id != shown {
                assert!(activity, "the mark of a hidden tab stays");
            }
        }
    }

    #[test]
    fn the_pane_limits_hold_across_spaces() {
        let mut m = spaces(&[1, 1, 1, 1]);
        // Fill each space's tab to 16 panes: the window holds 64 and refuses more.
        let ids = space_ids(&m);
        for id in &ids {
            assert!(m.select_space(*id));
            let mut right = true;
            while m.active().panes().len() < MAX_PANES_PER_TAB {
                let dir = if right {
                    Direction::Right
                } else {
                    Direction::Down
                };
                m.split(dir).expect("below the tab limit");
                right = !right;
            }
            assert_eq!(m.split(Direction::Right), Err(SplitRefused::TabFull));
        }
        assert_eq!(m.all_panes().len(), MAX_PANES_PER_WINDOW);
        let before = m.all_panes();
        assert_eq!(m.new_tab(), Err(SplitRefused::WindowFull));
        assert_eq!(
            m.attach_space(new_tab_value(), None),
            Err(SplitRefused::WindowFull)
        );
        assert_eq!(m.all_panes(), before, "a refused tab or space adds no pane");
        assert_eq!(m.sidebar.workspaces().len(), 4);
        m.assert_mirror();
    }

    #[test]
    fn three_spaces_round_trip_through_a_session() {
        let mut m = spaces(&[2, 1, 3]);
        let ids = space_ids(&m);
        assert!(m.select_space(ids[1]));
        m.sidebar_apply(Command::RenameSpace {
            space: ids[0],
            name: "api".to_owned(),
        })
        .unwrap();
        m.split(Direction::Right).unwrap();
        let mut ws = Workspace::new();
        ws.push_window(m.window.clone());
        let captured = m.sidebar.capture();
        let session = Session::capture(&ws, |_| PaneState::default(), |_| Some(captured.clone()));
        let loaded = Session::from_json(&session.to_json().unwrap()).unwrap();
        let restored = loaded.restore().expect("a clean session restores");
        assert!(restored.warnings.is_empty());
        let window = restored.workspace.windows()[0].clone();
        assert_eq!(window.tabs().len(), 6);
        assert_eq!(
            window.active_index(),
            2,
            "the shown tab is the lone tab of space 2"
        );
        let sidebar = restored.sidebars[&window.id].clone();
        let (mut model, _) = Model::new(metrics(), TabBarMode::Always);
        no_sidebar(&mut model);
        model.replace_window(window).unwrap();
        assert!(model.install_restored_sidebar(sidebar));
        model.assert_mirror();
        assert_eq!(model.sidebar.workspaces().len(), 3);
        assert_eq!(
            model.sidebar.workspaces().spaces()[0].custom_name(),
            Some("api")
        );
        assert_eq!(
            model.space_range(),
            2..3,
            "the shown space is the one-tab middle one"
        );
        assert_eq!(model.window.active_index(), 2);
        assert_eq!(model.all_panes().len(), 7);
        assert!(model.navigate(TabNav::Number(1)));
        assert!(
            !model.navigate(TabNav::Number(2)),
            "numbering stays in the restored space"
        );
    }
}

#[cfg(test)]
mod hook_guard {
    //! Source guard: no file outside the adapter and the window storage changes the window's
    //! tab list or its active tab directly (FR-SB-1, D-SB-j).
    //!
    //! What the scan does:
    //! - Files in `ALLOWED_FILES` are skipped whole: the adapter (`layout/space.rs`) and the
    //!   window storage (`layout/window.rs`), the only places that may call the mutators.
    //! - Files in `TEST_FILES` are skipped whole: they are `#[cfg(test)]` modules gated in
    //!   their parent (`layout/mod.rs`, `main.rs`).
    //! - Inside every other file, `#[cfg(test)] mod ... { }` blocks are skipped by counting
    //!   braces (strings and char literals are not parsed, so a brace inside one can move the
    //!   end of the skip; that errs toward flagging more, not less).
    //! - Remaining hits are accepted only when they match an `ALLOWED_SITES` entry: a file
    //!   suffix plus text the line must contain, each with its reason.

    /// Adapter and storage: the mutators are defined or called here by design.
    const ALLOWED_FILES: &[&str] = &["layout/space.rs", "layout/window.rs"];
    /// Test-only modules, gated `#[cfg(test)]` in their parent module.
    const TEST_FILES: &[&str] = &["layout/tests.rs", "audit_b_tests.rs"];
    /// Intentional call sites outside the adapter: (file suffix, text on the line, reason).
    const ALLOWED_SITES: &[(&str, &str, &str)] = &[
        (
            "layout/session.rs",
            "win.push_tab(t);",
            "restore builds the window before it joins the model",
        ),
        (
            "layout/session.rs",
            "win.select(active);",
            "restore sets the saved active tab before the window joins the model",
        ),
        (
            "app.rs",
            "src.move_tab(",
            "cross-window tab move (B-009): Win::move_tab moves the slots and the model through the sidebar adapter",
        ),
        (
            "settings/selftest.rs",
            "sw.select(",
            "debug settings self-test: `sw` is the settings section switcher, not a Window",
        ),
    ];
    /// Method calls that change the window's tab list, its order or its active tab. The
    /// `.select(` entry covers every receiver: `Window::select` is the only `select` on a
    /// window, and the settings switcher's call is listed in `ALLOWED_SITES`.
    const FORBIDDEN: &[&str] = &[
        ".select(",
        ".select_cycle(",
        ".select_number(",
        ".select_cycle_in(",
        ".select_number_in(",
        ".reorder(",
        ".arrange(",
        ".push_tab(",
        ".insert_tab(",
        ".remove_tab(",
        // Workspace-level moves and closes: no caller outside the adapter (the tests in
        // layout/tests.rs are skipped as TEST_FILES), so none is allowed.
        ".move_tab(",
        ".move_tab_to_new_window(",
        ".close_window(",
        "window_mut(",
        "tabs_mut(",
        "window.active =",
        "win.active =",
        "w.active =",
    ];

    /// Whether `line` calls `pattern` on a receiver whose name starts at a word boundary, so
    /// `w.active =` matches `self.w.active =` but not `sw.active =`.
    fn contains_call(line: &str, pattern: &str) -> bool {
        line.match_indices(pattern).any(|(at, _)| {
            let receiver = line[..at].chars().next_back();
            let method_start = pattern.starts_with('.');
            let boundary = receiver.is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
            method_start || boundary
        })
    }

    /// Net `{` minus `}` count of one line (no string or char literal parsing).
    fn brace_delta(line: &str) -> i64 {
        line.chars().fold(0, |d, c| match c {
            '{' => d + 1,
            '}' => d - 1,
            _ => d,
        })
    }

    /// The lines of `text` outside `#[cfg(test)] mod` blocks, with their 1-based numbers.
    fn non_test_lines(text: &str) -> Vec<(usize, &str)> {
        let mut out = Vec::new();
        let mut cfg_test = false;
        // Brace depth inside a skipped test module; `None` outside one.
        let mut depth: Option<i64> = None;
        for (n, line) in text.lines().enumerate() {
            let t = line.trim();
            if let Some(d) = depth {
                let d = d + brace_delta(line);
                depth = (d > 0).then_some(d);
                continue;
            }
            if t == "#[cfg(test)]" {
                cfg_test = true;
                continue;
            }
            if cfg_test {
                cfg_test = false;
                let is_mod = ["mod ", "pub mod ", "pub(crate) mod "]
                    .iter()
                    .any(|p| t.starts_with(p));
                if is_mod {
                    // `#[cfg(test)] mod name;` is a file module: only this line goes.
                    if !t.ends_with(';') {
                        let d = brace_delta(line);
                        depth = (d > 0).then_some(d);
                    }
                    continue;
                }
            }
            out.push((n + 1, line));
        }
        out
    }

    /// Whether `rel` and `line` match an `ALLOWED_SITES` entry.
    fn allowed_site(rel: &str, line: &str) -> bool {
        ALLOWED_SITES
            .iter()
            .any(|(file, text, _)| rel.ends_with(file) && line.contains(text))
    }

    fn visit(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                visit(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    #[test]
    fn no_call_site_mutates_the_window_tabs_outside_the_adapter() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        visit(&root, &mut files);
        let mut hits = Vec::new();
        for file in files {
            let rel = file
                .strip_prefix(&root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if ALLOWED_FILES
                .iter()
                .chain(TEST_FILES)
                .any(|a| rel.ends_with(a))
            {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            for (n, line) in non_test_lines(&text) {
                let call = FORBIDDEN.iter().any(|f| contains_call(line, f));
                if call && !allowed_site(&rel, line) {
                    hits.push(format!("{rel}:{n}: {}", line.trim()));
                }
            }
        }
        assert!(
            hits.is_empty(),
            "direct window tab mutation:\n{}",
            hits.join("\n")
        );
    }
}
