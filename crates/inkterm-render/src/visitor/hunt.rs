//! The hunter's shooting (FR-VIS-10): when he fires, which letters he can reach and how a letter
//! that was hit moves. Pure functions of the time, shared by his figure and by the application,
//! which moves the letters. Points, y down.

use super::kit::{P2, bump, ease, hash, lerp, smooth};
use super::{Anchor, BELOW, INSET, SOFT};
use std::f64::consts::PI;

/// When he fires (s).
pub const SHOTS: [f64; 12] = [
    4.6, 5.2, 5.8, 6.4, 7.0, 7.6, 8.2, 8.8, 9.4, 10.0, 10.6, 11.2,
];
/// Letters that drop with one shot.
pub const PER_SHOT: usize = 3;
/// Fewer targets than this and he does not come (15 letters).
pub const MIN_SHOTS: usize = 5;
/// Where he stands, from his own right edge.
pub(super) const STAND: f64 = -124.0;
/// The grip of the gun at his cheek, from where he stands.
pub(super) const HOLD: P2 = [-6.0, -53.0];
/// From the grip to the muzzle.
const BARREL: f64 = 50.0;
/// Speed of a pellet (pt/s).
const PELLET: f64 = 1500.0;
/// The first letter flies home (s), each after it a little later, for [`FLY`] seconds.
const HOME_AT: f64 = 15.7;
const HOME_STEP: f64 = 0.06;
const FLY: f64 = 0.75;
/// The middle of a letter that lies on the floor is this far above it.
const REST: f64 = 7.5;
const GRAVITY: f64 = 1500.0;
/// What the letters may be drawn from: from the right edge of the sheet and above its floor.
const ZONE_X: P2 = [280.0, 520.0];
const ZONE_Y: P2 = [50.0, 340.0];
/// The targets of the approved mock-up in his coordinates (the tests and the goldens).
pub const SAMPLE: [P2; 12] = [
    [-305.5, -290.5],
    [-353.5, -233.5],
    [-317.5, -328.5],
    [-425.5, -176.5],
    [-344.5, -214.5],
    [-434.5, -271.5],
    [-380.5, -250.5],
    [-400.5, -190.5],
    [-330.5, -300.5],
    [-460.5, -230.5],
    [-360.5, -150.5],
    [-420.5, -310.5],
];

/// The part of the sheet his targets come from: `[x0, y0, x1, y1]`, window points.
#[must_use]
pub fn zone(a: &Anchor) -> [f64; 4] {
    [
        a.right - ZONE_X[1],
        (a.bottom - ZONE_Y[1]).max(a.top),
        a.right - ZONE_X[0],
        a.bottom - ZONE_Y[0],
    ]
}

/// The least atlas region (px) that holds the hunter's body and every shot aimed at `targets`
/// (window pt) for the whole appearance (D403): the body at the right edge, the sheet's right
/// soft edge and floor, and a margin around each target for the pellet and the impact star.
#[must_use]
pub fn region_px(targets: &[P2], a: &Anchor, scale: f64) -> [u32; 2] {
    // The hunter stands in the lowest 380 pt and the rightmost 330 pt of the sheet.
    let (mut x0, mut y0) = (a.right - 330.0, (a.bottom - 380.0).max(a.top));
    for p in targets {
        x0 = x0.min(p[0] - 45.0);
        y0 = y0.min(p[1] - 45.0);
    }
    let w = (((a.right - SOFT[1] - x0) * scale).ceil().max(1.0) as u32) + 2;
    let h = (((a.bottom + BELOW - y0) * scale).ceil().max(1.0) as u32) + 2;
    [w, h]
}

/// A window point in his coordinates, on ground shifted by `shift` (pt, negative: up).
#[must_use]
pub fn to_figure(p: P2, a: &Anchor, shift: f64) -> P2 {
    [p[0] - (a.right - INSET), p[1] - (a.bottom + shift)]
}

/// The angle of the gun for shot `k` (degrees, 0: level). A shot without a target keeps the one
/// before it.
pub(super) fn aim(targets: &[P2], k: usize) -> f64 {
    let Some(q) = targets.get(k).or(targets.last()) else {
        return 25.0;
    };
    (HOLD[1] - q[1]).atan2(STAND + HOLD[0] - q[0]).to_degrees()
}

/// The muzzle with the gun at `deg`.
pub(super) fn muzzle(deg: f64) -> P2 {
    let (sin, cos) = deg.to_radians().sin_cos();
    [STAND + HOLD[0] - BARREL * cos, HOLD[1] - BARREL * sin]
}

/// When the pellet of shot `k` gets to its target (s); `None` without a target.
#[must_use]
pub fn hit_at(targets: &[P2], k: usize) -> Option<f64> {
    let q = targets.get(k)?;
    let m = muzzle(aim(targets, k));
    Some(SHOTS.get(k)? + (q[0] - m[0]).hypot(q[1] - m[1]) / PELLET)
}

/// How many shots are fired at `t`.
#[must_use]
pub fn fired(t: f64) -> usize {
    SHOTS.iter().filter(|s| **s <= t).count()
}

/// He calls it off at `t`: from the first time on he goes on at the second. Both are moments with
/// the same pose, so nothing jumps. `None` once he has lowered the gun anyway.
#[must_use]
pub fn call_off(t: f64) -> Option<[f64; 2]> {
    if t < 3.85 {
        Some([3.85, 13.9])
    } else if t < 12.25 {
        Some([t.max(4.35), 12.25])
    } else {
        None
    }
}

/// Where a letter is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// In its cell, not hit yet.
    Waiting,
    /// On its way: the middle of its cell box and its turn (degrees).
    Away([f64; 3]),
    /// Back in its cell.
    Home,
}

/// Letter `i` of all, the `j`-th of its shot, whose cell box has its middle at `at`, `t` seconds
/// after the start; `hit` is when its pellet arrives and `floor` the line it comes to rest on.
#[must_use]
pub fn place(i: usize, j: usize, at: P2, t: f64, hit: f64, floor: f64) -> Place {
    let (n, j) = (i as f64, j as f64);
    let t0 = hit + j * 0.05;
    let back = HOME_AT + n * HOME_STEP;
    if t < t0 {
        return Place::Waiting;
    }
    if t >= back + FLY {
        return Place::Home;
    }
    let turn = if hash(n + 2.0) < 0.5 { -1.0 } else { 1.0 } * (40.0 + 120.0 * hash(n + 21.0));
    let (lands, still) = drop(i, j, at, floor, f64::INFINITY);
    let (p, run) = drop(i, j, at, floor, t.min(back) - t0);
    let turned = turn * smooth(run / still);
    if t < back - 0.25 {
        return Place::Away([p[0], p[1], turned]);
    }
    if t < back {
        // It stirs before it leaves.
        let up = 5.0 * bump(t, back - 0.25, back);
        let shiver = 9.0 * ((t - back) * 50.0).sin();
        return Place::Away([p[0], p[1] - up, turned + shiver]);
    }
    let u = ease(t, back, back + FLY);
    Place::Away([
        lerp(lands[0], at[0], u) + 26.0 * (PI * u).sin(),
        lerp(lands[1], at[1], u),
        lerp(turn, 0.0, u),
    ])
}

/// Where letter `i` comes to rest (x), to ask for the ground there.
#[must_use]
pub fn landing_x(i: usize, j: usize, at: P2, floor: f64) -> f64 {
    drop(i, j as f64, at, floor, f64::INFINITY).0[0]
}

/// The free fall with four hops: where the letter is `age` seconds after the hit, and how long it
/// has moved by then.
fn drop(i: usize, j: f64, at: P2, floor: f64, age: f64) -> (P2, f64) {
    const G: f64 = GRAVITY;
    let n = i as f64;
    let rest = (floor - REST).max(at[1]);
    let vx = 80.0 * (hash(n + 40.0) - 0.5) + (j - 1.0) * 14.0;
    let (mut x, mut y, mut left, mut run) = (at[0], at[1], age, 0.0);
    let mut v = -90.0 - 60.0 * hash(n + 8.0);
    let mut k = vx;
    for _ in 0..4 {
        let hop = (-v + (v * v + 2.0 * G * (rest - y)).sqrt()) / G;
        if left < hop {
            return (
                [x + k * left, y + v * left + G * left * left / 2.0],
                run + left,
            );
        }
        left -= hop;
        run += hop;
        x += k * hop;
        v = -(v + G * hop) * 0.34;
        y = rest;
        k *= 0.5;
    }
    ([x, rest], run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_waits_drops_rests_and_goes_home() {
        let at = [300.0, 200.0];
        for i in 0..SHOTS.len() * PER_SHOT {
            let (hit, floor) = (5.0, 500.0);
            let j = i % 3;
            let p = |t| place(i, j, at, t, hit, floor);
            assert_eq!(p(4.99), Place::Waiting);
            let lands = landing_x(i, j, at, floor);
            assert_eq!(p(11.0), p(12.0), "letter {i} lies still");
            let Place::Away([x, y, _]) = p(11.0) else {
                panic!("letter {i} is on the floor");
            };
            assert!((x - lands).abs() < 1e-9 && (y - floor + REST).abs() < 1e-9);
            let mut last = [at[0], at[1]];
            let mut n = 0;
            let mut t = hit + 0.11;
            while let Place::Away([x, y, _]) = p(t) {
                assert!(y <= floor - REST + 1e-9, "letter {i} is above the floor");
                // 24 fps: no step is a jump.
                assert!((x - last[0]).hypot(y - last[1]) < 60.0, "letter {i} at {t}");
                (last, n) = ([x, y], n + 1);
                t += 1.0 / 24.0;
            }
            assert_eq!(p(t), Place::Home);
            assert!(n > 150 && (last[0] - at[0]).hypot(last[1] - at[1]) < 3.0);
        }
        // The last one is home before the end.
        let last = SHOTS.len() * PER_SHOT - 1;
        assert_eq!(place(last, 2, at, 19.0, 11.0, 500.0), Place::Home);
    }

    /// A letter whose cell is nearer to the floor than it can lie stays on its line.
    #[test]
    fn a_letter_never_rises_to_the_floor() {
        for t in [5.1, 5.5, 8.0, 12.5] {
            if let Place::Away([x, y, a]) = place(0, 0, [10.0, 498.0], t, 5.0, 500.0) {
                assert!(x.is_finite() && a.is_finite() && y <= 498.0 + 1e-9);
            }
        }
    }

    #[test]
    fn calling_it_off_joins_equal_poses() {
        assert_eq!(call_off(1.0), Some([3.85, 13.9]));
        assert_eq!(call_off(4.0), Some([4.35, 12.25]));
        assert_eq!(call_off(6.2), Some([6.2, 12.25]));
        assert_eq!(call_off(12.5), None);
        assert_eq!(
            [fired(4.5), fired(4.6), fired(7.0), fired(11.2)],
            [0, 1, 5, 12]
        );
    }

    #[test]
    fn a_shot_without_a_target_is_not_fired() {
        assert_eq!(hit_at(&SAMPLE[..2], 2), None);
        assert_eq!(hit_at(&[], 0), None);
        let d = hit_at(&SAMPLE, 0).expect("target") - SHOTS[0];
        assert!((0.05..0.3).contains(&d), "{d}");
    }
}
