//! Sound bank and audio engine (SPEC 4.10).
//!
//! [`Audio`] is the front end: `play` never blocks, the output device is opened lazily on a
//! worker thread at the first sound and closed after 30 s without one.
//!
//! * `synth` generates the typewriter sounds deterministically (`gen-sounds` writes them to
//!   `assets/sounds/`), `wav` reads them back, `bank` embeds and varies them (the typewriter
//!   bank and the recorded mechanical pack), `mixer` holds the voice mixer and the output
//!   traits, `device` the rodio output, `trim` the tooling behind `trim-sounds`.
#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub mod bank;
pub mod demo;
pub mod device;
pub mod dsp;
pub mod mixer;
pub mod synth;
pub mod trim;
pub mod wav;

pub use bank::{BellStrength, MechClass, Pack, SoundKind};
pub use mixer::{Backend, MAX_LAND_VOICES, MAX_VOICES, Output, Voice, VoiceClass};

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
/// Keys whose press the worker remembers so the release can play an up (FR-SND-7).
pub const MAX_PRESSED: usize = 32;
/// Fixed gain of every key-up sound, -6 dB (FR-SND-7).
pub const UP_GAIN: f32 = 0.501_187_2;
/// Landing-tick level against `sound.volume`, -12 dB (FR-FX-6).
pub const LAND_LEVEL: f32 = 0.25;
/// Lowest impact factor of a landing tick (FR-FX-6: `clamp(vy_impact / 1200, 0.2, 1.0)`).
pub const LAND_MIN_IMPACT: f32 = 0.2;
/// Spacing of the strokes of the "Play sample" phrase.
pub const SAMPLE_STROKE_GAP: Duration = Duration::from_millis(120);
/// Delay from a stroke's down to its up in the "Play sample" phrase.
pub const SAMPLE_UP_DELAY: Duration = Duration::from_millis(70);

/// Settings shared between the caller and the worker; all lock-free.
struct Settings {
    volume_bits: AtomicU32,
    muted: AtomicBool,
    strength: AtomicU8,
    pack: AtomicU8,
    /// Typing sounds are on: the stream should be kept warm (D181). The worker reconciles it
    /// on every wake, so a lost wake-up command cannot leave the stream in the wrong state.
    warm: AtomicBool,
    /// The last attempt to open the device failed (or the worker never started).
    failed: AtomicBool,
    /// Called on the worker thread for each bell that could not be played.
    on_bell_failure: Mutex<Option<BellFallback>>,
}

/// Callback for a bell the engine could not play (no output device); runs on the worker
/// thread, so it must only hand the event over (for example to the UI event loop).
pub type BellFallback = Arc<dyn Fn() + Send + Sync>;

/// One sound request with the settings in force at the call.
#[derive(Clone, Copy)]
struct Req {
    kind: SoundKind,
    at: Instant,
    volume: f32,
    strength: BellStrength,
    pack: Pack,
    /// Auto-repeat press: the only sounds the 12/s limiter counts (FR-SND-9).
    repeat: bool,
    /// Extra linear level (landing tick: `LAND_LEVEL` x impact), 1.0 otherwise.
    level: f32,
}

enum Cmd {
    Play(Req),
    /// A press: plays `req` (a mechanical down) and, when it started, remembers `code`.
    Down {
        code: u32,
        class: MechClass,
        req: Req,
    },
    /// A release: plays the up of the class remembered for `code`, if any.
    Up {
        code: u32,
        at: Instant,
        volume: f32,
    },
    /// Forget every pressed key.
    ClearPressed,
    /// The Settings "Play sample" phrase.
    Sample {
        pack: Pack,
        volume: f32,
        at: Instant,
    },
    Preopen,
    /// Wake-up after `set_warm`; the state itself is `Settings::warm`.
    Warm,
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
            pack: AtomicU8::new(pack_code(Pack::Mechanical)),
            warm: AtomicBool::new(false),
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

    fn req(&self, kind: SoundKind, repeat: bool, level: f32) -> Req {
        Req {
            kind,
            at: Instant::now(),
            volume: f32::from_bits(self.settings.volume_bits.load(Ordering::Relaxed)),
            strength: strength_of(self.settings.strength.load(Ordering::Relaxed)),
            pack: pack_of(self.settings.pack.load(Ordering::Relaxed)),
            repeat,
            level,
        }
    }

    fn typing_muted(&self) -> bool {
        self.settings.muted.load(Ordering::Relaxed)
    }

    /// Request a sound (a first press: not an auto-repeat). Never blocks; dropped when muted
    /// (typing sounds), silent or when the worker is saturated.
    pub fn play(&self, kind: SoundKind) {
        self.play_with(kind, false);
    }

    /// Like [`Audio::play`]; `repeat` marks an auto-repeat press, the only kind the 12 per
    /// second limiter counts (FR-SND-9, both packs).
    pub fn play_with(&self, kind: SoundKind, repeat: bool) {
        if self.typing_muted() && kind != SoundKind::Bell {
            return;
        }
        // A full queue or a dead worker simply drops the sound.
        let _ = self.tx.try_send(Cmd::Play(self.req(kind, repeat, 1.0)));
    }

    /// Clear-fall landing tick of the pack in force now (FR-SND-10): `impact` is the impact
    /// factor `clamp(vy_impact / 1200, 0.2, 1.0)` (clamped again here, NaN counts as the
    /// minimum); the level is `sound.volume` x [`LAND_LEVEL`] x `impact`. At most
    /// [`MAX_LAND_VOICES`] play at once and a tick never steals a voice. The 30 per second
    /// per window cap and every other FR-FX-6 gate belong to the caller.
    pub fn play_land(&self, impact: f32) {
        if self.typing_muted() {
            return;
        }
        let impact = if impact.is_nan() {
            LAND_MIN_IMPACT
        } else {
            impact.clamp(LAND_MIN_IMPACT, 1.0)
        };
        let req = self.req(SoundKind::Land, false, LAND_LEVEL * impact);
        let _ = self.tx.try_send(Cmd::Play(req));
    }

    /// A key press of the mechanical pack (FR-SND-7). `code` is the physical key code; the
    /// worker plays the down (an auto-repeat `repeat` press counts against the 12 per second
    /// limit) and, once it really started, remembers `code` so [`Audio::key_up`] can play
    /// the release. Silent while muted and with the typewriter pack.
    pub fn key_down(&self, code: u32, class: MechClass, repeat: bool) {
        if self.typing_muted() || self.pack() != Pack::Mechanical {
            return;
        }
        let req = self.req(SoundKind::Mech { class, up: false }, repeat, 1.0);
        let _ = self.tx.try_send(Cmd::Down { code, class, req });
    }

    /// A key press that has no release sound: the app sends every Caps Lock event (Pressed
    /// and Released alike) here as a `Modifier` class tap (FR-SND-6). Plays one down, is never
    /// entered in the pressed table and is not rate limited.
    pub fn key_tap(&self, class: MechClass) {
        if self.pack() != Pack::Mechanical {
            return;
        }
        self.play_with(SoundKind::Mech { class, up: false }, false);
    }

    /// A key release (FR-SND-7): plays the up of the class whose down this engine started for
    /// `code`; silent for any other code (dropped, muted or rate-limited down, a press in
    /// another app, a cleared table). Works whatever the pack is now.
    pub fn key_up(&self, code: u32) {
        let volume = f32::from_bits(self.settings.volume_bits.load(Ordering::Relaxed));
        let _ = self.tx.try_send(Cmd::Up {
            code,
            at: Instant::now(),
            volume,
        });
    }

    /// Forget every pressed key, so releases that follow are silent (window lost key status,
    /// Secure Input started, typing sounds switched off).
    pub fn clear_pressed(&self) {
        let _ = self.tx.try_send(Cmd::ClearPressed);
    }

    /// The Settings "Play sample" button: the fixed phrase `ls -la` + Return (5 alpha, 1
    /// space, 1 enter stroke, 120 ms apart, each up 70 ms after its down) with `pack` and
    /// `volume` as given, not the configured ones. Typewriter strokes have no ups. Respects
    /// the Secure Input mute; independent of the pressed table and the rate limit.
    pub fn play_sample(&self, pack: Pack, volume: f32) {
        if self.typing_muted() || volume.is_nan() {
            return;
        }
        let _ = self.tx.try_send(Cmd::Sample {
            pack,
            volume: volume.clamp(0.0, 1.0),
            at: Instant::now(),
        });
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

    /// Keeps the audio path warm while typing sounds are on (D181): `true` opens and starts the
    /// output stream at once, loads the bank and starts one silent voice, so the first
    /// stroke pays for nothing; the stream then stays open (no idle close) until `false`,
    /// which closes it. Without it the stream opens on demand and closes after 30 s idle.
    pub fn set_warm(&self, warm: bool) {
        self.settings.warm.store(warm, Ordering::SeqCst);
        // Only a wake-up: when the queue is full the worker is busy and reconciles anyway.
        let _ = self.tx.try_send(Cmd::Warm);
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

    /// Sound pack for later sounds (default [`Pack::Mechanical`]); voices already playing
    /// finish and the device stays open (FR-SND-5).
    pub fn set_pack(&self, pack: Pack) {
        self.settings.pack.store(pack_code(pack), Ordering::Relaxed);
    }

    /// The pack in force.
    #[must_use]
    pub fn pack(&self) -> Pack {
        pack_of(self.settings.pack.load(Ordering::Relaxed))
    }

    /// Silence the typing sounds (keys, ups, landing ticks, sample), for Secure Keyboard
    /// Entry. The bell is not typing feedback and keeps ringing; the caller decides whether
    /// to ask for it.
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

fn pack_code(p: Pack) -> u8 {
    match p {
        Pack::Mechanical => 0,
        Pack::Typewriter => 1,
    }
}

fn pack_of(code: u8) -> Pack {
    match code {
        1 => Pack::Typewriter,
        _ => Pack::Mechanical,
    }
}

/// Stealing class of a sound kind.
fn voice_class(kind: SoundKind) -> VoiceClass {
    match kind {
        SoundKind::Bell => VoiceClass::Bell,
        SoundKind::Land => VoiceClass::Land,
        SoundKind::Mech { up: true, .. } => VoiceClass::Up,
        _ => VoiceClass::Down,
    }
}

/// Strokes of the "Play sample" phrase `ls -la` + Return: kind of each stroke for a pack.
fn sample_strokes(pack: Pack) -> [SoundKind; 7] {
    match pack {
        Pack::Typewriter => [
            SoundKind::Key,
            SoundKind::Key,
            SoundKind::Space,
            SoundKind::Key,
            SoundKind::Key,
            SoundKind::Key,
            SoundKind::Return,
        ],
        Pack::Mechanical => {
            let down = |class| SoundKind::Mech { class, up: false };
            [
                down(MechClass::Alpha),
                down(MechClass::Alpha),
                down(MechClass::Space),
                down(MechClass::Alpha),
                down(MechClass::Alpha),
                down(MechClass::Alpha),
                down(MechClass::Enter),
            ]
        }
    }
}

/// A sound the worker plays later (the sample phrase).
struct Scheduled {
    due: Instant,
    kind: SoundKind,
    volume: f32,
    pack: Pack,
}

/// State owned by the worker thread.
struct Worker {
    backend: Box<dyn Backend>,
    idle: Duration,
    /// Typing sounds are on: the stream stays open (D181).
    warm: bool,
    /// Warm went off: close the stream as soon as no voice is active (D181).
    closing: bool,
    /// When the last started voice ends (an upper bound from its length and pitch step).
    busy_until: Instant,
    bank: Option<bank::Bank>,
    chooser: bank::Chooser,
    limiter: bank::RateLimiter,
    last_bell: Option<Instant>,
    out: Option<Box<dyn Output>>,
    last_activity: Instant,
    no_retry_before: Option<Instant>,
    settings: Arc<Settings>,
    /// Keys whose down started, with their class (at most [`MAX_PRESSED`]).
    pressed: Vec<(u32, MechClass)>,
    /// Sample-phrase sounds not yet due, sorted by due time.
    pending: Vec<Scheduled>,
}

impl Worker {
    fn new(backend: Box<dyn Backend>, idle: Duration, settings: Arc<Settings>) -> Self {
        Worker {
            settings,
            backend,
            idle,
            warm: false,
            closing: false,
            busy_until: Instant::now(),
            bank: None,
            chooser: bank::Chooser::new(bank::Rng::from_clock()),
            limiter: bank::RateLimiter::new(),
            last_bell: None,
            out: None,
            last_activity: Instant::now(),
            no_retry_before: None,
            pressed: Vec::with_capacity(MAX_PRESSED),
            pending: Vec::new(),
        }
    }

    fn run(mut self, rx: &std::sync::mpsc::Receiver<Cmd>) {
        loop {
            let want = self.settings.warm.load(Ordering::SeqCst);
            if want != self.warm {
                self.set_warm(want);
            }
            self.fire_due();
            self.close_if_drained();
            // Wake for the earlier of the idle close and the next scheduled sound.
            let idle_left = (self.out.is_some() && !self.warm)
                .then(|| self.idle.saturating_sub(self.last_activity.elapsed()));
            let next_due = self
                .pending
                .first()
                .map(|p| p.due.saturating_duration_since(Instant::now()));
            let drain_left = (self.closing && self.out.is_some())
                .then(|| self.busy_until.saturating_duration_since(Instant::now()));
            let wait = [idle_left, next_due, drain_left]
                .into_iter()
                .flatten()
                .min();
            let cmd = if let Some(wait) = wait {
                match rx.recv_timeout(wait) {
                    Ok(c) => c,
                    Err(RecvTimeoutError::Timeout) => {
                        // 30 s of silence: release the device.
                        if self.out.is_some()
                            && !self.warm
                            && self.last_activity.elapsed() >= self.idle
                        {
                            self.out = None;
                        }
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
                Cmd::Warm => {}
                Cmd::Play(req) => {
                    self.play(req);
                }
                Cmd::Down { code, class, req } => {
                    if self.play(req) {
                        self.remember(code, class);
                    } else if !req.repeat {
                        // A first press that did not start leaves no entry: a stale one
                        // (lost `key_up`) must never produce an orphan up. A limited
                        // auto-repeat keeps the entry, so the held key still gets its up.
                        self.pressed.retain(|(c, _)| *c != code);
                    }
                }
                Cmd::Up { code, at, volume } => self.release(code, at, volume),
                Cmd::ClearPressed => {
                    self.pressed.clear();
                    self.pending.clear();
                }
                Cmd::Sample { pack, volume, at } => self.schedule_sample(pack, volume, at),
            }
        }
    }

    fn remember(&mut self, code: u32, class: MechClass) {
        if let Some(entry) = self.pressed.iter_mut().find(|(c, _)| *c == code) {
            entry.1 = class;
        } else if self.pressed.len() < MAX_PRESSED {
            self.pressed.push((code, class));
        }
        // A 33rd concurrent press is not tracked: its up stays silent.
    }

    fn release(&mut self, code: u32, at: Instant, volume: f32) {
        let Some(i) = self.pressed.iter().position(|(c, _)| *c == code) else {
            return;
        };
        let (_, class) = self.pressed.swap_remove(i);
        if self.settings.muted.load(Ordering::Relaxed) {
            return;
        }
        let kind = SoundKind::Mech { class, up: true };
        self.play(Req {
            kind,
            at,
            volume,
            strength: BellStrength::Medium,
            pack: Pack::Mechanical,
            repeat: false,
            level: 1.0,
        });
    }

    fn schedule_sample(&mut self, pack: Pack, volume: f32, at: Instant) {
        // A new phrase replaces the pending one.
        self.pending.clear();
        for (i, kind) in sample_strokes(pack).into_iter().enumerate() {
            let down = at + SAMPLE_STROKE_GAP * u32::try_from(i).unwrap_or(0);
            self.pending.push(Scheduled {
                due: down,
                kind,
                volume,
                pack,
            });
            if let SoundKind::Mech { class, .. } = kind {
                self.pending.push(Scheduled {
                    due: down + SAMPLE_UP_DELAY,
                    kind: SoundKind::Mech { class, up: true },
                    volume,
                    pack,
                });
            }
        }
        self.pending.sort_by_key(|p| p.due);
    }

    fn fire_due(&mut self) {
        let now = Instant::now();
        if self.pending.first().is_some_and(|p| p.due <= now)
            && self.settings.muted.load(Ordering::Relaxed)
        {
            self.pending.clear();
            return;
        }
        while self.pending.first().is_some_and(|p| p.due <= now) {
            let p = self.pending.remove(0);
            // Open first, then timestamp: a cold open must not make the stroke stale.
            self.ensure_open();
            self.play(Req {
                kind: p.kind,
                at: Instant::now(),
                volume: p.volume,
                strength: BellStrength::Medium,
                pack: p.pack,
                repeat: false,
                level: 1.0,
            });
        }
    }

    /// Closes the stream once warm is off and no voice is playing or scheduled (D181).
    fn close_if_drained(&mut self) {
        if !self.closing || self.warm {
            return;
        }
        if self.out.is_none() {
            self.closing = false;
        } else if self.pending.is_empty() && self.busy_until <= Instant::now() {
            self.out = None;
            self.closing = false;
        }
    }

    /// D181: on, open the stream, load the bank and start one silent voice; off, close it as
    /// soon as no voice is active.
    fn set_warm(&mut self, on: bool) {
        self.warm = on;
        self.last_activity = Instant::now();
        self.closing = !on;
        if !on {
            // Voices still playing (a bell, a landing tick) finish; the stream closes at
            // once when none is, else right after the last one (`close_if_drained`).
            self.close_if_drained();
            return;
        }
        let bank = self.bank.get_or_insert_with(bank::Bank::load);
        let slot = bank::slot_for(
            SoundKind::Mech {
                class: MechClass::Alpha,
                up: false,
            },
            BellStrength::Medium,
            Pack::Mechanical,
        );
        let samples = bank.samples(slot, 0).cloned();
        if self.ensure_open()
            && let (Some(samples), Some(out)) = (samples, self.out.as_mut())
        {
            // Silence: touches the mixer and the sample path without a sound.
            out.start(Voice {
                samples,
                step: 1.0,
                gain: 0.0,
                enqueued: None,
                class: VoiceClass::Down,
            });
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

    /// Plays one request; true when a voice was really handed to the output.
    fn play(&mut self, req: Req) -> bool {
        let Req {
            kind,
            at,
            volume,
            strength,
            pack,
            repeat,
            level,
        } = req;
        if volume <= 0.0 {
            return false;
        }
        let is_bell = kind == SoundKind::Bell;
        if is_bell {
            if self
                .last_bell
                .is_some_and(|t| at.saturating_duration_since(t) < BELL_MIN_GAP)
            {
                return false;
            }
            self.last_bell = Some(at);
        } else if repeat && !self.limiter.allow(at) {
            // Only auto-repeat downs are rate limited (FR-SND-9).
            return false;
        }
        let slot = bank::slot_for(kind, strength, pack);
        let bank = self.bank.get_or_insert_with(bank::Bank::load);
        let pick = self.chooser.pick(slot, bank.variants(slot));
        let Some(samples) = bank.samples(slot, pick.index).cloned() else {
            return false;
        };
        let class = voice_class(kind);
        let up_gain = if class == VoiceClass::Up {
            UP_GAIN
        } else {
            1.0
        };
        let voice = Voice {
            samples,
            step: pick.pitch,
            gain: volume * level * up_gain * pick.gain,
            enqueued: Some(at),
            class,
        };
        if self.ensure_open() {
            // A key sound that waited too long (for example behind a slow cold open) would
            // feel late: drop it.
            if !is_bell && at.elapsed() > STALE_AFTER {
                self.last_activity = Instant::now();
                return false;
            }
            if let Some(out) = self.out.as_mut() {
                let secs =
                    voice.samples.len() as f32 / (voice.step.max(0.01) * synth::SAMPLE_RATE as f32);
                self.busy_until = self.busy_until.max(
                    Instant::now() + Duration::from_secs_f32(secs) + Duration::from_millis(20),
                );
                out.start(voice);
            }
            self.last_activity = Instant::now();
            true
        } else {
            if is_bell {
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
            false
        }
    }
}
