//! Live configuration of a window: [`Win::apply_options`] moves a running window from its
//! current options to the ones a config reload produced, touching only what changed so a
//! runtime toggle (Cmd+L, Cmd+Shift+L, zoom) survives a reload that did not change that setting.

use super::{Win, lamp_params, option_as_alt, terminal_config, theme_for};
use crate::cli::Options;
use crate::config_bridge;
use crate::shortcuts::Bindings;
use inkterm_render::model::look::Look;
use std::time::Instant;
use winit::platform::macos::WindowExtMacOS as _;

fn differs(a: f32, b: f32) -> bool {
    (a - b).abs() > f32::EPSILON
}

impl Win {
    /// Applies `new` to the running window. The font family and the initial grid size need a
    /// restart (the returned note says so, for the banner); everything else (look, lamp,
    /// cursor, font size and weight, colours, scrollback, behaviour, key bindings) applies at
    /// once.
    #[must_use]
    pub(crate) fn apply_options(&mut self, new: &Options) -> Vec<&'static str> {
        let mut notes = Vec::new();
        let old = std::mem::replace(&mut self.opts_layout, new.clone());
        if old == *new {
            return notes;
        }
        self.bindings = Bindings::new(&new.keybindings);
        self.paste_confirm = new.paste_confirm;
        if old.option_as_meta != new.option_as_meta {
            self.option_as_meta = new.option_as_meta;
            self.window
                .set_option_as_alt(option_as_alt(new.option_as_meta));
        }
        if old.color_policy != new.color_policy {
            self.color_policy = new.color_policy;
            self.sync_palette();
            for p in self.all_panes_mut() {
                p.reconvert = true;
                p.snapshot_due = true;
            }
            self.force_frame = true;
            self.window.request_redraw();
        }
        if !new.carry {
            // A reload that disables the gesture ends a carry (SPEC 3.3 Carry).
            self.end_carry();
        }
        self.copy_on_select = new.copy_on_select;
        self.bell_audio = new.bell_audio;
        let mut look_changed =
            old.colors != new.colors || differs(old.desk_margin, new.desk_margin);
        self.mode = new.colors;

        // Cursor.
        let mut cursor_changed = old.cursor_skin != new.cursor_skin;
        self.cursor_skin = new.cursor_skin;
        if (
            old.cursor_blink,
            old.cursor_blink_timeout,
            old.blink_half_period,
        ) != (
            new.cursor_blink,
            new.cursor_blink_timeout,
            new.blink_half_period,
        ) {
            for p in self.all_panes_mut() {
                let mut cfg = p.blink.config();
                cfg.enabled = new.cursor_blink;
                cfg.idle_timeout = new.cursor_blink_timeout;
                cfg.half_period = new.blink_half_period;
                p.blink.set_config(cfg, Instant::now());
            }
            cursor_changed = true;
        }

        // Terminal core.
        if (
            old.scrollback,
            old.osc52_read,
            old.osc52_write,
            old.osc52_max_bytes,
        ) != (
            new.scrollback,
            new.osc52_read,
            new.osc52_write,
            new.osc52_max_bytes,
        ) {
            for p in self.all_panes() {
                p.term.set_config(terminal_config(new));
            }
            // The core's colour answers are set separately from its configuration.
            self.sync_palette();
        }

        let (look, model_changed) = self.apply_look_options(&old, new);
        look_changed |= look;
        cursor_changed |= model_changed;
        if look_changed {
            self.apply_look();
            if cursor_changed {
                let eff = self.eff();
                self.each_skin(|s, g| s.set_layout(g, &eff));
            }
        }
        if cursor_changed {
            self.set_drawn_cursor();
            self.window.request_redraw();
        }

        // Font.
        if old.font != new.font {
            notes.push("font family changes apply after a restart");
        }
        if old.font_weight != new.font_weight || differs(old.font_embolden, new.font_embolden) {
            self.renderer
                .set_font_weight(new.font_weight, new.font_embolden);
            self.force_frame = true;
            self.window.request_redraw();
        }
        if differs(old.font_size, new.font_size) {
            // A window zoomed by hand keeps its size; Cmd+0 returns to the new one.
            let zoomed = differs(self.font_size, self.base_font_size);
            self.base_font_size = new.font_size;
            if !zoomed {
                self.font_size = new.font_size;
                let scale = self.window.scale_factor() as f32;
                self.scale_changed(scale);
            }
        }
        tracing::info!("config applied to the window");
        notes
    }

    /// The theme, switches and lamp of `new`; returns whether the look changed and whether the
    /// lamp model changed (its pose and the cursor shape depend on it).
    fn apply_look_options(&mut self, old: &Options, new: &Options) -> (bool, bool) {
        let (mut changed, mut model_changed) = (false, false);
        // Theme and switches.
        if old.follow_system != new.follow_system {
            self.follow_system = new.follow_system;
            self.look.theme = if new.follow_system {
                theme_for(self.window.theme())
            } else {
                new.theme
            };
            self.look.lamp_enabled = new.lamp;
            changed = true;
        } else if old.theme != new.theme && !new.follow_system {
            self.look.theme = new.theme;
            self.look.lamp_enabled = new.lamp;
            changed = true;
        }
        if old.lamp != new.lamp {
            self.look.lamp_enabled = new.lamp;
            changed = true;
        }
        if old.plain != new.plain {
            self.look.plain = new.plain;
            changed = true;
        }
        if old.ink_style != new.ink_style {
            self.look.style = new.ink_style;
            changed = true;
        }
        if old.vignette != new.vignette || old.emissive_y != new.emissive_y {
            self.look.vignette = new.vignette;
            self.look.emissive_y = new.emissive_y;
            changed = true;
        }
        if old.no_flicker != new.no_flicker {
            self.look.flicker_on = !new.no_flicker;
            changed = true;
        }
        if old.tuning != new.tuning {
            new.tuning
                .apply_look(&mut self.look, &Look::preset(new.preset));
            changed = true;
        }

        // Lamp.
        let base = config_bridge::base_lamp(new);
        if base != config_bridge::base_lamp(old) || old.lamp_set != new.lamp_set {
            let model = self.look.lamp.model;
            self.base_lamp = base;
            self.lamp_set.clone_from(&new.lamp_set);
            match lamp_params(base, self.lamp_candidate, &self.lamp_set) {
                Ok(lamp) => self.look.lamp = lamp,
                Err(e) => tracing::warn!("config: lamp: {e}"),
            }
            if self.look.lamp.model != model {
                // The pose and the cursor shape depend on the model.
                model_changed = true;
            }
            changed = true;
        }
        (changed, model_changed)
    }
}
