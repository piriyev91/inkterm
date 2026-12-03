//! T-KEY (SPEC 10): xterm modifyOtherKeys levels 1 and 2.
//!
//! The expected bytes come from xterm's own published output table for an Apple US keyboard
//! ("`XTerm` - 'Other' Modified Keys (us-apple)",
//! <https://invisible-island.net/xterm/modified-keys-us-apple.html>), stored verbatim in
//! `tests/data/xterm-modified-keys-us-apple.tsv`. Every row of the 48 US-layout keys (47 + Space)
//! is checked: where xterm sends `CSI 27 ; m ; code ~` the encoder must send exactly that; where
//! xterm keeps the ordinary output the encoder must send what the legacy encoder sends (which adds
//! the ESC prefix of an Option-as-Meta key, FR-IN-2). Deliberate differences, each pinned below:
//! Shift+Tab is xterm's `XK_ISO_Left_Tab` (the table synthesises Tab+Shift instead) and Backspace
//! reports the byte it sends (DEL, macOS convention; the table's xterm sent BS).

use inkterm_input::{
    Key, KeyEvent, KeyEventKind, KeyModes, KeyboardProtocol, KeypadKey, Modifiers,
    ModifyOtherKeysLevel, NamedKey, OptionAsMeta, encode_key,
};

const TABLE: &str = include_str!("../data/xterm-modified-keys-us-apple.tsv");

/// The unshifted characters of the 47 keys of the US layout plus Space, the keys a Mac with a
/// US layout actually produces; their shifted rows in the table are real Shift+key presses.
const US_KEYS: &str = "`1234567890-=qwertyuiop[]\\asdfghjkl;'zxcvbnm,./ ";

const LEVELS: [ModifyOtherKeysLevel; 2] = [ModifyOtherKeysLevel::One, ModifyOtherKeysLevel::Two];

struct Row<'a> {
    keysym: u32,
    shift: bool,
    alt: bool,
    ctrl: bool,
    /// Output with modifyOtherKeys 0, 1, 2.
    out: [&'a str; 3],
}

fn rows() -> Vec<Row<'static>> {
    TABLE
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 5, "{l}");
            let keysym = u32::from_str_radix(f[0].trim_start_matches("0x"), 16)
                .unwrap_or_else(|e| panic!("{l}: {e}"));
            let m = f[1].as_bytes();
            Row {
                keysym,
                shift: m[0] == b's',
                alt: m[1] == b'a',
                ctrl: m[2] == b'c',
                out: [f[2], f[3], f[4]],
            }
        })
        .collect()
}

fn find<'a>(
    rows: &'a [Row<'static>],
    keysym: u32,
    shift: bool,
    alt: bool,
    ctrl: bool,
) -> &'a Row<'static> {
    rows.iter()
        .find(|r| r.keysym == keysym && r.shift == shift && r.alt == alt && r.ctrl == ctrl)
        .unwrap_or_else(|| panic!("no row {keysym:#x}"))
}

/// xterm's notation for a printable cell (`\s` space, `\^` caret, `\\` backslash) as the
/// character.
fn printable(cell: &str) -> char {
    match cell {
        "\\s" => ' ',
        "\\^" => '^',
        "\\\\" => '\\',
        _ => {
            let mut it = cell.chars();
            match (it.next(), it.next()) {
                (Some(c), None) => c,
                _ => panic!("not a single character: {cell}"),
            }
        }
    }
}

/// `\E[27;m;c~` as bytes, `None` if the cell is not a modifyOtherKeys sequence.
fn csi27(cell: &str) -> Option<Vec<u8>> {
    let rest = cell.strip_prefix("\\E[27;")?;
    let mut out = b"\x1b[27;".to_vec();
    out.extend_from_slice(rest.as_bytes());
    Some(out)
}

/// Option keys that act as Meta under `oam`, as modifier sets (one per way to hold them).
fn meta_option_sets(oam: OptionAsMeta) -> Vec<Modifiers> {
    match oam {
        OptionAsMeta::None => vec![],
        OptionAsMeta::Left => vec![Modifiers::LEFT_ALT],
        OptionAsMeta::Right => vec![Modifiers::RIGHT_ALT],
        OptionAsMeta::Both => vec![
            Modifiers::LEFT_ALT,
            Modifiers::RIGHT_ALT,
            Modifiers::LEFT_ALT | Modifiers::RIGHT_ALT,
        ],
    }
}

/// Modifier sets for a table row's (Shift, Alt, Ctrl) under `oam`.
fn modifier_sets(shift: bool, alt: bool, ctrl: bool, oam: OptionAsMeta) -> Vec<Modifiers> {
    let mut base = Modifiers::NONE;
    if shift {
        base |= Modifiers::SHIFT;
    }
    if ctrl {
        base |= Modifiers::CTRL;
    }
    if alt {
        meta_option_sets(oam)
            .into_iter()
            .map(|a| base | a)
            .collect()
    } else {
        vec![base]
    }
}

fn modes(level: ModifyOtherKeysLevel) -> impl Iterator<Item = KeyModes> {
    [(false, false), (true, false), (false, true), (true, true)]
        .into_iter()
        .map(move |(app_cursor, app_keypad)| KeyModes {
            app_cursor,
            app_keypad,
            line_feed_new_line: false,
            protocol: KeyboardProtocol::ModifyOtherKeys(level),
        })
}

fn legacy_of(ev: &KeyEvent, modes: KeyModes, oam: OptionAsMeta) -> Option<Vec<u8>> {
    let legacy = KeyModes {
        protocol: KeyboardProtocol::Legacy,
        ..modes
    };
    encode_key(ev, &legacy, oam)
}

const OAMS: [OptionAsMeta; 4] = [
    OptionAsMeta::None,
    OptionAsMeta::Left,
    OptionAsMeta::Right,
    OptionAsMeta::Both,
];

/// The table cell of `row` for `level`.
fn cell<'a>(row: &Row<'a>, level: ModifyOtherKeysLevel) -> &'a str {
    row.out[match level {
        ModifyOtherKeysLevel::One => 1,
        ModifyOtherKeysLevel::Two => 2,
    }]
}

/// Checks `key` with the modifiers of `row` for every modes x `option_as_meta` x event kind:
/// `csi` is the expected modifyOtherKeys sequence, `None` meaning "what legacy sends". Returns the
/// number of checks. Command added to any row sends nothing (SPEC 6).
fn check_row(key: &Key, row: &Row<'_>, level: ModifyOtherKeysLevel, csi: Option<&[u8]>) -> usize {
    let mut n = 0;
    let cell = cell(row, level);
    for oam in OAMS {
        for m in modifier_sets(row.shift, row.alt, row.ctrl, oam) {
            for modes in modes(level) {
                for kind in [
                    KeyEventKind::Press,
                    KeyEventKind::Repeat,
                    KeyEventKind::Release,
                ] {
                    let ev = KeyEvent {
                        key: key.clone(),
                        modifiers: m,
                        kind,
                    };
                    let want = if kind == KeyEventKind::Release {
                        None
                    } else {
                        csi.map(<[u8]>::to_vec)
                            .or_else(|| legacy_of(&ev, modes, oam))
                    };
                    assert_eq!(
                        encode_key(&ev, &modes, oam),
                        want,
                        "{key:?} {m:?} {oam:?} {modes:?} {kind:?} (xterm: {cell})"
                    );
                    let cmd = KeyEvent {
                        modifiers: m | Modifiers::SUPER,
                        ..ev
                    };
                    assert_eq!(encode_key(&cmd, &modes, oam), None);
                    n += 2;
                }
            }
        }
    }
    n
}

#[test]
fn xterm_table_us_layout_characters() {
    let rows = rows();
    let mut n = 0;
    for b in US_KEYS.chars() {
        let keysym = u32::from(b);
        for row in rows.iter().filter(|r| r.keysym == keysym) {
            // The text the key types: the unshifted or shifted character from the plain rows.
            let text = printable(find(&rows, keysym, row.shift, false, false).out[0]);
            let key = Key::character_with_physical(text.to_string(), b, b);
            for level in LEVELS {
                let want = csi27(cell(row, level));
                n += check_row(&key, row, level, want.as_deref());
            }
        }
    }
    // 48 keys x 2 levels x 36 (row, Option side) pairs x 4 mode sets x 3 kinds x 2 (with Command).
    assert_eq!(n, 48 * 2 * 36 * 4 * 3 * 2);
}

#[test]
fn xterm_table_named_keys() {
    let rows = rows();
    let named = [
        (0xff1b, NamedKey::Escape),
        (0xff0d, NamedKey::Enter),
        (0xff09, NamedKey::Tab),
        (0xff08, NamedKey::Backspace),
    ];
    for (keysym, key) in named {
        for row in rows.iter().filter(|r| r.keysym == keysym) {
            for level in LEVELS {
                let level2 = level == ModifyOtherKeysLevel::Two;
                let p = 1 + u8::from(row.shift) + 2 * u8::from(row.alt) + 4 * u8::from(row.ctrl);
                let table = csi27(cell(row, level));
                let want = match key {
                    // xterm input.c: Shift+Tab is `XK_ISO_Left_Tab`, sent as `CSI Z`; only level 2
                    // with a modifier besides Shift sends `CSI 27 ; m ; 9 ~`.
                    NamedKey::Tab if row.shift => (level2 && (row.alt || row.ctrl))
                        .then(|| format!("\x1b[27;{p};9~").into_bytes()),
                    // Same rows as the table, with the code of the byte our Backspace sends:
                    // BS with Control, DEL otherwise.
                    NamedKey::Backspace => {
                        let code = if row.ctrl { 8 } else { 127 };
                        table.map(|_| format!("\x1b[27;{p};{code}~").into_bytes())
                    }
                    _ => table,
                };
                check_row(&Key::Named(key), row, level, want.as_deref());
            }
        }
    }
}

/// Cursor, editing, function and keypad keys are not "other" keys (xterm `IsOrdinaryKey`): they
/// send exactly the legacy sequences at both levels.
#[test]
fn non_other_keys_are_legacy() {
    let mut keys: Vec<Key> = [
        NamedKey::ArrowUp,
        NamedKey::ArrowDown,
        NamedKey::ArrowLeft,
        NamedKey::ArrowRight,
        NamedKey::Home,
        NamedKey::End,
        NamedKey::PageUp,
        NamedKey::PageDown,
        NamedKey::Insert,
        NamedKey::Delete,
        NamedKey::Menu,
    ]
    .into_iter()
    .chain((1..=24).map(NamedKey::F))
    .map(Key::Named)
    .collect();
    keys.extend((0..=9).map(|d| Key::Keypad(KeypadKey::Digit(d))));
    keys.extend(
        [
            KeypadKey::Decimal,
            KeypadKey::Separator,
            KeypadKey::Divide,
            KeypadKey::Multiply,
            KeypadKey::Subtract,
            KeypadKey::Add,
            KeypadKey::Enter,
            KeypadKey::Equal,
        ]
        .map(Key::Keypad),
    );
    for key in &keys {
        for bits in 0..=Modifiers::ALL.bits() {
            let m = Modifiers::from_bits_truncate(bits);
            for level in LEVELS {
                for modes in modes(level) {
                    for oam in OAMS {
                        let ev = KeyEvent::press(key.clone(), m);
                        assert_eq!(encode_key(&ev, &modes, oam), legacy_of(&ev, modes, oam));
                    }
                }
            }
        }
    }
}

/// Literal sequences: the level 1 / level 2 differences, the Emacs bindings that motivated the
/// feature (modified-keys.html, "In the beginning": `\e[27;5;9~` Control-Tab, `\e[27;5;44~`
/// Control-comma, `\e[27;5;46~` Control-period, `\e[27;5;47~` Control-slash, `\e[27;5;92~`
/// Control-backslash), and cross-checks against Ghostty's encoder tests (MIT,
/// `src/input/key_encode.zig`: "ctrl+shift+char with modify other state 2" `27;6;72`,
/// "ctrl+char with modify other state 2" `27;5;112`, "alt+escape with modify other state 2"
/// `27;3;27`, "alt+digit with modify other state 2" `27;3;56`).
#[test]
fn literal_level_differences() {
    let l = |level| KeyModes {
        protocol: KeyboardProtocol::ModifyOtherKeys(level),
        ..KeyModes::default()
    };
    let (one, two) = (l(ModifyOtherKeysLevel::One), l(ModifyOtherKeysLevel::Two));
    let ch = |text: &str, base: char| Key::character(text, base);
    let named = Key::Named;
    let (s, a, c) = (Modifiers::SHIFT, Modifiers::LEFT_ALT, Modifiers::CTRL);
    #[allow(clippy::type_complexity)]
    let cases: &[(Key, Modifiers, &[u8], &[u8])] = &[
        // (key, modifiers, level 1, level 2)
        (ch("a", 'a'), c, b"\x01", b"\x1b[27;5;97~"),
        (ch("A", 'a'), s | c, b"\x01", b"\x1b[27;6;65~"),
        (ch("A", 'a'), s, b"A", b"\x1b[27;2;65~"),
        (ch("a", 'a'), a, b"\x1b[27;3;97~", b"\x1b[27;3;97~"),
        (ch("p", 'p'), c, b"\x10", b"\x1b[27;5;112~"),
        (ch("H", 'h'), s | c, b"\x08", b"\x1b[27;6;72~"),
        (ch("8", '8'), a, b"\x1b[27;3;56~", b"\x1b[27;3;56~"),
        (ch(",", ','), c, b"\x1b[27;5;44~", b"\x1b[27;5;44~"),
        (ch(".", '.'), c, b"\x1b[27;5;46~", b"\x1b[27;5;46~"),
        (ch("/", '/'), c, b"\x1f", b"\x1b[27;5;47~"),
        (ch("\\", '\\'), c, b"\x1c", b"\x1b[27;5;92~"),
        (ch(";", ';'), c, b"\x1b[27;5;59~", b"\x1b[27;5;59~"),
        (ch("!", '1'), s, b"!", b"!"),
        (ch("@", '2'), s | c, b"\x00", b"\x1b[27;6;64~"),
        (ch("#", '3'), s | c, b"\x1b[27;6;35~", b"\x1b[27;6;35~"),
        (ch(" ", ' '), s, b" ", b"\x1b[27;2;32~"),
        (ch(" ", ' '), c, b"\x00", b"\x1b[27;5;32~"),
        (named(NamedKey::Tab), c, b"\x1b[27;5;9~", b"\x1b[27;5;9~"),
        (named(NamedKey::Tab), s, b"\x1b[Z", b"\x1b[Z"),
        (named(NamedKey::Tab), s | c, b"\x1b[Z", b"\x1b[27;6;9~"),
        (named(NamedKey::Tab), s | a, b"\x1b\x1b[Z", b"\x1b[27;4;9~"),
        (
            named(NamedKey::Enter),
            s,
            b"\x1b[27;2;13~",
            b"\x1b[27;2;13~",
        ),
        (
            named(NamedKey::Escape),
            a,
            b"\x1b[27;3;27~",
            b"\x1b[27;3;27~",
        ),
        (named(NamedKey::Escape), c, b"\x1b", b"\x1b[27;5;27~"),
        (named(NamedKey::Backspace), c, b"\x08", b"\x08"),
        (named(NamedKey::Backspace), s, b"\x7f", b"\x1b[27;2;127~"),
        (named(NamedKey::Backspace), s | c, b"\x08", b"\x1b[27;6;8~"),
        (named(NamedKey::ArrowUp), c, b"\x1b[1;5A", b"\x1b[1;5A"),
        // Non-Latin layout: the produced character is the code (xterm `keysym2ucs`).
        (
            Key::character_with_physical("ф", 'ф', 'a'),
            c,
            b"\x1b[27;5;1092~",
            b"\x1b[27;5;1092~",
        ),
    ];
    for (key, m, want1, want2) in cases {
        let ev = KeyEvent::press(key.clone(), *m);
        assert_eq!(
            encode_key(&ev, &one, OptionAsMeta::Left).as_deref(),
            Some(*want1),
            "L1 {key:?} {m:?}"
        );
        assert_eq!(
            encode_key(&ev, &two, OptionAsMeta::Left).as_deref(),
            Some(*want2),
            "L2 {key:?} {m:?}"
        );
    }
    // A composing Option (here the right one with `option_as_meta = left`) is not Alt: the
    // platform delivered the composed text, which is sent as typed.
    let composed = KeyEvent::press(ch("å", 'a'), Modifiers::RIGHT_ALT);
    assert_eq!(
        encode_key(&composed, &two, OptionAsMeta::Left).as_deref(),
        Some("å".as_bytes())
    );
}

/// LNM does not touch modifyOtherKeys sequences: a modified Enter stays `CSI 27 ; m ; 13 ~`
/// at both levels (an unreported plain Enter falls back to the legacy CR LF).
#[test]
fn lnm_does_not_change_modified_enter() {
    for level in [ModifyOtherKeysLevel::One, ModifyOtherKeysLevel::Two] {
        let modes = KeyModes {
            line_feed_new_line: true,
            protocol: KeyboardProtocol::ModifyOtherKeys(level),
            ..KeyModes::default()
        };
        let enc = |m: Modifiers| {
            encode_key(
                &KeyEvent::press(Key::Named(NamedKey::Enter), m),
                &modes,
                OptionAsMeta::Left,
            )
        };
        assert_eq!(enc(Modifiers::CTRL).as_deref(), Some(&b"\x1b[27;5;13~"[..]));
        assert_eq!(
            enc(Modifiers::SHIFT).as_deref(),
            Some(&b"\x1b[27;2;13~"[..])
        );
        assert_eq!(enc(Modifiers::NONE).as_deref(), Some(&b"\r\n"[..]));
    }
}
