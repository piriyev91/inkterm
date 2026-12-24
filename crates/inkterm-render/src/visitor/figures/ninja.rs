//! The ninja: a bug crawls in, he comes down on a rope, flips to the floor, the third star gets
//! the bug, he bows and is gone in smoke. What he leaves is a log.

use super::*;

const C: u32 = 0x465182;
const D: u32 = 0x333c64;
const DD: u32 = 0x262d4c;
const L: u32 = 0x5d69a0;
const R: u32 = 0xdc4a3d;
const RD: u32 = 0xa93429;
const SPOT: u32 = 0x4a1c22;
const BARK: u32 = 0x8a5a34;
const GLOW: u32 = 0xffe0ac;
/// The bug is hit; he is gone (s).
const HIT: f64 = 6.62;
const GONE: f64 = 9.65;
/// When he throws a star.
const THROWS: [f64; 3] = [5.5, 5.86, 6.3];

fn bug(p: &mut Pen, t: f64) {
    if t >= HIT {
        let a = t - HIT;
        if a < 1.1 {
            p.loose(true);
            for i in 0..16 {
                let k = f64::from(i);
                let (q, s) = (k / 16.0 * TAU, 3.4 * (1.0 - a / 1.1));
                let x = -216.0 + q.cos() * (12.0 + 55.0 * hash(k)) * a.sqrt() - s / 2.0;
                let y =
                    (-8.0 + q.sin() * 30.0 * a.sqrt() - 10.0 * a + 26.0 * a * a - s / 2.0).min(-s);
                p.fill_a(
                    rr(x, y, s, s, 0.2),
                    if i % 3 == 0 { 0xffd977 } else { 0xff7b6b },
                    1.0 - a / 1.1,
                );
            }
            p.loose(false);
        }
        return;
    }
    let x = if t < 3.2 {
        lerp(24.0, -196.0, prog(t, 0.0, 3.2))
    } else {
        key(t, &[(4.9, -196.0), (5.35, -216.0), (6.0, -216.0)])
    };
    let dodge = 15.0 * bump(t, 5.72, 6.02) + 17.0 * bump(t, 6.08, 6.42);
    let runs = t < 3.2 || (t > 4.9 && t < 5.35);
    p.loose(true)
        .fill_a(el(x, 0.3, 11.0, 2.0), 0, 0.28)
        .loose(false)
        .save()
        .at(x, -dodge);
    p.scale(if t > 4.45 { turn(t, 4.6, 0.2) } else { -1.0 }, 1.0);
    for i in 0..3 {
        for s in [0.0, 1.0] {
            let k = f64::from(i);
            let w = if runs {
                3.0 * (t * 38.0 + k * 2.0 + s * PI).sin()
            } else if dodge > 0.0 {
                3.0
            } else {
                0.0
            };
            p.line(
                pl(&[
                    [-6.0 + k * 6.0, -6.0],
                    [-8.0 + k * 7.0 + w, -3.0],
                    [-9.0 + k * 7.6 + w, 0.0],
                ]),
                1.5,
                0x3f1f22,
            );
        }
    }
    p.fill(svg("M-12 -5C-12 -16 9 -17 10 -5Q0 -1.4 -12 -5Z"), 0xd9503f)
        .line(svg("M-1.6 -13.6Q-1 -8 -2 -3.6"), 1.2, 0x7c2430);
    p.fill(ci(-7.0, -8.0, 1.8), SPOT)
        .fill(ci(3.0, -8.6, 1.8), SPOT)
        .fill(ci(-3.0, -11.0, 1.3), SPOT);
    p.fill(el(11.4, -7.0, 5.0, 4.7), SPOT).line(
        svg("M13 -11Q15 -15 18 -15.6M10.6 -11.4Q11 -16 13.4 -18"),
        1.1,
        SPOT,
    );
    p.fill(ci(13.0, -8.0, if t > 4.4 { 2.2 } else { 1.6 }), WHITE)
        .fill(ci(13.6, -8.0, 0.9), INK)
        .restore();
}

fn stars(p: &mut Pen, t: f64) {
    p.loose(true);
    for (i, from) in THROWS.into_iter().enumerate() {
        let k = i as f64;
        let a = prog(t, from, from + 0.3);
        let last = i == 2;
        if t < from || (last && a >= 1.0) || t > 9.6 {
            continue;
        }
        let to = if last {
            [-214.0, -9.0]
        } else {
            [-222.0 - 14.0 * k, -4.0]
        };
        let at = mix([-158.0, -46.0], to, a);
        p.save()
            .at(at[0], at[1])
            .rot(if a < 1.0 { t * 1500.0 } else { 25.0 + 40.0 * k });
        for _ in 0..4 {
            p.rot(90.0).fill(svg("M-2.2 -1L0 -8.4L2.2 -1Z"), 0xe4e9f2);
        }
        p.fill(ci(0.0, 0.0, 2.6), 0xaab3c4)
            .fill(ci(0.0, 0.0, 1.0), 0x3a4258)
            .restore();
    }
    p.loose(false);
}

/// The rope from above down to `y`; on a tall sheet its upper end fades out in the air.
fn rope(p: &mut Pen, y: f64, a: f64) {
    const X: f64 = -140.0;
    const TOP: f64 = -520.0;
    const C: u32 = 0xcdb88e;
    p.loose(true);
    if p.sky >= TOP {
        p.line_a(pl(&[[X, TOP], [X, y]]), 2.0, C, a);
    } else {
        let step = 20.0;
        for i in 0..6 {
            let k = f64::from(i);
            let from = TOP + k * step;
            p.fill_a(
                pg(&[
                    [X - 1.0, from],
                    [X + 1.0, from],
                    [X + 1.0, from + step],
                    [X - 1.0, from + step],
                ]),
                C,
                a * (k + 0.5) / 6.0,
            );
        }
        p.line_a(pl(&[[X, TOP + 6.0 * step + 1.0], [X, y]]), 2.0, C, a);
    }
    p.loose(false);
}

fn arm(p: &mut Pen, sx: f64, h: P2, bend: f64, c: u32, c2: u32) {
    let a = [sx, -27.0];
    let len = ((h[0] - a[0]).hypot(h[1] - a[1]) * 0.56 + 1.0).min(13.5);
    let k = joint(a, h, len, len, bend);
    p.line(pl(&[a, k]), 8.4, c).line(pl(&[k, h]), 7.0, c).line(
        pl(&[mix(k, h, 0.35), mix(k, h, 0.75)]),
        7.4,
        c2,
    );
    p.fill(ci(h[0], h[1], 3.7), SKIN);
}

fn head(p: &mut Pen, t: f64, bow: f64) {
    let nod = key(
        t,
        &[
            (3.6, 0.0),
            (3.9, -8.0),
            (4.5, 0.0),
            (6.9, 0.0),
            (7.2, 6.0),
            (7.5, 0.0),
        ],
    );
    p.save()
        .at(0.0, -33.0)
        .rot(nod - 6.0 * bow)
        .fill(rr(-6.0, -3.0, 12.0, 6.0, 3.0), R)
        .fill(el(0.0, -13.0, 14.6, 13.6), C);
    p.fill(
        svg("M-14 -16Q-13 -19 0 -19.4Q12 -19 13 -16.4V-12Q12 -8.6 0 -8.4Q-13 -8.4 -14 -12Z"),
        SKIN,
    );
    p.fill(
        svg("M-14.6 -17.6Q0 -23.6 14.6 -17.6V-21Q0 -27.6 -13 -21.6Z"),
        R,
    );
    p.fill(svg("M13.4 -20L24 -25L21 -18.6L25 -14L13.6 -17.4Z"), RD)
        .fill(rr(-7.6, -24.6, 10.0, 5.6, 1.4), 0xcfd6e2);
    let narrow = t > 3.7 && t < 6.7;
    let lid = if frac(t / 2.9) > 0.95 || bow > 0.5 {
        0.1
    } else if narrow {
        0.62
    } else {
        1.0
    };
    for e in [-7.0, 2.6] {
        p.fill(el(e, -13.4, 3.0, 3.4 * lid), WHITE)
            .fill(el(e - 0.9, -13.4, 1.7, 2.5 * lid), INK);
    }
    p.line(
        svg(if narrow {
            "M-10.6 -17.6L-4.4 -16M6 -17.6L0 -16"
        } else {
            "M-10 -17.4H-4.6M0 -17.4H5.6"
        }),
        1.7,
        INK,
    )
    .restore();
}

/// Hanging head down until 4.1, a flip until 4.6, then on his feet.
fn fighter(p: &mut Pen, t: f64) {
    let hang = t < 4.1;
    let f = prog(t, 4.1, 4.62);
    let x = lerp(-140.0, -146.0, f);
    let land = key(
        t,
        &[
            (4.55, 0.0),
            (4.7, 1.0),
            (5.1, 0.5),
            (6.7, 0.5),
            (7.2, 0.0),
            (9.2, 0.0),
            (9.5, 0.7),
        ],
    );
    let st = ease(t, 4.3, 4.65);
    let hy = if hang {
        lerp(-250.0, -108.0, ease(t, 2.4, 3.6)) + 1.6 * (t * 2.6).sin()
    } else if f < 1.0 {
        lerp(-108.0, -30.0, f * f) - 20.0 * (PI * f).sin() * (1.0 - f)
    } else {
        -30.0 + 13.0 * land
    };
    if t < 4.5 {
        rope(
            p,
            hy - 26.0 - if t > 4.1 { 80.0 * (t - 4.1) } else { 0.0 },
            1.0 - prog(t, 4.2, 4.5),
        );
    }
    p.shadow(x, 18.0, (-hy - 34.0).max(0.0));
    let bow = key(t, &[(7.5, 0.0), (8.0, 1.0), (8.7, 1.0), (9.1, 0.0)]);
    let w = (t * 7.0).sin();
    p.save().at(x, hy).rot(if hang {
        180.0 + 3.0 * (t * 1.9).sin()
    } else {
        180.0 + 180.0 * ease(t, 4.1, 4.62)
    });
    let spread = 6.0 + 7.0 * land;
    let leg = |p: &mut Pen, hx: f64, sg: f64, c: u32, c2: u32| {
        let right = sg > 0.0;
        let tucked = [
            sg * 4.0 + if right { -2.0 } else { 6.0 },
            if right { 26.0 } else { 13.0 },
        ];
        let foot = mix(tucked, [sg * spread, -hy - 4.0], st);
        let a = [hx, 0.0];
        let len = ((foot[0] - a[0]).hypot(foot[1]) * 0.6 + 1.0).min(15.0);
        let k = joint(
            a,
            foot,
            len,
            len,
            if right && st > 0.5 { -1.0 } else { 1.0 },
        );
        p.line(pl(&[a, k]), 10.6, c).line(pl(&[k, foot]), 8.2, c);
        p.line(pl(&[mix(k, foot, 0.45), mix(k, foot, 0.8)]), 8.6, c2)
            .fill(el(foot[0] - 2.4, foot[1] + 1.0, 7.0, 3.2), D);
    };
    leg(p, 4.0, 1.0, D, DD);
    leg(p, -4.0, -1.0, C, L);
    p.rot(-7.0 * land * st - 34.0 * bow);
    let throw = THROWS
        .iter()
        .filter(|q| t > *q - 0.16 && t < *q + 0.2)
        .map(|q| bump(t, q - 0.16, q + 0.2))
        .fold(0.0, f64::max);
    // The sword on his back and the tails of the scarf.
    p.save()
        .at(6.0, -22.0)
        .rot(40.0)
        .fill(rr(-2.2, -26.0, 4.4, 40.0, 1.6), 0x22273d);
    p.fill(rr(-4.4, -14.0, 8.8, 2.6, 1.0), 0xe2b03e)
        .line(svg("M0 -25V-16"), 1.4, R)
        .restore();
    let (up, s0) = if hang { (1.0, -1.0) } else { (0.0, 1.0) };
    let long = [
        [4.0, -31.0],
        [15.0, -33.0 + w * 2.0],
        [24.0, -28.0 - w * 5.0 - 14.0 * up],
        [37.0, -31.0 + w * 6.0 * s0 - 22.0 * up],
    ];
    let short = [
        [4.0, -30.0],
        [13.0, -27.0],
        [22.0, -21.0 + w * 4.0],
        [32.0, -21.0 + w * 5.0 - 16.0 * up],
    ];
    p.fill(
        band(&long, 3.4, 2.4, |q| 2.4 * (q * 7.0 - t * 9.0).sin() * q),
        RD,
    );
    p.fill(
        band(&short, 3.2, 2.0, |q| {
            2.0 * (q * 6.0 - t * 9.0 + 1.0).sin() * q
        }),
        R,
    );
    let pray = key(t, &[(7.2, 0.0), (7.5, 1.0), (8.8, 1.0), (9.1, 0.0)]);
    let bomb = key(t, &[(9.1, 0.0), (9.4, 1.0), (9.62, -0.4)]);
    let fold = if hang { 1.0 } else { 1.0 - f };
    let far = mix(
        mix([15.0, -10.0], [-3.0, -19.0], fold),
        [-11.0, -20.0],
        pray,
    );
    let far = mix(far, [13.0, -34.0], land * 0.6 * st * (1.0 - pray));
    let near = mix(mix([-13.0, -9.0], [5.0, -17.0], fold), [-12.0, -19.0], pray);
    let near = mix(near, [-26.0, -30.0], throw);
    let near = mix(
        near,
        if bomb < 0.0 {
            [-18.0, -2.0]
        } else {
            [-15.0, -46.0]
        },
        bomb.abs(),
    );
    arm(p, 7.0, far, -1.0, D, DD);
    p.fill(
        svg("M-9.4 2C-11 -10 -13 -22 -10.4 -30Q0 -35 10.4 -30C13 -22 11 -10 9.4 2Q0 5 -9.4 2Z"),
        C,
    );
    p.line(svg("M-8 -31L4 -14M8 -31L-6 -12"), 2.2, D)
        .fill(rr(-10.2, -6.0, 20.4, 6.0, 2.0), R);
    p.fill(svg("M5 -1L9 8L4 8L2 -1Z"), RD);
    head(p, t, bow);
    arm(p, -7.0, near, 1.0, C, L);
    p.restore();
}

/// The log he leaves: it drops, rocks and rolls out.
fn log(p: &mut Pen, t: f64) {
    let a = t - GONE;
    let out = (t - 11.2).max(0.0);
    let x = -146.0 + 34.0 * out * out + 8.0 * out;
    let (y, deg) = if a < 0.32 {
        (-46.0 * (1.0 - (a / 0.32).powi(2)), 25.0 * (1.0 - a / 0.32))
    } else {
        (
            -8.0 * bump(a, 0.32, 0.6).max(0.0),
            6.0 * ((a - 0.32) * 11.0).sin() * (-(a - 0.32) * 2.6).exp(),
        )
    };
    p.shadow(x, 22.0, -y)
        .save()
        .at(x, y - 11.0)
        .rot(deg)
        .fill(rr(-24.0, -11.0, 48.0, 22.0, 10.0), BARK);
    p.line(svg("M-12 -5H8M-4 1H14M-14 6H2"), 1.6, 0x6d4425)
        .line(svg("M4 -10Q8 -19 14 -19"), 4.0, BARK);
    p.save()
        .at(18.6, -19.0)
        .rot(20.0 + 6.0 * (t * 5.0).sin())
        .fill(svg("M-3 0Q0 -7 7 -5Q6 2 -3 0Z"), 0x6fb05a)
        .restore();
    p.fill(el(-19.0, 0.0, 6.4, 11.0), 0xd9ad74)
        .save()
        .at(-19.0, 0.0);
    p.line(el(0.0, 0.0, 4.2, 7.6), 1.2, 0xa87440)
        .line(el(0.0, 0.0, 1.8, 3.6), 1.2, 0xa87440)
        .restore();
    let shown = prog(a, 0.7, 0.95);
    if shown > 0.0 {
        const LG: [&str; 2] = [
            "M-15 -9H-11V6M-16 6H-6",
            "M20 -4.6H16.6V7Q16.6 11 12 11Q8.6 11 7.6 9.4M16.6 -1Q15 -5 11.6 -5Q7 -5 7 0.4Q7 5.6 11.6 5.6Q15 5.6 16.6 2",
        ];
        p.save()
            .at(3.4, 0.4)
            .scale(0.62, 0.62)
            .line_a(svg(LG[0]), 2.4, GLOW, shown);
        p.line_a(svg(letter('o')), 2.4, GLOW, shown)
            .line_a(svg(LG[1]), 2.4, GLOW, shown)
            .restore();
    }
    p.restore();
}

pub(in crate::visitor) fn ninja(t: f64, p: &mut Pen) {
    bug(p, t);
    stars(p, t);
    if t > 2.4 && t < GONE + 0.12 {
        fighter(p, t);
    }
    if t > GONE {
        log(p, t);
    }
    p.loose(true);
    for i in 0..24 {
        let k = f64::from(i);
        let a = t - GONE + 0.1 - 0.012 * k;
        if !(0.0..=1.5).contains(&a) {
            continue;
        }
        let q = k / 24.0 * TAU;
        let r = (16.0 + 30.0 * hash(k)) * (1.0 - (-a * 5.0).exp());
        let size = (9.0 + 8.0 * hash(k + 9.0)) * (1.0 - 0.4 * a) * (a * 9.0).min(1.0);
        let c = if i % 3 == 0 { 0xa9a6b4 } else { 0xd5d3da };
        p.fill_a(
            ci(
                -146.0 + q.cos() * r,
                -30.0 + q.sin() * r * 0.9 - 12.0 * a,
                size,
            ),
            c,
            0.8 * (1.0 - a / 1.5),
        );
    }
}
