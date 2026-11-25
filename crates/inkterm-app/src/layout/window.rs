//! Windows and their tabs (FR-WIN-1, FR-TAB-1) at the data level, plus the workspace that
//! owns all windows and hands out ids.

use inkterm_render::window::MAX_PANES;
use serde::{Deserialize, Serialize};

use super::geom::Direction;
use super::tab::{PaneClose, Tab, TabId, Viewport};
use super::tree::PaneId;

/// Identifier of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u64);

/// `window.tab_bar` (3.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabBarMode {
    /// Shown when the window has more than one tab.
    #[default]
    Auto,
    Always,
    Never,
}

impl TabBarMode {
    pub fn visible(self, tabs: usize) -> bool {
        match self {
            Self::Auto => tabs > 1,
            Self::Always => true,
            Self::Never => false,
        }
    }
}

/// Window frame in screen points (session restore).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    /// Finite position and a positive, finite size.
    pub fn is_valid(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|v| v.is_finite())
            && self.width > 0.0
            && self.height > 0.0
    }
}

/// One window: an ordered list of tabs, one of them active.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub id: WindowId,
    tabs: Vec<Tab>,
    active: usize,
    /// Last known frame (kept up to date by the window glue for the session).
    pub frame: Option<Frame>,
    pub fullscreen: bool,
}

impl Window {
    pub fn new(id: WindowId, first: Tab) -> Self {
        Self {
            id,
            tabs: vec![first],
            active: 0,
            frame: None,
            fullscreen: false,
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    pub fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// The tab holding `pane`.
    pub fn tab_of(&self, pane: PaneId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.tree().contains(pane))
    }

    /// Append a tab at the end and activate it.
    pub fn push_tab(&mut self, tab: Tab) {
        self.insert_tab(self.tabs.len(), tab);
    }

    /// Insert a tab at `index` (clamped) and activate it.
    pub fn insert_tab(&mut self, index: usize, tab: Tab) {
        let i = index.min(self.tabs.len());
        self.tabs.insert(i, tab);
        self.select(i);
    }

    /// Remove a tab. When it was active, the tab to its right (else left) becomes active.
    pub fn remove_tab(&mut self, id: TabId) -> Option<Tab> {
        let i = self.index_of(id)?;
        let tab = self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.active = 0;
        } else if i < self.active {
            self.active -= 1;
        } else if i == self.active {
            self.select(i.min(self.tabs.len() - 1));
        }
        Some(tab)
    }

    /// Activate the tab at `index` (0-based); clears its activity and bell marks.
    pub fn select(&mut self, index: usize) -> bool {
        let Some(t) = self.tabs.get_mut(index) else {
            return false;
        };
        t.activity = false;
        t.bell = false;
        self.active = index;
        true
    }

    /// Next (`forward`) or previous tab, wrapping.
    pub fn select_cycle(&mut self, forward: bool) -> bool {
        let n = self.tabs.len();
        if n < 2 {
            return false;
        }
        let j = if forward {
            (self.active + 1) % n
        } else {
            (self.active + n - 1) % n
        };
        self.select(j)
    }

    /// Cmd+1..8 select tabs 1..8 (`number` is 1-based); Cmd+9 selects the last tab.
    pub fn select_number(&mut self, number: usize) -> bool {
        match number {
            1..=8 => self.select(number - 1),
            9 => self.select(self.tabs.len().saturating_sub(1)),
            _ => false,
        }
    }

    /// Move the tab at `from` to `to` (both clamped to the list); the active tab stays
    /// active.
    pub fn reorder(&mut self, from: usize, to: usize) -> bool {
        let n = self.tabs.len();
        if from >= n {
            return false;
        }
        let to = to.min(n - 1);
        if from == to {
            return false;
        }
        let active = self.tabs[self.active].id;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = self.index_of(active).unwrap_or(0);
        true
    }

    /// Rename a tab (`None` or blank clears the override).
    pub fn rename(&mut self, id: TabId, title: Option<&str>) -> bool {
        let Some(t) = self.tab_mut(id) else {
            return false;
        };
        t.set_title(title);
        true
    }

    /// Output from `pane`: sets the activity dot when its tab is in the background.
    pub fn note_activity(&mut self, pane: PaneId) -> bool {
        self.mark(pane, |t| &mut t.activity)
    }

    /// A bell from `pane`: sets the bell mark when its tab is in the background.
    pub fn note_bell(&mut self, pane: PaneId) -> bool {
        self.mark(pane, |t| &mut t.bell)
    }

    fn mark(&mut self, pane: PaneId, flag: impl Fn(&mut Tab) -> &mut bool) -> bool {
        let active = self.active;
        let Some((i, t)) = self
            .tabs
            .iter_mut()
            .enumerate()
            .find(|(_, t)| t.tree().contains(pane))
        else {
            return false;
        };
        let f = flag(t);
        if i == active || *f {
            return false;
        }
        *f = true;
        true
    }
}

/// An open inline title edit of a tab (D-FIX-15): the tab and the text typed so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabRename {
    pub tab: TabId,
    pub text: String,
}

/// The custom title a rename commits (D-FIX-15): the trimmed text, or `None` when it is empty,
/// which restores the automatic title.
#[must_use]
pub fn rename_value(text: &str) -> Option<&str> {
    let t = text.trim();
    (!t.is_empty()).then_some(t)
}

/// What closing a pane closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// Only the pane; its tab lives on.
    Pane(TabId),
    /// The pane was the tab's last one: the tab closed.
    Tab(TabId),
    /// The tab was the window's last one: the window closed.
    Window(WindowId),
}

/// Result of [`Workspace::move_tab`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabMoved {
    /// The source window, when moving its last tab closed it.
    pub closed_window: Option<WindowId>,
}

/// All windows of the process and the id allocator.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Workspace {
    windows: Vec<Window>,
    next_id: u64,
}

impl Workspace {
    pub fn new() -> Self {
        Self::default()
    }

    /// Next unused id (one counter for panes, tabs and windows).
    pub fn alloc(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn windows(&self) -> &[Window] {
        &self.windows
    }

    pub fn window(&self, id: WindowId) -> Option<&Window> {
        self.windows.iter().find(|w| w.id == id)
    }

    pub fn window_mut(&mut self, id: WindowId) -> Option<&mut Window> {
        self.windows.iter_mut().find(|w| w.id == id)
    }

    /// Window and tab holding `pane`.
    pub fn find_pane(&self, pane: PaneId) -> Option<(WindowId, TabId)> {
        self.windows
            .iter()
            .find_map(|w| w.tab_of(pane).map(|t| (w.id, t.id)))
    }

    fn find_tab(&self, tab: TabId) -> Option<usize> {
        self.windows.iter().position(|w| w.index_of(tab).is_some())
    }

    /// Add a restored window; ids inside must come from [`Workspace::alloc`].
    pub fn push_window(&mut self, window: Window) {
        self.windows.push(window);
    }

    /// New window with one tab and one pane.
    pub fn new_window(&mut self) -> (WindowId, TabId, PaneId) {
        let (w, t, p) = (
            WindowId(self.alloc()),
            TabId(self.alloc()),
            PaneId(self.alloc()),
        );
        self.windows.push(Window::new(w, Tab::new(t, p)));
        (w, t, p)
    }

    /// New tab with one pane at the end of `window`, activated.
    pub fn new_tab(&mut self, window: WindowId) -> Option<(TabId, PaneId)> {
        self.window(window)?;
        let (t, p) = (TabId(self.alloc()), PaneId(self.alloc()));
        self.window_mut(window)?.push_tab(Tab::new(t, p));
        Some((t, p))
    }

    fn window_pane_count(w: &Window) -> usize {
        w.tabs().iter().map(|t| t.panes().len()).sum()
    }

    /// Split the focused pane of the active tab of `window` toward `dir` (right/down in the
    /// default bindings); refused when the panes would fall below the minimum size or the window
    /// already holds [`MAX_PANES`] panes.
    pub fn split(&mut self, window: WindowId, dir: Direction, vp: &Viewport) -> Option<PaneId> {
        if Self::window_pane_count(self.window(window)?) >= MAX_PANES
            || !self.window(window)?.active_tab()?.can_split(dir, vp)
        {
            return None;
        }
        let p = PaneId(self.alloc());
        self.window_mut(window)?
            .active_tab_mut()?
            .split(dir, p)
            .then_some(p)
    }

    /// Close a pane; an emptied tab closes, an emptied window closes (Cmd+W cascade).
    pub fn close_pane(&mut self, pane: PaneId) -> Option<Closed> {
        let (w, t) = self.find_pane(pane)?;
        match self.window_mut(w)?.tab_mut(t)?.close_pane(pane) {
            PaneClose::Closed => Some(Closed::Pane(t)),
            PaneClose::LastPane => self.close_tab(t),
            PaneClose::NotFound => None,
        }
    }

    /// Close a tab; the window closes with its last tab.
    pub fn close_tab(&mut self, tab: TabId) -> Option<Closed> {
        let wi = self.find_tab(tab)?;
        self.windows[wi].remove_tab(tab)?;
        if self.windows[wi].tabs().is_empty() {
            let w = self.windows.remove(wi);
            return Some(Closed::Window(w.id));
        }
        Some(Closed::Tab(tab))
    }

    pub fn close_window(&mut self, window: WindowId) -> Option<Window> {
        let i = self.windows.iter().position(|w| w.id == window)?;
        Some(self.windows.remove(i))
    }

    /// Move a tab into another window at `index` (activated there; within its own window
    /// this is a reorder). An emptied source window closes. `None` when the tab or the
    /// target window does not exist, or the move would pass [`MAX_PANES`] there.
    pub fn move_tab(&mut self, tab: TabId, to: WindowId, index: usize) -> Option<TabMoved> {
        let from = self.find_tab(tab)?;
        if self.windows[from].id == to {
            let i = self.windows[from].index_of(tab)?;
            self.windows[from].reorder(i, index);
            return Some(TabMoved {
                closed_window: None,
            });
        }
        let moving = self.windows[from].tab(tab)?.panes().len();
        if Self::window_pane_count(self.window(to)?) + moving > MAX_PANES {
            return None;
        }
        let t = self.windows[from].remove_tab(tab)?;
        let mut closed = None;
        if self.windows[from].tabs().is_empty() {
            closed = Some(self.windows.remove(from).id);
        }
        self.window_mut(to)?.insert_tab(index, t);
        Some(TabMoved {
            closed_window: closed,
        })
    }

    /// Move a tab out into a new window (tab drag-out). `None` when it is its window's only
    /// tab (that is a window move, not a tab move).
    pub fn move_tab_to_new_window(&mut self, tab: TabId) -> Option<WindowId> {
        let from = self.find_tab(tab)?;
        if self.windows[from].tabs().len() < 2 {
            return None;
        }
        let t = self.windows[from].remove_tab(tab)?;
        let w = WindowId(self.alloc());
        self.windows.push(Window::new(w, t));
        Some(w)
    }
}
