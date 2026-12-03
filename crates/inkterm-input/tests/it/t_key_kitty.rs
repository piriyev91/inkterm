//! T-KEY (SPEC 10): kitty keyboard protocol, all five progressive enhancement flags.
//!
//! Expected bytes are built here from the protocol specification
//! (<https://sw.kovidgoyal.net/kitty/keyboard-protocol/>), not from the encoder: the
//! "Functional key definitions" table is transcribed below, the modifier value is `1 +` the bit
//! field of section "Modifiers", event types follow "Event types", alternates "Key codes" and
//! associated text "Text as code points". Exhaustive tables cover every functional and keypad key
//! and the US-layout text keys x every modifier set (Shift, Control, left/right Option, Command,
//! Hyper, Meta, Caps Lock, Num Lock) x press/repeat/release x flags 0b1, 0b11, 0b1111, 0b11111.
//! A literal table cross-checks kitty's own test expectations (`kitty_tests/keys.py`) and
//! Ghostty's kitty encoder tests (MIT, `src/input/key_encode.zig`).
//!
//! Choices the spec leaves open, pinned here (see `src/kitty.rs`): the press event type `:1` is
//! never written; a key that types text sends the text on press and repeat and only its release
//! is `CSI u` (kitty `key_encoding.c`, `send_text_standalone`); DECCKM/DECKPAM do not change `CSI`
//! forms; the Alt bit is set for either Option key, but a composing Option (FR-IN-2) neither
//! forces an escape code nor suppresses associated text.

use inkterm_input::{
    Key, KeyEvent, KeyEventKind, KeyModes, KeyboardProtocol, KeypadKey, KittyFlags, MediaKey,
    ModifierKey, Modifiers, NamedKey, OptionAsMeta, encode_key,
};

/// Spec "Functional key definitions" (key, CSI number, final byte).
const FUNCTIONAL: &[(NamedKey, u32, u8)] = &[
    (NamedKey::Escape, 27, b'u'),
    (NamedKey::Enter, 13, b'u'),
    (NamedKey::Tab, 9, b'u'),
    (NamedKey::Backspace, 127, b'u'),
    (NamedKey::Insert, 2, b'~'),
    (NamedKey::Delete, 3, b'~'),
    (NamedKey::ArrowLeft, 1, b'D'),
    (NamedKey::ArrowRight, 1, b'C'),
    (NamedKey::ArrowUp, 1, b'A'),
    (NamedKey::ArrowDown, 1, b'B'),
    (NamedKey::PageUp, 5, b'~'),
    (NamedKey::PageDown, 6, b'~'),
    (NamedKey::Home, 1, b'H'),
    (NamedKey::End, 1, b'F'),
    (NamedKey::CapsLock, 57358, b'u'),
    (NamedKey::ScrollLock, 57359, b'u'),
    (NamedKey::NumLock, 57360, b'u'),
    (NamedKey::PrintScreen, 57361, b'u'),
    (NamedKey::Pause, 57362, b'u'),
    (NamedKey::Menu, 57363, b'u'),
    (NamedKey::F(1), 1, b'P'),
    (NamedKey::F(2), 1, b'Q'),
    (NamedKey::F(3), 13, b'~'),
    (NamedKey::F(4), 1, b'S'),
    (NamedKey::F(5), 15, b'~'),
    (NamedKey::F(6), 17, b'~'),
    (NamedKey::F(7), 18, b'~'),
    (NamedKey::F(8), 19, b'~'),
    (NamedKey::F(9), 20, b'~'),
    (NamedKey::F(10), 21, b'~'),
    (NamedKey::F(11), 23, b'~'),
    (NamedKey::F(12), 24, b'~'),
    (NamedKey::F(13), 57376, b'u'),
    (NamedKey::F(14), 57377, b'u'),
    (NamedKey::F(15), 57378, b'u'),
    (NamedKey::F(16), 57379, b'u'),
    (NamedKey::F(17), 57380, b'u'),
    (NamedKey::F(18), 57381, b'u'),
    (NamedKey::F(19), 57382, b'u'),
    (NamedKey::F(20), 57383, b'u'),
    (NamedKey::F(21), 57384, b'u'),
    (NamedKey::F(22), 57385, b'u'),
    (NamedKey::F(23), 57386, b'u'),
    (NamedKey::F(24), 57387, b'u'),
    (NamedKey::F(25), 57388, b'u'),
    (NamedKey::F(26), 57389, b'u'),
    (NamedKey::F(27), 57390, b'u'),
    (NamedKey::F(28), 57391, b'u'),
    (NamedKey::F(29), 57392, b'u'),
    (NamedKey::F(30), 57393, b'u'),
    (NamedKey::F(31), 57394, b'u'),
    (NamedKey::F(32), 57395, b'u'),
    (NamedKey::F(33), 57396, b'u'),
    (NamedKey::F(34), 57397, b'u'),
    (NamedKey::F(35), 57398, b'u'),
    (NamedKey::Media(MediaKey::Play), 57428, b'u'),
    (NamedKey::Media(MediaKey::Pause), 57429, b'u'),
    (NamedKey::Media(MediaKey::PlayPause), 57430, b'u'),
    (NamedKey::Media(MediaKey::Reverse), 57431, b'u'),
    (NamedKey::Media(MediaKey::Stop), 57432, b'u'),
    (NamedKey::Media(MediaKey::FastForward), 57433, b'u'),
    (NamedKey::Media(MediaKey::Rewind), 57434, b'u'),
    (NamedKey::Media(MediaKey::TrackNext), 57435, b'u'),
    (NamedKey::Media(MediaKey::TrackPrevious), 57436, b'u'),
    (NamedKey::Media(MediaKey::Record), 57437, b'u'),
    (NamedKey::Media(MediaKey::LowerVolume), 57438, b'u'),
    (NamedKey::Media(MediaKey::RaiseVolume), 57439, b'u'),
    (NamedKey::Media(MediaKey::MuteVolume), 57440, b'u'),
    (NamedKey::Modifier(ModifierKey::LeftShift), 57441, b'u'),
    (NamedKey::Modifier(ModifierKey::LeftControl), 57442, b'u'),
    (NamedKey::Modifier(ModifierKey::LeftAlt), 57443, b'u'),
    (NamedKey::Modifier(ModifierKey::LeftSuper), 57444, b'u'),
    (NamedKey::Modifier(ModifierKey::LeftHyper), 57445, b'u'),
    (NamedKey::Modifier(ModifierKey::LeftMeta), 57446, b'u'),
    (NamedKey::Modifier(ModifierKey::RightShift), 57447, b'u'),
    (NamedKey::Modifier(ModifierKey::RightControl), 57448, b'u'),
    (NamedKey::Modifier(ModifierKey::RightAlt), 57449, b'u'),
    (NamedKey::Modifier(ModifierKey::RightSuper), 57450, b'u'),
    (NamedKey::Modifier(ModifierKey::RightHyper), 57451, b'u'),
    (NamedKey::Modifier(ModifierKey::RightMeta), 57452, b'u'),
    (NamedKey::Modifier(ModifierKey::IsoLevel3Shift), 57453, b'u'),
    (NamedKey::Modifier(ModifierKey::IsoLevel5Shift), 57454, b'u'),
];

/// Spec "Functional key definitions", keypad rows (key, CSI number, text on a Mac keypad).
const KEYPAD: &[(KeypadKey, u32, Option<char>)] = &[
    (KeypadKey::Digit(0), 57399, Some('0')),
    (KeypadKey::Digit(1), 57400, Some('1')),
    (KeypadKey::Digit(2), 57401, Some('2')),
    (KeypadKey::Digit(3), 57402, Some('3')),
    (KeypadKey::Digit(4), 57403, Some('4')),
    (KeypadKey::Digit(5), 57404, Some('5')),
    (KeypadKey::Digit(6), 57405, Some('6')),
    (KeypadKey::Digit(7), 57406, Some('7')),
    (KeypadKey::Digit(8), 57407, Some('8')),
    (KeypadKey::Digit(9), 57408, Some('9')),
    (KeypadKey::Decimal, 57409, Some('.')),
    (KeypadKey::Divide, 57410, Some('/')),
    (KeypadKey::Multiply, 57411, Some('*')),
    (KeypadKey::Subtract, 57412, Some('-')),
    (KeypadKey::Add, 57413, Some('+')),
    (KeypadKey::Enter, 57414, None),
    (KeypadKey::Equal, 57415, Some('=')),
    (KeypadKey::Separator, 57416, Some(',')),
];

/// US layout: (unshifted, shifted) for the 47 keys and Space.
const US: &[(char, char)] = &[
    ('`', '~'),
    ('1', '!'),
    ('2', '@'),
    ('3', '#'),
    ('4', '$'),
    ('5', '%'),
    ('6', '^'),
    ('7', '&'),
    ('8', '*'),
    ('9', '('),
    ('0', ')'),
    ('-', '_'),
    ('=', '+'),
    ('q', 'Q'),
    ('w', 'W'),
    ('e', 'E'),
    ('r', 'R'),
    ('t', 'T'),
    ('y', 'Y'),
    ('u', 'U'),
    ('i', 'I'),
    ('o', 'O'),
    ('p', 'P'),
    ('[', '{'),
    (']', '}'),
    ('\\', '|'),
    ('a', 'A'),
    ('s', 'S'),
    ('d', 'D'),
    ('f', 'F'),
    ('g', 'G'),
    ('h', 'H'),
    ('j', 'J'),
    ('k', 'K'),
    ('l', 'L'),
    (';', ':'),
    ('\'', '"'),
    ('z', 'Z'),
    ('x', 'X'),
    ('c', 'C'),
    ('v', 'V'),
    ('b', 'B'),
    ('n', 'N'),
    ('m', 'M'),
    (',', '<'),
    ('.', '>'),
    ('/', '?'),
    (' ', ' '),
];

/// Russian (ЙЦУКЕН) layout: (unshifted, shifted, US key of the same physical key).
const RU: &[(char, char, char)] = &[
    ('й', 'Й', 'q'),
    ('ц', 'Ц', 'w'),
    ('у', 'У', 'e'),
    ('к', 'К', 'r'),
    ('е', 'Е', 't'),
    ('н', 'Н', 'y'),
    ('г', 'Г', 'u'),
    ('ш', 'Ш', 'i'),
    ('щ', 'Щ', 'o'),
    ('з', 'З', 'p'),
    ('х', 'Х', '['),
    ('ъ', 'Ъ', ']'),
    ('ф', 'Ф', 'a'),
    ('ы', 'Ы', 's'),
    ('в', 'В', 'd'),
    ('а', 'А', 'f'),
    ('п', 'П', 'g'),
    ('р', 'Р', 'h'),
    ('о', 'О', 'j'),
    ('л', 'Л', 'k'),
    ('д', 'Д', 'l'),
    ('ж', 'Ж', ';'),
    ('э', 'Э', '\''),
    ('я', 'Я', 'z'),
    ('ч', 'Ч', 'x'),
    ('с', 'С', 'c'),
    ('м', 'М', 'v'),
    ('и', 'И', 'b'),
    ('т', 'Т', 'n'),
    ('ь', 'Ь', 'm'),
    ('б', 'Б', ','),
    ('ю', 'Ю', '.'),
];

/// The flag sets T-KEY requires, as raw bits (spec "Progressive enhancement" table).
const FLAG_SETS: [u8; 4] = [0b1, 0b11, 0b1111, 0b1_1111];
const EVENT_TYPES: u8 = 0b10;
const ALTERNATES: u8 = 0b100;
const ALL_KEYS: u8 = 0b1000;
const TEXT: u8 = 0b1_0000;

const OAMS: [OptionAsMeta; 4] = [
    OptionAsMeta::None,
    OptionAsMeta::Left,
    OptionAsMeta::Right,
    OptionAsMeta::Both,
];
const KINDS: [KeyEventKind; 3] = [
    KeyEventKind::Press,
    KeyEventKind::Repeat,
    KeyEventKind::Release,
];

fn all_modifiers() -> impl Iterator<Item = Modifiers> {
    (0..=Modifiers::ALL.bits()).map(Modifiers::from_bits_truncate)
}

fn has(m: Modifiers, bit: Modifiers) -> bool {
    m.bits() & bit.bits() != 0
}

/// Spec "Modifiers" bit field, without `1 +`; Alt is either Option key.
fn modifier_bits(m: Modifiers, with_locks: bool) -> u32 {
    let table = [
        (Modifiers::SHIFT, 1),
        (Modifiers::LEFT_ALT, 2),
        (Modifiers::RIGHT_ALT, 2),
        (Modifiers::CTRL, 4),
        (Modifiers::SUPER, 8),
        (Modifiers::HYPER, 16),
        (Modifiers::META, 32),
        (Modifiers::CAPS_LOCK, 64),
        (Modifiers::NUM_LOCK, 128),
    ];
    table
        .iter()
        .filter(|&&(bit, value)| has(m, bit) && (with_locks || value < 64))
        .fold(0, |acc, &(_, value)| acc | value)
}

/// Which Option keys act as Meta under `oam` (left, right), straight from FR-IN-2.
fn meta_sides(oam: OptionAsMeta) -> (bool, bool) {
    match oam {
        OptionAsMeta::None => (false, false),
        OptionAsMeta::Left => (true, false),
        OptionAsMeta::Right => (false, true),
        OptionAsMeta::Both => (true, true),
    }
}

/// An Option key acting as Meta under `oam` is held.
fn meta_option(m: Modifiers, oam: OptionAsMeta) -> bool {
    let (left, right) = meta_sides(oam);
    (left && has(m, Modifiers::LEFT_ALT)) || (right && has(m, Modifiers::RIGHT_ALT))
}

/// An Option key that composes text under `oam` is held.
fn composing_option(m: Modifiers, oam: OptionAsMeta) -> bool {
    let (left, right) = meta_sides(oam);
    (!left && has(m, Modifiers::LEFT_ALT)) || (!right && has(m, Modifiers::RIGHT_ALT))
}

/// `":2"` / `":3"` when event types are reported (spec "Event types"; press is the default).
fn event_suffix(kind: KeyEventKind, flags: u8) -> Option<u32> {
    if flags & EVENT_TYPES == 0 {
        return None;
    }
    match kind {
        KeyEventKind::Press => None,
        KeyEventKind::Repeat => Some(2),
        KeyEventKind::Release => Some(3),
    }
}

/// `CSI number[:alternates][;mods[:event]][;text] final` (spec "An overview").
fn csi_u(
    number: u32,
    alternates: &str,
    value: u32,
    event: Option<u32>,
    text: &[char],
    final_byte: u8,
) -> Vec<u8> {
    let mut s = format!("\x1b[{number}{alternates}");
    let mods_field = value > 1 || event.is_some();
    if mods_field {
        s.push(';');
        s.push_str(&value.to_string());
        if let Some(e) = event {
            s.push(':');
            s.push_str(&e.to_string());
        }
    }
    if !text.is_empty() {
        s += if mods_field { ";" } else { ";;" };
        let cps: Vec<String> = text.iter().map(|&c| u32::from(c).to_string()).collect();
        s += &cps.join(":");
    }
    s.push(char::from(final_byte));
    s.into_bytes()
}

/// `CSI 1 ; mods[:event] X`, or `CSI X` with no modifier and no event type.
fn csi_letter(value: u32, event: Option<u32>, final_byte: u8) -> Vec<u8> {
    let f = char::from(final_byte);
    match event {
        Some(e) => format!("\x1b[1;{value}:{e}{f}").into_bytes(),
        None if value > 1 => format!("\x1b[1;{value}{f}").into_bytes(),
        None => format!("\x1b[{f}").into_bytes(),
    }
}

fn kitty_modes(flags: u8, app: bool) -> KeyModes {
    KeyModes {
        app_cursor: app,
        app_keypad: app,
        line_feed_new_line: false,
        protocol: KeyboardProtocol::Kitty(KittyFlags::from_bits_truncate(flags)),
    }
}

/// Expected bytes for a functional key (flags always include "disambiguate" here).
fn expected_functional(
    key: NamedKey,
    number: u32,
    final_byte: u8,
    m: Modifiers,
    kind: KeyEventKind,
    flags: u8,
) -> Option<Vec<u8>> {
    let report_all = flags & ALL_KEYS != 0;
    if kind == KeyEventKind::Release && flags & EVENT_TYPES == 0 {
        return None;
    }
    // "Report all keys": "events for pressing modifier keys are reported" (lock keys included).
    let modifier_key = matches!(
        key,
        NamedKey::CapsLock | NamedKey::NumLock | NamedKey::Modifier(_)
    );
    if modifier_key && !report_all {
        return None;
    }
    let terminator = matches!(key, NamedKey::Enter | NamedKey::Tab | NamedKey::Backspace);
    if terminator && !report_all {
        // "Report event types" note: no release without "report all keys".
        if kind == KeyEventKind::Release {
            return None;
        }
        // "Disambiguate": Enter, Tab and Backspace "still generate the same bytes as in legacy
        // mode" (unmodified; lock states do not count).
        if modifier_bits(m, false) == 0 {
            return Some(match key {
                NamedKey::Enter => b"\r".to_vec(),
                NamedKey::Tab => b"\t".to_vec(),
                _ => b"\x7f".to_vec(),
            });
        }
    }
    let value = 1 + modifier_bits(m, true);
    let event = event_suffix(kind, flags);
    Some(if final_byte == b'u' || final_byte == b'~' {
        csi_u(number, "", value, event, &[], final_byte)
    } else {
        csi_letter(value, event, final_byte)
    })
}

#[test]
fn functional_keys_every_modifier_and_flag_set() {
    let mut n = 0;
    for &(key, number, final_byte) in FUNCTIONAL {
        for flags in FLAG_SETS {
            for m in all_modifiers() {
                for kind in KINDS {
                    let want = expected_functional(key, number, final_byte, m, kind, flags);
                    let ev = KeyEvent {
                        key: Key::Named(key),
                        modifiers: m,
                        kind,
                    };
                    // Option side and DECCKM/DECKPAM do not matter for functional keys.
                    for oam in [OptionAsMeta::Left, OptionAsMeta::None] {
                        for app in [false, true] {
                            assert_eq!(
                                encode_key(&ev, &kitty_modes(flags, app), oam),
                                want,
                                "{key:?} {m:?} {kind:?} flags {flags:#b} {oam:?} app {app}"
                            );
                            n += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(n, FUNCTIONAL.len() * 4 * 512 * 3 * 4);
}

/// A text-producing key as the spec describes it.
struct TextKey<'a> {
    /// Key code (the unshifted key, or the keypad number).
    number: u32,
    /// The text it produces.
    text: &'a [char],
    /// Shifted-key alternate candidate.
    shifted: Option<char>,
    /// Base-layout-key alternate candidate.
    base_layout: Option<char>,
}

/// Expected bytes for a text-producing key (flags always include "disambiguate").
fn expected_text(
    key: &TextKey<'_>,
    m: Modifiers,
    oam: OptionAsMeta,
    kind: KeyEventKind,
    flags: u8,
) -> Option<Vec<u8>> {
    let &TextKey {
        number,
        text,
        shifted,
        base_layout,
    } = key;
    let report_all = flags & ALL_KEYS != 0;
    if kind == KeyEventKind::Release && flags & EVENT_TYPES == 0 {
        return None;
    }
    let kind = if kind == KeyEventKind::Repeat && flags & EVENT_TYPES == 0 {
        KeyEventKind::Press
    } else {
        kind
    };
    // Modifiers that make the key a shortcut rather than typed text; a composing Option has
    // already produced the text.
    let shortcut = [
        Modifiers::CTRL,
        Modifiers::SUPER,
        Modifiers::HYPER,
        Modifiers::META,
    ]
    .iter()
    .any(|&b| has(m, b))
        || meta_option(m, oam);
    // A key that types text sends the text on press and repeat ("Disambiguate": text keys stay
    // text; kitty key_encoding.c `send_text_standalone` covers PRESS and REPEAT). Lock states
    // do not count ("Lock modifiers are not reported for text producing keys").
    if !report_all && kind != KeyEventKind::Release && !shortcut {
        return Some(text.iter().collect::<String>().into_bytes());
    }
    // Once escape-coded, every modifier bit including the locks is reported ("Modifiers": "If a
    // modifier is active ... the key event must have the bit for that modifier set").
    let value = 1 + modifier_bits(m, true);
    let mut alternates = String::new();
    if flags & ALTERNATES != 0 {
        let code = char::from_u32(number);
        let s = shifted
            .filter(|&c| has(m, Modifiers::SHIFT) && !composing_option(m, oam) && Some(c) != code);
        let b = base_layout.filter(|&c| Some(c) != code);
        alternates = match (s, b) {
            (Some(s), Some(b)) => format!(":{}:{}", u32::from(s), u32::from(b)),
            (Some(s), None) => format!(":{}", u32::from(s)),
            (None, Some(b)) => format!("::{}", u32::from(b)),
            (None, None) => String::new(),
        };
    }
    let text: &[char] = if flags & TEXT != 0 && kind != KeyEventKind::Release && !shortcut {
        text
    } else {
        &[]
    };
    Some(csi_u(
        number,
        &alternates,
        value,
        event_suffix(kind, flags),
        text,
        b'u',
    ))
}

#[test]
fn us_text_keys_every_modifier_and_flag_set() {
    let mut n = 0;
    for &(base, shifted) in US {
        for m in all_modifiers() {
            let ch = if has(m, Modifiers::SHIFT) {
                shifted
            } else {
                base
            };
            let key = Key::character_with_physical(ch.to_string(), base, base);
            for flags in FLAG_SETS {
                for oam in OAMS {
                    for kind in KINDS {
                        let want = expected_text(
                            &TextKey {
                                number: u32::from(base),
                                text: &[ch],
                                shifted: Some(ch),
                                base_layout: Some(base),
                            },
                            m,
                            oam,
                            kind,
                            flags,
                        );
                        let ev = KeyEvent {
                            key: key.clone(),
                            modifiers: m,
                            kind,
                        };
                        assert_eq!(
                            encode_key(&ev, &kitty_modes(flags, false), oam),
                            want,
                            "{base:?} {m:?} {oam:?} {kind:?} flags {flags:#b}"
                        );
                        n += 1;
                    }
                }
            }
        }
    }
    assert_eq!(n, 48 * 512 * 4 * 4 * 3);
}

/// Non-Latin layout: the key code is the layout's character, the shifted key its capital and the
/// base layout key the US key of the same physical key (spec "Key codes").
#[test]
fn russian_text_keys_with_base_layout_alternates() {
    let mut n = 0;
    for &(base, shifted, us) in RU {
        for m in all_modifiers() {
            let ch = if has(m, Modifiers::SHIFT) {
                shifted
            } else {
                base
            };
            let key = Key::character_with_physical(ch.to_string(), base, us);
            for flags in FLAG_SETS {
                for kind in KINDS {
                    let oam = OptionAsMeta::Left;
                    let want = expected_text(
                        &TextKey {
                            number: u32::from(base),
                            text: &[ch],
                            shifted: Some(ch),
                            base_layout: Some(us),
                        },
                        m,
                        oam,
                        kind,
                        flags,
                    );
                    let ev = KeyEvent {
                        key: key.clone(),
                        modifiers: m,
                        kind,
                    };
                    assert_eq!(
                        encode_key(&ev, &kitty_modes(flags, false), oam),
                        want,
                        "{base:?} {m:?} {kind:?} {flags:#b}"
                    );
                    n += 1;
                }
            }
        }
    }
    assert_eq!(n, RU.len() * 512 * 4 * 3);
}

#[test]
fn keypad_every_modifier_and_flag_set() {
    for &(kp, number, text) in KEYPAD {
        for m in all_modifiers() {
            for flags in FLAG_SETS {
                for kind in KINDS {
                    for app in [false, true] {
                        let oam = OptionAsMeta::Left;
                        let want = match text {
                            // Keypad keys that type text behave like text keys.
                            Some(c) => expected_text(
                                &TextKey {
                                    number,
                                    text: &[c],
                                    shifted: None,
                                    base_layout: None,
                                },
                                m,
                                oam,
                                kind,
                                flags,
                            ),
                            // Keypad Enter is a non-text keypad key: always `CSI 57414 u`.
                            None => {
                                if kind == KeyEventKind::Release && flags & EVENT_TYPES == 0 {
                                    None
                                } else {
                                    let value = 1 + modifier_bits(m, true);
                                    Some(csi_u(
                                        number,
                                        "",
                                        value,
                                        event_suffix(kind, flags),
                                        &[],
                                        b'u',
                                    ))
                                }
                            }
                        };
                        let ev = KeyEvent {
                            key: Key::Keypad(kp),
                            modifiers: m,
                            kind,
                        };
                        assert_eq!(
                            encode_key(&ev, &kitty_modes(flags, app), oam),
                            want,
                            "{kp:?} {m:?} {kind:?} {flags:#b}"
                        );
                    }
                }
            }
        }
    }
}

/// Flags with neither "disambiguate", "report event types" nor "report all keys" are kitty's
/// legacy mode (`encode_function_key`: `legacy_mode`): presses keep legacy encoding; Command,
/// which legacy never sends, sends nothing for any event kind.
#[test]
fn flags_without_disambiguate_keep_legacy_presses() {
    let keys: Vec<Key> = FUNCTIONAL
        .iter()
        .filter(|(k, ..)| {
            !matches!(
                k,
                NamedKey::CapsLock
                    | NamedKey::NumLock
                    | NamedKey::ScrollLock
                    | NamedKey::PrintScreen
                    | NamedKey::Pause
                    | NamedKey::Media(_)
                    | NamedKey::Modifier(_)
            ) && !matches!(k, NamedKey::F(n) if *n > 24)
        })
        .map(|(k, ..)| Key::Named(*k))
        .chain(KEYPAD.iter().map(|(k, ..)| Key::Keypad(*k)))
        .chain(US.iter().map(|&(b, _)| Key::character(b.to_string(), b)))
        .collect();
    for flags in [ALTERNATES, TEXT, ALTERNATES | TEXT] {
        for key in &keys {
            for bits in 0..=Modifiers::STANDARD.bits() {
                let m = Modifiers::from_bits_truncate(bits);
                for app in [false, true] {
                    let ev = KeyEvent::press(key.clone(), m);
                    let modes = kitty_modes(flags, app);
                    let legacy = KeyModes {
                        protocol: KeyboardProtocol::Legacy,
                        ..modes
                    };
                    assert_eq!(
                        encode_key(&ev, &modes, OptionAsMeta::Left),
                        encode_key(&ev, &legacy, OptionAsMeta::Left)
                    );
                    if has(m, Modifiers::SUPER) {
                        for kind in KINDS {
                            let ev = KeyEvent { kind, ..ev.clone() };
                            assert_eq!(encode_key(&ev, &modes, OptionAsMeta::Left), None);
                        }
                    }
                }
            }
        }
    }
}

/// "Report event types" without disambiguation leaves kitty's legacy mode for functional keys
/// (`encode_function_key`, `legacy_mode` false): the disambiguated forms, whatever DECCKM says,
/// except unmodified Escape, which stays ESC on press and repeat.
#[test]
fn event_types_without_disambiguate_functional_keys() {
    for &(key, number, final_byte) in FUNCTIONAL {
        for flags in [EVENT_TYPES, EVENT_TYPES | ALTERNATES, EVENT_TYPES | TEXT] {
            for m in all_modifiers() {
                for kind in KINDS {
                    let ev = KeyEvent {
                        key: Key::Named(key),
                        modifiers: m,
                        kind,
                    };
                    let want = if has(m, Modifiers::SUPER) {
                        None
                    } else if key == NamedKey::Escape
                        && kind != KeyEventKind::Release
                        && modifier_bits(m, false) == 0
                    {
                        Some(b"\x1b".to_vec())
                    } else {
                        expected_functional(key, number, final_byte, m, kind, flags)
                    };
                    for app in [false, true] {
                        let got = encode_key(&ev, &kitty_modes(flags, app), OptionAsMeta::Left);
                        assert_eq!(got, want, "{key:?} {m:?} {kind:?} {flags:#b} app {app}");
                    }
                }
            }
        }
    }
}

/// Checks one literal case (`name` says where the expectation comes from).
fn check(name: &str, key: Key, m: Modifiers, kind: KeyEventKind, flags: u8, want: &str) {
    check_in(name, key, m, kind, flags, false, want);
}

/// [`check`] with DECCKM and DECKPAM set to `app`.
fn check_in(
    name: &str,
    key: Key,
    m: Modifiers,
    kind: KeyEventKind,
    flags: u8,
    app: bool,
    want: &str,
) {
    let ev = KeyEvent {
        key,
        modifiers: m,
        kind,
    };
    let got = encode_key(&ev, &kitty_modes(flags, app), OptionAsMeta::Left).unwrap_or_default();
    assert_eq!(String::from_utf8_lossy(&got), want, "{name}");
}

fn ch(text: &str, base: char) -> Key {
    Key::character_with_physical(text, base, base)
}

const fn named(key: NamedKey) -> Key {
    Key::Named(key)
}

const NONE: Modifiers = Modifiers::NONE;
const S: Modifiers = Modifiers::SHIFT;
const C: Modifiers = Modifiers::CTRL;
const A: Modifiers = Modifiers::LEFT_ALT;
const CAPS: Modifiers = Modifiers::CAPS_LOCK;
const NUM: Modifiers = Modifiers::NUM_LOCK;
const PRESS: KeyEventKind = KeyEventKind::Press;
const REPEAT: KeyEventKind = KeyEventKind::Repeat;
const RELEASE: KeyEventKind = KeyEventKind::Release;
const L_SHIFT: NamedKey = NamedKey::Modifier(ModifierKey::LeftShift);
const L_CTRL: NamedKey = NamedKey::Modifier(ModifierKey::LeftControl);

/// kitty's own expectations: `kitty_tests/keys.py`, `test_encode_key_event` (expected strings
/// only; `dq`/`tq`/`kq`/`eq` are its flag sets 0b1, 0b10 or 0b11, 0b1000, 0b11000).
#[test]
#[allow(clippy::too_many_lines, reason = "one table of literal cases")]
fn kitty_test_expectations() {
    use NamedKey::{ArrowUp, Backspace, CapsLock, Enter, Escape, Tab};
    check("dq a", ch("a", 'a'), NONE, PRESS, 0b1, "a");
    check("dq escape", named(Escape), NONE, PRESS, 0b1, "\x1b[27u");
    check("dq enter", named(Enter), NONE, PRESS, 0b1, "\r");
    check("dq shift+enter", named(Enter), S, PRESS, 0b1, "\x1b[13;2u");
    check("dq tab", named(Tab), NONE, PRESS, 0b1, "\t");
    check("dq backspace", named(Backspace), NONE, PRESS, 0b1, "\x7f");
    check("dq shift+tab", named(Tab), S, PRESS, 0b1, "\x1b[9;2u");
    check("dq ctrl+a", ch("a", 'a'), C, PRESS, 0b1, "\x1b[97;5u");
    check("dq alt+a", ch("a", 'a'), A, PRESS, 0b1, "\x1b[97;3u");
    check(
        "dq ctrl+shift+a",
        ch("A", 'a'),
        C | S,
        PRESS,
        0b1,
        "\x1b[97;6u",
    );
    check(
        "dq alt+shift+a",
        ch("A", 'a'),
        A | S,
        PRESS,
        0b1,
        "\x1b[97;4u",
    );
    check("dq ctrl+space", ch(" ", ' '), C, PRESS, 0b1, "\x1b[32;5u");
    let kp0 = Key::Keypad(KeypadKey::Digit(0));
    check("dq ctrl+kp0", kp0, C, PRESS, 0b1, "\x1b[57399;5u");
    check("dq up", named(ArrowUp), NONE, PRESS, 0b1, "\x1b[A");
    check("dq ctrl+up", named(ArrowUp), C, PRESS, 0b1, "\x1b[1;5A");
    check("tq a", ch("a", 'a'), NONE, PRESS, 0b10, "a");
    // keys.py's `tq(ord('a'), action=REPEAT)` -> `CSI 97;1:2u` is an event without text; a
    // key that types "a" sends the text on repeat (key_encoding.c `send_text_standalone`).
    check("tq a repeat", ch("a", 'a'), NONE, REPEAT, 0b10, "a");
    check(
        "tq a release",
        ch("a", 'a'),
        NONE,
        RELEASE,
        0b10,
        "\x1b[97;1:3u",
    );
    check(
        "tq shift+a release",
        ch("A", 'a'),
        S,
        RELEASE,
        0b10,
        "\x1b[97;2:3u",
    );
    check("tq backspace", named(Backspace), NONE, PRESS, 0b11, "\x7f");
    check(
        "tq backspace release",
        named(Backspace),
        NONE,
        RELEASE,
        0b11,
        "",
    );
    check(
        "tq locked enter",
        named(Enter),
        NUM | CAPS,
        PRESS,
        0b11,
        "\r",
    );
    check(
        "tq locked enter release",
        named(Enter),
        NUM | CAPS,
        RELEASE,
        0b11,
        "",
    );
    check("kq a", ch("a", 'a'), NONE, PRESS, 0b1000, "\x1b[97u");
    check(
        "kq a repeat",
        ch("a", 'a'),
        NONE,
        REPEAT,
        0b1000,
        "\x1b[97u",
    );
    check("kq ctrl+a", ch("a", 'a'), C, PRESS, 0b1000, "\x1b[97;5u");
    check("kq up", named(ArrowUp), NONE, PRESS, 0b1000, "\x1b[A");
    check(
        "kq left shift",
        named(L_SHIFT),
        NONE,
        PRESS,
        0b1000,
        "\x1b[57441u",
    );
    check("kq enter", named(Enter), NONE, PRESS, 0b1000, "\x1b[13u");
    check(
        "kq ctrl+enter",
        named(Enter),
        C,
        PRESS,
        0b1000,
        "\x1b[13;5u",
    );
    check("kq tab", named(Tab), NONE, PRESS, 0b1000, "\x1b[9u");
    check(
        "kq backspace",
        named(Backspace),
        NONE,
        PRESS,
        0b1000,
        "\x1b[127u",
    );
    check("eq a", ch("a", 'a'), NONE, PRESS, 0b1_1000, "\x1b[97;;97u");
    check(
        "eq shift+a",
        ch("A", 'a'),
        S,
        PRESS,
        0b1_1000,
        "\x1b[97;2;65u",
    );
    check(
        "eq text AB",
        ch("AB", 'a'),
        S,
        PRESS,
        0b1_1000,
        "\x1b[97;2;65:66u",
    );
    check("left shift", named(L_SHIFT), NONE, PRESS, 0b1, "");
    check("caps lock", named(CapsLock), NONE, PRESS, 0b1, "");
    // The spec's own example, "Text as code points": shift+a -> CSI 97 ; 2 ; 65 u.
    check(
        "spec shift+a",
        ch("A", 'a'),
        S,
        PRESS,
        0b1_1000,
        "\x1b[97;2;65u",
    );
}

/// Ghostty's kitty encoder tests (MIT, `src/input/key_encode.zig`, test names quoted).
#[test]
#[allow(clippy::too_many_lines, reason = "one table of literal cases")]
fn ghostty_test_expectations() {
    use NamedKey::{Backspace, Delete, Enter, Tab};
    let all = 0b1_1111;
    let no_events = 0b1_1101;
    check(
        "shift+backspace",
        named(Backspace),
        S,
        PRESS,
        0b1,
        "\x1b[127;2u",
    );
    check(
        "alt+backspace",
        named(Backspace),
        A,
        PRESS,
        0b1,
        "\x1b[127;3u",
    );
    check(
        "enter release",
        named(Enter),
        NONE,
        RELEASE,
        0b1011,
        "\x1b[13;1:3u",
    );
    check(
        "backspace release",
        named(Backspace),
        NONE,
        RELEASE,
        0b1011,
        "\x1b[127;1:3u",
    );
    check(
        "tab release",
        named(Tab),
        NONE,
        RELEASE,
        0b1011,
        "\x1b[9;1:3u",
    );
    check(
        "enter with all flags",
        named(Enter),
        NONE,
        PRESS,
        all,
        "\x1b[13u",
    );
    check(
        "ctrl with all flags",
        named(L_CTRL),
        C,
        PRESS,
        all,
        "\x1b[57442;5u",
    );
    check(
        "ctrl release with ctrl",
        named(L_CTRL),
        C,
        RELEASE,
        all,
        "\x1b[57442;5:3u",
    );
    check("delete", named(Delete), NONE, PRESS, 0b1, "\x1b[3~");
    check("left shift", named(L_SHIFT), NONE, PRESS, 0b101, "");
    check(
        "left shift with report all",
        named(L_SHIFT),
        NONE,
        PRESS,
        0b1001,
        "\x1b[57441u",
    );
    check("shift+tab", named(Tab), S, PRESS, 0b101, "\x1b[9;2u");
    check(
        "alternates with caps",
        ch("J", 'j'),
        CAPS,
        PRESS,
        no_events,
        "\x1b[106;65;74u",
    );
    check(
        "alternates colon",
        ch(":", ';'),
        S,
        PRESS,
        no_events,
        "\x1b[59:58;2;58u",
    );
    check(
        "report associated",
        ch("J", 'j'),
        S,
        PRESS,
        no_events,
        "\x1b[106:74;2;74u",
    );
    check(
        "associated with modifiers",
        ch("j", 'j'),
        C,
        PRESS,
        no_events,
        "\x1b[106;5u",
    );
    check(
        "associated on release",
        ch("J", 'j'),
        S,
        RELEASE,
        all,
        "\x1b[106:74;2:3u",
    );
    let kp1 = Key::Keypad(KeypadKey::Digit(1));
    check("keypad number", kp1, NONE, PRESS, all, "\x1b[57400;;49u");
    check(
        "repeat with just disambiguate",
        ch("a", 'a'),
        NONE,
        REPEAT,
        0b1,
        "a",
    );
    let ru = |t: &str| Key::character_with_physical(t, 'ч', ';');
    check(
        "ru layout",
        ru("ч"),
        NONE,
        PRESS,
        no_events,
        "\x1b[1095::59;;1095u",
    );
    check(
        "ru shifted",
        ru("Ч"),
        S,
        PRESS,
        no_events,
        "\x1b[1095:1063:59;2;1063u",
    );
    check(
        "ru caps lock",
        ru("Ч"),
        CAPS,
        PRESS,
        no_events,
        "\x1b[1095::59;65;1063u",
    );
    let hu = Key::character_with_physical("", 'ő', '[');
    check(
        "hu layout release",
        hu,
        C,
        RELEASE,
        all,
        "\x1b[337::91;5:3u",
    );
    // "report associated with alt text on macOS with option": a composing Option keeps the key
    // and the Alt bit and reports the composed text (`option_as_meta = left`, right Option).
    let w = ch("∑", 'w');
    check(
        "alt text with option",
        w,
        Modifiers::RIGHT_ALT,
        PRESS,
        no_events,
        "\x1b[119;3;8721u",
    );
}

/// Inkterm's own choices where the spec leaves room (see `src/kitty.rs`).
#[test]
#[allow(clippy::too_many_lines, reason = "one table of literal cases")]
fn inkterm_choices() {
    use NamedKey::{ArrowUp, Enter, Escape, F};
    let a_ring = ch("å", 'a');
    check(
        "composed text, disambiguate",
        a_ring,
        Modifiers::RIGHT_ALT,
        PRESS,
        0b1,
        "å",
    );
    check("meta option", ch("a", 'a'), A, PRESS, 0b1, "\x1b[97;3u");
    check(
        "command+a",
        ch("a", 'a'),
        Modifiers::SUPER,
        PRESS,
        0b1,
        "\x1b[97;9u",
    );
    let hm = Modifiers::HYPER | Modifiers::META;
    check("hyper+meta+a", ch("a", 'a'), hm, PRESS, 0b1, "\x1b[97;49u");
    check(
        "caps+num+up",
        named(ArrowUp),
        CAPS | NUM,
        PRESS,
        0b1,
        "\x1b[1;193A",
    );
    // kitty key_encoding.c `convert_glfw_mods` keeps the lock bits whenever a flag is set.
    check(
        "ctrl+a caps",
        ch("a", 'a'),
        C | CAPS,
        PRESS,
        0b1,
        "\x1b[97;69u",
    );
    check(
        "ctrl+up num",
        named(ArrowUp),
        C | NUM,
        PRESS,
        0b1,
        "\x1b[1;133A",
    );
    check("caps a stays text", ch("A", 'a'), CAPS, PRESS, 0b1, "A");
    check(
        "ctrl+a caps, all keys",
        ch("a", 'a'),
        C | CAPS,
        PRESS,
        0b1001,
        "\x1b[97;69u",
    );
    check("f3 repeat", named(F(3)), NONE, REPEAT, 0b11, "\x1b[13;1:2~");
    check(
        "f1 release",
        named(F(1)),
        NONE,
        RELEASE,
        0b11,
        "\x1b[1;1:3P",
    );
    check("f13", named(F(13)), NONE, PRESS, 0b1, "\x1b[57376u");
    // "Report event types" without disambiguate (kitty leaves legacy mode): ESC, `CSI`
    // functional keys whatever DECCKM says, text and legacy Ctrl bytes for text keys.
    check("events: escape", named(Escape), NONE, PRESS, 0b10, "\x1b");
    check(
        "events: escape release",
        named(Escape),
        NONE,
        RELEASE,
        0b10,
        "\x1b[27;1:3u",
    );
    check(
        "events: up release",
        named(ArrowUp),
        NONE,
        RELEASE,
        0b10,
        "\x1b[1;1:3A",
    );
    check(
        "events: f25",
        named(F(25)),
        NONE,
        PRESS,
        0b10,
        "\x1b[57388u",
    );
    check(
        "events: enter repeat",
        named(Enter),
        NONE,
        REPEAT,
        0b10,
        "\r",
    );
    let up = named(ArrowUp);
    check_in("events: DECCKM up", up, NONE, PRESS, 0b10, true, "\x1b[A");
    check_in(
        "events: DECCKM f1",
        named(F(1)),
        NONE,
        PRESS,
        0b10,
        true,
        "\x1b[P",
    );
    check(
        "events: shift+tab",
        named(NamedKey::Tab),
        S,
        PRESS,
        0b10,
        "\x1b[9;2u",
    );
    check("events: ctrl+a", ch("a", 'a'), C, PRESS, 0b10, "\x01");
    check("events: a repeat", ch("a", 'a'), NONE, REPEAT, 0b10, "a");
    let kp1 = Key::Keypad(KeypadKey::Digit(1));
    check(
        "events: keypad 1 release",
        kp1,
        NONE,
        RELEASE,
        0b10,
        "\x1b[49;1:3u",
    );
    let kp_enter = Key::Keypad(KeypadKey::Enter);
    check("events: keypad enter", kp_enter, NONE, PRESS, 0b10, "\r");
    // Legacy mode proper (alternates only): DECCKM applies.
    check_in(
        "legacy mode: DECCKM up",
        named(ArrowUp),
        NONE,
        PRESS,
        0b100,
        true,
        "\x1bOA",
    );
}

/// LNM does not touch the kitty keyboard protocol: Enter keeps its plain CR with disambiguate
/// and its `CSI 13 u` form when modified or with "report all keys".
#[test]
fn lnm_does_not_change_kitty_enter() {
    let modes = |flags| KeyModes {
        line_feed_new_line: true,
        ..kitty_modes(flags, false)
    };
    let enc = |flags: u8, m: Modifiers| {
        encode_key(
            &KeyEvent::press(Key::Named(NamedKey::Enter), m),
            &modes(flags),
            OptionAsMeta::Left,
        )
    };
    assert_eq!(enc(1, Modifiers::NONE).as_deref(), Some(&b"\r"[..]));
    assert_eq!(enc(1, Modifiers::CTRL).as_deref(), Some(&b"\x1b[13;5u"[..]));
    assert_eq!(enc(8, Modifiers::NONE).as_deref(), Some(&b"\x1b[13u"[..]));
}
