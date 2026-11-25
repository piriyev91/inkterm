//! T-LAYOUT (SPEC 10): split tree operations, resize distribution, focus by direction, divider
//! drag, tab operations and the session save/restore round trip (M4 acceptance).

use std::os::unix::fs::PermissionsExt as _;
use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::geom::{Axis, Direction, PxRect};
use super::session::{self, Debounce, NodeState, PaneState, Session};
use super::tab::{Computed, PaneClose, Tab, TabId, Viewport};
use super::tree::{PaneId, SplitTree};
use super::window::{Closed, Frame, TabBarMode, TabMoved, Workspace};
use super::{DIVIDER_PT, min_pane_size};

use Direction::{Down, Left, Right, Up};

fn vp(w: f64, h: f64, scale: f64) -> Viewport {
    Viewport::new(w, h, scale)
}

/// Sheets and dividers cover the area exactly once and stay inside it.
fn assert_tiles(c: &Computed) {
    let mut rects: Vec<PxRect> = c.panes.iter().map(|p| p.px).collect();
    rects.extend(c.dividers.iter().map(|d| d.rect));
    let sum: i64 = rects.iter().map(|r| r.area()).sum();
    assert_eq!(sum, c.area.area(), "areas do not add up: {c:#?}");
    for r in &rects {
        assert!(r.w >= 0 && r.h >= 0, "negative rect {r:?}");
        assert!(
            r.area() == 0
                || (r.x >= c.area.x
                    && r.y >= c.area.y
                    && r.right() <= c.area.right()
                    && r.bottom() <= c.area.bottom()),
            "rect {r:?} leaves the area {:?}",
            c.area
        );
    }
    for (i, a) in rects.iter().enumerate() {
        for b in &rects[i + 1..] {
            assert_eq!(a.overlap_area(*b), 0, "{a:?} overlaps {b:?}");
        }
    }
}

fn tab_with(ids: &mut u64) -> Tab {
    *ids += 1;
    Tab::new(TabId(1000), PaneId(*ids))
}

fn next(ids: &mut u64) -> PaneId {
    *ids += 1;
    PaneId(*ids)
}

// ---- split tree -----------------------------------------------------------------------------

#[test]
fn split_right_three_times_flattens_and_equalises_to_thirds() {
    let mut ids = 0;
    let mut t = tab_with(&mut ids);
    t.split(Right, next(&mut ids));
    t.split(Right, next(&mut ids));
    t.tree().check().unwrap();
    let super::tree::Node::Split(s) = t.tree().root() else {
        panic!("root is a leaf")
    };
    assert_eq!(s.children().len(), 3);
    t.equalise();
    let super::tree::Node::Split(s) = t.tree().root() else {
        panic!("root is a leaf")
    };
    for r in s.ratios() {
        assert!((r - 1.0 / 3.0).abs() < 1e-12);
    }
    let c = t.layout(&vp(906.0, 600.0, 1.0));
    assert_tiles(&c);
    // 906 - 2 * 6 = 894 = 3 * 298.
    assert!(c.panes.iter().all(|p| p.px.w == 298));
}

#[test]
fn split_focuses_new_pane_and_close_rebalances_to_sibling() {
    let mut ids = 0;
    let mut t = tab_with(&mut ids);
    let a = t.focused();
    let b = next(&mut ids);
    assert!(t.split(Right, b));
    assert_eq!(t.focused(), b);
    let c = next(&mut ids);
    assert!(t.split(Down, c));
    // a | (b / c); closing c gives its space to b, and the tree collapses to a | b.
    assert_eq!(t.close_pane(c), PaneClose::Closed);
    t.tree().check().unwrap();
    assert_eq!(t.panes(), vec![a, b]);
    assert_eq!(
        t.focused(),
        b,
        "focus returns to the most recently focused pane"
    );
    assert_eq!(t.close_pane(b), PaneClose::Closed);
    assert_eq!(t.close_pane(a), PaneClose::LastPane);
    assert_eq!(t.close_pane(PaneId(999)), PaneClose::NotFound);
}

#[test]
fn closing_middle_pane_gives_space_to_previous_sibling() {
    let mut tree = SplitTree::new(PaneId(1));
    tree.split(PaneId(1), PaneId(2), Right);
    tree.split(PaneId(2), PaneId(3), Right);
    // Ratios 0.5, 0.25, 0.25; remove 2 -> 0.75, 0.25.
    tree.remove(PaneId(2));
    let super::tree::Node::Split(s) = tree.root() else {
        panic!()
    };
    assert!((s.ratios()[0] - 0.75).abs() < 1e-12 && (s.ratios()[1] - 0.25).abs() < 1e-12);
    // Removing the first child gives its space to the next one.
    tree.remove(PaneId(1));
    assert_eq!(tree.panes(), vec![PaneId(3)]);
}

#[test]
fn collapse_flattens_into_grandparent() {
    // 1 | (2 / (3 | 4)): closing 2 leaves (3 | 4) inside an X split -> 1 | 3 | 4.
    let mut tree = SplitTree::new(PaneId(1));
    tree.split(PaneId(1), PaneId(2), Right);
    tree.split(PaneId(2), PaneId(3), Down);
    tree.split(PaneId(3), PaneId(4), Right);
    tree.check().unwrap();
    tree.remove(PaneId(2));
    tree.check().unwrap();
    let super::tree::Node::Split(s) = tree.root() else {
        panic!()
    };
    assert_eq!(s.axis(), Axis::X);
    assert_eq!(s.children().len(), 3);
    assert_eq!(tree.panes(), vec![PaneId(1), PaneId(3), PaneId(4)]);
}

#[test]
fn split_left_and_up_insert_before() {
    let mut tree = SplitTree::new(PaneId(1));
    tree.split(PaneId(1), PaneId(2), Left);
    tree.split(PaneId(1), PaneId(3), Up);
    assert_eq!(tree.panes(), vec![PaneId(2), PaneId(3), PaneId(1)]);
    assert!(
        !tree.split(PaneId(1), PaneId(2), Right),
        "duplicate id refused"
    );
    assert!(
        !tree.split(PaneId(9), PaneId(10), Right),
        "unknown target refused"
    );
}

#[test]
fn min_pane_size_blocks_split_and_clamps_resize() {
    let mut ids = 0;
    let mut t = tab_with(&mut ids);
    let mut v = vp(400.0, 300.0, 2.0);
    v.min_pane = (150.0, 60.0);
    // 400 - 6 = 394 -> 197 each: fits.
    assert!(t.can_split(Right, &v));
    t.split(Right, next(&mut ids));
    // 197 - 6 = 191 -> 95: does not fit.
    assert!(!t.can_split(Right, &v));
    assert!(t.can_split(Down, &v));
    // Resizing the right pane leftwards (grow) is clamped at the left pane's minimum.
    for _ in 0..20 {
        t.resize(Left, 20.0, &v);
    }
    let c = t.layout(&v);
    assert_tiles(&c);
    assert!(c.panes.iter().all(|p| p.px.w >= 300), "{c:#?}");
    assert_eq!(c.panes[0].px.w, 300);
    // Further presses do nothing.
    assert!(!t.resize(Left, 20.0, &v));
}

#[test]
fn keyboard_resize_moves_divider_in_arrow_direction() {
    let mut ids = 0;
    let mut t = tab_with(&mut ids);
    let a = t.focused();
    t.split(Right, next(&mut ids));
    let v = vp(806.0, 400.0, 1.0);
    let before = t.layout(&v).pane(a).unwrap().px.w;
    t.focus(a);
    assert!(t.resize(Right, 20.0, &v));
    assert_eq!(t.layout(&v).pane(a).unwrap().px.w, before + 20);
    assert!(t.resize(Left, 20.0, &v));
    assert_eq!(t.layout(&v).pane(a).unwrap().px.w, before);
    // No Y split: up/down do nothing.
    assert!(!t.resize(Up, 20.0, &v));
}

#[test]
fn min_pane_size_from_cells() {
    let (w, h) = min_pane_size(8.0, 16.0, 14.0);
    assert!((w - 108.0).abs() < 1e-9 && (h - 76.0).abs() < 1e-9);
}

// ---- rectangles -----------------------------------------------------------------------------

#[test]
fn single_pane_fills_content_with_zero_margin() {
    let t = Tab::new(TabId(1), PaneId(1));
    let mut v = vp(800.0, 600.0, 2.0);
    v.title_inset = 28.0;
    let c = t.layout(&v);
    assert_eq!(c.area, PxRect::new(0, 0, 1600, 1200));
    assert_eq!(c.panes[0].px, c.area);
    assert_eq!(
        c.panes[0].edges,
        super::geom::Edges::default(),
        "all edges on the window edge"
    );
    assert!(
        (c.panes[0].grid_top_inset - 28.0).abs() < 1e-9,
        "sheet runs under the title strip"
    );
    assert!(c.tab_bar.is_none());
}

#[test]
fn tab_bar_and_margin_offset_the_area() {
    let t = Tab::new(TabId(1), PaneId(1));
    let mut v = vp(800.0, 600.0, 2.0);
    v.title_inset = 28.0;
    v.tab_bar = true;
    v.desk_margin = 8.0;
    let c = t.layout(&v);
    assert_eq!(c.tab_bar, Some(PxRect::new(0, 56, 1600, 60)));
    assert_eq!(
        c.area,
        PxRect::new(16, 56 + 60 + 16, 1600 - 32, 1200 - 132 - 16)
    );
    let e = c.panes[0].edges;
    assert!(
        e.left && e.top && e.right && e.bottom,
        "margin > 0: every edge faces desk"
    );
    assert!(c.panes[0].grid_top_inset.abs() < 1e-9);
    // Margin without tab bar: the title strip is desk.
    v.tab_bar = false;
    assert_eq!(t.layout(&v).area.y, 56 + 16);
}

#[test]
fn divider_edges_face_desk_with_zero_margin() {
    let mut t = Tab::new(TabId(1), PaneId(1));
    t.split(Right, PaneId(2));
    let c = t.layout(&vp(800.0, 600.0, 1.0));
    let l = c.pane(PaneId(1)).unwrap().edges;
    let r = c.pane(PaneId(2)).unwrap().edges;
    assert!(l.right && !l.left && !l.top && !l.bottom);
    assert!(r.left && !r.right);
    assert_eq!(c.dividers[0].rect.w, 6);
    assert_eq!(c.dividers[0].hit.w, 10);
}

#[test]
fn pixel_snapping_at_fractional_scales() {
    let mut ids = 0;
    let mut t = tab_with(&mut ids);
    for d in [Right, Down, Right, Down, Right] {
        t.split(d, next(&mut ids));
    }
    for scale in [1.0, 1.5, 2.0, 3.0] {
        for (w, h) in [(801.3, 599.7), (333.0, 211.0), (1440.0, 900.0)] {
            let mut v = vp(w, h, scale);
            v.title_inset = 28.0;
            v.tab_bar = true;
            v.desk_margin = 3.3;
            let c = t.layout(&v);
            assert_tiles(&c);
            let div = super::geom::to_px(DIVIDER_PT, scale);
            assert!(c.dividers.iter().all(|d| d.rect.len(d.axis) == div));
        }
    }
}

// ---- focus by direction ---------------------------------------------------------------------

/// a | b over c, with d below spanning the full width:
/// ```text
/// +---+---+
/// | a | b |
/// |   +---+
/// |   | c |
/// +---+---+
/// |   d   |
/// +-------+
/// ```
fn grid() -> (Tab, Viewport) {
    let mut t = Tab::new(TabId(1), PaneId(1));
    t.split(Down, PaneId(4));
    t.focus(PaneId(1));
    t.split(Right, PaneId(2));
    t.split(Down, PaneId(3));
    t.focus(PaneId(1));
    (t, vp(806.0, 606.0, 1.0))
}

#[test]
fn focus_direction_table() {
    // (start, direction, expected); MRU after grid(): 4, 2, 3, 1 (1 most recent).
    let cases = [
        (1, Right, Some(3)), // b and c touch a equally (same overlap): c is more recent than b
        (1, Down, Some(4)),
        (1, Up, None),
        (1, Left, None),
        (2, Left, Some(1)),
        (2, Down, Some(3)),
        (3, Up, Some(2)),
        (3, Down, Some(4)),
        (3, Left, Some(1)),
        (4, Right, None),
    ];
    for (start, dir, want) in cases {
        let (mut t, v) = grid();
        t.focus(PaneId(start));
        let moved = t.focus_direction(dir, &v);
        let got = moved.then(|| t.focused().0);
        assert_eq!(got, want, "from {start} toward {dir:?}");
    }
}

#[test]
fn focus_direction_prefers_overlap_then_mru() {
    let (mut t, v) = grid();
    // Make b larger than c: Right from a now picks b by overlap despite c being more recent.
    t.focus(PaneId(2));
    assert!(t.resize(Down, 60.0, &v));
    t.focus(PaneId(3));
    t.focus(PaneId(1));
    assert!(t.focus_direction(Right, &v));
    assert_eq!(t.focused(), PaneId(2));
    // From d upward: a and c touch d with the same gap and overlap -> MRU decides.
    let (mut t, v) = grid();
    t.focus(PaneId(3));
    t.focus(PaneId(4));
    assert!(t.focus_direction(Up, &v));
    assert_eq!(t.focused(), PaneId(3), "c was focused more recently than a");
    let (mut t, v) = grid();
    t.focus(PaneId(4));
    // a and c both touch d with equal overlap; a is more recent than c.
    t.focus(PaneId(3));
    t.focus(PaneId(1));
    t.focus(PaneId(4));
    assert!(t.focus_direction(Up, &v));
    assert_eq!(t.focused(), PaneId(1));
}

#[test]
fn next_previous_pane_order_wraps() {
    let (mut t, _) = grid();
    let order: Vec<u64> = (0..5)
        .map(|_| {
            t.focus_cycle(true);
            t.focused().0
        })
        .collect();
    assert_eq!(order, vec![2, 3, 4, 1, 2]);
    t.focus_cycle(false);
    assert_eq!(t.focused(), PaneId(1));
}

#[test]
fn zoom_and_restore() {
    let (mut t, v) = grid();
    assert!(t.toggle_zoom());
    let c = t.layout(&v);
    assert_eq!(c.panes.len(), 1);
    assert_eq!(c.panes[0].px, c.area);
    assert!(c.dividers.is_empty());
    assert!(t.toggle_zoom());
    assert_eq!(t.layout(&v).panes.len(), 4);
    // A focus change ends zoom; a single pane cannot zoom.
    t.toggle_zoom();
    t.focus_cycle(true);
    assert!(!t.is_zoomed());
    assert!(!Tab::new(TabId(2), PaneId(9)).toggle_zoom());
}

// ---- divider drag ---------------------------------------------------------------------------

#[test]
fn divider_hit_and_drag() {
    let mut t = Tab::new(TabId(1), PaneId(1));
    t.split(Right, PaneId(2));
    let v = vp(806.0, 400.0, 2.0);
    let c = t.layout(&v);
    let bar = c.dividers[0].rect.to_points(2.0);
    assert!((bar.x - 400.0).abs() < 1e-9 && (bar.w - 6.0).abs() < 1e-9);
    // Hit area: 2 pt either side of the 6 pt bar.
    assert!(c.hit_divider(398.2, 100.0).is_some());
    assert!(c.hit_divider(397.9, 100.0).is_none());
    assert!(c.hit_divider(407.9, 100.0).is_some());
    assert!(c.hit_divider(408.0, 100.0).is_none());
    // Grab 1 pt left of the bar, drag 100 pt right: the bar keeps the grab offset.
    let drag = t.begin_drag(399.0, 100.0, &v).unwrap();
    assert!(t.drag(&drag, 499.0, 100.0, &v));
    let c = t.layout(&v);
    assert_eq!(c.dividers[0].rect.x, 1000);
    assert_eq!(c.pane(PaneId(1)).unwrap().px.w, 1000);
    assert_tiles(&c);
    // Dragging past the edge clamps at the minimum pane size.
    let mut v2 = v;
    v2.min_pane = (100.0, 50.0);
    assert!(t.drag(&drag, 10_000.0, 100.0, &v2));
    assert_eq!(t.layout(&v2).pane(PaneId(2)).unwrap().px.w, 200);
    assert!(t.drag(&drag, -10_000.0, 100.0, &v2));
    assert_eq!(t.layout(&v2).pane(PaneId(1)).unwrap().px.w, 200);
}

#[test]
fn hit_at_t_junction_prefers_the_bar_under_the_pointer() {
    let (t, v) = grid();
    let c = t.layout(&v);
    // The horizontal bar above d spans the full width at y = 300..306.
    let d = c.hit_divider(400.0, 302.0).unwrap();
    assert_eq!(d.axis, Axis::Y);
    assert!(d.id.path.is_empty());
    // On the vertical bar between a and b/c.
    let d = c.hit_divider(402.0, 100.0).unwrap();
    assert_eq!(d.axis, Axis::X);
}

#[test]
fn nested_divider_drag_respects_subtree_minimum() {
    // a | (b / c): dragging the outer bar left is limited by a's minimum width only; dragging
    // right by the b/c column's minimum width.
    let mut t = Tab::new(TabId(1), PaneId(1));
    t.split(Right, PaneId(2));
    t.split(Down, PaneId(3));
    let mut v = vp(1006.0, 600.0, 1.0);
    v.min_pane = (120.0, 80.0);
    let drag = t.begin_drag(502.0, 50.0, &v).unwrap();
    t.drag(&drag, 5000.0, 50.0, &v);
    let c = t.layout(&v);
    assert_eq!(c.pane(PaneId(2)).unwrap().px.w, 120);
    assert_eq!(c.pane(PaneId(3)).unwrap().px.w, 120);
    assert_tiles(&c);
}

// ---- tabs -----------------------------------------------------------------------------------

#[test]
fn tab_operations() {
    let mut ws = Workspace::new();
    let (w, t1, _) = ws.new_window();
    let (t2, p2) = ws.new_tab(w).unwrap();
    let (t3, _) = ws.new_tab(w).unwrap();
    let win = ws.window_mut(w).unwrap();
    assert_eq!(win.active_tab().unwrap().id, t3);
    assert!(win.select_cycle(true));
    assert_eq!(win.active_tab().unwrap().id, t1, "next wraps");
    assert!(win.select_cycle(false));
    assert_eq!(win.active_tab().unwrap().id, t3, "previous wraps");
    assert!(win.select_number(2));
    assert_eq!(win.active_tab().unwrap().id, t2);
    assert!(win.select_number(9));
    assert_eq!(win.active_tab().unwrap().id, t3, "Cmd+9 is the last tab");
    assert!(!win.select_number(8), "no tab 8");
    // Reorder keeps the active tab active.
    assert!(win.reorder(2, 0));
    assert_eq!(
        win.tabs().iter().map(|t| t.id).collect::<Vec<_>>(),
        vec![t3, t1, t2]
    );
    assert_eq!(win.active_tab().unwrap().id, t3);
    // Rename; blank clears; control characters stripped.
    assert!(win.rename(t1, Some("  build\u{7}  ")));
    assert_eq!(win.tab(t1).unwrap().title(), Some("build"));
    win.rename(t1, Some("   "));
    assert_eq!(win.tab(t1).unwrap().title(), None);
    // Activity and bell only for background tabs; cleared on activation.
    assert!(win.note_activity(p2));
    assert!(!win.note_activity(p2), "already set");
    assert!(win.note_bell(p2));
    assert!(win.tab(t2).unwrap().activity && win.tab(t2).unwrap().bell);
    let active_pane = win.active_tab().unwrap().focused();
    assert!(!win.note_activity(active_pane));
    win.select(win.index_of(t2).unwrap());
    assert!(!win.tab(t2).unwrap().activity && !win.tab(t2).unwrap().bell);
    // Tab bar visibility.
    assert!(TabBarMode::Auto.visible(2) && !TabBarMode::Auto.visible(1));
    assert!(TabBarMode::Always.visible(1) && !TabBarMode::Never.visible(5));
}

#[test]
fn closing_active_tab_activates_right_neighbour_then_left() {
    let mut ws = Workspace::new();
    let (w, t1, _) = ws.new_window();
    let (t2, _) = ws.new_tab(w).unwrap();
    let (t3, _) = ws.new_tab(w).unwrap();
    ws.window_mut(w).unwrap().select(1);
    assert_eq!(ws.close_tab(t2), Some(Closed::Tab(t2)));
    assert_eq!(ws.window(w).unwrap().active_tab().unwrap().id, t3);
    assert_eq!(ws.close_tab(t3), Some(Closed::Tab(t3)));
    assert_eq!(ws.window(w).unwrap().active_tab().unwrap().id, t1);
}

#[test]
fn close_pane_cascades_to_tab_and_window() {
    let mut ws = Workspace::new();
    let (w, t1, p1) = ws.new_window();
    let v = vp(800.0, 600.0, 1.0);
    let p2 = ws.split(w, Right, &v).unwrap();
    let (t2, p3) = ws.new_tab(w).unwrap();
    assert_eq!(ws.close_pane(p2), Some(Closed::Pane(t1)));
    assert_eq!(ws.close_pane(p3), Some(Closed::Tab(t2)));
    assert_eq!(ws.close_pane(p1), Some(Closed::Window(w)));
    assert!(ws.windows().is_empty());
    assert_eq!(ws.close_pane(p1), None);
}

#[test]
fn move_tab_between_windows() {
    let mut ws = Workspace::new();
    let (w1, t1, p1) = ws.new_window();
    let (t2, _) = ws.new_tab(w1).unwrap();
    let (w2, t3, _) = ws.new_window();
    assert_eq!(
        ws.move_tab(t2, w2, 0),
        Some(TabMoved {
            closed_window: None
        })
    );
    assert_eq!(ws.window(w2).unwrap().tabs()[0].id, t2);
    assert_eq!(ws.window(w2).unwrap().active_tab().unwrap().id, t2);
    assert_eq!(ws.window(w1).unwrap().tabs().len(), 1);
    // Moving the last tab out closes the source window.
    assert_eq!(
        ws.move_tab(t1, w2, 99),
        Some(TabMoved {
            closed_window: Some(w1)
        })
    );
    assert_eq!(ws.find_pane(p1), Some((w2, t1)));
    assert_eq!(
        ws.window(w2)
            .unwrap()
            .tabs()
            .iter()
            .map(|t| t.id)
            .collect::<Vec<_>>(),
        vec![t2, t3, t1]
    );
    // Drag out into a new window.
    let w3 = ws.move_tab_to_new_window(t3).unwrap();
    assert_eq!(ws.window(w3).unwrap().tabs()[0].id, t3);
    assert_eq!(ws.windows().len(), 2);
    let (w4, t4, _) = ws.new_window();
    assert_eq!(
        ws.move_tab_to_new_window(t4),
        None,
        "the only tab moves the window instead"
    );
    assert!(ws.window(w4).is_some());
}

// ---- session --------------------------------------------------------------------------------

fn scratch_dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("inkterm-layout-{tag}-"))
        .tempdir()
        .unwrap()
}

/// Two windows, five tabs, nested splits, cwds, a rename, a zoom, a resized divider.
fn m4_workspace() -> (Workspace, Viewport) {
    let v = vp(1200.0, 800.0, 2.0);
    let mut ws = Workspace::new();
    let (w1, t1, _) = ws.new_window();
    ws.split(w1, Right, &v).unwrap();
    ws.split(w1, Down, &v).unwrap();
    ws.split(w1, Right, &v).unwrap();
    {
        let tab = ws.window_mut(w1).unwrap().tab_mut(t1).unwrap();
        assert!(tab.resize(Left, 40.0, &v));
    }
    let (t2, _) = ws.new_tab(w1).unwrap();
    ws.split(w1, Down, &v).unwrap();
    ws.window_mut(w1).unwrap().rename(t2, Some("logs"));
    let (_t3, _) = ws.new_tab(w1).unwrap();
    ws.window_mut(w1).unwrap().select(1);
    let (w2, _t4, _) = ws.new_window();
    ws.split(w2, Down, &v).unwrap();
    ws.split(w2, Right, &v).unwrap();
    ws.window_mut(w2)
        .unwrap()
        .active_tab_mut()
        .unwrap()
        .toggle_zoom();
    let (_t5, _) = ws.new_tab(w2).unwrap();
    let win2 = ws.window_mut(w2).unwrap();
    win2.frame = Some(Frame {
        x: 1440.0,
        y: 25.0,
        width: 900.0,
        height: 600.0,
    });
    win2.fullscreen = true;
    ws.window_mut(w1).unwrap().frame = Some(Frame {
        x: 10.0,
        y: 40.0,
        width: 1200.0,
        height: 800.0,
    });
    (ws, v)
}

fn pane_info(p: PaneId) -> PaneState {
    PaneState {
        profile: p.0.is_multiple_of(2).then(|| "work".to_owned()),
        cwd: Some(format!("/Users/me/src/project-{}", p.0)),
        name: None,
    }
}

#[test]
fn session_round_trip_two_windows_five_tabs_nested() {
    let (ws, v) = m4_workspace();
    let s1 = Session::capture(&ws, pane_info, |_| None);
    assert_eq!(s1.windows.len(), 2);
    assert_eq!(s1.windows.iter().map(|w| w.tabs.len()).sum::<usize>(), 5);

    let tmp = scratch_dir("roundtrip");

    let dir = tmp.path().to_path_buf();
    let path = dir.join("Inkterm").join("session.json");
    s1.save(&path).unwrap();
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(path.parent().unwrap()), 0o700);
    let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().collect();
    assert_eq!(leftovers.len(), 1, "no temp file left behind");

    let loaded = Session::load(&path).unwrap();
    assert_eq!(loaded, s1);
    let restored = loaded.restore().unwrap();
    assert_eq!(restored.panes.len(), 4 + 2 + 1 + 3 + 1);
    // Each restored pane carries the profile and cwd of the pane at the same tree position.
    let s2 = Session::capture(
        &restored.workspace,
        |p| {
            restored
                .panes
                .iter()
                .find(|(id, _)| *id == p)
                .map(|(_, s)| s.clone())
                .unwrap()
        },
        |_| None,
    );
    assert_eq!(
        s2, s1,
        "layout, ratios, focus, zoom, titles, frames survive a round trip"
    );
    // Same rectangles after restore.
    for (a, b) in ws.windows().iter().zip(restored.workspace.windows()) {
        for (ta, tb) in a.tabs().iter().zip(b.tabs()) {
            let ra: Vec<_> = ta.layout(&v).panes.iter().map(|p| p.px).collect();
            let rb: Vec<_> = tb.layout(&v).panes.iter().map(|p| p.px).collect();
            assert_eq!(ra, rb);
        }
    }
    // Saving again replaces the file atomically.
    s2.save(&path).unwrap();
    assert_eq!(Session::load(&path).unwrap(), s1);
}

#[test]
fn session_load_is_robust() {
    let tmp = scratch_dir("robust");
    let dir = tmp.path().to_path_buf();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("session.json");
    assert!(Session::load(&path).is_none(), "missing file");
    for bad in [
        &b"{ not json"[..],
        b"",
        b"null",
        b"{\"version\": 0, \"windows\": []}",
        b"{\"version\": 999, \"windows\": []}",
        b"{\"version\": 1, \"windows\": [{\"tabs\": [{\"layout\": {\"type\": \"bogus\"}}]}]}",
    ] {
        std::fs::write(&path, bad).unwrap();
        assert!(
            Session::load(&path).and_then(|s| s.restore()).is_none(),
            "{bad:?}"
        );
    }
    let huge = vec![b' '; usize::try_from(session::MAX_FILE_BYTES).unwrap() + 10];
    std::fs::write(&path, huge).unwrap();
    assert!(Session::load(&path).is_none(), "oversized file");
}

#[test]
fn session_restore_repairs_or_skips_bad_layouts() {
    let pane = || NodeState::Pane(PaneState::default());
    let good = NodeState::Split {
        axis: Axis::X,
        ratios: vec![f64::NAN, -1.0],
        children: vec![
            pane(),
            NodeState::Split {
                axis: Axis::X,
                ratios: vec![1.0],
                children: vec![pane()],
            },
        ],
    };
    let bad = NodeState::Split {
        axis: Axis::Y,
        ratios: vec![0.5],
        children: vec![pane(), pane()],
    };
    let tab = |layout| session::TabState {
        title: Some("\u{1b}[31mx".into()),
        focused: 9,
        zoomed: false,
        layout,
    };
    let s = Session {
        version: session::SESSION_VERSION,
        windows: vec![
            session::WindowState {
                frame: Some(Frame {
                    x: f64::NAN,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                }),
                fullscreen: false,
                active_tab: 7,
                spaces: inkterm_workspace::SpacesSession::default(),
                tabs: vec![tab(bad.clone()), tab(good)],
            },
            session::WindowState {
                frame: None,
                fullscreen: false,
                active_tab: 0,
                spaces: inkterm_workspace::SpacesSession::default(),
                tabs: vec![tab(bad)],
            },
        ],
    };
    let r = s.restore().unwrap();
    assert_eq!(
        r.workspace.windows().len(),
        1,
        "the window with no valid tab is dropped"
    );
    let w = &r.workspace.windows()[0];
    assert!(w.frame.is_none(), "invalid frame dropped");
    assert_eq!(w.tabs().len(), 1);
    let t = &w.tabs()[0];
    t.tree().check().unwrap();
    assert_eq!(t.panes().len(), 2);
    assert_eq!(t.title(), Some("[31mx"), "control characters stripped");
    // Too deep.
    let mut deep = pane();
    for i in 0..(session::MAX_DEPTH + 2) {
        let axis = if i % 2 == 0 { Axis::X } else { Axis::Y };
        deep = NodeState::Split {
            axis,
            ratios: vec![0.5, 0.5],
            children: vec![deep, pane()],
        };
    }
    let s = Session {
        version: session::SESSION_VERSION,
        windows: vec![session::WindowState {
            frame: None,
            fullscreen: false,
            active_tab: 0,
            spaces: inkterm_workspace::SpacesSession::default(),
            tabs: vec![tab(deep)],
        }],
    };
    assert!(s.restore().is_none());
}

#[test]
fn session_ignores_scrollback_fields_and_unknown_keys() {
    let json = br#"{"version":1,"future":true,"windows":[{"tabs":[{"layout":
        {"type":"pane","cwd":"/tmp","scrollback":"secret"}}]}]}"#;
    let s = Session::from_json(json).unwrap();
    let r = s.restore().unwrap();
    assert_eq!(r.panes[0].1.cwd.as_deref(), Some("/tmp"));
    let out = String::from_utf8(
        Session::capture(&r.workspace, |_| r.panes[0].1.clone(), |_| None)
            .to_json()
            .unwrap(),
    )
    .unwrap();
    assert!(
        !out.contains("secret"),
        "no terminal contents are written (Q6)"
    );
}

#[test]
fn default_path_is_under_application_support() {
    if let Some(p) = session::default_path() {
        assert!(p.ends_with("Library/Application Support/Inkterm/session.json"));
    }
}

#[test]
fn debounce_with_fake_clock() {
    let t0 = Instant::now();
    let mut d = Debounce::default();
    assert!(!d.poll(t0) && d.deadline().is_none());
    d.mark(t0);
    d.mark(t0 + Duration::from_millis(900)); // does not push the deadline back
    assert_eq!(d.deadline(), Some(t0 + Duration::from_secs(1)));
    assert!(!d.poll(t0 + Duration::from_millis(999)));
    assert!(d.poll(t0 + Duration::from_secs(1)));
    assert!(!d.poll(t0 + Duration::from_secs(2)), "fires once");
    d.mark(t0 + Duration::from_secs(3));
    assert!(d.flush());
    assert!(!d.is_pending() && !d.flush());
}

// ---- property: random operation sequences ---------------------------------------------------

#[derive(Debug, Clone)]
enum Op {
    Split(Direction),
    Close(usize),
    Focus(usize),
    FocusDir(Direction),
    Cycle(bool),
    Zoom,
    Equalise,
    Resize(Direction, u8),
    Drag(usize, f64, f64),
}

fn dir() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Left), Just(Right), Just(Up), Just(Down)]
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => dir().prop_map(Op::Split),
        2 => any::<usize>().prop_map(Op::Close),
        1 => any::<usize>().prop_map(Op::Focus),
        2 => dir().prop_map(Op::FocusDir),
        1 => any::<bool>().prop_map(Op::Cycle),
        1 => Just(Op::Zoom),
        1 => Just(Op::Equalise),
        2 => (dir(), 1u8..80).prop_map(|(d, s)| Op::Resize(d, s)),
        3 => (any::<usize>(), -0.2f64..1.2, -0.2f64..1.2).prop_map(|(i, x, y)| Op::Drag(i, x, y)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn random_ops_keep_ratios_valid_and_rects_tiling(
        ops in proptest::collection::vec(op(), 1..60),
        scale in prop_oneof![Just(1.0), Just(2.0), Just(1.5)],
        w in 300.0f64..1800.0,
        h in 200.0f64..1200.0,
        margin in prop_oneof![Just(0.0), Just(8.0)],
        tab_bar in any::<bool>(),
    ) {
        let mut v = vp(w, h, scale);
        v.desk_margin = margin;
        v.tab_bar = tab_bar;
        v.title_inset = 28.0;
        v.min_pane = (40.0, 30.0);
        let mut ids = 0u64;
        let mut t = tab_with(&mut ids);
        for op in ops {
            let panes = t.panes();
            let n = panes.len();
            match op {
                Op::Split(d) => {
                    // The window model caps a tab at MAX_PANES_PER_TAB (a session restore
                    // rejects more), so the generator never builds a larger tab.
                    if n < inkterm_workspace::space::MAX_PANES_PER_TAB && t.can_split(d, &v) {
                        prop_assert!(t.split(d, next(&mut ids)));
                    }
                }
                Op::Close(i) => {
                    let r = t.close_pane(panes[i % n]);
                    prop_assert_eq!(r == PaneClose::LastPane, n == 1);
                }
                Op::Focus(i) => { t.focus(panes[i % n]); }
                Op::FocusDir(d) => { t.focus_direction(d, &v); }
                Op::Cycle(f) => { t.focus_cycle(f); }
                Op::Zoom => { t.toggle_zoom(); }
                Op::Equalise => t.equalise(),
                Op::Resize(d, s) => { t.resize(d, f64::from(s), &v); }
                Op::Drag(i, fx, fy) => {
                    let c = t.layout(&v);
                    if !c.dividers.is_empty() {
                        let d = &c.dividers[i % c.dividers.len()];
                        let hit = d.hit.to_points(scale);
                        let (x, y) = (hit.x + hit.w / 2.0, hit.y + hit.h / 2.0);
                        if let Some(drag) = t.begin_drag(x, y, &v) {
                            let a = c.area.to_points(scale);
                            t.drag(&drag, a.x + a.w * fx, a.y + a.h * fy, &v);
                        }
                    }
                }
            }
            if let Err(e) = t.tree().check() {
                prop_assert!(false, "invariant broken: {}", e);
            }
            prop_assert!(t.tree().contains(t.focused()));
            let mut mru = t.mru().to_vec();
            mru.sort_unstable();
            let mut all = t.panes();
            all.sort_unstable();
            prop_assert_eq!(mru, all, "focus history holds exactly the panes");
            let c = t.layout(&v);
            assert_tiles(&c);
            if t.is_zoomed() {
                prop_assert_eq!(c.panes.len(), 1);
            } else {
                prop_assert_eq!(c.panes.len(), t.panes().len());
            }
        }
        // The session round trip keeps the tree. serde_json (without `float_roundtrip`) may
        // parse a ratio 1 ulp off, which can move a boundary sitting exactly on .5 px by 1 px.
        let mut ws = Workspace::new();
        let (w, _, _) = ws.new_window();
        let win = ws.window_mut(w).unwrap();
        let old = win.active_tab().unwrap().id;
        win.push_tab(t.clone());
        win.remove_tab(old);
        let s = Session::capture(&ws, |_| PaneState::default(), |_| None);
        let r = Session::from_json(&s.to_json().unwrap()).unwrap().restore().unwrap();
        let back = &r.workspace.windows()[0].tabs()[0];
        let ra: Vec<_> = t.layout(&v).panes.iter().map(|p| p.px).collect();
        let rb: Vec<_> = back.layout(&v).panes.iter().map(|p| p.px).collect();
        prop_assert_eq!(ra.len(), rb.len());
        for (a, b) in ra.iter().zip(&rb) {
            let close = (a.x - b.x).abs() <= 1
                && (a.y - b.y).abs() <= 1
                && (a.right() - b.right()).abs() <= 1
                && (a.bottom() - b.bottom()).abs() <= 1;
            prop_assert!(close, "{:?} vs {:?}", a, b);
        }
        let pos = |x: &Tab| x.panes().iter().position(|p| *p == x.focused());
        prop_assert_eq!(pos(back), pos(&t));
        prop_assert_eq!(back.is_zoomed(), t.is_zoomed());
    }
}

/// FR-SB-5 / D-SB-x: the sidebar offsets the tab bar and the sheets, and with no sidebar the
/// frame is the one the layout always produced (the reference values are the pre-sidebar ones).
#[test]
fn sidebar_width_zero_gives_the_pre_sidebar_frame() {
    let t = Tab::new(TabId(1), PaneId(1));
    let frame = |margin: f64, bar: bool, inset: f64| {
        let mut v = vp(1200.0, 800.0, 2.0);
        v.desk_margin = margin;
        v.title_inset = inset;
        v.tab_bar = bar;
        let c = t.layout(&v);
        (c.tab_bar, c.area)
    };
    // No margin, no bar, no inset: the sheet fills the window.
    assert_eq!(
        frame(0.0, false, 0.0),
        (None, PxRect::new(0, 0, 2400, 1600))
    );
    // 12 pt margin (24 px), 28 pt title strip (56 px), tab bar of 30 pt (60 px).
    assert_eq!(
        frame(12.0, true, 28.0),
        (
            Some(PxRect::new(0, 56, 2400, 60)),
            PxRect::new(24, 140, 2352, 1436)
        )
    );
    // Margin without a bar keeps the strip above the sheet.
    assert_eq!(
        frame(12.0, false, 28.0),
        (None, PxRect::new(24, 80, 2352, 1496))
    );
}

/// With a sidebar the bar and the sheets start at its inner edge, the sheet keeps its margin
/// from there, and the top rows do not move.
#[test]
fn sidebar_offsets_bar_and_sheets_from_its_inner_edge() {
    let t = Tab::new(TabId(1), PaneId(1));
    let frame = |margin: f64, bar: bool, side: f64| {
        let mut v = vp(1200.0, 800.0, 2.0);
        v.desk_margin = margin;
        v.title_inset = 28.0;
        v.tab_bar = bar;
        v.sidebar_w = side;
        let c = t.layout(&v);
        (c.tab_bar, c.area)
    };
    // 220 pt sidebar = 440 px, flush at x = 0; no margin, no bar.
    assert_eq!(
        frame(0.0, false, 220.0),
        (None, PxRect::new(440, 0, 1960, 1600))
    );
    // Margin 12 pt (24 px) from the sidebar's inner edge; the right margin is unchanged.
    assert_eq!(
        frame(12.0, true, 220.0),
        (
            Some(PxRect::new(440, 56, 1960, 60)),
            PxRect::new(464, 140, 1912, 1436)
        )
    );
    // A 40 pt strip (80 px) is the same rule.
    assert_eq!(
        frame(12.0, true, 40.0),
        (
            Some(PxRect::new(80, 56, 2320, 60)),
            PxRect::new(104, 140, 2272, 1436)
        )
    );
}

/// A sidebar wider than the window cannot push the sheet past the window edge.
#[test]
fn sidebar_wider_than_window_leaves_an_empty_area() {
    let t = Tab::new(TabId(1), PaneId(1));
    let mut v = vp(100.0, 100.0, 1.0);
    v.desk_margin = 12.0;
    v.sidebar_w = 400.0;
    let c = t.layout(&v);
    assert_eq!(c.area.w, 0);
    assert_eq!(c.area.x, 100, "the area starts at the window's right edge");
}
