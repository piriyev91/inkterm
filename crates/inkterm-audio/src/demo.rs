//! Offline listening demo (`trim-sounds --demo`): types a sentence and a set of class strokes
//! through the real bank, chooser and voice mixer, with the engine's gain rules, and renders
//! the result to samples. No device and no threads, so nothing plays through the speakers.

use crate::UP_GAIN;
use crate::bank::{Bank, BellStrength, Chooser, MechClass, Pack, Rng, SoundKind, slot_for};
use crate::mixer::{Voice, VoiceClass, VoiceMixer};
use crate::trim::RATE;
use crate::wav;

/// The demo sentence.
pub const SENTENCE: &str = "The quick brown fox jumps over the lazy dog.";
/// Mean time between strokes of the sentence: about 8 strokes per second.
const STROKE_MS: f32 = 125.0;
/// Peak limit of every demo file, in dBFS.
const LIMIT_DB: f32 = -1.0;

/// A stroke at a sample position.
type Event = (usize, SoundKind);

fn at(ms: f32) -> usize {
    (ms.max(0.0) * RATE as f32 / 1000.0) as usize
}

fn mech(class: MechClass, up: bool) -> SoundKind {
    SoundKind::Mech { class, up }
}

/// "The quick brown fox..." typed at about 8 strokes per second with +-25% timing jitter, ups
/// 60-90 ms after their downs, Shift held around the capital T, Return at the end. The
/// typewriter pack has no ups and no modifier sounds.
#[must_use]
pub fn sentence(pack: Pack, rng: &mut Rng) -> Vec<Event> {
    let mut ev = Vec::new();
    let mut t = 400.0f32;
    let stroke = |ev: &mut Vec<Event>, t: f32, class: MechClass, key: SoundKind, rng: &mut Rng| {
        let up = 60.0 + 30.0 * rng.unit();
        match pack {
            Pack::Mechanical => {
                ev.push((at(t), mech(class, false)));
                ev.push((at(t + up), mech(class, true)));
            }
            Pack::Typewriter => ev.push((at(t), key)),
        }
        up
    };
    for c in SENTENCE.chars() {
        let (class, key) = if c == ' ' {
            (MechClass::Space, SoundKind::Space)
        } else {
            (MechClass::Alpha, SoundKind::Key)
        };
        if c.is_uppercase() {
            // Shift goes down ahead of the letter and up shortly after it.
            if pack == Pack::Mechanical {
                ev.push((at(t - 90.0), mech(MechClass::Modifier, false)));
                ev.push((at(t + 140.0), mech(MechClass::Modifier, true)));
            }
        }
        stroke(&mut ev, t, class, key, rng);
        t += STROKE_MS * (1.0 + (rng.unit() * 2.0 - 1.0) * 0.25);
    }
    stroke(&mut ev, t, MechClass::Enter, SoundKind::Return, rng);
    ev
}

/// 3 spaces, 2 enters, 3 backspaces and 2 shifts, about 400 ms apart, each up 75 ms later.
#[must_use]
pub fn classes() -> Vec<Event> {
    let order = [
        MechClass::Space,
        MechClass::Space,
        MechClass::Space,
        MechClass::Enter,
        MechClass::Enter,
        MechClass::Backspace,
        MechClass::Backspace,
        MechClass::Backspace,
        MechClass::Modifier,
        MechClass::Modifier,
    ];
    let mut ev = Vec::new();
    for (i, class) in order.into_iter().enumerate() {
        let t = 400.0 + 400.0 * i as f32;
        ev.push((at(t), mech(class, false)));
        ev.push((at(t + 75.0), mech(class, true)));
    }
    ev
}

/// Render events at `volume` through the bank, chooser and mixer, the way the worker does:
/// ups at [`UP_GAIN`], the chooser's pitch and gain jitter, voice stealing in the mixer.
#[must_use]
pub fn render(events: &[Event], pack: Pack, volume: f32, seed: u64) -> Vec<f32> {
    let bank = Bank::load();
    let mut chooser = Chooser::new(Rng::new(seed));
    let mut mixer = VoiceMixer::new();
    let mut events = events.to_vec();
    events.sort_by_key(|e| e.0);
    let mut out: Vec<f32> = Vec::new();
    let advance = |mixer: &mut VoiceMixer, out: &mut Vec<f32>, to: usize| {
        while out.len() < to {
            let n = (to - out.len()).min(256);
            let mut buf = vec![0.0f32; n];
            mixer.render(&mut buf);
            out.extend_from_slice(&buf);
        }
    };
    for (pos, kind) in events {
        advance(&mut mixer, &mut out, pos);
        let slot = slot_for(kind, BellStrength::Medium, pack);
        let pick = chooser.pick(slot, bank.variants(slot));
        let Some(samples) = bank.samples(slot, pick.index).cloned() else {
            continue;
        };
        let up = matches!(kind, SoundKind::Mech { up: true, .. });
        mixer.start(Voice {
            samples,
            step: pick.pitch,
            gain: volume * pick.gain * if up { UP_GAIN } else { 1.0 },
            enqueued: None,
            class: if up { VoiceClass::Up } else { VoiceClass::Down },
        });
    }
    let end = out.len() + at(900.0);
    advance(&mut mixer, &mut out, end);
    out
}

/// Scale down (never up) so the peak is at most -1 dBFS; returns the peak in dBFS afterwards.
pub fn limit(samples: &mut [f32]) -> f32 {
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let ceiling = 10f32.powf(LIMIT_DB / 20.0);
    if peak > ceiling {
        for s in samples.iter_mut() {
            *s *= ceiling / peak;
        }
    }
    20.0 * samples
        .iter()
        .fold(0.0f32, |m, s| m.max(s.abs()))
        .max(1e-9)
        .log10()
}

/// One written demo file.
#[derive(Debug, Clone, PartialEq)]
pub struct DemoFile {
    /// File name.
    pub name: &'static str,
    /// Peak in dBFS.
    pub peak_db: f32,
    /// Length in seconds.
    pub seconds: f32,
    /// WAV bytes.
    pub bytes: Vec<u8>,
}

fn pcm(samples: &[f32]) -> Vec<u8> {
    let v: Vec<i16> = samples
        .iter()
        .map(|&s| (s * 32767.0).round().clamp(-32768.0, 32767.0) as i16)
        .collect();
    wav::encode(RATE, &v)
}

/// The four listening files at volume 0.5: mechanical sentence, classes, typewriter sentence
/// and the three joined with 1 s of silence between them.
#[must_use]
pub fn files() -> Vec<DemoFile> {
    let mut rng = Rng::new(0x1CED);
    let mut a = render(
        &sentence(Pack::Mechanical, &mut rng),
        Pack::Mechanical,
        0.5,
        11,
    );
    let mut b = render(&classes(), Pack::Mechanical, 0.5, 12);
    let mut rng = Rng::new(0x1CED);
    let mut c = render(
        &sentence(Pack::Typewriter, &mut rng),
        Pack::Typewriter,
        0.5,
        13,
    );
    let peaks = [limit(&mut a), limit(&mut b), limit(&mut c)];
    let silence = vec![0.0f32; RATE as usize];
    let all: Vec<f32> = [&a[..], &silence, &b[..], &silence, &c[..]].concat();
    let combined_peak = peaks.iter().copied().fold(f32::MIN, f32::max);
    let mk = |name, s: &[f32], peak_db| DemoFile {
        name,
        peak_db,
        seconds: s.len() as f32 / RATE as f32,
        bytes: pcm(s),
    };
    vec![
        mk("01_mechanical_sentence.wav", &a, peaks[0]),
        mk("02_mechanical_classes.wav", &b, peaks[1]),
        mk("03_typewriter_sentence.wav", &c, peaks[2]),
        mk("04_combined.wav", &all, combined_peak),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_has_a_shift_around_the_capital_and_ups_after_downs() {
        let ev = sentence(Pack::Mechanical, &mut Rng::new(5));
        let downs = |c| ev.iter().filter(|e| e.1 == mech(c, false)).count();
        assert_eq!(downs(MechClass::Modifier), 1);
        assert_eq!(downs(MechClass::Space), 8);
        assert_eq!(downs(MechClass::Enter), 1);
        assert_eq!(downs(MechClass::Alpha), SENTENCE.len() - 8);
        let ups = ev
            .iter()
            .filter(|e| matches!(e.1, SoundKind::Mech { up: true, .. }))
            .count();
        assert_eq!(ups, ev.len() / 2);
        let tw = sentence(Pack::Typewriter, &mut Rng::new(5));
        assert_eq!(tw.len(), SENTENCE.len() + 1, "no ups, no shift");
    }

    #[test]
    fn demo_files_are_limited_and_the_combined_one_is_the_sum() {
        let f = files();
        assert_eq!(f.len(), 4);
        for d in &f {
            assert!(d.peak_db <= -0.99, "{} peaks at {}", d.name, d.peak_db);
            assert!(d.peak_db > -20.0, "{} is audible", d.name);
            assert!(wav::decode(&d.bytes).is_ok());
        }
        let secs = f[0].seconds + f[1].seconds + f[2].seconds + 2.0;
        assert!((f[3].seconds - secs).abs() < 0.01);
    }
}
