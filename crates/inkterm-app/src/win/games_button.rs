//! The "Games" pill at the right end of the title strip or the tab bar
//! (docs/specs/maze-game.md, D340): it opens the Games window or brings it forward.

use super::Win;
use crate::app::UserEvent;
use inkterm_render::chrome::{self, Metrics};
use inkterm_render::mark::{MAX_BOX_PT, RIGHT_INSET_PT};
use inkterm_render::model::geometry::{Rect, TITLEBAR_PT};
use inkterm_render::window::{Chrome, ChromeText};
use winit::dpi::PhysicalPosition;
use winit::window::CursorIcon;

/// Pill size (pt).
pub(crate) const PILL_W_PT: f32 = 72.0;
const PILL_H_PT: f32 = 20.0;
/// Inset of the pill from the window's right edge in the tab bar (pt).
const BAR_RIGHT_PT: f32 = 12.0;
/// The same in the title strip, where the command result mark plays at the right end: the
/// mark's box and a 7 pt gap stay free (pt).
const STRIP_RIGHT_PT: f32 = RIGHT_INSET_PT + MAX_BOX_PT + 7.0;
/// Room the tab bar keeps free for the pill: its width and an 8 pt gap (pt).
pub(crate) const PILL_ROOM_PT: f64 = PILL_W_PT as f64 + 8.0;
/// Windows narrower than this show no pill (pt).
pub(crate) const MIN_WINDOW_PT: f32 = 400.0;
const LABEL: &str = "Games";
const PANEL: u32 = 0x1E_18_15;
const RING: u32 = 0xE8_B4_5A;
const CREAM: u32 = 0xE6_DA_C6;

/// The pill in points for a title strip that ends at `width_pt`, `right_pt` from its end in a band
/// `band_pt` high; `None` when the window is too narrow.
fn pill_rect_pt(width_pt: f32, band_pt: f32, right_pt: f32) -> Option<Rect> {
    if width_pt < MIN_WINDOW_PT {
        return None;
    }
    let y0 = ((band_pt - PILL_H_PT) / 2.0).max(0.0);
    Some(Rect {
        x0: width_pt - right_pt - PILL_W_PT,
        y0,
        x1: width_pt - right_pt,
        y1: y0 + PILL_H_PT,
    })
}

impl Win {
    /// The pill in px, while this window shows it.
    pub(super) fn games_pill(&self) -> Option<Rect> {
        if self.is_hotkey() || self.window.fullscreen().is_some() {
            return None;
        }
        let s = self.window.scale_factor() as f32;
        // A sidebar at the right side ends the strip (D462).
        let width_pt =
            self.window.inner_size().width as f32 / s - self.model.sidebar_insets_pt().1 as f32;
        let (band, right) = if self.model.tab_bar_visible() {
            (crate::layout::TAB_BAR_PT as f32, BAR_RIGHT_PT)
        } else {
            (TITLEBAR_PT, STRIP_RIGHT_PT)
        };
        pill_rect_pt(width_pt, band, right).map(|r| Rect {
            x0: r.x0 * s,
            y0: r.y0 * s,
            x1: r.x1 * s,
            y1: r.y1 * s,
        })
    }

    fn over_games_pill(&self, pos: PhysicalPosition<f64>) -> bool {
        let (x, y) = (pos.x as f32, pos.y as f32);
        self.games_pill()
            .is_some_and(|r| x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1)
    }

    /// Pointer moved: hover state and cursor of the pill. Returns whether the pointer is over it.
    pub(crate) fn games_hover_at(&mut self, pos: PhysicalPosition<f64>) -> bool {
        let over = self.over_games_pill(pos);
        if over != self.games_hover {
            self.games_hover = over;
            self.window.request_redraw();
        }
        if over {
            self.set_region_icon(Some(CursorIcon::Pointer));
        }
        over
    }

    /// A left press on the pill asks the app for the Games window. Returns whether it was the
    /// pill's.
    pub(crate) fn games_press(&mut self, pos: PhysicalPosition<f64>) -> bool {
        if !self.over_games_pill(pos) {
            return false;
        }
        let _ = self
            .proxy
            .send_event(UserEvent::OpenGames(self.window.id()));
        true
    }

    /// Draws the pill.
    pub(crate) fn games_chrome(&self, ch: &mut Chrome, m: &Metrics) {
        let Some(r) = self.games_pill() else {
            return;
        };
        let s = m.scale;
        let hover = self.games_hover;
        let radius = r.h() / 2.0;
        let ring = if hover { 2.0 } else { 1.0 } * s;
        chrome::bar(
            ch,
            Rect {
                x0: r.x0 - ring,
                y0: r.y0 - ring,
                x1: r.x1 + ring,
                y1: r.y1 + ring,
            },
            radius + ring,
            chrome::colour(RING, 1.0, if hover { 1.0 } else { 0.85 }),
        );
        chrome::bar(ch, r, radius, chrome::colour(PANEL, 1.0, 0.96));
        let w = LABEL.chars().count() as f32 * m.cell_w;
        ch.text(ChromeText {
            x: (r.x0 + (r.w() - w) / 2.0).round(),
            y: (r.y0 + (r.h() - m.cell_h) / 2.0).round(),
            text: LABEL.to_owned(),
            colour: chrome::colour(CREAM, 1.0, 1.0),
            lit: false,
            bold: false,
            max_cols: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pill_sits_at_the_right_end_of_the_band() {
        let bar = pill_rect_pt(800.0, 30.0, BAR_RIGHT_PT).expect("shown");
        assert!((bar.x1 - 788.0).abs() < 1e-3);
        assert!((bar.w() - PILL_W_PT).abs() < 1e-3);
        assert!((bar.y0 - 5.0).abs() < 1e-3 && (bar.y1 - 25.0).abs() < 1e-3);
        assert!(pill_rect_pt(399.0, 28.0, STRIP_RIGHT_PT).is_none());
    }

    /// The result mark of the title strip is not covered: its largest box, `RIGHT_INSET_PT`
    /// from the edge, starts right of the pill and its hover ring (2 pt).
    #[test]
    fn the_pill_leaves_the_result_mark_free_in_the_title_strip() {
        let r = pill_rect_pt(800.0, 28.0, STRIP_RIGHT_PT).expect("shown");
        assert!((r.y0 - 4.0).abs() < 1e-3 && (r.y1 - 24.0).abs() < 1e-3);
        assert!(r.x1 + 2.0 < 800.0 - RIGHT_INSET_PT - MAX_BOX_PT);
    }
}
