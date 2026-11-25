//! Chrome elements as [`Chrome`] items (SPEC 3.9): the tab bar, the search pill, the quick bar
//! and the banner, with the pure layout (and hit testing) the application shares with the
//! renderer's goldens.
//!
//! Everything is in window device pixels. The chrome text is the grid font, one cell per
//! character, so layouts are computed in cells and points of the window's scale. Elements that
//! sit on the sheet (tab bar) are lit by the lamp; floating ones (pill, quick bar, banner)
//! keep their own colours (`#1E1815` pill, cream text, amber for an active switch).

use crate::model::color::srgb8;
use crate::model::geometry::Rect;
use crate::model::look::Scheme;
use crate::window::{Chrome, ChromeRect, ChromeText};

/// Pill, quick bar and banner colour (SPEC 3.9).
pub const PILL_BG: u32 = 0x1E_18_15;
/// Raised parts on a pill (search field, hovered quick-bar button).
pub const PILL_RAISED: u32 = 0x2E_25_20;
/// Text on a pill: cream.
pub const CREAM: u32 = 0xE6_DA_C6;
/// Active switch and current-match amber.
pub const AMBER: u32 = 0xE8_B4_5A;
/// Error red (activity bell mark, invalid regex, config errors).
pub const RED: u32 = 0xC2_57_3B;
/// Dark ink on amber.
const ON_AMBER: u32 = 0x1E_18_15;
/// Night scheme floating pill colour (SPEC 1.1, D311): lifted off the near-black corners.
pub const NIGHT_PILL_BG: u32 = 0x34_30_2C;
/// Night scheme raised part of a pill (SPEC 1.1, D311).
pub const NIGHT_PILL_RAISED: u32 = 0x45_40_3B;

/// Floating pill colours `(background, raised)` of a colour scheme (SPEC 2.5).
#[must_use]
pub fn pill_colours(scheme: Scheme) -> (u32, u32) {
    match scheme {
        Scheme::Paper => (PILL_BG, PILL_RAISED),
        Scheme::Night => (NIGHT_PILL_BG, NIGHT_PILL_RAISED),
    }
}

/// Lit tab-pill factors `(active, hover, inactive)` of a colour scheme (SPEC 1.1, D311): the
/// night pills are lifted (lighter) on the dark sheet.
#[must_use]
pub fn tab_factors(scheme: Scheme) -> (f32, f32, f32) {
    match scheme {
        Scheme::Paper => (0.85, 0.88, 0.92),
        Scheme::Night => (2.0, 1.75, 1.5),
    }
}

/// Scale and cell size of the window, to turn points and cells into pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Device px per point.
    pub scale: f32,
    /// Cell width in px.
    pub cell_w: f32,
    /// Cell height in px.
    pub cell_h: f32,
}

impl Metrics {
    /// `v` points in whole device pixels.
    #[must_use]
    pub fn pt(&self, v: f32) -> f32 {
        (v * self.scale).round()
    }
}

fn linear(c: u8) -> f32 {
    let v = f32::from(c) / 255.0;
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// sRGB `0xRRGGBB` as linear RGB scaled by `k`, with straight alpha `a`.
#[must_use]
pub fn colour(srgb: u32, k: f32, a: f32) -> [f32; 4] {
    [
        linear((srgb >> 16) as u8) * k,
        linear((srgb >> 8) as u8) * k,
        linear(srgb as u8) * k,
        a,
    ]
}

fn rect(x0: f32, y0: f32, w: f32, h: f32) -> Rect {
    Rect {
        x0,
        y0,
        x1: x0 + w,
        y1: y0 + h,
    }
}

fn contains(r: &Rect, x: f32, y: f32) -> bool {
    x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1
}

fn fill(ch: &mut Chrome, r: Rect, radius: f32, colour: [f32; 4], lit: bool) {
    ch.rect(ChromeRect {
        rect: r,
        radius,
        colour,
        lit,
    });
}

fn disc(ch: &mut Chrome, cx: f32, cy: f32, d: f32, colour: [f32; 4]) {
    fill(
        ch,
        rect(cx - d / 2.0, cy - d / 2.0, d, d),
        d / 2.0,
        colour,
        false,
    );
}

#[allow(clippy::too_many_arguments, reason = "a text run's fields, once")]
fn text(
    ch: &mut Chrome,
    x: f32,
    y: f32,
    s: &str,
    colour: [f32; 4],
    lit: bool,
    max_cols: Option<usize>,
) {
    ch.text(ChromeText {
        x,
        y,
        text: s.to_owned(),
        colour,
        lit,
        bold: false,
        max_cols,
    });
}

/// `s` centred in `r` (one cell per character).
fn text_centred(ch: &mut Chrome, m: &Metrics, r: &Rect, s: &str, col: [f32; 4]) {
    let w = s.chars().count() as f32 * m.cell_w;
    text(
        ch,
        (r.x0 + (r.w() - w) / 2.0).round(),
        (r.y0 + (r.h() - m.cell_h) / 2.0).round(),
        s,
        col,
        false,
        None,
    );
}

// ---- tab bar -----------------------------------------------------------------------------

/// One tab of the bar.
#[derive(Debug, Clone, PartialEq)]
pub struct TabSpec {
    /// The tab's cell.
    pub rect: Rect,
    /// Its close button.
    pub close: Rect,
    /// Title.
    pub label: String,
    /// The active tab (lifted pill, full-density label, close button always shown).
    pub active: bool,
    /// The pointer is over it (close button shown).
    pub hover: bool,
    /// Activity or bell mark colour (sRGB), if any.
    pub dot: Option<u32>,
}

/// The tab bar on the sheet (SPEC 3.9, `desk_margin` 0): paper tone merged into the
/// transparent title bar, tabs as slightly darker lit pills.
#[derive(Debug, Clone, PartialEq)]
pub struct TabBarSpec {
    /// The strip.
    pub bar: Rect,
    /// Paper albedo (sRGB) of the theme.
    pub paper: u32,
    /// Label ink (sRGB).
    pub ink: u32,
    /// The tabs, left to right.
    pub tabs: Vec<TabSpec>,
}

/// Adds the tab bar.
pub fn tab_bar_scheme(ch: &mut Chrome, m: &Metrics, spec: &TabBarSpec, scheme: Scheme) {
    fill(ch, spec.bar, 0.0, colour(spec.paper, 1.0, 1.0), true);
    // A hairline where the bar meets the sheet.
    let hair = m.pt(0.5).max(1.0);
    fill(
        ch,
        rect(spec.bar.x0, spec.bar.y1 - hair, spec.bar.w(), hair),
        0.0,
        colour(spec.ink, 1.0, 0.14),
        true,
    );
    for tab in &spec.tabs {
        let (active, hover, inactive) = tab_factors(scheme);
        let k = if tab.active {
            active
        } else if tab.hover {
            hover
        } else {
            inactive
        };
        fill(ch, tab.rect, m.pt(6.0), colour(spec.paper, k, 1.0), true);
        let mut x = tab.rect.x0 + m.pt(10.0);
        if let Some(c) = tab.dot {
            let d = m.pt(7.0);
            disc(
                ch,
                x + d / 2.0,
                tab.rect.y0 + tab.rect.h() / 2.0,
                d,
                colour(c, 1.0, 1.0),
            );
            x += d + m.pt(6.0);
        }
        let show_close = tab.active || tab.hover;
        let right = if show_close {
            tab.close.x0 - m.pt(4.0)
        } else {
            tab.rect.x1 - m.pt(10.0)
        };
        let cols = ((right - x) / m.cell_w).floor().max(0.0) as usize;
        let a = if tab.active { 1.0 } else { 0.6 };
        text(
            ch,
            x,
            (tab.rect.y0 + (tab.rect.h() - m.cell_h) / 2.0).round(),
            &tab.label,
            colour(spec.ink, 1.0, a),
            true,
            Some(cols),
        );
        if show_close {
            text_centred(ch, m, &tab.close, "x", colour(spec.ink, 1.0, 0.6));
        }
    }
}

/// Adds the tab bar in the paper scheme.
pub fn tab_bar(ch: &mut Chrome, m: &Metrics, spec: &TabBarSpec) {
    tab_bar_scheme(ch, m, spec, Scheme::Paper);
}

// ---- search pill -------------------------------------------------------------------------

/// A control of the search pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillButton {
    /// Regex on / off.
    Regex,
    /// Case-sensitive on / off.
    Case,
    /// Older match.
    Previous,
    /// Newer match.
    Next,
    /// Close the search.
    Close,
}

/// What the pill shows (derived from the search state, see the application's `SearchUi`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchPill {
    /// The query as typed.
    pub query: String,
    /// Match counter: "3/17", "17+", "none", "bad regex"; empty without a query.
    pub count: String,
    /// Regex switch.
    pub regex: bool,
    /// Case switch.
    pub case_sensitive: bool,
    /// The counter is a problem (no match, invalid regex).
    pub problem: bool,
}

/// Cells of the counter column ("10000/10000+" would not fit; the engine caps at 10000).
const COUNT_COLS: usize = 9;
/// Query field width in cells when the pane is wide enough.
const FIELD_COLS: usize = 20;
/// Narrowest query field.
const FIELD_MIN_COLS: usize = 4;

/// Geometry of the pill.
#[derive(Debug, Clone, PartialEq)]
pub struct PillLayout {
    /// The pill.
    pub pill: Rect,
    /// The query field.
    pub field: Rect,
    /// Cells of the query field.
    pub field_cols: usize,
    /// The counter's cell run (left edge and top).
    pub count: Rect,
    /// The controls.
    pub buttons: [(PillButton, Rect); 5],
}

impl PillLayout {
    /// The control at a window px position.
    #[must_use]
    pub fn hit(&self, x: f32, y: f32) -> Option<PillButton> {
        self.buttons
            .iter()
            .find(|(_, r)| contains(r, x, y))
            .map(|(b, _)| *b)
    }

    /// Whether the position is on the pill (clicks there never reach the terminal).
    #[must_use]
    pub fn contains(&self, x: f32, y: f32) -> bool {
        contains(&self.pill, x, y)
    }
}

/// The pill at the top right of a pane's sheet. `top` is the first y below any title-bar
/// strip over the sheet.
#[must_use]
pub fn pill_layout(pane: &Rect, top: f32, m: &Metrics) -> PillLayout {
    let margin = m.pt(8.0);
    let pad = m.pt(6.0);
    let gap = m.pt(6.0);
    let btn_w = m.cell_w * 2.0 + m.pt(8.0);
    let btn_gap = m.pt(2.0);
    let h = (m.cell_h + m.pt(10.0)).round();
    let fixed = pad * 2.0 + gap * 2.0 + m.cell_w * COUNT_COLS as f32 + 5.0 * (btn_w + btn_gap);
    let room = (pane.w() - margin * 2.0 - fixed) / m.cell_w;
    let field_cols = (room.floor().max(0.0) as usize).clamp(FIELD_MIN_COLS, FIELD_COLS);
    let w = fixed + m.cell_w * field_cols as f32;
    let x0 = (pane.x1 - margin - w).max(pane.x0);
    let y0 = top + margin;
    let pill = rect(x0, y0, w, h);
    let field_h = m.cell_h + m.pt(2.0);
    let field_y = y0 + (h - field_h) / 2.0;
    let field = rect(
        x0 + pad,
        field_y,
        m.cell_w * field_cols as f32 + m.pt(8.0),
        field_h,
    );
    let count = rect(
        field.x1 + gap,
        field_y,
        m.cell_w * COUNT_COLS as f32,
        field_h,
    );
    let mut bx = count.x1 + gap;
    let by = y0 + (h - field_h) / 2.0;
    let mut one = |b: PillButton| {
        let r = rect(bx, by, btn_w, field_h);
        bx += btn_w + btn_gap;
        (b, r)
    };
    let buttons = [
        one(PillButton::Regex),
        one(PillButton::Case),
        one(PillButton::Previous),
        one(PillButton::Next),
        one(PillButton::Close),
    ];
    PillLayout {
        pill,
        field,
        field_cols,
        count,
        buttons,
    }
}

/// Adds the search pill. `hover` is the control under the pointer.
pub fn search_pill_scheme(
    ch: &mut Chrome,
    m: &Metrics,
    l: &PillLayout,
    s: &SearchPill,
    hover: Option<PillButton>,
    scheme: Scheme,
) {
    let (pill_bg, pill_raised) = pill_colours(scheme);
    fill(
        ch,
        l.pill,
        l.pill.h() / 2.0,
        colour(pill_bg, 1.0, 0.97),
        false,
    );
    fill(ch, l.field, m.pt(5.0), colour(pill_raised, 1.0, 1.0), false);
    // The tail of a long query stays visible next to the caret.
    let text_x = l.field.x0 + m.pt(4.0);
    let ty = (l.field.y0 + (l.field.h() - m.cell_h) / 2.0).round();
    let n = s.query.chars().count();
    let room = l.field_cols.saturating_sub(1).max(1);
    if n == 0 {
        text(
            ch,
            text_x,
            ty,
            "Find",
            colour(CREAM, 1.0, 0.45),
            false,
            Some(l.field_cols),
        );
        fill(
            ch,
            rect(
                text_x,
                ty + m.pt(2.0),
                m.pt(1.5).max(1.0),
                m.cell_h - m.pt(4.0),
            ),
            0.0,
            colour(CREAM, 1.0, 0.9),
            false,
        );
    } else {
        let shown: String = s.query.chars().skip(n.saturating_sub(room)).collect();
        let cols = shown.chars().count();
        text(
            ch,
            text_x,
            ty,
            &shown,
            colour(CREAM, 1.0, 1.0),
            false,
            Some(room),
        );
        fill(
            ch,
            rect(
                text_x + cols as f32 * m.cell_w,
                ty + m.pt(2.0),
                m.pt(1.5).max(1.0),
                m.cell_h - m.pt(4.0),
            ),
            0.0,
            colour(CREAM, 1.0, 0.9),
            false,
        );
    }
    let c = if s.problem {
        colour(RED, 1.0, 1.0)
    } else {
        colour(CREAM, 1.0, 0.7)
    };
    text(ch, l.count.x0, ty, &s.count, c, false, Some(COUNT_COLS));
    for (b, r) in &l.buttons {
        let (label, on) = match b {
            PillButton::Regex => (".*", s.regex),
            PillButton::Case => ("Aa", s.case_sensitive),
            PillButton::Previous => ("<", false),
            PillButton::Next => (">", false),
            PillButton::Close => ("x", false),
        };
        if on {
            fill(ch, *r, m.pt(5.0), colour(AMBER, 1.0, 1.0), false);
        } else if hover == Some(*b) {
            fill(ch, *r, m.pt(5.0), colour(pill_raised, 1.0, 1.0), false);
        }
        let col = if on {
            colour(ON_AMBER, 1.0, 1.0)
        } else {
            colour(CREAM, 1.0, 0.85)
        };
        text_centred(ch, m, r, label, col);
    }
}

/// Adds the search pill in the paper scheme.
pub fn search_pill(
    ch: &mut Chrome,
    m: &Metrics,
    l: &PillLayout,
    s: &SearchPill,
    hover: Option<PillButton>,
) {
    search_pill_scheme(ch, m, l, s, hover, Scheme::Paper);
}

// ---- quick bar ---------------------------------------------------------------------------

/// A switch of the quick bar (SPEC 3.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickButton {
    /// Lamp on / off.
    Lamp,
    /// Cycle the ink style.
    Style,
    /// Lamp / daylight theme.
    Theme,
    /// Sound (bell audio) on / off.
    Sound,
    /// Plain mode on / off.
    Plain,
    /// Open the config file.
    Config,
}

/// Buttons left to right.
pub const QUICK_BUTTONS: [QuickButton; 6] = [
    QuickButton::Lamp,
    QuickButton::Style,
    QuickButton::Theme,
    QuickButton::Sound,
    QuickButton::Plain,
    QuickButton::Config,
];

/// State shown by the quick bar's icons.
#[allow(clippy::struct_excessive_bools, reason = "independent switches")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct QuickState {
    /// The lamp is on.
    pub lamp: bool,
    /// Ink style density: 0 clean, 1 fresh, 2 seasoned, 3 worn.
    pub style: u8,
    /// The daylight theme is active.
    pub daylight: bool,
    /// Bell audio is on.
    pub sound: bool,
    /// Plain mode is on.
    pub plain: bool,
}

/// Geometry of the quick bar.
#[derive(Debug, Clone, PartialEq)]
pub struct QuickLayout {
    /// The 34 pt pill.
    pub pill: Rect,
    /// The buttons.
    pub buttons: [(QuickButton, Rect); 6],
}

impl QuickLayout {
    /// The button at a window px position.
    #[must_use]
    pub fn hit(&self, x: f32, y: f32) -> Option<QuickButton> {
        self.buttons
            .iter()
            .find(|(_, r)| contains(r, x, y))
            .map(|(b, _)| *b)
    }

    /// Whether the position is on the pill.
    #[must_use]
    pub fn contains(&self, x: f32, y: f32) -> bool {
        contains(&self.pill, x, y)
    }
}

/// The quick bar at the bottom centre of the window (34 pt pill, 14 pt above the edge).
#[must_use]
pub fn quick_layout(window_w: f32, window_h: f32, m: &Metrics) -> QuickLayout {
    let h = m.pt(34.0);
    let btn = m.pt(30.0);
    let pad = m.pt(6.0);
    let w = pad * 2.0 + btn * QUICK_BUTTONS.len() as f32;
    let x0 = ((window_w - w) / 2.0).round();
    let y0 = window_h - m.pt(14.0) - h;
    let by = y0 + (h - btn) / 2.0;
    let mut i = 0.0;
    let buttons = QUICK_BUTTONS.map(|b| {
        let r = rect(x0 + pad + btn * i, by, btn, btn);
        i += 1.0;
        (b, r)
    });
    QuickLayout {
        pill: rect(x0, y0, w, h),
        buttons,
    }
}

/// Adds the quick bar with its vector icons (simple shapes, SPEC 3.9).
pub fn quick_bar_scheme(
    ch: &mut Chrome,
    m: &Metrics,
    l: &QuickLayout,
    s: &QuickState,
    hover: Option<QuickButton>,
    scheme: Scheme,
) {
    let (pill_bg, pill_raised) = pill_colours(scheme);
    fill(
        ch,
        l.pill,
        l.pill.h() / 2.0,
        colour(pill_bg, 1.0, 0.97),
        false,
    );
    for (b, r) in &l.buttons {
        if hover == Some(*b) {
            fill(ch, *r, r.h() / 2.0, colour(pill_raised, 1.0, 1.0), false);
        }
        let [cx, cy] = r.centre();
        draw_icon(ch, m, *b, *s, cx, cy);
    }
}

/// Adds the quick bar in the paper scheme.
pub fn quick_bar(
    ch: &mut Chrome,
    m: &Metrics,
    l: &QuickLayout,
    s: &QuickState,
    hover: Option<QuickButton>,
) {
    quick_bar_scheme(ch, m, l, s, hover, Scheme::Paper);
}

#[allow(clippy::too_many_lines, reason = "one arm per icon")]
fn draw_icon(ch: &mut Chrome, m: &Metrics, b: QuickButton, s: QuickState, cx: f32, cy: f32) {
    let on = |v: bool| {
        colour(
            if v { AMBER } else { CREAM },
            1.0,
            if v { 1.0 } else { 0.6 },
        )
    };
    let cream = colour(CREAM, 1.0, 0.9);
    let dim = colour(CREAM, 1.0, 0.28);
    let bg = colour(PILL_BG, 1.0, 1.0);
    match b {
        QuickButton::Lamp => {
            let c = on(s.lamp);
            if s.lamp {
                disc(ch, cx, cy - m.pt(2.0), m.pt(15.0), colour(AMBER, 1.0, 0.2));
            }
            disc(ch, cx, cy - m.pt(2.5), m.pt(9.0), c);
            fill(
                ch,
                rect(cx - m.pt(1.5), cy + m.pt(2.0), m.pt(3.0), m.pt(5.0)),
                m.pt(1.0),
                c,
                false,
            );
        }
        QuickButton::Style => {
            for k in 0..3_u8 {
                let c = if k < s.style.clamp(1, 3) { cream } else { dim };
                let w = m.pt(14.0) - f32::from(k) * m.pt(3.0);
                fill(
                    ch,
                    rect(
                        cx - m.pt(7.0),
                        cy - m.pt(5.0) + f32::from(k) * m.pt(5.0),
                        w,
                        m.pt(2.0),
                    ),
                    m.pt(1.0),
                    c,
                    false,
                );
            }
        }
        QuickButton::Theme => {
            if s.daylight {
                let c = colour(AMBER, 1.0, 1.0);
                disc(ch, cx, cy, m.pt(8.0), c);
                for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                    disc(ch, cx + dx * m.pt(7.0), cy + dy * m.pt(7.0), m.pt(2.5), c);
                }
            } else {
                disc(ch, cx, cy, m.pt(12.0), cream);
                disc(ch, cx + m.pt(3.5), cy - m.pt(2.5), m.pt(10.0), bg);
            }
        }
        QuickButton::Sound => {
            let c = on(s.sound);
            fill(
                ch,
                rect(cx - m.pt(7.0), cy - m.pt(2.5), m.pt(4.0), m.pt(5.0)),
                m.pt(1.0),
                c,
                false,
            );
            fill(
                ch,
                rect(cx - m.pt(4.0), cy - m.pt(5.0), m.pt(4.0), m.pt(10.0)),
                m.pt(1.5),
                c,
                false,
            );
            let wave = if s.sound { c } else { dim };
            for (i, hh) in [(0.0, 6.0), (1.0, 10.0)] {
                let hh = m.pt(hh);
                fill(
                    ch,
                    rect(cx + m.pt(2.0) + i * m.pt(4.0), cy - hh / 2.0, m.pt(2.0), hh),
                    m.pt(1.0),
                    wave,
                    false,
                );
            }
        }
        QuickButton::Plain => {
            let c = on(s.plain);
            disc(ch, cx, cy, m.pt(13.0), c);
            disc(ch, cx, cy, m.pt(9.0), bg);
            if s.plain {
                disc(ch, cx, cy, m.pt(5.0), c);
            }
        }
        QuickButton::Config => {
            for (k, knob) in [(-1.0_f32, -3.0_f32), (0.0, 3.0), (1.0, -1.0)] {
                let y = cy + k * m.pt(5.0);
                fill(
                    ch,
                    rect(cx - m.pt(7.0), y - m.pt(0.75), m.pt(14.0), m.pt(1.5)),
                    m.pt(0.75),
                    colour(CREAM, 1.0, 0.6),
                    false,
                );
                disc(ch, cx + knob * m.pt(1.5), y, m.pt(4.5), cream);
            }
        }
    }
}

// ---- banner ------------------------------------------------------------------------------

/// Severity of a banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    /// A notice (refused paste, config reloaded).
    Info,
    /// A problem (config errors).
    Error,
}

/// Geometry of a banner: centred in `area` (or at its bottom left for a [`tip`]), at most the
/// width of the area.
#[must_use]
pub fn banner_rect(area: &Rect, y: f32, chars: usize, m: &Metrics, centred: bool) -> (Rect, usize) {
    let pad = m.pt(12.0);
    let margin = m.pt(8.0);
    let max_cols = (((area.w() - 2.0 * margin - 2.0 * pad) / m.cell_w)
        .floor()
        .max(1.0)) as usize;
    let cols = chars.clamp(1, max_cols);
    let w = cols as f32 * m.cell_w + 2.0 * pad;
    let h = (m.cell_h + m.pt(8.0)).round();
    let x0 = if centred {
        area.x0 + ((area.w() - w) / 2.0).round()
    } else {
        area.x0 + margin
    };
    (rect(x0, y, w, h), cols)
}

/// Adds a banner (config errors and notices) whose top is `y`.
pub fn banner_scheme(
    ch: &mut Chrome,
    m: &Metrics,
    area: &Rect,
    y: f32,
    text_: &str,
    kind: BannerKind,
    scheme: Scheme,
) {
    let (pill_bg, _) = pill_colours(scheme);
    let text_ = text_.trim();
    let (r, cols) = banner_rect(area, y, text_.chars().count(), m, true);
    let bg = match kind {
        BannerKind::Info => colour(pill_bg, 1.0, 0.97),
        BannerKind::Error => colour(0x4A_1F_18, 1.0, 0.97),
    };
    fill(ch, r, r.h() / 2.0, bg, false);
    if kind == BannerKind::Error {
        disc(
            ch,
            r.x0 + m.pt(8.0),
            r.y0 + r.h() / 2.0,
            m.pt(6.0),
            colour(RED, 1.0, 1.0),
        );
    }
    text(
        ch,
        r.x0 + m.pt(12.0),
        (r.y0 + (r.h() - m.cell_h) / 2.0).round(),
        text_,
        colour(CREAM, 1.0, 1.0),
        false,
        Some(cols),
    );
}

/// Adds a banner in the paper scheme.
pub fn banner(ch: &mut Chrome, m: &Metrics, area: &Rect, y: f32, text_: &str, kind: BannerKind) {
    banner_scheme(ch, m, area, y, text_, kind, Scheme::Paper);
}

/// Adds the link-target tip at the bottom left of `area` (Cmd-hover over a link).
pub fn tip_scheme(ch: &mut Chrome, m: &Metrics, area: &Rect, text_: &str, scheme: Scheme) {
    let (pill_bg, _) = pill_colours(scheme);
    let text_ = text_.trim();
    let h = (m.cell_h + m.pt(8.0)).round();
    let y = area.y1 - m.pt(8.0) - h;
    let (r, cols) = banner_rect(area, y, text_.chars().count(), m, false);
    fill(ch, r, r.h() / 2.0, colour(pill_bg, 1.0, 0.97), false);
    text(
        ch,
        r.x0 + m.pt(12.0),
        (r.y0 + (r.h() - m.cell_h) / 2.0).round(),
        text_,
        colour(CREAM, 1.0, 1.0),
        false,
        Some(cols),
    );
}

/// Adds the link-target tip in the paper scheme.
pub fn tip(ch: &mut Chrome, m: &Metrics, area: &Rect, text_: &str) {
    tip_scheme(ch, m, area, text_, Scheme::Paper);
}

/// Overlay scrollbar of one pane (SPEC 3.9, B-013): cream at 35 % opacity, scaled by `alpha`
/// from [`crate::mark::scrollbar_alpha`]. `track` is the `[x0, y0, x1, y1]` of
/// [`crate::mark::scrollbar_track`] in window px; the thumb is the full track width, rounded.
pub fn scrollbar(ch: &mut Chrome, track: [f32; 4], alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let [x0, y0, x1, y1] = track;
    let c = srgb8(0xF2, 0xEA, 0xDA);
    ch.rect(ChromeRect {
        rect: Rect { x0, y0, x1, y1 },
        radius: (x1 - x0) / 2.0,
        colour: [c[0], c[1], c[2], 0.35 * alpha],
        lit: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_chrome_factors_lift_the_pills_and_the_floating_pill() {
        // Paper keeps the SPEC 3.9 factors; night lifts the tab pills (SPEC 1.1, D311).
        assert_eq!(tab_factors(Scheme::Paper), (0.85, 0.88, 0.92));
        assert_eq!(tab_factors(Scheme::Night), (2.0, 1.75, 1.5));
        assert_eq!(pill_colours(Scheme::Paper), (PILL_BG, PILL_RAISED));
        assert_eq!(pill_colours(Scheme::Night), (0x34_30_2C, 0x45_40_3B));
        // The night pill is lighter than the near-black corner it sits on.
        let corner = colour(PILL_BG, 1.0, 1.0)[0];
        assert!(colour(NIGHT_PILL_BG, 1.0, 1.0)[0] > corner);
    }

    const M: Metrics = Metrics {
        scale: 2.0,
        cell_w: 18.0,
        cell_h: 38.0,
    };

    #[test]
    fn pill_sits_top_right_and_shrinks_in_a_narrow_pane() {
        let pane = rect(0.0, 0.0, 1600.0, 900.0);
        let l = pill_layout(&pane, 56.0, &M);
        assert_eq!(l.field_cols, FIELD_COLS);
        assert!(l.pill.x1 <= pane.x1 - M.pt(8.0) + 0.5 && l.pill.y0 >= 56.0);
        let narrow = rect(0.0, 0.0, 600.0, 900.0);
        let n = pill_layout(&narrow, 0.0, &M);
        assert!(n.field_cols < FIELD_COLS && n.field_cols >= FIELD_MIN_COLS);
        assert!(n.pill.x1 <= narrow.x1);
    }

    #[test]
    fn pill_hit_testing_finds_each_control() {
        let l = pill_layout(&rect(0.0, 0.0, 1600.0, 900.0), 0.0, &M);
        for (b, r) in &l.buttons {
            let [cx, cy] = r.centre();
            assert_eq!(l.hit(cx, cy), Some(*b));
            assert!(l.contains(cx, cy));
        }
        assert_eq!(l.hit(l.field.x0 + 2.0, l.field.y0 + 2.0), None);
        assert!(!l.contains(5.0, 800.0));
    }

    #[test]
    fn quick_bar_is_centred_with_six_hit_targets() {
        let l = quick_layout(1600.0, 900.0, &M);
        let [cx, _] = l.pill.centre();
        assert!((cx - 800.0).abs() <= 1.0);
        assert!((l.pill.h() - M.pt(34.0)).abs() < 0.5);
        assert!(l.pill.y1 < 900.0);
        for (b, r) in &l.buttons {
            let [x, y] = r.centre();
            assert_eq!(l.hit(x, y), Some(*b));
        }
        assert_eq!(l.hit(10.0, 10.0), None);
    }

    #[test]
    fn banner_is_clamped_to_the_area() {
        let area = rect(0.0, 0.0, 400.0, 300.0);
        let (r, cols) = banner_rect(&area, 10.0, 500, &M, true);
        assert!(r.x0 >= 0.0 && r.x1 <= 400.0, "{r:?}");
        assert!(cols < 500);
    }
}
