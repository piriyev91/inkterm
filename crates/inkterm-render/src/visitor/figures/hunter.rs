//! The letter hunter: a small round woodsman with a blunderbuss. He looks at the text, fires twelve
//! times at it, blows the smoke off and walks out. When he fires and where the pellets go is
//! [`super::super::hunt`]; the letters are the application's.

use super::super::hunt::{HOLD, SHOTS, STAND, aim, hit_at, muzzle};
use super::*;

const COAT: u32 = 0x2f7c84;
const DARK: u32 = 0x225c64;
const BEARD: u32 = 0xd8692b;
const BD: u32 = 0xb4501d;
const HAT: u32 = 0x8d2c47;
const HD: u32 = 0x6c1f35;
const MINT: u32 = 0xa9e0c4;
const BRASS: u32 = 0xdba83f;
const WOOD: u32 = 0x7b4a2a;
const SK: u32 = 0xf0bd97;
const BOOT: u32 = 0x3b2a25;
const PANTS: u32 = 0x5c4063;
const SCARF: u32 = 0xeec04c;
const LIP: u32 = 0x7c2f22;
const SMOKE: u32 = 0xe6dacd;
/// He walks in until, out from and to (s).
const INN: f64 = 2.9;
const OUT: f64 = 14.0;
const END: f64 = 17.0;
/// Where he comes from and goes to.
const AWAY: f64 = 98.0;
const STRIDE: f64 = 34.0;

/// What the frame's pose is made of.
struct Pose {
    t: f64,
    x: f64,
    walk: bool,
    /// Distance walked over the stride.
    u: f64,
    /// Recoil, gun at the cheek, blowing the smoke off, looking out: `0..=1`.
    kick: f64,
    up: f64,
    blow: f64,
    look: f64,
    bob: f64,
}

impl Pose {
    fn at(t: f64) -> Self {
        let (mut x, mut walk, mut u) = (STAND, false, 0.0);
        if t < INN {
            x = lerp(AWAY, STAND, prog(t, 0.0, INN));
            (walk, u) = (true, (AWAY - x) / STRIDE);
        }
        if t > OUT {
            x = lerp(STAND, AWAY, prog(t, OUT, END));
            (walk, u) = (true, (x - STAND) / STRIDE);
        }
        Self {
            t,
            x,
            walk,
            u,
            kick: 0.0,
            up: ease(t, 3.85, 4.35) * (1.0 - ease(t, 12.25, 12.65)),
            blow: ease(t, 12.25, 12.65) * (1.0 - ease(t, 13.55, 13.9)),
            look: ease(t, 2.9, 3.15) * (1.0 - ease(t, 3.6, 3.9)),
            bob: if walk {
                1.8 * (u * PI * 1.2).sin().abs()
            } else {
                0.6 * (t * 2.6).sin()
            },
        }
    }

    fn swing(&self, by: f64) -> f64 {
        if self.walk {
            by * (self.u * TAU).sin()
        } else {
            0.0
        }
    }
}

fn leg(p: &mut Pen, o: &Pose, hx: f64, ph: f64, c: u32) {
    let s = if o.walk {
        step(o.u + ph, STRIDE, 8.0)
    } else {
        [if hx < 0.0 { -5.0 } else { 5.0 }, 0.0]
    };
    let (a, f) = ([hx, -27.0 - o.bob], [hx * 0.4 + s[0], -6.0 + s[1]]);
    p.line(pl(&[a, joint(a, f, 12.0, 12.0, 1.0), f]), 11.0, c);
    let boot = mv(f[0] + 6.0, f[1] - 5.0)
        .v(f[1] + 6.0)
        .h(f[0] - 12.0)
        .q(f[0] - 12.0, f[1] - 1.0, f[0] - 5.0, f[1] - 2.0)
        .v(f[1] - 5.0)
        .z();
    p.fill(boot, BOOT);
}

fn arm(p: &mut Pen, sx: f64, h: P2, c: u32, bend: f64) {
    let a = [sx, -51.0];
    p.line(pl(&[a, joint(a, h, 12.5, 12.5, bend), h]), 9.6, c)
        .fill(el(h[0], h[1], 4.7, 4.7), SK);
}

/// The gun along -x from its grip at `at`.
fn gun(p: &mut Pen, at: P2, deg: f64) {
    p.save()
        .at(at[0], at[1])
        .rot(deg)
        .fill(svg("M-10 -3L6 -2.6L17 1V10Q12 11 9 7L0 3.4H-10Z"), WOOD)
        .fill(rr(-34.0, 0.6, 26.0, 3.6, 1.6), WOOD)
        .fill(rr(-40.0, -3.6, 36.0, 5.0, 1.6), 0x8f8a86)
        .fill(svg("M-38 -3.8L-45 -5.2L-50 -8.6V6.4L-45 3L-38 1.6Z"), BRASS)
        .fill(rr(-51.6, -9.4, 3.0, 16.6, 1.5), 0xf2ca6b)
        .fill(rr(-14.0, -5.0, 5.0, 2.4, 1.0), BRASS)
        .line(svg("M-3 3.6Q-1 8.4 3 5"), 1.5, BRASS)
        .restore();
}

fn coat(p: &mut Pen) {
    p.fill(
        svg("M-14 -56Q-19 -38 -18 -23Q0 -18 18 -23Q19 -38 13 -56Q0 -63 -14 -56Z"),
        COAT,
    );
    for q in [-9.0, 1.0, 11.0] {
        let seam = mv(q, -56.0).q(q * 1.25, -40.0, q * 1.3, -23.0);
        p.line_a(seam, 1.7, DARK, 0.75);
    }
    p.line_a(svg("M-17 -47Q0 -43 16 -47"), 1.7, DARK, 0.75)
        .line_a(svg("M-17.6 -29Q0 -25 17.6 -29"), 1.7, DARK, 0.75)
        .line(svg("M-17.4 -36.4Q0 -32 17.2 -36.4"), 5.0, BOOT)
        .fill(rr(-10.0, -38.4, 8.0, 7.0, 1.6), BRASS)
        .fill(rr(-7.8, -36.4, 3.6, 3.0, 0.6), BOOT);
}

fn head(p: &mut Pen, o: &Pose) {
    let t = o.t;
    let nod = 5.0 * bump(t, 13.6, 13.9) - 7.0 * o.up + 3.0 * o.look;
    p.save()
        .at(-1.0, -59.0)
        .rot(nod)
        .fill(el(0.0, -11.0, 13.6, 13.0), SK)
        .fill(el(9.4, -10.0, 3.0, 4.0), SK);
    let aims = o.up > 0.5;
    let lid = if frac(t / 2.7) > 0.95 { 0.2 } else { 1.0 };
    if aims {
        p.line(svg("M-1.6 -14Q1 -12.4 3.4 -14"), 1.6, INK);
    } else {
        p.fill(el(1.0, -13.6, 1.9, 2.5 * lid), INK);
    }
    p.fill(
        el(-8.0, -13.6, 1.9, 2.5 * if aims { 1.15 } else { lid }),
        INK,
    );
    // Beard in three locks, the nose above it.
    let (puff, wag) = (o.blow * bump(t, 12.65, 13.45), o.swing(1.6));
    let beard = mv(-14.0, -10.0)
        .q(-17.0, 2.0, -11.0, 9.0)
        .q(-9.0 + wag, 16.0, -5.0, 11.0)
        .q(-1.0 + wag, 20.0, 4.0, 10.6)
        .q(9.0, 14.0, 11.0, 6.0)
        .q(15.0, -1.0, 12.6, -11.0)
        .q(8.0, -4.0, -1.0, -6.4)
        .q(-9.0, -5.0, -14.0, -10.0)
        .z();
    p.fill(beard, BEARD).line(
        svg("M-9 0Q-8 5 -5 8M1 0Q1 6 0.6 9M8 -2Q8.4 3 6.4 7"),
        1.5,
        BD,
    );
    if o.blow > 0.4 {
        p.fill(el(-8.4, -3.0, 1.8 + 1.2 * puff, 1.8 + 1.4 * puff), LIP);
    } else {
        let smiles = !(3.0..=9.9).contains(&t);
        let mouth = if smiles {
            "M-9 -3.4Q-5 0.4 -1 -3"
        } else {
            "M-8 -2.4H-2.6"
        };
        p.line(svg(mouth), 1.6, LIP);
    }
    let (left, right) = if aims {
        ("M-11.6 -18.6L-5.6 -18", "M-1.8 -17L4 -17.6")
    } else {
        (
            "M-11.4 -18.4Q-8.4 -20 -5.6 -18.4",
            "M-1.8 -18.4Q1 -20 4 -18.2",
        )
    };
    p.fill(el(-7.6, -8.6, 4.6, 3.9), 0xe99a78)
        .line(svg(left), 2.3, BD)
        .line(svg(right), 2.3, BD);
    // Hat with the feather.
    let sway = 4.0 * (t * 3.0).sin() + 7.0 * o.kick + o.swing(4.0);
    p.save()
        .at(9.0, -26.0)
        .rot(24.0 + sway)
        .fill(svg("M0 2Q-7 -16 4 -36Q13 -20 5 2Z"), MINT)
        .line(svg("M2 2Q0 -16 4 -32"), 1.3, 0x5fa98a)
        .restore();
    p.fill(
        svg("M-13 -20Q-13 -35 0 -35Q10 -36 17 -27Q21 -21 15 -18Z"),
        HAT,
    )
    .line(svg("M-13 -21.4Q0 -17.4 14.6 -20.6"), 3.6, SCARF)
    .fill(
        svg("M-23 -17Q-12 -22.4 0 -20.4Q13 -22.6 21 -15Q10 -14.4 0 -16Q-13 -16.4 -23 -17Z"),
        HD,
    )
    .restore();
}

/// The flash, the pellet, the smoke and the star of shot `k` at `q`.
fn shot(p: &mut Pen, a: f64, k: usize, q: P2, deg: f64, h: f64) {
    if !(0.0..=1.7).contains(&a) {
        return;
    }
    let (m, n) = (muzzle(deg), k as f64);
    let (sin, cos) = deg.to_radians().sin_cos();
    if a < 0.09 {
        p.save()
            .at(m[0], m[1])
            .rot(deg)
            .fill(
                svg("M2 -4L-9 -11L-10 -4.6L-24 0L-10 4.6L-9 11L2 4Z"),
                0xffd25a,
            )
            .fill(el(-5.0, 0.0, 6.0, 3.6), 0xfff4c4)
            .restore();
    }
    if a < h {
        let g = a / h;
        let (dx, dy) = (q[0] - m[0], q[1] - m[1]);
        let len = dx.hypot(dy).max(1.0);
        let tip = mix(m, q, g);
        // A compact brass pellet with a short glow trail, not a bar across the page (D403).
        let back = (11.0 / len).min(g);
        let tail = mix(m, q, g - back);
        p.line_a(pl(&[tail, tip]), 2.0, 0xf6e3b4, 0.5)
            .fill(el(tip[0], tip[1], 3.5, 3.0), 0x4a3520)
            .fill(el(tip[0], tip[1], 2.4, 1.9), 0xf2ca6b);
    }
    for i in 0..7 {
        let i = f64::from(i);
        let v = a / (0.7 + 0.7 * hash(i + n * 9.0));
        if v > 1.0 {
            continue;
        }
        let sp = 22.0 * hash(i + 3.0 + n) * (1.0 - (1.0 - v).powi(3));
        let x = m[0] - cos * sp + 8.0 * (hash(i + 5.0 * n) - 0.5);
        let y = m[1] - sin * sp - 16.0 * v + 8.0 * (hash(i * 3.0 + n) - 0.5);
        let r = 3.0 + 6.0 * v;
        p.fill_a(el(x, y, r, r), SMOKE, 0.5 * (1.0 - v));
    }
    let b = a - h;
    if (0.0..0.22).contains(&b) {
        for i in 0..8 {
            let (sin, cos) = (f64::from(i) / 8.0 * TAU + n).sin_cos();
            let r0 = 7.0 + 60.0 * b;
            let r1 = r0 + 6.0 * (1.0 - b / 0.22);
            let ray = [r0, r1].map(|r| [q[0] + r * cos * 1.3, q[1] + r * sin]);
            p.line_a(pl(&ray), 1.8, 0xffd98a, 1.0 - b / 0.22);
        }
    }
}

pub(in super::super) fn hunter(t: f64, p: &mut Pen) {
    let targets = std::mem::take(&mut p.targets);
    let mut o = Pose::at(t);
    if o.x > 96.0 {
        return;
    }
    let shots = &SHOTS[..targets.len().min(SHOTS.len())];
    o.kick = shots
        .iter()
        .filter(|s| t >= **s)
        .map(|s| (-(t - s) * 9.0).exp())
        .sum();
    let deg = (1..SHOTS.len()).fold(aim(&targets, 0), |d, k| {
        let turn = ease(t, SHOTS[k - 1] + 0.22, SHOTS[k] - 0.12);
        lerp(d, aim(&targets, k), turn)
    });
    let o = o;
    let face = if t > 13.9 { -turn(t, 14.1, 0.3) } else { 1.0 };
    p.shadow(o.x, 21.0, 0.0);
    p.save().at(o.x + o.kick * 3.4, 0.0).scale(face, 1.0);
    leg(p, &o, 6.0, 0.5, 0x49324f);
    leg(p, &o, -5.0, 0.0, PANTS);
    p.save()
        .at(0.0, -o.bob)
        .rot(2.6 * o.kick + if o.walk { -4.0 } else { 0.0 } - 3.0 * o.blow);
    // The gun: carried on the shoulder, at the cheek, or upright before the mouth.
    let grip = mix(mix([-13.0, -38.0], HOLD, o.up), [-25.0, -20.0], o.blow);
    let ang = lerp(lerp(128.0, deg + 5.0 * o.kick, o.up), 84.0, o.blow);
    let (sin, cos) = ang.to_radians().sin_cos();
    let on = |x: f64, y: f64| [grip[0] + x * cos - y * sin, grip[1] + x * sin + y * cos];
    let front = o.up >= 0.5 || o.blow >= 0.5;
    arm(p, 8.0, on(2.0, 4.0), DARK, -1.0);
    if !front {
        gun(p, grip, ang);
    }
    coat(p);
    head(p, &o);
    if front {
        gun(p, grip, ang);
    }
    let idle = mix([-15.0 - o.swing(9.0), -33.0], [-13.0, -76.0], o.look);
    let shades = o.look > 0.3 && o.up < 0.2;
    arm(
        p,
        -9.0,
        mix(idle, on(-22.0, 3.0), o.up.max(o.blow)),
        COAT,
        if shades { 1.0 } else { -1.0 },
    );
    p.restore().restore();
    p.loose(true);
    for (k, (s, q)) in shots.iter().zip(&targets).enumerate() {
        if let Some(hit) = hit_at(&targets, k) {
            shot(p, t - s, k, *q, aim(&targets, k), hit - s);
        }
    }
    if o.blow > 0.5 {
        for i in 0..6 {
            let i = f64::from(i);
            let a = t - 12.7 - i * 0.12;
            if a > 0.0 && a < 0.7 {
                let r = 2.4 + 5.0 * a;
                let y = -74.0 - 14.0 * a + 5.0 * (hash(i) - 0.5);
                p.fill_a(
                    el(o.x - 31.0 - 34.0 * a, y, r, r),
                    SMOKE,
                    0.5 * (1.0 - a / 0.7),
                );
            }
        }
    }
    p.loose(false);
}
