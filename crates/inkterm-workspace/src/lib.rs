//! Workspace model of the sidebar (`docs/specs/sidebar.md`, FR-SB-1..FR-SB-7).
//!
//! A window holds one or more **spaces** (shown to the user as workspaces). A space is an
//! ordered list of tabs, a tab an ordered list of panes. This crate only knows opaque ids
//! ([`TabRef`], [`PaneRef`], [`SpaceId`]) that the app maps to its own tabs and panes, so it
//! depends on no `inkterm-app`, AppKit, wgpu or PTY code.
//!
//! - [`space`]: the model ([`Workspaces`]), the pane limits (D272) and the naming rules (D273).
//! - [`nav`]: keyboard navigation as pure functions (wraparound, Cmd+1..9 numbering).
//! - [`status`]: the per-pane status state machine (FR-SB-7), fed with plain events.
//! - [`sidebar`]: the facade: [`Command`]s in, [`SidebarView`] out.
//! - [`view`]: the view model, pure rectangles and hit testing (FR-SB-5, T-SB-HIT).
//! - [`config`]: the `[sidebar]` values and the presentation rule (FR-SB-4, FR-SB-5).
//! - [`session`]: the additive session schema, repair, capture and restore (FR-SB-3).
//!
//! Time is passed in as a [`std::time::Duration`] from any fixed origin. Nothing here reads a
//! clock, and no type exposes interior mutability.
#![forbid(unsafe_code)]

pub mod command;
pub mod config;
pub mod error;
pub mod ids;
pub mod nav;
pub mod session;
pub mod sidebar;
pub mod space;
pub mod status;
pub mod view;

pub use command::{Command, RowTarget};
pub use config::{Collapse, Detail, Mode, Presentation, Side, SidebarConfig};
pub use error::Error;
pub use ids::{PaneRef, SpaceId, TabRef};
pub use nav::Dir;
pub use session::{SidebarState, SpaceState, SpacesSession};
pub use sidebar::{Applied, Attention, Labels, Sidebar, ViewInput};
pub use space::{PaneTarget, Removal, Space, Tab, Workspaces};
pub use status::{
    Aggregate, Event, Mark, PaneStatus, ProgramState, StatusSnapshot, StatusTracker, WaitReason,
};
pub use view::{Hit, RowPart, RowView, SidebarView};
