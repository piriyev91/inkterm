//! The letter blast (`docs/specs/letter-blast.md`): a click blasts the letters around it off the
//! page, they fall to the floor of their pane and lie there in a heap until Esc sends them home.
//! This is the motion, free of window state so it is tested headless; which letters a click hits,
//! the blank cells, input and drawing are in `win/blast.rs`. Only the picture of the letters
//! moves, never the text.
//!
//! Units: window points (y down), seconds, degrees.

use crate::layout::tree::PaneId;
use inkterm_render::fall::splitmix64;

/// Reach of a blast in cell widths (21 pt at the default size, D405).
pub(crate) const RADIUS_CELLS: f32 = 7.0 / 3.0;
/// The button held this long fires by itself (s, D406),
pub(crate) const HOLD: f32 = 2.0;
/// every this many seconds.
pub(crate) const EVERY: f32 = 0.4;
/// Letters away at a time, as many as a clear drops.
pub(crate) const MAX_LETTERS: usize = 4000;
/// How long a blast is seen (s).
pub(crate) const BOOM_FOR: f32 = 1.2;
/// The middle of a letter that lies on the floor is this far above it.
pub(crate) const REST: f32 = 6.0;
/// Width of a column of the heap.
pub(crate) const COLUMN: f32 = 5.0;
/// Longest step (s): a window that comes back after a pause does not drop everything at once.
const MAX_DT: f32 = 0.05;
const SUBSTEP: f32 = 1.0 / 120.0;
const GRAVITY: f32 = 1300.0;
/// The front of a blast (pt/s): the near letters leave first.
const FRONT: f32 = 700.0;
/// How far a letter stays off the walls of its pane.
const WALL: f32 = 6.0;
/// What a letter adds to the heap in its own column and in the two beside it.
const PILE: [f32; 3] = [1.6, 3.2, 1.6];
/// A heap steeper than this between two columns slides.
const STEEP: f32 = 4.5;
/// The way home: a letter stirs, then flies; the letters start this far apart, all within
/// [`BACK_ALL`].
const STIR: f32 = 0.25;
const FLY: f32 = 0.75;
const BACK_STEP: f32 = 0.11;
const BACK_ALL: f32 = 1.8;

/// A repeatable number in `0.0..1.0` for letter or blast `id`.
pub(crate) fn chance(id: u64, salt: u64) -> f32 {
    let x = splitmix64(id ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    (x >> 40) as f32 / (1_u64 << 24) as f32
}

/// The floor of one pane: where the middle of a letter comes to rest, per [`COLUMN`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ground {
    pub pane: PaneId,
    /// The walls.
    pub left: f32,
    pub right: f32,
    pub floor: Vec<f32>,
}

impl Ground {
    fn column(&self, x: f32) -> usize {
        let k = ((x - self.left) / COLUMN).floor().max(0.0) as usize;
        k.min(self.floor.len().saturating_sub(1))
    }

    fn floor_at(&self, x: f32) -> f32 {
        self.floor.get(self.column(x)).copied().unwrap_or(0.0)
    }

    /// Lays a letter at `x` on `heap`.
    fn pile(&self, heap: &mut [f32], x: f32) {
        let k = self.column(x);
        for (d, v) in PILE.into_iter().enumerate() {
            if let Some(h) = (k + d).checked_sub(1).and_then(|k| heap.get_mut(k)) {
                *h += v;
            }
        }
    }
}

/// What a letter does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    /// It flies, once the front of the blast has reached it.
    Air { wait: f32 },
    /// It lies this high on the heap.
    Rest { lift: f32 },
    /// It flies home; before 0 it waits for its turn.
    Back { age: f32, from: [f32; 2], turn: f32 },
}

/// A letter that is not in its cell.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Letter {
    pub pane: PaneId,
    /// Its line, which stays the same when the page scrolls.
    pub line: u64,
    /// Its cell now and the character there.
    pub row: usize,
    pub col: usize,
    pub ch: char,
    /// The middle of its cell.
    pub home: [f32; 2],
    /// The renderer's handle of its glyph.
    pub glyph: u64,
    /// The middle of the letter and its turn.
    pub at: [f32; 2],
    pub turn: f32,
    id: u64,
    v: [f32; 2],
    spin: f32,
    hops: u8,
    /// A cell nearer to the floor than a letter can lie: it does not rise above this line.
    sink: Option<f32>,
    stage: Stage,
}

/// The cell a new [`Letter`] leaves.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Origin {
    pub pane: PaneId,
    pub line: u64,
    pub row: usize,
    pub col: usize,
    pub ch: char,
    pub home: [f32; 2],
    pub glyph: u64,
}

/// A blast that is still seen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Boom {
    pub at: [f32; 2],
    pub radius: f32,
    pub age: f32,
    pub id: u64,
}

/// The game of one window.
#[derive(Debug, Clone, Default)]
pub(crate) struct Blast {
    playing: bool,
    /// How long the button is held, and when the next blast is due on that clock.
    held: Option<(f32, f32)>,
    letters: Vec<Letter>,
    booms: Vec<Boom>,
    /// Letters and blasts so far.
    count: u64,
    /// Blasts so far.
    shots: u32,
}

impl Blast {
    /// The game has the keys and the mouse.
    pub(crate) fn playing(&self) -> bool {
        self.playing
    }

    /// Not played, everybody home, nothing to be seen.
    pub(crate) fn is_idle(&self) -> bool {
        !self.playing && self.letters.is_empty() && self.booms.is_empty()
    }

    /// Something moves or is about to: frames are due.
    pub(crate) fn moving(&self) -> bool {
        self.held.is_some()
            || !self.booms.is_empty()
            || self
                .letters
                .iter()
                .any(|l| !matches!(l.stage, Stage::Rest { .. }))
    }

    pub(crate) fn letters(&self) -> &[Letter] {
        &self.letters
    }

    pub(crate) fn booms(&self) -> &[Boom] {
        &self.booms
    }

    /// How many blasts there were (`win/window_e2e.rs`).
    #[cfg(feature = "e2e-hooks")]
    pub(crate) fn booms_seen(&self) -> u32 {
        self.shots
    }

    /// The columns of `row` in `pane` whose letters are away.
    pub(crate) fn away(&self, pane: PaneId, row: usize) -> impl Iterator<Item = usize> + '_ {
        self.letters
            .iter()
            .filter(move |l| l.pane == pane && l.row == row)
            .map(|l| l.col)
    }

    /// The panes with letters away.
    pub(crate) fn panes(&self) -> Vec<PaneId> {
        let mut panes = Vec::new();
        for l in &self.letters {
            if !panes.contains(&l.pane) {
                panes.push(l.pane);
            }
        }
        panes
    }

    pub(crate) fn start(&mut self) {
        self.playing = true;
        self.held = None;
    }

    /// The game is over: the letters set out for home one by one, in random order.
    pub(crate) fn exit(&mut self) {
        self.playing = false;
        self.held = None;
        let mut order: Vec<usize> = (0..self.letters.len())
            .filter(|&i| !matches!(self.letters[i].stage, Stage::Back { .. }))
            .collect();
        order.sort_by_key(|&i| splitmix64(self.letters[i].id));
        let step = BACK_STEP.min(BACK_ALL / order.len().max(1) as f32);
        for (n, i) in order.into_iter().enumerate() {
            let l = &mut self.letters[i];
            l.stage = Stage::Back {
                age: -(n as f32) * step,
                from: l.at,
                // The short way round.
                turn: (l.turn + 180.0).rem_euclid(360.0) - 180.0,
            };
        }
    }

    /// The button went down (the first blast is the caller's).
    pub(crate) fn hold(&mut self) {
        self.held = Some((0.0, HOLD));
    }

    pub(crate) fn release(&mut self) {
        self.held = None;
    }

    /// How far the wait of a held button is (0 to 1); `None` while it is up.
    pub(crate) fn charge(&self) -> Option<f32> {
        self.held.map(|(t, _)| (t / HOLD).min(1.0))
    }

    /// The held button `dt` later: how many blasts are due.
    pub(crate) fn hold_step(&mut self, dt: f32) -> usize {
        let Some((t, next)) = &mut self.held else {
            return 0;
        };
        *t += dt.clamp(0.0, MAX_DT);
        let mut due = 0;
        while *t >= *next {
            *next += EVERY;
            due += 1;
        }
        due
    }

    /// Room for this many more letters.
    pub(crate) fn room(&self) -> usize {
        MAX_LETTERS.saturating_sub(self.letters.len())
    }

    /// A blast that is seen but hits nothing.
    pub(crate) fn boom(&mut self, at: [f32; 2], radius: f32) {
        self.count += 1;
        self.shots += 1;
        self.booms.push(Boom {
            at,
            radius,
            age: 0.0,
            id: self.count,
        });
    }

    /// A blast at `at` on `ground`: `fresh` are the cells it empties; the letters that already lie
    /// or fly within `radius` go up again.
    pub(crate) fn fire(&mut self, at: [f32; 2], radius: f32, ground: &Ground, fresh: &[Origin]) {
        self.boom(at, radius);
        let shot = self.count;
        for o in fresh {
            self.count += 1;
            let low = o.home[1] > ground.floor_at(o.home[0]);
            self.letters.push(Letter {
                pane: o.pane,
                line: o.line,
                row: o.row,
                col: o.col,
                ch: o.ch,
                home: o.home,
                glyph: o.glyph,
                at: o.home,
                turn: 0.0,
                id: self.count,
                v: [0.0; 2],
                spin: 0.0,
                hops: 0,
                sink: low.then_some(o.home[1]),
                stage: Stage::Air { wait: 0.0 },
            });
        }
        for l in self.letters.iter_mut().filter(|l| l.pane == ground.pane) {
            if matches!(l.stage, Stage::Back { .. }) {
                continue;
            }
            let (dx, dy) = (l.at[0] - at[0], l.at[1] - at[1]);
            let d = dx.hypot(dy);
            if d <= radius {
                l.kick(dx, dy, d, radius, shot);
            } else if matches!(l.stage, Stage::Rest { .. }) && dx.abs() < radius * 1.4 && dy < 0.0 {
                // What it lay on may be gone.
                l.stage = Stage::Air { wait: 0.0 };
                (l.v, l.spin) = ([0.0; 2], 0.0);
            }
        }
    }

    /// Moves everything on by `dt`. Returns the rows whose letters came home.
    pub(crate) fn step(&mut self, dt: f32, grounds: &[Ground]) -> Vec<(PaneId, usize)> {
        let dt = dt.clamp(0.0, MAX_DT);
        for b in &mut self.booms {
            b.age += dt;
        }
        self.booms.retain(|b| b.age < BOOM_FOR);
        let n = (dt / SUBSTEP).ceil().max(1.0);
        for g in grounds {
            let mut heap = vec![0.0; g.floor.len()];
            for l in self.letters.iter_mut().filter(|l| l.pane == g.pane) {
                if let Stage::Rest { lift } = l.stage {
                    // The snow under it may have grown.
                    l.at[1] = l.on(g.floor_at(l.at[0]) - lift);
                    g.pile(&mut heap, l.at[0]);
                }
            }
            for _ in 0..n as usize {
                for l in self.letters.iter_mut().filter(|l| l.pane == g.pane) {
                    l.step(dt / n, g, &mut heap);
                }
            }
        }
        let mut rows = Vec::new();
        self.letters.retain(|l| {
            let home = matches!(l.stage, Stage::Back { age, .. } if age >= STIR + FLY);
            if home {
                rows.push((l.pane, l.row));
            }
            !home
        });
        rows.sort_unstable_by_key(|&(p, r)| (p.0, r));
        rows.dedup();
        rows
    }

    /// Keeps the letters of `pane` that `find` still has a cell for: it gives the row and the
    /// middle of the cell.
    pub(crate) fn follow(
        &mut self,
        pane: PaneId,
        mut find: impl FnMut(&Letter) -> Option<(usize, [f32; 2])>,
    ) {
        self.letters.retain_mut(|l| {
            if l.pane != pane {
                return true;
            }
            let Some((row, home)) = find(l) else {
                return false;
            };
            (l.row, l.home) = (row, home);
            true
        });
    }

    /// The rows of `pane` with letters away.
    pub(crate) fn rows(&self, pane: PaneId) -> Vec<usize> {
        let mut rows: Vec<usize> = self
            .letters
            .iter()
            .filter(|l| l.pane == pane)
            .map(|l| l.row)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        rows
    }
}

impl Letter {
    /// A blast `d` away, in the direction `(dx, dy)`, throws it.
    fn kick(&mut self, dx: f32, dy: f32, d: f32, radius: f32, shot: u64) {
        let r = |salt: u64| chance(self.id, shot.wrapping_mul(8).wrapping_add(salt));
        let near = 1.0 - 0.55 * d / radius;
        let side = if d > 0.5 { dx / d.max(6.0) } else { 0.0 };
        let above = if dy < 0.0 { 50.0 * near } else { 0.0 };
        self.v = [
            side * 170.0 * near + 90.0 * (r(1) - 0.5),
            -(190.0 + 190.0 * near * (0.6 + 0.4 * r(2)) + above),
        ];
        self.spin = (r(3) - 0.5) * 900.0;
        self.hops = 0;
        self.stage = Stage::Air { wait: d / FRONT };
    }

    /// The line it lies on where the heap is at `top`.
    fn on(&self, top: f32) -> f32 {
        self.sink.map_or(top, |s| top.max(s))
    }

    fn step(&mut self, dt: f32, g: &Ground, heap: &mut [f32]) {
        match &mut self.stage {
            Stage::Rest { .. } => {}
            Stage::Air { wait } if *wait > 0.0 => *wait -= dt,
            Stage::Air { .. } => self.fly(dt, g, heap),
            Stage::Back { age, from, turn } => {
                *age += dt;
                let (t, from, turn) = (*age, *from, *turn);
                if t < 0.0 {
                    return;
                }
                if t < STIR {
                    let up = 5.0 * (std::f32::consts::PI * t / STIR).sin();
                    self.at = [from[0], from[1] - up];
                    self.turn = turn + 9.0 * (t * 50.0).sin();
                    return;
                }
                let u = ((t - STIR) / FLY).min(1.0);
                let u = u * u * (3.0 - 2.0 * u);
                let lerp = |a: f32, b: f32| a + (b - a) * u;
                let arc = 26.0 * (std::f32::consts::PI * u).sin();
                self.at = [
                    lerp(from[0], self.home[0]) + arc,
                    lerp(from[1], self.home[1]),
                ];
                self.turn = lerp(turn, 0.0);
            }
        }
    }

    fn fly(&mut self, dt: f32, g: &Ground, heap: &mut [f32]) {
        self.v[1] += GRAVITY * dt;
        self.at[0] += self.v[0] * dt;
        self.at[1] += self.v[1] * dt;
        self.turn += self.spin * dt;
        let (x0, x1) = (g.left + WALL, (g.right - WALL).max(g.left + WALL));
        if self.at[0] < x0 || self.at[0] > x1 {
            self.at[0] = self.at[0].clamp(x0, x1);
            self.v[0] *= -0.4;
        }
        let k = g.column(self.at[0]);
        let lift = heap.get(k).copied().unwrap_or(0.0);
        let top = self.on(g.floor_at(self.at[0]) - lift);
        if self.at[1] < top || self.v[1] < 0.0 {
            return;
        }
        self.at[1] = top;
        self.hops = self.hops.saturating_add(1);
        let hard = self.v[1];
        if hard > 160.0 && self.hops < 4 {
            let r = chance(self.id, 1000 + u64::from(self.hops));
            self.v = [self.v[0] * 0.55 + 50.0 * (r - 0.5), -hard * 0.32];
            self.spin *= 0.5;
            return;
        }
        let beside = |k: Option<usize>| k.and_then(|k| heap.get(k)).copied().unwrap_or(f32::MAX);
        let (left, right) = (beside(k.checked_sub(1)), beside(Some(k + 1)));
        if lift - left.min(right) > STEEP && self.hops < 14 {
            let way = if left < right { -1.0 } else { 1.0 };
            self.at[0] += way * COLUMN;
            self.v = [way * 30.0, 30.0];
            return;
        }
        self.stage = Stage::Rest { lift };
        (self.v, self.spin) = ([0.0; 2], 0.0);
        g.pile(heap, self.at[0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANE: PaneId = PaneId(3);
    const R: f32 = 21.0;
    const FRAME: f32 = 1.0 / 60.0;

    fn ground(pane: PaneId) -> Ground {
        Ground {
            pane,
            left: 0.0,
            right: 500.0,
            floor: vec![400.0; 100],
        }
    }

    /// The cells (9 x 19 pt) of a full page within [`R`] of `at`.
    fn cells(at: [f32; 2]) -> Vec<Origin> {
        let mut out = Vec::new();
        for row in 0..20 {
            for col in 0..50 {
                let home = [(col as f32 + 0.5) * 9.0, (row as f32 + 0.5) * 19.0];
                if (home[0] - at[0]).hypot(home[1] - at[1]) <= R {
                    out.push(Origin {
                        pane: PANE,
                        line: row as u64,
                        row,
                        col,
                        ch: 'a',
                        home,
                        glyph: (row * 50 + col) as u64,
                    });
                }
            }
        }
        out
    }

    fn run(b: &mut Blast, secs: f32) -> Vec<(PaneId, usize)> {
        let mut rows = Vec::new();
        for _ in 0..(secs / FRAME) as usize {
            rows.extend(b.step(FRAME, &[ground(PANE)]));
        }
        rows
    }

    fn blasted(at: [f32; 2]) -> Blast {
        let mut b = Blast::default();
        b.start();
        b.fire(at, R, &ground(PANE), &cells(at));
        b
    }

    #[test]
    fn letters_jump_up_fall_and_lie_still() {
        let mut b = blasted([200.0, 150.0]);
        let n = b.letters().len();
        assert!((5..=9).contains(&n), "{n} letters");
        let start: Vec<f32> = b.letters().iter().map(|l| l.at[1]).collect();
        run(&mut b, 0.12);
        for (l, y) in b.letters().iter().zip(start) {
            assert!(l.at[1] < y - 5.0, "a letter goes up first: {l:?}");
        }
        run(&mut b, 4.0);
        assert_eq!(b.letters().len(), n);
        for l in b.letters() {
            assert!(matches!(l.stage, Stage::Rest { .. }), "{l:?}");
            assert!((370.0..=400.0).contains(&l.at[1]), "{l:?}");
            assert!((0.0..400.0).contains(&l.at[0]), "{l:?}");
        }
        assert!(!b.moving(), "no frame is due while everything lies still");
        assert!(!b.is_idle());
    }

    #[test]
    fn they_come_home_one_by_one_upright() {
        let mut b = blasted([200.0, 150.0]);
        run(&mut b, 3.0);
        b.exit();
        assert!(!b.playing() && b.moving());
        run(&mut b, 0.9);
        assert_eq!(b.letters().len(), cells([200.0, 150.0]).len());
        let mut left = b.letters().len();
        let mut last = Vec::new();
        while !b.letters().is_empty() {
            last = b.letters().to_vec();
            b.step(FRAME, &[ground(PANE)]);
            assert!(left - b.letters().len() <= 1, "one at a time");
            left = b.letters().len();
        }
        let l = &last[0];
        let off = (l.at[0] - l.home[0]).hypot(l.at[1] - l.home[1]);
        assert!(off < 8.0 && l.turn.abs() < 5.0, "{l:?}");
        assert!(b.is_idle());
    }

    #[test]
    fn many_letters_are_home_within_three_seconds() {
        let mut b = Blast::default();
        b.start();
        for i in 0..40 {
            let at = [30.0 + 11.0 * i as f32, 40.0 + 60.0 * (i % 5) as f32];
            b.fire(at, R, &ground(PANE), &cells(at));
        }
        run(&mut b, 5.0);
        assert!(!b.moving() && b.letters().len() > 200);
        for l in b.letters() {
            assert!((0.0..=500.0).contains(&l.at[0]) && l.at[1] <= 400.0);
        }
        b.exit();
        let rows = run(&mut b, 2.9);
        assert!(b.is_idle(), "{} left", b.letters().len());
        assert!(rows.len() > 10);
    }

    #[test]
    fn a_held_button_fires_after_two_seconds_every_four_tenths() {
        let mut b = Blast::default();
        b.start();
        assert_eq!((b.hold_step(FRAME), b.charge()), (0, None));
        b.hold();
        let mut at = Vec::new();
        for i in 1..=240 {
            for _ in 0..b.hold_step(FRAME) {
                at.push(i as f32 * FRAME);
            }
        }
        assert_eq!(at.len(), 5, "{at:?}");
        for (n, t) in at.iter().enumerate() {
            assert!((t - 2.0 - 0.4 * n as f32).abs() < 0.03, "{at:?}");
        }
        assert_eq!(b.charge(), Some(1.0));
        b.release();
        assert_eq!((b.hold_step(FRAME), b.charge()), (0, None));
    }

    #[test]
    fn a_letter_on_the_floor_goes_up_again_and_what_lay_on_it_drops() {
        let mut b = blasted([200.0, 150.0]);
        run(&mut b, 4.0);
        let at = b.letters()[0].at;
        b.fire(at, R, &ground(PANE), &[]);
        assert!(b.letters().iter().any(|l| l.v[1] < -100.0));
        run(&mut b, 4.0);
        assert!(!b.moving());
        // Another pane's letters do not feel it.
        let before = b.letters().to_vec();
        b.fire(at, R, &ground(PaneId(9)), &[]);
        assert_eq!(b.letters(), before);
    }

    /// Deep snow: a cell below its surface.
    #[test]
    fn a_letter_never_jumps_up_to_the_floor() {
        let at = [200.0, 370.0];
        let mut g = ground(PANE);
        g.floor = vec![350.0; 100];
        let mut b = Blast::default();
        b.fire(at, R, &g, &cells(at));
        for _ in 0..240 {
            let before: Vec<f32> = b.letters().iter().map(|l| l.at[1]).collect();
            b.step(FRAME, std::slice::from_ref(&g));
            for (l, y) in b.letters().iter().zip(before) {
                assert!((l.at[1] - y).abs() < 14.0, "{l:?} from {y}");
            }
        }
        assert!(!b.moving());
    }

    #[test]
    fn letters_follow_their_line_or_go() {
        let mut b = blasted([200.0, 150.0]);
        let row = b.letters()[0].row;
        let gone = b.letters().iter().filter(|l| l.row == row).count();
        let n = b.letters().len();
        b.follow(PANE, |l| (l.row != row).then_some((l.row - 1, [1.0, 2.0])));
        assert_eq!(b.letters().len(), n - gone);
        assert!(b.letters().iter().all(|l| l.home[0] < 1.5));
        assert!(b.away(PANE, row).count() > 0, "the row below moved up");
        b.follow(PANE, |_| None);
        assert!(b.letters().is_empty() && b.rows(PANE).is_empty());
    }
}
