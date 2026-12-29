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
use crate::model::palette::Inks;
use crate::window::{Chrome, ChromeRect, ChromeText, ContrastFloor};

pub use crate::chrome_sidebar::{
    HostsBody, HostsMark, HostsRow, HostsSpec, SidebarBody, SidebarCell, SidebarHeader,
    SidebarPill, SidebarProgram, SidebarRow, SidebarSpec, StatusMark, sidebar,
};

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
/// Ink density of an inactive tab label (D295, WCAG AA on the lit pill; was 0.60).
pub const TAB_LABEL_DENSITY: f32 = 0.92;
/// Narrowest tab (points) that still shows its close button on hover or when active. Narrower
/// tabs (the app shrinks them to a 44 pt floor) give the whole width to the label, which takes
/// an ellipsis; the close stays reachable by the app's hover and middle-click paths.
pub const CLOSE_MIN_TAB_PT: f32 = 64.0;
/// Contrast that floored night marks and dots keep against their background: 3:1 plus a small
/// margin, because the floor takes the light colour as one luminance while the drawn colours
/// are lit per channel.
pub(crate) const MARK_FLOOR_RATIO: f32 = 3.2;
/// The bell badge's floor: its `!` glyph is drawn in the bar tone on the badge, so the badge
/// is floored for 4.5:1 (the glyph's contrast against it is text-like), which also keeps the
/// badge at 3:1 or more against the bar.
pub(crate) const BADGE_FLOOR_RATIO: f32 = 4.5;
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

/// [`tab_factors`] of the scheme or of a ready-made theme. The dark themes have a lighter paper
/// than night, so a smaller lift does (docs/specs/ready-themes.md FR-RT-3).
#[must_use]
pub fn pill_factors(inks: impl Into<Inks>) -> (f32, f32, f32) {
    let inks = inks.into();
    match (inks.scheme, inks.ready) {
        (Scheme::Night, Some(_)) => (1.7, 1.55, 1.4),
        (scheme, _) => tab_factors(scheme),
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

pub(crate) fn rect(x0: f32, y0: f32, w: f32, h: f32) -> Rect {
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

pub(crate) fn fill(ch: &mut Chrome, r: Rect, radius: f32, colour: [f32; 4], lit: bool) {
    ch.rect(ChromeRect {
        rect: r,
        radius,
        colour,
        lit,
        floor: None,
        shade: false,
    });
}

/// A lit rectangle with a light floor (see [`ContrastFloor`]).
pub(crate) fn fill_floored(
    ch: &mut Chrome,
    r: Rect,
    radius: f32,
    colour: [f32; 4],
    floor: ContrastFloor,
) {
    ch.rect(ChromeRect {
        rect: r,
        radius,
        colour,
        lit: true,
        floor: Some(floor),
        shade: false,
    });
}

/// A rectangle shown only in the dark (the weather): see [`ChromeRect::shade`].
pub fn fill_shaded(ch: &mut Chrome, r: Rect, radius: f32, colour: [f32; 4]) {
    ch.rect(ChromeRect {
        rect: r,
        radius,
        colour,
        lit: false,
        floor: None,
        shade: true,
    });
}

/// A shade rectangle whose colour adapts to the sheet behind it (the rain): at each pixel the
/// shader moves the colour lighter or darker, keeping its hue, until it reaches `ratio`
/// against the lit paper there ([`contrast_shift`]).
pub fn fill_shaded_contrast(ch: &mut Chrome, r: Rect, radius: f32, colour: [f32; 4], ratio: f32) {
    ch.rect(ChromeRect {
        rect: r,
        radius,
        colour,
        lit: false,
        floor: Some(ContrastFloor {
            bg_luminance: 0.0,
            ratio,
        }),
        shade: true,
    });
}

/// An unlit rectangle whose colour adapts to the sheet behind it and is shown everywhere (the
/// lamp game's bullets): at each pixel the shader moves the colour lighter or darker, keeping
/// its hue, until it reaches `ratio` against the lit paper there ([`contrast_shift`]); unlike
/// [`fill_shaded_contrast`] it is not hidden under the lamp.
pub fn fill_contrast(ch: &mut Chrome, r: Rect, radius: f32, colour: [f32; 4], ratio: f32) {
    ch.rect(ChromeRect {
        rect: r,
        radius,
        colour,
        lit: false,
        floor: Some(ContrastFloor {
            bg_luminance: 0.0,
            ratio,
        }),
        shade: false,
    });
}

/// A dot of [`fill_contrast`].
pub fn disc_contrast(ch: &mut Chrome, cx: f32, cy: f32, d: f32, colour: [f32; 4], ratio: f32) {
    fill_contrast(
        ch,
        rect(cx - d / 2.0, cy - d / 2.0, d, d),
        d / 2.0,
        colour,
        ratio,
    );
}

/// A floating bar (unlit, like [`disc`]): the weather button's icon strokes.
pub fn bar(ch: &mut Chrome, r: Rect, radius: f32, colour: [f32; 4]) {
    fill(ch, r, radius, colour, false);
}

/// A floating dot (quick bar icons, unlit).
pub fn disc(ch: &mut Chrome, cx: f32, cy: f32, d: f32, colour: [f32; 4]) {
    fill(
        ch,
        rect(cx - d / 2.0, cy - d / 2.0, d, d),
        d / 2.0,
        colour,
        false,
    );
}

/// A dot on the sheet (tab bar activity and bell dots, sidebar marks): lit like the tab bar
/// (D296).
pub(crate) fn disc_lit(ch: &mut Chrome, cx: f32, cy: f32, d: f32, colour: [f32; 4]) {
    fill(
        ch,
        rect(cx - d / 2.0, cy - d / 2.0, d, d),
        d / 2.0,
        colour,
        true,
    );
}

#[allow(clippy::too_many_arguments, reason = "a text run's fields, once")]
pub(crate) fn text(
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
pub(crate) fn text_centred(
    ch: &mut Chrome,
    m: &Metrics,
    r: &Rect,
    s: &str,
    col: [f32; 4],
    lit: bool,
) {
    let w = s.chars().count() as f32 * m.cell_w;
    text(
        ch,
        (r.x0 + (r.w() - w) / 2.0).round(),
        (r.y0 + (r.h() - m.cell_h) / 2.0).round(),
        s,
        col,
        lit,
        None,
    );
}

/// The status ink of palette `index` (FR-SB-6, D315): the palette of the scheme or of the
/// ready-made theme. Index 1 red, 2 green, 3 yellow, 4 blue.
#[must_use]
pub fn status_ink(inks: impl Into<Inks>, index: usize) -> u32 {
    inks.into().indexed(index)
}

/// Tab bar dot colour on a scheme (D295): the bell dot is palette red (1), the activity dot
/// palette yellow (3).
#[must_use]
pub fn tab_dot_ink(inks: impl Into<Inks>, bell: bool) -> u32 {
    status_ink(inks, if bell { 1 } else { 3 })
}

/// The device scissor `(x, y, w, h)` of a clip `[x0, y0, x1, y1]` in window px, inside a
/// `win_w` x `win_h` target. `None` when nothing of the clip is inside the window (it starts
/// at or past an edge, or is empty), so the run is skipped instead of setting a scissor that
/// exceeds the target (a wgpu validation error).
#[must_use]
pub fn clip_scissor(clip: [f32; 4], win_w: u32, win_h: u32) -> Option<(u32, u32, u32, u32)> {
    let [x0, y0, x1, y1] = clip;
    let x = (x0.max(0.0).floor() as u32).min(win_w);
    let y = (y0.max(0.0).floor() as u32).min(win_h);
    let x_end = (x1.max(0.0).ceil() as u32).min(win_w);
    let y_end = (y1.max(0.0).ceil() as u32).min(win_h);
    if x_end <= x || y_end <= y {
        return None;
    }
    Some((x, y, x_end - x, y_end - y))
}

/// The light scalar a floored lit element is drawn with (CPU mirror of the chrome shader's
/// `contrast_floor_light`): `lb` is the lamp light at the element, `bg_y` the unlit relative
/// luminance of the background behind it, `mark_y` the unlit luminance of the element, `ratio`
/// the required contrast and `light_y` the luminance of the light colour. Returns the lowest
/// scalar of at least `lb` that gives `ratio`, capped at 1.
#[must_use]
pub fn floor_light(lb: f32, bg_y: f32, mark_y: f32, ratio: f32, light_y: f32) -> f32 {
    let need = (ratio * (lb * bg_y * light_y + 0.05) - 0.05) / (mark_y * light_y).max(1e-6);
    need.max(lb).clamp(0.0, 1.0)
}

/// Relative luminance below which a lighter colour gives more contrast than a darker one
/// (`sqrt(1.05 * 0.05) - 0.05`: white and black have the same ratio against it).
pub const CONTRAST_KNEE: f32 = 0.179_128_8;

/// Lowest opacity [`contrast_shift`] counts with: a fading element (spray, ripples) keeps the
/// colour of a half-opaque one instead of turning white as it goes.
const CONTRAST_MIN_ALPHA: f32 = 0.5;

/// The colour an adaptive element is drawn with (CPU mirror of pass B's `contrast_shift`):
/// `c` (linear RGB) seen at opacity `a` over a background of relative luminance `bg_y` keeps its hue and moves lighter on a background darker than
/// [`CONTRAST_KNEE`] (scaled up until a channel is full, then towards white), darker (scaled
/// down) on a lighter one, by the least that gives `ratio` between what is seen and the
/// background. A colour that already reaches `ratio` is unchanged. The rain uses it in the
/// chrome layer, the selection in pass B (D338).
#[must_use]
pub fn contrast_shift(c: [f32; 3], a: f32, bg_y: f32, ratio: f32) -> [f32; 3] {
    let y = luma(c);
    let a = a.clamp(CONTRAST_MIN_ALPHA, 1.0);
    let seen = a * y + (1.0 - a) * bg_y;
    if seen.max(bg_y) + 0.05 >= ratio * (seen.min(bg_y) + 0.05) {
        return c;
    }
    if bg_y < CONTRAST_KNEE {
        let target = (ratio * (bg_y + 0.05) - 0.05).min(1.0);
        let need = ((target - (1.0 - a) * bg_y) / a).min(1.0);
        // Scaled up first (the hue stays exactly), towards white once a channel is full.
        let top = c[0].max(c[1]).max(c[2]).max(1e-4);
        let y_full = y / top;
        if need <= y_full {
            let k = need / y.max(1e-4);
            return c.map(|v| v * k);
        }
        let t = ((need - y_full) / (1.0 - y_full).max(1e-4)).clamp(0.0, 1.0);
        c.map(|v| v / top + (1.0 - v / top) * t)
    } else {
        let target = ((bg_y + 0.05) / ratio - 0.05).max(0.0);
        let need = ((target - (1.0 - a) * bg_y) / a).max(0.0);
        let k = (need / y.max(1e-4)).min(1.0);
        c.map(|v| v * k)
    }
}

/// Relative luminance of a linear RGB colour (WCAG weights).
#[must_use]
pub fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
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
pub fn tab_bar_scheme(ch: &mut Chrome, m: &Metrics, spec: &TabBarSpec, inks: impl Into<Inks>) {
    let inks = inks.into();
    let scheme = inks.scheme;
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
        // A tab past the bar's right edge (narrow window) is drawn up to the edge only: the
        // label gets an ellipsis there instead of being cut mid-word by the window.
        if tab.rect.x0 >= spec.bar.x1 {
            continue;
        }
        let visible = Rect {
            x0: tab.rect.x0,
            y0: tab.rect.y0,
            x1: tab.rect.x1.min(spec.bar.x1),
            y1: tab.rect.y1,
        };
        let (active, hover, inactive) = pill_factors(inks);
        let k = if tab.active {
            active
        } else if tab.hover {
            hover
        } else {
            inactive
        };
        fill(ch, visible, m.pt(6.0), colour(spec.paper, k, 1.0), true);
        let mut x = tab.rect.x0 + m.pt(10.0);
        if let Some(c) = tab.dot {
            let d = m.pt(7.0);
            let (cx, cy) = (x + d / 2.0, tab.rect.y0 + tab.rect.h() / 2.0);
            if scheme == Scheme::Night {
                // Night dots take a light floor against the pill they sit on (as the sidebar
                // marks, FR-SB-6): the lamp never darkens them below 3:1.
                let bg = colour(spec.paper, k, 1.0);
                fill_floored(
                    ch,
                    rect(cx - d / 2.0, cy - d / 2.0, d, d),
                    d / 2.0,
                    colour(c, 1.0, 1.0),
                    ContrastFloor {
                        bg_luminance: crate::model::color::luminance([bg[0], bg[1], bg[2]]),
                        ratio: MARK_FLOOR_RATIO,
                    },
                );
            } else {
                disc_lit(ch, cx, cy, d, colour(c, 1.0, 1.0));
            }
            x += d + m.pt(6.0);
        }
        // The close button is drawn only when it is inside the bar.
        let wide = visible.w() >= m.pt(CLOSE_MIN_TAB_PT);
        let show_close = (tab.active || tab.hover) && tab.close.x1 <= spec.bar.x1 && wide;
        let right = if show_close {
            tab.close.x0 - m.pt(4.0)
        } else {
            visible.x1 - m.pt(10.0)
        };
        // A labelled tab always shows its first character: with one column left the ellipsis
        // is dropped (it would be the only glyph) and the letter stays.
        let fit = ((right - x) / m.cell_w).floor().max(0.0) as usize;
        let (text, cols) = label_fit(&tab.label, fit);
        // D295: inactive labels at ink density 0.92 (was 0.60); the active label is bold.
        let a = if tab.active { 1.0 } else { TAB_LABEL_DENSITY };
        ch.text(ChromeText {
            x,
            y: (tab.rect.y0 + (tab.rect.h() - m.cell_h) / 2.0).round(),
            text,
            colour: colour(spec.ink, 1.0, a),
            lit: true,
            bold: tab.active,
            max_cols: Some(cols),
        });
        if show_close {
            text_centred(ch, m, &tab.close, "x", colour(spec.ink, 1.0, 0.6), true);
        }
    }
}

/// The text and column limit of a tab label in `fit` columns: the label itself when it fits, the
/// label with an ellipsis when two or more columns remain, and only its first character (no
/// ellipsis) when one column or none remains, so a labelled tab never shows an ellipsis alone.
#[must_use]
pub fn label_fit(label: &str, fit: usize) -> (String, usize) {
    let n = label.chars().count();
    if n == 0 {
        return (String::new(), fit);
    }
    if n <= fit.max(1) {
        return (label.to_owned(), fit.max(1));
    }
    if fit <= 1 {
        let first: String = label.chars().take(1).collect();
        return (first, 1);
    }
    (label.to_owned(), fit)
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
        text_centred(ch, m, r, label, col, false);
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

// ---- copied toast ------------------------------------------------------------------------

/// How long the copied pill lives, in ms (docs/specs/copied-toast.md).
pub const TOAST_MS: u64 = 1200;
/// Its fade at the end of [`TOAST_MS`], in ms.
const TOAST_FADE_MS: f32 = 250.0;

/// Opacity of the copied pill `elapsed_ms` after the copy: 1 up to the fade, linear down to 0
/// at [`TOAST_MS`], 0 after.
#[must_use]
pub fn toast_alpha(elapsed_ms: f32) -> f32 {
    let left = TOAST_MS as f32 - elapsed_ms;
    if left <= 0.0 {
        0.0
    } else if left >= TOAST_FADE_MS {
        1.0
    } else {
        left / TOAST_FADE_MS
    }
}

/// The copied pill: `chars` cells wide, centred at the bottom of `area`, 8 pt above its edge
/// and no wider than the sheet allows. The height of a banner.
#[must_use]
pub fn toast_rect(area: &Rect, chars: usize, m: &Metrics) -> Rect {
    let h = (m.cell_h + m.pt(8.0)).round();
    let y = area.y1 - m.pt(8.0) - h;
    banner_rect(area, y, chars, m, true).0
}

/// Adds the copied pill at the bottom of `area` (docs/specs/copied-toast.md): the banner's
/// info pill colours of `scheme`, its text centred, `alpha` 0..1 on the fill and the text.
pub fn toast_scheme(
    ch: &mut Chrome,
    m: &Metrics,
    area: &Rect,
    text_: &str,
    alpha: f32,
    scheme: Scheme,
) {
    if alpha <= 0.0 {
        return;
    }
    let (pill_bg, _) = pill_colours(scheme);
    let r = toast_rect(area, text_.chars().count(), m);
    fill(
        ch,
        r,
        r.h() / 2.0,
        colour(pill_bg, 1.0, 0.97 * alpha),
        false,
    );
    text_centred(ch, m, &r, text_, colour(CREAM, 1.0, alpha), false);
}

/// Adds the copied pill in the paper scheme.
pub fn toast(ch: &mut Chrome, m: &Metrics, area: &Rect, text_: &str, alpha: f32) {
    toast_scheme(ch, m, area, text_, alpha, Scheme::Paper);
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
        floor: None,
        shade: false,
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

    #[test]
    fn the_copied_pill_holds_then_fades_to_nothing() {
        assert!((toast_alpha(0.0) - 1.0).abs() < 1e-6);
        assert!((toast_alpha(950.0) - 1.0).abs() < 1e-6, "1 up to the fade");
        // Linear over the last 250 ms: half way down at 1075 ms, gone at 1200 ms and after.
        assert!((toast_alpha(1_075.0) - 0.5).abs() < 1e-3);
        assert!(toast_alpha(1_200.0).abs() < 1e-6);
        assert!(toast_alpha(9_000.0).abs() < 1e-6);
    }

    #[test]
    fn the_copied_pill_sits_centred_at_the_bottom_of_the_sheet() {
        let area = rect(0.0, 0.0, 1600.0, 900.0);
        let r = toast_rect(&area, 6, &M);
        assert!((f32::midpoint(r.x0, r.x1) - 800.0).abs() <= 1.0, "{r:?}");
        assert!(((area.y1 - r.y1) - M.pt(8.0)).abs() < 0.5, "{r:?}");
        assert!((r.h() - (M.cell_h + M.pt(8.0))).abs() < 0.5);
        // A sheet narrower than the text: the pill stays inside it.
        let narrow = rect(0.0, 0.0, 100.0, 300.0);
        let r = toast_rect(&narrow, 40, &M);
        assert!(r.x0 >= narrow.x0 && r.x1 <= narrow.x1, "{r:?}");
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp, reason = "exact alpha values in tests")]
mod tab_bar_tests {
    use super::*;
    use crate::window::ChromeItem;

    const M: Metrics = Metrics {
        scale: 2.0,
        cell_w: 18.0,
        cell_h: 38.0,
    };

    fn spec(active: bool) -> TabBarSpec {
        TabBarSpec {
            bar: rect(0.0, 0.0, 800.0, 60.0),
            paper: 0xEA_DB_D0,
            ink: 0x1A_12_10,
            tabs: vec![TabSpec {
                rect: rect(0.0, 0.0, 300.0, 60.0),
                close: rect(250.0, 10.0, 290.0, 50.0),
                label: "zsh".to_owned(),
                active,
                hover: false,
                dot: Some(tab_dot_ink(Scheme::Paper, false)),
            }],
        }
    }

    /// D295: the inactive label is at density 0.92, the active label is bold, and the dot and
    /// the close glyph are lit (D296).
    #[test]
    fn tab_labels_follow_the_aa_values_and_the_dot_is_lit() {
        let mut ch = Chrome::new();
        tab_bar(&mut ch, &M, &spec(false));
        let label = ch
            .items
            .iter()
            .find_map(|i| match i {
                ChromeItem::Text(t) if t.text == "zsh" => Some(t.clone()),
                _ => None,
            })
            .expect("label");
        assert!(!label.bold);
        assert!((label.colour[3] - TAB_LABEL_DENSITY).abs() < 1e-6);
        assert!(ch.items.iter().all(|i| match i {
            ChromeItem::Rect(r) => r.lit,
            ChromeItem::Text(t) => t.lit,
            ChromeItem::Clip(_) | ChromeItem::Over => true,
        }));

        let mut ch = Chrome::new();
        tab_bar(&mut ch, &M, &spec(true));
        let label = ch
            .items
            .iter()
            .find_map(|i| match i {
                ChromeItem::Text(t) if t.text == "zsh" => Some(t.clone()),
                _ => None,
            })
            .expect("label");
        assert!(label.bold);
        assert!((label.colour[3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn tab_dots_use_the_palette_red_for_bell_and_yellow_for_activity() {
        use crate::model::palette::NIGHT_INK_PALETTE;
        assert_eq!(tab_dot_ink(Scheme::Paper, true), 0x008A_2216);
        assert_eq!(tab_dot_ink(Scheme::Paper, false), 0x006A_4A12);
        assert_eq!(tab_dot_ink(Scheme::Night, true), NIGHT_INK_PALETTE[1]);
        assert_eq!(tab_dot_ink(Scheme::Night, false), NIGHT_INK_PALETTE[3]);
    }

    /// Labels and dots on the tab pills of every ready-made theme, in full light.
    #[test]
    fn tabs_read_in_every_ready_made_theme() {
        use crate::model::color::{contrast, hex, luminance, mul};
        use crate::model::ready::READY;
        for t in &READY {
            let inks = Inks {
                scheme: t.scheme,
                ready: Some(t),
            };
            let (active, hover, inactive) = pill_factors(inks);
            for light in [Some(t.light), t.light_right]
                .into_iter()
                .flatten()
                .map(hex)
            {
                for (k, density) in [(active, 1.0), (hover, 1.0), (inactive, TAB_LABEL_DENSITY)] {
                    let pill = luminance(mul(hex(t.paper).map(|c| c * k), light));
                    let ink = luminance(mul(hex(t.ink), light));
                    let label = density * ink + (1.0 - density) * pill;
                    let c = contrast(pill, label);
                    assert!(c >= 4.5, "{} label x{k}: {c:.2}", t.name);
                    for bell in [true, false] {
                        let dot = luminance(mul(hex(tab_dot_ink(inks, bell)), light));
                        let c = contrast(pill, dot);
                        assert!(c >= 3.0, "{} dot x{k}: {c:.2}", t.name);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tab_overflow_tests {
    use super::*;
    use crate::window::ChromeItem;

    const M: Metrics = Metrics {
        scale: 2.0,
        cell_w: 18.0,
        cell_h: 38.0,
    };

    /// A narrow window: the last tab runs past the bar's right edge (400 px). Its label is
    /// clipped to the bar with an ellipsis, its close button is not drawn, and a tab that
    /// starts past the edge is not drawn at all.
    #[test]
    fn a_tab_past_the_bar_edge_is_clipped_to_the_bar() {
        let spec = TabBarSpec {
            bar: rect(0.0, 0.0, 400.0, 60.0),
            paper: 0xEA_DB_D0,
            ink: 0x1A_12_10,
            tabs: vec![
                TabSpec {
                    rect: rect(0.0, 0.0, 200.0, 60.0),
                    close: rect(150.0, 10.0, 190.0, 50.0),
                    label: "zsh".to_owned(),
                    active: false,
                    hover: false,
                    dot: None,
                },
                TabSpec {
                    rect: rect(300.0, 0.0, 600.0, 60.0),
                    close: rect(550.0, 10.0, 590.0, 50.0),
                    label: "deploy-production-worker".to_owned(),
                    active: true,
                    hover: false,
                    dot: None,
                },
                TabSpec {
                    rect: rect(620.0, 0.0, 900.0, 60.0),
                    close: rect(860.0, 10.0, 890.0, 50.0),
                    label: "beyond".to_owned(),
                    active: false,
                    hover: false,
                    dot: None,
                },
            ],
        };
        let mut ch = Chrome::new();
        tab_bar(&mut ch, &M, &spec);
        let texts: Vec<&ChromeText> = ch
            .items
            .iter()
            .filter_map(|i| match i {
                ChromeItem::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        let deploy = texts
            .iter()
            .find(|t| t.text.starts_with("deploy"))
            .expect("label");
        let cols = deploy.max_cols.expect("clipped label");
        assert!(deploy.x + cols as f32 * M.cell_w <= 400.0);
        assert!(texts.iter().all(|t| t.text != "beyond"));
        assert!(!texts.iter().any(|t| t.text == "x"));
        for i in &ch.items {
            if let ChromeItem::Rect(r) = i {
                assert!(r.rect.x1 <= 400.0, "{:?} leaves the bar", r.rect);
            }
        }
    }
}

#[cfg(test)]
mod clip_tests {
    use super::*;

    #[test]
    fn clip_scissor_stays_inside_the_target() {
        // Inside: exact.
        assert_eq!(
            clip_scissor([10.0, 20.0, 110.0, 70.0], 400, 300),
            Some((10, 20, 100, 50))
        );
        // Past the right edge: clamped to the target.
        assert_eq!(
            clip_scissor([350.0, 0.0, 900.0, 10.0], 400, 300),
            Some((350, 0, 50, 10))
        );
        // Starts at or past the edge: nothing to draw (no scissor of width 1 beyond the target).
        assert_eq!(clip_scissor([400.0, 0.0, 500.0, 10.0], 400, 300), None);
        assert_eq!(clip_scissor([0.0, 300.0, 10.0, 320.0], 400, 300), None);
        // Empty or negative clips draw nothing.
        assert_eq!(clip_scissor([5.0, 5.0, 5.0, 9.0], 400, 300), None);
        // Whatever the input, x + w and y + h never exceed the target.
        for x0 in [-5.0_f32, 0.0, 120.0, 399.0, 1000.0] {
            for x1 in [x0 - 3.0, x0, x0 + 1.0, 500.0, 5000.0] {
                if let Some((x, _, w, _)) = clip_scissor([x0, 0.0, x1, 300.0], 400, 300) {
                    assert!(x + w <= 400, "x {x} w {w}");
                }
            }
        }
    }

    /// `contrast_shift` (the CPU mirror of the shader's adaptive rain colour) reaches the
    /// ratio on dark and light paper, keeps the colour blue, and leaves a colour that already
    /// has the contrast alone.
    /// The lamp game's bullets: unlit, never hidden under the lamp, with only a ratio.
    #[test]
    fn a_contrast_disc_is_unlit_shown_everywhere_and_carries_its_ratio() {
        let mut ch = Chrome::new();
        disc_contrast(&mut ch, 10.0, 10.0, 6.0, colour(0xF2_A3_3A, 1.0, 1.0), 4.5);
        let crate::window::ChromeItem::Rect(r) = &ch.items[0] else {
            panic!("a rect");
        };
        assert!(!r.lit && !r.shade);
        assert!((r.radius - 3.0).abs() < 1e-6);
        let f = r.floor.expect("a ratio");
        assert!((f.ratio - 4.5).abs() < 1e-6);
    }

    #[test]
    #[allow(clippy::float_cmp, reason = "exact white, black and unchanged colours")]
    fn contrast_shift_keeps_the_hue_and_reaches_the_ratio() {
        let deep = [0.018_f32, 0.117, 0.552]; // #2460C4
        let light = [0.392_f32, 0.630, 1.0]; // #A8D0FF
        let seen = |c: [f32; 3], a: f32, bg: f32| a * luma(c) + (1.0 - a) * bg;
        let ratio_of = |x: f32, bg: f32| (x.max(bg) + 0.05) / (x.min(bg) + 0.05);
        for c in [deep, light] {
            for bg in [0.0_f32, 0.02, 0.05, 0.1, 0.17, 0.2, 0.35, 0.6, 0.9] {
                for a in [0.85_f32, 0.5] {
                    let out = contrast_shift(c, a, bg, 3.0);
                    let got = ratio_of(seen(out, a, bg), bg);
                    // Near the knee a half-opaque element can run out of room: then it is
                    // white or black, the most contrast there is.
                    let capped = out == [1.0; 3] || out == [0.0; 3];
                    assert!(
                        got >= 3.0 - 1e-3 || capped,
                        "c {c:?} bg {bg} a {a}: ratio {got}"
                    );
                    assert!(out[2] >= out[1] && out[1] >= out[0], "not blue: {out:?}");
                }
            }
        }
        // Light rain on the night sheet already reads: unchanged.
        assert_eq!(contrast_shift(light, 0.85, 0.01, 3.0), light);
        // Deep blue on dark brown paper (the owner's report) turns lighter.
        let out = contrast_shift(deep, 0.85, 0.03, 3.0);
        assert!(luma(out) > luma(deep));
    }

    /// `floor_light` (the CPU mirror of the shader's floor) lifts a dim element to the lowest
    /// scalar that reaches the ratio, and leaves an element that already has it unchanged.
    #[test]
    #[allow(clippy::float_cmp, reason = "exact cap value")]
    fn floor_light_reaches_the_ratio_or_the_cap() {
        // Light mark on a dark lit background: the floor must lift it.
        let (bg_y, mark_y, light_y, ratio) = (0.02_f32, 0.8_f32, 1.0_f32, 3.0_f32);
        for lb in [0.05_f32, 0.2, 0.4, 0.7, 1.0] {
            let s = floor_light(lb, bg_y, mark_y, ratio, light_y);
            assert!(s >= lb && s <= 1.0);
            let bgl = bg_y * lb * light_y;
            let fg = mark_y * s * light_y;
            let got = (fg + 0.05) / (bgl + 0.05);
            if s < 1.0 {
                assert!(got >= ratio - 1e-3, "lb {lb}: got {got}");
            }
        }
        // Already bright enough: unchanged.
        assert_eq!(floor_light(1.0, bg_y, mark_y, ratio, light_y), 1.0);
        assert!((floor_light(0.9, 0.0, mark_y, ratio, light_y) - 0.9).abs() < 1e-6);
    }
}

#[cfg(test)]
mod narrow_tab_tests {
    use super::*;
    use crate::window::ChromeItem;

    const M: Metrics = Metrics {
        scale: 2.0,
        cell_w: 18.0,
        cell_h: 38.0,
    };

    /// One active tab of `width_pt` points on a bar 600 pt wide.
    fn one_tab(width_pt: f32) -> TabBarSpec {
        let w = width_pt * M.scale;
        TabBarSpec {
            bar: rect(0.0, 0.0, 1200.0, 60.0),
            paper: 0xEA_DB_D0,
            ink: 0x1A_12_10,
            tabs: vec![TabSpec {
                rect: rect(0.0, 0.0, w, 60.0),
                close: rect(w - 40.0, 10.0, w - 8.0, 50.0),
                label: "deploy-production".to_owned(),
                active: true,
                hover: false,
                dot: None,
            }],
        }
    }

    fn label_and_close(spec: &TabBarSpec) -> (Option<usize>, bool) {
        let mut ch = Chrome::new();
        tab_bar(&mut ch, &M, spec);
        let mut label_cols = None;
        let mut close = false;
        for i in &ch.items {
            if let ChromeItem::Text(t) = i {
                if t.text.starts_with("deploy") {
                    label_cols = t.max_cols;
                }
                if t.text == "x" {
                    close = true;
                }
            }
        }
        (label_cols, close)
    }

    /// At the app's 44 pt floor the close button is not drawn and the label keeps a non-empty
    /// width; at a normal width the active tab still shows its close button.
    #[test]
    fn narrow_tabs_give_the_label_the_width_and_wide_tabs_keep_the_close() {
        let (cols, close) = label_and_close(&one_tab(44.0));
        assert!(cols.is_some_and(|c| c >= 1), "label width {cols:?}");
        assert!(!close, "no close button below the threshold");

        let (cols, close) = label_and_close(&one_tab(150.0));
        assert!(close, "close button at a normal width");
        assert!(cols.is_some_and(|c| c >= 1));
    }
}

#[cfg(test)]
mod label_fit_tests {
    use super::*;

    #[test]
    fn a_labelled_tab_keeps_its_first_character() {
        // Wide: the label as it is, with the ellipsis at the limit.
        assert_eq!(label_fit("deploy", 10), ("deploy".to_owned(), 10));
        // Two columns: still an ellipsis.
        assert_eq!(
            label_fit("deploy-production", 2),
            ("deploy-production".to_owned(), 2)
        );
        // One or no column left: the first character alone, no ellipsis.
        assert_eq!(label_fit("deploy", 1), ("d".to_owned(), 1));
        assert_eq!(label_fit("deploy", 0), ("d".to_owned(), 1));
        // Empty label stays empty.
        assert_eq!(label_fit("", 0), (String::new(), 0));
    }

    /// At the app's 44 pt floor, with the activity dot, every labelled inactive tab still draws
    /// its first character and no ellipsis.
    #[test]
    fn narrow_tab_with_a_dot_draws_its_letter() {
        use crate::window::ChromeItem;
        let m = Metrics {
            scale: 2.0,
            cell_w: 18.0,
            cell_h: 38.0,
        };
        let w = 44.0 * m.scale;
        let spec = TabBarSpec {
            bar: rect(0.0, 0.0, 1200.0, 60.0),
            paper: 0xEA_DB_D0,
            ink: 0x1A_12_10,
            tabs: vec![TabSpec {
                rect: rect(0.0, 0.0, w, 60.0),
                close: rect(w - 40.0, 10.0, w - 8.0, 50.0),
                label: "api-server".to_owned(),
                active: false,
                hover: false,
                dot: Some(tab_dot_ink(Scheme::Paper, false)),
            }],
        };
        let mut ch = Chrome::new();
        tab_bar(&mut ch, &m, &spec);
        let label = ch
            .items
            .iter()
            .find_map(|i| match i {
                ChromeItem::Text(t) if t.text.starts_with('a') => Some(t.clone()),
                _ => None,
            })
            .expect("first character drawn");
        assert_eq!(label.text, "a");
        assert_eq!(label.max_cols, Some(1));
    }
}
