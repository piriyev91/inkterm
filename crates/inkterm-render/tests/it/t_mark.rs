//! T-MARK, pure part (M9, `docs/specs/result-mark.md` section 3): `mark_layout` (property) and
//! `mark_contrast`. The artboard geometry (`mark_geometry`) was dropped: the mark is a Lottie clip.

#![allow(
    clippy::float_cmp,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "test harness: setup failures must fail the test"
)]

use inkterm_render::mark::{self, ClipBounds, PaneBand, Rect4};
use inkterm_render::model::color::{contrast, hex, luminance};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, Rect};
use proptest::prelude::*;

// ---- mark_layout ------------------------------------------------------------------------

#[derive(Debug)]
struct Case {
    scale: f32,
    sheet: Rect4,
    grid_y: f32,
    strip: f32,
    obstacles: Vec<Rect4>,
    rows_h: f32,
}

impl Case {
    fn band(&self) -> PaneBand<'_> {
        PaneBand {
            scale: self.scale,
            sheet: self.sheet,
            grid_y: self.grid_y,
            strip: self.strip,
            obstacles: &self.obstacles,
            search_open: false,
        }
    }
}

fn clips() -> [(&'static str, ClipBounds); 2] {
    ["mark-ok", "mark-fail"].map(|n| (n, mark::recorded_bounds(n).expect("recorded bounds")))
}

fn inside(a: Rect4, b: Rect4) -> bool {
    a[0] >= b[0] - 1e-3 && a[1] >= b[1] - 1e-3 && a[2] <= b[2] + 1e-3 && a[3] <= b[3] + 1e-3
}

fn hits(a: Rect4, b: Rect4) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Checks every FR-MARK-3 (D237) guarantee of a layout result for one clip.
fn check(c: &Case, b: &ClipBounds) {
    let s = c.scale;
    let k = b.k() as f32;
    let pad_band_pt = (c.grid_y - c.sheet[1] - c.strip) / s;
    let Some(l) = mark::layout(&c.band(), b) else {
        assert!(pad_band_pt < 12.0, "mark expected: band {pad_band_pt}");
        return;
    };
    let band_pt = (l.band[3] - l.band[1]) / s;
    assert!(band_pt >= 12.0);
    assert!(l.band[3] <= c.grid_y + 1e-3 && l.band[1] >= c.sheet[1]);
    if l.with_strip {
        assert!(c.strip > 0.0 && (l.band[1] - c.sheet[1]).abs() < 1e-3);
    } else {
        assert!((l.band[1] - (c.sheet[1] + c.strip)).abs() < 1e-3);
    }
    let bx = l.box_rect();
    let box_h_pt = l.box_px[1] / s;
    assert!(box_h_pt <= 32.0 + 1e-3, "drawing box {box_h_pt} pt");
    if band_pt >= 18.0 {
        assert!(!l.below_ink);
        let want = 24.0f32.min((band_pt - 4.0) / k).min(32.0 / k);
        let dmin = mark::d_min_pt(band_pt, k);
        assert!(
            (l.h_pt - want.max(dmin)).abs() < 1e-3,
            "{} vs {want}",
            l.h_pt
        );
        assert!(l.h_pt >= dmin - 1e-3);
        // Inside the band, centred (the origin is floored: at most one px up).
        assert!(
            bx[1] >= l.band[1] - 1e-3 && bx[3] <= l.band[3] + 1e-3,
            "{bx:?} in {:?}",
            l.band
        );
        let centred = l.band[1] + ((l.band[3] - l.band[1]) - l.box_px[1]) * 0.5;
        assert!((bx[1] - centred).abs() <= 1.0);
    } else {
        assert!(l.below_ink);
        assert!((l.h_pt - 24.0f32.min(32.0 / k)).abs() < 1e-3);
        assert!(
            (bx[1] - (l.band[1] + 2.0 * s)).abs() <= 1.0,
            "top 2 pt below band top"
        );
        assert!(bx[1] >= l.band[1]);
    }
    // Right edge 7 pt in, floored.
    assert!(bx[2] <= c.sheet[2] - 7.0 * s + 1e-3);
    assert!(c.sheet[2] - 7.0 * s - bx[2] < 1.0 + 1e-3 + (l.box_px[0] - l.box_px[0].floor()));
    assert!(bx[0] >= c.sheet[0]);
    // Never the tab bar (above the sheet), the track, a divider; grid cells only below the ink.
    let clip = mark::clip(&l, c.sheet);
    let px = [
        bx[0].max(clip[0]),
        bx[1].max(clip[1]),
        bx[2].min(clip[2]),
        bx[3].min(clip[3]),
    ];
    assert!(px[1] >= c.sheet[1] && inside(px, c.sheet));
    let track = mark::scrollbar_track(c.sheet[2], c.grid_y, c.rows_h, s);
    assert!(!hits(bx, track), "scrollbar track");
    assert!(
        track[0] - bx[2] >= s - 1e-3,
        "at least 1 pt clear of the track"
    );
    if !l.below_ink {
        let grid = [c.sheet[0], c.grid_y, c.sheet[2], c.grid_y + c.rows_h];
        assert!(!hits(px, grid), "grid cells");
    }
    if l.with_strip {
        for o in &c.obstacles {
            assert!(!hits(bx, *o), "obstacle {o:?} vs {bx:?}");
        }
    }
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (
        prop_oneof![Just(1.0f32), Just(2.0)],
        0.0f32..100.0,   // window.padding pt
        8.0f32..36.0,    // font size pt
        0.0f32..1.0,     // grid slack in cells
        any::<bool>(),   // tab bar
        any::<bool>(),   // title strip (no tab bar, top pane)
        60.0f32..1600.0, // sheet width pt
        10.0f32..1000.0, // title width pt
        0.0f32..400.0,   // sheet left pt (splits)
        1u32..40,        // rows
    )
        .prop_map(
            |(scale, pad, font, slack, tabbar, strip, w, title_w, left, rows)| {
                let cell_h = font * 1.27 * scale;
                let top_pt = if tabbar { 36.0 } else { 0.0 };
                let strip_px = if strip && !tabbar { 28.0 * scale } else { 0.0 };
                let sheet = [
                    left * scale,
                    top_pt * scale,
                    (left + w) * scale,
                    (top_pt + 300.0) * scale,
                ];
                let grid_y = (sheet[1] + strip_px + pad * scale + slack * cell_h).floor();
                let cx = f32::midpoint(sheet[0], sheet[2]);
                let obstacles = if strip_px > 0.0 {
                    vec![
                        [
                            cx - title_w * 0.5 * scale,
                            6.0 * scale,
                            cx + title_w * 0.5 * scale,
                            22.0 * scale,
                        ],
                        [8.0 * scale, 6.0 * scale, 68.0 * scale, 22.0 * scale],
                    ]
                } else {
                    Vec::new()
                };
                Case {
                    scale,
                    sheet,
                    grid_y,
                    strip: strip_px,
                    obstacles,
                    rows_h: rows as f32 * cell_h.round(),
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// `mark_layout`: padding 0..100, fonts 8..36, scale 1 and 2, splits, tab bar on and off, the
    /// title strip with short and long titles, both clips: the D237 rules hold; search open: none.
    #[test]
    fn mark_layout(c in case_strategy()) {
        for (_, b) in clips() {
            check(&c, &b);
            let mut p = c.band();
            p.search_open = true;
            prop_assert!(mark::layout(&p, &b).is_none());
        }
    }
}

#[test]
fn mark_layout_defaults() {
    let s = 2.0;
    let sheet = [0.0, 0.0, 1440.0, 900.0];
    let [(_, ok), (_, fail)] = clips();
    // The single top pane under the title bar: strip 28 pt + padding 14 pt = 42 pt: 24 pt tall
    // visible bounds, centred, right edge 7 pt in.
    let top = Case {
        scale: s,
        sheet,
        grid_y: 84.0,
        strip: 56.0,
        obstacles: vec![[560.0, 12.0, 880.0, 44.0], [16.0, 12.0, 136.0, 44.0]],
        rows_h: 700.0,
    };
    let l = mark::layout(&top.band(), &ok).expect("mark");
    assert!(l.with_strip && !l.below_ink && l.h_pt == 24.0);
    assert_eq!(l.origin[0], (1440.0 - 14.0 - l.box_px[0]).floor() as i32);
    let l = mark::layout(&top.band(), &fail).expect("mark");
    assert!(l.with_strip && (l.h_pt - 24.0).abs() < 1e-5);
    // A long title that reaches the right part: the 14 pt padding alone, below the ink.
    let mut long = Case {
        obstacles: vec![[100.0, 12.0, 1400.0, 44.0]],
        ..top
    };
    let l = mark::layout(&long.band(), &ok).expect("mark");
    assert!(!l.with_strip && l.below_ink, "{l:?}");
    assert_eq!(l.band, [0.0, 56.0, 1440.0, 84.0]);
    assert_eq!(l.origin[1], 56 + 4);
    // Under a tab bar or a divider: the 14 pt padding, 24 pt, 2 pt below the band top.
    long.strip = 0.0;
    long.sheet = [0.0, 72.0, 700.0, 900.0];
    long.grid_y = 100.0;
    let l = mark::layout(&long.band(), &ok).expect("mark");
    assert!(l.below_ink && l.h_pt == 24.0 && !l.with_strip);
    assert_eq!(l.origin[1], 72 + 4);
    // Below 12 pt: none.
    long.grid_y = 72.0 + 23.0;
    assert!(mark::layout(&long.band(), &ok).is_none());
}

/// Through the real `Geometry`: the default padding gives 14 pt under a divider and tab bar, and
/// the strip pane gets 42 pt.
#[test]
fn mark_layout_with_real_geometry() {
    let s = 2.0f32;
    let opts = LayoutOpts {
        top_inset_pt: 28.0,
        ..LayoutOpts::default()
    };
    let (w, h) = (1440u32, 900u32);
    let top = Geometry::for_pane(
        w,
        h,
        Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 720.0,
            y1: 900.0,
        },
        s,
        18,
        38,
        opts,
    );
    let below = Geometry::for_pane(
        w,
        h,
        Rect {
            x0: 0.0,
            y0: 400.0,
            x1: 720.0,
            y1: 900.0,
        },
        s,
        18,
        38,
        opts,
    );
    let band = |g: &Geometry, strip: f32| PaneBand {
        scale: s,
        sheet: [g.sheet.x0, g.sheet.y0, g.sheet.x1, g.sheet.y1],
        grid_y: g.grid_y,
        strip,
        obstacles: &[],
        search_open: false,
    };
    let [(_, ok), _] = clips();
    let a = mark::layout(&band(&top, 28.0 * s), &ok).expect("top pane");
    assert!(a.with_strip && !a.below_ink, "{a:?}");
    let b = mark::layout(&band(&below, 0.0), &ok).expect("pane below");
    assert!(!b.with_strip, "{b:?}");
    assert_eq!(b.below_ink, (b.band[3] - b.band[1]) / s < 18.0);
}

// ---- mark_contrast ----------------------------------------------------------------------

/// Every `fl`/`st` colour (`c.k`, linear-free sRGB 0..1) of a Lottie JSON value.
fn colours(v: &serde_json::Value, out: &mut Vec<u32>) {
    match v {
        serde_json::Value::Object(m) => {
            if matches!(m.get("ty").and_then(|t| t.as_str()), Some("fl" | "st"))
                && let Some(k) = m
                    .get("c")
                    .and_then(|c| c.get("k"))
                    .and_then(|k| k.as_array())
                && k.len() >= 3
                && k.iter().all(serde_json::Value::is_number)
            {
                let ch = |i: usize| (k[i].as_f64().unwrap().clamp(0.0, 1.0) * 255.0).round() as u32;
                out.push(ch(0) << 16 | ch(1) << 8 | ch(2));
            }
            for x in m.values() {
                colours(x, out);
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| colours(x, out)),
        _ => {}
    }
}

/// T-MARK `mark_contrast` (D236): the FR-MARK-4 table recomputed from the clips' own colours,
/// the record of the accepted trade-off. (The mark is a pass B layer: it has no access to a
/// cell's ink state, so the ink-state map is untouched by construction.)
#[test]
fn mark_contrast() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/lottie");
    let mut found = Vec::new();
    for f in ["mark-ok.json", "mark-fail.json"] {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join(f)).unwrap()).unwrap();
        colours(&v, &mut found);
    }
    // (colour, Y, peak lit, daylight, dark corner) as in FR-MARK-4.
    let table: [(u32, f32, [f32; 3]); 6] = [
        (0xFF_B1_39, 0.530, [1.11, 1.46, 7.24]),
        (0xFF_D1_40, 0.672, [1.13, 1.17, 9.02]),
        (0xFF_DF_79, 0.754, [1.25, 1.05, 10.04]),
        (0xF7_7E_41, 0.351, [1.60, 2.12, 5.01]),
        (0xFF_FF_FF, 1.000, [1.64, 1.24, 13.11]),
        (0xFF_00_00, 0.213, [2.44, 3.23, 3.28]),
    ];
    let papers = [0xE6_C3_B5, 0xEF_E6_D6, 0x3A_2E_28].map(|c| luminance(hex(c)));
    for (c, y, want) in table {
        assert!(found.contains(&c), "{c:06X} is in no shipped clip");
        let got_y = luminance(hex(c));
        assert!((got_y - y).abs() < 0.0015, "{c:06X}: Y {got_y}");
        for (i, p) in papers.iter().enumerate() {
            let r = contrast(got_y, *p);
            assert!(
                (r - want[i]).abs() < 0.015,
                "{c:06X} paper {i}: {r} vs {}",
                want[i]
            );
        }
    }
}
