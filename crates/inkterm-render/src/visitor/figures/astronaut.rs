//! The astronaut: sinks in with low gravity, bounces, plants a flag with a prompt on it, salutes,
//! packs the flag and flies off on the jetpack.

use super::*;

const W: u32 = 0xeef0f3;
const G: u32 = 0xc3c9d2;
const D: u32 = 0x8b93a1;
const O: u32 = 0xee7d32;
const V: u32 = 0x22304c;
const SOLE: u32 = 0x59606d;
/// Touch-down and lift-off (s).
const LAND: f64 = 2.6;
const UP: f64 = 11.9;

/// The flag on its pole, unrolled by `open`.
fn flag(p: &mut Pen, t: f64, at: P2, open: f64, tilt: f64) {
    const LIGHT: u32 = 0xe8fff4;
    p.save().at(at[0], at[1]).rot(tilt);
    p.line(svg("M0 0V-66"), 2.4, 0xd9dde4)
        .fill(ci(0.0, -67.0, 2.2), 0xe6b53d);
    if open > 0.02 {
        let w = 40.0 * open;
        let edge = |i: u32, y: f64| {
            let q = f64::from(i) / 10.0;
            [-w * q, y + 2.2 * (q * 5.0 - t * 4.0).sin() * q]
        };
        let top = (0..=10).map(|i| edge(i, -64.0));
        let cloth: Vec<P2> = top.chain((0..=10).rev().map(|i| edge(i, -38.0))).collect();
        p.fill(pg(&cloth), 0x1f7a63);
        if open > 0.85 {
            p.line(svg("M-31 -57L-24.5 -51.4L-31 -45.6"), 2.5, LIGHT);
            if frac(t * 1.2) < 0.6 {
                p.line(svg("M-20 -45.4H-11"), 2.5, LIGHT);
            }
        }
    }
    p.restore();
}

/// The dust of the landings and of the start.
fn dust(p: &mut Pen, t: f64) {
    p.loose(true);
    for (from, x, n, power) in [
        (LAND, -128.0, 14, 1.0),
        (3.7, -152.0, 8, 0.6),
        (4.4, -164.0, 6, 0.4),
        (11.75, -164.0, 22, 1.5),
    ] {
        for i in 0..n {
            let k = f64::from(i);
            let a = t - from - if from > 11.0 { k * 0.03 } else { 0.0 };
            if !(0.0..=1.7).contains(&a) {
                continue;
            }
            let s = if i % 2 == 1 { 1.0 } else { -1.0 };
            let v = (18.0 + 34.0 * hash(k + f64::from(n))) * power;
            let y = (-2.0 - 24.0 * power * hash(k + 9.0) * a + 9.0 * a * a).min(-1.5);
            let r = 1.6 + 2.6 * hash(k + 3.0) + 2.0 * a;
            p.fill_a(
                ci(x + s * (8.0 + v * a * (1.0 - a * 0.25)), y, r),
                0xcbb7a4,
                0.42 * (1.0 - a / 1.7),
            );
        }
    }
    p.loose(false);
}

fn flame(p: &mut Pen, t: f64, top: f64, jet: f64) {
    p.loose(true);
    for q in [11.5, 17.5] {
        let l = (16.0 + 5.0 * (t * 55.0 + q).sin()) * jet;
        let y = top + 27.0;
        let tongue = |w: f64, b: f64, mid: f64, end: f64| {
            mv(q - w, y)
                .q(q - b, y + l * mid, q, y + l * end)
                .q(q + b, y + l * mid, q + w, y)
                .z()
        };
        p.fill_a(el(q, y + l * 0.6, 9.0 * jet, l), 0xffb347, 0.18);
        p.fill(tongue(3.0, 4.0, 0.6, 1.35), 0xff9a3c)
            .fill(tongue(1.6, 2.0, 0.4, 0.8), 0xfff1b8);
    }
    p.loose(false);
}

pub(in crate::visitor) fn astronaut(t: f64, p: &mut Pen) {
    let hop = |a: f64, b: f64| 4.0 * prog(t, a, b) * (1.0 - prog(t, a, b));
    let fly = (t - UP).max(0.0);
    let (x, y) = if fly > 0.0 {
        (-164.0 + 16.0 * fly * fly, -16.0 * fly - 74.0 * fly * fly)
    } else if t <= LAND {
        let y = if t < LAND {
            -330.0 * (1.0 - t / LAND).powf(1.35)
        } else {
            0.0
        };
        (key(t, &[(0.0, -96.0), (LAND, -128.0)]), y)
    } else if t < 3.7 {
        (
            lerp(-128.0, -152.0, prog(t, LAND, 3.7)),
            -34.0 * hop(LAND, 3.7),
        )
    } else if t < 4.4 {
        (
            lerp(-152.0, -164.0, prog(t, 3.7, 4.4)),
            -11.0 * hop(3.7, 4.4),
        )
    } else {
        (-164.0, 0.0)
    };
    let crouch = key(
        t,
        &[
            (4.35, 0.0),
            (4.55, 1.0),
            (4.9, 0.0),
            (5.4, 0.0),
            (5.8, 0.55),
            (6.3, 0.55),
            (6.6, 0.0),
            (10.4, 0.0),
            (10.7, 0.5),
            (11.0, 0.0),
            (11.5, 0.0),
            (11.8, 0.8),
            (12.0, 0.0),
        ],
    ) + 0.5 * bump(t, LAND - 0.05, LAND + 0.3);
    let air = smooth(-y / 16.0);
    let rot = if t < LAND {
        (-14.0 + 18.0 * (t * 1.5).sin()) * (1.0 - ease(t, 1.7, LAND))
    } else if fly > 0.0 {
        7.0 * ease(t, UP, UP + 0.6)
    } else if t < 4.4 {
        -5.0 * bump(t, LAND, 4.4)
    } else {
        0.0
    };
    let jet = if fly > 0.0 {
        1.0
    } else if t < LAND {
        if frac(t * 1.1) < 0.38 { 0.5 } else { 0.0 }
    } else {
        0.5 * prog(t, 11.45, 11.9)
    };
    p.shadow(x, 21.0, -y);
    dust(p, t);
    // The flag: carried folded, planted at 6.2, taken along at 10.8.
    let planted = t > 6.2 && t < 10.75;
    if planted {
        let open = key(t, &[(6.3, 0.0), (7.1, 1.0), (10.1, 1.0), (10.6, 0.0)]);
        let sway = if t < 6.7 {
            5.0 * ((t - 6.2) * 30.0).sin() * (6.7 - t)
        } else {
            0.0
        };
        flag(p, t, [-206.0, 0.0], open, sway);
    }
    p.save().at(x, y).rot(rot);
    let hip = -31.0 + 11.0 * crouch.clamp(0.0, 1.0);
    let sh = hip - 25.0;
    p.fill(rr(7.0, sh - 6.0, 14.0, 30.0, 5.0), D)
        .fill(rr(9.5, sh + 22.0, 4.0, 5.0, 1.0), SOLE);
    p.fill(rr(15.5, sh + 22.0, 4.0, 5.0, 1.0), SOLE)
        .fill(rr(9.6, sh - 1.0, 8.8, 4.0, 2.0), O);
    if jet > 0.05 {
        flame(p, t, sh, jet);
    }
    let kick = if fly > 0.0 {
        0.0
    } else {
        5.0 * (t * 2.4).sin()
    };
    let leg = |p: &mut Pen, hx: f64, fx: f64, c: u32, boot: u32| {
        let a = [hx, hip];
        let f = [
            fx + air * if hx > 0.0 { kick + 2.0 } else { -kick - 2.0 },
            -6.0 - 2.0 * air,
        ];
        let k = joint(a, f, 14.5, 14.5, 1.0);
        p.line(pl(&[a, k, f]), 12.4, c)
            .line(pl(&[mix(k, f, 0.55), mix(k, f, 0.62)]), 13.4, O);
        p.fill(
            mv(f[0] + 6.0, f[1] - 3.0)
                .v(f[1] + 6.0)
                .h(f[0] - 11.0)
                .q(f[0] - 11.0, f[1], f[0] - 5.0, f[1] - 3.0)
                .z(),
            boot,
        );
    };
    let arm = |p: &mut Pen, sx: f64, h: P2, bend: f64, c: u32| {
        let a = [sx, sh + 1.0];
        let k = joint(a, h, 15.0, 14.0, bend);
        p.line(pl(&[a, k, h]), 10.4, c)
            .line(pl(&[mix(k, h, 0.6), mix(k, h, 0.7)]), 11.4, O)
            .fill(ci(h[0], h[1], 5.4), D);
    };
    leg(p, 5.0, 7.0, G, SOLE);
    let float = 8.0 * air * (t * 2.1).sin();
    let salute = key(t, &[(7.9, 0.0), (8.3, 1.0), (9.4, 1.0), (9.8, 0.0)]);
    arm(
        p,
        9.0,
        mix(
            [22.0 + 4.0 * air, sh + 20.0 - 14.0 * air + float],
            [19.0, sh - 27.0],
            salute,
        ),
        -1.0,
        G,
    );
    leg(p, -4.0, -6.0, W, 0x6a7280);
    p.fill(rr(-13.5, hip - 31.0, 27.0, 35.0, 10.0), W)
        .fill(rr(-13.5, hip - 5.0, 27.0, 5.0, 1.0), G);
    p.fill(rr(-9.5, hip - 23.0, 15.0, 11.0, 2.4), G)
        .fill(ci(-5.6, hip - 17.6, 1.9), 0xd8493f);
    p.fill(ci(-0.8, hip - 17.6, 1.9), 0x57b36a)
        .fill(rr(1.6, hip - 20.0, 2.4, 5.0, 1.0), O);
    // The helmet.
    let nod = key(
        t,
        &[
            (4.6, 0.0),
            (5.4, -9.0),
            (6.6, -5.0),
            (7.4, 0.0),
            (8.0, 0.0),
            (9.8, 0.0),
            (10.4, -8.0),
            (11.2, 0.0),
            (11.9, 0.0),
            (12.5, 9.0),
        ],
    );
    p.save()
        .at(-1.0, hip - 31.0)
        .rot(nod)
        .fill(rr(-9.5, -3.0, 19.0, 6.0, 3.0), D)
        .fill(el(0.0, -14.5, 17.4, 16.8), W);
    p.fill(el(13.8, -13.0, 3.4, 5.0), O)
        .line(svg("M12 -28L15 -36"), 1.6, D);
    p.fill(
        ci(15.2, -37.0, 2.1),
        if frac(t * 0.9) < 0.5 {
            0xff5a4a
        } else {
            0x8a2f28
        },
    );
    p.fill(rr(-17.0, -25.0, 25.0, 20.5, 9.4), 0xe0a43a)
        .fill(rr(-15.4, -23.4, 21.8, 17.3, 8.0), V);
    let lid = if frac(t / 2.9) > 0.95 { 0.15 } else { 1.0 };
    p.fill(el(-10.0, -14.5, 2.0, 2.7 * lid), WHITE)
        .fill(el(-1.6, -14.5, 2.0, 2.7 * lid), WHITE);
    let smile = if t > 7.2 && t < 10.0 {
        "M-9 -10.2Q-6 -7 -3 -10.2"
    } else {
        "M-7.6 -9.6Q-6 -8.6 -4.4 -9.6"
    };
    p.line(svg(smile), 1.3, WHITE)
        .line_a(svg("M-12.4 -19Q-10 -21.6 -6 -21.6"), 1.7, 0x9fc3ea, 0.8)
        .restore();
    // The near arm holds the flag, plants it and takes it along.
    let reach = key(
        t,
        &[
            (5.3, 0.0),
            (5.9, 1.0),
            (6.5, 1.0),
            (7.0, 0.0),
            (10.2, 0.0),
            (10.6, 1.0),
            (10.9, 1.0),
            (11.3, 0.0),
        ],
    );
    let h = mix(
        [-20.0, sh + 18.0 - if fly > 0.0 { 0.0 } else { float }],
        [-31.0, sh + 8.0],
        reach,
    );
    if !planted {
        flag(
            p,
            t,
            [h[0] - 1.0, (h[1] + 24.0).min(-y - 0.8)],
            0.0,
            -4.0 - 6.0 * air + float * 0.5,
        );
    }
    arm(p, -9.0, h, 1.0, W);
    p.restore();
}
