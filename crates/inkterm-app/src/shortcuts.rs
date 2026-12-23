//! App shortcuts: the configured bindings of SPEC 6 ([`inkterm_config::keys`]) looked up by the
//! pressed chord. The chord's key is the layout-independent shortcut character of
//! [`crate::keys::shortcut_char`] (the Latin letter of the key, else its US position, so
//! shortcuts work on any keyboard layout) or the named key. Kept free of window state so the
//! whole table is tested across keyboard layouts.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use inkterm_config::keys::{Action, Binding, Chord, ChordKey, Mods, NamedKey, effective_bindings};
use inkterm_input::Modifiers;
use inkterm_render::model::look::{
    BOTTOM_ANGLE_STEP, BOTTOM_HALF_ANGLE_RANGE, BOTTOM_TILT_RANGE, LampCandidate, Look, ThemeKind,
};
use winit::keyboard::{Key as WKey, NamedKey as WNamed, PhysicalKey};

/// Former name of [`Action`]; `act/shell.rs` and `act/workspace.rs` still use it.
pub type Shortcut = Action;

/// A fixed shortcut that is not a bindable action: the search bar's switches and the temporary
/// comparison keys of the look prototype (Cmd+Option+Shift). They apply only when the
/// configured bindings do not claim the chord ([`fixed_chords`] lists them; a user binding of
/// one of them is reported by [`shadowed_fixed`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fixed {
    /// Cmd+Option+R: regex on / off (search open).
    SearchRegex,
    /// Cmd+Option+C: case-sensitive on / off (search open).
    SearchCase,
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
}

/// What a key press resolved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// A configured action.
    Action(Action),
    /// A fixed shortcut.
    Fixed(Fixed),
}

impl Route {
    /// Whether a key repeat fires it again (zoom, copy, scrolling, ...) or is ignored (toggles).
    #[must_use]
    pub fn repeats(self) -> bool {
        match self {
            Self::Action(a) => repeats(a),
            Self::Fixed(_) => false,
        }
    }

    /// Whether it returns a carried lamp (SPEC 3.3.1 e): lamp off, theme, plain mode, paste,
    /// search and the lamp model switch.
    #[must_use]
    pub fn ends_carry(self) -> bool {
        matches!(
            self,
            Self::Action(
                Action::ToggleLamp
                    | Action::ToggleTheme
                    | Action::TogglePlain
                    | Action::Paste
                    | Action::Find
            ) | Self::Fixed(Fixed::CycleLampModel)
        )
    }
}

/// Whether a key repeat fires `action` again.
#[must_use]
pub fn repeats(action: Action) -> bool {
    matches!(
        action,
        Action::Quit
            | Action::Copy
            | Action::Paste
            | Action::SelectAll
            | Action::ClearBuffer
            | Action::ZoomIn
            | Action::ZoomOut
            | Action::ZoomReset
            | Action::FindNext
            | Action::FindPrevious
            | Action::NarrowLight
            | Action::WidenLight
            | Action::TiltLightLeft
            | Action::TiltLightRight
            | Action::ScrollLineUp
            | Action::ScrollLineDown
            | Action::ScrollPageUp
            | Action::ScrollPageDown
            | Action::PreviousPrompt
            | Action::NextPrompt
    )
}

/// The chord modifiers of the held modifier keys (either Option key counts).
#[must_use]
pub fn chord_mods(mods: Modifiers) -> Mods {
    Mods {
        cmd: mods.super_key(),
        ctrl: mods.ctrl(),
        opt: mods.alt(),
        shift: mods.shift(),
    }
}

/// The named key of a chord for a winit named key.
fn named_key(key: &WKey) -> Option<NamedKey> {
    let WKey::Named(n) = key else {
        return None;
    };
    Some(match n {
        WNamed::Enter => NamedKey::Enter,
        WNamed::Tab => NamedKey::Tab,
        WNamed::Escape => NamedKey::Escape,
        WNamed::Space => NamedKey::Space,
        WNamed::Backspace => NamedKey::Backspace,
        WNamed::Delete => NamedKey::Delete,
        WNamed::ArrowUp => NamedKey::Up,
        WNamed::ArrowDown => NamedKey::Down,
        WNamed::ArrowLeft => NamedKey::Left,
        WNamed::ArrowRight => NamedKey::Right,
        WNamed::Home => NamedKey::Home,
        WNamed::End => NamedKey::End,
        WNamed::PageUp => NamedKey::PageUp,
        WNamed::PageDown => NamedKey::PageDown,
        WNamed::Insert => NamedKey::Insert,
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
        _ => return None,
    })
}

/// The chord of a key press: `base` is the key without modifiers, `logical` the key as the
/// layout and modifiers produce it (only its named keys matter), `physical` the key position.
/// `None` for a key that cannot be part of a chord.
#[must_use]
pub fn chord_of(
    base: &WKey,
    logical: &WKey,
    physical: PhysicalKey,
    mods: Modifiers,
) -> Option<Chord> {
    let key = match named_key(logical) {
        Some(n) => ChordKey::Named(n),
        None => ChordKey::Char(crate::keys::shortcut_char(base, physical)?),
    };
    Some(Chord {
        mods: chord_mods(mods),
        key,
    })
}

/// The effective bindings: the defaults of SPEC 6 with the user's `[keybindings]` applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings {
    map: BTreeMap<Chord, Action>,
    /// Chords the user set to `"none"`: a fixed shortcut on them is off too.
    freed: Vec<Chord>,
}

impl Default for Bindings {
    fn default() -> Self {
        Self::new(&BTreeMap::new())
    }
}

impl Bindings {
    /// The defaults merged with the user's entries (a user entry replaces the default of its
    /// chord, `"none"` frees it).
    #[must_use]
    pub fn new(user: &BTreeMap<Chord, Binding>) -> Self {
        Self {
            map: effective_bindings(user),
            freed: user
                .iter()
                .filter(|(_, b)| matches!(b, Binding::Unbind))
                .map(|(c, _)| *c)
                .collect(),
        }
    }

    /// The action bound to `chord`. `=` and `+` are one key: Cmd+Shift+= finds a binding of
    /// Cmd+= when nothing is bound to the shifted chord itself.
    #[must_use]
    pub fn lookup(&self, chord: Chord) -> Option<Action> {
        self.map.get(&chord).copied().or_else(|| {
            let plus = match chord.key {
                ChordKey::Char('+') => true,
                ChordKey::Char('=') => chord.mods.shift,
                ChordKey::Char(_) | ChordKey::Named(_) => false,
            };
            plus.then(|| {
                self.map.get(&Chord {
                    mods: Mods {
                        shift: false,
                        ..chord.mods
                    },
                    key: ChordKey::Char('='),
                })
            })
            .flatten()
            .copied()
        })
    }

    /// What the key press resolves to: a configured action, else a fixed shortcut, else `None`
    /// (the key goes to the terminal). A character key without modifiers is never a shortcut.
    #[must_use]
    pub fn route(
        &self,
        base: &WKey,
        logical: &WKey,
        physical: PhysicalKey,
        mods: Modifiers,
    ) -> Option<Route> {
        self.route_chord(chord_of(base, logical, physical, mods)?)
    }

    /// What a chord resolves to (see [`Bindings::route`]); the key monitor of
    /// `crate::responder` decides with it from an `NSEvent`, which has no winit key.
    #[must_use]
    pub fn route_chord(&self, chord: Chord) -> Option<Route> {
        if chord.mods.is_empty() && matches!(chord.key, ChordKey::Char(_)) {
            return None;
        }
        if let Some(a) = self.lookup(chord) {
            return Some(Route::Action(a));
        }
        match chord.key {
            // A `"none"` entry on a fixed chord switches the fixed shortcut off.
            ChordKey::Char(c) if chord.mods.cmd && !self.freed.contains(&chord) => {
                fixed(c, chord.mods).map(Route::Fixed)
            }
            ChordKey::Char(_) | ChordKey::Named(_) => None,
        }
    }
}

/// The fixed shortcuts (Cmd held): see [`Fixed`].
fn fixed(c: char, mods: Mods) -> Option<Fixed> {
    if mods.ctrl {
        return None;
    }
    match (mods.opt, mods.shift, c) {
        (true, true, 's') => Some(Fixed::ToggleSoftLamp),
        (true, true, '1') => Some(Fixed::LampCandidate(LampCandidate::A)),
        (true, true, '2') => Some(Fixed::LampCandidate(LampCandidate::B)),
        (true, true, '9') => Some(Fixed::LampCandidate(LampCandidate::Spec)),
        (true, true, '0') => Some(Fixed::LampCandidate(LampCandidate::Default)),
        (true, true, 'm') => Some(Fixed::CycleLampModel),
        (true, true, 'g') => Some(Fixed::CycleBottomGates),
        (true, true, 'b') => Some(Fixed::ToggleBlink),
        (true, false, 'r') => Some(Fixed::SearchRegex),
        (true, false, 'c') => Some(Fixed::SearchCase),
        _ => None,
    }
}

/// The fixed shortcuts as `(chord, what it does)`: the chords a `[keybindings]` entry would
/// replace (`inkterm --list-actions` prints them).
#[must_use]
pub fn fixed_chords() -> Vec<(Chord, &'static str)> {
    [
        ("cmd+opt+r", "search: regex on / off"),
        ("cmd+opt+c", "search: case-sensitive on / off"),
        ("cmd+opt+shift+s", "look comparison: soft lamp"),
        ("cmd+opt+shift+1", "look comparison: lamp cone a"),
        ("cmd+opt+shift+2", "look comparison: lamp cone b"),
        ("cmd+opt+shift+9", "look comparison: lamp cone spec"),
        ("cmd+opt+shift+0", "look comparison: lamp cone default"),
        ("cmd+opt+shift+m", "look comparison: lamp model"),
        ("cmd+opt+shift+g", "look comparison: bottom gates"),
        ("cmd+opt+shift+b", "look comparison: cursor blink"),
    ]
    .into_iter()
    .filter_map(|(c, what)| Chord::parse(c).ok().map(|c| (c, what)))
    .collect()
}

/// The text `inkterm --list-actions` adds for the fixed shortcuts.
#[must_use]
pub fn fixed_chords_text() -> String {
    let mut out = String::from(
        "\nFixed shortcuts (not actions; a [keybindings] entry for the same chord replaces them):\n",
    );
    for (chord, what) in fixed_chords() {
        let _ = writeln!(out, "  {:<18}{what}", chord.to_string());
    }
    out
}

/// Notes for the user bindings that replace a fixed shortcut (the binding wins).
#[must_use]
pub fn shadowed_fixed(user: &BTreeMap<Chord, Binding>) -> Vec<String> {
    fixed_chords()
        .into_iter()
        .filter(|(chord, _)| user.contains_key(chord))
        .map(|(chord, what)| {
            let verb = match user.get(&chord) {
                Some(Binding::Unbind) => "switches off",
                _ => "replaces",
            };
            format!("{chord} {verb} the fixed shortcut ({what})")
        })
        .collect()
}

/// Direction of a live lamp adjustment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Narrower / to the left.
    Down,
    /// Wider / to the right.
    Up,
}

/// A live adjustment of the bottom-model lamp (D70).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LampStep {
    /// Fan half angle, `narrow_light` / `widen_light`.
    HalfAngle(Step),
    /// Fan tilt, `tilt_light_left` / `tilt_light_right`.
    Tilt(Step),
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

/// `narrow_light`, `widen_light`, `tilt_light_left`, `tilt_light_right` (D70): steps the bottom model's fan half angle
/// (40..90) or tilt (-30..30) by 2 degrees, clamped to the range. Returns the notice; the
/// value applies to the bottom model whichever model is active (the fan model has its own
/// cone and no tilt), so the notice says so when the fan model is shown.
pub fn step_lamp(look: &mut Look, action: LampStep) -> String {
    let b = &mut look.lamp.bottom;
    let (name, value, lo, hi, step) = match action {
        LampStep::HalfAngle(step) => (
            "lamp half angle",
            &mut b.half_angle,
            BOTTOM_HALF_ANGLE_RANGE.0,
            BOTTOM_HALF_ANGLE_RANGE.1,
            step,
        ),
        LampStep::Tilt(step) => (
            "lamp tilt",
            &mut b.tilt,
            BOTTOM_TILT_RANGE.0,
            BOTTOM_TILT_RANGE.1,
            step,
        ),
    };
    let delta = match step {
        Step::Down => -BOTTOM_ANGLE_STEP,
        Step::Up => BOTTOM_ANGLE_STEP,
    };
    *value = (*value + delta).clamp(lo, hi);
    let v = *value;
    let edge = if v <= lo {
        " (minimum)"
    } else if v >= hi {
        " (maximum)"
    } else {
        ""
    };
    let model = if look.lamp.model == inkterm_render::model::look::LampModel::Bottom {
        ""
    } else {
        ", bottom model only"
    };
    format!(" {name} {v:.0}\u{b0}{edge}{model} ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_render::model::look::{BOTTOM_DEFAULT_HALF_ANGLE, LampModel};
    use winit::keyboard::KeyCode as K;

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
                K::KeyE => 'у',
                K::KeyN => 'т',
                K::KeyR => 'к',
                K::BracketLeft => 'х',
                K::BracketRight => 'ъ',
                K::Comma => 'б',
                K::Period => 'ю',
                _ => us,
            },
            // Azerbaijani / Turkish-Q: Latin letters on these keys as on US (ı, ə, ş, ç, ğ,
            // ö, ü sit on other keys); I gives dotless ı.
            // Their bracket keys carry non-ASCII Latin letters (ğ / ü on Turkish-Q, ö / ə on
            // Azerbaijani), which the lookup answers with the key's US position.
            "turkish" => match code {
                K::KeyI => 'ı',
                K::BracketLeft => 'ğ',
                K::BracketRight => 'ü',
                _ => us,
            },
            "azerbaijani" => match code {
                K::KeyI => 'ı',
                K::BracketLeft => 'ö',
                K::BracketRight => 'ə',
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
            (K::BracketLeft, false) => '“',
            (K::BracketRight, false) => '‘',
            (K::Comma, false) => '≤',
            (K::Period, false) => '≥',
            _ => '∂',
        }
    }

    const CMD: Modifiers = Modifiers::SUPER;

    fn user(entries: &[(&str, Binding)]) -> BTreeMap<Chord, Binding> {
        entries
            .iter()
            .map(|(c, b)| (Chord::parse(c).unwrap(), *b))
            .collect()
    }

    /// The route of a key press that produces `base` and, with the modifiers, `logical`.
    fn route(b: &Bindings, base: &WKey, logical: &WKey, code: K, mods: Modifiers) -> Option<Route> {
        b.route(base, logical, PhysicalKey::Code(code), mods)
    }

    fn route_char(b: &Bindings, layout: &str, code: K, mods: Modifiers) -> Option<Route> {
        let base = WKey::Character(layout_char(layout, code).to_string().into());
        route(b, &base, &base, code, mods)
    }

    /// Every character binding: physical key, modifiers, route.
    fn table() -> Vec<(K, Modifiers, Route)> {
        use Action as A;
        let s = Modifiers::SHIFT;
        let a = Modifiers::LEFT_ALT;
        let dbg = CMD | s | a;
        let act = |x: A| Route::Action(x);
        let fx = |x: Fixed| Route::Fixed(x);
        vec![
            (K::KeyQ, CMD, act(A::Quit)),
            (K::KeyC, CMD, act(A::Copy)),
            (K::KeyV, CMD, act(A::Paste)),
            (K::KeyA, CMD, act(A::SelectAll)),
            (K::KeyK, CMD, act(A::ClearBuffer)),
            (K::KeyF, CMD | Modifiers::CTRL, act(A::Fullscreen)),
            (K::Equal, CMD, act(A::ZoomIn)),
            // Cmd+Shift+= (Cmd++) zooms in too.
            (K::Equal, CMD | s, act(A::ZoomIn)),
            (K::Minus, CMD, act(A::ZoomOut)),
            (K::Digit0, CMD, act(A::ZoomReset)),
            (K::KeyL, CMD, act(A::ToggleLamp)),
            (K::KeyL, CMD | s, act(A::ToggleTheme)),
            (K::KeyP, CMD | s, act(A::TogglePlain)),
            (K::KeyF, CMD, act(A::Find)),
            (K::KeyG, CMD, act(A::FindNext)),
            (K::KeyG, CMD | s, act(A::FindPrevious)),
            (K::BracketLeft, CMD | a, act(A::NarrowLight)),
            (K::BracketRight, CMD | a, act(A::WidenLight)),
            (K::Comma, CMD | a, act(A::TiltLightLeft)),
            (K::Period, CMD | a, act(A::TiltLightRight)),
            (K::BracketLeft, CMD, act(A::PreviousPane)),
            (K::BracketRight, CMD | s, act(A::NextTab)),
            // Sidebar and workspaces (FR-SB-11, D286).
            (K::KeyB, CMD, act(A::ToggleSidebar)),
            (K::KeyE, CMD | s, act(A::FocusSidebar)),
            (K::KeyJ, CMD, act(A::NextWaiting)),
            (K::KeyN, CMD | s, act(A::NewWorkspace)),
            (
                K::BracketRight,
                CMD | Modifiers::CTRL,
                act(A::NextWorkspace),
            ),
            (
                K::BracketLeft,
                CMD | Modifiers::CTRL,
                act(A::PreviousWorkspace),
            ),
            (K::Digit1, CMD | Modifiers::CTRL, act(A::GotoWorkspace1)),
            (K::Digit2, CMD | Modifiers::CTRL, act(A::GotoWorkspace2)),
            (K::Digit3, CMD | Modifiers::CTRL, act(A::GotoWorkspace3)),
            (K::Digit4, CMD | Modifiers::CTRL, act(A::GotoWorkspace4)),
            (K::Digit5, CMD | Modifiers::CTRL, act(A::GotoWorkspace5)),
            (K::Digit6, CMD | Modifiers::CTRL, act(A::GotoWorkspace6)),
            (K::Digit7, CMD | Modifiers::CTRL, act(A::GotoWorkspace7)),
            (K::Digit8, CMD | Modifiers::CTRL, act(A::GotoWorkspace8)),
            (K::Digit9, CMD | Modifiers::CTRL, act(A::LastWorkspace)),
            (K::KeyR, CMD | a, fx(Fixed::SearchRegex)),
            (K::KeyC, CMD | a, fx(Fixed::SearchCase)),
            (K::KeyS, dbg, fx(Fixed::ToggleSoftLamp)),
            (K::Digit1, dbg, fx(Fixed::LampCandidate(LampCandidate::A))),
            (K::Digit2, dbg, fx(Fixed::LampCandidate(LampCandidate::B))),
            (
                K::Digit9,
                dbg,
                fx(Fixed::LampCandidate(LampCandidate::Spec)),
            ),
            (
                K::Digit0,
                dbg,
                fx(Fixed::LampCandidate(LampCandidate::Default)),
            ),
            (K::KeyM, dbg, fx(Fixed::CycleLampModel)),
            (K::KeyG, dbg, fx(Fixed::CycleBottomGates)),
            (K::KeyB, dbg, fx(Fixed::ToggleBlink)),
            // Right Option works too.
            (
                K::KeyM,
                CMD | s | Modifiers::RIGHT_ALT,
                fx(Fixed::CycleLampModel),
            ),
        ]
    }

    #[test]
    fn every_binding_resolves_on_every_layout() {
        let b = Bindings::default();
        for layout in ["us", "azerbaijani", "turkish", "russian"] {
            for (code, mods, want) in table() {
                let got = route_char(&b, layout, code, mods);
                assert_eq!(got, Some(want), "{layout} {code:?} {mods:?}");
                // Worst case: the key as the Option-produced character, which a naive
                // matcher would see; the base key is what the lookup uses.
                if mods.alt() {
                    let opt = WKey::Character(option_char(code, mods.shift()).to_string().into());
                    let base = WKey::Character(layout_char(layout, code).to_string().into());
                    let got = route(&b, &base, &opt, code, mods);
                    assert_eq!(got, Some(want), "{layout} {code:?} with Option char");
                }
            }
        }
    }

    #[test]
    fn non_shortcuts_stay_unbound() {
        let b = Bindings::default();
        let l = WKey::Character("l".into());
        // Without Cmd nothing is an app shortcut; Cmd+Ctrl+L is not bound.
        assert_eq!(route(&b, &l, &l, K::KeyL, Modifiers::SHIFT), None);
        assert_eq!(route(&b, &l, &l, K::KeyL, Modifiers::default()), None);
        assert_eq!(route(&b, &l, &l, K::KeyL, CMD | Modifiers::CTRL), None);
        let x = WKey::Character("x".into());
        assert_eq!(route(&b, &x, &x, K::KeyX, CMD), None);
        // AZERTY Cmd+0: the key gives `a-grave` (not ASCII), so the physical key's `0` applies.
        let a_grave = WKey::Character("\u{e0}".into());
        assert_eq!(
            route(&b, &a_grave, &a_grave, K::Digit0, CMD),
            Some(Route::Action(Action::ZoomReset))
        );
        // AZERTY: the A key is `q` and a Latin layout's character wins over the position.
        let azerty = WKey::Character("q".into());
        assert_eq!(
            route(&b, &azerty, &azerty, K::KeyA, CMD),
            Some(Route::Action(Action::Quit))
        );
    }

    #[test]
    fn named_keys_and_the_scroll_defaults() {
        let b = Bindings::default();
        let pgup = WKey::Named(WNamed::PageUp);
        let named = |mods| route(&b, &pgup, &pgup, K::PageUp, mods);
        // Shift+PageUp scrolls the scrollback; a plain PageUp goes to the program.
        assert_eq!(
            named(Modifiers::SHIFT),
            Some(Route::Action(Action::ScrollPageUp))
        );
        assert_eq!(named(Modifiers::default()), None);
        let up = WKey::Named(WNamed::ArrowUp);
        assert_eq!(
            route(&b, &up, &up, K::ArrowUp, CMD),
            Some(Route::Action(Action::PreviousPrompt))
        );
        assert_eq!(
            route(&b, &up, &up, K::ArrowUp, CMD | Modifiers::SHIFT),
            Some(Route::Action(Action::ScrollLineUp))
        );
        let tab = WKey::Named(WNamed::Tab);
        assert_eq!(
            route(&b, &tab, &tab, K::Tab, Modifiers::CTRL),
            Some(Route::Action(Action::NextTab))
        );
        // Plain arrows and Tab type into the terminal.
        assert_eq!(route(&b, &up, &up, K::ArrowUp, Modifiers::default()), None);
        assert_eq!(route(&b, &tab, &tab, K::Tab, Modifiers::default()), None);
    }

    #[test]
    fn user_rebinding_moves_the_action_and_frees_the_old_chord() {
        // Cmd+J toggles the lamp, Cmd+L is freed, Cmd+D now splits down, Cmd+K is unbound.
        let b = Bindings::new(&user(&[
            ("cmd+j", Binding::Action(Action::ToggleLamp)),
            ("cmd+l", Binding::Unbind),
            ("cmd+d", Binding::Action(Action::SplitDown)),
            ("cmd+k", Binding::Unbind),
        ]));
        let chars = |c: &str, code| {
            let k = WKey::Character(c.into());
            route(&b, &k, &k, code, CMD)
        };
        assert_eq!(chars("j", K::KeyJ), Some(Route::Action(Action::ToggleLamp)));
        assert_eq!(chars("l", K::KeyL), None, "the old chord is free");
        assert_eq!(chars("d", K::KeyD), Some(Route::Action(Action::SplitDown)));
        assert_eq!(chars("k", K::KeyK), None);
        // Other defaults stay.
        assert_eq!(chars("q", K::KeyQ), Some(Route::Action(Action::Quit)));
        // The chord keeps working on a non-Latin layout through the physical key.
        let ru = WKey::Character("\u{43e}".into());
        assert_eq!(
            route(&b, &ru, &ru, K::KeyJ, CMD),
            Some(Route::Action(Action::ToggleLamp))
        );
        // A rebinding to a chord without Cmd (a named key) resolves too.
        let f5 = Bindings::new(&user(&[("f5", Binding::Action(Action::Find))]));
        let key = WKey::Named(WNamed::F5);
        assert_eq!(
            route(&f5, &key, &key, K::F5, Modifiers::default()),
            Some(Route::Action(Action::Find))
        );
    }

    #[test]
    fn every_default_chord_resolves_to_its_action() {
        // The effective table equals the defaults of SPEC 6, every chord reachable by a key.
        let b = Bindings::default();
        for (text, action) in inkterm_config::keys::default_bindings() {
            let chord = Chord::parse(text).unwrap();
            assert_eq!(b.lookup(chord), Some(action), "{text}");
        }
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

    #[test]
    fn lamp_angle_shortcuts_step_and_clamp() {
        // Cmd+[ / ] (pane focus, SPEC 6) and Cmd+Shift+[ / ] (tabs) stay free of the lamp.
        let b = Bindings::default();
        let lb = WKey::Character("[".into());
        assert_eq!(
            route(&b, &lb, &lb, K::BracketLeft, CMD),
            Some(Route::Action(Action::PreviousPane))
        );
        assert_eq!(
            route(
                &b,
                &lb,
                &lb,
                K::BracketLeft,
                CMD | Modifiers::LEFT_ALT | Modifiers::SHIFT
            ),
            None
        );
        assert!(repeats(Action::NarrowLight) && repeats(Action::TiltLightRight));
        assert!(!repeats(Action::ToggleLamp));
        let narrow = LampStep::HalfAngle(Step::Down);
        let wide = LampStep::HalfAngle(Step::Up);
        let mut look = Look::default();
        assert!((look.lamp.bottom.half_angle - BOTTOM_DEFAULT_HALF_ANGLE).abs() < 1e-6);
        let n = step_lamp(&mut look, narrow);
        let stepped = BOTTOM_DEFAULT_HALF_ANGLE - BOTTOM_ANGLE_STEP;
        assert!((look.lamp.bottom.half_angle - stepped).abs() < 1e-6);
        assert!(n.contains(&format!("half angle {stepped:.0}")), "{n}");
        for _ in 0..40 {
            step_lamp(&mut look, narrow);
        }
        assert!((look.lamp.bottom.half_angle - BOTTOM_HALF_ANGLE_RANGE.0).abs() < 1e-6);
        assert!(step_lamp(&mut look, narrow).contains("minimum"));
        for _ in 0..40 {
            step_lamp(&mut look, wide);
        }
        assert!((look.lamp.bottom.half_angle - BOTTOM_HALF_ANGLE_RANGE.1).abs() < 1e-6);
        assert!(step_lamp(&mut look, wide).contains("maximum"));
        // Tilt: -30..30 in 2 degree steps.
        let right = LampStep::Tilt(Step::Up);
        assert!(step_lamp(&mut look, right).contains("tilt 2"));
        for _ in 0..20 {
            step_lamp(&mut look, right);
        }
        assert!((look.lamp.bottom.tilt - 30.0).abs() < 1e-6);
        for _ in 0..40 {
            step_lamp(&mut look, LampStep::Tilt(Step::Down));
        }
        assert!((look.lamp.bottom.tilt + 30.0).abs() < 1e-6);
        // The fan model keeps its own cone; the notice says the value is the bottom model's.
        let mut fan = Look::default();
        fan.lamp.model = LampModel::Fan;
        assert!(step_lamp(&mut fan, wide).contains("bottom model only"));
        assert!((fan.lamp.half_angle - 56.0).abs() < 1e-6);
    }

    #[test]
    fn a_none_entry_switches_a_fixed_shortcut_off() {
        let k = WKey::Character("r".into());
        let plain = Bindings::default();
        assert_eq!(
            route(&plain, &k, &k, K::KeyR, CMD | Modifiers::LEFT_ALT),
            Some(Route::Fixed(Fixed::SearchRegex))
        );
        let off = Bindings::new(&user(&[("cmd+opt+r", Binding::Unbind)]));
        assert_eq!(
            route(&off, &k, &k, K::KeyR, CMD | Modifiers::LEFT_ALT),
            None
        );
        let notes = shadowed_fixed(&user(&[("cmd+opt+r", Binding::Unbind)]));
        assert!(notes[0].contains("switches off"), "{notes:?}");
    }

    #[test]
    fn the_fixed_chord_list_is_aligned() {
        let text = fixed_chords_text();
        let rows: Vec<&str> = text.lines().skip(2).collect();
        assert_eq!(rows.len(), fixed_chords().len());
        for row in rows {
            // Two spaces, the chord padded to 18, then the description in one column.
            assert!(
                row[..20].ends_with(' ') && row[20..].starts_with(char::is_alphabetic),
                "{row:?}"
            );
        }
    }
}
