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

use inkterm_render::mark::{self, Mode, PaneBand, Rect4};
use inkterm_render::model::color::{contrast, hex, luminance};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, Rect};
use inkterm_render::model::ink::InkLuma;
use inkterm_render::model::lamp::{LampField, LampPose, LightState};
use inkterm_render::model::look::{Look, ThemeKind};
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

fn inside(a: Rect4, b: Rect4) -> bool {
    a[0] >= b[0] - 1e-3 && a[1] >= b[1] - 1e-3 && a[2] <= b[2] + 1e-3 && a[3] <= b[3] + 1e-3
}

fn hits(a: Rect4, b: Rect4) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Checks every FR-MARK-3 guarantee of a layout result.
fn check(c: &Case) {
    let s = c.scale;
    let p = c.band();
    let full_band_pt = (c.grid_y - c.sheet[1]) / s;
    let pad_band_pt = (c.grid_y - c.sheet[1] - c.strip) / s;
    let l = mark::layout(&p);
    let Some(l) = l else {
        // No mark: the band is small, or the figure does not fit sideways.
        let narrow = c.sheet[2] - c.sheet[0] < (6.0 + 18.0 * 1.07 + 4.0) * s;
        assert!(
            pad_band_pt < 12.0 || narrow || (c.strip > 0.0 && full_band_pt < 12.0),
            "mark expected: band {pad_band_pt} / {full_band_pt}, width {}",
            c.sheet[2] - c.sheet[0]
        );
        return;
    };
    let band_pt = (l.band[3] - l.band[1]) / s;
    assert!(band_pt >= 12.0);
    assert_eq!(Some(l.d_pt), mark::size_pt(band_pt));
    assert!((10.0..=18.0).contains(&l.d_pt));
    assert!((l.d_px - l.d_pt * s).abs() < 1e-4);
    // The band: above the first grid row, inside the sheet, below the top of the sheet (+ strip
    // when the padding alone is used).
    assert!(l.band[3] <= c.grid_y + 1e-3 && l.band[1] >= c.sheet[1]);
    if l.with_strip {
        assert!(c.strip > 0.0 && (l.band[1] - c.sheet[1]).abs() < 1e-3);
    } else {
        assert!((l.band[1] - (c.sheet[1] + c.strip)).abs() < 1e-3);
    }
    // The figure box inside the band (rounding of the origin allows half a pixel).
    let b = l.box_rect();
    assert!(
        b[1] >= l.band[1] - 0.5 && b[3] <= l.band[3] + 0.5,
        "{b:?} in {:?}",
        l.band
    );
    assert!(b[0] >= c.sheet[0]);
    // Right edge 6 pt inside the sheet.
    assert!(
        (c.sheet[2] - 6.0 * s - b[2]).abs() <= 0.5,
        "{b:?} vs {:?}",
        c.sheet
    );
    // The pixels of the mark: the pop overshoot and the glow margin around the centre, clipped to
    // the band inside the sheet. They touch no grid cell, the tab bar (above the sheet), the
    // traffic lights, the title (while the strip is used), the scrollbar track or a divider.
    let clip = mark::clip(&l, c.sheet);
    let cen = l.centre();
    let h = 0.5 * 1.07 * l.d_px + 2.0 * s;
    let ext = [cen[0] - h, cen[1] - h, cen[0] + h, cen[1] + h];
    let px = [
        ext[0].max(clip[0]),
        ext[1].max(clip[1]),
        ext[2].min(clip[2]),
        ext[3].min(clip[3]),
    ];
    assert!(inside(px, l.band) && inside(px, c.sheet), "{px:?}");
    let grid = [c.sheet[0], c.grid_y, c.sheet[2], c.grid_y + c.rows_h];
    assert!(!hits(px, grid), "grid cells");
    let track = mark::scrollbar_track(c.sheet[2], c.grid_y, c.rows_h, s);
    assert!(!hits(px, track), "scrollbar track");
    assert!(
        px[1] >= c.sheet[1],
        "above the sheet's top edge (tab bar, window edge)"
    );
    if l.with_strip {
        for o in &c.obstacles {
            assert!(!hits(ext, *o), "obstacle {o:?} vs {ext:?}");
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
                let (cell_h, _) = (font * 1.27 * scale, 0.0);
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

    /// `mark_layout`: padding 0..100, fonts 8..36, scale 1 and 2, splits (sheet left edge and
    /// width vary), tab bar on and off, the title strip with short and long titles: the figure
    /// and its glow stay inside the band and clear of everything else; sizes follow the rule;
    /// no mark below a 12 pt band.
    #[test]
    fn mark_layout(c in case_strategy()) {
        check(&c);
        // Search open in the pane: nothing.
        let mut p = c.band();
        p.search_open = true;
        prop_assert!(mark::layout(&p).is_none());
    }
}

#[test]
fn mark_layout_defaults() {
    let s = 2.0;
    let sheet = [0.0, 0.0, 1440.0, 900.0];
    // The single top pane under the title bar: strip 28 pt + padding 14 pt = 42 pt, D = 18.
    let top = Case {
        scale: s,
        sheet,
        grid_y: 84.0,
        strip: 56.0,
        obstacles: vec![[560.0, 12.0, 880.0, 44.0], [16.0, 12.0, 136.0, 44.0]],
        rows_h: 700.0,
    };
    let l = mark::layout(&top.band()).expect("mark");
    assert!(l.with_strip && l.d_pt == 18.0 && l.d_px == 36.0);
    // Vertically centred in the 84 px band, right edge 12 px (6 pt) inside the sheet.
    assert_eq!(l.origin, [1440 - 12 - 36, 24]);
    // A long title that reaches the right part: the padding alone, D = 10 (band 14 pt).
    let mut long = Case {
        obstacles: vec![[100.0, 12.0, 1400.0, 44.0]],
        ..top
    };
    let l = mark::layout(&long.band()).expect("mark");
    assert!(!l.with_strip && l.d_pt == 10.0, "{l:?}");
    assert_eq!(l.band, [0.0, 56.0, 1440.0, 84.0]);
    // Under a tab bar or a divider: the 14 pt padding, D = 10 (raised from 9.3).
    long.strip = 0.0;
    long.sheet = [0.0, 72.0, 700.0, 900.0];
    long.grid_y = 100.0;
    let l = mark::layout(&long.band()).expect("mark");
    assert!(l.d_pt == 10.0 && !l.with_strip);
    assert_eq!(l.origin, [700 - 12 - 20, 72 + 4]);
    // Below 12 pt: none.
    long.grid_y = 72.0 + 23.0;
    assert!(mark::layout(&long.band()).is_none());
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
    let a = mark::layout(&band(&top, 28.0 * s)).expect("top pane");
    assert!(a.with_strip && a.d_pt == 18.0, "{a:?}");
    let b = mark::layout(&band(&below, 0.0)).expect("pane below");
    assert!(!b.with_strip && b.d_pt <= 18.0 && b.d_pt >= 10.0, "{b:?}");
}

// ---- mark_contrast ----------------------------------------------------------------------

struct Scene {
    luma: InkLuma,
    field: LampField,
    state: LightState,
    size: (u32, u32),
}

fn scene(theme: ThemeKind) -> Scene {
    let eff = Look {
        theme,
        ..Look::default()
    }
    .effective();
    let (w, h) = Geometry::window_for_grid(80, 24, 2.0, 18, 38);
    let geo = Geometry::fit(w, h, 2.0, 18, 38);
    Scene {
        luma: InkLuma::for_default_fg(&eff),
        field: LampField::new(&geo, &eff),
        state: LightState::single(LampPose::for_cursor(
            &geo,
            &eff,
            17.0,
            geo.rows as f32 - 1.0,
        )),
        size: (w, h),
    }
}

impl Scene {
    /// On-screen paper luminance at `p`: albedo x floored light x vignette (flicker 1.0).
    fn paper_y(&self, p: [f32; 2]) -> f32 {
        mark::paper_luminance(&self.luma, self.field.light_v(&self.state, p))
    }
}

/// The rule of FR-MARK-5, spelled out: the higher WCAG ratio of the two composites.
fn higher(paper_y: f32) -> Mode {
    let ink_y = luminance(hex(mark::INK_SRGB));
    let white = contrast(0.94 + 0.06 * paper_y, paper_y);
    let ink = contrast(0.90 * ink_y + 0.10 * paper_y, paper_y);
    if white >= ink { Mode::White } else { Mode::Ink }
}

#[test]
fn mark_contrast() {
    let lamp = scene(ThemeKind::Lamp);
    // Dark corner (top-right of the default scene, the wanderer's corner) -> white.
    let dark = lamp.paper_y([lamp.size.0 as f32 - 40.0, 40.0]);
    let st = mark::choose(dark, false, false);
    assert_eq!(st.mode, Mode::White, "dark paper luminance {dark}");
    assert_eq!((st.alpha, st.glow, st.colour), (0.94, 0.4, [1.0; 3]));
    // Brightly lit paper under the lamp -> ink, alpha 0.90, no glow.
    let lit = lamp.paper_y([18.0 * 17.5 + 40.0, lamp.size.1 as f32 - 200.0]);
    assert!(lit > dark);
    let st = mark::choose(lit, false, false);
    assert_eq!(st.mode, Mode::Ink, "lit paper luminance {lit}");
    assert_eq!((st.alpha, st.glow), (0.90, 0.0));
    assert_eq!(st.colour, hex(mark::INK_SRGB));
    // Daylight: always ink, whatever the luminance.
    for y in [0.0, 0.02, 0.2, 0.8] {
        assert_eq!(mark::choose(y, true, false).mode, Mode::Ink);
    }
    let day = scene(ThemeKind::Daylight);
    let y = day.paper_y([day.size.0 as f32 - 40.0, 40.0]);
    assert_eq!(mark::choose(y, true, false).mode, Mode::Ink);
    // Increase Contrast: ink at alpha 1.0, also on dark paper.
    let ic = mark::choose(dark, false, true);
    assert_eq!((ic.mode, ic.alpha, ic.glow), (Mode::Ink, 1.0, 0.0));
    // Otherwise exactly the higher ratio, across the luminance range, with one switch point.
    let mut switches = 0;
    let mut prev = None;
    for i in 0..=1200 {
        let y = i as f32 / 1000.0;
        let m = mark::choose(y, false, false).mode;
        assert_eq!(m, higher(y), "at {y}");
        if prev.is_some_and(|p| p != m) {
            switches += 1;
        }
        prev = Some(m);
    }
    assert_eq!(switches, 1, "white on dark paper, ink on light paper");
}
