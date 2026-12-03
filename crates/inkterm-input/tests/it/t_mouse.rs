//! T-KEY (SPEC 10), mouse part: every mode x encoding x event x modifier combination, plus the
//! alternate-screen wheel fallback (SPEC FR-IN-5).
//!
//! Expected bytes follow xterm "Control Sequences" (ctlseqs), section "Mouse Tracking":
//! - X10 compatibility (9): `CSI M Cb Cx Cy` on button press only, `Cb` = button, no modifiers.
//! - Normal (1000): press and release; release is button 3 except in SGR; `Cb` adds Shift 4,
//!   Meta 8, Control 16; wheel buttons 4..7 are 64..67 and report presses only; buttons 8..11
//!   are 128..131.
//! - Button-event (1002): plus motion with a held button, `Cb` + 32.
//! - Any-event (1003): plus motion without a button, `Cb` = 3 + 32.
//! - Encodings ("Extended coordinates"): default single bytes `32 + value`, 1-based coordinates
//!   up to 223; UTF-8 (1005) encodes values as UTF-8 characters, coordinates up to 2015;
//!   SGR (1006) `CSI < Cb ; Cx ; Cy M` press / `m` release in decimal; SGR-Pixels (1016) the
//!   same with pixel coordinates.

use inkterm_input::{
    ALT_SCREEN_ARROWS_PER_NOTCH, MAX_WHEEL_NOTCHES, Modifiers, MouseButton, MouseEncoding,
    MouseEvent, MouseEventKind, MouseMode, MousePosition, WheelAction, WheelDirection,
    alt_screen_wheel_arrows, alt_screen_wheel_arrows_per_notch, encode_mouse, wheel_action,
};

const MODES: [MouseMode; 4] = [
    MouseMode::X10,
    MouseMode::Normal,
    MouseMode::ButtonEvent,
    MouseMode::AnyEvent,
];
const ENCODINGS: [MouseEncoding; 4] = [
    MouseEncoding::Default,
    MouseEncoding::Utf8,
    MouseEncoding::Sgr,
    MouseEncoding::SgrPixels,
];
const BUTTONS: [MouseButton; 9] = [
    MouseButton::Left,
    MouseButton::Middle,
    MouseButton::Right,
    MouseButton::WheelUp,
    MouseButton::WheelDown,
    MouseButton::WheelLeft,
    MouseButton::WheelRight,
    MouseButton::Back,
    MouseButton::Forward,
];

fn is_wheel(code: u32) -> bool {
    (64..=67).contains(&code)
}

fn all_kinds() -> Vec<MouseEventKind> {
    let mut kinds = vec![MouseEventKind::Motion(None)];
    for b in BUTTONS {
        kinds.push(MouseEventKind::Press(b));
        kinds.push(MouseEventKind::Release(b));
        kinds.push(MouseEventKind::Motion(Some(b)));
    }
    kinds
}

/// ctlseqs button number part of `Cb`.
fn code_of(b: MouseButton) -> u32 {
    match b {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
        MouseButton::WheelLeft => 66,
        MouseButton::WheelRight => 67,
        MouseButton::Back => 128,
        MouseButton::Forward => 129,
    }
}

/// `(Cb, is_release)` per ctlseqs, or `None` if the mode does not report the event.
fn expected_cb(
    kind: MouseEventKind,
    mode: MouseMode,
    sgr: bool,
    m: Modifiers,
) -> Option<(u32, bool)> {
    let (button, release) = match (kind, mode) {
        (MouseEventKind::Press(b), _) => (code_of(b), false),
        (MouseEventKind::Release(_), MouseMode::X10)
        | (MouseEventKind::Motion(_), MouseMode::X10 | MouseMode::Normal) => return None,
        (MouseEventKind::Release(b), _) if is_wheel(code_of(b)) => return None,
        (MouseEventKind::Release(b), _) => (if sgr { code_of(b) } else { 3 }, true),
        (MouseEventKind::Motion(Some(b)), _) if is_wheel(code_of(b)) => return None,
        (MouseEventKind::Motion(Some(b)), _) => (code_of(b) + 32, false),
        (MouseEventKind::Motion(None), MouseMode::AnyEvent) => (35, false),
        (MouseEventKind::Motion(None), _) => return None,
    };
    if mode == MouseMode::X10 {
        return Some((button, release));
    }
    let mods = 4 * u32::from(m.shift()) + 8 * u32::from(m.alt()) + 16 * u32::from(m.ctrl());
    Some((button + mods, release))
}

fn utf8(v: u32) -> Vec<u8> {
    char::from_u32(v).map_or_else(Vec::new, |c| c.to_string().into_bytes())
}

fn expected(
    kind: MouseEventKind,
    mode: MouseMode,
    enc: MouseEncoding,
    m: Modifiers,
    pos: MousePosition,
) -> Option<Vec<u8>> {
    let sgr = matches!(enc, MouseEncoding::Sgr | MouseEncoding::SgrPixels);
    let (cb, release) = expected_cb(kind, mode, sgr, m)?;
    let (cx, cy) = (pos.col + 1, pos.row + 1);
    match enc {
        MouseEncoding::Default => {
            if cx > 223 || cy > 223 {
                return None;
            }
            Some(vec![
                0x1b,
                b'[',
                b'M',
                (32 + cb) as u8,
                (32 + cx) as u8,
                (32 + cy) as u8,
            ])
        }
        MouseEncoding::Utf8 => {
            if cx > 2015 || cy > 2015 {
                return None;
            }
            let mut v = b"\x1b[M".to_vec();
            v.extend(utf8(32 + cb));
            v.extend(utf8(32 + cx));
            v.extend(utf8(32 + cy));
            Some(v)
        }
        MouseEncoding::Sgr => {
            let f = if release { 'm' } else { 'M' };
            Some(format!("\x1b[<{cb};{cx};{cy}{f}").into())
        }
        MouseEncoding::SgrPixels => {
            let f = if release { 'm' } else { 'M' };
            Some(format!("\x1b[<{cb};{};{}{f}", pos.x + 1, pos.y + 1).into())
        }
    }
}

/// Positions around the encoding limits (zero-based cells; pixels follow at 9x18).
fn positions() -> Vec<MousePosition> {
    [
        (0, 0),
        (4, 9),
        (93, 94),
        (94, 95),
        (221, 222),
        (222, 222),
        (223, 0),
        (0, 223),
        (2014, 2014),
        (2015, 3),
        (100_000, 7),
    ]
    .into_iter()
    .map(|(col, row)| MousePosition {
        col,
        row,
        x: col * 9 + 4,
        y: row * 18 + 2,
    })
    .collect()
}

#[test]
fn every_mode_encoding_event_and_modifier() {
    let mut n = 0;
    let mut reported = 0;
    for mode in MODES {
        for enc in ENCODINGS {
            for kind in all_kinds() {
                for bits in 0..=Modifiers::STANDARD.bits() {
                    let m = Modifiers::from_bits_truncate(bits);
                    for position in positions() {
                        let ev = MouseEvent {
                            kind,
                            modifiers: m,
                            position,
                        };
                        let want = expected(kind, mode, enc, m, position);
                        reported += usize::from(want.is_some());
                        assert_eq!(
                            encode_mouse(&ev, mode, enc),
                            want,
                            "{mode:?} {enc:?} {kind:?} {m:?} {position:?}"
                        );
                        n += 1;
                    }
                }
            }
        }
    }
    assert_eq!(n, 4 * 4 * 28 * 32 * 11);
    assert!(reported > n / 4);
}

/// Exact strings written out by hand from ctlseqs.
#[test]
fn literal_buttons_and_releases() {
    let at = |col, row| MousePosition {
        col,
        row,
        x: 15,
        y: 40,
    };
    let ev = |kind, modifiers, position| MouseEvent {
        kind,
        modifiers,
        position,
    };
    let press = MouseEventKind::Press;
    let none = Modifiers::NONE;
    let cases: &[Literal] = &[
        // Left press at column 1, row 1: Cb 0 + 32 = ' ', Cx = Cy = '!'.
        (
            ev(press(MouseButton::Left), none, at(0, 0)),
            MouseMode::Normal,
            MouseEncoding::Default,
            Some(b"\x1b[M !!"),
        ),
        // X10 drops modifiers.
        (
            ev(press(MouseButton::Right), Modifiers::CTRL, at(2, 3)),
            MouseMode::X10,
            MouseEncoding::Default,
            Some(b"\x1b[M\"#$"),
        ),
        (
            ev(press(MouseButton::Right), Modifiers::CTRL, at(2, 3)),
            MouseMode::Normal,
            MouseEncoding::Default,
            Some(b"\x1b[M2#$"),
        ),
        // Release is button 3 ('#') in the default encoding.
        (
            ev(
                MouseEventKind::Release(MouseButton::Left),
                Modifiers::SHIFT,
                at(0, 0),
            ),
            MouseMode::Normal,
            MouseEncoding::Default,
            Some(b"\x1b[M'!!"),
        ),
    ];
    check_literals(cases);
}

#[test]
fn literal_wheel_motion_and_limits() {
    let at = |col, row| MousePosition {
        col,
        row,
        x: 15,
        y: 40,
    };
    let ev = |kind, modifiers, position| MouseEvent {
        kind,
        modifiers,
        position,
    };
    let press = MouseEventKind::Press;
    let none = Modifiers::NONE;
    let cases: &[Literal] = &[
        // Wheel up = 64 ('`'), Meta adds 8 ('h').
        (
            ev(press(MouseButton::WheelUp), Modifiers::LEFT_ALT, at(0, 0)),
            MouseMode::Normal,
            MouseEncoding::Default,
            Some(b"\x1b[Mh!!"),
        ),
        (
            ev(press(MouseButton::WheelDown), none, at(9, 4)),
            MouseMode::Normal,
            MouseEncoding::Sgr,
            Some(b"\x1b[<65;10;5M"),
        ),
        (
            ev(press(MouseButton::WheelLeft), none, at(0, 0)),
            MouseMode::Normal,
            MouseEncoding::Sgr,
            Some(b"\x1b[<66;1;1M"),
        ),
        (
            ev(press(MouseButton::WheelRight), none, at(0, 0)),
            MouseMode::Normal,
            MouseEncoding::Sgr,
            Some(b"\x1b[<67;1;1M"),
        ),
        (
            ev(press(MouseButton::Back), none, at(0, 0)),
            MouseMode::Normal,
            MouseEncoding::Sgr,
            Some(b"\x1b[<128;1;1M"),
        ),
        // SGR release keeps the button and uses 'm'.
        (
            ev(MouseEventKind::Release(MouseButton::Middle), none, at(0, 0)),
            MouseMode::Normal,
            MouseEncoding::Sgr,
            Some(b"\x1b[<1;1;1m"),
        ),
        // Drag with left held: 32.
        (
            ev(
                MouseEventKind::Motion(Some(MouseButton::Left)),
                none,
                at(4, 5),
            ),
            MouseMode::ButtonEvent,
            MouseEncoding::Sgr,
            Some(b"\x1b[<32;5;6M"),
        ),
        (
            ev(MouseEventKind::Motion(None), none, at(4, 5)),
            MouseMode::ButtonEvent,
            MouseEncoding::Sgr,
            None,
        ),
        // Bare motion: 35.
        (
            ev(MouseEventKind::Motion(None), Modifiers::CTRL, at(4, 5)),
            MouseMode::AnyEvent,
            MouseEncoding::Sgr,
            Some(b"\x1b[<51;5;6M"),
        ),
        // SGR-Pixels reports pixels.
        (
            ev(press(MouseButton::Left), none, at(1, 2)),
            MouseMode::Normal,
            MouseEncoding::SgrPixels,
            Some(b"\x1b[<0;16;41M"),
        ),
    ];
    check_literals(cases);
}

#[test]
fn literal_coordinate_limits() {
    let at = |col, row| MousePosition {
        col,
        row,
        x: 15,
        y: 40,
    };
    let ev = |kind, modifiers, position| MouseEvent {
        kind,
        modifiers,
        position,
    };
    let press = MouseEventKind::Press;
    let none = Modifiers::NONE;
    let cases: &[Literal] = &[
        // Default limit: column 223 is the last one, 224 cannot be encoded.
        (
            ev(press(MouseButton::Left), none, at(222, 0)),
            MouseMode::Normal,
            MouseEncoding::Default,
            Some(b"\x1b[M \xff!"),
        ),
        (
            ev(press(MouseButton::Left), none, at(223, 0)),
            MouseMode::Normal,
            MouseEncoding::Default,
            None,
        ),
        // UTF-8: column 201 -> 233 -> U+00E9 -> C3 A9.
        (
            ev(press(MouseButton::Left), none, at(200, 0)),
            MouseMode::Normal,
            MouseEncoding::Utf8,
            Some(b"\x1b[M \xc3\xa9!"),
        ),
        (
            ev(press(MouseButton::Left), none, at(1000, 0)),
            MouseMode::Normal,
            MouseEncoding::Sgr,
            Some(b"\x1b[<0;1001;1M"),
        ),
    ];
    check_literals(cases);
}

type Literal = (MouseEvent, MouseMode, MouseEncoding, Option<&'static [u8]>);

fn check_literals(cases: &[Literal]) {
    for (event, mode, enc, want) in cases {
        assert_eq!(
            encode_mouse(event, *mode, *enc).as_deref(),
            *want,
            "{event:?} {mode:?} {enc:?}"
        );
    }
}

#[test]
fn wheel_routing() {
    let modes = [
        None,
        Some(MouseMode::X10),
        Some(MouseMode::Normal),
        Some(MouseMode::ButtonEvent),
        Some(MouseMode::AnyEvent),
    ];
    for mode in modes {
        for alt_screen in [false, true] {
            for arrows in [false, true] {
                let want = match (mode, alt_screen && arrows) {
                    (Some(_), _) => WheelAction::Report,
                    (None, true) => WheelAction::Arrows,
                    (None, false) => WheelAction::Scrollback,
                };
                assert_eq!(wheel_action(mode, alt_screen, arrows), want);
            }
        }
    }
}

#[test]
fn alt_screen_wheel_arrows_per_notch_uses_the_given_count() {
    // scroll.multiplier 1, 3 and 5 (A-005): the count per notch, the notch cap unchanged.
    for per_notch in [1_u32, 3, 5] {
        assert_eq!(
            alt_screen_wheel_arrows_per_notch(WheelDirection::Up, 2, per_notch, false),
            b"\x1b[A".repeat(2 * per_notch as usize)
        );
        assert_eq!(
            alt_screen_wheel_arrows_per_notch(WheelDirection::Down, u32::MAX, per_notch, true),
            b"\x1bOB".repeat((MAX_WHEEL_NOTCHES * per_notch) as usize)
        );
    }
    // The fixed-count function is the per-notch one with the default count.
    assert_eq!(
        alt_screen_wheel_arrows(WheelDirection::Left, 4, false),
        alt_screen_wheel_arrows_per_notch(
            WheelDirection::Left,
            4,
            ALT_SCREEN_ARROWS_PER_NOTCH,
            false
        )
    );
}

#[test]
fn alt_screen_wheel_sends_three_arrows_per_notch() {
    assert_eq!(ALT_SCREEN_ARROWS_PER_NOTCH, 3);
    let dirs = [
        (WheelDirection::Up, b'A'),
        (WheelDirection::Down, b'B'),
        (WheelDirection::Right, b'C'),
        (WheelDirection::Left, b'D'),
    ];
    for (dir, f) in dirs {
        for app_cursor in [false, true] {
            // DECCKM selects SS3 (ctlseqs "PC-Style Function Keys", cursor keys).
            let one: &[u8] = &[0x1b, if app_cursor { b'O' } else { b'[' }, f];
            for notches in [
                0,
                1,
                2,
                7,
                MAX_WHEEL_NOTCHES,
                MAX_WHEEL_NOTCHES + 1,
                u32::MAX,
            ] {
                let count = notches.min(MAX_WHEEL_NOTCHES) * 3;
                assert_eq!(
                    alt_screen_wheel_arrows(dir, notches, app_cursor),
                    one.repeat(count as usize)
                );
            }
        }
    }
    assert_eq!(
        alt_screen_wheel_arrows(WheelDirection::Up, 1, false),
        b"\x1b[A\x1b[A\x1b[A"
    );
    assert_eq!(
        alt_screen_wheel_arrows(WheelDirection::Down, 1, true),
        b"\x1bOB\x1bOB\x1bOB"
    );
}
