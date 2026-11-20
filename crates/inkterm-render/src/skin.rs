//! Time-dependent state of the skin for one pane (SPEC 3.3, 3.5, 3.11): lamp follow with the
//! critically damped spring, far-jump and reduced-motion crossfades, reading-mode easing,
//! window-blur dim, flicker time, strike animations and the ink-state map. No GPU types: the
//! application, the golden tests and the prototype drive the same code.
//!
//! The application calls [`Skin::step`] once per rendered frame with the real frame
//! interval, so the lamp advances by frame time (vsync / `ProMotion` paced), never per PTY
//! event or per cell. [`Skin::animating`] says whether another frame is needed; when it
//! returns `false` nothing moves and no frame is rendered.

use std::collections::VecDeque;

use crate::gpu::{FrameParams, MAX_STRIKES, Strikes};
use crate::model::geometry::Geometry;
use crate::model::ink::InkStateMap;
use crate::model::lamp::{
    CROSSFADE_JUMP, CROSSFADE_S, Follower, LampField, LampPose, LightState, READING_EASE_S,
    REDUCED_MOTION_FADE_S, flicker_noise,
};
use crate::model::look::{EffectiveLook, LampModel};
use crate::window::PaneId;

/// Scene brightness while the window is not key (SPEC 3.3 "Focus").
pub const BLUR_DIM: f32 = 0.70;
/// Duration of the focus dim in seconds.
pub const BLUR_DIM_S: f32 = 0.200;
/// Strike animation: start density (SPEC 3.5).
pub const STRIKE_START: f32 = 0.60;
/// Strike animation duration in seconds.
pub const STRIKE_S: f32 = 0.060;
/// Flicker frames are capped at this rate (SPEC 3.3).
pub const FLICKER_FPS: f32 = 30.0;
/// A flicker-only frame is skipped while the brightness moved less than this since the last
/// frame: 0.4%, under half an 8-bit step of the lit paper (one step there is about 0.9% in
/// linear light), so a skipped frame would not change a visible pixel; the dither hides the
/// rest.
pub const FLICKER_MIN_STEP: f32 = 0.004;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Crossfade {
    from: LampPose,
    t: f32,
    duration: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Strike {
    col: u32,
    row: u32,
    t: f32,
}

/// What the lamp follows. The application feeds the focused pane's cursor cell; M3 adds a
/// carried lamp at a pointer position (rules decided by the owner), which arrives as a
/// [`LampTarget::Point`] through the same follow, crossfade and ink-map path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LampTarget {
    /// A grid cell: the lamp sits below its bottom centre (SPEC 3.3 origin).
    Cell {
        /// Column.
        col: u32,
        /// Row.
        row: u32,
    },
    /// A point in window pixels (carried lamp): fan model, the bottom-centre of a virtual
    /// cursor cell; bottom model, the fixture 1.5 cell heights below it (SPEC 3.3, 3.3.2).
    Point {
        /// x (px).
        x: f32,
        /// y (px).
        y: f32,
    },
}

/// How the lamp moves to a new target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// The carry grab only (SPEC 3.3 Carry): eased, a jump over 40% of the window diagonal
    /// crossfades; reduced motion crossfades every move. Cursor moves never use it (D245).
    Auto,
    /// Cursor moves that slide, whatever their distance (D245), and the return after a
    /// carry: always eased (never a jump or crossfade), except the reduced-motion crossfade.
    Sweep,
    /// A far cursor jump ([`cursor_transition`]): always a 150 ms crossfade (reduced motion:
    /// 100 ms), unless the lamp origin and the reading state do not change.
    Crossfade,
    /// Pointer motion while carried: eased (reduced motion: at the pointer at once), never a
    /// crossfade.
    Follow,
}

/// A cursor move up by more than this many rows is a far jump (SPEC 3.3, D245).
pub const FAR_JUMP_UP_ROWS: i64 = 2;

/// What the lamp last targeted in a pane, as the classifier needs it (SPEC 3.3, D245).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorStamp {
    /// Absolute line of the cursor: viewport row minus `display_offset`.
    pub line: i64,
    /// Rows scrolled back into history when it was read.
    pub display_offset: usize,
    /// The pane showed the alternate screen.
    pub alt: bool,
    /// `Snapshot::erase_serial` at that time.
    pub erase_serial: u32,
}

impl CursorStamp {
    /// Stamp of a cursor at viewport row `row` of a snapshot with these properties.
    #[must_use]
    pub fn new(row: u32, display_offset: usize, alt: bool, erase_serial: u32) -> Self {
        let offset = i64::try_from(display_offset).unwrap_or(i64::MAX);
        Self {
            line: i64::from(row) - offset,
            display_offset,
            alt,
            erase_serial,
        }
    }
}

/// How the lamp moves from the cell it last targeted to the cursor now (SPEC 3.3 "Slide or
/// crossfade", D245): [`Transition::Crossfade`] only for a far jump, [`Transition::Sweep`]
/// (a slide, at any distance) for everything else. Far jumps: an ED 2 or RIS since then
/// (`erase_serial`), an alternate-screen enter or exit, or a move up by more than
/// [`FAR_JUMP_UP_ROWS`] rows. A change of `display_offset` only suppresses the last.
#[must_use]
pub fn cursor_transition(prev: &CursorStamp, new: &CursorStamp) -> Transition {
    let up = prev.display_offset == new.display_offset && new.line < prev.line - FAR_JUMP_UP_ROWS;
    if prev.erase_serial != new.erase_serial || prev.alt != new.alt || up {
        Transition::Crossfade
    } else {
        Transition::Sweep
    }
}

/// Skin state of one pane.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent states: reading, focus, map dirty, map job in flight"
)]
#[derive(Debug, Clone)]
pub struct Skin {
    follower: Option<Follower>,
    /// The target is a carried lamp at the pointer (bottom model: the fixture follows in 2D).
    carried: bool,
    /// What the follower eases toward (see `follow_point`), cached for [`Skin::animating`].
    goal: Option<[f32; 2]>,
    /// Lamp origin target (px) and the cursor cell it belongs to.
    target: Option<LampPose>,
    xfade: Option<Crossfade>,
    reading: bool,
    reading_t: f32,
    focused: bool,
    /// 0 = focused (dim 1.0), 1 = blurred (dim [`BLUR_DIM`]).
    blur_t: f32,
    time: f32,
    strikes: VecDeque<Strike>,
    map: InkStateMap,
    map_dirty: bool,
    map_light: Option<LightState>,
    /// Bumped by every change of the map's inputs other than the light (layout, lines,
    /// settings): an asynchronous result computed before it is discarded.
    map_generation: u64,
    /// An asynchronous map job is running.
    map_in_flight: bool,
    /// Multiplier of the lamp term in this pane's map (`lamp.unfocused_dim` while unfocused).
    lamp_dim: f32,
}

/// An ink-state map update to run off the render thread ([`Skin::take_map_job`]).
#[derive(Debug, Clone)]
pub struct MapJob {
    map: InkStateMap,
    geo: Geometry,
    eff: EffectiveLook,
    light: LightState,
    lamp_dim: f32,
    generation: u64,
}

/// The result of a [`MapJob`], handed back with [`Skin::finish_map_job`].
#[derive(Debug, Clone)]
pub struct MapResult {
    map: InkStateMap,
    light: LightState,
    generation: u64,
    changed: bool,
}

impl MapJob {
    /// Runs the update (the same code as [`Skin::update_map`]).
    #[must_use]
    pub fn run(mut self) -> MapResult {
        let field = LampField::new(&self.geo, &self.eff).with_lamp_dim(self.lamp_dim);
        let changed = self.map.update(&self.geo, &self.eff, &field, &self.light);
        MapResult {
            map: self.map,
            light: self.light,
            generation: self.generation,
            changed,
        }
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn approach(v: f32, goal: f32, step: f32) -> f32 {
    if goal > v {
        (v + step).min(goal)
    } else {
        (v - step).max(goal)
    }
}

impl Default for Skin {
    fn default() -> Self {
        Self::new()
    }
}

impl Skin {
    /// A focused pane with no cursor yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            follower: None,
            carried: false,
            goal: None,
            target: None,
            xfade: None,
            reading: false,
            reading_t: 0.0,
            focused: true,
            blur_t: 0.0,
            time: 0.0,
            strikes: VecDeque::new(),
            map: InkStateMap::new(1, 1),
            map_dirty: true,
            map_light: None,
            map_generation: 0,
            map_in_flight: false,
            lamp_dim: 1.0,
        }
    }

    /// The bottom model eases `(x, band_y)` with the fixture's `y` fixed (SPEC 3.3.2), except
    /// while carried.
    fn eases_band(&self, eff: &EffectiveLook) -> bool {
        eff.lamp.model == LampModel::Bottom && !self.carried
    }

    /// The point the follower eases toward for a target pose.
    fn follow_point(&self, eff: &EffectiveLook, pose: &LampPose) -> [f32; 2] {
        if self.eases_band(eff) {
            [pose.origin[0], pose.row_centre_y]
        } else {
            pose.origin
        }
    }

    /// Current pose of the eased lamp (the target when nothing is eased yet).
    fn eased_pose(&self, geo: &Geometry, eff: &EffectiveLook) -> Option<LampPose> {
        let target = self.target?;
        let Some(f) = self.follower else {
            return Some(target);
        };
        if self.eases_band(eff) {
            return Some(LampPose {
                origin: [f.pos[0], target.origin[1]],
                row_centre_y: f.pos[1],
                reading: false,
            });
        }
        if eff.lamp.model == LampModel::Bottom {
            return Some(LampPose {
                origin: f.pos,
                row_centre_y: target.row_centre_y,
                reading: false,
            });
        }
        Some(LampPose {
            origin: f.pos,
            row_centre_y: f.pos[1] - (eff.lamp.drop + 0.5) * geo.cell_h,
            reading: false,
        })
    }

    /// The pose the light currently shows (dominant pose of a crossfade).
    fn shown_pose(&self, geo: &Geometry, eff: &EffectiveLook) -> Option<LampPose> {
        let eased = self.eased_pose(geo, eff)?;
        Some(match self.xfade {
            Some(x) if x.t / x.duration < 0.5 => x.from,
            _ => eased,
        })
    }

    /// Sets the cursor cell the lamp follows (`None` keeps the lamp where it is); shorthand for
    /// [`set_target`](Self::set_target) with [`LampTarget::Cell`].
    /// The move slides ([`Transition::Sweep`], D245); the application picks
    /// [`Transition::Crossfade`] for far jumps with [`cursor_transition`].
    pub fn set_cursor(&mut self, geo: &Geometry, eff: &EffectiveLook, cursor: Option<(u32, u32)>) {
        if let Some((col, row)) = cursor {
            self.move_target(geo, eff, LampTarget::Cell { col, row }, Transition::Sweep);
        }
    }

    /// A far-jump or reduced-motion crossfade of the lamp is running.
    #[must_use]
    pub fn crossfading(&self) -> bool {
        self.xfade.is_some()
    }

    /// Places the lamp at a cursor cell at once: no sweep and no crossfade (a pane that just
    /// became visible or focused, SPEC 3.3 "Slide or crossfade"). Reading mode and the dim
    /// are left alone.
    pub fn place_cursor(&mut self, geo: &Geometry, eff: &EffectiveLook, col: u32, row: u32) {
        let pose = LampPose::for_cursor(geo, eff, col as f32, row as f32);
        let goal = self.follow_point(eff, &pose);
        self.carried = false;
        self.target = Some(pose);
        self.goal = Some(goal);
        self.follower = Some(Follower::new(goal));
        self.xfade = None;
    }

    /// Sets what the lamp follows. Retargeting keeps the spring's velocity, so a burst of
    /// cursor moves gives one smooth path. This is the carry grab: a jump longer than 40% of
    /// the window diagonal crossfades (150 ms) instead of sweeping, and under reduced motion
    /// every move is a 100 ms crossfade (SPEC 3.3, 3.11). Cursor moves use
    /// [`set_cursor`](Self::set_cursor) or [`move_target`](Self::move_target).
    pub fn set_target(&mut self, geo: &Geometry, eff: &EffectiveLook, target: LampTarget) {
        self.move_target(geo, eff, target, Transition::Auto);
    }

    /// [`set_target`](Self::set_target) with an explicit transition (SPEC 3.3 Carry: the grab
    /// follows the 40% crossfade rule (`Auto`), pointer motion while carried never crossfades, the
    /// return is always a sweep; under reduced motion grab and return are the 100 ms
    /// crossfade and the carried lamp sits at the pointer).
    pub fn move_target(
        &mut self,
        geo: &Geometry,
        eff: &EffectiveLook,
        target: LampTarget,
        transition: Transition,
    ) {
        let (pose, carried) = match target {
            LampTarget::Cell { col, row } => (
                LampPose::for_cursor(geo, eff, col as f32, row as f32),
                false,
            ),
            LampTarget::Point { x, y } => (LampPose::carried(geo, eff, [x, y]), true),
        };
        if self.target == Some(pose) && self.carried == carried {
            return;
        }
        let before = self.shown_pose(geo, eff);
        if carried != self.carried {
            // Grab or release: the follower switches between (x, band) and the 2D origin.
            self.carried = carried;
            if let Some(b) = before {
                self.follower = Some(Follower::new(self.follow_point(eff, &b)));
            }
        }
        self.target = Some(pose);
        self.goal = Some(self.follow_point(eff, &pose));
        let Some(before) = before else {
            self.follower = Some(Follower::new(self.follow_point(eff, &pose)));
            self.map_dirty = true;
            return;
        };
        let diag = (geo.window_w as f32).hypot(geo.window_h as f32);
        let jump = (pose.origin[0] - before.origin[0]).hypot(pose.origin[1] - before.origin[1]);
        // The bottom model's pose also carries the cursor row centre, which changes with every
        // row, so pose equality is not the test: the origin and the reading state are.
        #[allow(
            clippy::float_cmp,
            reason = "the same cell gives the same origin bit for bit; any difference moves the lamp"
        )]
        let unchanged = pose.origin == before.origin && pose.reading == before.reading;
        let duration = match transition {
            Transition::Follow => None,
            _ if unchanged => None,
            _ if eff.crossfade_follow => Some(REDUCED_MOTION_FADE_S),
            Transition::Crossfade => Some(CROSSFADE_S),
            Transition::Auto if jump > CROSSFADE_JUMP * diag => Some(CROSSFADE_S),
            Transition::Auto | Transition::Sweep => None,
        };
        if let Some(duration) = duration {
            self.xfade = Some(Crossfade {
                from: before,
                t: 0.0,
                duration,
            });
            self.follower = Some(Follower::new(self.follow_point(eff, &pose)));
        }
    }

    /// Reading mode on or off (SPEC 3.3); eased over 200 ms.
    pub fn set_reading(&mut self, reading: bool) {
        self.reading = reading;
    }

    /// Reading mode as last set.
    #[must_use]
    pub fn reading(&self) -> bool {
        self.reading
    }

    /// Window key status; losing it dims the scene to 70% over 200 ms.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Layout changed: the lamp jumps to its target (no sweep across a resize) and the map is
    /// re-laid out.
    pub fn set_layout(&mut self, geo: &Geometry, eff: &EffectiveLook) {
        self.map.resize(geo.cols, geo.rows);
        // The target cell, from the pose (both models keep the cursor row centre).
        if let Some((col, row)) = self.target.filter(|_| !self.carried).map(|t| {
            (
                ((t.origin[0] - geo.grid_x) / geo.cell_w - 0.5).max(0.0),
                ((t.row_centre_y - geo.grid_y) / geo.cell_h - 0.5).max(0.0),
            )
        }) {
            let pose = LampPose::for_cursor(
                geo,
                eff,
                col.round().min(geo.cols.saturating_sub(1) as f32),
                row.round().min(geo.rows.saturating_sub(1) as f32),
            );
            self.target = Some(pose);
        }
        self.snap_with(eff);
        self.map_dirty = true;
        self.map_generation += 1;
    }

    /// Multiplier of the lamp term for this pane (1.0 focused, `lamp.unfocused_dim`
    /// otherwise, [`PaneFocus::dim`]); the ink-state map follows it.
    pub fn set_lamp_dim(&mut self, dim: f32) {
        if (self.lamp_dim - dim).abs() > f32::EPSILON {
            self.lamp_dim = dim;
            self.map_dirty = true;
            self.map_generation += 1;
        }
    }

    /// Look settings changed: the ink-state map is recomputed.
    pub fn settings_changed(&mut self) {
        self.map_dirty = true;
        self.map_generation += 1;
    }

    /// The viewport now shows these line ids (one per row): ink states move with their lines.
    pub fn sync_lines(&mut self, lines: &[u64]) {
        if self.map.sync_lines(lines) {
            self.map_dirty = true;
            self.map_generation += 1;
        }
    }

    /// Ends every animation at its final state (still images, golden tests).
    pub fn snap(&mut self) {
        if let Some(goal) = self.goal {
            self.follower = Some(Follower::new(goal));
        }
        self.snap_rest();
    }

    /// [`snap`](Self::snap) with the look known: the follower sits on its target.
    pub fn snap_with(&mut self, eff: &EffectiveLook) {
        if let Some(t) = self.target {
            let goal = self.follow_point(eff, &t);
            self.goal = Some(goal);
            self.follower = Some(Follower::new(goal));
        }
        self.snap_rest();
    }

    fn snap_rest(&mut self) {
        self.xfade = None;
        self.reading_t = if self.reading { 1.0 } else { 0.0 };
        self.blur_t = if self.focused { 0.0 } else { 1.0 };
        self.strikes.clear();
    }

    /// Starts the strike animation of a freshly printed cell (SPEC 3.5); only the last 32 are
    /// tracked. Ignored when the effective look disables it.
    pub fn strike(&mut self, eff: &EffectiveLook, col: u32, row: u32) {
        if !eff.strike {
            return;
        }
        self.strikes.retain(|s| (s.col, s.row) != (col, row));
        if self.strikes.len() == MAX_STRIKES {
            self.strikes.pop_front();
        }
        self.strikes.push_back(Strike { col, row, t: 0.0 });
    }

    /// Sets the flicker clock (seconds; any monotonic origin). Kept apart from [`step`] so an
    /// idle period never turns into one long animation step.
    ///
    /// [`step`]: Skin::step
    pub fn set_clock(&mut self, t: f32) {
        self.time = t;
    }

    /// Advances every animation by `dt` seconds of real frame time.
    pub fn step(&mut self, eff: &EffectiveLook, dt: f32) {
        let dt = dt.clamp(0.0, 0.25);
        if let Some(t) = self.target {
            let goal = self.follow_point(eff, &t);
            self.goal = Some(goal);
            let f = self.follower.get_or_insert(Follower::new(goal));
            if eff.crossfade_follow {
                *f = Follower::new(goal);
            } else {
                f.step(goal, dt, eff.lamp.follow_ms);
                if f.settled(goal) {
                    *f = Follower::new(goal);
                }
            }
        }
        if let Some(x) = &mut self.xfade {
            x.t += dt;
            if x.t >= x.duration {
                self.xfade = None;
            }
        }
        let goal = if self.reading { 1.0 } else { 0.0 };
        self.reading_t = approach(self.reading_t, goal, dt / READING_EASE_S);
        let goal = if self.focused { 0.0 } else { 1.0 };
        self.blur_t = approach(self.blur_t, goal, dt / BLUR_DIM_S);
        for s in &mut self.strikes {
            s.t += dt;
        }
        self.strikes.retain(|s| s.t < STRIKE_S);
    }

    /// True while the lamp, a crossfade, reading-mode or focus easing, or a strike is still
    /// moving: the caller renders another frame (pass B only unless content changed).
    #[must_use]
    pub fn animating(&self) -> bool {
        let lamp = match (self.follower, self.goal) {
            (Some(f), Some(goal)) => !f.settled(goal),
            _ => false,
        };
        let reading_goal = if self.reading { 1.0 } else { 0.0 };
        let blur_goal = if self.focused { 0.0 } else { 1.0 };
        lamp || self.xfade.is_some()
            || (self.reading_t - reading_goal).abs() > f32::EPSILON
            || (self.blur_t - blur_goal).abs() > f32::EPSILON
            || !self.strikes.is_empty()
    }

    /// Flicker wants frames (at most [`FLICKER_FPS`]): amplitude on and the window focused.
    /// The caller also stops it while the window is occluded.
    #[must_use]
    pub fn flickering(&self, eff: &EffectiveLook) -> bool {
        eff.flicker_amp > 0.0 && self.focused
    }

    /// Flicker multiplier at the current clock (1.0 when `flicker` is false).
    #[must_use]
    pub fn flicker_value(&self, eff: &EffectiveLook, flicker: bool) -> f32 {
        if flicker {
            1.0 + eff.flicker_amp * flicker_noise(self.time)
        } else {
            1.0
        }
    }

    /// The light of this frame.
    #[must_use]
    pub fn light_state(&self, geo: &Geometry, eff: &EffectiveLook) -> LightState {
        let eased = self
            .eased_pose(geo, eff)
            .unwrap_or_else(|| LampPose::reading_for(geo, eff));
        if self.reading_t > 0.0 || self.target.is_none() {
            let mix = if self.target.is_none() {
                1.0
            } else {
                smooth(self.reading_t)
            };
            return LightState {
                a: eased,
                b: LampPose::reading_for(geo, eff),
                mix,
            };
        }
        if let Some(x) = self.xfade {
            return LightState {
                a: x.from,
                b: eased,
                mix: smooth(x.t / x.duration),
            };
        }
        LightState::single(eased)
    }

    /// Recomputes the ink-state map when the light, layout, lines or settings changed since
    /// the last call (SPEC 3.5). Returns `true` when the map must be uploaded.
    pub fn update_map(&mut self, geo: &Geometry, eff: &EffectiveLook) -> bool {
        let light = self.light_state(geo, eff);
        self.update_map_with(geo, eff, &light)
    }

    /// [`update_map`](Self::update_map) for an explicit light: the pane's cells are lit by the
    /// window's lamp (the focused pane's light, [`PaneFocus::light`]), in window coordinates.
    pub fn update_map_with(
        &mut self,
        geo: &Geometry,
        eff: &EffectiveLook,
        light: &LightState,
    ) -> bool {
        let light = *light;
        if !self.map_dirty && self.map_light == Some(light) {
            return false;
        }
        let field = LampField::new(geo, eff).with_lamp_dim(self.lamp_dim);
        let changed = self.map.update(geo, eff, &field, &light);
        self.map_dirty = false;
        self.map_light = Some(light);
        changed
    }

    /// The map update for the current light, to run on another thread, when one is needed
    /// and none is running. The render thread then only uploads the result one frame later
    /// (docs/DEVIATIONS.md D56); [`update_map`](Self::update_map) is the synchronous form.
    pub fn take_map_job(&mut self, geo: &Geometry, eff: &EffectiveLook) -> Option<MapJob> {
        let light = self.light_state(geo, eff);
        self.take_map_job_with(geo, eff, &light)
    }

    /// [`take_map_job`](Self::take_map_job) for an explicit (window) light.
    pub fn take_map_job_with(
        &mut self,
        geo: &Geometry,
        eff: &EffectiveLook,
        light: &LightState,
    ) -> Option<MapJob> {
        if self.map_in_flight {
            return None;
        }
        let light = *light;
        if !self.map_dirty && self.map_light == Some(light) {
            return None;
        }
        self.map_in_flight = true;
        Some(MapJob {
            map: self.map.clone(),
            geo: *geo,
            eff: *eff,
            light,
            lamp_dim: self.lamp_dim,
            generation: self.map_generation,
        })
    }

    /// The render loop's map policy: a job is started after a drawn frame, or on a redraw
    /// that draws nothing while no animation runs (a dropped stale result or a settings
    /// change must not wait for the next input). Never while animating without drawing (the
    /// result's wakeup would spin the loop through the map thread).
    pub fn map_job_after_redraw(
        &mut self,
        geo: &Geometry,
        eff: &EffectiveLook,
        drew_frame: bool,
    ) -> Option<MapJob> {
        if drew_frame || !self.animating() {
            self.take_map_job(geo, eff)
        } else {
            None
        }
    }

    /// Installs a finished job. Returns `true` when the map changed and must be uploaded. A
    /// result whose inputs changed meanwhile (layout, scroll, settings) is dropped and the map
    /// stays due for the next job.
    pub fn finish_map_job(&mut self, r: MapResult) -> bool {
        self.map_in_flight = false;
        if r.generation != self.map_generation {
            self.map_dirty = true;
            return false;
        }
        self.map = r.map;
        self.map_light = Some(r.light);
        self.map_dirty = false;
        r.changed
    }

    /// A map update is due or running (keeps the caller polling for the result).
    #[must_use]
    pub fn map_pending(&self, geo: &Geometry, eff: &EffectiveLook) -> bool {
        self.map_pending_with(&self.light_state(geo, eff))
    }

    /// [`map_pending`](Self::map_pending) for an explicit (window) light.
    #[must_use]
    pub fn map_pending_with(&self, light: &LightState) -> bool {
        self.map_in_flight || self.map_dirty || self.map_light != Some(*light)
    }

    /// The ink-state map.
    #[must_use]
    pub fn map(&self) -> &InkStateMap {
        &self.map
    }

    /// Final dim multiplier (SPEC 3.3): window blur only (one pane per window until M4).
    #[must_use]
    pub fn dim(&self) -> f32 {
        1.0 + (BLUR_DIM - 1.0) * smooth(self.blur_t)
    }

    /// Pass B inputs of this frame. `flicker` = the flicker is running (focused, visible);
    /// `guide_dots` = cursor cell of a focused type-guide cursor.
    #[must_use]
    pub fn frame(
        &self,
        geo: &Geometry,
        eff: &EffectiveLook,
        flicker: bool,
        guide_dots: Option<(u32, u32)>,
    ) -> FrameParams {
        let mut strikes = Strikes::default();
        for s in &self.strikes {
            let k = (s.t / STRIKE_S).clamp(0.0, 1.0);
            strikes.push(s.col, s.row, STRIKE_START + (1.0 - STRIKE_START) * k);
        }
        FrameParams {
            geo: *geo,
            eff: *eff,
            light: self.light_state(geo, eff),
            flicker: self.flicker_value(eff, flicker),
            dim: self.dim(),
            time: self.time,
            dither: true,
            guide_dots,
            strikes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct FocusFade {
    /// The pane that lost the focus.
    prev: Option<PaneId>,
    from: LampPose,
    t: f32,
    duration: f32,
}

/// The window's lamp across panes (SPEC 3.2, FR-SPL-2): one lamp per window, owned by the
/// focused pane. Each pane keeps its own [`Skin`] (cursor follow, strikes, ink-state map);
/// the focused pane's light is what the window shows. On a focus change the lamp crossfades
/// from where it was to the new pane's light (150 ms, 100 ms under reduced motion, SPEC
/// 3.3 / 3.11): position and intensity blend, the fixture jumps at the half way point like
/// a long-jump crossfade.
#[derive(Debug, Clone, Default)]
pub struct PaneFocus {
    focused: Option<PaneId>,
    fade: Option<FocusFade>,
}

impl PaneFocus {
    /// No pane focused yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The pane that owns the lamp.
    #[must_use]
    pub fn focused(&self) -> Option<PaneId> {
        self.focused
    }

    /// Gives the lamp to pane `id`. `shown` is the light the window shows right now (the
    /// previous pane's [`PaneFocus::light`]); the new light fades in from it. The first
    /// focus (nothing shown yet) and a repeat of the same pane do not fade.
    pub fn set_focused(&mut self, id: PaneId, shown: Option<LightState>, eff: &EffectiveLook) {
        if self.focused == Some(id) {
            return;
        }
        let first = self.focused.is_none();
        let prev = self.focused;
        self.focused = Some(id);
        self.fade = match shown {
            Some(l) if !first => Some(FocusFade {
                prev,
                from: l.dominant(),
                t: 0.0,
                duration: if eff.crossfade_follow {
                    REDUCED_MOTION_FADE_S
                } else {
                    CROSSFADE_S
                },
            }),
            _ => None,
        };
    }

    /// Advances the crossfade by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if let Some(f) = &mut self.fade {
            f.t += dt.clamp(0.0, 0.25);
            if f.t >= f.duration {
                self.fade = None;
            }
        }
    }

    /// A focus crossfade is running (another frame is needed).
    #[must_use]
    pub fn animating(&self) -> bool {
        self.fade.is_some()
    }

    /// Ends the crossfade (still images, golden tests).
    pub fn snap(&mut self) {
        self.fade = None;
    }

    /// Multiplier of pane `id`'s lamp term (SPEC 3.3 `lamp.unfocused_dim`): 1.0 on the
    /// focused pane, `unfocused` on the others; both ease over the focus crossfade.
    #[must_use]
    pub fn dim(&self, id: PaneId, unfocused: f32) -> f32 {
        let k = self.fade.map_or(1.0, |f| smooth(f.t / f.duration));
        if self.focused == Some(id) {
            unfocused + (1.0 - unfocused) * k
        } else if self.fade.is_some_and(|f| f.prev == Some(id)) {
            1.0 + (unfocused - 1.0) * k
        } else {
            unfocused
        }
    }

    /// The window's light: the focused pane's `light`, or while the focus crossfade runs the
    /// blend from the previous light to it.
    #[must_use]
    pub fn light(&self, focused_light: LightState) -> LightState {
        match self.fade {
            Some(f) => LightState {
                a: f.from,
                b: focused_light.dominant(),
                mix: smooth(f.t / f.duration),
            },
            None => focused_light,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::look::LampModel;
    use crate::model::look::Look;

    fn setup() -> (Geometry, EffectiveLook) {
        let (w, h) = Geometry::window_for_grid(100, 30, 2.0, 18, 38);
        (
            Geometry::fit(w, h, 2.0, 18, 38),
            Look::default().effective(),
        )
    }

    /// Typing: one column every 60-140 ms (fast, uneven), lamp stepped at 120 Hz. The lamp
    /// path is continuous, monotone in x, never passes the cursor, and settles.
    #[test]
    fn typing_gives_a_monotone_overshoot_free_continuous_path() {
        let (geo, eff) = setup();
        let mut skin = Skin::new();
        skin.set_cursor(&geo, &eff, Some((10, 15)));
        skin.snap();
        let dt = 1.0 / 120.0;
        let mut col = 10;
        let mut last = skin.light_state(&geo, &eff).a.origin;
        let mut max_step: f32 = 0.0;
        let gaps = [7, 12, 9, 15, 8, 17, 10, 7, 11, 16, 9, 8, 13, 14, 7, 9];
        for (i, gap) in gaps.iter().cycle().take(40).enumerate() {
            col += 1;
            skin.set_cursor(&geo, &eff, Some((col, 15)));
            for _ in 0..*gap {
                skin.step(&eff, dt);
                let l = skin.light_state(&geo, &eff);
                assert!(
                    l.mix.abs() < f32::EPSILON,
                    "no crossfade while typing (move {i})"
                );
                let p = l.a.origin;
                let target = LampPose::for_cursor(&geo, &eff, col as f32, 15.0).origin[0];
                assert!(p[0] >= last[0] - 1e-3, "monotone at move {i}");
                assert!(p[0] <= target + 1e-3, "no overshoot at move {i}");
                assert!((p[1] - last[1]).abs() < 1e-3, "row unchanged");
                max_step = max_step.max(p[0] - last[0]);
                last = p;
            }
        }
        // Continuous: no frame moves more than a cell width.
        assert!(max_step < geo.cell_w, "largest per-frame step {max_step}");
        for _ in 0..600 {
            skin.step(&eff, dt);
        }
        assert!(!skin.animating());
    }

    /// The ink-state map does not flicker while typing with the eased lamp (updated every
    /// 120 Hz frame): no cell of the cursor row within 20 columns of the cursor changes state,
    /// and no cell anywhere changes state twice within 200 ms (24 frames). The fan edge or the
    /// round glow passing a cell flips it once on the way in and once on the way out, at
    /// least half a second apart at typing speed; flicker would flip it back and forth.
    #[test]
    fn ink_map_is_stable_while_typing() {
        for look in [
            Look::default(),
            Look::preset(crate::model::look::Preset::Ref),
        ] {
            let (geo, _) = setup();
            let eff = look.effective();
            let mut skin = Skin::new();
            skin.set_layout(&geo, &eff);
            skin.set_cursor(&geo, &eff, Some((10, 15)));
            skin.snap();
            skin.update_map(&geo, &eff);
            let mut last_flip: Vec<Option<u32>> = vec![None; (geo.cols * geo.rows) as usize];
            let mut frame = 0u32;
            for col in 11..90u32 {
                skin.set_cursor(&geo, &eff, Some((col, 15)));
                for _ in 0..9 {
                    let before = skin.map().clone();
                    skin.step(&eff, 1.0 / 120.0);
                    skin.update_map(&geo, &eff);
                    frame += 1;
                    for (i, (a, b)) in before.bytes().iter().zip(skin.map().bytes()).enumerate() {
                        if a != b {
                            if let Some(prev) = last_flip[i] {
                                assert!(
                                    frame - prev >= 24,
                                    "cell {i} flipped twice in {} frames",
                                    frame - prev
                                );
                            }
                            last_flip[i] = Some(frame);
                        }
                    }
                    for c in col.saturating_sub(20)..(col + 20).min(100) {
                        assert_eq!(
                            before.get(c, 15),
                            skin.map().get(c, 15),
                            "cell ({c},15) flipped with the cursor at {col}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn reversal_never_overshoots_the_new_target() {
        let (geo, eff) = setup();
        let mut skin = Skin::new();
        skin.set_cursor(&geo, &eff, Some((10, 15)));
        skin.snap();
        skin.set_cursor(&geo, &eff, Some((30, 15)));
        for _ in 0..20 {
            skin.step(&eff, 1.0 / 120.0);
        }
        // Backspace back to column 12 while the lamp still moves right.
        skin.set_cursor(&geo, &eff, Some((12, 15)));
        let target = LampPose::for_cursor(&geo, &eff, 12.0, 15.0).origin[0];
        let mut was_right = skin.light_state(&geo, &eff).a.origin[0] >= target;
        for _ in 0..400 {
            skin.step(&eff, 1.0 / 120.0);
            let x = skin.light_state(&geo, &eff).a.origin[0];
            if was_right {
                assert!(x >= target - 1e-3);
            }
            was_right = was_right && x >= target;
        }
        assert!(!skin.animating());
    }

    /// D245: a cursor move that slides never crossfades, whatever its distance.
    #[test]
    fn slide_never_crossfades_whatever_the_distance() {
        let (geo, eff) = setup();
        for (from, to) in [((0, 0), (99, 29)), ((99, 0), (0, 29)), ((5, 5), (6, 5))] {
            let mut skin = Skin::new();
            skin.set_cursor(&geo, &eff, Some(from));
            skin.snap();
            skin.set_cursor(&geo, &eff, Some(to));
            let mut steps = 0;
            while skin.animating() && steps < 2000 {
                skin.step(&eff, 1.0 / 120.0);
                assert!(skin.light_state(&geo, &eff).mix.abs() < f32::EPSILON);
                steps += 1;
            }
            assert!(steps < 2000, "settles");
            let want = LampPose::for_cursor(&geo, &eff, to.0 as f32, to.1 as f32).origin;
            let got = skin.light_state(&geo, &eff).a.origin;
            assert!((got[0] - want[0]).abs() < 0.5 && (got[1] - want[1]).abs() < 0.5);
        }
    }

    /// D245: a far jump crossfades 150 ms; reduced motion crossfades every move (100 ms).
    #[test]
    fn far_jump_crossfades_and_reduced_motion_always_fades() {
        let (geo, eff) = setup();
        let mut skin = Skin::new();
        skin.set_cursor(&geo, &eff, Some((0, 0)));
        skin.snap();
        skin.move_target(
            &geo,
            &eff,
            LampTarget::Cell { col: 99, row: 29 },
            Transition::Crossfade,
        );
        assert!(skin.light_state(&geo, &eff).mix.abs() < f32::EPSILON);
        skin.step(&eff, 0.05);
        let l = skin.light_state(&geo, &eff);
        assert!(l.mix > 0.0 && l.mix < 1.0);
        skin.step(&eff, 0.2);
        assert!(!skin.animating());

        let rm = Look {
            reduce_motion: true,
            ..Look::default()
        }
        .effective();
        assert!(rm.flicker_amp == 0.0 && !rm.strike);
        // A slide under reduced motion is the 100 ms crossfade too.
        skin.set_cursor(&geo, &rm, Some((50, 29)));
        skin.step(&rm, 0.05);
        assert!(skin.light_state(&geo, &rm).mix > 0.0);
        skin.step(&rm, 0.06);
        assert!(!skin.animating());
        skin.move_target(
            &geo,
            &rm,
            LampTarget::Cell { col: 10, row: 3 },
            Transition::Crossfade,
        );
        skin.step(&rm, 0.05);
        assert!(skin.light_state(&geo, &rm).mix > 0.0);
        skin.step(&rm, 0.06);
        assert!(!skin.animating());
    }

    /// D245: a far jump starts no crossfade when the lamp origin and the reading state do not
    /// change. The bottom model's pose carries the row centre, which changes with every row,
    /// so a vertical-only jump (`clear` in the same column) is such a case.
    #[test]
    fn bottom_model_clear_in_the_same_column_starts_no_crossfade() {
        let (geo, eff) = setup();
        assert_eq!(eff.lamp.model, LampModel::Bottom);
        let mut skin = Skin::new();
        skin.set_cursor(&geo, &eff, Some((10, 20)));
        skin.snap();
        skin.move_target(
            &geo,
            &eff,
            LampTarget::Cell { col: 10, row: 0 },
            Transition::Crossfade,
        );
        for _ in 0..60 {
            skin.step(&eff, 1.0 / 120.0);
            assert!(skin.light_state(&geo, &eff).mix.abs() < f32::EPSILON);
        }
        // Another column: the same far jump does crossfade.
        skin.move_target(
            &geo,
            &eff,
            LampTarget::Cell { col: 40, row: 0 },
            Transition::Crossfade,
        );
        skin.step(&eff, 0.05);
        assert!(skin.light_state(&geo, &eff).mix > 0.0);
    }

    fn stamp(row: u32, offset: usize, alt: bool, serial: u32) -> CursorStamp {
        CursorStamp::new(row, offset, alt, serial)
    }

    /// D245: carriage-return style moves slide: same row to an earlier or later column, down by
    /// any number of rows (also on the alternate screen), up by 1 or 2 rows, the bottom row
    /// while the content scrolls.
    #[test]
    fn cursor_transition_cr_style_moves_slide() {
        let slide = |a: CursorStamp, b: CursorStamp| cursor_transition(&a, &b) == Transition::Sweep;
        let at = |row| stamp(row, 0, false, 7);
        assert!(slide(at(10), at(10)), "CR or typing, same row");
        assert!(slide(at(10), at(11)), "Enter");
        assert!(slide(at(2), at(40)), "down by a long distance");
        assert!(slide(at(10), at(9)), "up by 1");
        assert!(slide(at(10), at(8)), "up by 2");
        assert!(slide(at(29), at(29)), "bottom row while scrolling");
        let alt = |row| stamp(row, 0, true, 7);
        assert!(slide(alt(0), alt(30)), "alternate screen, down 30 rows");
        assert!(slide(alt(5), alt(4)));
    }

    /// D245: ED 2 / RIS, an alternate-screen enter or exit and a move up by more than 2 rows
    /// crossfade.
    #[test]
    fn cursor_transition_far_jumps_crossfade() {
        let fade =
            |a: CursorStamp, b: CursorStamp| cursor_transition(&a, &b) == Transition::Crossfade;
        assert!(fade(stamp(20, 0, false, 7), stamp(0, 0, false, 8)), "ED 2");
        assert!(
            fade(stamp(20, 0, false, 7), stamp(20, 0, false, 9)),
            "ED 2 and back down"
        );
        assert!(
            fade(stamp(5, 0, false, u32::MAX), stamp(5, 0, false, 0)),
            "wrapping counter"
        );
        assert!(
            fade(stamp(5, 0, false, 7), stamp(0, 0, true, 7)),
            "alternate screen enter"
        );
        assert!(
            fade(stamp(0, 0, true, 7), stamp(25, 0, false, 7)),
            "alternate screen exit"
        );
        assert!(
            fade(stamp(10, 0, false, 7), stamp(7, 0, false, 7)),
            "up by 3"
        );
        assert!(
            fade(stamp(20, 0, false, 7), stamp(0, 0, false, 7)),
            "cup to the top"
        );
        assert!(
            !fade(stamp(10, 0, false, 7), stamp(8, 0, false, 7)),
            "up by 2 slides"
        );
    }

    /// D245: scrolling the viewport is not a cursor move; a change of `display_offset` only
    /// suppresses the up rule.
    #[test]
    fn cursor_transition_scrollback_slides() {
        let live = stamp(20, 0, false, 7);
        // Scroll back 3 lines: the cursor is at viewport row 23, the same absolute line.
        let back = stamp(23, 3, false, 7);
        assert_eq!(back.line, live.line);
        assert_eq!(cursor_transition(&live, &back), Transition::Sweep);
        assert_eq!(cursor_transition(&back, &live), Transition::Sweep);
        // The offset changed: the up rule is off even for a large apparent move.
        assert_eq!(
            cursor_transition(&stamp(20, 0, false, 7), &stamp(2, 6, false, 7)),
            Transition::Sweep
        );
        // ED 2 and alternate screen still apply in that frame.
        assert_eq!(
            cursor_transition(&live, &stamp(23, 3, false, 8)),
            Transition::Crossfade
        );
        assert_eq!(
            cursor_transition(&live, &stamp(23, 3, true, 7)),
            Transition::Crossfade
        );
    }

    /// D245: `tput smcup` while scrolled back (the alternate screen at offset 0) crossfades.
    #[test]
    fn cursor_transition_smcup_while_scrolled_back_crossfades() {
        let scrolled = stamp(23, 3, false, 7);
        let alt = stamp(0, 0, true, 7);
        assert_eq!(cursor_transition(&scrolled, &alt), Transition::Crossfade);
        assert_eq!(cursor_transition(&alt, &scrolled), Transition::Crossfade);
    }

    #[test]
    fn point_target_equals_its_cell() {
        let (geo, _) = setup();
        let mut look = Look::default();
        look.lamp.model = LampModel::Fan;
        let eff = look.effective();
        let mut a = Skin::new();
        let mut b = Skin::new();
        a.set_target(&geo, &eff, LampTarget::Cell { col: 30, row: 7 });
        // SPEC 3.3 Carry: the pointer is the bottom-centre of a virtual cursor cell.
        let c = geo.cell_centre(30, 7);
        b.set_target(
            &geo,
            &eff,
            LampTarget::Point {
                x: c[0],
                y: c[1] + 0.5 * geo.cell_h,
            },
        );
        let (la, lb) = (a.light_state(&geo, &eff).a, b.light_state(&geo, &eff).a);
        assert!((la.origin[0] - lb.origin[0]).abs() < 1e-3);
        assert!((la.origin[1] - lb.origin[1]).abs() < 1e-3);
    }

    #[test]
    fn bottom_model_fixture_rests_in_the_padding_and_follows_x_only() {
        let (geo, eff) = setup();
        assert!(
            eff.bottom && eff.floor.abs() < f32::EPSILON,
            "default: no floor (Q17)"
        );
        let mut skin = Skin::new();
        skin.set_cursor(&geo, &eff, Some((30, 7)));
        skin.snap();
        let a = skin.light_state(&geo, &eff).a;
        assert!((a.origin[0] - geo.cell_centre(30, 7)[0]).abs() < 1e-3);
        assert!((a.origin[1] - geo.fixture_y()).abs() < 1e-3);
        assert!(
            a.origin[1] > geo.grid_y + geo.rows as f32 * geo.cell_h,
            "below every row"
        );
        // Typing down the page never moves the fixture vertically; the band follows the row.
        skin.set_cursor(&geo, &eff, Some((30, 20)));
        for _ in 0..120 {
            skin.step(&eff, 1.0 / 120.0);
            let p = skin.light_state(&geo, &eff).a;
            assert!((p.origin[1] - geo.fixture_y()).abs() < 1e-3);
        }
        let p = skin.light_state(&geo, &eff).a;
        assert!((p.row_centre_y - geo.cell_centre(30, 20)[1]).abs() < 0.5);
        assert!(!skin.animating());
        // Column 0 and the last column: clamped so the fixture stays inside the padding.
        let left = LampPose::for_cursor(&geo, &eff, 0.0, 3.0).origin[0];
        assert!(left - geo.fixture_w() * 0.5 >= geo.sheet.x0 + geo.pad - 1e-3);
        let right = LampPose::for_cursor(&geo, &eff, 99.0, 3.0).origin[0];
        assert!(right + geo.fixture_w() * 0.5 <= geo.sheet.x1 - geo.pad + 1e-3);
        // Carry hook: the fixture detaches 1.5 cell heights below the pointer, band off.
        let m = [700.0, 400.0];
        skin.set_target(&geo, &eff, LampTarget::Point { x: m[0], y: m[1] });
        skin.snap();
        let c = skin.light_state(&geo, &eff).a;
        assert!((c.origin[0] - m[0]).abs() < 1e-3);
        assert!((c.origin[1] - (m[1] + 1.5 * geo.cell_h)).abs() < 1e-3);
        assert!(c.row_centre_y < -1e5);
        // Release: back to the bottom-edge anchor.
        skin.set_cursor(&geo, &eff, Some((30, 20)));
        skin.snap();
        assert!((skin.light_state(&geo, &eff).a.origin[1] - geo.fixture_y()).abs() < 1e-3);
    }

    /// T-LAMP (skin part): the carried lamp follows the pointer without crossfades, the return
    /// to the cursor is a sweep even across the window (never a jump or crossfade), the grab
    /// follows the 40% rule, and reduced motion turns grab and return into the 100 ms
    /// crossfade while the carried lamp sits at the pointer.
    #[test]
    fn carry_grab_follow_and_eased_return() {
        let (geo, eff) = setup();
        let mut skin = Skin::new();
        skin.set_cursor(&geo, &eff, Some((2, 2)));
        skin.snap();
        let home = skin.light_state(&geo, &eff).a.origin;
        // Grab far away: crossfade (40% rule applies to the grab).
        let far = [geo.window_w as f32 - 20.0, 30.0];
        skin.move_target(
            &geo,
            &eff,
            LampTarget::Point {
                x: far[0],
                y: far[1],
            },
            Transition::Auto,
        );
        assert!(skin.light_state(&geo, &eff).mix.abs() < f32::EPSILON);
        skin.step(&eff, 0.05);
        assert!(skin.light_state(&geo, &eff).mix > 0.0, "grab crossfades");
        skin.step(&eff, 0.3);
        // Pointer motion: eased, no crossfade even for a long move.
        skin.move_target(
            &geo,
            &eff,
            LampTarget::Point { x: 40.0, y: 40.0 },
            Transition::Follow,
        );
        skin.step(&eff, 1.0 / 120.0);
        let l = skin.light_state(&geo, &eff);
        assert!(l.mix.abs() < f32::EPSILON, "no crossfade while carried");
        for _ in 0..240 {
            skin.step(&eff, 1.0 / 120.0);
        }
        // Return across the window: a sweep, every frame a small continuous step.
        skin.move_target(
            &geo,
            &eff,
            LampTarget::Cell { col: 2, row: 2 },
            Transition::Sweep,
        );
        let mut last = skin.light_state(&geo, &eff).a.origin;
        let mut steps = 0;
        while skin.animating() && steps < 2000 {
            skin.step(&eff, 1.0 / 120.0);
            let l = skin.light_state(&geo, &eff);
            assert!(l.mix.abs() < f32::EPSILON, "the return never crossfades");
            let p = l.a.origin;
            assert!(
                (p[0] - last[0]).hypot(p[1] - last[1]) < geo.window_w as f32 * 0.2,
                "no jump"
            );
            last = p;
            steps += 1;
        }
        assert!(steps > 5, "eased over several frames");
        let back = skin.light_state(&geo, &eff).a.origin;
        assert!((back[0] - home[0]).abs() < 0.5 && (back[1] - home[1]).abs() < 0.5);
        // Reduced motion: grab and return crossfade (100 ms); motion sits at the pointer.
        let rm = Look {
            reduce_motion: true,
            ..Look::default()
        }
        .effective();
        skin.move_target(
            &geo,
            &rm,
            LampTarget::Point { x: 300.0, y: 200.0 },
            Transition::Auto,
        );
        skin.step(&rm, 0.02);
        assert!(skin.light_state(&geo, &rm).mix > 0.0);
        skin.step(&rm, 0.2);
        skin.move_target(
            &geo,
            &rm,
            LampTarget::Point { x: 500.0, y: 260.0 },
            Transition::Follow,
        );
        skin.step(&rm, 1.0 / 120.0);
        let p = skin.light_state(&geo, &rm).a.origin;
        assert!((p[0] - 500.0).abs() < 1e-3, "at the pointer at once");
        skin.move_target(
            &geo,
            &rm,
            LampTarget::Cell { col: 2, row: 2 },
            Transition::Sweep,
        );
        skin.step(&rm, 0.02);
        assert!(
            skin.light_state(&geo, &rm).mix > 0.0,
            "reduced-motion return crossfades"
        );
    }

    #[test]
    fn async_map_job_equals_the_synchronous_update_and_drops_stale_results() {
        let (geo, eff) = setup();
        let mut a = Skin::new();
        let mut b = Skin::new();
        for s in [&mut a, &mut b] {
            s.set_layout(&geo, &eff);
            s.set_cursor(&geo, &eff, Some((20, 10)));
            s.snap();
        }
        a.update_map(&geo, &eff);
        let job = b.take_map_job(&geo, &eff).unwrap();
        assert!(b.take_map_job(&geo, &eff).is_none(), "one job at a time");
        assert!(b.finish_map_job(job.run()));
        assert_eq!(a.map(), b.map());
        assert!(!b.map_pending(&geo, &eff));
        // A scroll while the job runs: its result is dropped and the map stays due.
        b.set_cursor(&geo, &eff, Some((60, 10)));
        b.snap();
        let job = b.take_map_job(&geo, &eff).unwrap();
        b.sync_lines(
            &(0..geo.rows)
                .map(|r| u64::from(r) + 100)
                .collect::<Vec<_>>(),
        );
        assert!(!b.finish_map_job(job.run()));
        assert!(b.map_pending(&geo, &eff));
    }

    /// Regression (M2 review): a stale result arriving while idle (flicker off, nothing to
    /// draw) used to leave the map due with no job running until the next input.
    #[test]
    fn stale_result_while_idle_is_recomputed_without_input() {
        let (geo, eff) = setup();
        let eff = EffectiveLook {
            flicker_amp: 0.0,
            ..eff
        };
        let mut s = Skin::new();
        s.set_layout(&geo, &eff);
        s.set_cursor(&geo, &eff, Some((40, 12)));
        s.snap();
        let job = s.map_job_after_redraw(&geo, &eff, true).unwrap();
        // Output scrolls while the job runs: its result is stale.
        s.sync_lines(&(0..geo.rows).map(|r| u64::from(r) + 7).collect::<Vec<_>>());
        // MapReady wakes a redraw that draws nothing (no content change, no animation).
        assert!(!s.finish_map_job(job.run()));
        assert!(!s.animating() && !s.flickering(&eff));
        let job = s
            .map_job_after_redraw(&geo, &eff, false)
            .expect("idle redraw resubmits the dropped map");
        assert!(s.finish_map_job(job.run()));
        assert!(!s.map_pending(&geo, &eff));
        assert!(s.map_job_after_redraw(&geo, &eff, false).is_none());
    }

    #[test]
    fn settles_and_then_stops_animating() {
        let (geo, eff) = setup();
        let mut skin = Skin::new();
        skin.set_cursor(&geo, &eff, Some((10, 15)));
        skin.snap();
        assert!(!skin.animating());
        skin.set_cursor(&geo, &eff, Some((11, 15)));
        assert!(skin.animating());
        let mut frames = 0;
        while skin.animating() && frames < 10_000 {
            skin.step(&eff, 1.0 / 120.0);
            frames += 1;
        }
        assert!(frames < 200, "settled after {frames} frames");
    }

    #[test]
    fn focus_dim_and_reading_ease() {
        let (geo, eff) = setup();
        let mut skin = Skin::new();
        skin.set_cursor(&geo, &eff, Some((10, 15)));
        skin.snap();
        skin.set_focused(false);
        skin.step(&eff, 0.1);
        assert!(skin.dim() < 1.0 && skin.dim() > BLUR_DIM);
        skin.step(&eff, 0.2);
        assert!((skin.dim() - BLUR_DIM).abs() < 1e-6);
        assert!(!skin.flickering(&eff));
        skin.set_reading(true);
        skin.step(&eff, 0.25);
        assert!((skin.light_state(&geo, &eff).mix - 1.0).abs() < 1e-6);
    }

    #[test]
    fn strikes_fade_in_over_60_ms() {
        let (geo, eff) = setup();
        let mut skin = Skin::new();
        for c in 0..40 {
            skin.strike(&eff, c, 0);
        }
        let f = skin.frame(&geo, &eff, false, None);
        assert_eq!(f.strikes.len(), MAX_STRIKES);
        skin.step(&eff, 0.03);
        let f = skin.frame(&geo, &eff, false, None);
        assert!((f.strikes.get(0)[2] - 0.8).abs() < 0.01);
        skin.step(&eff, 0.04);
        assert!(!skin.animating());
        let plain = Look {
            plain: true,
            ..Look::default()
        }
        .effective();
        skin.strike(&plain, 1, 1);
        assert!(!skin.animating());
    }

    #[test]
    fn follow_settle_times_per_reading() {
        // D10: time to come within 5% and within SETTLE_PX of a one-column step for
        // follow_ms = 120 read as tau (current) and as omega = 2 / tau.
        let (geo, eff) = setup();
        for (name, follow) in [("tau = 120 ms", 120.0), ("omega = 2/tau (60 ms)", 60.0)] {
            let mut f = Follower::new([0.0, 0.0]);
            let step = geo.cell_w;
            let (mut t95, mut tsettle, mut t) = (None, None, 0.0);
            while t < 3.0 {
                f.step([step, 0.0], 1.0 / 120.0, follow);
                t += 1.0 / 120.0;
                if t95.is_none() && f.pos[0] >= 0.95 * step {
                    t95 = Some(t);
                }
                if f.settled([step, 0.0]) {
                    tsettle = Some(t);
                    break;
                }
            }
            println!("{name}: 95% after {t95:?} s, settled after {tsettle:?} s");
            assert!(tsettle.is_some());
        }
        let _ = eff;
    }
}
