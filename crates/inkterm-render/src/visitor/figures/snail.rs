//! The snail with the progress bar: it gets to 99%, falls asleep there and wakes up, the bar goes
//! back to 1%; it sticks out its tongue and is suddenly very fast.

use super::*;

const B: u32 = 0xe6b97e;
const BD: u32 = 0xc08f52;
const PALE: u32 = 0xf4ead9;

/// The bar on its post, unmirrored whichever way the snail looks.
fn bar(p: &mut Pen, t: f64, wave: f64, go: f64, dir: f64) {
    const STEPS: [(f64, f64); 8] = [
        (0.0, 7.0),
        (0.9, 23.0),
        (1.6, 42.0),
        (2.4, 68.0),
        (3.0, 85.0),
        (3.6, 97.0),
        (4.3, 98.0),
        (4.9, 99.0),
    ];
    let back = ease(t, 9.25, 9.7);
    let n = if back > 0.0 {
        lerp(99.0, 1.0, back).round()
    } else {
        STEPS.iter().rev().find(|s| t >= s.0).map_or(7.0, |s| s.1)
    };
    let rattle = 5.0 * ((t - 8.8) * 20.0).sin() * bump(t, 8.8, 9.3);
    p.save()
        .at(11.0, -46.0)
        .rot(3.0 * wave + rattle - 14.0 * (go * 4.0).clamp(0.0, 1.0));
    p.line(svg("M0 0V-20"), 3.4, 0x8b6239).save().at(0.0, -30.0);
    if dir < 0.0 {
        p.scale(-1.0, 1.0);
    }
    let c = if n > 98.5 {
        0xf0b13c
    } else if n < 5.0 {
        0xe0523f
    } else {
        0x5fbf6e
    };
    p.fill(rr(-46.0, -9.0, 92.0, 18.0, 6.0), 0x2a2622).line(
        rr(-46.0, -9.0, 92.0, 18.0, 6.0),
        1.8,
        0xf2e6d3,
    );
    p.fill(rr(-42.0, -5.0, (84.0 * n / 100.0).max(3.0), 10.0, 3.0), c);
    p.at(0.0, -21.0)
        .fill(rr(-24.0, -11.0, 48.0, 21.0, 5.0), 0xf7f1e4);
    p.word(
        &format!("{n:.0}%"),
        if back > 0.5 { 0xcf4634 } else { 0x3a2c28 },
        0.9,
        2.5,
    )
    .restore()
    .restore();
}

pub(in crate::visitor) fn snail(t: f64, p: &mut Pen) {
    let go = (t - 11.75).max(0.0);
    let (crawl, wave) = if t < 4.8 {
        (prog(t, 0.0, 4.8), (t * 7.0).sin())
    } else {
        (1.0, 0.0)
    };
    let x = lerp(62.0, -152.0, crawl) + 2.0 * wave + 760.0 * go * go - 12.0 * bump(t, 11.3, 11.85);
    let dir = -turn(t, 11.1, 0.3);
    let sleep = key(t, &[(6.3, 0.0), (7.1, 1.0), (8.7, 1.0), (8.85, 0.0)]);
    let jump = 11.0 * bump(t, 8.75, 9.05);
    let teases = t > 9.95 && t < 11.0;
    let giggle = if teases {
        bump(t, 9.95, 11.0) * ((t - 9.95) * 14.0).sin().abs()
    } else {
        0.0
    };
    let crouch = bump(t, 11.3, 11.9);
    // The dust of the start.
    if go > 0.0 {
        p.loose(true);
        for i in 0..16 {
            let k = f64::from(i);
            let a = go - k * 0.018;
            if !(0.0..=0.85).contains(&a) {
                continue;
            }
            let v = if i < 7 {
                -44.0
            } else {
                330.0 * k * 0.018 * 2.0
            };
            let y = (-7.0 - 26.0 * hash(k + 4.0) * a).min(-3.0);
            p.fill_a(
                ci(-150.0 - 20.0 * hash(k) + v * a - k * 1.5, y, 4.0 + 14.0 * a),
                if i % 2 == 1 { 0xd8d0c6 } else { 0xb9b0a6 },
                0.65 * (1.0 - a / 0.85),
            );
        }
        if x < 30.0 {
            for i in 0..4 {
                let y = -10.0 - f64::from(i) * 15.0;
                p.line_a(
                    pl(&[[x - 60.0, y], [x - 78.0 - 100.0 * go, y]]),
                    2.0,
                    PALE,
                    0.55,
                );
            }
        }
        p.loose(false);
    }
    let stretch = 1.0 + 0.05 * wave + 0.1 * crouch + 0.16 * (go * 5.0).clamp(0.0, 1.0);
    p.shadow(x, 44.0, jump)
        .save()
        .at(x, -jump)
        .scale(dir * stretch, 1.0 - 0.05 * wave - 0.14 * crouch)
        .rot(giggle * 2.0);
    bar(p, t, wave, go, dir);
    // The body, the neck and the shell.
    let (hx, hy) = (
        lerp(-42.0, -52.0, sleep),
        lerp(-32.0, -11.0, sleep) - 2.0 * giggle,
    );
    let body = mv(58.0, 0.0)
        .c([46.0, -3.0], [40.0, -10.0], [26.0, -13.0])
        .l(-18.0, -13.0);
    let body = body
        .c([-26.0, -13.0], [-28.0, -20.0], [hx + 9.0, hy - 6.0])
        .l(hx - 7.0, hy + 8.0);
    p.fill(body.c([hx, -6.0], [-46.0, -3.0], [-48.0, 0.0]).z(), B)
        .line(svg("M-46 -1.6H52"), 3.0, BD);
    let breath = 1.0 + 0.025 * (t * 2.6).sin() * sleep;
    p.save()
        .at(11.0, -29.0)
        .scale(breath, breath)
        .fill(el(0.0, 0.0, 25.0, 24.0), 0xb4563f);
    p.fill(
        svg("M-24.6 5C-20 20 -8 24 0 24C14 24 25 13 25 0C20 13 10 17 0 17C-10 17 -18 13 -24.6 5Z"),
        0x86392b,
    );
    p.line(
        svg("M0 1Q-5 1 -5 -4Q-5 -10 2 -10Q11 -10 11 0Q11 11 -1 11Q-15 11 -15 -2Q-14 -17 3 -18"),
        3.2,
        0xdc8264,
    )
    .restore();
    // The eyes on their stalks and the face.
    let look = key(
        t,
        &[
            (4.9, 0.0),
            (5.1, 1.0),
            (5.6, 1.0),
            (5.8, 0.0),
            (9.2, 0.0),
            (9.35, 1.0),
            (9.75, 1.0),
            (9.95, 0.0),
        ],
    );
    let pop = bump(t, 8.75, 9.15);
    p.fill(el(hx, hy, 12.5, 11.0), B);
    for s in [0.0, 1.0] {
        let ex = hx - 6.0 + 13.0 * s + 2.0 * (t * 3.0 + s).sin() + 3.0 * look;
        let ey = hy - 26.0 - 5.0 * pop + 15.0 * sleep - 3.0 * giggle;
        p.line(
            mv(hx - 4.0 + 8.0 * s, hy - 6.0).q(hx - 6.0 + 11.0 * s, f64::midpoint(hy, ey), ex, ey),
            3.6,
            B,
        );
        let lid = |a: f64, b: f64| mv(ex - 3.6, ey + a).q(ex, ey + b, ex + 3.6, ey + a);
        if giggle > 0.02 {
            p.fill(ci(ex, ey, 6.4), BD).line(lid(1.0, -4.0), 1.6, INK);
        } else if sleep > 0.5 {
            p.fill(ci(ex, ey, 6.4), BD).line(lid(0.0, 3.0), 1.6, INK);
        } else {
            p.fill(ci(ex, ey, 6.4 + pop), WHITE).fill(
                ci(ex + lerp(-2.0, 2.6, look), ey - 2.6 * look, 3.0 - pop),
                INK,
            );
        }
    }
    if teases {
        p.fill(
            rr(hx - 8.6, hy + 2.0, 6.6, 8.0 + 3.0 * giggle, 3.2),
            0xf0637a,
        );
    }
    let mouth = if sleep > 0.5 { 2.4 } else { 6.0 };
    p.line(
        mv(hx - 10.0, hy + 1.0).q(hx - 5.0, hy + mouth, hx + 2.0, hy + 2.0),
        1.7,
        0x7a4a22,
    );
    p.fill_a(el(hx + 5.0, hy + 3.0, 2.8, 2.0), 0xee8f77, 0.8)
        .restore();
    if t > 6.9 && t < 8.75 {
        p.loose(true);
        for i in 0..3 {
            let a = frac((t - 6.9) * 0.62 + f64::from(i) / 3.0);
            if t - 6.9 >= a / 0.62 {
                let at = [
                    x - 62.0 - 14.0 * a + 4.0 * (a * 8.0).sin(),
                    -26.0 - 46.0 * a,
                ];
                p.glyph(
                    'z',
                    at,
                    10.0 * (a * 6.0).sin(),
                    PALE,
                    (PI * a).sin(),
                    0.55 + 0.5 * a,
                );
            }
        }
    }
}
