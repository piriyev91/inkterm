//! The emerald maze game without a window (docs/specs/maze-game.md): the 15 levels, the fixed
//! maze of each level, walking and turning with collision, the timer, the exit and the saved
//! progress. The Games window (`games_win.rs`) drives it and the renderer draws it.

use std::path::Path;

/// Number of levels.
pub const LEVELS: u8 = 15;
/// Walking speed (cells per second).
pub const WALK: f32 = 1.68;
/// Turning speed with the keys (radians per second).
pub const TURN: f32 = 2.2;
/// Turn per point of a horizontal drag (radians).
pub const DRAG_YAW: f32 = 0.006;
/// Pitch per point of a vertical drag (radians).
pub const DRAG_PITCH: f32 = 0.004;
/// Highest and lowest pitch (radians).
pub const PITCH_MAX: f32 = 0.6;
/// The player's radius against the walls (cells).
pub const RADIUS: f32 = 0.22;
/// Eye height (cells; a wall is 1 high).
pub const EYE: f32 = 0.5;
/// Distance from the exit's centre that finishes the level (cells, on the floor plane).
pub const EXIT_REACH: f32 = 0.45;
/// Longest step taken at once (s); a longer gap (sleep, a stalled frame) is cut to this.
pub const MAX_DT: f32 = 0.05;

/// The fixed seed of each level: level `n` always builds the same maze.
const SEEDS: [u64; LEVELS as usize] = [
    0x9E37_79B9_7F4A_7C15,
    0xD1B5_4A32_D192_ED03,
    0x8CB9_2BA7_2F3D_8DD7,
    0xABC9_8388_FB8F_AC03,
    0xC2B2_AE3D_27D4_EB4F,
    0x1656_67B1_9E37_79F9,
    0x27D4_EB2F_1656_67C5,
    0x94D0_49BB_1331_11EB,
    0xBF58_476D_1CE4_E5B9,
    0x6A09_E667_F3BC_C909,
    0xBB67_AE85_84CA_A73B,
    0x3C6E_F372_FE94_F82B,
    0xA54F_F53A_5F1D_36F1,
    0x510E_527F_ADE6_82D1,
    0x9B05_688C_2B3E_6C1F,
];

/// Cells per side of a level's maze: 9 at level 1, 2 more per level, 37 at level 15.
pub fn size_of(level: u8) -> usize {
    9 + 2 * usize::from(level.clamp(1, LEVELS) - 1)
}

/// Strength of the exit light: full on levels 1-5, 0.6 on 6-10, 0.4 on 11-15.
pub fn exit_light(level: u8) -> f32 {
    match level {
        0..=5 => 1.0,
        6..=10 => 0.6,
        _ => 0.4,
    }
}

/// Whether the mini map is shown: levels 1-10 only.
pub fn map_shown(level: u8) -> bool {
    level <= 10
}

/// A square maze of `n` cells per side (`n` odd): wall cells around passages one cell wide,
/// the start at (1, 1) and the exit at (n-2, n-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Maze {
    n: usize,
    /// Row-major, `true` for a wall; row = z, column = x.
    walls: Vec<bool>,
}

impl Maze {
    /// The maze of `level` (always the same one).
    pub fn of_level(level: u8) -> Self {
        let l = level.clamp(1, LEVELS);
        Self::generate(size_of(l), SEEDS[usize::from(l - 1)])
    }

    /// A perfect maze by depth-first carving from (1, 1) with a seeded xorshift generator.
    pub fn generate(n: usize, seed: u64) -> Self {
        let n = n.max(5) | 1;
        let mut walls = vec![true; n * n];
        let mut rng = seed | 1;
        let mut next = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        walls[n + 1] = false;
        let mut stack = vec![(1usize, 1usize)];
        while let Some(&(x, z)) = stack.last() {
            let mut options = [(0usize, 0usize); 4];
            let mut count = 0;
            for (dx, dz) in [(2isize, 0isize), (-2, 0), (0, 2), (0, -2)] {
                let (nx, nz) = (x.cast_signed() + dx, z.cast_signed() + dz);
                if nx > 0 && nz > 0 && (nx as usize) < n - 1 && (nz as usize) < n - 1 {
                    let (nx, nz) = (nx as usize, nz as usize);
                    if walls[nz * n + nx] {
                        options[count] = (nx, nz);
                        count += 1;
                    }
                }
            }
            if count == 0 {
                stack.pop();
                continue;
            }
            let (nx, nz) = options[(next() % count as u64) as usize];
            walls[z.midpoint(nz) * n + x.midpoint(nx)] = false;
            walls[nz * n + nx] = false;
            stack.push((nx, nz));
        }
        Self { n, walls }
    }

    /// Cells per side.
    pub fn size(&self) -> usize {
        self.n
    }

    /// Whether cell (x, z) is a wall; outside the maze counts as wall.
    pub fn wall(&self, x: isize, z: isize) -> bool {
        x < 0
            || z < 0
            || x as usize >= self.n
            || z as usize >= self.n
            || self.walls[z as usize * self.n + x as usize]
    }

    /// Whether the point (x, z) in cell units lies in a wall cell.
    pub fn wall_at(&self, x: f32, z: f32) -> bool {
        self.wall(x.floor() as isize, z.floor() as isize)
    }

    /// One byte per cell, row-major (255 wall, 0 passage): the renderer's maze texture.
    pub fn texels(&self) -> Vec<u8> {
        self.walls
            .iter()
            .map(|&w| if w { 255 } else { 0 })
            .collect()
    }

    /// The exit's centre on the floor plane (x, z).
    pub fn exit(&self) -> [f32; 2] {
        let e = (self.n - 2) as f32 + 0.5;
        [e, e]
    }
}

/// The keys held this frame: forward/back (+1 / -1) and turn right/left (+1 / -1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    /// +1 forward, -1 back, 0 none.
    pub walk: i8,
    /// +1 right, -1 left, 0 none.
    pub turn: i8,
}

/// A level being played.
#[derive(Debug, Clone)]
pub struct Play {
    level: u8,
    maze: Maze,
    pos: [f32; 3],
    yaw: f32,
    pitch: f32,
    elapsed: f32,
    done: bool,
}

impl Play {
    /// Starts `level` at (1.5, 1.5) facing the open side of the start cell.
    pub fn new(level: u8) -> Self {
        let level = level.clamp(1, LEVELS);
        let maze = Maze::of_level(level);
        // The view looks along (sin yaw, cos yaw) on (x, z): 0 is +z, pi/2 is +x.
        let yaw = if maze.wall(2, 1) {
            0.0
        } else {
            std::f32::consts::FRAC_PI_2
        };
        Self {
            level,
            maze,
            pos: [1.5, EYE, 1.5],
            yaw,
            pitch: 0.0,
            elapsed: 0.0,
            done: false,
        }
    }

    /// The level number (1-15).
    pub fn level(&self) -> u8 {
        self.level
    }

    /// The maze.
    pub fn maze(&self) -> &Maze {
        &self.maze
    }

    /// Eye position (x, height, z).
    pub fn pos(&self) -> [f32; 3] {
        self.pos
    }

    /// View direction around the vertical axis (radians).
    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    /// View direction up or down (radians).
    pub fn pitch(&self) -> f32 {
        self.pitch
    }

    /// Time on this level (s).
    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Whether the exit was reached.
    pub fn done(&self) -> bool {
        self.done
    }

    /// The exit light's centre (x, height, z) at this level's time: it bobs 0.04 around 0.45.
    pub fn exit_light_pos(&self) -> [f32; 3] {
        let [x, z] = self.maze.exit();
        [x, 0.45 + 0.04 * (self.elapsed * 2.5).sin(), z]
    }

    /// A drag of (dx, dy) points turns the view.
    pub fn look(&mut self, dx: f32, dy: f32) {
        if self.done {
            return;
        }
        self.yaw += dx * DRAG_YAW;
        self.pitch = (self.pitch - dy * DRAG_PITCH).clamp(-PITCH_MAX, PITCH_MAX);
    }

    /// Advances by `dt` seconds with the held keys. Returns the time in milliseconds when this
    /// step reaches the exit.
    pub fn step(&mut self, dt: f32, held: Held) -> Option<u32> {
        if self.done {
            return None;
        }
        let dt = dt.clamp(0.0, MAX_DT);
        self.elapsed += dt;
        self.yaw += f32::from(held.turn) * TURN * dt;
        let d = f32::from(held.walk) * WALK * dt;
        let (dx, dz) = (self.yaw.sin() * d, self.yaw.cos() * d);
        if self.free(self.pos[0] + dx, self.pos[2]) {
            self.pos[0] += dx;
        }
        if self.free(self.pos[0], self.pos[2] + dz) {
            self.pos[2] += dz;
        }
        let [ex, ez] = self.maze.exit();
        if (self.pos[0] - ex).hypot(self.pos[2] - ez) < EXIT_REACH {
            self.done = true;
            return Some((self.elapsed * 1000.0).round() as u32);
        }
        None
    }

    /// Whether a player at (x, z) clears every wall by `RADIUS`.
    fn free(&self, x: f32, z: f32) -> bool {
        let r = RADIUS;
        !self.maze.wall_at(x - r, z - r)
            && !self.maze.wall_at(x + r, z - r)
            && !self.maze.wall_at(x - r, z + r)
            && !self.maze.wall_at(x + r, z + r)
    }
}

/// Saved progress: the highest open level and the best time of each finished level.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    /// File format version (1).
    pub version: u32,
    /// Highest level that can be played (1-15).
    pub unlocked: u8,
    /// Best time per level in milliseconds; `None` until finished.
    pub best_ms: Vec<Option<u32>>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            version: 1,
            unlocked: 1,
            best_ms: vec![None; usize::from(LEVELS)],
        }
    }
}

impl Progress {
    /// Reads `path`; a missing or unreadable file, or one of another version, gives a fresh
    /// start. Values out of range are pulled into range.
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        match serde_json::from_str::<RawProgress>(&text) {
            Ok(raw) if raw.version == 1 => raw.into_progress(),
            _ => Self::default(),
        }
    }

    /// Writes `path` atomically (temporary file, fsync, rename; 0600), creating the folder.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::layout::session::write_atomic(path, text.as_bytes())
    }

    /// Whether `level` can be played.
    pub fn open(&self, level: u8) -> bool {
        (1..=self.unlocked).contains(&level)
    }

    /// The best time of `level`, if finished.
    pub fn best(&self, level: u8) -> Option<u32> {
        self.best_ms
            .get(usize::from(level.max(1) - 1))
            .copied()
            .flatten()
    }

    /// Records a finish: keeps the better time and opens the next level. Returns whether the
    /// time is a new best.
    pub fn record(&mut self, level: u8, ms: u32) -> bool {
        let level = level.clamp(1, LEVELS);
        let slot = &mut self.best_ms[usize::from(level - 1)];
        let best = slot.is_none_or(|b| ms < b);
        if best {
            *slot = Some(ms);
        }
        self.unlocked = self.unlocked.max((level + 1).min(LEVELS));
        best
    }
}

/// The file as read: wide integers, pulled into range by [`RawProgress::into_progress`].
#[derive(serde::Deserialize)]
struct RawProgress {
    version: i64,
    unlocked: i64,
    best_ms: Vec<Option<i64>>,
}

impl RawProgress {
    fn into_progress(self) -> Progress {
        let mut best_ms: Vec<Option<u32>> = self
            .best_ms
            .into_iter()
            .map(|b| {
                b.filter(|v| *v > 0)
                    .map(|v| v.min(i64::from(u32::MAX)) as u32)
            })
            .collect();
        best_ms.resize(usize::from(LEVELS), None);
        Progress {
            version: 1,
            unlocked: self.unlocked.clamp(1, i64::from(LEVELS)) as u8,
            best_ms,
        }
    }
}

/// "mm:ss" of a time in seconds.
pub fn clock(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Breadth-first distance from the start to the exit, `None` when cut off.
    fn path_len(m: &Maze) -> Option<usize> {
        let n = m.size();
        let mut seen = vec![false; n * n];
        let mut q = std::collections::VecDeque::from([((1usize, 1usize), 0usize)]);
        seen[n + 1] = true;
        while let Some(((x, z), d)) = q.pop_front() {
            if (x, z) == (n - 2, n - 2) {
                return Some(d);
            }
            for (dx, dz) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
                let (nx, nz) = (x.cast_signed() + dx, z.cast_signed() + dz);
                if !m.wall(nx, nz) && !seen[nz as usize * n + nx as usize] {
                    seen[nz as usize * n + nx as usize] = true;
                    q.push_back(((nx as usize, nz as usize), d + 1));
                }
            }
        }
        None
    }

    #[test]
    fn levels_grow_from_9_to_37_and_darken() {
        assert_eq!(size_of(1), 9);
        assert_eq!(size_of(15), 37);
        assert_eq!(size_of(0), 9);
        assert_eq!(size_of(99), 37);
        assert!((exit_light(5) - 1.0).abs() < 1e-6);
        assert!((exit_light(6) - 0.6).abs() < 1e-6);
        assert!((exit_light(11) - 0.4).abs() < 1e-6);
        assert!(map_shown(10) && !map_shown(11));
    }

    #[test]
    fn every_level_is_fixed_closed_and_solvable() {
        for level in 1..=LEVELS {
            let m = Maze::of_level(level);
            assert_eq!(m, Maze::of_level(level), "level {level} changes");
            let n = m.size();
            assert_eq!(n, size_of(level));
            for i in 0..n.cast_signed() {
                for edge in [
                    (i, 0),
                    (0, i),
                    (i, n.cast_signed() - 1),
                    (n.cast_signed() - 1, i),
                ] {
                    assert!(
                        m.wall(edge.0, edge.1),
                        "level {level} has a hole at {edge:?}"
                    );
                }
            }
            assert!(!m.wall(1, 1) && !m.wall(n.cast_signed() - 2, n.cast_signed() - 2));
            let len = path_len(&m).expect("solvable");
            assert!(len >= n - 3, "level {level} is trivial: {len}");
        }
        assert_ne!(Maze::of_level(1), Maze::of_level(2));
    }

    #[test]
    fn the_player_starts_facing_an_open_cell_and_cannot_enter_walls() {
        for level in 1..=LEVELS {
            let mut p = Play::new(level);
            let [x, _, z] = p.pos();
            let ahead = (x + p.yaw().sin(), z + p.yaw().cos());
            assert!(!p.maze().wall_at(ahead.0, ahead.1), "level {level}");
            for _ in 0..600 {
                p.step(1.0 / 60.0, Held { walk: 1, turn: 1 });
                let [x, _, z] = p.pos();
                assert!(p.free(x, z), "level {level} inside a wall at {x},{z}");
            }
        }
    }

    #[test]
    fn walking_speed_and_turning_follow_the_constants() {
        let mut p = Play::new(1);
        let y0 = p.yaw();
        p.step(0.05, Held { walk: 0, turn: 1 });
        assert!((p.yaw() - y0 - TURN * 0.05).abs() < 1e-5);
        let mut p = Play::new(1);
        let a = p.pos();
        p.step(0.05, Held { walk: 1, turn: 0 });
        let b = p.pos();
        let moved = (b[0] - a[0]).hypot(b[2] - a[2]);
        assert!((moved - WALK * 0.05).abs() < 1e-4, "{moved}");
        // A long gap is cut to MAX_DT.
        let mut p = Play::new(1);
        p.step(3.0, Held::default());
        assert!((p.elapsed() - MAX_DT).abs() < 1e-6);
    }

    #[test]
    fn dragging_turns_and_clamps_the_pitch() {
        let mut p = Play::new(1);
        let y0 = p.yaw();
        p.look(100.0, -1000.0);
        assert!((p.yaw() - y0 - 0.6).abs() < 1e-5);
        assert!((p.pitch() - PITCH_MAX).abs() < 1e-6);
        p.look(0.0, 2000.0);
        assert!((p.pitch() + PITCH_MAX).abs() < 1e-6);
    }

    #[test]
    fn reaching_the_exit_finishes_once_with_the_time() {
        let mut p = Play::new(1);
        let [ex, ez] = p.maze().exit();
        p.elapsed = 12.3456;
        p.pos = [ex - 0.3, EYE, ez];
        let ms = p.step(0.0, Held::default());
        assert_eq!(ms, Some(12346));
        assert!(p.done());
        assert_eq!(p.step(0.016, Held { walk: 1, turn: 0 }), None);
        p.look(50.0, 0.0);
        assert!((p.pos()[0] - (ex - 0.3)).abs() < 1e-6);
    }

    #[test]
    fn progress_records_best_times_and_opens_the_next_level() {
        let mut g = Progress::default();
        assert!(g.open(1) && !g.open(2));
        assert!(g.record(1, 30_000));
        assert!(g.open(2) && !g.open(3));
        assert!(!g.record(1, 31_000));
        assert_eq!(g.best(1), Some(30_000));
        assert!(g.record(1, 29_000));
        assert_eq!(g.best(1), Some(29_000));
        g.record(15, 1);
        assert_eq!(g.unlocked, 15);
        assert!(!g.open(0) && !g.open(16));
    }

    #[test]
    fn progress_round_trips_and_survives_bad_files() {
        let dir = std::env::temp_dir().join(format!("inkterm-maze-{}", std::process::id()));
        let path = dir.join("games.json");
        let mut g = Progress::default();
        g.record(3, 4242);
        g.save(&path).expect("save");
        assert_eq!(Progress::load(&path), g);
        assert!(!path.with_extension("json.tmp").exists());
        std::fs::write(&path, "{not json").expect("write");
        assert_eq!(Progress::load(&path), Progress::default());
        std::fs::write(&path, r#"{"version":1,"unlocked":99,"best_ms":[5]}"#).expect("write");
        let p = Progress::load(&path);
        assert_eq!(p.unlocked, LEVELS);
        assert_eq!(p.best_ms.len(), usize::from(LEVELS));
        assert_eq!(p.best(1), Some(5));
        // Numbers outside the stored types are pulled in, not refused.
        std::fs::write(
            &path,
            r#"{"version":1,"unlocked":300,"best_ms":[-1,99999999999]}"#,
        )
        .expect("write");
        let p = Progress::load(&path);
        assert_eq!(p.unlocked, LEVELS);
        assert_eq!(p.best(1), None);
        assert_eq!(p.best(2), Some(u32::MAX));
        // The file is private to the user.
        g.save(&path).expect("save");
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(&path).expect("meta").permissions(),
        );
        assert_eq!(mode & 0o777, 0o600);
        std::fs::write(&path, r#"{"version":2,"unlocked":3,"best_ms":[]}"#).expect("write");
        assert_eq!(Progress::load(&path), Progress::default());
        assert_eq!(
            Progress::load(&dir.join("missing.json")),
            Progress::default()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_clock_reads_minutes_and_seconds() {
        assert_eq!(clock(0.0), "00:00");
        assert_eq!(clock(83.9), "01:23");
        assert_eq!(clock(-4.0), "00:00");
    }
}
