//! T-SB-HIT: row, disclosure, `+`, close, header, strip and handle hit tests; drop positions;
//! scroll under the header; the resize handle's overlap with the close button.
#![allow(clippy::expect_used, clippy::float_cmp)] // fixtures: a failed expect fails the test; exact geometry

use crate::common::{Names, input, sample};
use inkterm_workspace::config::Collapse;
use inkterm_workspace::view::{HANDLE_INSIDE_RIGHT_PT, Hit, RowPart, drag_started};
use inkterm_workspace::{Command, RowTarget, Side, SidebarConfig, ViewInput};

/// T-SB-HIT: a point reports the row part under it.
#[test]
fn t_sb_hit_reports_the_row_part() {
    let (sb, s1, ..) = sample();
    let config = SidebarConfig::default();
    let view = sb.view(&input(&config, 1200.0), &Names);
    let header = view.header.as_ref().expect("header");
    assert_eq!(
        view.hit_test(header.plus.hit.x + 1.0, header.plus.hit.y + 1.0),
        Hit::NewSpace
    );
    let space_row = &view.rows[0];
    let x = space_row.rect.x + 100.0;
    let y = space_row.rect.y + 5.0;
    assert_eq!(
        view.hit_test(x, y),
        Hit::Row {
            target: RowTarget::Space(s1),
            part: RowPart::Label
        }
    );
    let disc = space_row.disclosure.expect("space disclosure");
    assert_eq!(
        view.hit_test(disc.hit.x + 2.0, disc.hit.y + 2.0),
        Hit::Row {
            target: RowTarget::Space(s1),
            part: RowPart::Disclosure
        }
    );
    let close = space_row.close.hit;
    assert_eq!(
        view.hit_test(close.x + 1.0, close.y + 1.0),
        Hit::Row {
            target: RowTarget::Space(s1),
            part: RowPart::Close
        }
    );
    let plus = space_row.plus.expect("plus on space rows").hit;
    assert_eq!(
        view.hit_test(plus.x + 1.0, plus.y + 1.0),
        Hit::Row {
            target: RowTarget::Space(s1),
            part: RowPart::Plus
        }
    );
    assert_eq!(view.hit_test(view.width + 50.0, 100.0), Hit::Outside);
}

/// T-SB-HIT: the scrolled-row repro. Scroll 10 moves the first row to y 38..58, under the
/// header at y 28..48; a click at y 40 in the header never reaches that row.
#[test]
fn t_sb_hit_header_wins_over_a_scrolled_row_under_it() {
    let (sb, ..) = sample();
    let config = SidebarConfig::default();
    let scrolled = ViewInput {
        content_h: 90.0,
        scroll: 10.0,
        ..input(&config, 1200.0)
    };
    let view = sb.view(&scrolled, &Names);
    assert_eq!(view.scroll, 10.0);
    let first = &view.rows[0];
    assert!(
        first.rect.y < 48.0 && first.rect.y + first.rect.h > 40.0,
        "the repro row sits under the header"
    );
    assert_eq!(
        view.hit_test(100.0, 40.0),
        Hit::Empty,
        "a header click is not a row click"
    );
    let plus = view.header.as_ref().expect("header").plus.hit;
    assert_eq!(
        view.hit_test(plus.x + 1.0, 40.0),
        Hit::NewSpace,
        "the header + still works"
    );
    // Below the header the scrolled row is hit normally.
    assert_eq!(
        view.hit_test(100.0, 55.0),
        Hit::Row {
            target: first.target,
            part: RowPart::Label
        }
    );
}

/// T-SB-HIT: the resize handle (10 pt, centred on the edge) wins over the close button in the
/// 3 pt where they overlap.
#[test]
fn t_sb_hit_handle_wins_over_the_close_button_overlap() {
    let (sb, ..) = sample();
    let config = SidebarConfig::default();
    let view = sb.view(&input(&config, 1200.0), &Names);
    let row = &view.rows[0];
    let handle = view.handle.expect("handle");
    let overlap_x = handle.x + 1.0;
    assert!(
        row.close.hit.contains(overlap_x, row.rect.y + 5.0),
        "the close hit reaches the handle"
    );
    assert_eq!(view.hit_test(overlap_x, row.rect.y + 5.0), Hit::Handle);
}

/// T-SB-HIT: drop positions choose the row below the pointer, or the end of the list.
#[test]
fn t_sb_hit_drop_positions_pick_the_row_below_or_the_end() {
    let (sb, s1, ..) = sample();
    let config = SidebarConfig::default();
    let view = sb.view(&input(&config, 1200.0), &Names);
    let first = &view.rows[0];
    let drop = view.drop_position(first.rect.y + 2.0).expect("drop");
    assert_eq!(drop.before, Some(RowTarget::Space(s1)));
    assert_eq!(drop.line_y, first.rect.y);
    let end = view.drop_position(10_000.0).expect("end");
    assert_eq!(end.before, None);
    assert!(drag_started(3.0, 3.0), "4.2 pt is past the 4 pt threshold");
    assert!(!drag_started(2.0, 1.0));
}

/// T-SB-HIT: a collapsed strip hits its cells, and nothing else.
#[test]
fn t_sb_hit_strip_cells_switch_their_space() {
    let (mut sb, _, s2, _) = sample();
    sb.apply(Command::SetShown(Some(false))).expect("collapse");
    let config = SidebarConfig {
        collapsed: Collapse::Strip,
        ..SidebarConfig::default()
    };
    let view = sb.view(&input(&config, 1200.0), &Names);
    let cell = view.strip[1].rect;
    assert_eq!(view.hit_test(cell.x + 2.0, cell.y + 2.0), Hit::Strip(s2));
    assert_eq!(view.hit_test(cell.x + 2.0, 5_000.0), Hit::Empty);
}

/// D460: a sidebar at the right side is the one at the left side moved: the same point of it hits
/// the same thing, and the panes left of it are outside.
#[test]
fn t_sb_hit_right_side_is_the_left_side_moved() {
    let (mut sb, ..) = sample();
    for shown in [true, false] {
        sb.apply(Command::SetShown(Some(shown))).expect("shown");
        let left = SidebarConfig::default();
        let right = SidebarConfig {
            side: Side::Right,
            ..left
        };
        let mut a = input(&left, 1200.0);
        a.waiting = 2;
        let b = ViewInput {
            config: &right,
            ..a
        };
        let (a, b) = (sb.view(&a, &Names), sb.view(&b, &Names));
        let dx = 1200.0 - a.width;
        assert_eq!((b.rect.x, b.width), (dx, a.width));
        assert_eq!((a.pane_origin_x, b.pane_origin_x), (a.width, 0.0));
        // The handles are at opposite edges, so both edges are left out.
        let mut x = 7.0;
        while x < a.width - 7.0 {
            for y in 0..400 {
                let y = f64::from(y) * 2.0;
                assert_eq!(b.hit_test(x + dx, y), a.hit_test(x, y), "{x} {y}");
            }
            x += 1.0;
        }
        assert_eq!(b.hit_test(100.0, 100.0), Hit::Outside);
        assert_eq!(b.hit_test(1200.0, 100.0), Hit::Outside);
    }
}

/// D461: the handle at the right side covers the rule only, so the outermost disclosure triangle
/// (3 pt inside) keeps its clicks.
#[test]
fn t_sb_hit_right_side_handle_leaves_the_triangles() {
    let (sb, s1, ..) = sample();
    let config = SidebarConfig {
        side: Side::Right,
        ..SidebarConfig::default()
    };
    let view = sb.view(&input(&config, 1200.0), &Names);
    let y = view.rows[0].rect.y + 5.0;
    assert_eq!(view.hit_test(view.rect.x - 8.0, y), Hit::Handle);
    assert_eq!(view.hit_test(view.rect.x - 8.5, y), Hit::Outside);
    assert_eq!(view.hit_test(view.rect.x + 1.0, y), Hit::Handle);
    assert_eq!(
        view.hit_test(view.rect.x + HANDLE_INSIDE_RIGHT_PT, y),
        Hit::Row {
            target: RowTarget::Space(s1),
            part: RowPart::Disclosure
        }
    );
}
