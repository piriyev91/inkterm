//! T-SB-APPLY: what `Sidebar::apply` reports (`Applied::changed`, `Applied::removal`), that a
//! refused command changes nothing, that a no-op status event adds no entry, and that
//! `Sidebar::can_add_pane` reads the D272 limits without mutating (D-SB-r).
#![allow(clippy::expect_used)] // fixtures: a failed expect fails the test

mod common;

use std::time::Duration;

use common::{p, t};
use inkterm_workspace::{
    Command, Error, Event, Removal, RowTarget, Sidebar, SpaceId, StatusTracker,
};

fn at(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

/// One space with one tab holding one pane (space shown, tab 1 shown).
fn one_pane() -> Sidebar {
    let mut sb = Sidebar::new();
    sb.apply(Command::AddSpace {
        cwd: None,
        tab: t(1),
        pane: p(1),
    })
    .expect("space");
    sb
}

fn shown_space(sb: &Sidebar) -> SpaceId {
    sb.workspaces().spaces()[sb.workspaces().active_index()].id()
}

/// T-SB-APPLY: structural commands report the change and what they closed.
#[test]
fn t_sb_apply_structural_commands_report_change_and_removal() {
    let mut sb = Sidebar::new();
    let added = sb
        .apply(Command::AddSpace {
            cwd: None,
            tab: t(1),
            pane: p(1),
        })
        .expect("add");
    assert!(added.changed);
    assert_eq!(added.removal, Removal::None);

    let split = sb
        .apply(Command::AddPane {
            tab: t(1),
            pane: p(2),
        })
        .expect("split");
    assert!(split.changed);
    assert_eq!(split.removal, Removal::None);

    let pane = sb.apply(Command::RemovePane(p(2))).expect("close pane");
    assert!(pane.changed);
    assert_eq!(pane.removal, Removal::Pane);

    // The last pane of the last tab of the last space empties the window.
    let last = sb.apply(Command::RemovePane(p(1))).expect("close last");
    assert!(last.changed);
    assert_eq!(last.removal, Removal::Window);
    assert!(sb.workspaces().is_empty());
}

/// T-SB-APPLY: a refused command returns an error and leaves the sidebar as it was.
#[test]
fn t_sb_apply_refused_command_changes_nothing() {
    let mut sb = one_pane();
    let before = sb.clone();
    assert_eq!(
        sb.apply(Command::SelectTab(t(9))),
        Err(Error::UnknownTab(t(9)))
    );
    assert_eq!(
        sb.apply(Command::AddPane {
            tab: t(1),
            pane: p(1),
        }),
        Err(Error::DuplicatePane(p(1)))
    );
    assert_eq!(sb, before);
}

/// T-SB-APPLY: a setting that is already set reports no change; a new value does.
#[test]
fn t_sb_apply_repeated_settings_report_no_change() {
    let mut sb = one_pane();
    assert!(sb.apply(Command::SetWindowKey(true)).expect("key").changed);
    assert!(!sb.apply(Command::SetWindowKey(true)).expect("key").changed);
    assert!(
        sb.apply(Command::SetWindowVisible(true))
            .expect("visible")
            .changed
    );
    assert!(
        !sb.apply(Command::SetWindowVisible(true))
            .expect("visible")
            .changed
    );

    assert!(!sb.apply(Command::SetShown(None)).expect("shown").changed);
    assert!(
        sb.apply(Command::SetShown(Some(true)))
            .expect("shown")
            .changed
    );
    assert!(
        !sb.apply(Command::SetShown(Some(true)))
            .expect("shown")
            .changed
    );

    assert!(!sb.apply(Command::SetWidth(None)).expect("width").changed);
    assert!(
        sb.apply(Command::SetWidth(Some(300.0)))
            .expect("width")
            .changed
    );
    assert!(
        !sb.apply(Command::SetWidth(Some(300.0)))
            .expect("width")
            .changed
    );

    assert!(sb.apply(Command::FocusPane(p(1))).expect("focus").changed);
    assert!(!sb.apply(Command::FocusPane(p(1))).expect("focus").changed);
}

/// T-SB-APPLY: a command that has no target in the model is a no-op.
#[test]
fn t_sb_apply_pane_row_expansion_is_a_no_op() {
    let mut sb = one_pane();
    let applied = sb
        .apply(Command::SetExpanded {
            target: RowTarget::Pane(p(1)),
            expanded: true,
        })
        .expect("expand a pane row");
    assert!(!applied.changed);
}

/// T-SB-APPLY: status writes that set an already-set flag report no change. The window is not
/// key here, so output, bells and results are unseen.
#[test]
fn t_sb_apply_status_writes_setting_set_flags_report_no_change() {
    let mut sb = one_pane();
    let status = |event: Event, secs: u64| Command::Status {
        pane: p(1),
        event,
        now: at(secs),
    };
    assert!(sb.apply(status(Event::Output, 0)).expect("out").changed);
    assert!(!sb.apply(status(Event::Output, 1)).expect("out").changed);
    assert!(sb.apply(status(Event::Bell, 2)).expect("bell").changed);
    assert!(!sb.apply(status(Event::Bell, 3)).expect("bell").changed);
    let failed = Event::CommandFinished {
        ran: true,
        status: Some(1),
    };
    assert!(sb.apply(status(failed, 4)).expect("fail").changed);
    assert!(!sb.apply(status(failed, 5)).expect("fail").changed);

    // A status for a pane the window does not hold is ignored.
    let unknown = sb
        .apply(Command::Status {
            pane: p(99),
            event: Event::Output,
            now: at(6),
        })
        .expect("unknown pane");
    assert!(!unknown.changed);
}

/// T-SB-APPLY: while the window is key and visible and the pane is shown, output is seen at
/// once and sets no flag, so the write reports no change.
#[test]
fn t_sb_apply_seen_output_reports_no_change() {
    let mut sb = one_pane();
    sb.apply(Command::SetWindowKey(true)).expect("key");
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    let output = sb
        .apply(Command::Status {
            pane: p(1),
            event: Event::Output,
            now: at(0),
        })
        .expect("output");
    assert!(!output.changed);
    assert!(!sb.status().pane(p(1)).output_unseen());
}

/// T-SB-APPLY: a status event that changes nothing adds no entry to the tracker.
#[test]
fn t_sb_status_no_op_event_adds_no_entry() {
    let mut st = StatusTracker::default();
    st.apply(p(1), Event::Bell, at(0), true);
    st.apply(p(1), Event::Output, at(0), true);
    st.apply(p(1), Event::CommandRunning { running: false }, at(0), false);
    st.apply(p(1), Event::ChildExit, at(0), false);
    assert_eq!(st, StatusTracker::default());
}

/// T-SB-APPLY: `can_add_pane` is an error for an unknown tab, and it is read-only.
#[test]
fn t_sb_apply_can_add_pane_unknown_tab_and_read_only() {
    let sb = Sidebar::new();
    assert_eq!(sb.can_add_pane(t(1)), Err(Error::UnknownTab(t(1))));

    let sb = one_pane();
    let before = sb.clone();
    assert_eq!(sb.can_add_pane(t(1)), Ok(()));
    assert_eq!(sb, before, "can_add_pane changes nothing");
}

/// T-SB-APPLY: `can_add_pane` reports the 16-per-tab and 64-per-window limits (D272) and agrees
/// with `AddPane`.
#[test]
fn t_sb_apply_can_add_pane_reports_the_limits() {
    let mut sb = one_pane();
    let space = shown_space(&sb);
    let mut next: u64 = 2;
    // Fill tab 1 to 16 panes, then tabs 2 and 3 to 16 each: 48 panes in the window.
    for tab in [1_u64, 2, 3] {
        if tab > 1 {
            sb.apply(Command::AddTab {
                space,
                tab: t(tab),
                pane: p(next),
            })
            .expect("tab");
            next += 1;
        }
        while sb.workspaces().tab(t(tab)).map_or(0, |x| x.panes().len()) < 16 {
            sb.apply(Command::AddPane {
                tab: t(tab),
                pane: p(next),
            })
            .expect("split");
            next += 1;
        }
    }
    assert_eq!(sb.workspaces().pane_count(), 48);
    assert_eq!(
        sb.can_add_pane(t(1)),
        Err(Error::TabFull { limit: 16 }),
        "a full tab is refused first"
    );

    // Tab 4 takes 15 panes: 63 in the window, and tab 4 still has room.
    sb.apply(Command::AddTab {
        space,
        tab: t(4),
        pane: p(next),
    })
    .expect("tab 4");
    next += 1;
    while sb.workspaces().tab(t(4)).map_or(0, |x| x.panes().len()) < 15 {
        sb.apply(Command::AddPane {
            tab: t(4),
            pane: p(next),
        })
        .expect("split");
        next += 1;
    }
    assert_eq!(sb.workspaces().pane_count(), 63);
    assert_eq!(sb.can_add_pane(t(4)), Ok(()));

    // Tab 5 takes the 64th pane. Now the window is full, and tab 4 has room but is refused.
    sb.apply(Command::AddTab {
        space,
        tab: t(5),
        pane: p(next),
    })
    .expect("the 64th pane");
    next += 1;
    assert_eq!(sb.workspaces().pane_count(), 64);

    let before = sb.clone();
    assert_eq!(sb.can_add_pane(t(4)), Err(Error::WindowFull { limit: 64 }));
    assert_eq!(sb.can_add_pane(t(5)), Err(Error::WindowFull { limit: 64 }));
    let refused = sb.apply(Command::AddPane {
        tab: t(4),
        pane: p(next),
    });
    assert_eq!(refused, Err(Error::WindowFull { limit: 64 }));
    assert_eq!(sb, before, "a refused split changes nothing");
}

/// T-SB-APPLY: `can_add_pane` answers as `AddPane` would for a fresh pane id.
#[test]
fn t_sb_apply_can_add_pane_agrees_with_add_pane() {
    let mut sb = one_pane();
    for n in 2..=16 {
        let allowed = sb.can_add_pane(t(1)).is_ok();
        let added = sb
            .apply(Command::AddPane {
                tab: t(1),
                pane: p(n),
            })
            .is_ok();
        assert_eq!(allowed, added, "pane {n}");
    }
    assert!(sb.can_add_pane(t(1)).is_err());
    assert!(
        sb.apply(Command::AddPane {
            tab: t(1),
            pane: p(99),
        })
        .is_err()
    );
}

/// A window holding `n` panes (1..=n) over tabs of 16: tab 1 holds panes 1..=16, tab 2 the next
/// 16, and so on. Tab 1 is in the one space, shown.
fn window_with_panes(n: u64) -> Sidebar {
    let mut sb = one_pane();
    let space = shown_space(&sb);
    let mut tab = 1;
    for pane in 2..=n {
        if (pane - 1) % 16 == 0 {
            tab += 1;
            sb.apply(Command::AddTab {
                space,
                tab: t(tab),
                pane: p(pane),
            })
            .expect("tab");
        } else {
            sb.apply(Command::AddPane {
                tab: t(tab),
                pane: p(pane),
            })
            .expect("split");
        }
    }
    sb
}

/// T-SB-APPLY: `can_add_tab` is the window check for `AddTab` and `AddSpace` (D272). It agrees
/// with both at 63 panes (room) and 64 panes (full), and it changes nothing.
#[test]
fn t_sb_apply_can_add_tab_agrees_with_add_tab_and_add_space() {
    assert_eq!(Sidebar::new().can_add_tab(), Ok(()));

    let mut sb = window_with_panes(63);
    assert_eq!(sb.workspaces().pane_count(), 63);
    let space = shown_space(&sb);
    let before = sb.clone();
    assert_eq!(sb.can_add_tab(), Ok(()));
    assert_eq!(sb, before, "can_add_tab changes nothing");

    let mut with_tab = sb.clone();
    assert!(
        with_tab
            .apply(Command::AddTab {
                space,
                tab: t(90),
                pane: p(90),
            })
            .is_ok()
    );
    let mut with_space = sb.clone();
    assert!(
        with_space
            .apply(Command::AddSpace {
                cwd: None,
                tab: t(91),
                pane: p(91),
            })
            .is_ok()
    );

    sb.apply(Command::AddPane {
        tab: t(4),
        pane: p(64),
    })
    .expect("the 64th pane");
    assert_eq!(sb.workspaces().pane_count(), 64);
    let before = sb.clone();
    assert_eq!(sb.can_add_tab(), Err(Error::WindowFull { limit: 64 }));
    assert_eq!(
        sb.apply(Command::AddTab {
            space,
            tab: t(92),
            pane: p(92),
        }),
        Err(Error::WindowFull { limit: 64 })
    );
    assert_eq!(
        sb.apply(Command::AddSpace {
            cwd: None,
            tab: t(93),
            pane: p(93),
        }),
        Err(Error::WindowFull { limit: 64 })
    );
    assert_eq!(sb, before, "refused tabs and spaces change nothing");
}

/// T-SB-APPLY: a repeated start while the command runs changes nothing and keeps the start
/// time (D280).
#[test]
fn t_sb_apply_repeated_running_start_keeps_the_start_time() {
    let mut sb = one_pane();
    let start = |secs: u64| Command::Status {
        pane: p(1),
        event: Event::CommandRunning { running: true },
        now: at(secs),
    };
    assert!(sb.apply(start(0)).expect("start").changed);
    let again = sb.apply(start(5)).expect("again");
    assert!(!again.changed);
    assert_eq!(sb.status().pane(p(1)).running_since(), Some(at(0)));
}

/// B-009 (D-SB-z, D-SB-l): a status moved in with its tab keeps its running start and its
/// unseen result; a pane the window does not hold is refused and nothing changes.
#[test]
fn import_status_keeps_a_moved_pane_status_and_refuses_an_unknown_pane() {
    let mut source = one_pane();
    source
        .apply(Command::Status {
            pane: p(1),
            event: Event::CommandRunning { running: true },
            now: at(5),
        })
        .expect("run");
    let moved = source.status().pane(p(1));
    assert_eq!(moved.running_since(), Some(at(5)));

    let mut target = Sidebar::new();
    target
        .apply(Command::AddSpace {
            cwd: None,
            tab: t(7),
            pane: p(7),
        })
        .expect("space");
    target
        .import_status(p(7), moved)
        .expect("the pane is in the window");
    target
        .import_status(p(1), moved)
        .expect_err("a pane the window does not hold is refused");
    assert_eq!(
        target.status().pane(p(1)).running_since(),
        None,
        "a refused import changes nothing"
    );

    target
        .apply(Command::AddTab {
            space: target.workspaces().active_space().expect("space").id(),
            tab: t(8),
            pane: p(8),
        })
        .expect("tab");
    target
        .import_status(p(8), moved)
        .expect("the moved pane is in the window");
    assert_eq!(target.status().pane(p(8)), moved);
    assert_eq!(target.status().pane(p(8)).running_since(), Some(at(5)));
}
