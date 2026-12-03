//! Shape of the bottom lamp's cone (SPEC 3.3.2), CPU model only: straight edges through the
//! fixture, a penumbra that widens linearly with the distance, `E(r)` of a point source, no
//! ridge at the cursor row and a cone that leaves the top corners dark when narrow.

use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::lamp::{LampField, LampPose, LightState, illuminance};
use inkterm_render::model::look::Look;

const COLS: u32 = 100;
const ROWS: u32 = 30;

fn setup(ha: f32, tilt: f32) -> (Geometry, LampField, LightState) {
    let (w, h) = Geometry::window_for_grid(COLS, ROWS, 2.0, 18, 38);
    let geo = Geometry::fit(w, h, 2.0, 18, 38);
    let mut look = Look::default();
    look.lamp.bottom.half_angle = ha;
    look.lamp.bottom.tilt = tilt;
    let eff = look.effective();
    let field = LampField::new(&geo, &eff);
    let pose = LampPose::for_cursor(&geo, &eff, (COLS / 2) as f32, (ROWS / 2) as f32);
    (geo, field, LightState::single(pose))
}

/// Light at polar offset `(r, phi)` from the fixture; `phi` is measured from the beam axis,
/// positive to the right (screen y is down).
fn at_polar(field: &LampField, light: &LightState, r: f32, phi: f32) -> f32 {
    let t = field.tilt + phi;
    let o = light.a.origin;
    field.light(light, [o[0] + r * t.sin(), o[1] - r * t.cos()])
}

/// The angle (radians, from the beam axis, towards `side` = -1 / +1) at which the cone term at
/// radius `r` falls to `level` (1 = lit, 0 = dark), by bisection. The light is
/// `E (spill + (1 - spill) cone P)`, so `E` and `P` are divided out of it first.
fn crossing(field: &LampField, light: &LightState, r: f32, side: f32, level: f32) -> f32 {
    let e = illuminance(r * r, field.height);
    let cone = |phi: f32| {
        let v = (at_polar(field, light, r, side * phi) - field.ambient) / (field.brightness * e);
        let p = f32::midpoint(1.0, phi.cos());
        ((v - field.spill) / ((1.0 - field.spill) * p)).clamp(0.0, 1.0)
    };
    let (mut lo, mut hi) = (0.0f32, std::f32::consts::FRAC_PI_2 + 0.8);
    for _ in 0..60 {
        let m = f32::midpoint(lo, hi);
        if cone(m) > level {
            lo = m;
        } else {
            hi = m;
        }
    }
    f32::midpoint(lo, hi)
}

/// Least-squares line through the origin `y = k x` and its R^2 (against the mean).
fn fit_through_origin(pts: &[(f32, f32)]) -> (f32, f32) {
    let sxx: f32 = pts.iter().map(|p| p.0 * p.0).sum();
    let sxy: f32 = pts.iter().map(|p| p.0 * p.1).sum();
    let k = sxy / sxx;
    let mean = pts.iter().map(|p| p.1).sum::<f32>() / pts.len() as f32;
    let ss_res: f32 = pts.iter().map(|p| (p.1 - k * p.0).powi(2)).sum();
    let ss_tot: f32 = pts.iter().map(|p| (p.1 - mean).powi(2)).sum();
    (k, 1.0 - ss_res / ss_tot.max(1e-12))
}

/// Ordinary least squares `y = a + b x`, returns `(b, R^2)`.
fn fit_line(pts: &[(f32, f32)]) -> (f32, f32) {
    let n = pts.len() as f32;
    let mx = pts.iter().map(|p| p.0).sum::<f32>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f32>() / n;
    let sxx: f32 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f32 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let b = sxy / sxx;
    let ss_res: f32 = pts
        .iter()
        .map(|p| (p.1 - (my + b * (p.0 - mx))).powi(2))
        .sum();
    let ss_tot: f32 = pts.iter().map(|p| (p.1 - my).powi(2)).sum();
    (b, 1.0 - ss_res / ss_tot.max(1e-12))
}

/// The 50% points of the angular profile lie on a straight line through the fixture: in
/// Cartesian coordinates relative to the fixture, `(x, y)` of the half-level crossing at
/// radii from 150 px to the window diagonal fit `y = k x` with R^2 > 0.995.
#[test]
fn straight_edge_through_the_fixture() {
    for (ha, tilt) in [
        (44.0, 0.0),
        (56.0, 0.0),
        (44.0, 20.0),
        (56.0, -20.0),
        (44.0, -20.0),
    ] {
        let (geo, field, light) = setup(ha, tilt);
        let diag = (geo.window_w as f32).hypot(geo.window_h as f32);
        for side in [-1.0f32, 1.0] {
            let mut pts = Vec::new();
            let mut r = 150.0;
            while r < 0.9 * diag {
                let phi = crossing(&field, &light, r, side, 0.5);
                // Point relative to the fixture, in a frame where the line is y = k x.
                let t = field.tilt + side * phi;
                pts.push((r * t.cos(), r * t.sin()));
                r += 60.0;
            }
            let (k, r2) = fit_through_origin(&pts);
            // The crossing is at the half angle: tan(ha + tilt side).
            let want = (side * ha.to_radians() + field.tilt).tan();
            assert!(r2 > 0.995, "ha {ha} tilt {tilt} side {side}: R^2 {r2}");
            assert!(
                (k.atan() - want.atan()).abs() < 0.5f32.to_radians(),
                "ha {ha} tilt {tilt} side {side}: angle {} vs {}",
                k.atan().to_degrees(),
                want.atan().to_degrees()
            );
        }
    }
}

/// The 10-90% width of the penumbra grows linearly with the distance, slope about
/// `2 tan(edge)`-ish (the smoothstep 10-90% span is 0.59 of its full `2 * edge` width).
#[test]
fn penumbra_widens_linearly_with_the_distance() {
    let (geo, field, light) = setup(56.0, 0.0);
    let diag = (geo.window_w as f32).hypot(geo.window_h as f32);
    let mut pts = Vec::new();
    let mut r = 120.0;
    while r < 0.9 * diag {
        let a10 = crossing(&field, &light, r, 1.0, 0.9);
        let a90 = crossing(&field, &light, r, 1.0, 0.1);
        pts.push((r, r * (a90 - a10)));
        r += 50.0;
    }
    let (slope, r2) = fit_line(&pts);
    assert!(r2 > 0.99, "R^2 {r2}");
    // Smoothstep 10..90% spans 0.5898 of the full width 2 * edge.
    let want = 2.0 * field.edge * 0.5898;
    assert!(
        (slope / want - 1.0).abs() < 0.15,
        "slope {slope} vs {want} (2 tan edge = {})",
        2.0 * field.edge.tan()
    );
    assert!(pts.last().unwrap().1 > 2.5 * pts.first().unwrap().1);
}

/// `E(r)` on the beam axis is the inverse-square cosine law of a source at height `h`:
/// `(1 + r^2/h^2)^-1.5` within 1e-4 (the profile `P` and the cone are 1 on the axis).
#[test]
fn illuminance_matches_the_law_on_the_axis() {
    let (_, field, light) = setup(56.0, 0.0);
    for r in [0.0f32, 50.0, 150.0, 290.0, 600.0, 1200.0] {
        let f = (at_polar(&field, &light, r, 0.0) - field.ambient) / field.brightness;
        let want = (1.0 + r * r / (field.height * field.height)).powf(-1.5);
        assert!((f - want).abs() < 1e-4, "r {r}: {f} vs {want}");
    }
}

/// No ridge at the cursor row: the vertical second derivative along the cursor row equals
/// that of the neighbouring rows (no band), and the light does not peak on the row. Sampled
/// in 0.25 px steps on columns inside and outside the cone.
#[test]
fn no_horizon_ridge_at_the_cursor_row() {
    for (ha, tilt) in [
        (34.0, 0.0),
        (56.0, 0.0),
        (76.0, 0.0),
        (90.0, 0.0),
        (40.0, 30.0),
    ] {
        let (geo, field, light) = setup(ha, tilt);
        let ch = geo.cell_h;
        let row_y = light.a.row_centre_y;
        for col in [1u32, 20, 35, 50, 65, 80, COLS - 2] {
            let x = geo.cell_centre(col, 0)[0];
            let at = |dy: f32| field.light(&light, [x, row_y + dy]);
            let d2 = |y: f32| (at(y + 0.25) - 2.0 * at(y) + at(y - 0.25)).abs();
            let (mut on_row, mut near) = (0.0f32, 0.0f32);
            let mut y = -3.0 * ch;
            while y <= 3.0 * ch {
                if y.abs() < 0.5 * ch {
                    on_row = on_row.max(d2(y));
                } else {
                    near = near.max(d2(y));
                }
                y += 0.25;
            }
            assert!(
                on_row <= near.max(1e-6) * 1.5 + 1e-6,
                "ridge at ha {ha} tilt {tilt} col {col}: {on_row} vs {near}"
            );
            // No lit stripe: the cursor row does not enter the field at all (a vertical
            // maximum where the column crosses the cone edge may fall on any row).
            let mut moved = light;
            moved.a.row_centre_y += 10.0 * ch;
            assert!(
                (field.light(&moved, [x, row_y]) - at(0.0)).abs() < 1e-6,
                "ha {ha} col {col}: the field depends on the cursor row"
            );
        }
    }
}

/// At a half angle of 36 or less the fixture is centred, the top-row corners are outside the
/// cone: beyond the half angle (cone term below one half; at 36 the corner sits in the
/// penumbra's dark half, at 28 and below it is fully dark).
#[test]
fn narrow_cone_leaves_the_top_corners_dark() {
    for ha in [20.0f32, 28.0, 36.0] {
        let (geo, field, light) = setup(ha, 0.0);
        let y = geo.cell_centre(0, 0)[1];
        for c in [0, COLS - 1] {
            let p = [geo.cell_centre(c, 0)[0], y];
            let o = light.a.origin;
            let phi = ((p[0] - o[0]).abs()).atan2(o[1] - p[1]).to_degrees();
            let cone = field.fan(&light.a, p);
            assert!(
                phi > ha && cone < 0.5,
                "ha {ha} corner {c}: phi {phi}, cone {cone}"
            );
            if ha <= 28.0 {
                assert!(cone < 0.01, "ha {ha} corner {c}: cone {cone}");
            }
        }
    }
}

/// "Carry the light higher" (owner, 2026-11-17): at the default 56 degrees the cone visibly
/// reaches the top edge. Measured criterion for `BOTTOM_HEIGHT_FRAC`: on the beam axis at the
/// window's top edge the light `f` is 0.35..0.45 of `f` at the bottom cursor row (>= 0.35 so
/// the top is lit, <= 0.45 so the falloff stays visible and does not go flat). Reading mode
/// stays `2.5 h`.
#[test]
fn light_reaches_the_top_edge_with_a_visible_falloff() {
    let (geo, field, _) = setup(56.0, 0.0);
    let eff = Look::default().effective();
    let pose = LampPose::for_cursor(&geo, &eff, (COLS / 2) as f32, (ROWS - 1) as f32);
    let light = LightState::single(pose);
    let f = |y: f32| (field.light(&light, [pose.origin[0], y]) - field.ambient) / field.brightness;
    let ratio = f(0.0) / f(pose.row_centre_y);
    assert!((0.35..=0.45).contains(&ratio), "top / cursor row = {ratio}");
    // The real top corner (column 0, y 0): inside the 56 degree cone, lower than the axis
    // but still lit.
    let corner_x = geo.cell_centre(0, 0)[0];
    let corner = (field.light(&light, [corner_x, 0.0]) - field.ambient) / field.brightness;
    assert!(corner > 0.2 && corner < f(0.0), "top corner f = {corner}");
    // Reading mode keeps 2.5 h.
    let reading = LampPose::reading_for(&geo, &eff);
    let at_r = |r: f32| {
        (field.light(
            &LightState::single(reading),
            [reading.origin[0], reading.origin[1] - r],
        ) - field.ambient)
            / field.brightness
    };
    let want = illuminance(900.0 * 900.0, field.height * 2.5);
    assert!((at_r(900.0) - want).abs() < 1e-4);
}
