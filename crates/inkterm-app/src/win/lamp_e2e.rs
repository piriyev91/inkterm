//! Debug-only automation hook of the lamp follow (`INKTERM_LAMP_E2E`, debug builds): reports
//! every lamp move that is not a plain slide on the same line to stderr, and drives the pane
//! and tab switches the real-binary test needs (`crates/inkterm-app/tests/lamp_e2e.rs` runs
//! the real binary hidden with a child that types, clears and prints while it is hidden).
//! The value picks the scenario: `basic` (split, focus back) or `hidden` (new tab, back to
//! the first). Release builds compile none of it (the variable name is not in the binary).

use super::Win;
use inkterm_render::skin::CursorStamp;
use std::time::Instant;

#[cfg(debug_assertions)]
mod imp {
    use super::{CursorStamp, Instant, Win};
    use crate::layout::geom::Direction;
    use crate::layout::tree::PaneId;
    use std::cell::RefCell;
    use std::time::Duration;

    const ENV: &str = "INKTERM_LAMP_E2E";

    #[derive(Clone, Copy)]
    enum Step {
        Split,
        FocusFirst,
        NewTab,
        SelectFirst,
    }

    #[derive(Default)]
    struct State {
        read: bool,
        scenario: Option<&'static str>,
        started: Option<Instant>,
        first: Option<PaneId>,
        done: usize,
    }

    thread_local! {
        static STATE: RefCell<State> = RefCell::new(State::default());
    }

    fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
        STATE.with(|s| f(&mut s.borrow_mut()))
    }

    fn scenario() -> Option<&'static str> {
        with(|s| {
            if !std::mem::replace(&mut s.read, true) {
                s.scenario = match std::env::var(ENV).ok().as_deref() {
                    Some("basic") => Some("basic"),
                    Some("hidden") => Some("hidden"),
                    _ => None,
                };
            }
            s.scenario
        })
    }

    fn steps(name: &str) -> &'static [(Duration, Step)] {
        const BASIC: [(Duration, Step); 2] = [
            (Duration::from_millis(6500), Step::Split),
            (Duration::from_millis(7300), Step::FocusFirst),
        ];
        const HIDDEN: [(Duration, Step); 2] = [
            (Duration::from_millis(1000), Step::NewTab),
            (Duration::from_millis(4000), Step::SelectFirst),
        ];
        if name == "basic" { &BASIC } else { &HIDDEN }
    }

    /// When the next scripted step is due (it wakes the event loop).
    pub(crate) fn deadline(_win: &Win) -> Option<Instant> {
        let name = scenario()?;
        with(|s| {
            let at = s.started?;
            steps(name).get(s.done).map(|(d, _)| at + *d)
        })
    }

    /// Starts the clock at the first output and runs the steps that are due.
    pub(crate) fn tick(win: &mut Win) {
        let Some(name) = scenario() else { return };
        if with(|s| s.started.is_none()) && win.output_seen {
            let first = win.model.focused();
            with(|s| {
                s.started = Some(Instant::now());
                s.first = Some(first);
            });
        }
        loop {
            let due = with(|s| {
                let at = s.started?;
                let (d, step) = *steps(name).get(s.done)?;
                (Instant::now() >= at + d).then_some((step, s.first))
            });
            let Some((step, first)) = due else { return };
            with(|s| s.done += 1);
            match step {
                Step::Split => win.split(Direction::Right),
                Step::NewTab => win.new_tab(),
                Step::FocusFirst => {
                    if let Some(id) = first {
                        win.focus_pane(id);
                    }
                }
                Step::SelectFirst => win.select_tab(crate::layout::space::TabNav::Index(0)),
            }
            eprintln!(
                "lamp e2e: switch to={} focus_fade={}",
                win.model.focused().0,
                win.pane_focus.animating()
            );
        }
    }

    /// One lamp move of pane `pn`: `first`, `place`, `slide` (on a new line) or
    /// `crossfade`, whether a crossfade is running now and whether the lamp still moves.
    pub(crate) fn moved(win: &Win, pn: PaneId, kind: &str, stamp: &CursorStamp) {
        if scenario().is_none() {
            return;
        }
        eprintln!(
            "lamp e2e: move pane={} kind={kind} line={} alt={} fading={} moving={}",
            pn.0,
            stamp.line,
            u8::from(stamp.alt),
            win.panes.at(pn).skin.crossfading(),
            win.panes.at(pn).skin.animating()
        );
    }
}

#[cfg(not(debug_assertions))]
mod imp {
    use super::{CursorStamp, Instant, Win};
    pub(crate) fn deadline(_: &Win) -> Option<Instant> {
        None
    }
    pub(crate) fn tick(_: &mut Win) {}
    pub(crate) fn moved(_: &Win, _: crate::layout::tree::PaneId, _: &str, _: &CursorStamp) {}
}

pub(super) use imp::{deadline, moved, tick};
