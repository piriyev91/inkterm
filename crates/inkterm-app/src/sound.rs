//! Sound wiring (FR-SND): one audio engine per application, created lazily, fed by user key
//! presses and the bell. The engine itself (`inkterm-audio`) throttles, drops stale sounds and
//! closes the device when idle; this module decides *whether* and *what* to play.

use inkterm_audio::{Audio, BellStrength, SoundKind};
use std::cell::{Cell, RefCell};
use winit::keyboard::{Key as WKey, NamedKey as WNamed};

/// The part of the audio engine the app drives; a fake stands in for it in tests.
pub(crate) trait Player {
    fn play(&self, kind: SoundKind);
    fn preopen(&self);
    fn set_volume(&self, volume: f32);
    fn set_bell_strength(&self, strength: BellStrength);
    fn set_muted(&self, muted: bool);
    /// The device works (`false` after it failed to open).
    fn healthy(&self) -> bool;
}

impl Player for Audio {
    fn play(&self, kind: SoundKind) {
        Audio::play(self, kind);
    }
    fn preopen(&self) {
        Audio::preopen(self);
    }
    fn set_volume(&self, volume: f32) {
        Audio::set_volume(self, volume);
    }
    fn set_bell_strength(&self, strength: BellStrength) {
        Audio::set_bell_strength(self, strength);
    }
    fn set_muted(&self, muted: bool) {
        Audio::set_muted(self, muted);
    }
    fn healthy(&self) -> bool {
        Audio::healthy(self)
    }
}

/// `[sound]` and `[bell]` as the engine needs them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SoundConfig {
    /// `sound.enabled`: typing sounds.
    pub enabled: bool,
    /// `sound.volume` 0..1.
    pub volume: f32,
    /// `sound.mute_on_secure_input`.
    pub mute_on_secure: bool,
    /// `bell.audio`.
    pub bell_audio: bool,
    /// `bell.strength`.
    pub strength: BellStrength,
}

impl Default for SoundConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            volume: 0.5,
            mute_on_secure: true,
            bell_audio: false,
            strength: BellStrength::Medium,
        }
    }
}

impl SoundConfig {
    /// The sound settings of `o`.
    pub(crate) fn of(o: &crate::cli::Options) -> Self {
        Self {
            enabled: o.sound_enabled,
            volume: o.sound_volume,
            mute_on_secure: o.sound_mute_on_secure,
            bell_audio: o.bell_audio,
            strength: o.bell_strength,
        }
    }
}

type Factory = Box<dyn Fn() -> Option<Box<dyn Player>>>;

/// The application's sound front end. Main thread only (shared as `Rc`).
pub(crate) struct Sounds {
    make: Factory,
    player: RefCell<Option<Box<dyn Player>>>,
    config: Cell<SoundConfig>,
    /// Secure Keyboard Entry is applied (`SecureInput::applied`).
    secure: Cell<bool>,
}

impl Sounds {
    /// Front end over the real engine; nothing is created until [`Self::configure`] or the
    /// first bell needs it. `fallback` runs (on the audio thread) for a bell the device could
    /// not play.
    pub(crate) fn new(fallback: inkterm_audio::BellFallback) -> Self {
        Self::with_factory(Box::new(move || {
            let audio = Audio::new();
            audio.set_bell_fallback(fallback.clone());
            Some(Box::new(audio))
        }))
    }

    /// Front end whose engine comes from `make` (`None`: no engine could be made).
    pub(crate) fn with_factory(make: Factory) -> Self {
        Self {
            make,
            player: RefCell::new(None),
            config: Cell::new(SoundConfig::default()),
            secure: Cell::new(false),
        }
    }

    /// Whether the engine exists (it is created only when a sound can be wanted).
    #[cfg(test)]
    pub(crate) fn has_engine(&self) -> bool {
        self.player.borrow().is_some()
    }

    /// Makes the engine when absent; `false` when it cannot be made.
    fn ensure(&self) -> bool {
        let mut slot = self.player.borrow_mut();
        if slot.is_none() {
            *slot = (self.make)();
            if let Some(p) = slot.as_ref() {
                let c = self.config.get();
                p.set_volume(c.volume);
                p.set_bell_strength(c.strength);
                p.set_muted(self.muted(c));
            }
        }
        slot.is_some()
    }

    fn muted(&self, c: SoundConfig) -> bool {
        c.mute_on_secure && self.secure.get()
    }

    /// Applies the configuration (start-up and every live reload). The engine is created only
    /// when typing sounds or the audible bell are on; the device opens ahead when typing
    /// sounds turn on.
    pub(crate) fn configure(&self, new: SoundConfig) {
        let old = self.config.replace(new);
        if !new.enabled && !new.bell_audio {
            // Nothing can sound: release the engine; a later bell recreates it.
            *self.player.borrow_mut() = None;
            return;
        }
        if !self.ensure() {
            return;
        }
        if let Some(p) = self.player.borrow().as_ref() {
            p.set_volume(new.volume);
            p.set_bell_strength(new.strength);
            p.set_muted(self.muted(new));
            if new.enabled && !old.enabled {
                p.preopen();
            }
        }
    }

    /// Secure Keyboard Entry changed (`applied`); mutes the typing sounds when configured.
    pub(crate) fn set_secure(&self, applied: bool) {
        if self.secure.replace(applied) == applied {
            return;
        }
        if let Some(p) = self.player.borrow().as_ref() {
            p.set_muted(self.muted(self.config.get()));
        }
    }

    /// A user key press produced `kind`: plays it when typing sounds are on and not muted.
    pub(crate) fn key(&self, kind: SoundKind) {
        let c = self.config.get();
        if !c.enabled || self.muted(c) {
            return;
        }
        if let Some(p) = self.player.borrow().as_ref() {
            p.play(kind);
        }
    }

    /// BEL: plays the bell regardless of `sound.enabled`. `false` when no engine could be
    /// made or the device is known not to work, so the caller falls back to the system beep.
    /// (A bell that finds the device broken for the first time is reported through the
    /// engine's fallback callback instead.)
    pub(crate) fn bell(&self) -> bool {
        if !self.ensure() {
            return false;
        }
        let slot = self.player.borrow();
        let Some(p) = slot.as_ref() else {
            return false;
        };
        if !p.healthy() {
            // Retry the device in the background (the engine keeps its own backoff).
            p.preopen();
            return false;
        }
        p.play(SoundKind::Bell);
        true
    }
}

/// The sound of a user key press, or `None` (modifier-only, dead, named navigation keys,
/// control characters). `cmd` and `ctrl` silence the key: Cmd keys are shortcuts, Ctrl keys
/// are control characters; Option keys type printable characters and sound like any key.
pub(crate) fn kind_for_key(key: &WKey, cmd: bool, ctrl: bool) -> Option<SoundKind> {
    if cmd || ctrl {
        return None;
    }
    match key {
        WKey::Named(WNamed::Space) => Some(SoundKind::Space),
        WKey::Named(WNamed::Enter) => Some(SoundKind::Return),
        WKey::Named(WNamed::Backspace) => Some(SoundKind::Backspace),
        WKey::Character(s) if s.as_str() == " " => Some(SoundKind::Space),
        WKey::Character(s) if !s.is_empty() && !s.chars().any(char::is_control) => {
            Some(SoundKind::Key)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use winit::keyboard::SmolStr;

    #[derive(Default)]
    struct Log {
        plays: RefCell<Vec<SoundKind>>,
        preopens: Cell<u32>,
        muted: Cell<bool>,
        unhealthy: Cell<bool>,
        volume: Cell<f32>,
        strength: Cell<Option<BellStrength>>,
    }

    struct Fake(Rc<Log>);

    impl Player for Fake {
        fn play(&self, kind: SoundKind) {
            self.0.plays.borrow_mut().push(kind);
        }
        fn preopen(&self) {
            self.0.preopens.set(self.0.preopens.get() + 1);
        }
        fn set_volume(&self, volume: f32) {
            self.0.volume.set(volume);
        }
        fn set_bell_strength(&self, strength: BellStrength) {
            self.0.strength.set(Some(strength));
        }
        fn set_muted(&self, muted: bool) {
            self.0.muted.set(muted);
        }
        fn healthy(&self) -> bool {
            !self.0.unhealthy.get()
        }
    }

    /// A front end over a fake engine, the engine log and the count of engines made.
    fn rig() -> (Sounds, Rc<Log>, Rc<Cell<u32>>) {
        let log = Rc::new(Log::default());
        let made = Rc::new(Cell::new(0));
        let (l, m) = (Rc::clone(&log), Rc::clone(&made));
        let s = Sounds::with_factory(Box::new(move || {
            m.set(m.get() + 1);
            Some(Box::new(Fake(Rc::clone(&l))))
        }));
        (s, log, made)
    }

    fn ch(s: &str) -> WKey {
        WKey::Character(SmolStr::new(s))
    }

    #[test]
    fn key_to_sound_table() {
        let table: &[(WKey, bool, bool, Option<SoundKind>)] = &[
            (ch("a"), false, false, Some(SoundKind::Key)),
            (ch("A"), false, false, Some(SoundKind::Key)),
            (ch("1"), false, false, Some(SoundKind::Key)),
            (ch("\u{e5}"), false, false, Some(SoundKind::Key)), // Option+a
            (ch("\u{44f}"), false, false, Some(SoundKind::Key)),
            (
                WKey::Named(WNamed::Space),
                false,
                false,
                Some(SoundKind::Space),
            ),
            (ch(" "), false, false, Some(SoundKind::Space)),
            (
                WKey::Named(WNamed::Enter),
                false,
                false,
                Some(SoundKind::Return),
            ),
            (
                WKey::Named(WNamed::Backspace),
                false,
                false,
                Some(SoundKind::Backspace),
            ),
            // Cmd never plays, with any key.
            (ch("c"), true, false, None),
            (WKey::Named(WNamed::Enter), true, false, None),
            (WKey::Named(WNamed::Backspace), true, false, None),
            (WKey::Named(WNamed::Space), true, false, None),
            // Ctrl keys are control characters.
            (ch("c"), false, true, None),
            (ch("\u{3}"), false, false, None),
            // Navigation, function, editing and modifier keys.
            (WKey::Named(WNamed::ArrowLeft), false, false, None),
            (WKey::Named(WNamed::ArrowUp), false, false, None),
            (WKey::Named(WNamed::F1), false, false, None),
            (WKey::Named(WNamed::F12), false, false, None),
            (WKey::Named(WNamed::Escape), false, false, None),
            (WKey::Named(WNamed::Tab), false, false, None),
            (WKey::Named(WNamed::Delete), false, false, None),
            (WKey::Named(WNamed::Home), false, false, None),
            (WKey::Named(WNamed::Shift), false, false, None),
            (WKey::Named(WNamed::Alt), false, false, None),
            (WKey::Dead(Some('`')), false, false, None),
            (
                WKey::Unidentified(winit::keyboard::NativeKey::Unidentified),
                false,
                false,
                None,
            ),
        ];
        for (key, cmd, ctrl, want) in table {
            assert_eq!(
                kind_for_key(key, *cmd, *ctrl),
                *want,
                "{key:?} cmd={cmd} ctrl={ctrl}"
            );
        }
    }

    #[test]
    fn mute_matrix() {
        for enabled in [false, true] {
            for secure in [false, true] {
                for mute_on_secure in [false, true] {
                    let (s, log, _) = rig();
                    s.configure(SoundConfig {
                        enabled,
                        mute_on_secure,
                        ..SoundConfig::default()
                    });
                    s.set_secure(secure);
                    s.key(SoundKind::Key);
                    let played = !log.plays.borrow().is_empty();
                    let want = enabled && !(secure && mute_on_secure);
                    assert_eq!(
                        played, want,
                        "enabled={enabled} secure={secure} mute_on_secure={mute_on_secure}"
                    );
                    if s.has_engine() {
                        assert_eq!(log.muted.get(), secure && mute_on_secure);
                    }
                }
            }
        }
    }

    #[test]
    fn mute_follows_live_changes() {
        let (s, log, _) = rig();
        s.configure(SoundConfig {
            enabled: true,
            ..SoundConfig::default()
        });
        s.set_secure(true);
        assert!(log.muted.get());
        // Turning the option off un-mutes at once; secure input is still on.
        s.configure(SoundConfig {
            enabled: true,
            mute_on_secure: false,
            ..SoundConfig::default()
        });
        assert!(!log.muted.get());
        s.key(SoundKind::Return);
        assert_eq!(*log.plays.borrow(), [SoundKind::Return]);
    }

    #[test]
    fn bell_plays_with_sound_disabled() {
        let (s, log, made) = rig();
        s.configure(SoundConfig {
            enabled: false,
            bell_audio: true,
            strength: BellStrength::Strong,
            ..SoundConfig::default()
        });
        assert_eq!(made.get(), 1);
        assert_eq!(log.strength.get(), Some(BellStrength::Strong));
        assert!(s.bell());
        assert_eq!(*log.plays.borrow(), [SoundKind::Bell]);
        // Typing sounds stay off, and the bell survives a secure-input mute.
        s.key(SoundKind::Key);
        s.set_secure(true);
        assert!(s.bell());
        assert_eq!(*log.plays.borrow(), [SoundKind::Bell, SoundKind::Bell]);
        assert_eq!(log.preopens.get(), 0, "no pre-open without typing sounds");
    }

    #[test]
    fn engine_dropped_when_both_turn_off() {
        let (s, _, made) = rig();
        s.configure(SoundConfig {
            enabled: true,
            ..SoundConfig::default()
        });
        assert!(s.has_engine());
        s.configure(SoundConfig::default());
        assert!(!s.has_engine());
        // A bell recreates it lazily.
        assert!(s.bell());
        assert_eq!(made.get(), 2);
    }

    #[test]
    fn bell_falls_back_when_device_failed() {
        let (s, log, _) = rig();
        s.configure(SoundConfig {
            bell_audio: true,
            ..SoundConfig::default()
        });
        log.unhealthy.set(true);
        assert!(!s.bell());
        assert!(log.plays.borrow().is_empty());
        assert_eq!(log.preopens.get(), 1, "a failed bell retries the device");
        log.unhealthy.set(false);
        assert!(s.bell());
    }

    #[test]
    fn no_engine_when_both_off() {
        let (s, log, made) = rig();
        s.configure(SoundConfig::default());
        s.set_secure(true);
        s.key(SoundKind::Key);
        assert_eq!(made.get(), 0);
        assert!(!s.has_engine());
        assert!(log.plays.borrow().is_empty());
    }

    #[test]
    fn preopen_when_sound_turns_on() {
        let (s, log, made) = rig();
        s.configure(SoundConfig {
            enabled: true,
            volume: 0.25,
            ..SoundConfig::default()
        });
        assert_eq!((made.get(), log.preopens.get()), (1, 1));
        assert!((log.volume.get() - 0.25).abs() < f32::EPSILON);
        // The same state again does not pre-open twice; off then on does.
        s.configure(SoundConfig {
            enabled: true,
            volume: 0.75,
            ..SoundConfig::default()
        });
        assert_eq!(log.preopens.get(), 1);
        assert!((log.volume.get() - 0.75).abs() < f32::EPSILON);
        s.configure(SoundConfig::default());
        s.key(SoundKind::Key);
        assert!(log.plays.borrow().is_empty(), "off at once on reload");
        s.configure(SoundConfig {
            enabled: true,
            ..SoundConfig::default()
        });
        assert_eq!(
            (made.get(), log.preopens.get()),
            (2, 2),
            "engine recreated, pre-opened"
        );
    }

    #[test]
    fn bell_falls_back_when_no_engine() {
        let s = Sounds::with_factory(Box::new(|| None));
        assert!(!s.bell());
    }
}
