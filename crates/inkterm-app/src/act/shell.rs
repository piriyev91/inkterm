//! Shell actions: clear buffer, export text, print, and the shell-integration actions (select /
//! copy the output of the last command or of the command under the pointer, FR-SH-2).

use crate::export;
use crate::print::{self, PrintOutcome};
use crate::win::Win;
use inkterm_term::{
    LineId, LineInfo, LineRange, Scroll, SelectionKind, Side, Terminal, ViewportPoint,
};
use objc2::MainThreadMarker;

/// Most pages scrolled while looking for the ends of an output range.
const MAX_PAGES: usize = 4096;

/// Viewport rows of the two ends of an output range in a snapshot's `lines`; an end outside
/// the viewport is `None`. Line ids are not ordered by row, so each is looked up by identity.
fn locate(lines: &[LineInfo], range: &LineRange) -> (Option<usize>, Option<usize>) {
    let find = |id: LineId| lines.iter().position(|l| l.id == id);
    (find(range.start.line), find(range.end.line))
}

impl Win {
    /// Clear buffer (Cmd+K, SCR-10, Alacritty): history, then ^L so the shell clears the screen
    /// and redraws its prompt. Nothing while the search overlay has the input.
    pub(crate) fn clear_buffer(&mut self) {
        if self.panes.active().pane.search.is_some() {
            return;
        }
        self.panes.active().pane.term.clear_selection();
        self.panes.active().pane.term.clear_history();
        self.write(self.panes.active_id(), b"\x0c");
        self.selection_changed(self.panes.active_id());
    }

    /// The text Export Text and Print work on: the selection if there is one, else the whole
    /// scrollback + screen (FR-MENU-4, FR-MENU-5). Empty when there is nothing to output.
    fn output_text(&mut self) -> String {
        // A selection decides on its own: an all-blank one gives empty text (a notice), not
        // the whole buffer.
        if let Some(selected) = self.panes.active().pane.term.selection_text() {
            return export::clean_selection(&selected);
        }
        export::render_text(&export::buffer_rows(&self.panes.active().pane.term))
    }

    /// Shell > Export Text As... (Cmd+S): save panel, then an atomic UTF-8 write.
    pub(crate) fn export_text(&mut self) {
        let Some(mtm) = MainThreadMarker::new() else {
            self.show_notice(
                self.panes.active_id(),
                "Export failed: not on the main thread",
            );
            return;
        };
        let text = self.output_text();
        if text.is_empty() {
            self.show_notice(self.panes.active_id(), "Nothing to export");
            return;
        }
        let Some(path) = export::ask_path(mtm, export::DEFAULT_NAME) else {
            return;
        };
        match export::write_atomic(&path, &text) {
            Ok(()) => {
                tracing::info!(path = %path.display(), bytes = text.len(), "text exported");
                self.show_notice(self.panes.active_id(), "Text exported");
            }
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "export failed");
                self.show_notice(self.panes.active_id(), &format!("Export failed: {e}"));
            }
        }
    }

    /// Shell > Print... (Cmd+P): the standard print panel with dark text on white.
    pub(crate) fn print_buffer(&mut self) {
        let Some(mtm) = MainThreadMarker::new() else {
            self.show_notice(
                self.panes.active_id(),
                "Print failed: not on the main thread",
            );
            return;
        };
        let text = self.output_text();
        if text.is_empty() {
            self.show_notice(self.panes.active_id(), "Nothing to print");
            return;
        }
        // The configured family and size (FR-MENU-5); the bundled family is the default.
        let family = self.opts_layout.font.as_deref().unwrap_or("Courier Prime");
        let font = Some((family, f64::from(self.base_font_size)));
        if print::print_text(mtm, &text, "Terminal Output", font) == PrintOutcome::Printed {
            tracing::info!(bytes = text.len(), "buffer printed");
        }
    }

    /// Cmd+Shift+A / the context menu: selects the output of the command at `at` (`None`: the
    /// last finished one), scrolling the view as far as its ends need. A notice says so when
    /// the pane has no such output (no shell integration, alternate screen, evicted lines).
    pub(crate) fn select_output_at(&mut self, at: Option<LineId>) {
        if self.panes.active().pane.search.is_some() {
            return;
        }
        if !self.select_output(at) {
            self.show_notice(self.panes.active_id(), " No command output to select ");
        }
    }

    /// Context menu: copies the output of the command at `at`, leaving it selected.
    pub(crate) fn copy_output_at(&mut self, at: Option<LineId>) {
        let text = if self.select_output(at) {
            self.panes
                .active()
                .pane
                .term
                .selection_text()
                .map(|t| export::clean_selection(&t))
                .filter(|t| !t.is_empty())
        } else {
            None
        };
        let Some(text) = text else {
            self.show_notice(self.panes.active_id(), " No command output to copy ");
            return;
        };
        let copied = match self.clipboard() {
            Some(cb) => cb
                .set_text(text)
                .inspect_err(|e| tracing::warn!("clipboard: {e}"))
                .is_ok(),
            None => false,
        };
        if copied {
            self.show_copied();
        }
        self.show_notice(
            self.panes.active_id(),
            if copied {
                " Command output copied "
            } else {
                " Copy failed "
            },
        );
    }

    /// Selects the range of [`inkterm_term::Terminal::command_output`] for `at`; `false`: no
    /// output, or an end is gone from the scrollback.
    fn select_output(&mut self, at: Option<LineId>) -> bool {
        let selected = select_command_output(&self.panes.active().pane.term, at);
        if selected {
            self.selection_changed(self.panes.active_id());
        }
        selected
    }
}

/// Selects the output of the command at `at` (`None`: the last finished one). Selection points
/// are line anchored in the core, so only the two ends have to be on screen one after the
/// other: the start is revealed first (scrolling up), the end second (scrolling down).
fn select_command_output(term: &Terminal, at: Option<LineId>) -> bool {
    let Some(range) = term.command_output(at) else {
        return false;
    };
    if locate(&term.snapshot().lines, &range) == (None, None) {
        term.scroll(Scroll::Bottom);
    }
    let Some(start) = reveal(term, &range, true) else {
        return false;
    };
    term.clear_selection();
    let point = |row: usize, col: usize| ViewportPoint {
        row: i64::try_from(row).unwrap_or(0),
        col,
    };
    term.start_selection(
        SelectionKind::Simple,
        point(start, range.start.col),
        Side::Left,
    );
    let Some(end) = reveal(term, &range, false) else {
        term.clear_selection();
        return false;
    };
    term.update_selection(point(end, range.end.col), Side::Right);
    true
}

/// Scrolls a page at a time until the start (up) or the end (down) of `range` is in the
/// viewport; its row. `None` when the scrollback ends first.
fn reveal(term: &Terminal, range: &LineRange, start: bool) -> Option<usize> {
    for _ in 0..MAX_PAGES {
        let snap = term.snapshot();
        let (s, e) = locate(&snap.lines, range);
        if let Some(row) = if start { s } else { e } {
            return Some(row);
        }
        term.scroll(if start {
            Scroll::PageUp
        } else {
            Scroll::PageDown
        });
        if term.snapshot().display_offset == snap.display_offset {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_term::{LinePoint, Screen};

    fn id(value: u64) -> LineId {
        LineId {
            screen: Screen::Primary,
            value,
        }
    }

    fn lines(ids: &[u64]) -> Vec<LineInfo> {
        ids.iter()
            .map(|&v| LineInfo {
                id: id(v),
                generation: 0,
            })
            .collect()
    }

    fn range(a: u64, b: u64) -> LineRange {
        let p = |v| LinePoint {
            line: id(v),
            col: 0,
        };
        LineRange {
            start: p(a),
            end: p(b),
        }
    }

    #[test]
    fn both_ends_are_found_by_identity_not_by_order() {
        // Ids are not ordered by row (rows inserted at a scroll region keep old ids).
        let view = lines(&[40, 41, 7, 8, 9]);
        assert_eq!(locate(&view, &range(41, 8)), (Some(1), Some(3)));
        assert_eq!(locate(&view, &range(40, 40)), (Some(0), Some(0)));
    }

    #[test]
    fn an_end_outside_the_viewport_is_none() {
        let view = lines(&[10, 11, 12]);
        assert_eq!(locate(&view, &range(3, 11)), (None, Some(1)), "start above");
        assert_eq!(locate(&view, &range(11, 99)), (Some(1), None), "end below");
        assert_eq!(locate(&view, &range(3, 99)), (None, None), "neither");
        assert_eq!(locate(&[], &range(3, 99)), (None, None));
    }

    #[test]
    fn the_alternate_screen_is_another_id_space() {
        let view = vec![LineInfo {
            id: LineId {
                screen: Screen::Alternate,
                value: 5,
            },
            generation: 0,
        }];
        assert_eq!(locate(&view, &range(5, 5)), (None, None));
    }

    #[test]
    fn output_longer_than_three_pages_is_selected_whole() {
        use inkterm_term::{TermSize, TerminalConfig};
        let term = Terminal::headless(
            TermSize {
                rows: 10,
                cols: 40,
                cell_width: 8,
                cell_height: 16,
            },
            TerminalConfig::default(),
        );
        let mut feed = String::from("\x1b]133;A\x07$ \x1b]133;B\x07cmd\r\n\x1b]133;C\x07");
        for n in 0..45 {
            feed.extend(["line ", &n.to_string(), "\r\n"]);
        }
        feed.push_str("\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07");
        term.feed(feed.as_bytes());
        assert!(select_command_output(&term, None));
        let text = term.selection_text().unwrap();
        let got: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(got.len(), 45, "{got:?}");
        assert_eq!(got[0], "line 0");
        assert_eq!(got[44], "line 44");
        assert!(
            !select_command_output(
                &Terminal::headless(
                    TermSize {
                        rows: 3,
                        cols: 10,
                        cell_width: 8,
                        cell_height: 16
                    },
                    TerminalConfig::default()
                ),
                None
            ),
            "no marks, no output"
        );
    }
}
