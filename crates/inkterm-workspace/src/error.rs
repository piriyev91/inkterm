//! Refusals of a model change. A refused change leaves the model as it was.

use std::fmt;

use crate::ids::{PaneRef, SpaceId, TabRef};

/// Why a [`crate::Workspaces`] or [`crate::Sidebar`] change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// No space with this id.
    UnknownSpace(SpaceId),
    /// No tab with this id.
    UnknownTab(TabRef),
    /// No pane with this id.
    UnknownPane(PaneRef),
    /// The tab id is already in the window.
    DuplicateTab(TabRef),
    /// The pane id is already in the window.
    DuplicatePane(PaneRef),
    /// The tab already holds `limit` panes (D272).
    TabFull {
        /// The per-tab limit.
        limit: usize,
    },
    /// The window already holds `limit` panes (D272).
    WindowFull {
        /// The per-window limit.
        limit: usize,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSpace(id) => write!(f, "no space {}", id.get()),
            Self::UnknownTab(id) => write!(f, "no tab {}", id.get()),
            Self::UnknownPane(id) => write!(f, "no pane {}", id.get()),
            Self::DuplicateTab(id) => write!(f, "tab {} is already in the window", id.get()),
            Self::DuplicatePane(id) => write!(f, "pane {} is already in the window", id.get()),
            Self::TabFull { limit } => write!(f, "a tab holds at most {limit} panes"),
            Self::WindowFull { limit } => write!(f, "a window holds at most {limit} panes"),
        }
    }
}

impl std::error::Error for Error {}
