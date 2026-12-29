//! Input method handling (FR-IN-3): the composition is drawn inline at the cursor of the
//! focused pane and never reaches the PTY; only committed text does. The composition lives in
//! the pane's render [`Content`](inkterm_render::content::Content) (one per pane), the rules in
//! the pure [`step`] reducer.
//!
//! winit 0.30 `NSTextInputClient` gaps (see also the D-entry draft in the P8 report):
//! - `selectedRange` is `{NSNotFound, 0}` and `attributedSubstringForProposedRange` is `nil`:
//!   the input method cannot ask for surrounding text (no reconversion, no
//!   "Show Original/Convert Again", no smart quotes that look back).
//! - `setMarkedText` reports only the selected range of the marked string; the clause
//!   attributes (`NSMarkedClauseSegment`, thick underline for the active clause) are dropped,
//!   so the converted segment is whatever the input method puts in the selected range
//!   (Japanese: the active clause; Pinyin/Korean: a caret).
//! - `firstRectForCharacterRange` ignores the range: the candidate window sits at the
//!   `set_ime_cursor_area` rectangle for every range.
//! - winit offers no way to discard the system side of a composition; the app calls
//!   `[[view inputContext] discardMarkedText]` itself (objc2, on winit's content view) and
//!   resets winit's marked text with `set_ime_allowed(false/true)` when it commits a
//!   composition on a pane, tab or window switch, so the next key does not carry the old
//!   syllable and AppKit's own commit on resign finds no marked text to insert.
//! - The key that ends a Korean syllable (arrow, backspace) arrives as `insertText` then
//!   `doCommandBySelector`; winit swallows the command in its `Committed` state, so that
//!   single key press is lost (Enter is meant to be swallowed).

use inkterm_render::content::Preedit;
use inkterm_term::Scroll;

use super::Win;

/// One input method event as the reducer sees it.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Ev<'a> {
    /// `Ime::Preedit(text, byte range of the selected segment)`.
    Preedit(&'a str, Option<(usize, usize)>),
    /// `Ime::Commit`.
    Commit(&'a str),
    /// `Ime::Disabled`: the input method went away (input source switch); winit has dropped
    /// the marked text.
    Disabled,
    /// A non-composing key reached the app while a composition is shown.
    Key { enter: bool },
    /// The composition's pane lost the focus (pane, tab or window).
    Flush,
}

/// What an event asks of the app.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Effect {
    /// Text for the PTY (or the search field): committed text only.
    pub send: Option<String>,
    /// The key press is consumed (the Enter that confirmed a composition).
    pub swallow: bool,
}

/// The marked text of the input method `state` at viewport cell `at` (row, col) after `ev`.
///
/// Rules: a preedit is drawn, never sent; a commit sends its text once; losing the focus or a
/// non-composing key commits the composition so the last syllable is kept; Enter commits and is
/// consumed so no CR follows the confirmation; `Disabled` drops the composition.
pub(crate) fn step(state: &mut Option<Preedit>, at: (u32, u32), ev: Ev<'_>) -> Effect {
    match ev {
        Ev::Preedit(text, sel) => {
            *state = marked(text, sel, at);
            Effect::default()
        }
        Ev::Commit(text) => {
            *state = None;
            Effect {
                send: (!text.is_empty()).then(|| text.to_owned()),
                swallow: false,
            }
        }
        Ev::Disabled => {
            *state = None;
            Effect::default()
        }
        Ev::Key { enter } => match state.take() {
            Some(p) => Effect {
                send: Some(p.text),
                swallow: enter,
            },
            None => Effect::default(),
        },
        Ev::Flush => Effect {
            send: state.take().map(|p| p.text),
            swallow: false,
        },
    }
}

/// The composition to draw: `None` for empty text; the selected byte range becomes a character
/// range, a bare caret (empty range) selects nothing.
fn marked(text: &str, sel: Option<(usize, usize)>, (row, col): (u32, u32)) -> Option<Preedit> {
    if text.is_empty() {
        return None;
    }
    let chars = |b: usize| {
        let b = b.min(text.len());
        // A byte index inside a character rounds down to its start.
        (0..=b)
            .rev()
            .find(|&i| text.is_char_boundary(i))
            .map_or(0, |i| text[..i].chars().count())
    };
    let selected = sel
        .map(|(a, b)| (chars(a), chars(b)))
        .filter(|(a, b)| a < b);
    Some(Preedit {
        row,
        col,
        text: text.to_owned(),
        selected,
    })
}

/// The IME candidate window rectangle `(x, y, w, h)` in physical window pixels for the cursor
/// cell `(row, col)` of a pane with geometry `geo` (winit divides by the scale factor). A wide
/// cell is two cells wide.
pub(crate) fn cursor_area(
    geo: &inkterm_render::model::geometry::Geometry,
    row: u32,
    col: u32,
    wide: bool,
) -> (f64, f64, f64, f64) {
    let cells = if wide { 2.0 } else { 1.0 };
    (
        f64::from(geo.grid_x + col as f32 * geo.cell_w),
        f64::from(geo.grid_y + row as f32 * geo.cell_h),
        f64::from(geo.cell_w * cells),
        f64::from(geo.cell_h),
    )
}

/// Keys whose press `Win::key` has seen. winit still delivers the key-up of a press the input
/// method consumed (Japanese Enter, the key ending a Korean syllable); such a release has no
/// press and is dropped, or kitty flag 2 would see a release without its press.
#[derive(Debug, Default)]
pub(crate) struct PressedKeys(Vec<winit::keyboard::PhysicalKey>);

impl PressedKeys {
    /// A press was seen.
    pub(crate) fn press(&mut self, key: winit::keyboard::PhysicalKey) {
        if !self.0.contains(&key) {
            self.0.push(key);
        }
    }

    /// A release: `true` when its press was seen (deliver it), `false` to drop it.
    pub(crate) fn release(&mut self, key: winit::keyboard::PhysicalKey) -> bool {
        match self.0.iter().position(|k| *k == key) {
            Some(i) => {
                self.0.swap_remove(i);
                true
            }
            None => false,
        }
    }
}

thread_local! {
    static PRESSED: std::cell::RefCell<std::collections::HashMap<winit::window::WindowId, PressedKeys>> =
        std::cell::RefCell::default();
}

/// Records a press or release of `key` in window `w`; `false` = drop this release.
pub(crate) fn track_key(
    w: winit::window::WindowId,
    key: winit::keyboard::PhysicalKey,
    pressed: bool,
) -> bool {
    PRESSED.with(|m| {
        let mut m = m.borrow_mut();
        let k = m.entry(w).or_default();
        if pressed {
            k.press(key);
            true
        } else {
            k.release(key)
        }
    })
}

/// Drops the pressed-key set of window `w` (called when the window is closed).
pub(crate) fn forget_window(w: winit::window::WindowId) {
    // try_with: a drop during thread-local teardown must not panic.
    let _ = PRESSED.try_with(|m| {
        m.borrow_mut().remove(&w);
    });
}

impl Win {
    /// Typed text (IME commit): like a key, it returns the viewport to the bottom first.
    pub(crate) fn commit(&mut self, pn: crate::layout::tree::PaneId, text: &str) {
        if text.is_empty() {
            return;
        }
        self.typed(pn);
        if self.panes.at(pn).pane.snap.display_offset > 0 {
            self.panes.at(pn).pane.term.scroll(Scroll::Bottom);
        }
        self.write(pn, text.as_bytes());
    }

    /// The cursor cell of pane `pn` (row, col), also while DECTCEM hides the cursor;
    /// `None` when it is scrolled out of the viewport.
    fn ime_cell(&self, pn: crate::layout::tree::PaneId) -> Option<(u32, u32)> {
        let c = self.panes.at(pn).pane.snap.cursor;
        Some((u32::try_from(c.row?).ok()?, u32::try_from(c.col).ok()?))
    }

    /// Runs `ev` against pane `pn`'s composition and applies the effect: the preedit is
    /// handed to the renderer, committed text goes to the search field or the PTY.
    fn ime_event(&mut self, pn: crate::layout::tree::PaneId, ev: Ev<'_>) -> bool {
        // No composition is drawn over a held (exited) pane; the search field has its own text
        // bar, so the composition is not drawn at the PTY cursor either.
        let drawable =
            self.panes.at(pn).pane.hold.is_none() && self.panes.at(pn).pane.search.is_none();
        let at = self.ime_cell(pn).unwrap_or((0, 0));
        let mut state = content!(self, pn).preedit().cloned();
        let before = state.clone();
        let fx = step(&mut state, at, ev);
        if !drawable && matches!(ev, Ev::Preedit(..)) {
            state = None;
        }
        if state != before {
            content!(self, pn).set_preedit(state);
            self.window.request_redraw();
        }
        if let Some(text) = fx.send {
            if self.panes.at(pn).pane.search.is_some() {
                self.search_type(pn, &text);
            } else {
                self.commit(pn, &text);
            }
        }
        fx.swallow
    }

    /// `Ime::Preedit`: the start of marked text releases a carried lamp (SPEC 3.3 Carry) and
    /// returns the viewport to the bottom like typing; the text is drawn inline at the cursor.
    pub(crate) fn ime_preedit_sel(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        // The sidebar has the keyboard (FR-SB-11): composition text is not for the terminal.
        if self.sidebar_focus_active() {
            return;
        }
        if self.panes.active_mut().pane.carry.ime(text) {
            self.return_lamp(self.panes.active_id());
        }
        if !text.is_empty() && self.panes.active().pane.snap.display_offset > 0 {
            self.panes.active().pane.term.scroll(Scroll::Bottom);
        }
        self.ime_event(self.panes.active_id(), Ev::Preedit(text, cursor));
        self.sync_ime(self.panes.active_id());
    }

    /// `Ime::Commit`. Text committed in a pane that shows its exit message closes that pane,
    /// like a key press (FR-PTY-4, D-BF1-1).
    pub(crate) fn ime_commit(&mut self, text: &str) {
        // A game has the keys: committed text is dropped (docs/specs/lamp-game.md).
        if self.game_has_keys() {
            return;
        }
        // The sidebar has the keyboard (FR-SB-11): committed text never reaches the PTY; one
        // letter or digit is type-to-jump, anything else is dropped.
        if self.sidebar_focus_active() {
            if self.hosts_ui.has_keys() {
                self.host_type(text);
            } else if let Some(key) = inkterm_core::sidebar::keys::commit_focus_key(text) {
                self.sidebar_focus_key(key);
            }
            return;
        }
        if self.panes.active_mut().pane.carry.ime(text) {
            self.return_lamp(self.panes.active_id());
        }
        if self.panes.active().pane.hold.is_some() && self.panes.active().pane.search.is_none() {
            if !self.host_waits() {
                self.close_held_pane();
            }
            return;
        }
        // IME commit text is sent as UTF-8 (FR-IN-3), into the search field while it is open.
        self.ime_event(self.panes.active_id(), Ev::Commit(text));
    }

    /// `Ime::Enabled` / `Ime::Disabled`. Disabled (input source switch) drops the composition.
    pub(crate) fn ime_enabled(&mut self, enabled: bool) {
        tracing::debug!(enabled, "ime");
        if !enabled {
            self.ime_event(self.panes.active_id(), Ev::Disabled);
        }
    }

    /// Whether pane `pn` shows a composition.
    pub(crate) fn composing(&mut self, pn: crate::layout::tree::PaneId) -> bool {
        content!(self, pn).preedit().is_some()
    }

    /// A key that the input method did not take reached the app during a composition: the
    /// composition is committed first (the last syllable is kept). Returns `true` when the
    /// key is consumed (Enter confirms, it does not send CR).
    pub(crate) fn ime_key(&mut self, enter: bool) -> bool {
        // A preedit shown while the system holds no marked text is stale (the input source
        // was switched and `Ime::Disabled` was not seen): drop it instead of committing text
        // the user never confirmed.
        let ev = if self.system_marked().unwrap_or(true) {
            Ev::Key { enter }
        } else {
            Ev::Disabled
        };
        let swallow = self.ime_event(self.panes.active_id(), ev);
        self.ime_reset();
        swallow
    }

    /// Commits the composition of pane `pn` when the pane lost the focus (pane switch,
    /// tab switch, window focus), then clears the system and winit marked text so nothing is
    /// committed twice. Called from `set_drawn_cursor`, which runs for the old pane at every
    /// focus change.
    fn ime_flush(&mut self, pn: crate::layout::tree::PaneId) {
        self.ime_event(pn, Ev::Flush);
        self.ime_reset();
    }

    /// winit's content view, borrowed for the call (main thread only).
    fn input_view(&self) -> Option<&objc2_app_kit::NSView> {
        let p = crate::responder::ns_view(&self.window)?;
        // SAFETY: winit's `ns_view` is the live content view of `self.window`, which `self`
        // keeps alive; the borrow lasts no longer than `&self`.
        Some(unsafe { p.cast::<objc2_app_kit::NSView>().as_ref() })
    }

    /// Whether the system input context holds marked text (`hasMarkedText` of winit's view).
    fn system_marked(&self) -> Option<bool> {
        let view = self.input_view()?;
        // SAFETY: `NSView` is an `NSObject`; winit's view implements `hasMarkedText -> BOOL`.
        Some(unsafe { objc2::msg_send![view, hasMarkedText] })
    }

    /// Drops the composition on the system side and in winit.
    fn ime_reset(&self) {
        if let Some(ctx) = self
            .input_view()
            .and_then(objc2_app_kit::NSView::inputContext)
        {
            ctx.discardMarkedText();
        }
        // winit's own marked text (it queues `Ime::Disabled`).
        self.window.set_ime_allowed(false);
        self.window.set_ime_allowed(true);
    }

    /// Keeps the composition and the candidate window on the cursor of pane `pn`; called
    /// whenever the cursor, scroll position, geometry or pane focus changes.
    pub(crate) fn sync_ime(&mut self, pn: crate::layout::tree::PaneId) {
        if self.composing(pn) && !self.pane_focused(pn) {
            self.ime_flush(pn);
            return;
        }
        if pn != self.model.focused() {
            return;
        }
        let Some((row, col)) = self.ime_cell(pn) else {
            return;
        };
        if let Some(mut p) = content!(self, pn).preedit().cloned()
            && (p.row, p.col) != (row, col)
        {
            p.row = row;
            p.col = col;
            content!(self, pn).set_preedit(Some(p));
        }
        let wide = self.panes.at(pn).pane.drawn_cursor.is_some_and(|c| c.wide);
        let (x, y, w, h) = cursor_area(&self.panes.at(pn).geo, row, col, wide);
        self.window.set_ime_cursor_area(
            winit::dpi::PhysicalPosition::new(x, y),
            winit::dpi::PhysicalSize::new(w, h),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_render::model::geometry::Geometry;

    fn run(events: &[Ev<'_>]) -> (Option<Preedit>, String) {
        let mut st = None;
        let mut pty = String::new();
        for ev in events {
            if let Some(t) = step(&mut st, (3, 7), *ev).send {
                pty.push_str(&t);
            }
        }
        (st, pty)
    }

    #[test]
    fn t_ime_preedit_does_not_reach_pty() {
        // Japanese: every conversion step is a preedit; nothing is sent.
        let (st, pty) = run(&[
            Ev::Preedit("k", None),
            Ev::Preedit("\u{304b}", Some((3, 3))),
            Ev::Preedit("\u{304b}\u{3093}", Some((0, 6))),
            Ev::Preedit("\u{6f22}", Some((0, 3))),
        ]);
        assert_eq!(pty, "");
        let st = st.unwrap();
        assert_eq!((st.row, st.col, st.text.as_str()), (3, 7, "\u{6f22}"));
        // The commit sends the text exactly once, after the preedit is cleared.
        let (st, pty) = run(&[
            Ev::Preedit("\u{6f22}", Some((0, 3))),
            Ev::Preedit("", None),
            Ev::Commit("\u{6f22}"),
        ]);
        assert!(st.is_none());
        assert_eq!(pty, "\u{6f22}");
        // US-International dead key: acute then e gives one e-acute.
        let (st, pty) = run(&[
            Ev::Preedit("\u{b4}", Some((1, 1))),
            Ev::Preedit("", None),
            Ev::Commit("\u{e9}"),
        ]);
        assert!(st.is_none());
        assert_eq!(pty, "\u{e9}");
    }

    #[test]
    fn enter_commits_without_cr() {
        let mut st = None;
        step(
            &mut st,
            (0, 0),
            Ev::Preedit("\u{306b}\u{307b}\u{3093}", None),
        );
        let fx = step(&mut st, (0, 0), Ev::Key { enter: true });
        assert_eq!(fx.send.as_deref(), Some("\u{306b}\u{307b}\u{3093}"));
        assert!(fx.swallow, "the confirming Enter is consumed");
        assert!(!fx.send.unwrap().contains('\r'));
        assert!(st.is_none());
        // Without a composition Enter is an ordinary key.
        let fx = step(&mut st, (0, 0), Ev::Key { enter: true });
        assert_eq!(fx, Effect::default());
    }

    #[test]
    fn korean_syllable_is_kept_by_a_key_or_a_flush() {
        let mut st = None;
        step(&mut st, (0, 0), Ev::Preedit("\u{d55c}", None));
        let fx = step(&mut st, (0, 0), Ev::Key { enter: false });
        assert_eq!(fx.send.as_deref(), Some("\u{d55c}"));
        assert!(!fx.swallow, "a non-Enter key still goes on to the PTY");
    }

    #[test]
    fn preedit_cleared_on_pane_switch() {
        let mut st = None;
        step(&mut st, (2, 4), Ev::Preedit("\u{d55c}", Some((3, 3))));
        let fx = step(&mut st, (2, 4), Ev::Flush);
        assert!(st.is_none(), "the old pane shows no composition");
        assert_eq!(
            fx.send.as_deref(),
            Some("\u{d55c}"),
            "committed to the old pane"
        );
        assert!(!fx.swallow);
        // Nothing composing: nothing to commit.
        assert_eq!(step(&mut st, (2, 4), Ev::Flush), Effect::default());
        // Disabled drops the composition without sending it.
        step(&mut st, (2, 4), Ev::Preedit("x", None));
        assert_eq!(step(&mut st, (2, 4), Ev::Disabled), Effect::default());
        assert!(st.is_none());
    }

    #[test]
    fn window_blur_commits_once() {
        let (st, pty) = run(&[
            Ev::Preedit("\u{d55c}", None),
            Ev::Flush,
            Ev::Preedit("", None),
            Ev::Flush,
        ]);
        assert!(st.is_none());
        assert_eq!(pty, "\u{d55c}", "blur commits the syllable once");
    }

    #[test]
    fn blur_after_commit_or_disable_sends_nothing() {
        // A commit already sent the text: a later blur has nothing left to commit.
        let (st, pty) = run(&[
            Ev::Preedit("\u{d55c}", None),
            Ev::Commit("\u{d55c}"),
            Ev::Flush,
        ]);
        assert!(st.is_none());
        assert_eq!(pty, "\u{d55c}", "no double commit");
        // Disabled drops the composition; blur must not resurrect it.
        let (st, pty) = run(&[Ev::Preedit("\u{d55c}", None), Ev::Disabled, Ev::Flush]);
        assert!(st.is_none());
        assert_eq!(pty, "");
    }

    #[test]
    fn forget_window_removes_the_pressed_set() {
        use winit::keyboard::{KeyCode, PhysicalKey};
        let w = winit::window::WindowId::dummy();
        let a = PhysicalKey::Code(KeyCode::KeyA);
        assert!(track_key(w, a, true));
        assert!(PRESSED.with(|m| m.borrow().contains_key(&w)));
        forget_window(w);
        assert!(!PRESSED.with(|m| m.borrow().contains_key(&w)));
        // A release after the forget is dropped (no press on record).
        assert!(!track_key(w, a, false));
        forget_window(w);
        forget_window(w);
    }

    #[test]
    fn release_of_an_ime_consumed_press_is_dropped() {
        use winit::keyboard::{KeyCode, PhysicalKey};
        let enter = PhysicalKey::Code(KeyCode::Enter);
        let a = PhysicalKey::Code(KeyCode::KeyA);
        let mut k = PressedKeys::default();
        // Enter confirmed a composition: its press never reached key(), its release did.
        assert!(!k.release(enter));
        k.press(a);
        k.press(a);
        assert!(k.release(a), "a seen press releases once");
        assert!(!k.release(a));
    }

    #[test]
    fn selected_range_is_in_characters() {
        // Winit reports UTF-8 byte offsets: two 3-byte kana, the second one selected.
        let p = marked("\u{3042}\u{3044}", Some((3, 6)), (0, 0)).unwrap();
        assert_eq!(p.selected, Some((1, 2)));
        // A bare caret selects nothing; an out-of-range or mid-character offset is clamped.
        assert_eq!(marked("ab", Some((2, 2)), (0, 0)).unwrap().selected, None);
        assert_eq!(
            marked("ab", Some((0, 99)), (0, 0)).unwrap().selected,
            Some((0, 2))
        );
        assert_eq!(
            marked("\u{3042}", Some((1, 3)), (0, 0)).unwrap().selected,
            Some((0, 1))
        );
        assert!(marked("", Some((0, 0)), (0, 0)).is_none());
    }

    #[test]
    fn ime_cursor_area_follows_focused_pane() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let left = Geometry::fit(800, 400, 1.0, 9, 19);
        let mut right = left;
        right.grid_x += 400.0;
        let a = cursor_area(&left, 2, 5, false);
        let b = cursor_area(&right, 2, 5, false);
        assert!(
            near(b.0 - a.0, 400.0),
            "the focused pane's origin moves the rectangle"
        );
        assert!(near(a.1, b.1) && near(a.3, b.3));
        // The cursor cell; a wide cursor covers two cells.
        assert!(near(a.0, f64::from(left.grid_x) + 5.0 * 9.0));
        assert!(near(a.1, f64::from(left.grid_y) + 2.0 * 19.0));
        assert!(near(a.2, 9.0));
        assert!(near(cursor_area(&left, 2, 5, true).2, 18.0));
        // Scale-aware: the rectangle is in physical pixels, twice as large at 2x.
        let hi = Geometry::fit(1600, 800, 2.0, 18, 38);
        let h = cursor_area(&hi, 0, 1, false);
        assert!(near(h.2, 18.0) && near(h.3, 38.0));
    }
}
