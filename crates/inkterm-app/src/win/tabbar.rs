//! The tab bar as chrome items (SPEC 3.9): a paper bar merged into the transparent title bar,
//! tabs as slightly darker pills, titles in ink, an activity dot on background output and a
//! close button on the active or hovered tab.

use super::{DEFAULT_TITLE, Win, srgb_u32};
use crate::layout::geom::PxRect;
use crate::layout::tab::Tab;
use crate::macos;
use inkterm_render::chrome::{self, Metrics, TabBarSpec, TabSpec};
use inkterm_render::model::geometry::Rect;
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
#[allow(
    dead_code,
    reason = "B-009 seam, deferred (D-FIX-DEFER-B009): wired with the sidebar slot-transfer API (WP-SB6)"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DropTarget {
    /// Into the window at this index of the frame list.
    Window(usize),
    /// Into a new window placed at the drop point.
    NewWindow,
}

/// The target of a tab dropped at `point` (physical px from the frame list's origin) given the
/// frames `(x, y, width, height)` of the other windows: the first frame holding the point, else
/// a new window (B-009).
#[allow(
    dead_code,
    reason = "B-009 seam, deferred (D-FIX-DEFER-B009): wired with the sidebar slot-transfer API (WP-SB6)"
)]
#[must_use]
pub(crate) fn tab_drop_target(
    window_frames: &[(f64, f64, f64, f64)],
    point: (f64, f64),
) -> DropTarget {
    window_frames
        .iter()
        .position(|&(x, y, w, h)| {
            point.0 >= x && point.0 < x + w && point.1 >= y && point.1 < y + h
        })
        .map_or(DropTarget::NewWindow, DropTarget::Window)
}

/// The narrowest title editor, in points (B-008).
const TAB_EDITOR_MIN_PT: f64 = 120.0;

/// Two presses on one tab label within this time are a double-click (D-FIX-15).
pub(crate) const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(500);

/// Whether a press on tab `index` at `now` completes a double-click after `last` (D-FIX-15).
pub(crate) fn is_double_click(
    last: Option<(usize, std::time::Instant)>,
    index: usize,
    now: std::time::Instant,
) -> bool {
    last.is_some_and(|(i, t)| i == index && now.saturating_duration_since(t) <= DOUBLE_CLICK)
}

impl Win {
    /// Opens the inline rename of tab `index`, its text starting at the current label, in an
    /// editor over the label (D-FIX-15). `false` when there is no such tab or no editor view.
    pub(crate) fn begin_tab_rename(&mut self, index: usize) -> bool {
        let Some(tab) = self.model.window.tabs().get(index) else {
            return false;
        };
        let id = tab.id;
        let text = match tab.title() {
            Some(t) => t.to_owned(),
            None => self.tab_label(tab),
        };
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
            return false;
        };
        let Some(ptr) = crate::responder::ns_view(&self.window) else {
            return false;
        };
        let scale = self.window.scale_factor();
        let r = cell.rect;
        let (x, y_top) = (f64::from(r.x) / scale, f64::from(r.y) / scale);
        let (w, h) = (f64::from(r.w) / scale, f64::from(r.h) / scale);
        // SAFETY: winit's AppKit content view of this window, alive while the window is; this is
        // the main thread's event loop.
        let view: &objc2_app_kit::NSView = unsafe { ptr.cast().as_ref() };
        let rect = crate::tab_editor::editor_rect(
            x,
            y_top,
            w.max(TAB_EDITOR_MIN_PT),
            h,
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
    fn close_tab_editor(&mut self) {
        if let Some(editor) = self.tab_editor.take() {
            editor.close();
        }
    }

    /// Enter in the rename field: commits `text` (empty restores the automatic title). `false`
    /// when no rename was open (D-FIX-15).
    pub(crate) fn commit_tab_rename(&mut self, text: &str) -> bool {
        self.close_tab_editor();
        let Some(edit) = self.tab_rename.take() else {
            return false;
        };
        let renamed = self
            .model
            .window
            .rename(edit.tab, crate::layout::window::rename_value(text));
        self.force_frame = true;
        self.window.request_redraw();
        renamed
    }

    /// Escape, or focus lost, in the rename field: drops the edit and keeps the title (D-FIX-15).
    pub(crate) fn cancel_tab_rename(&mut self) -> bool {
        self.close_tab_editor();
        let was_open = self.tab_rename.take().is_some();
        if was_open {
            self.force_frame = true;
            self.window.request_redraw();
        }
        was_open
    }

    /// Label of a tab: its rename, else the focused pane's OSC 0/2 title, else the process.
    fn tab_label(&self, tab: &Tab) -> String {
        if let Some(t) = tab.title() {
            return t.to_owned();
        }
        let Some(p) = self.pane_ref(tab.focused()) else {
            return String::new();
        };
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
            scale: self.geo.scale,
            cell_w: self.geo.cell_w,
            cell_h: self.geo.cell_h,
        }
    }

    /// The chrome layer of this frame, back to front: the tab bar while it is shown, the quick
    /// bar, the search pill of the focused pane, the banner.
    pub(crate) fn chrome(&self) -> Chrome {
        let mut ch = Chrome::new();
        let m = self.chrome_metrics();
        self.tab_bar_chrome(&mut ch, &m);
        self.scrollbar_chrome(&mut ch);
        self.quick_chrome(&mut ch, &m);
        self.pill_chrome(&mut ch, &m);
        self.banner_chrome(&mut ch, &m);
        ch
    }

    fn tab_bar_chrome(&self, ch: &mut Chrome, m: &Metrics) {
        let Some(bar) = self.model.computed().and_then(|c| c.tab_bar) else {
            return;
        };
        let active = self.model.window.active_index();
        let tabs = self
            .model
            .tab_cells()
            .into_iter()
            .filter_map(|cell| {
                let tab = self.model.window.tabs().get(cell.index)?;
                let dot = if tab.bell {
                    Some(chrome::RED)
                } else if tab.activity {
                    Some(chrome::AMBER)
                } else {
                    None
                };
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
        chrome::tab_bar_scheme(ch, m, &spec, eff.scheme());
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
