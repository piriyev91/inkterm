//! The prankster imp: pushes in a crate "rm -rf", unrolls the wire, presses the plunger, the spark
//! runs, the crate shakes, and out springs a sign: "jk :)". He cannot breathe for laughing.

use super::*;

const V: u32 = 0xb2487c;
const VD: u32 = 0x83305a;
const VL: u32 = 0xd778a4;
const H: u32 = 0x33233f;
const HORN: u32 = 0xf2dfae;
const MOUTH: u32 = 0x4a1530;
const BD: u32 = 0x7d4d27;
const BL: u32 = 0xcf9560;
/// The lid flies open (s).
const POP: f64 = 8.95;

/// The spark at the point `s` of the wire.
fn spark(p: &mut Pen, t: f64, s: P2) {
    for i in 0..6 {
        let k = f64::from(i);
        let (sin, cos) = (t * 23.0 + k * 1.05).sin_cos();
        let r = 4.0 + 5.0 * hash((t * 24.0).floor() + k);
        p.line(
            pl(&[s, [s[0] + cos * r, s[1] + sin * r]]),
            1.5,
            if i % 2 == 1 { 0xffd977 } else { WHITE },
        );
    }
    p.fill(ci(s[0], s[1], 3.0), 0xfff6d0);
}

/// The sign on its spring.
fn sign(p: &mut Pen, t: f64, cx: f64) {
    let pop = t - POP;
    let close = 1.0 - ease(t, 11.3, 11.6);
    if pop <= 0.0 || close <= 0.02 {
        return;
    }
    let h = 52.0 * (1.0 - (-pop * 6.0).exp() * (pop * 17.0).cos()) * close;
    let sw = 7.0 * (pop * 9.0).sin() * (-pop * 0.9).exp();
    let spring: Vec<P2> = (0..11)
        .map(|i| {
            let k = f64::from(i) / 10.0;
            [
                cx + if i % 2 == 1 { 7.0 } else { -7.0 } + sw * k,
                -32.0 - h * k,
            ]
        })
        .collect();
    p.line(pl(&spring), 2.4, 0xcfd4dd)
        .save()
        .at(cx + sw, -32.0 - h)
        .rot(sw * 1.6)
        .scale(close, close);
    p.fill(rr(-38.0, -27.0, 76.0, 28.0, 5.0), 0xf7f1e4).line(
        rr(-35.4, -24.4, 70.8, 22.8, 3.0),
        1.4,
        VL,
    );
    p.at(0.0, -12.6).word("jk :)", VD, 0.98, 2.7).restore();
}

fn crate_box(p: &mut Pen, t: f64, cx: f64) {
    let shake = if t > 8.0 && t < 8.75 {
        2.6 * (t * 60.0).sin() * prog(t, 8.0, 8.4)
    } else {
        0.0
    };
    let (lift, open) = if t < POP {
        (-1.5 * shake.abs(), 0.0)
    } else {
        (
            0.0,
            key(t, &[(8.95, 0.0), (9.1, 118.0), (11.3, 118.0), (11.6, 0.0)]),
        )
    };
    p.save()
        .at(cx + shake, 0.0)
        .fill(rr(-24.0, -36.0, 48.0, 36.0, 2.0), 0xa96f3d)
        .line(svg("M-24 -24H24M-24 -12H24"), 1.2, BD);
    p.fill(rr(-24.0, -36.0, 5.0, 36.0, 1.0), BL)
        .fill(rr(19.0, -36.0, 5.0, 36.0, 1.0), BD)
        .fill(rr(-19.0, -26.0, 38.0, 16.0, 2.0), 0xf0dfc0);
    p.save()
        .at(0.0, -17.4)
        .word("rm -rf", 0xb52f24, 0.45, 3.4)
        .restore();
    p.save()
        .at(24.0, -36.0 + lift)
        .rot(open)
        .fill(rr(-50.0, -5.0, 51.0, 6.0, 1.6), BL)
        .restore()
        .restore();
}

fn confetti(p: &mut Pen, t: f64, cx: f64) {
    let a = t - POP;
    if a <= 0.0 || a >= 1.5 {
        return;
    }
    p.loose(true);
    for i in 0..22 {
        let k = f64::from(i);
        let (sin, cos) = (-PI / 2.0 + (hash(k) - 0.5) * 1.3).sin_cos();
        let v = 55.0 + 65.0 * hash(k + 20.0);
        p.save().at(
            cx + cos * v * a,
            (-36.0 + sin * v * 1.25 * a + 105.0 * a * a).min(-2.0),
        );
        p.rot(500.0 * a * (hash(k + 3.0) - 0.5));
        let c = [0xffd977, VL, 0x7fd3c4, WHITE][i as usize % 4];
        p.fill_a(rr(-2.0, -1.2, 4.0, 2.4, 0.4), c, 1.0 - prog(a, 1.0, 1.5))
            .restore();
    }
    p.loose(false);
}

fn head(p: &mut Pen, t: f64, lean: f64, ducks: f64, laugh: f64) {
    let laughs = laugh > 0.0 || (t > 9.4 && t < 11.4);
    let cowers = ducks > 0.5;
    p.save()
        .at(1.0, -23.0)
        .rot(-lean * 0.4 + 5.0 * (t * 2.2).sin() - 8.0 * laugh);
    p.save()
        .at(-13.0, -15.0)
        .rot(-26.0 * ducks)
        .fill(svg("M2 -5C-10 -16 -22 -16 -28 -12C-22 -2 -10 5 3 5Z"), V);
    p.fill(svg("M0 -3C-9 -11 -17 -12 -22 -10.6C-17 -4 -9 1 0 2Z"), VL)
        .restore();
    p.save()
        .at(15.0, -15.0)
        .rot(26.0 * ducks)
        .fill(svg("M-2 -5C6 -15 14 -16 19 -13C16 -3 8 4 -3 5Z"), VD)
        .restore();
    p.fill(el(1.0, -14.0, 19.0, 17.0), V);
    p.fill(svg("M-9 -28C-10 -38 -4 -43 -7 -50C2 -47 4 -42 4 -39C7 -43 12 -44 16 -43C11 -38 12 -32 10 -28C4 -32 -3 -32 -9 -28Z"), H);
    p.fill(svg("M-10 -26L-15 -36L-4 -30Z"), HORN)
        .fill(svg("M13 -27L20 -35L19 -23Z"), HORN);
    let sly = t < 2.4 || (t > 4.6 && t < 6.8);
    let peeks = t > 8.75 && t < 9.4;
    for (e, w) in [(-3.0, 5.4), (11.0, 5.0)] {
        if (cowers || laughs) && !peeks {
            let shut = if cowers {
                mv(e - 4.0, -19.0).l(e + 3.0, -16.0).l(e - 4.0, -13.0)
            } else {
                mv(e - 4.0, -14.0).q(e, -21.0, e + 4.0, -14.0)
            };
            p.line(shut, 2.1, INK);
            continue;
        }
        p.fill(el(e, -16.0, w, 5.8), 0xffe98a)
            .fill(el(e + 1.4, -15.6, 1.7, 3.6), INK);
        if sly {
            let (a, b) = if e < 0.0 {
                (-19.6, -16.6)
            } else {
                (-16.6, -19.6)
            };
            p.fill(rr(e - w - 0.6, -23.0, 2.0 * w + 1.2, 5.6, 1.0), V)
                .line(pl(&[[e - 5.0, a], [e + 5.0, b]]), 1.9, H);
        }
    }
    if laughs {
        let (a, b) = (4.0 + 4.0 * laugh, 3.0 + 3.0 * laugh);
        p.fill(
            mv(-6.0, -8.0)
                .q(5.0, -5.0, 15.0, -8.0)
                .q(14.0, a, 4.0, a)
                .q(-5.0, b, -6.0, -8.0)
                .z(),
            MOUTH,
        );
        p.fill(
            svg("M-4 -7.4Q5 -4.6 13.4 -7.4L12.6 -4.6Q5 -2.4 -3.4 -4.6Z"),
            WHITE,
        );
        p.fill_a(
            el(-10.0, -10.0 + 8.0 * frac(t * 2.0), 1.8, 2.6),
            0x9adcf5,
            1.0 - frac(t * 2.0),
        );
    } else if cowers {
        p.line(svg("M-1 -4L2 -6L5 -4L8 -6L11 -4"), 1.8, MOUTH);
    } else {
        p.fill(svg("M-6 -7Q6 -2 15 -9Q13 2 4 1.4Q-4 1 -6 -7Z"), MOUTH);
        p.fill(
            svg("M-4 -5.8Q6 -1.8 13.6 -7.4L12.4 -4Q5 -0.4 -2.8 -3.4Z"),
            WHITE,
        );
        p.line(svg("M1 -4.4V-1.4M5.4 -4V-1M9.6 -5.2V-2.4"), 0.8, MOUTH);
    }
    p.restore();
}

pub(in crate::visitor) fn imp(t: f64, p: &mut Pen) {
    let arrives = t < 2.4;
    let out = ease(t, 11.7, 12.0) * 200.0 * prog(t, 11.7, 14.0).powf(1.25);
    let x = if arrives {
        lerp(70.0, -166.0, prog(t, 0.0, 2.4))
    } else {
        key(t, &[(2.7, -166.0), (4.3, -84.0), (11.7, -84.0)])
    } + out;
    let cx = if arrives { x - 45.0 } else { -211.0 } + (out - 14.0).max(0.0) * 1.42;
    let walks = arrives || (t > 2.7 && t < 4.3) || t > 11.7;
    let dir = if t < 3.5 {
        turn(t, 2.68, 0.2)
    } else if t < 11.0 {
        -turn(t, 4.4, 0.2)
    } else {
        turn(t, 11.62, 0.2)
    };
    let laugh = if t > 9.4 && t < 11.4 {
        bump(t, 9.4, 11.4).max(0.0).sqrt() * ((t - 9.4) * 12.0).sin().abs()
    } else {
        0.0
    };
    let press = key(t, &[(6.1, 0.0), (6.5, 1.0), (6.8, 1.0), (6.9, 0.0)]);
    let px = if x < -84.0 && t < 4.3 {
        x - 28.0
    } else {
        -112.0 + out
    };
    let py = -17.0
        * if t < 4.6 {
            1.0 - ease(t, 4.3, 4.6)
        } else {
            ease(t, 11.4, 11.65)
        };
    // The wire and the spark on it.
    let wire = |q: f64| {
        [
            lerp(cx + 23.0, px - 10.0, q),
            (lerp(-6.0, -5.0 + py, q) + 7.0 * (PI * q).sin()).min(-1.0),
        ]
    };
    if t > 2.7 {
        let run: Vec<P2> = (0..13).map(|i| wire(f64::from(i) / 12.0)).collect();
        p.loose(true).line(pl(&run), 1.8, 0xe0563f);
        if t > 6.9 && t < 8.05 {
            spark(p, t, wire(1.0 - prog(t, 6.95, 8.0)));
        }
        p.loose(false);
    }
    p.shadow(cx, 27.0, 0.0);
    sign(p, t, cx);
    crate_box(p, t, cx);
    confetti(p, t, cx);
    // The plunger.
    if t > 2.7 {
        let h = -23.0 - 13.0 * press;
        p.save()
            .at(px, py)
            .fill(rr(-10.0, -15.0, 20.0, 15.0, 2.0), 0xc9433a)
            .fill(rr(-10.0, -5.0, 20.0, 5.0, 1.5), 0x93291f);
        p.line(mv(0.0, -15.0).v(h).m(-8.0, h).h(8.0), 3.2, 0xddd5c8)
            .restore();
    }
    // The imp, drawn looking to the right.
    p.shadow(x, 18.0, 0.0).save().at(x, 0.0).scale(dir, 1.0);
    let u = x / 22.0;
    let bob = if walks {
        2.0 * (u * TAU).sin().abs()
    } else {
        0.0
    };
    let ducks = key(t, &[(6.9, 0.0), (7.15, 1.0), (8.8, 1.0), (9.1, 0.0)]);
    let hy = -19.0 - bob + 7.0 * ducks + 6.0 * bump(t, 6.75, 7.05) - 3.0 * laugh;
    let hurry = if arrives { 12.0 } else { 0.0 } + if t > 11.8 { 13.0 } else { 0.0 };
    let lean = hurry + 6.0 * ducks - 15.0 * laugh + 8.0 * bump(t, 6.7, 7.1);
    let tl = hy + (t * 5.0).sin() * 5.0;
    p.line(
        mv(-7.0, hy)
            .q(-24.0, hy + 8.0, -27.0, tl - 9.0)
            .q(-28.0, tl - 18.0, -21.0, tl - 20.0),
        3.4,
        VD,
    );
    p.fill(
        pg(&[[-24.0, tl - 25.0], [-13.0, tl - 23.0], [-20.0, tl - 14.0]]),
        VD,
    );
    for (hx, fx, c, half) in [(4.0, 5.0, VD, 0.5), (-4.0, -5.0, V, 0.0)] {
        let f = if walks {
            step(u + half, 18.0, 6.0)
        } else {
            [0.0; 2]
        };
        let fx = fx + f[0] * if dir < 0.0 { -1.0 } else { 1.0 };
        p.line(pl(&[[hx, hy], [fx, -4.0 + f[1]]]), 6.4, c)
            .fill(el(fx + 2.6, -2.8 + f[1], 6.6, 3.2), c);
    }
    p.save().at(0.0, hy).rot(lean);
    let sh = [0.0, -19.0];
    let rub = if t > 5.0 && t < 6.1 {
        bump(t, 5.0, 6.1).max(0.0).powf(0.4)
    } else {
        0.0
    };
    let on_plunger = key(
        t,
        &[(4.6, 0.0), (6.0, 0.0), (6.2, 1.0), (6.95, 1.0), (7.1, 0.0)],
    );
    let push = if arrives { 1.0 } else { 0.0 };
    let grip = [(px - x) * dir.signum(), py - 24.0 - 13.0 * press - hy];
    let carry = if t > 2.7 && t < 4.6 {
        1.0 - ease(t, 4.4, 4.6)
    } else {
        ease(t, 11.4, 11.6)
    } * if dir > 0.0 { 1.0 } else { 0.0 };
    let laughs = if t > 9.4 && t < 11.4 { 1.0 } else { 0.0 };
    let points = laughs * ease(t, 9.4, 9.6) * (1.0 - ease(t, 11.1, 11.4));
    let wring = 2.4 * (t * 22.0).sin();
    let hand = |start: P2, moves: [(P2, f64); 6]| {
        moves.into_iter().fold(start, |h, (to, q)| mix(h, to, q))
    };
    let a = hand(
        [15.0, -7.0],
        [
            ([27.0, -20.0], push),
            ([-26.0, -14.0], carry),
            ([12.0 + wring, -13.0], rub),
            (grip, on_plunger),
            ([15.0, -40.0], ducks),
            ([31.0, -27.0], points),
        ],
    );
    let b = hand(
        [10.0, -5.0],
        [
            ([27.0, -14.0], push),
            ([-26.0, -10.0], carry),
            ([13.0 - wring, -9.0], rub),
            (grip, on_plunger),
            ([-13.0, -40.0], ducks),
            ([5.0, -4.0], laughs),
        ],
    );
    let arm = |p: &mut Pen, h: P2, c: u32, bend: f64| {
        let len = ((h[0] - sh[0]).hypot(h[1] - sh[1]) * 0.54).max(10.0);
        p.line(pl(&[sh, joint(sh, h, len, len, bend), h]), 5.6, c)
            .fill(ci(h[0], h[1], 3.9), c);
    };
    // Covering his ears both arms are in front.
    if ducks < 0.4 {
        arm(p, b, VD, 1.0);
    }
    p.fill(
        svg("M-10 3C-13 -10 -10 -24 0 -24C10 -24 13 -10 10 3C6 7 -6 7 -10 3Z"),
        V,
    )
    .fill(el(3.0, -6.0, 6.4, 8.4), VL);
    head(p, t, lean, ducks, laugh);
    if ducks >= 0.4 {
        arm(p, b, VD, -1.0);
    }
    arm(p, a, V, if ducks > 0.4 { 1.0 } else { -1.0 });
    p.restore().restore();
}
