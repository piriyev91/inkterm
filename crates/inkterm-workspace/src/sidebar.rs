//! The sidebar facade: [`Command`]s in, [`SidebarView`] out (FR-SB-1..FR-SB-7).

use std::time::Duration;

use crate::command::{Command, RowTarget};
use crate::config::{
    Detail, Presentation, STRIP_WIDTH_PT, SidebarConfig, clamp_width, presentation,
};
use crate::error::Error;
use crate::ids::{PaneRef, TabRef};
use crate::session::{self, Captured, Restored, SidebarState, SpacesSession};
use crate::space::{Removal, Space, Workspaces};
use crate::status::{self, Aggregate, Mark, StatusTracker, format_elapsed};
use crate::view::{
    BUTTON_DRAW_PT, BUTTON_HIT_PT, Button, DISCLOSURE_PT, Disclosure, HANDLE_HIT_PT, HEADER_TITLE,
    Header, INDENT_PT, ROW_GAP_PT, Rect, RowView, SidebarView, StripCell, row_height,
};

/// The texts of a row, supplied by the app (tab titles, pane labels and cwds are app data).
pub trait Labels {
    /// The label of a tab: its title, else the focused pane's title, else the process.
    fn tab_label(&self, tab: TabRef) -> String;
    /// The label of a pane: its name, else its OSC title, else the process name.
    fn pane_label(&self, pane: PaneRef) -> String;
    /// The secondary text of a pane: the basename of its cwd.
    fn pane_detail(&self, pane: PaneRef) -> Option<String>;
}

/// Everything a view depends on besides the model.
#[derive(Debug, Clone, Copy)]
pub struct ViewInput<'a> {
    /// The `[sidebar]` values.
    pub config: &'a SidebarConfig,
    /// Width of the window content in points.
    pub window_w: f64,
    /// Height of the window content in points.
    pub content_h: f64,
    /// Height of one terminal cell in points.
    pub cell_h: f64,
    /// Space the sidebar's first row starts below (the title strip, `title_inset`).
    pub title_inset: f64,
    /// The narrowest pane area that still fits: minimum pane width plus 20 columns (FR-SB-5).
    pub pane_area_min_w: f64,
    /// The requested scroll offset; clamped by the view.
    pub scroll: f64,
    /// The current time on the caller's origin, for elapsed text.
    pub now: Duration,
}

/// The sidebar state of one window: its spaces, statuses and overrides.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sidebar {
    spaces: Workspaces,
    status: StatusTracker,
    shown: Option<bool>,
    width_pt: Option<f64>,
    window_key: bool,
    window_visible: bool,
    focused: Option<PaneRef>,
}

impl Sidebar {
    /// An empty sidebar (a window with no panes yet).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The spaces.
    #[must_use]
    pub fn workspaces(&self) -> &Workspaces {
        &self.spaces
    }

    /// The statuses of the panes.
    #[must_use]
    pub fn status(&self) -> &StatusTracker {
        &self.status
    }

    /// The Cmd+B override, if set.
    #[must_use]
    pub fn shown_override(&self) -> Option<bool> {
        self.shown
    }

    /// The window's width override, if set.
    #[must_use]
    pub fn width_override(&self) -> Option<f64> {
        self.width_pt
    }

    /// The pane with keyboard focus, if any.
    #[must_use]
    pub fn focused(&self) -> Option<PaneRef> {
        self.focused
    }

    /// Restores the sidebar from a session (FR-SB-3). Tabs are `(id, panes)` in flat order;
    /// `active_tab` is the flat index written by [`Sidebar::capture`]. Returns the warnings of
    /// the repair with the restored sidebar.
    #[must_use]
    pub fn restore(
        tabs: &[(TabRef, Vec<PaneRef>)],
        session: &SpacesSession,
        active_tab: usize,
    ) -> Restored {
        session::restore(tabs, session, active_tab)
    }

    /// Installs a restored session: the spaces, the Cmd+B override and the width override.
    /// The statuses start empty, as they are never saved.
    #[must_use]
    pub fn from_restored(restored: &Restored) -> Self {
        let sidebar = restored.sidebar;
        Self {
            spaces: restored.workspaces.clone(),
            shown: sidebar.and_then(|s| s.shown),
            width_pt: sidebar.and_then(|s| s.width_pt).map(clamp_width),
            ..Self::default()
        }
    }

    /// Window is key and visible: marks are seen (D281).
    #[must_use]
    pub fn window_seen(&self) -> bool {
        self.window_key && self.window_visible
    }

    /// Captures the model for a session (FR-SB-3). The result's `active_tab` is the flat index
    /// of the shown tab, which keeps an older build on the same tab.
    #[must_use]
    pub fn capture(&self) -> Captured {
        let sidebar = (self.shown.is_some() || self.width_pt.is_some()).then_some(SidebarState {
            shown: self.shown,
            width_pt: self.width_pt,
        });
        session::capture(&self.spaces, sidebar)
    }

    /// Applies a command. Statuses of panes that left the window are dropped.
    ///
    /// # Errors
    /// The command names an unknown space, tab or pane, or it would break a pane limit or
    /// duplicate an id. The model is unchanged in that case.
    pub fn apply(&mut self, command: Command) -> Result<Removal, Error> {
        let removal = self.dispatch(command)?;
        self.refresh();
        Ok(removal)
    }

    fn dispatch(&mut self, command: Command) -> Result<Removal, Error> {
        let spaces = &mut self.spaces;
        match command {
            Command::AddSpace { cwd, tab, pane } => {
                spaces.add_space(cwd, tab, pane)?;
            }
            Command::RenameSpace { space, name } => spaces.rename_space(space, &name)?,
            Command::SetSpaceCwd { space, cwd } => spaces.set_space_cwd(space, cwd)?,
            Command::MoveSpace { space, to } => spaces.move_space(space, to)?,
            Command::SelectSpace(space) => spaces.select_space(space)?,
            Command::CycleSpace(dir) => spaces.cycle_space(dir),
            Command::GotoSpace(n) => spaces.goto_space(n),
            Command::CloseSpace(space) => return spaces.close_space(space),
            Command::AddTab { space, tab, pane } => spaces.add_tab(space, tab, pane)?,
            Command::SelectTab(tab) => spaces.select_tab(tab)?,
            Command::CycleTab(dir) => spaces.cycle_tab(dir),
            Command::GotoTab(n) => spaces.goto_tab(n),
            Command::RemoveTab(tab) => return spaces.remove_tab(tab),
            Command::MoveTab {
                tab,
                to_space,
                index,
            } => return spaces.move_tab(tab, to_space, index),
            Command::AddPane { tab, pane } => spaces.add_pane(tab, pane)?,
            Command::RemovePane(pane) => return spaces.remove_pane(pane),
            Command::MovePane { pane, target } => return spaces.move_pane(pane, target),
            Command::SetExpanded { target, expanded } => match target {
                RowTarget::Space(space) => spaces.set_space_expanded(space, expanded)?,
                RowTarget::Tab(tab) => spaces.set_tab_expanded(tab, expanded)?,
                RowTarget::Pane(_) => {}
            },
            Command::SetShown(shown) => self.shown = shown,
            Command::SetWidth(width) => self.width_pt = width.map(clamp_width),
            Command::SetWindowKey(key) => self.window_key = key,
            Command::SetWindowVisible(visible) => self.window_visible = visible,
            Command::FocusPane(pane) => {
                if spaces.tab_of_pane(pane).is_none() {
                    return Err(Error::UnknownPane(pane));
                }
                self.focused = Some(pane);
            }
            Command::Status { pane, event, now } => {
                if spaces.tab_of_pane(pane).is_some() {
                    let seen = self.is_seen(pane);
                    self.status.apply(pane, event, now, seen);
                }
            }
        }
        Ok(Removal::None)
    }

    /// A pane is seen when its tab is shown and the window is key and visible (D281).
    fn is_seen(&self, pane: PaneRef) -> bool {
        self.window_seen()
            && self
                .spaces
                .tab_of_pane(pane)
                .is_some_and(|tab| self.spaces.is_shown(tab))
    }

    /// Brings the derived state up to date after a command: drops statuses of gone panes,
    /// clears the focus of a gone pane, and marks the shown tab's panes seen.
    fn refresh(&mut self) {
        let spaces = &self.spaces;
        self.status
            .retain(|pane| spaces.tab_of_pane(pane).is_some());
        if self
            .focused
            .is_some_and(|pane| spaces.tab_of_pane(pane).is_none())
        {
            self.focused = None;
        }
        if self.window_seen()
            && let Some(tab) = spaces.shown_tab().and_then(|tab| spaces.tab(tab))
        {
            for pane in tab.panes() {
                self.status.mark_seen(*pane);
            }
        }
    }

    /// The view of the sidebar for this frame.
    #[must_use]
    pub fn view(&self, input: &ViewInput<'_>, labels: &dyn Labels) -> SidebarView {
        let config = input.config;
        let width_cfg = clamp_width(self.width_pt.unwrap_or(config.width_pt));
        let narrow = input.window_w - width_cfg < input.pane_area_min_w;
        let presentation = presentation(config, self.shown, self.spaces.len(), narrow);
        let width = match presentation {
            Presentation::Expanded => width_cfg,
            Presentation::Strip => STRIP_WIDTH_PT,
            Presentation::Hidden => 0.0,
        };
        let row_h = row_height(input.cell_h);
        let mut view = SidebarView {
            presentation,
            width,
            rect: Rect::new(0.0, 0.0, width, input.content_h),
            pane_origin_x: width,
            tab_bar_hidden: presentation == Presentation::Expanded,
            handle: None,
            header: None,
            rows: Vec::new(),
            strip: Vec::new(),
            scroll: 0.0,
            max_scroll: 0.0,
        };
        match presentation {
            Presentation::Hidden => {}
            Presentation::Strip => view.strip = self.strip_cells(input, row_h, width),
            Presentation::Expanded => {
                view.handle = Some(Rect::new(
                    width - HANDLE_HIT_PT / 2.0,
                    0.0,
                    HANDLE_HIT_PT,
                    input.content_h,
                ));
                view.header = Some(Header {
                    rect: Rect::new(0.0, input.title_inset, width, row_h),
                    title: HEADER_TITLE,
                    plus: button_at(width, input.title_inset, row_h, 0),
                });
                let top = input.title_inset + row_h;
                let rows = self.rows(input, labels, row_h, top, width);
                let extent = rows.last().map_or(0.0, |row| row.rect.y + row.rect.h - top);
                let visible = (input.content_h - top).max(0.0);
                let max_scroll = (extent - visible).max(0.0);
                let scroll = input.scroll.clamp(0.0, max_scroll);
                view.scroll = scroll;
                view.max_scroll = max_scroll;
                view.rows = rows
                    .into_iter()
                    .filter(|row| {
                        let y = row.rect.y - scroll;
                        y + row.rect.h > top && y < input.content_h
                    })
                    .map(|mut row| {
                        row.rect.y -= scroll;
                        row.close = shift_button(row.close, -scroll);
                        row.plus = row.plus.map(|plus| shift_button(plus, -scroll));
                        row.disclosure = row.disclosure.map(|d| Disclosure {
                            draw: Rect {
                                y: d.draw.y - scroll,
                                ..d.draw
                            },
                            hit: Rect {
                                y: d.hit.y - scroll,
                                ..d.hit
                            },
                            expanded: d.expanded,
                        });
                        row
                    })
                    .collect();
            }
        }
        view
    }

    /// The earliest time at which a visible running time changes text (D280). `None` when the
    /// sidebar is not expanded, the window is not seen, or no running pane row is in view.
    #[must_use]
    pub fn next_deadline(&self, input: &ViewInput<'_>, labels: &dyn Labels) -> Option<Duration> {
        if !self.window_visible || !input.config.elapsed || input.config.detail != Detail::Standard
        {
            return None;
        }
        let view = self.view(input, labels);
        if view.presentation != Presentation::Expanded {
            return None;
        }
        view.rows
            .iter()
            .filter_map(|row| match row.target {
                RowTarget::Pane(pane) => self.status.pane(pane).running_since(),
                _ => None,
            })
            .map(|since| status::next_elapsed_change(since, input.now))
            .min()
    }

    /// Builds the rows top to bottom with absolute y positions (scroll not applied yet).
    fn rows(
        &self,
        input: &ViewInput<'_>,
        labels: &dyn Labels,
        row_h: f64,
        top: f64,
        width: f64,
    ) -> Vec<RowView> {
        let config = input.config;
        let standard = config.detail == crate::config::Detail::Standard;
        let shown_space = self.spaces.active_index();
        let mut rows = Vec::new();
        let mut y = top;
        for (si, space) in self.spaces.spaces().iter().enumerate() {
            if si > 0 {
                y += ROW_GAP_PT;
            }
            let space_agg = self.aggregate(
                space
                    .tabs()
                    .iter()
                    .flat_map(|tab| tab.panes().iter().copied()),
            );
            rows.push(RowView {
                target: RowTarget::Space(space.id()),
                indent: 0.0,
                rect: Rect::new(0.0, y, width, row_h),
                label: space.display_name(),
                secondary: None,
                disclosure: Some(disclosure(0.0, y, row_h, space.expanded())),
                close: button_at(width, y, row_h, 0),
                plus: Some(button_at(width, y, row_h, 1)),
                mark: space_agg.mark,
                unseen: space_agg.unseen,
                elapsed: None,
                exit_text: None,
                active: si == shown_space,
            });
            y += row_h;
            if !space.expanded() {
                continue;
            }
            for tab in space.tabs() {
                let tab_agg = self.aggregate(tab.panes().iter().copied());
                let has_children = tab.panes().len() >= 2;
                rows.push(RowView {
                    target: RowTarget::Tab(tab.id()),
                    indent: INDENT_PT,
                    rect: Rect::new(0.0, y, width, row_h),
                    label: labels.tab_label(tab.id()),
                    secondary: None,
                    disclosure: has_children
                        .then(|| disclosure(INDENT_PT, y, row_h, tab.expanded())),
                    close: button_at(width, y, row_h, 0),
                    plus: None,
                    mark: tab_agg.mark,
                    unseen: tab_agg.unseen,
                    elapsed: None,
                    exit_text: None,
                    active: self.spaces.is_shown(tab.id()),
                });
                y += row_h;
                if !(has_children && tab.expanded()) {
                    continue;
                }
                for pane in tab.panes() {
                    let status = self.status.pane(*pane);
                    let elapsed = status
                        .running_since()
                        .filter(|_| standard && config.elapsed)
                        .map(|since| format_elapsed(input.now.saturating_sub(since)));
                    let exit_text = match status.result() {
                        Some(Mark::Failed(code)) if standard => Some(code.to_string()),
                        _ => None,
                    };
                    rows.push(RowView {
                        target: RowTarget::Pane(*pane),
                        indent: 2.0 * INDENT_PT,
                        rect: Rect::new(0.0, y, width, row_h),
                        label: labels.pane_label(*pane),
                        secondary: if standard {
                            labels.pane_detail(*pane)
                        } else {
                            None
                        },
                        disclosure: None,
                        close: button_at(width, y, row_h, 0),
                        plus: None,
                        mark: status.mark(),
                        unseen: status.output_unseen(),
                        elapsed,
                        exit_text,
                        active: self.focused == Some(*pane),
                    });
                    y += row_h;
                }
            }
        }
        rows
    }

    fn aggregate(&self, panes: impl Iterator<Item = PaneRef>) -> Aggregate {
        status::aggregate(panes.map(|pane| self.status.pane(pane)))
    }

    /// The collapsed strip: one cell per space (FR-SB-5). The letter is the name's first
    /// alphanumeric character. Spaces that share a letter get their digit 1..8, which matches
    /// Cmd+Ctrl+1..8; spaces at position 9 and later keep their letter.
    fn strip_cells(&self, input: &ViewInput<'_>, row_h: f64, width: f64) -> Vec<StripCell> {
        let names: Vec<String> = self
            .spaces
            .spaces()
            .iter()
            .map(Space::display_name)
            .collect();
        let letters: Vec<char> = names
            .iter()
            .map(|name| {
                name.chars()
                    .find(|c| c.is_alphanumeric())
                    .map_or('?', |c| c.to_ascii_uppercase())
            })
            .collect();
        let shared = |letter: char| letters.iter().filter(|l| **l == letter).count() > 1;
        self.spaces
            .spaces()
            .iter()
            .enumerate()
            .map(|(i, space)| {
                let letter = letters.get(i).copied().unwrap_or('?');
                let letter = match char::from_digit(u32::try_from(i + 1).unwrap_or(0), 10) {
                    Some(digit) if shared(letter) && i < 8 => digit,
                    _ => letter,
                };
                StripCell {
                    rect: Rect::new(
                        0.0,
                        input.title_inset + i as f64 * (row_h + ROW_GAP_PT),
                        width,
                        row_h,
                    ),
                    space: space.id(),
                    letter,
                    mark: self
                        .aggregate(space.tabs().iter().flat_map(|t| t.panes().iter().copied()))
                        .mark,
                    active: i == self.spaces.active_index(),
                }
            })
            .collect()
    }
}

/// A `+` or close button at the right of a row. `slot` 0 is the close button, 1 the `+` left of
/// it.
fn button_at(width: f64, y: f64, row_h: f64, slot: u8) -> Button {
    let slot = f64::from(slot);
    let draw_x = width - BUTTON_DRAW_PT - 4.0 - slot * (BUTTON_DRAW_PT + 4.0);
    let hit_x = width - BUTTON_HIT_PT - 2.0 - slot * (BUTTON_HIT_PT + 2.0);
    Button {
        draw: Rect::new(
            draw_x,
            y + (row_h - BUTTON_DRAW_PT) / 2.0,
            BUTTON_DRAW_PT,
            BUTTON_DRAW_PT,
        ),
        hit: Rect::new(
            hit_x,
            y + (row_h - BUTTON_HIT_PT) / 2.0,
            BUTTON_HIT_PT,
            BUTTON_HIT_PT,
        ),
    }
}

fn shift_button(button: Button, dy: f64) -> Button {
    Button {
        draw: Rect {
            y: button.draw.y + dy,
            ..button.draw
        },
        hit: Rect {
            y: button.hit.y + dy,
            ..button.hit
        },
    }
}

fn disclosure(indent: f64, y: f64, row_h: f64, expanded: bool) -> Disclosure {
    Disclosure {
        draw: Rect::new(
            indent,
            y + (row_h - DISCLOSURE_PT) / 2.0,
            DISCLOSURE_PT,
            DISCLOSURE_PT,
        ),
        hit: Rect::new(0.0, y, indent + DISCLOSURE_PT, row_h),
        expanded,
    }
}
