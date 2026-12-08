//! The sidebar's context menus in one window (FR-SB-8, D284): opening the menu at the pointer
//! and running the chosen item. The items and their enabled state are pure data in
//! [`inkterm_core::sidebar::menu`]; every action here calls a flow that exists (new tab and workspace,
//! the close confirmations, the move operations of the drag and drop).

use inkterm_config::keys::Action;
use inkterm_workspace::space::MAX_PANES_PER_TAB;
use inkterm_workspace::{RowTarget, SpaceId, TabRef};
use winit::dpi::PhysicalPosition;

use super::Win;
use super::sidebar_input::hover_of;
use crate::close;
use crate::layout::geom::Direction;
use crate::layout::model::SplitRefused;
use crate::layout::space::PaneDrop;
use crate::layout::tab::TabId;
use crate::layout::tree::PaneId;
use crate::menu::Shortcuts;
use crate::menu_glue::{self, ContextData};
use inkterm_core::sidebar::menu::{self as sidebar_menu, Cmd, Verb};

impl Win {
    /// Whether the row still exists (a menu is modal: the row may go before its pick arrives).
    pub(super) fn sidebar_row_exists(&self, target: RowTarget) -> bool {
        let ws = self.model.sidebar.workspaces();
        match target {
            RowTarget::Space(space) => ws.space(space).is_some(),
            RowTarget::Tab(tab) => ws.tab(tab).is_some(),
            RowTarget::Pane(pane) => ws.tab_of_pane(pane).is_some(),
        }
    }

    /// Opens the context menu of `target` (`None`: the empty space) at the pointer. The row
    /// stays highlighted while the menu is open (the hover state, redrawn only on a change);
    /// afterwards the hover follows the pointer again. Returns when the menu is dismissed; a
    /// chosen item arrives later as a menu event ([`Self::sidebar_menu_run`]). Nothing here
    /// reaches the PTY.
    pub(super) fn show_sidebar_menu(
        &mut self,
        target: Option<RowTarget>,
        pos: PhysicalPosition<f64>,
    ) {
        let facts = sidebar_menu::facts_for(self.model.sidebar.workspaces(), target);
        let items = sidebar_menu::entries(target, &facts);
        self.set_sidebar_hover(target);
        let shortcuts = Shortcuts::new(&self.opts_layout.keybindings);
        let data = ContextData {
            window: self.window.id(),
            link: None,
            uri: None,
            line: None,
        };
        let at = self.sidebar_point(pos);
        menu_glue::show_sidebar_context(&self.window, &shortcuts, &items, data, at);
        // The menu's tracking loop took the button release.
        self.sidebar_paint.take_pressed();
        let hit = self.sidebar_hit(self.ptr);
        self.set_sidebar_hover(hover_of(hit));
        self.window.request_redraw();
    }

    /// Runs a chosen sidebar menu item. The row is checked first: it may be gone.
    pub(crate) fn sidebar_menu_run(&mut self, cmd: Cmd) {
        let Some(row) = cmd.target else {
            match cmd.verb {
                Verb::NewWorkspace => self.new_workspace(),
                Verb::HideSidebar => self.hide_sidebar(),
                _ => {}
            }
            return;
        };
        if !self.sidebar_row_exists(row) {
            return;
        }
        match (cmd.verb, row) {
            (Verb::NewTab, _) => self.sidebar_new_tab(row),
            (Verb::SplitRight, _) => self.sidebar_split(row, Direction::Right),
            (Verb::SplitDown, _) => self.sidebar_split(row, Direction::Down),
            (Verb::Zoom, RowTarget::Pane(_)) => {
                self.select_sidebar_row(row);
                self.act_workspace(Action::ZoomPane);
            }
            (Verb::Rename, _) => {
                self.sidebar_begin_rename(row);
            }
            (Verb::MoveUp, RowTarget::Space(space)) => self.sidebar_step_space(space, false),
            (Verb::MoveDown, RowTarget::Space(space)) => self.sidebar_step_space(space, true),
            (Verb::MoveToWorkspace(space), _) => self.sidebar_move_to_space(row, space),
            (Verb::MoveToNewWorkspace, RowTarget::Tab(tab)) => self.move_tab_to_new_workspace(tab),
            (Verb::MoveToNewTab, RowTarget::Pane(pane)) => self.move_pane_to_new_tab(pane),
            (Verb::Close, _) => self.close_sidebar_row(row),
            // "Move to New Window" needs the app: `App::sidebar_menu_pick` runs it.
            _ => {}
        }
    }

    /// The notice for a full window or tab, for a refused add on `tab` (`None`: the window).
    fn refused_for(&self, tab: Option<TabRef>) -> SplitRefused {
        let full = tab
            .and_then(|t| self.model.sidebar.workspaces().tab(t))
            .is_some_and(|t| t.panes().len() >= MAX_PANES_PER_TAB);
        if full {
            SplitRefused::TabFull
        } else {
            SplitRefused::WindowFull
        }
    }

    /// New Tab on a workspace or tab row: the row's workspace is shown first, the tab is added
    /// at its end. A full window refuses before anything is shown or any PTY starts.
    fn sidebar_new_tab(&mut self, row: RowTarget) {
        if self.model.sidebar.can_add_tab().is_err() {
            self.show_notice(
                self.panes.active_id(),
                &Self::too_many_notice(SplitRefused::WindowFull),
            );
            return;
        }
        self.select_sidebar_row(row);
        self.new_tab();
    }

    /// Split Right / Down: of the tab's focused pane (tab row) or of the pane (pane row), which
    /// is shown first. A full tab or window refuses before anything is shown or any PTY starts.
    fn sidebar_split(&mut self, row: RowTarget, dir: Direction) {
        let tab = match row {
            RowTarget::Tab(tab) => Some(tab),
            RowTarget::Pane(pane) => self.model.sidebar.workspaces().tab_of_pane(pane),
            RowTarget::Space(_) => None,
        };
        let Some(tab) = tab else {
            return;
        };
        if self.model.sidebar.can_add_pane(tab).is_err() {
            let refused = self.refused_for(Some(tab));
            self.show_notice(self.panes.active_id(), &Self::too_many_notice(refused));
            return;
        }
        self.select_sidebar_row(row);
        self.split(dir);
    }

    /// Move Up / Move Down: one place in the workspace list.
    fn sidebar_step_space(&mut self, space: SpaceId, down: bool) {
        let Some(index) = self
            .model
            .sidebar
            .workspaces()
            .spaces()
            .iter()
            .position(|s| s.id() == space)
        else {
            return;
        };
        let to = if down {
            index + 1
        } else {
            index.saturating_sub(1)
        };
        self.move_space(space, to);
    }

    /// Move to Workspace: a tab goes to the end of `space`, a pane into a new tab at its end.
    fn sidebar_move_to_space(&mut self, row: RowTarget, space: SpaceId) {
        let ws = self.model.sidebar.workspaces();
        let own = match row {
            RowTarget::Tab(tab) => ws.space_of_tab(tab),
            RowTarget::Pane(pane) => ws.tab_of_pane(pane).and_then(|tab| ws.space_of_tab(tab)),
            RowTarget::Space(_) => None,
        };
        // Its own workspace: nothing moves (not even to the end).
        if ws.space(space).is_none() || own == Some(space) {
            return;
        }
        match row {
            RowTarget::Tab(tab) => {
                self.move_tab_to_space(TabId(tab.get()), space, usize::MAX);
            }
            RowTarget::Pane(pane) => {
                let drop = PaneDrop::NewTab {
                    space,
                    index: usize::MAX,
                };
                self.move_pane(PaneId(pane.get()), drop);
            }
            RowTarget::Space(_) => {}
        }
    }

    /// Move to New Tab: the pane becomes a tab of its workspace, right after its own tab.
    fn move_pane_to_new_tab(&mut self, pane: inkterm_workspace::PaneRef) {
        let ws = self.model.sidebar.workspaces();
        let Some(tab) = ws.tab_of_pane(pane) else {
            return;
        };
        let Some(space) = ws.space_of_tab(tab).and_then(|id| ws.space(id)) else {
            return;
        };
        let index = space
            .tabs()
            .iter()
            .position(|t| t.id() == tab)
            .map_or(usize::MAX, |i| i + 1);
        let space = space.id();
        self.move_pane(PaneId(pane.get()), PaneDrop::NewTab { space, index });
    }

    /// Move to Workspace > New Workspace for a tab: the tab moves into a new workspace after
    /// the shown one, which is shown. No shell starts and nothing is closed again.
    fn move_tab_to_new_workspace(&mut self, tab: TabRef) {
        self.move_tab_to_new_space(TabId(tab.get()));
    }

    /// Close Workspace: asks (Workspace dialog) over every pane of the workspace. The window's
    /// only workspace closes the window; another one closes its tabs, and the workspace goes
    /// with the last of them.
    pub(crate) fn close_workspace(&mut self, space: SpaceId) {
        let ws = self.model.sidebar.workspaces();
        let Some(found) = ws.space(space) else {
            return;
        };
        let tabs: Vec<TabId> = found.tabs().iter().map(|t| TabId(t.id().get())).collect();
        let panes: Vec<PaneId> = found
            .tabs()
            .iter()
            .flat_map(|t| t.panes().iter().map(|p| PaneId(p.get())))
            .collect();
        let only = ws.len() == 1;
        if !self.confirm_close(close::workspace_scope(only), &panes) {
            return;
        }
        if only {
            self.close_requested = true;
            return;
        }
        for tab in tabs {
            self.close_tab_now(tab);
        }
    }

    /// Hide Sidebar (the empty-space menu): this window's override, as Cmd+B does.
    fn hide_sidebar(&mut self) {
        if self.sidebar_send(inkterm_workspace::Command::SetShown(Some(false))) {
            self.sidebar_changed(self.panes.active_id());
        }
        self.sidebar_relayout();
        self.force_frame = true;
        self.window.request_redraw();
    }
}
