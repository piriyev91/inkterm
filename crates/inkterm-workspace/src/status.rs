//! Per-pane status (FR-SB-7, D279..D281, D294): a state machine fed with plain events.
//!
//! The tracker never guesses: a pane shows a running command only after `CommandRunning`, a
//! result only after a qualifying `CommandFinished`. Times arrive as [`Duration`] values.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::ids::PaneRef;

/// Exit statuses that mean "no result" (D198): 130 (Ctrl+C), 146 and 148.
pub const NO_RESULT_STATUSES: [i32; 3] = [130, 146, 148];

/// An event of one pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// `true` on OSC 133 `C`; `false` on the end of the command (`D`, or an `A` that clears a
    /// pending `C`). Sent whether or not prompt marks are shown (D294).
    CommandRunning {
        /// Whether a command is running.
        running: bool,
    },
    /// OSC 133 `D`. `ran` is the qualifying-`D` flag of D197; `status` is the exit status.
    CommandFinished {
        /// Whether this `D` closes a command that ran.
        ran: bool,
        /// The exit status, when the shell sent one.
        status: Option<i32>,
    },
    /// The terminal rang the bell.
    Bell,
    /// Output arrived.
    Output,
    /// The child process exited.
    ChildExit,
}

/// A status mark. Priority (FR-SB-7, D279): bell > running > failed > ok.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// Attention: a bell while the pane was unseen.
    Bell,
    /// A command is running.
    Running,
    /// The last command failed with this exit status.
    Failed(i32),
    /// The last command succeeded.
    Ok,
}

impl Mark {
    /// The rank used to pick the mark of a row (higher wins).
    #[must_use]
    pub const fn priority(self) -> u8 {
        match self {
            Self::Bell => 4,
            Self::Running => 3,
            Self::Failed(_) => 2,
            Self::Ok => 1,
        }
    }
}

/// The status of one pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PaneStatus {
    running_since: Option<Duration>,
    /// The last result: [`Mark::Ok`] or [`Mark::Failed`]. Cleared by the next command.
    result: Option<Mark>,
    result_unseen: bool,
    bell_unseen: bool,
    output_unseen: bool,
}

impl PaneStatus {
    /// When the running command started, if one runs.
    #[must_use]
    pub fn running_since(&self) -> Option<Duration> {
        self.running_since
    }

    /// The last result, [`Mark::Ok`] or [`Mark::Failed`].
    #[must_use]
    pub fn result(&self) -> Option<Mark> {
        self.result
    }

    /// Whether the last result arrived while the pane was unseen.
    #[must_use]
    pub fn result_unseen(&self) -> bool {
        self.result_unseen
    }

    /// Whether a bell arrived while the pane was unseen.
    #[must_use]
    pub fn bell_unseen(&self) -> bool {
        self.bell_unseen
    }

    /// Whether output arrived while the pane was unseen.
    #[must_use]
    pub fn output_unseen(&self) -> bool {
        self.output_unseen
    }

    /// The left mark of the pane row: bell, then running, then the last result.
    #[must_use]
    pub fn mark(&self) -> Option<Mark> {
        if self.bell_unseen {
            Some(Mark::Bell)
        } else if self.running_since.is_some() {
            Some(Mark::Running)
        } else {
            self.result
        }
    }

    /// Applies one event; `seen` as in [`StatusTracker::apply`]. Public for the session server,
    /// which keeps one status per pane without a tracker (D-SS-11).
    pub fn apply(&mut self, event: Event, now: Duration, seen: bool) {
        match event {
            Event::CommandRunning { running: true } if self.running_since.is_some() => {
                // Already running: the start time and the result state stay as they are (D280).
            }
            Event::CommandRunning { running: true } => {
                self.running_since = Some(now);
                self.result = None;
                self.result_unseen = false;
            }
            Event::CommandRunning { running: false } | Event::ChildExit => {
                self.running_since = None;
            }
            Event::CommandFinished { ran: false, .. } => {}
            Event::CommandFinished { ran: true, status } => {
                self.running_since = None;
                self.result = match status {
                    Some(0) => Some(Mark::Ok),
                    Some(code) if !NO_RESULT_STATUSES.contains(&code) => Some(Mark::Failed(code)),
                    _ => None,
                };
                self.result_unseen = self.result.is_some() && !seen;
            }
            Event::Bell => {
                if !seen {
                    self.bell_unseen = true;
                }
            }
            Event::Output => {
                if !seen {
                    self.output_unseen = true;
                }
            }
        }
    }

    /// Clears the bell, output and unseen-result flags.
    pub fn mark_seen(&mut self) {
        self.bell_unseen = false;
        self.output_unseen = false;
        self.result_unseen = false;
    }
}

/// The wire and file form of a [`PaneStatus`] (session server, D-SS-11): the running start is
/// carried as an age, since the two processes have different clock origins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StatusSnapshot {
    /// How long the running command has run, in milliseconds; absent when none runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_for_ms: Option<u64>,
    /// The last result: 0 for success, else the failed exit status; absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<i32>,
    /// The last result arrived while unseen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub result_unseen: bool,
    /// A bell arrived while unseen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bell_unseen: bool,
    /// Output arrived while unseen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub output_unseen: bool,
}

impl PaneStatus {
    /// The snapshot of this status at `now` (the caller's clock origin).
    #[must_use]
    pub fn snapshot(&self, now: Duration) -> StatusSnapshot {
        StatusSnapshot {
            running_for_ms: self.running_since.map(|since| {
                u64::try_from(now.saturating_sub(since).as_millis()).unwrap_or(u64::MAX)
            }),
            result: match self.result {
                Some(Mark::Ok) => Some(0),
                Some(Mark::Failed(code)) => Some(code),
                _ => None,
            },
            result_unseen: self.result_unseen,
            bell_unseen: self.bell_unseen,
            output_unseen: self.output_unseen,
        }
    }

    /// Rebuilds a status from a snapshot taken by another process, at `now` on this caller's
    /// clock origin. A result of 0 is success; a status in [`NO_RESULT_STATUSES`] is no result.
    #[must_use]
    pub fn from_snapshot(snap: StatusSnapshot, now: Duration) -> Self {
        let result = match snap.result {
            Some(0) => Some(Mark::Ok),
            Some(code) if !NO_RESULT_STATUSES.contains(&code) => Some(Mark::Failed(code)),
            _ => None,
        };
        Self {
            running_since: snap
                .running_for_ms
                .map(|ms| now.saturating_sub(Duration::from_millis(ms))),
            result,
            result_unseen: snap.result_unseen && result.is_some(),
            bell_unseen: snap.bell_unseen,
            output_unseen: snap.output_unseen,
        }
    }
}

/// The aggregate of the panes below a tab or space row (FR-SB-7, D279).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Aggregate {
    /// The highest-priority mark. Results count only while unseen.
    pub mark: Option<Mark>,
    /// Whether any pane below has unseen output.
    pub unseen: bool,
}

/// Aggregates pane statuses: the highest mark wins, results count only while unseen.
#[must_use]
pub fn aggregate(statuses: impl IntoIterator<Item = PaneStatus>) -> Aggregate {
    let mut out = Aggregate::default();
    for status in statuses {
        out.unseen |= status.output_unseen;
        let candidates = [
            status.bell_unseen.then_some(Mark::Bell),
            status.running_since.map(|_| Mark::Running),
            status.result.filter(|_| status.result_unseen),
        ];
        for mark in candidates.into_iter().flatten() {
            if out
                .mark
                .is_none_or(|current| mark.priority() > current.priority())
            {
                out.mark = Some(mark);
            }
        }
    }
    out
}

/// Elapsed text (D280): `5s`, `59s`, `1m`, `59m`, `1h05`, `23h59`, then whole hours (`25h`).
#[must_use]
pub fn format_elapsed(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h{:02}", secs / 3600, (secs % 3600) / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

/// The next moment at which [`format_elapsed`] changes its text (D280): every second for the
/// first minute, every minute up to 24 h, then every hour. Returned as an absolute time on the same origin as `since`.
#[must_use]
pub fn next_elapsed_change(since: Duration, now: Duration) -> Duration {
    let secs = now.saturating_sub(since).as_secs();
    // Every second in the first minute, every minute up to 24 h, then every hour (the text
    // of `format_elapsed` shows whole hours from 24 h on).
    let next = if secs < 60 {
        secs + 1
    } else if secs < 86_400 {
        (secs / 60 + 1) * 60
    } else {
        (secs / 3600 + 1) * 3600
    };
    since + Duration::from_secs(next)
}

/// The status of every pane of a window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusTracker {
    panes: BTreeMap<PaneRef, PaneStatus>,
}

impl StatusTracker {
    /// The status of a pane; a pane never seen has the default (no mark).
    #[must_use]
    pub fn pane(&self, pane: PaneRef) -> PaneStatus {
        self.panes.get(&pane).copied().unwrap_or_default()
    }

    /// Applies an event. `seen` says whether the pane is shown in a key, visible window
    /// (FR-SB-7, D281). `now` is the event's time on the caller's origin.
    pub fn apply(&mut self, pane: PaneRef, event: Event, now: Duration, seen: bool) {
        let before = self.pane(pane);
        let mut status = before;
        status.apply(event, now, seen);
        // An event that changes nothing adds no entry: an absent pane reads as the default, so
        // the tracker's state (and `Sidebar::apply`'s changed flag) stays the same.
        if status != before {
            self.panes.insert(pane, status);
        }
    }

    /// Marks a pane seen: clears its bell, output and unseen-result flags. A pane without a
    /// status entry is left alone.
    pub fn mark_seen(&mut self, pane: PaneRef) {
        if let Some(status) = self.panes.get_mut(&pane) {
            status.mark_seen();
        }
    }

    /// Drops the status of every pane for which `keep` returns `false`.
    pub fn retain(&mut self, mut keep: impl FnMut(PaneRef) -> bool) {
        self.panes.retain(|pane, _| keep(*pane));
    }

    /// Sets the status of a pane that moved in with its tab from another window (B-009, D-SB-l).
    /// A default status adds no entry, as in [`Self::apply`].
    pub(crate) fn set(&mut self, pane: PaneRef, status: PaneStatus) {
        if status == PaneStatus::default() {
            self.panes.remove(&pane);
        } else {
            self.panes.insert(pane, status);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_round_trips_across_clock_origins() {
        let mut s = PaneStatus::default();
        s.apply(
            Event::CommandRunning { running: true },
            Duration::from_secs(10),
            false,
        );
        s.apply(Event::Bell, Duration::from_secs(11), false);
        let snap = s.snapshot(Duration::from_secs(15));
        assert_eq!(snap.running_for_ms, Some(5000));
        // Another process whose clock reads 100 s now: the command started at 95 s.
        let back = PaneStatus::from_snapshot(snap, Duration::from_secs(100));
        assert_eq!(back.running_since(), Some(Duration::from_secs(95)));
        assert!(back.bell_unseen());
        assert_eq!(back.mark(), Some(Mark::Bell));

        let mut f = PaneStatus::default();
        f.apply(
            Event::CommandFinished {
                ran: true,
                status: Some(2),
            },
            Duration::ZERO,
            false,
        );
        let snap = f.snapshot(Duration::ZERO);
        assert_eq!((snap.result, snap.result_unseen), (Some(2), true));
        let json = serde_json::to_string(&snap).unwrap();
        assert_eq!(json, r#"{"result":2,"result_unseen":true}"#);
        assert_eq!(PaneStatus::from_snapshot(snap, Duration::ZERO), f);
        assert_eq!(
            serde_json::to_string(&StatusSnapshot::default()).unwrap(),
            "{}"
        );
    }

    #[test]
    fn elapsed_text_matches_the_spec_examples() {
        let at = |secs: u64| format_elapsed(Duration::from_secs(secs));
        assert_eq!(at(5), "5s");
        assert_eq!(at(59), "59s");
        assert_eq!(at(60), "1m");
        assert_eq!(at(59 * 60), "59m");
        assert_eq!(at(3600 + 5 * 60), "1h05");
        assert_eq!(at(25 * 3600), "25h");
    }
}
