//! Lamp carry (SPEC 3.3 "Carry", 3.3.1, Q15): the gesture and routing state machine, free of
//! window state so T-LAMP tests it headless.
//!
//! - **Grab:** mouse-down with Option (either key) on the lit area, never with Cmd or Ctrl,
//!   then mouse-up within 4 pt. Without a mouse mode Option or Shift+Option carry; with a
//!   mouse mode only Shift+Option (plain Option+click goes to the application, 3.3.1 b).
//!   Movement past 4 pt turns the gesture into a rectangular selection (3.3.1 a).
//! - **Held:** mouse events are never forwarded; local gestures work as without a mouse mode.
//! - **Release:** a key delivered to the PTY or IME (delivered), paste, Esc (consumed); never
//!   a modifier-only key; Cmd shortcuts only those of 3.3.1 (e). "Ends immediately" events
//!   (focus loss, lamp off, plain mode, Cmd+F, pane change, occlusion) end it too.

/// Drag threshold in points (SPEC 3.3).
pub const DRAG_THRESHOLD_PT: f32 = 4.0;

/// Carry state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CarryState {
    /// The lamp follows the text cursor.
    Idle,
    /// Option+mouse-down seen; decided on mouse-up or when the pointer moves past 4 pt.
    Pending {
        /// Mouse-down position (points).
        start: [f32; 2],
        /// The lamp was already held (a repeated grab is a no-op).
        held: bool,
        /// Mouse-up here grabs (lit area, carry enabled, carry modifiers).
        can_grab: bool,
    },
    /// Option+drag past the threshold: a local rectangular selection.
    Rect {
        /// The lamp was held when the drag started (it stays held).
        held: bool,
    },
    /// The lamp is carried.
    Held,
}

/// Modifiers and context of a left mouse-down.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent modifier keys and switches of one mouse event"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PressCtx {
    /// A mouse reporting mode is active (FR-IN-5).
    pub mouse_mode: bool,
    /// Shift held.
    pub shift: bool,
    /// Option (either) held.
    pub alt: bool,
    /// Control held.
    pub ctrl: bool,
    /// Command held.
    pub cmd: bool,
    /// The pointer is on the lit area of the focused sheet (dark-ink cells).
    pub on_lit: bool,
    /// Carry is possible (lamp on, not plain, `lamp.carry`, modifier not `none`).
    pub enabled: bool,
}

/// Where a left mouse-down goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressRoute {
    /// Reported to the application (mouse mode, no Shift, not carried).
    App,
    /// Local selection (character / word / line by click count).
    Select,
    /// Undecided carry gesture: nothing happens until it moves or is released.
    Pending,
}

/// Effect of a mouse-up or a motion on the carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    /// Nothing changes.
    None,
    /// The lamp is grabbed (state is now Held).
    Grab,
    /// Start a rectangular selection at the press point.
    StartRect,
}

/// A key-down while the lamp may be held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// Shift, Control, Option, Command alone (also when the kitty protocol reports them).
    ModifierOnly,
    /// Escape.
    Esc,
    /// A key Inkterm delivers to the PTY or the IME.
    Delivered,
    /// A Cmd shortcut; `ends` = it ends the carry (Cmd+L, Cmd+Shift+L, Cmd+Shift+P, Cmd+F,
    /// Cmd+V and focus-changing shortcuts, 3.3.1 e).
    Shortcut {
        /// Ends the carry.
        ends: bool,
    },
}

/// What happens to a key-down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyRoute {
    /// The lamp returns.
    pub release: bool,
    /// The key is consumed (not delivered or acted on further).
    pub consume: bool,
}

/// The carry state machine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Carry {
    state: CarryState,
}

impl Default for Carry {
    fn default() -> Self {
        Self {
            state: CarryState::Idle,
        }
    }
}

impl Carry {
    /// Current state.
    #[must_use]
    pub fn state(&self) -> CarryState {
        self.state
    }

    /// The lamp is carried (including during a drag or click while held).
    #[must_use]
    pub fn held(&self) -> bool {
        matches!(
            self.state,
            CarryState::Held
                | CarryState::Pending { held: true, .. }
                | CarryState::Rect { held: true }
        )
    }

    /// Whether the carry modifier gesture applies to a mouse-down in this context.
    fn grab_gesture(ctx: PressCtx) -> bool {
        ctx.alt && !ctx.ctrl && !ctx.cmd && (!ctx.mouse_mode || ctx.shift)
    }

    /// Left mouse-down at `pos` (points).
    pub fn press(&mut self, pos: [f32; 2], ctx: PressCtx) -> PressRoute {
        let held = self.held();
        if held {
            // While held every gesture is local, as without a mouse mode (no Shift needed).
            if ctx.alt && !ctx.ctrl && !ctx.cmd {
                self.state = CarryState::Pending {
                    start: pos,
                    held,
                    can_grab: false,
                };
                return PressRoute::Pending;
            }
            return PressRoute::Select;
        }
        if Self::grab_gesture(ctx) {
            // Decided on mouse-up (grab, if on the lit area and enabled) or by moving past
            // 4 pt (rectangular selection).
            self.state = CarryState::Pending {
                start: pos,
                held: false,
                can_grab: ctx.enabled && ctx.on_lit,
            };
            return PressRoute::Pending;
        }
        if ctx.mouse_mode && !ctx.shift {
            PressRoute::App
        } else {
            PressRoute::Select
        }
    }

    /// Pointer motion with the left button down.
    pub fn drag(&mut self, pos: [f32; 2]) -> Gesture {
        if let CarryState::Pending { start, held, .. } = self.state {
            let d = (pos[0] - start[0]).hypot(pos[1] - start[1]);
            if d > DRAG_THRESHOLD_PT {
                self.state = CarryState::Rect { held };
                return Gesture::StartRect;
            }
        }
        Gesture::None
    }

    /// Left mouse-up. Returns `Grab` when the lamp is picked up now.
    pub fn release(&mut self) -> Gesture {
        match self.state {
            CarryState::Pending { held: true, .. } | CarryState::Rect { held: true } => {
                // A repeated grab gesture is a no-op; a drag was a selection.
                self.state = CarryState::Held;
                Gesture::None
            }
            CarryState::Pending {
                held: false,
                can_grab,
                ..
            } => {
                if can_grab {
                    self.state = CarryState::Held;
                    Gesture::Grab
                } else {
                    // Option+click outside the lit area: no carry, no selection.
                    self.state = CarryState::Idle;
                    Gesture::None
                }
            }
            CarryState::Rect { held: false } => {
                self.state = CarryState::Idle;
                Gesture::None
            }
            CarryState::Held | CarryState::Idle => Gesture::None,
        }
    }

    /// A key-down. Returns the route; a release returns the lamp.
    pub fn key(&mut self, kind: KeyKind) -> KeyRoute {
        if !self.held() {
            return KeyRoute {
                release: false,
                consume: false,
            };
        }
        let (release, consume) = match kind {
            KeyKind::ModifierOnly => (false, false),
            KeyKind::Esc => (true, true),
            KeyKind::Delivered => (true, false),
            KeyKind::Shortcut { ends } => (ends, false),
        };
        if release {
            self.state = CarryState::Idle;
        }
        KeyRoute { release, consume }
    }

    /// IME input: committed text, or the start of marked (pre-edit) text, releases the lamp
    /// like a delivered key (SPEC 3.3 Carry "Release" a); an empty pre-edit (cleared) does
    /// not. Returns `true` if the lamp was held and is released.
    pub fn ime(&mut self, text: &str) -> bool {
        !text.is_empty() && self.end()
    }

    /// Paste into the PTY (Cmd+V, drag-and-drop): returns the lamp. Returns `true` if it was
    /// held.
    pub fn paste(&mut self) -> bool {
        self.end()
    }

    /// "Ends immediately" (focus loss, lamp off, plain mode, Cmd+F, pane change, occlusion,
    /// carry disabled). Returns `true` if the lamp was held.
    pub fn end(&mut self) -> bool {
        let was = self.held();
        self.state = CarryState::Idle;
        was
    }

    /// Whether mouse events go to the application: never while held, during a carry gesture
    /// or while an overlay (search) has the input.
    #[must_use]
    pub fn forwards_mouse(&self, mouse_mode: bool, shift: bool, overlay: bool) -> bool {
        mouse_mode && !shift && !overlay && matches!(self.state, CarryState::Idle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> PressCtx {
        PressCtx {
            on_lit: true,
            enabled: true,
            ..PressCtx::default()
        }
    }

    fn opt() -> PressCtx {
        PressCtx { alt: true, ..ctx() }
    }

    #[test]
    fn option_click_on_the_lit_area_grabs() {
        let mut c = Carry::default();
        assert_eq!(c.press([10.0, 10.0], opt()), PressRoute::Pending);
        assert_eq!(c.drag([12.0, 12.0]), Gesture::None, "within 4 pt");
        assert_eq!(c.release(), Gesture::Grab);
        assert!(c.held());
        // Shift+Option without a mouse mode carries identically.
        let mut c = Carry::default();
        c.press(
            [0.0; 2],
            PressCtx {
                shift: true,
                ..opt()
            },
        );
        assert_eq!(c.release(), Gesture::Grab);
    }

    #[test]
    fn option_drag_past_4_pt_is_a_rectangle() {
        let mut c = Carry::default();
        c.press([10.0, 10.0], opt());
        assert_eq!(c.drag([14.5, 10.0]), Gesture::StartRect);
        assert_eq!(c.release(), Gesture::None);
        assert!(!c.held());
        // Outside the lit area: Option+drag still selects; Option+click does nothing.
        let off = PressCtx {
            on_lit: false,
            ..opt()
        };
        let mut c = Carry::default();
        assert_eq!(c.press([0.0; 2], off), PressRoute::Pending);
        assert_eq!(c.drag([20.0, 0.0]), Gesture::StartRect);
        c.release();
        assert!(!c.held());
        let mut c = Carry::default();
        c.press([0.0; 2], off);
        assert_eq!(c.release(), Gesture::None);
        assert!(!c.held());
    }

    #[test]
    fn mouse_mode_needs_shift_option_and_ctrl_cmd_win() {
        let mm = PressCtx {
            mouse_mode: true,
            ..opt()
        };
        let mut c = Carry::default();
        assert_eq!(
            c.press([0.0; 2], mm),
            PressRoute::App,
            "Option+click goes to the app"
        );
        assert!(!c.held());
        let mut c = Carry::default();
        assert_eq!(
            c.press([0.0; 2], PressCtx { shift: true, ..mm }),
            PressRoute::Pending
        );
        assert_eq!(c.release(), Gesture::Grab);
        for (ctrl, cmd) in [(true, false), (false, true)] {
            let mut c = Carry::default();
            let r = c.press([0.0; 2], PressCtx { ctrl, cmd, ..opt() });
            assert_eq!(r, PressRoute::Select, "Ctrl / Cmd take precedence");
            assert_eq!(c.release(), Gesture::None);
            assert!(!c.held());
        }
        // Plain mode / lamp off: carry disabled, Option+click is nothing, drag still selects.
        let mut c = Carry::default();
        let dis = PressCtx {
            enabled: false,
            ..opt()
        };
        c.press([0.0; 2], dis);
        assert_eq!(c.release(), Gesture::None);
        assert!(!c.held());
        // No modifier: local selection without a mouse mode, the app with one.
        let mut c = Carry::default();
        assert_eq!(c.press([0.0; 2], ctx()), PressRoute::Select);
        assert_eq!(
            c.press(
                [0.0; 2],
                PressCtx {
                    mouse_mode: true,
                    ..ctx()
                }
            ),
            PressRoute::App
        );
        assert_eq!(
            c.press(
                [0.0; 2],
                PressCtx {
                    mouse_mode: true,
                    shift: true,
                    ..ctx()
                }
            ),
            PressRoute::Select,
            "Shift forces local selection"
        );
    }

    fn held() -> Carry {
        let mut c = Carry::default();
        c.press([0.0; 2], opt());
        c.release();
        assert!(c.held());
        c
    }

    #[test]
    fn while_held_mouse_is_local_and_regrab_is_a_noop() {
        let mut c = held();
        assert!(
            !c.forwards_mouse(true, false, false),
            "nothing is forwarded while held"
        );
        let mm = PressCtx {
            mouse_mode: true,
            ..ctx()
        };
        assert_eq!(c.press([5.0; 2], mm), PressRoute::Select);
        c.release();
        assert!(c.held());
        // Repeated grab: no-op, still held; an Option-drag while held selects a rectangle.
        assert_eq!(c.press([5.0; 2], opt()), PressRoute::Pending);
        assert_eq!(c.release(), Gesture::None);
        assert!(c.held());
        c.press([5.0; 2], opt());
        assert_eq!(c.drag([20.0, 5.0]), Gesture::StartRect);
        c.release();
        assert!(c.held(), "the lamp stays held after a selection");
        let idle = Carry::default();
        assert!(idle.forwards_mouse(true, false, false));
        assert!(!idle.forwards_mouse(true, true, false));
        assert!(!idle.forwards_mouse(false, false, false));
        assert!(
            !idle.forwards_mouse(true, false, true),
            "no mouse reports while the search overlay is open"
        );
    }

    #[test]
    fn keys_release_or_not() {
        let mut c = held();
        assert_eq!(
            c.key(KeyKind::ModifierOnly),
            KeyRoute {
                release: false,
                consume: false
            },
            "lifting Option never drops the lamp"
        );
        assert_eq!(
            c.key(KeyKind::Shortcut { ends: false }),
            KeyRoute {
                release: false,
                consume: false
            },
            "Cmd+C copies with the lamp held"
        );
        assert!(c.held());
        assert_eq!(
            c.key(KeyKind::Delivered),
            KeyRoute {
                release: true,
                consume: false
            }
        );
        assert!(!c.held());
        let mut c = held();
        assert_eq!(
            c.key(KeyKind::Esc),
            KeyRoute {
                release: true,
                consume: true
            },
            "Esc returns the lamp and is consumed"
        );
        let mut c = held();
        assert!(
            c.key(KeyKind::Shortcut { ends: true }).release,
            "Cmd+L / Cmd+F end it"
        );
        let mut c = held();
        assert!(c.paste());
        assert!(!c.held());
        let mut c = held();
        assert!(c.end(), "focus loss, lamp off, plain mode, pane change");
        assert!(!c.end());
        // Keys without a carry are untouched (Esc reaches the application).
        let mut idle = Carry::default();
        assert_eq!(
            idle.key(KeyKind::Esc),
            KeyRoute {
                release: false,
                consume: false
            }
        );
    }

    #[test]
    fn ime_commit_and_marked_text_release() {
        let mut c = held();
        assert!(!c.ime(""), "a cleared pre-edit does not release");
        assert!(c.held());
        assert!(c.ime("\u{3042}"), "start of marked text releases");
        assert!(!c.held());
        let mut c = held();
        assert!(c.ime("\u{4f60}\u{597d}"), "commit releases");
        let mut idle = Carry::default();
        assert!(!idle.ime("a"));
    }
}
