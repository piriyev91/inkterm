//! T-R6-FILE (refactor step 6, `docs/specs/refactor-step6.md`): session files written by the
//! code as it was before the window's tab storage changed, and what restoring them gives.
//!
//! The files in `tests/data/r6/` are the bytes the production capture and `Session::save`
//! wrote into a temporary directory (never the user's Application Support folder):
//!
//! - `session-spaces.json`: two windows with spaces, splits, a zoom, renames and overrides.
//! - `session-legacy.json`: the same windows as a build before spaces wrote them (no `spaces`,
//!   `active_space`, `sidebar` or pane `name` key).
//! - `session-damaged.json`: the first file with repairable damage.
//!
//! Each `*.restored.txt` is the state the restore built from a file and each `*.resaved.json`
//! the bytes the next save wrote. The tests fail on the first byte that differs.
//!
//! [`capture`], [`install`] and [`swap_in_and_back`] are the only three functions that know how
//! a window stores its tabs. Part B of the step rewrites them; nothing else in this file changes.

use std::collections::HashMap;
use std::fmt::Write as _;

use inkterm_workspace::{Command, RowTarget};
use serde::Serialize;

use super::geom::Axis;
use super::geom::Direction::{Down, Right};
use super::model::Model;
use super::session::{NodeState, PaneState, Restored, Session, TabState};
use super::space::TabNav;
use super::trace_tests::{Names, dump, fresh, save_actual, space_ids};
use super::tree::PaneId;
use super::window::Frame;

const SPACES: &[u8] = include_bytes!("../../tests/data/r6/session-spaces.json");
const LEGACY: &[u8] = include_bytes!("../../tests/data/r6/session-legacy.json");
const DAMAGED: &[u8] = include_bytes!("../../tests/data/r6/session-damaged.json");

/// The session of `models`, as `app::snapshot` builds it from the open windows.
fn capture(models: &[Model], info: &HashMap<PaneId, PaneState>) -> Session {
    crate::session_glue::capture(
        models
            .iter()
            .map(|m| {
                let state = m.session_window(|p| info.get(&p).cloned().unwrap_or_default());
                (m.window_id(), state)
            })
            .collect(),
    )
}

/// One model per restored window, as `App::add_win_with` and `Win::restore_layout` install
/// it, with the frame and the full screen state the window is opened with and whether the
/// saved spaces were installed.
fn install(restored: &Restored) -> Vec<(Model, Option<Frame>, bool, bool)> {
    restored
        .windows
        .iter()
        .map(|window| {
            let mut model = fresh();
            model.replace_window(window.clone()).unwrap();
            let sidebar = restored
                .sidebars
                .get(&window.id)
                .cloned()
                .unwrap_or_default();
            let installed = model.install_restored_sidebar(sidebar);
            (model, window.frame, window.fullscreen, installed)
        })
        .collect()
}

/// Puts the first restored window into `model` and takes it out again, as `Win::restore_layout`
/// does when a shell of the restored layout cannot be started.
fn swap_in_and_back(model: &mut Model, restored: &Restored) {
    let window = restored.windows[0].clone();
    let old = model.replace_window(window).unwrap();
    model.restore_window(old);
}

/// What a pane is saved with: every third pane has no folder, every fourth has a name, and
/// the panes of the second window carry a profile.
fn pane_info(models: &[Model]) -> HashMap<PaneId, PaneState> {
    let mut info = HashMap::new();
    let mut n = 0usize;
    for (w, m) in models.iter().enumerate() {
        for pane in m.all_panes() {
            info.insert(
                pane,
                PaneState {
                    profile: (w == 1).then(|| "dark".to_owned()),
                    cwd: (n % 3 != 2).then(|| format!("/work/project-{n}")),
                    name: (n % 4 == 1).then(|| format!("pane {n}")),
                    key: None,
                    ..PaneState::default()
                },
            );
            n += 1;
        }
    }
    info
}

/// Two windows. The first: a space renamed `api` with a tab of three panes (renamed, zoomed)
/// and a second tab, a collapsed space with a folder and two tabs (one split), and a third
/// space; the sidebar hidden and resized; the first tab of the second space shown. The second
/// window: one tab of two panes, full screen.
fn sample() -> (Vec<Model>, HashMap<PaneId, PaneState>) {
    let mut a = fresh();
    a.split(Right).unwrap();
    a.split(Down).unwrap();
    let first = a.tabs()[0].id;
    assert!(a.rename_tab(first, Some("build")));
    assert!(a.active_tab_mut().unwrap().toggle_zoom());
    a.new_tab().unwrap();
    a.new_space(Some("/work/site".to_owned())).unwrap();
    a.split(Down).unwrap();
    a.new_tab().unwrap();
    a.new_space(None).unwrap();
    let spaces = space_ids(&a);
    assert!(a.rename_space(spaces[0], "api"));
    for command in [
        Command::SetExpanded {
            target: RowTarget::Space(spaces[1]),
            expanded: false,
        },
        Command::SetShown(Some(false)),
        Command::SetWidth(Some(312.0)),
    ] {
        a.sidebar.apply(command).unwrap();
    }
    assert!(a.navigate(TabNav::Index(2)));
    a.set_frame(Frame {
        x: 80.0,
        y: 45.5,
        width: 1280.0,
        height: 800.0,
    });
    let mut b = fresh();
    b.split(Right).unwrap();
    b.set_frame(Frame {
        x: 1440.0,
        y: 25.0,
        width: 900.0,
        height: 600.0,
    });
    b.set_fullscreen(true);
    let models = vec![a, b];
    let info = pane_info(&models);
    (models, info)
}

/// The bytes `Session::save` writes for `session`, read back from a temporary directory.
fn saved(session: &Session) -> Vec<u8> {
    let tmp = tempfile::Builder::new()
        .prefix("inkterm-r6-")
        .tempdir()
        .unwrap();
    let path = tmp.path().join("Inkterm").join("session.json");
    session.save(&path).unwrap();
    std::fs::read(&path).unwrap()
}

/// Fails with the first differing line when `actual` is not the recorded file `name`.
fn check(name: &str, actual: &[u8], recorded: &[u8]) {
    if actual == recorded {
        return;
    }
    save_actual(name, actual);
    let (a, r) = (
        String::from_utf8_lossy(actual),
        String::from_utf8_lossy(recorded),
    );
    let line = a
        .lines()
        .zip(r.lines())
        .position(|(x, y)| x != y)
        .unwrap_or_else(|| a.lines().count().min(r.lines().count()));
    panic!(
        "tests/data/r6/{name} differs at line {}:\n  recorded: {}\n  actual:   {}\n\
         the full actual bytes are in target/r6-actual/{name}",
        line + 1,
        r.lines().nth(line).unwrap_or("<end>"),
        a.lines().nth(line).unwrap_or("<end>"),
    );
}

/// The window record of a build before spaces (commit `13fab64^`): the same keys in the same
/// order, without the space fields and without the pane name.
#[derive(Serialize)]
struct LegacySession {
    version: u32,
    windows: Vec<LegacyWindow>,
}

#[derive(Serialize)]
struct LegacyWindow {
    frame: Option<Frame>,
    fullscreen: bool,
    active_tab: usize,
    tabs: Vec<LegacyTab>,
}

#[derive(Serialize)]
struct LegacyTab {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    focused: usize,
    zoomed: bool,
    layout: LegacyNode,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum LegacyNode {
    Pane {
        #[serde(skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
    },
    Split {
        axis: Axis,
        ratios: Vec<f64>,
        children: Vec<LegacyNode>,
    },
}

fn legacy_node(node: &NodeState) -> LegacyNode {
    match node {
        NodeState::Pane(p) => LegacyNode::Pane {
            profile: p.profile.clone(),
            cwd: p.cwd.clone(),
        },
        NodeState::Split {
            axis,
            ratios,
            children,
        } => LegacyNode::Split {
            axis: *axis,
            ratios: ratios.clone(),
            children: children.iter().map(legacy_node).collect(),
        },
    }
}

fn legacy_bytes(session: &Session) -> Vec<u8> {
    let legacy = LegacySession {
        version: session.version,
        windows: session
            .windows
            .iter()
            .map(|w| LegacyWindow {
                frame: w.frame,
                fullscreen: w.fullscreen,
                active_tab: w.active_tab,
                tabs: w
                    .tabs
                    .iter()
                    .map(|t| LegacyTab {
                        title: t.title.clone(),
                        focused: t.focused,
                        zoomed: t.zoomed,
                        layout: legacy_node(&t.layout),
                    })
                    .collect(),
            })
            .collect(),
    };
    serde_json::to_vec_pretty(&legacy).unwrap()
}

/// The sample with damage a load repairs: a tab with a broken split (it keeps its place as a
/// placeholder), indices out of range, a frame without width, a title with control characters,
/// and a third window whose only tab is broken (the window is dropped).
fn damaged(mut session: Session) -> Session {
    let broken = || TabState {
        title: Some("broken".to_owned()),
        focused: 0,
        zoomed: false,
        layout: NodeState::Split {
            axis: Axis::X,
            ratios: vec![1.0],
            children: vec![
                NodeState::Pane(PaneState::default()),
                NodeState::Pane(PaneState::default()),
            ],
        },
    };
    let first = &mut session.windows[0];
    first.tabs[1] = broken();
    first.active_tab = 99;
    first.spaces.active_space = 9;
    first.spaces.spaces[1].tabs.push(42);
    first.spaces.spaces[2].active_tab = 77;
    first.frame = Some(Frame {
        x: 10.0,
        y: 10.0,
        width: 0.0,
        height: 600.0,
    });
    let second = &mut session.windows[1];
    second.tabs[0].title = Some(format!("logs\u{1b}[31m\u{7}{}", "x".repeat(300)));
    second.tabs[0].focused = 7;
    second.tabs[0].zoomed = true;
    let mut third = second.clone();
    third.tabs = vec![broken()];
    session.windows.push(third);
    session
}

/// Loads `bytes` as the app does at start-up (from a file in a temporary directory, through
/// `session_glue::load_restored`), installs every window, and returns the state as text and
/// the session the next save captures.
fn restore(bytes: &[u8]) -> (String, Session) {
    let tmp = tempfile::Builder::new()
        .prefix("inkterm-r6-")
        .tempdir()
        .unwrap();
    let path = tmp.path().join("session.json");
    std::fs::write(&path, bytes).unwrap();
    let restored = crate::session_glue::load_restored(&path).unwrap();
    let mut names = Names::default();
    let mut text = String::new();
    let _ = writeln!(text, "warnings={:?}", restored.warnings);
    let mut info = HashMap::new();
    for (pane, state) in &restored.panes {
        let _ = writeln!(text, "spawn {} {state:?}", names.pane(*pane));
        info.insert(*pane, state.clone());
    }
    let mut windows = install(&restored);
    for (k, (model, frame, fullscreen, installed)) in windows.iter_mut().enumerate() {
        let _ = writeln!(
            text,
            "window {k} frame={frame:?} fullscreen={fullscreen} spaces_installed={installed}"
        );
        text.push_str(&dump(k, model, &mut names));
    }
    let models: Vec<Model> = windows.into_iter().map(|(m, ..)| m).collect();
    (text, capture(&models, &info))
}

#[test]
fn capture_and_save_write_the_recorded_sample() {
    let (models, info) = sample();
    let session = capture(&models, &info);
    check("session-spaces.json", &saved(&session), SPACES);
    check("session-legacy.json", &legacy_bytes(&session), LEGACY);
    check("session-damaged.json", &saved(&damaged(session)), DAMAGED);
}

#[test]
fn the_sample_with_spaces_restores_and_saves_as_recorded() {
    let (text, next) = restore(SPACES);
    check(
        "session-spaces.restored.txt",
        text.as_bytes(),
        include_bytes!("../../tests/data/r6/session-spaces.restored.txt"),
    );
    // A restored session saves the bytes it was read from.
    check("session-spaces.json", &saved(&next), SPACES);
}

#[test]
fn the_sample_of_a_build_before_spaces_restores_and_saves_as_recorded() {
    let (text, next) = restore(LEGACY);
    check(
        "session-legacy.restored.txt",
        text.as_bytes(),
        include_bytes!("../../tests/data/r6/session-legacy.restored.txt"),
    );
    check(
        "session-legacy.resaved.json",
        &saved(&next),
        include_bytes!("../../tests/data/r6/session-legacy.resaved.json"),
    );
}

#[test]
fn the_damaged_sample_restores_and_saves_as_recorded() {
    let (text, next) = restore(DAMAGED);
    check(
        "session-damaged.restored.txt",
        text.as_bytes(),
        include_bytes!("../../tests/data/r6/session-damaged.restored.txt"),
    );
    check(
        "session-damaged.resaved.json",
        &saved(&next),
        include_bytes!("../../tests/data/r6/session-damaged.resaved.json"),
    );
}

#[test]
fn a_restore_that_fails_puts_the_window_back() {
    let (mut models, info) = sample();
    let mut names = Names::default();
    let id = models[0].window_id();
    let session = capture(&models, &info);
    // The first dump takes the resizes the sample itself left behind.
    dump(0, &mut models[0], &mut names);
    let before = dump(0, &mut models[0], &mut names);
    let restored = session.restore_with(super::model::alloc_id).unwrap();
    swap_in_and_back(&mut models[0], &restored);
    assert_eq!(
        models[0].window_id(),
        id,
        "the window keeps its place in the session"
    );
    assert_eq!(
        capture(&models, &info),
        session,
        "frame, tabs and spaces are back"
    );
    let after = dump(0, &mut models[0], &mut names);
    // Taking the layout in and out counts as two changes of the sidebar.
    let rev = models[0].sidebar_rev;
    assert_eq!(
        after.replace(&format!(" rev={rev} "), &format!(" rev={} ", rev - 2)),
        before
    );
}
