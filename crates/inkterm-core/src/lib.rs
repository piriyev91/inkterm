//! Inkterm application core (refactor step 7, `docs/specs/refactor-step7.md`): the decisions of
//! the app's features as code without I/O, so they are tested headless.
//!
//! The crate names no window, GPU, AppKit, terminal or PTY type and reads no clock: every input
//! is a plain value, time included. The app (`inkterm-app`) converts its events into these
//! values, calls in, and carries out what comes back. The dependency rules are enforced by the
//! `arch_rules` test of `inkterm-app` (R-F2, R-7).
//!
//! - [`sidebar`]: the sidebar's pure decisions (drag and drop, keys, context menus, rename).
#![forbid(unsafe_code)]

pub mod hosts;
pub mod sidebar;
