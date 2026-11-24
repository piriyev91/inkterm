//! Configuration bridge (SPEC 4.6, FR-CFG-1..5): the configuration file as the app's
//! [`Options`].
//!
//! [`ConfigState`] loads the file (`--config`, else the default location), resolves the profile
//! (`--profile`, else `general.default_profile`) and turns the result into [`Options`] with
//! [`effective_options`]: every setting comes from the file unless the same flag was given on
//! the command line (`Options::given`), so command-line flags keep winning after a live reload.
//! The file is watched on a background thread; a reload arrives through the channel of the
//! state and is applied by the event loop (`UserEvent::ConfigReloaded`). A rejected reload keeps
//! the last good configuration and yields the located diagnostics as banner text.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use inkterm_config::schema;
use inkterm_config::{
    Config, ConfigWatcher, Diagnostic, LiveConfig, LoadResult, Loaded, Resolved, load_or_default,
};
use inkterm_render::model::look::{
    BottomGates, InkStyle, LampModel, LampParams, Look, Scheme, ThemeKind,
};
use inkterm_render::model::palette::ColorMode;
use inkterm_render::text::FontWeight;

use crate::cli::{CursorSkin, OnExit, Options, Tuning};
use crate::convert::ColorPolicy;
use crate::paste::Confirm;

/// How long a config banner stays on the last row (longer than an ordinary notice).
pub(crate) const BANNER_FOR: Duration = Duration::from_secs(12);

/// Longest banner text, bytes.
const BANNER_MAX: usize = 400;

impl Tuning {
    /// Applies the lamp parameters that only the file sets over `lamp` (a preset's lamp).
    pub(crate) fn apply_lamp(&self, lamp: &mut LampParams) {
        if let Some(v) = self.reading_mode {
            lamp.reading_mode = v;
        }
        if let Some(c) = self.lamp_colour {
            lamp.bottom.colour = c;
        }
    }

    /// Sets the ink and paper parameters of `look` from the file, or from `preset` where the
    /// file leaves them at their defaults.
    pub(crate) fn apply_look(&self, look: &mut Look, preset: &Look) {
        look.darkness = self.darkness.unwrap_or(preset.darkness);
        look.glow_in_shadow = self.glow_in_shadow.unwrap_or(preset.glow_in_shadow);
        look.glow_hysteresis = self.glow_hysteresis.unwrap_or(preset.glow_hysteresis);
        look.texture = self.paper_texture.unwrap_or(preset.texture);
        look.paper_colour = self.paper_colour.or(preset.paper_colour);
        look.scheme = self.scheme;
        look.night_paper = self.night_paper;
    }
}

/// The lamp of `o` before the cone candidate and the `--lamp-set` values: the preset, then the
/// follow time, soft / hard, model, gates, floor and the file-only lamp parameters.
pub(crate) fn base_lamp(o: &Options) -> LampParams {
    let mut lamp = Look::preset(o.preset).lamp;
    if let Some(ms) = o.follow_ms {
        lamp.follow_ms = ms;
    }
    if let Some(soft) = o.lamp_soft {
        lamp.soft = soft;
    }
    if let Some(model) = o.lamp_model {
        lamp.model = model;
    }
    if let Some(gates) = o.lamp_gates {
        lamp.bottom.gates = gates;
    }
    if let Some(floor) = o.lamp_floor {
        lamp.bottom.floor = Some(floor);
    }
    o.tuning.apply_lamp(&mut lamp);
    lamp
}

fn differs(a: f32, b: f32) -> bool {
    (a - b).abs() > f32::EPSILON
}

/// The numeric `[lamp]` / `[lamp.bottom]` values the file changed from its defaults, as
/// `--lamp-set` entries. Defaults are left out so the cone candidates (live shortcuts, the
/// preset) keep working until the file says otherwise.
fn lamp_overrides(l: &schema::Lamp) -> Vec<(String, f32)> {
    let d = schema::Lamp::default();
    let mut out = Vec::new();
    let mut add = |name: &str, value: f32, default: f32| {
        if differs(value, default) {
            out.push((name.to_owned(), value));
        }
    };
    add("coverage", l.coverage, d.coverage);
    add("brightness", l.brightness, d.brightness);
    add("warmth", l.warmth, d.warmth);
    add("ambient", l.ambient, d.ambient);
    add("drop", l.drop, d.drop);
    add("half_angle", l.half_angle, d.half_angle);
    add("edge", l.edge, d.edge);
    add("core_radius", l.core_radius, d.core_radius);
    add("band_height", l.band_height, d.band_height);
    add("spill", l.spill, d.spill);
    add("below_ratio", l.below_ratio, d.below_ratio);
    add("tail", l.tail, d.tail);
    add("flicker", l.flicker, d.flicker);
    add("unfocused_dim", l.unfocused_dim, d.unfocused_dim);
    add(
        "bottom.half_angle",
        l.bottom.half_angle,
        d.bottom.half_angle,
    );
    add("bottom.edge", l.bottom.edge, d.bottom.edge);
    add("bottom.tilt", l.bottom.tilt, d.bottom.tilt);
    out
}

fn tuning(c: &Config) -> Tuning {
    let d = Config::default();
    Tuning {
        reading_mode: (c.lamp.reading_mode != d.lamp.reading_mode).then_some(c.lamp.reading_mode),
        lamp_colour: (c.lamp.bottom.colour != d.lamp.bottom.colour)
            .then_some(c.lamp.bottom.colour.0),
        darkness: differs(c.ink.darkness, d.ink.darkness).then_some(c.ink.darkness),
        glow_in_shadow: (c.ink.glow_in_shadow != d.ink.glow_in_shadow)
            .then_some(c.ink.glow_in_shadow),
        glow_hysteresis: differs(c.ink.glow_hysteresis, d.ink.glow_hysteresis)
            .then_some(c.ink.glow_hysteresis),
        paper_texture: differs(c.paper.texture, d.paper.texture).then_some(c.paper.texture),
        paper_colour: c.paper.color.map(|colour| colour.0),
        scheme: Scheme::parse(c.appearance.scheme.name()).unwrap_or_default(),
        night_paper: c.paper.night_color.map(|colour| colour.0),
    }
}

fn on_exit(v: schema::OnExit) -> OnExit {
    match v {
        schema::OnExit::Close => OnExit::Close,
        schema::OnExit::Hold => OnExit::Hold,
        schema::OnExit::Auto => OnExit::Auto,
    }
}

fn cursor_skin(v: schema::CursorSkin) -> CursorSkin {
    match v {
        schema::CursorSkin::Guide => CursorSkin::Guide,
        schema::CursorSkin::Classic => CursorSkin::Classic,
    }
}

/// `~` and `~/...` in a profile's `cwd`.
fn expand_tilde(cwd: &str) -> PathBuf {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty());
    match (cwd.strip_prefix("~/"), cwd == "~", home) {
        (Some(rest), _, Some(h)) => Path::new(&h).join(rest),
        (None, true, Some(h)) => PathBuf::from(h),
        _ => PathBuf::from(cwd),
    }
}

/// The options of a window: `cli` (the command line) with every setting it did not give taken
/// from `r` (the resolved profile of the configuration file). `inherit_command` keeps the
/// command line's `-e` command (the first window); a window opened later starts the profile's
/// command (or the login shell).
#[allow(
    clippy::too_many_lines,
    reason = "one assignment per setting of the file"
)]
pub(crate) fn effective_options(cli: &Options, r: &Resolved, inherit_command: bool) -> Options {
    let c = &r.config;
    let given = |flags: &[&str]| flags.iter().any(|f| cli.given.contains(*f));
    let mut o = cli.clone();
    o.command = if inherit_command {
        cli.command.clone().or_else(|| r.command.clone())
    } else {
        r.command.clone()
    };
    o.cwd = cli
        .working_directory
        .as_ref()
        .map(|d| std::path::absolute(d).unwrap_or_else(|_| d.clone()))
        .or_else(|| r.cwd.as_deref().map(expand_tilde));
    o.env = r.env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    o.keybindings.clone_from(&c.keybindings);

    // Font (SPEC 3.7). The default family is left to the bundled chain.
    if !given(&["--font"]) && c.font.family != schema::Font::default().family {
        o.font = Some(c.font.family.clone());
    }
    if !given(&["--font-size"]) {
        o.font_size = c.font.size.clamp(4.0, 96.0);
    }
    if !given(&["--font-weight"])
        && let Some(w) = FontWeight::parse(c.font.weight.name())
    {
        o.font_weight = w;
    }
    if !given(&["--font-embolden"]) {
        o.font_embolden = c.font.embolden.clamp(0.0, 1.0);
    }

    // Window and process.
    if !given(&["--cols"]) {
        o.cols = c.window.columns.clamp(2, 1000);
    }
    if !given(&["--rows"]) {
        o.rows = c.window.rows.clamp(1, 500);
    }
    if !given(&["--hold", "--close"]) {
        o.on_exit = on_exit(c.general.on_exit);
    }
    if !given(&["--desk-margin"]) {
        o.desk_margin = c.window.desk_margin.clamp(0.0, 40.0);
    }
    o.confirm_close_running = c.general.confirm_close_running;
    o.restore = c.window.restore;
    o.new_tab_home = c.window.new_tab_cwd == schema::NewTabCwd::Home;
    o.scrollback = usize::try_from(c.scrollback.lines)
        .unwrap_or(usize::MAX)
        .min(1_000_000);
    o.osc52_read = c.clipboard.osc52_read;
    o.osc52_write = c.clipboard.osc52_write;
    o.osc52_max_bytes = usize::try_from(c.clipboard.osc52_max_bytes).unwrap_or(usize::MAX);

    // Look (SPEC 3.3 to 3.10).
    if !given(&["--theme"])
        && let Some(t) = ThemeKind::parse(c.appearance.theme.name())
    {
        o.theme = t;
    }
    // `--theme` without `--follow-system` pins the theme: the system appearance no longer
    // picks it.
    o.follow_system = if given(&["--theme"]) && !given(&["--follow-system"]) {
        false
    } else {
        cli.follow_system || c.appearance.follow_system
    };
    o.plain = cli.plain || c.appearance.plain;
    o.vignette = cli.vignette.or(c.appearance.vignette);
    if !given(&["--ink-style"])
        && let Some(s) = InkStyle::parse(c.ink.style.name())
    {
        o.ink_style = s;
    }
    if !given(&["--colors"])
        && let Some(m) = ColorMode::parse(c.colors.mode.name())
    {
        o.colors = m;
    }
    if !given(&["--cursor-skin"]) {
        o.cursor_skin = cursor_skin(c.cursor.skin);
    }
    if !given(&["--lamp"]) {
        o.lamp = c.lamp.enabled;
    }
    // Option is the only modifier SPEC 7 allows besides `none` (no command-line flag exists).
    o.carry = c.lamp.carry && c.lamp.carry_modifier != schema::CarryModifier::None;
    // The file's defaults leave the preset's model and gates alone.
    if !given(&["--lamp-model"]) {
        o.lamp_model = (c.lamp.model != schema::LampModel::default())
            .then(|| LampModel::parse(c.lamp.model.name()))
            .flatten();
    }
    if !given(&["--lamp-gates"]) {
        o.lamp_gates = (c.lamp.bottom.gates != schema::BottomGates::default())
            .then(|| BottomGates::parse(c.lamp.bottom.gates.name()))
            .flatten();
    }
    if !given(&["--lamp-floor"]) {
        o.lamp_floor = c.lamp.bottom.floor;
    }
    if !given(&["--lamp-follow-ms"]) {
        o.follow_ms = differs(c.lamp.follow_ms, schema::Lamp::default().follow_ms)
            .then_some(c.lamp.follow_ms.clamp(0.0, 400.0));
    }
    // The file's lamp values first, so `--lamp-set` and `--lamp-half-angle` override them.
    o.lamp_set = lamp_overrides(&c.lamp);
    o.lamp_set.extend(cli.lamp_set.iter().cloned());
    o.tuning = tuning(c);
    // `--scheme` wins over `appearance.scheme` (the same pattern as `--theme`).
    if given(&["--scheme"])
        && let Some(arg) = cli.scheme
    {
        o.tuning.scheme = match arg {
            crate::cli::SchemeArg::Paper => Scheme::Paper,
            crate::cli::SchemeArg::Night => Scheme::Night,
        };
    }
    o.option_as_meta = match c.input.option_as_meta {
        schema::OptionAsMeta::None => inkterm_input::OptionAsMeta::None,
        schema::OptionAsMeta::Left => inkterm_input::OptionAsMeta::Left,
        schema::OptionAsMeta::Right => inkterm_input::OptionAsMeta::Right,
        schema::OptionAsMeta::Both => inkterm_input::OptionAsMeta::Both,
    };
    o.color_policy = ColorPolicy {
        bold_is_bright: c.font.bold_is_bright,
        palette: c.colors.palette.map(|p| p.map(|colour| colour.0)),
        foreground: c.colors.foreground.map(|colour| colour.0),
    };
    o.paste_confirm = Confirm {
        multiline: c.paste.confirm_multiline,
        control_chars: c.paste.confirm_control_chars,
    };

    // Behaviour.
    if !given(&["--copy-on-select"]) {
        o.copy_on_select = c.selection.copy_on_select;
    }
    if !given(&["--bell-audio"]) {
        o.bell_audio = c.bell.audio;
    }
    o.bell_strength = match c.bell.strength {
        schema::BellStrength::Soft => inkterm_audio::BellStrength::Soft,
        schema::BellStrength::Medium => inkterm_audio::BellStrength::Medium,
        schema::BellStrength::Strong => inkterm_audio::BellStrength::Strong,
    };
    o.sound_enabled = c.sound.enabled;
    o.sound_pack = match c.sound.pack {
        schema::SoundPack::Mechanical => inkterm_audio::Pack::Mechanical,
        schema::SoundPack::Typewriter => inkterm_audio::Pack::Typewriter,
    };
    o.sound_volume = c.sound.volume.clamp(0.0, 1.0);
    o.sound_mute_on_secure = c.sound.mute_on_secure_input;
    o.effects = effects_of(&c.effects);
    o.prompt_marks = c.shell_integration.prompt_marks;
    o.notify_after_s = c.shell_integration.notify_after_s;
    o.shell_inject = c.shell_integration.inject;
    o.images = image_config(&c.images);
    if !given(&["--cursor-blink"]) {
        o.cursor_blink = c.cursor.blink;
    }
    if !given(&["--cursor-blink-timeout"]) {
        o.cursor_blink_timeout = (c.cursor.blink_timeout_s > 0)
            .then(|| Duration::from_secs(u64::from(c.cursor.blink_timeout_s)));
    }
    o.blink_half_period = Duration::from_millis(u64::from(c.cursor.blink_interval_ms.max(1)));
    o
}

/// `[images]` as the terminal core takes it (limits clamped to the documented ranges).
fn image_config(i: &schema::Images) -> inkterm_term::ImageConfig {
    inkterm_term::ImageConfig {
        enabled: i.enabled,
        limits: inkterm_term::images::ImageLimits::from_config(
            i.max_pixels,
            i.max_dimension,
            i.memory_limit_mb,
            u16::try_from(i.sixel_color_registers).unwrap_or(u16::MAX),
            i.kitty_file_transfer,
        ),
        ..inkterm_term::ImageConfig::default()
    }
}

/// The text of the banner for `diags` (the located diagnostics of a load), one line for the
/// notice row: the first error (else the first warning) and how many more there are.
fn banner_text(diags: &[Diagnostic], notes: &[String]) -> String {
    let mut text = match diags.iter().find(|d| d.is_error()).or(diags.first()) {
        None => "config reloaded".to_owned(),
        Some(first) => match diags.len() - 1 {
            0 => first.to_string(),
            n => format!("{first} (+{n} more)"),
        },
    };
    for note in notes {
        text.push_str("; ");
        text.push_str(note);
    }
    format!(" {} ", inkterm_term::sanitize_text(&text, BANNER_MAX))
}

/// `banner` (a [`banner_text`]) with more notes of one window appended.
pub(crate) fn with_notes(banner: &str, notes: &[String]) -> String {
    if notes.is_empty() {
        return banner.to_owned();
    }
    let notes = inkterm_term::sanitize_text(&notes.join("; "), BANNER_MAX);
    format!(" {}; {notes} ", banner.trim())
}

/// The names of the defined profiles, shared with the IPC thread so it can refuse a request
/// for an unknown one.
pub(crate) type ProfileNames = Arc<Mutex<Vec<String>>>;

/// The refusal for a request naming a profile that is not defined (`None` when it is fine).
pub(crate) fn check_profile(names: &ProfileNames, profile: Option<&str>) -> Result<(), String> {
    let Some(p) = profile else {
        return Ok(());
    };
    // A poisoned lock lets no profile through.
    let Ok(names) = names.lock() else {
        tracing::error!("config: profile list unavailable (poisoned lock)");
        return Err(format!("no profile named {p:?} (profile list unavailable)"));
    };
    if names.iter().any(|n| n == p) {
        Ok(())
    } else {
        Err(format!(
            "no profile named {p:?}; defined: {}",
            names.join(", ")
        ))
    }
}

/// What a reload changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reloaded {
    /// The configuration in force differs from before (apply it to the windows).
    pub(crate) changed: bool,
    /// One line for the notice row: the located diagnostics, or "config reloaded".
    pub(crate) banner: String,
    /// The reload was rejected (the banner shows errors; the last good configuration stays).
    pub(crate) rejected: bool,
    /// The banner carries a located error (not only warnings).
    pub(crate) error: bool,
}

/// The loaded configuration, the command line, and the watcher of the file.
pub(crate) struct ConfigState {
    cli: Options,
    live: LiveConfig,
    path: Option<PathBuf>,
    /// Reloads queued by the watcher and by the Settings window ([`ConfigState::reload_sink`]).
    tx: Sender<LoadResult>,
    rx: Receiver<LoadResult>,
    watcher: Option<ConfigWatcher>,
    names: ProfileNames,
}

impl ConfigState {
    /// Loads the configuration for the command line `cli` and returns it with the options of
    /// the first window. A missing default file is the defaults; an invalid file starts with the
    /// defaults and shows its errors in the banner ([`ConfigState::banner`]).
    ///
    /// # Errors
    /// `--config` names a file that does not exist, or `--profile` names no profile.
    pub(crate) fn load(cli: &Options) -> Result<(Self, Options), String> {
        let path = cli
            .config
            .clone()
            .or_else(inkterm_config::default_config_path);
        if let Some(p) = cli.config.as_deref()
            && !p.exists()
        {
            return Err(format!("--config: {}: no such file", p.display()));
        }
        let first = match path.as_deref() {
            Some(p) => load_or_default(p),
            None => Ok(Loaded {
                config: Config::default(),
                warnings: Vec::new(),
            }),
        };
        let (tx, rx) = mpsc::channel();
        let state = Self {
            cli: cli.clone(),
            live: LiveConfig::new(first),
            path,
            tx,
            rx,
            watcher: None,
            names: Arc::new(Mutex::new(Vec::new())),
        };
        state.publish_profiles();
        let opts = state.options_for(None, true)?;
        for note in state.notes() {
            tracing::warn!("config: {note}");
        }
        Ok((state, opts))
    }

    /// The profile names for the IPC thread (kept current across reloads).
    pub(crate) fn profile_names(&self) -> ProfileNames {
        self.names.clone()
    }

    fn publish_profiles(&self) {
        if let Ok(mut names) = self.names.lock() {
            *names = self
                .live
                .config()
                .profile_names()
                .into_iter()
                .map(str::to_owned)
                .collect();
        }
    }

    /// Notes about the configuration in force that are not diagnostics of the file.
    fn notes(&self) -> Vec<String> {
        crate::shortcuts::shadowed_fixed(&self.live.config().keybindings)
    }

    /// The options of a window with `profile` (`None` = the command line's / the default
    /// profile). See [`effective_options`] for `inherit_command`.
    ///
    /// # Errors
    /// No such profile (the message lists the defined ones).
    pub(crate) fn options_for(
        &self,
        profile: Option<&str>,
        inherit_command: bool,
    ) -> Result<Options, String> {
        let config = self.live.config();
        let wanted = profile.or(self.cli.profile.as_deref());
        let resolved = config
            .resolve(wanted)
            .map_err(|e| format!("{e}; defined: {}", config.profile_names().join(", ")))?;
        Ok(effective_options(&self.cli, &resolved, inherit_command))
    }

    /// Starts watching the file; `wake` runs on the watcher thread after a reload result was
    /// queued (it posts `UserEvent::ConfigReloaded`).
    pub(crate) fn watch(&mut self, wake: impl Fn() + Send + 'static) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let tx = self.tx.clone();
        match ConfigWatcher::spawn(path, move |result| {
            if tx.send(result).is_ok() {
                wake();
            }
        }) {
            Ok(w) => self.watcher = Some(w),
            Err(e) => tracing::warn!("config: cannot watch the file: {e}"),
        }
    }

    /// The banner of the first load (errors that made the defaults start, or warnings), if any.
    pub(crate) fn banner(&self) -> Option<String> {
        let (diags, notes) = (self.live.banner(), self.notes());
        (!diags.is_empty() || !notes.is_empty()).then(|| banner_text(diags, &notes))
    }

    /// Whether the first load was rejected (the defaults are in force).
    pub(crate) fn banner_is_error(&self) -> bool {
        self.live.banner().iter().any(Diagnostic::is_error)
    }

    /// Applies the reloads queued by the watcher; `None` when there are none.
    pub(crate) fn poll(&mut self) -> Option<Reloaded> {
        let results: Vec<LoadResult> = self.rx.try_iter().collect();
        if results.is_empty() {
            return None;
        }
        let mut out: Option<Reloaded> = None;
        for result in results {
            let r = self.apply(result);
            out = Some(Reloaded {
                changed: r.changed || out.as_ref().is_some_and(|o| o.changed),
                ..r
            });
        }
        out
    }

    /// Applies one reload result: a good one replaces the configuration, a rejected one keeps
    /// the last good configuration.
    pub(crate) fn apply(&mut self, result: LoadResult) -> Reloaded {
        let rejected = result.is_err();
        let changed = self.live.apply(result);
        self.publish_profiles();
        let notes = self.notes();
        for note in &notes {
            tracing::warn!("config: {note}");
        }
        Reloaded {
            changed,
            banner: banner_text(self.live.banner(), &notes),
            rejected,
            error: self.live.banner().iter().any(Diagnostic::is_error),
        }
    }

    /// `[hotkey_window]` of the configuration in force (FR-HK-1): the switch, the key, the
    /// height, hide-on-blur and the profile. Live reload replaces it with the file.
    pub(crate) fn hotkey_settings(&self) -> inkterm_config::schema::HotkeyWindow {
        self.live.config().hotkey_window.clone()
    }

    /// The configuration in force (the last good one).
    pub(crate) fn config(&self) -> &Config {
        self.live.config()
    }

    /// The config file in use (`--config`, else the default location).
    pub(crate) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Where the Settings window hands the reload of a file it just wrote (FR-SET-4): the
    /// watcher is told the bytes (so it skips that write's event), the result is queued for
    /// [`ConfigState::poll`] and `wake` posts `UserEvent::ConfigReloaded` at once, without the
    /// watcher's debounce.
    pub(crate) fn reload_sink(
        &self,
        wake: impl Fn() + 'static,
    ) -> inkterm_config::settings::ReloadSink {
        let tx = self.tx.clone();
        let note = self.watcher.as_ref().map(ConfigWatcher::note);
        Box::new(move |result, bytes| {
            if let Some(n) = &note {
                n.written(bytes);
            }
            if tx.send(result).is_ok() {
                wake();
            }
        })
    }

    /// The config keys the command line gave (FR-SET-4: "Overridden on the command line").
    pub(crate) fn command_line_keys(&self) -> std::collections::BTreeSet<String> {
        given_keys(&self.cli)
    }
}

/// The config keys that command-line flags in `cli.given` pin (the flags `effective_options`
/// lets win over the file).
pub(crate) fn given_keys(cli: &Options) -> std::collections::BTreeSet<String> {
    const FLAGS: &[(&str, &str)] = &[
        ("--font", "font.family"),
        ("--font-size", "font.size"),
        ("--font-weight", "font.weight"),
        ("--font-embolden", "font.embolden"),
        ("--cols", "window.columns"),
        ("--rows", "window.rows"),
        ("--hold", "general.on_exit"),
        ("--close", "general.on_exit"),
        ("--desk-margin", "window.desk_margin"),
        ("--theme", "appearance.theme"),
        ("--scheme", "appearance.scheme"),
        ("--follow-system", "appearance.follow_system"),
        ("--plain", "appearance.plain"),
        ("--vignette", "appearance.vignette"),
        ("--ink-style", "ink.style"),
        ("--colors", "colors.mode"),
        ("--cursor-skin", "cursor.skin"),
        ("--lamp", "lamp.enabled"),
        ("--lamp-model", "lamp.model"),
        ("--lamp-gates", "lamp.bottom.gates"),
        ("--lamp-floor", "lamp.bottom.floor"),
        ("--lamp-follow-ms", "lamp.follow_ms"),
        ("--copy-on-select", "selection.copy_on_select"),
        ("--bell-audio", "bell.audio"),
        ("--cursor-blink", "cursor.blink"),
        ("--cursor-blink-timeout", "cursor.blink_timeout_s"),
    ];
    FLAGS
        .iter()
        .filter(|(flag, _)| cli.given.contains(*flag))
        .map(|(_, key)| (*key).to_owned())
        .collect()
}

/// An `f32` of the file as the `f64` its decimal text names (0.42, not 0.41999998...).
fn dec(x: f32) -> f64 {
    x.to_string().parse().unwrap_or_else(|_| f64::from(x))
}

/// `[effects]` as the app's options (the file's numbers are `f32`, the physics works in `f64`).
fn effects_of(e: &schema::Effects) -> crate::cli::Effects {
    crate::cli::Effects {
        enabled: e.enabled,
        sound: e.sound,
        wanderer: e.wanderer,
        result_mark: e.result_mark,
        params: inkterm_render::fall::Params {
            gravity: dec(e.gravity),
            restitution: dec(e.restitution),
            jitter: dec(e.jitter),
            friction: dec(e.friction),
            stagger: dec(e.stagger),
            duration: dec(e.duration),
            fade: dec(e.fade).min(dec(e.duration)),
            max_glyphs: e.max_glyphs as usize,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Parsed, parse};
    use inkterm_config::keys::{Action, Chord};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    fn opts(a: &[&str]) -> Options {
        match parse(args(a)) {
            Ok(Parsed::Run(o)) => *o,
            other => panic!("{other:?}"),
        }
    }

    fn printed(a: &[&str]) -> String {
        match parse(args(a)) {
            Ok(Parsed::Print(t)) => t,
            other => panic!("{other:?}"),
        }
    }

    /// Removed on drop, also on panic.
    struct TempDir(tempfile::TempDir);

    impl TempDir {
        fn new(name: &str) -> Self {
            let guard = tempfile::Builder::new()
                .prefix(&format!("ik-cfg-{name}-"))
                .tempdir()
                .unwrap();
            Self(guard)
        }

        fn file(&self, text: &str) -> PathBuf {
            let p = self.0.path().join("inkterm.toml");
            std::fs::write(&p, text).unwrap();
            p
        }
    }

    fn with_config(a: &[&str], path: &Path) -> Options {
        let mut all = vec!["--config", path.to_str().unwrap()];
        all.extend_from_slice(a);
        opts(&all)
    }

    #[test]
    fn images_section_reaches_the_terminal_config() {
        let dir = TempDir::new("images");
        let file = dir.file(
            "[images]\nenabled = false\nkitty_file_transfer = true\nmax_pixels = 4096\n\
             max_dimension = 100\nmemory_limit_mb = 2\nsixel_color_registers = 64\n",
        );
        let (_, o) = ConfigState::load(&with_config(&[], &file)).unwrap();
        let img = o.images;
        assert!(!img.enabled);
        assert!(img.limits.kitty_file_transfer);
        assert_eq!(img.limits.max_pixels, 4096);
        assert_eq!(img.limits.max_dimension, 100);
        assert_eq!(img.limits.memory_limit, 2 << 20);
        assert_eq!(img.limits.sixel_color_registers, 64);
        // The default file gives the default limits.
        let (_, d) = ConfigState::load(&with_config(&[], &dir.file(""))).unwrap();
        assert_eq!(d.images, inkterm_term::ImageConfig::default());
    }

    #[test]
    fn sound_pack_reaches_the_options() {
        use inkterm_audio::Pack;
        let dir = TempDir::new("pack");
        let (_, d) = ConfigState::load(&with_config(&[], &dir.file(""))).unwrap();
        assert_eq!(d.sound_pack, Pack::Mechanical, "D178");
        let file = dir.file("[sound]\npack = \"typewriter\"\n");
        let (_, o) = ConfigState::load(&with_config(&[], &file)).unwrap();
        assert_eq!(o.sound_pack, Pack::Typewriter);
        assert_eq!(crate::sound::SoundConfig::of(&o).pack, Pack::Typewriter);
    }

    #[test]
    fn paper_colour_reaches_the_look_for_both_themes() {
        use inkterm_render::model::color::hex;
        // Exact comparison of the stored floats (the value is set, not computed).
        let bits = |c: [f32; 3]| c.map(f32::to_bits);
        let dir = TempDir::new("paper");
        let file = dir.file("[paper]\ncolor = \"#102030\"\n");
        let (_, o) = ConfigState::load(&with_config(&[], &file)).unwrap();
        assert_eq!(o.tuning.paper_colour, Some(0x10_20_30));
        for theme in [ThemeKind::Lamp, ThemeKind::Daylight] {
            let mut look = Look::preset(o.preset);
            look.theme = theme;
            o.tuning.apply_look(&mut look, &Look::preset(o.preset));
            assert_eq!(
                bits(look.effective().theme.paper),
                bits(hex(0x10_20_30)),
                "{theme:?}"
            );
        }
        // Without the key the theme's own paper stays.
        let (_, d) = ConfigState::load(&with_config(&[], &dir.file(""))).unwrap();
        assert_eq!(d.tuning.paper_colour, None);
        for (theme, paper) in [
            (ThemeKind::Lamp, 0xEA_DB_D0),
            (ThemeKind::Daylight, 0xEF_E6_D6),
        ] {
            let mut look = Look::preset(d.preset);
            look.theme = theme;
            d.tuning.apply_look(&mut look, &Look::preset(d.preset));
            assert_eq!(
                bits(look.effective().theme.paper),
                bits(hex(paper)),
                "{theme:?}"
            );
        }
    }

    #[test]
    fn scheme_and_night_paper_reach_the_look_per_scheme() {
        use inkterm_render::model::color::hex;
        use inkterm_render::model::look::Scheme;
        let bits = |c: [f32; 3]| c.map(f32::to_bits);
        let dir = TempDir::new("night");
        let file = dir.file(
            "[appearance]\nscheme = \"night\"\n[paper]\ncolor = \"#102030\"\n\
             night_color = \"#445566\"\n",
        );
        let (_, o) = ConfigState::load(&with_config(&[], &file)).unwrap();
        assert_eq!(o.tuning.scheme, Scheme::Night);
        assert_eq!(o.tuning.night_paper, Some(0x44_55_66));
        let mut look = Look::preset(o.preset);
        look.theme = ThemeKind::Lamp;
        o.tuning.apply_look(&mut look, &Look::preset(o.preset));
        let eff = look.effective();
        assert!(eff.night, "lamp + night");
        assert_eq!(bits(eff.night_paper), bits(hex(0x44_55_66)));
        // paper.color never reaches the night scheme (D302).
        assert_ne!(bits(eff.theme.paper), bits(hex(0x10_20_30)));
        // Daylight ignores the scheme (D313): paper.color is its paper.
        look.theme = ThemeKind::Daylight;
        let eff = look.effective();
        assert!(!eff.night, "daylight ignores the scheme");
        assert_eq!(bits(eff.theme.paper), bits(hex(0x10_20_30)));
        // The scheme switch on reload: a paper tuning turns the night off again.
        let (_, p) = ConfigState::load(&with_config(
            &[],
            &dir.file("[paper]\ncolor = \"#102030\"\n"),
        ))
        .unwrap();
        look.theme = ThemeKind::Lamp;
        o.tuning.apply_look(&mut look, &Look::preset(o.preset));
        assert!(look.effective().night);
        p.tuning.apply_look(&mut look, &Look::preset(p.preset));
        assert!(!look.effective().night, "scheme switched back to paper");
        // Without the keys the defaults hold: paper scheme, no night paper override.
        let (_, d) = ConfigState::load(&with_config(&[], &dir.file(""))).unwrap();
        assert_eq!(d.tuning.scheme, Scheme::Paper);
        assert_eq!(d.tuning.night_paper, None);
    }

    #[test]
    fn scheme_flag_overrides_the_file_and_is_a_command_line_key() {
        use inkterm_render::model::look::Scheme;
        let dir = TempDir::new("scheme-flag");
        let file = dir.file("[appearance]\nscheme = \"paper\"\n");
        let (_, o) = ConfigState::load(&with_config(&["--scheme", "night"], &file)).unwrap();
        assert_eq!(
            o.tuning.scheme,
            Scheme::Night,
            "--scheme wins over the file"
        );
        assert!(given_keys(&o).contains("appearance.scheme"));
        let night = dir.file("[appearance]\nscheme = \"night\"\n");
        let (_, p) = ConfigState::load(&with_config(&["--scheme", "paper"], &night)).unwrap();
        assert_eq!(p.tuning.scheme, Scheme::Paper);
        // Without the flag the file decides and the key is not pinned.
        let (_, f) = ConfigState::load(&with_config(&[], &night)).unwrap();
        assert_eq!(f.tuning.scheme, Scheme::Night);
        assert!(!given_keys(&f).contains("appearance.scheme"));
    }

    #[test]
    fn t_cfg_print_default_config_round_trips() {
        let text = printed(&["--print-default-config"]);
        let loaded = inkterm_config::parse(&text, None).unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.config, Config::default());
        assert_eq!(text, inkterm_config::default_config_toml());
    }

    #[test]
    fn t_cfg_list_actions_matches_menu_actions() {
        let text = printed(&["--list-actions"]);
        let listed: Vec<Action> = text
            .lines()
            .filter_map(|l| l.split_whitespace().next())
            .filter_map(Action::parse)
            .collect();
        // Every action of the menu's list (`menu::Action` is `keys::Action`) is listed once,
        // in the order of SPEC 6.
        assert_eq!(listed, Action::ALL);
        assert!(text.contains("none"), "the unbind entry is listed");
    }

    #[test]
    fn t_cfg_profile_flag_selects_profile() {
        let dir = TempDir::new("profile");
        let file = dir.file(
            "[font]\nsize = 14\n\n[profiles.big]\ncommand = [\"/bin/zsh\", \"-l\"]\n\
             [profiles.big.font]\nsize = 22\n",
        );
        assert_eq!(opts(&["--profile", "big"]).profile.as_deref(), Some("big"));
        let (_, base) = ConfigState::load(&with_config(&[], &file)).unwrap();
        assert!((base.font_size - 14.0).abs() < f32::EPSILON);
        let (_, big) = ConfigState::load(&with_config(&["--profile", "big"], &file)).unwrap();
        assert!((big.font_size - 22.0).abs() < f32::EPSILON);
        assert_eq!(big.command, Some(vec!["/bin/zsh".into(), "-l".into()]));
        // `-e` wins over the profile's command, `--font-size` over its font.
        let (_, cli) = ConfigState::load(&with_config(
            &["--profile", "big", "--font-size", "9", "-e", "vim"],
            &file,
        ))
        .unwrap();
        assert!((cli.font_size - 9.0).abs() < f32::EPSILON);
        assert_eq!(cli.command, Some(vec!["vim".into()]));
    }

    #[test]
    fn t_cfg_unknown_profile_errors() {
        let dir = TempDir::new("unknown");
        let file = dir.file("[profiles.work]\ncwd = \"~/w\"\n");
        let err = ConfigState::load(&with_config(&["--profile", "nope"], &file))
            .err()
            .unwrap();
        assert!(err.contains("no profile named \"nope\""), "{err}");
        assert!(err.contains("work"), "lists the defined profiles: {err}");
        // A missing `--config` file is an error too, a missing default file is not.
        let missing = dir.0.path().join("absent.toml");
        assert!(ConfigState::load(&with_config(&[], &missing)).is_err());
    }

    #[test]
    fn t_cfg_oversize_file_rejected() {
        let dir = TempDir::new("oversize");
        let mut text = String::from("[font]\nsize = 30\n");
        text.push_str(&"# padding\n".repeat(110_000));
        assert!(text.len() > 1_048_576);
        let file = dir.file(&text);
        // The app starts with the defaults and a banner naming the cap; nothing panics.
        let (state, o) = ConfigState::load(&with_config(&[], &file)).unwrap();
        assert!(state.banner_is_error());
        assert_eq!(state.config(), &Config::default());
        assert!((o.font_size - 15.0).abs() < f32::EPSILON);
        let banner = state.banner().unwrap();
        assert!(banner.contains("error"), "{banner}");
    }

    #[test]
    fn t_cfg_invalid_keeps_last_good_and_locates_banner() {
        let dir = TempDir::new("invalid");
        let file = dir.file("[font]\nsize = 18\n");
        let (mut state, o) = ConfigState::load(&with_config(&[], &file)).unwrap();
        assert!((o.font_size - 18.0).abs() < f32::EPSILON);
        let bad = "[font]\nsize = 18\n[cursor]\nblink = \"yes\"\n";
        let r = state.apply(inkterm_config::parse(bad, Some(&file)));
        assert!(r.rejected && !r.changed && r.error);
        // The banner locates the error: file, line 4 and a column, then the message.
        let display = file.display().to_string();
        assert!(r.banner.contains(&format!("{display}:4:")), "{}", r.banner);
        assert!(r.banner.contains("error"), "{}", r.banner);
        // The last good configuration is still in force.
        let kept = state.options_for(None, true).unwrap();
        assert!((kept.font_size - 18.0).abs() < f32::EPSILON);
        assert!(kept.cursor_blink);
        // A good reload afterwards applies and clears the errors.
        let r = state.apply(inkterm_config::parse("[font]\nsize = 20\n", Some(&file)));
        assert!(r.changed && !r.rejected && !r.error);
        assert!(r.banner.contains("reloaded"), "{}", r.banner);
    }

    #[test]
    fn t_cfg_reload_applies_without_restart() {
        let dir = TempDir::new("reload");
        let file = dir.file("[font]\nsize = 16\n");
        let (mut state, first) = ConfigState::load(&with_config(&[], &file)).unwrap();
        let woken = Arc::new(Mutex::new(0_u32));
        let w = woken.clone();
        state.watch(move || {
            if let Ok(mut n) = w.lock() {
                *n += 1;
            }
        });
        assert!((first.font_size - 16.0).abs() < f32::EPSILON);
        std::fs::write(&file, "[font]\nsize = 21\n[cursor]\nblink = false\n").unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let reloaded = loop {
            if let Some(r) = state.poll() {
                break r;
            }
            assert!(Instant::now() < deadline, "no reload within 10 s");
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(reloaded.changed && !reloaded.rejected, "{reloaded:?}");
        assert!(*woken.lock().unwrap() >= 1, "the event loop is woken");
        let now = state.options_for(None, true).unwrap();
        assert!((now.font_size - 21.0).abs() < f32::EPSILON);
        assert!(!now.cursor_blink);
    }

    #[test]
    fn t_cfg_carry_and_modifier_reach_the_options_and_reload() {
        let dir = TempDir::new("carry");
        let file = dir.file("[font]\nsize = 16\n");
        let (mut state, first) = ConfigState::load(&with_config(&[], &file)).unwrap();
        assert!(first.carry, "carry is on by default");
        for (text, expect) in [
            ("[lamp]\ncarry = false\n", false),
            ("[lamp]\ncarry_modifier = \"none\"\n", false),
            ("[lamp]\ncarry_modifier = \"option\"\n", true),
            ("[font]\nsize = 16\n", true),
        ] {
            state.apply(inkterm_config::parse(text, Some(&file)));
            let o = state.options_for(None, true).unwrap();
            assert_eq!(o.carry, expect, "{text}");
        }
    }

    #[test]
    fn hotkey_window_is_off_by_default_and_follows_a_reload() {
        let dir = TempDir::new("hotkey");
        let file = dir.file("[font]\nsize = 16\n");
        let (mut state, _) = ConfigState::load(&with_config(&[], &file)).unwrap();
        let h = state.hotkey_settings();
        assert!(!h.enabled, "FR-HK-1: disabled by default");
        assert_eq!(h.key.to_string(), "ctrl+grave");
        assert!((h.height - 0.45).abs() < f32::EPSILON && h.hide_on_blur);
        state.apply(inkterm_config::parse(
            "[hotkey_window]\nenabled = true\nkey = \"cmd+shift+space\"\nheight = 0.6\nhide_on_blur = false\n",
            Some(&file),
        ));
        let h = state.hotkey_settings();
        assert!(h.enabled && !h.hide_on_blur);
        assert_eq!(h.key.to_string(), "cmd+shift+space");
        assert!((h.height - 0.6).abs() < f32::EPSILON);
    }

    #[test]
    fn command_line_flags_win_over_the_file() {
        let dir = TempDir::new("flags");
        let file = dir.file(
            "[font]\nsize = 18\n[cursor]\nblink = false\n[lamp.bottom]\nhalf_angle = 60\n\
             [keybindings]\n\"cmd+j\" = \"toggle_lamp\"\n\"cmd+l\" = \"none\"\n",
        );
        let o = with_config(&["--font-size", "12", "--lamp-half-angle", "50"], &file);
        let (mut state, eff) = ConfigState::load(&o).unwrap();
        assert!((eff.font_size - 12.0).abs() < f32::EPSILON, "flag wins");
        assert!(!eff.cursor_blink, "no flag: the file's value");
        // The file's half angle comes first, the flag's after it (it wins when applied).
        assert_eq!(
            eff.lamp_set,
            vec![
                ("bottom.half_angle".to_owned(), 60.0),
                ("bottom.half_angle".to_owned(), 50.0)
            ]
        );
        // After a reload the flag still wins.
        let text = "[font]\nsize = 30\n";
        state.apply(inkterm_config::parse(text, Some(&file)));
        let eff = state.options_for(None, true).unwrap();
        assert!((eff.font_size - 12.0).abs() < f32::EPSILON);
        assert!(
            eff.cursor_blink,
            "the file's value went back to the default"
        );
        assert!(eff.keybindings.is_empty());
    }

    #[test]
    fn set_live_reload_once_through_the_sink_and_command_line_flags_still_win() {
        use inkterm_config::schema::Val;
        use inkterm_config::store::{self, Change, Policy};
        use std::os::unix::fs::MetadataExt as _;
        let dir = TempDir::new("sink");
        let file = dir.file("[font]\nsize = 18\n[cursor]\nblink = true\n");
        let o = with_config(
            &[
                "--font-size",
                "12",
                "--cursor-blink",
                "off",
                "--theme",
                "daylight",
            ],
            &file,
        );
        let (mut state, _) = ConfigState::load(&o).unwrap();
        // The keys the command line pins are named for the Settings notes.
        let given: Vec<String> = state.command_line_keys().into_iter().collect();
        assert_eq!(given, ["appearance.theme", "cursor.blink", "font.size"]);
        // The window's write: the file is replaced, loaded once and handed to the sink, which
        // queues it for the event loop and wakes it at once (no watcher, no debounce).
        let woken = Arc::new(Mutex::new(0_u32));
        let w = woken.clone();
        let sink = state.reload_sink(move || *w.lock().unwrap() += 1);
        let mut sink = sink;
        let policy = Policy {
            uid: std::fs::metadata(dir.0.path()).unwrap().uid(),
        };
        let saved = store::save(
            &file,
            &Change::set("font.size", Val::Float(25.0)),
            None,
            policy,
            &mut store::Real,
        )
        .unwrap();
        sink(inkterm_config::load_file(&file), saved.new.as_bytes());
        assert_eq!(*woken.lock().unwrap(), 1, "one ConfigReloaded per write");
        let reloaded = state.poll().expect("the write is queued");
        assert!(reloaded.changed && !reloaded.rejected, "{reloaded:?}");
        assert!(state.poll().is_none(), "exactly one reload");
        // The file value changed; the flag still wins in the options.
        assert!((state.config().font.size - 25.0).abs() < f32::EPSILON);
        let eff = state.options_for(None, true).unwrap();
        assert!(
            (eff.font_size - 12.0).abs() < f32::EPSILON,
            "flag wins after the reload"
        );
    }

    #[test]
    fn keybindings_and_defaults_reach_the_options() {
        let dir = TempDir::new("keys");
        let file = dir.file("[keybindings]\n\"cmd+j\" = \"toggle_lamp\"\n\"cmd+l\" = \"none\"\n");
        let (_, o) = ConfigState::load(&with_config(&[], &file)).unwrap();
        let j = Chord::parse("cmd+j").unwrap();
        assert!(o.keybindings.contains_key(&j));
    }

    #[test]
    fn the_default_file_leaves_the_options_at_their_defaults() {
        let dir = TempDir::new("defaults");
        let file = dir.file(&inkterm_config::default_config_toml());
        let cli = with_config(&[], &file);
        let (_, o) = ConfigState::load(&cli).unwrap();
        // Same as the command line alone: the file's defaults equal the built-in ones.
        assert_eq!(o, cli);
    }

    #[test]
    fn t_cfg_input_colour_and_paste_keys_reach_the_options() {
        let dir = TempDir::new("m4keys");
        let palette: Vec<String> = (0..16)
            .map(|i| format!("\"#{i:02x}{i:02x}{i:02x}\""))
            .collect();
        let text = format!(
            "[input]\noption_as_meta = \"both\"\n[font]\nbold_is_bright = true\n\
             [colors]\nforeground = \"#112233\"\npalette = [{}]\n\
             [paste]\nconfirm_multiline = false\nconfirm_control_chars = false\n",
            palette.join(", ")
        );
        let file = dir.file("");
        let (mut state, base) = ConfigState::load(&with_config(&[], &file)).unwrap();
        assert_eq!(base.option_as_meta, inkterm_input::OptionAsMeta::Left);
        assert_eq!(base.color_policy, ColorPolicy::default());
        assert_eq!(base.paste_confirm, Confirm::default());
        // A reload applies them without a restart.
        let r = state.apply(inkterm_config::parse(&text, Some(&file)));
        assert!(r.changed && !r.rejected, "{}", r.banner);
        let now = state.options_for(None, true).unwrap();
        assert_eq!(now.option_as_meta, inkterm_input::OptionAsMeta::Both);
        assert!(now.color_policy.bold_is_bright);
        assert_eq!(now.color_policy.foreground, Some(0x11_22_33));
        assert_eq!(now.color_policy.palette.map(|p| p[5]), Some(0x05_05_05));
        assert!(!now.paste_confirm.multiline && !now.paste_confirm.control_chars);
        // And back: the defaults return when the keys are removed.
        state.apply(inkterm_config::parse("", Some(&file)));
        let back = state.options_for(None, true).unwrap();
        assert_eq!(back.option_as_meta, base.option_as_meta);
        assert_eq!(back.color_policy, base.color_policy);
    }

    #[test]
    fn theme_flag_pins_the_theme_unless_follow_system_is_given() {
        let dir = TempDir::new("follow");
        let file = dir.file("[appearance]\nfollow_system = true\n");
        let (_, file_only) = ConfigState::load(&with_config(&[], &file)).unwrap();
        assert!(file_only.follow_system);
        let (_, pinned) = ConfigState::load(&with_config(&["--theme", "daylight"], &file)).unwrap();
        assert!(!pinned.follow_system, "--theme pins the theme");
        let (_, both) = ConfigState::load(&with_config(
            &["--theme", "daylight", "--follow-system"],
            &file,
        ))
        .unwrap();
        assert!(both.follow_system);
    }

    #[test]
    fn a_binding_on_a_fixed_chord_is_reported_and_wins() {
        let dir = TempDir::new("fixed");
        let file = dir.file("[keybindings]\n\"cmd+opt+r\" = \"find\"\n");
        let (state, _) = ConfigState::load(&with_config(&[], &file)).unwrap();
        let banner = state.banner().unwrap();
        assert!(
            banner.contains("cmd+opt+r replaces the fixed shortcut"),
            "{banner}"
        );
        // `--list-actions` documents the fixed chords.
        let list = printed(&["--list-actions"]);
        assert!(list.contains("Fixed shortcuts"), "{list}");
        assert!(list.contains("cmd+opt+shift+m"), "{list}");
    }

    #[test]
    fn profile_check_refuses_unknown_names_and_notes_merge_into_one_banner() {
        let names: ProfileNames = Arc::new(Mutex::new(vec!["default".into(), "work".into()]));
        assert!(check_profile(&names, None).is_ok());
        assert!(check_profile(&names, Some("work")).is_ok());
        let err = check_profile(&names, Some("nope")).unwrap_err();
        assert!(err.contains("nope") && err.contains("work"), "{err}");
        let merged = with_notes(
            " config reloaded ",
            &["font family changes apply after a restart".into()],
        );
        assert_eq!(
            merged,
            " config reloaded; font family changes apply after a restart "
        );
        assert_eq!(with_notes(" config reloaded ", &[]), " config reloaded ");
    }

    #[test]
    fn a_poisoned_profile_list_lets_nothing_through() {
        let names: ProfileNames = Arc::new(Mutex::new(vec!["default".into()]));
        let n = names.clone();
        let _ = std::thread::spawn(move || {
            let _guard = n.lock().unwrap();
            panic!("poison");
        })
        .join();
        assert!(check_profile(&names, Some("default")).is_err());
        assert!(check_profile(&names, None).is_ok());
    }
}
