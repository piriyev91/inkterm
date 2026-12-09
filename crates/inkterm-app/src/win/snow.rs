//! The snow effect (`docs/specs/snow.md`): tiny flakes in the theme's tints drifting down the
//! content area, drawn as chrome discs above the paper and above the glyphs. Pure: the place of
//! a flake is a function of its index and the time since the window opened, so a dropped frame
//! never makes it jump.

use inkterm_render::chrome::{self, Metrics};
use inkterm_render::model::geometry::Rect;
use inkterm_render::model::look::Scheme;
use inkterm_render::window::Chrome;

/// Flakes over the content area ("about 24", `docs/specs/snow.md`).
const FLAKES: usize = 24;

/// The paper theme's tints: the ink palette's umbers and warm greys.
const PAPER_TINTS: [u32; 4] = [0x6E_5F_56, 0x5A_4B_44, 0x3A_2E_29, 0x6A_4A_12];

/// The night theme's tints: its light warm greys, light blue and light amber.
const NIGHT_TINTS: [u32; 4] = [0xCF_C5_B8, 0xA8_9E_96, 0xAB_C6_F0, 0xF2_DA_98];

/// The tints of a colour scheme.
fn tints(scheme: Scheme) -> &'static [u32; 4] {
    match scheme {
        Scheme::Paper => &PAPER_TINTS,
        Scheme::Night => &NIGHT_TINTS,
    }
}

/// A stable hash of a seed (splitmix64): a flake is fixed by its index alone.
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A stable fraction in `0..1` for flake `i`, channel `k` (each channel takes its own seed).
fn unit(i: usize, k: u64) -> f32 {
    let bits = mix((i as u64) << 8 | k);
    (bits >> 40) as f32 / (1u32 << 24) as f32
}

/// Flake `i` at `t` seconds after the window opened: `(x, y, radius, colour)` in window px, or
/// `None` when the area is too small even for the smallest flake. The radius is 0.9..1.6 pt in
/// whole device pixels, the alpha 0.22..0.45, and the colour one of the four tints of `scheme`
/// by the flake's seed.
pub(super) fn flake(
    i: usize,
    area: Rect,
    t: f32,
    m: &Metrics,
    scheme: Scheme,
) -> Option<(f32, f32, f32, [f32; 4])> {
    if !t.is_finite() || t < 0.0 {
        return None;
    }
    let radius = m.pt(0.9 + 0.7 * unit(i, 0));
    let span_w = area.w() - 2.0 * radius;
    let span_h = area.h() - 2.0 * radius;
    if span_w <= 1.0 || span_h <= 1.0 {
        return None;
    }
    // Down at 8..18 pt/s with a small horizontal sway of 1..3 pt at 0.6..2 rad/s.
    let speed = m.scale * (8.0 + 10.0 * unit(i, 1));
    let sway = m.scale * (1.0 + 2.0 * unit(i, 2));
    let omega = 0.6 + 1.4 * unit(i, 3);
    let phase = std::f32::consts::TAU * unit(i, 4);
    let room = (span_w - 2.0 * sway).max(0.0);
    let x = (room * unit(i, 5) + sway * (phase + omega * t).sin()).clamp(0.0, span_w);
    // A flake that reaches the bottom starts again at the top.
    let y = (span_h * unit(i, 6) + speed * t) % span_h;
    let alpha = 0.22 + 0.23 * unit(i, 7);
    let tint = (4.0 * unit(i, 8)) as usize;
    let colour = chrome::colour(tints(scheme)[tint.min(3)], 1.0, alpha);
    Some((area.x0 + radius + x, area.y0 + radius + y, radius, colour))
}

/// Adds the flakes to the chrome layer, last (above the paper and the glyphs).
pub(super) fn snow_chrome(ch: &mut Chrome, m: &Metrics, area: &Rect, t: f32, scheme: Scheme) {
    for i in 0..FLAKES {
        if let Some((x, y, radius, colour)) = flake(i, *area, t, m, scheme) {
            chrome::disc(ch, x, y, 2.0 * radius, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect {
            x0: 100.0,
            y0: 50.0,
            x1: 900.0,
            y1: 650.0,
        }
    }

    fn metrics() -> Metrics {
        Metrics {
            scale: 2.0,
            cell_w: 16.0,
            cell_h: 34.0,
        }
    }

    #[test]
    fn a_flake_stays_inside_the_sheet() {
        let (a, m) = (area(), metrics());
        for i in 0..FLAKES {
            for k in 0..40 {
                let t = 0.7 * k as f32;
                let (x, y, radius, _) = flake(i, a, t, &m, Scheme::Paper).expect("a flake");
                assert!(
                    x - radius >= a.x0 && x + radius <= a.x1,
                    "{i} at {t}: x {x}"
                );
                assert!(
                    y - radius >= a.y0 && y + radius <= a.y1,
                    "{i} at {t}: y {y}"
                );
            }
        }
    }

    #[test]
    fn a_flake_moves_down_by_the_expected_distance_for_a_time_step() {
        let (a, m) = (area(), metrics());
        let i = 3;
        let dt = 0.05;
        let (_, was, _, _) = flake(i, a, 1.0, &m, Scheme::Paper).expect("a flake");
        let (_, now, _, _) = flake(i, a, 1.0 + dt, &m, Scheme::Paper).expect("a flake");
        let speed = m.scale * (8.0 + 10.0 * unit(i, 1));
        assert!(
            (now - was - speed * dt).abs() < 0.01,
            "{} vs {}",
            now - was,
            speed * dt
        );
    }

    #[test]
    fn a_flake_wraps_at_the_bottom() {
        let (a, m) = (area(), metrics());
        let mut was = None;
        let mut wrapped = false;
        for k in 0..400 {
            let y = flake(0, a, 0.2 * k as f32, &m, Scheme::Paper).map(|f| f.1);
            if let (Some(was), Some(y)) = (was, y) {
                wrapped |= y < was;
            }
            was = y;
        }
        assert!(wrapped, "the flake never started again at the top");
    }

    #[test]
    fn a_flake_takes_a_colour_from_the_scheme() {
        let (a, m) = (area(), metrics());
        for scheme in [Scheme::Paper, Scheme::Night] {
            let mut seen = [false; 4];
            for i in 0..FLAKES {
                let (_, _, _, [r, g, b, alpha]) = flake(i, a, 0.0, &m, scheme).expect("a flake");
                let at = tints(scheme)
                    .iter()
                    .position(|c| {
                        let [tr, tg, tb, _] = chrome::colour(*c, 1.0, 1.0);
                        (tr - r).abs() < 1e-6 && (tg - g).abs() < 1e-6 && (tb - b).abs() < 1e-6
                    })
                    .expect("a tint of the scheme");
                seen[at] = true;
                assert!((0.22..=0.45).contains(&alpha), "alpha {alpha}");
            }
            assert!(seen.iter().all(|s| *s), "{scheme:?}: tints {seen:?}");
        }
    }

    #[test]
    fn two_different_seeds_differ() {
        let (a, m) = (area(), metrics());
        assert_ne!(
            flake(1, a, 0.0, &m, Scheme::Paper),
            flake(2, a, 0.0, &m, Scheme::Paper)
        );
    }

    #[test]
    fn a_tiny_area_has_no_flake() {
        let tiny = Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 2.0,
            y1: 2.0,
        };
        assert_eq!(flake(0, tiny, 0.0, &metrics(), Scheme::Paper), None);
    }
}
