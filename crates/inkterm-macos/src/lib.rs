//! Inkterm's macOS platform glue (refactor step 8, `docs/specs/refactor-step8.md`): the AppKit
//! and Objective-C calls of the app, and with them their `unsafe` code.
//!
//! The crate is where `unsafe` AppKit code lives, so that the app crate can lose it module by
//! module; every `unsafe` block carries a `SAFETY` comment. It depends on no other Inkterm
//! crate today (the rule allows `inkterm-types` and `inkterm-config`) and never on the
//! terminal, the renderer or a GPU crate; the `arch_rules` test of `inkterm-app` enforces
//! that (R-F3).
//!
//! - [`apple_events`]: Launch Services entry points (open-document, reopen, get-URL and quit
//!   Apple Events, the Finder services).
//! - [`display_link`]: the display link of a window (frame pacing).
//! - [`dock`]: the Dock icon click and the Dock menu.
//! - [`macos`]: small AppKit and process calls (beep, alerts, the Dock badge, process names).
//! - [`secure_input`]: Secure Keyboard Entry.
//! - `registry` (private): the one main-thread registry, the state AppKit callbacks reach.

pub mod apple_events;
pub mod display_link;
pub mod dock;
pub mod macos;
mod registry;
pub mod secure_input;
pub mod titlebar;
