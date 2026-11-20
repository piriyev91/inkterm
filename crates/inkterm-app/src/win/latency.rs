//! Key latency probe (SPEC 9, D105, D113): the application's own timestamps of a real key
//! press and of the frame that shows its echo, appended to the file named by
//! `INKTERM_LATENCY_LOG`. Nothing is synthesised: the owner types in a live window against
//! `echo-loop`, and `tests/tools/latency-summary.py` summarises the file (p50 / p95 / p99).
//!
//! Matching rule: a key press is stamped when the key event is received (entry of
//! `Win::key`) and the key is written to the PTY. The first pane snapshot taken after that
//! write that carries damage is taken to hold the echo (`echo-loop` writes nothing else); the
//! key is closed when the frame built from that snapshot has been submitted for present.
//! Without the variable no probe exists and the key path does no extra work.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::time::Instant;

/// Environment variable naming the log file.
pub(crate) const ENV: &str = "INKTERM_LATENCY_LOG";

/// Keys held while waiting for their echo; the oldest is dropped past this.
const MAX_PENDING: usize = 64;

#[derive(Debug)]
pub(crate) struct Probe {
    file: File,
    /// Keys written to the PTY, not yet covered by a snapshot with damage.
    pending: VecDeque<Instant>,
    /// Keys covered by a snapshot, waiting for the frame that presents it.
    drawn: Vec<Instant>,
}

impl Probe {
    /// `Some` when `INKTERM_LATENCY_LOG` names a file that can be opened (created `0600`).
    pub(crate) fn from_env() -> Option<Self> {
        let path = std::env::var_os(ENV)?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| tracing::warn!("{ENV}: cannot open the log: {e}"))
            .ok()?;
        tracing::info!("key latency log enabled");
        Some(Self::new(file))
    }

    fn new(file: File) -> Self {
        Self {
            file,
            pending: VecDeque::new(),
            drawn: Vec::new(),
        }
    }

    /// A key press (received at `at`) was written to the PTY.
    pub(crate) fn key(&mut self, at: Instant) {
        if self.pending.len() >= MAX_PENDING {
            self.pending.pop_front();
        }
        self.pending.push_back(at);
    }

    /// A snapshot with damage was taken: it holds the echo of every key written so far.
    pub(crate) fn snapshot(&mut self) {
        for at in self.pending.drain(..) {
            if self.drawn.len() >= MAX_PENDING {
                self.drawn.remove(0);
            }
            self.drawn.push(at);
        }
    }

    /// A frame was submitted for present at `now`: close the keys its snapshot covered.
    pub(crate) fn presented(&mut self, now: Instant) {
        for at in self.drawn.drain(..) {
            let us = now.saturating_duration_since(at).as_micros();
            let _ = writeln!(self.file, "key_to_present_us {us}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_key_closes_at_the_present_after_its_snapshot() {
        let tmp = tempfile::Builder::new()
            .prefix("ik-latency-")
            .suffix(".log")
            .tempfile()
            .unwrap();
        let path = tmp.path().to_path_buf();
        let file = File::create(&path).unwrap();
        let mut p = Probe::new(file);
        let t0 = Instant::now();
        p.key(t0);
        // A present before any snapshot with damage closes nothing.
        p.presented(t0 + Duration::from_millis(1));
        p.snapshot();
        // A key written after the snapshot waits for the next one.
        p.key(t0 + Duration::from_millis(2));
        p.presented(t0 + Duration::from_millis(5));
        p.presented(t0 + Duration::from_millis(9));
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "key_to_present_us 5000\n");
    }
}
