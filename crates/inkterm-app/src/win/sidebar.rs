//! The sidebar's drawing in one window (FR-SB-5, FR-SB-6, FR-SB-2, FR-SB-16 R1 and R2): the
//! cached `SidebarView` with its dirty state, the labels of its rows, the conversion of the view
//! into the renderer's plain structs, and the window title with the workspace name (D274).
//!
//! The view is rebuilt only when it is dirty (a model, status, label, hover, scroll, size, config
//! or look change, see the callers in `sidebar_glue.rs`, `frame.rs`, `events.rs` and `panes.rs`)
//! or when its presentation or narrow state changed. While the sidebar is hidden no view is built
//! at all. Nothing here requests a frame: the callers do, as before.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use inkterm_render::chrome::{
    self, Metrics, SidebarBody, SidebarCell, SidebarHeader, SidebarPill, SidebarProgram,
    SidebarRow, SidebarSpec, StatusMark,
};
use inkterm_render::model::geometry::Rect;
use inkterm_render::model::look::Scheme;
use inkterm_render::window::Chrome;
use inkterm_workspace::Presentation;
use inkterm_workspace::space::cwd_name;
use inkterm_workspace::view::{Rect as PtRect, RowView, StripCell};
use inkterm_workspace::{Labels, Mark, PaneRef, RowTarget, Side, SidebarView, Space, TabRef};

use super::Win;
use super::sidebar_focus::focus_ring;
use super::sidebar_input::{drop_preview_rect, ghost_line};
use super::srgb_u32;
use super::tabbar::{cached_process, never_focused_label};
use crate::layout::tree::PaneId;
use crate::pane::Pane;
use inkterm_core::sidebar::drop::{Dragged, DropTarget};
use inkterm_macos::macos;

/// The colours a sidebar is drawn in: the tab bar's set for the scheme (D-SB-ag, FR-SB-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Colours {
    /// The colour scheme (pill factors and the status palette).
    pub(crate) scheme: Scheme,
    /// The tab bar's bar tone (sRGB).
    pub(crate) paper: u32,
    /// The tab bar's label ink (sRGB).
    pub(crate) ink: u32,
    /// Increase Contrast.
    pub(crate) contrast: bool,
}

/// What a cached view was built for besides the model: the presentation and the narrow state
/// the layout settled (D-SB-v).
type Key = (Presentation, bool);

/// The cached view of one window's sidebar (FR-SB-16 R1).
#[derive(Debug)]
struct Cached {
    /// What the view was built for.
    key: Key,
    /// The view itself.
    view: SidebarView,
}

/// A press on the sidebar handle: where it landed and the width then, so the width follows the
/// pointer's travel and does not jump at the drag's start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HandlePress {
    /// The press x in points.
    pub(crate) x: f64,
    /// The press y in points.
    pub(crate) y: f64,
    /// The sidebar's width at the press, in points.
    pub(crate) width: f64,
    /// The sidebar's side: at the right one the width grows to the left (D461).
    pub(crate) side: Side,
}

/// A press on a sidebar row: where it landed and which row it is (FR-SB-10).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RowPress {
    /// The press x in points.
    pub(crate) x: f64,
    /// The press y in points.
    pub(crate) y: f64,
    /// The row pressed.
    pub(crate) row: RowTarget,
    /// `Model::sidebar_structure` when the press landed: the drag ends when it changes.
    pub(crate) structure: u64,
}

/// What a row drag would do where it is now, as drawn (FR-SB-10).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DropPreview {
    /// The 2 pt insertion line at this y.
    Line(f64),
    /// The row's highlight.
    Row(PtRect),
}

/// A row drag in progress: the dragged row and the resolved drop, `None` while the pointer is
/// not on a valid site (refused drops change nothing; dropping outside the sidebar cancels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RowDrag {
    /// The row being dragged.
    pub(crate) dragged: Dragged,
    /// The drop and its preview, when the site is valid.
    pub(crate) drop: Option<(DropTarget, DropPreview)>,
    /// `Model::sidebar_structure` the drop was resolved against.
    pub(crate) structure: u64,
}

/// The sidebar's drawing state of one window: the cached view, its dirty flag and the pointer
/// and scroll inputs (P7 sets them; P6 provides the setters only).
#[derive(Debug, Default)]
pub(crate) struct SidebarPaint {
    /// The view, once built.
    view: RefCell<Option<Cached>>,
    /// Something the view depends on changed since it was built.
    dirty: Cell<bool>,
    /// The row under the pointer.
    hover: Option<RowTarget>,
    /// The scroll offset of the rows, in points.
    scroll: f64,
    /// The width of the handle drag's ghost line in points, while the handle is dragged (D-SB-u).
    ghost: Option<f64>,
    /// A press on the handle that may still become a drag (FR-SB-5, 4 pt threshold).
    handle_press: Option<HandlePress>,
    /// When the last handle click ended without a drag: a second one soon after resets the
    /// width (FR-SB-5).
    last_handle_click: Option<Instant>,
    /// The last press on a row label and its time (double-click renames, FR-SB-9).
    last_row_click: Option<(RowTarget, Instant)>,
    /// A press landed in the sidebar: its release is the sidebar's too.
    pressed: bool,
    /// A press on a row that may become a drag (FR-SB-10, 4 pt threshold).
    row_press: Option<RowPress>,
    /// A row drag in progress: what is dragged and where it would land (FR-SB-10).
    row_drag: Option<RowDrag>,
    /// The sidebar has the keyboard focus (FR-SB-11 focus mode) and this row is selected.
    focus: Option<RowTarget>,
    /// The step the working and waiting marks were drawn in last; `None` when none moves
    /// (FR-SP-6).
    moving: Cell<Option<u32>>,
    /// Views built, for the e2e harness (FR-SB-16 R2: 0 while the sidebar is hidden).
    #[cfg(feature = "e2e-hooks")]
    builds: Cell<u64>,
}

impl SidebarPaint {
    /// The selected row while the sidebar has the keyboard focus; `None` outside focus mode.
    pub(crate) fn focus(&self) -> Option<RowTarget> {
        self.focus
    }

    /// Enters focus mode on `row`, or leaves it (`None`). A change redraws the focus ring.
    pub(crate) fn set_focus(&mut self, row: Option<RowTarget>) {
        if self.focus != row {
            self.focus = row;
            self.dirty.set(true);
        }
    }

    /// Something the view depends on changed: the next draw rebuilds it.
    pub(crate) fn mark_dirty(&self) {
        self.dirty.set(true);
    }

    /// The rectangle (points) of the first of `rows` that is in view, as drawn last.
    pub(crate) fn row_rect(&self, rows: &[RowTarget]) -> Option<PtRect> {
        let cached = self.view.borrow();
        let view = &cached.as_ref()?.view;
        rows.iter()
            .find_map(|t| view.rows.iter().find(|r| r.target == *t))
            .map(|r| r.rect)
    }

    /// The step of the moving marks as drawn; `None` when nothing in the sidebar moves.
    pub(crate) fn moving(&self) -> Option<u32> {
        self.moving.get()
    }

    /// The row under the pointer.
    pub(crate) fn hover(&self) -> Option<RowTarget> {
        self.hover
    }

    /// The scroll offset of the rows.
    pub(crate) fn scroll(&self) -> f64 {
        self.scroll
    }

    /// The handle drag's ghost width, while the handle is dragged.
    pub(crate) fn ghost(&self) -> Option<f64> {
        self.ghost
    }

    /// Sets or ends the ghost width. It moves the line only; the view does not change (D-SB-u).
    pub(crate) fn set_ghost(&mut self, ghost: Option<f64>) {
        self.ghost = ghost;
    }

    /// The handle press that may still become a drag.
    pub(crate) fn handle_press(&self) -> Option<HandlePress> {
        self.handle_press
    }

    /// Records or forgets the handle press.
    pub(crate) fn set_handle_press(&mut self, press: Option<HandlePress>) {
        self.handle_press = press;
    }

    /// When the last handle click ended without a drag.
    pub(crate) fn last_handle_click(&self) -> Option<Instant> {
        self.last_handle_click
    }

    /// The last press on a row label.
    pub(crate) fn last_row_click(&self) -> Option<(RowTarget, Instant)> {
        self.last_row_click
    }

    /// Records the last press on a row label (`None` forgets it).
    pub(crate) fn set_last_row_click(&mut self, at: Option<(RowTarget, Instant)>) {
        self.last_row_click = at;
    }

    /// Records the end time of a handle click (`None` forgets it).
    pub(crate) fn set_last_handle_click(&mut self, at: Option<Instant>) {
        self.last_handle_click = at;
    }

    /// Records whether a press landed in the sidebar.
    pub(crate) fn set_pressed(&mut self, pressed: bool) {
        self.pressed = pressed;
    }

    /// Returns whether a press landed in the sidebar and forgets it (the release of that press).
    pub(crate) fn take_pressed(&mut self) -> bool {
        std::mem::take(&mut self.pressed)
    }

    /// The row press that may still become a drag.
    pub(crate) fn row_press(&self) -> Option<RowPress> {
        self.row_press
    }

    /// Records or forgets the row press.
    pub(crate) fn set_row_press(&mut self, press: Option<RowPress>) {
        self.row_press = press;
    }

    /// The row drag in progress.
    pub(crate) fn row_drag(&self) -> Option<RowDrag> {
        self.row_drag
    }

    /// Records or ends the row drag.
    pub(crate) fn set_row_drag(&mut self, drag: Option<RowDrag>) {
        self.row_drag = drag;
    }

    /// Sets the row under the pointer; a change makes the view dirty.
    pub(crate) fn set_hover(&mut self, row: Option<RowTarget>) {
        if self.hover != row {
            self.hover = row;
            self.dirty.set(true);
        }
    }

    /// Sets the scroll offset; a change makes the view dirty.
    pub(crate) fn set_scroll(&mut self, scroll: f64) {
        if (self.scroll - scroll).abs() > f64::EPSILON {
            self.scroll = scroll;
            self.dirty.set(true);
        }
    }

    /// Runs `f` on the view for `key`. The view is built with `build` only when it is dirty or
    /// was built for another key. While hidden nothing is built and `None` is returned; the view
    /// is then marked dirty, so the first draw after a show rebuilds it (FR-SB-16 R2).
    pub(crate) fn with_view<R>(
        &self,
        presentation: Presentation,
        narrow: bool,
        build: impl FnOnce() -> SidebarView,
        f: impl FnOnce(&SidebarView) -> R,
    ) -> Option<R> {
        if presentation == Presentation::Hidden {
            self.dirty.set(true);
            return None;
        }
        let key = (presentation, narrow);
        let stale = self.dirty.get()
            || self
                .view
                .borrow()
                .as_ref()
                .is_none_or(|cached| cached.key != key);
        if stale {
            let view = build();
            #[cfg(feature = "e2e-hooks")]
            self.builds.set(self.builds.get() + 1);
            *self.view.borrow_mut() = Some(Cached { key, view });
            self.dirty.set(false);
        }
        let cached = self.view.borrow();
        cached.as_ref().map(|cached| f(&cached.view))
    }

    /// Views built so far (e2e-hooks only; FR-SB-16 R2 asserts it stays 0 while hidden).
    #[cfg(feature = "e2e-hooks")]
    #[allow(dead_code, reason = "read by the T-SB-E2E harness (WP-SB10)")]
    pub(crate) fn builds(&self) -> u64 {
        self.builds.get()
    }
}

/// The labels of the rows, read from the window's panes and tabs (FR-SB-7, D-SB-ad). They are
/// asked only when the view is built, which happens on events, never on a timer.
struct WinLabels<'a> {
    /// The window.
    win: &'a Win,
    /// The time of the build, for the process lookup cache.
    now: Instant,
}

impl Labels for WinLabels<'_> {
    fn tab_label(&self, tab: TabRef) -> String {
        self.win
            .model
            .tabs()
            .iter()
            .find(|t| t.id.0 == tab.get())
            .map_or_else(String::new, |t| {
                let label = self.win.tab_label(t);
                // A rename is shown as typed; a shell's `user@host:path` title by its folder.
                if t.title().is_some() {
                    label
                } else {
                    short_title(&label)
                }
            })
    }

    fn pane_label(&self, pane: PaneRef) -> String {
        let Some(p) = self.win.pane_ref(PaneId(pane.get())) else {
            return String::new();
        };
        // The pane's own name (FR-SB-9) comes before its title.
        if let Some(name) = &p.name {
            return name.clone();
        }
        if let Some(title) = &p.title {
            return short_title(title);
        }
        never_focused_label(&p.auto_title, || {
            cached_process(&p.label_cache, self.now, || pane_process(p))
        })
    }

    fn pane_detail(&self, pane: PaneRef) -> Option<String> {
        let p = self.win.pane_ref(PaneId(pane.get()))?;
        let hosts: Vec<String> = macos::host_name().into_iter().collect();
        let cwd = crate::session_glue::pane_cwd(&p.term, &hosts)?;
        cwd_name(&cwd)
    }
}

/// A shell prompt title (`user@host:~/path`, `user@host: /path`) as the last folder of its
/// path (`path`, `~` for home, `/` for the root); any other title unchanged. A bare
/// `user@host` stays as it is: it names the machine, not a folder.
pub(crate) fn short_title(title: &str) -> String {
    let t = title.trim();
    let Some((who, rest)) = t.split_once(':') else {
        return title.to_owned();
    };
    let ident = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
    };
    let is_user_host = who
        .split_once('@')
        .is_some_and(|(user, host)| ident(user) && ident(host));
    let path = rest.trim();
    if !is_user_host || path.is_empty() || path.contains(char::is_whitespace) {
        return title.to_owned();
    }
    match path.trim_end_matches('/').rsplit('/').next() {
        Some("") => "/".to_owned(),
        Some(last) => last.to_owned(),
        None => title.to_owned(),
    }
}

/// The foreground process name of a pane, else its shell's.
fn pane_process(p: &Pane) -> Option<String> {
    p.term
        .foreground_job()
        .or_else(|| p.term.child_pid())
        .and_then(macos::process_name)
}

/// The window title: `<workspace> - <title>` with two or more workspaces (FR-SB-2, D274), else
/// the title alone.
pub(crate) fn compose_title(workspaces: usize, workspace: Option<String>, title: &str) -> String {
    match workspace {
        Some(name) if workspaces >= 2 => format!("{name} - {title}"),
        _ => title.to_owned(),
    }
}

/// A view rectangle (points, top-left origin) as the renderer's rectangle.
pub(super) fn rect(r: PtRect) -> Rect {
    Rect {
        x0: r.x as f32,
        y0: r.y as f32,
        x1: (r.x + r.w) as f32,
        y1: (r.y + r.h) as f32,
    }
}

/// A status mark as the renderer's mark (FR-SB-7).
fn status_mark(mark: Mark) -> StatusMark {
    match mark {
        Mark::Waiting => StatusMark::Waiting,
        Mark::ProgramError => StatusMark::Error,
        Mark::ProgramDone => StatusMark::Done,
        Mark::Working => StatusMark::Working,
        Mark::Bell => StatusMark::Bell,
        Mark::Running => StatusMark::Running,
        Mark::Failed(code) => StatusMark::Failed(code),
        Mark::Ok => StatusMark::Ok,
    }
}

/// One row of the list as the renderer's row.
fn row(r: &RowView) -> SidebarRow {
    // The shown workspace is the current row (a bold label only); `active` is the selected row
    // alone (the shown tab or the focused pane), so exactly one row is selected.
    let is_space = matches!(r.target, RowTarget::Space(_));
    SidebarRow {
        rect: rect(r.rect),
        indent: r.indent as f32,
        disclosure: r.disclosure.map(|d| (rect(d.draw), d.expanded)),
        label: r.label.clone(),
        secondary: r.secondary.clone(),
        plus: r.plus.map(|b| rect(b.draw)),
        close: rect(r.close.draw),
        mark: r.mark.map(status_mark),
        unseen: r.unseen,
        elapsed: r.elapsed.clone(),
        exit_text: r.exit_text.clone(),
        program: r.program.as_ref().map(|p| SidebarProgram {
            reason: p.reason.map(str::to_owned),
            time: p.time.clone(),
        }),
        active: r.active && !is_space,
        current: r.active && is_space,
        divider: r.divider,
        tile: is_space.then(|| tile_letter(&r.label)),
        count: r.count,
        chip: None,
        glow: 0.0,
    }
}

/// The letter on a workspace's tile: the first letter or digit of its name, upper case.
fn tile_letter(name: &str) -> char {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .and_then(|c| c.to_uppercase().next())
        .unwrap_or('#')
}

/// Which shortcut chips the rows show while a modifier is held (Raycast's held-Command hints).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chips {
    /// None: no modifier held long enough.
    Off,
    /// Command: `⌘1`..`⌘8` on the shown workspace's tabs, `⌘9` on its last.
    Tabs,
    /// Command and Control: `⌃⌘1`..`⌃⌘8` on the workspaces, `⌃⌘9` on the last.
    Spaces,
}

/// The number Command+N (or Control+Command+N) gives the `i`-th (0-based) of `n` items: 1..8,
/// and 9 for the last one when it is past the eighth.
fn chip_number(i: usize, n: usize) -> Option<usize> {
    if i < 8 {
        Some(i + 1)
    } else if i + 1 == n {
        Some(9)
    } else {
        None
    }
}

/// Puts the shortcut chips on `rows` (renderer rows, in view order) for `views` (the same rows
/// of the view model).
fn put_chips(rows: &mut [SidebarRow], views: &[RowView], chips: Chips) {
    match chips {
        Chips::Off => {}
        Chips::Spaces => {
            let spaces: Vec<usize> = views
                .iter()
                .enumerate()
                .filter(|(_, v)| matches!(v.target, RowTarget::Space(_)))
                .map(|(i, _)| i)
                .collect();
            for (k, &i) in spaces.iter().enumerate() {
                rows[i].chip = chip_number(k, spaces.len()).map(|n| format!("\u{2303}\u{2318}{n}"));
            }
        }
        Chips::Tabs => {
            // The tab rows under the shown workspace's row, up to the next workspace row.
            let Some(start) = views
                .iter()
                .position(|v| matches!(v.target, RowTarget::Space(_)) && v.active)
            else {
                return;
            };
            let tabs: Vec<usize> = views[start + 1..]
                .iter()
                .take_while(|v| !matches!(v.target, RowTarget::Space(_)))
                .enumerate()
                .filter(|(_, v)| matches!(v.target, RowTarget::Tab(_)))
                .map(|(i, _)| start + 1 + i)
                .collect();
            for (k, &i) in tabs.iter().enumerate() {
                rows[i].chip = chip_number(k, tabs.len()).map(|n| format!("\u{2318}{n}"));
            }
        }
    }
}

/// One cell of the collapsed strip as the renderer's cell.
fn cell(c: &StripCell) -> SidebarCell {
    SidebarCell {
        rect: rect(c.rect),
        letter: c.letter,
        mark: c.mark.map(status_mark),
        active: c.active,
    }
}

/// Converts the view model into the renderer's spec (FR-SB-5). `None` when hidden. The hover row
/// becomes the index of its row in view.
pub(crate) fn sidebar_spec(
    view: &SidebarView,
    side: Side,
    colours: Colours,
    hover: Option<RowTarget>,
    chips: Chips,
) -> Option<SidebarSpec> {
    let body = match view.presentation {
        Presentation::Hidden => return None,
        Presentation::Expanded => {
            let header = view.header.as_ref()?;
            SidebarBody::Expanded {
                header: SidebarHeader {
                    rect: rect(header.rect),
                    title: header.title.to_owned(),
                    plus: rect(header.plus.draw),
                    waiting: header.waiting.as_ref().map(|p| SidebarPill {
                        rect: rect(p.rect),
                        text: p.text.clone(),
                        any: p.any,
                    }),
                },
                rows: {
                    let mut rows: Vec<SidebarRow> = view.rows.iter().map(row).collect();
                    put_chips(&mut rows, &view.rows, chips);
                    rows
                },
                hover: hover.and_then(|h| view.rows.iter().position(|r| r.target == h)),
            }
        }
        Presentation::Strip => SidebarBody::Strip {
            cells: view.strip.iter().map(cell).collect(),
        },
    };
    Some(SidebarSpec {
        scheme: colours.scheme,
        paper: colours.paper,
        ink: colours.ink,
        increase_contrast: colours.contrast,
        rect: rect(view.rect),
        right: side == Side::Right,
        step: None,
        ready: None,
        body,
        hosts: None,
    })
}

/// How long Command must be held alone before the sidebar shows its shortcut chips, so a
/// Command chord (Cmd+C) never flashes them.
const CHIPS_AFTER: std::time::Duration = std::time::Duration::from_millis(400);

impl Win {
    /// The shortcut chips to draw this frame.
    pub(crate) fn sidebar_chips(&self) -> Chips {
        self.chips
    }

    /// Follows a modifier change: Command alone (or with Control) starts the hold; anything
    /// else ends it and hides the chips.
    pub(crate) fn chips_modifiers(&mut self, state: winit::keyboard::ModifiersState) {
        let held = state.super_key() && !state.shift_key() && !state.alt_key();
        if held {
            if self.cmd_down.is_none() {
                self.cmd_down = Some(Instant::now());
            }
        } else {
            self.cmd_down = None;
        }
        // Control changes the chips' kind at once while they show.
        self.update_chips(Instant::now());
        if self.force_frame {
            self.window.request_redraw();
        }
    }

    /// A key other than a modifier went down: the hold was a chord.
    pub(crate) fn chips_key_pressed(&mut self) {
        if self.cmd_down.take().is_some() || self.chips != Chips::Off {
            self.update_chips(Instant::now());
            if self.force_frame {
                self.window.request_redraw();
            }
        }
    }

    /// Sets the chips for `now`; a change forces the frame (nothing else may have changed).
    pub(crate) fn update_chips(&mut self, now: Instant) {
        let due = self
            .cmd_down
            .is_some_and(|t| now.saturating_duration_since(t) >= CHIPS_AFTER);
        let chips = if !due || self.model.sidebar_presentation() != Presentation::Expanded {
            Chips::Off
        } else if self.modifiers.state().control_key() {
            Chips::Spaces
        } else {
            Chips::Tabs
        };
        if chips != self.chips {
            self.chips = chips;
            self.force_frame = true;
        }
    }

    /// The frame that shows the chips once Command has been held long enough.
    pub(crate) fn chips_deadline(&self) -> Option<Instant> {
        if self.chips != Chips::Off {
            return None;
        }
        self.cmd_down.map(|t| t + CHIPS_AFTER)
    }

    /// Sets the row under the pointer. P7 (mouse input) calls it; P6 has no caller yet.
    #[allow(dead_code, reason = "P7 mouse input sets the hover row")]
    pub(crate) fn sidebar_set_hover(&mut self, row: Option<RowTarget>) {
        self.sidebar_paint.set_hover(row);
    }

    /// Sets the scroll offset of the sidebar rows. P7 (wheel and trackpad) calls it.
    #[allow(dead_code, reason = "P7 mouse input sets the scroll offset")]
    pub(crate) fn sidebar_set_scroll(&mut self, scroll: f64) {
        self.sidebar_paint.set_scroll(scroll);
    }

    /// The scroll offset that shows `target` fully, from a view built flat (scroll 0, all rows)
    /// so a row out of view is found too (FR-SB-9). `None` when the sidebar has no such row.
    pub(crate) fn sidebar_reveal_scroll(&self, target: RowTarget) -> Option<f64> {
        let now = Instant::now();
        let config = self.sidebar_config_here();
        let mut input = self.sidebar_view_input(self.panes.active_id(), &config, now);
        let (bottom, current) = (input.content_h, input.scroll);
        input.scroll = 0.0;
        input.content_h = 1.0e9;
        let labels = WinLabels { win: self, now };
        let view = self.model.sidebar.view(&input, &labels);
        let row = view.rows.iter().find(|r| r.target == target)?;
        let top = view
            .header
            .as_ref()
            .map_or(view.rect.y, |h| h.rect.y + h.rect.h);
        let extent = view.rows.last().map_or(0.0, |r| r.rect.y + r.rect.h - top);
        let max = (extent - (bottom - top).max(0.0)).max(0.0);
        Some(inkterm_core::sidebar::rename::reveal_scroll(
            current, row.rect.y, row.rect.h, top, bottom, max,
        ))
    }

    /// Builds the view of this window's sidebar now (FR-SB-5).
    pub(crate) fn build_sidebar_view(&self, pn: PaneId, now: Instant) -> SidebarView {
        let config = self.sidebar_config_here();
        let mut input = self.sidebar_view_input(pn, &config, now);
        let labels = WinLabels { win: self, now };
        let full = input.content_h + self.hosts_ui.reserve();
        input.content_h = full;
        if self.has_host_rows() {
            // The hosts and gateways take the lower end (FR-HOST-1): the rows end where they start.
            let (scroll, all) = (input.scroll, f64::from(f32::MAX));
            (input.scroll, input.content_h) = (0.0, all);
            let view = self.model.sidebar.view(&input, &labels);
            let top = view.header.as_ref().map_or(0.0, |h| h.rect.y + h.rect.h);
            let spaces = view.rows.last().map_or(0.0, |r| r.rect.y + r.rect.h - top);
            input.scroll = scroll;
            input.content_h = self.place_hosts((view.rect.x, view.width), top, full, spaces);
        } else {
            self.place_hosts((0.0, 0.0), 0.0, full, 0.0);
        }
        let mut view = self.model.sidebar.view(&input, &labels);
        // The sidebar itself and its handle keep the window's height.
        view.rect.h = full;
        if let Some(handle) = &mut view.handle {
            handle.h = full;
        }
        view
    }

    /// The view with every row (none scrolled out), for the keys that walk rows the pointer
    /// cannot see (FR-SB-11), with the content height the rows are clipped to. Not cached: only
    /// a key press asks for it.
    pub(crate) fn build_full_sidebar_view(&self, now: Instant) -> (SidebarView, f64) {
        let config = self.sidebar_config_here();
        let mut input = self.sidebar_view_input(self.panes.active_id(), &config, now);
        let content_h = input.content_h;
        input.content_h = f64::from(f32::MAX);
        input.scroll = 0.0;
        let labels = WinLabels { win: self, now };
        (self.model.sidebar.view(&input, &labels), content_h)
    }

    /// Adds the sidebar to the chrome of this frame (FR-SB-5, FR-SB-6). Nothing is built while it
    /// is hidden, and the cached view is rebuilt only when it is dirty (FR-SB-16 R1, R2).
    pub(crate) fn sidebar_chrome(&self, ch: &mut Chrome, m: &Metrics) {
        let eff = self.eff();
        let colours = Colours {
            scheme: eff.scheme(),
            paper: srgb_u32(eff.theme.paper),
            ink: srgb_u32(eff.default_ink()),
            contrast: self.look.increase_contrast,
        };
        let presentation = self.model.sidebar_presentation();
        let narrow = self.model.sidebar_narrow();
        let hover = self.sidebar_paint.hover();
        let ghost = self.sidebar_paint.ghost();
        let side = self.model.sidebar_side();
        let focus = self.sidebar_ring();
        let preview = self
            .sidebar_paint
            .row_drag()
            .and_then(|drag| drag.drop)
            .map(|(_, preview)| preview);
        let now = Instant::now();
        let step = self.sidebar_step(now);
        self.sidebar_paint.moving.set(None);
        self.sidebar_paint.with_view(
            presentation,
            narrow,
            || self.build_sidebar_view(self.panes.active_id(), now),
            |view| {
                if let Some(mut spec) =
                    sidebar_spec(view, side, colours, hover, self.sidebar_chips())
                {
                    // Only the rows in view move, and only in the expanded sidebar (FR-SP-6).
                    let moves = |row: &RowView| {
                        matches!(row.mark, Some(Mark::Working | Mark::Waiting))
                            && (row.disclosure.is_none_or(|d| !d.expanded)
                                || !matches!(row.target, RowTarget::Space(_)))
                    };
                    spec.ready = eff.ready;
                    spec.hosts = self.hosts_spec();
                    spec.step = step.filter(|_| view.rows.iter().any(moves));
                    self.sidebar_paint.moving.set(spec.step);
                    if let (Some((targets, glow)), SidebarBody::Expanded { rows, .. }) =
                        (self.point_glow(), &mut spec.body)
                        && let Some(i) = targets
                            .iter()
                            .find_map(|t| view.rows.iter().position(|r| r.target == *t))
                    {
                        rows[i].glow = glow;
                    }
                    chrome::sidebar(ch, m, &spec);
                }
                let ring = focus
                    .and_then(|target| view.rows.iter().find(|r| r.target == target))
                    .map(|row| row.rect)
                    .or_else(|| self.host_focus_rect());
                if let Some(row) = ring {
                    let scale = f64::from(self.panes.active().geo.scale.max(0.5));
                    for edge in focus_ring(row, scale, colours.ink) {
                        ch.rect(edge);
                    }
                }
                if let Some(width) = ghost {
                    let scale = f64::from(self.panes.active().geo.scale.max(0.5));
                    ch.rect(ghost_line(view.rect, side, width, scale, colours.ink));
                }
                if let Some(preview) = preview {
                    let scale = f64::from(self.panes.active().geo.scale.max(0.5));
                    ch.rect(drop_preview_rect(preview, view.rect, scale, colours.ink));
                }
            },
        );
    }

    /// The window title for `title`, with the shown workspace's name when there are two or more
    /// workspaces (FR-SB-2, D274).
    pub(crate) fn window_title(&self, title: &str) -> String {
        let spaces = self.model.sidebar.workspaces();
        compose_title(
            spaces.len(),
            spaces.active_space().map(Space::display_name),
            title,
        )
    }

    /// Sets the native window title from the focused pane's title (or automatic title) and the
    /// workspace name (FR-SB-2, D274).
    pub(crate) fn sync_window_title(&self) {
        let Some(pane) = self.pane_ref(self.model.focused()) else {
            return;
        };
        let title = pane
            .host_name()
            .or(pane.title.as_deref())
            .unwrap_or(&pane.auto_title);
        self.window.set_title(&self.window_title(title));
        self.title_rev.set(self.title_rev.get().wrapping_add(1));
    }
}

#[cfg(test)]
mod tests {
    //! The sidebar's cache (FR-SB-16 R1, R2), its conversion to the renderer's spec (FR-SB-5,
    //! FR-SB-7) and the window title (FR-SB-2). The view comes from the workspace crate.

    use super::*;
    use inkterm_workspace::config::Mode;
    use inkterm_workspace::{Command, Event, Sidebar, SidebarConfig, ViewInput};
    use std::time::Duration;

    #[test]
    fn a_shell_prompt_title_shows_only_its_folder() {
        assert_eq!(short_title("user@mac:~/Documents/work"), "work");
        assert_eq!(short_title("me@host: ~/src/inkterm/"), "inkterm");
        assert_eq!(short_title("me@host:~"), "~");
        assert_eq!(short_title("me@host:/"), "/");
        // Not a prompt title: unchanged.
        assert_eq!(short_title("vim notes.md"), "vim notes.md");
        assert_eq!(short_title("me@host"), "me@host");
        assert_eq!(short_title("Retail Devops"), "Retail Devops");
        assert_eq!(short_title("http://x:8080"), "http://x:8080");
        assert_eq!(short_title("a@b: some words"), "a@b: some words");
    }

    #[test]
    fn chip_numbers_are_one_to_eight_then_nine_for_the_last() {
        let got: Vec<Option<usize>> = (0..11).map(|i| chip_number(i, 11)).collect();
        assert_eq!(
            got,
            [
                Some(1),
                Some(2),
                Some(3),
                Some(4),
                Some(5),
                Some(6),
                Some(7),
                Some(8),
                None,
                None,
                Some(9)
            ]
        );
        assert_eq!(chip_number(8, 9), Some(9));
    }

    #[test]
    fn the_initial_of_a_workspace_is_its_first_letter_or_digit() {
        assert_eq!(tile_letter("work"), 'W');
        assert_eq!(tile_letter("  2fa"), '2');
        assert_eq!(tile_letter("--"), '#');
    }

    /// Labels that name rows by their ids.
    struct Names;

    impl Labels for Names {
        fn tab_label(&self, tab: TabRef) -> String {
            format!("tab{}", tab.get())
        }

        fn pane_label(&self, pane: PaneRef) -> String {
            format!("pane{}", pane.get())
        }

        fn pane_detail(&self, pane: PaneRef) -> Option<String> {
            Some(format!("dir{}", pane.get()))
        }
    }

    fn colours(scheme: Scheme) -> Colours {
        Colours {
            scheme,
            paper: 0x00F4_EFE6,
            ink: 0x001E_1A16,
            contrast: false,
        }
    }

    /// A view of `sidebar` at `now`, shown expanded.
    fn view_of(sidebar: &Sidebar, now: Duration, labels: &dyn Labels) -> SidebarView {
        let config = SidebarConfig {
            mode: Mode::Always,
            elapsed: true,
            ..SidebarConfig::default()
        };
        let input = ViewInput {
            config: &config,
            window_w: 1200.0,
            content_h: 800.0,
            cell_h: 16.0,
            cell_w: 8.0,
            waiting: 0,
            title_inset: 28.0,
            pane_area_min_w: 300.0,
            narrow: Some(false),
            scroll: 0.0,
            now,
        };
        sidebar.view(&input, labels)
    }

    /// One space with a single-pane tab 2 (running since 0 s) and a two-pane tab 1.
    fn two_tabs() -> Sidebar {
        let mut s = Sidebar::new();
        s.apply(Command::AddSpace {
            cwd: None,
            tab: TabRef::new(1),
            pane: PaneRef::new(10),
        })
        .expect("space");
        s.apply(Command::AddPane {
            tab: TabRef::new(1),
            pane: PaneRef::new(11),
        })
        .expect("pane");
        let space = s.workspaces().space_of_tab(TabRef::new(1)).expect("space");
        s.apply(Command::AddTab {
            space,
            tab: TabRef::new(2),
            pane: PaneRef::new(20),
        })
        .expect("tab");
        s.apply(Command::Status {
            pane: PaneRef::new(20),
            event: Event::CommandRunning { running: true },
            now: Duration::ZERO,
        })
        .expect("status");
        s
    }

    fn row_of(spec: &SidebarSpec, label: &str) -> SidebarRow {
        match &spec.body {
            SidebarBody::Expanded { rows, .. } => rows
                .iter()
                .find(|r| r.label == label)
                .cloned()
                .expect("row in view"),
            SidebarBody::Strip { .. } => panic!("expected the expanded list"),
        }
    }

    #[test]
    fn the_view_is_built_once_until_it_is_dirty_or_its_key_changes() {
        let paint = SidebarPaint::default();
        let builds = Cell::new(0_u32);
        let sidebar = Sidebar::new();
        let build = || {
            builds.set(builds.get() + 1);
            view_of(&sidebar, Duration::ZERO, &Names)
        };
        let show = |p: Presentation, narrow: bool| {
            paint.with_view(p, narrow, build, |_| ()).expect("shown");
        };
        show(Presentation::Expanded, false);
        show(Presentation::Expanded, false);
        assert_eq!(builds.get(), 1, "no rebuild without a dirty mark");
        paint.mark_dirty();
        show(Presentation::Expanded, false);
        assert_eq!(builds.get(), 2, "a dirty view is rebuilt once");
        show(Presentation::Expanded, false);
        assert_eq!(builds.get(), 2);
        show(Presentation::Strip, false);
        assert_eq!(builds.get(), 3, "a presentation change rebuilds");
        show(Presentation::Strip, true);
        assert_eq!(builds.get(), 4, "a narrow change rebuilds");
    }

    #[test]
    fn hidden_builds_nothing_and_the_first_shown_draw_rebuilds() {
        let paint = SidebarPaint::default();
        let builds = Cell::new(0_u32);
        let sidebar = Sidebar::new();
        let build = || {
            builds.set(builds.get() + 1);
            view_of(&sidebar, Duration::ZERO, &Names)
        };
        for _ in 0..10 {
            assert!(
                paint
                    .with_view(Presentation::Hidden, false, build, |_| ())
                    .is_none()
            );
        }
        assert_eq!(builds.get(), 0, "FR-SB-16 R2: no view while hidden");
        paint
            .with_view(Presentation::Expanded, false, build, |_| ())
            .expect("shown");
        assert_eq!(builds.get(), 1, "shown again: built once");
    }

    #[test]
    fn hover_and_scroll_make_the_view_dirty_only_when_they_change() {
        let mut paint = SidebarPaint::default();
        let builds = Cell::new(0_u32);
        let sidebar = Sidebar::new();
        let build = || {
            builds.set(builds.get() + 1);
            view_of(&sidebar, Duration::ZERO, &Names)
        };
        paint
            .with_view(Presentation::Expanded, false, build, |_| ())
            .expect("shown");
        paint.set_hover(None);
        paint.set_scroll(0.0);
        paint
            .with_view(Presentation::Expanded, false, build, |_| ())
            .expect("shown");
        assert_eq!(builds.get(), 1, "unchanged inputs keep the view");
        paint.set_hover(Some(RowTarget::Tab(TabRef::new(2))));
        paint
            .with_view(Presentation::Expanded, false, build, |_| ())
            .expect("shown");
        paint.set_scroll(12.0);
        paint
            .with_view(Presentation::Expanded, false, build, |_| ())
            .expect("shown");
        assert_eq!(builds.get(), 3);
    }

    #[test]
    fn a_running_single_pane_tab_shows_its_elapsed_time_on_its_row() {
        let sidebar = two_tabs();
        let view = view_of(&sidebar, Duration::from_secs(5), &Names);
        let spec = sidebar_spec(&view, Side::Left, colours(Scheme::Paper), None, Chips::Off)
            .expect("shown");
        let tab = row_of(&spec, "tab2");
        assert_eq!(tab.elapsed.as_deref(), Some("5s"));
        assert_eq!(tab.mark, Some(StatusMark::Running));
        let multi = row_of(&spec, "tab1");
        assert_eq!(
            multi.elapsed, None,
            "a tab with two panes shows its panes' times"
        );
    }

    #[test]
    fn the_hover_row_becomes_its_index_and_the_shown_row_is_active() {
        let sidebar = two_tabs();
        let view = view_of(&sidebar, Duration::ZERO, &Names);
        let hover = Some(RowTarget::Tab(TabRef::new(2)));
        let spec = sidebar_spec(&view, Side::Left, colours(Scheme::Paper), hover, Chips::Off)
            .expect("shown");
        let SidebarBody::Expanded { rows, hover, .. } = &spec.body else {
            panic!("expanded");
        };
        let index = rows.iter().position(|r| r.label == "tab2");
        assert_eq!(*hover, index);
        assert!(hover.is_some());
        let none = sidebar_spec(&view, Side::Left, colours(Scheme::Paper), None, Chips::Off)
            .expect("shown");
        let SidebarBody::Expanded { hover, .. } = &none.body else {
            panic!("expanded");
        };
        assert_eq!(*hover, None);
    }

    #[test]
    fn the_colours_and_contrast_reach_the_spec() {
        let sidebar = two_tabs();
        let view = view_of(&sidebar, Duration::ZERO, &Names);
        let night = Colours {
            scheme: Scheme::Night,
            paper: 0x0015_100E,
            ink: 0x00E6_DAC6,
            contrast: true,
        };
        let spec = sidebar_spec(&view, Side::Left, night, None, Chips::Off).expect("shown");
        assert_eq!(spec.scheme, Scheme::Night);
        assert_eq!(spec.paper, 0x0015_100E);
        assert_eq!(spec.ink, 0x00E6_DAC6);
        assert!(spec.increase_contrast);
    }

    #[test]
    fn the_current_workspace_is_bold_only_and_one_row_is_selected() {
        // Two workspaces; the second one holds the shown tab, so its space row is current and
        // its tab row is the one selected row.
        let mut sidebar = Sidebar::new();
        sidebar
            .apply(Command::AddSpace {
                cwd: None,
                tab: TabRef::new(1),
                pane: PaneRef::new(10),
            })
            .expect("first space");
        sidebar
            .apply(Command::AddSpace {
                cwd: None,
                tab: TabRef::new(2),
                pane: PaneRef::new(20),
            })
            .expect("second space");
        let view = view_of(&sidebar, Duration::ZERO, &Names);
        let spec = sidebar_spec(&view, Side::Left, colours(Scheme::Paper), None, Chips::Off)
            .expect("shown");
        let SidebarBody::Expanded { rows, .. } = &spec.body else {
            panic!("expanded");
        };
        let selected = rows.iter().filter(|r| r.active).count();
        let current: Vec<&str> = rows
            .iter()
            .filter(|r| r.current)
            .map(|r| r.label.as_str())
            .collect();
        assert_eq!(selected, 1, "exactly one selected row");
        assert_eq!(current.len(), 1, "exactly one current workspace");
        assert!(rows.iter().any(|r| r.active && r.label == "tab2"));
        assert!(!rows.iter().any(|r| r.active && r.current));
    }

    #[test]
    fn marks_convert_one_to_one() {
        assert_eq!(status_mark(Mark::Bell), StatusMark::Bell);
        assert_eq!(status_mark(Mark::Running), StatusMark::Running);
        assert_eq!(status_mark(Mark::Failed(127)), StatusMark::Failed(127));
        assert_eq!(status_mark(Mark::Ok), StatusMark::Ok);
    }

    #[test]
    fn a_hidden_view_has_no_spec() {
        let sidebar = Sidebar::new();
        let config = SidebarConfig {
            mode: Mode::Never,
            ..SidebarConfig::default()
        };
        let input = ViewInput {
            config: &config,
            window_w: 1200.0,
            content_h: 800.0,
            cell_h: 16.0,
            cell_w: 8.0,
            waiting: 0,
            title_inset: 28.0,
            pane_area_min_w: 300.0,
            narrow: Some(false),
            scroll: 0.0,
            now: Duration::ZERO,
        };
        let view = sidebar.view(&input, &Names);
        assert!(
            sidebar_spec(&view, Side::Left, colours(Scheme::Paper), None, Chips::Off).is_none()
        );
    }

    #[test]
    fn the_window_title_names_the_workspace_only_with_two_or_more() {
        assert_eq!(compose_title(1, Some("api-server".into()), "vim"), "vim");
        assert_eq!(compose_title(0, None, "vim"), "vim");
        assert_eq!(
            compose_title(2, Some("api-server".into()), "vim"),
            "api-server - vim"
        );
    }
}
