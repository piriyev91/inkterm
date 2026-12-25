use super::*;
use crate::stroke::{WANDERER_FAN_RANGE, count_all, slot_caps};
use serde_json::Value;

const A: Anchor = Anchor {
    right: 800.0,
    bottom: 640.0,
    top: 40.0,
};

fn drawn() -> impl Iterator<Item = Visitor> {
    Visitor::ALL.into_iter().filter(|v| v.spec().is_some())
}

fn frames(v: Visitor) -> u32 {
    (v.duration() * FPS).ceil() as u32
}

/// Colour, alpha, width, bounds and length of a shape, as recorded from the mock-up.
fn row(s: &Shape) -> [f64; 8] {
    let [r, g, b] = s.rgb;
    let mut out = [
        f64::from(u32::from_be_bytes([0, r, g, b])),
        s.alpha,
        match s.paint {
            Paint::Fill => 0.0,
            Paint::Stroke { width } => width,
        },
        f64::MAX,
        f64::MAX,
        f64::MIN,
        f64::MIN,
        0.0,
    ];
    for line in flatten(&s.path, 0.0005) {
        let line: Vec<P2> = line.iter().map(|p| s.m.apply(*p)).collect();
        for p in &line {
            out[3] = out[3].min(p[0]);
            out[4] = out[4].min(p[1]);
            out[5] = out[5].max(p[0]);
            out[6] = out[6].max(p[1]);
        }
        out[7] += line
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum::<f64>();
    }
    out
}

/// Every shape of the recorded frames is the approved mock-up's. `INKTERM_VISITOR_VECTORS` names a
/// file with more frames.
#[test]
fn visitor_shapes_are_the_mockups() {
    let text = std::env::var("INKTERM_VISITOR_VECTORS").map_or_else(
        |_| include_str!("../../tests/data/visitors.json").to_owned(),
        |p| std::fs::read_to_string(p).expect("vectors"),
    );
    let all: Value = serde_json::from_str(&text).expect("json");
    for v in drawn() {
        let spec = v.spec().expect("a drawn figure");
        for f in all[v.name()].as_array().expect("figure") {
            let n = f[0].as_u64().expect("frame") as u32;
            let mut pen = Pen::new(Mat::IDENTITY, -500.0);
            pen.targets = hunt::SAMPLE.to_vec();
            (spec.draw)(f64::from(n) / FPS, &mut pen);
            let want = f[1].as_array().expect("shapes");
            for (i, (w, p)) in want.iter().zip(&pen.parts).enumerate() {
                let got = row(&p.shape);
                for (k, g) in got.iter().enumerate() {
                    let w = w[k].as_f64().expect("number");
                    // The file has two decimals; curves are measured in 48 steps.
                    let tol = [0.0, 0.006, 1e-6, 0.02, 0.02, 0.02, 0.02, 0.02 + 0.002 * w][k];
                    assert!(
                        (g - w).abs() <= tol,
                        "{} frame {n} shape {i} value {k}: {g} for {w}\n{got:?}",
                        v.name()
                    );
                }
            }
            assert_eq!(pen.parts.len(), want.len(), "{} frame {n}", v.name());
        }
    }
}

/// Each frame fits its atlas region and the caps of the stroke layer; the region is not larger
/// than needed.
#[test]
fn visitor_frames_fit_the_region_and_the_caps() {
    for v in drawn() {
        let spec = v.spec().expect("a drawn figure");
        let (mut most, mut left) = ([0.0f64; 2], 0.0f64);
        let (mut fan, mut inst, mut draws) = (0, 0, 0);
        for n in 0..frames(v) {
            let f = v.frame(n, &A).expect("frame");
            let b = f.bounds;
            most = [most[0].max(b[2] - b[0]), most[1].max(b[3] - b[1])];
            left = left.max(A.right - b[0]);
            for scale in [1.0, 2.0] {
                let region = v.region_px(scale).expect("region");
                let (origin, size) = f.box_px(scale, region);
                assert!(size[0] <= region[0] && size[1] <= region[1]);
                let d = f.draws(scale, origin);
                let c = count_all(&[], &d);
                assert!(c.fits(slot_caps(0)), "{} frame {n}: {c:?}", v.name());
                fan = fan.max(c.fan_vertices);
                inst = inst.max(c.instances);
                draws = draws.max(c.draws);
            }
        }
        eprintln!(
            "{}: {:.0} x {:.0} pt, reach {left:.0}, {fan} fan vertices of {}, {inst} capsules, {draws} draws",
            v.name(),
            most[0],
            most[1],
            WANDERER_FAN_RANGE.end
        );
        // The hunter's region is for targets anywhere (the next test).
        for k in (0..2).filter(|_| v != Visitor::Hunter) {
            assert!(
                (2.0..14.0).contains(&(spec.region[k] - most[k])),
                "{}: {most:?} in {:?}",
                v.name(),
                spec.region
            );
        }
        assert!(
            v == Visitor::Hunter || (0.0..8.0).contains(&(spec.reach - left)),
            "{}: {left}",
            v.name()
        );
    }
}

/// The hunter's frames fit wherever in his zone the letters are, on snow too.
#[test]
fn visitor_hunter_fits_with_targets_in_every_corner() {
    let v = Visitor::Hunter;
    let [x0, y0, x1, y1] = hunt::zone(&A);
    let corners = [[x0, y0], [x1, y0], [x0, y1], [x1, y1], [x0, y0], [x1, y1]];
    let mut most = [0.0f64; 2];
    for shift in [0.0, -42.0] {
        let targets = corners.map(|p| hunt::to_figure(p, &A, shift));
        for n in 0..frames(v) {
            let f = v.frame_at_targets(n, &A, &targets).expect("frame");
            let b = f.bounds;
            most = [most[0].max(b[2] - b[0]), most[1].max(b[3] - b[1])];
            let region = v.region_px(2.0).expect("region");
            let (origin, _) = f.box_px(2.0, region);
            assert!(count_all(&[], &f.draws(2.0, origin)).fits(slot_caps(0)));
        }
    }
    let region = v.spec().expect("hunter").region;
    eprintln!("hunter: {:.0} x {:.0} pt in {region:?}", most[0], most[1]);
    assert!((0..2).all(|k| (2.0..14.0).contains(&(region[k] - most[k]))));
}

/// The region the application gives the hunter for letters anywhere on the sheet holds every
/// frame's bounds (D403: a far target used to clip his body out of the region).
#[test]
fn hunter_region_for_far_targets_holds_every_frame() {
    let v = Visitor::Hunter;
    let corners = [
        [20.0, 60.0],
        [780.0, 60.0],
        [20.0, 630.0],
        [780.0, 630.0],
        [20.0, 60.0],
        [780.0, 630.0],
    ];
    let region = hunt::region_px(&corners, &A, 2.0);
    for shift in [0.0, -42.0] {
        let targets = corners.map(|p| hunt::to_figure(p, &A, shift));
        for n in 0..frames(v) {
            let f = v.frame_at_targets(n, &A, &targets).expect("frame");
            let b = f.bounds;
            assert!(
                (b[2] - b[0]) * 2.0 <= f64::from(region[0])
                    && (b[3] - b[1]) * 2.0 <= f64::from(region[1]),
                "frame {n} shift {shift}: {b:?} in {region:?}"
            );
        }
    }
}

/// An opaque stroke that keeps its width is a run of capsules; a translucent one, or one under a
/// squeeze, is one fill, so where it crosses itself it blends once (FR-VIS-7).
#[test]
fn visitor_strokes_never_blend_twice() {
    let cross = kit::svg("M0 0L20 20M20 0L0 20");
    let kind = |scale: [f64; 2], a: f64| {
        let mut p = Pen::new(Mat::IDENTITY, -500.0);
        p.scale(scale[0], scale[1]).line_a(cross.clone(), 4.0, 0, a);
        draw(&p.parts[0].shape, p.parts[0].shape.m)
    };
    assert!(matches!(kind([1.0, 1.0], 1.0), Draw::Stroke { .. }));
    assert!(matches!(kind([-1.0, 1.0], 1.0), Draw::Stroke { .. }));
    assert!(matches!(kind([1.0, 1.0], 0.5), Draw::Fill { .. }));
    assert!(matches!(kind([0.4, 1.0], 1.0), Draw::Fill { .. }));
    // Every piece of the outline turns the same way, mirrored too: with the non-zero rule the
    // crossing is covered once.
    for scale in [[1.0, 1.0], [-1.0, 1.0], [0.4, -1.0]] {
        let mut p = Pen::new(Mat::IDENTITY, -500.0);
        p.scale(scale[0], scale[1])
            .line_a(cross.clone(), 4.0, 0, 0.5);
        let polys = polygons(&p.parts[0].shape, p.parts[0].shape.m);
        assert_eq!(polys.len(), 2);
        let area = |poly: &Vec<P2>| -> f64 {
            let next = poly.iter().cycle().skip(1);
            poly.iter()
                .zip(next)
                .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
                .sum()
        };
        assert!(area(&polys[0]) * area(&polys[1]) > 0.0, "{scale:?}");
    }
}

/// Nobody pops into the air or out of it: the first and the last frame are empty, off the sheet or
/// faded, on a low sheet and on a tall one.
#[test]
fn visitor_comes_and_goes_unseen() {
    for top in [300.0, 325.0, 380.0, 440.0, 600.0, 1600.0].map(|h| A.bottom - h) {
        let a = Anchor { top, ..A };
        for v in drawn() {
            for n in [0, frames(v) - 1] {
                let f = v.frame(n, &a).expect("frame");
                // Through the soft edge, only a faint sliver may show.
                let soft = |x: f64| ((f.soft[1] - x) / (f.soft[1] - f.soft[0])).clamp(0.0, 1.0);
                let seen = f
                    .parts
                    .iter()
                    .filter_map(|p| Some((p.shape.bounds()?, p.shape.alpha)))
                    .filter(|(b, _)| b[3] > a.top + 6.0)
                    .any(|(b, alpha)| alpha * f64::from(f.fade) * soft(b[0]) > 0.2);
                assert!(
                    !seen,
                    "{} frame {n}, sheet {:.0} pt",
                    v.name(),
                    a.bottom - top
                );
            }
        }
    }
    // The rope of the ninja ends in the air of a tall sheet: its upper end is faint.
    let tall = Anchor { top: -1000.0, ..A };
    let f = Visitor::Ninja.frame(80, &tall).expect("frame");
    let upper = f
        .parts
        .iter()
        .filter_map(|p| Some((p.shape.bounds()?[1], p.shape.alpha)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .expect("parts");
    assert!(upper.1 < 0.15, "{upper:?}");
}

/// What the weather meets is the body: no shadow, dust or rope, and nothing past the sheet.
#[test]
fn visitor_outline_is_the_body() {
    for v in drawn() {
        let f = v.frame((6.0 * FPS) as u32, &A).expect("frame");
        let o = f.outline(2.0);
        let cols: Vec<[i32; 2]> = o.cols.iter().flatten().copied().collect();
        assert!(cols.len() > 40, "{}: {} columns", v.name(), cols.len());
        assert!(o.x0 as usize + o.cols.len() <= 1600 - 152);
        let low = cols.iter().map(|c| c[1]).max().expect("columns");
        assert!(low <= 1280 + 4, "{}: {low} is below the floor", v.name());
    }
    // The ninja hangs on his rope: the outline ends at his feet.
    let f = Visitor::Ninja.frame(90, &A).expect("frame");
    let o = f.outline(2.0);
    let top = o
        .cols
        .iter()
        .flatten()
        .map(|c| c[0])
        .min()
        .expect("columns");
    assert!(top > 2 * 40 + 200, "the rope is no body: {top}");
}
