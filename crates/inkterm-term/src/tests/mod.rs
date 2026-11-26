//! Crate tests that need internals (suites T-PRE, T-SEED basis, SEC-1, SEC-6, PTY).

mod engine;
mod fall;
mod line_identity;
mod mirror;
mod mirror_race;
mod preparse_props;
mod pty;
mod ref_upstream;

use crate::{TermSize, Terminal, TerminalConfig};

pub(crate) fn headless(rows: u16, cols: u16) -> Terminal {
    Terminal::headless(TermSize::new(rows, cols), TerminalConfig::default())
}

pub(crate) fn headless_with_history(rows: u16, cols: u16, scrollback: usize) -> Terminal {
    Terminal::headless(
        TermSize::new(rows, cols),
        TerminalConfig {
            scrollback,
            ..TerminalConfig::default()
        },
    )
}

/// Feeds `input` and returns what the pane wrote back to the PTY.
pub(crate) fn replies(t: &Terminal, input: &[u8]) -> Vec<u8> {
    let _ = t.take_pty_output();
    t.feed(input);
    t.take_pty_output()
}

pub(crate) fn screen_text(t: &Terminal) -> Vec<String> {
    let s = t.snapshot();
    (0..s.rows).map(|r| s.row_text(r)).collect()
}
