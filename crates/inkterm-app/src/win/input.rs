//! Keyboard, mouse and wheel input, the pointer icon and the lamp carry that follows it.

use super::Win;
use crate::carry::{CarryState, Gesture, KeyKind, PressCtx, PressRoute};
use crate::convert;
use crate::keys::{self};
use crate::layout::geom::Axis;
use crate::layout::model::{TabHit, Target};
use crate::layout::space::TabNav;
use crate::layout::tree::PaneId;
use crate::menu_glue::context_click;
use crate::search::{self};
use crate::select::{self};
use crate::shortcuts::Route;
use inkterm_config::keys::Action;
use inkterm_input::{
    MouseButton, MouseEvent, MouseEventKind, MousePosition, WheelAction, WheelDirection,
    alt_screen_wheel_arrows_per_notch, encode_key, encode_mouse, wheel_action,
};
use inkterm_macos::macos;
use inkterm_render::model::ink::STATE_DARK;
use inkterm_render::skin::{LampTarget, Transition};
use inkterm_term::{Scroll, ViewportPoint};
use std::time::Instant;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, KeyEvent, MouseScrollDelta};
use winit::keyboard::{Key as WKey, NamedKey as WNamed};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement as _;
use winit::window::CursorIcon;

/// Hide-while-typing (KEY-5) is always on: there is no config switch for it.
const HIDE_POINTER_WHILE_TYPING: bool = true;

/// The OS pointer, behind a seam so the typing rule is testable without a window server.
trait PointerHider {
    /// Hides the pointer until the mouse moves (window-wide, OS-owned state, D140).
    fn hide_until_moved(&mut self);
}

/// The real pointer: `NSCursor setHiddenUntilMouseMoves:`.
struct OsPointer;

impl PointerHider for OsPointer {
    fn hide_until_moved(&mut self) {
        macos::hide_pointer_until_moved();
    }
}

/// One request per typed keystroke batch, none when the feature is off.
fn hide_pointer_on_typing(enabled: bool, hider: &mut dyn PointerHider) {
    if enabled {
        hider.hide_until_moved();
    }
}

/// Whether a key press in a pane that shows its exit message (FR-PTY-4) closes that pane
/// (D-BF1-1): every key does, except a bare modifier, a Cmd key (it stays a shortcut or a menu
/// key), a key that belongs `elsewhere` (typed into the pane's open search field, or taken by
/// the sidebar while it has the keyboard), and a key `repeat`: a held key closes one pane, never
/// the next ones in a row (D-BF1-4).
#[must_use]
#[allow(
    clippy::fn_params_excessive_bools,
    reason = "four independent facts of one key event, named at the one call site"
)]
pub(crate) fn hold_key_closes(
    modifier_only: bool,
    cmd: bool,
    elsewhere: bool,
    repeat: bool,
) -> bool {
    !modifier_only && !cmd && !elsewhere && !repeat
}

/// What a pointer event does to the capture (D-BF2-4): a press takes the pane under it, a
/// context menu opening and the window resigning key end it. A capture must not outlive either,
/// or the release of a press no pane saw reaches one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptureStep {
    /// A press with the pane under the pointer, when there is one.
    Press(Option<PaneId>),
    /// A context menu opened over the capture.
    Menu,
    /// The window is no longer key.
    ResignKey,
}

/// The pointer capture after `step`: a press keeps the capture it had and takes the pane under
/// it, a context menu and a lost key status drop it (SK-5, D-BF2-4).
#[must_use]
pub(crate) fn capture_after(capture: Option<PaneId>, step: CaptureStep) -> Option<PaneId> {
    match step {
        CaptureStep::Press(under) => capture.or(under),
        CaptureStep::Menu | CaptureStep::ResignKey => None,
    }
}

/// The pane a modifier change updates (SK-6, D-BF2-5): the pane under the pointer when there is
/// one, else the focused pane.
#[must_use]
pub(crate) fn modifier_target(hovered: Option<PaneId>, focused: PaneId) -> PaneId {
    hovered.unwrap_or(focused)
}

impl Win {
    /// The pane under the last cursor position (the capture while a press holds it), `None` when
    /// the pointer is outside the panes.
    #[must_use]
    pub(crate) fn hovered_pane(&self) -> Option<PaneId> {
        self.capture
            .or_else(|| self.model.hit(self.ptr.x, self.ptr.y))
            .filter(|p| self.panes.has(*p))
    }

    /// The pane a modifier change updates (SK-6, D-BF2-5): the hovered one, else the focused one.
    #[must_use]
    pub(crate) fn modifier_target(&self) -> PaneId {
        modifier_target(self.hovered_pane(), self.panes.active_id())
    }

    /// Cmd-hover over links (FR-LNK-1): underline and show the target; nothing opens.
    pub(crate) fn update_link_hover(&mut self, pn: PaneId) {
        let mods = keys::modifiers(self.modifiers);
        // Links work while the lamp is held too (SPEC 3.3 Carry).
        let hover = if mods.super_key() {
            if self.panes.at(pn).pane.links.is_none() {
                self.panes.at_mut(pn).pane.links = Some(
                    self.panes
                        .at(pn)
                        .pane
                        .term
                        .detect_links(&self.panes.at(pn).pane.link_policy),
                );
            }
            let (p, _) = self.pointer_point(pn);
            self.panes.at(pn).pane.links.as_ref().and_then(|ls| {
                ls.iter()
                    .position(|l| search::contains(l.start, l.end, p.row, p.col))
            })
        } else {
            None
        };
        if hover == self.panes.at(pn).pane.hover_link {
            return;
        }
        self.panes.at_mut(pn).pane.hover_link = hover;
        self.panes.at_mut(pn).pane.link_tip = match hover
            .and_then(|i| self.panes.at(pn).pane.links.as_ref().and_then(|l| l.get(i)))
        {
            Some(l) => {
                let target = match &l.target {
                    inkterm_term::LinkTarget::Url(u) => u.clone(),
                    inkterm_term::LinkTarget::File(p) => {
                        format!("reveal in Finder: {}", p.display())
                    }
                };
                Some(format!(" {} ", convert::sanitize_title(&target)))
            }
            None => None,
        };
        self.refresh_marks(pn);
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// Cmd-click on the hovered link: opens it (SEC-4: allowed scheme, `file://` revealed in
    /// Finder, never executed). Returns `true` when a link was under the pointer.
    pub(crate) fn click_link(&mut self, pn: PaneId) -> bool {
        let Some(link) = self
            .panes
            .at(pn)
            .pane
            .hover_link
            .and_then(|i| self.panes.at(pn).pane.links.as_ref().and_then(|l| l.get(i)))
        else {
            return false;
        };
        // SEC-4 at activation: the scheme is checked against the pane's current policy, so a
        // reload that removes a scheme stops links already on screen.
        if let Some(target) =
            inkterm_term::check_link(&link.uri, &self.panes.at(pn).pane.link_policy)
        {
            crate::links::open_link(&target);
        }
        true
    }

    /// I-beam over the text, arrow while an application has the mouse and Shift is up.
    pub(crate) fn update_pointer_icon(&mut self, pn: PaneId) {
        if self.region_icon.is_some() {
            // The pointer is on a divider, the tab bar or the desk.
            return;
        }
        let mods = keys::modifiers(self.modifiers);
        let app_mouse = keys::mouse_mode(&self.panes.at(pn).pane.term.input_modes()).is_some();
        let icon = if self.panes.at(pn).pane.carry.held() {
            // Closed hand while carried (SPEC 3.3 Carry).
            CursorIcon::Grabbing
        } else if self.carry_enabled()
            && mods.alt()
            && !mods.ctrl()
            && !mods.super_key()
            && (!app_mouse || mods.shift())
            && self.pointer_on_lit(pn)
        {
            // Open hand over the lit area while the carry modifier is held.
            CursorIcon::Grab
        } else if app_mouse && !mods.shift() {
            CursorIcon::Default
        } else {
            CursorIcon::Text
        };
        if self.panes.at(pn).pane.mouse.icon != Some(icon) {
            self.panes.at_mut(pn).pane.mouse.icon = Some(icon);
            self.window.set_cursor(icon);
        }
    }

    /// Carry is possible: lamp on (not plain mode, not lamp off), `lamp.carry` on and the
    /// modifier not `none` (SPEC 3.3 Carry "Disabled").
    pub(crate) fn carry_enabled(&self) -> bool {
        self.eff().lamp_on && self.opts_layout.carry
    }

    /// The pointer is on the lit area: a grid cell of the focused sheet whose ink state is
    /// dark (SPEC 3.3 Carry "Lit area"; the whole sheet with the bottom model).
    fn pointer_on_lit(&self, pn: PaneId) -> bool {
        let x = self.panes.at(pn).pane.mouse.pos.x as f32 - self.panes.at(pn).geo.grid_x;
        let y = self.panes.at(pn).pane.mouse.pos.y as f32 - self.panes.at(pn).geo.grid_y;
        if x < 0.0 || y < 0.0 {
            return false;
        }
        let (col, row) = (
            (x / self.panes.at(pn).geo.cell_w) as u32,
            (y / self.panes.at(pn).geo.cell_h) as u32,
        );
        col < self.panes.at(pn).geo.cols
            && row < self.panes.at(pn).geo.rows
            && self.panes.at(pn).skin.map().get(col, row) == STATE_DARK
    }

    /// The carried lamp's target: the pointer (px).
    fn carry_follow(&mut self, pn: PaneId, transition: Transition) {
        let eff = self.eff();
        let (x, y) = (
            self.panes.at(pn).pane.mouse.pos.x as f32,
            self.panes.at(pn).pane.mouse.pos.y as f32,
        );
        let pgeo = self.panes.at(pn).geo;
        self.panes
            .at_mut(pn)
            .skin
            .move_target(&pgeo, &eff, LampTarget::Point { x, y }, transition);
        self.window.request_redraw();
    }

    /// Returns the lamp to the text cursor: always eased (SPEC 3.3 Carry "Return").
    pub(crate) fn return_lamp(&mut self, pn: PaneId) {
        let eff = self.eff();
        let c = self.panes.at(pn).pane.snap.cursor;
        let mut stamp = None;
        if let Some(row) = c.row {
            let col = u32::try_from(c.col)
                .unwrap_or(0)
                .min(self.panes.at(pn).geo.cols.saturating_sub(1));
            let row = u32::try_from(row).unwrap_or(0);
            let pgeo = self.panes.at(pn).geo;
            self.panes.at_mut(pn).skin.move_target(
                &pgeo,
                &eff,
                LampTarget::Cell { col, row },
                Transition::Sweep,
            );
            // The stored state follows the return, so the next frame classifies the cursor
            // against where the lamp now is (D245).
            stamp = Some(crate::pane::lamp_stamp(&self.panes.at(pn).pane.snap, row));
        }
        // The stored state follows the return; a pending reset is moot (also out of view).
        self.panes.at_mut(pn).pane.lamp_returned(stamp);
        self.update_pointer_icon(pn);
        self.window.request_redraw();
    }

    /// Ends a carry without a key ("Ends immediately"): the lamp returns, eased.
    pub(crate) fn end_carry(&mut self, pn: PaneId) {
        if self.panes.at_mut(pn).pane.carry.end() {
            self.return_lamp(pn);
        }
    }

    /// Viewport point and cell side under the pointer, clamped to the grid.
    pub(crate) fn pointer_point(&self, pn: PaneId) -> (ViewportPoint, inkterm_term::Side) {
        let x = (self.panes.at(pn).pane.mouse.pos.x as f32 - self.panes.at(pn).geo.grid_x).max(0.0);
        let y = self.panes.at(pn).pane.mouse.pos.y as f32 - self.panes.at(pn).geo.grid_y;
        let col = ((x / self.panes.at(pn).geo.cell_w) as usize)
            .min(self.panes.at(pn).geo.cols.saturating_sub(1) as usize);
        let row = ((y / self.panes.at(pn).geo.cell_h).floor() as i64)
            .clamp(0, i64::from(self.panes.at(pn).geo.rows) - 1);
        (
            ViewportPoint { row, col },
            select::side(x, self.panes.at(pn).geo.cell_w),
        )
    }

    /// One auto-scroll step while a selection drag is past the top or bottom edge.
    pub(crate) fn autoscroll_step(&mut self) {
        let now = Instant::now();
        if !self.panes.active().pane.mouse.selecting {
            self.panes.active_mut().pane.mouse.autoscroll_at = None;
            return;
        }
        let top = self.panes.active().geo.grid_y;
        let bottom = top + self.panes.active().geo.rows as f32 * self.panes.active().geo.cell_h;
        match select::autoscroll(self.panes.active().pane.mouse.pos.y as f32, top, bottom) {
            Some(n) => {
                self.panes.active().pane.term.scroll(Scroll::Lines(n));
                let (p, side) = self.pointer_point(self.panes.active_id());
                self.panes.active().pane.term.update_selection(p, side);
                self.panes.active_mut().pane.mouse.autoscroll_at =
                    Some(now + select::AUTOSCROLL_EVERY);
                #[cfg(feature = "e2e-hooks")]
                {
                    self.autoscroll_steps += 1;
                }
                self.selection_changed(self.panes.active_id());
            }
            None => self.panes.active_mut().pane.mouse.autoscroll_at = None,
        }
    }

    /// Typing: the cursor is shown at once and stays steady while keys arrive (SPEC 3.8).
    pub(crate) fn typed(&mut self, pn: PaneId) {
        if self.panes.at_mut(pn).pane.blink.activity(Instant::now()) {
            self.set_drawn_cursor(pn);
            self.window.request_redraw();
        }
        // Typing clears the selection (SEL-10) and hides the pointer (KEY-5).
        if self.panes.at(pn).pane.snap.selection.is_some() {
            self.panes.at(pn).pane.term.clear_selection();
            self.selection_changed(pn);
        }
        hide_pointer_on_typing(HIDE_POINTER_WHILE_TYPING, &mut OsPointer);
    }

    pub(crate) fn write(&self, pn: PaneId, bytes: &[u8]) {
        let _ = self.try_write(pn, bytes);
    }

    /// [`Win::write`] that reports a refused write (the PTY queue is full) to the caller.
    pub(crate) fn try_write(
        &self,
        pn: PaneId,
        bytes: &[u8],
    ) -> Result<(), inkterm_term::QueueFull> {
        // Nothing reaches the PTY while the search overlay has the input (keys, paste, drops,
        // Cmd+K, mouse reports).
        if self.panes.at(pn).pane.search.is_some() {
            return Ok(());
        }
        self.host_typed(pn, bytes);
        if pn == self.model.focused() {
            self.wan_input.set(Some(std::time::Instant::now()));
            self.point_typed();
        }
        let queued = self.panes.at(pn).pane.term.write_input(bytes);
        if queued.is_err() {
            tracing::warn!("input queue full; key dropped");
        }
        queued
    }

    /// Key press. Returns `true` only for the Quit shortcut: the app then asks to quit.
    #[allow(
        clippy::too_many_lines,
        reason = "one routing order: consumed releases, carry, search, Cmd shortcuts, PTY"
    )]
    pub(crate) fn key(&mut self, event: &KeyEvent) -> bool {
        let received = self.latency.is_some().then(Instant::now);
        let mods = keys::modifiers(self.modifiers);
        let modifier_only = matches!(
            event.logical_key,
            WKey::Named(WNamed::Shift | WNamed::Control | WNamed::Alt | WNamed::Super)
        );
        if !modifier_only && event.state == winit::event::ElementState::Pressed {
            // Command was a chord (Cmd+C), not a held hint request: no chips until it is
            // pressed again.
            self.chips_key_pressed();
        }
        // Mechanical pack (FR-SND-6): every keyboard event sounds, before any filter below.
        self.sounds.mech_event(
            event.physical_key,
            &event.logical_key,
            event.state,
            event.repeat,
        );
        // A release whose press never reached us (the input method consumed it) is dropped.
        if !modifier_only
            && !super::ime::track_key(
                self.window.id(),
                event.physical_key,
                event.state == ElementState::Pressed,
            )
        {
            return false;
        }
        // The release of a key whose press Inkterm consumed is swallowed too (kitty flag 2
        // must never see a release without its press). The window owns the set, so a focus
        // change between the press and the release does not matter (D-BF2-3).
        if event.state == ElementState::Released && self.consumed.release(event.physical_key) {
            return false;
        }
        // Esc ends a sidebar handle drag without a width change (D-SB-u). Its press is consumed,
        // so its release is swallowed above like any consumed key.
        if event.state == ElementState::Pressed
            && event.logical_key == WKey::Named(WNamed::Escape)
            && self.sidebar_escape()
        {
            self.consumed.press(event.physical_key);
            return false;
        }
        if event.state == ElementState::Pressed {
            // A key press ends the hold of an exited pane: that pane closes, nothing else
            // (FR-PTY-4, D-BF1-1). A window whose last pane this was closes through
            // `close_requested`, like any other close of its last pane.
            if self.panes.active().pane.hold.is_some()
                && hold_key_closes(
                    modifier_only,
                    mods.super_key(),
                    self.panes.active().pane.search.is_some() || self.sidebar_focus_active(),
                    event.repeat,
                )
            {
                if self.host_waits() {
                    // A host pane stays: Enter connects again, Cmd+W closes it (FR-HOST-10).
                    if event.logical_key == WKey::Named(WNamed::Enter) {
                        self.reconnect_host(self.panes.active_id());
                    }
                } else {
                    self.close_held_pane();
                }
                // The key is Inkterm's: its release is swallowed by the window, and never
                // reaches the program of the pane that has the focus now (D-BF1-4, D-BF2-3).
                if !self.close_requested {
                    self.consumed.press(event.physical_key);
                }
                return false;
            }
            // A key the input method did not take while a composition is shown commits it
            // first (the last syllable is kept); Enter only confirms, it sends no CR (FR-IN-3).
            if !modifier_only && self.composing(self.panes.active_id()) {
                let enter = event.logical_key == WKey::Named(WNamed::Enter);
                if self.ime_key(enter) {
                    self.consumed.press(event.physical_key);
                    return false;
                }
            }
            // Keys while the lamp is carried (SPEC 3.3.1 e): a key delivered to the PTY
            // releases it, Esc releases it and is consumed, modifier-only keys never do; Cmd
            // shortcuts are classified below.
            if self.panes.active().pane.carry.held()
                && !mods.super_key()
                && !self.sidebar_focus_active()
            {
                let kind = if modifier_only {
                    KeyKind::ModifierOnly
                } else if event.logical_key == WKey::Named(WNamed::Escape) {
                    KeyKind::Esc
                } else {
                    KeyKind::Delivered
                };
                let route = self.panes.active_mut().pane.carry.key(kind);
                if route.release {
                    self.return_lamp(self.panes.active_id());
                }
                if route.consume {
                    self.consumed.press(event.physical_key);
                    return false;
                }
            }
            // While a game is played the keys are its own: Esc goes back to the
            // terminal, the rest is consumed; Cmd shortcuts work as ever.
            if self.game_has_keys()
                && !mods.super_key()
                && !self.sidebar_focus_active()
                && !modifier_only
            {
                if event.logical_key == WKey::Named(WNamed::Escape) {
                    self.games_leave();
                }
                self.consumed.press(event.physical_key);
                return false;
            }
            if self.search_key(event, mods) {
                self.consumed.press(event.physical_key);
                return false;
            }
            // Sidebar focus mode (FR-SB-11).
            if !modifier_only && self.sidebar_focus_press(event, mods) {
                return false;
            }
            if !modifier_only {
                // Configured bindings (SPEC 6), then the fixed shortcuts. Matched on the
                // layout-independent shortcut character (Latin letter of the key, or its US
                // position on non-Latin layouts and with Option) or the named key.
                let base = event.key_without_modifiers();
                let route =
                    self.bindings
                        .route(&base, &event.logical_key, event.physical_key, mods);
                tracing::debug!(
                    ?route,
                    logical = ?event.logical_key,
                    physical = ?event.physical_key,
                    "shortcut"
                );
                if let Some(route) = route {
                    // The release of a consumed key is Inkterm's too.
                    self.consumed.press(event.physical_key);
                    if route.repeats() || !event.repeat {
                        if self
                            .panes
                            .active_mut()
                            .pane
                            .carry
                            .key(KeyKind::Shortcut {
                                ends: route.ends_carry(),
                            })
                            .release
                        {
                            self.return_lamp(self.panes.active_id());
                        }
                        // The shortcuts that end a carry end a game too.
                        if route.ends_carry() {
                            self.games_leave();
                        }
                        match route {
                            Route::Action(Action::Quit) => return true,
                            Route::Action(Action::QuitEndSessions) => {
                                self.quit_end = true;
                                return true;
                            }
                            Route::Action(action) => self.run_key_action(action),
                            Route::Fixed(fixed) => self.run_fixed(fixed),
                        }
                    }
                    return false;
                }
            }
            if mods.super_key() {
                // Every Cmd key press is Inkterm's (SPEC 6), its release too; a Cmd key
                // without a binding may still be a line-edit key.
                self.consumed.press(event.physical_key);
                self.cmd_named_key(&event.logical_key, mods.shift());
                return false;
            }
        }
        // Cmd keys are Inkterm's even with the kitty protocol active (SPEC 6); nothing goes to
        // the PTY while the search field has the keyboard.
        if mods.super_key()
            || self.panes.active().pane.hold.is_some()
            || self.panes.active().pane.search.is_some()
            || self.sidebar_focus_active()
        {
            return false;
        }
        // A repeat of a key whose press Inkterm consumed is Inkterm's too (D-BF2-3): whatever
        // pane has the focus now, its program never sees a repeat of a key whose press it did
        // not see. Shortcut and sidebar repeats keep their own rule above.
        if event.repeat && self.consumed.repeat(event.physical_key) {
            return false;
        }
        let base = event.key_without_modifiers();
        let Some(key) = keys::map_key(
            &event.logical_key,
            &base,
            event.physical_key,
            event.location,
        ) else {
            return false;
        };
        let modes = self.panes.active().pane.term.input_modes();
        if event.state == ElementState::Pressed
            && self.plain_named_key(&event.logical_key, mods, &modes)
        {
            return false;
        }
        // Modifier keys (kitty "report all keys") carry the state after the event; releases
        // and repeats are encoded too and the encoder drops them unless kitty flag 2 asks.
        let pressed = event.state == ElementState::Pressed;
        let mods = keys::modifiers_after(mods, &key, pressed);
        let ev = keys::key_event(key, mods, event.state, event.repeat);
        if let Some(bytes) = encode_key(&ev, &keys::key_modes(&modes), self.option_as_meta) {
            if pressed && !modifier_only {
                self.typed(self.panes.active_id());
                // User key presses only (never program output); a key a shortcut, the menu or
                // the input method consumed returned above. Key repeat plays too, the engine
                // limits it.
                if let Some(kind) =
                    crate::sound::kind_for_key(&event.logical_key, mods.super_key(), mods.ctrl())
                {
                    self.sounds.key(kind, event.repeat);
                }
            }
            if self.panes.active().pane.snap.display_offset > 0 {
                self.panes.active().pane.term.scroll(Scroll::Bottom);
            }
            self.write(self.panes.active_id(), &bytes);
            if pressed
                && !modifier_only
                && let Some(probe) = &mut self.latency
                && let Some(at) = received
            {
                probe.key(at);
                // The entry stamp on the ns clock: now minus the time since `Win::key` began.
                #[cfg(feature = "e2e-hooks")]
                {
                    let write = super::latency_e2e::now_ns();
                    let held = u64::try_from(at.elapsed().as_nanos()).unwrap_or(0);
                    probe.key_e2e(write.saturating_sub(held), write);
                }
            }
        }
        false
    }

    /// Cmd + named key without a binding (KEY-3): line start / end / kill line, as Ghostty's
    /// macOS defaults, and page scrolling. Returns `true` when handled.
    fn cmd_named_key(&mut self, key: &WKey, shift: bool) -> bool {
        let WKey::Named(named) = key else {
            return false;
        };
        match named {
            WNamed::PageUp => self.panes.active().pane.term.scroll(Scroll::PageUp),
            WNamed::PageDown => self.panes.active().pane.term.scroll(Scroll::PageDown),
            WNamed::ArrowLeft | WNamed::ArrowRight | WNamed::Backspace if !shift => {
                let bytes: &[u8] = match named {
                    WNamed::ArrowLeft => b"\x01",
                    WNamed::ArrowRight => b"\x05",
                    _ => b"\x15",
                };
                self.send_typed(bytes);
            }
            _ => return false,
        }
        self.panes.active_mut().pane.snapshot_due = true;
        self.window.request_redraw();
        true
    }

    /// Non-Cmd keys the app handles itself: Option+Left / Right send `ESC b` / `ESC f` in the
    /// legacy protocol only (KEY-2, Ghostty). Shift+PageUp / Down are the `scroll_page_*`
    /// bindings.
    fn plain_named_key(
        &mut self,
        key: &WKey,
        mods: inkterm_input::Modifiers,
        modes: &inkterm_term::InputModes,
    ) -> bool {
        let WKey::Named(named) = key else {
            return false;
        };
        let only_alt = mods.alt() && !mods.ctrl() && !mods.shift();
        match named {
            WNamed::ArrowLeft if only_alt && modes.kitty_flags == 0 => self.send_typed(b"\x1bb"),
            WNamed::ArrowRight if only_alt && modes.kitty_flags == 0 => self.send_typed(b"\x1bf"),
            _ => return false,
        }
        self.panes.active_mut().pane.snapshot_due = true;
        self.window.request_redraw();
        true
    }

    /// Bytes from a key binding: like a typed key (viewport to the bottom, blink pause).
    fn send_typed(&mut self, bytes: &[u8]) {
        self.typed(self.panes.active_id());
        if self.panes.active().pane.snap.display_offset > 0 {
            self.panes.active().pane.term.scroll(Scroll::Bottom);
        }
        self.write(self.panes.active_id(), bytes);
    }

    fn cell_at(&self, pn: PaneId, pos: PhysicalPosition<f64>) -> (u32, u32, u32, u32) {
        let x = (pos.x as f32 - self.panes.at(pn).geo.grid_x).max(0.0);
        let y = (pos.y as f32 - self.panes.at(pn).geo.grid_y).max(0.0);
        let col = ((x / self.panes.at(pn).geo.cell_w) as u32)
            .min(self.panes.at(pn).geo.cols.saturating_sub(1));
        let row = ((y / self.panes.at(pn).geo.cell_h) as u32)
            .min(self.panes.at(pn).geo.rows.saturating_sub(1));
        (col, row, x as u32, y as u32)
    }

    pub(crate) fn report_mouse(&self, pn: PaneId, kind: MouseEventKind) -> bool {
        let modes = self.panes.at(pn).pane.term.input_modes();
        let Some((mode, enc)) = keys::mouse_mode(&modes) else {
            return false;
        };
        let mods = keys::modifiers(self.modifiers);
        // Shift forces local selection (FR-IN-5); nothing is forwarded while the lamp is
        // carried or during a carry gesture (SPEC 3.3 Carry).
        if !self.panes.at(pn).pane.carry.forwards_mouse(
            true,
            mods.shift(),
            self.panes.at(pn).pane.search.is_some(),
        ) {
            return false;
        }
        let (col, row, x, y) = self.cell_at(pn, self.panes.at(pn).pane.mouse.pos);
        let ev = MouseEvent {
            kind,
            modifiers: mods,
            position: MousePosition { col, row, x, y },
        };
        if let Some(bytes) = encode_mouse(&ev, mode, enc) {
            self.write(pn, &bytes);
        }
        true
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one routing table: application report, carry gesture, link click, selection"
    )]
    fn mouse_button_in(
        &mut self,
        pn: PaneId,
        state: ElementState,
        button: winit::event::MouseButton,
    ) {
        let b = match button {
            winit::event::MouseButton::Left => MouseButton::Left,
            winit::event::MouseButton::Middle => MouseButton::Middle,
            winit::event::MouseButton::Right => MouseButton::Right,
            winit::event::MouseButton::Back => MouseButton::Back,
            winit::event::MouseButton::Forward => MouseButton::Forward,
            winit::event::MouseButton::Other(_) => return,
        };
        let was_held = self.panes.at(pn).pane.mouse.held == Some(b);
        let kind = match state {
            ElementState::Pressed => {
                self.panes.at_mut(pn).pane.mouse.held = Some(b);
                MouseEventKind::Press(b)
            }
            ElementState::Released => {
                if self.panes.at(pn).pane.mouse.held == Some(b) {
                    self.panes.at_mut(pn).pane.mouse.held = None;
                }
                MouseEventKind::Release(b)
            }
        };
        if b != MouseButton::Left {
            // Right-click / Ctrl-click: the context menu unless the application owns the
            // mouse (FR-MENU-3); works while the lamp is carried (SPEC 3.3.1 d).
            if state == ElementState::Pressed
                && context_click(
                    b == MouseButton::Right,
                    keys::modifiers(self.modifiers).ctrl(),
                    keys::modifiers(self.modifiers).super_key(),
                )
                && self.context_menu_wanted(pn)
            {
                // The menu ends the capture: the release after it is not a pane's (SK-5).
                self.capture = capture_after(self.capture, CaptureStep::Menu);
                self.show_context_menu(pn);
                return;
            }
            self.report_mouse(pn, kind);
            return;
        }
        let mods = keys::modifiers(self.modifiers);
        let pos_pt = [
            self.panes.at(pn).pane.mouse.pos.x as f32 / self.panes.at(pn).geo.scale,
            self.panes.at(pn).pane.mouse.pos.y as f32 / self.panes.at(pn).geo.scale,
        ];
        match state {
            ElementState::Pressed => {
                // Ctrl-click is the context menu (FR-MENU-3) whenever it does not belong to
                // the application; checked before the carry gesture (SPEC 3.3.1 d). AppKit
                // delivers it as a left press with Ctrl held.
                if context_click(false, mods.ctrl(), mods.super_key())
                    && self.context_menu_wanted(pn)
                {
                    // The menu ends the capture: the release after it is not a pane's (SK-5).
                    self.capture = capture_after(self.capture, CaptureStep::Menu);
                    self.show_context_menu(pn);
                    return;
                }
                if mods.super_key() && self.click_link(pn) {
                    return;
                }
                let ctx = PressCtx {
                    mouse_mode: keys::mouse_mode(&self.panes.at(pn).pane.term.input_modes())
                        .is_some(),
                    shift: mods.shift(),
                    alt: mods.alt(),
                    ctrl: mods.ctrl(),
                    cmd: mods.super_key(),
                    on_lit: self.pointer_on_lit(pn),
                    enabled: self.carry_enabled(),
                };
                match self.panes.at_mut(pn).pane.carry.press(pos_pt, ctx) {
                    PressRoute::App => {
                        self.report_mouse(pn, kind);
                        return;
                    }
                    PressRoute::Pending => {
                        // Decided on mouse-up (carry) or past 4 pt (rectangular selection).
                        self.panes.at_mut(pn).pane.mouse.rect_start = Some(self.pointer_point(pn));
                        return;
                    }
                    PressRoute::Select => {}
                }
            }
            ElementState::Released => {
                // The release of a click the context menu took (its tracking loop ate the
                // button-up of the menu's own click, and a stray one must not select or copy).
                if !was_held {
                    return;
                }
                let was_rect = matches!(
                    self.panes.at(pn).pane.carry.state(),
                    CarryState::Rect { .. }
                );
                let pending = matches!(
                    self.panes.at(pn).pane.carry.state(),
                    CarryState::Pending { .. }
                );
                match self.panes.at_mut(pn).pane.carry.release() {
                    Gesture::Grab => {
                        // Picked up: the lamp jumps or crossfades to the pointer (40% rule).
                        self.panes.at_mut(pn).pane.mouse.rect_start = None;
                        self.carry_follow(pn, Transition::Auto);
                        self.update_pointer_icon(pn);
                        return;
                    }
                    Gesture::None | Gesture::StartRect if pending => {
                        // An Option+click that did not grab: nothing (no selection, no copy).
                        self.panes.at_mut(pn).pane.mouse.rect_start = None;
                        return;
                    }
                    _ => {}
                }
                if !was_rect && self.report_mouse(pn, kind) {
                    return;
                }
                self.panes.at_mut(pn).pane.mouse.rect_start = None;
            }
        }
        // Local selection (FR-SEL-1): drag = characters, double click = word, triple click
        // = logical line, Shift-click extends.
        match state {
            ElementState::Pressed => {
                let (p, side) = self.pointer_point(pn);
                let cell = (
                    u32::try_from(p.col).unwrap_or(0),
                    u32::try_from(p.row).unwrap_or(0),
                );
                let count = self
                    .panes
                    .at_mut(pn)
                    .pane
                    .mouse
                    .clicks
                    .press(Instant::now(), cell);
                if keys::modifiers(self.modifiers).shift()
                    && self.panes.at(pn).pane.snap.selection.is_some()
                {
                    self.panes.at(pn).pane.term.update_selection(p, side);
                } else {
                    self.panes
                        .at(pn)
                        .pane
                        .term
                        .start_selection(select::kind_for(count), p, side);
                }
                self.panes.at_mut(pn).pane.mouse.selecting = true;
                self.selection_changed(pn);
            }
            ElementState::Released => {
                self.panes.at_mut(pn).pane.mouse.selecting = false;
                self.panes.at_mut(pn).pane.mouse.autoscroll_at = None;
                if self.copy_on_select {
                    // Copy-on-select (owner decision, iTerm2 / WezTerm style).
                    self.copy_selection(pn);
                }
            }
        }
    }

    fn mouse_moved_in(&mut self, pn: PaneId, pos: PhysicalPosition<f64>) {
        self.panes.at_mut(pn).pane.mouse.pos = pos;
        self.update_pointer_icon(pn);
        self.update_link_hover(pn);
        if self.panes.at(pn).pane.carry.held() {
            // The carried lamp follows the pointer (eased; never a crossfade).
            self.carry_follow(pn, Transition::Follow);
        }
        let pgeo = self.panes.at(pn).geo;
        if self.panes.at(pn).pane.mouse.held == Some(MouseButton::Left)
            && self
                .panes
                .at_mut(pn)
                .pane
                .carry
                .drag([pos.x as f32 / pgeo.scale, pos.y as f32 / pgeo.scale])
                == Gesture::StartRect
            && let Some((start, side)) = self.panes.at_mut(pn).pane.mouse.rect_start.take()
        {
            // Option+drag past 4 pt: rectangular selection from the press point (FR-SEL-1).
            self.panes.at(pn).pane.term.start_selection(
                inkterm_term::SelectionKind::Block,
                start,
                side,
            );
            self.panes.at_mut(pn).pane.mouse.selecting = true;
        }
        if self.panes.at(pn).pane.mouse.selecting
            && self.panes.at(pn).pane.mouse.held == Some(MouseButton::Left)
        {
            let (p, side) = self.pointer_point(pn);
            self.panes.at(pn).pane.term.update_selection(p, side);
            let top = self.panes.at(pn).geo.grid_y;
            let bottom = top + self.panes.at(pn).geo.rows as f32 * self.panes.at(pn).geo.cell_h;
            if select::autoscroll(pos.y as f32, top, bottom).is_some()
                && self.panes.at(pn).pane.mouse.autoscroll_at.is_none()
            {
                self.panes.at_mut(pn).pane.mouse.autoscroll_at =
                    Some(Instant::now() + select::AUTOSCROLL_EVERY);
            }
            self.selection_changed(pn);
            return;
        }
        let (col, row, ..) = self.cell_at(pn, pos);
        let pixel_mode = keys::mouse_mode(&self.panes.at(pn).pane.term.input_modes())
            .is_some_and(|(_, e)| e == inkterm_input::MouseEncoding::SgrPixels);
        if (col, row) != self.panes.at(pn).pane.mouse.cell || pixel_mode {
            self.panes.at_mut(pn).pane.mouse.cell = (col, row);
            self.report_mouse(
                pn,
                MouseEventKind::Motion(self.panes.at(pn).pane.mouse.held),
            );
        }
    }

    fn wheel_in(&mut self, pn: PaneId, delta: MouseScrollDelta) {
        // Positive = towards history (wheel away from the user).
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => y * self.opts_layout.scroll_multiplier,
            MouseScrollDelta::PixelDelta(p) => p.y as f32 / self.panes.at(pn).geo.cell_h,
        };
        let modes = self.panes.at(pn).pane.term.input_modes();
        let mouse = keys::mouse_mode(&modes).map(|(m, _)| m);
        let shift = keys::modifiers(self.modifiers).shift();
        // While the lamp is carried the wheel scrolls scrollback only (SPEC 3.3 Carry).
        let held = self.panes.at(pn).pane.carry.held();
        let action = wheel_action(
            mouse.filter(|_| !shift && !held),
            modes.alt_screen && !held,
            self.opts_layout.alt_screen_arrows,
        );
        match action {
            WheelAction::Scrollback => {
                let n = self.panes.at_mut(pn).pane.mouse.wheel.take(lines, 1.0);
                if n != 0 {
                    self.panes.at(pn).pane.term.scroll(Scroll::Lines(n));
                }
            }
            WheelAction::Arrows => {
                let n = self
                    .panes
                    .at_mut(pn)
                    .pane
                    .mouse
                    .wheel
                    .take(lines, self.opts_layout.scroll_multiplier);
                if n != 0 {
                    let dir = if n > 0 {
                        WheelDirection::Up
                    } else {
                        WheelDirection::Down
                    };
                    self.write(
                        pn,
                        &alt_screen_wheel_arrows_per_notch(
                            dir,
                            n.unsigned_abs(),
                            arrows_per_notch(self.opts_layout.scroll_multiplier),
                            modes.app_cursor,
                        ),
                    );
                }
            }
            WheelAction::Report => {
                let n = self
                    .panes
                    .at_mut(pn)
                    .pane
                    .mouse
                    .wheel
                    .take(lines, self.opts_layout.scroll_multiplier);
                let b = if n > 0 {
                    MouseButton::WheelUp
                } else {
                    MouseButton::WheelDown
                };
                for _ in 0..n.unsigned_abs().min(inkterm_input::MAX_WHEEL_NOTCHES) {
                    self.report_mouse(pn, MouseEventKind::Press(b));
                }
            }
        }
    }
}

/// Arrow keys per wheel notch on the alternate screen: `scroll.multiplier` rounded, at least 1
/// (A-005). The default multiplier 3 gives the three arrows of FR-IN-5. Reports stay one per
/// notch whatever the multiplier.
fn arrows_per_notch(multiplier: f32) -> u32 {
    (multiplier.round() as u32).max(1)
}

/// Pointer routing across the panes, dividers and the tab bar of a window (hit test by rect).
impl Win {
    fn pt(&self, p: PhysicalPosition<f64>) -> (f64, f64) {
        let s = f64::from(self.panes.active().geo.scale.max(0.5));
        (p.x / s, p.y / s)
    }

    /// Sets the window pointer shape of a chrome region (`None`: back to the panes').
    pub(super) fn set_region_icon(&mut self, icon: Option<CursorIcon>) {
        if self.region_icon == icon {
            return;
        }
        self.region_icon = icon;
        match icon {
            Some(i) => self.window.set_cursor(i),
            None => {
                // Every pane sets its own shape again on the next move.
                for p in self.all_panes_mut() {
                    p.mouse.icon = None;
                }
            }
        }
    }

    pub(crate) fn mouse_moved(&mut self, pos: PhysicalPosition<f64>) {
        self.ptr = pos;
        // The lamp game takes the pointer while it has the lamp (docs/specs/lamp-game.md).
        if self.drag.is_none() && self.game_moved(pos) {
            return;
        }
        let (x, y) = self.pt(pos);
        if let Some(d) = self.drag.clone() {
            self.change_layout(|t, vp| t.drag(&d, x, y, vp));
            return;
        }
        // The sidebar takes the pointer over its rectangle (FR-SB-5, FR-SB-8).
        if self.capture.is_none()
            && let Some(icon) = self.sidebar_pointer_moved(pos)
        {
            self.set_region_icon(Some(icon));
            return;
        }
        let hover = self.model.tab_hit(pos.x, pos.y).map(|h| match h {
            TabHit::Select(i) | TabHit::Close(i) => i,
        });
        if hover != self.hover_tab {
            self.hover_tab = hover;
            self.force_frame = true;
            self.window.request_redraw();
        }
        if let Some(from) = self.tab_drag
            && super::tabbar::tab_reorder_allowed(
                &mut self.tab_press,
                (pos.x, pos.y),
                f64::from(self.panes.active().geo.scale),
            )
            && let Some(to) = self.tab_at(pos.x, pos.y)
            && to != from
        {
            // The drag follows the tab only when it moved (a refused move keeps the drag on `from`).
            if self.model.reorder_tabs(from, to) {
                self.tab_drag = Some(to);
                self.hover_tab = None;
                self.last_tab_click = None;
                self.relayout_panes();
            }
            return;
        }
        if self.games_hover_at(pos) {
            return;
        }
        let over_overlay = self.capture.is_none()
            && (self.quick_hover(pos) | self.pill_hover(pos) | self.weather_hover_at(pos));
        if over_overlay || self.model.in_tab_bar(pos.x, pos.y) {
            self.set_region_icon(Some(CursorIcon::Default));
            return;
        }
        if self.capture.is_none()
            && let Some(d) = self.model.computed().and_then(|c| c.hit_divider(x, y))
        {
            self.set_region_icon(Some(match d.axis {
                Axis::X => CursorIcon::ColResize,
                Axis::Y => CursorIcon::RowResize,
            }));
            return;
        }
        let target = self.capture.or_else(|| self.model.hit(pos.x, pos.y));
        let Some(target) = target else {
            // Desk between sheets (outside a divider's hit area): an arrow.
            self.set_region_icon(Some(CursorIcon::Default));
            return;
        };
        self.set_region_icon(None);
        if self.hover_pane != Some(target) {
            self.hover_pane = Some(target);
            if let Some(p) = self.pane_mut(target) {
                p.mouse.icon = None;
            }
        }
        if self.panes.has(target) {
            self.panes.at_mut(target).pane.mouse.pos = self.ptr;
            self.mouse_moved_in(target, pos);
        }
    }

    /// Index of the tab cell under a pixel (for tab reordering by drag).
    fn tab_at(&self, x: f64, y: f64) -> Option<usize> {
        self.model.tab_hit(x, y).map(|h| match h {
            TabHit::Select(i) | TabHit::Close(i) => i,
        })
    }

    pub(crate) fn mouse_button(&mut self, state: ElementState, button: winit::event::MouseButton) {
        let pos = self.ptr;
        let (x, y) = self.pt(pos);
        // The lamp game's buttons, and every button over its area while it has the lamp.
        if self.drag.is_none() && self.game_mouse(state, button, pos) {
            return;
        }
        // The Games pill in the title band is its own, not the title bar's (no window drag).
        if state == ElementState::Pressed
            && button == winit::event::MouseButton::Left
            && self.capture.is_none()
            && self.games_press(pos)
        {
            return;
        }
        // A press anywhere outside the sidebar ends its focus mode (FR-SB-11).
        if state == ElementState::Pressed
            && self.sidebar_hit(pos) == inkterm_workspace::Hit::Outside
        {
            self.sidebar_leave_focus(self.panes.active_id());
        }
        // Without a tab bar the title strip is the window's title bar over the sidebar too: the
        // sidebar has no control there, and only its width handle keeps the press (bugfix-1
        // D-BF1-45).
        if state == ElementState::Pressed && self.strip_over_sidebar(pos) {
            if button == winit::event::MouseButton::Left {
                self.band_press(Instant::now());
            }
            self.swallow_release = true;
            return;
        }
        // The sidebar's presses and their releases never reach a pane (FR-SB-8).
        if self.sidebar_pointer_button(state, button, pos) {
            return;
        }
        if state == ElementState::Released {
            self.tab_press = None;
            let was_chrome = self.drag.take().is_some() | self.tab_drag.take().is_some();
            if was_chrome || std::mem::take(&mut self.swallow_release) {
                return;
            }
        } else {
            self.swallow_release = false;
            if self.press_chrome(button, pos, x, y) {
                self.swallow_release = true;
                return;
            }
            // A press on bare desk is dropped, like the wheel.
            if self.capture.is_none() && self.model.target_at(pos.x, pos.y) == Target::Desk {
                self.swallow_release = true;
                return;
            }
            // Click to focus: the press goes on to the pane (selection starts there).
            if let Some(t) = self.model.hit(pos.x, pos.y)
                && t != self.model.focused()
                && self.capture.is_none()
            {
                self.focus_pane(t);
            }
            // A press takes the pane under it unless an earlier press still holds the capture.
            self.capture = capture_after(
                self.capture,
                CaptureStep::Press(self.model.hit(pos.x, pos.y)),
            );
        }
        let target = self
            .capture
            .or_else(|| self.model.hit(pos.x, pos.y))
            .unwrap_or(self.panes.active_id());
        if self.panes.has(target) {
            self.panes.at_mut(target).pane.mouse.pos = self.ptr;
            self.mouse_button_in(target, state, button);
        }
        if state == ElementState::Released {
            self.capture = None;
        }
    }

    /// Whether this window has a title bar now: not the hotkey window, not in full screen.
    fn plain_window(&self) -> bool {
        !self.is_hotkey() && self.window.fullscreen().is_none()
    }

    /// Whether `pos` is in the title strip of a window without a tab bar and over the sidebar,
    /// its width handle left out (bugfix-1 D-BF1-45).
    fn strip_over_sidebar(&self, pos: PhysicalPosition<f64>) -> bool {
        use inkterm_workspace::Hit;
        self.capture.is_none()
            && !matches!(self.sidebar_hit(pos), Hit::Outside | Hit::Handle)
            && super::tabbar::in_title_strip(
                pos.y / self.window.scale_factor(),
                f64::from(inkterm_render::model::geometry::TITLEBAR_PT),
                self.model.tab_bar_visible(),
                self.plain_window(),
            )
    }

    /// A press on the tab bar, the title strip or a divider. Returns `true` when it was consumed.
    fn press_chrome(
        &mut self,
        button: winit::event::MouseButton,
        pos: PhysicalPosition<f64>,
        x: f64,
        y: f64,
    ) -> bool {
        use winit::event::MouseButton as B;
        // The quick bar and the search pill sit over the sheets and take every button; only
        // the left one runs an action.
        if self.capture.is_none() && self.over_overlay(pos) {
            if button == B::Left {
                let _ = self.quick_press(pos) || self.pill_press(pos) || self.weather_press(pos);
            }
            return true;
        }
        if self.model.in_tab_bar(pos.x, pos.y) {
            match (button, self.model.tab_hit(pos.x, pos.y)) {
                (B::Left, Some(TabHit::Select(i))) => {
                    let now = Instant::now();
                    let double = super::tabbar::is_double_click(
                        self.last_tab_click,
                        i,
                        now,
                        inkterm_macos::titlebar::double_click_interval(),
                    );
                    self.last_tab_click = Some((i, now));
                    self.select_tab(TabNav::Index(i));
                    self.tab_drag = Some(i);
                    self.tab_press = Some((pos.x, pos.y));
                    if double {
                        self.begin_tab_rename(i);
                    }
                }
                (B::Left, Some(TabHit::Close(i)))
                | (B::Middle, Some(TabHit::Select(i) | TabHit::Close(i))) => {
                    self.close_tab_at(i);
                }
                // The empty part of the bar is the window's title bar.
                (B::Left, None) if self.plain_window() => self.band_press(Instant::now()),
                _ => {}
            }
            return true;
        }
        // Without a tab bar the title strip is the window's title bar, for every button.
        if self.capture.is_none()
            && super::tabbar::in_title_strip(
                pos.y / self.window.scale_factor(),
                f64::from(inkterm_render::model::geometry::TITLEBAR_PT),
                self.model.tab_bar_visible(),
                self.plain_window(),
            )
        {
            if button == B::Left {
                self.band_press(Instant::now());
            }
            return true;
        }
        if button == B::Left && self.capture.is_none() {
            let vp = self.model.viewport();
            if let Some(d) = self.model.active().begin_drag(x, y, &vp) {
                self.drag = Some(d);
                return true;
            }
        }
        false
    }

    pub(crate) fn wheel(&mut self, delta: MouseScrollDelta) {
        if self.glass.playing() {
            return;
        }
        let pos = self.ptr;
        if self.capture.is_none() && self.sidebar_wheel(delta) {
            return;
        }
        if self.capture.is_none() && self.over_overlay(pos) {
            return;
        }
        let target = self.capture.or_else(|| self.model.hit(pos.x, pos.y));
        // Over a divider or the tab bar nothing scrolls.
        if let Some(t) = target
            && self.panes.has(t)
        {
            self.panes.at_mut(t).pane.mouse.pos = self.ptr;
            self.wheel_in(t, delta);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_screen_arrows_per_notch_follow_the_multiplier() {
        // scroll.multiplier 1, 3 (default: three arrows, as before) and 5 (A-005).
        assert_eq!(arrows_per_notch(1.0), 1);
        assert_eq!(arrows_per_notch(3.0), 3);
        assert_eq!(arrows_per_notch(5.0), 5);
        // Below 1 never sends zero arrows.
        assert_eq!(arrows_per_notch(0.0), 1);
        for (multiplier, arrows) in [(1.0_f32, 1_usize), (3.0, 3), (5.0, 5)] {
            let bytes = alt_screen_wheel_arrows_per_notch(
                WheelDirection::Up,
                2,
                arrows_per_notch(multiplier),
                false,
            );
            // Two notches, three bytes per arrow key.
            assert_eq!(bytes.len(), 2 * arrows * 3, "multiplier {multiplier}");
        }
    }

    #[derive(Default)]
    struct Spy(u32);

    impl PointerHider for Spy {
        fn hide_until_moved(&mut self) {
            self.0 += 1;
        }
    }

    #[test]
    fn typing_requests_hide_until_moved_once_per_batch_when_enabled() {
        let mut spy = Spy::default();
        hide_pointer_on_typing(true, &mut spy);
        assert_eq!(spy.0, 1);
        hide_pointer_on_typing(true, &mut spy);
        assert_eq!(spy.0, 2);
    }

    #[test]
    fn typing_never_hides_the_pointer_when_disabled() {
        let mut spy = Spy::default();
        hide_pointer_on_typing(false, &mut spy);
        assert_eq!(spy.0, 0);
    }

    #[test]
    fn a_context_menu_and_a_lost_key_status_end_the_pointer_capture() {
        let a = PaneId(1);
        // A press takes the pane under it, and an earlier capture keeps the pointer (SK-5).
        assert_eq!(
            capture_after(None, CaptureStep::Press(Some(a))),
            Some(a),
            "a press captures its pane"
        );
        assert_eq!(
            capture_after(Some(a), CaptureStep::Press(Some(PaneId(2)))),
            Some(a),
            "a drag keeps its capture"
        );
        assert_eq!(capture_after(None, CaptureStep::Press(None)), None);
        // A context menu opened over a capture ends it: the release after the menu is not the
        // captured pane's.
        assert_eq!(capture_after(Some(a), CaptureStep::Menu), None);
        // The window resigning key ends it too, so no capture outlives the key status.
        assert_eq!(capture_after(Some(a), CaptureStep::ResignKey), None);
    }

    #[test]
    fn a_modifier_change_updates_the_hovered_pane_not_the_focused_one() {
        let (a, b) = (PaneId(1), PaneId(2));
        // SK-6: the pointer is over A while B has the keys.
        assert_eq!(modifier_target(Some(a), b), a);
        // Outside the panes (the tab bar, the desk, another window) the focused pane is updated.
        assert_eq!(modifier_target(None, b), b);
    }

    #[test]
    fn a_key_closes_an_exited_pane_unless_it_belongs_elsewhere() {
        // D-BF1-1: (modifier only, Cmd, belongs elsewhere: search field or sidebar).
        assert!(hold_key_closes(false, false, false, false));
        assert!(!hold_key_closes(true, false, false, false), "a modifier");
        assert!(!hold_key_closes(false, true, false, false), "a Cmd key");
        assert!(!hold_key_closes(false, false, true, false), "elsewhere");
        // D-BF1-4: a held key closes one pane, not the next ones.
        assert!(!hold_key_closes(false, false, false, true), "a key repeat");
    }

    #[test]
    fn no_window_level_cursor_visibility_calls_remain() {
        // D140: hiding is the OS's `setHiddenUntilMouseMoves`; winit's counted cursor
        // visibility call must not come back (it fights the OS state). The name is built so
        // this file does not contain it.
        fn walk(dir: &std::path::Path, needle: &str, hits: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    walk(&p, needle, hits);
                } else if p.extension().is_some_and(|x| x == "rs")
                    && std::fs::read_to_string(&p).unwrap().contains(needle)
                {
                    hits.push(p.display().to_string());
                }
            }
        }
        let needle = ["set_cursor", "_visible"].concat();
        let mut hits = Vec::new();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        walk(&src, &needle, &mut hits);
        assert!(hits.is_empty(), "{needle} left in {hits:?}");
    }
}
