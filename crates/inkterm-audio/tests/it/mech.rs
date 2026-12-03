//! Mechanical-pack engine behaviour against a fake output (sound-pack.md section 5, engine
//! half): key-up pairing, up gain, repeat-only rate limit, landing ticks, live pack switch and
//! the Settings sample phrase. No audio device is touched.
//!
//! Most tests use the `alpha` class; every class has recorded samples (D176).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use inkterm_audio::bank::{Bank, Slot};
use inkterm_audio::{
    Audio, Backend, MAX_PRESSED, MechClass, Output, Pack, SoundKind, UP_GAIN, Voice, VoiceClass,
};

#[derive(Default)]
struct Log {
    opens: AtomicUsize,
    voices: Mutex<Vec<(Instant, Voice)>>,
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
        self.0.voices.lock().unwrap().push((Instant::now(), voice));
    }
}

/// An engine whose cold start (device open, bank load) is already paid: the first sound of a
/// test must not go stale (50 ms) behind it on a loaded machine. The silent warm-up voice is
/// removed from the log.
fn engine() -> (Audio, Arc<Log>) {
    let log = Arc::new(Log::default());
    let audio = Audio::with_backend(Fake(log.clone()), Duration::from_secs(30));
    audio.set_warm(true);
    wait_for("warm-up", || count(&log) == 1);
    log.voices.lock().unwrap().clear();
    (audio, log)
}

fn settle() {
    std::thread::sleep(Duration::from_millis(120));
}

fn count(log: &Log) -> usize {
    log.voices.lock().unwrap().len()
}

fn of_class(log: &Log, class: VoiceClass) -> usize {
    log.voices
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, v)| v.class == class)
        .count()
}

fn wait_for(what: &str, cond: impl Fn() -> bool) {
    let t = Instant::now();
    while !cond() {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Whether the recorded pack has samples for a class (the others are silent for now).
fn has_samples(class: MechClass) -> bool {
    Bank::load().variants(Slot::Mech { class, up: false }) > 0
}

const ALPHA: MechClass = MechClass::Alpha;

#[test]
fn mech_key_up_pairing_down_then_up() {
    let (audio, log) = engine();
    audio.key_down(7, ALPHA, false);
    audio.key_up(7);
    wait_for("down and up", || count(&log) == 2);
    assert_eq!(of_class(&log, VoiceClass::Down), 1);
    assert_eq!(of_class(&log, VoiceClass::Up), 1);
    // The release is consumed: a second up for the same code is silent.
    audio.key_up(7);
    settle();
    assert_eq!(count(&log), 2);
}

#[test]
fn mech_key_up_pairing_unseen_code_is_silent() {
    let (audio, log) = engine();
    audio.key_up(42); // a press in another app
    settle();
    assert_eq!(count(&log), 0);
}

#[test]
fn mech_key_up_pairing_muted_down_has_no_up() {
    let (audio, log) = engine();
    audio.set_muted(true);
    audio.key_down(3, ALPHA, false);
    audio.set_muted(false);
    audio.key_up(3);
    settle();
    assert_eq!(count(&log), 0, "the down was muted, so its up is silent");
}

#[test]
fn mech_key_up_pairing_rate_limited_down_has_no_up() {
    let (audio, log) = engine();
    for code in 0..13 {
        audio.key_down(code, ALPHA, true);
    }
    wait_for("12 downs", || count(&log) == 12);
    settle();
    assert_eq!(count(&log), 12, "the 13th auto-repeat press was limited");
    audio.key_up(12); // the limited one
    settle();
    assert_eq!(count(&log), 12);
    audio.key_up(0);
    wait_for("up of a played down", || count(&log) == 13);
}

#[test]
fn mech_key_up_pairing_stale_down_has_no_up() {
    struct Slow(Arc<Log>);
    impl Backend for Slow {
        fn open(&mut self) -> Result<Box<dyn Output>, String> {
            std::thread::sleep(Duration::from_millis(200));
            Fake(self.0.clone()).open()
        }
    }
    let log = Arc::new(Log::default());
    let audio = Audio::with_backend(Slow(log.clone()), Duration::from_secs(30));
    audio.key_down(9, ALPHA, false); // waits 200 ms behind the open: stale, dropped
    wait_for("open", || log.opens.load(Ordering::SeqCst) == 1);
    audio.key_up(9);
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(count(&log), 0, "stale down dropped, so no up");
}

#[test]
fn mech_key_up_pairing_two_second_repeat_plays_at_most_25_downs_and_one_up() {
    let (audio, log) = engine();
    audio.key_down(5, ALPHA, false);
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(2) {
        audio.key_down(5, ALPHA, true);
        std::thread::sleep(Duration::from_millis(33));
    }
    audio.key_up(5);
    settle();
    let downs = of_class(&log, VoiceClass::Down);
    assert!(
        (12..=25).contains(&downs),
        "{downs} downs in 2 s of auto-repeat"
    );
    assert_eq!(of_class(&log, VoiceClass::Up), 1, "exactly one up");
}

#[test]
fn mech_key_up_pairing_clear_pressed_empties_the_table() {
    let (audio, log) = engine();
    audio.key_down(1, ALPHA, false);
    audio.key_down(2, ALPHA, false);
    audio.clear_pressed();
    audio.key_up(1);
    audio.key_up(2);
    settle();
    assert_eq!(count(&log), 2, "two downs, no ups after clear_pressed");
    assert_eq!(of_class(&log, VoiceClass::Up), 0);
}

#[test]
fn mech_key_up_pairing_tracks_32_of_33_concurrent_presses() {
    let (audio, log) = engine();
    let n = MAX_PRESSED as u32 + 1;
    for code in 0..n {
        audio.key_down(code, ALPHA, false);
    }
    wait_for("all downs", || {
        of_class(&log, VoiceClass::Down) == n as usize
    });
    for code in 0..n {
        audio.key_up(code);
    }
    wait_for("32 ups", || of_class(&log, VoiceClass::Up) == MAX_PRESSED);
    settle();
    assert_eq!(of_class(&log, VoiceClass::Up), MAX_PRESSED);
}

#[test]
fn mech_key_up_pairing_caps_lock_is_a_down_only_tap() {
    // The app sends every Caps Lock event (Pressed and Released) as `key_tap`. The tap is
    // never entered in the pressed table, so no up can follow, whatever code arrives later.
    let (audio, log) = engine();
    audio.key_tap(MechClass::Modifier); // Caps Lock turned on
    audio.key_up(57); // macOS never reports a physical release; a stray one is silent
    audio.key_tap(MechClass::Modifier); // Caps Lock turned off
    audio.key_up(57);
    wait_for("two downs", || count(&log) == 2);
    settle();
    assert_eq!(of_class(&log, VoiceClass::Down), 2);
    assert_eq!(of_class(&log, VoiceClass::Up), 0);
}

#[test]
fn mech_up_gain_is_minus_6_db_under_the_down() {
    assert!((UP_GAIN - 10f32.powf(-6.0 / 20.0)).abs() < 1e-4);
    let (audio, log) = engine();
    audio.set_volume(1.0);
    for _ in 0..30 {
        audio.key_down(1, ALPHA, false);
        audio.key_up(1);
        settle_short();
    }
    wait_for("60 voices", || count(&log) == 60);
    let lo = 10f32.powf(-2.0 / 20.0);
    let hi = 10f32.powf(2.0 / 20.0);
    for (_, v) in log.voices.lock().unwrap().iter() {
        match v.class {
            VoiceClass::Down => assert!((lo..=hi).contains(&v.gain), "down gain {}", v.gain),
            VoiceClass::Up => assert!(
                ((lo * UP_GAIN)..=(hi * UP_GAIN)).contains(&v.gain),
                "up gain {}",
                v.gain
            ),
            other => panic!("unexpected {other:?}"),
        }
        assert!((0.96..=1.04).contains(&v.step), "pitch jitter");
    }
}

fn settle_short() {
    std::thread::sleep(Duration::from_millis(3));
}

#[test]
fn rate_limit_repeat_only_mechanical() {
    let (audio, log) = engine();
    // Distinct first presses, each down + up, far above 12 per second: nothing is dropped.
    for code in 0..20 {
        audio.key_down(code, ALPHA, false);
        audio.key_up(code);
    }
    wait_for("40 voices", || count(&log) == 40);
    // Auto-repeat downs are capped at 12 per second.
    for _ in 0..30 {
        audio.key_down(100, ALPHA, true);
    }
    wait_for("12 repeats", || count(&log) >= 52);
    settle();
    assert_eq!(count(&log), 52);
    // Land is not counted by the limiter (and the limiter does not block it).
    audio.play_land(1.0);
    wait_for("land", || count(&log) == 53);
    // A first press and its up still play while the limiter is saturated.
    audio.key_down(200, ALPHA, false);
    audio.key_up(200);
    wait_for("down and up", || count(&log) == 55);
}

#[test]
fn rate_limit_repeat_only_typewriter() {
    let (audio, log) = engine();
    audio.set_pack(Pack::Typewriter);
    for _ in 0..40 {
        audio.play(SoundKind::Key);
    }
    wait_for("40 first presses", || count(&log) == 40);
    for _ in 0..30 {
        audio.play_with(SoundKind::Space, true);
    }
    wait_for("12 repeats", || count(&log) >= 52);
    settle();
    assert_eq!(count(&log), 52);
    audio.play_land(1.0);
    wait_for("land", || count(&log) == 53);
}

#[test]
fn mech_land_uses_pack() {
    let bank = Bank::load();
    let samples_of = |slot: Slot| -> Vec<Arc<[f32]>> {
        (0..bank.variants(slot))
            .map(|i| bank.samples(slot, i).unwrap().clone())
            .collect()
    };
    let alpha_up = samples_of(Slot::Mech {
        class: ALPHA,
        up: true,
    });
    let paper = samples_of(Slot::Synth(inkterm_audio::synth::Family::Land));
    assert!(!alpha_up.is_empty() && !paper.is_empty());
    let (audio, log) = engine();
    audio.set_volume(1.0);
    audio.set_pack(Pack::Mechanical);
    audio.play_land(1.0);
    wait_for("mechanical land", || count(&log) == 1);
    settle();
    audio.set_pack(Pack::Typewriter);
    audio.play_land(0.5);
    wait_for("typewriter land", || count(&log) == 2);
    let voices = log.voices.lock().unwrap();
    let (mech, tw) = (&voices[0].1, &voices[1].1);
    assert_eq!(mech.class, VoiceClass::Land);
    assert!(
        alpha_up
            .iter()
            .any(|s| Arc::ptr_eq(s, &mech.samples) || s[..] == mech.samples[..])
    );
    assert!(paper.iter().any(|s| s[..] == tw.samples[..]));
    // FR-FX-6 level: volume x 0.25 x impact, jitter +-2 dB; no extra -6 dB on the up set.
    let lo = 10f32.powf(-2.0 / 20.0);
    let hi = 10f32.powf(2.0 / 20.0);
    assert!(
        ((0.25 * lo)..=(0.25 * hi)).contains(&mech.gain),
        "{}",
        mech.gain
    );
    assert!(
        ((0.125 * lo)..=(0.125 * hi)).contains(&tw.gain),
        "{}",
        tw.gain
    );
}

#[test]
fn mech_land_impact_is_clamped_and_muted_with_typing() {
    let (audio, log) = engine();
    audio.set_volume(1.0);
    audio.play_land(0.0); // clamps to 0.2
    audio.play_land(f32::NAN);
    wait_for("two ticks", || count(&log) == 2);
    let lo = 10f32.powf(-2.0 / 20.0);
    let hi = 10f32.powf(2.0 / 20.0);
    for (_, v) in log.voices.lock().unwrap().iter() {
        assert!(((0.05 * lo)..=(0.05 * hi)).contains(&v.gain), "{}", v.gain);
    }
    audio.set_muted(true);
    audio.play_land(1.0);
    settle();
    assert_eq!(count(&log), 2, "muted with the typing sounds");
}

#[test]
fn mech_pack_switch_live() {
    let (audio, log) = engine();
    audio.set_pack(Pack::Typewriter);
    audio.key_down(1, ALPHA, false); // the typewriter pack has no mechanical downs
    audio.play(SoundKind::Key);
    wait_for("typewriter key", || count(&log) == 1);
    settle();
    assert_eq!(count(&log), 1);
    audio.set_pack(Pack::Mechanical);
    audio.key_down(2, ALPHA, false);
    wait_for("mechanical down", || count(&log) == 2);
    // A release after a switch to typewriter still plays its up (the table decides).
    audio.set_pack(Pack::Typewriter);
    audio.key_up(2);
    wait_for("up", || count(&log) == 3);
    assert_eq!(
        log.opens.load(Ordering::SeqCst),
        1,
        "the device is not reopened"
    );
    assert_eq!(audio.pack(), Pack::Typewriter);
}

#[test]
fn play_sample_plays_the_phrase_with_the_given_pack_and_volume() {
    for pack in [Pack::Mechanical, Pack::Typewriter] {
        let (audio, log) = engine();
        audio.set_volume(0.1);
        audio.set_pack(match pack {
            Pack::Mechanical => Pack::Typewriter,
            Pack::Typewriter => Pack::Mechanical,
        });
        audio.play_sample(pack, 1.0);
        let strokes_with_sound =
            |classes: &[MechClass]| classes.iter().filter(|&&c| has_samples(c)).count();
        let expected = match pack {
            // ls -la + Return: 5 alpha, 1 space, 1 enter, each with an up.
            Pack::Mechanical => {
                2 * (strokes_with_sound(&[ALPHA; 5])
                    + strokes_with_sound(&[MechClass::Space, MechClass::Enter]))
            }
            Pack::Typewriter => 7,
        };
        let started = Instant::now();
        wait_for("phrase", || count(&log) == expected);
        let v = log.voices.lock().unwrap();
        let span = v.last().unwrap().0 - v.first().unwrap().0;
        match pack {
            Pack::Typewriter => {
                assert!(v.iter().all(|(_, x)| x.class == VoiceClass::Down), "no ups");
                // Seven strokes 120 ms apart (6 x 120 = 720 ms scheduled). The bound is
                // measured on wall-clock voice starts, so it leaves 70 ms for scheduler
                // jitter under a loaded machine (parallel `just check`).
                assert!(span >= Duration::from_millis(650), "{span:?}");
                assert!(started.elapsed() < Duration::from_millis(1500));
            }
            Pack::Mechanical => {
                assert!(v.iter().any(|(_, x)| x.class == VoiceClass::Up));
                // The last alpha stroke (index 5 is Return, unresolved classes are silent):
                // strokes are 120 ms apart and each up follows its down by 70 ms.
                // (Wall-clock starts: 50 ms of slack for a loaded machine.)
                assert!(span >= Duration::from_millis(350), "{span:?}");
            }
        }
        // The given volume (1.0), not the configured 0.1.
        let down = v.iter().find(|(_, x)| x.class == VoiceClass::Down).unwrap();
        assert!(down.1.gain > 0.5, "gain {}", down.1.gain);
    }
}

#[test]
fn play_sample_respects_the_secure_input_mute_and_is_independent_of_the_table() {
    let (audio, log) = engine();
    audio.set_muted(true);
    audio.play_sample(Pack::Typewriter, 1.0);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(count(&log), 0);
    audio.set_muted(false);
    // A real held key keeps its table entry while the sample plays.
    audio.key_down(11, ALPHA, false);
    audio.play_sample(Pack::Typewriter, 1.0);
    wait_for("phrase", || count(&log) == 8);
    audio.key_up(11);
    wait_for("up", || count(&log) == 9);
}

#[test]
fn key_tap_is_silent_with_the_typewriter_pack() {
    let (audio, log) = engine();
    audio.set_pack(Pack::Typewriter);
    audio.key_tap(ALPHA);
    settle();
    assert_eq!(count(&log), 0);
}

#[test]
fn rapid_sample_calls_leave_at_most_one_phrase() {
    let (audio, log) = engine();
    for _ in 0..10 {
        audio.play_sample(Pack::Typewriter, 1.0);
    }
    std::thread::sleep(Duration::from_millis(1500));
    // Each call's first stroke is due at once and plays before the next call replaces the
    // phrase (9 of them); only the last phrase then runs to its 7 strokes: 16, never 70.
    assert!(count(&log) <= 16, "{} strokes", count(&log));
}

#[test]
fn clear_pressed_drops_a_pending_sample_phrase() {
    let (audio, log) = engine();
    audio.play_sample(Pack::Typewriter, 1.0);
    wait_for("first stroke", || count(&log) >= 1);
    audio.clear_pressed();
    std::thread::sleep(Duration::from_millis(1000));
    assert!(count(&log) < 7);
}

#[test]
fn sample_first_stroke_survives_a_slow_cold_open() {
    struct Slow(Arc<Log>);
    impl Backend for Slow {
        fn open(&mut self) -> Result<Box<dyn Output>, String> {
            std::thread::sleep(Duration::from_millis(200));
            Fake(self.0.clone()).open()
        }
    }
    let log = Arc::new(Log::default());
    let audio = Audio::with_backend(Slow(log.clone()), Duration::from_secs(30));
    audio.play_sample(Pack::Typewriter, 1.0);
    wait_for("whole phrase", || count(&log) == 7);
}

#[test]
fn failed_down_clears_a_stale_pressed_entry() {
    let (audio, log) = engine();
    audio.key_down(4, ALPHA, false);
    wait_for("down", || count(&log) == 1);
    // The release is lost; the next first press of the same code fails (volume 0).
    audio.set_volume(0.0);
    audio.key_down(4, ALPHA, false);
    settle();
    audio.set_volume(0.5);
    audio.key_up(4);
    settle();
    assert_eq!(of_class(&log, VoiceClass::Up), 0);
}
