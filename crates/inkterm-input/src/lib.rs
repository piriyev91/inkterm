//! Key and mouse encoders: legacy xterm, modifyOtherKeys and kitty protocol (SPEC 4.3).
//!
//! Pure, no windowing types: the application layer converts platform events into [`KeyEvent`]
//! and [`MouseEvent`] and writes the returned bytes to the PTY.
//!
//! - [`encode_key`] dispatches on the terminal's [`KeyboardProtocol`]; M1 implements the legacy
//!   xterm encoder ([`LegacyEncoder`]), M3 adds modifyOtherKeys and kitty.
//! - [`encode_mouse`] reports mouse events for modes 9/1000/1002/1003 in the default, UTF-8,
//!   SGR and SGR-Pixels encodings; [`wheel_action`] and [`alt_screen_wheel_arrows`] implement the
//!   alternate-screen wheel fallback.
#![forbid(unsafe_code)]

mod key;
mod legacy;
mod mouse;
mod protocol;

pub use key::{Key, KeyEvent, KeyEventKind, KeypadKey, Modifiers, NamedKey, OptionAsMeta};
pub use legacy::{LegacyEncoder, ctrl_byte};
pub use mouse::{
    ALT_SCREEN_ARROWS_PER_NOTCH, MAX_WHEEL_NOTCHES, MouseButton, MouseEncoding, MouseEvent,
    MouseEventKind, MouseMode, MousePosition, WheelAction, WheelDirection, alt_screen_wheel_arrows,
    encode_mouse, wheel_action,
};
pub use protocol::{
    KeyEncoder, KeyModes, KeyboardProtocol, KittyFlags, ModifyOtherKeysLevel, encode_key,
    encoder_for,
};

/// Crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
