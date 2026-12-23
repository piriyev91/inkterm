//! The window's side of the pointing lamp (docs/specs/lamp-points.md): which session, where its
//! row is, and the beam the renderer gets. The motion itself is `crate::point`.

use super::Win;
use crate::layout::tree::PaneId;
use crate::point::{self, Point};
use inkterm_render::model::lamp::Beam;
use inkterm_render::model::look::LampModel;
use inkterm_workspace::config::Presentation;
use inkterm_workspace::{PaneRef, RowTarget};
use std::cell::Cell;
use std::time::{Duration, Instant};

/// The pointing lamp of one window.
#[derive(Debug, Default)]
pub(crate) struct Pointing {
    motion: Point,
    /// The session that waits the longest, without the focused pane, and since when.
    to: Option<(PaneRef, Duration)>,
    /// The last frame of the motion; `None` at rest.
    frame: Option<Instant>,
    /// The last key or paste.
    typed: Cell<Option<Instant>>,
}

/// How long a session waits first; the hidden tests and captures shorten it.
fn wait_s() -> f64 {
    #[cfg(feature = "e2e-hooks")]
    {
        static WAIT: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
        *WAIT.get_or_init(|| {
            std::env::var("INKTERM_POINT_AFTER_MS")
                .ok()
                .and_then(|v| v.parse::<f64>().ok())
                .map_or(point::WAIT_S, |ms| ms / 1000.0)
        })
    }
    #[cfg(not(feature = "e2e-hooks"))]
    point::WAIT_S
}

impl Win {
    fn point_seconds(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.started).as_secs_f64()
    }

    /// After every batch of events: whom the lamp would point to.
    pub(crate) fn point_refresh(&mut self) {
        let config = self.sidebar_config_here();
        self.pointing.to = config
            .lamp_points
            .then(|| {
                self.model
                    .sidebar
                    .longest_waiting(self.focused_pane_ref())
                    .map(|(pane, since)| (pane, since.unwrap_or_default()))
            })
            .flatten();
    }

    /// Something was typed: the lamp goes back and stays for a while.
    pub(crate) fn point_typed(&self) {
        self.pointing.typed.set(Some(Instant::now()));
    }

    /// The lamp is the window's own and may lean.
    fn point_free(&self) -> bool {
        self.look.lamp.model == LampModel::Bottom
            && !self.look.plain
            && !self.look.reduce_motion
            && self.model.sidebar_presentation() == Presentation::Expanded
            && self.game.beam().is_none()
            && !self.game.owns_lamp()
            && !self.panes.active().pane.carry.held()
    }

    /// The next frame of the motion, or the time the lamp starts to point.
    pub(crate) fn point_deadline(&self) -> Option<Instant> {
        let p = &self.pointing;
        if p.motion.active() {
            return Some(super::frame::weather_tick(self.sky_epoch, p.frame));
        }
        let (_, since) = p.to?;
        self.point_free()
            .then(|| self.started + Duration::from_secs_f64(self.point_due(since)))
    }

    fn point_due(&self, since: Duration) -> f64 {
        let typed = self.pointing.typed.get().map(|t| self.point_seconds(t));
        self.pointing
            .motion
            .due(since.as_secs_f64(), typed, wait_s())
    }

    /// The turn from the lamp's own tilt that faces the row of `pane`: its own row, its tab's or
    /// its workspace's, whichever is in view. `None` when the lamp cannot point there: it is off
    /// or lifted (reading), or no row is in view.
    fn point_turn(&self, pane: PaneRef) -> Option<f32> {
        let eff = self.eff();
        let light = self.window_light();
        if !eff.lamp_on || light.a.reading || light.b.reading {
            return None;
        }
        let row = self.sidebar_paint.row_rect(&self.point_rows(pane))?;
        let o = if light.mix < 0.5 {
            light.a.origin
        } else {
            light.b.origin
        };
        let s = self.panes.active().geo.scale.max(0.5);
        let to = [(row.x + row.w / 2.0) as f32, (row.y + row.h / 2.0) as f32];
        Some(point::aim([o[0] / s, o[1] / s], to) - eff.lamp.tilt_deg().to_radians())
    }

    /// The rows that stand for `pane`, the nearest first.
    fn point_rows(&self, pane: PaneRef) -> Vec<RowTarget> {
        let spaces = self.model.sidebar.workspaces();
        let tab = spaces.tab_of_pane(pane);
        let space = tab.and_then(|t| spaces.space_of_tab(t));
        [
            Some(RowTarget::Pane(pane)),
            tab.map(RowTarget::Tab),
            space.map(RowTarget::Space),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// One frame step. True when a frame must be rendered.
    pub(crate) fn step_point(&mut self, now: Instant) -> bool {
        let t = self.point_seconds(now);
        let to = self.pointing.to.filter(|_| self.point_free());
        if !self.pointing.motion.active() {
            let Some((pane, since)) = to else {
                return false;
            };
            if t < self.point_due(since) {
                return false;
            }
            if self.point_turn(pane).is_none() || !self.panes.has(PaneId(pane.get())) {
                self.pointing.motion.later(t);
                return false;
            }
            tracing::debug!(pane = pane.get(), "the lamp points to a waiting session");
            self.pointing.motion.start(pane, t);
        }
        let mut turn = 0.0;
        if let Some((pane, start)) = self.pointing.motion.target() {
            let typed = self.pointing.typed.get();
            let same = to.is_some_and(|(p, _)| p == pane)
                && typed.is_none_or(|k| self.point_seconds(k) < start);
            match self.point_turn(pane).filter(|_| same) {
                Some(a) => turn = a,
                None => self.pointing.motion.stop(),
            }
        }
        self.pointing.motion.step(t, turn);
        self.pointing.frame = self.pointing.motion.active().then_some(now);
        true
    }

    /// The leaning lamp for the renderer; `None` at rest.
    pub(crate) fn point_beam(&self) -> Option<Beam> {
        let m = &self.pointing.motion;
        m.active().then(|| Beam {
            mix: m.cone(),
            half_angle: point::HALF_ANGLE_DEG.to_radians(),
            edge: None,
            turn: 1.0,
            tilt: self.look.lamp.tilt_deg().to_radians() + m.turn(),
            fixture: m.turn() * point::FIXTURE_TURN,
        })
    }

    /// The rows that may glow and how much.
    pub(crate) fn point_glow(&self) -> Option<(Vec<RowTarget>, f32)> {
        let (pane, glow) = self.pointing.motion.glow()?;
        Some((self.point_rows(pane), glow))
    }
}
