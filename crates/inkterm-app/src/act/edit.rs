//! Edit actions: copy / paste / select all, the clipboard and the search overlay.

use crate::convert;
use crate::paste;
use crate::search::SearchUi;
use crate::win::Win;
use inkterm_macos::macos;
use inkterm_term::{Direction, Scroll, ViewportPoint};
use winit::event::KeyEvent;
use winit::keyboard::{Key as WKey, NamedKey as WNamed};

impl Win {
    /// The Edit menu's `copy:` / `paste:` / `selectAll:` reached this window's responder
    /// (`crate::responder`): the same action the key dispatcher would run for the chord.
    pub(crate) fn menu_edit(&mut self, edit: crate::responder::Edit) {
        self.menu_action(edit.action());
    }

    /// Cmd+F: opens the search overlay (reading-mode light while open, SPEC 3.3).
    pub(crate) fn open_search(&mut self) {
        self.end_carry(self.panes.active_id());
        if self.panes.active().pane.search.is_none() {
            self.panes.active_mut().pane.search = Some(SearchUi {
                saved_offset: self.panes.active().pane.snap.display_offset,
                ..SearchUi::default()
            });
        }
        self.search_changed(self.panes.active_id());
    }

    /// Esc: closes the overlay and restores the viewport it opened on.
    pub(crate) fn close_search(&mut self) {
        let Some(ui) = self.panes.active_mut().pane.search.take() else {
            return;
        };
        self.overlays.pill_hover = None;
        let _ = self.panes.active().pane.term.set_search_query(None);
        self.panes.active().pane.term.scroll(Scroll::Bottom);
        if ui.saved_offset > 0 {
            self.panes.active().pane.term.scroll(Scroll::Lines(
                i32::try_from(ui.saved_offset).unwrap_or(i32::MAX),
            ));
        }
        self.search_changed(self.panes.active_id());
    }

    /// The query or its switches changed: re-run it and focus the nearest match above.
    pub(crate) fn search_edit(&mut self, pn: crate::layout::tree::PaneId) {
        let pslot = self.panes.at_mut(pn);
        let Some(ui) = &mut pslot.pane.search else {
            return;
        };
        let q = ui.query();
        ui.invalid = pslot.pane.term.set_search_query(q.as_ref()).is_err();
        if q.is_some() && !ui.invalid {
            let _ = self
                .panes
                .at(pn)
                .pane
                .term
                .search_next_range(Direction::Backward);
        }
        self.search_changed(pn);
    }

    /// Enter / Cmd+G (older, `Backward`) and Shift+Enter / Cmd+Shift+G (newer), wrapping.
    pub(crate) fn search_step(&mut self, older: bool) {
        if self.panes.active().pane.search.is_some() {
            let dir = if older {
                Direction::Backward
            } else {
                Direction::Forward
            };
            let _ = self.panes.active().pane.term.search_next_range(dir);
            self.search_changed(self.panes.active_id());
        }
    }

    pub(crate) fn search_changed(&mut self, pn: crate::layout::tree::PaneId) {
        self.panes.at_mut(pn).pane.snapshot_due = true;
        self.force_frame = true;
        self.mark_sync(pn);
        self.window.request_redraw();
    }

    /// Keys while the search overlay is open: they edit the query and never reach the PTY.
    /// Returns `true` when the key was handled.
    pub(crate) fn search_key(&mut self, event: &KeyEvent, mods: inkterm_input::Modifiers) -> bool {
        if self.panes.active().pane.search.is_none() || mods.super_key() || mods.ctrl() {
            return false;
        }
        match &event.logical_key {
            WKey::Named(WNamed::Escape) => self.close_search(),
            WKey::Named(WNamed::Enter) => self.search_step(!mods.shift()),
            WKey::Named(WNamed::Backspace) => {
                if let Some(ui) = &mut self.panes.active_mut().pane.search {
                    ui.query.pop();
                }
                self.search_edit(self.panes.active_id());
            }
            WKey::Named(WNamed::Shift | WNamed::Alt | WNamed::Control | WNamed::Super) => {}
            _ => {
                if let Some(text) = event
                    .text
                    .as_ref()
                    .filter(|t| !t.chars().any(char::is_control))
                {
                    self.search_type(self.panes.active_id(), text);
                }
            }
        }
        true
    }

    /// Text typed into the search field (keys or IME commit).
    pub(crate) fn search_type(&mut self, pn: crate::layout::tree::PaneId, text: &str) {
        if let Some(ui) = &mut self.panes.at_mut(pn).pane.search
            && ui.query.len() + text.len() <= 4096
        {
            ui.query.push_str(text);
        }
        self.search_edit(pn);
    }

    /// Cmd+C and copy-on-select: the selection as text (wrapped lines joined, trailing
    /// spaces trimmed by the core).
    pub(crate) fn copy_selection(&mut self, pn: crate::layout::tree::PaneId) {
        let Some(text) = self
            .panes
            .at(pn)
            .pane
            .term
            .selection_text()
            .filter(|t| !t.is_empty())
        else {
            return;
        };
        let Some(cb) = self.clipboard() else {
            return;
        };
        let written = cb
            .set_text(text)
            .inspect_err(|e| tracing::warn!("clipboard: {e}"))
            .is_ok();
        if written {
            self.show_copied();
        }
    }

    /// OSC 52 read (SEC-2): asks, naming the pane's program, then answers with the clipboard
    /// or declines. Nothing is sent without the user's yes.
    pub(crate) fn clipboard_load_request(&mut self, pn: crate::layout::tree::PaneId) {
        let who = self
            .panes
            .at(pn)
            .pane
            .term
            .foreground_job()
            .or_else(|| self.panes.at(pn).pane.term.child_pid())
            .and_then(macos::process_name)
            .map(|n| inkterm_term::sanitize_text(&n, 256))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "the program".to_owned());
        let title = convert::sanitize_title(&self.window.title());
        let answer = confirmed_clipboard_text(
            || macos::confirm_clipboard_read(&who, &title),
            || {
                self.clipboard()
                    .and_then(|cb| cb.get_text().ok())
                    .unwrap_or_default()
            },
        );
        finish_clipboard_load(&self.panes.at(pn).pane.term, answer);
    }

    /// Cmd+V.
    pub(crate) fn paste_clipboard(&mut self) {
        let text = self.clipboard().and_then(|cb| cb.get_text().ok());
        if let Some(text) = text {
            self.paste_text(&text);
        }
    }

    /// Paste and drag-and-drop (SEC-3): bracketed when the application asked for it.
    pub(crate) fn paste_text(&mut self, text: &str) {
        if self.hosts_ui.has_keys() {
            // Into the search of the hosts, never into the shell behind it.
            self.host_type(text);
            return;
        }
        if let Some(line) = paste::into_search(text, self.panes.active().pane.search.is_some()) {
            self.search_type(self.panes.active_id(), &line);
            return;
        }
        // A paste or a drop into the PTY ends a game (docs/specs/lamp-game.md).
        self.games_leave();
        // Paste into the PTY returns a carried lamp (SPEC 3.3 Carry "Release" b).
        if self.panes.active_mut().pane.carry.paste() {
            self.return_lamp(self.panes.active_id());
        }
        let bracketed = self.panes.active().pane.term.input_modes().bracketed_paste;
        let bytes = match paste::plan_with(text, bracketed, self.paste_confirm) {
            paste::Plan::Empty => return,
            paste::Plan::Send(bytes) => bytes,
            paste::Plan::Confirm {
                preview,
                bytes,
                reason,
            } => {
                // SEC-3: show the text with control characters made visible, paste only on
                // confirmation.
                let message = match reason {
                    paste::Reason::MultiLine => {
                        "Paste several lines? The shell runs each line as a command."
                    }
                    paste::Reason::Controls => "Paste text that contains control characters?",
                };
                if !macos::confirm_paste(message, &preview) {
                    return;
                }
                bytes
            }
        };
        self.typed(self.panes.active_id());
        if self.panes.active().pane.snap.display_offset > 0 {
            self.panes.active().pane.term.scroll(Scroll::Bottom);
        }
        if let Some(notice) = paste::refused_notice(self.try_write(self.panes.active_id(), &bytes))
        {
            self.show_notice(self.panes.active_id(), notice);
        }
    }

    /// Selects everything, history included (Cmd+A).
    pub(crate) fn select_all(&mut self) {
        use inkterm_term::{SelectionKind, Side};
        let last = self.panes.active().geo.cols.saturating_sub(1) as usize;
        self.panes.active().pane.term.start_selection(
            SelectionKind::Simple,
            ViewportPoint {
                row: i64::MIN / 4,
                col: 0,
            },
            Side::Left,
        );
        self.panes.active().pane.term.update_selection(
            ViewportPoint {
                row: i64::MAX / 4,
                col: last,
            },
            Side::Right,
        );
        self.selection_changed(self.panes.active_id());
    }

    pub(crate) fn selection_changed(&mut self, pn: crate::layout::tree::PaneId) {
        self.panes.at_mut(pn).pane.snapshot_due = true;
        self.window.request_redraw();
    }

    /// Cmd+Option+R: regex on / off (search open).
    pub(crate) fn toggle_search_regex(&mut self) {
        if let Some(ui) = &mut self.panes.active_mut().pane.search {
            ui.regex = !ui.regex;
            self.search_edit(self.panes.active_id());
        }
    }

    /// Cmd+Option+C: case-sensitive on / off (search open).
    pub(crate) fn toggle_search_case(&mut self) {
        if let Some(ui) = &mut self.panes.active_mut().pane.search {
            ui.case_sensitive = !ui.case_sensitive;
            self.search_edit(self.panes.active_id());
        }
    }
}

/// The text an OSC 52 read may answer with (SEC-2): `ask` is the user's confirmation; only on
/// a yes is the clipboard read (`read`). `None`: declined, the clipboard was not read.
pub(crate) fn confirmed_clipboard_text(
    ask: impl FnOnce() -> bool,
    read: impl FnOnce() -> String,
) -> Option<String> {
    ask().then(read)
}

/// Ends one pending OSC 52 read: answers with `text`, or drops the request when it is `None`
/// (nothing reaches the PTY).
pub(crate) fn finish_clipboard_load(term: &inkterm_term::Terminal, text: Option<String>) {
    match text {
        Some(text) => term.answer_clipboard_load(&text),
        None => term.deny_clipboard_load(),
    }
}
