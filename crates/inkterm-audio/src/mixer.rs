//! Polyphonic voice mixer and the output abstraction in front of it (SPEC FR-SND-2).
//!
//! [`VoiceMixer`] is pure sample math (no device, no threads), so tests drive it directly.
//! [`Output`] and [`Backend`] are the seam to the audio device: the real implementation lives
//! in `device.rs`, tests plug in a fake.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Maximum simultaneous voices; starting another steals the oldest.
pub const MAX_VOICES: usize = 8;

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

    /// Start a voice. With [`MAX_VOICES`] already playing, the oldest one is cut off.
    pub fn start(&mut self, voice: Voice) {
        if self.voices.len() >= MAX_VOICES {
            self.voices.remove(0);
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
}
