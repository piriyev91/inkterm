//! T-SB-MODEL: spaces, tabs, panes, naming, moves, limits and removal cascades.
#![allow(clippy::expect_used, clippy::float_cmp)] // fixtures: a failed expect is a failed test; geometry values are exact

use inkterm_workspace::space::{MAX_PANES_PER_TAB, MAX_PANES_PER_WINDOW};
use inkterm_workspace::{
    Dir, Error, PaneRef, PaneTarget, Removal, Space, SpaceId, TabRef, Workspaces,
};
use proptest::prelude::*;

fn t(n: u64) -> TabRef {
    TabRef::new(n)
}

fn p(n: u64) -> PaneRef {
    PaneRef::new(n)
}

fn first_space() -> (Workspaces, SpaceId) {
    let mut ws = Workspaces::new();
    let id = ws
        .add_space(Some("/Users/me/api".to_owned()), t(1), p(1))
        .expect("first space");
    (ws, id)
}

/// T-SB-MODEL
#[test]
fn new_space_goes_after_the_shown_one_and_is_shown() {
    let (mut ws, first) = first_space();
    let second = ws
        .add_space(Some("/tmp".to_owned()), t(2), p(2))
        .expect("second");
    let third = ws.add_space(None, t(3), p(3)).expect("third");
    ws.select_space(first).expect("select");
    let fourth = ws.add_space(None, t(4), p(4)).expect("fourth");
    let order: Vec<SpaceId> = ws.spaces().iter().map(Space::id).collect();
    assert_eq!(order, vec![first, fourth, second, third]);
    assert_eq!(ws.active_space().map(Space::id), Some(fourth));
}

/// T-SB-MODEL
#[test]
fn automatic_name_follows_the_cwd_until_renamed() {
    let (mut ws, id) = first_space();
    assert_eq!(
        ws.space(id).map(Space::display_name).as_deref(),
        Some("api")
    );
    ws.set_space_cwd(id, Some("/Users/me/web/".to_owned()))
        .expect("cwd");
    assert_eq!(
        ws.space(id).map(Space::display_name).as_deref(),
        Some("web")
    );
    ws.rename_space(id, "  Deploy\u{7} ").expect("rename");
    ws.set_space_cwd(id, Some("/Users/me/other".to_owned()))
        .expect("cwd");
    assert_eq!(
        ws.space(id).map(Space::display_name).as_deref(),
        Some("Deploy")
    );
    ws.rename_space(id, "\u{1b}  ").expect("empty rename");
    assert_eq!(
        ws.space(id).map(Space::display_name).as_deref(),
        Some("other")
    );
}

/// T-SB-MODEL
#[test]
fn fallback_name_uses_the_lowest_free_number() {
    let mut ws = Workspaces::new();
    let a = ws.add_space(None, t(1), p(1)).expect("a");
    let b = ws.add_space(None, t(2), p(2)).expect("b");
    let c = ws.add_space(None, t(3), p(3)).expect("c");
    let names: Vec<String> = [a, b, c]
        .iter()
        .map(|id| ws.space(*id).map(Space::display_name).unwrap_or_default())
        .collect();
    assert_eq!(names, vec!["Workspace 1", "Workspace 2", "Workspace 3"]);
    ws.close_space(b).expect("close");
    ws.add_space(None, t(4), p(4)).expect("d");
    let last = ws.spaces().last().map(Space::display_name);
    assert_eq!(last.as_deref(), Some("Workspace 2"));
}

/// T-SB-MODEL
#[test]
fn closing_the_shown_space_selects_the_one_below_else_above() {
    let mut ws = Workspaces::new();
    let a = ws.add_space(None, t(1), p(1)).expect("a");
    let b = ws.add_space(None, t(2), p(2)).expect("b");
    let c = ws.add_space(None, t(3), p(3)).expect("c");
    ws.select_space(b).expect("select");
    assert_eq!(ws.close_space(b).expect("close"), Removal::Space);
    assert_eq!(ws.active_space().map(Space::id), Some(c));
    assert_eq!(ws.close_space(c).expect("close"), Removal::Space);
    assert_eq!(ws.active_space().map(Space::id), Some(a));
    assert_eq!(ws.close_space(a).expect("close"), Removal::Window);
    assert!(ws.is_empty());
}

/// T-SB-MODEL
#[test]
fn tab_actions_address_the_shown_space_only() {
    let (mut ws, first) = first_space();
    let second = ws.add_space(None, t(2), p(2)).expect("second");
    ws.add_tab(second, t(3), p(3)).expect("tab in second");
    ws.select_space(first).expect("select");
    ws.cycle_tab(Dir::Next);
    assert_eq!(
        ws.shown_tab(),
        Some(t(1)),
        "cycling stays in the shown space"
    );
    ws.goto_tab(2);
    assert_eq!(ws.shown_tab(), Some(t(1)), "one tab in the shown space");
    assert_eq!(ws.tab_count(), 3);
    assert_eq!(
        ws.flat_tabs(),
        vec![t(1), t(2), t(3)]
            .into_iter()
            .filter(|x| *x != t(3))
            .chain([t(3)])
            .collect::<Vec<_>>()
    );
}

/// T-SB-MODEL
#[test]
fn cycling_spaces_wraps_and_goto_nine_is_the_last() {
    let mut ws = Workspaces::new();
    let ids: Vec<SpaceId> = (1..=3)
        .map(|n| ws.add_space(None, t(n), p(n)).expect("space"))
        .collect();
    ws.cycle_space(Dir::Next);
    assert_eq!(ws.active_space().map(Space::id), Some(ids[0]));
    ws.cycle_space(Dir::Prev);
    assert_eq!(ws.active_space().map(Space::id), Some(ids[2]));
    ws.goto_space(9);
    assert_eq!(ws.active_space().map(Space::id), Some(ids[2]));
    ws.goto_space(2);
    assert_eq!(ws.active_space().map(Space::id), Some(ids[1]));
}

/// T-SB-MODEL
#[test]
fn removing_the_last_pane_of_the_last_tab_empties_the_window() {
    let (mut ws, _) = first_space();
    assert_eq!(ws.remove_pane(p(1)).expect("pane"), Removal::Window);
    assert!(ws.is_empty());
    assert_eq!(ws.shown_tab(), None);
}

/// T-SB-MODEL
#[test]
fn removing_a_tab_or_pane_cascades_to_its_space() {
    let (mut ws, first) = first_space();
    ws.add_pane(t(1), p(2)).expect("split");
    assert_eq!(ws.remove_pane(p(2)).expect("pane"), Removal::Pane);
    let second = ws.add_space(None, t(2), p(3)).expect("second");
    assert_eq!(ws.remove_tab(t(2)).expect("tab"), Removal::Space);
    assert!(ws.space(second).is_none());
    assert!(ws.space(first).is_some());
}

/// T-SB-MODEL
#[test]
fn pane_limits_hold_per_tab_and_per_window() {
    let (mut ws, _) = first_space();
    for n in 2..=(MAX_PANES_PER_TAB as u64) {
        ws.add_pane(t(1), p(n)).expect("within the tab limit");
    }
    assert_eq!(
        ws.add_pane(t(1), p(100)),
        Err(Error::TabFull {
            limit: MAX_PANES_PER_TAB
        })
    );
    let mut next = 1_000;
    while ws.pane_count() < MAX_PANES_PER_WINDOW {
        next += 1;
        ws.add_tab(ws.space_of_tab(t(1)).expect("space"), t(next), p(next))
            .expect("tab");
    }
    assert_eq!(
        ws.add_space(None, t(9_999), p(9_999)),
        Err(Error::WindowFull {
            limit: MAX_PANES_PER_WINDOW
        })
    );
    assert_eq!(ws.pane_count(), MAX_PANES_PER_WINDOW);
}

/// T-SB-MODEL
#[test]
fn move_pane_to_a_tab_or_a_new_tab_keeps_the_pane_id() {
    let (mut ws, first) = first_space();
    ws.add_pane(t(1), p(2)).expect("split");
    ws.add_tab(first, t(2), p(3)).expect("tab");
    assert_eq!(
        ws.move_pane(p(2), PaneTarget::Tab(t(2))).expect("move"),
        Removal::None
    );
    assert_eq!(ws.tab_of_pane(p(2)), Some(t(2)));
    let moved = ws.move_pane(
        p(3),
        PaneTarget::NewTab {
            space: first,
            tab: t(4),
        },
    );
    assert_eq!(moved.expect("new tab"), Removal::None);
    assert_eq!(ws.tab_of_pane(p(3)), Some(t(4)));
    assert_eq!(ws.tab(t(1)).map(|tab| tab.panes().len()), Some(1));
}

/// T-SB-MODEL
#[test]
fn moving_the_last_pane_closes_the_source_tab_without_taking_the_target() {
    let (mut ws, first) = first_space();
    let second = ws.add_space(None, t(2), p(2)).expect("second");
    let moved = ws.move_pane(
        p(1),
        PaneTarget::NewTab {
            space: second,
            tab: t(3),
        },
    );
    assert_eq!(moved.expect("move"), Removal::Space);
    assert!(ws.space(first).is_none());
    assert_eq!(ws.tab_of_pane(p(1)), Some(t(3)));
}

/// T-SB-MODEL
#[test]
fn moving_a_pane_into_a_full_tab_is_refused_and_changes_nothing() {
    let (mut ws, _) = first_space();
    for n in 2..=(MAX_PANES_PER_TAB as u64) {
        ws.add_pane(t(1), p(n)).expect("fill");
    }
    ws.add_tab(ws.space_of_tab(t(1)).expect("space"), t(2), p(100))
        .expect("tab");
    let before = ws.clone();
    assert_eq!(
        ws.move_pane(p(100), PaneTarget::Tab(t(1))),
        Err(Error::TabFull {
            limit: MAX_PANES_PER_TAB
        })
    );
    assert_eq!(ws, before);
}

/// T-SB-MODEL
#[test]
fn moving_tabs_between_and_within_spaces() {
    let (mut ws, first) = first_space();
    ws.add_tab(first, t(2), p(2)).expect("tab");
    ws.add_tab(first, t(3), p(3)).expect("tab");
    let second = ws.add_space(None, t(4), p(4)).expect("second");
    ws.move_tab(t(3), first, 0).expect("reorder");
    assert_eq!(ws.flat_tabs(), vec![t(3), t(1), t(2), t(4)]);
    assert_eq!(ws.move_tab(t(4), first, 1).expect("cross"), Removal::Space);
    assert!(ws.space(second).is_none());
    assert_eq!(ws.flat_tabs(), vec![t(3), t(4), t(1), t(2)]);
}

/// T-SB-MODEL
#[test]
fn duplicate_ids_and_unknown_ids_are_refused() {
    let (mut ws, first) = first_space();
    assert_eq!(
        ws.add_space(None, t(1), p(9)),
        Err(Error::DuplicateTab(t(1)))
    );
    assert_eq!(ws.add_pane(t(1), p(1)), Err(Error::DuplicatePane(p(1))));
    assert_eq!(ws.remove_tab(t(77)), Err(Error::UnknownTab(t(77))));
    assert_eq!(ws.remove_pane(p(77)), Err(Error::UnknownPane(p(77))));
    assert!(ws.rename_space(SpaceId::new(999), "x").is_err());
    assert!(ws.select_space(first).is_ok());
}

/// One random operation on the model; selectors index the current state.
#[derive(Debug, Clone)]
enum Op {
    AddSpace,
    AddTab(u8),
    AddPane(u8),
    RemovePane(u8),
    RemoveTab(u8),
    CloseSpace(u8),
    MoveTab(u8, u8, u8),
    MovePaneToTab(u8, u8),
    MovePaneToNewTab(u8, u8),
    MoveSpace(u8, u8),
    MoveTabToNewSpace(u8),
    CycleSpace(bool),
    CycleTab(bool),
    SelectTab(u8),
}

/// Weighted toward pane growth, so random sequences reach the 16-per-tab and 64-per-window
/// limits (the refusals are then exercised as well).
fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        2 => Just(Op::AddSpace),
        3 => any::<u8>().prop_map(Op::AddTab),
        14 => any::<u8>().prop_map(Op::AddPane),
        2 => any::<u8>().prop_map(Op::RemovePane),
        2 => any::<u8>().prop_map(Op::RemoveTab),
        1 => any::<u8>().prop_map(Op::CloseSpace),
        2 => (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(a, b, c)| Op::MoveTab(a, b, c)),
        2 => (any::<u8>(), any::<u8>()).prop_map(|(a, b)| Op::MovePaneToTab(a, b)),
        2 => (any::<u8>(), any::<u8>()).prop_map(|(a, b)| Op::MovePaneToNewTab(a, b)),
        1 => (any::<u8>(), any::<u8>()).prop_map(|(a, b)| Op::MoveSpace(a, b)),
        2 => any::<u8>().prop_map(Op::MoveTabToNewSpace),
        1 => any::<bool>().prop_map(Op::CycleSpace),
        1 => any::<bool>().prop_map(Op::CycleTab),
        1 => any::<u8>().prop_map(Op::SelectTab),
    ]
}

fn pick<T: Copy>(items: &[T], selector: u8) -> Option<T> {
    if items.is_empty() {
        None
    } else {
        items.get(usize::from(selector) % items.len()).copied()
    }
}

/// The invariants of the model (FR-SB-1, FR-SB-2): tabs and panes each appear once, every space
/// has tabs, the shown indices are valid, and both limits hold.
fn check_invariants(ws: &Workspaces) {
    let tabs = ws.flat_tabs();
    let mut unique = tabs.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), tabs.len(), "a tab sits in two places");
    let panes: Vec<PaneRef> = ws.panes().collect();
    let mut unique_panes = panes.clone();
    unique_panes.sort_unstable();
    unique_panes.dedup();
    assert_eq!(unique_panes.len(), panes.len(), "a pane sits in two tabs");
    assert_eq!(panes.len(), ws.pane_count());
    assert!(ws.pane_count() <= MAX_PANES_PER_WINDOW);
    for space in ws.spaces() {
        assert!(!space.tabs().is_empty(), "an empty space survived");
        assert!(space.active_tab_index() < space.tabs().len());
        for tab in space.tabs() {
            assert!(!tab.panes().is_empty(), "an empty tab survived");
            assert!(tab.panes().len() <= MAX_PANES_PER_TAB);
        }
    }
    if ws.is_empty() {
        assert_eq!(ws.shown_tab(), None);
    } else {
        assert!(ws.active_index() < ws.len());
        assert!(ws.shown_tab().is_some());
    }
}

proptest! {
    /// T-SB-MODEL proptest: random operation sequences keep every invariant. Refused
    /// operations must not change the model.
/// T-SB-MODEL
    #[test]
    fn random_sequences_keep_the_invariants(ops in proptest::collection::vec(op_strategy(), 1..400)) {
        let mut ws = Workspaces::new();
        let mut next: u64 = 1;
        let mut fresh = || { next += 1; next };
        for op in ops {
            let spaces: Vec<SpaceId> = ws.spaces().iter().map(Space::id).collect();
            let tabs = ws.flat_tabs();
            let panes: Vec<PaneRef> = ws.panes().collect();
            let before = ws.clone();
            let result: Result<(), Error> = match op {
                Op::AddSpace => ws.add_space(None, t(fresh()), p(fresh())).map(|_| ()),
                Op::AddTab(s) => match pick(&spaces, s) {
                    Some(space) => ws.add_tab(space, t(fresh()), p(fresh())),
                    None => Ok(()),
                },
                Op::AddPane(s) => match pick(&tabs, s) {
                    Some(tab) => ws.add_pane(tab, p(fresh())),
                    None => Ok(()),
                },
                Op::RemovePane(s) => match pick(&panes, s) {
                    Some(pane) => ws.remove_pane(pane).map(|_| ()),
                    None => Ok(()),
                },
                Op::RemoveTab(s) => match pick(&tabs, s) {
                    Some(tab) => ws.remove_tab(tab).map(|_| ()),
                    None => Ok(()),
                },
                Op::CloseSpace(s) => match pick(&spaces, s) {
                    Some(space) => ws.close_space(space).map(|_| ()),
                    None => Ok(()),
                },
                Op::MoveTab(a, b, i) => match (pick(&tabs, a), pick(&spaces, b)) {
                    (Some(tab), Some(space)) => ws.move_tab(tab, space, usize::from(i)).map(|_| ()),
                    _ => Ok(()),
                },
                Op::MovePaneToTab(a, b) => match (pick(&panes, a), pick(&tabs, b)) {
                    (Some(pane), Some(tab)) => ws.move_pane(pane, PaneTarget::Tab(tab)).map(|_| ()),
                    _ => Ok(()),
                },
                Op::MovePaneToNewTab(a, b) => match (pick(&panes, a), pick(&spaces, b)) {
                    (Some(pane), Some(space)) => ws
                        .move_pane(pane, PaneTarget::NewTab { space, tab: t(fresh()) })
                        .map(|_| ()),
                    _ => Ok(()),
                },
                Op::MoveSpace(a, to) => match pick(&spaces, a) {
                    Some(space) => ws.move_space(space, usize::from(to)),
                    None => Ok(()),
                },
                Op::MoveTabToNewSpace(a) => match pick(&tabs, a) {
                    Some(tab) => ws.move_tab_to_new_space(tab, None).map(|_| ()),
                    None => Ok(()),
                },
                Op::CycleSpace(forward) => {
                    ws.cycle_space(if forward { Dir::Next } else { Dir::Prev });
                    Ok(())
                }
                Op::CycleTab(forward) => {
                    ws.cycle_tab(if forward { Dir::Next } else { Dir::Prev });
                    Ok(())
                }
                Op::SelectTab(s) => match pick(&tabs, s) {
                    Some(tab) => ws.select_tab(tab),
                    None => Ok(()),
                },
            };
            if result.is_err() {
                prop_assert_eq!(&ws, &before, "a refused change must leave the model as it was");
            }
            check_invariants(&ws);
        }
    }
}

proptest! {
    /// T-SB-MODEL property: moving a tab into a space keeps that space's shown tab, at any index.
    #[test]
    fn t_sb_model_move_tab_keeps_the_target_shown_tab(extra in 0usize..6, index in 0usize..10) {
        let mut ws = Workspaces::new();
        let source = ws.add_space(None, t(1), p(1)).expect("source");
        for k in 0..extra {
            ws.add_tab(source, t(10 + k as u64), p(10 + k as u64)).expect("source tab");
        }
        let target = ws.add_space(None, t(90), p(90)).expect("target");
        ws.add_tab(target, t(91), p(91)).expect("target tab");
        ws.add_tab(target, t(92), p(92)).expect("target tab");
        ws.select_tab(t(91)).expect("shown");
        ws.select_space(source).expect("show source");
        ws.move_tab(t(1), target, index).expect("move");
        let shown = ws.space(target).and_then(|s| s.active_tab()).map(inkterm_workspace::Tab::id);
        prop_assert_eq!(shown, Some(t(91)), "the target keeps its shown tab");
        check_invariants(&ws);
    }

    /// T-SB-MODEL property: closing the shown space shows the one below, else the one above.
    #[test]
    fn t_sb_model_close_shows_the_one_below_else_above(count in 1usize..9, selector in 0usize..9) {
        let mut ws = Workspaces::new();
        let ids: Vec<SpaceId> = (1..=count as u64)
            .map(|n| ws.add_space(None, t(n), p(n)).expect("space"))
            .collect();
        let at = selector % count;
        ws.select_space(ids[at]).expect("select");
        ws.close_space(ids[at]).expect("close");
        if count == 1 {
            prop_assert!(ws.is_empty());
        } else {
            let expected = if at + 1 < count { ids[at + 1] } else { ids[at - 1] };
            prop_assert_eq!(ws.active_space().map(Space::id), Some(expected));
            check_invariants(&ws);
        }
    }
}

/// T-SB-MODEL
#[test]
fn a_tab_moves_into_a_new_space_after_the_shown_one_and_a_lone_tab_stays() {
    let (mut ws, first) = first_space();
    ws.add_tab(first, t(2), p(2)).expect("tab");
    let second = ws.add_space(None, t(3), p(3)).expect("second");
    ws.select_space(first).expect("show first");
    // The moved tab leaves a space that stays; the new space follows the shown one and is shown.
    let made = ws
        .move_tab_to_new_space(t(1), Some("/work/api".to_owned()))
        .expect("move")
        .expect("a new space");
    assert_eq!(ws.len(), 3);
    assert_eq!(ws.spaces()[1].id(), made);
    assert_eq!(
        ws.active_space().map(inkterm_workspace::Space::id),
        Some(made)
    );
    assert_eq!(ws.space_of_tab(t(1)), Some(made));
    assert_eq!(ws.space(first).map(|s| s.tabs().len()), Some(1));
    assert_eq!(ws.space(second).map(|s| s.tabs().len()), Some(1));
    assert_eq!(ws.flat_tabs(), vec![t(2), t(1), t(3)]);
    assert_eq!(ws.pane_count(), 3, "no pane is added");
    // A lone tab, an unknown tab.
    assert_eq!(ws.move_tab_to_new_space(t(3), None), Ok(None));
    assert!(ws.move_tab_to_new_space(t(99), None).is_err());
    assert_eq!(ws.len(), 3);
}

/// T-SB-MODEL
#[test]
fn a_pane_moved_into_a_hidden_space_keeps_the_tab_that_space_showed() {
    let (mut ws, first) = first_space();
    ws.add_pane(t(1), p(2)).expect("split");
    let second = ws.add_space(None, t(2), p(3)).expect("second");
    ws.add_tab(second, t(3), p(4)).expect("tab");
    ws.select_tab(t(2)).expect("second shows its first tab");
    ws.select_space(first).expect("show first");
    ws.move_pane(
        p(2),
        PaneTarget::NewTab {
            space: second,
            tab: t(5),
        },
    )
    .expect("move");
    assert_eq!(
        ws.space(second)
            .and_then(|s| s.active_tab())
            .map(inkterm_workspace::Tab::id),
        Some(t(2))
    );
    // In the shown space the new tab is shown.
    ws.move_pane(
        p(3),
        PaneTarget::NewTab {
            space: first,
            tab: t(6),
        },
    )
    .expect("move");
    assert_eq!(ws.shown_tab(), Some(t(6)));
}
