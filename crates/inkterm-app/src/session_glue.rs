//! Session save and restore glue (FR-WIN-2): the debounced writer, the snapshot of the open
//! windows, window frame clamping and the folder a restored pane starts in. The file format
//! and the atomic write live in [`crate::layout::session`].
//!
//! Restore keeps windows, tabs, split layout (sizes) and folders only: no scrollback (Q6).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use inkterm_term::Terminal;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Fullscreen, Window as WinitWindow};

use crate::layout::session::{Debounce, Restored, Session, WindowState};
use crate::layout::window::{Frame, WindowId};

/// The change check runs at most this often (a snapshot clones the layout and reads each
/// pane's folder).
const CHECK_EVERY: Duration = Duration::from_millis(250);
/// Height the title bar adds above the inner size when a restored frame is clamped (pt).
const TITLE_ALLOWANCE: f64 = 32.0;
/// A restored window is never made smaller than this (pt).
const MIN_SIZE: f64 = 120.0;

/// Debounced session writer with a caller-supplied clock: a change arms a write 1 s later
/// ([`Debounce`]); Quit writes at once.
#[derive(Debug)]
pub(crate) struct Saver {
    path: Option<PathBuf>,
    enabled: bool,
    debounce: Debounce,
    /// Session mode (D-SS-33): the state goes to the server with `Model.Put`; the file is the
    /// server's.
    server: bool,
    /// The last state seen (change detection) and the last state written.
    seen: Option<Session>,
    saved: Option<Session>,
    next_check: Option<Instant>,
    /// A change check was skipped by the throttle and is owed.
    skipped: bool,
}

impl Saver {
    /// A writer to `path` (`None`: nothing is written); `enabled` is `window.restore` in a
    /// normal run (off for `-e` and automation runs).
    pub(crate) fn new(path: Option<PathBuf>, enabled: bool) -> Self {
        Self {
            path,
            enabled,
            server: false,
            debounce: Debounce::default(),
            seen: None,
            saved: None,
            next_check: None,
            skipped: false,
        }
    }

    /// From now on the state goes to the session server (WP-SS6, D-SS-10, D-SS-33).
    pub(crate) fn use_server(&mut self) {
        self.server = true;
        self.saved = None;
    }

    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        if self.enabled && !enabled {
            self.debounce.flush();
            self.skipped = false;
        }
        self.enabled = enabled;
    }

    /// Looks for a change at `now` (throttled); `snap` builds the current state.
    pub(crate) fn observe(&mut self, now: Instant, snap: impl FnOnce() -> Session) {
        if !self.enabled {
            return;
        }
        if self.next_check.is_some_and(|t| now < t) {
            self.skipped = true;
            return;
        }
        self.next_check = Some(now + CHECK_EVERY);
        self.skipped = false;
        let s = snap();
        if self.seen.as_ref() != Some(&s) {
            self.seen = Some(s);
            self.debounce.mark(now);
        }
    }

    /// Writes the state when the debounce has run out. Returns whether it wrote.
    pub(crate) fn poll(&mut self, now: Instant, snap: impl FnOnce() -> Session) -> bool {
        if !self.enabled || !self.debounce.poll(now) {
            return false;
        }
        self.write(&snap())
    }

    /// Quit: writes the current state (when it differs from the file) and drops any pending
    /// debounce.
    pub(crate) fn flush(&mut self, snap: impl FnOnce() -> Session) -> bool {
        if !self.enabled {
            return false;
        }
        self.debounce.flush();
        self.write(&snap())
    }

    /// When the event loop must wake up: the debounce deadline, or the owed change check.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        if !self.enabled {
            return None;
        }
        let owed = self.skipped.then_some(self.next_check).flatten();
        [self.debounce.deadline(), owed].into_iter().flatten().min()
    }

    /// Whether the file the saver keeps holds at least one window: what this saver wrote last,
    /// else what an earlier run left (read only when a state without windows asks).
    fn disk_has_windows(&self, path: &Path) -> bool {
        match &self.saved {
            Some(saved) => !saved.windows.is_empty(),
            None => Session::load(path).is_some_and(|s| !s.windows.is_empty()),
        }
    }

    fn write(&mut self, s: &Session) -> bool {
        if self.server {
            return self.put(s);
        }
        let Some(path) = &self.path else {
            return false;
        };
        self.seen = Some(s.clone());
        if self.saved.as_ref() == Some(s) {
            return false;
        }
        if s.windows.is_empty() && !should_write(s, self.disk_has_windows(path)) {
            tracing::debug!("session: no windows, the saved layout is kept");
            return false;
        }
        match s.save(path) {
            Ok(()) => {
                tracing::debug!(path = %path.display(), windows = s.windows.len(), "session saved");
                self.saved = Some(s.clone());
                true
            }
            Err(e) => {
                tracing::warn!(error = %e, path = %path.display(), "session: cannot save");
                false
            }
        }
    }
}

impl Saver {
    /// Session mode: the same rules as the file (nothing unchanged, a state without windows
    /// never replaces one with windows), then `Model.Put`.
    fn put(&mut self, s: &Session) -> bool {
        self.seen = Some(s.clone());
        if self.saved.as_ref() == Some(s) {
            return false;
        }
        let had_windows = self.saved.as_ref().is_some_and(|w| !w.windows.is_empty());
        if s.windows.is_empty() && !should_write(s, had_windows) {
            return false;
        }
        if crate::mux_link::put_model(s) {
            tracing::debug!(
                windows = s.windows.len(),
                "session: model sent to the server"
            );
            self.saved = Some(s.clone());
            true
        } else {
            false
        }
    }
}

/// Whether `snapshot` goes to the file (D-APP-SESSION-KEEP-1): a state without windows (the
/// last window was closed, or Quit came after it) never replaces a file that holds windows, so
/// a Dock reopen or a relaunch restores the last layout.
#[must_use]
pub(crate) fn should_write(snapshot: &Session, existing_has_windows: bool) -> bool {
    !snapshot.windows.is_empty() || !existing_has_windows
}

/// The session of the open windows, oldest window first (the lowest id). Each window comes as
/// `Model::session_window` captured it: its tabs, its panes' profile, folder and name, and its
/// spaces (FR-SB-3).
pub(crate) fn capture(mut windows: Vec<(WindowId, WindowState)>) -> Session {
    windows.sort_by_key(|(id, _)| *id);
    Session::new(windows.into_iter().map(|(_, w)| w).collect())
}

/// Reads the saved session and builds its windows with ids from the app's counter. `None`
/// (logged) when there is nothing usable: missing, corrupt, another version, empty. The repair
/// warnings of one restore are logged in one line.
pub(crate) fn load_restored(path: &Path) -> Option<Restored> {
    restore_doc(&Session::load(path)?)
}

/// Builds the windows of `session` (the file's, or the session server's document, WP-SS6) with
/// ids from the app's counter; `None` (logged) when nothing is usable.
pub(crate) fn restore_doc(session: &Session) -> Option<Restored> {
    let restored = session.restore_with(crate::layout::model::alloc_id);
    if let Some(r) = &restored
        && !r.warnings.is_empty()
    {
        tracing::warn!(problems = %r.warnings.join("; "), "session: repaired on load");
    }
    if restored.is_none() {
        tracing::warn!("session: nothing usable to restore, starting fresh");
    }
    restored
}

/// Moves a session file this build cannot read (damaged, or written by a newer build) to
/// `session.json.bad` next to it, replacing an older one, so the saver's next write does not
/// destroy it. A missing file, a file that reads, and anything that is not a regular file are
/// left alone. Returns the new path when the file was moved.
pub(crate) fn keep_unreadable(path: &Path) -> Option<PathBuf> {
    if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) || Session::load(path).is_some()
    {
        return None;
    }
    let mut name = path.file_name()?.to_owned();
    name.push(".bad");
    let kept = path.with_file_name(name);
    match std::fs::rename(path, &kept) {
        Ok(()) => {
            tracing::warn!(kept = %kept.display(), "session: unreadable file kept aside");
            Some(kept)
        }
        Err(e) => {
            tracing::warn!(error = %e, "session: cannot keep the unreadable file aside");
            None
        }
    }
}

/// Whether a restore left a saved window behind: fewer windows opened than the file holds
/// (bugfix-1 D-BF1-24).
#[must_use]
pub(crate) fn restore_incomplete(opened: usize, saved: usize) -> bool {
    opened < saved
}

/// Keeps a copy of the session file ([`keep_copy`]) when it holds more windows than the `opened`
/// ones the restore brought back. A file without windows has nothing to lose and is not copied
/// (bugfix-1 D-BF1-24).
pub(crate) fn keep_if_incomplete(path: &Path, opened: usize) -> Option<PathBuf> {
    let saved = Session::load(path)?.windows.len();
    if restore_incomplete(opened, saved) {
        keep_copy(path)
    } else {
        None
    }
}

/// Copies the session file to `session.json.bad` next to it, replacing an older one (the one
/// generation of [`keep_unreadable`]), so the saver's next write does not destroy a layout the
/// restore could not bring back in full. Only a regular file is copied. Returns the copy's path.
pub(crate) fn keep_copy(path: &Path) -> Option<PathBuf> {
    if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut name = path.file_name()?.to_owned();
    name.push(".bad");
    let kept = path.with_file_name(name);
    let mut part = kept.clone().into_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    match std::fs::copy(path, &part).and_then(|_| std::fs::rename(&part, &kept)) {
        Ok(()) => {
            tracing::warn!(kept = %kept.display(), "session: not fully restored, a copy is kept");
            Some(kept)
        }
        Err(e) => {
            tracing::warn!(error = %e, "session: cannot keep a copy of the file");
            None
        }
    }
}

/// The folder a restored pane starts in: the saved one when it is still a directory, else the
/// home folder (`None` keeps the default of the pty when there is no home either).
pub(crate) fn restore_cwd(saved: Option<&str>) -> Option<PathBuf> {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|h| h.is_absolute())
    };
    match saved.map(PathBuf::from) {
        Some(p) if p.is_absolute() && p.is_dir() => Some(p),
        Some(p) => {
            tracing::warn!(path = %p.display(), "session: folder is gone, using the home folder");
            home()
        }
        None => home(),
    }
}

/// A pane's folder for the session file: the OSC 7 report when it names a local absolute
/// path, else the current directory of its foreground process.
pub(crate) fn pane_cwd(term: &Terminal, local_hosts: &[String]) -> Option<String> {
    local_path(term.cwd(), local_hosts)
        .or_else(|| process_cwd(term))
        .map(|p| p.to_string_lossy().into_owned())
}

/// The local absolute path of an OSC 7 report (`host`, `path`).
pub(crate) fn local_path(
    reported: Option<(Option<String>, String)>,
    local_hosts: &[String],
) -> Option<PathBuf> {
    let (host, path) = reported?;
    let local = host
        .as_deref()
        .is_none_or(|h| h.is_empty() || h == "localhost" || local_hosts.iter().any(|l| l == h));
    let path = PathBuf::from(path);
    (local && path.is_absolute() && !path.as_os_str().to_string_lossy().contains('\0'))
        .then_some(path)
}

/// Current directory of the pane's foreground process (the shell when idle).
pub(crate) fn process_cwd(term: &Terminal) -> Option<PathBuf> {
    let pid = term.foreground_job().or_else(|| term.child_pid())?;
    inkterm_macos::macos::process_cwd(pid)
}

/// The window's frame in logical points: outer position and inner size.
pub(crate) fn window_frame(window: &WinitWindow) -> Option<Frame> {
    let scale = window.scale_factor();
    let pos = window.outer_position().ok()?;
    let size = window.inner_size();
    let f = Frame {
        x: f64::from(pos.x) / scale,
        y: f64::from(pos.y) / scale,
        width: f64::from(size.width) / scale,
        height: f64::from(size.height) / scale,
    };
    f.is_valid().then_some(f)
}

/// The visible screens in logical points, the primary one first.
fn screens(el: &ActiveEventLoop) -> Vec<Frame> {
    let primary = el.primary_monitor();
    let mut monitors: Vec<_> = primary.iter().cloned().collect();
    monitors.extend(
        el.available_monitors()
            .filter(|m| Some(m) != primary.as_ref()),
    );
    monitors
        .iter()
        .map(|m| {
            let scale = m.scale_factor();
            let pos = m.position().to_logical::<f64>(scale);
            let size = m.size().to_logical::<f64>(scale);
            Frame {
                x: pos.x,
                y: pos.y,
                width: size.width,
                height: size.height,
            }
        })
        .collect()
}

/// Moves and sizes `window` to the saved `frame`, kept on a visible screen, and enters full
/// screen when it was in it.
pub(crate) fn apply_frame(
    el: &ActiveEventLoop,
    window: &WinitWindow,
    frame: Option<Frame>,
    fullscreen: bool,
) {
    if let Some(f) = frame.filter(Frame::is_valid) {
        let f = clamp_frame(f, &screens(el));
        window.set_outer_position(LogicalPosition::new(f.x, f.y));
        let _ = window.request_inner_size(LogicalSize::new(f.width, f.height));
    }
    if fullscreen {
        window.set_fullscreen(Some(Fullscreen::Borderless(None)));
    }
}

fn overlap(a: &Frame, b: &Frame) -> f64 {
    let w = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let h = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
}

/// `f` moved and shrunk to lie on a screen: the one it overlaps most, else the first (the
/// primary one). Without screens it is returned as is.
pub(crate) fn clamp_frame(f: Frame, screens: &[Frame]) -> Frame {
    let Some(first) = screens.first() else {
        return f;
    };
    let mut best = first;
    let mut best_area = overlap(&f, first);
    for s in &screens[1..] {
        let area = overlap(&f, s);
        if area > best_area {
            best = s;
            best_area = area;
        }
    }
    let width = f.width.min(best.width).max(MIN_SIZE.min(best.width));
    let height = f
        .height
        .min((best.height - TITLE_ALLOWANCE).max(MIN_SIZE))
        .max(MIN_SIZE.min(best.height));
    let x = f.x.clamp(best.x, (best.x + best.width - width).max(best.x));
    let y = f.y.clamp(
        best.y,
        (best.y + best.height - height - TITLE_ALLOWANCE).max(best.y),
    );
    Frame {
        x,
        y,
        width,
        height,
    }
}

/// D-SS-39 / D-SS-88: sessions of an older Inkterm run. Asks **Restart Sessions** or
/// **Later**, then for Restart the end-sessions confirmation; `true` only when both say so.
/// Nothing is sent to the older server before that (AC-8.2).
pub(crate) fn ask_restart_old_sessions() -> bool {
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertStyle};
    use objc2_foundation::{MainThreadMarker, NSString};
    // e2e runs answer by `INKTERM_E2E_OLD_SERVER` (`restart` / `later`) and report it; a hidden
    // run cannot click an alert.
    #[cfg(feature = "e2e-hooks")]
    if let Ok(answer) = std::env::var("INKTERM_E2E_OLD_SERVER") {
        eprintln!("window e2e: old server prompt answer={answer}");
        return answer == "restart";
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let ask = |message: &str, info: &str, yes: &str, no: &str, style: NSAlertStyle| {
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(style);
        alert.setMessageText(&NSString::from_str(message));
        alert.setInformativeText(&NSString::from_str(info));
        let _ = alert.addButtonWithTitle(&NSString::from_str(yes));
        let _ = alert.addButtonWithTitle(&NSString::from_str(no));
        alert.runModal() == NSAlertFirstButtonReturn
    };
    ask(
        "Sessions are running on an older Inkterm.",
        "Restart them to finish the update. Later keeps them running and opens a window \
         without them.",
        "Restart Sessions",
        "Later",
        NSAlertStyle::Informational,
    ) && ask(
        "End all sessions?",
        "The programs running in them end. The windows, tabs and folders come back, and \
         coding agents with Claude resume start again.",
        "End Sessions",
        "Cancel",
        NSAlertStyle::Warning,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::geom::Direction::{Down, Right};
    use crate::layout::session::PaneState;
    use crate::layout::session::testing::{Ids, capture_stored};
    use crate::layout::tab::Viewport;
    use crate::layout::tree::PaneId;
    use crate::layout::window::StoredWindow;
    use inkterm_workspace::session::Captured;
    use std::collections::HashMap;
    use std::os::unix::fs::PermissionsExt as _;

    fn scratch(tag: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("inkterm-glue-{tag}-"))
            .tempdir()
            .unwrap()
    }

    /// Two windows, five tabs, nested splits, a rename, a zoom, frames and full screen.
    fn two_windows() -> Vec<StoredWindow> {
        let v = Viewport::new(1200.0, 800.0, 2.0);
        let mut ids = Ids::default();
        let mut t1 = ids.tab();
        ids.split(&mut t1, Right, &v);
        ids.split(&mut t1, Down, &v);
        ids.split(&mut t1, Right, &v);
        assert!(t1.resize(crate::layout::geom::Direction::Left, 40.0, &v));
        let mut t2 = ids.tab();
        ids.split(&mut t2, Down, &v);
        t2.set_title(Some("logs"));
        let t3 = ids.tab();
        let w1 = ids.window(vec![t1, t2, t3], 1);
        let mut t4 = ids.tab();
        ids.split(&mut t4, Down, &v);
        let t5 = ids.tab();
        let mut w2 = ids.window(vec![t4, t5], 1);
        w2.frame = Some(Frame {
            x: 1440.0,
            y: 25.0,
            width: 900.0,
            height: 600.0,
        });
        w2.fullscreen = true;
        vec![w1, w2]
    }

    fn info(p: PaneId) -> PaneState {
        PaneState {
            profile: None,
            cwd: Some(format!("/Users/me/project-{}", p.0)),
            name: None,
            key: None,
            ..PaneState::default()
        }
    }

    #[test]
    fn t_layout_session_2w_5t_nested_round_trip() {
        let ws = two_windows();
        // The sidebar of each window as the app builds it: one space per window here.
        let sidebars: HashMap<WindowId, Captured> = ws
            .iter()
            .map(|w| {
                let shown = w.active_tab().map(|t| t.id);
                let sidebar = crate::layout::space::sidebar_from_tabs(w.tabs(), shown).unwrap();
                (w.id, sidebar.capture())
            })
            .collect();
        let s1 = capture_stored(&ws, info, |id| sidebars.get(&id).cloned());
        assert_eq!(s1.windows.len(), 2);
        assert_eq!(s1.windows.iter().map(|w| w.tabs.len()).sum::<usize>(), 5);
        let tmp = scratch("roundtrip");
        let dir = tmp.path().to_path_buf();
        let path = dir.join("Inkterm").join("session.json");
        s1.save(&path).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);

        // Restore with ids from a counter that starts far above the originals, as the app's
        // process-wide counter does: no id of the restored panes repeats.
        let mut next = 1_000;
        let loaded = Session::load(&path).unwrap();
        let restored = loaded
            .restore_with(|| {
                next += 1;
                next
            })
            .unwrap();
        assert_eq!(restored.windows.len(), 2);
        assert!(restored.panes.iter().all(|(id, _)| id.0 > 1_000));
        let by_id: HashMap<PaneId, PaneState> = restored.panes.iter().cloned().collect();
        let windows = restored
            .windows
            .iter()
            .map(|w| {
                let state = WindowState::capture(
                    w.frame,
                    w.fullscreen,
                    w.tabs(),
                    restored.sidebars[&w.id].capture(),
                    |p| by_id[&p].clone(),
                );
                (w.id, state)
            })
            .collect();
        let s2 = capture(windows);
        assert_eq!(s2, s1, "layout, sizes, folders, frames survive");
    }

    #[test]
    fn t_layout_restore_missing_cwd_falls_back_home() {
        let tmp = scratch("cwd");
        let dir = tmp.path().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        // An existing folder is kept.
        assert_eq!(restore_cwd(dir.to_str()), Some(dir.clone()));
        // A missing folder, a file and a relative path fall back to home.
        assert_eq!(restore_cwd(Some("/definitely/not/here")), home);
        let file = dir.join("f");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(restore_cwd(file.to_str()), home);
        assert_eq!(restore_cwd(Some("relative/dir")), home);
        assert_eq!(restore_cwd(None), home);
    }

    #[test]
    fn t_layout_debounce_1s_and_write_on_quit() {
        let tmp = scratch("debounce");
        let dir = tmp.path().to_path_buf();
        let path = dir.join("session.json");
        let ws = two_windows();
        let s1 = capture_stored(&ws, info, |_| None);
        let mut s2 = s1.clone();
        s2.windows.pop();
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut saver = Saver::new(Some(path.clone()), true);

        // The first look arms the write one second later; nothing is on disk before.
        saver.observe(ms(0), || s1.clone());
        assert_eq!(saver.deadline(), Some(ms(1000)));
        assert!(!saver.poll(ms(999), || s1.clone()));
        assert!(!path.exists());
        assert!(saver.poll(ms(1000), || s1.clone()));
        assert_eq!(Session::load(&path).unwrap(), s1);
        assert_eq!(saver.deadline(), None);

        // No change: nothing is armed. A change inside the throttle window is owed a check.
        saver.observe(ms(1300), || s1.clone());
        assert_eq!(saver.deadline(), None);
        saver.observe(ms(1400), || s2.clone());
        assert_eq!(saver.deadline(), Some(ms(1550)), "check owed, not lost");
        saver.observe(ms(1550), || s2.clone());
        assert_eq!(saver.deadline(), Some(ms(2550)));
        assert_eq!(Session::load(&path).unwrap(), s1, "not written yet");

        // Quit writes at once, before the debounce ran out, and clears the pending write.
        assert!(saver.flush(|| s2.clone()));
        assert_eq!(Session::load(&path).unwrap(), s2);
        assert_eq!(saver.deadline(), None);
        assert!(!saver.poll(ms(9999), || s2.clone()));
        // Writing the same state again does nothing.
        assert!(!saver.flush(|| s2.clone()));

        // Disabled (`window.restore = false`, `-e`, automation): never writes.
        let off = dir.join("off.json");
        let mut saver = Saver::new(Some(off.clone()), false);
        saver.observe(ms(0), || s1.clone());
        assert!(!saver.poll(ms(5000), || s1.clone()));
        assert!(!saver.flush(|| s1.clone()));
        assert!(!off.exists());
    }

    #[test]
    fn an_unreadable_session_file_is_kept_aside() {
        let dir = scratch("bad");
        let path = dir.path().join("session.json");
        let kept = dir.path().join("session.json.bad");
        // No file, and a file that reads: nothing moves.
        assert_eq!(keep_unreadable(&path), None);
        capture(Vec::new()).save(&path).unwrap();
        assert_eq!(keep_unreadable(&path), None);
        assert!(path.exists() && !kept.exists());
        // A newer version and a damaged file move, the second over the first.
        for bytes in [&br#"{"version": 99, "windows": []}"#[..], &b"{\"vers"[..]] {
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(keep_unreadable(&path), Some(kept.clone()));
            assert!(!path.exists());
            assert_eq!(std::fs::read(&kept).unwrap(), bytes);
        }
        // A symlink is not a regular file: left alone.
        std::os::unix::fs::symlink(&kept, &path).unwrap();
        assert_eq!(keep_unreadable(&path), None);
        assert!(std::fs::symlink_metadata(&path).is_ok());
    }

    #[test]
    fn a_session_that_is_not_fully_restored_is_kept_as_a_copy() {
        assert!(restore_incomplete(0, 1));
        assert!(restore_incomplete(1, 2));
        assert!(!restore_incomplete(2, 2));
        assert!(!restore_incomplete(0, 0));
        let dir = scratch("copy");
        let path = dir.path().join("session.json");
        let kept = dir.path().join("session.json.bad");
        // No file: nothing to copy.
        assert_eq!(keep_copy(&path), None);
        // The file stays and the copy has its bytes; a second copy replaces the first.
        for bytes in [&b"first"[..], &b"second"[..]] {
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(keep_copy(&path), Some(kept.clone()));
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            assert_eq!(std::fs::read(&kept).unwrap(), bytes);
        }
        assert!(!dir.path().join("session.json.bad.part").exists());
        // The guard: a copy only when the file holds more windows than came back.
        std::fs::remove_file(&kept).unwrap();
        std::fs::write(&path, br#"{"version": 1, "windows": []}"#).unwrap();
        assert_eq!(keep_if_incomplete(&path, 0), None);
        let one = br#"{"version": 1, "windows": [{"tabs": []}]}"#;
        std::fs::write(&path, one).unwrap();
        assert_eq!(keep_if_incomplete(&path, 1), None);
        assert!(!kept.exists());
        assert_eq!(keep_if_incomplete(&path, 0), Some(kept.clone()));
        assert_eq!(std::fs::read(&kept).unwrap(), one);
        // A file that does not read is not this guard's: `keep_unreadable` moves it.
        std::fs::write(&path, b"{").unwrap();
        assert_eq!(keep_if_incomplete(&path, 0), None);
    }

    #[test]
    fn t_session_should_write_decision() {
        let full = capture_stored(&two_windows(), info, |_| None);
        let empty = Session::new(Vec::new());
        assert!(empty.windows.is_empty());
        assert!(should_write(&full, true));
        assert!(should_write(&full, false));
        assert!(should_write(&empty, false), "nothing to lose");
        assert!(!should_write(&empty, true), "never over a non-empty file");
    }

    #[test]
    fn t_session_zero_windows_never_overwrites_a_layout() {
        let tmp = scratch("keep");
        let path = tmp.path().join("session.json");
        let full = capture_stored(&two_windows(), info, |_| None);
        let empty = Session::new(Vec::new());
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);

        // Last window closed (red X, Cmd+W): the debounced write keeps the layout.
        let mut saver = Saver::new(Some(path.clone()), true);
        saver.observe(ms(0), || full.clone());
        assert!(saver.poll(ms(1000), || full.clone()));
        saver.observe(ms(1500), || empty.clone());
        assert!(!saver.poll(ms(2600), || empty.clone()));
        assert_eq!(Session::load(&path).unwrap(), full);
        // Cmd+Q afterwards: the exit flush with zero windows keeps it too.
        assert!(!saver.flush(|| empty.clone()));
        assert_eq!(Session::load(&path).unwrap(), full);

        // A relaunch (fresh saver, file from the earlier run) that quits with no window.
        let mut next_run = Saver::new(Some(path.clone()), true);
        assert!(!next_run.flush(|| empty.clone()));
        assert_eq!(Session::load(&path).unwrap(), full);

        // A normal quit with windows still writes.
        let mut changed = full.clone();
        changed.windows.pop();
        assert!(next_run.flush(|| changed.clone()));
        assert_eq!(Session::load(&path).unwrap(), changed);

        // No file yet: an empty state may be written.
        let fresh = tmp.path().join("fresh.json");
        let mut saver = Saver::new(Some(fresh.clone()), true);
        assert!(saver.flush(|| empty.clone()));
        assert!(fresh.exists());
    }

    #[test]
    fn frames_are_clamped_to_a_visible_screen() {
        let main = Frame {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        };
        let side = Frame {
            x: 1440.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let on = |x, y, w, h| Frame {
            x,
            y,
            width: w,
            height: h,
        };
        // Inside a screen: unchanged.
        let f = on(100.0, 100.0, 800.0, 600.0);
        assert_eq!(clamp_frame(f, &[main, side]), f);
        // On a screen that is gone (far right): moved to the primary one.
        let c = clamp_frame(on(5000.0, 300.0, 800.0, 600.0), &[main]);
        assert!(c.x + c.width <= 1440.0 && c.x >= 0.0);
        // Larger than the screen: shrunk.
        let c = clamp_frame(on(0.0, 0.0, 4000.0, 3000.0), &[main]);
        assert!(c.width <= 1440.0 && c.height <= 900.0 - TITLE_ALLOWANCE);
        // Mostly on the second screen: stays there.
        let c = clamp_frame(on(1500.0, 50.0, 900.0, 700.0), &[main, side]);
        assert_eq!(c, on(1500.0, 50.0, 900.0, 700.0));
        // Above the screen: pulled down.
        assert!(clamp_frame(on(10.0, -500.0, 800.0, 600.0), &[main]).y >= 0.0);
        // No screens: untouched.
        assert_eq!(clamp_frame(f, &[]), f);
    }

    #[test]
    fn osc7_paths_must_be_local_and_absolute() {
        let hosts = vec!["mac.local".to_owned()];
        let rep = |h: Option<&str>, p: &str| Some((h.map(str::to_owned), p.to_owned()));
        assert_eq!(
            local_path(rep(None, "/a/b"), &hosts),
            Some(PathBuf::from("/a/b"))
        );
        assert_eq!(
            local_path(rep(Some("mac.local"), "/a"), &hosts),
            Some(PathBuf::from("/a"))
        );
        assert_eq!(local_path(rep(Some("remote"), "/a"), &hosts), None);
        assert_eq!(local_path(rep(None, "rel"), &hosts), None);
        assert_eq!(local_path(None, &hosts), None);
    }
}
