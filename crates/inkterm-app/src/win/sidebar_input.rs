//! The sidebar's pointer and wheel input in one window (FR-SB-5 handle and drag, FR-SB-8 clicks,
//! D-SB-u). The sidebar takes the pointer over its rectangle, so the pane under it never sees the
//! press, the move or the wheel. Drag and drop of rows, the context menus and the Cmd+W
//! escalation are not here (P7b-2).

use std::time::{Duration, Instant};

use inkterm_render::model::color::srgb_to_linear;
use inkterm_render::model::geometry::Rect;
use inkterm_render::window::ChromeRect;
use inkterm_workspace::config::clamp_width;
use inkterm_workspace::view::{Rect as PtRect, RowView, drag_started, row_height};
use inkterm_workspace::{Command, Hit, RowTarget, Side, SpaceId, TabRef};
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::window::CursorIcon;

use super::Win;
use super::sidebar::{DropPreview, HandlePress, RowDrag, RowPress};
use crate::layout::space::{TabNav, tab_ref};
use crate::layout::tree::PaneId;
use inkterm_core::sidebar::drop::{self as sidebar_drop, Dragged, DropTarget, Located, Site};
use inkterm_core::sidebar::rename::is_row_double;

/// A second press of the handle within this span resets the width (FR-SB-5).
const HANDLE_DOUBLE: Duration = Duration::from_millis(400);

/// A width change below this many points is no change: no override is written.
const WIDTH_EPS: f64 = 0.5;

/// The ghost line's width in device pixels.
const GHOST_PX: f32 = 2.0;

/// The width a handle press shows at pointer (`x`, `y`), or `None` while the press is still a
/// click: the drag starts after the 4 pt threshold (FR-SB-10, shared with the rows) and then
/// follows the pointer's travel, so the width does not jump (FR-SB-5). `dragging` keeps a started drag
/// going when the pointer comes back inside the threshold.
#[must_use]
pub(crate) fn drag_width(press: HandlePress, x: f64, y: f64, dragging: bool) -> Option<f64> {
    let dx = x - press.x;
    let wider = match press.side {
        Side::Left => dx,
        Side::Right => -dx,
    };
    (dragging || drag_started(dx, y - press.y)).then(|| handle_width(press.width + wider))
}

/// The dragged item a row stands for (FR-SB-10).
#[must_use]
pub(crate) fn dragged_of(row: RowTarget) -> Dragged {
    match row {
        RowTarget::Space(space) => Dragged::Space(space),
        RowTarget::Tab(tab) => Dragged::Tab(tab),
        RowTarget::Pane(pane) => Dragged::Pane(pane),
    }
}

/// Whether a press on a row has moved far enough to be a drag (4 pt, FR-SB-10).
#[must_use]
pub(crate) fn row_drag_started(press: RowPress, x: f64, y: f64) -> bool {
    drag_started(x - press.x, y - press.y)
}

/// What a drop at `site` looks like: the insertion line at `y`, or the highlight of the row it
/// lands on (FR-SB-10).
#[must_use]
pub(crate) fn preview_of(site: Site, y: f64, rows: &[RowView]) -> DropPreview {
    match site {
        Site::OnRow(target) => rows
            .iter()
            .find(|row| row.target == target)
            .map_or(DropPreview::Line(y), |row| DropPreview::Row(row.rect)),
        Site::Gap(_) => DropPreview::Line(y),
    }
}

/// The chrome rectangle of a drop preview across the sidebar `area` (FR-SB-10): a 2 pt ink
/// line, or the row's highlight at 12% ink.
#[must_use]
pub(crate) fn drop_preview_rect(
    preview: DropPreview,
    area: PtRect,
    scale: f64,
    ink: u32,
) -> ChromeRect {
    let channel = |shift: u32| srgb_to_linear(((ink >> shift) & 0xff) as f32 / 255.0);
    let colour = [channel(16), channel(8), channel(0)];
    let (y0, y1, alpha) = match preview {
        DropPreview::Line(y) => (y - 1.0, y + 1.0, 1.0),
        DropPreview::Row(row) => (row.y, row.y + row.h, 0.12),
    };
    ChromeRect {
        rect: Rect {
            x0: (area.x * scale) as f32,
            y0: (y0 * scale) as f32,
            x1: ((area.x + area.w) * scale) as f32,
            y1: (y1 * scale) as f32,
        },
        radius: 0.0,
        colour: [colour[0], colour[1], colour[2], alpha],
        lit: false,
        floor: None,
        shade: false,
    }
}

/// The row a hit is on, for the hover (FR-SB-8); `None` for the header, strip and handle.
#[must_use]
pub(crate) fn hover_of(hit: Hit) -> Option<RowTarget> {
    match hit {
        Hit::Row { target, .. } => Some(target),
        _ => None,
    }
}

/// What a context menu opens for (FR-SB-8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuFor {
    /// A workspace, tab or pane row.
    Row(RowTarget),
    /// The empty space of the sidebar.
    Empty,
}

/// What a context menu opens for at `hit`; `None` where there is no menu (header, strip, handle,
/// outside).
#[must_use]
pub(crate) fn menu_target(hit: Hit) -> Option<MenuFor> {
    match hit {
        Hit::Row { target, .. } => Some(MenuFor::Row(target)),
        Hit::Empty => Some(MenuFor::Empty),
        _ => None,
    }
}

/// The width the handle shows at pointer `x` (points), clamped to the allowed range (FR-SB-5).
#[must_use]
pub(crate) fn handle_width(x: f64) -> f64 {
    clamp_width(x)
}

/// The tab workspace `space` last showed, read without switching anything.
#[must_use]
pub(crate) fn remembered_tab(
    model: &crate::layout::model::Model,
    space: SpaceId,
) -> Option<TabRef> {
    model
        .sidebar
        .workspaces()
        .space(space)
        .and_then(|s| s.active_tab())
        .map(inkterm_workspace::Tab::id)
}

/// The width a release at `ghost` writes, or `None` when it is the current one (D-SB-u: written
/// once, at release only).
#[must_use]
pub(crate) fn ghost_release(ghost: f64, current: f64) -> Option<f64> {
    let width = clamp_width(ghost);
    ((width - current).abs() >= WIDTH_EPS).then_some(width)
}

/// Whether a handle press at `now` completes a double-click that started at `last`.
#[must_use]
pub(crate) fn is_handle_double(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|at| now.saturating_duration_since(at) <= HANDLE_DOUBLE)
}

/// The scroll offset after a wheel step of `delta_pt` (positive = the list moves down, so the
/// offset goes up), clamped to `0..=max` (FR-SB-5).
#[must_use]
pub(crate) fn scrolled(scroll: f64, delta_pt: f64, max: f64) -> f64 {
    (scroll - delta_pt).clamp(0.0, max.max(0.0))
}

/// A wheel delta in points: a line is one row (`step_pt`), a pixel delta converts at `scale`.
#[must_use]
pub(crate) fn wheel_pt(delta: MouseScrollDelta, scale: f64, step_pt: f64) -> f64 {
    match delta {
        MouseScrollDelta::LineDelta(_, y) => f64::from(y) * step_pt,
        MouseScrollDelta::PixelDelta(p) => p.y / scale,
    }
}

/// The handle's ghost line: a thin ink rule over the sidebar's height where its inner edge would
/// be at `width_pt` (D-SB-u).
#[must_use]
pub(crate) fn ghost_line(
    area: PtRect,
    side: Side,
    width_pt: f64,
    scale: f64,
    ink: u32,
) -> ChromeRect {
    let edge = match side {
        Side::Left => area.x + width_pt,
        Side::Right => area.x + area.w - width_pt,
    };
    let x = (edge * scale) as f32;
    let channel = |shift: u32| srgb_to_linear(((ink >> shift) & 0xff) as f32 / 255.0);
    ChromeRect {
        rect: Rect {
            x0: x - GHOST_PX / 2.0,
            y0: (area.y * scale) as f32,
            x1: x + GHOST_PX / 2.0,
            y1: ((area.y + area.h) * scale) as f32,
        },
        radius: 0.0,
        colour: [channel(16), channel(8), channel(0), 1.0],
        lit: false,
        floor: None,
        shade: false,
    }
}

impl Win {
    /// The pointer in points, the sidebar's coordinate space.
    pub(super) fn sidebar_point(&self, pos: PhysicalPosition<f64>) -> (f64, f64) {
        let s = f64::from(self.panes.active().geo.scale.max(0.5));
        (pos.x / s, pos.y / s)
    }

    /// The height of one row in points, for a wheel line.
    fn sidebar_row_step(&self) -> f64 {
        let scale = f64::from(self.panes.active().geo.scale.max(0.5));
        row_height(f64::from(self.panes.active().geo.cell_h) / scale)
    }

    /// Runs `f` on the sidebar's view as it is now; `None` while the sidebar is hidden.
    pub(super) fn sidebar_with_view<R>(
        &self,
        pn: PaneId,
        f: impl FnOnce(&inkterm_workspace::SidebarView) -> R,
    ) -> Option<R> {
        let presentation = self.model.sidebar_presentation();
        let narrow = self.model.sidebar_narrow();
        let now = Instant::now();
        self.sidebar_paint
            .with_view(presentation, narrow, || self.build_sidebar_view(pn, now), f)
    }

    /// What the sidebar hits at `pos`; `Hit::Outside` when the pointer is not over it.
    pub(super) fn sidebar_hit(&self, pos: PhysicalPosition<f64>) -> Hit {
        let (x, y) = self.sidebar_point(pos);
        self.sidebar_with_view(self.panes.active_id(), |view| view.hit_test(x, y))
            .unwrap_or(Hit::Outside)
    }

    /// Sets the row under the pointer; a change asks for a frame (FR-SB-8 hover).
    pub(super) fn set_sidebar_hover(&mut self, row: Option<RowTarget>) {
        if self.sidebar_paint.hover() != row {
            self.sidebar_paint.set_hover(row);
            self.window.request_redraw();
        }
    }

    /// Settles the narrow state and relayouts the panes when the sidebar's pixel width changed.
    pub(super) fn sidebar_relayout(&mut self) {
        if self.model.sync_sidebar() {
            self.relayout_panes();
        }
        self.validate_sidebar_rename(self.panes.active_id());
        self.sidebar_focus_validate(self.panes.active_id());
    }

    /// The handle released at `ghost` points: the width is written once and the panes relayout
    /// once (D-SB-u). Nothing is written when the width is the same.
    fn sidebar_apply_width(&mut self, ghost: f64) {
        let current = self.model.sidebar_width_pt();
        if let Some(width) = ghost_release(ghost, current) {
            self.sidebar_set_width(Some(width));
            self.sidebar_relayout();
        }
        self.window.request_redraw();
    }

    /// Pointer movement (FR-SB-5, FR-SB-8). A handle drag moves its ghost line and nothing else.
    /// Returns `None` when the pane under the pointer takes the move; otherwise the cursor the
    /// sidebar shows.
    pub(crate) fn sidebar_pointer_moved(
        &mut self,
        pos: PhysicalPosition<f64>,
    ) -> Option<CursorIcon> {
        if let Some(press) = self.sidebar_paint.handle_press() {
            let (x, y) = self.sidebar_point(pos);
            let dragging = self.sidebar_paint.ghost().is_some();
            if let Some(width) = drag_width(press, x, y, dragging) {
                if self.sidebar_paint.ghost() != Some(width) {
                    self.sidebar_paint.set_ghost(Some(width));
                    self.window.request_redraw();
                }
                return Some(CursorIcon::ColResize);
            }
        }
        if self.sidebar_row_drag_stale() {
            self.sidebar_cancel_drags();
        }
        if let Some(press) = self.sidebar_paint.row_press() {
            let (x, y) = self.sidebar_point(pos);
            if self.sidebar_paint.row_drag().is_some() || row_drag_started(press, x, y) {
                // A press that became a drag is no click: it never counts for a double-click.
                self.sidebar_paint.set_last_row_click(None);
                self.sidebar_row_drag_moved(press, pos);
                return Some(CursorIcon::Default);
            }
        }
        let hit = self.sidebar_hit(pos);
        if hit == Hit::Empty
            && let Some(host) = self.host_hit(pos)
        {
            self.set_sidebar_hover(None);
            self.set_host_hover(Some(host));
            return Some(CursorIcon::Default);
        }
        self.set_host_hover(None);
        self.set_sidebar_hover(hover_of(hit));
        match hit {
            Hit::Outside => None,
            Hit::Handle => Some(CursorIcon::ColResize),
            _ => Some(CursorIcon::Default),
        }
    }

    /// Whether a press on the label of row `target` at `now` completes a double-click: the same
    /// row within the system's double-click time (bugfix-1 D-BF1-44).
    fn row_double(&self, target: RowTarget, now: Instant) -> bool {
        is_row_double(
            self.sidebar_paint.last_row_click(),
            target,
            now,
            inkterm_macos::titlebar::double_click_interval(),
        )
    }

    /// A button press or release (FR-SB-5, FR-SB-8). Returns `true` when the sidebar takes it:
    /// the pane under the pointer then sees neither the press nor its release.
    #[allow(clippy::too_many_lines, reason = "one arm per part of the sidebar")]
    pub(crate) fn sidebar_pointer_button(
        &mut self,
        state: ElementState,
        button: MouseButton,
        pos: PhysicalPosition<f64>,
    ) -> bool {
        if state == ElementState::Released {
            let pressed = self.sidebar_paint.take_pressed();
            if let Some(ghost) = self.sidebar_paint.ghost() {
                self.sidebar_paint.set_ghost(None);
                self.sidebar_paint.set_handle_press(None);
                self.sidebar_apply_width(ghost);
                return true;
            }
            if self.sidebar_paint.handle_press().is_some() {
                // A click on the handle without a drag writes no width; it counts for a double
                // click (FR-SB-5).
                self.sidebar_paint.set_handle_press(None);
                self.sidebar_paint
                    .set_last_handle_click(Some(Instant::now()));
                self.window.request_redraw();
                return true;
            }
            if let Some(drag) = self.sidebar_paint.row_drag() {
                // The site is resolved again against the model and the pointer as they are
                // now; a drag whose rows changed meanwhile (a shell exited) drops nothing.
                let stale = self.sidebar_row_drag_stale();
                self.sidebar_paint.set_row_drag(None);
                self.sidebar_paint.set_row_press(None);
                self.sidebar_paint.set_last_row_click(None);
                self.window.request_redraw();
                if !stale && let Some((target, _)) = self.sidebar_drop_at(drag.dragged, pos) {
                    self.apply_drop(drag.dragged, target);
                }
                return true;
            }
            self.sidebar_paint.set_row_press(None);
            return pressed;
        }
        // A pane drag in progress keeps its pointer.
        if self.capture.is_some() {
            return false;
        }
        let hit = self.sidebar_hit(pos);
        if hit == Hit::Outside {
            return false;
        }
        // A press elsewhere in the sidebar ends an open rename (focus loss cancels, FR-SB-9).
        self.cancel_sidebar_rename();
        if hit == Hit::Empty
            && let Some(host) = self.host_hit(pos)
        {
            self.sidebar_paint.set_pressed(true);
            self.host_press(host, button, pos);
            return true;
        }
        // Right-click or Ctrl-click on a row or on the empty space opens its context menu
        // (FR-SB-8, FR-MENU-3); the press never reaches a pane or the PTY's mouse reporting.
        let mods = crate::keys::modifiers(self.modifiers);
        if crate::menu_glue::context_click(
            button == MouseButton::Right,
            mods.ctrl(),
            mods.super_key(),
        ) && let Some(menu) = menu_target(hit)
        {
            let target = match menu {
                MenuFor::Row(row) => Some(row),
                MenuFor::Empty => None,
            };
            // The release after the menu is the sidebar's too: it never reaches a pane or the
            // PTY's mouse reporting.
            self.sidebar_paint.set_pressed(true);
            self.show_sidebar_menu(target, pos);
            return true;
        }
        self.sidebar_paint.set_pressed(true);
        // Other buttons do nothing here.
        if button != MouseButton::Left && button != MouseButton::Middle {
            return true;
        }
        match hit {
            Hit::Handle if button == MouseButton::Left => self.sidebar_handle_press(pos),
            Hit::NewSpace if button == MouseButton::Left => self.new_workspace(),
            Hit::Waiting if button == MouseButton::Left => self.go_to_waiting(),
            Hit::Strip(space) if button == MouseButton::Left => self.show_sidebar_space(space),
            Hit::Row { target, part } => {
                if button == MouseButton::Middle {
                    self.close_sidebar_row(target);
                } else {
                    match part {
                        inkterm_workspace::RowPart::Close => self.close_sidebar_row(target),
                        inkterm_workspace::RowPart::Disclosure => self.toggle_sidebar_row(target),
                        inkterm_workspace::RowPart::Plus => {
                            // The row `+` adds a tab to its workspace, which is shown first.
                            if let RowTarget::Space(space) = target {
                                self.show_sidebar_space(space);
                                self.new_tab();
                            }
                        }
                        inkterm_workspace::RowPart::Label => {
                            let (x, y) = self.sidebar_point(pos);
                            let now = Instant::now();
                            let double = self.row_double(target, now);
                            self.sidebar_paint
                                .set_last_row_click((!double).then_some((target, now)));
                            // Selecting may switch the space (which ends drags): the press
                            // is recorded against the structure it leaves behind.
                            self.select_sidebar_row(target);
                            self.sidebar_focus_follow(target);
                            self.sidebar_paint.set_row_press(Some(RowPress {
                                x,
                                y,
                                row: target,
                                structure: self.model.sidebar_structure(),
                            }));
                            // A double-click on a label renames the row (FR-SB-9).
                            if double {
                                // The press is spent: no drag starts under the open editor.
                                self.sidebar_paint.set_row_press(None);
                                self.sidebar_begin_rename(target);
                            }
                        }
                    }
                }
            }
            Hit::NewSpace
            | Hit::Waiting
            | Hit::Strip(_)
            | Hit::Empty
            | Hit::Handle
            | Hit::Outside => {}
        }
        true
    }

    /// The drop the pointer at `pos` means for `dragged` in the model as it is now, with its
    /// preview (FR-SB-10). `None` outside the sidebar (no tear-off), over the fixed header
    /// (a scrolled row drawn under it is not the target), or at a refused site.
    fn sidebar_drop_at(
        &self,
        dragged: Dragged,
        pos: PhysicalPosition<f64>,
    ) -> Option<(DropTarget, DropPreview)> {
        if self.sidebar_hit(pos) == Hit::Outside {
            return None;
        }
        let (x, y) = self.sidebar_point(pos);
        let (rows, header) = self.sidebar_with_view(self.panes.active_id(), |view| {
            (
                view.rows.clone(),
                view.header.as_ref().map(|header| header.rect),
            )
        })?;
        if header.is_some_and(|rect| rect.contains(x, y)) {
            return None;
        }
        let Located { site, y } = sidebar_drop::locate(&rows, y)?;
        let target = sidebar_drop::resolve(self.model.sidebar.workspaces(), dragged, site).ok()?;
        Some((target, preview_of(site, y, &rows)))
    }

    /// Ends every drag state of the sidebar: the row press and drag, the handle press and its
    /// ghost. Called when the window loses focus or is occluded, and when the model changes
    /// under a drag.
    pub(crate) fn sidebar_cancel_drags(&mut self) {
        let active = self.sidebar_paint.ghost().is_some()
            || self.sidebar_paint.handle_press().is_some()
            || self.sidebar_paint.row_drag().is_some()
            || self.sidebar_paint.row_press().is_some();
        if !active {
            return;
        }
        self.sidebar_paint.set_ghost(None);
        self.sidebar_paint.set_handle_press(None);
        self.sidebar_paint.set_row_drag(None);
        self.sidebar_paint.set_row_press(None);
        self.window.request_redraw();
    }

    /// Whether the rows a row press or drag was made against no longer exist as they were.
    fn sidebar_row_drag_stale(&self) -> bool {
        let seen = self
            .sidebar_paint
            .row_drag()
            .map(|drag| drag.structure)
            .or_else(|| self.sidebar_paint.row_press().map(|press| press.structure));
        seen.is_some_and(|seen| seen != self.model.sidebar_structure())
    }

    /// Moves a row drag: resolves the site under the pointer and keeps its preview (FR-SB-10).
    /// Outside the sidebar nothing is valid, so a release there cancels (no tear-off).
    fn sidebar_row_drag_moved(&mut self, press: RowPress, pos: PhysicalPosition<f64>) {
        let dragged = dragged_of(press.row);
        let drop = self.sidebar_drop_at(dragged, pos);
        let next = Some(RowDrag {
            dragged,
            drop,
            structure: press.structure,
        });
        if self.sidebar_paint.row_drag() != next {
            self.sidebar_paint.set_row_drag(next);
            self.window.request_redraw();
        }
    }

    /// A press on the handle may start a drag (the ghost line appears past the threshold). A
    /// second click soon after a click without a drag resets the width to `sidebar.width`
    /// (FR-SB-5).
    fn sidebar_handle_press(&mut self, pos: PhysicalPosition<f64>) {
        if is_handle_double(self.sidebar_paint.last_handle_click(), Instant::now()) {
            self.sidebar_paint.set_last_handle_click(None);
            self.sidebar_set_width(None);
            self.sidebar_relayout();
            self.window.request_redraw();
            return;
        }
        let (x, y) = self.sidebar_point(pos);
        self.sidebar_paint.set_handle_press(Some(HandlePress {
            x,
            y,
            width: self.model.sidebar_width_pt(),
            side: self.model.sidebar_side(),
        }));
    }

    /// Wheel over the sidebar scrolls its rows, clamped (FR-SB-5). Returns `true` when the
    /// pointer is over the sidebar, so the pane under it does not scroll.
    pub(crate) fn sidebar_wheel(&mut self, delta: MouseScrollDelta) -> bool {
        let pos = self.ptr;
        if self.sidebar_hit(pos) == Hit::Outside {
            return false;
        }
        if self.host_hit(pos).is_some() {
            self.host_wheel(delta);
            return true;
        }
        let scale = f64::from(self.panes.active().geo.scale.max(0.5));
        let delta_pt = wheel_pt(delta, scale, self.sidebar_row_step());
        let max = self
            .sidebar_with_view(self.panes.active_id(), |view| view.max_scroll)
            .unwrap_or(0.0);
        let current = self.sidebar_paint.scroll();
        let next = scrolled(current, delta_pt, max);
        if (next - current).abs() > f64::EPSILON {
            self.sidebar_paint.set_scroll(next);
            // A row scrolled out of view ends its rename (FR-SB-9).
            self.validate_sidebar_rename(self.panes.active_id());
            // The rows moved under a still pointer: the preview follows them.
            if let Some(drag) = self.sidebar_paint.row_drag() {
                if self.sidebar_row_drag_stale() {
                    self.sidebar_cancel_drags();
                } else {
                    let refreshed = RowDrag {
                        drop: self.sidebar_drop_at(drag.dragged, pos),
                        ..drag
                    };
                    self.sidebar_paint.set_row_drag(Some(refreshed));
                }
            }
            self.window.request_redraw();
        }
        true
    }

    /// Esc during a handle press or drag ends it with the width unchanged (D-SB-u). Returns
    /// `true` when it was consumed.
    pub(crate) fn sidebar_escape(&mut self) -> bool {
        let dragging =
            self.sidebar_paint.row_drag().is_some() || self.sidebar_paint.row_press().is_some();
        if self.sidebar_paint.ghost().is_none()
            && self.sidebar_paint.handle_press().is_none()
            && !dragging
        {
            return false;
        }
        self.sidebar_paint.set_ghost(None);
        self.sidebar_paint.set_handle_press(None);
        self.sidebar_paint.set_row_drag(None);
        self.sidebar_paint.set_row_press(None);
        self.window.request_redraw();
        true
    }

    /// The pointer left the window: the row under it is no longer hovered, so its close button
    /// does not stay drawn (FR-SB-8).
    pub(crate) fn sidebar_pointer_left(&mut self) {
        self.set_host_hover(None);
        self.set_sidebar_hover(None);
    }

    /// Shows tab `tab` of the window (FR-SB-8: a tab row click).
    pub(super) fn show_sidebar_tab(&mut self, tab: TabRef) {
        if let Some(index) = self.model.tabs().iter().position(|t| tab_ref(t.id) == tab) {
            self.select_tab(TabNav::Index(index));
        }
    }

    /// Shows workspace `space` with its remembered tab (FR-SB-1, FR-SB-8). The switch is the
    /// normal tab switch to that tab, which shows its space: the focus, the title and the
    /// tab-bar state settle against the space and pane shown BEFORE the switch.
    pub(super) fn show_sidebar_space(&mut self, space: SpaceId) {
        if let Some(tab) = remembered_tab(&self.model, space) {
            self.show_sidebar_tab(tab);
        }
    }

    /// A click on a row's label: show the workspace, tab or pane and focus it (FR-SB-8).
    pub(crate) fn select_sidebar_row(&mut self, target: RowTarget) {
        match target {
            RowTarget::Space(space) => self.show_sidebar_space(space),
            RowTarget::Tab(tab) => self.show_sidebar_tab(tab),
            RowTarget::Pane(pane) => {
                let id = PaneId(pane.get());
                if let Some(tab) = self.model.tab_of(id).map(|t| tab_ref(t.id)) {
                    self.show_sidebar_tab(tab);
                    self.focus_pane(id);
                }
            }
        }
    }

    /// The row's close button or a middle click: closes the workspace, tab or pane with its
    /// confirmation (FR-SB-8, FR-SB-2).
    pub(super) fn close_sidebar_row(&mut self, target: RowTarget) {
        match target {
            RowTarget::Space(space) => self.close_workspace(space),
            RowTarget::Tab(tab) => {
                if let Some(index) = self.model.tabs().iter().position(|t| tab_ref(t.id) == tab) {
                    self.close_tab_at(index);
                }
            }
            RowTarget::Pane(pane) => {
                let id = PaneId(pane.get());
                if self.confirm_close_pane(id) {
                    self.close_pane_id(id);
                }
            }
        }
    }

    /// The disclosure triangle: expands or collapses the row without switching (FR-SB-8).
    fn toggle_sidebar_row(&mut self, target: RowTarget) {
        let expanded = self
            .sidebar_with_view(self.panes.active_id(), |view| {
                view.rows
                    .iter()
                    .find(|row| row.target == target)
                    .and_then(|row| row.disclosure.map(|d| d.expanded))
            })
            .flatten();
        if let Some(expanded) = expanded
            && self.sidebar_send(Command::SetExpanded {
                target,
                expanded: !expanded,
            })
        {
            self.sidebar_changed(self.panes.active_id());
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::float_cmp,
    reason = "the inputs are exact binary fractions, so the results compare exactly"
)]
mod tests {
    use super::*;
    use inkterm_workspace::SpaceId;

    fn at(ms: u64) -> Instant {
        Instant::now() + Duration::from_millis(ms)
    }

    #[test]
    fn showing_a_workspace_reads_its_tab_without_switching_the_model() {
        use crate::layout::model::{Metrics, Model};
        use crate::layout::tab::Tab;
        use crate::layout::window::TabBarMode;
        let metrics = Metrics {
            scale: 2.0,
            width_px: 4000,
            height_px: 4000,
            cell_w: 4,
            cell_h: 4,
            desk_margin_pt: 0.0,
            title_inset_pt: 28.0,
            padding_pt: 14.0,
        };
        let (mut m, _) = Model::new(metrics, TabBarMode::Auto);
        let first = m.space_id().unwrap();
        let tab = Tab::new(
            crate::layout::tab::TabId(crate::layout::model::alloc_id()),
            PaneId(crate::layout::model::alloc_id()),
        );
        m.attach_space(tab, None).unwrap();
        let shown = m.active_tab().unwrap().id;
        // The second workspace is shown; the first one's remembered tab is its own. Reading it
        // leaves the shown space and tab alone, so the switch that follows still sees them as
        // the previous ones (the focus change is then noticed).
        let before = (m.space_id(), m.active_index());
        let tab = remembered_tab(&m, first).expect("a remembered tab");
        assert_eq!(tab_ref(m.tabs()[0].id), tab);
        assert_eq!((m.space_id(), m.active_index()), before);
        assert_eq!(m.active_tab().unwrap().id, shown);
        assert!(m.navigate(TabNav::Index(0)));
        assert_eq!(m.space_id(), Some(first));
    }

    #[test]
    fn a_row_maps_to_the_same_kind_of_dragged_item() {
        let space = SpaceId::new(1);
        let tab = TabRef::new(2);
        let pane = inkterm_workspace::PaneRef::new(3);
        assert_eq!(dragged_of(RowTarget::Space(space)), Dragged::Space(space));
        assert_eq!(dragged_of(RowTarget::Tab(tab)), Dragged::Tab(tab));
        assert_eq!(dragged_of(RowTarget::Pane(pane)), Dragged::Pane(pane));
    }

    #[test]
    fn a_row_drag_starts_past_four_points_only() {
        let press = RowPress {
            x: 50.0,
            y: 50.0,
            row: RowTarget::Space(SpaceId::new(1)),
            structure: 0,
        };
        assert!(!row_drag_started(press, 53.0, 52.0));
        assert!(row_drag_started(press, 54.0, 50.0));
        assert!(row_drag_started(press, 50.0, 60.0));
    }

    #[test]
    fn a_gap_shows_the_line_at_its_y_and_an_unknown_row_falls_back_to_the_line() {
        let gap = preview_of(Site::Gap(None), 120.0, &[]);
        assert_eq!(gap, DropPreview::Line(120.0));
        // A row that is not in the view has no highlight to draw: the line stays.
        let on_row = preview_of(Site::OnRow(RowTarget::Space(SpaceId::new(9))), 40.0, &[]);
        assert_eq!(on_row, DropPreview::Line(40.0));
    }

    #[test]
    fn the_insertion_line_is_two_points_across_the_sidebar() {
        let area = PtRect::new(0.0, 0.0, 220.0, 500.0);
        let line = drop_preview_rect(DropPreview::Line(100.0), area, 2.0, 0x00ff_ffff);
        assert_eq!(line.rect.y0, 198.0);
        assert_eq!(line.rect.y1, 202.0);
        assert_eq!(line.rect.x1, 440.0);
        assert_eq!(line.colour[3], 1.0);
    }

    #[test]
    fn only_a_row_hit_sets_a_row_hover() {
        let row = RowTarget::Space(SpaceId::new(1));
        assert_eq!(
            hover_of(Hit::Row {
                target: row,
                part: inkterm_workspace::RowPart::Label,
            }),
            Some(row)
        );
        assert_eq!(hover_of(Hit::Handle), None);
        assert_eq!(hover_of(Hit::Empty), None);
        assert_eq!(hover_of(Hit::Outside), None);
        assert_eq!(hover_of(Hit::NewSpace), None);
    }

    #[test]
    fn a_context_menu_opens_on_rows_and_empty_space_only() {
        let row = RowTarget::Tab(TabRef::new(2));
        for part in [
            inkterm_workspace::RowPart::Label,
            inkterm_workspace::RowPart::Close,
            inkterm_workspace::RowPart::Plus,
            inkterm_workspace::RowPart::Disclosure,
        ] {
            assert_eq!(
                menu_target(Hit::Row { target: row, part }),
                Some(MenuFor::Row(row))
            );
        }
        assert_eq!(menu_target(Hit::Empty), Some(MenuFor::Empty));
        assert_eq!(menu_target(Hit::Handle), None);
        assert_eq!(menu_target(Hit::NewSpace), None);
        assert_eq!(menu_target(Hit::Strip(SpaceId::new(1))), None);
        assert_eq!(menu_target(Hit::Outside), None);
    }

    #[test]
    fn the_handle_width_is_clamped_to_the_allowed_range() {
        assert_eq!(handle_width(10.0), clamp_width(10.0));
        assert_eq!(handle_width(10_000.0), clamp_width(10_000.0));
        assert!(handle_width(10.0) >= 160.0);
        assert!(handle_width(10_000.0) <= 400.0);
    }

    #[test]
    fn a_release_writes_only_a_changed_width_once() {
        // The same width (within half a point) writes nothing.
        assert_eq!(ghost_release(220.2, 220.0), None);
        // A changed width is written clamped; the ghost itself is never written earlier.
        assert_eq!(ghost_release(250.0, 220.0), Some(250.0));
        assert_eq!(ghost_release(900.0, 220.0), Some(400.0));
        assert_eq!(ghost_release(5.0, 220.0), Some(160.0));
    }

    #[test]
    fn a_handle_click_under_four_points_is_not_a_drag() {
        let press = HandlePress {
            x: 220.0,
            y: 100.0,
            width: 220.0,
            side: Side::Left,
        };
        assert_eq!(drag_width(press, 222.0, 101.0, false), None);
        assert_eq!(drag_width(press, 230.0, 100.0, false), Some(230.0));
    }

    #[test]
    fn a_started_drag_keeps_the_grab_offset_and_the_clamp() {
        // Grabbed 2 pt right of the edge (width 220 at x 218): no jump at the drag's start.
        let press = HandlePress {
            x: 218.0,
            y: 0.0,
            width: 220.0,
            side: Side::Left,
        };
        assert_eq!(drag_width(press, 218.0, 0.0, true), Some(220.0));
        assert_eq!(drag_width(press, 300.0, 0.0, true), Some(302.0));
        assert_eq!(drag_width(press, 900.0, 0.0, true), Some(400.0));
    }

    /// D461: at the right side the sidebar gets wider when the pointer goes left.
    #[test]
    fn a_drag_at_the_right_side_grows_to_the_left() {
        let press = HandlePress {
            x: 980.0,
            y: 0.0,
            width: 220.0,
            side: Side::Right,
        };
        assert_eq!(drag_width(press, 978.0, 0.0, false), None);
        assert_eq!(drag_width(press, 900.0, 0.0, false), Some(300.0));
        assert_eq!(drag_width(press, 1000.0, 0.0, true), Some(200.0));
        assert_eq!(drag_width(press, 0.0, 0.0, true), Some(400.0));
        let area = PtRect::new(980.0, 0.0, 220.0, 500.0);
        let line = ghost_line(area, Side::Right, 300.0, 2.0, 0);
        assert_eq!(line.rect.x0, 1800.0 - GHOST_PX / 2.0);
    }

    #[test]
    fn a_second_handle_press_soon_after_is_a_double_click() {
        let first = at(0);
        assert!(!is_handle_double(None, first));
        assert!(is_handle_double(Some(first), at(100)));
        assert!(!is_handle_double(Some(first), at(900)));
    }

    #[test]
    fn scrolling_is_clamped_at_both_ends() {
        assert_eq!(scrolled(0.0, 30.0, 100.0), 0.0); // up past the top stays at 0
        assert_eq!(scrolled(90.0, -30.0, 100.0), 100.0); // down past the end stops at max
        assert_eq!(scrolled(40.0, 10.0, 100.0), 30.0);
        assert_eq!(scrolled(10.0, 5.0, -3.0), 0.0); // no rows: nothing to scroll
    }

    #[test]
    fn a_wheel_line_is_one_row_and_a_pixel_delta_converts_at_scale() {
        assert_eq!(
            wheel_pt(MouseScrollDelta::LineDelta(0.0, 2.0), 2.0, 20.0),
            40.0
        );
        assert_eq!(
            wheel_pt(
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 60.0)),
                2.0,
                20.0
            ),
            30.0
        );
    }

    #[test]
    fn the_ghost_line_follows_the_width_over_the_sidebar_height() {
        let area = PtRect::new(0.0, 0.0, 220.0, 500.0);
        let line = ghost_line(area, Side::Left, 250.0, 2.0, 0x00ff_ffff);
        assert_eq!(line.rect.x0, 500.0 - GHOST_PX / 2.0);
        assert_eq!(line.rect.x1, 500.0 + GHOST_PX / 2.0);
        assert_eq!(line.rect.y0, 0.0);
        assert_eq!(line.rect.y1, 1000.0);
        assert_eq!(line.colour[3], 1.0);
        assert!(!line.lit);
    }
}
