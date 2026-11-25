//! Command line (SPEC FR-CFG-5, plus measurement and look flags). Flags given on the command
//! line override the configuration file: [`Options::given`] records them, and
//! [`crate::config_bridge`] fills every other field from the configuration.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use inkterm_config::keys::{Binding, Chord};

use inkterm_render::model::look::{
    BottomGates, InkStyle, LampCandidate, LampModel, Preset, Scheme, ThemeKind,
};
use inkterm_render::model::palette::ColorMode;
use inkterm_render::text::FontWeight;

use crate::layout::window::TabBarMode;

/// `cursor.skin` (SPEC 3.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorSkin {
    /// Type-guide with amber dots (default).
    #[default]
    Guide,
    /// Plain block.
    Classic,
}

/// `--select`: first and last viewport cell `(row, column)`.
pub type SelectArg = ((i64, usize), (i64, usize));

/// Environment variable selecting the look preset (`spec` / `ref`, docs/DEVIATIONS.md D17).
pub const PRESET_ENV: &str = "INKTERM_LOOK_PRESET";

/// What to do when the child exits (FR-PTY-4 `on_exit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OnExit {
    /// Close on status 0, otherwise hold (default).
    #[default]
    Auto,
    /// Always hold until a key press.
    Hold,
    /// Always close.
    Close,
}

/// `--scheme paper|night` (D298): the colour scheme of the lamp theme. The app maps it to
/// `appearance.scheme` when the flag is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemeArg {
    /// Light paper, dark ink.
    Paper,
    /// Dark grey paper lit by the lamp, light ink.
    Night,
}

impl SchemeArg {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "paper" => Some(Self::Paper),
            "night" => Some(Self::Night),
            _ => None,
        }
    }
}

/// Look parameters that only the configuration file sets (`None` = the preset's value).
#[derive(Debug, Clone, PartialEq)]
pub struct Tuning {
    /// `lamp.reading_mode`.
    pub reading_mode: Option<bool>,
    /// `lamp.bottom.colour` as sRGB hex.
    pub lamp_colour: Option<u32>,
    /// `ink.darkness`.
    pub darkness: Option<f32>,
    /// `ink.glow_in_shadow`.
    pub glow_in_shadow: Option<bool>,
    /// `ink.glow_hysteresis`.
    pub glow_hysteresis: Option<f32>,
    /// `paper.texture`.
    pub paper_texture: Option<f32>,
    /// `paper.color` as sRGB `0xRRGGBB`.
    pub paper_colour: Option<u32>,
    /// `appearance.scheme`, or the `--scheme` flag (D298; applies in the lamp theme only).
    pub scheme: Scheme,
    /// `paper.night_color` as sRGB `0xRRGGBB` (D302), `None` = the default grey.
    pub night_paper: Option<u32>,
    /// `ink.strike_animation`: the struck-through text animates (off under Reduce Motion).
    pub strike_animation: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            reading_mode: None,
            lamp_colour: None,
            darkness: None,
            glow_in_shadow: None,
            glow_hysteresis: None,
            paper_texture: None,
            paper_colour: None,
            scheme: Scheme::default(),
            night_paper: None,
            // The schema default (`ink.strike_animation = true`).
            strike_animation: true,
        }
    }
}

/// `[effects]` as the app needs it (FR-FX-7, section 3 of `docs/specs/clear-fall.md`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "independent config switches")]
pub struct Effects {
    /// `effects.enabled`.
    pub enabled: bool,
    /// `effects.sound`: landing ticks (also needs `sound.enabled`).
    pub sound: bool,
    /// `effects.wanderer`: the visitor in the dark corner (FR-WAN-7).
    pub wanderer: bool,
    /// `effects.result_mark`: the command-result mark (FR-MARK-7).
    pub result_mark: bool,
    /// Physics, glyph cap and timing of the next trigger.
    pub params: inkterm_render::fall::Params,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            enabled: true,
            sound: true,
            wanderer: true,
            result_mark: true,
            params: inkterm_render::fall::Params::default(),
        }
    }
}

/// Parsed options.
#[allow(
    clippy::struct_excessive_bools,
    reason = "one field per independent command-line switch"
)]
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// `-e CMD ARGS...`: program instead of the login shell (else the profile's command).
    pub command: Option<Vec<String>>,
    /// `--config PATH`: configuration file instead of the default location.
    pub config: Option<PathBuf>,
    /// `--profile NAME`: profile instead of `general.default_profile`.
    pub profile: Option<String>,
    /// `--working-directory DIR`: start directory of the first window (else the profile's).
    pub working_directory: Option<PathBuf>,
    /// Flags given on the command line, as typed (`--font-size`): they win over the
    /// configuration file.
    pub given: BTreeSet<String>,
    /// Working directory of new panes: `--working-directory`, else the profile's `cwd`.
    pub cwd: Option<PathBuf>,
    /// Profile environment (default profile's entries, then the profile's).
    pub env: Vec<(String, String)>,
    /// `[keybindings]`: the user's entries over the defaults of SPEC 6.
    pub keybindings: BTreeMap<Chord, Binding>,
    /// `scrollback.lines`.
    pub scrollback: usize,
    /// `clipboard.osc52_read` / `osc52_write` / `osc52_max_bytes`.
    pub osc52_read: bool,
    /// See `osc52_read`.
    pub osc52_write: bool,
    /// See `osc52_read`.
    pub osc52_max_bytes: usize,
    /// `cursor.blink_interval_ms`: half the blink period.
    pub blink_half_period: Duration,
    /// Look parameters set by the configuration file only.
    pub tuning: Tuning,
    /// `lamp.carry` with a `lamp.carry_modifier` other than `none` (SPEC 3.3 Carry).
    pub carry: bool,
    /// `input.option_as_meta` (FR-IN-2).
    pub option_as_meta: inkterm_input::OptionAsMeta,
    /// `font.bold_is_bright`, `colors.palette`, `colors.foreground`.
    pub color_policy: crate::convert::ColorPolicy,
    /// `paste.confirm_multiline` / `paste.confirm_control_chars` (SEC-3).
    pub paste_confirm: crate::paste::Confirm,
    /// `general.confirm_close_running` (FR-PTY-5): ask before closing a running program.
    pub confirm_close_running: bool,
    /// `window.restore` (FR-WIN-2): save the session and bring it back at launch.
    pub restore: bool,
    /// `window.new_tab_cwd = "home"`: new tabs and splits start in the home folder instead of
    /// the focused pane's folder.
    pub new_tab_home: bool,
    /// `--font FAMILY`: configured family (first in the fallback chain).
    pub font: Option<String>,
    /// `--font-size PT`.
    pub font_size: f32,
    /// `--font-file PATH` (repeatable): extra font files loaded next to the bundled family.
    pub font_files: Vec<PathBuf>,
    /// `--font-weight regular|medium|semibold|bold`.
    pub font_weight: FontWeight,
    /// `--font-embolden PX`: extra outline emboldening in points (1x pixels), 0..1.
    pub font_embolden: f32,
    /// Initial grid.
    pub cols: u16,
    /// Initial grid.
    pub rows: u16,
    /// `--hold` / `--close`.
    pub on_exit: OnExit,
    /// `--bench-cat FILE`: run `cat FILE`, print throughput and the longest frame gap.
    pub bench_cat: Option<PathBuf>,
    /// `--shot-after MS PATH`: render the window to PNG after MS milliseconds, then quit.
    pub shot: Option<(Duration, PathBuf)>,
    /// `--exit-after MS`: quit after MS milliseconds.
    pub exit_after: Option<Duration>,
    /// `--render-occluded`: when the window has no drawable (locked screen, hidden), render
    /// into an offscreen target instead, paced at 60 Hz (measurements without a display).
    pub render_occluded: bool,
    /// `--bench-hidden` (D133, only with `--exit-after`): the window is created hidden and never
    /// ordered front; implies `--render-occluded` (a hidden window has no drawable).
    pub bench_hidden: bool,
    /// `--look-preset spec|ref` (default from `INKTERM_LOOK_PRESET`, else `spec`).
    pub preset: Preset,
    /// `--theme lamp|daylight`.
    pub theme: ThemeKind,
    /// `--scheme paper|night` (`None` = not given: the file's `appearance.scheme` applies).
    pub scheme: Option<SchemeArg>,
    /// `--plain`.
    pub plain: bool,
    /// `--ink-style fresh|seasoned|worn|clean`.
    pub ink_style: InkStyle,
    /// `--colors ink|exact`.
    pub colors: ColorMode,
    /// `--cursor-skin guide|classic`.
    pub cursor_skin: CursorSkin,
    /// `--select R1,C1-R2,C2`: select viewport cells before `--shot-after` renders
    /// (screenshots and goldens of the selection highlighter).
    pub select: Option<SelectArg>,
    /// `--copy-on-select on|off` (`selection.copy_on_select`, default on: owner decision).
    pub copy_on_select: bool,
    /// `--bell-audio on|off` (`bell.audio`, default on; the synthesised bell, BEL-1).
    pub bell_audio: bool,
    /// `bell.strength` (file only).
    pub bell_strength: inkterm_audio::BellStrength,
    /// `sound.enabled` (file only; typing sounds, off by default).
    pub sound_enabled: bool,
    /// `sound.pack` (file only; mechanical by default, D178).
    pub sound_pack: inkterm_audio::Pack,
    /// `sound.volume` 0..1 (file only).
    pub sound_volume: f32,
    /// `sound.mute_on_secure_input` (file only).
    pub sound_mute_on_secure: bool,
    /// `[effects]` (file only): the clear-screen letter fall.
    pub effects: Effects,
    /// `shell_integration.prompt_marks`: record OSC 133 marks (gutter marks, output selection).
    pub prompt_marks: bool,
    /// `shell_integration.notify_after_s`: notify when a command ran this long, s (0 = always).
    pub notify_after_s: u32,
    /// `shell_integration.inject`: inject the integration into new zsh and bash shells.
    pub shell_inject: bool,
    /// `shell_integration.editor_defaults`: the vim defaults of the injection (`INKTERM_EDITOR_DEFAULTS`).
    pub editor_defaults: bool,
    /// `[images]` (file only; FR-IMG, SEC-5): protocol switch and limits of the image layer.
    pub images: inkterm_term::ImageConfig,
    /// `--cursor-blink on|off` (`cursor.blink`, default on; docs/DEVIATIONS.md D57).
    pub cursor_blink: bool,
    /// `--cursor-blink-timeout S`: blinking stops after S seconds without input or output
    /// (`None` = never, the default).
    pub cursor_blink_timeout: Option<Duration>,
    /// `--lamp on|off` (`None` = theme default).
    pub lamp: Option<bool>,
    /// `--lamp-follow-ms MS` (`None` = preset value).
    pub follow_ms: Option<f32>,
    /// `--lamp-soft` / `--lamp-hard`: smooth union and smooth reach change (D55; `None` =
    /// the preset's, soft for the default preset).
    pub lamp_soft: Option<bool>,
    /// `--lamp-model bottom|fan` (`lamp.model`; `None` = the preset's, bottom by default).
    pub lamp_model: Option<LampModel>,
    /// `--lamp-gates mock|midway|strict` (`lamp.bottom.gates`; `None` = mock).
    pub lamp_gates: Option<BottomGates>,
    /// `--lamp-floor F`: explicit bottom-model light floor 0..1 (debug; overrides the floor
    /// derived from the gates).
    pub lamp_floor: Option<f32>,
    /// `--desk-margin PT` (`window.desk_margin`, 0..40, default 0).
    pub desk_margin: f32,
    /// `--lamp-candidate default|spec|a|b` (D52).
    pub lamp_candidate: LampCandidate,
    /// `--lamp-half-angle DEG` and `--lamp-set NAME=VALUE`, applied in order over the preset.
    pub lamp_set: Vec<(String, f32)>,
    /// `--no-flicker`.
    pub no_flicker: bool,
    /// `--vignette V`: `appearance.vignette` override (0..1).
    pub vignette: Option<f32>,
    /// `--emissive-y Y`: luminance of emissive ink in shadow (0.30..0.95; D53).
    pub emissive_y: Option<f32>,
    /// `--follow-system`: macOS Light selects daylight, Dark selects lamp.
    pub follow_system: bool,
    /// `--reduce-motion`: force reduced motion on (OR with the system setting).
    pub reduce_motion: bool,
    /// `--increase-contrast`: force increased contrast on (OR with the system setting).
    pub increase_contrast: bool,
    /// `--focus on|off`: pin the window's key status (screenshots on a locked screen, where
    /// the window never becomes key); `None` follows the window.
    pub focus: Option<bool>,
    /// `window.padding`: sheet inner padding in points (SPEC 3.2).
    pub padding_pt: f32,
    /// `window.tab_bar` (SPEC 3.9).
    pub tab_bar: TabBarMode,
    /// `window.quick_bar`: the quick bar shown in new windows (D-FIX-01).
    pub quick_bar: bool,
    /// `font.line_height`: line height, times the size (SPEC 3.7).
    pub line_height: f32,
    /// `font.letter_spacing`: extra letter spacing, pt.
    pub letter_spacing: f32,
    /// `font.ligatures`: programming ligatures.
    pub ligatures: bool,
    /// `scroll.multiplier`: lines per wheel step.
    pub scroll_multiplier: f32,
    /// `scroll.alt_screen_arrows`: the wheel sends arrow keys on the alternate screen.
    pub alt_screen_arrows: bool,
    /// `links.schemes`: URL schemes that may be opened.
    pub link_schemes: Vec<String>,
    /// `links.detect_urls`: detect URLs in plain text.
    pub detect_urls: bool,
    /// `selection.word_separators`: characters that end a word for double-click selection.
    pub word_separators: String,
    /// `bell.visual`: the window flashes on a bell (SPEC 3.9).
    pub bell_visual: bool,
    /// `colors.cursor` as sRGB `0xRRGGBB` (`None` = the scheme's cursor colour).
    pub cursor_colour: Option<u32>,
    /// `colors.selection` as sRGB `0xRRGGBB` (`None` = the SPEC 3.9 highlighter).
    pub selection_colour: Option<u32>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            command: None,
            config: None,
            profile: None,
            working_directory: None,
            given: BTreeSet::new(),
            cwd: None,
            env: Vec::new(),
            keybindings: BTreeMap::new(),
            scrollback: 10_000,
            osc52_read: false,
            osc52_write: true,
            osc52_max_bytes: 786_432,
            blink_half_period: Duration::from_millis(600),
            tuning: Tuning::default(),
            carry: true,
            option_as_meta: inkterm_input::OptionAsMeta::default(),
            color_policy: crate::convert::ColorPolicy::default(),
            paste_confirm: crate::paste::Confirm::default(),
            confirm_close_running: true,
            restore: true,
            new_tab_home: false,
            font: None,
            font_size: 15.0,
            font_files: Vec::new(),
            // Medium by default (owner: bolder type, matched to the design mock).
            font_weight: FontWeight::Medium,
            font_embolden: 0.0,
            // SPEC 7 `[window] columns = 100, rows = 30` (WIN-1).
            cols: 100,
            rows: 30,
            on_exit: OnExit::Auto,
            bench_cat: None,
            shot: None,
            exit_after: None,
            render_occluded: false,
            bench_hidden: false,
            preset: Preset::Spec,
            theme: ThemeKind::Lamp,
            scheme: None,
            plain: false,
            // Fresh by default: crisp, dark ink like the design mock.
            ink_style: InkStyle::Fresh,
            colors: ColorMode::Ink,
            cursor_skin: CursorSkin::Guide,
            select: None,
            copy_on_select: true,
            bell_audio: true,
            bell_strength: inkterm_audio::BellStrength::Medium,
            sound_enabled: false,
            sound_pack: inkterm_audio::Pack::Mechanical,
            sound_volume: 0.5,
            sound_mute_on_secure: true,
            effects: Effects::default(),
            prompt_marks: true,
            notify_after_s: 30,
            shell_inject: true,
            editor_defaults: true,
            images: inkterm_term::ImageConfig::default(),
            cursor_blink: true,
            cursor_blink_timeout: None,
            lamp: None,
            follow_ms: None,
            lamp_set: Vec::new(),
            lamp_candidate: LampCandidate::Default,
            lamp_model: None,
            lamp_gates: None,
            lamp_floor: None,
            desk_margin: 0.0,
            lamp_soft: None,
            no_flicker: false,
            emissive_y: None,
            vignette: None,
            follow_system: false,
            reduce_motion: false,
            increase_contrast: false,
            focus: None,
            padding_pt: 14.0,
            tab_bar: TabBarMode::Auto,
            quick_bar: false,
            line_height: 1.25,
            letter_spacing: 0.0,
            ligatures: false,
            scroll_multiplier: 3.0,
            alt_screen_arrows: true,
            link_schemes: ["http", "https", "mailto", "file"]
                .map(String::from)
                .to_vec(),
            detect_urls: true,
            word_separators: inkterm_config::schema::WORD_SEPARATORS.to_owned(),
            bell_visual: true,
            cursor_colour: None,
            selection_colour: None,
        }
    }
}

/// Result of parsing.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    /// Run the terminal.
    Run(Box<Options>),
    /// Print this text and exit 0.
    Print(String),
}

/// Usage text.
pub const USAGE: &str = "usage: inkterm [options] [-e COMMAND [ARGS...]]
       inkterm shell-integration <zsh|bash|fish>

  -e, --command CMD ARGS...  run CMD instead of the login shell (rest of the line)
      --config PATH          configuration file (default: $XDG_CONFIG_HOME/inkterm/inkterm.toml,
                             else ~/.config/inkterm/inkterm.toml); reloaded when it changes
      --profile NAME         profile to use instead of general.default_profile
      --working-directory DIR  start directory of the first window
      --print-default-config print the commented default configuration file and exit
      --list-actions         print the bindable actions with their default chords and exit
  shell-integration SHELL    print the line to add to the rc file of zsh, bash or fish

Every flag below overrides the same setting of the configuration file, also after a live
reload; settings without a flag come from the file.

      --font FAMILY          font family (fallback: Courier Prime, Menlo, system)
      --font-size PT         font size in points, 4..96 (default 15); exits 2 when the
                             window would not fit the GPU texture limit
      --font-file PATH       load a font file (repeatable; select it with --font FAMILY)
      --font-weight W        regular | medium | semibold | bold (default medium); the
                             nearest real face is used, missing weight is synthesised
      --font-embolden PX     extra outline emboldening in points (1x pixels), 0..1
      --cols N, --rows N     initial grid size, 2..1000 x 1..500 (default 100 x 30);
                             out of range, or too large for the GPU, exits 2
      --hold | --close       on child exit: always hold / always close (default: close
                             on status 0, otherwise hold until a key)
      --bench-cat FILE       run `cat FILE`, print MB/s and the longest frame gap, quit
      --shot-after MS PNG    render the window to PNG after MS milliseconds, then quit
      --exit-after MS        quit after MS milliseconds
      --select R1,C1-R2,C2   select viewport cells (0-based) before --shot-after renders
      --render-occluded      render offscreen (60 Hz) while the window has no drawable,
                             e.g. on a locked screen (for the measurements above)
      --bench-hidden         automation: never show the window (needs --exit-after; implies
                             --render-occluded)

Look (temporary until the M4 config and menus; shortcuts: Cmd+L lamp, Cmd+Shift+L theme,
Cmd+Shift+P plain mode; comparison: Cmd+Option+Shift + M lamp model, G gates, B blink,
S soft lamp, 1 / 2 / 9 / 0 lamp cone):
      --look-preset spec|ref     lamp preset (default: $INKTERM_LOOK_PRESET, else spec)
      --theme lamp|daylight      theme (default lamp)
      --scheme paper|night       colour scheme of the lamp theme (default: appearance.scheme)
      --follow-system            macOS Light selects daylight, Dark selects lamp
      --plain                    plain mode (no legibility-reducing effect)
      --ink-style STYLE          fresh | seasoned | worn | clean (default fresh)
      --colors ink|exact         colour mapping (default ink)
      --cursor-skin guide|classic  cursor for the default shape (default guide)
      --copy-on-select on|off    copy a mouse selection to the clipboard (default on)
      --bell-audio on|off        system beep on BEL (default on)
      --cursor-blink on|off      blink the cursor unless the application chooses
                                 (default on; 1.2 s period, steady while typing)
      --cursor-blink-timeout S   stop blinking after S s without input or output
                                 (default 0 = never)
      --lamp on|off              lamp switch (default: theme default)
      --lamp-model bottom|fan    light field: fixture under the cursor column (default)
                                 or the cursor-anchored fan
      --lamp-gates G             bottom model contrast gates, the light floor follows:
                                 mock (default: no floor, as dark as the design mock),
                                 midway (4.5:1 / 3.0:1) or strict (7:1 / 4.5:1)
      --lamp-floor F             explicit bottom model light floor 0..1 (debug)
      --desk-margin PT           desk frame around the sheet, 0..40 (default 0)
      --lamp-follow-ms MS        lamp follow time constant, 0..400 (default 60)
      --lamp-candidate C         lamp cone: default (the preset's; b for the default
                                 preset), spec (76 deg, band 0.9, SPEC 3.3),
                                 a (45 deg, band 3.0), b (56 deg, band 2.0); keys
                                 Cmd+Option+Shift+1 / 2 / 9 / 0: a / b / spec / default
      --lamp-soft | --lamp-hard  soft lamp (default): no kink between fan, glow and band
                                 and no horizon at the lamp's row; hard = SPEC 3.3 formula
                                 (Cmd+Option+Shift+S toggles)
      --lamp-half-angle DEG      bottom model cone half angle, 20..90 (default 56; live:
                                 Cmd+Option+[ / ]); fan model: --lamp-set half_angle=DEG
      --lamp-set NAME=VALUE      any numeric [lamp] parameter (coverage, brightness, warmth,
                                 ambient, drop, half_angle, edge, core_radius, band_height,
                                 spill, below_ratio, tail, flicker, follow_ms) or
                                 bottom.NAME (half_angle 20..90, edge,
                                 tilt -30..30, live: Cmd+Option+, / .); repeatable;
                                 an out-of-range value exits 2
      --no-flicker               lamp flicker off
      --vignette V               vignette strength 0..1 (default: theme, lamp 0.55)
      --emissive-y Y             luminance of the glowing ink in shadow, 0.30..0.95
                                 (default: cream #CDB9A6, about 0.50)
      --reduce-motion            force reduced motion (else the macOS setting)
      --increase-contrast        force increased contrast (else the macOS setting)
      --focus on|off             pin the window's key status (screenshots); default: follow it
  -h, --help                 this text
  -V, --version              version

Logs: ~/Library/Logs/Inkterm/inkterm.log (level from INKTERM_LOG, default info).";

/// `--font-file PATH` must name a readable font file, checked before the window is created
/// (a missing or non-font file is a usage error, exit 2, like the other argument errors).
fn check_font_file(path: &Path) -> Result<(), String> {
    let shown = path.display();
    let meta = std::fs::metadata(path).map_err(|e| format!("--font-file {shown}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("--font-file {shown}: not a file"));
    }
    let data = std::fs::read(path).map_err(|e| format!("--font-file {shown}: {e}"))?;
    if inkterm_render::text::font_face_count(&data) == 0 {
        return Err(format!("--font-file {shown}: not a font"));
    }
    Ok(())
}

fn number<T: std::str::FromStr>(flag: &str, v: Option<String>) -> Result<T, String> {
    let v = v.ok_or_else(|| format!("{flag} needs a value"))?;
    v.parse()
        .map_err(|_| format!("{flag}: not a valid number: {v:?}"))
}

fn millis(flag: &str, v: Option<String>) -> Result<Duration, String> {
    number::<u64>(flag, v).map(Duration::from_millis)
}

/// `R1,C1-R2,C2` of `--select`.
fn parse_select(v: Option<String>) -> Result<SelectArg, String> {
    let v = v.ok_or("--select needs a value")?;
    let bad = || format!("--select: expected R1,C1-R2,C2, got {v:?}");
    let point = |p: &str| -> Option<(i64, usize)> {
        let (r, c) = p.split_once(',')?;
        Some((r.trim().parse().ok()?, c.trim().parse().ok()?))
    };
    let (a, b) = v.split_once('-').ok_or_else(bad)?;
    Ok((point(a).ok_or_else(bad)?, point(b).ok_or_else(bad)?))
}

fn choice<T>(flag: &str, v: Option<String>, f: impl Fn(&str) -> Option<T>) -> Result<T, String> {
    let v = v.ok_or_else(|| format!("{flag} needs a value"))?;
    f(&v).ok_or_else(|| format!("{flag}: unknown value {v:?}"))
}

/// Look flags (temporary until the M4 config). Returns `false` for an unknown flag.
#[allow(
    clippy::too_many_lines,
    reason = "one match arm per flag until the M4 config replaces them"
)]
fn look_flag(
    o: &mut Options,
    arg: &str,
    it: &mut impl Iterator<Item = String>,
) -> Result<bool, String> {
    match arg {
        "--look-preset" => o.preset = choice(arg, it.next(), Preset::parse)?,
        "--theme" => o.theme = choice(arg, it.next(), ThemeKind::parse)?,
        "--scheme" => o.scheme = Some(choice(arg, it.next(), SchemeArg::parse)?),
        "--plain" => o.plain = true,
        "--ink-style" => o.ink_style = choice(arg, it.next(), InkStyle::parse)?,
        "--colors" => o.colors = choice(arg, it.next(), ColorMode::parse)?,
        "--cursor-skin" => {
            o.cursor_skin = choice(arg, it.next(), |s| match s {
                "guide" => Some(CursorSkin::Guide),
                "classic" => Some(CursorSkin::Classic),
                _ => None,
            })?;
        }
        "--copy-on-select" | "--bell-audio" => {
            let on = choice(arg, it.next(), |s| match s {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            })?;
            if arg == "--copy-on-select" {
                o.copy_on_select = on;
            } else {
                o.bell_audio = on;
            }
        }
        "--cursor-blink" => {
            o.cursor_blink = choice(arg, it.next(), |s| match s {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            })?;
        }
        "--cursor-blink-timeout" => {
            let secs: u64 = number(arg, it.next())?;
            o.cursor_blink_timeout = (secs > 0).then(|| Duration::from_secs(secs));
        }
        "--lamp-model" => o.lamp_model = Some(choice(arg, it.next(), LampModel::parse)?),
        "--lamp-floor" => {
            let f: f32 = number(arg, it.next())?;
            if !(0.0..=1.0).contains(&f) {
                return Err("--lamp-floor must be between 0 and 1".to_owned());
            }
            o.lamp_floor = Some(f);
        }
        "--lamp-gates" => o.lamp_gates = Some(choice(arg, it.next(), BottomGates::parse)?),
        "--desk-margin" => {
            let pt: f32 = number(arg, it.next())?;
            if !(0.0..=40.0).contains(&pt) {
                return Err("--desk-margin must be between 0 and 40".to_owned());
            }
            o.desk_margin = pt;
        }
        "--lamp" => {
            o.lamp = Some(choice(arg, it.next(), |s| match s {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            })?);
        }
        "--lamp-follow-ms" => {
            let ms: f32 = number(arg, it.next())?;
            if !(0.0..=400.0).contains(&ms) {
                return Err("--lamp-follow-ms must be between 0 and 400".to_owned());
            }
            o.follow_ms = Some(ms);
        }
        "--lamp-soft" => o.lamp_soft = Some(true),
        "--lamp-hard" => o.lamp_soft = Some(false),
        "--lamp-candidate" => {
            o.lamp_candidate = choice(arg, it.next(), LampCandidate::parse)?;
        }
        "--lamp-half-angle" => {
            let deg: f32 = number(arg, it.next())?;
            if !(20.0..=90.0).contains(&deg) {
                return Err("--lamp-half-angle must be between 20 and 90".to_owned());
            }
            o.lamp_set.push(("bottom.half_angle".to_owned(), deg));
        }
        "--lamp-set" => {
            let v = it.next().ok_or("--lamp-set needs NAME=VALUE")?;
            let (name, value) = v
                .split_once('=')
                .ok_or_else(|| format!("--lamp-set: expected NAME=VALUE, got {v:?}"))?;
            let value: f32 = value
                .parse()
                .map_err(|_| format!("--lamp-set {name}: not a valid number: {value:?}"))?;
            let mut probe = inkterm_render::model::look::LampParams::default();
            probe
                .set(name, value)
                .map_err(|e| format!("--lamp-set: {e}"))?;
            if let Some((lo, hi)) = inkterm_render::model::look::LampParams::range(name)
                && !(lo..=hi).contains(&value)
            {
                return Err(format!("--lamp-set {name} must be between {lo} and {hi}"));
            }
            o.lamp_set.push((name.to_owned(), value));
        }
        "--no-flicker" => o.no_flicker = true,
        "--vignette" => {
            let v: f32 = number(arg, it.next())?;
            if !(0.0..=1.0).contains(&v) {
                return Err("--vignette must be between 0 and 1".to_owned());
            }
            o.vignette = Some(v);
        }
        "--emissive-y" => {
            let y: f32 = number(arg, it.next())?;
            if !(0.30..=0.95).contains(&y) {
                return Err("--emissive-y must be between 0.30 and 0.95".to_owned());
            }
            o.emissive_y = Some(y);
        }
        "--follow-system" => o.follow_system = true,
        "--reduce-motion" => o.reduce_motion = true,
        "--increase-contrast" => o.increase_contrast = true,
        "--focus" => {
            o.focus = Some(choice(arg, it.next(), |s| match s {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            })?);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Shells that have an integration script (`assets/shell-integration/inkterm.<shell>`).
const SHELLS: [&str; 3] = ["zsh", "bash", "fish"];

/// The folder of the integration scripts: `Contents/Resources/shell-integration/` of the app
/// bundle when `exe` is `Contents/MacOS/<binary>`, else (a development build) the repository's
/// `assets/shell-integration/` (`repo_assets` is `None` in release and dist builds, D124: the
/// build-time source path is not compiled in, so no home path ships).
fn scripts_dir(exe: Option<&Path>, repo_assets: Option<&Path>) -> Option<PathBuf> {
    exe.and_then(Path::parent)
        .and_then(Path::parent)
        .map(|contents| contents.join("Resources").join("shell-integration"))
        .filter(|dir| dir.is_dir())
        .or_else(|| {
            let dir = repo_assets?.join("shell-integration");
            dir.is_dir().then(|| dir.canonicalize().unwrap_or(dir))
        })
}

/// `source 'DIR/inkterm.SHELL'` with the path single-quoted for that shell.
fn source_line(shell: &str, dir: &Path) -> String {
    let path = dir.join(format!("inkterm.{shell}")).display().to_string();
    let quoted = if shell == "fish" {
        // Inside fish single quotes only `\` and `\'` are special.
        format!("'{}'", path.replace('\\', "\\\\").replace('\'', "\\'"))
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    };
    format!("source {quoted}")
}

/// The folder of the integration scripts of the running app (the bundle, else a development
/// build's repository).
fn integration_scripts() -> Option<PathBuf> {
    // Test builds only: the e2e test points the app at a read-only copy of the scripts.
    #[cfg(feature = "e2e-hooks")]
    if let Some(dir) = std::env::var_os("INKTERM_SI_E2E_SCRIPTS") {
        return Some(PathBuf::from(dir));
    }
    // Resolved, so a symlink to the binary still finds the bundle it lives in.
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.canonicalize().unwrap_or(p));
    #[cfg(debug_assertions)]
    let repo = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"));
    #[cfg(not(debug_assertions))]
    let repo: Option<PathBuf> = None;
    scripts_dir(exe.as_deref(), repo.as_deref())
}

/// The folder the shell injection reads (`shell_integration.inject`), only when its files are
/// all there: `inkterm.zsh`, `inkterm.bash`, `zsh/.zshenv` and `bash/bashrc`. `None` otherwise.
pub(crate) fn injection_scripts() -> Option<PathBuf> {
    let dir = integration_scripts()?;
    let present = dir.join("inkterm.zsh").is_file()
        && dir.join("inkterm.bash").is_file()
        && ["zsh/.zshenv", "bash/bashrc"]
            .iter()
            .all(|f| dir.join(f).is_file());
    present.then_some(dir)
}

/// `inkterm shell-integration <shell>` (FR-SH-4): the line to add to the shell's rc file
/// (`~/.zshrc`, `~/.bashrc`, `~/.config/fish/config.fish`), so it can be appended with `>>`.
/// Nothing is written or injected.
///
/// # Errors
/// A message for a missing or unknown shell (exit status 2).
fn shell_integration(shell: Option<&str>) -> Result<String, String> {
    let Some(shell) = shell else {
        return Err(format!(
            "shell-integration needs a shell: {}",
            SHELLS.join(", ")
        ));
    };
    if !SHELLS.contains(&shell) {
        return Err(format!(
            "shell-integration: unknown shell {shell:?} (use {})",
            SHELLS.join(", ")
        ));
    }
    let dir =
        integration_scripts().ok_or("shell-integration: the integration scripts were not found")?;
    Ok(source_line(shell, &dir))
}

/// Parses arguments (without the program name) with the environment's preset.
///
/// # Errors
/// A message for an unknown flag or a bad value.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Parsed, String> {
    parse_with_env(args, std::env::var(PRESET_ENV).ok().as_deref())
}

/// Longest `--exit-after` of a hidden automation run (D133): it cannot outlive a forgotten run.
const BENCH_HIDDEN_MAX: Duration = Duration::from_secs(600);

/// [`parse`] with an explicit value of `INKTERM_LOOK_PRESET`.
///
/// # Errors
/// A message for an unknown flag or a bad value.
#[allow(clippy::too_many_lines, reason = "one match over every flag")]
pub fn parse_with_env(
    args: impl IntoIterator<Item = String>,
    preset_env: Option<&str>,
) -> Result<Parsed, String> {
    let mut o = Options::default();
    if let Some(p) = preset_env.filter(|p| !p.is_empty()) {
        o.preset = Preset::parse(p).ok_or_else(|| format!("{PRESET_ENV}: unknown preset {p:?}"))?;
    }
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        if arg.starts_with("--") {
            o.given.insert(arg.clone());
        }
        match arg.as_str() {
            "-h" | "--help" => return Ok(Parsed::Print(USAGE.to_owned())),
            "--print-default-config" => {
                return Ok(Parsed::Print(inkterm_config::default_config_toml()));
            }
            "--list-actions" => {
                return Ok(Parsed::Print(
                    inkterm_config::list_actions() + &crate::shortcuts::fixed_chords_text(),
                ));
            }
            "shell-integration" => {
                let shell = it.next();
                if let Some(extra) = it.next() {
                    return Err(format!("shell-integration: unexpected argument {extra:?}"));
                }
                return shell_integration(shell.as_deref()).map(Parsed::Print);
            }
            "--config" => o.config = Some(PathBuf::from(it.next().ok_or("--config needs a path")?)),
            "--profile" => o.profile = Some(it.next().ok_or("--profile needs a name")?),
            "--working-directory" => {
                o.working_directory = Some(PathBuf::from(
                    it.next().ok_or("--working-directory needs a directory")?,
                ));
            }
            "-V" | "--version" => {
                return Ok(Parsed::Print(format!("inkterm {}", inkterm_term::VERSION)));
            }
            "-e" | "--command" => {
                let rest: Vec<String> = it.by_ref().collect();
                if rest.is_empty() {
                    return Err(format!("{arg} needs a command"));
                }
                o.command = Some(rest);
            }
            "--font" => o.font = Some(it.next().ok_or("--font needs a family")?),
            "--select" => {
                o.select = Some(parse_select(it.next())?);
            }
            "--font-size" => {
                let size: f32 = number(&arg, it.next())?;
                if !(4.0..=96.0).contains(&size) {
                    return Err("--font-size must be between 4 and 96".to_owned());
                }
                o.font_size = size;
            }
            "--font-file" => {
                let path = PathBuf::from(it.next().ok_or("--font-file needs a path")?);
                check_font_file(&path)?;
                o.font_files.push(path);
            }
            "--font-weight" => o.font_weight = choice(&arg, it.next(), FontWeight::parse)?,
            "--font-embolden" => {
                let px: f32 = number(&arg, it.next())?;
                if !(0.0..=1.0).contains(&px) {
                    return Err("--font-embolden must be between 0 and 1".to_owned());
                }
                o.font_embolden = px;
            }
            "--cols" => {
                let cols = number::<u16>(&arg, it.next())?;
                if !(2..=1000).contains(&cols) {
                    return Err("--cols must be between 2 and 1000".to_owned());
                }
                o.cols = cols;
            }
            "--rows" => {
                let rows = number::<u16>(&arg, it.next())?;
                if !(1..=500).contains(&rows) {
                    return Err("--rows must be between 1 and 500".to_owned());
                }
                o.rows = rows;
            }
            "--hold" => o.on_exit = OnExit::Hold,
            "--close" => o.on_exit = OnExit::Close,
            "--bench-cat" => {
                o.bench_cat = Some(PathBuf::from(it.next().ok_or("--bench-cat needs a file")?));
            }
            "--shot-after" => {
                let ms = millis(&arg, it.next())?;
                let path = it.next().ok_or("--shot-after needs MS and a PNG path")?;
                o.shot = Some((ms, PathBuf::from(path)));
            }
            "--exit-after" => o.exit_after = Some(millis(&arg, it.next())?),
            "--render-occluded" => o.render_occluded = true,
            "--bench-hidden" => (o.bench_hidden, o.render_occluded) = (true, true),
            other => {
                if !look_flag(&mut o, other, &mut it)? {
                    return Err(format!("unknown argument {other:?}\n\n{USAGE}"));
                }
            }
        }
    }
    if o.bench_hidden {
        match o.exit_after {
            None => return Err("--bench-hidden needs --exit-after".to_owned()),
            Some(d) if d > BENCH_HIDDEN_MAX => {
                return Err("--bench-hidden: --exit-after is at most 600000 ms".to_owned());
            }
            Some(_) => {}
        }
    }
    if let Some(file) = &o.bench_cat {
        if o.command.is_some() {
            return Err("--bench-cat and -e are exclusive".to_owned());
        }
        o.command = Some(vec!["/bin/cat".to_owned(), file.display().to_string()]);
        o.on_exit = OnExit::Close;
    }
    Ok(Parsed::Run(Box::new(o)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn print(args: &[&str]) -> Result<String, String> {
        match parse_with_env(args.iter().map(|s| (*s).to_owned()), None) {
            Ok(Parsed::Print(text)) => Ok(text),
            Ok(Parsed::Run(_)) => Err("ran".to_owned()),
            Err(e) => Err(e),
        }
    }

    #[test]
    fn shell_integration_prints_one_source_line_per_shell() {
        // The development build finds the repository's scripts.
        for shell in ["zsh", "bash", "fish"] {
            let line = print(&["shell-integration", shell]).unwrap();
            assert!(
                line.starts_with("source '") && line.ends_with(&format!("/inkterm.{shell}'")),
                "{line}"
            );
            assert_eq!(line.lines().count(), 1);
            let path = line.trim_start_matches("source '").trim_end_matches('\'');
            assert!(Path::new(path).is_file(), "{path}");
        }
    }

    #[test]
    fn shell_integration_rejects_an_unknown_or_missing_shell_and_extra_arguments() {
        for args in [
            &["shell-integration", "powershell"][..],
            &["shell-integration", ""],
            &["shell-integration"],
            &["shell-integration", "zsh", "extra"],
        ] {
            assert!(print(args).is_err(), "{args:?}");
        }
        let e = print(&["shell-integration", "nu"]).unwrap_err();
        assert!(
            e.contains("unknown shell") && e.contains("zsh, bash, fish"),
            "{e}"
        );
    }

    #[test]
    fn scripts_come_from_the_bundle_when_it_has_them_else_from_the_repository() {
        let tmp = tempfile::Builder::new()
            .prefix("inkterm-si-")
            .tempdir()
            .unwrap();
        let root = tmp.path().to_path_buf();
        let exe = root.join("Inkterm.app/Contents/MacOS/inkterm");
        let bundle = root.join("Inkterm.app/Contents/Resources/shell-integration");
        let repo = root.join("repo");
        std::fs::create_dir_all(repo.join("shell-integration")).unwrap();
        // No bundle folder: the repository one.
        let dir = scripts_dir(Some(&exe), Some(&repo)).unwrap();
        assert!(dir.ends_with("repo/shell-integration"), "{dir:?}");
        std::fs::create_dir_all(&bundle).unwrap();
        assert_eq!(scripts_dir(Some(&exe), Some(&repo)).unwrap(), bundle);
        // Neither.
        std::fs::remove_dir_all(&bundle).unwrap();
        std::fs::remove_dir_all(repo.join("shell-integration")).unwrap();
        assert_eq!(scripts_dir(Some(&exe), Some(&repo)), None);
        // D124: without a repository folder (release builds) only the bundle counts.
        assert_eq!(scripts_dir(Some(&exe), None), None);
    }

    #[test]
    fn the_source_line_quotes_the_path_for_the_shell() {
        let dir = Path::new("/Users/o'neil/My Apps/Inkterm.app/shell-integration");
        assert_eq!(
            source_line("zsh", dir),
            "source '/Users/o'\\''neil/My Apps/Inkterm.app/shell-integration/inkterm.zsh'"
        );
        assert_eq!(
            source_line("fish", dir),
            "source '/Users/o\\'neil/My Apps/Inkterm.app/shell-integration/inkterm.fish'"
        );
    }

    fn run(args: &[&str]) -> Options {
        match parse_with_env(args.iter().map(|s| (*s).to_owned()), None).unwrap() {
            Parsed::Run(o) => *o,
            Parsed::Print(p) => panic!("{p}"),
        }
    }

    #[test]
    fn command_takes_the_rest() {
        let o = run(&["--font-size", "13", "-e", "vim", "-u", "NONE", "--hold"]);
        assert!((o.font_size - 13.0).abs() < f32::EPSILON);
        assert_eq!(
            o.command,
            Some(vec![
                "vim".into(),
                "-u".into(),
                "NONE".into(),
                "--hold".into()
            ])
        );
        assert_eq!(o.on_exit, OnExit::Auto);
    }

    #[test]
    fn bench_hidden_needs_exit_after_and_implies_render_occluded() {
        assert!(
            parse(["--bench-hidden".to_owned()])
                .err()
                .is_some_and(|e| e.contains("--exit-after"))
        );
        let o = run(&["--bench-hidden", "--exit-after", "1000"]);
        assert!(o.bench_hidden && o.render_occluded);
        assert!(!run(&[]).bench_hidden);
        assert!(run(&["--bench-hidden", "--exit-after", "600000"]).bench_hidden);
        assert!(
            parse(["--bench-hidden", "--exit-after", "600001"].map(str::to_owned))
                .err()
                .is_some_and(|e| e.contains("600000"))
        );
    }

    #[test]
    fn measurement_flags() {
        let o = run(&[
            "--shot-after",
            "1500",
            "out.png",
            "--exit-after",
            "9000",
            "--hold",
        ]);
        assert_eq!(
            o.shot,
            Some((Duration::from_millis(1500), PathBuf::from("out.png")))
        );
        assert_eq!(o.exit_after, Some(Duration::from_millis(9000)));
        assert_eq!(o.on_exit, OnExit::Hold);
        assert!(!o.render_occluded);
        let o = run(&["--bench-cat", "/tmp/x", "--render-occluded"]);
        assert!(o.render_occluded);
        assert_eq!(o.command, Some(vec!["/bin/cat".into(), "/tmp/x".into()]));
        assert_eq!(o.on_exit, OnExit::Close);
    }

    #[test]
    fn scheme_flag_is_parsed_and_unset_by_default() {
        assert_eq!(run(&[]).scheme, None, "absent: the file decides");
        assert_eq!(run(&["--scheme", "paper"]).scheme, Some(SchemeArg::Paper));
        assert_eq!(run(&["--scheme", "night"]).scheme, Some(SchemeArg::Night));
        assert_eq!(
            run(&["--theme", "lamp", "--scheme", "night"]).scheme,
            Some(SchemeArg::Night)
        );
        assert!(parse(["--scheme".to_owned(), "dark".to_owned()]).is_err());
        assert!(parse(["--scheme".to_owned()]).is_err());
    }

    #[test]
    fn look_flags_and_preset_env() {
        let o = run(&[
            "--theme",
            "daylight",
            "--plain",
            "--ink-style",
            "worn",
            "--colors",
            "exact",
            "--cursor-skin",
            "classic",
            "--cursor-blink",
            "off",
            "--cursor-blink-timeout",
            "0",
            "--lamp",
            "off",
            "--lamp-follow-ms",
            "60",
        ]);
        assert_eq!(o.theme, ThemeKind::Daylight);
        assert!(o.plain);
        assert_eq!(o.ink_style, InkStyle::Worn);
        assert_eq!(o.colors, ColorMode::Exact);
        assert_eq!(o.cursor_skin, CursorSkin::Classic);
        assert!(!o.cursor_blink);
        assert_eq!(o.cursor_blink_timeout, None);
        let d = run(&[]);
        assert!(d.cursor_blink, "the cursor blinks by default");
        assert!(d.copy_on_select && d.bell_audio);
        assert_eq!((d.cols, d.rows), (100, 30));
        let q = run(&["--copy-on-select", "off", "--bell-audio", "off"]);
        assert!(!q.copy_on_select && !q.bell_audio);
        assert_eq!(d.cursor_blink_timeout, None);
        assert_eq!(run(&["--select", "1,2-3,4"]).select, Some(((1, 2), (3, 4))));
        assert!(parse(["--select".to_owned(), "1-2".to_owned()]).is_err());
        let lm = run(&[
            "--lamp-model",
            "fan",
            "--lamp-floor",
            "0",
            "--desk-margin",
            "8",
        ]);
        assert_eq!(lm.lamp_model, Some(LampModel::Fan));
        assert_eq!(lm.lamp_floor, Some(0.0));
        assert!((lm.desk_margin - 8.0).abs() < f32::EPSILON);
        assert!(parse(["--lamp-floor".to_owned(), "2".to_owned()]).is_err());
        assert_eq!(
            run(&["--lamp-gates", "midway"]).lamp_gates,
            Some(BottomGates::Midway)
        );
        assert_eq!(
            run(&["--lamp-gates", "off"]).lamp_gates,
            Some(BottomGates::Mock),
            "hidden alias"
        );
        assert!(parse(["--lamp-gates".to_owned(), "nope".to_owned()]).is_err());
        let q = run(&["--cursor-blink-timeout", "30"]);
        assert_eq!(q.cursor_blink_timeout, Some(Duration::from_secs(30)));
        assert!(parse(["--cursor-blink".to_owned(), "yes".to_owned()]).is_err());
        assert_eq!(o.lamp, Some(false));
        assert_eq!(o.follow_ms, Some(60.0));
        assert_eq!(o.preset, Preset::Spec);
        let env =
            |args: &[&str], env| match parse_with_env(args.iter().map(|s| (*s).to_owned()), env) {
                Ok(Parsed::Run(o)) => Ok(o.preset),
                Ok(Parsed::Print(_)) => Err(String::new()),
                Err(e) => Err(e),
            };
        assert_eq!(env(&[], Some("ref")), Ok(Preset::Ref));
        assert_eq!(
            env(&["--look-preset", "spec"], Some("ref")),
            Ok(Preset::Spec)
        );
        assert!(env(&[], Some("nope")).is_err());
        assert!(parse(["--theme".to_owned(), "dark".to_owned()]).is_err());
        assert!(parse(["--lamp-follow-ms".to_owned(), "900".to_owned()]).is_err());
        let o = run(&[
            "--lamp-half-angle",
            "45",
            "--lamp-set",
            "drop=2.5",
            "--lamp-set",
            "edge=8",
        ]);
        assert_eq!(
            o.lamp_set,
            vec![
                ("bottom.half_angle".to_owned(), 45.0),
                ("drop".to_owned(), 2.5),
                ("edge".to_owned(), 8.0)
            ]
        );
        assert!(parse(["--lamp-set".to_owned(), "nope=1".to_owned()]).is_err());
        assert!(parse(["--lamp-set".to_owned(), "drop".to_owned()]).is_err());
        assert!(parse(["--lamp-half-angle".to_owned(), "20".to_owned()]).is_ok());
        assert!(parse(["--lamp-half-angle".to_owned(), "19".to_owned()]).is_err());
        assert!(parse(["--lamp-half-angle".to_owned(), "91".to_owned()]).is_err());
    }

    #[test]
    fn numeric_flags_reject_out_of_range_values() {
        // B-019 / D-FIX-21: --lamp-set rejects what the dedicated flags reject.
        assert!(parse(["--lamp-set".to_owned(), "follow_ms=500".to_owned()]).is_err());
        assert!(parse(["--lamp-set".to_owned(), "bottom.half_angle=5".to_owned()]).is_err());
        assert!(parse(["--lamp-set".to_owned(), "bottom.tilt=40".to_owned()]).is_err());
        assert!(parse(["--lamp-set".to_owned(), "bottom.tilt=-30".to_owned()]).is_ok());
        // B-016 / D-FIX-19: --cols / --rows reject out-of-range values (no silent clamp).
        assert!(parse(["--cols".to_owned(), "1".to_owned()]).is_err());
        assert!(parse(["--cols".to_owned(), "1001".to_owned()]).is_err());
        assert!(parse(["--rows".to_owned(), "0".to_owned()]).is_err());
        assert!(parse(["--rows".to_owned(), "501".to_owned()]).is_err());
        assert!(
            parse([
                "--cols".to_owned(),
                "2".to_owned(),
                "--rows".to_owned(),
                "500".to_owned()
            ])
            .is_ok()
        );
        // B-017: a missing --font-file is a usage error.
        assert!(parse(["--font-file".to_owned(), "/nonexistent/none.ttf".to_owned()]).is_err());
    }

    #[test]
    fn errors() {
        assert!(parse(["-e".to_owned()]).is_err());
        assert!(parse(["--font-size".to_owned(), "x".to_owned()]).is_err());
        assert!(parse(["--font-size".to_owned(), "500".to_owned()]).is_err());
        assert!(parse(["--nope".to_owned()]).is_err());
        assert!(matches!(parse(["-V".to_owned()]), Ok(Parsed::Print(_))));
    }
}
