//! Key and mouse encoders: legacy xterm, modifyOtherKeys and kitty protocol (SPEC 4.3).
//!
//! Pure, no windowing types: the application layer converts platform events into [`KeyEvent`]
//! and [`MouseEvent`] and writes the returned bytes to the PTY.
//!
//! - [`encode_key`] dispatches on the terminal's [`KeyboardProtocol`]: legacy xterm
//!   ([`LegacyEncoder`]), xterm modifyOtherKeys levels 1 and 2 ([`ModifyOtherKeysEncoder`]) and
//!   the kitty keyboard protocol with all five enhancement flags ([`KittyEncoder`]).
//! - [`encode_mouse`] reports mouse events for modes 9/1000/1002/1003 in the default, UTF-8,
//!   SGR and SGR-Pixels encodings; [`wheel_action`] and [`alt_screen_wheel_arrows`] implement the
//!   alternate-screen wheel fallback.
#![forbid(unsafe_code)]

mod key;
mod kitty;
mod legacy;
mod modify_other;
mod mouse;
mod protocol;

pub use key::{
    Key, KeyEvent, KeyEventKind, KeypadKey, MediaKey, ModifierKey, Modifiers, NamedKey,
    OptionAsMeta,
};
pub use kitty::KittyEncoder;
pub use legacy::{LegacyEncoder, ctrl_byte};
pub use modify_other::ModifyOtherKeysEncoder;
pub use mouse::{
    ALT_SCREEN_ARROWS_PER_NOTCH, MAX_WHEEL_NOTCHES, MouseButton, MouseEncoding, MouseEvent,
    MouseEventKind, MouseMode, MousePosition, WheelAction, WheelDirection, alt_screen_wheel_arrows,
    alt_screen_wheel_arrows_per_notch, encode_mouse, wheel_action,
};
pub use protocol::{
    KeyEncoder, KeyModes, KeyboardProtocol, KittyFlags, ModifyOtherKeysLevel, encode_key,
    encoder_for,
};

/// Crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
