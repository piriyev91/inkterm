//! Engine side of the image protocols (SPEC 4.8, 5.4): per-pane image state (store, parsers,
//! decode pool, ordered command queue) and the glue that applies image events at their
//! stream position (cursor, placements, replies).
//!
//! Ordering: every image command becomes a queue entry. Decoding runs on the pool, so an entry
//! waits for its result; entries behind it wait too (a `put` after a `transmit` of the same
//! image sees the image, a delete after a display removes it). Cursor movement and the cell
//! span happen at the command's stream position (the span comes from the image header, never
//! from the decoded pixels); only the registration of the placement is deferred, at the
//! recorded anchor. Erase hooks null the anchor of waiting entries, so a placement whose cells
//! were erased in the meantime is never created.

use std::collections::{HashSet, VecDeque};

use alacritty_terminal::grid::Dimensions as _;
use alacritty_terminal::vte::ansi::Handler as _;

use crate::engine::Apply;
use crate::handler::{CoreState, Wrapper, row_id};
use crate::images::decode::encoded_dimensions;
use crate::images::iterm::{Dim, FileStream, ItermImage};
use crate::images::kitty::{Assembler, Command, Control, Outcome, RawImage};
use crate::images::sixel::SixelDecoder;
use crate::images::{
    DecodeOutcome, DecodePool, DeleteSpec, ImageError, ImageStore, Placement, resolve_crop,
    resolve_dest, resolve_span,
};
use crate::lines::LineTracker;
use crate::preparse::{ItermEv, ItermKind, SixelEv};
use crate::types::{ImageConfig, ImageCrop, ImagePlacement, LineId, Screen};

/// Longest `MultipartFile=` argument list kept.
const ARGS_MAX: usize = 4096;
/// Commands waiting in the queue at most (SEC-6: no unbounded buffering).
const QUEUE_MAX: usize = 64;

#[derive(Debug)]
enum Action {
    Transmit {
        ctl: Control,
        place: Option<Placement>,
    },
    Put {
        ctl: Control,
        place: Option<Placement>,
    },
    Delete {
        spec: Option<DeleteSpec>,
    },
    Query {
        ctl: Control,
    },
    /// Decoded pixels of an iTerm2 image or a sixel; stored only together with the placement.
    Inline {
        place: Option<Placement>,
    },
}

#[derive(Debug)]
struct Queued {
    /// Decode job in flight; `None` for entries that need no decoding.
    token: Option<u64>,
    outcome: Option<DecodeOutcome>,
    action: Action,
    /// Pixel size of a transmission (for a `put` that follows before the decode is done).
    dims: Option<(u32, u32)>,
    /// Decoded bytes this entry holds or will hold (counted against the queue budget).
    cost: usize,
}

enum ItermCur {
    Direct(Option<FileStream>),
    Args(Option<Vec<u8>>),
    Part,
    End,
}

/// Per-pane image state.
pub(crate) struct ImageState {
    cfg: ImageConfig,
    store: ImageStore,
    kitty: Assembler,
    iterm_cur: Option<ItermCur>,
    iterm_multi: Option<FileStream>,
    sixel: Option<SixelDecoder>,
    pool: Option<DecodePool>,
    queue: VecDeque<Queued>,
    next_token: u64,
    /// Auto-id images of iTerm2 / sixel: freed when their last placement goes.
    inline_ids: HashSet<u32>,
}

impl std::fmt::Debug for ImageState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageState")
            .field("enabled", &self.cfg.enabled)
            .field("placements", &self.store.placement_count())
            .field("queued", &self.queue.len())
            .finish_non_exhaustive()
    }
}

fn touch_rows(tracker: &mut LineTracker, line: LineId, rows: u16) {
    for k in 0..u64::from(rows) {
        let id = line.value + k;
        match line.screen {
            Screen::Primary => {
                if let Some(i) = tracker.index_of(id) {
                    tracker.touch(i);
                }
            }
            Screen::Alternate => tracker.alt_touch(usize::try_from(id).unwrap_or(usize::MAX)),
        }
    }
}

impl ImageState {
    pub(crate) fn new() -> Self {
        let cfg = ImageConfig::default();
        Self {
            store: ImageStore::new(cfg.limits),
            kitty: Assembler::new(cfg.limits),
            cfg,
            iterm_cur: None,
            iterm_multi: None,
            sixel: None,
            pool: None,
            queue: VecDeque::new(),
            next_token: 1,
            inline_ids: HashSet::new(),
        }
    }

    pub(crate) fn set_config(&mut self, cfg: ImageConfig) {
        self.store.set_limits(cfg.limits);
        self.kitty.set_limits(cfg.limits);
        if !cfg.enabled {
            self.clear_all();
        }
        self.cfg = cfg;
    }

    /// DA1 advertises sixel only while images are on.
    pub(crate) fn advertises_sixel(&self) -> bool {
        self.cfg.enabled && self.cfg.sixel
    }

    /// Anything to keep consistent with the grid (placements or waiting commands).
    pub(crate) fn active(&self) -> bool {
        self.store.placement_count() > 0 || !self.queue.is_empty()
    }

    /// Decode jobs are in flight.
    pub(crate) fn waiting(&self) -> bool {
        self.queue
            .iter()
            .any(|q| q.token.is_some() && q.outcome.is_none())
    }

    pub(crate) fn used_bytes(&self) -> usize {
        self.store.used_bytes()
    }

    pub(crate) fn clear_all(&mut self) {
        self.store.clear();
        if let Some(pool) = self.pool.as_mut() {
            for q in &self.queue {
                if let Some(t) = q.token {
                    pool.cancel(t);
                }
            }
        }
        self.queue.clear();
        self.inline_ids.clear();
        self.kitty.reset();
        self.iterm_cur = None;
        self.iterm_multi = None;
        self.sixel = None;
    }

    /// Whether a command with `cost` decoded bytes may wait in the queue: at most `QUEUE_MAX`
    /// entries, and the waiting bytes stay within the pane's memory limit (one entry alone is
    /// always admitted; the store refuses it if it does not fit).
    fn admit(&self, cost: usize) -> Result<(), ImageError> {
        let load: usize = self.queue.iter().map(|q| q.cost).sum();
        if self.queue.len() >= QUEUE_MAX
            || (load > 0 && load.saturating_add(cost) > self.cfg.limits.memory_limit)
        {
            return Err(ImageError::Busy);
        }
        Ok(())
    }

    /// Frees inline images (iTerm2, sixel) that lost their last placement.
    fn free_orphans(&mut self, removed: &[Placement]) {
        let mut ids: Vec<u32> = removed.iter().map(|p| p.image_id).collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            if self.inline_ids.contains(&id)
                && !self.store.placements().iter().any(|p| p.image_id == id)
            {
                self.store.delete(&DeleteSpec::Id {
                    id,
                    placement: None,
                    free: true,
                });
                self.inline_ids.remove(&id);
            }
        }
    }

    fn start_decode(&mut self, raw: RawImage) -> Result<u64, ImageError> {
        let limits = self.cfg.limits;
        let token = self.next_token;
        self.next_token += 1;
        let pool = self.pool.get_or_insert_with(DecodePool::new);
        match raw {
            RawImage::Pixels {
                data,
                width,
                height,
                alpha,
            } => pool.submit_raw(token, data, width, height, alpha, limits),
            RawImage::Encoded(bytes) => pool.submit_encoded(token, bytes, limits),
        }
        .map_err(|_| ImageError::Busy)?;
        Ok(token)
    }

    pub(crate) fn poll(&mut self) {
        let Some(pool) = self.pool.as_mut() else {
            return;
        };
        for (token, outcome) in pool.poll() {
            if let Some(q) = self.queue.iter_mut().find(|q| q.token == Some(token)) {
                q.outcome = Some(outcome);
            }
        }
    }

    /// Executes the ready entries at the front of the queue.
    pub(crate) fn run(&mut self, tracker: &mut LineTracker, replies: &mut Vec<Vec<u8>>) {
        while let Some(front) = self.queue.front() {
            if front.token.is_some() && front.outcome.is_none() {
                break;
            }
            let Some(q) = self.queue.pop_front() else {
                break;
            };
            self.execute(q, tracker, replies);
        }
    }

    fn place(
        &mut self,
        id: u32,
        mut pl: Placement,
        tracker: &mut LineTracker,
    ) -> Result<(), ImageError> {
        if pl.line.screen == Screen::Primary && tracker.index_of(pl.line.value).is_none() {
            // The anchor row is gone (history eviction, reflow): never draw a stale image.
            return Ok(());
        }
        pl.image_id = id;
        self.store.place(pl)?;
        touch_rows(tracker, pl.line, pl.rows);
        Ok(())
    }

    fn execute(&mut self, q: Queued, tracker: &mut LineTracker, replies: &mut Vec<Vec<u8>>) {
        let mut send = |r: Option<crate::images::kitty::Reply>| {
            if let Some(r) = r {
                replies.push(r.encode());
            }
        };
        match q.action {
            Action::Transmit { ctl, place } => match q.outcome {
                Some(DecodeOutcome::Done(img)) => {
                    let id = (ctl.image_id != 0).then_some(ctl.image_id);
                    let number = (ctl.number != 0).then_some(ctl.number);
                    match self.store.insert(id, number, img) {
                        Ok(id) => {
                            let r = match place {
                                Some(pl) => self.place(id, pl, tracker),
                                None => Ok(()),
                            };
                            send(ctl.reply_for(r));
                        }
                        Err(e) => send(ctl.reply_err(e)),
                    }
                }
                Some(DecodeOutcome::Failed(e)) => send(ctl.reply_err(e)),
                None => {}
            },
            Action::Put { ctl, place } => {
                let Some(pl) = place else { return };
                let id = if ctl.image_id != 0 {
                    Some(ctl.image_id)
                } else {
                    self.store.id_for_number(ctl.number)
                };
                match id {
                    Some(id) => {
                        let r = self.place(id, pl, tracker);
                        send(ctl.reply_for(r));
                    }
                    None => send(ctl.reply_err(ImageError::NotFound)),
                }
            }
            Action::Delete { spec } => {
                let Some(spec) = spec else { return };
                let before: Vec<Placement> = self.store.placements().to_vec();
                if self.store.delete(&spec) > 0 {
                    for p in &before {
                        touch_rows(tracker, p.line, p.rows);
                    }
                }
                self.free_orphans(&before);
            }
            Action::Query { ctl } => match q.outcome {
                Some(DecodeOutcome::Done(_)) => send(ctl.reply_ok()),
                Some(DecodeOutcome::Failed(e)) => send(ctl.reply_err(e)),
                None => {}
            },
            Action::Inline { place } => {
                if let (Some(DecodeOutcome::Done(img)), Some(pl)) = (q.outcome, place)
                    && let Ok(id) = self.store.insert(None, None, img)
                {
                    let store = &self.store;
                    self.inline_ids.retain(|i| store.has_image(*i));
                    self.inline_ids.insert(id);
                    let _ = self.place(id, pl, tracker);
                    self.free_orphans(&[Placement { image_id: id, ..pl }]);
                }
            }
        }
    }

    /// Removes the placements (stored and waiting) for which `hit` is true.
    pub(crate) fn damage(&mut self, tracker: &mut LineTracker, hit: impl Fn(&Placement) -> bool) {
        let removed = self.store.drain_placements(&hit);
        for p in &removed {
            touch_rows(tracker, p.line, p.rows);
        }
        self.free_orphans(&removed);
        for q in &mut self.queue {
            if let Action::Transmit { place, .. }
            | Action::Put { place, .. }
            | Action::Inline { place } = &mut q.action
                && place.as_ref().is_some_and(&hit)
            {
                *place = None;
            }
        }
    }

    /// Cells `from..to` of `line` were erased or overwritten.
    pub(crate) fn damage_span(
        &mut self,
        tracker: &mut LineTracker,
        line: LineId,
        from: usize,
        to: usize,
    ) {
        self.damage(tracker, |p| p.overlaps_span(line, from, to));
    }

    /// Whole rows with ids `lo..=hi` were erased or their content moved.
    pub(crate) fn damage_ids(
        &mut self,
        tracker: &mut LineTracker,
        screen: Screen,
        lo: u64,
        hi: u64,
    ) {
        self.damage(tracker, |p| p.overlaps_ids(screen, lo, hi));
    }

    /// Drops every placement of a screen (screen switch, reflow, reset).
    pub(crate) fn drop_screen(&mut self, tracker: &mut LineTracker, screen: Screen) {
        if self.active() {
            self.damage(tracker, |p| p.line.screen == screen);
        }
    }

    /// Rows left history: placements anchored on them go.
    pub(crate) fn prune_evicted(&mut self, evicted: &[u64]) {
        if !self.active() || evicted.is_empty() {
            return;
        }
        let set: HashSet<u64> = evicted.iter().copied().collect();
        let hit = |p: &Placement| p.line.screen == Screen::Primary && set.contains(&p.line.value);
        let removed = self.store.drain_placements(hit);
        self.free_orphans(&removed);
        for q in &mut self.queue {
            if let Action::Transmit { place, .. }
            | Action::Put { place, .. }
            | Action::Inline { place } = &mut q.action
                && place.as_ref().is_some_and(hit)
            {
                *place = None;
            }
        }
    }

    /// Drops primary placements whose anchor row no longer exists in the tracker.
    pub(crate) fn drop_dead_anchors(&mut self, tracker: &mut LineTracker) {
        if !self.active() {
            return;
        }
        let mut anchors: Vec<u64> = self
            .store
            .placements()
            .iter()
            .filter(|p| p.line.screen == Screen::Primary)
            .map(|p| p.line.value)
            .collect();
        anchors.sort_unstable();
        anchors.dedup();
        let dead: HashSet<u64> = anchors
            .into_iter()
            .filter(|id| tracker.index_of(*id).is_none())
            .collect();
        if !dead.is_empty() {
            self.damage(tracker, |p| {
                p.line.screen == Screen::Primary && dead.contains(&p.line.value)
            });
        }
    }

    /// Placements of `screen` that touch the rows `lo..=hi`, for the snapshot. Drawn images
    /// count as used (LRU).
    pub(crate) fn views(&mut self, screen: Screen, lo: u64, hi: u64) -> Vec<ImagePlacement> {
        let ids: Vec<u32> = self
            .store
            .placements()
            .iter()
            .filter(|p| p.overlaps_ids(screen, lo, hi))
            .map(|p| p.image_id)
            .collect();
        for id in ids {
            self.store.touch(id);
        }
        self.store.views(|p| p.overlaps_ids(screen, lo, hi))
    }

    fn dims_of(&self, ctl: &Control) -> Option<(u32, u32)> {
        let id = if ctl.image_id != 0 {
            Some(ctl.image_id)
        } else {
            self.store.id_for_number(ctl.number)
        };
        if let Some(size) = id.and_then(|id| self.store.image_size(id)) {
            return Some(size);
        }
        self.queue.iter().rev().find_map(|q| match &q.action {
            Action::Transmit { ctl: c, .. }
                if (ctl.image_id != 0 && c.image_id == ctl.image_id)
                    || (ctl.image_id == 0 && ctl.number != 0 && c.number == ctl.number) =>
            {
                q.dims
            }
            _ => None,
        })
    }
}

impl CoreState {
    /// Polls the decode pool, runs the ready commands and queues their replies.
    pub(crate) fn img_pump(&mut self) {
        let mut replies = Vec::new();
        self.img.poll();
        self.img.run(&mut self.tracker, &mut replies);
        for bytes in replies {
            self.reply(bytes);
        }
    }
}

fn nz(v: u32) -> Option<u32> {
    (v > 0).then_some(v)
}

fn source_dims(raw: &RawImage) -> Result<(u32, u32), ImageError> {
    match raw {
        RawImage::Pixels { width, height, .. } => Ok((*width, *height)),
        RawImage::Encoded(bytes) => encoded_dimensions(bytes),
    }
}

impl Apply<'_> {
    fn cell(&self) -> (u32, u32) {
        (
            u32::from(self.size.cell_width.max(1)),
            u32::from(self.size.cell_height.max(1)),
        )
    }

    fn cursor_anchor(&self) -> Option<(LineId, usize)> {
        let p = self.term.grid().cursor.point;
        let line = row_id(
            self.term,
            &self.st.tracker,
            crate::handler::line_index(p.line.0),
        )?;
        Some((line, p.column.0))
    }

    fn cursor_line(&self) -> usize {
        crate::handler::line_index(self.term.grid().cursor.point.line.0)
    }

    /// `n` line feeds. Returns how many rows the content under the cursor moved up without
    /// its row ids following (alternate screen, regions not at the top): 0 otherwise.
    fn feed_lines(&mut self, n: usize) -> usize {
        let start = self.cursor_line();
        let positional = self
            .term
            .mode()
            .contains(alacritty_terminal::term::TermMode::ALT_SCREEN)
            || self.st.region.0 > 0;
        let mut w = Wrapper {
            term: self.term,
            st: self.st,
        };
        for _ in 0..n {
            w.linefeed();
        }
        let moved = self.cursor_line().saturating_sub(start);
        if positional {
            n.saturating_sub(moved)
        } else {
            0
        }
    }

    /// Moves the anchor of `place` (set when the cursor was on screen line `from`) with the
    /// content that `shift` rows scrolled up. `false`: it scrolled off the screen.
    fn reanchor(&self, place: &mut Placement, from: usize, shift: usize) -> bool {
        if shift == 0 {
            return true;
        }
        let Some(row) = from.checked_sub(shift) else {
            return false;
        };
        match row_id(self.term, &self.st.tracker, row) {
            Some(id) => {
                place.line = id;
                true
            }
            None => false,
        }
    }

    /// Rows - 1 line feeds, then the column after the image (kitty, iTerm2). Returns the
    /// scroll shift of [`Self::feed_lines`].
    fn advance_cursor(&mut self, rows: u16, cols: u16) -> usize {
        let col = self.term.grid().cursor.point.column.0;
        let shift = self.feed_lines(usize::from(rows).saturating_sub(1));
        let target = (col + usize::from(cols)).min(self.term.columns().saturating_sub(1));
        Wrapper {
            term: self.term,
            st: self.st,
        }
        .goto_col(target);
        shift
    }

    fn reply_err(&mut self, ctl: &Control, e: ImageError) {
        if let Some(r) = ctl.reply_err(e) {
            self.st.reply(r.encode());
        }
    }

    pub(crate) fn kitty_apc(&mut self, payload: &[u8]) {
        if !(self.st.img.cfg.enabled && self.st.img.cfg.kitty) {
            return;
        }
        match self.st.img.kitty.feed(payload) {
            Outcome::Pending | Outcome::Ignored => {}
            Outcome::Reply(r) => self.st.reply(r.encode()),
            Outcome::Command(cmd) => self.kitty_command(cmd),
        }
        self.st.img_pump();
    }

    /// Resolves the placement of a kitty command at the cursor.
    fn kitty_place(&self, ctl: &Control, dims: (u32, u32)) -> Result<Placement, ImageError> {
        let crop = resolve_crop(dims.0, dims.1, ctl.src_x, ctl.src_y, ctl.src_w, ctl.src_h)
            .ok_or(ImageError::Invalid)?;
        let (cw, ch) = self.cell();
        let span = resolve_span(crop.w, crop.h, nz(ctl.cols), nz(ctl.rows), cw, ch);
        let dest = resolve_dest(crop, ctl.cols > 0 || ctl.rows > 0, span, cw, ch);
        let (line, col) = self.cursor_anchor().ok_or(ImageError::Invalid)?;
        Ok(Placement {
            image_id: 0,
            placement_id: (ctl.placement_id != 0).then_some(ctl.placement_id),
            line,
            col,
            cols: span.0,
            rows: span.1,
            offset_x: ctl.offset_x.min(cw - 1),
            offset_y: ctl.offset_y.min(ch - 1),
            crop,
            dest_w: dest.0,
            dest_h: dest.1,
            span: (ctl.cols > 0 || ctl.rows > 0).then_some(span),
            preserve_aspect: false,
            z: ctl.z,
        })
    }

    #[allow(clippy::too_many_lines)] // one arm per protocol command
    fn kitty_command(&mut self, cmd: Command) {
        match cmd {
            Command::Transmit { ctl, data, display } => {
                let dims = match source_dims(&data)
                    .and_then(|d| self.st.img.cfg.limits.check_dims(d.0, d.1).map(|()| d))
                {
                    Ok(d) => d,
                    Err(e) => return self.reply_err(&ctl, e),
                };
                let place = if display {
                    match self.kitty_place(&ctl, dims) {
                        Ok(p) => Some(p),
                        Err(e) => return self.reply_err(&ctl, e),
                    }
                } else {
                    None
                };
                let cost = dims.0 as usize * dims.1 as usize * 4;
                if let Err(e) = self.st.img.admit(cost) {
                    return self.reply_err(&ctl, e);
                }
                let token = match self.st.img.start_decode(data) {
                    Ok(t) => t,
                    Err(e) => return self.reply_err(&ctl, e),
                };
                let from = self.cursor_line();
                let mut place = place;
                if let Some(p) = place.as_mut()
                    && !ctl.keep_cursor
                {
                    let shift = self.advance_cursor(p.rows, p.cols);
                    if !self.reanchor(p, from, shift) {
                        place = None;
                    }
                }
                self.st.img.queue.push_back(Queued {
                    token: Some(token),
                    outcome: None,
                    action: Action::Transmit { ctl, place },
                    dims: Some(dims),
                    cost,
                });
            }
            Command::Put { ctl } => {
                let Some(dims) = self.st.img.dims_of(&ctl) else {
                    return self.reply_err(&ctl, ImageError::NotFound);
                };
                let place = match self.kitty_place(&ctl, dims) {
                    Ok(p) => p,
                    Err(e) => return self.reply_err(&ctl, e),
                };
                if let Err(e) = self.st.img.admit(0) {
                    return self.reply_err(&ctl, e);
                }
                let from = self.cursor_line();
                let mut place = Some(place);
                if let Some(p) = place.as_mut()
                    && !ctl.keep_cursor
                {
                    let shift = self.advance_cursor(p.rows, p.cols);
                    if !self.reanchor(p, from, shift) {
                        place = None;
                    }
                }
                self.st.img.queue.push_back(Queued {
                    token: None,
                    outcome: None,
                    action: Action::Put { ctl, place },
                    dims: None,
                    cost: 0,
                });
            }
            Command::Delete { target, free, .. } => {
                let Some(cursor) = self.cursor_anchor() else {
                    return;
                };
                let (term, st) = (&*self.term, &*self.st);
                let spec = target.to_spec(free, cursor, |y| {
                    let line = usize::try_from(y.checked_sub(1)?).ok()?;
                    if line >= term.screen_lines() {
                        return None;
                    }
                    row_id(term, &st.tracker, line)
                });
                if self.st.img.admit(0).is_err() {
                    return;
                }
                self.st.img.queue.push_back(Queued {
                    token: None,
                    outcome: None,
                    action: Action::Delete { spec },
                    dims: None,
                    cost: 0,
                });
            }
            Command::Query { ctl, data } => {
                let cost = source_dims(&data).map_or(0, |d| d.0 as usize * d.1 as usize * 4);
                if let Err(e) = self.st.img.admit(cost) {
                    return self.reply_err(&ctl, e);
                }
                let token = match self.st.img.start_decode(data) {
                    Ok(t) => t,
                    Err(e) => return self.reply_err(&ctl, e),
                };
                self.st.img.queue.push_back(Queued {
                    token: Some(token),
                    outcome: None,
                    action: Action::Query { ctl },
                    dims: None,
                    cost,
                });
            }
        }
    }

    pub(crate) fn sixel_event(&mut self, ev: SixelEv) {
        if !(self.st.img.cfg.enabled && self.st.img.cfg.sixel) {
            return;
        }
        match ev {
            SixelEv::Begin { p1, p2 } => {
                self.st.img.sixel = Some(SixelDecoder::new(self.st.img.cfg.limits, p1, p2));
            }
            SixelEv::Data(data) => {
                if let Some(dec) = self.st.img.sixel.as_mut()
                    && dec.feed(&data).is_err()
                {
                    self.st.img.sixel = None;
                }
            }
            SixelEv::Abort => self.st.img.sixel = None,
            SixelEv::End => {
                if let Some(dec) = self.st.img.sixel.take()
                    && let Ok(img) = dec.finish()
                {
                    self.place_sixel(img);
                }
            }
        }
        self.st.img_pump();
    }

    fn place_sixel(&mut self, img: crate::images::DecodedImage) {
        let (cw, ch) = self.cell();
        let scrolling = !self.st.modes.sixel_display;
        let lines = self.term.screen_lines();
        let columns = self.term.columns();
        let (anchor, crop) = if scrolling {
            let Some(a) = self.cursor_anchor() else {
                return;
            };
            (
                a,
                ImageCrop {
                    x: 0,
                    y: 0,
                    w: img.width,
                    h: img.height,
                },
            )
        } else {
            // DECSDM set: scrolling is off, the image starts at the top left of the screen
            // and is clipped at its edges; the cursor stays.
            let Some(top) = row_id(self.term, &self.st.tracker, 0) else {
                return;
            };
            let max_w = u32::try_from(columns)
                .unwrap_or(u32::MAX)
                .saturating_mul(cw);
            let max_h = u32::try_from(lines).unwrap_or(u32::MAX).saturating_mul(ch);
            (
                (top, 0),
                ImageCrop {
                    x: 0,
                    y: 0,
                    w: img.width.min(max_w),
                    h: img.height.min(max_h),
                },
            )
        };
        let span = resolve_span(crop.w, crop.h, None, None, cw, ch);
        let col = self.term.grid().cursor.point.column.0;
        let cost = img.rgba.len();
        if self.st.img.admit(cost).is_err() {
            return;
        }
        let from = self.cursor_line();
        let mut place = Some(Placement {
            image_id: 0,
            placement_id: None,
            line: anchor.0,
            col: anchor.1,
            cols: span.0,
            rows: span.1,
            offset_x: 0,
            offset_y: 0,
            crop,
            dest_w: crop.w,
            dest_h: crop.h,
            span: None,
            preserve_aspect: false,
            z: 0,
        });
        if scrolling {
            // xterm: the cursor ends on the line below the image, column unchanged.
            let shift = self.feed_lines(usize::from(span.1));
            Wrapper {
                term: self.term,
                st: self.st,
            }
            .goto_col(col);
            if let Some(p) = place.as_mut()
                && !self.reanchor(p, from, shift)
            {
                place = None;
            }
        }
        self.st.img.queue.push_back(Queued {
            token: None,
            outcome: Some(DecodeOutcome::Done(img)),
            action: Action::Inline { place },
            dims: None,
            cost,
        });
    }

    pub(crate) fn iterm_event(&mut self, ev: ItermEv) {
        if !(self.st.img.cfg.enabled && self.st.img.cfg.iterm2) {
            return;
        }
        let limits = self.st.img.cfg.limits;
        match ev {
            ItermEv::Begin(kind) => {
                self.st.img.iterm_cur = Some(match kind {
                    ItermKind::File => {
                        self.st.img.iterm_multi = None;
                        ItermCur::Direct(Some(FileStream::new(&limits)))
                    }
                    ItermKind::MultipartFile => ItermCur::Args(Some(Vec::new())),
                    ItermKind::FilePart => ItermCur::Part,
                    ItermKind::FileEnd => ItermCur::End,
                });
            }
            ItermEv::Data(data) => {
                let img = &mut self.st.img;
                match &mut img.iterm_cur {
                    Some(ItermCur::Direct(stream)) => {
                        if stream.as_mut().is_some_and(|s| s.push(&data).is_err()) {
                            *stream = None;
                        }
                    }
                    Some(ItermCur::Args(buf)) => {
                        let fits = buf
                            .as_ref()
                            .is_some_and(|b| b.len() + data.len() <= ARGS_MAX);
                        if fits {
                            if let Some(b) = buf.as_mut() {
                                b.extend_from_slice(&data);
                            }
                        } else {
                            *buf = None;
                        }
                    }
                    Some(ItermCur::Part)
                        if img
                            .iterm_multi
                            .as_mut()
                            .is_some_and(|m| m.push(&data).is_err()) =>
                    {
                        img.iterm_multi = None;
                    }
                    _ => {}
                }
            }
            ItermEv::End => {
                let img = &mut self.st.img;
                let finished = match img.iterm_cur.take() {
                    Some(ItermCur::Direct(Some(s))) => s.finish().ok().flatten(),
                    Some(ItermCur::Args(Some(args))) => {
                        img.iterm_multi = FileStream::multipart(&limits, &args).ok();
                        None
                    }
                    Some(ItermCur::End) => img
                        .iterm_multi
                        .take()
                        .and_then(|s| s.finish().ok().flatten()),
                    _ => None,
                };
                if let Some(image) = finished {
                    self.iterm_image(image);
                }
            }
        }
        self.st.img_pump();
    }

    fn iterm_image(&mut self, image: ItermImage) {
        let Ok((w, h)) = encoded_dimensions(&image.data) else {
            return;
        };
        if self.st.img.cfg.limits.check_dims(w, h).is_err() {
            return;
        }
        let args = &image.args;
        let (cw, ch) = self.cell();
        let span = args.cell_span(
            w,
            h,
            cw,
            ch,
            u32::from(self.size.cols),
            u32::from(self.size.rows),
        );
        let explicit = args.width != Dim::Auto || args.height != Dim::Auto;
        let dest = if !explicit {
            (w, h)
        } else if args.preserve_aspect {
            let (sw, sh) = (
                f64::from(span.0) * f64::from(cw),
                f64::from(span.1) * f64::from(ch),
            );
            let scale = (sw / f64::from(w)).min(sh / f64::from(h));
            (
                ((f64::from(w) * scale).round() as u32).max(1),
                ((f64::from(h) * scale).round() as u32).max(1),
            )
        } else {
            (u32::from(span.0) * cw, u32::from(span.1) * ch)
        };
        let Some((line, col)) = self.cursor_anchor() else {
            return;
        };
        let keep = args.keep_cursor;
        let cost = w as usize * h as usize * 4;
        if self.st.img.admit(cost).is_err() {
            return;
        }
        let Ok(token) = self.st.img.start_decode(RawImage::Encoded(image.data)) else {
            return;
        };
        let from = self.cursor_line();
        let mut place = Some(Placement {
            image_id: 0,
            placement_id: None,
            line,
            col,
            cols: span.0,
            rows: span.1,
            offset_x: 0,
            offset_y: 0,
            crop: ImageCrop { x: 0, y: 0, w, h },
            dest_w: dest.0,
            dest_h: dest.1,
            span: explicit.then_some(span),
            preserve_aspect: args.preserve_aspect,
            z: 0,
        });
        if !keep {
            let shift = self.advance_cursor(span.1, span.0);
            if let Some(p) = place.as_mut()
                && !self.reanchor(p, from, shift)
            {
                place = None;
            }
        }
        self.st.img.queue.push_back(Queued {
            token: Some(token),
            outcome: None,
            action: Action::Inline { place },
            dims: None,
            cost,
        });
    }

    pub(crate) fn kitty_overflow(&mut self) {
        self.st.img.kitty.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(cost: usize) -> Queued {
        Queued {
            token: Some(u64::MAX),
            outcome: None,
            action: Action::Delete { spec: None },
            dims: None,
            cost,
        }
    }

    #[test]
    fn evicted_inline_ids_are_pruned_on_insert() {
        use crate::images::DecodedImage;
        let mut s = ImageState::new();
        let mut tracker = LineTracker::new(4);
        s.inline_ids.insert(4_000_000_000);
        let img = DecodedImage {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        };
        s.queue.push_back(Queued {
            token: None,
            outcome: Some(DecodeOutcome::Done(img)),
            action: Action::Inline {
                place: Some(Placement {
                    image_id: 0,
                    placement_id: None,
                    line: LineId {
                        screen: Screen::Primary,
                        value: 0,
                    },
                    col: 0,
                    cols: 1,
                    rows: 1,
                    offset_x: 0,
                    offset_y: 0,
                    crop: ImageCrop {
                        x: 0,
                        y: 0,
                        w: 1,
                        h: 1,
                    },
                    dest_w: 1,
                    dest_h: 1,
                    span: None,
                    preserve_aspect: false,
                    z: 0,
                }),
            },
            dims: None,
            cost: 4,
        });
        s.run(&mut tracker, &mut Vec::new());
        assert_eq!(
            s.inline_ids.len(),
            1,
            "the stale id is gone, the new one stays"
        );
        assert!(!s.inline_ids.contains(&4_000_000_000));
    }

    #[test]
    fn queue_is_bounded_in_entries_and_bytes() {
        let mut s = ImageState::new();
        s.cfg.limits.memory_limit = 1000;
        assert_eq!(s.admit(5000), Ok(()), "a lone entry is always admitted");
        s.queue.push_back(waiting(600));
        assert_eq!(s.admit(300), Ok(()));
        assert_eq!(s.admit(500), Err(ImageError::Busy), "over the byte budget");
        s.queue.clear();
        for _ in 0..QUEUE_MAX {
            assert_eq!(s.admit(0), Ok(()));
            s.queue.push_back(waiting(0));
        }
        assert_eq!(s.admit(0), Err(ImageError::Busy), "over the entry cap");
    }
}
