//! One server pane and its subscribers: the PTY output tap, the per-subscriber queue with
//! backpressure (D-SS-20) and the writer that sends the attach image and the live stream.
//!
//! Lock order: the pane lock (engine mutex of [`Terminal`]) first, then [`Hub::inner`], then a
//! subscriber's queue. The tap runs with the pane lock held ([`OutputTap`]), so no code may take
//! the pane lock while it holds a hub or queue lock.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use inkterm_mux_proto::{
    DataFrame, ExitStatus, FrameType, MAX_DATA_PAYLOAD, SizedMarker, encode_frame,
};
use inkterm_term::{OutputTap, Terminal};
use inkterm_workspace::PaneStatus;

use crate::model::AgentRow;

/// Server-side queue of one subscriber: more than this and it is dropped and resynced (D-SS-20).
pub const QUEUE_LIMIT: usize = 8 << 20;
/// A `Sized` that would queue behind more than this becomes a resync (D-SS-19, D-SS-70).
pub const SIZED_BACKLOG: usize = 256 << 10;
/// At most this many resyncs per second per subscriber (D-SS-20).
pub const RESYNCS_PER_SECOND: usize = 4;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock only means another thread panicked; the data is still consistent for
    // the simple state kept here.
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One unit of the live stream.
#[derive(Debug)]
enum Item {
    Bytes(Vec<u8>),
    Sized(u16, u16, Option<u64>),
}

// Independent flags of one small state record, not a state machine.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Default)]
struct Queue {
    items: VecDeque<Item>,
    bytes: usize,
    /// Bytes taken by the writer and not yet written out; they count against the bound.
    inflight: usize,
    /// The queue was dropped (or never filled): the next thing sent is a full image.
    stale: bool,
    closed: bool,
    exit: Option<ExitStatus>,
    /// The pane was killed: the writer ends after `Exit` and the connection closes.
    end_after_exit: bool,
    exit_sent: bool,
    /// Start times of the latest resyncs (rate limit).
    resyncs: VecDeque<Instant>,
}

impl Queue {
    fn overflow(&mut self) {
        self.items.clear();
        self.bytes = 0;
        self.stale = true;
    }
}

/// A data connection's side of a pane: the queue the tap fills and the writer drains.
#[derive(Debug)]
pub struct Sub {
    q: Mutex<Queue>,
    cv: Condvar,
}

impl Sub {
    /// A new subscriber; it starts stale, so its first job is the attach image.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            q: Mutex::new(Queue {
                stale: true,
                ..Queue::default()
            }),
            cv: Condvar::new(),
        })
    }

    fn push_bytes(&self, data: &[u8]) {
        let mut q = lock(&self.q);
        if q.stale || q.closed {
            return;
        }
        if q.bytes + q.inflight + data.len() > QUEUE_LIMIT {
            q.overflow();
        } else {
            q.bytes += data.len();
            match q.items.back_mut() {
                Some(Item::Bytes(v)) if v.len() < MAX_DATA_PAYLOAD => v.extend_from_slice(data),
                _ => q.items.push_back(Item::Bytes(data.to_vec())),
            }
        }
        drop(q);
        self.cv.notify_one();
    }

    fn push_sized(&self, cols: u16, rows: u16, digest: Option<u64>) {
        let mut q = lock(&self.q);
        if q.stale || q.closed {
            return;
        }
        if q.bytes + q.inflight > SIZED_BACKLOG {
            q.overflow();
        } else {
            q.items.push_back(Item::Sized(cols, rows, digest));
        }
        drop(q);
        self.cv.notify_one();
    }

    /// The client asked for a resync (`Resync` frame): drop what is queued, send an image.
    pub fn request_resync(&self) {
        lock(&self.q).overflow();
        self.cv.notify_one();
    }

    /// Ends the writer; queued data is discarded.
    pub fn close(&self) {
        let mut q = lock(&self.q);
        q.closed = true;
        q.items.clear();
        q.bytes = 0;
        drop(q);
        self.cv.notify_all();
    }

    fn set_exit(&self, status: ExitStatus, end: bool) {
        let mut q = lock(&self.q);
        q.exit = Some(status);
        q.end_after_exit |= end;
        drop(q);
        self.cv.notify_one();
    }
}

#[derive(Debug)]
struct HubInner {
    subs: Vec<Arc<Sub>>,
    /// Size of the server engine, updated at the stream position of the reflow.
    size: (u16, u16),
    exit: Option<(ExitStatus, bool)>,
}

/// Called (from the PTY reader, pane lock held) on the first output since the last re-arm.
type Notify = Box<dyn Fn() + Send + Sync>;

/// The PTY output tap of a pane (D-SS-73 gap 4): fans the parsed stream out to the subscribers.
pub struct Hub {
    inner: Mutex<HubInner>,
    /// The next output reports `Output` (edge-triggered until `Pane.Seen`, D-SS-11).
    armed: AtomicBool,
    notify: Notify,
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub")
            .field("inner", &self.inner)
            .field("armed", &self.armed)
            .finish_non_exhaustive()
    }
}

impl Hub {
    /// A hub for a pane of the given size.
    #[must_use]
    pub fn new(cols: u16, rows: u16) -> Arc<Self> {
        Self::with_notify(cols, rows, Box::new(|| {}))
    }

    /// A hub that calls `notify` on the first output after each re-arm (and on the first output
    /// at all). `notify` must not block or take a pane lock.
    #[must_use]
    pub fn with_notify(cols: u16, rows: u16, notify: Notify) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(HubInner {
                subs: Vec::new(),
                size: (cols, rows),
                exit: None,
            }),
            armed: AtomicBool::new(true),
            notify,
        })
    }

    /// The next output reports again (`Pane.Seen`).
    pub fn rearm_output(&self) {
        self.armed.store(true, Ordering::Release);
    }

    /// Registers a subscriber. It receives nothing until its writer takes the attach image
    /// ([`Pane::attach_image`]), which registers the stream position atomically.
    pub fn add(&self, sub: &Arc<Sub>) {
        let mut inner = lock(&self.inner);
        if let Some((status, end)) = inner.exit {
            sub.set_exit(status, end);
        }
        inner.subs.push(Arc::clone(sub));
    }

    /// Unregisters a subscriber.
    pub fn remove(&self, sub: &Arc<Sub>) {
        lock(&self.inner).subs.retain(|s| !Arc::ptr_eq(s, sub));
    }

    /// The child ended: every subscriber sends `Exit` once its queue is empty. With `end` (the
    /// pane was killed) the data connections close after it.
    pub fn finish(&self, status: ExitStatus, end: bool) {
        let mut inner = lock(&self.inner);
        inner.exit = Some((status, end));
        for sub in &inner.subs {
            sub.set_exit(status, end);
        }
    }

    /// Number of registered subscribers.
    #[must_use]
    pub fn subscribers(&self) -> usize {
        lock(&self.inner).subs.len()
    }
}

impl OutputTap for Hub {
    fn bytes(&self, data: &[u8]) {
        if !data.is_empty() && self.armed.swap(false, Ordering::AcqRel) {
            (self.notify)();
        }
        for sub in &lock(&self.inner).subs {
            sub.push_bytes(data);
        }
    }

    fn resized(&self, cols: u16, rows: u16, digest: &dyn Fn() -> Option<u64>) {
        let mut inner = lock(&self.inner);
        inner.size = (cols, rows);
        if inner.subs.is_empty() {
            return;
        }
        let digest = digest();
        for sub in &inner.subs {
            sub.push_sized(cols, rows, digest);
        }
    }
}

/// A pane owned by the server.
pub struct Pane {
    /// Pane key.
    pub key: u64,
    pub(crate) terminal: Terminal,
    pub(crate) hub: Arc<Hub>,
    /// `INKTERM_PANE_TOKEN` (D-SS-27): memory only, never logged.
    token: String,
    /// Set once the child ended or the pane faulted.
    dead: AtomicBool,
    /// Last known working directory (OSC 7, else the process's, D-SS-34).
    pub(crate) cwd: Mutex<Option<String>>,
    /// The server's status of the pane (D-SS-11); times on the server's epoch.
    pub(crate) status: Mutex<PaneStatus>,
    /// How the child ended, once it did.
    pub(crate) exit: Mutex<Option<ExitStatus>>,
    /// The agent note (FR-SS-7, D-SS-37, D-SS-44).
    note: Mutex<Note>,
    /// A clear waits for liveness evidence (D-SS-44); read on every `Input` without the lock.
    clear_pending: AtomicBool,
    /// The resume line waits for the shell's first prompt, and client input is held meanwhile
    /// (D-SS-38, D-SS-51).
    resume: ResumeSlot,
}

/// Held client input is capped like the PTY input queue (D-SS-51); beyond it keys are dropped.
pub const MAX_HELD_INPUT: usize = 16 * 1024 * 1024;
/// Largest single write of a draining resume.
const DRAIN_CHUNK: usize = 64 * 1024;

/// Where client input went while a resume may be pending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hold {
    /// No resume pending: write it to the PTY.
    Direct,
    /// Held behind the resume line.
    Held,
    /// The draining hold is full: wait and offer it again.
    Full,
}

/// The resume line waits for the shell's first prompt, and client input is held meanwhile
/// (D-SS-38, D-SS-51).
#[derive(Debug, Default)]
pub(crate) struct ResumeSlot {
    wait: Mutex<Option<ResumeWait>>,
    /// `wait` is set; read on every `Input` without the lock.
    armed: AtomicBool,
}

impl ResumeSlot {
    /// Waits to type `line` and Enter at the shell's first prompt (D-SS-38).
    pub(crate) fn arm(&self, line: &str) {
        let mut bytes = line.as_bytes().to_vec();
        bytes.push(b'\r');
        *lock(&self.wait) = Some(ResumeWait {
            line: bytes,
            held: Vec::new(),
            flushing: false,
        });
        self.armed.store(true, Ordering::Release);
    }

    /// Input while a resume is pending: held in order behind the resume line (D-SS-51).
    /// Before the prompt, past [`MAX_HELD_INPUT`] keys are dropped (as the spec says); while the
    /// writer drains, a full hold is [`Hold::Full`] and the caller waits (D-SS-74).
    pub(crate) fn hold(&self, bytes: &[u8]) -> Hold {
        if !self.armed.load(Ordering::Acquire) {
            return Hold::Direct;
        }
        let mut r = lock(&self.wait);
        let Some(wait) = r.as_mut() else {
            return Hold::Direct;
        };
        if wait.held.len() + bytes.len() <= MAX_HELD_INPUT {
            wait.held.extend_from_slice(bytes);
        } else if wait.flushing {
            return Hold::Full;
        }
        Hold::Held
    }

    /// Ends a waiting resume: the resume line (when `typed`) goes in front of the held input.
    /// `false` when nothing waited or another caller ended it. The caller then runs
    /// [`Self::drain`] on a thread of its own, never the event thread (a full PTY queue
    /// must not stall other panes' events, D-SS-74).
    pub(crate) fn finish(&self, typed: bool) -> bool {
        let mut r = lock(&self.wait);
        let Some(wait) = r.as_mut() else {
            return false;
        };
        if wait.flushing {
            return false;
        }
        wait.flushing = true;
        if typed {
            let held = std::mem::take(&mut wait.held);
            wait.held = std::mem::take(&mut wait.line);
            wait.held.extend_from_slice(&held);
        }
        true
    }

    /// Writes what an ended resume holds, and what arrives meanwhile, in order; then input goes
    /// straight to the PTY again. `write` may block (a full queue).
    pub(crate) fn drain(&self, mut write: impl FnMut(&[u8])) {
        loop {
            let bytes = {
                let mut r = lock(&self.wait);
                match r.as_mut() {
                    Some(w) if !w.held.is_empty() => std::mem::take(&mut w.held),
                    _ => {
                        *r = None;
                        self.armed.store(false, Ordering::Release);
                        return;
                    }
                }
            };
            // Bounded writes: the PTY queue takes a write whole or not at all, and the hold may
            // be as large as that queue.
            for chunk in bytes.chunks(DRAIN_CHUNK) {
                write(chunk);
            }
        }
    }
}

#[derive(Debug)]
struct ResumeWait {
    /// The resume line and Enter.
    line: Vec<u8>,
    /// Client input that arrived before the line was written, in order.
    held: Vec<u8>,
    /// The wait ended: a writer thread is draining `held` (input keeps queueing behind it).
    flushing: bool,
}

/// A pane's agent note: what the file keeps and whether the agent still runs.
#[derive(Debug, Default)]
struct Note {
    /// The note the state file writes for this pane.
    file: Option<AgentRow>,
    /// The agent is believed to be the pane's foreground program. `false` with a `file` note
    /// is a clear that waits for liveness evidence (D-SS-44).
    live: bool,
}

impl std::fmt::Debug for Pane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pane")
            .field("key", &self.key)
            .field("dead", &self.is_dead())
            .finish_non_exhaustive()
    }
}

impl Pane {
    pub(crate) fn new(
        key: u64,
        terminal: Terminal,
        hub: Arc<Hub>,
        token: String,
        cwd: Option<String>,
    ) -> Self {
        Self {
            key,
            terminal,
            hub,
            token,
            dead: AtomicBool::new(false),
            cwd: Mutex::new(cwd),
            status: Mutex::new(PaneStatus::default()),
            exit: Mutex::new(None),
            note: Mutex::new(Note::default()),
            clear_pending: AtomicBool::new(false),
            resume: ResumeSlot::default(),
        }
    }

    /// Waits to type `line` and Enter at the shell's first prompt (D-SS-38).
    pub(crate) fn arm_resume(&self, line: &str) {
        self.resume.arm(line);
    }

    /// See [`ResumeSlot::hold`].
    pub(crate) fn hold_input(&self, bytes: &[u8]) -> Hold {
        self.resume.hold(bytes)
    }

    /// See [`ResumeSlot::finish`].
    pub(crate) fn finish_resume(&self, typed: bool) -> bool {
        self.resume.finish(typed)
    }

    /// See [`ResumeSlot::drain`].
    pub(crate) fn drain_resume(&self, write: impl FnMut(&[u8])) {
        self.resume.drain(write);
    }

    /// A new note from the agent's hook, or the resume note of a cold agent row: the newest
    /// wins and is written at once (D-SS-37).
    pub(crate) fn set_note(&self, row: AgentRow) {
        let mut n = lock(&self.note);
        n.file = Some(row);
        n.live = true;
        self.clear_pending.store(false, Ordering::Release);
    }

    /// The agent's session ended or the shell is back in the foreground (D-SS-37): the note is
    /// cleared in memory, but the file keeps it until [`Pane::note_liveness`] (D-SS-44), since
    /// at logout these can be the last events before the final write.
    pub(crate) fn note_left(&self) {
        let mut n = lock(&self.note);
        if n.file.is_some() && n.live {
            n.live = false;
            self.clear_pending.store(true, Ordering::Release);
        }
    }

    /// Liveness evidence (the next `CommandRunning true`, or client `Input`): a waiting clear
    /// is applied. `true` when the file must be written again.
    pub(crate) fn note_liveness(&self) -> bool {
        if !self.clear_pending.load(Ordering::Acquire) {
            return false;
        }
        let mut n = lock(&self.note);
        self.clear_pending.store(false, Ordering::Release);
        if n.file.is_some() && !n.live {
            n.file = None;
            return true;
        }
        false
    }

    /// The note the state file writes for this pane.
    pub(crate) fn file_note(&self) -> Option<AgentRow> {
        lock(&self.note).file.clone()
    }

    /// Last known working directory.
    #[must_use]
    pub fn cwd(&self) -> Option<String> {
        lock(&self.cwd).clone()
    }

    /// The server's status of the pane.
    #[must_use]
    pub fn status(&self) -> PaneStatus {
        *lock(&self.status)
    }

    /// The token the pane's environment carries; compare it in constant time.
    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    /// The pane's terminal (the authoritative engine); for tests and diagnostics.
    #[must_use]
    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    /// The child ended or the pane faulted.
    #[must_use]
    pub fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Acquire)
    }

    pub(crate) fn mark_dead(&self) {
        self.dead.store(true, Ordering::Release);
    }

    /// Builds the attach image and, in the same step under the pane lock, makes `sub` live: the
    /// bytes the engine parsed before this call are in the image, the bytes it parses after it
    /// are queued for `sub`, with no gap and no overlap (D-SS-18, D-SS-73 gap 4). Returns the
    /// size of the engine at that position and the image.
    pub fn attach_image(&self, sub: &Sub) -> ((u16, u16), Vec<u8>) {
        self.terminal.replay_with(|image| {
            let size = lock(&self.hub.inner).size;
            let mut q = lock(&sub.q);
            q.items.clear();
            q.bytes = 0;
            q.stale = false;
            (size, image.to_vec())
        })
    }
}

/// Encodes frames into a buffer and writes it out in large pieces (no frame is split by a
/// flush, so the client always reads whole frames).
struct FrameWriter<'a> {
    w: &'a UnixStream,
    buf: Vec<u8>,
}

impl FrameWriter<'_> {
    const FLUSH_AT: usize = 256 << 10;

    fn raw(&mut self, ty: FrameType, payload: &[u8]) -> io::Result<()> {
        for chunk in payload.chunks(MAX_DATA_PAYLOAD) {
            encode_frame(ty, chunk, &mut self.buf).map_err(|_| io::Error::other("frame"))?;
            if self.buf.len() >= Self::FLUSH_AT {
                self.flush()?;
            }
        }
        Ok(())
    }

    fn frame(&mut self, frame: &DataFrame) -> io::Result<()> {
        frame
            .to_frame()
            .and_then(|f| f.encode(&mut self.buf))
            .map_err(|_| io::Error::other("frame"))
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let result = (&mut &*self.w).write_all(&self.buf);
        self.buf.clear();
        result
    }
}

/// What the writer does next.
enum Job {
    Items(Vec<Item>),
    Exit(ExitStatus, bool),
    Image,
    Stop,
}

fn next_job(sub: &Sub) -> Job {
    let mut q = lock(&sub.q);
    loop {
        if q.closed {
            return Job::Stop;
        }
        if q.stale {
            return Job::Image;
        }
        if !q.items.is_empty() {
            q.inflight = q.bytes;
            q.bytes = 0;
            return Job::Items(q.items.drain(..).collect());
        }
        if let Some(status) = q.exit
            && !q.exit_sent
        {
            q.exit_sent = true;
            return Job::Exit(status, q.end_after_exit);
        }
        // A pane killed after its `Exit` was sent: nothing more will come (`set_exit` wakes us).
        if q.exit_sent && q.end_after_exit {
            return Job::Stop;
        }
        q = sub
            .cv
            .wait(q)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
}

/// Waits until a resync is allowed (at most [`RESYNCS_PER_SECOND`] per second). `false` when the
/// subscriber was closed meanwhile.
fn wait_for_resync_slot(sub: &Sub) -> bool {
    let mut q = lock(&sub.q);
    loop {
        if q.closed {
            return false;
        }
        let now = Instant::now();
        while q
            .resyncs
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(1))
        {
            q.resyncs.pop_front();
        }
        if q.resyncs.len() < RESYNCS_PER_SECOND {
            q.resyncs.push_back(now);
            return true;
        }
        let wait = Duration::from_secs(1).saturating_sub(now.duration_since(q.resyncs[0]));
        q = sub
            .cv
            .wait_timeout(q, wait.max(Duration::from_millis(1)))
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .0;
    }
}

/// The writer of one data connection: attach image, then the live stream, then `Exit`; a stale
/// subscriber gets a fresh image instead (a resync). Returns when the subscriber is closed or
/// the socket fails (the caller then closes the connection).
///
/// # Errors
/// The socket write error.
pub fn run_writer(sub: &Arc<Sub>, pane: &Pane, stream: &UnixStream) -> io::Result<()> {
    let mut out = FrameWriter {
        w: stream,
        buf: Vec::with_capacity(FrameWriter::FLUSH_AT + MAX_DATA_PAYLOAD),
    };
    let mut first = true;
    loop {
        match next_job(sub) {
            Job::Stop => return Ok(()),
            Job::Exit(status, end) => {
                out.frame(&DataFrame::Exit(status))?;
                out.flush()?;
                if end {
                    return Ok(());
                }
            }
            Job::Items(items) => {
                for item in items {
                    match item {
                        Item::Bytes(v) => out.raw(FrameType::Bytes, &v)?,
                        Item::Sized(cols, rows, digest) => {
                            out.frame(&DataFrame::Sized(SizedMarker {
                                cols,
                                rows,
                                resync: false,
                                digest,
                            }))?;
                        }
                    }
                }
                out.flush()?;
                lock(&sub.q).inflight = 0;
            }
            Job::Image => {
                if !first && !wait_for_resync_slot(sub) {
                    return Ok(());
                }
                let ((cols, rows), image) = pane.attach_image(sub);
                out.frame(&DataFrame::Sized(SizedMarker {
                    cols,
                    rows,
                    resync: !first,
                    digest: None,
                }))?;
                out.raw(FrameType::Replay, &image)?;
                drop(image);
                out.frame(&DataFrame::Live)?;
                out.flush()?;
                first = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A resume drain writes in bounded pieces, in order, line first: a hold as large as the PTY
    /// queue never becomes one write that can never fit (D-SS-89).
    #[test]
    fn a_full_hold_drains_in_bounded_writes_line_first() {
        let slot = ResumeSlot::default();
        slot.arm("claude --resume 'x'");
        let chunk = vec![b'a'; 64 * 1024];
        while slot.hold(&chunk) == Hold::Held
            && lock(&slot.wait).as_ref().unwrap().held.len() < MAX_HELD_INPUT
        {}
        assert!(slot.finish(true));
        assert!(!slot.finish(false), "a second finisher");
        let mut out = Vec::new();
        let mut biggest = 0;
        slot.drain(|b| {
            biggest = biggest.max(b.len());
            out.extend_from_slice(b);
        });
        assert!(biggest <= DRAIN_CHUNK);
        assert!(out.starts_with(b"claude --resume 'x'\r"));
        assert_eq!(out.len(), "claude --resume 'x'\r".len() + MAX_HELD_INPUT);
        assert_eq!(
            slot.hold(b"k"),
            Hold::Direct,
            "input goes straight to the PTY again"
        );
    }

    /// Before the prompt keys past the cap are dropped (D-SS-51); while draining a full hold
    /// asks the caller to wait (D-SS-74), and what it then holds follows the drained bytes.
    #[test]
    fn a_full_hold_drops_before_the_prompt_and_waits_while_draining() {
        let slot = ResumeSlot::default();
        slot.arm("x");
        let big = vec![b'a'; MAX_HELD_INPUT];
        assert_eq!(slot.hold(&big), Hold::Held);
        assert_eq!(slot.hold(b"dropped"), Hold::Held);
        assert!(slot.finish(false));
        assert_eq!(slot.hold(b"late"), Hold::Full);
        let mut out = Vec::new();
        let mut offered = false;
        slot.drain(|b| {
            out.extend_from_slice(b);
            if !offered {
                offered = true;
                // The drainer took the hold: the waiting caller's retry fits now.
                assert_eq!(slot.hold(b"late"), Hold::Held);
            }
        });
        assert_eq!(out.len(), MAX_HELD_INPUT + 4);
        assert!(out.ends_with(b"late"));
        assert!(!out.windows(7).any(|w| w == b"dropped"));
    }

    fn queued(sub: &Sub) -> (usize, bool) {
        let q = lock(&sub.q);
        (q.bytes, q.stale)
    }

    /// A subscriber that has taken its image (live, empty queue).
    fn live() -> Arc<Sub> {
        let s = Sub::new();
        lock(&s.q).stale = false;
        s
    }

    #[test]
    fn a_new_subscriber_is_stale_until_its_image_is_taken() {
        let s = Sub::new();
        s.push_bytes(b"lost");
        assert_eq!(
            queued(&s),
            (0, true),
            "bytes before the image must not queue"
        );
    }

    #[test]
    fn the_queue_is_dropped_and_marked_stale_beyond_8_mib() {
        let s = live();
        let chunk = vec![b'x'; 1 << 20];
        for _ in 0..8 {
            s.push_bytes(&chunk);
        }
        assert_eq!(queued(&s), (QUEUE_LIMIT, false), "exactly 8 MiB still fits");
        s.push_bytes(b"y");
        assert_eq!(queued(&s), (0, true), "one byte more drops the queue");
        s.push_bytes(&chunk);
        assert_eq!(queued(&s), (0, true), "nothing queues while stale");
    }

    #[test]
    fn bytes_in_flight_count_against_the_bound() {
        let s = live();
        let chunk = vec![b'x'; 1 << 20];
        for _ in 0..8 {
            s.push_bytes(&chunk);
        }
        // The writer takes everything and is still writing it out: 8 MiB in flight.
        assert!(matches!(next_job(&s), Job::Items(_)));
        s.push_bytes(b"y");
        assert_eq!(
            queued(&s),
            (0, true),
            "in-flight bytes must count, or 16 MiB would pile up"
        );
    }

    #[test]
    fn small_chunks_are_coalesced_into_frames_of_at_most_64_kib() {
        let s = live();
        for _ in 0..40_000 {
            s.push_bytes(b"0123456789");
        }
        let q = lock(&s.q);
        assert!(
            q.items.len() <= 400_000 / MAX_DATA_PAYLOAD + 2,
            "{} items",
            q.items.len()
        );
        assert!(
            q.items
                .iter()
                .all(|i| matches!(i, Item::Bytes(v) if v.len() < 2 * MAX_DATA_PAYLOAD))
        );
        assert_eq!(q.bytes, 400_000);
    }

    #[test]
    fn a_sized_behind_a_big_backlog_becomes_a_resync() {
        let s = live();
        s.push_bytes(&vec![0u8; SIZED_BACKLOG]);
        s.push_sized(10, 5, None);
        assert!(
            matches!(lock(&s.q).items.back(), Some(Item::Sized(10, 5, _))),
            "at the threshold the marker is queued"
        );
        assert!(!queued(&s).1);
        s.push_bytes(b"z");
        s.push_sized(11, 6, None);
        assert!(
            queued(&s).1,
            "above 256 KiB the marker is replaced by a resync"
        );
    }

    #[test]
    fn a_sized_is_ordered_with_the_bytes_around_it() {
        let s = live();
        s.push_bytes(b"ab");
        s.push_sized(7, 3, None);
        s.push_bytes(b"cd");
        let q = lock(&s.q);
        let kinds: Vec<String> = q
            .items
            .iter()
            .map(|i| match i {
                Item::Bytes(v) => String::from_utf8_lossy(v).into_owned(),
                Item::Sized(c, r, _) => format!("{c}x{r}"),
            })
            .collect();
        assert_eq!(kinds, ["ab", "7x3", "cd"]);
    }

    #[test]
    fn at_most_four_resyncs_per_second() {
        let s = Sub::new();
        let t = Instant::now();
        for _ in 0..RESYNCS_PER_SECOND {
            assert!(wait_for_resync_slot(&s));
        }
        assert!(
            t.elapsed() < Duration::from_millis(200),
            "the first four must not wait"
        );
        // The fifth waits for the oldest to age out.
        assert!(wait_for_resync_slot(&s));
        let waited = t.elapsed();
        assert!(
            waited >= Duration::from_millis(900),
            "the fifth resync came after {waited:?}"
        );
        assert!(waited < Duration::from_millis(2500));
    }

    #[test]
    fn closing_wakes_a_waiting_resync() {
        let s = Sub::new();
        for _ in 0..RESYNCS_PER_SECOND {
            assert!(wait_for_resync_slot(&s));
        }
        let s2 = Arc::clone(&s);
        let t = std::thread::spawn(move || wait_for_resync_slot(&s2));
        std::thread::sleep(Duration::from_millis(100));
        s.close();
        assert!(
            !t.join().expect("thread"),
            "a closed subscriber must not resync"
        );
    }

    #[test]
    fn exit_comes_after_the_queued_bytes_and_a_late_subscriber_still_gets_it() {
        let hub = Hub::new(80, 24);
        let s = live();
        hub.add(&s);
        hub.bytes(b"last words");
        hub.finish(
            ExitStatus {
                code: Some(0),
                signal: None,
            },
            false,
        );
        // Bytes first, then Exit.
        assert!(
            matches!(next_job(&s), Job::Items(items) if matches!(&items[0], Item::Bytes(b) if b == b"last words"))
        );
        assert!(matches!(next_job(&s), Job::Exit(st, false) if st.code == Some(0)));
        // A subscriber that joins after the exit gets it too (once it has its image).
        let late = live();
        hub.add(&late);
        assert!(matches!(next_job(&late), Job::Exit(..)));
    }
}
