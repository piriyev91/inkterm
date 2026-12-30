//! Per-pane state: the terminal, its snapshot, selection / search / mouse / blink state, links
//! and the carried-lamp hold. A [`crate::win::Win`] owns one per layout pane id.

use crate::carry::Carry;
use crate::keys::WheelAccumulator;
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
    reason = "independent pointer states (selection drag, icon)"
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
    /// Cursor blink phase (SPEC 3.8; docs/STACK.md "Cursor blink").
    pub(crate) blink: CursorBlink,
    /// Cursor position of the last snapshot (a move counts as activity for the blink).
    pub(crate) blink_pos: (Option<usize>, usize),
    /// Cursor shape and position, whatever the blink phase (the type-guide dots stay lit
    /// while the I-beam blinks); the renderer gets it only in visible phases.
    pub(crate) drawn_cursor: Option<GridCursor>,
    pub(crate) term: Terminal,
    /// The server side of a remote pane (session mode, WP-SS5b); `None` for an in-app pane.
    pub(crate) remote: Option<inkterm_mux::remote::RemotePane>,
    /// The server reported something unseen for this pane; `Pane.Seen` is owed once the sidebar
    /// shows it seen (D-SS-11).
    pub(crate) seen_owed: bool,
    pub(crate) snap: Snapshot,
    /// The render images of the last snapshot, reused between frames (`convert::images_into`).
    pub(crate) images: Vec<inkterm_render::images::RenderImage>,
    /// FR-PTY-4 hold message, shown until a key press.
    pub(crate) hold: Option<String>,
    pub(crate) mouse: Mouse,
    /// DECSCNM state of the rows last converted.
    pub(crate) reverse_video: bool,
    /// Selection spans of the rows last converted. The inversion lives in the cells, so a
    /// changed selection converts its old and new rows again.
    pub(crate) selection_rows: Vec<(u32, u32, u32)>,
    /// Every row must be converted again on the next snapshot (colour policy changed).
    pub(crate) reconvert: bool,
    /// Lamp carry (SPEC 3.3 Carry, 3.3.1).
    pub(crate) carry: Carry,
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
    /// The engine hook of the clear-screen letter fall is on for this pane (the effect is
    /// wanted and the pane is drawn, FR-FX-9; `win/fall.rs`).
    pub(crate) fall_on: bool,
    /// Fallback title (D-FIX-13) `<process> — <cwd basename>`, set by `Win::refresh_title`;
    /// the tab label reads it.
    pub(crate) auto_title: String,
    /// An OSC 133 mark reached this pane: the shell reports its commands (no title poll).
    pub(crate) shell_marks_seen: bool,
    /// Display offset at the last scrollbar tick, and when it last changed (B-013).
    pub(crate) scroll_offset: usize,
    pub(crate) scrolled_at: Option<Instant>,
    /// Opacity of the overlay scrollbar at the last tick (B-013).
    pub(crate) track_alpha: f32,
    /// The foreground process name a background tab label shows, looked up at most once a second
    /// (`win/tabbar.rs` `cached_process`).
    pub(crate) label_cache: std::cell::RefCell<Option<(Instant, Option<String>)>>,
    /// The command-result mark of this pane (FR-MARK-6; `win/mark.rs` feeds it).
    pub(crate) mark: crate::mark::MarkDriver,
    /// The AI status actor of this pane (OSC 7501; `win/actor.rs` feeds it).
    pub(crate) actor: crate::actor::Driver,
    /// What the lamp last targeted in this pane (cell as an absolute line, offset, alt flag,
    /// erase serial): the next cursor move is classified against it (SPEC 3.3, D245).
    pub(crate) lamp_track: Option<inkterm_render::skin::CursorStamp>,
    /// The pane became visible or focused: the next lamp update places the lamp at the cursor
    /// at once and resets `lamp_track` without classifying (set by `settle_focus`,
    /// `select_tab` and `apply_relayout`, consumed by `update_lamp`).
    pub(crate) lamp_reset: bool,
    /// The pane's name override (herdr `rename_pane`, FR-SB-2). Restored from the session and
    /// saved back by `Win::session_state`.
    pub(crate) name: Option<String>,
    /// The profile this pane was created with, `None` for the application's (SS-5). Saved with
    /// the pane, so a tab that moves to another window keeps it.
    pub(crate) profile: Option<String>,
    /// The host this pane belongs to (`docs/specs/hosts.md`), connected or not.
    pub(crate) host: Option<crate::hosts::HostPane>,
    /// Its connection until the host is reached (`win/host_auto.rs`).
    pub(crate) host_run: Option<Box<crate::hosts::run::Run>>,
    /// When the pane's shell started: the early label read counts from it (TS-5).
    pub(crate) started: Instant,
    /// The pane's first output; `None` until the reader wakes with it (TS-5).
    pub(crate) first_output: Option<Instant>,
    /// The early label read (TS-5) happened: the pane follows the one-second poll again.
    pub(crate) title_read: bool,
    /// Start of the running command, on the app-wide clock origin (D-SB-k, D-SB-l). Written by
    /// `Win::sidebar_status` (P5); no reader yet, the command-running consumers (D270) will read it.
    #[allow(
        dead_code,
        reason = "written by the sidebar status glue (P5); no reader until D270"
    )]
    pub(crate) running_since: Option<std::time::Duration>,
}

/// What the lamp reads from `snap` for a cursor at viewport row `row` (SPEC 3.3, D245).
pub(crate) fn lamp_stamp(snap: &Snapshot, row: u32) -> inkterm_render::skin::CursorStamp {
    inkterm_render::skin::CursorStamp::new(
        row,
        snap.display_offset,
        snap.modes.alt_screen,
        snap.erase_serial,
    )
}

/// What one lamp update does (D245, SPEC 3.3 "Slide or crossfade").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LampPlan {
    /// Nothing: no visible cursor in view.
    Idle,
    /// A reset is pending but the snapshot is stale: try again next frame.
    Wait,
    /// Place the lamp at the cursor at once and store the stamp.
    Place,
    /// Reset consumed without touching the lamp (hidden cursor: D139; cursor scrolled out of
    /// view: `None`): store this stamp, so a later reveal is classified normally.
    Remember(Option<inkterm_render::skin::CursorStamp>),
    /// Move the lamp with this transition and store the stamp.
    Move(inkterm_render::skin::Transition),
}

/// Decides the lamp update of one frame. `stamp` is `None` when the cursor row is out of view.
pub(crate) fn lamp_plan(
    track: Option<inkterm_render::skin::CursorStamp>,
    reset: bool,
    snapshot_due: bool,
    visible: bool,
    stamp: Option<inkterm_render::skin::CursorStamp>,
) -> LampPlan {
    use inkterm_render::skin::{Transition, cursor_transition};
    if reset {
        return match (snapshot_due, stamp) {
            (true, _) => LampPlan::Wait,
            (false, None) => LampPlan::Remember(None),
            (false, Some(s)) if !visible => LampPlan::Remember(Some(s)),
            (false, Some(_)) => LampPlan::Place,
        };
    }
    match stamp {
        // No stored cell (first target, or cleared while out of view): a fresh placement.
        Some(_) if visible && track.is_none() => LampPlan::Place,
        Some(s) if visible => {
            LampPlan::Move(track.map_or(Transition::Sweep, |p| cursor_transition(&p, &s)))
        }
        _ => LampPlan::Idle,
    }
}

impl Pane {
    /// The host of a pane that is a connection (FR-HOST-6): its tab and window are named by it.
    pub(crate) fn host_name(&self) -> Option<&str> {
        self.host.as_ref().and(self.name.as_deref())
    }

    /// The eased carry return steered the lamp to the cursor: store its stamp (`None`: the
    /// cursor is out of view, the stored one stays) and drop any pending reset (D245).
    pub(crate) fn lamp_returned(&mut self, stamp: Option<inkterm_render::skin::CursorStamp>) {
        if stamp.is_some() {
            self.lamp_track = stamp;
        }
        self.lamp_reset = false;
    }

    /// Replaces the link policy (live `[links]` reload). The links on screen are detected again
    /// on the next hover or click.
    pub(crate) fn set_link_policy(&mut self, policy: inkterm_term::LinkPolicy) {
        self.link_policy = policy;
        self.links = None;
        self.hover_link = None;
    }

    /// A pane around a freshly spawned terminal.
    pub(crate) fn new(
        term: Terminal,
        blink: CursorBlink,
        link_policy: inkterm_term::LinkPolicy,
    ) -> Self {
        Self {
            term,
            remote: None,
            seen_owed: false,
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
            hold: None,
            notice: None,
            link_tip: None,
            reverse_video: false,
            selection_rows: Vec::new(),
            reconvert: false,
            title: None,
            fresh_layout: true,
            hidden: false,
            fall_on: false,
            auto_title: crate::win::DEFAULT_TITLE.to_owned(),
            shell_marks_seen: false,
            scroll_offset: 0,
            scrolled_at: None,
            track_alpha: 0.0,
            label_cache: std::cell::RefCell::new(None),
            mark: crate::mark::MarkDriver::default(),
            actor: crate::actor::Driver::default(),
            lamp_track: None,
            lamp_reset: false,
            name: None,
            profile: None,
            host: None,
            host_run: None,
            started: Instant::now(),
            first_output: None,
            title_read: false,
            running_since: None,
        }
    }
}

#[cfg(test)]
mod lamp_tests {
    use super::{LampPlan, lamp_plan};
    use inkterm_render::skin::{CursorStamp, Transition};

    /// T-LAMP: a carry return clears a pending reset, so the next update moves (a slide,
    /// never an instant placement), also when the cursor was out of view at the return.
    #[test]
    fn carry_return_clears_a_pending_reset_and_the_next_update_slides() {
        use super::Pane;
        use inkterm_render::model::blink::{BlinkConfig, CursorBlink};
        use inkterm_term::{TermSize, Terminal, TerminalConfig};
        let new_pane = || {
            Pane::new(
                Terminal::headless(TermSize::new(5, 20), TerminalConfig::default()),
                CursorBlink::new(BlinkConfig::default(), std::time::Instant::now()),
                inkterm_term::LinkPolicy::default(),
            )
        };
        let mut p = new_pane();
        p.lamp_track = Some(st(2));
        p.lamp_reset = true;
        p.lamp_returned(Some(st(9)));
        assert!(!p.lamp_reset);
        assert_eq!(p.lamp_track, Some(st(9)));
        assert_eq!(
            lamp_plan(p.lamp_track, p.lamp_reset, false, true, Some(st(10))),
            LampPlan::Move(Transition::Sweep)
        );
        // Released while the cursor is out of view: the reset goes, the stamp stays.
        let mut p = new_pane();
        p.lamp_track = Some(st(2));
        p.lamp_reset = true;
        p.lamp_returned(None);
        assert!(!p.lamp_reset);
        assert_eq!(p.lamp_track, Some(st(2)));
    }

    fn st(row: u32) -> CursorStamp {
        CursorStamp::new(row, 0, false, 0)
    }

    /// T-LAMP: a pane focused or laid out again with a hidden cursor consumes its reset
    /// without moving the lamp; the later reveal is classified normally (a slide), never a
    /// teleport.
    #[test]
    fn reset_with_a_hidden_cursor_is_remembered_and_the_reveal_slides() {
        let hidden = lamp_plan(Some(st(2)), true, false, false, Some(st(20)));
        assert_eq!(hidden, LampPlan::Remember(Some(st(20))));
        // Stale snapshot: wait, whatever the cursor.
        assert_eq!(lamp_plan(None, true, true, false, None), LampPlan::Wait);
        // Later the cursor is shown on the next line: a plain slide from the remembered one.
        assert_eq!(
            lamp_plan(Some(st(20)), false, false, true, Some(st(21))),
            LampPlan::Move(Transition::Sweep)
        );
        // Out of view: the stored state is dropped; the next visible cell moves freely.
        assert_eq!(
            lamp_plan(Some(st(2)), true, false, true, None),
            LampPlan::Remember(None)
        );
        // ... and the next visible cell is a fresh placement, not a slide from the old spot.
        assert_eq!(
            lamp_plan(None, false, false, true, Some(st(5))),
            LampPlan::Place
        );
        // Without a reset, hidden or out-of-view frames change nothing; the stamp stays and
        // the reveal is classified against it: a hidden ED 2 crossfades.
        let erased = CursorStamp::new(0, 0, false, 1);
        assert_eq!(
            lamp_plan(Some(st(20)), false, false, false, Some(erased)),
            LampPlan::Idle
        );
        assert_eq!(
            lamp_plan(Some(st(20)), false, false, true, Some(erased)),
            LampPlan::Move(Transition::Crossfade)
        );
        // Scrolled out of view and back (offset changed): a slide.
        assert_eq!(
            lamp_plan(Some(st(20)), false, false, true, None),
            LampPlan::Idle
        );
        assert_eq!(
            lamp_plan(
                Some(st(20)),
                false,
                false,
                true,
                Some(CursorStamp::new(2, 5, false, 0))
            ),
            LampPlan::Move(Transition::Sweep)
        );
        // A visible cursor is placed at once; hidden or absent without a reset: nothing.
        assert_eq!(
            lamp_plan(Some(st(2)), true, false, true, Some(st(9))),
            LampPlan::Place
        );
        assert_eq!(
            lamp_plan(Some(st(2)), false, false, false, Some(st(9))),
            LampPlan::Idle
        );
        assert_eq!(
            lamp_plan(Some(st(2)), false, false, true, None),
            LampPlan::Idle
        );
    }
}
