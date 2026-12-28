//! Break in a window (`docs/specs/break-glass.md`): the start, the input, the frames and the help
//! line. The motion is [`crate::glass`], the drawing `inkterm_render::glass`.

use super::Win;
use crate::glass::Pane;
use inkterm_render::chrome::Metrics;
use inkterm_render::glass::{Frame, Mesh};
use inkterm_render::model::look::LampModel;
use inkterm_render::window::Chrome;
use std::sync::Arc;
use std::time::Instant;
use winit::window::CursorIcon;

/// What the pieces were cut for: the window (px) and its scale.
type Shape = (u32, u32, u32);

/// A break of the window.
#[derive(Debug)]
struct Broken {
    pane: Pane,
    mesh: Arc<Mesh>,
    shape: Shape,
    /// When it was last stepped.
    at: Option<Instant>,
}

/// The window's side of a break; empty while the window is whole.
#[derive(Debug, Default)]
pub(crate) struct GlassWin(Option<Broken>);

impl GlassWin {
    /// The window is broken and the keys and the mouse are the game's.
    pub(crate) fn playing(&self) -> bool {
        self.0.as_ref().is_some_and(|b| !b.pane.repairing())
    }

    /// The window is not whole, or on its way back.
    pub(crate) fn broken(&self) -> bool {
        self.0.is_some()
    }

    /// For the hidden window's report: the state, and whether something moves.
    #[cfg(feature = "e2e-hooks")]
    pub(crate) fn report(&self) -> &'static str {
        match &self.0 {
            None => "whole",
            Some(b) if b.pane.repairing() => "repairing",
            Some(b) if b.pane.moving() => "falling",
            Some(_) => "still",
        }
    }
}

impl Win {
    fn glass_shape(&self) -> Shape {
        let geo = &self.panes.active().geo;
        (geo.window_w, geo.window_h, geo.scale.to_bits())
    }

    /// "Break" was picked at `p` (window pt): the carry ends, the lamp goes back to the cursor, the
    /// visitor leaves and the window cracks there.
    pub(super) fn glass_start(&mut self, p: [f32; 2]) {
        let pn = self.panes.active_id();
        self.panes.at_mut(pn).pane.carry.end();
        self.return_lamp(pn);
        self.game.withdraw();
        self.wan_end(Instant::now());
        let geo = &self.panes.active().geo;
        let s = geo.scale.max(0.5);
        let size = [geo.window_w as f32 / s, geo.window_h as f32 / s];
        let seed = super::weather::seed_of_now() as u32;
        tracing::debug!(seed, ?size, ?p, "the window breaks");
        let pane = Pane::new(size, p, seed);
        self.glass.0 = Some(Broken {
            mesh: Arc::new(pane.mesh()),
            pane,
            shape: self.glass_shape(),
            at: None,
        });
        self.set_region_icon(Some(CursorIcon::Default));
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Esc: the keys are the terminal's again, the pieces fly home.
    pub(crate) fn glass_exit(&mut self) {
        if !self.glass.playing() {
            return;
        }
        if let Some(b) = &mut self.glass.0 {
            b.pane.repair();
            b.at = None;
        }
        self.set_region_icon(None);
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// The window is whole at once.
    fn glass_drop(&mut self) {
        if self.glass.playing() {
            self.set_region_icon(None);
        }
        self.glass.0 = None;
        self.renderer.set_glass(None);
        self.wan_resume();
        self.force_frame = true;
    }

    /// The next frame of a break, on the weather's 1/60 s grid; none once everything lies still.
    pub(crate) fn glass_deadline(&self) -> Option<Instant> {
        let b = self.glass.0.as_ref()?;
        b.pane
            .moving()
            .then(|| super::frame::weather_tick(self.sky_epoch, b.at))
    }

    /// One frame of a break. Returns whether a frame has to be drawn.
    pub(crate) fn glass_frame(&mut self, now: Instant) -> bool {
        let shape = self.glass_shape();
        let lamp = !self.look.plain && self.eff().lamp.model == LampModel::Bottom;
        let Some(b) = &mut self.glass.0 else {
            return false;
        };
        let moving = b.pane.moving();
        if moving {
            let dt =
                b.at.map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32());
            b.at = Some(now);
            b.pane.step(dt);
        }
        if b.shape != shape || !lamp || b.pane.done() {
            self.glass_drop();
            return true;
        }
        if moving {
            let size = b.pane.size();
            self.renderer.set_glass(Some(Frame {
                mesh: Arc::clone(&b.mesh),
                poses: b.pane.poses(),
                dust: b.pane.dust(),
                size,
                hit: b.pane.hit(),
                front: b.pane.front(),
                shake: b.pane.shake(),
                unit: shape.0 as f32 / f32::from_bits(shape.2).max(0.5) / size[0],
            }));
        }
        moving
    }

    /// The help, on top of the glass; everything before it in the chrome breaks with the window.
    pub(crate) fn glass_chrome(&self, ch: &mut Chrome, m: &Metrics) {
        let Some(b) = &self.glass.0 else {
            return;
        };
        ch.over();
        let help = b.pane.help();
        if help > 0.0
            && let Some(area) = self.game_area()
        {
            let x = f32::midpoint(area.x0, area.x1) * m.scale;
            let y = (area.y0 + crate::game::START_TOP) * m.scale;
            super::game::label(ch, m, x, y, "Esc: repair", help);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unit_is_the_same_for_the_pieces_and_the_picture() {
        let size = [1500.0, 900.0];
        let pane = Pane::new(size, [10.0, 10.0], 1);
        assert!((size[0] / pane.size()[0] - crate::glass::unit(size)).abs() < 1e-3);
    }

    #[test]
    fn a_whole_window_has_no_break() {
        let g = GlassWin::default();
        assert!(!g.playing() && !g.broken());
    }
}
