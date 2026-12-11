//! Narrow-window state supplied by the caller (D-SB-v): `ViewInput::narrow` overrides the
//! stateless rule, and `None` keeps it.
#![allow(clippy::expect_used)]

use std::time::Duration;

use crate::common::{Names, input, p, sample};
use inkterm_workspace::config::{Collapse, Presentation, STRIP_WIDTH_PT, SidebarConfig};
use inkterm_workspace::{Command, Event, ViewInput};

/// A config whose collapsed form is the strip, the default.
fn strip_config() -> SidebarConfig {
    SidebarConfig {
        collapsed: Collapse::Strip,
        elapsed: true,
        ..SidebarConfig::default()
    }
}

/// The input at 5 s on a window of the given width.
fn at_5s(config: &SidebarConfig, window_w: f64) -> ViewInput<'_> {
    ViewInput {
        now: Duration::from_secs(5),
        ..input(config, window_w)
    }
}

/// T-SB-NARROW: `None` computes the narrow state from the window width, as before.
#[test]
fn t_sb_narrow_none_keeps_the_stateless_rule() {
    let (sb, ..) = sample();
    let config = strip_config();
    // 1200 - 220 = 980 >= 300: expanded. 400 - 220 = 180 < 300: collapsed.
    let wide = sb.view(&input(&config, 1200.0), &Names);
    assert_eq!(wide.presentation, Presentation::Expanded);
    let narrow = sb.view(&input(&config, 400.0), &Names);
    assert_eq!(narrow.presentation, Presentation::Strip);
    assert!((narrow.width - STRIP_WIDTH_PT).abs() < f64::EPSILON);
}

/// T-SB-NARROW: `Some(true)` collapses a window that the stateless rule would show expanded.
#[test]
fn t_sb_narrow_some_true_overrides_a_wide_window() {
    let (sb, ..) = sample();
    let config = strip_config();
    let forced = ViewInput {
        narrow: Some(true),
        ..input(&config, 1200.0)
    };
    let view = sb.view(&forced, &Names);
    assert_eq!(view.presentation, Presentation::Strip);
    assert!((view.width - STRIP_WIDTH_PT).abs() < f64::EPSILON);
}

/// T-SB-NARROW: `Some(false)` keeps a window expanded that the stateless rule would collapse.
#[test]
fn t_sb_narrow_some_false_overrides_a_narrow_window() {
    let (sb, ..) = sample();
    let config = strip_config();
    let forced = ViewInput {
        narrow: Some(false),
        ..input(&config, 400.0)
    };
    let view = sb.view(&forced, &Names);
    assert_eq!(view.presentation, Presentation::Expanded);
}

/// T-SB-NARROW: inside the hysteresis band the caller's settled `true` keeps the sidebar
/// collapsed, while the stateless rule (`None`) would show it expanded.
#[test]
fn t_sb_narrow_band_edge_follows_the_settled_flag() {
    let (sb, ..) = sample();
    let config = strip_config();
    // Room 520 - 220 = 300 equals the minimum: not narrow statelessly.
    let stateless = sb.view(&input(&config, 520.0), &Names);
    assert_eq!(stateless.presentation, Presentation::Expanded);
    // Settled from narrow, 300 < 300 + 32: still narrow.
    let settled = ViewInput {
        narrow: Some(true),
        ..input(&config, 520.0)
    };
    assert_eq!(sb.view(&settled, &Names).presentation, Presentation::Strip);
}

/// T-SB-NARROW: the next deadline honours the flag, so a forced collapse has no running time
/// deadline and a forced expansion on a narrow window has one.
#[test]
fn t_sb_narrow_next_deadline_honours_the_flag() {
    let (mut sb, ..) = sample();
    sb.apply(Command::SetWindowKey(true)).expect("key");
    sb.apply(Command::SetWindowVisible(true)).expect("visible");
    sb.apply(Command::Status {
        pane: p(1),
        event: Event::CommandRunning { running: true },
        now: Duration::from_secs(0),
    })
    .expect("status");
    let config = strip_config();
    let base = at_5s(&config, 1200.0);
    assert_eq!(
        sb.next_deadline(&base, &Names),
        Some(Duration::from_secs(6)),
        "wide window, stateless: expanded, so a deadline"
    );
    let forced_strip = ViewInput {
        narrow: Some(true),
        ..base
    };
    assert_eq!(
        sb.next_deadline(&forced_strip, &Names),
        None,
        "settled narrow: collapsed, so no deadline"
    );
    let forced_open = ViewInput {
        narrow: Some(false),
        ..at_5s(&config, 400.0)
    };
    assert_eq!(
        sb.next_deadline(&forced_open, &Names),
        Some(Duration::from_secs(6)),
        "settled not narrow: expanded, so a deadline"
    );
}
