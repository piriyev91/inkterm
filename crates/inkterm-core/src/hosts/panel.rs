//! Where the rows of HOSTS, GATEWAYS and LOGINS are in the sidebar, what a point hits and how the keys
//! walk them (FR-HOST-1). In points, from the top left of the window's content.
//!
//! The panel sits right under the workspace rows while both fit; else each of the two lists
//! scrolls on its own and the panel keeps at most half of the room it does not need.

use inkterm_workspace::view::{BUTTON_DRAW_PT, BUTTON_HIT_PT, Rect};

use super::list::Row;

/// Room above a title, with its rule.
const TITLE_GAP: f64 = 8.0;
/// Room below the panel's last row.
const END_GAP: f64 = 6.0;
/// What the search field is higher than a row.
const SEARCH_GAP: f64 = 4.0;

/// Something to click or to select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The `+` of the hosts.
    NewHost,
    /// The search field.
    Search,
    /// A host, by its place in the list.
    Host(usize),
    /// The `+` of the gateways.
    NewGateway,
    /// A gateway, by its place in the list.
    Gateway(usize),
    /// The `+` of the logins.
    NewLogin,
    /// A login, by its place in the list.
    Login(usize),
}

/// What a point hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// Not in the panel.
    Outside,
    /// In the panel, on nothing.
    Empty,
    /// On this.
    On(Target),
    /// On the pencil of this row.
    Edit(Target),
}

/// A row in its place.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// What it is.
    pub row: Row,
    /// The whole row.
    pub rect: Rect,
    /// The drawn box of its button: the `+` of a title, the pencil of an entry.
    pub button: Option<Rect>,
}

impl Placed {
    /// What the row stands for; `None` for a group and the note.
    #[must_use]
    pub fn target(&self) -> Option<Target> {
        target(&self.row)
    }
}

fn target(row: &Row) -> Option<Target> {
    match row {
        Row::HostsTitle => Some(Target::NewHost),
        Row::Search => Some(Target::Search),
        Row::Host(i) => Some(Target::Host(*i)),
        Row::GatewaysTitle => Some(Target::NewGateway),
        Row::Gateway(i) => Some(Target::Gateway(*i)),
        Row::LoginsTitle => Some(Target::NewLogin),
        Row::Login(i) => Some(Target::Login(*i)),
        Row::Group(_) | Row::NoMatch => None,
    }
}

/// The panel of one window.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    /// Its area.
    pub area: Rect,
    /// The rows in view, top to bottom.
    pub rows: Vec<Placed>,
    /// The scroll offset used.
    pub scroll: f64,
    /// The largest useful one.
    pub max_scroll: f64,
}

fn row_size(row: &Row, row_h: f64) -> f64 {
    match row {
        Row::HostsTitle | Row::GatewaysTitle | Row::LoginsTitle => row_h + TITLE_GAP,
        Row::Search => row_h + SEARCH_GAP,
        _ => row_h,
    }
}

/// The height all of `rows` need.
#[must_use]
pub fn extent(rows: &[Row], row_h: f64) -> f64 {
    if rows.is_empty() {
        return 0.0;
    }
    rows.iter().map(|r| row_size(r, row_h)).sum::<f64>() + END_GAP
}

/// The height of the panel in `room`, when the workspace rows need `spaces` and the panel `hosts`.
#[must_use]
pub fn share(room: f64, spaces: f64, hosts: f64) -> f64 {
    let room = room.max(0.0);
    if spaces + hosts <= room {
        hosts
    } else {
        (room - spaces).max(hosts.min((room / 2.0).floor()))
    }
}

/// Puts `rows` into `area`, scrolled by `scroll`.
#[must_use]
pub fn place(rows: &[Row], area: Rect, row_h: f64, scroll: f64) -> Panel {
    let max_scroll = (extent(rows, row_h) - area.h).max(0.0);
    let scroll = scroll.clamp(0.0, max_scroll);
    let mut y = area.y - scroll;
    let mut out = Vec::new();
    for row in rows {
        let h = row_size(row, row_h);
        let rect = Rect::new(area.x, y, area.w, h);
        y += h;
        if rect.y + h <= area.y || rect.y >= area.y + area.h {
            continue;
        }
        let button = target(row)
            .filter(|t| *t != Target::Search)
            .map(|_| button(&rect, row_h));
        out.push(Placed {
            row: row.clone(),
            rect,
            button,
        });
    }
    Panel {
        area,
        rows: out,
        scroll,
        max_scroll,
    }
}

/// The button's box at the right end of a row, as the workspace rows have theirs.
fn button(r: &Rect, row_h: f64) -> Rect {
    Rect::new(
        r.x + r.w - BUTTON_DRAW_PT - 4.0,
        r.y + r.h - row_h + (row_h - BUTTON_DRAW_PT) / 2.0,
        BUTTON_DRAW_PT,
        BUTTON_DRAW_PT,
    )
}

impl Panel {
    /// What a point hits.
    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> Hit {
        if !self.area.contains(x, y) {
            return Hit::Outside;
        }
        let Some(p) = self.rows.iter().find(|p| p.rect.contains(x, y)) else {
            return Hit::Empty;
        };
        let grow = (BUTTON_HIT_PT - BUTTON_DRAW_PT) / 2.0;
        let on_button = p.button.is_some_and(|b| {
            Rect::new(b.x - grow, b.y - grow, b.w + 2.0 * grow, b.h + 2.0 * grow).contains(x, y)
        });
        match (p.target(), on_button) {
            (Some(t @ (Target::Host(_) | Target::Gateway(_) | Target::Login(_))), true) => {
                Hit::Edit(t)
            }
            // A title does nothing but its `+`.
            (Some(Target::NewHost | Target::NewGateway | Target::NewLogin), false) | (None, _) => {
                Hit::Empty
            }
            (Some(t), _) => Hit::On(t),
        }
    }
}

/// The scroll offset that shows `t` in full.
#[must_use]
pub fn reveal(rows: &[Row], area_h: f64, row_h: f64, scroll: f64, t: Target) -> f64 {
    let mut y = 0.0;
    for row in rows {
        let h = row_size(row, row_h);
        if target(row) == Some(t) {
            return scroll.clamp((y + h - area_h).max(0.0).min(y), y);
        }
        y += h;
    }
    scroll
}

/// The selectable row after (`down`) or before `from`; `None` at the end of the list. Without
/// `from`, the search field, or the first row there is.
#[must_use]
pub fn walk(rows: &[Row], from: Option<Target>, down: bool) -> Option<Target> {
    let all: Vec<Target> = rows.iter().filter_map(target).collect();
    let Some(at) = from.and_then(|f| all.iter().position(|t| *t == f)) else {
        return all
            .iter()
            .find(|t| **t == Target::Search)
            .or(all.first())
            .copied();
    };
    if down {
        all.get(at + 1).copied()
    } else {
        all.get(at.checked_sub(1)?).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: f64 = 20.0;

    fn rows() -> Vec<Row> {
        vec![
            Row::HostsTitle,
            Row::Search,
            Row::Group("Payments".into()),
            Row::Host(0),
            Row::Host(1),
            Row::GatewaysTitle,
            Row::Gateway(0),
            Row::LoginsTitle,
            Row::Login(0),
        ]
    }

    #[test]
    fn the_room_is_shared() {
        assert!(
            (share(500.0, 100.0, 200.0) - 200.0).abs() < 1e-9,
            "both fit"
        );
        assert!(
            (share(500.0, 100.0, 900.0) - 400.0).abs() < 1e-9,
            "few workspaces"
        );
        assert!(
            (share(500.0, 900.0, 900.0) - 250.0).abs() < 1e-9,
            "both are long"
        );
        assert!((share(500.0, 900.0, 60.0) - 60.0).abs() < 1e-9, "few hosts");
        assert!(share(-5.0, 10.0, 10.0).abs() < 1e-9);
        assert!(extent(&[], ROW).abs() < 1e-9);
    }

    #[test]
    fn points_hit_rows_and_buttons() {
        let area = Rect::new(0.0, 100.0, 200.0, 400.0);
        let p = place(&rows(), area, ROW, 0.0);
        assert_eq!(p.rows.len(), 9);
        let mid = |i: usize| p.rows[i].rect.y + p.rows[i].rect.h - ROW / 2.0;
        assert_eq!(p.hit(20.0, 99.0), Hit::Outside);
        assert_eq!(p.hit(20.0, mid(0)), Hit::Empty, "a title");
        assert_eq!(p.hit(190.0, mid(0)), Hit::On(Target::NewHost));
        assert_eq!(p.hit(190.0, mid(1)), Hit::On(Target::Search));
        assert_eq!(p.hit(20.0, mid(2)), Hit::Empty, "a group");
        assert_eq!(p.hit(20.0, mid(4)), Hit::On(Target::Host(1)));
        assert_eq!(p.hit(190.0, mid(4)), Hit::Edit(Target::Host(1)));
        assert_eq!(p.hit(190.0, mid(5)), Hit::On(Target::NewGateway));
        assert_eq!(p.hit(190.0, mid(6)), Hit::Edit(Target::Gateway(0)));
        assert_eq!(p.hit(190.0, mid(7)), Hit::On(Target::NewLogin));
        assert_eq!(p.hit(20.0, mid(8)), Hit::On(Target::Login(0)));
        assert_eq!(p.hit(20.0, 499.0), Hit::Empty);
    }

    #[test]
    fn a_short_panel_scrolls() {
        let area = Rect::new(0.0, 0.0, 200.0, 60.0);
        let p = place(&rows(), area, ROW, 1.0e6);
        assert!((p.scroll - p.max_scroll).abs() < 1e-9 && p.scroll > 0.0);
        assert_eq!(p.rows.last().unwrap().row, Row::Login(0));
        assert!(
            p.rows.iter().all(|r| r.row != Row::HostsTitle),
            "out of view"
        );
        let to = reveal(&rows(), 60.0, ROW, 0.0, Target::Login(0));
        let shown = place(&rows(), area, ROW, to);
        let last = shown.rows.last().unwrap();
        assert!(last.rect.y + last.rect.h <= 60.0);
        assert!(reveal(&rows(), 60.0, ROW, to, Target::NewHost).abs() < 1e-9);
    }

    #[test]
    fn keys_walk_what_can_be_chosen() {
        let r = rows();
        assert_eq!(walk(&r, None, true), Some(Target::Search));
        assert_eq!(walk(&r, Some(Target::Search), true), Some(Target::Host(0)));
        assert_eq!(
            walk(&r, Some(Target::Host(1)), true),
            Some(Target::NewGateway)
        );
        assert_eq!(walk(&r, Some(Target::Login(0)), true), None);
        assert_eq!(walk(&r, Some(Target::NewHost), false), None);
        assert_eq!(walk(&[], None, true), None);
    }
}
