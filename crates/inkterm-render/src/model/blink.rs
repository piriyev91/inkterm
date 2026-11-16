//! Cursor blink state machine (SPEC 3.8, 5.6 frame scheduling, 9 idle budgets).
//!
//! Hard on/off like Terminal.app, iTerm2 and Ghostty (no fade, so a blink costs two frames
//! per period). Under macOS "Reduce motion" the cursor is steady (SPEC 3.8). The phase is a pure function of the
//! time since the last activity, so a frozen clock gives a frozen phase:
//!
//! - activity (a key or text written to the PTY, a cursor move, blinking starting) shows the
//!   cursor and holds it for `resume_after`;
//! - then it is off for `half_period`, on for `half_period`, and so on;
//! - after `idle_timeout` without activity (if one is set; default never) it stays on and no
//!   more frames are scheduled.
//!
//! Blinking runs only while it is wanted (application request, else `cursor.blink`), the
//! pane is focused, the cursor is shown, the window can draw and Reduce motion is off;
//! otherwise the cursor is
//! steady (an unfocused pane draws a steady hollow outline).

use std::time::{Duration, Instant};

/// Blink timing and the configured default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlinkConfig {
    /// `cursor.blink`: blink when the application has not chosen (DECSCUSR 0, RIS).
    pub enabled: bool,
    /// Half the blink period (on time = off time).
    pub half_period: Duration,
    /// Steady time after activity before the first off phase.
    pub resume_after: Duration,
    /// Stop blinking (cursor on) after this long without activity; `None` = never.
    pub idle_timeout: Option<Duration>,
}

/// Half the 1.2 s blink period of SPEC 3.8 (also Ghostty's `CURSOR_BLINK_INTERVAL`).
pub const BLINK_HALF_PERIOD: Duration = Duration::from_millis(600);
/// Steady time after typing or a cursor move.
pub const BLINK_RESUME_AFTER: Duration = Duration::from_millis(500);

impl Default for BlinkConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            half_period: BLINK_HALF_PERIOD,
            resume_after: BLINK_RESUME_AFTER,
            // SPEC: blink forever while focused (Terminal.app); `--cursor-blink-timeout`.
            idle_timeout: None,
        }
    }
}

/// What the blink depends on besides time.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent conditions, each of which makes the cursor steady"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlinkInputs {
    /// Blink chosen by the application (DECSCUSR 1..6, mode 12); `None` = configured.
    pub requested: Option<bool>,
    /// The pane has keyboard focus.
    pub focused: bool,
    /// The cursor is drawn at all (DECTCEM on, in the viewport, no hold message).
    pub shown: bool,
    /// The window can draw (not occluded, has a drawable).
    pub drawable: bool,
    /// macOS "Reduce motion" (or `--reduce-motion`): steady cursor.
    pub reduce_motion: bool,
}

/// Blink phase of one pane's cursor.
#[derive(Debug, Clone)]
pub struct CursorBlink {
    cfg: BlinkConfig,
    /// Start of the current steady hold (last activity).
    origin: Instant,
    /// Blinking was running at the last update.
    running: bool,
    visible: bool,
    deadline: Option<Instant>,
}

impl CursorBlink {
    /// A visible cursor; `now` counts as activity (the first [`CursorBlink::update`] keeps
    /// this origin when blinking is wanted).
    #[must_use]
    pub fn new(cfg: BlinkConfig, now: Instant) -> Self {
        Self {
            cfg,
            origin: now,
            running: true,
            visible: true,
            deadline: None,
        }
    }

    /// The configuration.
    #[must_use]
    pub fn config(&self) -> BlinkConfig {
        self.cfg
    }

    /// Replaces the configuration; the phase restarts.
    pub fn set_config(&mut self, cfg: BlinkConfig, now: Instant) {
        self.cfg = cfg;
        self.activity(now);
    }

    /// Whether the cursor blinks for these inputs.
    #[must_use]
    pub fn wanted(&self, inputs: BlinkInputs) -> bool {
        inputs.requested.unwrap_or(self.cfg.enabled)
            && inputs.focused
            && inputs.shown
            && inputs.drawable
            && !inputs.reduce_motion
    }

    /// Typing, a PTY write or a cursor move: show the cursor and hold it for `resume_after`.
    /// Returns `true` when the cursor became visible.
    pub fn activity(&mut self, now: Instant) -> bool {
        self.origin = now;
        let was = self.visible;
        self.visible = true;
        if self.running {
            self.deadline = Some(now + self.cfg.resume_after);
        }
        !was
    }

    /// Advances to `now`. Returns `true` when the visibility changed.
    pub fn update(&mut self, now: Instant, inputs: BlinkInputs) -> bool {
        let was = self.visible;
        let wanted = self.wanted(inputs);
        if wanted && !self.running {
            // Blinking starts (focus gained, blink requested): show first, like Ghostty.
            self.origin = now;
        }
        self.running = wanted;
        let (visible, deadline) = if wanted {
            self.phase(now)
        } else {
            (true, None)
        };
        self.visible = visible;
        self.deadline = deadline;
        was != visible
    }

    /// Visibility and next phase change at `now` (blinking assumed running).
    fn phase(&self, now: Instant) -> (bool, Option<Instant>) {
        let since = now.saturating_duration_since(self.origin);
        if let Some(t) = self.cfg.idle_timeout
            && since >= t
        {
            return (true, None);
        }
        if since < self.cfg.resume_after {
            return (true, Some(self.origin + self.cfg.resume_after));
        }
        let half = self.cfg.half_period.max(Duration::from_millis(1));
        let blinking = since.saturating_sub(self.cfg.resume_after);
        let n = blinking.as_nanos() / half.as_nanos();
        // Phase 0 (just after the hold) is off, phase 1 on, and so on.
        let visible = n % 2 == 1;
        let next = u32::try_from(n + 1).map_or(Duration::MAX, |k| half.saturating_mul(k));
        let mut deadline = self.origin + self.cfg.resume_after + next;
        if let Some(t) = self.cfg.idle_timeout {
            deadline = deadline.min(self.origin + t);
        }
        (visible, Some(deadline))
    }

    /// The cursor is drawn in this phase.
    #[must_use]
    pub fn visible(&self) -> bool {
        self.visible
    }

    /// Blinking is running (a frame is due at [`CursorBlink::deadline`]).
    #[must_use]
    pub fn running(&self) -> bool {
        self.running
    }

    /// When the next phase change needs a frame; `None` while steady.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: BlinkInputs = BlinkInputs {
        requested: None,
        focused: true,
        shown: true,
        drawable: true,
        reduce_motion: false,
    };

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Visibility at each time (ms after `t0`), updating in order.
    fn trace(b: &mut CursorBlink, t0: Instant, inputs: BlinkInputs, at: &[u64]) -> Vec<bool> {
        at.iter()
            .map(|&t| {
                b.update(t0 + ms(t), inputs);
                b.visible()
            })
            .collect()
    }

    #[test]
    fn default_blinks_with_spec_period() {
        let t0 = Instant::now();
        let mut b = CursorBlink::new(BlinkConfig::default(), t0);
        assert_eq!(
            BlinkConfig::default().idle_timeout,
            None,
            "blinks forever by default"
        );
        // Hold 500 ms, then off 600, on 600, off 600.
        assert_eq!(
            trace(&mut b, t0, ON, &[0, 499, 500, 1099, 1100, 1699, 1700]),
            [true, true, false, false, true, true, false]
        );
        assert_eq!(b.deadline(), Some(t0 + ms(2300)));
        assert!(b.running());
    }

    #[test]
    fn deadlines_land_on_phase_changes() {
        let t0 = Instant::now();
        let mut b = CursorBlink::new(BlinkConfig::default(), t0);
        b.update(t0, ON);
        assert_eq!(b.deadline(), Some(t0 + ms(500)));
        let mut now = t0;
        let mut seen = Vec::new();
        for _ in 0..4 {
            now = b.deadline().unwrap();
            assert!(b.update(now, ON), "each deadline changes the phase");
            seen.push((now - t0, b.visible()));
        }
        assert_eq!(
            seen,
            [
                (ms(500), false),
                (ms(1100), true),
                (ms(1700), false),
                (ms(2300), true)
            ]
        );
        // Updating again at the same time changes nothing (no extra frame).
        assert!(!b.update(now, ON));
    }

    #[test]
    fn activity_shows_and_pauses() {
        let t0 = Instant::now();
        let mut b = CursorBlink::new(BlinkConfig::default(), t0);
        b.update(t0 + ms(600), ON);
        assert!(!b.visible());
        // A key press while off: on at once, held for 500 ms from the key.
        assert!(b.activity(t0 + ms(700)));
        assert!(b.visible());
        assert_eq!(b.deadline(), Some(t0 + ms(1200)));
        // Typing keeps it on.
        for t in [800, 1000, 1150] {
            b.activity(t0 + ms(t));
            b.update(t0 + ms(t), ON);
            assert!(b.visible());
        }
        assert_eq!(
            trace(&mut b, t0, ON, &[1649, 1650, 2249, 2250]),
            [true, false, false, true]
        );
        // Activity while on returns false (no new frame needed).
        assert!(!b.activity(t0 + ms(2300)));
    }

    #[test]
    fn idle_timeout_stops_with_cursor_on() {
        let t0 = Instant::now();
        let cfg = BlinkConfig {
            idle_timeout: Some(ms(4500)),
            ..BlinkConfig::default()
        };
        let mut b = CursorBlink::new(cfg, t0);
        // 4500 ms falls in an off phase (500 + 600 * 6 = 4100 .. 4700): the timeout ends it.
        b.update(t0 + ms(4200), ON);
        assert!(!b.visible());
        assert_eq!(b.deadline(), Some(t0 + ms(4500)));
        assert!(b.update(t0 + ms(4500), ON));
        assert!(b.visible());
        assert_eq!(b.deadline(), None, "no frames after the timeout");
        // Activity restarts it.
        b.activity(t0 + ms(9000));
        b.update(t0 + ms(9000), ON);
        assert_eq!(b.deadline(), Some(t0 + ms(9500)));
        // `None` = blink forever.
        let mut b = CursorBlink::new(
            BlinkConfig {
                idle_timeout: None,
                ..cfg
            },
            t0,
        );
        b.update(t0 + ms(3_600_000 + 500), ON);
        assert!(!b.visible());
        assert!(b.deadline().is_some());
    }

    #[test]
    fn unfocused_hidden_or_occluded_is_steady() {
        let t0 = Instant::now();
        for inputs in [
            BlinkInputs {
                focused: false,
                ..ON
            },
            BlinkInputs { shown: false, ..ON },
            BlinkInputs {
                reduce_motion: true,
                ..ON
            },
            BlinkInputs {
                drawable: false,
                ..ON
            },
        ] {
            let mut b = CursorBlink::new(BlinkConfig::default(), t0);
            b.update(t0 + ms(600), ON);
            assert!(!b.visible());
            assert!(b.update(t0 + ms(700), inputs), "{inputs:?}");
            assert!(b.visible());
            assert_eq!(b.deadline(), None);
            assert!(!b.running());
            // Focus back: visible at once, held, then blinking again.
            b.update(t0 + ms(5000), ON);
            assert!(b.visible());
            assert_eq!(b.deadline(), Some(t0 + ms(5500)));
        }
    }

    #[test]
    fn application_request_overrides_the_setting() {
        let t0 = Instant::now();
        let off = BlinkConfig {
            enabled: false,
            ..BlinkConfig::default()
        };
        let on = BlinkConfig::default();
        let cases = [
            // DECSCUSR 0 / RIS: the configured default.
            (on, None, true),
            (off, None, false),
            // DECSCUSR 1 / 3 / 5, mode 12 set.
            (off, Some(true), true),
            // DECSCUSR 2 / 4 / 6, mode 12 reset after DECSCUSR 1..6.
            (on, Some(false), false),
        ];
        for (cfg, requested, blinks) in cases {
            let mut b = CursorBlink::new(cfg, t0);
            let inputs = BlinkInputs { requested, ..ON };
            assert_eq!(b.wanted(inputs), blinks, "{cfg:?} {requested:?}");
            b.update(t0 + ms(600), inputs);
            assert_eq!(b.visible(), !blinks);
            assert_eq!(b.deadline().is_some(), blinks);
        }
    }

    #[test]
    fn frozen_time_gives_a_frozen_phase() {
        let t0 = Instant::now();
        let mut a = CursorBlink::new(BlinkConfig::default(), t0);
        let mut b = CursorBlink::new(BlinkConfig::default(), t0);
        a.update(t0, ON);
        for t in (0..3000).step_by(37) {
            a.update(t0 + ms(t), ON);
        }
        b.update(t0, ON);
        b.update(t0 + ms(2997), ON);
        assert_eq!(a.visible(), b.visible());
        assert_eq!(a.deadline(), b.deadline());
    }
}
