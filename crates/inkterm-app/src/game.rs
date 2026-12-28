//! The lamp game (`docs/specs/lamp-game.md`): carrying the bottom lamp offers a "Start game"
//! button; in the game the lamp's beam narrows into a gun that fires by itself at colourful
//! balloons falling over the window. This is the simulation, free of window state so it is
//! tested headless; the glue (input, lamp pose, frames, drawing) is `win/game.rs`.
//!
//! Units: window points and seconds. The fixture is the origin of the beam; the aim is the
//! beam's tilt from "up", radians, positive to the right (the bottom model's `tilt`).

use inkterm_render::model::geometry::Rect;

/// Largest aim off "up" either side (radians, about 81 degrees): the gun never points down.
pub const AIM_MAX: f32 = 1.42;
/// Distance from the fixture to the gun's muzzle (pt).
pub const GUN_REACH_PT: f32 = 46.0;
/// Where the gun's barrel starts off the fixture (pt).
pub const GUN_START_PT: f32 = 14.0;
/// Seconds between two shots (the gun fires by itself, without end).
pub const FIRE_EVERY: f32 = 0.12;
/// Bullet speed (pt/s).
pub const BULLET_SPEED: f32 = 540.0;
/// Bullet radius (pt).
pub const BULLET_R: f32 = 3.0;
/// Lives at the start of a game.
pub const LIVES: u8 = 3;
/// Points for a balloon.
pub const POINTS_PER_HIT: u32 = 10;
/// Points per level.
pub const LEVEL_EVERY: u32 = 200;
/// Fall speed added per level (share of the level 1 speed).
pub const SPEED_STEP: f32 = 0.08;
/// Fall speed cap (times the level 1 speed).
pub const SPEED_CAP: f32 = 1.8;
/// Mean seconds between two balloons at level 1.
pub const GAP_START: f32 = 80.0 / 60.0;
/// Mean gap taken off per level (s).
pub const GAP_STEP: f32 = 4.0 / 60.0;
/// Shortest mean gap (s).
pub const GAP_FLOOR: f32 = 0.6;
/// Slowest fall at level 1 (pt/s); each balloon adds up to [`FALL_SPREAD`].
pub const FALL_MIN: f32 = 18.0;
/// Spread of the fall speed at level 1 (pt/s).
pub const FALL_SPREAD: f32 = 15.0;
/// Sideways sway speed (pt/s amplitude).
pub const SWAY: f32 = 18.0;
/// Smallest balloon radius (pt); each adds up to [`R_SPREAD`].
pub const R_MIN: f32 = 12.0;
/// Spread of the balloon radius (pt).
pub const R_SPREAD: f32 = 6.0;
/// Balloon height over width.
pub const ASPECT: f32 = 1.18;
/// A balloon whose centre comes this close to the bottom edge is lost (pt).
pub const ESCAPE_PT: f32 = 30.0;
/// How long the "Level N" banner shows (s).
pub const BANNER_FOR: f32 = 1.5;
/// Confetti bits per popped balloon.
pub const BITS: usize = 14;
/// Life of a confetti bit (s).
pub const BIT_LIFE: f32 = 0.53;
/// Fall of the confetti (pt/s^2).
pub const GRAVITY: f32 = 288.0;
/// Rate of the beam's narrowing and widening (1/s, exponential).
pub const SHARPEN_RATE: f32 = 5.0;
/// Rate the aim follows the pointer (1/s, exponential).
pub const AIM_RATE: f32 = 12.0;
/// The gun fires only once the beam is this sharp.
pub const FIRE_SHARP: f32 = 0.85;
/// Longest step (s): a window that comes back after a pause does not drop everything at once.
pub const MAX_DT: f32 = 0.05;
/// The balloons' colours (sRGB).
pub const COLOURS: [u32; 8] = [
    0xE5_48_4D, 0x3E_8E_F7, 0x30_A4_6C, 0xF5_C5_42, 0x8E_5C_F5, 0xF2_85_3A, 0xE0_5A_A6, 0x2B_B5_B0,
];
/// Size of the Start button (pt).
pub const START_SIZE: [f32; 2] = [150.0, 36.0];
/// Gap between the Start and the Letter blast button (pt).
pub const START_GAP: f32 = 12.0;
/// Gap above the Start button (pt).
pub const START_TOP: f32 = 12.0;
/// Size of the Play again button (pt).
pub const AGAIN_SIZE: [f32; 2] = [140.0, 36.0];

/// Where the game is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Nothing shown.
    Off,
    /// The lamp is carried: the Start button is shown.
    Offer,
    /// Playing.
    Play,
    /// The last life is gone: the score and Play again.
    Over,
}

/// A button of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// "Start game" (offer).
    Start,
    /// "Letter blast" (offer), the other game (`docs/specs/letter-blast.md`).
    Blast,
    /// "Break" (offer): the window breaks like glass (`docs/specs/break-glass.md`).
    Break,
    /// "Play again" (game over).
    Again,
}

/// A falling balloon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Balloon {
    /// Centre (pt).
    pub x: f32,
    /// Centre (pt).
    pub y: f32,
    /// Half width (pt); the height is [`ASPECT`] times more.
    pub r: f32,
    /// Fall speed (pt/s).
    pub v: f32,
    /// Phase of the sway.
    pub ph: f32,
    /// sRGB colour.
    pub colour: u32,
}

/// A bullet. It flies along the beam as it is now: when the aim or the lamp moves, the
/// bullets move with the beam and never leave it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bullet {
    /// Position (pt), on the beam's axis.
    pub x: f32,
    /// Position (pt), on the beam's axis.
    pub y: f32,
    /// Distance from the fixture along the beam (pt).
    pub dist: f32,
}

/// A bit of confetti from a popped balloon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bit {
    /// Position (pt).
    pub x: f32,
    /// Position (pt).
    pub y: f32,
    /// Velocity (pt/s).
    pub vx: f32,
    /// Velocity (pt/s).
    pub vy: f32,
    /// Seconds left.
    pub life: f32,
    /// sRGB colour (its balloon's).
    pub colour: u32,
}

/// Fall speed factor of a level: [`SPEED_STEP`] more per level, at most [`SPEED_CAP`].
#[must_use]
pub fn speed_factor(level: u32) -> f32 {
    (1.0 + level.saturating_sub(1) as f32 * SPEED_STEP).min(SPEED_CAP)
}

/// Mean seconds between two balloons at a level: [`GAP_STEP`] less per level, at least
/// [`GAP_FLOOR`].
#[must_use]
pub fn spawn_gap(level: u32) -> f32 {
    (GAP_START - level.saturating_sub(1) as f32 * GAP_STEP).max(GAP_FLOOR)
}

/// The level of a score: 1, and one more every [`LEVEL_EVERY`] points.
#[must_use]
pub fn level_of(score: u32) -> u32 {
    1 + score / LEVEL_EVERY
}

/// Unit direction of an aim (y grows downwards).
#[must_use]
pub fn aim_dir(aim: f32) -> [f32; 2] {
    [aim.sin(), -aim.cos()]
}

/// The buttons of the offer in an area (pt), "Start game", "Letter blast" and "Break": centred
/// together near the top, one under the other where the area is too narrow for them.
#[must_use]
pub fn offer_rects(area: &Rect) -> [Rect; 3] {
    let [w, h] = START_SIZE;
    let row = area.w() >= 3.0 * w + 4.0 * START_GAP;
    let x0 = f32::midpoint(area.x0, area.x1) - w / 2.0;
    let y0 = area.y0 + START_TOP;
    std::array::from_fn(|i| {
        let (dx, dy) = if row {
            ((i as f32 - 1.0) * (w + START_GAP), 0.0)
        } else {
            (0.0, i as f32 * (h + START_GAP))
        };
        Rect {
            x0: x0 + dx,
            y0: y0 + dy,
            x1: x0 + dx + w,
            y1: y0 + dy + h,
        }
    })
}

/// The Play again button in an area (pt): centred, just below the middle.
#[must_use]
pub fn again_rect(area: &Rect) -> Rect {
    let x0 = f32::midpoint(area.x0, area.x1) - AGAIN_SIZE[0] / 2.0;
    let y0 = f32::midpoint(area.y0, area.y1) + 10.0;
    Rect {
        x0,
        y0,
        x1: x0 + AGAIN_SIZE[0],
        y1: y0 + AGAIN_SIZE[1],
    }
}

fn inside(r: &Rect, p: [f32; 2]) -> bool {
    p[0] >= r.x0 && p[0] < r.x1 && p[1] >= r.y0 && p[1] < r.y1
}

/// `v` moved towards `goal` at `rate` per second; snaps when close.
fn ease(v: f32, goal: f32, rate: f32, dt: f32) -> f32 {
    let next = v + (goal - v) * (1.0 - (-rate * dt).exp());
    if (goal - next).abs() < 1.0e-3 {
        goal
    } else {
        next
    }
}

/// The game of one window.
#[derive(Debug, Clone)]
pub struct Game {
    phase: Phase,
    paused: bool,
    rng: u64,
    balloons: Vec<Balloon>,
    bullets: Vec<Bullet>,
    bits: Vec<Bit>,
    score: u32,
    best: u32,
    lives: u8,
    level: u32,
    banner: f32,
    fire_in: f32,
    since_shot: f32,
    spawn_in: f32,
    sharp: f32,
    aim: f32,
    aim_goal: f32,
    t: f32,
}

impl Default for Game {
    fn default() -> Self {
        Self {
            phase: Phase::Off,
            paused: false,
            rng: 0x9E37_79B9_7F4A_7C15,
            balloons: Vec::new(),
            bullets: Vec::new(),
            bits: Vec::new(),
            score: 0,
            best: 0,
            lives: LIVES,
            level: 1,
            banner: 0.0,
            fire_in: 0.0,
            since_shot: f32::MAX,
            spawn_in: 0.0,
            sharp: 0.0,
            aim: 0.0,
            aim_goal: 0.0,
            t: 0.0,
        }
    }
}

impl Game {
    /// Where the game is.
    #[must_use]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The game has the lamp, the pointer and the keys (playing or game over).
    #[must_use]
    pub fn owns_lamp(&self) -> bool {
        matches!(self.phase, Phase::Play | Phase::Over)
    }

    /// Paused (the window lost the keys or is hidden).
    #[must_use]
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Score of this game.
    #[must_use]
    pub fn score(&self) -> u32 {
        self.score
    }

    /// Best score since the app started (memory only).
    #[must_use]
    pub fn best(&self) -> u32 {
        self.best
    }

    /// Lives left.
    #[must_use]
    pub fn lives(&self) -> u8 {
        self.lives
    }

    /// Current level.
    #[must_use]
    pub fn level(&self) -> u32 {
        self.level
    }

    /// Seconds the level banner still shows.
    #[must_use]
    pub fn banner(&self) -> f32 {
        self.banner
    }

    /// How far the beam has narrowed (0 = the lamp's own cone, 1 = the gun's beam).
    #[must_use]
    pub fn sharp(&self) -> f32 {
        self.sharp
    }

    /// The beam's aim (radians from up, positive to the right).
    #[must_use]
    pub fn aim(&self) -> f32 {
        self.aim
    }

    /// Seconds played in this game (the balloons' sway).
    #[must_use]
    pub fn time(&self) -> f32 {
        self.t
    }

    /// Seconds since the last shot.
    #[must_use]
    pub fn since_shot(&self) -> f32 {
        self.since_shot
    }

    /// The balloons.
    #[must_use]
    pub fn balloons(&self) -> &[Balloon] {
        &self.balloons
    }

    /// The bullets.
    #[must_use]
    pub fn bullets(&self) -> &[Bullet] {
        &self.bullets
    }

    /// The confetti.
    #[must_use]
    pub fn bits(&self) -> &[Bit] {
        &self.bits
    }

    /// The beam override for the renderer: `(mix, aim)` while the beam is not the lamp's own.
    #[must_use]
    pub fn beam(&self) -> Option<(f32, f32)> {
        (self.sharp > 0.0).then_some((self.sharp, self.aim))
    }

    /// Whether the game needs frames of its own: playing, confetti in the air, or the beam
    /// still turning. Off and settled it asks for none.
    #[must_use]
    #[allow(clippy::float_cmp, reason = "`ease` lands on the goal exactly")]
    pub fn needs_frames(&self) -> bool {
        let goal_sharp = if self.owns_lamp() { 1.0 } else { 0.0 };
        let goal_aim = if self.owns_lamp() { self.aim_goal } else { 0.0 };
        (self.phase == Phase::Play && !self.paused)
            || !self.bits.is_empty()
            || self.sharp != goal_sharp
            || self.aim != goal_aim
    }

    /// The lamp was picked up: the Start button shows. True when it changed.
    pub fn offer(&mut self) -> bool {
        if self.phase == Phase::Off {
            self.phase = Phase::Offer;
            return true;
        }
        false
    }

    /// The lamp was put down without a game: the Start button goes. True when it changed.
    pub fn withdraw(&mut self) -> bool {
        if self.phase == Phase::Offer {
            self.phase = Phase::Off;
            return true;
        }
        false
    }

    /// A new game. `seed` varies the balloons.
    pub fn start(&mut self, seed: u64) {
        let best = self.best;
        let (sharp, aim, aim_goal) = (self.sharp, self.aim, self.aim_goal);
        *self = Self {
            phase: Phase::Play,
            rng: seed | 1,
            best,
            sharp,
            aim,
            aim_goal,
            spawn_in: 0.5,
            ..Self::default()
        };
        self.banner = BANNER_FOR;
    }

    /// Back to the terminal: the balloons go, the beam widens again, the best score stays.
    pub fn exit(&mut self) {
        self.phase = Phase::Off;
        self.paused = false;
        self.balloons.clear();
        self.bullets.clear();
        self.banner = 0.0;
    }

    /// Pauses or resumes the game.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Aims from the fixture `base` at the pointer `p` (pt), within [`AIM_MAX`] of up.
    pub fn aim_at(&mut self, base: [f32; 2], p: [f32; 2]) {
        let (dx, dy) = (p[0] - base[0], base[1] - p[1]);
        if dx.abs() < 1.0e-3 && dy.abs() < 1.0e-3 {
            return;
        }
        self.aim_goal = dx.atan2(dy).clamp(-AIM_MAX, AIM_MAX);
    }

    /// The muzzle for a fixture at `base` (pt).
    #[must_use]
    pub fn muzzle(&self, base: [f32; 2]) -> [f32; 2] {
        let d = aim_dir(self.aim);
        [base[0] + d[0] * GUN_REACH_PT, base[1] + d[1] * GUN_REACH_PT]
    }

    /// The button at `p` (pt) in `area`, if one is shown there.
    #[must_use]
    pub fn button_at(&self, area: &Rect, p: [f32; 2]) -> Option<Button> {
        match self.phase {
            Phase::Offer => {
                let at = offer_rects(area).iter().position(|r| inside(r, p))?;
                Some([Button::Start, Button::Blast, Button::Break][at])
            }
            Phase::Over if inside(&again_rect(area), p) => Some(Button::Again),
            _ => None,
        }
    }

    fn rand(&mut self) -> f32 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Moves the game on by `dt` seconds (at most [`MAX_DT`]) in `area` with the fixture at
    /// `base` (pt).
    pub fn step(&mut self, dt: f32, area: &Rect, base: [f32; 2]) {
        let dt = dt.clamp(0.0, MAX_DT);
        let owns = self.owns_lamp();
        self.sharp = ease(self.sharp, if owns { 1.0 } else { 0.0 }, SHARPEN_RATE, dt);
        self.aim = ease(
            self.aim,
            if owns { self.aim_goal } else { 0.0 },
            AIM_RATE,
            dt,
        );
        if self.paused {
            return;
        }
        for b in &mut self.bits {
            b.x += b.vx * dt;
            b.y += b.vy * dt;
            b.vy += GRAVITY * dt;
            b.life -= dt;
        }
        self.bits.retain(|b| b.life > 0.0);
        if self.phase != Phase::Play {
            return;
        }
        self.t += dt;
        self.banner = (self.banner - dt).max(0.0);
        self.since_shot += dt;
        self.fire(dt, base);
        self.spawn(dt, area);
        let d = aim_dir(self.aim);
        for b in &mut self.bullets {
            b.dist += BULLET_SPEED * dt;
            b.x = base[0] + d[0] * b.dist;
            b.y = base[1] + d[1] * b.dist;
        }
        self.bullets.retain(|b| {
            b.x > area.x0 - 10.0 && b.x < area.x1 + 10.0 && b.y > area.y0 - 10.0 && b.y < area.y1
        });
        let t = self.t;
        for b in &mut self.balloons {
            b.y += b.v * dt;
            b.x += SWAY * (2.0 * t + b.ph).sin() * dt;
        }
        self.hits();
        self.escapes(area);
    }

    fn fire(&mut self, dt: f32, base: [f32; 2]) {
        self.fire_in -= dt;
        if self.fire_in > 0.0 {
            return;
        }
        if self.sharp < FIRE_SHARP {
            self.fire_in = 0.0;
            return;
        }
        let m = self.muzzle(base);
        self.bullets.push(Bullet {
            x: m[0],
            y: m[1],
            dist: GUN_REACH_PT,
        });
        self.since_shot = 0.0;
        self.fire_in = (self.fire_in + FIRE_EVERY).max(0.0);
    }

    fn spawn(&mut self, dt: f32, area: &Rect) {
        self.spawn_in -= dt;
        if self.spawn_in > 0.0 {
            return;
        }
        let k = speed_factor(self.level);
        let span = (area.x1 - area.x0 - 60.0).max(0.0);
        let x = area.x0 + 30.0 + self.rand() * span;
        let r = R_MIN + self.rand() * R_SPREAD;
        let v = (FALL_MIN + self.rand() * FALL_SPREAD) * k;
        let ph = self.rand() * std::f32::consts::TAU;
        let colour =
            COLOURS[((self.rand() * COLOURS.len() as f32) as usize).min(COLOURS.len() - 1)];
        self.balloons.push(Balloon {
            x,
            // Wholly inside the area: it comes out from under the score line.
            y: area.y0 + r * ASPECT + 2.0,
            r,
            v,
            ph,
            colour,
        });
        self.spawn_in = spawn_gap(self.level) * (0.7 + 0.6 * self.rand());
    }

    fn hits(&mut self) {
        let mut popped = Vec::new();
        for (i, b) in self.balloons.iter().enumerate() {
            if let Some(j) = self.bullets.iter().position(|s| {
                let (dx, dy) = (s.x - b.x, (s.y - b.y) / ASPECT);
                dx.hypot(dy) < b.r + BULLET_R
            }) {
                self.bullets.swap_remove(j);
                popped.push(i);
            }
        }
        for &i in popped.iter().rev() {
            let b = self.balloons.remove(i);
            self.score += POINTS_PER_HIT;
            for _ in 0..BITS {
                let a = self.rand() * std::f32::consts::TAU;
                let s = 60.0 + self.rand() * 210.0;
                self.bits.push(Bit {
                    x: b.x,
                    y: b.y,
                    vx: a.cos() * s,
                    vy: a.sin() * s,
                    life: BIT_LIFE,
                    colour: b.colour,
                });
            }
        }
        let level = level_of(self.score);
        if level > self.level {
            self.level = level;
            self.banner = BANNER_FOR;
        }
    }

    fn escapes(&mut self, area: &Rect) {
        let limit = area.y1 - ESCAPE_PT;
        let before = self.balloons.len();
        self.balloons.retain(|b| b.y <= limit);
        let lost = u8::try_from(before - self.balloons.len()).unwrap_or(u8::MAX);
        self.lives = self.lives.saturating_sub(lost);
        if self.lives == 0 {
            self.phase = Phase::Over;
            self.best = self.best.max(self.score);
            self.bullets.clear();
            self.banner = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 680.0,
        y1: 420.0,
    };
    const BASE: [f32; 2] = [340.0, 410.0];

    fn playing() -> Game {
        let mut g = Game::default();
        g.offer();
        g.start(7);
        g
    }

    /// Runs `secs` at 60 steps a second.
    fn run(g: &mut Game, secs: f32) {
        for _ in 0..(secs * 60.0).round() as usize {
            g.step(1.0 / 60.0, &AREA, BASE);
        }
    }

    #[test]
    fn difficulty_rises_slowly_and_stops() {
        assert_eq!(level_of(0), 1);
        assert_eq!(level_of(199), 1);
        assert_eq!(level_of(200), 2);
        assert_eq!(level_of(1000), 6);
        assert!((speed_factor(1) - 1.0).abs() < 1e-6);
        assert!((speed_factor(2) - 1.08).abs() < 1e-6);
        assert!((speed_factor(11) - 1.8).abs() < 1e-6);
        assert!((speed_factor(50) - SPEED_CAP).abs() < 1e-6);
        assert!((spawn_gap(1) - GAP_START).abs() < 1e-6);
        assert!(spawn_gap(2) < spawn_gap(1));
        assert!((spawn_gap(100) - GAP_FLOOR).abs() < 1e-6);
    }

    #[test]
    fn balloons_start_wholly_inside_the_area() {
        let mut fresh = Game::default();
        fresh.offer();
        fresh.start(11);
        for _ in 0..600 {
            fresh.step(1.0 / 60.0, &AREA, [2000.0, 410.0]);
            for b in fresh.balloons() {
                assert!(b.y - b.r * ASPECT >= AREA.y0, "{b:?}");
                assert!(b.x - b.r >= AREA.x0 && b.x + b.r <= AREA.x1, "{b:?}");
            }
        }
        assert!(!fresh.balloons().is_empty());
    }

    #[test]
    fn the_offer_comes_and_goes_with_the_carry() {
        let mut g = Game::default();
        assert!(g.offer());
        assert_eq!(g.phase(), Phase::Offer);
        assert!(!g.owns_lamp());
        assert!(g.withdraw());
        assert_eq!(g.phase(), Phase::Off);
        assert!(!g.withdraw());
    }

    #[test]
    fn an_idle_game_asks_for_no_frames() {
        let mut g = Game::default();
        assert!(!g.needs_frames());
        g.offer();
        assert!(!g.needs_frames());
        g.start(1);
        assert!(g.needs_frames());
        run(&mut g, 1.0);
        g.exit();
        // The beam widens back, then it is quiet.
        assert!(g.needs_frames());
        run(&mut g, 3.0);
        assert!(!g.needs_frames());
        assert!(g.beam().is_none());
    }

    #[test]
    fn the_gun_fires_by_itself_without_end_once_the_beam_is_sharp() {
        let mut g = playing();
        run(&mut g, 0.2);
        assert!(g.bullets().is_empty(), "no shot while the beam narrows");
        let mut shots = 0;
        let mut last = f32::MAX;
        for _ in 0..(20.0 * 60.0) as usize {
            g.step(1.0 / 60.0, &AREA, BASE);
            if g.since_shot() < last {
                shots += 1;
            }
            last = g.since_shot();
            g.lives = LIVES;
        }
        // 20 s at one shot per 0.12 s, the first after the beam is sharp.
        assert!(shots > 150, "{shots}");
        assert!(shots <= (20.0 / FIRE_EVERY) as usize + 1, "{shots}");
    }

    #[test]
    fn a_hit_pops_the_balloon_scores_and_throws_confetti() {
        let mut g = playing();
        g.sharp = 1.0;
        g.balloons.push(Balloon {
            x: 340.0,
            y: 300.0,
            r: 15.0,
            v: 0.0,
            ph: 0.0,
            colour: COLOURS[0],
        });
        g.spawn_in = 100.0;
        run(&mut g, 0.5);
        assert!(g.balloons().is_empty());
        assert_eq!(g.score(), POINTS_PER_HIT);
        assert!(!g.bits().is_empty());
        assert_eq!(g.bits()[0].colour, COLOURS[0]);
    }

    #[test]
    fn bullets_stay_in_the_beam_when_the_aim_turns() {
        let mut g = playing();
        g.sharp = 1.0;
        g.spawn_in = 100.0;
        run(&mut g, 0.5);
        assert!(g.bullets().len() > 2);
        g.aim_at(BASE, [BASE[0] + 300.0, BASE[1] - 100.0]);
        for _ in 0..30 {
            g.step(1.0 / 60.0, &AREA, BASE);
            let d = aim_dir(g.aim());
            for b in g.bullets() {
                // The distance from the beam's axis is 0 for every bullet in the air.
                let (dx, dy) = (b.x - BASE[0], b.y - BASE[1]);
                assert!((dx * d[1] - dy * d[0]).abs() < 1e-2, "{b:?}");
                assert!(dx * d[0] + dy * d[1] > 0.0);
            }
        }
    }

    #[test]
    fn a_miss_keeps_the_balloon() {
        let mut g = playing();
        g.sharp = 1.0;
        g.aim_at(BASE, [680.0, 410.0 - 1.0]);
        g.aim = g.aim_goal;
        g.balloons.push(Balloon {
            x: 60.0,
            y: 100.0,
            r: 15.0,
            v: 0.0,
            ph: 0.0,
            colour: COLOURS[1],
        });
        g.spawn_in = 100.0;
        run(&mut g, 1.0);
        assert_eq!(g.balloons().len(), 1);
        assert_eq!(g.score(), 0);
    }

    #[test]
    fn three_lost_balloons_end_the_game_and_keep_the_best() {
        let mut g = playing();
        g.score = 120;
        for x in [100.0, 200.0, 300.0] {
            g.balloons.push(Balloon {
                x,
                y: AREA.y1 - ESCAPE_PT + 1.0,
                r: 12.0,
                v: 0.0,
                ph: 0.0,
                colour: COLOURS[2],
            });
        }
        g.spawn_in = 100.0;
        g.step(1.0 / 60.0, &AREA, BASE);
        assert_eq!(g.lives(), 0);
        assert_eq!(g.phase(), Phase::Over);
        assert_eq!(g.best(), 120);
        assert!(g.owns_lamp());
        g.start(9);
        assert_eq!(g.score(), 0);
        assert_eq!(g.best(), 120);
        assert_eq!(g.lives(), LIVES);
    }

    #[test]
    fn the_level_goes_up_every_200_points_with_a_banner() {
        let mut g = playing();
        g.banner = 0.0;
        g.score = 190;
        g.sharp = 1.0;
        g.balloons.push(Balloon {
            x: 340.0,
            y: 300.0,
            r: 15.0,
            v: 0.0,
            ph: 0.0,
            colour: COLOURS[3],
        });
        g.spawn_in = 100.0;
        run(&mut g, 0.5);
        assert_eq!(g.level(), 2);
        assert!(g.banner() > 0.0);
    }

    #[test]
    fn the_aim_stays_above_the_horizon() {
        let mut g = playing();
        g.aim_at(BASE, [BASE[0] + 100.0, BASE[1] + 50.0]);
        assert!((g.aim_goal - AIM_MAX).abs() < 1e-6);
        g.aim_at(BASE, [BASE[0] - 100.0, BASE[1] + 50.0]);
        assert!((g.aim_goal + AIM_MAX).abs() < 1e-6);
        g.aim_at(BASE, [BASE[0], 0.0]);
        assert!(g.aim_goal.abs() < 1e-6);
    }

    #[test]
    fn a_long_gap_is_clamped_and_a_pause_freezes_the_game() {
        let mut g = playing();
        g.balloons.push(Balloon {
            x: 100.0,
            y: 50.0,
            r: 12.0,
            v: 30.0,
            ph: 0.0,
            colour: COLOURS[4],
        });
        g.spawn_in = 100.0;
        g.step(10.0, &AREA, BASE);
        assert!(g.balloons()[0].y < 50.0 + 30.0 * MAX_DT + 1e-3);
        g.set_paused(true);
        let y = g.balloons()[0].y;
        run(&mut g, 3.0);
        assert!((g.balloons()[0].y - y).abs() < 1e-6);
        assert!(
            !g.needs_frames(),
            "a paused game with a settled beam is quiet"
        );
    }

    #[test]
    fn the_offer_is_centred_and_folds_in_a_narrow_area() {
        let [a, b, c] = offer_rects(&AREA);
        assert!((a.x0 - AREA.x0 - (AREA.x1 - c.x1)).abs() < 1e-3);
        for (l, r) in [(a, b), (b, c)] {
            assert!((r.x0 - l.x1 - START_GAP).abs() < 1e-3 && (l.y0 - r.y0).abs() < 1e-6);
        }
        let narrow = Rect {
            x1: AREA.x0 + 300.0,
            ..AREA
        };
        let [a, b, c] = offer_rects(&narrow);
        for (u, l) in [(a, b), (b, c)] {
            assert!((u.x0 - l.x0).abs() < 1e-6 && l.y0 >= u.y1 + START_GAP - 1e-3);
        }
        assert!(a.x0 >= narrow.x0 && c.x1 <= narrow.x1);
    }

    #[test]
    fn buttons_answer_only_in_their_phase() {
        let mut g = Game::default();
        let mid = |r: &Rect| [f32::midpoint(r.x0, r.x1), f32::midpoint(r.y0, r.y1)];
        let [start, blast, smash] = offer_rects(&AREA);
        let p = mid(&start);
        assert_eq!(g.button_at(&AREA, p), None);
        g.offer();
        assert_eq!(g.button_at(&AREA, p), Some(Button::Start));
        assert_eq!(g.button_at(&AREA, mid(&blast)), Some(Button::Blast));
        assert_eq!(g.button_at(&AREA, mid(&smash)), Some(Button::Break));
        g.start(3);
        assert_eq!(g.button_at(&AREA, p), None);
        g.phase = Phase::Over;
        let a = again_rect(&AREA);
        let q = [f32::midpoint(a.x0, a.x1), f32::midpoint(a.y0, a.y1)];
        assert_eq!(g.button_at(&AREA, q), Some(Button::Again));
    }
}
