//! Functional audit A (Settings), consumer chain: every schema key must reach the app's
//! [`Options`] (or the hotkey settings) and change them. A key that parses and has a Settings row
//! but changes nothing here has no consumer (`docs/audit/2026-11-functional-audit-A-settings.md`).
//!
//! Passing keys run as normal tests; each key with a bug has an `#[ignore = "BUG A-NNN"]` test
//! that asserts the correct behaviour and fails today.

use super::*;
use crate::cli::{Parsed, parse};
use inkterm_config::schema::{Config, FIELDS, Field, Kind, Val};

fn cli() -> Options {
    match parse(Vec::new()) {
        Ok(Parsed::Run(o)) => *o,
        other => panic!("{other:?}"),
    }
}

/// A value of `f`'s kind that differs from `cur`.
fn other_value(f: &Field, cur: &Val) -> Val {
    match f.kind {
        Kind::Bool => Val::Bool(*cur != Val::Bool(true)),
        Kind::Int { min, max } => {
            let lo = Val::Int(min);
            Val::Int(if *cur == lo { max.min(min + 7) } else { min })
        }
        Kind::Float { min, max } => {
            let lo = Val::Float(min);
            Val::Float(if *cur == lo { max } else { min })
        }
        Kind::Str => Val::Str(format!("{}-audit", f.key)),
        Kind::Enum(names) => {
            let cur_name = match cur {
                Val::Str(s) => s.as_str(),
                _ => "",
            };
            Val::Str(
                names
                    .iter()
                    .find(|n| **n != cur_name)
                    .expect("an enum has two names")
                    .to_string(),
            )
        }
        Kind::Color => Val::Str(if *cur == Val::Str("#123456".into()) {
            "#654321".into()
        } else {
            "#123456".into()
        }),
        Kind::StrList => Val::List(vec!["audit".to_owned()]),
        Kind::Chord => Val::Str("cmd+shift+f12".to_owned()),
        Kind::Palette => Val::None,
    }
}

/// Whether changing `path` alone changes the options the app builds from the file.
fn reaches_options(path: &str) -> bool {
    let (sec, key) = path.rsplit_once('.').unwrap();
    let f = inkterm_config::schema::field(sec, key).unwrap();
    let base = Config::default();
    let mut changed = base.clone();
    let alt = other_value(f, &(f.get)(&base));
    assert_ne!(alt, Val::None, "{path}");
    (f.set)(&mut changed, alt.clone());
    assert_eq!(
        (f.get)(&changed),
        alt,
        "{path}: the field did not take the value"
    );
    let cli = cli();
    let a = derive_options(&cli, &base.resolve(None).unwrap(), true);
    let b = derive_options(&cli, &changed.resolve(None).unwrap(), true);
    a != b
}

/// Keys that are consumed outside [`Options`] (own tests below).
const OUTSIDE_OPTIONS: &[&str] = &[
    "hotkey_window.enabled",
    "hotkey_window.key",
    "hotkey_window.height",
    "hotkey_window.hide_on_blur",
    "hotkey_window.profile",
    // The profile is chosen when a window is made (`ConfigState::options_for`).
    "general.default_profile",
    // The sidebar state lives outside Options; the sidebar model reads these keys in P5/P6 via
    // `ConfigState::sidebar_settings`.
    "sidebar.mode",
    "sidebar.side",
    "sidebar.collapsed",
    "sidebar.width",
    "sidebar.detail",
    "sidebar.elapsed",
    "sidebar.status_motion",
    "sidebar.status_detail",
    "sidebar.lamp_points",
];

#[test]
fn audit_a_every_consumed_key_reaches_the_options() {
    // Keys with a known bug are asserted by their own ignored tests; all others must reach
    // the options.
    let bugs: Vec<&str> = BUG_KEYS.iter().map(|(k, _)| *k).collect();
    let mut missing = Vec::new();
    for f in FIELDS {
        let path = f.path();
        if OUTSIDE_OPTIONS.contains(&path.as_str()) || bugs.contains(&path.as_str()) {
            continue;
        }
        if f.kind == Kind::Palette {
            continue; // colors.palette: asserted in `palette_reaches_the_color_policy`
        }
        if !reaches_options(&path) {
            missing.push(path);
        }
    }
    assert!(
        missing.is_empty(),
        "keys that change nothing in Options: {missing:?}"
    );
}

#[test]
fn palette_reaches_the_color_policy() {
    let mut c = Config::default();
    let pal = std::array::from_fn(|i| schema::Color(0x01_01_01 * (i as u32 + 1)));
    c.colors.palette = Some(pal);
    let cli = cli();
    let a = derive_options(&cli, &Config::default().resolve(None).unwrap(), true);
    let b = derive_options(&cli, &c.resolve(None).unwrap(), true);
    assert_ne!(a.color_policy, b.color_policy);
}

#[test]
fn hotkey_section_reaches_the_hotkey_settings() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("inkterm.toml");
    std::fs::write(
        &file,
        "[hotkey_window]\nenabled = true\nkey = \"cmd+shift+f12\"\nheight = 0.7\nhide_on_blur = false\nprofile = \"work\"\n[profiles.work]\n",
    )
    .unwrap();
    let mut o = cli();
    o.config = Some(file);
    let (state, _) = ConfigState::load(&o).unwrap();
    let h = state.hotkey_settings();
    assert!(h.enabled && !h.hide_on_blur && h.profile == "work");
    assert!((h.height - 0.7).abs() < f32::EPSILON);
    assert_eq!(h.key.to_string(), "cmd+shift+f12");
}

/// Keys of the schema with no consumer, each with its bug id. The keys are collected into
/// [`audit_a_every_consumed_key_reaches_the_options`]'s skip list, so a fix flips its ignored
/// test to passing and the entry can be dropped.
const BUG_KEYS: &[(&str, &str)] = &[];

macro_rules! dead_key_test {
    ($name:ident, $key:literal, $id:literal, $title:literal) => {
        #[test]
        #[doc = concat!("BUG ", $id, ": ", $title)]
        fn $name() {
            assert!(reaches_options($key), "{} changes nothing in Options", $key);
        }
    };
}

dead_key_test!(
    audit_a001_window_padding,
    "window.padding",
    "A-001",
    "window.padding has no consumer"
);
dead_key_test!(
    audit_a002_window_tab_bar,
    "window.tab_bar",
    "A-002",
    "window.tab_bar has no consumer"
);
dead_key_test!(
    audit_a003_window_quick_bar,
    "window.quick_bar",
    "A-003",
    "window.quick_bar has no consumer"
);
dead_key_test!(
    audit_a004_font_line_height,
    "font.line_height",
    "A-004",
    "font.line_height has no consumer"
);
dead_key_test!(
    audit_a004_font_letter_spacing,
    "font.letter_spacing",
    "A-004",
    "font.letter_spacing has no consumer"
);
dead_key_test!(
    audit_a004_font_ligatures,
    "font.ligatures",
    "A-004",
    "font.ligatures has no consumer"
);
dead_key_test!(
    audit_a005_scroll_multiplier,
    "scroll.multiplier",
    "A-005",
    "scroll.multiplier has no consumer"
);
dead_key_test!(
    audit_a005_scroll_alt_screen_arrows,
    "scroll.alt_screen_arrows",
    "A-005",
    "scroll.alt_screen_arrows has no consumer"
);
dead_key_test!(
    audit_a006_links_schemes,
    "links.schemes",
    "A-006",
    "links.schemes has no consumer"
);
dead_key_test!(
    audit_a006_links_detect_urls,
    "links.detect_urls",
    "A-006",
    "links.detect_urls has no consumer"
);
dead_key_test!(
    audit_a007_selection_word_separators,
    "selection.word_separators",
    "A-007",
    "selection.word_separators has no consumer"
);
dead_key_test!(
    audit_a008_bell_visual,
    "bell.visual",
    "A-008",
    "bell.visual has no consumer"
);
dead_key_test!(
    audit_a009_colors_background,
    "colors.background",
    "A-009",
    "colors.background has no consumer"
);
dead_key_test!(
    audit_a009_colors_cursor,
    "colors.cursor",
    "A-009",
    "colors.cursor has no consumer"
);
dead_key_test!(
    audit_a009_colors_selection,
    "colors.selection",
    "A-009",
    "colors.selection has no consumer"
);
dead_key_test!(
    audit_a010_ink_strike_animation,
    "ink.strike_animation",
    "A-010",
    "ink.strike_animation has no consumer"
);
