//! Workspace actions: tabs, panes, windows and workspaces (SPEC 6, FR-TAB-1, FR-SPL-1,
//! FR-SB-11). The window's operations live in [`crate::win`] (`panes.rs`, `sidebar_focus.rs`);
//! this maps the configured actions to them.

use crate::layout::RESIZE_STEP_PT;
use crate::layout::geom::Direction;
use crate::layout::space::TabNav;
use crate::shortcuts::Shortcut;
use crate::win::Win;
use inkterm_config::keys::Action;
use inkterm_core::sidebar::keys::{RenameTabAt, rename_tab_at, workspace_nav};
use inkterm_workspace::RowTarget;

impl Win {
    /// Workspace actions. Returns `false` for an action that is not one of them.
    pub(crate) fn act_workspace(&mut self, action: Shortcut) -> bool {
        match action {
            Action::NewTab => self.new_tab(),
            Action::ClosePane => {
                let id = self.model.focused();
                if self.confirm_close_pane(id) {
                    self.close_pane_id(id);
                }
            }
            // Session mode: the window hides and its sessions keep running, no dialog (D-SS-41).
            Action::CloseWindow if crate::mux_link::connected() && !self.is_hotkey() => {
                self.hide_requested = true;
            }
            Action::CloseWindow | Action::CloseWindowEndSessions => {
                if self.confirm_close_window() {
                    self.close_requested = true;
                }
            }
            Action::NextTab => self.select_tab(TabNav::Cycle(true)),
            Action::PreviousTab => self.select_tab(TabNav::Cycle(false)),
            Action::RenameTab => match rename_tab_at(
                self.sidebar_expanded(),
                self.model.sidebar.workspaces().shown_tab(),
            ) {
                // The tab bar is hidden while the sidebar is expanded: the shown tab's row.
                RenameTabAt::Row(tab) => {
                    self.sidebar_begin_rename(RowTarget::Tab(tab));
                }
                RenameTabAt::Bar | RenameTabAt::Nothing => {
                    let index = self.model.active_index();
                    self.begin_tab_rename(index);
                }
            },
            Action::LastTab => self.select_tab(TabNav::Number(9)),
            Action::GotoTab1 => self.select_tab(TabNav::Number(1)),
            Action::GotoTab2 => self.select_tab(TabNav::Number(2)),
            Action::GotoTab3 => self.select_tab(TabNav::Number(3)),
            Action::GotoTab4 => self.select_tab(TabNav::Number(4)),
            Action::GotoTab5 => self.select_tab(TabNav::Number(5)),
            Action::GotoTab6 => self.select_tab(TabNav::Number(6)),
            Action::GotoTab7 => self.select_tab(TabNav::Number(7)),
            Action::GotoTab8 => self.select_tab(TabNav::Number(8)),
            Action::NewWorkspace => {
                if self.workspace_actions_enabled() {
                    self.new_workspace();
                }
            }
            Action::CloseWorkspace => self.close_shown_workspace(),
            Action::RenameWorkspace => self.rename_workspace(),
            Action::ToggleSidebar => self.toggle_sidebar(),
            Action::FocusSidebar => self.focus_sidebar(),
            Action::NextWorkspace
            | Action::PreviousWorkspace
            | Action::GotoWorkspace1
            | Action::GotoWorkspace2
            | Action::GotoWorkspace3
            | Action::GotoWorkspace4
            | Action::GotoWorkspace5
            | Action::GotoWorkspace6
            | Action::GotoWorkspace7
            | Action::GotoWorkspace8
            | Action::LastWorkspace => {
                if let Some(nav) = workspace_nav(action) {
                    self.select_workspace(nav);
                }
            }
            Action::SplitRight => self.split(Direction::Right),
            Action::SplitDown => self.split(Direction::Down),
            Action::FocusPaneLeft => {
                self.change_focus(|t, vp| t.focus_direction(Direction::Left, vp));
            }
            Action::FocusPaneRight => {
                self.change_focus(|t, vp| t.focus_direction(Direction::Right, vp));
            }
            Action::FocusPaneUp => self.change_focus(|t, vp| t.focus_direction(Direction::Up, vp)),
            Action::FocusPaneDown => {
                self.change_focus(|t, vp| t.focus_direction(Direction::Down, vp));
            }
            Action::NextPane => self.change_focus(|t, _| t.focus_cycle(true)),
            Action::PreviousPane => self.change_focus(|t, _| t.focus_cycle(false)),
            Action::ResizePaneLeft => {
                self.change_layout(|t, vp| t.resize(Direction::Left, RESIZE_STEP_PT, vp));
            }
            Action::ResizePaneRight => {
                self.change_layout(|t, vp| t.resize(Direction::Right, RESIZE_STEP_PT, vp));
            }
            Action::ResizePaneUp => {
                self.change_layout(|t, vp| t.resize(Direction::Up, RESIZE_STEP_PT, vp));
            }
            Action::ResizePaneDown => {
                self.change_layout(|t, vp| t.resize(Direction::Down, RESIZE_STEP_PT, vp));
            }
            Action::ZoomPane => self.change_layout(|t, _| t.toggle_zoom()),
            Action::EqualizePanes => self.change_layout(|t, _| {
                t.equalise();
                true
            }),
            _ => return false,
        }
        true
    }
}
