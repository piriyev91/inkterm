//! The quick bar (SPEC 3.9): a 34 pt pill at the bottom centre with vector icons for lamp,
//! ink style, theme, sound, plain mode and the config file. Toggled by `toggle_quick_bar`
//! (Cmd+Shift+B), per window. Its layout and drawing are
//! [`inkterm_render::chrome::quick_layout`] / [`inkterm_render::chrome::quick_bar`]; this file
//! holds the window state, the state shown by the icons and the click actions.

use super::Win;
use inkterm_config::keys::Action;
use inkterm_render::chrome::{self, Metrics, PillButton, QuickButton, QuickLayout, QuickState};
use inkterm_render::model::look::{InkStyle, ThemeKind};
use inkterm_render::window::Chrome;
use inkterm_workspace::Side;
use winit::dpi::PhysicalPosition;

/// Window state of the overlays that take the pointer: the quick bar and the search pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Overlays {
    /// The quick bar is shown.
    pub(crate) quick: bool,
    /// Quick bar button under the pointer.
    pub(crate) quick_hover: Option<QuickButton>,
    /// Search pill control under the pointer.
    pub(crate) pill_hover: Option<PillButton>,
}

/// The sound button shows on when it is not muted and typing sounds or the bell sound are on.
pub(crate) fn sound_shown_on(muted: bool, typing: bool, bell: bool) -> bool {
    !muted && (typing || bell)
}

/// The next ink style of the quick bar's cycle button (clean, fresh, seasoned, worn).
pub(crate) fn next_style(s: InkStyle) -> InkStyle {
    match s {
        InkStyle::Clean => InkStyle::Fresh,
        InkStyle::Fresh => InkStyle::Seasoned,
        InkStyle::Seasoned => InkStyle::Worn,
        InkStyle::Worn => InkStyle::Clean,
    }
}

/// Density step of an ink style for its icon (0 clean .. 3 worn).
pub(crate) fn style_level(s: InkStyle) -> u8 {
    match s {
        InkStyle::Clean => 0,
        InkStyle::Fresh => 1,
        InkStyle::Seasoned => 2,
        InkStyle::Worn => 3,
    }
}

impl Win {
    /// The quick bar, centred on the pane area beside the sidebar (FR-SB-5). The layout is
    /// computed for the pane area's width and moved right to where that area starts.
    fn quick_layout(&self) -> QuickLayout {
        let side = self.model.sidebar_offset_px() as f32;
        let left = match self.model.sidebar_side() {
            Side::Left => side,
            Side::Right => 0.0,
        };
        let mut l = chrome::quick_layout(
            self.panes.active().geo.window_w as f32 - side,
            self.panes.active().geo.window_h as f32,
            &self.chrome_metrics(),
        );
        let shift =
            |r: inkterm_render::model::geometry::Rect| inkterm_render::model::geometry::Rect {
                x0: r.x0 + left,
                x1: r.x1 + left,
                ..r
            };
        l.pill = shift(l.pill);
        for (_, r) in &mut l.buttons {
            *r = shift(*r);
        }
        l
    }

    /// Whether a window px position is over the bar (the bar must be on).
    pub(super) fn quick_contains(&self, x: f32, y: f32) -> bool {
        self.quick_layout().contains(x, y)
    }

    /// What the icons show now.
    fn quick_state(&self) -> QuickState {
        QuickState {
            lamp: self.eff().lamp_on,
            style: style_level(self.eff().style),
            daylight: self.look.theme == ThemeKind::Daylight,
            sound: sound_shown_on(
                self.sounds.session_muted(),
                self.sounds.typing_on(),
                self.bell_audio,
            ),
            plain: self.look.plain,
        }
    }

    /// Adds the quick bar to the chrome layer while it is on.
    pub(super) fn quick_chrome(&self, ch: &mut Chrome, m: &Metrics) {
        if self.overlays.quick {
            chrome::quick_bar_scheme(
                ch,
                m,
                &self.quick_layout(),
                &self.quick_state(),
                self.overlays.quick_hover,
                self.eff().scheme(),
            );
        }
    }

    /// A press at a window px position: runs the button's action. Returns `true` when the
    /// press landed on the bar (it never reaches a pane).
    pub(crate) fn quick_press(&mut self, pos: PhysicalPosition<f64>) -> bool {
        if !self.overlays.quick {
            return false;
        }
        let l = self.quick_layout();
        let (x, y) = (pos.x as f32, pos.y as f32);
        if !l.contains(x, y) {
            return false;
        }
        match l.hit(x, y) {
            Some(QuickButton::Lamp) => self.run_shortcut(Action::ToggleLamp),
            Some(QuickButton::Style) => {
                self.look.style = next_style(self.look.style);
                self.apply_look();
                let name = self.look.style.name();
                self.show_notice(self.panes.active_id(), &format!(" ink style: {name} "));
            }
            Some(QuickButton::Theme) => self.run_shortcut(Action::ToggleTheme),
            Some(QuickButton::Sound) => {
                // D-FIX-25: a session master mute of the typing and bell sounds; no file write.
                let muted = !self.sounds.session_muted();
                self.sounds.set_session_muted(muted);
                self.show_notice(
                    self.panes.active_id(),
                    if muted { " sound off " } else { " sound on " },
                );
            }
            Some(QuickButton::Plain) => self.run_shortcut(Action::TogglePlain),
            Some(QuickButton::Config) => self.run_shortcut(Action::OpenSettings),
            None => {}
        }
        self.redraw_overlays();
        true
    }

    /// The pointer moved: updates the hovered button. Returns `true` while it is over the bar
    /// (the pointer is an arrow there and the pane gets no motion).
    pub(crate) fn quick_hover(&mut self, pos: PhysicalPosition<f64>) -> bool {
        if !self.overlays.quick {
            return false;
        }
        let l = self.quick_layout();
        let (x, y) = (pos.x as f32, pos.y as f32);
        let hover = l.hit(x, y);
        if hover != self.overlays.quick_hover {
            self.overlays.quick_hover = hover;
            self.redraw_overlays();
        }
        l.contains(x, y)
    }

    pub(crate) fn redraw_overlays(&mut self) {
        self.force_frame = true;
        self.window.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_cycle_visits_every_style_and_returns() {
        let mut s = InkStyle::Clean;
        let mut seen = Vec::new();
        for _ in 0..4 {
            s = next_style(s);
            seen.push(style_level(s));
        }
        assert_eq!(seen, [1, 2, 3, 0]);
        assert_eq!(s, InkStyle::Clean);
    }

    #[test]
    fn sound_button_shows_on_only_when_unmuted_and_a_sound_is_configured() {
        assert!(sound_shown_on(false, true, false));
        assert!(sound_shown_on(false, false, true));
        assert!(!sound_shown_on(false, false, false));
        assert!(!sound_shown_on(true, true, true));
    }
}
