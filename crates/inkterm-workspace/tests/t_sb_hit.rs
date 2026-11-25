//! T-SB-HIT: row, disclosure, `+`, close, header, strip and handle hit tests; drop positions;
//! scroll under the header; the resize handle's overlap with the close button.
#![allow(clippy::expect_used, clippy::float_cmp)] // fixtures: a failed expect fails the test; exact geometry

mod common;

use common::{Names, input, sample};
use inkterm_workspace::config::Collapse;
use inkterm_workspace::view::{Hit, RowPart, drag_started};
use inkterm_workspace::{Command, RowTarget, SidebarConfig, ViewInput};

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

/// T-SB-HIT: the scrolled-row repro. Scroll 10 moves the first row to y 40..62, under the
/// header at y 28..50; a click at y 48 in the header never reaches that row.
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
        first.rect.y < 50.0 && first.rect.y + first.rect.h > 48.0,
        "the repro row sits under the header"
    );
    assert_eq!(
        view.hit_test(100.0, 48.0),
        Hit::Empty,
        "a header click is not a row click"
    );
    let plus = view.header.as_ref().expect("header").plus.hit;
    assert_eq!(
        view.hit_test(plus.x + 1.0, 48.0),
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
