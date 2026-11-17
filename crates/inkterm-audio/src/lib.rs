//! Sound bank and audio engine (SPEC 4.10).
//!
//! [`Audio`] is the front end: `play` never blocks, the output device is opened lazily on a
//! worker thread at the first sound and closed after 30 s without one.
//!
//! * `synth` generates the sounds deterministically (`gen-sounds` writes them to
//!   `assets/sounds/`), `wav` reads them back, `bank` embeds and varies them,
//!   `mixer` holds the voice mixer and the output traits, `device` the rodio output.
#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub mod bank;
pub mod device;
pub mod mixer;
pub mod synth;
pub mod wav;

pub use bank::{BellStrength, SoundKind};
pub use mixer::{Backend, MAX_VOICES, Output, Voice};

/// Crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Silence after which the output device is closed.
pub const IDLE_CLOSE: Duration = Duration::from_secs(30);
/// Pause between open attempts after the device failed to open.
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(2);
/// Typing sounds older than this when the worker reaches them are dropped.
const STALE_AFTER: Duration = Duration::from_millis(50);
/// Minimum spacing between bells; extras are dropped.
const BELL_MIN_GAP: Duration = Duration::from_millis(100);
/// Pending requests kept while the worker is busy (for example opening the device).
const QUEUE_DEPTH: usize = 64;

/// Settings shared between the caller and the worker; all lock-free.
struct Settings {
    volume_bits: AtomicU32,
    muted: AtomicBool,
    strength: AtomicU8,
    /// The last attempt to open the device failed (or the worker never started).
    failed: AtomicBool,
    /// Called on the worker thread for each bell that could not be played.
    on_bell_failure: Mutex<Option<BellFallback>>,
}

/// Callback for a bell the engine could not play (no output device); runs on the worker
/// thread, so it must only hand the event over (for example to the UI event loop).
pub type BellFallback = Arc<dyn Fn() + Send + Sync>;

enum Cmd {
    /// Kind, request time, and the volume and bell strength in force at the call.
    Play(SoundKind, Instant, f32, BellStrength),
    Preopen,
}

/// Audio front end. Cheap to call from the UI thread.
pub struct Audio {
    tx: SyncSender<Cmd>,
    settings: Arc<Settings>,
}

impl Default for Audio {
    fn default() -> Self {
        Self::new()
    }
}

impl Audio {
    /// Engine using the system default output device. Nothing is opened yet.
    #[must_use]
    pub fn new() -> Self {
        Self::with_backend(device::DeviceBackend, IDLE_CLOSE)
    }

    /// Engine with an explicit output backend and idle-close time (tests use a fake).
    #[must_use]
    pub fn with_backend(backend: impl Backend, idle: Duration) -> Self {
        let settings = Arc::new(Settings {
            volume_bits: AtomicU32::new(0.5f32.to_bits()),
            muted: AtomicBool::new(false),
            strength: AtomicU8::new(strength_code(BellStrength::Medium)),
            failed: AtomicBool::new(false),
            on_bell_failure: Mutex::new(None),
        });
        let worker_settings = Arc::clone(&settings);
        let (tx, rx) = sync_channel(QUEUE_DEPTH);
        let spawned = std::thread::Builder::new()
            .name("inkterm-audio".into())
            .spawn(move || Worker::new(Box::new(backend), idle, worker_settings).run(&rx));
        if let Err(e) = spawned {
            // Without a worker every send fails and sound stays off; the terminal goes on.
            tracing::warn!("audio worker thread not started: {e}");
            settings.failed.store(true, Ordering::Relaxed);
        }
        Audio { tx, settings }
    }

    /// Request a sound. Never blocks; dropped when muted (typing sounds), silent or when the
    /// worker is saturated.
    pub fn play(&self, kind: SoundKind) {
        if self.settings.muted.load(Ordering::Relaxed) && kind != SoundKind::Bell {
            return;
        }
        let volume = f32::from_bits(self.settings.volume_bits.load(Ordering::Relaxed));
        let strength = strength_of(self.settings.strength.load(Ordering::Relaxed));
        // A full queue or a dead worker simply drops the sound.
        let _ = self
            .tx
            .try_send(Cmd::Play(kind, Instant::now(), volume, strength));
    }

    /// Whether sound can work: `false` after the output device failed to open (until a later
    /// attempt succeeds) or when the worker thread did not start.
    #[must_use]
    pub fn healthy(&self) -> bool {
        !self.settings.failed.load(Ordering::Relaxed)
    }

    /// Sets the callback run for every bell that could not be played because the device did
    /// not open (the app falls back to the system beep there).
    pub fn set_bell_fallback(&self, f: BellFallback) {
        if let Ok(mut slot) = self.settings.on_bell_failure.lock() {
            *slot = Some(f);
        }
    }

    /// Open the output device now (for example at startup, when sound is enabled), so the
    /// first keystroke does not pay for it.
    pub fn preopen(&self) {
        let _ = self.tx.try_send(Cmd::Preopen);
    }

    /// Master volume, clamped to 0.0..=1.0 (NaN is ignored). Default 0.5.
    pub fn set_volume(&self, volume: f32) {
        if volume.is_nan() {
            return;
        }
        self.settings
            .volume_bits
            .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// Bell strength for later bells.
    pub fn set_bell_strength(&self, strength: BellStrength) {
        self.settings
            .strength
            .store(strength_code(strength), Ordering::Relaxed);
    }

    /// Silence the typing sounds (key, space, return, backspace), for Secure Keyboard Entry.
    /// The bell is not typing feedback and keeps ringing; the caller decides whether to ask
    /// for it.
    pub fn set_muted(&self, muted: bool) {
        self.settings.muted.store(muted, Ordering::Relaxed);
    }
}

fn strength_code(s: BellStrength) -> u8 {
    match s {
        BellStrength::Soft => 0,
        BellStrength::Medium => 1,
        BellStrength::Strong => 2,
    }
}

fn strength_of(code: u8) -> BellStrength {
    match code {
        0 => BellStrength::Soft,
        2 => BellStrength::Strong,
        _ => BellStrength::Medium,
    }
}

/// State owned by the worker thread.
struct Worker {
    backend: Box<dyn Backend>,
    idle: Duration,
    bank: Option<bank::Bank>,
    chooser: bank::Chooser,
    limiter: bank::RateLimiter,
    last_bell: Option<Instant>,
    out: Option<Box<dyn Output>>,
    last_activity: Instant,
    no_retry_before: Option<Instant>,
    settings: Arc<Settings>,
}

impl Worker {
    fn new(backend: Box<dyn Backend>, idle: Duration, settings: Arc<Settings>) -> Self {
        Worker {
            settings,
            backend,
            idle,
            bank: None,
            chooser: bank::Chooser::new(bank::Rng::from_clock()),
            limiter: bank::RateLimiter::new(),
            last_bell: None,
            out: None,
            last_activity: Instant::now(),
            no_retry_before: None,
        }
    }

    fn run(mut self, rx: &std::sync::mpsc::Receiver<Cmd>) {
        loop {
            let cmd = if self.out.is_some() {
                let left = self.idle.saturating_sub(self.last_activity.elapsed());
                match rx.recv_timeout(left) {
                    Ok(c) => c,
                    Err(RecvTimeoutError::Timeout) => {
                        // 30 s of silence: release the device.
                        self.out = None;
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match rx.recv() {
                    Ok(c) => c,
                    Err(_) => return,
                }
            };
            match cmd {
                Cmd::Preopen => {
                    self.ensure_open();
                    self.last_activity = Instant::now();
                }
                Cmd::Play(kind, at, volume, strength) => self.play(kind, at, volume, strength),
            }
        }
    }

    fn ensure_open(&mut self) -> bool {
        if self.out.is_some() {
            return true;
        }
        if self.no_retry_before.is_some_and(|t| Instant::now() < t) {
            return false;
        }
        match self.backend.open() {
            Ok(o) => {
                self.out = Some(o);
                self.no_retry_before = None;
                self.settings.failed.store(false, Ordering::Relaxed);
                true
            }
            Err(e) => {
                tracing::debug!("audio device not opened: {e}");
                self.no_retry_before = Some(Instant::now() + RETRY_AFTER_FAILURE);
                self.settings.failed.store(true, Ordering::Relaxed);
                false
            }
        }
    }

    fn play(&mut self, kind: SoundKind, at: Instant, volume: f32, strength: BellStrength) {
        if volume <= 0.0 {
            return;
        }
        if kind == SoundKind::Bell {
            if self
                .last_bell
                .is_some_and(|t| at.saturating_duration_since(t) < BELL_MIN_GAP)
            {
                return;
            }
            self.last_bell = Some(at);
        } else if !self.limiter.allow(at) {
            return;
        }
        let family = bank::family(kind, strength);
        let bank = self.bank.get_or_insert_with(bank::Bank::load);
        let pick = self.chooser.pick(family, bank.variants(family));
        let Some(samples) = bank.samples(family, pick.index).cloned() else {
            return;
        };
        let voice = Voice {
            samples,
            step: pick.pitch,
            gain: volume * pick.gain,
            enqueued: Some(at),
        };
        if self.ensure_open() {
            // A key sound that waited too long (for example behind a slow cold open) would
            // feel late: drop it.
            if kind != SoundKind::Bell && at.elapsed() > STALE_AFTER {
                self.last_activity = Instant::now();
                return;
            }
            if let Some(out) = self.out.as_mut() {
                out.start(voice);
            }
            self.last_activity = Instant::now();
        } else if kind == SoundKind::Bell {
            // The bell is a notification: tell the app so it can beep instead.
            let f = self
                .settings
                .on_bell_failure
                .lock()
                .ok()
                .and_then(|g| g.clone());
            if let Some(f) = f {
                f();
            }
        }
    }
}
