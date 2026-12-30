//! HOSTS, GATEWAYS and LOGINS in the sidebar of one window (FR-HOST-1): the panel under the workspace
//! rows, its pointer, wheel and keys, the search and the context menus. Where the rows are is
//! decided in `inkterm_core::hosts::panel`; what a click does goes to the application as a
//! [`HostEvent`].

use std::cell::{Cell, RefCell};
use std::time::Instant;

use inkterm_config::hosts::Method;
use inkterm_core::hosts::connect::login_item;
use inkterm_core::hosts::list::{self, Row};
use inkterm_core::hosts::panel::{self, Hit, Panel, Target};
use inkterm_render::chrome::{HostsBody, HostsMark, HostsRow, HostsSpec};
use inkterm_workspace::view::{Rect as PtRect, row_height};
use inkterm_workspace::{Presentation, RowTarget};
use winit::dpi::PhysicalPosition;
use winit::event::{MouseButton, MouseScrollDelta};
use winit::keyboard::{Key as WKey, NamedKey as WNamed};

use super::Win;
use super::sidebar::rect;
use super::sidebar_input::{scrolled, wheel_pt};
use crate::hosts::HostEvent;
use crate::menu::HostCommand;
use crate::menu_glue::{self, ContextData};

/// Longest search text.
const QUERY_MAX: usize = 200;

/// The panel's state in one window.
#[derive(Debug, Default)]
pub(crate) struct HostsUi {
    /// The panel as laid out with the sidebar's view; `None` without hosts and gateways.
    panel: RefCell<Option<Panel>>,
    /// The height the panel takes from the workspace rows, in points.
    reserve: Cell<f64>,
    scroll: f64,
    hover: Option<Hit>,
    query: String,
    /// The selected row while the panel has the keys. The sidebar's own focus mode is on then.
    focus: Option<Target>,
}

impl HostsUi {
    /// The height the workspace rows do not have, in points.
    pub(super) fn reserve(&self) -> f64 {
        self.reserve.get()
    }

    /// Whether the panel has the keys.
    pub(crate) fn has_keys(&self) -> bool {
        self.focus.is_some()
    }

    /// The keys go elsewhere.
    pub(super) fn drop_keys(&mut self) {
        self.focus = None;
    }
}

/// `query` with `text` typed behind it: one line, no control characters, not longer than
/// [`QUERY_MAX`].
fn typed(query: &str, text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    query
        .chars()
        .chain(line.chars().filter(|c| !c.is_control()))
        .take(QUERY_MAX)
        .collect()
}

/// The menu item that ends a hold (FR-HOST-8).
const TRY_AGAIN: &str = "Try the Saved Password Again";

impl Win {
    /// The rows of the panel now; none while the sidebar is not expanded.
    fn host_rows(&self) -> Vec<Row> {
        if self.is_hotkey() || self.model.sidebar_presentation() != Presentation::Expanded {
            return Vec::new();
        }
        list::rows(&self.hosts.list(), &self.hosts_ui.query)
    }

    fn host_row_h(&self) -> f64 {
        let geo = &self.panes.active().geo;
        row_height(f64::from(geo.cell_h) / f64::from(geo.scale.max(0.5)))
    }

    /// Lays the panel out for the sidebar at `side` (its x and width) whose rows start at `top` and
    /// need `spaces`, in a window of height `full`. Returns where the workspace rows end.
    pub(super) fn place_hosts(&self, side: (f64, f64), top: f64, full: f64, spaces: f64) -> f64 {
        let rows = self.host_rows();
        let ui = &self.hosts_ui;
        if rows.is_empty() {
            ui.reserve.set(0.0);
            *ui.panel.borrow_mut() = None;
            return full;
        }
        let row_h = self.host_row_h();
        let room = (full - top).max(0.0);
        let h = panel::share(room, spaces, panel::extent(&rows, row_h));
        let y = (top + spaces).min(full - h).max(top);
        ui.reserve.set(full - y);
        let area = PtRect::new(side.0, y, side.1, full - y);
        *ui.panel.borrow_mut() = Some(panel::place(&rows, area, row_h, ui.scroll));
        y
    }

    /// Whether the panel is there at all.
    pub(super) fn has_host_rows(&self) -> bool {
        !self.host_rows().is_empty()
    }

    /// What the renderer draws of the panel.
    pub(super) fn hosts_spec(&self) -> Option<HostsSpec> {
        let panel = self.hosts_ui.panel.borrow();
        let panel = panel.as_ref()?;
        let list = self.hosts.list();
        let rows = panel.rows.iter().map(|p| {
            let body = match &p.row {
                Row::HostsTitle => HostsBody::Title("HOSTS"),
                Row::GatewaysTitle => HostsBody::Title("GATEWAYS"),
                Row::Search => HostsBody::Search {
                    text: self.hosts_ui.query.clone(),
                    active: self.hosts_ui.focus == Some(Target::Search),
                },
                Row::Group(g) => HostsBody::Group(g.clone()),
                Row::NoMatch => HostsBody::Note("No match"),
                Row::Host(i) => {
                    let h = list.hosts.get(*i)?;
                    HostsBody::Item {
                        label: h.name.clone(),
                        chip: list::chip(&list, h),
                        mark: if self.hosts.is_open(&h.id) {
                            HostsMark::Open
                        } else {
                            HostsMark::Idle
                        },
                    }
                }
                Row::Gateway(i) => {
                    let g = list.gateways.get(*i)?;
                    HostsBody::Item {
                        label: g.name.clone(),
                        chip: g.word(),
                        mark: HostsMark::Gateway,
                    }
                }
                Row::LoginsTitle => HostsBody::Title("LOGINS"),
                Row::Login(i) => {
                    let l = list.logins.get(*i)?;
                    HostsBody::Item {
                        label: l.name(),
                        chip: if l.method == Method::Key { "key" } else { "" },
                        mark: if self.host_held(&l.id) {
                            HostsMark::Held
                        } else {
                            HostsMark::Login
                        },
                    }
                }
            };
            let hover = p.target().is_some_and(
                |t| matches!(self.hosts_ui.hover, Some(Hit::On(h) | Hit::Edit(h)) if h == t),
            );
            Some(HostsRow {
                rect: rect(p.rect),
                body,
                button: p.button.map(rect),
                hover,
            })
        });
        Some(HostsSpec {
            rect: rect(panel.area),
            rows: rows.collect::<Option<Vec<_>>>()?,
        })
    }

    /// The selected row's rectangle, for the focus ring.
    pub(super) fn host_focus_rect(&self) -> Option<PtRect> {
        let focus = self.hosts_ui.focus?;
        let panel = self.hosts_ui.panel.borrow();
        let p = panel.as_ref()?;
        let row = p.rows.iter().find(|r| r.target() == Some(focus))?;
        let (y0, y1) = (
            row.rect.y.max(p.area.y),
            (row.rect.y + row.rect.h).min(p.area.y + p.area.h),
        );
        // A title: its line only, not the rule and the room above it.
        let y0 = row.button.map_or(y0, |b| y0.max(b.y - 1.0));
        Some(PtRect::new(row.rect.x, y0, row.rect.w, (y1 - y0).max(0.0)))
    }

    /// What the panel has at `pos`; `None` outside it.
    pub(super) fn host_hit(&self, pos: PhysicalPosition<f64>) -> Option<Hit> {
        let (x, y) = self.sidebar_point(pos);
        // The view lays the panel out.
        self.sidebar_with_view(self.panes.active_id(), |_| ())?;
        let panel = self.hosts_ui.panel.borrow();
        Some(panel.as_ref()?.hit(x, y)).filter(|h| *h != Hit::Outside)
    }

    /// The panel changed: it is laid out and drawn again.
    fn hosts_redraw(&mut self) {
        self.sidebar_paint.mark_dirty();
        self.force_frame = true;
        self.window.request_redraw();
    }

    pub(super) fn set_host_hover(&mut self, hover: Option<Hit>) {
        if self.hosts_ui.hover != hover {
            self.hosts_ui.hover = hover;
            self.hosts_redraw();
        }
    }

    /// A press in the panel. Every press there is the sidebar's.
    pub(super) fn host_press(&mut self, hit: Hit, button: MouseButton, pos: PhysicalPosition<f64>) {
        let mods = crate::keys::modifiers(self.modifiers);
        if menu_glue::context_click(button == MouseButton::Right, mods.ctrl(), mods.super_key()) {
            self.show_host_menu(hit, pos);
            return;
        }
        if button != MouseButton::Left {
            return;
        }
        match hit {
            Hit::On(Target::Search) => self.focus_hosts(Target::Search),
            Hit::On(t) => self.host_activate(t, mods.super_key()),
            Hit::Edit(t) => self.host_edit(t),
            Hit::Empty | Hit::Outside => {}
        }
    }

    /// Runs the row `t` as a click does.
    fn host_activate(&mut self, t: Target, another: bool) {
        let event = match t {
            Target::Host(i) => self
                .hosts
                .list()
                .hosts
                .get(i)
                .map(|h| h.id.clone())
                .map(|id| HostEvent::Connect { id, another }),
            Target::NewHost => Some(HostEvent::EditHost(None)),
            Target::NewGateway => Some(HostEvent::EditGateway(None)),
            Target::NewLogin => Some(HostEvent::EditLogin(None)),
            Target::Gateway(_) | Target::Login(_) => {
                self.host_edit(t);
                None
            }
            Target::Search => None,
        };
        if let Some(event) = event {
            self.host_event(event);
        }
    }

    fn host_edit(&self, t: Target) {
        let list = self.hosts.list();
        let event = match t {
            Target::Host(i) => list
                .hosts
                .get(i)
                .map(|h| HostEvent::EditHost(Some(h.id.clone()))),
            Target::Gateway(i) => list
                .gateways
                .get(i)
                .map(|g| HostEvent::EditGateway(Some(g.id.clone()))),
            Target::Login(i) => list
                .logins
                .get(i)
                .map(|l| HostEvent::EditLogin(Some(l.id.clone()))),
            _ => None,
        };
        if let Some(event) = event {
            self.host_event(event);
        }
    }

    fn show_host_menu(&mut self, hit: Hit, pos: PhysicalPosition<f64>) {
        let mut items = match hit {
            Hit::On(t) | Hit::Edit(t) => self.host_menu(t),
            _ => Vec::new(),
        };
        if !items.is_empty() {
            items.push(None);
        }
        items.push(Some((HostCommand::NewHost, "New Host...", true)));
        items.push(Some((HostCommand::NewGateway, "New Gateway...", true)));
        items.push(Some((HostCommand::NewLogin, "New Login...", true)));
        self.set_host_hover(Some(hit));
        let data = ContextData {
            window: self.window.id(),
            link: None,
            uri: None,
            line: None,
        };
        menu_glue::show_host_context(&self.window, &items, data, self.sidebar_point(pos));
        // The menu's tracking loop took the button release.
        self.sidebar_paint.take_pressed();
        self.set_host_hover(self.host_hit(self.ptr));
    }

    /// The items for the row `t`.
    fn host_menu(&self, t: Target) -> Vec<Option<(HostCommand, &'static str, bool)>> {
        let list = self.hosts.list();
        match t {
            Target::Host(i) => list.hosts.get(i).map_or_else(Vec::new, |h| {
                let id = || h.id.clone();
                vec![
                    Some((HostCommand::Connect(id()), "Connect", true)),
                    Some((HostCommand::Another(id()), "Connect in Another Tab", true)),
                    None,
                    Some((HostCommand::EditHost(id()), "Edit...", true)),
                ]
            }),
            Target::Gateway(i) => list.gateways.get(i).map_or_else(Vec::new, |g| {
                vec![Some((
                    HostCommand::EditGateway(g.id.clone()),
                    "Edit...",
                    true,
                ))]
            }),
            Target::Login(i) => list.logins.get(i).map_or_else(Vec::new, |l| {
                let item = login_item(&l.id);
                let held = self.hosts.is_held(&item);
                vec![
                    Some((HostCommand::EditLogin(l.id.clone()), "Edit...", true)),
                    Some((HostCommand::Release(item), TRY_AGAIN, held)),
                ]
            }),
            _ => Vec::new(),
        }
    }

    /// The wheel over the panel.
    pub(super) fn host_wheel(&mut self, delta: MouseScrollDelta) {
        let scale = f64::from(self.panes.active().geo.scale.max(0.5));
        let step = wheel_pt(delta, scale, self.host_row_h());
        let Some((now, max)) = self
            .hosts_ui
            .panel
            .borrow()
            .as_ref()
            .map(|p| (p.scroll, p.max_scroll))
        else {
            return;
        };
        let next = scrolled(now, step, max);
        if (next - now).abs() > f64::EPSILON {
            self.hosts_ui.scroll = next;
            self.hosts_redraw();
            // The rows moved under a still pointer.
            let hover = self.host_hit(self.ptr);
            self.set_host_hover(hover);
        }
    }

    /// Gives the keys to the panel, on row `t`.
    pub(super) fn focus_hosts(&mut self, t: Target) {
        if self.sidebar_paint.focus().is_none() {
            self.focus_sidebar();
        }
        if self.sidebar_paint.focus().is_some() {
            self.select_host_row(t);
        }
    }

    /// Down on the last workspace row: the keys go on into the panel. `false` without one.
    pub(super) fn focus_hosts_from_above(&mut self) -> bool {
        let first = panel::walk(&self.host_rows(), None, true);
        if let Some(t) = first {
            self.select_host_row(t);
        }
        first.is_some()
    }

    fn select_host_row(&mut self, t: Target) {
        self.hosts_ui.focus = Some(t);
        let h = self
            .hosts_ui
            .panel
            .borrow()
            .as_ref()
            .map_or(0.0, |p| p.area.h);
        let (rows, row_h) = (self.host_rows(), self.host_row_h());
        self.hosts_ui.scroll = panel::reveal(&rows, h, row_h, self.hosts_ui.scroll, t);
        self.hosts_redraw();
    }

    fn set_host_query(&mut self, query: String) {
        self.hosts_ui.query = query;
        self.hosts_ui.scroll = 0.0;
        self.select_host_row(Target::Search);
    }

    /// Text typed, composed or pasted while the panel has the keys.
    pub(crate) fn host_type(&mut self, text: &str) {
        let query = typed(&self.hosts_ui.query, text);
        self.set_host_query(query);
    }

    /// A key while the panel has the keys. `false`: it is not one of the panel's.
    pub(super) fn host_key(&mut self, key: &WKey, plain: bool, cmd: bool) -> bool {
        let Some(at) = self.hosts_ui.focus else {
            return false;
        };
        let pn = self.panes.active_id();
        match key {
            WKey::Named(WNamed::Escape) if self.hosts_ui.query.is_empty() => {
                self.sidebar_leave_focus(pn);
            }
            WKey::Named(WNamed::Escape) => self.set_host_query(String::new()),
            WKey::Named(k @ (WNamed::ArrowDown | WNamed::ArrowUp)) if plain => {
                let down = *k == WNamed::ArrowDown;
                match panel::walk(&self.host_rows(), Some(at), down) {
                    Some(t) => self.select_host_row(t),
                    None if down => {}
                    None => self.leave_hosts_upward(),
                }
            }
            WKey::Named(WNamed::Enter) => self.host_enter(at, cmd),
            WKey::Named(WNamed::F2) if plain => {
                self.sidebar_leave_focus(pn);
                self.host_edit(at);
            }
            WKey::Named(WNamed::Backspace) => {
                let mut query = std::mem::take(&mut self.hosts_ui.query);
                if cmd {
                    query.clear();
                } else {
                    query.pop();
                }
                self.set_host_query(query);
            }
            WKey::Named(WNamed::Space) if plain => self.host_type(" "),
            WKey::Character(text) if plain => self.host_type(text),
            _ => return false,
        }
        true
    }

    /// Enter: the selected row, or the first match of the search.
    fn host_enter(&mut self, at: Target, another: bool) {
        let t = if at == Target::Search {
            if self.hosts_ui.query.trim().is_empty() {
                return;
            }
            let found = list::matches(&self.hosts.list(), &self.hosts_ui.query);
            match found.first() {
                Some(i) => Target::Host(*i),
                None => return,
            }
        } else {
            at
        };
        self.hosts_ui.query.clear();
        self.sidebar_leave_focus(self.panes.active_id());
        self.hosts_redraw();
        self.host_activate(t, another);
    }

    /// Up on the panel's first row: the last workspace row.
    fn leave_hosts_upward(&mut self) {
        let last = self
            .build_full_sidebar_view(Instant::now())
            .0
            .rows
            .last()
            .map(|r| r.target);
        if let Some(row) = last {
            self.hosts_ui.drop_keys();
            self.sidebar_select_key_row(row);
            self.hosts_redraw();
        }
    }

    /// A step of a scripted run (`App::hosts_script`).
    #[cfg(feature = "e2e-hooks")]
    pub(crate) fn host_step(&mut self, word: &str, arg: &str) {
        let place = |t: Target| match t {
            Target::Host(i) => self.hosts.list().hosts.get(i).map(|h| h.id.clone()),
            Target::Gateway(i) => self.hosts.list().gateways.get(i).map(|g| g.id.clone()),
            _ => None,
        };
        match word {
            "search" => {
                self.focus_hosts(Target::Search);
                self.host_type(arg);
            }
            "key" => {
                let key = match arg {
                    "down" => WNamed::ArrowDown,
                    "up" => WNamed::ArrowUp,
                    "enter" => WNamed::Enter,
                    _ => WNamed::Escape,
                };
                if self.host_waits() && key == WNamed::Enter {
                    self.reconnect_host(self.panes.active_id());
                } else {
                    self.host_key(&WKey::Named(key), true, false);
                }
            }
            "hover" => {
                let hit = self.hosts_ui.panel.borrow().as_ref().and_then(|p| {
                    let mut all = p.rows.iter().filter_map(panel::Placed::target);
                    all.find(|t| place(*t).as_deref() == Some(arg))
                });
                self.set_host_hover(hit.map(Hit::On));
            }
            _ => tracing::warn!(word, "hosts: unknown step"),
        }
    }

    /// The row the sidebar's own focus ring is on; `None` while the panel has the keys.
    pub(super) fn sidebar_ring(&self) -> Option<RowTarget> {
        self.sidebar_paint
            .focus()
            .filter(|_| !self.hosts_ui.has_keys())
    }
}

#[cfg(test)]
mod tests {
    use super::typed;

    #[test]
    fn the_search_takes_one_line_of_text() {
        assert_eq!(typed("pay", "ments app\nrm -rf"), "payments app");
        assert_eq!(typed("a", "\u{1b}[31mb\t"), "a[31mb");
        assert_eq!(typed(&"x".repeat(199), "yz").len(), 200);
    }
}
