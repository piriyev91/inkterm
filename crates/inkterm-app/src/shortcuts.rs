//! App shortcuts (Cmd+...): the binding table, resolved from the layout-independent shortcut
//! character of [`crate::keys::shortcut_char`] and the modifiers. Kept free of window state
//! so the whole table is tested across keyboard layouts.

use inkterm_input::Modifiers;
use inkterm_render::model::look::{LampCandidate, Look, ThemeKind};

/// An app action bound to a Cmd shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    /// Cmd+Q.
    Quit,
    /// Cmd+C.
    Copy,
    /// Cmd+V.
    Paste,
    /// Cmd+A.
    SelectAll,
    /// Cmd+K.
    ClearBuffer,
    /// Cmd+Ctrl+F.
    Fullscreen,
    /// Cmd+= (or Cmd++).
    ZoomIn,
    /// Cmd+-.
    ZoomOut,
    /// Cmd+0.
    ZoomReset,
    /// Cmd+L.
    ToggleLamp,
    /// Cmd+Shift+L.
    ToggleTheme,
    /// Cmd+Shift+P.
    TogglePlain,
    /// Cmd+Option+Shift+S (temporary).
    ToggleSoftLamp,
    /// Cmd+Option+Shift+1 / 2 / 9 / 0 (temporary).
    LampCandidate(LampCandidate),
    /// Cmd+Option+Shift+M (temporary).
    CycleLampModel,
    /// Cmd+Option+Shift+G (temporary).
    CycleBottomGates,
    /// Cmd+Option+Shift+B (temporary).
    ToggleBlink,
    /// Cmd+F: open the search overlay (FR-SEA-1).
    Find,
    /// Cmd+G: next match.
    FindNext,
    /// Cmd+Shift+G: previous match.
    FindPrev,
    /// Cmd+Option+R: regex on / off (search open).
    SearchRegex,
    /// Cmd+Option+C: case-sensitive on / off (search open).
    SearchCase,
}

impl Shortcut {
    /// Whether a key repeat fires the action again (zoom, copy, ...) or is ignored (toggles).
    #[must_use]
    pub fn repeats(self) -> bool {
        matches!(
            self,
            Self::Quit
                | Self::Copy
                | Self::Paste
                | Self::SelectAll
                | Self::ClearBuffer
                | Self::ZoomIn
                | Self::ZoomOut
                | Self::ZoomReset
                | Self::FindNext
                | Self::FindPrev
        )
    }
}

/// The binding table: shortcut character (lowercase, from [`crate::keys::shortcut_char`]) and
/// modifiers (Cmd held) to an action.
#[must_use]
pub fn resolve(c: char, mods: Modifiers) -> Option<Shortcut> {
    let (shift, alt, ctrl) = (mods.shift(), mods.alt(), mods.ctrl());
    if !mods.super_key() {
        return None;
    }
    // Temporary comparison shortcuts until the M4 quick bar and menus (Cmd+Option+Shift).
    if shift && alt && !ctrl {
        return Some(match c {
            's' => Shortcut::ToggleSoftLamp,
            '1' => Shortcut::LampCandidate(LampCandidate::A),
            '2' => Shortcut::LampCandidate(LampCandidate::B),
            '9' => Shortcut::LampCandidate(LampCandidate::Spec),
            '0' => Shortcut::LampCandidate(LampCandidate::Default),
            'm' => Shortcut::CycleLampModel,
            'g' => Shortcut::CycleBottomGates,
            'b' => Shortcut::ToggleBlink,
            _ => return None,
        });
    }
    if ctrl {
        return (c == 'f' && !alt).then_some(Shortcut::Fullscreen);
    }
    if alt && !shift {
        return match c {
            'r' => Some(Shortcut::SearchRegex),
            'c' => Some(Shortcut::SearchCase),
            _ => None,
        };
    }
    Some(match (c, shift) {
        ('q', _) => Shortcut::Quit,
        ('c', false) => Shortcut::Copy,
        ('v', false) => Shortcut::Paste,
        ('a', false) => Shortcut::SelectAll,
        ('k', false) => Shortcut::ClearBuffer,
        ('=' | '+', _) => Shortcut::ZoomIn,
        ('-', false) => Shortcut::ZoomOut,
        ('0', false) => Shortcut::ZoomReset,
        ('l', false) => Shortcut::ToggleLamp,
        ('l', true) => Shortcut::ToggleTheme,
        ('p', true) => Shortcut::TogglePlain,
        ('f', false) => Shortcut::Find,
        ('g', false) => Shortcut::FindNext,
        ('g', true) => Shortcut::FindPrev,
        _ => return None,
    })
}

/// Cmd+L (SPEC 3.3 "Light off", 3.10 plain mode). Plain mode forces the lamp off without
/// changing the setting, so toggling the setting there would show nothing: Cmd+L in plain
/// mode leaves plain mode with the lamp on. Elsewhere it toggles the lamp of the current
/// theme (in daylight that is the gentle highlight of 3.10, not the lamp theme). Returns the
/// notice shown on screen.
pub fn toggle_lamp(look: &mut Look) -> &'static str {
    if look.plain {
        look.plain = false;
        look.lamp_enabled = Some(true);
        return " plain mode off, lamp on (Cmd+Shift+P: plain mode) ";
    }
    let on = look
        .lamp_enabled
        .unwrap_or(look.theme.theme().lamp_enabled_default);
    look.lamp_enabled = Some(!on);
    match (on, look.theme) {
        (true, _) => " lamp off (Cmd+L: lamp on) ",
        (false, ThemeKind::Daylight) => " daylight lamp on (Cmd+Shift+L: lamp theme) ",
        (false, ThemeKind::Lamp) => " lamp on ",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::shortcut_char;
    use inkterm_render::model::look::LampModel;
    use winit::keyboard::{Key as WKey, KeyCode as K, PhysicalKey};

    /// Unmodified character of a physical key on a layout (the keys the table uses).
    fn layout_char(layout: &str, code: K) -> char {
        let us = crate::keys::us_char(code).expect("bound key");
        match layout {
            // Cyrillic ЙЦУКЕН: letters are Cyrillic, digits and = - unchanged.
            "russian" => match code {
                K::KeyQ => 'й',
                K::KeyC => 'с',
                K::KeyV => 'м',
                K::KeyA => 'ф',
                K::KeyK => 'л',
                K::KeyF => 'а',
                K::KeyL => 'д',
                K::KeyP => 'з',
                K::KeyS => 'ы',
                K::KeyM => 'ь',
                K::KeyG => 'п',
                K::KeyB => 'и',
                K::KeyR => 'к',
                _ => us,
            },
            // Azerbaijani / Turkish-Q: Latin letters on these keys as on US (ı, ə, ş, ç, ğ,
            // ö, ü sit on other keys); I gives dotless ı.
            "azerbaijani" | "turkish" => match code {
                K::KeyI => 'ı',
                _ => us,
            },
            _ => us,
        }
    }

    /// The character macOS produces with Option (and Shift) held on US / ABC, which a naive
    /// matcher would see (`µ`, `Â`, ...).
    fn option_char(code: K, shift: bool) -> char {
        match (code, shift) {
            (K::KeyS, true) => 'Í',
            (K::KeyM, true) => 'Â',
            (K::KeyG, true) => '˝',
            (K::KeyB, true) => 'ı',
            (K::Digit1, true) => '⁄',
            (K::Digit2, true) => '€',
            (K::Digit9, true) => '·',
            (K::Digit0, true) => '‚',
            (K::KeyM, false) => 'µ',
            (K::KeyR, false) => '®',
            (K::KeyC, false) => 'ç',
            _ => '∂',
        }
    }

    const CMD: Modifiers = Modifiers::SUPER;

    /// Every binding: physical key, modifiers, action.
    fn table() -> Vec<(K, Modifiers, Shortcut)> {
        let s = Modifiers::SHIFT;
        let a = Modifiers::LEFT_ALT;
        let dbg = CMD | s | a;
        vec![
            (K::KeyQ, CMD, Shortcut::Quit),
            (K::KeyC, CMD, Shortcut::Copy),
            (K::KeyV, CMD, Shortcut::Paste),
            (K::KeyA, CMD, Shortcut::SelectAll),
            (K::KeyK, CMD, Shortcut::ClearBuffer),
            (K::KeyF, CMD | Modifiers::CTRL, Shortcut::Fullscreen),
            (K::Equal, CMD, Shortcut::ZoomIn),
            (K::Minus, CMD, Shortcut::ZoomOut),
            (K::Digit0, CMD, Shortcut::ZoomReset),
            (K::KeyL, CMD, Shortcut::ToggleLamp),
            (K::KeyL, CMD | s, Shortcut::ToggleTheme),
            (K::KeyP, CMD | s, Shortcut::TogglePlain),
            (K::KeyF, CMD, Shortcut::Find),
            (K::KeyG, CMD, Shortcut::FindNext),
            (K::KeyG, CMD | s, Shortcut::FindPrev),
            (K::KeyR, CMD | a, Shortcut::SearchRegex),
            (K::KeyC, CMD | a, Shortcut::SearchCase),
            (K::KeyS, dbg, Shortcut::ToggleSoftLamp),
            (K::Digit1, dbg, Shortcut::LampCandidate(LampCandidate::A)),
            (K::Digit2, dbg, Shortcut::LampCandidate(LampCandidate::B)),
            (K::Digit9, dbg, Shortcut::LampCandidate(LampCandidate::Spec)),
            (
                K::Digit0,
                dbg,
                Shortcut::LampCandidate(LampCandidate::Default),
            ),
            (K::KeyM, dbg, Shortcut::CycleLampModel),
            (K::KeyG, dbg, Shortcut::CycleBottomGates),
            (K::KeyB, dbg, Shortcut::ToggleBlink),
            // Right Option works too.
            (
                K::KeyM,
                CMD | s | Modifiers::RIGHT_ALT,
                Shortcut::CycleLampModel,
            ),
        ]
    }

    #[test]
    fn every_binding_resolves_on_every_layout() {
        for layout in ["us", "azerbaijani", "turkish", "russian"] {
            for (code, mods, want) in table() {
                let phys = PhysicalKey::Code(code);
                // key_without_modifiers: the layout's unmodified character.
                let base = WKey::Character(layout_char(layout, code).to_string().into());
                let got = shortcut_char(&base, phys).and_then(|c| resolve(c, mods));
                assert_eq!(got, Some(want), "{layout} {code:?} {mods:?}");
                // Worst case: a matcher that sees the Option-produced character instead.
                if mods.alt() {
                    let opt = WKey::Character(option_char(code, mods.shift()).to_string().into());
                    let got = shortcut_char(&opt, phys).and_then(|c| resolve(c, mods));
                    assert_eq!(got, Some(want), "{layout} {code:?} with Option char");
                }
            }
        }
    }

    #[test]
    fn non_shortcuts_stay_unbound() {
        let l = PhysicalKey::Code(K::KeyL);
        let base = WKey::Character("l".into());
        // Without Cmd nothing is an app shortcut; Cmd+Ctrl+L is not bound.
        assert_eq!(
            shortcut_char(&base, l).and_then(|c| resolve(c, Modifiers::SHIFT)),
            None
        );
        assert_eq!(resolve('l', CMD | Modifiers::CTRL), None);
        assert_eq!(resolve('x', CMD), None);
        // A Latin layout's character wins over the key position (AZERTY: the A key is 'q').
        // Cmd+Shift+= : the shifted base `+` is ASCII and resolves like `=` (zoom in, US).
        let plus = WKey::Character("+".into());
        assert_eq!(
            shortcut_char(&plus, PhysicalKey::Code(K::Equal))
                .and_then(|c| resolve(c, CMD | Modifiers::SHIFT)),
            Some(Shortcut::ZoomIn)
        );
        // AZERTY Cmd+0: the key gives `à` (not ASCII), so the physical key's `0` applies.
        let a_grave = WKey::Character("à".into());
        assert_eq!(
            shortcut_char(&a_grave, PhysicalKey::Code(K::Digit0)).and_then(|c| resolve(c, CMD)),
            Some(Shortcut::ZoomReset)
        );
        let azerty = WKey::Character("q".into());
        assert_eq!(
            shortcut_char(&azerty, PhysicalKey::Code(K::KeyA)),
            Some('q')
        );
    }

    #[test]
    fn cmd_l_from_every_state_gives_a_visible_lamp_change() {
        let lamp_on = |look: &Look| look.effective().lamp_on;
        // Default (bottom model, lamp theme): off, then on again.
        let mut look = Look::default();
        assert!(lamp_on(&look));
        assert!(toggle_lamp(&mut look).contains("lamp off"));
        assert!(!lamp_on(&look));
        toggle_lamp(&mut look);
        assert!(lamp_on(&look));
        // Fan model: the same.
        let mut fan = Look::default();
        fan.lamp.model = LampModel::Fan;
        toggle_lamp(&mut fan);
        assert!(!lamp_on(&fan));
        // Plain mode: Cmd+L leaves plain mode and the lamp is on (previously a no-op).
        let mut plain = Look {
            plain: true,
            ..Look::default()
        };
        assert!(!lamp_on(&plain));
        assert!(toggle_lamp(&mut plain).contains("plain mode off"));
        assert!(!plain.plain && lamp_on(&plain));
        // Plain mode after the lamp had been switched off: still back to the lamp.
        let mut plain_off = Look {
            plain: true,
            lamp_enabled: Some(false),
            ..Look::default()
        };
        toggle_lamp(&mut plain_off);
        assert!(lamp_on(&plain_off));
        // Daylight: the lamp is off by default; Cmd+L turns the daylight lamp on and the
        // notice names Cmd+Shift+L for the lamp theme.
        let mut day = Look {
            theme: ThemeKind::Daylight,
            ..Look::default()
        };
        assert!(!lamp_on(&day));
        assert!(toggle_lamp(&mut day).contains("Cmd+Shift+L"));
        assert!(lamp_on(&day));
        // After a carry (M3; the lamp state is the same look): Cmd+L still toggles.
        let mut carried = Look::default();
        toggle_lamp(&mut carried);
        toggle_lamp(&mut carried);
        assert!(lamp_on(&carried));
    }
}
