//! Shell actions: clear buffer, export text, print; later the shell-integration actions.

use crate::export;
use crate::print::{self, PrintOutcome};
use crate::win::Win;
use objc2::MainThreadMarker;

impl Win {
    /// Clear buffer (Cmd+K, SCR-10, Alacritty): history, then ^L so the shell clears the screen
    /// and redraws its prompt. Nothing while the search overlay has the input.
    pub(crate) fn clear_buffer(&mut self) {
        if self.pane.search.is_some() {
            return;
        }
        self.pane.term.clear_selection();
        self.pane.term.clear_history();
        self.write(b"\x0c");
        self.selection_changed();
    }

    /// The text Export Text and Print work on: the selection if there is one, else the whole
    /// scrollback + screen (FR-MENU-4, FR-MENU-5). Empty when there is nothing to output.
    fn output_text(&mut self) -> String {
        // A selection decides on its own: an all-blank one gives empty text (a notice), not
        // the whole buffer.
        if let Some(selected) = self.pane.term.selection_text() {
            return export::clean_selection(&selected);
        }
        export::render_text(&export::buffer_rows(&self.pane.term))
    }

    /// Shell > Export Text As... (Cmd+S): save panel, then an atomic UTF-8 write.
    pub(crate) fn export_text(&mut self) {
        let Some(mtm) = MainThreadMarker::new() else {
            self.show_notice("Export failed: not on the main thread");
            return;
        };
        let text = self.output_text();
        if text.is_empty() {
            self.show_notice("Nothing to export");
            return;
        }
        let Some(path) = export::ask_path(mtm, export::DEFAULT_NAME) else {
            return;
        };
        match export::write_atomic(&path, &text) {
            Ok(()) => {
                tracing::info!(path = %path.display(), bytes = text.len(), "text exported");
                self.show_notice("Text exported");
            }
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "export failed");
                self.show_notice(&format!("Export failed: {e}"));
            }
        }
    }

    /// Shell > Print... (Cmd+P): the standard print panel with dark text on white.
    pub(crate) fn print_buffer(&mut self) {
        let Some(mtm) = MainThreadMarker::new() else {
            self.show_notice("Print failed: not on the main thread");
            return;
        };
        let text = self.output_text();
        if text.is_empty() {
            self.show_notice("Nothing to print");
            return;
        }
        // The configured family and size (FR-MENU-5); the bundled family is the default.
        let family = self.opts_layout.font.as_deref().unwrap_or("Courier Prime");
        let font = Some((family, f64::from(self.base_font_size)));
        if print::print_text(mtm, &text, "Terminal Output", font) == PrintOutcome::Printed {
            tracing::info!(bytes = text.len(), "buffer printed");
        }
    }
}
