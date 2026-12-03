//! T-SB-STATUS: the per-pane state machine on a fake clock, priorities, aggregation, seen
#![allow(clippy::expect_used, clippy::float_cmp)] // fixtures: a failed expect is a failed test; geometry values are exact

//! rules, elapsed text and the next-change deadline.

use std::time::Duration;

use inkterm_workspace::status::{aggregate, format_elapsed, next_elapsed_change};
use inkterm_workspace::{Event, Mark, PaneRef, StatusTracker};

fn p(n: u64) -> PaneRef {
    PaneRef::new(n)
}

fn at(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

fn finished(status: Option<i32>) -> Event {
    Event::CommandFinished { ran: true, status }
}

/// T-SB-STATUS
#[test]
fn running_is_shown_from_the_command_start_with_or_without_prompt_marks() {
    // CommandRunning is ungated (D294): the tracker sees it whatever the prompt-mark setting.
    let mut st = StatusTracker::default();
    st.apply(p(1), Event::CommandRunning { running: true }, at(10), true);
    let s = st.pane(p(1));
    assert_eq!(s.mark(), Some(Mark::Running));
    assert_eq!(s.running_since(), Some(at(10)));
    st.apply(p(1), Event::CommandRunning { running: false }, at(12), true);
    assert_eq!(st.pane(p(1)).mark(), None);
}

/// T-SB-STATUS
#[test]
fn zero_is_ok_and_one_is_failed_with_its_status() {
    let mut st = StatusTracker::default();
    st.apply(p(1), Event::CommandRunning { running: true }, at(0), true);
    st.apply(p(1), finished(Some(0)), at(1), true);
    assert_eq!(st.pane(p(1)).mark(), Some(Mark::Ok));
    st.apply(p(1), Event::CommandRunning { running: true }, at(2), true);
    assert_eq!(
        st.pane(p(1)).mark(),
        Some(Mark::Running),
        "a new command clears the result"
    );
    st.apply(p(1), finished(Some(1)), at(3), true);
    assert_eq!(st.pane(p(1)).mark(), Some(Mark::Failed(1)));
}

/// T-SB-STATUS
#[test]
fn interrupt_and_signal_statuses_give_no_result() {
    for code in [130, 146, 148] {
        let mut st = StatusTracker::default();
        st.apply(p(1), finished(Some(0)), at(0), true);
        st.apply(p(1), finished(Some(code)), at(1), true);
        assert_eq!(st.pane(p(1)).mark(), None, "status {code}");
    }
    let mut st = StatusTracker::default();
    st.apply(p(1), finished(None), at(0), true);
    assert_eq!(st.pane(p(1)).mark(), None, "no status gives nothing");
}

/// T-SB-STATUS
#[test]
fn a_d_that_does_not_qualify_changes_nothing() {
    let mut st = StatusTracker::default();
    st.apply(p(1), finished(Some(0)), at(0), true);
    st.apply(
        p(1),
        Event::CommandFinished {
            ran: false,
            status: Some(2),
        },
        at(1),
        true,
    );
    assert_eq!(st.pane(p(1)).mark(), Some(Mark::Ok));
}

/// T-SB-STATUS
#[test]
fn a_child_exit_clears_running() {
    let mut st = StatusTracker::default();
    st.apply(p(1), Event::CommandRunning { running: true }, at(0), true);
    st.apply(p(1), Event::ChildExit, at(5), true);
    assert_eq!(st.pane(p(1)).running_since(), None);
}

/// T-SB-STATUS
#[test]
fn bell_and_output_only_count_while_unseen_and_seen_clears_them() {
    let mut st = StatusTracker::default();
    st.apply(p(1), Event::Bell, at(0), true);
    st.apply(p(1), Event::Output, at(0), true);
    assert_eq!(st.pane(p(1)).mark(), None, "seen pane: nothing");
    st.apply(p(1), Event::Bell, at(1), false);
    st.apply(p(1), Event::Output, at(1), false);
    st.apply(p(1), Event::Output, at(2), false);
    let s = st.pane(p(1));
    assert_eq!(s.mark(), Some(Mark::Bell));
    assert!(s.output_unseen());
    st.mark_seen(p(1));
    let s = st.pane(p(1));
    assert_eq!(s.mark(), None);
    assert!(!s.output_unseen() && !s.bell_unseen());
}

/// T-SB-STATUS
#[test]
fn priority_is_bell_then_running_then_failed_then_ok() {
    assert!(Mark::Bell.priority() > Mark::Running.priority());
    assert!(Mark::Running.priority() > Mark::Failed(2).priority());
    assert!(Mark::Failed(2).priority() > Mark::Ok.priority());
    let mut st = StatusTracker::default();
    st.apply(p(1), finished(Some(2)), at(0), false);
    st.apply(p(1), Event::CommandRunning { running: true }, at(1), false);
    assert_eq!(
        st.pane(p(1)).mark(),
        Some(Mark::Running),
        "running beats the old failure"
    );
    st.apply(p(1), Event::Bell, at(2), false);
    assert_eq!(st.pane(p(1)).mark(), Some(Mark::Bell), "bell beats running");
}

/// T-SB-STATUS
#[test]
fn aggregates_take_the_highest_mark_and_count_results_only_while_unseen() {
    let seen_failure = {
        let mut st = StatusTracker::default();
        st.apply(p(1), finished(Some(1)), at(0), true);
        st.pane(p(1))
    };
    let agg = aggregate([seen_failure]);
    assert_eq!(
        agg.mark, None,
        "an old, seen failure does not keep a row red"
    );
    let unseen_failure = {
        let mut st = StatusTracker::default();
        st.apply(p(1), finished(Some(1)), at(0), false);
        st.pane(p(1))
    };
    let mut st = StatusTracker::default();
    st.apply(p(2), Event::CommandRunning { running: true }, at(0), true);
    st.apply(p(3), Event::Output, at(0), false);
    let agg = aggregate([unseen_failure, st.pane(p(2)), st.pane(p(3))]);
    assert_eq!(agg.mark, Some(Mark::Running));
    assert!(agg.unseen, "unseen output below shows the dot");
}

/// T-SB-STATUS
#[test]
fn elapsed_text_and_its_next_change() {
    assert_eq!(format_elapsed(at(5)), "5s");
    assert_eq!(format_elapsed(at(59)), "59s");
    assert_eq!(format_elapsed(at(60)), "1m");
    assert_eq!(format_elapsed(at(59 * 60)), "59m");
    assert_eq!(format_elapsed(at(3600 + 5 * 60)), "1h05");
    assert_eq!(format_elapsed(at(25 * 3600)), "25h");
    // Every second during the first minute.
    assert_eq!(next_elapsed_change(at(100), at(100)), at(101));
    assert_eq!(
        next_elapsed_change(at(100), at(100) + Duration::from_millis(500)),
        at(101)
    );
    assert_eq!(next_elapsed_change(at(100), at(130)), at(131));
    // Every minute after that.
    assert_eq!(next_elapsed_change(at(100), at(160)), at(220));
    assert_eq!(next_elapsed_change(at(100), at(219)), at(220));
    // Hourly once past 24 h (the text shows whole hours from then on).
    assert_eq!(next_elapsed_change(at(0), at(3_605)), at(3_660));
    assert_eq!(next_elapsed_change(at(0), at(86_410)), at(90_000));
    assert_eq!(next_elapsed_change(at(0), at(90_001)), at(93_600));
}

/// T-SB-STATUS
#[test]
fn an_unknown_pane_has_no_status() {
    let st = StatusTracker::default();
    assert_eq!(st.pane(p(42)).mark(), None);
    assert_eq!(st.pane(p(42)).running_since(), None);
}
