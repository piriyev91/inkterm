//! T-KEY (SPEC 10): legacy xterm key encoder, every key x modifier x mode combination.
//!
//! Expected bytes are built here from the xterm "Control Sequences" document (ctlseqs), not from
//! the encoder: section "PC-Style Function Keys" gives the final bytes / numbers of the cursor,
//! editing-keypad, function and keypad keys, the SS3 forms under DECCKM / DECKPAM and the
//! modifier parameter `1 + Shift(1) + Alt(2) + Ctrl(4)` (Meta, 8, does not exist on macOS);
//! section "Single-character functions" gives the C0 bytes. A literal table pins exact strings.

use inkterm_input::{
    Key, KeyEvent, KeyEventKind, KeyModes, KeyboardProtocol, KeypadKey, KittyFlags, MediaKey,
    ModifierKey, Modifiers, NamedKey, OptionAsMeta, encode_key,
};

const ESC: u8 = 0x1b;
const OPTION_AS_META: [OptionAsMeta; 4] = [
    OptionAsMeta::None,
    OptionAsMeta::Left,
    OptionAsMeta::Right,
    OptionAsMeta::Both,
];

/// Every set of Mac modifier keys (Shift, Control, left/right Option, Command). The lock states
/// and Hyper/Meta are ignored by the legacy encoder (`lock_and_x11_bits_are_ignored`).
fn all_modifiers() -> impl Iterator<Item = Modifiers> {
    (0..=Modifiers::STANDARD.bits()).map(Modifiers::from_bits_truncate)
}

fn all_modes() -> impl Iterator<Item = KeyModes> {
    [(false, false), (true, false), (false, true), (true, true)]
        .into_iter()
        .map(|(app_cursor, app_keypad)| KeyModes {
            app_cursor,
            app_keypad,
            line_feed_new_line: false,
            protocol: KeyboardProtocol::Legacy,
        })
}

// Option rules (FR-IN-2, matching xterm and alacritty):
// - Keys encoded with a ctlseqs modifier parameter (cursor, editing, function and
//   application-keypad keys) report Alt for EITHER Option key, independent of
//   `option_as_meta`: Option+Left is `CSI 1 ; 3 D` with the left or the right Option.
// - Text keys and Enter/Tab/Shift+Tab/Backspace/Escape get an ESC prefix only for the Option side(s)
//   that `option_as_meta` names; the other side composes text and adds nothing.

/// (`option_as_meta`, left Option is Meta, right Option is Meta), straight from FR-IN-2.
const META_SIDES: [(OptionAsMeta, bool, bool); 4] = [
    (OptionAsMeta::None, false, false),
    (OptionAsMeta::Left, true, false),
    (OptionAsMeta::Right, false, true),
    (OptionAsMeta::Both, true, true),
];

/// ESC prefix for text and Enter/Tab/Shift+Tab/Backspace/Escape.
fn esc_prefix(m: Modifiers, oam: OptionAsMeta) -> bool {
    let bits = m.bits();
    META_SIDES.iter().any(|&(o, left, right)| {
        o == oam
            && ((left && bits & Modifiers::LEFT_ALT.bits() != 0)
                || (right && bits & Modifiers::RIGHT_ALT.bits() != 0))
    })
}

/// ctlseqs "PC-Style Function Keys" modifier parameter table, keyed by (Shift, Alt, Ctrl).
const PARAM_TABLE: [((bool, bool, bool), u8); 8] = [
    ((false, false, false), 1),
    ((true, false, false), 2),
    ((false, true, false), 3),
    ((true, true, false), 4),
    ((false, false, true), 5),
    ((true, false, true), 6),
    ((false, true, true), 7),
    ((true, true, true), 8),
];

/// ctlseqs "PC-Style Function Keys" modifier parameter table: 2 Shift, 3 Alt, 4 Shift+Alt,
/// 5 Control, 6 Shift+Control, 7 Alt+Control, 8 Shift+Alt+Control; Alt = either Option key.
fn param(m: Modifiers) -> u8 {
    let bits = m.bits();
    let shift = bits & Modifiers::SHIFT.bits() != 0;
    let alt = bits & (Modifiers::LEFT_ALT.bits() | Modifiers::RIGHT_ALT.bits()) != 0;
    let ctrl = bits & Modifiers::CTRL.bits() != 0;
    PARAM_TABLE
        .iter()
        .find(|(k, _)| *k == (shift, alt, ctrl))
        .map_or(0, |(_, p)| *p)
}

fn prefixed(meta: bool, bytes: &[u8]) -> Vec<u8> {
    let mut v = if meta { vec![ESC] } else { vec![] };
    v.extend_from_slice(bytes);
    v
}

/// How ctlseqs "PC-Style Function Keys" encodes a key.
#[derive(Clone, Copy)]
enum Form {
    /// Cursor / Home / End: `CSI x`, `SS3 x` under DECCKM, `CSI 1 ; m x` modified.
    Cursor(u8),
    /// F1..F4: `SS3 x`, `CSI 1 ; m x` modified.
    Ss3(u8),
    /// `CSI n ~`, `CSI n ; m ~` modified.
    Tilde(u8),
}

/// ctlseqs tables: cursor keys "CSI A..D / SS3 A..D", Home/End "CSI H/F", editing keypad
/// "`Insert` CSI 2~, `Delete` CSI 3~, `PageUp` CSI 5~, `PageDown` CSI 6~", function keys
/// "F1-F4 SS3 P..S, F5 CSI 15~, F6 17~, F7 18~, F8 19~, F9 20~, F10 21~, F11 23~, F12 24~".
const NAMED_FORMS: &[(NamedKey, Form)] = &[
    (NamedKey::ArrowUp, Form::Cursor(b'A')),
    (NamedKey::ArrowDown, Form::Cursor(b'B')),
    (NamedKey::ArrowRight, Form::Cursor(b'C')),
    (NamedKey::ArrowLeft, Form::Cursor(b'D')),
    (NamedKey::Home, Form::Cursor(b'H')),
    (NamedKey::End, Form::Cursor(b'F')),
    (NamedKey::Insert, Form::Tilde(2)),
    (NamedKey::Delete, Form::Tilde(3)),
    (NamedKey::PageUp, Form::Tilde(5)),
    (NamedKey::PageDown, Form::Tilde(6)),
    (NamedKey::F(1), Form::Ss3(b'P')),
    (NamedKey::F(2), Form::Ss3(b'Q')),
    (NamedKey::F(3), Form::Ss3(b'R')),
    (NamedKey::F(4), Form::Ss3(b'S')),
    (NamedKey::F(5), Form::Tilde(15)),
    (NamedKey::F(6), Form::Tilde(17)),
    (NamedKey::F(7), Form::Tilde(18)),
    (NamedKey::F(8), Form::Tilde(19)),
    (NamedKey::F(9), Form::Tilde(20)),
    (NamedKey::F(10), Form::Tilde(21)),
    (NamedKey::F(11), Form::Tilde(23)),
    (NamedKey::F(12), Form::Tilde(24)),
];

fn form_of(key: NamedKey) -> Option<Form> {
    NAMED_FORMS.iter().find(|(k, _)| *k == key).map(|(_, f)| *f)
}

fn expected_form(form: Form, p: u8, app_cursor: bool) -> Vec<u8> {
    match form {
        Form::Cursor(f) | Form::Ss3(f) if p > 1 => format!("\x1b[1;{p}{}", f as char).into(),
        Form::Cursor(f) if !app_cursor => vec![ESC, b'[', f],
        Form::Cursor(f) | Form::Ss3(f) => vec![ESC, b'O', f],
        Form::Tilde(n) if p > 1 => format!("\x1b[{n};{p}~").into(),
        Form::Tilde(n) => format!("\x1b[{n}~").into(),
    }
}

fn expected_named(key: NamedKey, m: Modifiers, oam: OptionAsMeta, modes: KeyModes) -> Vec<u8> {
    let meta = esc_prefix(m, oam);
    let p = param(m);
    match key {
        // Enter = CR, Tab = HT, Shift+Tab = bare CSI Z whatever else is held (ctlseqs "CSI Ps Z"
        // back-tab; xterm input.c XK_ISO_Left_Tab sends no parameter in legacy mode), Backspace = DEL, Ctrl+Backspace = BS, Escape = ESC; Meta prefixes ESC.
        NamedKey::Enter => prefixed(meta, b"\r"),
        NamedKey::Tab if m.shift() => prefixed(meta, b"\x1b[Z"),
        NamedKey::Tab => prefixed(meta, b"\t"),
        NamedKey::Backspace if m.ctrl() => prefixed(meta, b"\x08"),
        NamedKey::Backspace => prefixed(meta, b"\x7f"),
        NamedKey::Escape => prefixed(meta, b"\x1b"),
        // F13..F24 are Shift+F1..F12 in xterm's PC-style function keys (terminfo kf13..kf24).
        NamedKey::F(n @ 13..=24) => {
            let p = ((p - 1) | 1) + 1;
            form_of(NamedKey::F(n - 12))
                .map_or_else(Vec::new, |f| expected_form(f, p, modes.app_cursor))
        }
        other => form_of(other).map_or_else(Vec::new, |f| expected_form(f, p, modes.app_cursor)),
    }
}

fn all_named_keys() -> Vec<NamedKey> {
    let mut keys = vec![
        NamedKey::Enter,
        NamedKey::Tab,
        NamedKey::Backspace,
        NamedKey::Escape,
    ];
    keys.extend(NAMED_FORMS.iter().map(|(k, _)| *k));
    keys.extend((13..=24).map(NamedKey::F));
    keys
}

/// Runs `check` for every modifier set, `option_as_meta` value, DECCKM/DECKPAM combination and
/// press/repeat/release; returns the number of combinations checked.
fn check_all(key: &Key, expected: impl Fn(Modifiers, OptionAsMeta, KeyModes) -> Vec<u8>) -> usize {
    let mut n = 0;
    for m in all_modifiers() {
        for oam in OPTION_AS_META {
            for modes in all_modes() {
                let want = if m.super_key() {
                    None
                } else {
                    Some(expected(m, oam, modes))
                };
                for kind in [KeyEventKind::Press, KeyEventKind::Repeat] {
                    let ev = KeyEvent {
                        key: key.clone(),
                        modifiers: m,
                        kind,
                    };
                    assert_eq!(
                        encode_key(&ev, &modes, oam),
                        want,
                        "{key:?} {m:?} {oam:?} {modes:?} {kind:?}"
                    );
                    n += 1;
                }
                let ev = KeyEvent {
                    key: key.clone(),
                    modifiers: m,
                    kind: KeyEventKind::Release,
                };
                assert_eq!(encode_key(&ev, &modes, oam), None, "release {key:?}");
                n += 1;
            }
        }
    }
    n
}

#[test]
fn named_keys_every_modifier_and_mode() {
    let mut n = 0;
    for key in all_named_keys() {
        n += check_all(&Key::Named(key), |m, oam, modes| {
            expected_named(key, m, oam, modes)
        });
    }
    // 38 keys x 32 modifier sets x 4 option_as_meta x 4 mode sets x 3 kinds.
    assert_eq!(n, 38 * 32 * 4 * 4 * 3);
}

/// ctlseqs "PC-Style Function Keys", numeric keypad: DECKPAM column (SS3 + final) and the
/// DECKPNM column (the key's own character).
const KEYPAD: &[(KeypadKey, u8, &str)] = &[
    (KeypadKey::Digit(0), b'p', "0"),
    (KeypadKey::Digit(1), b'q', "1"),
    (KeypadKey::Digit(2), b'r', "2"),
    (KeypadKey::Digit(3), b's', "3"),
    (KeypadKey::Digit(4), b't', "4"),
    (KeypadKey::Digit(5), b'u', "5"),
    (KeypadKey::Digit(6), b'v', "6"),
    (KeypadKey::Digit(7), b'w', "7"),
    (KeypadKey::Digit(8), b'x', "8"),
    (KeypadKey::Digit(9), b'y', "9"),
    (KeypadKey::Decimal, b'n', "."),
    (KeypadKey::Separator, b'l', ","),
    (KeypadKey::Divide, b'o', "/"),
    (KeypadKey::Multiply, b'j', "*"),
    (KeypadKey::Subtract, b'm', "-"),
    (KeypadKey::Add, b'k', "+"),
    (KeypadKey::Enter, b'M', "\r"),
    (KeypadKey::Equal, b'X', "="),
];

#[test]
fn keypad_every_modifier_and_mode() {
    let mut n = 0;
    for &(key, app_final, numeric) in KEYPAD {
        n += check_all(&Key::Keypad(key), |m, oam, modes| {
            if modes.app_keypad {
                let p = param(m);
                if p > 1 {
                    format!("\x1bO{p}{}", app_final as char).into()
                } else {
                    vec![ESC, b'O', app_final]
                }
            } else {
                let c = numeric.chars().next().unwrap();
                let body = if m.ctrl() && c != '\r' {
                    ctrl_expected(c).map_or_else(|| numeric.as_bytes().to_vec(), |b| vec![b])
                } else {
                    numeric.as_bytes().to_vec()
                };
                prefixed(esc_prefix(m, oam), &body)
            }
        });
    }
    assert_eq!(n, 18 * 32 * 4 * 4 * 3);
    let ev = KeyEvent::press(Key::Keypad(KeypadKey::Digit(10)), Modifiers::NONE);
    for modes in all_modes() {
        assert_eq!(encode_key(&ev, &modes, OptionAsMeta::Left), None);
    }
}

/// C0 bytes of Control + character (ctlseqs "Single-character functions" lists the C0 set; the
/// key mapping is xterm's X11 control translation): `@`..`~` and Space give `c & 0x1f`
/// (Ctrl+@ / Ctrl+backtick / Ctrl+Space = NUL, Ctrl+A..Z = 0x01..0x1a, Ctrl+[ = ESC, Ctrl+\ = FS,
/// Ctrl+] = GS, Ctrl+^ / Ctrl+~ = RS, Ctrl+_ = US), and the xterm digit row: Ctrl+2 = NUL,
/// Ctrl+3..7 = ESC, FS, GS, RS, US, Ctrl+8 = DEL, Ctrl+/ = US. Other characters are unchanged.
fn ctrl_expected(c: char) -> Option<u8> {
    const DIGITS: &[(char, u8)] = &[
        ('2', 0x00),
        ('3', 0x1b),
        ('4', 0x1c),
        ('5', 0x1d),
        ('6', 0x1e),
        ('7', 0x1f),
        ('8', 0x7f),
        ('/', 0x1f),
        (' ', 0x00),
    ];
    if let Some((_, b)) = DIGITS.iter().find(|(d, _)| *d == c) {
        return Some(*b);
    }
    ('@'..='~').contains(&c).then_some(c as u8 & 0x1f)
}

/// US layout: (unshifted, shifted) for every key of the main block.
fn us_layout() -> Vec<(char, char)> {
    let mut v: Vec<(char, char)> = ('a'..='z').map(|c| (c, c.to_ascii_uppercase())).collect();
    let base = "`1234567890-=[]\\;',./ ";
    let shifted = "~!@#$%^&*()_+{}|:\"<>? ";
    v.extend(base.chars().zip(shifted.chars()));
    v
}

#[test]
fn characters_every_modifier_and_mode() {
    let layout = us_layout();
    assert_eq!(layout.len(), 48);
    let mut n = 0;
    for (base, shifted) in layout {
        // The platform layer delivers the shifted text when Shift is held, so the event's text
        // depends on the modifiers: check each Shift state with its own key.
        for shift in [false, true] {
            let c = if shift { shifted } else { base };
            let key = Key::character(c.to_string(), base);
            for m in all_modifiers().filter(|m| m.shift() == shift) {
                for oam in OPTION_AS_META {
                    for modes in all_modes() {
                        let ev = KeyEvent::press(key.clone(), m);
                        let want = if m.super_key() {
                            None
                        } else {
                            let body = if m.ctrl() {
                                ctrl_expected(c).map_or_else(|| c.to_string().into(), |b| vec![b])
                            } else {
                                c.to_string().into_bytes()
                            };
                            Some(prefixed(esc_prefix(m, oam), &body))
                        };
                        assert_eq!(encode_key(&ev, &modes, oam), want, "{c:?} {m:?} {oam:?}");
                        n += 1;
                    }
                }
            }
        }
    }
    assert_eq!(n, 48 * 32 * 4 * 4);
}

#[test]
fn composed_and_non_latin_text() {
    let modes = KeyModes::default();
    // Right Option composes under the default `left`: the composed text is sent as is.
    let a_ring = KeyEvent::press(Key::character("å", 'a'), Modifiers::RIGHT_ALT);
    assert_eq!(
        encode_key(&a_ring, &modes, OptionAsMeta::Left),
        Some("å".into())
    );
    // Left Option is Meta under `left`: the platform delivers uncomposed text, ESC-prefixed.
    let meta_a = KeyEvent::press(Key::character("a", 'a'), Modifiers::LEFT_ALT);
    assert_eq!(
        encode_key(&meta_a, &modes, OptionAsMeta::Left),
        Some(b"\x1ba".to_vec())
    );
    assert_eq!(
        encode_key(&meta_a, &modes, OptionAsMeta::None),
        Some(b"a".to_vec())
    );
    // Control on a Cyrillic layout: winit's base is the Cyrillic letter, which has no C0
    // mapping, so the text is sent; with the physical US/ANSI letter supplied, it is Ctrl+A.
    let ctrl_cyr = KeyEvent::press(Key::character("ф", 'ф'), Modifiers::CTRL);
    assert_eq!(
        encode_key(&ctrl_cyr, &modes, OptionAsMeta::Left),
        Some("ф".into())
    );
    let phys = Key::character_with_physical("ф", 'ф', 'a');
    let ctrl_phys = KeyEvent::press(phys.clone(), Modifiers::CTRL);
    assert_eq!(
        encode_key(&ctrl_phys, &modes, OptionAsMeta::Left),
        Some(vec![0x01])
    );
    let meta_ctrl_phys = KeyEvent::press(phys.clone(), Modifiers::CTRL | Modifiers::LEFT_ALT);
    assert_eq!(
        encode_key(&meta_ctrl_phys, &modes, OptionAsMeta::Left),
        Some(b"\x1b\x01".to_vec())
    );
    // Without Control the physical letter is not used.
    let plain_phys = KeyEvent::press(phys, Modifiers::NONE);
    assert_eq!(
        encode_key(&plain_phys, &modes, OptionAsMeta::Left),
        Some("ф".into())
    );
    // ASCII text ignores the physical letter (Ctrl+Shift+2 stays Ctrl+@).
    let at = Key::character_with_physical("@", '2', '2');
    let ctrl_at = KeyEvent::press(at, Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(
        encode_key(&ctrl_at, &modes, OptionAsMeta::Left),
        Some(vec![0x00])
    );
    let ctrl_e = KeyEvent::press(Key::character("é", '2'), Modifiers::CTRL);
    assert_eq!(
        encode_key(&ctrl_e, &modes, OptionAsMeta::Left),
        Some(vec![0x00])
    );
    // Control on a non-ASCII character whose base has no C0 mapping sends the text.
    let ctrl_ss = KeyEvent::press(Key::character("ß", 'ß'), Modifiers::CTRL);
    assert_eq!(
        encode_key(&ctrl_ss, &modes, OptionAsMeta::Left),
        Some("ß".into())
    );
    // Multi-character text (e.g. a layout that types two code points) is passed through.
    let multi = KeyEvent::press(Key::character("e\u{301}", 'e'), Modifiers::LEFT_ALT);
    assert_eq!(
        encode_key(&multi, &modes, OptionAsMeta::Both),
        Some("\x1be\u{301}".into())
    );
    // Empty text sends nothing.
    let empty = KeyEvent::press(Key::character("", 'a'), Modifiers::NONE);
    assert_eq!(encode_key(&empty, &modes, OptionAsMeta::Left), None);
    // Function keys outside F1..F24 send nothing.
    for n in [0, 25, 255] {
        let ev = KeyEvent::press(Key::Named(NamedKey::F(n)), Modifiers::NONE);
        assert_eq!(encode_key(&ev, &modes, OptionAsMeta::Left), None);
    }
}

/// Exact strings, written out by hand from ctlseqs, as an anchor for the generated tables.
#[test]
fn literal_sequences() {
    let n = KeyModes::default();
    let ckm = KeyModes {
        app_cursor: true,
        ..n
    };
    let kpam = KeyModes {
        app_keypad: true,
        ..n
    };
    let s = Modifiers::SHIFT;
    let c = Modifiers::CTRL;
    let la = Modifiers::LEFT_ALT;
    let named = |k| Key::Named(k);
    let cases: &[(Key, Modifiers, KeyModes, &[u8])] = &[
        (named(NamedKey::ArrowUp), Modifiers::NONE, n, b"\x1b[A"),
        (named(NamedKey::ArrowUp), Modifiers::NONE, ckm, b"\x1bOA"),
        (named(NamedKey::ArrowUp), s, ckm, b"\x1b[1;2A"),
        (named(NamedKey::ArrowLeft), la, n, b"\x1b[1;3D"),
        (named(NamedKey::ArrowRight), s | la, n, b"\x1b[1;4C"),
        (named(NamedKey::ArrowDown), c, n, b"\x1b[1;5B"),
        (named(NamedKey::ArrowDown), c | s | la, n, b"\x1b[1;8B"),
        (named(NamedKey::Home), Modifiers::NONE, n, b"\x1b[H"),
        (named(NamedKey::End), Modifiers::NONE, ckm, b"\x1bOF"),
        (named(NamedKey::End), c, ckm, b"\x1b[1;5F"),
        (named(NamedKey::Insert), Modifiers::NONE, n, b"\x1b[2~"),
        (named(NamedKey::Delete), s, n, b"\x1b[3;2~"),
        (named(NamedKey::PageUp), c, n, b"\x1b[5;5~"),
        (named(NamedKey::PageDown), Modifiers::NONE, ckm, b"\x1b[6~"),
        (named(NamedKey::F(1)), Modifiers::NONE, n, b"\x1bOP"),
        (named(NamedKey::F(1)), s, n, b"\x1b[1;2P"),
        (named(NamedKey::F(4)), c, n, b"\x1b[1;5S"),
        (named(NamedKey::F(5)), Modifiers::NONE, n, b"\x1b[15~"),
        (named(NamedKey::F(10)), la, n, b"\x1b[21;3~"),
        (named(NamedKey::F(12)), Modifiers::NONE, n, b"\x1b[24~"),
        (named(NamedKey::F(13)), Modifiers::NONE, n, b"\x1b[1;2P"),
        (named(NamedKey::F(13)), c, n, b"\x1b[1;6P"),
        (named(NamedKey::F(17)), Modifiers::NONE, n, b"\x1b[15;2~"),
        (named(NamedKey::F(24)), s, n, b"\x1b[24;2~"),
        (named(NamedKey::Enter), Modifiers::NONE, n, b"\r"),
        (named(NamedKey::Enter), la, n, b"\x1b\r"),
        (named(NamedKey::Tab), s, n, b"\x1b[Z"),
        (named(NamedKey::Tab), c, n, b"\t"),
        (named(NamedKey::Backspace), Modifiers::NONE, n, b"\x7f"),
        (named(NamedKey::Backspace), c, n, b"\x08"),
        (named(NamedKey::Backspace), la, n, b"\x1b\x7f"),
        (named(NamedKey::Escape), Modifiers::NONE, n, b"\x1b"),
        (
            Key::Keypad(KeypadKey::Digit(5)),
            Modifiers::NONE,
            kpam,
            b"\x1bOu",
        ),
        (
            Key::Keypad(KeypadKey::Enter),
            Modifiers::NONE,
            kpam,
            b"\x1bOM",
        ),
        (Key::Keypad(KeypadKey::Enter), Modifiers::NONE, n, b"\r"),
        (Key::Keypad(KeypadKey::Add), s, kpam, b"\x1bO2k"),
        (Key::Keypad(KeypadKey::Multiply), Modifiers::NONE, n, b"*"),
        (Key::character("a", 'a'), c, n, b"\x01"),
        (Key::character("Z", 'z'), c | s, n, b"\x1a"),
        (Key::character(" ", ' '), c, n, b"\x00"),
        (Key::character("@", '2'), c | s, n, b"\x00"),
        (Key::character("2", '2'), c, n, b"\x00"),
        (Key::character("3", '3'), c, n, b"\x1b"),
        (Key::character("[", '['), c, n, b"\x1b"),
        (Key::character("\\", '\\'), c, n, b"\x1c"),
        (Key::character("]", ']'), c, n, b"\x1d"),
        (Key::character("^", '6'), c | s, n, b"\x1e"),
        (Key::character("_", '-'), c | s, n, b"\x1f"),
        (Key::character("/", '/'), c, n, b"\x1f"),
        (Key::character("8", '8'), c, n, b"\x7f"),
        (Key::character("1", '1'), c, n, b"1"),
        (Key::character("#", '3'), c | s, n, b"#"),
        (Key::character("x", 'x'), c | la, n, b"\x1b\x18"),
        (Key::character("b", 'b'), la, n, b"\x1bb"),
    ];
    for (key, m, modes, want) in cases {
        let ev = KeyEvent::press(key.clone(), *m);
        assert_eq!(
            encode_key(&ev, modes, OptionAsMeta::Left).as_deref(),
            Some(*want),
            "{key:?} {m:?} {modes:?}"
        );
    }
    // Command never reaches the PTY.
    let cmd_c = KeyEvent::press(Key::character("c", 'c'), Modifiers::SUPER);
    assert_eq!(encode_key(&cmd_c, &n, OptionAsMeta::Left), None);
}

/// Option rules with `option_as_meta = left`: named keys report Alt for either Option key,
/// text and Enter/Tab/Backspace/Escape take the ESC prefix only for the Meta side.
#[test]
fn literal_option_sides() {
    let n = KeyModes::default();
    let ckm = KeyModes {
        app_cursor: true,
        ..n
    };
    let kpam = KeyModes {
        app_keypad: true,
        ..n
    };
    let s = Modifiers::SHIFT;
    let la = Modifiers::LEFT_ALT;
    let named = |k| Key::Named(k);
    let cases: &[(Key, Modifiers, KeyModes, &[u8])] = &[
        (named(NamedKey::Tab), s | la, n, b"\x1b\x1b[Z"),
        (named(NamedKey::Tab), s | Modifiers::RIGHT_ALT, n, b"\x1b[Z"),
        (named(NamedKey::Tab), s | Modifiers::CTRL, n, b"\x1b[Z"),
        (named(NamedKey::Tab), Modifiers::RIGHT_ALT, n, b"\t"),
        // Option on named keys is Alt for either side, even the composing one (left is Meta).
        (named(NamedKey::ArrowLeft), la, n, b"\x1b[1;3D"),
        (
            named(NamedKey::ArrowLeft),
            Modifiers::RIGHT_ALT,
            n,
            b"\x1b[1;3D",
        ),
        (
            named(NamedKey::ArrowLeft),
            Modifiers::RIGHT_ALT,
            ckm,
            b"\x1b[1;3D",
        ),
        (
            named(NamedKey::F(5)),
            Modifiers::RIGHT_ALT,
            n,
            b"\x1b[15;3~",
        ),
        (
            Key::Keypad(KeypadKey::Digit(1)),
            Modifiers::RIGHT_ALT,
            kpam,
            b"\x1bO3q",
        ),
        // Right Option composes text: no ESC prefix, composed text only.
        (
            Key::character("å", 'a'),
            Modifiers::RIGHT_ALT,
            n,
            "å".as_bytes(),
        ),
        (named(NamedKey::Backspace), Modifiers::RIGHT_ALT, n, b"\x7f"),
    ];
    for (key, m, modes, want) in cases {
        let ev = KeyEvent::press(key.clone(), *m);
        assert_eq!(
            encode_key(&ev, modes, OptionAsMeta::Left).as_deref(),
            Some(*want),
            "{key:?} {m:?} {modes:?}"
        );
    }
}

/// Kitty with no flag set is legacy encoding (kitty spec, "Progressive enhancement"); Caps Lock,
/// Num Lock, Hyper and Meta do not change legacy output (ctlseqs has no parameter bit for them).
#[test]
fn lock_and_x11_bits_are_ignored() {
    let extra = [
        Modifiers::CAPS_LOCK,
        Modifiers::NUM_LOCK,
        Modifiers::HYPER,
        Modifiers::META,
        Modifiers::CAPS_LOCK | Modifiers::NUM_LOCK | Modifiers::HYPER | Modifiers::META,
    ];
    let keys = [
        Key::Named(NamedKey::ArrowUp),
        Key::Named(NamedKey::F(5)),
        Key::Named(NamedKey::Enter),
        Key::Named(NamedKey::Menu),
        Key::character("a", 'a'),
        Key::Keypad(KeypadKey::Digit(1)),
    ];
    let legacy = KeyModes::default();
    let kitty0 = KeyModes {
        protocol: KeyboardProtocol::Kitty(KittyFlags::from_bits_truncate(0)),
        ..legacy
    };
    for key in &keys {
        for m in all_modifiers() {
            let ev = KeyEvent::press(key.clone(), m);
            let want = encode_key(&ev, &legacy, OptionAsMeta::Both);
            assert_eq!(encode_key(&ev, &kitty0, OptionAsMeta::Both), want);
            for x in extra {
                let ev = KeyEvent::press(key.clone(), m | x);
                assert_eq!(
                    encode_key(&ev, &legacy, OptionAsMeta::Both),
                    want,
                    "{key:?} {m:?} {x:?}"
                );
            }
        }
    }
}

/// Keys without a legacy sequence send nothing; Menu is xterm's `CSI 29 ~` (`XK_Menu`, input.c
/// `decfuncvalue`) with the usual modifier parameter.
#[test]
fn legacy_menu_and_keys_without_sequence() {
    let modes = KeyModes::default();
    let enc = |key: NamedKey, m: Modifiers| {
        encode_key(
            &KeyEvent::press(Key::Named(key), m),
            &modes,
            OptionAsMeta::Left,
        )
    };
    assert_eq!(
        enc(NamedKey::Menu, Modifiers::NONE).as_deref(),
        Some(&b"\x1b[29~"[..])
    );
    assert_eq!(
        enc(NamedKey::Menu, Modifiers::CTRL).as_deref(),
        Some(&b"\x1b[29;5~"[..])
    );
    for key in [
        NamedKey::CapsLock,
        NamedKey::ScrollLock,
        NamedKey::NumLock,
        NamedKey::PrintScreen,
        NamedKey::Pause,
        NamedKey::F(25),
        NamedKey::F(35),
        NamedKey::Media(MediaKey::PlayPause),
        NamedKey::Modifier(ModifierKey::LeftShift),
    ] {
        for m in all_modifiers() {
            assert_eq!(enc(key, m), None, "{key:?} {m:?}");
        }
    }
}

/// LNM (`CSI 20 h`, vttest 6.2): Return sends CR LF, with the Option prefix first; the
/// numeric-mode keypad Enter does the same, application-mode keypad Enter stays `ESC O M`;
/// no other key changes. xterm `input.c`: only the CR of a plain Return / keypad Enter.
#[test]
fn lnm_return_sends_cr_lf() {
    let lnm = KeyModes {
        line_feed_new_line: true,
        ..KeyModes::default()
    };
    let enc = |key: Key, modes: &KeyModes, m: Modifiers| {
        encode_key(&KeyEvent::press(key, m), modes, OptionAsMeta::Left)
    };
    let enter = || Key::Named(NamedKey::Enter);
    assert_eq!(
        enc(enter(), &lnm, Modifiers::NONE).as_deref(),
        Some(&b"\r\n"[..])
    );
    assert_eq!(
        enc(enter(), &KeyModes::default(), Modifiers::NONE).as_deref(),
        Some(&b"\r"[..])
    );
    assert_eq!(
        enc(enter(), &lnm, Modifiers::LEFT_ALT).as_deref(),
        Some(&b"\x1b\r\n"[..])
    );
    assert_eq!(
        enc(Key::Keypad(KeypadKey::Enter), &lnm, Modifiers::NONE).as_deref(),
        Some(&b"\r\n"[..])
    );
    let app = KeyModes {
        app_keypad: true,
        ..lnm
    };
    assert_eq!(
        enc(Key::Keypad(KeypadKey::Enter), &app, Modifiers::NONE).as_deref(),
        Some(&b"\x1bOM"[..])
    );
    assert_eq!(
        enc(Key::Named(NamedKey::Tab), &lnm, Modifiers::NONE).as_deref(),
        Some(&b"\t"[..])
    );
}

/// LNM: every key that produces a bare CR sends CR LF in the legacy encoder, Ctrl+M included
/// (xterm checks each keyboard character); other control keys are unchanged.
#[test]
fn lnm_ctrl_m_sends_cr_lf() {
    let lnm = KeyModes {
        line_feed_new_line: true,
        ..KeyModes::default()
    };
    let enc = |text: &str, modes: &KeyModes, m: Modifiers| {
        let c = text.chars().next().unwrap();
        encode_key(
            &KeyEvent::press(Key::character(text, c), m),
            modes,
            OptionAsMeta::Left,
        )
    };
    assert_eq!(
        enc("m", &lnm, Modifiers::CTRL).as_deref(),
        Some(&b"\r\n"[..])
    );
    assert_eq!(
        enc("m", &KeyModes::default(), Modifiers::CTRL).as_deref(),
        Some(&b"\r"[..])
    );
    assert_eq!(enc("j", &lnm, Modifiers::CTRL).as_deref(), Some(&b"\n"[..]));
    assert_eq!(enc("a", &lnm, Modifiers::NONE).as_deref(), Some(&b"a"[..]));
}
