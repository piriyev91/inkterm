//! Debug-only automation hook of the letter fall (`INKTERM_FALL_E2E`, debug builds): arms the
//! first pane the way a user's first key would (one byte through `Terminal::write_input`) once
//! its first output is on screen, and reports the fall to stderr: when it started, when it
//! ended, and how many frames were rendered after that. `crates/inkterm-app/tests/fall_e2e.rs`
//! runs the real binary hidden (`--bench-hidden`) with a child that clears its screen and reads
//! these lines. Release builds compile none of it (the variable name is not in the binary).

use super::Win;

#[cfg(debug_assertions)]
mod imp {
    use super::Win;
    use std::cell::RefCell;
    use std::time::Instant;

    const ENV: &str = "INKTERM_FALL_E2E";

    #[derive(Default)]
    struct State {
        enabled: Option<bool>,
        armed: bool,
        started: Option<(Instant, u64)>,
        ended_frames: Option<u64>,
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

    /// Arms the pane after its first output (the shell's first prompt, or the child's text).
    pub(crate) fn arm(win: &mut Win) {
        if !enabled() || !win.output_seen || with(|s| std::mem::replace(&mut s.armed, true)) {
            return;
        }
        let _ = win.panes.active().pane.term.write_input(b" ");
        eprintln!("fall e2e: armed");
    }

    pub(crate) fn started(win: &Win, glyphs: usize) {
        if !enabled() {
            return;
        }
        with(|s| s.started = Some((Instant::now(), win.frames)));
        eprintln!("fall e2e: started glyphs={glyphs}");
    }

    /// Called after every fall step: reports the end once.
    pub(crate) fn step(win: &Win, active: bool) {
        if !enabled() || active {
            return;
        }
        with(|s| {
            if let (Some((at, frames)), None) = (s.started, s.ended_frames) {
                s.ended_frames = Some(win.frames);
                eprintln!(
                    "fall e2e: ended frames={} ms={}",
                    win.frames - frames,
                    at.elapsed().as_millis()
                );
            }
        });
    }

    pub(crate) fn finish(win: &Win) {
        if !enabled() {
            return;
        }
        if let Some(f) = with(|s| s.ended_frames) {
            eprintln!("fall e2e: frames_after_end={}", win.frames - f);
        }
    }
}

#[cfg(not(debug_assertions))]
mod imp {
    use super::Win;
    pub(crate) fn arm(_: &mut Win) {}
    pub(crate) fn started(_: &Win, _: usize) {}
    pub(crate) fn step(_: &Win, _: bool) {}
    pub(crate) fn finish(_: &Win) {}
}

pub(super) use imp::{arm, finish, started, step};
