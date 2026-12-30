//! Headless model of one window's workspace: the tabs and split trees, the per-pane geometry
//! and PTY sizes derived from the window size, hit testing and the tab bar cells. The window
//! glue ([`crate::win`]) owns one and applies what it reports (PTY resizes, new geometry), so
//! routing, closing and sizing run in tests without a GPU (T-LAYOUT).

use super::geom::{Direction, PxRect, to_px};
use super::min_pane_size;
use super::session::{PaneState, WindowState};
use super::space::sidebar_from_tabs;
use super::tab::{Computed, Tab, TabId, Viewport};
use super::tree::PaneId;
use super::window::{Closed, Frame, TabBarMode, WindowId};
use inkterm_render::model::geometry::{Geometry, LayoutOpts, Rect};
use inkterm_workspace::Sidebar;
use inkterm_workspace::config::{
    Presentation, STRIP_WIDTH_PT, Side, SidebarConfig, clamp_width, presentation, settle_narrow,
};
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
/// The narrowest tab the bar shrinks to before it shows a window of tabs (pt).
const TAB_FLOOR_PT: f64 = 44.0;
const TAB_MAX_PT: f64 = 220.0;
const TAB_GAP_PT: f64 = 4.0;
/// Close button size and inset (pt).
const CLOSE_PT: f64 = 16.0;
/// Hysteresis band of the narrow-window collapse, in device pixels (FR-SB-5, D-SB-v).
const SIDEBAR_BAND_PX: f64 = 32.0;
/// Columns the pane area keeps beside the expanded sidebar (FR-SB-5).
const SIDEBAR_PANE_COLS: f64 = 20.0;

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
    /// The tab already holds `MAX_PANES_PER_TAB` panes (D272).
    TabFull,
    /// The window already holds `MAX_PANES_PER_WINDOW` panes (D272).
    WindowFull,
    /// The panes would fall below the minimum size.
    TooSmall,
}

pub(crate) struct Model {
    /// The window's id in the session order (the oldest window has the lowest id).
    pub(super) id: WindowId,
    /// The last known frame, kept up to date by the window glue for the session (FR-WIN-2).
    pub(super) frame: Option<Frame>,
    pub(super) fullscreen: bool,
    /// The split tree, focus, zoom, title and marks of every tab, by id. It holds no order and
    /// no shown tab: both are read from `sidebar`, the one tab model of the window (refactor
    /// step 6). Its keys are the sidebar's tabs; only [`super::space`] adds and removes them.
    pub(super) store: HashMap<TabId, Tab>,
    /// The window's spaces, tab order, shown tab and pane limits (D-SB-j). Changed only through
    /// the functions in [`super::space`].
    pub(crate) sidebar: Sidebar,
    /// Counts every change of `sidebar` (a changed apply, a replace, a restore), so the window's
    /// cached sidebar deadline knows when to recompute (FR-SB-16 R3, M2).
    pub(crate) sidebar_rev: u64,
    /// The `[sidebar]` values of this window, the hotkey rule applied (D-SB-t).
    sidebar_config: SidebarConfig,
    /// The window is narrower than the expanded sidebar plus the minimum pane area; it stays
    /// collapsed until the window is 32 px wider than that (FR-SB-5, D-SB-v).
    sidebar_narrow: bool,
    /// The sidebar width in device pixels and the side the last relayout used (the left one while
    /// it is hidden). A change of them is the only sidebar reason to relayout (FR-SB-16 R5).
    sidebar_px: (i32, Side),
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
        let id = WindowId(alloc_id());
        let tab = Tab::new(TabId(alloc_id()), pane);
        // One tab with one pane is always inside the sidebar's limits.
        let sidebar = sidebar_from_tabs([&tab], Some(tab.id)).unwrap_or_default();
        (
            Self {
                id,
                frame: None,
                fullscreen: false,
                store: HashMap::from([(tab.id, tab)]),
                sidebar,
                sidebar_rev: 0,
                sidebar_config: SidebarConfig::default(),
                sidebar_narrow: false,
                sidebar_px: (0, Side::Left),
                metrics,
                tab_bar,
                sizes: HashMap::new(),
                computed: None,
            },
            pane,
        )
    }

    /// Whether the tab bar is drawn. An expanded sidebar lists the tabs, so the bar is hidden
    /// while it is shown, even with `window.tab_bar = "always"` (D297). The bar shows the shown
    /// space's tabs, so `auto` counts those only (FR-SB-1).
    pub(crate) fn tab_bar_visible(&self) -> bool {
        !self.sidebar_expanded() && self.tab_bar.visible(self.space_range().len())
    }

    /// Sets the `[sidebar]` values this window's layout reads. The caller relayouts when
    /// [`Self::sync_sidebar`] reports a change.
    pub(crate) fn set_sidebar_config(&mut self, config: SidebarConfig) {
        self.sidebar_config = config;
    }

    /// The sidebar's presentation for the window as it is now (FR-SB-4, FR-SB-5). The narrow
    /// state is the one the last [`Self::sync_sidebar`] settled.
    pub(crate) fn sidebar_presentation(&self) -> Presentation {
        presentation(
            &self.sidebar_config,
            self.sidebar.shown_override(),
            self.sidebar.workspaces().len(),
            self.sidebar_narrow,
        )
    }

    /// The narrow-window state the last [`Self::sync_sidebar`] settled (FR-SB-5, D-SB-v). The
    /// sidebar's view takes it, so the drawn presentation matches the layout.
    pub(crate) fn sidebar_narrow(&self) -> bool {
        self.sidebar_narrow
    }

    /// The expanded sidebar's width in points: the window's override, else `sidebar.width`.
    fn sidebar_expanded_pt(&self) -> f64 {
        clamp_width(
            self.sidebar
                .width_override()
                .unwrap_or(self.sidebar_config.width_pt),
        )
    }

    /// Whether the sidebar is drawn expanded (the tab bar is hidden then, D297).
    pub(crate) fn sidebar_expanded(&self) -> bool {
        self.sidebar_presentation() == Presentation::Expanded
    }

    /// The sidebar's width in points as the layout uses it: expanded, the 40 pt strip, or 0.
    pub(crate) fn sidebar_width_pt(&self) -> f64 {
        match self.sidebar_presentation() {
            Presentation::Expanded => self.sidebar_expanded_pt(),
            Presentation::Strip => STRIP_WIDTH_PT,
            Presentation::Hidden => 0.0,
        }
    }

    /// The sidebar's width in device pixels.
    pub(crate) fn sidebar_offset_px(&self) -> i32 {
        to_px(self.sidebar_width_pt(), self.px_scale())
    }

    /// The window edge the sidebar sits at (`sidebar.side`, D460).
    pub(crate) fn sidebar_side(&self) -> Side {
        self.sidebar_config.side
    }

    /// What the sidebar takes from the left and from the right of the window, in points.
    pub(crate) fn sidebar_insets_pt(&self) -> (f64, f64) {
        let width = self.sidebar_width_pt();
        match self.sidebar_side() {
            Side::Left => (width, 0.0),
            Side::Right => (0.0, width),
        }
    }

    /// The backing scale the layout uses (the same floor as [`Self::viewport`]).
    fn px_scale(&self) -> f64 {
        self.metrics.scale.max(0.5)
    }

    /// Settles the narrow-window state for the current window size (FR-SB-5, D-SB-v) and
    /// returns whether the room it takes in device pixels changed since the last call: its width,
    /// or its side while it is shown. The
    /// collapse starts below the threshold and ends only 32 px past it, so a window resized
    /// around the edge does not flip on every step.
    pub(crate) fn sync_sidebar(&mut self) -> bool {
        let m = self.metrics;
        let scale = self.px_scale();
        let cell_w = f64::from(m.cell_w) / scale;
        let cell_h = f64::from(m.cell_h) / scale;
        let pane_min =
            min_pane_size(cell_w, cell_h, f64::from(m.padding_pt)).0 + SIDEBAR_PANE_COLS * cell_w;
        let band = SIDEBAR_BAND_PX / scale;
        self.sidebar_narrow = settle_narrow(
            self.sidebar_narrow,
            f64::from(m.width_px) / scale,
            self.sidebar_expanded_pt(),
            pane_min,
            band,
        );
        let px = to_px(self.sidebar_width_pt(), scale);
        let side = if px == 0 {
            Side::Left
        } else {
            self.sidebar_side()
        };
        let changed = (px, side) != self.sidebar_px;
        self.sidebar_px = (px, side);
        changed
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
        vp.sidebar_w = self.sidebar_width_pt();
        vp.sidebar_side = self.sidebar_side();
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
        self.active_tab().expect("window has a tab")
    }

    pub(crate) fn focused(&self) -> PaneId {
        self.active().focused()
    }

    /// The PTY size the last layout gave `pane` (columns, rows), for the real-window probe.
    #[cfg(feature = "e2e-hooks")]
    pub(crate) fn laid_out_size(&self, pane: PaneId) -> Option<(u16, u16)> {
        self.sizes.get(&pane).map(|s| (s.0, s.1))
    }

    /// Every pane of every tab.
    pub(crate) fn all_panes(&self) -> Vec<PaneId> {
        self.tabs().into_iter().flat_map(Tab::panes).collect()
    }

    /// The tab ids in flat order: space by space, tab by tab (FR-SB-1), read from the sidebar
    /// (the order of its `flat_tabs()`).
    pub(super) fn order(&self) -> impl Iterator<Item = TabId> + '_ {
        let spaces = self.sidebar.workspaces().spaces();
        spaces
            .iter()
            .flat_map(|s| s.tabs().iter().map(|t| TabId(t.id().get())))
    }

    /// The id of the shown tab.
    pub(super) fn shown_id(&self) -> Option<TabId> {
        let shown = self.sidebar.workspaces().shown_tab();
        shown.map(|r| TabId(r.get()))
    }

    /// Every tab of the window in flat order: space by space, tab by tab (FR-SB-1). A flat
    /// index (`TabNav::Index`, `TabCell::index`) addresses this list.
    pub(crate) fn tabs(&self) -> Vec<&Tab> {
        self.order().filter_map(|id| self.store.get(&id)).collect()
    }

    /// Number of tabs in the window, over every space.
    pub(crate) fn tab_count(&self) -> usize {
        self.sidebar.workspaces().tab_count()
    }

    /// The tab at a flat index.
    pub(crate) fn tab_at(&self, index: usize) -> Option<&Tab> {
        self.store.get(&self.order().nth(index)?)
    }

    /// The shown tab; `None` only while the window holds no tab (its only tab was taken out).
    pub(crate) fn active_tab(&self) -> Option<&Tab> {
        self.store.get(&self.shown_id()?)
    }

    pub(crate) fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let shown = self.shown_id()?;
        self.store.get_mut(&shown)
    }

    /// The flat index of the shown tab (0 while the window holds no tab).
    pub(crate) fn active_index(&self) -> usize {
        let shown = self.shown_id();
        shown.and_then(|id| self.index_of(id)).unwrap_or(0)
    }

    pub(crate) fn tab(&self, id: TabId) -> Option<&Tab> {
        self.store.get(&id)
    }

    pub(crate) fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.store.get_mut(&id)
    }

    /// The flat index of a tab.
    pub(crate) fn index_of(&self, id: TabId) -> Option<usize> {
        self.order().position(|t| t == id)
    }

    /// The tab holding `pane`.
    pub(crate) fn tab_of(&self, pane: PaneId) -> Option<&Tab> {
        self.store.values().find(|t| t.tree().contains(pane))
    }

    /// Renames a tab (`None` or blank clears the override). `false` for an unknown tab.
    pub(crate) fn rename_tab(&mut self, id: TabId, title: Option<&str>) -> bool {
        let Some(t) = self.store.get_mut(&id) else {
            return false;
        };
        t.set_title(title);
        true
    }

    /// Output from `pane`: sets the activity dot when its tab is in the background. Returns
    /// whether the dot was set by this call.
    pub(crate) fn note_activity(&mut self, pane: PaneId) -> bool {
        self.mark(pane, |t| &mut t.activity)
    }

    /// A bell from `pane`: sets the bell mark when its tab is in the background. Returns
    /// whether the mark was set by this call.
    pub(crate) fn note_bell(&mut self, pane: PaneId) -> bool {
        self.mark(pane, |t| &mut t.bell)
    }

    fn mark(&mut self, pane: PaneId, flag: impl Fn(&mut Tab) -> &mut bool) -> bool {
        let shown = self.shown_id();
        let Some(t) = self.store.values_mut().find(|t| t.tree().contains(pane)) else {
            return false;
        };
        let is_shown = Some(t.id) == shown;
        let f = flag(t);
        if is_shown || *f {
            return false;
        }
        *f = true;
        true
    }

    /// This window as the session file keeps it (FR-WIN-2, FR-SB-3): the recorded frame and
    /// full screen state, the tabs in flat order, the spaces, and each pane's profile, folder
    /// and name from `info`.
    pub(crate) fn session_window(&self, info: impl Fn(PaneId) -> PaneState) -> WindowState {
        WindowState::capture(
            self.frame,
            self.fullscreen,
            self.tabs(),
            self.sidebar.capture(),
            info,
        )
    }

    /// The window's id in the session order (the oldest window has the lowest id).
    pub(crate) fn window_id(&self) -> WindowId {
        self.id
    }

    /// Records the window's frame for the session file (FR-WIN-2).
    pub(crate) fn set_frame(&mut self, frame: Frame) {
        self.frame = Some(frame);
    }

    /// Records whether the window is full screen, for the session file (FR-WIN-2).
    pub(crate) fn set_fullscreen(&mut self, fullscreen: bool) {
        self.fullscreen = fullscreen;
    }

    /// Lays the active tab out. Reports the geometry of the visible panes and the PTY
    /// resizes that follow.
    pub(crate) fn relayout(&mut self, opts: LayoutOpts) -> Relayout {
        // The sidebar's width change shows in the PTY resizes below (FR-SB-16 R5).
        self.sync_sidebar();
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
        let shown = self.shown_id();
        let background: Vec<Computed> = self
            .tabs()
            .into_iter()
            .filter(|t| Some(t.id) != shown)
            .map(|t| t.layout(&vp))
            .collect();
        for computed in background {
            for p in computed.panes {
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

    /// Splits the focused pane; the new pane is focused by the tab. Refused, with nothing
    /// changed, when the tab or the window is full (D272) or the geometry does not fit.
    pub(crate) fn split(&mut self, dir: Direction) -> Result<PaneId, SplitRefused> {
        let vp = self.viewport();
        let pane = PaneId(alloc_id());
        self.attach_split(|t| t.can_split(dir, &vp) && t.split(dir, pane), pane)?;
        Ok(pane)
    }

    /// New tab with one pane, activated. Refused, with nothing changed, when the window is full.
    pub(crate) fn new_tab(&mut self) -> Result<PaneId, SplitRefused> {
        let pane = PaneId(alloc_id());
        self.attach_tab(Tab::new(TabId(alloc_id()), pane))?;
        Ok(pane)
    }

    /// Closes a pane (the last one closes its tab, the last tab the window).
    pub(crate) fn close_pane(&mut self, pane: PaneId) -> Option<Closed> {
        let tab = self.tab_of(pane)?.id;
        match self.tab_mut(tab)?.close_pane(pane) {
            super::tab::PaneClose::Closed => {
                self.forget(pane);
                self.detach_pane(pane);
                Some(Closed::Pane(tab))
            }
            super::tab::PaneClose::LastPane => self.close_tab(tab),
            super::tab::PaneClose::NotFound => None,
        }
    }

    /// Closes a tab; the window's last tab leaves the window empty (`Closed::Window`).
    pub(crate) fn close_tab(&mut self, tab: TabId) -> Option<Closed> {
        let panes = self.tab(tab)?.panes();
        if self.tab_count() == 1 {
            for p in panes {
                self.forget(p);
            }
            return Some(Closed::Window(self.window_id()));
        }
        self.detach_tab(tab)?;
        for p in panes {
            self.forget(p);
        }
        Some(Closed::Tab(tab))
    }

    /// The tab bar cells (empty while the bar is hidden). Tabs share the bar: they are at most
    /// `TAB_MAX_PT` wide and at least `TAB_FLOOR_PT` wide, shrinking when the bar is narrow.
    /// When even the floor does not fit, the bar shows a window of tabs that always contains
    /// the active one (it ends at the active tab, and never leaves a gap at the end): the tabs
    /// outside the window are not drawn and not hit. Hit rects are the drawn ones. Only the
    /// shown space's tabs take part.
    pub(crate) fn tab_cells(&self) -> Vec<TabCell> {
        let Some(bar) = self.computed.as_ref().and_then(|c| c.tab_bar) else {
            return Vec::new();
        };
        // Only the shown space's tabs are drawn and hit (FR-SB-1). `index` of a cell stays the
        // FLAT window index; the layout below works on the space-local position `i - range.start`.
        let range = self.space_range();
        let n = range.len();
        if n == 0 {
            return Vec::new();
        }
        let s = self.metrics.scale.max(0.5);
        let px = |pt: f64| (pt * s).round() as i32;
        let ni = i32::try_from(n).unwrap_or(i32::MAX);
        let left = bar.x + px(BAR_LEFT_PT);
        // The Games pill keeps its room at the right end (docs/specs/maze-game.md).
        let right = BAR_RIGHT_PT + crate::win::games_room_pt(f64::from(bar.right()) / s);
        let avail = (bar.right() - px(right) - left).max(0);
        let gap = px(TAB_GAP_PT);
        let full = (avail - gap * (ni - 1)) / ni;
        let floor = px(TAB_FLOOR_PT);
        // The tabs drawn: the window's first index, its count and the width of each tab.
        let (first, count, per) = if full >= floor {
            (0, n, full.min(px(TAB_MAX_PT)))
        } else {
            let fit = usize::try_from((avail + gap) / (floor + gap)).unwrap_or(0);
            let count = fit.clamp(1, n);
            let active = self.active_index().saturating_sub(range.start).min(n - 1);
            let first = if active < count {
                0
            } else {
                active + 1 - count
            };
            (first, count, floor)
        };
        let pad = px(4.0);
        let close_sz = px(CLOSE_PT);
        (first..first + count)
            .map(|i| {
                let slot = i32::try_from(i - first).unwrap_or(0);
                let x = left + slot * (per + gap);
                let rect = PxRect::new(x, bar.y + pad, per, (bar.h - 2 * pad).max(1));
                let close = PxRect::new(
                    rect.right() - close_sz - px(6.0),
                    rect.y + (rect.h - close_sz) / 2,
                    close_sz,
                    close_sz,
                );
                TabCell {
                    index: range.start + i,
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
    use inkterm_workspace::space::{MAX_PANES_PER_TAB, MAX_PANES_PER_WINDOW};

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
    fn a_failed_tab_spawn_leaves_the_focus_on_the_previous_pane() {
        // SK-7 / D-BF2-6: `Win::new_tab_at` closes the pane of a tab whose shell could not start
        // and settles the focus; the model's focus must be back on the pane that had it, and that
        // pane is laid out again.
        let (mut m, prev) = Model::new(metrics(), TabBarMode::Auto);
        m.relayout(opts());
        let id = m.new_tab().unwrap();
        assert_eq!(m.focused(), id, "the new tab has the keys while it spawns");
        assert!(m.close_pane(id).is_some());
        assert_eq!(m.focused(), prev, "the keys return to the previous pane");
        let r = m.relayout(opts());
        assert_eq!(r.geos.len(), 1, "only the remaining pane is laid out");
    }

    #[test]
    fn t_layout_close_last_pane_closes_tab_then_window() {
        let (mut m, a) = Model::new(metrics(), TabBarMode::Auto);
        let b = m.new_tab().unwrap();
        assert_eq!(m.tab_count(), 2);
        let tab_b = m.tab_of(b).unwrap().id;
        assert_eq!(m.close_pane(b), Some(Closed::Tab(tab_b)));
        assert_eq!(m.tab_count(), 1);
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
        assert!(m.active_tab_mut().unwrap().toggle_zoom());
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
        assert!(m.active_tab_mut().unwrap().toggle_zoom());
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

    /// A window of `n` tabs, `width_px` device pixels wide (scale 2), with tab `active` shown.
    fn tabs_model(n: usize, width_px: u32, active: usize) -> Model {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Always);
        for _ in 1..n {
            m.new_tab().unwrap();
        }
        m.metrics.width_px = width_px;
        assert!(m.navigate(super::super::space::TabNav::Index(active)));
        m.relayout(opts());
        m
    }

    #[test]
    fn a_wide_bar_draws_every_tab_at_the_old_width() {
        let m = tabs_model(3, 2000, 1);
        let cells = m.tab_cells();
        assert_eq!(
            cells.iter().map(|c| c.index).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        let w = cells[0].rect.w;
        assert_eq!(w, 220 * 2, "clamped to TAB_MAX_PT as before");
    }

    #[test]
    fn tabs_shrink_to_the_floor_then_a_window_of_tabs_shows() {
        let m = tabs_model(20, 500, 0);
        let cells = m.tab_cells();
        assert!(
            cells.len() > 1 && cells.len() < 20,
            "a window, not all tabs"
        );
        let floor = 44 * 2;
        assert!(
            cells.iter().all(|c| c.rect.w == floor),
            "never below the 44 pt floor"
        );
        let bar = m.computed.as_ref().and_then(|c| c.tab_bar).unwrap();
        assert!(cells.iter().all(|c| c.rect.right() <= bar.right() - 24));
    }

    #[test]
    fn the_tabs_leave_room_for_the_games_pill_in_a_wide_window() {
        let m = tabs_model(40, 2000, 0);
        let s = m.metrics.scale.max(0.5);
        let bar = m.computed.as_ref().and_then(|c| c.tab_bar).unwrap();
        let room = ((BAR_RIGHT_PT + crate::win::games_room_pt(1000.0)) * s).round() as i32;
        let cells = m.tab_cells();
        assert!(cells.iter().all(|c| c.rect.right() <= bar.right() - room));
        assert!(crate::win::games_room_pt(399.0) < 1e-9, "no pill, no room");
    }

    #[test]
    fn the_active_last_tab_is_fully_inside_and_the_window_slides() {
        let m = tabs_model(20, 500, 19);
        let cells = m.tab_cells();
        assert_eq!(
            cells.last().map(|c| c.index),
            Some(19),
            "the active tab is visible"
        );
        assert!(cells[0].index > 0, "the window slid right");
        let bar = m.computed.as_ref().and_then(|c| c.tab_bar).unwrap();
        let active = cells.last().unwrap();
        assert!(
            active.rect.right() <= bar.right() - 24,
            "fully inside the bar"
        );
    }

    #[test]
    fn the_active_first_tab_starts_the_window_and_a_middle_one_is_inside() {
        let first = tabs_model(20, 500, 0).tab_cells();
        assert_eq!(first[0].index, 0);
        let middle = tabs_model(20, 500, 10).tab_cells();
        assert!(
            middle.iter().any(|c| c.index == 10),
            "the active tab is visible"
        );
        let idx: Vec<usize> = middle.iter().map(|c| c.index).collect();
        assert!(idx.windows(2).all(|w| w[1] == w[0] + 1), "consecutive tabs");
    }

    #[test]
    fn hit_rects_are_the_drawn_rects_in_a_window() {
        let m = tabs_model(20, 500, 12);
        for c in m.tab_cells() {
            let (x, y) = (f64::from(c.rect.x + 2), f64::from(c.rect.y + 2));
            assert_eq!(m.tab_hit(x, y), Some(TabHit::Select(c.index)));
            let (cx, cy) = (f64::from(c.close.x + 2), f64::from(c.close.y + 2));
            assert_eq!(m.tab_hit(cx, cy), Some(TabHit::Close(c.index)));
        }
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
        for _ in 1..MAX_PANES_PER_WINDOW {
            m.new_tab().unwrap();
        }
        // The window is full at 64 panes; a refused tab changes neither side (no PTY is made).
        assert_eq!(m.new_tab(), Err(SplitRefused::WindowFull));
        assert_eq!(m.tab_count(), MAX_PANES_PER_WINDOW);
        m.assert_model();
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
            assert!(n <= MAX_PANES_PER_TAB);
        }
        assert_eq!(n, MAX_PANES_PER_TAB);
        assert_eq!(m.split(Direction::Right), Err(SplitRefused::TabFull));
        m.assert_model();
    }
}

#[cfg(test)]
#[allow(
    clippy::float_cmp,
    reason = "the widths are set exactly and clamped exactly; the test compares the configured value"
)]
mod sidebar_tests {
    //! FR-SB-4, FR-SB-5 and FR-SB-16 R5 in the layout: the sidebar's width beside the panes,
    //! its narrow-window hysteresis (D-SB-v), the relayout rule, the width override and the
    //! tab bar hide rule (D297).

    use super::*;
    use inkterm_workspace::Command;
    use inkterm_workspace::config::{Collapse, DEFAULT_WIDTH_PT, Mode};

    /// 2000 device px at scale 2: a 1000 pt window, 9 x 19 pt cells, 14 pt padding.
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

    /// The narrowest pane area beside the sidebar: minimum pane width plus 20 columns, in pt.
    fn pane_min_pt() -> f64 {
        let m = metrics();
        let cw = f64::from(m.cell_w) / m.scale;
        let ch = f64::from(m.cell_h) / m.scale;
        min_pane_size(cw, ch, f64::from(m.padding_pt)).0 + 20.0 * cw
    }

    /// A window `pt` points wide, as device pixels (scale 2).
    fn px(pt: f64) -> u32 {
        (pt * 2.0).ceil() as u32
    }

    /// A model with two workspaces (two spaces, one tab each).
    fn two_spaces(tab_bar: TabBarMode) -> Model {
        let (mut m, _) = Model::new(metrics(), tab_bar);
        // Through the adapter, so the window holds the new tab too (the mirror invariant).
        m.attach_space(Tab::new(TabId(alloc_id()), PaneId(alloc_id())), None)
            .expect("second space");
        m.set_sidebar_config(SidebarConfig::default());
        m
    }

    fn one_space() -> Model {
        let (mut m, _) = Model::new(metrics(), TabBarMode::Auto);
        m.set_sidebar_config(SidebarConfig::default());
        m
    }

    fn sidebar_pt(m: &mut Model) -> f64 {
        m.relayout(opts());
        m.viewport().sidebar_w
    }

    #[test]
    fn no_relayout_of_the_sidebar_when_its_width_is_unchanged() {
        let mut m = two_spaces(TabBarMode::Auto);
        let first = m.relayout(opts());
        assert!(!first.resize.is_empty(), "0 to 220 pt is a change");
        let again = m.relayout(opts());
        assert!(again.resize.is_empty(), "no PTY resize without a change");
    }

    /// D460: the other side is the same width, so the side itself is a reason to relayout; not
    /// while the sidebar is hidden.
    #[test]
    fn a_new_side_relayouts_only_a_shown_sidebar() {
        let right = SidebarConfig {
            side: Side::Right,
            ..SidebarConfig::default()
        };
        let mut m = two_spaces(TabBarMode::Auto);
        assert!(m.sync_sidebar());
        assert_eq!(m.sidebar_insets_pt(), (DEFAULT_WIDTH_PT, 0.0));
        m.set_sidebar_config(right);
        assert!(m.sync_sidebar(), "left to right moves the panes");
        assert!(!m.sync_sidebar());
        assert_eq!(m.sidebar_insets_pt(), (0.0, DEFAULT_WIDTH_PT));
        m.relayout(opts());
        let area = m.computed.as_ref().expect("laid out").area;
        let side = to_px(DEFAULT_WIDTH_PT, m.metrics.scale);
        assert_eq!(area.x, 0);
        assert_eq!(area.right(), m.metrics.width_px.cast_signed() - side);

        let mut m = one_space();
        assert!(!m.sync_sidebar());
        m.set_sidebar_config(right);
        assert!(!m.sync_sidebar(), "nothing is shown, nothing moves");
        assert_eq!(m.sidebar_insets_pt(), (0.0, 0.0));
    }

    /// D462: with the strip at the right side the tab bar starts at the window's edge and its
    /// tabs end before the strip and the Games pill.
    #[test]
    fn the_tab_bar_ends_at_a_strip_at_the_right_side() {
        let mut m = two_spaces(TabBarMode::Always);
        m.set_sidebar_config(SidebarConfig {
            side: Side::Right,
            collapsed: Collapse::Strip,
            ..SidebarConfig::default()
        });
        m.sidebar
            .apply(Command::SetShown(Some(false)))
            .expect("collapse");
        for _ in 0..30 {
            m.new_tab().unwrap();
        }
        m.relayout(opts());
        let scale = m.metrics.scale;
        let bar = m.computed.as_ref().and_then(|c| c.tab_bar).expect("bar");
        assert_eq!(bar.x, 0);
        assert_eq!(
            bar.right(),
            m.metrics.width_px.cast_signed() - to_px(STRIP_WIDTH_PT, scale)
        );
        let cells = m.tab_cells();
        assert_eq!(cells[0].rect.x, to_px(BAR_LEFT_PT, scale), "the lights");
        let end = to_px(BAR_RIGHT_PT + crate::win::games_room_pt(500.0), scale);
        assert!(cells.iter().all(|c| c.rect.right() <= bar.right() - end));
    }

    #[test]
    fn several_triggers_in_one_frame_resize_the_panes_once() {
        let mut m = two_spaces(TabBarMode::Auto);
        m.relayout(opts());
        m.sidebar
            .apply(Command::SetWidth(Some(300.0)))
            .expect("width");
        let a = m.relayout(opts());
        assert!(!a.resize.is_empty());
        let b = m.relayout(opts());
        let c = m.relayout(opts());
        assert!(b.resize.is_empty());
        assert!(c.resize.is_empty());
    }

    #[test]
    fn mode_never_and_one_space_auto_give_no_sidebar() {
        let mut m = one_space();
        assert_eq!(sidebar_pt(&mut m), 0.0, "auto with one space is hidden");
        let mut m = two_spaces(TabBarMode::Auto);
        m.set_sidebar_config(SidebarConfig {
            mode: Mode::Never,
            ..SidebarConfig::default()
        });
        assert_eq!(sidebar_pt(&mut m), 0.0, "mode never is hidden");
    }

    #[test]
    fn auto_with_two_spaces_is_expanded_and_always_with_one_space_too() {
        let mut m = two_spaces(TabBarMode::Auto);
        assert_eq!(sidebar_pt(&mut m), DEFAULT_WIDTH_PT);
        let mut m = one_space();
        m.set_sidebar_config(SidebarConfig {
            mode: Mode::Always,
            ..SidebarConfig::default()
        });
        assert_eq!(sidebar_pt(&mut m), DEFAULT_WIDTH_PT);
    }

    #[test]
    fn collapsed_hidden_gives_zero_and_strip_gives_40_pt() {
        let mut m = one_space();
        m.set_sidebar_config(SidebarConfig {
            mode: Mode::Always,
            collapsed: Collapse::Hidden,
            ..SidebarConfig::default()
        });
        m.sidebar
            .apply(Command::SetShown(Some(false)))
            .expect("hide");
        assert_eq!(sidebar_pt(&mut m), 0.0);
        m.sidebar
            .apply(Command::SetShown(Some(true)))
            .expect("show");
        assert_eq!(sidebar_pt(&mut m), DEFAULT_WIDTH_PT);
        let mut m = one_space();
        m.set_sidebar_config(SidebarConfig {
            mode: Mode::Always,
            ..SidebarConfig::default()
        });
        m.sidebar
            .apply(Command::SetShown(Some(false)))
            .expect("hide");
        assert_eq!(sidebar_pt(&mut m), STRIP_WIDTH_PT);
    }

    #[test]
    fn width_override_is_respected_and_clamped_and_cleared() {
        let mut m = two_spaces(TabBarMode::Auto);
        m.sidebar
            .apply(Command::SetWidth(Some(300.0)))
            .expect("set");
        assert_eq!(sidebar_pt(&mut m), 300.0);
        m.sidebar
            .apply(Command::SetWidth(Some(900.0)))
            .expect("set");
        assert_eq!(sidebar_pt(&mut m), 400.0, "clamped to 400 pt");
        m.sidebar.apply(Command::SetWidth(None)).expect("clear");
        assert_eq!(sidebar_pt(&mut m), DEFAULT_WIDTH_PT);
    }

    #[test]
    fn narrow_window_collapses_below_the_threshold_and_expands_32_px_past_it() {
        let mut m = two_spaces(TabBarMode::Auto);
        let thr = px(DEFAULT_WIDTH_PT + pane_min_pt());
        m.metrics.width_px = 2000;
        assert_eq!(sidebar_pt(&mut m), DEFAULT_WIDTH_PT);
        m.metrics.width_px = thr - 2;
        assert_eq!(sidebar_pt(&mut m), STRIP_WIDTH_PT, "below the threshold");
        // 10 pt past the threshold is inside the 32 px band: still collapsed.
        m.metrics.width_px = thr + 20;
        assert_eq!(sidebar_pt(&mut m), STRIP_WIDTH_PT);
        // 20 pt past it is beyond the band: expanded.
        m.metrics.width_px = thr + 40;
        assert_eq!(sidebar_pt(&mut m), DEFAULT_WIDTH_PT);
        // Back into the band from above: no flip.
        m.metrics.width_px = thr + 20;
        assert_eq!(sidebar_pt(&mut m), DEFAULT_WIDTH_PT);
    }

    #[test]
    fn resizing_around_the_threshold_flips_once_each_way() {
        let mut m = two_spaces(TabBarMode::Auto);
        let thr = px(DEFAULT_WIDTH_PT + pane_min_pt());
        let flips = |m: &mut Model, widths: Vec<u32>| {
            let mut last = sidebar_pt(m);
            let mut count = 0;
            for w in widths {
                m.metrics.width_px = w;
                let now = sidebar_pt(m);
                if now != last {
                    count += 1;
                    last = now;
                }
            }
            count
        };
        // Down from wide to narrow, in 2 px steps around the threshold, then back up.
        let down: Vec<u32> = (0..=40).rev().map(|i| thr - 20 + i * 2).collect();
        let up: Vec<u32> = (0..=40).map(|i| thr - 20 + i * 2).collect();
        m.metrics.width_px = 2000;
        assert_eq!(flips(&mut m, down), 1, "one collapse going down");
        assert_eq!(
            flips(&mut m, up),
            1,
            "one expand going up, none in the band"
        );
    }

    #[test]
    fn expanded_sidebar_hides_the_tab_bar_even_with_always() {
        let mut m = two_spaces(TabBarMode::Always);
        m.relayout(opts());
        assert!(!m.tab_bar_visible(), "D297");
        assert!(m.computed().expect("layout").tab_bar.is_none());
        m.set_sidebar_config(SidebarConfig {
            mode: Mode::Never,
            ..SidebarConfig::default()
        });
        m.relayout(opts());
        assert!(
            m.tab_bar_visible(),
            "a hidden sidebar lets window.tab_bar apply"
        );
        assert!(m.computed().expect("layout").tab_bar.is_some());
    }

    #[test]
    fn panes_start_at_the_sidebar_inner_edge() {
        let mut m = two_spaces(TabBarMode::Auto);
        let r = m.relayout(opts());
        assert!(!r.geos.is_empty());
        let c = m.computed().expect("layout");
        // 220 pt = 440 px, no desk margin.
        assert_eq!(c.area.x, 440);
        assert_eq!(c.panes[0].px.x, 440);
        // The sidebar's width is not a pane's: the area keeps the window's right edge.
        assert_eq!(c.area.right(), 2000);
    }
}
