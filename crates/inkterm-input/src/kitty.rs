//! Kitty keyboard protocol encoder (SPEC FR-VT-7), all five progressive enhancement flags.
//!
//! Reference: "Comprehensive keyboard handling in terminals",
//! <https://sw.kovidgoyal.net/kitty/keyboard-protocol/> (key codes, modifiers, event types,
//! alternate keys, associated text, the functional key table). Where the specification leaves a
//! choice open, kitty's own encoder decides (`kitty/key_encoding.c`, `encode_glfw_key_event`,
//! `encode_function_key`, `convert_glfw_mods`; expectations in `kitty_tests/keys.py`):
//!
//! - Legacy mode is "no disambiguate (0b1), no report event types (0b10), no report all keys
//!   (0b1000)", i.e. only 0b100 and/or 0b10000: presses of keys legacy can encode use the legacy
//!   xterm encoder (DECCKM/DECKPAM included); keys legacy has no sequence for (F25 and up, Print
//!   Screen, Pause, Scroll Lock, media keys) use `CSI u`.
//! - With "report event types" but without disambiguation kitty leaves legacy mode for
//!   functional keys: unmodified Escape is still ESC, unmodified Enter/Tab/Backspace their byte,
//!   every other functional key its `CSI` form (F1 `CSI P`, Up `CSI A` whatever DECCKM says).
//!   Keypad keys are their main-keyboard equivalents. Text keys type their text; Ctrl/Option
//!   combinations use the legacy encoder.
//! - A key that types text (no Ctrl/Super/Hyper/Meta/Meta-Option held) sends the text on press
//!   and repeat unless "report all keys" is set; its release is `CSI u`.
//! - The press event type `:1` is never written (it is the default), as kitty does.
//! - Enter, Tab and Backspace without Shift/Alt/Ctrl/Super/Hyper/Meta send their legacy byte on
//!   press and repeat, and no release, unless "report all keys" is set.
//! - Caps Lock and Num Lock are reported in every `CSI` form (kitty `convert_glfw_mods` keeps
//!   them whenever a flag is set); they never turn typed text into an escape code.
//! - DECCKM and DECKPAM do not change `CSI` forms.
//!
//! macOS specifics (FR-IN-2): the Alt bit is set for either Option key. For a character key,
//! an Option key that composes text (not Meta under `option_as_meta`) has been applied to the
//! text already, so it neither forces an escape code nor suppresses associated text, and the
//! text is not reported as the shifted key. Command is the Super modifier: with the protocol
//! active, Command shortcuts the application did not consume (SPEC 6) are reported.

use std::fmt::Write as _;

use crate::key::{
    Key, KeyEvent, KeyEventKind, KeypadKey, MediaKey, ModifierKey, Modifiers, NamedKey,
    OptionAsMeta,
};
use crate::legacy::LegacyEncoder;
use crate::protocol::{KeyEncoder, KeyModes, KeyboardProtocol, KittyFlags};

/// Kitty keyboard protocol encoder; the flags come from `modes.protocol` (with any other protocol,
/// or with no flag set, it behaves like [`LegacyEncoder`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct KittyEncoder;

impl KeyEncoder for KittyEncoder {
    fn encode(
        &self,
        event: &KeyEvent,
        modes: &KeyModes,
        option_as_meta: OptionAsMeta,
    ) -> Option<Vec<u8>> {
        match modes.protocol {
            KeyboardProtocol::Kitty(flags) if !flags.is_empty() => {
                encode(event, *modes, option_as_meta, flags)
            }
            _ => LegacyEncoder.encode(event, modes, option_as_meta),
        }
    }
}

/// What kind of key the event is, for the protocol rules.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// A key that produces text (character keys, keypad keys other than Enter).
    Text,
    /// Enter, Tab, Backspace: legacy bytes unless modified or "report all keys".
    Terminator,
    /// Modifier and lock keys: reported only with "report all keys".
    Modifier,
    /// Every other functional key.
    Functional,
}

/// Functional key number and final byte (spec "Functional key definitions").
#[derive(Clone, Copy)]
struct Code {
    number: u32,
    final_byte: u8,
}

const fn u(number: u32) -> Code {
    Code {
        number,
        final_byte: b'u',
    }
}

const fn tilde(number: u32) -> Code {
    Code {
        number,
        final_byte: b'~',
    }
}

/// `CSI 1 ; m X` keys (`CSI X` when unmodified).
const fn letter(final_byte: u8) -> Code {
    Code {
        number: 1,
        final_byte,
    }
}

fn named_code(key: NamedKey) -> Option<(Code, Class)> {
    use Class::{Functional, Modifier, Terminator};
    Some(match key {
        NamedKey::Escape => (u(27), Functional),
        NamedKey::Enter => (u(13), Terminator),
        NamedKey::Tab => (u(9), Terminator),
        NamedKey::Backspace => (u(127), Terminator),
        NamedKey::Insert => (tilde(2), Functional),
        NamedKey::Delete => (tilde(3), Functional),
        NamedKey::ArrowLeft => (letter(b'D'), Functional),
        NamedKey::ArrowRight => (letter(b'C'), Functional),
        NamedKey::ArrowUp => (letter(b'A'), Functional),
        NamedKey::ArrowDown => (letter(b'B'), Functional),
        NamedKey::PageUp => (tilde(5), Functional),
        NamedKey::PageDown => (tilde(6), Functional),
        NamedKey::Home => (letter(b'H'), Functional),
        NamedKey::End => (letter(b'F'), Functional),
        NamedKey::CapsLock => (u(57358), Modifier),
        NamedKey::ScrollLock => (u(57359), Functional),
        NamedKey::NumLock => (u(57360), Modifier),
        NamedKey::PrintScreen => (u(57361), Functional),
        NamedKey::Pause => (u(57362), Functional),
        NamedKey::Menu => (u(57363), Functional),
        NamedKey::F(n) => (function_code(n)?, Functional),
        NamedKey::Media(m) => (u(57428 + media_offset(m)), Functional),
        NamedKey::Modifier(m) => (u(57441 + modifier_offset(m)), Modifier),
    })
}

fn function_code(n: u8) -> Option<Code> {
    Some(match n {
        1 => letter(b'P'),
        2 => letter(b'Q'),
        // The spec dropped `CSI R` for F3 (it collides with the cursor position report).
        3 => tilde(13),
        4 => letter(b'S'),
        5 => tilde(15),
        6 => tilde(17),
        7 => tilde(18),
        8 => tilde(19),
        9 => tilde(20),
        10 => tilde(21),
        11 => tilde(23),
        12 => tilde(24),
        13..=35 => u(57376 + u32::from(n - 13)),
        _ => return None,
    })
}

fn media_offset(key: MediaKey) -> u32 {
    match key {
        MediaKey::Play => 0,
        MediaKey::Pause => 1,
        MediaKey::PlayPause => 2,
        MediaKey::Reverse => 3,
        MediaKey::Stop => 4,
        MediaKey::FastForward => 5,
        MediaKey::Rewind => 6,
        MediaKey::TrackNext => 7,
        MediaKey::TrackPrevious => 8,
        MediaKey::Record => 9,
        MediaKey::LowerVolume => 10,
        MediaKey::RaiseVolume => 11,
        MediaKey::MuteVolume => 12,
    }
}

fn modifier_offset(key: ModifierKey) -> u32 {
    match key {
        ModifierKey::LeftShift => 0,
        ModifierKey::LeftControl => 1,
        ModifierKey::LeftAlt => 2,
        ModifierKey::LeftSuper => 3,
        ModifierKey::LeftHyper => 4,
        ModifierKey::LeftMeta => 5,
        ModifierKey::RightShift => 6,
        ModifierKey::RightControl => 7,
        ModifierKey::RightAlt => 8,
        ModifierKey::RightSuper => 9,
        ModifierKey::RightHyper => 10,
        ModifierKey::RightMeta => 11,
        ModifierKey::IsoLevel3Shift => 12,
        ModifierKey::IsoLevel5Shift => 13,
    }
}

fn keypad_number(key: KeypadKey) -> Option<u32> {
    Some(match key {
        KeypadKey::Digit(d) if d <= 9 => 57399 + u32::from(d),
        KeypadKey::Digit(_) => return None,
        KeypadKey::Decimal => 57409,
        KeypadKey::Divide => 57410,
        KeypadKey::Multiply => 57411,
        KeypadKey::Subtract => 57412,
        KeypadKey::Add => 57413,
        KeypadKey::Enter => 57414,
        KeypadKey::Equal => 57415,
        KeypadKey::Separator => 57416,
    })
}

/// True for C0, DEL and C1 code points, which associated text and alternates must not contain.
fn is_control(c: char) -> bool {
    matches!(c, '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

/// The key as the protocol sees it.
struct Resolved<'a> {
    code: Code,
    class: Class,
    /// The text the key produces (character and keypad keys).
    text: &'a str,
    /// Shifted-key alternate candidate (character keys only).
    shifted: Option<char>,
    /// Base-layout-key alternate (character keys only).
    base_layout: Option<char>,
    /// Legacy xterm has a sequence for this key.
    has_legacy: bool,
}

/// `disambiguate`: with it, keypad keys have their own numbers; without it they are the
/// main-keyboard keys they type (kitty `convert_kp_key_to_normal_key`).
fn resolve<'a>(
    event: &'a KeyEvent,
    keypad_text: &'a mut [u8; 4],
    disambiguate: bool,
) -> Option<Resolved<'a>> {
    Some(match &event.key {
        Key::Character {
            text,
            base,
            physical_base,
        } => {
            let mut chars = text.chars();
            let shifted = match (chars.next(), chars.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            };
            Resolved {
                code: u(u32::from(*base)),
                class: Class::Text,
                text,
                shifted,
                base_layout: *physical_base,
                has_legacy: true,
            }
        }
        Key::Keypad(key) => {
            let number = keypad_number(*key)?;
            let (class, text, code) = match key.numeric_char() {
                Some('\r') if !disambiguate => (Class::Terminator, "", u(13)),
                Some('\r') | None => (Class::Functional, "", u(number)),
                Some(c) if !disambiguate => {
                    (Class::Text, &*c.encode_utf8(keypad_text), u(u32::from(c)))
                }
                Some(c) => (Class::Text, &*c.encode_utf8(keypad_text), u(number)),
            };
            Resolved {
                code,
                class,
                text,
                shifted: None,
                base_layout: None,
                has_legacy: true,
            }
        }
        Key::Named(key) => {
            let (code, class) = named_code(*key)?;
            let has_legacy = match key {
                NamedKey::F(n) => *n <= 24,
                NamedKey::CapsLock
                | NamedKey::ScrollLock
                | NamedKey::NumLock
                | NamedKey::PrintScreen
                | NamedKey::Pause
                | NamedKey::Media(_)
                | NamedKey::Modifier(_) => false,
                _ => true,
            };
            Resolved {
                code,
                class,
                text: "",
                shifted: None,
                base_layout: None,
                has_legacy,
            }
        }
    })
}

fn encode(
    event: &KeyEvent,
    modes: KeyModes,
    option_as_meta: OptionAsMeta,
    flags: KittyFlags,
) -> Option<Vec<u8>> {
    let report_events = flags.contains(KittyFlags::REPORT_EVENT_TYPES);
    let report_all = flags.contains(KittyFlags::REPORT_ALL_AS_ESCAPES);
    // "Report all keys" implies disambiguation (spec, "Report all keys as escape codes").
    let disambiguate = report_all || flags.contains(KittyFlags::DISAMBIGUATE);

    // Without event reporting there are no releases and a repeat is a press.
    let kind = match event.kind {
        KeyEventKind::Release if !report_events => return None,
        KeyEventKind::Repeat if !report_events => KeyEventKind::Press,
        kind => kind,
    };

    let mut keypad_buf = [0; 4];
    let key = resolve(event, &mut keypad_buf, disambiguate)?;
    let mods = event.modifiers;

    if key.class == Class::Modifier && !report_all {
        return None;
    }

    // Command combinations are not reported without disambiguation (legacy never sends them).
    if !disambiguate && mods.super_key() {
        return None;
    }
    // kitty `legacy_mode`: only "report alternates" and/or "report associated text" are set.
    if !disambiguate && !report_events && key.has_legacy {
        return LegacyEncoder.encode(event, &modes, option_as_meta);
    }

    // Modifiers that turn a key into a shortcut. A composing Option is part of a character
    // key's text, not a shortcut modifier.
    let alt_shortcut = if key.class == Class::Text {
        mods.meta(option_as_meta)
    } else {
        mods.alt()
    };
    let shortcut =
        mods.ctrl() || mods.super_key() || mods.hyper() || mods.meta_key() || alt_shortcut;

    if !report_all && key.class == Class::Terminator && !shortcut && !mods.shift() {
        // Legacy bytes for Enter/Tab/Backspace so a shell stays usable (spec, "Disambiguate");
        // their releases need "report all keys" (spec note under "Report event types").
        return match (kind, key.code.number) {
            (KeyEventKind::Release, _) => None,
            (_, 13) => Some(b"\r".to_vec()),
            (_, 9) => Some(b"\t".to_vec()),
            _ => Some(b"\x7f".to_vec()),
        };
    }
    if !report_all && key.class == Class::Terminator && kind == KeyEventKind::Release {
        return None;
    }

    if !report_all && key.class == Class::Text && kind != KeyEventKind::Release {
        if !shortcut {
            // A key that types text sends the text on press and repeat (kitty
            // `send_text_standalone`; Shift and lock states allowed).
            if key.text.is_empty() {
                // A dead key or an IME in progress: nothing to send.
                return None;
            }
            if !key.text.chars().any(is_control) {
                return Some(key.text.as_bytes().to_vec());
            }
        } else if !disambiguate && !mods.hyper() && !mods.meta_key() {
            // "Report event types" without disambiguation: Ctrl/Option combinations keep
            // their legacy bytes (kitty `encode_printable_ascii_key_legacy`).
            return LegacyEncoder.encode(event, &modes, option_as_meta);
        }
    }
    if !disambiguate
        && kind != KeyEventKind::Release
        && matches!(event.key, Key::Named(NamedKey::Escape))
        && !shortcut
        && !mods.shift()
    {
        return Some(b"\x1b".to_vec());
    }

    Some(csi(&key, mods, kind, option_as_meta, flags))
}

/// The `CSI` form: `CSI number:alternates ; modifiers:event ; text final`, or
/// `CSI 1 ; modifiers:event X` for the letter-final keys.
fn csi(
    key: &Resolved<'_>,
    mods: Modifiers,
    kind: KeyEventKind,
    option_as_meta: OptionAsMeta,
    flags: KittyFlags,
) -> Vec<u8> {
    let report_events = flags.contains(KittyFlags::REPORT_EVENT_TYPES);
    let bits = u32::from(mods.shift())
        | u32::from(mods.alt()) << 1
        | u32::from(mods.ctrl()) << 2
        | u32::from(mods.super_key()) << 3
        | u32::from(mods.hyper()) << 4
        | u32::from(mods.meta_key()) << 5
        // Lock states are reported in every `CSI` form (kitty `convert_glfw_mods`).
        | u32::from(mods.caps_lock()) << 6
        | u32::from(mods.num_lock()) << 7;
    let mods_value = bits + 1;
    let event_type = match kind {
        _ if !report_events => None,
        KeyEventKind::Press => None,
        KeyEventKind::Repeat => Some(2),
        KeyEventKind::Release => Some(3),
    };

    let mut out = String::from("\x1b[");
    if key.code.final_byte != b'u' && key.code.final_byte != b'~' {
        if mods_value > 1 || event_type.is_some() {
            let _ = write!(out, "1;{mods_value}");
            if let Some(e) = event_type {
                let _ = write!(out, ":{e}");
            }
        }
        out.push(char::from(key.code.final_byte));
        return out.into_bytes();
    }

    let _ = write!(out, "{}", key.code.number);
    if flags.contains(KittyFlags::REPORT_ALTERNATES) && key.code.final_byte == b'u' {
        let code = char::from_u32(key.code.number);
        let shifted = key.shifted.filter(|&c| {
            mods.shift()
                && !mods.composing_option(option_as_meta)
                && Some(c) != code
                && !is_control(c)
        });
        let base_layout = key
            .base_layout
            .filter(|&c| Some(c) != code && !is_control(c));
        match (shifted, base_layout) {
            (Some(s), Some(b)) => {
                let _ = write!(out, ":{}:{}", u32::from(s), u32::from(b));
            }
            (Some(s), None) => {
                let _ = write!(out, ":{}", u32::from(s));
            }
            (None, Some(b)) => {
                let _ = write!(out, "::{}", u32::from(b));
            }
            (None, None) => {}
        }
    }

    let text_prevented = mods.ctrl()
        || mods.super_key()
        || mods.hyper()
        || mods.meta_key()
        || mods.meta(option_as_meta);
    let text: Vec<u32> = if flags.contains(KittyFlags::REPORT_TEXT)
        && kind != KeyEventKind::Release
        && !text_prevented
    {
        key.text
            .chars()
            .filter(|&c| !is_control(c))
            .map(u32::from)
            .collect()
    } else {
        Vec::new()
    };

    let has_mods_field = mods_value > 1 || event_type.is_some();
    if has_mods_field {
        let _ = write!(out, ";{mods_value}");
        if let Some(e) = event_type {
            let _ = write!(out, ":{e}");
        }
    }
    if !text.is_empty() {
        out.push_str(if has_mods_field { ";" } else { ";;" });
        for (i, c) in text.iter().enumerate() {
            if i > 0 {
                out.push(':');
            }
            let _ = write!(out, "{c}");
        }
    }
    out.push(char::from(key.code.final_byte));
    out.into_bytes()
}
