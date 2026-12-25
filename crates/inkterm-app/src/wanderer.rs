//! The visitors of the dark corner, application side (`docs/specs/wanderer.md` FR-WAN-4, 5, 8;
//! `docs/specs/visitors.md` FR-VIS-3, 4): one [`WandererDriver`] per window beside the
//! [`crate::fall::FallDriver`], owning the pure [`Scheduler`], the draw of who comes next and the
//! appearance in progress (for Father Frost his simulated [`Santa`] and its rasteriser).
//! Reduce Motion comes in through the same [`crate::fall::MotionPolicy`] seam as the letter
//! fall; Father Frost's season (December to February) through [`local_month`], read when a start
//! is due.
//!
//! Pure of AppKit, winit and wgpu: the window passes in the clock (seconds on its own origin),
//! the conditions and the geometry, and takes out the bitmap to upload or the shapes to draw. The window glue is in
//! `win/wanderer.rs`.

use std::cell::Cell;
use std::time::{Duration, Instant};

use inkterm_config::schema::{FatherFrost, Visitors};
use inkterm_render::fall::splitmix64;
use inkterm_render::stroke::VisitorDraw;
use inkterm_render::visitor::{Visitor, hunt};
use inkterm_render::wanderer::raster::{self, Outline, Raster};
use inkterm_render::wanderer::sched::{Action, Conditions, Scheduler};
use inkterm_render::wanderer::{self, Anchor, FPS, Santa};
use inkterm_render::window::PaneId;

use crate::layout::tab::TabId;

/// Length of the fast fade-out (s): pane switch, resize, switch-off (FR-WAN-5).
pub(crate) const FADE: f64 = 0.15;

/// Time constant (s) of the floor following the snow as it grows or melts under him.
pub(crate) const FLOOR_EASE: f64 = 0.2;
/// How far the eased shift of his ground may leave the one drawn before that moves, px.
const SHIFT_HOLD: f64 = 0.75;

thread_local! {
    /// When the last appearance of the application started, in any window (the UI thread owns
    /// every window): starts are at least the visitor interval apart app-wide (FR-WAN-4, D195,
    /// D399). A start that is cut short still counts.
    static LAST_START: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Who it was: never the same one twice in a row (FR-VIS-3).
    static LAST_VISITOR: Cell<Option<Visitor>> = const { Cell::new(None) };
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

/// The local month (1..=12), `None` when the clock cannot be read (then it is not winter).
pub(crate) fn local_month() -> Option<u32> {
    u32::try_from(local_now()?.tm_mon + 1).ok()
}

/// The local hour (0..=23).
pub(crate) fn local_hour() -> Option<u32> {
    u32::try_from(local_now()?.tm_hour).ok()
}

/// `v` is switched on (Father Frost: not `off`).
fn is_on(cast: Visitors, v: Visitor) -> bool {
    match v {
        Visitor::FatherFrost => cast.father_frost != FatherFrost::Off,
        Visitor::Astronaut => cast.astronaut,
        Visitor::Robot => cast.robot,
        Visitor::Ninja => cast.ninja,
        Visitor::Duck => cast.duck,
        Visitor::Snail => cast.snail,
        Visitor::Raccoon => cast.raccoon,
        Visitor::Imp => cast.imp,
        Visitor::Hunter => cast.hunter,
    }
}

/// Somebody is switched on, whatever the month.
pub(crate) fn anybody(cast: Visitors) -> bool {
    Visitor::ALL.into_iter().any(|v| is_on(cast, v))
}

/// `v` may come in the local month `month` (FR-VIS-3).
fn may_come(cast: Visitors, v: Visitor, month: Option<u32>) -> bool {
    is_on(cast, v)
        && (v != Visitor::FatherFrost
            || cast.father_frost == FatherFrost::On
            || month.is_some_and(wanderer::in_season))
}

/// An appearance started at `at`.
fn mark_started(at: Instant, who: Visitor) {
    LAST_START.with(|c| c.set(Some(at)));
    LAST_VISITOR.with(|c| c.set(Some(who)));
}

/// Forgets the last start (tests build several fake-clock drivers on one thread).
#[cfg(test)]
pub(crate) fn reset_app_clock() {
    LAST_START.with(|c| c.set(None));
    LAST_VISITOR.with(|c| c.set(None));
}

/// Father Frost alone, on all year (the tests of his appearance).
#[cfg(test)]
pub(crate) const FROST: Visitors = Visitors {
    father_frost: FatherFrost::On,
    ..Visitors::NOBODY
};

/// The earliest start the app-wide interval allows, as seconds on the clock whose origin is
/// `epoch` (`None`: no appearance has started yet).
fn app_until(epoch: Instant, interval: f64) -> Option<f64> {
    LAST_START.with(Cell::get).map(|s| {
        let rel = if s >= epoch {
            s.duration_since(epoch).as_secs_f64()
        } else {
            -epoch.duration_since(s).as_secs_f64()
        };
        rel + interval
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
    /// Draw these shapes on the GPU (every visitor but Father Frost).
    Drawn(VisitorDraw),
    /// The appearance ended: release the texture and draw one frame without him.
    End,
}

/// What a frame is made of.
enum Art {
    /// Father Frost: the motion and the simulated state of the latest frame (rebuilt when the
    /// anchor moves), rasterised on the CPU.
    Frost(Box<Option<Santa>>, Raster),
    /// Everybody else: shapes for the GPU, with the size of their atlas region (px).
    Shapes([u32; 2]),
}

struct Live {
    who: Visitor,
    start: f64,
    ctx: Ctx,
    art: Art,
    last: Option<u32>,
    fade_from: Option<f64>,
    /// The shift of his ground onto the weather's snow (pt, negative: up) and when it was last
    /// eased.
    floor: Option<(f64, f64)>,
    /// That shift as it was last drawn, px: it moves only when the eased shift has left it by
    /// more than [`SHIFT_HOLD`], so a shift resting between two pixels never flickers.
    shift: Option<i32>,
    /// What the hunter shoots at (window pt), and the same in his own coordinates in the frame
    /// drawn last.
    targets: Vec<[f64; 2]>,
    aimed: Vec<[f64; 2]>,
    /// He called it off: from the first time on (s since the start) he goes on at the second.
    jump: Option<[f64; 2]>,
}

impl Live {
    fn new(who: Visitor, start: f64, ctx: Ctx) -> Option<Self> {
        let scale = f64::from(ctx.scale);
        Some(Self {
            who,
            start,
            ctx,
            art: match who.region_px(scale) {
                Some(region) => Art::Shapes(region),
                None => Art::Frost(Box::new(None), Raster::new(scale)?),
            },
            last: None,
            fade_from: None,
            floor: None,
            shift: None,
            targets: Vec::new(),
            aimed: Vec::new(),
            jump: None,
        })
    }

    /// Where the appearance is at `now` (s since its start).
    fn elapsed(&self, now: f64) -> f64 {
        let t = now - self.start;
        match self.jump {
            Some([at, to]) if t >= at => t + to - at,
            _ => t,
        }
    }

    /// When the frame after the one drawn last is due.
    fn due(&self) -> f64 {
        let t = self.last.map_or(0.0, |n| f64::from(n + 1) / FPS);
        self.start
            + match self.jump {
                Some([at, to]) if t > at => (t - (to - at)).max(at),
                _ => t,
            }
    }

    /// Eases the ground towards `target` (pt, negative: up) and gives its shift in px.
    fn settle(&mut self, now: f64, target: f64, scale: f64) -> i32 {
        let target = if target.is_finite() { target } else { 0.0 };
        let dy = match self.floor {
            None => target,
            Some((cur, at)) => {
                cur + (target - cur) * (1.0 - (-(now - at).max(0.0) / FLOOR_EASE).exp())
            }
        };
        self.floor = Some((dy, now));
        let shift = match self.shift {
            Some(px) if (dy * scale - f64::from(px)).abs() <= SHIFT_HOLD => px,
            _ => (dy * scale).round() as i32,
        };
        self.shift = Some(shift);
        shift
    }
}

/// A visitor as the weather meets him: a physical body in the window.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Body {
    /// The horizontal span (window pt) nothing else may drive into: the place he will land on
    /// while he is in the air (joined with his body), his body afterwards. For everybody but
    /// Father Frost: their whole stage.
    pub way: [f64; 2],
    /// His silhouette in the frame drawn last (window px, `None` before the first frame and
    /// while nobody asks for it): flakes and drops meet it, the snow gives way to it.
    pub outline: Option<Outline>,
    /// The line his soles stand on in that frame (window px): his sheet's bottom edge, raised
    /// onto the snow. Nothing of him presses the snow below it.
    pub floor: f64,
    /// Father Frost is falling or lying on his back (not yet on his feet): where he meets the snow like
    /// this, a puff of it is thrown up.
    pub lying: bool,
}

/// The switches that gate the feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Switches {
    /// `[visitors]`.
    pub cast: Visitors,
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
    /// Who comes next; drawn when a start is due and kept while it is deferred.
    next: Option<Visitor>,
    /// State of the generator that draws them.
    dice: u64,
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
    pub(crate) fn new(cast: Visitors, seed: u64, now: f64, epoch: Instant) -> Self {
        let mut d = Self {
            sw: Switches {
                cast,
                reduced: false,
                plain: false,
                daylight: false,
            },
            sched: Scheduler::new(),
            live: None,
            next: None,
            dice: splitmix64(seed),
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
        anybody(s.cast) && !s.reduced && !s.plain && !s.daylight
    }

    /// Takes the switches; arms the scheduler when the feature becomes wanted (a new gap) and
    /// disarms it, fading a running appearance out, when it stops being wanted. Switching off the
    /// visitor who is there fades that one out (FR-VIS-4).
    pub(crate) fn set_switches(&mut self, now: f64, sw: Switches) {
        self.sw = sw;
        self.sync(now);
        if self.live.as_ref().is_some_and(|l| !is_on(sw.cast, l.who)) {
            self.fade(now);
        }
    }

    fn sync(&mut self, now: f64) {
        if self.wanted() {
            self.sched
                .set_interval(now, f64::from(self.sw.cast.interval_s));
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

    /// Who is there.
    pub(crate) fn who(&self) -> Option<Visitor> {
        self.live.as_ref().map(|l| l.who)
    }

    /// Somebody but Father Frost is switched on.
    pub(crate) fn others(&self) -> bool {
        let mut cast = self.sw.cast;
        cast.father_frost = FatherFrost::Off;
        anybody(cast)
    }

    /// Gives the hunter who has just started what he shoots at (window pt, one per shot), and
    /// sizes his atlas region to hold the hunter and the shots wherever the targets are (D403).
    pub(crate) fn aim(&mut self, targets: Vec<[f64; 2]>) {
        if let Some(l) = &mut self.live {
            l.targets = targets;
            if l.who == Visitor::Hunter && !l.targets.is_empty() {
                let scale = f64::from(l.ctx.scale.max(f32::EPSILON));
                let [_, y0, x1, y1] = l.ctx.sheet.map(|v| f64::from(v) / scale);
                let anchor = Anchor {
                    right: x1,
                    bottom: y1,
                    top: y0,
                };
                l.art = Art::Shapes(hunt::region_px(&l.targets, &anchor, scale));
            }
        }
    }

    /// The time of the frame drawn last and the targets in it (his coordinates), while the
    /// letters he shoots at may be away: not once he fades out.
    pub(crate) fn hunt(&self) -> Option<(f64, &[[f64; 2]])> {
        let l = self.live.as_ref()?;
        let n = l.last.filter(|_| l.fade_from.is_none())?;
        Some((f64::from(n) / FPS, &l.aimed))
    }

    /// The letters went home before their time: what the hunter has not fired yet he does not
    /// fire, he lowers the gun and leaves (FR-VIS-10).
    pub(crate) fn call_off(&mut self, now: f64) {
        if let Some(l) = &mut self.live
            && l.who == Visitor::Hunter
            && l.jump.is_none()
        {
            let t = l.elapsed(now);
            l.targets.truncate(hunt::fired(t));
            l.jump = hunt::call_off(t);
        }
    }

    /// The one instant the window must come back at: the scheduler's one-shot while idle, the
    /// next 24 fps frame during an appearance.
    pub(crate) fn deadline(&self) -> Option<f64> {
        match &self.live {
            Some(l) => Some(l.due()),
            None => self.sched.deadline(),
        }
    }

    /// Who comes at the start that is due, in the local month `month`: one at random among those
    /// who may and for whom there is room (`fits`), not the one that came last unless there is no
    /// other. The same one until [`Self::tick`] starts or skips the cycle.
    pub(crate) fn choose(
        &mut self,
        month: Option<u32>,
        fits: impl Fn(Visitor) -> bool,
    ) -> Option<Visitor> {
        let cast = self.sw.cast;
        let may = |v: Visitor| may_come(cast, v, month) && fits(v);
        if self.next.is_none_or(|v| !may(v)) {
            let last = LAST_VISITOR.with(Cell::get);
            let mut pool: Vec<Visitor> = Visitor::ALL.into_iter().filter(|v| may(*v)).collect();
            if pool.len() > 1 {
                pool.retain(|v| Some(*v) != last);
            }
            self.dice = splitmix64(self.dice);
            self.next = match pool.len() {
                0 => None,
                n => pool.get((self.dice % n as u64) as usize).copied(),
            };
        }
        self.next
    }

    /// The hook of the real-path test: this one comes next.
    #[cfg(any(test, feature = "e2e-hooks"))]
    pub(crate) fn force_next(&mut self, who: Visitor) {
        self.next = Some(who);
    }

    /// Runs the scheduler when its deadline has passed. `cond` is evaluated only then (it holds
    /// the lamp check). On a start the appearance of the one [`Self::choose`] drew is created for
    /// `ctx`.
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
        cond.app_until = app_until(self.epoch, f64::from(self.sw.cast.interval_s));
        let action = self.sched.poll(now, &cond);
        if matches!(action, Action::Skipped(_)) {
            self.next = None;
        }
        if action == Action::Start {
            let who = self.next.take().unwrap_or(Visitor::FatherFrost);
            mark_started(self.epoch + Duration::from_secs_f64(now), who);
            let live = ctx.and_then(|ctx| Live::new(who, now, ctx));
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
                        way: who.stage(&at),
                        outline: None,
                        floor: f64::from(s[3]),
                        lying: who == Visitor::FatherFrost,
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
                    n = live.who.frame_at(live.elapsed(now));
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
        if self
            .live
            .as_ref()
            .is_some_and(|l| matches!(l.art, Art::Shapes(_)))
        {
            return self.shapes(now, n, opacity, &anchor, ground);
        }
        let Some(live) = &mut self.live else {
            return Out::Idle;
        };
        let scale = f64::from(live.ctx.scale);
        let Art::Frost(santa, _) = &mut live.art else {
            return Out::Idle;
        };
        let santa = match &mut **santa {
            Some(s) if s.anchor() == anchor => s,
            slot => slot.insert(Santa::new(anchor)),
        };
        let Some(fig) = santa.frame(n) else {
            return Out::Idle;
        };
        let shift = live.settle(now, ground(fig.ground_span(&anchor), fig.lying), scale);
        let Art::Frost(_, raster) = &mut live.art else {
            return Out::Idle;
        };
        let mut origin = raster::box_origin_px(fig.box_pt, scale);
        let size = raster.size();
        self.frames += 1;
        // His silhouette for the weather: his body only, and only where his sheet shows him.
        let span = self.weather.then(|| {
            let way = fig.body_span().unwrap_or([0.0; 2]);
            [
                (way[0] * scale).floor() as i32,
                ((way[1].min(anchor.right)) * scale).ceil() as i32,
            ]
        });
        let (rgba, dirty, mut outline) = raster.render_outlined(&fig, origin, opacity, span);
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

    /// Frame `n` of a visitor drawn on the GPU: its shapes, moved with the ground as one.
    fn shapes(
        &mut self,
        now: f64,
        n: u32,
        opacity: f32,
        anchor: &Anchor,
        ground: impl Fn([f64; 2], f64) -> f64,
    ) -> Out<'_> {
        let Some(live) = &mut self.live else {
            return Out::Idle;
        };
        let (who, scale) = (live.who, f64::from(live.ctx.scale));
        let Art::Shapes(region) = live.art else {
            return Out::Idle;
        };
        let stage = who.stage(anchor);
        let shift = live.settle(now, ground(stage, 0.0), scale);
        // The letters stay where they are when the snow lifts him.
        let lift = f64::from(shift) / scale;
        live.aimed = live
            .targets
            .iter()
            .map(|p| hunt::to_figure(*p, anchor, lift))
            .collect();
        let Some(frame) = who.frame_at_targets(n, anchor, &live.aimed) else {
            return Out::Idle;
        };
        let (mut origin, size) = frame.box_px(scale, region);
        let draws = frame.draws(scale, origin);
        origin[1] += shift;
        self.frames += 1;
        self.body = Some(Body {
            way: stage,
            outline: self.weather.then(|| {
                let mut o = frame.outline(scale);
                o.shift(shift);
                o
            }),
            floor: anchor.bottom * scale + f64::from(shift),
            lying: false,
        });
        Out::Drawn(VisitorDraw {
            pane: PaneId(live.ctx.pane),
            region,
            origin,
            size,
            draws,
            fade: opacity * frame.fade,
            soft: frame.soft_px(scale),
        })
    }

    /// Moves the pending start to `at` (the real-path hook and the tests).
    #[cfg(any(test, feature = "e2e-hooks"))]
    pub(crate) fn force_due(&mut self, at: f64) {
        self.sched.due_at(at);
    }

    /// Bytes of the bitmap held by a running appearance (0 when idle: released, FR-WAN-8).
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> usize {
        self.live.as_ref().map_or(0, |l| match &l.art {
            Art::Frost(_, r) => r.bytes(),
            Art::Shapes(_) => 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_render::wanderer::sched::{INTERVAL_DEFAULT, Skip};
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
            somebody: true,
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
        let mut d = WandererDriver::new(FROST, 7, 0.0, Instant::now());
        let due = d.deadline().unwrap();
        assert!((due - INTERVAL_DEFAULT).abs() < 1e-9);
        assert_eq!(tick(&mut d, due, ok), Action::Start);
        assert!(d.running());
        d
    }

    /// The window's step in January.
    fn tick(d: &mut WandererDriver, t: f64, cond: impl FnOnce() -> Conditions) -> Action {
        let _ = d.choose(Some(1), |_| true);
        d.tick(t, Some(ctx()), cond)
    }

    fn step(d: &mut WandererDriver, t: f64, c: &Ctx) -> &'static str {
        match d.frame(t, Some(c), ANCHOR, |_, _| 0.0) {
            Out::Idle => "idle",
            Out::Draw { .. } | Out::Drawn(_) => "draw",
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
        // Reduce Motion, plain mode, daylight, everybody switched off: fade, then end.
        let on = Switches {
            cast: FROST,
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
        assert!((due - (t0 + 10.0) - INTERVAL_DEFAULT).abs() < 1e-9);
    }

    #[test]
    fn wan_lifecycle_hard_condition_skips_without_frames() {
        let mut d = WandererDriver::new(FROST, 1, 0.0, Instant::now());
        let due = d.deadline().unwrap();
        let mut c = ok();
        c.visible = false;
        assert_eq!(tick(&mut d, due, || c), Action::Skipped(Skip::NotVisible));
        assert!(!d.running());
        assert!((d.deadline().unwrap() - (due + INTERVAL_DEFAULT)).abs() < 1e-9);
        assert_eq!(d.frames, 0);
    }

    #[test]
    fn wan_two_windows_starts_are_the_interval_apart() {
        reset_app_clock();
        let epoch = Instant::now();
        let mut a = WandererDriver::new(FROST, 3, 0.0, epoch);
        let mut b = WandererDriver::new(FROST, 4, 0.0, epoch);
        let due = a.deadline().unwrap();
        assert_eq!(tick(&mut a, due, ok), Action::Start);
        // The key window switches to B: A's appearance ends at once.
        assert!(a.end_now(due + 3.0));
        // B's start comes due 7 s after A's start: deferred (not skipped) to the interval's end.
        b.force_due(due + 7.0);
        assert_eq!(tick(&mut b, due + 7.0, ok), Action::Deferred);
        assert!(!b.running());
        assert!((b.deadline().unwrap() - (due + INTERVAL_DEFAULT)).abs() < 1e-6);
        // At the interval's end it starts: a start cut short still counted, the end did not.
        assert_eq!(
            tick(&mut b, due + INTERVAL_DEFAULT + 1e-6, ok),
            Action::Start
        );
        assert!(b.running());
    }

    #[test]
    fn wan_app_gap() {
        reset_app_clock();
        // Fake clock, two windows with forced early dues over 20 minutes: no two starts are
        // closer than the interval, and a start due early only for that reason is deferred
        // to the interval's end, never skipped.
        let epoch = Instant::now();
        let mut w = [
            WandererDriver::new(FROST, 21, 0.0, epoch),
            WandererDriver::new(FROST, 22, 0.0, epoch),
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
                match tick(d, t, || c) {
                    Action::Start => starts.push(t),
                    Action::Deferred => {
                        deferred += 1;
                        let at = d.deadline().unwrap();
                        let last = *starts.last().unwrap();
                        assert!(
                            (at - (last + INTERVAL_DEFAULT)).abs() < 1e-6,
                            "{at} vs {last}"
                        );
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
                p[1] - p[0] >= INTERVAL_DEFAULT - 1e-9,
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
    fn visitor_interval_setting_controls_the_gap_live() {
        reset_app_clock();
        let mut d = WandererDriver::new(FROST, 31, 0.0, Instant::now());
        assert!((d.deadline().unwrap() - INTERVAL_DEFAULT).abs() < 1e-9);
        // Switching only the interval while waiting moves the pending start.
        let mut cast = FROST;
        cast.interval_s = 5;
        let on = Switches {
            cast,
            reduced: false,
            plain: false,
            daylight: false,
        };
        d.set_switches(2.0, on);
        assert!((d.deadline().unwrap() - 7.0).abs() < 1e-9);
        cast.interval_s = 120;
        d.set_switches(3.0, Switches { cast, ..on });
        assert!((d.deadline().unwrap() - 123.0).abs() < 1e-9);
        // Another window defers to the same configured interval after a start.
        let epoch = Instant::now();
        reset_app_clock();
        let mut a = WandererDriver::new(FROST, 32, 0.0, epoch);
        cast.interval_s = 10;
        a.set_switches(0.0, Switches { cast, ..on });
        let due = a.deadline().unwrap();
        assert!((due - 10.0).abs() < 1e-9);
        let mut b = WandererDriver::new(FROST, 33, 0.0, epoch);
        b.set_switches(0.0, Switches { cast, ..on });
        assert_eq!(tick(&mut a, due, ok), Action::Start);
        assert!(a.end_now(due + 2.0));
        b.force_due(due + 3.0);
        assert_eq!(tick(&mut b, due + 3.0, ok), Action::Deferred);
        assert!((b.deadline().unwrap() - (due + 10.0)).abs() < 1e-9);
        assert_eq!(tick(&mut b, due + 10.0, ok), Action::Start);
    }

    #[test]
    fn wan_unocclusion_draws_a_new_gap() {
        let mut d = WandererDriver::new(FROST, 9, 0.0, Instant::now());
        let due = d.deadline().unwrap();
        // Before the deadline nothing changes.
        d.resume(due - 5.0);
        assert_eq!(d.deadline(), Some(due));
        // The deadline passed while the window was occluded: a new gap, no start at once.
        d.resume(due + 100.0);
        let next = d.deadline().unwrap();
        assert!((next - (due + 100.0 + INTERVAL_DEFAULT)).abs() < 1e-9);
        assert_eq!(tick(&mut d, due + 100.0, ok), Action::Idle);
        assert!(!d.running());
    }

    #[test]
    fn wan_idle_after_end() {
        let mut d = running();
        let t0 = d.live.as_ref().unwrap().start;
        assert!(d.bytes() > 0);
        let mut drawn = 0;
        let mut t = t0;
        let mut end = None;
        // Frames at 24 fps for the whole appearance.
        while t < t0 + DURATION + 0.2 {
            match d.frame(t, Some(&ctx()), ANCHOR, |_, _| 0.0) {
                Out::Draw { .. } => drawn += 1,
                Out::End => end = Some(t),
                _ => {}
            }
            t += 1.0 / FPS;
        }
        assert_eq!(drawn, FRAMES, "n = 0 .. FRAMES");
        assert!(!d.running());
        assert_eq!(d.bytes(), 0, "bitmap released");
        // 5 s after the end: no frame, and the only deadline is the scheduler's one-shot.
        let frames = d.frames;
        let end = end.expect("the end frame");
        let due = d.deadline().unwrap();
        assert!(
            (due - (end + INTERVAL_DEFAULT)).abs() < 1e-9,
            "{due} vs {end}"
        );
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
    fn wan_month_is_the_local_month() {
        let m = local_month().expect("the local month");
        assert!((1..=12).contains(&m));
    }

    #[test]
    fn wan_off_season_skips_without_frames() {
        let mut d = WandererDriver::new(FROST, 2, 0.0, Instant::now());
        let due = d.deadline().unwrap();
        let mut c = ok();
        c.somebody = false;
        assert_eq!(tick(&mut d, due, || c), Action::Skipped(Skip::Nobody));
        assert!(!d.running());
        assert!(
            (d.deadline().unwrap() - (due + INTERVAL_DEFAULT)).abs() < 1e-9,
            "a new gap"
        );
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
        let mut d = WandererDriver::new(FROST, 7, 0.0, Instant::now());
        assert!(d.body().is_none());
        let due = d.deadline().unwrap();
        assert_eq!(tick(&mut d, due, ok), Action::Start);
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

    // ---- the visitors (docs/specs/visitors.md) ----

    /// A cast of these alone.
    fn cast(f: impl FnOnce(&mut Visitors)) -> Visitors {
        let mut c = Visitors::NOBODY;
        f(&mut c);
        c
    }

    /// Everybody who comes in 200 starts, in order.
    fn guests(cast: Visitors, month: u32) -> Vec<Option<Visitor>> {
        reset_app_clock();
        let mut d = WandererDriver::new(cast, 11, 0.0, Instant::now());
        (0..200)
            .map(|k| {
                let who = d.choose(Some(month), |_| true);
                assert_eq!(
                    d.choose(Some(month), |_| true),
                    who,
                    "the same one while it waits"
                );
                let t = f64::from(k) * 100.0;
                d.force_due(t);
                let c = Conditions {
                    somebody: who.is_some(),
                    ..ok()
                };
                match d.tick(t, Some(ctx()), || c) {
                    Action::Start => assert!(d.end_now(t + 1.0)),
                    // With everybody off the scheduler is disarmed.
                    Action::Idle => assert!(!anybody(cast) && who.is_none()),
                    a => assert_eq!((a, who), (Action::Skipped(Skip::Nobody), None)),
                }
                who
            })
            .collect()
    }

    #[test]
    fn visitors_come_at_random_and_never_twice_in_a_row() {
        let all = Visitors::default();
        for month in 1..=12 {
            let seen = guests(all, month);
            assert!(seen.windows(2).all(|w| w[0] != w[1]), "month {month}");
            for v in Visitor::ALL {
                let n = seen.iter().filter(|s| **s == Some(v)).count();
                if v == Visitor::FatherFrost && (3..=11).contains(&month) {
                    assert_eq!(n, 0, "month {month}");
                } else {
                    assert!((8..=45).contains(&n), "month {month}: {v:?} {n} times");
                }
            }
        }
    }

    #[test]
    fn father_frost_comes_on_auto_in_winter_on_all_year_off_never() {
        let come = |frost, month| {
            guests(cast(|c| c.father_frost = frost), month)
                .iter()
                .all(|s| *s == Some(Visitor::FatherFrost))
        };
        let never = |frost, month| {
            guests(cast(|c| c.father_frost = frost), month)
                .iter()
                .all(Option::is_none)
        };
        for month in 1..=12 {
            assert!(come(FatherFrost::On, month));
            assert!(never(FatherFrost::Off, month));
            if [12, 1, 2].contains(&month) {
                assert!(come(FatherFrost::Auto, month), "alone he comes each time");
            } else {
                assert!(never(FatherFrost::Auto, month));
            }
        }
        // An unreadable clock is not winter.
        assert!(!may_come(Visitors::default(), Visitor::FatherFrost, None));
    }

    #[test]
    fn every_switch_is_its_visitors_own() {
        use inkterm_config::schema::{Config, FIELDS, Kind, Val};
        for v in Visitor::ALL {
            let f = FIELDS
                .iter()
                .find(|f| f.section == "visitors" && f.key == v.name())
                .expect("a key per visitor");
            let mut c = Config {
                visitors: Visitors::NOBODY,
                ..Config::default()
            };
            (f.set)(
                &mut c,
                match f.kind {
                    Kind::Bool => Val::Bool(true),
                    _ => Val::Str("on".to_owned()),
                },
            );
            for o in Visitor::ALL {
                assert_eq!(is_on(c.visitors, o), o == v, "{v:?} {o:?}");
            }
        }
        assert!(FIELDS.iter().any(|f| f.path() == "visitors.interval_s"));
        let keys = FIELDS.iter().filter(|f| f.section == "visitors").count();
        assert_eq!(
            keys,
            Visitor::ALL.len() + 1,
            "the visitors and their interval"
        );
        assert!(!anybody(Visitors::NOBODY));
        // Nobody at all: no deadline, so no wake-ups.
        let d = WandererDriver::new(Visitors::NOBODY, 1, 0.0, Instant::now());
        assert_eq!(d.deadline(), None);
    }

    /// The one who has no room is not drawn, and one already drawn who has none any more is drawn
    /// again (FR-VIS-9, 10).
    #[test]
    fn who_does_not_fit_is_not_drawn() {
        reset_app_clock();
        let mut d = WandererDriver::new(Visitors::default(), 3, 0.0, Instant::now());
        let no = [Visitor::FatherFrost, Visitor::Hunter];
        for _ in 0..200 {
            d.force_next(Visitor::Hunter);
            let who = d.choose(Some(1), |v| !no.contains(&v)).expect("somebody");
            assert!(!no.contains(&who));
        }
        assert!(d.others());
        assert_eq!(d.choose(Some(1), |_| false), None);
        assert!(!WandererDriver::new(FROST, 3, 0.0, Instant::now()).others());
    }

    /// He calls it off: the shots still to come are not fired, he leaves earlier and no frame of
    /// his is missing or late.
    #[test]
    fn a_hunter_who_calls_it_off_leaves_early() {
        let targets = hunt::SAMPLE.map(|p| [ANCHOR.right - 70.0 + p[0], ANCHOR.bottom + p[1]]);
        for (off, fired, saved) in [(1.0, 0, 10.05), (6.2, 3, 6.05), (9.5, 9, 2.75)] {
            let (mut d, t0) = visit(Visitor::Hunter);
            d.aim(targets.to_vec());
            let mut called = false;
            let mut frames = 0;
            let mut t = t0;
            while d.running() {
                if !called && t - t0 >= off {
                    d.call_off(t);
                    d.call_off(t);
                    called = true;
                }
                match d.frame(t + 1e-6, Some(&ctx()), ANCHOR, |_, _| -10.0) {
                    Out::Drawn(_) => frames += 1,
                    Out::End => break,
                    o => panic!("{off}: {o:?} at {}", t - t0),
                }
                let (_, aimed) = d.hunt().expect("he hunts");
                assert_eq!(aimed.len(), if called { fired } else { hunt::SHOTS.len() });
                if let Some(q) = aimed.first() {
                    // 10 pt of snow under him: his target is 10 pt lower for him.
                    assert!((q[0] - hunt::SAMPLE[0][0]).abs() < 1e-9);
                    assert!((q[1] - hunt::SAMPLE[0][1] - 10.0).abs() < 1.0, "{q:?}");
                }
                let next = d.deadline().expect("a frame or a gap");
                assert!(next - t < 0.05, "{off}: {}", next - t);
                t = next;
            }
            let secs = Visitor::Hunter.duration() - saved;
            assert!((t - t0 - secs).abs() < 0.1, "{off}: {}", t - t0);
            assert!(
                (f64::from(frames) - secs * FPS).abs() <= 2.0,
                "{off}: {frames}"
            );
        }
    }

    /// Aimed at letters across the sheet, his atlas region holds the hunter and every shot
    /// (D403: a far target used to clip his body out of the region).
    #[test]
    fn a_hunter_aimed_at_far_letters_gets_a_region_for_him_and_them() {
        let (mut d, t0) = visit(Visitor::Hunter);
        let targets: Vec<[f64; 2]> = (0..hunt::SHOTS.len())
            .map(|k| [[30.0, 40.0], [700.0, 350.0]][k % 2])
            .collect();
        d.aim(targets.clone());
        let want = hunt::region_px(&targets, &ANCHOR, 2.0);
        let Out::Drawn(v) = d.frame(t0 + 5.0, Some(&ctx()), ANCHOR, |_, _| 0.0) else {
            panic!("he is on the sheet");
        };
        assert_eq!(v.region, want);
        assert!(v.size[0] > 0 && v.size[0] <= v.region[0]);
        assert!(v.size[1] > 0 && v.size[1] <= v.region[1]);
    }

    /// `who` alone is on and starts at the time returned.
    fn visit(who: Visitor) -> (WandererDriver, f64) {
        reset_app_clock();
        let mut d = WandererDriver::new(Visitors::default(), 7, 0.0, Instant::now());
        d.force_next(who);
        let due = d.deadline().unwrap();
        assert_eq!(d.tick(due, Some(ctx()), ok), Action::Start);
        (d, due)
    }

    #[test]
    fn visitor_runs_its_whole_length_and_ends() {
        for who in Visitor::ALL {
            let (mut d, t0) = visit(who);
            let mut drawn = 0;
            let mut k = 0;
            while d.running() {
                let t = t0 + f64::from(k) / FPS + 1e-6;
                match d.frame(t, Some(&ctx()), ANCHOR, |_, _| 0.0) {
                    Out::Drawn(v) => {
                        assert_ne!(who, Visitor::FatherFrost);
                        assert!(v.size[0] <= v.region[0] && v.size[1] <= v.region[1]);
                        assert_eq!(v.pane, PaneId(3));
                        drawn += 1;
                    }
                    Out::Draw { .. } => {
                        assert_eq!(who, Visitor::FatherFrost);
                        drawn += 1;
                    }
                    Out::End => break,
                    Out::Idle => panic!("{who:?}: frame {k} missing"),
                }
                k += 1;
            }
            assert_eq!(drawn, (who.duration() * FPS).ceil() as u32, "{who:?}");
            assert!(d.deadline().is_some(), "next gap armed");
        }
    }

    #[test]
    fn switching_off_the_one_on_screen_fades_it_and_no_other() {
        let on = Switches {
            cast: Visitors::default(),
            reduced: false,
            plain: false,
            daylight: false,
        };
        let (mut d, t0) = visit(Visitor::Duck);
        let fade = |o: Out<'_>| match o {
            Out::Drawn(v) => v.fade,
            o => panic!("{o:?}"),
        };
        let t = t0 + 5.0;
        // Others off: nothing changes.
        d.set_switches(
            t,
            Switches {
                cast: Visitors {
                    father_frost: FatherFrost::Off,
                    robot: false,
                    ..on.cast
                },
                ..on
            },
        );
        let f = fade(d.frame(t + 0.05, Some(&ctx()), ANCHOR, |_, _| 0.0));
        assert!((f - 1.0).abs() < 1e-6);
        // Its own switch: gone in 150 ms, the others go on coming.
        d.set_switches(
            t + 0.1,
            Switches {
                cast: Visitors {
                    duck: false,
                    ..on.cast
                },
                ..on
            },
        );
        let f = fade(d.frame(t + 0.1 + FADE / 2.0, Some(&ctx()), ANCHOR, |_, _| 0.0));
        assert!((f - 0.5).abs() < 0.01, "{f}");
        assert_eq!(step(&mut d, t + 0.1 + FADE + 0.001, &ctx()), "end");
        assert!(d.deadline().is_some());
        // Father Frost from `on` to `auto` in July: he may finish.
        let (mut d, t0) = visit(Visitor::FatherFrost);
        d.set_switches(t0 + 5.0, on);
        assert_eq!(step(&mut d, t0 + 5.0 + FADE * 2.0, &ctx()), "draw");
        assert!(d.running());
    }

    #[test]
    fn a_visitor_stands_on_the_snow_and_is_a_body_for_the_weather() {
        let (mut d, t0) = visit(Visitor::Duck);
        let stage = Visitor::Duck.stage(&ANCHOR);
        assert_eq!(
            d.body().expect("body").way.map(f64::to_bits),
            stage.map(f64::to_bits),
            "its stage from the start on"
        );
        let origin = |o: Out<'_>| match o {
            Out::Drawn(v) => v.origin,
            o => panic!("{o:?}"),
        };
        // It sits still while it reads: only the snow moves it.
        d.set_weather(true);
        let t = t0 + 5.0;
        let (mut bare, b0) = visit(Visitor::Duck);
        let a = origin(bare.frame(b0 + 5.0, Some(&ctx()), ANCHOR, |_, _| 0.0));
        let b = origin(d.frame(t, Some(&ctx()), ANCHOR, |sp, lying| {
            assert!((sp[0] - stage[0]).abs() < 1e-9 && lying.abs() < 1e-9);
            -12.0
        }));
        assert_eq!((b[0] - a[0], b[1] - a[1]), (0, -24));
        let body = d.body().expect("body");
        assert!(!body.lying && (body.floor - 776.0).abs() < 1e-6);
        let o = body.outline.as_ref().expect("outline");
        let cols: Vec<[i32; 2]> = o.cols.iter().flatten().copied().collect();
        let low = cols.iter().map(|c| c[1]).max().expect("columns");
        let top = cols.iter().map(|c| c[0]).min().expect("columns");
        assert!((770..=778).contains(&low), "it sits on the snow: {low}");
        assert!((160..=240).contains(&(low - top)), "about 100 pt high");
        assert!((120..=260).contains(&cols.len()), "{}", cols.len());
        assert!(d.end_now(t + 1.0) && d.body().is_none());
    }
}
