//! Prototype state: look settings, cursor, lamp follow / crossfade / reading-mode easing and
//! the ink-state map. Shared by the window and the headless paths.

use inkterm_render::gpu::FrameParams;
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::ink::InkStateMap;
use inkterm_render::model::lamp::{
    CROSSFADE_JUMP, CROSSFADE_S, Follower, LampField, LampPose, LightState, READING_EASE_S,
    flicker_noise,
};
use inkterm_render::model::look::{InkStyle, Look, Preset, ThemeKind};
use inkterm_render::scene::{CursorShape, Screen};

use crate::sample;

pub struct Proto {
    pub look: Look,
    pub font_idx: usize,
    pub screen: Screen,
    pub cursor: (u32, u32),
    pub follower: Option<Follower>,
    /// Crossfade after a long jump: (from pose, elapsed seconds).
    pub xfade: Option<(LampPose, f32)>,
    pub reading: bool,
    /// Reading-mode blend 0..1, eased over 200 ms.
    pub reading_t: f32,
    pub map: InkStateMap,
    pub time: f32,
    pub dither: bool,
    /// Replaces the first sample line (font comparison).
    pub title: Option<String>,
    pub preset: Preset,
}

impl Proto {
    pub fn new() -> Self {
        Self {
            look: Look::default(),
            font_idx: 0,
            screen: Screen::new(1, 1),
            cursor: (0, 0),
            follower: None,
            xfade: None,
            reading: false,
            reading_t: 0.0,
            map: InkStateMap::new(1, 1),
            time: 0.0,
            dither: true,
            title: None,
            preset: Preset::Spec,
        }
    }

    /// Rebuilds the sample screen for a grid size; keeps the cursor if it still fits.
    pub fn layout(&mut self, geo: &Geometry, keep_cursor: bool) {
        let screen = sample::build(geo.cols, geo.rows, self.title.as_deref());
        let default_cursor = (screen.cursor.col, screen.cursor.row);
        self.screen = screen;
        if !keep_cursor || self.cursor.0 >= geo.cols || self.cursor.1 >= geo.rows {
            self.cursor = default_cursor;
        }
        self.apply_cursor();
        self.map.resize(geo.cols, geo.rows);
    }

    pub fn apply_cursor(&mut self) {
        self.screen.cursor.col = self.cursor.0;
        self.screen.cursor.row = self.cursor.1;
        self.screen.cursor.shape = CursorShape::Guide;
    }

    fn target_pose(&self, geo: &Geometry) -> LampPose {
        let eff = self.look.effective();
        LampPose::for_cursor(geo, &eff, self.cursor.0 as f32, self.cursor.1 as f32)
    }

    fn eased_pose(&self, geo: &Geometry) -> LampPose {
        let target = self.target_pose(geo);
        let Some(f) = self.follower else {
            return target;
        };
        let drop = self.look.effective().lamp.drop;
        LampPose {
            origin: f.pos,
            row_centre_y: f.pos[1] - (drop + 0.5) * geo.cell_h,
            reading: false,
        }
    }

    /// Moves the cursor; a jump longer than 40% of the window diagonal crossfades.
    pub fn move_cursor(&mut self, geo: &Geometry, col: u32, row: u32) {
        let before = self.eased_pose(geo);
        self.cursor = (col.min(geo.cols - 1), row.min(geo.rows - 1));
        self.apply_cursor();
        let after = self.target_pose(geo);
        let diag = (geo.window_w as f32).hypot(geo.window_h as f32);
        let jump = (after.origin[0] - before.origin[0]).hypot(after.origin[1] - before.origin[1]);
        if jump > CROSSFADE_JUMP * diag {
            self.xfade = Some((before, 0.0));
            self.follower = Some(Follower::new(after.origin));
        }
    }

    /// Snaps the lamp to the cursor (no easing), for still images.
    pub fn snap(&mut self, geo: &Geometry) {
        self.follower = Some(Follower::new(self.target_pose(geo).origin));
        self.xfade = None;
        self.reading_t = if self.reading { 1.0 } else { 0.0 };
    }

    /// Advances animations by `dt` seconds. Returns true while something is still moving.
    pub fn step(&mut self, geo: &Geometry, dt: f32) -> bool {
        self.time += dt;
        let target = self.target_pose(geo);
        let eff = self.look.effective();
        let f = self
            .follower
            .get_or_insert_with(|| Follower::new(target.origin));
        f.step(target.origin, dt, eff.lamp.follow_ms);
        let mut moving = !f.settled(target.origin);
        if let Some((_, t)) = &mut self.xfade {
            *t += dt;
            if *t >= CROSSFADE_S {
                self.xfade = None;
            } else {
                moving = true;
            }
        }
        let goal = if self.reading { 1.0 } else { 0.0 };
        if (self.reading_t - goal).abs() > 1e-4 {
            let step = dt / READING_EASE_S;
            self.reading_t = if goal > self.reading_t {
                (self.reading_t + step).min(1.0)
            } else {
                (self.reading_t - step).max(0.0)
            };
            moving = true;
        }
        moving
    }

    pub fn light_state(&self, geo: &Geometry) -> LightState {
        let eased = self.eased_pose(geo);
        if self.reading_t > 0.0 {
            return LightState {
                a: eased,
                b: LampPose::reading(geo),
                mix: smooth(self.reading_t),
            };
        }
        if let Some((from, t)) = self.xfade {
            return LightState {
                a: from,
                b: eased,
                mix: smooth(t / CROSSFADE_S),
            };
        }
        LightState::single(eased)
    }

    /// Updates the ink-state map for the current light; true when it changed.
    pub fn update_map(&mut self, geo: &Geometry) -> bool {
        let eff = self.look.effective();
        let field = LampField::new(geo, &eff);
        let light = self.light_state(geo);
        self.map.update(geo, &eff, &field, &light)
    }

    pub fn frame(&self, geo: &Geometry, flicker: bool) -> FrameParams {
        let eff = self.look.effective();
        let amp = if flicker { eff.flicker_amp } else { 0.0 };
        FrameParams {
            geo: *geo,
            eff,
            light: self.light_state(geo),
            flicker: 1.0 + amp * flicker_noise(self.time),
            dim: 1.0,
            time: self.time,
            dither: self.dither,
            guide_dots: self.screen.cursor.visible.then_some(self.cursor),
            strikes: inkterm_render::gpu::Strikes::default(),
        }
    }

    /// Full current parameter set (printed on every change).
    pub fn describe(&self, font: &str) -> String {
        let l = &self.look;
        let eff = l.effective();
        let p = &l.lamp;
        format!(
            "preset={} font={font} theme={} style={} plain={} lamp={} flicker={} reading={} cursor={},{}\n  \
             coverage={:.2} brightness={:.2} warmth={:.2} ambient={:.3} drop={:.2} half_angle={:.0} edge={:.0} \
             core_radius={:.2} band_height={:.2} spill={:.3} below_ratio={:.2} tail={:.2} flicker={:.3} \
             follow_ms={:.0} vignette={:.2}",
            self.preset.name(),
            l.theme.name(),
            eff.style.name(),
            l.plain,
            if eff.lamp_on { "on" } else { "off" },
            if eff.flicker_amp > 0.0 { "on" } else { "off" },
            self.reading,
            self.cursor.0,
            self.cursor.1,
            p.coverage,
            p.brightness,
            p.warmth,
            p.ambient,
            p.drop,
            p.half_angle,
            p.edge,
            p.core_radius,
            p.band_height,
            p.spill,
            p.below_ratio,
            p.tail,
            p.flicker,
            p.follow_ms,
            eff.vignette,
        )
    }

    /// The tunable parameters as a config snippet (SPEC 7 keys).
    pub fn to_toml(&self, font: &str) -> String {
        let l = &self.look;
        let p = &l.lamp;
        let vignette = l.vignette.unwrap_or(match l.theme {
            ThemeKind::Lamp => l.lamp_theme_vignette,
            ThemeKind::Daylight => ThemeKind::Daylight.theme().vignette,
        });
        format!(
            "# Inkterm look parameters (M0 prototype, preset \"{}\")\n\
             [appearance]\ntheme = \"{}\"\nplain = {}\nvignette = {vignette:.2}\n\n\
             [lamp]\nenabled = {}\ncoverage = {:.2}\nbrightness = {:.2}\nwarmth = {:.2}\nambient = {:.3}\n\
             drop = {:.2}\nhalf_angle = {:.0}\nedge = {:.0}\ncore_radius = {:.2}\nband_height = {:.2}\n\
             spill = {:.3}\nbelow_ratio = {:.2}\ntail = {:.2}\nflicker = {:.3}\nfollow_ms = {:.0}\n\
             reading_mode = {}\n\n[ink]\nstyle = \"{}\"\n\n[font]\nfamily = \"{font}\"\n",
            self.preset.name(),
            l.theme.name(),
            l.plain,
            l.lamp_enabled
                .unwrap_or(l.theme.theme().lamp_enabled_default),
            p.coverage,
            p.brightness,
            p.warmth,
            p.ambient,
            p.drop,
            p.half_angle,
            p.edge,
            p.core_radius,
            p.band_height,
            p.spill,
            p.below_ratio,
            p.tail,
            p.flicker,
            p.follow_ms,
            p.reading_mode,
            l.style.name(),
        )
    }

    pub fn set_preset(&mut self, preset: Preset) {
        self.preset = preset;
        self.look.apply_preset(preset);
    }

    pub fn adjust_vignette(&mut self, delta: f32) {
        let v = self.look.effective().vignette;
        self.look.vignette = Some((v + delta).clamp(0.0, 1.0));
    }

    pub fn set_style(&mut self, s: InkStyle) {
        self.look.style = s;
    }

    pub fn toggle_theme(&mut self) {
        self.look.theme = match self.look.theme {
            ThemeKind::Lamp => ThemeKind::Daylight,
            ThemeKind::Daylight => ThemeKind::Lamp,
        };
        self.look.lamp_enabled = None;
    }

    pub fn toggle_lamp(&mut self) {
        let on = self.look.effective().lamp_on;
        self.look.lamp_enabled = Some(!on);
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
