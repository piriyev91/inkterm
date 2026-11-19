//! Offline DSP for `trim-sounds` (D176): a windowed-sinc resampler for pitch and a downward
//! expander that keeps the room noise between strokes inaudible. Pure functions on `f32`
//! samples; nothing here runs in the audio engine.

use std::f64::consts::PI;

use crate::trim::RATE;

/// Expander ratio 1:4 - every dB the envelope sits under the threshold costs 3 more dB.
pub const EXPANDER_EXTRA_DB_PER_DB: f32 = 3.0;
/// Expander attack time constant, in milliseconds.
pub const ATTACK_MS: f32 = 1.0;
/// Expander release time constant, in milliseconds.
pub const RELEASE_MS: f32 = 15.0;
/// The expander sees the signal this many samples early (1 ms), so the attack opens the gate
/// before a transient arrives instead of eating its first millisecond.
pub const LOOKAHEAD: usize = 48;
/// Deepest attenuation the expander applies, in dB.
const MAX_REDUCTION_DB: f32 = 80.0;
/// Zero crossings on each side of the resampler's sinc kernel.
const SINC_LOBES: f64 = 12.0;

/// Noise floor of a recording: the median 1 ms peak, in dBFS (about -35 for S1).
#[must_use]
pub fn noise_floor_db(x: &[i16]) -> f32 {
    let mut peaks: Vec<f32> = x
        .chunks(48)
        .map(|c| c.iter().map(|&s| f32::from(s).abs()).fold(0.0, f32::max) / 32768.0)
        .collect();
    if peaks.is_empty() {
        return -90.0;
    }
    peaks.sort_by(f32::total_cmp);
    (20.0 * peaks[peaks.len() / 2].max(1e-5).log10()).max(-90.0)
}

/// Downward expander with a peak envelope follower: below `threshold_db` the signal is
/// attenuated by 3 dB per dB under the threshold (ratio 1:4); above it, untouched.
#[must_use]
pub fn expand(x: &[f32], threshold_db: f32) -> Vec<f32> {
    let coef = |ms: f32| (-1.0 / (ms * 0.001 * RATE as f32)).exp();
    let (att, rel) = (coef(ATTACK_MS), coef(RELEASE_MS));
    let mut env = 0.0f32;
    let envs: Vec<f32> = x
        .iter()
        .map(|s| {
            let a = s.abs();
            let c = if a > env { att } else { rel };
            env = a + (env - a) * c;
            env
        })
        .collect();
    x.iter()
        .enumerate()
        .map(|(i, &s)| {
            let e = envs[(i + LOOKAHEAD).min(envs.len().saturating_sub(1))];
            let e_db = 20.0 * e.max(1e-9).log10();
            let reduction =
                ((threshold_db - e_db) * EXPANDER_EXTRA_DB_PER_DB).clamp(0.0, MAX_REDUCTION_DB);
            s * 10f32.powf(-reduction / 20.0)
        })
        .collect()
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// Resample by `pitch`: the result plays `pitch` times as fast read, so pitch 0.84 is lower
/// and 1/0.84 times longer. Windowed sinc (Blackman, 12 lobes), band-limited when pitch > 1.
#[must_use]
pub fn resample(x: &[f32], pitch: f32) -> Vec<f32> {
    if x.is_empty()
        || !pitch.is_finite()
        || !(0.5..=2.0).contains(&pitch)
        || (pitch - 1.0).abs() < 1e-6
    {
        return x.to_vec();
    }
    let pitch = f64::from(pitch);
    let cutoff = (1.0 / pitch).min(1.0);
    let half = SINC_LOBES / cutoff;
    let out_len = ((x.len() - 1) as f64 / pitch).floor() as usize + 1;
    (0..out_len)
        .map(|j| {
            let pos = j as f64 * pitch;
            let lo = (pos - half).ceil().max(0.0) as usize;
            let hi = ((pos + half).floor() as usize).min(x.len() - 1);
            let mut acc = 0.0f64;
            for (i, &s) in x.iter().enumerate().take(hi + 1).skip(lo) {
                let d = pos - i as f64;
                let w = 0.42 + 0.5 * (PI * d / half).cos() + 0.08 * (2.0 * PI * d / half).cos();
                acc += f64::from(s) * cutoff * sinc(cutoff * d) * w;
            }
            acc as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_changes_pitch_and_length() {
        let hz = 1000.0f32;
        let tone: Vec<f32> = (0..4800)
            .map(|i| (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin())
            .collect();
        let slow = resample(&tone, 0.5);
        assert!((slow.len() as f32 / tone.len() as f32 - 2.0).abs() < 0.01);
        // 1000 Hz at pitch 0.5 is 500 Hz: about 10 positive-going crossings in 20 ms.
        let crossings = |v: &[f32]| v.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        let (a, b) = (crossings(&tone), crossings(&slow));
        assert!(
            a.abs_diff(b) <= 1,
            "{a} vs {b}: same cycles, twice the time"
        );
        // Mid-signal amplitude is preserved.
        let peak = slow[1000..3000].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((peak - 1.0).abs() < 0.05, "{peak}");
        assert_eq!(resample(&tone, 1.0), tone);
        assert!(resample(&[], 0.8).is_empty());
        for bad in [0.0, -1.0, 0.1, 9.0, f32::NAN, f32::INFINITY] {
            assert_eq!(resample(&tone, bad), tone, "pitch {bad} is ignored");
        }
    }

    #[test]
    fn expander_mutes_noise_and_keeps_loud_strokes() {
        // Noise at -40 dB, a loud burst in the middle, threshold -25 dB.
        let mut x: Vec<f32> = (0..24_000)
            .map(|i| if i % 2 == 0 { 0.01 } else { -0.01 })
            .collect();
        for (i, s) in x.iter_mut().enumerate().skip(12_000).take(480) {
            *s = if i % 2 == 0 { 0.5 } else { -0.5 };
        }
        let y = expand(&x, -25.0);
        let noise_peak = y[2000..8000].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(noise_peak < 0.001, "noise only 15 dB under: {noise_peak}");
        let burst_peak = y[12_000..12_480].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(
            burst_peak > 0.45,
            "lookahead keeps the transient: {burst_peak}"
        );
    }

    #[test]
    fn floor_is_the_median_block_peak() {
        let x: Vec<i16> = (0..48_000)
            .map(|i| if i % 2 == 0 { 328 } else { -328 })
            .collect();
        assert!((noise_floor_db(&x) - -40.0).abs() < 0.2);
    }
}
