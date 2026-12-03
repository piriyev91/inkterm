//! T-LOT and T-MARK for the Lottie layer (M9 `WP1d`, `docs/specs/lottie.md` section 2,
//! `docs/specs/result-mark.md` section 3): `lottie_features`, `lottie_counts`, `lottie_normalise`,
//! `assets_notice`, `mark_clips`, `mark_fail_bake`, the colour modes (`lottie_tones`) and the
//! T-GOLD `lottie_marks` (both clips at four frames each, drawn by the real GPU path).
//!
//! Recorded data (`tests/data/lottie_bounds.json`, `tests/data/lottie_frames.json`) is compared;
//! `INKTERM_RECORD=1` rewrites it. The golden `tests/golden/lottie_marks.png` honours
//! `INKTERM_UPDATE_GOLDEN=1` and `INKTERM_SKIP_PIXEL_GOLDENS` as the other goldens. Tests that need
//! the owner's `assets/lottie-src/` (never committed) or `node` skip with a message when absent.

#![allow(
    clippy::float_cmp,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::print_stderr,
    reason = "test harness: setup failures must fail the test"
)]

use crate::common;

use std::path::{Path, PathBuf};
use std::process::Command;

use image::{Rgba, RgbaImage};
use inkterm_render::gpu::{Gpu, read_buffer};
use inkterm_render::lottie::{
    Bounds, Clip, ColourMode, Flattener, MARK_FAIL_JSON, MARK_OK_JSON, Place, geometry_hash,
    luminance, mark_fail, mark_ok, measure_bounds, srgb_to_linear, tone_linear,
};
use inkterm_render::stroke::{
    Atlas, AtlasLayout, Counts, Draw, FigureGeometry, Job, StrokeLayer, slot_caps,
};
use serde_json::Value;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn recording() -> bool {
    std::env::var("INKTERM_RECORD").is_ok_and(|v| v == "1")
}

/// `shasum -a 256` of a file (macOS base tool; no hashing crate in the graph).
fn sha256(path: &Path) -> String {
    let out = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(path)
        .output()
        .expect("shasum");
    assert!(out.status.success(), "shasum failed for {}", path.display());
    String::from_utf8(out.stdout)
        .expect("utf8")
        .split_whitespace()
        .next()
        .expect("hash")
        .to_owned()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The clips as the two mark consumers see them.
fn marks() -> [(&'static str, &'static [u8], &'static Clip); 2] {
    [
        ("mark-ok", MARK_OK_JSON, mark_ok().expect("mark-ok parses")),
        (
            "mark-fail",
            MARK_FAIL_JSON,
            mark_fail().expect("mark-fail parses"),
        ),
    ]
}

/// Every `assets/lottie/*.json` present (the M10 actors join the checks when they ship).
fn shipped() -> Vec<PathBuf> {
    let dir = repo().join("assets/lottie");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("assets/lottie")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    v.sort();
    v
}

// ---- lottie_features ----------------------------------------------------------------------

#[derive(Default, Debug)]
struct Inventory {
    shape_layers: usize,
    null_layers: usize,
    other_layers: usize,
    parented: usize,
    fills: usize,
    gradients: usize,
    strokes: usize,
    trims: usize,
    expressions: usize,
    effects: usize,
    forbidden: Vec<String>,
    stroke_ends: Vec<(i64, i64)>,
}

/// Walks the Lottie JSON as data: counts the inventory and records every forbidden construct.
fn walk(v: &Value, inv: &mut Inventory, path: &str) {
    match v {
        Value::Object(m) => {
            for (k, c) in m {
                // An expression is a string under `x`; easing handles are numbers or arrays.
                if k == "x" && c.is_string() {
                    inv.expressions += 1;
                }
                if k == "ef" {
                    inv.effects += 1;
                }
                if matches!(k.as_str(), "masksProperties" | "tm" | "td" | "tt" | "tp")
                    || (k == "hasMask" && c.as_bool() == Some(true))
                {
                    inv.forbidden.push(format!("{path}/{k}"));
                }
                if matches!(k.as_str(), "rx" | "ry" | "rz" | "or") {
                    inv.forbidden
                        .push(format!("{path}/{k} (split 3D rotation)"));
                }
                if k == "ddd" && c.as_i64() != Some(0) {
                    inv.forbidden.push(format!("{path}/ddd = {c}"));
                }
                if k == "bm" && c.as_i64().unwrap_or(0) != 0 {
                    inv.forbidden.push(format!("{path}/bm = {c}"));
                }
                walk(c, inv, &format!("{path}/{k}"));
            }
            if let Some(ty) = m.get("ty").and_then(Value::as_str) {
                match ty {
                    "fl" => inv.fills += 1,
                    "gf" => inv.gradients += 1,
                    "st" => {
                        inv.strokes += 1;
                        let lc = m.get("lc").and_then(Value::as_i64).unwrap_or(0);
                        let lj = m.get("lj").and_then(Value::as_i64).unwrap_or(0);
                        inv.stroke_ends.push((lc, lj));
                    }
                    "tm" => inv.trims += 1,
                    "rp" | "gs" | "gr_" => inv.forbidden.push(format!("{path}: shape type {ty}")),
                    _ => {}
                }
            }
        }
        Value::Array(a) => {
            for (i, c) in a.iter().enumerate() {
                walk(c, inv, &format!("{path}[{i}]"));
            }
        }
        _ => {}
    }
}

fn inventory(bytes: &[u8]) -> (Inventory, Value) {
    let json: Value = serde_json::from_slice(bytes).expect("json");
    let mut inv = Inventory::default();
    walk(&json, &mut inv, "");
    if let Some(layers) = json["layers"].as_array() {
        for l in layers {
            match l["ty"].as_i64() {
                Some(4) => inv.shape_layers += 1,
                Some(3) => inv.null_layers += 1,
                _ => inv.other_layers += 1,
            }
            if l.get("parent").is_some() {
                inv.parented += 1;
            }
        }
    }
    // Image assets: an asset with a file path, or any asset at all with `p` (precomps have `layers`).
    for a in json["assets"].as_array().into_iter().flatten() {
        if a.get("p").is_some() || a.get("u").is_some() {
            inv.forbidden.push("image asset".into());
        }
    }
    (inv, json)
}

/// Every whole and half frame of a clip, the way the sink is called while playing.
fn sweep(clip: &Clip) -> Vec<f64> {
    let mut v = Vec::new();
    let mut f = clip.in_frame();
    while f < clip.out_frame() {
        v.push(f);
        v.push(f + 0.5);
        f += 1.0;
    }
    v.push(clip.last_frame());
    v
}

/// T-LOT `lottie_features`: every shipped file parses with velato; no forbidden construct; the
/// mark inventories hold; the sink sees exactly one (top-level) clip, no layer, no image and only
/// opaque strokes in every frame.
#[test]
fn lottie_features() {
    let files = shipped();
    assert!(files.len() >= 2, "mark-ok and mark-fail are shipped");
    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(path).unwrap();
        let (inv, json) = inventory(&bytes);
        assert_eq!(inv.expressions, 0, "{name}: no expression (`x`)");
        assert_eq!(inv.effects, 0, "{name}: no `ef` array");
        assert!(inv.forbidden.is_empty(), "{name}: {:?}", inv.forbidden);
        assert_eq!(inv.other_layers, 0, "{name}: shape and null layers only");
        assert_eq!(
            json["ddd"].as_i64().unwrap_or(0),
            0,
            "{name}: composition ddd"
        );
        let clip = Clip::parse(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut fl = Flattener::new();
        for mode in [ColourMode::Own, ColourMode::Tones] {
            for f in sweep(&clip) {
                let a = fl.flatten(&clip, f, Place::IDENTITY, mode).anomalies;
                assert!(a.is_clean(), "{name} frame {f} ({mode:?}): {a:?}");
            }
        }
    }
    // The inventories of FR-MARK-4.
    let (ok, _) = inventory(MARK_OK_JSON);
    assert_eq!((ok.shape_layers, ok.null_layers), (6, 3), "mark-ok layers");
    assert_eq!(
        (ok.fills, ok.strokes, ok.trims),
        (19, 8, 0),
        "mark-ok shapes"
    );
    assert!(ok.parented > 0, "mark-ok parenting");
    let (fail, _) = inventory(MARK_FAIL_JSON);
    assert_eq!(fail.shape_layers, 4, "mark-fail layers");
    assert_eq!(
        (fail.fills, fail.strokes, fail.trims),
        (4, 2, 2),
        "mark-fail shapes"
    );
    assert_eq!(
        fail.expressions + fail.effects,
        0,
        "mark-fail is baked (D246)"
    );
    for inv in [&ok, &fail] {
        assert!(
            inv.stroke_ends.iter().all(|e| *e == (2, 2)),
            "round caps and joins: {:?}",
            inv.stroke_ends
        );
    }
}

/// The sink's rules on small synthetic clips: stroke opacity, colour modes, gradients.
fn tiny(shape_item: &str, layer_opacity: u32) -> String {
    format!(
        r#"{{"v":"5.5.2","fr":30,"ip":0,"op":10,"w":100,"h":100,"ddd":0,"assets":[],"layers":[
{{"ddd":0,"ind":1,"ty":4,"nm":"a","sr":1,"ks":{{"o":{{"a":0,"k":{layer_opacity}}},"r":{{"a":0,"k":0}},
"p":{{"a":0,"k":[0,0,0]}},"a":{{"a":0,"k":[0,0,0]}},"s":{{"a":0,"k":[100,100,100]}}}},"ao":0,
"shapes":[{{"ty":"gr","it":[
{{"ty":"rc","d":1,"s":{{"a":0,"k":[40,40]}},"p":{{"a":0,"k":[50,50]}},"r":{{"a":0,"k":0}}}},
{shape_item},
{{"ty":"tr","p":{{"a":0,"k":[0,0]}},"a":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},"r":{{"a":0,"k":0}},"o":{{"a":0,"k":100}}}}
]}}],"ip":0,"op":10,"st":0,"bm":0}}]}}"#
    )
}

fn fill_item(rgb: [f32; 3]) -> String {
    format!(
        r#"{{"ty":"fl","c":{{"a":0,"k":[{},{},{},1]}},"o":{{"a":0,"k":100}},"r":1}}"#,
        rgb[0], rgb[1], rgb[2]
    )
}

fn stroke_item(opacity: u32) -> String {
    format!(
        r#"{{"ty":"st","c":{{"a":0,"k":[1,0,0,1]}},"o":{{"a":0,"k":{opacity}}},"w":{{"a":0,"k":4}},"lc":2,"lj":2}}"#
    )
}

fn first_paint(g: &FigureGeometry) -> inkterm_render::stroke::Paint {
    match &g.draws[0] {
        Draw::Fill { paint, .. } | Draw::Stroke { paint, .. } => *paint,
    }
}

/// D248 and the sink's anomaly counters on synthetic clips.
#[test]
fn lottie_sink_rules() {
    let mut fl = Flattener::new();
    // An opaque stroke is clean and gives capsules of the width.
    let clip = Clip::parse(tiny(&stroke_item(100), 100).as_bytes()).expect("parse");
    let f = fl.flatten(&clip, 0.0, Place::IDENTITY, ColourMode::Own);
    assert!(f.anomalies.is_clean(), "{:?}", f.anomalies);
    match &f.geometry.draws[0] {
        Draw::Stroke { segs, .. } => {
            assert!(
                segs.iter()
                    .all(|s| (s.hw - 2.0).abs() < 1e-5 && s.alpha == 1.0)
            );
            // a closed rectangle: four sides
            assert!(segs.len() >= 4, "{}", segs.len());
        }
        d @ Draw::Fill { .. } => panic!("expected a stroke, got {d:?}"),
    }
    // The transform scales the width (mean of the axis scales).
    let f = fl.flatten(
        &clip,
        0.0,
        Place {
            scale: 3.0,
            offset: [0.0, 0.0],
        },
        ColourMode::Own,
    );
    match &f.geometry.draws[0] {
        Draw::Stroke { segs, .. } => assert!((segs[0].hw - 6.0).abs() < 1e-4),
        d @ Draw::Fill { .. } => panic!("{d:?}"),
    }
    // A translucent stroke paint, or a translucent layer, is counted.
    for (op, layer) in [(50, 100), (100, 50)] {
        let clip = Clip::parse(tiny(&stroke_item(op), layer).as_bytes()).expect("parse");
        let a = fl
            .flatten(&clip, 0.0, Place::IDENTITY, ColourMode::Own)
            .anomalies;
        assert_eq!(a.translucent_strokes, 1, "paint {op}, layer {layer}: {a:?}");
    }
    // A translucent fill is fine (folded into the paint opacity).
    let clip = Clip::parse(tiny(&fill_item([1.0, 0.0, 0.0]), 50).as_bytes()).expect("parse");
    let f = fl.flatten(&clip, 0.0, Place::IDENTITY, ColourMode::Own);
    assert!(f.anomalies.is_clean());
    assert!((first_paint(&f.geometry).opacity - 0.5).abs() < 1e-6);
}

/// T-LOT `lottie_tones`: own colours are sRGB to linear; tones follow FR-LOT-3 by luminance, are
/// opaque greys, and a gradient takes the mean of its stops. That a dark stroke stays dark over a
/// light fill (the occlusion rule the tones rely on) is checked at the GPU level by
/// `source_over_stroke_and_fill_order` in `t_stroke.rs` (~:1251).
#[test]
fn lottie_tones() {
    let mut fl = Flattener::new();
    let colours: [([f32; 3], f32); 5] = [
        ([1.0, 1.0, 1.0], 0.94),    // white: highlights
        ([1.0, 0.69, 0.22], 0.62),  // #FFB139 (Y 0.53): body
        ([0.97, 0.49, 0.25], 0.62), // #F77E41 (Y 0.35): body
        ([1.0, 0.0, 0.0], 0.30),    // red (Y 0.21): outline tier
        ([0.0, 0.0, 0.0], 0.30),
    ];
    for (rgb, tone) in colours {
        let clip = Clip::parse(tiny(&fill_item(rgb), 100).as_bytes()).expect("parse");
        let own = first_paint(
            &fl.flatten(&clip, 0.0, Place::IDENTITY, ColourMode::Own)
                .geometry,
        );
        for k in 0..3 {
            assert!(
                (own.rgb[k] - srgb_to_linear(rgb[k])).abs() < 1e-5,
                "own {rgb:?}"
            );
        }
        assert!((own.opacity - 1.0).abs() < 1e-6);
        let t = first_paint(
            &fl.flatten(&clip, 0.0, Place::IDENTITY, ColourMode::Tones)
                .geometry,
        );
        assert!(
            t.rgb.iter().all(|v| (v - t.rgb[0]).abs() < 1e-6),
            "grey {t:?}"
        );
        assert!(
            (t.rgb[0] - srgb_to_linear(tone)).abs() < 1e-5,
            "{rgb:?}: tone {} want {}",
            t.rgb[0],
            srgb_to_linear(tone)
        );
        assert!((t.opacity - 1.0).abs() < 1e-6, "tones are opaque");
    }
    // The tier boundaries by luminance.
    assert!(tone_linear(luminance([1.0; 3])) > tone_linear(0.4));
    // A gradient is the mean of its stops: black -> white is the mean linear 0.5, luminance 0.5.
    let grad = r#"{"ty":"gf","o":{"a":0,"k":100},"r":1,"s":{"a":0,"k":[0,0]},"e":{"a":0,"k":[100,0]},"t":1,
"g":{"p":2,"k":{"a":0,"k":[0,0,0,0,1,1,1,1]}}}"#;
    let clip = Clip::parse(tiny(grad, 100).as_bytes()).expect("parse");
    let own = first_paint(
        &fl.flatten(&clip, 0.0, Place::IDENTITY, ColourMode::Own)
            .geometry,
    );
    assert!(
        (own.rgb[0] - 0.5).abs() < 1e-5,
        "mean of stops (linear): {own:?}"
    );
    let t = first_paint(
        &fl.flatten(&clip, 0.0, Place::IDENTITY, ColourMode::Tones)
            .geometry,
    );
    assert!((t.rgb[0] - srgb_to_linear(0.62)).abs() < 1e-5, "{t:?}");
}

// ---- recorded data --------------------------------------------------------------------------

fn data_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// Compares `fresh` with the recorded JSON (or writes it with `INKTERM_RECORD=1`).
fn recorded(name: &str, fresh: &Value) -> Value {
    let path = data_path(name);
    if recording() {
        let mut s = serde_json::to_string_pretty(fresh).unwrap();
        s.push('\n');
        std::fs::write(&path, s).unwrap();
    }
    serde_json::from_str(&read(&path)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn rect_json(r: [f64; 4]) -> Value {
    Value::from(r.iter().map(|v| round3(*v)).collect::<Vec<_>>())
}

fn rect_of(v: &Value) -> [f64; 4] {
    let a = v.as_array().expect("rect");
    [0, 1, 2, 3].map(|i| a[i].as_f64().expect("number"))
}

/// The drawing box at the 32 pt maximum, scale 2, in a 72 px slot (D238): `Place` and the box size.
fn slot_place(b: &Bounds) -> (Place, [f64; 2]) {
    let h_px = 64.0;
    let w_px = h_px * (b.drawing[2] - b.drawing[0]) / (b.drawing[3] - b.drawing[1]);
    let origin = [(72.0 - w_px) / 2.0, (72.0 - h_px) / 2.0];
    (Place::fit(b.drawing, h_px, origin), [w_px, h_px])
}

/// The composition frames of the geometry snapshot (FR-MARK-9 `mark_clips`).
const HASH_FRAMES: [(&str, [f64; 4]); 2] = [
    ("mark-ok", [0.0, 30.0, 60.0, 119.0]),
    ("mark-fail", [0.0, 15.0, 30.0, 59.0]),
];

// ---- mark_clips and lottie_counts ---------------------------------------------------------

/// Counts of one flattened frame.
fn counts_at(fl: &mut Flattener, clip: &Clip, f: f64, place: Place) -> Counts {
    fl.flatten(clip, f, place, ColourMode::Own)
        .geometry
        .counts()
}

/// The maxima of every whole frame and every 30 fps sample of a clip (at the slot place).
fn maxima(clip: &Clip, place: Place) -> Counts {
    let mut fl = Flattener::new();
    let mut m = Counts {
        instances: 0,
        fan_vertices: 0,
        draws: 0,
    };
    let mut frames = sweep(clip);
    let mut t = 0.0;
    while t <= clip.seconds() + 1e-9 {
        frames.push(clip.frame_at(t));
        t += 1.0 / 30.0;
    }
    for f in frames {
        let c = counts_at(&mut fl, clip, f, place);
        m.instances = m.instances.max(c.instances);
        m.fan_vertices = m.fan_vertices.max(c.fan_vertices);
        m.draws = m.draws.max(c.draws);
    }
    m
}

/// The per-slot caps divided by 1.25 (FR-MARK-5, `lottie_counts`).
fn margin_caps() -> Counts {
    let c = slot_caps(1);
    Counts {
        instances: c.instances * 4 / 5,
        fan_vertices: c.fan_vertices * 4 / 5,
        draws: c.draws * 4 / 5,
    }
}

/// T-LOT `lottie_counts` for the mark clips: the maxima over every frame at the 32 pt drawing box,
/// scale 2, stay 1.25x below the per-slot caps (292 instances, 585 fan vertices, 64 draws).
#[test]
fn lottie_counts() {
    let want = margin_caps();
    assert_eq!(
        (want.instances, want.fan_vertices, want.draws),
        (233, 468, 51),
        "FR-MARK-5: at most 233, 468 and 51"
    );
    for (name, _, clip) in marks() {
        let b = measure_bounds(clip).expect("bounds");
        let (place, _) = slot_place(&b);
        let m = maxima(clip, place);
        eprintln!("lottie_counts {name}: {m:?} (limits {want:?})");
        assert!(m.fits(want), "{name}: {m:?} over {want:?}");
    }
}

/// T-MARK `mark_clips`: both clips parse and match FR-MARK-4 (`lottie_features` holds the
/// inventory); the recorded visible bounds and drawing boxes equal a fresh measurement and
/// `k <= 1.4`; the drawing box fits the slot; the counts stay within the caps (`lottie_counts`);
/// the shipped files match the embedded bytes and ASSETS.md; the geometry hashes at the fixed
/// frames equal the recorded ones and two runs are identical.
#[test]
fn mark_clips() {
    let assets = read(&repo().join("assets/ASSETS.md"));
    let mut bounds = serde_json::Map::new();
    let mut frames = serde_json::Map::new();
    let mut fresh_all = Vec::new();
    for (name, bytes, clip) in marks() {
        // The embedded bytes are the shipped file, and ASSETS.md lists its hash.
        let file = repo().join(format!("assets/lottie/{name}.json"));
        assert_eq!(
            std::fs::read(&file).unwrap(),
            bytes,
            "{name}: embedded == shipped"
        );
        let sha = sha256(&file);
        assert!(
            assets.contains(&sha),
            "{name}: sha256 {sha} is not in assets/ASSETS.md"
        );
        // 2.0 s at the clip's own length; the artboard is what FR-MARK-4 lists.
        assert!((clip.seconds() - 2.0).abs() < 1e-9, "{name}: 2.0 s");
        let want_size = if name == "mark-ok" {
            [480.0, 608.0]
        } else {
            [512.0, 512.0]
        };
        assert_eq!(clip.size(), want_size, "{name}: artboard");
        let want_fr = if name == "mark-ok" { 60.0 } else { 30.0 };
        assert_eq!(clip.frame_rate(), want_fr, "{name}: frame rate");

        let b = measure_bounds(clip).expect("bounds");
        assert!(b.k() <= 1.4, "{name}: k = {}", b.k());
        assert!(
            b.k() >= 1.0 - 1e-9,
            "{name}: drawing box contains the visible bounds"
        );
        assert!(
            b.visible[0] >= b.drawing[0] - 1e-6 && b.visible[2] <= b.drawing[2] + 1e-6,
            "{name}: visible inside drawing"
        );
        bounds.insert(
            name.into(),
            serde_json::json!({
                "visible": rect_json(b.visible),
                "drawing": rect_json(b.drawing),
                "k": round3(b.k()),
            }),
        );
        let (place, size) = slot_place(&b);
        assert!(
            size[0] <= 72.0 - 4.0,
            "{name}: drawing box {size:?} fits the 72 px slot"
        );
        let mut fl = Flattener::new();
        let mut per = serde_json::Map::new();
        let hashes = HASH_FRAMES.iter().find(|(n, _)| *n == name).unwrap().1;
        for f in hashes {
            let g = fl.flatten(clip, f, place, ColourMode::Own).geometry;
            let again = fl.flatten(clip, f, place, ColourMode::Own).geometry;
            assert_eq!(g, again, "{name} frame {f}: deterministic");
            let c = g.counts();
            per.insert(
                format!("{f}"),
                serde_json::json!({
                    "instances": c.instances,
                    "fan_vertices": c.fan_vertices,
                    "draws": c.draws,
                    "hash": format!("{:016x}", geometry_hash(&g)),
                }),
            );
        }
        frames.insert(name.into(), Value::Object(per));
        fresh_all.push((name, b));
    }
    // Recorded bounds equal a fresh measurement (3 decimals).
    let rec = recorded("lottie_bounds.json", &Value::Object(bounds));
    for (name, b) in &fresh_all {
        for (key, fresh) in [("visible", b.visible), ("drawing", b.drawing)] {
            let want = rect_of(&rec[*name][key]);
            for i in 0..4 {
                assert!(
                    (want[i] - fresh[i]).abs() < 0.002,
                    "{name} {key}[{i}]: recorded {} fresh {}",
                    want[i],
                    fresh[i]
                );
            }
        }
        assert!(
            (rec[*name]["k"].as_f64().unwrap() - b.k()).abs() < 0.002,
            "{name}: k"
        );
    }
    // Recorded geometry snapshot (counts and hash).
    let fresh = Value::Object(frames);
    let rec = recorded("lottie_frames.json", &fresh);
    assert_eq!(
        rec, fresh,
        "geometry snapshot changed: review, then INKTERM_RECORD=1"
    );
}

// ---- assets -------------------------------------------------------------------------------

/// The owner's sources and their recorded hashes (ASSETS.md "Lottie sources").
const SOURCES: [(&str, &str); 5] = [
    (
        "Bouncy Fail.json",
        "cbd7a6b064bb19826018df09317782261d36cbd39b6b792a42912eb81618943e",
    ),
    (
        "Cat feeling love emotionsexpression. Emojisticker animation.json",
        "cbbe34757b278afff42d66b44be44760374ddb336bacd28f8d4870ff145a9722",
    ),
    (
        "Live chatbot.json",
        "e66487243f2f9222763fa13a562982861a291af258a264cbbc5f066ddf862cbf",
    ),
    (
        "Loader cat.json",
        "f29c67a5766dda089af7f6851da0e1ebde16f317c518e1436115aa8750b8c2b9",
    ),
    (
        "like button.json",
        "b293af1f1a9a594cc2f46e5394c01dcae72c4d493c65008ee260049fd27f59e3",
    ),
];

fn src_dir() -> PathBuf {
    repo().join("assets/lottie-src")
}

/// T-LOT `lottie_normalise` (the part implementable in WP1d): `love-cat.json` is never altered,
/// so once it ships (M10) its sha256 equals the source's recorded in ASSETS.md; before that it is
/// absent and the check is skipped. The loader cat's source hash is checked when the source is
/// present; the normalised loader cat is compared with the committed file once the file ships (M10).
#[test]
fn lottie_normalise() {
    let assets = read(&repo().join("assets/ASSETS.md"));
    let love_src = SOURCES[1].1;
    assert!(
        assets.contains(love_src),
        "ASSETS.md records the love cat's source hash"
    );
    let love = repo().join("assets/lottie/love-cat.json");
    if love.exists() {
        assert_eq!(
            sha256(&love),
            love_src,
            "love-cat.json must stay byte-identical"
        );
    } else {
        eprintln!("skipped: assets/lottie/love-cat.json ships with M10");
    }
    let loader_src = src_dir().join("Loader cat.json");
    if loader_src.exists() {
        assert_eq!(
            sha256(&loader_src),
            SOURCES[3].1,
            "Loader cat.json source hash"
        );
        assert!(assets.contains(SOURCES[3].1), "ASSETS.md records it");
        if !repo().join("assets/lottie/loader-cat.json").exists() {
            eprintln!(
                "skipped: assets/lottie/loader-cat.json (the normalised loader cat) ships with M10"
            );
        }
    } else {
        eprintln!("skipped: assets/lottie-src/Loader cat.json is absent");
    }
}

/// T-MARK `mark_fail_bake` (D246): with the source present, its sha256 matches ASSETS.md and the
/// bake script's output equals the committed `mark-fail.json` byte for byte.
#[test]
fn mark_fail_bake() {
    let src = src_dir().join("Bouncy Fail.json");
    if !src.exists() {
        eprintln!("skipped: assets/lottie-src/Bouncy Fail.json is absent");
        return;
    }
    assert_eq!(sha256(&src), SOURCES[0].1, "source hash");
    let assets = read(&repo().join("assets/ASSETS.md"));
    assert!(
        assets.contains(SOURCES[0].1),
        "ASSETS.md records the source hash"
    );
    let out = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("mark-fail-bake-{}.json", std::process::id()));
    let ran = Command::new("node")
        .arg(repo().join("scripts/lottie-bake-fail.mjs"))
        .arg(&src)
        .arg(&out)
        .output();
    let run = match ran {
        Ok(r) => r,
        Err(e) => {
            eprintln!("skipped: node is not available ({e})");
            return;
        }
    };
    assert!(
        run.status.success(),
        "bake failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let baked = std::fs::read(&out).expect("baked output");
    let _ = std::fs::remove_file(&out);
    assert_eq!(
        baked, MARK_FAIL_JSON,
        "the committed mark-fail.json equals a fresh bake"
    );
}

/// The release guard (`scripts/release-guard.sh`, D232) on a fixture tree: `files` are
/// created under a fresh git repo and `tracked` are added to the index.
fn guard(tag: &str, files: &[(&str, &str)], tracked: &[&str]) -> (bool, String) {
    guard_in(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        true,
        tag,
        files,
        tracked,
    )
}

/// As [`guard`] in `base`; `init_git` false leaves the root a plain directory (it must then be
/// outside any work tree, so `base` is a `tempfile::TempDir`).
fn guard_in(
    base: &Path,
    init_git: bool,
    tag: &str,
    files: &[(&str, &str)],
    tracked: &[&str],
) -> (bool, String) {
    let root = base.join(format!("release-guard-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for (rel, body) in files {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .expect("git")
    };
    if init_git {
        assert!(git(&["init", "-q"]).status.success());
        for t in tracked {
            assert!(git(&["add", "-f", t]).status.success());
        }
    }
    let out = Command::new("bash")
        .arg(repo().join("scripts/release-guard.sh"))
        .arg(&root)
        .output()
        .expect("bash");
    let _ = std::fs::remove_dir_all(&root);
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

/// T-LOT `assets_notice`: ASSETS.md and NOTICE list the five clips; every shipped file under
/// `assets/lottie/` has the sha256 of its embedded bytes (the marks) and a NOTICE entry; the five
/// source hashes match ASSETS.md and the files when `assets/lottie-src/` is present; the release
/// guard fails on a `TODO(owner)` placeholder, a missing NOTICE entry and a tracked `lottie-src`.
#[test]
fn assets_notice() {
    let assets = read(&repo().join("assets/ASSETS.md"));
    let notice = read(&repo().join("NOTICE"));
    let shipped_names = [
        ("Loader cat.json", "loader-cat.json"),
        (
            "Cat feeling love emotionsexpression. Emojisticker animation.json",
            "love-cat.json",
        ),
        ("Live chatbot.json", "ai-buddy.json"),
        ("like button.json", "mark-ok.json"),
        ("Bouncy Fail.json", "mark-fail.json"),
    ];
    for (orig, ship) in shipped_names {
        for (what, text) in [("ASSETS.md", &assets), ("NOTICE", &notice)] {
            assert!(text.contains(orig), "{what} lists {orig}");
            assert!(text.contains(ship), "{what} lists {ship}");
        }
    }
    assert!(!assets.contains("TODO(owner)") && !notice.contains("TODO(owner)"));
    // Each shipped file: the embedded bytes (marks) and a NOTICE entry.
    for path in shipped() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            notice.contains(&format!("(shipped as assets/lottie/{name})")),
            "NOTICE entry for {name}"
        );
        let sha = sha256(&path);
        match name.as_str() {
            "mark-ok.json" | "mark-fail.json" => {
                let embedded = if name == "mark-ok.json" {
                    MARK_OK_JSON
                } else {
                    MARK_FAIL_JSON
                };
                assert_eq!(
                    std::fs::read(&path).unwrap(),
                    embedded,
                    "{name}: embedded bytes"
                );
            }
            _ => {}
        }
        assert!(
            assets.contains(&sha),
            "{name}: sha256 {sha} is listed in ASSETS.md"
        );
    }
    // The five sources, when the owner's folder is present.
    if src_dir().is_dir() {
        for (file, sha) in SOURCES {
            let p = src_dir().join(file);
            if p.exists() {
                assert_eq!(sha256(&p), sha, "{file}");
                assert!(assets.contains(sha), "ASSETS.md records {file}");
            }
        }
    } else {
        eprintln!("skipped: assets/lottie-src/ is absent (source hashes)");
    }
    // The release guard.
    let ok_files = [
        ("assets/ASSETS.md", "fine"),
        ("NOTICE", "\"A\" by X (shipped as assets/lottie/a.json)"),
        ("assets/lottie/a.json", "{}"),
    ];
    let (ok, out) = guard("ok", &ok_files, &[]);
    assert!(ok, "{out}");
    // A bare mention of the path is not a credit line.
    let (ok, out) = guard(
        "mention",
        &[
            ("assets/ASSETS.md", "fine"),
            ("NOTICE", "see assets/lottie/a.json"),
            ("assets/lottie/a.json", "{}"),
        ],
        &[],
    );
    assert!(!ok && out.contains("notice assets/lottie/a.json"), "{out}");
    // Not a git work tree: fail closed instead of skipping the tracked-file check.
    let outside = tempfile::TempDir::new().unwrap();
    let (ok, out) = guard_in(outside.path(), false, "nogit", &ok_files, &[]);
    assert!(!ok && out.contains("FAIL git"), "{out}");
    let (ok, out) = guard(
        "todo",
        &[("assets/ASSETS.md", "TODO(owner) credit"), ("NOTICE", "x")],
        &[],
    );
    assert!(!ok && out.contains("placeholder"), "{out}");
    let (ok, out) = guard(
        "notice",
        &[
            ("assets/ASSETS.md", "x"),
            ("NOTICE", "x"),
            ("assets/lottie/b.json", "{}"),
        ],
        &[],
    );
    assert!(!ok && out.contains("notice assets/lottie/b.json"), "{out}");
    let (ok, out) = guard(
        "tracked",
        &[
            ("assets/ASSETS.md", "x"),
            ("NOTICE", "x"),
            ("assets/lottie-src/c.json", "{}"),
        ],
        &["assets/lottie-src/c.json"],
    );
    assert!(!ok && out.contains("tracked"), "{out}");
}

// ---- GPU golden -----------------------------------------------------------------------------

fn gpu() -> Option<Gpu> {
    match Gpu::new(Gpu::instance(), None) {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped: no Metal adapter ({e})");
            None
        }
    }
}

/// Renders `geoms` (at most seven) into atlas regions 1.. at scale 2 and returns the slot pixels
/// (72 x 72 RGBA8, premultiplied linear).
fn render_slots(gpu: &Gpu, geoms: &[FigureGeometry]) -> Vec<Vec<u8>> {
    let layout = AtlasLayout::for_scale(2.0);
    let atlas = Atlas::new(&gpu.device, layout);
    let mut stroke = StrokeLayer::new(&gpu.device, &gpu.queue);
    let jobs: Vec<Job<'_>> = geoms
        .iter()
        .enumerate()
        .map(|(i, g)| Job {
            region: layout.region(i + 1),
            segs: &g.capsules,
            draws: &g.draws,
            glow: 0.0,
            radius_px: 0.0,
        })
        .collect();
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    let done = stroke.encode(&mut enc, &atlas, &jobs);
    assert!(
        done.iter().all(|d| *d),
        "every figure fits its slot: {done:?}"
    );
    let [w, h] = layout.size();
    let row = (w * 4).div_ceil(256) * 256;
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &atlas.tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([enc.finish()]);
    let raw = read_buffer(&gpu.device, &buf).expect("readback");
    (0..geoms.len())
        .map(|i| {
            let r = layout.region(i + 1);
            let mut out = Vec::new();
            for y in 0..r[3] {
                let o = ((r[1] + y) * row + r[0] * 4) as usize;
                out.extend_from_slice(&raw[o..o + (r[2] * 4) as usize]);
            }
            out
        })
        .collect()
}

fn encode_srgb(lin: f32) -> u8 {
    let v = lin.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

/// A slot over a background (sRGB hex), composited in linear light like pass B does.
fn over(slot: &[u8], bg: u32, side: u32, img: &mut RgbaImage, x0: u32, y0: u32) {
    let bgl = [
        srgb_to_linear(((bg >> 16) & 255) as f32 / 255.0),
        srgb_to_linear(((bg >> 8) & 255) as f32 / 255.0),
        srgb_to_linear((bg & 255) as f32 / 255.0),
    ];
    for y in 0..side {
        for x in 0..side {
            let o = ((y * side + x) * 4) as usize;
            let a = f32::from(slot[o + 3]) / 255.0;
            let px =
                [0, 1, 2].map(|k| encode_srgb(bgl[k] * (1.0 - a) + f32::from(slot[o + k]) / 255.0));
            img.put_pixel(x0 + x, y0 + y, Rgba([px[0], px[1], px[2], 255]));
        }
    }
}

const TOLERANCE: u8 = 2;
const MIN_MATCH: f64 = 0.999;

fn golden(name: &str, img: &RgbaImage) {
    let dir = repo().join("tests/golden");
    let path = dir.join(format!("{name}.png"));
    if std::env::var("INKTERM_UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(&dir).expect("golden dir");
        img.save(&path).expect("write golden");
        return;
    }
    let want = image::open(&path)
        .unwrap_or_else(|_| panic!("{name}: golden missing; run with INKTERM_UPDATE_GOLDEN=1"))
        .to_rgba8();
    let ok = want.dimensions() == img.dimensions()
        && img
            .pixels()
            .zip(want.pixels())
            .filter(|(a, b)| (0..3).all(|k| a[k].abs_diff(b[k]) <= TOLERANCE))
            .count() as f64
            / f64::from(img.width() * img.height())
            >= MIN_MATCH;
    if !ok {
        let out = repo().join("target/golden-diff");
        std::fs::create_dir_all(&out).expect("diff dir");
        img.save(out.join(format!("{name}.actual.png")))
            .expect("save");
    }
    assert!(
        ok,
        "{name}: differs from the golden beyond +-{TOLERANCE} on 99.9% of pixels"
    );
}

/// T-GOLD `lottie_marks`: both mark clips at the four frames of the geometry snapshot, drawn by the
/// real GPU path (flattening sink, stroke layer, atlas) at scale 2 in the 72 px slots, composited
/// in linear light over the dark corner (`#3A2E28`, top row) and the lit paper (`#E6C3B5`, bottom).
#[test]
fn lottie_marks() {
    if common::skip_pixel_goldens() {
        return;
    }
    let Some(gpu) = gpu() else { return };
    let mut img = RgbaImage::new(8 * 72, 2 * 72);
    let mut col = 0;
    for (name, _, clip) in marks() {
        let b = measure_bounds(clip).expect("bounds");
        let (place, _) = slot_place(&b);
        let mut fl = Flattener::new();
        let frames = HASH_FRAMES.iter().find(|(n, _)| *n == name).unwrap().1;
        let geoms: Vec<FigureGeometry> = frames
            .iter()
            .map(|f| fl.flatten(clip, *f, place, ColourMode::Own).geometry)
            .collect();
        for (slot, g) in render_slots(&gpu, &geoms).iter().zip(&geoms) {
            // Frame 0 of the fail clip is empty (the disc scales up from nothing).
            let drawn = slot.chunks(4).any(|p| p[3] > 0);
            assert_eq!(
                drawn,
                !g.draws.is_empty(),
                "{name}: pixels exactly when something is drawn"
            );
            over(slot, 0x3A_2E_28, 72, &mut img, col * 72, 0);
            over(slot, 0xE6_C3_B5, 72, &mut img, col * 72, 72);
            col += 1;
        }
    }
    golden("lottie_marks", &img);
}

/// D265: every source of `assets/lottie-src/` (when present) parses without a panic after the
/// in-memory rotation normalisation; the insertion count per source is printed. The files are only
/// read, never altered.
#[test]
fn lottie_sources_parse() {
    if !src_dir().is_dir() {
        eprintln!("skipped: assets/lottie-src/ is absent");
        return;
    }
    for (file, _) in SOURCES {
        let p = src_dir().join(file);
        if !p.exists() {
            eprintln!("skipped: {file} is absent");
            continue;
        }
        let bytes = std::fs::read(&p).unwrap();
        let mut v: Value = serde_json::from_slice(&bytes).unwrap();
        let n = inkterm_render::lottie::normalise_rotation(&mut v);
        eprintln!("lottie_sources_parse {file}: rotations inserted = {n}");
        // The loader cat's 3D layer needs its own normaliser (M10); velato cannot import it.
        match Clip::parse(&bytes) {
            Ok(c) => assert!(c.rotations_inserted() == n, "{file}"),
            Err(e) if file == "Loader cat.json" => eprintln!("  {file}: {e} (M10 normaliser)"),
            Err(e) => panic!("{file}: {e}"),
        }
    }
}
