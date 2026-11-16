//! T-CONTRAST (SPEC 3.11): gates G1 and G2 computed per cell from the model, for every ink
//! style, both themes and plain mode, on a 100x30 window with the cursor at the centre and
//! after a cursor sweep across the window (hysteresis).
//!
//! `cargo test -p inkterm-render --test t_contrast -- --nocapture` also prints the worked
//! contrast table of SPEC 3.5 recomputed with the final colours (recorded in docs/STACK.md).

use inkterm_render::model::contrast::{GateReport, evaluate};
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::ink::{InkLuma, InkStateMap, STATE_EMISSIVE, best_state, next_state};
use inkterm_render::model::lamp::{Follower, LampField, LampPose, LightState};
use inkterm_render::model::look::{EffectiveLook, InkStyle, Look, Preset, ThemeKind};

const COLS: u32 = 100;
const ROWS: u32 = 30;

/// Courier Prime at 15 pt: advance 1228/2048 em -> 9 x 19 px at 1x, 18 x 38 px at 2x.
fn geometry(scale: f32) -> Geometry {
    let (cw, ch) = if scale > 1.5 { (18, 38) } else { (9, 19) };
    let (w, h) = Geometry::window_for_grid(COLS, ROWS, scale, cw, ch);
    let geo = Geometry::fit(w, h, scale, cw, ch);
    assert_eq!((geo.cols, geo.rows), (COLS, ROWS));
    geo
}

/// Every style, both themes and plain mode, for both presets ("spec" = SPEC defaults, "ref" =
/// tuned toward the reference screenshots).
fn looks() -> Vec<(String, Look)> {
    let mut v = Vec::new();
    for preset in [Preset::Spec, Preset::Ref] {
        let base = Look::preset(preset);
        for theme in [ThemeKind::Lamp, ThemeKind::Daylight] {
            for style in InkStyle::ALL {
                v.push((
                    format!("{} {} {}", preset.name(), theme.name(), style.name()),
                    Look {
                        theme,
                        style,
                        ..base
                    },
                ));
            }
            v.push((
                format!("{} {} plain", preset.name(), theme.name()),
                Look {
                    theme,
                    plain: true,
                    ..base
                },
            ));
        }
    }
    v
}

fn print(name: &str, r: &GateReport) {
    let f = |v: Option<f32>| v.map_or_else(|| "  -  ".to_owned(), |v| format!("{v:5.2}"));
    println!(
        "{name:<32} G1 fan {} else {} | G2 fan {} else {} | thresholds {:?} | emissive {}/{} | {}",
        f(r.g1_fan),
        f(r.g1_else),
        f(r.g2_fan),
        f(r.g2_else),
        r.thresholds,
        r.emissive_cells,
        r.cells,
        if r.pass() { "PASS" } else { "FAIL" }
    );
}

fn static_report(geo: &Geometry, eff: &EffectiveLook, col: u32, row: u32) -> GateReport {
    let field = LampField::new(geo, eff);
    let light = LightState::single(LampPose::for_cursor(geo, eff, col as f32, row as f32));
    let mut map = InkStateMap::new(geo.cols, geo.rows);
    map.update(geo, eff, &field, &light);
    evaluate(geo, eff, &field, &light, &map)
}

#[test]
fn gates_cursor_at_centre() {
    for scale in [1.0, 2.0] {
        let geo = geometry(scale);
        for (name, look) in looks() {
            let eff = look.effective();
            let r = static_report(&geo, &eff, COLS / 2, ROWS / 2);
            print(&format!("{name} @{scale}x"), &r);
            assert!(r.pass(), "{name} at {scale}x: {r:?}");
        }
    }
}

/// Sweeps the cursor in a snake over every third row (one cell per 60 Hz frame, lamp easing
/// with the configured follower), updating the map with hysteresis each frame, then brings the
/// cursor back to the centre and lets the lamp settle (2 s).
///
/// SPEC 3.11 checks "the same scene after the cursor has been swept": the gates apply to the
/// final state, whose ink-state map carries the hysteresis history of the sweep. With
/// `every_frame` the report instead merges the minimum over every intermediate frame (cursor
/// anywhere, including next to the window edges) - an extra, non-gating diagnostic.
fn sweep_report(geo: &Geometry, eff: &EffectiveLook, every_frame: bool) -> GateReport {
    let field = LampField::new(geo, eff);
    let start = LampPose::for_cursor(geo, eff, (COLS / 2) as f32, (ROWS / 2) as f32);
    let mut map = InkStateMap::new(geo.cols, geo.rows);
    map.update(geo, eff, &field, &LightState::single(start));
    let mut follower = Follower::new(start.origin);
    let mut merged = evaluate(geo, eff, &field, &LightState::single(start), &map);
    let mut path = Vec::new();
    for row in (0..ROWS).step_by(3) {
        let cols: Vec<u32> = if row % 2 == 0 {
            (0..COLS).step_by(2).collect()
        } else {
            (0..COLS).rev().step_by(2).collect()
        };
        path.extend(cols.into_iter().map(|c| (c, row)));
    }
    path.extend((0..120).map(|_| (COLS / 2, ROWS / 2)));
    let mut last = LightState::single(start);
    for (col, row) in path {
        let target = LampPose::for_cursor(geo, eff, col as f32, row as f32);
        follower.step(target.origin, 1.0 / 60.0, eff.lamp.follow_ms);
        // Band follows the cursor row; origin is eased.
        let pose = LampPose {
            origin: follower.pos,
            row_centre_y: follower.pos[1] - (eff.lamp.drop + 0.5) * geo.cell_h,
            reading: false,
        };
        last = LightState::single(pose);
        map.update(geo, eff, &field, &last);
        if every_frame {
            merged = merged.merge(evaluate(geo, eff, &field, &last, &map));
        }
    }
    if every_frame {
        merged
    } else {
        evaluate(geo, eff, &field, &last, &map)
    }
}

#[test]
fn gates_after_cursor_sweep() {
    // SPEC 3.11: every gate on the final scene after the sweep (hysteresis history kept).
    let geo = geometry(2.0);
    for (name, look) in looks() {
        let eff = look.effective();
        let r = sweep_report(&geo, &eff, false);
        print(&format!("{name} after sweep"), &r);
        assert!(r.pass(), "{name} after sweep: {r:?}");
    }
}

#[test]
#[ignore = "diagnostic, not a SPEC 3.11 gate: fan gates with the cursor at every position of the sweep"]
fn diagnostic_fan_gates_at_every_cursor_position() {
    // Not required by the spec. With the cursor next to a window edge the vignette darkens
    // fan cells (see docs/DEVIATIONS.md D8 for the optional "vignette spares the lamp pool").
    let geo = geometry(2.0);
    for (name, look) in looks() {
        let eff = look.effective();
        let r = sweep_report(&geo, &eff, true);
        print(&format!("{name} every frame"), &r);
        assert!(r.pass(), "{name} every frame: {r:?}");
    }
}

#[test]
fn hysteresis_prevents_flicker_while_typing() {
    // Typing along the cursor row: the lamp moves one cell at a time. No cell within 20
    // columns of the cursor on its row may change state (SPEC 3.3 "Why the band").
    for preset in [Preset::Spec, Preset::Ref] {
        typing_row(Look::preset(preset).effective());
    }
}

fn typing_row(eff: EffectiveLook) {
    let geo = geometry(2.0);
    let field = LampField::new(&geo, &eff);
    let row = ROWS / 2;
    let mut map = InkStateMap::new(geo.cols, geo.rows);
    map.update(
        &geo,
        &eff,
        &field,
        &LightState::single(LampPose::for_cursor(&geo, &eff, 10.0, row as f32)),
    );
    for col in 10u32..90 {
        let before: Vec<u8> = (0..COLS).map(|c| map.get(c, row)).collect();
        map.update(
            &geo,
            &eff,
            &field,
            &LightState::single(LampPose::for_cursor(&geo, &eff, col as f32, row as f32)),
        );
        for c in col.saturating_sub(20)..(col + 20).min(COLS) {
            assert_eq!(
                before[c as usize],
                map.get(c, row),
                "cell {c} flipped with cursor at {col}"
            );
            assert_ne!(
                map.get(c, row),
                STATE_EMISSIVE,
                "cell {c} near the cursor is emissive"
            );
        }
    }
}

fn solve(luma: &InkLuma, pred: impl Fn(f32, f32) -> bool) -> f32 {
    // Smallest light*v in 0.01..2 where pred(C_dark, C_glow) holds.
    let mut lv = 0.01;
    while lv < 2.0 {
        let (d, g) = luma.contrasts(lv);
        if pred(d, g) {
            return lv;
        }
        lv += 0.0001;
    }
    lv
}

fn row(luma: &InkLuma, place: &str, lv: f32, emissive: bool, dmin: f32) {
    println!(
        "| {place} | {lv:.3} | {:.3} | {} | {:.1}:1 | {:.2}:1 |",
        luma.yp(lv),
        if emissive { "emissive" } else { "dark" },
        luma.contrast_at(lv, emissive, 1.0),
        luma.contrast_at(lv, emissive, dmin),
    );
}

#[test]
fn contrast_table() {
    for preset in [Preset::Spec, Preset::Ref] {
        table(preset);
    }
}

fn table(preset: Preset) {
    println!("\n## preset {}", preset.name());
    let geo = geometry(2.0);
    let eff = Look::preset(preset).effective();
    let field = LampField::new(&geo, &eff);
    let luma = InkLuma::for_default_fg(&eff);
    let pose = LampPose::for_cursor(&geo, &eff, (COLS / 2) as f32, (ROWS / 2) as f32);
    let light = LightState::single(pose);
    let dmin = InkStyle::Seasoned.params().density_min;
    let state = |lv: f32| best_state(&luma, lv, true) == STATE_EMISSIVE;
    println!(
        "paper Y(albedo x lamp) {:.4}, dark ink Y(ink x lamp) {:.4}, emissive Y {:.4}",
        luma.paper, luma.ink, luma.glow
    );
    println!("| Place | light*v | Yp | Ink | Contrast at density 1.0 | At Seasoned minimum 0.90 |");
    println!("|---|---|---|---|---|---|");
    let lv = field.light_v(&light, pose.origin);
    row(&luma, "Lamp origin (brightest point)", lv, state(lv), dmin);
    let cc = geo.cell_centre(COLS / 2, ROWS / 2);
    let lv = field.light_v(&light, cc);
    row(
        &luma,
        &format!("Cursor cell (d = {:.2})", field.d(&pose, cc)),
        lv,
        state(lv),
        dmin,
    );
    let up = [pose.origin[0], pose.origin[1] - 0.5 * field.ry];
    let lv = field.light_v(&light, up);
    row(&luma, "Inside the fan at d = 0.5", lv, state(lv), dmin);
    let sw = solve(&luma, |d, g| d >= g);
    row(
        &luma,
        "Switch point, fresh decision (dark side)",
        sw,
        false,
        dmin,
    );
    let hd = solve(&luma, |d, g| g <= d * eff.hysteresis);
    row(
        &luma,
        "Worst case with hysteresis (dark kept)",
        hd,
        false,
        dmin,
    );
    let he = solve(&luma, |d, g| d >= g * eff.hysteresis);
    row(
        &luma,
        "Worst case with hysteresis (emissive kept)",
        he,
        true,
        dmin,
    );
    let far = [pose.origin[0], pose.origin[1] - 2.0 * field.ry];
    let lv = field.light(&light, far);
    row(&luma, "Ambient only (d = 2, v = 1)", lv, state(lv), dmin);
    let corner = geo.cell_centre(0, 0);
    let lv = field.light_v(&light, corner);
    row(
        &luma,
        &format!("Corner cell (0,0), v = {:.2}", field.vignette(corner)),
        lv,
        state(lv),
        dmin,
    );

    for (label, look) in [
        (
            "Daylight",
            Look {
                theme: ThemeKind::Daylight,
                ..Look::preset(preset)
            },
        ),
        (
            "Plain (lamp theme)",
            Look {
                plain: true,
                ..Look::preset(preset)
            },
        ),
    ] {
        let eff = look.effective();
        let field = LampField::new(&geo, &eff);
        let luma = InkLuma::for_default_fg(&eff);
        for (place, p) in [("centre", geo.window_centre()), ("corner cell", corner)] {
            let lv = field.light_v(&light, p);
            println!(
                "{label} {place}: Yp {:.3}, dark ink {:.1}:1 at 1.0, Seasoned {:.2}:1, Fresh {:.2}:1, Worn {:.2}:1",
                luma.yp(lv),
                luma.contrast_at(lv, false, 1.0),
                luma.contrast_at(lv, false, 0.90),
                luma.contrast_at(lv, false, 0.94),
                luma.contrast_at(lv, false, 0.78),
            );
        }
    }
    // Sanity: the next_state helper agrees with the solved hysteresis bounds.
    assert_eq!(next_state(&luma, hd + 0.001, 0, eff.hysteresis, true), 0);
}
