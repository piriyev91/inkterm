//! Engine side of the clear-screen letter fall (SPEC 4.12, `docs/specs/clear-fall.md`).
//!
//! A full clear (ED 2) of the primary screen leaves a [`ClearSnapshot`]: the glyphs that were
//! on screen just before the erase. The handler wrapper builds it on the PTY thread under the
//! engine lock (`Wrapper::fall_capture`), the pane keeps it in a pending list, and
//! `Terminal::snapshot_into` moves the list into `Snapshot::full_clears` when it publishes.
//! Physics and drawing are the app's; nothing here depends on a clock but the `Instant` the
//! engine already receives per parsed chunk.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::types::{Cell, LineId};

/// Default of the per-window glyph cap (`effects.max_glyphs`), also the engine's value until
/// the app sets one.
pub const DEFAULT_MAX_GLYPHS: usize = 4000;
/// User input at most this long before the ED 2 makes a trigger user-caused (FR-FX-6).
pub(crate) const USER_WINDOW: Duration = Duration::from_secs(1);
/// Storm guard: at most [`STORM_MAX`] triggers in any rolling window of this length (D145).
pub(crate) const STORM_WINDOW: Duration = Duration::from_secs(2);
/// Triggers accepted per [`STORM_WINDOW`].
pub(crate) const STORM_MAX: usize = 2;
/// Snapshots kept in the pending list when nobody publishes (a pane that is never drawn):
/// the oldest are dropped, so the list cannot grow without bound.
pub(crate) const PENDING_MAX: usize = 8;

/// One glyph of a [`ClearSnapshot`]: a raw cell at its screen position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClearGlyph {
    /// Screen row before the erase (0 = top).
    pub line: u16,
    /// Column of the cell (the leading cell of a wide character).
    pub col: u16,
    /// Absolute id of the row.
    pub line_id: LineId,
    /// The cell as the core held it (raw colours and flags; `zw_start` points into
    /// [`ClearSnapshot::zerowidth`]).
    pub cell: Cell,
}

/// The glyphs of the primary screen just before a full clear (FR-FX-2, FR-FX-3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClearSnapshot {
    /// Grid width in cells.
    pub cols: u16,
    /// Grid height in rows.
    pub lines: u16,
    /// One entry per visible glyph, row-major (top to bottom, left to right).
    pub glyphs: Vec<ClearGlyph>,
    /// Zero-width characters referenced by the glyphs' `cell.zw_start` / `cell.zw_len`.
    pub zerowidth: Vec<char>,
    /// Per-pane trigger counter (0 for the first trigger); seeds the physics RNG.
    pub serial: u64,
    /// User input reached the pane at most 1 s before the ED 2 was parsed (FR-FX-6).
    pub user_caused: bool,
}

/// State shared between the pane's owner and its PTY thread without the engine lock: the
/// app's switches (`wanted`, `max_glyphs`) and the arming state written by
/// `Terminal::write_input` (D144).
#[derive(Debug)]
pub(crate) struct FallControl {
    wanted: AtomicBool,
    max_glyphs: AtomicUsize,
    armed: AtomicBool,
    /// Nanoseconds since `epoch` of the last user input, plus 1 (0 = never).
    last_input: AtomicU64,
    epoch: Instant,
}

impl FallControl {
    pub(crate) fn new() -> Self {
        Self {
            wanted: AtomicBool::new(false),
            max_glyphs: AtomicUsize::new(DEFAULT_MAX_GLYPHS),
            armed: AtomicBool::new(false),
            last_input: AtomicU64::new(0),
            epoch: Instant::now(),
        }
    }

    pub(crate) fn set_wanted(&self, wanted: bool) {
        self.wanted.store(wanted, Ordering::Relaxed);
    }

    /// The hook's first check: one atomic load.
    pub(crate) fn wanted(&self) -> bool {
        self.wanted.load(Ordering::Relaxed)
    }

    pub(crate) fn set_max_glyphs(&self, max: usize) {
        self.max_glyphs.store(max, Ordering::Relaxed);
    }

    pub(crate) fn max_glyphs(&self) -> usize {
        self.max_glyphs.load(Ordering::Relaxed)
    }

    pub(crate) fn armed(&self) -> bool {
        self.armed.load(Ordering::Acquire)
    }

    fn nanos(&self, at: Instant) -> u64 {
        u64::try_from(at.saturating_duration_since(self.epoch).as_nanos()).unwrap_or(u64::MAX - 1)
    }

    /// User input was written to the PTY: arms the pane for the rest of its life and stamps
    /// the input time. Called by `Terminal::write_input` only, never for engine replies.
    pub(crate) fn note_input(&self, at: Instant) {
        self.last_input
            .store(self.nanos(at).saturating_add(1), Ordering::Release);
        self.armed.store(true, Ordering::Release);
    }

    /// Whether an ED 2 parsed at `at` is user-caused: input at most [`USER_WINDOW`] before.
    pub(crate) fn user_caused(&self, at: Instant) -> bool {
        let stamp = self.last_input.load(Ordering::Acquire);
        if stamp == 0 {
            return false;
        }
        let input = stamp - 1;
        let now = self.nanos(at);
        // Input stamped after `at` (it raced with parsing) counts as within the window.
        let window = u64::try_from(USER_WINDOW.as_nanos()).unwrap_or(u64::MAX);
        now.saturating_sub(input) <= window
    }
}

/// Per-pane state under the engine lock (`CoreState::fall`).
#[derive(Debug)]
pub(crate) struct FallState {
    pub(crate) ctl: std::sync::Arc<FallControl>,
    /// Snapshots waiting for the next publish, oldest first.
    pub(crate) pending: Vec<ClearSnapshot>,
    /// Triggers so far (becomes the next snapshot's `serial`).
    pub(crate) serial: u64,
    /// Times of the last two triggers, oldest first (storm guard).
    pub(crate) recent: [Option<Instant>; STORM_MAX],
    /// Time of the chunk being parsed (set by `Engine::advance`).
    pub(crate) now: Instant,
}

impl FallState {
    pub(crate) fn new() -> Self {
        Self {
            ctl: std::sync::Arc::new(FallControl::new()),
            pending: Vec::new(),
            serial: 0,
            recent: [None; STORM_MAX],
            now: Instant::now(),
        }
    }

    /// The storm guard (D145): fewer than [`STORM_MAX`] triggers in the last [`STORM_WINDOW`].
    pub(crate) fn storm_open(&self) -> bool {
        self.recent[0].is_none_or(|t| self.now.saturating_duration_since(t) >= STORM_WINDOW)
    }

    /// Records a trigger and queues its snapshot.
    pub(crate) fn push(&mut self, mut snap: ClearSnapshot) {
        snap.serial = self.serial;
        snap.user_caused = self.ctl.user_caused(self.now);
        self.serial += 1;
        self.recent = [self.recent[1], Some(self.now)];
        if self.pending.len() >= PENDING_MAX {
            self.pending.remove(0);
        }
        self.pending.push(snap);
    }
}
