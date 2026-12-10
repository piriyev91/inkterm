//! The banner and the search pill as chrome (SPEC 3.9): config errors and notices in a pill
//! at the top of the sheet area (the same notice API as before: `show_notice` /
//! `show_notice_for`), a link target tip at the bottom left while Cmd-hovering, the "Copied"
//! pill at the bottom of the focused sheet for 1.2 s after a copy (docs/specs/copied-toast.md)
//! and the per-pane search pill at the top right of the focused sheet. Layout and drawing are
//! in [`inkterm_render::chrome`]; this file reads the window state.

use super::Win;
use super::tabbar::px_rect;
use inkterm_render::chrome::{self, Metrics, PillButton, PillLayout};
use inkterm_render::model::geometry::Rect;
use inkterm_render::window::Chrome;
use std::time::Instant;
use winit::dpi::PhysicalPosition;

/// The text of the copied pill (docs/specs/copied-toast.md): fixed, no configuration key.
const COPIED: &str = "Copied";

impl Win {
    /// The sheet area and the first y below the title-bar strip and the tab bar.
    pub(super) fn content_area(&self) -> Option<(Rect, f32)> {
        let c = self.model.computed()?;
        let strip = c
            .panes
            .iter()
            .map(|p| p.grid_top_inset)
            .fold(0.0_f64, f64::max);
        let top =
            c.area.y as f32 + (strip * f64::from(self.panes.active().geo.scale)).round() as f32;
        Some((px_rect(c.area), top))
    }

    /// The focused pane's sheet.
    fn sheet_area(&self) -> Option<Rect> {
        let c = self.model.computed()?;
        Some(px_rect(c.pane(self.model.focused())?.px))
    }

    /// A copy reached the clipboard: the pill shows at the bottom of the sheet for
    /// [`super::TOAST_FOR`], and a second copy restarts it.
    pub(crate) fn show_copied(&mut self) {
        self.copied_at = Some(Instant::now());
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Ends the copied pill once its time is up. The frame that shows it gone is forced, as a
    /// notice's: nothing else changed, so the frame would otherwise be dropped.
    pub(super) fn update_toast(&mut self, now: Instant) {
        if self
            .copied_at
            .is_some_and(|t| now.saturating_duration_since(t) >= super::TOAST_FOR)
        {
            self.copied_at = None;
            self.force_frame = true;
        }
    }

    /// Adds the banner of the pane's notice, the link tip and the copied pill; all can show at
    /// once.
    pub(super) fn banner_chrome(&self, ch: &mut Chrome, m: &Metrics) {
        let Some((area, top)) = self.content_area() else {
            return;
        };
        let scheme = self.eff().scheme();
        if let Some((msg, _, kind)) = &self.panes.active().pane.notice {
            let y = top + m.pt(8.0);
            chrome::banner_scheme(ch, m, &area, y, msg, *kind, scheme);
        }
        if let Some(tip) = &self.panes.active().pane.link_tip {
            chrome::tip_scheme(ch, m, &area, tip, scheme);
        }
        if let (Some(at), Some(sheet)) = (self.copied_at, self.sheet_area()) {
            let elapsed = Instant::now().saturating_duration_since(at);
            if elapsed < super::TOAST_FOR {
                let alpha = chrome::toast_alpha(elapsed.as_secs_f32() * 1000.0);
                chrome::toast_scheme(ch, m, &sheet, COPIED, alpha, scheme);
            }
        }
    }

    /// Whether a window px position is over the quick bar or the search pill.
    pub(crate) fn over_overlay(&self, pos: PhysicalPosition<f64>) -> bool {
        let (x, y) = (pos.x as f32, pos.y as f32);
        (self.overlays.quick && self.quick_contains(x, y))
            || self.pill_layout().is_some_and(|l| l.contains(x, y))
            || self.weather_contains(x, y)
    }

    /// The pill's layout while the focused pane's search is open.
    fn pill_layout(&self) -> Option<PillLayout> {
        self.panes.active().pane.search.as_ref()?;
        let c = self.model.computed()?;
        let p = c.pane(self.model.focused())?;
        let top = p.px.y as f32
            + (p.grid_top_inset * f64::from(self.panes.active().geo.scale)).round() as f32;
        Some(chrome::pill_layout(
            &px_rect(p.px),
            top,
            &self.chrome_metrics(),
        ))
    }

    /// Adds the search pill of the focused pane.
    pub(super) fn pill_chrome(&self, ch: &mut Chrome, m: &Metrics) {
        let (Some(ui), Some(l)) = (&self.panes.active().pane.search, self.pill_layout()) else {
            return;
        };
        let pill = ui.pill(self.panes.active().pane.term.search_status());
        let scheme = self.eff().scheme();
        chrome::search_pill_scheme(ch, m, &l, &pill, self.overlays.pill_hover, scheme);
    }

    /// A press on the pill: runs the control. Returns `true` when it landed on the pill.
    pub(crate) fn pill_press(&mut self, pos: PhysicalPosition<f64>) -> bool {
        let Some(l) = self.pill_layout() else {
            return false;
        };
        let (x, y) = (pos.x as f32, pos.y as f32);
        if !l.contains(x, y) {
            return false;
        }
        match l.hit(x, y) {
            Some(PillButton::Regex) => self.toggle_search_regex(),
            Some(PillButton::Case) => self.toggle_search_case(),
            Some(PillButton::Previous) => self.search_step(true),
            Some(PillButton::Next) => self.search_step(false),
            Some(PillButton::Close) => self.close_search(),
            None => {}
        }
        true
    }

    /// The pointer moved: updates the hovered control. Returns `true` while it is over the
    /// pill.
    pub(crate) fn pill_hover(&mut self, pos: PhysicalPosition<f64>) -> bool {
        let layout = self.pill_layout();
        let (x, y) = (pos.x as f32, pos.y as f32);
        let hover = layout.as_ref().and_then(|l| l.hit(x, y));
        if hover != self.overlays.pill_hover {
            self.overlays.pill_hover = hover;
            self.redraw_overlays();
        }
        layout.is_some_and(|l| l.contains(x, y))
    }
}
