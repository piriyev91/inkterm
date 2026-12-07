//! Window, tab and split layout (SPEC 3.2, 4.5 FR-WIN-1/2, FR-TAB-1, FR-SPL-1/2, 6, Q6).
//!
//! Pure data and geometry in points, device pixels and pane ids: no winit, wgpu or AppKit
//! types, so T-LAYOUT runs headless. The window glue owns one [`model::Model`] per window,
//! resolves a [`tab::Viewport`] from the window's content size, backing scale and config, and
//! draws the [`tab::Computed`] rectangles.
//!
//! One tab model (refactor step 6): the window's `inkterm_workspace::Sidebar` alone holds the
//! spaces, the tab order and the shown tab; the model stores each tab's split tree by id.
//!
//! - [`tree`]: the split tree of a tab (ratios, split, close, equalise, divider moves).
//! - [`tab`]: focus, zoom, focus by direction, keyboard resize, divider drag, layout.
//! - [`model`], [`space`]: one window's tabs and every operation that changes them.
//! - [`window`]: window ids, the tab bar mode, the saved frame, a restored window's tabs.
//! - [`session`]: session.json (serde, atomic write, debounce, robust load).

#[allow(
    dead_code,
    reason = "session restore (FR-WIN-2), tab rename and window moves are wired by later packages"
)]
pub mod geom;
pub(crate) mod model;
#[allow(
    dead_code,
    reason = "session restore (FR-WIN-2), tab rename and window moves are wired by later packages"
)]
pub mod session;
pub(crate) mod sidebar_drop;
pub(crate) mod space;
#[allow(
    dead_code,
    reason = "session restore (FR-WIN-2), tab rename and window moves are wired by later packages"
)]
pub mod tab;
#[allow(
    dead_code,
    reason = "session restore (FR-WIN-2), tab rename and window moves are wired by later packages"
)]
pub mod tree;
#[allow(
    dead_code,
    reason = "session restore (FR-WIN-2), tab rename and window moves are wired by later packages"
)]
pub mod window;

#[cfg(test)]
mod session_file_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trace_tests;

/// Width of the desk gap between sheets (3.2).
pub const DIVIDER_PT: f64 = 6.0;
/// Width of the draggable area centred on a divider (3.2).
pub const DIVIDER_HIT_PT: f64 = 10.0;
/// Height of the tab bar when shown (3.9).
pub const TAB_BAR_PT: f64 = 30.0;
/// Keyboard resize step (Cmd+Ctrl+Arrow).
pub const RESIZE_STEP_PT: f64 = 20.0;
/// Minimum pane size in cells (not in SPEC; chosen so a pane always shows a usable prompt).
pub const MIN_PANE_COLS: u16 = 10;
pub const MIN_PANE_ROWS: u16 = 3;
/// Longest tab title override, in characters.
#[allow(dead_code, reason = "used by tab rename (later)")]
pub const TITLE_MAX_CHARS: usize = 256;

/// Minimum sheet size in points for a cell size and the sheet's inner padding.
pub fn min_pane_size(cell_w: f64, cell_h: f64, padding: f64) -> (f64, f64) {
    (
        f64::from(MIN_PANE_COLS) * cell_w + 2.0 * padding,
        f64::from(MIN_PANE_ROWS) * cell_h + 2.0 * padding,
    )
}
