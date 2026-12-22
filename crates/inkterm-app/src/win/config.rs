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

/// The look the file and the command line give a window, for the keys a run-time shortcut
/// (Cmd+L, Cmd+Shift+L, the lamp steps, the model and gates switches) can change.
pub(super) struct FileLook {
    /// `lamp.enabled` (`None`: the theme's default).
    lamp: Option<bool>,
    /// The theme (the system appearance picks it while `appearance.follow_system` is on).
    theme: inkterm_render::model::look::ThemeKind,
    /// The lamp with the cone candidate and the `--lamp-set` values applied.
    lamp_params: inkterm_render::model::look::LampParams,
    /// The lamp before them.
    base_lamp: inkterm_render::model::look::LampParams,
    /// The file's and command line's `--lamp-set` entries.
    lamp_set: Vec<(String, f32)>,
}

/// The config keys `look` shows differently from `file` (FR-SET-4).
fn runtime_overrides_of(look: &Look, file: &FileLook) -> Vec<&'static str> {
    let mut out = Vec::new();
    if look.lamp_enabled != file.lamp {
        out.push("lamp.enabled");
    }
    if look.theme != file.theme {
        out.push("appearance.theme");
    }
    let (now, then) = (&look.lamp, &file.lamp_params);
    if now.model != then.model {
        out.push("lamp.model");
    }
    if now.bottom.gates != then.bottom.gates {
        out.push("lamp.bottom.gates");
    }
    if differs(now.bottom.half_angle, then.bottom.half_angle) {
        out.push("lamp.bottom.half_angle");
    }
    if differs(now.bottom.tilt, then.bottom.tilt) {
        out.push("lamp.bottom.tilt");
    }
    out
}

/// Clears the run-time override of `key` in a window's look: `None` when `key` has none, else
/// whether the lamp model changed (its pose and the cursor shape depend on it).
fn clear_override_in(
    look: &mut Look,
    base_lamp: &mut inkterm_render::model::look::LampParams,
    lamp_set: &mut Vec<(String, f32)>,
    file: &FileLook,
    key: &str,
) -> Option<bool> {
    let model_before = look.lamp.model;
    let then = &file.lamp_params;
    match key {
        "lamp.enabled" => look.lamp_enabled = file.lamp,
        "appearance.theme" => {
            look.theme = file.theme;
            look.lamp_enabled = file.lamp;
        }
        "lamp.model" => {
            look.lamp.model = then.model;
            base_lamp.model = then.model;
        }
        "lamp.bottom.gates" => {
            look.lamp.bottom.gates = then.bottom.gates;
            base_lamp.bottom.gates = then.bottom.gates;
        }
        "lamp.bottom.half_angle" => {
            look.lamp.bottom.half_angle = then.bottom.half_angle;
            base_lamp.bottom.half_angle = then.bottom.half_angle;
        }
        "lamp.bottom.tilt" => {
            look.lamp.bottom.tilt = then.bottom.tilt;
            base_lamp.bottom.tilt = then.bottom.tilt;
        }
        k if k.starts_with("lamp.") => {
            // Any other lamp number: the lamp as the file gives it.
            *base_lamp = file.base_lamp;
            lamp_set.clone_from(&file.lamp_set);
            look.lamp = *then;
        }
        _ => return None,
    }
    Some(look.lamp.model != model_before)
}

impl Win {
    /// The `[effects]` section changed.
    fn effects_changed(&mut self) {
        self.fall_config_changed();
        self.wan_sync();
        self.actor_config();
    }

    /// Applies `new` to the running window. The font family needs a restart (the returned note
    /// says so, for the banner); the grid size applies to new windows; everything else (look,
    /// lamp, cursor, font size and weight, colours, scrollback, behaviour, key bindings) applies
    /// at once.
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
            self.end_carry(self.panes.active_id());
        }
        if old.effects != new.effects {
            self.effects_changed();
        }
        self.copy_on_select = new.copy_on_select;
        self.bell_audio = new.bell_audio;
        self.apply_window_options(&old, new);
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
        if terminal_config(&old) != terminal_config(new) {
            for p in self.all_panes_mut() {
                p.term.set_config(terminal_config(new));
                // Marks switched off or on: the gutter marks follow at once.
                p.snapshot_due = true;
            }
            self.force_frame = true;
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
            self.set_drawn_cursor(self.panes.active_id());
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
        self.apply_cell_spacing(&old, new);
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
        #[cfg(feature = "e2e-hooks")]
        super::perf_counts::report();
        notes
    }

    /// `font.line_height`, `font.letter_spacing` and `font.ligatures` (SPEC 3.7): the cell size
    /// changes, so the grid is laid out again.
    fn apply_cell_spacing(&mut self, old: &Options, new: &Options) {
        if differs(old.line_height, new.line_height)
            || differs(old.letter_spacing, new.letter_spacing)
            || old.ligatures != new.ligatures
        {
            if let Err(e) = self
                .renderer
                .set_cell_spacing(new.line_height, new.letter_spacing)
            {
                tracing::error!("font spacing: {e}");
            }
            self.renderer.set_ligatures(new.ligatures);
            // The cell size changed: the grid is laid out again, as for a font-size change.
            let scale = self.window.scale_factor() as f32;
            self.scale_changed(scale);
        }
    }

    /// The window-level options: links, colours, the quick and tab bars and the window padding
    /// (SPEC 3.2, 3.9, D-FIX-01, D-FIX-02, D-FIX-04).
    fn apply_window_options(&mut self, old: &Options, new: &Options) {
        if old.link_schemes != new.link_schemes || old.detect_urls != new.detect_urls {
            // A live reload replaces the link policy of every pane (SEC-4 applies at click).
            for p in self.all_panes_mut() {
                let policy = inkterm_term::LinkPolicy {
                    schemes: new.link_schemes.clone(),
                    detect_urls: new.detect_urls,
                    ..p.link_policy.clone()
                };
                p.set_link_policy(policy);
            }
            self.window.request_redraw();
        }
        if old.cursor_colour != new.cursor_colour || old.selection_colour != new.selection_colour {
            self.renderer.set_cursor_colour(new.cursor_colour);
            self.renderer.set_selection_colour(new.selection_colour);
            self.sync_palette();
            if old.selection_colour != new.selection_colour {
                // Without an override the selection is the cells' own inversion (SPEC 3.9):
                // the rows convert again to gain or lose the reverse flag.
                for p in self.all_panes_mut() {
                    p.reconvert = true;
                    p.snapshot_due = true;
                }
            }
            self.force_frame = true;
            self.window.request_redraw();
        }
        if old.quick_bar != new.quick_bar {
            // `window.quick_bar` is the state of every open window (D-FIX-01).
            self.overlays.quick = new.quick_bar;
            self.force_frame = true;
            self.window.request_redraw();
        }
        if old.tab_bar != new.tab_bar {
            self.model.set_tab_bar_mode(new.tab_bar);
            self.relayout();
        }
        if differs(old.padding_pt, new.padding_pt) {
            // The grid moves inside the unchanged window: rebuild the geometry as a font-size
            // change does.
            let scale = self.window.scale_factor() as f32;
            self.scale_changed(scale);
        }
    }

    /// What the file and the command line say about the keys a shortcut can change at run
    /// time in this window.
    fn file_look(&self) -> FileLook {
        let o = &self.opts_layout;
        let base = config_bridge::base_lamp(o);
        FileLook {
            lamp: o.lamp,
            theme: if self.follow_system {
                theme_for(self.window.theme())
            } else {
                o.theme
            },
            lamp_params: lamp_params(base, self.lamp_candidate, &o.lamp_set).unwrap_or(base),
            base_lamp: base,
            lamp_set: o.lamp_set.clone(),
        }
    }

    /// The config keys this window shows differently from the file because of a run-time
    /// shortcut (Cmd+L, Cmd+Shift+L, the lamp steps, the model and gates switches): the
    /// Settings window notes them (FR-SET-4).
    pub(crate) fn runtime_overrides(&self) -> Vec<&'static str> {
        runtime_overrides_of(&self.look, &self.file_look())
    }

    /// A Settings write to `key` clears that key's run-time override in this window, even when
    /// the file value did not change, so the written value is what every window shows
    /// (FR-SET-4; the old / new options diff of [`Win::apply_options`] only resets a key whose
    /// value changed). Keys other than the lamp and theme keys have no run-time override.
    pub(crate) fn clear_runtime_override(&mut self, key: &str) {
        let file = self.file_look();
        let before = self.look;
        let Some(model_changed) = clear_override_in(
            &mut self.look,
            &mut self.base_lamp,
            &mut self.lamp_set,
            &file,
            key,
        ) else {
            return;
        };
        if self.look == before {
            // The effective value did not change (the file already shows it): no frame (P-2).
            return;
        }
        if model_changed {
            // The pose and the cursor shape depend on the model.
            let eff = self.eff();
            self.each_skin(|s, g| s.set_layout(g, &eff));
            self.set_drawn_cursor(self.panes.active_id());
        }
        self.apply_look();
        self.window.request_redraw();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::{self, LampStep, Step};
    use inkterm_render::model::look::{LampModel, LampParams, ThemeKind};

    fn file() -> FileLook {
        let lamp = LampParams::default();
        FileLook {
            lamp: None,
            theme: ThemeKind::Lamp,
            lamp_params: lamp,
            base_lamp: lamp,
            lamp_set: Vec::new(),
        }
    }

    #[test]
    fn set_effective_value_notes_runtime_overrides_and_their_clearing() {
        let file = file();
        // Two windows of one app, both at the file's values.
        let (mut a, mut b) = (Look::default(), Look::default());
        let (mut base_a, mut set_a) = (file.base_lamp, Vec::new());
        let (mut base_b, mut set_b) = (file.base_lamp, Vec::new());
        assert!(runtime_overrides_of(&a, &file).is_empty());
        // Cmd+L in window a, the tilt step in window b: each shows the note for its own key.
        shortcuts::toggle_lamp(&mut a);
        shortcuts::step_lamp(&mut b, LampStep::Tilt(Step::Up));
        assert_eq!(runtime_overrides_of(&a, &file), ["lamp.enabled"]);
        assert_eq!(runtime_overrides_of(&b, &file), ["lamp.bottom.tilt"]);
        // Cmd+Shift+L changes the theme.
        a.theme = ThemeKind::Daylight;
        a.lamp_enabled = None;
        assert!(runtime_overrides_of(&a, &file).contains(&"appearance.theme"));
        // A Settings write to lamp.enabled clears it in every window, even where the file value
        // is unchanged; other keys stay.
        for (look, base, set) in [
            (&mut a, &mut base_a, &mut set_a),
            (&mut b, &mut base_b, &mut set_b),
        ] {
            assert_eq!(
                clear_override_in(look, base, set, &file, "lamp.enabled"),
                Some(false)
            );
        }
        assert_eq!(a.lamp_enabled, file.lamp);
        assert_eq!(runtime_overrides_of(&b, &file), ["lamp.bottom.tilt"]);
        clear_override_in(&mut a, &mut base_a, &mut set_a, &file, "appearance.theme");
        assert!(runtime_overrides_of(&a, &file).is_empty());
        // The tilt key: window b goes back to the file's tilt, the base of the shortcuts too.
        assert_eq!(
            clear_override_in(&mut b, &mut base_b, &mut set_b, &file, "lamp.bottom.tilt"),
            Some(false)
        );
        assert!(runtime_overrides_of(&b, &file).is_empty());
        assert!((base_b.bottom.tilt - file.base_lamp.bottom.tilt).abs() < f32::EPSILON);
        // The model switch reports a model change (pose and cursor follow).
        b.lamp.model = LampModel::Fan;
        assert_eq!(runtime_overrides_of(&b, &file), ["lamp.model"]);
        assert_eq!(
            clear_override_in(&mut b, &mut base_b, &mut set_b, &file, "lamp.model"),
            Some(true)
        );
        // A key without a run-time override is none of its business.
        assert_eq!(
            clear_override_in(&mut b, &mut base_b, &mut set_b, &file, "font.size"),
            None
        );
    }

    #[test]
    fn clearing_a_key_the_file_already_shows_leaves_the_look_unchanged() {
        // `clear_runtime_override` skips the frame when this holds (P-2 item 6).
        let file = file();
        let mut look = Look::default();
        let before = look;
        let (mut base, mut set) = (file.base_lamp, Vec::new());
        assert_eq!(
            clear_override_in(&mut look, &mut base, &mut set, &file, "lamp.enabled"),
            Some(false)
        );
        assert_eq!(look, before);
        assert_eq!(
            clear_override_in(&mut look, &mut base, &mut set, &file, "lamp.bottom.tilt"),
            Some(false)
        );
        assert_eq!(look, before);
    }
}
