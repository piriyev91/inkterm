//! Frame production: snapshot to rows, skin step, present or offscreen fallback, resize.

use super::{Win, pace};
use crate::convert;
use crate::pane::LampPlan;
use crate::search::{self};
use inkterm_config::schema::Weather;
use inkterm_render::gpu::{Offscreen, Strikes};
use inkterm_render::grid::{CursorStyle, GridCell, flags};
use inkterm_render::model::blink::BlinkInputs;
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::look::LampModel;
use inkterm_render::model::palette::TermColor;
use inkterm_render::skin::{FLICKER_FPS, FLICKER_MIN_STEP, LampTarget, Transition};
use inkterm_render::window::{GutterMark, PaneFrame, SceneParams};
use inkterm_term::{PromptMarkKind, PromptRowMark, ViewportPoint};
use std::path::Path;
use std::time::{Duration, Instant};

/// Frame interval of the `--render-occluded` fallback (a 60 Hz display).
const FALLBACK_FRAME: Duration = Duration::from_micros(16_667);
/// Cells on each side of the cursor whose printing starts a strike animation (SPEC 3.5).
const STRIKE_REACH: usize = 1;

/// Cells `col - 1 ..= col + 1` of a row (`None` outside it), compared before and after a
/// snapshot to find freshly printed cells next to the cursor.
fn strike_window(cells: &[GridCell], col: usize) -> [Option<GridCell>; 2 * STRIKE_REACH + 1] {
    std::array::from_fn(|k| {
        (col + k)
            .checked_sub(STRIKE_REACH)
            .and_then(|c| cells.get(c).copied())
    })
}

/// The gutter marks of a snapshot's prompt rows: one per prompt start row (`A`), red when
/// its command failed (FR-SH-2).
fn gutter_marks(rows: &[PromptRowMark]) -> Vec<GutterMark> {
    rows.iter()
        .filter(|m| m.kind == PromptMarkKind::PromptStart)
        .filter_map(|m| {
            Some(GutterMark {
                row: u32::try_from(m.row).ok()?,
                failed: m.failed,
            })
        })
        .collect()
}

/// Interval of flicker-only frames (30 fps cap, SPEC 3.3).
fn flicker_interval() -> Duration {
    Duration::from_secs_f32(1.0 / FLICKER_FPS)
}

/// Ticks per second while the weather moves (`docs/specs/weather.md`): rain falls fast.
const WEATHER_FPS: f32 = 60.0;

/// When the weather's next frame is due: the first tick of the fixed [`WEATHER_FPS`] grid from
/// `epoch` after `last`, the time the weather last moved, or at once (`epoch`) before it has
/// moved. Taken from the last step, not from the time of asking: the event loop draws a
/// deadline only once it has passed, and a tick always ahead of the clock never does (the
/// weather then moved only with the frames of other animations, and a window with none of
/// them showed no rain at all).
pub(super) fn weather_tick(epoch: Instant, last: Option<Instant>) -> Instant {
    let Some(last) = last else {
        return epoch;
    };
    let ticks = last.saturating_duration_since(epoch).as_secs_f32() * WEATHER_FPS;
    epoch + Duration::from_secs_f32((ticks.floor() + 1.0) / WEATHER_FPS)
}

/// How long a window without a drawable waits before it tries for one again, while it has
/// frames to draw and macOS has not reported it occluded.
const DRAWABLE_RETRY: Duration = Duration::from_millis(250);

/// The window state that decides whether a frame is asked for (the gates of
/// [`Win::skin_deadline`]).
#[derive(Debug, Clone, Copy)]
struct FrameGate {
    /// macOS reported the window occluded (`WindowEvent::Occluded`).
    occluded: bool,
    /// The last acquire found no drawable: when to try again.
    no_drawable: Option<Instant>,
    /// The window draws offscreen anyway (automation).
    render_occluded: bool,
    /// A frame waits for the display link.
    pace_waiting: bool,
}

/// The frame deadline from what wants a frame (`wants`) and the gates: none while occluded or
/// waiting for the display link; without a drawable, no sooner than the retry time. An acquire
/// can find no drawable without any occlusion event before or after it (a window made while
/// the screen was locked, or behind other windows, that later comes to the front): the retry
/// asks again four times a second, so the next frame that gets one resumes the animation
/// instead of none ever being asked for. Nothing wants a frame: no retry either.
fn gated_deadline(gate: FrameGate, wants: Option<Instant>) -> Option<Instant> {
    if gate.render_occluded {
        return wants;
    }
    if gate.occluded {
        return None;
    }
    if let Some(retry) = gate.no_drawable {
        return wants.map(|t| t.max(retry));
    }
    if gate.pace_waiting {
        return None;
    }
    wants
}

/// Whether the lamp reads (SPEC 3.3): the reading-mode setting is on, no carry is in progress
/// and the viewport is scrolled back past the cursor or a search is open. The snapshot's
/// cursor visibility (DECTCEM) is deliberately not an input (D139).
fn reading_decision(
    snap: &inkterm_term::Snapshot,
    held: bool,
    enabled: bool,
    searching: bool,
) -> bool {
    let scrolled_away = snap.display_offset > 0 && snap.cursor.row.is_none();
    !held && enabled && (scrolled_away || searching)
}

impl Win {
    /// When the skin needs a frame without other input: flicker (30 fps), the weather (60 fps),
    /// the end of the next blink phase (none while steady, so an idle window with
    /// a steady cursor renders no frames).
    pub(crate) fn skin_deadline(&self) -> Option<Instant> {
        self.gated(self.skin_wants())
    }

    /// `wants` through the gates of this window's frames ([`gated_deadline`]).
    pub(super) fn gated(&self, wants: Option<Instant>) -> Option<Instant> {
        let gate = FrameGate {
            occluded: self.occluded,
            no_drawable: self
                .no_drawable
                .then(|| self.drawable_retry.unwrap_or_else(Instant::now)),
            render_occluded: self.render_occluded,
            pace_waiting: self.pace_waiting(),
        };
        gated_deadline(gate, wants)
    }

    /// The earliest frame the skin wants, before the gates of [`Self::skin_deadline`].
    fn skin_wants(&self) -> Option<Instant> {
        let flicker = (self.flicker_running() && !self.was_animating)
            .then(|| self.next_flicker.unwrap_or_else(Instant::now));
        let mut best = flicker;
        let mut take = |t: Option<Instant>| {
            best = [best, t].into_iter().flatten().min();
        };
        take(self.weather_deadline());
        take(self.game_deadline());
        take(self.blast_deadline());
        take(self.glass_deadline());
        take(self.point_deadline());
        take(super::lamp_e2e::deadline(self));
        take(super::shell_e2e::deadline(self));
        // The copied pill goes away on its own frame.
        take(self.copied_at.map(|t| t + super::TOAST_FOR));
        take(self.chips_deadline());
        #[cfg(feature = "e2e-hooks")]
        take(super::sidebar_e2e::deadline(self));
        for id in self.visible_panes() {
            let Some((pane, _)) = self.slot_view(id) else {
                continue;
            };
            take(pane.blink.deadline());
            take(pane.notice.as_ref().map(|(_, until, _)| *until));
            take(pane.mouse.autoscroll_at);
        }
        best
    }

    /// Whether a frame waits for the next tick of the display link (refactor step 9): that
    /// frame serves every deadline of the window that only asks for a frame.
    pub(crate) fn pace_waiting(&self) -> bool {
        !self.occluded && !self.no_drawable && self.pacer.as_ref().is_some_and(pace::Pacer::waiting)
    }

    /// A frame request of an on-screen window (refactor step 9): true when it has to wait for
    /// the next tick of the display link. A window that draws offscreen, has no drawable or is
    /// being resized with the mouse is never made to wait. A waiting frame is also due two
    /// refresh intervals from now, should the link not tick.
    fn pace_wait(&mut self) -> bool {
        let Some(p) = &mut self.pacer else {
            return false;
        };
        if self.occluded || self.no_drawable || p.resizing() {
            p.clear();
            return false;
        }
        let now = Instant::now();
        if p.request(now) {
            if self.paced_redraw.is_none() {
                self.paced_redraw = Some(now + 2 * p.interval());
            }
            true
        } else {
            self.paced_redraw = None;
            false
        }
    }

    /// A tick of the window's display link (refactor step 9): draws the frame that waits for
    /// it; true when one was drawn.
    pub(crate) fn frame_tick(&mut self) -> bool {
        let drawable = !self.occluded && !self.no_drawable;
        let Some(p) = &mut self.pacer else {
            return false;
        };
        if !p.tick(drawable) {
            return false;
        }
        self.redraw();
        true
    }

    /// The pacing counts of the window (`now`, `ticked`, `waits`, `ticks`; refactor step 9);
    /// `None` when the window is not paced.
    pub(crate) fn pace_counts(&self) -> Option<[u64; 4]> {
        self.pacer.as_ref().map(pace::Pacer::counts)
    }

    /// The pacing line of the `--bench-cat` report.
    pub(crate) fn pace_line(&self) -> String {
        match self.pace_counts() {
            Some([now, ticked, waits, ticks]) => {
                format!("bench-pace: now {now}; ticked {ticked}; waits {waits}; ticks {ticks}")
            }
            None => "bench-pace: off".to_owned(),
        }
    }

    /// Panes of the active tab that are drawn (a zoomed tab shows its focused pane only).
    pub(crate) fn visible_panes(&self) -> Vec<crate::layout::tree::PaneId> {
        self.model
            .computed()
            .map(|c| c.panes.iter().map(|p| p.pane).collect())
            .unwrap_or_default()
    }

    pub(crate) fn flicker_running(&self) -> bool {
        self.panes.active().skin.flickering(&self.eff())
            && (self.render_occluded || !(self.occluded || self.no_drawable))
    }

    /// The weather that falls in this window (`docs/specs/weather.md`): `effects.weather`, clear
    /// while macOS Reduce Motion or plain mode is on.
    pub(crate) fn weather_now(&self) -> Weather {
        if self.look.reduce_motion || self.look.plain {
            Weather::Clear
        } else {
            self.opts_layout.effects.weather
        }
    }

    /// Whether the weather needs frames: something falls, or the last of it is still on screen.
    pub(crate) fn weather_running(&self) -> bool {
        self.weather_now() != Weather::Clear || self.sky.busy()
    }

    /// The next 1/60 s tick of the weather: the frame that keeps it moving without other events.
    fn weather_deadline(&self) -> Option<Instant> {
        if !self.weather_running() {
            return None;
        }
        // Ticks on a fixed grid from the window's start (like the flicker), the first one after
        // the last step: due once it has passed, and after the frame it draws the next one is
        // ahead again, so the loop neither spins nor misses it.
        Some(weather_tick(self.sky_epoch, self.sky_at))
    }

    /// Moves the weather on to `now` before the frame's chrome is built; with Reduce Motion or
    /// plain mode the sky empties at once.
    fn step_weather(&mut self, now: Instant) {
        let weather = self.weather_now();
        if weather == Weather::Clear && (self.look.reduce_motion || self.look.plain) {
            self.sky.clear();
        }
        if !self.weather_running() {
            self.sky_at = None;
            return;
        }
        let dt = self
            .sky_at
            .map_or(1.0 / WEATHER_FPS, |t| now.duration_since(t).as_secs_f32());
        self.sky_at = Some(now);
        if let Some(area) = self.weather_area() {
            let scale = self.panes.active().geo.scale;
            self.sky.step(weather, &area, scale, dt);
        }
    }

    /// Bookkeeping of the measurement hooks for a snapshot just taken: the cold-start log
    /// waits for visible text, the key latency probe for damage (SPEC 9).
    fn note_snapshot(&mut self, pn: crate::layout::tree::PaneId, damaged: bool) {
        if !self.output_seen
            && self
                .panes
                .at(pn)
                .pane
                .snap
                .cells
                .iter()
                .any(|c| c.ch != ' ' && c.ch != '\0')
        {
            self.output_seen = true;
            #[cfg(feature = "e2e-hooks")]
            super::latency_e2e::set_ready();
        }
        if damaged && let Some(probe) = &mut self.latency {
            probe.snapshot();
        }
    }

    /// Copies the snapshot and converts damaged rows; starts strike animations for cells
    /// printed next to the cursor and moves ink states with their lines.
    #[allow(
        clippy::too_many_lines,
        reason = "one snapshot: rows, strikes, selection, marks, falls, cursor, blink, hold"
    )]
    fn update_content(&mut self, pn: crate::layout::tree::PaneId, now: Instant) {
        let eff = self.eff();
        let mut cursor_changed = false;
        // The snapshot is copied only after a pane wakeup or input: flicker and animation
        // frames reuse it (idle CPU, SPEC 9).
        let pslot = self.panes.at_mut(pn);
        if pslot.pane.snapshot_due && pslot.pane.term.snapshot_into(&mut pslot.pane.snap) {
            self.panes.at_mut(pn).pane.snapshot_due = false;
            let cols = self.panes.at(pn).geo.cols as usize;
            let mut damage = convert::damaged_rows(
                &self.panes.at(pn).pane.snap.damage,
                self.panes.at(pn).geo.rows as usize,
            );
            self.note_snapshot(pn, !damage.is_empty());
            if !damage.is_empty() {
                self.actor_text_changed(pn);
            }
            // Visible panes of a window that is not key are not seen (D-SB-q).
            self.sidebar_output(pn, pn, !damage.is_empty());
            if !damage.is_empty() && pn == self.model.focused() {
                self.wan_output.set(Some(now));
            }
            if std::mem::take(&mut self.panes.at_mut(pn).pane.reconvert)
                || self.panes.at(pn).pane.snap.modes.reverse_video
                    != self.panes.at(pn).pane.reverse_video
            {
                // DECSCNM (or a new colour policy) changes every row, whatever the core
                // reports as damaged.
                self.panes.at_mut(pn).pane.reverse_video =
                    self.panes.at(pn).pane.snap.modes.reverse_video;
                damage = (0..self.panes.at(pn).geo.rows as usize).collect();
            }
            // The selection is drawn as reverse video of the selected cells (SPEC 3.9), so the
            // rows it leaves and the rows it covers are converted again; with a
            // `colors.selection` override the wash is the whole drawing and no row changes.
            let spans = convert::selection_spans(&self.panes.at(pn).pane.snap);
            let invert = self.renderer.selection_colour().is_none();
            let previous = std::mem::replace(
                &mut self.panes.at_mut(pn).pane.selection_rows,
                spans.clone(),
            );
            if previous != spans {
                self.letters_home(now);
            }
            if invert && previous != spans {
                // Rows of an older, taller selection are left out: they are no viewport rows
                // of this snapshot (a converted blank row would blank the sheet).
                let rows = self.panes.at(pn).pane.snap.rows;
                damage.extend(
                    previous
                        .iter()
                        .chain(&spans)
                        .map(|&(row, _, _)| row as usize)
                        .filter(|&row| row < rows),
                );
                damage.sort_unstable();
                damage.dedup();
            }
            let cur = self.panes.at(pn).pane.snap.cursor;
            let watch_row = cur
                .row
                .filter(|_| eff.strike && self.panes.at(pn).pane.snap.display_offset == 0);
            let had_damage = !damage.is_empty();
            for row in damage {
                let before = (watch_row == Some(row))
                    .then(|| content!(self, pn).row(row))
                    .flatten()
                    .map(|r| (r.line_id, strike_window(&r.cells, cur.col)));
                if let Some(out) = content!(self, pn).row_mut(row) {
                    convert::row_into(
                        &self.panes.at(pn).pane.snap,
                        row,
                        cols,
                        out,
                        &self.color_policy,
                        invert,
                    );
                }
                if let (Some((id, old)), Some(new)) = (before, content!(self, pn).row(row))
                    && id == new.line_id
                {
                    let new_cells = strike_window(&new.cells, cur.col);
                    for (k, (o, n)) in old.iter().zip(new_cells).enumerate() {
                        if let Some(n) = n
                            && *o != Some(n)
                            && n.ch != ' '
                            && let Some(col) = (cur.col + k).checked_sub(STRIKE_REACH)
                        {
                            let col = u32::try_from(col).unwrap_or(u32::MAX);
                            self.panes.at_mut(pn).skin.strike(
                                &eff,
                                col,
                                u32::try_from(row).unwrap_or(0),
                            );
                        }
                    }
                }
            }
            if had_damage {
                // The letters the hunter shot stay of the page as it was (FR-VIS-10, D402).
                self.letters_changed(pn, now);
                self.blast_changed(pn);
            }
            let ids: Vec<u64> = (0..self.panes.at(pn).geo.rows as usize)
                .map(|r| {
                    content!(self, pn)
                        .row(r)
                        .map_or(r as u64, |row| row.line_id)
                })
                .collect();
            self.panes.at_mut(pn).skin.sync_lines(&ids);
            // The content of pane `pn`, not the renderer's primary-pane shortcut: panes carry
            // their layout ids since M4, so the shortcut would address an unused pane. The
            // highlighter colour is painted only with a `colors.selection` override; otherwise
            // the rows carry the inversion. Either way the spans mark the selected cells, so
            // pass B keeps them visible against the paper (D338).
            self.renderer.set_selection_inverted(invert);
            content!(self, pn).set_selection(&spans);
            self.refresh_gutter_marks(pn);
            self.refresh_images(pn);
            self.panes.at_mut(pn).pane.links = None;
            self.refresh_marks(pn);
            cursor_changed = true;
            // Full clears of this pane: the glyphs fall from this frame on (FR-FX-2, D146).
            let clears = std::mem::take(&mut self.panes.at_mut(pn).pane.snap.full_clears);
            if !clears.is_empty() {
                self.fall_apply(pn, &clears, now);
            }
            let pos = (cur.row, cur.col);
            if pos != self.panes.at(pn).pane.blink_pos {
                // Output moved the cursor (echo, a program redrawing): steady for a moment.
                self.panes.at_mut(pn).pane.blink_pos = pos;
                self.panes.at_mut(pn).pane.blink.activity(now);
            }
        }
        self.update_lamp(pn);
        // Blink: the application's choice (DECSCUSR, mode 12), else `cursor.blink`.
        let inputs = convert::blink_inputs(
            &self.panes.at(pn).pane.snap,
            self.panes.at(pn).pane.hold.is_some(),
            BlinkInputs {
                requested: None,
                focused: self.pane_focused(pn),
                shown: true,
                drawable: self.render_occluded || !(self.occluded || self.no_drawable),
                reduce_motion: self.look.reduce_motion,
            },
        );
        if self.panes.at_mut(pn).pane.blink.update(now, inputs) {
            cursor_changed = true;
        }
        if cursor_changed {
            self.set_drawn_cursor(pn);
        }
        self.update_notice(pn, now);
        if let Some(msg) = &self.panes.at(pn).pane.hold {
            let len = msg.chars().count();
            let (row, col) = convert::hold_position(
                self.panes.at(pn).pane.snap.cursor.row,
                self.panes.at(pn).pane.snap.cursor.col,
                self.panes.at(pn).geo.rows as usize,
                self.panes.at(pn).geo.cols as usize,
                len,
            );
            if let Some(out) = content!(self, pn).row_mut(row) {
                out.write_str(col, msg, TermColor::Default, flags::REVERSE);
            }
            self.panes.at_mut(pn).pane.drawn_cursor = None;
            content!(self, pn).set_cursor(None);
        }
    }

    pub(crate) fn set_drawn_cursor(&mut self, pn: crate::layout::tree::PaneId) {
        let bottom = self.look.lamp.model == LampModel::Bottom;
        let c = convert::cursor(
            &self.panes.at(pn).pane.snap,
            self.pane_focused(pn),
            self.cursor_skin,
        )
        .filter(|_| self.panes.at(pn).pane.hold.is_none())
        .map(|mut c| {
            // The bottom model's cursor is a plain I-beam; its dots are on the fixture.
            if bottom && c.style == CursorStyle::Guide {
                c.style = CursorStyle::IBeam;
            }
            c
        });
        self.panes.at_mut(pn).pane.drawn_cursor = c;
        // Only the overlay changes: the renderer rebuilds the cursor instances, no row.
        let shown = c.filter(|_| self.panes.at(pn).pane.blink.visible());
        content!(self, pn).set_cursor(shown);
        // Composition and IME candidate window follow the cursor (WIN-14).
        self.sync_ime(pn);
    }

    /// Ends an expired notice; the banner is a chrome element, so only a frame is due.
    pub(crate) fn update_notice(&mut self, pn: crate::layout::tree::PaneId, now: Instant) {
        if self
            .panes
            .at(pn)
            .pane
            .notice
            .as_ref()
            .is_some_and(|(_, until, _)| now >= *until)
        {
            self.panes.at_mut(pn).pane.notice = None;
            self.force_frame = true;
        }
    }

    /// The prompt rows of the snapshot as gutter marks (FR-SH-2): the renderer keeps the list
    /// it already has when nothing changed.
    fn refresh_gutter_marks(&mut self, pn: crate::layout::tree::PaneId) {
        let marks = gutter_marks(&self.panes.at(pn).pane.snap.prompt_rows);
        content!(self, pn).set_prompt_marks(&marks);
    }

    /// The image placements of the snapshot, on the viewport grid (FR-IMG-4). Runs with every
    /// snapshot, so a resize or scale change (new cell size) repositions them at once.
    fn refresh_images(&mut self, pn: crate::layout::tree::PaneId) {
        let cell = (
            self.panes.at(pn).geo.cell_w as u32,
            self.panes.at(pn).geo.cell_h as u32,
        );
        let pslot = self.panes.at_mut(pn);
        convert::images_into(&pslot.pane.snap, cell, &mut pslot.pane.images);
        content!(self, pn).set_images(&self.panes.at(pn).pane.images);
    }

    /// Search highlights and the hovered link as renderer marks (SPEC 3.9, FR-LNK-1).
    pub(crate) fn refresh_marks(&mut self, pn: crate::layout::tree::PaneId) {
        use inkterm_render::content::MarkKind;
        let mut marks = Vec::new();
        let cols = self.panes.at(pn).pane.snap.cols;
        if self.panes.at(pn).pane.search.is_some() {
            let focused = self.panes.at(pn).pane.term.search_focused();
            for m in self.panes.at(pn).pane.term.search_viewport_matches() {
                if Some(m) == focused {
                    continue;
                }
                if let Some(r) = search::range_rows(&self.panes.at(pn).pane.snap, &m) {
                    search::push_marks(&mut marks, r, cols, MarkKind::Match);
                }
            }
            if let Some(r) =
                focused.and_then(|f| search::range_rows(&self.panes.at(pn).pane.snap, &f))
            {
                search::push_marks(&mut marks, r, cols, MarkKind::FocusedMatch);
            }
        }
        if let (Some(i), Some(links)) = (
            self.panes.at(pn).pane.hover_link,
            &self.panes.at(pn).pane.links,
        ) && let Some(l) = links.get(i)
        {
            search::push_viewport(
                &mut marks,
                l.start,
                l.end,
                self.panes.at(pn).pane.snap.rows,
                cols,
                MarkKind::Link,
            );
        }
        content!(self, pn).set_marks(&marks);
    }

    /// Lamp target and reading mode (SPEC 3.3): the lamp follows the visible cursor; it reads
    /// when the viewport is scrolled back past the cursor or a search is open. DECTCEM (a
    /// hidden cursor) never triggers it (D139). A cursor move slides unless it is a far jump
    /// (D245: `cursor_transition`); a pane that just became visible or focused places the
    /// lamp at the cursor at once.
    fn update_lamp(&mut self, pn: crate::layout::tree::PaneId) {
        let c = self.panes.at(pn).pane.snap.cursor;
        // While carried the reading-mode triggers are suspended and the lamp stays with the
        // pointer (SPEC 3.3 Carry).
        let held = self.panes.at(pn).pane.carry.held() || self.game_owns_lamp(pn);
        let reading = reading_decision(
            &self.panes.at(pn).pane.snap,
            held,
            self.look.lamp.reading_mode,
            self.panes.at(pn).pane.search.is_some(),
        );
        self.panes.at_mut(pn).skin.set_reading(reading);
        if held {
            return;
        }
        let eff = self.eff();
        let row = c.row.map(|r| u32::try_from(r).unwrap_or(0));
        let stamp = row.map(|r| crate::pane::lamp_stamp(&self.panes.at(pn).pane.snap, r));
        let prev = self.panes.at(pn).pane.lamp_track;
        let plan = crate::pane::lamp_plan(
            prev,
            self.panes.at(pn).pane.lamp_reset,
            self.panes.at(pn).pane.snapshot_due,
            c.visible,
            stamp,
        );
        let col = u32::try_from(c.col)
            .unwrap_or(0)
            .min(self.panes.at(pn).geo.cols.saturating_sub(1));
        let kind = match (plan, row) {
            (LampPlan::Remember(s), _) => {
                // Hidden cursor (D139) or out of view: the lamp stays, the stamp follows.
                self.panes.at_mut(pn).pane.lamp_reset = false;
                self.panes.at_mut(pn).pane.lamp_track = s;
                return;
            }
            (LampPlan::Place, Some(row)) => {
                self.panes.at_mut(pn).pane.lamp_reset = false;
                let pgeo = self.panes.at(pn).geo;
                self.panes
                    .at_mut(pn)
                    .skin
                    .place_cursor(&pgeo, &eff, col, row);
                if prev.is_none() { "first" } else { "place" }
            }
            (LampPlan::Move(transition), Some(row)) => {
                let pgeo = self.panes.at(pn).geo;
                self.panes.at_mut(pn).skin.move_target(
                    &pgeo,
                    &eff,
                    LampTarget::Cell { col, row },
                    transition,
                );
                match (transition, prev) {
                    (Transition::Crossfade, _) => "crossfade",
                    (_, None) => "first",
                    _ => "slide",
                }
            }
            (LampPlan::Idle | LampPlan::Wait, _) | (LampPlan::Place | LampPlan::Move(_), None) => {
                return;
            }
        };
        self.panes.at_mut(pn).pane.lamp_track = stamp;
        if let Some(stamp) = stamp
            && (kind != "slide" || prev != Some(stamp))
        {
            super::lamp_e2e::moved(self, pn, kind, &stamp);
        }
    }

    /// Pass B inputs of this frame and the panes to draw. The lamp is the window's: the
    /// focused pane's light (or the focus crossfade) in window coordinates.
    fn scene_params(
        &self,
        visible: &[crate::layout::tree::PaneId],
        eff: &inkterm_render::model::look::EffectiveLook,
    ) -> (SceneParams, Vec<PaneFrame>) {
        let focus = self.model.focused();
        let dots = self
            .panes
            .active()
            .pane
            .drawn_cursor
            .filter(|c| c.style == CursorStyle::Guide && c.focused)
            .map(|c| (super::rid(focus), c.col, c.row));
        // The active pane is the focused one here: flicker, dim and time come from its skin.
        let fp = self.panes.active().skin.frame(
            &self.panes.active().geo,
            eff,
            self.flicker_running(),
            dots.map(|d| (d.1, d.2)),
        );
        let mut strikes = Strikes::default();
        let mut panes = Vec::with_capacity(visible.len());
        for &id in visible {
            let Some(slot) = self.slot_geo(id) else {
                continue;
            };
            let (pane_geo, skin) = slot;
            let sf = skin.frame(&pane_geo, eff, false, None);
            for i in 0..sf.strikes.len() {
                let [col, row, density, _] = sf.strikes.get(i);
                strikes.push_pane(super::rid(id), col as u32, row as u32, density);
            }
            panes.push(self.pane_frame(id, pane_geo));
        }
        let scene = SceneParams {
            eff: *eff,
            light: self.window_light(),
            flicker: fp.flicker,
            dim: fp.dim,
            time: fp.time,
            dither: true,
            guide_dots: dots,
            strikes,
        };
        (scene, panes)
    }

    /// One pane of the frame; unfocused ones are dimmed by `lamp.unfocused_dim`.
    fn pane_frame(&self, id: crate::layout::tree::PaneId, geo: Geometry) -> PaneFrame {
        PaneFrame {
            id: super::rid(id),
            geo,
            dim: self.pane_dim(id),
        }
    }

    /// Final multiplier of a pane's sheet and of its lamp term (`PaneFocus::dim`), then the
    /// visual bell pulse (SPEC 3.9).
    fn pane_dim(&self, id: crate::layout::tree::PaneId) -> f32 {
        self.pane_focus
            .dim(super::rid(id), self.look.lamp.unfocused_dim)
            * super::bell_boost(self.bell_pulse_start, Instant::now())
    }

    /// Ends the visual bell pulse once its 120 ms passed; true while it still runs.
    fn bell_frame(&mut self) -> bool {
        let Some(start) = self.bell_pulse_start else {
            return false;
        };
        if start.elapsed() < super::BELL_PULSE {
            return true;
        }
        self.bell_pulse_start = None;
        false
    }

    /// Starts ink-map jobs for the visible panes, lit by the window's light. A job is started
    /// after a drawn frame, or on a redraw that draws nothing while no animation runs.
    fn submit_map_jobs(
        &mut self,
        visible: &[crate::layout::tree::PaneId],
        eff: &inkterm_render::model::look::EffectiveLook,
        drew_frame: bool,
        animating: bool,
    ) {
        if !drew_frame && animating {
            return;
        }
        let light = self.window_light();
        for &id in visible {
            let job = self
                .panes
                .get_mut(id)
                .and_then(|s| s.skin.take_map_job_with(&s.geo, eff, &light));
            if let Some(job) = job {
                self.map_queue.push_back(id);
                self.map_worker.submit(job);
            }
        }
    }

    /// Output while the window is occluded (D-SB-al): every visible pane with a wakeup takes its
    /// snapshot, and its damage counts as unseen output through the sidebar's gate. Nothing is
    /// drawn, so no frame is requested here.
    pub(crate) fn occluded_output(&mut self) {
        for id in self.visible_panes() {
            if self.pane_mut(id).is_some_and(|p| p.snapshot_due) {
                self.occluded_pane_output(id);
            }
        }
    }

    /// Pane `pn`'s share of [`Self::occluded_output`]. The damage taken here is not drawn,
    /// so the rows are converted again when the window is drawn (`reconvert`).
    fn occluded_pane_output(&mut self, pn: crate::layout::tree::PaneId) {
        if !self.panes.at(pn).pane.snapshot_due {
            return;
        }
        // The gate is closed: this pane already counts as unseen. No snapshot is taken (no
        // per-chunk work); the rows are converted again when the window is drawn.
        if !self.sidebar_output_wanted(pn) {
            self.panes.at_mut(pn).pane.snapshot_due = false;
            return;
        }
        let pslot = self.panes.at_mut(pn);
        if !pslot.pane.term.snapshot_into(&mut pslot.pane.snap) {
            return;
        }
        self.panes.at_mut(pn).pane.snapshot_due = false;
        // A clear while the window is not drawn stays instant (FR-FX-9).
        self.panes.at_mut(pn).pane.snap.full_clears.clear();
        let output = !convert::damaged_rows(
            &self.panes.at(pn).pane.snap.damage,
            self.panes.at(pn).geo.rows as usize,
        )
        .is_empty();
        self.panes.at_mut(pn).pane.reconvert = true;
        self.sidebar_output(pn, pn, output);
    }

    /// Background panes (other tabs, hidden by zoom): take their snapshot so the engine's
    /// damage does not pile up, and mark the tab when output arrived (activity dot).
    pub(crate) fn note_background_output(&mut self) {
        let visible = self.visible_panes();
        let mut dirty = false;
        let mut outputs = Vec::new();
        for id in self.model.all_panes() {
            if visible.contains(&id) {
                continue;
            }
            let Some(p) = self.pane_mut(id) else {
                continue;
            };
            p.hidden = true;
            if !p.snapshot_due {
                continue;
            }
            p.snapshot_due = false;
            if p.term.snapshot_into(&mut p.snap) {
                // A clear in a pane that is not drawn stays instant (FR-FX-9).
                p.snap.full_clears.clear();
                let rows = p.snap.rows;
                let output = !convert::damaged_rows(&p.snap.damage, rows).is_empty();
                if output {
                    outputs.push(id);
                }
                if output && self.model.note_activity(id) {
                    dirty = true;
                }
            }
        }
        for id in outputs {
            self.sidebar_output(self.panes.active_id(), id, true);
        }
        if dirty {
            self.force_frame = true;
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one frame: content, skin step, map, present or offscreen fallback, stats"
    )]
    pub(crate) fn redraw(&mut self) {
        #[cfg(feature = "e2e-hooks")]
        let t_frame = Instant::now();
        // A tab shown for the first time subscribes its panes, occluded or not (D-SS-12).
        self.subscribe_shown();
        if self.occluded && !self.render_occluded {
            // Output still reaches the sidebar through the gated feed (D-SB-al); nothing is drawn.
            self.occluded_output();
            // No animation runs while occluded (SPEC 3.11); it resumes from here.
            self.was_animating = false;
            return;
        }
        if self.pace_wait() {
            return;
        }
        super::lamp_e2e::tick(self);
        super::shell_e2e::tick(self);
        #[cfg(feature = "e2e-hooks")]
        super::sidebar_e2e::tick(self);
        let now = Instant::now();
        self.update_toast(now);
        self.update_chips(now);
        let visible = self.visible_panes();
        for &id in &visible {
            if self.panes.has(id) {
                self.update_content(id, now);
            }
        }
        self.note_background_output();
        let eff = self.eff();
        // The skin advances by real frame time; the first frame after an idle period starts
        // the motion from where it is (dt = 0) instead of jumping by the idle time.
        let dt = if self.was_animating {
            (now - self.last_step).as_secs_f32()
        } else {
            0.0
        };
        self.last_step = now;
        let clock = (now - self.clock0).as_secs_f32();
        self.pane_focus.step(dt);
        for &id in &visible {
            let dim = self.pane_dim(id);
            if let Some(slot) = self.panes.get_mut(id) {
                slot.skin.set_clock(clock);
                slot.skin.step(&eff, dt);
                slot.skin.set_lamp_dim(dim);
            }
        }
        // Ink-state map: computed on the map thread from the light of an earlier frame and
        // uploaded here when it arrives (one frame of latency, D56).
        let t_map = Instant::now();
        let mut map_changed = false;
        while let Ok(result) = self.map_worker.results.try_recv() {
            let Some(id) = self.map_queue.pop_front() else {
                break;
            };
            let skin = self.panes.get_mut(id).map(|s| &mut s.skin);
            if let Some(skin) = skin
                && skin.finish_map_job(result)
            {
                self.renderer
                    .upload_pane_ink_map(super::rid(id), skin.map());
                map_changed = true;
            }
        }
        let map_us = t_map.elapsed().as_secs_f64() * 1e6;
        let fall = self.fall_frame(now);
        let wan = self.wan_frame(now);
        let blast = self.blast_frame(now);
        let glass = self.glass_frame(now);
        let mark_draw = self.mark_frame(now);
        let actor_draw = self.actor_frame(now);
        let pointing = self.step_point(now);
        // The visual bell pulse runs its frames to its end (D-FIX-03).
        let bell = self.bell_frame();
        let animating = bell
            || self.pane_focus.animating()
            || visible
                .iter()
                .any(|id| self.slot_view(*id).is_some_and(|(_, s)| s.animating()));
        // Flicker: evaluated at most every 1/30 s; a frame is drawn only when the brightness
        // moved by a visible step.
        let mut flicker_due = false;
        if !self.flicker_running() {
            self.next_flicker = None;
        } else if self
            .next_flicker
            .is_none_or(|t| now + Duration::from_millis(2) >= t)
        {
            self.next_flicker = Some(now + flicker_interval());
            flicker_due = (self.panes.active().skin.flicker_value(&eff, true) - self.last_flicker)
                .abs()
                >= FLICKER_MIN_STEP;
        }
        let drawn: Vec<_> = visible.iter().map(|&id| super::rid(id)).collect();
        // The weather moves on every frame of its own ticks, so its frames are never dropped.
        let weather = self.weather_running();
        let game = self.game.needs_frames();
        if !self.renderer.needs_frame_in(Some(&drawn))
            && !self.force_frame
            && !map_changed
            && !self.was_animating
            && !animating
            && !flicker_due
            && !fall.draw
            && !wan.draw
            && !blast
            && !glass
            && !mark_draw
            && !actor_draw
            && !pointing
            && !weather
            && !game
        {
            // Nothing to draw: a dropped (stale) map result is recomputed now rather than at
            // the next input.
            self.submit_map_jobs(&visible, &eff, false, animating);
            return;
        }
        self.was_animating = animating;
        let (scene, panes) = self.scene_params(&visible, &eff);
        self.step_weather(now);
        self.step_game(now);
        let chrome = self.chrome();
        self.last_flicker = scene.flicker;
        // While occluded (`--render-occluded` only) there is no drawable: skip the attempt.
        let current = if self.occluded {
            wgpu::CurrentSurfaceTexture::Occluded
        } else {
            let t_acquire = Instant::now();
            let current = self.surface.get_current_texture();
            if let Some(b) = &mut self.bench {
                b.acquire(t_acquire.elapsed());
            }
            current
        };
        let tex = match current {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Some(t),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.gpu.device, &self.config);
                self.window.request_redraw();
                return;
            }
            other => {
                tracing::debug!(?other, "no surface texture");
                if !self.render_occluded {
                    // No drawable (display asleep, hidden): animation frames only try again
                    // every DRAWABLE_RETRY until one gets it, or an event (occlusion, focus,
                    // resize, output) brings the window back.
                    self.no_drawable = true;
                    self.drawable_retry = Some(now + DRAWABLE_RETRY);
                    self.was_animating = false;
                    self.fall.end_all();
                    self.wan_end(now);
                    return;
                }
                None
            }
        };
        self.no_drawable = false;
        self.actors.drawn();
        if tex.is_some()
            && let Some(p) = &mut self.pacer
        {
            p.drawn(now);
        }
        let timing = if let Some(tex) = tex {
            let view = tex
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let timing = self.renderer.render_scene(&view, &scene, &panes, &chrome);
            self.window.pre_present_notify();
            self.gpu.queue.present(tex);
            timing
        } else {
            // No drawable (locked screen): render offscreen at no more than 60 Hz, as vsync
            // would, and wait for the GPU so the frame's cost is real.
            let now = Instant::now();
            if let Some(last) = self.last_frame
                && now < last + FALLBACK_FRAME
            {
                self.paced_redraw = Some(last + FALLBACK_FRAME);
                return;
            }
            let (w, h) = (
                self.panes.active().geo.window_w,
                self.panes.active().geo.window_h,
            );
            if self
                .fallback
                .as_ref()
                .is_none_or(|o| o.width != w || o.height != h)
            {
                self.fallback = Some(Offscreen::new(&self.gpu.device, w, h, self.config.format));
            }
            let Some(off) = &self.fallback else { return };
            let timing = self
                .renderer
                .render_scene(&off.view, &scene, &panes, &chrome);
            #[cfg(feature = "e2e-hooks")]
            let submitted = super::latency_e2e::now_ns();
            let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
            #[cfg(feature = "e2e-hooks")]
            if let Some(probe) = &mut self.latency {
                probe.frame_done(submitted, super::latency_e2e::now_ns());
            }
            timing
        };
        let now = Instant::now();
        self.last_frame = Some(now);
        #[cfg(feature = "e2e-hooks")]
        {
            super::perf_counts::bump(&super::perf_counts::RENDERED);
            super::perf_counts::note_frame(t_frame);
        }
        self.force_frame = false;
        if let Some(probe) = &mut self.latency {
            probe.presented(now);
        }
        if self.output_seen && !self.output_logged {
            self.output_logged = true;
            tracing::info!(
                ms = (now - self.started).as_millis(),
                "first output frame after process start"
            );
        }
        self.frames += 1;
        #[cfg(feature = "e2e-hooks")]
        super::sidebar_e2e::after_frame(self);
        // At most one map job per rendered frame: its result wakes the loop (MapReady), so
        // submitting on frames that were not drawn would spin through the map thread.
        let eff = self.eff();
        self.submit_map_jobs(&visible, &eff, true, animating);
        if animating || fall.more {
            self.window.request_redraw();
        }
        if self.renderer.prepare_stats().atlas_overflow && !self.atlas_overflow_logged {
            self.atlas_overflow_logged = true;
            tracing::warn!(
                "glyph atlas overflow: more distinct glyphs in one frame than 4 pages hold"
            );
        }
        if self.frames == 1 {
            tracing::info!(
                ms = (now - self.started).as_millis(),
                "first frame after process start"
            );
        }
        if let Some(b) = &mut self.bench {
            b.frame(now);
        }
        tracing::debug!(
            frame = self.frames,
            rows = self.renderer.prepare_stats().rows_rebuilt,
            pass_a_us = timing.cpu_pass_a_us as u64,
            pass_b_us = timing.cpu_pass_b_us as u64,
            map_us = map_us as u64,
            animating,
            "frame"
        );
    }

    /// The window size, scale, cell size or tab count changed: every visible pane gets its
    /// rectangle from the layout and its PTY the matching size.
    pub(crate) fn relayout(&mut self) {
        self.relayout_panes();
    }

    pub(crate) fn resized(&mut self, width: u32, height: u32) {
        let (w, h) = crate::win::clamp_surface(
            width,
            height,
            self.gpu.device.limits().max_texture_dimension_2d,
        );
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&self.gpu.device, &self.config);
        self.relayout();
        self.sidebar_resized();
    }

    pub(crate) fn scale_changed(&mut self, scale: f32) {
        #[cfg(feature = "e2e-hooks")]
        super::perf_counts::bump(&super::perf_counts::SCALE_CHANGED);
        // HiDPI change: re-rasterise at the new backing scale (SPEC 5.6). Falling glyphs would
        // no longer match their atlas entries or sizes: the falls end (FR-FX-9).
        self.fall.end_all();
        self.wan_end(Instant::now());
        if let Err(e) = self.renderer.set_font_size(self.font_size, scale) {
            tracing::error!("font size: {e}");
        }
        let size = self.window.inner_size();
        self.resized(size.width, size.height);
    }

    /// Renders the current content offscreen and writes a PNG.
    pub(crate) fn shot(
        &mut self,
        path: &Path,
        select: Option<crate::cli::SelectArg>,
    ) -> Result<(), String> {
        if let Some(((r1, c1), (r2, c2))) = select {
            use inkterm_term::{SelectionKind, Side};
            self.panes.active().pane.term.start_selection(
                SelectionKind::Simple,
                ViewportPoint { row: r1, col: c1 },
                Side::Left,
            );
            self.panes
                .active()
                .pane
                .term
                .update_selection(ViewportPoint { row: r2, col: c2 }, Side::Right);
            self.panes.active_mut().pane.snapshot_due = true;
        }
        let now = Instant::now();
        let visible = self.visible_panes();
        for &id in &visible {
            if self.panes.has(id) {
                self.update_content(id, now);
            }
        }
        let eff = self.eff();
        self.pane_focus.snap();
        let light = self.window_light();
        for &id in &visible {
            let dim = self.pane_dim(id);
            if let Some(slot) = self.panes.get_mut(id) {
                slot.skin.set_lamp_dim(dim);
                if slot.skin.update_map_with(&slot.geo, &eff, &light) {
                    self.renderer
                        .upload_pane_ink_map(super::rid(id), slot.skin.map());
                }
                // Screenshots show the cursor whatever the blink phase (deterministic shots).
                content!(self, id).set_cursor(slot.pane.drawn_cursor);
            }
        }
        let off = Offscreen::new(
            &self.gpu.device,
            self.panes.active().geo.window_w,
            self.panes.active().geo.window_h,
            self.config.format,
        );
        let (scene, panes) = self.scene_params(&visible, &eff);
        let chrome = self.chrome();
        self.renderer.force_pass_a();
        self.renderer
            .render_scene(&off.view, &scene, &panes, &chrome);
        let mut bytes = off
            .read(&self.gpu.device, &self.gpu.queue)
            .map_err(|e| e.to_string())?;
        if matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for px in bytes.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        let img = image::RgbaImage::from_raw(
            self.panes.active().geo.window_w,
            self.panes.active().geo.window_h,
            bytes,
        )
        .ok_or("bad image size")?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        img.save(path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(row: usize, kind: PromptMarkKind, failed: bool) -> PromptRowMark {
        PromptRowMark { row, kind, failed }
    }

    #[test]
    fn only_prompt_start_rows_get_a_gutter_mark() {
        let rows = [
            mark(2, PromptMarkKind::PromptStart, false),
            mark(3, PromptMarkKind::OutputStart, false),
            mark(9, PromptMarkKind::PromptStart, true),
            mark(12, PromptMarkKind::CommandEnd(Some(1)), true),
        ];
        assert_eq!(
            gutter_marks(&rows),
            vec![
                GutterMark {
                    row: 2,
                    failed: false
                },
                GutterMark {
                    row: 9,
                    failed: true
                }
            ]
        );
        assert!(gutter_marks(&[]).is_empty());
    }

    /// The event loop's rule (`App::new_events`): it sleeps until a window's deadline, asks for
    /// it again when it wakes and draws only a deadline that has passed. The weather's tick
    /// passes that rule on its own: a frame on every tick of its 1/60 s grid, about 60 a
    /// second, the first one at once (D333; a tick taken from the time of asking was always
    /// ahead of the clock and never drawn).
    #[test]
    fn the_weather_tick_is_drawn_by_the_event_loop_60_times_a_second() {
        let epoch = Instant::now();
        assert_eq!(
            weather_tick(epoch, None),
            epoch,
            "due at once before it moved"
        );
        let mut last = None;
        let mut now = epoch + Duration::from_millis(3);
        let mut frames = 0;
        let mut spins = 0;
        while now < epoch + Duration::from_secs(1) {
            // Sleeps until the deadline and wakes a little after it.
            now = now.max(weather_tick(epoch, last)) + Duration::from_micros(300);
            if now >= weather_tick(epoch, last) {
                // The frame steps the weather (`step_weather`): its next tick is ahead again.
                last = Some(now);
                frames += 1;
                assert!(weather_tick(epoch, last) > now);
            } else {
                spins += 1;
            }
        }
        assert!((58..=61).contains(&frames), "{frames} frames in a second");
        assert_eq!(spins, 0, "every wake draws");
        // A frame that comes late (the window was busy) makes the next tick due at once.
        let late = epoch + Duration::from_millis(500);
        assert!(weather_tick(epoch, Some(epoch + Duration::from_millis(400))) <= late);
        // The rule before D333 took the next tick from the time of asking: under the same loop
        // it is never due, so the weather alone drew no frame (visible window, no flicker,
        // blink or Father Frost: 69 frames in 14 s, all from start-up and the reload).
        let asked = |now: Instant| {
            let ticks = now.saturating_duration_since(epoch).as_secs_f32() * WEATHER_FPS;
            epoch + Duration::from_secs_f32((ticks.floor() + 1.0) / WEATHER_FPS)
        };
        let mut now = epoch + Duration::from_millis(3);
        let mut drawn = 0;
        while now < epoch + Duration::from_secs(1) {
            now = asked(now) + Duration::from_micros(300);
            if now >= asked(now) {
                drawn += 1;
            }
        }
        assert_eq!(drawn, 0, "a tick always ahead of the clock is never drawn");
    }

    /// An acquire that finds no drawable with no occlusion event before or after it (a window
    /// made in the background or while the screen is locked) no longer stops the frames for
    /// good: the weather asks again every 250 ms without spinning, and the first frame that
    /// gets a drawable resumes 60 a second. Occluded: nothing is asked for.
    #[test]
    fn a_window_without_a_drawable_tries_again_and_resumes_the_weather() {
        let epoch = Instant::now();
        let mut gate = FrameGate {
            occluded: false,
            no_drawable: None,
            render_occluded: false,
            pace_waiting: false,
        };
        // The event loop: sleeps until the deadline, wakes a little after it and draws it once
        // it has passed; an acquire fails until `visible_at`.
        let visible_at = epoch + Duration::from_secs(2);
        let (mut last, mut now) = (None, epoch);
        let (mut tries, mut frames, mut spins) = (0, 0, 0);
        while now < epoch + Duration::from_secs(3) {
            let due = gated_deadline(gate, Some(weather_tick(epoch, last)))
                .expect("the weather always asks for a frame here");
            now = now.max(due) + Duration::from_micros(300);
            if now < due {
                spins += 1;
                continue;
            }
            if now < visible_at {
                // No drawable: `redraw` sets the latch and the retry; no Occluded event.
                tries += 1;
                gate.no_drawable = Some(now + DRAWABLE_RETRY);
                let next = gated_deadline(gate, Some(weather_tick(epoch, last)));
                let ahead = next.expect("still asks").saturating_duration_since(now);
                assert!(ahead >= Duration::from_millis(249), "{ahead:?}");
            } else {
                // A drawable: the latch clears and the weather steps.
                gate.no_drawable = None;
                last = Some(now);
                frames += 1;
            }
        }
        assert_eq!(spins, 0, "every wake draws or tries");
        assert!((8..=9).contains(&tries), "{tries} tries in 2 s");
        assert!(
            (58..=62).contains(&frames),
            "{frames} frames in the second after"
        );
        // Before the fix the latch asked for nothing: the weather never drew again.
        gate.no_drawable = Some(epoch);
        assert!(gated_deadline(gate, Some(epoch)).is_some());
        // Nothing wants a frame: no retry. Occluded or waiting for the display link: nothing.
        assert_eq!(gated_deadline(gate, None), None);
        let occluded = FrameGate {
            occluded: true,
            ..gate
        };
        assert_eq!(gated_deadline(occluded, Some(epoch)), None);
        let paced = FrameGate {
            no_drawable: None,
            pace_waiting: true,
            ..gate
        };
        assert_eq!(gated_deadline(paced, Some(epoch)), None);
        // A window that draws offscreen anyway is never gated.
        let offscreen = FrameGate {
            render_occluded: true,
            ..occluded
        };
        assert_eq!(gated_deadline(offscreen, Some(epoch)), Some(epoch));
    }
}

#[cfg(test)]
mod reading_tests {
    use super::reading_decision;
    use inkterm_term::{PtyOptions, TermSize, Terminal, TerminalConfig};
    use std::time::{Duration, Instant};

    /// Child output on a real PTY: the snapshot shows a hidden cursor and, after longer than
    /// the old 500 ms trigger, the decision still is "not reading" (D139).
    fn hidden_cursor_never_reads(script: &str) {
        let options = PtyOptions {
            command: Some(vec![
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                script.to_owned(),
            ]),
            pane_id: 13,
            ..PtyOptions::default()
        };
        let t = Terminal::spawn(
            TermSize::new(4, 20),
            TerminalConfig::default(),
            &options,
            || {},
        )
        .expect("spawn");
        let start = Instant::now();
        while t.snapshot().cursor.visible {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "cursor never hidden"
            );
            let _ = t.take_events();
            std::thread::sleep(Duration::from_millis(10));
        }
        let hidden_at = Instant::now();
        while hidden_at.elapsed() < Duration::from_millis(900) {
            let snap = t.snapshot();
            assert!(!snap.cursor.visible);
            assert!(!reading_decision(&snap, false, true, false));
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn hidden_cursor_on_the_alt_screen_does_not_read() {
        hidden_cursor_never_reads(r"printf '\033[?1049h\033[?25l'; sleep 1.5");
    }

    #[test]
    fn hidden_cursor_on_the_primary_screen_does_not_read() {
        hidden_cursor_never_reads(r"printf '\033[?25l'; sleep 1.5");
    }

    #[test]
    fn the_other_reading_triggers_still_read() {
        let mut away = inkterm_term::Snapshot {
            display_offset: 5,
            ..Default::default()
        };
        away.cursor.row = None;
        let home = inkterm_term::Snapshot::default();
        assert!(reading_decision(&away, false, true, false));
        assert!(reading_decision(&home, false, true, true));
        assert!(!reading_decision(&away, true, true, true), "carry suspends");
        assert!(!reading_decision(&away, false, false, true), "setting off");
        assert!(!reading_decision(&home, false, true, false));
    }
}
