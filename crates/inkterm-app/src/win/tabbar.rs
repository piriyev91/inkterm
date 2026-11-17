//! The tab bar as chrome items (SPEC 3.9): a paper bar merged into the transparent title bar,
//! tabs as slightly darker pills, titles in ink, an activity dot on background output and a
//! close button on the active or hovered tab.

use super::Win;
use crate::layout::geom::PxRect;
use crate::layout::tab::Tab;
use crate::macos;
use inkterm_render::chrome::{self, Metrics, TabBarSpec, TabSpec};
use inkterm_render::model::geometry::Rect;
use inkterm_render::model::look::{INK_BLACK, ThemeKind};
use inkterm_render::window::Chrome;

/// Paper albedo of the themes (sRGB), as in `sync_palette`.
fn paper(theme: ThemeKind) -> u32 {
    match theme {
        ThemeKind::Lamp => 0xEA_DB_D0,
        ThemeKind::Daylight => 0xEF_E6_D6,
    }
}

/// A layout rectangle as a render rectangle.
pub(super) fn px_rect(r: PxRect) -> Rect {
    Rect {
        x0: r.x as f32,
        y0: r.y as f32,
        x1: r.right() as f32,
        y1: r.bottom() as f32,
    }
}

impl Win {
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
        p.proc_name
            .get_or_init(|| {
                p.term
                    .child_pid()
                    .and_then(macos::process_name)
                    .unwrap_or_else(|| "shell".to_owned())
            })
            .clone()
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
        let spec = TabBarSpec {
            bar: px_rect(bar),
            paper: paper(self.look.theme),
            ink: INK_BLACK,
            tabs,
        };
        chrome::tab_bar(ch, m, &spec);
    }
}
