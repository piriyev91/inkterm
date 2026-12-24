//! Loading: TOML text -> validated [`Config`] plus located warnings, or the located errors
//! that reject the whole file (FR-CFG-1, SPEC 7 "Validation").

use std::collections::BTreeMap;
use std::io::Read;
use std::ops::Range;
use std::path::Path;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::diag::{Diagnostic, LineIndex, Severity};
use crate::keys::{Action, Binding, Chord};
use crate::profile::{Override, Profile};
use crate::schema::{
    Color, Config, FIELDS, Field, Kind, PROFILE_SECTIONS, SECTIONS, Val, Visitors, field,
};

/// A configuration that loaded, with its warnings (clamped values, unknown keys).
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// The validated configuration.
    pub config: Config,
    /// Warnings for the banner; empty for a clean file.
    pub warnings: Vec<Diagnostic>,
    /// The text that was parsed (empty for a missing file): the base of the Settings preview.
    pub text: String,
}

/// Result of a load: the configuration, or every diagnostic (at least one error) when the
/// file is rejected and the last good configuration must stay active.
pub type LoadResult = Result<Loaded, Vec<Diagnostic>>;

/// Parses and validates config text. `file` only labels the diagnostics.
///
/// # Errors
/// TOML syntax errors, wrong value types, invalid enum values, colours or chords, unknown
/// actions: all diagnostics are returned (errors and warnings, in file order).
pub fn parse(text: &str, file: Option<&Path>) -> LoadResult {
    let mut cx = Cx {
        text,
        file,
        lines: LineIndex::new(text),
        diags: Vec::new(),
        warnings: 0,
        suppressed: 0,
    };
    let root = match DeTable::parse(text) {
        Ok(root) => root,
        Err(e) => {
            let at = e.span().map_or(0, |s| s.start);
            cx.push(Severity::Error, at, e.message().trim().to_owned());
            return Err(cx.diags);
        }
    };
    let config = cx.document(root.get_ref());
    cx.diags.sort_by_key(|d| (d.line, d.column));
    if cx.suppressed > 0 {
        cx.diags.push(Diagnostic::summary(
            file,
            format!("{} more warnings suppressed", cx.suppressed),
        ));
    }
    if cx.diags.iter().any(Diagnostic::is_error) {
        Err(cx.diags)
    } else {
        Ok(Loaded {
            config,
            warnings: cx.diags,
            text: text.to_owned(),
        })
    }
}

/// Reads and parses a config file.
///
/// # Errors
/// The file cannot be read or is not UTF-8 (one unplaced error), or [`parse`] rejects it.
pub fn load_file(path: &Path) -> LoadResult {
    let (bytes, size) = read_capped(path).map_err(|e| {
        vec![Diagnostic::unplaced(
            Some(path),
            format!("cannot read: {e}"),
        )]
    })?;
    parse_sized(&bytes, size, Some(path))
}

/// Like [`load_file`], but a missing file yields the defaults without warnings.
///
/// # Errors
/// As [`load_file`] for any other failure.
pub fn load_or_default(path: &Path) -> LoadResult {
    match read_capped(path) {
        Ok((bytes, size)) => parse_sized(&bytes, size, Some(path)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Loaded {
            config: Config::default(),
            warnings: Vec::new(),
            text: String::new(),
        }),
        Err(e) => Err(vec![Diagnostic::unplaced(
            Some(path),
            format!("cannot read: {e}"),
        )]),
    }
}

/// Largest config accepted, bytes. A real file is a few KiB; the cap bounds parse time and
/// memory for a hostile or runaway file.
pub const MAX_CONFIG_BYTES: u64 = 1_048_576;

/// Most warnings kept per load; the rest are counted in one summary warning.
const MAX_WARNINGS: usize = 100;

/// Reads at most `MAX_CONFIG_BYTES + 1` bytes of `path` (the file may grow after the metadata
/// check) and the size to report when it is over the limit.
pub(crate) fn read_capped(path: &Path) -> std::io::Result<(Vec<u8>, u64)> {
    use std::os::unix::fs::OpenOptionsExt;
    // O_NONBLOCK: opening a FIFO without a writer must not block; regular files ignore it.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(std::io::Error::other("not a regular file"));
    }
    let meta_len = meta.len();
    let mut bytes = Vec::new();
    if meta_len <= MAX_CONFIG_BYTES {
        file.take(MAX_CONFIG_BYTES + 1).read_to_end(&mut bytes)?;
    }
    let size = meta_len.max(bytes.len() as u64);
    Ok((bytes, size))
}

#[cfg(test)]
pub(crate) fn parse_bytes(bytes: &[u8], file: Option<&Path>) -> LoadResult {
    parse_sized(bytes, bytes.len() as u64, file)
}

/// Like [`parse_bytes`] for bytes of which only a prefix may have been read; `size` is the
/// full size of the input.
pub(crate) fn parse_sized(bytes: &[u8], size: u64, file: Option<&Path>) -> LoadResult {
    if size > MAX_CONFIG_BYTES {
        return Err(vec![Diagnostic::unplaced(
            file,
            format!("the file is too large: {size} bytes, the limit is {MAX_CONFIG_BYTES} bytes"),
        )]);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => parse(text, file),
        Err(e) => {
            let text = String::from_utf8_lossy(&bytes[..e.valid_up_to()]);
            Err(vec![Diagnostic::at(
                Severity::Error,
                file,
                &text,
                text.len(),
                "the file is not valid UTF-8".into(),
            )])
        }
    }
}

type Table<'i> = DeTable<'i>;
type Value<'i> = Spanned<DeValue<'i>>;

struct Cx<'a> {
    text: &'a str,
    file: Option<&'a Path>,
    lines: LineIndex,
    diags: Vec<Diagnostic>,
    /// Warnings kept so far (capped at `MAX_WARNINGS`).
    warnings: usize,
    /// Warnings dropped after the cap.
    suppressed: usize,
}

fn type_name(v: &DeValue<'_>) -> &'static str {
    match v {
        DeValue::String(_) => "a string",
        DeValue::Integer(_) => "an integer",
        DeValue::Float(_) => "a float",
        DeValue::Boolean(_) => "a boolean",
        DeValue::Datetime(_) => "a date-time",
        DeValue::Array(_) => "an array",
        DeValue::Table(_) => "a table",
    }
}

/// Formats a clamped float without float noise (`1.6`, not `1.600000023841858`).
fn show(x: f32) -> String {
    format!("{x}")
}

/// The warning for a number outside its range: the one text of the file loader and of the
/// Settings window (FR-SET-5), so the two never word the same problem differently.
#[must_use]
pub fn out_of_range_message(path: &str, typed: &str, min: &str, max: &str, using: &str) -> String {
    format!("`{path}` = {typed} is outside {min}..{max}; using {using}")
}

impl Cx<'_> {
    fn push(&mut self, severity: Severity, at: usize, message: String) {
        if severity == Severity::Warning {
            if self.warnings >= MAX_WARNINGS {
                self.suppressed += 1;
                return;
            }
            self.warnings += 1;
        }
        let (line, column) = self.lines.line_column(self.text, at);
        self.diags.push(Diagnostic {
            severity,
            file: self.file.map(Path::to_path_buf),
            line,
            column,
            message,
        });
    }

    fn warn(&mut self, span: &Range<usize>, message: String) {
        self.push(Severity::Warning, span.start, message);
    }

    fn error(&mut self, span: &Range<usize>, message: String) {
        self.push(Severity::Error, span.start, message);
    }

    fn table<'v, 'i>(&mut self, path: &str, v: &'v Value<'i>) -> Option<&'v Table<'i>> {
        if let DeValue::Table(t) = v.get_ref() {
            Some(t)
        } else {
            self.error(
                &v.span(),
                format!(
                    "`{path}`: expected a table, found {}",
                    type_name(v.get_ref())
                ),
            );
            None
        }
    }

    fn document(&mut self, root: &Table<'_>) -> Config {
        let mut config = Config::default();
        for (k, v) in root {
            let name: &str = k.get_ref();
            match name {
                "keybindings" => {
                    if let Some(t) = self.table(name, v) {
                        config.keybindings = self.keybindings(t);
                    }
                }
                "profiles" => {
                    if let Some(t) = self.table(name, v) {
                        self.profiles(t, &mut config.profiles);
                    }
                }
                _ => {
                    let section = SECTIONS
                        .iter()
                        .map(|(s, _)| *s)
                        .find(|s| *s == name && !s.contains('.'));
                    if let Some(section) = section {
                        if let Some(t) = self.table(name, v) {
                            for o in self.section(section, name, t) {
                                (o.field.set)(&mut config, o.value);
                            }
                        }
                    } else {
                        self.warn(&k.span(), format!("unknown key `{name}` (ignored)"));
                    }
                }
            }
        }
        self.check_profile_ref(root, &config, "general", "default_profile");
        self.check_profile_ref(root, &config, "hotkey_window", "profile");
        self.check_fade(root, &mut config);
        old_wanderer(root, &mut config);
        config
    }

    /// `effects.fade` larger than `effects.duration` is clamped to the duration (FR-FX, 7).
    fn check_fade(&mut self, root: &Table<'_>, config: &mut Config) {
        let e = &mut config.effects;
        if e.fade <= e.duration {
            return;
        }
        let at = match root.get("effects").map(Spanned::get_ref) {
            Some(DeValue::Table(t)) => t.get("fade").map(Spanned::span),
            _ => None,
        };
        if let Some(span) = at {
            self.warn(
                &span,
                format!(
                    "`effects.fade` = {} is longer than `effects.duration` {}; using {}",
                    show(e.fade),
                    show(e.duration),
                    show(e.duration)
                ),
            );
        }
        e.fade = e.duration;
    }

    /// Warns when `section.key` names a profile that does not exist.
    fn check_profile_ref(&mut self, root: &Table<'_>, config: &Config, section: &str, key: &str) {
        let Some(DeValue::Table(t)) = root.get(section).map(Spanned::get_ref) else {
            return;
        };
        let Some(v) = t.get(key) else { return };
        let Some(name) = v.get_ref().as_str() else {
            return;
        };
        if name != "default" && !config.profiles.contains_key(name) {
            self.warn(
                &v.span(),
                format!("`{section}.{key}`: no profile named {name:?}; using \"default\""),
            );
        }
    }

    /// Validates the keys of one table; `path` is the table's path for messages (it differs
    /// from `section` inside a profile).
    fn section(&mut self, section: &'static str, path: &str, t: &Table<'_>) -> Vec<Override> {
        let mut out = Vec::new();
        for (k, v) in t {
            let key: &str = k.get_ref();
            if section == "lamp" && key == "bottom" {
                let sub = format!("{path}.bottom");
                if let Some(t) = self.table(&sub, v) {
                    out.extend(self.section("lamp.bottom", &sub, t));
                }
            } else if let Some(f) = field(section, key) {
                if let Some(value) = self.value(f, &format!("{path}.{key}"), v) {
                    out.push(Override { field: f, value });
                }
            } else if section == "effects" && key == "snow" {
                // Before `effects.weather` (docs/specs/weather.md) the snow was a switch: an old
                // `snow = true` still means snow unless the file names the weather itself.
                if matches!(v.get_ref(), DeValue::Boolean(true))
                    && !t.iter().any(|(k, _)| k.get_ref() == "weather")
                    && let Some(f) = field("effects", "weather")
                {
                    out.push(Override {
                        field: f,
                        value: Val::Str("snow".to_owned()),
                    });
                }
            } else if section == "effects" && key == "wanderer" {
                // Before `[visitors]` one switch for Father Frost: `old_wanderer` reads it.
                if !matches!(v.get_ref(), DeValue::Boolean(_)) {
                    self.error(
                        &v.span(),
                        format!(
                            "`{path}.{key}`: expected true or false, found {}",
                            type_name(v.get_ref())
                        ),
                    );
                }
            } else {
                self.warn(&k.span(), format!("unknown key `{path}.{key}` (ignored)"));
            }
        }
        out
    }

    /// Type-checks, validates and clamps one value.
    #[allow(
        clippy::too_many_lines,
        reason = "one arm per value kind, each with its own message"
    )]
    fn value(&mut self, f: &Field, path: &str, v: &Value<'_>) -> Option<Val> {
        let span = v.span();
        let found = type_name(v.get_ref());
        let mismatch = |cx: &mut Self, want: &str| {
            cx.error(&span, format!("`{path}`: expected {want}, found {found}"));
            None
        };
        match (f.kind, v.get_ref()) {
            (Kind::Bool, DeValue::Boolean(b)) => Some(Val::Bool(*b)),
            (Kind::Bool, _) => mismatch(self, "true or false"),
            (Kind::Int { min, max }, DeValue::Integer(i)) => {
                let parsed = i64::from_str_radix(i.as_str(), i.radix()).unwrap_or(
                    if i.as_str().starts_with('-') {
                        i64::MIN
                    } else {
                        i64::MAX
                    },
                );
                let clamped = parsed.clamp(min, max);
                if clamped != parsed {
                    self.warn(
                        &span,
                        out_of_range_message(
                            path,
                            i.as_str(),
                            &min.to_string(),
                            &max.to_string(),
                            &clamped.to_string(),
                        ),
                    );
                }
                Some(Val::Int(clamped))
            }
            (Kind::Int { .. }, _) => mismatch(self, "an integer"),
            (Kind::Float { min, max }, DeValue::Integer(_) | DeValue::Float(_)) => {
                let (text, wide): (&str, Option<f64>) = match v.get_ref() {
                    DeValue::Integer(i) => (
                        i.as_str(),
                        i64::from_str_radix(i.as_str(), i.radix())
                            .ok()
                            .map(|n| n as f64),
                    ),
                    DeValue::Float(x) => (x.as_str(), x.as_str().parse::<f64>().ok()),
                    _ => ("", None),
                };
                let Some(wide) = wide.filter(|x| x.is_finite()) else {
                    self.error(&span, format!("`{path}`: {text} is not a finite number"));
                    return None;
                };
                // Compare in f32: the schema bounds are f32, so a value that
                // rounds to a bound (0.6, 0.3, ...) must not warn.
                let v = wide as f32;
                if v < min || v > max {
                    let clamped = if v < min { min } else { max };
                    self.warn(
                        &span,
                        out_of_range_message(path, text, &show(min), &show(max), &show(clamped)),
                    );
                    Some(Val::Float(clamped))
                } else {
                    // Parse as f32 directly so `0.55` gives exactly `0.55_f32`.
                    let exact = text.parse::<f32>().unwrap_or(wide as f32);
                    Some(Val::Float(exact.clamp(min, max)))
                }
            }
            (Kind::Float { .. }, _) => mismatch(self, "a number"),
            (Kind::Str, DeValue::String(s)) => Some(Val::Str(s.to_string())),
            (Kind::Str, _) => mismatch(self, "a string"),
            (Kind::Enum(names), DeValue::String(s)) => {
                if names.contains(&s.as_ref()) {
                    Some(Val::Str(s.to_string()))
                } else {
                    self.error(
                        &span,
                        format!(
                            "`{path}`: invalid value {:?} (expected one of: {})",
                            s.as_ref(),
                            names.join(", ")
                        ),
                    );
                    None
                }
            }
            (Kind::Enum(names), _) => mismatch(self, &format!("one of: {}", names.join(", "))),
            (Kind::Color, DeValue::String(s)) => {
                if let Some(c) = Color::parse(s) {
                    Some(Val::Str(c.to_string()))
                } else {
                    self.error(
                        &span,
                        format!(
                            "`{path}`: invalid colour {:?} (expected \"#RRGGBB\")",
                            s.as_ref()
                        ),
                    );
                    None
                }
            }
            (Kind::Color, _) => mismatch(self, "a colour \"#RRGGBB\""),
            (Kind::Palette, DeValue::Array(a)) => {
                if a.len() != 16 {
                    self.error(
                        &span,
                        format!("`{path}`: expected 16 colours, found {}", a.len()),
                    );
                    return None;
                }
                let mut out = Vec::with_capacity(16);
                let mut ok = true;
                for item in a {
                    if let Some(c) = item.get_ref().as_str().and_then(Color::parse) {
                        out.push(c.to_string());
                    } else {
                        ok = false;
                        self.error(
                            &item.span(),
                            format!("`{path}`: expected a colour \"#RRGGBB\""),
                        );
                    }
                }
                ok.then_some(Val::List(out))
            }
            (Kind::Palette, _) => mismatch(self, "an array of 16 colours"),
            (Kind::StrList, DeValue::Array(a)) => {
                let mut out = Vec::with_capacity(a.len());
                for item in a {
                    if let Some(s) = item.get_ref().as_str() {
                        out.push(s.to_owned());
                    } else {
                        let found = type_name(item.get_ref());
                        self.error(
                            &item.span(),
                            format!("`{path}`: expected strings, found {found}"),
                        );
                        return None;
                    }
                }
                Some(Val::List(out))
            }
            (Kind::StrList, _) => mismatch(self, "an array of strings"),
            (Kind::Chord, DeValue::String(s)) => match Chord::parse(s) {
                Ok(c) => Some(Val::Str(c.to_string())),
                Err(e) => {
                    self.error(&span, format!("`{path}`: {e}"));
                    None
                }
            },
            (Kind::Chord, _) => mismatch(self, "a key chord string"),
        }
    }

    fn keybindings(&mut self, t: &Table<'_>) -> BTreeMap<Chord, Binding> {
        let mut out: BTreeMap<Chord, Binding> = BTreeMap::new();
        let mut first: BTreeMap<Chord, String> = BTreeMap::new();
        for (k, v) in t {
            let text: &str = k.get_ref();
            let chord = match Chord::parse(text) {
                Ok(c) => c,
                Err(e) => {
                    self.error(&k.span(), format!("`keybindings`: {e}"));
                    continue;
                }
            };
            let Some(name) = v.get_ref().as_str() else {
                let found = type_name(v.get_ref());
                self.error(
                    &v.span(),
                    format!("`keybindings.{text:?}`: expected an action name, found {found}"),
                );
                continue;
            };
            let binding = if name == "none" {
                Binding::Unbind
            } else if let Some(a) = Action::parse(name) {
                Binding::Action(a)
            } else {
                self.error(
                    &v.span(),
                    format!(
                        "`keybindings.{text:?}`: unknown action {name:?} (see `inkterm --list-actions`)"
                    ),
                );
                continue;
            };
            if let Some(prev) = first.get(&chord) {
                self.warn(
                    &k.span(),
                    format!(
                        "`keybindings`: {text:?} is the same chord as {prev:?}; only one is used"
                    ),
                );
            } else {
                first.insert(chord, text.to_owned());
            }
            out.insert(chord, binding);
        }
        out
    }

    fn profiles(&mut self, t: &Table<'_>, out: &mut BTreeMap<String, Profile>) {
        for (k, v) in t {
            let name: &str = k.get_ref();
            let path = format!("profiles.{name}");
            if name.is_empty() {
                self.error(&k.span(), "`profiles`: a profile name is empty".into());
                continue;
            }
            if let Some(t) = self.table(&path, v)
                && let Some(p) = self.profile(&path, t)
            {
                out.insert(name.to_owned(), p);
            }
        }
    }

    fn profile(&mut self, path: &str, t: &Table<'_>) -> Option<Profile> {
        let mut p = Profile::default();
        let errors_before = self.error_count();
        for (k, v) in t {
            let key: &str = k.get_ref();
            let kpath = format!("{path}.{key}");
            match key {
                "command" => p.command = self.command(&kpath, v),
                "cwd" => match v.get_ref().as_str() {
                    Some(s) if !s.is_empty() && !s.contains('\0') => p.cwd = Some(s.to_owned()),
                    Some(_) => self.error(&v.span(), format!("`{kpath}`: empty or invalid path")),
                    None => {
                        let found = type_name(v.get_ref());
                        self.error(
                            &v.span(),
                            format!("`{kpath}`: expected a string, found {found}"),
                        );
                    }
                },
                "env" => {
                    if let Some(t) = self.table(&kpath, v) {
                        p.env = self.env(&kpath, t);
                    }
                }
                _ => {
                    if let Some(section) = PROFILE_SECTIONS
                        .iter()
                        .find(|s| **s == key && !s.contains('.'))
                    {
                        if let Some(t) = self.table(&kpath, v) {
                            p.overrides.extend(self.section(section, &kpath, t));
                        }
                    } else if SECTIONS.iter().any(|(s, _)| *s == key) {
                        self.warn(
                            &k.span(),
                            format!("`{kpath}`: [{key}] cannot be set per profile (ignored)"),
                        );
                    } else {
                        self.warn(&k.span(), format!("unknown key `{kpath}` (ignored)"));
                    }
                }
            }
        }
        (self.error_count() == errors_before).then_some(p)
    }

    fn error_count(&self) -> usize {
        self.diags.iter().filter(|d| d.is_error()).count()
    }

    fn command(&mut self, path: &str, v: &Value<'_>) -> Option<Vec<String>> {
        let DeValue::Array(a) = v.get_ref() else {
            let found = type_name(v.get_ref());
            self.error(
                &v.span(),
                format!("`{path}`: expected an array of strings, found {found}"),
            );
            return None;
        };
        let mut out = Vec::with_capacity(a.len());
        for item in a {
            match item.get_ref().as_str() {
                Some(s) if !s.contains('\0') => out.push(s.to_owned()),
                _ => {
                    self.error(
                        &item.span(),
                        format!("`{path}`: expected strings without NUL"),
                    );
                    return None;
                }
            }
        }
        if out.first().is_none_or(String::is_empty) {
            self.error(&v.span(), format!("`{path}`: the program name is missing"));
            return None;
        }
        Some(out)
    }

    fn env(&mut self, path: &str, t: &Table<'_>) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (k, v) in t {
            let name: &str = k.get_ref();
            if name.is_empty() || name.contains('=') || name.contains('\0') {
                self.error(
                    &k.span(),
                    format!("`{path}`: invalid variable name {name:?}"),
                );
                continue;
            }
            match v.get_ref().as_str() {
                Some(s) if !s.contains('\0') => {
                    out.insert(name.to_owned(), s.to_owned());
                }
                _ => {
                    let found = type_name(v.get_ref());
                    self.error(
                        &v.span(),
                        format!("`{path}.{name}`: expected a string, found {found}"),
                    );
                }
            }
        }
        out
    }
}

/// `effects.wanderer = false` of a file older than `[visitors]` turns off every visitor that has
/// no key of its own there (D388); `true` means nothing.
fn old_wanderer(root: &Table<'_>, config: &mut Config) {
    let section = |name: &str| match root.get(name).map(Spanned::get_ref) {
        Some(DeValue::Table(t)) => Some(t),
        _ => None,
    };
    let off = section("effects")
        .and_then(|t| t.get("wanderer"))
        .is_some_and(|v| matches!(v.get_ref(), DeValue::Boolean(false)));
    if !off {
        return;
    }
    let nobody = Config {
        visitors: Visitors::NOBODY,
        ..Config::default()
    };
    let own = section("visitors");
    for f in FIELDS.iter().filter(|f| f.section == "visitors") {
        if own.is_none_or(|t| t.get(f.key).is_none()) {
            (f.set)(config, (f.get)(&nobody));
        }
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp, reason = "values parsed from exact literals")]
mod tests {
    use super::*;
    use crate::schema::{FontWeight, InkStyle, Theme};

    fn ok(text: &str) -> Loaded {
        match parse(text, None) {
            Ok(l) => l,
            Err(d) => panic!("rejected: {d:#?}"),
        }
    }

    fn err(text: &str) -> Vec<Diagnostic> {
        parse(text, None).expect_err("accepted")
    }

    #[test]
    fn empty_file_is_the_defaults() {
        let l = ok("");
        assert_eq!(l.config, Config::default());
        assert!(l.warnings.is_empty());
    }

    #[test]
    fn values_are_read() {
        let l = ok(r##"
[font]
size = 18
weight = "bold"
[ink]
style = "worn"
darkness = 0.8
[appearance]
theme = "daylight"
vignette = 0.3
[lamp.bottom]
colour = "#ffffff"
floor = 0.25
[colors]
palette = ["#000000", "#111111", "#222222", "#333333", "#444444", "#555555", "#666666",
  "#777777", "#888888", "#999999", "#AAAAAA", "#BBBBBB", "#CCCCCC", "#DDDDDD", "#EEEEEE",
  "#FFFFFF"]
[hotkey_window]
key = "Cmd+Shift+Space"
"##);
        let c = &l.config;
        assert!(l.warnings.is_empty(), "{:?}", l.warnings);
        assert_eq!(c.font.size, 18.0);
        assert_eq!(c.font.weight, FontWeight::Bold);
        assert_eq!(c.ink.style, InkStyle::Worn);
        assert_eq!(c.ink.darkness, 0.8);
        assert_eq!(c.appearance.theme, Theme::Daylight);
        assert_eq!(c.appearance.vignette, Some(0.3));
        assert_eq!(c.lamp.bottom.colour, Color(0xFF_FF_FF));
        assert_eq!(c.lamp.bottom.floor, Some(0.25));
        assert_eq!(c.colors.palette.unwrap()[15], Color(0xFF_FF_FF));
        assert_eq!(c.hotkey_window.key.to_string(), "cmd+shift+space");
    }

    #[test]
    fn numbers_are_clamped_with_a_located_warning() {
        let l = ok("[lamp]\nbrightness = 2.5\nflicker = -1\n[scrollback]\nlines = 5000000\n");
        assert_eq!(l.config.lamp.brightness, 1.6);
        assert_eq!(l.config.lamp.flicker, 0.0);
        assert_eq!(l.config.scrollback.lines, 1_000_000);
        let w: Vec<_> = l.warnings.iter().map(|d| (d.line, d.column)).collect();
        assert_eq!(w, [(2, 14), (3, 11), (5, 9)]);
        assert_eq!(
            l.warnings[0].message,
            "`lamp.brightness` = 2.5 is outside 0.3..1.6; using 1.6"
        );
        // OSC 52 above the transport limit acts as 786 432 (D60).
        let l = ok("[clipboard]\nosc52_max_bytes = 1048576\n");
        assert_eq!(l.config.clipboard.osc52_max_bytes, 786_432);
        assert_eq!(l.warnings.len(), 1);
    }

    #[test]
    fn the_old_snow_switch_still_means_snow() {
        use crate::schema::Weather;
        let w = |text: &str| {
            let loaded = parse(text, None).expect("loads");
            assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
            loaded.config.effects.weather
        };
        assert_eq!(w("[effects]\nsnow = true\n"), Weather::Snow);
        assert_eq!(w("[effects]\nsnow = false\n"), Weather::Clear);
        assert_eq!(
            w("[effects]\nsnow = true\nweather = \"rain\"\n"),
            Weather::Rain
        );
        assert_eq!(
            w("[effects]\nweather = \"clear\"\nsnow = true\n"),
            Weather::Clear
        );
    }

    #[test]
    fn an_old_wanderer_switch_that_is_off_keeps_every_visitor_away() {
        use crate::schema::FatherFrost;
        let v = |text: &str| {
            let loaded = parse(text, None).expect("loads");
            assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
            loaded.config.visitors
        };
        assert_eq!(v(""), Visitors::default());
        // A file with every key written out holds `true`: it does not mean "all year".
        assert_eq!(v("[effects]\nwanderer = true\n"), Visitors::default());
        assert_eq!(v("[effects]\nwanderer = false\n"), Visitors::NOBODY);
        // A visitor with an own key follows that, wherever it stands in the file.
        let some = Visitors {
            father_frost: FatherFrost::On,
            duck: true,
            ..Visitors::NOBODY
        };
        let own = "[visitors]\nduck = true\nfather_frost = \"on\"\n";
        assert_eq!(v(&format!("[effects]\nwanderer = false\n{own}")), some);
        assert_eq!(v(&format!("{own}[effects]\nwanderer = false\n")), some);
        for bad in [
            "[effects]\nwanderer = 1\n",
            "[visitors]\nduck = \"on\"\n",
            "[visitors]\nfather_frost = true\n",
            "[visitors]\nfather_frost = \"winter\"\n",
        ] {
            assert!(parse(bad, None).is_err(), "{bad}");
        }
    }

    #[test]
    fn unknown_keys_warn_with_line_numbers() {
        let l = ok("[font]\nsize = 14\nsizee = 15\n\n[nope]\nx = 1\n[lamp.bottom]\nwat = 1\n");
        let w: Vec<_> = l
            .warnings
            .iter()
            .map(|d| (d.line, d.column, d.message.as_str()))
            .collect();
        assert_eq!(
            w,
            [
                (3, 1, "unknown key `font.sizee` (ignored)"),
                (5, 2, "unknown key `nope` (ignored)"),
                (8, 1, "unknown key `lamp.bottom.wat` (ignored)"),
            ]
        );
        assert_eq!(l.config.font.size, 14.0);
    }

    #[test]
    fn invalid_type_or_enum_rejects_the_file() {
        let d = err("[font]\nsize = \"big\"\n[ink]\nstyle = \"smudged\"\n[lamp]\nenabled = 1\n");
        let errs: Vec<_> = d
            .iter()
            .filter(|d| d.is_error())
            .map(|d| (d.line, d.message.as_str()))
            .collect();
        assert_eq!(
            errs,
            [
                (2, "`font.size`: expected a number, found a string"),
                (
                    4,
                    "`ink.style`: invalid value \"smudged\" (expected one of: fresh, seasoned, worn, clean)"
                ),
                (
                    6,
                    "`lamp.enabled`: expected true or false, found an integer"
                ),
            ]
        );
        for bad in [
            "[paper]\ncolor = \"red\"\n",
            "[colors]\npalette = [\"#000000\"]\n",
            "[window]\ncolumns = 80.5\n",
            "[lamp]\nbottom = 3\n",
            "font = 3\n",
            "[keybindings]\n\"cmd+d\" = \"explode\"\n",
            "[keybindings]\n\"hyper+d\" = \"copy\"\n",
            "[hotkey_window]\nkey = \"q\"\n",
            "[lamp]\nwarmth = nan\n",
            "[profiles.x]\ncommand = []\n",
            "[profiles.x]\nfont = { size = \"x\" }\n",
        ] {
            assert!(parse(bad, None).is_err(), "{bad:?} accepted");
        }
    }

    #[test]
    fn syntax_errors_are_located() {
        let d = err("[font]\nsize = = 3\n");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].line, 2);
        assert!(d[0].is_error());
        let d = parse_bytes(b"[font]\nfamily = \"\xff\"\n", Some(Path::new("/x.toml")))
            .expect_err("accepted");
        assert_eq!((d[0].line, d[0].column), (2, 11));
    }

    #[test]
    fn keybindings_parse() {
        let l = ok(
            "[keybindings]\n\"cmd+shift+d\" = \"split_right\"\n\"cmd+k\" = \"none\"\n\"shift+cmd+d\" = \"split_down\"\n",
        );
        assert_eq!(l.warnings.len(), 1, "{:?}", l.warnings);
        let eff = l.config.keybindings();
        assert_eq!(eff.get(&Chord::parse("cmd+k").unwrap()), None);
        assert!(eff.contains_key(&Chord::parse("cmd+shift+d").unwrap()));
    }

    #[test]
    fn missing_default_profile_warns() {
        let l = ok("[general]\ndefault_profile = \"work\"\n");
        assert_eq!(l.warnings.len(), 1);
        assert_eq!(l.warnings[0].line, 2);
        let l = ok("[general]\ndefault_profile = \"work\"\n[profiles.work]\n");
        assert!(l.warnings.is_empty());
    }

    #[test]
    fn oversized_input_is_rejected_fast() {
        let big = vec![b'#'; 2 * 1024 * 1024];
        let t = std::time::Instant::now();
        let d = parse_bytes(&big, Some(Path::new("/x.toml"))).expect_err("accepted");
        assert!(t.elapsed().as_secs() < 2);
        assert_eq!(d.len(), 1);
        assert!(d[0].is_error());
        assert_eq!(d[0].line, 0);
        let msg = d[0].to_string();
        assert!(msg.contains("/x.toml"), "{msg}");
        assert!(msg.contains("2097152") && msg.contains("1048576"), "{msg}");
        // Exactly the limit is still read.
        let edge = vec![b'#'; 1_048_576];
        assert!(parse_bytes(&edge, None).is_ok());
        assert!(parse_bytes(&vec![b'#'; 1_048_577], None).is_err());
    }

    #[test]
    fn oversized_file_is_rejected_without_reading_it_all() {
        let tmp = tempfile::Builder::new()
            .prefix("inkterm-cfg-big-")
            .tempdir()
            .unwrap();
        let dir = tmp.path();
        let path = dir.join("inkterm.toml");
        std::fs::write(&path, vec![b'#'; 3 * 1024 * 1024]).unwrap();
        for r in [load_file(&path), load_or_default(&path)] {
            let d = r.expect_err("accepted");
            assert!(d[0].to_string().contains("3145728"), "{}", d[0]);
        }
    }

    #[test]
    fn many_warnings_are_capped_and_fast() {
        use std::fmt::Write as _;
        let mut text = String::new();
        let mut n = 0;
        while text.len() + 16 < 1_048_576 {
            let _ = writeln!(text, "k{n} = 1");
            n += 1;
        }
        assert!(text.len() < 1_048_576);
        let t = std::time::Instant::now();
        let l = ok(&text);
        assert!(t.elapsed().as_secs() < 2, "{:?}", t.elapsed());
        assert_eq!(l.warnings.len(), 101);
        assert_eq!(
            l.warnings[100].message,
            format!("{} more warnings suppressed", n - 100)
        );
        assert_eq!(l.warnings[100].line, 0);
        // Kept warnings are the first 100 emitted, shown in file order.
        assert!(l.warnings[..100].windows(2).all(|w| w[0].line <= w[1].line));
        assert!(
            l.warnings[..100]
                .iter()
                .all(|d| d.line >= 1 && d.column == 1)
        );
    }

    #[test]
    fn warning_positions_with_crlf_and_multibyte() {
        let l = ok("# \u{e9}\u{4e2d}\r\nbad = 1\r\n[font]\r\n\"\u{e9}\" = 1\r\n  zzz = 2\r\n");
        let w: Vec<_> = l.warnings.iter().map(|d| (d.line, d.column)).collect();
        assert_eq!(w, vec![(2, 1), (4, 1), (5, 3)]);
    }

    #[test]
    fn lamp_bottom_half_angle_and_tilt() {
        let l = ok("");
        assert!((l.config.lamp.bottom.half_angle - 56.0).abs() < f32::EPSILON);
        assert!(l.config.lamp.bottom.tilt.abs() < f32::EPSILON);
        let l = ok("[lamp.bottom]\nhalf_angle = 24\ntilt = -12.5\n");
        assert!(l.warnings.is_empty(), "{:?}", l.warnings);
        assert!((l.config.lamp.bottom.half_angle - 24.0).abs() < f32::EPSILON);
        assert!((l.config.lamp.bottom.tilt + 12.5).abs() < f32::EPSILON);
        let l = ok("[lamp.bottom]\nhalf_angle = 10\ntilt = -45\n");
        assert_eq!(l.warnings.len(), 2, "{:?}", l.warnings);
        assert_eq!((l.warnings[0].line, l.warnings[1].line), (2, 3));
        assert!((l.config.lamp.bottom.half_angle - 20.0).abs() < f32::EPSILON);
        assert!((l.config.lamp.bottom.tilt + 30.0).abs() < f32::EPSILON);
    }

    #[test]
    fn non_regular_files_are_rejected_without_blocking() {
        let tmp = tempfile::Builder::new()
            .prefix("inkterm-cfg-fifo-")
            .tempdir()
            .unwrap();
        let dir = tmp.path();
        let fifo = dir.join("inkterm.toml");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        let (tx, rx) = std::sync::mpsc::channel();
        let paths = [fifo.clone(), std::path::PathBuf::from("/dev/zero")];
        std::thread::spawn(move || {
            for p in &paths {
                let _ = tx.send((load_file(p), load_or_default(p)));
            }
        });
        for _ in 0..2 {
            let (a, b) = rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("blocked");
            for r in [a, b] {
                let d = r.expect_err("accepted");
                assert!(d[0].to_string().contains("not a regular file"), "{}", d[0]);
            }
        }
    }

    #[test]
    fn effects_defaults_and_values() {
        let d = &parse("", None).unwrap().config.effects;
        assert!(d.enabled && d.sound);
        assert_eq!((d.gravity, d.restitution, d.jitter), (2400.0, 0.42, 0.20));
        assert_eq!((d.friction, d.stagger, d.duration), (0.86, 0.24, 2.6));
        assert_eq!((d.fade, d.max_glyphs), (0.6, 4000));
        let l = parse(
            "[effects]\nenabled = false\ngravity = 1000\nduration = 3.0\nfade = 1.0\n\
             max_glyphs = 500\nsound = false\n",
            None,
        )
        .unwrap();
        let e = &l.config.effects;
        assert!(l.warnings.is_empty(), "{:?}", l.warnings);
        assert!(!e.enabled && !e.sound);
        assert_eq!(
            (e.gravity, e.duration, e.fade, e.max_glyphs),
            (1000.0, 3.0, 1.0, 500)
        );
    }

    #[test]
    fn effects_numbers_are_clamped_and_types_rejected() {
        let l = parse(
            "[effects]\ngravity = 1\nrestitution = 2.0\njitter = 9\nfriction = -1\n\
             stagger = 5\nduration = 99\nmax_glyphs = 5\n",
            None,
        )
        .unwrap();
        let e = &l.config.effects;
        assert_eq!((e.gravity, e.restitution, e.jitter), (200.0, 0.95, 0.5));
        assert_eq!(
            (e.friction, e.stagger, e.duration, e.max_glyphs),
            (0.0, 1.0, 5.0, 100)
        );
        assert_eq!(l.warnings.len(), 7, "{:?}", l.warnings);
        assert!(parse("[effects]\nenabled = 1\n", None).is_err());
        assert!(parse("[effects]\ngravity = \"high\"\n", None).is_err());
    }

    #[test]
    fn effects_fade_longer_than_duration_is_clamped_with_a_warning() {
        let l = parse("[effects]\nduration = 1.0\nfade = 2.0\n", None).unwrap();
        assert_eq!(l.config.effects.fade, 1.0);
        assert_eq!(l.warnings.len(), 1, "{:?}", l.warnings);
        assert_eq!(l.warnings[0].line, 3);
        // A short duration with the default fade is clamped as well (fade not in the file).
        let l = parse("[effects]\nduration = 0.5\n", None).unwrap();
        assert_eq!(l.config.effects.fade, 0.5);
    }

    #[test]
    fn effects_is_global_only() {
        assert!(!crate::schema::PROFILE_SECTIONS.contains(&"effects"));
        let l = parse(
            "[profiles.work]\ncommand = [\"/bin/sh\"]\n[profiles.work.effects]\nenabled = false\n",
            None,
        );
        let ok = match &l {
            Ok(l) => !l.warnings.is_empty() && l.config.effects.enabled,
            Err(d) => !d.is_empty(),
        };
        assert!(ok, "{l:?}");
    }

    #[test]
    fn sound_pack_default_values_and_unknown_value() {
        use crate::schema::SoundPack;
        assert_eq!(
            parse("", None).unwrap().config.sound.pack,
            SoundPack::Mechanical,
            "D178: default mechanical"
        );
        for (v, want) in [
            ("mechanical", SoundPack::Mechanical),
            ("typewriter", SoundPack::Typewriter),
        ] {
            let l = parse(&format!("[sound]\npack = \"{v}\"\n"), None).unwrap();
            assert!(l.warnings.is_empty(), "{:?}", l.warnings);
            assert_eq!(l.config.sound.pack, want);
        }
        let d = err("[sound]\npack = \"clicky\"\n");
        assert_eq!(
            (d[0].line, d[0].message.as_str()),
            (
                2,
                "`sound.pack`: invalid value \"clicky\" (expected one of: mechanical, typewriter)"
            )
        );
        assert!(parse("[sound]\npack = 1\n", None).is_err());
    }

    #[test]
    fn sound_pack_is_global_only_and_bad_value_keeps_last_good() {
        use crate::schema::SoundPack;
        assert!(!crate::schema::PROFILE_SECTIONS.contains(&"sound"));
        let mut live = crate::LiveConfig::new(parse("[sound]\npack = \"typewriter\"\n", None));
        assert_eq!(live.config().sound.pack, SoundPack::Typewriter);
        assert!(!live.apply(parse("[sound]\npack = \"clicky\"\n", None)));
        assert_eq!(live.config().sound.pack, SoundPack::Typewriter);
        assert!(live.banner()[0].is_error());
        assert!(live.apply(parse("[sound]\npack = \"mechanical\"\n", None)));
        assert_eq!(live.config().sound.pack, SoundPack::Mechanical);
    }
}
