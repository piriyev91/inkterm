//! Key-mark probe (refactor step 3, `docs/specs/refactor-step3.md` 5.7; `e2e-hooks` only).
//!
//! With `INKTERM_KEY_E2E=split` in a `--bench-hidden` run the app splits its first window,
//! gives the first pane the focus again and, from an `NSTimer` callback (outside any winit
//! handler), types one `a` into the window's content view with `keyDown:` / `keyUp:`, the path
//! of the step 0 latency harness (`latency_e2e.rs`, D-R0-30). It counts the snapshot marks
//! `App::window_event` gives each pane and prints the change of both panes across the key; the
//! run then ends. The app drives the steps (`App::key_poll`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSWindow};
use objc2_foundation::{NSPoint, NSString, NSTimer};

use crate::layout::tree::PaneId;

/// Environment variable: the scenario name (only `split`).
pub(crate) const ENV: &str = "INKTERM_KEY_E2E";

/// The split is asked for this long after the probe is created.
const WARM: Duration = Duration::from_millis(1500);
/// Both panes exist and the first one has the focus this long before the key.
const SETTLE: Duration = Duration::from_millis(2000);
/// The report is looked for this often after the key was scheduled.
const LINGER: Duration = Duration::from_millis(500);
/// The key is typed this many seconds after it is scheduled.
const KEY_DELAY_S: f64 = 0.05;
/// ANSI virtual key code of `a` (D-R0-13).
const KEY_A: u16 = 0;

thread_local! {
    /// Snapshot marks `App::window_event` gave each pane (pane id to count; main thread only).
    static MARKS: RefCell<HashMap<u64, u64>> = RefCell::new(HashMap::new());
    /// The timer callback printed its report.
    static REPORTED: Cell<bool> = const { Cell::new(false) };
}

/// `App::window_event` marked pane `pane` `snapshot_due`.
pub(crate) fn note_mark(pane: PaneId) {
    MARKS.with(|m| *m.borrow_mut().entry(pane.0).or_default() += 1);
}

/// The marks of pane `pane` so far.
fn marks(pane: PaneId) -> u64 {
    MARKS.with(|m| m.borrow().get(&pane.0).copied().unwrap_or(0))
}

/// One step the app performs for the probe.
pub(crate) enum Act {
    /// Split the first window's focused pane to the right, then focus the first pane again.
    Split,
    /// Schedule the key ([`schedule_key`]).
    Key,
    /// The report is printed: end the run.
    Exit,
}

#[derive(Clone, Copy)]
enum Phase {
    Warm,
    Settling,
    Keyed,
    Done,
}

pub(crate) struct Probe {
    phase: Phase,
    /// When the current phase began (in `Keyed`: the last look for the report).
    since: Instant,
    /// The pane that had the focus before the split: it gets the key.
    first: Option<PaneId>,
}

impl Probe {
    /// The probe of `INKTERM_KEY_E2E`, when it is set. An unknown scenario is an error of the
    /// run (exit 2).
    pub(crate) fn from_env(now: Instant) -> Option<Self> {
        let scenario = std::env::var(ENV).ok()?;
        if scenario != "split" {
            eprintln!("key e2e: error=unknown-scenario");
            std::process::exit(2);
        }
        Some(Self {
            phase: Phase::Warm,
            since: now,
            first: None,
        })
    }

    /// The step due at `now`.
    pub(crate) fn poll(&mut self, now: Instant) -> Option<Act> {
        let waited = now.duration_since(self.since);
        match self.phase {
            Phase::Warm if waited >= WARM => {
                self.phase = Phase::Settling;
                self.since = now;
                Some(Act::Split)
            }
            Phase::Settling if waited >= SETTLE => {
                self.phase = Phase::Keyed;
                self.since = now;
                Some(Act::Key)
            }
            Phase::Keyed if waited >= LINGER => {
                self.since = now;
                if REPORTED.with(Cell::get) {
                    self.phase = Phase::Done;
                    Some(Act::Exit)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// When the event loop must wake for the probe.
    pub(crate) fn next_due(&self) -> Option<Instant> {
        match self.phase {
            Phase::Warm => Some(self.since + WARM),
            Phase::Settling => Some(self.since + SETTLE),
            Phase::Keyed => Some(self.since + LINGER),
            Phase::Done => None,
        }
    }

    /// The pane that had the focus before the split (called with [`Act::Split`]).
    pub(crate) fn set_first(&mut self, id: PaneId) {
        self.first = Some(id);
    }

    /// The pane that gets the key.
    pub(crate) fn first(&self) -> Option<PaneId> {
        self.first
    }
}

/// A key event of `a` for `window`.
fn key_event(window: &NSWindow, kind: NSEventType) -> Option<Retained<NSEvent>> {
    let text = NSString::from_str("a");
    let none: Option<&AnyObject> = None;
    // SAFETY: the documented NSEvent factory with plain arguments, on the main thread.
    unsafe {
        msg_send![class!(NSEvent),
            keyEventWithType: kind,
            location: NSPoint::new(0.0, 0.0),
            modifierFlags: NSEventModifierFlags::empty(),
            timestamp: super::latency_e2e::now_ns() as f64 / 1e9,
            windowNumber: window.windowNumber(),
            context: none,
            characters: &*text,
            charactersIgnoringModifiers: &*text,
            isARepeat: false,
            keyCode: KEY_A]
    }
}

/// Types one `a` into `window` from an `NSTimer` callback [`KEY_DELAY_S`] from now and prints
/// how many snapshot marks the focused pane `focused` and the other pane `other` got across it:
/// the counts are read right before `keyDown:` and right after `keyUp:`, which both run the
/// app's key handling synchronously.
pub(crate) fn schedule_key(window: Retained<NSWindow>, focused: PaneId, other: PaneId) {
    let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
        let before = (marks(focused), marks(other));
        if let Some(view) = window.contentView() {
            if let Some(down) = key_event(&window, NSEventType::KeyDown) {
                // SAFETY: `keyDown:` takes one NSEvent; main thread, the view is alive.
                let _: () = unsafe { msg_send![&*view, keyDown: &*down] };
            }
            if let Some(up) = key_event(&window, NSEventType::KeyUp) {
                // SAFETY: as above for `keyUp:`.
                let _: () = unsafe { msg_send![&*view, keyUp: &*up] };
            }
        }
        let after = (marks(focused), marks(other));
        eprintln!(
            "key e2e: focused_marks={} other_marks={}",
            after.0.saturating_sub(before.0),
            after.1.saturating_sub(before.1)
        );
        REPORTED.with(|r| r.set(true));
    });
    // SAFETY: the block is only run by the main run loop, the thread that created it; a
    // one-shot timer is retained by the run loop.
    let _timer = unsafe {
        NSTimer::scheduledTimerWithTimeInterval_repeats_block(KEY_DELAY_S, false, &block)
    };
}
