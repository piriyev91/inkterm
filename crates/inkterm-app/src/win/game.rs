//! The lamp game in a window (`docs/specs/lamp-game.md`): the Start button while the bottom
//! lamp is carried, the pointer, keys and lamp pose while playing, the game's own frames and
//! its drawing on the chrome layer. The simulation is [`crate::game`].

use super::Win;
use crate::game::{
    self, AIM_MAX, BIT_LIFE, Button, FIRE_EVERY, GUN_REACH_PT, GUN_START_PT, Game, Phase,
};
use crate::layout::tree::PaneId;
use inkterm_render::chrome::{self, Metrics};
use inkterm_render::model::geometry::Rect;
use inkterm_render::model::lamp::Beam;
use inkterm_render::model::look::LampModel;
use inkterm_render::skin::{LampTarget, Transition};
use inkterm_render::window::{Chrome, ChromeText};
use std::time::Instant;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton};
use winit::window::CursorIcon;

/// Panel of the game's pills (sRGB).
const PANEL: u32 = 0x1E_18_15;
/// Ring of the buttons.
const RING: u32 = 0xE8_B4_5A;
/// Text of the pills.
const CREAM: u32 = 0xE6_DA_C6;
/// Body of the gun.
const GUN: u32 = 0x6A_58_4A;
/// Barrel of the gun.
const BARREL: u32 = 0x2A_20_1B;
/// Bullets and the gun's sight.
const AMBER: u32 = 0xF2_A3_3A;
/// Contrast of the bullets against the paper behind them (lighter in the dark, darker in the
/// beam).
const BULLET_CONTRAST: f32 = 4.5;
/// The muzzle flash.
const FLASH: u32 = 0xFF_D2_7A;
/// The lives.
const HEART: u32 = 0xE5_48_4D;
/// The dimming over a finished game.
const DIM: u32 = 0x14_10_0E;
/// The lamp never rises closer than this to the top of the area while playing (pt).
const LAMP_TOP_PT: f32 = 80.0;
/// A press this close to the fixture grabs the playing lamp (pt).
const GRAB_PT: f32 = 40.0;

/// `r` in points scaled to px.
fn px(r: &Rect, s: f32) -> Rect {
    Rect {
        x0: r.x0 * s,
        y0: r.y0 * s,
        x1: r.x1 * s,
        y1: r.y1 * s,
    }
}

fn grow(r: &Rect, d: f32) -> Rect {
    Rect {
        x0: r.x0 - d,
        y0: r.y0 - d,
        x1: r.x1 + d,
        y1: r.y1 + d,
    }
}

impl Win {
    /// The game can be offered: the bottom lamp is on and carried in a lit window.
    fn game_eligible(&self) -> bool {
        let eff = self.eff();
        self.carry_enabled() && !self.look.plain && eff.lamp.model == LampModel::Bottom
    }

    /// The game's area in points (the weather's: the content below the title strip).
    pub(super) fn game_area(&self) -> Option<Rect> {
        let s = self.panes.active().geo.scale.max(0.5);
        self.weather_area().map(|a| Rect {
            x0: a.x0 / s,
            y0: a.y0 / s,
            x1: a.x1 / s,
            y1: a.y1 / s,
        })
    }

    /// The title strip above the area (points), where the score line goes so it never covers
    /// the terminal's first rows; `None` when the window has none (tab bar, full screen).
    fn game_strip(&self) -> Option<Rect> {
        let s = self.panes.active().geo.scale.max(0.5);
        let (a, top) = self.content_area()?;
        (top - a.y0 >= 20.0 * s).then(|| Rect {
            x0: a.x0 / s,
            y0: a.y0 / s,
            x1: a.x1 / s,
            y1: top / s,
        })
    }

    /// `pos` in points when it is over the game's area and nothing else has it.
    pub(super) fn game_point(&self, pos: PhysicalPosition<f64>) -> Option<[f32; 2]> {
        let area = self.game_area()?;
        let s = self.panes.active().geo.scale.max(0.5);
        let p = [pos.x as f32 / s, pos.y as f32 / s];
        let inside = p[0] >= area.x0 && p[0] < area.x1 && p[1] >= area.y0 && p[1] < area.y1;
        (inside && !self.game_off_field(pos)).then_some(p)
    }

    /// The offer's button number `i` (pt) while the lamp is carried, and where it was just after
    /// (`win/window_e2e.rs`).
    #[cfg(feature = "e2e-hooks")]
    pub(super) fn offer_button(&self, i: usize) -> Option<Rect> {
        let area = self.game_area()?;
        let there =
            self.game.phase() == Phase::Offer || self.blast.game.playing() || self.glass.playing();
        there.then(|| game::offer_rects(&area)[i])
    }

    /// The letter blast's line, where the lamp game has its score.
    pub(super) fn blast_line(&self, ch: &mut Chrome, m: &Metrics) {
        let Some(area) = self.game_area() else {
            return;
        };
        let s = m.scale;
        let strip = self.game_strip();
        let mut r = hud_rect(m, &area, strip.as_ref());
        if let Some(pill) = self.games_pill().filter(|_| strip.is_some()) {
            r.x1 = r.x1.min(pill.x0 - 8.0 * s);
        }
        let width = |t: &str| t.chars().count() as f32 * m.cell_w;
        let away = format!("Letter blast   {} down", self.blast.game.letters().len());
        let help = "Click: blast   Hold: rapid   Esc: back";
        let pad = 14.0 * s;
        if r.w() < width(&away) + 2.0 * pad {
            return;
        }
        chrome::bar(ch, r, r.h() / 2.0, chrome::colour(PANEL, 1.0, 0.85));
        let y = r.y0 + (r.h() - m.cell_h) / 2.0;
        let cream = chrome::colour(CREAM, 1.0, 1.0);
        text_at(ch, r.x0 + pad, y, &away, cream);
        if r.w() >= width(&away) + width(help) + 4.0 * pad {
            text_at(ch, r.x1 - pad - width(help), y, help, cream);
        }
    }

    /// The fixture as it is drawn now, in points.
    fn game_base(&self) -> [f32; 2] {
        let s = self.panes.active().geo.scale.max(0.5);
        let l = self.window_light();
        let o = if l.mix < 0.5 { l.a.origin } else { l.b.origin };
        [o[0] / s, o[1] / s]
    }

    /// The tab bar and the sidebar keep their own input over the game's area.
    fn game_off_field(&self, pos: PhysicalPosition<f64>) -> bool {
        self.model.in_tab_bar(pos.x, pos.y)
            || self.sidebar_hit(pos) != inkterm_workspace::Hit::Outside
    }

    /// Whether the game has the window's lamp (playing or game over).
    pub(crate) fn game_owns_lamp(&self, pn: PaneId) -> bool {
        self.game.owns_lamp() && self.game_pane == Some(pn)
    }

    /// The next frame of the game's own: on the weather's 1/60 s grid after its last step.
    pub(crate) fn game_deadline(&self) -> Option<Instant> {
        self.game
            .needs_frames()
            .then(|| super::frame::weather_tick(self.sky_epoch, self.game_at))
    }

    /// Before the frame's chrome is built: the Start button follows the carry, the game
    /// moves on to `now` and hands the renderer its beam.
    pub(crate) fn step_game(&mut self, now: Instant) {
        let eligible = self.game_eligible();
        #[cfg(feature = "e2e-hooks")]
        if self.game.phase() == Phase::Off
            && eligible
            && let Some(aim) = game_e2e::take()
        {
            self.game_start();
            let base = self.game_base();
            let d = game::aim_dir(aim);
            self.game
                .aim_at(base, [base[0] + d[0] * 100.0, base[1] + d[1] * 100.0]);
        }
        let held = self.panes.active().pane.carry.held();
        match self.game.phase() {
            Phase::Off
                if held && eligible && !self.blast.game.playing() && !self.glass.playing() =>
            {
                self.game.offer();
                self.game_hover = None;
            }
            Phase::Offer if !held || !eligible => {
                self.game.withdraw();
                self.game_hover = None;
            }
            Phase::Play | Phase::Over
                if !eligible || self.game_pane != Some(self.panes.active_id()) =>
            {
                self.game_exit();
            }
            _ => {}
        }
        self.game
            .set_paused(!self.focused || (self.occluded && !self.render_occluded));
        if self.game.needs_frames() {
            let dt = self
                .game_at
                .map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32());
            self.game_at = Some(now);
            if let Some(area) = self.game_area() {
                let base = self.game_base();
                self.game.step(dt, &area, base);
            }
        } else {
            self.game_at = None;
        }
        let beam = self.game.beam().map(|(mix, tilt)| Beam::game(mix, tilt));
        let beam = beam.or_else(|| self.point_beam());
        self.renderer.set_beam(beam);
    }

    /// Starts a game: the carry ends where it is (the lamp does not go back to the cursor),
    /// the lamp settles on the bottom edge under the pointer, Father Frost leaves.
    fn game_start(&mut self) {
        let pn = self.panes.active_id();
        self.panes.at_mut(pn).pane.carry.end();
        self.game.start(super::weather::seed_of_now());
        self.game_pane = Some(pn);
        self.game_drag = false;
        self.game_hover = None;
        self.game_at = None;
        self.wan_end(Instant::now());
        let x = self.game_base()[0] * self.panes.at(pn).geo.scale;
        self.game_place(pn, [x, f32::MAX]);
        self.set_region_icon(Some(CursorIcon::Crosshair));
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Back to the terminal: the lamp returns to the cursor, eased; Father Frost may come again.
    pub(crate) fn game_exit(&mut self) {
        self.game.exit();
        self.game_drag = false;
        self.game_hover = None;
        if let Some(pn) = self.game_pane.take()
            && self.panes.has(pn)
        {
            self.return_lamp(pn);
        }
        self.set_region_icon(None);
        self.wan_resume();
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Puts the playing lamp's fixture at `p` (window px), kept in the area and no higher than
    /// [`LAMP_TOP_PT`] under its top nor lower than the resting line of the area's bottom (the
    /// whole window's, so a focused upper pane does not keep the lamp out of the lower half).
    fn game_place(&mut self, pn: PaneId, p: [f32; 2]) {
        let Some(area) = self.weather_area() else {
            return;
        };
        let geo = self.panes.at(pn).geo;
        let s = geo.scale;
        let bottom = area.y1 - (geo.sheet.y1 - geo.fixture_y());
        let x = p[0].clamp(area.x0 + 30.0 * s, (area.x1 - 30.0 * s).max(area.x0));
        let y = p[1].clamp((area.y0 + LAMP_TOP_PT * s).min(bottom), bottom);
        let eff = self.eff();
        // A point target puts the bottom fixture 1.5 cell heights below it.
        let target = LampTarget::Point {
            x,
            y: y - 1.5 * geo.cell_h,
        };
        self.panes
            .at_mut(pn)
            .skin
            .move_target(&geo, &eff, target, Transition::Follow);
    }

    /// A mouse button while the game shows something. Returns `true` when the game took it.
    pub(crate) fn game_mouse(
        &mut self,
        state: ElementState,
        button: MouseButton,
        pos: PhysicalPosition<f64>,
    ) -> bool {
        if self.glass.playing() {
            // A broken window has nothing to click on.
            self.swallow_release = false;
            return true;
        }
        if self.blast.game.playing() {
            return self.blast_mouse(state, button, pos);
        }
        let Some(area) = self.game_area() else {
            return false;
        };
        let s = self.panes.active().geo.scale.max(0.5);
        let p = [pos.x as f32 / s, pos.y as f32 / s];
        let in_area = p[0] >= area.x0
            && p[0] < area.x1
            && p[1] >= area.y0
            && p[1] < area.y1
            && !self.game_off_field(pos);
        match self.game.phase() {
            Phase::Offer => {
                if state != ElementState::Pressed || button != MouseButton::Left {
                    return false;
                }
                match self.game.button_at(&area, p) {
                    Some(Button::Start) => self.game_start(),
                    Some(Button::Blast) => self.blast_start(p),
                    Some(Button::Break) => self.glass_start(p),
                    _ => return false,
                }
                self.swallow_release = true;
                true
            }
            Phase::Play | Phase::Over if in_area || self.game_drag => {
                if state == ElementState::Released {
                    self.game_drag = false;
                    return true;
                }
                if button != MouseButton::Left {
                    return true;
                }
                if self.game.button_at(&area, p) == Some(Button::Again) {
                    self.game.start(super::weather::seed_of_now());
                    self.game_at = None;
                    self.force_frame = true;
                    self.window.request_redraw();
                    return true;
                }
                // Only a press on the lamp grabs it; elsewhere the press does nothing.
                let base = self.game_base();
                if (p[0] - base[0]).hypot(p[1] - base[1]) <= GRAB_PT {
                    self.game_drag = true;
                    if let Some(pn) = self.game_pane {
                        self.game_place(pn, [pos.x as f32, pos.y as f32]);
                    }
                    self.window.request_redraw();
                }
                true
            }
            _ => false,
        }
    }

    /// The pointer moved. While playing the gun aims at it and a drag moves the lamp (the
    /// game takes the motion: `true`); with the Start or Play again button shown, its hover
    /// follows (`false`: the motion goes on, the carried lamp follows it).
    pub(crate) fn game_moved(&mut self, pos: PhysicalPosition<f64>) -> bool {
        if self.glass.playing() {
            return true;
        }
        if self.blast.game.playing() {
            return self.blast_moved(pos);
        }
        let Some(area) = self.game_area() else {
            return false;
        };
        let s = self.panes.active().geo.scale.max(0.5);
        let p = [pos.x as f32 / s, pos.y as f32 / s];
        let hover = self.game.button_at(&area, p);
        if hover != self.game_hover {
            self.game_hover = hover;
            self.force_frame = true;
            self.window.request_redraw();
        }
        if !self.game.owns_lamp() {
            return false;
        }
        let in_area = p[0] >= area.x0
            && p[0] < area.x1
            && p[1] >= area.y0
            && p[1] < area.y1
            && !self.game_off_field(pos);
        if !in_area && !self.game_drag {
            self.set_region_icon(None);
            return false;
        }
        if self.game_drag
            && let Some(pn) = self.game_pane
        {
            self.game_place(pn, [pos.x as f32, pos.y as f32]);
        }
        let base = self.game_base();
        self.game.aim_at(base, p);
        self.set_region_icon(Some(if hover.is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Crosshair
        }));
        self.window.request_redraw();
        true
    }

    /// The game's layer, over everything else of the chrome.
    pub(crate) fn game_chrome(&self, ch: &mut Chrome, m: &Metrics) {
        let Some(area) = self.game_area() else {
            return;
        };
        let g = &self.game;
        let s = m.scale;
        match g.phase() {
            Phase::Off => {}
            Phase::Offer => {
                let labels = [
                    ("Start game", Button::Start),
                    ("Letter blast", Button::Blast),
                    ("Break", Button::Break),
                ];
                for (r, (text, b)) in game::offer_rects(&area).iter().zip(labels) {
                    button(ch, m, &px(r, s), text, self.game_hover == Some(b));
                }
            }
            Phase::Play | Phase::Over => {
                let strip = self.game_strip();
                let hud_bottom = play_chrome(ch, m, g, &area, strip.as_ref(), self.game_base());
                if g.phase() == Phase::Over {
                    let hover = self.game_hover == Some(Button::Again);
                    over_chrome(ch, m, g, &area, hud_bottom.max(area.y0), hover);
                }
            }
        }
    }
}

/// A pill button with an amber ring.
fn button(ch: &mut Chrome, m: &Metrics, r: &Rect, label: &str, hover: bool) {
    let s = m.scale;
    let radius = r.h() / 2.0;
    let ring = if hover { 2.0 } else { 1.2 };
    chrome::bar(
        ch,
        grow(r, ring * s),
        radius + ring * s,
        chrome::colour(RING, 1.0, if hover { 1.0 } else { 0.85 }),
    );
    chrome::bar(ch, *r, radius, chrome::colour(PANEL, 1.0, 0.96));
    text_centred(ch, m, r, label, chrome::colour(CREAM, 1.0, 1.0));
}

/// A pill of text centred on `cx` with its top at `y` (px).
pub(super) fn label(ch: &mut Chrome, m: &Metrics, cx: f32, y: f32, s_: &str, alpha: f32) {
    let s = m.scale;
    let w = s_.chars().count() as f32 * m.cell_w + 24.0 * s;
    let h = m.cell_h + 12.0 * s;
    let r = Rect {
        x0: (cx - w / 2.0).round(),
        y0: y.round(),
        x1: (cx + w / 2.0).round(),
        y1: (y + h).round(),
    };
    chrome::bar(ch, r, h / 2.0, chrome::colour(PANEL, 1.0, 0.92 * alpha));
    text_centred(ch, m, &r, s_, chrome::colour(CREAM, 1.0, alpha));
}

fn text_at(ch: &mut Chrome, x: f32, y: f32, s: &str, colour: [f32; 4]) {
    ch.text(ChromeText {
        x: x.round(),
        y: y.round(),
        text: s.to_owned(),
        colour,
        lit: false,
        bold: false,
        max_cols: None,
    });
}

fn text_centred(ch: &mut Chrome, m: &Metrics, r: &Rect, s: &str, colour: [f32; 4]) {
    let w = s.chars().count() as f32 * m.cell_w;
    text_at(
        ch,
        r.x0 + (r.w() - w) / 2.0,
        r.y0 + (r.h() - m.cell_h) / 2.0,
        s,
        colour,
    );
}

/// Balloons, bullets, confetti, the gun and the score line.
/// Returns the bottom of the score line (pt).
fn play_chrome(
    ch: &mut Chrome,
    m: &Metrics,
    g: &Game,
    area: &Rect,
    strip: Option<&Rect>,
    base: [f32; 2],
) -> f32 {
    let s = m.scale;
    let t = g.time();
    for b in g.balloons() {
        let (x, y, r) = (b.x * s, b.y * s, b.r * s);
        let ry = r * game::ASPECT;
        // A new balloon fades in over its first 15 pt below the top edge.
        let fade = ((b.y - area.y0 - b.r * game::ASPECT) / 15.0).clamp(0.15, 1.0);
        // The string, swaying under the knot.
        for i in 1..=6 {
            let fi = i as f32;
            let wx = (t * 5.0 + b.ph + fi).sin() * 2.5 * s;
            chrome::disc(
                ch,
                x + wx,
                y + ry + 3.0 * s + fi * 4.5 * s,
                1.6 * s,
                chrome::colour(CREAM, 1.0, 0.55 * fade),
            );
        }
        let body = chrome::colour(b.colour, 1.0, fade);
        chrome::disc(ch, x, y + ry + 1.5 * s, 5.0 * s, body);
        chrome::bar(
            ch,
            Rect {
                x0: x - r,
                y0: y - ry,
                x1: x + r,
                y1: y + ry,
            },
            r,
            body,
        );
        chrome::disc(
            ch,
            x - 0.38 * r,
            y - 0.45 * ry,
            0.42 * r,
            chrome::colour(0xFF_FF_FF, 1.0, 0.45 * fade),
        );
    }
    for b in g.bullets() {
        chrome::disc_contrast(
            ch,
            b.x * s,
            b.y * s,
            7.0 * s,
            chrome::colour(AMBER, 1.0, 1.0),
            BULLET_CONTRAST,
        );
    }
    for b in g.bits() {
        let a = (b.life / BIT_LIFE).clamp(0.0, 1.0);
        let d = 3.0 * s;
        chrome::bar(
            ch,
            Rect {
                x0: b.x * s,
                y0: b.y * s,
                x1: b.x * s + d,
                y1: b.y * s + d,
            },
            0.0,
            chrome::colour(b.colour, 1.0, a),
        );
    }
    gun(ch, m, g, base);
    let hud_bottom = hud(ch, m, g, area, strip);
    if g.phase() == Phase::Play {
        let cx = f32::midpoint(area.x0, area.x1) * s;
        let cy = f32::midpoint(area.y0, area.y1) * s;
        if g.paused() {
            label(ch, m, cx, cy - 40.0 * s, "Paused", 1.0);
        } else if g.banner() > 0.0 {
            let a = (g.banner() / 0.5).min(1.0);
            label(ch, m, cx, cy - 40.0 * s, &format!("Level {}", g.level()), a);
        }
    }
    hud_bottom
}

/// The gun on the narrowed beam: a chain of discs from the fixture along the aim (the chrome
/// has no turned rectangles), the barrel, the sight and the flash of a shot.
fn gun(ch: &mut Chrome, m: &Metrics, g: &Game, base: [f32; 2]) {
    let s = m.scale;
    let a = ((g.sharp() - 0.5) * 2.0).clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let d = game::aim_dir(g.aim().clamp(-AIM_MAX, AIM_MAX));
    let at = |l: f32| [(base[0] + d[0] * l) * s, (base[1] + d[1] * l) * s];
    let barrel_from = GUN_REACH_PT - 12.0;
    let mut l = GUN_START_PT;
    while l <= barrel_from {
        let p = at(l);
        chrome::disc(ch, p[0], p[1], 9.0 * s, chrome::colour(GUN, 1.0, a));
        l += 3.0;
    }
    let mut l = barrel_from;
    while l <= GUN_REACH_PT {
        let p = at(l);
        chrome::disc(ch, p[0], p[1], 5.0 * s, chrome::colour(BARREL, 1.0, a));
        l += 2.0;
    }
    let sight = at(GUN_START_PT + 6.0);
    chrome::disc(
        ch,
        sight[0],
        sight[1],
        3.0 * s,
        chrome::colour(AMBER, 1.0, a),
    );
    if g.phase() == Phase::Play && g.since_shot() < FIRE_EVERY * 0.45 {
        let f = at(GUN_REACH_PT + 3.0);
        chrome::disc(ch, f[0], f[1], 7.0 * s, chrome::colour(FLASH, 1.0, a));
    }
}

/// Room left of the score line in the title strip for the window buttons (pt).
const TRAFFIC_LIGHTS_PT: f32 = 78.0;

/// Where a game's line goes (px): the title strip when the window has one (clear of the window
/// buttons), else the top of the area.
fn hud_rect(m: &Metrics, area: &Rect, strip: Option<&Rect>) -> Rect {
    let s = m.scale;
    let line = m.cell_h / s;
    match strip {
        Some(st) => {
            let h = (line + 8.0).min(st.h() - 4.0);
            let left = if st.x0 < 10.0 {
                st.x0 + TRAFFIC_LIGHTS_PT
            } else {
                st.x0 + 8.0
            };
            let y0 = st.y0 + (st.h() - h) / 2.0;
            Rect {
                x0: left * s,
                y0: y0 * s,
                x1: (st.x1 - 8.0) * s,
                y1: (y0 + h) * s,
            }
        }
        None => Rect {
            x0: (area.x0 + 8.0) * s,
            y0: (area.y0 + 6.0) * s,
            x1: (area.x1 - 8.0) * s,
            y1: (area.y0 + 6.0 + line + 10.0) * s,
        },
    }
}

/// The score line: score and best, level, lives. In the title strip when the window has one
/// (clear of the window buttons), else at the top of the area. Returns its bottom (pt).
fn hud(ch: &mut Chrome, m: &Metrics, g: &Game, area: &Rect, strip: Option<&Rect>) -> f32 {
    let s = m.scale;
    let r = hud_rect(m, area, strip);
    chrome::bar(ch, r, r.h() / 2.0, chrome::colour(PANEL, 1.0, 0.85));
    let y = r.y0 + (r.h() - m.cell_h) / 2.0;
    let cream = chrome::colour(CREAM, 1.0, 1.0);
    text_at(
        ch,
        r.x0 + 14.0 * s,
        y,
        &format!("score {}   best {}", g.score(), g.best().max(g.score())),
        cream,
    );
    let level = format!("level {}", g.level());
    let w = level.chars().count() as f32 * m.cell_w;
    text_at(ch, f32::midpoint(r.x0, r.x1) - w / 2.0, y, &level, cream);
    let hearts = 12.0 * s * f32::from(game::LIVES);
    let lw = 6.0 * m.cell_w;
    let x = r.x1 - 14.0 * s - hearts - lw;
    text_at(ch, x, y, "lives", cream);
    for i in 0..game::LIVES {
        let on = i < g.lives();
        chrome::disc(
            ch,
            x + lw + 6.0 * s + f32::from(i) * 12.0 * s,
            y + m.cell_h / 2.0,
            8.0 * s,
            chrome::colour(HEART, 1.0, if on { 1.0 } else { 0.25 }),
        );
    }
    r.y1 / s
}

/// The finished game: the area dims, the result and Play again.
fn over_chrome(ch: &mut Chrome, m: &Metrics, g: &Game, area: &Rect, top: f32, hover: bool) {
    let s = m.scale;
    chrome::bar(
        ch,
        px(&Rect { y0: top, ..*area }, s),
        0.0,
        chrome::colour(DIM, 1.0, 0.55),
    );
    let cx = f32::midpoint(area.x0, area.x1) * s;
    let cy = f32::midpoint(area.y0, area.y1) * s;
    label(
        ch,
        m,
        cx,
        cy - 40.0 * s,
        &format!(
            "Game over: score {}, level {}, best {}",
            g.score(),
            g.level(),
            g.best()
        ),
        1.0,
    );
    button(ch, m, &px(&game::again_rect(area), s), "Play again", hover);
    let hint = "Esc: back to the terminal";
    let w = hint.chars().count() as f32 * m.cell_w;
    let r = px(&game::again_rect(area), s);
    text_at(
        ch,
        cx - w / 2.0,
        r.y1 + 12.0 * s,
        hint,
        chrome::colour(CREAM, 1.0, 0.8),
    );
}

/// Hook `INKTERM_GAME_E2E=<aim>` (builds with `e2e-hooks` only; demos and captures): the first
/// window that can play starts a game at once, its gun turned `<aim>` radians off up (positive
/// to the right). Nothing is read from or written to the config file for it.
#[cfg(feature = "e2e-hooks")]
mod game_e2e {
    use std::cell::Cell;

    const ENV: &str = "INKTERM_GAME_E2E";

    thread_local! {
        static AIM: Option<f32> = std::env::var(ENV)
            .ok()
            .map(|v| v.trim().parse::<f32>().unwrap_or(0.0))
            .filter(|a| a.is_finite());
        static DONE: Cell<bool> = const { Cell::new(false) };
    }

    /// The hook's aim, once per run.
    pub(super) fn take() -> Option<f32> {
        let aim = AIM.with(|a| *a)?;
        (!DONE.with(|d| d.replace(true))).then_some(aim)
    }
}
