//! The command-result mark without `AppKit`, `winit` or `wgpu` (FR-MARK-1, -2, -6, -7; D197, D198,
//! D203, D204): which result a finished command shows, the keyframed timeline, and the per-pane
//! driver (debounce, end-at-once, frame-rate policy). Time is `f64` seconds on the window's
//! clock, so every rule is testable with a fake clock. Drawing is not here (`WP1c`).

#![allow(dead_code, reason = "WP1c: the frame code calls the frame-side API")]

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

/// The whole timeline, s (artboard keyframes 0 / 10 / 16 / 67 / 100 %).
pub(crate) const TOTAL: f64 = 1.78;
/// End of the pop (10 %), s.
pub(crate) const POP_END: f64 = TOTAL * 0.10;
/// End of the settle (16 %), s.
pub(crate) const SETTLE_END: f64 = TOTAL * 0.16;
/// End of the hold (67 %), s: the one deadline of a mark.
pub(crate) const HOLD_END: f64 = TOTAL * 0.67;
/// A qualifying `D` this soon after the start only swaps the kind, s.
pub(crate) const DEBOUNCE: f64 = 0.25;
/// Scale at the pop peak.
const PEAK: f64 = 1.062;
/// Scale at the start of the pop.
const FROM: f64 = 0.6;
/// Frame spacing of pop and settle (at most 60 fps), s.
const POP_STEP: f64 = 1.0 / 60.0;
/// Frame spacing of the fade (at most 30 fps), s.
const FADE_STEP: f64 = 1.0 / 30.0;
/// Scale distance from 1.0 below which the settle counts as landed.
const LANDED: f64 = 0.002;
/// Slack for comparing times that went through `f64` sums.
const EPS: f64 = 1e-9;

/// CSS `cubic-bezier(0.2, 0.8, 0.2, 1)` evaluated at time fraction `x`: the curve's x is solved
/// for its parameter (Newton from `x`, bisection when Newton does not settle), then y is read.
fn ease(x: f64) -> f64 {
    const X1: f64 = 0.2;
    const Y1: f64 = 0.8;
    const X2: f64 = 0.2;
    const Y2: f64 = 1.0;
    let at = |a: f64, b: f64, s: f64| {
        let u = 1.0 - s;
        3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
    };
    let slope = |a: f64, b: f64, s: f64| {
        let u = 1.0 - s;
        3.0 * u * u * a + 6.0 * u * s * (b - a) + 3.0 * s * s * (1.0 - b)
    };
    let x = x.clamp(0.0, 1.0);
    let mut s = x;
    let mut solved = false;
    for _ in 0..8 {
        let err = at(X1, X2, s) - x;
        if err.abs() < 1e-12 {
            solved = true;
            break;
        }
        let d = slope(X1, X2, s);
        if d.abs() < 1e-6 {
            break;
        }
        s = (s - err / d).clamp(0.0, 1.0);
    }
    if !solved && (at(X1, X2, s) - x).abs() >= 1e-9 {
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        for _ in 0..60 {
            s = f64::midpoint(lo, hi);
            if at(X1, X2, s) < x {
                lo = s;
            } else {
                hi = s;
            }
        }
    }
    at(Y1, Y2, s)
}

/// FR-MARK-6: `(scale, alpha factor)` at `t` seconds after the start. `reduced` (Reduce Motion,
/// D204): no pop and no settle, scale 1 and alpha 1 from the first frame, the same fade.
pub(crate) fn timeline(t: f64, reduced: bool) -> (f32, f32) {
    let t = t.max(0.0);
    let (scale, alpha) = if t >= TOTAL {
        (1.0, 0.0)
    } else if t >= HOLD_END {
        (1.0, 1.0 - ease((t - HOLD_END) / (TOTAL - HOLD_END)))
    } else if reduced || t >= SETTLE_END {
        (1.0, 1.0)
    } else if t >= POP_END {
        let p = ease((t - POP_END) / (SETTLE_END - POP_END));
        (PEAK + (1.0 - PEAK) * p, 1.0)
    } else {
        let p = ease(t / POP_END);
        (FROM + (PEAK - FROM) * p, p)
    };
    (scale as f32, alpha as f32)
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
    /// A new mark starts its timeline at `t = 0`.
    Pop,
    /// Within the debounce: only the kind was swapped, the timeline continues.
    Swap,
}

#[derive(Debug, Clone, Copy)]
struct Run {
    kind: MarkKind,
    start: f64,
    reduced: bool,
    /// When the last frame of this run was drawn.
    last: Option<f64>,
    /// The kind changed since the last frame: the region must be drawn again.
    swap_pending: bool,
    /// Frames drawn in this run (tests, budgets).
    frames: u32,
}

/// The mark of one pane: at most one at a time.
#[derive(Debug, Default)]
pub(crate) struct MarkDriver {
    run: Option<Run>,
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
        if let Some(r) = &mut self.run
            && now - r.start < DEBOUNCE
        {
            if r.kind == kind {
                return Started::No;
            }
            r.kind = kind;
            r.swap_pending = true;
            return Started::Swap;
        }
        self.run = Some(Run {
            kind,
            start: now,
            reduced,
            last: None,
            swap_pending: false,
            frames: 0,
        });
        Started::Pop
    }

    /// Applies the gate: a closed one ends a running mark at once. True when one ended (the
    /// caller draws a frame that removes the box).
    pub(crate) fn set_gate(&mut self, gate: Gate) -> bool {
        !gate.allows() && self.end_now()
    }

    /// Ends the mark at once, without a fade (close, hide, search, band too small, plain mode,
    /// switched off). True when one was running.
    pub(crate) fn end_now(&mut self) -> bool {
        self.run.take().is_some()
    }

    /// A mark is running (its box may be on screen).
    pub(crate) fn active(&self) -> bool {
        self.run.is_some()
    }

    /// The one deadline of a mark: the end of the hold, until the first fade frame is drawn.
    /// `None` when idle. Pop, settle and fade frames follow [`Self::next_frame_at`].
    pub(crate) fn deadline(&self) -> Option<f64> {
        let r = self.run.as_ref()?;
        (r.last.is_none_or(|l| l < r.start + HOLD_END)).then_some(r.start + HOLD_END)
    }

    /// A frame is wanted at `now`: pop and settle at most 60 fps (plus one frame that lands on
    /// scale 1.0), fade at most 30 fps, the last frame at the end, one frame for a swap in the
    /// hold, none otherwise.
    pub(crate) fn needs_frame(&self, now: f64) -> bool {
        let Some(r) = &self.run else {
            return false;
        };
        let t = now - r.start;
        let Some(last) = r.last else {
            return true;
        };
        let since = last - r.start;
        if t >= TOTAL - EPS {
            return true;
        }
        if t >= HOLD_END - EPS {
            return since < HOLD_END - EPS || now - last >= FADE_STEP - EPS;
        }
        if r.reduced {
            return r.swap_pending;
        }
        if t >= SETTLE_END - EPS {
            return !Self::landed(since) || r.swap_pending;
        }
        now - last >= POP_STEP - EPS
    }

    /// The last frame, drawn `since` seconds after the start, already shows scale 1.0 (to well
    /// under a device pixel), so the settle needs no frame of its own at its end.
    fn landed(since: f64) -> bool {
        since >= SETTLE_END - EPS || (f64::from(timeline(since, false).0) - 1.0).abs() <= LANDED
    }

    /// The frame was drawn at `now` (it showed [`Self::state`]). The frame at the end of the
    /// timeline ends the mark; then the driver is idle.
    pub(crate) fn frame_drawn(&mut self, now: f64) {
        let Some(r) = &mut self.run else {
            return;
        };
        r.last = Some(now);
        r.swap_pending = false;
        r.frames += 1;
        if now - r.start >= TOTAL - EPS {
            self.run = None;
        }
    }

    /// When the next frame is due if none is wanted now: the next pop or fade step (the landing
    /// frame at the end of the settle included). `None` in the hold and when idle (the deadline
    /// covers the hold).
    pub(crate) fn next_frame_at(&self, now: f64) -> Option<f64> {
        let r = self.run.as_ref()?;
        if self.needs_frame(now) {
            return Some(now);
        }
        let last = r.last?;
        let t = now - r.start;
        if t >= HOLD_END - EPS {
            return Some((last + FADE_STEP).min(r.start + TOTAL));
        }
        if r.reduced || t >= SETTLE_END - EPS {
            return None;
        }
        Some((last + POP_STEP).min(r.start + SETTLE_END))
    }

    /// What to draw at `now`: kind, scale about the box centre, alpha factor. `None` when idle
    /// or past the end (the box is removed).
    pub(crate) fn state(&self, now: f64) -> Option<(MarkKind, f32, f32)> {
        let r = self.run.as_ref()?;
        let t = now - r.start;
        if t >= TOTAL - EPS {
            return None;
        }
        let (scale, alpha) = timeline(t, r.reduced);
        Some((r.kind, scale, alpha))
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

    #[test]
    fn easing_is_the_css_curve() {
        assert!(ease(0.0).abs() < 1e-12);
        assert!((ease(1.0) - 1.0).abs() < 1e-12);
        // Reference values of cubic-bezier(0.2, 0.8, 0.2, 1).
        assert!((ease(0.5) - 0.94608).abs() < 1e-4, "{}", ease(0.5));
        let mut prev = 0.0;
        for i in 0..=1000 {
            let y = ease(f64::from(i) / 1000.0);
            assert!(y + 1e-12 >= prev && (0.0..=1.0 + 1e-12).contains(&y));
            prev = y;
        }
        assert!((ease(0.37) - ease(0.37)).abs() < f64::EPSILON);
    }

    /// Runs a driver on a fake clock at `hz` display frames per second from `t0` to `t1`;
    /// returns the draw times.
    fn run_clock(d: &mut MarkDriver, t0: f64, t1: f64, hz: f64) -> Vec<f64> {
        let mut out = Vec::new();
        let mut now = t0;
        while now <= t1 {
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
            Started::Pop
        );
        d
    }

    /// T-MARK `mark_debounce`.
    #[test]
    fn mark_debounce() {
        // 0.1 s apart: one pop, the second kind, one timeline.
        let mut d = started(0.0, 0, false);
        assert_eq!(d.finished(0.1, Some(1), true, GATE, false), Started::Swap);
        assert_eq!(d.state(0.1).map(|s| s.0), Some(MarkKind::Fail));
        assert_eq!(d.run.map(|r| r.start), Some(0.0));
        // 0.22 s apart (settle phase): still a swap on the same timeline.
        let mut d = started(0.0, 0, false);
        assert_eq!(d.finished(0.22, Some(2), true, GATE, false), Started::Swap);
        assert_eq!(d.run.map(|r| r.start), Some(0.0));
        // 0.4 s apart: two pops.
        let mut d = started(0.0, 0, false);
        assert_eq!(d.finished(0.4, Some(1), true, GATE, false), Started::Pop);
        assert_eq!(d.run.map(|r| r.start), Some(0.4));
        assert_eq!(d.frames(), 0);
        // A 130 (or an empty Enter, a missing status) in between leaves the running mark.
        let mut d = started(0.0, 0, false);
        assert_eq!(d.finished(0.1, Some(130), true, GATE, false), Started::No);
        assert_eq!(d.finished(0.1, Some(1), false, GATE, false), Started::No);
        assert_eq!(d.finished(0.1, None, true, GATE, false), Started::No);
        assert_eq!(d.state(0.1).map(|s| s.0), Some(MarkKind::Ok));
        // The same kind within the debounce changes nothing.
        assert_eq!(d.finished(0.2, Some(0), true, GATE, false), Started::No);
        assert!(!d.run.is_some_and(|r| r.swap_pending));
    }

    /// A swap while frames are running rides on the next scheduled frame; during the hold it
    /// costs exactly one extra frame (the 0.25 s debounce ends before the hold starts, so the
    /// public path never gets there; the state is set directly).
    #[test]
    fn swap_in_hold_costs_one_frame() {
        let mut d = started(0.0, 0, false);
        run_clock(&mut d, 0.0, 0.6, 240.0);
        let before = d.frames();
        assert!(!d.needs_frame(0.6));
        if let Some(r) = d.run.as_mut() {
            r.kind = MarkKind::Fail;
            r.swap_pending = true;
        }
        assert!(d.needs_frame(0.6));
        d.frame_drawn(0.6);
        assert!(!d.needs_frame(0.65));
        assert_eq!(d.frames(), before + 1);
    }

    fn at(d: &MarkDriver, t: f64) -> (f32, f32) {
        let s = d.state(t).expect("running");
        (s.1, s.2)
    }

    /// T-MARK `mark_lifecycle`: phases, scale, alpha, frame counts, end-at-once rows, Reduce
    /// Motion, switch off, plain mode.
    #[test]
    fn mark_lifecycle() {
        // Phase boundaries and values.
        let d = started(10.0, 0, false);
        assert_eq!(at(&d, 10.0), (0.6, 0.0));
        let (s, a) = at(&d, 10.0 + POP_END);
        assert!(
            (s - 1.062).abs() < 1e-5 && (a - 1.0).abs() < 1e-5,
            "{s} {a}"
        );
        assert_eq!(at(&d, 10.0 + SETTLE_END), (1.0, 1.0));
        assert_eq!(at(&d, 10.285), (1.0, 1.0));
        assert_eq!(at(&d, 10.0 + 1.0), (1.0, 1.0));
        assert_eq!(at(&d, 10.0 + HOLD_END), (1.0, 1.0));
        let (s, a) = at(&d, 10.0 + 1.5);
        assert!((s - 1.0).abs() < 1e-6 && a > 0.0 && a < 0.5, "{s} {a}");
        assert!((HOLD_END - 1.193).abs() < 1e-3 && (SETTLE_END - 0.285).abs() < 1e-3);
        assert!(d.state(10.0 + TOTAL).is_none());
        // Each segment eased (the easing is the curve's, not linear): mid-pop is past linear.
        let (s, _) = at(&d, 10.0 + POP_END / 2.0);
        assert!(s > 0.6 + (1.062 - 0.6) * 0.5, "{s}");

        // Frame counts and phases at 60 and 144 Hz displays.
        for hz in [60.0, 120.0, 144.0, 1000.0] {
            let mut d = started(0.0, 1, false);
            assert_eq!(d.deadline(), Some(HOLD_END));
            let frames = run_clock(&mut d, 0.0, 2.0, hz);
            assert!(frames.len() <= 38, "{hz}: {}", frames.len());
            assert!(!d.active() && d.deadline().is_none() && !d.needs_frame(5.0));
            // No frames in the hold (the landing frame on scale 1.0 is the first display tick
            // at or after the end of the settle).
            assert!(
                !frames
                    .iter()
                    .any(|&t| t > SETTLE_END + 1.0 / hz + 1e-6 && t < HOLD_END - 1e-6),
                "{hz}: frame in hold"
            );
            // Pop and settle at most 60 fps (plus the landing frame), fade at most 30 fps.
            let pop: Vec<_> = frames.iter().filter(|&&t| t < HOLD_END - 1e-6).collect();
            assert!(pop.len() <= 18, "{hz}: {}", pop.len());
            let fade: Vec<_> = frames.iter().filter(|&&t| t >= HOLD_END - 1e-6).collect();
            assert!(fade.len() <= 19, "{hz}: {}", fade.len());
            assert!(
                fade.windows(2)
                    .all(|w| w[1] - w[0] >= FADE_STEP - 1e-6 || *w[1] >= TOTAL - 1e-6)
            );
            // The last frame is at or after the end and removes the box.
            assert!(frames.last().is_some_and(|&t| t >= TOTAL - 1e-6));
            // The last frame before the hold shows scale 1.0 (to under 0.002).
            let before = frames.iter().rev().find(|&&t| t < HOLD_END - 1e-6).unwrap();
            assert!(
                (f64::from(timeline(*before, false).0) - 1.0).abs() <= LANDED,
                "{hz}"
            );
        }

        // Reduce Motion: shown at once at scale 1 / alpha 1, hold, the same fade; <= 20 frames.
        let mut d = started(0.0, 0, true);
        assert_eq!(at(&d, 0.0), (1.0, 1.0));
        assert_eq!(at(&d, 0.5), (1.0, 1.0));
        let (_, a) = at(&d, 1.5);
        assert!(a > 0.0 && a < 0.5);
        let frames = run_clock(&mut d, 0.0, 2.0, 120.0);
        assert!(frames.len() <= 20, "{}", frames.len());
        assert!(frames[0].abs() < 1e-12);
        assert!(!frames.iter().any(|&t| t > 0.0 && t < HOLD_END - 1e-6));
        assert!(!d.active());

        // End at once: no state, no deadline, no frame wanted; reported once.
        let mut d = started(0.0, 0, false);
        run_clock(&mut d, 0.0, 0.1, 120.0);
        assert!(d.end_now());
        assert!(d.state(0.1).is_none() && d.deadline().is_none() && !d.needs_frame(0.2));
        assert!(!d.end_now());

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
            // And nothing starts while it is closed.
            assert_eq!(d.finished(1.0, Some(0), true, g, false), Started::No);
            assert!(!d.active());
        }

        // Idle: no deadline, no frame, no state.
        let d = MarkDriver::default();
        assert!(d.deadline().is_none() && !d.needs_frame(1.0) && d.state(1.0).is_none());
        assert!(d.next_frame_at(1.0).is_none());

        // next_frame_at: none in the hold; the fade step during the fade.
        let mut d = started(0.0, 0, false);
        run_clock(&mut d, 0.0, 0.5, 240.0);
        assert_eq!(d.next_frame_at(0.5), None);
        assert_eq!(d.deadline(), Some(HOLD_END));
        d.frame_drawn(HOLD_END);
        assert_eq!(d.deadline(), None);
        let next = d.next_frame_at(HOLD_END + 0.001).expect("fade");
        assert!((next - (HOLD_END + FADE_STEP)).abs() < 1e-9);
    }

    /// A reload that changes Reduce Motion applies to the next mark, not the running one.
    #[test]
    fn reduce_motion_applies_to_the_next_mark() {
        let d = started(0.0, 0, false);
        assert!(at(&d, 0.0).0 < 1.0);
        let d = started(0.0, 0, true);
        assert_eq!(at(&d, 0.0), (1.0, 1.0));
    }
}
