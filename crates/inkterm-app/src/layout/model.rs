//! Headless model of one window's workspace: the tabs and split trees, the per-pane geometry
//! and PTY sizes derived from the window size, hit testing and the tab bar cells. The window
//! glue ([`crate::win`]) owns one and applies what it reports (PTY resizes, new geometry), so
//! routing, closing and sizing run in tests without a GPU (T-LAYOUT).

use super::geom::{Direction, PxRect};
use super::min_pane_size;
use super::tab::{Computed, Tab, TabId, Viewport};
use super::tree::PaneId;
use super::window::{Closed, TabBarMode, Window, WindowId};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, Rect};
use inkterm_render::window::MAX_PANES;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

// D123: the pane geometry (renderer clip) and the PTY size use the terminal's minimum grid.
const _: () =
    assert!(inkterm_render::model::geometry::MIN_GRID_COLS == inkterm_term::MIN_COLS as u32);

/// Process wide id counter: pane, tab and window ids never repeat, so `INKTERM_PANE_ID` and
/// the renderer's pane ids are unique across windows.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn alloc_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// Width reserved at the left of the tab bar for the traffic lights (pt).
const BAR_LEFT_PT: f64 = 78.0;
/// Right margin of the tab bar (pt).
const BAR_RIGHT_PT: f64 = 12.0;
/// Tab width range (pt) and the gap between tabs.
const TAB_MIN_PT: f64 = 90.0;
const TAB_MAX_PT: f64 = 220.0;
const TAB_GAP_PT: f64 = 4.0;
/// Close button size and inset (pt).
const CLOSE_PT: f64 = 16.0;

/// Window size and look inputs of the layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Metrics {
    pub scale: f64,
    pub width_px: u32,
    pub height_px: u32,
    pub cell_w: u32,
    pub cell_h: u32,
    pub desk_margin_pt: f64,
    pub title_inset_pt: f64,
    /// `window.padding` in points.
    pub padding_pt: f32,
}

/// Last size sent to a PTY: columns, rows, cell width, cell height.
pub(crate) type PtySize = (u16, u16, u16, u16);

/// A pane's laid-out sheet and grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PaneGeo {
    pub id: PaneId,
    pub geo: Geometry,
}

/// What a relayout changed.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Relayout {
    /// Geometry of every visible pane of the active tab.
    pub geos: Vec<PaneGeo>,
    /// Panes whose PTY size must be sent (visible ones whose grid changed). Hidden panes
    /// (siblings of a zoomed pane, other tabs) keep their size.
    pub resize: Vec<(PaneId, PtySize)>,
}

/// A tab bar cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TabCell {
    pub index: usize,
    pub rect: PxRect,
    pub close: PxRect,
}

/// What a click on the tab bar hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabHit {
    Select(usize),
    Close(usize),
}

/// What lies under a window pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    TabBar,
    Divider,
    Pane(PaneId),
    /// Bare desk (outside every sheet, divider and the tab bar): input is dropped.
    Desk,
}

/// Why a split was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SplitRefused {
    /// The window already draws [`MAX_PANES`] panes.
    TooMany,
    /// The panes would fall below the minimum size.
    TooSmall,
}

pub(crate) struct Model {
    pub window: Window,
    pub metrics: Metrics,
    pub tab_bar: TabBarMode,
    /// Sizes last sent to each pane's PTY.
    sizes: HashMap<PaneId, PtySize>,
    computed: Option<Computed>,
}

impl Model {
    /// A window with one tab and one pane.
    pub(crate) fn new(metrics: Metrics, tab_bar: TabBarMode) -> (Self, PaneId) {
        let pane = PaneId(alloc_id());
        let window = Window::new(WindowId(alloc_id()), Tab::new(TabId(alloc_id()), pane));
        (
            Self {
                window,
                metrics,
                tab_bar,
                sizes: HashMap::new(),
                computed: None,
            },
            pane,
        )
    }

    pub(crate) fn tab_bar_visible(&self) -> bool {
        self.tab_bar.visible(self.window.tabs().len())
    }

    /// Sets `window.tab_bar` for this window. The caller lays the window out again (the layout
    /// depends on whether the bar is shown).
    pub(crate) fn set_tab_bar_mode(&mut self, mode: TabBarMode) {
        self.tab_bar = mode;
    }

    pub(crate) fn viewport(&self) -> Viewport {
        let m = &self.metrics;
        let scale = m.scale.max(0.5);
        let bar = self.tab_bar_visible();
        let mut vp = Viewport::new(
            f64::from(m.width_px) / scale,
            f64::from(m.height_px) / scale,
            scale,
        );
        vp.desk_margin = m.desk_margin_pt;
        // 3.9 (owner): the tab bar is merged into the transparent title bar, so with the bar
        // the strip is the bar and no separate inset is kept above it.
        vp.title_inset = if bar { 0.0 } else { m.title_inset_pt };
        vp.tab_bar = bar;
        vp.min_pane = min_pane_size(
            f64::from(m.cell_w) / scale,
            f64::from(m.cell_h) / scale,
            f64::from(m.padding_pt),
        );
        vp
    }

    #[allow(
        clippy::expect_used,
        reason = "invariant: a window keeps at least one tab while it exists"
    )]
    pub(crate) fn active(&self) -> &Tab {
        // A window always holds at least one tab while the model lives.
        self.window.active_tab().expect("window has a tab")
    }

    pub(crate) fn focused(&self) -> PaneId {
        self.active().focused()
    }

    /// Every pane of every tab.
    pub(crate) fn all_panes(&self) -> Vec<PaneId> {
        self.window.tabs().iter().flat_map(Tab::panes).collect()
    }

    /// Lays the active tab out. Reports the geometry of the visible panes and the PTY
    /// resizes that follow.
    pub(crate) fn relayout(&mut self, opts: LayoutOpts) -> Relayout {
        let vp = self.viewport();
        let computed = self.active().layout(&vp);
        let mut out = Relayout::default();
        for p in &computed.panes {
            let geo = self.pane_geometry(p.px, opts);
            let size = self.pty_size_of(&geo);
            if self.sizes.insert(p.pane, size) != Some(size) {
                out.resize.push((p.pane, size));
            }
            out.geos.push(PaneGeo { id: p.pane, geo });
        }
        self.computed = Some(computed);
        // Background tabs follow the window size too, so their programs reflow before the
        // tab is shown. A zoomed tab lays out only its zoomed pane (siblings keep their size).
        let active = self.window.active_index();
        for (i, tab) in self.window.tabs().iter().enumerate() {
            if i == active {
                continue;
            }
            for p in tab.layout(&vp).panes {
                let geo = self.pane_geometry(p.px, opts);
                let size = self.pty_size_of(&geo);
                if self.sizes.insert(p.pane, size) != Some(size) {
                    out.resize.push((p.pane, size));
                }
            }
        }
        out
    }

    fn pane_geometry(&self, r: PxRect, opts: LayoutOpts) -> Geometry {
        let m = self.metrics;
        let sheet = Rect {
            x0: r.x as f32,
            y0: r.y as f32,
            x1: r.right() as f32,
            y1: r.bottom() as f32,
        };
        Geometry::for_pane(
            m.width_px,
            m.height_px,
            sheet,
            m.scale as f32,
            m.cell_w,
            m.cell_h,
            opts,
        )
    }

    fn pty_size_of(&self, geo: &Geometry) -> PtySize {
        (
            u16::try_from(geo.cols).unwrap_or(u16::MAX),
            u16::try_from(geo.rows).unwrap_or(u16::MAX),
            self.metrics.cell_w as u16,
            self.metrics.cell_h as u16,
        )
    }

    pub(crate) fn computed(&self) -> Option<&Computed> {
        self.computed.as_ref()
    }

    /// Last PTY size of a pane.
    #[cfg(test)]
    pub(crate) fn pty_size(&self, pane: PaneId) -> Option<PtySize> {
        self.sizes.get(&pane).copied()
    }

    /// Forgets a closed pane.
    pub(crate) fn forget(&mut self, pane: PaneId) {
        self.sizes.remove(&pane);
    }

    /// The visible pane under a window pixel (dividers and the tab bar belong to no pane).
    pub(crate) fn hit(&self, x: f64, y: f64) -> Option<PaneId> {
        let (px, py) = (x.floor() as i32, y.floor() as i32);
        self.computed
            .as_ref()?
            .panes
            .iter()
            .find(|p| p.px.contains(px, py))
            .map(|p| p.pane)
    }

    /// What a window pixel is: the tab bar, a divider, a pane or bare desk.
    pub(crate) fn target_at(&self, x: f64, y: f64) -> Target {
        if self.in_tab_bar(x, y) {
            return Target::TabBar;
        }
        let s = self.metrics.scale.max(0.5);
        if self
            .computed
            .as_ref()
            .is_some_and(|c| c.hit_divider(x / s, y / s).is_some())
        {
            return Target::Divider;
        }
        self.hit(x, y).map_or(Target::Desk, Target::Pane)
    }

    /// Splits the focused pane; the new pane is focused by the tab.
    pub(crate) fn split(&mut self, dir: Direction) -> Result<PaneId, SplitRefused> {
        let vp = self.viewport();
        if self.pane_count() >= MAX_PANES {
            return Err(SplitRefused::TooMany);
        }
        if !self.active().can_split(dir, &vp) {
            return Err(SplitRefused::TooSmall);
        }
        let pane = PaneId(alloc_id());
        let ok = self
            .window
            .active_tab_mut()
            .is_some_and(|t| t.split(dir, pane));
        if ok {
            Ok(pane)
        } else {
            Err(SplitRefused::TooSmall)
        }
    }

    /// New tab with one pane, activated.
    pub(crate) fn new_tab(&mut self) -> Result<PaneId, SplitRefused> {
        if self.pane_count() >= MAX_PANES {
            return Err(SplitRefused::TooMany);
        }
        let pane = PaneId(alloc_id());
        self.window.push_tab(Tab::new(TabId(alloc_id()), pane));
        Ok(pane)
    }

    /// Panes of the whole window (the renderer holds buffers for each, up to [`MAX_PANES`]).
    pub(crate) fn pane_count(&self) -> usize {
        self.window.tabs().iter().map(|t| t.panes().len()).sum()
    }

    /// Closes a pane (the last one closes its tab, the last tab the window).
    pub(crate) fn close_pane(&mut self, pane: PaneId) -> Option<Closed> {
        let tab = self.window.tab_of(pane)?.id;
        match self.window.tab_mut(tab)?.close_pane(pane) {
            super::tab::PaneClose::Closed => {
                self.forget(pane);
                Some(Closed::Pane(tab))
            }
            super::tab::PaneClose::LastPane => self.close_tab(tab),
            super::tab::PaneClose::NotFound => None,
        }
    }

    /// Closes a tab; the window's last tab leaves the window empty (`Closed::Window`).
    pub(crate) fn close_tab(&mut self, tab: TabId) -> Option<Closed> {
        let panes = self.window.tab(tab)?.panes();
        if self.window.tabs().len() == 1 {
            for p in panes {
                self.forget(p);
            }
            return Some(Closed::Window(self.window.id));
        }
        self.window.remove_tab(tab)?;
        for p in panes {
            self.forget(p);
        }
        Some(Closed::Tab(tab))
    }

    /// The tab bar cells (empty while the bar is hidden).
    pub(crate) fn tab_cells(&self) -> Vec<TabCell> {
        let Some(bar) = self.computed.as_ref().and_then(|c| c.tab_bar) else {
            return Vec::new();
        };
        let s = self.metrics.scale.max(0.5);
        let px = |pt: f64| (pt * s).round() as i32;
        let n = self.window.tabs().len();
        let ni = i32::try_from(n).unwrap_or(i32::MAX);
        let left = bar.x + px(BAR_LEFT_PT);
        let avail = (bar.right() - px(BAR_RIGHT_PT) - left).max(0);
        let gap = px(TAB_GAP_PT);
        let per = if n == 0 {
            0
        } else {
            ((avail - gap * (ni - 1)) / ni).clamp(px(TAB_MIN_PT), px(TAB_MAX_PT))
        };
        let pad = px(4.0);
        let close_sz = px(CLOSE_PT);
        (0..n)
            .map(|i| {
                let x = left + i32::try_from(i).unwrap_or(0) * (per + gap);
                let rect = PxRect::new(x, bar.y + pad, per, (bar.h - 2 * pad).max(1));
                let close = PxRect::new(
                    rect.right() - close_sz - px(6.0),
                    rect.y + (rect.h - close_sz) / 2,
                    close_sz,
                    close_sz,
                );
                TabCell {
                    index: i,
                    rect,
                    close,
                }
            })
            .collect()
    }

    /// What a click at a window pixel hits on the tab bar.
    pub(crate) fn tab_hit(&self, x: f64, y: f64) -> Option<TabHit> {
        let (px, py) = (x.floor() as i32, y.floor() as i32);
        self.tab_cells().into_iter().find_map(|c| {
            if c.close.contains(px, py) {
                Some(TabHit::Close(c.index))
            } else if c.rect.contains(px, py) {
                Some(TabHit::Select(c.index))
            } else {
                None
            }
        })
    }

    /// Whether a window pixel lies in the tab bar strip.
    pub(crate) fn in_tab_bar(&self, x: f64, y: f64) -> bool {
        self.computed
            .as_ref()
            .and_then(|c| c.tab_bar)
            .is_some_and(|b| b.contains(x.floor() as i32, y.floor() as i32))
    }
}

/// Working directory for a new tab or split from a pane's OSC 7 report: a local path that is
/// an existing directory; otherwise the home folder.
pub(crate) fn inherit_cwd(
    reported: Option<(Option<String>, String)>,
    local_hosts: &[String],
) -> Option<PathBuf> {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|h| h.is_absolute())
    };
    let Some((host, path)) = reported else {
        return home();
    };
    let local = host
        .as_deref()
        .is_none_or(|h| h.is_empty() || h == "localhost" || local_hosts.iter().any(|l| l == h));
    let path = PathBuf::from(path);
    if local && path.is_absolute() && std::fs::metadata(&path).is_ok_and(|m| m.is_dir()) {
        Some(path)
    } else {
        home()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> Metrics {
        Metrics {
            scale: 2.0,
            width_px: 2000,
            height_px: 1200,
            cell_w: 18,
            cell_h: 38,
            desk_margin_pt: 0.0,
            title_inset_pt: 28.0,
            padding_pt: 14.0,
        }
    }

    fn opts() -> LayoutOpts {
        LayoutOpts {
            desk_margin_pt: 0.0,
            top_inset_pt: 28.0,
            font_pt: 14.0,
            fixture: true,
            padding_pt: 14.0,
        }
    }

    #[test]
    fn t_layout_hit_test_routes_to_pane() {
        let (mut m, a) = Model::new(metrics(), TabBarMode::Auto);
        let b = m.split(Direction::Right).unwrap();
        m.relayout(opts());
        let c = m.computed().unwrap().clone();
        let ra = c.pane(a).unwrap().px;
        let rb = c.pane(b).unwrap().px;
        assert_eq!(m.hit(f64::from(ra.x + 5), f64::from(ra.y + 5)), Some(a));
        assert_eq!(m.hit(f64::from(rb.x + 5), f64::from(rb.y + 5)), Some(b));
        // The divider gap belongs to no pane.
        assert_eq!(m.hit(f64::from(ra.right() + 1), f64::from(ra.y + 5)), None);
    }

    #[test]
    fn t_layout_close_last_pane_closes_tab_then_window() {
        let (mut m, a) = Model::new(metrics(), TabBarMode::Auto);
        let b = m.new_tab().unwrap();
        assert_eq!(m.window.tabs().len(), 2);
        let tab_b = m.window.tab_of(b).unwrap().id;
        assert_eq!(m.close_pane(b), Some(Closed::Tab(tab_b)));
        assert_eq!(m.window.tabs().len(), 1);
        assert!(matches!(m.close_pane(a), Some(Closed::Window(_))));
    }

    #[test]
    fn t_layout_zoom_hides_siblings_keeps_pty_size() {
        let (mut m, a) = Model::new(metrics(), TabBarMode::Auto);
        let b = m.split(Direction::Right).unwrap();
        let first = m.relayout(opts());
        assert_eq!(first.resize.len(), 2);
        let size_a = m.pty_size(a).unwrap();
        let size_b = m.pty_size(b).unwrap();
        assert!(size_a.0 < 110 && size_b.0 < 110, "split halves the columns");
        // Zoom the focused pane (b): only it is laid out and resized.
        assert!(m.window.active_tab_mut().unwrap().toggle_zoom());
        let zoomed = m.relayout(opts());
        assert_eq!(zoomed.geos.len(), 1);
        assert_eq!(zoomed.resize.len(), 1);
        assert_eq!(zoomed.resize[0].0, b);
        assert!(m.pty_size(b).unwrap().0 > size_b.0);
        assert_eq!(
            m.pty_size(a),
            Some(size_a),
            "hidden sibling keeps its PTY size"
        );
        // Restore: b shrinks back, a is unchanged and not resized again.
        assert!(m.window.active_tab_mut().unwrap().toggle_zoom());
        let back = m.relayout(opts());
        assert_eq!(back.resize.iter().map(|r| r.0).collect::<Vec<_>>(), vec![b]);
        assert_eq!(m.pty_size(b), Some(size_b));
    }

    #[test]
    fn per_pane_pty_size_after_split() {
        let (mut m, a) = Model::new(metrics(), TabBarMode::Auto);
        m.relayout(opts());
        let whole = m.pty_size(a).unwrap();
        let b = m.split(Direction::Down).unwrap();
        let r = m.relayout(opts());
        assert_eq!(r.resize.len(), 2);
        let (sa, sb) = (m.pty_size(a).unwrap(), m.pty_size(b).unwrap());
        assert_eq!(sa.0, whole.0, "a down split keeps the columns");
        assert!(sa.1 < whole.1 && sb.1 < whole.1, "and halves the rows");
    }

    #[test]
    fn tab_bar_hidden_with_one_tab() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        m.relayout(opts());
        assert!(!m.tab_bar_visible());
        assert!(m.tab_cells().is_empty());
        m.new_tab().unwrap();
        m.relayout(opts());
        assert!(m.tab_bar_visible());
        let cells = m.tab_cells();
        assert_eq!(cells.len(), 2);
        let c = cells[1];
        assert_eq!(
            m.tab_hit(f64::from(c.rect.x + 2), f64::from(c.rect.y + 2)),
            Some(TabHit::Select(1))
        );
        assert_eq!(
            m.tab_hit(f64::from(c.close.x + 2), f64::from(c.close.y + 2)),
            Some(TabHit::Close(1))
        );
    }

    #[test]
    fn new_tab_inherits_cwd() {
        let tmp = tempfile::Builder::new()
            .prefix("inkterm-cwd-")
            .tempdir()
            .unwrap();
        let dir = tmp.path().to_path_buf();
        let got = inherit_cwd(Some((None, dir.to_string_lossy().into_owned())), &[]);
        assert_eq!(got.as_deref(), Some(dir.as_path()));
        // A remote host's path is not used.
        let remote = inherit_cwd(
            Some((Some("elsewhere".into()), dir.to_string_lossy().into_owned())),
            &[],
        );
        assert_eq!(remote, std::env::var_os("HOME").map(PathBuf::from));
        // No report: home.
        assert_eq!(
            inherit_cwd(None, &[]),
            std::env::var_os("HOME").map(PathBuf::from)
        );
    }

    #[test]
    fn new_pane_size_is_known_from_the_layout_before_its_child_spawns() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        m.relayout(opts());
        let b = m.split(Direction::Right).unwrap();
        let r = m.relayout(opts());
        let size = r.resize.iter().find(|(p, _)| *p == b).map(|(_, s)| *s);
        assert!(size.is_some(), "the layout reports the new pane's size");
        assert_eq!(size, m.pty_size(b));
    }

    #[test]
    fn new_tab_refused_past_max_panes() {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        for _ in 1..MAX_PANES {
            m.new_tab().unwrap();
        }
        assert_eq!(m.new_tab(), Err(SplitRefused::TooMany));
        assert_eq!(m.window.tabs().len(), MAX_PANES);
    }

    #[test]
    fn press_on_desk_is_classified_as_desk() {
        let (mut m, a) = Model::new(metrics(), TabBarMode::Auto);
        let b = m.split(Direction::Right).unwrap();
        m.relayout(opts());
        let c = m.computed().unwrap().clone();
        let (ra, rb) = (c.pane(a).unwrap().px, c.pane(b).unwrap().px);
        assert_eq!(
            m.target_at(f64::from(ra.x + 5), f64::from(ra.y + 5)),
            Target::Pane(a)
        );
        // The middle of the 6 pt gap is the divider (draggable), not desk.
        let gap = f64::from(ra.right() + (rb.x - ra.right()) / 2);
        assert_eq!(m.target_at(gap, f64::from(ra.y + 5)), Target::Divider);
        // Outside the window's tiled area (past the right edge) is desk.
        assert_eq!(m.target_at(f64::from(rb.right() + 40), 10.0), Target::Desk);
    }

    #[test]
    fn background_tab_follows_window_size() {
        let (mut m, a) = Model::new(metrics(), TabBarMode::Auto);
        m.relayout(opts());
        m.new_tab().unwrap();
        m.relayout(opts());
        let before = m.pty_size(a).unwrap();
        m.metrics.width_px = 1000;
        let r = m.relayout(opts());
        let after = m.pty_size(a).unwrap();
        assert!(after.0 < before.0, "hidden tab narrower after the resize");
        assert!(r.resize.iter().any(|(p, _)| *p == a));
    }

    #[test]
    fn split_refused_past_max_panes() {
        let (mut m, _) = Model::new(
            Metrics {
                scale: 1.0,
                width_px: 40_000,
                height_px: 40_000,
                cell_w: 4,
                cell_h: 4,
                ..metrics()
            },
            TabBarMode::Auto,
        );
        let mut n = 1;
        while m
            .split(if n % 2 == 0 {
                Direction::Right
            } else {
                Direction::Down
            })
            .is_ok()
        {
            n += 1;
            assert!(n <= MAX_PANES);
        }
        assert_eq!(n, MAX_PANES);
        assert_eq!(m.split(Direction::Right), Err(SplitRefused::TooMany));
    }
}
