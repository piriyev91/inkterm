//! Keyboard protocol selection: which encoder handles a key event (SPEC FR-IN-1).
//!
//! The terminal mode state picks the protocol; [`encode_key`] dispatches on it through
//! [`encoder_for`]: legacy xterm ([`LegacyEncoder`]), xterm modifyOtherKeys levels 1 and 2
//! ([`ModifyOtherKeysEncoder`]) and the kitty keyboard protocol ([`KittyEncoder`]; kitty with no
//! flag set is defined to be legacy encoding). Application shortcuts are consumed before any
//! encoder runs (SPEC 6).

use std::ops::{BitOr, BitOrAssign};

use crate::key::{KeyEvent, OptionAsMeta};
use crate::kitty::KittyEncoder;
use crate::legacy::LegacyEncoder;
use crate::modify_other::ModifyOtherKeysEncoder;

/// modifyOtherKeys level (xterm `CSI > 4 ; Pv m`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModifyOtherKeysLevel {
    /// Level 1: modified keys that have no well-known meaning are reported.
    One,
    /// Level 2: every modified key is reported, including those with a well-known C0 mapping.
    Two,
}

/// Kitty keyboard protocol progressive enhancement flags (bit set, five flags defined).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KittyFlags(u8);

impl KittyFlags {
    /// Disambiguate escape codes.
    pub const DISAMBIGUATE: Self = Self(1);
    /// Report event types (repeat, release).
    pub const REPORT_EVENT_TYPES: Self = Self(1 << 1);
    /// Report alternate keys.
    pub const REPORT_ALTERNATES: Self = Self(1 << 2);
    /// Report all keys as escape codes.
    pub const REPORT_ALL_AS_ESCAPES: Self = Self(1 << 3);
    /// Report associated text.
    pub const REPORT_TEXT: Self = Self(1 << 4);

    /// Builds the set from raw bits; bits above the five defined flags are dropped.
    #[must_use]
    pub const fn from_bits_truncate(bits: u8) -> Self {
        Self(bits & 0b1_1111)
    }

    /// Raw bits.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// True if no flag is set (the protocol then behaves exactly like legacy encoding).
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// True if every flag of `other` is set in `self`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for KittyFlags {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for KittyFlags {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// The active keyboard protocol, from terminal state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum KeyboardProtocol {
    /// Legacy xterm encoding.
    #[default]
    Legacy,
    /// xterm modifyOtherKeys.
    ModifyOtherKeys(ModifyOtherKeysLevel),
    /// Kitty keyboard protocol with the flags on top of the current screen's stack.
    Kitty(KittyFlags),
}

/// Terminal modes that influence key encoding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyModes {
    /// DECCKM (`CSI ? 1 h`): cursor keys send SS3 instead of CSI.
    pub app_cursor: bool,
    /// DECKPAM (`ESC =`): keypad sends SS3 application sequences.
    pub app_keypad: bool,
    /// LNM (`CSI 20 h`): the Return key sends CR LF instead of CR (xterm `input.c`).
    pub line_feed_new_line: bool,
    /// Active keyboard protocol.
    pub protocol: KeyboardProtocol,
}

/// One keyboard protocol encoder.
pub trait KeyEncoder {
    /// Bytes to write to the PTY for `event`, or `None` if the event sends nothing (Command
    /// shortcuts, releases in protocols that do not report them, keys without a sequence).
    fn encode(
        &self,
        event: &KeyEvent,
        modes: &KeyModes,
        option_as_meta: OptionAsMeta,
    ) -> Option<Vec<u8>>;
}

/// The encoder responsible for `protocol`.
#[must_use]
pub fn encoder_for(protocol: KeyboardProtocol) -> &'static dyn KeyEncoder {
    match protocol {
        KeyboardProtocol::ModifyOtherKeys(_) => &ModifyOtherKeysEncoder,
        // Kitty with no flag set is defined to be legacy encoding.
        KeyboardProtocol::Kitty(flags) if !flags.is_empty() => &KittyEncoder,
        KeyboardProtocol::Legacy | KeyboardProtocol::Kitty(_) => &LegacyEncoder,
    }
}

/// Encodes `event` with the encoder selected by `modes.protocol`.
#[must_use]
pub fn encode_key(
    event: &KeyEvent,
    modes: &KeyModes,
    option_as_meta: OptionAsMeta,
) -> Option<Vec<u8>> {
    encoder_for(modes.protocol).encode(event, modes, option_as_meta)
}
