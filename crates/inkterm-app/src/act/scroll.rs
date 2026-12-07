//! Scroll actions: lines, pages, top / bottom, prompts and clearing the scrollback.

use crate::win::Win;
use inkterm_term::Scroll;

impl Win {
    /// Scrolls the viewport (`scroll_line_*`, `scroll_page_*`, `scroll_to_*`).
    pub(crate) fn scroll_view(&mut self, scroll: Scroll) {
        self.panes.active().pane.term.scroll(scroll);
        self.view_changed();
    }

    /// Previous / next shell prompt (OSC 133 `A`), one line while the shell sends no marks.
    pub(crate) fn jump_prompt(&mut self, up: bool) {
        if !self.panes.active().pane.term.jump_to_prompt(up) {
            self.panes
                .active()
                .pane
                .term
                .scroll(Scroll::Lines(if up { 1 } else { -1 }));
        }
        self.view_changed();
    }

    /// Clears the scrollback and keeps the screen (`clear_scrollback`).
    pub(crate) fn clear_scrollback(&mut self) {
        self.panes.active().pane.term.clear_selection();
        self.panes.active().pane.term.clear_history();
        self.selection_changed(self.panes.active_id());
    }

    fn view_changed(&mut self) {
        self.panes.active_mut().pane.snapshot_due = true;
        self.window.request_redraw();
    }
}
