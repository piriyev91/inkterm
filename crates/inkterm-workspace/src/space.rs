//! The space model (FR-SB-1, FR-SB-2): spaces of tabs of panes inside one window.
//!
//! Each tab belongs to exactly one space and each pane to exactly one tab, by construction:
//! the tabs are owned by their space, the panes by their tab. Every change either succeeds and
//! keeps the invariants, or is refused and leaves the model untouched.

use crate::error::Error;
use crate::ids::{PaneRef, SpaceId, TabRef};
use crate::nav::{self, Dir};

/// At most this many panes in one tab (the renderer draws one tab per frame, D272).
pub const MAX_PANES_PER_TAB: usize = 16;
/// At most this many panes in one window (memory bound, D272).
pub const MAX_PANES_PER_WINDOW: usize = 64;
/// Longest workspace rename, in characters (the tab title rule, `TITLE_MAX_CHARS`).
pub const TITLE_MAX_CHARS: usize = 256;

/// Where a moved pane goes (FR-SB-10, D283).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneTarget {
    /// Appended to an existing tab of the window.
    Tab(TabRef),
    /// A new tab in a space, holding only the moved pane.
    NewTab {
        /// The space that receives the tab.
        space: SpaceId,
        /// The id of the new tab.
        tab: TabRef,
    },
}

/// What a removal closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// Nothing structural was removed (a no-op move, or a tab left a space that stays).
    None,
    /// A pane was removed; its tab stays.
    Pane,
    /// A tab was removed; its space stays.
    Tab,
    /// A space was removed with its last tab.
    Space,
    /// The last space went: the window holds nothing and should close.
    Window,
}

/// A tab: an ordered group of panes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    id: TabRef,
    panes: Vec<PaneRef>,
    expanded: bool,
}

impl Tab {
    fn new(id: TabRef, panes: Vec<PaneRef>) -> Self {
        Self {
            id,
            panes,
            expanded: false,
        }
    }

    /// The tab's id.
    #[must_use]
    pub fn id(&self) -> TabRef {
        self.id
    }

    /// The panes in tree order.
    #[must_use]
    pub fn panes(&self) -> &[PaneRef] {
        &self.panes
    }

    /// Whether the pane rows under this tab are shown (only for tabs with 2+ panes).
    #[must_use]
    pub fn expanded(&self) -> bool {
        self.expanded
    }
}

/// A space: an ordered group of tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Space {
    id: SpaceId,
    /// The user's rename; `None` follows the automatic name.
    name: Option<String>,
    /// The working directory of the focused pane, for the automatic name.
    cwd: Option<String>,
    /// N of the fallback name `Workspace N`.
    number: u32,
    tabs: Vec<Tab>,
    /// Position of the shown tab inside `tabs`.
    active_tab: usize,
    expanded: bool,
}

impl Space {
    fn new(id: SpaceId, number: u32, cwd: Option<String>, tab: Tab) -> Self {
        Self {
            id,
            name: None,
            cwd,
            number,
            tabs: vec![tab],
            active_tab: 0,
            expanded: true,
        }
    }

    /// The space's id.
    #[must_use]
    pub fn id(&self) -> SpaceId {
        self.id
    }

    /// The user's rename, if any.
    #[must_use]
    pub fn custom_name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The working directory the automatic name follows, if known.
    #[must_use]
    pub fn cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }

    /// The label: the rename, else the basename of the cwd when it is a real folder component,
    /// else `Workspace N` (D273). A folder at the root (`/`), an empty or a whitespace-only name
    /// says nothing, so the number names the space instead.
    #[must_use]
    pub fn display_name(&self) -> String {
        if let Some(name) = self.name.as_deref().filter(|name| !name.trim().is_empty()) {
            return name.to_owned();
        }
        if let Some(name) = self
            .cwd
            .as_deref()
            .and_then(cwd_name)
            .filter(|name| is_component(name))
        {
            return name;
        }
        format!("Workspace {}", self.number)
    }

    /// The tabs in order.
    #[must_use]
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// Position of the shown tab inside [`Space::tabs`].
    #[must_use]
    pub fn active_tab_index(&self) -> usize {
        self.active_tab
    }

    /// The shown tab of this space.
    #[must_use]
    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active_tab)
    }

    /// Whether the tab rows under this space are shown.
    #[must_use]
    pub fn expanded(&self) -> bool {
        self.expanded
    }

    fn pane_refs(&self) -> impl Iterator<Item = PaneRef> + '_ {
        self.tabs.iter().flat_map(|tab| tab.panes.iter().copied())
    }
}

/// The automatic name of a working directory (D273): the last path component. `~` stays `~`,
/// `/` stays `/`, an empty string gives `None`.
#[must_use]
pub fn cwd_name(cwd: &str) -> Option<String> {
    let trimmed = cwd.trim();
    if trimmed.is_empty() {
        return None;
    }
    let base = trimmed.trim_end_matches('/');
    if base.is_empty() {
        return Some("/".to_owned());
    }
    let last = base.rsplit('/').next()?;
    (!last.is_empty()).then(|| last.to_owned())
}

/// Whether a cwd basename names a real folder component: the root (`/`), an empty string and a
/// whitespace-only string do not ([`Space::display_name`] falls back to the number for them).
fn is_component(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty() && trimmed != "/"
}

/// A rename sanitised like a tab title: control characters removed, at most
/// [`TITLE_MAX_CHARS`] characters, trimmed. Empty means "back to the automatic name".
#[must_use]
pub fn sanitise_name(raw: &str) -> Option<String> {
    let text: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(TITLE_MAX_CHARS)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The spaces of one window, with the shown space and the shown tab of each space.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workspaces {
    spaces: Vec<Space>,
    active: usize,
    last_id: u64,
}

/// A space as it is rebuilt from a session (see `session::restore`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpacePart {
    pub(crate) name: Option<String>,
    pub(crate) expanded: bool,
    pub(crate) tabs: Vec<(TabRef, Vec<PaneRef>)>,
    pub(crate) active_tab: usize,
}

impl Workspaces {
    /// An empty window. Adding a space makes it non-empty.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Rebuilds the model from session parts. Every part must have at least one tab, and
    /// `active` must be below the number of parts (the caller repairs both).
    pub(crate) fn from_parts(parts: Vec<SpacePart>, active: usize) -> Self {
        let mut workspaces = Self::new();
        for part in parts {
            let number = workspaces.lowest_free_number();
            let id = workspaces.alloc_space_id();
            let tabs: Vec<Tab> = part
                .tabs
                .into_iter()
                .map(|(id, panes)| Tab::new(id, panes))
                .collect();
            let active_tab = part.active_tab.min(tabs.len().saturating_sub(1));
            workspaces.spaces.push(Space {
                id,
                name: part.name,
                cwd: None,
                number,
                tabs,
                active_tab,
                expanded: part.expanded,
            });
        }
        workspaces.active = active.min(workspaces.spaces.len().saturating_sub(1));
        workspaces
    }

    /// Whether the window holds no space.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.spaces.is_empty()
    }

    /// Number of spaces.
    #[must_use]
    pub fn len(&self) -> usize {
        self.spaces.len()
    }

    /// The spaces in order.
    #[must_use]
    pub fn spaces(&self) -> &[Space] {
        &self.spaces
    }

    /// Position of the shown space.
    #[must_use]
    pub fn active_index(&self) -> usize {
        self.active
    }

    /// The shown space.
    #[must_use]
    pub fn active_space(&self) -> Option<&Space> {
        self.spaces.get(self.active)
    }

    /// A space by id.
    #[must_use]
    pub fn space(&self, id: SpaceId) -> Option<&Space> {
        self.spaces.iter().find(|space| space.id == id)
    }

    /// The tab shown in the window: the shown tab of the shown space.
    #[must_use]
    pub fn shown_tab(&self) -> Option<TabRef> {
        self.active_space()?.active_tab().map(Tab::id)
    }

    /// Whether `tab` is the shown tab.
    #[must_use]
    pub fn is_shown(&self, tab: TabRef) -> bool {
        self.shown_tab() == Some(tab)
    }

    /// Number of tabs in the window.
    #[must_use]
    pub fn tab_count(&self) -> usize {
        self.spaces.iter().map(|space| space.tabs.len()).sum()
    }

    /// Number of panes in the window.
    #[must_use]
    pub fn pane_count(&self) -> usize {
        self.spaces
            .iter()
            .flat_map(|space| space.tabs.iter())
            .map(|tab| tab.panes.len())
            .sum()
    }

    /// Every tab in order: space by space, tab by tab. This is the flat order of a session.
    #[must_use]
    pub fn flat_tabs(&self) -> Vec<TabRef> {
        self.spaces
            .iter()
            .flat_map(|space| space.tabs.iter().map(Tab::id))
            .collect()
    }

    /// Every pane in the window.
    pub fn panes(&self) -> impl Iterator<Item = PaneRef> + '_ {
        self.spaces.iter().flat_map(Space::pane_refs)
    }

    /// A tab by id.
    #[must_use]
    pub fn tab(&self, tab: TabRef) -> Option<&Tab> {
        self.locate_tab(tab)
            .map(|(si, ti)| &self.spaces[si].tabs[ti])
    }

    /// The space that owns a tab.
    #[must_use]
    pub fn space_of_tab(&self, tab: TabRef) -> Option<SpaceId> {
        self.locate_tab(tab).map(|(si, _)| self.spaces[si].id)
    }

    /// The tab that holds a pane.
    #[must_use]
    pub fn tab_of_pane(&self, pane: PaneRef) -> Option<TabRef> {
        self.spaces
            .iter()
            .flat_map(|space| space.tabs.iter())
            .find(|tab| tab.panes.contains(&pane))
            .map(Tab::id)
    }

    /// Creates a space after the shown one, with one tab holding one pane, and shows it (D274).
    ///
    /// # Errors
    /// The tab or pane id is already in the window, or the window has no room for one more pane.
    pub fn add_space(
        &mut self,
        cwd: Option<String>,
        tab: TabRef,
        pane: PaneRef,
    ) -> Result<SpaceId, Error> {
        self.check_new_tab(tab)?;
        self.check_new_pane(pane)?;
        self.check_window_room(1)?;
        let number = self.lowest_free_number();
        let id = self.alloc_space_id();
        let cwd = cwd.filter(|c| !c.trim().is_empty());
        let space = Space::new(id, number, cwd, Tab::new(tab, vec![pane]));
        let at = if self.spaces.is_empty() {
            0
        } else {
            self.active + 1
        };
        self.spaces.insert(at, space);
        self.active = at;
        Ok(id)
    }

    /// Moves a tab into a new space created after the shown one, and shows that space (D274).
    /// No pane is added, so the window limit does not apply. The source space keeps its other
    /// tabs. `Ok(None)` for a tab that is its space's only one: that would only rename the
    /// space's place, so nothing changes.
    ///
    /// # Errors
    /// No tab has this id.
    pub fn move_tab_to_new_space(
        &mut self,
        tab: TabRef,
        cwd: Option<String>,
    ) -> Result<Option<SpaceId>, Error> {
        let (si, ti) = self.locate_tab_or_err(tab)?;
        if self.spaces[si].tabs.len() == 1 {
            return Ok(None);
        }
        let at = self.active + 1;
        let (moved, _) = self.take_tab(si, ti);
        let number = self.lowest_free_number();
        let id = self.alloc_space_id();
        let cwd = cwd.filter(|c| !c.trim().is_empty());
        self.spaces.insert(at, Space::new(id, number, cwd, moved));
        self.active = at;
        Ok(Some(id))
    }

    /// Renames a space. An empty or control-only name returns it to the automatic name.
    ///
    /// # Errors
    /// No space has this id.
    pub fn rename_space(&mut self, space: SpaceId, name: &str) -> Result<(), Error> {
        let si = self.locate_space(space)?;
        self.spaces[si].name = sanitise_name(name);
        Ok(())
    }

    /// Sets the working directory the automatic name follows.
    ///
    /// # Errors
    /// No space has this id.
    pub fn set_space_cwd(&mut self, space: SpaceId, cwd: Option<String>) -> Result<(), Error> {
        let si = self.locate_space(space)?;
        self.spaces[si].cwd = cwd.filter(|c| !c.trim().is_empty());
        Ok(())
    }

    /// Moves a space to position `to` (clamped). The shown space stays shown.
    ///
    /// # Errors
    /// No space has this id.
    pub fn move_space(&mut self, space: SpaceId, to: usize) -> Result<(), Error> {
        let si = self.locate_space(space)?;
        let shown = self.active_space().map(Space::id);
        let moved = self.spaces.remove(si);
        let at = to.min(self.spaces.len());
        self.spaces.insert(at, moved);
        self.active = shown.and_then(|id| self.locate_space(id).ok()).unwrap_or(0);
        Ok(())
    }

    /// Shows a space.
    ///
    /// # Errors
    /// No space has this id.
    pub fn select_space(&mut self, space: SpaceId) -> Result<(), Error> {
        self.active = self.locate_space(space)?;
        Ok(())
    }

    /// Shows the next or previous space, with wraparound.
    pub fn cycle_space(&mut self, dir: Dir) {
        if let Some(index) = nav::cycle(self.spaces.len(), self.active, dir) {
            self.active = index;
        }
    }

    /// Cmd+Ctrl+1..9: shows the numbered space (9 is the last one).
    pub fn goto_space(&mut self, n: u8) {
        if let Some(index) = nav::goto_number(self.spaces.len(), n) {
            self.active = index;
        }
    }

    /// Closes a space with all its tabs. The space below becomes shown, else the one above.
    ///
    /// # Errors
    /// No space has this id.
    pub fn close_space(&mut self, space: SpaceId) -> Result<Removal, Error> {
        let si = self.locate_space(space)?;
        Ok(self.remove_space_at(si))
    }

    /// Sets whether a space shows its tab rows.
    ///
    /// # Errors
    /// No space has this id.
    pub fn set_space_expanded(&mut self, space: SpaceId, expanded: bool) -> Result<(), Error> {
        let si = self.locate_space(space)?;
        self.spaces[si].expanded = expanded;
        Ok(())
    }

    /// Sets whether a tab shows its pane rows.
    ///
    /// # Errors
    /// No tab has this id.
    pub fn set_tab_expanded(&mut self, tab: TabRef, expanded: bool) -> Result<(), Error> {
        let (si, ti) = self.locate_tab_or_err(tab)?;
        self.spaces[si].tabs[ti].expanded = expanded;
        Ok(())
    }

    /// Adds a tab with one pane to a space and shows it there.
    ///
    /// # Errors
    /// The space is unknown, the tab or pane id is already in the window, or the window is full.
    pub fn add_tab(&mut self, space: SpaceId, tab: TabRef, pane: PaneRef) -> Result<(), Error> {
        let si = self.locate_space(space)?;
        self.check_new_tab(tab)?;
        self.check_new_pane(pane)?;
        self.check_window_room(1)?;
        let target = &mut self.spaces[si];
        target.tabs.push(Tab::new(tab, vec![pane]));
        target.active_tab = target.tabs.len() - 1;
        Ok(())
    }

    /// Shows a tab, and its space.
    ///
    /// # Errors
    /// No tab has this id.
    pub fn select_tab(&mut self, tab: TabRef) -> Result<(), Error> {
        let (si, ti) = self.locate_tab_or_err(tab)?;
        self.active = si;
        self.spaces[si].active_tab = ti;
        Ok(())
    }

    /// Shows the next or previous tab of the shown space, with wraparound.
    pub fn cycle_tab(&mut self, dir: Dir) {
        if let Some(space) = self.spaces.get_mut(self.active)
            && let Some(index) = nav::cycle(space.tabs.len(), space.active_tab, dir)
        {
            space.active_tab = index;
        }
    }

    /// Cmd+1..9 inside the shown space: shows the numbered tab (9 is the last one).
    pub fn goto_tab(&mut self, n: u8) {
        if let Some(space) = self.spaces.get_mut(self.active)
            && let Some(index) = nav::goto_number(space.tabs.len(), n)
        {
            space.active_tab = index;
        }
    }

    /// Closes a tab. Closing a space's last tab closes the space; closing the last space
    /// empties the window ([`Removal::Window`]).
    ///
    /// # Errors
    /// No tab has this id.
    pub fn remove_tab(&mut self, tab: TabRef) -> Result<Removal, Error> {
        let (si, ti) = self.locate_tab_or_err(tab)?;
        Ok(self.take_tab(si, ti).1)
    }

    /// Closes a pane. Closing a tab's last pane closes the tab (and then its space, see
    /// [`Workspaces::remove_tab`]); the result says what went.
    ///
    /// # Errors
    /// No pane has this id.
    pub fn remove_pane(&mut self, pane: PaneRef) -> Result<Removal, Error> {
        let tab = self.tab_of_pane(pane).ok_or(Error::UnknownPane(pane))?;
        let (si, ti) = self.locate_tab_or_err(tab)?;
        if self.spaces[si].tabs[ti].panes.len() == 1 {
            return Ok(self.take_tab(si, ti).1);
        }
        self.spaces[si].tabs[ti].panes.retain(|p| *p != pane);
        Ok(Removal::Pane)
    }

    /// Splits a pane into a tab: appends a pane to a tab of the window.
    ///
    /// # Errors
    /// No tab has this id, the pane id is already in the window, the tab holds
    /// [`MAX_PANES_PER_TAB`] panes, or the window holds [`MAX_PANES_PER_WINDOW`].
    pub fn add_pane(&mut self, tab: TabRef, pane: PaneRef) -> Result<(), Error> {
        let (si, ti) = self.locate_tab_or_err(tab)?;
        self.check_new_pane(pane)?;
        self.check_pane_room(si, ti)?;
        self.spaces[si].tabs[ti].panes.push(pane);
        Ok(())
    }

    /// Whether [`Workspaces::add_pane`] would have room for one more pane in this tab: the tab
    /// is known, and neither the tab nor the window is full (D272). Changes nothing. The pane
    /// id is not checked here; `add_pane` checks it.
    ///
    /// # Errors
    /// No tab has this id, the tab holds [`MAX_PANES_PER_TAB`] panes, or the window holds
    /// [`MAX_PANES_PER_WINDOW`].
    pub fn can_add_pane(&self, tab: TabRef) -> Result<(), Error> {
        let (si, ti) = self.locate_tab_or_err(tab)?;
        self.check_pane_room(si, ti)
    }

    /// Whether [`Workspaces::add_tab`] and [`Workspaces::add_space`] would have room for one
    /// more pane in the window (D272). It looks at the window only, not at any tab's limit, and
    /// changes nothing. The tab and pane ids are checked by those methods.
    ///
    /// # Errors
    /// The window holds [`MAX_PANES_PER_WINDOW`] panes.
    pub fn can_add_tab(&self) -> Result<(), Error> {
        self.check_window_room(1)
    }

    /// Moves a pane to another tab or a new tab of the window (FR-SB-10). The pane keeps its
    /// id. A source tab that empties closes, and then its space if that was its last tab.
    ///
    /// # Errors
    /// The pane or the target is unknown, the target tab is full, or the new tab id is taken.
    pub fn move_pane(&mut self, pane: PaneRef, target: PaneTarget) -> Result<Removal, Error> {
        let source = self.tab_of_pane(pane).ok_or(Error::UnknownPane(pane))?;
        match target {
            PaneTarget::Tab(dest) if dest == source => return Ok(Removal::None),
            PaneTarget::Tab(dest) => {
                let (si, ti) = self.locate_tab_or_err(dest)?;
                if self.spaces[si].tabs[ti].panes.len() >= MAX_PANES_PER_TAB {
                    return Err(Error::TabFull {
                        limit: MAX_PANES_PER_TAB,
                    });
                }
            }
            PaneTarget::NewTab { space, tab } => {
                self.locate_space(space)?;
                if self.locate_tab(tab).is_some() {
                    return Err(Error::DuplicateTab(tab));
                }
            }
        }
        // Attach first, then detach from the source: a source that empties must not take the
        // target with it.
        match target {
            PaneTarget::Tab(dest) => {
                let (si, ti) = self.locate_tab_or_err(dest)?;
                self.spaces[si].tabs[ti].panes.push(pane);
            }
            PaneTarget::NewTab { space, tab } => {
                let si = self.locate_space(space)?;
                let shown_space = si == self.active;
                let target_space = &mut self.spaces[si];
                target_space.tabs.push(Tab::new(tab, vec![pane]));
                // A hidden space keeps the tab it was showing.
                if shown_space {
                    target_space.active_tab = target_space.tabs.len() - 1;
                }
            }
        }
        let (si, ti) = self.locate_tab_or_err(source)?;
        self.spaces[si].tabs[ti].panes.retain(|p| *p != pane);
        if self.spaces[si].tabs[ti].panes.is_empty() {
            return Ok(match self.take_tab(si, ti).1 {
                Removal::Space | Removal::Window => Removal::Space,
                _ => Removal::Tab,
            });
        }
        Ok(Removal::None)
    }

    /// Moves a tab to a space at position `index` (clamped). Within one space this reorders.
    /// The shown tab of the target stays shown; the moved tab does not become shown.
    ///
    /// # Errors
    /// The tab or the target space is unknown.
    pub fn move_tab(
        &mut self,
        tab: TabRef,
        to_space: SpaceId,
        index: usize,
    ) -> Result<Removal, Error> {
        let (si, ti) = self.locate_tab_or_err(tab)?;
        let target = self.locate_space(to_space)?;
        if target == si {
            let shown = self.spaces[si].active_tab().map(Tab::id);
            let moved = self.spaces[si].tabs.remove(ti);
            let at = index.min(self.spaces[si].tabs.len());
            self.spaces[si].tabs.insert(at, moved);
            self.spaces[si].active_tab = shown
                .and_then(|id| self.spaces[si].tabs.iter().position(|t| t.id == id))
                .unwrap_or(0);
            return Ok(Removal::None);
        }
        let (moved, removal) = self.take_tab(si, ti);
        let target = self.locate_space(to_space)?;
        let target_space = &mut self.spaces[target];
        let at = index.min(target_space.tabs.len());
        target_space.tabs.insert(at, moved);
        if at <= target_space.active_tab {
            target_space.active_tab += 1;
        }
        Ok(match removal {
            Removal::Space | Removal::Window => Removal::Space,
            _ => Removal::None,
        })
    }

    fn remove_space_at(&mut self, si: usize) -> Removal {
        let shown = self.active_space().map(Space::id);
        self.spaces.remove(si);
        if self.spaces.is_empty() {
            self.active = 0;
            return Removal::Window;
        }
        self.active = shown
            .and_then(|id| self.locate_space(id).ok())
            .unwrap_or_else(|| nav::after_removal(self.spaces.len(), si).unwrap_or(0));
        Removal::Space
    }

    /// Takes a tab out of its space, closing the space if it was the last one. Returns the tab.
    fn take_tab(&mut self, si: usize, ti: usize) -> (Tab, Removal) {
        let tab = self.spaces[si].tabs.remove(ti);
        if self.spaces[si].tabs.is_empty() {
            return (tab, self.remove_space_at(si));
        }
        let space = &mut self.spaces[si];
        if ti < space.active_tab {
            space.active_tab -= 1;
        } else if ti == space.active_tab {
            space.active_tab = nav::after_removal(space.tabs.len(), ti).unwrap_or(0);
        }
        (tab, Removal::Tab)
    }

    fn check_new_tab(&self, tab: TabRef) -> Result<(), Error> {
        if self.locate_tab(tab).is_some() {
            return Err(Error::DuplicateTab(tab));
        }
        Ok(())
    }

    fn check_new_pane(&self, pane: PaneRef) -> Result<(), Error> {
        if self.tab_of_pane(pane).is_some() {
            return Err(Error::DuplicatePane(pane));
        }
        Ok(())
    }

    /// Room for one more pane in the tab at `(si, ti)` and in the window (D272).
    fn check_pane_room(&self, si: usize, ti: usize) -> Result<(), Error> {
        if self.spaces[si].tabs[ti].panes.len() >= MAX_PANES_PER_TAB {
            return Err(Error::TabFull {
                limit: MAX_PANES_PER_TAB,
            });
        }
        self.check_window_room(1)
    }

    fn check_window_room(&self, adding: usize) -> Result<(), Error> {
        if self.pane_count() + adding > MAX_PANES_PER_WINDOW {
            return Err(Error::WindowFull {
                limit: MAX_PANES_PER_WINDOW,
            });
        }
        Ok(())
    }

    fn alloc_space_id(&mut self) -> SpaceId {
        self.last_id += 1;
        SpaceId::new(self.last_id)
    }

    /// The lowest N >= 1 whose `Workspace N` name no space shows (D273).
    fn lowest_free_number(&self) -> u32 {
        (1..=u32::MAX)
            .find(|n| {
                let name = format!("Workspace {n}");
                !self.spaces.iter().any(|space| space.display_name() == name)
            })
            .unwrap_or(1)
    }

    fn locate_space(&self, id: SpaceId) -> Result<usize, Error> {
        self.spaces
            .iter()
            .position(|space| space.id == id)
            .ok_or(Error::UnknownSpace(id))
    }

    fn locate_tab(&self, tab: TabRef) -> Option<(usize, usize)> {
        self.spaces.iter().enumerate().find_map(|(si, space)| {
            space
                .tabs
                .iter()
                .position(|t| t.id == tab)
                .map(|ti| (si, ti))
        })
    }

    fn locate_tab_or_err(&self, tab: TabRef) -> Result<(usize, usize), Error> {
        self.locate_tab(tab).ok_or(Error::UnknownTab(tab))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cwd_name_takes_the_basename() {
        assert_eq!(cwd_name("/Users/me/inkterm").as_deref(), Some("inkterm"));
        assert_eq!(cwd_name("/Users/me/inkterm/").as_deref(), Some("inkterm"));
        assert_eq!(cwd_name("~").as_deref(), Some("~"));
        assert_eq!(cwd_name("/").as_deref(), Some("/"));
        assert_eq!(cwd_name("  "), None);
    }

    /// A workspace at the root is named by its number: `/` is not a folder to read. A real
    /// folder component is used, an explicit name wins, and a whitespace-only name is ignored.
    #[test]
    fn a_workspace_at_the_root_has_a_name_not_a_slash() {
        let mut ws = Workspaces::new();
        let root = ws
            .add_space(Some("/".to_owned()), TabRef::new(1), PaneRef::new(1))
            .expect("space at the root");
        assert_eq!(ws.space(root).expect("space").display_name(), "Workspace 1");

        let tmp = ws
            .add_space(Some("/tmp".to_owned()), TabRef::new(2), PaneRef::new(2))
            .expect("space under /tmp");
        assert_eq!(ws.space(tmp).expect("space").display_name(), "tmp");
        ws.rename_space(tmp, "infra").expect("rename");
        assert_eq!(ws.space(tmp).expect("space").display_name(), "infra");
        ws.rename_space(tmp, "   ").expect("whitespace rename");
        assert_eq!(
            ws.space(tmp).expect("space").display_name(),
            "tmp",
            "a whitespace name is ignored, the folder name comes back"
        );

        // A session can restore a name that the rename rule would never keep: it is ignored too.
        let restored = Workspaces::from_parts(
            vec![SpacePart {
                name: Some("  ".to_owned()),
                expanded: true,
                tabs: vec![(TabRef::new(3), vec![PaneRef::new(3)])],
                active_tab: 0,
            }],
            0,
        );
        assert_eq!(restored.spaces()[0].display_name(), "Workspace 1");
    }

    #[test]
    fn sanitise_name_strips_controls_and_empties() {
        assert_eq!(sanitise_name("  a\u{7}b  ").as_deref(), Some("ab"));
        assert_eq!(sanitise_name("\u{1b}\n"), None);
        assert_eq!(sanitise_name(""), None);
    }
}
