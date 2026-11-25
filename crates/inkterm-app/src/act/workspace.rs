//! Workspace actions: tabs, panes and windows (SPEC 6, FR-TAB-1, FR-SPL-1). The window's
//! operations live in [`crate::win`] (`panes.rs`); this maps the configured actions to them.

use crate::layout::RESIZE_STEP_PT;
use crate::layout::geom::Direction;
use crate::shortcuts::Shortcut;
use crate::win::Win;
use inkterm_config::keys::Action;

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
            Action::CloseWindow => {
                if self.confirm_close_window() {
                    self.close_requested = true;
                }
            }
            Action::NextTab => self.select_tab(|w| w.select_cycle(true)),
            Action::PreviousTab => self.select_tab(|w| w.select_cycle(false)),
            Action::RenameTab => {
                let index = self.model.window.active_index();
                self.begin_tab_rename(index);
            }
            Action::LastTab => self.select_tab(|w| w.select_number(9)),
            Action::GotoTab1 => self.select_tab(|w| w.select_number(1)),
            Action::GotoTab2 => self.select_tab(|w| w.select_number(2)),
            Action::GotoTab3 => self.select_tab(|w| w.select_number(3)),
            Action::GotoTab4 => self.select_tab(|w| w.select_number(4)),
            Action::GotoTab5 => self.select_tab(|w| w.select_number(5)),
            Action::GotoTab6 => self.select_tab(|w| w.select_number(6)),
            Action::GotoTab7 => self.select_tab(|w| w.select_number(7)),
            Action::GotoTab8 => self.select_tab(|w| w.select_number(8)),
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
