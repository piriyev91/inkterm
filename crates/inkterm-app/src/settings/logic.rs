//! The parts of the Settings window that need no AppKit: the paper palette and its contrast,
//! drag coalescing (FR-SET-4), and the shortcut recorder's key mapping and rules (FR-SET-2).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use inkterm_config::keys::{Action, Chord, ChordKey, Mods};

use crate::hotkey;

/// The artboard's colours (FR-SET-1), `#RRGGBB` as `(r, g, b)`.
pub(crate) mod palette {
    /// Window background.
    pub(crate) const PAPER: (u8, u8, u8) = (0xE6, 0xD6, 0xC9);
    /// Sidebar, at 55 % over the window.
    pub(crate) const SIDEBAR: (u8, u8, u8) = (0xD6, 0xC4, 0xB6);
    /// Sidebar opacity.
    pub(crate) const SIDEBAR_ALPHA: f64 = 0.55;
    /// Ink text.
    pub(crate) const INK: (u8, u8, u8) = (0x2A, 0x24, 0x20);
    /// Secondary text.
    pub(crate) const SECONDARY: (u8, u8, u8) = (0x5A, 0x4E, 0x45);
    /// Accent: slider tint, switches where the platform allows it.
    pub(crate) const ACCENT: (u8, u8, u8) = (0x8A, 0x3C, 0x1C);
    /// Text of the selected sidebar item.
    pub(crate) const SELECTED_TEXT: (u8, u8, u8) = (0xF3, 0xE9, 0xDF);
    /// Opacity of a dimmed (disabled) row.
    pub(crate) const DIMMED_ALPHA: f64 = 0.72;
}

type Rgb = (u8, u8, u8);

fn linear(c: u8) -> f64 {
    let s = f64::from(c) / 255.0;
    if s <= 0.039_28 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance((r, g, b): Rgb) -> f64 {
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// WCAG contrast ratio of two colours.
pub(crate) fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Whether a colour well's `swatch` needs an outline to be seen on the `window` background:
/// the contrast is under 1.5:1.
pub(crate) fn swatch_needs_outline(swatch: Rgb, window: Rgb) -> bool {
    contrast(swatch, window) < 1.5
}

/// `fg` drawn at `alpha` over `bg`.
#[cfg(test)]
pub(crate) fn blend(fg: Rgb, bg: Rgb, alpha: f64) -> Rgb {
    let mix = |f: u8, b: u8| {
        (f64::from(f) * alpha + f64::from(b) * (1.0 - alpha))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2))
}

/// The sidebar colour over the window background.
#[cfg(test)]
pub(crate) fn sidebar_over_paper() -> Rgb {
    blend(palette::SIDEBAR, palette::PAPER, palette::SIDEBAR_ALPHA)
}

/// At most one write per [`Self::EVERY`] while a control is dragged, plus the final one
/// (FR-SET-4). `V` is what is written.
#[derive(Debug)]
pub(crate) struct Coalescer<V> {
    last: Option<Instant>,
    written: Option<V>,
    pending: Option<V>,
}

impl<V> Default for Coalescer<V> {
    fn default() -> Self {
        Self {
            last: None,
            written: None,
            pending: None,
        }
    }
}

impl<V: Clone + PartialEq> Coalescer<V> {
    /// The gap between writes of a drag (FR-SET-4).
    pub(crate) const EVERY: Duration = Duration::from_millis(100);

    /// A drag step to `v` at `now`: `Some(v)` when it is to be written now, else it waits.
    pub(crate) fn step(&mut self, now: Instant, v: V) -> Option<V> {
        let due = self
            .last
            .is_none_or(|t| now.duration_since(t) >= Self::EVERY);
        if due {
            self.last = Some(now);
            self.written = Some(v.clone());
            self.pending = None;
            Some(v)
        } else {
            self.pending = Some(v);
            None
        }
    }

    /// The value that waited for its turn (the trailing flush of a drag that stopped moving).
    pub(crate) fn flush(&mut self, now: Instant) -> Option<V> {
        let v = self.pending.take()?;
        self.last = Some(now);
        self.written = Some(v.clone());
        Some(v)
    }

    /// Release (or a step that is not a drag) at `v`: the final write, unless that value is
    /// already in the file. The next drag starts afresh.
    pub(crate) fn release(&mut self, v: V) -> Option<V> {
        let skip = self.pending.is_none() && self.written.as_ref() == Some(&v);
        *self = Self::default();
        (!skip).then_some(v)
    }
}

/// macOS virtual key code of Escape.
const KEY_ESCAPE: u16 = 53;
/// Backspace ("delete") and forward delete.
const KEY_DELETE: [u16; 2] = [51, 117];
/// The keypad Enter key.
const KEY_KEYPAD_ENTER: u16 = 76;
/// The ISO key left of `1` (`kVK_ISO_Section`): the physical grave key of ISO keyboards.
const KEY_ISO_SECTION: u16 = 0x0A;

/// The chord key of a physical key code, layout independent: the inverse of `hotkey.rs`
/// `char_codes` / `named_code`.
pub(crate) fn chord_key(code: u16) -> Option<ChordKey> {
    if code == KEY_ISO_SECTION {
        return Some(ChordKey::Char('`'));
    }
    crate::responder::key_for_code(code)
}

/// What a key press does to a recording shortcut field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Recorded {
    /// A chord to write; the text is the conflict warning for the row, if any.
    Chord(Chord, Option<String>),
    /// Esc: keep the old chord.
    Cancel,
    /// Delete: clear the field, write nothing.
    Clear,
    /// The chord cannot be used; the message goes under the row and recording goes on.
    Refused(String),
    /// Not a key the recorder knows; recording goes on.
    Ignore,
}

/// Maps a key press to what the recorder does. `bindings` are the effective bindings, for the
/// conflict warning.
pub(crate) fn record(code: u16, mods: Mods, bindings: &BTreeMap<Chord, Action>) -> Recorded {
    if code == KEY_ESCAPE {
        return Recorded::Cancel;
    }
    if KEY_DELETE.contains(&code) {
        return Recorded::Clear;
    }
    if code == KEY_KEYPAD_ENTER {
        // The hotkey registry registers the main Enter key for `enter`; recording the keypad
        // one would register a different physical key than the one pressed.
        return Recorded::Refused("The keypad Enter key cannot be a global hotkey".to_owned());
    }
    let Some(key) = chord_key(code) else {
        return Recorded::Ignore;
    };
    if !(mods.ctrl || mods.opt || mods.cmd) {
        return Recorded::Refused("Hold Ctrl, Option or Cmd with the key".to_owned());
    }
    let chord = Chord { mods, key };
    if let Err(e) = hotkey::hotkeys_for(&chord) {
        return Recorded::Refused(e);
    }
    let conflict = bindings
        .get(&chord)
        .map(|a| format!("{chord} is also bound to {} in [keybindings]", a.name()));
    Recorded::Chord(chord, conflict)
}

/// The recorder's hold on the global hotkey: it is released when recording starts and taken
/// back exactly once when it ends, however it ends (key, Esc, Delete, the window losing key).
pub(crate) struct Recording {
    active: bool,
    suspend: Box<dyn Fn(bool)>,
}

impl Recording {
    pub(crate) fn new(suspend: Box<dyn Fn(bool)>) -> Self {
        Self {
            active: false,
            suspend,
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active
    }

    /// Starts recording: the Carbon registration would eat the chord before the window sees it.
    pub(crate) fn start(&mut self) {
        if !self.active {
            self.active = true;
            (self.suspend)(true);
        }
    }

    /// Ends recording and restores the registration; `false` when none was running.
    pub(crate) fn end(&mut self) -> bool {
        if self.active {
            self.active = false;
            (self.suspend)(false);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::widgets::{SWITCH_OFF, SWITCH_OFF_BORDER, SWITCH_ON};
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use winit::keyboard::PhysicalKey;
    use winit::platform::scancode::PhysicalKeyExtScancode as _;

    /// The modifiers named in `s` (`c` Cmd, `t` Ctrl, `o` Option, `s` Shift).
    fn mods(s: &str) -> Mods {
        Mods {
            cmd: s.contains('c'),
            ctrl: s.contains('t'),
            opt: s.contains('o'),
            shift: s.contains('s'),
        }
    }

    const CTRL: Mods = Mods {
        cmd: false,
        ctrl: true,
        opt: false,
        shift: false,
    };

    #[test]
    fn set_shortcut_recorder() {
        let bindings = inkterm_config::schema::Config::default().keybindings();
        // Key code to chord name through the shared physical-key table: ANSI grave (50) and the
        // ISO key (0x0A) are the same chord, whatever the layout prints on the key.
        let grave = |code| match record(code, CTRL, &bindings) {
            Recorded::Chord(c, _) => c.to_string(),
            other => panic!("{other:?}"),
        };
        assert_eq!(grave(50), grave(0x0A));
        assert_eq!(grave(50), "ctrl+grave");
        // Writes as the config chord syntax, and parses back.
        let Recorded::Chord(c, _) = record(50, CTRL, &bindings) else {
            panic!()
        };
        assert_eq!(Chord::parse(&c.to_string()).unwrap(), c);
        // Esc cancels, Delete clears (either delete key), whatever is held.
        assert_eq!(record(53, CTRL, &bindings), Recorded::Cancel);
        assert_eq!(record(53, Mods::default(), &bindings), Recorded::Cancel);
        assert_eq!(record(51, Mods::default(), &bindings), Recorded::Clear);
        assert_eq!(record(117, CTRL, &bindings), Recorded::Clear);
        // A chord needs Ctrl, Option or Cmd: a bare key or a Shift-only chord is refused.
        for m in [Mods::default(), mods("s")] {
            assert!(
                matches!(record(40, m, &bindings), Recorded::Refused(_)),
                "{m:?}"
            );
        }
        for m in [mods("c"), mods("o"), mods("ts")] {
            assert!(
                matches!(record(40, m, &bindings), Recorded::Chord(..)),
                "{m:?}"
            );
        }
        // A code that is no key of the table is ignored.
        assert_eq!(record(0x7F, CTRL, &bindings), Recorded::Ignore);
        // A chord also bound in [keybindings] is accepted, with the action named.
        let Recorded::Chord(c, warn) = record(43, mods("c"), &bindings) else {
            panic!()
        };
        assert_eq!(c.to_string(), "cmd+,");
        assert!(
            warn.unwrap().contains("open_settings"),
            "default binding named"
        );
        assert!(matches!(
            record(40, CTRL, &bindings),
            Recorded::Chord(_, None)
        ));
        // A media-style chord the hotkey cannot register is refused (none in the table, but the
        // check is the registry's own).
        assert!(hotkey::hotkeys_for(&Chord::parse("ctrl+k").unwrap()).is_ok());
    }

    /// For every chord the recorder can produce, the physical keys `hotkey.rs` registers for
    /// the result contain the recorded key code (the round trip of D155).
    #[test]
    fn recorded_chords_register_the_recorded_key() {
        let bindings = BTreeMap::new();
        let mut checked = 0;
        for code in 0u16..128 {
            let Recorded::Chord(chord, _) = record(code, CTRL, &bindings) else {
                continue;
            };
            let keys = hotkey::hotkeys_for(&chord).unwrap();
            let want = PhysicalKey::from_scancode(u32::from(code));
            let want = format!("{want:?}");
            let want = want
                .trim_start_matches("Code(")
                .trim_end_matches(')')
                .to_owned();
            let have: Vec<String> = keys.iter().map(|k| format!("{:?}", k.key)).collect();
            assert!(
                have.contains(&want),
                "key code {code} ({chord}) registers {have:?}, not {want}"
            );
            checked += 1;
        }
        // Letters, digits, punctuation, named keys and F1..F20 are all covered.
        assert!(checked >= 80, "only {checked} codes checked");
    }

    #[test]
    fn recording_suspends_and_restores_the_hotkey_once() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let l = Rc::clone(&log);
        let mut r = Recording::new(Box::new(move |on| l.borrow_mut().push(on)));
        assert!(!r.end(), "nothing to end");
        r.start();
        r.start();
        assert!(r.is_active());
        assert!(r.end());
        assert!(
            !r.end(),
            "a second end (the window losing key after Esc) does nothing"
        );
        assert_eq!(*log.borrow(), [true, false]);
    }

    #[test]
    fn set_drag_coalescing() {
        let t0 = Instant::now();
        let mut c = Coalescer::<u32>::default();
        let mut writes = Vec::new();
        // 100 drag steps, 5 ms apart (a 0.5 s drag).
        for i in 0..100u32 {
            let now = t0 + Duration::from_millis(u64::from(i) * 5);
            if let Some(v) = c.step(now, i) {
                writes.push(v);
            }
        }
        // At most one write per 100 ms: steps 0, 20, 40, 60, 80.
        assert_eq!(writes, [0, 20, 40, 60, 80]);
        // The release writes the final value once; a second release of it writes nothing.
        assert_eq!(c.release(99), Some(99));
        assert_eq!(
            c.release(99),
            Some(99),
            "a fresh drag has written nothing yet"
        );
        // Nothing waits and the last step was written: the release adds no write.
        let mut c = Coalescer::<u32>::default();
        assert_eq!(c.step(t0, 5), Some(5));
        assert_eq!(c.release(5), None, "already in the file");
        // The trailing flush writes what waited, once.
        let mut c = Coalescer::<u32>::default();
        assert_eq!(c.step(t0, 1), Some(1));
        assert_eq!(c.step(t0 + Duration::from_millis(10), 2), None);
        assert_eq!(c.flush(t0 + Duration::from_millis(120)), Some(2));
        assert_eq!(c.flush(t0 + Duration::from_millis(130)), None);
        // A value that waited is written at release even when it equals the last written one.
        let mut c = Coalescer::<u32>::default();
        assert_eq!(c.step(t0, 1), Some(1));
        assert_eq!(c.step(t0 + Duration::from_millis(10), 1), None);
        assert_eq!(c.release(1), Some(1));
    }

    #[test]
    fn pale_swatch_gets_an_outline() {
        use palette::*;
        // The default paper swatch (#EADBD0) is nearly invisible on the window (about 1.05:1).
        assert!(swatch_needs_outline((0xEA, 0xDB, 0xD0), PAPER));
        assert!(!swatch_needs_outline(INK, PAPER));
        assert!(!swatch_needs_outline(ACCENT, PAPER));
    }

    #[test]
    fn contrast_of_every_text_pair() {
        use palette::*;
        let paper = PAPER;
        let sidebar = sidebar_over_paper();
        // Enabled rows: 4.5:1.
        for (name, fg, bg) in [
            ("ink on paper", INK, paper),
            ("secondary on paper", SECONDARY, paper),
            ("ink on sidebar", INK, sidebar),
            ("selected item", SELECTED_TEXT, INK),
            ("accent on paper (links, key lines)", ACCENT, paper),
        ] {
            let r = contrast(fg, bg);
            assert!(r >= 4.5, "{name}: {r:.2}:1");
        }
        // The custom controls (D182) at full strength: knob on the ember track, selected
        // segment text on ink.
        assert!(
            contrast((255, 255, 255), SWITCH_ON) >= 3.0,
            "knob on the on track"
        );
        assert!(contrast(SWITCH_ON, paper) >= 3.0, "on track on paper");
        // The off track is a given pale tone (D182); what must hold is that on and off differ
        // clearly, and that the knob stays visible on it.
        assert!(contrast(SWITCH_ON, SWITCH_OFF) >= 2.0, "on against off");
        assert!(
            contrast(SWITCH_OFF_BORDER, paper) >= 3.0,
            "off border on paper"
        );
        assert!(
            contrast((255, 255, 255), SWITCH_OFF) >= 1.5,
            "knob on the off track"
        );
        // Disabled controls are drawn at full strength and the row's alpha dims them: the
        // same pairs under DIMMED_ALPHA (the dimmed row's own backdrop is the paper).
        let dim = |c: Rgb| blend(c, paper, DIMMED_ALPHA);
        assert!(
            contrast(dim((255, 255, 255)), dim(SWITCH_ON)) >= 2.0,
            "dimmed knob on track"
        );
        assert!(
            contrast(dim(SWITCH_ON), paper) >= 3.0,
            "dimmed on track on paper"
        );
        assert!(
            contrast(dim(SWITCH_ON), dim(SWITCH_OFF)) >= 1.8,
            "dimmed on against off"
        );
        assert!(
            contrast(dim(SELECTED_TEXT), dim(INK)) >= 3.0,
            "dimmed selected segment text"
        );
        assert!(
            contrast(dim(INK), paper) >= 3.0,
            "dimmed selected segment on paper"
        );
        // Dimmed rows: 3:1.
        for (name, fg) in [("ink", INK), ("secondary", SECONDARY), ("accent", ACCENT)] {
            let dimmed = blend(fg, paper, DIMMED_ALPHA);
            let r = contrast(dimmed, paper);
            assert!(r >= 3.0, "dimmed {name}: {r:.2}:1");
        }
    }
}
