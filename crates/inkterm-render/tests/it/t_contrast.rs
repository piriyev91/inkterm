//! T-CONTRAST (SPEC 3.11): gates G1 and G2 computed per cell from the model, for every ink
//! style, both themes and plain mode, on a 100x30 window with the cursor at the centre and
//! after a cursor sweep across the window (hysteresis).
//!
//! `cargo test -p inkterm-render --test t_contrast -- --nocapture` also prints the worked
//! contrast table of SPEC 3.5 recomputed with the final colours (recorded in docs/STACK.md).

use inkterm_render::model::color::hex;
use inkterm_render::model::contrast::{GateReport, evaluate};
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::ink::{InkLuma, InkStateMap, STATE_EMISSIVE, best_state, next_state};
use inkterm_render::model::lamp::{Follower, LampField, LampPose, LightState};
use inkterm_render::model::look::{
    BottomGates, EffectiveLook, GateSet, InkStyle, LampModel, LampParams, Look, NIGHT_INK, Preset,
    Scheme, ThemeKind, gates_floor,
};
use inkterm_render::model::palette::NIGHT_INK_PALETTE;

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

/// The default look with the fan model (SPEC 3.3; "spec" in the reports below).
fn fan_look() -> Look {
    let mut look = Look::preset(Preset::Spec);
    look.lamp.model = LampModel::Fan;
    look
}

/// Every style, both themes and plain mode, for the bottom model (default), the fan model
/// ("spec") and the "ref" preset (fan, tuned toward the reference screenshots).
fn looks() -> Vec<(String, Look)> {
    let mut v = Vec::new();
    for (name, base) in [
        ("bottom", Look::preset(Preset::Spec)),
        ("spec", fan_look()),
        ("ref", Look::preset(Preset::Ref)),
    ] {
        for theme in [ThemeKind::Lamp, ThemeKind::Daylight] {
            for style in InkStyle::ALL {
                v.push((
                    format!("{name} {} {}", theme.name(), style.name()),
                    Look {
                        theme,
                        style,
                        ..base
                    },
                ));
            }
            v.push((
                format!("{name} {} plain", theme.name()),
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

/// SPEC 3.11 "Increase contrast": ink Clean, vignette 0, `light >= 0.40` everywhere, so dark
/// ink reaches 4.5:1 on the whole sheet and emissive ink never triggers. Both presets, cursor
/// at the centre and in a corner.
#[test]
fn increase_contrast_gives_dark_ink_at_4_5_everywhere() {
    let geo = geometry(2.0);
    for preset in [Preset::Spec, Preset::Ref] {
        let eff = Look {
            increase_contrast: true,
            ..Look::preset(preset)
        }
        .effective();
        assert_eq!(eff.style, InkStyle::Clean);
        assert!(eff.vignette.abs() < f32::EPSILON);
        let luma = InkLuma::for_default_fg(&eff);
        for (col, row) in [(COLS / 2, ROWS / 2), (0, 0), (COLS - 1, ROWS - 1)] {
            let field = LampField::new(&geo, &eff);
            let light =
                LightState::single(LampPose::for_cursor(&geo, &eff, col as f32, row as f32));
            let mut map = InkStateMap::new(geo.cols, geo.rows);
            map.update(&geo, &eff, &field, &light);
            for r in 0..ROWS {
                for c in 0..COLS {
                    let lv = field.light_v(&light, geo.cell_centre(c, r));
                    assert!(lv >= 0.40 - 1e-4, "{preset:?} light {lv} at ({c},{r})");
                    assert_ne!(map.get(c, r), STATE_EMISSIVE);
                    let k = luma.contrast_at(lv, false, 1.0);
                    assert!(k >= 4.5, "{preset:?} contrast {k} at ({c},{r})");
                }
            }
        }
    }
}

/// Proposal under review (docs/DEVIATIONS.md D52): `half_angle = 45` with the other "spec"
/// defaults. Every gate for every style and theme, static and after the sweep; typing along
/// the cursor row flips no cell within 20 columns and leaves none of them emissive; prints the
/// fan-edge geometry next to the cursor (`-- --nocapture`).
#[test]
fn proposal_half_angle_45() {
    let geo = geometry(2.0);
    for (name, look) in looks().into_iter().filter(|(n, _)| n.starts_with("spec ")) {
        let mut look = look;
        look.lamp.half_angle = 45.0;
        let eff = look.effective();
        let r = static_report(&geo, &eff, COLS / 2, ROWS / 2);
        print(&format!("{name} ha45 centre"), &r);
        assert!(r.pass(), "{name} ha45 centre: {r:?}");
        let r = sweep_report(&geo, &eff, false);
        print(&format!("{name} ha45 after sweep"), &r);
        assert!(r.pass(), "{name} ha45 after sweep: {r:?}");
    }
    let mut look = Look::default();
    look.lamp.half_angle = 45.0;
    let eff = look.effective();
    typing_row(eff);
    // Where the fan edge (theta = half_angle +- edge) crosses the rows at and above the
    // cursor, in columns from the cursor; the cursor row itself is lit by the band.
    let l = eff.lamp;
    let cell_ratio = geo.cell_h / geo.cell_w;
    for rows_above in 0..4u32 {
        let dy = l.drop + 0.5 + rows_above as f32;
        let at = |deg: f32| dy * deg.to_radians().tan() * cell_ratio;
        println!(
            "ha45: {rows_above} rows above the cursor the fan edge runs from {:.1} to {:.1} columns off the cursor",
            at(l.half_angle - l.edge),
            at(l.half_angle + l.edge)
        );
    }
}

/// Diagnostic for D52 (printed, not a gate): while typing a whole line, how many cells of the
/// three rows above the cursor change ink state within 20 columns of the cursor, for
/// `half_angle` 76, 45 and 56 with candidate `drop` / `core_radius` / `band_height` values.
#[test]
fn diagnostic_rows_above_while_typing() {
    let geo = geometry(2.0);
    for (ha, drop, core, band) in [
        (76.0, 3.5, 4.0, 0.9),
        (45.0, 3.5, 4.0, 0.9),
        (45.0, 3.5, 6.0, 0.9),
        (45.0, 3.5, 4.0, 3.0),
        (45.0, 5.0, 6.0, 0.9),
        (45.0, 5.0, 8.0, 0.9),
        (45.0, 6.0, 8.0, 0.9),
        (45.0, 2.5, 5.0, 2.0),
        (45.0, 4.0, 6.0, 2.5),
        (56.0, 3.5, 4.0, 0.9),
        (56.0, 3.5, 4.0, 1.5),
        (56.0, 3.5, 4.0, 2.0),
        (56.0, 3.5, 4.0, 2.5),
        (56.0, 3.5, 4.0, 3.0),
    ] {
        let mut look = Look::default();
        look.lamp.half_angle = ha;
        look.lamp.drop = drop;
        look.lamp.core_radius = core;
        look.lamp.band_height = band;
        let eff = look.effective();
        let field = LampField::new(&geo, &eff);
        let row = ROWS / 2;
        let mut map = InkStateMap::new(geo.cols, geo.rows);
        map.update(
            &geo,
            &eff,
            &field,
            &LightState::single(LampPose::for_cursor(&geo, &eff, 10.0, row as f32)),
        );
        let mut flips = 0;
        for col in 11u32..90 {
            let before = map.clone();
            map.update(
                &geo,
                &eff,
                &field,
                &LightState::single(LampPose::for_cursor(&geo, &eff, col as f32, row as f32)),
            );
            for r in row - 3..row {
                for c in col.saturating_sub(20)..(col + 20).min(COLS) {
                    if before.get(c, r) != map.get(c, r) {
                        flips += 1;
                    }
                }
            }
        }
        let r = static_report(&geo, &eff, COLS / 2, ROWS / 2);
        println!(
            "ha {ha} drop {drop} core {core} band {band}: {flips} flips in the 3 rows above within 20 columns over 79 keys; gates {}",
            if r.pass() { "pass" } else { "FAIL" }
        );
    }
}

/// Proposal under review (docs/DEVIATIONS.md D53): a gate of 4.5:1 at density 1.0 outside the
/// fan. Prints G1 outside the fan (static, cursor at the centre, and after the sweep) for
/// `ambient` x emissive luminance x `half_angle` 76 / 45, Seasoned, lamp theme, "spec" preset
/// otherwise, and which combinations reach 4.5 (`-- --nocapture`). Not a gate.
#[test]
fn proposal_shadow_gate_4_5() {
    use std::fmt::Write as _;
    let geo = geometry(2.0);
    for ha in [76.0, 45.0] {
        for hyst in [1.10, 1.0] {
            for ambient in [0.16, 0.25, 0.35, 0.45, 0.6] {
                let mut row = format!("ha {ha} hysteresis {hyst:.2} ambient {ambient:.2}:");
                for y in [None, Some(0.60), Some(0.70), Some(0.80), Some(0.95)] {
                    let mut look = Look::default();
                    look.lamp.half_angle = ha;
                    look.lamp.ambient = ambient;
                    look.glow_hysteresis = hyst;
                    look.emissive_y = y;
                    let eff = look.effective();
                    let s = static_report(&geo, &eff, COLS / 2, ROWS / 2);
                    let w = sweep_report(&geo, &eff, false);
                    let g = s.g1_else.unwrap_or(99.0).min(w.g1_else.unwrap_or(99.0));
                    let mark = if g >= 4.5 { "*" } else { " " };
                    let _ = write!(
                        row,
                        "  Y {}: {g:.2}{mark}",
                        y.map_or_else(|| "0.50".to_owned(), |v| format!("{v:.2}"))
                    );
                }
                println!("{row}");
            }
        }
    }
}

/// D53 continued: the binary dark/emissive switch keeps the minimum outside the fan below
/// 4.5:1 for any emissive luminance (the minimum sits at the switch point), so the gate is
/// reached only when no cell is dark enough to switch: `ambient` high with a weaker vignette.
#[test]
fn proposal_shadow_gate_without_switch() {
    let geo = geometry(2.0);
    for ha in [76.0, 45.0] {
        for (ambient, vignette) in [
            (0.36, 0.0),
            (0.40, 0.0),
            (0.45, 0.30),
            (0.60, 0.30),
            (0.60, 0.55),
        ] {
            let mut look = Look::default();
            look.lamp.half_angle = ha;
            look.lamp.ambient = ambient;
            look.vignette = Some(vignette);
            let eff = look.effective();
            let s = static_report(&geo, &eff, COLS / 2, ROWS / 2);
            let w = sweep_report(&geo, &eff, false);
            let g = s.g1_else.unwrap_or(99.0).min(w.g1_else.unwrap_or(99.0));
            println!(
                "ha {ha} ambient {ambient:.2} vignette {vignette:.2}: G1 outside the fan {g:.2}{} (emissive cells {})",
                if g >= 4.5 { " >= 4.5" } else { "" },
                s.emissive_cells
            );
        }
    }
}

/// The two lamp-cone candidates of the M2 demo (D52), each also with the soft lamp (D55), and
/// the spec preset with the soft lamp: every gate for every style and theme
/// (cursor at the centre and after the sweep), typing along the cursor row flips nothing near
/// the cursor; with the lamp eased at 120 Hz while a whole line is typed, no cell of the cursor
/// row and the three rows above changes ink state within 10 columns of the cursor and none
/// within 20 columns flips more than once (prints every flip).
#[test]
fn lamp_candidates_a_and_b() {
    use inkterm_render::model::look::LampCandidate;
    use inkterm_render::skin::Skin;
    let geo = geometry(2.0);
    for (cand, soft) in [
        (LampCandidate::Spec, true),
        (LampCandidate::A, false),
        (LampCandidate::A, true),
        (LampCandidate::B, false),
        (LampCandidate::B, true),
    ] {
        for (name, look) in looks().into_iter().filter(|(n, _)| n.starts_with("spec ")) {
            let mut look = look;
            look.lamp = cand.apply(look.lamp);
            look.lamp.soft = soft;
            let eff = look.effective();
            let s = static_report(&geo, &eff, COLS / 2, ROWS / 2);
            let w = sweep_report(&geo, &eff, false);
            print(
                &format!("cand {} soft={soft} {name} centre", cand.name()),
                &s,
            );
            print(
                &format!("cand {} soft={soft} {name} sweep", cand.name()),
                &w,
            );
            assert!(s.pass() && w.pass(), "candidate {cand:?} {name}");
        }
        let mut look = Look::default();
        look.lamp = cand.apply(look.lamp);
        look.lamp.soft = soft;
        let eff = look.effective();
        typing_row(eff);
        let row = ROWS / 2;
        let mut skin = Skin::new();
        skin.set_layout(&geo, &eff);
        skin.set_cursor(&geo, &eff, Some((10, row)));
        skin.snap();
        skin.update_map(&geo, &eff);
        let mut flips = 0;
        let mut near = 0;
        let mut per_cell: std::collections::HashMap<(u32, u32), u32> =
            std::collections::HashMap::new();
        for col in 11u32..90 {
            skin.set_cursor(&geo, &eff, Some((col, row)));
            for _ in 0..9 {
                let before = skin.map().clone();
                skin.step(&eff, 1.0 / 120.0);
                skin.update_map(&geo, &eff);
                for r in row - 3..=row {
                    for c in col.saturating_sub(20)..(col + 20).min(COLS) {
                        if before.get(c, r) != skin.map().get(c, r) {
                            flips += 1;
                            *per_cell.entry((c, r)).or_insert(0) += 1;
                            if c.abs_diff(col) <= 10 {
                                near += 1;
                            }
                            println!(
                                "cand {}: cell ({c},{r}) {} -> {} with the cursor at {col}",
                                cand.name(),
                                before.get(c, r),
                                skin.map().get(c, r)
                            );
                        }
                    }
                }
            }
        }
        println!(
            "cand {} soft={soft}: {flips} ink flips (cursor row and 3 rows above, +-20 columns, eased lamp), {near} within 10 columns",
            cand.name()
        );
        assert_eq!(near, 0, "candidate {cand:?}: flips next to the cursor");
        assert!(
            per_cell.values().all(|n| *n <= 1),
            "candidate {cand:?}: a cell flipped back and forth"
        );
    }
}

/// Fan-edge geometry of the default lamp (SPEC 3.3 "Why the band", recorded in docs/STACK.md):
/// for rows 1..5 above and below the cursor (100x30 at 2x, cursor at the centre, snapped lamp),
/// the first column distance where `theta` passes `half_angle` (centre of the soft fan edge)
/// and where the fresh ink decision turns emissive, and the band term at the cell centre.
#[test]
fn diagnostic_fan_edge_crossings() {
    for preset in [Preset::Spec] {
        let geo = geometry(2.0);
        let eff = Look::preset(preset).effective();
        let field = LampField::new(&geo, &eff);
        let luma = InkLuma::for_default_fg(&eff);
        let (cc, cr) = (COLS / 2, ROWS / 2);
        let pose = LampPose::for_cursor(&geo, &eff, cc as f32, cr as f32);
        let light = LightState::single(pose);
        println!(
            "\n## fan crossings, half_angle {} edge {} band_height {} soft {}",
            eff.lamp.half_angle, eff.lamp.edge, eff.lamp.band_height, eff.lamp.soft
        );
        println!("| Row | band | fan edge (theta = half_angle) at | dark -> emissive at |");
        println!("|---|---|---|---|");
        for dr in [-5i32, -4, -3, -2, -1, 1, 2, 3, 4, 5] {
            let r = u32::try_from(i32::try_from(cr).unwrap() + dr).unwrap();
            let p0 = geo.cell_centre(cc, r);
            let band = (-((p0[1] - pose.row_centre_y) / (eff.lamp.band_height * geo.cell_h))
                .powi(2))
            .exp();
            let mut edge = None;
            let mut switch = None;
            for dc in 0..COLS / 2 {
                let p = geo.cell_centre(cc + dc, r);
                if edge.is_none() && LampField::theta(&pose, p).to_degrees() > eff.lamp.half_angle {
                    edge = Some(dc);
                }
                if switch.is_none()
                    && best_state(&luma, field.light_v(&light, p), true) == STATE_EMISSIVE
                {
                    switch = Some(dc);
                }
            }
            let fmt = |v: Option<u32>| {
                v.map_or("never (within 49)".to_owned(), |c| format!("{c} columns"))
            };
            println!(
                "| {} {} | {band:.2} | {} | {} |",
                dr.unsigned_abs(),
                if dr < 0 { "above" } else { "below" },
                fmt(edge),
                fmt(switch)
            );
        }
    }
}

/// SPEC 3.11 "Bottom lamp gates": with the bottom model (default) every cell of the sheet meets
/// G1 >= 7:1 and G2 >= 4.5:1 (Worn >= 3.0:1) in the lamp theme, with zero emissive cells, for
/// the cursor at the centre, in the four corner cells (first / last column, top / bottom row),
/// in reading mode and with the fixture carried over the whole window. Prints the computed
/// floor and the minimum G1 / G2 per style and theme with the cell where it sits (recorded in
/// docs/STACK.md). A 2x2 split does not exist before M4; unfocused sheets get the same field
/// and floor, so the focused-sheet scenes cover them.
#[allow(clippy::too_many_lines, reason = "one table of scenes and its checks")]
#[test]
fn bottom_gates_everywhere() {
    use inkterm_render::model::ink::InkStateMap as Map;
    let geo = geometry(2.0);
    let mut base = Look::preset(Preset::Spec);
    assert_eq!(
        base.lamp.model,
        LampModel::Bottom,
        "bottom is the default model"
    );
    // Strict gates (`--lamp-gates strict`); the default has no floor (Q17, see below).
    base.lamp.bottom.gates = BottomGates::Strict;
    let eff0 = base.effective();
    println!(
        "\n## bottom model: floor {:.4} (gates; formula {:.4})",
        eff0.floor,
        gates_floor(eff0.theme.paper, eff0.light_colour)
    );
    assert!(eff0.floor > 0.5 && eff0.floor < 0.9, "floor {}", eff0.floor);
    // Light states: cursor scenes, reading mode, carried fixture on a grid over the window.
    let mut states: Vec<(String, LightState)> = Vec::new();
    for (c, r) in [
        (COLS / 2, ROWS / 2),
        (0, 0),
        (COLS - 1, 0),
        (0, ROWS - 1),
        (COLS - 1, ROWS - 1),
    ] {
        states.push((
            format!("cursor ({c},{r})"),
            LightState::single(LampPose::for_cursor(&geo, &eff0, c as f32, r as f32)),
        ));
    }
    states.push((
        "reading".to_owned(),
        LightState::single(LampPose::reading_for(&geo, &eff0)),
    ));
    for i in 0..=6 {
        for j in 0..=4 {
            let m = [
                geo.window_w as f32 * i as f32 / 6.0,
                geo.window_h as f32 * j as f32 / 4.0,
            ];
            states.push((
                format!("carried ({:.0},{:.0})", m[0], m[1]),
                LightState::single(LampPose::carried(&geo, &eff0, m)),
            ));
        }
    }
    let mut looks: Vec<(String, Look)> = Vec::new();
    for theme in [ThemeKind::Lamp, ThemeKind::Daylight] {
        for style in InkStyle::ALL {
            looks.push((
                format!("bottom {} {}", theme.name(), style.name()),
                Look {
                    theme,
                    style,
                    ..base
                },
            ));
        }
        looks.push((
            format!("bottom {} plain", theme.name()),
            Look {
                theme,
                plain: true,
                ..base
            },
        ));
    }
    println!("| Look | min G1 (cell, scene) | min G2 (cell, scene) | gates |");
    println!("|---|---|---|---|");
    for (name, look) in looks {
        let eff = look.effective();
        let field = LampField::new(&geo, &eff);
        let luma = InkLuma::for_default_fg(&eff);
        let dmin = eff.style.params().density_min;
        let g2_gate = if eff.style == InkStyle::Worn {
            3.0
        } else {
            4.5
        };
        let mut min1 = (f32::MAX, (0, 0), String::new());
        let mut min2 = (f32::MAX, (0, 0), String::new());
        for (scene, light) in &states {
            let mut map = Map::new(geo.cols, geo.rows);
            map.update(&geo, &eff, &field, light);
            for r in 0..ROWS {
                for c in 0..COLS {
                    assert_ne!(
                        map.get(c, r),
                        STATE_EMISSIVE,
                        "{name} {scene} ({c},{r}) emissive"
                    );
                    let lv = field.light_v(light, geo.cell_centre(c, r));
                    let g1 = luma.contrast_at(lv, false, 1.0);
                    let g2 = luma.contrast_at(lv, false, dmin);
                    if g1 < min1.0 {
                        min1 = (g1, (c, r), scene.clone());
                    }
                    if g2 < min2.0 {
                        min2 = (g2, (c, r), scene.clone());
                    }
                }
            }
        }
        println!(
            "| {name} | {:.2} ({:?}, {}) | {:.2} ({:?}, {}) | 7 / {g2_gate} |",
            min1.0, min1.1, min1.2, min2.0, min2.1, min2.2
        );
        assert!(min1.0 >= 7.0, "{name}: G1 {min1:?}");
        assert!(min2.0 >= g2_gate, "{name}: G2 {min2:?}");
    }
    // Without the floor (the design mock) the darkest cells fall below the gates: the floor
    // is what makes them pass.
    let mut mock = base;
    mock.lamp.bottom.gates = BottomGates::Mock;
    let eff = mock.effective();
    let field = LampField::new(&geo, &eff);
    let luma = InkLuma::for_default_fg(&eff);
    let light = LightState::single(LampPose::for_cursor(&geo, &eff, 0.0, ROWS as f32 - 1.0));
    let worst = (0..ROWS)
        .flat_map(|r| (0..COLS).map(move |c| (c, r)))
        .map(|(c, r)| luma.contrast_at(field.light_v(&light, geo.cell_centre(c, r)), false, 1.0))
        .fold(f32::MAX, f32::min);
    println!(
        "floor off (mock), cursor bottom-left: darkest dark-ink cell {worst:.2}:1 at density 1.0"
    );
}

/// Midway variant (`--lamp-gates midway`): G1 >= 4.5:1 and G2 >= 3.0:1 at the style minimum
/// (Worn 2.0:1) on every cell with zero emissive cells, cursor at the centre and in the
/// corners and in reading mode. Prints the floor and the minima.
#[test]
fn bottom_midway_gates() {
    let geo = geometry(2.0);
    let mut base = Look::preset(Preset::Spec);
    base.lamp.bottom.gates = BottomGates::Midway;
    let eff0 = base.effective();
    println!("\n## bottom midway: floor {:.4}", eff0.floor);
    let mut states = vec![LightState::single(LampPose::reading_for(&geo, &eff0))];
    for (c, r) in [
        (COLS / 2, ROWS / 2),
        (0, 0),
        (COLS - 1, 0),
        (0, ROWS - 1),
        (COLS - 1, ROWS - 1),
    ] {
        states.push(LightState::single(LampPose::for_cursor(
            &geo, &eff0, c as f32, r as f32,
        )));
    }
    for style in InkStyle::ALL {
        let eff = Look { style, ..base }.effective();
        let field = LampField::new(&geo, &eff);
        let luma = InkLuma::for_default_fg(&eff);
        let dmin = eff.style.params().density_min;
        let g2_gate = if style == InkStyle::Worn { 2.0 } else { 3.0 };
        let (mut m1, mut m2) = (f32::MAX, f32::MAX);
        for light in &states {
            let mut map = InkStateMap::new(geo.cols, geo.rows);
            map.update(&geo, &eff, &field, light);
            for r in 0..ROWS {
                for c in 0..COLS {
                    assert_ne!(map.get(c, r), STATE_EMISSIVE, "{style:?} ({c},{r})");
                    let lv = field.light_v(light, geo.cell_centre(c, r));
                    m1 = m1.min(luma.contrast_at(lv, false, 1.0));
                    m2 = m2.min(luma.contrast_at(lv, false, dmin));
                }
            }
        }
        println!("midway {}: G1 {m1:.2}, G2 {m2:.2}", style.name());
        assert!(m1 >= 4.5 && m2 >= g2_gate, "{style:?}: {m1} {m2}");
    }
}

/// Default bottom model (Q17: no floor, corners as dark as the design mock, dark ink only):
/// measures the worst G1 (density 1.0) and G2 (style minimum x `ink.darkness`, capped at 1.0)
/// per style over the cursor at the centre and in the four corner cells and reading mode, with
/// the cell where each sits, and asserts the relaxed regression floors (`RELAXED_GATES`).
/// Zero emissive cells: the bottom model never uses emissive ink.
#[test]
fn bottom_relaxed_gates() {
    use inkterm_render::model::look::RELAXED_GATES;
    let geo = geometry(2.0);
    let base = Look::preset(Preset::Spec);
    let eff0 = base.effective();
    assert!(
        eff0.floor.abs() < f32::EPSILON && !eff0.glow,
        "default: no floor, dark ink only"
    );
    let mut states = vec![(
        "reading".to_owned(),
        LightState::single(LampPose::reading_for(&geo, &eff0)),
    )];
    for (c, r) in [
        (COLS / 2, ROWS / 2),
        (0, 0),
        (COLS - 1, 0),
        (0, ROWS - 1),
        (COLS - 1, ROWS - 1),
    ] {
        states.push((
            format!("cursor ({c},{r})"),
            LightState::single(LampPose::for_cursor(&geo, &eff0, c as f32, r as f32)),
        ));
    }
    println!("\n## bottom default (no floor), darkness {}", eff0.darkness);
    println!("| Style | G1 worst (cell, scene) | G2 worst (cell, scene) | asserted floors |");
    println!("|---|---|---|---|");
    for style in InkStyle::ALL {
        let eff = Look { style, ..base }.effective();
        let field = LampField::new(&geo, &eff);
        let luma = InkLuma::for_default_fg(&eff);
        let dmin = (eff.style.params().density_min * eff.darkness).min(1.0);
        let mut m1 = (f32::MAX, (0, 0), String::new());
        let mut m2 = (f32::MAX, (0, 0), String::new());
        for (scene, light) in &states {
            let mut map = InkStateMap::new(geo.cols, geo.rows);
            map.update(&geo, &eff, &field, light);
            for r in 0..ROWS {
                for c in 0..COLS {
                    assert_ne!(map.get(c, r), STATE_EMISSIVE, "{style:?} {scene} ({c},{r})");
                    let lv = field.light_v(light, geo.cell_centre(c, r));
                    let g1 = luma.contrast_at(lv, false, 1.0);
                    let g2 = luma.contrast_at(lv, false, dmin);
                    if g1 < m1.0 {
                        m1 = (g1, (c, r), scene.clone());
                    }
                    if g2 < m2.0 {
                        m2 = (g2, (c, r), scene.clone());
                    }
                }
            }
        }
        let g2_floor = if style == InkStyle::Worn {
            RELAXED_GATES.2
        } else {
            RELAXED_GATES.1
        };
        println!(
            "| {} | {:.2} ({:?}, {}) | {:.2} ({:?}, {}) | {} / {} |",
            style.name(),
            m1.0,
            m1.1,
            m1.2,
            m2.0,
            m2.1,
            m2.2,
            RELAXED_GATES.0,
            g2_floor
        );
        assert!(m1.0 >= RELAXED_GATES.0, "{style:?} G1 {m1:?}");
        assert!(m2.0 >= g2_floor, "{style:?} G2 {m2:?}");
    }
    // Typing along a row and moving the cursor never flips an ink state (dark only).
    typing_row(eff0);
}

/// The relaxed gates of the default (mock) bottom model hold for every live half angle and
/// tilt (Cmd+Option+[ / ] and , / .) over 20..90 x -30..30 for a fixture at the left, centre
/// and right: the cone only moves light around inside the sheet, the darkest cells stay at
/// ambient x vignette. Dark ink everywhere.
#[test]
fn bottom_relaxed_gates_any_angle() {
    use inkterm_render::model::look::RELAXED_GATES;
    let geo = geometry(2.0);
    let mut worst = (f32::MAX, String::new());
    for style in [InkStyle::Fresh, InkStyle::Worn] {
        {
            for ha in [20.0, 28.0, 36.0, 44.0, 56.0, 76.0, 90.0] {
                for tilt in [-30.0, 0.0, 30.0] {
                    let mut look = Look::preset(Preset::Spec);
                    look.style = style;
                    look.lamp.bottom.half_angle = ha;
                    look.lamp.bottom.tilt = tilt;
                    let eff = look.effective();
                    let field = LampField::new(&geo, &eff);
                    let luma = InkLuma::for_default_fg(&eff);
                    let dmin = (eff.style.params().density_min * eff.darkness).min(1.0);
                    let g2_floor = if style == InkStyle::Worn {
                        RELAXED_GATES.2
                    } else {
                        RELAXED_GATES.1
                    };
                    for (c, r) in [
                        (COLS / 2, ROWS / 2),
                        (0, 0),
                        (COLS - 1, ROWS - 1),
                        (0, ROWS - 1),
                    ] {
                        let light = LightState::single(LampPose::for_cursor(
                            &geo, &eff, c as f32, r as f32,
                        ));
                        let mut map = InkStateMap::new(geo.cols, geo.rows);
                        map.update(&geo, &eff, &field, &light);
                        for row in 0..ROWS {
                            for col in 0..COLS {
                                assert_ne!(map.get(col, row), STATE_EMISSIVE);
                                let lv = field.light_v(&light, geo.cell_centre(col, row));
                                let g1 = luma.contrast_at(lv, false, 1.0);
                                let g2 = luma.contrast_at(lv, false, dmin);
                                let at = format!(
                                    "{style:?} ha {ha} tilt {tilt} cursor ({c},{r}) cell ({col},{row})"
                                );
                                assert!(g1 >= RELAXED_GATES.0, "G1 {g1} {at}");
                                assert!(g2 >= g2_floor, "G2 {g2} {at}");
                                if g2 < worst.0 {
                                    worst = (g2, at);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    println!("bottom any angle: worst G2 {:.2} at {}", worst.0, worst.1);
}

// ---- Night scheme (SPEC 1.1, 2.4, 3; D298, D301, D307, D312) --------------------------------

/// The default lamp in the night scheme (bottom model, `"mock"` floor).
fn night_look() -> Look {
    Look {
        scheme: Scheme::Night,
        ..Look::preset(Preset::Spec)
    }
}

/// Night looks of the gate tests: the bottom model with each floor, and the fan model.
fn night_looks() -> Vec<(String, Look)> {
    let base = night_look();
    let mut out = Vec::new();
    for gates in [BottomGates::Mock, BottomGates::Midway, BottomGates::Strict] {
        let mut look = base;
        look.lamp.bottom.gates = gates;
        out.push((format!("night bottom {}", gates.name()), look));
    }
    out.push((
        "night fan".to_owned(),
        Look {
            lamp: LampParams {
                model: LampModel::Fan,
                ..base.lamp
            },
            ..base
        },
    ));
    out
}

/// Section 3 of the night spec: contrast of the default ink and of the 16 palette inks at the
/// lamp places of the bottom model (cursor and fixture under column 50, default lamp, 1x).
/// Prints the table; asserts the default ink holds 7:1 in the lit area.
#[test]
fn night_contrast_table() {
    let geo = geometry(1.0);
    let eff = night_look().effective();
    let field = LampField::new(&geo, &eff);
    let light = LightState::single(LampPose::for_cursor(&geo, &eff, 50.0, 29.0));
    let places: [(&str, (u32, u32)); 6] = [
        ("centre (50,29)", (50, 29)),
        ("pool (50,24)", (50, 24)),
        ("mid (25,10)", (25, 10)),
        ("top centre (50,0)", (50, 0)),
        ("top-left (0,0)", (0, 0)),
        ("low-left (0,29)", (0, 29)),
    ];
    let lv: Vec<f32> = places
        .iter()
        .map(|(_, (c, r))| field.light_v(&light, geo.cell_centre(*c, *r)))
        .collect();
    println!("\n## night paper and light (1x, fixture column 50)");
    for ((name, _), l) in places.iter().zip(&lv) {
        println!("{name:<20} L {l:.3}");
    }
    let off = Look {
        lamp_enabled: Some(false),
        ..night_look()
    }
    .effective();
    let luma_fg = InkLuma::for_default_fg(&eff);
    let mut inks: Vec<(String, u32)> = vec![("default".to_owned(), NIGHT_INK)];
    inks.extend(
        NIGHT_INK_PALETTE
            .iter()
            .enumerate()
            .map(|(i, &c)| (format!("{i}"), c)),
    );
    println!("| ink | centre | pool | mid | top centre | top-left | low-left | lamp off |");
    println!("|---|---|---|---|---|---|---|---|");
    let mut default_row = Vec::new();
    for (name, rgb) in &inks {
        let luma = InkLuma::for_ink(&eff, hex(*rgb));
        let luma_off = InkLuma::for_ink(&off, hex(*rgb));
        let cells: Vec<f32> = lv
            .iter()
            .map(|&l| luma.contrast_at(l, false, 1.0))
            .collect();
        let off_c = luma_off.contrast_at(1.0, false, 1.0);
        println!(
            "| {name} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} |",
            cells[0], cells[1], cells[2], cells[3], cells[4], cells[5], off_c
        );
        if name == "default" {
            default_row = cells;
        }
    }
    let _ = luma_fg;
    assert!(
        default_row[0] >= 7.0 && default_row[2] >= 7.0,
        "default ink at the centre and mid falloff: {default_row:?}"
    );
}

/// Night relaxed gates (D312): the worst cell of the `"mock"` bottom model and of the fan model,
/// every style, 1x and 2x, the centre and after a sweep. Measures the worst G1 and G2 (Worn
/// apart, its G2 threshold is lower), asserts them against `NIGHT_RELAXED_GATES` and no emissive
/// cell.
#[test]
fn night_relaxed_gates() {
    use inkterm_render::model::look::NIGHT_RELAXED_GATES;
    let (rg1, rg2, rg2_worn) = NIGHT_RELAXED_GATES;
    // Worst (G1, G2) over the cases, Worn G2 kept apart.
    let mut worst: [(f32, String, f32); 3] =
        std::array::from_fn(|_| (f32::MAX, String::new(), 0.0));
    for scale in [1.0, 2.0] {
        let geo = geometry(scale);
        for (name, base) in night_looks()
            .into_iter()
            .filter(|(n, _)| n == "night fan" || n.ends_with("mock"))
        {
            for style in InkStyle::ALL {
                let eff = Look { style, ..base }.effective();
                assert_eq!(eff.gates, GateSet::NightRelaxed, "{name}");
                let r = static_report(&geo, &eff, COLS / 2, ROWS / 2);
                let s = sweep_report(&geo, &eff, false);
                print(&format!("{name} {style:?} @{scale}x centre"), &r);
                print(&format!("{name} {style:?} @{scale}x swept"), &s);
                assert_eq!(r.emissive_cells + s.emissive_cells, 0, "{name} {style:?}");
                for rep in [&r, &s] {
                    let g1 = rep
                        .g1_fan
                        .unwrap_or(f32::MAX)
                        .min(rep.g1_else.unwrap_or(f32::MAX));
                    let g2 = rep
                        .g2_fan
                        .unwrap_or(f32::MAX)
                        .min(rep.g2_else.unwrap_or(f32::MAX));
                    if g1 < worst[0].0 {
                        worst[0] = (g1, name.clone(), scale);
                    }
                    if style == InkStyle::Worn {
                        if g2 < worst[2].0 {
                            worst[2] = (g2, name.clone(), scale);
                        }
                    } else if g2 < worst[1].0 {
                        worst[1] = (g2, name.clone(), scale);
                    }
                }
            }
        }
    }
    println!(
        "\n## night relaxed worst: G1 {:.2} ({} @{}x), G2 {:.2} ({} @{}x), Worn G2 {:.2} ({} @{}x)",
        worst[0].0,
        worst[0].1,
        worst[0].2,
        worst[1].0,
        worst[1].1,
        worst[1].2,
        worst[2].0,
        worst[2].1,
        worst[2].2
    );
    assert!(worst[0].0 >= rg1, "G1 {} below {rg1}", worst[0].0);
    assert!(worst[1].0 >= rg2, "G2 {} below {rg2}", worst[1].0);
    assert!(
        worst[2].0 >= rg2_worn,
        "Worn G2 {} below {rg2_worn}",
        worst[2].0
    );
}

/// Night midway gates: 4.5:1 / 3.0:1 everywhere with the night floor 0.3059 (D312).
#[test]
fn night_midway_gates() {
    let geo = geometry(2.0);
    for (name, look) in night_looks()
        .into_iter()
        .filter(|(n, _)| n.ends_with("midway"))
    {
        let eff = look.effective();
        assert_eq!(eff.gates, GateSet::Midway, "{name}");
        println!("\n## {name}: floor {:.4}", eff.floor);
        assert!(
            (eff.floor - 0.3059).abs() / 0.3059 < 0.02,
            "floor {}",
            eff.floor
        );
        for style in InkStyle::ALL {
            let eff = Look { style, ..look }.effective();
            let r = static_report(&geo, &eff, COLS / 2, ROWS / 2);
            let s = sweep_report(&geo, &eff, false);
            print(&format!("{name} {style:?} centre"), &r);
            print(&format!("{name} {style:?} swept"), &s);
            assert!(r.pass() && s.pass(), "{name} {style:?}");
            assert_eq!(r.emissive_cells + s.emissive_cells, 0);
        }
    }
}

/// Night strict gates: 7:1 / 4.5:1 everywhere with the night floor 0.6911 (D301, D312).
#[test]
fn night_strict_gates() {
    let geo = geometry(2.0);
    let (name, look) = night_looks()
        .into_iter()
        .find(|(n, _)| n.ends_with("strict"))
        .expect("strict night look");
    let eff = look.effective();
    println!("\n## {name}: floor {:.4}", eff.floor);
    assert!(
        (eff.floor - 0.6911).abs() / 0.6911 < 0.02,
        "floor {}",
        eff.floor
    );
    for style in InkStyle::ALL {
        let eff = Look { style, ..look }.effective();
        let r = static_report(&geo, &eff, COLS / 2, ROWS / 2);
        let s = sweep_report(&geo, &eff, false);
        print(&format!("{name} {style:?} centre"), &r);
        print(&format!("{name} {style:?} swept"), &s);
        assert!(r.pass() && s.pass(), "{name} {style:?}");
        assert_eq!(r.emissive_cells + s.emissive_cells, 0);
    }
}

/// Plain mode in the night scheme: uniform `#3A3A3A` paper, light text, the 7:1 / 4.5:1 column.
#[test]
fn plain_night() {
    let geo = geometry(2.0);
    let eff = Look {
        plain: true,
        ..night_look()
    }
    .effective();
    assert_eq!(eff.gates, GateSet::Table);
    let r = static_report(&geo, &eff, COLS / 2, ROWS / 2);
    print("plain night", &r);
    assert!(r.pass(), "{r:?}");
}

/// Increase contrast in the night scheme: light >= 0.40 everywhere, default ink >= 4.5:1.
#[test]
fn increase_contrast_night() {
    let geo = geometry(2.0);
    let eff = Look {
        increase_contrast: true,
        ..night_look()
    }
    .effective();
    let r = static_report(&geo, &eff, COLS / 2, ROWS / 2);
    print("increase contrast night", &r);
    let worst = r
        .g1_fan
        .unwrap_or(f32::MAX)
        .min(r.g1_else.unwrap_or(f32::MAX));
    assert!(worst >= 4.5, "worst G1 {worst}: {r:?}");
}
