//! T-SB-PROGRAM: the state a pane's program reports (OSC 7501) in the sidebar model
//! (docs/specs/sidebar-program-status.md).
#![allow(clippy::expect_used)] // fixtures: a failed expect is a failed test

use std::time::Duration;

use inkterm_workspace::status::{ProgramState as P, WaitReason, aggregate};
use inkterm_workspace::view::RowView;
use inkterm_workspace::{
    Attention, Command, Event, Hit, Labels, Mark, Mode, PaneRef, PaneStatus, RowTarget, Sidebar,
    SidebarConfig, SidebarView, SpaceId, TabRef, ViewInput,
};

struct Names;

impl Labels for Names {
    fn tab_label(&self, tab: TabRef) -> String {
        format!("tab{}", tab.get())
    }
    fn pane_label(&self, pane: PaneRef) -> String {
        format!("pane{}", pane.get())
    }
    fn pane_detail(&self, _: PaneRef) -> Option<String> {
        None
    }
}

const PERMISSION: P = P::Waiting(Some(WaitReason::Permission));

fn at(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

fn report(state: P) -> Event {
    Event::Program {
        state: Some(state),
        replayed: false,
    }
}

fn replay(state: P) -> Event {
    Event::Program {
        state: Some(state),
        replayed: true,
    }
}

/// A status after `events`, one a second from 0.
fn after(events: &[Event], seen: bool) -> PaneStatus {
    let mut s = PaneStatus::default();
    for (i, e) in events.iter().enumerate() {
        s.apply(*e, at(i as u64), seen);
    }
    s
}

const RUN: Event = Event::CommandRunning { running: true };

/// Tabs 1..=n with one pane each (same number), tab 1 shown, the window key and visible.
fn sidebar(n: u64) -> Sidebar {
    let mut sb = Sidebar::new();
    sb.apply(Command::AddSpace {
        cwd: Some("/x/work".to_owned()),
        tab: TabRef::new(1),
        pane: PaneRef::new(1),
    })
    .expect("space");
    let space: SpaceId = sb.workspaces().spaces()[0].id();
    for i in 2..=n {
        sb.apply(Command::AddTab {
            space,
            tab: TabRef::new(i),
            pane: PaneRef::new(i),
        })
        .expect("tab");
    }
    show(&mut sb, 1);
    sb.apply(Command::SetWindowKey(true)).expect("key");
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    sb
}

fn show(sb: &mut Sidebar, tab: u64) {
    sb.apply(Command::SelectTab(TabRef::new(tab)))
        .expect("select");
}

fn send(sb: &mut Sidebar, pane: u64, event: Event, now: Duration) -> bool {
    sb.apply(Command::Status {
        pane: PaneRef::new(pane),
        event,
        now,
    })
    .expect("status")
    .changed
}

fn config() -> SidebarConfig {
    SidebarConfig {
        mode: Mode::Always,
        ..SidebarConfig::default()
    }
}

fn input(config: &SidebarConfig, now: Duration) -> ViewInput<'_> {
    ViewInput {
        config,
        window_w: 1200.0,
        content_h: 800.0,
        cell_h: 19.0,
        cell_w: 9.0,
        waiting: 0,
        title_inset: 28.0,
        pane_area_min_w: 300.0,
        narrow: None,
        scroll: 0.0,
        now,
    }
}

fn tab_row(view: &SidebarView, tab: u64) -> &RowView {
    view.rows
        .iter()
        .find(|r| r.target == RowTarget::Tab(TabRef::new(tab)))
        .expect("tab row")
}

#[test]
fn a_program_state_replaces_the_shell_marks_of_its_pane() {
    assert_eq!(after(&[RUN], false).mark(), Some(Mark::Running));
    for (state, mark) in [
        (P::Idle, None),
        (P::Working, Some(Mark::Working)),
        (PERMISSION, Some(Mark::Waiting)),
        (P::Done, Some(Mark::ProgramDone)),
        (P::Error, Some(Mark::ProgramError)),
    ] {
        let s = after(&[RUN, Event::Bell, Event::Output, report(state)], false);
        assert_eq!(s.mark(), mark, "{state:?}");
        assert!(!s.shows_output(), "{state:?}");
    }
}

#[test]
fn the_same_state_again_keeps_its_time() {
    let s = after(&[RUN, report(P::Working), report(P::Working)], false);
    assert_eq!(s.program_since(), Some(at(1)));
    let s = after(&[RUN, report(P::Working), report(PERMISSION)], false);
    assert_eq!(s.program_since(), Some(at(2)));
}

#[test]
fn the_end_of_the_command_clears_the_program_and_its_start_does_not() {
    let done = Event::CommandFinished {
        ran: true,
        status: Some(0),
    };
    for end in [
        done,
        Event::CommandRunning { running: false },
        Event::ChildExit,
        Event::Program {
            state: None,
            replayed: false,
        },
    ] {
        let s = after(&[RUN, report(P::Working), end], true);
        assert_eq!(s.program(), None, "{end:?}");
    }
    // The first report may overtake the event of the command that made it.
    let s = after(&[report(P::Working), RUN], true);
    assert_eq!(s.program(), Some(P::Working));
}

#[test]
fn a_replay_knows_the_state_but_not_its_time() {
    let s = after(&[RUN, replay(PERMISSION)], false);
    assert_eq!((s.mark(), s.program_since()), (Some(Mark::Waiting), None));
    // An old result is not news.
    let s = after(&[RUN, replay(P::Done)], false);
    assert_eq!((s.mark(), s.program_unseen()), (None, false));
    let s = after(&[RUN, replay(P::Error)], false);
    assert_eq!(
        (s.mark(), s.program_unseen()),
        (Some(Mark::ProgramError), false)
    );
    // No command runs: the record is a leftover.
    assert_eq!(after(&[replay(P::Idle)], false).program(), None);
    // A resync of a live mirror is no news either way, but a change in it happened now.
    let s = after(&[RUN, report(P::Working), replay(P::Working)], false);
    assert_eq!(s.program_since(), Some(at(1)));
    let s = after(&[RUN, report(P::Working), replay(P::Done)], false);
    assert!(s.program_unseen());
}

#[test]
fn a_waiting_program_outranks_every_other_mark() {
    let waiting = after(&[RUN, report(PERMISSION)], false);
    let bell = after(&[Event::Bell], false);
    let error = after(&[RUN, report(P::Error)], false);
    let done = after(&[RUN, report(P::Done)], false);
    let working = after(&[RUN, report(P::Working)], false);
    let running = after(&[RUN], false);
    let order = [waiting, bell, error, done, working, running];
    for (i, top) in order.iter().enumerate() {
        let below = order[i..].iter().rev().copied();
        assert_eq!(aggregate(below).mark, top.mark(), "place {i}");
    }
    // Seen results do not count in an aggregate.
    let seen = after(&[RUN, report(P::Error)], true);
    assert_eq!(seen.mark(), Some(Mark::ProgramError));
    assert_eq!(aggregate([seen]).mark, None);
}

#[test]
fn done_stays_until_the_session_was_looked_at_and_left() {
    let cfg = config();
    let mark = |sb: &Sidebar| tab_row(&sb.view(&input(&cfg, at(9)), &Names), 2).mark;
    let mut sb = sidebar(2);
    send(&mut sb, 2, RUN, at(0));
    send(&mut sb, 2, report(P::Done), at(1));
    assert_eq!(mark(&sb), Some(Mark::ProgramDone));
    // Another command elsewhere does not clear it.
    send(&mut sb, 1, RUN, at(2));
    assert_eq!(mark(&sb), Some(Mark::ProgramDone));
    show(&mut sb, 2);
    assert_eq!(mark(&sb), Some(Mark::ProgramDone), "still there on arrival");
    let mut list: Vec<_> = sb.attention().into_iter().map(|a| (a, 0)).collect();
    let from = Some((PaneRef::new(1), 0));
    assert_eq!(Attention::next(&mut list, from), None, "but Cmd+J is over");
    show(&mut sb, 1);
    assert_eq!(mark(&sb), None);
    // The next piece of work shows again.
    send(&mut sb, 2, report(P::Working), at(3));
    send(&mut sb, 2, report(P::Done), at(4));
    assert_eq!(mark(&sb), Some(Mark::ProgramDone));
}

#[test]
fn the_longest_waiting_session_is_the_first_of_cmd_j() {
    let mut sb = sidebar(5);
    let me = PaneRef::new(1);
    assert_eq!(sb.longest_waiting(me), None);
    for pane in 1..=4 {
        send(&mut sb, pane, RUN, at(0));
    }
    send(&mut sb, 1, report(PERMISSION), at(1));
    assert_eq!(sb.longest_waiting(me), None, "not the pane the user is in");
    send(&mut sb, 2, report(P::Error), at(1));
    send(&mut sb, 3, report(PERMISSION), at(9));
    send(&mut sb, 4, report(PERMISSION), at(5));
    assert_eq!(sb.longest_waiting(me), Some((PaneRef::new(4), Some(at(5)))));
    let mut list: Vec<_> = sb.attention().into_iter().map(|a| (a, 0)).collect();
    let next = Attention::next(&mut list, Some((me, 0)));
    assert_eq!(next, Some((PaneRef::new(4), 0)));
    // A start that is not known counts as the oldest.
    send(&mut sb, 5, replay(P::Waiting(None)), at(9));
    assert_eq!(sb.longest_waiting(me), Some((PaneRef::new(5), None)));
}

#[test]
fn the_row_says_why_and_how_long() {
    let mut sb = sidebar(3);
    for pane in 1..=3 {
        send(&mut sb, pane, RUN, at(0));
    }
    send(&mut sb, 1, report(P::Working), at(100));
    send(&mut sb, 2, report(PERMISSION), at(0));
    send(&mut sb, 3, replay(P::Waiting(None)), at(0));
    let text = |cfg: &SidebarConfig, tab| {
        let view = sb.view(&input(cfg, at(135)), &Names);
        tab_row(&view, tab)
            .program
            .clone()
            .map(|p| (p.reason, p.time))
    };
    let mut cfg = config();
    assert_eq!(text(&cfg, 1), Some((None, Some("35s".to_owned()))));
    assert_eq!(
        text(&cfg, 2),
        Some((Some("permission"), Some("2m".to_owned())))
    );
    assert_eq!(text(&cfg, 3), Some((Some("waiting"), None)));
    // The text of the working row changes next, at 136 s.
    let next = |cfg: &SidebarConfig| sb.next_deadline(&input(cfg, at(135)), &Names);
    assert_eq!(next(&cfg), Some(at(136)));
    cfg.status_detail = false;
    assert_eq!(text(&cfg, 2), None);
    assert_eq!(next(&cfg), None, "no text, no timer");
}

#[test]
fn cmd_j_visits_the_longest_waiting_first_then_errors_then_done() {
    let mut sb = sidebar(6);
    for pane in 2..=6 {
        send(&mut sb, pane, RUN, at(0));
    }
    send(&mut sb, 2, report(P::Done), at(1));
    send(&mut sb, 3, report(P::Error), at(2));
    send(&mut sb, 4, report(PERMISSION), at(4));
    send(&mut sb, 5, report(P::Waiting(None)), at(3));
    send(&mut sb, 6, report(P::Working), at(1));
    assert_eq!(sb.waiting(), 2);
    let list = |sb: &Sidebar| -> Vec<(Attention, u8)> {
        sb.attention().into_iter().map(|a| (a, 0)).collect()
    };
    let mut here = Some((PaneRef::new(1), 0));
    let mut visited = Vec::new();
    // Every stop is shown, so the error and the done one count as looked at from then on: they
    // keep the user's place and are not visited again.
    for _ in 0..7 {
        here = Attention::next(&mut list(&sb), here);
        let pane = here.expect("somewhere to go").0.get();
        show(&mut sb, pane);
        visited.push(pane);
    }
    assert_eq!(visited, [5, 4, 3, 2, 5, 4, 5]);
    let mut list = list(&sb);
    list.sort_by_key(|(a, _)| *a);
    // The only one is where the user is: nowhere to go. The same pane number of another
    // window is another session.
    list.truncate(1);
    let only = list[0].0.pane;
    assert_eq!(Attention::next(&mut list, Some((only, 0))), None);
    assert_eq!(Attention::next(&mut list, Some((only, 1))), Some((only, 0)));
    assert_eq!(Attention::next::<u8>(&mut [], here), None);
}

#[test]
fn the_header_pill_counts_and_is_clickable() {
    let sb = sidebar(1);
    let cfg = config();
    let pill = |waiting, cell_w| {
        let view = sb.view(
            &ViewInput {
                waiting,
                cell_w,
                ..input(&cfg, at(0))
            },
            &Names,
        );
        let header = view.header.clone().expect("header");
        (view, header)
    };
    let (view, header) = pill(2, 9.0);
    let p = header.waiting.expect("pill");
    assert_eq!((p.text.as_str(), p.any), ("2 waiting", true));
    let mid = (p.rect.x + p.rect.w / 2.0, p.rect.y + p.rect.h / 2.0);
    assert_eq!(view.hit_test(mid.0, mid.1), Hit::Waiting);
    assert!(p.rect.x + p.rect.w < header.plus.hit.x + 1.0);
    let (_, header) = pill(0, 9.0);
    let p = header.waiting.expect("muted pill");
    assert_eq!((p.text.as_str(), p.any), ("0 waiting", false));
    // Wide cells: the number alone, and nothing when nobody waits.
    let (_, header) = pill(2, 11.0);
    assert_eq!(header.waiting.expect("number").text, "2");
    assert_eq!(pill(0, 11.0).1.waiting, None);
}
