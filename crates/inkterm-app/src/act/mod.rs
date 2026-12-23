//! Action dispatch: one exhaustive match over [`inkterm_config::keys::Action`] (and the fixed
//! shortcuts of [`crate::shortcuts::Fixed`]). A new action breaks the build here until it is
//! given an arm. The arms call the methods of the area files (view, edit, scroll, shell, app);
//! actions whose feature a later package builds go to [`Win::not_available`].

mod app;
pub(crate) mod edit;
mod scroll;
mod shell;
mod view;
mod workspace;

use crate::shortcuts::{Fixed, LampStep, Step};
use crate::win::Win;
use inkterm_config::keys::Action;

impl Win {
    /// Runs a configured action (Quit is decided by the key handler before this runs).
    #[allow(
        clippy::too_many_lines,
        reason = "one arm per action: the match is the exhaustive table of SPEC 6"
    )]
    pub(crate) fn run_shortcut(&mut self, action: Action) {
        match action {
            // The key handler returns to the event loop, which asks to close and quits.
            Action::Quit | Action::QuitEndSessions => {}
            Action::OpenSettings => self.open_settings(),
            Action::NextWaiting => self.go_to_waiting(),
            Action::OpenConfigFile => self.open_config_file(),

            Action::Copy => self.copy_selection(self.panes.active_id()),
            Action::Paste => self.paste_clipboard(),
            Action::SelectAll => self.select_all(),
            Action::Find => self.open_search(),
            Action::FindNext => self.search_step(true),
            Action::FindPrevious => self.search_step(false),

            Action::ClearBuffer => self.clear_buffer(),
            Action::ExportText => self.export_text(),
            Action::Print => self.print_buffer(),

            Action::ScrollLineUp => self.scroll_view(inkterm_term::Scroll::Lines(1)),
            Action::ScrollLineDown => self.scroll_view(inkterm_term::Scroll::Lines(-1)),
            Action::ScrollPageUp => self.scroll_view(inkterm_term::Scroll::PageUp),
            Action::ScrollPageDown => self.scroll_view(inkterm_term::Scroll::PageDown),
            Action::ScrollToTop => self.scroll_view(inkterm_term::Scroll::Top),
            Action::ScrollToBottom => self.scroll_view(inkterm_term::Scroll::Bottom),
            Action::PreviousPrompt => self.jump_prompt(true),
            Action::NextPrompt => self.jump_prompt(false),
            Action::ClearScrollback => self.clear_scrollback(),

            Action::ZoomIn => self.zoom_step(1.0),
            Action::ZoomOut => self.zoom_step(-1.0),
            Action::ZoomReset => self.zoom(None),
            Action::Fullscreen => self.toggle_fullscreen(),
            Action::ToggleLamp => self.toggle_lamp(),
            Action::ToggleTheme => self.toggle_theme(),
            Action::TogglePlain => self.toggle_plain(),
            Action::NarrowLight => self.step_lamp(LampStep::HalfAngle(Step::Down)),
            Action::WidenLight => self.step_lamp(LampStep::HalfAngle(Step::Up)),
            Action::TiltLightLeft => self.step_lamp(LampStep::Tilt(Step::Down)),
            Action::TiltLightRight => self.step_lamp(LampStep::Tilt(Step::Up)),

            // Tabs and windows: the window layout (P3) adds its arms in `workspace.rs`.
            Action::NewWindow
            | Action::NewTab
            | Action::ClosePane
            | Action::CloseWindow
            | Action::CloseWindowEndSessions
            | Action::NextTab
            | Action::PreviousTab
            | Action::RenameTab
            | Action::GotoTab1
            | Action::GotoTab2
            | Action::GotoTab3
            | Action::GotoTab4
            | Action::GotoTab5
            | Action::GotoTab6
            | Action::GotoTab7
            | Action::GotoTab8
            | Action::LastTab
            // Workspaces and the sidebar (FR-SB-11).
            | Action::ToggleSidebar
            | Action::FocusSidebar
            | Action::NewWorkspace
            | Action::CloseWorkspace
            | Action::RenameWorkspace
            | Action::NextWorkspace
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
                if !self.act_workspace(action) {
                    self.not_available(action, "tabs and windows (P3)");
                }
            }
            // Splits and pane focus: the pane layout (P4), also through `workspace.rs`.
            Action::SplitRight
            | Action::SplitDown
            | Action::FocusPaneLeft
            | Action::FocusPaneRight
            | Action::FocusPaneUp
            | Action::FocusPaneDown
            | Action::NextPane
            | Action::PreviousPane
            | Action::ResizePaneLeft
            | Action::ResizePaneRight
            | Action::ResizePaneUp
            | Action::ResizePaneDown
            | Action::ZoomPane
            | Action::EqualizePanes => {
                if !self.act_workspace(action) {
                    self.not_available(action, "splits and pane focus (P4)");
                }
            }
            Action::ToggleQuickBar => self.toggle_quick_bar(),
            // The hotkey window: the application owns it (`UserEvent::Hotkey`).
            Action::ToggleHotkeyWindow => {
                let _ = self.proxy.send_event(crate::app::UserEvent::Hotkey {
                    id: None,
                    at: std::time::Instant::now(),
                });
            }
            Action::SelectLastOutput => self.select_output_at(None),
            Action::Help => self.open_guide(),
            Action::CheckForUpdates => self.check_for_updates(),
            Action::CycleWeather => self.cycle_weather(),
            // Escaped paste and Secure Keyboard Entry: the menu work (P9).
            Action::PasteEscaped | Action::SecureKeyboardEntry => {
                self.not_available(action, "menus (P9)");
            }
        }
    }

    /// Runs a fixed shortcut (search switches, temporary look comparison keys).
    pub(crate) fn run_fixed(&mut self, shortcut: Fixed) {
        match shortcut {
            Fixed::SearchRegex => self.toggle_search_regex(),
            Fixed::SearchCase => self.toggle_search_case(),
            Fixed::ToggleSoftLamp => self.toggle_soft_lamp(),
            Fixed::LampCandidate(c) => self.set_lamp_candidate(c),
            Fixed::CycleLampModel => self.cycle_lamp_model(),
            Fixed::CycleBottomGates => self.cycle_bottom_gates(),
            Fixed::ToggleBlink => self.toggle_blink(),
        }
    }

    /// An action whose feature a later package builds: says so on the notice row.
    fn not_available(&mut self, action: Action, package: &str) {
        tracing::debug!(
            action = action.name(),
            package,
            "action not implemented yet"
        );
        self.show_notice(
            self.panes.active_id(),
            &format!(" {} is not available yet ", action.name()),
        );
    }
}
