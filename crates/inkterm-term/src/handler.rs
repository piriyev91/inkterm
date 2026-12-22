//! Delegating handler wrapper around the core's `Term` (SPEC 5.3).
//!
//! Every `vte::ansi::Handler` method is forwarded explicitly (the trait has defaults for all of
//! them, so a missing forward would silently drop a feature). Around the calls that can move
//! rows the wrapper keeps the line identity tracker aligned with the core, and it owns the
//! state the core lacks or gets wrong (audit impacts 3, 8, 9): the kitty keyboard stacks,
//! `modifyOtherKeys`, modes 9, 47, 1047, 1048, 1016.
//!
//! Counting rows that enter history: the primary grid's history limit is kept at the user's
//! scrollback plus a headroom larger than any single operation can push, and history above
//! the user's limit is trimmed after each call. So history growth across one call equals the
//! number of rows pushed, exactly, without re-implementing the core's scroll paths.

use std::sync::Arc;

use alacritty_terminal::Term;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::{
    Attr, CharsetIndex, ClearMode, CursorShape, CursorStyle, Handler, Hyperlink, KeyboardModes,
    KeyboardModesApplyBehavior, LineClearMode, Mode, ModifyOtherKeys, NamedPrivateMode,
    PrivateMode, Rgb, ScpCharPath, ScpUpdateMode, StandardCharset, TabulationClearMode,
};
use parking_lot::Mutex;

use crate::engine::Hyperlinks;
use crate::fall::{ClearGlyph, ClearSnapshot, FallState};
use crate::image_engine::ImageState;
use crate::lines::LineTracker;
use crate::listener::{Listener, Pending};
use crate::logical::{self, SavedAnchors};
use crate::modes::{KittySet, ModeStore};
use crate::status::StatusStore;
use crate::types::{LineId, PromptMark, PromptMarkKind, Screen};

/// Prompt marks kept per pane.
pub(crate) const MAX_MARKS: usize = 10_000;

/// A stored prompt mark: primary marks hold the row id, alternate marks the row index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StoredMark {
    pub(crate) kind: PromptMarkKind,
    pub(crate) screen: Screen,
    pub(crate) id: u64,
    pub(crate) col: usize,
}

impl StoredMark {
    pub(crate) fn public(self) -> PromptMark {
        PromptMark {
            kind: self.kind,
            line: LineId {
                screen: self.screen,
                value: self.id,
            },
            col: self.col,
        }
    }
}

/// The primary grid while the alternate screen hides it: the only inputs of the core's
/// row-only resize of that grid (`grid/resize.rs` `grow_lines` / `shrink_lines`), which stay
/// frozen while it is hidden, so such a resize can be replayed on the tracker exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HiddenPrimary {
    pub(crate) cursor_line: usize,
    pub(crate) history: usize,
    pub(crate) lines: usize,
}

/// Wrapper state that lives next to the `Term`.
#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent OSC 133 / mode flags"
)]
pub(crate) struct CoreState {
    pub(crate) tracker: LineTracker,
    /// Mirror of the core's private scroll region (screen lines, end exclusive).
    pub(crate) region: (usize, usize),
    pub(crate) modes: ModeStore,
    /// Inline images (SPEC 4.8): store, parsers, decode queue.
    pub(crate) img: ImageState,
    /// User scrollback limit.
    pub(crate) history_limit: usize,
    pub(crate) marks: Vec<StoredMark>,
    /// `shell_integration.prompt_marks`: marks are recorded and reported.
    pub(crate) marks_enabled: bool,
    /// Start of the running command (OSC 133 `C`, else `B`), for `CommandFinished`.
    pub(crate) cmd_start: Option<std::time::Instant>,
    /// A `C` arrived since the latest `A`; cleared by `A` and by the consuming `D` (FR-MARK-1).
    pub(crate) output_started: bool,
    /// The terminal was resized while the alternate screen was active: the primary grid is
    /// hidden by the core, so its ids are rebuilt when the primary screen returns.
    pub(crate) alt_resized: bool,
    /// Model of the hidden primary grid while the alternate screen is active.
    pub(crate) hidden: Option<HiddenPrimary>,
    /// The core's current history limit of the primary grid (user limit plus headroom).
    pub(crate) primary_max_history: usize,
    /// Primary marks and their logical form while the primary grid is hidden or reflowed.
    pub(crate) saved_marks: Vec<StoredMark>,
    pub(crate) saved_anchors: SavedAnchors,
    pub(crate) queue: Arc<Mutex<std::collections::VecDeque<Pending>>>,
    /// The application chose a cursor shape (DECSCUSR 1..6); DECSCUSR 0 and RIS clear it.
    pub(crate) cursor_style_set: bool,
    /// Cursor blink chosen by the application (DECSCUSR 1..6, mode 12); `None` = the
    /// terminal's configured default (DECSCUSR 0, RIS, mode 12 reset on the default cursor).
    pub(crate) cursor_blink: Option<bool>,
    /// OSC 8 hyperlink numbers handed out in snapshots.
    pub(crate) hyperlinks: Hyperlinks,
    /// Clear-screen letter fall: switches, storm guard, pending snapshots (FR-FX-2).
    pub(crate) fall: FallState,
    /// Wrapping count of ED 2 and RIS, either screen (`Snapshot::erase_serial`).
    pub(crate) erase_serial: u32,
    /// The active character set (SO / SI): the core does not expose it, `replay` needs it.
    pub(crate) active_charset: CharsetIndex,
    /// OSC 7501 records (docs/specs/ai-motion.md FR-PS-2).
    pub(crate) status: StatusStore,
}

impl CoreState {
    pub(crate) fn new(lines: usize, history_limit: usize, listener: &Listener) -> Self {
        Self {
            tracker: LineTracker::new(lines),
            region: (0, lines),
            modes: ModeStore::default(),
            img: ImageState::new(),
            history_limit,
            marks: Vec::new(),
            marks_enabled: true,
            cmd_start: None,
            output_started: false,
            alt_resized: false,
            hidden: None,
            primary_max_history: history_limit + headroom(lines),
            saved_marks: Vec::new(),
            saved_anchors: SavedAnchors::default(),
            queue: listener.queue(),
            cursor_style_set: false,
            cursor_blink: None,
            hyperlinks: Hyperlinks::default(),
            fall: FallState::new(),
            erase_serial: 0,
            active_charset: CharsetIndex::default(),
            status: StatusStore::default(),
        }
    }

    pub(crate) fn reply(&self, bytes: Vec<u8>) {
        self.queue.lock().push_back(Pending::Reply(bytes));
    }

    pub(crate) fn emit(&self, event: crate::types::TermEvent) {
        self.queue.lock().push_back(Pending::Event(event));
    }

    /// Reports the shown program status when it changed.
    pub(crate) fn status_changed(&mut self) {
        if let Some(shown) = self.status.changed() {
            self.emit(crate::types::TermEvent::ProgramStatus(shown));
        }
    }

    pub(crate) fn add_mark(&mut self, mark: StoredMark) {
        if self.marks.len() >= MAX_MARKS {
            self.marks.remove(0);
        }
        self.marks.push(mark);
    }

    /// Replays the core's row-only resize of the hidden primary grid on the tracker, so the
    /// ids survive it. Falls back to a rebuild on return if the model cannot be exact.
    pub(crate) fn resize_hidden_rows(&mut self, target: usize) {
        if self.alt_resized {
            return;
        }
        let Some(mut h) = self.hidden else {
            self.alt_resized = true;
            return;
        };
        if target < h.lines {
            let required = (h.cursor_line + 1).saturating_sub(target);
            let history = (h.history + required).min(self.primary_max_history);
            self.tracker
                .set_len_at_bottom(h.history + required + target);
            let overflow = h.history + required - history;
            if overflow > 0 {
                let evicted = self.tracker.evict_front(overflow);
                self.prune_marks(&evicted);
            }
            h.history = history;
            h.cursor_line = h.cursor_line.min(target - 1);
        } else if target > h.lines {
            let added = target - h.lines;
            let pulled = h.history.min(added);
            if added - pulled > self.primary_max_history.saturating_sub(h.history) {
                // The core would overwrite history here; not modelled.
                self.alt_resized = true;
                return;
            }
            h.history -= pulled;
            h.cursor_line += pulled;
            self.tracker.set_len_at_bottom(h.history + target);
        }
        h.lines = target;
        self.hidden = Some(h);
    }

    pub(crate) fn prune_marks(&mut self, evicted: &[u64]) {
        self.img.prune_evicted(evicted);
        if self.marks.is_empty() || evicted.is_empty() {
            return;
        }
        let (lo, hi) = evicted
            .iter()
            .fold((u64::MAX, 0), |(lo, hi), &id| (lo.min(id), hi.max(id)));
        self.marks.retain(|m| {
            m.screen != Screen::Primary || m.id < lo || m.id > hi || !evicted.contains(&m.id)
        });
    }
}

/// Id of the row at screen `line` (primary: tracker id, alternate: the row index).
pub(crate) fn row_id(term: &Term<Listener>, tracker: &LineTracker, line: usize) -> Option<LineId> {
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return Some(LineId {
            screen: Screen::Alternate,
            value: line as u64,
        });
    }
    tracker
        .get(term.grid().history_size() + line)
        .map(|m| LineId {
            screen: Screen::Primary,
            value: m.id,
        })
}

/// History headroom above the user's limit: more than any single call can push.
pub(crate) fn headroom(lines: usize) -> usize {
    2 * lines + 16
}

/// The 1-based (row, column) a cursor report (CPR, DECXCPR) carries: with DECOM set the row is
/// relative to the top of the scroll region (xterm), otherwise absolute.
pub(crate) fn cursor_report_position(term: &Term<Listener>, st: &CoreState) -> (i32, usize) {
    let point = term.grid().cursor.point;
    let mut line = point.line.0;
    if term.mode().contains(TermMode::ORIGIN) {
        line -= to_i32(st.region.0);
    }
    (line.max(0) + 1, point.column.0 + 1)
}

pub(crate) fn to_i32(v: usize) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}

pub(crate) fn line_index(line: i32) -> usize {
    usize::try_from(line).unwrap_or(0)
}

/// Most zero-width marks (combining marks, ZWJ, variation selectors, tag characters) kept
/// in one cell; further marks are dropped (D122, SEC-6).
pub(crate) const MAX_ZEROWIDTH_PER_CELL: usize = 16;

/// Characters that are certainly zero-width (combining marks, joiners, variation selectors,
/// tag characters). There is no width table here (no dependency may be added), so this is a
/// conservative list: any other zero-width character takes the slower restore path in
/// `Wrapper::input`.
/// Ranges of [`surely_zero_width`].
const ZERO_WIDTH_RANGES: &[(u32, u32)] = &[
    (0x0300, 0x036F),
    (0x0483, 0x0489),
    (0x0591, 0x05BD),
    (0x064B, 0x065F),
    (0x1AB0, 0x1AF0),
    (0x1DC0, 0x1DFF),
    (0x200B, 0x200F),
    (0x20D0, 0x20F0),
    (0x2060, 0x2064),
    (0xFE00, 0xFE0F),
    (0xFE20, 0xFE2F),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
];

fn surely_zero_width(c: char) -> bool {
    let u = u32::from(c);
    ZERO_WIDTH_RANGES.iter().any(|&(a, b)| (a..=b).contains(&u))
}

/// The handler passed to `Processor::advance`.
pub(crate) struct Wrapper<'a> {
    pub(crate) term: &'a mut Term<Listener>,
    pub(crate) st: &'a mut CoreState,
}

struct Before {
    alt: bool,
    hist: usize,
    line: usize,
    col: usize,
}

impl Wrapper<'_> {
    fn alt(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    fn hist(&self) -> usize {
        self.term.grid().history_size()
    }

    fn lines(&self) -> usize {
        self.term.screen_lines()
    }

    fn before(&self) -> Before {
        let cursor = self.term.grid().cursor.point;
        Before {
            alt: self.alt(),
            hist: self.hist(),
            line: line_index(cursor.line.0),
            col: cursor.column.0,
        }
    }

    /// Clear-screen letter fall (FR-FX-1..3, FR-FX-8): on an armed ED 2 of the primary screen
    /// at display offset 0, queues the glyphs on screen before the erase. `hist` is the
    /// history size before the call. The first check is one atomic load (the effect is off).
    fn fall_capture(&mut self, hist: usize) {
        use alacritty_terminal::index::Line;
        use alacritty_terminal::term::cell::Flags;

        // Off path: exactly one atomic load, no Arc clone.
        if !self.st.fall.ctl.wanted() || !self.st.fall.ctl.armed() {
            return;
        }
        let grid = self.term.grid();
        if grid.display_offset() != 0 || !self.st.fall.storm_open() {
            return;
        }
        let (Ok(cols), Ok(lines)) = (
            u16::try_from(grid.columns()),
            u16::try_from(grid.screen_lines()),
        ) else {
            return;
        };
        let rows = |r: u16| &grid[Line(i32::from(r))][..];
        let is_glyph = |c: &alacritty_terminal::term::cell::Cell| {
            !c.flags.intersects(
                Flags::HIDDEN | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER,
            ) && (!matches!(c.c, ' ' | '\0' | '\t') || c.zerowidth().is_some_and(|z| !z.is_empty()))
        };
        // Whole rows are dropped from the top until the rest fits the cap.
        let cap = self.st.fall.ctl.max_glyphs();
        let (mut kept, mut first) = (0, lines);
        for r in (0..lines).rev() {
            let n = rows(r).iter().filter(|c| is_glyph(c)).count();
            if kept + n > cap {
                break;
            }
            kept += n;
            first = r;
        }
        if kept == 0 {
            return;
        }
        let mut snap = ClearSnapshot {
            cols,
            lines,
            glyphs: Vec::with_capacity(kept),
            ..ClearSnapshot::default()
        };
        let mut last_link = None;
        for r in first..lines {
            let meta = self
                .st
                .tracker
                .get(hist + usize::from(r))
                .map_or(u64::MAX, |m| m.id);
            let line_id = LineId {
                screen: Screen::Primary,
                value: meta,
            };
            for (c, cell) in rows(r).iter().enumerate() {
                if !is_glyph(cell) {
                    continue;
                }
                let Ok(col) = u16::try_from(c) else { break };
                snap.glyphs.push(ClearGlyph {
                    line: r,
                    col,
                    line_id,
                    cell: crate::engine::convert_cell(
                        cell,
                        &mut snap.zerowidth,
                        &mut self.st.hyperlinks,
                        &mut last_link,
                    ),
                });
            }
        }
        self.st.fall.push(snap);
    }

    /// The cell the next zero-width mark would join (the core's rule: the cell before the
    /// cursor, the cursor cell itself while a wrap is pending, the base of a wide character)
    /// when it already holds [`MAX_ZEROWIDTH_PER_CELL`] marks.
    #[inline]
    fn full_zerowidth_cell(&self) -> Option<alacritty_terminal::index::Point> {
        use alacritty_terminal::index::Column;
        use alacritty_terminal::term::cell::Flags;
        let grid = self.term.grid();
        let cursor = &grid.cursor;
        let mut column = cursor.point.column;
        if !cursor.input_needs_wrap {
            column = Column(column.0.saturating_sub(1));
        }
        let line = cursor.point.line;
        if grid[line][column].flags.contains(Flags::WIDE_CHAR_SPACER) {
            column = Column(column.0.saturating_sub(1));
        }
        let cell = &grid[line][column];
        if cell.zerowidth().map_or(0, <[char]>::len) < MAX_ZEROWIDTH_PER_CELL {
            return None;
        }
        Some(alacritty_terminal::index::Point::new(line, column))
    }

    fn cursor_line(&self) -> usize {
        line_index(self.term.grid().cursor.point.line.0)
    }

    /// Accounts for rows that entered or left primary history during one call. Pushed rows
    /// were scrolled out of a region ending at screen line `insert_end`. Returns the count of
    /// rows pushed.
    fn sync_history(&mut self, hist_before: usize, insert_end: usize) -> usize {
        let hist = self.hist();
        let mut pushed = 0;
        if hist > hist_before {
            pushed = hist - hist_before;
            self.st.tracker.push(pushed, hist_before + insert_end);
        } else if hist < hist_before {
            let evicted = self.st.tracker.evict_front(hist_before - hist);
            self.st.prune_marks(&evicted);
        }
        self.trim();
        pushed
    }

    /// Trims primary history to the user's limit (see the module comment).
    pub(crate) fn trim(&mut self) {
        if self.alt() {
            return;
        }
        let hist = self.hist();
        let limit = self.st.history_limit;
        if hist > limit {
            let room = headroom(self.lines());
            let grid = self.term.grid_mut();
            grid.update_history(limit);
            grid.update_history(limit + room);
            self.st.primary_max_history = limit + room;
            let evicted = self.st.tracker.evict_front(hist - limit);
            self.st.prune_marks(&evicted);
        }
    }

    fn touch(&mut self, line: usize) {
        if self.alt() {
            self.st.tracker.alt_touch(line);
        } else {
            let hist = self.hist();
            self.st.tracker.touch(hist + line);
        }
    }

    fn touch_lines(&mut self, start: usize, end: usize) {
        if self.alt() {
            self.st.tracker.alt_touch_range(start, end);
        } else {
            let hist = self.hist();
            self.st.tracker.touch_range(hist + start, hist + end);
        }
    }

    fn touch_cursor_line(&mut self) {
        let line = self.cursor_line();
        self.touch(line);
    }

    /// Primary row index (after the call) of a row that was at screen `line` before a call
    /// that pushed `pushed` rows out of a region ending at `insert_end`.
    fn moved_index(b: &Before, pushed: usize, insert_end: usize) -> usize {
        if b.line < insert_end {
            b.hist + b.line
        } else {
            b.hist + b.line + pushed
        }
    }

    /// Common tail of calls that may scroll the region up by line feed semantics.
    fn after_line_feed(&mut self, b: &Before, scrolled: bool) {
        let (start, end) = self.st.region;
        if b.alt {
            if scrolled {
                self.st.tracker.alt_touch_range(start, end);
            }
            return;
        }
        self.sync_history(b.hist, end);
        if scrolled && start > 0 {
            self.touch_lines(start, end);
        }
    }

    /// Logical positions of the primary marks (before the primary grid gets hidden).
    fn save_marks_logical(&mut self) {
        save_marks_logical(self.term, self.st);
    }

    /// Bookkeeping after a call that may have switched screens.
    fn after_switch(&mut self, was_alt: bool) {
        let alt = self.alt();
        if was_alt != alt {
            // Alternate screen content never survives a switch; placements of the primary
            // screen whose rows vanished (fixed up below) go too.
            self.st
                .img
                .drop_screen(&mut self.st.tracker, Screen::Alternate);
        }
        if !was_alt && alt {
            let lines = self.lines();
            self.st.tracker.alt_resize(lines);
            self.st.modes.kitty_clear_alternate();
        } else if was_alt && !alt {
            self.st.marks.retain(|m| m.screen == Screen::Primary);
            let hidden = self.st.hidden.take();
            let grid = self.term.grid();
            let exact = hidden.is_some_and(|h| {
                h.history == grid.history_size()
                    && h.lines == grid.screen_lines()
                    && self.st.tracker.len() == grid.total_lines()
            });
            if self.st.alt_resized || !exact {
                rebuild_primary(self.term, self.st);
            }
            self.st.alt_resized = false;
            self.st.saved_marks.clear();
            self.st.saved_anchors = SavedAnchors::default();
            self.st.img.drop_dead_anchors(&mut self.st.tracker);
            self.trim();
        }
    }

    fn switch_screen(&mut self, enter: bool, f: impl FnOnce(&mut Term<Listener>)) {
        let was_alt = self.alt();
        let mut primary = None;
        if enter && !was_alt {
            self.save_marks_logical();
            primary = Some(HiddenPrimary {
                cursor_line: self.cursor_line(),
                history: self.hist(),
                lines: self.lines(),
            });
        }
        f(self.term);
        if self.alt() && !was_alt {
            self.st.hidden = primary;
            self.st.alt_resized = false;
        }
        self.after_switch(was_alt);
    }

    /// CUU / CPL stop at the top margin whenever the cursor is at or below it (xterm
    /// `CursorUp`, VT510); above the region they stop at the top of the screen. The core only
    /// clamps to the screen.
    fn clamp_up(&self, n: usize) -> usize {
        let line = self.cursor_line();
        let start = self.st.region.0;
        if line >= start {
            n.min(line - start)
        } else {
            n
        }
    }

    /// CUD / CNL stop at the bottom margin whenever the cursor is at or above it (xterm
    /// `CursorDown`); below the region they stop at the bottom of the screen.
    fn clamp_down(&self, n: usize) -> usize {
        let line = self.cursor_line();
        let end = self.st.region.1;
        if line < end { n.min(end - 1 - line) } else { n }
    }

    fn report_mode_state(&self, mode: u16, set: bool) {
        let state = if set { 1 } else { 2 };
        self.st
            .reply(format!("\x1b[?{mode};{state}$y").into_bytes());
    }

    /// Image cells `from..to` of screen `line` are about to be erased or overwritten.
    fn img_span(&mut self, line: usize, from: usize, to: usize) {
        if !self.st.img.active() || from >= to {
            return;
        }
        if let Some(id) = row_id(self.term, &self.st.tracker, line) {
            self.st.img.damage_span(&mut self.st.tracker, id, from, to);
        }
    }

    /// Image placements touching screen rows `start..end` are about to be erased or their
    /// content moved.
    fn img_rows(&mut self, start: usize, end: usize) {
        if !self.st.img.active() || start >= end {
            return;
        }
        let (mut lo, mut hi) = (u64::MAX, 0);
        let mut screen = Screen::Primary;
        for line in start..end.min(self.lines()) {
            if let Some(id) = row_id(self.term, &self.st.tracker, line) {
                lo = lo.min(id.value);
                hi = hi.max(id.value);
                screen = id.screen;
            }
        }
        if lo <= hi {
            self.st.img.damage_ids(&mut self.st.tracker, screen, lo, hi);
        }
    }

    /// The scroll region's rows move without their ids (alternate screen, regions that do
    /// not start at the top): placements in it cannot follow.
    fn img_region_moves(&mut self, alt: bool) {
        let (start, end) = self.st.region;
        if alt || start > 0 {
            self.img_rows(start, end);
        }
    }

    /// Damage of a written character: the cells it covers on the row it landed on.
    fn img_input(
        &mut self,
        id_before: Option<LineId>,
        wrapped: bool,
        col_before: usize,
        line: usize,
        end: usize,
    ) {
        if !self.st.img.active() {
            return;
        }
        if wrapped {
            // A wide character that does not fit leaves a spacer cell at the end of the old
            // row; a plain wrap changes nothing there (the cell was written before).
            if let Some(id) = id_before {
                let cols = self.term.columns();
                self.st
                    .img
                    .damage_span(&mut self.st.tracker, id, col_before, cols);
            }
            // The write continued on the next row (the row index is final after scrolls).
            if let Some(id) = row_id(self.term, &self.st.tracker, line) {
                self.st.img.damage_span(&mut self.st.tracker, id, 0, end);
            }
        } else if let Some(id) = id_before {
            self.st
                .img
                .damage_span(&mut self.st.tracker, id, col_before, end);
        }
    }

    fn input_like(&mut self, f: impl FnOnce(&mut Term<Listener>)) {
        let b = self.before();
        let cols = self.term.columns();
        let id_before = if self.st.img.active() {
            // A write at the end of the bottom margin line scrolls the region.
            let bottom = b.line + 1 == self.st.region.1;
            if bottom && self.term.grid().cursor.input_needs_wrap {
                self.img_region_moves(b.alt);
            }
            row_id(self.term, &self.st.tracker, b.line)
        } else {
            None
        };
        f(self.term);
        let cursor = self.term.grid().cursor.point;
        let line = line_index(cursor.line.0);
        let col = cursor.column.0;
        let wrapped = line != b.line || col < b.col || cols <= 2;
        let (start, end) = self.st.region;
        let scrolled = wrapped && b.line + 1 == end;
        // Insert mode (IRM) shifts the rest of the row right.
        let written_end = if self.term.mode().contains(TermMode::INSERT) {
            cols
        } else {
            col + usize::from(self.term.grid().cursor.input_needs_wrap)
        };
        if b.alt {
            self.img_input(id_before, wrapped, b.col, line, written_end);
            self.st.tracker.alt_touch(b.line);
            self.st.tracker.alt_touch(line);
            if scrolled {
                self.st.tracker.alt_touch_range(start, end);
            }
            return;
        }
        let pushed = if self.hist() == b.hist {
            0
        } else {
            self.sync_history(b.hist, end)
        };
        self.img_input(id_before, wrapped, b.col, line, written_end);
        let after = self.hist();
        // Index of the row the cursor was on, after pushes and a possible trim.
        let moved = Self::moved_index(&b, pushed, end);
        if let Some(index) = (moved + after).checked_sub(b.hist + pushed) {
            self.st.tracker.touch(index);
        }
        self.st.tracker.touch(after + line);
        if scrolled && start > 0 {
            self.touch_lines(start, end);
        }
    }
}

/// Converts the primary marks to logical form before a reflow or before the primary grid
/// gets hidden by the alternate screen.
pub(crate) fn save_marks_logical(term: &Term<Listener>, st: &mut CoreState) {
    st.saved_marks = st
        .marks
        .iter()
        .copied()
        .filter(|m| m.screen == Screen::Primary)
        .collect();
    let anchors: Vec<(usize, usize)> = st
        .saved_marks
        .iter()
        .map(|m| (st.tracker.index_of(m.id).unwrap_or(usize::MAX), m.col))
        .collect();
    st.saved_anchors = logical::save(term.grid(), &anchors);
}

/// Gives the primary rows fresh ids and restores marks saved in logical form (marks whose
/// line cannot be matched after the reflow are dropped, see `logical.rs`).
pub(crate) fn rebuild_primary(term: &Term<Listener>, st: &mut CoreState) {
    let total = term.grid().total_lines();
    st.tracker.renumber(total);
    // Every primary id changed: placements cannot be matched to their rows (reflow).
    st.img.drop_screen(&mut st.tracker, Screen::Primary);
    let saved = std::mem::take(&mut st.saved_marks);
    let anchors = std::mem::take(&mut st.saved_anchors);
    st.marks.retain(|m| m.screen != Screen::Primary);
    // `trim()` runs right after this call and evicts the oldest history rows beyond the limit
    // (none while the alternate screen is active). Restoring on the trimmed rows keeps a line
    // whose head is evicted matchable.
    let evicted = if term.mode().contains(TermMode::ALT_SCREEN) {
        0
    } else {
        term.grid().history_size().saturating_sub(st.history_limit)
    };
    let restored = logical::restore(term.grid(), &anchors, evicted);
    for (mark, position) in saved.into_iter().zip(restored) {
        if let Some((index, col)) = position
            && let Some(meta) = st.tracker.get(index)
        {
            st.marks.push(StoredMark {
                id: meta.id,
                col,
                ..mark
            });
        }
    }
}

impl Handler for Wrapper<'_> {
    fn set_title(&mut self, title: Option<String>) {
        self.term.set_title(title);
    }

    fn set_cursor_style(&mut self, style: Option<CursorStyle>) {
        self.st.cursor_style_set = style.is_some();
        self.st.cursor_blink = style.map(|s| s.blinking);
        self.term.set_cursor_style(style);
    }

    fn set_cursor_shape(&mut self, shape: CursorShape) {
        self.term.set_cursor_shape(shape);
    }

    #[inline]
    fn input(&mut self, c: char) {
        // D122: the core appends every zero-width mark to the cell without a limit. When the
        // cell a mark would join already holds the maximum, a mark that is surely zero-width
        // is dropped here (no copy of the cell). For any other character the storage is kept
        // aside and put back if the call grew it (a printable character never changes that
        // cell).
        let full = self.full_zerowidth_cell();
        if full.is_some() && surely_zero_width(c) {
            return;
        }
        let saved = full.map(|point| {
            (
                point,
                self.term.grid()[point.line][point.column].extra.clone(),
            )
        });
        self.input_like(|t| t.input(c));
        if let Some((point, saved)) = saved {
            let cell = &mut self.term.grid_mut()[point.line][point.column];
            if cell.zerowidth().map_or(0, <[char]>::len) > MAX_ZEROWIDTH_PER_CELL {
                cell.extra = saved;
            }
        }
    }

    fn goto(&mut self, line: i32, col: usize) {
        self.term.goto(line, col);
    }

    fn goto_line(&mut self, line: i32) {
        self.term.goto_line(line);
    }

    fn goto_col(&mut self, col: usize) {
        self.term.goto_col(col);
    }

    fn insert_blank(&mut self, count: usize) {
        let (line, col, cols) = (
            self.cursor_line(),
            self.term.grid().cursor.point.column.0,
            self.term.columns(),
        );
        self.img_span(line, col, cols);
        self.term.insert_blank(count);
        self.touch_cursor_line();
    }

    fn move_up(&mut self, n: usize) {
        let n = self.clamp_up(n);
        self.term.move_up(n);
    }

    fn move_down(&mut self, n: usize) {
        let n = self.clamp_down(n);
        self.term.move_down(n);
    }

    fn identify_terminal(&mut self, intermediate: Option<char>) {
        if intermediate.is_none() && self.st.img.advertises_sixel() {
            // DA1 with sixel (4) and ANSI colour (22) while images are on (FR-VT-5, 4.8).
            self.st.reply(b"\x1b[?62;4;22c".to_vec());
            return;
        }
        self.term.identify_terminal(intermediate);
    }

    fn device_status(&mut self, arg: usize) {
        if arg == 6 {
            // CPR: with DECOM set the row is relative to the top of the scroll region (xterm;
            // vttest 6.3). The core reports the absolute row, so the report is made here.
            let (line, col) = cursor_report_position(self.term, self.st);
            self.st.reply(format!("\x1b[{line};{col}R").into_bytes());
            return;
        }
        self.term.device_status(arg);
    }

    fn move_forward(&mut self, col: usize) {
        self.term.move_forward(col);
    }

    fn move_backward(&mut self, col: usize) {
        self.term.move_backward(col);
    }

    fn move_down_and_cr(&mut self, row: usize) {
        let row = self.clamp_down(row);
        self.term.move_down_and_cr(row);
    }

    fn move_up_and_cr(&mut self, row: usize) {
        let row = self.clamp_up(row);
        self.term.move_up_and_cr(row);
    }

    fn put_tab(&mut self, count: u16) {
        // With a pending wrap (and DECAWM on) the core wraps the line instead (`Term::put_tab`
        // calls `wrapline`): a line feed at the bottom margin, no cell written. Accounted as a
        // line feed, without image damage.
        if self.term.grid().cursor.input_needs_wrap
            && self.term.mode().contains(TermMode::LINE_WRAP)
        {
            let b = self.before();
            let scrolled = b.line + 1 == self.st.region.1;
            if scrolled {
                self.img_region_moves(b.alt);
            }
            self.term.put_tab(count);
            self.after_line_feed(&b, scrolled);
            self.touch_cursor_line();
            return;
        }
        self.term.put_tab(count);
        self.touch_cursor_line();
    }

    fn backspace(&mut self) {
        self.term.backspace();
    }

    fn carriage_return(&mut self) {
        self.term.carriage_return();
    }

    fn linefeed(&mut self) {
        let b = self.before();
        let scrolled = b.line + 1 == self.st.region.1;
        if scrolled {
            self.img_region_moves(b.alt);
        }
        self.term.linefeed();
        self.after_line_feed(&b, scrolled);
        // LF, VT and FF also return the carriage in LNM (the core applies LNM only to NEL).
        if self.term.mode().contains(TermMode::LINE_FEED_NEW_LINE) {
            self.term.carriage_return();
        }
    }

    fn bell(&mut self) {
        self.term.bell();
    }

    fn substitute(&mut self) {
        self.input_like(Handler::substitute);
    }

    fn newline(&mut self) {
        let b = self.before();
        let scrolled = b.line + 1 == self.st.region.1;
        if scrolled {
            self.img_region_moves(b.alt);
        }
        self.term.newline();
        self.after_line_feed(&b, scrolled);
    }

    fn set_horizontal_tabstop(&mut self) {
        self.term.set_horizontal_tabstop();
    }

    fn scroll_up(&mut self, count: usize) {
        let b = self.before();
        self.img_region_moves(b.alt);
        self.term.scroll_up(count);
        let (start, end) = self.st.region;
        if b.alt {
            self.st.tracker.alt_touch_range(start, end);
        } else {
            self.sync_history(b.hist, end);
            if start > 0 {
                self.touch_lines(start, end);
            }
        }
    }

    fn scroll_down(&mut self, count: usize) {
        let (start, end) = self.st.region;
        self.img_rows(start, end);
        self.term.scroll_down(count);
        let (start, end) = self.st.region;
        self.touch_lines(start, end);
    }

    fn insert_blank_lines(&mut self, count: usize) {
        let b = self.before();
        if (self.st.region.0..self.st.region.1).contains(&b.line) {
            self.img_rows(b.line, self.st.region.1);
        }
        self.term.insert_blank_lines(count);
        let (start, end) = self.st.region;
        if (start..end).contains(&b.line) {
            self.touch_lines(b.line, end);
        }
    }

    fn delete_lines(&mut self, count: usize) {
        let b = self.before();
        if (self.st.region.0..self.st.region.1).contains(&b.line) {
            // Rows scrolled into history at line 0 keep their content and id, but the rows
            // below move up without theirs.
            self.img_rows(b.line, self.st.region.1);
        }
        self.term.delete_lines(count);
        let (start, end) = self.st.region;
        if !(start..end).contains(&b.line) {
            return;
        }
        if b.alt {
            self.st.tracker.alt_touch_range(b.line, end);
        } else {
            // At line 0 the core scrolls the deleted rows into history.
            self.sync_history(b.hist, end);
            if b.line > 0 {
                self.touch_lines(b.line, end);
            }
        }
    }

    fn erase_chars(&mut self, count: usize) {
        let (line, col) = (self.cursor_line(), self.term.grid().cursor.point.column.0);
        self.img_span(line, col, col.saturating_add(count.max(1)));
        self.term.erase_chars(count);
        self.touch_cursor_line();
    }

    fn delete_chars(&mut self, count: usize) {
        let (line, col, cols) = (
            self.cursor_line(),
            self.term.grid().cursor.point.column.0,
            self.term.columns(),
        );
        self.img_span(line, col, cols);
        self.term.delete_chars(count);
        self.touch_cursor_line();
    }

    fn move_backward_tabs(&mut self, count: u16) {
        self.term.move_backward_tabs(count);
    }

    fn move_forward_tabs(&mut self, count: u16) {
        self.term.move_forward_tabs(count);
    }

    fn save_cursor_position(&mut self) {
        self.term.save_cursor_position();
    }

    fn restore_cursor_position(&mut self) {
        self.term.restore_cursor_position();
    }

    fn clear_line(&mut self, mode: LineClearMode) {
        let (line, col, cols) = (
            self.cursor_line(),
            self.term.grid().cursor.point.column.0,
            self.term.columns(),
        );
        match mode {
            LineClearMode::Right => self.img_span(line, col, cols),
            LineClearMode::Left => self.img_span(line, 0, col + 1),
            LineClearMode::All => self.img_span(line, 0, cols),
        }
        self.term.clear_line(mode);
        self.touch_cursor_line();
    }

    fn clear_screen(&mut self, mode: ClearMode) {
        let b = self.before();
        {
            let (cols, lines) = (self.term.columns(), self.lines());
            match mode {
                ClearMode::Below => {
                    self.img_span(b.line, b.col, cols);
                    self.img_rows(b.line + 1, lines);
                }
                ClearMode::Above => {
                    self.img_rows(0, b.line);
                    self.img_span(b.line, 0, b.col + 1);
                }
                ClearMode::All => self.img_rows(0, lines),
                ClearMode::Saved => {}
            }
        }
        let kind = match mode {
            ClearMode::Above => 0,
            ClearMode::Below => 1,
            ClearMode::All => 2,
            ClearMode::Saved => 3,
        };
        if kind == 2 {
            self.st.erase_serial = self.st.erase_serial.wrapping_add(1);
        }
        if kind == 2 && !b.alt {
            self.fall_capture(b.hist);
        }
        self.term.clear_screen(mode);
        let lines = self.lines();
        if !b.alt {
            // ED 2 scrolls the used part of the screen into history (whole screen region);
            // ED 3 clears history.
            self.sync_history(b.hist, lines);
        }
        match kind {
            0 => self.touch_lines(0, b.line + 1),
            1 => self.touch_lines(b.line, lines),
            2 => self.touch_lines(0, lines),
            _ => {}
        }
    }

    fn clear_tabs(&mut self, mode: TabulationClearMode) {
        self.term.clear_tabs(mode);
    }

    fn set_tabs(&mut self, interval: u16) {
        self.term.set_tabs(interval);
    }

    fn reset_state(&mut self) {
        self.st.erase_serial = self.st.erase_serial.wrapping_add(1);
        self.st.active_charset = CharsetIndex::default();
        self.term.reset_state();
        self.st.img.clear_all();
        self.st.status.clear("");
        self.st.status_changed();
        self.st.cursor_style_set = false;
        self.st.cursor_blink = None;
        let lines = self.lines();
        // RIS clears history and both screens: every primary id is retired.
        let total = self.st.tracker.len();
        let evicted = self.st.tracker.evict_front(total);
        self.st.prune_marks(&evicted);
        self.st
            .tracker
            .set_len_at_bottom(self.term.grid().total_lines());
        self.st.tracker.alt_resize(lines);
        self.st.marks.clear();
        self.st.saved_marks.clear();
        self.st.saved_anchors = SavedAnchors::default();
        self.st.alt_resized = false;
        self.st.hidden = None;
        self.st.region = (0, lines);
        let sync = self.st.modes.sync;
        self.st.modes.reset();
        self.st.modes.sync = sync;
    }

    fn reverse_index(&mut self) {
        let b = self.before();
        if b.line == self.st.region.0 {
            let (start, end) = self.st.region;
            self.img_rows(start, end);
        }
        self.term.reverse_index();
        let (start, end) = self.st.region;
        if b.line == start {
            self.touch_lines(start, end);
        }
    }

    fn terminal_attribute(&mut self, attr: Attr) {
        self.term.terminal_attribute(attr);
    }

    fn set_mode(&mut self, mode: Mode) {
        self.term.set_mode(mode);
    }

    fn unset_mode(&mut self, mode: Mode) {
        self.term.unset_mode(mode);
    }

    fn report_mode(&mut self, mode: Mode) {
        self.term.report_mode(mode);
    }

    fn set_private_mode(&mut self, mode: PrivateMode) {
        match mode {
            PrivateMode::Unknown(9) => {
                for named in [
                    NamedPrivateMode::ReportMouseClicks,
                    NamedPrivateMode::ReportCellMouseMotion,
                    NamedPrivateMode::ReportAllMouseMotion,
                ] {
                    self.term.unset_private_mode(PrivateMode::Named(named));
                }
                self.st.modes.x10_mouse = true;
            }
            PrivateMode::Unknown(1016) => self.st.modes.sgr_pixels = true,
            PrivateMode::Unknown(80) => self.st.modes.sixel_display = true,
            PrivateMode::Unknown(5) => self.st.modes.reverse_video = true,
            // DECNKM is DECKPAM / DECKPNM as a mode.
            PrivateMode::Unknown(66) => self.term.set_keypad_application_mode(),
            PrivateMode::Unknown(1048) => self.term.save_cursor_position(),
            PrivateMode::Unknown(47 | 1047) => self.switch_screen(true, |t| {
                if !t.mode().contains(TermMode::ALT_SCREEN) {
                    t.swap_alt();
                }
            }),
            PrivateMode::Named(NamedPrivateMode::SwapScreenAndSetRestoreCursor) => {
                self.switch_screen(true, |t| t.set_private_mode(mode));
            }
            PrivateMode::Named(
                NamedPrivateMode::ReportMouseClicks
                | NamedPrivateMode::ReportCellMouseMotion
                | NamedPrivateMode::ReportAllMouseMotion,
            ) => {
                self.st.modes.x10_mouse = false;
                self.term.set_private_mode(mode);
            }
            PrivateMode::Named(NamedPrivateMode::SgrMouse | NamedPrivateMode::Utf8Mouse) => {
                self.st.modes.sgr_pixels = false;
                self.term.set_private_mode(mode);
            }
            PrivateMode::Named(NamedPrivateMode::BlinkingCursor) => {
                self.st.cursor_blink = Some(true);
                self.term.set_private_mode(mode);
            }
            PrivateMode::Named(NamedPrivateMode::ColumnMode) => {
                let lines = self.lines();
                self.img_rows(0, lines);
                self.term.set_private_mode(mode);
                let lines = self.lines();
                self.st.region = (0, lines);
                self.touch_lines(0, lines);
            }
            _ => self.term.set_private_mode(mode),
        }
    }

    fn unset_private_mode(&mut self, mode: PrivateMode) {
        match mode {
            PrivateMode::Unknown(9) => self.st.modes.x10_mouse = false,
            PrivateMode::Unknown(1016) => self.st.modes.sgr_pixels = false,
            PrivateMode::Unknown(80) => self.st.modes.sixel_display = false,
            PrivateMode::Unknown(1048) => self.term.restore_cursor_position(),
            // Mode 12 reset stops an application-chosen blink; on the default cursor it
            // returns to the configured default, because terminfo `cnorm` (sent by every
            // curses program at exit) is `CSI ? 12 l CSI ? 25 h` (docs/DEVIATIONS.md D57).
            PrivateMode::Named(NamedPrivateMode::BlinkingCursor) => {
                self.st.cursor_blink = self.st.cursor_style_set.then_some(false);
                self.term.unset_private_mode(mode);
            }
            // 47 / 1047 do not restore a cursor: the primary screen continues at the
            // alternate screen's cursor position (xterm).
            PrivateMode::Unknown(47) => self.switch_screen(false, |t| {
                if t.mode().contains(TermMode::ALT_SCREEN) {
                    let point = t.grid().cursor.point;
                    t.swap_alt();
                    t.grid_mut().cursor.point = point;
                }
            }),
            PrivateMode::Unknown(1047) => self.switch_screen(false, |t| {
                if t.mode().contains(TermMode::ALT_SCREEN) {
                    let point = t.grid().cursor.point;
                    t.clear_screen(ClearMode::All);
                    t.swap_alt();
                    t.grid_mut().cursor.point = point;
                }
            }),
            PrivateMode::Unknown(5) => self.st.modes.reverse_video = false,
            PrivateMode::Unknown(66) => self.term.unset_keypad_application_mode(),
            PrivateMode::Named(NamedPrivateMode::SwapScreenAndSetRestoreCursor) => {
                self.switch_screen(false, |t| t.unset_private_mode(mode));
            }
            PrivateMode::Named(NamedPrivateMode::ColumnMode) => {
                let lines = self.lines();
                self.img_rows(0, lines);
                self.term.unset_private_mode(mode);
                let lines = self.lines();
                self.st.region = (0, lines);
                self.touch_lines(0, lines);
            }
            _ => self.term.unset_private_mode(mode),
        }
    }

    fn report_private_mode(&mut self, mode: PrivateMode) {
        match mode {
            PrivateMode::Unknown(9) => self.report_mode_state(9, self.st.modes.x10_mouse),
            PrivateMode::Unknown(1016) => self.report_mode_state(1016, self.st.modes.sgr_pixels),
            PrivateMode::Unknown(80) => self.report_mode_state(80, self.st.modes.sixel_display),
            PrivateMode::Unknown(m @ (47 | 1047)) => self.report_mode_state(m, self.alt()),
            PrivateMode::Unknown(5) => self.report_mode_state(5, self.st.modes.reverse_video),
            PrivateMode::Unknown(66) => {
                let set = self.term.mode().contains(TermMode::APP_KEYPAD);
                self.report_mode_state(66, set);
            }
            _ => self.term.report_private_mode(mode),
        }
    }

    fn set_scrolling_region(&mut self, top: usize, bottom: Option<usize>) {
        let lines = self.lines();
        let bottom = bottom.unwrap_or(lines);
        if top < bottom {
            self.st.region = (top.saturating_sub(1).min(lines), bottom.min(lines));
        }
        self.term.set_scrolling_region(top, Some(bottom));
    }

    fn set_keypad_application_mode(&mut self) {
        self.term.set_keypad_application_mode();
    }

    fn unset_keypad_application_mode(&mut self) {
        self.term.unset_keypad_application_mode();
    }

    fn set_active_charset(&mut self, index: CharsetIndex) {
        self.st.active_charset = index;
        self.term.set_active_charset(index);
    }

    fn configure_charset(&mut self, index: CharsetIndex, charset: StandardCharset) {
        self.term.configure_charset(index, charset);
    }

    fn set_color(&mut self, index: usize, color: Rgb) {
        self.term.set_color(index, color);
    }

    fn dynamic_color_sequence(&mut self, prefix: String, index: usize, terminator: &str) {
        self.term.dynamic_color_sequence(prefix, index, terminator);
    }

    fn reset_color(&mut self, index: usize) {
        self.term.reset_color(index);
    }

    fn clipboard_store(&mut self, clipboard: u8, base64: &[u8]) {
        self.term.clipboard_store(clipboard, base64);
    }

    fn clipboard_load(&mut self, clipboard: u8, terminator: &str) {
        self.term.clipboard_load(clipboard, terminator);
    }

    fn decaln(&mut self) {
        let lines = self.lines();
        self.img_rows(0, lines);
        self.term.decaln();
        let lines = self.lines();
        self.touch_lines(0, lines);
    }

    fn push_title(&mut self) {
        self.term.push_title();
    }

    fn pop_title(&mut self) {
        self.term.pop_title();
    }

    fn text_area_size_pixels(&mut self) {
        self.term.text_area_size_pixels();
    }

    fn text_area_size_chars(&mut self) {
        self.term.text_area_size_chars();
    }

    fn set_hyperlink(&mut self, link: Option<Hyperlink>) {
        // SEC-6 again at the core boundary (the pre-parser already drops longer OSC 8): a
        // link over the limits ends the current link instead of starting a new one.
        let link = link.filter(|l| {
            l.uri.len() <= crate::preparse::HYPERLINK_URI_MAX
                && l.id
                    .as_ref()
                    .is_none_or(|id| id.len() <= crate::preparse::HYPERLINK_ID_MAX)
        });
        self.term.set_hyperlink(link);
    }

    fn set_mouse_cursor_icon(
        &mut self,
        icon: alacritty_terminal::vte::ansi::cursor_icon::CursorIcon,
    ) {
        self.term.set_mouse_cursor_icon(icon);
    }

    // Kitty keyboard protocol: owned here, never forwarded (audit impact 3: the core's push
    // path panics past 4096 entries and `CSI = u` does not update its stack top).
    fn report_keyboard_mode(&mut self) {
        let flags = self.st.modes.kitty_flags(self.alt());
        self.st.reply(format!("\x1b[?{flags}u").into_bytes());
    }

    fn push_keyboard_mode(&mut self, mode: KeyboardModes) {
        let alt = self.alt();
        self.st.modes.kitty_push(alt, mode.bits());
    }

    fn pop_keyboard_modes(&mut self, to_pop: u16) {
        let alt = self.alt();
        self.st.modes.kitty_pop(alt, usize::from(to_pop));
    }

    fn set_keyboard_mode(&mut self, mode: KeyboardModes, behavior: KeyboardModesApplyBehavior) {
        let how = match behavior {
            KeyboardModesApplyBehavior::Replace => KittySet::Replace,
            KeyboardModesApplyBehavior::Union => KittySet::Union,
            KeyboardModesApplyBehavior::Difference => KittySet::Difference,
        };
        let alt = self.alt();
        self.st.modes.kitty_set(alt, mode.bits(), how);
    }

    // modifyOtherKeys: parsed by `vte`, not implemented by the core (audit impact 8).
    fn set_modify_other_keys(&mut self, mode: ModifyOtherKeys) {
        self.st.modes.modify_other_keys = match mode {
            ModifyOtherKeys::Reset => 0,
            ModifyOtherKeys::EnableExceptWellDefined => 1,
            ModifyOtherKeys::EnableAll => 2,
        };
    }

    fn report_modify_other_keys(&mut self) {
        let level = self.st.modes.modify_other_keys;
        self.st.reply(format!("\x1b[>4;{level}m").into_bytes());
    }

    fn set_scp(&mut self, char_path: ScpCharPath, update_mode: ScpUpdateMode) {
        self.term.set_scp(char_path, update_mode);
    }
}

#[cfg(test)]
mod zero_width_tests {
    use super::ZERO_WIDTH_RANGES;
    use unicode_width::UnicodeWidthChar as _;

    /// Every character `surely_zero_width` accepts has width 0 in the table the core uses.
    #[test]
    fn surely_zero_width_ranges_are_zero_width() {
        for &(a, b) in ZERO_WIDTH_RANGES {
            for u in a..=b {
                let c = char::from_u32(u).unwrap_or_else(|| panic!("U+{u:04X} is not a char"));
                assert_eq!(c.width(), Some(0), "U+{u:04X}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::headless;

    /// D245: `Snapshot::erase_serial` moves on every ED 2 and RIS, on either screen, and on
    /// nothing else (ED 0/1/3 do not count).
    #[test]
    fn erase_serial_counts_ed2_and_ris_on_both_screens() {
        let t = headless(5, 20);
        let serial = |t: &crate::Terminal| t.snapshot().erase_serial;
        let s0 = serial(&t);
        t.feed(b"hello\x1b[J\x1b[1J\x1b[3J\x1b[K");
        assert_eq!(serial(&t), s0, "ED 0, 1, 3 and EL do not count");
        t.feed(b"\x1b[2J");
        assert_eq!(serial(&t), s0.wrapping_add(1), "ED 2, primary screen");
        t.feed(b"\x1b[?1049h");
        assert_eq!(
            serial(&t),
            s0.wrapping_add(1),
            "entering the alt screen is no erase"
        );
        t.feed(b"x\x1b[2J");
        assert_eq!(serial(&t), s0.wrapping_add(2), "ED 2, alternate screen");
        t.feed(b"\x1bc");
        assert_eq!(serial(&t), s0.wrapping_add(3), "RIS");
        t.feed(b"\x1b[2J\x1b[2J");
        assert_eq!(serial(&t), s0.wrapping_add(5), "every ED 2 counts");
    }
}
