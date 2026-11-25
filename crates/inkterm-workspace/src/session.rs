//! The session schema of the spaces (FR-SB-3, D275): additive serde fields, repair of bad
//! data, and capture and restore of a [`Workspaces`].
//!
//! Compatibility rules (T-SB-SESSION):
//! - The session stays version 1. The app adds these fields to its window record with
//!   `#[serde(default)]`, so an older build ignores them and reads one space with all tabs.
//! - `tabs` stays the flat list of every tab, and the window's `active_tab` stays the flat
//!   index of the shown tab, so an older build opens on the same tab.
//! - A newer build reads an older file as one space (no `spaces` field), showing the saved
//!   `active_tab`.
//! - Statuses are never saved.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::config::clamp_width;
use crate::ids::{PaneRef, TabRef};
use crate::space::{MAX_PANES_PER_TAB, MAX_PANES_PER_WINDOW, SpacePart, Workspaces, sanitise_name};

/// One space as saved. `tabs` are indices into the window's flat tab list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceState {
    /// The user's rename; absent when the name is automatic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Flat indices of the space's tabs, in order.
    #[serde(default)]
    pub tabs: Vec<usize>,
    /// The flat index of the space's shown tab. It must be one of `tabs`.
    #[serde(default)]
    pub active_tab: usize,
    /// Whether the space shows its tab rows. Missing in a file means `true`.
    #[serde(default = "default_expanded")]
    pub expanded: bool,
}

fn default_expanded() -> bool {
    true
}

/// The sidebar state of a window, saved with its spaces.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SidebarState {
    /// The Cmd+B override; absent follows the config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<bool>,
    /// The width override in points; absent (saved only when the user dragged the handle)
    /// follows the config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_pt: Option<f64>,
}

impl SidebarState {
    /// The state with a width inside 160..400 pt (a non-finite width is dropped).
    #[must_use]
    pub fn sanitised(self) -> Self {
        Self {
            width_pt: self.width_pt.map(clamp_width),
            ..self
        }
    }
}

/// The fields the app adds to a window record. Flatten them into the window with
/// `#[serde(flatten)]`, or write them as three fields of the same names.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SpacesSession {
    /// The spaces in order. Empty in files written before spaces existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spaces: Vec<SpaceState>,
    /// Position of the shown space.
    #[serde(default)]
    pub active_space: usize,
    /// The sidebar state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<SidebarState>,
}

/// What [`capture`] produced.
#[derive(Debug, Clone, PartialEq)]
pub struct Captured {
    /// The fields to save.
    pub session: SpacesSession,
    /// The flat index of the shown tab, for the window's `active_tab` field.
    pub active_tab: usize,
}

/// Captures the spaces. The flat tab order is the order of [`Workspaces::flat_tabs`].
#[must_use]
pub fn capture(workspaces: &Workspaces, sidebar: Option<SidebarState>) -> Captured {
    let mut spaces = Vec::with_capacity(workspaces.len());
    let mut offset = 0;
    let mut active_tab = 0;
    for (index, space) in workspaces.spaces().iter().enumerate() {
        let flat_active = offset + space.active_tab_index();
        if index == workspaces.active_index() {
            active_tab = flat_active;
        }
        spaces.push(SpaceState {
            name: space.custom_name().map(str::to_owned),
            tabs: (offset..offset + space.tabs().len()).collect(),
            active_tab: flat_active,
            expanded: space.expanded(),
        });
        offset += space.tabs().len();
    }
    Captured {
        session: SpacesSession {
            spaces,
            active_space: workspaces.active_index(),
            sidebar,
        },
        active_tab,
    }
}

/// The result of [`repair`]: clean index lists and the warnings to log once.
#[derive(Debug, Clone, PartialEq)]
pub struct Repaired {
    /// Spaces with valid, unique, complete tab lists. Empty only when there are no tabs.
    pub spaces: Vec<SpaceState>,
    /// The shown space.
    pub active_space: usize,
    /// The flat index of the shown tab.
    pub active_tab: usize,
    /// The sidebar state, with its width clamped.
    pub sidebar: Option<SidebarState>,
    /// One line per repaired problem.
    pub warnings: Vec<String>,
}

/// Repairs saved spaces against `tab_count` flat tabs (FR-SB-3). Loading never panics.
///
/// - Indices out of range or listed twice are dropped (the first listing wins).
/// - Spaces left without tabs are dropped.
/// - Tabs in no space go to the last space.
/// - No space at all (an old file) gives one space with every tab, showing `active_tab_in`
///   when it is a valid flat index.
/// - `active_space` and each `active_tab` are made valid; the shown tab is the active
///   space's shown tab.
#[must_use]
pub fn repair(
    spaces_in: &[SpaceState],
    active_space_in: usize,
    active_tab_in: usize,
    tab_count: usize,
    sidebar: Option<SidebarState>,
) -> Repaired {
    let sidebar = sidebar.map(SidebarState::sanitised);
    let mut warnings = Vec::new();
    if tab_count == 0 {
        if !spaces_in.is_empty() {
            warnings.push("session: spaces without tabs dropped".to_owned());
        }
        return Repaired {
            spaces: Vec::new(),
            active_space: 0,
            active_tab: 0,
            sidebar,
            warnings,
        };
    }

    let mut claimed = vec![false; tab_count];
    let mut spaces: Vec<SpaceState> = Vec::new();
    let mut active_new = None;
    let mut kept_before_active = 0;
    for (index, space) in spaces_in.iter().enumerate() {
        let mut tabs = Vec::with_capacity(space.tabs.len());
        for &tab in &space.tabs {
            match claimed.get_mut(tab) {
                None => warnings.push(format!(
                    "session: space {index} lists tab {tab} out of range; dropped"
                )),
                Some(true) => warnings.push(format!(
                    "session: tab {tab} is listed twice; kept in its first space"
                )),
                Some(flag) => {
                    *flag = true;
                    tabs.push(tab);
                }
            }
        }
        if tabs.is_empty() {
            warnings.push(format!("session: space {index} has no tabs; dropped"));
            continue;
        }
        if index == active_space_in {
            active_new = Some(spaces.len());
        } else if index < active_space_in {
            kept_before_active += 1;
        }
        let active_tab = if tabs.contains(&space.active_tab) {
            space.active_tab
        } else {
            tabs[0]
        };
        spaces.push(SpaceState {
            name: space.name.as_deref().and_then(sanitise_name),
            tabs,
            active_tab,
            expanded: space.expanded,
        });
    }

    let orphans: Vec<usize> = (0..tab_count).filter(|tab| !claimed[*tab]).collect();
    if !orphans.is_empty() && !spaces_in.is_empty() {
        warnings.push(format!(
            "session: {} tab(s) in no space moved to the last space",
            orphans.len()
        ));
    }
    if let Some(last) = spaces.last_mut() {
        last.tabs.extend(orphans);
    } else {
        // A legacy file (no spaces) or one whose spaces were all dropped: one synthetic
        // space holding every tab, showing the saved tab.
        let shown = if active_tab_in < tab_count {
            active_tab_in
        } else {
            orphans.first().copied().unwrap_or(0)
        };
        spaces.push(SpaceState {
            name: None,
            active_tab: shown,
            tabs: orphans,
            expanded: true,
        });
    }

    let active_space = if let Some(index) = active_new {
        index
    } else {
        let fallback = kept_before_active.min(spaces.len() - 1);
        if !spaces_in.is_empty() && active_space_in >= spaces_in.len() {
            warnings.push(format!(
                "session: active space {active_space_in} out of range; shows space {fallback}"
            ));
        }
        fallback
    };
    let active_tab = spaces.get(active_space).map_or(0, |space| space.active_tab);
    Repaired {
        spaces,
        active_space,
        active_tab: active_tab.min(tab_count - 1),
        sidebar,
        warnings,
    }
}

/// The result of [`restore`].
#[derive(Debug, Clone, PartialEq)]
pub struct Restored {
    /// The rebuilt spaces.
    pub workspaces: Workspaces,
    /// Panes that are not in `workspaces`: cut on load by the D272 limits (16 per tab,
    /// 64 per window), or repeated ids. The app must not start them.
    pub dropped_panes: Vec<PaneRef>,
    /// The flat index of the shown tab (the same tab as `workspaces.shown_tab()`).
    pub active_tab: usize,
    /// The sidebar state, with its width clamped.
    pub sidebar: Option<SidebarState>,
    /// At most one diagnostic line for the whole restore: the first problem, with a count of
    /// the others. Empty when nothing was repaired.
    pub warnings: Vec<String>,
}

/// Rebuilds the spaces from a saved session.
///
/// `tabs` are `(id, panes)` in flat order, one entry per saved tab, so the space indices of
/// `session` address this list directly. The app skips a tab that would pass a D272 limit by
/// passing it with an empty pane list (D-SB-o); such a placeholder keeps the indices aligned
/// and is dropped without a diagnostic. The caller must give unique ids: a repeated [`TabRef`]
/// drops that tab and a repeated [`PaneRef`] drops the pane from its later place, both listed
/// in `dropped_panes`. A tab that ends with no pane is dropped too.
#[must_use]
pub fn restore(
    tabs: &[(TabRef, Vec<PaneRef>)],
    session: &SpacesSession,
    active_tab: usize,
) -> Restored {
    let limited = apply_pane_limits(tabs, session, active_tab);
    let tabs = limited.tabs.as_slice();
    let session = &limited.session;
    let repaired = repair(
        &session.spaces,
        session.active_space,
        limited.active_tab,
        tabs.len(),
        session.sidebar,
    );
    let parts: Vec<SpacePart> = repaired
        .spaces
        .iter()
        .map(|space| {
            let members: Vec<(TabRef, Vec<PaneRef>)> = space
                .tabs
                .iter()
                .filter_map(|&flat| tabs.get(flat).cloned())
                .collect();
            let active_tab = space
                .tabs
                .iter()
                .position(|&flat| flat == space.active_tab)
                .unwrap_or(0);
            SpacePart {
                name: space.name.clone(),
                expanded: space.expanded,
                tabs: members,
                active_tab,
            }
        })
        .collect();
    let workspaces = Workspaces::from_parts(parts, repaired.active_space);
    let mut problems = limited.warnings;
    problems.extend(repaired.warnings);
    if repaired.spaces.is_empty() {
        // Nothing to restore: the caller decides whether to open a window.
        problems.push("session: window has no tabs".to_owned());
    }
    Restored {
        workspaces,
        dropped_panes: limited.dropped,
        active_tab: repaired.active_tab,
        sidebar: repaired.sidebar,
        warnings: one_diagnostic(problems),
    }
}

/// One diagnostic per restore: the first problem, with a count of the others. Tabs skipped by
/// the app on the limits (empty pane lists, D-SB-o) are not problems and never reach this.
fn one_diagnostic(problems: Vec<String>) -> Vec<String> {
    let mut problems = problems.into_iter();
    let Some(first) = problems.next() else {
        return Vec::new();
    };
    match problems.len() {
        0 => vec![first],
        more => vec![format!("{first} (and {more} more)")],
    }
}

/// Tabs and session after the ids and the D272 limits were applied on load.
struct Limited {
    tabs: Vec<(TabRef, Vec<PaneRef>)>,
    session: SpacesSession,
    active_tab: usize,
    dropped: Vec<PaneRef>,
    warnings: Vec<String>,
}

/// Drops placeholders and repeated ids, then cuts panes over the limits (16 per tab, 64 per
/// window, in flat order). A tab left with no pane is removed, and the flat indices and the
/// shown space of the session are remapped.
fn apply_pane_limits(
    tabs: &[(TabRef, Vec<PaneRef>)],
    session: &SpacesSession,
    active_tab: usize,
) -> Limited {
    let mut budget = MAX_PANES_PER_WINDOW;
    let mut seen_tabs = BTreeSet::new();
    let mut seen_panes = BTreeSet::new();
    let mut kept_tabs = Vec::with_capacity(tabs.len());
    let mut remap: Vec<Option<usize>> = Vec::with_capacity(tabs.len());
    // Every pane offered by the input; `dropped` is computed at the end from what was kept.
    let mut offered: Vec<PaneRef> = Vec::new();
    let mut warnings = Vec::new();
    for (tab, panes) in tabs {
        offered.extend(panes.iter().copied());
        if panes.is_empty() {
            // A tab the app skipped on the limits (D-SB-o): a placeholder that keeps the flat
            // indices aligned. It is dropped without a diagnostic.
            remap.push(None);
            continue;
        }
        if !seen_tabs.insert(*tab) {
            warnings.push(format!(
                "session: tab {} listed twice; dropped with its panes",
                tab.get()
            ));
            remap.push(None);
            continue;
        }
        let mut unique = Vec::with_capacity(panes.len());
        for pane in panes {
            if seen_panes.insert(*pane) {
                unique.push(*pane);
            } else {
                warnings.push(format!(
                    "session: pane {} listed twice; kept in its first tab",
                    pane.get()
                ));
            }
        }
        let keep = unique.len().min(MAX_PANES_PER_TAB).min(budget);
        budget -= keep;
        if keep == 0 {
            warnings.push(format!(
                "session: tab {} has no pane or no room in the window; dropped",
                tab.get()
            ));
            remap.push(None);
        } else {
            remap.push(Some(kept_tabs.len()));
            kept_tabs.push((*tab, unique[..keep].to_vec()));
        }
    }
    // A pane is dropped only when no kept tab holds it: a repeated id whose first occurrence
    // stays in the window is not reported.
    let kept_panes: BTreeSet<PaneRef> = kept_tabs
        .iter()
        .flat_map(|(_, panes)| panes.iter().copied())
        .collect();
    let mut listed = BTreeSet::new();
    let dropped: Vec<PaneRef> = offered
        .into_iter()
        .filter(|pane| !kept_panes.contains(pane) && listed.insert(*pane))
        .collect();
    let cut = dropped.len();
    if cut > 0 {
        warnings.push(format!(
            "session: {cut} pane(s) dropped on load (repeated ids or the D272 limits)"
        ));
    }
    // A dropped tab maps to usize::MAX (removed below). An index that was already out of range
    // stays as it is, so `repair` still reports it.
    let map = |flat: usize| {
        if flat < tabs.len() {
            remap[flat].unwrap_or(usize::MAX)
        } else {
            flat
        }
    };
    let (spaces, active_space) = remap_spaces(session, map);
    Limited {
        tabs: kept_tabs,
        session: SpacesSession {
            spaces,
            active_space,
            sidebar: session.sidebar,
        },
        active_tab: map(active_tab),
        dropped,
        warnings,
    }
}

/// The saved spaces with their tab indices remapped by `map`, and the new shown space. A
/// space whose every tab was skipped or cut goes silently (the cut is reported by the caller).
fn remap_spaces(session: &SpacesSession, map: impl Fn(usize) -> usize) -> (Vec<SpaceState>, usize) {
    let mut spaces: Vec<SpaceState> = Vec::with_capacity(session.spaces.len());
    // The new position of each saved space, `None` for a space that went with its tabs.
    let mut space_map: Vec<Option<usize>> = Vec::with_capacity(session.spaces.len());
    for space in &session.spaces {
        let tabs: Vec<usize> = space
            .tabs
            .iter()
            .map(|&flat| map(flat))
            .filter(|&flat| flat != usize::MAX)
            .collect();
        if tabs.is_empty() && !space.tabs.is_empty() {
            space_map.push(None);
            continue;
        }
        space_map.push(Some(spaces.len()));
        spaces.push(SpaceState {
            name: space.name.clone(),
            tabs,
            active_tab: map(space.active_tab),
            expanded: space.expanded,
        });
    }
    // The shown space keeps its place. When it went, the space that takes its position is
    // shown (or the last one); an index that was already out of range stays for `repair`.
    let active_space = match space_map.get(session.active_space) {
        Some(Some(index)) => *index,
        Some(None) => space_map[..session.active_space]
            .iter()
            .flatten()
            .count()
            .min(spaces.len().saturating_sub(1)),
        None => session.active_space,
    };
    (spaces, active_space)
}
