//! The lamp's cone and the text stay visible on every sheet: both themes, both schemes, the
//! default paper and `paper.color` / `paper.night_color` from black to white, under the
//! strict bottom gates the app uses.

use super::color::{contrast, linear_to_oklab};
use super::geometry::Geometry;
use super::ink::InkLuma;
use super::lamp::{LampField, LampPose, LightState};
use super::look::{BottomGates, Look, Scheme, ThemeKind};

/// Pool and corner `light * v` over the cell centres, cursor at the top left.
fn pool_and_corner(look: &Look) -> (super::look::EffectiveLook, f32, f32) {
    let (w, h) = Geometry::window_for_grid(100, 30, 1.0, 9, 19);
    let geo = Geometry::fit(w, h, 1.0, 9, 19);
    let eff = look.effective();
    let field = LampField::new(&geo, &eff);
    let s = LightState::single(LampPose::for_cursor(&geo, &eff, 2.0, 1.0));
    let (mut lo, mut hi) = (f32::MAX, 0.0f32);
    for r in 0..geo.rows {
        for c in 0..geo.cols {
            let l = field.light_v(&s, geo.cell_centre(c, r));
            lo = lo.min(l);
            hi = hi.max(l);
        }
    }
    (eff, hi, lo)
}

#[test]
fn every_sheet_keeps_a_visible_cone_and_readable_text() {
    let papers = [
        None,
        Some(0x00_00_00),
        Some(0x0E_1C_21),
        Some(0x33_33_33),
        Some(0x77_77_77),
        Some(0xB0_B0_B0),
        Some(0xFF_FF_FF),
    ];
    for scheme in [Scheme::Paper, Scheme::Night] {
        for night_paper in [None, Some(0x00_00_00)] {
            for paper_colour in papers {
                let mut look = Look {
                    paper_colour,
                    scheme,
                    night_paper,
                    ..Look::default()
                };
                look.lamp.bottom.gates = BottomGates::Strict;
                let (eff, pool, corner) = pool_and_corner(&look);
                let luma = InkLuma::for_default_fg(&eff);
                let at = |lv: f32| linear_to_oklab([luma.yp(lv); 3])[0];
                let case = format!("{scheme:?} paper {paper_colour:06X?} night {night_paper:06X?}");
                // The cone: a visible lightness step between the pool and the far corner.
                let step = at(pool) - at(corner);
                assert!(step >= 0.05, "{case}: cone step {step:.3}");
                // The default ink in the pool.
                let c = contrast(luma.yp(pool), luma.ink * pool);
                assert!(c >= 3.0, "{case}: ink contrast {c:.2}");
            }
        }
    }
}

#[test]
fn a_dark_sheet_in_daylight_takes_light_ink() {
    for paper in [0x00_00_00, 0x0E_1C_21, 0x33_33_33] {
        let look = Look {
            theme: ThemeKind::Daylight,
            paper_colour: Some(paper),
            ..Look::default()
        };
        let (eff, pool, corner) = pool_and_corner(&look);
        assert!(eff.night, "{paper:06X}");
        let luma = InkLuma::for_default_fg(&eff);
        for lv in [pool, corner] {
            let c = contrast(luma.yp(lv), luma.ink * lv);
            assert!(c >= 7.0, "{paper:06X}: {c:.2}");
        }
    }
}
