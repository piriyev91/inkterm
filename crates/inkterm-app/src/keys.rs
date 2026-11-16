//! winit keyboard and mouse events -> `inkterm-input` types (SPEC FR-IN-1, FR-IN-2, FR-IN-5).

use inkterm_input::{
    Key, KeyEvent, KeyEventKind, KeyModes, KeyboardProtocol, KeypadKey, KittyFlags, Modifiers,
    ModifyOtherKeysLevel, MouseEncoding, MouseMode, NamedKey,
};
use inkterm_term::InputModes;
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
        _ => return None,
    })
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
        WKey::Named(n) => named(*n).map(Key::Named),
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
        assert_eq!(k(WKey::Named(WNamed::Shift), KeyCode::ShiftLeft, std), None);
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
}
