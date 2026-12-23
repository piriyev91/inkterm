//! Fixtures shared by the layout and hit suites.
#![allow(dead_code, clippy::expect_used)] // each suite uses a part of these helpers

use std::time::Duration;

use inkterm_workspace::{
    Command, Labels, PaneRef, RowTarget, Sidebar, SidebarConfig, Space, SpaceId, TabRef, ViewInput,
};

pub struct Names;

impl Labels for Names {
    fn tab_label(&self, tab: TabRef) -> String {
        format!("tab {}", tab.get())
    }
    fn pane_label(&self, pane: PaneRef) -> String {
        format!("pane {}", pane.get())
    }
    fn pane_detail(&self, pane: PaneRef) -> Option<String> {
        Some(format!("cwd-{}", pane.get()))
    }
}

pub fn t(n: u64) -> TabRef {
    TabRef::new(n)
}

pub fn p(n: u64) -> PaneRef {
    PaneRef::new(n)
}

/// Three spaces; space 1 has two tabs, the first split into two panes. Space 1 is shown with
/// tab 1 shown and expanded.
pub fn sample() -> (Sidebar, SpaceId, SpaceId, SpaceId) {
    let mut sb = Sidebar::new();
    sb.apply(Command::AddSpace {
        cwd: Some("/x/api".to_owned()),
        tab: t(1),
        pane: p(1),
    })
    .expect("space 1");
    sb.apply(Command::AddPane {
        tab: t(1),
        pane: p(2),
    })
    .expect("split");
    sb.apply(Command::AddTab {
        space: sb.workspaces().spaces()[0].id(),
        tab: t(2),
        pane: p(3),
    })
    .expect("tab 2");
    sb.apply(Command::AddSpace {
        cwd: None,
        tab: t(3),
        pane: p(4),
    })
    .expect("space 2");
    sb.apply(Command::AddSpace {
        cwd: Some("/x/web".to_owned()),
        tab: t(4),
        pane: p(5),
    })
    .expect("space 3");
    let ids: Vec<SpaceId> = sb.workspaces().spaces().iter().map(Space::id).collect();
    sb.apply(Command::SelectSpace(ids[0]))
        .expect("show space 1");
    sb.apply(Command::SelectTab(t(1))).expect("show tab 1");
    sb.apply(Command::SetExpanded {
        target: RowTarget::Tab(t(1)),
        expanded: true,
    })
    .expect("expand tab 1");
    (sb, ids[0], ids[1], ids[2])
}

pub fn input(config: &SidebarConfig, window_w: f64) -> ViewInput<'_> {
    ViewInput {
        config,
        window_w,
        content_h: 800.0,
        cell_h: 16.0,
        cell_w: 8.0,
        waiting: 0,
        title_inset: 28.0,
        pane_area_min_w: 300.0,
        narrow: None,
        scroll: 0.0,
        now: Duration::from_secs(0),
    }
}
