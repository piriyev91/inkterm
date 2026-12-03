//! T-SB-SESSION: round trips, old and new file compatibility, repair, load-time limits,
//! repeated ids and the sidebar override.
#![allow(clippy::expect_used, clippy::float_cmp)] // fixtures: a failed expect fails the test; exact values

use inkterm_workspace::session::{
    SidebarState, SpaceState, SpacesSession, capture, repair, restore,
};
use inkterm_workspace::space::{MAX_PANES_PER_TAB, MAX_PANES_PER_WINDOW};
use inkterm_workspace::{Dir, PaneRef, Sidebar, TabRef, Workspaces};
use serde::{Deserialize, Serialize};

fn t(n: u64) -> TabRef {
    TabRef::new(n)
}

fn p(n: u64) -> PaneRef {
    PaneRef::new(n)
}

/// Three spaces: [t1, t2], [t3], [t4, t5], with t4 shown in the last space and space 1 shown.
fn sample() -> Workspaces {
    let mut ws = Workspaces::new();
    ws.add_space(Some("/a/api".to_owned()), t(1), p(1))
        .expect("s1");
    ws.add_tab(ws.spaces()[0].id(), t(2), p(2)).expect("t2");
    let s2 = ws.add_space(None, t(3), p(3)).expect("s2");
    ws.add_space(None, t(4), p(4)).expect("s3");
    ws.add_tab(ws.spaces()[2].id(), t(5), p(5)).expect("t5");
    ws.select_tab(t(4)).expect("shown");
    ws.rename_space(s2, "Deploy").expect("rename");
    ws.select_space(ws.spaces()[0].id()).expect("select");
    ws.cycle_tab(Dir::Next);
    ws
}

fn tabs_of(ws: &Workspaces) -> Vec<(TabRef, Vec<PaneRef>)> {
    ws.flat_tabs()
        .into_iter()
        .map(|tab| {
            (
                tab,
                ws.tab(tab).map(|x| x.panes().to_vec()).unwrap_or_default(),
            )
        })
        .collect()
}

/// The window record as the app writes it: the new fields are flattened into it.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
struct WindowRecord {
    #[serde(default)]
    active_tab: usize,
    tabs: Vec<serde_json::Value>,
    #[serde(flatten)]
    spaces: SpacesSession,
}

/// The window record of an older build: it knows nothing about spaces.
#[derive(Debug, Deserialize)]
struct OldWindowRecord {
    #[serde(default)]
    active_tab: usize,
    tabs: Vec<serde_json::Value>,
}

/// T-SB-SESSION: a round trip keeps names, the shown tab, the sidebar and the captured fields.
#[test]
fn t_sb_session_round_trip_keeps_spaces_names_and_the_shown_tab() {
    let ws = sample();
    let captured = capture(
        &ws,
        Some(SidebarState {
            shown: Some(true),
            width_pt: Some(240.0),
        }),
    );
    let record = WindowRecord {
        active_tab: captured.active_tab,
        tabs: (1..=5).map(|n| serde_json::json!({ "n": n })).collect(),
        spaces: captured.session.clone(),
    };
    let json = serde_json::to_string(&record).expect("encode");
    let back: WindowRecord = serde_json::from_str(&json).expect("decode");
    assert_eq!(back, record);
    let restored = restore(&tabs_of(&ws), &back.spaces, back.active_tab);
    assert!(restored.warnings.is_empty(), "{:?}", restored.warnings);
    assert!(restored.dropped_panes.is_empty());
    assert_eq!(restored.workspaces.flat_tabs(), ws.flat_tabs());
    assert_eq!(restored.workspaces.active_index(), ws.active_index());
    assert_eq!(restored.workspaces.shown_tab(), ws.shown_tab());
    assert_eq!(
        restored.workspaces.spaces()[1].custom_name(),
        Some("Deploy")
    );
    assert_eq!(
        restored.sidebar,
        Some(SidebarState {
            shown: Some(true),
            width_pt: Some(240.0)
        })
    );
    assert_eq!(
        capture(&restored.workspaces, restored.sidebar).session,
        captured.session
    );
}

/// T-SB-SESSION: an old file (no spaces) loads as one space and keeps its saved shown tab.
#[test]
fn t_sb_session_old_file_loads_as_one_space_on_the_saved_tab() {
    let old = r#"{"active_tab":2,"tabs":[{"n":1},{"n":2},{"n":3}]}"#;
    let record: WindowRecord = serde_json::from_str(old).expect("old file parses");
    assert!(record.spaces.spaces.is_empty());
    let tabs: Vec<(TabRef, Vec<PaneRef>)> = (1..=3).map(|n| (t(n), vec![p(n)])).collect();
    let restored = restore(&tabs, &record.spaces, record.active_tab);
    assert_eq!(restored.workspaces.len(), 1);
    assert_eq!(restored.workspaces.flat_tabs(), vec![t(1), t(2), t(3)]);
    assert_eq!(restored.active_tab, 2);
    assert_eq!(
        restored.workspaces.shown_tab(),
        Some(t(3)),
        "the saved tab is the shown one"
    );
    assert!(restored.warnings.is_empty(), "an old file is not a repair");
    assert!(
        restored.workspaces.spaces()[0].expanded(),
        "a legacy space is expanded"
    );
}

/// T-SB-SESSION: a space written without `expanded` reads as expanded.
#[test]
fn t_sb_session_missing_expanded_reads_as_true() {
    let json = r#"{"spaces":[{"tabs":[0]}],"active_space":0}"#;
    let session: SpacesSession = serde_json::from_str(json).expect("parse");
    assert!(session.spaces[0].expanded);
}

/// T-SB-SESSION: a new file read by an old build's window record gives one window with every
/// tab and the shown tab's index.
#[test]
fn t_sb_session_new_file_reads_in_an_old_build_on_the_shown_tab() {
    let ws = sample();
    let captured = capture(&ws, None);
    let record = WindowRecord {
        active_tab: captured.active_tab,
        tabs: (1..=5).map(|n| serde_json::json!({ "n": n })).collect(),
        spaces: captured.session,
    };
    let json = serde_json::to_string(&record).expect("encode");
    let old: OldWindowRecord =
        serde_json::from_str(&json).expect("the old reader ignores new fields");
    assert_eq!(old.tabs.len(), 5, "every tab stays in the flat list");
    let shown = ws
        .flat_tabs()
        .iter()
        .position(|tab| Some(*tab) == ws.shown_tab());
    assert_eq!(
        Some(old.active_tab),
        shown,
        "the old build opens on the shown tab"
    );
}

/// T-SB-SESSION: the width is saved only when overridden, and a missing one reads as None.
#[test]
fn t_sb_session_width_is_saved_only_when_overridden() {
    let mut sb = Sidebar::new();
    sb.apply(inkterm_workspace::Command::AddSpace {
        cwd: None,
        tab: t(1),
        pane: p(1),
    })
    .expect("space");
    let captured = sb.capture();
    let json = serde_json::to_string(&captured.session).expect("encode");
    assert!(!json.contains("width_pt"), "no override, no width: {json}");
    assert!(captured.session.sidebar.is_none());
    sb.apply(inkterm_workspace::Command::SetWidth(Some(300.0)))
        .expect("width");
    let json = serde_json::to_string(&sb.capture().session).expect("encode");
    assert!(json.contains("\"width_pt\":300.0"), "{json}");
    let back: SpacesSession = serde_json::from_str(&json).expect("decode");
    assert_eq!(back.sidebar.and_then(|s| s.width_pt), Some(300.0));
    let missing: SpacesSession =
        serde_json::from_str(r#"{"sidebar":{"shown":true}}"#).expect("decode");
    assert_eq!(missing.sidebar.and_then(|s| s.width_pt), None);
}

/// T-SB-SESSION: a restored session installs in a Sidebar and captures back to the same state.
#[test]
fn t_sb_session_from_restored_round_trips_through_the_sidebar() {
    let ws = sample();
    let sidebar = SidebarState {
        shown: Some(false),
        width_pt: Some(260.0),
    };
    let captured = capture(&ws, Some(sidebar));
    let restored = restore(&tabs_of(&ws), &captured.session, captured.active_tab);
    let installed = Sidebar::from_restored(&restored);
    assert_eq!(installed.workspaces(), &restored.workspaces);
    assert_eq!(installed.shown_override(), Some(false));
    assert_eq!(installed.width_override(), Some(260.0));
    let again = installed.capture();
    assert_eq!(again.session, captured.session);
    assert_eq!(again.active_tab, captured.active_tab);
}

/// T-SB-SESSION: repair fixes bad index lists and warns once per problem.
#[test]
fn t_sb_session_repair_fixes_bad_index_lists() {
    let spaces = vec![
        SpaceState {
            name: Some("  Keep\u{7} ".to_owned()),
            tabs: vec![0, 0, 9],
            active_tab: 7,
            expanded: true,
        },
        SpaceState {
            name: None,
            tabs: vec![],
            active_tab: 0,
            expanded: false,
        },
        SpaceState {
            name: None,
            tabs: vec![1, 2],
            active_tab: 2,
            expanded: false,
        },
    ];
    let repaired = repair(&spaces, 1, 0, 4, None);
    assert_eq!(repaired.spaces.len(), 2, "the empty space is dropped");
    assert_eq!(repaired.spaces[0].tabs, vec![0]);
    assert_eq!(
        repaired.spaces[0].active_tab, 0,
        "a shown tab that is not listed falls back"
    );
    assert_eq!(repaired.spaces[0].name.as_deref(), Some("Keep"));
    assert_eq!(
        repaired.spaces[1].tabs,
        vec![1, 2, 3],
        "tab 3 was in no space"
    );
    assert_eq!(
        repaired.active_space, 1,
        "the dropped shown space gives the one below it"
    );
    assert!(repaired.warnings.len() >= 4, "{:?}", repaired.warnings);
    let mut all: Vec<usize> = repaired
        .spaces
        .iter()
        .flat_map(|s| s.tabs.clone())
        .collect();
    all.sort_unstable();
    assert_eq!(all, vec![0, 1, 2, 3], "every tab in exactly one space");
}

/// T-SB-SESSION: out-of-range indices surface as warnings through restore too.
#[test]
fn t_sb_session_out_of_range_warnings_surface_through_restore() {
    let session = SpacesSession {
        spaces: vec![SpaceState {
            name: None,
            tabs: vec![0, 42],
            active_tab: 0,
            expanded: true,
        }],
        active_space: 0,
        sidebar: None,
    };
    let tabs = vec![(t(1), vec![p(1)])];
    let restored = restore(&tabs, &session, 0);
    assert!(
        restored.warnings.iter().any(|w| w.contains("out of range")),
        "{:?}",
        restored.warnings
    );
    assert_eq!(restored.workspaces.flat_tabs(), vec![t(1)]);
}

/// T-SB-SESSION: repeated `TabRef` and `PaneRef` values are dropped with a warning, never kept twice.
#[test]
fn t_sb_session_repeated_ids_are_dropped_on_load() {
    let session = SpacesSession {
        spaces: vec![SpaceState {
            name: None,
            tabs: vec![0, 1, 2],
            active_tab: 0,
            expanded: true,
        }],
        active_space: 0,
        sidebar: None,
    };
    let tabs = vec![
        (t(1), vec![p(1), p(2)]),
        (t(1), vec![p(3)]),
        (t(2), vec![p(2), p(4)]),
    ];
    let restored = restore(&tabs, &session, 0);
    assert_eq!(restored.workspaces.flat_tabs(), vec![t(1), t(2)]);
    assert_eq!(
        restored
            .workspaces
            .tab(t(2))
            .map(|tab| tab.panes().to_vec()),
        Some(vec![p(4)])
    );
    assert!(
        restored.dropped_panes.contains(&p(3)),
        "panes of the repeated tab are dropped"
    );
    assert!(
        !restored.dropped_panes.contains(&p(2)),
        "p2 stays live in tab 1, so it is not reported as dropped"
    );
    for pane in &restored.dropped_panes {
        assert!(
            restored.workspaces.tab_of_pane(*pane).is_none(),
            "a reported pane must not be live: {pane:?}"
        );
    }
    assert_eq!(restored.workspaces.pane_count(), 3, "p1, p2 and p4 remain");
    assert!(
        restored.warnings.iter().any(|w| w.contains("listed twice")),
        "{:?}",
        restored.warnings
    );
}

/// T-SB-SESSION: repair never panics on garbage.
#[test]
fn t_sb_session_repair_never_panics_on_garbage() {
    let garbage = vec![SpaceState {
        name: None,
        tabs: vec![usize::MAX, 3],
        active_tab: usize::MAX,
        expanded: true,
    }];
    let repaired = repair(
        &garbage,
        usize::MAX,
        usize::MAX,
        2,
        Some(SidebarState {
            shown: None,
            width_pt: Some(f64::NAN),
        }),
    );
    assert_eq!(repaired.spaces.len(), 1);
    assert_eq!(repaired.spaces[0].tabs, vec![0, 1]);
    assert!(repaired.active_tab < 2);
    assert_eq!(repaired.sidebar.and_then(|s| s.width_pt), Some(220.0));
    let no_tabs = repair(&garbage, 0, 0, 0, None);
    assert!(no_tabs.spaces.is_empty());
}

/// T-SB-SESSION: widths outside the range are clamped on load.
#[test]
fn t_sb_session_widths_are_clamped_on_load() {
    let wide = SidebarState {
        shown: None,
        width_pt: Some(9_000.0),
    }
    .sanitised();
    assert_eq!(wide.width_pt, Some(400.0));
    let narrow = SidebarState {
        shown: None,
        width_pt: Some(10.0),
    }
    .sanitised();
    assert_eq!(narrow.width_pt, Some(160.0));
}

/// T-SB-SESSION: restore of an empty window gives an empty model.
#[test]
fn t_sb_session_empty_window_restores_empty() {
    let restored = restore(&[], &SpacesSession::default(), 0);
    assert!(restored.workspaces.is_empty());
}

/// T-SB-SESSION: the D272 limits are applied on load and the cut panes are reported.
#[test]
fn t_sb_session_pane_limits_are_applied_on_load() {
    // One tab with 20 panes (16 kept), then four tabs of 16: 16 + 48 = 64 kept, the rest cut.
    let mut tabs = vec![(t(1), (1..=20).map(p).collect::<Vec<_>>())];
    for n in 2..=5 {
        let first = 100 * n;
        tabs.push((t(n), (first..first + 16).map(p).collect()));
    }
    tabs.push((t(6), vec![p(9_000)]));
    let session = SpacesSession {
        spaces: vec![SpaceState {
            name: None,
            tabs: (0..6).collect(),
            active_tab: 0,
            expanded: true,
        }],
        active_space: 0,
        sidebar: None,
    };
    let restored = restore(&tabs, &session, 0);
    assert_eq!(
        restored.workspaces.tab(t(1)).map(|tab| tab.panes().len()),
        Some(MAX_PANES_PER_TAB)
    );
    assert_eq!(restored.workspaces.pane_count(), MAX_PANES_PER_WINDOW);
    assert_eq!(restored.dropped_panes.len(), 4 + 16 + 1);
    assert!(restored.dropped_panes.contains(&p(9_000)));
    assert!(
        restored.workspaces.tab(t(6)).is_none(),
        "a tab with no room is dropped"
    );
    assert_eq!(
        restored.warnings.len(),
        1,
        "one diagnostic per restore: {:?}",
        restored.warnings
    );
    assert!(restored.warnings[0].starts_with("session: tab 5"));
    assert!(restored.warnings[0].ends_with("(and 2 more)"));
}

/// T-SB-SESSION: tabs the app skipped on the limits are passed as empty pane lists (D-SB-o).
/// They keep the saved indices aligned, are dropped silently, and the shown tab survives.
#[test]
fn t_sb_session_skipped_placeholders_keep_indices_aligned_and_are_silent() {
    // Flat tabs 0..4; tabs 1 and 3 were skipped by the app, so they are empty placeholders.
    let tabs = vec![
        (t(1), vec![p(1)]),
        (t(2), vec![]),
        (t(3), vec![p(3), p(4)]),
        (t(4), vec![]),
        (t(5), vec![p(5)]),
    ];
    let session = SpacesSession {
        spaces: vec![SpaceState {
            name: None,
            tabs: vec![0, 1, 2, 3, 4],
            active_tab: 4,
            expanded: true,
        }],
        active_space: 0,
        sidebar: None,
    };
    let restored = restore(&tabs, &session, 4);
    assert_eq!(restored.workspaces.flat_tabs(), vec![t(1), t(3), t(5)]);
    assert_eq!(restored.workspaces.shown_tab(), Some(t(5)));
    assert_eq!(
        restored.active_tab, 2,
        "the flat index counts the kept tabs"
    );
    assert!(restored.dropped_panes.is_empty(), "nothing was cut");
    assert!(restored.warnings.is_empty(), "{:?}", restored.warnings);
}

/// T-SB-SESSION: a shown tab that was skipped falls back to the space's first kept tab.
#[test]
fn t_sb_session_skipped_shown_tab_falls_back_silently() {
    let tabs = vec![(t(1), vec![p(1)]), (t(2), vec![]), (t(3), vec![p(3)])];
    let session = SpacesSession {
        spaces: vec![SpaceState {
            name: None,
            tabs: vec![0, 1, 2],
            active_tab: 1,
            expanded: true,
        }],
        active_space: 0,
        sidebar: None,
    };
    let restored = restore(&tabs, &session, 1);
    assert_eq!(restored.workspaces.shown_tab(), Some(t(1)));
    assert_eq!(restored.active_tab, 0);
    assert!(restored.warnings.is_empty(), "{:?}", restored.warnings);
}

/// T-SB-SESSION: a space whose every tab was skipped goes silently, and the shown space moves
/// to the space that takes its position.
#[test]
fn t_sb_session_space_of_skipped_tabs_goes_and_the_shown_space_moves() {
    let tabs = vec![(t(1), vec![]), (t(2), vec![]), (t(3), vec![p(3)])];
    let session = SpacesSession {
        spaces: vec![
            SpaceState {
                name: Some("Skipped".to_owned()),
                tabs: vec![0, 1],
                active_tab: 0,
                expanded: true,
            },
            SpaceState {
                name: None,
                tabs: vec![2],
                active_tab: 2,
                expanded: true,
            },
        ],
        active_space: 0,
        sidebar: None,
    };
    let restored = restore(&tabs, &session, 0);
    assert_eq!(restored.workspaces.len(), 1);
    assert_eq!(restored.workspaces.active_index(), 0);
    assert_eq!(restored.workspaces.shown_tab(), Some(t(3)));
    assert_eq!(restored.active_tab, 0);
    assert!(restored.warnings.is_empty(), "{:?}", restored.warnings);
}

/// T-SB-SESSION: an old v1 file (no spaces) whose tab was skipped keeps its saved tab. The
/// saved flat index 2 names t3, which is index 1 once the skipped t2 is gone.
#[test]
fn t_sb_session_old_v1_file_with_a_skipped_tab_keeps_the_saved_tab() {
    let old = r#"{"active_tab":2,"tabs":[{"n":1},{"n":2},{"n":3}]}"#;
    let record: WindowRecord = serde_json::from_str(old).expect("old file parses");
    let tabs = vec![(t(1), vec![p(1)]), (t(2), vec![]), (t(3), vec![p(3)])];
    let restored = restore(&tabs, &record.spaces, record.active_tab);
    assert_eq!(restored.workspaces.flat_tabs(), vec![t(1), t(3)]);
    assert_eq!(restored.workspaces.shown_tab(), Some(t(3)));
    assert_eq!(restored.active_tab, 1);
    assert!(restored.warnings.is_empty(), "{:?}", restored.warnings);
}

/// T-SB-SESSION: the restore gives one diagnostic line, the first problem and a count.
#[test]
fn t_sb_session_several_problems_give_one_diagnostic() {
    let tabs = vec![(t(1), vec![p(1)]), (t(1), vec![p(2)])];
    let session = SpacesSession {
        spaces: vec![SpaceState {
            name: None,
            tabs: vec![0, 1, 7],
            active_tab: 0,
            expanded: true,
        }],
        active_space: 0,
        sidebar: None,
    };
    let restored = restore(&tabs, &session, 0);
    assert_eq!(restored.workspaces.flat_tabs(), vec![t(1)]);
    assert_eq!(restored.warnings.len(), 1, "{:?}", restored.warnings);
    assert!(restored.warnings[0].contains("listed twice"));
    assert!(
        restored.warnings[0].ends_with("(and 2 more)"),
        "{:?}",
        restored.warnings
    );
}
