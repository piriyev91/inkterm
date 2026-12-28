//! The visitors of the dark corner of the window (FR-WAN-3..6, 8; FR-VIS-3..7): the sources of the
//! scheduler (key status, occlusion, hotkey window, the month, input and output stamps), the
//! unlit check with the lamp's pose of the moment, the 24 fps frame that
//! hands Father Frost's bitmap or a visitor's shapes to the renderer, and the lifecycle table. The logic is in
//! [`crate::wanderer::WandererDriver`]; this is the glue to the window's panes, renderer and
//! clock.

use super::{Win, rid};
use crate::volley::Volley;
use crate::wanderer::{Ctx, Out, Switches, WandererDriver, anybody, local_month};
use inkterm_config::schema::Visitors;
use inkterm_render::model::lamp::LampField;
use inkterm_render::model::look::ThemeKind;
use inkterm_render::visitor::Visitor;
use inkterm_render::wanderer::sched::{Action, Conditions};
use inkterm_render::wanderer::{self, Anchor, area_unlit};
use std::time::{Duration, Instant};

/// What a frame step asks of the window (as the fall's `Step`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WanStep {
    /// A frame must be rendered (a new figure, a fade step, or he just left).
    pub draw: bool,
}

/// A fresh seed for the gap generator of a window.
pub(crate) fn seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    nanos ^ u64::from(std::process::id()).rotate_left(32)
}

impl Win {
    /// The wanderer's clock: seconds since the window's clock origin (the fall's clock).
    fn wan_time(&self, now: Instant) -> f64 {
        self.fall_time(now)
    }

    /// The window is the key window, visible, not minimised, not occluded (FR-WAN-4). The
    /// hook of the real-path test forces it (its window is hidden).
    fn wan_visible(&self) -> bool {
        wan_e2e::forced() || (self.focused && !self.occluded && !self.no_drawable)
    }

    /// The scene he depends on, for pane `id` (`None` when it is not drawn).
    fn wan_ctx(&self, id: crate::layout::tree::PaneId) -> Option<Ctx> {
        if !self.visible_panes().contains(&id) {
            return None;
        }
        let (geo, _) = self.slot_geo(id)?;
        let s = geo.sheet;
        Some(Ctx {
            tab: self.model.active().id,
            pane: rid(id).0,
            scale: geo.scale,
            cell: (geo.cell_w.round() as u32, geo.cell_h.round() as u32),
            focused: rid(self.model.focused()).0,
            sheet: [s.x0, s.y0, s.x1, s.y1],
            window: (geo.window_w, geo.window_h),
        })
    }

    /// Hands the driver the switches that gate him: `[visitors]`, Reduce Motion (the
    /// policy seam), plain mode and the daylight theme. Turning one off fades a running
    /// appearance out; turning it back on starts a new gap.
    pub(crate) fn wan_sync(&mut self) {
        let now = self.wan_time(Instant::now());
        let (plain, daylight) = (self.look.plain, self.look.theme == ThemeKind::Daylight);
        let sw = Switches {
            cast: self.opts_layout.effects.visitors,
            reduced: self.motion.reduce_motion(),
            plain,
            daylight,
        };
        self.wan.set_switches(now, sw);
        self.mark_sync(self.panes.active_id());
        self.window.request_redraw();
    }

    /// The window lost key status, was occluded, minimised or hidden (or the hotkey window hid):
    /// he ends at once and no frame follows (FR-WAN-5).
    pub(crate) fn wan_hide(&mut self) {
        self.wan_end(Instant::now());
    }

    /// The window is drawn again after being occluded: a start that came due meanwhile does not
    /// fire at once, a new gap is drawn (FR-WAN-4).
    pub(crate) fn wan_resume(&mut self) {
        let t = self.wan_time(Instant::now());
        self.wan.resume(t);
    }

    /// Ends the appearance at once and releases the bitmap and texture.
    pub(crate) fn wan_end(&mut self, now: Instant) {
        let t = self.wan_time(now);
        self.letters_home(now);
        if self.wan.end_now(t) {
            self.sky.meet(None);
            self.wan_pane = None;
            self.renderer.wanderer_release();
            wan_e2e::ended(self);
            self.force_frame = true;
        }
    }

    /// They keep away while the lamp game is played and until every blasted letter is home
    /// and a broken window whole.
    /// Father Frost does not come while an AI status actor stands in the focused pane's corner;
    /// the others stand beside it (FR-VIS-9).
    fn wan_barred(&self) -> bool {
        let waits = || self.actor_in(self.model.focused()) && !self.wan.others();
        self.game.owns_lamp()
            || !self.blast.game.is_idle()
            || self.glass.broken()
            || (!self.wan.running() && waits())
    }

    /// The next instant a wanderer step is due: the scheduler's one-shot, or the next 24 fps
    /// frame during an appearance (`App::next_deadline`).
    pub(crate) fn wan_deadline(&self) -> Option<Instant> {
        if self.wan_barred() || (self.occluded && !self.render_occluded) {
            return None;
        }
        if self.pace_waiting() {
            return None;
        }
        let t = self.wan.deadline()?;
        Some(self.clock0 + Duration::from_secs_f64(t.max(0.0)))
    }

    /// The deadline passed: runs the scheduler (hard and soft conditions, the unlit check at
    /// the lamp's pose of this moment) and starts the appearance when it is time.
    pub(crate) fn wan_tick(&mut self, now: Instant) -> bool {
        // Stamps of the focused pane (input: `write`, output: content-changing snapshot).
        if let Some(at) = self.wan_input.take() {
            self.wan.note_input(self.wan_time(at));
            self.letters_home(now);
        }
        if let Some(at) = self.wan_output.take() {
            self.wan.note_output(self.wan_time(at));
        }
        if self.wan.running() || self.wan_barred() {
            return false;
        }
        let t = self.wan_time(now);
        let focused = self.model.focused();
        let ctx = self.wan_ctx(focused);
        if !self.wan.due(t) {
            return false;
        }
        let letters = self.pick_letters(focused);
        let actor = self.actor_in(focused);
        let who = self.wan.choose(local_month(), |v| match v {
            Visitor::FatherFrost => !actor,
            Visitor::Hunter => letters.as_ref().is_some_and(Volley::enough),
            _ => true,
        });
        #[cfg(feature = "e2e-hooks")]
        let who = wan_e2e::who().map_or(who, |forced| {
            self.wan.force_next(forced);
            Some(forced)
        });
        let cond = self.wan_conditions(t, who);
        let action = self.wan.tick(t, ctx, || cond);
        match action {
            Action::Start => {
                self.wan_pane = Some(focused);
                self.volley = letters.filter(|_| self.wan.who() == Some(Visitor::Hunter));
                if let Some(v) = &self.volley {
                    self.wan.aim(v.targets());
                }
                // From now on the plow keeps off the place he will land on.
                self.sky.meet(self.wan.body().cloned());
                wan_e2e::started(self);
                self.force_frame = true;
                self.window.request_redraw();
                true
            }
            Action::Skipped(why) => {
                tracing::debug!(?why, "wanderer: cycle skipped");
                false
            }
            Action::Deferred | Action::Idle => false,
        }
    }

    /// The conditions at the due time `t` (FR-WAN-4); the lamp check is FR-WAN-3 for the
    /// focused pane at the lamp's current pose, `light * vignette` before the bottom-model
    /// floor, over the area `who` needs. While the weather's snow plow is in the way of the place he would land on, the
    /// start waits for it.
    fn wan_conditions(&self, t: f64, who: Option<Visitor>) -> Conditions {
        let forced = wan_e2e::forced();
        let somebody = who.is_some();
        // Nobody comes: any place will do, the cycle is skipped for that.
        let who = who.unwrap_or(Visitor::FatherFrost);
        let eff = self.eff();
        let geo = self
            .slot_geo(self.model.focused())
            .map_or(self.panes.active().geo, |g| g.0);
        let field = LampField::new(&geo, &eff);
        let state = self.window_light();
        let scale = f64::from(geo.scale.max(f32::EPSILON));
        let s = geo.sheet;
        let anchor = Anchor {
            right: f64::from(s.x1) / scale,
            bottom: f64::from(s.y1) / scale,
            top: f64::from(s.y0) / scale,
        };
        // On the weather's snow he stands higher: the corner that must be unlit rises with his
        // ground (up to 42 pt on a full layer).
        let [x0, _, x1, _] = who.unlit_box(anchor.right, anchor.bottom);
        let lift = self.weather_area().map_or(0.0, |area| {
            self.sky.stand_lift(&area, geo.scale, &anchor, [x0, x1])
        });
        let unlit = forced
            || area_unlit(
                field.on,
                f64::from(s.w()) / scale,
                who.min_pane_width(),
                who.unlit_box(anchor.right, anchor.bottom + lift),
                scale,
                |p| field.light(&state, p) * field.vignette(p),
            );
        Conditions {
            enabled: anybody(self.opts_layout.effects.visitors),
            somebody,
            plain: self.look.plain,
            daylight: self.look.theme == ThemeKind::Daylight,
            reduce_motion: self.motion.reduce_motion(),
            visible: self.wan_visible(),
            hotkey_window: self.is_hotkey(),
            unlit,
            app_until: None,
            plow_until: self.weather_area().and_then(|area| {
                let span = who.stage(&anchor).map(|x| (x * scale) as f32);
                let wait = self.sky.plow_blocks(&area, geo.scale, span, s.y1)?;
                Some(t + f64::from(wait))
            }),
        }
    }

    /// One frame step of the appearance: applies the lifecycle rules, rasterises the latest due
    /// 24 fps frame and uploads it, or releases the texture when he is gone. The caller renders
    /// when [`WanStep::draw`]; the next frame is a deadline, never a redraw loop (SPEC 9).
    pub(crate) fn wan_frame(&mut self, now: Instant) -> WanStep {
        let Some(id) = self.wan_pane.filter(|_| self.wan.running()) else {
            return WanStep::default();
        };
        if !self.wan_visible() {
            self.wan_end(now);
            return WanStep { draw: true };
        }
        let t = self.wan_time(now);
        let ctx = self.wan_ctx(id);
        let Some((geo, _)) = self.slot_geo(id) else {
            self.wan_end(now);
            return WanStep { draw: true };
        };
        let scale = f64::from(geo.scale.max(f32::EPSILON));
        let anchor = Anchor {
            right: f64::from(geo.sheet.x1) / scale,
            bottom: f64::from(geo.sheet.y1) / scale,
            top: f64::from(geo.sheet.y0) / scale,
        };
        // The snow of the weather under him (window px area, the layer drawn above him): his
        // ground is raised onto it, less the print he presses into it.
        let area = self.weather_area();
        let sky = &self.sky;
        let px = scale as f32;
        let ground = |span: [f64; 2], lying: f64| {
            area.map_or(0.0, |a| {
                let depth = sky.depth(&a, px, (span[0] * scale) as f32, (span[1] * scale) as f32);
                wanderer::snow_floor(&anchor, f64::from(depth), f64::from(a.y1) / scale, lying)
            })
        };
        self.wan.set_weather(self.weather_running());
        let renderer = &mut self.renderer;
        let step = match self.wan.frame(t, ctx.as_ref(), anchor, ground) {
            Out::Idle => WanStep::default(),
            Out::Draw {
                pane,
                origin,
                size,
                rgba,
                dirty,
            } => {
                renderer.set_wanderer(
                    inkterm_render::window::PaneId(pane),
                    origin,
                    size,
                    rgba,
                    dirty,
                );
                WanStep { draw: true }
            }
            Out::Drawn(draw) => {
                renderer.set_visitor(draw);
                WanStep { draw: true }
            }
            Out::End => {
                renderer.wanderer_release();
                self.wan_pane = None;
                wan_e2e::ended(self);
                WanStep { draw: true }
            }
        };
        if step.draw {
            self.letters_step(now);
            // The weather meets him as he is in this frame (or no longer).
            self.sky.meet(self.wan.body().cloned());
        }
        step
    }

    /// The hook of the real-path test: the first appearance is due one second after start.
    #[cfg(feature = "e2e-hooks")]
    pub(crate) fn wan_force_due(&mut self) {
        if wan_e2e::forced() {
            let t = self.wan_time(Instant::now());
            self.wan.force_due(t + 1.0);
        }
    }

    #[cfg(not(feature = "e2e-hooks"))]
    #[allow(clippy::unused_self, reason = "e2e-hooks hook")]
    pub(crate) fn wan_force_due(&mut self) {}
}

/// Hook `INKTERM_WANDERER_E2E` for `tests/wanderer_e2e.rs`: forces the next
/// appearance due one second after start and treats the (hidden) window as visible with an unlit
/// corner; its value names the visitor (`Visitor::name`), anything else is Father Frost, whatever
/// the date and `[visitors]` say. Reports start, end and the frames rendered to stderr. Everything else is the
/// production path (scheduler deadline, 24 fps frames, release).
///
/// Its companion for demos is `INKTERM_SNOW_E2E=<pt>` (`win/weather.rs`): the window starts
/// with Snow weather in effect on a packed layer of that depth, whatever the config file says.
#[cfg(feature = "e2e-hooks")]
mod wan_e2e {
    use super::{Visitor, Win};
    use std::cell::RefCell;
    use std::time::Instant;

    const ENV: &str = "INKTERM_WANDERER_E2E";

    #[derive(Default)]
    struct State {
        enabled: Option<bool>,
        started: Option<(Instant, u64)>,
        ended_frames: Option<u64>,
    }

    thread_local! {
        static STATE: RefCell<State> = RefCell::new(State::default());
    }

    fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
        STATE.with(|s| f(&mut s.borrow_mut()))
    }

    pub(super) fn forced() -> bool {
        with(|s| {
            *s.enabled
                .get_or_insert_with(|| std::env::var_os(ENV).is_some())
        })
    }

    /// Who comes.
    pub(super) fn who() -> Option<Visitor> {
        let name = std::env::var_os(ENV)?;
        let named = Visitor::ALL.into_iter().find(|v| name == v.name());
        Some(named.unwrap_or(Visitor::FatherFrost))
    }

    pub(super) fn started(win: &Win) {
        if forced() {
            with(|s| s.started = Some((Instant::now(), win.frames)));
            eprintln!("wanderer e2e: started");
        }
    }

    pub(super) fn ended(win: &Win) {
        if !forced() {
            return;
        }
        with(|s| {
            if let (Some((at, frames)), None) = (s.started, s.ended_frames) {
                s.ended_frames = Some(win.frames);
                eprintln!(
                    "wanderer e2e: ended frames={} ms={} wanderer_frames={}",
                    win.frames - frames,
                    at.elapsed().as_millis(),
                    win.wan.frames
                );
            }
        });
    }

    /// Called when the window finishes: reports the frames rendered after the end.
    pub(crate) fn finish(win: &Win) {
        if !forced() {
            return;
        }
        if let Some(f) = with(|s| s.ended_frames) {
            eprintln!("wanderer e2e: frames_after_end={}", win.frames - f);
        }
    }
}

#[cfg(not(feature = "e2e-hooks"))]
mod wan_e2e {
    use super::Win;
    pub(super) fn forced() -> bool {
        false
    }
    pub(super) fn started(_: &Win) {}
    pub(super) fn ended(_: &Win) {}
    pub(crate) fn finish(_: &Win) {}
}

pub(super) use wan_e2e::finish as e2e_finish;

/// Builds a driver for a new window.
pub(crate) fn driver(cast: Visitors, now: f64, epoch: Instant) -> WandererDriver {
    WandererDriver::new(cast, seed(), now, epoch)
}
