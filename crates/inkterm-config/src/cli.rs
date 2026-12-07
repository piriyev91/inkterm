//! The command line as a layer of the settings table (refactor step 4).
//!
//! [`FLAGS`] names, for every command-line flag that sets a configuration key, the key and how
//! the flag's value is read; the value's range and names come from the key's row of
//! [`schema::FIELDS`]. A [`CliLayer`] holds the values the user gave, in the order given.
//! [`Config::resolve_layered`] applies them over the resolved profile, so the precedence is:
//! defaults, the file, `[profiles.default]`, the named profile, the command line.
//!
//! Flags that set no configuration key (measurement, look candidates) stay in the app's parser.

use std::collections::BTreeSet;

use crate::profile::{Resolved, UnknownProfile};
use crate::schema::{self, Config, Kind, Val};

/// How a flag reads its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Take {
    /// The next argument, as text.
    Text,
    /// The next argument, a number inside the key's range.
    Float,
    /// The next argument, a whole number from 0 to 65535 inside the key's range.
    Int,
    /// The next argument, whole seconds. Any `u64` is accepted and no range applies; a value
    /// above `u32::MAX` is stored as `u32::MAX`.
    Seconds,
    /// The next argument, one of the key's names or an alias of the flag.
    Name,
    /// The next argument, `on` or `off`.
    OnOff,
    /// No argument: the key becomes `true`.
    True,
    /// No argument: the key becomes this name.
    Fixed(&'static str),
}

/// One command-line flag that sets a configuration key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    /// The flag as typed (`"--font-size"`).
    pub name: &'static str,
    /// Table of the key (`"lamp.bottom"` for the nested table).
    pub section: &'static str,
    /// Key.
    pub key: &'static str,
    /// How the value is read.
    pub take: Take,
    /// What the flag needs, for the message `--font needs a family`.
    pub need: &'static str,
    /// Extra names a [`Take::Name`] flag accepts, as `(typed, stored)`.
    pub aliases: &'static [(&'static str, &'static str)],
}

const fn entry(name: &'static str, section: &'static str, key: &'static str, take: Take) -> Flag {
    Flag {
        name,
        section,
        key,
        take,
        need: "a value",
        aliases: &[],
    }
}

/// Every flag that sets a configuration key (26 rows), in the order in which the app listed
/// them before the table moved here.
pub static FLAGS: &[Flag] = &[
    Flag {
        name: "--font",
        section: "font",
        key: "family",
        take: Take::Text,
        need: "a family",
        aliases: &[],
    },
    entry("--font-size", "font", "size", Take::Float),
    entry("--font-weight", "font", "weight", Take::Name),
    entry("--font-embolden", "font", "embolden", Take::Float),
    entry("--cols", "window", "columns", Take::Int),
    entry("--rows", "window", "rows", Take::Int),
    entry("--hold", "general", "on_exit", Take::Fixed("hold")),
    entry("--close", "general", "on_exit", Take::Fixed("close")),
    entry("--desk-margin", "window", "desk_margin", Take::Float),
    entry("--theme", "appearance", "theme", Take::Name),
    entry("--scheme", "appearance", "scheme", Take::Name),
    entry("--follow-system", "appearance", "follow_system", Take::True),
    entry("--plain", "appearance", "plain", Take::True),
    entry("--vignette", "appearance", "vignette", Take::Float),
    entry("--ink-style", "ink", "style", Take::Name),
    entry("--colors", "colors", "mode", Take::Name),
    entry("--cursor-skin", "cursor", "skin", Take::Name),
    entry("--lamp", "lamp", "enabled", Take::OnOff),
    entry("--lamp-model", "lamp", "model", Take::Name),
    Flag {
        name: "--lamp-gates",
        section: "lamp.bottom",
        key: "gates",
        take: Take::Name,
        need: "a value",
        aliases: &[("off", "mock")],
    },
    entry("--lamp-floor", "lamp.bottom", "floor", Take::Float),
    entry("--lamp-follow-ms", "lamp", "follow_ms", Take::Float),
    entry(
        "--copy-on-select",
        "selection",
        "copy_on_select",
        Take::OnOff,
    ),
    entry("--bell-audio", "bell", "audio", Take::OnOff),
    entry("--cursor-blink", "cursor", "blink", Take::OnOff),
    entry(
        "--cursor-blink-timeout",
        "cursor",
        "blink_timeout_s",
        Take::Seconds,
    ),
];

/// The flag named `name` (`"--font-size"`).
#[must_use]
pub fn flag(name: &str) -> Option<&'static Flag> {
    FLAGS.iter().find(|f| f.name == name)
}

/// One value given on the command line.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The flag as typed.
    pub flag: &'static str,
    /// Table of the key.
    pub section: &'static str,
    /// Key.
    pub key: &'static str,
    /// The value, already checked against the key's kind and range.
    pub value: Val,
}

/// The command-line layer: the values of the flags of [`FLAGS`] that were given, in the order
/// given. A later entry of the same key wins.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CliLayer {
    entries: Vec<Entry>,
}

impl CliLayer {
    /// Reads the value of `flag` from `args` (the arguments after the flag) and records it.
    ///
    /// # Errors
    /// The message the command line prints: a missing value, a value that is not a number, a
    /// number outside the key's range, or a name the key does not have.
    pub fn take(
        &mut self,
        flag: &'static Flag,
        args: &mut impl Iterator<Item = String>,
    ) -> Result<(), String> {
        let name = flag.name;
        let kind = schema::field(flag.section, flag.key).map(|f| f.kind);
        let mut next = || {
            args.next()
                .ok_or_else(|| format!("{name} needs {}", flag.need))
        };
        let value = match flag.take {
            Take::Text => Val::Str(next()?),
            Take::Float => {
                let v = next()?;
                let x: f32 = v
                    .parse()
                    .map_err(|_| format!("{name}: not a valid number: {v:?}"))?;
                if let Some(Kind::Float { min, max }) = kind
                    && !(min..=max).contains(&x)
                {
                    return Err(format!("{name} must be between {min} and {max}"));
                }
                Val::Float(x)
            }
            Take::Int => {
                let v = next()?;
                let n: u16 = v
                    .parse()
                    .map_err(|_| format!("{name}: not a valid number: {v:?}"))?;
                let n = i64::from(n);
                if let Some(Kind::Int { min, max }) = kind
                    && !(min..=max).contains(&n)
                {
                    return Err(format!("{name} must be between {min} and {max}"));
                }
                Val::Int(n)
            }
            Take::Seconds => {
                let v = next()?;
                let secs: u64 = v
                    .parse()
                    .map_err(|_| format!("{name}: not a valid number: {v:?}"))?;
                Val::Int(i64::from(u32::try_from(secs).unwrap_or(u32::MAX)))
            }
            Take::Name => {
                let v = next()?;
                let stored = flag
                    .aliases
                    .iter()
                    .find(|(typed, _)| *typed == v)
                    .map_or(v.as_str(), |(_, stored)| *stored);
                match kind {
                    Some(Kind::Enum(names)) if names.contains(&stored) => {
                        Val::Str(stored.to_owned())
                    }
                    _ => return Err(format!("{name}: unknown value {v:?}")),
                }
            }
            Take::OnOff => {
                let v = next()?;
                match v.as_str() {
                    "on" => Val::Bool(true),
                    "off" => Val::Bool(false),
                    _ => return Err(format!("{name}: unknown value {v:?}")),
                }
            }
            Take::True => Val::Bool(true),
            Take::Fixed(stored) => Val::Str(stored.to_owned()),
        };
        self.entries.push(Entry {
            flag: name,
            section: flag.section,
            key: flag.key,
            value,
        });
        Ok(())
    }

    /// The values given, in the order given.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Whether a flag gave the key `path` (`"font.size"`, `"lamp.bottom.floor"`).
    #[must_use]
    pub fn pins(&self, path: &str) -> bool {
        self.entries.iter().any(|e| {
            path.strip_prefix(e.section)
                .and_then(|rest| rest.strip_prefix('.'))
                == Some(e.key)
        })
    }

    /// The paths of the keys the flags gave (`"font.size"`).
    #[must_use]
    pub fn keys(&self) -> BTreeSet<String> {
        self.entries
            .iter()
            .map(|e| format!("{}.{}", e.section, e.key))
            .collect()
    }

    /// Writes the values over `config`, in the order given.
    pub fn apply(&self, config: &mut Config) {
        for e in &self.entries {
            if let Some(f) = schema::field(e.section, e.key) {
                (f.set)(config, e.value.clone());
            }
        }
    }
}

impl Config {
    /// [`Config::resolve`], then the command line over the resolved profile.
    ///
    /// # Errors
    /// As [`Config::resolve`].
    pub fn resolve_layered(
        &self,
        name: Option<&str>,
        cli: &CliLayer,
    ) -> Result<Resolved, UnknownProfile> {
        let mut r = self.resolve(name)?;
        cli.apply(&mut r.config);
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(args: &[&str]) -> Result<CliLayer, String> {
        let mut l = CliLayer::default();
        let mut it = args.iter().map(|s| (*s).to_owned());
        while let Some(arg) = it.next() {
            let f = flag(&arg).unwrap_or_else(|| panic!("{arg}: not a flag of the table"));
            l.take(f, &mut it)?;
        }
        Ok(l)
    }

    #[test]
    fn every_flag_names_a_field_of_a_fitting_kind() {
        let mut seen = BTreeSet::new();
        for f in FLAGS {
            assert!(seen.insert(f.name), "duplicate {}", f.name);
            let field = schema::field(f.section, f.key)
                .unwrap_or_else(|| panic!("{}: no such key", f.name));
            let fits = match (f.take, field.kind) {
                (Take::Text, Kind::Str)
                | (Take::Float, Kind::Float { .. })
                | (Take::Int | Take::Seconds, Kind::Int { .. })
                | (Take::Name, Kind::Enum(_))
                | (Take::OnOff | Take::True, Kind::Bool) => true,
                (Take::Fixed(stored), Kind::Enum(names)) => names.contains(&stored),
                _ => false,
            };
            assert!(
                fits,
                "{}: {:?} does not fit {:?}",
                f.name, f.take, field.kind
            );
            for (typed, stored) in f.aliases {
                let Kind::Enum(names) = field.kind else {
                    panic!("{}: an alias needs an enum key", f.name);
                };
                assert!(names.contains(stored), "{}: alias target {stored}", f.name);
                assert!(
                    !names.contains(typed),
                    "{}: alias {typed} is a name",
                    f.name
                );
            }
            if let (Take::Int, Kind::Int { min, max }) = (f.take, field.kind) {
                assert!(
                    min >= 0 && max <= i64::from(u16::MAX),
                    "{}: the range does not fit a u16",
                    f.name
                );
            }
        }
    }

    #[test]
    fn flags_pin_the_keys_of_the_old_table() {
        // The table `given_keys` of the app before step 4, in its order.
        const OLD: [(&str, &str); 26] = [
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
        let now: Vec<(String, String)> = FLAGS
            .iter()
            .map(|f| (f.name.to_owned(), format!("{}.{}", f.section, f.key)))
            .collect();
        let old: Vec<(String, String)> = OLD
            .iter()
            .map(|(f, k)| ((*f).to_owned(), (*k).to_owned()))
            .collect();
        assert_eq!(now, old);
    }

    #[test]
    fn values_are_taken_and_applied_in_order() {
        let l = layer(&[
            "--font",
            "Menlo",
            "--font-size",
            "12",
            "--cols",
            "120",
            "--hold",
            "--close",
            "--theme",
            "daylight",
            "--lamp-gates",
            "off",
            "--lamp",
            "off",
            "--plain",
            "--vignette",
            "0.25",
            "--cursor-blink-timeout",
            "30",
        ])
        .unwrap();
        assert_eq!(l.entries().len(), 11);
        let mut c = Config::default();
        l.apply(&mut c);
        assert_eq!(c.font.family, "Menlo");
        assert_eq!(c.font.size.to_bits(), 12.0_f32.to_bits());
        assert_eq!(c.window.columns, 120);
        assert_eq!(
            c.general.on_exit,
            schema::OnExit::Close,
            "the later flag wins"
        );
        assert_eq!(c.appearance.theme, schema::Theme::Daylight);
        assert_eq!(
            c.lamp.bottom.gates,
            schema::BottomGates::Mock,
            "off is an alias of mock"
        );
        assert_eq!(c.lamp.enabled, Some(false));
        assert!(c.appearance.plain);
        assert_eq!(
            c.appearance.vignette.map(f32::to_bits),
            Some(0.25_f32.to_bits())
        );
        assert_eq!(c.cursor.blink_timeout_s, 30);
    }

    #[test]
    fn error_messages_are_the_old_ones() {
        let cases: [(&[&str], &str); 20] = [
            (&["--font"], "--font needs a family"),
            (&["--font-size"], "--font-size needs a value"),
            (
                &["--font-size", "big"],
                "--font-size: not a valid number: \"big\"",
            ),
            (
                &["--font-size", "3"],
                "--font-size must be between 4 and 96",
            ),
            (
                &["--font-size", "nan"],
                "--font-size must be between 4 and 96",
            ),
            (
                &["--font-weight", "heavy"],
                "--font-weight: unknown value \"heavy\"",
            ),
            (
                &["--font-embolden", "2"],
                "--font-embolden must be between 0 and 1",
            ),
            (&["--cols", "1"], "--cols must be between 2 and 1000"),
            (
                &["--cols", "70000"],
                "--cols: not a valid number: \"70000\"",
            ),
            (&["--rows", "501"], "--rows must be between 1 and 500"),
            (
                &["--desk-margin", "41"],
                "--desk-margin must be between 0 and 40",
            ),
            (&["--theme"], "--theme needs a value"),
            (&["--theme", "dark"], "--theme: unknown value \"dark\""),
            (&["--vignette", "1.5"], "--vignette must be between 0 and 1"),
            (&["--lamp", "maybe"], "--lamp: unknown value \"maybe\""),
            (
                &["--lamp-gates", "none"],
                "--lamp-gates: unknown value \"none\"",
            ),
            (
                &["--lamp-floor", "-0.1"],
                "--lamp-floor must be between 0 and 1",
            ),
            (
                &["--lamp-follow-ms", "401"],
                "--lamp-follow-ms must be between 0 and 400",
            ),
            (
                &["--cursor-blink", "yes"],
                "--cursor-blink: unknown value \"yes\"",
            ),
            (
                &["--cursor-blink-timeout", "-1"],
                "--cursor-blink-timeout: not a valid number: \"-1\"",
            ),
        ];
        for (args, message) in cases {
            assert_eq!(layer(args), Err(message.to_owned()), "{args:?}");
        }
    }

    #[test]
    fn seconds_saturate_at_u32_max() {
        let value = |text: &str| {
            layer(&["--cursor-blink-timeout", text]).unwrap().entries()[0]
                .value
                .clone()
        };
        assert_eq!(value("0"), Val::Int(0));
        assert_eq!(
            value("100000"),
            Val::Int(100_000),
            "above the key's range: kept"
        );
        assert_eq!(value("4294967295"), Val::Int(i64::from(u32::MAX)));
        assert_eq!(value("4294967296"), Val::Int(i64::from(u32::MAX)));
    }

    #[test]
    fn resolve_layered_puts_flags_over_the_profile() {
        let file = crate::parse("[font]\nsize = 18\n[profiles.big.font]\nsize = 22\n", None)
            .expect("a valid file")
            .config;
        let none = CliLayer::default();
        let given = layer(&["--font-size", "12"]).unwrap();
        let size = |name: Option<&str>, l: &CliLayer| -> u32 {
            file.resolve_layered(name, l)
                .unwrap()
                .config
                .font
                .size
                .to_bits()
        };
        assert_eq!(size(None, &none), 18.0_f32.to_bits(), "the file");
        assert_eq!(size(Some("big"), &none), 22.0_f32.to_bits(), "the profile");
        assert_eq!(
            size(None, &given),
            12.0_f32.to_bits(),
            "the flag over the file"
        );
        assert_eq!(
            size(Some("big"), &given),
            12.0_f32.to_bits(),
            "the flag over the profile"
        );
        assert!(file.resolve_layered(Some("missing"), &given).is_err());
        let defaults = Config::default().resolve_layered(None, &none).unwrap();
        assert_eq!(defaults.config.font.size.to_bits(), 15.0_f32.to_bits());
    }

    #[test]
    fn pins_and_keys() {
        let l = layer(&["--lamp-floor", "0.5", "--lamp", "on", "--hold"]).unwrap();
        for path in ["lamp.bottom.floor", "lamp.enabled", "general.on_exit"] {
            assert!(l.pins(path), "{path}");
        }
        for path in ["lamp.bottom.gates", "lamp.bottom", "lamp", "font.size", ""] {
            assert!(!l.pins(path), "{path}");
        }
        let keys: Vec<String> = l.keys().into_iter().collect();
        assert_eq!(
            keys,
            ["general.on_exit", "lamp.bottom.floor", "lamp.enabled"]
        );
    }

    #[test]
    fn an_empty_layer_changes_nothing() {
        let l = CliLayer::default();
        assert!(l.entries().is_empty());
        assert!(l.keys().is_empty());
        assert!(!l.pins("font.size"));
        let mut c = Config::default();
        l.apply(&mut c);
        assert_eq!(c, Config::default());
        let plain = Config::default().resolve(None).unwrap();
        let layered = Config::default().resolve_layered(None, &l).unwrap();
        assert_eq!(layered.config, plain.config);
        assert_eq!(layered.profile, plain.profile);
    }
}
