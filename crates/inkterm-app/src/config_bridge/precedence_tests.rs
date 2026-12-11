//! Precedence of the options (refactor step 4, `docs/specs/refactor-step4.md` section 4):
//! built-in defaults, then the configuration file, then the command line.
//!
//! Every case starts the configuration the way the app does: a real file in a temporary folder,
//! the real argument parser and [`ConfigState::load`]. [`fingerprint`] names every field of
//! [`Options`]; a new field does not compile until it is shown or skipped here.

use super::*;
use crate::cli::{Parsed, parse_with_env};
use inkterm_config::schema::{FIELDS, Field, Kind, Val};

/// What every key of the settings table and every case of [`CASES`] does to the options, as
/// recorded before the command line became a layer of the table.
const GOLDEN: &str = include_str!("precedence.golden");

/// The 26 flags that set a configuration key.
const FLAGS: [&str; 26] = [
    "--font",
    "--font-size",
    "--font-weight",
    "--font-embolden",
    "--cols",
    "--rows",
    "--hold",
    "--close",
    "--desk-margin",
    "--theme",
    "--scheme",
    "--follow-system",
    "--plain",
    "--vignette",
    "--ink-style",
    "--colors",
    "--cursor-skin",
    "--lamp",
    "--lamp-model",
    "--lamp-gates",
    "--lamp-floor",
    "--lamp-follow-ms",
    "--copy-on-select",
    "--bell-audio",
    "--cursor-blink",
    "--cursor-blink-timeout",
];

/// One precedence case: the flags, a file that sets the same key to another value, the field of
/// the fingerprint the key drives, and that field with neither, with the file alone, with the
/// flags alone and with both.
struct Case {
    args: &'static [&'static str],
    file: &'static str,
    field: &'static str,
    neither: &'static str,
    file_only: &'static str,
    flags_only: &'static str,
    both: &'static str,
}

const fn case(
    args: &'static [&'static str],
    file: &'static str,
    field: &'static str,
    neither: &'static str,
    file_only: &'static str,
    flags_only: &'static str,
    both: &'static str,
) -> Case {
    Case {
        args,
        file,
        field,
        neither,
        file_only,
        flags_only,
        both,
    }
}

const CASES: &[Case] = &[
    case(
        &["--font", "Menlo"],
        "[font]\nfamily = \"Monaco\"\n",
        "font",
        "None",
        "Some(\"Monaco\")",
        "Some(\"Menlo\")",
        "Some(\"Menlo\")",
    ),
    case(
        &["--font", "Courier Prime"],
        "[font]\nfamily = \"Monaco\"\n",
        "font",
        "None",
        "Some(\"Monaco\")",
        "Some(\"Courier Prime\")",
        "Some(\"Courier Prime\")",
    ),
    case(
        &["--font-size", "12"],
        "[font]\nsize = 18\n",
        "font_size",
        "15.0",
        "18.0",
        "12.0",
        "12.0",
    ),
    case(
        &["--font-weight", "bold"],
        "[font]\nweight = \"regular\"\n",
        "font_weight",
        "Medium",
        "Regular",
        "Bold",
        "Bold",
    ),
    case(
        &["--font-embolden", "0.5"],
        "[font]\nembolden = 0.25\n",
        "font_embolden",
        "0.0",
        "0.25",
        "0.5",
        "0.5",
    ),
    case(
        &["--cols", "120"],
        "[window]\ncolumns = 90\n",
        "cols",
        "100",
        "90",
        "120",
        "120",
    ),
    case(
        &["--rows", "40"],
        "[window]\nrows = 20\n",
        "rows",
        "30",
        "20",
        "40",
        "40",
    ),
    case(
        &["--hold"],
        "[general]\non_exit = \"close\"\n",
        "on_exit",
        "Auto",
        "Close",
        "Hold",
        "Hold",
    ),
    case(
        &["--close"],
        "[general]\non_exit = \"hold\"\n",
        "on_exit",
        "Auto",
        "Hold",
        "Close",
        "Close",
    ),
    case(
        &["--hold", "--close"],
        "[general]\non_exit = \"hold\"\n",
        "on_exit",
        "Auto",
        "Hold",
        "Close",
        "Close",
    ),
    case(
        &["--desk-margin", "8"],
        "[window]\ndesk_margin = 20\n",
        "desk_margin",
        "0.0",
        "20.0",
        "8.0",
        "8.0",
    ),
    case(
        &["--theme", "lamp"],
        "[appearance]\ntheme = \"daylight\"\n",
        "theme",
        "Lamp",
        "Daylight",
        "Lamp",
        "Lamp",
    ),
    case(
        &["--scheme", "paper"],
        "[appearance]\nscheme = \"night\"\n",
        "tuning.scheme",
        "Paper",
        "Night",
        "Paper",
        "Paper",
    ),
    case(
        &["--scheme", "night"],
        "[appearance]\nscheme = \"paper\"\n",
        "tuning.scheme",
        "Paper",
        "Paper",
        "Night",
        "Night",
    ),
    case(
        &["--follow-system"],
        "[appearance]\nfollow_system = false\n",
        "follow_system",
        "false",
        "false",
        "true",
        "true",
    ),
    case(
        &["--theme", "daylight"],
        "[appearance]\nfollow_system = true\n",
        "follow_system",
        "false",
        "true",
        "false",
        "false",
    ),
    case(
        &["--theme", "daylight", "--follow-system"],
        "[appearance]\nfollow_system = false\n",
        "follow_system",
        "false",
        "false",
        "true",
        "true",
    ),
    case(
        &["--plain"],
        "[appearance]\nplain = false\n",
        "plain",
        "false",
        "false",
        "true",
        "true",
    ),
    case(
        &["--vignette", "0.25"],
        "[appearance]\nvignette = 0.75\n",
        "vignette",
        "None",
        "Some(0.75)",
        "Some(0.25)",
        "Some(0.25)",
    ),
    case(
        &["--ink-style", "worn"],
        "[ink]\nstyle = \"clean\"\n",
        "ink_style",
        "Fresh",
        "Clean",
        "Worn",
        "Worn",
    ),
    case(
        &["--colors", "ink"],
        "[colors]\nmode = \"exact\"\n",
        "colors",
        "Ink",
        "Exact",
        "Ink",
        "Ink",
    ),
    case(
        &["--cursor-skin", "guide"],
        "[cursor]\nskin = \"classic\"\n",
        "cursor_skin",
        "Guide",
        "Classic",
        "Guide",
        "Guide",
    ),
    case(
        &["--lamp", "off"],
        "[lamp]\nenabled = true\n",
        "lamp",
        "None",
        "Some(true)",
        "Some(false)",
        "Some(false)",
    ),
    case(
        &["--lamp-model", "bottom"],
        "[lamp]\nmodel = \"fan\"\n",
        "lamp_model",
        "None",
        "Some(Fan)",
        "Some(Bottom)",
        "Some(Bottom)",
    ),
    case(
        &["--lamp-gates", "off"],
        "[lamp.bottom]\ngates = \"strict\"\n",
        "lamp_gates",
        "Some(Strict)",
        "Some(Strict)",
        "Some(Mock)",
        "Some(Mock)",
    ),
    case(
        &["--lamp-floor", "0.5"],
        "[lamp.bottom]\nfloor = 0.25\n",
        "lamp_floor",
        "None",
        "Some(0.25)",
        "Some(0.5)",
        "Some(0.5)",
    ),
    case(
        &["--lamp-follow-ms", "60"],
        "[lamp]\nfollow_ms = 120\n",
        "follow_ms",
        "None",
        "Some(120.0)",
        "Some(60.0)",
        "Some(60.0)",
    ),
    case(
        &["--copy-on-select", "on"],
        "[selection]\ncopy_on_select = false\n",
        "copy_on_select",
        "true",
        "false",
        "true",
        "true",
    ),
    case(
        &["--bell-audio", "on"],
        "[bell]\naudio = false\n",
        "bell_audio",
        "true",
        "false",
        "true",
        "true",
    ),
    case(
        &["--cursor-blink", "on"],
        "[cursor]\nblink = false\n",
        "cursor_blink",
        "true",
        "false",
        "true",
        "true",
    ),
    case(
        &["--cursor-blink-timeout", "30"],
        "[cursor]\nblink_timeout_s = 90\n",
        "cursor_blink_timeout",
        "None",
        "Some(90s)",
        "Some(30s)",
        "Some(30s)",
    ),
    case(
        &["--cursor-blink-timeout", "0"],
        "[cursor]\nblink_timeout_s = 90\n",
        "cursor_blink_timeout",
        "None",
        "Some(90s)",
        "None",
        "None",
    ),
    case(
        &["--cursor-blink-timeout", "100000"],
        "[cursor]\nblink_timeout_s = 90\n",
        "cursor_blink_timeout",
        "None",
        "Some(90s)",
        "Some(100000s)",
        "Some(100000s)",
    ),
    case(
        &["--bench-cat", "/x"],
        "[general]\non_exit = \"hold\"\n",
        "on_exit",
        "Auto",
        "Hold",
        "Auto",
        "Hold",
    ),
    case(
        &["--bench-cat", "/x", "--hold"],
        "[general]\non_exit = \"hold\"\n",
        "on_exit",
        "Auto",
        "Hold",
        "Close",
        "Close",
    ),
    case(
        &["--bench-cat", "/x", "--close"],
        "[general]\non_exit = \"hold\"\n",
        "on_exit",
        "Auto",
        "Hold",
        "Close",
        "Close",
    ),
];

fn text<T: std::fmt::Debug>(v: &T) -> String {
    format!("{v:?}")
}

/// The shown fields of an [`Options`] as `(name, Debug text)`, in the order given. The pattern
/// has no `..`: it names every field, so the list cannot fall behind the struct.
macro_rules! fingerprint_of {
    ($o:expr; show: $($f:ident),+ $(,)?; skip: $($s:ident),+ $(,)?) => {{
        let Options { $($f,)+ $($s: _,)+ } = $o;
        vec![$((stringify!($f), text($f)),)+]
    }};
}

/// Every field of `o` that a setting can drive. Skipped: `config` (the path of the temporary
/// file) and `layer` (the flags as given; their effect is in the other fields).
fn fingerprint(o: &Options) -> Vec<(&'static str, String)> {
    let mut out = fingerprint_of!(o;
        show: command, profile, working_directory, given, cwd, env, keybindings, scrollback,
            osc52_read, osc52_write, osc52_max_bytes, blink_half_period, tuning, carry,
            option_as_meta, color_policy, paste_confirm, confirm_close_running, restore,
            session_persistent, session_resume_agents, no_session,
            new_tab_home, font, font_size, font_files, font_weight, font_embolden, cols, rows,
            on_exit, bench_cat, shot, exit_after, render_occluded, bench_hidden, preset, theme,
            plain, ink_style, colors, cursor_skin, select, copy_on_select, bell_audio,
            bell_strength, sound_enabled, sound_pack, sound_volume, sound_mute_on_secure,
            effects, prompt_marks, notify_after_s, shell_inject, editor_defaults, images,
            cursor_blink, cursor_blink_timeout, lamp, follow_ms, lamp_soft, lamp_model,
            lamp_gates, lamp_floor, desk_margin, lamp_candidate, lamp_set, no_flicker, vignette,
            emissive_y, follow_system, reduce_motion, increase_contrast, focus, padding_pt,
            tab_bar, quick_bar, line_height, letter_spacing, ligatures, scroll_multiplier,
            alt_screen_arrows, link_schemes, detect_urls, word_separators, bell_visual,
            cursor_colour, selection_colour;
        skip: config, layer);
    out.push(("tuning.scheme", text(&o.tuning.scheme)));
    out
}

/// The state and the first window's options of a start with `args` over a configuration file
/// that holds `file`. The folder is removed on return; nothing reads the file again.
fn start(file: &str, args: &[&str]) -> (ConfigState, Options) {
    let dir = tempfile::Builder::new()
        .prefix("ik-prec-")
        .tempdir()
        .unwrap();
    let path = dir.path().join("inkterm.toml");
    std::fs::write(&path, file).unwrap();
    let mut all = vec!["--config".to_owned(), path.to_str().unwrap().to_owned()];
    all.extend(args.iter().map(|s| (*s).to_owned()));
    let cli = match parse_with_env(all, None) {
        Ok(Parsed::Run(o)) => *o,
        other => panic!("{args:?}: {other:?}"),
    };
    let (state, o) = ConfigState::load(&cli).unwrap();
    assert!(!state.banner_is_error(), "{file:?}: the file was rejected");
    (state, o)
}

fn load(file: &str, args: &[&str]) -> Vec<(&'static str, String)> {
    fingerprint(&start(file, args).1)
}

fn value(print: &[(&'static str, String)], field: &str) -> String {
    print
        .iter()
        .find(|(name, _)| *name == field)
        .map_or_else(|| panic!("no field {field}"), |(_, v)| v.clone())
}

/// A value of `f`'s kind that differs from `cur` and that the loader accepts.
fn alt(f: &Field, cur: &Val) -> Val {
    match f.kind {
        Kind::Bool => Val::Bool(*cur != Val::Bool(true)),
        Kind::Int { min, max } => Val::Int(if *cur == Val::Int(min) {
            max.min(min + 7)
        } else {
            min
        }),
        Kind::Float { min, max } => Val::Float(if *cur == Val::Float(min) { max } else { min }),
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
        Kind::Palette => Val::List(
            (0..16_u32)
                .map(|i| format!("#{i:02x}{i:02x}{i:02x}"))
                .collect(),
        ),
    }
}

/// The lines of `print` that differ from `base`, or `(no change)`.
fn changed(base: &[(&'static str, String)], print: &[(&'static str, String)]) -> String {
    let lines: Vec<String> = base
        .iter()
        .zip(print)
        .filter(|((_, was), (_, now))| was != now)
        .map(|((name, _), (_, now))| format!("{name}={now}\n"))
        .collect();
    if lines.is_empty() {
        "(no change)\n".to_owned()
    } else {
        lines.concat()
    }
}

/// The defaults in full; then, per key of the settings table, what a file that sets only that
/// key changes; then, per case, what the flags change alone and over the case's file.
fn matrix() -> String {
    let base = load("", &[]);
    let mut out = vec!["[defaults]\n".to_owned()];
    out.extend(base.iter().map(|(name, v)| format!("{name}={v}\n")));
    let defaults = Config::default();
    for f in FIELDS {
        let val = alt(f, &(f.get)(&defaults));
        let file = inkterm_config::edit::set_key("", f.section, f.key, &val).unwrap();
        let shown = inkterm_config::edit::value_text(&val).unwrap();
        out.push(format!("[file {} = {shown}]\n", f.path()));
        out.push(changed(&base, &load(&file, &[])));
    }
    for case in CASES {
        let flags = case.args.join(" ");
        out.push(format!("[flags {flags}]\n"));
        out.push(changed(&base, &load("", case.args)));
        out.push(format!(
            "[file+flags {flags} | {}]\n",
            case.file.trim_end().replace('\n', " ")
        ));
        out.push(changed(&base, &load(case.file, case.args)));
    }
    out.concat()
}

#[test]
fn the_matrix_matches_the_golden() {
    let report = matrix();
    assert!(
        report == GOLDEN,
        "\n-----BEGIN PRECEDENCE MATRIX-----\n{report}-----END PRECEDENCE MATRIX-----\n"
    );
}

#[test]
fn every_flag_wins_over_the_file_and_the_file_over_the_defaults() {
    let neither = load("", &[]);
    for case in CASES {
        let at = |print: &[(&'static str, String)]| value(print, case.field);
        assert_eq!(at(&neither), case.neither, "{:?}: neither", case.args);
        assert_eq!(
            at(&load(case.file, &[])),
            case.file_only,
            "{:?}: the file alone",
            case.args
        );
        assert_eq!(
            at(&load("", case.args)),
            case.flags_only,
            "{:?}: the flags alone",
            case.args
        );
        assert_eq!(
            at(&load(case.file, case.args)),
            case.both,
            "{:?}: the flags over the file",
            case.args
        );
    }
    let covered: std::collections::BTreeSet<&str> =
        CASES.iter().flat_map(|c| c.args.iter().copied()).collect();
    for flag in FLAGS {
        assert!(covered.contains(flag), "{flag}: no precedence case");
    }
}

#[test]
fn a_later_window_keeps_the_command_line_over_its_profile() {
    let file = "[font]\nsize = 18\n[profiles.big.font]\nsize = 22\n";
    let size = |o: &Options| o.font_size.to_bits();
    let (state, first) = start(file, &[]);
    assert_eq!(size(&first), 18.0_f32.to_bits(), "the file");
    assert_eq!(
        size(&state.options_for(Some("big"), false).unwrap()),
        22.0_f32.to_bits(),
        "the profile over the file"
    );
    let (_, first) = start(file, &["--profile", "big"]);
    assert_eq!(size(&first), 22.0_f32.to_bits(), "--profile");
    let (state, first) = start(file, &["--profile", "big", "--font-size", "12"]);
    assert_eq!(
        size(&first),
        12.0_f32.to_bits(),
        "the flag over the profile"
    );
    for profile in ["big", "default"] {
        assert_eq!(
            size(&state.options_for(Some(profile), false).unwrap()),
            12.0_f32.to_bits(),
            "{profile}: a later window keeps the flag"
        );
    }
    assert_eq!(
        size(&state.hotkey_panel_options("big").unwrap()),
        12.0_f32.to_bits(),
        "the hotkey panel keeps the flag"
    );
}

#[test]
fn the_flag_table_lists_the_same_flags() {
    let table: Vec<&str> = inkterm_config::cli::FLAGS.iter().map(|f| f.name).collect();
    assert_eq!(table, FLAGS);
}

#[test]
fn deriving_the_parse_output_again_changes_nothing() {
    // `--bench-cat` alone is left out: the parser reports `on_exit = Close` for the bench run
    // itself while the window takes the file's `general.on_exit` (R-f of the spec).
    for case in CASES.iter().filter(|c| !c.args.contains(&"--bench-cat")) {
        let cli = match parse_with_env(case.args.iter().map(|s| (*s).to_owned()), None) {
            Ok(Parsed::Run(o)) => *o,
            other => panic!("{:?}: {other:?}", case.args),
        };
        let defaults = Config::default().resolve_layered(None, &cli.layer).unwrap();
        assert_eq!(
            derive_options(&cli, &defaults, true),
            cli,
            "{:?}",
            case.args
        );
    }
}
