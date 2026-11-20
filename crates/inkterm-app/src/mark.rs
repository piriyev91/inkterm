//! The command-result mark without `AppKit`, `winit` or `wgpu` (FR-MARK-1, -2, -6, -7; D197, D198,
//! D239, D240): which result a finished command shows, the timeline (a clip played once, 2.0 s,
//! 30 frames per second, a 0.3 s end fade, Reduce Motion's final pose) and the per-pane driver
//! (debounce, end-at-once, frame-rate policy). Time is `f64` seconds on the window's clock, so
//! every rule is testable with a fake clock. Drawing is in `win/mark.rs`.

/// What a qualifying OSC 133 `D` shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarkKind {
    /// Exit status 0: the OK hand.
    Ok,
    /// Any other status: the circle with an X.
    Fail,
}

/// FR-MARK-2: the mark for an exit status. Ctrl+C (130) and a job suspended by Ctrl+Z (146 on
/// macOS, 148 on Linux) show nothing.
pub(crate) fn classify(status: i32) -> Option<MarkKind> {
    match status {
        0 => Some(MarkKind::Ok),
        130 | 146 | 148 => None,
        _ => Some(MarkKind::Fail),
    }
}

/// Both shipped clips are 2.0 s long (FR-MARK-4); the mark plays once at that length (D239), s.
pub(crate) const TOTAL: f64 = 2.0;
/// The last part of the play (the clip ends on a pose) that fades out, s (D239).
pub(crate) const FADE: f64 = 0.3;
/// Reduce Motion: the final pose is shown this long, s, the last [`FADE`] of it fading (D240).
pub(crate) const REDUCED_TOTAL: f64 = 1.0;
/// At most one restart per this time per pane, s (D239).
pub(crate) const DEBOUNCE: f64 = 0.25;
/// Drawn frames per second of both clips (D241); never above the display rate.
pub(crate) const FPS: f64 = 30.0;
/// Frame spacing, s.
const STEP: f64 = 1.0 / FPS;
/// Content slots of the full play: slots `0..LAST_SLOTS` carry the clip, the slot at the end
/// only removes the box.
const LAST_SLOTS: u32 = (TOTAL / STEP + 0.5) as u32;
/// Slack for comparing times that went through `f64` sums.
const EPS: f64 = 1e-9;

/// Length of the run in seconds.
fn total(reduced: bool) -> f64 {
    if reduced { REDUCED_TOTAL } else { TOTAL }
}

/// When the fade starts, s after the start.
fn fade_start(reduced: bool) -> f64 {
    total(reduced) - FADE
}

/// Origin of the frame slots: frames are due every [`STEP`] from here (Reduce Motion: from the
/// start of the fade; before it the one static frame is the only one).
fn slot_base(reduced: bool) -> f64 {
    if reduced { fade_start(true) } else { 0.0 }
}

/// Frame slot of time `t` (s after the start): a frame is due when the slot of now is above the
/// slot of the last drawn frame.
fn slot(t: f64, reduced: bool) -> u32 {
    let d = t - slot_base(reduced);
    if d <= 0.0 {
        0
    } else {
        ((d + EPS) / STEP).floor() as u32
    }
}

/// FR-MARK-6 (D239, D240): the alpha factor `t` seconds after the start: 1 until the fade, then
/// 1 -> 0 by smoothstep over the last 0.3 s, 0 from the end.
pub(crate) fn alpha_at(t: f64, reduced: bool) -> f32 {
    let t = t.max(0.0);
    let fs = fade_start(reduced);
    if t >= total(reduced) {
        0.0
    } else if t <= fs {
        1.0
    } else {
        let p = ((t - fs) / FADE).clamp(0.0, 1.0);
        (1.0 - p * p * (3.0 - 2.0 * p)) as f32
    }
}

/// The conditions under which a mark may exist (FR-MARK-3, -6, -7); any false one ends a running
/// mark at once and keeps a new one from starting. Reduce Motion is not a gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "independent conditions")]
pub(crate) struct Gate {
    /// `effects.result_mark`.
    pub cfg: bool,
    /// Plain mode is on.
    pub plain: bool,
    /// The pane is drawn: shown tab, window visible (not minimised, occluded or hidden).
    pub visible: bool,
    /// Search is open in this pane (its pill takes the corner).
    pub search: bool,
    /// The band above the grid is at least 12 pt (FR-MARK-3).
    pub band_ok: bool,
}

impl Gate {
    pub(crate) fn allows(self) -> bool {
        self.cfg && !self.plain && self.visible && !self.search && self.band_ok
    }
}

/// What a qualifying `D` did to the pane's mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Started {
    /// Nothing shown, nothing changed.
    No,
    /// A new mark starts at once at its frame 0.
    Start,
    /// A restart within the debounce window: the latest is kept and starts when it ends.
    Pending,
}

/// What to draw at a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct State {
    pub kind: MarkKind,
    /// Seconds since the start of the play (the clip time; ignored under `reduced`).
    pub t: f64,
    /// Reduce Motion: draw the final pose.
    pub reduced: bool,
    /// The fade factor.
    pub alpha: f32,
    /// This is the last content slot of the play (or Reduce Motion's one pose): the clip shows
    /// its clamped final frame `op - 1` (FR-MARK-6), not the frame `t` maps to.
    pub last_slot: bool,
}

#[derive(Debug, Clone, Copy)]
struct Run {
    kind: MarkKind,
    start: f64,
    reduced: bool,
    /// When the last frame of this run was drawn.
    last: Option<f64>,
    /// Frames drawn in this run (tests, budgets).
    frames: u32,
}

/// The mark of one pane: at most one at a time.
#[derive(Debug, Default)]
pub(crate) struct MarkDriver {
    run: Option<Run>,
    /// The latest qualifying `D` that arrived inside the debounce window (kind, Reduce Motion).
    pending: Option<(MarkKind, bool)>,
}

impl MarkDriver {
    /// A qualifying-or-not `CommandFinished` reached the pane at `now`. `reduced`: Reduce Motion
    /// at this moment (it applies to the next mark only).
    pub(crate) fn finished(
        &mut self,
        now: f64,
        status: Option<i32>,
        ran: bool,
        gate: Gate,
        reduced: bool,
    ) -> Started {
        let Some(kind) = ran.then_some(status).flatten().and_then(classify) else {
            return Started::No;
        };
        if !gate.allows() {
            return Started::No;
        }
        if let Some(r) = &self.run
            && now - r.start < DEBOUNCE - EPS
        {
            self.pending = Some((kind, reduced));
            return Started::Pending;
        }
        self.run = Some(Run {
            kind,
            start: now,
            reduced,
            last: None,
            frames: 0,
        });
        self.pending = None;
        Started::Start
    }

    /// Starts the coalesced restart when its window ended. True when it started (a frame is due).
    pub(crate) fn tick(&mut self, now: f64) -> bool {
        let (Some(r), Some((kind, reduced))) = (&self.run, self.pending) else {
            return false;
        };
        if now < r.start + DEBOUNCE - EPS {
            return false;
        }
        self.pending = None;
        self.run = Some(Run {
            kind,
            start: now,
            reduced,
            last: None,
            frames: 0,
        });
        true
    }

    /// Applies the gate: a closed one ends a running mark at once. True when one ended (the
    /// caller draws a frame that removes the box).
    pub(crate) fn set_gate(&mut self, gate: Gate) -> bool {
        !gate.allows() && self.end_now()
    }

    /// Ends the mark at once, without a fade (close, hide, search, band too small, plain mode,
    /// switched off). True when one was running.
    pub(crate) fn end_now(&mut self) -> bool {
        self.pending = None;
        self.run.take().is_some()
    }

    /// A mark is running (its box may be on screen).
    pub(crate) fn active(&self) -> bool {
        self.run.is_some()
    }

    /// The next moment something is due: the next frame, or the end of the debounce window when
    /// a restart waits. `None` when idle (no timer, SPEC 9).
    pub(crate) fn deadline(&self) -> Option<f64> {
        let r = self.run.as_ref()?;
        let frame = match r.last {
            None => r.start,
            Some(last) => {
                let n = slot(last - r.start, r.reduced);
                (r.start + slot_base(r.reduced) + f64::from(n + 1) * STEP)
                    .min(r.start + total(r.reduced))
            }
        };
        Some(
            self.pending
                .map_or(frame, |_| frame.min(r.start + DEBOUNCE)),
        )
    }

    /// A frame is wanted at `now`: the first, one per 1/30 s, the last at the end.
    pub(crate) fn needs_frame(&self, now: f64) -> bool {
        let Some(r) = &self.run else {
            return false;
        };
        let t = now - r.start;
        let Some(last) = r.last else {
            return true;
        };
        t >= total(r.reduced) - EPS || slot(t, r.reduced) > slot(last - r.start, r.reduced)
    }

    /// The frame was drawn at `now`. The frame at the end of the play ends the mark; then the
    /// driver is idle.
    pub(crate) fn frame_drawn(&mut self, now: f64) {
        let Some(r) = &mut self.run else {
            return;
        };
        r.last = Some(now);
        r.frames += 1;
        if now - r.start >= total(r.reduced) - EPS {
            self.run = None;
            self.pending = None;
        }
    }

    /// What to draw at `now`. `None` when idle or past the end (the box is removed).
    pub(crate) fn state(&self, now: f64) -> Option<State> {
        let r = self.run.as_ref()?;
        let t = now - r.start;
        if t >= total(r.reduced) - EPS {
            return None;
        }
        Some(State {
            kind: r.kind,
            t: t.max(0.0),
            reduced: r.reduced,
            alpha: alpha_at(t, r.reduced),
            last_slot: r.reduced || slot(t.max(0.0), false) + 1 >= LAST_SLOTS,
        })
    }

    /// Frames drawn for the current mark (budget checks).
    #[cfg(test)]
    fn frames(&self) -> u32 {
        self.run.as_ref().map_or(0, |r| r.frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GATE: Gate = Gate {
        cfg: true,
        plain: false,
        visible: true,
        search: false,
        band_ok: true,
    };

    /// T-MARK `mark_classify`.
    #[test]
    fn mark_classify() {
        assert_eq!(classify(0), Some(MarkKind::Ok));
        for s in [130, 146, 148] {
            assert_eq!(classify(s), None, "{s}");
        }
        for s in [
            1, 2, 126, 127, 131, 137, 139, 141, 143, 145, 147, 255, -1, 256,
        ] {
            assert_eq!(classify(s), Some(MarkKind::Fail), "{s}");
        }
    }

    /// Runs a driver on a fake clock at `hz` display frames per second from `t0` to `t1`;
    /// returns the draw times.
    fn run_clock(d: &mut MarkDriver, t0: f64, t1: f64, hz: f64) -> Vec<f64> {
        let mut out = Vec::new();
        let mut now = t0;
        while now <= t1 {
            d.tick(now);
            if d.needs_frame(now) {
                d.frame_drawn(now);
                out.push(now);
            }
            now += 1.0 / hz;
        }
        out
    }

    fn started(now: f64, status: i32, reduced: bool) -> MarkDriver {
        let mut d = MarkDriver::default();
        assert_eq!(
            d.finished(now, Some(status), true, GATE, reduced),
            Started::Start
        );
        d
    }

    fn kind_at(d: &MarkDriver, t: f64) -> Option<MarkKind> {
        d.state(t).map(|s| s.kind)
    }

    /// T-MARK `mark_debounce`.
    #[test]
    fn mark_debounce() {
        // 0.1 s apart: one restart, the latest clip shown when the 0.25 s window ends.
        let mut d = started(0.0, 0, false);
        assert_eq!(
            d.finished(0.1, Some(1), true, GATE, false),
            Started::Pending
        );
        assert_eq!(
            d.finished(0.2, Some(2), true, GATE, false),
            Started::Pending
        );
        assert_eq!(
            kind_at(&d, 0.2),
            Some(MarkKind::Ok),
            "the running clip stays"
        );
        assert!(!d.tick(0.24));
        assert_eq!(d.deadline(), Some(0.0), "first frame still due");
        assert!(d.tick(0.25));
        assert_eq!(kind_at(&d, 0.25), Some(MarkKind::Fail));
        assert_eq!(d.state(0.25).map(|s| s.t), Some(0.0), "at its frame 0");
        assert!(!d.tick(0.6), "one restart only");
        // 0.4 s apart: two clips, no pending.
        let mut d = started(0.0, 0, false);
        assert_eq!(d.finished(0.4, Some(1), true, GATE, false), Started::Start);
        assert_eq!(d.run.map(|r| r.start), Some(0.4));
        assert_eq!(d.frames(), 0);
        // A 130 (or an empty Enter, a missing status) in between leaves the running mark.
        let mut d = started(0.0, 0, false);
        assert_eq!(d.finished(0.1, Some(130), true, GATE, false), Started::No);
        assert_eq!(d.finished(0.1, Some(1), false, GATE, false), Started::No);
        assert_eq!(d.finished(0.1, None, true, GATE, false), Started::No);
        assert!(d.pending.is_none());
        assert_eq!(kind_at(&d, 0.1), Some(MarkKind::Ok));
        assert!(!d.tick(1.0));
    }

    /// T-MARK `mark_lifecycle`: plays 2.0 s at 30 drawn frames per second, the last 0.3 s fade,
    /// every end-at-once event, Reduce Motion.
    #[test]
    fn mark_lifecycle() {
        // Alpha: 1 until 1.7 s, smoothstep to 0 at 2.0 s.
        let d = started(10.0, 0, false);
        let at = |t: f64| d.state(10.0 + t).map(|s| s.alpha);
        assert_eq!(at(0.0), Some(1.0));
        assert_eq!(at(1.7), Some(1.0));
        let mid = at(1.85).unwrap();
        assert!((mid - 0.5).abs() < 1e-5, "{mid}");
        assert!(at(1.99).unwrap() < 0.01);
        assert!(at(2.0).is_none());
        assert_eq!(d.deadline(), Some(10.0));

        // Frame counts at several display rates.
        for hz in [30.0, 60.0, 120.0, 144.0, 1000.0] {
            let mut d = started(0.0, 1, false);
            let frames = run_clock(&mut d, 0.0, 2.2, hz);
            assert!(frames.len() <= 61, "{hz}: {}", frames.len());
            assert!(frames.len() >= 55, "{hz}: {}", frames.len());
            assert!(!d.active() && d.deadline().is_none() && !d.needs_frame(5.0));
            assert!(frames[0].abs() < 1e-12);
            // No two frames closer than 1/30 s (minus one display tick of slack).
            assert!(
                frames
                    .windows(2)
                    .all(|w| w[1] - w[0] >= STEP - 1.0 / hz - 1e-6 || w[1] >= 2.0),
                "{hz}"
            );
            // The last frame is at or after the end and removes the box.
            assert!(frames.last().is_some_and(|&t| t >= TOTAL - 1e-6));
        }
        // An exact 30 Hz clock draws frames 0..=60.
        let mut d = started(0.0, 0, false);
        assert_eq!(run_clock(&mut d, 0.0, 2.1, 30.0).len(), 61);

        // Reduce Motion: one static frame, full 0.7 s, then 0.3 s fade, at most 10 frames.
        let mut d = started(0.0, 0, true);
        let s = d.state(0.0).unwrap();
        assert!(s.reduced && (s.alpha - 1.0).abs() < 1e-6);
        assert!((d.state(0.69).unwrap().alpha - 1.0).abs() < 1e-6);
        let a = d.state(0.85).unwrap().alpha;
        assert!((a - 0.5).abs() < 1e-5, "{a}");
        assert!(d.state(1.0).is_none());
        let frames = run_clock(&mut d, 0.0, 1.2, 120.0);
        assert!(frames.len() <= 10 && frames.len() >= 8, "{}", frames.len());
        assert!(frames[0].abs() < 1e-12);
        assert!(
            !frames[1..].iter().any(|&t| t < 0.7 - 1e-6),
            "no frame in the full part"
        );
        assert!(frames.last().is_some_and(|&t| t >= 1.0 - 1e-6));
        assert!(!d.active());

        // End at once: no state, no deadline, no frame wanted, a pending restart dropped.
        let mut d = started(0.0, 0, false);
        run_clock(&mut d, 0.0, 0.1, 120.0);
        d.finished(0.1, Some(1), true, GATE, false);
        assert!(d.end_now());
        assert!(d.state(0.1).is_none() && d.deadline().is_none() && !d.needs_frame(0.2));
        assert!(!d.tick(1.0) && !d.end_now());

        // Gate rows: hide, search, band too small, plain mode, switch off.
        for g in [
            Gate {
                visible: false,
                ..GATE
            },
            Gate {
                search: true,
                ..GATE
            },
            Gate {
                band_ok: false,
                ..GATE
            },
            Gate {
                plain: true,
                ..GATE
            },
            Gate { cfg: false, ..GATE },
        ] {
            let mut d = started(0.0, 0, false);
            assert!(!d.set_gate(GATE), "open gate keeps it");
            assert!(d.set_gate(g), "{g:?} ends it");
            assert!(!d.active());
            assert_eq!(d.finished(1.0, Some(0), true, g, false), Started::No);
            assert!(!d.active());
        }

        // Idle: no deadline, no frame, no state.
        let d = MarkDriver::default();
        assert!(d.deadline().is_none() && !d.needs_frame(1.0) && d.state(1.0).is_none());
    }

    /// FR-MARK-6: the last content slot (t = 59/30) is the final pose; earlier ones are not;
    /// Reduce Motion is always the final pose.
    #[test]
    fn last_slot_is_the_final_pose() {
        let d = started(0.0, 0, false);
        assert!(!d.state(0.0).unwrap().last_slot);
        assert!(!d.state(58.0 / 30.0).unwrap().last_slot);
        assert!(d.state(59.0 / 30.0).unwrap().last_slot);
        assert!(d.state(1.99).unwrap().last_slot);
        assert!(d.state(TOTAL).is_none(), "the end frame has no figure");
        let d = started(0.0, 0, true);
        assert!(d.state(0.0).unwrap().last_slot);
    }

    /// The deadline walks the 30 fps slots and idles after the end.
    #[test]
    fn deadline_follows_the_frame_slots() {
        let mut d = started(0.0, 0, false);
        assert_eq!(d.deadline(), Some(0.0));
        d.frame_drawn(0.0);
        let next = d.deadline().unwrap();
        assert!((next - STEP).abs() < 1e-9);
        // A pending restart pulls the deadline to the end of its window.
        d.finished(0.05, Some(1), true, GATE, false);
        assert!(d.deadline().unwrap() <= STEP + 1e-9);
        // The last frame ends it.
        let mut d = started(0.0, 0, false);
        d.frame_drawn(0.0);
        d.frame_drawn(2.0);
        assert!(d.deadline().is_none() && !d.active());
    }

    /// A reload that changes Reduce Motion applies to the next mark, not the running one.
    #[test]
    fn reduce_motion_applies_to_the_next_mark() {
        let d = started(0.0, 0, false);
        assert!(!d.state(0.0).unwrap().reduced);
        let d = started(0.0, 0, true);
        assert!(d.state(0.0).unwrap().reduced);
    }
}
