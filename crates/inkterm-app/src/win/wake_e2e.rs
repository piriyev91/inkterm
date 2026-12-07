//! Wake probe (refactor step 3, `docs/specs/refactor-step3.md` 4.1; `e2e-hooks` only).
//!
//! With `INKTERM_WAKE_E2E=two-windows` in a `--bench-hidden` run the app opens a second window,
//! lets both settle, types a loop of 100 `echo` lines into the first window's shell and counts
//! for [`SPAN`], per window, the pane wakeups the window was served (`Win::on_pane_wakeup`
//! calls) and its `RedrawRequested` events. It then prints one `wake e2e:` line per window and a
//! summary line to stderr and ends the run. The app drives the steps (`App::wake_poll`); this
//! module keeps the schedule, the counters and the report.

use std::collections::HashMap;
use std::time::{Duration, Instant};
use winit::window::WindowId;

/// Environment variable: the scenario name (only `two-windows`).
pub(crate) const ENV: &str = "INKTERM_WAKE_E2E";

/// The second window is asked for this long after the probe is created.
const WARM: Duration = Duration::from_millis(1500);
/// Both windows exist for this long before the counters start.
const SETTLE: Duration = Duration::from_millis(3000);
/// The counted span.
const SPAN: Duration = Duration::from_millis(5000);

/// Typed into the busy window's shell at the start of the span: 100 lines, 10 ms apart.
pub(crate) const INPUT: &[u8] =
    b"i=0; while [ $i -lt 100 ]; do echo wake-$i; sleep 0.01; i=$((i+1)); done\r";

/// One step the app performs for the probe.
pub(crate) enum Act {
    /// Ask for the second window.
    OpenWindow,
    /// The span starts: the counters are zeroed and [`INPUT`] is typed.
    Start,
    /// The span ended: print the report and leave.
    Report,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Warm,
    Opening,
    Settling,
    Measuring,
    Done,
}

#[derive(Default, Clone, Copy)]
struct Counts {
    wakes: u64,
    redraws: u64,
    frames_at_start: u64,
}

pub(crate) struct Probe {
    phase: Phase,
    /// When the current phase began.
    since: Instant,
    /// The window that gets [`INPUT`]: the only window when the second one was asked for.
    busy: Option<WindowId>,
    counts: HashMap<WindowId, Counts>,
    /// `UserEvent::Wakeup` events handled in the span.
    events: u64,
}

impl Probe {
    /// The probe of `INKTERM_WAKE_E2E`, when it is set. An unknown scenario is an error of the
    /// run (exit 2).
    pub(crate) fn from_env(now: Instant) -> Option<Self> {
        let scenario = std::env::var(ENV).ok()?;
        if scenario != "two-windows" {
            eprintln!("wake e2e: error=unknown-scenario");
            std::process::exit(2);
        }
        Some(Self {
            phase: Phase::Warm,
            since: now,
            busy: None,
            counts: HashMap::new(),
            events: 0,
        })
    }

    /// The step due at `now`; `windows` is the number of open windows.
    pub(crate) fn poll(&mut self, now: Instant, windows: usize) -> Option<Act> {
        let waited = now.duration_since(self.since);
        match self.phase {
            Phase::Warm if waited >= WARM => {
                self.phase = Phase::Opening;
                Some(Act::OpenWindow)
            }
            Phase::Opening if windows == 2 => {
                self.phase = Phase::Settling;
                self.since = now;
                None
            }
            Phase::Settling if waited >= SETTLE => {
                self.phase = Phase::Measuring;
                self.since = now;
                Some(Act::Start)
            }
            Phase::Measuring if waited >= SPAN => {
                self.phase = Phase::Done;
                Some(Act::Report)
            }
            _ => None,
        }
    }

    /// When the event loop must wake for the probe.
    pub(crate) fn next_due(&self) -> Option<Instant> {
        match self.phase {
            Phase::Warm => Some(self.since + WARM),
            Phase::Settling => Some(self.since + SETTLE),
            Phase::Measuring => Some(self.since + SPAN),
            Phase::Opening | Phase::Done => None,
        }
    }

    /// The window that will get the input (called with [`Act::OpenWindow`]).
    pub(crate) fn set_busy(&mut self, id: Option<WindowId>) {
        self.busy = id;
    }

    /// The window that gets the input.
    pub(crate) fn busy(&self) -> Option<WindowId> {
        self.busy
    }

    /// Zeroes the counters; `frames` is every window with its frame count now.
    pub(crate) fn start(&mut self, frames: impl IntoIterator<Item = (WindowId, u64)>) {
        self.events = 0;
        self.counts = frames
            .into_iter()
            .map(|(id, frames_at_start)| {
                (
                    id,
                    Counts {
                        frames_at_start,
                        ..Counts::default()
                    },
                )
            })
            .collect();
    }

    /// A `UserEvent::Wakeup` was handled.
    pub(crate) fn note_event(&mut self) {
        if self.phase == Phase::Measuring {
            self.events += 1;
        }
    }

    /// `Win::on_pane_wakeup` ran on window `id`.
    pub(crate) fn note_wake(&mut self, id: WindowId) {
        if self.phase == Phase::Measuring {
            self.counts.entry(id).or_default().wakes += 1;
        }
    }

    /// Window `id` got a `RedrawRequested`.
    pub(crate) fn note_redraw(&mut self, id: WindowId) {
        if self.phase == Phase::Measuring {
            self.counts.entry(id).or_default().redraws += 1;
        }
    }

    /// The report line of window `id`, whose frame count is `frames` now.
    pub(crate) fn line(&self, id: WindowId, frames: u64) -> String {
        let c = self.counts.get(&id).copied().unwrap_or_default();
        let role = if self.busy == Some(id) {
            "busy"
        } else {
            "idle"
        };
        format!(
            "wake e2e: window={role} wakes={} redraws={} frames={}",
            c.wakes,
            c.redraws,
            frames.saturating_sub(c.frames_at_start)
        )
    }

    /// The last report line.
    pub(crate) fn summary(&self, windows: usize) -> String {
        format!("wake e2e: done events={} windows={windows}", self.events)
    }
}
