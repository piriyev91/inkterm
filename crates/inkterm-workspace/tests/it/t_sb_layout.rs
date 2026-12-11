//! T-SB-LAYOUT, T-SB-DEADLINE and T-SB-NOAGENTS: the view geometry, presentation rules, strip,
//! scroll, running time, the elapsed deadline and the row kinds.
#![allow(clippy::expect_used, clippy::float_cmp)] // fixtures: a failed expect fails the test; exact geometry

use std::cell::Cell;
use std::time::Duration;

use crate::common::{Names, input, p, sample, t};
use inkterm_workspace::config::{
    Collapse, Detail, Mode, Presentation, SidebarConfig, presentation,
};
use inkterm_workspace::view::row_height;
use inkterm_workspace::{
    Command, Dir, Event, Labels, Mark, PaneRef, RowTarget, Sidebar, Space, TabRef, ViewInput,
};

/// T-SB-LAYOUT: row height is the larger of 20 and cell + 2.
#[test]
fn t_sb_layout_row_height_is_the_larger_of_20_and_cell_plus_2() {
    assert_eq!(row_height(12.0), 20.0);
    assert_eq!(row_height(19.0), 21.0);
    assert_eq!(row_height(20.0), 22.0);
}

/// T-SB-LAYOUT: the pane area starts at the sidebar width; rows stay beside it.
#[test]
fn t_sb_layout_pane_area_starts_at_the_sidebar_width() {
    let (sb, ..) = sample();
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view = sb.view(&input(&config, 1200.0), &Names);
    assert_eq!(view.presentation, Presentation::Expanded);
    assert_eq!(view.pane_origin_x, 220.0);
    assert!(
        view.tab_bar_hidden,
        "an expanded sidebar hides the tab bar (D297)"
    );
    for row in &view.rows {
        assert!(row.rect.x + row.rect.w <= 220.0 + 1e-9);
    }
    assert!(view.header.is_some());
}

/// T-SB-LAYOUT: rows are space, tab and pane with indents 0, 10 and 20.
#[test]
fn t_sb_layout_rows_have_indents_0_10_20() {
    let (sb, s1, ..) = sample();
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view = sb.view(&input(&config, 1200.0), &Names);
    let kinds: Vec<(RowTarget, f64)> = view.rows.iter().map(|r| (r.target, r.indent)).collect();
    assert_eq!(kinds[0], (RowTarget::Space(s1), 0.0));
    assert_eq!(kinds[1], (RowTarget::Tab(t(1)), 10.0));
    assert_eq!(kinds[2], (RowTarget::Pane(p(1)), 20.0));
    assert_eq!(kinds[3], (RowTarget::Pane(p(2)), 20.0));
    assert_eq!(kinds[4], (RowTarget::Tab(t(2)), 10.0));
    assert_eq!(view.rows[2].secondary.as_deref(), Some("cwd-1"));
    assert!(view.rows[0].active, "the shown space is marked active");
    assert!(view.rows[1].active, "the shown tab is marked active");
}

/// T-SB-LAYOUT: a tab with one pane has no pane rows and no disclosure.
#[test]
fn t_sb_layout_single_pane_tab_has_no_children() {
    let (sb, ..) = sample();
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view = sb.view(&input(&config, 1200.0), &Names);
    let tab2 = view
        .rows
        .iter()
        .find(|r| r.target == RowTarget::Tab(t(2)))
        .expect("tab 2 row");
    assert!(tab2.disclosure.is_none());
    assert!(!view.rows.iter().any(|r| r.target == RowTarget::Pane(p(3))));
}

/// T-SB-LAYOUT: a collapsed sidebar is a 40 pt strip with one cell per space and no rows.
#[test]
fn t_sb_layout_collapsed_is_a_strip_without_rows() {
    let (mut sb, ..) = sample();
    sb.apply(Command::SetShown(Some(false))).expect("collapse");
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view = sb.view(&input(&config, 1200.0), &Names);
    assert_eq!(view.presentation, Presentation::Strip);
    assert_eq!(view.width, 40.0);
    assert!(view.rows.is_empty() && view.header.is_none());
    let letters: Vec<char> = view.strip.iter().map(|c| c.letter).collect();
    assert_eq!(letters, vec!['A', '2', '3'], "the two W names get digits");
}

/// T-SB-LAYOUT: the strip digits are 1..8 (matching Cmd+Ctrl+n); position 9 and later keep the
/// letter.
#[test]
fn t_sb_layout_strip_digits_stop_at_eight() {
    let mut sb = Sidebar::new();
    for n in 1..=9 {
        sb.apply(Command::AddSpace {
            cwd: None,
            tab: t(n),
            pane: p(n),
        })
        .expect("space");
    }
    sb.apply(Command::SetShown(Some(false))).expect("collapse");
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view = sb.view(&input(&config, 1200.0), &Names);
    assert_eq!(view.strip[0].letter, '1');
    assert_eq!(view.strip[7].letter, '8');
    assert_eq!(view.strip[8].letter, 'W', "the ninth keeps its letter");
}

/// T-SB-LAYOUT: hidden mode and a single space hide the sidebar; the override can open it.
#[test]
fn t_sb_layout_hidden_mode_and_one_space_hide_the_sidebar() {
    let config = SidebarConfig {
        mode: Mode::Never,
        ..SidebarConfig::default()
    };
    assert_eq!(presentation(&config, None, 5, false), Presentation::Hidden);
    let auto = SidebarConfig::default();
    assert_eq!(presentation(&auto, None, 1, false), Presentation::Hidden);
    assert_eq!(presentation(&auto, None, 2, false), Presentation::Expanded);
    assert_eq!(
        presentation(&auto, Some(false), 2, false),
        Presentation::Strip
    );
    let hidden_when_collapsed = SidebarConfig {
        collapsed: Collapse::Hidden,
        ..auto
    };
    assert_eq!(
        presentation(&hidden_when_collapsed, Some(false), 2, false),
        Presentation::Hidden
    );
    assert_eq!(
        presentation(&auto, None, 2, true),
        Presentation::Strip,
        "narrow windows collapse"
    );
}

/// T-SB-LAYOUT: a narrow window collapses without changing the saved override.
#[test]
fn t_sb_layout_narrow_window_collapses_without_touching_the_override() {
    let (sb, ..) = sample();
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view = sb.view(
        &ViewInput {
            pane_area_min_w: 1000.0,
            ..input(&config, 1100.0)
        },
        &Names,
    );
    assert_ne!(view.presentation, Presentation::Expanded);
    assert_eq!(sb.shown_override(), None, "the override is not touched");
}

/// T-SB-LAYOUT: the scroll offset is clamped and only rows in view are emitted.
#[test]
fn t_sb_layout_scroll_is_clamped_and_only_visible_rows_are_emitted() {
    let (sb, ..) = sample();
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let short = ViewInput {
        content_h: 90.0,
        scroll: 10_000.0,
        ..input(&config, 1200.0)
    };
    let view = sb.view(&short, &Names);
    assert_eq!(view.scroll, view.max_scroll);
    assert!(view.max_scroll > 0.0);
    assert!(view.rows.len() < 7);
    let top = view.rows.first().map_or(0.0, |r| r.rect.y);
    assert!(
        top < 60.0,
        "rows scrolled under the header are not emitted above it"
    );
}

/// T-SB-LAYOUT: the pane origin follows the width, the clamp, and the strip.
#[test]
fn t_sb_layout_pane_origin_follows_width_and_strip() {
    let (mut sb, ..) = sample();
    let config = SidebarConfig {
        width_pt: 300.0,
        ..SidebarConfig::default()
    };
    assert_eq!(
        sb.view(&input(&config, 1200.0), &Names).pane_origin_x,
        300.0
    );
    sb.apply(Command::SetWidth(Some(9_999.0))).expect("width");
    assert_eq!(
        sb.view(&input(&config, 1200.0), &Names).pane_origin_x,
        400.0,
        "clamped to 400"
    );
    sb.apply(Command::SetShown(Some(false))).expect("collapse");
    assert_eq!(sb.view(&input(&config, 1200.0), &Names).pane_origin_x, 40.0);
}

/// T-SB-DEADLINE: a running pane shows its time, and the deadline is the next text change.
#[test]
fn t_sb_deadline_running_time_and_next_change() {
    let (mut sb, ..) = sample();
    sb.apply(Command::SetWindowKey(true)).expect("key");
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    sb.apply(Command::Status {
        pane: p(1),
        event: Event::CommandRunning { running: true },
        now: Duration::from_secs(100),
    })
    .expect("status");
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view_input = ViewInput {
        now: Duration::from_secs(130),
        ..input(&config, 1200.0)
    };
    let view = sb.view(&view_input, &Names);
    let pane1 = view
        .rows
        .iter()
        .find(|r| r.target == RowTarget::Pane(p(1)))
        .expect("pane 1");
    assert_eq!(pane1.elapsed.as_deref(), Some("30s"));
    assert_eq!(
        sb.next_deadline(&view_input, &Names),
        Some(Duration::from_secs(131))
    );
    let minimal = SidebarConfig {
        detail: Detail::Minimal,
        ..SidebarConfig::default()
    };
    let minimal_input = ViewInput {
        config: &minimal,
        ..view_input
    };
    let view = sb.view(&minimal_input, &Names);
    let pane1 = view
        .rows
        .iter()
        .find(|r| r.target == RowTarget::Pane(p(1)))
        .expect("pane 1");
    assert_eq!(pane1.elapsed, None, "minimal detail has no running time");
    assert_eq!(pane1.secondary, None);
    assert_eq!(sb.next_deadline(&minimal_input, &Names), None);
}

/// T-SB-DEADLINE: a visible window that is not key keeps its deadline (FR-SB-7, D280).
#[test]
fn t_sb_deadline_visible_non_key_window_keeps_its_deadline() {
    let (mut sb, ..) = sample();
    sb.apply(Command::Status {
        pane: p(1),
        event: Event::CommandRunning { running: true },
        now: Duration::from_secs(0),
    })
    .expect("status");
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view_input = ViewInput {
        now: Duration::from_secs(5),
        ..input(&config, 1200.0)
    };
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    assert_eq!(
        sb.next_deadline(&view_input, &Names),
        Some(Duration::from_secs(6)),
        "not key"
    );
}

/// T-SB-DEADLINE: an occluded or minimised window has no deadline.
#[test]
fn t_sb_deadline_occluded_window_has_none() {
    let (mut sb, ..) = sample();
    sb.apply(Command::SetWindowKey(true)).expect("key");
    sb.apply(Command::Status {
        pane: p(1),
        event: Event::CommandRunning { running: true },
        now: Duration::from_secs(0),
    })
    .expect("status");
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view_input = ViewInput {
        now: Duration::from_secs(5),
        ..input(&config, 1200.0)
    };
    assert_eq!(sb.next_deadline(&view_input, &Names), None, "not visible");
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    assert!(sb.next_deadline(&view_input, &Names).is_some());
    sb.apply(Command::SetWindowVisible(false))
        .expect("occluded");
    assert_eq!(sb.next_deadline(&view_input, &Names), None, "occluded");
}

/// T-SB-DEADLINE: a collapsed sidebar has no deadline.
#[test]
fn t_sb_deadline_collapsed_sidebar_has_none() {
    let (mut sb, ..) = sample();
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    sb.apply(Command::Status {
        pane: p(1),
        event: Event::CommandRunning { running: true },
        now: Duration::from_secs(0),
    })
    .expect("status");
    sb.apply(Command::SetShown(Some(false))).expect("collapse");
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view_input = ViewInput {
        now: Duration::from_secs(5),
        ..input(&config, 1200.0)
    };
    assert_eq!(sb.next_deadline(&view_input, &Names), None, "collapsed");
}

/// T-SB-DEADLINE: an idle sidebar (no running command) has no deadline.
#[test]
fn t_sb_deadline_idle_has_none() {
    let (mut sb, ..) = sample();
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view_input = ViewInput {
        now: Duration::from_secs(5),
        ..input(&config, 1200.0)
    };
    assert_eq!(sb.next_deadline(&view_input, &Names), None, "idle");
}

/// T-SB-DEADLINE: a running row scrolled out of view adds no deadline.
#[test]
fn t_sb_deadline_row_not_in_view_has_none() {
    let (mut sb, ..) = sample();
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    sb.apply(Command::Status {
        pane: p(1),
        event: Event::CommandRunning { running: true },
        now: Duration::from_secs(0),
    })
    .expect("status");
    // Content 80 pt: the first pane row starts at y 88, below the visible area.
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view_input = ViewInput {
        content_h: 80.0,
        now: Duration::from_secs(5),
        ..input(&config, 1200.0)
    };
    let view = sb.view(&view_input, &Names);
    assert!(!view.rows.iter().any(|r| r.target == RowTarget::Pane(p(1))));
    assert_eq!(
        sb.next_deadline(&view_input, &Names),
        None,
        "the running row is not in view"
    );
}

/// Counts label requests. Labels are asked only while a view is built, so a zero count shows that
/// no view was built (FR-SB-16 R2).
struct CountingNames(Cell<usize>);

impl Labels for CountingNames {
    fn tab_label(&self, tab: TabRef) -> String {
        self.0.set(self.0.get() + 1);
        Names.tab_label(tab)
    }
    fn pane_label(&self, pane: PaneRef) -> String {
        self.0.set(self.0.get() + 1);
        Names.pane_label(pane)
    }
    fn pane_detail(&self, pane: PaneRef) -> Option<String> {
        self.0.set(self.0.get() + 1);
        Names.pane_detail(pane)
    }
}

/// T-SB-DEADLINE, FR-SB-16 R2: `next_deadline` returns `None` without building a view whenever
/// the sidebar is hidden, collapsed, occluded, minimal or has no elapsed text; an expanded and
/// visible sidebar still builds one and keeps its deadline.
#[test]
fn t_sb_deadline_returns_none_without_building_a_view() {
    let (mut sb, ..) = sample();
    sb.apply(Command::SetWindowKey(true)).expect("key");
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    sb.apply(Command::Status {
        pane: p(1),
        event: Event::CommandRunning { running: true },
        now: Duration::from_secs(0),
    })
    .expect("status");
    let standard = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let never = SidebarConfig {
        mode: Mode::Never,
        elapsed: true,
        ..SidebarConfig::default()
    };
    let hidden = SidebarConfig {
        collapsed: Collapse::Hidden,
        ..SidebarConfig::default()
    };
    let minimal = SidebarConfig {
        detail: Detail::Minimal,
        ..SidebarConfig::default()
    };
    let no_elapsed = SidebarConfig {
        elapsed: false,
        ..SidebarConfig::default()
    };
    // (name, config, window width, the Cmd+B override)
    let cases: [(&str, &SidebarConfig, f64, Option<bool>); 4] = [
        ("mode never", &never, 1200.0, None),
        ("collapsed strip", &standard, 1200.0, Some(false)),
        ("narrow window", &standard, 300.0, None),
        ("minimal detail", &minimal, 1200.0, None),
    ];
    let now = Duration::from_secs(5);
    for (name, config, window_w, shown) in cases {
        sb.apply(Command::SetShown(shown)).expect("shown override");
        let counter = CountingNames(Cell::new(0));
        let view_input = ViewInput {
            now,
            ..input(config, window_w)
        };
        assert_eq!(sb.next_deadline(&view_input, &counter), None, "{name}");
        assert_eq!(counter.0.get(), 0, "{name}: no view was built");
    }

    // Hidden by the collapse setting with the override off (Hidden collapse, Cmd+B hides it).
    sb.apply(Command::SetShown(Some(false))).expect("hide");
    let counter = CountingNames(Cell::new(0));
    let view_input = ViewInput {
        now,
        ..input(&hidden, 1200.0)
    };
    assert_eq!(sb.next_deadline(&view_input, &counter), None, "hidden");
    assert_eq!(counter.0.get(), 0, "hidden: no view was built");

    // Occluded window: the config and presentation would allow a deadline, the window does not.
    sb.apply(Command::SetShown(None)).expect("auto");
    sb.apply(Command::SetWindowVisible(false))
        .expect("occluded");
    let counter = CountingNames(Cell::new(0));
    let view_input = ViewInput {
        now,
        ..input(&standard, 1200.0)
    };
    assert_eq!(sb.next_deadline(&view_input, &counter), None, "occluded");
    assert_eq!(counter.0.get(), 0, "occluded: no view was built");

    // Elapsed text off: no deadline, and no view.
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    let counter = CountingNames(Cell::new(0));
    let view_input = ViewInput {
        now,
        ..input(&no_elapsed, 1200.0)
    };
    assert_eq!(sb.next_deadline(&view_input, &counter), None, "elapsed off");
    assert_eq!(counter.0.get(), 0, "elapsed off: no view was built");

    // Expanded and visible: the view is built and the deadline is unchanged.
    let counter = CountingNames(Cell::new(0));
    let view_input = ViewInput {
        now,
        ..input(&standard, 1200.0)
    };
    assert_eq!(
        sb.next_deadline(&view_input, &counter),
        Some(Duration::from_secs(6)),
        "expanded and visible"
    );
    assert!(counter.0.get() > 0, "expanded: a view was built");
}

/// T-SB-STATUS, D-SB-ak: a tab with exactly one pane shows the running state and elapsed text
/// on its tab row (no pane row), its deadline is the next change of that text, a repeated start
/// keeps the first start, and no view is built in the states where the deadline is `None`.
#[test]
fn t_sb_status_single_pane_tab_shows_elapsed_on_the_tab_row() {
    let mut sb = Sidebar::new();
    sb.apply(Command::AddSpace {
        cwd: None,
        tab: t(1),
        pane: p(1),
    })
    .expect("single-pane space");
    sb.apply(Command::SetWindowKey(true)).expect("key");
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    let started = sb
        .apply(Command::Status {
            pane: p(1),
            event: Event::CommandRunning { running: true },
            now: Duration::from_secs(100),
        })
        .expect("start");
    assert!(started.changed);
    // A repeated start while running keeps the first start and changes nothing (D-SB-aj).
    let repeated = sb
        .apply(Command::Status {
            pane: p(1),
            event: Event::CommandRunning { running: true },
            now: Duration::from_secs(110),
        })
        .expect("repeat");
    assert!(!repeated.changed);

    let config = SidebarConfig {
        mode: Mode::Always,
        elapsed: true,
        ..SidebarConfig::default()
    };
    let labels = CountingNames(Cell::new(0));
    let view_input = ViewInput {
        now: Duration::from_secs(130),
        ..input(&config, 1200.0)
    };
    let view = sb.view(&view_input, &labels);
    assert!(
        view.rows.iter().all(|r| r.target != RowTarget::Pane(p(1))),
        "no pane row for a single-pane tab"
    );
    let tab_row = view
        .rows
        .iter()
        .find(|r| r.target == RowTarget::Tab(t(1)))
        .expect("tab row");
    assert_eq!(tab_row.mark, Some(Mark::Running));
    assert_eq!(tab_row.elapsed.as_deref(), Some("30s"));
    assert_eq!(
        sb.next_deadline(&view_input, &labels),
        Some(Duration::from_secs(131)),
        "the tick covers the single-pane tab row"
    );

    // Each state with no deadline asks no label, so no view is built.
    let minimal = SidebarConfig {
        detail: Detail::Minimal,
        ..config
    };
    let no_elapsed = SidebarConfig {
        elapsed: false,
        ..config
    };
    let never = SidebarConfig {
        mode: Mode::Never,
        ..config
    };
    let states: [(&str, &SidebarConfig, f64); 4] = [
        ("minimal", &minimal, 1200.0),
        ("elapsed off", &no_elapsed, 1200.0),
        ("mode never", &never, 1200.0),
        ("narrow window", &config, 200.0),
    ];
    for (name, cfg, window_w) in states {
        let counter = CountingNames(Cell::new(0));
        let input_here = ViewInput {
            now: Duration::from_secs(130),
            ..input(cfg, window_w)
        };
        assert_eq!(sb.next_deadline(&input_here, &counter), None, "{name}");
        assert_eq!(counter.0.get(), 0, "{name}: no view was built");
    }
    sb.apply(Command::SetShown(Some(false))).expect("collapse");
    let counter = CountingNames(Cell::new(0));
    assert_eq!(sb.next_deadline(&view_input, &counter), None, "strip");
    assert_eq!(counter.0.get(), 0, "strip: no view was built");
    sb.apply(Command::SetShown(None)).expect("expand");
    sb.apply(Command::SetWindowVisible(false))
        .expect("occluded");
    let counter = CountingNames(Cell::new(0));
    assert_eq!(sb.next_deadline(&view_input, &counter), None, "occluded");
    assert_eq!(counter.0.get(), 0, "occluded: no view was built");
}

/// T-SB-LAYOUT: focus and close keep the status table clean.
#[test]
fn t_sb_layout_focus_and_close_keep_the_status_table_clean() {
    let (mut sb, ..) = sample();
    sb.apply(Command::FocusPane(p(2))).expect("focus");
    assert_eq!(sb.focused(), Some(p(2)));
    sb.apply(Command::Status {
        pane: p(2),
        event: Event::Output,
        now: Duration::ZERO,
    })
    .expect("out");
    sb.apply(Command::RemovePane(p(2))).expect("close");
    assert_eq!(sb.focused(), None);
    assert_eq!(sb.status().pane(p(2)).mark(), None);
    assert!(sb.apply(Command::FocusPane(p(2))).is_err());
}

/// T-SB-LAYOUT: a shown tab in a key, visible window is seen; a background tab is not.
#[test]
fn t_sb_layout_shown_pane_is_seen_and_background_is_not() {
    let (mut sb, s1, s2, _s3) = sample();
    sb.apply(Command::SetWindowKey(true)).expect("key");
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    sb.apply(Command::Status {
        pane: p(3),
        event: Event::Output,
        now: Duration::ZERO,
    })
    .expect("output in tab 2 (not shown)");
    assert!(
        sb.status().pane(p(3)).output_unseen(),
        "tab 2 is background: unseen"
    );
    sb.apply(Command::SelectSpace(s2)).expect("switch space");
    sb.apply(Command::SelectSpace(s1)).expect("switch back");
    sb.apply(Command::Status {
        pane: p(1),
        event: Event::Bell,
        now: Duration::ZERO,
    })
    .expect("bell");
    assert!(
        !sb.status().pane(p(1)).bell_unseen(),
        "the shown pane in a key window is seen"
    );
}

/// T-SB-LAYOUT: cycling and numbering through commands.
#[test]
fn t_sb_layout_cycling_and_numbering_through_commands() {
    let (mut sb, s1, s2, s3) = sample();
    sb.apply(Command::CycleSpace(Dir::Prev)).expect("prev");
    assert_eq!(sb.workspaces().active_space().map(Space::id), Some(s3));
    sb.apply(Command::GotoSpace(2)).expect("goto 2");
    assert_eq!(sb.workspaces().active_space().map(Space::id), Some(s2));
    sb.apply(Command::GotoSpace(9)).expect("goto last");
    assert_eq!(sb.workspaces().active_space().map(Space::id), Some(s3));
    sb.apply(Command::SelectSpace(s1)).expect("back");
    sb.apply(Command::CycleTab(Dir::Next)).expect("next tab");
    assert_eq!(sb.workspaces().shown_tab(), Some(t(2)));
}

/// T-SB-NOAGENTS: the row model has three kinds (space, tab, pane), and no source of the
/// sidebar mentions agents. Guards section 1.2 (no agent panel, no agent detection).
#[test]
fn t_sb_noagents_row_kinds_and_sources() {
    fn kind(row: &RowTarget) -> u8 {
        match row {
            RowTarget::Space(_) => 0,
            RowTarget::Tab(_) => 1,
            RowTarget::Pane(_) => 2,
        }
    }
    let (sb, ..) = sample();
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view = sb.view(&input(&config, 1200.0), &Names);
    assert!(view.rows.iter().all(|r| kind(&r.target) <= 2));
    // Every source file, comment lines and trailing comments ignored: identifiers and string
    // literals must not say "agent" in any case.
    let src_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut scanned = 0;
    for entry in std::fs::read_dir(src_dir).expect("src dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("read source");
        scanned += 1;
        for (number, line) in source.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            assert!(
                !code.to_lowercase().contains("agent"),
                "{}:{} mentions agents",
                path.display(),
                number + 1
            );
        }
    }
    assert!(
        scanned >= 10,
        "the guard must scan every source file, scanned {scanned}"
    );
}

/// T-SB-LAYOUT: config words parse; a non-finite width gives the default.
#[test]
fn t_sb_layout_config_words_parse() {
    assert_eq!(Mode::parse("auto"), Some(Mode::Auto));
    assert_eq!(Mode::parse("sometimes"), None);
    assert_eq!(Collapse::parse("hidden"), Some(Collapse::Hidden));
    assert_eq!(Detail::parse("minimal"), Some(Detail::Minimal));
    assert_eq!(inkterm_workspace::config::clamp_width(f64::NAN), 220.0);
}

/// T-SB-LAYOUT: a strip cell is at least `STRIP_CELL_MIN_PT` high and the cells never overlap,
/// so a status mark sits below its letter (FR-SB-5).
#[test]
fn t_sb_layout_strip_cells_hold_letter_and_mark() {
    let (mut sb, ..) = sample();
    sb.apply(Command::SetShown(Some(false))).expect("collapse");
    let config = SidebarConfig {
        elapsed: true,
        ..SidebarConfig::default()
    };
    let view = sb.view(&input(&config, 1200.0), &Names);
    assert!(view.strip.len() >= 2);
    for cell in &view.strip {
        assert!(cell.rect.h >= inkterm_workspace::view::STRIP_CELL_MIN_PT);
    }
    for pair in view.strip.windows(2) {
        assert!(
            pair[1].rect.y >= pair[0].rect.y + pair[0].rect.h,
            "cells overlap"
        );
    }
}
