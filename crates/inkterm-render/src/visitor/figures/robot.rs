//! The sweeper robot: "error" drops on the floor, he rolls in, scans it, swallows the letters,
//! shakes, prints an "ok" slip and rolls off.

use super::*;

const M: u32 = 0x7fb7b0;
const MD: u32 = 0x5a938d;
const ML: u32 = 0xa9d6cf;
const DK: u32 = 0x23302f;
const SC: u32 = 0x11201f;
const RIM: u32 = 0x4a5d5b;
const GN: u32 = 0x7dffc4;
const RD: u32 = 0xff7b6b;
const GOLD: u32 = 0xe6b53d;

/// The letters fall, bounce and fly into the nozzle of the robot at `x`.
fn letters(p: &mut Pen, t: f64, x: f64) {
    p.loose(true);
    for (i, g) in "error".chars().enumerate() {
        let k = i as f64;
        let a = t - (0.3 + k * 0.16);
        let take = 5.9 + (4.0 - k) * 0.42;
        let q = prog(t, take, take + 0.28);
        if a < 0.0 || q >= 1.0 {
            continue;
        }
        let spin = (hash(k + 5.0) - 0.5) * (50.0 + 190.0 * (1.0 - (a / 0.48).min(1.0)));
        let y = if a > 0.48 {
            -8.0 - 14.0 * bump(a, 0.48, 0.8).max(0.0)
        } else {
            -150.0 + 616.0 * a * a
        };
        let at = [
            lerp(-236.0 + k * 15.0, x - 27.0, q * q),
            lerp(y.min(-8.0), -17.0, q) - 8.0 * (PI * q).sin(),
        ];
        p.glyph(
            g,
            at,
            spin + 200.0 * q,
            0xff9486,
            prog(a, 0.0, 0.12),
            1.25 * (1.0 - 0.55 * q),
        );
    }
    p.loose(false);
}

fn body(p: &mut Pen, t: f64, puff: f64, done: bool) {
    p.save().scale(1.0 + 0.07 * puff, 1.0 + 0.05 * puff);
    p.fill(rr(-22.0, -40.0, 44.0, 41.0, 9.0), M)
        .fill(rr(-22.0, -8.0, 44.0, 9.0, 4.0), MD);
    p.fill_a(rr(13.0, -34.0, 5.4, 20.0, 2.4), ML, 0.8)
        .fill(rr(-16.0, -32.0, 25.0, 18.0, 4.0), SC);
    for i in 0..5 {
        let k = f64::from(i);
        let c = if done {
            GN
        } else if t > 5.9 + k * 0.42 + 0.28 {
            RD
        } else {
            0x2b413f
        };
        p.fill(rr(-13.0 + k * 4.1, -28.0, 2.8, 11.0, 1.0), c);
    }
    // The slip.
    let out = key(t, &[(9.8, 0.0), (10.7, 1.0)]);
    let fall = (t - 11.1).max(0.0);
    if out > 0.0 && t < 11.65 {
        p.save()
            .at(-12.6 - 40.0 * fall, -11.0 + (60.0 * fall * fall).min(7.0))
            .rot(-60.0 * fall);
        p.opacity(1.0 - prog(t, 11.4, 11.65))
            .fill(rr(-7.0, 0.0, 20.0, 23.0 * out, 1.0), 0xf6efe2);
        if out > 0.8 {
            p.glyph('o', [-1.6, 12.0], 0.0, 0x1f7a4d, 1.0, 0.62).glyph(
                'k',
                [7.2, 12.0],
                0.0,
                0x1f7a4d,
                1.0,
                0.62,
            );
        }
        p.restore().fill(rr(-21.4, -13.0, 23.0, 3.0, 1.4), DK);
    }
    p.restore();
}

pub(in crate::visitor) fn robot(t: f64, p: &mut Pen) {
    let x = if t > 12.0 {
        -186.0 + 52.0 * (t - 12.0).powf(1.5)
    } else {
        key(
            t,
            &[
                (1.7, 58.0),
                (3.7, -118.0),
                (5.3, -118.0),
                (5.6, -121.0),
                (8.0, -186.0),
                (8.7, -186.0),
                (11.9, -186.0),
            ],
        )
    };
    let dir = turn(t, 11.8, 0.26);
    let side = dir.signum();
    let v = if t > 12.0 {
        1.0
    } else if t < 1.7 {
        0.0
    } else if t < 3.7 {
        -bump(t, 1.7, 3.7)
    } else if t > 5.3 && t < 8.0 {
        -0.5 * bump(t, 5.4, 8.0)
    } else {
        0.0
    };
    letters(p, t, x);
    if t < 1.6 {
        return;
    }
    let shakes = t > 8.3 && t < 9.7;
    let puff = if shakes { bump(t, 8.3, 9.7) } else { 0.0 };
    p.shadow(x, 31.0, 0.0);
    let scan = if t > 4.0 && t < 5.4 {
        bump(t, 4.0, 5.4)
    } else {
        0.0
    };
    let sweep = (t - 4.0) * 6.5;
    if scan > 0.0 {
        let s = lerp(-172.0, -238.0, 0.5 - 0.5 * sweep.cos());
        let k = (scan * 2.0).min(1.0);
        p.loose(true).fill_a(
            pg(&[[x - 18.0, -74.0], [s - 9.0, -1.0], [s + 11.0, -1.0]]),
            GN,
            0.2 * k,
        );
        p.line_a(pl(&[[s - 9.0, -1.4], [s + 11.0, -1.4]]), 1.8, GN, 0.8 * k)
            .loose(false);
    }
    p.save()
        .at(x + 1.8 * (t * 60.0).sin() * puff, 0.0)
        .scale(-dir, 1.0);
    // The track.
    p.fill(rr(-27.0, -19.0, 54.0, 19.0, 9.5), DK);
    for w in [-17.0, 0.0, 17.0] {
        p.fill(ci(w, -9.5, 6.6), RIM)
            .fill(ci(w, -9.5, 2.2), ML)
            .save()
            .at(w, -9.5)
            .rot(x * 57.3 / 6.6 * -side);
        p.line(svg("M-5 0H5"), 1.2, DK).restore();
    }
    for i in 0..9 {
        let q = frac((f64::from(i) * 6.0 + x * side) / 54.0) * 54.0 - 27.0;
        if q.abs() < 21.0 {
            p.line(pl(&[[q, -0.6], [q + 2.4, -0.6]]), 1.6, RIM);
        }
    }
    p.at(0.0, -19.0 + v.abs() * 1.1 * (t * 34.0).sin())
        .rot(v * side * 5.0);
    // The hose and its nozzle.
    let nz = key(t, &[(5.2, 0.0), (5.7, 1.0), (8.0, 1.0), (8.4, 0.0)]);
    let (nx, ny) = (lerp(-28.0, -35.0, nz), lerp(-12.0, 9.0, nz));
    p.line(
        mv(-18.0, -22.0).c([-34.0, -26.0], [-36.0, ny - 18.0], [nx + 2.0, ny]),
        6.4,
        MD,
    );
    p.save()
        .at(nx + 2.0, ny)
        .rot(lerp(-20.0, 6.0, nz))
        .fill(svg("M-3 -4H4L7 6H-11Z"), DK);
    p.fill(rr(-11.6, 5.0, 19.4, 3.4, 1.5), GOLD).restore();
    let done = t > 9.7;
    body(p, t, puff, done);
    // The neck and the head.
    let hy = key(
        t,
        &[
            (3.7, 0.0),
            (4.0, -5.0),
            (5.3, -5.0),
            (5.6, 2.0),
            (8.0, 2.0),
            (8.4, 0.0),
            (9.7, 0.0),
            (9.95, -6.0),
            (10.3, 0.0),
        ],
    );
    let tilt = key(
        t,
        &[
            (3.7, 0.0),
            (4.1, 9.0),
            (5.3, 9.0),
            (5.7, 14.0),
            (8.0, 14.0),
            (8.4, 0.0),
            (10.6, 0.0),
            (10.9, -7.0),
            (11.5, 0.0),
        ],
    );
    p.line(pl(&[[0.0, -40.0], [-1.0, -49.0 + hy]]), 6.0, MD)
        .line(svg("M-3 -44L2 -44"), 1.4, DK);
    p.save()
        .at(-1.0, -48.0 + hy)
        .rot(-tilt)
        .fill(rr(-21.0, -30.0, 40.0, 31.0, 9.0), M)
        .fill(rr(-21.0, -4.0, 40.0, 5.0, 2.5), MD);
    p.fill(rr(18.0, -20.0, 5.0, 11.0, 2.0), GOLD)
        .fill(rr(-18.0, -26.0, 32.0, 21.0, 6.0), SC);
    let sp = 2.0 + (t * 9.0).sin();
    let lamp = if shakes {
        if frac(t * 6.0) < 0.5 { RD } else { 0x5a2a26 }
    } else if done {
        GN
    } else {
        GOLD
    };
    p.line(pl(&[[2.0, -30.0], [sp, -40.0]]), 1.8, MD)
        .fill(ci(sp, -41.5, 3.0), lamp);
    let happy = done && t < 11.7;
    if shakes {
        p.line(svg("M-14 -20L-8 -16L-14 -12M8 -20L2 -16L8 -12"), 2.3, RD);
    } else if happy {
        p.line(
            svg("M-14.5 -14Q-11 -20.5 -7.5 -14M1.5 -14Q5 -20.5 8.5 -14"),
            2.4,
            GN,
        );
    } else {
        let lid = if frac(t / 2.3) > 0.94 { 0.15 } else { 1.0 };
        let look = if scan > 0.0 { 1.6 * sweep.sin() } else { 0.0 };
        for e in [-13.6, 2.2] {
            p.fill(rr(e + look, -15.8 - 4.6 * lid, 5.4, 9.2 * lid, 2.0), GN);
        }
    }
    if happy {
        p.line(svg("M-5.4 -11.4Q-3 -8.6 -0.6 -11.4"), 1.6, GN);
    }
    p.restore().restore();
    // Steam while he digests.
    p.loose(true);
    for i in 0..9 {
        let a = t - 8.6 - f64::from(i) * 0.13;
        if (0.0..=1.2).contains(&a) {
            let s = if i % 2 == 1 { 1.0 } else { -1.0 };
            p.fill_a(
                ci(x + s * (15.0 + 12.0 * a), -98.0 - 34.0 * a, 2.6 + 7.0 * a),
                0xdfe9e7,
                0.45 * (1.0 - a / 1.2),
            );
        }
    }
}
