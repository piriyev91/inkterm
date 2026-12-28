//! The letter blast in a window (`docs/specs/letter-blast.md`): which letters a click hits, their
//! blank cells and their glyphs in the falling-glyph layer, the mouse, the game's own frames and
//! its drawing on the chrome layer. The motion is [`crate::blast`].

use super::{Win, rid};
use crate::blast::{Blast, Boom, COLUMN, Ground, Origin, RADIUS_CELLS, REST, chance};
use crate::convert;
use crate::fall::PaneGeo;
use crate::layout::tree::PaneId;
use crate::volley;
use inkterm_render::chrome::{self, Metrics};
use inkterm_render::fall_gpu::FallItem;
use inkterm_render::model::lamp::LampField;
use inkterm_render::model::look::LampModel;
use inkterm_render::wanderer::MAX_LIGHT;
use inkterm_render::window::Chrome;
use inkterm_term::{CellFlags, Snapshot};
use std::f32::consts::TAU;
use std::time::Instant;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton};
use winit::window::CursorIcon;

/// The ring around the pointer, on a dark dot each so that it shows on every sheet.
const RING: u32 = 0xE8_B4_5A;
const RING_BACK: u32 = 0x1E_18_15;
/// The ring while the held button fires.
const FIRING: u32 = 0xD4_56_2C;
/// The flash of a blast, its middle, its ring, its sparks and its smoke.
const FLASH: u32 = 0xFF_D2_5A;
const CORE: u32 = 0xFF_F4_C4;
const WAVE: u32 = 0xFF_D9_8A;
const SPARK: u32 = 0xE8_A1_3C;
const SMOKE: u32 = 0xE6_DA_CD;
/// How finely the snow's edge in the light is looked for (pt).
const LIT_STEP: f32 = 2.0;
/// The ring's fill shows only for a button that stays down (share of the wait).
const CHARGE_FROM: f32 = 0.12;

/// The window's side of the game.
#[derive(Debug, Default)]
pub(crate) struct BlastWin {
    pub(crate) game: Blast,
    /// When it was last stepped.
    at: Option<Instant>,
    /// The focused pane when it began.
    pane: Option<PaneId>,
    /// The pointer over the area (window pt).
    pointer: Option<[f32; 2]>,
    /// The geometry the letters of a pane left with.
    geos: Vec<(PaneId, PaneGeo)>,
    /// The letters as they are drawn.
    pub(super) items: Vec<FallItem>,
}

/// The middle of a cell in window points.
fn middle(g: &PaneGeo, row: usize, col: usize, wide: bool) -> [f32; 2] {
    let half = if wide { 1.0 } else { 0.5 };
    [
        (g.grid_x + (col as f32 + half) * g.cell_w) / g.scale,
        (g.grid_y + (row as f32 + 0.5) * g.cell_h) / g.scale,
    ]
}

/// How far a blast reaches in a pane (pt).
fn radius(g: &PaneGeo) -> f32 {
    RADIUS_CELLS * g.cell_w / g.scale
}

/// A character that can leave its cell (FR-LB-5).
fn visible(snap: &Snapshot, row: usize, col: usize) -> bool {
    const NONE: CellFlags = CellFlags(
        CellFlags::HIDDEN.0 | CellFlags::WIDE_CHAR_SPACER.0 | CellFlags::LEADING_WIDE_CHAR_SPACER.0,
    );
    snap.cell(row, col)
        .is_some_and(|c| !c.ch.is_whitespace() && !c.ch.is_control() && !c.flags.intersects(NONE))
        && !(snap.cursor.row == Some(row) && snap.cursor.col == col)
}

/// The cells of the page within `reach` (pt) of `at`: `(row, col, middle)`.
fn cells_near(
    snap: &Snapshot,
    g: &PaneGeo,
    at: [f32; 2],
    reach: f32,
) -> Vec<(usize, usize, [f32; 2])> {
    if !(g.cell_w > 0.0 && g.cell_h > 0.0) || snap.modes.reverse_video {
        return Vec::new();
    }
    let span = |p: f32, origin: f32, cell: f32, n: usize| {
        let a = ((p - reach) * g.scale - origin) / cell - 1.0;
        let b = ((p + reach) * g.scale - origin) / cell + 1.0;
        (a.max(0.0) as usize).min(n)..(b.max(0.0).ceil() as usize).min(n)
    };
    let mut out = Vec::new();
    for row in span(at[1], g.grid_y, g.cell_h, snap.rows.min(g.rows as usize)) {
        if !volley::shootable(snap, row, true) {
            continue;
        }
        let selected = volley::selected(snap, row);
        for col in span(at[0], g.grid_x, g.cell_w, snap.cols.min(g.cols as usize)) {
            if !visible(snap, row, col) || selected.as_ref().is_some_and(|s| s.contains(&col)) {
                continue;
            }
            let m = middle(g, row, col, is_wide(snap, row, col));
            if (m[0] - at[0]).hypot(m[1] - at[1]) <= reach {
                out.push((row, col, m));
            }
        }
    }
    out
}

fn is_wide(snap: &Snapshot, row: usize, col: usize) -> bool {
    snap.cell(row, col)
        .is_some_and(|c| c.flags.intersects(CellFlags::WIDE_CHAR))
}

impl Win {
    /// A game has the keys: the lamp game, the letter blast or the broken window.
    pub(crate) fn game_has_keys(&self) -> bool {
        self.game.owns_lamp() || self.blast.game.playing() || self.glass.playing()
    }

    /// Back to the terminal from whichever game is played.
    pub(crate) fn games_leave(&mut self) {
        if self.game.owns_lamp() {
            self.game_exit();
        }
        self.blast_exit();
        self.glass_exit();
    }

    /// "Letter blast" was picked: the carry ends, the lamp goes back to the cursor, the visitor
    /// leaves.
    pub(super) fn blast_start(&mut self, p: [f32; 2]) {
        let pn = self.panes.active_id();
        self.panes.at_mut(pn).pane.carry.end();
        self.return_lamp(pn);
        self.game.withdraw();
        self.wan_end(Instant::now());
        self.blast.game.start();
        self.blast.pane = Some(pn);
        self.blast.pointer = Some(p);
        self.set_region_icon(Some(CursorIcon::Crosshair));
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Ends the game; the letters fly home.
    pub(crate) fn blast_exit(&mut self) {
        if !self.blast.game.playing() {
            return;
        }
        self.blast.game.exit();
        self.blast.pane = None;
        self.blast.pointer = None;
        self.set_region_icon(None);
        self.wan_resume();
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// The game's next frame, on the weather's 1/60 s grid.
    pub(crate) fn blast_deadline(&self) -> Option<Instant> {
        self.blast
            .game
            .moving()
            .then(|| super::frame::weather_tick(self.sky_epoch, self.blast.at))
    }

    /// A mouse button while the game is played. Returns `true` when the game took it.
    pub(super) fn blast_mouse(
        &mut self,
        state: ElementState,
        button: MouseButton,
        pos: PhysicalPosition<f64>,
    ) -> bool {
        let at = self.game_point(pos);
        if state == ElementState::Released {
            let held = self.blast.game.charge().is_some();
            if button == MouseButton::Left {
                self.blast.game.release();
            }
            self.swallow_release = false;
            self.window.request_redraw();
            return held || at.is_some();
        }
        let Some(p) = at else {
            return false;
        };
        if button == MouseButton::Left {
            self.blast.pointer = Some(p);
            self.blast_fire(p);
            self.blast.game.hold();
            self.window.request_redraw();
        }
        true
    }

    /// The pointer moved while the game is played: the ring follows it.
    pub(super) fn blast_moved(&mut self, pos: PhysicalPosition<f64>) -> bool {
        let at = self.game_point(pos);
        if at != self.blast.pointer {
            self.blast.pointer = at;
            self.force_frame = true;
            self.window.request_redraw();
        }
        self.set_region_icon(at.map(|_| CursorIcon::Crosshair));
        at.is_some() || self.blast.game.charge().is_some()
    }

    /// A blast at `p` (window pt): the letters around it leave their cells.
    fn blast_fire(&mut self, p: [f32; 2]) {
        let s = self.panes.active().geo.scale.max(0.5);
        let hit = self
            .model
            .hit(f64::from(p[0] * s), f64::from(p[1] * s))
            .and_then(|id| Some((id, PaneGeo::of(&self.slot_geo(id)?.0))));
        let Some((id, geo)) = hit else {
            let reach = radius(&PaneGeo::of(&self.panes.active().geo));
            self.blast.game.boom(p, reach);
            return;
        };
        let reach = radius(&geo);
        if !self.letters_may(id) {
            self.blast.game.boom(p, reach);
            return;
        }
        let mut near = self
            .pane_ref(id)
            .map_or_else(Vec::new, |pane| cells_near(&pane.snap, &geo, p, reach));
        near.retain(|&(row, col, _)| !self.blast.game.away(id, row).any(|c| c == col));
        near.truncate(self.blast.game.room());
        let mut fresh = Vec::new();
        for (row, col, home) in near {
            let from = self.pane_ref(id).and_then(|pane| {
                let line = convert::line_id(pane.snap.lines.get(row)?.id);
                Some((line, pane.snap.cell(row, col)?.ch))
            });
            if let Some((line, ch)) = from
                && let Some(glyph) = self.letter_glyph(id, row, col)
            {
                fresh.push(Origin {
                    pane: id,
                    line,
                    row,
                    col,
                    ch,
                    home,
                    glyph,
                });
            }
        }
        let ground = self.blast_ground(id, &geo);
        self.blast.game.fire(p, reach, &ground, &fresh);
        if !self.blast.geos.iter().any(|(pane, _)| *pane == id) {
            self.blast.geos.push((id, geo));
        }
        for row in self.blast.game.rows(id) {
            self.draw_row(id, row);
        }
        // The renderer keeps only the glyphs it is told to draw.
        self.blast_items();
        self.hand_fall();
        self.force_frame = true;
    }

    /// The floor of a pane, on the weather's snow where some lies.
    fn blast_ground(&self, pane: PaneId, geo: &PaneGeo) -> Ground {
        let a = volley::anchor(geo);
        let left = geo.sheet_x / geo.scale;
        let width = geo.sheet_w / geo.scale;
        let columns = (width / COLUMN).ceil().max(1.0) as usize;
        let bottom = a.bottom as f32;
        let snow = self.sky.lies();
        // The snow shows only where the lamp does not light the sheet: in the light a letter
        // falls on until it meets the snow at the edge of the cone.
        let lamp = snow
            .then(|| self.slot_geo(pane))
            .flatten()
            .map(|g| (LampField::new(&g.0, &self.eff()), self.window_light()));
        let lit = |x: f32, y: f32| {
            let p = [x * geo.scale, y * geo.scale];
            lamp.as_ref()
                .is_some_and(|(f, state)| f.on && f.light(state, p) * f.vignette(p) > MAX_LIGHT)
        };
        let floor = (0..columns)
            .map(|k| {
                let x = left + (k as f32 + 0.5) * COLUMN;
                let mut y = bottom;
                if snow {
                    y += self.snow_under(&a, f64::from(geo.scale), f64::from(x)) as f32;
                    while y < bottom && lit(x, y) {
                        y = (y + LIT_STEP).min(bottom);
                    }
                }
                y - REST
            })
            .collect();
        Ground {
            pane,
            left,
            right: left + width,
            floor,
        }
    }

    /// One frame of the game: ends it when it has lost its place, fires for a held button, moves
    /// the letters and gives the renderer the glyphs. Returns whether a frame has to be drawn.
    pub(crate) fn blast_frame(&mut self, now: Instant) -> bool {
        if self.blast.game.is_idle() {
            return false;
        }
        let lamp = !self.look.plain && self.eff().lamp.model == LampModel::Bottom;
        if self.blast.game.playing() && (!lamp || self.blast.pane != Some(self.panes.active_id())) {
            self.blast_exit();
        }
        if !self.focused {
            self.blast.game.release();
        }
        let shown = self.visible_panes();
        for id in self.blast.game.panes() {
            let geo = self.slot_geo(id).map(|g| PaneGeo::of(&g.0));
            let left = self.blast.geos.iter().find(|(p, _)| *p == id);
            let same = geo.is_some() && geo == left.map(|(_, g)| *g);
            if !same || !shown.contains(&id) || self.look.plain || !self.letters_may(id) {
                self.blast_drop(id);
            }
        }
        let moving = self.blast.game.moving();
        let dt = self
            .blast
            .at
            .filter(|_| moving)
            .map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32());
        for _ in 0..self.blast.game.hold_step(dt) {
            if let Some(p) = self.blast.pointer {
                self.blast_fire(p);
            }
        }
        let grounds: Vec<Ground> = self
            .blast
            .geos
            .iter()
            .map(|(id, geo)| self.blast_ground(*id, geo))
            .collect();
        for (id, row) in self.blast.game.step(dt, &grounds) {
            self.draw_row(id, row);
        }
        self.blast.at = self.blast.game.moving().then_some(now);
        let panes = self.blast.game.panes();
        self.blast.geos.retain(|(id, _)| panes.contains(id));
        let before = std::mem::take(&mut self.blast.items);
        self.blast_items();
        let changed = before != self.blast.items;
        if changed {
            self.hand_fall();
        }
        if self.blast.game.is_idle() {
            // The visitors may come again.
            self.wan_resume();
        }
        moving || changed
    }

    /// Where the renderer draws the letters.
    fn blast_items(&mut self) {
        let geos = &self.blast.geos;
        self.blast.items = self
            .blast
            .game
            .letters()
            .iter()
            .filter_map(|l| {
                let scale = geos.iter().find(|(id, _)| *id == l.pane)?.1.scale;
                Some(FallItem {
                    pane: rid(l.pane),
                    x: l.at[0] * scale,
                    y: l.at[1] * scale,
                    rotation: l.turn.to_radians(),
                    opacity: 1.0,
                    glyph: l.glyph,
                })
            })
            .collect();
    }

    /// The letters of pane `id` are back in their cells at once.
    fn blast_drop(&mut self, id: PaneId) {
        let rows = self.blast.game.rows(id);
        self.blast.game.follow(id, |_| None);
        self.blast.geos.retain(|(pane, _)| *pane != id);
        if self.visible_panes().contains(&id) {
            for row in rows {
                self.draw_row(id, row);
            }
        } else if let Some(pane) = self.pane_mut(id) {
            (pane.snapshot_due, pane.reconvert) = (true, true);
        }
        self.force_frame = true;
    }

    /// Every letter is back in its cell at once: the renderer has lost their glyphs.
    pub(crate) fn blast_drop_all(&mut self) {
        for id in self.blast.game.panes() {
            self.blast_drop(id);
        }
        self.blast.items.clear();
    }

    /// The page of pane `id` changed: a letter follows its line and gives way to a new text
    /// (FR-LB-6).
    pub(crate) fn blast_changed(&mut self, id: PaneId) {
        if !self.blast.game.letters().iter().any(|l| l.pane == id) {
            return;
        }
        let geo = self.blast.geos.iter().find(|(p, _)| *p == id).map(|g| g.1);
        let (Some(geo), Some(slot)) = (geo, self.panes.get(id)) else {
            return;
        };
        let snap = &slot.pane.snap;
        let rows: std::collections::HashMap<u64, usize> = snap
            .lines
            .iter()
            .enumerate()
            .map(|(row, l)| (convert::line_id(l.id), row))
            .collect();
        self.blast.game.follow(id, |l| {
            let row = *rows.get(&l.line)?;
            snap.cell(row, l.col).filter(|c| c.ch == l.ch)?;
            Some((row, middle(&geo, row, l.col, is_wide(snap, row, l.col))))
        });
        for row in self.blast.game.rows(id) {
            self.draw_row(id, row);
        }
        self.blast_items();
        self.hand_fall();
    }

    /// The game's layer: the blasts, the ring around the pointer and the line in the title strip.
    pub(crate) fn blast_chrome(&self, ch: &mut Chrome, m: &Metrics) {
        for b in self.blast.game.booms() {
            boom(ch, m.scale, b);
        }
        if !self.blast.game.playing() {
            return;
        }
        if let Some(p) = self.blast.pointer {
            let charge = self.blast.game.charge().unwrap_or(0.0);
            let reach = RADIUS_CELLS * m.cell_w / m.scale;
            ring(ch, m.scale, p, reach, charge);
        }
        self.blast_line(ch, m);
    }
}

/// The dotted ring; `charge` of it is thick while the button is held.
fn ring(ch: &mut Chrome, s: f32, p: [f32; 2], reach: f32, charge: f32) {
    let n = ((TAU * reach / 6.0).round() as usize).max(12);
    let colour = if charge >= 1.0 { FIRING } else { RING };
    for i in 0..n {
        let u = i as f32 / n as f32;
        let (sin, cos) = (u * TAU).sin_cos();
        let (x, y) = ((p[0] + reach * sin) * s, (p[1] - reach * cos) * s);
        let full = charge > CHARGE_FROM && u < (charge - CHARGE_FROM) / (1.0 - CHARGE_FROM);
        let d = if full { 4.0 } else { 2.0 };
        let back = chrome::colour(RING_BACK, 1.0, 0.55);
        chrome::disc(ch, x, y, (d + 1.6) * s, back);
        chrome::disc(ch, x, y, d * s, chrome::colour(colour, 1.0, 1.0));
    }
    chrome::disc(
        ch,
        p[0] * s,
        p[1] * s,
        3.6 * s,
        chrome::colour(RING, 1.0, 1.0),
    );
}

/// One blast: flash, wave, sparks, smoke.
fn boom(ch: &mut Chrome, s: f32, b: &Boom) {
    let r = |i: u64| chance(b.id, 77 + i);
    let k = b.radius / 21.0;
    let mut dot = |x: f32, y: f32, d: f32, c: u32, a: f32| {
        chrome::disc(ch, x * s, y * s, d * s, chrome::colour(c, 1.0, a));
    };
    let at = |w: f32, d: f32| (b.at[0] + d * w.cos(), b.at[1] + d * w.sin());
    for i in 0..9_u64 {
        let u = b.age / (0.6 + 0.6 * r(i));
        if u < 1.0 {
            let (x, y) = at(
                i as f32 / 9.0 * TAU,
                b.radius * 0.55 * (1.0 - (1.0 - u).powi(3)),
            );
            let y = b.at[1] + (y - b.at[1]) * 0.7 - 24.0 * u;
            dot(x, y, (5.0 + 10.0 * u) * k, SMOKE, 0.42 * (1.0 - u));
        }
    }
    let u = b.age / 0.32;
    if u < 1.0 {
        let d = b.radius * 1.15 * (1.0 - (1.0 - u).powi(3));
        let n = ((TAU * d / 2.0) as usize).clamp(12, 90);
        for i in 0..n {
            let (x, y) = at(i as f32 / n as f32 * TAU, d);
            dot(x, y, 3.0 * (1.0 - u) + 0.6, WAVE, 0.8 * (1.0 - u));
        }
    }
    for i in 0..12_u64 {
        let u = b.age / (0.25 + 0.25 * r(20 + i));
        if u < 1.0 {
            let w = i as f32 / 12.0 * TAU + r(40 + i);
            let far = b.radius * 1.5 * (1.0 - (1.0 - u) * (1.0 - u));
            for tail in 0..4 {
                let (x, y) = at(w, (far - 2.0 * tail as f32 * (1.0 - u)).max(0.0));
                let c = if i % 3 == 0 { FIRING } else { SPARK };
                dot(x, y + 90.0 * b.age * b.age, 2.0, c, 1.0 - u);
            }
        }
    }
    if b.age < 0.1 {
        let a = 1.0 - b.age / 0.14;
        for i in 0..10_u64 {
            let w = i as f32 / 10.0 * TAU + r(60);
            let far = (12.0 + 5.0 * r(61 + i)) * k;
            for j in 0..6 {
                let v = j as f32 / 5.0;
                let (x, y) = at(w, far * v);
                dot(x, y, (6.0 - 4.4 * v) * k, FLASH, a);
            }
        }
        dot(b.at[0], b.at[1], 11.0 * k, CORE, a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_term::{SelectionKind, Side, TermSize, Terminal, TerminalConfig, ViewportPoint};

    /// Cells of 9 x 19 pt from the origin.
    fn geo() -> PaneGeo {
        PaneGeo {
            scale: 2.0,
            sheet_x: 0.0,
            sheet_y: 0.0,
            sheet_w: 720.0,
            sheet_h: 400.0,
            grid_x: 0.0,
            grid_y: 0.0,
            cell_w: 18.0,
            cell_h: 38.0,
            cols: 40,
            rows: 10,
        }
    }

    fn term(text: &str) -> Terminal {
        let t = Terminal::headless(TermSize::new(10, 40), TerminalConfig::default());
        t.feed(text.as_bytes());
        t
    }

    fn near(t: &Terminal, at: [f32; 2]) -> Vec<(usize, usize)> {
        let g = geo();
        cells_near(&t.snapshot(), &g, at, radius(&g))
            .into_iter()
            .map(|(row, col, _)| (row, col))
            .collect()
    }

    fn page() -> String {
        ["{}[]()<>;:.,-+=*/|&abcdefghijklmnopqrst"; 9].join("\r\n")
    }

    #[test]
    fn a_blast_takes_every_character_within_its_circle() {
        assert!((radius(&geo()) - 21.0).abs() < 1e-4);
        // The middle of row 4, column 10.
        let got = near(&term(&page()), [94.5, 85.5]);
        assert_eq!(
            got,
            [(3, 10), (4, 8), (4, 9), (4, 10), (4, 11), (4, 12), (5, 10)]
        );
        // The edges of the page and far outside it.
        assert_eq!(near(&term(&page()), [0.0, 0.0]), [(0, 0), (0, 1)]);
        assert_eq!(near(&term(&page()), [-90.0, 5000.0]), []);
        // Spaces do not fly.
        assert_eq!(near(&term("a    b"), [18.0, 9.5]), [(0, 0)]);
    }

    #[test]
    fn hidden_selected_and_reversed_cells_stay() {
        let at = [94.5, 9.5];
        assert_eq!(near(&term("\x1b[8maaaaaaaaaaaaaaaaaaaa"), at), []);
        let rev = term(&format!("{}\x1b[?5h", page()));
        assert_eq!(near(&rev, at), []);
        // Colours, a background and an underline fly.
        let marked = term("\x1b[1;4;31;44maaaaaaaaaaaaaaaaaaaa");
        assert_eq!(near(&marked, at).len(), 5);
        // The cursor's cell.
        let cur = term(&format!("{}\x1b[1;11H", page()));
        assert!(!near(&cur, at).contains(&(0, 10)) && near(&cur, at).contains(&(0, 9)));
        let sel = term(&page());
        sel.start_selection(
            SelectionKind::Simple,
            ViewportPoint { row: 0, col: 0 },
            Side::Left,
        );
        sel.update_selection(ViewportPoint { row: 0, col: 39 }, Side::Right);
        assert!(near(&sel, at).iter().all(|&(row, _)| row == 1));
    }

    #[test]
    fn a_wide_character_leaves_once_from_its_middle() {
        let t = term("\u{4f60}\u{597d}");
        let g = geo();
        let got = cells_near(&t.snapshot(), &g, [9.0, 9.5], 10.0);
        assert_eq!(got, [(0, 0, [9.0, 9.5])]);
    }
}
