//! Engine behaviour against a fake output: no audio device needed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use inkterm_audio::{Audio, Backend, BellStrength, Output, SoundKind, Voice};

#[derive(Default)]
struct Log {
    opens: AtomicUsize,
    closes: AtomicUsize,
    voices: Mutex<Vec<Voice>>,
}

struct Fake(Arc<Log>);
struct FakeOut(Arc<Log>);

impl Backend for Fake {
    fn open(&mut self) -> Result<Box<dyn Output>, String> {
        self.0.opens.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeOut(self.0.clone())))
    }
}

impl Output for FakeOut {
    fn start(&mut self, voice: Voice) {
        self.0.voices.lock().unwrap().push(voice);
    }
}

impl Drop for FakeOut {
    fn drop(&mut self) {
        self.0.closes.fetch_add(1, Ordering::SeqCst);
    }
}

fn engine(idle: Duration) -> (Audio, Arc<Log>) {
    let log = Arc::new(Log::default());
    (Audio::with_backend(Fake(log.clone()), idle), log)
}

fn wait_for(what: &str, cond: impl Fn() -> bool) {
    let t = Instant::now();
    while !cond() {
        assert!(
            t.elapsed() < Duration::from_secs(3),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn count(log: &Log) -> usize {
    log.voices.lock().unwrap().len()
}

struct Broken;

impl Backend for Broken {
    fn open(&mut self) -> Result<Box<dyn Output>, String> {
        Err("no device".into())
    }
}

#[test]
fn failed_open_is_unhealthy_and_each_bell_calls_back() {
    let audio = Audio::with_backend(Broken, Duration::from_secs(30));
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    audio.set_bell_fallback(Arc::new(move || {
        c.fetch_add(1, Ordering::SeqCst);
    }));
    assert!(audio.healthy(), "healthy until an open fails");
    audio.play(SoundKind::Bell);
    wait_for("first bell fallback", || calls.load(Ordering::SeqCst) == 1);
    assert!(!audio.healthy());
    // Typing sounds fail silently: no callback.
    audio.play(SoundKind::Key);
    // A later bell (past the 100 ms throttle, inside the retry pause) calls back once more.
    std::thread::sleep(Duration::from_millis(150));
    audio.play(SoundKind::Bell);
    wait_for("second bell fallback", || calls.load(Ordering::SeqCst) == 2);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn working_device_stays_healthy_without_callbacks() {
    let (audio, log) = engine(Duration::from_secs(30));
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    audio.set_bell_fallback(Arc::new(move || {
        c.fetch_add(1, Ordering::SeqCst);
    }));
    audio.play(SoundKind::Bell);
    wait_for("bell voice", || count(&log) == 1);
    assert!(audio.healthy());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn device_is_opened_lazily_on_first_play() {
    let (audio, log) = engine(Duration::from_secs(30));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(log.opens.load(Ordering::SeqCst), 0);
    audio.play(SoundKind::Key);
    wait_for("first voice", || count(&log) == 1);
    assert_eq!(log.opens.load(Ordering::SeqCst), 1);
    std::thread::sleep(Duration::from_millis(60));
    audio.play(SoundKind::Space);
    wait_for("second voice", || count(&log) == 2);
    assert_eq!(log.opens.load(Ordering::SeqCst), 1, "device is reused");
}

#[test]
fn preopen_opens_without_playing() {
    let (audio, log) = engine(Duration::from_secs(30));
    audio.preopen();
    wait_for("open", || log.opens.load(Ordering::SeqCst) == 1);
    assert_eq!(count(&log), 0);
}

#[test]
fn device_closes_after_silence_and_reopens() {
    let (audio, log) = engine(Duration::from_millis(80));
    audio.play(SoundKind::Bell);
    wait_for("open", || log.opens.load(Ordering::SeqCst) == 1);
    wait_for("idle close", || log.closes.load(Ordering::SeqCst) == 1);
    std::thread::sleep(Duration::from_millis(120)); // past the bell throttle
    audio.play(SoundKind::Bell);
    wait_for("reopen", || log.opens.load(Ordering::SeqCst) == 2);
}

#[test]
fn play_does_not_block_the_caller() {
    struct Slow(Arc<Log>);
    impl Backend for Slow {
        fn open(&mut self) -> Result<Box<dyn Output>, String> {
            std::thread::sleep(Duration::from_millis(400));
            Fake(self.0.clone()).open()
        }
    }
    let log = Arc::new(Log::default());
    let audio = Audio::with_backend(Slow(log.clone()), Duration::from_secs(30));
    let t = Instant::now();
    for _ in 0..200 {
        audio.play(SoundKind::Key);
    }
    audio.preopen();
    assert!(
        t.elapsed() < Duration::from_millis(100),
        "play() blocked: {:?}",
        t.elapsed()
    );
}

#[test]
fn key_repeat_is_limited_to_12_per_second() {
    let (audio, log) = engine(Duration::from_secs(30));
    for _ in 0..40 {
        audio.play(SoundKind::Key);
    }
    wait_for("12 voices", || count(&log) >= 12);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(count(&log), 12);
}

#[test]
fn bell_is_not_subject_to_the_key_limiter() {
    let (audio, log) = engine(Duration::from_secs(30));
    for _ in 0..13 {
        audio.play(SoundKind::Key);
    }
    wait_for("12 keys", || count(&log) == 12);
    audio.play(SoundKind::Bell);
    wait_for("bell", || count(&log) == 13);
}

#[test]
fn mute_silences_typing_but_not_the_bell() {
    let (audio, log) = engine(Duration::from_secs(30));
    audio.set_muted(true);
    audio.play(SoundKind::Key);
    audio.play(SoundKind::Return);
    audio.play(SoundKind::Bell);
    wait_for("bell", || count(&log) == 1);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(count(&log), 1);
    audio.set_muted(false);
    audio.play(SoundKind::Backspace);
    wait_for("backspace", || count(&log) == 2);
}

#[test]
fn volume_scales_gain_and_zero_is_silent() {
    let (audio, log) = engine(Duration::from_secs(30));
    audio.set_volume(1.0);
    audio.play(SoundKind::Bell);
    wait_for("loud", || count(&log) == 1);
    std::thread::sleep(Duration::from_millis(120)); // past the bell throttle
    audio.set_volume(0.0);
    audio.play(SoundKind::Bell);
    audio.set_volume(f32::NAN);
    audio.set_volume(9.0); // clamps to 1.0
    audio.play(SoundKind::Bell);
    wait_for("clamped", || count(&log) == 2);
    for v in log.voices.lock().unwrap().iter() {
        // gain = volume * variation in 0.79..=1.26
        assert!((0.79..=1.26).contains(&v.gain), "gain {}", v.gain);
        assert!((0.96..=1.04).contains(&v.step));
    }
}

#[test]
fn bell_strength_picks_longer_sounds() {
    let (audio, log) = engine(Duration::from_secs(30));
    audio.set_bell_strength(BellStrength::Soft);
    audio.play(SoundKind::Bell);
    std::thread::sleep(Duration::from_millis(120)); // past the bell throttle
    audio.set_bell_strength(BellStrength::Strong);
    audio.play(SoundKind::Bell);
    wait_for("two bells", || count(&log) == 2);
    let v = log.voices.lock().unwrap();
    assert!(v[0].samples.len() < v[1].samples.len());
}

#[test]
fn stale_typing_sounds_are_dropped_after_a_slow_open() {
    struct Slow(Arc<Log>);
    impl Backend for Slow {
        fn open(&mut self) -> Result<Box<dyn Output>, String> {
            std::thread::sleep(Duration::from_millis(200));
            Fake(self.0.clone()).open()
        }
    }
    let log = Arc::new(Log::default());
    let audio = Audio::with_backend(Slow(log.clone()), Duration::from_secs(30));
    audio.play(SoundKind::Key); // waits 200 ms behind the open: stale
    wait_for("open", || log.opens.load(Ordering::SeqCst) == 1);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(count(&log), 0, "late key sound must be dropped");
    audio.play(SoundKind::Key);
    wait_for("fresh key", || count(&log) == 1);
}

#[test]
fn bells_are_throttled_to_one_per_100ms() {
    let (audio, log) = engine(Duration::from_secs(30));
    for _ in 0..20 {
        audio.play(SoundKind::Bell);
    }
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(count(&log), 1, "burst collapses to one bell");
    std::thread::sleep(Duration::from_millis(120));
    audio.play(SoundKind::Bell);
    wait_for("next bell", || count(&log) == 2);
}

/// Real device: time from `play` to the first callback holding the voice must be at most
/// 20 ms (FR-SND-2). Needs an output device, so it is not part of the normal run:
/// `cargo test -p inkterm-audio -- --ignored latency`.
#[test]
#[ignore = "needs a real audio output device"]
fn latency_enqueue_to_first_callback_is_within_20ms() {
    use inkterm_audio::device::DeviceOutput;

    let mut out = DeviceOutput::open().expect("audio device");
    let bank = inkterm_audio::bank::Bank::load();
    let samples = bank
        .samples(inkterm_audio::synth::Family::Key, 0)
        .unwrap()
        .clone();
    std::thread::sleep(Duration::from_millis(300)); // let the stream settle
    let mut worst = Duration::ZERO;
    for _ in 0..20 {
        out.reset_latency();
        out.start(Voice {
            samples: samples.clone(),
            step: 1.0,
            gain: 0.0, // measure without making noise
            enqueued: Some(Instant::now()),
        });
        let t = Instant::now();
        let lat = loop {
            if let Some(l) = out.last_latency() {
                break l;
            }
            assert!(t.elapsed() < Duration::from_secs(1), "voice never rendered");
            std::thread::sleep(Duration::from_micros(200));
        };
        println!("latency sample: {lat:?}");
        worst = worst.max(lat);
        std::thread::sleep(Duration::from_millis(80));
    }
    println!("worst enqueue -> callback latency: {worst:?}");
    assert!(worst <= Duration::from_millis(20), "latency {worst:?}");
}

#[test]
fn healthy_recovers_after_a_bell_retries_the_device() {
    struct Flaky(Arc<AtomicUsize>);
    impl Backend for Flaky {
        fn open(&mut self) -> Result<Box<dyn Output>, String> {
            if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
                Err("no device yet".into())
            } else {
                Ok(Box::new(FakeOut(Arc::new(Log::default()))))
            }
        }
    }
    let opens = Arc::new(AtomicUsize::new(0));
    let audio = Audio::with_backend(Flaky(opens.clone()), Duration::from_secs(30));
    audio.play(SoundKind::Bell);
    wait_for("failed open", || !audio.healthy());
    // Past the retry pause, a pre-open (what the app does after a failed bell) succeeds.
    std::thread::sleep(Duration::from_millis(2100));
    audio.preopen();
    wait_for("recovery", || audio.healthy());
    assert_eq!(opens.load(Ordering::SeqCst), 2);
}
