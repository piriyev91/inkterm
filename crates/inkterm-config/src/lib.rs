//! Configuration schema, defaults, validation and live reload (SPEC 7, FR-CFG-1..3).
//!
//! - [`schema`]: typed tables of SPEC 7 whose defaults equal the implemented defaults, and the
//!   field table that drives validation, profiles and the default file.
//! - [`parse()`]: TOML text -> [`Config`] with located warnings (clamped numbers, unknown keys),
//!   or the located errors that reject the whole file (wrong type, invalid enum value).
//! - [`Config::resolve`]: profiles (FR-CFG-2).
//! - [`cli`]: the command line as the last layer of the settings table ([`Config::resolve_layered`]).
//! - [`default_config_toml`]: the fully commented default file (FR-CFG-3).
//! - [`ConfigWatcher`] / [`LiveConfig`]: debounced live reload keeping the last good config.
//! - [`keys`]: chords, the action list of SPEC 6 and the default bindings.
//!
//! No windowing, GPU or `AppKit` types: the app converts these values into its own.
#![forbid(unsafe_code)]

pub mod cli;
pub mod diag;
pub mod edit;
pub mod hosts;
pub mod keys;
mod parse;
mod path;
pub mod profile;
pub mod rows;
pub mod schema;
pub mod settings;
pub mod store;
mod template;
mod watch;

pub use cli::CliLayer;
pub use diag::{Diagnostic, Severity};
pub use keys::{Action, Binding, Chord, list_actions};
pub use parse::{
    LoadResult, Loaded, MAX_CONFIG_BYTES, load_file, load_or_default, out_of_range_message, parse,
};
pub use path::{config_path_from, create_default_file, default_config_path};
pub use profile::{Profile, Resolved, UnknownProfile};
pub use schema::Config;
pub use template::default_config_toml;
pub use watch::{ConfigWatcher, DEBOUNCE, LiveConfig, WatchNote};

/// The text of a file beside the config (`hosts.toml`), read with the same limits; `None` when there
/// is no such file.
///
/// # Errors
/// It cannot be read, is too large, or is not UTF-8.
pub fn read_text(path: &std::path::Path) -> std::io::Result<Option<String>> {
    match parse::read_capped(path) {
        Ok((_, size)) if size > MAX_CONFIG_BYTES => {
            Err(std::io::Error::other("the file is too large"))
        }
        Ok((bytes, _)) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| std::io::Error::other("the file is not UTF-8")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_round_trips_to_the_defaults() {
        let text = default_config_toml();
        let loaded = parse(&text, None).expect("default file rejected");
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.config, Config::default());
    }

    #[test]
    fn default_file_snapshot() {
        insta::assert_snapshot!(default_config_toml());
    }

    #[test]
    fn commented_examples_are_valid() {
        // Uncommenting every example of the default file (except the `...` palette
        // placeholder) still parses without errors.
        let text: String = default_config_toml()
            .lines()
            .map(|l| match l.strip_prefix("# ") {
                Some(rest)
                    if rest.split_once(" = ").is_some_and(|(k, _)| {
                        k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                    }) && !rest.contains("...") =>
                {
                    rest.to_owned()
                }
                _ => l.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        if let Err(d) = parse(&text, None) {
            panic!("{d:#?}");
        }
    }
}
