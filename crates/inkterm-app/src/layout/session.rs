//! Session restore (FR-WIN-2): windows (frame, fullscreen), tabs (title override), split
//! layout with ratios, per-pane profile and cwd. No scrollback (Q6).
//!
//! Written atomically (temp file + rename, file 0600, directory 0700) to
//! `~/Library/Application Support/Inkterm/session.json`, debounced by 1 s ([`Debounce`]) and
//! on quit. Loading never panics: a missing, unreadable, oversized, corrupt or other-version
//! file is ignored with a warning and the app starts fresh.

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use std::collections::HashMap;

use inkterm_workspace::session::Captured;
use inkterm_workspace::{PaneRef, Sidebar, SpacesSession, TabRef};
use serde::{Deserialize, Serialize};

use super::geom::Axis;
use super::tab::{Tab, TabId, sanitise_title};
use super::tree::{Node, PaneId, Split, SplitTree};
use super::window::{Frame, StoredWindow, WindowId};

/// Format version; a file with another version is ignored.
pub const SESSION_VERSION: u32 = 1;
/// Larger files are not read.
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// A session with more panes than this is ignored (each pane spawns a shell).
pub const MAX_PANES: usize = 256;
/// Deeper split trees are ignored.
pub const MAX_DEPTH: usize = 32;
/// Session write debounce (FR-WIN-2).
pub const DEBOUNCE: Duration = Duration::from_secs(1);

/// The saved state of all windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub version: u32,
    pub windows: Vec<WindowState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    #[serde(default)]
    pub frame: Option<Frame>,
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(default)]
    pub active_tab: usize,
    /// The spaces, the shown space and the sidebar state (FR-SB-3). Flattened beside `tabs`:
    /// a file without these keys reads as one space with every tab, and an older build ignores
    /// them and keeps every tab and `active_tab`.
    #[serde(flatten)]
    pub spaces: SpacesSession,
    pub tabs: Vec<TabState>,
    /// Closed with the red X in session mode: hidden, its sessions running (D-SS-41). A
    /// launch shows every window again (D-SS-43), so a restore never reads it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabState {
    /// Title override (rename); absent when the tab uses the automatic title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Index of the focused pane in tree order.
    #[serde(default)]
    pub focused: usize,
    #[serde(default)]
    pub zoomed: bool,
    pub layout: NodeState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NodeState {
    Pane(PaneState),
    Split {
        axis: Axis,
        ratios: Vec<f64>,
        children: Vec<NodeState>,
    },
}

/// What a restored pane is started with. Never terminal contents (Q6).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PaneState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Working directory as last reported (OSC 7 or the process cwd). The caller checks
    /// that it still exists before spawning in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// The pane's name override (FR-SB-2). Absent when the name is automatic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The session server's key of the pane (D-SS-31): a relaunch attaches to it. Absent for
    /// panes of a monolithic run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<u64>,
    /// The host of the pane (FR-HOST-10), by its id in `hosts.toml`. A build without hosts ignores
    /// it and restores a shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// The connect folder of a host pane, so that a launch can tell it from a leftover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect: Option<String>,
}

/// The restored windows and the panes the caller must spawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Restored {
    /// The windows in the saved order, each with its tabs in flat order.
    pub windows: Vec<StoredWindow>,
    pub panes: Vec<(PaneId, PaneState)>,
    /// The sidebar of each restored window (its spaces, shown tab and overrides), keyed by the
    /// window. Built by the crate's restore; the caller installs it in the window's model.
    pub sidebars: HashMap<WindowId, Sidebar>,
    /// At most one diagnostic for the whole restore (repaired indices, cut panes).
    pub warnings: Vec<String>,
}

fn capture_node(node: &Node, info: &impl Fn(PaneId) -> PaneState) -> NodeState {
    match node {
        Node::Leaf(p) => NodeState::Pane(info(*p)),
        Node::Split(s) => NodeState::Split {
            axis: s.axis(),
            ratios: s.ratios().to_vec(),
            children: s.children().iter().map(|c| capture_node(c, info)).collect(),
        },
    }
}

impl WindowState {
    /// One window as the session keeps it: its `tabs` in flat order, the sidebar's capture
    /// (spaces, shown tab, overrides; FR-SB-3), and each pane's profile, folder and name from
    /// `info`.
    pub fn capture<'a>(
        frame: Option<Frame>,
        fullscreen: bool,
        tabs: impl IntoIterator<Item = &'a Tab>,
        captured: Captured,
        info: impl Fn(PaneId) -> PaneState,
    ) -> Self {
        Self {
            frame,
            fullscreen,
            active_tab: captured.active_tab,
            spaces: captured.session,
            tabs: tabs
                .into_iter()
                .map(|t| TabState {
                    title: t.title().map(str::to_owned),
                    focused: t
                        .panes()
                        .iter()
                        .position(|p| *p == t.focused())
                        .unwrap_or(0),
                    zoomed: t.is_zoomed(),
                    layout: capture_node(t.tree().root(), &info),
                })
                .collect(),
            hidden: false,
        }
    }
}

impl Session {
    /// The saved folder of the pane row with server key `key` (D-SS-5: a pane started again
    /// after a server crash falls back to it when the GUI knows no folder).
    #[must_use]
    pub fn row_cwd(&self, key: u64) -> Option<&str> {
        fn walk(node: &NodeState, key: u64, depth: usize) -> Option<&str> {
            match node {
                NodeState::Pane(p) => (p.key == Some(key)).then_some(p.cwd.as_deref()).flatten(),
                NodeState::Split { children, .. } if depth < MAX_DEPTH => {
                    children.iter().find_map(|c| walk(c, key, depth + 1))
                }
                NodeState::Split { .. } => None,
            }
        }
        self.windows
            .iter()
            .flat_map(|w| &w.tabs)
            .find_map(|t| walk(&t.layout, key, 0))
    }
}

fn count_panes(node: &NodeState, depth: usize) -> Option<usize> {
    match node {
        NodeState::Pane(_) => Some(1),
        NodeState::Split {
            children, ratios, ..
        } => {
            if depth >= MAX_DEPTH || children.is_empty() || children.len() != ratios.len() {
                return None;
            }
            children
                .iter()
                .try_fold(0usize, |acc, c| Some(acc + count_panes(c, depth + 1)?))
        }
    }
}

fn build_node(
    node: &NodeState,
    alloc: &mut dyn FnMut() -> u64,
    panes: &mut Vec<(PaneId, PaneState)>,
) -> Option<Node> {
    match node {
        NodeState::Pane(state) => {
            let id = PaneId(alloc());
            let state = PaneState {
                profile: state
                    .profile
                    .as_deref()
                    .and_then(|p| sanitise_title(Some(p))),
                cwd: state
                    .cwd
                    .clone()
                    .filter(|c| !c.is_empty() && !c.contains('\0')),
                name: state.name.as_deref().and_then(|n| sanitise_title(Some(n))),
                key: state.key,
                host: state
                    .host
                    .clone()
                    .filter(|h| inkterm_config::hosts::valid_id(h)),
                connect: crate::hosts::checked_nonce(state.connect.as_deref()),
            };
            panes.push((id, state));
            Some(Node::Leaf(id))
        }
        NodeState::Split {
            axis,
            ratios,
            children,
        } => {
            let children = children
                .iter()
                .map(|c| build_node(c, alloc, panes))
                .collect::<Option<Vec<_>>>()?;
            Split::new(*axis, children, ratios.clone()).map(Node::Split)
        }
    }
}

/// The sidebar of a window whose saved spaces do not match its tabs: one space holding `kept` in
/// order, showing the tab at flat index `active` (the fallback of [`Session::restore`]).
fn single_space_sidebar(
    kept: &[(TabRef, Vec<PaneRef>)],
    active: usize,
) -> inkterm_workspace::session::Restored {
    Sidebar::restore(kept, &SpacesSession::default(), active)
}

impl Session {
    /// The session of `windows`, in the given order.
    pub fn new(windows: Vec<WindowState>) -> Self {
        Self {
            version: SESSION_VERSION,
            windows,
        }
    }

    /// Build the windows with fresh ids from a counter of its own (1, 2, ...). Invalid tabs
    /// (bad split shape, too deep) are skipped, windows without tabs are dropped; `None` when
    /// nothing is left or the session has more than [`MAX_PANES`] panes.
    pub fn restore(&self) -> Option<Restored> {
        let mut next = 0u64;
        self.restore_inner(&mut || {
            next += 1;
            next
        })
    }

    /// As [`Self::restore`], with ids from `alloc` (the running app's process-wide counter,
    /// so restored panes never collide with panes opened later).
    pub fn restore_with(&self, mut alloc: impl FnMut() -> u64) -> Option<Restored> {
        self.restore_inner(&mut alloc)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one pass per window: placeholders keep the saved tab indices aligned (D-SB-ah)"
    )]
    fn restore_inner(&self, alloc: &mut dyn FnMut() -> u64) -> Option<Restored> {
        if self.version != SESSION_VERSION {
            return None;
        }
        let mut windows = Vec::new();
        let mut panes = Vec::new();
        let mut sidebars = HashMap::new();
        let mut warnings = Vec::new();
        let mut skipped = 0usize;
        let mut skipped_tabs = 0usize;
        for w in &self.windows {
            // One entry per saved tab, in the saved order, so the space indices of the session
            // address this list. A skipped tab keeps its place as a placeholder (D-SB-ah).
            let mut placeholders: Vec<(TabRef, Vec<PaneRef>)> = Vec::with_capacity(w.tabs.len());
            let mut tabs: Vec<(TabRef, Tab)> = Vec::new();
            let mut window_panes = Vec::new();
            for t in &w.tabs {
                let tab_id = TabId(alloc());
                let tab_ref = TabRef::new(tab_id.0);
                let Some(count) = count_panes(&t.layout, 0) else {
                    skipped_tabs += 1;
                    placeholders.push((tab_ref, Vec::new()));
                    continue;
                };
                if count > inkterm_workspace::space::MAX_PANES_PER_TAB
                    || window_panes.len() + count > inkterm_workspace::space::MAX_PANES_PER_WINDOW
                {
                    skipped_tabs += 1;
                    placeholders.push((tab_ref, Vec::new()));
                    continue;
                }
                if panes.len() + window_panes.len() + count > MAX_PANES {
                    skipped += count;
                    skipped_tabs += 1;
                    placeholders.push((tab_ref, Vec::new()));
                    continue;
                }
                let mut mine = Vec::new();
                let Some(tree) =
                    build_node(&t.layout, alloc, &mut mine).and_then(SplitTree::from_root)
                else {
                    skipped_tabs += 1;
                    placeholders.push((tab_ref, Vec::new()));
                    continue;
                };
                let order = tree.panes();
                let tab = Tab::from_parts(
                    tab_id,
                    tree,
                    order.get(t.focused).copied(),
                    t.zoomed,
                    t.title.as_deref(),
                );
                let tab_panes = mine.iter().map(|(p, _)| PaneRef::new(p.0)).collect();
                placeholders.push((tab_ref, tab_panes));
                tabs.push((tab_ref, tab));
                window_panes.extend(mine);
            }
            // The crate maps the saved space indices, drops the placeholders and applies its own
            // limits as a safety net. Its tab order is the order the window must keep.
            let mut restored = Sidebar::restore(&placeholders, &w.spaces, w.active_tab);
            let flat_now = restored.workspaces.flat_tabs();
            let agrees = restored.dropped_panes.is_empty()
                && flat_now.len() == tabs.len()
                && flat_now.iter().all(|f| tabs.iter().any(|(r, _)| r == f));
            if !agrees {
                // Not reached through the limits above, which already cut what the crate would
                // cut. If the spaces and the tabs still disagree, the window keeps its tabs in one
                // space rather than being dropped (FR-SB-3, D-SB-o); the diagnostic says so.
                let kept: Vec<(TabRef, Vec<PaneRef>)> = tabs
                    .iter()
                    .map(|(r, t)| (*r, t.panes().iter().map(|p| PaneRef::new(p.0)).collect()))
                    .collect();
                let saved_active = placeholders.get(w.active_tab).map(|(r, _)| *r);
                let active = kept
                    .iter()
                    .position(|(r, _)| Some(*r) == saved_active)
                    .unwrap_or(0);
                restored = single_space_sidebar(&kept, active);
                warnings.push(
                    "session: a window's tabs and spaces disagree; its tabs are kept in one space"
                        .to_owned(),
                );
            }
            let flat = restored.workspaces.flat_tabs();
            let mut ordered = Vec::with_capacity(flat.len());
            for tab_ref in &flat {
                if let Some(at) = tabs.iter().position(|(r, _)| r == tab_ref) {
                    ordered.push(tabs.swap_remove(at).1);
                }
            }
            if ordered.len() != flat.len() {
                warnings.push(
                    "session: a window's tabs could not be placed; window dropped".to_owned(),
                );
                continue;
            }
            let shown = restored.workspaces.shown_tab();
            let active = flat.iter().position(|t| Some(*t) == shown).unwrap_or(0);
            warnings.extend(restored.warnings.iter().cloned());
            if ordered.is_empty() {
                continue;
            }
            let mut win = StoredWindow::new(WindowId(alloc()), ordered, active);
            win.frame = w.frame.filter(Frame::is_valid);
            win.fullscreen = w.fullscreen;
            sidebars.insert(win.id, Sidebar::from_restored(&restored));
            windows.push(win);
            panes.extend(window_panes);
        }
        if skipped_tabs > 0 {
            tracing::warn!(
                skipped_tabs,
                skipped_panes = skipped,
                max_panes = MAX_PANES,
                "session: tabs skipped on restore (invalid layout or pane limits)"
            );
        }
        // One diagnostic line for the whole restore (the crate's rule, extended over windows).
        let warnings = match warnings.len() {
            0 => Vec::new(),
            1 => warnings,
            more => vec![format!("{} (and {} more)", warnings[0], more - 1)],
        };
        (!windows.is_empty()).then_some(Restored {
            windows,
            panes,
            sidebars,
            warnings,
        })
    }

    /// Serialise for disk.
    pub fn to_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec_pretty(self)
    }

    /// Parse; `None` (with a warning) for corrupt JSON or another version.
    pub fn from_json(bytes: &[u8]) -> Option<Self> {
        match serde_json::from_slice::<Self>(bytes) {
            Ok(s) if s.version == SESSION_VERSION => Some(s),
            Ok(s) => {
                tracing::warn!(version = s.version, "session: unsupported version, ignored");
                None
            }
            Err(e) => {
                tracing::warn!(error = %e, "session: corrupt file, ignored");
                None
            }
        }
    }

    /// Write atomically: the parent directory is created 0700, the data goes to a 0600
    /// temp file in it, is synced, and renamed over `path`.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let bytes = self.to_json().map_err(io::Error::other)?;
        write_atomic(path, &bytes)
    }

    /// Read `path`; `None` when it is missing or unusable (never panics).
    pub fn load(path: &Path) -> Option<Self> {
        // O_NOFOLLOW | O_NONBLOCK: a planted symlink is refused and a FIFO or device cannot
        // block the start; only a regular file is read.
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            Err(e) => {
                tracing::warn!(error = %e, path = %path.display(), "session: cannot open, ignored");
                return None;
            }
        };
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            tracing::warn!(path = %path.display(), "session: not a regular file, ignored");
            return None;
        }
        let mut bytes = Vec::new();
        if let Err(e) = file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes) {
            tracing::warn!(error = %e, "session: cannot read, ignored");
            return None;
        }
        if bytes.len() as u64 > MAX_FILE_BYTES {
            tracing::warn!(max = MAX_FILE_BYTES, "session: file too large, ignored");
            return None;
        }
        Self::from_json(&bytes)
    }
}

/// `~/Library/Application Support/Inkterm/session.json`; `None` without an absolute `HOME`.
pub fn default_path() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    home.is_absolute()
        .then(|| home.join("Library/Application Support/Inkterm/session.json"))
}

/// Temp file + fsync + rename + directory fsync; file 0600, directory 0700.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "session path has no file name")
    })?;
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, Permissions::from_mode(0o700))?;
    let tmp = dir.join(format!(
        ".{}.tmp.{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    match fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let result = (|| {
        // create_new (O_EXCL) never follows a planted symlink.
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)?;
        File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Debounce with a caller-supplied clock: the first change arms a deadline `delay` later;
/// further changes do not push it back, so a steady stream of changes still saves once per
/// `delay`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Debounce {
    delay: Duration,
    due: Option<Instant>,
}

impl Default for Debounce {
    fn default() -> Self {
        Self::new(DEBOUNCE)
    }
}

impl Debounce {
    pub const fn new(delay: Duration) -> Self {
        Self { delay, due: None }
    }

    /// Something changed at `now`.
    pub fn mark(&mut self, now: Instant) {
        if self.due.is_none() {
            self.due = Some(now + self.delay);
        }
    }

    /// When the event loop should wake up to save.
    pub fn deadline(&self) -> Option<Instant> {
        self.due
    }

    pub fn is_pending(&self) -> bool {
        self.due.is_some()
    }

    /// True (once) when the deadline has passed: save now.
    pub fn poll(&mut self, now: Instant) -> bool {
        match self.due {
            Some(due) if now >= due => {
                self.due = None;
                true
            }
            _ => false,
        }
    }

    /// On quit: true when a save is pending; disarms.
    pub fn flush(&mut self) -> bool {
        self.due.take().is_some()
    }
}

/// Hand-built windows for the session tests of the layout and of the session glue.
#[cfg(test)]
pub(crate) mod testing {
    use super::{Captured, PaneState, Session, WindowState};
    use crate::layout::geom::Direction;
    use crate::layout::tab::{Tab, TabId, Viewport};
    use crate::layout::tree::PaneId;
    use crate::layout::window::{StoredWindow, WindowId};
    use inkterm_workspace::SpacesSession;

    /// Ids for hand-built tabs, panes and windows: 1, 2, ...
    #[derive(Default)]
    pub(crate) struct Ids(u64);

    impl Ids {
        pub(crate) fn next(&mut self) -> u64 {
            self.0 += 1;
            self.0
        }

        /// A tab of one pane.
        pub(crate) fn tab(&mut self) -> Tab {
            let pane = PaneId(self.next());
            Tab::new(TabId(self.next()), pane)
        }

        /// Splits the focused pane of `tab`; the new pane is focused.
        pub(crate) fn split(&mut self, tab: &mut Tab, dir: Direction, v: &Viewport) -> PaneId {
            let pane = PaneId(self.next());
            assert!(tab.can_split(dir, v) && tab.split(dir, pane));
            pane
        }

        /// A window of `tabs` showing the tab at `active`.
        pub(crate) fn window(&mut self, tabs: Vec<Tab>, active: usize) -> StoredWindow {
            StoredWindow::new(WindowId(self.next()), tabs, active)
        }
    }

    /// The session of `windows`. `spaces` gives a window's sidebar capture; `None` saves the
    /// window as a build before spaces did (no space fields, the window's shown tab).
    pub(crate) fn capture_stored(
        windows: &[StoredWindow],
        info: impl Fn(PaneId) -> PaneState,
        spaces: impl Fn(WindowId) -> Option<Captured>,
    ) -> Session {
        let windows = windows
            .iter()
            .map(|w| {
                let captured = spaces(w.id).unwrap_or(Captured {
                    session: SpacesSession::default(),
                    active_tab: w.active_index(),
                });
                WindowState::capture(w.frame, w.fullscreen, w.tabs(), captured, &info)
            })
            .collect();
        Session::new(windows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_workspace::{SidebarState, SpaceState};

    fn scratch(tag: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("inkterm-sess-{tag}-"))
            .tempdir()
            .unwrap()
    }

    fn row(panes: usize) -> TabState {
        TabState {
            title: None,
            focused: 0,
            zoomed: false,
            layout: NodeState::Split {
                axis: Axis::X,
                ratios: vec![1.0 / panes as f64; panes],
                children: (0..panes)
                    .map(|_| NodeState::Pane(PaneState::default()))
                    .collect(),
            },
        }
    }

    /// D-SS-5: a pane started again after a server crash finds its saved folder by key, in a
    /// nested split of any window.
    #[test]
    fn a_row_folder_is_found_by_key_in_nested_splits() {
        let pane = |key: u64, cwd: Option<&str>| {
            NodeState::Pane(PaneState {
                key: Some(key),
                cwd: cwd.map(str::to_owned),
                ..PaneState::default()
            })
        };
        let mut tab = row(1);
        tab.layout = NodeState::Split {
            axis: Axis::X,
            ratios: vec![0.5, 0.5],
            children: vec![
                pane(1, Some("/a")),
                NodeState::Split {
                    axis: Axis::Y,
                    ratios: vec![0.5, 0.5],
                    children: vec![pane(2, None), pane(3, Some("/c"))],
                },
            ],
        };
        let window = |tabs| WindowState {
            frame: None,
            fullscreen: false,
            hidden: false,
            active_tab: 0,
            spaces: SpacesSession::default(),
            tabs,
        };
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![window(vec![row(1)]), window(vec![tab])],
        };
        assert_eq!(s.row_cwd(1), Some("/a"));
        assert_eq!(s.row_cwd(3), Some("/c"));
        assert_eq!(s.row_cwd(2), None);
        assert_eq!(s.row_cwd(9), None);
    }

    #[test]
    fn restore_caps_the_panes_of_a_window() {
        let max = inkterm_workspace::space::MAX_PANES_PER_WINDOW;
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![WindowState {
                frame: None,
                fullscreen: false,
                hidden: false,
                active_tab: 0,
                spaces: SpacesSession::default(),
                // Three full tabs and one of 12 fit (60 panes); a tab of 8 would pass the window
                // limit and is skipped; a small tab of 4 still fits (64).
                tabs: vec![row(16), row(16), row(16), row(12), row(8), row(4)],
            }],
        };
        // The session is under its overall cap; the window is over its own.
        let r = s.restore().unwrap();
        let w = &r.windows[0];
        assert_eq!(w.tabs().len(), 5);
        assert_eq!(r.panes.len(), max);
        // Another window of the same session has its own budget.
        let mut two = s.clone();
        two.windows.push(s.windows[0].clone());
        assert_eq!(two.restore().unwrap().panes.len(), 2 * max);
    }

    #[test]
    fn restore_keeps_windows_up_to_the_session_cap() {
        let max = inkterm_workspace::space::MAX_PANES_PER_WINDOW;
        let window = WindowState {
            frame: None,
            fullscreen: false,
            hidden: false,
            active_tab: 0,
            spaces: SpacesSession::default(),
            tabs: (0..max / 16).map(|_| row(16)).collect(),
        };
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![window; MAX_PANES / max + 1],
        };
        let r = s.restore().unwrap();
        assert_eq!(r.windows.len(), MAX_PANES / max);
        assert_eq!(r.panes.len(), MAX_PANES);
    }

    #[test]
    fn restore_counts_the_current_window_once_against_the_session_cap() {
        let win = |tabs| WindowState {
            frame: None,
            fullscreen: false,
            hidden: false,
            active_tab: 0,
            spaces: SpacesSession::default(),
            tabs,
        };
        // 250 panes in earlier windows (3 of 64, then 58), then a window of 4 + 2 panes: 256.
        let full = || win((0..4).map(|_| row(16)).collect());
        let mut windows = vec![full(); 3];
        windows.push(win(vec![row(16), row(16), row(16), row(10)]));
        windows.push(win(vec![row(4), row(2)]));
        let s = Session {
            version: SESSION_VERSION,
            windows,
        };
        let r = s.restore().unwrap();
        assert_eq!(r.panes.len(), MAX_PANES);
        assert_eq!(r.windows.last().unwrap().tabs().len(), 2);
    }

    /// A tab with one pane, with an optional title.
    fn leaf_tab(title: Option<&str>) -> TabState {
        TabState {
            title: title.map(str::to_owned),
            focused: 0,
            zoomed: false,
            layout: NodeState::Pane(PaneState::default()),
        }
    }

    /// Two spaces: "api" (tabs a, b; shown b; expanded) and an unnamed collapsed one (tabs
    /// c, d; shown d, which is the shown tab of the window). Tab d has three panes.
    fn two_spaces() -> Session {
        Session {
            version: SESSION_VERSION,
            windows: vec![WindowState {
                frame: None,
                fullscreen: false,
                hidden: false,
                active_tab: 3,
                spaces: SpacesSession {
                    spaces: vec![
                        SpaceState {
                            name: Some("api".to_owned()),
                            tabs: vec![0, 1],
                            active_tab: 1,
                            expanded: true,
                        },
                        SpaceState {
                            name: None,
                            tabs: vec![2, 3],
                            active_tab: 3,
                            expanded: false,
                        },
                    ],
                    active_space: 1,
                    sidebar: Some(SidebarState {
                        shown: Some(true),
                        width_pt: Some(240.0),
                    }),
                },
                tabs: vec![
                    leaf_tab(Some("a")),
                    TabState {
                        title: Some("b".to_owned()),
                        ..leaf_tab(None)
                    },
                    leaf_tab(Some("c")),
                    TabState {
                        title: Some("d".to_owned()),
                        focused: 0,
                        zoomed: false,
                        layout: row(3).layout,
                    },
                ],
            }],
        }
    }

    #[test]
    fn spaces_round_trip_with_names_expansion_and_sidebar_state() {
        let s = two_spaces();
        let loaded = Session::from_json(&s.to_json().unwrap()).unwrap();
        assert_eq!(loaded, s);
        let restored = loaded.restore().unwrap();
        assert!(restored.warnings.is_empty(), "a clean file repairs nothing");
        let w = &restored.windows[0];
        assert_eq!(w.tabs().len(), 4);
        assert_eq!(w.active_index(), 3, "the shown tab is restored");
        let captured = restored.sidebars[&w.id].capture();
        assert_eq!(captured.session, s.windows[0].spaces);
        assert_eq!(captured.active_tab, 3);
    }

    #[test]
    fn a_v1_file_without_spaces_loads_as_one_space_on_its_tab() {
        let json = br#"{"version":1,"windows":[{"active_tab":1,"tabs":[
            {"title":"a","layout":{"type":"pane"}},
            {"title":"b","layout":{"type":"pane","cwd":"/tmp"}},
            {"title":"c","layout":{"type":"pane"}}]}]}"#;
        let s = Session::from_json(json).unwrap();
        assert_eq!(s.windows[0].spaces, SpacesSession::default());
        let restored = s.restore().unwrap();
        let w = &restored.windows[0];
        let ws = restored.sidebars[&w.id].workspaces();
        assert_eq!(ws.len(), 1, "one space holds every tab");
        assert_eq!(ws.flat_tabs().len(), 3);
        assert_eq!(w.active_index(), 1);
        assert_eq!(ws.shown_tab(), Some(ws.flat_tabs()[1]));
        let titles: Vec<_> = w
            .tabs()
            .iter()
            .map(|t| t.title().map(str::to_owned))
            .collect();
        assert_eq!(
            titles,
            [Some("a".into()), Some("b".into()), Some("c".into())]
        );
    }

    #[test]
    fn an_older_build_reads_a_new_file_with_every_tab_and_the_same_tab_shown() {
        // A copy of the `WindowState` of the build before spaces: no `spaces` field.
        #[derive(Deserialize)]
        struct OldWindowState {
            #[serde(default)]
            frame: Option<Frame>,
            #[serde(default)]
            fullscreen: bool,
            #[serde(default)]
            active_tab: usize,
            tabs: Vec<TabState>,
        }
        #[derive(Deserialize)]
        struct OldSession {
            version: u32,
            windows: Vec<OldWindowState>,
        }
        let json = two_spaces().to_json().unwrap();
        let old: OldSession = serde_json::from_slice(&json).unwrap();
        assert_eq!(old.version, SESSION_VERSION);
        assert_eq!(old.windows[0].tabs.len(), 4, "every tab is kept");
        assert_eq!(old.windows[0].active_tab, 3, "the shown tab is kept");
        assert_eq!(old.windows[0].tabs[0].title.as_deref(), Some("a"));
        assert!(!old.windows[0].fullscreen);
    }

    #[test]
    fn a_skipped_tab_keeps_the_other_spaces_on_their_own_tabs() {
        // Tab 1 has a split whose ratios do not match its children: it is skipped.
        let bad = NodeState::Split {
            axis: Axis::X,
            ratios: vec![0.5, 0.5],
            children: vec![NodeState::Pane(PaneState::default())],
        };
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![WindowState {
                frame: None,
                fullscreen: false,
                hidden: false,
                active_tab: 2,
                spaces: SpacesSession {
                    spaces: vec![
                        SpaceState {
                            name: Some("one".to_owned()),
                            tabs: vec![0, 1],
                            active_tab: 1,
                            expanded: true,
                        },
                        SpaceState {
                            name: Some("two".to_owned()),
                            tabs: vec![2],
                            active_tab: 2,
                            expanded: true,
                        },
                    ],
                    active_space: 1,
                    sidebar: None,
                },
                tabs: vec![
                    leaf_tab(Some("a")),
                    TabState {
                        title: Some("bad".to_owned()),
                        focused: 0,
                        zoomed: false,
                        layout: bad,
                    },
                    leaf_tab(Some("c")),
                ],
            }],
        };
        let restored = s.restore().unwrap();
        assert!(
            restored.warnings.is_empty(),
            "a placeholder is dropped silently"
        );
        let w = &restored.windows[0];
        let titles: Vec<_> = w
            .tabs()
            .iter()
            .map(|t| t.title().map(str::to_owned))
            .collect();
        assert_eq!(titles, [Some("a".into()), Some("c".into())]);
        let captured = restored.sidebars[&w.id].capture();
        assert_eq!(captured.session.spaces.len(), 2);
        assert_eq!(captured.session.spaces[0].tabs, vec![0]);
        assert_eq!(captured.session.spaces[1].tabs, vec![1]);
        assert_eq!(captured.session.spaces[1].name.as_deref(), Some("two"));
        assert_eq!(
            captured.active_tab, 1,
            "the shown tab of space two is still shown"
        );
    }

    #[test]
    fn repaired_indices_give_one_diagnostic_for_the_whole_restore() {
        // Each window lists a tab that does not exist: one repair per window, one line total.
        let window = || WindowState {
            frame: None,
            fullscreen: false,
            hidden: false,
            active_tab: 0,
            spaces: SpacesSession {
                spaces: vec![SpaceState {
                    name: None,
                    tabs: vec![0, 9],
                    active_tab: 0,
                    expanded: true,
                }],
                active_space: 0,
                sidebar: None,
            },
            tabs: vec![leaf_tab(None)],
        };
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![window(), window()],
        };
        let restored = s.restore().unwrap();
        assert_eq!(restored.windows.len(), 2);
        assert_eq!(restored.warnings.len(), 1, "one diagnostic line");
        assert!(restored.warnings[0].contains("out of range"));
        assert!(restored.warnings[0].ends_with("(and 1 more)"));
    }

    #[test]
    fn a_restored_sidebar_installs_with_its_spaces_and_the_shown_tab() {
        use super::super::model::{Metrics, Model};
        use super::super::window::TabBarMode;
        let restored = two_spaces().restore().unwrap();
        let window = restored.windows[0].clone();
        let metrics = Metrics {
            scale: 2.0,
            width_px: 1600,
            height_px: 1000,
            cell_w: 8,
            cell_h: 16,
            desk_margin_pt: 0.0,
            title_inset_pt: 28.0,
            padding_pt: 4.0,
        };
        let (mut model, _) = Model::new(metrics, TabBarMode::Auto);
        // The window is first derived from its tabs alone (one space), as `restore_layout` does.
        model.replace_window(window.clone()).unwrap();
        assert_eq!(model.sidebar.workspaces().len(), 1);
        assert!(model.install_restored_sidebar(restored.sidebars[&window.id].clone()));
        assert_eq!(model.sidebar.workspaces().len(), 2, "both spaces are kept");
        assert_eq!(
            model.sidebar.workspaces().spaces()[0].custom_name(),
            Some("api")
        );
        assert_eq!(model.active_index(), 3);
        model.assert_model();
    }

    #[test]
    fn a_pane_name_is_saved_and_an_automatic_one_is_not() {
        let named = TabState {
            title: None,
            focused: 0,
            zoomed: false,
            layout: NodeState::Pane(PaneState {
                name: Some("db".to_owned()),
                ..PaneState::default()
            }),
        };
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![WindowState {
                frame: None,
                fullscreen: false,
                hidden: false,
                active_tab: 0,
                spaces: SpacesSession::default(),
                tabs: vec![named, leaf_tab(None)],
            }],
        };
        let json = String::from_utf8(s.to_json().unwrap()).unwrap();
        assert_eq!(
            json.matches("\"name\"").count(),
            1,
            "only the named pane has a name key"
        );
        let restored = Session::from_json(json.as_bytes())
            .unwrap()
            .restore()
            .unwrap();
        assert_eq!(restored.panes[0].1.name.as_deref(), Some("db"));
        assert_eq!(restored.panes[1].1.name, None);
    }

    /// D-SS-31 (WP-SS6): a pane's server key is saved and restored; a pane of a monolithic run
    /// writes no key, so files of in-app runs do not change.
    #[test]
    fn a_server_key_round_trips_and_an_in_app_pane_has_none() {
        let keyed = TabState {
            title: None,
            focused: 0,
            zoomed: false,
            layout: NodeState::Pane(PaneState {
                key: Some(42),
                ..PaneState::default()
            }),
        };
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![WindowState {
                frame: None,
                fullscreen: false,
                hidden: false,
                active_tab: 0,
                spaces: SpacesSession::default(),
                tabs: vec![keyed, leaf_tab(None)],
            }],
        };
        let json = String::from_utf8(s.to_json().unwrap()).unwrap();
        assert_eq!(json.matches("\"key\"").count(), 1, "{json}");
        let restored = Session::from_json(json.as_bytes())
            .unwrap()
            .restore()
            .unwrap();
        assert_eq!(restored.panes[0].1.key, Some(42));
        assert_eq!(restored.panes[1].1.key, None);
    }

    #[test]
    fn a_restored_pane_name_survives_the_next_capture() {
        // The app gives each restored pane its saved name (restore_layout) and capture reads
        // it back from the pane (session_state, FR-SB-2): the name must come through both.
        let named = TabState {
            title: None,
            focused: 0,
            zoomed: false,
            layout: NodeState::Pane(PaneState {
                name: Some("db".to_owned()),
                ..PaneState::default()
            }),
        };
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![WindowState {
                frame: None,
                fullscreen: false,
                hidden: false,
                active_tab: 0,
                spaces: SpacesSession::default(),
                tabs: vec![named],
            }],
        };
        let restored = s.restore().unwrap();
        let info: HashMap<PaneId, PaneState> = restored.panes.iter().cloned().collect();
        let captured = testing::capture_stored(&restored.windows, |id| info[&id].clone(), |_| None);
        assert_eq!(
            captured.windows[0].tabs[0].layout,
            NodeState::Pane(PaneState {
                name: Some("db".to_owned()),
                ..PaneState::default()
            }),
            "the restored name is saved again"
        );
    }

    #[test]
    fn a_window_whose_spaces_disagree_keeps_its_tabs_in_one_space() {
        // The fallback of restore_inner (FR-SB-3): the kept tabs in their saved order, one
        // space, the saved active tab shown. The crate's own limits cannot make the spaces and
        // the tabs disagree after the app's limits, so this helper is what the fallback runs.
        let (a, b, c) = (TabRef::new(1), TabRef::new(2), TabRef::new(3));
        let kept = vec![
            (a, vec![PaneRef::new(10)]),
            (b, vec![PaneRef::new(11)]),
            (c, vec![PaneRef::new(12)]),
        ];
        let restored = single_space_sidebar(&kept, 1);
        assert_eq!(restored.workspaces.spaces().len(), 1, "one space");
        assert_eq!(
            restored.workspaces.flat_tabs(),
            vec![a, b, c],
            "saved tab order"
        );
        assert_eq!(restored.workspaces.shown_tab(), Some(b), "saved active tab");
        assert_eq!(restored.workspaces.pane_count(), 3);
        assert!(restored.dropped_panes.is_empty());
    }

    #[test]
    fn load_refuses_symlinks_fifos_and_directories() {
        let tmp = scratch("nofollow");
        let dir = tmp.path().to_path_buf();
        let good = dir.join("good.json");
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![],
        };
        s.save(&good).unwrap();
        assert!(Session::load(&good).is_some());
        let link = dir.join("link.json");
        std::os::unix::fs::symlink(&good, &link).unwrap();
        assert!(Session::load(&link).is_none(), "symlink");
        let fifo = dir.join("fifo.json");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        // SAFETY: `c` is a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        assert!(Session::load(&fifo).is_none(), "fifo does not block");
        assert!(Session::load(&dir).is_none(), "directory");
    }
}
