//! The sidebar on the desk (SPEC FR-SB-5, FR-SB-6; D-SB-x, D-SB-ag, D295, D296, D315): the
//! workspace and tab rows, status marks (FR-SB-7), the header, the collapsed strip and the
//! separator on the sheet side.
//!
//! The layout is the workspace crate's view model. This crate does not depend on
//! `inkterm-workspace`, so the same values arrive as the plain structs below; the application
//! converts its `SidebarView` into a [`SidebarSpec`]. Rectangles are in points with the origin
//! at the window content's top left and are converted with [`Metrics::pt`]. Every item is lit
//! (D296) in the tab bar's colour set of the scheme: the bar tone `paper`, the label ink `ink`
//! and the pill factors of [`pill_factors`]. Status inks come from the scheme's palette (D315).

use crate::chrome::{self, Metrics, colour, pill_factors, text, text_centred};
use crate::model::color::luminance;
use crate::model::geometry::Rect;
use crate::model::look::Scheme;
use crate::model::palette::Inks;
use crate::model::ready::ReadyTheme;
use crate::window::{Chrome, ChromeText, ContrastFloor};

mod hosts;

pub use hosts::{HostsBody, HostsMark, HostsRow, HostsSpec};

/// Secondary ink density over the pill (FR-SB-6); full ink with Increase Contrast.
pub const SECONDARY_DENSITY: f32 = 0.92;
/// Separator on the sheet side: 2 pt of unlit ink at 42% (60% with Increase Contrast), so it
/// reads on any theme, lamp or daylight (sidebar v2).
const SEPARATOR_ALPHA: f32 = 0.42;
const SEPARATOR_ALPHA_CONTRAST: f32 = 0.60;
const SEPARATOR_PT: f32 = 2.0;
/// The soft shadow the sidebar casts on the sheet: three 2 pt strips of black.
const SHADOW_STRIP_PT: f32 = 2.0;
const SHADOW_ALPHAS: [f32; 3] = [0.16, 0.09, 0.04];
/// Group separator above a workspace row: 2 pt of unlit ink at 38% (60% with Increase
/// Contrast), the full sidebar width.
const DIVIDER_ALPHA: f32 = 0.38;
const DIVIDER_ALPHA_CONTRAST: f32 = 0.60;
const DIVIDER_PT: f32 = 2.0;
/// The panel tone against the bar tone: a shade darker than the sheet on both schemes.
const PANEL_PAPER_K: f32 = 0.94;
const PANEL_NIGHT_K: f32 = 0.80;
/// The header title's ink and the tint behind the header's `+` and the count pills. The header
/// is small text over the darker panel tone, so it keeps nearly full ink (0.92, the same
/// density as an inactive tab label in D295): 0.60 measured 3.5:1 on the strict gates.
const HEADER_ALPHA: f32 = 0.92;
const TINT_ALPHA: f32 = 0.12;
/// The selection pill: inset from the row's indent and the right edge, rounded (macOS source
/// list); the accent bar sits inside it.
const PILL_LEFT_PT: f32 = 4.0;
const PILL_RIGHT_PT: f32 = 6.0;
const PILL_V_PT: f32 = 1.0;
const ROUND_PILL_PT: f32 = 7.0;
const ACCENT_INSET_PT: f32 = 3.0;
const ACCENT_V_PT: f32 = 5.0;
/// A workspace's letter tile: a rounded square in a fixed colour picked from the name.
const TILE_PT: f32 = 16.0;
const TILE_RADIUS_PT: f32 = 4.5;
const TILE_COLOURS: [u32; 6] = [
    0x5B_7B_D5, 0xC9_81_3E, 0x4E_9F_6B, 0x8E_6B_C9, 0x3E_9A_A8, 0xC9_5B_7B,
];
/// The status dot of a tab or pane row, its running halo and the hollow idle ring.
const DOT_PT: f32 = 7.0;
const HALO_PT: f32 = 13.0;
const HALO_ALPHA: f32 = 0.25;
const IDLE_ALPHA: f32 = 0.5;
const IDLE_WIDTH_PT: f32 = 1.5;
/// Horizontal padding inside a count pill or a shortcut chip, and the chip's vertical inset.
const CHIP_PAD_PT: f32 = 4.0;
const CHIP_V_PT: f32 = 5.0;
/// Gap between a text run and its neighbour, in points.
const GAP_PT: f32 = 6.0;
/// Disclosure box width, in points (FR-SB-5).
const DISCLOSURE_PT: f32 = 16.0;
/// Left status-mark slot, in points (the bell badge's size).
const MARK_SLOT_PT: f32 = 9.0;
/// Column where a row's label starts after its indent: disclosure, mark and gaps.
const LABEL_INDENT_PT: f32 = DISCLOSURE_PT + MARK_SLOT_PT + GAP_PT;
/// Disclosure triangle size inside its box, in points.
const TRIANGLE_PT: f32 = 8.0;
/// Pill corner radius, in points (the tab bar's).
const PILL_RADIUS_PT: f32 = 6.0;
/// Status mark sizes, in points (FR-SB-7).
const RING_PT: f32 = 7.0;
const RING_WIDTH_PT: f32 = 1.5;
const SQUARE_PT: f32 = 7.0;
const SQUARE_RADIUS_PT: f32 = 1.5;
const OK_DOT_PT: f32 = 5.0;
const BADGE_PT: f32 = 9.0;
/// The marks of a program's state (docs/specs/sidebar-program-status.md FR-SP-2), in points:
/// the working ring's dots, the waiting badge with its pulse and `!`, the done check, the error
/// square.
const SPIN_DOTS: u32 = 8;
const SPIN_RADIUS_PT: f32 = 4.2;
const SPIN_DOT_PT: f32 = 2.6;
const SPIN_TAIL_ALPHA: f32 = 0.18;
const WAIT_PT: f32 = 11.0;
const WAIT_HALO_PT: f32 = 16.0;
const WAIT_BAR_PT: f32 = 1.6;
const PULSE_STEPS: u32 = 12;
const PULSE_ALPHA: f32 = 0.5;
const CHECK_PT: f32 = 1.9;
const CHECK: [(f32, f32); 3] = [(-3.4, 0.2), (-1.1, 2.6), (3.6, -2.7)];
const ERROR_PT: f32 = 8.0;
/// Columns a row's label keeps before its program's reason gives way (FR-SP-7).
const LABEL_KEEP_COLS: usize = 8;
/// Selected pill factor on paper (the hover tint is 0.88).
const SELECTED_PAPER_FACTOR: f32 = 0.80;
/// Width of the selected row's accent bar, in points.
const ACCENT_PT: f32 = 2.0;
/// Palette indices of the status inks (FR-SB-6): red, green, yellow, blue.
const RED: usize = 1;
const GREEN: usize = 2;
const YELLOW: usize = 3;
const BLUE: usize = 4;

/// A status mark (FR-SB-7): the workspace crate's `Mark` as plain data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusMark {
    /// Attention: a bell while the pane was unseen (yellow badge with `!`).
    Bell,
    /// A command is running (blue ring).
    Running,
    /// The last command failed with this exit status (red square).
    Failed(i32),
    /// The last command succeeded (green dot).
    Ok,
    /// A program waits for the user (a large yellow badge with `!`, pulsing).
    Waiting,
    /// A program is working (a turning blue ring of dots).
    Working,
    /// A program finished its work (green check mark).
    Done,
    /// A program stopped with an error (red square).
    Error,
}

/// A program's text at the right end of its row (FR-SP-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarProgram {
    /// Why it waits for the user; `None` while it works.
    pub reason: Option<String>,
    /// How long.
    pub time: Option<String>,
}

/// The header's pill with the number of waiting sessions (FR-SP-5).
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarPill {
    /// The pill (points).
    pub rect: Rect,
    /// Its text.
    pub text: String,
    /// Someone waits: a yellow pill; else a muted one.
    pub any: bool,
}

/// One row of the list. Button rectangles are the drawn boxes the view model gives.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent row states (unseen output, selected, current workspace, divider)"
)]
pub struct SidebarRow {
    /// The row rectangle, full sidebar width (points).
    pub rect: Rect,
    /// Indent: 0, 10 or 20 points.
    pub indent: f32,
    /// The disclosure box (14 pt in the view model) and whether the row is expanded, for rows
    /// with children.
    pub disclosure: Option<(Rect, bool)>,
    /// The main label.
    pub label: String,
    /// The secondary text (a pane's cwd basename), standard detail only.
    pub secondary: Option<String>,
    /// The `+` box of a space row, drawn on hover.
    pub plus: Option<Rect>,
    /// The `x` box, drawn on hover.
    pub close: Rect,
    /// The left status mark.
    pub mark: Option<StatusMark>,
    /// Unseen output sits below this row: a dot at the right end.
    pub unseen: bool,
    /// Running time, right-aligned in secondary ink.
    pub elapsed: Option<String>,
    /// Exit status of a failed pane, right-aligned in secondary ink (the red square carries the
    /// failed state: night red text misses 4.5:1 on the lifted pills).
    pub exit_text: Option<String>,
    /// The reason and time of the row's program; replaces the exit status and running time.
    pub program: Option<SidebarProgram>,
    /// The selected row (the shown tab or the focused pane): a lifted pill, a bold label and
    /// the 2 pt accent bar.
    pub active: bool,
    /// The active workspace (a space row): a bold label only, no pill and no accent bar.
    pub current: bool,
    /// A group separator at the row's top (a space row after the first).
    pub divider: bool,
    /// A workspace row's letter tile (the first letter of its name); `None` on tab and pane rows.
    pub tile: Option<char>,
    /// The number of tabs of a workspace row, in a pill at the right end.
    pub count: Option<usize>,
    /// The shortcut chip shown while Command is held (`⌘1`), at the right end.
    pub chip: Option<String>,
    /// The lamp points to this row (0..1): warm light on its pill (docs/specs/lamp-points.md).
    pub glow: f32,
}

/// The header row: the title and the `+` box.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarHeader {
    /// The header rectangle (points).
    pub rect: Rect,
    /// The title text.
    pub title: String,
    /// The `+` box.
    pub plus: Rect,
    /// The number of waiting sessions, when the header has room.
    pub waiting: Option<SidebarPill>,
}

/// One cell of the collapsed strip.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarCell {
    /// The cell rectangle (points).
    pub rect: Rect,
    /// The first letter of the name, or a digit `1`..`8` when names share a letter.
    pub letter: char,
    /// The space's aggregate mark, drawn below the letter.
    pub mark: Option<StatusMark>,
    /// Whether the space is shown: a lifted pill.
    pub active: bool,
}

/// What the sidebar shows: the expanded list or the collapsed strip.
#[derive(Debug, Clone, PartialEq)]
pub enum SidebarBody {
    /// The header and the rows in view, top to bottom. `hover` is the index of the row under
    /// the pointer.
    Expanded {
        /// The header.
        header: SidebarHeader,
        /// The rows in view; the caller keeps rows outside the list area out of this list.
        rows: Vec<SidebarRow>,
        /// The row under the pointer.
        hover: Option<usize>,
    },
    /// The 40 pt strip: one cell per workspace.
    Strip {
        /// The cells, top to bottom.
        cells: Vec<SidebarCell>,
    },
}

/// Everything the renderer needs for one window's sidebar.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarSpec {
    /// The colour scheme (pill factors and status palette).
    pub scheme: Scheme,
    /// The ready-made theme, whose inks the marks take.
    pub ready: Option<&'static ReadyTheme>,
    /// The tab bar's bar tone (sRGB, `eff.theme.paper`).
    pub paper: u32,
    /// The tab bar's label ink (sRGB, `eff.default_ink()`).
    pub ink: u32,
    /// Increase Contrast: full-ink secondary text, a 1 px outline on the selected row, no
    /// hover tint, a stronger separator.
    pub increase_contrast: bool,
    /// The sidebar rectangle, flush at its window edge (points).
    pub rect: Rect,
    /// The sidebar sits at the window's right edge: the sheet is at its left (D460).
    pub right: bool,
    /// The step of the working and waiting marks; `None` = they stand still (FR-SP-6).
    pub step: Option<u32>,
    /// The expanded list or the strip.
    pub body: SidebarBody,
    /// The hosts and gateways under the list (`docs/specs/hosts.md`); `None` without any.
    pub hosts: Option<HostsSpec>,
}

impl SidebarSpec {
    fn inks(&self) -> Inks {
        Inks {
            scheme: self.scheme,
            ready: self.ready,
        }
    }
}

/// Pill factors of a row: hovered and selected. The selected one is stronger than the hover tint
/// (0.88) on paper; night keeps the tab bar's lifts (1.75 and 2.0). The dark themes have a lighter
/// paper than night, so theirs are smaller. Marks and the amber label are checked against them
/// (see the contrast tests).
fn row_factors(inks: impl Into<Inks>) -> (f32, f32) {
    let inks = inks.into();
    let (active, hover, _) = pill_factors(inks);
    match (inks.scheme, inks.ready) {
        (Scheme::Paper, _) => (hover, SELECTED_PAPER_FACTOR),
        (Scheme::Night, None) => (hover, active),
        // Less than a tab: the amber label must read on it.
        (Scheme::Night, Some(_)) => (1.2, 1.35),
    }
}

/// Status ink of a mark (FR-SB-7). Paper: the palette red 1, green 2, yellow 3, blue 4. Night:
/// the bright variants 9, 10, 11, 12, which keep >= 3:1 on the lifted pills.
fn mark_ink(inks: impl Into<Inks>, index: usize) -> u32 {
    let inks = inks.into();
    inks.indexed(match inks.scheme {
        Scheme::Paper => index,
        Scheme::Night => index + 8,
    })
}

/// The warm light on the row the lamp points to and its strength: pale on paper, where it lifts
/// the ground under dark ink; faint on night, where the ink is light.
fn glow_tint(inks: Inks) -> (u32, f32) {
    match (inks.scheme, inks.ready) {
        (Scheme::Paper, _) => (0xFF_DF_9E, 0.75),
        (Scheme::Night, None) => (chrome::AMBER, 0.10),
        (Scheme::Night, Some(_)) => (chrome::AMBER, 0.04),
    }
}

/// Converts a point rectangle to device pixels.
fn px(m: &Metrics, r: &Rect) -> Rect {
    Rect {
        x0: m.pt(r.x0),
        y0: m.pt(r.y0),
        x1: m.pt(r.x1),
        y1: m.pt(r.y1),
    }
}

/// A `w` x `h` rectangle centred on `(cx, cy)`.
fn centred(cx: f32, cy: f32, w: f32, h: f32) -> Rect {
    chrome::rect(cx - w / 2.0, cy - h / 2.0, w, h)
}

/// Columns between `x0` and `x1` (floored, never negative).
fn cols_between(m: &Metrics, x0: f32, x1: f32) -> usize {
    ((x1 - x0) / m.cell_w).floor().max(0.0) as usize
}

/// The panel tone factor against the bar tone (`spec.paper`).
fn panel_k(scheme: Scheme) -> f32 {
    match scheme {
        Scheme::Paper => PANEL_PAPER_K,
        Scheme::Night => PANEL_NIGHT_K,
    }
}

/// The tile colour of a workspace name: stable for the same name.
fn tile_colour(name: &str) -> u32 {
    let h = name.bytes().fold(0x811C_9DC5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    TILE_COLOURS[h as usize % TILE_COLOURS.len()]
}

fn ink(spec: &SidebarSpec, alpha: f32) -> [f32; 4] {
    colour(spec.ink, 1.0, alpha)
}

/// Ink density of secondary text: full on paper (the hierarchy comes from position and size,
/// so the paper secondary text keeps 4.5:1 at the darkest lit point), 0.92 on night (FR-SB-6).
/// Full with Increase Contrast.
fn secondary_density(scheme: Scheme, increase_contrast: bool) -> f32 {
    if increase_contrast || scheme == Scheme::Paper {
        1.0
    } else {
        SECONDARY_DENSITY
    }
}

fn secondary(spec: &SidebarSpec) -> [f32; 4] {
    ink(spec, secondary_density(spec.scheme, spec.increase_contrast))
}

/// Adds the sidebar to `ch` (FR-SB-5, FR-SB-6). Every item is lit (D296).
pub fn sidebar(ch: &mut Chrome, m: &Metrics, spec: &SidebarSpec) {
    let bar = px(m, &spec.rect);
    chrome::fill(
        ch,
        bar,
        0.0,
        colour(spec.paper, panel_k(spec.scheme), 1.0),
        true,
    );
    // The separator on the sheet side: 2 pt of unlit ink, then a soft shadow on the sheet.
    let alpha = if spec.increase_contrast {
        SEPARATOR_ALPHA_CONTRAST
    } else {
        SEPARATOR_ALPHA
    };
    let sep = m.pt(SEPARATOR_PT).round().max(1.0);
    let sep_x = if spec.right { bar.x0 } else { bar.x1 - sep };
    chrome::fill(
        ch,
        chrome::rect(sep_x, bar.y0, sep, bar.h()),
        0.0,
        ink(spec, alpha),
        false,
    );
    let strip = m.pt(SHADOW_STRIP_PT);
    for (i, a) in SHADOW_ALPHAS.iter().enumerate() {
        let x = if spec.right {
            bar.x0 - (i + 1) as f32 * strip
        } else {
            bar.x1 + i as f32 * strip
        };
        chrome::fill(
            ch,
            chrome::rect(x, bar.y0, strip, bar.h()),
            0.0,
            [0.0, 0.0, 0.0, *a],
            false,
        );
    }
    match &spec.body {
        SidebarBody::Expanded {
            header,
            rows,
            hover,
        } => {
            header_row(ch, m, spec, header);
            // The rows scroll under the fixed header: clip them to the list area below it.
            let list = px(
                m,
                &Rect {
                    x0: spec.rect.x0,
                    y0: header.rect.y1,
                    x1: spec.rect.x1,
                    y1: spec.hosts.as_ref().map_or(spec.rect.y1, |h| h.rect.y0),
                },
            );
            ch.clip(Some(list));
            for (i, row) in rows.iter().enumerate() {
                list_row(ch, m, spec, row, *hover == Some(i));
            }
            ch.clip(None);
            if let Some(h) = &spec.hosts {
                hosts::draw(ch, m, spec, h);
            }
        }
        SidebarBody::Strip { cells } => {
            for cell in cells {
                strip_cell(ch, m, spec, cell);
            }
        }
    }
}

fn header_row(ch: &mut Chrome, m: &Metrics, spec: &SidebarSpec, header: &SidebarHeader) {
    let r = px(m, &header.rect);
    let plus = px(m, &header.plus);
    let x = r.x0 + m.pt(DIVIDER_PT + 2.0 * GAP_PT);
    let ty = (r.y0 + (r.h() - m.cell_h) / 2.0).round();
    let alpha = if spec.increase_contrast {
        1.0
    } else {
        HEADER_ALPHA
    };
    text(
        ch,
        x,
        ty,
        &header.title.to_uppercase(),
        ink(spec, alpha),
        true,
        Some(cols_between(m, x, plus.x0 - m.pt(GAP_PT))),
    );
    if let Some(pill) = &header.waiting {
        let b = px(m, &pill.rect);
        let (back, front) = if pill.any {
            (
                colour(mark_ink(spec.inks(), YELLOW), 1.0, 1.0),
                colour(spec.paper, 1.0, 1.0),
            )
        } else {
            (ink(spec, TINT_ALPHA), secondary(spec))
        };
        chrome::fill(ch, b, b.h() / 2.0, back, true);
        let w = pill.text.chars().count() as f32 * m.cell_w;
        let tx = b.x0 + (b.w() - w) / 2.0;
        text(ch, tx, ty, &pill.text, front, true, None);
    }
    // The `+` sits on a rounded tint, a button rather than a bare glyph.
    let side = plus.w().min(plus.h());
    chrome::fill(
        ch,
        centred(
            plus.x0 + plus.w() / 2.0,
            plus.y0 + plus.h() / 2.0,
            side,
            side,
        ),
        m.pt(TILE_RADIUS_PT),
        ink(spec, TINT_ALPHA),
        true,
    );
    text_centred(ch, m, &plus, "+", secondary(spec), true);
}

#[allow(
    clippy::too_many_lines,
    reason = "one row: pill, mark, label, right end, buttons"
)]
fn list_row(ch: &mut Chrome, m: &Metrics, spec: &SidebarSpec, row: &SidebarRow, hovered: bool) {
    let (hover_k, selected_k) = row_factors(spec.inks());
    let r = px(m, &row.rect);
    // The pill: the selected row always, the hover tint unless Increase Contrast is on. It is
    // inset from the row's indent and the right edge and rounded, as a macOS source list.
    let pill_k = if row.active {
        Some(selected_k)
    } else if hovered && !spec.increase_contrast {
        Some(hover_k)
    } else {
        None
    };
    let bg_k = pill_k.unwrap_or_else(|| panel_k(spec.scheme));
    let pill = Rect {
        x0: r.x0 + m.pt(row.indent + PILL_LEFT_PT),
        y0: r.y0 + m.pt(PILL_V_PT),
        x1: r.x1 - m.pt(PILL_RIGHT_PT),
        y1: r.y1 - m.pt(PILL_V_PT),
    };
    if row.divider {
        row_divider(ch, m, spec, &r);
    }
    if let Some(k) = pill_k {
        chrome::fill(
            ch,
            pill,
            m.pt(ROUND_PILL_PT),
            colour(spec.paper, k, 1.0),
            true,
        );
    }
    if row.glow > 0.0 {
        let (tint, alpha) = glow_tint(spec.inks());
        let warm = colour(tint, 1.0, alpha * row.glow.min(1.0));
        chrome::fill(ch, pill, m.pt(ROUND_PILL_PT), warm, true);
    }
    if row.active && spec.increase_contrast {
        outline(ch, &pill, ink(spec, 1.0));
    }
    if row.active {
        // The selected row's accent: a rounded ribbon-red bar inside the pill's left end (never
        // on hover), floored on night against the selected pill it sits on.
        let w = m.pt(ACCENT_PT);
        lit_shape(
            ch,
            Rect {
                x0: pill.x0 + m.pt(ACCENT_INSET_PT),
                y0: r.y0 + m.pt(ACCENT_V_PT),
                x1: pill.x0 + m.pt(ACCENT_INSET_PT) + w,
                y1: r.y1 - m.pt(ACCENT_V_PT),
            },
            w / 2.0,
            colour(mark_ink(spec.inks(), RED), 1.0, 1.0),
            mark_floor(spec, row_factors(spec.inks()).1),
        );
    }

    let cy = r.y0 + r.h() / 2.0;
    let slot_x = r.x0 + m.pt(row.indent);
    if let Some((draw, expanded)) = row.disclosure {
        triangle(ch, m, &px(m, &draw), expanded, ink(spec, 1.0));
    }
    let label_x = if let Some(letter) = row.tile {
        // A workspace row: the letter tile in its fixed colour, white letter, then the name.
        let tile = centred(
            slot_x + m.pt(DISCLOSURE_PT + TILE_PT / 2.0),
            cy,
            m.pt(TILE_PT),
            m.pt(TILE_PT),
        );
        chrome::fill(
            ch,
            tile,
            m.pt(TILE_RADIUS_PT),
            colour(tile_colour(&row.label), 1.0, 1.0),
            false,
        );
        let mut buf = [0_u8; 4];
        let white = colour(0xFF_FF_FF, 1.0, 1.0);
        text_centred(ch, m, &tile, letter.encode_utf8(&mut buf), white, false);
        slot_x + m.pt(DISCLOSURE_PT + TILE_PT + GAP_PT)
    } else {
        let mark_cx = slot_x + m.pt(DISCLOSURE_PT) + m.pt(MARK_SLOT_PT) / 2.0;
        status_dot(ch, m, spec, row.mark, row.unseen, mark_cx, cy, bg_k);
        slot_x + m.pt(LABEL_INDENT_PT)
    };

    let ty = (r.y0 + (r.h() - m.cell_h) / 2.0).round();
    // The buttons take the right end on hover; the texts sit to their left.
    let close = px(m, &row.close);
    let plus = row.plus.map(|p| px(m, &p));
    let right = if hovered {
        let left = plus.map_or(close.x0, |p| p.x0.min(close.x0));
        left - m.pt(GAP_PT)
    } else {
        pill.x1 - m.pt(CHIP_PAD_PT)
    };
    let right = right_items(ch, m, spec, row, hovered, right, label_x, &r, bg_k);
    // The selected label is bold, as the active tab label (D295); so is a waiting one, in amber.
    let waits = row.mark == Some(StatusMark::Waiting);
    ch.text(ChromeText {
        x: label_x,
        y: ty,
        text: row.label.clone(),
        colour: if waits && row.tile.is_none() {
            colour(mark_ink(spec.inks(), YELLOW), 1.0, 1.0)
        } else {
            ink(spec, 1.0)
        },
        lit: true,
        bold: row.active || row.current || row.tile.is_some() || waits,
        max_cols: Some(cols_between(m, label_x, right)),
    });

    if hovered {
        text_centred(ch, m, &close, "x", secondary(spec), true);
        if let Some(p) = plus {
            text_centred(ch, m, &p, "+", secondary(spec), true);
        }
    }
}

/// The items at a row's right end, right to left: the shortcut chip, or a workspace's tab
/// count (its status dot when collapsed), then the exit status or running time and the
/// secondary text. Returns the x where the label must end.
#[allow(
    clippy::too_many_arguments,
    reason = "the row, its place and its background"
)]
fn right_items(
    ch: &mut Chrome,
    m: &Metrics,
    spec: &SidebarSpec,
    row: &SidebarRow,
    hovered: bool,
    mut right: f32,
    label_x: f32,
    r: &Rect,
    bg_k: f32,
) -> f32 {
    let cy = r.y0 + r.h() / 2.0;
    let ty = (r.y0 + (r.h() - m.cell_h) / 2.0).round();
    if !hovered {
        if let Some(chip) = &row.chip {
            right = right_pill(ch, m, spec, chip, right, label_x, r, secondary(spec));
        } else if row.tile.is_some() {
            // A collapsed workspace shows its status instead of its count.
            if row.disclosure.is_some_and(|(_, expanded)| !expanded)
                && (row.mark.is_some() || row.unseen)
            {
                let cx = right - m.pt(DOT_PT) / 2.0;
                status_dot(ch, m, spec, row.mark, row.unseen, cx, cy, bg_k);
                right = cx - m.pt(DOT_PT) / 2.0 - m.pt(GAP_PT);
            } else if let Some(n) = row.count {
                let tint = ink(
                    spec,
                    if spec.increase_contrast {
                        1.0
                    } else {
                        HEADER_ALPHA
                    },
                );
                right = right_pill(ch, m, spec, &n.to_string(), right, label_x, r, tint);
            }
        }
    }
    if let Some(p) = &row.program {
        // The label says which session it is: the reason gives way first.
        let keep = row.label.chars().count().min(LABEL_KEEP_COLS) + 1;
        let avail = cols_between(m, label_x, right).saturating_sub(keep);
        let time = p.time.clone();
        let full = match (&p.reason, &time) {
            (Some(reason), Some(time)) => Some(format!("{reason} {time}")),
            (Some(one), None) | (None, Some(one)) => Some(one.clone()),
            (None, None) => None,
        };
        let fits = |s: &String| s.chars().count() <= avail;
        if let Some(s) = full.filter(fits).or_else(|| time.filter(fits)) {
            let col = if p.reason.is_some() {
                colour(mark_ink(spec.inks(), YELLOW), 1.0, 1.0)
            } else {
                secondary(spec)
            };
            right = right_text(ch, m, &s, right, label_x, ty, col);
        }
    } else if let Some(s) = &row.exit_text {
        right = right_text(ch, m, s, right, label_x, ty, secondary(spec));
    } else if let Some(s) = &row.elapsed {
        right = right_text(ch, m, s, right, label_x, ty, secondary(spec));
    }
    if let Some(s) = &row.secondary {
        right = right_text(ch, m, s, right, label_x, ty, secondary(spec));
    }
    right
}

/// A small rounded pill holding `s` (a tab count or a shortcut chip), right-aligned at `right`
/// on the row `r`. Returns the x where the next item to its left must end; draws nothing when
/// the label column would be overrun.
#[allow(
    clippy::too_many_arguments,
    reason = "one pill: text, place, row and colour"
)]
fn right_pill(
    ch: &mut Chrome,
    m: &Metrics,
    spec: &SidebarSpec,
    s: &str,
    right: f32,
    floor_x: f32,
    r: &Rect,
    col: [f32; 4],
) -> f32 {
    let n = s.chars().count() as f32;
    let w = n * m.cell_w + 2.0 * m.pt(CHIP_PAD_PT);
    let x0 = right - w;
    if x0 <= floor_x + m.cell_w {
        return right;
    }
    let box_ = Rect {
        x0,
        y0: r.y0 + m.pt(CHIP_V_PT),
        x1: right,
        y1: r.y1 - m.pt(CHIP_V_PT),
    };
    chrome::fill(ch, box_, box_.h() / 2.0, ink(spec, TINT_ALPHA), true);
    let ty = (r.y0 + (r.h() - m.cell_h) / 2.0).round();
    text(ch, x0 + m.pt(CHIP_PAD_PT), ty, s, col, true, None);
    x0 - m.pt(GAP_PT)
}

/// The status dot of a tab or pane row (after Warp's tab badges): a bell badge, a green dot with
/// a halo while running, red after a failure, blue for unseen output, else a hollow ring.
#[allow(
    clippy::too_many_arguments,
    reason = "the dot's state, place and background"
)]
fn status_dot(
    ch: &mut Chrome,
    m: &Metrics,
    spec: &SidebarSpec,
    mark: Option<StatusMark>,
    unseen: bool,
    cx: f32,
    cy: f32,
    bg_k: f32,
) {
    // The coloured dots are unlit: they keep their colour in the lamp's shadow, as the tiles.
    let d = m.pt(DOT_PT);
    let dot = |ch: &mut Chrome, index: usize| {
        chrome::fill(
            ch,
            centred(cx, cy, d, d),
            d / 2.0,
            colour(mark_ink(spec.inks(), index), 1.0, 1.0),
            false,
        );
    };
    match mark {
        Some(StatusMark::Bell) => status_mark(ch, m, spec, StatusMark::Bell, cx, cy, bg_k),
        Some(StatusMark::Running) => {
            let halo = m.pt(HALO_PT);
            chrome::fill(
                ch,
                centred(cx, cy, halo, halo),
                halo / 2.0,
                colour(mark_ink(spec.inks(), GREEN), 1.0, HALO_ALPHA),
                false,
            );
            dot(ch, GREEN);
        }
        Some(StatusMark::Failed(_)) => dot(ch, RED),
        Some(
            mark @ (StatusMark::Waiting
            | StatusMark::Working
            | StatusMark::Done
            | StatusMark::Error),
        ) => program_mark(ch, m, spec, mark, cx, cy),
        _ if unseen => dot(ch, BLUE),
        _ => {
            chrome::disc_lit(ch, cx, cy, d, ink(spec, IDLE_ALPHA));
            let inner = (d - 2.0 * m.pt(IDLE_WIDTH_PT)).max(1.0);
            chrome::disc_lit(ch, cx, cy, inner, colour(spec.paper, bg_k, 1.0));
        }
    }
}

/// The mark of a program's state centred on `(cx, cy)` (FR-SP-2): four shapes, so none is told by
/// its colour alone. Unlit, as the coloured dots.
fn program_mark(
    ch: &mut Chrome,
    m: &Metrics,
    spec: &SidebarSpec,
    mark: StatusMark,
    cx: f32,
    cy: f32,
) {
    let of = |index: usize, alpha: f32| colour(mark_ink(spec.inks(), index), 1.0, alpha);
    let disc = |ch: &mut Chrome, x: f32, y: f32, d: f32, col: [f32; 4]| {
        chrome::fill(ch, centred(x, y, d, d), d / 2.0, col, false);
    };
    match mark {
        StatusMark::Working => {
            // The brightest dot goes around clockwise with a fading tail behind it.
            let head = spec.step.unwrap_or(0) % SPIN_DOTS;
            for i in 0..SPIN_DOTS {
                let age = (head + SPIN_DOTS - i) % SPIN_DOTS;
                let fade = age as f32 / (SPIN_DOTS - 1) as f32;
                let a = i as f32 / SPIN_DOTS as f32 * std::f32::consts::TAU;
                let r = m.pt(SPIN_RADIUS_PT);
                disc(
                    ch,
                    cx + r * a.sin(),
                    cy - r * a.cos(),
                    m.pt(SPIN_DOT_PT),
                    of(BLUE, 1.0 - fade * (1.0 - SPIN_TAIL_ALPHA)),
                );
            }
        }
        StatusMark::Waiting => {
            if let Some(step) = spec.step {
                let half = PULSE_STEPS / 2;
                let up = (step % PULSE_STEPS).abs_diff(half);
                let alpha = PULSE_ALPHA * (1.0 - up as f32 / half as f32);
                disc(ch, cx, cy, m.pt(WAIT_HALO_PT), of(YELLOW, alpha));
            }
            let d = m.pt(WAIT_PT);
            disc(ch, cx, cy, d, of(YELLOW, 1.0));
            // The `!` is drawn, not typed: a grid glyph is larger than the badge.
            let w = m.pt(WAIT_BAR_PT);
            let paper = colour(spec.paper, 1.0, 1.0);
            let bar = chrome::rect(cx - w / 2.0, cy - d * 0.29, w, d * 0.34);
            chrome::fill(ch, bar, w / 2.0, paper, false);
            disc(ch, cx, cy + d * 0.25, w, paper);
        }
        StatusMark::Done => {
            let d = m.pt(CHECK_PT);
            for leg in CHECK.windows(2) {
                let ((x0, y0), (x1, y1)) = (leg[0], leg[1]);
                let n = ((x1 - x0).hypot(y1 - y0) / (CHECK_PT * 0.3)).ceil();
                for i in 0..=n as usize {
                    let t = i as f32 / n;
                    let x = cx + m.pt(x0 + (x1 - x0) * t);
                    let y = cy + m.pt(y0 + (y1 - y0) * t);
                    disc(ch, x, y, d, of(GREEN, 1.0));
                }
            }
        }
        StatusMark::Error => {
            let d = m.pt(ERROR_PT);
            let r = centred(cx, cy, d, d);
            chrome::fill(ch, r, m.pt(SQUARE_RADIUS_PT), of(RED, 1.0), false);
        }
        StatusMark::Bell | StatusMark::Running | StatusMark::Failed(_) | StatusMark::Ok => {}
    }
}

/// The group separator above a row (a workspace after the first): 2 pt of unlit ink across the
/// full sidebar width.
fn row_divider(ch: &mut Chrome, m: &Metrics, spec: &SidebarSpec, r: &Rect) {
    let alpha = if spec.increase_contrast {
        DIVIDER_ALPHA_CONTRAST
    } else {
        DIVIDER_ALPHA
    };
    let h = m.pt(DIVIDER_PT).round().max(1.0);
    chrome::fill(
        ch,
        chrome::rect(r.x0, r.y0, r.w(), h),
        0.0,
        ink(spec, alpha),
        false,
    );
}

/// Right-aligned text ending at `right`, clipped to the columns after `floor_x`. Returns the
/// x where the next item to its left must end.
fn right_text(
    ch: &mut Chrome,
    m: &Metrics,
    s: &str,
    right: f32,
    floor_x: f32,
    ty: f32,
    col: [f32; 4],
) -> f32 {
    let avail = cols_between(m, floor_x, right);
    let n = s.chars().count().min(avail);
    if n == 0 {
        return right;
    }
    let x = right - n as f32 * m.cell_w;
    text(ch, x, ty, s, col, true, Some(avail));
    x - m.pt(GAP_PT)
}

/// A 1 px outline of `r` (Increase Contrast, selected row).
fn outline(ch: &mut Chrome, r: &Rect, col: [f32; 4]) {
    let t = 1.0;
    chrome::fill(ch, chrome::rect(r.x0, r.y0, r.w(), t), 0.0, col, true);
    chrome::fill(ch, chrome::rect(r.x0, r.y1 - t, r.w(), t), 0.0, col, true);
    chrome::fill(ch, chrome::rect(r.x0, r.y0, t, r.h()), 0.0, col, true);
    chrome::fill(ch, chrome::rect(r.x1 - t, r.y0, t, r.h()), 0.0, col, true);
}

/// The disclosure triangle in `b`: pointing right when collapsed, down when expanded. Built
/// from 1 px strips, since the chrome layer has no path primitive.
fn triangle(ch: &mut Chrome, m: &Metrics, b: &Rect, expanded: bool, col: [f32; 4]) {
    let cx = b.x0 + b.w() / 2.0;
    let cy = b.y0 + b.h() / 2.0;
    let half = m.pt(TRIANGLE_PT) / 2.0;
    let span = half * 2.0;
    let n = span.ceil().max(1.0) as usize;
    let step = span / n as f32;
    for i in 0..n {
        let t = (i as f32 + 0.5) / n as f32;
        let across = span * (1.0 - t);
        let along = cy - half + i as f32 * step;
        let strip = if expanded {
            chrome::rect(cx - across / 2.0, along, across, step)
        } else {
            chrome::rect(cx - half + i as f32 * step, cy - across / 2.0, step, across)
        };
        chrome::fill(ch, strip, 0.0, col, true);
    }
}

/// Contrast that status marks and the accent bar keep against the lit background (FR-SB-6).
/// Strip cell layout, in points: the letter's top inset and the gap between the letter and
/// the mark below it. A marked cell needs `STRIP_TOP_PT + cell_h + STRIP_GAP_PT + BADGE_PT`
/// (about 32 pt at the default font).
const STRIP_TOP_PT: f32 = 2.0;
const STRIP_GAP_PT: f32 = 2.0;

/// Light floor of a status mark or the accent bar: night only (the paper marks keep the
/// lamp's falloff, D296). `bg_k` is the pill factor of the background behind the element.
fn mark_floor(spec: &SidebarSpec, bg_k: f32) -> Option<ContrastFloor> {
    mark_floor_at(spec, bg_k, crate::chrome::MARK_FLOOR_RATIO)
}

/// `mark_floor` for a given ratio.
fn mark_floor_at(spec: &SidebarSpec, bg_k: f32, ratio: f32) -> Option<ContrastFloor> {
    if spec.scheme != Scheme::Night {
        return None;
    }
    let c = colour(spec.paper, bg_k, 1.0);
    Some(ContrastFloor {
        bg_luminance: luminance([c[0], c[1], c[2]]),
        ratio,
    })
}

/// A lit rectangle or disc with an optional light floor.
fn lit_shape(ch: &mut Chrome, r: Rect, radius: f32, col: [f32; 4], floor: Option<ContrastFloor>) {
    match floor {
        Some(f) => chrome::fill_floored(ch, r, radius, col, f),
        None => chrome::fill(ch, r, radius, col, true),
    }
}

/// A lit disc centred on `(cx, cy)` with an optional light floor.
fn disc_shape(
    ch: &mut Chrome,
    cx: f32,
    cy: f32,
    d: f32,
    col: [f32; 4],
    floor: Option<ContrastFloor>,
) {
    lit_shape(ch, centred(cx, cy, d, d), d / 2.0, col, floor);
}

/// A status mark centred on `(cx, cy)` (FR-SB-7). The ring is two discs: the blue disc and
/// the row's background tone inside it, so it matches the pill under the row.
fn status_mark(
    ch: &mut Chrome,
    m: &Metrics,
    spec: &SidebarSpec,
    mark: StatusMark,
    cx: f32,
    cy: f32,
    bg_k: f32,
) {
    let paper = colour(spec.paper, 1.0, 1.0);
    let floor = mark_floor(spec, bg_k);
    match mark {
        StatusMark::Bell => {
            let d = m.pt(BADGE_PT);
            disc_shape(
                ch,
                cx,
                cy,
                d,
                colour(mark_ink(spec.inks(), YELLOW), 1.0, 1.0),
                mark_floor_at(spec, bg_k, crate::chrome::BADGE_FLOOR_RATIO),
            );
            text_centred(ch, m, &centred(cx, cy, d, d), "!", paper, true);
        }
        StatusMark::Running => {
            let d = m.pt(RING_PT);
            disc_shape(
                ch,
                cx,
                cy,
                d,
                colour(mark_ink(spec.inks(), BLUE), 1.0, 1.0),
                floor,
            );
            let inner = m.pt(RING_PT - 2.0 * RING_WIDTH_PT);
            chrome::disc_lit(ch, cx, cy, inner, colour(spec.paper, bg_k, 1.0));
        }
        StatusMark::Failed(_) => {
            let d = m.pt(SQUARE_PT);
            lit_shape(
                ch,
                centred(cx, cy, d, d),
                m.pt(SQUARE_RADIUS_PT),
                colour(mark_ink(spec.inks(), RED), 1.0, 1.0),
                floor,
            );
        }
        StatusMark::Ok => {
            disc_shape(
                ch,
                cx,
                cy,
                m.pt(OK_DOT_PT),
                colour(mark_ink(spec.inks(), GREEN), 1.0, 1.0),
                floor,
            );
        }
        StatusMark::Waiting | StatusMark::Working | StatusMark::Done | StatusMark::Error => {
            program_mark(ch, m, spec, mark, cx, cy);
        }
    }
}

fn strip_cell(ch: &mut Chrome, m: &Metrics, spec: &SidebarSpec, cell: &SidebarCell) {
    let r = px(m, &cell.rect);
    let bg_k = if cell.active {
        row_factors(spec.inks()).1
    } else {
        1.0
    };
    if cell.active {
        chrome::fill(
            ch,
            r,
            m.pt(PILL_RADIUS_PT),
            colour(spec.paper, bg_k, 1.0),
            true,
        );
    }
    let mut buf = [0_u8; 4];
    let letter = cell.letter.encode_utf8(&mut buf);
    let x = (r.x0 + (r.w() - m.cell_w) / 2.0).round();
    // The letter sits at the top of the cell and the mark below it, centred, with a gap: the
    // two never overlap.
    let letter_top = (r.y0 + m.pt(STRIP_TOP_PT)).round();
    text(ch, x, letter_top, letter, ink(spec, 1.0), true, Some(1));
    if let Some(mark) = cell.mark {
        let mark_top = letter_top + m.cell_h + m.pt(STRIP_GAP_PT);
        let cx = r.x0 + r.w() / 2.0;
        let cy = mark_top + m.pt(BADGE_PT) / 2.0;
        status_mark(ch, m, spec, mark, cx, cy, bg_k);
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp, reason = "exact device-pixel values in tests")]
mod tests {
    use super::*;
    use crate::chrome::floor_light;
    use crate::model::color::Rgb;
    use crate::model::color::{contrast, luminance};
    use crate::model::geometry::Geometry;
    use crate::model::lamp::{LampField, LampPose, LightState};
    use crate::model::look::{Look, Scheme};
    use crate::model::palette::{INK_PALETTE, NIGHT_INK_PALETTE};
    use crate::window::{ChromeItem, ChromeRect, ChromeText};

    /// Scale 2 px per point, 9 x 19 pt cells.
    const M: Metrics = Metrics {
        scale: 2.0,
        cell_w: 18.0,
        cell_h: 38.0,
    };
    /// The lamp paper and the label ink of the tab bar (FR-SB-6).
    const LAMP_PAPER: u32 = 0xEA_DB_D0;
    const DAYLIGHT_PAPER: u32 = 0xEF_E6_D6;
    const INK: u32 = 0x1A_12_10;
    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect { x0, y0, x1, y1 }
    }

    fn row(label: &str, y0: f32, active: bool) -> SidebarRow {
        SidebarRow {
            rect: r(0.0, y0, 220.0, y0 + 25.0),
            indent: 0.0,
            disclosure: None,
            label: label.to_owned(),
            secondary: None,
            plus: None,
            close: r(190.0, y0 + 3.0, 208.0, y0 + 21.0),
            mark: None,
            unseen: false,
            elapsed: None,
            exit_text: None,
            program: None,
            active,
            current: false,
            divider: false,
            tile: None,
            count: None,
            chip: None,
            glow: 0.0,
        }
    }

    fn spec(scheme: Scheme, body: SidebarBody) -> SidebarSpec {
        SidebarSpec {
            scheme,
            paper: LAMP_PAPER,
            ink: INK,
            increase_contrast: false,
            rect: r(0.0, 0.0, 220.0, 600.0),
            right: false,
            step: None,
            ready: None,
            body,
            hosts: None,
        }
    }

    fn expanded(rows: Vec<SidebarRow>, hover: Option<usize>) -> SidebarBody {
        SidebarBody::Expanded {
            header: SidebarHeader {
                rect: r(0.0, 0.0, 220.0, 25.0),
                title: "Workspaces".to_owned(),
                plus: r(190.0, 3.0, 208.0, 21.0),
                waiting: None,
            },
            rows,
            hover,
        }
    }

    fn draw(s: &SidebarSpec) -> Chrome {
        let mut ch = Chrome::new();
        sidebar(&mut ch, &M, s);
        ch
    }

    fn rects(ch: &Chrome) -> Vec<&ChromeRect> {
        ch.items
            .iter()
            .filter_map(|i| match i {
                ChromeItem::Rect(r) => Some(r),
                _ => None,
            })
            .collect()
    }

    fn texts(ch: &Chrome) -> Vec<&ChromeText> {
        ch.items
            .iter()
            .filter_map(|i| match i {
                ChromeItem::Text(t) => Some(t),
                _ => None,
            })
            .collect()
    }

    fn same(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    /// Every item is lit (D296) except the rules and the shadow at the sheet side, which are
    /// unlit so they read on any theme (sidebar v2).
    #[test]
    fn every_item_is_lit_d296() {
        let mut marked = row("api", 25.0, false);
        marked.mark = Some(StatusMark::Running);
        marked.unseen = true;
        marked.elapsed = Some("0:12".to_owned());
        let mut failed = row("web", 50.0, true);
        failed.mark = Some(StatusMark::Failed(1));
        failed.exit_text = Some("1".to_owned());
        let cells = vec![SidebarCell {
            rect: r(0.0, 0.0, 40.0, 40.0),
            letter: 'a',
            mark: Some(StatusMark::Bell),
            active: true,
        }];
        for body in [
            expanded(vec![marked.clone(), failed.clone()], Some(0)),
            SidebarBody::Strip { cells },
        ] {
            let ch = draw(&spec(Scheme::Paper, body));
            let dots: Vec<[f32; 4]> = [RED, GREEN, BLUE]
                .iter()
                .map(|&i| colour(INK_PALETTE[i], 1.0, 1.0))
                .collect();
            assert!(
                rects(&ch)
                    .iter()
                    .filter(|r| !r.lit)
                    .all(|r| r.rect.x0 >= 440.0 - M.pt(SEPARATOR_PT)
                        || r.rect.w() >= M.pt(HALO_PT) - 0.01
                        || dots.iter().any(|c| same(*c, r.colour)))
            );
            assert!(texts(&ch).iter().all(|t| t.lit));
        }
    }

    #[test]
    fn selected_row_is_a_lifted_pill_at_the_tab_bar_factor() {
        let s = spec(Scheme::Paper, expanded(vec![row("zsh", 40.0, true)], None));
        let ch = draw(&s);
        let rs = rects(&ch);
        // The panel a shade darker than the bar tone, then the pill of the row: inset 4 pt from
        // the indent, 6 pt from the right and 1 pt from the row's top and bottom.
        assert_eq!(rs[0].rect, chrome::rect(0.0, 0.0, 440.0, 1200.0));
        assert!(same(rs[0].colour, colour(LAMP_PAPER, PANEL_PAPER_K, 1.0)));
        let pill = rs
            .iter()
            .find(|r| r.rect.y0 == 82.0)
            .expect("selected pill");
        assert_eq!(pill.rect, chrome::rect(8.0, 82.0, 420.0, 46.0));
        assert_eq!(pill.radius, M.pt(ROUND_PILL_PT));
        assert!(same(
            pill.colour,
            colour(LAMP_PAPER, SELECTED_PAPER_FACTOR, 1.0)
        ));
    }

    #[test]
    fn hover_tint_and_close_button_appear_only_on_hover() {
        let rows = vec![row("a", 25.0, false), row("b", 50.0, false)];
        let off = draw(&spec(Scheme::Paper, expanded(rows.clone(), None)));
        assert!(!texts(&off).iter().any(|t| t.text == "x"));
        let on = draw(&spec(Scheme::Paper, expanded(rows.clone(), Some(1))));
        assert_eq!(texts(&on).iter().filter(|t| t.text == "x").count(), 1);
        // The hover pill is the tab bar's hover factor 0.88.
        assert!(
            rects(&on)
                .iter()
                .any(|r| same(r.colour, colour(LAMP_PAPER, 0.88, 1.0)))
        );
        // Increase Contrast: no hover tint, the close button still shows.
        let mut ic = spec(Scheme::Paper, expanded(rows, Some(1)));
        ic.increase_contrast = true;
        let ch = draw(&ic);
        assert!(
            !rects(&ch)
                .iter()
                .any(|r| same(r.colour, colour(LAMP_PAPER, 0.88, 1.0)))
        );
        assert!(texts(&ch).iter().any(|t| t.text == "x"));
    }

    #[test]
    fn label_sits_after_the_indent_columns_and_failed_exit_is_right_aligned() {
        let mut failed = row("web", 25.0, false);
        failed.mark = Some(StatusMark::Failed(127));
        failed.exit_text = Some("127".to_owned());
        failed.unseen = true;
        failed.secondary = Some("api".to_owned());
        let ch = draw(&spec(Scheme::Paper, expanded(vec![failed], None)));
        let ts = texts(&ch);
        let label = ts.iter().find(|t| t.text == "web").expect("label");
        // Disclosure 16 pt + mark 9 pt + gap 6 pt = 31 pt = 62 px.
        assert_eq!(label.x, 62.0);
        let exit = ts.iter().find(|t| t.text == "127").expect("exit");
        // The pill's right inset 6 pt plus the 4 pt padding: the text ends at 440 - 20 px.
        assert_eq!(exit.x, 420.0 - 3.0 * M.cell_w);
        assert!(label.max_cols.unwrap() > 0);
        // The status dot on the left is red: a failure outranks unseen output.
        let red = colour(INK_PALETTE[RED], 1.0, 1.0);
        let dot = rects(&ch)
            .into_iter()
            .find(|r| same(r.colour, red) && r.rect.w() == M.pt(DOT_PT))
            .expect("red dot");
        assert!(dot.rect.x1 < label.x);
    }

    #[test]
    fn running_dot_is_green_with_a_halo_and_idle_is_a_hollow_ring() {
        let mut running = row("api", 25.0, true);
        running.mark = Some(StatusMark::Running);
        let idle = row("web", 50.0, false);
        let mut fresh = row("doc", 75.0, false);
        fresh.unseen = true;
        let ch = draw(&spec(
            Scheme::Paper,
            expanded(vec![running, idle, fresh], None),
        ));
        let rs = rects(&ch);
        let green = colour(INK_PALETTE[GREEN], 1.0, 1.0);
        let dot = rs.iter().find(|r| same(r.colour, green)).expect("dot");
        assert_eq!(dot.rect.w(), M.pt(DOT_PT));
        let halo = colour(INK_PALETTE[GREEN], 1.0, HALO_ALPHA);
        assert!(
            rs.iter()
                .any(|r| same(r.colour, halo) && r.rect.w() == M.pt(HALO_PT))
        );
        // Idle: an ink ring with the panel tone inside it.
        let ring = colour(INK, 1.0, IDLE_ALPHA);
        assert!(
            rs.iter()
                .any(|r| same(r.colour, ring) && r.rect.w() == M.pt(DOT_PT))
        );
        let hole = colour(LAMP_PAPER, PANEL_PAPER_K, 1.0);
        assert!(
            rs.iter()
                .any(|r| same(r.colour, hole) && r.rect.w() == M.pt(4.0))
        );
        // Unseen output: a blue dot.
        let blue = colour(INK_PALETTE[BLUE], 1.0, 1.0);
        assert!(
            rs.iter()
                .any(|r| same(r.colour, blue) && r.rect.w() == M.pt(DOT_PT))
        );
    }

    const PROGRAM: [StatusMark; 4] = [
        StatusMark::Working,
        StatusMark::Waiting,
        StatusMark::Done,
        StatusMark::Error,
    ];

    /// The rectangles of a mark: place and size, not the colour.
    fn shape(scheme: Scheme, mark: Option<StatusMark>, step: Option<u32>) -> Vec<ChromeRect> {
        let mut marked = row("api", 25.0, false);
        marked.mark = mark;
        let mut s = spec(scheme, expanded(vec![marked], None));
        s.step = step;
        // The mark's slot: before the label at 62 px, below the header.
        rects(&draw(&s))
            .into_iter()
            .filter(|r| r.rect.x1 <= 62.0 && r.rect.y0 >= 50.0)
            .copied()
            .collect()
    }

    /// FR-SP-2: the four marks and the idle ring differ by shape, not by colour alone.
    #[test]
    fn every_program_state_has_its_own_shape() {
        let bare = |m| -> Vec<(Rect, f32)> {
            shape(Scheme::Paper, m, None)
                .iter()
                .map(|r| (r.rect, r.radius))
                .collect()
        };
        let mut seen = vec![bare(None), bare(Some(StatusMark::Running))];
        for mark in PROGRAM {
            let s = bare(Some(mark));
            assert!(!s.is_empty(), "{mark:?} draws something");
            assert!(!seen.contains(&s), "{mark:?} looks like another mark");
            seen.push(s);
        }
    }

    /// FR-SP-6: a step changes the working and waiting marks only.
    #[test]
    fn only_working_and_waiting_marks_move() {
        for mark in PROGRAM.into_iter().chain([StatusMark::Running]) {
            let at = |step| shape(Scheme::Night, Some(mark), Some(step));
            let moves = matches!(mark, StatusMark::Working | StatusMark::Waiting);
            assert_eq!(at(1) != at(2), moves, "{mark:?}");
        }
        // One turn of the ring and one pulse end where they began.
        let at = |mark, step| shape(Scheme::Night, Some(mark), Some(step));
        assert_eq!(
            at(StatusMark::Working, 3),
            at(StatusMark::Working, 3 + SPIN_DOTS)
        );
        assert_eq!(
            at(StatusMark::Waiting, 3),
            at(StatusMark::Waiting, 3 + PULSE_STEPS)
        );
    }

    /// FR-SP-7: the reason gives way to the label, then the time stays.
    #[test]
    fn the_reason_gives_way_to_a_long_label() {
        let shown = |label: &str, width: f32| {
            let mut w = row(label, 25.0, false);
            w.rect.x1 = width;
            w.mark = Some(StatusMark::Waiting);
            w.program = Some(SidebarProgram {
                reason: Some("permission".to_owned()),
                time: Some("3m".to_owned()),
            });
            let ch = draw(&spec(Scheme::Paper, expanded(vec![w], None)));
            let ts = texts(&ch);
            let name = ts.iter().find(|t| t.text == label).expect("label");
            assert!(name.bold && same(name.colour, colour(INK_PALETTE[YELLOW], 1.0, 1.0)));
            assert!(name.max_cols.unwrap() >= label.chars().count().min(LABEL_KEEP_COLS));
            ts.iter()
                .map(|t| t.text.clone())
                .find(|t| t.ends_with("3m"))
        };
        assert_eq!(shown("api", 220.0).as_deref(), Some("permission 3m"));
        assert_eq!(shown("fix the parser", 220.0).as_deref(), Some("3m"));
        assert_eq!(
            shown("fix the parser", 300.0).as_deref(),
            Some("permission 3m")
        );
    }

    /// The amber label reads on every background a row can have, in both schemes.
    #[test]
    fn the_waiting_label_keeps_its_contrast() {
        let mut looks = vec![
            (Inks::from(Scheme::Paper), LAMP_PAPER),
            (Inks::from(Scheme::Paper), DAYLIGHT_PAPER),
            (Inks::from(Scheme::Night), 0x1E_1A_18),
        ];
        looks.extend(crate::model::ready::READY.iter().map(|t| {
            let (scheme, ready) = (t.scheme, Some(t));
            (Inks { scheme, ready }, t.paper)
        }));
        for (inks, paper) in looks {
            let scheme = inks.scheme;
            let amber = luminance_of(colour(mark_ink(inks, YELLOW), 1.0, 1.0));
            for k in [panel_k(scheme), row_factors(inks).0, row_factors(inks).1] {
                let plain = luminance_of(colour(paper, k, 1.0));
                // Also under the light of the pointing lamp.
                let (tint, alpha) = glow_tint(inks);
                let warm = luminance_of(colour(tint, 1.0, 1.0));
                for back in [plain, plain + (warm - plain) * alpha] {
                    let (hi, lo) = (amber.max(back), amber.min(back));
                    let ratio = (hi + 0.05) / (lo + 0.05);
                    let name = inks.ready.map_or("", |t| t.name);
                    assert!(
                        ratio >= 4.5,
                        "{name} {scheme:?} {paper:06x} x{k}: {ratio:.2}"
                    );
                }
            }
        }
    }

    fn luminance_of(c: [f32; 4]) -> f32 {
        luminance([c[0], c[1], c[2]])
    }

    #[test]
    fn the_header_pill_is_amber_only_when_someone_waits() {
        let amber = colour(INK_PALETTE[YELLOW], 1.0, 1.0);
        for any in [true, false] {
            let mut s = spec(Scheme::Paper, expanded(Vec::new(), None));
            if let SidebarBody::Expanded { header, .. } = &mut s.body {
                header.waiting = Some(SidebarPill {
                    rect: r(107.0, 3.0, 196.0, 22.0),
                    text: "2 waiting".to_owned(),
                    any,
                });
            }
            let ch = draw(&s);
            assert_eq!(rects(&ch).iter().any(|r| same(r.colour, amber)), any);
            assert!(texts(&ch).iter().any(|t| t.text == "2 waiting"));
        }
    }

    #[test]
    fn workspace_row_has_a_letter_tile_a_bold_name_and_a_tab_count() {
        let mut ws = row("work", 25.0, false);
        ws.tile = Some('W');
        ws.count = Some(3);
        ws.disclosure = Some((r(0.0, 29.0, 16.0, 46.0), true));
        let ch = draw(&spec(Scheme::Paper, expanded(vec![ws.clone()], None)));
        let tile = rects(&ch)
            .into_iter()
            .find(|r| same(r.colour, colour(tile_colour("work"), 1.0, 1.0)))
            .expect("tile");
        assert_eq!(tile.rect.w(), M.pt(TILE_PT));
        assert!(!tile.lit, "the tile keeps its colour in the dark");
        let ts = texts(&ch);
        let letter = ts.iter().find(|t| t.text == "W").expect("letter");
        assert!(same(letter.colour, colour(0xFF_FF_FF, 1.0, 1.0)));
        let name = ts.iter().find(|t| t.text == "work").expect("name");
        assert!(name.bold);
        assert!(name.x >= tile.rect.x1);
        assert!(ts.iter().any(|t| t.text == "3"), "the tab count");
        // Collapsed with a running tab: the status dot replaces the count.
        ws.disclosure = Some((r(0.0, 29.0, 16.0, 46.0), false));
        ws.mark = Some(StatusMark::Running);
        let ch = draw(&spec(Scheme::Paper, expanded(vec![ws], None)));
        assert!(!texts(&ch).iter().any(|t| t.text == "3"));
        let green = colour(INK_PALETTE[GREEN], 1.0, 1.0);
        assert!(rects(&ch).iter().any(|r| same(r.colour, green)));
    }

    #[test]
    fn shortcut_chip_sits_at_the_right_end_and_hides_on_hover() {
        let mut tab = row("api", 25.0, false);
        tab.chip = Some("\u{2318}1".to_owned());
        let ch = draw(&spec(Scheme::Paper, expanded(vec![tab.clone()], None)));
        let chip = texts(&ch)
            .into_iter()
            .find(|t| t.text == "\u{2318}1")
            .expect("chip");
        let label = texts(&ch)
            .into_iter()
            .find(|t| t.text == "api")
            .expect("label");
        assert!(chip.x > label.x);
        let hover = draw(&spec(Scheme::Paper, expanded(vec![tab], Some(0))));
        assert!(!texts(&hover).iter().any(|t| t.text == "\u{2318}1"));
    }

    #[test]
    fn tile_colour_is_stable_and_from_the_set() {
        assert_eq!(tile_colour("work"), tile_colour("work"));
        assert!(TILE_COLOURS.contains(&tile_colour("inkterm")));
        let distinct: std::collections::HashSet<u32> = ["a", "b", "c", "d", "e", "f", "g", "h"]
            .iter()
            .map(|n| tile_colour(n))
            .collect();
        assert!(distinct.len() >= 3, "names spread over the colours");
    }

    #[test]
    fn bell_badge_carries_an_exclamation_mark_in_the_paper_tone() {
        let mut bell = row("api", 25.0, false);
        bell.mark = Some(StatusMark::Bell);
        let ch = draw(&spec(Scheme::Paper, expanded(vec![bell], None)));
        let ex = texts(&ch).into_iter().find(|t| t.text == "!").expect("!");
        assert!(same(ex.colour, colour(LAMP_PAPER, 1.0, 1.0)));
        assert!(
            rects(&ch)
                .iter()
                .any(|r| same(r.colour, colour(INK_PALETTE[YELLOW], 1.0, 1.0)))
        );
    }

    #[test]
    fn night_uses_the_night_palette_and_night_factors() {
        let mut ok = row("api", 25.0, true);
        ok.mark = Some(StatusMark::Running);
        let mut s = spec(Scheme::Night, expanded(vec![ok], None));
        s.paper = crate::model::look::NIGHT_PAPER;
        s.ink = crate::model::look::NIGHT_INK;
        let ch = draw(&s);
        let green = colour(NIGHT_INK_PALETTE[GREEN + 8], 1.0, 1.0);
        assert!(rects(&ch).iter().any(|r| same(r.colour, green)));
        assert!(
            rects(&ch)
                .iter()
                .any(|r| same(r.colour, colour(s.paper, 2.0, 1.0)))
        );
    }

    #[test]
    fn disclosure_triangle_is_drawn_from_strips_and_points_down_when_expanded() {
        let mut parent = row("ws", 25.0, false);
        parent.disclosure = Some((r(0.0, 29.0, 16.0, 46.0), true));
        let down = draw(&spec(Scheme::Paper, expanded(vec![parent.clone()], None)));
        parent.disclosure = Some((r(0.0, 29.0, 16.0, 46.0), false));
        let right = draw(&spec(Scheme::Paper, expanded(vec![parent], None)));
        // Strips are 1 device px thick in the direction of the apex, 16 of them.
        let strips = |ch: &Chrome| {
            rects(ch)
                .iter()
                .filter(|r| r.rect.w() <= 2.0 || r.rect.h() <= 2.0)
                .count()
        };
        assert!(strips(&down) >= 16 && strips(&right) >= 16);
        let wide = |ch: &Chrome| rects(ch).iter().filter(|r| r.rect.h() <= 1.5).count();
        // Expanded strips are wide rows at the top, collapsed ones are tall columns.
        assert!(wide(&down) > wide(&right));
    }

    #[test]
    fn strip_draws_each_letter_with_its_mark_below() {
        let cells = vec![
            SidebarCell {
                rect: r(0.0, 0.0, 40.0, 40.0),
                letter: 'a',
                mark: Some(StatusMark::Ok),
                active: false,
            },
            SidebarCell {
                rect: r(0.0, 40.0, 40.0, 80.0),
                letter: '2',
                mark: None,
                active: true,
            },
        ];
        let ch = draw(&spec(Scheme::Paper, SidebarBody::Strip { cells }));
        let ts = texts(&ch);
        let a = ts.iter().find(|t| t.text == "a").expect("letter a");
        let ok = rects(&ch)
            .into_iter()
            .find(|r| same(r.colour, colour(INK_PALETTE[GREEN], 1.0, 1.0)))
            .expect("ok dot");
        assert!(ok.rect.y0 > a.y);
        assert!(ts.iter().any(|t| t.text == "2"));
        // No header, no separator-free strip: the bar, the separator, the active pill.
        assert!(
            rects(&ch)
                .iter()
                .any(|r| same(r.colour, colour(LAMP_PAPER, SELECTED_PAPER_FACTOR, 1.0)))
        );
    }

    #[test]
    fn rows_are_clipped_below_the_header_so_a_half_row_never_covers_it() {
        // A row whose top sits 10 pt into the list: its pill starts above the header's bottom.
        let half = row("api", 10.0, true);
        let ch = draw(&spec(Scheme::Paper, expanded(vec![half], None)));
        let items = &ch.items;
        let clip_at = items
            .iter()
            .position(|i| matches!(i, ChromeItem::Clip(Some(_))))
            .expect("list clip");
        let ChromeItem::Clip(Some(clip)) = items[clip_at] else {
            unreachable!()
        };
        // The header title is drawn before the clip opens.
        let title_at = items
            .iter()
            .position(|i| matches!(i, ChromeItem::Text(t) if t.text == "WORKSPACES"))
            .expect("title");
        assert!(title_at < clip_at);
        // The clip starts at the header's bottom edge: 25 pt = 50 px.
        assert_eq!(clip.y0, 25.0 * M.scale);
        // The straddling pill starts above the clip edge (it would overdraw the header).
        let pill = rects(&ch)
            .into_iter()
            .find(|r| r.rect.h() == 46.0)
            .expect("pill");
        assert!(pill.rect.y0 < clip.y0);
        // The clip scope closes after the rows.
        assert!(matches!(items.last(), Some(ChromeItem::Clip(None))));
    }

    #[test]
    fn expanded_sidebar_draws_the_separator_on_the_sheet_side() {
        let ch = draw(&spec(Scheme::Paper, expanded(vec![], None)));
        // 2 pt of unlit ink at the sidebar's right edge, then the shadow on the sheet.
        let sep = rects(&ch)[1];
        assert_eq!(sep.rect.x0, 436.0);
        assert_eq!(sep.rect.w(), 4.0);
        assert!(!sep.lit);
        assert!(same(sep.colour, colour(INK, 1.0, SEPARATOR_ALPHA)));
        let shadow = rects(&ch)[2];
        assert_eq!(shadow.rect.x0, 440.0);
        assert!(same(shadow.colour, [0.0, 0.0, 0.0, SHADOW_ALPHAS[0]]));
    }

    /// D460: at the right side the rule is at the sidebar's left edge and the shadow falls left.
    #[test]
    fn a_sidebar_at_the_right_side_has_its_separator_at_the_left() {
        let mut s = spec(Scheme::Paper, expanded(vec![], None));
        s.right = true;
        s.rect = r(500.0, 0.0, 720.0, 600.0);
        let ch = draw(&s);
        let sep = rects(&ch)[1];
        assert_eq!((sep.rect.x0, sep.rect.x1), (1000.0, 1004.0));
        let shadows: Vec<Rect> = (0..SHADOW_ALPHAS.len())
            .map(|i| rects(&ch)[2 + i].rect)
            .collect();
        assert_eq!(shadows[0].x1, 1000.0, "the darkest strip is at the rule");
        assert!(shadows.windows(2).all(|w| w[1].x1 == w[0].x0));
    }

    #[test]
    fn increase_contrast_outlines_the_selected_row_and_strengthens_the_separator() {
        let mut s = spec(Scheme::Paper, expanded(vec![row("zsh", 25.0, true)], None));
        s.increase_contrast = true;
        let ch = draw(&s);
        let edge = colour(INK, 1.0, 1.0);
        let outline = rects(&ch).iter().filter(|r| same(r.colour, edge)).count();
        assert_eq!(outline, 4);
        assert!(
            rects(&ch)
                .iter()
                .any(|r| same(r.colour, colour(INK, 1.0, SEPARATOR_ALPHA_CONTRAST)))
        );
        // Secondary text is full ink with Increase Contrast.
        let mut sec = row("api", 50.0, false);
        sec.secondary = Some("app".to_owned());
        let mut s2 = spec(Scheme::Paper, expanded(vec![sec], None));
        s2.increase_contrast = true;
        let ch2 = draw(&s2);
        assert!(
            texts(&ch2)
                .iter()
                .any(|t| t.text == "app" && same(t.colour, colour(INK, 1.0, 1.0)))
        );
    }

    #[test]
    fn labels_are_clipped_to_the_columns_before_the_right_items() {
        let mut long = row(&"x".repeat(80), 25.0, false);
        long.elapsed = Some("12:34".to_owned());
        let ch = draw(&spec(Scheme::Paper, expanded(vec![long], None)));
        let label = texts(&ch)
            .into_iter()
            .find(|t| t.text.starts_with('x'))
            .expect("label");
        let cols = label.max_cols.expect("clipped");
        let elapsed = texts(&ch)
            .into_iter()
            .find(|t| t.text == "12:34")
            .expect("elapsed");
        assert!(label.x + cols as f32 * M.cell_w <= elapsed.x);
    }

    #[test]
    fn selected_row_has_a_bold_label_and_an_accent_bar_hover_has_neither() {
        let rows = vec![row("api", 25.0, true), row("docs", 50.0, false)];
        let ch = draw(&spec(Scheme::Paper, expanded(rows, Some(1))));
        let label = |name: &str| {
            texts(&ch)
                .into_iter()
                .find(|t| t.text == name)
                .expect("label")
                .bold
        };
        assert!(label("api"));
        assert!(!label("docs"));
        // The accent bar: 2 pt wide at the selected row's left edge, paper ribbon red.
        let accent = rects(&ch)
            .into_iter()
            .find(|r| same(r.colour, colour(INK_PALETTE[RED], 1.0, 1.0)))
            .expect("accent");
        // Inside the pill: 4 pt inset plus 3 pt, 5 pt from the row's top.
        assert_eq!(accent.rect.x0, M.pt(PILL_LEFT_PT + ACCENT_INSET_PT));
        assert_eq!(accent.rect.w(), M.pt(ACCENT_PT));
        assert_eq!(accent.rect.y0, 50.0 + M.pt(ACCENT_V_PT));
        // Only one accent: the hovered row never gets one.
        let accents = rects(&ch)
            .into_iter()
            .filter(|r| same(r.colour, colour(INK_PALETTE[RED], 1.0, 1.0)) && r.rect.w() == 4.0)
            .count();
        assert_eq!(accents, 1);
    }

    #[test]
    fn current_workspace_is_bold_without_pill_or_accent() {
        let mut cur = row("api", 25.0, false);
        cur.current = true;
        let ch = draw(&spec(Scheme::Paper, expanded(vec![cur], None)));
        let label = texts(&ch)
            .into_iter()
            .find(|t| t.text == "api")
            .expect("label");
        assert!(label.bold);
        // Only the bar is a full-width rectangle: no pill, no accent bar.
        let full_width = rects(&ch)
            .into_iter()
            .filter(|r| r.rect.w() == M.pt(220.0))
            .count();
        assert_eq!(full_width, 1);
        assert!(
            !rects(&ch)
                .iter()
                .any(|r| same(r.colour, colour(INK_PALETTE[RED], 1.0, 1.0))
                    && r.rect.w() == M.pt(ACCENT_PT))
        );
    }

    #[test]
    fn night_marks_carry_a_light_floor_and_paper_marks_do_not() {
        // The accent bar of the selected row is floored on night (the dots are unlit).
        let mut ok = row("api", 25.0, true);
        ok.mark = Some(StatusMark::Failed(1));
        let mut night = spec(Scheme::Night, expanded(vec![ok.clone()], None));
        night.paper = crate::model::look::NIGHT_PAPER;
        night.ink = crate::model::look::NIGHT_INK;
        let floored = |ch: &Chrome| rects(ch).iter().filter(|r| r.floor.is_some()).count();
        assert!(floored(&draw(&night)) >= 1);
        let paper = spec(Scheme::Paper, expanded(vec![ok], None));
        assert_eq!(floored(&draw(&paper)), 0);
    }

    /// The strip's letter and mark never overlap, for every cell state and mark, in a 40 pt
    /// cell: the mark sits below the letter with at least a 2 pt gap.
    #[test]
    fn strip_mark_sits_below_the_letter_without_overlap() {
        let marks = [
            None,
            Some(StatusMark::Ok),
            Some(StatusMark::Failed(1)),
            Some(StatusMark::Running),
            Some(StatusMark::Bell),
        ];
        for active in [false, true] {
            for mark in marks {
                let cell = SidebarCell {
                    rect: r(0.0, 0.0, 40.0, 40.0),
                    letter: 'O',
                    mark,
                    active,
                };
                let ch = draw(&spec(
                    Scheme::Night,
                    SidebarBody::Strip { cells: vec![cell] },
                ));
                let letter = texts(&ch)
                    .into_iter()
                    .find(|t| t.text == "O")
                    .expect("letter");
                let letter_bottom = letter.y + M.cell_h;
                let cell_w = M.pt(40.0);
                // Marks: every rectangle narrower than the cell (the pill spans the cell).
                let marks_px: Vec<&ChromeRect> = rects(&ch)
                    .into_iter()
                    .filter(|r| r.rect.w() < cell_w && r.rect.y0 > 1.0)
                    .filter(|r| r.rect.w() > 2.0)
                    .collect();
                for mk in &marks_px {
                    assert!(
                        mk.rect.y0 >= letter_bottom + M.pt(2.0) - 0.5,
                        "{mark:?} at {} overlaps the letter bottom {letter_bottom}",
                        mk.rect.y0
                    );
                    assert!(mk.rect.y1 <= M.pt(40.0), "mark leaves the cell");
                }
            }
        }
    }

    /// One entry of the recomputed contrast table.
    struct Entry {
        scheme: &'static str,
        state: &'static str,
        element: &'static str,
        ratio: f32,
        target: f32,
    }

    /// The lamp at the sidebar's darkest point for the default lamp settings: the lit scalar
    /// of the chrome shader (`floored(lamp * vignette)`, CPU mirror) and the light colour.
    fn darkest_lamp(inks: Inks) -> (f32, Rgb) {
        let eff = Look {
            scheme: inks.scheme,
            ready: inks.ready,
            ..Look::default()
        }
        .effective();
        let geo = Geometry::fit(1600, 900, 2.0, 18, 38);
        let field = LampField::new(&geo, &eff);
        let pose = LampPose::reading_for(&geo, &eff);
        let state = LightState {
            a: pose,
            b: pose,
            mix: 0.0,
        };
        let mut darkest = 1.0_f32;
        for y in (0..900).step_by(6) {
            for x in (0..440).step_by(4) {
                darkest = darkest.min(field.light_v(&state, [x as f32, y as f32]));
            }
        }
        (darkest, eff.light_colour)
    }

    /// Lit colour of an element: the linear colour scaled per channel by the light colour and
    /// the lit scalar `s`.
    fn lit(c: [f32; 4], s: f32, light: Rgb) -> [f32; 3] {
        [
            c[0] * light[0] * s,
            c[1] * light[1] * s,
            c[2] * light[2] * s,
        ]
    }

    /// WCAG ratio of `fg` (straight alpha, lit by `fg_s`) over the lit `bg` (lit by `bg_s`).
    fn lit_ratio(fg: [f32; 4], fg_s: f32, bg: [f32; 4], bg_s: f32, light: Rgb) -> f32 {
        let bg_l = lit(bg, bg_s, light);
        let fg_l = lit(fg, fg_s, light);
        let a = fg[3];
        let blended = [
            a * fg_l[0] + (1.0 - a) * bg_l[0],
            a * fg_l[1] + (1.0 - a) * bg_l[1],
            a * fg_l[2] + (1.0 - a) * bg_l[2],
        ];
        contrast(luminance(blended), luminance(bg_l))
    }

    /// The lit scalar of a status mark or the accent on a background of pill factor `bg_k`:
    /// the rectangle light, floored on night as the chrome shader does.
    fn mark_scale(
        scheme: Scheme,
        paper: u32,
        bg_k: f32,
        mark: [f32; 3],
        rect_s: f32,
        light_y: f32,
    ) -> f32 {
        if scheme != Scheme::Night {
            return rect_s;
        }
        let bg = colour(paper, bg_k, 1.0);
        floor_light(
            rect_s,
            luminance([bg[0], bg[1], bg[2]]),
            luminance(mark),
            crate::chrome::MARK_FLOOR_RATIO,
            light_y,
        )
    }

    /// Every sidebar text and mark over each surface of one scheme, lit at the darkest point
    /// of the sidebar for the default lamp. Labels use the glyph light; rectangles use the
    /// rectangle light (squared on night); marks use the floored scalar on night.
    #[allow(
        clippy::too_many_lines,
        reason = "one table: surfaces x elements, kept together"
    )]
    fn table(name: &'static str, inks: impl Into<Inks>, paper: u32, ink: u32) -> (Vec<Entry>, f32) {
        let inks = inks.into();
        let scheme = inks.scheme;
        let (l, light) = darkest_lamp(inks);
        let night = scheme == Scheme::Night;
        let rect_s = if night { l * l } else { l };
        let lc = luminance(light);
        let (hover_k, sel_k) = row_factors(inks);
        let mut out = Vec::new();
        // (surface, pill factor, expanded?)
        let surfaces = [
            ("row", 1.0, true),
            ("hover", hover_k, true),
            ("selected", sel_k, true),
            ("strip", 1.0, false),
            ("strip selected", sel_k, false),
        ];
        let red = colour(mark_ink(inks, RED), 1.0, 1.0);
        let green = colour(mark_ink(inks, GREEN), 1.0, 1.0);
        let blue = colour(mark_ink(inks, BLUE), 1.0, 1.0);
        let yellow = colour(mark_ink(inks, YELLOW), 1.0, 1.0);
        let paper_c = colour(paper, 1.0, 1.0);
        for (state, k, expanded) in surfaces {
            let bg = colour(paper, k, 1.0);
            let mut push = |element: &'static str, ratio: f32, target: f32| {
                out.push(Entry {
                    scheme: name,
                    state,
                    element,
                    ratio,
                    target,
                });
            };
            let text_on = |fg: [f32; 4]| lit_ratio(fg, l, bg, rect_s, light);
            if expanded {
                push("label, primary", text_on(colour(ink, 1.0, 1.0)), 4.5);
                push(
                    "secondary (header too)",
                    text_on(colour(ink, 1.0, secondary_density(scheme, false))),
                    4.5,
                );
                push(
                    "exit text (secondary ink)",
                    text_on(colour(ink, 1.0, secondary_density(scheme, false))),
                    4.5,
                );
                let s = mark_scale(
                    scheme,
                    paper,
                    k,
                    [ink_f(ink)[0], ink_f(ink)[1], ink_f(ink)[2]],
                    rect_s,
                    lc,
                );
                push(
                    "unseen dot (ink)",
                    lit_ratio(colour(ink, 1.0, 1.0), s, bg, rect_s, light),
                    3.0,
                );
            }
            if state == "row" {
                // Hosts and gateways: the search field has a surface of its own.
                let field = colour(paper, hosts::field_k(inks), 1.0);
                let on_field = |fg: [f32; 4]| lit_ratio(fg, l, field, rect_s, light);
                push("search text", on_field(colour(ink, 1.0, 1.0)), 4.5);
                let hint = colour(ink, 1.0, secondary_density(scheme, false));
                push("search hint", on_field(hint), 4.5);
            }
            if matches!(state, "row" | "hover") {
                // The text of an outlined chip is the secondary ink above: its inside is `bg`.
                let c = colour(ink, 1.0, 1.0);
                let s = mark_scale(scheme, paper, k, [c[0], c[1], c[2]], rect_s, lc);
                let diamond = lit_ratio(c, s, bg, rect_s, light);
                push("gateway diamond (ink)", diamond, 3.0);
            }
            let ring_s = mark_scale(scheme, paper, k, [blue[0], blue[1], blue[2]], rect_s, lc);
            push(
                "running ring (blue)",
                lit_ratio(blue, ring_s, bg, rect_s, light),
                3.0,
            );
            let sq_s = mark_scale(scheme, paper, k, [red[0], red[1], red[2]], rect_s, lc);
            push(
                "failed square (red)",
                lit_ratio(red, sq_s, bg, rect_s, light),
                3.0,
            );
            let ok_s = mark_scale(scheme, paper, k, [green[0], green[1], green[2]], rect_s, lc);
            push(
                "OK dot (green)",
                lit_ratio(green, ok_s, bg, rect_s, light),
                3.0,
            );
            let bgc = colour(paper, k, 1.0);
            let bell_s = if night {
                floor_light(
                    rect_s,
                    luminance([bgc[0], bgc[1], bgc[2]]),
                    luminance([yellow[0], yellow[1], yellow[2]]),
                    crate::chrome::BADGE_FLOOR_RATIO,
                    lc,
                )
            } else {
                rect_s
            };
            push(
                "bell badge (yellow)",
                lit_ratio(yellow, bell_s, bg, rect_s, light),
                3.0,
            );
            push(
                "! in badge (bar tone on yellow)",
                lit_ratio(paper_c, l, yellow, bell_s, light),
                3.0,
            );
            if state == "selected" || state == "strip selected" {
                // The accent is floored against the selected pill it sits on; the bar tone is
                // the surface beside it.
                let acc_s = mark_scale(scheme, paper, sel_k, [red[0], red[1], red[2]], rect_s, lc);
                let bar = colour(paper, 1.0, 1.0);
                push(
                    "accent bar (red, vs bar tone)",
                    lit_ratio(red, acc_s, bar, rect_s, light),
                    3.0,
                );
                push(
                    "accent bar (red, vs selected pill)",
                    lit_ratio(red, acc_s, bg, rect_s, light),
                    3.0,
                );
            }
        }
        (out, l)
    }

    /// The ink as linear RGB with alpha 1 (helper for the unseen dot).
    fn ink_f(ink: u32) -> [f32; 4] {
        colour(ink, 1.0, 1.0)
    }

    #[test]
    fn recomputed_sidebar_contrast_table_meets_aa_at_the_darkest_lit_point() {
        let mut all = Vec::new();
        let (paper_lamp, l_paper) = table("paper lamp", Scheme::Paper, LAMP_PAPER, INK);
        let (paper_day, l_day) = table("paper daylight", Scheme::Paper, DAYLIGHT_PAPER, INK);
        let (night, l_night) = table(
            "night",
            Scheme::Night,
            crate::model::look::NIGHT_PAPER,
            crate::model::look::NIGHT_INK,
        );
        all.extend(paper_lamp);
        all.extend(paper_day);
        all.extend(night);
        for t in &crate::model::ready::READY {
            let (scheme, ready) = (t.scheme, Some(t));
            all.extend(table(t.name, Inks { scheme, ready }, t.paper, t.ink).0);
        }
        println!(
            "darkest lit scalar at the sidebar (default lamp): paper lamp {l_paper:.3}, daylight {l_day:.3}, night {l_night:.3} (night rectangles x L^2)"
        );
        println!("scheme | surface | element | ratio | target");
        for e in &all {
            println!(
                "{} | {} | {} | {:.2}:1 | {}:1",
                e.scheme, e.state, e.element, e.ratio, e.target
            );
        }
        let failing: Vec<String> = all
            .iter()
            .filter(|e| e.ratio < e.target)
            .map(|e| format!("{} {} {} {:.2}", e.scheme, e.state, e.element, e.ratio))
            .collect();
        assert!(failing.is_empty(), "below target: {failing:#?}");
    }
}
