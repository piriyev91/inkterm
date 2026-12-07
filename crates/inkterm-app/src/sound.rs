//! Sound wiring (FR-SND): one audio engine per application, created lazily, fed by user key
//! presses and the bell. The engine itself (`inkterm-audio`) throttles, drops stale sounds and
//! closes the device when idle; this module decides *whether* and *what* to play.

use inkterm_audio::{Audio, BellStrength, MechClass, Pack, SoundKind};
use std::cell::{Cell, RefCell};
use winit::event::ElementState;
use winit::keyboard::{Key as WKey, NamedKey as WNamed, PhysicalKey};
use winit::platform::scancode::PhysicalKeyExtScancode as _;

/// The part of the audio engine the app drives; a fake stands in for it in tests.
pub(crate) trait Player {
    /// `repeat` marks an auto-repeat press (the engine's 12/s limiter counts only those).
    fn play(&self, kind: SoundKind, repeat: bool);
    /// A mechanical-pack key press (FR-SND-7); `code` is the physical key code.
    fn key_down(&self, code: u32, class: MechClass, repeat: bool);
    /// A mechanical-pack key release.
    fn key_up(&self, code: u32);
    /// A Caps Lock event: one modifier down, never an up (FR-SND-6).
    fn key_tap(&self, class: MechClass);
    /// Forget the pressed keys (focus loss, Secure Input, typing sounds off).
    fn clear_pressed(&self);
    /// The sound pack for later sounds (FR-SND-5).
    fn set_pack(&self, pack: Pack);
    fn preopen(&self);
    /// Keeps the audio path warm while typing sounds are on (D181).
    fn set_warm(&self, warm: bool);
    fn set_volume(&self, volume: f32);
    fn set_bell_strength(&self, strength: BellStrength);
    fn set_muted(&self, muted: bool);
    /// A clear-fall landing tick (FR-FX-6); `impact` is the impact factor 0.2..1.
    fn play_land(&self, impact: f32);
    /// The Settings "Play sample" button: the fixed phrase with `pack` at `volume` (FR-SND, D170).
    fn play_sample(&self, pack: Pack, volume: f32);
    /// The device works (`false` after it failed to open).
    fn healthy(&self) -> bool;
}

impl Player for Audio {
    fn play(&self, kind: SoundKind, repeat: bool) {
        Audio::play_with(self, kind, repeat);
    }
    fn key_down(&self, code: u32, class: MechClass, repeat: bool) {
        Audio::key_down(self, code, class, repeat);
    }
    fn key_up(&self, code: u32) {
        Audio::key_up(self, code);
    }
    fn key_tap(&self, class: MechClass) {
        Audio::key_tap(self, class);
    }
    fn clear_pressed(&self) {
        Audio::clear_pressed(self);
    }
    fn set_pack(&self, pack: Pack) {
        Audio::set_pack(self, pack);
    }
    fn preopen(&self) {
        Audio::preopen(self);
    }
    fn set_warm(&self, warm: bool) {
        Audio::set_warm(self, warm);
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
    fn play_sample(&self, pack: Pack, volume: f32) {
        Audio::play_sample(self, pack, volume);
    }
    fn play_land(&self, impact: f32) {
        Audio::play_land(self, impact);
    }
    fn healthy(&self) -> bool {
        Audio::healthy(self)
    }
}

/// `[sound]`, `[bell]` and `effects.sound` as the engine needs them.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches: typing sounds, secure-input mute, audible bell, landing ticks"
)]
pub(crate) struct SoundConfig {
    /// `sound.enabled`: typing sounds.
    pub enabled: bool,
    /// `sound.pack` (FR-SND-5).
    pub pack: Pack,
    /// `sound.volume` 0..1.
    pub volume: f32,
    /// `sound.mute_on_secure_input`.
    pub mute_on_secure: bool,
    /// `bell.audio`.
    pub bell_audio: bool,
    /// `bell.strength`.
    pub strength: BellStrength,
    /// `effects.sound`: clear-fall landing ticks (also need `enabled`).
    pub effects_sound: bool,
}

impl Default for SoundConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            pack: Pack::Mechanical,
            volume: 0.5,
            mute_on_secure: true,
            bell_audio: false,
            strength: BellStrength::Medium,
            effects_sound: true,
        }
    }
}

impl SoundConfig {
    /// The sound settings of `o`.
    pub(crate) fn of(o: &crate::cli::Options) -> Self {
        Self {
            enabled: o.sound_enabled,
            pack: o.sound_pack,
            volume: o.sound_volume,
            mute_on_secure: o.sound_mute_on_secure,
            bell_audio: o.bell_audio,
            strength: o.bell_strength,
            effects_sound: o.effects.sound,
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
    /// The quick bar's sound button is off for this session (D-FIX-25): typing sounds, landing
    /// ticks and the bell sound are silent. Not written to the config file.
    session_muted: Cell<bool>,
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
            session_muted: Cell::new(false),
        }
    }

    /// Whether the engine exists (it is created only when a sound can be wanted).
    #[cfg(test)]
    pub(crate) fn has_engine(&self) -> bool {
        self.player.borrow().is_some()
    }

    /// The engine exists and its device works (real-path test).
    #[cfg(test)]
    pub(crate) fn engine_healthy(&self) -> bool {
        self.player.borrow().as_ref().is_some_and(|p| p.healthy())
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
                p.set_pack(c.pack);
                p.set_muted(self.muted(c));
            }
        }
        slot.is_some()
    }

    fn muted(&self, c: SoundConfig) -> bool {
        self.session_muted.get() || (c.mute_on_secure && self.secure.get())
    }

    /// The quick bar's sound button (D-FIX-25): `true` mutes the typing sounds, the landing
    /// ticks and the bell sound until it is set back. A release that follows is silent.
    pub(crate) fn set_session_muted(&self, muted: bool) {
        if self.session_muted.replace(muted) == muted {
            return;
        }
        if let Some(p) = self.player.borrow().as_ref() {
            p.set_muted(self.muted(self.config.get()));
            if muted {
                p.clear_pressed();
            }
        }
    }

    /// The session mute of [`Self::set_session_muted`].
    pub(crate) fn session_muted(&self) -> bool {
        self.session_muted.get()
    }

    /// Applies the configuration (start-up and every live reload). The engine is created only
    /// when typing sounds or the audible bell are on; the device opens ahead when typing
    /// sounds turn on.
    pub(crate) fn configure(&self, new: SoundConfig) {
        let old = self.config.replace(new);
        if old.enabled && !new.enabled {
            // A release after typing sounds went off is silent (FR-SND-7).
            self.clear_pressed();
        }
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
            p.set_pack(new.pack);
            p.set_muted(self.muted(new));
            if new.enabled != old.enabled {
                p.set_warm(new.enabled);
            }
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
            if applied {
                // Secure Input started: a release that follows is silent (FR-SND-7).
                p.clear_pressed();
            }
        }
    }

    /// Forgets the pressed keys (the window lost key status; FR-SND-7).
    pub(crate) fn clear_pressed(&self) {
        if let Some(p) = self.player.borrow().as_ref() {
            p.clear_pressed();
        }
    }

    /// The typewriter pack's call site: a user key press produced `kind` (`repeat`: an
    /// auto-repeat press). Plays when typing sounds are on, the pack is `typewriter` (the
    /// mechanical pack sounds through [`Self::mech_event`]) and not muted.
    pub(crate) fn key(&self, kind: SoundKind, repeat: bool) {
        let c = self.config.get();
        if !c.enabled || c.pack != Pack::Typewriter || self.muted(c) {
            return;
        }
        if let Some(p) = self.player.borrow().as_ref() {
            p.play(kind, repeat);
        }
    }

    /// The mechanical pack's call site (FR-SND-6, D165): every `KeyboardInput` event, before
    /// any filter of `Win::key`; never `ModifiersChanged`. A press plays the class down, a
    /// release its up (the engine plays an up only for a down it started), Caps Lock taps a
    /// modifier down on Pressed and on Released and never an up.
    pub(crate) fn mech_event(
        &self,
        physical: PhysicalKey,
        logical: &WKey,
        state: ElementState,
        repeat: bool,
    ) {
        let c = self.config.get();
        if !c.enabled {
            return;
        }
        let slot = self.player.borrow();
        let Some(p) = slot.as_ref() else {
            return;
        };
        let Some(class) = mech_class(logical) else {
            return;
        };
        if matches!(logical, WKey::Named(WNamed::CapsLock)) {
            if c.pack == Pack::Mechanical && !self.muted(c) {
                p.key_tap(class);
            }
            return;
        }
        let code = physical_code(physical);
        match state {
            ElementState::Pressed => {
                if c.pack == Pack::Mechanical && !self.muted(c) {
                    p.key_down(code, class, repeat);
                }
            }
            // Whatever the pack is now: the engine ends only a stroke it started.
            ElementState::Released => p.key_up(code),
        }
    }

    /// `sound.enabled` (typing sounds on).
    pub(crate) fn typing_on(&self) -> bool {
        self.config.get().enabled
    }

    /// Muted by Secure Keyboard Entry with `sound.mute_on_secure_input`.
    pub(crate) fn muted_now(&self) -> bool {
        self.muted(self.config.get())
    }

    /// Whether a landing tick may sound now: typing sounds on, `effects.sound` on and not
    /// muted by Secure Keyboard Entry (FR-FX-6). The window gates (key window) are the
    /// caller's.
    pub(crate) fn land_allowed(&self) -> bool {
        let c = self.config.get();
        c.enabled && c.effects_sound && !self.muted(c)
    }

    /// A clear-fall landing tick of impact factor `impact` (FR-FX-6); silent unless
    /// [`Self::land_allowed`]. The 30 per second cap per window is the caller's.
    pub(crate) fn land(&self, impact: f32) {
        if !self.land_allowed() {
            return;
        }
        if let Some(p) = self.player.borrow().as_ref() {
            p.play_land(impact);
        }
    }

    /// The Settings "Play sample" button (D163, D170): one short phrase with the pack and volume
    /// shown in the window, even before they are written. The engine makes it silent while
    /// Secure Keyboard Entry mutes the typing sounds.
    pub(crate) fn play_sample(&self, pack: Pack, volume: f32) {
        if !self.ensure() {
            return;
        }
        if let Some(p) = self.player.borrow().as_ref() {
            p.play_sample(pack, volume);
        }
    }

    /// BEL: plays the bell regardless of `sound.enabled`. `false` when no engine could be
    /// made or the device is known not to work, so the caller falls back to the system beep.
    /// (A bell that finds the device broken for the first time is reported through the
    /// engine's fallback callback instead.)
    pub(crate) fn bell(&self) -> bool {
        // Silenced by the quick bar's sound button (D-FIX-25): handled, so no system beep.
        if self.session_muted.get() {
            return true;
        }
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
        p.play(SoundKind::Bell, false);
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

/// The mechanical class of a key (FR-SND-6), or `None` for keys that stay silent (media keys,
/// unidentified keys; Fn and Globe never reach the app). Any character counts as `alpha`, a
/// control character (Ctrl+C) and a Cmd shortcut included: the pack models the physical
/// keyboard, not the text it produces. Caps Lock is `modifier` (the caller taps it).
pub(crate) fn mech_class(key: &WKey) -> Option<MechClass> {
    use WNamed as N;
    match key {
        WKey::Named(N::Space) => Some(MechClass::Space),
        WKey::Named(N::Enter) => Some(MechClass::Enter),
        WKey::Named(N::Backspace) => Some(MechClass::Backspace),
        WKey::Named(N::Shift | N::Control | N::Alt | N::Super | N::CapsLock) => {
            Some(MechClass::Modifier)
        }
        WKey::Named(
            N::Tab
            | N::Escape
            | N::Delete
            | N::ArrowUp
            | N::ArrowDown
            | N::ArrowLeft
            | N::ArrowRight
            | N::Home
            | N::End
            | N::PageUp
            | N::PageDown
            | N::F1
            | N::F2
            | N::F3
            | N::F4
            | N::F5
            | N::F6
            | N::F7
            | N::F8
            | N::F9
            | N::F10
            | N::F11
            | N::F12
            | N::F13
            | N::F14
            | N::F15
            | N::F16
            | N::F17
            | N::F18
            | N::F19
            | N::F20,
        )
        | WKey::Dead(_) => Some(MechClass::Alpha),
        WKey::Character(s) if s.as_str() == " " => Some(MechClass::Space),
        WKey::Character(s) if !s.is_empty() => Some(MechClass::Alpha),
        _ => None,
    }
}

/// The physical key code the pressed table is keyed by: winit's platform scancode (the macOS
/// virtual key code) of the event's `physical_key`, the same field the app's consumed-key and
/// input-method tracking use. A key without a scancode shares one code.
pub(crate) fn physical_code(key: PhysicalKey) -> u32 {
    key.to_scancode().unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use winit::keyboard::{KeyCode, SmolStr};

    /// One call of the mechanical API, in order.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Ev {
        Down(u32, MechClass, bool),
        Up(u32),
        Tap(MechClass),
        Clear,
    }

    #[derive(Default)]
    struct Log {
        plays: RefCell<Vec<SoundKind>>,
        repeats: RefCell<Vec<bool>>,
        events: RefCell<Vec<Ev>>,
        packs: RefCell<Vec<Pack>>,
        warm: RefCell<Vec<bool>>,
        lands: RefCell<Vec<f32>>,
        samples: RefCell<Vec<(Pack, f32)>>,
        preopens: Cell<u32>,
        muted: Cell<bool>,
        unhealthy: Cell<bool>,
        volume: Cell<f32>,
        strength: Cell<Option<BellStrength>>,
    }

    struct Fake(Rc<Log>);

    impl Player for Fake {
        fn play(&self, kind: SoundKind, repeat: bool) {
            self.0.plays.borrow_mut().push(kind);
            self.0.repeats.borrow_mut().push(repeat);
        }
        fn key_down(&self, code: u32, class: MechClass, repeat: bool) {
            self.0
                .events
                .borrow_mut()
                .push(Ev::Down(code, class, repeat));
        }
        fn key_up(&self, code: u32) {
            self.0.events.borrow_mut().push(Ev::Up(code));
        }
        fn key_tap(&self, class: MechClass) {
            self.0.events.borrow_mut().push(Ev::Tap(class));
        }
        fn clear_pressed(&self) {
            self.0.events.borrow_mut().push(Ev::Clear);
        }
        fn set_pack(&self, pack: Pack) {
            self.0.packs.borrow_mut().push(pack);
        }
        fn preopen(&self) {
            self.0.preopens.set(self.0.preopens.get() + 1);
        }
        fn set_warm(&self, warm: bool) {
            self.0.warm.borrow_mut().push(warm);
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
        fn play_land(&self, impact: f32) {
            self.0.lands.borrow_mut().push(impact);
        }
        fn play_sample(&self, pack: Pack, volume: f32) {
            self.0.samples.borrow_mut().push((pack, volume));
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
                        pack: Pack::Typewriter,
                        mute_on_secure,
                        ..SoundConfig::default()
                    });
                    s.set_secure(secure);
                    s.key(SoundKind::Key, false);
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
    fn landing_ticks_follow_the_fall_gates() {
        // sound.enabled, effects.sound, secure input with mute_on_secure_input (FR-FX-6).
        for enabled in [false, true] {
            for effects_sound in [false, true] {
                for secure in [false, true] {
                    for mute_on_secure in [false, true] {
                        let (s, log, _) = rig();
                        s.configure(SoundConfig {
                            enabled,
                            effects_sound,
                            mute_on_secure,
                            // Keeps the engine alive when typing sounds are off.
                            bell_audio: true,
                            ..SoundConfig::default()
                        });
                        s.set_secure(secure);
                        s.land(0.5);
                        let want = enabled && effects_sound && !(secure && mute_on_secure);
                        assert_eq!(
                            *log.lands.borrow() == [0.5],
                            want,
                            "enabled={enabled} effects_sound={effects_sound} secure={secure} \
                             mute_on_secure={mute_on_secure}"
                        );
                        assert_eq!(s.land_allowed(), want);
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
            pack: Pack::Typewriter,
            ..SoundConfig::default()
        });
        s.set_secure(true);
        assert!(log.muted.get());
        // Turning the option off un-mutes at once; secure input is still on.
        s.configure(SoundConfig {
            enabled: true,
            pack: Pack::Typewriter,
            mute_on_secure: false,
            ..SoundConfig::default()
        });
        assert!(!log.muted.get());
        s.key(SoundKind::Return, false);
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
        s.key(SoundKind::Key, false);
        s.set_secure(true);
        assert!(s.bell());
        assert_eq!(*log.plays.borrow(), [SoundKind::Bell, SoundKind::Bell]);
        assert_eq!(log.preopens.get(), 0, "no pre-open without typing sounds");
    }

    #[test]
    fn sound_button_mutes_typing_and_bell() {
        let (s, log, _) = rig();
        s.configure(SoundConfig {
            enabled: true,
            bell_audio: true,
            ..SoundConfig::default()
        });
        s.set_session_muted(true);
        assert!(s.session_muted());
        assert!(log.muted.get(), "the engine is muted");
        s.key(SoundKind::Key, false);
        assert!(
            s.bell(),
            "a muted bell is handled silently (no system beep)"
        );
        assert!(log.plays.borrow().is_empty(), "no typing and no bell sound");
        // A live reload keeps the session mute; the button back on restores both.
        s.configure(SoundConfig {
            enabled: true,
            bell_audio: true,
            volume: 0.3,
            ..SoundConfig::default()
        });
        assert!(log.muted.get());
        s.set_session_muted(false);
        assert!(!log.muted.get());
        assert!(s.bell());
        assert_eq!(*log.plays.borrow(), [SoundKind::Bell]);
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
        s.key(SoundKind::Key, false);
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
        s.key(SoundKind::Key, false);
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

    #[test]
    fn warm_follows_sound_enabled() {
        let (s, log, _) = rig();
        let on = SoundConfig {
            enabled: true,
            bell_audio: true,
            ..SoundConfig::default()
        };
        s.configure(on);
        assert_eq!(*log.warm.borrow(), [true], "enable warms the path");
        s.configure(SoundConfig { volume: 0.3, ..on });
        assert_eq!(
            *log.warm.borrow(),
            [true],
            "a reload with no change does not"
        );
        s.configure(SoundConfig {
            enabled: false,
            ..on
        });
        assert_eq!(*log.warm.borrow(), [true, false]);
        s.configure(on);
        assert_eq!(*log.warm.borrow(), [true, false, true]);
    }

    fn named(k: WNamed) -> WKey {
        WKey::Named(k)
    }

    fn code(c: KeyCode) -> PhysicalKey {
        PhysicalKey::Code(c)
    }

    /// A front end in `pack` with typing sounds on.
    fn rig_pack(pack: Pack) -> (Sounds, Rc<Log>) {
        let (s, log, _) = rig();
        s.configure(SoundConfig {
            enabled: true,
            pack,
            ..SoundConfig::default()
        });
        (s, log)
    }

    #[test]
    fn mech_class_mapping() {
        use MechClass::{Alpha, Backspace, Enter, Modifier, Space};
        let table: Vec<(WKey, Option<MechClass>)> = vec![
            (ch("a"), Some(Alpha)),
            (ch("A"), Some(Alpha)),
            (ch("1"), Some(Alpha)),
            (ch("\u{e5}"), Some(Alpha)), // Option+a
            (ch("\u{44f}"), Some(Alpha)),
            (ch("c"), Some(Alpha)), // Cmd+C (the logical key is the letter)
            (ch("\u{3}"), Some(Alpha)), // Ctrl+C
            (named(WNamed::Tab), Some(Alpha)),
            (named(WNamed::Escape), Some(Alpha)),
            (named(WNamed::Delete), Some(Alpha)),
            (named(WNamed::ArrowLeft), Some(Alpha)),
            (named(WNamed::ArrowDown), Some(Alpha)),
            (named(WNamed::Home), Some(Alpha)),
            (named(WNamed::End), Some(Alpha)),
            (named(WNamed::PageUp), Some(Alpha)),
            (named(WNamed::PageDown), Some(Alpha)),
            (named(WNamed::F1), Some(Alpha)),
            (named(WNamed::F5), Some(Alpha)),
            (named(WNamed::F20), Some(Alpha)),
            (WKey::Dead(Some('`')), Some(Alpha)),
            (WKey::Dead(None), Some(Alpha)),
            (named(WNamed::Space), Some(Space)),
            (ch(" "), Some(Space)),
            (named(WNamed::Enter), Some(Enter)),
            (named(WNamed::Backspace), Some(Backspace)),
            (named(WNamed::Shift), Some(Modifier)),
            (named(WNamed::Control), Some(Modifier)),
            (named(WNamed::Alt), Some(Modifier)),
            (named(WNamed::Super), Some(Modifier)),
            (named(WNamed::CapsLock), Some(Modifier)),
            // Silent: never reach Win::key (Fn) or have no mechanical key.
            (named(WNamed::Fn), None),
            (named(WNamed::AudioVolumeUp), None),
            (named(WNamed::F21), None),
            (
                WKey::Unidentified(winit::keyboard::NativeKey::Unidentified),
                None,
            ),
        ];
        for (key, want) in &table {
            assert_eq!(mech_class(key), *want, "{key:?}");
        }
        // Left and right modifiers differ only in the physical key; the logical key is shared.
        assert_ne!(
            physical_code(code(KeyCode::ShiftLeft)),
            physical_code(code(KeyCode::ShiftRight))
        );
        assert_ne!(
            physical_code(code(KeyCode::KeyA)),
            physical_code(code(KeyCode::KeyS))
        );
        assert_eq!(
            physical_code(code(KeyCode::KeyA)),
            physical_code(code(KeyCode::KeyA))
        );
    }

    #[test]
    fn mech_call_site_events() {
        use ElementState::{Pressed, Released};
        let (s, log) = rig_pack(Pack::Mechanical);
        let a = physical_code(code(KeyCode::KeyA));
        let c = physical_code(code(KeyCode::KeyC));
        // Cmd+C: the press and the release Inkterm swallows both reach the pack (the mapping
        // ignores the modifiers), as do a find-bar key and a key during IME composition (the
        // call is the first statement of `Win::key`, see `mech_call_is_first_in_win_key`).
        s.mech_event(code(KeyCode::KeyC), &ch("c"), Pressed, false);
        s.mech_event(code(KeyCode::KeyC), &ch("c"), Released, false);
        s.mech_event(code(KeyCode::KeyA), &ch("a"), Pressed, false);
        s.mech_event(code(KeyCode::KeyA), &ch("a"), Pressed, true);
        s.mech_event(code(KeyCode::KeyA), &ch("a"), Released, false);
        assert_eq!(
            *log.events.borrow(),
            [
                Ev::Down(c, MechClass::Alpha, false),
                Ev::Up(c),
                Ev::Down(a, MechClass::Alpha, false),
                Ev::Down(a, MechClass::Alpha, true),
                Ev::Up(a),
            ]
        );
        assert!(log.plays.borrow().is_empty(), "no typewriter sound");
        // Caps Lock: a modifier down on Pressed and on Released, never an up.
        log.events.borrow_mut().clear();
        s.mech_event(
            code(KeyCode::CapsLock),
            &named(WNamed::CapsLock),
            Pressed,
            false,
        );
        s.mech_event(
            code(KeyCode::CapsLock),
            &named(WNamed::CapsLock),
            Released,
            false,
        );
        assert_eq!(
            *log.events.borrow(),
            [Ev::Tap(MechClass::Modifier), Ev::Tap(MechClass::Modifier)]
        );
        // A silent key sends nothing.
        log.events.borrow_mut().clear();
        s.mech_event(code(KeyCode::Fn), &named(WNamed::Fn), Pressed, false);
        assert!(log.events.borrow().is_empty());
    }

    #[test]
    fn mech_gates() {
        use ElementState::{Pressed, Released};
        // Typing sounds off: nothing.
        let (s, log, _) = rig();
        s.configure(SoundConfig {
            bell_audio: true,
            ..SoundConfig::default()
        });
        s.mech_event(code(KeyCode::KeyA), &ch("a"), Pressed, false);
        s.mech_event(code(KeyCode::KeyA), &ch("a"), Released, false);
        assert!(log.events.borrow().is_empty());
        // Secure Input mute: no down; Secure Input start clears the pressed table.
        let (s, log) = rig_pack(Pack::Mechanical);
        s.set_secure(true);
        assert_eq!(*log.events.borrow(), [Ev::Clear]);
        s.mech_event(code(KeyCode::KeyA), &ch("a"), Pressed, false);
        assert_eq!(*log.events.borrow(), [Ev::Clear]);
        // sound.enabled turning off clears too.
        let (s, log) = rig_pack(Pack::Mechanical);
        s.configure(SoundConfig {
            enabled: false,
            bell_audio: true,
            ..SoundConfig::default()
        });
        assert_eq!(*log.events.borrow(), [Ev::Clear]);
        // Window focus loss.
        let (s, log) = rig_pack(Pack::Mechanical);
        s.clear_pressed();
        assert_eq!(*log.events.borrow(), [Ev::Clear]);
    }

    #[test]
    fn pack_typewriter_unchanged() {
        use ElementState::{Pressed, Released};
        let (s, log) = rig_pack(Pack::Typewriter);
        // The typewriter call site plays through `play` with the repeat flag.
        s.key(SoundKind::Key, false);
        s.key(SoundKind::Space, true);
        assert_eq!(*log.plays.borrow(), [SoundKind::Key, SoundKind::Space]);
        assert_eq!(*log.repeats.borrow(), [false, true]);
        // No key-down and no modifier sound; Caps Lock is silent too.
        s.mech_event(code(KeyCode::KeyA), &ch("a"), Pressed, false);
        s.mech_event(
            code(KeyCode::ShiftLeft),
            &named(WNamed::Shift),
            Pressed,
            false,
        );
        s.mech_event(
            code(KeyCode::CapsLock),
            &named(WNamed::CapsLock),
            Pressed,
            false,
        );
        assert!(log.events.borrow().is_empty());
        // The key-up passes through (the engine ends only strokes it started).
        s.mech_event(code(KeyCode::KeyA), &ch("a"), Released, false);
        assert_eq!(
            *log.events.borrow(),
            [Ev::Up(physical_code(code(KeyCode::KeyA)))]
        );
        // The mechanical pack silences the typewriter call site (no doubled sound).
        let (s, log) = rig_pack(Pack::Mechanical);
        s.key(SoundKind::Key, false);
        assert!(log.plays.borrow().is_empty());
        // `kind_for_key` keeps its table (`key_to_sound_table` above is untouched).
        assert_eq!(kind_for_key(&ch("a"), false, false), Some(SoundKind::Key));
        assert_eq!(kind_for_key(&ch("c"), true, false), None);
    }

    #[test]
    fn mech_pack_switch_live() {
        use ElementState::Pressed;
        let (s, log, made) = rig();
        s.configure(SoundConfig {
            enabled: true,
            pack: Pack::Typewriter,
            ..SoundConfig::default()
        });
        s.key(SoundKind::Key, false);
        s.mech_event(code(KeyCode::KeyA), &ch("a"), Pressed, false);
        assert_eq!(log.plays.borrow().len(), 1);
        assert!(log.events.borrow().is_empty());
        // Reload to mechanical: the next press uses the new pack, the engine is kept (no
        // device reopen), nothing is cleared.
        s.configure(SoundConfig {
            enabled: true,
            pack: Pack::Mechanical,
            ..SoundConfig::default()
        });
        s.key(SoundKind::Key, false);
        s.mech_event(code(KeyCode::KeyA), &ch("a"), Pressed, false);
        assert_eq!(
            log.plays.borrow().len(),
            1,
            "typewriter call site silent now"
        );
        assert_eq!(log.events.borrow().len(), 1);
        assert_eq!(made.get(), 1, "same engine");
        assert_eq!(
            *log.packs.borrow().last().unwrap(),
            Pack::Mechanical,
            "set_pack reached the engine"
        );
        assert!(log.packs.borrow().contains(&Pack::Typewriter));
        assert_eq!(log.preopens.get(), 1, "no second pre-open on a pack change");
    }

    /// Text of `Win::key` (the part of `input.rs` before its test module).
    fn win_key_source() -> &'static str {
        let src = include_str!("win/input.rs");
        let start = src.find("pub(crate) fn key(&mut self").unwrap();
        let end = start + src[start..].find("\n    }\n").unwrap();
        &src[start..end]
    }

    fn walk(dir: &std::path::Path, hits: &mut usize) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, hits);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                // This test module's own mentions do not count.
                if !p.ends_with("sound.rs") {
                    *hits += text.matches(".mech_event(").count();
                }
            }
        }
    }

    #[test]
    fn mech_call_is_first_in_win_key() {
        // The one call sits after `modifier_only` and before every filter and early return
        // (IME tracking, swallowed releases, hold, carry, find bar, bindings, Cmd shortcuts).
        let body = win_key_source();
        let at = |needle: &str| body.find(needle).unwrap_or_else(|| panic!("{needle}"));
        let call = at("self.sounds.mech_event(");
        assert!(at("let modifier_only") < call);
        let before = &body[..call];
        assert!(
            !before.contains("return") && !before.contains('?'),
            "no early return before the call: {before}"
        );
        for later in [
            "return false",
            "return true",
            "super::ime::track_key(",
            ".release(",
            "self.search_key(",
            "self.bindings",
        ] {
            assert!(call < at(later), "mech_event must precede `{later}`");
        }
        // One call site in the whole app source, and none for `ModifiersChanged`.
        let mut hits = 0;
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut hits,
        );
        assert_eq!(hits, 1);
        let app = include_str!("app.rs");
        let mc = app.find("WindowEvent::ModifiersChanged").unwrap();
        assert!(!app[mc..mc + 600].contains("mech_event"));
    }

    /// Real OS path: the production `Audio` engine on the real output device at an inaudible
    /// level (volume 1e-4, about -80 dBFS), fed by `Sounds::mech_event` like `Win::key` does.
    /// Run with `just e2e-sound`.
    #[test]
    #[ignore = "opens the real audio device (inaudibly): just e2e-sound"]
    fn mech_key_path_reaches_the_real_device() {
        use inkterm_audio::mixer::{Backend, Output, Voice, VoiceClass};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        type Log = Arc<Mutex<Vec<(VoiceClass, Duration)>>>;

        /// The real device output; records each voice's class and its enqueue-to-callback
        /// latency (the device's own probe).
        struct Spy(inkterm_audio::device::DeviceOutput, Log);
        impl Output for Spy {
            fn start(&mut self, voice: Voice) {
                let class = voice.class;
                if voice.gain == 0.0 {
                    // The pre-warm silence (D181): not a stroke, no probe.
                    self.0.start(voice);
                    return;
                }
                self.0.reset_latency();
                self.0.start(voice);
                let t = Instant::now();
                while t.elapsed() < Duration::from_millis(500) {
                    if let Some(l) = self.0.last_latency() {
                        self.1.lock().unwrap().push((class, l));
                        return;
                    }
                    std::thread::sleep(Duration::from_micros(200));
                }
            }
        }
        struct Probe(Log, Arc<std::sync::atomic::AtomicBool>);
        impl Backend for Probe {
            fn open(&mut self) -> Result<Box<dyn Output>, String> {
                let out = inkterm_audio::device::DeviceOutput::open()?;
                self.1.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(Box::new(Spy(out, Arc::clone(&self.0))))
            }
        }

        let log: Log = Arc::default();
        let l = Arc::clone(&log);
        let opened = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let o = Arc::clone(&opened);
        let s = Sounds::with_factory(Box::new(move || {
            Some(Box::new(Audio::with_backend(
                Probe(Arc::clone(&l), Arc::clone(&o)),
                Duration::from_secs(30),
            )))
        }));
        s.configure(SoundConfig {
            enabled: true,
            pack: Pack::Mechanical,
            volume: 1e-4,
            ..SoundConfig::default()
        });
        assert!(s.engine_healthy());
        // The device opens ahead on the worker (configure pre-opens it); a press queued while
        // it opens would go stale (50 ms), so wait for the open (no settling sleep: the pre-warm is the point).
        let t = Instant::now();
        while !opened.load(std::sync::atomic::Ordering::SeqCst)
            && t.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            opened.load(std::sync::atomic::Ordering::SeqCst),
            "device never opened"
        );
        let a = PhysicalKey::Code(KeyCode::KeyA);
        // D181: enabling pre-warmed the stream, so the FIRST stroke is already within the 20 ms
        // budget of FR-SND-9 (a second one is measured as well).
        for _ in 0..2 {
            s.mech_event(a, &ch("a"), ElementState::Pressed, false);
            std::thread::sleep(Duration::from_millis(100));
            s.mech_event(a, &ch("a"), ElementState::Released, false);
            std::thread::sleep(Duration::from_millis(150));
        }
        let t = Instant::now();
        while log.lock().unwrap().len() < 4 && t.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(s.engine_healthy(), "the device failed");
        let got = log.lock().unwrap().clone();
        println!("mech key path latency (down, up; first then second stroke): {got:?}");
        let classes: Vec<_> = got.iter().map(|(c, _)| *c).collect();
        assert_eq!(
            classes,
            [
                VoiceClass::Down,
                VoiceClass::Up,
                VoiceClass::Down,
                VoiceClass::Up
            ]
        );
        for (c, l) in &got {
            assert!(*l <= Duration::from_millis(20), "{c:?} latency {l:?}");
        }
    }

    #[test]
    fn play_sample_reaches_the_engine_with_the_shown_pack_and_volume() {
        let (s, log, made) = rig();
        // Typing sounds off in the file: the window decides (it dims the button itself); the
        // front end only passes the shown pack and volume on, even before they are written.
        s.play_sample(Pack::Typewriter, 0.25);
        s.play_sample(Pack::Mechanical, 1.0);
        assert_eq!(made.get(), 1);
        assert_eq!(
            *log.samples.borrow(),
            [(Pack::Typewriter, 0.25), (Pack::Mechanical, 1.0)]
        );
    }
}
