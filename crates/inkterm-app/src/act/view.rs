//! View actions: zoom, fullscreen, theme and the lamp / cursor look switches.

use crate::shortcuts::{self, LampStep};
use crate::win::{Win, lamp_params};
use inkterm_render::model::look::{LampCandidate, LampModel, ThemeKind};
use std::time::Instant;
use winit::window::Fullscreen;

/// Font zoom step and range (SPEC 3.7: 1 pt steps).
const ZOOM_STEP: f32 = 1.0;
const ZOOM_RANGE: (f32, f32) = (4.0, 96.0);

impl Win {
    /// Cmd+L: lamp on / off.
    pub(crate) fn toggle_lamp(&mut self) {
        let notice = shortcuts::toggle_lamp(&mut self.look);
        self.apply_look();
        self.show_notice(self.panes.active_id(), notice);
    }

    /// Cmd+Shift+L: lamp / daylight theme (the lamp switch returns to the theme default).
    pub(crate) fn toggle_theme(&mut self) {
        self.look.theme = match self.look.theme {
            ThemeKind::Lamp => ThemeKind::Daylight,
            ThemeKind::Daylight => ThemeKind::Lamp,
        };
        self.look.lamp_enabled = None;
        self.apply_look();
        self.show_notice(
            self.panes.active_id(),
            match self.look.theme {
                ThemeKind::Daylight => " daylight theme (Cmd+Shift+L: lamp theme) ",
                ThemeKind::Lamp => " lamp theme ",
            },
        );
    }

    /// Cmd+Option+Shift+1 / 2 / 9 / 0: lamp cone candidate a / b / spec / default (D52,
    /// temporary).
    pub(crate) fn set_lamp_candidate(&mut self, candidate: LampCandidate) {
        match lamp_params(self.base_lamp, candidate, &self.lamp_set) {
            Ok(lamp) => {
                self.lamp_candidate = candidate;
                self.look.lamp = lamp;
                tracing::info!(
                    candidate = candidate.name(),
                    half_angle = lamp.half_angle,
                    band_height = lamp.band_height,
                    "lamp candidate"
                );
                self.apply_look();
            }
            Err(e) => tracing::warn!("lamp candidate: {e}"),
        }
    }

    /// Cmd+Option+Shift+M: lamp model bottom / fan (temporary comparison shortcut).
    pub(crate) fn cycle_lamp_model(&mut self) {
        self.look.lamp.model = match self.look.lamp.model {
            LampModel::Bottom => LampModel::Fan,
            LampModel::Fan => LampModel::Bottom,
        };
        self.base_lamp.model = self.look.lamp.model;
        self.apply_look();
        // The pose and the cursor shape depend on the model.
        let eff = self.eff();
        self.each_skin(|s, g| s.set_layout(g, &eff));
        self.set_drawn_cursor(self.panes.active_id());
        tracing::info!(model = self.look.lamp.model.name(), "lamp model");
    }

    /// Cmd+Option+Shift+G: bottom gates mock / midway / strict (temporary).
    pub(crate) fn cycle_bottom_gates(&mut self) {
        self.look.lamp.bottom.gates = self.look.lamp.bottom.gates.next();
        self.base_lamp.bottom.gates = self.look.lamp.bottom.gates;
        self.apply_look();
        tracing::info!(
            gates = self.look.lamp.bottom.gates.name(),
            floor = self.eff().floor,
            "bottom gates"
        );
    }

    /// Cmd+Option+Shift+B: cursor blink on / off (temporary).
    pub(crate) fn toggle_blink(&mut self) {
        let mut cfg = self.panes.active().pane.blink.config();
        cfg.enabled = !cfg.enabled;
        self.panes
            .active_mut()
            .pane
            .blink
            .set_config(cfg, Instant::now());
        self.set_drawn_cursor(self.panes.active_id());
        self.window.request_redraw();
        tracing::info!(blink = cfg.enabled, "cursor blink");
    }

    /// Cmd+Option+Shift+S: soft lamp on / off (D55, temporary).
    pub(crate) fn toggle_soft_lamp(&mut self) {
        self.base_lamp.soft = !self.base_lamp.soft;
        self.set_lamp_candidate(self.lamp_candidate);
    }

    /// Cmd+Shift+B: the quick bar (SPEC 3.9) on / off in this window.
    pub(crate) fn toggle_quick_bar(&mut self) {
        self.overlays.quick = !self.overlays.quick;
        self.overlays.quick_hover = None;
        self.redraw_overlays();
    }

    /// Cmd+Shift+P: plain mode; the underlying settings are kept and restored on exit.
    pub(crate) fn toggle_plain(&mut self) {
        self.look.plain = !self.look.plain;
        self.apply_look();
        self.show_notice(
            self.panes.active_id(),
            if self.look.plain {
                " plain mode on (Cmd+Shift+P or Cmd+L: back to the lamp) "
            } else {
                " plain mode off "
            },
        );
    }

    /// Cmd+= / Cmd+- (WIN-7): one step of the font size.
    pub(crate) fn zoom_step(&mut self, direction: f32) {
        self.zoom(Some(ZOOM_STEP * direction));
    }

    /// Cmd+= / Cmd+- / Cmd+0 (WIN-7): `None` returns to the configured size.
    pub(crate) fn zoom(&mut self, delta: Option<f32>) {
        let size = delta
            .map_or(self.base_font_size, |d| self.font_size + d)
            .clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
        if (size - self.font_size).abs() < f32::EPSILON {
            return;
        }
        self.font_size = size;
        let scale = self.window.scale_factor() as f32;
        self.scale_changed(scale);
        tracing::info!(size, "font size");
    }

    /// Cmd+Ctrl+F: native fullscreen (WIN-8).
    pub(crate) fn toggle_fullscreen(&self) {
        let full = self.window.fullscreen().is_some();
        self.window
            .set_fullscreen((!full).then_some(Fullscreen::Borderless(None)));
    }

    /// `narrow_light` / `widen_light` / `tilt_light_*` (D70): live bottom-model half angle and tilt.
    /// The new value also becomes the base the candidate / soft shortcuts re-apply, and the
    /// matching command-line override is dropped so it does not undo the step later.
    pub(crate) fn step_lamp(&mut self, action: LampStep) {
        let notice = shortcuts::step_lamp(&mut self.look, action);
        let (name, value) = match action {
            LampStep::Tilt(_) => ("bottom.tilt", self.look.lamp.bottom.tilt),
            LampStep::HalfAngle(_) => ("bottom.half_angle", self.look.lamp.bottom.half_angle),
        };
        self.base_lamp.bottom.half_angle = self.look.lamp.bottom.half_angle;
        self.base_lamp.bottom.tilt = self.look.lamp.bottom.tilt;
        self.lamp_set.retain(|(n, _)| n != name);
        self.apply_look();
        self.show_notice(self.panes.active_id(), &notice);
        tracing::info!(name, value, "lamp angle");
    }
}
