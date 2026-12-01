//! Hidden key-latency driver (refactor step 0, `docs/specs/refactor-step0.md` part B).
//!
//! With `INKTERM_LATENCY_E2E=<n>` (1..=20000), `INKTERM_LATENCY_LOG` naming a file and
//! `--bench-hidden`, the first window gets a driver that types `50 + n` letters into itself
//! through the real input path and the existing latency probe (`latency.rs`) stamps each one
//! from the synthetic key-down to the end of the GPU work of the frame holding its echo
//! (`key_to_gpu_done`; never called present or photon, see D-R0-9).
//!
//! The key goes in as `keyDown:` / `keyUp:` on the window's content view, from an `NSTimer`
//! callback (outside any winit handler): `NSWindow::sendEvent` does not reach the view of a
//! hidden window (spike S-1a, spec section 11). Everything here runs on the main thread, and
//! the file exists only with the `e2e-hooks` feature.

use std::cell::{Cell, RefCell};
use std::fs::OpenOptions;
use std::io::Write as _;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, class, msg_send};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSWindow};
use objc2_foundation::{
    NSActivityOptions, NSObjectProtocol, NSPoint, NSProcessInfo, NSString, NSTimer,
};

use super::Win;

/// Environment variable: the number of measured keys.
pub(crate) const ENV: &str = "INKTERM_LATENCY_E2E";

/// Keys typed before the measured ones; counted as closed, never logged.
pub(crate) const WARMUP: u64 = 50;

/// A key not closed within this long is lost.
const TIMEOUT_NS: u64 = 500_000_000;

/// Fixed part of the gap between a close and the next key.
const GAP_MS: f64 = 40.0;

/// Jitter range: one 60 Hz offscreen frame.
const JITTER_MS: f64 = 16.667;

/// Poll period for "ready" and for the close of the key in flight.
const POLL_S: f64 = 0.005;

const SEED: u32 = 0x1A7E_0C0D;

/// State shared by the driver, the probe and `Win::note_snapshot` (main thread only; deleted
/// with the hook in a later step).
struct Shared {
    /// `echo-loop` printed its banner.
    ready: Cell<bool>,
    /// The key in flight: (sequence id from 1, post stamp in ns). Taken by the probe.
    posted: Cell<Option<(u64, u64)>>,
    /// Highest sequence id the probe closed.
    closed_seq: Cell<u64>,
    /// Highest sequence id given up on: the probe drops entries up to and including it.
    timed_out: Cell<Option<u64>>,
    /// The driver was created (first window only).
    started: Cell<bool>,
}

thread_local! {
    static SHARED: Shared = const {
        Shared {
            ready: Cell::new(false),
            posted: Cell::new(None),
            closed_seq: Cell::new(0),
            timed_out: Cell::new(None),
            started: Cell::new(false),
        }
    };
}

/// Nanoseconds on `CLOCK_UPTIME_RAW` (D-R0-10): the one clock of every stamp.
pub(crate) fn now_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid, writable timespec and the clock id is a constant.
    unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &raw mut ts) };
    (ts.tv_sec as u64) * 1_000_000_000 + ts.tv_nsec as u64
}

/// `Win::note_snapshot`: the pane printed its first text.
pub(crate) fn set_ready() {
    SHARED.with(|s| s.ready.set(true));
}

/// Probe side: the key in flight, if the driver posted one and nobody took it yet.
pub(crate) fn take_posted() -> Option<(u64, u64)> {
    SHARED.with(|s| s.posted.take())
}

/// Probe side: sequence id `seq` was closed.
pub(crate) fn set_closed(seq: u64) {
    SHARED.with(|s| s.closed_seq.set(s.closed_seq.get().max(seq)));
}

/// Probe side: highest sequence id to drop from its lists (consumed once).
pub(crate) fn take_timed_out() -> Option<u64> {
    SHARED.with(|s| s.timed_out.take())
}

/// ANSI virtual key code of a letter `a..=z` (D-R0-13).
fn key_code(letter: u8) -> u16 {
    const CODES: [u16; 26] = [
        0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16,
        6,
    ];
    CODES[usize::from(letter - b'a')]
}

enum Phase {
    /// Waiting for the pane's first output.
    Ready,
    /// Waiting for the close of `seq`, posted at `post` ns.
    Wait {
        seq: u64,
        post: u64,
    },
    Done,
}

struct Driver {
    window: Retained<NSWindow>,
    n: u64,
    phase: Phase,
    /// Sequence ids sent so far.
    sent: u64,
    lost: u64,
    rng: u32,
    log: std::fs::File,
    /// App Nap guard (D-R0-28), held for the life of the process.
    _activity: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Driver {
    fn next_gap_s(&mut self) -> f64 {
        // xorshift32
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (GAP_MS + f64::from(x) / f64::from(u32::MAX) * JITTER_MS) / 1000.0
    }

    fn event(&self, kind: NSEventType, letter: u8, stamp_ns: u64) -> Option<Retained<NSEvent>> {
        let text = NSString::from_str(&char::from(letter).to_string());
        let none: Option<&AnyObject> = None;
        // SAFETY: the documented NSEvent factory with plain arguments, on the main thread.
        unsafe {
            msg_send![class!(NSEvent),
                keyEventWithType: kind,
                location: NSPoint::new(0.0, 0.0),
                modifierFlags: NSEventModifierFlags::empty(),
                timestamp: stamp_ns as f64 / 1e9,
                windowNumber: self.window.windowNumber(),
                context: none,
                characters: &*text,
                charactersIgnoringModifiers: &*text,
                isARepeat: false,
                keyCode: key_code(letter)]
        }
    }

    /// Types the next letter; returns the seconds until the next step.
    fn post_key(&mut self) -> f64 {
        self.sent += 1;
        let seq = self.sent;
        let letter = b'a' + ((seq - 1) % 26) as u8;
        let post = now_ns();
        SHARED.with(|s| s.posted.set(Some((seq, post))));
        if let Some(view) = self.window.contentView() {
            if let Some(down) = self.event(NSEventType::KeyDown, letter, post) {
                // SAFETY: `keyDown:` takes one NSEvent; main thread, the view is alive.
                let _: () = unsafe { msg_send![&*view, keyDown: &*down] };
            }
            if let Some(up) = self.event(NSEventType::KeyUp, letter, now_ns()) {
                // SAFETY: as above for `keyUp:`.
                let _: () = unsafe { msg_send![&*view, keyUp: &*up] };
            }
        }
        self.phase = Phase::Wait { seq, post };
        POLL_S
    }

    fn finish(&mut self) -> f64 {
        self.phase = Phase::Done;
        let line = format!("latency_e2e_done n={} lost={}", self.n, self.lost);
        let _ = writeln!(self.log, "{line}");
        eprintln!("{line}");
        // The app keeps running until `--exit-after`; the timer chain ends here.
        -1.0
    }

    /// One timer step; returns the delay of the next one, or a negative number to stop.
    fn step(&mut self) -> f64 {
        match self.phase {
            Phase::Ready => {
                if SHARED.with(|s| s.ready.get()) {
                    self.post_key()
                } else {
                    0.05
                }
            }
            Phase::Wait { seq, post } => {
                let closed = SHARED.with(|s| s.closed_seq.get()) >= seq;
                let late = now_ns().saturating_sub(post) > TIMEOUT_NS;
                if closed || late {
                    if late && !closed {
                        SHARED.with(|s| s.timed_out.set(Some(seq)));
                        if seq > WARMUP {
                            self.lost += 1;
                        }
                    }
                    if self.sent >= WARMUP + self.n {
                        self.finish()
                    } else {
                        self.phase = Phase::Ready;
                        // Wait the gap, then the next key (ready is set already).
                        self.next_gap_s()
                    }
                } else {
                    POLL_S
                }
            }
            Phase::Done => -1.0,
        }
    }
}

fn schedule(driver: &Rc<RefCell<Driver>>, delay_s: f64) {
    let d = Rc::clone(driver);
    let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
        let next = d.borrow_mut().step();
        if next >= 0.0 {
            schedule(&d, next);
        }
    });
    // SAFETY: the block is only run by the main run loop, the thread that created it (the
    // driver is never sent to another thread); a one-shot timer is retained by the run loop.
    let _timer =
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(delay_s, false, &block) };
}

/// Creates the driver for the first window when the environment asks for it.
pub(crate) fn start(win: &Win, hidden: bool) {
    let Some(raw) = std::env::var_os(ENV) else {
        return;
    };
    let n = match raw.to_str().and_then(|s| s.parse::<u64>().ok()) {
        Some(n) if (1..=20_000).contains(&n) => n,
        _ => {
            tracing::warn!("{ENV}: expected a number from 1 to 20000; no driver");
            return;
        }
    };
    if win.latency.is_none() {
        tracing::warn!(
            "{ENV}: needs {} naming a writable file; no driver",
            super::latency::ENV
        );
        return;
    }
    if !hidden {
        tracing::warn!("{ENV}: needs --bench-hidden; no driver");
        return;
    }
    if SHARED.with(|s| s.started.replace(true)) {
        return;
    }
    let (Some(_mtm), Some(window), Some(path)) = (
        MainThreadMarker::new(),
        crate::hotkey_panel::ns_window(&win.window),
        std::env::var_os(super::latency::ENV),
    ) else {
        tracing::warn!("{ENV}: no NSWindow or not on the main thread; no driver");
        return;
    };
    let Ok(log) = OpenOptions::new().append(true).open(&path) else {
        tracing::warn!("{ENV}: cannot open the latency log; no driver");
        return;
    };
    let reason = NSString::from_str("inkterm key-latency harness");
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical,
        &reason,
    );
    tracing::info!(n, "key latency driver armed");
    let driver = Rc::new(RefCell::new(Driver {
        window,
        n,
        phase: Phase::Ready,
        sent: 0,
        lost: 0,
        rng: SEED,
        log,
        _activity: activity,
    }));
    schedule(&driver, 0.05);
}
