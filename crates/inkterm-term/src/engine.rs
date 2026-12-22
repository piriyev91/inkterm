//! The per-pane terminal engine: pre-parser -> `vte` processor -> handler wrapper -> `Term`,
//! plus side stores, replies and snapshots. Used by the PTY thread and by the headless
//! constructors; it never does I/O itself.

mod replay;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll as CoreScroll};
use alacritty_terminal::index::{
    Boundary, Column, Direction as CoreDirection, Line, Point, Side as CoreSide,
};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::{Cell as CoreCell, Flags};
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};
use alacritty_terminal::term::test::TermSize as CoreSize;
use alacritty_terminal::term::{ClipboardType, Config, Osc52, TermMode};
use alacritty_terminal::vte::ansi::{
    Color as CoreColor, NamedColor as CoreNamed, Processor, Timeout,
};

use crate::convert;
use crate::handler::{self, CoreState, StoredMark, Wrapper, line_index, to_i32};
use crate::listener::{Listener, Pending};
use crate::preparse::{PreEvent, PreParser, Sink};
use crate::snapshot::Snapshot;
use crate::types::{
    COLOR_SLOTS, Cell, ClipboardKind, CursorState, Damage, DetectedLink, Direction, HyperlinkInfo,
    InputModes, LineId, LineInfo, LinePoint, LineRange, LinkPolicy, LinkSource, MAX_SCROLLBACK,
    MouseEncoding, MouseMode, Palette, PromptMarkKind, PromptRowMark, Rgb, SEARCH_COUNT_MAX,
    Screen, Scroll, SearchMatch, SearchQuery, SearchStatus, SelectionKind, SelectionRange, Side,
    TermEvent, TermSize, TerminalConfig, ViewportPoint,
};

/// Synchronized output hold timeout (SPEC 5.3).
pub(crate) const SYNC_TIMEOUT: Duration = Duration::from_millis(150);
/// Poll interval for finished image decodes.
const IMAGE_POLL: Duration = Duration::from_millis(4);

/// Processor timeout that is never pending: `vte` never buffers synchronized updates
/// (audit impact 2; the pre-parser consumes mode 2026 anyway).
#[derive(Debug, Default)]
pub(crate) struct NeverSync;

impl Timeout for NeverSync {
    fn set_timeout(&mut self, _duration: Duration) {}

    fn clear_timeout(&mut self) {}

    fn pending_timeout(&self) -> bool {
        false
    }
}

/// Engine output, in stream order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Output {
    /// Bytes for the PTY (reports).
    Pty(Vec<u8>),
    Event(TermEvent),
}

/// Search errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchError(pub String);

impl std::fmt::Display for SearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid search pattern: {}", self.0)
    }
}

impl std::error::Error for SearchError {}

type ClipboardFormatter = Arc<dyn Fn(&str) -> String + Sync + Send + 'static>;

/// Hyperlink interner: (id, uri) -> small number. Bounded; old numbers stop resolving.
#[derive(Debug, Default)]
pub(crate) struct Hyperlinks {
    by_key: HashMap<(String, String), u32>,
    /// Number -> (core id, URI).
    by_id: HashMap<u32, (String, String)>,
    next: u32,
}

impl Hyperlinks {
    const MAX: usize = 4096;

    fn intern(&mut self, id: &str, uri: &str) -> u32 {
        if let Some(&n) = self.by_key.get(&(id.to_owned(), uri.to_owned())) {
            return n;
        }
        if self.by_key.len() >= Self::MAX {
            self.by_key.clear();
            self.by_id.clear();
        }
        self.next = self.next.wrapping_add(1).max(1);
        self.by_key
            .insert((id.to_owned(), uri.to_owned()), self.next);
        self.by_id
            .insert(self.next, (id.to_owned(), uri.to_owned()));
        self.next
    }

    fn info(&self, number: u32) -> Option<HyperlinkInfo> {
        let (id, uri) = self.by_id.get(&number)?;
        Some(HyperlinkInfo {
            number,
            id: explicit_link_id(id),
            uri: uri.clone(),
        })
    }
}

/// The program's OSC 8 `id=`, or `None` for the id the core generates when there is none
/// (`<number>_alacritty`).
fn explicit_link_id(id: &str) -> Option<String> {
    let generated = id
        .strip_suffix("_alacritty")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    (!generated).then(|| id.to_owned())
}

/// Most matches kept for one viewport.
const VIEWPORT_MATCHES_MAX: usize = 1000;
/// Longest search pattern accepted.
const SEARCH_PATTERN_MAX: usize = 4096;

/// Cached match list over the whole buffer for the counter.
#[derive(Debug)]
struct SearchCount {
    version: u64,
    matches: Vec<LineRange>,
    capped: bool,
}

/// Compiled URL detector for one scheme set.
struct UrlDetector {
    schemes: Vec<String>,
    regex: Option<RegexSearch>,
}

/// Scrollback rows a grid digest covers (D-SS-79): older rows are not compared.
pub(crate) const DIGEST_HISTORY: usize = 1_000;

/// What the previous snapshot showed, for damage.
#[derive(Debug, Default)]
struct Previous {
    valid: bool,
    rows: usize,
    cols: usize,
    display_offset: usize,
    lines: Vec<LineInfo>,
    overrides: Vec<Option<Rgb>>,
}

pub(crate) struct Engine {
    term: Term<Listener>,
    processor: Processor<NeverSync>,
    pre: PreParser,
    st: CoreState,
    size: TermSize,
    config: TerminalConfig,
    sync_since: Option<Instant>,
    clipboard_loads: VecDeque<(ClipboardKind, ClipboardFormatter)>,
    previous: Previous,
    search: Option<RegexSearch>,
    /// Focused match in absolute line ids (stable while new output scrolls).
    focused: Option<LineRange>,
    search_count: Option<SearchCount>,
    /// Bumped whenever the content or the search changes (invalidates `search_count`).
    version: u64,
    urls: Option<UrlDetector>,
    cwd: Option<(Option<String>, String)>,
    /// Outputs produced outside `advance` (late image decodes), delivered by `take_outputs`.
    ready: Vec<Output>,
    /// Mirror mode (D-SS-9): the engine never produces a reply for the PTY. The caller's own
    /// writes (input, a confirmed OSC 52 answer) do not pass through here.
    mirror: bool,
    /// Replay mode (D-SS-18): a replay stream is being applied; every event is dropped.
    replaying: bool,
    /// The current title (OSC 0 / 2), kept for `replay`; the core does not expose it.
    title: Option<String>,
}

fn core_config(config: &TerminalConfig, lines: usize) -> Config {
    Config {
        scrolling_history: config.scrollback.min(MAX_SCROLLBACK) + handler::headroom(lines),
        kitty_keyboard: false,
        osc52: match (config.osc52_write, config.osc52_read) {
            (true, true) => Osc52::CopyPaste,
            (true, false) => Osc52::OnlyCopy,
            (false, true) => Osc52::OnlyPaste,
            (false, false) => Osc52::Disabled,
        },
        semantic_escape_chars: config.word_separators.clone(),
        ..Config::default()
    }
}

fn apply_image_config(pre: &mut PreParser, st: &mut CoreState, config: &TerminalConfig) {
    let img = config.images;
    pre.set_image_streams(
        img.enabled && img.kitty,
        img.enabled && img.iterm2,
        img.enabled && img.sixel,
        img.limits.max_payload_bytes(),
    );
    st.img.set_config(img);
}

fn core_size(size: TermSize) -> CoreSize {
    CoreSize::new(usize::from(size.cols), usize::from(size.rows))
}

pub(crate) fn window_size(size: TermSize) -> WindowSize {
    WindowSize {
        num_lines: size.rows,
        num_cols: size.cols,
        cell_width: size.cell_width,
        cell_height: size.cell_height,
    }
}

impl Engine {
    pub(crate) fn new(size: TermSize, config: TerminalConfig) -> Self {
        let size = size.sanitized();
        let lines = usize::from(size.rows);
        let listener = Listener::default();
        let mut st = CoreState::new(lines, config.scrollback.min(MAX_SCROLLBACK), &listener);
        st.marks_enabled = config.prompt_marks;
        let term = Term::new(core_config(&config, lines), &core_size(size), listener);
        let mut pre = PreParser::new();
        pre.set_osc52_max(config.osc52_max_bytes);
        apply_image_config(&mut pre, &mut st, &config);
        Self {
            term,
            processor: Processor::new(),
            pre,
            st,
            size,
            config,
            sync_since: None,
            clipboard_loads: VecDeque::new(),
            previous: Previous::default(),
            search: None,
            focused: None,
            search_count: None,
            version: 0,
            urls: None,
            cwd: None,
            ready: Vec::new(),
            mirror: false,
            replaying: false,
            title: None,
        }
    }

    /// Switches mirror mode (D-SS-9): replies for the PTY are dropped at the source.
    pub(crate) fn set_mirror(&mut self, mirror: bool) {
        self.mirror = mirror;
    }

    /// The empty engine a replay is built in (D-SS-18): size `size` (the size the stream was
    /// produced for, so it needs no clear and never emits `RIS`), every side effect suppressed
    /// until [`Engine::finish_replay`]. Config, the clear-fall switches and the erase serial
    /// carry over from this engine, which keeps serving frames meanwhile (D-SS-70).
    pub(crate) fn build_replay_engine(&mut self, size: TermSize) -> Engine {
        let mut fresh = Engine::new(size, self.config.clone());
        fresh.mirror = self.mirror;
        std::mem::swap(&mut fresh.st.fall, &mut self.st.fall);
        fresh.st.fall.pending.clear();
        fresh.st.erase_serial = self.st.erase_serial;
        fresh.st.status = crate::status::StatusStore::following(&self.st.status);
        fresh.replaying = true;
        fresh
    }

    /// Ends replay mode of an engine made by [`Engine::build_replay_engine`] (the `Live`
    /// frame): from now on its events are delivered, its first snapshot is a full one. Returns
    /// the program status it holds, for the pane to take over (FR-PS-2).
    pub(crate) fn finish_replay(&mut self) -> Option<crate::types::ProgramStatus> {
        self.replaying = false;
        self.st.fall.pending.clear();
        self.ready.clear();
        self.previous = Previous::default();
        self.st.status.mark_replayed();
        self.st.status.report()
    }

    /// A program's status is known (FR-PS-2).
    pub(crate) fn has_program_status(&self) -> bool {
        self.st.status.shown().is_some()
    }

    /// The grid size (columns, rows) the frames are drawn at.
    pub(crate) fn size(&self) -> TermSize {
        self.size
    }

    /// Parses `bytes`. Outputs (replies and events) are appended to `out` in stream order.
    pub(crate) fn advance(&mut self, bytes: &[u8], now: Instant, out: &mut Vec<Output>) {
        self.version = self.version.wrapping_add(1);
        self.st.fall.now = now;
        self.st.tracker.begin_batch();
        {
            let Self {
                pre,
                processor,
                term,
                st,
                size,
                sync_since,
                cwd,
                ..
            } = self;
            let mut sink = Apply {
                processor,
                term,
                st,
                size: *size,
                sync_since,
                cwd,
                now,
            };
            pre.feed(bytes, &mut sink);
        }
        if self.st.img.waiting() {
            self.st.img_pump();
        }
        self.check_consistency();
        let mut late = std::mem::take(&mut self.ready);
        late.append(out);
        *out = late;
        self.drain(out);
    }

    /// The pane's clear-fall switches and arming state (shared with `Terminal`).
    pub(crate) fn fall_control(&self) -> std::sync::Arc<crate::fall::FallControl> {
        std::sync::Arc::clone(&self.st.fall.ctl)
    }

    /// Moves the pending full-clear snapshots into `out` (replacing its content). Called on
    /// publish only.
    pub(crate) fn drain_clears(&mut self, out: &mut Vec<crate::fall::ClearSnapshot>) {
        out.clear();
        out.append(&mut self.st.fall.pending);
    }

    pub(crate) fn image_bytes(&self) -> usize {
        self.st.img.used_bytes()
    }

    pub(crate) fn images_waiting(&self) -> bool {
        self.st.img.waiting()
    }

    /// Outputs of image decodes that finished between reads.
    pub(crate) fn take_outputs(&mut self) -> Vec<Output> {
        std::mem::take(&mut self.ready)
    }

    /// Deadline for the next wakeup of the PTY thread: the synchronized-output timeout, or a
    /// short poll interval while image decodes are in flight.
    pub(crate) fn wake_deadline(&self) -> Option<Instant> {
        let poll = self.st.img.waiting().then(|| Instant::now() + IMAGE_POLL);
        match (self.sync_deadline(), poll) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Ends an expired synchronized-output hold. Returns `true` if a hold ended.
    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        if self.st.img.waiting() {
            self.version = self.version.wrapping_add(1);
            self.st.tracker.begin_batch();
            self.st.img_pump();
            let mut out = Vec::new();
            self.drain(&mut out);
            self.ready.append(&mut out);
        }
        if self.st.modes.sync
            && self
                .sync_since
                .is_some_and(|since| now.duration_since(since) >= SYNC_TIMEOUT)
        {
            self.end_sync();
            return true;
        }
        false
    }

    /// Deadline of the current synchronized-output hold.
    pub(crate) fn sync_deadline(&self) -> Option<Instant> {
        if self.st.modes.sync {
            self.sync_since.map(|since| since + SYNC_TIMEOUT)
        } else {
            None
        }
    }

    /// Snapshot publishing is held (between BSU and ESU).
    pub(crate) fn hold_active(&self) -> bool {
        self.st.modes.sync
    }

    fn end_sync(&mut self) {
        self.st.modes.sync = false;
        self.sync_since = None;
    }

    /// Debug assertion and recovery (SPEC 12 risk 12): the tracker must match the core.
    fn check_consistency(&mut self) {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let total = self.term.grid().total_lines();
        if self.st.tracker.len() != total {
            debug_assert_eq!(
                self.st.tracker.len(),
                total,
                "line tracker out of sync with the core"
            );
            // Conservative recovery: fresh ids, anchors dropped.
            self.st.tracker.renumber(total);
            self.st
                .img
                .drop_screen(&mut self.st.tracker, Screen::Primary);
            self.st.marks.retain(|m| m.screen != Screen::Primary);
        }
    }

    /// Moves queued items to `out`, resolving the core's callback events.
    fn drain(&mut self, out: &mut Vec<Output>) {
        let items: Vec<Pending> = self.st.queue.lock().drain(..).collect();
        let mut produced = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Pending::Reply(bytes) => produced.push(Output::Pty(bytes)),
                Pending::Event(event) => produced.push(Output::Event(event)),
                Pending::Core(event) => self.core_event(event, &mut produced),
            }
        }
        // D-SS-9: a mirror never answers a query; D-SS-18: a replay has no side effects. The
        // bookkeeping of `core_event` (title, pending OSC 52 reads) has already run.
        let (mirror, replaying) = (self.mirror, self.replaying);
        if mirror || replaying {
            produced.retain(|o| match o {
                Output::Pty(_) => !mirror && !replaying,
                Output::Event(_) => !replaying,
            });
        }
        out.append(&mut produced);
    }

    fn core_event(&mut self, event: Event, out: &mut Vec<Output>) {
        match event {
            Event::PtyWrite(text) => out.push(Output::Pty(text.into_bytes())),
            Event::TextAreaSizeRequest(format) => {
                out.push(Output::Pty(format(window_size(self.size)).into_bytes()));
            }
            Event::ColorRequest(index, format) => {
                let color = self.effective_color(index);
                out.push(Output::Pty(format(convert::core_rgb(color)).into_bytes()));
            }
            // SEC-8: titles leave the core as plain text (the length is capped by the
            // pre-parser, SEC-6).
            Event::Title(title) => {
                let title = crate::links::sanitize_text(&title, crate::preparse::TITLE_MAX);
                self.title = Some(title.clone());
                out.push(Output::Event(TermEvent::Title(title)));
            }
            Event::ResetTitle => {
                self.title = None;
                out.push(Output::Event(TermEvent::ResetTitle));
            }
            Event::Bell => out.push(Output::Event(TermEvent::Bell)),
            Event::ClipboardStore(kind, text) => {
                // SEC-2: size limit on the decoded text (invalid base64 or UTF-8 never gets
                // here: the core drops it).
                if self.config.osc52_write && text.len() <= self.config.osc52_max_bytes {
                    out.push(Output::Event(TermEvent::ClipboardStore(
                        clipboard_kind(kind),
                        text,
                    )));
                }
            }
            Event::ClipboardLoad(kind, format) => {
                // SEC-2: reads become a request event only; the reply is written solely by
                // `answer_clipboard_load` after the user confirmed.
                if self.config.osc52_read {
                    let kind = clipboard_kind(kind);
                    if self.clipboard_loads.len() >= 16 {
                        self.clipboard_loads.pop_front();
                    }
                    self.clipboard_loads.push_back((kind, format));
                    out.push(Output::Event(TermEvent::ClipboardLoadRequest(kind)));
                }
            }
            Event::CursorBlinkingChange => out.push(Output::Event(TermEvent::CursorBlinkingChange)),
            Event::MouseCursorDirty => out.push(Output::Event(TermEvent::MouseCursorDirty)),
            Event::Wakeup | Event::Exit | Event::ChildExit(_) => {}
        }
    }

    /// Answers the oldest pending OSC 52 read with `text` (after the user confirmed, SEC-2).
    pub(crate) fn answer_clipboard_load(&mut self, text: &str) -> Option<Vec<u8>> {
        if !self.config.osc52_read {
            self.clipboard_loads.clear();
            return None;
        }
        let (_, format) = self.clipboard_loads.pop_front()?;
        Some(format(text).into_bytes())
    }

    /// Drops the oldest pending OSC 52 read (the user declined); nothing is written.
    pub(crate) fn deny_clipboard_load(&mut self) {
        self.clipboard_loads.pop_front();
    }

    /// Pending OSC 52 reads.
    pub(crate) fn pending_clipboard_loads(&self) -> usize {
        self.clipboard_loads.len()
    }

    /// Replaces the palette that answers colour queries (FR-VT-5: the app passes the
    /// effective exact-mode colours).
    pub(crate) fn set_palette(&mut self, palette: Palette) {
        self.config.palette = palette;
    }

    /// Effective exact-mode colour of a slot (OSC override, else the palette).
    pub(crate) fn color(&self, index: usize) -> Rgb {
        self.effective_color(index)
    }

    /// Exact-mode colour of slot `index` (OSC override, else the configured palette).
    fn effective_color(&self, index: usize) -> Rgb {
        let colors = self.term.colors();
        if index < COLOR_SLOTS
            && let Some(c) = colors[index]
        {
            return convert::rgb(c);
        }
        self.config.palette.slot(index)
    }

    pub(crate) fn set_config(&mut self, config: TerminalConfig) {
        let limit = config.scrollback.min(MAX_SCROLLBACK);
        self.st.history_limit = limit;
        self.st.marks_enabled = config.prompt_marks;
        if !config.prompt_marks {
            self.st.marks.clear();
            self.st.saved_marks.clear();
        }
        self.pre.set_osc52_max(config.osc52_max_bytes);
        apply_image_config(&mut self.pre, &mut self.st, &config);
        if !config.osc52_read {
            self.clipboard_loads.clear();
        }
        self.version = self.version.wrapping_add(1);
        self.config = config;
        let lines = self.term.screen_lines();
        if !self.term.mode().contains(TermMode::ALT_SCREEN) {
            let mut wrapper = Wrapper {
                term: &mut self.term,
                st: &mut self.st,
            };
            wrapper.trim();
        }
        // `set_options` sends a title event; drop it (the title did not change).
        self.term.set_options(core_config(&self.config, lines));
        self.st.primary_max_history = limit + handler::headroom(lines);
        if let Some(mut h) = self.st.hidden {
            // `set_options` trims the hidden primary history too.
            let max = self.st.primary_max_history;
            if h.history > max {
                let evicted = self.st.tracker.evict_front(h.history - max);
                self.st.prune_marks(&evicted);
                h.history = max;
                self.st.hidden = Some(h);
            }
        }
        self.st
            .queue
            .lock()
            .retain(|p| !matches!(p, Pending::Core(Event::Title(_) | Event::ResetTitle)));
        self.check_consistency();
    }

    /// Resizes the grid (reflow on a column change) keeping line identity (SPEC 5.3).
    pub(crate) fn resize(&mut self, size: TermSize) {
        let size = size.sanitized();
        let old = self.size;
        self.size = size;
        self.version = self.version.wrapping_add(1);
        // The hold ends on resize.
        self.end_sync();
        if old.rows == size.rows && old.cols == size.cols {
            return;
        }
        self.st.tracker.begin_batch();
        let new_lines = usize::from(size.rows);
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            // Rows first (replayed exactly on the hidden primary grid's ids), then columns
            // (the hidden primary grid reflows: its ids are rebuilt when it returns).
            if old.rows != size.rows {
                self.term.resize(core_size(TermSize {
                    cols: old.cols,
                    ..size
                }));
                self.st.resize_hidden_rows(new_lines);
            }
            if old.cols != size.cols {
                self.term.resize(core_size(size));
                self.st.alt_resized = true;
            }
            self.st.tracker.alt_resize(new_lines);
            self.st
                .img
                .drop_screen(&mut self.st.tracker, Screen::Alternate);
        } else {
            // Rows first, then columns, as two core resizes: the row step keeps every id
            // (exact), the column step reflows with anchors converted for that step alone.
            if old.rows != size.rows {
                self.resize_primary(TermSize {
                    cols: old.cols,
                    ..size
                });
            }
            if old.cols != size.cols {
                self.resize_primary(size);
            }
        }
        self.st.region = (0, new_lines);
        self.st.img.drop_dead_anchors(&mut self.st.tracker);
        self.check_consistency();
    }

    fn resize_primary(&mut self, size: TermSize) {
        let old_lines = self.term.screen_lines();
        let new_lines = usize::from(size.rows);
        let limit = self.st.history_limit;
        let max = limit + handler::headroom(old_lines.max(new_lines));
        self.term.grid_mut().update_history(max);
        self.st.primary_max_history = max;
        let cols_changed = self.term.columns() != usize::from(size.cols);
        if cols_changed {
            handler::save_marks_logical(&self.term, &mut self.st);
        }
        self.term.resize(core_size(size));
        if cols_changed {
            handler::rebuild_primary(&self.term, &mut self.st);
        } else {
            // Row-only: rows pushed into history keep their ids (they are at the top), rows
            // discarded below the cursor retire theirs, added rows get fresh ids.
            let total = self.term.grid().total_lines();
            self.st.tracker.set_len_at_bottom(total);
        }
        let mut wrapper = Wrapper {
            term: &mut self.term,
            st: &mut self.st,
        };
        wrapper.trim();
    }

    /// Clears the scrollback as ED 3 does (Cmd+K, SCR-10); the screen is left to the
    /// application (the app sends `^L` so the shell redraws).
    pub(crate) fn clear_history(&mut self) {
        use alacritty_terminal::vte::ansi::{ClearMode, Handler as _};
        self.version = self.version.wrapping_add(1);
        let mut wrapper = Wrapper {
            term: &mut self.term,
            st: &mut self.st,
        };
        wrapper.clear_screen(ClearMode::Saved);
    }

    fn alt(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    fn viewport_to_point(&self, p: ViewportPoint) -> Point {
        let grid = self.term.grid();
        let offset = i64::try_from(grid.display_offset()).unwrap_or(0);
        let top = -i64::try_from(grid.history_size()).unwrap_or(0);
        let bottom = i64::try_from(grid.screen_lines()).unwrap_or(1) - 1;
        let line = (p.row - offset).clamp(top, bottom);
        let col = p.col.min(grid.columns() - 1);
        Point::new(Line(i32::try_from(line).unwrap_or(0)), Column(col))
    }

    fn point_to_viewport(&self, p: Point) -> ViewportPoint {
        let offset = i64::try_from(self.term.grid().display_offset()).unwrap_or(0);
        ViewportPoint {
            row: i64::from(p.line.0) + offset,
            col: p.column.0,
        }
    }

    /// Rows scrolled back into history (0 = live view).
    pub(crate) fn display_offset(&self) -> usize {
        self.term.grid().display_offset()
    }

    pub(crate) fn scroll(&mut self, scroll: Scroll) {
        let s = match scroll {
            Scroll::Lines(n) => CoreScroll::Delta(n),
            Scroll::PageUp => CoreScroll::PageUp,
            Scroll::PageDown => CoreScroll::PageDown,
            Scroll::Top => CoreScroll::Top,
            Scroll::Bottom => CoreScroll::Bottom,
        };
        self.term.scroll_display(s);
    }

    /// Scrolls the previous (`up`) or next prompt (OSC 133 `A`) to the top of the viewport.
    /// Returns `false` when there is none (no shell integration, alternate screen).
    pub(crate) fn jump_to_prompt(&mut self, up: bool) -> bool {
        if self.alt() {
            return false;
        }
        let hist = self.term.grid().history_size();
        let offset = self.term.grid().display_offset();
        let top = hist - offset.min(hist);
        let indices = self
            .st
            .marks
            .iter()
            .filter(|m| m.screen == Screen::Primary && m.kind == PromptMarkKind::PromptStart)
            .filter_map(|m| self.st.tracker.index_of(m.id));
        let target = if up {
            indices.filter(|&i| i < top).max()
        } else {
            indices.filter(|&i| i > top).min()
        };
        let Some(target) = target else {
            return false;
        };
        let new_offset = hist.saturating_sub(target);
        let delta = i64::try_from(new_offset).unwrap_or(0) - i64::try_from(offset).unwrap_or(0);
        if delta == 0 {
            // The next prompt is already as far up as the live view allows.
            return false;
        }
        self.term
            .scroll_display(CoreScroll::Delta(i32::try_from(delta).unwrap_or(0)));
        true
    }

    /// Output range of a command (FR-SH-1): from its `C` mark to the row before the next
    /// `D` / `A` mark (or that mark's own column when it is mid-row). `at` picks the command
    /// whose prompt, input or output contains that row; `None` picks the last finished one.
    /// A command still running reaches up to the cursor. `None` for no marks, the alternate
    /// screen, a row outside any command, or a command without output.
    pub(crate) fn command_output(&self, at: Option<LineId>) -> Option<LineRange> {
        if self.alt() || at.is_some_and(|l| l.screen != Screen::Primary) {
            return None;
        }
        let at = match at {
            Some(id) => Some(self.st.tracker.index_of(id.value)?),
            None => None,
        };
        let grid = self.term.grid();
        let cols = grid.columns();
        let cursor = (
            grid.history_size() + line_index(grid.cursor.point.line.0),
            grid.cursor.point.column.0,
        );
        let marks: Vec<(PromptMarkKind, usize, usize)> = self
            .st
            .marks
            .iter()
            .filter(|m| m.screen == Screen::Primary)
            .filter_map(|m| {
                self.st
                    .tracker
                    .index_of(m.id)
                    .map(|index| (m.kind, index, m.col))
            })
            .collect();
        let mut chosen = None;
        for (k, &(kind, c_row, c_col)) in marks.iter().enumerate() {
            if kind != PromptMarkKind::OutputStart {
                continue;
            }
            let first = marks[..k]
                .iter()
                .rev()
                .find(|m| m.0 == PromptMarkKind::PromptStart)
                .map_or(c_row, |m| m.1);
            let end = marks[k + 1..]
                .iter()
                .find(|m| {
                    matches!(
                        m.0,
                        PromptMarkKind::CommandEnd(_) | PromptMarkKind::PromptStart
                    )
                })
                .map(|&(_, row, col)| (row, col));
            let candidate = (c_row, c_col, end.unwrap_or(cursor), end.is_some(), first);
            // The closing mark's row starts the next prompt when it sits at column 0, so
            // that row belongs to the next command.
            let (e_row, e_col) = candidate.2;
            let last_row = if e_col == 0 && e_row > c_row {
                e_row - 1
            } else {
                e_row
            };
            match at {
                Some(row) if (candidate.4..=last_row).contains(&row) => {
                    chosen = Some(candidate);
                    break;
                }
                None if candidate.3 => chosen = Some(candidate),
                _ => {}
            }
        }
        let (c_row, c_col, (e_row, e_col), _, _) = chosen?;
        // The row of the closing mark belongs to the output only up to its column.
        let (end_row, end_col) = if e_col == 0 && e_row > c_row {
            (e_row - 1, cols.saturating_sub(1))
        } else if e_col > 0 {
            (e_row, e_col - 1)
        } else {
            return None;
        };
        if (end_row, end_col) < (c_row, c_col) {
            return None;
        }
        let point = |row: usize, col: usize| {
            self.st.tracker.get(row).map(|meta| LinePoint {
                line: LineId {
                    screen: Screen::Primary,
                    value: meta.id,
                },
                col,
            })
        };
        Some(LineRange {
            start: point(c_row, c_col)?,
            end: point(end_row, end_col)?,
        })
    }

    pub(crate) fn start_selection(&mut self, kind: SelectionKind, at: ViewportPoint, side: Side) {
        let ty = match kind {
            SelectionKind::Simple => SelectionType::Simple,
            SelectionKind::Block => SelectionType::Block,
            SelectionKind::Semantic => SelectionType::Semantic,
            SelectionKind::Lines => SelectionType::Lines,
        };
        let point = self.viewport_to_point(at);
        self.term.selection = Some(Selection::new(ty, point, core_side(side)));
    }

    pub(crate) fn update_selection(&mut self, to: ViewportPoint, side: Side) {
        let point = self.viewport_to_point(to);
        if let Some(selection) = self.term.selection.as_mut() {
            selection.update(point, core_side(side));
        }
    }

    pub(crate) fn clear_selection(&mut self) {
        self.term.selection = None;
    }

    pub(crate) fn selection_text(&self) -> Option<String> {
        self.term.selection_to_string()
    }

    pub(crate) fn set_search(&mut self, pattern: Option<&str>) -> Result<(), SearchError> {
        self.install_search(pattern)
    }

    /// Literal or regex search with an explicit case mode (FR-SEA-1); an empty pattern
    /// clears the search.
    pub(crate) fn set_search_query(
        &mut self,
        query: Option<&SearchQuery>,
    ) -> Result<(), SearchError> {
        let pattern = query.filter(|q| !q.pattern.is_empty()).map(|q| {
            let body = if q.regex {
                q.pattern.clone()
            } else {
                crate::links::escape_regex(&q.pattern)
            };
            // An inline flag overrides the core's smart case for the whole pattern.
            let flag = if q.case_sensitive { "(?-i)" } else { "(?i)" };
            format!("{flag}{body}")
        });
        self.install_search(pattern.as_deref())
    }

    fn install_search(&mut self, pattern: Option<&str>) -> Result<(), SearchError> {
        self.focused = None;
        self.search_count = None;
        self.search = match pattern {
            None => None,
            Some(p) if p.len() > SEARCH_PATTERN_MAX => {
                return Err(SearchError("pattern too long".to_owned()));
            }
            Some(p) => Some(RegexSearch::new(p).map_err(|e| SearchError(e.to_string()))?),
        };
        Ok(())
    }

    /// Core point of a cell anchored to a line id, if the line is still on this screen.
    fn line_point_to_point(&self, p: LinePoint) -> Option<Point> {
        let grid = self.term.grid();
        let col = p.col.min(grid.columns() - 1);
        let line = match (p.line.screen, self.alt()) {
            (Screen::Alternate, true) => {
                let row = usize::try_from(p.line.value).ok()?;
                (row < grid.screen_lines()).then(|| to_i32(row))?
            }
            (Screen::Primary, false) => {
                let index = self.st.tracker.index_of(p.line.value)?;
                to_i32(index) - to_i32(grid.history_size())
            }
            _ => return None,
        };
        Some(Point::new(Line(line), Column(col)))
    }

    fn point_to_line_point(&self, p: Point) -> LinePoint {
        LinePoint {
            line: self.line_info(p.line).id,
            col: p.column.0,
        }
    }

    fn match_to_range(&self, m: &Match) -> LineRange {
        LineRange {
            start: self.point_to_line_point(*m.start()),
            end: self.point_to_line_point(*m.end()),
        }
    }

    fn range_to_viewport(&self, r: LineRange) -> Option<SearchMatch> {
        Some(SearchMatch {
            start: self.point_to_viewport(self.line_point_to_point(r.start)?),
            end: self.point_to_viewport(self.line_point_to_point(r.end)?),
        })
    }

    /// Moves to the next match from the focused match (or the cursor), wrapping around the
    /// buffer, and scrolls it into view.
    fn search_step(&mut self, direction: Direction) -> Option<LineRange> {
        let focused = self.focused.and_then(|r| {
            Some((
                self.line_point_to_point(r.start)?,
                self.line_point_to_point(r.end)?,
            ))
        });
        let cursor = self.term.grid().cursor.point;
        // From a focused match the search starts one cell past it, so the match itself is
        // not found again; `Boundary::None` wraps around the buffer.
        let (origin, dir, side) = match (direction, focused) {
            (Direction::Forward, Some((_, end))) => (
                end.add(&self.term, Boundary::None, 1),
                CoreDirection::Right,
                CoreSide::Left,
            ),
            (Direction::Backward, Some((start, _))) => (
                start.sub(&self.term, Boundary::None, 1),
                CoreDirection::Left,
                CoreSide::Right,
            ),
            (Direction::Forward, None) => (cursor, CoreDirection::Right, CoreSide::Left),
            (Direction::Backward, None) => (cursor, CoreDirection::Left, CoreSide::Right),
        };
        let regex = self.search.as_mut()?;
        let found = self.term.search_next(regex, origin, dir, side, None)?;
        self.term.scroll_to_point(*found.start());
        let range = self.match_to_range(&found);
        self.focused = Some(range);
        Some(range)
    }

    pub(crate) fn search_next(&mut self, direction: Direction) -> Option<SearchMatch> {
        let range = self.search_step(direction)?;
        self.range_to_viewport(range)
    }

    pub(crate) fn search_next_range(&mut self, direction: Direction) -> Option<LineRange> {
        self.search_step(direction)
    }

    /// The focused match, if its lines still exist.
    pub(crate) fn search_focused(&self) -> Option<LineRange> {
        self.focused
            .filter(|r| self.line_point_to_point(r.start).is_some())
    }

    /// Viewport rows as core points, widened to whole logical lines (so a match that starts
    /// on a soft-wrapped row above or ends below the viewport is found).
    fn viewport_logical_bounds(&self) -> (Point, Point, Line, Line) {
        let grid = self.term.grid();
        let rows = grid.screen_lines();
        let offset = grid.display_offset();
        let top = Line(-to_i32(offset));
        let bottom = Line(to_i32(rows) - 1 - to_i32(offset));
        let start = self.term.line_search_left(Point::new(top, Column(0)));
        let end = self
            .term
            .line_search_right(Point::new(bottom, grid.last_column()));
        (start, end, top, bottom)
    }

    /// Matches intersecting the viewport, in reading order (at most 1000).
    fn viewport_matches(&mut self) -> Vec<Match> {
        let (start, end, top, bottom) = self.viewport_logical_bounds();
        let Some(regex) = self.search.as_mut() else {
            return Vec::new();
        };
        RegexIter::new(start, end, CoreDirection::Right, &self.term, regex)
            .filter(|m| m.end().line >= top && m.start().line <= bottom)
            .take(VIEWPORT_MATCHES_MAX)
            .collect()
    }

    /// Matches intersecting the viewport in absolute line ids.
    pub(crate) fn search_viewport_matches(&mut self) -> Vec<LineRange> {
        let matches = self.viewport_matches();
        matches.iter().map(|m| self.match_to_range(m)).collect()
    }

    /// Match counter over screen and scrollback (recomputed after new output).
    pub(crate) fn search_status(&mut self) -> SearchStatus {
        if self.search.is_none() {
            return SearchStatus::default();
        }
        if self
            .search_count
            .as_ref()
            .is_none_or(|c| c.version != self.version)
        {
            let grid = self.term.grid();
            let start = Point::new(grid.topmost_line(), Column(0));
            let end = Point::new(grid.bottommost_line(), grid.last_column());
            let mut found = Vec::new();
            if let Some(regex) = self.search.as_mut() {
                found.extend(
                    RegexIter::new(start, end, CoreDirection::Right, &self.term, regex)
                        .take(SEARCH_COUNT_MAX + 1),
                );
            }
            let capped = found.len() > SEARCH_COUNT_MAX;
            found.truncate(SEARCH_COUNT_MAX);
            let matches = found.iter().map(|m| self.match_to_range(m)).collect();
            self.search_count = Some(SearchCount {
                version: self.version,
                matches,
                capped,
            });
        }
        let focused = self.search_focused();
        self.search_count
            .as_ref()
            .map_or_else(SearchStatus::default, |c| SearchStatus {
                total: c.matches.len(),
                capped: c.capped,
                focused: focused.and_then(|f| c.matches.iter().position(|m| *m == f)),
            })
    }

    pub(crate) fn hyperlink(&self, id: u32) -> Option<String> {
        self.st
            .hyperlinks
            .by_id
            .get(&id)
            .map(|(_, uri)| uri.clone())
    }

    pub(crate) fn hyperlink_info(&self, number: u32) -> Option<HyperlinkInfo> {
        self.st.hyperlinks.info(number)
    }

    /// Clickable links in the viewport (FR-LNK-1, SEC-4): OSC 8 hyperlinks whose URI the
    /// policy allows, then URLs detected in the text over logical lines (soft-wrapped rows
    /// joined), skipping text that already is an OSC 8 link.
    pub(crate) fn detect_links(&mut self, policy: &LinkPolicy) -> Vec<DetectedLink> {
        let mut links = self.osc8_links(policy);
        if !policy.detect_urls {
            // `links.detect_urls = false`: plain-text URLs are not links; OSC 8 links stay.
            return links;
        }
        let schemes = crate::links::policy_schemes(policy);
        if self.urls.as_ref().is_none_or(|u| u.schemes != schemes) {
            let regex = crate::links::url_pattern(&schemes).and_then(|p| RegexSearch::new(&p).ok());
            self.urls = Some(UrlDetector { schemes, regex });
        }
        let (start, end, top, bottom) = self.viewport_logical_bounds();
        let Some(regex) = self.urls.as_mut().and_then(|u| u.regex.as_mut()) else {
            return links;
        };
        let found: Vec<Match> = RegexIter::new(start, end, CoreDirection::Right, &self.term, regex)
            .filter(|m| m.end().line >= top && m.start().line <= bottom)
            .take(VIEWPORT_MATCHES_MAX)
            .collect();
        let cols = self.term.columns();
        for m in found {
            let (first, mut last) = (*m.start(), *m.end());
            // Too long before trimming: skipped without building or scanning the text (a
            // character takes at most two cells, so more than 2 * max cells is over the limit).
            let rows = usize::try_from(last.line.0 - first.line.0).unwrap_or(0);
            let cells = (rows * cols + last.column.0 + 1).saturating_sub(first.column.0);
            if cells > 2 * crate::links::DETECTED_URL_MAX {
                continue;
            }
            let text = self.term.bounds_to_string(first, last);
            if text.len() > crate::links::DETECTED_URL_MAX || self.has_hyperlink(first, last) {
                continue;
            }
            let mut text = text;
            let trim = crate::links::trailing_trim(&text);
            for _ in 0..trim {
                last = self.step_back(last);
                text.pop();
            }
            if text.len() > crate::links::DETECTED_URL_MAX || last < first {
                continue;
            }
            if let Some(target) = crate::links::check_link(&text, policy) {
                links.push(DetectedLink {
                    start: self.point_to_viewport(first),
                    end: self.point_to_viewport(last),
                    uri: text,
                    target,
                    source: LinkSource::Detected,
                });
            }
        }
        links
    }

    /// Some cell of `first..=last` (reading order) is part of an OSC 8 link.
    fn has_hyperlink(&self, first: Point, last: Point) -> bool {
        let mut p = first;
        loop {
            if self.term.grid()[p].hyperlink().is_some() {
                return true;
            }
            if p >= last {
                return false;
            }
            p = p.add(&self.term, Boundary::None, 1);
        }
    }

    /// The cell of the character before `p` (skipping wide-char spacers).
    fn step_back(&self, p: Point) -> Point {
        let mut p = p.sub(&self.term, Boundary::None, 1);
        while self.term.grid()[p]
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            p = p.sub(&self.term, Boundary::None, 1);
        }
        p
    }

    /// Runs of OSC 8 cells in the viewport (a run continues over a soft wrap).
    fn osc8_links(&mut self, policy: &LinkPolicy) -> Vec<DetectedLink> {
        let grid = self.term.grid();
        let rows = grid.screen_lines();
        let cols = grid.columns();
        let offset = grid.display_offset();
        let mut runs: Vec<(Point, Point, alacritty_terminal::term::cell::Hyperlink)> = Vec::new();
        let mut open = false;
        for vrow in 0..rows {
            let line = Line(to_i32(vrow) - to_i32(offset));
            let row = &grid[line];
            for col in 0..cols {
                let point = Point::new(line, Column(col));
                match row[Column(col)].hyperlink() {
                    Some(link) => match runs.last_mut() {
                        Some((_, end, prev)) if open && *prev == link => *end = point,
                        _ => {
                            runs.push((point, point, link));
                            open = true;
                        }
                    },
                    None => open = false,
                }
            }
            if !row[grid.last_column()].flags.contains(Flags::WRAPLINE) {
                open = false;
            }
        }
        runs.into_iter()
            .filter_map(|(start, end, link)| {
                let target = crate::links::check_link(link.uri(), policy)?;
                Some(DetectedLink {
                    start: self.point_to_viewport(start),
                    end: self.point_to_viewport(end),
                    uri: link.uri().to_owned(),
                    target,
                    source: LinkSource::Osc8,
                })
            })
            .collect()
    }

    pub(crate) fn cwd(&self) -> Option<(Option<String>, String)> {
        self.cwd.clone()
    }

    pub(crate) fn evicted(&self) -> u64 {
        self.st.tracker.evicted()
    }

    pub(crate) fn input_modes(&self) -> InputModes {
        let mode = *self.term.mode();
        let alt = mode.contains(TermMode::ALT_SCREEN);
        let modes = &self.st.modes;
        let mouse = if modes.x10_mouse {
            MouseMode::X10
        } else if mode.contains(TermMode::MOUSE_MOTION) {
            MouseMode::Motion
        } else if mode.contains(TermMode::MOUSE_DRAG) {
            MouseMode::Drag
        } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
            MouseMode::Click
        } else {
            MouseMode::None
        };
        let mouse_encoding = if modes.sgr_pixels {
            MouseEncoding::SgrPixels
        } else if mode.contains(TermMode::SGR_MOUSE) {
            MouseEncoding::Sgr
        } else if mode.contains(TermMode::UTF8_MOUSE) {
            MouseEncoding::Utf8
        } else {
            MouseEncoding::Default
        };
        InputModes {
            mouse,
            mouse_encoding,
            bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            focus_reporting: mode.contains(TermMode::FOCUS_IN_OUT),
            app_cursor: mode.contains(TermMode::APP_CURSOR),
            app_keypad: mode.contains(TermMode::APP_KEYPAD),
            alternate_scroll: mode.contains(TermMode::ALTERNATE_SCROLL),
            line_feed_new_line: mode.contains(TermMode::LINE_FEED_NEW_LINE),
            alt_screen: alt,
            reverse_video: modes.reverse_video,
            kitty_flags: modes.kitty_flags(alt),
            modify_other_keys: modes.modify_other_keys,
        }
    }

    /// Line info of the row at core `line`.
    fn line_info(&self, line: Line) -> LineInfo {
        if self.alt() {
            let row = line_index(line.0);
            return LineInfo {
                id: LineId {
                    screen: Screen::Alternate,
                    value: row as u64,
                },
                generation: self.st.tracker.alt_generation(row),
            };
        }
        let hist = self.term.grid().history_size();
        let index =
            usize::try_from(i64::from(line.0) + i64::try_from(hist).unwrap_or(0)).unwrap_or(0);
        let meta = self.st.tracker.get(index).unwrap_or(crate::lines::RowMeta {
            id: u64::MAX,
            generation: 0,
        });
        LineInfo {
            id: LineId {
                screen: Screen::Primary,
                value: meta.id,
            },
            generation: meta.generation,
        }
    }

    /// Copies the viewport into `s` (SPEC 5.5: the only work done under the renderer's lock).
    pub(crate) fn snapshot_into(&mut self, s: &mut Snapshot) {
        let Self { term, st, .. } = self;
        let hyperlinks = &mut st.hyperlinks;
        let grid = term.grid();
        let rows = grid.screen_lines();
        let cols = grid.columns();
        let offset = grid.display_offset();
        s.rows = rows;
        s.cols = cols;
        s.cells.clear();
        s.cells.reserve(rows * cols);
        s.zerowidth.clear();
        let mut last_link: Option<(alacritty_terminal::term::cell::Hyperlink, u32)> = None;
        for vrow in 0..rows {
            let line = Line(to_i32(vrow) - to_i32(offset));
            for cell in &grid[line][..] {
                s.cells.push(convert_cell(
                    cell,
                    &mut s.zerowidth,
                    hyperlinks,
                    &mut last_link,
                ));
            }
        }

        s.hyperlinks.clear();
        let mut prev = 0;
        for cell in &s.cells {
            let n = cell.hyperlink;
            if n != 0 && n != prev && !s.hyperlinks.iter().any(|h| h.number == n) {
                s.hyperlinks.extend(hyperlinks.info(n));
            }
            prev = n;
        }

        s.lines.clear();
        for vrow in 0..rows {
            let line = Line(to_i32(vrow) - to_i32(offset));
            let info = self.line_info(line);
            s.lines.push(info);
        }

        let term = &self.term;
        let grid = term.grid();
        let cursor = grid.cursor.point;
        let style = term.cursor_style();
        let mode = *term.mode();
        let vrow = i64::from(cursor.line.0) + i64::try_from(offset).unwrap_or(0);
        s.cursor = CursorState {
            row: usize::try_from(vrow).ok().filter(|&r| r < rows),
            col: cursor.column.0,
            shape: convert::cursor_shape(style.shape),
            visible: mode.contains(TermMode::SHOW_CURSOR),
            blinking: style.blinking,
        };
        s.modes = self.input_modes();
        s.cursor_style_requested = self.st.cursor_style_set;
        s.cursor_blink_requested = self.st.cursor_blink;
        s.display_offset = offset;
        s.erase_serial = self.st.erase_serial;
        s.history_size = grid.history_size();

        s.selection = term
            .selection
            .as_ref()
            .and_then(|sel| sel.to_range(term))
            .map(|r| SelectionRange {
                start: self.point_to_viewport(r.start),
                end: self.point_to_viewport(r.end),
                block: r.is_block,
            });

        self.snapshot_search(s);
        self.snapshot_marks(s);
        s.images.clear();
        {
            let screen = if self.term.mode().contains(TermMode::ALT_SCREEN) {
                Screen::Alternate
            } else {
                Screen::Primary
            };
            let (lo, hi) = s
                .lines
                .iter()
                .filter(|l| l.id.screen == screen)
                .fold((u64::MAX, 0), |(lo, hi), l| {
                    (lo.min(l.id.value), hi.max(l.id.value))
                });
            if lo <= hi {
                s.images = self.st.img.views(screen, lo, hi);
            }
        }

        let colors = self.term.colors();
        s.color_overrides.clear();
        s.color_overrides
            .extend((0..COLOR_SLOTS).map(|i| colors[i].map(convert::rgb)));

        s.damage = self.damage(s);
    }

    fn snapshot_search(&mut self, s: &mut Snapshot) {
        s.search_matches.clear();
        s.focused_match = None;
        if self.search.is_some() {
            let matches = self.viewport_matches();
            s.search_matches.extend(matches.iter().map(|m| SearchMatch {
                start: self.point_to_viewport(*m.start()),
                end: self.point_to_viewport(*m.end()),
            }));
            s.focused_match = self
                .search_focused()
                .and_then(|r| self.range_to_viewport(r));
        }
    }

    fn snapshot_marks(&self, s: &mut Snapshot) {
        s.prompt_marks.clear();
        s.prompt_rows.clear();
        if !self.st.marks.is_empty() {
            let alt = self.alt();
            let screen = if alt {
                Screen::Alternate
            } else {
                Screen::Primary
            };
            let visible: std::collections::HashSet<u64> = s
                .lines
                .iter()
                .filter(|l| l.id.screen == screen)
                .map(|l| l.id.value)
                .collect();
            s.prompt_marks.extend(
                self.st
                    .marks
                    .iter()
                    .filter(|m| m.screen == screen && visible.contains(&m.id))
                    .map(|m| m.public()),
            );
            self.snapshot_prompt_rows(s, screen);
        }
    }

    /// Fills `Snapshot::prompt_rows`: per marked viewport row the kind and whether its
    /// command failed. A command is the marks from one `A` to the next; the exit status is
    /// on its `D`, found by a pass from the newest mark back.
    fn snapshot_prompt_rows(&self, s: &mut Snapshot, screen: Screen) {
        let rows: std::collections::HashMap<u64, usize> = s
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.id.screen == screen)
            .map(|(row, l)| (l.id.value, row))
            .collect();
        let mut failed_ahead = false;
        let mut found: Vec<PromptRowMark> = Vec::new();
        for m in self.st.marks.iter().rev().filter(|m| m.screen == screen) {
            if let PromptMarkKind::CommandEnd(status) = m.kind {
                failed_ahead = status.is_some_and(|code| code != 0);
            }
            if let Some(&row) = rows.get(&m.id) {
                found.push(PromptRowMark {
                    row,
                    kind: m.kind,
                    failed: failed_ahead,
                });
            }
            if m.kind == PromptMarkKind::PromptStart {
                failed_ahead = false;
            }
        }
        // `found` is newest first; a row keeps its highest-priority kind (A, C, B, D).
        let rank = |k: PromptMarkKind| match k {
            PromptMarkKind::PromptStart => 0,
            PromptMarkKind::OutputStart => 1,
            PromptMarkKind::CommandStart => 2,
            PromptMarkKind::CommandEnd(_) => 3,
        };
        found.sort_by_key(|r| (r.row, rank(r.kind)));
        found.dedup_by_key(|r| r.row);
        s.prompt_rows = found;
    }

    fn damage(&mut self, s: &Snapshot) -> Damage {
        let prev = &mut self.previous;
        let full = !prev.valid
            || prev.rows != s.rows
            || prev.cols != s.cols
            || prev.display_offset != s.display_offset
            || prev.overrides != s.color_overrides;
        let damage = if full {
            Damage::Full
        } else {
            let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
            for (row, (a, b)) in prev.lines.iter().zip(&s.lines).enumerate() {
                if a != b {
                    match ranges.last_mut() {
                        Some(r) if r.end == row => r.end = row + 1,
                        _ => ranges.push(row..row + 1),
                    }
                }
            }
            Damage::Rows(ranges)
        };
        prev.valid = true;
        prev.rows = s.rows;
        prev.cols = s.cols;
        prev.display_offset = s.display_offset;
        prev.lines.clone_from(&s.lines);
        prev.overrides.clone_from(&s.color_overrides);
        damage
    }

    /// Forces the next snapshot to report full damage.
    pub(crate) fn invalidate_damage(&mut self) {
        self.previous.valid = false;
    }

    /// The core terminal (crate tests only).
    #[cfg(test)]
    pub(crate) fn term(&self) -> &Term<Listener> {
        &self.term
    }

    /// The wrapper state (crate tests only).
    #[cfg(test)]
    pub(crate) fn core_state(&self) -> &CoreState {
        &self.st
    }

    /// The tracked title (crate tests only).
    #[cfg(test)]
    pub(crate) fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn kitty_depth(&self) -> usize {
        self.st.modes.kitty_depth(self.alt())
    }

    /// Digest of what a reflow can change (D-SS-79): dimensions, scrollback length, both
    /// cursors, scroll region, modes, and every cell (character, flags, colours) of the screen
    /// and the newest [`DIGEST_HISTORY`] scrollback rows. Equal digests at one stream position
    /// mean the mirror and the server show the same grid; not a cryptographic hash. `None` on
    /// the alternate screen: the hidden primary grid (and its scrollback) is not reachable
    /// without swapping, so there the plain D-SS-69 verdict applies.
    pub(crate) fn grid_digest(&self) -> Option<u64> {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        fn wide(v: usize) -> u64 {
            u64::try_from(v).unwrap_or(u64::MAX)
        }
        fn colour(c: CoreColor) -> u64 {
            match c {
                CoreColor::Named(n) => n as u64,
                CoreColor::Spec(rgb) => {
                    1 << 32 | u64::from(rgb.r) << 16 | u64::from(rgb.g) << 8 | u64::from(rgb.b)
                }
                CoreColor::Indexed(i) => 2 << 32 | u64::from(i),
            }
        }
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let mut h: u64 = 0;
        let mut eat = |v: u64| h = (h.rotate_left(5) ^ v).wrapping_mul(K);
        let grid = self.term.grid();
        let hist = grid.history_size();
        let screen = grid.screen_lines();
        eat(wide(grid.columns()));
        eat(wide(screen));
        eat(wide(hist));
        // The state a size can change and later output depends on (D-SS-69): both cursors with
        // their pending wrap, the scroll region and the modes.
        for cursor in [&grid.cursor, &grid.saved_cursor] {
            eat(u64::from(cursor.point.line.0.cast_unsigned()));
            eat(wide(cursor.point.column.0));
            eat(u64::from(cursor.input_needs_wrap));
        }
        eat(wide(self.st.region.0));
        eat(wide(self.st.region.1));
        eat(u64::from(self.term.mode().bits()));
        for n in -to_i32(hist.min(DIGEST_HISTORY))..to_i32(screen) {
            let row = &grid[Line(n)];
            // A wrap flag counts only on the last column, where it joins the row to the next:
            // the core leaves stale ones mid-row when the alternate screen is widened (it is
            // not reflowed), and a replay does not rebuild those.
            for c in &row[..] {
                let flags = (c.flags - Flags::WRAPLINE).bits();
                // A tab is kept in its cell for copying; a replay writes the space it shows.
                let ch = if c.c == '\t' { ' ' } else { c.c };
                eat(u64::from(u32::from(ch)) | u64::from(flags) << 32);
                eat(colour(c.fg) ^ colour(c.bg).rotate_left(29));
            }
            eat(u64::from(
                row[grid.last_column()].flags.contains(Flags::WRAPLINE),
            ));
        }
        Some(h)
    }

    /// Every row of the active screen and its scrollback, oldest first, as (text, wraps):
    /// wide-character spacers skipped, zero-width marks kept, tabs and other control
    /// characters mapped to a space / dropped, trailing blanks kept (the caller joins wrapped
    /// rows and trims). Read-only; never moves the viewport.
    pub(crate) fn buffer_rows(&self) -> Vec<(String, bool)> {
        let grid = self.term.grid();
        let hist = to_i32(grid.history_size());
        let screen = to_i32(grid.screen_lines());
        (-hist..screen)
            .map(|n| {
                let row = &grid[Line(n)];
                let mut text = String::new();
                for c in &row[..] {
                    if c.flags
                        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                    {
                        continue;
                    }
                    match c.c {
                        '\t' => text.push(' '),
                        ch if ch.is_control() => {}
                        ch => text.push(ch),
                    }
                    if let Some(zw) = c.zerowidth() {
                        text.extend(zw.iter().filter(|z| !z.is_control()));
                    }
                }
                let wraps = row[grid.last_column()].flags.contains(Flags::WRAPLINE);
                (text, wraps)
            })
            .collect()
    }

    /// Every primary row as (id, text, wraps), oldest first (tests).
    #[cfg(test)]
    pub(crate) fn primary_rows(&self) -> Vec<(u64, String, bool)> {
        let grid = self.term.grid();
        let hist = grid.history_size();
        (0..grid.total_lines())
            .map(|index| {
                let line = Line(to_i32(index) - to_i32(hist));
                let row = &grid[line];
                let mut text: String = row[..]
                    .iter()
                    .filter(|c| {
                        !c.flags
                            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                    })
                    .map(|c| c.c)
                    .collect();
                text.truncate(text.trim_end().len());
                let wraps = row[grid.last_column()].flags.contains(Flags::WRAPLINE);
                let id = self.st.tracker.get(index).map_or(u64::MAX, |m| m.id);
                (id, text, wraps)
            })
            .collect()
    }

    /// Prompt mark anchors as (row index from the oldest row, column) (tests).
    #[cfg(test)]
    pub(crate) fn mark_positions(&self) -> Vec<(usize, usize)> {
        self.st
            .marks
            .iter()
            .filter(|m| m.screen == Screen::Primary)
            .filter_map(|m| self.st.tracker.index_of(m.id).map(|i| (i, m.col)))
            .collect()
    }
}

fn core_side(side: Side) -> CoreSide {
    match side {
        Side::Left => CoreSide::Left,
        Side::Right => CoreSide::Right,
    }
}

/// SEC-2: every OSC 52 selector (`c`, `p`, `s`) maps to the system clipboard; macOS has no
/// separate selection pasteboard.
fn clipboard_kind(_kind: ClipboardType) -> ClipboardKind {
    ClipboardKind::Clipboard
}

#[inline]
pub(crate) fn convert_cell(
    cell: &CoreCell,
    zerowidth: &mut Vec<char>,
    links: &mut Hyperlinks,
    last_link: &mut Option<(alacritty_terminal::term::cell::Hyperlink, u32)>,
) -> Cell {
    let mut out = Cell {
        // The core stores tab characters in the cells a tab spans (for copying); they render
        // as blanks.
        ch: if cell.c == '\t' { ' ' } else { cell.c },
        fg: convert::color(cell.fg),
        bg: convert::color(cell.bg),
        underline_color: None,
        flags: convert::flags(cell.flags),
        hyperlink: 0,
        zw_start: 0,
        zw_len: 0,
    };
    if cell.extra.is_some() {
        if let Some(zw) = cell.zerowidth() {
            out.zw_start = u32::try_from(zerowidth.len()).unwrap_or(u32::MAX);
            let n = zw.len().min(usize::from(u16::MAX));
            out.zw_len = u16::try_from(n).unwrap_or(u16::MAX);
            zerowidth.extend_from_slice(&zw[..n]);
        }
        out.underline_color = cell.underline_color().map(convert::color);
        if let Some(link) = cell.hyperlink() {
            let id = match last_link {
                Some((prev, id)) if *prev == link => *id,
                _ => {
                    let id = links.intern(link.id(), link.uri());
                    *last_link = Some((link, id));
                    id
                }
            };
            out.hyperlink = id;
        }
    }
    out
}

/// Applies the pre-parser output: forwards to `vte`, handles consumed sequences.
pub(crate) struct Apply<'a> {
    pub(crate) processor: &'a mut Processor<NeverSync>,
    pub(crate) term: &'a mut Term<Listener>,
    pub(crate) st: &'a mut CoreState,
    pub(crate) size: TermSize,
    pub(crate) sync_since: &'a mut Option<Instant>,
    pub(crate) cwd: &'a mut Option<(Option<String>, String)>,
    pub(crate) now: Instant,
}

impl Sink for Apply<'_> {
    fn forward(&mut self, bytes: &[u8]) {
        let mut wrapper = Wrapper {
            term: self.term,
            st: self.st,
        };
        self.processor.advance(&mut wrapper, bytes);
    }

    fn event(&mut self, event: PreEvent) {
        match event {
            PreEvent::Sync(true) => {
                // A nested BSU restarts nothing.
                if !self.st.modes.sync {
                    self.st.modes.sync = true;
                    *self.sync_since = Some(self.now);
                }
            }
            PreEvent::Sync(false) => {
                self.st.modes.sync = false;
                *self.sync_since = None;
            }
            PreEvent::SyncQuery => {
                let state = if self.st.modes.sync { 1 } else { 2 };
                self.st.reply(format!("\x1b[?2026;{state}$y").into_bytes());
            }
            PreEvent::XtVersion => {
                self.st
                    .reply(format!("\x1bP>|Inkterm {}\x1b\\", crate::VERSION).into_bytes());
            }
            PreEvent::CellSizeReport => {
                let reply = format!("\x1b[6;{};{}t", self.size.cell_height, self.size.cell_width);
                self.st.reply(reply.into_bytes());
            }
            PreEvent::Decrqss(request) => {
                let reply = decrqss(self.term, self.st, request.as_deref());
                self.st.reply(reply);
            }
            PreEvent::XtGetTcap(request) => {
                for reply in crate::reports::xtgettcap(request.as_deref()) {
                    self.st.reply(reply);
                }
            }
            PreEvent::Osc7(url) => {
                if let Some((host, path)) = crate::reports::parse_cwd_url(&url) {
                    *self.cwd = Some((host.clone(), path.clone()));
                    self.st.emit(TermEvent::Cwd { host, path });
                }
            }
            PreEvent::CurrentDir(value) => {
                if let Ok(path) = String::from_utf8(value)
                    && path.starts_with('/')
                    && !path.chars().any(char::is_control)
                {
                    *self.cwd = Some((None, path.clone()));
                    self.st.emit(TermEvent::Cwd { host: None, path });
                }
            }
            PreEvent::Osc133(payload) => self.prompt_mark(&payload),
            PreEvent::Osc7501(payload) => self.program_status(&payload),
            PreEvent::SoftReset => self.soft_reset(),
            PreEvent::ExtendedCursorReport => {
                // DECXCPR, same coordinates as our CPR (origin-relative under DECOM). No page
                // parameter: the core's DA2 does not claim a VT400 level.
                let (line, col) = crate::handler::cursor_report_position(self.term, &*self.st);
                let reply = format!("\x1b[?{line};{col}R");
                self.st.reply(reply.into_bytes());
            }
            PreEvent::ImageDiscarded(protocol) => self.st.emit(TermEvent::ImageDiscarded(protocol)),
            PreEvent::Kitty(payload) => self.kitty_apc(&payload),
            PreEvent::KittyOverflow => self.kitty_overflow(),
            PreEvent::Iterm(ev) => self.iterm_event(ev),
            PreEvent::Sixel(ev) => self.sixel_event(ev),
            PreEvent::Decrqcra(params) => {
                #[cfg(feature = "esctest-harness")]
                {
                    let reply = crate::reports::decrqcra(self.term, self.st.region, &params);
                    self.st.reply(reply);
                }
                #[cfg(not(feature = "esctest-harness"))]
                let _ = params;
            }
        }
    }
}

impl Apply<'_> {
    /// DECSTR: modes, margins, attributes, charsets and the saved cursor back to their
    /// defaults; the cursor position and the screen content stay.
    fn soft_reset(&mut self) {
        use alacritty_terminal::vte::ansi::{
            Attr, CharsetIndex, Handler, Mode, NamedMode, NamedPrivateMode, PrivateMode,
            StandardCharset,
        };
        let point = self.term.grid().cursor.point;
        let mut w = Wrapper {
            term: self.term,
            st: self.st,
        };
        w.set_private_mode(PrivateMode::Named(NamedPrivateMode::ShowCursor));
        w.unset_private_mode(PrivateMode::Named(NamedPrivateMode::Origin));
        w.unset_private_mode(PrivateMode::Named(NamedPrivateMode::CursorKeys));
        w.unset_mode(Mode::Named(NamedMode::Insert));
        w.unset_keypad_application_mode();
        w.set_scrolling_region(1, None);
        w.terminal_attribute(Attr::Reset);
        for index in [
            CharsetIndex::G0,
            CharsetIndex::G1,
            CharsetIndex::G2,
            CharsetIndex::G3,
        ] {
            w.configure_charset(index, StandardCharset::Ascii);
        }
        w.set_active_charset(CharsetIndex::G0);
        let grid = self.term.grid_mut();
        grid.cursor.point = point;
        grid.cursor.input_needs_wrap = false;
        grid.saved_cursor = alacritty_terminal::grid::Cursor::default();
    }

    /// OSC 7501: a status report, or the query a program detects the protocol with.
    fn program_status(&mut self, payload: &[u8]) {
        use crate::status::{Report, parse};
        match parse(payload) {
            Some(Report::Query) => self.st.reply(crate::status::QUERY_REPLY.to_vec()),
            Some(Report::Set { id, record }) => self.st.status.set(id, record),
            Some(Report::Clear { id }) => self.st.status.clear(&id),
            None => return,
        }
        self.st.status_changed();
    }

    fn prompt_mark(&mut self, payload: &[u8]) {
        let mut parts = payload.split(|&b| b == b';');
        let kind = match parts.next() {
            Some(b"A") => PromptMarkKind::PromptStart,
            Some(b"B") => PromptMarkKind::CommandStart,
            Some(b"C") => PromptMarkKind::OutputStart,
            Some(b"D") => {
                let status = parts
                    .next()
                    .and_then(|s| std::str::from_utf8(s).ok())
                    .and_then(|s| s.parse::<i32>().ok());
                PromptMarkKind::CommandEnd(status)
            }
            _ => return,
        };
        match kind {
            PromptMarkKind::PromptStart => {
                // An `A` that clears a pending `C` ends the command without a `D`.
                if self.st.output_started {
                    self.st.emit(TermEvent::CommandRunning { running: false });
                }
                self.st.cmd_start = None;
                self.st.output_started = false;
                self.st.status.end_running();
                self.st.status_changed();
            }
            PromptMarkKind::CommandStart => {
                self.st.cmd_start.get_or_insert(self.now);
            }
            PromptMarkKind::OutputStart => {
                self.st.cmd_start = Some(self.now);
                self.st.output_started = true;
                self.st.emit(TermEvent::CommandRunning { running: true });
            }
            PromptMarkKind::CommandEnd(status) => {
                self.st.emit(TermEvent::CommandRunning { running: false });
                let ran = std::mem::take(&mut self.st.output_started);
                if let Some(start) = self.st.cmd_start.take() {
                    self.st.emit(TermEvent::CommandFinished {
                        status,
                        ran,
                        duration: self.now.saturating_duration_since(start),
                    });
                }
            }
        }
        if !self.st.marks_enabled {
            return;
        }
        let grid = self.term.grid();
        let line = line_index(grid.cursor.point.line.0);
        let col = grid.cursor.point.column.0;
        let alt = self.term.mode().contains(TermMode::ALT_SCREEN);
        let (screen, id) = if alt {
            (Screen::Alternate, line as u64)
        } else {
            let index = grid.history_size() + line;
            match self.st.tracker.get(index) {
                Some(meta) => (Screen::Primary, meta.id),
                None => return,
            }
        };
        let mark = StoredMark {
            kind,
            screen,
            id,
            col,
        };
        // A prompt that is redrawn in place (fish repaints it on every keystroke: A, B, A, B)
        // repeats marks on its row; one entry each is enough.
        if self
            .st
            .marks
            .iter()
            .rev()
            .take_while(|m| m.screen == mark.screen && m.id == mark.id)
            .any(|m| *m == mark)
        {
            return;
        }
        self.st.add_mark(mark);
        self.st.emit(TermEvent::PromptMark(mark.public()));
    }
}

/// DECRQSS reply for the current state; the request text is never echoed (SEC-1).
fn decrqss(term: &Term<Listener>, st: &CoreState, request: Option<&[u8]>) -> Vec<u8> {
    let value = match request {
        Some(b"m") => Some(format!("{}m", sgr_state(&term.grid().cursor.template))),
        Some(b" q") => {
            use alacritty_terminal::vte::ansi::CursorShape as S;
            let style = term.cursor_style();
            let base = match style.shape {
                S::Block | S::HollowBlock | S::Hidden => 1,
                S::Underline => 3,
                S::Beam => 5,
            };
            let ps = if style.blinking { base } else { base + 1 };
            Some(format!("{ps} q"))
        }
        Some(b"r") => Some(format!("{};{}r", st.region.0 + 1, st.region.1)),
        _ => None,
    };
    match value {
        Some(v) => format!("\x1bP1$r{v}\x1b\\").into_bytes(),
        None => b"\x1bP0$r\x1b\\".to_vec(),
    }
}

/// SGR parameters reproducing the cursor template.
fn sgr_state(template: &CoreCell) -> String {
    let mut out = String::from("0");
    let f = template.flags;
    let pairs = [
        (Flags::BOLD, "1"),
        (Flags::DIM, "2"),
        (Flags::ITALIC, "3"),
        (Flags::UNDERLINE, "4"),
        (Flags::DOUBLE_UNDERLINE, "4:2"),
        (Flags::UNDERCURL, "4:3"),
        (Flags::DOTTED_UNDERLINE, "4:4"),
        (Flags::DASHED_UNDERLINE, "4:5"),
        (Flags::INVERSE, "7"),
        (Flags::HIDDEN, "8"),
        (Flags::STRIKEOUT, "9"),
    ];
    for (flag, code) in pairs {
        if f.contains(flag) {
            out.push(';');
            out.push_str(code);
        }
    }
    push_color(&mut out, template.fg, 30, 90, 38);
    push_color(&mut out, template.bg, 40, 100, 48);
    if let Some(c) = template.underline_color() {
        push_color(&mut out, c, 0, 0, 58);
    }
    out
}

fn push_color(out: &mut String, color: CoreColor, base: u8, bright: u8, extended: u8) {
    use std::fmt::Write;
    match color {
        CoreColor::Named(n) => {
            let i = n as usize;
            if base != 0 && i < 8 {
                let _ = write!(out, ";{}", usize::from(base) + i);
            } else if base != 0 && (8..16).contains(&i) {
                let _ = write!(out, ";{}", usize::from(bright) + i - 8);
            } else if !matches!(n, CoreNamed::Foreground | CoreNamed::Background) && i < 256 {
                let _ = write!(out, ";{extended}:5:{i}");
            }
        }
        CoreColor::Indexed(i) => {
            let _ = write!(out, ";{extended}:5:{i}");
        }
        CoreColor::Spec(c) => {
            let _ = write!(out, ";{extended}:2::{}:{}:{}", c.r, c.g, c.b);
        }
    }
}

#[cfg(test)]
mod command_running_tests {
    use crate::{TermEvent, TermSize, Terminal, TerminalConfig};

    const A: &str = "\x1b]133;A\x07";
    const B: &str = "\x1b]133;B\x07";
    const C: &str = "\x1b]133;C\x07";
    const D: &str = "\x1b]133;D;0\x07";

    /// The `running` flag of every `CommandRunning` event, in stream order.
    fn running(events: &[TermEvent]) -> Vec<bool> {
        events
            .iter()
            .filter_map(|e| match e {
                TermEvent::CommandRunning { running } => Some(*running),
                _ => None,
            })
            .collect()
    }

    fn term(prompt_marks: bool) -> Terminal {
        let config = TerminalConfig {
            prompt_marks,
            ..TerminalConfig::default()
        };
        Terminal::headless(TermSize::new(6, 40), config)
    }

    #[test]
    fn command_running_is_sent_with_prompt_marks_off() {
        let t = term(false);
        t.feed(format!("{A}$ {B}ls\r\n{C}out\r\n{D}").as_bytes());
        assert_eq!(running(&t.take_events()), [true, false]);
    }

    #[test]
    fn command_running_is_sent_with_prompt_marks_on() {
        let t = term(true);
        t.feed(format!("{A}$ {B}ls\r\n{C}out\r\n{D}").as_bytes());
        assert_eq!(running(&t.take_events()), [true, false]);
    }

    #[test]
    fn redrawn_prompt_after_c_clears_running() {
        let t = term(true);
        t.feed(format!("{A}$ {B}x\r\n{C}").as_bytes());
        assert_eq!(running(&t.take_events()), [true]);
        // A redraw (A after C, no D): the pending command ends here.
        t.feed(format!("{A}$ ").as_bytes());
        assert_eq!(running(&t.take_events()), [false]);
    }

    #[test]
    fn a_without_pending_c_sends_nothing() {
        let t = term(true);
        t.feed(format!("{A}$ {B}\r\n").as_bytes());
        assert!(running(&t.take_events()).is_empty());
    }

    #[test]
    fn d_without_c_still_sends_not_running() {
        let t = term(false);
        t.feed(D.as_bytes());
        assert_eq!(running(&t.take_events()), [false]);
    }

    #[test]
    fn c_twice_is_not_de_duplicated() {
        let t = term(true);
        t.feed(format!("{C}{C}").as_bytes());
        assert_eq!(running(&t.take_events()), [true, true]);
    }
}
