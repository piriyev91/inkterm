//! Input model for keys: the crate's own types, independent of any windowing library.
//!
//! The application layer translates platform events into these types; the encoders turn them
//! into bytes for the PTY.

use std::ops::{BitOr, BitOrAssign};

/// A set of held modifier keys.
///
/// Left and right Option (Alt) are kept apart because `option_as_meta` (SPEC FR-IN-2) decides per
/// side whether Option acts as Meta or composes characters.
///
/// Besides the keys of a Mac keyboard ([`Modifiers::STANDARD`]) the set carries Hyper and Meta
/// (X11-style modifiers, absent on macOS but encodable by the kitty protocol) and the Caps Lock
/// and Num Lock states. Only the kitty encoder reports those four; the legacy, modifyOtherKeys
/// and mouse encoders ignore them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(u16);

impl Modifiers {
    /// No modifier held.
    pub const NONE: Self = Self(0);
    /// Shift.
    pub const SHIFT: Self = Self(1);
    /// Control.
    pub const CTRL: Self = Self(1 << 1);
    /// Left Option (Alt).
    pub const LEFT_ALT: Self = Self(1 << 2);
    /// Right Option (Alt).
    pub const RIGHT_ALT: Self = Self(1 << 3);
    /// Command (Super). Never encoded in legacy mode: such events belong to the application.
    pub const SUPER: Self = Self(1 << 4);
    /// Hyper (kitty protocol only; no macOS key produces it).
    pub const HYPER: Self = Self(1 << 5);
    /// Meta as a separate modifier key (kitty protocol only; no macOS key produces it). Not the
    /// Option-as-Meta of FR-IN-2, which is an Option key ([`Modifiers::meta`]).
    pub const META: Self = Self(1 << 6);
    /// Caps Lock is on (a lock state, not a held key).
    pub const CAPS_LOCK: Self = Self(1 << 7);
    /// Num Lock is on (a lock state, not a held key).
    pub const NUM_LOCK: Self = Self(1 << 8);
    /// The modifier keys of a Mac keyboard: Shift, Control, both Option keys and Command.
    pub const STANDARD: Self = Self(0b1_1111);
    /// Every modifier bit.
    pub const ALL: Self = Self(0b1_1111_1111);

    /// Builds a set from raw bits; unknown bits are dropped.
    #[must_use]
    pub const fn from_bits_truncate(bits: u16) -> Self {
        Self(bits & Self::ALL.0)
    }

    /// Raw bits.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// True if every bit of `other` is set in `self`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// True if any bit of `other` is set in `self`.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// True if no modifier is held.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Shift held.
    #[must_use]
    pub const fn shift(self) -> bool {
        self.contains(Self::SHIFT)
    }

    /// Control held.
    #[must_use]
    pub const fn ctrl(self) -> bool {
        self.contains(Self::CTRL)
    }

    /// Either Option key held.
    #[must_use]
    pub const fn alt(self) -> bool {
        self.intersects(Self(Self::LEFT_ALT.0 | Self::RIGHT_ALT.0))
    }

    /// Command held.
    #[must_use]
    pub const fn super_key(self) -> bool {
        self.contains(Self::SUPER)
    }

    /// Hyper held.
    #[must_use]
    pub const fn hyper(self) -> bool {
        self.contains(Self::HYPER)
    }

    /// The separate Meta modifier key held (not Option-as-Meta, see [`Modifiers::meta`]).
    #[must_use]
    pub const fn meta_key(self) -> bool {
        self.contains(Self::META)
    }

    /// Caps Lock on.
    #[must_use]
    pub const fn caps_lock(self) -> bool {
        self.contains(Self::CAPS_LOCK)
    }

    /// Num Lock on.
    #[must_use]
    pub const fn num_lock(self) -> bool {
        self.contains(Self::NUM_LOCK)
    }

    /// True if an Option key that composes text under `option_as_meta` is held (the platform
    /// layer has then already applied it to the key's text).
    #[must_use]
    pub const fn composing_option(self, option_as_meta: OptionAsMeta) -> bool {
        let left = self.contains(Self::LEFT_ALT);
        let right = self.contains(Self::RIGHT_ALT);
        match option_as_meta {
            OptionAsMeta::None => left || right,
            OptionAsMeta::Left => right,
            OptionAsMeta::Right => left,
            OptionAsMeta::Both => false,
        }
    }

    /// True if an Option key that acts as Meta under `option_as_meta` is held.
    #[must_use]
    pub const fn meta(self, option_as_meta: OptionAsMeta) -> bool {
        let left = self.contains(Self::LEFT_ALT);
        let right = self.contains(Self::RIGHT_ALT);
        match option_as_meta {
            OptionAsMeta::None => false,
            OptionAsMeta::Left => left,
            OptionAsMeta::Right => right,
            OptionAsMeta::Both => left || right,
        }
    }
}

impl BitOr for Modifiers {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for Modifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// Which Option key acts as Meta (SPEC FR-IN-2, config `input.option_as_meta`).
///
/// The Option key that is not Meta composes macOS characters; the platform layer then delivers
/// the composed text and the encoders treat that Option as not held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OptionAsMeta {
    /// Both Option keys compose.
    None,
    /// Left Option is Meta, right composes (default).
    #[default]
    Left,
    /// Right Option is Meta, left composes.
    Right,
    /// Both Option keys are Meta.
    Both,
}

/// Press, auto-repeat or release.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum KeyEventKind {
    /// Key went down.
    #[default]
    Press,
    /// Auto-repeat while held.
    Repeat,
    /// Key went up (only the kitty protocol reports it).
    Release,
}

/// A modifier key reported as a key of its own (kitty "report all keys as escape codes").
///
/// For such an event [`KeyEvent::modifiers`] must already include the effect of the event
/// itself (kitty spec, "Modifiers"): pressing Left Shift carries [`Modifiers::SHIFT`], releasing
/// it clears the bit unless the other Shift key is still held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModifierKey {
    /// Left Shift.
    LeftShift,
    /// Left Control.
    LeftControl,
    /// Left Option.
    LeftAlt,
    /// Left Command.
    LeftSuper,
    /// Left Hyper.
    LeftHyper,
    /// Left Meta.
    LeftMeta,
    /// Right Shift.
    RightShift,
    /// Right Control.
    RightControl,
    /// Right Option.
    RightAlt,
    /// Right Command.
    RightSuper,
    /// Right Hyper.
    RightHyper,
    /// Right Meta.
    RightMeta,
    /// ISO Level 3 Shift (`AltGr`).
    IsoLevel3Shift,
    /// ISO Level 5 Shift.
    IsoLevel5Shift,
}

/// Media and volume keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKey {
    /// Play.
    Play,
    /// Pause.
    Pause,
    /// Play/Pause.
    PlayPause,
    /// Reverse.
    Reverse,
    /// Stop.
    Stop,
    /// Fast forward.
    FastForward,
    /// Rewind.
    Rewind,
    /// Next track.
    TrackNext,
    /// Previous track.
    TrackPrevious,
    /// Record.
    Record,
    /// Volume down.
    LowerVolume,
    /// Volume up.
    RaiseVolume,
    /// Mute.
    MuteVolume,
}

/// Keys that have no text of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NamedKey {
    /// Return.
    Enter,
    /// Tab.
    Tab,
    /// Backspace (macOS "delete").
    Backspace,
    /// Escape.
    Escape,
    /// Up arrow.
    ArrowUp,
    /// Down arrow.
    ArrowDown,
    /// Right arrow.
    ArrowRight,
    /// Left arrow.
    ArrowLeft,
    /// Home.
    Home,
    /// End.
    End,
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
    /// Insert (Help on Apple keyboards).
    Insert,
    /// Forward delete.
    Delete,
    /// Function key F1..=F35. Legacy and modifyOtherKeys encode F1..=F24 (F13..=F24 as
    /// Shift+F1..=F12), kitty F1..=F35; other values are not encoded.
    F(u8),
    /// Menu (context menu key). Legacy `CSI 29 ~` as xterm (`XK_Menu`), kitty `CSI 57363 u`.
    Menu,
    /// Caps Lock key (kitty "report all keys" only).
    CapsLock,
    /// Scroll Lock key (kitty only).
    ScrollLock,
    /// Num Lock key (kitty "report all keys" only).
    NumLock,
    /// Print Screen (kitty only).
    PrintScreen,
    /// Pause (kitty only).
    Pause,
    /// Media and volume keys (kitty only).
    Media(MediaKey),
    /// A modifier key on its own (kitty "report all keys" only).
    Modifier(ModifierKey),
}

/// Keys of the numeric keypad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeypadKey {
    /// Digit 0..=9; other values are not encoded.
    Digit(u8),
    /// Decimal point.
    Decimal,
    /// Separator (comma).
    Separator,
    /// `/`.
    Divide,
    /// `*`.
    Multiply,
    /// `-`.
    Subtract,
    /// `+`.
    Add,
    /// Keypad Enter.
    Enter,
    /// `=`.
    Equal,
}

impl KeypadKey {
    /// The character the key types in numeric (non-application) keypad mode.
    #[must_use]
    pub fn numeric_char(self) -> Option<char> {
        Some(match self {
            Self::Digit(d) if d <= 9 => char::from(b'0' + d),
            Self::Digit(_) => return None,
            Self::Decimal => '.',
            Self::Separator => ',',
            Self::Divide => '/',
            Self::Multiply => '*',
            Self::Subtract => '-',
            Self::Add => '+',
            Self::Enter => '\r',
            Self::Equal => '=',
        })
    }
}

/// A key as the encoders see it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A key without text.
    Named(NamedKey),
    /// A keypad key.
    Keypad(KeypadKey),
    /// A key that produces text.
    Character {
        /// The text the layout produces with Shift and any composing Option applied, but not
        /// Control (winit's logical key). With a Meta Option held the platform layer delivers the
        /// text without Option composition (winit `OptionAsAlt`).
        text: String,
        /// The unshifted base character of the key on the active layout (winit
        /// `key_without_modifiers`), used for Control mapping when `text` has none, as the kitty
        /// key code and for the modifyOtherKeys key class. On a non-Latin layout this is the
        /// layout's character (e.g. Cyrillic), not a Latin letter.
        base: char,
        /// The character of the same physical key on the US/ANSI layout, if the platform layer
        /// knows it (from the key code). Preferred over `base` for Control mapping of non-ASCII
        /// text, so Ctrl+key on a non-Latin layout sends the C0 byte of the physical letter; the
        /// kitty protocol reports it as the "base layout key".
        physical_base: Option<char>,
    },
}

impl Key {
    /// Convenience constructor for a character key.
    #[must_use]
    pub fn character(text: impl Into<String>, base: char) -> Self {
        Self::Character {
            text: text.into(),
            base,
            physical_base: None,
        }
    }

    /// A character key with the US/ANSI letter of its physical key.
    #[must_use]
    pub fn character_with_physical(text: impl Into<String>, base: char, physical: char) -> Self {
        Self::Character {
            text: text.into(),
            base,
            physical_base: Some(physical),
        }
    }
}

/// One key event.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyEvent {
    /// The key.
    pub key: Key,
    /// Held modifiers.
    pub modifiers: Modifiers,
    /// Press, repeat or release.
    pub kind: KeyEventKind,
}

impl KeyEvent {
    /// A press of `key` with `modifiers`.
    #[must_use]
    pub fn press(key: Key, modifiers: Modifiers) -> Self {
        Self {
            key,
            modifiers,
            kind: KeyEventKind::Press,
        }
    }
}
