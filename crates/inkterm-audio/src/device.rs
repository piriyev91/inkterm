//! The real output: a rodio device sink with one endless mono source that renders our
//! [`VoiceMixer`] inside the audio callback chain.

use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use rodio::cpal::BufferSize;
use rodio::{ChannelCount, DeviceSinkBuilder, MixerDeviceSink, SampleRate, Source};

use crate::mixer::{Backend, Output, Voice, VoiceMixer};
use crate::synth::SAMPLE_RATE;

/// Frames rendered per refill of the source; also the pickup granularity for new voices.
const CHUNK: usize = 64;
/// Device buffer sizes to try, in frames (256 first for latency, then safer fallbacks).
const BUFFER_FRAMES: [Option<u32>; 3] = [Some(256), Some(512), None];

/// Endless mono source that pulls new voices from a channel and mixes them.
struct Stream {
    rx: Receiver<Voice>,
    mixer: VoiceMixer,
    chunk: [f32; CHUNK],
    pos: usize,
}

impl Iterator for Stream {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.pos >= CHUNK {
            while let Ok(v) = self.rx.try_recv() {
                self.mixer.start(v);
            }
            self.mixer.render(&mut self.chunk);
            self.pos = 0;
        }
        let s = self.chunk[self.pos];
        self.pos += 1;
        Some(s)
    }
}

impl Source for Stream {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        NonZero::<u16>::MIN
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(SAMPLE_RATE).unwrap_or(NonZero::<u32>::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Open default output device. Dropping it stops playback and releases the device.
pub struct DeviceOutput {
    _sink: MixerDeviceSink,
    tx: Sender<Voice>,
    latency_us: Arc<AtomicU64>,
}

impl DeviceOutput {
    /// Open the default output device.
    ///
    /// # Errors
    /// A readable reason when no device exists or none accepts a configuration.
    pub fn open() -> Result<Self, String> {
        let mut last_err = String::from("no output device");
        let mut sink = None;
        for frames in BUFFER_FRAMES {
            let builder = DeviceSinkBuilder::from_default_device().map_err(|e| e.to_string())?;
            let builder = match frames {
                Some(n) => builder.with_buffer_size(BufferSize::Fixed(n)),
                None => builder,
            };
            match builder.open_stream() {
                Ok(s) => {
                    sink = Some(s);
                    break;
                }
                Err(e) => last_err = e.to_string(),
            }
        }
        let mut sink = sink.ok_or(last_err)?;
        sink.log_on_drop(false);
        let (tx, rx) = channel();
        let latency_us = Arc::new(AtomicU64::new(0));
        let mut mixer = VoiceMixer::new();
        mixer.measure_latency_into(Arc::clone(&latency_us));
        sink.mixer().add(Stream {
            rx,
            mixer,
            chunk: [0.0; CHUNK],
            pos: CHUNK,
        });
        Ok(DeviceOutput {
            _sink: sink,
            tx,
            latency_us,
        })
    }

    /// Time from `Voice::enqueued` to the first render that contained the most recent
    /// measured voice, if any voice with an enqueue time has been rendered yet.
    #[must_use]
    pub fn last_latency(&self) -> Option<Duration> {
        match self.latency_us.load(Ordering::Relaxed) {
            0 => None,
            us => Some(Duration::from_micros(us)),
        }
    }

    /// Forget the last measurement.
    pub fn reset_latency(&self) {
        self.latency_us.store(0, Ordering::Relaxed);
    }
}

impl Output for DeviceOutput {
    fn start(&mut self, voice: Voice) {
        // A send error means the stream was dropped by the device; nothing to do.
        let _ = self.tx.send(voice);
    }
}

/// Backend that opens the system default output device.
pub struct DeviceBackend;

impl Backend for DeviceBackend {
    fn open(&mut self) -> Result<Box<dyn Output>, String> {
        DeviceOutput::open().map(|d| Box::new(d) as Box<dyn Output>)
    }
}
