//! Embedded sound bank, random variant choice, pitch/gain variation and key-repeat limit
//! (SPEC FR-SND-2).

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::synth::Family;
use crate::wav;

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

/// Sound family played for a kind at a bell strength.
#[must_use]
pub fn family(kind: SoundKind, strength: BellStrength) -> Family {
    match kind {
        SoundKind::Key => Family::Key,
        SoundKind::Space => Family::Space,
        SoundKind::Return => Family::Return,
        SoundKind::Backspace => Family::Backspace,
        SoundKind::Bell => match strength {
            BellStrength::Soft => Family::BellSoft,
            BellStrength::Medium => Family::BellMedium,
            BellStrength::Strong => Family::BellStrong,
        },
    }
}

macro_rules! wavs {
    ($stem:literal: $($n:literal)+) => {
        &[$(include_bytes!(concat!("../../../assets/sounds/", $stem, "_", $n, ".wav")) as &[u8]),+]
    };
}

/// Embedded files per family, in `Family::ALL` order.
static EMBEDDED: [&[&[u8]]; 7] = [
    wavs!("key": 0 1 2 3 4),
    wavs!("space": 0 1 2 3 4),
    wavs!("return": 0 1 2 3 4),
    wavs!("backspace": 0 1 2 3 4),
    wavs!("bell_soft": 0 1 2 3),
    wavs!("bell_medium": 0 1 2 3),
    wavs!("bell_strong": 0 1 2 3),
];

fn slot(family: Family) -> usize {
    Family::ALL.iter().position(|&f| f == family).unwrap_or(0)
}

/// Decoded sounds, ready to play.
pub struct Bank {
    sounds: Vec<Vec<Arc<[f32]>>>,
    /// Sample rate of every sound (all files share it).
    pub sample_rate: u32,
}

impl Bank {
    /// Decode the embedded WAV files. Files that fail to decode are skipped (they cannot
    /// happen in a build whose tests pass, but audio must never take the terminal down).
    #[must_use]
    pub fn load() -> Self {
        let mut sample_rate = crate::synth::SAMPLE_RATE;
        let sounds = EMBEDDED
            .iter()
            .map(|files| {
                files
                    .iter()
                    .filter_map(|bytes| wav::decode(bytes).ok())
                    .map(|w| {
                        sample_rate = w.sample_rate;
                        Arc::from(w.to_f32())
                    })
                    .collect()
            })
            .collect();
        Bank {
            sounds,
            sample_rate,
        }
    }

    /// Number of variants available for a family.
    #[must_use]
    pub fn variants(&self, family: Family) -> usize {
        self.sounds[slot(family)].len()
    }

    /// Samples of one variant.
    #[must_use]
    pub fn samples(&self, family: Family, variant: usize) -> Option<&Arc<[f32]>> {
        self.sounds[slot(family)].get(variant)
    }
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
    /// Variant index within the family.
    pub index: usize,
    /// Pitch (read step) factor, within 1 plus or minus [`PITCH_SPREAD`].
    pub pitch: f32,
    /// Linear gain factor, within plus or minus [`GAIN_SPREAD_DB`] dB.
    pub gain: f32,
}

/// Chooses variants at random, never the same twice in a row per family.
#[derive(Debug, Clone)]
pub struct Chooser {
    rng: Rng,
    last: [Option<usize>; 7],
}

impl Chooser {
    /// Chooser with an explicit generator.
    #[must_use]
    pub fn new(rng: Rng) -> Self {
        Chooser {
            rng,
            last: [None; 7],
        }
    }

    /// Pick among `count` variants of `family`.
    pub fn pick(&mut self, family: Family, count: usize) -> Variation {
        let s = slot(family);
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
            assert_eq!(bank.variants(f), f.variants(), "{f:?}");
            assert!(f.variants() >= 4);
            for v in 0..f.variants() {
                assert!(!bank.samples(f, v).unwrap().is_empty());
            }
        }
        assert_eq!(bank.sample_rate, crate::synth::SAMPLE_RATE);
    }

    #[test]
    fn no_immediate_repeat_over_10k_draws() {
        for count in [2, 4, 5] {
            let mut c = Chooser::new(Rng::new(7));
            let mut prev = None;
            let mut seen = vec![false; count];
            for _ in 0..10_000 {
                let v = c.pick(Family::Key, count);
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
        let a = c.pick(Family::Key, 4).index;
        // A different family may legally start with the same index.
        let _ = c.pick(Family::Space, 4);
        let b = c.pick(Family::Key, 4).index;
        assert_ne!(a, b);
    }

    #[test]
    fn pitch_and_gain_stay_in_range() {
        let mut c = Chooser::new(Rng::new(99));
        let lo = 10f32.powf(-GAIN_SPREAD_DB / 20.0);
        let hi = 10f32.powf(GAIN_SPREAD_DB / 20.0);
        let (mut pmin, mut pmax, mut gmin, mut gmax) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for _ in 0..10_000 {
            let v = c.pick(Family::Space, 5);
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
    fn family_mapping_follows_strength() {
        assert_eq!(
            family(SoundKind::Bell, BellStrength::Soft),
            Family::BellSoft
        );
        assert_eq!(
            family(SoundKind::Bell, BellStrength::Strong),
            Family::BellStrong
        );
        assert_eq!(
            family(SoundKind::Return, BellStrength::Strong),
            Family::Return
        );
    }
}
