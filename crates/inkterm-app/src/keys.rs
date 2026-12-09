//! winit keyboard and mouse events -> `inkterm-input` types (SPEC FR-IN-1, FR-IN-2, FR-IN-5).

use inkterm_input::{
    Key, KeyEvent, KeyEventKind, KeyModes, KeyboardProtocol, KeypadKey, KittyFlags, MediaKey,
    ModifierKey, Modifiers, ModifyOtherKeysLevel, MouseEncoding, MouseMode, NamedKey,
};
use inkterm_term::InputModes;
use std::collections::VecDeque;
use winit::event::{ElementState, Modifiers as WinitModifiers};
use winit::keyboard::{
    Key as WKey, KeyCode, KeyLocation, ModifiersKeyState, NamedKey as WNamed, PhysicalKey,
};

/// Unshifted character of a physical key on the US/ANSI layout (Ctrl mapping on non-Latin
/// layouts, `Key::Character::physical_base`).
#[must_use]
pub fn us_char(code: KeyCode) -> Option<char> {
    use KeyCode as K;
    let letters = [
        (K::KeyA, 'a'),
        (K::KeyB, 'b'),
        (K::KeyC, 'c'),
        (K::KeyD, 'd'),
        (K::KeyE, 'e'),
        (K::KeyF, 'f'),
        (K::KeyG, 'g'),
        (K::KeyH, 'h'),
        (K::KeyI, 'i'),
        (K::KeyJ, 'j'),
        (K::KeyK, 'k'),
        (K::KeyL, 'l'),
        (K::KeyM, 'm'),
        (K::KeyN, 'n'),
        (K::KeyO, 'o'),
        (K::KeyP, 'p'),
        (K::KeyQ, 'q'),
        (K::KeyR, 'r'),
        (K::KeyS, 's'),
        (K::KeyT, 't'),
        (K::KeyU, 'u'),
        (K::KeyV, 'v'),
        (K::KeyW, 'w'),
        (K::KeyX, 'x'),
        (K::KeyY, 'y'),
        (K::KeyZ, 'z'),
        (K::Digit0, '0'),
        (K::Digit1, '1'),
        (K::Digit2, '2'),
        (K::Digit3, '3'),
        (K::Digit4, '4'),
        (K::Digit5, '5'),
        (K::Digit6, '6'),
        (K::Digit7, '7'),
        (K::Digit8, '8'),
        (K::Digit9, '9'),
        (K::Minus, '-'),
        (K::Equal, '='),
        (K::BracketLeft, '['),
        (K::BracketRight, ']'),
        (K::Backslash, '\\'),
        (K::Semicolon, ';'),
        (K::Quote, '\''),
        (K::Comma, ','),
        (K::Period, '.'),
        (K::Slash, '/'),
        (K::Backquote, '`'),
        (K::Space, ' '),
    ];
    letters.iter().find(|(k, _)| *k == code).map(|(_, c)| *c)
}

/// The character an app shortcut (Cmd+...) is matched on: the layout's unmodified character
/// when it is printable ASCII (US, Azerbaijani, Turkish and other Latin layouts, AZERTY,
/// Dvorak: the key labelled L is Cmd+L, as in macOS menus), otherwise the US character of the
/// physical key (Russian and other non-Latin layouts, Option-produced characters such as `µ`
/// or `Â`, layout letters such as `ı` or `ə`). Lowercase. Mirrors Ghostty's binding lookup
/// (physical key and unshifted codepoint) and macOS's Latin fallback for key equivalents.
#[must_use]
pub fn shortcut_char(base: &WKey, physical: PhysicalKey) -> Option<char> {
    if let WKey::Character(s) = base {
        let mut it = s.chars();
        if let (Some(c), None) = (it.next(), it.next())
            && c.is_ascii_graphic()
        {
            return Some(c.to_ascii_lowercase());
        }
    }
    match physical {
        PhysicalKey::Code(code) => us_char(code),
        PhysicalKey::Unidentified(_) => None,
    }
}

fn keypad(code: KeyCode) -> Option<KeypadKey> {
    use KeyCode as K;
    Some(match code {
        K::Numpad0 => KeypadKey::Digit(0),
        K::Numpad1 => KeypadKey::Digit(1),
        K::Numpad2 => KeypadKey::Digit(2),
        K::Numpad3 => KeypadKey::Digit(3),
        K::Numpad4 => KeypadKey::Digit(4),
        K::Numpad5 => KeypadKey::Digit(5),
        K::Numpad6 => KeypadKey::Digit(6),
        K::Numpad7 => KeypadKey::Digit(7),
        K::Numpad8 => KeypadKey::Digit(8),
        K::Numpad9 => KeypadKey::Digit(9),
        K::NumpadDecimal => KeypadKey::Decimal,
        K::NumpadComma => KeypadKey::Separator,
        K::NumpadDivide => KeypadKey::Divide,
        K::NumpadMultiply => KeypadKey::Multiply,
        K::NumpadSubtract => KeypadKey::Subtract,
        K::NumpadAdd => KeypadKey::Add,
        K::NumpadEnter => KeypadKey::Enter,
        K::NumpadEqual => KeypadKey::Equal,
        _ => return None,
    })
}

fn named(n: WNamed) -> Option<NamedKey> {
    Some(match n {
        WNamed::Enter => NamedKey::Enter,
        WNamed::Tab => NamedKey::Tab,
        WNamed::Backspace => NamedKey::Backspace,
        WNamed::Escape => NamedKey::Escape,
        WNamed::ArrowUp => NamedKey::ArrowUp,
        WNamed::ArrowDown => NamedKey::ArrowDown,
        WNamed::ArrowLeft => NamedKey::ArrowLeft,
        WNamed::ArrowRight => NamedKey::ArrowRight,
        WNamed::Home => NamedKey::Home,
        WNamed::End => NamedKey::End,
        WNamed::PageUp => NamedKey::PageUp,
        WNamed::PageDown => NamedKey::PageDown,
        WNamed::Insert => NamedKey::Insert,
        WNamed::Delete => NamedKey::Delete,
        WNamed::F1 => NamedKey::F(1),
        WNamed::F2 => NamedKey::F(2),
        WNamed::F3 => NamedKey::F(3),
        WNamed::F4 => NamedKey::F(4),
        WNamed::F5 => NamedKey::F(5),
        WNamed::F6 => NamedKey::F(6),
        WNamed::F7 => NamedKey::F(7),
        WNamed::F8 => NamedKey::F(8),
        WNamed::F9 => NamedKey::F(9),
        WNamed::F10 => NamedKey::F(10),
        WNamed::F11 => NamedKey::F(11),
        WNamed::F12 => NamedKey::F(12),
        WNamed::F13 => NamedKey::F(13),
        WNamed::F14 => NamedKey::F(14),
        WNamed::F15 => NamedKey::F(15),
        WNamed::F16 => NamedKey::F(16),
        WNamed::F17 => NamedKey::F(17),
        WNamed::F18 => NamedKey::F(18),
        WNamed::F19 => NamedKey::F(19),
        WNamed::F20 => NamedKey::F(20),
        WNamed::F21 => NamedKey::F(21),
        WNamed::F22 => NamedKey::F(22),
        WNamed::F23 => NamedKey::F(23),
        WNamed::F24 => NamedKey::F(24),
        WNamed::F25 => NamedKey::F(25),
        WNamed::F26 => NamedKey::F(26),
        WNamed::F27 => NamedKey::F(27),
        WNamed::F28 => NamedKey::F(28),
        WNamed::F29 => NamedKey::F(29),
        WNamed::F30 => NamedKey::F(30),
        WNamed::F31 => NamedKey::F(31),
        WNamed::F32 => NamedKey::F(32),
        WNamed::F33 => NamedKey::F(33),
        WNamed::F34 => NamedKey::F(34),
        WNamed::F35 => NamedKey::F(35),
        WNamed::ContextMenu => NamedKey::Menu,
        WNamed::CapsLock => NamedKey::CapsLock,
        WNamed::ScrollLock => NamedKey::ScrollLock,
        WNamed::NumLock => NamedKey::NumLock,
        WNamed::PrintScreen => NamedKey::PrintScreen,
        WNamed::Pause => NamedKey::Pause,
        WNamed::MediaPlay => NamedKey::Media(MediaKey::Play),
        WNamed::MediaPause => NamedKey::Media(MediaKey::Pause),
        WNamed::MediaPlayPause => NamedKey::Media(MediaKey::PlayPause),
        WNamed::MediaStop => NamedKey::Media(MediaKey::Stop),
        WNamed::MediaFastForward => NamedKey::Media(MediaKey::FastForward),
        WNamed::MediaRewind => NamedKey::Media(MediaKey::Rewind),
        WNamed::MediaTrackNext => NamedKey::Media(MediaKey::TrackNext),
        WNamed::MediaTrackPrevious => NamedKey::Media(MediaKey::TrackPrevious),
        WNamed::MediaRecord => NamedKey::Media(MediaKey::Record),
        WNamed::AudioVolumeDown => NamedKey::Media(MediaKey::LowerVolume),
        WNamed::AudioVolumeUp => NamedKey::Media(MediaKey::RaiseVolume),
        WNamed::AudioVolumeMute => NamedKey::Media(MediaKey::MuteVolume),
        _ => return None,
    })
}

/// The modifier key of a modifier-only event (kitty "report all keys", flag 8), by side.
fn modifier_key(n: WNamed, location: KeyLocation) -> Option<ModifierKey> {
    let right = location == KeyLocation::Right;
    Some(match (n, right) {
        (WNamed::Shift, false) => ModifierKey::LeftShift,
        (WNamed::Shift, true) => ModifierKey::RightShift,
        (WNamed::Control, false) => ModifierKey::LeftControl,
        (WNamed::Control, true) => ModifierKey::RightControl,
        (WNamed::Alt, false) => ModifierKey::LeftAlt,
        (WNamed::Alt, true) => ModifierKey::RightAlt,
        (WNamed::Super | WNamed::Meta, false) => ModifierKey::LeftSuper,
        (WNamed::Super | WNamed::Meta, true) => ModifierKey::RightSuper,
        (WNamed::Hyper, false) => ModifierKey::LeftHyper,
        (WNamed::Hyper, true) => ModifierKey::RightHyper,
        (WNamed::AltGraph, _) => ModifierKey::IsoLevel3Shift,
        _ => return None,
    })
}

/// Physical keys whose press Inkterm consumed (Cmd shortcuts, Esc that closed the search or
/// returned the lamp, keys typed into the search field): a release, and any repeat, of one is
/// swallowed too, so with kitty flag 2 the application never sees a release or a repeat without
/// its press. The window owns one set, so a change of the focused pane changes nothing (D-BF2-3).
#[derive(Debug, Default, Clone)]
pub struct Consumed(VecDeque<PhysicalKey>);

impl Consumed {
    /// Presses held at once: the oldest is forgotten first, so a lost release cannot grow the set.
    const CAP: usize = 16;

    /// The press of `key` was consumed.
    pub fn press(&mut self, key: PhysicalKey) {
        if self.0.contains(&key) {
            return;
        }
        if self.0.len() == Self::CAP {
            self.0.pop_front();
        }
        self.0.push_back(key);
    }

    /// A release of `key`: `true` = swallow it (its press was consumed).
    pub fn release(&mut self, key: PhysicalKey) -> bool {
        if let Some(i) = self.0.iter().position(|k| *k == key) {
            self.0.remove(i);
            true
        } else {
            false
        }
    }

    /// A repeat of `key`: `true` = swallow it (its press was consumed).
    #[must_use]
    pub fn repeat(&self, key: PhysicalKey) -> bool {
        self.0.contains(&key)
    }
}

/// Modifier state after a modifier key's press or release (kitty reports the state that
/// results from the event).
#[must_use]
pub fn modifiers_after(before: Modifiers, key: &Key, pressed: bool) -> Modifiers {
    let Key::Named(NamedKey::Modifier(m)) = key else {
        return before;
    };
    let bit = match m {
        ModifierKey::LeftShift | ModifierKey::RightShift => Modifiers::SHIFT,
        ModifierKey::LeftControl | ModifierKey::RightControl => Modifiers::CTRL,
        ModifierKey::LeftAlt => Modifiers::LEFT_ALT,
        ModifierKey::RightAlt => Modifiers::RIGHT_ALT,
        ModifierKey::LeftSuper | ModifierKey::RightSuper => Modifiers::SUPER,
        ModifierKey::LeftHyper | ModifierKey::RightHyper => Modifiers::HYPER,
        ModifierKey::LeftMeta | ModifierKey::RightMeta => Modifiers::META,
        ModifierKey::IsoLevel3Shift | ModifierKey::IsoLevel5Shift => return before,
    };
    if pressed {
        before | bit
    } else {
        Modifiers::from_bits_truncate(before.bits() & !bit.bits())
    }
}

/// The encoder key for a winit key event's parts. `logical` heeds Shift and composing Option
/// (not Ctrl); `base` is winit's `key_without_modifiers`. `None` for keys that send nothing
/// (modifiers alone, dead keys: those arrive through IME commit).
#[must_use]
pub fn map_key(
    logical: &WKey,
    base: &WKey,
    physical: PhysicalKey,
    location: KeyLocation,
) -> Option<Key> {
    let code = match physical {
        PhysicalKey::Code(c) => Some(c),
        PhysicalKey::Unidentified(_) => None,
    };
    if location == KeyLocation::Numpad
        && let Some(k) = code.and_then(keypad)
    {
        return Some(Key::Keypad(k));
    }
    let base_char = |fallback: char| match base {
        WKey::Character(s) => s.chars().next().unwrap_or(fallback),
        WKey::Named(WNamed::Space) => ' ',
        _ => fallback,
    };
    match logical {
        WKey::Named(WNamed::Space) => Some(Key::Character {
            text: " ".to_owned(),
            base: ' ',
            physical_base: Some(' '),
        }),
        WKey::Named(n) => named(*n)
            .or_else(|| modifier_key(*n, location).map(NamedKey::Modifier))
            .map(Key::Named),
        WKey::Character(s) => {
            let first = s.chars().next()?;
            Some(Key::Character {
                text: s.to_string(),
                base: base_char(first),
                physical_base: code.and_then(us_char),
            })
        }
        WKey::Dead(_) | WKey::Unidentified(_) => None,
    }
}

/// Encoder modifiers from winit's modifier state (Option sides kept apart, FR-IN-2).
#[must_use]
pub fn modifiers(m: WinitModifiers) -> Modifiers {
    let s = m.state();
    let mut out = Modifiers::NONE;
    if s.shift_key() {
        out |= Modifiers::SHIFT;
    }
    if s.control_key() {
        out |= Modifiers::CTRL;
    }
    if s.super_key() {
        out |= Modifiers::SUPER;
    }
    if s.alt_key() {
        let left = m.lalt_state() == ModifiersKeyState::Pressed;
        let right = m.ralt_state() == ModifiersKeyState::Pressed;
        if left {
            out |= Modifiers::LEFT_ALT;
        }
        if right {
            out |= Modifiers::RIGHT_ALT;
        }
        if !left && !right {
            out |= Modifiers::LEFT_ALT;
        }
    }
    out
}

/// A press or repeat.
#[must_use]
pub fn key_event(key: Key, mods: Modifiers, state: ElementState, repeat: bool) -> KeyEvent {
    KeyEvent {
        key,
        modifiers: mods,
        kind: match (state, repeat) {
            (ElementState::Released, _) => KeyEventKind::Release,
            (ElementState::Pressed, true) => KeyEventKind::Repeat,
            (ElementState::Pressed, false) => KeyEventKind::Press,
        },
    }
}

/// Key-encoding modes from the terminal's input modes.
#[must_use]
pub fn key_modes(m: &InputModes) -> KeyModes {
    let protocol = if m.kitty_flags != 0 {
        KeyboardProtocol::Kitty(KittyFlags::from_bits_truncate(m.kitty_flags))
    } else {
        match m.modify_other_keys {
            1 => KeyboardProtocol::ModifyOtherKeys(ModifyOtherKeysLevel::One),
            2 => KeyboardProtocol::ModifyOtherKeys(ModifyOtherKeysLevel::Two),
            _ => KeyboardProtocol::Legacy,
        }
    };
    KeyModes {
        app_cursor: m.app_cursor,
        app_keypad: m.app_keypad,
        line_feed_new_line: m.line_feed_new_line,
        protocol,
    }
}

/// Mouse mode and encoding for the encoder (`None` = no mouse reporting).
#[must_use]
pub fn mouse_mode(m: &InputModes) -> Option<(MouseMode, MouseEncoding)> {
    use inkterm_term::{MouseEncoding as TE, MouseMode as TM};
    let mode = match m.mouse {
        TM::None => return None,
        TM::X10 => MouseMode::X10,
        TM::Click => MouseMode::Normal,
        TM::Drag => MouseMode::ButtonEvent,
        TM::Motion => MouseMode::AnyEvent,
    };
    let enc = match m.mouse_encoding {
        TE::Default => MouseEncoding::Default,
        TE::Utf8 => MouseEncoding::Utf8,
        TE::Sgr => MouseEncoding::Sgr,
        TE::SgrPixels => MouseEncoding::SgrPixels,
    };
    Some((mode, enc))
}

/// Accumulates fractional wheel motion and hands out whole steps.
#[derive(Debug, Default, Clone, Copy)]
pub struct WheelAccumulator {
    acc: f32,
}

impl WheelAccumulator {
    /// Adds `delta` (positive = towards history) and returns whole `unit`s taken out.
    pub fn take(&mut self, delta: f32, unit: f32) -> i32 {
        if self.acc.signum() != delta.signum() && self.acc != 0.0 {
            self.acc = 0.0;
        }
        self.acc += delta;
        let steps = (self.acc / unit).trunc();
        self.acc -= steps * unit;
        steps.clamp(-1000.0, 1000.0) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::SmolStr;

    #[test]
    fn character_keys_carry_base_and_physical_letter() {
        let k = map_key(
            &WKey::Character(SmolStr::new("с")),
            &WKey::Character(SmolStr::new("с")),
            PhysicalKey::Code(KeyCode::KeyC),
            KeyLocation::Standard,
        );
        assert_eq!(
            k,
            Some(Key::Character {
                text: "с".into(),
                base: 'с',
                physical_base: Some('c')
            })
        );
    }

    #[test]
    fn named_keypad_and_space() {
        let std = KeyLocation::Standard;
        let k = |l: WKey, p: KeyCode, loc| map_key(&l, &l, PhysicalKey::Code(p), loc);
        assert_eq!(
            k(WKey::Named(WNamed::ArrowUp), KeyCode::ArrowUp, std),
            Some(Key::Named(NamedKey::ArrowUp))
        );
        assert_eq!(
            k(WKey::Named(WNamed::F13), KeyCode::F13, std),
            Some(Key::Named(NamedKey::F(13)))
        );
        assert_eq!(
            k(
                WKey::Character(SmolStr::new("5")),
                KeyCode::Numpad5,
                KeyLocation::Numpad
            ),
            Some(Key::Keypad(KeypadKey::Digit(5)))
        );
        assert!(matches!(
            k(WKey::Named(WNamed::Space), KeyCode::Space, std),
            Some(Key::Character { ref text, .. }) if text == " "
        ));
        assert_eq!(k(WKey::Dead(Some('´')), KeyCode::KeyE, std), None);
        // Modifier keys map to kitty modifier keys (the encoder drops them unless kitty
        // "report all keys" is on).
        assert_eq!(
            k(WKey::Named(WNamed::Shift), KeyCode::ShiftLeft, std),
            Some(Key::Named(NamedKey::Modifier(ModifierKey::LeftShift)))
        );
        assert_eq!(
            k(
                WKey::Named(WNamed::Alt),
                KeyCode::AltRight,
                KeyLocation::Right
            ),
            Some(Key::Named(NamedKey::Modifier(ModifierKey::RightAlt)))
        );
        assert_eq!(
            k(WKey::Named(WNamed::F35), KeyCode::F35, std),
            Some(Key::Named(NamedKey::F(35)))
        );
    }

    #[test]
    fn modes_select_protocol() {
        let mut m = InputModes::default();
        assert_eq!(key_modes(&m).protocol, KeyboardProtocol::Legacy);
        m.modify_other_keys = 2;
        assert_eq!(
            key_modes(&m).protocol,
            KeyboardProtocol::ModifyOtherKeys(ModifyOtherKeysLevel::Two)
        );
        m.kitty_flags = 1;
        assert!(matches!(key_modes(&m).protocol, KeyboardProtocol::Kitty(_)));
        assert!(mouse_mode(&m).is_none());
        m.mouse = inkterm_term::MouseMode::Drag;
        m.mouse_encoding = inkterm_term::MouseEncoding::Sgr;
        assert_eq!(
            mouse_mode(&m),
            Some((MouseMode::ButtonEvent, MouseEncoding::Sgr))
        );
    }

    #[test]
    fn wheel_accumulates_and_resets_on_direction_change() {
        let mut w = WheelAccumulator::default();
        assert_eq!(w.take(0.4, 1.0), 0);
        assert_eq!(w.take(0.7, 1.0), 1);
        assert_eq!(w.take(-0.5, 1.0), 0);
        assert_eq!(w.take(-0.6, 1.0), -1);
        assert_eq!(w.take(9.0, 3.0), 3);
    }

    /// M3 acceptance: with kitty flags 1 (disambiguate) Ctrl+I and Tab are different keys
    /// through the app's own mapping path (winit parts -> `map_key` -> `key_event` ->
    /// `key_modes` from the terminal's kitty stack -> `encode_key`); in the legacy protocol
    /// both are HT. Releases and repeats are sent only with flag 2; modifier-only keys report
    /// the state after the event; Cmd never reaches the encoder (app shortcut).
    #[test]
    fn kitty_disambiguates_ctrl_i_from_tab() {
        use inkterm_input::{OptionAsMeta, encode_key};
        use inkterm_term::{TermSize, Terminal, TerminalConfig};
        use winit::keyboard::KeyCode as K;
        let t = Terminal::headless(TermSize::new(4, 20), TerminalConfig::default());
        let enc = |t: &Terminal, logical: WKey, code: K, mods: Modifiers, state, repeat| {
            let key = map_key(
                &logical,
                &logical,
                PhysicalKey::Code(code),
                KeyLocation::Standard,
            )
            .expect("key");
            let pressed = state == ElementState::Pressed;
            let mods = modifiers_after(mods, &key, pressed);
            let ev = key_event(key, mods, state, repeat);
            encode_key(&ev, &key_modes(&t.input_modes()), OptionAsMeta::Left)
        };
        let ctrl_i = |t: &Terminal| {
            enc(
                t,
                WKey::Character("i".into()),
                K::KeyI,
                Modifiers::CTRL,
                ElementState::Pressed,
                false,
            )
        };
        let tab = |t: &Terminal| {
            enc(
                t,
                WKey::Named(WNamed::Tab),
                K::Tab,
                Modifiers::NONE,
                ElementState::Pressed,
                false,
            )
        };
        // Legacy: indistinguishable.
        assert_eq!(ctrl_i(&t), Some(b"\t".to_vec()));
        assert_eq!(tab(&t), Some(b"\t".to_vec()));
        // Kitty flags 1 (CSI > 1 u): Ctrl+I is CSI 105;5u, Tab stays HT.
        t.feed(b"\x1b[>1u");
        assert_eq!(ctrl_i(&t), Some(b"\x1b[105;5u".to_vec()));
        assert_eq!(tab(&t), Some(b"\t".to_vec()));
        assert_ne!(ctrl_i(&t), tab(&t));
        // Releases only with flag 2 (report event types).
        let rel = |t: &Terminal| {
            enc(
                t,
                WKey::Character("a".into()),
                K::KeyA,
                Modifiers::NONE,
                ElementState::Released,
                false,
            )
        };
        assert_eq!(rel(&t), None);
        t.feed(b"\x1b[>3u");
        assert!(
            rel(&t).is_some_and(|b| b.ends_with(b":3u")),
            "{:?}",
            rel(&t)
        );
        // Modifier-only key (flag 8, report all keys): Shift press carries Shift in its state.
        t.feed(b"\x1b[>11u");
        let shift = enc(
            &t,
            WKey::Named(WNamed::Shift),
            K::ShiftLeft,
            Modifiers::NONE,
            ElementState::Pressed,
            false,
        );
        assert!(
            shift.is_some_and(|b| b.windows(2).any(|w| w == b";2")),
            "Shift state reported"
        );
    }

    #[test]
    fn consumed_presses_swallow_their_releases() {
        use winit::keyboard::KeyCode as K;
        let esc = PhysicalKey::Code(K::Escape);
        let l = PhysicalKey::Code(K::KeyL);
        let mut c = Consumed::default();
        // Esc closed the search, Cmd+L toggled the lamp (Cmd lifted before L).
        c.press(esc);
        c.press(l);
        c.press(l);
        assert!(c.release(esc));
        assert!(c.release(l), "L released after Cmd: still Inkterm's");
        assert!(!c.release(l), "only once");
        assert!(
            !c.release(PhysicalKey::Code(K::KeyA)),
            "other releases go to the app"
        );
    }

    #[test]
    fn a_consumed_key_is_the_windows_and_swallows_its_repeat() {
        use winit::keyboard::KeyCode as K;
        let esc = PhysicalKey::Code(K::Escape);
        let a = PhysicalKey::Code(K::KeyA);
        // The set lives on the window (D-BF2-3): the pane that has the keys may change between
        // the press and the events of the same physical key, and the set is not touched by it.
        let mut c = Consumed::default();
        c.press(esc);
        assert!(c.repeat(esc), "a repeat after the focus moved is swallowed");
        assert!(c.release(esc), "the release after the focus moved too");
        assert!(!c.repeat(esc) && !c.release(esc), "only once");
        assert!(!c.repeat(a), "an unrelated repeat goes to the new pane");
        assert!(!c.release(a), "an unrelated release too");
    }

    #[test]
    fn the_consumed_set_holds_at_most_sixteen_presses() {
        use winit::keyboard::KeyCode as K;
        let letters = [
            K::KeyA,
            K::KeyB,
            K::KeyC,
            K::KeyD,
            K::KeyE,
            K::KeyF,
            K::KeyG,
            K::KeyH,
            K::KeyI,
            K::KeyJ,
            K::KeyK,
            K::KeyL,
            K::KeyM,
            K::KeyN,
            K::KeyO,
            K::KeyP,
            K::KeyQ,
            K::KeyR,
        ];
        let mut c = Consumed::default();
        for k in letters {
            c.press(PhysicalKey::Code(k));
        }
        // Eighteen presses: the two oldest fell out of the ring, the sixteen latest still swallow
        // their releases.
        for k in &letters[..2] {
            assert!(!c.release(PhysicalKey::Code(*k)), "{k:?} was forgotten");
        }
        for k in &letters[2..] {
            assert!(c.release(PhysicalKey::Code(*k)), "{k:?} is still held");
        }
    }
    /// vttest 6.2: a child sets LNM (`CSI 20 h`) through a real PTY; the app's own mapping
    /// (`key_modes` from the terminal's input modes -> `encode_key`) then sends CR LF for
    /// Return, and CR again once the child resets the mode.
    #[test]
    fn lnm_set_by_a_child_makes_return_send_cr_lf() {
        use inkterm_input::{OptionAsMeta, encode_key};
        use inkterm_term::{PtyOptions, TermSize, Terminal, TerminalConfig};
        use std::time::{Duration, Instant};
        let options = PtyOptions {
            command: Some(vec![
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                r"printf '\033[20h'; sleep 1; printf '\033[20l'; sleep 4".to_owned(),
            ]),
            pane_id: 11,
            ..PtyOptions::default()
        };
        let t = Terminal::spawn(
            TermSize::new(4, 20),
            TerminalConfig::default(),
            &options,
            || {},
        )
        .expect("spawn");
        let wait = |want: bool| {
            let start = Instant::now();
            while t.input_modes().line_feed_new_line != want {
                assert!(start.elapsed() < Duration::from_secs(5), "LNM never {want}");
                let _ = t.take_events();
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let ret = || {
            let key = map_key(
                &WKey::Named(winit::keyboard::NamedKey::Enter),
                &WKey::Named(winit::keyboard::NamedKey::Enter),
                PhysicalKey::Code(winit::keyboard::KeyCode::Enter),
                KeyLocation::Standard,
            )
            .expect("key");
            let ev = key_event(key, Modifiers::default(), ElementState::Pressed, false);
            encode_key(&ev, &key_modes(&t.input_modes()), OptionAsMeta::Left)
        };
        wait(true);
        assert_eq!(ret().as_deref(), Some(&b"\r\n"[..]));
        wait(false);
        assert_eq!(ret().as_deref(), Some(&b"\r"[..]));
    }
}
