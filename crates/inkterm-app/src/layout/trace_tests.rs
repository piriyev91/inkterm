//! T-R6-TRACE (refactor step 6, `docs/specs/refactor-step6.md`): a fixed pseudo-random run of
//! the tab model of two windows. Every operation goes through [`Model`] and every observation is
//! read through `Model` and its sidebar, so this file does not depend on how a window stores its
//! tabs. The recorded text (`tests/data/r6/trace.txt`) is what the code printed before the
//! storage changed; the test fails on the first line that differs.
//!
//! Ids come from a process-wide counter that other tests share, so tabs and panes are printed
//! by the order in which the run first saw them (`t1`, `p1`, ...).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::Duration;

use inkterm_render::model::geometry::LayoutOpts;
use inkterm_workspace::{Command, Event, RowTarget, SpaceId};

use super::geom::Direction;
use super::model::{Metrics, Model, Relayout};
use super::space::{PaneDrop, TabNav, pane_ref, tab_ref};
use super::tab::TabId;
use super::tree::PaneId;
use super::window::{Closed, TabBarMode};

/// The recorded run.
const RECORDED: &str = include_str!("../../tests/data/r6/trace.txt");
/// Where a failing test of this step leaves what it produced (inside the build directory).
const ACTUAL_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/r6-actual");
/// Seeds of the run and the number of operations per seed.
const SEEDS: [u64; 5] = [1, 2, 3, 5, 8];
const OPS: usize = 200;

fn metrics() -> Metrics {
    Metrics {
        scale: 2.0,
        width_px: 6000,
        height_px: 4000,
        cell_w: 8,
        cell_h: 16,
        desk_margin_pt: 0.0,
        title_inset_pt: 28.0,
        padding_pt: 4.0,
    }
}

fn opts() -> LayoutOpts {
    LayoutOpts {
        desk_margin_pt: 0.0,
        top_inset_pt: 28.0,
        font_pt: 14.0,
        fixture: true,
        padding_pt: 4.0,
    }
}

/// xorshift64*: the same numbers on every machine and toolchain.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `n` (0 when `n` is 0).
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            usize::try_from(self.next() % (n as u64)).unwrap()
        }
    }

    fn flag(&mut self) -> bool {
        self.next() & 1 == 1
    }
}

/// FNV-1a, 64 bit: a hash that does not change between toolchains.
fn fnv(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Names of the tabs and panes by first sight.
#[derive(Default)]
pub(super) struct Names {
    tabs: HashMap<u64, usize>,
    panes: HashMap<u64, usize>,
}

impl Names {
    fn tab(&mut self, id: TabId) -> String {
        let next = self.tabs.len() + 1;
        format!("t{}", self.tabs.entry(id.0).or_insert(next))
    }

    pub(super) fn pane(&mut self, id: PaneId) -> String {
        let next = self.panes.len() + 1;
        format!("p{}", self.panes.entry(id.0).or_insert(next))
    }

    fn panes(&mut self, ids: &[PaneId]) -> String {
        let names: Vec<String> = ids.iter().map(|p| self.pane(*p)).collect();
        format!("[{}]", names.join(","))
    }
}

pub(super) fn fresh() -> Model {
    Model::new(metrics(), TabBarMode::Auto).0
}

fn tab_ids(m: &Model) -> Vec<TabId> {
    m.tabs().iter().map(|t| t.id).collect()
}

pub(super) fn space_ids(m: &Model) -> Vec<SpaceId> {
    m.sidebar
        .workspaces()
        .spaces()
        .iter()
        .map(inkterm_workspace::Space::id)
        .collect()
}

fn relayout_text(r: &Relayout, names: &mut Names) -> String {
    let geos: Vec<String> = r
        .geos
        .iter()
        .map(|g| format!("{}:{}x{}", names.pane(g.id), g.geo.cols, g.geo.rows))
        .collect();
    let resize: Vec<String> = r
        .resize
        .iter()
        .map(|(p, s)| format!("{}:{}x{}", names.pane(*p), s.0, s.1))
        .collect();
    format!("geos=[{}] resize=[{}]", geos.join(","), resize.join(","))
}

/// Everything the window glue can read from one model, as text.
pub(super) fn dump(k: usize, m: &mut Model, names: &mut Names) -> String {
    let mut out = String::new();
    let r = if m.tab_count() == 0 {
        "empty".to_owned()
    } else {
        relayout_text(&m.relayout(opts()), names)
    };
    let range = m.space_range();
    let focused = if m.tab_count() == 0 {
        "-".to_owned()
    } else {
        names.pane(m.focused())
    };
    let all = m.all_panes();
    let cells: Vec<String> = m.tab_cells().iter().map(|c| c.index.to_string()).collect();
    let _ = writeln!(
        out,
        "w{k} rev={} tabs={} active={} range={}..{} bar={} focused={focused} side_focus={} \
         shown={:?} width={:?} pres={:?} panes={} cells=[{}] {r}",
        m.sidebar_rev,
        m.tab_count(),
        m.active_index(),
        range.start,
        range.end,
        u8::from(m.tab_bar_visible()),
        m.sidebar
            .focused()
            .map_or_else(|| "-".to_owned(), |p| names.pane(PaneId(p.get()))),
        m.sidebar.shown_override(),
        m.sidebar.width_override(),
        m.sidebar_presentation(),
        names.panes(&all),
        cells.join(","),
    );
    let ws = m.sidebar.workspaces().clone();
    let shown = ws.shown_tab();
    for (si, space) in ws.spaces().iter().enumerate() {
        let _ = writeln!(
            out,
            " space {si} id={} name={:?} custom={:?} cwd={:?} exp={} at={}{}",
            space.id().get(),
            space.display_name(),
            space.custom_name(),
            space.cwd(),
            u8::from(space.expanded()),
            space.active_tab_index(),
            if si == ws.active_index() { " *" } else { "" },
        );
        for st in space.tabs() {
            let id = TabId(st.id().get());
            let side: Vec<PaneId> = st.panes().iter().map(|p| PaneId(p.get())).collect();
            let side = names.panes(&side);
            let name = names.tab(id);
            let Some(tab) = m.tab(id) else {
                let _ = writeln!(out, "  tab {name} MISSING side={side}");
                continue;
            };
            let tree = tab.panes();
            let statuses: Vec<String> = m
                .tab_statuses(id)
                .iter()
                .map(|(p, s)| {
                    // The record is older than the program state (D359), which no step sets.
                    let s = format!("{s:?}").replace(", program: None", "");
                    format!("{}={s}", names.pane(PaneId(p.get())))
                })
                .collect();
            let _ = writeln!(
                out,
                "  tab {name} idx={:?} title={:?} focus={} zoom={} act={} bell={} exp={} in_space={} \
                 scope={:?} tree={} side={side}{} [{}]",
                m.index_of(id),
                tab.title(),
                names.pane(tab.focused()),
                u8::from(tab.is_zoomed()),
                u8::from(tab.activity),
                u8::from(tab.bell),
                u8::from(st.expanded()),
                m.tabs_in_space_of(id),
                m.tab_close_scope(id),
                names.panes(&tree),
                if shown == Some(st.id()) { " *" } else { "" },
                statuses.join(" "),
            );
        }
    }
    for pane in all {
        let owner = m.tab_of(pane).map(|t| t.id);
        let _ = writeln!(
            out,
            " pane {} in {} scope={:?}",
            names.pane(pane),
            owner.map_or_else(|| "-".to_owned(), |t| names.tab(t)),
            m.pane_close_scope(pane),
        );
    }
    out
}

fn closed_text(c: Option<Closed>, names: &mut Names) -> String {
    match c {
        None => "none".to_owned(),
        Some(Closed::Pane(t)) => format!("pane of {}", names.tab(t)),
        Some(Closed::Tab(t)) => format!("tab {}", names.tab(t)),
        Some(Closed::Window(_)) => "window".to_owned(),
        Some(Closed::Space) => "space".to_owned(),
    }
}

/// One operation on `models[k]` (and on the other window for a tab move). Returns its line.
#[allow(
    clippy::too_many_lines,
    reason = "one arm per operation of the model; splitting it would hide the list"
)]
fn step(rng: &mut Rng, models: &mut [Model; 2], names: &mut Names, n: usize) -> String {
    let k = rng.below(2);
    let other = 1 - k;
    let tabs = tab_ids(&models[k]);
    let panes = models[k].all_panes();
    let spaces = space_ids(&models[k]);
    let pick_tab = |rng: &mut Rng| tabs[rng.below(tabs.len())];
    let pick_pane = |rng: &mut Rng| panes[rng.below(panes.len())];
    let pick_space = |rng: &mut Rng| spaces[rng.below(spaces.len())];
    let m = &mut models[k];
    match rng.below(34) {
        0..=2 => match m.new_tab() {
            Ok(p) => format!("w{k} new_tab -> {}", names.pane(p)),
            Err(e) => format!("w{k} new_tab -> {e:?}"),
        },
        3..=6 => {
            let dir = [
                Direction::Right,
                Direction::Down,
                Direction::Left,
                Direction::Up,
            ][rng.below(4)];
            match m.split(dir) {
                Ok(p) => format!("w{k} split {dir:?} -> {}", names.pane(p)),
                Err(e) => format!("w{k} split {dir:?} -> {e:?}"),
            }
        }
        7 | 8 => {
            let cwd = rng.flag().then(|| format!("/work/dir{n}"));
            match m.new_space(cwd.clone()) {
                Ok(p) => format!("w{k} new_space {cwd:?} -> {}", names.pane(p)),
                Err(e) => format!("w{k} new_space {cwd:?} -> {e:?}"),
            }
        }
        9 => {
            let pane = pick_pane(rng);
            let closed = m.close_pane(pane);
            let text = closed_text(closed, names);
            if matches!(closed, Some(Closed::Window(_))) {
                models[k] = fresh();
            }
            format!("w{k} close_pane {} -> {text}", names.pane(pane))
        }
        10 => {
            let tab = pick_tab(rng);
            let closed = m.close_tab(tab);
            let text = closed_text(closed, names);
            if matches!(closed, Some(Closed::Window(_))) {
                models[k] = fresh();
            }
            format!("w{k} close_tab {} -> {text}", names.tab(tab))
        }
        11 | 12 => {
            let forward = rng.flag();
            format!(
                "w{k} cycle {forward} -> {}",
                m.navigate(TabNav::Cycle(forward))
            )
        }
        13 => {
            let number = 1 + rng.below(9);
            format!(
                "w{k} number {number} -> {}",
                m.navigate(TabNav::Number(number))
            )
        }
        14 | 15 => {
            let index = rng.below(tabs.len() + 1);
            format!("w{k} index {index} -> {}", m.navigate(TabNav::Index(index)))
        }
        16 => {
            let space = pick_space(rng);
            format!(
                "w{k} select_space {} -> {}",
                space.get(),
                m.select_space(space)
            )
        }
        17 => {
            let (space, to) = (pick_space(rng), rng.below(spaces.len() + 1));
            format!(
                "w{k} move_space {} {to} -> {}",
                space.get(),
                m.move_space(space, to)
            )
        }
        18 | 19 => {
            let (tab, space) = (pick_tab(rng), pick_space(rng));
            let index = if rng.below(4) == 0 {
                usize::MAX
            } else {
                rng.below(4)
            };
            format!(
                "w{k} move_tab_to_space {} {} {index} -> {}",
                names.tab(tab),
                space.get(),
                m.move_tab_to_space(tab, space, index)
            )
        }
        20 => {
            let tab = pick_tab(rng);
            let cwd = rng.flag().then(|| format!("/moved/dir{n}"));
            format!(
                "w{k} move_tab_to_new_space {} {cwd:?} -> {}",
                names.tab(tab),
                m.move_tab_to_new_space(tab, cwd.clone())
            )
        }
        21 | 22 => {
            let (pane, tab) = (pick_pane(rng), pick_tab(rng));
            format!(
                "w{k} move_pane {} into {} -> {:?}",
                names.pane(pane),
                names.tab(tab),
                m.move_pane(pane, PaneDrop::IntoTab(tab))
            )
        }
        23 | 24 => {
            let (pane, space, index) = (pick_pane(rng), pick_space(rng), rng.below(4));
            format!(
                "w{k} move_pane {} new tab in {} at {index} -> {:?}",
                names.pane(pane),
                space.get(),
                m.move_pane(pane, PaneDrop::NewTab { space, index })
            )
        }
        25 => {
            let (from, to) = (rng.below(tabs.len() + 1), rng.below(tabs.len() + 1));
            format!("w{k} reorder {from} {to} -> {}", m.reorder_tabs(from, to))
        }
        26 => {
            let space = pick_space(rng);
            let name = ["api", "  ", "ops\u{7}", "", "long name"][rng.below(5)];
            format!(
                "w{k} rename_space {} {name:?} -> {}",
                space.get(),
                m.rename_space(space, name)
            )
        }
        27 => {
            let tab = pick_tab(rng);
            let title = [Some("build"), None, Some("  "), Some("logs\u{1b}")][rng.below(4)];
            format!(
                "w{k} rename_tab {} {title:?} -> {}",
                names.tab(tab),
                m.rename_tab(tab, title)
            )
        }
        28 | 29 => {
            let pane = pick_pane(rng);
            let bell = rng.flag();
            let set = if bell {
                m.note_bell(pane)
            } else {
                m.note_activity(pane)
            };
            format!(
                "w{k} note {} {} -> {set}",
                if bell { "bell" } else { "activity" },
                names.pane(pane)
            )
        }
        30 => {
            let what = rng.below(3);
            let pane = pick_pane(rng);
            let forward = rng.flag();
            let did = m.active_tab_mut().is_some_and(|t| match what {
                0 => t.toggle_zoom(),
                1 => t.focus_cycle(forward),
                _ => t.focus(pane),
            });
            format!("w{k} tab_op {what} {} {forward} -> {did}", names.pane(pane))
        }
        31 => {
            // What the window glue sends straight to the sidebar (`Win::sidebar_send`).
            let pane = pick_pane(rng);
            let now = Duration::from_secs(n as u64);
            let command = match rng.below(9) {
                0 => Command::Status {
                    pane: pane_ref(pane),
                    event: Event::CommandRunning { running: true },
                    now,
                },
                1 => Command::Status {
                    pane: pane_ref(pane),
                    event: Event::CommandFinished {
                        ran: true,
                        status: Some(i32::from(rng.flag())),
                    },
                    now,
                },
                2 => Command::Status {
                    pane: pane_ref(pane),
                    event: Event::Bell,
                    now,
                },
                3 => Command::Status {
                    pane: pane_ref(pane),
                    event: Event::Output,
                    now,
                },
                4 => Command::SetWindowKey(rng.flag()),
                5 => Command::SetWindowVisible(rng.flag()),
                6 => Command::SetExpanded {
                    target: if rng.flag() {
                        RowTarget::Tab(tab_ref(pick_tab(rng)))
                    } else {
                        RowTarget::Space(pick_space(rng))
                    },
                    expanded: rng.flag(),
                },
                7 => Command::SetShown([None, Some(true), Some(false)][rng.below(3)]),
                _ => Command::FocusPane(pane_ref(pane)),
            };
            let kind = format!("{command:?}");
            let kind = kind.split([' ', '(', '{']).next().unwrap_or("").to_owned();
            let changed = m.sidebar.apply(command).map(|a| a.changed);
            format!("w{k} sidebar {kind} {} -> {changed:?}", names.pane(pane))
        }
        32 => {
            // A tab moves to the other window, as `Win::move_tab` does it (B-009).
            let tab = pick_tab(rng);
            let count = models[k].tab(tab).map_or(0, |t| t.panes().len());
            let head = format!("w{k} move_tab {} to w{other}", names.tab(tab));
            if let Err(e) = models[other].can_receive_tab(count) {
                return format!("{head} -> refused {e:?}");
            }
            let statuses = models[k].tab_statuses(tab);
            let from = models[k].index_of(tab).unwrap_or(0);
            let Some(moved) = models[k].detach_tab(tab) else {
                return format!("{head} -> not detached");
            };
            let emptied = models[k].tab_count() == 0;
            let index = rng.below(models[other].tab_count() + 2);
            match models[other].receive_tab(moved, index, &statuses) {
                Ok(()) => {
                    if emptied {
                        models[k] = fresh();
                    }
                    format!("{head} at {index} -> ok emptied={emptied}")
                }
                Err((e, tab)) => {
                    let back = if emptied {
                        models[k].adopt_window(*tab, &statuses).is_ok()
                    } else {
                        let ok = models[k].receive_tab(*tab, from, &statuses).is_ok();
                        ok && models[k].navigate(TabNav::Index(from))
                    };
                    format!("{head} at {index} -> {e:?} back={back}")
                }
            }
        }
        _ => {
            // A tab is torn off into a window of its own, which takes the other slot.
            let tab = pick_tab(rng);
            let head = format!("w{k} tear_off {} to w{other}", names.tab(tab));
            if models[k].tab_count() < 2 {
                return format!("{head} -> only tab");
            }
            let statuses = models[k].tab_statuses(tab);
            let Some(moved) = models[k].detach_tab(tab) else {
                return format!("{head} -> not detached");
            };
            models[other] = fresh();
            let adopted = models[other].adopt_window(moved, &statuses).is_ok();
            format!("{head} -> adopted={adopted}")
        }
    }
}

/// The whole run: one line per operation with the hash of both windows' state after it, and
/// the full state at the end of each seed.
fn run() -> String {
    let mut out = String::new();
    for seed in SEEDS {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut names = Names::default();
        let mut models = [fresh(), fresh()];
        let _ = writeln!(out, "seed {seed}");
        for n in 0..OPS {
            let line = step(&mut rng, &mut models, &mut names, n);
            let state = format!(
                "{}{}",
                dump(0, &mut models[0], &mut names),
                dump(1, &mut models[1], &mut names)
            );
            let _ = writeln!(out, "{n:03} {line} | {:016x}", fnv(&state));
            if n + 1 == OPS || (n + 1) % 50 == 0 {
                out.push_str(&state);
            }
        }
    }
    out
}

/// Leaves `bytes` in `target/r6-actual/<name>` for a diff against the recorded file.
pub(super) fn save_actual(name: &str, bytes: &[u8]) {
    let dir = std::path::Path::new(ACTUAL_DIR);
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(name), bytes);
}

#[test]
fn the_tab_model_replays_the_recorded_run() {
    let actual = run();
    if actual == RECORDED {
        return;
    }
    save_actual("trace.txt", actual.as_bytes());
    let line = actual
        .lines()
        .zip(RECORDED.lines())
        .position(|(a, b)| a != b)
        .unwrap_or_else(|| actual.lines().count().min(RECORDED.lines().count()));
    panic!(
        "the run differs from tests/data/r6/trace.txt at line {}:\n  recorded: {}\n  actual:   {}\n\
         the full actual text is in target/r6-actual/trace.txt",
        line + 1,
        RECORDED.lines().nth(line).unwrap_or("<end>"),
        actual.lines().nth(line).unwrap_or("<end>"),
    );
}

#[test]
fn the_run_is_the_same_twice() {
    // Guards the test itself: no clock, no hash map order and no shared id reaches the text.
    assert_eq!(run(), run());
}
