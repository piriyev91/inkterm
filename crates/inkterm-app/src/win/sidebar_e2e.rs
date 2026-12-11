//! The sidebar gallery hook (`INKTERM_SIDEBAR_E2E`, T-SB-E2E). With the cargo feature
//! `e2e-hooks` only: the variable name is not in a default build.
//!
//! The app's setup actions (`INKTERM_SETUP_ACTIONS`) first create five tabs in the real way,
//! with one split. This hook then scripts the sidebar model over them through the workspace
//! crate's commands (two workspaces, synthetic names, statuses, bell, unseen output) and installs
//! it as a session restore would. The value picks the pointer state: `rows` (none) or `hover`
//! (the `tests` row). Nothing here reads or writes the user's files.

use super::Win;
use crate::layout::space::{pane_ref, tab_ref};
use crate::layout::tab::TabId;
use crate::layout::tree::PaneId;
use inkterm_workspace::{Command, Event, RowTarget, Sidebar, SpaceId};

/// The environment variable of the hook.
const ENV: &str = "INKTERM_SIDEBAR_E2E";
/// The value prefix of the scripted scenarios (`script:status`, `script:idle`, `script:move`,
/// `script:cpu`, `script:bench64`).
const SCRIPT: &str = "script:";

impl Win {
    /// Scripts the sidebar for a gallery run, once, after the setup actions created the tabs.
    /// Tabs in flat order: `build`, `tests` (two panes: `lint` failed, `worker` OK) and `docs` in
    /// the workspace `api-server`; `deploy` (bell) and `cache` (shown) in `ops`.
    pub(crate) fn sidebar_e2e_setup(&mut self) {
        let Ok(mode) = std::env::var(ENV) else {
            return;
        };
        // The scripted scenarios (`script:<name>`) run from the frame loop, not from here.
        if mode.starts_with(SCRIPT) {
            return;
        }
        let tabs: Vec<TabId> = self.model.tabs().iter().map(|t| t.id).collect();
        let panes: Vec<Vec<PaneId>> = self.model.tabs().iter().map(|t| t.panes()).collect();
        if tabs.len() < 5 || panes.len() != tabs.len() || panes[1].len() != 2 {
            tracing::warn!(
                "sidebar e2e: expected at least 5 tabs with one split, got {}",
                tabs.len()
            );
            return;
        }
        let Some(sidebar) = gallery_sidebar(&tabs, &panes) else {
            tracing::warn!("sidebar e2e: the scripted sidebar was refused");
            return;
        };
        if !self.model.install_restored_sidebar(sidebar) {
            tracing::warn!("sidebar e2e: the scripted sidebar was not installed");
            return;
        }
        self.sidebar_sync_window();
        let names = ["build", "tests", "docs", "deploy", "cache"];
        for (i, tab) in tabs.iter().enumerate() {
            match names.get(i) {
                Some(name) => self.model.rename_tab(*tab, Some(name)),
                None => self.model.rename_tab(*tab, Some(&format!("job {i}"))),
            };
        }
        for (pane, title) in [(panes[1][0], "lint"), (panes[1][1], "worker")] {
            if let Some(p) = self.pane_mut(pane) {
                p.title = Some(title.to_owned());
            }
        }
        // Build: running and unseen output (its workspace is not shown).
        self.sidebar_status(
            self.panes.active_id(),
            panes[0][0],
            Event::CommandRunning { running: true },
        );
        self.sidebar_status(self.panes.active_id(), panes[0][0], Event::Output);
        // Tests: lint failed with 1, worker finished OK (unseen, not shown).
        self.sidebar_status(
            self.panes.active_id(),
            panes[1][0],
            Event::CommandRunning { running: true },
        );
        self.sidebar_status(
            self.panes.active_id(),
            panes[1][0],
            Event::CommandFinished {
                ran: true,
                status: Some(1),
            },
        );
        self.sidebar_status(
            self.panes.active_id(),
            panes[1][1],
            Event::CommandRunning { running: true },
        );
        self.sidebar_status(
            self.panes.active_id(),
            panes[1][1],
            Event::CommandFinished {
                ran: true,
                status: Some(0),
            },
        );
        // Deploy: a bell while unseen.
        self.sidebar_status(self.panes.active_id(), panes[3][0], Event::Bell);
        if mode == "hover" {
            self.sidebar_set_hover(Some(RowTarget::Tab(tab_ref(tabs[1]))));
        }
        if mode == "chips" {
            // Command held long enough: the shortcut chips show (sidebar v2).
            self.cmd_down =
                std::time::Instant::now().checked_sub(std::time::Duration::from_secs(1));
        }
        self.force_frame = true;
        self.window.request_redraw();
    }
}

/// The scripted two-workspace sidebar over `tabs` (flat order) and their panes.
fn gallery_sidebar(tabs: &[TabId], panes: &[Vec<PaneId>]) -> Option<Sidebar> {
    let tab = |i: usize| tab_ref(tabs[i]);
    let pane = |i: usize, j: usize| pane_ref(panes[i][j]);
    let mut s = Sidebar::new();
    s.apply(Command::AddSpace {
        cwd: None,
        tab: tab(0),
        pane: pane(0, 0),
    })
    .ok()?;
    let first: SpaceId = s.workspaces().space_of_tab(tab(0))?;
    s.apply(Command::RenameSpace {
        space: first,
        name: "api-server".to_owned(),
    })
    .ok()?;
    s.apply(Command::AddTab {
        space: first,
        tab: tab(1),
        pane: pane(1, 0),
    })
    .ok()?;
    s.apply(Command::AddPane {
        tab: tab(1),
        pane: pane(1, 1),
    })
    .ok()?;
    s.apply(Command::AddTab {
        space: first,
        tab: tab(2),
        pane: pane(2, 0),
    })
    .ok()?;
    s.apply(Command::AddSpace {
        cwd: None,
        tab: tab(3),
        pane: pane(3, 0),
    })
    .ok()?;
    let second = s.workspaces().space_of_tab(tab(3))?;
    s.apply(Command::RenameSpace {
        space: second,
        name: "ops".to_owned(),
    })
    .ok()?;
    s.apply(Command::AddTab {
        space: second,
        tab: tab(4),
        pane: pane(4, 0),
    })
    .ok()?;
    // `tests` is expanded, so its two panes (lint, worker) show their marks.
    s.apply(Command::SetExpanded {
        target: RowTarget::Tab(tab(1)),
        expanded: true,
    })
    .ok()?;
    // Tabs past the five of the scripted set join `ops`; the last tab is the shown one.
    for i in 5..tabs.len() {
        s.apply(Command::AddTab {
            space: second,
            tab: tab(i),
            pane: pane(i, 0),
        })
        .ok()?;
    }
    s.apply(Command::SelectTab(tab(tabs.len() - 1))).ok()?;
    Some(s)
}

pub(super) use script::{after_frame, deadline, tick};

/// The scripted scenarios of `tests/sidebar_e2e.rs` and `tests/sidebar_cpu.rs`
/// (`INKTERM_SIDEBAR_E2E=script:<name>`). A scenario is a list of steps at fixed times after the
/// first output; every step goes through the real action dispatch or the real PTY (typed keys),
/// and the results are one `sidebar e2e: ...` line each on stderr. The span steps read the
/// counters after the frame that armed them, so the hook's own frames are never counted. Only
/// the window that showed the first output runs the script.
mod script {
    use std::cell::RefCell;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use inkterm_config::keys::Action;
    use inkterm_workspace::{Command, RowTarget};
    use winit::window::WindowId;

    use super::{ENV, SCRIPT};
    use crate::app::UserEvent;
    use crate::layout::tree::PaneId;
    use crate::win::Win;

    /// One step of a scenario.
    #[derive(Clone, Copy, Debug)]
    enum Act {
        /// This many workspaces of one tab each, named alpha, beta and gamma and all expanded.
        Workspaces(usize),
        /// Three workspaces of two tabs each (the memory shape of FR-SB-15), expanded.
        Workspaces3x2,
        /// Types `true`, `false` and `sleep 3` into the first panes of the workspaces, in order.
        TypeStatus,
        /// Types `sleep 120` into the focused pane.
        TypeSleep,
        /// Selects the first workspace.
        SelectFirst,
        /// Starts a span: the counters are read after the next rendered frame.
        Arm(&'static str),
        /// Ends a span and prints its counters.
        Span(&'static str),
        /// A new tab, so a tab can leave a window that keeps another one.
        NewTab,
        /// Tears the first tab off into a new window (the `TabDragReleased` path).
        Move,
        /// Reports the source window after the move.
        Moved,
        /// Four tabs of 16 panes each.
        Fill64,
    }

    /// Counters at the start of a span.
    #[derive(Clone, Copy)]
    struct Base {
        at: Instant,
        frames: u64,
        applies: u64,
        outputs: u64,
        recomputes: u64,
        builds: u64,
    }

    #[derive(Default)]
    struct State {
        /// The environment was read (`steps` stays `None` without a script).
        read: bool,
        /// The steps of the scenario, when there is one.
        steps: Option<Vec<(f64, Act)>>,
        owner: Option<WindowId>,
        t0: Option<Instant>,
        done: usize,
        arm: Option<&'static str>,
        base: Option<Base>,
        rows: bool,
        last_rows: String,
        move_pid: Option<u32>,
    }

    thread_local! {
        static STATE: RefCell<State> = RefCell::new(State::default());
    }

    fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
        STATE.with(|s| f(&mut s.borrow_mut()))
    }

    /// The steps of the scenario named by the environment, read once.
    fn steps() -> Option<Vec<(f64, Act)>> {
        with(|s| {
            if !s.read {
                s.read = true;
                if let Some((list, rows)) = scenario() {
                    s.steps = Some(list);
                    s.rows = rows;
                }
            }
            s.steps.clone()
        })
    }

    /// The steps of the named scenario and whether it reports the rows.
    fn scenario() -> Option<(Vec<(f64, Act)>, bool)> {
        let value = std::env::var(ENV).ok()?;
        let name = value.strip_prefix(SCRIPT)?;
        // The measured span of the `cpu` scenario in seconds (a minute; the CPU bench's smoke run
        // shortens it).
        let span = std::env::var("INKTERM_SIDEBAR_E2E_SPAN")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| *v >= 1.0)
            .unwrap_or(60.0);
        let (list, rows) = match name {
            // Statuses and elapsed time in real shells, workspace switches, then idle.
            "status" => (
                vec![
                    (0.5, Act::Workspaces(3)),
                    (1.5, Act::TypeStatus),
                    (8.0, Act::SelectFirst),
                    (9.0, Act::Arm("idle-shown")),
                    (14.0, Act::Span("idle-shown")),
                ],
                true,
            ),
            // Two workspaces: a result stays with the workspace that ran it.
            "status2" => (
                vec![
                    (0.5, Act::Workspaces(2)),
                    (1.5, Act::TypeStatus),
                    (5.0, Act::SelectFirst),
                ],
                true,
            ),
            // One window and nothing running: the idle counters.
            "idle" => (
                vec![(1.0, Act::Arm("idle")), (6.0, Act::Span("idle"))],
                false,
            ),
            // A long-running child keeps its process across a window move.
            "move" => (
                vec![(0.5, Act::NewTab), (1.5, Act::Move), (4.0, Act::Moved)],
                false,
            ),
            // The CPU gate of FR-SB-15 (`sleep 120` in the shown pane; the span is the minute
            // after the first one).
            "cpu" => (
                vec![
                    (0.5, Act::Workspaces3x2),
                    (1.5, Act::TypeSleep),
                    (span, Act::Arm("cpu")),
                    (span * 2.0, Act::Span("cpu")),
                ],
                false,
            ),
            // The memory gate of FR-SB-15: the same model as `cpu` but no running command, so
            // the shown and the hidden run draw the same frames (a window that keeps drawing
            // frames holds a second set of offscreen targets, with or without a sidebar).
            "mem" => (
                vec![
                    (0.5, Act::Workspaces3x2),
                    (span, Act::Arm("mem")),
                    (span * 2.0, Act::Span("mem")),
                ],
                false,
            ),
            // FR-SB-16 R6: 64 panes in one window.
            "bench64" => (
                vec![
                    (0.5, Act::Fill64),
                    (20.0, Act::Arm("bench64")),
                    (50.0, Act::Span("bench64")),
                ],
                false,
            ),
            _ => return None,
        };
        Some((list, rows))
    }

    /// When the next step is due (it wakes the event loop).
    pub(crate) fn deadline(win: &Win) -> Option<Instant> {
        let steps = steps()?;
        with(|s| {
            if s.owner != Some(win.window.id()) {
                return None;
            }
            let (at, _) = steps.get(s.done)?;
            Some(s.t0? + Duration::from_secs_f64(*at))
        })
    }

    /// Starts the clock at the first output and runs the steps that are due, then reports the
    /// rows when they changed.
    pub(crate) fn tick(win: &mut Win) {
        let Some(steps) = steps() else { return };
        if with(|s| s.t0.is_none()) && win.output_seen {
            let id = win.window.id();
            with(|s| {
                s.t0 = Some(Instant::now());
                s.owner = Some(id);
            });
        }
        if with(|s| s.owner != Some(win.window.id())) {
            return;
        }
        while let Some((at, act)) = with(|s| {
            let (at, act) = *steps.get(s.done)?;
            (Instant::now() >= s.t0? + Duration::from_secs_f64(at)).then_some((at, act))
        }) {
            with(|s| s.done += 1);
            eprintln!("sidebar e2e: step {act:?} at {at}");
            run(win, act);
        }
        if with(|s| s.rows) {
            report_rows(win);
        }
    }

    /// Reads the counters of a span armed earlier, once the frame after the arm was rendered.
    pub(crate) fn after_frame(win: &Win) {
        if with(|s| s.arm.is_none() || s.owner != Some(win.window.id())) {
            return;
        }
        let label = with(|s| s.arm.take());
        let base = counters(win);
        with(|s| s.base = Some(base));
        eprintln!("sidebar e2e: armed {}", label.unwrap_or(""));
    }

    fn counters(win: &Win) -> Base {
        Base {
            at: Instant::now(),
            frames: win.frames,
            applies: win.sidebar.applies,
            outputs: win.sidebar.outputs,
            recomputes: win.sidebar.recomputes,
            builds: win.sidebar_paint.builds(),
        }
    }

    fn run(win: &mut Win, act: Act) {
        match act {
            Act::Workspaces(n) => workspaces(win, n, 1),
            Act::Workspaces3x2 => workspaces(win, 3, 2),
            Act::TypeStatus => type_status(win),
            Act::TypeSleep => {
                let _ = win.panes.active().pane.term.write_input(b"sleep 120\r");
            }
            Act::SelectFirst => {
                win.run_shortcut(Action::GotoWorkspace1);
                eprintln!("sidebar e2e: shown {}", shown_name(win));
            }
            Act::Arm(label) => {
                with(|s| s.arm = Some(label));
                win.force_frame = true;
                win.window.request_redraw();
            }
            Act::Span(label) => {
                let Some(base) = with(|s| s.base.take()) else {
                    eprintln!("sidebar e2e: span {label} without an armed base");
                    return;
                };
                let now = counters(win);
                eprintln!(
                    "sidebar e2e: span {label} frames={} applies={} outputs={} recomputes={} builds={} builds_total={} ms={}",
                    now.frames - base.frames,
                    now.applies - base.applies,
                    now.outputs - base.outputs,
                    now.recomputes - base.recomputes,
                    now.builds - base.builds,
                    now.builds,
                    (now.at - base.at).as_millis()
                );
            }
            Act::NewTab => win.run_shortcut(Action::NewTab),
            Act::Move => move_tab(win),
            Act::Moved => {
                let tabs = win.model.tab_count();
                let alive = with(|s| s.move_pid).is_some_and(|pid| {
                    std::process::Command::new("/bin/kill")
                        .args(["-0", &pid.to_string()])
                        .stderr(std::process::Stdio::null())
                        .status()
                        .is_ok_and(|st| st.success())
                });
                eprintln!(
                    "sidebar e2e: moved tabs_left={tabs} pid_alive={alive} epoch={:.3}",
                    epoch()
                );
            }
            Act::Fill64 => fill64(win),
        }
    }

    fn epoch() -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64())
    }

    fn shown_name(win: &Win) -> String {
        win.model
            .sidebar
            .workspaces()
            .active_space()
            .map(inkterm_workspace::Space::display_name)
            .unwrap_or_default()
    }

    /// Makes `count` workspaces (the first exists) with `tabs` tabs each, names and expands them.
    fn workspaces(win: &mut Win, count: usize, tabs: usize) {
        for i in 0..count {
            if i > 0 {
                win.run_shortcut(Action::NewWorkspace);
            }
            for _ in 1..tabs {
                win.run_shortcut(Action::NewTab);
            }
        }
        let ids: Vec<_> = win
            .model
            .sidebar
            .workspaces()
            .spaces()
            .iter()
            .map(inkterm_workspace::Space::id)
            .collect();
        for (id, name) in ids.iter().zip(["alpha", "beta", "gamma"]) {
            win.sidebar_send(Command::RenameSpace {
                space: *id,
                name: name.to_owned(),
            });
            win.sidebar_send(Command::SetExpanded {
                target: RowTarget::Space(*id),
                expanded: true,
            });
        }
        win.sidebar_changed(win.panes.active_id());
        eprintln!(
            "sidebar e2e: workspaces={} tabs={}",
            ids.len(),
            win.model.sidebar.workspaces().tab_count()
        );
    }

    /// The first pane of workspace `index`.
    fn first_pane(win: &Win, index: usize) -> Option<PaneId> {
        let space = win.model.sidebar.workspaces().spaces().get(index)?;
        let pane = space.tabs().first()?.panes().first()?;
        Some(PaneId(pane.get()))
    }

    fn type_status(win: &mut Win) {
        for (i, line) in [(0, "true\r"), (1, "false\r"), (2, "sleep 3\r")] {
            let Some(id) = first_pane(win, i) else {
                continue;
            };
            if let Some(p) = win.pane_mut(id) {
                let _ = p.term.write_input(line.as_bytes());
            }
        }
    }

    /// One line of the rows when they changed since the last report.
    fn report_rows(win: &Win) {
        let line = win.sidebar_with_view(win.panes.active_id(), |view| {
            view.rows
                .iter()
                .map(|r| {
                    let kind = match r.target {
                        RowTarget::Space(_) => 'S',
                        RowTarget::Tab(_) => 'T',
                        RowTarget::Pane(_) => 'P',
                    };
                    format!(
                        "{kind}:{}:{:?}:elapsed={:?}:exit={:?}:unseen={}",
                        r.label, r.mark, r.elapsed, r.exit_text, r.unseen
                    )
                })
                .collect::<Vec<_>>()
                .join(" | ")
        });
        let Some(line) = line else { return };
        if with(|s| std::mem::replace(&mut s.last_rows, line.clone()) != line) {
            eprintln!("sidebar e2e: rows {line}");
        }
    }

    /// Sends the first tab's drop outside every window: the app tears it off into a new window,
    /// the panes keep their processes.
    fn move_tab(win: &mut Win) {
        let Some(tab) = win.model.tab_at(0).map(|t| t.id) else {
            return;
        };
        let pane = win.model.tab(tab).and_then(|t| t.panes().first().copied());
        let pid = pane
            .and_then(|id| win.pane_mut(id))
            .and_then(|p| p.term.child_pid());
        with(|s| s.move_pid = pid);
        eprintln!(
            "sidebar e2e: move pid={} epoch={:.3} tabs={}",
            pid.map_or_else(|| "none".to_owned(), |p| p.to_string()),
            epoch(),
            win.model.tab_count()
        );
        let _ = win.proxy.send_event(UserEvent::TabDragReleased {
            window: win.window.id(),
            tab,
            point: (-1.0e7, -1.0e7),
        });
    }

    /// Four tabs of 16 panes: every split takes the largest pane, along its longer side.
    fn fill64(win: &mut Win) {
        for t in 0..4 {
            if t > 0 {
                win.run_shortcut(Action::NewTab);
            }
            for _ in 0..15 {
                let Some(computed) = win.model.computed() else {
                    break;
                };
                let Some(biggest) = computed
                    .panes
                    .iter()
                    .max_by_key(|p| i64::from(p.px.w) * i64::from(p.px.h))
                else {
                    break;
                };
                let (id, wide) = (biggest.pane, biggest.px.w >= biggest.px.h);
                let before = win.model.sidebar.workspaces().pane_count();
                win.focus_pane(id);
                win.run_shortcut(if wide {
                    Action::SplitRight
                } else {
                    Action::SplitDown
                });
                if win.model.sidebar.workspaces().pane_count() == before {
                    break;
                }
            }
        }
        eprintln!(
            "sidebar e2e: bench64 tabs={} panes={}",
            win.model.tab_count(),
            win.model.sidebar.workspaces().pane_count()
        );
    }
}
