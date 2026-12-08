//! The sidebar's decisions (`docs/specs/sidebar.md`): what a drop, a key, a menu pick or a rename
//! means, as pure functions over the workspace crate's model. The window glue that calls them
//! is `inkterm-app`'s `win/sidebar_*.rs`.
//!
//! - [`drop`]: where a dragged row lands (FR-SB-10).
//! - [`keys`]: the workspace chords, Cmd+B and the focus mode's keys (FR-SB-11).
//! - [`menu`]: the context menus as plain data and their menu ids (FR-SB-8).
//! - [`rename`]: the inline rename of a row and the double-click rule (FR-SB-9).

pub mod drop;
pub mod keys;
pub mod menu;
pub mod rename;
