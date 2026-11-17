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

use serde::{Deserialize, Serialize};

use super::geom::Axis;
use super::tab::{Tab, TabId, sanitise_title};
use super::tree::{Node, PaneId, Split, SplitTree};
use super::window::{Frame, Window, WindowId, Workspace};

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
    pub tabs: Vec<TabState>,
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
}

/// A restored workspace and the panes the caller must spawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Restored {
    pub workspace: Workspace,
    pub panes: Vec<(PaneId, PaneState)>,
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
    ws: &mut Workspace,
    alloc: &mut dyn FnMut(&mut Workspace) -> u64,
    panes: &mut Vec<(PaneId, PaneState)>,
) -> Option<Node> {
    match node {
        NodeState::Pane(state) => {
            let id = PaneId(alloc(ws));
            let state = PaneState {
                profile: state
                    .profile
                    .as_deref()
                    .and_then(|p| sanitise_title(Some(p))),
                cwd: state
                    .cwd
                    .clone()
                    .filter(|c| !c.is_empty() && !c.contains('\0')),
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
                .map(|c| build_node(c, ws, alloc, panes))
                .collect::<Option<Vec<_>>>()?;
            Split::new(*axis, children, ratios.clone()).map(Node::Split)
        }
    }
}

impl Session {
    /// Snapshot of the workspace; `info` gives each pane's profile and cwd.
    pub fn capture(ws: &Workspace, info: impl Fn(PaneId) -> PaneState) -> Self {
        let windows = ws
            .windows()
            .iter()
            .map(|w| WindowState {
                frame: w.frame,
                fullscreen: w.fullscreen,
                active_tab: w.active_index(),
                tabs: w
                    .tabs()
                    .iter()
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
            })
            .collect();
        Self {
            version: SESSION_VERSION,
            windows,
        }
    }

    /// Build a workspace with fresh ids. Invalid tabs (bad split shape, too deep) are
    /// skipped, windows without tabs are dropped; `None` when nothing is left or the session
    /// has more than [`MAX_PANES`] panes.
    pub fn restore(&self) -> Option<Restored> {
        self.restore_inner(&mut |ws| ws.alloc())
    }

    /// As [`Self::restore`], with ids from `alloc` (the running app's process-wide counter,
    /// so restored panes never collide with panes opened later).
    pub fn restore_with(&self, mut alloc: impl FnMut() -> u64) -> Option<Restored> {
        self.restore_inner(&mut |_| alloc())
    }

    fn restore_inner(&self, alloc: &mut dyn FnMut(&mut Workspace) -> u64) -> Option<Restored> {
        if self.version != SESSION_VERSION {
            return None;
        }
        let mut ws = Workspace::new();
        let mut panes = Vec::new();
        let mut skipped = 0usize;
        for w in &self.windows {
            let mut tabs = Vec::new();
            let mut active = 0;
            let mut window_panes = 0;
            for (i, t) in w.tabs.iter().enumerate() {
                let Some(count) = count_panes(&t.layout, 0) else {
                    tracing::warn!("session: skipping a tab with an invalid layout");
                    continue;
                };
                if window_panes + count > inkterm_render::window::MAX_PANES {
                    tracing::warn!(
                        max = inkterm_render::window::MAX_PANES,
                        "session: skipping a tab beyond the pane limit of a window"
                    );
                    continue;
                }
                if panes.len() + count > MAX_PANES {
                    skipped += count;
                    continue;
                }
                let mut mine = Vec::new();
                let Some(tree) =
                    build_node(&t.layout, &mut ws, alloc, &mut mine).and_then(SplitTree::from_root)
                else {
                    tracing::warn!("session: skipping a tab with an invalid layout");
                    continue;
                };
                let order = tree.panes();
                let tab = Tab::from_parts(
                    TabId(alloc(&mut ws)),
                    tree,
                    order.get(t.focused).copied(),
                    t.zoomed,
                    t.title.as_deref(),
                );
                if i == w.active_tab {
                    active = tabs.len();
                }
                tabs.push(tab);
                window_panes += mine.len();
                panes.extend(mine);
            }
            let mut it = tabs.into_iter();
            let Some(first) = it.next() else { continue };
            let mut win = Window::new(WindowId(alloc(&mut ws)), first);
            for t in it {
                win.push_tab(t);
            }
            win.select(active);
            win.frame = w.frame.filter(Frame::is_valid);
            win.fullscreen = w.fullscreen;
            ws.push_window(win);
        }
        if skipped > 0 {
            tracing::warn!(
                skipped,
                max = MAX_PANES,
                "session: too many panes, tabs skipped"
            );
        }
        (!ws.windows().is_empty()).then_some(Restored {
            workspace: ws,
            panes,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "inkterm-sess-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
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

    #[test]
    fn restore_caps_the_panes_of_a_window() {
        let max = inkterm_render::window::MAX_PANES;
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![WindowState {
                frame: None,
                fullscreen: false,
                active_tab: 0,
                // Two tabs fit; the third would pass the limit and is skipped; a small
                // fourth one still fits.
                tabs: vec![row(max / 2), row(max / 2), row(3), row(1)],
            }],
        };
        // The session is under its overall cap; the window is over its own.
        let r = s.restore().unwrap();
        let w = &r.workspace.windows()[0];
        assert_eq!(w.tabs().len(), 2);
        assert_eq!(r.panes.len(), max);
        // Another window of the same session has its own budget.
        let mut two = s.clone();
        two.windows.push(s.windows[0].clone());
        assert_eq!(two.restore().unwrap().panes.len(), 2 * max);
    }

    #[test]
    fn restore_keeps_windows_up_to_the_session_cap() {
        let max = inkterm_render::window::MAX_PANES;
        let window = WindowState {
            frame: None,
            fullscreen: false,
            active_tab: 0,
            tabs: vec![row(max)],
        };
        let s = Session {
            version: SESSION_VERSION,
            windows: vec![window; MAX_PANES / max + 1],
        };
        let r = s.restore().unwrap();
        assert_eq!(r.workspace.windows().len(), MAX_PANES / max);
        assert_eq!(r.panes.len(), MAX_PANES);
    }

    #[test]
    fn restore_counts_the_current_window_once_against_the_session_cap() {
        let max = inkterm_render::window::MAX_PANES;
        let win = |tabs| WindowState {
            frame: None,
            fullscreen: false,
            active_tab: 0,
            tabs,
        };
        // 250 panes in earlier windows, then a window of 4 + 2 panes: exactly 256.
        let mut windows = vec![win(vec![row(max)]); 15];
        windows.push(win(vec![row(10)]));
        windows.push(win(vec![row(4), row(2)]));
        let s = Session {
            version: SESSION_VERSION,
            windows,
        };
        let r = s.restore().unwrap();
        assert_eq!(r.panes.len(), MAX_PANES);
        assert_eq!(r.workspace.windows().last().unwrap().tabs().len(), 2);
    }

    #[test]
    fn load_refuses_symlinks_fifos_and_directories() {
        let dir = scratch("nofollow");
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
        let _ = fs::remove_dir_all(&dir);
    }
}
