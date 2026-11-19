//! The global hotkey of the hotkey window (SPEC 4.9, FR-HK-1 / FR-HK-2).
//!
//! Registration goes through the `global-hotkey` crate, which uses Carbon
//! `RegisterEventHotKey` for ordinary keys: it needs no Accessibility permission (a `CGEventTap`
//! is only used by that crate for media keys, which are refused here, D6). A chord maps to
//! physical keys: the grave chord registers both the ANSI grave key (0x32) and the key left of
//! `1` on ISO keyboards (0x0A, `kVK_ISO_Section`), so it works on either keyboard type.
//! `hotkey_window.enabled = false` registers nothing and does not even create the manager.

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use inkterm_config::keys::{Chord, ChordKey, NamedKey};
use inkterm_config::schema::HotkeyWindow;

use std::sync::Arc;
use std::time::Instant;

/// Called on the main thread (Carbon handler) for each press of a registered key: hotkey id
/// and press time.
pub(crate) type Notify = Arc<dyn Fn(u32, Instant) + Send + Sync>;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

/// Whether any process has Secure Event Input on (it can hide key events from other
/// processes; logged with the hotkey start-up to rule it in or out).
pub(crate) fn secure_input_enabled() -> bool {
    // SAFETY: a plain Carbon query without arguments.
    unsafe { IsSecureEventInputEnabled() != 0 }
}

/// Keys that need a `CGEventTap` (Accessibility), refused as the hotkey (D6).
fn is_media(code: Code) -> bool {
    matches!(
        code,
        Code::AudioVolumeDown
            | Code::AudioVolumeMute
            | Code::AudioVolumeUp
            | Code::MediaPlayPause
            | Code::MediaStop
            | Code::MediaTrackNext
            | Code::MediaTrackPrevious
            | Code::MediaSelect
            | Code::BrightnessDown
            | Code::BrightnessUp
            | Code::Eject
    )
}

/// The physical keys of a character key (`Char`): one, or two for the grave key.
fn char_codes(c: char) -> Option<Vec<Code>> {
    let code = match c {
        'a'..='z' => {
            const LETTERS: [Code; 26] = [
                Code::KeyA,
                Code::KeyB,
                Code::KeyC,
                Code::KeyD,
                Code::KeyE,
                Code::KeyF,
                Code::KeyG,
                Code::KeyH,
                Code::KeyI,
                Code::KeyJ,
                Code::KeyK,
                Code::KeyL,
                Code::KeyM,
                Code::KeyN,
                Code::KeyO,
                Code::KeyP,
                Code::KeyQ,
                Code::KeyR,
                Code::KeyS,
                Code::KeyT,
                Code::KeyU,
                Code::KeyV,
                Code::KeyW,
                Code::KeyX,
                Code::KeyY,
                Code::KeyZ,
            ];
            LETTERS[(c as usize) - ('a' as usize)]
        }
        '0'..='9' => {
            const DIGITS: [Code; 10] = [
                Code::Digit0,
                Code::Digit1,
                Code::Digit2,
                Code::Digit3,
                Code::Digit4,
                Code::Digit5,
                Code::Digit6,
                Code::Digit7,
                Code::Digit8,
                Code::Digit9,
            ];
            DIGITS[(c as usize) - ('0' as usize)]
        }
        // ANSI grave, and the ISO key left of 1 (the physical key a terminal toggle means).
        '`' => return Some(vec![Code::Backquote, Code::IntlBackslash]),
        '-' => Code::Minus,
        '=' | '+' => Code::Equal,
        '[' => Code::BracketLeft,
        ']' => Code::BracketRight,
        '\\' => Code::Backslash,
        ';' => Code::Semicolon,
        '\'' => Code::Quote,
        ',' => Code::Comma,
        '.' => Code::Period,
        '/' => Code::Slash,
        _ => return None,
    };
    Some(vec![code])
}

fn named_code(k: NamedKey) -> Option<Code> {
    Some(match k {
        NamedKey::Enter => Code::Enter,
        NamedKey::Tab => Code::Tab,
        NamedKey::Escape => Code::Escape,
        NamedKey::Space => Code::Space,
        NamedKey::Backspace => Code::Backspace,
        NamedKey::Delete => Code::Delete,
        NamedKey::Up => Code::ArrowUp,
        NamedKey::Down => Code::ArrowDown,
        NamedKey::Left => Code::ArrowLeft,
        NamedKey::Right => Code::ArrowRight,
        NamedKey::Home => Code::Home,
        NamedKey::End => Code::End,
        NamedKey::PageUp => Code::PageUp,
        NamedKey::PageDown => Code::PageDown,
        NamedKey::Insert => Code::Insert,
        NamedKey::F(n) => {
            const F: [Code; 20] = [
                Code::F1,
                Code::F2,
                Code::F3,
                Code::F4,
                Code::F5,
                Code::F6,
                Code::F7,
                Code::F8,
                Code::F9,
                Code::F10,
                Code::F11,
                Code::F12,
                Code::F13,
                Code::F14,
                Code::F15,
                Code::F16,
                Code::F17,
                Code::F18,
                Code::F19,
                Code::F20,
            ];
            return F.get(usize::from(n).checked_sub(1)?).copied();
        }
    })
}

/// The hotkeys (one per physical key) of a chord.
///
/// # Errors
/// The key cannot be a global hotkey: a media key (Accessibility needed, D6) or a character
/// the table does not know.
pub(crate) fn hotkeys_for(chord: &Chord) -> Result<Vec<HotKey>, String> {
    let mut mods = Modifiers::empty();
    mods.set(Modifiers::META, chord.mods.cmd);
    mods.set(Modifiers::CONTROL, chord.mods.ctrl);
    mods.set(Modifiers::ALT, chord.mods.opt);
    mods.set(Modifiers::SHIFT, chord.mods.shift);
    let codes = match chord.key {
        ChordKey::Char(c) => char_codes(c),
        ChordKey::Named(n) => named_code(n).map(|c| vec![c]),
    }
    .ok_or_else(|| format!("hotkey_window.key {chord}: this key cannot be a global hotkey"))?;
    if codes.iter().any(|c| is_media(*c)) {
        return Err(format!(
            "hotkey_window.key {chord}: media keys need the Accessibility permission and are not supported"
        ));
    }
    let mods = (!mods.is_empty()).then_some(mods);
    Ok(codes.into_iter().map(|c| HotKey::new(mods, c)).collect())
}

/// What to register for `settings`: nothing while disabled.
///
/// # Errors
/// See [`hotkeys_for`].
pub(crate) fn plan(settings: &HotkeyWindow) -> Result<Vec<HotKey>, String> {
    if settings.enabled {
        hotkeys_for(&settings.key)
    } else {
        Ok(Vec::new())
    }
}

/// The registered hotkeys. The manager (and with it the Carbon handler) exists only once a
/// hotkey was wanted.
pub(crate) struct Registry {
    manager: Option<GlobalHotKeyManager>,
    active: Vec<HotKey>,
    /// What `active` was planned from.
    applied: Option<(bool, Chord)>,
}

impl Registry {
    pub(crate) fn new() -> Self {
        Self {
            manager: None,
            active: Vec::new(),
            applied: None,
        }
    }

    /// Registers what `settings` ask for (live reload: the old keys go first). Nothing changes
    /// when the key and the switch are the same as before.
    ///
    /// # Errors
    /// A line for the banner: the chord is not supported, another application holds it, or the
    /// system refused every physical key.
    pub(crate) fn apply(&mut self, settings: &HotkeyWindow, notify: &Notify) -> Result<(), String> {
        let wanted = (settings.enabled, settings.key);
        tracing::info!(enabled = settings.enabled, key = %settings.key, same = (self.applied == Some(wanted)), "hotkey apply");
        if self.applied == Some(wanted) {
            return Ok(());
        }
        self.clear();
        self.applied = Some(wanted);
        let planned = plan(settings)?;
        if planned.is_empty() {
            return Ok(());
        }
        if self.manager.is_none() {
            // The handler first: the crate keeps it in a `OnceCell`, and an event that reached
            // the Carbon handler before it was set would fill the cell with "no handler" for
            // good (events would then go to a channel nobody reads).
            let notify = notify.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                // Before any filtering: the next owner log shows where the chain stops.
                tracing::info!(id = e.id, state = ?e.state, "hotkey event from Carbon");
                if e.state == HotKeyState::Pressed {
                    notify(e.id, Instant::now());
                }
            }));
            let manager = GlobalHotKeyManager::new()
                .map_err(|e| format!("hotkey_window: cannot start the hotkey service: {e}"))?;
            tracing::info!(
                secure_event_input = secure_input_enabled(),
                "hotkey service started"
            );
            self.manager = Some(manager);
        }
        let Some(manager) = self.manager.as_ref() else {
            return Ok(());
        };
        let mut first_error = None;
        for hk in planned {
            match manager.register(hk) {
                Ok(()) => {
                    tracing::info!(id = hk.id(), key = %hk.key, "hotkey registered");
                    self.active.push(hk);
                }
                Err(e) => {
                    tracing::warn!(id = hk.id(), key = %hk.key, error = %e, "hotkey not registered");
                    first_error.get_or_insert(e);
                }
            }
        }
        if self.active.is_empty() {
            let why = first_error.map_or_else(String::new, |e| match e {
                global_hotkey::Error::AlreadyRegistered(_) => {
                    "another application uses it".to_owned()
                }
                other => other.to_string(),
            });
            return Err(format!(
                "hotkey_window.key {} could not be registered: {why}",
                settings.key
            ));
        }
        Ok(())
    }

    /// Releases the registration without forgetting the manager: while the Settings shortcut
    /// recorder runs, Carbon would consume the chord before the window sees it. A later
    /// [`Registry::apply`] registers again.
    pub(crate) fn suspend(&mut self) {
        self.clear();
    }

    fn clear(&mut self) {
        if let Some(manager) = &self.manager {
            for hk in self.active.drain(..) {
                let _ = manager.unregister(hk);
            }
        }
        self.active.clear();
        self.applied = None;
    }

    /// The physical key of a hotkey id this registry made (debug log of which key fired).
    pub(crate) fn key_of(&self, id: u32) -> Option<String> {
        self.active
            .iter()
            .find(|h| h.id() == id)
            .map(|h| h.key.to_string())
    }

    /// Whether at least one physical key is registered.
    pub(crate) fn is_registered(&self) -> bool {
        !self.active.is_empty()
    }

    /// The id of the first registered hotkey (self-test).
    pub(crate) fn first_id(&self) -> Option<u32> {
        self.active.first().map(HotKey::id)
    }

    /// Ids of the registered hotkeys (for the log when an event does not match).
    pub(crate) fn ids(&self) -> Vec<u32> {
        self.active.iter().map(HotKey::id).collect()
    }

    /// Whether `id` is one of ours.
    pub(crate) fn owns(&self, id: u32) -> bool {
        self.active.iter().any(|h| h.id() == id)
    }

    /// Number of registered physical keys.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.active.len()
    }
}

/// The automation hook for the hotkey window (debug builds only, `INKTERM_HOTKEY_SELFTEST`):
/// shows and hides the window by itself, captures frames of the slide with `screencapture`
/// and prints the timing summary, then exits. In release builds the environment variables are
/// not compiled in (their names do not appear in the binary) and the hook never starts.
#[cfg_attr(
    not(debug_assertions),
    allow(dead_code, reason = "the hook only starts in debug builds")
)]
pub(crate) mod selftest {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// Environment variable of the hook; its value is the output folder for the PNG frames.
    #[cfg(debug_assertions)]
    pub(crate) const ENV: &str = "INKTERM_HOTKEY_SELFTEST";

    /// Environment variable of the window lifecycle hook (D119): `quit-shown`, `quit-hidden`
    /// or `close-shown`. Shows and hides the panel without any key press, then quits or
    /// closes the panel through the production paths (`exiting`, `close_win`).
    #[cfg(debug_assertions)]
    pub(crate) const LIFECYCLE_ENV: &str = "INKTERM_HOTKEY_LIFECYCLE";

    /// The next step of the hook.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) enum Cmd {
        /// Post a real key press (Ctrl + this key code) to the HID event tap.
        CgPress(u16),
        /// Dispatch a Carbon hot key event with the first registered id to the application
        /// event target (the same dispatch the system does, minus the key matching).
        CarbonPress,
        /// Make another application frontmost (`open -a TextEdit`).
        FrontApp,
        /// Post a synthetic key press to the application.
        Key,
        Show,
        /// Log the panel's state (visible, key, app active).
        Status,
        Hide,
        /// Type these bytes into the panel's shell (moves the cursor, and so the lamp).
        Type(Vec<u8>),
        /// Render the panel's content offscreen to this PNG (the renderer's own frame).
        Shot(PathBuf),
        /// Close the hotkey window (the Cmd+W / close path, `App::close_win`).
        Close,
        Exit,
    }

    /// Composes the slide frames `frame0.png` .. `frame7.png` in `dir` from the renderer's
    /// frame of the panel (`panel.png`): the sheet at 8 of the positions MEASURED on the real
    /// layer during the first show slide (`offsets`, points above the window top; `height` is
    /// the sheet height in points), over a dark desktop with the soft shadow under its bottom
    /// edge. A stand-in for screen captures (which need the Screen Recording permission).
    ///
    /// # Errors
    /// The panel image cannot be read or a frame cannot be written.
    pub(crate) fn compose(
        dir: &std::path::Path,
        height: f64,
        offsets: &[f64],
    ) -> Result<(), String> {
        use image::{Rgba, RgbaImage};
        let panel = image::open(dir.join("panel.png"))
            .map_err(|e| format!("panel.png: {e}"))?
            .to_rgba8();
        let (w, h) = panel.dimensions();
        let canvas_h = h + h / 4;
        let shadow = h / 16;
        if offsets.is_empty() || height <= 0.0 {
            return Err("no measured offsets".to_owned());
        }
        for i in 0..8_usize {
            let idx = (i * (offsets.len() - 1) + 3) / 7;
            let f = (offsets[idx] / height).clamp(0.0, 1.0);
            let mut img = RgbaImage::from_pixel(w, canvas_h, Rgba([38, 42, 50, 255]));
            // The sheet's top edge sits `f * h` above the canvas top.
            let top = -((f * f64::from(h)).round() as i64);
            for y in 0..canvas_h {
                let sy = i64::from(y) - top;
                for x in 0..w {
                    if (0..i64::from(h)).contains(&sy) {
                        img.put_pixel(x, y, *panel.get_pixel(x, sy as u32));
                    } else if sy >= i64::from(h) && sy < i64::from(h + shadow) {
                        // Shadow below the bottom edge: 45% black fading out.
                        let a = 0.45 * (1.0 - (sy - i64::from(h)) as f32 / shadow as f32).powi(2);
                        let p = img.get_pixel_mut(x, y);
                        for c in 0..3 {
                            p.0[c] = (f32::from(p.0[c]) * (1.0 - a)) as u8;
                        }
                    }
                }
            }
            img.save(dir.join(format!("frame{i}.png")))
                .map_err(|e| format!("frame{i}.png: {e}"))?;
        }
        Ok(())
    }

    pub(crate) struct SelfTest {
        steps: Vec<(Duration, Cmd)>,
        next: usize,
        origin: Instant,
    }

    impl SelfTest {
        /// The hook when enabled (debug build, variable set).
        #[cfg(debug_assertions)]
        pub(crate) fn from_env(now: Instant) -> Option<Self> {
            if let Some(mode) = std::env::var_os(LIFECYCLE_ENV) {
                return Self::lifecycle(&mode.to_string_lossy(), now);
            }
            let dir = PathBuf::from(std::env::var_os(ENV)?);
            Some(Self::new(&dir, now))
        }

        /// Release builds have no hook.
        #[cfg(not(debug_assertions))]
        pub(crate) fn from_env(_now: Instant) -> Option<Self> {
            None
        }

        /// The lifecycle hook (D119): show, hide and show the panel again (the show runs the
        /// class swap's window through AppKit's key and ordering paths), then end it as `mode`
        /// says. `None` for an unknown mode.
        pub(crate) fn lifecycle(mode: &str, now: Instant) -> Option<Self> {
            let ms = Duration::from_millis;
            let mut steps = vec![
                (ms(800), Cmd::Show),
                (ms(1400), Cmd::Status),
                (ms(1500), Cmd::Hide),
                (ms(2300), Cmd::Status),
            ];
            match mode {
                "quit-shown" => {
                    steps.push((ms(2400), Cmd::Show));
                    steps.push((ms(3000), Cmd::Status));
                    steps.push((ms(3100), Cmd::Exit));
                }
                "quit-hidden" => steps.push((ms(2400), Cmd::Exit)),
                "quit-sliding" => {
                    steps.push((ms(2400), Cmd::Show));
                    steps.push((ms(2450), Cmd::Exit));
                }
                "close-sliding" => {
                    steps.push((ms(2400), Cmd::Show));
                    steps.push((ms(2450), Cmd::Close));
                    steps.push((ms(3200), Cmd::Exit));
                }
                "close-shown" => {
                    steps.push((ms(2400), Cmd::Show));
                    steps.push((ms(3000), Cmd::Status));
                    steps.push((ms(3100), Cmd::Close));
                    steps.push((ms(3600), Cmd::Exit));
                }
                _ => return None,
            }
            Some(Self {
                steps,
                next: 0,
                origin: now,
            })
        }

        pub(crate) fn new(dir: &std::path::Path, now: Instant) -> Self {
            let ms = Duration::from_millis;
            // After the pre-warm: three real shows and hides for the timing, then the
            // renderer's frame of the panel (the slide frames are composed from it).
            // Focus proof first: another application frontmost, then show the panel over it.
            // Production path first: the real hotkey chain (Carbon -> handler -> proxy -> app).
            let mut steps = vec![
                (ms(900), Cmd::CgPress(0x65)),
                (ms(1500), Cmd::Status),
                (ms(1700), Cmd::CgPress(0x65)),
                (ms(2500), Cmd::Status),
                (ms(2700), Cmd::CarbonPress),
                (ms(3300), Cmd::Status),
                (ms(3500), Cmd::CarbonPress),
                (ms(4300), Cmd::Status),
                (ms(4500), Cmd::FrontApp),
                (ms(8000), Cmd::Status),
                (ms(8100), Cmd::Show),
                (ms(8200), Cmd::Status),
                (ms(8700), Cmd::Status),
                (ms(8800), Cmd::Key),
                (ms(9200), Cmd::Status),
                (ms(9300), Cmd::Hide),
                (ms(10200), Cmd::Status),
            ];
            let mut t = 11000;
            for _ in 0..3 {
                steps.push((ms(t), Cmd::Show));
                t += 600;
                steps.push((ms(t), Cmd::Status));
                t += 300;
                steps.push((ms(t), Cmd::Hide));
                t += 900;
            }
            // Shown for a while so the lamp has followed the cursor, then the renderer's frame
            // at the prompt (left) and after typing (cursor in the middle).
            steps.push((ms(t), Cmd::Show));
            t += 1500;
            steps.push((ms(t), Cmd::Shot(dir.join("panel.png"))));
            t += 300;
            steps.push((ms(t), Cmd::Type(vec![b'x'; 70])));
            t += 1800;
            steps.push((ms(t), Cmd::Shot(dir.join("panel_mid.png"))));
            t += 300;
            steps.push((ms(t), Cmd::Hide));
            t += 900;
            steps.push((ms(t), Cmd::Exit));
            Self {
                steps,
                next: 0,
                origin: now,
            }
        }

        /// The command due at `now`, if any.
        pub(crate) fn due(&mut self, now: Instant) -> Option<Cmd> {
            let (at, cmd) = self.steps.get(self.next)?;
            if now.duration_since(self.origin) >= *at {
                let cmd = cmd.clone();
                self.next += 1;
                Some(cmd)
            } else {
                None
            }
        }

        /// When the next command is due.
        pub(crate) fn deadline(&self) -> Option<Instant> {
            self.steps.get(self.next).map(|(at, _)| self.origin + *at)
        }
    }

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetApplicationEventTarget() -> *mut std::ffi::c_void;
        fn CreateEvent(
            alloc: *const std::ffi::c_void,
            class: u32,
            kind: u32,
            when: f64,
            flags: u32,
            out: *mut *mut std::ffi::c_void,
        ) -> i32;
        fn SetEventParameter(
            event: *mut std::ffi::c_void,
            name: u32,
            ty: u32,
            size: usize,
            data: *const std::ffi::c_void,
        ) -> i32;
        fn SendEventToEventTarget(
            event: *mut std::ffi::c_void,
            target: *mut std::ffi::c_void,
        ) -> i32;
        fn ReleaseEvent(event: *mut std::ffi::c_void);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateKeyboardEvent(
            source: *const std::ffi::c_void,
            key: u16,
            down: bool,
        ) -> *mut std::ffi::c_void;
        fn CGEventSetFlags(event: *mut std::ffi::c_void, flags: u64);
        fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const std::ffi::c_void);
    }

    /// Posts Ctrl + `code` (down, up) to the HID event tap. Whether the system accepts a
    /// synthetic event depends on the Accessibility permission of the posting process.
    pub(crate) fn post_cg_key(code: u16) {
        const CTRL: u64 = 0x0004_0000;
        for down in [true, false] {
            // SAFETY: plain CoreGraphics event creation, flags and posting; the event is
            // released after posting.
            unsafe {
                let ev = CGEventCreateKeyboardEvent(std::ptr::null(), code, down);
                if ev.is_null() {
                    return;
                }
                CGEventSetFlags(ev, CTRL);
                CGEventPost(0, ev);
                CFRelease(ev);
            }
        }
    }

    /// Sends a Carbon `kEventHotKeyPressed` event for hotkey `id` to the application event
    /// target: the dispatch the system does when a registered key is pressed. Returns the
    /// `OSStatus` of the dispatch.
    pub(crate) fn post_carbon_hotkey(id: u32) -> i32 {
        #[repr(C)]
        struct HotKeyId {
            signature: u32,
            id: u32,
        }
        const CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
        const HOT_KEY_PRESSED: u32 = 5;
        const PARAM_DIRECT: u32 = u32::from_be_bytes(*b"----");
        const TYPE_HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
        let hk = HotKeyId {
            signature: u32::from_be_bytes(*b"htrs"),
            id,
        };
        // SAFETY: Carbon event creation, parameter setting and dispatch with valid pointers;
        // the event is released afterwards.
        unsafe {
            let mut ev = std::ptr::null_mut();
            let r = CreateEvent(
                std::ptr::null(),
                CLASS_KEYBOARD,
                HOT_KEY_PRESSED,
                0.0,
                0,
                &raw mut ev,
            );
            if r != 0 || ev.is_null() {
                return r;
            }
            SetEventParameter(
                ev,
                PARAM_DIRECT,
                TYPE_HOT_KEY_ID,
                std::mem::size_of::<HotKeyId>(),
                std::ptr::from_ref(&hk).cast(),
            );
            let status = SendEventToEventTarget(ev, GetApplicationEventTarget());
            ReleaseEvent(ev);
            status
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn steps_run_in_order_and_end_with_exit() {
            let t0 = Instant::now();
            let mut st = SelfTest::new(std::path::Path::new("/tmp/x"), t0);
            assert_eq!(st.due(t0), None);
            assert_eq!(
                st.due(t0 + Duration::from_secs(2)),
                Some(Cmd::CgPress(0x65))
            );
            let mut last = None;
            while let Some(c) = st.due(t0 + Duration::from_secs(600)) {
                last = Some(c);
            }
            assert_eq!(last, Some(Cmd::Exit));
            assert_eq!(st.deadline(), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_config::keys::Chord;

    fn chord(s: &str) -> Chord {
        Chord::parse(s).expect("chord")
    }

    fn settings(enabled: bool, key: &str) -> HotkeyWindow {
        HotkeyWindow {
            enabled,
            key: chord(key),
            ..HotkeyWindow::default()
        }
    }

    fn codes(s: &str) -> Vec<Code> {
        hotkeys_for(&chord(s))
            .expect("hotkeys")
            .iter()
            .map(|h| h.key)
            .collect()
    }

    fn mods(s: &str) -> Option<Modifiers> {
        hotkeys_for(&chord(s)).expect("hotkeys")[0].mods.into()
    }

    #[test]
    fn grave_registers_the_ansi_and_the_iso_physical_key() {
        assert_eq!(
            codes("ctrl+grave"),
            vec![Code::Backquote, Code::IntlBackslash]
        );
        assert_eq!(codes("ctrl+`"), codes("ctrl+grave"));
    }

    #[test]
    fn chord_table() {
        assert_eq!(codes("cmd+shift+space"), vec![Code::Space]);
        assert_eq!(codes("ctrl+opt+a"), vec![Code::KeyA]);
        assert_eq!(codes("cmd+1"), vec![Code::Digit1]);
        assert_eq!(codes("cmd+minus"), vec![Code::Minus]);
        assert_eq!(codes("ctrl+["), vec![Code::BracketLeft]);
        assert_eq!(codes("f12"), vec![Code::F12]);
        assert_eq!(codes("opt+f20"), vec![Code::F20]);
        assert_eq!(codes("cmd+up"), vec![Code::ArrowUp]);
        assert_eq!(codes("ctrl+page_down"), vec![Code::PageDown]);
    }

    #[test]
    fn modifiers_map_to_the_global_hotkey_set() {
        assert_eq!(mods("ctrl+grave"), Some(Modifiers::CONTROL));
        assert_eq!(
            mods("cmd+ctrl+opt+shift+x"),
            Some(Modifiers::META | Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT)
        );
        // A named key alone has no modifier.
        assert_eq!(
            hotkeys_for(&chord("f12")).expect("hotkeys")[0].mods,
            Modifiers::empty()
        );
    }

    #[test]
    fn media_keys_are_refused_with_a_message() {
        for code in [
            Code::MediaPlayPause,
            Code::AudioVolumeUp,
            Code::MediaTrackNext,
            Code::BrightnessUp,
        ] {
            assert!(is_media(code));
        }
        assert!(!is_media(Code::Space));
        assert!(!is_media(Code::F12));
    }

    #[test]
    fn unsupported_characters_are_refused() {
        let c = Chord {
            mods: inkterm_config::keys::Mods {
                cmd: true,
                ..inkterm_config::keys::Mods::default()
            },
            key: ChordKey::Char('é'),
        };
        let e = hotkeys_for(&c).expect_err("refused");
        assert!(e.contains("cannot be a global hotkey"), "{e}");
    }

    #[test]
    fn disabled_plans_nothing() {
        assert!(
            plan(&settings(false, "ctrl+grave"))
                .expect("plan")
                .is_empty()
        );
        assert!(
            plan(&settings(false, "cmd+space"))
                .expect("plan")
                .is_empty()
        );
        assert_eq!(plan(&settings(true, "ctrl+grave")).expect("plan").len(), 2);
    }

    #[test]
    fn a_disabled_registry_creates_no_manager() {
        let notify: Notify = Arc::new(|_, _| {});
        let mut r = Registry::new();
        r.apply(&settings(false, "ctrl+grave"), &notify)
            .expect("apply");
        assert_eq!(r.len(), 0);
        assert!(r.manager.is_none());
        assert!(!r.owns(1));
        assert_eq!(r.key_of(1), None);
        // Switching off again (and an unchanged value) stays a no-op.
        r.apply(&settings(false, "ctrl+grave"), &notify)
            .expect("apply");
        r.apply(&settings(false, "cmd+space"), &notify)
            .expect("apply");
        assert!(r.manager.is_none());
    }

    #[test]
    fn the_default_settings_register_nothing() {
        assert!(!HotkeyWindow::default().enabled);
        assert!(plan(&HotkeyWindow::default()).expect("plan").is_empty());
    }
}
