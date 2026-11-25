//! Mouse reporting encoders and wheel routing (SPEC FR-VT-4, FR-IN-5).
//!
//! Reference: xterm "Control Sequences" (ctlseqs), section "Mouse Tracking": X10 compatibility
//! mode (9), normal tracking (1000), button-event tracking (1002), any-event tracking (1003),
//! and the "Extended coordinates" subsection for the UTF-8 (1005), SGR (1006) and SGR-Pixels
//! (1016) encodings.
//!
//! The caller decides whether an event is reported at all (mouse mode active, Shift forces local
//! selection) and suppresses motion events that stay in the same cell (or pixel for SGR-Pixels).

use crate::key::Modifiers;

/// Mouse tracking mode set by the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseMode {
    /// `CSI ? 9 h`: X10 compatibility, button presses only, no modifiers.
    X10,
    /// `CSI ? 1000 h`: presses and releases.
    Normal,
    /// `CSI ? 1002 h`: as normal, plus motion while a button is held.
    ButtonEvent,
    /// `CSI ? 1003 h`: as normal, plus all motion.
    AnyEvent,
}

/// Coordinate encoding set by the application.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MouseEncoding {
    /// `CSI M Cb Cx Cy` with single bytes, coordinates up to 223.
    #[default]
    Default,
    /// `CSI ? 1005 h`: as default, values above 127 UTF-8 encoded, coordinates up to 2015.
    Utf8,
    /// `CSI ? 1006 h`: `CSI < Cb ; Cx ; Cy M|m` in decimal, cell coordinates.
    Sgr,
    /// `CSI ? 1016 h`: as SGR with pixel coordinates.
    SgrPixels,
}

/// A mouse button, including wheel directions and the extra buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// Button 1.
    Left,
    /// Button 2.
    Middle,
    /// Button 3.
    Right,
    /// Wheel up (button 4).
    WheelUp,
    /// Wheel down (button 5).
    WheelDown,
    /// Wheel left (button 6).
    WheelLeft,
    /// Wheel right (button 7).
    WheelRight,
    /// Back (button 8).
    Back,
    /// Forward (button 9).
    Forward,
}

impl MouseButton {
    /// The button part of `Cb`: 0..2 for buttons 1..3, 64 + n for buttons 4..7 and 128 + n for
    /// buttons 8..11 (ctlseqs "Mouse Tracking").
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Left => 0,
            Self::Middle => 1,
            Self::Right => 2,
            Self::WheelUp => 64,
            Self::WheelDown => 65,
            Self::WheelLeft => 66,
            Self::WheelRight => 67,
            Self::Back => 128,
            Self::Forward => 129,
        }
    }

    /// True for the four wheel directions, which only ever produce presses.
    #[must_use]
    pub const fn is_wheel(self) -> bool {
        matches!(
            self,
            Self::WheelUp | Self::WheelDown | Self::WheelLeft | Self::WheelRight
        )
    }
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseEventKind {
    /// A button went down (a wheel notch is a press).
    Press(MouseButton),
    /// A button went up.
    Release(MouseButton),
    /// The pointer moved, with the lowest held button if any.
    Motion(Option<MouseButton>),
}

/// Pointer position, zero-based, in cells and in pixels relative to the terminal grid origin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MousePosition {
    /// Cell column.
    pub col: u32,
    /// Cell row.
    pub row: u32,
    /// Pixel x.
    pub x: u32,
    /// Pixel y.
    pub y: u32,
}

/// One mouse event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MouseEvent {
    /// What happened.
    pub kind: MouseEventKind,
    /// Held modifiers; Shift, either Option and Control are reported, Command is not.
    pub modifiers: Modifiers,
    /// Where.
    pub position: MousePosition,
}

/// Modifier bits added to `Cb`: Shift 4, Meta 8, Control 16.
const SHIFT_BIT: u32 = 4;
const META_BIT: u32 = 8;
const CTRL_BIT: u32 = 16;
/// Added to `Cb` for motion events.
const MOTION_BIT: u32 = 32;
/// `Cb` button part of a release (and of motion without a button) in the non-SGR encodings.
const RELEASE_CODE: u32 = 3;
/// Largest one-based coordinate the default encoding can carry (`255 - 32`).
const DEFAULT_MAX: u32 = 223;
/// Largest one-based coordinate the UTF-8 encoding can carry (`2047 - 32`).
const UTF8_MAX: u32 = 2015;

/// Bytes reporting `event` under `mode` and `encoding`, or `None` if the mode does not report
/// this event or the position cannot be encoded.
///
/// Coordinate limits: a position beyond 223 (default) or 2015 (UTF-8) drops the event, as
/// alacritty does. xterm instead clamps it and sends a NUL byte as a past-end marker; that byte
/// confuses applications reading text, so it is not reproduced.
#[must_use]
pub fn encode_mouse(
    event: &MouseEvent,
    mode: MouseMode,
    encoding: MouseEncoding,
) -> Option<Vec<u8>> {
    let sgr = matches!(encoding, MouseEncoding::Sgr | MouseEncoding::SgrPixels);
    let (button, release) = match event.kind {
        MouseEventKind::Press(button) => (button.code(), false),
        MouseEventKind::Release(button) => {
            // Wheels have no release; X10 mode reports presses only.
            if button.is_wheel() || mode == MouseMode::X10 {
                return None;
            }
            (if sgr { button.code() } else { RELEASE_CODE }, true)
        }
        MouseEventKind::Motion(held) => match (mode, held) {
            (MouseMode::X10 | MouseMode::Normal, _) | (MouseMode::ButtonEvent, None) => {
                return None;
            }
            (_, Some(button)) if button.is_wheel() => return None,
            (_, Some(button)) => (button.code() + MOTION_BIT, false),
            (MouseMode::AnyEvent, None) => (RELEASE_CODE + MOTION_BIT, false),
        },
    };
    let cb = if mode == MouseMode::X10 {
        button
    } else {
        let mods = event.modifiers;
        button
            + if mods.shift() { SHIFT_BIT } else { 0 }
            + if mods.alt() { META_BIT } else { 0 }
            + if mods.ctrl() { CTRL_BIT } else { 0 }
    };
    let pos = event.position;
    match encoding {
        MouseEncoding::Default => {
            let col = pos.col.checked_add(1).filter(|v| *v <= DEFAULT_MAX)?;
            let row = pos.row.checked_add(1).filter(|v| *v <= DEFAULT_MAX)?;
            let mut out = b"\x1b[M".to_vec();
            for value in [cb, col, row] {
                out.push(u8::try_from(value + 32).ok()?);
            }
            Some(out)
        }
        MouseEncoding::Utf8 => {
            let col = pos.col.checked_add(1).filter(|v| *v <= UTF8_MAX)?;
            let row = pos.row.checked_add(1).filter(|v| *v <= UTF8_MAX)?;
            let mut out = b"\x1b[M".to_vec();
            for value in [cb, col, row] {
                let c = char::from_u32(value + 32)?;
                let mut buf = [0; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
            Some(out)
        }
        MouseEncoding::Sgr | MouseEncoding::SgrPixels => {
            let (x, y) = if encoding == MouseEncoding::Sgr {
                (pos.col, pos.row)
            } else {
                (pos.x, pos.y)
            };
            let x = x.checked_add(1)?;
            let y = y.checked_add(1)?;
            let final_byte = if release { 'm' } else { 'M' };
            Some(format!("\x1b[<{cb};{x};{y}{final_byte}").into_bytes())
        }
    }
}

/// Wheel direction for the alternate-screen arrow fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WheelDirection {
    /// Towards older content: Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
}

/// Arrow keys sent per wheel notch on the alternate screen without mouse mode (SPEC FR-IN-5).
pub const ALT_SCREEN_ARROWS_PER_NOTCH: u32 = 3;

/// Upper bound on notches handled in one call, so a runaway delta cannot allocate unbounded
/// memory.
pub const MAX_WHEEL_NOTCHES: u32 = 100;

/// What a wheel notch does (SPEC FR-IN-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WheelAction {
    /// A mouse mode is active: report wheel buttons with [`encode_mouse`].
    Report,
    /// Alternate screen without mouse mode and `scroll.alt_screen_arrows`: send
    /// [`alt_screen_wheel_arrows`].
    Arrows,
    /// Scroll the scrollback locally.
    Scrollback,
}

/// Routes a wheel notch from the terminal state and `scroll.alt_screen_arrows`.
#[must_use]
pub fn wheel_action(
    mouse_mode: Option<MouseMode>,
    alt_screen: bool,
    alt_screen_arrows: bool,
) -> WheelAction {
    match mouse_mode {
        Some(_) => WheelAction::Report,
        None if alt_screen && alt_screen_arrows => WheelAction::Arrows,
        None => WheelAction::Scrollback,
    }
}

/// Arrow-key bytes for `notches` wheel notches: [`ALT_SCREEN_ARROWS_PER_NOTCH`] unmodified arrow
/// keys per notch, SS3 form under DECCKM (`app_cursor`) and CSI form otherwise. `notches` is
/// capped at [`MAX_WHEEL_NOTCHES`].
#[must_use]
pub fn alt_screen_wheel_arrows(
    direction: WheelDirection,
    notches: u32,
    app_cursor: bool,
) -> Vec<u8> {
    alt_screen_wheel_arrows_per_notch(direction, notches, ALT_SCREEN_ARROWS_PER_NOTCH, app_cursor)
}

/// Like [`alt_screen_wheel_arrows`], with `per_notch` arrow keys per notch instead of
/// [`ALT_SCREEN_ARROWS_PER_NOTCH`] (`scroll.multiplier`, A-005). The notch cap still applies.
#[must_use]
pub fn alt_screen_wheel_arrows_per_notch(
    direction: WheelDirection,
    notches: u32,
    per_notch: u32,
    app_cursor: bool,
) -> Vec<u8> {
    let final_byte = match direction {
        WheelDirection::Up => b'A',
        WheelDirection::Down => b'B',
        WheelDirection::Right => b'C',
        WheelDirection::Left => b'D',
    };
    let arrow = [0x1b, if app_cursor { b'O' } else { b'[' }, final_byte];
    let count = notches.min(MAX_WHEEL_NOTCHES) * per_notch;
    arrow.repeat(count as usize)
}
