//! The rubber duck: hops in, puts on glasses, reads the screen, gives a dead look and a score of
//! 2/10; after some thought it makes that 3/10, finds it very funny and hops off.

use super::*;

pub(in crate::visitor) fn duck(t: f64, p: &mut Pen) {
    const Y: u32 = 0xf6c933;
    const YD: u32 = 0xdca41e;
    const O: u32 = 0xee7f2d;
    const OD: u32 = 0xb9551a;
    let (i, o) = (hops(t, 0.1, 2.6, 4.0), hops(t, 11.5, 13.5, 4.0));
    let x = lerp(52.0, -150.0, i[0]) + 214.0 * o[0];
    let laugh = if t > 9.5 && t < 10.9 {
        bump(t, 9.5, 10.9) * ((t - 9.5) * 15.0).sin().abs()
    } else {
        0.0
    };
    let h = 17.0 * i[1] + 17.0 * o[1] + 4.0 * laugh;
    let sq = i[2] + o[2] + 0.35 * bump(t, 2.6, 2.9);
    let dir = -turn(t, 11.25, 0.3);
    p.shadow(x, 31.0, h)
        .save()
        .at(x, -h)
        .scale(dir * (1.0 + 0.12 * sq), 1.0 - 0.16 * sq)
        .rot(-6.0 * (i[1] + o[1]));
    // The paddle with the score, behind him.
    let up = key(
        t,
        &[
            (7.0, 0.0),
            (7.35, 1.12),
            (7.5, 1.0),
            (10.9, 1.0),
            (11.15, 0.0),
        ],
    );
    let fl = (PI * ease(t, 8.95, 9.3)).cos();
    if up > 0.02 {
        let (c, score) = if fl > 0.0 {
            (0xcf4634, "2/10")
        } else {
            (0x3f8f57, "3/10")
        };
        let s = (up * 1.5).clamp(0.0, 1.0);
        p.save()
            .at(33.0, -20.0)
            .rot(lerp(80.0, 11.0, up) + 3.0 * (t * 9.0).sin() * bump(t, 7.3, 8.0))
            .scale(s, s);
        p.line(svg("M0 0V-34"), 4.0, 0x9a6b3c)
            .save()
            .at(0.0, -50.0)
            .scale(fl.abs().max(0.08), 1.0);
        p.fill(rr(-29.0, -17.0, 58.0, 34.0, 6.0), 0xf7f1e4).line(
            rr(-26.4, -14.4, 52.8, 28.8, 4.0),
            1.5,
            c,
        );
        p.word(score, c, 0.95, 2.6).restore().restore();
    }
    p.fill(svg("M-31 -22C-31 -6 -18 0 0 0C22 0 36 -8 37 -24C38 -33 42 -39 47 -45C36 -44 28 -41 18 -39C6 -36 -2 -36 -8 -40C-24 -42 -31 -34 -31 -22Z"), Y);
    p.fill(svg("M-27 -12C-20 -2 -10 0 0 0C20 0 33 -7 36.4 -19C28 -8 14 -5 0 -5.6C-12 -6 -20 -8 -27 -12Z"), YD);
    let flap = -26.0 * up - 14.0 * laugh + 10.0 * (i[1] + o[1]);
    p.save().at(2.0, -24.0).rot(flap).fill(
        svg("M-4 -4C6 -11 24 -9 31 -2C27 10 10 13 0 8C-6 5 -7 0 -4 -4Z"),
        YD,
    );
    p.line(svg("M9 2Q15 3 20 0"), 1.6, Y).restore();
    // The head: `f` turns it from the text to you.
    let f = key(t, &[(5.6, 0.0), (6.0, 1.0), (11.0, 1.0), (11.3, 0.0)]);
    let reads = t > 3.4 && t < 5.6;
    let nod = ((t - 7.6) * 11.0).sin() * bump(t, 7.6, 8.7);
    let tilt = key(
        t,
        &[
            (3.1, 0.0),
            (3.5, 7.0),
            (5.5, 7.0),
            (5.9, 0.0),
            (6.6, 0.0),
            (6.9, -7.0),
            (8.7, -7.0),
            (9.1, 6.0),
            (11.0, 0.0),
        ],
    ) + 4.5 * nod
        - 13.0 * laugh;
    p.save().at(-13.0, -38.0).rot(tilt);
    let (shake, cy) = (3.4 * nod, -19.0);
    p.fill(ci(0.0, cy, 20.0), Y)
        .fill(svg("M3 -38.6Q8 -47 14 -44Q10 -42 11 -39Q8 -39 6 -37.6Z"), Y);
    p.line(svg("M-10 -31Q-5 -35.6 1 -36"), 2.6, 0xffe27a);
    let (e1, e2) = (lerp(-13.5, -8.5, f) + shake, lerp(1.0, 7.5, f) + shake);
    let bx = lerp(-18.0, -0.5, f) + shake;
    let row = (t - 3.4) / 0.55;
    let (px, py) = if reads {
        (lerp(-2.4, 1.4, frac(row)) - 0.6, -1.6 + 0.42 * row.floor())
    } else {
        (lerp(-1.6, 0.0, f), 0.0)
    };
    let lid = key(
        t,
        &[
            (5.9, 0.0),
            (6.3, 0.55),
            (6.75, 0.55),
            (6.85, 1.0),
            (7.0, 0.55),
            (8.8, 0.55),
            (9.0, 0.0),
        ],
    );
    let glad = laugh > 0.02 || (t > 9.6 && t < 10.9);
    for (e, w, wink) in [(e1, lerp(4.5, 5.4, f), 0.0), (e2, 5.4, bump(t, 9.32, 9.62))] {
        if glad || wink > 0.4 {
            p.line(
                mv(e - 4.0, cy - 1.0).q(e, cy - 7.0, e + 4.0, cy - 1.0),
                2.2,
                INK,
            );
            continue;
        }
        p.fill(el(e, cy - 3.0, w, 6.0), WHITE)
            .fill(el(e + px, cy - 3.0 + py, 2.7, 3.2), INK);
        let blink: f64 = if frac(t / 2.9) > 0.955 && t < 5.6 {
            1.0
        } else {
            0.0
        };
        let shut = lid.max(blink);
        if shut > 0.02 {
            p.fill(
                rr(e - w - 0.5, cy - 9.8, 2.0 * w + 1.0, 13.0 * shut, 2.5),
                YD,
            );
        }
    }
    if t > 2.9 {
        let drop = 1.0 - ease(t, 2.9, 3.2);
        let rims = el(e1, cy - 3.0, 7.6, 8.0).and(el(e2, cy - 3.0, 7.6, 8.0));
        let bridge = mv(e1 + 7.6, cy - 4.0).q(f64::midpoint(e1, e2), cy - 6.0, e2 - 7.6, cy - 4.0);
        let glasses = rims.and(bridge).m(e2 + 7.6, cy - 4.0).l(18.0, cy - 5.0);
        p.save()
            .at(0.0, -70.0 * drop * drop)
            .line_a(glasses, 1.9, 0x3a2c28, prog(t, 2.9, 3.0))
            .restore();
    }
    let open = if glad { 3.0 + 4.0 * laugh } else { 0.0 };
    if glad {
        p.fill(el(bx, cy + 10.0 + open * 0.6, 7.0, 3.0 + open * 0.7), OD)
            .fill(el(bx, cy + 11.6 + open, 4.0, 1.8), 0xff8f8f);
    }
    p.fill(
        mv(bx - 10.0, cy + 8.0)
            .q(bx, cy + 1.0, bx + 10.0, cy + 8.0)
            .q(bx, cy + 13.4, bx - 10.0, cy + 8.0)
            .z(),
        O,
    );
    if !glad {
        let sag = if lid > 0.3 { 6.6 } else { 10.4 };
        p.line(
            mv(bx - 7.0, cy + 8.4).q(bx, cy + sag, bx + 7.0, cy + 8.4),
            1.2,
            OD,
        );
    }
    p.restore().restore();
}
