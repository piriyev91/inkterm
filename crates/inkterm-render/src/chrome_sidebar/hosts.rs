//! HOSTS, GATEWAYS and LOGINS under the workspace rows (`docs/specs/hosts.md`, FR-HOST-1): titles, the
//! search field, groups and entries, in the colours and factors of the rows above them.

use super::{
    ACCENT_PT, CHIP_PAD_PT, CHIP_V_PT, DISCLOSURE_PT, DIVIDER_PT, DOT_PT, GAP_PT, HEADER_ALPHA,
    IDLE_ALPHA, Inks, LABEL_INDENT_PT, MARK_SLOT_PT, PILL_LEFT_PT, PILL_RIGHT_PT, PILL_V_PT,
    ROUND_PILL_PT, SidebarSpec, StatusMark, TILE_RADIUS_PT, TINT_ALPHA, centred, cols_between, ink,
    lit_shape, mark_floor, panel_k, px, row_divider, row_factors, secondary, status_dot,
};
use crate::chrome::{self, Metrics, colour, text, text_centred};
use crate::model::geometry::Rect;
use crate::window::{Chrome, ChromeText, ContrastFloor};

/// What stands before the name of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostsMark {
    /// A host without an open pane: a hollow ring.
    Idle,
    /// A host with an open pane: a filled dot.
    Open,
    /// A gateway: a diamond.
    Gateway,
    /// A login: a hollow diamond.
    Login,
    /// The saved password of the row was refused: the error mark.
    Held,
}

/// What a row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostsBody {
    /// A section's title over a rule, with a `+`.
    Title(&'static str),
    /// The search field with its text; `active` shows the cursor.
    Search {
        /// What was typed.
        text: String,
        /// The keys go there.
        active: bool,
    },
    /// The name of a group.
    Group(String),
    /// "No match".
    Note(&'static str),
    /// A host, a gateway or a login.
    Item {
        /// Its name.
        label: String,
        /// PAM, jump, direct, cmd or key; empty: no chip.
        chip: &'static str,
        /// The mark before the name.
        mark: HostsMark,
    },
}

/// One row of the two sections.
#[derive(Debug, Clone, PartialEq)]
pub struct HostsRow {
    /// The row, full sidebar width (points). A title is higher: its text is at the lower end.
    pub rect: Rect,
    /// What it shows.
    pub body: HostsBody,
    /// The box of the `+` or of the pencil.
    pub button: Option<Rect>,
    /// The pointer is on it.
    pub hover: bool,
}

/// The two sections.
#[derive(Debug, Clone, PartialEq)]
pub struct HostsSpec {
    /// Their area (points): the workspace rows end where it starts.
    pub rect: Rect,
    /// The rows in view, top to bottom.
    pub rows: Vec<HostsRow>,
}

pub(super) fn draw(ch: &mut Chrome, m: &Metrics, spec: &SidebarSpec, hosts: &HostsSpec) {
    ch.clip(Some(px(m, &hosts.rect)));
    for row in &hosts.rows {
        draw_row(ch, m, spec, row);
    }
    ch.clip(None);
}

fn draw_row(ch: &mut Chrome, m: &Metrics, spec: &SidebarSpec, row: &HostsRow) {
    let r = px(m, &row.rect);
    let x = r.x0 + m.pt(DIVIDER_PT + 2.0 * GAP_PT);
    let middle = (r.y0 + (r.h() - m.cell_h) / 2.0).round();
    let button = row.button.map(|b| px(m, &b));
    let end = r.x1 - m.pt(PILL_RIGHT_PT + CHIP_PAD_PT);
    match &row.body {
        HostsBody::Title(title) => {
            row_divider(ch, m, spec, &r);
            let alpha = if spec.increase_contrast {
                1.0
            } else {
                HEADER_ALPHA
            };
            // On the line of its button: the room over it belongs to the rule.
            let cy = button.map_or(r.y0 + r.h() / 2.0, |b| b.y0 + b.h() / 2.0);
            let right = button.map_or(end, |b| b.x0 - m.pt(GAP_PT));
            let cols = Some(cols_between(m, x, right));
            let y = (cy - m.cell_h / 2.0).round();
            text(ch, x, y, title, ink(spec, alpha), true, cols);
            if let Some(b) = button {
                let tint = ink(spec, TINT_ALPHA);
                chrome::fill(ch, b, m.pt(TILE_RADIUS_PT), tint, true);
                text_centred(ch, m, &b, "+", secondary(spec), true);
            }
        }
        HostsBody::Search { text: s, active } => {
            let field = Rect {
                x0: r.x0 + m.pt(PILL_LEFT_PT + PILL_RIGHT_PT),
                y0: r.y0 + m.pt(PILL_V_PT),
                x1: r.x1 - m.pt(PILL_LEFT_PT + PILL_RIGHT_PT),
                y1: r.y1 - m.pt(PILL_V_PT),
            };
            let tone = colour(spec.paper, field_k(spec.inks()), 1.0);
            chrome::fill(ch, field, m.pt(ROUND_PILL_PT), tone, true);
            let cols = cols_between(m, x, field.x1 - m.pt(GAP_PT)).max(1);
            if s.is_empty() && !active {
                text(
                    ch,
                    x,
                    middle,
                    "Find a host",
                    secondary(spec),
                    true,
                    Some(cols),
                );
                return;
            }
            // The end of a long text stays in view, where the cursor is.
            let shown = s.chars().count().min(cols.saturating_sub(1));
            let tail: String = s.chars().skip(s.chars().count() - shown).collect();
            text(ch, x, middle, &tail, ink(spec, 1.0), true, Some(cols));
            if *active {
                let at = x + shown as f32 * m.cell_w;
                let bar = chrome::rect(at, middle, m.pt(ACCENT_PT), m.cell_h);
                chrome::fill(ch, bar, 0.0, ink(spec, 1.0), true);
            }
        }
        HostsBody::Group(name) => {
            ch.text(ChromeText {
                x,
                y: middle,
                text: name.clone(),
                colour: ink(spec, 1.0),
                lit: true,
                bold: true,
                max_cols: Some(cols_between(m, x, end)),
            });
        }
        HostsBody::Note(s) => {
            let cols = Some(cols_between(m, x, end));
            text(ch, x, middle, s, secondary(spec), true, cols);
        }
        HostsBody::Item { label, chip, mark } => {
            item(ch, m, spec, row, (label.as_str(), chip, *mark));
        }
    }
}

/// A host or a gateway: mark, name, chip and, under the pointer, the pencil.
fn item(
    ch: &mut Chrome,
    m: &Metrics,
    spec: &SidebarSpec,
    row: &HostsRow,
    (label, chip, mark): (&str, &str, HostsMark),
) {
    let r = px(m, &row.rect);
    let middle = (r.y0 + (r.h() - m.cell_h) / 2.0).round();
    let button = row.button.map(|b| px(m, &b));
    let end = r.x1 - m.pt(PILL_RIGHT_PT + CHIP_PAD_PT);
    let mut bg_k = panel_k(spec.scheme);
    if row.hover && !spec.increase_contrast {
        bg_k = row_factors(spec.inks()).0;
        let pill = Rect {
            x0: r.x0 + m.pt(PILL_LEFT_PT),
            y0: r.y0 + m.pt(PILL_V_PT),
            x1: r.x1 - m.pt(PILL_RIGHT_PT),
            y1: r.y1 - m.pt(PILL_V_PT),
        };
        let tone = colour(spec.paper, bg_k, 1.0);
        chrome::fill(ch, pill, m.pt(ROUND_PILL_PT), tone, true);
    }
    let cx = r.x0 + m.pt(DISCLOSURE_PT + MARK_SLOT_PT / 2.0);
    let cy = r.y0 + r.h() / 2.0;
    match mark {
        HostsMark::Gateway | HostsMark::Login => {
            let hollow = mark == HostsMark::Login;
            let floor = mark_floor(spec, bg_k);
            diamond(ch, m, (cx, cy), hollow, ink(spec, 1.0), floor);
        }
        HostsMark::Idle => status_dot(ch, m, spec, None, false, cx, cy, bg_k),
        HostsMark::Open => {
            let on = Some(StatusMark::Running);
            status_dot(ch, m, spec, on, false, cx, cy, bg_k);
        }
        HostsMark::Held => {
            let on = Some(StatusMark::Error);
            status_dot(ch, m, spec, on, false, cx, cy, bg_k);
        }
    }
    let label_x = r.x0 + m.pt(LABEL_INDENT_PT);
    let mut right = end;
    if row.hover
        && let Some(b) = button
    {
        pencil(ch, m, &b, secondary(spec));
        right = b.x0 - m.pt(GAP_PT);
    }
    // The name comes first: in a narrow sidebar the chip gives way.
    let name_end = label_x + label.chars().count() as f32 * m.cell_w;
    let chip_w = chip.chars().count() as f32 * m.cell_w + m.pt(2.0 * CHIP_PAD_PT + GAP_PT);
    if !chip.is_empty() && name_end + chip_w <= right {
        right = outline_chip(ch, m, spec, chip, right, &r, bg_k);
    }
    let cols = Some(cols_between(m, label_x, right));
    text(ch, label_x, middle, label, ink(spec, 1.0), true, cols);
}

/// The surface of the search field: that of a selected row. A tint of the ink, as the `+` has, is
/// too close to the ink in some schemes (the contrast table of the sidebar).
pub(super) fn field_k(inks: Inks) -> f32 {
    row_factors(inks).1
}

/// `PAM`, `jump` or `direct` in an outline, right-aligned at `right`; the inside keeps the row's
/// tone, so the text is as readable as on the row. Returns the left edge.
fn outline_chip(
    ch: &mut Chrome,
    m: &Metrics,
    spec: &SidebarSpec,
    s: &str,
    right: f32,
    r: &Rect,
    bg_k: f32,
) -> f32 {
    let line = m.pt(1.0).max(1.0);
    let w = s.chars().count() as f32 * m.cell_w + 2.0 * m.pt(CHIP_PAD_PT);
    let outer = Rect {
        x0: right - w,
        y0: r.y0 + m.pt(CHIP_V_PT),
        x1: right,
        y1: r.y1 - m.pt(CHIP_V_PT),
    };
    let inner = Rect {
        x0: outer.x0 + line,
        y0: outer.y0 + line,
        x1: outer.x1 - line,
        y1: outer.y1 - line,
    };
    let edge = ink(spec, IDLE_ALPHA);
    chrome::fill(ch, outer, outer.h() / 2.0, edge, true);
    let tone = colour(spec.paper, bg_k, 1.0);
    chrome::fill(ch, inner, inner.h() / 2.0, tone, true);
    let y = (r.y0 + (r.h() - m.cell_h) / 2.0).round();
    let x = outer.x0 + m.pt(CHIP_PAD_PT);
    text(ch, x, y, s, secondary(spec), true, None);
    outer.x0 - m.pt(GAP_PT)
}

/// A diamond, from 1 px strips as the disclosure triangle.
fn diamond(
    ch: &mut Chrome,
    m: &Metrics,
    (cx, cy): (f32, f32),
    hollow: bool,
    col: [f32; 4],
    floor: Option<ContrastFloor>,
) {
    let half = m.pt(DOT_PT) / 2.0 + 0.5;
    // The line of a hollow one, measured along a strip.
    let line = m.pt(1.0).max(1.0) * std::f32::consts::SQRT_2;
    let n = (half * 2.0).ceil().max(1.0) as usize;
    let step = half * 2.0 / n as f32;
    for i in 0..n {
        let y = (i as f32 + 0.5) * step - half;
        let w = 2.0 * (half - y.abs());
        let mut strip = |x: f32, w: f32| {
            let r = chrome::rect(x, cy + y - step / 2.0, w, step);
            lit_shape(ch, r, 0.0, col, floor);
        };
        if hollow && w > 2.0 * line {
            strip(cx - w / 2.0, line);
            strip(cx + w / 2.0 - line, line);
        } else {
            strip(cx - w / 2.0, w);
        }
    }
}

/// A small pencil: a slanted shaft of short steps with its point at the lower left.
fn pencil(ch: &mut Chrome, m: &Metrics, b: &Rect, col: [f32; 4]) {
    let (cx, cy) = (b.x0 + b.w() / 2.0, b.y0 + b.h() / 2.0);
    let len = m.pt(9.0);
    let n = len.round().max(4.0) as usize;
    for i in 0..n {
        let t = (i as f32 + 0.5) / n as f32;
        // The point: the first quarter grows to the full width.
        let w = m.pt(2.8) * (t / 0.25).clamp(0.35, 1.0);
        // The gap of the rubber.
        if (0.72..0.80).contains(&t) {
            continue;
        }
        let (x, y) = (cx + (t - 0.5) * len, cy - (t - 0.5) * len);
        chrome::fill(ch, centred(x, y, w, w), 0.0, col, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome::{SidebarBody, SidebarHeader, sidebar};
    use crate::model::look::Scheme;
    use crate::window::ChromeItem;

    const M: Metrics = Metrics {
        cell_w: 16.0,
        cell_h: 36.0,
        scale: 2.0,
    };

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect { x0, y0, x1, y1 }
    }

    fn row(y: f32, body: HostsBody) -> HostsRow {
        HostsRow {
            rect: r(0.0, y, 220.0, y + 22.0),
            button: Some(r(198.0, y + 2.0, 216.0, y + 20.0)),
            body,
            hover: false,
        }
    }

    fn item(label: &str) -> HostsBody {
        HostsBody::Item {
            label: label.to_owned(),
            chip: "PAM",
            mark: HostsMark::Idle,
        }
    }

    fn texts(rows: Vec<HostsRow>) -> Vec<String> {
        let spec = SidebarSpec {
            scheme: Scheme::Paper,
            ready: None,
            paper: 0xEE_CA_BB,
            ink: 0x2A_1B_12,
            increase_contrast: false,
            rect: r(0.0, 0.0, 220.0, 600.0),
            right: false,
            step: None,
            body: SidebarBody::Expanded {
                header: SidebarHeader {
                    rect: r(0.0, 0.0, 220.0, 25.0),
                    title: String::new(),
                    plus: r(190.0, 3.0, 208.0, 21.0),
                    waiting: None,
                },
                rows: Vec::new(),
                hover: None,
            },
            hosts: Some(HostsSpec {
                rect: r(0.0, 100.0, 220.0, 600.0),
                rows,
            }),
        };
        let mut ch = Chrome::new();
        sidebar(&mut ch, &M, &spec);
        ch.items
            .iter()
            .filter_map(|i| match i {
                ChromeItem::Text(t) if !t.text.is_empty() => Some(t.text.clone()),
                _ => None,
            })
            .skip(1)
            .collect()
    }

    #[test]
    fn what_the_rows_say() {
        let got = texts(vec![
            row(100.0, HostsBody::Title("HOSTS")),
            row(
                130.0,
                HostsBody::Search {
                    text: String::new(),
                    active: false,
                },
            ),
            row(152.0, HostsBody::Group("Payments".to_owned())),
            row(174.0, item("app-01")),
            row(196.0, HostsBody::Note("No match")),
        ]);
        assert_eq!(
            got,
            [
                "HOSTS",
                "+",
                "Find a host",
                "Payments",
                "PAM",
                "app-01",
                "No match"
            ]
        );
    }

    #[test]
    fn a_long_name_takes_the_room_of_the_chip() {
        assert_eq!(
            texts(vec![row(100.0, item("a-very-long-name-of-a-host"))]).len(),
            1
        );
    }

    #[test]
    fn the_end_of_a_long_search_is_shown() {
        let got = texts(vec![row(
            100.0,
            HostsBody::Search {
                text: "payments application server 42".to_owned(),
                active: true,
            },
        )]);
        assert!(
            got[0].ends_with("server 42") && got[0].len() < 30,
            "{got:?}"
        );
    }
}
