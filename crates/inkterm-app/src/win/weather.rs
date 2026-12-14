//! The weather (`docs/specs/weather.md`): rain or snow in the dark part of the sheet and the
//! round button at the right edge of the content area that cycles it (clear, rain, snow).
//!
//! Every particle is a chrome rectangle with [`inkterm_render::window::ChromeRect::shade`], so
//! the GPU hides it where the lamp lights the sheet; in daylight (no lamp) it shows everywhere.
//! Drops splash on the bottom edge; flakes settle there into a layer that now and then melts
//! away, and melts when the sky clears. The state is per window and stepped once per drawn
//! frame; sizes and speeds are in points and scaled to device pixels.

use inkterm_config::schema::Weather;
use inkterm_render::chrome::{self, Metrics};
use inkterm_render::model::geometry::Rect;
use inkterm_render::model::look::Scheme;
use inkterm_render::window::Chrome;

/// Width of one column of the snow layer, pt.
const COL_PT: f32 = 2.0;
/// Highest the snow layer gets, pt.
const PILE_MAX_PT: f32 = 18.0;
/// New drops per second per point of sheet width (110/s over a 892 pt wide sheet).
const RAIN_RATE: f32 = 110.0 / 892.0;
/// New flakes per second per point of sheet width (40/s over a 892 pt wide sheet).
const SNOW_RATE: f32 = 40.0 / 892.0;
/// Horizontal drift of a drop per unit of fall (a light wind).
const WIND: f32 = 0.13;
/// Pull on the splash droplets, pt/s^2.
const GRAVITY_PT: f32 = 900.0;
/// How long a ripple on the bottom edge lasts, s.
const RIPPLE_S: f32 = 0.3;
/// Upper bounds of live particles per window (a very wide window stays cheap).
const MAX_DROPS: usize = 700;
const MAX_FLAKES: usize = 700;
const MAX_SPRAY: usize = 500;
/// Diameter of the weather button, pt, and its gap to the right edge of the content area.
const BUTTON_PT: f32 = 26.0;
const BUTTON_INSET_PT: f32 = 12.0;

/// A seed that differs between windows and launches (the clock's nanoseconds).
#[must_use]
pub(crate) fn seed_of_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0x5EED, |d| d.as_nanos() as u64)
}

/// The weather after `w` on the button's cycle: clear, rain, snow, clear.
#[must_use]
pub(crate) fn next(w: Weather) -> Weather {
    match w {
        Weather::Clear => Weather::Rain,
        Weather::Rain => Weather::Snow,
        Weather::Snow => Weather::Clear,
    }
}

/// What the notice says after a click.
#[must_use]
pub(crate) fn label(w: Weather) -> &'static str {
    match w {
        Weather::Clear => "clear",
        Weather::Rain => "rain",
        Weather::Snow => "snow",
    }
}

#[derive(Debug, Clone, Copy)]
struct RainDrop {
    x: f32,
    y: f32,
    /// Fall speed, px/s.
    v: f32,
    /// Streak length, px.
    len: f32,
}

#[derive(Debug, Clone, Copy)]
struct Flake {
    /// Centre of the sway, px.
    x0: f32,
    /// Where it is now, px.
    x: f32,
    y: f32,
    v: f32,
    /// Radius, px.
    r: f32,
    phase: f32,
    omega: f32,
    sway: f32,
}

#[derive(Debug, Clone, Copy)]
struct Spray {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    t: f32,
    life: f32,
}

#[derive(Debug, Clone, Copy)]
struct Ripple {
    x: f32,
    y: f32,
    t: f32,
}

/// The weather of one window: the falling particles, the splashes and the snow layer.
#[derive(Debug, Clone)]
pub(crate) struct Sky {
    drops: Vec<RainDrop>,
    flakes: Vec<Flake>,
    spray: Vec<Spray>,
    ripples: Vec<Ripple>,
    /// Height of the snow layer per column, pt.
    pile: Vec<f32>,
    /// Seconds since the layer began to melt away, while it does.
    melt: Option<f32>,
    /// Seconds of snowfall until the next melt.
    next_melt: f32,
    /// Fractions of a particle carried to the next step.
    rain_debt: f32,
    snow_debt: f32,
    /// Seconds stepped so far (the flakes' sway).
    t: f32,
    /// Width of the area the layer was built for, px.
    width: f32,
    rng: u64,
}

impl Default for Sky {
    fn default() -> Self {
        Self::new(0x5EED_CAFE)
    }
}

impl Sky {
    /// An empty sky; `seed` fixes the random sequence (tests).
    #[must_use]
    pub(crate) fn new(seed: u64) -> Self {
        let mut s = Self {
            drops: Vec::new(),
            flakes: Vec::new(),
            spray: Vec::new(),
            ripples: Vec::new(),
            pile: Vec::new(),
            melt: None,
            next_melt: 0.0,
            rain_debt: 0.0,
            snow_debt: 0.0,
            t: 0.0,
            width: 0.0,
            rng: seed | 1,
        };
        s.next_melt = s.range(30.0, 50.0);
        s
    }

    /// A random fraction in `0..1` (xorshift64*).
    fn unit(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }

    /// Whether anything is still on screen or falling (the frames keep coming until it is
    /// gone, also after the sky cleared).
    #[must_use]
    pub(crate) fn busy(&self) -> bool {
        !self.drops.is_empty()
            || !self.flakes.is_empty()
            || !self.spray.is_empty()
            || !self.ripples.is_empty()
            || self.pile.iter().any(|h| *h > 0.0)
    }

    /// Clears everything at once (Reduce Motion, plain mode).
    pub(crate) fn clear(&mut self) {
        self.drops.clear();
        self.flakes.clear();
        self.spray.clear();
        self.ripples.clear();
        self.pile.iter_mut().for_each(|h| *h = 0.0);
        self.melt = None;
    }

    /// The bottom edge under `x` (window px): the sheet's bottom, raised by the snow there.
    fn ground(&self, area: &Rect, scale: f32, x: f32) -> f32 {
        let col = ((x - area.x0) / (COL_PT * scale)).floor();
        let h = if col >= 0.0 {
            self.pile.get(col as usize).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        area.y1 - scale - h * scale
    }

    /// The mean snow height (pt) over the window px span `[x0, x1]` of `area`, the layer as it is
    /// drawn (0 where there is none, outside the area included): what the wanderer stands on.
    #[must_use]
    pub(crate) fn depth(&self, area: &Rect, scale: f32, x0: f32, x1: f32) -> f32 {
        let col = COL_PT * scale;
        if !(col > 0.0 && x1 > x0) || self.pile.is_empty() {
            return 0.0;
        }
        let first = ((x0 - area.x0) / col).floor() as isize;
        let last = ((x1 - area.x0) / col).ceil() as isize;
        let n = (last - first).max(1);
        let sum: f32 = (first..last)
            .filter_map(|i| usize::try_from(i).ok().and_then(|i| self.pile.get(i)))
            .filter(|h| **h > 0.05)
            .sum();
        sum / n as f32
    }

    /// Moves the weather on by `dt` seconds over `area` (window px, `scale` px per pt):
    /// new particles for `weather`, falls, splashes, the layer settling and melting.
    pub(crate) fn step(&mut self, weather: Weather, area: &Rect, scale: f32, dt: f32) {
        if !(dt.is_finite() && dt > 0.0) || area.w() <= 1.0 || area.h() <= 1.0 || scale <= 0.0 {
            return;
        }
        let dt = dt.min(0.05);
        self.t += dt;
        if (area.w() - self.width).abs() > 0.5 {
            // A resized window starts a fresh layer: the old columns no longer line up.
            self.width = area.w();
            self.pile = vec![0.0; (area.w() / (COL_PT * scale)).ceil() as usize];
        }
        let width_pt = area.w() / scale;
        if weather == Weather::Rain {
            self.rain_debt += dt * RAIN_RATE * width_pt;
            while self.rain_debt >= 1.0 {
                self.rain_debt -= 1.0;
                if self.drops.len() < MAX_DROPS {
                    let drop = RainDrop {
                        x: self.range(area.x0 - 40.0 * scale, area.x1),
                        y: self.range(area.y0 - 30.0 * scale, area.y0),
                        v: self.range(527.0, 697.0) * scale,
                        len: self.range(5.0, 9.0) * scale,
                    };
                    self.drops.push(drop);
                }
            }
        }
        if weather == Weather::Snow {
            self.snow_debt += dt * SNOW_RATE * width_pt;
            while self.snow_debt >= 1.0 {
                self.snow_debt -= 1.0;
                if self.flakes.len() < MAX_FLAKES {
                    let x0 = self.range(area.x0, area.x1);
                    let flake = Flake {
                        x0,
                        x: x0,
                        y: area.y0 - 4.0 * scale,
                        v: self.range(45.0, 80.0) * scale,
                        r: self.range(1.1, 2.5) * scale,
                        phase: self.range(0.0, std::f32::consts::TAU),
                        omega: self.range(0.7, 1.8),
                        sway: self.range(6.0, 16.0) * scale,
                    };
                    self.flakes.push(flake);
                }
            }
        }
        self.fall_rain(area, scale, dt);
        self.fall_snow(area, scale, dt);
        self.settle(weather, scale, dt);
    }

    fn fall_rain(&mut self, area: &Rect, scale: f32, dt: f32) {
        let mut landed = Vec::new();
        let mut drops = std::mem::take(&mut self.drops);
        drops.retain_mut(|d| {
            d.y += d.v * dt;
            d.x += d.v * WIND * dt;
            let g = self.ground(area, scale, d.x);
            if d.y >= g {
                landed.push((d.x, g));
                false
            } else {
                true
            }
        });
        self.drops = drops;
        for (x, g) in landed {
            if x < area.x0 || x > area.x1 {
                continue;
            }
            self.ripples.push(Ripple { x, y: g, t: 0.0 });
            let n = 2 + (self.unit() * 3.0) as usize;
            for _ in 0..n {
                if self.spray.len() >= MAX_SPRAY {
                    break;
                }
                let s = Spray {
                    x,
                    y: g - scale,
                    vx: self.range(-35.0, 35.0) * scale,
                    vy: self.range(-100.0, -50.0) * scale,
                    t: 0.0,
                    life: self.range(0.28, 0.45),
                };
                self.spray.push(s);
            }
        }
        let bottom = area.y1;
        for s in &mut self.spray {
            s.t += dt;
            s.vy += GRAVITY_PT * scale * dt;
            s.x += s.vx * dt;
            s.y += s.vy * dt;
        }
        self.spray.retain(|s| s.t < s.life && s.y <= bottom);
        for r in &mut self.ripples {
            r.t += dt;
        }
        self.ripples.retain(|r| r.t < RIPPLE_S);
    }

    fn fall_snow(&mut self, area: &Rect, scale: f32, dt: f32) {
        let t = self.t;
        let mut landed = Vec::new();
        let mut flakes = std::mem::take(&mut self.flakes);
        flakes.retain_mut(|f| {
            f.y += f.v * dt;
            f.x = f.x0 + (f.phase + f.omega * t).sin() * f.sway;
            if f.y + f.r >= self.ground(area, scale, f.x) {
                landed.push((f.x, f.r / scale));
                false
            } else {
                true
            }
        });
        self.flakes = flakes;
        let col_px = COL_PT * scale;
        for (x, r_pt) in landed {
            let c = ((x - area.x0) / col_px).floor() as isize;
            for k in -3_isize..=3 {
                let i = c + k;
                if i < 0 {
                    continue;
                }
                if let Some(h) = self.pile.get_mut(i as usize) {
                    let kk = (k * k) as f32;
                    *h = (*h + 0.9 * (-kk / 4.0).exp() * r_pt).min(PILE_MAX_PT);
                }
            }
        }
    }

    /// The layer settles (no column stands much above its neighbours) and melts: away now and
    /// then while it snows, and for good when the snow stops.
    fn settle(&mut self, weather: Weather, _scale: f32, dt: f32) {
        for _ in 0..2 {
            for i in 0..self.pile.len().saturating_sub(1) {
                let d = self.pile[i] - self.pile[i + 1];
                if d.abs() > 1.6 {
                    let m = (d.abs() - 1.6) * 0.25 * d.signum();
                    self.pile[i] -= m;
                    self.pile[i + 1] += m;
                }
            }
        }
        let has_snow = self.pile.iter().any(|h| *h > 0.0);
        if weather == Weather::Snow {
            self.next_melt -= dt;
            if self.next_melt <= 0.0 && self.melt.is_none() && has_snow {
                self.melt = Some(0.0);
                self.next_melt = self.range(30.0, 50.0);
            }
        } else if has_snow && self.melt.is_none() {
            self.melt = Some(0.0);
        }
        if let Some(m) = self.melt {
            let m = m + dt;
            let rate = 1.2 + m * 1.4;
            let mut left = false;
            for h in &mut self.pile {
                *h = (*h - rate * dt).max(0.0);
                left |= *h > 0.0;
            }
            self.melt = left.then_some(m);
        }
    }

    /// Adds the weather to the chrome layer (shade rectangles: hidden under the lamp).
    pub(crate) fn chrome(&self, ch: &mut Chrome, m: &Metrics, area: &Rect, scheme: Scheme) {
        let pal = Palette::of(scheme);
        let s = m.scale;
        let thin = (0.8 * s).max(1.0);
        for d in &self.drops {
            // The streak in two halves, the upper one shifted against the wind: a slant
            // without rotated rectangles.
            let top = (d.y - d.len).max(area.y0);
            if d.y <= top {
                continue;
            }
            let mid = f32::midpoint(top, d.y);
            let dx = d.len * WIND / 2.0;
            for (x, y0, y1) in [(d.x, mid, d.y), (d.x - dx, top, mid)] {
                if y1 > y0 {
                    let r = Rect {
                        x0: x - thin / 2.0,
                        y0,
                        x1: x + thin / 2.0,
                        y1,
                    };
                    chrome::fill_shaded(ch, r, thin / 2.0, pal.rain);
                }
            }
        }
        for sp in &self.spray {
            let a = 1.0 - sp.t / sp.life;
            dot(ch, sp.x, sp.y, 1.3 * s, with_alpha(pal.rain, a));
        }
        for r in &self.ripples {
            let k = r.t / RIPPLE_S;
            let half = (1.2 + 12.0 * r.t) * s;
            let h = thin;
            let rect = Rect {
                x0: r.x - half,
                y0: r.y - h / 2.0,
                x1: r.x + half,
                y1: r.y + h / 2.0,
            };
            chrome::fill_shaded(ch, rect, h / 2.0, with_alpha(pal.rain, 0.6 * (1.0 - k)));
        }
        for f in &self.flakes {
            if f.y + f.r < area.y0 {
                continue;
            }
            dot(ch, f.x, f.y, 2.0 * f.r + 2.0 * s, pal.rim);
            dot(ch, f.x, f.y, 2.0 * f.r, pal.snow);
        }
        let col = COL_PT * s;
        let (fill, rim) = if self.melt.is_some() {
            (pal.slush, with_alpha(pal.rain, 0.7))
        } else {
            (pal.snow, pal.rim)
        };
        for (i, h) in self.pile.iter().enumerate() {
            if *h <= 0.05 {
                continue;
            }
            let x0 = area.x0 + i as f32 * col;
            let x1 = (x0 + col + 0.5).min(area.x1);
            let top = area.y1 - h * s;
            let edge = Rect {
                x0,
                y0: top - s,
                x1,
                y1: area.y1,
            };
            chrome::fill_shaded(ch, edge, 0.0, rim);
            let body = Rect {
                x0,
                y0: top,
                x1,
                y1: area.y1,
            };
            chrome::fill_shaded(ch, body, 0.0, fill);
        }
    }
}

/// A shade disc.
fn dot(ch: &mut Chrome, cx: f32, cy: f32, d: f32, colour: [f32; 4]) {
    let r = Rect {
        x0: cx - d / 2.0,
        y0: cy - d / 2.0,
        x1: cx + d / 2.0,
        y1: cy + d / 2.0,
    };
    chrome::fill_shaded(ch, r, d / 2.0, colour);
}

fn with_alpha(c: [f32; 4], k: f32) -> [f32; 4] {
    [c[0], c[1], c[2], c[3] * k.clamp(0.0, 1.0)]
}

/// The weather's colours on a colour scheme: light rain and a faint dark rim on the dark
/// sheet, deep blue rain and a stronger rim on light paper, so both read on either.
struct Palette {
    rain: [f32; 4],
    snow: [f32; 4],
    slush: [f32; 4],
    rim: [f32; 4],
}

impl Palette {
    fn of(scheme: Scheme) -> Self {
        match scheme {
            Scheme::Night => Self {
                rain: chrome::colour(0xA8_D0_FF, 1.0, 0.85),
                snow: chrome::colour(0xFF_FF_FF, 1.0, 0.95),
                slush: chrome::colour(0xEC_F4_FF, 1.0, 0.9),
                rim: chrome::colour(0x00_00_00, 1.0, 0.35),
            },
            Scheme::Paper => Self {
                rain: chrome::colour(0x24_60_C4, 1.0, 0.85),
                snow: chrome::colour(0xFF_FF_FF, 1.0, 0.95),
                slush: chrome::colour(0xEC_F4_FF, 1.0, 0.9),
                rim: chrome::colour(0x32_3C_50, 1.0, 0.8),
            },
        }
    }
}

/// The weather button's circle in window px: at the right edge of the content area, centred
/// on its height.
#[must_use]
pub(crate) fn button_rect(area: &Rect, scale: f32) -> Rect {
    let d = BUTTON_PT * scale;
    let x1 = area.x1 - BUTTON_INSET_PT * scale;
    let cy = f32::midpoint(area.y0, area.y1);
    Rect {
        x0: (x1 - d).round(),
        y0: (cy - d / 2.0).round(),
        x1: x1.round(),
        y1: (cy + d / 2.0).round(),
    }
}

/// Whether a window px position is on the button (the circle, not its corners).
#[must_use]
pub(crate) fn button_hit(area: &Rect, scale: f32, x: f32, y: f32) -> bool {
    let r = button_rect(area, scale);
    let (cx, cy) = (f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1));
    let rad = r.w() / 2.0;
    (x - cx).powi(2) + (y - cy).powi(2) <= rad * rad
}

/// Adds the button: a translucent dark disc with a light ring and the icon of the current
/// weather (sun, drop, flake). Unlit, so it reads under the lamp and in the dark alike; it
/// comes forward while the pointer is on it.
pub(crate) fn button_chrome(
    ch: &mut Chrome,
    m: &Metrics,
    area: &Rect,
    weather: Weather,
    hover: bool,
) {
    let r = button_rect(area, m.scale);
    let s = m.scale;
    let (cx, cy) = (f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1));
    let d = r.w();
    let (ring_a, fill_a, icon_a) = if hover {
        (0.6, 0.72, 1.0)
    } else {
        (0.32, 0.42, 0.8)
    };
    chrome::disc(ch, cx, cy, d, chrome::colour(0xFF_FF_FF, 1.0, ring_a));
    chrome::disc(
        ch,
        cx,
        cy,
        d - 2.0 * s,
        chrome::colour(0x1C_1C_1E, 1.0, fill_a),
    );
    match weather {
        Weather::Clear => {
            let c = chrome::colour(0xFF_D6_6B, 1.0, icon_a);
            chrome::disc(ch, cx, cy, 6.0 * s, c);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                chrome::disc(
                    ch,
                    cx + 5.6 * s * a.cos(),
                    cy + 5.6 * s * a.sin(),
                    1.7 * s,
                    c,
                );
            }
        }
        Weather::Rain => {
            let c = chrome::colour(0x7D_B8_FF, 1.0, icon_a);
            chrome::disc(ch, cx, cy + 1.6 * s, 7.4 * s, c);
            chrome::disc(ch, cx, cy - 1.4 * s, 4.6 * s, c);
            chrome::disc(ch, cx, cy - 3.6 * s, 2.6 * s, c);
            chrome::disc(ch, cx, cy - 5.2 * s, 1.3 * s, c);
        }
        Weather::Snow => {
            let c = chrome::colour(0xFF_FF_FF, 1.0, icon_a);
            let (len, w) = (12.0 * s, 1.5 * s);
            chrome::bar(
                ch,
                Rect {
                    x0: cx - w / 2.0,
                    y0: cy - len / 2.0,
                    x1: cx + w / 2.0,
                    y1: cy + len / 2.0,
                },
                w / 2.0,
                c,
            );
            chrome::bar(
                ch,
                Rect {
                    x0: cx - len / 2.0,
                    y0: cy - w / 2.0,
                    x1: cx + len / 2.0,
                    y1: cy + w / 2.0,
                },
                w / 2.0,
                c,
            );
            for k in 0..4 {
                let a = std::f32::consts::FRAC_PI_4 + k as f32 * std::f32::consts::FRAC_PI_2;
                for rad in [2.4, 4.3] {
                    chrome::disc(
                        ch,
                        cx + rad * s * a.cos(),
                        cy + rad * s * a.sin(),
                        1.6 * s,
                        c,
                    );
                }
            }
        }
    }
}

impl super::Win {
    /// Where the weather falls: the content area below the title strip (window px).
    pub(crate) fn weather_area(&self) -> Option<Rect> {
        let (area, top) = self.content_area()?;
        (area.y1 - top > 1.0).then_some(Rect { y0: top, ..area })
    }

    /// Whether a window px position is on the weather button.
    pub(crate) fn weather_contains(&self, x: f32, y: f32) -> bool {
        let scale = self.panes.active().geo.scale;
        self.weather_area()
            .is_some_and(|a| button_hit(&a, scale, x, y))
    }

    /// A press on the button: the application cycles the weather of every window and writes
    /// it to the config file. Returns `true` when the press landed on the button.
    pub(crate) fn weather_press(&mut self, pos: winit::dpi::PhysicalPosition<f64>) -> bool {
        if !self.weather_contains(pos.x as f32, pos.y as f32) {
            return false;
        }
        self.run_shortcut(inkterm_config::keys::Action::CycleWeather);
        true
    }

    /// The pointer moved: updates the button's hover. Returns `true` while it is on it.
    pub(crate) fn weather_hover_at(&mut self, pos: winit::dpi::PhysicalPosition<f64>) -> bool {
        let on = self.weather_contains(pos.x as f32, pos.y as f32);
        if on != self.weather_hover {
            self.weather_hover = on;
            self.redraw_overlays();
        }
        on
    }

    /// The weather changed (the button, the menu or a reload): the window draws it at once and
    /// says it in the focused pane when `say` is set.
    pub(crate) fn set_weather(&mut self, w: Weather, say: bool) {
        self.opts_layout.effects.weather = w;
        if say {
            let msg = if self.look.reduce_motion && w != Weather::Clear {
                format!(" weather: {} (off while Reduce Motion is on) ", label(w))
            } else {
                format!(" weather: {} ", label(w))
            };
            self.show_notice(self.panes.active_id(), &msg);
        }
        self.redraw_overlays();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect {
            x0: 0.0,
            y0: 40.0,
            x1: 1600.0,
            y1: 1040.0,
        }
    }

    fn run(sky: &mut Sky, w: Weather, secs: f32) {
        let a = area();
        for _ in 0..(secs * 60.0) as usize {
            sky.step(w, &a, 2.0, 1.0 / 60.0);
        }
    }

    #[test]
    fn the_wanderer_floor_follows_a_given_pile() {
        use inkterm_render::wanderer::{self, Anchor, FLOOR, SNOW_RIM, SNOW_SINK};
        let a = area();
        let scale = 2.0;
        let mut sky = Sky::new(1);
        sky.pile = vec![0.0; 800];
        // His sheet ends at the area's bottom edge (a bottom pane).
        let anchor = Anchor {
            right: 800.0,
            bottom: f64::from(a.y1 / scale),
            top: f64::from(a.y0 / scale),
        };
        let floor = |sky: &Sky, span: [f64; 2]| {
            let d = sky.depth(
                &a,
                scale,
                (span[0] * f64::from(scale)) as f32,
                (span[1] * f64::from(scale)) as f32,
            );
            wanderer::snow_floor(&anchor, f64::from(d), f64::from(a.y1 / scale))
        };
        let span = [620.0, 660.0];
        assert!(floor(&sky, span).abs() < 1e-12, "no snow: the floor line");
        // 12 pt of snow under his feet (columns 310..330 at 2 pt each), none elsewhere.
        for h in &mut sky.pile[300..340] {
            *h = 12.0;
        }
        let dy = floor(&sky, span);
        let soles = anchor.bottom - FLOOR + dy;
        let surface = anchor.bottom - 12.0 - SNOW_RIM;
        assert!((soles - (surface + SNOW_SINK)).abs() < 1e-3, "{dy}");
        // A bump under one foot only moves him by its share of the span (no column jitter).
        sky.pile[312] = 18.0;
        let bumped = floor(&sky, span);
        assert!((bumped - dy).abs() < 0.5, "{bumped} vs {dy}");
        // As the layer melts he goes down with it; a pile elsewhere does not count.
        for h in &mut sky.pile[300..340] {
            *h = 4.0;
        }
        assert!(floor(&sky, span) > dy);
        assert!(floor(&sky, [100.0, 140.0]).abs() < 1e-12);
        // A pane above another one (its sheet ends 300 pt above the snow): the floor line.
        let upper = Anchor {
            bottom: anchor.bottom - 300.0,
            ..anchor
        };
        let d = sky.depth(&a, scale, 1240.0, 1320.0);
        assert!(wanderer::snow_floor(&upper, f64::from(d), f64::from(a.y1 / scale)).abs() < 1e-12);
    }

    #[test]
    fn the_button_cycles_clear_rain_snow() {
        assert_eq!(next(Weather::Clear), Weather::Rain);
        assert_eq!(next(Weather::Rain), Weather::Snow);
        assert_eq!(next(Weather::Snow), Weather::Clear);
    }

    #[test]
    fn rain_falls_and_splashes_without_a_snow_layer() {
        let mut sky = Sky::new(7);
        run(&mut sky, Weather::Rain, 3.0);
        assert!(!sky.drops.is_empty());
        assert!(
            !sky.spray.is_empty() || !sky.ripples.is_empty(),
            "drops splash"
        );
        assert!(sky.pile.iter().all(|h| *h == 0.0), "rain leaves no layer");
        // About 110 drops per second per 892 pt of width: 800 pt wide, so ~99/s.
        let per_s = RAIN_RATE * 800.0;
        assert!((80.0..120.0).contains(&per_s), "{per_s}");
    }

    #[test]
    fn snow_settles_on_the_bottom_edge_and_stays_under_the_cap() {
        let mut sky = Sky::new(11);
        sky.next_melt = 1e9;
        run(&mut sky, Weather::Snow, 40.0);
        let top = sky.pile.iter().copied().fold(0.0, f32::max);
        assert!(top > 1.0, "a layer builds up: {top}");
        assert!(top <= PILE_MAX_PT, "{top}");
    }

    #[test]
    fn the_layer_melts_away_now_and_then_and_after_the_snow_stops() {
        let mut sky = Sky::new(3);
        sky.next_melt = 1e9;
        run(&mut sky, Weather::Snow, 30.0);
        assert!(sky.pile.iter().any(|h| *h > 0.0));
        // The scheduled melt.
        sky.next_melt = 0.0;
        run(&mut sky, Weather::Snow, 0.1);
        assert!(sky.melt.is_some(), "a melt begins");
        // Clearing the sky melts what is left and the window goes idle.
        run(&mut sky, Weather::Clear, 30.0);
        assert!(sky.pile.iter().all(|h| *h == 0.0));
        assert!(!sky.busy(), "nothing left to draw");
    }

    #[test]
    fn particles_stay_inside_their_limits_for_a_huge_window() {
        let mut sky = Sky::new(5);
        let a = Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 20_000.0,
            y1: 1000.0,
        };
        for _ in 0..600 {
            sky.step(Weather::Rain, &a, 1.0, 1.0 / 60.0);
        }
        assert!(sky.drops.len() <= MAX_DROPS);
        assert!(sky.spray.len() <= MAX_SPRAY);
    }

    #[test]
    fn a_bad_step_changes_nothing() {
        let mut sky = Sky::new(9);
        let a = area();
        sky.step(Weather::Rain, &a, 2.0, f32::NAN);
        sky.step(Weather::Rain, &a, 2.0, -1.0);
        sky.step(Weather::Rain, &a, 0.0, 0.1);
        assert!(!sky.busy());
    }

    #[test]
    fn the_button_sits_at_the_right_edge_mid_height_and_hits_its_circle() {
        let a = area();
        let r = button_rect(&a, 2.0);
        assert!((r.x1 - (1600.0 - 24.0)).abs() < 0.01);
        assert!((r.w() - 52.0).abs() < 0.01);
        assert!((f32::midpoint(r.y0, r.y1) - 540.0).abs() <= 1.0);
        let (cx, cy) = (f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1));
        assert!(button_hit(&a, 2.0, cx, cy));
        assert!(
            !button_hit(&a, 2.0, r.x0 + 1.0, r.y0 + 1.0),
            "a corner is not the circle"
        );
    }

    #[test]
    fn every_particle_is_a_shade_rectangle() {
        let mut sky = Sky::new(1);
        run(&mut sky, Weather::Snow, 20.0);
        run(&mut sky, Weather::Rain, 2.0);
        let mut ch = Chrome::new();
        let m = Metrics {
            scale: 2.0,
            cell_w: 16.0,
            cell_h: 34.0,
        };
        sky.chrome(&mut ch, &m, &area(), Scheme::Night);
        let rects: Vec<_> = ch
            .items
            .iter()
            .filter_map(|i| match i {
                inkterm_render::window::ChromeItem::Rect(r) => Some(r),
                _ => None,
            })
            .collect();
        assert!(!rects.is_empty());
        assert!(rects.iter().all(|r| r.shade && !r.lit));
    }
}
