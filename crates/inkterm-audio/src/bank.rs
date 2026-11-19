//! Embedded sound bank, random variant choice, pitch/gain variation and key-repeat limit
//! (SPEC FR-SND-2, FR-SND-5..10).

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::synth::Family;
use crate::wav;

/// Key class of the mechanical pack (FR-SND-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MechClass {
    /// Printable keys, Tab, Escape, navigation and function keys.
    Alpha,
    /// Space bar.
    Space,
    /// Enter and keypad Enter.
    Enter,
    /// Backspace.
    Backspace,
    /// Shift, Control, Option, Command, Caps Lock.
    Modifier,
}

impl MechClass {
    /// Every class, in file-listing order.
    pub const ALL: [MechClass; 5] = [
        MechClass::Alpha,
        MechClass::Space,
        MechClass::Enter,
        MechClass::Backspace,
        MechClass::Modifier,
    ];

    /// File-name stem (`alpha`, `space`, ...).
    #[must_use]
    pub fn stem(self) -> &'static str {
        match self {
            MechClass::Alpha => "alpha",
            MechClass::Space => "space",
            MechClass::Enter => "enter",
            MechClass::Backspace => "backspace",
            MechClass::Modifier => "modifier",
        }
    }

    /// Class for a file-name stem.
    #[must_use]
    pub fn from_stem(stem: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.stem() == stem)
    }

    /// Longest allowed sample in milliseconds (SPEC 4 "Format and size budget"): alpha and
    /// modifier 120 / 80 (down / up); space, enter and backspace 220 / 120.
    #[must_use]
    pub fn max_ms(self, up: bool) -> u32 {
        match (self, up) {
            (MechClass::Alpha | MechClass::Modifier, false) => 120,
            (MechClass::Alpha | MechClass::Modifier, true) => 80,
            (_, false) => 220,
            (_, true) => 120,
        }
    }

    /// File name of one recorded variant, for example `mech_alpha_down_2.wav`.
    #[must_use]
    pub fn file_name(self, up: bool, variant: usize) -> String {
        let dir = if up { "up" } else { "down" };
        format!("mech_{}_{dir}_{variant}.wav", self.stem())
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|&c| c == self).unwrap_or(0)
    }
}

/// Sound pack (FR-SND-5): which sounds typing plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pack {
    /// Recorded soft tactile switches (default).
    #[default]
    Mechanical,
    /// The synthesised typewriter bank.
    Typewriter,
}

/// What happened that deserves a sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundKind {
    /// Printable key.
    Key,
    /// Space bar.
    Space,
    /// Return / Enter.
    Return,
    /// Backspace.
    Backspace,
    /// Terminal bell.
    Bell,
    /// A key of the mechanical pack, down or (`up`) release; plays whatever the pack setting.
    Mech {
        /// Key class.
        class: MechClass,
        /// Release instead of press.
        up: bool,
    },
    /// Clear-fall landing tick of the pack in force at the call (FR-SND-10).
    Land,
}

/// How loud and long the bell rings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BellStrength {
    /// Quiet, short.
    Soft,
    /// Default.
    #[default]
    Medium,
    /// Loud, long.
    Strong,
}

/// One set of interchangeable variants: a synthesised family or a recorded class direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Synthesised family.
    Synth(Family),
    /// Recorded mechanical set.
    Mech {
        /// Key class.
        class: MechClass,
        /// Up set instead of the down set.
        up: bool,
    },
    /// Landing tick of the mechanical pack: plays the alpha up samples (FR-SND-10) but keeps
    /// its own no-immediate-repeat state.
    MechLand,
}

impl Slot {
    /// Number of distinct slots (chooser state size).
    const COUNT: usize = Family::ALL.len() + MechClass::ALL.len() * 2 + 1;

    fn index(self) -> usize {
        match self {
            Slot::Synth(f) => Family::ALL.iter().position(|&x| x == f).unwrap_or(0),
            Slot::Mech { class, up } => Family::ALL.len() + class.index() * 2 + usize::from(up),
            Slot::MechLand => Self::COUNT - 1,
        }
    }

    /// Slot whose samples are played (`MechLand` shares the alpha up samples).
    fn storage(self) -> Slot {
        match self {
            Slot::MechLand => Slot::Mech {
                class: MechClass::Alpha,
                up: true,
            },
            other => other,
        }
    }
}

/// Slot played for a kind at a bell strength and pack (the pack matters for `Land` only).
#[must_use]
pub fn slot_for(kind: SoundKind, strength: BellStrength, pack: Pack) -> Slot {
    match kind {
        SoundKind::Key => Slot::Synth(Family::Key),
        SoundKind::Space => Slot::Synth(Family::Space),
        SoundKind::Return => Slot::Synth(Family::Return),
        SoundKind::Backspace => Slot::Synth(Family::Backspace),
        SoundKind::Bell => Slot::Synth(match strength {
            BellStrength::Soft => Family::BellSoft,
            BellStrength::Medium => Family::BellMedium,
            BellStrength::Strong => Family::BellStrong,
        }),
        SoundKind::Mech { class, up } => Slot::Mech { class, up },
        SoundKind::Land => match pack {
            Pack::Typewriter => Slot::Synth(Family::Land),
            Pack::Mechanical => Slot::MechLand,
        },
    }
}

macro_rules! wavs {
    ($stem:literal: $($n:literal)+) => {
        &[$(include_bytes!(concat!("../../../assets/sounds/", $stem, "_", $n, ".wav")) as &[u8]),+]
    };
}

/// Embedded files per family, in `Family::ALL` order.
static EMBEDDED: [&[&[u8]]; 8] = [
    wavs!("key": 0 1 2 3 4),
    wavs!("space": 0 1 2 3 4),
    wavs!("return": 0 1 2 3 4),
    wavs!("backspace": 0 1 2 3 4),
    wavs!("bell_soft": 0 1 2 3),
    wavs!("bell_medium": 0 1 2 3),
    wavs!("bell_strong": 0 1 2 3),
    wavs!("land": 0 1 2 3 4),
];

/// Embedded recorded files, `[class][down, up]`, in `MechClass::ALL` order (5 variants each).
static MECH_EMBEDDED: [[&[&[u8]]; 2]; 5] = [
    [
        wavs!("mech_alpha_down": 0 1 2 3 4),
        wavs!("mech_alpha_up": 0 1 2 3 4),
    ],
    [
        wavs!("mech_space_down": 0 1 2 3 4),
        wavs!("mech_space_up": 0 1 2 3 4),
    ],
    [
        wavs!("mech_enter_down": 0 1 2 3 4),
        wavs!("mech_enter_up": 0 1 2 3 4),
    ],
    [
        wavs!("mech_backspace_down": 0 1 2 3 4),
        wavs!("mech_backspace_up": 0 1 2 3 4),
    ],
    [
        wavs!("mech_modifier_down": 0 1 2 3 4),
        wavs!("mech_modifier_up": 0 1 2 3 4),
    ],
];

/// Decoded sounds, ready to play.
pub struct Bank {
    sounds: Vec<Vec<Arc<[f32]>>>,
    /// Recorded sets, `[class][down, up]`.
    mech: Vec<[Vec<Arc<[f32]>>; 2]>,
    /// Sample rate of every sound (all files share it).
    pub sample_rate: u32,
}

impl Bank {
    /// Decode the embedded WAV files. Files that fail to decode are skipped (they cannot
    /// happen in a build whose tests pass, but audio must never take the terminal down).
    #[must_use]
    pub fn load() -> Self {
        let mut sample_rate = crate::synth::SAMPLE_RATE;
        let mut decode_all = |files: &[&[u8]]| -> Vec<Arc<[f32]>> {
            files
                .iter()
                .filter_map(|bytes| wav::decode(bytes).ok())
                .map(|w| {
                    sample_rate = w.sample_rate;
                    Arc::from(w.to_f32())
                })
                .collect()
        };
        let sounds = EMBEDDED.iter().map(|files| decode_all(files)).collect();
        let mech = MECH_EMBEDDED
            .iter()
            .map(|dirs| [decode_all(dirs[0]), decode_all(dirs[1])])
            .collect();
        Bank {
            sounds,
            mech,
            sample_rate,
        }
    }

    fn set(&self, slot: Slot) -> &[Arc<[f32]>] {
        match slot.storage() {
            Slot::Synth(f) => self.sounds.get(slot_index(f)).map_or(&[], Vec::as_slice),
            Slot::Mech { class, up } => self
                .mech
                .get(class.index())
                .map_or(&[], |d| d[usize::from(up)].as_slice()),
            Slot::MechLand => &[],
        }
    }

    /// Number of variants available for a slot.
    #[must_use]
    pub fn variants(&self, slot: Slot) -> usize {
        self.set(slot).len()
    }

    /// Samples of one variant.
    #[must_use]
    pub fn samples(&self, slot: Slot, variant: usize) -> Option<&Arc<[f32]>> {
        self.set(slot).get(variant)
    }
}

fn slot_index(f: Family) -> usize {
    Family::ALL.iter().position(|&x| x == f).unwrap_or(0)
}

/// Pitch variation range: plus or minus 4 percent.
pub const PITCH_SPREAD: f32 = 0.04;
/// Gain variation range: plus or minus 2 dB.
pub const GAIN_SPREAD_DB: f32 = 2.0;

/// xorshift64* generator; small, fast, no dependencies.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// Generator with a seed (zero is remapped).
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Rng(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    /// Seeded from the clock, for runtime use.
    #[must_use]
    pub fn from_clock() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        let mut r = Rng::new(nanos ^ 0xA076_1D64_78BD_642F);
        for _ in 0..4 {
            r.next_u64();
        }
        r
    }

    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in 0.0..1.0.
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / 16_777_216.0
    }

    /// Uniform index below `n` (`n > 0`).
    pub fn below(&mut self, n: usize) -> usize {
        ((u128::from(self.next_u64() >> 11) * n as u128) >> 53) as usize
    }
}

/// One random playback decision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Variation {
    /// Variant index within the slot.
    pub index: usize,
    /// Pitch (read step) factor, within 1 plus or minus [`PITCH_SPREAD`].
    pub pitch: f32,
    /// Linear gain factor, within plus or minus [`GAIN_SPREAD_DB`] dB.
    pub gain: f32,
}

/// Chooses variants at random, never the same twice in a row per slot.
#[derive(Debug, Clone)]
pub struct Chooser {
    rng: Rng,
    last: [Option<usize>; Slot::COUNT],
}

impl Chooser {
    /// Chooser with an explicit generator.
    #[must_use]
    pub fn new(rng: Rng) -> Self {
        Chooser {
            rng,
            last: [None; Slot::COUNT],
        }
    }

    /// Pick among `count` variants of `slot`.
    pub fn pick(&mut self, slot: Slot, count: usize) -> Variation {
        let s = slot.index();
        let index = match (self.last[s], count) {
            (_, 0 | 1) => 0,
            (Some(prev), n) => {
                let i = self.rng.below(n - 1);
                if i >= prev { i + 1 } else { i }
            }
            (None, n) => self.rng.below(n),
        };
        self.last[s] = Some(index);
        let pitch = 1.0 + (self.rng.unit() * 2.0 - 1.0) * PITCH_SPREAD;
        let db = (self.rng.unit() * 2.0 - 1.0) * GAIN_SPREAD_DB;
        Variation {
            index,
            pitch,
            gain: 10f32.powf(db / 20.0),
        }
    }
}

/// Key-repeat limit: at most [`RateLimiter::PER_SECOND`] sounds in any one second.
#[derive(Debug, Default)]
pub struct RateLimiter {
    recent: VecDeque<Instant>,
}

impl RateLimiter {
    /// Sounds allowed per second.
    pub const PER_SECOND: usize = 12;

    /// Empty limiter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// True (and counted) when a sound requested at `now` may play.
    pub fn allow(&mut self, now: Instant) -> bool {
        while let Some(&front) = self.recent.front() {
            if now.saturating_duration_since(front) >= Duration::from_secs(1) {
                self.recent.pop_front();
            } else {
                break;
            }
        }
        if self.recent.len() < Self::PER_SECOND {
            self.recent.push_back(now);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_bank_matches_the_generator_layout() {
        let bank = Bank::load();
        for f in Family::ALL {
            let slot = Slot::Synth(f);
            assert_eq!(bank.variants(slot), f.variants(), "{f:?}");
            assert!(f.variants() >= 4);
            for v in 0..f.variants() {
                assert!(!bank.samples(slot, v).unwrap().is_empty());
            }
        }
        for class in MechClass::ALL {
            for up in [false, true] {
                let slot = Slot::Mech { class, up };
                let n = bank.variants(slot);
                // Classes without samples yet (M7 WP3a gap) have none at all.
                assert!(n == 0 || (3..=5).contains(&n), "{slot:?}");
            }
        }
        // The mechanical landing tick plays the alpha up set.
        let alpha_up = Slot::Mech {
            class: MechClass::Alpha,
            up: true,
        };
        assert_eq!(bank.variants(Slot::MechLand), bank.variants(alpha_up));
        assert_eq!(bank.sample_rate, crate::synth::SAMPLE_RATE);
    }

    #[test]
    fn no_immediate_repeat_over_10k_draws() {
        for count in [2, 4, 5] {
            let mut c = Chooser::new(Rng::new(7));
            let mut prev = None;
            let mut seen = vec![false; count];
            for _ in 0..10_000 {
                let v = c.pick(Slot::Synth(Family::Key), count);
                assert!(v.index < count);
                assert_ne!(Some(v.index), prev);
                seen[v.index] = true;
                prev = Some(v.index);
            }
            assert!(seen.iter().all(|&s| s), "every variant gets chosen");
        }
    }

    #[test]
    fn families_do_not_share_repeat_state() {
        let mut c = Chooser::new(Rng::new(1));
        let a = c.pick(Slot::Synth(Family::Key), 4).index;
        // A different family may legally start with the same index.
        let _ = c.pick(Slot::Synth(Family::Space), 4);
        let b = c.pick(Slot::Synth(Family::Key), 4).index;
        assert_ne!(a, b);
    }

    #[test]
    fn pitch_and_gain_stay_in_range() {
        let mut c = Chooser::new(Rng::new(99));
        let lo = 10f32.powf(-GAIN_SPREAD_DB / 20.0);
        let hi = 10f32.powf(GAIN_SPREAD_DB / 20.0);
        let (mut pmin, mut pmax, mut gmin, mut gmax) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for _ in 0..10_000 {
            let v = c.pick(Slot::Synth(Family::Space), 5);
            assert!((1.0 - PITCH_SPREAD..=1.0 + PITCH_SPREAD).contains(&v.pitch));
            assert!((lo..=hi).contains(&v.gain));
            pmin = pmin.min(v.pitch);
            pmax = pmax.max(v.pitch);
            gmin = gmin.min(v.gain);
            gmax = gmax.max(v.gain);
        }
        // The whole range is actually used, not just a corner of it.
        assert!(pmin < 0.965 && pmax > 1.035);
        assert!(gmin < lo * 1.05 && gmax > hi / 1.05);
    }

    #[test]
    fn limiter_allows_12_per_second() {
        let mut l = RateLimiter::new();
        let t0 = Instant::now();
        // 50 requests spread over 0.5 s: only the first 12 pass.
        let passed = (0..50)
            .filter(|i| l.allow(t0 + Duration::from_millis(i * 10)))
            .count();
        assert_eq!(passed, 12);
        // Once the window has moved on, sounds are allowed again.
        assert!(l.allow(t0 + Duration::from_millis(1001)));
        // Steady 10 per second always passes.
        let mut l = RateLimiter::new();
        assert!((0..100).all(|i| l.allow(t0 + Duration::from_millis(i * 100))));
        // Any one-second window holds at most 12 accepted sounds.
        let mut l = RateLimiter::new();
        let times: Vec<_> = (0..400)
            .map(|i| t0 + Duration::from_millis(i * 7))
            .filter(|&t| l.allow(t))
            .collect();
        for w in times.windows(13) {
            assert!(w[12] - w[0] >= Duration::from_secs(1));
        }
    }

    #[test]
    fn slot_mapping_follows_strength_and_pack() {
        let soft = |k| slot_for(k, BellStrength::Soft, Pack::Typewriter);
        assert_eq!(soft(SoundKind::Bell), Slot::Synth(Family::BellSoft));
        assert_eq!(
            slot_for(SoundKind::Bell, BellStrength::Strong, Pack::Mechanical),
            Slot::Synth(Family::BellStrong)
        );
        assert_eq!(
            slot_for(SoundKind::Return, BellStrength::Strong, Pack::Mechanical),
            Slot::Synth(Family::Return)
        );
        let land = |p| slot_for(SoundKind::Land, BellStrength::Medium, p);
        assert_eq!(land(Pack::Typewriter), Slot::Synth(Family::Land));
        assert_eq!(land(Pack::Mechanical), Slot::MechLand);
        let mech = SoundKind::Mech {
            class: MechClass::Enter,
            up: true,
        };
        assert_eq!(
            slot_for(mech, BellStrength::Soft, Pack::Typewriter),
            Slot::Mech {
                class: MechClass::Enter,
                up: true
            }
        );
    }

    #[test]
    fn slot_indices_are_unique_and_in_range() {
        let mut seen = [false; Slot::COUNT];
        let mut all: Vec<Slot> = Family::ALL.iter().map(|&f| Slot::Synth(f)).collect();
        for class in MechClass::ALL {
            all.push(Slot::Mech { class, up: false });
            all.push(Slot::Mech { class, up: true });
        }
        all.push(Slot::MechLand);
        for s in all {
            assert!(!seen[s.index()], "{s:?}");
            seen[s.index()] = true;
        }
        assert!(seen.iter().all(|&x| x));
    }
}
