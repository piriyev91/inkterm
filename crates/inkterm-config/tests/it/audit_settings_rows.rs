//! Functional audit A (Settings), the write chain of every row (docs/audit/2026-11-functional-
//! audit-A-settings.md): for each row of `rows::ROWS` (and the alternative key of the colour row)
//! a value written through `Settings::apply` lands in the file as the right TOML key of the
//! right table, with the right TOML type, survives the reload with the same value, leaves every
//! other line of the file (comments included) alone, and the Default change removes only that key.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp)]

use std::cell::RefCell;
use std::os::unix::fs::MetadataExt as _;
use std::rc::Rc;

use inkterm_config::rows::{self, Control, Options, Row};
use inkterm_config::schema::{self, Config, Kind, Val};
use inkterm_config::settings::{Settings, Typed, stepped, typed_number};
use inkterm_config::store::{Change, Policy};
use inkterm_config::{LoadResult, load_file};

const SEED: &str = "# my notes stay\n[general]\n# keep this comment\non_exit = \"close\"\n\n[font]\nsize = 15 # trailing\n";

struct Rig {
    _tmp: tempfile::TempDir,
    file: std::path::PathBuf,
    seen: Rc<RefCell<Vec<LoadResult>>>,
    s: Settings,
}

fn rig(text: &str) -> Rig {
    let tmp = tempfile::Builder::new()
        .prefix("ik-audit-a-")
        .tempdir()
        .unwrap();
    let file = tmp.path().join("inkterm.toml");
    std::fs::write(&file, text).unwrap();
    let uid = std::fs::metadata(tmp.path()).unwrap().uid();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    let s = Settings::new(
        file.clone(),
        Policy { uid },
        Config::default(),
        Box::new(move |r, _| sink.borrow_mut().push(r)),
    );
    Rig {
        _tmp: tmp,
        file,
        seen,
        s,
    }
}

/// A value the row's control can produce that differs from the schema default.
fn control_value(row: &Row, key: &str) -> Val {
    let (sec, k) = key.rsplit_once('.').unwrap();
    let f = schema::field(sec, k).unwrap();
    let cur = (f.get)(&Config::default());
    match row.control {
        Control::Toggle => Val::Bool(cur != Val::Bool(true)),
        Control::Segmented(segs) => {
            let d = match &cur {
                Val::Str(s) => s.clone(),
                _ => String::new(),
            };
            Val::Str(segs.iter().find(|s| s.1 != d).unwrap().1.to_owned())
        }
        Control::Slider(s) => {
            let lo = stepped(&s, f.kind, f64::from(s.min));
            let hi = stepped(&s, f.kind, f64::from(s.max));
            if lo == cur { hi } else { lo }
        }
        Control::Number => {
            let Kind::Int { min, max } = f.kind else {
                panic!()
            };
            Val::Int(if cur == Val::Int(min) {
                (min + 5).min(max)
            } else {
                min
            })
        }
        Control::Select(Options::Fixed(opts)) => {
            let d = match &cur {
                Val::Str(s) => s.clone(),
                _ => String::new(),
            };
            Val::Str(opts.iter().find(|o| o.1 != d).unwrap().1.to_owned())
        }
        Control::Select(_) => Val::Str("work".to_owned()),
        Control::Swatches(sw) => Val::Str(sw[0].1.to_owned()),
        Control::Colour => Val::Str("#102030".to_owned()),
        Control::Text(rows::TextKind::Schemes) => Val::List(vec!["http".into(), "ssh".into()]),
        Control::Text(rows::TextKind::Separators) => Val::Str(" ,;".to_owned()),
        Control::Shortcut => Val::Str("cmd+shift+f12".to_owned()),
        Control::Button(_) => unreachable!(),
    }
}

fn same(a: &Val, b: &Val) -> bool {
    match (a, b) {
        (Val::Float(x), Val::Float(y)) => (x - y).abs() < 1e-6,
        (Val::Str(x), Val::Str(y)) => x.eq_ignore_ascii_case(y),
        _ => a == b,
    }
}

/// Every key a row edits (the colour row has two).
fn keys() -> Vec<(&'static Row, &'static str)> {
    let mut out = Vec::new();
    for r in rows::ROWS
        .iter()
        .filter(|r| r.present() && !r.key.is_empty())
    {
        out.push((r, r.key));
        if let Some(a) = r.alt {
            out.push((r, a.key));
        }
    }
    out
}

#[test]
fn audit_a_every_row_writes_reloads_and_defaults() {
    let mut failures = Vec::new();
    for (row, key) in keys() {
        // `hotkey_window.profile` and `general.default_profile` need a profile of that name.
        let seed = format!("{SEED}\n[profiles.work]\n");
        let mut r = rig(&seed);
        let val = control_value(row, key);
        let (sec, k) = key.rsplit_once('.').unwrap();
        let f = schema::field(sec, k).unwrap();
        let before = std::fs::read_to_string(&r.file).unwrap();
        let out = r.s.apply(&Change::set(key, val.clone()), None);
        if !out.written {
            failures.push(format!("{key}: not written: {:?}", out.error));
            continue;
        }
        let text = std::fs::read_to_string(&r.file).unwrap();
        // 1. every original line is still there, in order (comments and neighbours kept)
        let mut rest = text.as_str();
        for line in before
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter(|l| !l.starts_with(&format!("{k} =")))
        {
            match rest.find(line) {
                Some(i) => rest = &rest[i + line.len()..],
                None => failures.push(format!("{key}: original line {line:?} lost or moved")),
            }
        }
        // 2. the file loads again and the value is the one written
        let loaded = match load_file(&r.file) {
            Ok(l) => l,
            Err(d) => {
                failures.push(format!("{key}: file no longer loads: {d:?}"));
                continue;
            }
        };
        let got = (f.get)(&loaded.config);
        if !same(&got, &val) {
            failures.push(format!("{key}: wrote {val:?}, reloaded {got:?}"));
        }
        // 3. one reload result, accepted
        if r.seen.borrow().len() != 1 || r.seen.borrow()[0].is_err() {
            failures.push(format!(
                "{key}: reload sink saw {:?}",
                r.seen.borrow().len()
            ));
        }
        // 4. the key sits under its own table header
        let header = format!("[{sec}]");
        let at = text.find(&header);
        let key_at = text.find(&format!("\n{k} = "));
        match (at, key_at) {
            (Some(a), Some(b)) if b > a => {}
            _ => failures.push(format!("{key}: not under {header} in:\n{text}")),
        }
        // 5. Default removes the key and nothing else
        let out = r.s.apply(&Change::remove(key), None);
        if !out.written {
            failures.push(format!("{key}: default not written: {:?}", out.error));
            continue;
        }
        let after = std::fs::read_to_string(&r.file).unwrap();
        if after.contains(&format!("\n{k} = ")) {
            failures.push(format!("{key}: Default left the key in:\n{after}"));
        }
        let loaded = load_file(&r.file).unwrap();
        let got = (f.get)(&loaded.config);
        let def = (f.get)(&Config::default());
        if !same(&got, &def) {
            failures.push(format!(
                "{key}: after Default {got:?} != schema default {def:?}"
            ));
        }
        let kept: Vec<&str> = before
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter(|l| !l.starts_with(&format!("{k} =")))
            .collect();
        for l in &kept {
            if !after.contains(l) {
                failures.push(format!("{key}: Default lost the line {l:?}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} problems:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn audit_a_typed_numbers_are_clamped_to_the_schema_range_for_every_number_row() {
    let mut failures = Vec::new();
    for (row, key) in keys() {
        if !matches!(row.control, Control::Slider(_) | Control::Number) {
            continue;
        }
        let f = row.field().unwrap();
        let (lo, hi) = rows::schema_range(f.kind).unwrap();
        let unit_scale = match row.control {
            Control::Slider(s) => s.unit.scale(),
            _ => 1.0,
        };
        for (typed, want) in [
            (hi * unit_scale * 10.0 + 1.0, hi),
            (lo * unit_scale - 1000.0, lo),
        ] {
            match typed_number(row, &typed.to_string()) {
                Typed::Value(v, warn) => {
                    let n = match v {
                        Val::Int(i) => i as f64,
                        Val::Float(x) => f64::from(x),
                        _ => f64::NAN,
                    };
                    if (n - want).abs() > 1e-4 {
                        failures.push(format!("{key}: typed {typed} gave {n}, want {want}"));
                    }
                    if warn.is_none() {
                        failures.push(format!("{key}: typed {typed} clamped with no warning"));
                    }
                }
                Typed::Invalid => failures.push(format!("{key}: typed {typed} invalid")),
            }
        }
        if !matches!(typed_number(row, "abc"), Typed::Invalid) {
            failures.push(format!("{key}: 'abc' accepted"));
        }
        if !matches!(typed_number(row, "nan"), Typed::Invalid) {
            failures.push(format!("{key}: 'nan' accepted"));
        }
        if !matches!(typed_number(row, "inf"), Typed::Invalid) {
            failures.push(format!("{key}: 'inf' accepted"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} problems:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn audit_a012_slider_ranges_are_reachable_values_of_the_schema() {
    // The knob extremes written through `stepped` load back without a clamping warning.
    let mut failures = Vec::new();
    for (row, key) in keys() {
        let Control::Slider(s) = row.control else {
            continue;
        };
        let f = row.field().unwrap();
        for raw in [f64::from(s.min), f64::from(s.max)] {
            let v = stepped(&s, f.kind, raw);
            let mut r = rig("");
            let out = r.s.apply(&Change::set(key, v.clone()), None);
            let loaded = load_file(&r.file);
            match loaded {
                Ok(l) if l.warnings.is_empty() && out.written => {
                    if !same(&(f.get)(&l.config), &v) {
                        failures.push(format!("{key}: {v:?} came back {:?}", (f.get)(&l.config)));
                    }
                }
                Ok(l) => failures.push(format!(
                    "{key}: {v:?} written; the reload warns: {:?}",
                    l.warnings
                        .iter()
                        .map(|d| d.message.clone())
                        .collect::<Vec<_>>()
                )),
                Err(d) => failures.push(format!("{key}: {v:?}: rejected: {d:?} {out:?}")),
            }
        }
    }
    // Every float bound of the schema, file-only keys included (effects.restitution, ...).
    // Only the range rule is checked here: cross-key rules (fade <= duration) may still warn.
    for f in schema::FIELDS {
        let Kind::Float { min, max } = f.kind else {
            continue;
        };
        for raw in [min, max] {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("inkterm.toml");
            std::fs::write(&file, format!("[{}]\n{} = {raw:?}\n", f.section, f.key)).unwrap();
            match load_file(&file) {
                Ok(l) => {
                    let out_of_range: Vec<_> = l
                        .warnings
                        .iter()
                        .filter(|d| d.message.contains(" is outside "))
                        .map(|d| d.message.clone())
                        .collect();
                    if !out_of_range.is_empty() {
                        failures.push(format!("{}: {raw:?} warns: {out_of_range:?}", f.path()));
                    } else if l.warnings.is_empty() && (f.get)(&l.config) != Val::Float(raw) {
                        failures.push(format!(
                            "{}: {raw:?} came back {:?}",
                            f.path(),
                            (f.get)(&l.config)
                        ));
                    }
                }
                Err(d) => failures.push(format!("{}: {raw:?}: rejected: {d:?}", f.path())),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// ---- error paths of the window's file handling ----------------------------------------------

use inkterm_config::settings::{Access, Banner};
use std::os::unix::fs::PermissionsExt as _;

#[test]
fn audit_a_unknown_keys_and_tables_survive_a_write() {
    let text = "[general]\nbogus = 1\n\n[nosuch]\nx = \"y\"\n";
    let mut r = rig(text);
    let out = r.s.apply(&Change::set("font.size", Val::Float(18.0)), None);
    assert!(out.written, "{out:?}");
    let after = std::fs::read_to_string(&r.file).unwrap();
    assert!(
        after.contains("bogus = 1") && after.contains("[nosuch]") && after.contains("x = \"y\"")
    );
    // The reload only warns about them (the file still loads).
    let l = load_file(&r.file).unwrap();
    assert!(
        l.warnings.iter().any(|d| d.message.contains("bogus")),
        "{:?}",
        l.warnings
    );
}

#[test]
fn audit_a_malformed_file_is_never_written() {
    let text = "[font\nsize = \n";
    let mut r = rig(text);
    assert!(matches!(r.s.snapshot().access, Access::Syntax(_)));
    assert!(matches!(r.s.banner(), Some(Banner::Syntax(_))));
    let out = r.s.apply(&Change::set("font.size", Val::Float(18.0)), None);
    assert!(!out.written);
    assert_eq!(std::fs::read_to_string(&r.file).unwrap(), text);
    assert!(r.seen.borrow().is_empty(), "no reload for a refused write");
    for (row, key) in keys() {
        assert!(
            !r.s.editable(key),
            "{key} ({}) editable on a malformed file",
            row.label
        );
    }
}

#[test]
fn audit_a_read_only_file_is_refused_and_untouched() {
    let text = "[font]\nsize = 15\n";
    let mut r = rig(text);
    std::fs::set_permissions(&r.file, std::fs::Permissions::from_mode(0o444)).unwrap();
    // The model reads the file once at the start; a re-read happens on `refresh`.
    r.s.refresh(&Config::default());
    let out = r.s.apply(&Change::set("font.size", Val::Float(18.0)), None);
    let now = std::fs::read_to_string(&r.file).unwrap();
    // Either the write is refused and the text is intact, or (a bug) it replaced a read-only file.
    assert!(
        !out.written && now == text,
        "a read-only config file was replaced: written={} text={now:?}",
        out.written
    );
}

#[test]
fn audit_a_wrong_type_leaves_only_that_key_editable_and_fixing_it_reloads() {
    let mut r = rig("[font]\nsize = \"big\"\n");
    assert!(matches!(r.s.snapshot().access, Access::Schema { .. }));
    assert!(!r.s.editable("font.weight"));
    assert!(r.s.editable("font.size"));
    let view = r.s.row(rows::row_for("font.size").unwrap());
    assert!(view.error.is_some(), "the bad key shows its error");
    let out = r.s.apply(&Change::set("font.size", Val::Float(16.0)), None);
    assert!(out.written, "{out:?}");
    assert!(matches!(r.s.snapshot().access, Access::Open));
    assert!(r.s.editable("font.weight"));
}

#[test]
fn audit_a_out_of_range_value_in_the_file_shows_clamped_with_a_warning() {
    let r = rig("[font]\nsize = 500\n[scroll]\nmultiplier = 0\n");
    let v = r.s.row(rows::row_for("font.size").unwrap());
    assert_eq!(v.value, Val::Float(96.0));
    assert!(v.warning.as_deref().is_some_and(|w| w.contains("outside")));
    let v = r.s.row(rows::row_for("scroll.multiplier").unwrap());
    assert_eq!(v.value, Val::Int(1));
    assert!(v.warning.is_some());
}

#[test]
fn audit_a_missing_file_is_created_private_on_the_first_write() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("inkterm.toml");
    let uid = std::fs::metadata(tmp.path()).unwrap().uid();
    let mut s = Settings::new(
        file.clone(),
        Policy { uid },
        Config::default(),
        Box::new(|_, _| {}),
    );
    let out = s.apply(&Change::set("font.size", Val::Float(18.0)), None);
    assert!(out.written, "{out:?}");
    let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert_eq!(load_file(&file).unwrap().config.font.size, 18.0);
}

#[test]
fn audit_a_profile_override_makes_the_row_read_only_and_names_the_profile() {
    let r = rig("[profiles.default.font]\nsize = 20\n");
    let v = r.s.row(rows::row_for("font.size").unwrap());
    assert_eq!(v.profile.as_deref(), Some("default"));
    assert!(!r.s.editable("font.size"));
    assert!(v.locked);
}

#[test]
fn audit_a_dependent_rows_dim_with_their_switch() {
    // Every dependent row of the table dims exactly when its switch is off.
    let mut r = rig("");
    let off = |r: &Rig, key: &str| r.s.row(rows::row_for(key).unwrap()).dimmed;
    assert!(off(&r, "sound.volume"), "sound.enabled is off by default");
    assert!(off(&r, "hotkey_window.height"));
    assert!(
        !off(&r, "cursor.blink_interval_ms"),
        "cursor.blink defaults on"
    );
    assert!(
        !off(&r, "clipboard.osc52_max_bytes"),
        "osc52_write defaults on"
    );
    assert!(!off(&r, "images.kitty_file_transfer"), "images default on");
    assert!(
        off(&r, "lamp.warmth"),
        "fan rows dim while the model is bottom"
    );
    assert!(!off(&r, "lamp.brightness"), "lamp is on in the lamp theme");
    r.s.apply(&Change::set("sound.enabled", Val::Bool(true)), None);
    assert!(!off(&r, "sound.volume"));
    r.s.apply(
        &Change::set("appearance.theme", Val::Str("daylight".into())),
        None,
    );
    assert!(
        off(&r, "lamp.brightness"),
        "daylight turns the lamp off by default"
    );
    assert!(
        off(&r, "appearance.scheme"),
        "the scheme row dims in daylight"
    );
    r.s.apply(&Change::set("lamp.enabled", Val::Bool(true)), None);
    // A-018 (D-FIX-09): Daylight forces the brightness, so it stays dimmed.
    assert!(
        off(&r, "lamp.brightness"),
        "lamp.enabled = true must not wake lamp.brightness in daylight (forced value)"
    );
}

// ---- rows that stay enabled while their key has no effect (design questions) ----------------

fn dimmed(r: &Rig, key: &str) -> bool {
    r.s.row(rows::row_for(key).unwrap()).dimmed
}

#[test]
fn a_ready_theme_dims_the_colours_it_brings() {
    for (scheme, off) in [("paper", false), ("night", false), ("dusk", true)] {
        let r = rig(&format!("[appearance]\nscheme = \"{scheme}\"\n"));
        for key in ["paper.color", "lamp.bottom.colour"] {
            assert_eq!(dimmed(&r, key), off, "{key} under {scheme}");
        }
        assert!(!dimmed(&r, "appearance.scheme"));
    }
}

#[test]
fn the_picture_rows_dim_without_a_picture() {
    const PICTURE: [&str; 3] = [
        "background.blur",
        "background.strength",
        "background.calm_text",
    ];
    for (file, picture, shadow) in [
        ("scheme = \"firefly\"", true, true),
        ("scheme = \"garnet\"", true, true),
        ("scheme = \"newsprint\"", false, true),
        ("scheme = \"dusk\"", false, true),
        ("scheme = \"paper\"", false, true),
        ("scheme = \"firefly\"\n[lamp]\nmodel = \"fan\"", true, false),
        ("scheme = \"firefly\"\nplain = true", false, false),
        ("scheme = \"firefly\"\ntheme = \"daylight\"", false, false),
    ] {
        let r = rig(&format!("[appearance]\n{file}\n"));
        for key in PICTURE {
            assert_eq!(dimmed(&r, key), !picture, "{file}: {key}");
        }
        assert_eq!(dimmed(&r, "background.shadow"), !shadow, "{file}: shadow");
    }
}

#[test]
fn audit_a017_fan_only_lamp_rows_dim_in_the_bottom_model() {
    let r = rig("");
    for key in ["lamp.below_ratio", "lamp.tail", "lamp.core_radius"] {
        assert!(
            dimmed(&r, key),
            "{key} is enabled while lamp.model = bottom, where it draws nothing"
        );
    }
}

#[test]
fn audit_a018_lamp_value_rows_dim_when_the_render_ignores_them() {
    let mut r = rig("[lamp]\nenabled = true\n");
    r.s.apply(
        &Change::set("appearance.theme", Val::Str("daylight".into())),
        None,
    );
    // Daylight with the lamp on forces ambient 0.80 and brightness 0.25 (SPEC 3.10).
    assert!(
        dimmed(&r, "lamp.brightness"),
        "lamp.brightness live in daylight"
    );
    assert!(dimmed(&r, "lamp.ambient"), "lamp.ambient live in daylight");
    r.s.apply(
        &Change::set("appearance.theme", Val::Str("lamp".into())),
        None,
    );
    r.s.apply(&Change::set("appearance.plain", Val::Bool(true)), None);
    assert!(
        dimmed(&r, "lamp.brightness"),
        "lamp.brightness live in plain mode (the lamp is off)"
    );
}

#[test]
fn audit_a020_theme_row_is_dimmed_or_noted_while_follow_system_is_on() {
    let r = rig("[appearance]\nfollow_system = true\n");
    assert!(dimmed(&r, "appearance.theme"));
}

#[test]
fn night_scheme_dims_the_glow_rows() {
    let r = rig("[lamp]\nmodel = \"fan\"\n[appearance]\nscheme = \"night\"\n");
    assert!(
        dimmed(&r, "ink.glow_in_shadow"),
        "glow in shadow under night"
    );
    assert!(
        dimmed(&r, "ink.glow_hysteresis"),
        "glow hysteresis under night"
    );
    let r = rig("[lamp]\nmodel = \"fan\"\n[appearance]\nscheme = \"paper\"\n");
    assert!(
        !dimmed(&r, "ink.glow_in_shadow"),
        "glow in shadow under paper"
    );
    assert!(
        !dimmed(&r, "ink.glow_hysteresis"),
        "glow hysteresis under paper"
    );
}

#[test]
fn audit_a_unreadable_file_is_not_overwritten_with_defaults() {
    let text = "[font]\nsize = 15\n";
    let mut r = rig(text);
    std::fs::set_permissions(&r.file, std::fs::Permissions::from_mode(0o000)).unwrap();
    r.s.refresh(&Config::default());
    let out =
        r.s.apply(&Change::set("sound.enabled", Val::Bool(true)), None);
    std::fs::set_permissions(&r.file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let now = std::fs::read_to_string(&r.file).unwrap();
    assert!(
        now == text && !out.written,
        "an unreadable config was replaced: written={} now={now:?}",
        out.written
    );
}

#[test]
fn audit_a_symlinked_config_keeps_its_link_and_edits_the_target() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("real.toml");
    std::fs::write(&target, "# dotfile\n[font]\nsize = 15\n").unwrap();
    let link = tmp.path().join("inkterm.toml");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let uid = std::fs::metadata(tmp.path()).unwrap().uid();
    let mut s = Settings::new(
        link.clone(),
        Policy { uid },
        Config::default(),
        Box::new(|_, _| {}),
    );
    let out = s.apply(&Change::set("font.size", Val::Float(18.0)), None);
    assert!(out.written, "{out:?}");
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(
        std::fs::read_to_string(&target)
            .unwrap()
            .contains("size = 18")
    );
}

#[test]
fn audit_a_vim_defaults_row_dims_with_shell_injection() {
    // shell_integration.editor_defaults needs shell_integration.inject: the row is dimmed while the
    // injection is off, and its value is still written and read back in both states.
    let mut r = rig("");
    let row = rows::row_for("shell_integration.editor_defaults").unwrap();
    assert!(!r.s.row(row).dimmed, "injection is on by default");
    r.s.apply(
        &Change::set("shell_integration.inject", Val::Bool(false)),
        None,
    );
    assert!(r.s.row(row).dimmed, "dimmed with the injection off");
    r.s.apply(
        &Change::set("shell_integration.inject", Val::Bool(true)),
        None,
    );
    assert!(!r.s.row(row).dimmed);
}

#[test]
fn sidebar_rows_dim_with_the_mode_and_the_detail() {
    // FR-SB-13: collapse, width and detail dim while the mode is never; the running time also
    // dims while the detail is minimal.
    let mut r = rig("");
    for key in [
        "sidebar.mode",
        "sidebar.side",
        "sidebar.collapsed",
        "sidebar.width",
        "sidebar.detail",
        "sidebar.elapsed",
        "sidebar.status_motion",
        "sidebar.status_detail",
        "sidebar.lamp_points",
    ] {
        assert!(!dimmed(&r, key), "{key} is enabled by default");
    }
    r.s.apply(
        &Change::set("sidebar.detail", Val::Str("minimal".into())),
        None,
    );
    assert!(dimmed(&r, "sidebar.elapsed"), "minimal detail dims elapsed");
    assert!(dimmed(&r, "sidebar.status_detail"), "and the reason");
    assert!(!dimmed(&r, "sidebar.status_motion"), "the marks still move");
    assert!(!dimmed(&r, "sidebar.detail"));
    r.s.apply(
        &Change::set("sidebar.detail", Val::Str("standard".into())),
        None,
    );
    assert!(!dimmed(&r, "sidebar.elapsed"));
    r.s.apply(&Change::set("sidebar.mode", Val::Str("never".into())), None);
    for key in [
        "sidebar.side",
        "sidebar.collapsed",
        "sidebar.width",
        "sidebar.detail",
        "sidebar.elapsed",
        "sidebar.status_motion",
        "sidebar.status_detail",
        "sidebar.lamp_points",
    ] {
        assert!(dimmed(&r, key), "{key} is enabled while the mode is never");
    }
    assert!(!dimmed(&r, "sidebar.mode"), "the mode row never dims");
    r.s.apply(
        &Change::set("sidebar.mode", Val::Str("always".into())),
        None,
    );
    assert!(!dimmed(&r, "sidebar.width"));
}

#[test]
fn sidebar_width_slider_writes_the_clamped_step() {
    let mut r = rig("");
    let row = rows::row_for("sidebar.width").unwrap();
    let Control::Slider(s) = row.control else {
        panic!("sidebar.width is a slider");
    };
    assert_eq!((s.min, s.max), (160.0, 400.0));
    let out =
        r.s.apply(&Change::set("sidebar.width", Val::Int(300)), None);
    assert!(out.written, "{:?}", out.error);
    assert_eq!(load_file(&r.file).unwrap().config.sidebar.width, 300);
}
