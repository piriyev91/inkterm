//! The model behind the Settings window (FR-SET-3..5): what the file says, what may be edited,
//! and one change from a control to the file and back through the reload. No AppKit: the window
//! (`inkterm-app`) draws [`Settings::row`] and feeds [`Settings::apply`]; the tests drive the
//! same two calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::diag::{Diagnostic, Severity};
use crate::parse::{LoadResult, load_file, load_or_default, out_of_range_message};
use crate::rows::{self, Control, Dep, Row, Slider, Unit};
use crate::schema::{Config, Kind, SidebarDetail, SidebarMode, Theme, Val};
use crate::store::{self, Change, Hooks, Policy, Refusal, SaveError, Saved};

/// Whether the window may write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    /// Everything is editable.
    Open,
    /// The file must not be replaced: all controls off, banner with the reason.
    Refused(Refusal),
    /// The text is not TOML: nothing is written; the diagnostic is shown in every section.
    Syntax(Vec<Diagnostic>),
    /// Valid TOML with bad values: only the bad keys (`section.key`) are editable.
    Schema {
        /// The diagnostics, each under its row.
        diags: Vec<Diagnostic>,
        /// The keys the errors name.
        bad: BTreeSet<String>,
    },
}

/// What the window knows of the file at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The file's text; `None` while there is no file.
    pub text: Option<String>,
    /// What the rows show: the file's values, or the last good configuration while the file has
    /// schema errors.
    pub config: Config,
    /// Warnings of the load (clamped values), each under its row.
    pub warnings: Vec<Diagnostic>,
    /// Whether the window may write.
    pub access: Access,
    /// Keys overridden in a profile: `section.key` -> the profile that sets it last.
    pub profile_overrides: BTreeMap<String, String>,
}

/// The key a diagnostic names: errors and warnings start with the key in backticks.
#[must_use]
pub fn key_of(d: &Diagnostic) -> Option<String> {
    let rest = d.message.strip_prefix('`')?;
    let (key, _) = rest.split_once('`')?;
    Some(key.to_owned())
}

fn is_toml(text: &str) -> bool {
    toml_edit::Document::parse(text).is_ok()
}

/// Reads the file anew. `last_good` is what the app has in force (shown under schema errors).
#[must_use]
pub fn read_snapshot(path: &Path, policy: Policy, last_good: &Config) -> Snapshot {
    let target = store::resolve(path);
    let text = std::fs::read(&target)
        .ok()
        .and_then(|b| String::from_utf8(b).ok());
    let loaded = load_or_default(path);
    let refusal = store::probe(path, policy).err();
    let (config, warnings, access) = match loaded {
        Ok(l) => (l.config, l.warnings, Access::Open),
        Err(diags) => {
            let syntax = text.as_deref().is_some_and(|t| !is_toml(t));
            let bad: BTreeSet<String> = diags
                .iter()
                .filter(|d| d.is_error())
                .filter_map(key_of)
                .collect();
            let access = if syntax || bad.is_empty() {
                Access::Syntax(diags)
            } else {
                Access::Schema { diags, bad }
            };
            (last_good.clone(), Vec::new(), access)
        }
    };
    let access = match refusal {
        Some(r) => Access::Refused(r),
        None => access,
    };
    let profile_overrides = overrides_of(&config);
    Snapshot {
        text,
        config,
        warnings,
        access,
        profile_overrides,
    }
}

/// Keys overridden by `[profiles.default]` and by the profile `general.default_profile` names,
/// the later one winning (FR-SET-3, D159).
fn overrides_of(config: &Config) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let named = &config.general.default_profile;
    let mut names = vec!["default"];
    if named != "default" {
        names.push(named);
    }
    for name in names {
        if let Some(p) = config.profiles.get(name) {
            for o in &p.overrides {
                out.insert(o.field.path(), name.to_owned());
            }
        }
    }
    out
}

/// Facts the app supplies about effective values (FR-SET-4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notes {
    /// Config keys given on the command line.
    pub command_line: BTreeSet<String>,
    /// Config keys changed at run time in the key terminal window (Cmd+L and the lamp steps).
    pub changed_here: BTreeSet<String>,
    /// macOS Increase Contrast is on.
    pub increase_contrast: bool,
}

/// The small note under a row when the effective value differs from the file's, if any.
#[must_use]
pub fn effective_note(path: &str, notes: &Notes) -> Option<&'static str> {
    if notes.command_line.contains(path) {
        Some("Overridden on the command line")
    } else if notes.changed_here.contains(path) {
        Some("Changed in this window (Cmd+L)")
    } else if notes.increase_contrast
        && matches!(path, "ink.style" | "appearance.vignette" | "lamp.ambient")
    {
        Some("Increase Contrast is on")
    } else {
        None
    }
}

/// The value an optional key shows while the file does not set it (the theme default).
#[must_use]
pub fn theme_default(path: &str, config: &Config) -> Val {
    let lamp = config.appearance.theme == Theme::Lamp;
    match path {
        "appearance.vignette" => Val::Float(if lamp { 0.55 } else { 0.15 }),
        "lamp.enabled" => Val::Bool(lamp),
        "paper.color" | "colors.background" => {
            Val::Str(if lamp { "#EADBD0" } else { "#EFE6D6" }.to_owned())
        }
        "paper.night_color" => Val::Str("#3A3A3A".to_owned()),
        "colors.foreground" | "colors.cursor" => Val::Str("#1A1210".to_owned()),
        "colors.selection" => Val::Str("#E8B45A".to_owned()),
        // Derived from `lamp.bottom.gates` at run time; 0 is the mock's floor.
        "lamp.bottom.floor" => Val::Float(0.0),
        _ => Val::None,
    }
}

/// The value a row shows and whether the file sets it (an unset optional key shows its theme
/// default).
#[must_use]
pub fn shown_value(row: &Row, config: &Config) -> (Val, bool) {
    let key = row.active(config).key;
    let Some(field) = rows::field_at(key) else {
        return (Val::None, false);
    };
    match (field.get)(config) {
        Val::None => (theme_default(key, config), false),
        v => (v, true),
    }
}

/// A slider value rounded to its step and written as the key's type: integers for integer
/// kinds, the shortest decimal for floats.
#[must_use]
pub fn stepped(slider: &Slider, kind: Kind, raw: f64) -> Val {
    let (min, step) = (f64::from(slider.min), f64::from(slider.step));
    let n = ((raw - min) / step).round();
    let mut x = min + n * step;
    // Drop the binary noise of the multiplication: keep as many decimals as the step has.
    let decimals = decimals_of(slider.step);
    let p = 10f64.powi(decimals);
    x = (x * p).round() / p;
    x = x.clamp(f64::from(slider.min), f64::from(slider.max));
    match kind {
        Kind::Int { .. } => Val::Int(x.round() as i64),
        _ => Val::Float(x as f32),
    }
}

fn decimals_of(step: f32) -> i32 {
    let text = step.to_string();
    text.split_once('.')
        .map_or(0, |(_, frac)| i32::try_from(frac.len()).unwrap_or(0))
}

/// What typing in a number field gives.
#[derive(Debug, Clone, PartialEq)]
pub enum Typed {
    /// The value to write, after clamping to the schema range, with the warning to show.
    Value(Val, Option<String>),
    /// Not a number: nothing is written and the field returns to the last good value.
    Invalid,
}

/// Parses a number typed in the value field of `row` (shown units: `50` or `50%` is `0.5` for a
/// percent row) and clamps it to the schema range as the file loader does (SPEC 7).
#[must_use]
pub fn typed_number(row: &Row, text: &str) -> Typed {
    let Some(field) = row.field() else {
        return Typed::Invalid;
    };
    let unit = match row.control {
        Control::Slider(s) => s.unit,
        _ => Unit::Plain,
    };
    let t = text.trim();
    let t = t.strip_suffix(unit.suffix().trim()).unwrap_or(t).trim();
    let Some(shown) = t.parse::<f64>().ok().filter(|x| x.is_finite()) else {
        return Typed::Invalid;
    };
    let raw = shown / unit.scale();
    match field.kind {
        Kind::Int { min, max } => {
            let n = raw.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64;
            let clamped = n.clamp(min, max);
            let warning = (clamped != n).then(|| {
                out_of_range_message(
                    row.key,
                    &n.to_string(),
                    &min.to_string(),
                    &max.to_string(),
                    &clamped.to_string(),
                )
            });
            Typed::Value(Val::Int(clamped), warning)
        }
        Kind::Float { min, max } => {
            let x = raw as f32;
            let clamped = x.clamp(min, max);
            #[allow(clippy::float_cmp, reason = "clamp returns its argument when in range")]
            let warning = (clamped != x).then(|| {
                out_of_range_message(
                    row.key,
                    &x.to_string(),
                    &min.to_string(),
                    &max.to_string(),
                    &clamped.to_string(),
                )
            });
            Typed::Value(Val::Float(clamped), warning)
        }
        _ => Typed::Invalid,
    }
}

/// `links.schemes` typed as a comma-separated list; each item must be a URI scheme
/// (`ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )`). Items are lowercased.
///
/// # Errors
/// The message to show for the first bad item.
pub fn validate_schemes(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for item in text.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        let mut chars = item.chars();
        let ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if !ok {
            return Err(format!(
                "{item:?} is not a URI scheme (letters, digits, + - .)"
            ));
        }
        out.push(item.to_ascii_lowercase());
    }
    Ok(out)
}

/// `selection.word_separators`: any string without control characters.
///
/// # Errors
/// The message to show.
pub fn validate_separators(text: &str) -> Result<String, String> {
    if text.chars().any(char::is_control) {
        Err("Word separators cannot contain control characters".to_owned())
    } else {
        Ok(text.to_owned())
    }
}

/// `#RRGGBB` of sRGB components in `0..=1` (values outside are clamped).
#[must_use]
pub fn hex_srgb(r: f64, g: f64, b: f64) -> String {
    let byte = |c: f64| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", byte(r), byte(g), byte(b))
}

/// Whether `row` is enabled for `config` (its dependencies are on).
#[must_use]
pub fn row_enabled(row: &Row, config: &Config) -> bool {
    row.deps.iter().all(|d| match d {
        Dep::LampTheme => config.appearance.theme == Theme::Lamp,
        Dep::Lamp => config
            .lamp
            .enabled
            .unwrap_or(config.appearance.theme == Theme::Lamp),
        Dep::Fan => config.lamp.model == crate::schema::LampModel::Fan,
        Dep::Bottom => config.lamp.model == crate::schema::LampModel::Bottom,
        Dep::NotPlain => !config.appearance.plain,
        Dep::NotNight => !config.appearance.scheme.is_dark(),
        Dep::OwnColours => {
            config.appearance.theme != Theme::Lamp || !config.appearance.scheme.is_ready()
        }
        Dep::Picture => {
            config.appearance.theme == Theme::Lamp
                && config.appearance.scheme.has_picture()
                && !config.appearance.plain
        }
        Dep::ManualTheme => !config.appearance.follow_system,
        Dep::SidebarShown => config.sidebar.mode != SidebarMode::Never,
        Dep::SidebarStandard => config.sidebar.detail == SidebarDetail::Standard,
        Dep::Key(k) => rows::row_for(k)
            .and_then(Row::field)
            .is_some_and(|f| (f.get)(config) == Val::Bool(true)),
    })
}

/// Everything the window draws for one row.
#[derive(Debug, Clone, PartialEq)]
pub struct RowView {
    /// The key the row reads and writes now (the active scheme's key, D303).
    pub key: &'static str,
    /// The label now ("Paper colour" or "Night paper").
    pub label: &'static str,
    /// The hint now.
    pub hint: &'static str,
    /// The value (the theme default for an unset optional key).
    pub value: Val,
    /// The file sets the key (the Default button is live).
    pub is_set: bool,
    /// Dimmed: a switch it depends on is off.
    pub dimmed: bool,
    /// Controls off: the window cannot write this key now.
    pub locked: bool,
    /// Read-only because a profile overrides it: "Set in [profiles.<name>]".
    pub profile: Option<String>,
    /// Error diagnostic of this key (schema error, case b).
    pub error: Option<String>,
    /// Warning of this key (clamped value) or the last write's message.
    pub warning: Option<String>,
}

/// The banner at the top of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Banner {
    /// A reason the window cannot write ([`Access::Refused`]) with Open config file.
    Refused(String),
    /// A TOML syntax error: the diagnostic (file, line, message), Open config file.
    Syntax(String),
    /// A reload error after a write: the message and a Revert button.
    Error(String),
}

/// What [`Settings::apply`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The file was replaced and reloaded.
    pub written: bool,
    /// An outside edit was kept.
    pub rebased: bool,
    /// The message shown under the row when nothing was written.
    pub error: Option<String>,
}

/// A write the window prepared (P-3). [`WriteJob::run`] does the file work (the edit, the
/// atomic replace, the load) and may run on a worker thread; [`Settings::finish`] applies
/// its result on the main thread.
#[derive(Debug, Clone, PartialEq)]
pub struct WriteJob {
    path: PathBuf,
    policy: Policy,
    change: Change,
    /// The text the window last showed: the base of the rebase check.
    base: Option<String>,
    warning: Option<String>,
}

/// The result of a [`WriteJob`], for [`Settings::finish`].
#[derive(Debug, Clone, PartialEq)]
pub struct WriteDone {
    path: String,
    warning: Option<String>,
    /// The saved file and its load; the error when nothing was written.
    result: Result<(Saved, LoadResult), SaveError>,
}

impl WriteDone {
    /// The config key the write changed.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.path
    }

    /// A write that did not run to its end (the worker panicked): reported as an error under
    /// `key`, nothing reloaded.
    #[must_use]
    pub fn failed(key: String, reason: String) -> Self {
        Self {
            path: key,
            warning: None,
            result: Err(SaveError::Io(reason)),
        }
    }
}

impl WriteJob {
    /// The config key the write changes.
    #[must_use]
    pub fn key(&self) -> String {
        self.change.path()
    }

    /// Runs the write with the real file system.
    #[must_use]
    pub fn run(self) -> WriteDone {
        self.run_with(&mut store::Real)
    }

    /// Runs the write with `hooks` (tests): the edit, the atomic replace and the load of the
    /// new file. Blocking file I/O, not for the main thread.
    #[must_use]
    pub fn run_with(self, hooks: &mut dyn Hooks) -> WriteDone {
        let path = self.change.path();
        let result = store::save(
            &self.path,
            &self.change,
            self.base.as_deref(),
            self.policy,
            hooks,
        )
        .map(|saved| {
            let loaded = load_file(&self.path);
            (saved, loaded)
        });
        WriteDone {
            path,
            warning: self.warning,
            result,
        }
    }
}

/// Gets the reload to the app: the load result of the file just written and its bytes. The app
/// tells the watcher ([`crate::WatchNote::written`]), queues the result and wakes the event
/// loop with `UserEvent::ConfigReloaded`.
pub type ReloadSink = Box<dyn FnMut(LoadResult, &[u8])>;

/// The Settings model.
pub struct Settings {
    path: PathBuf,
    policy: Policy,
    snap: Snapshot,
    last_good: Config,
    reload: ReloadSink,
    hooks: Box<dyn Hooks>,
    /// The text the last write replaced, for Revert.
    undo: Option<(String, String)>,
    /// Per-key message of the last write or typed value.
    messages: BTreeMap<String, String>,
    banner: Option<Banner>,
    /// Calls of `load_file` made by writes (a write loads once).
    loads: u32,
    /// A write went out and its echo from the watcher is not seen yet (P-1: an own write does
    /// not redraw the window).
    echo: bool,
    /// A write rebased onto an outside edit that changed the configuration: the next refresh
    /// redraws even when it is the echo of that write.
    redraw: bool,
}

/// What [`Settings::refresh`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    /// The echo of the window's own write: nothing to redraw.
    OwnWrite,
    /// The file and the configuration in force are as the window shows them.
    Unchanged,
    /// The file, or the configuration in force, differs from what the window shows.
    Changed,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("path", &self.path)
            .field("loads", &self.loads)
            .finish_non_exhaustive()
    }
}

impl Settings {
    /// Reads `path` and starts with what it says.
    #[must_use]
    pub fn new(path: PathBuf, policy: Policy, last_good: Config, reload: ReloadSink) -> Self {
        let snap = read_snapshot(&path, policy, &last_good);
        let mut s = Self {
            path,
            policy,
            snap,
            last_good,
            reload,
            hooks: Box::new(store::Real),
            undo: None,
            messages: BTreeMap::new(),
            banner: None,
            loads: 0,
            echo: false,
            redraw: false,
        };
        s.banner = s.banner_for_access();
        s
    }

    /// Sets or clears the message under the row of `key` (a hotkey that could not be
    /// registered, FR-SET-4).
    pub fn set_message(&mut self, key: &str, message: Option<String>) {
        match message {
            Some(m) => {
                self.messages.insert(key.to_owned(), m);
            }
            None => {
                self.messages.remove(key);
            }
        }
    }

    /// Replaces the injection points of [`store::save`] (tests).
    pub fn set_hooks(&mut self, hooks: Box<dyn Hooks>) {
        self.hooks = hooks;
    }

    /// The file the window edits (before symlink resolution).
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What the window knows of the file.
    #[must_use]
    pub fn snapshot(&self) -> &Snapshot {
        &self.snap
    }

    /// Whether a row shows a message of a write or a typed value.
    #[must_use]
    pub fn has_messages(&self) -> bool {
        !self.messages.is_empty()
    }

    /// The banner, if any.
    #[must_use]
    pub fn banner(&self) -> Option<&Banner> {
        self.banner.as_ref()
    }

    /// `load_file` calls made by writes since the start.
    #[must_use]
    pub fn loads(&self) -> u32 {
        self.loads
    }

    fn banner_for_access(&self) -> Option<Banner> {
        match &self.snap.access {
            Access::Open | Access::Schema { .. } => None,
            Access::Refused(r) => Some(Banner::Refused(r.to_string())),
            Access::Syntax(diags) => Some(Banner::Syntax(
                diags
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )),
        }
    }

    /// Re-reads the file (an outside edit, or the app's reload). `last_good` is the
    /// configuration in force. Messages of rows stay until the next write.
    pub fn refresh(&mut self, last_good: &Config) -> Refresh {
        self.last_good.clone_from(last_good);
        let fresh = read_snapshot(&self.path, self.policy, &self.last_good);
        if fresh.text == self.snap.text && fresh.access == self.snap.access {
            // Our own write coming back through the watcher, or no change at all.
            let echo = std::mem::take(&mut self.echo);
            let redraw = std::mem::take(&mut self.redraw);
            let same_config = fresh.config == self.snap.config;
            self.snap.config = fresh.config;
            return if !same_config || redraw {
                Refresh::Changed
            } else if echo {
                Refresh::OwnWrite
            } else {
                Refresh::Unchanged
            };
        }
        self.echo = false;
        self.redraw = false;
        self.snap = fresh;
        // An error-after-write banner stays (with its Revert) unless the file now cannot be
        // written at all.
        let keep = matches!(self.banner, Some(Banner::Error(_)))
            && !matches!(self.snap.access, Access::Refused(_) | Access::Syntax(_));
        if !keep {
            self.banner = self.banner_for_access();
        }
        Refresh::Changed
    }

    /// Whether a change of `path` is allowed right now.
    #[must_use]
    pub fn editable(&self, path: &str) -> bool {
        if self.snap.profile_overrides.contains_key(path) {
            return false;
        }
        match &self.snap.access {
            Access::Open => true,
            Access::Schema { bad, .. } => bad.contains(path),
            Access::Refused(_) | Access::Syntax(_) => false,
        }
    }

    /// The key `row` reads and writes now: the active scheme's key for the colour row (D303).
    /// Writes and the Default button of the window act on this key only.
    #[must_use]
    pub fn key_of(&self, row: &Row) -> &'static str {
        row.active(&self.snap.config).key
    }

    /// What to draw for `row`.
    #[must_use]
    pub fn row(&self, row: &Row) -> RowView {
        let (value, is_set) = shown_value(row, &self.snap.config);
        let active = row.active(&self.snap.config);
        let key = active.key;
        let diag_of = |sev: Severity| {
            let diags: &[Diagnostic] = match (&self.snap.access, sev) {
                (Access::Schema { diags, .. }, Severity::Error) => diags,
                (_, Severity::Warning) => &self.snap.warnings,
                _ => &[],
            };
            diags
                .iter()
                .find(|d| d.severity == sev && key_of(d).as_deref() == Some(key))
                .map(|d| d.message.clone())
        };
        let locked = !key.is_empty() && !self.editable(key);
        let dimmed = !row_enabled(row, &self.snap.config);
        // A row the system appearance overrides says so in its hint (D-FIX-10).
        let hint =
            if self.snap.config.appearance.follow_system && row.deps.contains(&Dep::ManualTheme) {
                rows::FOLLOW_SYSTEM_HINT
            } else {
                active.hint
            };
        RowView {
            key,
            label: active.label,
            hint,
            value,
            is_set,
            dimmed,
            locked,
            profile: self.snap.profile_overrides.get(key).cloned(),
            error: diag_of(Severity::Error),
            warning: self
                .messages
                .get(key)
                .cloned()
                .or_else(|| diag_of(Severity::Warning)),
        }
    }

    /// Checks a change and prepares its write (P-3); the file is not touched. `Err` is the
    /// outcome of a change the window may not make now (nothing is written).
    ///
    /// # Errors
    /// A profile override, a locked row or a file that cannot be written.
    pub fn begin(&self, change: &Change, warning: Option<String>) -> Result<WriteJob, Outcome> {
        let path = change.path();
        if self.snap.profile_overrides.contains_key(&path) || !self.editable(&path) {
            return Err(Outcome {
                written: false,
                rebased: false,
                error: Some(String::new()),
            });
        }
        Ok(WriteJob {
            path: self.path.clone(),
            policy: self.policy,
            change: change.clone(),
            base: self.snap.text.clone(),
            warning,
        })
    }

    /// Writes one change at once: [`Self::begin`], [`WriteJob::run_with`] with the model's
    /// hooks, then [`Self::finish`].
    pub fn apply(&mut self, change: &Change, warning: Option<String>) -> Outcome {
        match self.begin(change, warning) {
            Ok(job) => {
                let done = job.run_with(self.hooks.as_mut());
                self.finish(done)
            }
            Err(outcome) => outcome,
        }
    }

    /// Applies the result of a [`WriteJob`] on the main thread: the snapshot, the messages, the
    /// banner, and the reload of the file just written (the watcher skips that write by its
    /// bytes).
    pub fn finish(&mut self, done: WriteDone) -> Outcome {
        let WriteDone {
            path,
            warning,
            result,
        } = done;
        let (saved, result) = match result {
            Ok(pair) => pair,
            Err(e) => {
                self.messages.insert(path.clone(), e.to_string());
                match &e {
                    SaveError::Refused(_) | SaveError::Syntax(_) => {
                        self.snap = read_snapshot(&self.path, self.policy, &self.last_good);
                        self.banner = self.banner_for_access();
                    }
                    _ => {}
                }
                return Outcome {
                    written: false,
                    rebased: false,
                    error: Some(e.to_string()),
                };
            }
        };
        self.loads += 1;
        self.undo = Some((saved.old.clone(), saved.new.clone()));
        match &result {
            Ok(loaded) => {
                self.snap = Snapshot {
                    text: Some(saved.new.clone()),
                    config: loaded.config.clone(),
                    warnings: loaded.warnings.clone(),
                    access: Access::Open,
                    profile_overrides: overrides_of(&loaded.config),
                };
                self.last_good.clone_from(&loaded.config);
                self.banner = None;
            }
            Err(diags) if self.stays_schema(diags) => {
                // Several bad keys, one fixed: the rest keep their rows and diagnostics.
                let bad = diags
                    .iter()
                    .filter(|d| d.is_error())
                    .filter_map(key_of)
                    .collect();
                self.snap.text = Some(saved.new.clone());
                self.snap.access = Access::Schema {
                    diags: diags.clone(),
                    bad,
                };
                self.banner = None;
            }
            Err(diags) => {
                // Should not happen after validation: show it with Revert.
                let text = diags
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n");
                self.banner = Some(Banner::Error(text));
                self.snap.text = Some(saved.new.clone());
            }
        }
        self.messages.clear();
        let existing = match &result {
            Ok(l) => l
                .warnings
                .iter()
                .find(|d| key_of(d).as_deref() == Some(path.as_str()))
                .map(|d| d.message.clone()),
            Err(_) => None,
        };
        if let Some(w) = warning.or(existing) {
            self.messages.insert(path, w);
        }
        // An outside edit kept by the rebase: redraw when it changed what the window shows.
        if saved.rebased {
            let outside = crate::parse::parse(&saved.old, None).ok().map(|l| l.config);
            self.redraw = outside.as_ref() != Some(&self.snap.config);
        }
        self.echo = true;
        (self.reload)(result, saved.new.as_bytes());
        Outcome {
            written: true,
            rebased: saved.rebased,
            error: None,
        }
    }

    /// A rejected reload whose error keys are all among the keys that were already bad (schema
    /// case (b)): the window stays in that case instead of showing the Revert banner.
    fn stays_schema(&self, diags: &[Diagnostic]) -> bool {
        let Access::Schema { bad, .. } = &self.snap.access else {
            return false;
        };
        let now: Vec<String> = diags
            .iter()
            .filter(|d| d.is_error())
            .filter_map(key_of)
            .collect();
        let all_keyed = diags.iter().filter(|d| d.is_error()).count() == now.len();
        all_keyed && !now.is_empty() && now.iter().all(|k| bad.contains(k))
    }

    /// Revert after an error banner: writes back the text the last write replaced.
    pub fn revert(&mut self) -> Outcome {
        let Some((old, written)) = self.undo.take() else {
            return Outcome {
                written: false,
                rebased: false,
                error: Some("Nothing to revert".to_owned()),
            };
        };
        if let Err(e) = store::restore(&self.path, &old, &written, self.policy, self.hooks.as_mut())
        {
            self.undo = Some((old, written));
            return Outcome {
                written: false,
                rebased: false,
                error: Some(e.to_string()),
            };
        }
        self.loads += 1;
        let result = load_file(&self.path);
        if let Ok(l) = &result {
            self.last_good.clone_from(&l.config);
        }
        self.snap = read_snapshot(&self.path, self.policy, &self.last_good);
        self.banner = self.banner_for_access();
        (self.reload)(result, old.as_bytes());
        Outcome {
            written: true,
            rebased: false,
            error: None,
        }
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp, reason = "values parsed from exact literals")]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    use std::rc::Rc;

    type Seen = Vec<(LoadResult, Vec<u8>)>;

    struct Rig {
        /// Removed on drop, also on panic.
        _tmp: tempfile::TempDir,
        file: PathBuf,
        seen: Rc<RefCell<Seen>>,
        s: Settings,
    }

    impl Rig {
        fn new(name: &str, text: Option<&str>) -> Self {
            let tmp = tempfile::Builder::new()
                .prefix(&format!("ik-settings-{name}-"))
                .tempdir()
                .unwrap();
            let dir = tmp.path().to_path_buf();
            let file = dir.join("inkterm.toml");
            if let Some(t) = text {
                std::fs::write(&file, t).unwrap();
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
            }
            let seen = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&seen);
            let uid = std::fs::metadata(&dir).unwrap().uid();
            let s = Settings::new(
                file.clone(),
                Policy { uid },
                Config::default(),
                Box::new(move |r, b| sink.borrow_mut().push((r, b.to_vec()))),
            );
            Self {
                _tmp: tmp,
                file,
                seen,
                s,
            }
        }
    }

    fn row(key: &str) -> &'static Row {
        rows::row_for(key).unwrap()
    }

    #[test]
    fn set_value_format() {
        let slider = |k: &str| match row(k).control {
            Control::Slider(s) => (s, row(k).field().unwrap().kind),
            _ => panic!(),
        };
        // 0.1 steps do not leave binary noise.
        let (s, k) = slider("paper.texture");
        for n in 0..=20 {
            let v = stepped(&s, k, f64::from(n) * 0.1);
            let Val::Float(x) = v else { panic!() };
            let text = edit_text(&Val::Float(x));
            assert!(text.len() <= 4, "{text}");
        }
        assert_eq!(edit_text(&stepped(&s, k, 0.300_000_000_000_000_04)), "0.3");
        assert_eq!(edit_text(&stepped(&s, k, 0.1 + 0.2)), "0.3");
        let (s, k) = slider("lamp.brightness");
        assert_eq!(edit_text(&stepped(&s, k, 0.8)), "0.8");
        assert_eq!(edit_text(&stepped(&s, k, 1.000_000_1)), "1.0");
        // An integer kind is an integer.
        let (s, k) = slider("scroll.multiplier");
        assert_eq!(stepped(&s, k, 7.4), Val::Int(7));
        assert_eq!(edit_text(&stepped(&s, k, 7.4)), "7");
        let (s, k) = slider("scrollback.lines");
        assert_eq!(stepped(&s, k, 12_400.0), Val::Int(12_000));
        // Percent rows store the fraction.
        assert_eq!(
            typed_number(row("sound.volume"), "35%"),
            Typed::Value(Val::Float(0.35), None)
        );
        assert_eq!(edit_text(&Val::Float(0.1)), "0.1");
        assert_eq!(edit_text(&Val::Float(f32::from_bits(0x3dcc_cccd))), "0.1");
        // sRGB hex.
        assert_eq!(hex_srgb(1.0, 0.5, 0.0), "#FF8000");
        assert_eq!(hex_srgb(0.0, 0.0, 0.0), "#000000");
        assert_eq!(hex_srgb(2.0, -1.0, 0.2), "#FF0033");
    }

    fn edit_text(v: &Val) -> String {
        crate::edit::value_text(v).unwrap()
    }

    #[test]
    fn set_validation() {
        let r = row("font.size");
        // Out of range: clamped to the schema range with the loader's own warning text.
        let Typed::Value(v, w) = typed_number(r, "500") else {
            panic!()
        };
        assert_eq!(v, Val::Float(96.0));
        assert_eq!(w.unwrap(), "`font.size` = 500 is outside 4..96; using 96");
        let Typed::Value(v, w) = typed_number(row("scroll.multiplier"), "0") else {
            panic!()
        };
        assert_eq!(v, Val::Int(1));
        assert_eq!(
            w.unwrap(),
            "`scroll.multiplier` = 0 is outside 1..100; using 1"
        );
        // The file loader words it the same way.
        let loaded = crate::parse("[font]\nsize = 500\n", None).unwrap();
        assert_eq!(
            loaded.warnings[0].message,
            "`font.size` = 500 is outside 4..96; using 96"
        );
        // Not a number: nothing to write.
        assert_eq!(typed_number(r, "abc"), Typed::Invalid);
        assert_eq!(typed_number(r, ""), Typed::Invalid);
        assert_eq!(typed_number(r, "NaN"), Typed::Invalid);
        // In range: no warning.
        assert_eq!(
            typed_number(r, "14.5"),
            Typed::Value(Val::Float(14.5), None)
        );
        // Link schemes.
        assert_eq!(
            validate_schemes("https, HTTP ,mailto").unwrap(),
            ["https", "http", "mailto"]
        );
        assert!(validate_schemes("ht tp").is_err());
        assert!(validate_schemes("1http").is_err());
        assert!(validate_schemes("a:b").is_err());
        assert_eq!(validate_schemes("").unwrap(), Vec::<String>::new());
        assert!(validate_separators("a\nb").is_err());
        assert_eq!(validate_separators(" ,;").unwrap(), " ,;");

        // Severity::Error after a write offers Revert, which restores the previous text. A file
        // that parsed before and does not after: simulated by a change the loader rejects.
        let mut rig = Rig::new("revert", Some("[bell]\nvisual = true\n"));
        let out = rig.s.apply(
            &Change::set("lamp.model", Val::Str("sideways".into())),
            None,
        );
        assert!(out.written);
        assert!(matches!(rig.s.banner(), Some(Banner::Error(_))));
        assert!(
            std::fs::read_to_string(&rig.file)
                .unwrap()
                .contains("sideways")
        );
        let back = rig.s.revert();
        assert!(back.written, "{back:?}");
        assert_eq!(
            std::fs::read_to_string(&rig.file).unwrap(),
            "[bell]\nvisual = true\n"
        );
        assert!(rig.s.banner().is_none());
    }

    #[test]
    fn set_profile_override_read_only() {
        let text = "[general]\ndefault_profile = \"work\"\n\
                    [profiles.default]\nfont.size = 15\n\
                    [profiles.work]\nlamp.brightness = 1.2\n";
        // Fall back to the table form the parser understands.
        let text = text.replace("font.size = 15", "").replace(
            "[profiles.default]\n",
            "[profiles.default]\n[profiles.default.font]\nsize = 15\n",
        );
        let text = text.replace(
            "[profiles.work]\nlamp.brightness = 1.2\n",
            "[profiles.work.lamp]\nbrightness = 1.2\n",
        );
        let rig = Rig::new("profiles", Some(&text));
        let s = &rig.s;
        assert_eq!(
            s.snapshot()
                .profile_overrides
                .get("font.size")
                .map(String::as_str),
            Some("default")
        );
        assert_eq!(
            s.snapshot()
                .profile_overrides
                .get("lamp.brightness")
                .map(String::as_str),
            Some("work")
        );
        assert!(!s.editable("font.size"));
        assert!(!s.editable("lamp.brightness"));
        assert!(s.editable("font.weight"));
        assert_eq!(s.row(row("font.size")).profile.as_deref(), Some("default"));
        assert!(s.row(row("font.size")).locked);
        // Never written.
        let mut rig = rig;
        let before = std::fs::read_to_string(&rig.file).unwrap();
        let out = rig
            .s
            .apply(&Change::set("font.size", Val::Float(12.0)), None);
        assert!(!out.written);
        assert_eq!(std::fs::read_to_string(&rig.file).unwrap(), before);
        assert!(rig.seen.borrow().is_empty());
    }

    #[test]
    fn schema_error_leaves_only_the_bad_key_editable() {
        let mut rig = Rig::new(
            "schema",
            Some("[lamp]\nbrightness = \"loud\"\n[bell]\nvisual = true\n"),
        );
        let Access::Schema { bad, .. } = &rig.s.snapshot().access else {
            panic!("{:?}", rig.s.snapshot().access)
        };
        assert_eq!(
            bad.iter().map(String::as_str).collect::<Vec<_>>(),
            ["lamp.brightness"]
        );
        assert!(rig.s.editable("lamp.brightness"));
        assert!(!rig.s.editable("bell.visual"));
        let v = rig.s.row(row("lamp.brightness"));
        assert!(
            v.error.as_deref().unwrap().contains("expected a number"),
            "{v:?}"
        );
        // Rows of other keys are locked and show the last good config.
        assert!(rig.s.row(row("bell.visual")).locked);
        let out = rig
            .s
            .apply(&Change::set("bell.visual", Val::Bool(false)), None);
        assert!(!out.written);
        // Fixing the bad key fixes the file.
        let out = rig
            .s
            .apply(&Change::set("lamp.brightness", Val::Float(1.0)), None);
        assert!(out.written);
        assert_eq!(rig.s.snapshot().access, Access::Open);
        assert!(rig.s.editable("bell.visual"));
    }

    #[test]
    fn fixing_one_of_several_bad_keys_stays_in_schema_case() {
        let mut rig = Rig::new(
            "schema2",
            Some("[lamp]\nbrightness = \"loud\"\ncoverage = \"wide\"\n"),
        );
        let out = rig
            .s
            .apply(&Change::set("lamp.brightness", Val::Float(1.0)), None);
        assert!(out.written);
        let Access::Schema { bad, .. } = &rig.s.snapshot().access else {
            panic!("{:?}", rig.s.snapshot().access)
        };
        assert_eq!(
            bad.iter().map(String::as_str).collect::<Vec<_>>(),
            ["lamp.coverage"]
        );
        assert!(rig.s.banner().is_none());
        assert!(rig.s.row(row("lamp.coverage")).error.is_some());
        assert!(rig.s.row(row("lamp.brightness")).error.is_none());
        assert!(!rig.s.editable("lamp.brightness"));
        let out = rig
            .s
            .apply(&Change::set("lamp.coverage", Val::Float(0.5)), None);
        assert!(out.written);
        assert_eq!(rig.s.snapshot().access, Access::Open);
    }

    #[test]
    fn revert_keeps_an_outside_edit() {
        let mut rig = Rig::new("revert2", Some("[bell]\nvisual = true\n"));
        rig.s.apply(
            &Change::set("lamp.model", Val::Str("sideways".into())),
            None,
        );
        let mut text = std::fs::read_to_string(&rig.file).unwrap();
        text.push_str("# outside\n");
        std::fs::write(&rig.file, &text).unwrap();
        let back = rig.s.revert();
        assert!(!back.written && back.error.is_some(), "{back:?}");
        assert_eq!(std::fs::read_to_string(&rig.file).unwrap(), text);
    }

    #[test]
    fn refresh_tells_the_own_write_echo_from_an_outside_edit() {
        let mut rig = Rig::new("refresh-kind", Some("# mine\n[bell]\nvisual = true\n"));
        let cfg = Config::default();
        assert_eq!(rig.s.refresh(&cfg), Refresh::Unchanged);
        let out = rig
            .s
            .apply(&Change::set("bell.visual", Val::Bool(false)), None);
        assert!(out.written);
        // The watcher echoes our own write once, then nothing is new.
        assert_eq!(rig.s.refresh(&cfg), Refresh::OwnWrite);
        assert_eq!(rig.s.refresh(&cfg), Refresh::Unchanged);
        // An outside edit redraws.
        std::fs::write(&rig.file, "# mine\n[bell]\nvisual = true\n").unwrap();
        assert_eq!(rig.s.refresh(&cfg), Refresh::Changed);
    }

    #[test]
    fn rebased_outside_profile_then_own_write_is_changed() {
        let mut rig = Rig::new("rebase-kind", Some("# mine\n[bell]\nvisual = true\n"));
        let cfg = Config::default();
        // The outside edit adds a profile; our write lands before the watcher fires.
        std::fs::write(
            &rig.file,
            "# mine\n[bell]\nvisual = true\n[profiles.work.font]\nsize = 15\n",
        )
        .unwrap();
        let out = rig
            .s
            .apply(&Change::set("bell.visual", Val::Bool(false)), None);
        assert!(out.written && out.rebased);
        // The window has not shown the profile: its echo is a change, not an own write.
        assert_eq!(rig.s.refresh(&cfg), Refresh::Changed);
        assert_eq!(rig.s.refresh(&cfg), Refresh::Unchanged);
    }

    #[test]
    fn syntax_error_disables_everything_and_is_not_written() {
        let mut rig = Rig::new("syntax", Some("[lamp\nx = \n"));
        assert!(matches!(rig.s.snapshot().access, Access::Syntax(_)));
        assert!(matches!(rig.s.banner(), Some(Banner::Syntax(_))));
        assert!(!rig.s.editable("bell.visual"));
        let out = rig
            .s
            .apply(&Change::set("bell.visual", Val::Bool(false)), None);
        assert!(!out.written);
        assert_eq!(std::fs::read_to_string(&rig.file).unwrap(), "[lamp\nx = \n");
    }

    #[test]
    fn set_live_reload_once() {
        let mut rig = Rig::new("once", Some("# mine\n[bell]\nvisual = true # keep\n"));
        let out = rig
            .s
            .apply(&Change::set("bell.visual", Val::Bool(false)), None);
        assert!(out.written);
        // One load, one reload hand-off, with the written bytes.
        assert_eq!(rig.s.loads(), 1);
        let seen = rig.seen.borrow();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].1, std::fs::read(&rig.file).unwrap());
        let loaded = seen[0].0.as_ref().unwrap();
        assert!(!loaded.config.bell.visual);
        assert_eq!(
            std::fs::read_to_string(&rig.file).unwrap(),
            "# mine\n[bell]\nvisual = false # keep\n"
        );
    }

    #[test]
    fn begin_run_finish_is_apply() {
        // P-3: the worker runs the job, the window applies its result: the same file, one
        // reload with the written bytes, and the model shows the new value.
        let mut rig = Rig::new("split", Some("# mine\n[bell]\nvisual = true # keep\n"));
        let job = rig
            .s
            .begin(&Change::set("bell.visual", Val::Bool(false)), None)
            .expect("editable");
        assert_eq!(job.key(), "bell.visual");
        assert_eq!(rig.s.loads(), 0, "begin does not touch the file");
        assert!(rig.seen.borrow().is_empty());
        let done = job.run();
        assert_eq!(done.key(), "bell.visual");
        assert!(rig.seen.borrow().is_empty(), "the reload waits for finish");
        let out = rig.s.finish(done);
        assert!(out.written);
        assert_eq!(out.error, None);
        assert_eq!(rig.s.loads(), 1);
        let seen = rig.seen.borrow();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].1, std::fs::read(&rig.file).unwrap());
        assert!(!seen[0].0.as_ref().unwrap().config.bell.visual);
        assert!(!rig.s.snapshot().config.bell.visual);
        assert_eq!(
            std::fs::read_to_string(&rig.file).unwrap(),
            "# mine\n[bell]\nvisual = false # keep\n"
        );
    }

    #[test]
    fn queued_writes_finish_in_order_last_one_wins() {
        // Two writes of one key prepared before either ran (the window's queue): run and finish
        // in submission order; the file keeps the last value and each reload carries its bytes.
        let mut rig = Rig::new("queued", Some("[lamp]\nbrightness = 0.5\n"));
        let first = rig
            .s
            .begin(&Change::set("lamp.brightness", Val::Float(0.6)), None)
            .expect("editable");
        let second = rig
            .s
            .begin(&Change::set("lamp.brightness", Val::Float(0.7)), None)
            .expect("editable");
        let done_first = first.run();
        let done_second = second.run();
        assert!(rig.s.finish(done_first).written);
        assert!(rig.s.finish(done_second).written);
        let seen = rig.seen.borrow();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].1, std::fs::read(&rig.file).unwrap());
        assert!(
            std::fs::read_to_string(&rig.file)
                .unwrap()
                .contains("brightness = 0.7")
        );
    }

    #[test]
    fn a_failed_run_is_reported_by_finish_and_not_reloaded() {
        // The policy refuses the file (another owner): the job reports the refusal, finish shows
        // it under the row, and nothing is reloaded.
        let mut rig = Rig::new("failed", Some("[bell]\nvisual = true\n"));
        let uid = std::fs::metadata(rig.file.parent().unwrap()).unwrap().uid();
        // The snapshot was read with the owner's policy; the job carries the one of its run.
        rig.s.policy = Policy {
            uid: uid.wrapping_add(1),
        };
        let job = rig
            .s
            .begin(&Change::set("bell.visual", Val::Bool(false)), None)
            .expect("editable");
        let done = job.run();
        let out = rig.s.finish(done);
        assert!(!out.written);
        assert!(out.error.is_some_and(|e| !e.is_empty()));
        assert!(rig.s.has_messages());
        assert_eq!(
            std::fs::read_to_string(&rig.file).unwrap(),
            "[bell]\nvisual = true\n"
        );
    }

    #[test]
    fn external_edit_refreshes_the_rows() {
        let mut rig = Rig::new("external", Some("[bell]\nvisual = true\n"));
        assert!(rig.s.snapshot().config.bell.visual);
        std::fs::write(&rig.file, "[bell]\nvisual = false\n").unwrap();
        rig.s.refresh(&Config::default());
        assert!(!rig.s.snapshot().config.bell.visual);
        assert!(!rig.s.row(row("bell.visual")).value.eq(&Val::Bool(true)));
    }

    #[test]
    fn rows_dim_with_their_switches_and_show_theme_defaults() {
        let rig = Rig::new(
            "dim",
            Some("[sound]\nenabled = false\n[lamp]\nenabled = false\n"),
        );
        assert!(rig.s.row(row("sound.volume")).dimmed);
        assert!(rig.s.row(row("lamp.bottom.tilt")).dimmed);
        assert!(!rig.s.row(row("sound.enabled")).dimmed);
        let v = rig.s.row(row("appearance.vignette"));
        assert_eq!((v.value, v.is_set), (Val::Float(0.55), false));
        let v = rig.s.row(row("lamp.enabled"));
        assert_eq!((v.value, v.is_set), (Val::Bool(false), true));
        // Fan rows also dim while the model is bottom.
        let rig = Rig::new("fan", Some("[lamp]\nmodel = \"bottom\"\n"));
        assert!(rig.s.row(row("lamp.warmth")).dimmed);
        let rig = Rig::new("fan2", Some("[lamp]\nmodel = \"fan\"\n"));
        assert!(!rig.s.row(row("lamp.warmth")).dimmed);
        assert!(!rig.s.row(row("lamp.coverage")).dimmed);
    }

    #[test]
    fn paper_colour_is_written_and_never_dimmed() {
        use crate::schema::Color;
        for plain in [true, false] {
            let text = format!("[appearance]\ntheme = \"lamp\"\nplain = {plain}\n");
            let mut rig = Rig::new("paper-colour", Some(&text));
            assert!(!rig.s.row(row("paper.color")).dimmed, "plain {plain}");
            let out = rig.s.apply(
                &Change::set("paper.color", Val::Str("#102030".into())),
                None,
            );
            assert_eq!(out.error, None, "plain {plain}");
            assert!(out.written, "plain {plain}");
            let loaded =
                crate::parse::parse(&std::fs::read_to_string(&rig.file).unwrap(), None).unwrap();
            assert_eq!(loaded.config.paper.color, Some(Color(0x10_20_30)));
            assert_eq!(rig.s.snapshot().config.paper.color, Some(Color(0x10_20_30)));
            assert!(!rig.s.row(row("paper.color")).dimmed, "plain {plain}");
        }
    }

    #[test]
    fn colour_row_edits_only_the_active_scheme_key() {
        use crate::schema::Color;
        let text =
            "[appearance]\ntheme = \"lamp\"\nscheme = \"night\"\n[paper]\ncolor = \"#EADBD0\"\n";
        let mut rig = Rig::new("night-key", Some(text));
        let view = rig.s.row(row("paper.color"));
        assert_eq!(view.key, "paper.night_color");
        assert_eq!(view.label, "Night paper");
        assert_eq!(view.hint, rows::NIGHT_HINT);
        assert_eq!(view.value, Val::Str("#3A3A3A".into()));
        assert!(!view.is_set, "the night key is unset in the file");
        assert!(!view.dimmed, "the colour row is never dimmed");
        // The inactive key is neither shown nor touched.
        let key = rig.s.key_of(row("paper.color"));
        assert_eq!(key, "paper.night_color");
        let out = rig
            .s
            .apply(&Change::set(key, Val::Str("#102030".into())), None);
        assert_eq!(out.error, None);
        let loaded =
            crate::parse::parse(&std::fs::read_to_string(&rig.file).unwrap(), None).unwrap();
        assert_eq!(loaded.config.paper.night_color, Some(Color(0x10_20_30)));
        assert_eq!(
            loaded.config.paper.color,
            Some(Color(0xEA_DB_D0)),
            "paper key untouched"
        );
        // Default removes only the night key.
        let out = rig
            .s
            .apply(&Change::remove(rig.s.key_of(row("paper.color"))), None);
        assert_eq!(out.error, None);
        let loaded =
            crate::parse::parse(&std::fs::read_to_string(&rig.file).unwrap(), None).unwrap();
        assert_eq!(loaded.config.paper.night_color, None);
        assert_eq!(
            loaded.config.paper.color,
            Some(Color(0xEA_DB_D0)),
            "paper key untouched"
        );
    }

    #[test]
    fn scheme_switch_rebinds_the_colour_row() {
        let text = "[paper]\ncolor = \"#EADBD0\"\nnight_color = \"#202020\"\n";
        let mut rig = Rig::new("scheme-switch", Some(text));
        // Paper scheme (default): the paper key, the night key is not shown.
        let view = rig.s.row(row("paper.color"));
        assert_eq!((view.key, view.label), ("paper.color", "Paper colour"));
        assert_eq!(view.value, Val::Str("#EADBD0".into()));
        assert_eq!(rig.s.key_of(row("paper.color")), "paper.color");
        // Switch to night through the Scheme row.
        let out = rig.s.apply(
            &Change::set("appearance.scheme", Val::Str("night".into())),
            None,
        );
        assert_eq!(out.error, None);
        let view = rig.s.row(row("paper.color"));
        assert_eq!((view.key, view.label), ("paper.night_color", "Night paper"));
        assert_eq!(view.value, Val::Str("#202020".into()));
        assert!(view.is_set);
        // Back to paper: its own value again.
        rig.s.apply(
            &Change::set("appearance.scheme", Val::Str("paper".into())),
            None,
        );
        let view = rig.s.row(row("paper.color"));
        assert_eq!(view.value, Val::Str("#EADBD0".into()));
        assert_eq!(view.label, "Paper colour");
    }

    #[test]
    fn scheme_row_dims_in_daylight_and_night_is_ignored_there() {
        let rig = Rig::new(
            "scheme-day",
            Some("[appearance]\ntheme = \"daylight\"\nscheme = \"night\"\n"),
        );
        assert!(rig.s.row(row("appearance.scheme")).dimmed);
        assert_eq!(rig.s.row(row("paper.color")).key, "paper.color");
        assert!(!rig.s.row(row("paper.color")).dimmed);
        let rig = Rig::new(
            "scheme-lamp",
            Some("[appearance]\ntheme = \"lamp\"\nscheme = \"night\"\n"),
        );
        assert!(!rig.s.row(row("appearance.scheme")).dimmed);
    }

    #[test]
    fn light_night_colour_shows_the_caution_hint() {
        let rig = Rig::new(
            "night-light",
            Some("[appearance]\nscheme = \"night\"\n[paper]\nnight_color = \"#E0E0E0\"\n"),
        );
        assert_eq!(rig.s.row(row("paper.color")).hint, rows::NIGHT_LIGHT_HINT);
        let rig = Rig::new(
            "night-dark",
            Some("[appearance]\nscheme = \"night\"\n[paper]\nnight_color = \"#3A3A3A\"\n"),
        );
        assert_eq!(rig.s.row(row("paper.color")).hint, rows::NIGHT_HINT);
    }

    #[test]
    fn effective_value_notes() {
        let mut n = Notes::default();
        n.command_line.insert("lamp.enabled".to_owned());
        n.changed_here.insert("lamp.enabled".to_owned());
        n.changed_here.insert("lamp.bottom.tilt".to_owned());
        n.increase_contrast = true;
        assert_eq!(
            effective_note("lamp.enabled", &n),
            Some("Overridden on the command line")
        );
        assert_eq!(
            effective_note("lamp.bottom.tilt", &n),
            Some("Changed in this window (Cmd+L)")
        );
        assert_eq!(
            effective_note("ink.style", &n),
            Some("Increase Contrast is on")
        );
        assert_eq!(effective_note("font.size", &n), None);
    }
}
