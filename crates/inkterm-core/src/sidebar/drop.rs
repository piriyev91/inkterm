//! Where a dragged sidebar row lands (FR-SB-10, D283): pure functions from a pointer site to a
//! drop target, or the reason there is none. No window, no model mutation: the input code
//! calls [`locate`] on the view's rows, [`resolve`] on the window's `Workspaces`, draws the
//! line or the row highlight for an `Ok`, and hands the target to `Win::apply_drop`.
//!
//! Rules (all within one window; nothing here tears a row off, D-SB-z):
//! - **Space row:** reorders among the spaces. Any site inside a space's block (its row, its
//!   tabs, its panes) counts as that space; a gap before a space row is before that space, any
//!   other site inside the block is after it.
//! - **Tab row:** onto a space row (end of that space), onto or into a gap beside tab rows (at
//!   that position), onto a pane row (after that pane's tab). A gap before a space row means
//!   the end of the space above it; above the first space there is no tab position.
//! - **Pane row:** onto a tab row or one of its pane rows (a split in that tab); a gap before a
//!   tab row or a space row (the end of the space above) is a new tab there; a gap before a
//!   pane row is inside a tab, so it counts as onto that tab. Onto a space row: refused
//!   (FR-SB-10 names no meaning for it).
//! - **Refusals:** a row dropped on itself or its own children (`Carry`), a drop that changes
//!   nothing (`NoOp`), a full target tab (`TabFull`), a site with no meaning for the dragged
//!   row (`Incompatible`). The 16-panes-per-tab limit is checked here; whether a split fits the
//!   window geometry is known only to the model, which reports it as a notice.

#![allow(dead_code, reason = "called by the sidebar input (P7b-2); tested here")]

use inkterm_workspace::space::MAX_PANES_PER_TAB;
use inkterm_workspace::{PaneRef, RowTarget, RowView, SpaceId, TabRef, Workspaces};

/// The row being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dragged {
    Space(SpaceId),
    Tab(TabRef),
    Pane(PaneRef),
}

/// Where the pointer is, in terms of rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    /// Over the middle of a row.
    OnRow(RowTarget),
    /// Between rows: before the row, or at the end of the list when `None`.
    Gap(Option<RowTarget>),
}

/// A [`Site`] with the y of what to draw: the insertion line for a gap, the row's top edge for
/// a row (its height is the row's own).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Located {
    pub site: Site,
    pub y: f64,
}

/// A resolved drop, in the vocabulary of the model operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropTarget {
    /// `Model::move_space(space, to)`: `to` is the position among the spaces once the dragged
    /// one has left the list.
    Space { to: usize },
    /// `Model::move_tab_to_space(tab, space, index)`: `index` counts the target's tabs once
    /// the dragged tab has left its own space.
    Tab { space: SpaceId, index: usize },
    /// `PaneDrop::IntoTab`: a split right of the tab's focused pane.
    PaneIntoTab { tab: TabRef },
    /// `PaneDrop::NewTab`: before the tab at `index` of the space as it is now.
    PaneNewTab { space: SpaceId, index: usize },
}

/// Why a site is not a drop target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropRefusal {
    /// The row is dropped on itself or on its own children.
    Carry,
    /// The drop would change nothing (its own place).
    NoOp,
    /// The target tab holds the most panes (D272).
    TabFull,
    /// The site has no meaning for this row.
    Incompatible,
}

/// Width of the gap zone at the top and bottom of a row, as a share of its height. The middle
/// is "on the row".
const EDGE: f64 = 0.25;

/// The site under pointer height `y`. A point in the top quarter of a row is the gap before it,
/// in the bottom quarter the gap before the next row (the end of the list after the last),
/// otherwise on the row. `None` when there are no rows or `y` is above the first row.
#[must_use]
pub fn locate(rows: &[RowView], y: f64) -> Option<Located> {
    let first = rows.first()?;
    if y < first.rect.y {
        return None;
    }
    for (i, row) in rows.iter().enumerate() {
        let (top, h) = (row.rect.y, row.rect.h);
        if y >= top + h {
            continue;
        }
        if y < top + h * EDGE {
            return Some(Located {
                site: Site::Gap(Some(row.target)),
                y: top,
            });
        }
        if y >= top + h * (1.0 - EDGE) {
            return Some(Located {
                site: Site::Gap(rows.get(i + 1).map(|next| next.target)),
                y: top + h,
            });
        }
        return Some(Located {
            site: Site::OnRow(row.target),
            y: top,
        });
    }
    let last = rows.last()?;
    Some(Located {
        site: Site::Gap(None),
        y: last.rect.y + last.rect.h,
    })
}

/// The drop `site` means for `dragged` in `ws`, or why there is none.
///
/// # Errors
/// See [`DropRefusal`].
pub fn resolve(ws: &Workspaces, dragged: Dragged, site: Site) -> Result<DropTarget, DropRefusal> {
    match dragged {
        Dragged::Space(space) => resolve_space(ws, space, site),
        Dragged::Tab(tab) => resolve_tab(ws, tab, site),
        Dragged::Pane(pane) => resolve_pane(ws, pane, site),
    }
}

/// The space a row belongs to.
fn space_of(ws: &Workspaces, row: RowTarget) -> Option<SpaceId> {
    match row {
        RowTarget::Space(s) => Some(s),
        RowTarget::Tab(t) => ws.space_of_tab(t),
        RowTarget::Pane(p) => ws.tab_of_pane(p).and_then(|tab| ws.space_of_tab(tab)),
    }
}

fn space_index(ws: &Workspaces, space: SpaceId) -> Option<usize> {
    ws.spaces().iter().position(|s| s.id() == space)
}

fn resolve_space(ws: &Workspaces, dragged: SpaceId, site: Site) -> Result<DropTarget, DropRefusal> {
    let from = space_index(ws, dragged).ok_or(DropRefusal::Incompatible)?;
    // The boundary among the spaces the site means: before `boundary`, 0..=len.
    let boundary = match site {
        Site::Gap(None) => ws.len(),
        Site::Gap(Some(RowTarget::Space(s))) => {
            space_index(ws, s).ok_or(DropRefusal::Incompatible)?
        }
        Site::Gap(Some(row)) | Site::OnRow(row) => {
            let s = space_of(ws, row).ok_or(DropRefusal::Incompatible)?;
            let at = space_index(ws, s).ok_or(DropRefusal::Incompatible)?;
            if matches!(site, Site::OnRow(_)) && at == from {
                return Err(DropRefusal::Carry);
            }
            at + 1
        }
    };
    if boundary == from || boundary == from + 1 {
        return Err(DropRefusal::NoOp);
    }
    Ok(DropTarget::Space {
        to: if boundary > from {
            boundary - 1
        } else {
            boundary
        },
    })
}

/// A position among a space's tabs: before the tab at `index` (the end when `index` is the
/// tab count).
struct Slot {
    space: SpaceId,
    index: usize,
}

/// The tab position a site means, for a tab or a pane being dragged.
fn tab_slot(ws: &Workspaces, site: Site) -> Result<Slot, DropRefusal> {
    let end_of = |si: usize| {
        let space = &ws.spaces()[si];
        Slot {
            space: space.id(),
            index: space.tabs().len(),
        }
    };
    match site {
        Site::Gap(None) => ws.len().checked_sub(1).map(end_of),
        Site::OnRow(RowTarget::Space(s)) => space_index(ws, s).map(end_of),
        // Above a space row: the end of the space above; above the first space, nothing.
        Site::Gap(Some(RowTarget::Space(s))) => space_index(ws, s)
            .and_then(|i| i.checked_sub(1))
            .map(end_of),
        Site::Gap(Some(RowTarget::Tab(t))) => tab_position(ws, t),
        // On a tab row or a pane row, or in a gap inside a tab: after that tab.
        Site::OnRow(RowTarget::Tab(t)) => tab_position(ws, t).map(|s| Slot {
            index: s.index + 1,
            ..s
        }),
        Site::OnRow(RowTarget::Pane(p)) | Site::Gap(Some(RowTarget::Pane(p))) => ws
            .tab_of_pane(p)
            .and_then(|t| tab_position(ws, t))
            .map(|s| Slot {
                index: s.index + 1,
                ..s
            }),
    }
    .ok_or(DropRefusal::Incompatible)
}

fn tab_position(ws: &Workspaces, tab: TabRef) -> Option<Slot> {
    let space = ws.space_of_tab(tab)?;
    let index = ws.space(space)?.tabs().iter().position(|t| t.id() == tab)?;
    Some(Slot { space, index })
}

fn resolve_tab(ws: &Workspaces, dragged: TabRef, site: Site) -> Result<DropTarget, DropRefusal> {
    let own = tab_position(ws, dragged).ok_or(DropRefusal::Incompatible)?;
    let own_pane = |p: PaneRef| ws.tab_of_pane(p) == Some(dragged);
    if matches!(site, Site::OnRow(RowTarget::Tab(t)) if t == dragged)
        || matches!(site, Site::OnRow(RowTarget::Pane(p)) if own_pane(p))
    {
        return Err(DropRefusal::Carry);
    }
    let slot = tab_slot(ws, site)?;
    if slot.space == own.space {
        // Same space: the target position counts the tabs once this one has left.
        if slot.index == own.index || slot.index == own.index + 1 {
            return Err(DropRefusal::NoOp);
        }
        let index = if slot.index > own.index {
            slot.index - 1
        } else {
            slot.index
        };
        return Ok(DropTarget::Tab {
            space: slot.space,
            index,
        });
    }
    Ok(DropTarget::Tab {
        space: slot.space,
        index: slot.index,
    })
}

fn resolve_pane(ws: &Workspaces, dragged: PaneRef, site: Site) -> Result<DropTarget, DropRefusal> {
    let source = ws.tab_of_pane(dragged).ok_or(DropRefusal::Incompatible)?;
    let into = |tab: TabRef| -> Result<DropTarget, DropRefusal> {
        if tab == source {
            return Err(DropRefusal::NoOp);
        }
        let full = ws
            .tab(tab)
            .is_none_or(|t| t.panes().len() >= MAX_PANES_PER_TAB);
        if full {
            return Err(DropRefusal::TabFull);
        }
        Ok(DropTarget::PaneIntoTab { tab })
    };
    match site {
        Site::OnRow(RowTarget::Pane(p)) if p == dragged => Err(DropRefusal::Carry),
        Site::OnRow(RowTarget::Pane(p)) | Site::Gap(Some(RowTarget::Pane(p))) => {
            let tab = ws.tab_of_pane(p).ok_or(DropRefusal::Incompatible)?;
            into(tab)
        }
        Site::OnRow(RowTarget::Tab(t)) => into(t),
        Site::OnRow(RowTarget::Space(_)) => Err(DropRefusal::Incompatible),
        Site::Gap(_) => {
            let slot = tab_slot(ws, site)?;
            // A lone pane dropped right where its own tab already stands changes nothing.
            let own = tab_position(ws, source).ok_or(DropRefusal::Incompatible)?;
            let alone = ws.tab(source).is_some_and(|t| t.panes().len() == 1);
            if alone
                && slot.space == own.space
                && (slot.index == own.index || slot.index == own.index + 1)
            {
                return Err(DropRefusal::NoOp);
            }
            Ok(DropTarget::PaneNewTab {
                space: slot.space,
                index: slot.index,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_workspace::view::Rect;

    fn t(n: u64) -> TabRef {
        TabRef::new(n)
    }
    fn p(n: u64) -> PaneRef {
        PaneRef::new(n)
    }

    /// Space A: tabs 1 (panes 11, 12) and 2 (pane 21); space B: tab 3 (pane 31). Returns the
    /// workspaces and the ids of A and B.
    fn fixture() -> (Workspaces, SpaceId, SpaceId) {
        let mut ws = Workspaces::new();
        let a = ws.add_space(None, t(1), p(11)).unwrap();
        ws.add_pane(t(1), p(12)).unwrap();
        ws.add_tab(a, t(2), p(21)).unwrap();
        let b = ws.add_space(None, t(3), p(31)).unwrap();
        (ws, a, b)
    }

    fn row(target: RowTarget, y: f64) -> RowView {
        // Only the target and the rectangle matter to `locate`.
        let rect = Rect {
            x: 0.0,
            y,
            w: 200.0,
            h: 20.0,
        };
        RowView {
            target,
            indent: 0.0,
            rect,
            label: String::new(),
            secondary: None,
            disclosure: None,
            close: inkterm_workspace::view::Button {
                draw: rect,
                hit: rect,
            },
            plus: None,
            mark: None,
            unseen: false,
            elapsed: None,
            exit_text: None,
            program: None,
            active: false,
            divider: false,
            count: None,
        }
    }

    #[test]
    fn locate_splits_each_row_into_edges_and_a_middle() {
        let a = SpaceId::new(1);
        let rows = [
            row(RowTarget::Space(a), 0.0),
            row(RowTarget::Tab(t(1)), 20.0),
        ];
        assert_eq!(locate(&rows, -1.0), None, "above the first row");
        assert_eq!(
            locate(&rows, 2.0).unwrap().site,
            Site::Gap(Some(RowTarget::Space(a)))
        );
        assert_eq!(
            locate(&rows, 10.0).unwrap().site,
            Site::OnRow(RowTarget::Space(a))
        );
        let low = locate(&rows, 19.0).unwrap();
        assert_eq!(low.site, Site::Gap(Some(RowTarget::Tab(t(1)))));
        assert!((low.y - 20.0).abs() < f64::EPSILON);
        let end = locate(&rows, 39.5).unwrap();
        assert_eq!(
            end.site,
            Site::Gap(None),
            "the bottom edge of the last row is the end"
        );
        assert_eq!(locate(&rows, 100.0).unwrap().site, Site::Gap(None));
        assert_eq!(locate(&[], 5.0), None);
    }

    #[test]
    fn a_space_reorders_among_spaces() {
        let (ws, a, b) = fixture();
        // A before itself, or between itself and B: nothing changes.
        assert_eq!(
            resolve(&ws, Dragged::Space(a), Site::Gap(Some(RowTarget::Space(a)))),
            Err(DropRefusal::NoOp)
        );
        assert_eq!(
            resolve(&ws, Dragged::Space(a), Site::Gap(Some(RowTarget::Space(b)))),
            Err(DropRefusal::NoOp)
        );
        // A after B (the end of the list).
        assert_eq!(
            resolve(&ws, Dragged::Space(a), Site::Gap(None)),
            Ok(DropTarget::Space { to: 1 })
        );
        // B before A; B on A's tab row is after A, which is where B already is.
        assert_eq!(
            resolve(&ws, Dragged::Space(b), Site::Gap(Some(RowTarget::Space(a)))),
            Ok(DropTarget::Space { to: 0 })
        );
        assert_eq!(
            resolve(&ws, Dragged::Space(b), Site::OnRow(RowTarget::Tab(t(2)))),
            Err(DropRefusal::NoOp)
        );
        // A space on its own row or its own tab rows carries onto itself.
        assert_eq!(
            resolve(&ws, Dragged::Space(a), Site::OnRow(RowTarget::Space(a))),
            Err(DropRefusal::Carry)
        );
        assert_eq!(
            resolve(&ws, Dragged::Space(a), Site::OnRow(RowTarget::Tab(t(2)))),
            Err(DropRefusal::Carry)
        );
    }

    #[test]
    fn a_tab_reorders_inside_its_space_with_positions_after_it_leaves() {
        let (ws, a, _b) = fixture();
        // Tab 1 is first: before itself or before tab 2 changes nothing.
        assert_eq!(
            resolve(
                &ws,
                Dragged::Tab(t(1)),
                Site::Gap(Some(RowTarget::Tab(t(1))))
            ),
            Err(DropRefusal::NoOp)
        );
        assert_eq!(
            resolve(
                &ws,
                Dragged::Tab(t(1)),
                Site::Gap(Some(RowTarget::Tab(t(2))))
            ),
            Err(DropRefusal::NoOp)
        );
        // Onto the space row: the end. Tab 1 leaves, tab 2 stays: index 1 counts tab 2 only.
        assert_eq!(
            resolve(&ws, Dragged::Tab(t(1)), Site::OnRow(RowTarget::Space(a))),
            Ok(DropTarget::Tab { space: a, index: 1 })
        );
        // Tab 2 before tab 1: index 0.
        assert_eq!(
            resolve(
                &ws,
                Dragged::Tab(t(2)),
                Site::Gap(Some(RowTarget::Tab(t(1))))
            ),
            Ok(DropTarget::Tab { space: a, index: 0 })
        );
        // On itself, or on its own pane rows: carry.
        assert_eq!(
            resolve(&ws, Dragged::Tab(t(1)), Site::OnRow(RowTarget::Tab(t(1)))),
            Err(DropRefusal::Carry)
        );
        assert_eq!(
            resolve(&ws, Dragged::Tab(t(1)), Site::OnRow(RowTarget::Pane(p(12)))),
            Err(DropRefusal::Carry)
        );
    }

    #[test]
    fn a_tab_crosses_to_another_space_at_the_end_or_at_a_position() {
        let (ws, a, b) = fixture();
        // Onto space B's row: its end (index 1); between its tabs: that position.
        assert_eq!(
            resolve(&ws, Dragged::Tab(t(1)), Site::OnRow(RowTarget::Space(b))),
            Ok(DropTarget::Tab { space: b, index: 1 })
        );
        assert_eq!(
            resolve(
                &ws,
                Dragged::Tab(t(1)),
                Site::Gap(Some(RowTarget::Tab(t(3))))
            ),
            Ok(DropTarget::Tab { space: b, index: 0 })
        );
        // The gap before B's row is the end of A; above the first space there is no position.
        assert_eq!(
            resolve(
                &ws,
                Dragged::Tab(t(3)),
                Site::Gap(Some(RowTarget::Space(b)))
            ),
            Ok(DropTarget::Tab { space: a, index: 2 })
        );
        assert_eq!(
            resolve(
                &ws,
                Dragged::Tab(t(3)),
                Site::Gap(Some(RowTarget::Space(a)))
            ),
            Err(DropRefusal::Incompatible)
        );
        // On its own pane row: carry; after itself at the end of B, its only tab: nothing changes.
        assert_eq!(
            resolve(&ws, Dragged::Tab(t(3)), Site::OnRow(RowTarget::Pane(p(31)))),
            Err(DropRefusal::Carry)
        );
        assert_eq!(
            resolve(&ws, Dragged::Tab(t(3)), Site::Gap(None)),
            Err(DropRefusal::NoOp)
        );
    }

    #[test]
    fn a_pane_goes_into_a_tab_or_becomes_a_new_tab() {
        let (ws, a, b) = fixture();
        // Onto another tab's row (or one of its pane rows): a split there.
        assert_eq!(
            resolve(&ws, Dragged::Pane(p(11)), Site::OnRow(RowTarget::Tab(t(2)))),
            Ok(DropTarget::PaneIntoTab { tab: t(2) })
        );
        assert_eq!(
            resolve(
                &ws,
                Dragged::Pane(p(11)),
                Site::OnRow(RowTarget::Pane(p(31)))
            ),
            Ok(DropTarget::PaneIntoTab { tab: t(3) })
        );
        // Onto its own tab: nothing changes; onto itself: carry.
        assert_eq!(
            resolve(&ws, Dragged::Pane(p(11)), Site::OnRow(RowTarget::Tab(t(1)))),
            Err(DropRefusal::NoOp)
        );
        assert_eq!(
            resolve(
                &ws,
                Dragged::Pane(p(11)),
                Site::OnRow(RowTarget::Pane(p(11)))
            ),
            Err(DropRefusal::Carry)
        );
        // Between tab rows: a new tab there; before a space row: the end of the space above.
        assert_eq!(
            resolve(
                &ws,
                Dragged::Pane(p(11)),
                Site::Gap(Some(RowTarget::Tab(t(2))))
            ),
            Ok(DropTarget::PaneNewTab { space: a, index: 1 })
        );
        assert_eq!(
            resolve(
                &ws,
                Dragged::Pane(p(11)),
                Site::Gap(Some(RowTarget::Space(b)))
            ),
            Ok(DropTarget::PaneNewTab { space: a, index: 2 })
        );
        assert_eq!(
            resolve(&ws, Dragged::Pane(p(11)), Site::Gap(None)),
            Ok(DropTarget::PaneNewTab { space: b, index: 1 })
        );
        // A gap between pane rows is inside a tab: onto that tab.
        assert_eq!(
            resolve(
                &ws,
                Dragged::Pane(p(21)),
                Site::Gap(Some(RowTarget::Pane(p(12))))
            ),
            Ok(DropTarget::PaneIntoTab { tab: t(1) })
        );
        // No meaning for a space row, or above the first space.
        assert_eq!(
            resolve(&ws, Dragged::Pane(p(11)), Site::OnRow(RowTarget::Space(b))),
            Err(DropRefusal::Incompatible)
        );
        assert_eq!(
            resolve(
                &ws,
                Dragged::Pane(p(11)),
                Site::Gap(Some(RowTarget::Space(a)))
            ),
            Err(DropRefusal::Incompatible)
        );
    }

    #[test]
    fn a_lone_pane_dropped_at_its_own_tab_place_is_a_no_op() {
        let (ws, _a, _b) = fixture();
        // Pane 21 is alone in tab 2 (the last of A): before tab 2, and the gap after it.
        assert_eq!(
            resolve(
                &ws,
                Dragged::Pane(p(21)),
                Site::Gap(Some(RowTarget::Tab(t(2))))
            ),
            Err(DropRefusal::NoOp)
        );
        assert_eq!(
            resolve(&ws, Dragged::Pane(p(21)), Site::OnRow(RowTarget::Tab(t(2)))),
            Err(DropRefusal::NoOp)
        );
        // A pane of a two-pane tab may become a new tab right beside its own.
        assert!(matches!(
            resolve(
                &ws,
                Dragged::Pane(p(12)),
                Site::Gap(Some(RowTarget::Tab(t(2))))
            ),
            Ok(DropTarget::PaneNewTab { index: 1, .. })
        ));
    }

    #[test]
    fn a_full_tab_refuses_a_pane() {
        let mut ws = Workspaces::new();
        ws.add_space(None, t(1), p(100)).unwrap();
        for n in 1..MAX_PANES_PER_TAB as u64 {
            ws.add_pane(t(1), p(100 + n)).unwrap();
        }
        let a = ws.spaces()[0].id();
        ws.add_tab(a, t(2), p(200)).unwrap();
        assert_eq!(
            resolve(
                &ws,
                Dragged::Pane(p(200)),
                Site::OnRow(RowTarget::Tab(t(1)))
            ),
            Err(DropRefusal::TabFull)
        );
        // The window limit does not apply: a move adds no pane.
        assert!(matches!(
            resolve(
                &ws,
                Dragged::Pane(p(100)),
                Site::OnRow(RowTarget::Tab(t(2)))
            ),
            Ok(DropTarget::PaneIntoTab { .. })
        ));
    }
}
