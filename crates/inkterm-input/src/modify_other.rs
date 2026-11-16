//! xterm modifyOtherKeys encoder, levels 1 and 2 (`CSI > 4 ; Pv m`).
//!
//! Format: `CSI 27 ; m ; code ~` (xterm `formatOtherKeys: 0`, the only form selectable by a
//! control sequence; the `formatOtherKeys: 1` form `CSI code ; m u` is an xterm resource and is
//! not supported). `m` is the ctlseqs modifier parameter `1 + Shift(1) + Alt(2) + Ctrl(4)`.
//!
//! References: xterm `input.c` (`ModifyOtherKeys`, `allowedCharModifiers`, `modifyOtherKey`) and
//! the per-key output tables xterm publishes in "`XTerm` - 'Other' Modified Keys (us-apple)"
//! (<https://invisible-island.net/xterm/modified-keys-us-apple.html>). The rules below reproduce
//! those tables for every key of the US layout; T-KEY checks them row by row.
//!
//! Only character keys and Enter, Tab, Backspace and Escape are "other" keys. Cursor, editing,
//! function and keypad keys, and every key the rules leave alone, fall back to the legacy
//! encoder, as in xterm. Option follows FR-IN-2 like the legacy text keys: only an Option key
//! acting as Meta is the Alt modifier; a composing Option has already been applied to the text.
//!
//! Character key with produced text `t` (one code point) and layout base character `b`; the code
//! sent is `t` (the shifted character, as xterm reports the keysym after Shift):
//!
//! - Level 2: if `b` is `@`..`~` (xterm `IsControlInput`) or Space, any of Shift/Alt/Ctrl
//!   encodes; otherwise Alt or Ctrl does (Shift alone keeps `!`, `@` and so on as text).
//! - Level 1: Alt encodes; Ctrl without Alt encodes only when `b` or `t` has no C0 control
//!   mapping (the "well-known" Control combinations such as Ctrl+A or Ctrl+Shift+2 = NUL stay
//!   legacy); Shift alone never does.
//!
//! Named keys: Enter encodes with any modifier (code 13); Tab with any modifier (code 9), except
//! back-tab: Shift+Tab is xterm's `XK_ISO_Left_Tab` and stays legacy `CSI Z`, at level 2 Shift
//! plus Alt or Ctrl sends `CSI 27 ; m ; 9 ~`; Escape (code 27) behaves like a `@`..`~` key;
//! Backspace is reported only at level 2 and not for Ctrl alone (xterm keeps Ctrl+Backspace as
//! the backarrow toggle), with code 8 when Ctrl is held and 127 otherwise (the byte the key
//! sends unmodified).

use crate::key::{Key, KeyEvent, KeyEventKind, NamedKey, OptionAsMeta};
use crate::legacy::{LegacyEncoder, ctrl_byte};
use crate::protocol::{KeyEncoder, KeyModes, KeyboardProtocol, ModifyOtherKeysLevel};

/// xterm modifyOtherKeys encoder; the level comes from `modes.protocol` (with any other protocol
/// it behaves like [`LegacyEncoder`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct ModifyOtherKeysEncoder;

impl KeyEncoder for ModifyOtherKeysEncoder {
    fn encode(
        &self,
        event: &KeyEvent,
        modes: &KeyModes,
        option_as_meta: OptionAsMeta,
    ) -> Option<Vec<u8>> {
        if let KeyboardProtocol::ModifyOtherKeys(level) = modes.protocol
            && let Some(bytes) = modified(event, level, option_as_meta)
        {
            return Some(bytes);
        }
        LegacyEncoder.encode(event, modes, option_as_meta)
    }
}

/// `CSI 27 ; m ; code ~` if modifyOtherKeys reports this event, `None` to fall back to legacy.
fn modified(
    event: &KeyEvent,
    level: ModifyOtherKeysLevel,
    option_as_meta: OptionAsMeta,
) -> Option<Vec<u8>> {
    let mods = event.modifiers;
    // Releases are never reported; Command belongs to the application (legacy sends nothing).
    if event.kind == KeyEventKind::Release || mods.super_key() {
        return None;
    }
    let shift = mods.shift();
    let alt = mods.meta(option_as_meta);
    let ctrl = mods.ctrl();
    let any = shift || alt || ctrl;
    let level2 = level == ModifyOtherKeysLevel::Two;
    let code = match &event.key {
        Key::Named(NamedKey::Enter) if any => 13,
        Key::Named(NamedKey::Tab) if shift => {
            if level2 && (alt || ctrl) {
                9
            } else {
                return None;
            }
        }
        Key::Named(NamedKey::Tab) if any => 9,
        Key::Named(NamedKey::Escape) if (level2 && any) || alt => 27,
        Key::Named(NamedKey::Backspace) if level2 && (shift || alt) => {
            if ctrl {
                0x08
            } else {
                0x7f
            }
        }
        Key::Character { text, base, .. } => {
            let mut chars = text.chars();
            let (Some(t), None) = (chars.next(), chars.next()) else {
                return None;
            };
            let control_input = matches!(*base, '@'..='~');
            let report = if level2 {
                if control_input || *base == ' ' {
                    any
                } else {
                    alt || ctrl
                }
            } else {
                alt || (ctrl && (ctrl_byte(*base).is_none() || ctrl_byte(t).is_none()))
            };
            if !report {
                return None;
            }
            u32::from(t)
        }
        _ => return None,
    };
    let param = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    Some(format!("\x1b[27;{param};{code}~").into_bytes())
}
