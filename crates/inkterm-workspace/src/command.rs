//! Commands the app sends into the sidebar model (FR-SB-1..FR-SB-11).

use std::time::Duration;

use crate::ids::{PaneRef, SpaceId, TabRef};
use crate::nav::Dir;
use crate::space::PaneTarget;
use crate::status::Event;

/// A row of the sidebar: a space, a tab or a pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowTarget {
    /// A space (workspace) row.
    Space(SpaceId),
    /// A tab row.
    Tab(TabRef),
    /// A pane row.
    Pane(PaneRef),
}

/// A change of the window's sidebar state. Applied with [`crate::Sidebar::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Creates a space after the shown one (D274). The cwd names it (D273).
    AddSpace {
        /// The working directory of the new pane, if known.
        cwd: Option<String>,
        /// The id of the new tab.
        tab: TabRef,
        /// The id of the new pane.
        pane: PaneRef,
    },
    /// Renames a space; an empty name returns it to the automatic name.
    RenameSpace {
        /// The space.
        space: SpaceId,
        /// The new name, sanitised by the model.
        name: String,
    },
    /// Sets the cwd of the focused pane, which the automatic name follows.
    SetSpaceCwd {
        /// The space.
        space: SpaceId,
        /// The cwd, or `None` when unknown.
        cwd: Option<String>,
    },
    /// Moves a space to a position (drag, or keys).
    MoveSpace {
        /// The space.
        space: SpaceId,
        /// The target position, clamped to the list.
        to: usize,
    },
    /// Shows a space.
    SelectSpace(SpaceId),
    /// Shows the next or previous space, with wraparound.
    CycleSpace(Dir),
    /// Cmd+Ctrl+1..9.
    GotoSpace(u8),
    /// Closes a space and its tabs (after the app's confirmation).
    CloseSpace(SpaceId),
    /// Adds a tab with one pane to a space and shows it there.
    AddTab {
        /// The space that receives the tab.
        space: SpaceId,
        /// The id of the new tab.
        tab: TabRef,
        /// The id of the new pane.
        pane: PaneRef,
    },
    /// Moves a tab into a new space after the shown one and shows it (a no-op for a space's
    /// only tab). Adds no pane, so the window limit does not apply.
    MoveTabToNewSpace {
        /// The tab.
        tab: TabRef,
        /// The cwd that names the new space, if known.
        cwd: Option<String>,
    },
    /// Shows a tab, and its space.
    SelectTab(TabRef),
    /// Shows the next or previous tab of the shown space.
    CycleTab(Dir),
    /// Cmd+1..9 inside the shown space.
    GotoTab(u8),
    /// Closes a tab.
    RemoveTab(TabRef),
    /// Moves a tab to a space at an index (drag between spaces, or reorder).
    MoveTab {
        /// The tab.
        tab: TabRef,
        /// The receiving space.
        to_space: SpaceId,
        /// The index in the receiving space, clamped.
        index: usize,
    },
    /// Splits a pane into an existing tab.
    AddPane {
        /// The tab that receives the pane.
        tab: TabRef,
        /// The id of the new pane.
        pane: PaneRef,
    },
    /// Closes a pane.
    RemovePane(PaneRef),
    /// Moves a pane to another tab or a new tab of the window (FR-SB-10).
    MovePane {
        /// The pane.
        pane: PaneRef,
        /// Where it goes.
        target: PaneTarget,
    },
    /// Expands or collapses a row's children.
    SetExpanded {
        /// The row.
        target: RowTarget,
        /// The new state. Pane rows have no children and ignore it.
        expanded: bool,
    },
    /// Sets the Cmd+B override (`None` follows the config).
    SetShown(Option<bool>),
    /// Sets the width of this window's sidebar (`None` follows the config).
    SetWidth(Option<f64>),
    /// Says whether the window is the key window (D281: result and unseen marks need key and
    /// visible).
    SetWindowKey(bool),
    /// Says whether the window is visible: not minimised, not occluded. Running time needs
    /// visible but not key (FR-SB-7, D280).
    SetWindowVisible(bool),
    /// Says which pane has keyboard focus.
    FocusPane(PaneRef),
    /// A status event of a pane (FR-SB-7). Ignored for panes the window does not hold.
    Status {
        /// The pane.
        pane: PaneRef,
        /// The event.
        event: Event,
        /// When it happened, on the caller's origin.
        now: Duration,
    },
}
