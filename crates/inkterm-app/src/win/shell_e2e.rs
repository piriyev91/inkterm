//! Hook of the shell-integration end-to-end test (`INKTERM_SI_E2E`, cargo feature `e2e-hooks`):
//! once the first pane shows output (the shell's first prompt), types `true` and then `false`
//! into it the way a user's keys would (`Terminal::write_input`), so the real login shell runs
//! two commands at its real prompt. `crates/inkterm-app/tests/shell_inject_e2e.rs` runs the real
//! binary hidden and reads the result marks from the log. Release builds and builds without the
//! feature compile none of it.

use super::Win;

#[cfg(feature = "e2e-hooks")]
mod imp {
    use super::Win;
    use std::cell::RefCell;
    use std::time::{Duration, Instant};

    const ENV: &str = "INKTERM_SI_E2E";

    /// Each step: how long after the first output it is typed, and the keys.
    const STEPS: [(Duration, &[u8]); 2] = [
        (Duration::from_millis(1000), b"true\r"),
        (Duration::from_millis(2500), b"false\r"),
    ];

    #[derive(Default)]
    struct State {
        enabled: Option<bool>,
        started: Option<Instant>,
        done: usize,
    }

    thread_local! {
        static STATE: RefCell<State> = RefCell::new(State::default());
    }

    fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
        STATE.with(|s| f(&mut s.borrow_mut()))
    }

    fn enabled() -> bool {
        with(|s| {
            *s.enabled
                .get_or_insert_with(|| std::env::var_os(ENV).is_some())
        })
    }

    /// When the next step is due (it wakes the event loop).
    pub(crate) fn deadline(_win: &Win) -> Option<Instant> {
        if !enabled() {
            return None;
        }
        with(|s| {
            let at = s.started?;
            STEPS.get(s.done).map(|(d, _)| at + *d)
        })
    }

    /// Starts the clock at the first output and types the steps that are due.
    pub(crate) fn tick(win: &mut Win) {
        if !enabled() {
            return;
        }
        if with(|s| s.started.is_none()) && win.output_seen {
            with(|s| s.started = Some(Instant::now()));
        }
        loop {
            let due = with(|s| {
                let at = s.started?;
                let (d, keys) = *STEPS.get(s.done)?;
                (Instant::now() >= at + d).then_some(keys)
            });
            let Some(keys) = due else { return };
            with(|s| s.done += 1);
            let _ = win.panes.active().pane.term.write_input(keys);
            eprintln!("shell e2e: typed {} bytes", keys.len());
        }
    }
}

#[cfg(not(feature = "e2e-hooks"))]
mod imp {
    use super::Win;
    use std::time::Instant;
    pub(crate) fn deadline(_: &Win) -> Option<Instant> {
        None
    }
    pub(crate) fn tick(_: &mut Win) {}
}

pub(super) use imp::{deadline, tick};
