//! One tab: its split tree, focus, zoom and flags, and the layout to rectangles (3.2, 3.9).

use super::geom::{Axis, Direction, Edges, PxRect, Rect, to_px, to_px_ceil};
use super::tree::{Divider, DividerId, PaneId, SplitTree};
use super::{DIVIDER_HIT_PT, DIVIDER_PT, TAB_BAR_PT, TITLE_MAX_CHARS};
use inkterm_workspace::Side;

/// Identifier of a tab, unique across all windows of the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

/// What the layout needs to know about the window content (all lengths in points).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    /// Window content size, including the strip under the transparent title bar.
    pub width: f64,
    pub height: f64,
    /// Backing scale factor (1.0, 2.0, ...).
    pub scale: f64,
    /// `window.desk_margin` (3.2), 0..40.
    pub desk_margin: f64,
    /// Height of the transparent title-bar strip (3.9).
    pub title_inset: f64,
    /// Whether the tab bar is shown (resolved from `window.tab_bar` and the tab count).
    pub tab_bar: bool,
    /// Minimum sheet size (see [`super::min_pane_size`]).
    pub min_pane: (f64, f64),
    /// Width of the sidebar, in points (FR-SB-5). The pane area and the tab bar take the rest of
    /// the window; 0 when no sidebar is drawn.
    pub sidebar_w: f64,
    /// The window edge the sidebar sits at (D460).
    pub sidebar_side: Side,
}

impl Viewport {
    /// A viewport with no margin, no title strip, no tab bar, no sidebar and no minimum pane
    /// size.
    pub fn new(width: f64, height: f64, scale: f64) -> Self {
        Self {
            width,
            height,
            scale,
            desk_margin: 0.0,
            title_inset: 0.0,
            tab_bar: false,
            min_pane: (0.0, 0.0),
            sidebar_w: 0.0,
            sidebar_side: Side::Left,
        }
    }

    fn scale(&self) -> f64 {
        if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }

    fn div_px(&self) -> i32 {
        to_px(DIVIDER_PT, self.scale()).max(1)
    }

    fn hit_px(&self) -> i32 {
        to_px(DIVIDER_HIT_PT, self.scale()).max(self.div_px())
    }

    fn min_px(&self) -> (i32, i32) {
        (
            to_px_ceil(self.min_pane.0, self.scale()),
            to_px_ceil(self.min_pane.1, self.scale()),
        )
    }

    /// Tab bar and sheet area in device pixels.
    fn frame(&self) -> (Option<PxRect>, PxRect) {
        let s = self.scale();
        let w = to_px(self.width, s);
        let h = to_px(self.height, s);
        let m = to_px(self.desk_margin.clamp(0.0, 40.0), s);
        // FR-SB-5 / D-SB-x: the sidebar is flush at its window edge; the tab bar and the sheets
        // end at its inner edge, and the sheet keeps its desk margin from there.
        let side = to_px(self.sidebar_w, s).clamp(0, w);
        let avail = w - side;
        let left = match self.sidebar_side {
            Side::Left => side,
            Side::Right => 0,
        };
        let inset = to_px(self.title_inset, s).min(h);
        let (bar, top) = if self.tab_bar {
            let tb = to_px(TAB_BAR_PT, s).min(h - inset);
            (Some(PxRect::new(left, inset, avail, tb)), inset + tb + m)
        } else if m > 0 {
            (None, inset + m)
        } else {
            // 3.9: with no margin and no tab bar the title strip is the top of the sheet.
            (None, 0)
        };
        let top = top.min(h);
        let m_x = m.min(avail / 2);
        let area = PxRect::new(
            left + m_x,
            top,
            (avail - 2 * m_x).max(0),
            (h - top - m).max(0),
        );
        (bar, area)
    }
}

/// One pane's sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneRect {
    pub pane: PaneId,
    /// The sheet in device pixels.
    pub px: PxRect,
    /// Edges facing desk (radius and darker edge are drawn only there).
    pub edges: Edges,
    /// Points at the top of the sheet that lie under the title-bar strip: no text cell goes
    /// there (3.9); the grid starts below it plus `window.padding`.
    pub grid_top_inset: f64,
}

impl PaneRect {
    /// The sheet in points.
    pub fn sheet(&self, scale: f64) -> Rect {
        self.px.to_points(scale)
    }
}

/// The laid-out tab.
#[derive(Debug, Clone, PartialEq)]
pub struct Computed {
    pub scale: f64,
    /// The tab bar strip, when shown.
    pub tab_bar: Option<PxRect>,
    /// The area the sheets and dividers tile exactly.
    pub area: PxRect,
    pub panes: Vec<PaneRect>,
    pub dividers: Vec<Divider>,
}

impl Computed {
    pub fn pane(&self, pane: PaneId) -> Option<&PaneRect> {
        self.panes.iter().find(|p| p.pane == pane)
    }

    /// The divider whose 10 pt hit area contains the point (in points). Where hit areas
    /// overlap (T junctions) the divider whose visible bar contains the point wins, then the
    /// one whose centre line is nearest.
    pub fn hit_divider(&self, x: f64, y: f64) -> Option<&Divider> {
        let (px, py) = (pt_to_px_floor(x, self.scale), pt_to_px_floor(y, self.scale));
        let dist = |d: &Divider| {
            let c = d.rect.start(d.axis) * 2 + d.rect.len(d.axis);
            let p = match d.axis {
                Axis::X => px * 2,
                Axis::Y => py * 2,
            };
            (!d.rect.contains(px, py), (p - c).abs())
        };
        self.dividers
            .iter()
            .filter(|d| d.hit.contains(px, py))
            .min_by_key(|d| dist(d))
    }
}

fn pt_to_px_floor(pt: f64, scale: f64) -> i32 {
    let v = pt * scale;
    if v.is_finite() {
        v.floor()
            .clamp(f64::from(i32::MIN / 4), f64::from(i32::MAX / 4)) as i32
    } else {
        0
    }
}

/// A divider drag in progress (from [`Tab::begin_drag`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DividerDrag {
    pub id: DividerId,
    /// Pointer offset from the bar's start along its axis, in px, kept while dragging.
    grab: i32,
}

/// Result of closing a pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneClose {
    /// The pane was removed; the tab lives on.
    Closed,
    /// It is the tab's last pane: the caller closes the tab.
    LastPane,
    NotFound,
}

/// One tab of a window.
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    pub id: TabId,
    title: Option<String>,
    tree: SplitTree,
    focused: PaneId,
    zoomed: bool,
    /// Focus history, most recent last (focus-by-direction tie break, focus after close).
    mru: Vec<PaneId>,
    /// Output arrived while the tab was in the background (activity dot).
    pub activity: bool,
    /// A bell rang while the tab was in the background (bell mark).
    pub bell: bool,
}

/// Strip control characters and cap the length; blank means "no override".
pub fn sanitise_title(title: Option<&str>) -> Option<String> {
    let t: String = title?
        .chars()
        .filter(|c| !c.is_control())
        .take(TITLE_MAX_CHARS)
        .collect();
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

impl Tab {
    pub fn new(id: TabId, pane: PaneId) -> Self {
        Self {
            id,
            title: None,
            tree: SplitTree::new(pane),
            focused: pane,
            zoomed: false,
            mru: vec![pane],
            activity: false,
            bell: false,
        }
    }

    /// A tab from restored parts; `focused` falls back to the first pane.
    pub fn from_parts(
        id: TabId,
        tree: SplitTree,
        focused: Option<PaneId>,
        zoomed: bool,
        title: Option<&str>,
    ) -> Self {
        let panes = tree.panes();
        let first = panes.first().copied().unwrap_or(PaneId(0));
        let focused = focused.filter(|p| tree.contains(*p)).unwrap_or(first);
        let mut mru: Vec<PaneId> = panes.into_iter().filter(|p| *p != focused).collect();
        mru.push(focused);
        Self {
            id,
            title: sanitise_title(title),
            zoomed: zoomed && mru.len() > 1,
            tree,
            focused,
            mru,
            activity: false,
            bell: false,
        }
    }

    /// The user's title override (rename), if any.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Rename; `None` or a blank name clears the override.
    pub fn set_title(&mut self, title: Option<&str>) {
        self.title = sanitise_title(title);
    }

    pub fn tree(&self) -> &SplitTree {
        &self.tree
    }

    pub fn panes(&self) -> Vec<PaneId> {
        self.tree.panes()
    }

    pub fn focused(&self) -> PaneId {
        self.focused
    }

    pub fn is_zoomed(&self) -> bool {
        self.zoomed
    }

    /// Focus history, most recent last.
    pub fn mru(&self) -> &[PaneId] {
        &self.mru
    }

    /// Focus a pane of this tab. A focus change ends zoom (the zoomed pane stays focused
    /// while zoomed).
    pub fn focus(&mut self, pane: PaneId) -> bool {
        if !self.tree.contains(pane) {
            return false;
        }
        if pane != self.focused {
            self.zoomed = false;
        }
        self.focused = pane;
        self.mru.retain(|p| *p != pane);
        self.mru.push(pane);
        true
    }

    /// Lay the tab out. While zoomed the focused pane fills the area and there are no
    /// dividers.
    pub fn layout(&self, vp: &Viewport) -> Computed {
        self.layout_inner(vp, self.zoomed)
    }

    fn layout_inner(&self, vp: &Viewport, zoomed: bool) -> Computed {
        let scale = vp.scale();
        let (tab_bar, area) = vp.frame();
        let (panes, dividers) = if zoomed {
            (vec![(self.focused, area)], Vec::new())
        } else {
            self.tree.layout(area, vp.div_px(), vp.hit_px())
        };
        let margin = to_px(vp.desk_margin.clamp(0.0, 40.0), scale) > 0;
        let under_strip = !vp.tab_bar && !margin && vp.title_inset > 0.0;
        let panes = panes
            .into_iter()
            .map(|(pane, px)| PaneRect {
                pane,
                px,
                edges: Edges {
                    left: margin || px.x > area.x,
                    top: margin || px.y > area.y,
                    right: margin || px.right() < area.right(),
                    bottom: margin || px.bottom() < area.bottom(),
                },
                grid_top_inset: if under_strip && px.y == area.y {
                    vp.title_inset
                } else {
                    0.0
                },
            })
            .collect();
        Computed {
            scale,
            tab_bar,
            area,
            panes,
            dividers,
        }
    }

    /// Whether splitting the focused pane toward `dir` keeps the two new panes at the
    /// minimum size and shrinks no other pane below it.
    pub fn can_split(&self, dir: Direction, vp: &Viewport) -> bool {
        let before = self.layout_inner(vp, false);
        let mut probe = self.tree.clone();
        let new = PaneId(u64::MAX);
        if !probe.split(self.focused, new, dir) {
            return false;
        }
        let (after, _) = probe.layout(before.area, vp.div_px(), vp.hit_px());
        let (mw, mh) = vp.min_px();
        let fits = |r: PxRect| r.w >= mw && r.h >= mh && r.w > 0 && r.h > 0;
        after.iter().all(|(p, r)| {
            if *p == new || *p == self.focused {
                return fits(*r);
            }
            let old = before.pane(*p).map_or(PxRect::default(), |o| o.px);
            fits(*r) || (r.w >= old.w && r.h >= old.h)
        })
    }

    /// Split the focused pane, put `new` on side `dir` and focus it. Ends zoom. Callers check
    /// [`Tab::can_split`] first when the window size is known.
    pub fn split(&mut self, dir: Direction, new: PaneId) -> bool {
        if !self.tree.split(self.focused, new, dir) {
            return false;
        }
        self.zoomed = false;
        self.focus(new)
    }

    /// Close a pane; its sibling takes the space and focus returns to the most recently
    /// focused remaining pane.
    pub fn close_pane(&mut self, pane: PaneId) -> PaneClose {
        if !self.tree.contains(pane) {
            return PaneClose::NotFound;
        }
        if !self.tree.remove(pane) {
            return PaneClose::LastPane;
        }
        self.zoomed = false;
        self.mru.retain(|p| *p != pane);
        if self.focused == pane {
            let next = self
                .mru
                .last()
                .copied()
                .or_else(|| self.tree.panes().first().copied());
            if let Some(next) = next {
                self.focused = next;
            }
        }
        PaneClose::Closed
    }

    /// Move focus to the nearest pane toward `dir`: panes beyond the focused sheet's edge
    /// that overlap it across the axis; nearest edge first, then the largest overlap, then
    /// the most recently focused. Ends zoom when focus moves.
    pub fn focus_direction(&mut self, dir: Direction, vp: &Viewport) -> bool {
        let c = self.layout_inner(vp, false);
        let Some(cur) = c.pane(self.focused).map(|p| p.px) else {
            return false;
        };
        let cross = match dir.axis() {
            Axis::X => Axis::Y,
            Axis::Y => Axis::X,
        };
        let rank = |p: PaneId| {
            self.mru
                .iter()
                .position(|m| *m == p)
                .map_or(-1, |i| i64::try_from(i).unwrap_or(i64::MAX))
        };
        let best = c
            .panes
            .iter()
            .filter(|p| p.pane != self.focused)
            .filter_map(|p| {
                let r = p.px;
                let gap = match dir {
                    Direction::Right => r.x - cur.right(),
                    Direction::Left => cur.x - r.right(),
                    Direction::Down => r.y - cur.bottom(),
                    Direction::Up => cur.y - r.bottom(),
                };
                let overlap = r.span_overlap(cur, cross);
                (gap >= 0 && overlap > 0).then_some((gap, overlap, rank(p.pane), p.pane))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)));
        match best {
            Some((.., pane)) => self.focus(pane),
            None => false,
        }
    }

    /// Next (`forward`) or previous pane in tree order, wrapping.
    pub fn focus_cycle(&mut self, forward: bool) -> bool {
        let panes = self.tree.panes();
        let n = panes.len();
        if n < 2 {
            return false;
        }
        let i = panes.iter().position(|p| *p == self.focused).unwrap_or(0);
        let j = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        self.focus(panes[j])
    }

    /// Zoom the focused pane or restore the split layout. No-op with one pane.
    pub fn toggle_zoom(&mut self) -> bool {
        if self.zoomed {
            self.zoomed = false;
            return true;
        }
        if self.tree.panes().len() < 2 {
            return false;
        }
        self.zoomed = true;
        true
    }

    pub fn equalise(&mut self) {
        // D-FIX-17: equalising while zoomed ends the zoom first, so the change is visible.
        self.zoomed = false;
        self.tree.equalise();
    }

    /// Keyboard resize: move the nearest divider on the `dir` axis by `step` points in
    /// direction `dir`, keeping every pane at the minimum size. Ends zoom.
    pub fn resize(&mut self, dir: Direction, step: f64, vp: &Viewport) -> bool {
        let Some(id) = self.tree.divider_for_resize(self.focused, dir) else {
            return false;
        };
        let c = self.layout_inner(vp, false);
        let Some(d) = c.dividers.iter().find(|d| d.id == id) else {
            return false;
        };
        let step = to_px(step, vp.scale()).max(1);
        let delta = if dir.is_forward() { step } else { -step };
        let first = d.rect.start(d.axis) - d.span.0 + delta;
        let moved = self
            .tree
            .move_divider(&id, first, d.span, d.rect.len(d.axis), vp.min_px());
        if moved {
            self.zoomed = false;
        }
        moved
    }

    /// Start dragging the divider under the point (points), if any.
    pub fn begin_drag(&self, x: f64, y: f64, vp: &Viewport) -> Option<DividerDrag> {
        if self.zoomed {
            return None;
        }
        let c = self.layout_inner(vp, false);
        let d = c.hit_divider(x, y)?;
        let p = match d.axis {
            Axis::X => pt_to_px_floor(x, c.scale),
            Axis::Y => pt_to_px_floor(y, c.scale),
        };
        Some(DividerDrag {
            id: d.id.clone(),
            grab: p - d.rect.start(d.axis),
        })
    }

    /// Drag to the point (points): the bar keeps its offset under the pointer, clamped by
    /// the minimum pane size. False when nothing moved or the divider no longer exists.
    pub fn drag(&mut self, drag: &DividerDrag, x: f64, y: f64, vp: &Viewport) -> bool {
        if self.zoomed {
            return false;
        }
        let c = self.layout_inner(vp, false);
        let Some(d) = c.dividers.iter().find(|d| d.id == drag.id) else {
            return false;
        };
        let p = match d.axis {
            Axis::X => pt_to_px_floor(x, c.scale),
            Axis::Y => pt_to_px_floor(y, c.scale),
        };
        let first = p - drag.grab - d.span.0;
        self.tree
            .move_divider(&drag.id, first, d.span, d.rect.len(d.axis), vp.min_px())
    }
}
