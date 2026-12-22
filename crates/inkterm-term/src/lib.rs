//! Terminal core wrapper over `alacritty_terminal` (SPEC 5.3, 5.4, 5.5).
//!
//! The crate exposes [`Terminal`] and plain data types; nothing from `alacritty_terminal`
//! leaks out. Data flow per pane: PTY -> [`preparse`] (protocol layer) -> `vte` processor ->
//! [`handler`] wrapper (line identity, modes the core lacks) -> core `Term`.
//!
//! This crate must never depend on winit, wgpu or AppKit (SPEC 5.2). `unsafe` is denied
//! except two audited spots: the passwd lookup (`sys.rs`) and registering the PTY with the
//! poller (`pane.rs`, required by the dependency's API).
#![deny(unsafe_code)]

mod convert;
mod engine;
mod fall;
mod handler;
mod image_engine;
pub mod images;
mod lines;
mod links;
mod listener;
mod logical;
mod modes;
mod pane;
mod preparse;
mod reports;
mod snapshot;
mod status;
mod sys;
mod terminal;
mod types;

#[cfg(test)]
mod tests;

pub use engine::SearchError;
pub use fall::{ClearGlyph, ClearSnapshot, DEFAULT_MAX_GLYPHS};
pub use links::{check_link, sanitize_text};
pub use pane::{OutputTap, QueueFull};
pub use snapshot::Snapshot;
pub use terminal::{MirrorFeed, RemoteSink, SizedVerdict, Terminal};
pub use types::*;

/// The program the default command starts through `login(1)`: the user's login shell, from the
/// directory service, else `$SHELL`, else `/bin/zsh`.
#[must_use]
pub fn login_shell_program() -> String {
    sys::login_program()
}

/// Crate version, used for `XTVERSION` and `TERM_PROGRAM_VERSION`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
