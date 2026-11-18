//! T-FUZZ 5: key encoder (legacy, modifyOtherKeys, kitty).
//!
//! The input is decoded with `Unstructured` into a key event, the terminal modes and the
//! Option handling; any combination must encode (or refuse) without a panic.
#![no_main]

use inkterm_input::{
    Key, KeyEvent, KeyEventKind, KeyModes, KeyboardProtocol, KeypadKey, KittyFlags, MediaKey,
    ModifierKey, Modifiers, ModifyOtherKeysLevel, NamedKey, OptionAsMeta, encode_key,
};
use libfuzzer_sys::arbitrary::{Result, Unstructured};
use libfuzzer_sys::fuzz_target;

const NAMED: [NamedKey; 21] = [
    NamedKey::Enter,
    NamedKey::Tab,
    NamedKey::Backspace,
    NamedKey::Escape,
    NamedKey::ArrowUp,
    NamedKey::ArrowDown,
    NamedKey::ArrowRight,
    NamedKey::ArrowLeft,
    NamedKey::Home,
    NamedKey::End,
    NamedKey::PageUp,
    NamedKey::PageDown,
    NamedKey::Insert,
    NamedKey::Delete,
    NamedKey::Menu,
    NamedKey::CapsLock,
    NamedKey::ScrollLock,
    NamedKey::NumLock,
    NamedKey::PrintScreen,
    NamedKey::Pause,
    NamedKey::Media(MediaKey::PlayPause),
];

const MEDIA: [MediaKey; 13] = [
    MediaKey::Play,
    MediaKey::Pause,
    MediaKey::PlayPause,
    MediaKey::Reverse,
    MediaKey::Stop,
    MediaKey::FastForward,
    MediaKey::Rewind,
    MediaKey::TrackNext,
    MediaKey::TrackPrevious,
    MediaKey::Record,
    MediaKey::LowerVolume,
    MediaKey::RaiseVolume,
    MediaKey::MuteVolume,
];

const MODIFIER_KEYS: [ModifierKey; 14] = [
    ModifierKey::LeftShift,
    ModifierKey::LeftControl,
    ModifierKey::LeftAlt,
    ModifierKey::LeftSuper,
    ModifierKey::LeftHyper,
    ModifierKey::LeftMeta,
    ModifierKey::RightShift,
    ModifierKey::RightControl,
    ModifierKey::RightAlt,
    ModifierKey::RightSuper,
    ModifierKey::RightHyper,
    ModifierKey::RightMeta,
    ModifierKey::IsoLevel3Shift,
    ModifierKey::IsoLevel5Shift,
];

fn pick<T: Copy>(u: &mut Unstructured<'_>, items: &[T]) -> Result<T> {
    Ok(*u.choose(items)?)
}

fn key(u: &mut Unstructured<'_>) -> Result<Key> {
    Ok(match u.int_in_range(0..=4)? {
        0 => Key::Named(pick(u, &NAMED)?),
        1 => Key::Named(NamedKey::F(u.arbitrary()?)),
        2 => Key::Named(if u.arbitrary()? {
            NamedKey::Media(pick(u, &MEDIA)?)
        } else {
            NamedKey::Modifier(pick(u, &MODIFIER_KEYS)?)
        }),
        3 => Key::Keypad(match u.int_in_range(0..=8)? {
            0 => KeypadKey::Digit(u.arbitrary()?),
            1 => KeypadKey::Decimal,
            2 => KeypadKey::Separator,
            3 => KeypadKey::Divide,
            4 => KeypadKey::Multiply,
            5 => KeypadKey::Subtract,
            6 => KeypadKey::Add,
            7 => KeypadKey::Enter,
            _ => KeypadKey::Equal,
        }),
        _ => Key::Character {
            text: u.arbitrary()?,
            base: u.arbitrary()?,
            physical_base: u.arbitrary()?,
        },
    })
}

fn protocol(u: &mut Unstructured<'_>) -> Result<KeyboardProtocol> {
    Ok(match u.int_in_range(0..=3)? {
        0 => KeyboardProtocol::Legacy,
        1 => KeyboardProtocol::ModifyOtherKeys(ModifyOtherKeysLevel::One),
        2 => KeyboardProtocol::ModifyOtherKeys(ModifyOtherKeysLevel::Two),
        _ => KeyboardProtocol::Kitty(KittyFlags::from_bits_truncate(u.arbitrary()?)),
    })
}

fn build(u: &mut Unstructured<'_>) -> Result<(KeyEvent, KeyModes, OptionAsMeta)> {
    let event = KeyEvent {
        key: key(u)?,
        modifiers: Modifiers::from_bits_truncate(u.arbitrary()?),
        kind: match u.int_in_range(0..=2)? {
            0 => KeyEventKind::Press,
            1 => KeyEventKind::Repeat,
            _ => KeyEventKind::Release,
        },
    };
    let modes = KeyModes {
        app_cursor: u.arbitrary()?,
        app_keypad: u.arbitrary()?,
        line_feed_new_line: u.arbitrary()?,
        protocol: protocol(u)?,
    };
    let meta = match u.int_in_range(0..=3)? {
        0 => OptionAsMeta::None,
        1 => OptionAsMeta::Left,
        2 => OptionAsMeta::Right,
        _ => OptionAsMeta::Both,
    };
    Ok((event, modes, meta))
}

fuzz_target!(|data: &[u8]| {
    let mut u = Unstructured::new(data);
    if let Ok((event, modes, meta)) = build(&mut u) {
        let _ = encode_key(&event, &modes, meta);
    }
});
