//! Clear-screen letter fall in the window (FR-FX-3, 4, 6, 7, 9): per-pane engine switches,
//! applying published clear snapshots, the per-frame step that hands the draw list to the
//! renderer, and the lifecycle table. The logic is in [`crate::fall::FallDriver`]; this is
//! the glue to the window's panes, renderer, sounds and clock.

use super::{Win, fall_e2e, rid};
use crate::fall::{PaneGeo, SoundGates, Step};
use inkterm_render::window::PaneId as RenderPane;
use inkterm_term::ClearSnapshot;
use std::rc::Rc;
use std::time::Instant;

impl Win {
    /// Frame time of `now` on the fall's clock (seconds since the window's clock origin).
    pub(crate) fn fall_time(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.clock0).as_secs_f64()
    }

    /// Sets the occlusion state (occluded, minimised, hotkey window hidden). Every fall of
    /// the window ends at once and no clear is captured while it is not drawn (FR-FX-9).
    pub(crate) fn set_occluded(&mut self, occluded: bool) {
        self.occluded = occluded;
        self.sidebar_visible(!occluded);
        if !occluded {
            self.occlusion_ended();
        }
        if occluded {
            self.wan_hide();
        } else {
            self.wan_resume();
        }
        self.mark_sync(self.panes.active_id());
        self.fall_sync();
    }

    /// The window is drawn again: every visible pane takes a snapshot and converts all its rows,
    /// as the damage taken while occluded (D-SB-al) was not drawn.
    fn occlusion_ended(&mut self) {
        for id in self.visible_panes() {
            if let Some(pane) = self.pane_mut(id) {
                pane.snapshot_due = true;
                pane.reconvert = true;
            }
        }
        self.force_frame = true;
    }

    /// Brings the engine hooks and the live falls in line with what is drawn and wanted:
    /// a pane hooks only while the effect is wanted and the pane is drawn (visible tab, not
    /// hidden by zoom, window not occluded); a pane that is not drawn loses its glyphs.
    pub(crate) fn fall_sync(&mut self) {
        let drawn = !self.occluded || self.render_occluded;
        let visible = if drawn {
            self.visible_panes()
        } else {
            self.fall.end_all();
            Vec::new()
        };
        let want = self.fall.wanted();
        let max = self.fall.max_glyphs();
        for id in self.model.all_panes() {
            let shown = visible.contains(&id);
            if !shown {
                self.fall.end_pane(rid(id).0);
            }
            let on = want && shown;
            if let Some(p) = self.pane_mut(id) {
                if on != p.fall_on {
                    if on {
                        // Clears that arrived while the pane was not drawn stay instant.
                        p.term.discard_fall_pending();
                    }
                    p.term.set_fall_wanted(on);
                    p.fall_on = on;
                }
                if on {
                    p.term.set_fall_max_glyphs(max);
                }
            }
        }
    }

    /// `[effects]` changed (live reload).
    pub(crate) fn fall_config_changed(&mut self) {
        let t = self.fall_time(Instant::now());
        self.fall.set_config(self.opts_layout.effects, t);
        self.fall_sync();
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Reduce Motion may have changed: asks the policy seam again (FR-FX-7).
    pub(crate) fn fall_motion_changed(&mut self) {
        let t = self.fall_time(Instant::now());
        self.fall.sync_motion(self.motion.as_ref(), t);
        self.fall_sync();
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Applies the clear snapshots pane `pn` just published: its glyphs start to fall
    /// from this frame (`t0 = now`). The renderer draws them from its atlas through the same
    /// glyph cache as the rows.
    pub(crate) fn fall_apply(
        &mut self,
        pn: crate::layout::tree::PaneId,
        clears: &[ClearSnapshot],
        now: Instant,
    ) {
        let id = rid(pn).0;
        self.fall.set_pane(id, PaneGeo::of(&self.panes.at(pn).geo));
        let t = self.fall_time(now);
        let renderer = &mut self.renderer;
        let mut register = |pane: u32, glyph| renderer.fall_register(RenderPane(pane), glyph);
        let n = self
            .fall
            .apply(t, id, clears, &self.color_policy, &mut register);
        if n > 0 {
            fall_e2e::started(self, clears.iter().map(|c| c.glyphs.len()).sum());
            self.force_frame = true;
            self.window.request_redraw();
        }
    }

    /// One frame of the fall: ends it when the atlas moved under it, advances the physics,
    /// plays the landing ticks and gives the renderer the glyphs to draw. The caller renders
    /// a frame when [`Step::draw`] and asks for the next one only when [`Step::more`] (no timer
    /// while idle, SPEC 9).
    pub(crate) fn fall_frame(&mut self, now: Instant) -> Step {
        fall_e2e::arm(self);
        if self.renderer.take_fall_dropped() {
            self.fall.end_all();
            self.letters_home(now);
            self.blast_drop_all();
        }
        let rebuilds = self.renderer.glyph_rebuilds();
        if rebuilds != self.fall_rebuilds {
            self.fall_rebuilds = rebuilds;
            self.fall.end_all();
            self.letters_home(now);
            self.blast_drop_all();
        }
        if self.fall.is_idle() && !self.renderer.fall_live() {
            // Also frees glyphs registered for a trigger that fell at once.
            self.renderer.fall_release();
            return Step::default();
        }
        for id in self.visible_panes() {
            if let Some((geo, _)) = self.slot_geo(id) {
                self.fall.set_pane(rid(id).0, PaneGeo::of(&geo));
            }
        }
        let t = self.fall_time(now);
        let gates = SoundGates {
            sound_enabled: self.sounds.typing_on(),
            secure_muted: self.sounds.muted_now(),
            key_window: self.focused && !self.occluded,
        };
        let sounds = Rc::clone(&self.sounds);
        let mut land = |impact: f32| sounds.land(impact);
        let (step, items) = self.fall.step(t, gates, &mut land);
        let active = step.more || !items.is_empty();
        self.hand_fall();
        if !active && !self.renderer.fall_live() {
            // Nothing falls any more: the glyph handles and buffers are released.
            self.renderer.fall_release();
        }
        fall_e2e::step(self, active);
        step
    }
}
