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

/// Stamps (ns, `CLOCK_UPTIME_RAW`) of one key typed by the hidden harness (`latency_e2e.rs`).
#[cfg(feature = "e2e-hooks")]
#[derive(Debug, Clone, Copy)]
struct E2e {
    seq: u64,
    post: u64,
    recv: u64,
    write: u64,
    snap: u64,
}

#[derive(Debug)]
pub(crate) struct Probe {
    file: File,
    /// Keys written to the PTY, not yet covered by a snapshot with damage.
    pending: VecDeque<Instant>,
    /// Keys covered by a snapshot, waiting for the frame that presents it.
    drawn: Vec<Instant>,
    /// Harness keys, in step with `pending` / `drawn`.
    #[cfg(feature = "e2e-hooks")]
    e2e_pending: VecDeque<E2e>,
    #[cfg(feature = "e2e-hooks")]
    e2e_drawn: Vec<E2e>,
    /// Stamps of the offscreen frame being drawn (`submit`, `gpu`), taken at `presented`.
    #[cfg(feature = "e2e-hooks")]
    frame: (Option<u64>, Option<u64>),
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
            #[cfg(feature = "e2e-hooks")]
            e2e_pending: VecDeque::new(),
            #[cfg(feature = "e2e-hooks")]
            e2e_drawn: Vec::new(),
            #[cfg(feature = "e2e-hooks")]
            frame: (None, None),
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
        #[cfg(feature = "e2e-hooks")]
        self.e2e_snapshot();
        for at in self.pending.drain(..) {
            if self.drawn.len() >= MAX_PENDING {
                self.drawn.remove(0);
            }
            self.drawn.push(at);
        }
    }

    /// A frame was submitted for present at `now`: close the keys its snapshot covered.
    pub(crate) fn presented(&mut self, now: Instant) {
        #[cfg(feature = "e2e-hooks")]
        self.e2e_presented();
        for at in self.drawn.drain(..) {
            let us = now.saturating_duration_since(at).as_micros();
            let _ = writeln!(self.file, "key_to_present_us {us}");
        }
    }
}

#[cfg(feature = "e2e-hooks")]
impl Probe {
    /// Drops the keys the driver gave up on, so a late echo never closes them or a later key.
    fn e2e_drop_timed_out(&mut self) {
        if let Some(upto) = super::latency_e2e::take_timed_out() {
            self.e2e_pending.retain(|k| k.seq > upto);
            self.e2e_drawn.retain(|k| k.seq > upto);
        }
    }

    /// A harness key was written to the PTY (`recv` at `Win::key` entry, `write` just after).
    pub(crate) fn key_e2e(&mut self, recv: u64, write: u64) {
        self.e2e_drop_timed_out();
        let Some((seq, post)) = super::latency_e2e::take_posted() else {
            return;
        };
        if self.e2e_pending.len() >= MAX_PENDING {
            self.e2e_pending.pop_front();
        }
        self.e2e_pending.push_back(E2e {
            seq,
            post,
            recv,
            write,
            snap: 0,
        });
    }

    fn e2e_snapshot(&mut self) {
        self.e2e_drop_timed_out();
        let snap = super::latency_e2e::now_ns();
        for mut k in self.e2e_pending.drain(..) {
            k.snap = snap;
            if self.e2e_drawn.len() >= MAX_PENDING {
                self.e2e_drawn.remove(0);
            }
            self.e2e_drawn.push(k);
        }
    }

    /// The offscreen frame was submitted (`submit`) and its GPU work finished (`gpu`).
    pub(crate) fn frame_done(&mut self, submit: u64, gpu: u64) {
        self.frame = (Some(submit), Some(gpu));
    }

    fn e2e_presented(&mut self) {
        self.e2e_drop_timed_out();
        let (Some(submit), Some(gpu)) = std::mem::take(&mut self.frame) else {
            return;
        };
        for k in std::mem::take(&mut self.e2e_drawn) {
            if k.seq > super::latency_e2e::WARMUP {
                let us = |t: u64| t.saturating_sub(k.post) / 1000;
                let _ = writeln!(
                    self.file,
                    "key_e2e seq={} post_recv_us={} post_write_us={} post_snap_us={} \
                     post_submit_us={} post_gpu_us={}",
                    k.seq,
                    us(k.recv),
                    us(k.write),
                    us(k.snap),
                    us(submit),
                    us(gpu)
                );
            }
            super::latency_e2e::set_closed(k.seq);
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
