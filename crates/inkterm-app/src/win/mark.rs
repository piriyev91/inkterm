//! Command-result mark glue of the window (FR-MARK-1, -3, -6, -7): feeds each pane's
//! [`crate::mark::MarkDriver`] from the qualifying OSC 133 `D` and applies the gates (switch,
//! plain mode, tab shown, window drawn, search open) that end a mark at once. The logic is in
//! `crate::mark`; the drawing glue is here too: each due clip frame is flattened to figure
//! geometry (`inkterm_render::lottie`) and handed to the renderer as a `FigureDraw` per pane
//! (`WP1c`, `WP1e`).

use super::{Win, rid};
use crate::layout::tree::PaneId;
use crate::mark::{Gate, MarkKind, Started};
use inkterm_render::lottie::{self, Clip, ColourMode, Place};
use inkterm_render::mark::{self as geom, ClipBounds, PaneBand, Rect4};
use inkterm_render::stroke::{FigureDraw, FigureGeometry, MARK_SLOTS};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

/// Estimated width of one character of the native window title, pt. The title is drawn by
/// AppKit and cannot be measured, so the layout assumes macOS centres it in the window: its box
/// is `chars x 7.5 pt + 16 pt` wide around the window centre, `STRIP_OBSTACLE_PT` tall, and the
/// traffic lights occupy `0..LIGHTS_PT` at the left. A mark whose box would touch either falls
/// back to the padding-only band (FR-MARK-3). Coordinator-accepted estimate (`WP1e`).
const TITLE_CHAR_PT: f32 = 7.5;
/// Height range of the title and the traffic lights in the strip, pt.
const STRIP_OBSTACLE_PT: [f32; 2] = [4.0, 24.0];
/// Width reserved at the left of the strip for the traffic lights, pt.
const LIGHTS_PT: f32 = 78.0;

/// The last geometry of a pane's mark and what it was flattened for.
pub(crate) struct Cached {
    kind: MarkKind,
    frame_bits: u64,
    factor_bits: u64,
    geometry: Arc<FigureGeometry>,
    version: u64,
}

/// The window's mark drawing state.
pub(crate) struct MarkGfx {
    flat: lottie::Flattener,
    cache: HashMap<PaneId, Cached>,
    version: u64,
    /// The renderer holds figures from this module.
    live: bool,
    /// More marks than figure slots were dropped once already (logged once per window).
    warned: bool,
    /// The title obstacle of the strip, kept until the title or the window width changes.
    title: RefCell<TitleObstacle>,
}

/// The estimated box of the native title in the strip (see [`TITLE_CHAR_PT`]), recomputed only
/// when the title text, the window width or the scale changes.
#[derive(Default)]
struct TitleObstacle {
    title: String,
    window_w: u32,
    scale_bits: u32,
    rect: Rect4,
    valid: bool,
    /// Recomputations so far (tests).
    #[cfg(test)]
    computes: u32,
}

impl TitleObstacle {
    fn get(&mut self, title: &str, window_w: u32, scale: f32) -> Rect4 {
        if !self.valid
            || self.window_w != window_w
            || self.scale_bits != scale.to_bits()
            || self.title != title
        {
            let w = title.chars().count() as f32 * TITLE_CHAR_PT + 16.0;
            let cx = window_w as f32 * 0.5;
            let [y0, y1] = STRIP_OBSTACLE_PT.map(|v| v * scale);
            self.rect = [cx - w * 0.5 * scale, y0, cx + w * 0.5 * scale, y1];
            self.title.clear();
            self.title.push_str(title);
            self.window_w = window_w;
            self.scale_bits = scale.to_bits();
            self.valid = true;
            #[cfg(test)]
            {
                self.computes += 1;
            }
        }
        self.rect
    }
}

/// Drops the cached figures of panes that no longer exist (a pane closed mid-mark).
fn retain_live<V>(cache: &mut HashMap<PaneId, V>, live: &HashSet<PaneId>) {
    cache.retain(|id, _| live.contains(id));
}

/// Admits the mark of one more pane when a figure slot is left (`list_len` figures so far);
/// otherwise ends that pane's mark at once so it never appears mid-play, and logs once per
/// window. True when admitted.
fn admit_mark(list_len: usize, driver: &mut crate::mark::MarkDriver, warned: &mut bool) -> bool {
    if list_len < MARK_SLOTS {
        return true;
    }
    driver.end_now();
    if !*warned {
        *warned = true;
        tracing::warn!(
            slots = MARK_SLOTS,
            "more result marks than figure slots; dropped"
        );
    }
    false
}

/// The geometry and version a pane keeps when its figure is flattened again: the previous
/// entry's, when the kind, the factor and the geometry are all unchanged (so the atlas slot is
/// not encoded again, e.g. the still tail of the OK clip); otherwise a new version from `next`.
fn reuse_or_bump(
    prev: Option<&Cached>,
    kind: MarkKind,
    factor_bits: u64,
    geometry: FigureGeometry,
    next: &mut u64,
) -> (Arc<FigureGeometry>, u64) {
    if let Some(c) =
        prev.filter(|c| c.kind == kind && c.factor_bits == factor_bits && *c.geometry == geometry)
    {
        return (c.geometry.clone(), c.version);
    }
    *next += 1;
    (Arc::new(geometry), *next)
}

impl Default for MarkGfx {
    fn default() -> Self {
        Self {
            flat: lottie::Flattener::new(),
            cache: HashMap::new(),
            version: 0,
            live: false,
            warned: false,
            title: RefCell::new(TitleObstacle::default()),
        }
    }
}

fn clip_of(kind: MarkKind) -> Option<(&'static Clip, ClipBounds)> {
    let (clip, name) = match kind {
        MarkKind::Ok => (lottie::mark_ok()?, "mark-ok"),
        MarkKind::Fail => (lottie::mark_fail()?, "mark-fail"),
    };
    Some((clip, geom::recorded_bounds(name)?))
}

/// The clip frame a state draws. The last content slot and Reduce Motion show the clamped final
/// frame (`op - 1`, FR-MARK-6), not the frame the slot's own time maps to.
fn clip_frame(clip: &Clip, st: &crate::mark::State) -> f64 {
    if st.last_slot {
        clip.last_frame()
    } else {
        clip.frame_at(st.t)
    }
}

impl Win {
    /// The mark's clock: seconds since the window's clock origin (the fall's clock).
    pub(crate) fn mark_time(&self, now: Instant) -> f64 {
        self.fall_time(now)
    }

    /// The gate of pane `id`: `shown` is true when the pane is drawn (shown tab, not hidden by
    /// zoom) and `search` when its search overlay is open.
    fn mark_gate(&self, pn: PaneId, id: PaneId, shown: bool, search: bool) -> Gate {
        Gate {
            cfg: self.opts_layout.effects.result_mark,
            plain: self.look.plain,
            visible: shown && (self.render_occluded || !(self.occluded || self.no_drawable)),
            search,
            band_ok: !shown || self.mark_layout(pn, id, MarkKind::Ok).is_some(),
        }
    }

    /// Where the mark of pane `id` goes (FR-MARK-3, D237); `None` when there is no room.
    pub(crate) fn mark_layout(
        &self,
        pn: PaneId,
        id: PaneId,
        kind: MarkKind,
    ) -> Option<geom::MarkLayout> {
        let (geo, _) = self.slot_geo(id)?;
        let (_, bounds) = clip_of(kind)?;
        let s = geo.scale;
        let strip_pt = self
            .model
            .computed()
            .and_then(|c| c.pane(id).map(|p| p.grid_top_inset))
            .unwrap_or(0.0) as f32;
        let strip = (strip_pt * s).round();
        let mut obstacles: Vec<Rect4> = Vec::new();
        if strip > 0.0 {
            // The title read here is the title of pane `pn` or its cached fallback
            // (`refresh_title`); no AppKit call and no allocation per mark frame.
            let title = self
                .panes
                .at(pn)
                .pane
                .title
                .as_deref()
                .unwrap_or(&self.panes.at(pn).pane.auto_title);
            obstacles.push(self.gfx.title.borrow_mut().get(title, geo.window_w, s));
            let [y0, y1] = STRIP_OBSTACLE_PT.map(|v| v * s);
            obstacles.push([0.0, y0, LIGHTS_PT * s, y1]);
        }
        let band = PaneBand {
            scale: s,
            sheet: [geo.sheet.x0, geo.sheet.y0, geo.sheet.x1, geo.sheet.y1],
            grid_y: geo.grid_y,
            strip,
            obstacles: &obstacles,
            search_open: self.pane_ref(id).is_some_and(|p| p.search.is_some()),
        };
        geom::layout(&band, &bounds)
    }

    /// A `CommandFinished` of pane `id`: a qualifying `D` starts or queues the mark of
    /// that pane (FR-MARK-1, -6). The handler of the event is the hook point of FR-MARK-8.
    pub(crate) fn mark_finished(
        &mut self,
        id: PaneId,
        status: Option<i32>,
        ran: bool,
        in_active_tab: bool,
    ) {
        let gate = self.mark_gate(
            id,
            id,
            in_active_tab && !self.panes.at(id).pane.hidden && self.visible_panes().contains(&id),
            self.panes.at(id).pane.search.is_some(),
        );
        let now = self.mark_time(Instant::now());
        let reduced = self.motion.reduce_motion();
        let what = self
            .panes
            .at_mut(id)
            .pane
            .mark
            .finished(now, status, ran, gate, reduced);
        if what != Started::No {
            tracing::debug!(?what, pane = id.0, ?status, "result mark");
        }
        if what == Started::Start {
            mark_e2e::started(self, status);
            self.force_frame = true;
            self.window.request_redraw();
        }
    }

    /// Re-evaluates the gate of every pane: a closed one ends its mark at once (switch off by
    /// live reload, plain mode, tab no longer shown, window hidden or occluded, search opened,
    /// band too small). Cheap when no mark runs.
    pub(crate) fn mark_sync(&mut self, pn: PaneId) {
        if !self.all_panes().any(|p| p.mark.active()) {
            return;
        }
        let shown = self.visible_panes();
        let mut ended = false;
        for id in self.model.all_panes() {
            let in_shown = shown.contains(&id);
            let Some(p) = self.pane_ref(id) else { continue };
            let gate = self.mark_gate(pn, id, in_shown && !p.hidden, p.search.is_some());
            if let Some(p) = self.pane_mut(id) {
                ended |= p.mark.set_gate(gate);
            }
        }
        if ended {
            self.force_frame = true;
            self.window.request_redraw();
        }
    }

    /// The next instant a mark step is due: the next 30 fps frame or the end of a debounce
    /// window; `None` when no mark runs (no timer, SPEC 9).
    pub(crate) fn mark_deadline(&self) -> Option<Instant> {
        if self.occluded && !self.render_occluded {
            return None;
        }
        if self.pace_waiting() {
            return None;
        }
        let t = self
            .all_panes()
            .filter_map(|p| p.mark.deadline())
            .fold(None::<f64>, |a, t| Some(a.map_or(t, |a| a.min(t))))?;
        Some(self.clock0 + std::time::Duration::from_secs_f64(t.max(0.0)))
    }

    /// One frame step of the marks: starts a coalesced restart that came due, flattens the clip
    /// frame of every pane whose mark has a frame due, hands the complete figure list of this
    /// frame to the renderer and tells the drivers which frames were drawn. True when a frame
    /// must be rendered.
    pub(crate) fn mark_frame(&mut self, now: Instant) -> bool {
        if !self.gfx.live && !self.all_panes().any(|p| p.mark.active()) {
            return false;
        }
        let t = self.mark_time(now);
        let visible = self.visible_panes();
        let mut draw = false;
        let mut list: Vec<FigureDraw> = Vec::new();
        let mut due: Vec<PaneId> = Vec::new();
        let ids: Vec<PaneId> = self.model.all_panes();
        let live_ids: HashSet<PaneId> = ids.iter().copied().collect();
        for id in ids {
            let Some(p) = self.pane_mut(id) else { continue };
            if p.mark.tick(t) {
                draw = true;
            }
            if !p.mark.active() {
                self.gfx.cache.remove(&id);
                continue;
            }
            let is_due = p.mark.needs_frame(t);
            let st = p.mark.state(t);
            if is_due {
                due.push(id);
                draw = true;
            }
            let Some(st) = st.filter(|_| visible.contains(&id)) else {
                continue;
            };
            let Some(l) = self.mark_layout(self.panes.active_id(), id, st.kind) else {
                if let Some(p) = self.pane_mut(id) {
                    p.mark.end_now();
                }
                draw = true;
                continue;
            };
            let mut warned = self.gfx.warned;
            let Some(p) = self.pane_mut(id) else { continue };
            let admitted = admit_mark(list.len(), &mut p.mark, &mut warned);
            self.gfx.warned = warned;
            if !admitted {
                self.gfx.cache.remove(&id);
                draw = true;
                continue;
            }
            if let Some(d) = self.mark_figure(id, st, &l, is_due) {
                list.push(d);
            }
        }
        // A pane closed mid-mark frees its geometry.
        retain_live(&mut self.gfx.cache, &live_ids);
        // The removal frame of a mark that just ended carries no figure: draw it too.
        if self.gfx.live && list.is_empty() {
            draw = true;
        }
        if self.gfx.live || !list.is_empty() {
            self.gfx.live = !list.is_empty();
            self.renderer.set_figures(&list);
        }
        for id in due {
            let Some(p) = self.pane_mut(id) else { continue };
            p.mark.frame_drawn(t);
            let still = p.mark.active();
            self.mark_frames += 1;
            if !still {
                mark_e2e::ended(self);
                self.gfx.cache.remove(&id);
            }
        }
        draw
    }

    /// The figure of pane `id` for this frame: its geometry is flattened again when a frame is
    /// due (or the box size changed), otherwise the last one is reused and only the fade moves.
    fn mark_figure(
        &mut self,
        id: PaneId,
        st: crate::mark::State,
        l: &geom::MarkLayout,
        due: bool,
    ) -> Option<FigureDraw> {
        let (clip, bounds) = clip_of(st.kind)?;
        let scale = self.slot_geo(id)?.0.scale;
        let margin = (geom::SLOT_MARGIN_PT * scale).ceil();
        let frame = clip_frame(clip, &st);
        let factor_bits = l.factor.to_bits();
        let stale = self.gfx.cache.get(&id).is_none_or(|c| {
            c.kind != st.kind
                || c.factor_bits != factor_bits
                || (due && c.frame_bits != frame.to_bits())
        });
        if stale {
            let place = Place {
                scale: l.factor,
                offset: [
                    f64::from(margin) - bounds.drawing[0] * l.factor,
                    f64::from(margin) - bounds.drawing[1] * l.factor,
                ],
            };
            let fr = self.gfx.flat.flatten(clip, frame, place, ColourMode::Own);
            let (geometry, version) = reuse_or_bump(
                self.gfx.cache.get(&id),
                st.kind,
                factor_bits,
                fr.geometry,
                &mut self.gfx.version,
            );
            self.gfx.cache.insert(
                id,
                Cached {
                    kind: st.kind,
                    frame_bits: frame.to_bits(),
                    factor_bits,
                    geometry,
                    version,
                },
            );
        }
        let c = self.gfx.cache.get(&id)?;
        let sheet = self.slot_geo(id)?.0.sheet;
        let m = margin as i32;
        Some(FigureDraw {
            pane: rid(id),
            origin: [l.origin[0] - m, l.origin[1] - m],
            clip: geom::clip(l, [sheet.x0, sheet.y0, sheet.x1, sheet.y1]),
            colour: [1.0; 3],
            fade: st.alpha,
            geometry: c.geometry.clone(),
            version: c.version,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mark::{Gate, MarkDriver, Started};

    const GATE: Gate = Gate {
        cfg: true,
        plain: false,
        visible: true,
        search: false,
        band_ok: true,
    };

    fn running() -> MarkDriver {
        let mut d = MarkDriver::default();
        assert_eq!(d.finished(0.0, Some(0), true, GATE, false), Started::Start);
        d
    }

    /// LOW-3: a pane that is gone frees its cached geometry.
    #[test]
    fn closed_pane_frees_its_geometry() {
        let mut cache: HashMap<PaneId, u8> = (1..=3).map(|n| (PaneId(n), 0)).collect();
        let live: HashSet<PaneId> = [PaneId(1), PaneId(3)].into();
        retain_live(&mut cache, &live);
        let mut left: Vec<u64> = cache.keys().map(|k| k.0).collect();
        left.sort_unstable();
        assert_eq!(left, [1, 3]);
    }

    /// LOW-4: past the figure slots a mark ends at once, once-per-window log flag set.
    #[test]
    fn marks_past_the_slots_end_at_once() {
        let mut warned = false;
        let mut drivers: Vec<MarkDriver> = (0..MARK_SLOTS + 2).map(|_| running()).collect();
        let mut list_len = 0;
        for (i, d) in drivers.iter_mut().enumerate() {
            let ok = admit_mark(list_len, d, &mut warned);
            assert_eq!(ok, i < MARK_SLOTS, "{i}");
            if ok {
                list_len += 1;
            }
            assert_eq!(d.active(), i < MARK_SLOTS, "{i}");
            assert_eq!(warned, i >= MARK_SLOTS, "{i}");
        }
        assert_eq!(list_len, MARK_SLOTS);
    }

    /// LOW-5: the title box is computed once per title / width / scale.
    #[test]
    fn title_obstacle_is_cached() {
        let mut t = TitleObstacle::default();
        let a = t.get("Inkterm", 1000, 2.0);
        assert_eq!(
            t.get("Inkterm", 1000, 2.0).map(f32::to_bits),
            a.map(f32::to_bits)
        );
        assert_eq!(t.computes, 1);
        let b = t.get("A longer title", 1000, 2.0);
        assert!(b[2] - b[0] > a[2] - a[0]);
        t.get("A longer title", 1200, 2.0);
        t.get("A longer title", 1200, 1.0);
        assert_eq!(t.computes, 4);
        // Centred around the window centre.
        let [x0, _, x1, _] = t.get("abcd", 800, 1.0);
        assert!((f32::midpoint(x0, x1) - 400.0).abs() < 1e-3);
    }

    /// LOW-2: the last content slot flattens the clip's final frame `op - 1`.
    #[test]
    fn last_content_slot_draws_the_final_frame() {
        for kind in [MarkKind::Ok, MarkKind::Fail] {
            let (clip, _) = clip_of(kind).expect("clip");
            let mut d = MarkDriver::default();
            assert_eq!(d.finished(0.0, Some(0), true, GATE, false), Started::Start);
            let st = d.state(59.0 / 30.0).unwrap();
            assert!(st.last_slot);
            let frame = clip_frame(clip, &st);
            assert!((frame - (clip.out_frame() - 1.0)).abs() < 1e-9);
            let early = d.state(58.0 / 30.0).unwrap();
            assert!(clip_frame(clip, &early) < clip.last_frame());
        }
    }

    /// The geometry cache keeps a pane's version while kind, factor and geometry are unchanged,
    /// and bumps it when the geometry, the factor or the kind changes.
    #[test]
    fn geometry_cache_version_follows_the_content() {
        let geo = |glow: f32| FigureGeometry {
            capsules: Vec::new(),
            draws: Vec::new(),
            glow,
            radius_px: 0.0,
        };
        let f1 = 1.0f64.to_bits();
        let f2 = 2.0f64.to_bits();
        let mut next = 0;
        let (g, v) = reuse_or_bump(None, MarkKind::Ok, f1, geo(0.5), &mut next);
        assert_eq!((v, next), (1, 1));
        let prev = Cached {
            kind: MarkKind::Ok,
            frame_bits: 0,
            factor_bits: f1,
            geometry: g,
            version: v,
        };
        // Equal geometry: the version is kept, nothing is bumped.
        let (_, v) = reuse_or_bump(Some(&prev), MarkKind::Ok, f1, geo(0.5), &mut next);
        assert_eq!((v, next), (1, 1));
        // Scale (factor) changed: bumped.
        let (_, v) = reuse_or_bump(Some(&prev), MarkKind::Ok, f2, geo(0.5), &mut next);
        assert_eq!((v, next), (2, 2));
        // Kind changed: bumped, even with equal geometry.
        let (_, v) = reuse_or_bump(Some(&prev), MarkKind::Fail, f1, geo(0.5), &mut next);
        assert_eq!((v, next), (3, 3));
        // Geometry changed: bumped.
        let (_, v) = reuse_or_bump(Some(&prev), MarkKind::Ok, f1, geo(0.9), &mut next);
        assert_eq!((v, next), (4, 4));
    }
}

/// Hook `INKTERM_MARK_E2E` for `tests/mark_e2e.rs` and `tests/mark_cpu.rs`: reports every mark's
/// start and end and the frames rendered, to stderr. The window is hidden; everything else is
/// the production path (OSC 133 `D`, the 30 fps deadline, release).
#[cfg(feature = "e2e-hooks")]
mod mark_e2e {
    use super::{MarkKind, Win};
    use std::cell::RefCell;
    use std::time::Instant;

    const ENV: &str = "INKTERM_MARK_E2E";

    #[derive(Default)]
    struct State {
        enabled: Option<bool>,
        started: Option<(Instant, u64, u64, MarkKind)>,
        ended_frames: Option<u64>,
    }

    thread_local! {
        static STATE: RefCell<State> = RefCell::new(State::default());
    }

    fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
        STATE.with(|s| f(&mut s.borrow_mut()))
    }

    fn forced() -> bool {
        with(|s| {
            *s.enabled
                .get_or_insert_with(|| std::env::var_os(ENV).is_some())
        })
    }

    pub(super) fn started(win: &Win, status: Option<i32>) {
        if forced() {
            let kind = status.and_then(crate::mark::classify);
            with(|s| {
                s.ended_frames = None;
                if let Some(k) = kind {
                    s.started = Some((Instant::now(), win.frames, win.mark_frames, k));
                }
            });
            eprintln!("mark e2e: started kind={kind:?}");
        }
    }

    pub(super) fn ended(win: &Win) {
        if !forced() {
            return;
        }
        with(|s| {
            if let Some((at, frames, mf, kind)) = s.started.take() {
                s.ended_frames = Some(win.frames);
                eprintln!(
                    "mark e2e: ended kind={kind:?} frames={} ms={} mark_frames={}",
                    win.frames - frames,
                    at.elapsed().as_millis(),
                    win.mark_frames - mf
                );
            }
        });
    }

    /// Called when the window finishes: reports the frames rendered after the last end.
    pub(crate) fn finish(win: &Win) {
        if !forced() {
            return;
        }
        if let Some(f) = with(|s| s.ended_frames) {
            eprintln!("mark e2e: frames_after_end={}", win.frames - f);
        }
    }
}

#[cfg(not(feature = "e2e-hooks"))]
mod mark_e2e {
    use super::Win;
    pub(super) fn started(_: &Win, _: Option<i32>) {}
    pub(super) fn ended(_: &Win) {}
    pub(crate) fn finish(_: &Win) {}
}

pub(super) use mark_e2e::finish as e2e_finish;
