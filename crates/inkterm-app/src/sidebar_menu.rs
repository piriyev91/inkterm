//! The sidebar's context menus (FR-SB-8, D284): the items of a workspace, tab and pane row and of
//! the empty space as plain data, their enabled state from the window's facts, the `muda` id of
//! each item and the `muda` realisation. Everything but [`build`] is pure and tested headless;
//! the `muda` objects must be created on the main thread.
//!
//! A menu item's id is `sidebar:<row>:<verb>[:<arg>]` (`<row>` is `s<id>` for a workspace,
//! `t<id>` for a tab, `p<id>` for a pane, `e` for the empty space), so the pick that arrives
//! later through the event loop names the row it was opened on ([`Cmd`], [`decode`]). The
//! window re-checks the row when it runs the command: the row may have gone while the menu was
//! open.

use inkterm_config::keys::Action;
use inkterm_workspace::{PaneRef, RowTarget, SpaceId, TabRef, Workspaces};
use muda::{Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};

use crate::menu::{Shortcuts, item_accelerator};

const PREFIX: &str = "sidebar:";

/// What a menu item does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verb {
    /// A new tab (of the workspace; of the window's shown workspace for a tab row).
    NewTab,
    /// Splits the tab's focused pane, or the pane, to the right.
    SplitRight,
    /// Splits the tab's focused pane, or the pane, downward.
    SplitDown,
    /// Zooms the pane (toggle).
    Zoom,
    /// Opens the inline rename of the row (P8).
    Rename,
    /// Moves the workspace one place up.
    MoveUp,
    /// Moves the workspace one place down.
    MoveDown,
    /// Moves the workspace's tabs into a new window.
    MoveToNewWindow,
    /// Moves the tab or the pane into the workspace.
    MoveToWorkspace(SpaceId),
    /// Moves the tab into a new workspace.
    MoveToNewWorkspace,
    /// Moves the pane into a new tab.
    MoveToNewTab,
    /// Closes the row (with the close confirmation).
    Close,
    /// A new workspace.
    NewWorkspace,
    /// Hides the sidebar.
    HideSidebar,
}

/// A chosen item: the verb and the row it was opened on (`None`: the empty space).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cmd {
    pub(crate) target: Option<RowTarget>,
    pub(crate) verb: Verb,
}

/// The window's facts that decide the enabled state of the items of a row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Facts {
    /// The workspaces in list order, with their names (for "Move to Workspace").
    pub(crate) spaces: Vec<(SpaceId, String)>,
    /// The workspace the row is in.
    pub(crate) space: Option<SpaceId>,
    /// A new tab or workspace fits (`Sidebar::can_add_tab`): a refused one spawns no PTY.
    pub(crate) can_add_tab: bool,
    /// A split of the row's tab fits (`Sidebar::can_add_pane`).
    pub(crate) can_add_pane: bool,
    /// The panes of the row's tab (a pane row's Zoom and Move to New Tab need two).
    pub(crate) tab_panes: usize,
    /// The tabs of the row's workspace (a tab that is its workspace's only one cannot move to a
    /// new workspace).
    pub(crate) space_tabs: usize,
}

/// The facts of window state `ws` for the menu of `target` (`None`: the empty space).
#[must_use]
pub(crate) fn facts_for(ws: &Workspaces, target: Option<RowTarget>) -> Facts {
    let (space, tab) = match target {
        None => (None, None),
        Some(RowTarget::Space(space)) => (Some(space), None),
        Some(RowTarget::Tab(tab)) => (ws.space_of_tab(tab), Some(tab)),
        Some(RowTarget::Pane(pane)) => {
            let tab = ws.tab_of_pane(pane);
            (tab.and_then(|t| ws.space_of_tab(t)), tab)
        }
    };
    Facts {
        spaces: ws
            .spaces()
            .iter()
            .map(|s| (s.id(), s.display_name()))
            .collect(),
        space,
        can_add_tab: ws.can_add_tab().is_ok(),
        can_add_pane: tab.is_some_and(|t| ws.can_add_pane(t).is_ok()),
        tab_panes: tab.and_then(|t| ws.tab(t)).map_or(0, |t| t.panes().len()),
        space_tabs: space
            .and_then(|s| ws.space(s))
            .map_or(0, |s| s.tabs().len()),
    }
}

/// One entry of a sidebar menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Entry {
    /// A command.
    Item {
        cmd: Cmd,
        title: String,
        enabled: bool,
        /// The action whose shortcut the item shows.
        shortcut: Option<Action>,
    },
    /// A submenu.
    Submenu {
        title: &'static str,
        enabled: bool,
        items: Vec<Entry>,
    },
    /// A separator.
    Separator,
}

fn item(target: Option<RowTarget>, verb: Verb, title: &str, enabled: bool) -> Entry {
    Entry::Item {
        cmd: Cmd { target, verb },
        title: title.to_owned(),
        enabled,
        shortcut: None,
    }
}

fn with_shortcut(entry: Entry, action: Action) -> Entry {
    match entry {
        Entry::Item {
            cmd,
            title,
            enabled,
            ..
        } => Entry::Item {
            cmd,
            title,
            enabled,
            shortcut: Some(action),
        },
        other => other,
    }
}

/// The "Move to Workspace" entries: one per other workspace, then (tabs only) a separator and
/// "New Workspace".
fn workspace_items(target: RowTarget, facts: &Facts, with_new: bool) -> Vec<Entry> {
    let mut items: Vec<Entry> = facts
        .spaces
        .iter()
        .filter(|(id, _)| Some(*id) != facts.space)
        .map(|(id, name)| item(Some(target), Verb::MoveToWorkspace(*id), name, true))
        .collect();
    if with_new {
        if !items.is_empty() {
            items.push(Entry::Separator);
        }
        items.push(item(
            Some(target),
            Verb::MoveToNewWorkspace,
            "New Workspace",
            // The move adds no pane, so the window limit does not matter; a space's only tab
            // would only move to a space of its own.
            facts.space_tabs > 1,
        ));
    }
    items
}

/// The menu of a row (`Some`) or of the empty space (`None`), in the order of FR-SB-8.
#[must_use]
pub(crate) fn entries(target: Option<RowTarget>, facts: &Facts) -> Vec<Entry> {
    let Some(row) = target else {
        return vec![
            item(None, Verb::NewWorkspace, "New Workspace", facts.can_add_tab),
            item(None, Verb::HideSidebar, "Hide Sidebar", true),
        ];
    };
    let t = Some(row);
    match row {
        RowTarget::Space(space) => {
            let index = facts.spaces.iter().position(|(id, _)| *id == space);
            let count = facts.spaces.len();
            vec![
                with_shortcut(
                    item(t, Verb::NewTab, "New Tab", facts.can_add_tab),
                    Action::NewTab,
                ),
                item(t, Verb::Rename, "Rename\u{2026}", true),
                Entry::Separator,
                item(t, Verb::MoveUp, "Move Up", index.is_some_and(|i| i > 0)),
                item(
                    t,
                    Verb::MoveDown,
                    "Move Down",
                    index.is_some_and(|i| i + 1 < count),
                ),
                // Moving every tab of the only workspace would empty the window.
                item(t, Verb::MoveToNewWindow, "Move to New Window", count > 1),
                Entry::Separator,
                item(t, Verb::Close, "Close Workspace", true),
            ]
        }
        RowTarget::Tab(_) => vec![
            with_shortcut(
                item(t, Verb::NewTab, "New Tab", facts.can_add_tab),
                Action::NewTab,
            ),
            with_shortcut(
                item(t, Verb::SplitRight, "Split Right", facts.can_add_pane),
                Action::SplitRight,
            ),
            with_shortcut(
                item(t, Verb::SplitDown, "Split Down", facts.can_add_pane),
                Action::SplitDown,
            ),
            Entry::Separator,
            item(t, Verb::Rename, "Rename\u{2026}", true),
            Entry::Submenu {
                title: "Move to Workspace",
                enabled: true,
                items: workspace_items(row, facts, true),
            },
            Entry::Separator,
            item(t, Verb::Close, "Close Tab", true),
        ],
        RowTarget::Pane(_) => {
            let others = workspace_items(row, facts, false);
            vec![
                with_shortcut(
                    item(t, Verb::SplitRight, "Split Right", facts.can_add_pane),
                    Action::SplitRight,
                ),
                with_shortcut(
                    item(t, Verb::SplitDown, "Split Down", facts.can_add_pane),
                    Action::SplitDown,
                ),
                with_shortcut(
                    item(t, Verb::Zoom, "Zoom", facts.tab_panes > 1),
                    Action::ZoomPane,
                ),
                Entry::Separator,
                item(t, Verb::Rename, "Rename\u{2026}", true),
                // The only pane of its tab is already alone in a tab.
                item(
                    t,
                    Verb::MoveToNewTab,
                    "Move to New Tab",
                    facts.tab_panes > 1,
                ),
                Entry::Submenu {
                    title: "Move to Workspace",
                    enabled: !others.is_empty(),
                    items: others,
                },
                Entry::Separator,
                with_shortcut(item(t, Verb::Close, "Close Pane", true), Action::ClosePane),
            ]
        }
    }
}

fn verb_name(verb: Verb) -> String {
    match verb {
        Verb::NewTab => "new_tab".into(),
        Verb::SplitRight => "split_right".into(),
        Verb::SplitDown => "split_down".into(),
        Verb::Zoom => "zoom".into(),
        Verb::Rename => "rename".into(),
        Verb::MoveUp => "move_up".into(),
        Verb::MoveDown => "move_down".into(),
        Verb::MoveToNewWindow => "move_to_new_window".into(),
        Verb::MoveToWorkspace(space) => format!("move_to_workspace:{}", space.get()),
        Verb::MoveToNewWorkspace => "move_to_new_workspace".into(),
        Verb::MoveToNewTab => "move_to_new_tab".into(),
        Verb::Close => "close".into(),
        Verb::NewWorkspace => "new_workspace".into(),
        Verb::HideSidebar => "hide_sidebar".into(),
    }
}

fn parse_verb(name: &str) -> Option<Verb> {
    if let Some(n) = name.strip_prefix("move_to_workspace:") {
        return n
            .parse()
            .ok()
            .map(|n| Verb::MoveToWorkspace(SpaceId::new(n)));
    }
    Some(match name {
        "new_tab" => Verb::NewTab,
        "split_right" => Verb::SplitRight,
        "split_down" => Verb::SplitDown,
        "zoom" => Verb::Zoom,
        "rename" => Verb::Rename,
        "move_up" => Verb::MoveUp,
        "move_down" => Verb::MoveDown,
        "move_to_new_window" => Verb::MoveToNewWindow,
        "move_to_new_workspace" => Verb::MoveToNewWorkspace,
        "move_to_new_tab" => Verb::MoveToNewTab,
        "close" => Verb::Close,
        "new_workspace" => Verb::NewWorkspace,
        "hide_sidebar" => Verb::HideSidebar,
        _ => return None,
    })
}

/// The `muda` id of a command.
#[must_use]
pub(crate) fn menu_id(cmd: &Cmd) -> String {
    let row = match cmd.target {
        None => "e".to_owned(),
        Some(RowTarget::Space(s)) => format!("s{}", s.get()),
        Some(RowTarget::Tab(t)) => format!("t{}", t.get()),
        Some(RowTarget::Pane(p)) => format!("p{}", p.get()),
    };
    format!("{PREFIX}{row}:{}", verb_name(cmd.verb))
}

/// The command of a `muda` id; `None` when it is not a sidebar id.
#[must_use]
pub(crate) fn decode(id: &str) -> Option<Cmd> {
    let rest = id.strip_prefix(PREFIX)?;
    let (row, verb) = rest.split_once(':')?;
    let verb = parse_verb(verb)?;
    let (kind, number) = row.split_at(row.len().min(1));
    let target = match kind {
        "e" if number.is_empty() => None,
        "s" => Some(RowTarget::Space(SpaceId::new(number.parse().ok()?))),
        "t" => Some(RowTarget::Tab(TabRef::new(number.parse().ok()?))),
        "p" => Some(RowTarget::Pane(PaneRef::new(number.parse().ok()?))),
        _ => return None,
    };
    Some(Cmd { target, verb })
}

fn append_all(
    append: &dyn Fn(&dyn muda::IsMenuItem) -> muda::Result<()>,
    items: &[Entry],
    shortcuts: &Shortcuts,
) {
    for entry in items {
        let result = match entry {
            Entry::Item {
                cmd,
                title,
                enabled,
                shortcut,
            } => append(&MenuItem::with_id(
                MenuId::new(menu_id(cmd)),
                title,
                *enabled,
                shortcut.and_then(|a| item_accelerator(shortcuts, a)),
            )),
            Entry::Submenu {
                title,
                enabled,
                items,
            } => {
                let sub = Submenu::new(*title, *enabled);
                append_all(&|i| sub.append(i), items, shortcuts);
                append(&sub)
            }
            Entry::Separator => append(&PredefinedMenuItem::separator()),
        };
        if let Err(e) = result {
            tracing::warn!("sidebar menu: {e}");
        }
    }
}

/// Builds the `muda` menu of `items` (main thread only).
#[must_use]
pub(crate) fn build(shortcuts: &Shortcuts, items: &[Entry]) -> Menu {
    let menu = Menu::new();
    append_all(&|i| menu.append(i), items, shortcuts);
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(n: u64) -> SpaceId {
        SpaceId::new(n)
    }

    fn facts(spaces: u64) -> Facts {
        Facts {
            spaces: (1..=spaces).map(|n| (space(n), format!("w{n}"))).collect(),
            space: Some(space(1)),
            can_add_tab: true,
            can_add_pane: true,
            tab_panes: 2,
            space_tabs: 2,
        }
    }

    /// The titles of the top level, separators as `-`.
    fn titles(items: &[Entry]) -> Vec<String> {
        items
            .iter()
            .map(|i| match i {
                Entry::Item { title, .. } => title.clone(),
                Entry::Submenu { title, .. } => format!("{title} >"),
                Entry::Separator => "-".to_owned(),
            })
            .collect()
    }

    fn enabled(items: &[Entry], wanted: &str) -> bool {
        items
            .iter()
            .find_map(|i| match i {
                Entry::Item { title, enabled, .. } if title == wanted => Some(*enabled),
                Entry::Submenu { title, enabled, .. } if *title == wanted => Some(*enabled),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no item {wanted}"))
    }

    fn row(kind: char) -> Option<RowTarget> {
        match kind {
            's' => Some(RowTarget::Space(space(1))),
            't' => Some(RowTarget::Tab(TabRef::new(2))),
            'p' => Some(RowTarget::Pane(PaneRef::new(3))),
            _ => None,
        }
    }

    #[test]
    fn a_workspace_row_lists_the_items_of_fr_sb_8_in_order() {
        let list = titles(&entries(row('s'), &facts(2)));
        assert_eq!(
            list,
            [
                "New Tab",
                "Rename\u{2026}",
                "-",
                "Move Up",
                "Move Down",
                "Move to New Window",
                "-",
                "Close Workspace"
            ]
        );
    }

    #[test]
    fn a_tab_row_lists_the_items_of_fr_sb_8_in_order() {
        let list = titles(&entries(row('t'), &facts(2)));
        assert_eq!(
            list,
            [
                "New Tab",
                "Split Right",
                "Split Down",
                "-",
                "Rename\u{2026}",
                "Move to Workspace >",
                "-",
                "Close Tab"
            ]
        );
    }

    #[test]
    fn a_pane_row_lists_the_items_of_fr_sb_8_in_order() {
        let list = titles(&entries(row('p'), &facts(2)));
        assert_eq!(
            list,
            [
                "Split Right",
                "Split Down",
                "Zoom",
                "-",
                "Rename\u{2026}",
                "Move to New Tab",
                "Move to Workspace >",
                "-",
                "Close Pane"
            ]
        );
    }

    #[test]
    fn the_empty_space_offers_new_workspace_and_hide_sidebar() {
        let items = entries(None, &facts(1));
        assert_eq!(titles(&items), ["New Workspace", "Hide Sidebar"]);
        assert!(enabled(&items, "Hide Sidebar"));
    }

    #[test]
    fn rename_exists_and_is_enabled_on_every_row_kind() {
        for kind in ['s', 't', 'p'] {
            // Even with everything else refused.
            let none = Facts::default();
            assert!(
                enabled(&entries(row(kind), &none), "Rename\u{2026}"),
                "{kind}"
            );
        }
    }

    #[test]
    fn a_single_workspace_cannot_move_and_keeps_its_window() {
        let items = entries(row('s'), &facts(1));
        assert!(!enabled(&items, "Move Up"));
        assert!(!enabled(&items, "Move Down"));
        assert!(!enabled(&items, "Move to New Window"));
        assert!(enabled(&items, "Close Workspace"));
    }

    #[test]
    fn the_first_and_the_last_workspace_miss_one_direction() {
        let first = entries(row('s'), &facts(3));
        assert!(!enabled(&first, "Move Up"));
        assert!(enabled(&first, "Move Down"));
        assert!(enabled(&first, "Move to New Window"));
        let mut last_facts = facts(3);
        last_facts.space = Some(space(3));
        let last = entries(Some(RowTarget::Space(space(3))), &last_facts);
        assert!(enabled(&last, "Move Up"));
        assert!(!enabled(&last, "Move Down"));
    }

    #[test]
    fn a_full_window_disables_every_item_that_would_start_a_shell() {
        let full = Facts {
            can_add_tab: false,
            can_add_pane: false,
            ..facts(2)
        };
        assert!(!enabled(&entries(row('s'), &full), "New Tab"));
        let tab = entries(row('t'), &full);
        assert!(!enabled(&tab, "New Tab"));
        assert!(!enabled(&tab, "Split Right"));
        assert!(!enabled(&tab, "Split Down"));
        // Closing and renaming need no room.
        assert!(enabled(&tab, "Close Tab"));
        let pane = entries(row('p'), &full);
        assert!(!enabled(&pane, "Split Right"));
        assert!(!enabled(&pane, "Split Down"));
        assert!(enabled(&pane, "Close Pane"));
        let empty = entries(None, &full);
        assert!(!enabled(&empty, "New Workspace"));
    }

    #[test]
    fn a_full_tab_refuses_a_split_but_not_a_new_tab() {
        let tab_full = Facts {
            can_add_pane: false,
            ..facts(1)
        };
        let items = entries(row('t'), &tab_full);
        assert!(enabled(&items, "New Tab"));
        assert!(!enabled(&items, "Split Right"));
    }

    #[test]
    fn a_pane_alone_in_its_tab_cannot_zoom_or_leave_it() {
        let alone = Facts {
            tab_panes: 1,
            ..facts(2)
        };
        let items = entries(row('p'), &alone);
        assert!(!enabled(&items, "Zoom"));
        assert!(!enabled(&items, "Move to New Tab"));
        let pair = entries(row('p'), &facts(2));
        assert!(enabled(&pair, "Zoom"));
        assert!(enabled(&pair, "Move to New Tab"));
    }

    fn submenu(items: &[Entry]) -> &[Entry] {
        items
            .iter()
            .find_map(|i| match i {
                Entry::Submenu { items, .. } => Some(items.as_slice()),
                _ => None,
            })
            .expect("a submenu")
    }

    #[test]
    fn move_to_workspace_lists_the_other_workspaces() {
        let tab = entries(row('t'), &facts(3));
        assert_eq!(titles(submenu(&tab)), ["w2", "w3", "-", "New Workspace"]);
        let pane = entries(row('p'), &facts(3));
        assert_eq!(titles(submenu(&pane)), ["w2", "w3"]);
    }

    #[test]
    fn with_one_workspace_a_tab_can_only_go_to_a_new_one_and_a_pane_nowhere() {
        let tab = entries(row('t'), &facts(1));
        assert_eq!(titles(submenu(&tab)), ["New Workspace"]);
        assert!(enabled(&tab, "Move to Workspace"));
        let pane = entries(row('p'), &facts(1));
        assert!(!enabled(&pane, "Move to Workspace"));
    }

    #[test]
    fn moving_a_tab_to_a_new_workspace_needs_a_second_tab_not_room_in_the_window() {
        // A full window does not matter: the move adds no pane.
        let full = Facts {
            can_add_tab: false,
            ..facts(2)
        };
        let tab = entries(row('t'), &full);
        assert!(enabled(submenu(&tab), "New Workspace"));
        assert!(enabled(submenu(&tab), "w2"));
        // The only tab of its workspace has nothing to leave behind.
        let lone = Facts {
            space_tabs: 1,
            ..facts(2)
        };
        let tab = entries(row('t'), &lone);
        assert!(!enabled(submenu(&tab), "New Workspace"));
        assert!(enabled(submenu(&tab), "w2"));
    }

    #[test]
    fn shortcuts_are_shown_only_for_the_actions_that_exist() {
        let shown = |items: &[Entry], wanted: &str| {
            items.iter().find_map(|i| match i {
                Entry::Item {
                    title, shortcut, ..
                } if title == wanted => Some(*shortcut),
                _ => None,
            })
        };
        let pane = entries(row('p'), &facts(2));
        assert_eq!(shown(&pane, "Split Right"), Some(Some(Action::SplitRight)));
        assert_eq!(shown(&pane, "Zoom"), Some(Some(Action::ZoomPane)));
        assert_eq!(shown(&pane, "Close Pane"), Some(Some(Action::ClosePane)));
        assert_eq!(shown(&pane, "Rename\u{2026}"), Some(None));
    }

    fn window(spaces: u64) -> Workspaces {
        // Space n holds tab 10n with panes 100n and 100n + 1.
        let mut ws = Workspaces::new();
        for n in 1..=spaces {
            ws.add_space(None, TabRef::new(10 * n), PaneRef::new(100 * n))
                .expect("space");
            ws.add_pane(TabRef::new(10 * n), PaneRef::new(100 * n + 1))
                .expect("pane");
        }
        ws
    }

    #[test]
    fn the_facts_follow_the_row_and_the_window() {
        let ws = window(2);
        let tab = facts_for(&ws, Some(RowTarget::Tab(TabRef::new(20))));
        assert_eq!(tab.spaces.len(), 2);
        assert_eq!(
            tab.space,
            ws.spaces().get(1).map(inkterm_workspace::Space::id)
        );
        assert_eq!(tab.tab_panes, 2);
        assert!(tab.can_add_tab && tab.can_add_pane);
        let pane = facts_for(&ws, Some(RowTarget::Pane(PaneRef::new(101))));
        assert_eq!(
            pane.space,
            ws.spaces().first().map(inkterm_workspace::Space::id)
        );
        assert_eq!(pane.tab_panes, 2);
        let empty = facts_for(&ws, None);
        assert_eq!(
            (empty.space, empty.tab_panes, empty.can_add_pane),
            (None, 0, false)
        );
    }

    #[test]
    fn a_window_with_one_workspace_and_one_pane_offers_no_move() {
        let mut ws = Workspaces::new();
        let id = ws
            .add_space(None, TabRef::new(1), PaneRef::new(1))
            .expect("space");
        let space = facts_for(&ws, Some(RowTarget::Space(id)));
        let items = entries(Some(RowTarget::Space(id)), &space);
        assert!(!enabled(&items, "Move Up") && !enabled(&items, "Move Down"));
        assert!(!enabled(&items, "Move to New Window"));
        let pane = facts_for(&ws, Some(RowTarget::Pane(PaneRef::new(1))));
        let items = entries(Some(RowTarget::Pane(PaneRef::new(1))), &pane);
        assert!(!enabled(&items, "Zoom") && !enabled(&items, "Move to New Tab"));
        assert!(!enabled(&items, "Move to Workspace"));
        // The last pane of the last tab still closes (the window closes with it).
        assert!(enabled(&items, "Close Pane"));
    }

    #[test]
    fn the_window_limit_comes_from_the_crate() {
        // Four tabs of sixteen panes: the window holds 64.
        let mut ws = Workspaces::new();
        let space = ws
            .add_space(None, TabRef::new(1), PaneRef::new(1))
            .expect("space");
        let mut pane = 2;
        for tab in 1..=4_u64 {
            if tab > 1 {
                ws.add_tab(space, TabRef::new(tab), PaneRef::new(pane))
                    .expect("tab");
                pane += 1;
            }
            for _ in 1..16 {
                ws.add_pane(TabRef::new(tab), PaneRef::new(pane))
                    .expect("pane");
                pane += 1;
            }
        }
        assert_eq!(ws.pane_count(), 64);
        let target = Some(RowTarget::Tab(TabRef::new(1)));
        let facts = facts_for(&ws, target);
        assert!(!facts.can_add_tab && !facts.can_add_pane);
        let items = entries(target, &facts);
        assert!(!enabled(&items, "New Tab") && !enabled(&items, "Split Right"));
        assert!(enabled(&items, "Close Tab"));
    }

    /// Every item of a list, recursively.
    fn all(items: &[Entry], out: &mut Vec<Cmd>) {
        for i in items {
            match i {
                Entry::Item { cmd, .. } => out.push(*cmd),
                Entry::Submenu { items, .. } => all(items, out),
                Entry::Separator => {}
            }
        }
    }

    #[test]
    fn every_id_round_trips_and_names_its_row() {
        let mut cmds = Vec::new();
        for kind in ['s', 't', 'p', 'e'] {
            all(&entries(row(kind), &facts(3)), &mut cmds);
        }
        assert!(cmds.len() > 20);
        for cmd in cmds {
            let id = menu_id(&cmd);
            assert_eq!(decode(&id), Some(cmd), "{id}");
        }
    }

    #[test]
    fn foreign_and_malformed_ids_do_not_decode() {
        for id in [
            "new_tab",
            "context:open_link",
            "sidebar:",
            "sidebar:x1:close",
            "sidebar:s:close",
            "sidebar:sx:close",
            "sidebar:s1:nope",
            "sidebar:s1:move_to_workspace:",
            "sidebar:e1:new_workspace",
        ] {
            assert_eq!(decode(id), None, "{id}");
        }
    }
}
