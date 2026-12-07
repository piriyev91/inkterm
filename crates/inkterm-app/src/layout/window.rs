//! Window-level values of the layout (FR-WIN-1, FR-TAB-1): ids, the tab bar mode, the saved
//! frame, tab cycling and numbering, and the tabs of a window that a session restore hands over.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::tab::{Tab, TabId};

/// Identifier of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u64);

/// `window.tab_bar` (3.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabBarMode {
    /// Shown when the window has more than one tab.
    #[default]
    Auto,
    Always,
    Never,
}

impl TabBarMode {
    pub fn visible(self, tabs: usize) -> bool {
        match self {
            Self::Auto => tabs > 1,
            Self::Always => true,
            Self::Never => false,
        }
    }
}

/// Window frame in screen points (session restore).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    /// Finite position and a positive, finite size.
    pub fn is_valid(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|v| v.is_finite())
            && self.width > 0.0
            && self.height > 0.0
    }
}

/// The flat index the next (`forward`) or previous tab inside `scope` has, wrapping within it,
/// when the tab at `current` is shown. `None` when the scope holds fewer than two tabs.
#[must_use]
pub(crate) fn cycle_target(scope: &Range<usize>, current: usize, forward: bool) -> Option<usize> {
    let n = scope.len();
    if n < 2 {
        return None;
    }
    // A shown tab outside the scope (a caller bug) cycles from the scope's first tab.
    let at = current
        .checked_sub(scope.start)
        .filter(|i| *i < n)
        .unwrap_or(0);
    let j = if forward {
        (at + 1) % n
    } else {
        (at + n - 1) % n
    };
    Some(scope.start + j)
}

/// The flat index of tab `number` (1-based; 9 is the last) inside `scope`. `None` when the scope
/// has no such tab or `number` is not 1..=9.
#[must_use]
pub(crate) fn number_target(scope: &Range<usize>, number: usize) -> Option<usize> {
    let at = match number {
        1..=8 => number - 1,
        9 => scope.len().checked_sub(1)?,
        _ => return None,
    };
    (at < scope.len()).then_some(scope.start + at)
}

/// The tabs of one window outside a [`super::model::Model`]: what a session restore builds for
/// a window before it opens (FR-WIN-2). A value handed over once; the open window's tab order
/// and shown tab live in its sidebar (`inkterm_workspace::Sidebar`) alone.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredWindow {
    pub id: WindowId,
    /// The tabs in flat order: space by space, tab by tab.
    tabs: Vec<Tab>,
    /// The flat index of the shown tab.
    active: usize,
    /// The saved frame, when it is valid.
    pub frame: Option<Frame>,
    pub fullscreen: bool,
}

impl StoredWindow {
    /// `active` is clamped into `tabs`.
    pub fn new(id: WindowId, tabs: Vec<Tab>, active: usize) -> Self {
        let active = active.min(tabs.len().saturating_sub(1));
        Self {
            id,
            tabs,
            active,
            frame: None,
            fullscreen: false,
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    /// The tabs in flat order and the flat index of the shown one.
    pub fn into_parts(self) -> (Vec<Tab>, usize) {
        (self.tabs, self.active)
    }
}

/// An open inline title edit of a tab (D-FIX-15): the tab and the text typed so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabRename {
    pub tab: TabId,
    pub text: String,
}

/// The custom title a rename commits (D-FIX-15): the trimmed text, or `None` when it is empty,
/// which restores the automatic title.
#[must_use]
pub fn rename_value(text: &str) -> Option<&str> {
    let t = text.trim();
    (!t.is_empty()).then_some(t)
}

/// What closing a pane closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// Only the pane; its tab lives on.
    Pane(TabId),
    /// The pane was the tab's last one: the tab closed.
    Tab(TabId),
    /// The tab was the window's last one: the window closed.
    Window(WindowId),
    /// The last pane of a workspace closed; the close dialog escalates to the workspace
    /// (D-SB-aa). The model closes a workspace through its last tab (`Closed::Tab`); the window
    /// glue handles this variant like a closed tab should a close path produce it.
    Space,
}
