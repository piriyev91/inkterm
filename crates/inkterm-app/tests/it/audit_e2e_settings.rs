//! Functional audit A (Settings), end-to-end through the real debug binary (see
//! `docs/audit/2026-11-functional-audit-A-settings.md`). Every test runs the binary hidden
//! (`--bench-hidden`, D133: no window is ever shown, no global hotkey, no IPC socket) from
//! `target/` with a throw-away HOME / XDG / TMPDIR and an empty environment; no installed
//! Inkterm, config, log, session or socket is touched.
//!
//! All tests are `#[ignore]`d (they need a window-server session) and run by `just e2e-audit`, or
//! directly: `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored
//! --test-threads=1`. A test with `BUG A-NNN` in its ignore reason asserts the CORRECT behaviour
//! and fails today: `cargo test ... --test audit_e2e_settings -- --ignored <name>`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

/// What the child prints: bold, reverse, colour, a link, ligature candidates.
const SCENE: &str = r#"printf "hello \033[1mbold\033[0m \033[7mrev\033[0m \033[31mred\033[0m \033[1;31mboldred\033[0m http://x.example/a\na -> b != c => d <= e\nsecond line\n"; sleep 12"#;

struct Dirs {
    root: tempfile::TempDir,
}

impl Dirs {
    fn new() -> Self {
        // Short path: the IPC socket's sun_path limit (never used while hidden, but kept safe).
        let root = tempfile::Builder::new()
            .prefix("ik-aud-")
            .tempdir_in("/tmp")
            .unwrap();
        for sub in ["home", "cfg", "state", "cache", "tmp"] {
            std::fs::create_dir_all(root.path().join(sub)).unwrap();
        }
        Self { root }
    }
    fn p(&self, sub: &str) -> PathBuf {
        self.root.path().join(sub)
    }
    fn config(&self) -> PathBuf {
        self.p("cfg").join("inkterm.toml")
    }
    fn command(&self) -> Command {
        let mut c = Command::new(BIN);
        c.env_clear()
            .env("HOME", self.p("home"))
            .env("XDG_CONFIG_HOME", self.p("cfg"))
            .env("XDG_STATE_HOME", self.p("state"))
            .env("XDG_CACHE_HOME", self.p("cache"))
            .env("TMPDIR", self.p("tmp"))
            .env("INKTERM_TEST_SHELL", "/bin/sh")
            .env("PATH", "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin")
            .env("INKTERM_LOG", "debug")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        c
    }
    fn log(&self) -> String {
        std::fs::read_to_string(self.p("home").join("Library/Logs/Inkterm/inkterm.log"))
            .unwrap_or_default()
    }
    /// The isolation held: nothing outside the temp tree was needed, and no socket was made.
    fn assert_no_socket(&self) {
        let found = std::fs::read_dir(self.p("tmp"))
            .unwrap()
            .filter_map(Result::ok)
            .count();
        assert_eq!(found, 0, "the hidden run left files in its TMPDIR");
    }
}

/// A screenshot (PNG bytes) of the window with `cfg` as inkterm.toml.
fn render(cfg: &str) -> Vec<u8> {
    let d = Dirs::new();
    std::fs::write(d.config(), cfg).unwrap();
    let png = d.p("out.png");
    let st = d
        .command()
        .args([
            "--bench-hidden",
            "--exit-after",
            "6000",
            "--shot-after",
            "2000",
        ])
        .arg(&png)
        .arg("--config")
        .arg(d.config())
        .args(["-e", "/bin/sh", "-c", SCENE])
        .status()
        .unwrap();
    assert!(st.success(), "inkterm exited with {st:?}");
    d.assert_no_socket();
    std::fs::read(&png).expect("no screenshot was written")
}

/// Runs the binary for `run_ms` with `initial` as the file and replaces it (atomically, like the
/// Settings window) with each `(at_ms, text)` of `edits`; returns the log.
fn live(initial: &str, edits: &[(u64, &str)], run_ms: u64) -> String {
    let d = Dirs::new();
    std::fs::write(d.config(), initial).unwrap();
    let mut child = d
        .command()
        .args(["--bench-hidden", "--exit-after", &run_ms.to_string()])
        .arg("--config")
        .arg(d.config())
        .args(["-e", "/bin/sh", "-c", SCENE])
        .spawn()
        .unwrap();
    let mut at = 0;
    for (when, text) in edits {
        std::thread::sleep(Duration::from_millis(when - at));
        at = *when;
        let tmp = d.p("cfg").join("new.toml");
        std::fs::write(&tmp, text).unwrap();
        std::fs::rename(&tmp, d.config()).unwrap();
    }
    let st = child.wait().unwrap();
    assert!(st.success(), "inkterm exited with {st:?}");
    d.assert_no_socket();
    d.log()
}

fn count(log: &str, needle: &str) -> usize {
    log.lines().filter(|l| l.contains(needle)).count()
}

// ---- live reload through the watcher ----------------------------------------------------------

#[test]
#[ignore = "needs a window-server session: just e2e-audit"]
fn audit_a_file_edit_applies_without_a_restart() {
    let log = live(
        "[font]\nsize = 15\n",
        &[(
            2500,
            "[font]\nsize = 15\n[ink]\ndarkness = 0.8\n[lamp]\nbrightness = 1.4\n",
        )],
        6000,
    );
    assert_eq!(count(&log, "config applied to the window"), 1, "{log}");
    assert_eq!(
        count(&log, "config reload banner=config reloaded rejected=false"),
        1,
        "{log}"
    );
    assert!(
        log.contains("look changed"),
        "the look was not re-applied\n{log}"
    );
}

#[test]
#[ignore = "needs a window-server session: just e2e-audit"]
fn audit_a_malformed_edit_is_rejected_and_keeps_the_last_good_configuration() {
    let log = live("[font]\nsize = 15\n", &[(2500, "[font\nsize = \n")], 5500);
    assert_eq!(count(&log, "rejected=true"), 1, "{log}");
    assert_eq!(
        count(&log, "config applied to the window"),
        0,
        "a rejected file was applied\n{log}"
    );
}

#[test]
#[ignore = "needs a window-server session: just e2e-audit"]
fn audit_a_wrong_type_edit_is_rejected_with_a_located_error() {
    let log = live("", &[(2500, "[font]\nsize = \"big\"\n")], 5500);
    let line = log
        .lines()
        .find(|l| l.contains("config reload"))
        .expect("no reload line");
    assert!(line.contains("rejected=true"), "{line}");
    assert!(
        line.contains("font.size"),
        "the banner does not name the key: {line}"
    );
}

#[test]
#[ignore = "needs a window-server session: just e2e-audit"]
fn audit_a_out_of_range_edit_is_clamped_with_a_warning_and_still_applied() {
    let log = live("", &[(2500, "[font]\nsize = 500\n")], 5500);
    let line = log
        .lines()
        .find(|l| l.contains("config reload"))
        .expect("no reload line");
    assert!(
        line.contains("outside 4..96") || line.contains("outside"),
        "{line}"
    );
    assert_eq!(count(&log, "config applied to the window"), 1, "{log}");
}

#[test]
#[ignore = "needs a window-server session: just e2e-audit"]
fn audit_a_unknown_key_warns_and_applies() {
    let log = live(
        "",
        &[(2500, "[ink]\ndarkness = 0.9\n[nosuch]\nx = 1\n")],
        5500,
    );
    let line = log
        .lines()
        .find(|l| l.contains("config reload"))
        .expect("no reload line");
    assert!(
        line.contains("nosuch") && line.contains("rejected=false"),
        "{line}"
    );
    assert_eq!(count(&log, "config applied to the window"), 1, "{log}");
}

// ---- the render changes with the key ----------------------------------------------------------

/// Keys whose effect is visible in a hidden render, each with a file that changes only them.
const VISIBLE: &[(&str, &str)] = &[
    ("window.columns", "[window]\ncolumns = 60\n"),
    ("window.rows", "[window]\nrows = 20\n"),
    ("window.desk_margin", "[window]\ndesk_margin = 30\n"),
    ("appearance.theme", "[appearance]\ntheme = \"daylight\"\n"),
    ("appearance.scheme", "[appearance]\nscheme = \"night\"\n"),
    ("appearance.plain", "[appearance]\nplain = true\n"),
    ("appearance.vignette", "[appearance]\nvignette = 0.0\n"),
    ("paper.color", "[paper]\ncolor = \"#223344\"\n"),
    (
        "paper.night_color",
        "[appearance]\nscheme = \"night\"\n[paper]\nnight_color = \"#707070\"\n",
    ),
    ("paper.texture", "[paper]\ntexture = 2.0\n"),
    ("background.shadow", "[background]\nshadow = 0.0\n"),
    ("ink.style", "[ink]\nstyle = \"worn\"\n"),
    ("ink.darkness", "[ink]\ndarkness = 0.7\n"),
    (
        "ink.glow_in_shadow",
        "[lamp]\nmodel = \"fan\"\n[ink]\nglow_in_shadow = false\n",
    ),
    (
        "ink.glow_hysteresis",
        "[lamp]\nmodel = \"fan\"\n[ink]\nglow_hysteresis = 1.25\n",
    ),
    ("colors.mode", "[colors]\nmode = \"exact\"\n"),
    ("colors.foreground", "[colors]\nforeground = \"#0000FF\"\n"),
    (
        "colors.palette",
        "[colors]\npalette = [\"#000000\",\"#00ff00\",\"#00ff00\",\"#00ff00\",\"#00ff00\",\"#00ff00\",\"#00ff00\",\"#ffffff\",\"#000000\",\"#00ff00\",\"#00ff00\",\"#00ff00\",\"#00ff00\",\"#00ff00\",\"#00ff00\",\"#ffffff\"]\n",
    ),
    ("font.size", "[font]\nsize = 22\n"),
    ("font.weight", "[font]\nweight = \"bold\"\n"),
    ("font.embolden", "[font]\nembolden = 1.0\n"),
    ("font.bold_is_bright", "[font]\nbold_is_bright = true\n"),
    ("lamp.enabled", "[lamp]\nenabled = false\n"),
    ("lamp.model", "[lamp]\nmodel = \"fan\"\n"),
    ("lamp.coverage", "[lamp]\ncoverage = 1.0\n"),
    ("lamp.brightness", "[lamp]\nbrightness = 1.6\n"),
    ("lamp.ambient", "[lamp]\nambient = 0.6\n"),
    ("lamp.spill", "[lamp]\nspill = 0.3\n"),
    ("lamp.bottom.half_angle", "[lamp.bottom]\nhalf_angle = 30\n"),
    ("lamp.bottom.edge", "[lamp.bottom]\nedge = 30\n"),
    ("lamp.bottom.gates", "[lamp.bottom]\ngates = \"mock\"\n"),
    ("lamp.bottom.floor", "[lamp.bottom]\nfloor = 1.0\n"),
    (
        "lamp.bottom.colour",
        "[lamp.bottom]\ncolour = \"#E9E6EF\"\n",
    ),
    ("lamp.bottom.tilt", "[lamp.bottom]\ntilt = 25\n"),
    // Fan-model keys (the fan model is selected with the key).
    ("lamp.warmth", "[lamp]\nmodel = \"fan\"\nwarmth = 1.0\n"),
    ("lamp.drop", "[lamp]\nmodel = \"fan\"\ndrop = 6.0\n"),
    (
        "lamp.half_angle",
        "[lamp]\nmodel = \"fan\"\nhalf_angle = 90\n",
    ),
    ("lamp.edge", "[lamp]\nmodel = \"fan\"\nedge = 30\n"),
    (
        "lamp.band_height",
        "[lamp]\nmodel = \"fan\"\nband_height = 3.0\n",
    ),
];

#[test]
#[ignore = "needs a window-server session: just e2e-audit"]
fn audit_a_every_visible_key_changes_the_render() {
    let base = render("");
    assert_eq!(base, render(""), "the baseline render is not deterministic");
    let mut same = Vec::new();
    // Four renders at a time: each is its own process and its own temp tree.
    for chunk in VISIBLE.chunks(4) {
        let results: Vec<(&str, Vec<u8>)> = std::thread::scope(|s| {
            let hs: Vec<_> = chunk
                .iter()
                .map(|(k, cfg)| s.spawn(move || (*k, render(cfg))))
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for (k, png) in results {
            if png == base {
                same.push(k);
            }
        }
    }
    assert!(same.is_empty(), "keys with no visible effect: {same:?}");
}

/// A key written to the file must change the render; asserted per bug.
fn assert_changes_render(cfg: &str, what: &str) {
    assert_ne!(
        render(""),
        render(cfg),
        "{what} changed nothing in the render"
    );
}

#[test]
fn audit_a001_window_padding_changes_the_render() {
    assert_changes_render("[window]\npadding = 60\n", "window.padding");
}

#[test]
fn audit_a002_tab_bar_always_shows_the_bar() {
    assert_changes_render(
        "[window]\ntab_bar = \"always\"\n",
        "window.tab_bar = always",
    );
}

#[test]
fn audit_a003_quick_bar_true_shows_the_bar() {
    assert_changes_render("[window]\nquick_bar = true\n", "window.quick_bar");
}

#[test]
fn audit_a004_line_height_changes_the_render() {
    assert_changes_render("[font]\nline_height = 2.0\n", "font.line_height");
}

#[test]
fn audit_a004_letter_spacing_changes_the_render() {
    assert_changes_render("[font]\nletter_spacing = 4.0\n", "font.letter_spacing");
}

#[test]
fn audit_a004_ligatures_reach_the_text_system() {
    // The bundled Courier Prime has no liga/calt feature, so the setting cannot change the
    // render and no pixel diff is asserted. The value that window creation hands to
    // `TextSystem::set_ligatures` is logged at debug level (win/mod.rs) and checked here.
    let line = |log: &str| {
        log.lines()
            .find(|l| l.contains("font.ligatures set"))
            .map(str::to_owned)
            .unwrap_or_default()
    };
    let on = line(&live("[font]\nligatures = true\n", &[], 4000));
    assert!(
        on.contains("ligatures=true"),
        "font.ligatures = true: {on:?}"
    );
    let off = line(&live("", &[], 4000));
    assert!(off.contains("ligatures=false"), "default is off: {off:?}");
}

#[test]
fn audit_a009_colors_background_changes_the_render() {
    assert_changes_render("[colors]\nbackground = \"#00FF00\"\n", "colors.background");
}

// ---- A-012: a value at the lower bound of a range warns --------------------------------------

#[test]
fn audit_a012_a_range_minimum_reloads_without_a_warning() {
    let log = live("", &[(2500, "[ink]\ndarkness = 0.6\n")], 5500);
    let line = log
        .lines()
        .find(|l| l.contains("config reload"))
        .expect("no reload line");
    assert!(
        line.contains("banner=config reloaded"),
        "darkness = 0.6 (the documented minimum) shows a banner: {line}"
    );
}

// ---- the Settings window itself (needs AppKit; debug builds only) ------------------------------

fn selftest(flag: &str) -> (bool, String) {
    let d = Dirs::new();
    let out = d.p("out");
    std::fs::create_dir_all(&out).unwrap();
    let o = Command::new(BIN)
        .env_clear()
        .env("HOME", d.p("home"))
        .env("XDG_CONFIG_HOME", d.p("cfg"))
        .env("TMPDIR", d.p("tmp"))
        .env("INKTERM_TEST_SHELL", "/bin/sh")
        .env("PATH", "/usr/bin:/bin")
        .arg(flag)
        .arg(&out)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    (o.status.success(), text)
}

#[test]
#[cfg(debug_assertions)]
fn audit_a011_settings_window_opens_in_a_debug_build() {
    let (ok, text) = selftest("--settings-selftest");
    assert!(ok, "the existing T-SET self-test aborts:\n{text}");
}

/// The checks of `--audit-settings-selftest`, by name.
fn checks() -> Vec<(String, bool, String)> {
    let (_, text) = selftest("--audit-settings-selftest");
    text.lines()
        .filter_map(|l| {
            let (verdict, rest) = l.split_once(' ')?;
            let (name, why) = rest.split_once(": ").unwrap_or((rest, ""));
            matches!(verdict, "PASS" | "FAIL")
                .then(|| (name.to_owned(), verdict == "PASS", why.to_owned()))
        })
        .collect()
}

#[test]
#[cfg(debug_assertions)]
#[ignore = "needs a window-server session (and, until A-011 is fixed, fails there): just e2e-audit"]
fn audit_a_settings_window_checks_that_pass_today() {
    let all = checks();
    assert!(
        all.len() > 10,
        "the audit self-test did not run (A-011?): {all:?}"
    );
    let failed: Vec<_> = all
        .iter()
        .filter(|(n, ok, _)| !ok && !n.starts_with("bug_a"))
        .collect();
    assert!(failed.is_empty(), "{failed:?}");
}

fn bug_check(name: &str) {
    let all = checks();
    let c = all
        .iter()
        .find(|(n, _, _)| n == name)
        .unwrap_or_else(|| panic!("check {name} did not run (A-011?): {all:?}"));
    assert!(c.1, "{name}: {}", c.2);
}

#[test]
#[cfg(debug_assertions)]
fn audit_a013_colour_well_accessibility_label_follows_the_scheme() {
    bug_check("bug_a013_colour_well_accessibility_label_follows_the_scheme");
}

#[test]
#[cfg(debug_assertions)]
fn audit_a013_colour_well_accessibility_help_follows_the_scheme() {
    bug_check("bug_a013_colour_well_accessibility_help_follows_the_scheme");
}

#[test]
#[cfg(debug_assertions)]
fn audit_a014_font_family_row_says_it_needs_a_restart() {
    bug_check("bug_a014_font_family_row_says_it_needs_a_restart");
}

// ---- CI plumbing ---------------------------------------------------------------------------------

fn repo_file(rel: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn audit_a016_test_recipes_print_the_skip_lines() {
    let just = repo_file("justfile");
    for recipe in ["test:", "test-unit:"] {
        let body: String = just
            .lines()
            .skip_while(|l| !l.starts_with(recipe))
            .skip(1)
            .take_while(|l| l.starts_with(' ') || l.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if body.contains("scripts/test-run.sh") {
            let script = repo_file("scripts/test-run.sh");
            let fallback: Vec<&str> = script
                .lines()
                .map(str::trim_start)
                .filter(|l| l.starts_with("cargo test "))
                .collect();
            assert!(
                !fallback.is_empty() && fallback.iter().all(|l| l.contains("--nocapture")),
                "recipe `{recipe}` runs scripts/test-run.sh, whose cargo test fallback lines must all carry \
                 --nocapture, or `skipped: ...` lines of passing tests are never printed and \
                 `silent_skip_patterns` of scripts/ci/run.sh cannot match:\n{}",
                fallback.join("\n")
            );
            let nextest = repo_file(".config/nextest.toml");
            let ci: Vec<&str> = nextest
                .lines()
                .skip_while(|l| l.trim() != "[profile.ci]")
                .skip(1)
                .take_while(|l| !l.trim_start().starts_with('['))
                .collect();
            assert!(
                ci.iter()
                    .any(|l| l.trim() == r#"success-output = "immediate""#),
                "recipe `{recipe}` runs scripts/test-run.sh, so [profile.ci] of .config/nextest.toml must \
                 set success-output = \"immediate\", or `skipped: ...` lines of passing tests are never \
                 printed under nextest:\n{}",
                ci.join("\n")
            );
        } else {
            assert!(
                body.contains("--nocapture"),
                "recipe `{recipe}` runs `cargo test` without --nocapture, so `skipped: ...` lines of passing \
                 tests are never printed and `silent_skip_patterns` of scripts/ci/run.sh cannot match:\n{body}"
            );
        }
    }
}
