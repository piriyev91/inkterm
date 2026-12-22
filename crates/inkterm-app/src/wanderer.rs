//! Father Frost in the dark corner, application side (`docs/specs/wanderer.md` FR-WAN-4, 5, 8):
//! one [`WandererDriver`] per window beside the [`crate::fall::FallDriver`], owning the pure
//! [`Scheduler`], the appearance in progress (its simulated [`Santa`]) and its rasteriser.
//! Reduce Motion comes in through the same [`crate::fall::MotionPolicy`] seam as the letter
//! fall; the season (December to February) through [`season_now`], read when a start is due.
//!
//! Pure of AppKit, winit and wgpu: the window passes in the clock (seconds on its own origin),
//! the conditions and the geometry, and takes out the bitmap to upload. The window glue is in
//! `win/wanderer.rs`.

use inkterm_render::wanderer::raster::{self, Outline, Raster};
use std::cell::Cell;
use std::time::{Duration, Instant};

use inkterm_render::wanderer::sched::{APP_GAP, Action, Conditions, Scheduler};
use inkterm_render::wanderer::{self, Anchor, FPS, Santa};

use crate::layout::tab::TabId;

/// Length of the fast fade-out (s): pane switch, resize, switch-off (FR-WAN-5).
pub(crate) const FADE: f64 = 0.15;

/// Time constant (s) of the floor following the snow as it grows or melts under him.
pub(crate) const FLOOR_EASE: f64 = 0.2;
/// How far the eased shift of his ground may leave the one drawn before that moves, px.
const SHIFT_HOLD: f64 = 0.75;

thread_local! {
    /// When the last appearance of the application started, in any window (the UI thread owns
    /// every window): starts are at least [`APP_GAP`] apart app-wide (FR-WAN-4, D195). A start
    /// that is cut short still counts.
    static LAST_START: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The wall clock now in local time, `None` when it cannot be read.
fn local_now() -> Option<libc::tm> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let secs = libc::time_t::try_from(now.as_secs()).ok()?;
    // SAFETY: `localtime_r` reads `secs` and fills the zeroed `tm` it is given (both valid for
    // the call); it returns null on failure and touches no other memory.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&raw const secs, &raw mut tm).is_null() {
            return None;
        }
        tm
    };
    Some(tm)
}

/// The local month (1..=12).
fn local_month() -> Option<u32> {
    u32::try_from(local_now()?.tm_mon + 1).ok()
}

/// The local hour (0..=23).
pub(crate) fn local_hour() -> Option<u32> {
    u32::try_from(local_now()?.tm_hour).ok()
}

/// Father Frost's season now (local date): December, January or February. The one place that
/// reads the clock for it; an unreadable clock is out of season.
pub(crate) fn season_now() -> bool {
    local_month().is_some_and(wanderer::in_season)
}

/// An appearance started at `at`.
fn mark_started(at: Instant) {
    LAST_START.with(|c| c.set(Some(at)));
}

/// Forgets the last start (tests build several fake-clock drivers on one thread).
#[cfg(test)]
pub(crate) fn reset_app_clock() {
    LAST_START.with(|c| c.set(None));
}

/// The earliest start the app-wide minimum allows, as seconds on the clock whose origin is
/// `epoch` (`None`: no appearance has started yet).
fn app_until(epoch: Instant) -> Option<f64> {
    LAST_START.with(Cell::get).map(|s| {
        let rel = if s >= epoch {
            s.duration_since(epoch).as_secs_f64()
        } else {
            -epoch.duration_since(s).as_secs_f64()
        };
        rel + APP_GAP
    })
}

/// What the appearance depends on. A change of the first group ends it at once, a change of
/// the second fades it out over [`FADE`] (FR-WAN-5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ctx {
    /// Active tab (a tab switch ends it).
    pub tab: TabId,
    /// The pane he is in (closing it ends him).
    pub pane: u32,
    /// Device scale (a scale change ends him).
    pub scale: f32,
    /// Cell size in px (a font zoom ends him).
    pub cell: (u32, u32),
    /// The focused pane of the tab (a focus change fades him out).
    pub focused: u32,
    /// The pane's sheet in px (x0, y0, x1, y1): a resize or split change fades him out.
    pub sheet: [f32; 4],
    /// The window size in px.
    pub window: (u32, u32),
}

impl Ctx {
    fn same_scene(&self, o: &Self) -> bool {
        self.tab == o.tab
            && self.pane == o.pane
            && self.scale.to_bits() == o.scale.to_bits()
            && self.cell == o.cell
    }
}

/// What a frame step hands back.
#[derive(Debug, PartialEq)]
pub(crate) enum Out<'a> {
    /// Nothing changed since the last frame.
    Idle,
    /// Draw this bitmap (premultiplied RGBA8, `size` px) at the box `origin` of `pane`.
    Draw {
        /// Pane id (window layout id).
        pane: u32,
        /// Box origin in window px.
        origin: [i32; 2],
        /// Bitmap size in px.
        size: [u32; 2],
        /// Pixels.
        rgba: &'a [u8],
        /// The part of the bitmap that changed since the previous draw (the upload).
        dirty: Option<raster::Rect>,
    },
    /// The appearance ended: release the texture and draw one frame without him.
    End,
}

struct Live {
    start: f64,
    ctx: Ctx,
    /// The motion and the simulated state of the latest frame (rebuilt when the anchor moves).
    santa: Option<Santa>,
    raster: Raster,
    last: Option<u32>,
    fade_from: Option<f64>,
    /// The shift of his ground onto the weather's snow (pt, negative: up) and when it was last
    /// eased.
    floor: Option<(f64, f64)>,
    /// That shift as it was last drawn, px: it moves only when the eased shift has left it by
    /// more than [`SHIFT_HOLD`], so a shift resting between two pixels never flickers.
    shift: Option<i32>,
}

/// Father Frost as the weather meets him: a physical body in the window.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Body {
    /// The horizontal span (window pt) nothing else may drive into: the place he will land on
    /// while he is in the air (joined with his body), his body afterwards.
    pub way: [f64; 2],
    /// His silhouette in the frame drawn last (window px, `None` before the first frame and
    /// while nobody asks for it): flakes and drops meet it, the snow gives way to it.
    pub outline: Option<Outline>,
    /// The line his soles stand on in that frame (window px): his sheet's bottom edge, raised
    /// onto the snow. Nothing of him presses the snow below it.
    pub floor: f64,
    /// He is falling or lying on his back (not yet on his feet): where he meets the snow like
    /// this, a puff of it is thrown up.
    pub lying: bool,
}

/// The switches that gate the feature.
#[allow(
    clippy::struct_excessive_bools,
    reason = "four independent switches: config, Reduce Motion, plain mode, daylight theme"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Switches {
    /// `effects.wanderer`.
    pub cfg: bool,
    /// Reduce Motion (the policy seam).
    pub reduced: bool,
    /// Plain mode.
    pub plain: bool,
    /// Daylight theme.
    pub daylight: bool,
}

/// Per-window state of the wanderer.
pub(crate) struct WandererDriver {
    sw: Switches,
    sched: Scheduler,
    live: Option<Live>,
    /// The window's clock origin: `epoch + t` is the absolute time of a driver time `t`.
    epoch: Instant,
    /// Frames handed out (the real-path test reads it).
    pub(crate) frames: u64,
    /// The weather is at work in the window ([`Self::set_weather`]): his silhouette is read
    /// from every frame drawn.
    weather: bool,
    /// What the weather meets of him while he is there ([`Self::body`]).
    body: Option<Body>,
}

impl WandererDriver {
    pub(crate) fn new(cfg: bool, seed: u64, now: f64, epoch: Instant) -> Self {
        let mut d = Self {
            sw: Switches {
                cfg,
                reduced: false,
                plain: false,
                daylight: false,
            },
            sched: Scheduler::new(seed),
            live: None,
            epoch,
            frames: 0,
            weather: false,
            body: None,
        };
        d.sync(now);
        d
    }

    /// The switches that gate the feature (config, Reduce Motion, plain, daylight).
    pub(crate) fn wanted(&self) -> bool {
        let s = self.sw;
        s.cfg && !s.reduced && !s.plain && !s.daylight
    }

    /// Takes the switches; arms the scheduler when the feature becomes wanted (a new gap) and
    /// disarms it, fading a running appearance out, when it stops being wanted.
    pub(crate) fn set_switches(&mut self, now: f64, sw: Switches) {
        self.sw = sw;
        self.sync(now);
    }

    fn sync(&mut self, now: f64) {
        if self.wanted() {
            self.sched.arm(now);
        } else {
            self.sched.disarm();
            self.fade(now);
        }
    }

    pub(crate) fn note_input(&mut self, now: f64) {
        self.sched.note_input(now);
    }

    pub(crate) fn note_output(&mut self, now: f64) {
        self.sched.note_output(now);
    }

    /// An appearance runs (frames wanted).
    pub(crate) fn running(&self) -> bool {
        self.live.is_some()
    }

    /// The one instant the window must come back at: the scheduler's one-shot while idle, the
    /// next 24 fps frame during an appearance.
    pub(crate) fn deadline(&self) -> Option<f64> {
        match &self.live {
            Some(l) => {
                let next = l.last.map_or(0.0, |n| f64::from(n + 1) / FPS);
                Some(l.start + next)
            }
            None => self.sched.deadline(),
        }
    }

    /// Runs the scheduler when its deadline has passed. `cond` is evaluated only then (it holds
    /// the lamp check). On a start the appearance is created for `ctx` at `scale`.
    pub(crate) fn tick(
        &mut self,
        now: f64,
        ctx: Option<Ctx>,
        cond: impl FnOnce() -> Conditions,
    ) -> Action {
        if !self.due(now) {
            return Action::Idle;
        }
        let mut cond = cond();
        cond.app_until = app_until(self.epoch);
        let action = self.sched.poll(now, &cond);
        if action == Action::Start {
            mark_started(self.epoch + Duration::from_secs_f64(now));
            let live = ctx.and_then(|ctx| {
                Some(Live {
                    start: now,
                    ctx,
                    santa: None,
                    floor: None,
                    shift: None,
                    raster: Raster::new(f64::from(ctx.scale))?,
                    last: None,
                    fade_from: None,
                })
            });
            match live {
                Some(l) => {
                    // Whatever drives through the window keeps off his landing place from now.
                    let (px, s) = (l.ctx.scale.max(f32::EPSILON), l.ctx.sheet);
                    let at = Anchor {
                        right: f64::from(s[2] / px),
                        bottom: f64::from(s[3] / px),
                        top: f64::from(s[1] / px),
                    };
                    self.body = Some(Body {
                        way: wanderer::landing_span(&at),
                        outline: None,
                        floor: f64::from(s[3]),
                        lying: true,
                    });
                    self.live = Some(l);
                }
                None => self.sched.finished(now),
            }
        }
        action
    }

    /// The scheduler's one-shot has passed and no appearance runs.
    pub(crate) fn due(&self, now: f64) -> bool {
        self.live.is_none() && self.sched.is_due(now)
    }

    /// The window is drawn again (un-occlusion): a start that came due while it was hidden is not
    /// fired at once, a new gap is drawn from `now`.
    pub(crate) fn resume(&mut self, now: f64) {
        if self.live.is_none() {
            self.sched.resume(now);
        }
    }

    /// Starts the fast fade-out of a running appearance (no effect otherwise).
    pub(crate) fn fade(&mut self, now: f64) {
        if let Some(l) = &mut self.live
            && l.fade_from.is_none()
        {
            l.fade_from = Some(now);
        }
    }

    /// Ends a running appearance at once (the caller releases the texture); the next gap starts.
    pub(crate) fn end_now(&mut self, now: f64) -> bool {
        self.body = None;
        if self.live.take().is_some() {
            self.sched.finished(now);
            true
        } else {
            false
        }
    }

    /// Tells him whether the weather is at work in the window (something falls, snow lies or
    /// the plow drives). Only then is his silhouette read from the frames; otherwise nothing is
    /// computed or kept for it.
    pub(crate) fn set_weather(&mut self, on: bool) {
        self.weather = on;
        if !on && let Some(b) = &mut self.body {
            b.outline = None;
        }
    }

    /// What the weather meets of him: `None` while no appearance runs.
    pub(crate) fn body(&self) -> Option<&Body> {
        self.body.as_ref()
    }

    /// One frame step. `ctx` is the scene now (`None`: the pane is gone); `anchor` holds the
    /// sheet edges in points; `ground` gives the shift of his ground (pt, negative: up) onto the
    /// snow under a window pt span, for how much he lies there ([`wanderer::snow_floor`]).
    /// Applies the FR-WAN-5 rules, then renders the latest due frame (24 fps, skipped under
    /// load, never interpolated).
    ///
    /// The snow moves the whole figure as one: the bitmap is the same as without snow and only
    /// its origin is shifted (eased over [`FLOOR_EASE`]), so the cached simulation is never
    /// rebuilt for it and the box keeps everything that is drawn.
    pub(crate) fn frame(
        &mut self,
        now: f64,
        ctx: Option<&Ctx>,
        anchor: Anchor,
        ground: impl Fn([f64; 2], f64) -> f64,
    ) -> Out<'_> {
        enum Verdict {
            End,
            Idle,
            Render(u32, f32),
        }
        let verdict = {
            let Some(live) = &mut self.live else {
                return Out::Idle;
            };
            let mut opacity = 1.0f32;
            let mut n = None;
            if let Some(ctx) = ctx.filter(|c| live.ctx.same_scene(c)) {
                if live.fade_from.is_none() && *ctx != live.ctx {
                    live.fade_from = Some(now);
                }
                let faded = live.fade_from.map(|t0| (now - t0) / FADE);
                if faded.is_none_or(|f| f < 1.0) {
                    opacity = faded.map_or(1.0, |f| (1.0 - f) as f32);
                    n = wanderer::frame_at(now - live.start);
                }
            }
            match n {
                None => Verdict::End,
                Some(n) if live.last == Some(n) && live.fade_from.is_none() => Verdict::Idle,
                Some(n) => {
                    live.last = Some(n);
                    Verdict::Render(n, opacity)
                }
            }
        };
        let (n, opacity) = match verdict {
            Verdict::Idle => return Out::Idle,
            Verdict::End => {
                self.end_now(now);
                return Out::End;
            }
            Verdict::Render(n, o) => (n, o),
        };
        let Some(live) = &mut self.live else {
            return Out::Idle;
        };
        let santa = match &mut live.santa {
            Some(s) if s.anchor() == anchor => s,
            slot => slot.insert(Santa::new(anchor)),
        };
        let Some(fig) = santa.frame(n) else {
            return Out::Idle;
        };
        let scale = f64::from(live.ctx.scale);
        let target = ground(fig.ground_span(&anchor), fig.lying);
        let target = if target.is_finite() { target } else { 0.0 };
        let dy = match live.floor {
            None => target,
            Some((cur, at)) => {
                cur + (target - cur) * (1.0 - (-(now - at).max(0.0) / FLOOR_EASE).exp())
            }
        };
        live.floor = Some((dy, now));
        let mut origin = raster::box_origin_px(fig.box_pt, scale);
        let size = live.raster.size();
        self.frames += 1;
        // His silhouette for the weather: his body only, and only where his sheet shows him.
        let span = self.weather.then(|| {
            let way = fig.body_span().unwrap_or([0.0; 2]);
            [
                (way[0] * scale).floor() as i32,
                ((way[1].min(anchor.right)) * scale).ceil() as i32,
            ]
        });
        let (rgba, dirty, mut outline) = live.raster.render_outlined(&fig, origin, opacity, span);
        let shift = match live.shift {
            Some(px) if (dy * scale - f64::from(px)).abs() <= SHIFT_HOLD => px,
            _ => (dy * scale).round() as i32,
        };
        live.shift = Some(shift);
        origin[1] += shift;
        if let Some(o) = &mut outline {
            o.shift(shift);
        }
        self.body = Some(Body {
            way: fig.way_span(&anchor),
            outline,
            floor: anchor.bottom * scale + f64::from(shift),
            lying: fig.lying > 0.5,
        });
        Out::Draw {
            pane: live.ctx.pane,
            origin,
            size,
            rgba,
            dirty,
        }
    }

    /// Moves the pending start to `at` (the real-path hook and the tests).
    #[cfg(any(test, feature = "e2e-hooks"))]
    pub(crate) fn force_due(&mut self, at: f64) {
        self.sched.due_at(at);
    }

    /// Heap bytes held by a running appearance (0 when idle: released, FR-WAN-8).
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> usize {
        self.live.as_ref().map_or(0, |l| l.raster.bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_render::wanderer::sched::{GAP_MAX, GAP_MIN, Skip};
    use inkterm_render::wanderer::{DURATION, FRAMES};

    /// The sheet of [`ctx`] in points (scale 2).
    const ANCHOR: Anchor = Anchor {
        right: 750.0,
        bottom: 400.0,
        top: 12.0,
    };

    fn ctx() -> Ctx {
        Ctx {
            tab: TabId(1),
            pane: 3,
            scale: 2.0,
            cell: (18, 38),
            focused: 3,
            sheet: [24.0, 24.0, 1500.0, 800.0],
            window: (1600, 900),
        }
    }

    fn ok() -> Conditions {
        Conditions {
            enabled: true,
            season: true,
            plain: false,
            daylight: false,
            reduce_motion: false,
            visible: true,
            hotkey_window: false,
            unlit: true,
            app_until: None,
            plow_until: None,
        }
    }

    /// A driver whose appearance started at t = 100.
    fn running() -> WandererDriver {
        reset_app_clock();
        let mut d = WandererDriver::new(true, 7, 0.0, Instant::now());
        let due = d.deadline().unwrap();
        assert!((GAP_MIN..=GAP_MAX).contains(&due));
        assert_eq!(d.tick(due, Some(ctx()), ok), Action::Start);
        assert!(d.running());
        d
    }

    fn step(d: &mut WandererDriver, t: f64, c: &Ctx) -> &'static str {
        match d.frame(t, Some(c), ANCHOR, |_, _| 0.0) {
            Out::Idle => "idle",
            Out::Draw { .. } => "draw",
            Out::End => "end",
        }
    }

    #[test]
    fn wan_lifecycle_typing_and_output_do_not_stop_it() {
        let mut d = running();
        let t0 = d.live.as_ref().unwrap().start;
        for k in 0..48 {
            let t = t0 + f64::from(k) / FPS;
            d.note_input(t);
            d.note_output(t);
            assert_eq!(step(&mut d, t, &ctx()), "draw", "frame {k}");
        }
        assert!(d.running());
    }

    #[test]
    fn wan_lifecycle_fade_rows() {
        // Pane focus change, resize, window resize, split change: fade over 150 ms, then end.
        let changes: [fn(&mut Ctx); 4] = [
            |c| c.focused = 9,
            |c| c.sheet[2] = 1000.0,
            |c| c.window = (1700, 900),
            |c| c.sheet[0] = 700.0,
        ];
        for change in changes {
            let mut d = running();
            let t0 = d.live.as_ref().unwrap().start + 3.0;
            assert_eq!(step(&mut d, t0, &ctx()), "draw");
            let mut c = ctx();
            change(&mut c);
            assert_eq!(step(&mut d, t0 + 0.04, &c), "draw", "fading frame");
            assert!(d.running());
            assert_eq!(step(&mut d, t0 + 0.04 + FADE - 0.001, &c), "draw");
            assert_eq!(step(&mut d, t0 + 0.04 + FADE + 0.001, &c), "end");
            assert!(!d.running());
            assert!(d.deadline().is_some(), "next gap armed");
        }
    }

    #[test]
    fn wan_lifecycle_fade_opacity_falls() {
        let mut d = running();
        let t0 = d.live.as_ref().unwrap().start + 3.0;
        let _ = step(&mut d, t0, &ctx());
        let mut c = ctx();
        c.focused = 9;
        let sum = |o: Out<'_>| match o {
            Out::Draw { rgba, .. } => rgba.iter().map(|&b| u64::from(b)).sum::<u64>(),
            _ => 0,
        };
        let full = sum(d.frame(t0 + 0.05, Some(&ctx()), ANCHOR, |_, _| 0.0));
        let _ = d.frame(t0 + 0.06, Some(&c), ANCHOR, |_, _| 0.0); // the fade starts here
        let half = sum(d.frame(t0 + 0.06 + FADE / 2.0, Some(&c), ANCHOR, |_, _| 0.0));
        assert!(
            full > 0 && half > 0 && half < full * 3 / 4,
            "{half} vs {full}"
        );
    }

    #[test]
    fn wan_lifecycle_end_at_once_rows() {
        // Tab switch, pane close, font zoom, scale change: end at once.
        let changes: [fn(&mut Ctx); 3] = [
            |c| c.tab = TabId(2),
            |c| c.cell = (20, 42),
            |c| c.scale = 1.0,
        ];
        for change in changes {
            let mut d = running();
            let t0 = d.live.as_ref().unwrap().start + 3.0;
            assert_eq!(step(&mut d, t0, &ctx()), "draw");
            let mut c = ctx();
            change(&mut c);
            assert_eq!(step(&mut d, t0 + 0.01, &c), "end");
            assert!(!d.running());
        }
        // Pane closed: no context at all.
        let mut d = running();
        assert!(matches!(d.frame(101.0, None, ANCHOR, |_, _| 0.0), Out::End));
        assert!(!d.running());
        // Window loses key status, is occluded or hidden: the glue calls `end_now`.
        let mut d = running();
        assert!(d.end_now(120.0));
        assert!(!d.end_now(120.0));
        assert_eq!(d.bytes(), 0);
    }

    #[test]
    fn wan_lifecycle_switched_off_fades_and_does_not_rearm() {
        let mut d = running();
        let t0 = d.live.as_ref().unwrap().start + 3.0;
        assert_eq!(step(&mut d, t0, &ctx()), "draw");
        // Reduce Motion, plain mode, daylight, `effects.wanderer = false`: fade, then end.
        let on = Switches {
            cfg: true,
            reduced: false,
            plain: false,
            daylight: false,
        };
        d.set_switches(
            t0 + 0.01,
            Switches {
                reduced: true,
                ..on
            },
        );
        assert_eq!(step(&mut d, t0 + 0.05, &ctx()), "draw");
        assert_eq!(step(&mut d, t0 + 0.2, &ctx()), "end");
        assert_eq!(d.deadline(), None, "no new gap while off");
        // The switch coming back re-arms with a new gap.
        d.set_switches(t0 + 10.0, on);
        let due = d.deadline().unwrap();
        assert!((GAP_MIN..=GAP_MAX).contains(&(due - (t0 + 10.0))));
    }

    #[test]
    fn wan_lifecycle_hard_condition_skips_without_frames() {
        let mut d = WandererDriver::new(true, 1, 0.0, Instant::now());
        let due = d.deadline().unwrap();
        let mut c = ok();
        c.visible = false;
        assert_eq!(
            d.tick(due, Some(ctx()), || c),
            Action::Skipped(Skip::NotVisible)
        );
        assert!(!d.running());
        assert!(d.deadline().unwrap() > due + GAP_MIN - 1e-9);
        assert_eq!(d.frames, 0);
    }

    #[test]
    fn wan_two_windows_starts_are_60s_apart() {
        reset_app_clock();
        let epoch = Instant::now();
        let mut a = WandererDriver::new(true, 3, 0.0, epoch);
        let mut b = WandererDriver::new(true, 4, 0.0, epoch);
        let due = a.deadline().unwrap();
        assert_eq!(a.tick(due, Some(ctx()), ok), Action::Start);
        // The key window switches to B: A's appearance ends at once.
        assert!(a.end_now(due + 3.0));
        // B's start comes due 7 s after A's start: deferred (not skipped) to the minute's end.
        b.force_due(due + 7.0);
        assert_eq!(b.tick(due + 7.0, Some(ctx()), ok), Action::Deferred);
        assert!(!b.running());
        assert!((b.deadline().unwrap() - (due + APP_GAP)).abs() < 1e-6);
        // At the minute's end it starts: a start cut short still counted, the end did not.
        assert_eq!(b.tick(due + APP_GAP + 1e-6, Some(ctx()), ok), Action::Start);
        assert!(b.running());
    }

    #[test]
    fn wan_app_gap() {
        reset_app_clock();
        // Fake clock, two windows with forced early dues over 20 minutes: no two starts are
        // closer than 60 s, and a start due early only for that reason is deferred to the
        // minute's end, never skipped.
        let epoch = Instant::now();
        let mut w = [
            WandererDriver::new(true, 21, 0.0, epoch),
            WandererDriver::new(true, 22, 0.0, epoch),
        ];
        let mut starts: Vec<f64> = Vec::new();
        let (mut deferred, mut skipped) = (0, 0);
        let mut t = 0.0;
        while t < 1200.0 {
            for (k, d) in w.iter_mut().enumerate() {
                // Window k is the key window in alternating 5 s slots.
                let mine = ((t / 5.0) as usize) % 2 == k;
                if d.running() {
                    // Frames run for the appearance (or until the key window changes).
                    let s = d.live.as_ref().unwrap().start;
                    if t >= s + DURATION || !mine {
                        assert!(d.end_now(t));
                    }
                    continue;
                }
                // Both windows come due early on every tick: only the minimum holds them back.
                d.force_due(t);
                let c = Conditions {
                    visible: mine,
                    ..ok()
                };
                match d.tick(t, Some(ctx()), || c) {
                    Action::Start => starts.push(t),
                    Action::Deferred => {
                        deferred += 1;
                        let at = d.deadline().unwrap();
                        let last = *starts.last().unwrap();
                        assert!((at - (last + APP_GAP)).abs() < 1e-6, "{at} vs {last}");
                    }
                    Action::Skipped(why) => {
                        // Never from the minimum or the deferral limit: only the key-window
                        // slot (the not-visible hard condition).
                        assert_eq!(why, Skip::NotVisible, "skipped at {t}");
                        assert_ne!(why, Skip::Busy);
                        skipped += 1;
                    }
                    Action::Idle => {}
                }
            }
            t += 0.5;
        }
        assert!(starts.len() >= 10, "{} starts", starts.len());
        for p in starts.windows(2) {
            assert!(
                p[1] - p[0] >= APP_GAP - 1e-9,
                "starts {} and {}",
                p[0],
                p[1]
            );
        }
        assert!(deferred > 0, "the minimum deferred some start");
        // Skips only come from the invisible window (hard condition), never from the minimum.
        assert!(skipped > 0);
    }

    #[test]
    fn wan_unocclusion_draws_a_new_gap() {
        let mut d = WandererDriver::new(true, 9, 0.0, Instant::now());
        let due = d.deadline().unwrap();
        // Before the deadline nothing changes.
        d.resume(due - 5.0);
        assert_eq!(d.deadline(), Some(due));
        // The deadline passed while the window was occluded: a new gap, no start at once.
        d.resume(due + 100.0);
        let next = d.deadline().unwrap();
        assert!((due + 100.0 + GAP_MIN..=due + 100.0 + GAP_MAX).contains(&next));
        assert_eq!(d.tick(due + 100.0, Some(ctx()), ok), Action::Idle);
        assert!(!d.running());
    }

    #[test]
    fn wan_idle_after_end() {
        let mut d = running();
        let t0 = d.live.as_ref().unwrap().start;
        assert!(d.bytes() > 0);
        let mut drawn = 0;
        let mut t = t0;
        // Frames at 24 fps for the whole appearance.
        while t < t0 + DURATION + 0.2 {
            if matches!(
                d.frame(t, Some(&ctx()), ANCHOR, |_, _| 0.0),
                Out::Draw { .. }
            ) {
                drawn += 1;
            }
            t += 1.0 / FPS;
        }
        assert_eq!(drawn, FRAMES, "n = 0 .. FRAMES");
        assert!(!d.running());
        assert_eq!(d.bytes(), 0, "bitmap released");
        // 5 s after the end: no frame, and the only deadline is the scheduler's one-shot.
        let frames = d.frames;
        let end = t;
        let due = d.deadline().unwrap();
        assert!(due >= end - 0.2 + GAP_MIN - 1e-6);
        let mut k = 0.0;
        while k < 5.0 {
            assert_eq!(
                d.frame(end + k, Some(&ctx()), ANCHOR, |_, _| 0.0),
                Out::Idle
            );
            k += 1.0 / FPS;
        }
        assert_eq!(d.frames, frames);
    }

    #[test]
    fn wan_season_reads_the_local_month() {
        let m = local_month().expect("the local month");
        assert!((1..=12).contains(&m));
        assert_eq!(season_now(), wanderer::in_season(m));
    }

    #[test]
    fn wan_off_season_skips_without_frames() {
        let mut d = WandererDriver::new(true, 2, 0.0, Instant::now());
        let due = d.deadline().unwrap();
        let mut c = ok();
        c.season = false;
        assert_eq!(
            d.tick(due, Some(ctx()), || c),
            Action::Skipped(Skip::OffSeason)
        );
        assert!(!d.running());
        assert!(d.deadline().unwrap() > due + GAP_MIN - 1e-9, "a new gap");
        assert_eq!(d.frames, 0);
    }

    #[test]
    fn wan_frame_follows_the_anchor() {
        // A new anchor (the sheet moved) rebuilds the appearance at the same frame: the box
        // moves with the sheet's right edge.
        let mut d = running();
        // Standing still (dusting off): the hip and the box do not move between frames.
        let t0 = d.live.as_ref().unwrap().start + 8.0;
        let origin = |o: Out<'_>| match o {
            Out::Draw { origin, .. } => origin,
            o => panic!("{o:?}"),
        };
        let a = origin(d.frame(t0, Some(&ctx()), ANCHOR, |_, _| 0.0));
        let moved = Anchor {
            right: ANCHOR.right - 50.0,
            ..ANCHOR
        };
        let b = origin(d.frame(t0 + 0.05, Some(&ctx()), moved, |_, _| 0.0));
        assert_eq!((a[0] - b[0], a[1] - b[1]), (100, 0), "{a:?} -> {b:?}");
    }

    #[test]
    fn wan_floor_stands_on_the_snow_and_eases() {
        let origin = |o: Out<'_>| match o {
            Out::Draw { origin, .. } => origin,
            o => panic!("{o:?}"),
        };
        // Standing still (dusting off), scale 2: the same frame without and with snow.
        let mut bare = running();
        let mut snowy = running();
        let t0 = bare.live.as_ref().unwrap().start + 8.0;
        let draw = |o: Out<'_>| match o {
            Out::Draw { origin, rgba, .. } => (origin, rgba.to_vec()),
            o => panic!("{o:?}"),
        };
        let (a, pa) = draw(bare.frame(t0, Some(&ctx()), ANCHOR, |_, _| 0.0));
        // The first frame stands on the snow at once (also the landing target), 12 pt up.
        let (b, pb) = draw(snowy.frame(t0, Some(&ctx()), ANCHOR, |_, _| -12.0));
        assert_eq!((b[0] - a[0], b[1] - a[1]), (0, -24), "{a:?} -> {b:?}");
        // The bitmap is the same: the shift is the origin only.
        assert!(pa == pb, "same pixels");
        // The snow melts to 4 pt: his ground follows in small steps, never a jump.
        let mut last = b[1];
        let mut t = t0;
        for _ in 0..30 {
            t += 1.0 / 24.0;
            let o = origin(snowy.frame(t, Some(&ctx()), ANCHOR, |_, _| -4.0));
            assert!(o[1] >= last && o[1] - last <= 4, "{last} -> {}", o[1]);
            last = o[1];
        }
        let base = origin(bare.frame(t, Some(&ctx()), ANCHOR, |_, _| 0.0));
        assert!(
            (base[1] - last - 8).abs() <= 1,
            "settled on 4 pt: {last} vs {}",
            base[1]
        );
        // The span asked for is under him (around the hip, the standing figure), and he
        // stands: nothing of him lies.
        let seen = std::cell::Cell::new(([0.0; 2], 9.0));
        let _ = snowy.frame(t + 1.0 / 24.0, Some(&ctx()), ANCHOR, |sp, lying| {
            seen.set((sp, lying));
            0.0
        });
        let (sp, lying) = seen.get();
        assert!(
            sp[0] > ANCHOR.right - 200.0 && sp[1] < ANCHOR.right - 100.0,
            "{sp:?}"
        );
        assert!(lying <= 0.0);
        // Lying after the landing, the ground is asked for a lying body.
        let mut d = running();
        let t0 = d.live.as_ref().unwrap().start;
        let _ = d.frame(t0 + 2.2, Some(&ctx()), ANCHOR, |_, lying| {
            seen.set(([0.0; 2], lying));
            0.0
        });
        assert!(seen.get().1 >= 1.0);
    }

    #[test]
    fn wan_is_a_body_the_weather_meets() {
        use inkterm_render::wanderer::{FALL, GROUND};
        // Before the appearance and after it there is no body.
        reset_app_clock();
        let mut d = WandererDriver::new(true, 7, 0.0, Instant::now());
        assert!(d.body().is_none());
        let due = d.deadline().unwrap();
        assert_eq!(d.tick(due, Some(ctx()), ok), Action::Start);
        // From the start on, before any frame is drawn, his landing place is taken.
        let landing = [ANCHOR.right - 250.0, ANCHOR.right - 115.0];
        let b = d.body().expect("body");
        assert!((b.way[0] - landing[0]).abs() < 1e-3 && (b.way[1] - landing[1]).abs() < 1e-3);
        assert!(b.outline.is_none());
        // In the air: still the landing place; no silhouette while the weather is not at work.
        let _ = d.frame(due + 0.5, Some(&ctx()), ANCHOR, |_, _| 0.0);
        let b = d.body().expect("body");
        assert!(b.way[0] <= landing[0] && b.way[1] >= landing[1] && b.outline.is_none());
        // The weather is at work: the silhouette of the frame drawn, in window px. Standing, it
        // is about 35 pt wide and 120 pt high and stands on the sheet's bottom edge.
        d.set_weather(true);
        let _ = d.frame(due + FALL + 6.0, Some(&ctx()), ANCHOR, |_, _| 0.0);
        let b = d.body().expect("body").clone();
        let o = b.outline.as_ref().expect("outline");
        assert!(
            b.way[1] - b.way[0] > 25.0 && b.way[1] - b.way[0] < 60.0,
            "{:?}",
            b.way
        );
        let cols: Vec<[i32; 2]> = o.cols.iter().flatten().copied().collect();
        assert!(
            cols.len() > 50 && cols.len() < 120,
            "{} columns",
            cols.len()
        );
        let (top, bottom) = cols
            .iter()
            .fold((i32::MAX, i32::MIN), |(t, b), c| (t.min(c[0]), b.max(c[1])));
        assert!(
            (bottom - 800).abs() <= 1,
            "soles on the bottom edge: {bottom}"
        );
        assert!((220..=250).contains(&(bottom - top)), "{}", bottom - top);
        assert!(f64::from(o.x0) >= b.way[0] * 2.0 - 1.0);
        // On 12 pt of snow the whole silhouette is 24 px higher.
        let _ = d.frame(due + FALL + 6.0 + 2.0, Some(&ctx()), ANCHOR, |_, _| -12.0);
        let up = d.body().expect("body").outline.clone().expect("outline");
        let low = up.cols.iter().flatten().map(|c| c[1]).max().expect("cols");
        assert!((low - 776).abs() <= 8, "easing towards 776: {low}");
        // Past the sheet's right edge nothing of him is met.
        let _ = d.frame(due + FALL + GROUND + 3.4, Some(&ctx()), ANCHOR, |_, _| 0.0);
        let o = d.body().expect("body").outline.clone().expect("outline");
        assert!(
            o.x0 + i32::try_from(o.cols.len()).expect("a few hundred px") <= 1500,
            "{} + {}",
            o.x0,
            o.cols.len()
        );
        // The weather stops: the silhouette is dropped. The appearance ends: so is the body.
        d.set_weather(false);
        assert!(d.body().expect("body").outline.is_none());
        assert!(d.end_now(due + 20.0));
        assert!(d.body().is_none());
    }

    #[test]
    fn wan_frames_are_skipped_under_load_never_interpolated() {
        let mut d = running();
        let t0 = d.live.as_ref().unwrap().start;
        assert_eq!(step(&mut d, t0, &ctx()), "draw");
        // 0.5 s stall: the next call draws the latest due frame (n = 12) once.
        assert_eq!(step(&mut d, t0 + 0.5, &ctx()), "draw");
        assert_eq!(d.live.as_ref().unwrap().last, Some(12));
        assert_eq!(step(&mut d, t0 + 0.51, &ctx()), "idle");
    }
}
