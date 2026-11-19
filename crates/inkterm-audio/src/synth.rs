//! Deterministic generators for the sound bank (SPEC 4.10, FR-SND-4).
//!
//! Every sound is built from damped sine "rings", filtered noise bursts and a fixed-seed
//! noise source, so the same code always yields the same samples. `gen-sounds` writes the
//! results to `assets/sounds/`; `gen-sounds --check` proves the committed files still match.
//! Nothing here is derived from a recording or from third-party material.

use std::f32::consts::TAU;

/// Output sample rate of every generated sound.
pub const SAMPLE_RATE: u32 = 48_000;
/// Variants per typing action (key, space, return, backspace).
pub const TYPING_VARIANTS: usize = 5;
/// Variants per bell strength.
pub const BELL_VARIANTS: usize = 4;
/// Variants of the clear-fall landing tick (FR-FX-6, FR-SND-10).
pub const LAND_VARIANTS: usize = 5;

/// One generated sound family. Each family has several variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// Typewriter key strike.
    Key,
    /// Space bar thunk.
    Space,
    /// Carriage return: lever, slide and end stop.
    Return,
    /// Backspace tick.
    Backspace,
    /// Soft bell.
    BellSoft,
    /// Medium bell.
    BellMedium,
    /// Strong bell.
    BellStrong,
    /// Soft paper tick of a falling glyph landing (typewriter pack, FR-FX-6).
    Land,
}

impl Family {
    /// Every family, in file-listing order.
    pub const ALL: [Family; 8] = [
        Family::Key,
        Family::Space,
        Family::Return,
        Family::Backspace,
        Family::BellSoft,
        Family::BellMedium,
        Family::BellStrong,
        Family::Land,
    ];

    /// File-name stem of the family (`key`, `bell_soft`, ...).
    #[must_use]
    pub fn stem(self) -> &'static str {
        match self {
            Family::Key => "key",
            Family::Space => "space",
            Family::Return => "return",
            Family::Backspace => "backspace",
            Family::BellSoft => "bell_soft",
            Family::BellMedium => "bell_medium",
            Family::BellStrong => "bell_strong",
            Family::Land => "land",
        }
    }

    /// Number of variants.
    #[must_use]
    pub fn variants(self) -> usize {
        match self {
            Family::BellSoft | Family::BellMedium | Family::BellStrong => BELL_VARIANTS,
            Family::Land => LAND_VARIANTS,
            _ => TYPING_VARIANTS,
        }
    }

    /// File name of one variant, for example `key_3.wav`.
    #[must_use]
    pub fn file_name(self, variant: usize) -> String {
        format!("{}_{variant}.wav", self.stem())
    }

    fn id(self) -> u64 {
        Family::ALL.iter().position(|&f| f == self).unwrap_or(0) as u64
    }
}

/// xorshift64* noise source, seeded per sound.
struct Noise(u64);

impl Noise {
    fn new(seed: u64) -> Self {
        // splitmix64 step so that nearby seeds give unrelated streams; never zero.
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        Noise((z ^ (z >> 31)) | 1)
    }

    /// Uniform in -1.0..1.0.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40; // 24 bits
        v as f32 / 8_388_608.0 - 1.0
    }
}

/// Which part of the noise spectrum a burst keeps.
#[derive(Clone, Copy)]
enum Tone {
    /// White noise minus its one-pole low-pass: bright clicks.
    Bright,
    /// One-pole low-pass of the noise with the given coefficient: dull thumps.
    Dull(f32),
}

/// Sample buffer that sounds are added into.
struct Track {
    data: Vec<f32>,
    rng: Noise,
}

impl Track {
    fn new(seconds: f32, seed: u64) -> Self {
        let len = (seconds * SAMPLE_RATE as f32) as usize;
        Track {
            data: vec![0.0; len],
            rng: Noise::new(seed),
        }
    }

    fn index(at: f32) -> usize {
        (at * SAMPLE_RATE as f32) as usize
    }

    /// Damped sine starting at `at` seconds.
    fn ring(&mut self, at: f32, freq: f32, tau: f32, amp: f32) {
        let start = Self::index(at);
        let n = ((tau * 8.0) * SAMPLE_RATE as f32) as usize;
        let w = TAU * freq / SAMPLE_RATE as f32;
        let decay = (-1.0 / (tau * SAMPLE_RATE as f32)).exp();
        let mut env = amp;
        for i in 0..n {
            let Some(slot) = self.data.get_mut(start + i) else {
                break;
            };
            *slot += env * (w * i as f32).sin();
            env *= decay;
        }
    }

    /// Exponentially decaying filtered-noise burst starting at `at` seconds.
    fn burst(&mut self, at: f32, tau: f32, amp: f32, tone: Tone) {
        let start = Self::index(at);
        let n = ((tau * 8.0) * SAMPLE_RATE as f32) as usize;
        let decay = (-1.0 / (tau * SAMPLE_RATE as f32)).exp();
        let mut env = amp;
        let mut lp = 0.0f32;
        for i in 0..n {
            let Some(slot) = self.data.get_mut(start + i) else {
                break;
            };
            let x = self.rng.next();
            let y = match tone {
                Tone::Bright => {
                    lp += 0.12 * (x - lp);
                    x - lp
                }
                Tone::Dull(a) => {
                    lp += a * (x - lp);
                    lp
                }
            };
            *slot += env * y;
            env *= decay;
        }
    }

    /// Scale so the peak equals `target`, then fade in and out to avoid clicks.
    fn finish(mut self, target: f32, fade_out: f32) -> Vec<i16> {
        let peak = self.data.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let scale = if peak > 0.0 { target / peak } else { 0.0 };
        let len = self.data.len();
        let fade_in = 24.min(len);
        let fade_out = ((fade_out * SAMPLE_RATE as f32) as usize).clamp(1, len);
        for (i, s) in self.data.iter_mut().enumerate() {
            let mut g = scale;
            if i < fade_in {
                g *= i as f32 / fade_in as f32;
            }
            let from_end = len - 1 - i;
            if from_end < fade_out {
                let x = from_end as f32 / fade_out as f32; // 0..1 towards the end
                g *= (x * std::f32::consts::FRAC_PI_2).sin();
            }
            *s *= g;
        }
        self.data
            .iter()
            .map(|&s| (s * 32767.0).round().clamp(-32768.0, 32767.0) as i16)
            .collect()
    }
}

/// Per-variant spread of pitches, small and fixed so variants stay related.
const SPREAD: [f32; TYPING_VARIANTS] = [0.0, 0.05, -0.04, 0.08, -0.07];

fn key(v: usize) -> Vec<i16> {
    let sp = SPREAD[v];
    let mut t = Track::new(0.075, 0x4B00 + v as u64);
    t.burst(0.0, 0.0012, 0.9, Tone::Bright);
    t.ring(0.0, 2300.0 * (1.0 + sp), 0.005, 0.5);
    t.ring(0.0, 950.0 * (1.0 + sp * 0.7), 0.010, 0.45);
    t.ring(0.0, 380.0, 0.014, 0.35);
    // The type bar rebounds from the platen a moment later.
    let d = 0.016 + 0.002 * v as f32;
    t.burst(d, 0.0008, 0.35, Tone::Bright);
    t.ring(d, 3100.0 * (1.0 + sp), 0.003, 0.2);
    t.finish(0.6, 0.012)
}

fn space(v: usize) -> Vec<i16> {
    let sp = SPREAD[v];
    let mut t = Track::new(0.17, 0x5300 + v as u64);
    t.burst(0.0, 0.006, 0.7, Tone::Dull(0.15));
    t.ring(0.0, 150.0 * (1.0 + sp), 0.030, 0.8);
    t.ring(0.0, 95.0 * (1.0 + sp), 0.045, 0.6);
    t.ring(0.0, 420.0 * (1.0 + sp), 0.015, 0.4);
    t.burst(0.045, 0.003, 0.3, Tone::Bright);
    t.ring(0.045, 1100.0 * (1.0 + sp), 0.010, 0.2);
    t.finish(0.7, 0.03)
}

fn carriage_return(v: usize) -> Vec<i16> {
    let sp = SPREAD[v];
    let mut t = Track::new(0.52, 0x5200 + v as u64);
    // Lever thunk.
    t.burst(0.0, 0.010, 0.6, Tone::Dull(0.12));
    t.ring(0.0, 120.0 * (1.0 + sp), 0.040, 0.7);
    // Carriage slide: a low rumble plus ratchet ticks.
    let mut at = 0.035f32;
    let interval = 0.0145 + 0.0007 * v as f32;
    while at < 0.30 {
        t.burst(at, 0.0006, 0.30, Tone::Bright);
        t.ring(at, 1800.0 * (1.0 + sp), 0.002, 0.14);
        at += interval;
    }
    t.burst(0.03, 0.09, 0.10, Tone::Dull(0.05));
    // End stop.
    let stop = 0.31 + 0.005 * v as f32;
    t.burst(stop, 0.012, 0.9, Tone::Dull(0.2));
    t.ring(stop, 210.0 * (1.0 + sp), 0.050, 0.8);
    t.ring(stop, 880.0 * (1.0 + sp), 0.020, 0.4);
    t.ring(stop, 2400.0 * (1.0 + sp), 0.006, 0.25);
    t.finish(0.75, 0.08)
}

fn backspace(v: usize) -> Vec<i16> {
    let sp = SPREAD[v];
    let mut t = Track::new(0.09, 0x4200 + v as u64);
    t.burst(0.0, 0.0010, 0.6, Tone::Bright);
    t.ring(0.0, 1350.0 * (1.0 + sp), 0.004, 0.45);
    t.ring(0.0, 520.0 * (1.0 + sp), 0.008, 0.4);
    t.burst(0.028, 0.0007, 0.25, Tone::Bright);
    t.ring(0.028, 1700.0 * (1.0 + sp), 0.003, 0.2);
    t.finish(0.45, 0.015)
}

/// Soft, short paper tick: a faint dull thump, a quiet high ring and a rebound, much gentler
/// than a key strike (the level is scaled down again when it plays).
fn land(v: usize) -> Vec<i16> {
    let sp = SPREAD[v];
    let mut t = Track::new(0.04, 0x4C41 + v as u64);
    t.burst(0.0, 0.0007, 0.5, Tone::Dull(0.35));
    t.ring(0.0, 1500.0 * (1.0 + sp), 0.0030, 0.35);
    t.ring(0.0, 620.0 * (1.0 + sp * 0.7), 0.0050, 0.30);
    let d = 0.009 + 0.0015 * v as f32;
    t.burst(d, 0.0005, 0.18, Tone::Dull(0.3));
    t.ring(d, 2200.0 * (1.0 + sp), 0.0020, 0.10);
    t.finish(0.5, 0.010)
}

/// Inharmonic partials of a small struck bell: (ratio, amplitude, decay seconds).
const BELL_PARTIALS: [(f32, f32, f32); 5] = [
    (1.0, 1.0, 0.30),
    (2.32, 0.55, 0.18),
    (3.87, 0.30, 0.11),
    (5.66, 0.15, 0.07),
    (8.10, 0.08, 0.04),
];

fn bell(family: Family, v: usize) -> Vec<i16> {
    // (base frequency, peak level, decay scale, seconds, strike noise level)
    let (f0, level, scale, secs, strike) = match family {
        Family::BellSoft => (2093.0, 0.35, 0.6, 0.7, 0.0),
        Family::BellMedium => (2093.0, 0.55, 1.0, 0.9, 0.1),
        _ => (1865.0, 0.80, 1.4, 1.1, 0.4),
    };
    let det = [0.0, 0.012, -0.010, 0.020][v];
    let mut t = Track::new(secs, 0x4C00 + family.id() * 16 + v as u64);
    for (ratio, amp, tau) in BELL_PARTIALS {
        let f = f0 * (1.0 + det) * ratio;
        t.ring(0.0, f, tau * scale, amp);
        // A slightly detuned twin makes the tail beat like a real cast bell.
        t.ring(0.0, f * 1.004, tau * scale, amp * 0.5);
    }
    if strike > 0.0 {
        t.burst(0.0, 0.002, strike, Tone::Bright);
    }
    t.finish(level, secs * 0.12)
}

/// Render one variant of a family as 48 kHz mono 16-bit samples.
///
/// # Panics
/// Panics if `variant >= family.variants()`.
#[must_use]
pub fn render(family: Family, variant: usize) -> Vec<i16> {
    assert!(variant < family.variants(), "variant out of range");
    match family {
        Family::Key => key(variant),
        Family::Space => space(variant),
        Family::Return => carriage_return(variant),
        Family::Backspace => backspace(variant),
        Family::BellSoft | Family::BellMedium | Family::BellStrong => bell(family, variant),
        Family::Land => land(variant),
    }
}

/// Every `(file name, WAV bytes)` pair of the bank, in a stable order.
#[must_use]
pub fn all_files() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for family in Family::ALL {
        for v in 0..family.variants() {
            out.push((
                family.file_name(v),
                crate::wav::encode(SAMPLE_RATE, &render(family, v)),
            ));
        }
    }
    out
}

/// True when two WAV files are the same up to 1 LSB per sample (float libm differences across
/// CPU architectures); header fields and length must match exactly.
#[must_use]
pub fn same_audio(a: &[u8], b: &[u8]) -> bool {
    match (crate::wav::decode(a), crate::wav::decode(b)) {
        (Ok(x), Ok(y)) => {
            x.sample_rate == y.sample_rate
                && x.samples.len() == y.samples.len()
                && x.samples
                    .iter()
                    .zip(&y.samples)
                    .all(|(p, q)| p.abs_diff(*q) <= 1)
        }
        _ => false,
    }
}

/// Names of generated files in `dir` that are missing or differ from the generator output
/// (by more than 1 LSB per sample, see [`same_audio`]).
#[must_use]
pub fn mismatches(dir: &std::path::Path) -> Vec<String> {
    all_files()
        .into_iter()
        .filter(|(name, bytes)| {
            std::fs::read(dir.join(name)).map_or(true, |disk| !same_audio(&disk, bytes))
        })
        .map(|(name, _)| name)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generator_is_deterministic() {
        for f in Family::ALL {
            assert_eq!(render(f, 1), render(f, 1), "{f:?}");
        }
    }

    #[test]
    fn variants_differ_and_are_audible_but_not_clipped() {
        for f in Family::ALL {
            let all: Vec<_> = (0..f.variants()).map(|v| render(f, v)).collect();
            for (i, a) in all.iter().enumerate() {
                let peak = a.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                assert!(peak > 3000 && peak < 32767, "{f:?} #{i} peak {peak}");
                assert_eq!(a[0], 0, "{f:?} starts at zero");
                assert_eq!(*a.last().unwrap(), 0, "{f:?} ends at zero");
                for b in &all[i + 1..] {
                    assert_ne!(a, b, "{f:?} variants must differ");
                }
            }
        }
    }

    #[test]
    fn durations_are_sane() {
        let secs = |f, v| render(f, v).len() as f32 / SAMPLE_RATE as f32;
        assert!(secs(Family::Key, 0) < 0.1);
        assert!(secs(Family::Land, 0) < 0.05, "a tick, not a thump");
        assert!(secs(Family::Return, 0) > 0.4);
        assert!(secs(Family::BellSoft, 0) < secs(Family::BellStrong, 0));
    }

    #[test]
    fn same_audio_tolerates_one_lsb_only() {
        let a = crate::wav::encode(SAMPLE_RATE, &[0, 100, -100]);
        assert!(same_audio(
            &a,
            &crate::wav::encode(SAMPLE_RATE, &[1, 99, -100])
        ));
        assert!(!same_audio(
            &a,
            &crate::wav::encode(SAMPLE_RATE, &[0, 102, -100])
        ));
        assert!(!same_audio(&a, &crate::wav::encode(SAMPLE_RATE, &[0, 100])));
        assert!(!same_audio(
            &a,
            &crate::wav::encode(44_100, &[0, 100, -100])
        ));
    }

    #[test]
    fn committed_files_match_the_generator() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sounds");
        assert_eq!(mismatches(&dir), Vec::<String>::new(), "run gen-sounds");
    }
}
