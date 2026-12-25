//! The wanderer's scheduler (FR-WAN-4, D187): a pure state machine on a caller-supplied clock.
//!
//! No timers and no polling: [`Scheduler::deadline`] is the one instant at which the owner must
//! call [`Scheduler::poll`] (it arms exactly one one-shot, through `App::next_deadline`).
//! Input and output only record timestamps. All times are seconds on one monotonic clock.

/// Shortest interval between visitors (s), D399.
pub const INTERVAL_MIN: f64 = 5.0;
/// Longest interval between visitors (s), D399.
pub const INTERVAL_MAX: f64 = 600.0;
/// Default interval between visitors (s), D399 (was the lower end of `U(45, 60)`).
pub const INTERVAL_DEFAULT: f64 = 45.0;
/// Quiet time after the last input or output before he may start (s).
pub const QUIET: f64 = 3.0;
/// Longest total deferral of one cycle, from its first due time (s).
pub const MAX_DEFER: f64 = 60.0;

/// The hard conditions of FR-WAN-4, evaluated by the owner when [`Scheduler::poll`] is due.
#[allow(clippy::struct_excessive_bools)] // one flag per spec condition; order is in `hard_failure`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Conditions {
    /// Some visitor is switched on (`[visitors]`).
    pub enabled: bool,
    /// One of them may come now (FR-VIS-3): not when Father Frost alone is on, on `auto`, and
    /// it is not his season ([`super::in_season`]).
    pub somebody: bool,
    /// Plain mode.
    pub plain: bool,
    /// Daylight theme.
    pub daylight: bool,
    /// macOS Reduce Motion (the `MotionPolicy` seam).
    pub reduce_motion: bool,
    /// Key window, visible, not minimised, not occluded.
    pub visible: bool,
    /// The window is the hotkey window.
    pub hotkey_window: bool,
    /// `unlit_ok` for the focused pane at this moment.
    pub unlit: bool,
    /// Earliest start the app-wide interval allows: the last appearance start of any window
    /// plus the configured interval, on the scheduler's clock (`None`: no appearance yet). Not a
    /// hard condition: a start blocked only by it is deferred to this instant (D195, D399).
    pub app_until: Option<f64>,
    /// The weather's snow plow is in the way of his landing place (or too close to stop before
    /// it) until about this instant on the scheduler's clock (`None`: the way is free). Not a
    /// hard condition: a start blocked by it is deferred to this instant and asked again.
    pub plow_until: Option<f64>,
}

/// Why a cycle was skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// Every visitor is off.
    Disabled,
    /// Nobody who is on may come now.
    Nobody,
    /// Plain mode.
    Plain,
    /// Daylight theme.
    Daylight,
    /// Reduce Motion.
    ReduceMotion,
    /// Window not key / visible.
    NotVisible,
    /// Hotkey window.
    HotkeyWindow,
    /// The unlit area is not wide enough.
    NotUnlit,
    /// Typing or output kept deferring him for [`MAX_DEFER`].
    Busy,
    /// The snow plow kept his landing place for [`MAX_DEFER`].
    Plow,
}

impl Conditions {
    /// The first failing hard condition, if any.
    #[must_use]
    pub fn hard_failure(&self) -> Option<Skip> {
        if !self.enabled {
            Some(Skip::Disabled)
        } else if !self.somebody {
            Some(Skip::Nobody)
        } else if self.plain {
            Some(Skip::Plain)
        } else if self.daylight {
            Some(Skip::Daylight)
        } else if self.reduce_motion {
            Some(Skip::ReduceMotion)
        } else if !self.visible {
            Some(Skip::NotVisible)
        } else if self.hotkey_window {
            Some(Skip::HotkeyWindow)
        } else if !self.unlit {
            Some(Skip::NotUnlit)
        } else {
            None
        }
    }
}

/// What [`Scheduler::poll`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Nothing is due (or an appearance is running).
    Idle,
    /// Start an appearance now; the scheduler is [`State::Running`] until [`Scheduler::finished`].
    Start,
    /// The start moved to the new [`Scheduler::deadline`] (typing or output within [`QUIET`]).
    Deferred,
    /// The cycle was skipped; a new gap has been drawn.
    Skipped(Skip),
}

/// The scheduler's phase.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    /// Not armed (feature off, or nothing scheduled yet).
    Off,
    /// A start is due at `due`; `first_due` is when this cycle first became due (the deferral
    /// limit counts from it).
    Waiting {
        /// Armed deadline.
        due: f64,
        /// First due time of the cycle (equals `due` until deferred).
        first_due: f64,
    },
    /// An appearance runs since `start` (frames, no deadline).
    Running {
        /// Appearance start.
        start: f64,
    },
}

/// The scheduler state machine.
#[derive(Debug, Clone, Copy)]
pub struct Scheduler {
    interval: f64,
    state: State,
    armed: bool,
    last_input: Option<f64>,
    last_output: Option<f64>,
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl Scheduler {
    /// A disarmed scheduler with the default interval.
    #[must_use]
    pub fn new() -> Self {
        Self {
            interval: INTERVAL_DEFAULT,
            state: State::Off,
            armed: false,
            last_input: None,
            last_output: None,
        }
    }

    /// Sets the interval between visitors (seconds, clamped to
    /// [`INTERVAL_MIN`]..=[`INTERVAL_MAX`], D399). A waiting start is rescheduled from `now`;
    /// a running appearance uses the new value after it ends.
    pub fn set_interval(&mut self, now: f64, seconds: f64) {
        let v = if seconds.is_finite() {
            seconds.clamp(INTERVAL_MIN, INTERVAL_MAX)
        } else {
            INTERVAL_DEFAULT
        };
        if (v - self.interval).abs() > 1e-9 {
            self.interval = v;
            if self.armed && matches!(self.state, State::Waiting { .. }) {
                self.schedule(now);
            }
        }
    }

    /// The current phase.
    #[must_use]
    pub fn state(&self) -> State {
        self.state
    }

    /// The feature turned on (launch included): draws the first gap unless already armed.
    pub fn arm(&mut self, now: f64) {
        self.armed = true;
        if self.state == State::Off {
            self.schedule(now);
        }
    }

    /// The feature turned off: no deadline, no appearance start. A running appearance is ended
    /// by the owner (fade, FR-WAN-5), which then calls [`Scheduler::finished`]; that call does
    /// not re-arm while disarmed.
    pub fn disarm(&mut self) {
        self.armed = false;
        if !matches!(self.state, State::Running { .. }) {
            self.state = State::Off;
        }
    }

    /// User input to the focused pane.
    pub fn note_input(&mut self, now: f64) {
        self.last_input = Some(now);
    }

    /// Content-changing output of the focused pane.
    pub fn note_output(&mut self, now: f64) {
        self.last_output = Some(now);
    }

    /// The one instant the owner must call [`Scheduler::poll`] at, if any. `None` while off or
    /// while an appearance runs (frames drive it then).
    #[must_use]
    pub fn deadline(&self) -> Option<f64> {
        match self.state {
            State::Waiting { due, .. } => Some(due),
            State::Off | State::Running { .. } => None,
        }
    }

    /// True while frames are wanted (an appearance runs); false when idle.
    #[must_use]
    pub fn wants_frames(&self) -> bool {
        matches!(self.state, State::Running { .. })
    }

    /// Start time of the running appearance.
    #[must_use]
    pub fn running_since(&self) -> Option<f64> {
        match self.state {
            State::Running { start } => Some(start),
            _ => None,
        }
    }

    /// True when `now` has reached the deadline (the owner then evaluates its [`Conditions`]
    /// and calls [`Scheduler::poll`]).
    #[must_use]
    pub fn is_due(&self, now: f64) -> bool {
        self.deadline().is_some_and(|d| now >= d)
    }

    /// Decides at `now`; does nothing before the deadline. Hard conditions skip the cycle (new
    /// gap); input or output within [`QUIET`], or another start of the application less than
    /// the interval ago (`cond.app_until`), defers the start to the later of the two instants
    /// for at most [`MAX_DEFER`] from the first due time, then skips.
    pub fn poll(&mut self, now: f64, cond: &Conditions) -> Action {
        let State::Waiting { first_due, .. } = self.state else {
            return Action::Idle;
        };
        if !self.is_due(now) {
            return Action::Idle;
        }
        if let Some(skip) = cond.hard_failure() {
            self.schedule(now);
            return Action::Skipped(skip);
        }
        let quiet_until = self
            .last_input
            .into_iter()
            .chain(self.last_output)
            .fold(f64::NEG_INFINITY, f64::max)
            + QUIET;
        let until = cond.app_until.map_or(quiet_until, |a| a.max(quiet_until));
        // The plow counts only while it is in the way now (its instant lies ahead).
        let plow = cond.plow_until.filter(|p| *p > now);
        let until = plow.map_or(until, |p| p.max(until));
        if now >= until {
            self.state = State::Running { start: now };
            return Action::Start;
        }
        if until > first_due + MAX_DEFER {
            self.schedule(now);
            let why = if plow.is_some_and(|p| p >= until) {
                Skip::Plow
            } else {
                Skip::Busy
            };
            return Action::Skipped(why);
        }
        self.state = State::Waiting {
            due: until,
            first_due,
        };
        Action::Deferred
    }

    /// The appearance ended or was interrupted at `now`: the next gap starts (unless the
    /// feature was disarmed meanwhile).
    pub fn finished(&mut self, now: f64) {
        if matches!(self.state, State::Running { .. }) {
            if self.armed {
                self.schedule(now);
            } else {
                self.state = State::Off;
            }
        }
    }

    /// Moves the pending start to `at` (the real-path e2e hook and the tests).
    pub fn due_at(&mut self, at: f64) {
        if matches!(self.state, State::Waiting { .. }) {
            self.state = State::Waiting {
                due: at,
                first_due: at,
            };
        }
    }

    /// The window became visible again (un-occlusion): a start that came due meanwhile is not
    /// fired at once; a new gap is drawn from `now` instead.
    pub fn resume(&mut self, now: f64) {
        if let State::Waiting { due, .. } = self.state
            && due <= now
        {
            self.schedule(now);
        }
    }

    /// Arms the deadline one interval from `now`.
    fn schedule(&mut self, now: f64) {
        let due = now + self.interval;
        self.state = State::Waiting {
            due,
            first_due: due,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: Conditions = Conditions {
        enabled: true,
        somebody: true,
        plain: false,
        daylight: false,
        reduce_motion: false,
        visible: true,
        hotkey_window: false,
        unlit: true,
        app_until: None,
        plow_until: None,
    };

    fn armed() -> Scheduler {
        let mut s = Scheduler::new();
        s.arm(0.0);
        s
    }

    fn same(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    type Case = (fn(&mut Conditions), Skip);

    fn due(s: &Scheduler) -> f64 {
        s.deadline().expect("armed")
    }

    #[test]
    fn wan_scheduler_gap_is_the_interval() {
        // The gap after an appearance is the interval, default 45 s.
        let mut s = armed();
        assert!(same(due(&s), INTERVAL_DEFAULT));
        let mut now = 0.0;
        for _ in 0..3 {
            let d = due(&s);
            assert!(same(d - now, INTERVAL_DEFAULT));
            now = d;
            assert_eq!(s.poll(now, &OK), Action::Start);
            s.finished(now + crate::wanderer::DURATION);
            now += crate::wanderer::DURATION;
        }
        // A new interval moves a waiting start from the moment of the change.
        let mut s = armed();
        let d = due(&s);
        s.set_interval(10.0, 30.0);
        assert!(same(due(&s), 40.0));
        assert!(!same(d, 40.0));
        // Clamped to 5..=600 s.
        s.set_interval(11.0, 1000.0);
        assert!(same(due(&s), 611.0));
        s.set_interval(12.0, 0.0);
        assert!(same(due(&s), 17.0));
        // The same value keeps the pending deadline.
        let d = due(&s);
        s.set_interval(13.0, 5.0);
        assert!(same(due(&s), d));
        // A running appearance takes the new interval at its end.
        s.set_interval(d, 5.0);
        assert_eq!(s.poll(d, &OK), Action::Start);
        s.set_interval(d + 1.0, 20.0);
        s.finished(d + crate::wanderer::DURATION);
        assert!(same(due(&s), d + crate::wanderer::DURATION + 20.0));
    }

    #[test]
    fn wan_scheduler_suppression_hard() {
        let cases: [Case; 8] = [
            (|c| c.enabled = false, Skip::Disabled),
            (|c| c.somebody = false, Skip::Nobody),
            (|c| c.plain = true, Skip::Plain),
            (|c| c.daylight = true, Skip::Daylight),
            (|c| c.reduce_motion = true, Skip::ReduceMotion),
            (|c| c.visible = false, Skip::NotVisible),
            (|c| c.hotkey_window = true, Skip::HotkeyWindow),
            (|c| c.unlit = false, Skip::NotUnlit),
        ];
        for (set, why) in cases {
            let mut s = armed();
            let d = due(&s);
            // Not due yet: nothing happens, whatever the conditions say.
            assert_eq!(s.poll(d - 0.001, &OK), Action::Idle);
            let mut c = OK;
            set(&mut c);
            assert_eq!(s.poll(d, &c), Action::Skipped(why));
            // A new gap was drawn from the skip time, exactly one timer.
            let next = due(&s);
            assert!(same(next, d + INTERVAL_DEFAULT), "{why:?}: {next}");
            assert!(!s.wants_frames());
        }
    }

    #[test]
    fn wan_scheduler_suppression_soft() {
        // Typing within 3 s of the due time defers the start to last + 3 s.
        let mut s = armed();
        let d = due(&s);
        s.note_input(d - 1.0);
        assert_eq!(s.poll(d, &OK), Action::Deferred);
        assert!((due(&s) - (d + 2.0)).abs() < 1e-9);
        // Output at the re-check pushes it again; the latest of input and output counts.
        s.note_output(d + 2.0);
        assert_eq!(s.poll(d + 2.0, &OK), Action::Deferred);
        assert!((due(&s) - (d + 5.0)).abs() < 1e-9);
        assert_eq!(s.poll(d + 4.9, &OK), Action::Idle);
        assert_eq!(s.poll(d + 5.0, &OK), Action::Start);
        assert!(s.wants_frames() && s.deadline().is_none());
        assert_eq!(s.running_since(), Some(d + 5.0));
        // Input exactly 3 s ago is quiet enough.
        let mut s = armed();
        let d = due(&s);
        s.note_output(d - 3.0);
        assert_eq!(s.poll(d, &OK), Action::Start);
        // A hard failure at the re-check skips the cycle.
        let mut s = armed();
        let d = due(&s);
        s.note_input(d);
        assert_eq!(s.poll(d, &OK), Action::Deferred);
        let c = Conditions {
            visible: false,
            ..OK
        };
        assert_eq!(s.poll(d + 3.0, &c), Action::Skipped(Skip::NotVisible));
    }

    #[test]
    fn wan_scheduler_app_gap_defers_to_the_minutes_end() {
        // Another start 20 s ago: deferred (not skipped) to its end, then started.
        let mut s = armed();
        let d = due(&s);
        let c = Conditions {
            app_until: Some(d + 40.0),
            ..OK
        };
        assert_eq!(s.poll(d, &c), Action::Deferred);
        assert!((due(&s) - (d + 40.0)).abs() < 1e-9);
        assert_eq!(s.poll(d + 40.0, &c), Action::Start);
        // Blocked for longer than the deferral limit allows: skipped like busy.
        let mut s = armed();
        let d = due(&s);
        let c = Conditions {
            app_until: Some(d + MAX_DEFER + 1.0),
            ..OK
        };
        assert_eq!(s.poll(d, &c), Action::Skipped(Skip::Busy));
        // Hard conditions still skip first.
        let mut s = armed();
        let d = due(&s);
        let c = Conditions {
            visible: false,
            app_until: Some(d + 10.0),
            ..OK
        };
        assert_eq!(s.poll(d, &c), Action::Skipped(Skip::NotVisible));
        // Typing just before the minute's end: the later instant wins.
        let mut s = armed();
        let d = due(&s);
        s.note_input(d + 39.0);
        let c = Conditions {
            app_until: Some(d + 40.0),
            ..OK
        };
        assert_eq!(s.poll(d, &c), Action::Deferred);
        assert!((due(&s) - (d + 42.0)).abs() < 1e-9);
        assert_eq!(s.poll(d + 42.0, &c), Action::Start);
    }

    #[test]
    fn wan_scheduler_plow_in_the_way_defers_the_start() {
        // The snow plow is in his landing place: deferred (not skipped), asked again at the
        // instant given, started once the way is free.
        let mut s = armed();
        let d = due(&s);
        let blocked = |until: f64| Conditions {
            plow_until: Some(until),
            ..OK
        };
        assert_eq!(s.poll(d, &blocked(d + 0.5)), Action::Deferred);
        assert!(same(due(&s), d + 0.5));
        assert_eq!(s.poll(d + 0.5, &blocked(d + 1.0)), Action::Deferred);
        assert!(same(due(&s), d + 1.0));
        assert_eq!(s.poll(d + 1.0, &OK), Action::Start);
        // An instant already past does not block.
        let mut s = armed();
        let d = due(&s);
        assert_eq!(s.poll(d, &blocked(d - 1.0)), Action::Start);
        // A plow that keeps the place for the whole deferral limit: the cycle is skipped, with
        // its own reason.
        let mut s = armed();
        let d = due(&s);
        let mut t = d;
        let last = loop {
            match s.poll(t, &blocked(t + 0.5)) {
                Action::Deferred => t = due(&s),
                other => break other,
            }
        };
        assert_eq!(last, Action::Skipped(Skip::Plow));
        assert!(
            t >= d + MAX_DEFER - 0.5 && t <= d + MAX_DEFER + 1e-9,
            "{}",
            t - d
        );
        // Hard conditions still skip first.
        let mut s = armed();
        let d = due(&s);
        let c = Conditions {
            visible: false,
            ..blocked(d + 5.0)
        };
        assert_eq!(s.poll(d, &c), Action::Skipped(Skip::NotVisible));
    }

    #[test]
    fn wan_scheduler_deferral_limit() {
        // Constant typing: each re-check defers by 3 s; beyond 60 s from the first due time
        // the cycle is skipped and a new gap is drawn.
        let mut s = armed();
        let first = due(&s);
        let mut now = first;
        let mut defers = 0;
        loop {
            s.note_input(now);
            match s.poll(now, &OK) {
                Action::Deferred => {
                    defers += 1;
                    now = due(&s);
                    assert!(now <= first + MAX_DEFER + 1e-9);
                }
                Action::Skipped(Skip::Busy) => break,
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(defers, 20, "3 s steps up to the 60 s limit");
        assert!((now - (first + MAX_DEFER)).abs() < 1e-9);
        assert!(same(due(&s), now + INTERVAL_DEFAULT));
    }

    #[test]
    fn wan_scheduler_one_timer_no_frames_idle() {
        let mut s = Scheduler::new();
        // Disarmed: no timer, no frames, polls do nothing.
        assert_eq!((s.deadline(), s.wants_frames()), (None, false));
        assert_eq!(s.poll(1e6, &OK), Action::Idle);
        s.arm(100.0);
        let d = due(&s);
        assert!(same(d, 100.0 + INTERVAL_DEFAULT));
        // Arming again keeps the same single deadline.
        s.arm(101.0);
        assert!(same(due(&s), d));
        assert!(!s.wants_frames());
        // Input and output only record timestamps: the deadline is unchanged.
        s.note_input(110.0);
        s.note_output(111.0);
        assert!(same(due(&s), d));
        // Running: frames, no timer; finishing arms exactly one new deadline.
        assert_eq!(s.poll(d, &OK), Action::Start);
        assert_eq!((s.deadline(), s.wants_frames()), (None, true));
        assert_eq!(s.poll(d + 1.0, &OK), Action::Idle);
        s.finished(d + crate::wanderer::DURATION);
        assert!(!s.wants_frames());
        assert!(same(
            due(&s),
            d + crate::wanderer::DURATION + INTERVAL_DEFAULT
        ));
        // Turning the feature off clears the timer; finished() of a running one does not re-arm.
        s.disarm();
        assert_eq!(s.deadline(), None);
        s.arm(1000.0);
        let d = due(&s);
        assert_eq!(s.poll(d, &OK), Action::Start);
        s.disarm();
        assert!(s.wants_frames(), "the owner fades the running appearance");
        s.finished(d + 1.0);
        assert_eq!((s.deadline(), s.wants_frames()), (None, false));
        // Re-arming on the change back draws a new gap.
        s.arm(500.0);
        assert!(same(due(&s), 500.0 + INTERVAL_DEFAULT));
    }
}
