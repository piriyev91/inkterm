//! Legacy xterm key encoder.
//!
//! Reference: xterm "Control Sequences" (ctlseqs), section "PC-Style Function Keys" for cursor,
//! editing-keypad, function and numeric-keypad keys and their modifier parameter
//! (`1 + Shift(1) + Alt/Meta(2) + Ctrl(4)`); C0 mapping of Control-modified characters follows
//! the X11 `XLookupString` control translation that xterm uses for ordinary keys.

use crate::key::{Key, KeyEvent, KeyEventKind, KeypadKey, NamedKey, OptionAsMeta};
use crate::protocol::{KeyEncoder, KeyModes};

const ESC: u8 = 0x1b;

/// Legacy xterm encoding (no modifyOtherKeys, no kitty protocol).
#[derive(Clone, Copy, Debug, Default)]
pub struct LegacyEncoder;

impl KeyEncoder for LegacyEncoder {
    fn encode(
        &self,
        event: &KeyEvent,
        modes: &KeyModes,
        option_as_meta: OptionAsMeta,
    ) -> Option<Vec<u8>> {
        if event.kind == KeyEventKind::Release {
            return None;
        }
        let mods = event.modifiers;
        // Command is never sent to the PTY (SPEC 6): the application handles those shortcuts.
        if mods.super_key() {
            return None;
        }
        let state = ModState {
            param: 1
                + u8::from(mods.shift())
                + 2 * u8::from(mods.alt())
                + 4 * u8::from(mods.ctrl()),
            shift: mods.shift(),
            meta: mods.meta(option_as_meta),
            ctrl: mods.ctrl(),
        };
        match &event.key {
            Key::Named(key) => encode_named(*key, state, *modes),
            Key::Keypad(key) => encode_keypad(*key, state, *modes),
            Key::Character {
                text,
                base,
                physical_base,
            } => encode_character(text, physical_base.unwrap_or(*base), state, *modes),
        }
    }
}

/// Modifiers as the legacy encoder sees them.
///
/// Two Option rules apply (as in xterm and alacritty): keys whose sequence carries a modifier
/// parameter (cursor, editing, function, application-keypad keys) report Alt for
/// either Option key, whatever `option_as_meta` says, because Option composes nothing there.
/// The ESC prefix on text and on Enter/Tab/Shift+Tab/Backspace/Escape is sent only for the Option side
/// chosen by `option_as_meta`; the other side composes text instead.
#[derive(Clone, Copy)]
struct ModState {
    /// The ctlseqs modifier parameter `1 + Shift(1) + Alt(2) + Ctrl(4)`, Alt being either
    /// Option key; 1 means "no modifier".
    param: u8,
    shift: bool,
    /// An Option key acting as Meta under `option_as_meta` is held.
    meta: bool,
    ctrl: bool,
}

fn with_meta(meta: bool, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 1);
    if meta {
        out.push(ESC);
    }
    out.extend_from_slice(bytes);
    out
}

/// `CSI 1 ; param final` when modified, otherwise `CSI final` or `SS3 final`.
fn letter_key(final_byte: u8, param: u8, ss3_unmodified: bool) -> Vec<u8> {
    if param > 1 {
        format!("\x1b[1;{param}{}", char::from(final_byte)).into_bytes()
    } else if ss3_unmodified {
        vec![ESC, b'O', final_byte]
    } else {
        vec![ESC, b'[', final_byte]
    }
}

/// `CSI number ~` or `CSI number ; param ~`.
fn tilde_key(number: u8, param: u8) -> Vec<u8> {
    if param > 1 {
        format!("\x1b[{number};{param}~").into_bytes()
    } else {
        format!("\x1b[{number}~").into_bytes()
    }
}

/// The Return bytes: CR, or CR LF while LNM is set (xterm sends both for Return and for the
/// numeric-mode keypad Enter; application-mode keypad Enter stays `ESC O M`).
fn return_bytes(modes: KeyModes) -> &'static [u8] {
    if modes.line_feed_new_line {
        b"\r\n"
    } else {
        b"\r"
    }
}

fn encode_named(key: NamedKey, state: ModState, modes: KeyModes) -> Option<Vec<u8>> {
    let param = state.param;
    Some(match key {
        NamedKey::Enter => with_meta(state.meta, return_bytes(modes)),
        // Back-tab (ctlseqs `CSI Ps Z`): legacy xterm (input.c, `XK_ISO_Left_Tab`) sends bare
        // `CSI Z` whatever else is held (Ctrl too), ESC-prefixed for Meta. Modified back-tab is
        // reported only by modifyOtherKeys level 2 (`CSI 27 ; m ; 9 ~`) and kitty (`CSI 9 ; m u`);
        // xterm never sends a parameterised `CSI 1 ; m Z`.
        NamedKey::Tab if state.shift => with_meta(state.meta, b"\x1b[Z"),
        NamedKey::Tab => with_meta(state.meta, b"\t"),
        NamedKey::Backspace if state.ctrl => with_meta(state.meta, b"\x08"),
        NamedKey::Backspace => with_meta(state.meta, b"\x7f"),
        NamedKey::Escape => with_meta(state.meta, b"\x1b"),
        NamedKey::ArrowUp => letter_key(b'A', param, modes.app_cursor),
        NamedKey::ArrowDown => letter_key(b'B', param, modes.app_cursor),
        NamedKey::ArrowRight => letter_key(b'C', param, modes.app_cursor),
        NamedKey::ArrowLeft => letter_key(b'D', param, modes.app_cursor),
        NamedKey::Home => letter_key(b'H', param, modes.app_cursor),
        NamedKey::End => letter_key(b'F', param, modes.app_cursor),
        NamedKey::Insert => tilde_key(2, param),
        NamedKey::Delete => tilde_key(3, param),
        NamedKey::PageUp => tilde_key(5, param),
        NamedKey::PageDown => tilde_key(6, param),
        NamedKey::F(n) => return function_key(n, param),
        // xterm `decfuncvalue`: `XK_Menu` is 29 (also kitty's legacy table, terminfo kf16).
        NamedKey::Menu => tilde_key(29, param),
        // No legacy encoding (xterm sends nothing for lock, media and bare modifier keys).
        NamedKey::CapsLock
        | NamedKey::ScrollLock
        | NamedKey::NumLock
        | NamedKey::PrintScreen
        | NamedKey::Pause
        | NamedKey::Media(_)
        | NamedKey::Modifier(_) => return None,
    })
}

/// F1..F12 per ctlseqs; F13..F24 are Shift+F1..F12 as in xterm's PC-style function keys (the
/// `kf13`..`kf24` capabilities of the xterm terminfo entries).
fn function_key(n: u8, param: u8) -> Option<Vec<u8>> {
    let (n, param) = match n {
        1..=12 => (n, param),
        // Add the Shift bit to the modifier mask.
        13..=24 => (n - 12, ((param - 1) | 1) + 1),
        _ => return None,
    };
    Some(match n {
        1 => letter_key(b'P', param, true),
        2 => letter_key(b'Q', param, true),
        3 => letter_key(b'R', param, true),
        4 => letter_key(b'S', param, true),
        5 => tilde_key(15, param),
        6 => tilde_key(17, param),
        7 => tilde_key(18, param),
        8 => tilde_key(19, param),
        9 => tilde_key(20, param),
        10 => tilde_key(21, param),
        11 => tilde_key(23, param),
        _ => tilde_key(24, param),
    })
}

fn encode_keypad(key: KeypadKey, state: ModState, modes: KeyModes) -> Option<Vec<u8>> {
    if modes.app_keypad {
        // ctlseqs "PC-Style Function Keys", numeric keypad table, DECKPAM column: SS3 + final;
        // modifiers go between SS3 and the final byte.
        let final_byte = match key {
            KeypadKey::Digit(d) if d <= 9 => b'p' + d,
            KeypadKey::Digit(_) => return None,
            KeypadKey::Decimal => b'n',
            KeypadKey::Separator => b'l',
            KeypadKey::Divide => b'o',
            KeypadKey::Multiply => b'j',
            KeypadKey::Subtract => b'm',
            KeypadKey::Add => b'k',
            KeypadKey::Enter => b'M',
            KeypadKey::Equal => b'X',
        };
        let param = state.param;
        return Some(if param > 1 {
            format!("\x1bO{param}{}", char::from(final_byte)).into_bytes()
        } else {
            vec![ESC, b'O', final_byte]
        });
    }
    // Numeric mode: the keypad types its character like the main keyboard.
    match key.numeric_char()? {
        '\r' => Some(with_meta(state.meta, return_bytes(modes))),
        c => {
            let mut buf = [0; 4];
            encode_character(c.encode_utf8(&mut buf), c, state, modes)
        }
    }
}

/// X11 control translation (`XLookupString`) as used by xterm: `@`..`~` and Space map to
/// `c & 0x1f`, `2` to NUL, `3`..`7` to ESC..US, `8` to DEL and `/` to US. Everything else is not
/// changed by Control.
#[must_use]
pub fn ctrl_byte(c: char) -> Option<u8> {
    let byte = u8::try_from(c).ok()?;
    match byte {
        b'@'..=b'~' | b' ' => Some(byte & 0x1f),
        b'2' => Some(0x00),
        b'3'..=b'7' => Some(byte - b'3' + 0x1b),
        b'8' => Some(0x7f),
        b'/' => Some(0x1f),
        _ => None,
    }
}

fn encode_character(text: &str, base: char, state: ModState, modes: KeyModes) -> Option<Vec<u8>> {
    if text.is_empty() {
        return None;
    }
    if state.ctrl {
        // Map the produced character (it carries Shift, so Ctrl+Shift+2 on a US layout is
        // Ctrl+@). Only when the key produced non-ASCII text (a composed or non-Latin
        // character) fall back to `base`: the key's physical US/ANSI letter when the platform
        // layer supplied one (Ctrl+Cyrillic-ef on the A key then sends SOH), otherwise the
        // layout's own base character (which on a Cyrillic layout has no C0 mapping either, so
        // the text is sent unchanged).
        let mut chars = text.chars();
        let byte = match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii() => ctrl_byte(c),
            (Some(_), _) if !text.is_ascii() => ctrl_byte(base),
            _ => None,
        };
        if let Some(byte) = byte {
            return Some(lnm_after_cr(with_meta(state.meta, &[byte]), modes));
        }
    }
    Some(lnm_after_cr(with_meta(state.meta, text.as_bytes()), modes))
}

/// LNM: any key that produces a bare CR (Return, Ctrl+M, a CR in the text) sends CR LF, as
/// xterm checks per keyboard character (an ESC prefix is kept in front).
fn lnm_after_cr(mut bytes: Vec<u8>, modes: KeyModes) -> Vec<u8> {
    if modes.line_feed_new_line && matches!(bytes.as_slice(), [b'\r'] | [ESC, b'\r']) {
        bytes.push(b'\n');
    }
    bytes
}
