//! Polyphonic voice mixer and the output abstraction in front of it (SPEC FR-SND-2).
//!
//! [`VoiceMixer`] is pure sample math (no device, no threads), so tests drive it directly.
//! [`Output`] and [`Backend`] are the seam to the audio device: the real implementation lives
//! in `device.rs`, tests plug in a fake.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Maximum simultaneous voices. With all busy, a down or bell steals the oldest up or landing
/// tick (else the oldest voice); an up or landing tick is dropped (FR-SND-9).
pub const MAX_VOICES: usize = 8;
/// Maximum simultaneous landing-tick voices inside [`MAX_VOICES`] (FR-FX-6).
pub const MAX_LAND_VOICES: usize = 2;

/// What a voice is for; decides who may steal whom when all voices are busy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceClass {
    /// Key-down (every typewriter sound counts as one).
    Down,
    /// Key-up.
    Up,
    /// Clear-fall landing tick.
    Land,
    /// Terminal bell.
    Bell,
}

/// One sound to play: shared mono samples read with a pitch step and a gain.
#[derive(Debug, Clone)]
pub struct Voice {
    /// Mono samples at the mixer rate, shared with the bank.
    pub samples: Arc<[f32]>,
    /// Read increment per output frame; 1.0 is the original pitch.
    pub step: f32,
    /// Linear gain.
    pub gain: f32,
    /// When playback was requested, for latency measurement.
    pub enqueued: Option<Instant>,
    /// Stealing class.
    pub class: VoiceClass,
}

struct Active {
    voice: Voice,
    pos: f32,
    started: bool,
}

/// Mixes up to [`MAX_VOICES`] voices into a mono buffer.
pub struct VoiceMixer {
    voices: Vec<Active>,
    latency_us: Option<Arc<AtomicU64>>,
}

impl Default for VoiceMixer {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceMixer {
    /// Empty mixer.
    #[must_use]
    pub fn new() -> Self {
        VoiceMixer {
            voices: Vec::with_capacity(MAX_VOICES + 1),
            latency_us: None,
        }
    }

    /// Record, into `cell`, the microseconds between `Voice::enqueued` and the first render
    /// that contains the voice (0 stays "nothing measured yet"; values are at least 1).
    pub fn measure_latency_into(&mut self, cell: Arc<AtomicU64>) {
        self.latency_us = Some(cell);
    }

    /// Start a voice. With [`MAX_VOICES`] already playing, a down or bell cuts off the oldest
    /// up or landing voice (else the oldest voice); an up or landing voice is dropped. A third
    /// simultaneous landing voice is dropped ([`MAX_LAND_VOICES`]).
    pub fn start(&mut self, voice: Voice) {
        if voice.class == VoiceClass::Land
            && self
                .voices
                .iter()
                .filter(|a| a.voice.class == VoiceClass::Land)
                .count()
                >= MAX_LAND_VOICES
        {
            return;
        }
        if self.voices.len() >= MAX_VOICES {
            match voice.class {
                VoiceClass::Up | VoiceClass::Land => return,
                VoiceClass::Down | VoiceClass::Bell => {
                    let soft = self
                        .voices
                        .iter()
                        .position(|a| matches!(a.voice.class, VoiceClass::Up | VoiceClass::Land));
                    self.voices.remove(soft.unwrap_or(0));
                }
            }
        }
        self.voices.push(Active {
            voice,
            pos: 0.0,
            started: false,
        });
    }

    /// Number of voices still playing.
    #[must_use]
    pub fn active(&self) -> usize {
        self.voices.len()
    }

    /// Overwrite `out` with the mix of all voices, advancing them.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        for a in &mut self.voices {
            if !a.started {
                a.started = true;
                if let (Some(cell), Some(t)) = (&self.latency_us, a.voice.enqueued) {
                    let us = u64::try_from(t.elapsed().as_micros()).unwrap_or(u64::MAX);
                    cell.store(us.max(1), Ordering::Relaxed);
                }
            }
            let data = &a.voice.samples;
            for o in out.iter_mut() {
                let i = a.pos as usize;
                if i >= data.len() {
                    break;
                }
                let frac = a.pos - i as f32;
                let next = data.get(i + 1).copied().unwrap_or(0.0);
                *o += a.voice.gain * (data[i] + (next - data[i]) * frac);
                a.pos += a.voice.step;
            }
        }
        self.voices
            .retain(|a| (a.pos as usize) < a.voice.samples.len());
        for o in out.iter_mut() {
            *o = o.clamp(-1.0, 1.0);
        }
    }
}

/// A live audio output. Dropping it closes the device.
///
/// Not `Send`: platform streams must stay on the thread that opened them.
pub trait Output {
    /// Hand a voice to the output; must not block.
    fn start(&mut self, voice: Voice);
}

/// Opens outputs on demand.
pub trait Backend: Send + 'static {
    /// Open the output device.
    ///
    /// # Errors
    /// A human-readable reason when no device can be opened.
    fn open(&mut self) -> Result<Box<dyn Output>, String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(len: usize, v: f32) -> Voice {
        Voice {
            samples: vec![v; len].into(),
            step: 1.0,
            gain: 1.0,
            enqueued: None,
            class: VoiceClass::Down,
        }
    }

    #[test]
    fn voice_cap_steals_oldest() {
        let mut m = VoiceMixer::new();
        for _ in 0..20 {
            m.start(voice(1000, 0.01));
            assert!(m.active() <= MAX_VOICES);
        }
        assert_eq!(m.active(), MAX_VOICES);
        // The oldest is stolen: a marker voice started first disappears after 8 more.
        let mut m = VoiceMixer::new();
        m.start(voice(1000, 0.5));
        for _ in 0..MAX_VOICES {
            m.start(voice(1000, 0.0));
        }
        let mut out = [0.0; 4];
        m.render(&mut out);
        assert!(
            out.iter().all(|&s| s == 0.0),
            "first voice should have been stolen"
        );
    }

    #[test]
    fn voices_end_and_free_their_slot() {
        let mut m = VoiceMixer::new();
        m.start(voice(10, 0.1));
        let mut out = [0.0; 16];
        m.render(&mut out);
        assert_eq!(m.active(), 0);
        assert!((out[0] - 0.1).abs() < 1e-6);
        assert!(out[12].abs() < 1e-6);
    }

    #[test]
    fn pitch_step_shortens_playback_and_output_is_clamped() {
        let mut m = VoiceMixer::new();
        let mut v = voice(100, 0.9);
        v.step = 2.0;
        m.start(v);
        m.start(voice(100, 0.9));
        let mut out = [0.0; 10];
        m.render(&mut out);
        assert!(out.iter().all(|s| (-1.0..=1.0).contains(s)));
        assert!((out[0] - 1.0).abs() < 1e-6);
        let mut out = [0.0; 60];
        m.render(&mut out);
        assert_eq!(m.active(), 1, "the double-speed voice ended first");
    }

    #[test]
    fn latency_is_recorded_on_first_render() {
        let mut m = VoiceMixer::new();
        let cell = Arc::new(AtomicU64::new(0));
        m.measure_latency_into(cell.clone());
        let mut v = voice(100, 0.1);
        v.enqueued = Some(Instant::now());
        m.start(v);
        assert_eq!(cell.load(Ordering::Relaxed), 0);
        m.render(&mut [0.0; 8]);
        assert!(cell.load(Ordering::Relaxed) >= 1);
    }

    fn classed(class: VoiceClass, v: f32) -> Voice {
        Voice {
            class,
            ..voice(1000, v)
        }
    }

    /// First output sample of the mix of all voices.
    fn first_samples(m: &mut VoiceMixer) -> f32 {
        let mut out = [0.0; 1];
        m.render(&mut out);
        out[0]
    }

    #[test]
    fn mech_voice_priority_down_steals_oldest_up_or_land() {
        let mut m = VoiceMixer::new();
        m.start(classed(VoiceClass::Down, 0.01)); // oldest overall, must survive
        m.start(classed(VoiceClass::Up, 0.02)); // oldest up: stolen
        for _ in 0..6 {
            m.start(classed(VoiceClass::Up, 0.0));
        }
        assert_eq!(m.active(), MAX_VOICES);
        m.start(classed(VoiceClass::Down, 0.04));
        assert_eq!(m.active(), MAX_VOICES);
        let sum = first_samples(&mut m);
        assert!((sum - 0.05).abs() < 1e-6, "0.01 + 0.04 remain, got {sum}");
        // A landing voice counts as soft too.
        let mut m = VoiceMixer::new();
        m.start(classed(VoiceClass::Down, 0.01));
        m.start(classed(VoiceClass::Land, 0.02));
        for _ in 0..6 {
            m.start(classed(VoiceClass::Down, 0.0));
        }
        m.start(classed(VoiceClass::Bell, 0.04));
        let sum = first_samples(&mut m);
        assert!((sum - 0.05).abs() < 1e-6, "got {sum}");
    }

    #[test]
    fn mech_voice_priority_down_steals_oldest_down_otherwise() {
        let mut m = VoiceMixer::new();
        m.start(classed(VoiceClass::Down, 0.5));
        for _ in 0..7 {
            m.start(classed(VoiceClass::Down, 0.0));
        }
        m.start(classed(VoiceClass::Down, 0.0));
        assert_eq!(m.active(), MAX_VOICES);
        assert!(first_samples(&mut m).abs() < 1e-6, "oldest down was stolen");
    }

    #[test]
    fn mech_voice_priority_up_and_land_never_steal() {
        let mut m = VoiceMixer::new();
        for _ in 0..MAX_VOICES {
            m.start(classed(VoiceClass::Down, 0.01));
        }
        m.start(classed(VoiceClass::Up, 0.5));
        m.start(classed(VoiceClass::Land, 0.5));
        assert_eq!(m.active(), MAX_VOICES);
        let sum = first_samples(&mut m);
        assert!((sum - 0.08).abs() < 1e-6, "only downs remain, got {sum}");
        // Same with ups busy: an up and a landing tick are dropped too.
        let mut m = VoiceMixer::new();
        for _ in 0..MAX_VOICES {
            m.start(classed(VoiceClass::Up, 0.01));
        }
        m.start(classed(VoiceClass::Land, 0.5));
        m.start(classed(VoiceClass::Up, 0.5));
        let sum = first_samples(&mut m);
        assert!((sum - 0.08).abs() < 1e-6, "got {sum}");
    }

    #[test]
    fn mech_voice_priority_at_most_two_land_voices() {
        let mut m = VoiceMixer::new();
        for _ in 0..5 {
            m.start(classed(VoiceClass::Land, 0.1));
        }
        assert_eq!(m.active(), MAX_LAND_VOICES);
        m.start(classed(VoiceClass::Down, 0.1));
        assert_eq!(m.active(), MAX_LAND_VOICES + 1);
        // Finished landing voices free their slots.
        let mut short = classed(VoiceClass::Land, 0.1);
        short.samples = vec![0.1; 4].into();
        let mut m = VoiceMixer::new();
        m.start(short.clone());
        m.start(short.clone());
        m.render(&mut [0.0; 8]);
        m.start(short);
        assert_eq!(m.active(), 1);
    }
}
