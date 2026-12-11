//! The PTY I/O thread of one pane (SPEC 5.3, 5.5): our own read loop over the core's `tty`.
//!
//! read PTY -> engine (pre-parser -> processor -> wrapper -> `Term`, under a fair mutex) ->
//! ordered write queue -> PTY. The lock is yielded at least every 64 KiB parsed or 2 ms.
//! Wakeups are coalesced; snapshot wakeups are held during synchronized output.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use alacritty_terminal::tty::{ChildEvent, EventedPty, EventedReadWrite, Pty};
use parking_lot::{FairMutex, Mutex};
use polling::{Event, Events, PollMode, Poller};

use crate::engine::{Engine, Output};
use crate::fall::FallControl;
use crate::types::TermEvent;

/// Bytes parsed per lock acquisition (SPEC 5.5).
pub(crate) const LOCK_CHUNK: usize = 64 * 1024;
/// Longest time the lock is held while parsing (SPEC 5.5).
pub(crate) const LOCK_TIME: Duration = Duration::from_millis(2);
/// Slice parsed between time checks.
const SLICE: usize = 4 * 1024;
/// Replies are dropped while this many reply bytes are queued (a program flooding queries
/// without reading the answers cannot grow memory). Queued input never counts here.
pub(crate) const REPLY_LIMIT: usize = 1 << 20;
/// Input beyond this many queued input bytes is refused (back-pressure for pastes).
pub(crate) const INPUT_LIMIT: usize = 16 << 20;
/// Longest time spent draining output after the child exited.
const DRAIN_LIMIT: Duration = Duration::from_secs(5);
/// Bytes read per wake before the write queue is serviced again.
const READ_BUDGET: usize = 1 << 20;

const PTY_KEY: usize = 0;
const CHILD_KEY: usize = 1;

/// Input was refused because the write queue is full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueFull;

impl std::fmt::Display for QueueFull {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PTY write queue is full")
    }
}

impl std::error::Error for QueueFull {}

/// The single ordered PTY write queue (input and every reply). Input and reply bytes are
/// counted separately, so a large paste can never cause a reply to be dropped.
#[derive(Debug, Default)]
pub(crate) struct WriteQueue {
    buf: VecDeque<u8>,
    /// Runs of queued bytes in order: (is reply, length).
    runs: VecDeque<(bool, usize)>,
    input_bytes: usize,
    reply_bytes: usize,
    pub(crate) dropped_replies: u64,
}

impl WriteQueue {
    fn push(&mut self, reply: bool, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.buf.extend(bytes);
        match self.runs.back_mut() {
            Some((kind, len)) if *kind == reply => *len += bytes.len(),
            _ => self.runs.push_back((reply, bytes.len())),
        }
        if reply {
            self.reply_bytes += bytes.len();
        } else {
            self.input_bytes += bytes.len();
        }
    }

    /// Accounts for `n` bytes written from the front.
    fn consumed(&mut self, mut n: usize) {
        self.buf.drain(..n);
        while n > 0 {
            let Some((reply, len)) = self.runs.front_mut() else {
                break;
            };
            let take = n.min(*len);
            *len -= take;
            n -= take;
            if *reply {
                self.reply_bytes -= take;
            } else {
                self.input_bytes -= take;
            }
            if *len == 0 {
                self.runs.pop_front();
            }
        }
    }

    pub(crate) fn push_input(&mut self, bytes: &[u8]) -> Result<(), QueueFull> {
        if self.input_bytes + bytes.len() > INPUT_LIMIT {
            return Err(QueueFull);
        }
        self.push(false, bytes);
        Ok(())
    }

    pub(crate) fn push_reply(&mut self, bytes: &[u8]) {
        if self.reply_bytes + bytes.len() > REPLY_LIMIT {
            self.dropped_replies += 1;
            return;
        }
        self.push(true, bytes);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Writes as much as `w` accepts without blocking. Returns `Err` on a fatal write error.
    pub(crate) fn flush_to<W: Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        while !self.buf.is_empty() {
            let (front, _) = self.buf.as_slices();
            match w.write(front) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => self.consumed(n),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    pub(crate) fn take_all(&mut self) -> Vec<u8> {
        let n = self.buf.len();
        let out = self.buf.iter().copied().collect();
        self.consumed(n);
        out
    }
}

/// Observer of what a pane parses (session server, D-SS-73 gap 4). Both methods run with the
/// pane lock (the engine mutex) held, so a caller that registers a subscriber inside
/// [`crate::Terminal::replay_with`] sees every byte exactly once: bytes the engine parsed
/// before the replay are in the image, bytes after it reach the tap. They must be quick and
/// never block, take the pane lock, or call back into the [`crate::Terminal`].
pub trait OutputTap: Send + Sync {
    /// `data` was just parsed by the engine, in stream order.
    fn bytes(&self, data: &[u8]);
    /// The engine was resized to `cols` x `rows` at this stream position; `digest` gives the
    /// grid digest there (D-SS-79, `None` on the alternate screen), computed only if called.
    fn resized(&self, cols: u16, rows: u16, digest: &dyn Fn() -> Option<u64>);
}

/// State shared between the pane thread and the owner.
pub(crate) struct Shared {
    pub(crate) engine: FairMutex<Engine>,
    /// Clear-fall switches and arming, readable without the engine lock.
    pub(crate) fall: Arc<FallControl>,
    pub(crate) writes: Mutex<WriteQueue>,
    pub(crate) events: Mutex<VecDeque<TermEvent>>,
    wake_pending: AtomicBool,
    wakeup: Box<dyn Fn() + Send + Sync>,
    pub(crate) shutdown: AtomicBool,
    pub(crate) alive: AtomicBool,
    /// Set once at construction (session server panes only).
    pub(crate) tap: Option<Arc<dyn OutputTap>>,
}

impl Shared {
    pub(crate) fn new(engine: Engine, wakeup: Box<dyn Fn() + Send + Sync>) -> Self {
        Self {
            fall: engine.fall_control(),
            engine: FairMutex::new(engine),
            writes: Mutex::new(WriteQueue::default()),
            events: Mutex::new(VecDeque::new()),
            wake_pending: AtomicBool::new(false),
            wakeup,
            shutdown: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            tap: None,
        }
    }

    /// Coalesced wakeup: the callback runs once until the owner acknowledges.
    pub(crate) fn wake(&self) {
        if !self.wake_pending.swap(true, Ordering::AcqRel) {
            (self.wakeup)();
        }
    }

    pub(crate) fn ack_wakeup(&self) {
        self.wake_pending.store(false, Ordering::Release);
    }

    /// Routes engine output: replies to the write queue, events to the event queue.
    pub(crate) fn route(&self, outputs: &mut Vec<Output>) -> bool {
        let mut had_event = false;
        if outputs.is_empty() {
            return false;
        }
        let mut writes = self.writes.lock();
        let mut events = self.events.lock();
        for output in outputs.drain(..) {
            match output {
                Output::Pty(bytes) => writes.push_reply(&bytes),
                Output::Event(event) => {
                    had_event = true;
                    events.push_back(event);
                }
            }
        }
        had_event
    }

    /// Parses one read chunk, yielding the lock every `LOCK_CHUNK` bytes or `LOCK_TIME`.
    /// Returns whether a snapshot wakeup should be posted.
    pub(crate) fn process(&self, data: &[u8], outputs: &mut Vec<Output>) -> bool {
        let mut grid_changed = false;
        for chunk in data.chunks(LOCK_CHUNK) {
            let mut engine = self.engine.lock();
            // SEC-6 test hook (tests only): a parser fault while the pane lock is held.
            #[cfg(test)]
            assert!(
                !chunk
                    .windows(TEST_FAULT_MARKER.len())
                    .any(|w| w == TEST_FAULT_MARKER),
                "injected parser fault"
            );
            let mut start = Instant::now();
            for slice in chunk.chunks(SLICE) {
                engine.advance(slice, Instant::now(), outputs);
                // Still under the lock: the tap and the replay see the same stream position.
                if let Some(tap) = &self.tap {
                    tap.bytes(slice);
                }
                if start.elapsed() >= LOCK_TIME {
                    parking_lot::FairMutexGuard::bump(&mut engine);
                    start = Instant::now();
                }
            }
            grid_changed = !engine.hold_active();
        }
        let had_event = self.route(outputs);
        grid_changed || had_event
    }

    /// Ends an expired synchronized-output hold and applies finished image decodes. Returns
    /// whether a snapshot wakeup should be posted.
    pub(crate) fn tick(&self, now: Instant) -> bool {
        let (ticked, mut outputs) = {
            let mut engine = self.engine.lock();
            let ticked = engine.tick(now);
            (ticked, engine.take_outputs())
        };
        let had_event = self.route(&mut outputs);
        ticked || had_event
    }

    pub(crate) fn post_event(&self, event: TermEvent) {
        self.events.lock().push_back(event);
        self.wake();
    }
}

/// Output containing this makes the parser panic in test builds (the SEC-6 fault isolation
/// test in `tests/pty.rs`); the constant does not exist in release builds.
#[cfg(test)]
pub(crate) const TEST_FAULT_MARKER: &[u8] = b"\x1b]inkterm-test-fault\x07";

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown fault".to_owned()
    }
}

/// Runs `body` under `catch_unwind`; a fault closes only this pane (SEC-6).
pub(crate) fn guarded(shared: &Arc<Shared>, body: impl FnOnce()) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(body)) {
        let message = format!(
            "pane stopped after an internal fault: {}",
            panic_message(&*payload)
        );
        shared.alive.store(false, Ordering::Release);
        shared.post_event(TermEvent::Fault(message));
    }
}

fn exit_code(status: Option<std::process::ExitStatus>) -> Option<i32> {
    status.and_then(|s| s.code())
}

/// The PTY thread body.
pub(crate) fn run_pty(shared: &Arc<Shared>, mut pty: Pty, poller: &Arc<Poller>) {
    let interest = Event::readable(PTY_KEY);
    // SAFETY: `register` adds the PTY master and the child-signal pipe, both owned by `pty`,
    // to `poller`. They stay open until `deregister` below (or until both `pty` and `poller`
    // are dropped together at the end of this thread), so the poller never holds a closed fd.
    #[allow(unsafe_code)]
    let registered = unsafe { pty.register(poller, interest, PollMode::Level) };
    if let Err(err) = registered {
        shared.alive.store(false, Ordering::Release);
        shared.post_event(TermEvent::Fault(format!("cannot watch the PTY: {err}")));
        return;
    }

    let mut events = Events::new();
    let mut buf = vec![0_u8; LOCK_CHUNK];
    let mut outputs = Vec::new();
    let mut writing = false;
    let mut status = None;
    let mut done = false;

    while !done && !shared.shutdown.load(Ordering::Acquire) {
        events.clear();
        let deadline = shared.engine.lock().wake_deadline();
        let timeout = deadline.map(|d| d.saturating_duration_since(Instant::now()));
        if let Err(err) = poller.wait(&mut events, timeout)
            && err.kind() != ErrorKind::Interrupted
        {
            break;
        }
        let mut child_event = false;
        for event in events.iter() {
            if event.key == CHILD_KEY {
                child_event = true;
            }
        }

        // Read until the PTY is drained or the budget is used.
        let mut read = 0;
        let mut wake = false;
        while read < READ_BUDGET {
            match pty.reader().read(&mut buf) {
                Ok(0) => {
                    done = true;
                    break;
                }
                Ok(n) => {
                    read += n;
                    wake |= shared.process(&buf[..n], &mut outputs);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                // EIO: the slave side is closed (child exited).
                Err(_) => {
                    done = true;
                    break;
                }
            }
        }

        if (child_event || done)
            && let Some(ChildEvent::Exited(s)) = pty.next_child_event()
        {
            status = Some(s);
            done = true;
        }

        // Synchronized output timeout.
        if shared.tick(Instant::now()) {
            wake = true;
        }
        if wake {
            shared.wake();
        }

        // Writes (input and replies, one ordered queue).
        let pending = {
            let mut writes = shared.writes.lock();
            if writes.flush_to(pty.writer()).is_err() {
                done = true;
            }
            !writes.is_empty()
        };
        if pending != writing {
            writing = pending;
            let interest = if pending {
                Event::all(PTY_KEY)
            } else {
                Event::readable(PTY_KEY)
            };
            if pty.reregister(poller, interest, PollMode::Level).is_err() {
                done = true;
            }
        }
    }

    // The child exited (or the PTY hung up) possibly while output was still unread, e.g. when
    // the read budget ran out in the same wake as the exit signal: drain what the kernel holds
    // before reporting the exit. Everything the child wrote is already in the PTY buffer (its
    // writes completed before it exited); the deadline only bounds a grandchild that keeps
    // the slave open and writing.
    if !shared.shutdown.load(Ordering::Acquire) {
        drain(shared, &mut pty, &mut buf, &mut outputs);
    }

    let _ = pty.deregister(poller);
    shared.alive.store(false, Ordering::Release);
    // The SIGCHLD byte can trail the EOF slightly.
    let mut tries = 0;
    while status.is_none() && tries < 20 && !shared.shutdown.load(Ordering::Acquire) {
        if let Some(ChildEvent::Exited(s)) = pty.next_child_event() {
            status = Some(s);
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
        tries += 1;
    }
    let code = status.and_then(exit_code);
    shared.post_event(TermEvent::ChildExit(code));
    // `Drop for Pty` sends SIGHUP and blocks in `waitpid`; this runs on the pane thread, never
    // on the main thread.
    drop(pty);
}

/// Reads what the kernel still holds after the child exited, bounded by `DRAIN_LIMIT`.
fn drain(shared: &Shared, pty: &mut Pty, buf: &mut [u8], outputs: &mut Vec<Output>) {
    let deadline = Instant::now() + DRAIN_LIMIT;
    let mut wake = false;
    while Instant::now() < deadline {
        match pty.reader().read(buf) {
            Ok(0) => break,
            Ok(n) => wake |= shared.process(&buf[..n], outputs),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            // WouldBlock: drained; EIO: the slave side is closed.
            Err(_) => break,
        }
    }
    if wake {
        shared.wake();
    }
}

/// Body of a pane fed from a byte source instead of a PTY (headless tests).
pub(crate) fn run_source<R: Read>(
    shared: &Arc<Shared>,
    mut reader: R,
    writer: &Arc<Mutex<Box<dyn Write + Send>>>,
) {
    let mut buf = vec![0_u8; LOCK_CHUNK];
    let mut outputs = Vec::new();
    loop {
        if shared.shutdown.load(Ordering::Acquire) {
            break;
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let wake = shared.process(&buf[..n], &mut outputs);
                flush_source(shared, writer);
                if wake {
                    shared.wake();
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    shared.alive.store(false, Ordering::Release);
    shared.post_event(TermEvent::ChildExit(None));
}

/// Writes queued bytes to a source pane's writer (blocking writer).
pub(crate) fn flush_source(shared: &Shared, writer: &Mutex<Box<dyn Write + Send>>) {
    let mut w = writer.lock();
    let bytes = shared.writes.lock().take_all();
    if !bytes.is_empty() {
        let _ = w.write_all(&bytes);
        let _ = w.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A writer that accepts at most `cap` bytes per call, then would block.
    struct Slow(Vec<u8>, usize);

    impl Write for Slow {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.1 == 0 {
                return Err(ErrorKind::WouldBlock.into());
            }
            let n = buf.len().min(self.1);
            self.1 -= n;
            self.0.extend_from_slice(&buf[..n]);
            Ok(n)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_large_paste_never_drops_replies() {
        let mut q = WriteQueue::default();
        let paste = vec![b'p'; 2 * REPLY_LIMIT];
        assert!(q.push_input(&paste).is_ok());
        q.push_reply(b"\x1b[?6c");
        q.push_reply(b"\x1b[?2026;2$y");
        assert_eq!(q.dropped_replies, 0);
        let mut w = Slow(Vec::new(), REPLY_LIMIT);
        assert!(q.flush_to(&mut w).is_ok());
        assert_eq!(q.input_bytes, REPLY_LIMIT);
        assert_eq!(q.reply_bytes, 16);
        w.1 = usize::MAX;
        assert!(q.flush_to(&mut w).is_ok());
        assert!(w.0.ends_with(b"p\x1b[?6c\x1b[?2026;2$y"));
        assert_eq!((q.input_bytes, q.reply_bytes), (0, 0));
    }

    #[test]
    fn reply_flood_is_bounded_and_input_limit_is_separate() {
        let mut q = WriteQueue::default();
        for _ in 0..(REPLY_LIMIT / 8 + 10) {
            q.push_reply(b"12345678");
        }
        assert!(q.dropped_replies > 0);
        assert!(q.reply_bytes <= REPLY_LIMIT);
        assert!(q.push_input(&vec![0; INPUT_LIMIT]).is_ok());
        assert_eq!(q.push_input(b"x"), Err(QueueFull));
    }
}
