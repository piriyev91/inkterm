//! Command-result mark glue of the window (FR-MARK-1, -3, -6, -7): feeds each pane's
//! [`crate::mark::MarkDriver`] from the qualifying OSC 133 `D` and applies the gates (switch,
//! plain mode, tab shown, window drawn, search open) that end a mark at once. The logic is in
//! `crate::mark`; drawing is not here (`WP1c`).

use super::Win;
use crate::layout::tree::PaneId;
use crate::mark::{Gate, MarkKind, Started};
use std::time::Instant;

impl Win {
    /// The mark's clock: seconds since the window's clock origin (the fall's clock).
    fn mark_time(&self, now: Instant) -> f64 {
        self.fall_time(now)
    }

    /// The gate of pane `id`: `shown` is true when the pane is drawn (shown tab, not hidden by
    /// zoom) and `search` when its search overlay is open.
    fn mark_gate(&self, shown: bool, search: bool) -> Gate {
        Gate {
            cfg: self.opts_layout.effects.result_mark,
            plain: self.look.plain,
            visible: shown && (self.render_occluded || !(self.occluded || self.no_drawable)),
            search,
            // WP1c: the band rule (FR-MARK-3, below 12 pt) needs the layout geometry.
            band_ok: true,
        }
    }

    /// A `CommandFinished` of pane `id` (loaded): a qualifying `D` starts, swaps or leaves the
    /// mark of that pane (FR-MARK-1, -6). The handler of the event is the hook point of
    /// FR-MARK-8.
    pub(crate) fn mark_finished(
        &mut self,
        id: PaneId,
        status: Option<i32>,
        ran: bool,
        in_active_tab: bool,
    ) {
        let gate = self.mark_gate(
            in_active_tab && !self.pane.hidden && self.visible_panes().contains(&id),
            self.pane.search.is_some(),
        );
        let now = self.mark_time(Instant::now());
        let reduced = self.motion.reduce_motion();
        let what = self.pane.mark.finished(now, status, ran, gate, reduced);
        if what != Started::No {
            tracing::debug!(?what, pane = id.0, ?status, "result mark");
            // WP1c: render. A frame must draw `mark_state` (start, pop frames, kind swap).
            self.force_frame = true;
            self.window.request_redraw();
        }
    }

    /// Re-evaluates the gate of every pane: a closed one ends its mark at once (switch off by
    /// live reload, plain mode, tab no longer shown, window hidden or occluded, search opened).
    /// Cheap when no mark runs.
    pub(crate) fn mark_sync(&mut self) {
        if !self.all_panes().any(|p| p.mark.active()) {
            return;
        }
        let shown = self.visible_panes();
        let mut ended = false;
        for id in self.model.all_panes() {
            let in_shown = shown.contains(&id);
            let Some(p) = self.pane_ref(id) else { continue };
            let gate = self.mark_gate(in_shown && !p.hidden, p.search.is_some());
            if let Some(p) = self.pane_mut(id) {
                ended |= p.mark.set_gate(gate);
            }
        }
        if ended {
            // WP1c: render. The frame that removes the box.
            self.force_frame = true;
        }
    }

    /// What the frame code draws for pane `id` now: kind, scale about the box centre and alpha
    /// factor (`None`: no mark). the seam of `WP1c`; nothing calls it yet.
    #[allow(dead_code, reason = "WP1c: the frame code draws it")]
    pub(crate) fn mark_state(&self, id: PaneId, now: Instant) -> Option<(MarkKind, f32, f32)> {
        self.pane_ref(id)?.mark.state(self.mark_time(now))
    }
}
