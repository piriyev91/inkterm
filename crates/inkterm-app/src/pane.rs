//! Per-pane state: the terminal, its snapshot, selection / search / mouse / blink state, links
//! and the carried-lamp hold. A [`crate::win::Win`] owns one per layout pane id.

use crate::carry::Carry;
use crate::keys::{self, WheelAccumulator};
use crate::search::SearchUi;
use crate::select::Clicks;
use inkterm_input::MouseButton;
use inkterm_render::grid::GridCursor;
use inkterm_render::model::blink::CursorBlink;
use inkterm_term::{Snapshot, Terminal, ViewportPoint};
use std::time::Instant;
use winit::dpi::PhysicalPosition;
use winit::window::CursorIcon;

#[allow(
    clippy::struct_excessive_bools,
    reason = "independent pointer states (selection drag, hidden, icon)"
)]
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Mouse {
    pub(crate) pos: PhysicalPosition<f64>,
    pub(crate) cell: (u32, u32),
    pub(crate) held: Option<MouseButton>,
    pub(crate) wheel: WheelAccumulator,
    /// Click counter for word / line selection.
    pub(crate) clicks: Clicks,
    /// A left-button selection drag is in progress.
    pub(crate) selecting: bool,
    /// Next auto-scroll step while dragging past the grid edge.
    pub(crate) autoscroll_at: Option<Instant>,
    /// Press point of an undecided Option gesture (rectangular selection start).
    pub(crate) rect_start: Option<(ViewportPoint, inkterm_term::Side)>,
    /// Pointer hidden while typing (KEY-5).
    pub(crate) hidden: bool,
    /// Pointer shape last set (I-beam, arrow in a mouse mode, open / closed hand for carry).
    pub(crate) icon: Option<CursorIcon>,
}

/// Everything that belongs to one terminal pane.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent redraw flags (snapshot due, reverse video, reconvert)"
)]
pub(crate) struct Pane {
    /// The pane may have changed (wakeup, input, resize): take a snapshot on the next redraw.
    pub(crate) snapshot_due: bool,
    /// Since when DECTCEM has hidden the cursor.
    pub(crate) cursor_hidden_since: Option<Instant>,
    /// Cursor blink phase (SPEC 3.8; docs/STACK.md "Cursor blink").
    pub(crate) blink: CursorBlink,
    /// Cursor position of the last snapshot (a move counts as activity for the blink).
    pub(crate) blink_pos: (Option<usize>, usize),
    /// Cursor shape and position, whatever the blink phase (the type-guide dots stay lit
    /// while the I-beam blinks); the renderer gets it only in visible phases.
    pub(crate) drawn_cursor: Option<GridCursor>,
    pub(crate) term: Terminal,
    pub(crate) snap: Snapshot,
    /// The render images of the last snapshot, reused between frames (`convert::images_into`).
    pub(crate) images: Vec<inkterm_render::images::RenderImage>,
    /// FR-PTY-4 hold message, shown until a key press.
    pub(crate) hold: Option<String>,
    pub(crate) mouse: Mouse,
    /// DECSCNM state of the rows last converted.
    pub(crate) reverse_video: bool,
    /// Every row must be converted again on the next snapshot (colour policy changed).
    pub(crate) reconvert: bool,
    /// Lamp carry (SPEC 3.3 Carry, 3.3.1).
    pub(crate) carry: Carry,
    /// Keys whose press Inkterm consumed (their releases are swallowed).
    pub(crate) consumed: keys::Consumed,
    /// The open search overlay (FR-SEA-1); drawn as the pill of `win/banner.rs`.
    pub(crate) search: Option<SearchUi>,
    /// Link policy (SEC-4) with this machine's host name for `file://` links.
    pub(crate) link_policy: inkterm_term::LinkPolicy,
    /// Links of the current snapshot (computed on Cmd-hover) and the hovered one.
    pub(crate) links: Option<Vec<inkterm_term::DetectedLink>>,
    pub(crate) hover_link: Option<usize>,
    /// Short message (refused paste, config banner), when it ends and its severity; drawn
    /// by `win/banner.rs`.
    pub(crate) notice: Option<(String, Instant, inkterm_render::chrome::BannerKind)>,
    /// Target of the Cmd-hovered link, drawn as a tip next to the banner.
    pub(crate) link_tip: Option<String>,
    /// Title from OSC 0/2 (`None` = the process name).
    pub(crate) title: Option<String>,
    /// The pane has not been given its geometry yet (set by the first layout).
    pub(crate) fresh_layout: bool,
    /// Not drawn (another tab, or hidden by zoom): its rows are converted again when shown.
    pub(crate) hidden: bool,
    /// Name of the child process (tab label fallback), looked up once.
    pub(crate) proc_name: std::cell::OnceCell<String>,
}

impl Pane {
    /// A pane around a freshly spawned terminal.
    pub(crate) fn new(
        term: Terminal,
        blink: CursorBlink,
        link_policy: inkterm_term::LinkPolicy,
    ) -> Self {
        Self {
            term,
            snap: Snapshot::default(),
            images: Vec::new(),
            snapshot_due: true,
            search: None,
            mouse: Mouse::default(),
            blink,
            blink_pos: (None, 0),
            drawn_cursor: None,
            links: None,
            hover_link: None,
            link_policy,
            carry: Carry::default(),
            consumed: keys::Consumed::default(),
            hold: None,
            notice: None,
            link_tip: None,
            cursor_hidden_since: None,
            reverse_video: false,
            reconvert: false,
            title: None,
            fresh_layout: true,
            hidden: false,
            proc_name: std::cell::OnceCell::new(),
        }
    }
}
