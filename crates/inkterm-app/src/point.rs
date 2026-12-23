//! The lamp points to the session that waits (docs/specs/lamp-points.md): when the lamp starts
//! to lean and how it moves. No window, no GPU: times are seconds since the window was made,
//! angles are radians, positive to the right.

use inkterm_workspace::PaneRef;

/// How long a session waits before the lamp points to it.
pub const WAIT_S: f64 = 30.0;
/// Time from the start of one lean to the next.
pub const EVERY_S: f64 = 60.0;
/// No lean starts this soon after typing.
pub const QUIET_S: f64 = 3.0;
/// When the lamp could not point (the row is scrolled away): look again after this.
pub const RETRY_S: f64 = 5.0;
/// Half angle of the leaning lamp's cone (degrees).
pub const HALF_ANGLE_DEG: f32 = 30.0;
/// Turn of the drawn fixture against the turn of its light.
pub const FIXTURE_TURN: f32 = 0.55;

/// The lamp shakes this long, one swing per third, then leans.
const SHAKE_S: f64 = 0.9;
const SHAKE_RAD: f32 = 0.122;
/// The lamp goes back this long after the start.
const LEAN_END_S: f64 = 4.2;
/// The lamp swings as a spring: natural frequency (1/s) and damping ratio (it overshoots).
const OMEGA: f32 = 7.0;
const DAMPING: f32 = 0.42;
/// Rates of the cone and of the row's glow (1/s, exponential).
const CONE_RATE: f32 = 5.0;
const GLOW_RATE: f32 = 4.0;
/// Longest step of the spring, and the most one frame may advance it.
const SPRING_DT: f32 = 1.0 / 120.0;
const MAX_DT: f64 = 0.1;

/// The lamp's motion of one window.
#[derive(Debug, Clone, Default)]
pub struct Point {
    /// The session it points to, while it does.
    lean: Option<(PaneRef, f64)>,
    /// The row that glows; kept while the glow fades.
    row: Option<PaneRef>,
    /// The last start.
    last: Option<f64>,
    /// No start before this.
    not_before: f64,
    /// Time of the last step.
    at: f64,
    /// Turn from the lamp's own tilt and its speed.
    turn: f32,
    speed: f32,
    /// 0 = the lamp's own cone, 1 = the narrow one.
    cone: f32,
    glow: f32,
}

impl Point {
    /// When the lamp may start to point to a session that waits since `since`, with the last
    /// key at `typed`.
    #[must_use]
    pub fn due(&self, since: f64, typed: Option<f64>, wait: f64) -> f64 {
        (since + wait)
            .max(self.last.map_or(0.0, |t| t + EVERY_S))
            .max(typed.map_or(0.0, |t| t + QUIET_S))
            .max(self.not_before)
    }

    /// The lamp moves or its row glows: frames are needed.
    #[must_use]
    pub fn active(&self) -> bool {
        self.lean.is_some() || self.turn != 0.0 || self.cone != 0.0 || self.glow != 0.0
    }

    /// The session the lamp points to and when that began; `None` once it goes back.
    #[must_use]
    pub fn target(&self) -> Option<(PaneRef, f64)> {
        self.lean
    }

    /// Starts to point to `pane`.
    pub fn start(&mut self, pane: PaneRef, now: f64) {
        self.lean = Some((pane, now));
        self.row = Some(pane);
        self.last = Some(now);
        self.at = now;
    }

    /// The lamp cannot point now.
    pub fn later(&mut self, now: f64) {
        self.not_before = now + RETRY_S;
    }

    /// The lamp goes back (typing, the session was answered).
    pub fn stop(&mut self) {
        self.lean = None;
    }

    /// Moves on to `now`; `turn` is the turn from the lamp's own tilt that faces the row.
    pub fn step(&mut self, now: f64, turn: f32) {
        let dt = (now - self.at).clamp(0.0, MAX_DT) as f32;
        self.at = now;
        let since = self.lean.map(|(_, t)| now - t);
        if since.is_some_and(|s| s >= LEAN_END_S) {
            self.lean = None;
        }
        let (goal, on) = match since {
            Some(s) if s < SHAKE_S => {
                let second = (SHAKE_S / 3.0..SHAKE_S / 1.5).contains(&s);
                (if second { SHAKE_RAD } else { -SHAKE_RAD }, 0.0)
            }
            Some(s) if s < LEAN_END_S => (turn, 1.0),
            _ => (0.0, 0.0),
        };
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(SPRING_DT);
            self.speed +=
                (OMEGA * OMEGA * (goal - self.turn) - 2.0 * DAMPING * OMEGA * self.speed) * h;
            self.turn += self.speed * h;
            left -= h;
        }
        let ease = |v: f32, rate: f32| on + (v - on) * (-rate * dt).exp();
        self.cone = ease(self.cone, CONE_RATE);
        self.glow = ease(self.glow, GLOW_RATE);
        if self.lean.is_none()
            && self.turn.abs() < 0.002
            && self.speed.abs() < 0.02
            && self.cone < 0.004
            && self.glow < 0.004
        {
            (self.turn, self.speed, self.cone, self.glow) = (0.0, 0.0, 0.0, 0.0);
            self.row = None;
        }
    }

    /// The turn from the lamp's own tilt.
    #[must_use]
    pub fn turn(&self) -> f32 {
        self.turn
    }

    /// How narrow the cone is (0..1).
    #[must_use]
    pub fn cone(&self) -> f32 {
        self.cone
    }

    /// The glowing row and how bright it is (0..1).
    #[must_use]
    pub fn glow(&self) -> Option<(PaneRef, f32)> {
        self.row.filter(|_| self.glow > 0.0).map(|p| (p, self.glow))
    }
}

/// The turn from up that faces `to` from `from` (any unit, y down).
#[must_use]
pub fn aim(from: [f32; 2], to: [f32; 2]) -> f32 {
    (to[0] - from[0]).atan2(from[1] - to[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: f32 = -0.6;

    fn pane(n: u64) -> PaneRef {
        PaneRef::new(n)
    }

    /// Steps at 60 Hz from `from` to `to`.
    fn run(p: &mut Point, from: f64, to: f64) {
        let n = ((to - from) * 60.0).round() as u32;
        for i in 1..=n {
            p.step(from + f64::from(i) / 60.0, ROW);
        }
    }

    #[test]
    fn it_is_due_after_the_wait_the_pause_the_typing_and_the_retry() {
        let mut p = Point::default();
        assert!((p.due(10.0, None, WAIT_S) - 40.0).abs() < 1e-6);
        assert!((p.due(10.0, Some(39.0), WAIT_S) - 42.0).abs() < 1e-6);
        p.later(50.0);
        assert!((p.due(10.0, None, WAIT_S) - 55.0).abs() < 1e-6);
        p.start(pane(1), 55.0);
        assert!(
            (p.due(10.0, None, WAIT_S) - 115.0).abs() < 1e-6,
            "once a minute"
        );
    }

    #[test]
    fn it_shakes_leans_and_comes_back_to_rest() {
        let mut p = Point::default();
        assert!(!p.active());
        p.start(pane(1), 100.0);
        run(&mut p, 100.0, 100.3);
        assert!(p.turn() < -0.03, "first swing left: {}", p.turn());
        run(&mut p, 100.3, 100.6);
        assert!(p.turn() > 0.0, "second swing right: {}", p.turn());
        assert!(p.cone().abs() < 1e-6, "the cone is its own while it shakes");
        run(&mut p, 100.6, 103.5);
        assert!((p.turn() - ROW).abs() < 0.02, "faces the row: {}", p.turn());
        assert!(p.cone() > 0.95);
        assert!(p.glow().is_some_and(|(at, g)| at == pane(1) && g > 0.9));
        run(&mut p, 103.5, 108.0);
        assert!(!p.active(), "at rest: {p:?}");
        assert_eq!((p.turn(), p.cone()), (0.0, 0.0));
        assert!(p.glow().is_none());
    }

    #[test]
    fn a_stop_brings_it_back_at_once() {
        let mut p = Point::default();
        p.start(pane(1), 0.0);
        run(&mut p, 0.0, 2.0);
        p.stop();
        assert!(p.target().is_none() && p.active());
        run(&mut p, 2.0, 2.5);
        assert!(p.turn().abs() < 0.2, "most of the way back: {}", p.turn());
        run(&mut p, 2.5, 5.0);
        assert!(!p.active());
    }

    #[test]
    fn a_long_gap_between_frames_does_not_throw_it_off() {
        let mut p = Point::default();
        p.start(pane(1), 0.0);
        run(&mut p, 0.0, 1.5);
        p.step(500.0, ROW);
        assert!(p.target().is_none() && p.turn().abs() < 1.0);
        run(&mut p, 500.0, 504.0);
        assert!(!p.active());
    }

    #[test]
    fn it_faces_a_point_left_right_and_below() {
        assert!(aim([100.0, 100.0], [100.0, 0.0]).abs() < 1e-6);
        let quarter = std::f32::consts::FRAC_PI_4;
        assert!((aim([100.0, 100.0], [0.0, 0.0]) + quarter).abs() < 1e-6);
        assert!((aim([100.0, 100.0], [200.0, 0.0]) - quarter).abs() < 1e-6);
        assert!((aim([100.0, 100.0], [0.0, 200.0]) + 3.0 * quarter).abs() < 1e-6);
    }
}
