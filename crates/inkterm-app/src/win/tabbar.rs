//! The tab bar as chrome items (SPEC 3.9): a paper bar merged into the transparent title bar,
//! tabs as slightly darker pills, titles in ink, an activity dot on background output and a
//! close button on the active or hovered tab.

use super::{DEFAULT_TITLE, Win, srgb_u32};
use crate::layout::geom::PxRect;
use crate::layout::tab::Tab;
use inkterm_macos::macos;
use inkterm_render::chrome::{self, Metrics, TabBarSpec, TabSpec};
use inkterm_render::model::geometry::Rect;
use inkterm_render::model::palette::Inks;
use inkterm_render::window::Chrome;
use std::time::Instant;

/// A layout rectangle as a render rectangle.
pub(super) fn px_rect(r: PxRect) -> Rect {
    Rect {
        x0: r.x as f32,
        y0: r.y as f32,
        x1: r.right() as f32,
        y1: r.bottom() as f32,
    }
}

/// How long a background tab label keeps the process name it looked up (R-3: a chrome frame must
/// not make a syscall per tab).
const LABEL_TTL: std::time::Duration = std::time::Duration::from_secs(1);

/// The process name in `cache` when it is younger than [`LABEL_TTL`], else `fetch` again.
pub(crate) fn cached_process(
    cache: &std::cell::RefCell<Option<(Instant, Option<String>)>>,
    now: Instant,
    fetch: impl FnOnce() -> Option<String>,
) -> Option<String> {
    if let Some((at, name)) = cache.borrow().as_ref()
        && now.saturating_duration_since(*at) < LABEL_TTL
    {
        return name.clone();
    }
    let name = fetch();
    *cache.borrow_mut() = Some((now, name.clone()));
    name
}

/// The label of a pane whose automatic title was never computed (it has not been focused in this
/// window yet): the foreground process name alone, else the default title. `process` is asked
/// only while `auto_title` still is the default (`refresh_title` sets the full title on focus).
pub(crate) fn never_focused_label(
    auto_title: &str,
    process: impl FnOnce() -> Option<String>,
) -> String {
    if auto_title != DEFAULT_TITLE {
        return auto_title.to_owned();
    }
    process().unwrap_or_else(|| DEFAULT_TITLE.to_owned())
}

/// Where a tab released outside its window goes (B-009).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DropTarget {
    /// Into the window at this index of the frame list.
    Window(usize),
    /// Into a new window placed at the drop point.
    NewWindow,
}

/// A window as a drop target of a tab (B-009): its frame in screen points, its scale factor,
/// whether it may take a tab now (not occluded, not minimised), and whether it has the keys
/// (the topmost window of the drop, in the absence of a z-order).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DropFrame {
    /// `(x, y, w, h)` in screen points.
    pub(crate) rect: (f64, f64, f64, f64),
    pub(crate) scale: f64,
    pub(crate) usable: bool,
    pub(crate) key: bool,
}

/// A scale factor that is never zero, so the conversions below divide safely.
fn scale_or_one(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// A point or a length in a window's physical px taken to screen points at that window's own
/// scale factor (D-BF2-13): the one space a drop point and every window's frame compare in.
#[must_use]
pub(crate) fn screen_points(v: (f64, f64), scale: f64) -> (f64, f64) {
    let s = scale_or_one(scale);
    (v.0 / s, v.1 / s)
}

/// The window a tab dropped at screen `point` (points) goes to (B-009). The point is taken to
/// screen points once and every frame is in screen points too, so a drop on a window of another
/// scale factor lands where it is drawn (D-BF2-13). Only usable frames take a drop; among those
/// holding the point the key window wins, else the first in `frames` (the caller sorts them, so
/// the choice is deterministic). No such frame: a new window (a tear-off).
#[must_use]
pub(crate) fn pick_drop_target(frames: &[DropFrame], point: (f64, f64)) -> DropTarget {
    let holds = |f: &DropFrame| {
        let (x, y, w, h) = f.rect;
        let (px, py) = point;
        px >= x && px < x + w && py >= y && py < y + h
    };
    let mut first = None;
    for (i, f) in frames.iter().enumerate() {
        if !f.usable || !holds(f) {
            continue;
        }
        if f.key {
            return DropTarget::Window(i);
        }
        first.get_or_insert(i);
    }
    first.map_or(DropTarget::NewWindow, DropTarget::Window)
}

/// The point inside a window's content, in its physical px, for a screen point `point` and the
/// content origin `origin`, both in screen points: the offset in points at the window's scale.
#[must_use]
pub(crate) fn local_point(point: (f64, f64), origin: (f64, f64), scale: f64) -> (f64, f64) {
    let s = scale_or_one(scale);
    ((point.0 - origin.0) * s, (point.1 - origin.1) * s)
}

/// Whether a tab press at `press` has become a drag at `at`: 4 pt of movement (B-009), in
/// physical px at the window's scale factor.
#[must_use]
pub(crate) fn tab_drag_started(press: (f64, f64), at: (f64, f64), scale: f64) -> bool {
    const THRESHOLD_PT: f64 = 4.0;
    let (dx, dy) = (at.0 - press.0, at.1 - press.1);
    dx.hypot(dy) >= THRESHOLD_PT * scale_or_one(scale)
}

/// Whether the in-bar reorder may run at `at`: a tab press (`press`) becomes a drag only after
/// 4 pt of movement, so a click (press and release within 4 pt) never reorders. Once started
/// (`press` cleared) the drag stays started, even if the pointer returns near the press.
pub(crate) fn tab_reorder_allowed(
    press: &mut Option<(f64, f64)>,
    at: (f64, f64),
    scale: f64,
) -> bool {
    match *press {
        None => true,
        Some(p) if tab_drag_started(p, at, scale) => {
            *press = None;
            true
        }
        Some(_) => false,
    }
}

/// The activity or bell dot of a tab on a scheme (D295): the bell dot wins over the activity dot.
#[must_use]
pub(crate) fn tab_dot(inks: impl Into<Inks>, bell: bool, activity: bool) -> Option<u32> {
    if bell {
        Some(chrome::tab_dot_ink(inks, true))
    } else if activity {
        Some(chrome::tab_dot_ink(inks, false))
    } else {
        None
    }
}

/// The narrowest title editor, in points (B-008).
const TAB_EDITOR_MIN_PT: f64 = 120.0;

/// The width of the title editor when no tab cell shows the tab, in points (bugfix-1 D-BF1-31).
const BARLESS_EDITOR_PT: f64 = 220.0;

/// The left edge the editor keeps clear when no tab bar is shown: the window buttons, as the
/// tab bar does (`BAR_LEFT_PT` of the layout).
const BARLESS_LEFT_PT: f64 = 78.0;

/// Where the title editor goes when no tab cell shows the tab (one tab under `tab_bar = "auto"`,
/// or `"never"`): in the title strip, `strip_h` points high, centred over the content beside the
/// sidebar and never over the window buttons (bugfix-1 D-BF1-31). `sidebar` is what the sidebar
/// takes from the left and from the right. `(x, y_top, w, h)` in view points.
pub(crate) fn barless_editor(
    view_w: f64,
    sidebar: (f64, f64),
    strip_h: f64,
) -> (f64, f64, f64, f64) {
    let (from, end) = (sidebar.0, view_w - sidebar.1);
    let left = from.max(BARLESS_LEFT_PT);
    let room = (end - left).max(TAB_EDITOR_MIN_PT);
    let w = BARLESS_EDITOR_PT.min(room);
    let centred = from + (end - from - w) / 2.0;
    (centred.max(left), 0.0, w, strip_h)
}

/// Whether the text a rename commits is the text its editor opened with: nothing is stored then,
/// so an automatic title stays automatic (bugfix-1 D-BF1-32; the sidebar rows' rule,
/// `sidebar::rename::commit_unchanged`).
pub(crate) fn rename_unchanged(opened_with: &str, text: &str) -> bool {
    opened_with.trim() == text.trim()
}

/// The double-click time of the tests (the macOS default); the window uses the system's
/// (`NSEvent.doubleClickInterval`, bugfix-1 D-BF1-44).
#[cfg(test)]
pub(crate) const DOUBLE_CLICK: std::time::Duration = inkterm_core::sidebar::rename::DOUBLE_CLICK;

/// Whether a press on tab `index` at `now` completes a double-click after `last` (D-FIX-15): the
/// same tab within `interval`.
pub(crate) fn is_double_click(
    last: Option<(usize, std::time::Instant)>,
    index: usize,
    now: std::time::Instant,
    interval: std::time::Duration,
) -> bool {
    last.is_some_and(|(i, t)| i == index && now.saturating_duration_since(t) <= interval)
}

/// Whether a press on the empty part of the title-bar band at `now` completes a double-click
/// after the press at `last` (bugfix-1 D-BF1-42).
pub(crate) fn is_band_double(
    last: Option<std::time::Instant>,
    now: std::time::Instant,
    interval: std::time::Duration,
) -> bool {
    last.is_some_and(|t| now.saturating_duration_since(t) <= interval)
}

/// Whether a press at `y_pt` points from the top of the window is in the title strip of a window
/// that shows no tab bar: the top `strip_pt` points. Never in full screen, where there is no
/// title bar, and never in the hotkey window (bugfix-1 D-BF1-41).
pub(crate) fn in_title_strip(y_pt: f64, strip_pt: f64, bar: bool, plain_window: bool) -> bool {
    plain_window && !bar && y_pt >= 0.0 && y_pt < strip_pt
}

impl Win {
    /// Hides the window's title text: AppKit draws it in a text field over the band, and the
    /// owner wants no text over the sheet there. The title itself (Window menu, Mission
    /// Control, accessibility) is still set. The field also took the presses meant for the
    /// tabs and the band under it (bugfix-1 D-BF1-43).
    pub(crate) fn sync_title_text(&self) {
        if let Some(window) = crate::hotkey_panel::ns_window(&self.window) {
            inkterm_macos::titlebar::set_title_shown(&window, false);
        }
    }

    /// A left press on the empty part of the title-bar band: the second press of a double-click
    /// runs the user's title-bar action, any other press starts the system's window drag
    /// (bugfix-1 D-BF1-41, D-BF1-42).
    pub(crate) fn band_press(&mut self, now: std::time::Instant) {
        use inkterm_macos::titlebar;
        let Some(window) = crate::hotkey_panel::ns_window(&self.window) else {
            return;
        };
        let double = is_band_double(self.last_band_click, now, titlebar::double_click_interval());
        #[cfg(feature = "e2e-hooks")]
        {
            self.band_counts.0 += 1;
            self.band_counts.1 += u32::from(double);
        }
        if double {
            self.last_band_click = None;
            titlebar::run(&window, titlebar::double_click_action());
        } else {
            self.last_band_click = Some(now);
            let _ = titlebar::drag(&window);
        }
    }

    /// Opens the inline rename of tab `index`, its text starting at the current label, in an
    /// editor over the label (D-FIX-15). `false` when there is no such tab or no editor view.
    pub(crate) fn begin_tab_rename(&mut self, index: usize) -> bool {
        let Some(tab) = self.model.tab_at(index) else {
            return false;
        };
        let id = tab.id;
        let text = match tab.title() {
            Some(t) => t.to_owned(),
            None => self.tab_label(tab),
        };
        // A row rename open in the sidebar ends first: its pending commit would take this text.
        self.sidebar_rename = None;
        self.close_tab_editor();
        self.tab_rename = Some(crate::layout::window::TabRename {
            tab: id,
            text: text.clone(),
        });
        if !self.open_tab_editor(index, &text) {
            self.tab_rename = None;
            return false;
        }
        self.force_frame = true;
        self.window.request_redraw();
        true
    }

    /// Places the editor over the label of tab `index` (view points, flipped to the view's axis).
    fn open_tab_editor(&mut self, index: usize, text: &str) -> bool {
        let Some(cell) = self
            .model
            .tab_cells()
            .into_iter()
            .find(|c| c.index == index)
        else {
            // No bar: the editor sits in the title strip.
            let scale = self.window.scale_factor();
            let view_w = f64::from(self.window.inner_size().width) / scale;
            let at = barless_editor(
                view_w,
                self.model.sidebar_insets_pt(),
                f64::from(inkterm_render::model::geometry::TITLEBAR_PT),
            );
            return self.open_editor_at(at, text);
        };
        let scale = self.window.scale_factor();
        let r = cell.rect;
        let (x, y_top) = (f64::from(r.x) / scale, f64::from(r.y) / scale);
        let (w, h) = (f64::from(r.w) / scale, f64::from(r.h) / scale);
        self.open_editor_at((x, y_top, w.max(TAB_EDITOR_MIN_PT), h), text)
    }

    /// Opens the editor over `(x, y_top, w, h)` (view points, `y_top` from the top of the view)
    /// showing `text`, under a new generation. Shared by the tab bar and the sidebar rows.
    pub(super) fn open_editor_at(&mut self, at: (f64, f64, f64, f64), text: &str) -> bool {
        let Some(ptr) = crate::responder::ns_view(&self.window) else {
            return false;
        };
        // SAFETY: winit's AppKit content view of this window, alive while the window is; this is
        // the main thread's event loop.
        let view: &objc2_app_kit::NSView = unsafe { ptr.cast().as_ref() };
        let rect = crate::tab_editor::editor_rect(
            at.0,
            at.1,
            at.2,
            at.3,
            view.bounds().size.height,
            view.isFlipped(),
        );
        self.tab_editor_gen += 1;
        self.tab_editor = crate::tab_editor::TabEditor::open(
            self.window.id(),
            self.proxy.clone(),
            self.tab_editor_gen,
            view,
            rect,
            text,
        );
        self.tab_editor.is_some()
    }

    /// Whether the open editor is generation `generation`: an end event of an older editor (sent
    /// after its field was removed) must not commit or cancel a newer rename.
    pub(crate) fn is_tab_editor(&self, generation: u64) -> bool {
        self.tab_editor
            .as_ref()
            .is_some_and(|e| e.generation() == generation)
    }

    /// Removes the inline editor, if one is open.
    pub(super) fn close_tab_editor(&mut self) {
        if let Some(editor) = self.tab_editor.take() {
            editor.close();
        }
    }

    /// Enter in the rename field: commits `text` (empty restores the automatic title). `false`
    /// when no rename was open (D-FIX-15).
    pub(crate) fn commit_tab_rename(&mut self, text: &str) -> bool {
        self.close_tab_editor();
        // The one editor also serves the sidebar rows (FR-SB-9, D-SB-w).
        if let Some(open) = self.sidebar_rename.take() {
            return self.commit_sidebar_rename(open, text);
        }
        let Some(edit) = self.tab_rename.take() else {
            return false;
        };
        if rename_unchanged(&edit.text, text) {
            self.force_frame = true;
            self.window.request_redraw();
            return false;
        }
        let renamed = self
            .model
            .rename_tab(edit.tab, crate::layout::window::rename_value(text));
        // A tab label changed: the sidebar's view and its cached deadline follow (FR-SB-16 R1, R3).
        self.model.sidebar_rev += 1;
        self.sidebar_paint.mark_dirty();
        self.force_frame = true;
        self.window.request_redraw();
        renamed
    }

    /// Escape, or focus lost, in the rename field: drops the edit and keeps the title (D-FIX-15).
    pub(crate) fn cancel_tab_rename(&mut self) -> bool {
        self.close_tab_editor();
        let was_open = self.tab_rename.take().is_some() | self.sidebar_rename.take().is_some();
        if was_open {
            self.force_frame = true;
            self.window.request_redraw();
        }
        was_open
    }

    /// Label of a tab: its rename, else the host of the focused pane, its OSC 0/2 title, or the
    /// process.
    pub(crate) fn tab_label(&self, tab: &Tab) -> String {
        if let Some(t) = tab.title() {
            return t.to_owned();
        }
        let Some(p) = self.pane_ref(tab.focused()) else {
            return String::new();
        };
        if let Some(name) = p.host_name() {
            return name.to_owned();
        }
        if let Some(t) = &p.title {
            return t.clone();
        }
        never_focused_label(&p.auto_title, || {
            cached_process(&p.label_cache, Instant::now(), || {
                p.term
                    .foreground_job()
                    .or_else(|| p.term.child_pid())
                    .and_then(macos::process_name)
            })
        })
    }

    /// Scale and cell size for the chrome layouts.
    pub(super) fn chrome_metrics(&self) -> Metrics {
        Metrics {
            scale: self.panes.active().geo.scale,
            cell_w: self.panes.active().geo.cell_w,
            cell_h: self.panes.active().geo.cell_h,
        }
    }

    /// The chrome layer of this frame, back to front: the tab bar while it is shown, the quick
    /// bar, the search pill of the focused pane, the banner, the weather and its buttons.
    pub(crate) fn chrome(&self) -> Chrome {
        let mut ch = Chrome::new();
        let m = self.chrome_metrics();
        self.sidebar_chrome(&mut ch, &m);
        self.tab_bar_chrome(&mut ch, &m);
        self.games_chrome(&mut ch, &m);
        self.scrollbar_chrome(&mut ch);
        self.quick_chrome(&mut ch, &m);
        self.pill_chrome(&mut ch, &m);
        self.banner_chrome(&mut ch, &m);
        // The game hides the weather and its buttons while it has the lamp (its state stays).
        if let Some(area) = self.weather_area().filter(|_| !self.game.owns_lamp()) {
            self.sky.chrome(&mut ch, &m, &area, self.eff().scheme());
            super::weather::button_chrome(
                &mut ch,
                &m,
                &area,
                self.opts_layout.effects.weather,
                self.weather_hover,
            );
            if self.clear_shown() {
                super::weather::clear_chrome(&mut ch, &m, &area, self.clear_hover);
            }
        }
        self.game_chrome(&mut ch, &m);
        self.blast_chrome(&mut ch, &m);
        self.glass_chrome(&mut ch, &m);
        ch
    }

    fn tab_bar_chrome(&self, ch: &mut Chrome, m: &Metrics) {
        let Some(bar) = self.model.computed().and_then(|c| c.tab_bar) else {
            return;
        };
        let active = self.model.active_index();
        let tabs = self
            .model
            .tab_cells()
            .into_iter()
            .filter_map(|cell| {
                let tab = self.model.tab_at(cell.index)?;
                let dot = tab_dot(self.eff().inks(), tab.bell, tab.activity);
                Some(TabSpec {
                    rect: px_rect(cell.rect),
                    close: px_rect(cell.close),
                    label: self.tab_label(tab),
                    active: cell.index == active,
                    hover: self.hover_tab == Some(cell.index),
                    dot,
                })
            })
            .collect();
        let eff = self.eff();
        // The sheet's albedo and default ink (D307, D315): the chrome shader lights the bar.
        let spec = TabBarSpec {
            bar: px_rect(bar),
            paper: srgb_u32(eff.theme.paper),
            ink: srgb_u32(eff.default_ink()),
            tabs,
        };
        chrome::tab_bar_scheme(ch, m, &spec, eff.inks());
    }
}

#[cfg(test)]
mod drop_tests {
    //! TS-6 (D-BF2-13): the drop point is taken to screen points once and every window's frame
    //! is compared in points.

    use super::{DropFrame, DropTarget, local_point, pick_drop_target, screen_points};

    /// A usable, not key window whose frame `origin` and `size` are in its own physical px.
    fn frame(origin: (f64, f64), size: (f64, f64), scale: f64) -> DropFrame {
        let (x, y) = screen_points(origin, scale);
        let (w, h) = screen_points(size, scale);
        DropFrame {
            rect: (x, y, w, h),
            scale,
            usable: true,
            key: false,
        }
    }

    #[test]
    fn a_drop_over_the_second_window_targets_the_second_window() {
        // A Retina window at physical (0,0) 1600x1200 (800x600 pt) and a 1x window at physical
        // (2000,0): in screen points the second one starts at x = 2000.
        let retina = frame((0.0, 0.0), (1600.0, 1200.0), 2.0);
        let plain = frame((2000.0, 0.0), (800.0, 600.0), 1.0);
        let frames = [retina, plain];
        // The drag ends over the 1x window's tab bar: physical (4120, 28) in the Retina source
        // window's space, 2060x14 in screen points.
        let drop = screen_points((4120.0, 28.0), 2.0);
        assert_eq!(pick_drop_target(&frames, drop), DropTarget::Window(1));
        // Over the first window instead: 100 pt from its left edge, 50 pt down.
        let drop = screen_points((200.0, 100.0), 2.0);
        assert_eq!(pick_drop_target(&frames, drop), DropTarget::Window(0));
        // Past both windows and past their right edges: a tear-off.
        let drop = screen_points((5600.0, 28.0), 2.0);
        assert_eq!(pick_drop_target(&frames, drop), DropTarget::NewWindow);
        // A window's own frame keeps its size in points whatever its scale.
        assert_eq!(plain.rect, (2000.0, 0.0, 800.0, 600.0));
        assert_eq!(retina.rect, (0.0, 0.0, 800.0, 600.0));
    }

    #[test]
    fn the_tab_slot_under_a_drop_is_a_physical_point_inside_the_window() {
        // The point 200x40 pt into the content at 2x is physical (400, 80) there.
        assert_eq!(
            local_point((300.0, 140.0), (100.0, 100.0), 2.0),
            (400.0, 80.0)
        );
        assert_eq!(
            local_point((300.0, 140.0), (100.0, 100.0), 1.0),
            (200.0, 40.0)
        );
    }
}

#[cfg(test)]
mod rename_tests {
    use super::{barless_editor, in_title_strip, is_band_double, rename_unchanged};
    use std::time::{Duration, Instant};

    #[test]
    fn the_title_strip_is_the_top_of_a_plain_window_without_a_bar() {
        assert!(in_title_strip(0.0, 28.0, false, true));
        assert!(in_title_strip(27.9, 28.0, false, true));
        assert!(!in_title_strip(28.0, 28.0, false, true), "below the strip");
        assert!(
            !in_title_strip(5.0, 28.0, true, true),
            "the tab bar owns it"
        );
        assert!(
            !in_title_strip(5.0, 28.0, false, false),
            "full screen, hotkey"
        );
    }

    #[test]
    fn a_band_double_click_is_two_presses_within_the_interval() {
        let t0 = Instant::now();
        let i = Duration::from_millis(300);
        assert!(!is_band_double(None, t0, i));
        assert!(is_band_double(Some(t0), t0 + i, i));
        assert!(!is_band_double(
            Some(t0),
            t0 + i + Duration::from_millis(1),
            i
        ));
    }

    #[test]
    fn the_editor_without_a_bar_is_centred_in_the_title_strip() {
        // 900 pt wide, no sidebar: centred.
        assert_eq!(
            barless_editor(900.0, (0.0, 0.0), 28.0),
            (340.0, 0.0, 220.0, 28.0)
        );
        // The 40 pt strip of the sidebar: centred over the content right of it.
        assert_eq!(
            barless_editor(900.0, (40.0, 0.0), 28.0),
            (360.0, 0.0, 220.0, 28.0)
        );
        // A sidebar at the right side: centred left of it.
        assert_eq!(
            barless_editor(900.0, (0.0, 220.0), 28.0),
            (230.0, 0.0, 220.0, 28.0)
        );
        // A narrow window: never over the window buttons, never narrower than the minimum.
        assert_eq!(
            barless_editor(250.0, (0.0, 0.0), 28.0),
            (78.0, 0.0, 172.0, 28.0)
        );
        assert_eq!(
            barless_editor(150.0, (0.0, 0.0), 28.0),
            (78.0, 0.0, 120.0, 28.0)
        );
    }

    #[test]
    fn a_rename_that_keeps_the_opening_text_changes_nothing() {
        assert!(rename_unchanged("zsh", "zsh"));
        assert!(rename_unchanged("zsh", " zsh "));
        assert!(!rename_unchanged("zsh", "build"));
        assert!(!rename_unchanged("zsh", ""));
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn process_lookup_is_cached_for_one_second() {
        use std::cell::{Cell, RefCell};
        let cache = RefCell::new(None);
        let calls = Cell::new(0);
        let t0 = Instant::now();
        let fetch = || {
            calls.set(calls.get() + 1);
            Some("zsh".to_owned())
        };
        assert_eq!(cached_process(&cache, t0, fetch).as_deref(), Some("zsh"));
        assert_eq!(
            cached_process(&cache, t0 + LABEL_TTL / 2, fetch).as_deref(),
            Some("zsh")
        );
        assert_eq!(calls.get(), 1, "inside the TTL the cache answers");
        assert_eq!(
            cached_process(&cache, t0 + LABEL_TTL, fetch).as_deref(),
            Some("zsh")
        );
        assert_eq!(calls.get(), 2, "after the TTL it looks again");
    }

    #[test]
    fn the_tab_reorder_waits_for_four_points() {
        // Scale 2: 4 pt = 8 px.
        let mut press = Some((100.0, 10.0));
        // A click (movement within 4 pt) never reorders and keeps waiting.
        assert!(!tab_reorder_allowed(&mut press, (100.0, 10.0), 2.0));
        assert!(!tab_reorder_allowed(&mut press, (106.0, 10.0), 2.0));
        assert!(press.is_some());
        // 4 pt or more starts the drag, which then stays started near the press too.
        assert!(tab_reorder_allowed(&mut press, (108.0, 10.0), 2.0));
        assert_eq!(press, None);
        assert!(tab_reorder_allowed(&mut press, (101.0, 10.0), 2.0));
        // No press recorded (a drag already started): allowed.
        assert!(tab_reorder_allowed(&mut None, (0.0, 0.0), 2.0));
    }

    #[test]
    fn background_tab_shows_its_process_name_not_the_default_title() {
        // A pane never focused in this window still has the default title: the process name
        // stands in, and the process is not asked when a title was computed.
        assert_eq!(
            never_focused_label(DEFAULT_TITLE, || Some("zsh".to_owned())),
            "zsh"
        );
        assert_eq!(never_focused_label(DEFAULT_TITLE, || None), DEFAULT_TITLE);
        assert_eq!(
            never_focused_label("vim — src", || panic!("not asked")),
            "vim — src"
        );
    }
}

#[cfg(test)]
mod dot_tests {
    //! D295: the tab bar's activity and bell dots use the AA inks of the scheme's palette.

    use super::*;
    use inkterm_render::model::look::Scheme;

    #[test]
    fn paper_dots_are_the_d295_inks() {
        assert_eq!(
            tab_dot(Scheme::Paper, true, false),
            Some(0x008A_2216),
            "bell: red"
        );
        assert_eq!(
            tab_dot(Scheme::Paper, false, true),
            Some(0x006A_4A12),
            "activity: yellow"
        );
    }

    #[test]
    fn the_bell_wins_over_the_activity_and_no_flag_means_no_dot() {
        assert_eq!(
            tab_dot(Scheme::Paper, true, true),
            tab_dot(Scheme::Paper, true, false)
        );
        assert_eq!(tab_dot(Scheme::Paper, false, false), None);
        assert_eq!(tab_dot(Scheme::Night, false, false), None);
    }

    #[test]
    fn night_dots_differ_from_paper_and_are_not_the_old_fixed_colours() {
        let night_bell = tab_dot(Scheme::Night, true, false);
        assert!(night_bell.is_some());
        assert_ne!(night_bell, tab_dot(Scheme::Paper, true, false));
        assert_ne!(tab_dot(Scheme::Paper, true, false), Some(chrome::RED));
        assert_ne!(tab_dot(Scheme::Paper, false, true), Some(chrome::AMBER));
    }
}
