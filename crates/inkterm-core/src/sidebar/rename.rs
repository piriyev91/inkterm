//! The decisions of the sidebar row rename (FR-SB-9, D-SB-w), as pure functions: where the field
//! sits over a row's label, what a commit stores, when an open edit is dropped, and what counts as
//! a double-click on a row. The `NSTextField` itself is `tab_editor.rs`; the glue that opens it is
//! `win/sidebar_rename.rs`.

use std::time::{Duration, Instant};

use inkterm_workspace::RowTarget;
use inkterm_workspace::space::sanitise_name;
use inkterm_workspace::view::Rect;

/// The double-click time when the system's is not known (tests; the macOS default): the
/// application passes `NSEvent.doubleClickInterval` to [`is_row_double`] (bugfix-1 D-BF1-44).
pub const DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// Where a row's label starts after its indent, in points: the disclosure box (16), the mark
/// slot (9) and the gap (6). Mirrors `LABEL_INDENT_PT` of `inkterm-render`'s sidebar drawing.
pub const LABEL_INDENT_PT: f64 = 16.0 + 9.0 + 6.0;
/// Right padding of a row's content, in points (the drawing's `RIGHT_PAD_PT`).
const RIGHT_PAD_PT: f64 = 8.0;
/// The narrowest field worth opening, in points: a row with less label room is not renamed.
const MIN_FIELD_PT: f64 = 40.0;

/// The field's rectangle over a row's label (points, top-left origin, the sidebar's space), for a
/// row `rect` with `indent`. The rows scroll under the fixed header: the row must lie fully inside
/// `rows_top..rows_bottom`, else `None` (a row scrolled out of view is not edited).
#[must_use]
pub fn label_rect(rect: Rect, indent: f64, rows_top: f64, rows_bottom: f64) -> Option<Rect> {
    if rect.y < rows_top || rect.y + rect.h > rows_bottom {
        return None;
    }
    let x = rect.x + indent + LABEL_INDENT_PT;
    let w = rect.x + rect.w - RIGHT_PAD_PT - x;
    (w >= MIN_FIELD_PT).then_some(Rect {
        x,
        y: rect.y,
        w,
        h: rect.h,
    })
}

/// The scroll offset that shows a row fully (FR-SB-9: a rename of a row out of view scrolls it in
/// first). `row_y` and `row_h` are the row's absolute position in the list (scroll 0), `top` and
/// `bottom` the rows' window (below the fixed header, down to the content end), `current` the
/// offset now. A row already fully in view keeps `current`; one above goes to the top edge, one
/// below or partly below to the bottom edge; the result is clamped to `0..=max`.
#[must_use]
pub fn reveal_scroll(current: f64, row_y: f64, row_h: f64, top: f64, bottom: f64, max: f64) -> f64 {
    let next = if row_y - current < top {
        row_y - top
    } else if row_y + row_h - current > bottom {
        row_y + row_h - bottom
    } else {
        current
    };
    next.clamp(0.0, max.max(0.0))
}

/// The name a committed text stores: control characters removed, capped, trimmed (the workspace
/// crate's rename rule, which is the tab title rule). `None` (empty or control-only) returns the
/// row to its automatic name.
#[must_use]
pub fn committed_name(text: &str) -> Option<String> {
    sanitise_name(text)
}

/// An open sidebar rename: the row, the structure it was opened against and the field's rect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Open {
    /// The row being renamed.
    pub target: RowTarget,
    /// `Model::sidebar_structure` when the editor opened.
    pub structure: u64,
    /// The field's rectangle when it opened.
    pub rect: Rect,
    /// [`label_key`] of the label the field opened with.
    pub label: u64,
}

/// A key of a label text, to tell later whether a commit left it as it was.
#[must_use]
pub fn label_key(label: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    label.hash(&mut h);
    h.finish()
}

/// Whether a committed `text` changes nothing: it equals the label shown when the field opened.
/// Such a commit is a cancel, so F2 or a double-click followed by Enter never pins an automatic
/// name; only an empty value returns the row to its automatic name.
#[must_use]
pub fn commit_unchanged(open: &Open, text: &str) -> bool {
    label_key(text) == open.label
}

/// What is true now, to be compared with an [`Open`] rename.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Now {
    /// Whether the row still exists in the model.
    pub exists: bool,
    /// `Model::sidebar_structure` now.
    pub structure: u64,
    /// The row's field rectangle now; `None` when the row is not fully in view.
    pub rect: Option<Rect>,
    /// Whether the sidebar is drawn expanded (a strip or a hidden sidebar has no rows).
    pub expanded: bool,
    /// Whether the window has the keys.
    pub key: bool,
}

/// Why an open rename is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cancel {
    /// The row is gone.
    RowGone,
    /// Spaces, tabs or panes were added, removed or moved.
    Structure,
    /// The sidebar is a strip or hidden.
    NotExpanded,
    /// The window lost the keys.
    NotKey,
    /// The row scrolled out of view.
    OutOfView,
    /// The row moved or the sidebar was resized: the field no longer sits over the label.
    Moved,
}

/// Why `open` must be dropped now, if it must (FR-SB-9): the row disappears, the structure
/// changes, the sidebar hides or turns into a strip, the window loses the keys, the row scrolls
/// out of view, or the label moves.
#[must_use]
pub fn cancel_reason(open: &Open, now: &Now) -> Option<Cancel> {
    if !now.key {
        return Some(Cancel::NotKey);
    }
    if !now.expanded {
        return Some(Cancel::NotExpanded);
    }
    if !now.exists {
        return Some(Cancel::RowGone);
    }
    if now.structure != open.structure {
        return Some(Cancel::Structure);
    }
    match now.rect {
        None => Some(Cancel::OutOfView),
        Some(r) if r != open.rect => Some(Cancel::Moved),
        Some(_) => None,
    }
}

/// Whether a commit may still land on `target` (a stale end event must never rename another row):
/// the row exists and the structure is the one the editor opened against.
#[must_use]
pub fn commit_applies(open: &Open, exists: bool, structure: u64) -> bool {
    exists && structure == open.structure
}

/// Whether a press on `row` at `now` completes a double-click after `last` (FR-SB-9): the same
/// row within `interval`.
#[must_use]
pub fn is_row_double(
    last: Option<(RowTarget, Instant)>,
    row: RowTarget,
    now: Instant,
    interval: Duration,
) -> bool {
    last.is_some_and(|(r, t)| r == row && now.saturating_duration_since(t) <= interval)
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_workspace::{PaneRef, SpaceId, TabRef};

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn open_at(rect: Rect) -> Open {
        Open {
            target: RowTarget::Tab(TabRef::new(3)),
            structure: 7,
            rect,
            label: label_key("build"),
        }
    }

    #[test]
    fn a_commit_of_the_unchanged_label_is_a_cancel() {
        let open = open_at(r(0.0, 0.0, 100.0, 22.0));
        assert!(commit_unchanged(&open, "build"));
        assert!(!commit_unchanged(&open, "builds"));
        // An empty value is a rename back to the automatic name, never "unchanged".
        assert!(!commit_unchanged(&open, ""));
    }

    fn same(rect: Rect) -> Now {
        Now {
            exists: true,
            structure: 7,
            rect: Some(rect),
            expanded: true,
            key: true,
        }
    }

    #[test]
    fn the_field_sits_over_the_label_after_the_indent() {
        let f = label_rect(r(0.0, 60.0, 220.0, 22.0), 12.0, 40.0, 400.0).expect("rect");
        assert_eq!(f, r(43.0, 60.0, 220.0 - 8.0 - 43.0, 22.0));
        let deeper = label_rect(r(0.0, 60.0, 220.0, 22.0), 24.0, 40.0, 400.0).expect("rect");
        assert!((deeper.x - 55.0).abs() < 1e-9);
    }

    #[test]
    fn a_row_not_fully_in_view_has_no_field() {
        // Under the header, or cut at the bottom.
        assert_eq!(
            label_rect(r(0.0, 30.0, 220.0, 22.0), 0.0, 40.0, 400.0),
            None
        );
        assert_eq!(
            label_rect(r(0.0, 390.0, 220.0, 22.0), 0.0, 40.0, 400.0),
            None
        );
        // Exactly at the edges is in view.
        assert!(label_rect(r(0.0, 40.0, 220.0, 22.0), 0.0, 40.0, 400.0).is_some());
        assert!(label_rect(r(0.0, 378.0, 220.0, 22.0), 0.0, 40.0, 400.0).is_some());
    }

    #[test]
    fn revealing_scrolls_by_the_least_that_shows_the_row() {
        // Rows 22 pt high from y 40; the window shows 40..240; list is 600 pt long, max 440.
        let rev = |cur, y| reveal_scroll(cur, y, 22.0, 40.0, 240.0, 440.0);
        assert!(
            (rev(100.0, 150.0) - 100.0).abs() < 1e-9,
            "fully in view: unchanged"
        );
        assert!(
            (rev(100.0, 90.0) - 50.0).abs() < 1e-9,
            "above: to the top edge"
        );
        assert!(
            (rev(100.0, 130.0) - 90.0).abs() < 1e-9,
            "partly under the header"
        );
        assert!(
            (rev(0.0, 400.0) - 182.0).abs() < 1e-9,
            "below: to the bottom edge"
        );
        assert!((rev(0.0, 230.0) - 12.0).abs() < 1e-9, "partly below");
    }

    #[test]
    fn revealing_clamps_at_both_ends() {
        assert!((reveal_scroll(50.0, 40.0, 22.0, 40.0, 240.0, 440.0)).abs() < 1e-9);
        assert!((reveal_scroll(0.0, 800.0, 22.0, 40.0, 240.0, 440.0) - 440.0).abs() < 1e-9);
        assert!(
            reveal_scroll(0.0, 400.0, 22.0, 40.0, 240.0, 0.0).abs() < 1e-9,
            "no scroll range"
        );
    }

    #[test]
    fn a_rename_begins_after_the_reveal_shows_the_label() {
        let (y, h) = (400.0, 22.0);
        let before = r(0.0, y, 220.0, h);
        assert_eq!(label_rect(before, 0.0, 40.0, 240.0), None, "out of view");
        let s = reveal_scroll(0.0, y, h, 40.0, 240.0, 440.0);
        let after = r(0.0, y - s, 220.0, h);
        assert!(label_rect(after, 0.0, 40.0, 240.0).is_some());
    }

    #[test]
    fn a_row_too_narrow_for_a_field_has_none() {
        assert_eq!(
            label_rect(r(0.0, 60.0, 80.0, 22.0), 12.0, 40.0, 400.0),
            None
        );
    }

    #[test]
    fn a_commit_is_sanitised_and_empty_returns_to_the_automatic_name() {
        assert_eq!(committed_name("  api  ").as_deref(), Some("api"));
        assert_eq!(committed_name("a\u{7}b\nc").as_deref(), Some("abc"));
        assert_eq!(committed_name(""), None);
        assert_eq!(committed_name("   "), None);
        assert_eq!(committed_name("\u{1b}\t"), None);
        let long = "x".repeat(500);
        let n = committed_name(&long).expect("capped");
        assert!(n.chars().count() < 500);
    }

    #[test]
    fn an_unchanged_world_keeps_the_edit_open() {
        let rect = r(43.0, 60.0, 100.0, 22.0);
        assert_eq!(cancel_reason(&open_at(rect), &same(rect)), None);
    }

    #[test]
    fn each_cancel_condition_drops_the_edit() {
        let rect = r(43.0, 60.0, 100.0, 22.0);
        let open = open_at(rect);
        let now = same(rect);
        let why = |n: Now| cancel_reason(&open, &n);
        assert_eq!(
            why(Now {
                exists: false,
                ..now
            }),
            Some(Cancel::RowGone)
        );
        assert_eq!(
            why(Now {
                structure: 8,
                ..now
            }),
            Some(Cancel::Structure)
        );
        assert_eq!(why(Now { rect: None, ..now }), Some(Cancel::OutOfView));
        assert_eq!(
            why(Now {
                rect: Some(r(43.0, 82.0, 100.0, 22.0)),
                ..now
            }),
            Some(Cancel::Moved)
        );
        assert_eq!(
            why(Now {
                expanded: false,
                ..now
            }),
            Some(Cancel::NotExpanded)
        );
        assert_eq!(why(Now { key: false, ..now }), Some(Cancel::NotKey));
    }

    #[test]
    fn a_stale_commit_never_lands_on_a_changed_structure() {
        let open = open_at(r(0.0, 0.0, 100.0, 22.0));
        assert!(commit_applies(&open, true, 7));
        assert!(!commit_applies(&open, true, 8), "structure changed");
        assert!(!commit_applies(&open, false, 7), "row gone");
    }

    #[test]
    fn a_second_press_on_the_same_row_soon_after_is_a_double_click() {
        let t0 = Instant::now();
        let row = RowTarget::Space(SpaceId::new(1));
        let other = RowTarget::Pane(PaneRef::new(1));
        assert!(!is_row_double(None, row, t0, DOUBLE_CLICK));
        assert!(is_row_double(
            Some((row, t0)),
            row,
            t0 + Duration::from_millis(100),
            DOUBLE_CLICK
        ));
        assert!(!is_row_double(
            Some((row, t0)),
            other,
            t0 + Duration::from_millis(100),
            DOUBLE_CLICK
        ));
        assert!(!is_row_double(
            Some((row, t0)),
            row,
            t0 + Duration::from_millis(900),
            DOUBLE_CLICK
        ));
    }
}
