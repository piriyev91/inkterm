//! The raccoon and the cracked screen: two polite taps, one that is not, the glass cracks, he is
//! shocked, then he peels the crack off. It was a sticker.

use super::*;

const F: u32 = 0x8b8f9c;
const FD: u32 = 0x666a78;
const M: u32 = 0x2f313c;
const C: u32 = 0xe9e6e0;
const MOUTH: u32 = 0x7a2b2b;
const WOOD: u32 = 0xa9713f;
const PALE: u32 = 0xf7f1e4;
/// The middle of the crack and the blow (s).
const G: P2 = [-197.0, -72.0];
const HIT: f64 = 4.75;

/// The long cracks and the rings between them.
fn crack() -> [Path; 2] {
    let (mut long, mut ring) = (Path::default(), Path::default());
    let rays: Vec<(f64, [P2; 5])> = (0..11)
        .map(|i| {
            let i = f64::from(i);
            let a = i / 11.0 * TAU + (hash(i) - 0.5) * 0.35;
            let l = 27.0 + 36.0 * hash(i + 30.0);
            let mut ray = [[0.0; 2]; 5];
            for (k, q) in ray.iter_mut().enumerate().skip(1) {
                let k = k as f64;
                let b = a + (hash(i * 7.0 + k) - 0.5) * 0.42;
                *q = [b.cos() * l * k / 4.0, b.sin() * l * k / 4.0 * 0.92];
            }
            (a, ray)
        })
        .collect();
    for (i, (a, ray)) in rays.iter().enumerate() {
        long = long.and(pl(ray));
        if hash(i as f64 + 60.0) > 0.35 {
            let q = ray[2];
            long = long.and(pl(&[
                q,
                [q[0] + 13.0 * (a + 0.8).cos(), q[1] + 13.0 * (a + 0.8).sin()],
            ]));
        }
    }
    for k in [1, 2] {
        for (i, (_, ray)) in rays.iter().enumerate() {
            if hash((i * 3 + k) as f64) > 0.25 {
                ring = ring.and(pl(&[ray[k], rays[(i + 1) % 11].1[k]]));
            }
        }
    }
    [long, ring]
}

fn hammer(p: &mut Pen, at: P2, deg: f64, a: f64, shine: bool) {
    p.save()
        .at(at[0], at[1])
        .rot(deg)
        .line_a(svg("M0 6V-20"), 3.4, WOOD, a);
    p.fill_a(rr(-10.0, -27.0, 19.0, 10.0, 2.4), 0xcfd4dd, a);
    if shine {
        p.fill_a(rr(-10.0, -27.0, 5.0, 10.0, 2.0), 0x98a0ae, a);
    }
    p.restore();
}

fn tail(p: &mut Pen, t: f64) {
    let tw = (t * 3.0).sin() * 5.0;
    let c = [
        [15.0, -13.0],
        [38.0, -8.0 + tw * 0.3],
        [48.0, -30.0 + tw],
        [40.0, -54.0 + tw],
    ];
    p.fill(band(&c, 6.5, 8.5, |_| 0.0), F);
    for (i, deg) in [-15.0, -55.0, -85.0, -108.0].into_iter().enumerate() {
        let at = cubic(&c, 0.3 + i as f64 * 0.21);
        p.save()
            .at(at[0], at[1])
            .rot(deg)
            .fill(rr(-2.6, -8.4, 5.2, 16.8, 2.0), M)
            .restore();
    }
}

/// How he feels in a frame.
struct Mood {
    shock: f64,
    laugh: f64,
    wave: f64,
    wob: f64,
}

fn head(p: &mut Pen, t: f64, m: &Mood) {
    let look = if m.shock > 0.5 && t > 5.4 {
        key(
            t,
            &[
                (5.4, 0.0),
                (5.6, -1.0),
                (6.1, -1.0),
                (6.3, 1.0),
                (6.8, 1.0),
                (7.0, 0.0),
            ],
        )
    } else {
        key(
            t,
            &[
                (2.7, -1.0),
                (3.0, 0.0),
                (3.1, 0.0),
                (3.3, -1.0),
                (4.7, -1.0),
                (4.9, 0.0),
                (7.5, 0.0),
                (7.7, -1.0),
                (8.9, -1.0),
                (9.2, 0.0),
            ],
        )
    };
    let sly = (t > 7.1 && t < 9.2) || (t > 2.7 && t < 3.3);
    let (laughs, shocked) = (m.laugh > 0.02, m.shock > 0.5);
    p.save()
        .at(0.0, -44.0)
        .rot(3.5 * look + m.wob * 0.4 - 9.0 * m.laugh + 4.0 * m.wave * (t * 7.0).sin());
    for s in [-1.0, 1.0] {
        p.fill(el(17.0 * s, -31.0, 7.6, 8.4), FD)
            .fill(el(17.0 * s, -30.0, 4.2, 5.0), 0xe3b3ab);
    }
    p.fill(svg("M-26 -14C-27 -31 -14 -37 0 -37C14 -37 27 -31 26 -14C24 -3 10 2 0 2C-10 2 -24 -3 -26 -14Z"), F);
    p.fill(
        svg("M-25 -21C-16 -30 -6 -27 -1.5 -17L-4 -10C-10 -5 -20 -5 -27 -10Z"),
        C,
    );
    p.fill(
        svg("M25 -21C16 -30 6 -27 1.5 -17L4 -10C10 -5 20 -5 27 -10Z"),
        C,
    );
    p.fill(
        svg("M-24 -17C-15 -25 -6 -23 -3 -15C-6 -8 -17 -7 -26 -11Z"),
        M,
    );
    p.fill(svg("M24 -17C15 -25 6 -23 3 -15C6 -8 17 -7 26 -11Z"), M);
    let mx = 2.4 * look;
    p.fill(el(mx, -6.0, 9.5, 7.0), C)
        .fill(el(mx, -10.4, 3.6, 2.7), INK);
    for s in [-1.0, 1.0] {
        let (ex, size) = (11.0 * s + mx, 4.4 + 2.2 * m.shock);
        if laughs {
            p.line(
                mv(ex - 4.0, -14.0).q(ex, -20.0, ex + 4.0, -14.0),
                2.2,
                WHITE,
            );
            continue;
        }
        let lid = if frac(t / 2.8) > 0.955 && m.shock < 0.2 {
            0.15
        } else {
            1.0
        };
        p.fill(
            el(ex, -15.5, size, size * lid * if sly { 0.62 } else { 1.0 }),
            WHITE,
        );
        let pupil = (2.6 - 0.7 * m.shock) * lid * if sly { 0.8 } else { 1.0 };
        p.fill(el(ex + 2.0 * look, -15.5, 2.3 - 0.7 * m.shock, pupil), INK);
    }
    if laughs || (t > 9.1 && t < 12.6) {
        p.fill(
            mv(mx - 6.0, -5.4)
                .q(mx, 1.6 + 3.0 * m.laugh, mx + 6.0, -5.4)
                .z(),
            MOUTH,
        );
    } else if shocked {
        p.fill(el(mx, -2.6, 3.4, 4.6), MOUTH);
    } else if sly {
        p.line(
            mv(mx - 5.0, -5.0).q(mx + 1.0, -0.6, mx + 6.0, -7.0),
            1.6,
            INK,
        );
    } else {
        p.line(mv(mx - 4.0, -4.4).q(mx, -1.8, mx + 4.0, -4.4), 1.6, INK);
    }
    if m.shock > 0.6 && t > 5.2 {
        let a = frac((t - 5.2) * 0.8);
        p.fill_a(el(27.0, -28.0 + 20.0 * a, 2.4, 3.4), 0x8fd4f2, 1.0 - a);
    }
    p.restore();
}

/// The crack, later a sticker in his hand, later a ball he throws away.
fn sticker(p: &mut Pen, t: f64, x: f64, by: f64, m: &Mood, toss: f64) {
    let (peel, ball) = (ease(t, 8.1, 9.1), ease(t, 10.5, 10.95));
    let (fly, sheet) = ((t - 11.12).max(0.0), ease(t, 8.0, 8.4));
    let at = if fly > 0.0 {
        [
            x - 30.0 + 210.0 * fly,
            -80.0 - 110.0 * fly + 330.0 * fly * fly,
        ]
    } else if toss > 0.0 {
        [x + lerp(-44.0, -30.0, toss), lerp(-46.0, -80.0, toss)]
    } else {
        mix(
            mix(G, [x - 67.0, -54.0 + by], peel),
            [x - 44.0, -46.0],
            ball,
        )
    };
    if ball < 0.85 {
        let deg = -14.0 * bump(t, 8.1, 9.1) + 5.0 * m.laugh + 4.0 * (t * 5.0).sin() * peel;
        let s = prog(t, HIT, HIT + 0.1) * (1.0 - 0.26 * peel) * (1.0 - 0.8 * ball);
        p.save()
            .at(at[0], at[1])
            .rot(deg + 80.0 * ball)
            .scale(s, s * (1.0 - 0.25 * bump(t, 8.1, 8.9)));
        if sheet > 0.0 {
            p.fill_a(rr(-60.0, -52.0, 120.0, 104.0, 9.0), 0xdfeaf2, 0.2 * sheet);
            p.line_a(
                rr(-60.0, -52.0, 120.0, 104.0, 9.0),
                1.6,
                0xf3f8fb,
                0.8 * sheet,
            );
            p.fill_a(svg("M60 34L42 52H51Q60 52 60 43Z"), WHITE, 0.9 * sheet);
        }
        let [long, ring] = crack();
        p.line_a(long, 1.7, 0xf6fafc, 0.95)
            .line_a(ring, 1.1, 0xf6fafc, 0.7)
            .fill(ci(0.0, 0.0, 3.0), WHITE)
            .restore();
    } else if at[1] < 10.0 {
        p.save()
            .at(at[0], at[1].min(-7.0))
            .rot(500.0 * fly)
            .fill(svg("M-7 -3L-3 -8L4 -7L8 -1L5 6L-2 8L-8 4Z"), 0xe6eef4);
        p.line(svg("M-4 -3L1 0L5 -4M1 0L-1 5"), 1.1, 0x9fb0bd)
            .restore();
    }
}

pub(in crate::visitor) fn raccoon(t: f64, p: &mut Pen) {
    let x = if t < 2.7 {
        lerp(46.0, -112.0, prog(t, 0.0, 2.7))
    } else {
        -112.0 + 190.0 * prog(t, 12.2, 14.4)
    };
    let walks = !(2.7..=12.2).contains(&t);
    let u = x / 26.0;
    let stride = if walks { (u * TAU).sin() } else { 0.0 };
    let m = Mood {
        shock: key(t, &[(HIT, 0.0), (HIT + 0.12, 1.0), (7.2, 1.0), (7.5, 0.0)]),
        laugh: if t > 9.3 && t < 10.5 {
            ((t - 9.3) * 13.0).sin().abs() * bump(t, 9.3, 10.5)
        } else {
            0.0
        },
        wave: key(t, &[(11.4, 0.0), (11.6, 1.0), (12.4, 1.0), (12.7, 0.0)]),
        wob: 6.0 * stride,
    };
    p.shadow(x, 27.0, 0.0).save().at(x, 0.0).rot(m.wob * 0.55);
    let by = -3.0 * m.laugh - 1.5 * stride.abs() - 5.0 * bump(t, HIT, HIT + 0.35);
    tail(p, t);
    for s in [-1.0, 1.0] {
        let f = if walks {
            step(u + if s > 0.0 { 0.5 } else { 0.0 }, 12.0, 5.0)
        } else {
            [0.0; 2]
        };
        p.fill(rr(9.0 * s - 5.0 + f[0], -14.0 + f[1], 10.0, 12.0, 4.0), FD)
            .fill(el(9.0 * s - 1.5 + f[0], -3.0 + f[1], 8.0, 3.6), M);
    }
    p.at(0.0, by).fill(
        svg("M-19 -10C-22 -30 -16 -45 0 -45C16 -45 22 -30 19 -10C14 -4 -14 -4 -19 -10Z"),
        F,
    );
    p.fill(el(0.0, -20.0, 12.0, 14.0), 0xc9ccd4);
    // The hands, relative to him.
    let swing = |q: f64| bump(t, q - 0.16, q + 0.12);
    let taps = swing(3.5).max(swing(4.0));
    let big = key(t, &[(4.2, 0.0), (4.55, 1.0), (HIT - 0.02, 1.0), (HIT, 0.0)]);
    let aim = key(
        t,
        &[(2.9, 0.0), (3.2, 1.0), (HIT + 0.05, 1.0), (HIT + 0.25, 0.0)],
    );
    let l = mix(
        mix([-23.0, -20.0], [-36.0, -48.0], aim),
        [-20.0, -74.0],
        big,
    );
    let l = mix(mix(l, [-43.0, -52.0], taps), [-21.0, -50.0], m.shock);
    let grab = key(t, &[(7.6, 0.0), (8.05, 1.0), (10.95, 1.0), (11.15, 0.0)]);
    let corner = mix(
        [G[0] - x + 46.0, G[1] - by + 34.0],
        [-44.0, -44.0],
        ease(t, 8.1, 9.1),
    );
    let corner = if corner[0] < -62.0 {
        [-62.0, lerp(-45.0, corner[1], 0.4)]
    } else {
        corner
    };
    let toss = key(t, &[(10.95, 0.0), (11.15, 1.0), (11.4, 0.0)]);
    let l = mix(mix(l, corner, grab), [-30.0, -74.0], toss);
    let r = mix(
        mix([23.0, -20.0], [21.0, -50.0], m.shock),
        [38.0 + 5.0 * (t * 14.0).sin(), -62.0],
        m.wave,
    );
    let r = mix(r, [12.0, -26.0], m.laugh);
    let arm = |p: &mut Pen, sx: f64, h: P2, bend: f64| {
        let a = [sx, -36.0];
        let len = ((h[0] - a[0]).hypot(h[1] - a[1]) * 0.54).max(13.0);
        p.line(pl(&[a, joint(a, h, len, len, bend), h]), 8.0, FD)
            .fill(ci(h[0], h[1], 4.8), M);
    };
    // Shocked, busy with the sticker or waving: the arms are in front of the head.
    let front = m.shock > 0.3 || grab > 0.1 || m.wave > 0.1;
    if !front {
        arm(p, 16.0, r, -1.0);
        if t < HIT + 0.02 {
            hammer(
                p,
                l,
                lerp(-20.0, -48.0, aim) + 50.0 * big - 34.0 * taps,
                1.0,
                true,
            );
        }
        arm(p, -16.0, l, 1.0);
    }
    head(p, t, &m);
    let bend = if m.shock > 0.3 { 1.0 } else { -1.0 };
    let peels = ease(t, 8.1, 9.1) >= 0.02;
    if front {
        arm(p, 16.0, r, bend);
        if !peels {
            arm(p, -16.0, l, -bend);
        }
    }
    p.restore().loose(true);
    // The hammer he lets go.
    if t > HIT + 0.02 && t < 12.5 {
        let a = t - HIT - 0.02;
        let y = (-56.0 - 30.0 * a + 420.0 * a * a).min(-10.0);
        let deg = if y < -10.0 { -48.0 - 260.0 * a } else { -90.0 };
        hammer(
            p,
            [-152.0 - 10.0 * a.min(0.42), y],
            deg,
            1.0 - prog(t, 12.0, 12.5),
            false,
        );
    }
    for q in [3.5, 4.0] {
        let a = t - q;
        if a > 0.0 && a < 0.3 {
            for i in 0..3 {
                let (s, c) = (-2.2 - f64::from(i) * 0.8).sin_cos();
                let at = |r: f64| [G[0] + 30.0 + r * c, G[1] + 6.0 + r * s];
                p.line_a(pl(&[at(7.0), at(13.0)]), 1.8, PALE, 1.0 - a / 0.3);
            }
        }
    }
    if t > HIT && t < 11.9 {
        sticker(p, t, x, by, &m, toss);
    }
    if t > HIT && t < HIT + 0.45 {
        let a = t - HIT;
        for i in 0..9 {
            let (s, c) = (f64::from(i) / 9.0 * TAU + 0.3).sin_cos();
            let at = |r: f64, d: f64| [G[0] + c * r, G[1] + s * (r - d)];
            p.line_a(
                pl(&[at(50.0 + 60.0 * a, 6.0), at(58.0 + 75.0 * a, 6.0)]),
                2.0,
                PALE,
                1.0 - a / 0.45,
            );
        }
    }
    p.loose(false);
    if front && peels {
        p.save().at(x, by).rot(m.wob * 0.55);
        arm(p, -16.0, l, -bend);
        p.restore();
    }
}
