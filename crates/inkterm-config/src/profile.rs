//! Profiles (FR-CFG-2): named override sets resolved over the base configuration.

use std::collections::BTreeMap;
use std::fmt;

use crate::schema::{Config, Field, Val};

/// One validated key of a profile.
#[derive(Debug, Clone)]
pub struct Override {
    /// The overridden key.
    pub field: &'static Field,
    /// Its value (type-checked and clamped).
    pub value: Val,
}

impl PartialEq for Override {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.field, other.field) && self.value == other.value
    }
}

/// `[profiles.NAME]`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Profile {
    /// Program and arguments instead of the login shell.
    pub command: Option<Vec<String>>,
    /// Working directory (`~` is expanded by the caller).
    pub cwd: Option<String>,
    /// Extra environment variables.
    pub env: BTreeMap<String, String>,
    /// Keys of `[appearance] [lamp] [lamp.bottom] [paper] [ink] [colors] [font] [cursor]
    /// [scrollback]`, in file order.
    pub overrides: Vec<Override>,
}

/// The effective settings of one profile.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    /// Name of the resolved profile.
    pub profile: String,
    /// Base configuration with the default profile's and this profile's overrides applied.
    pub config: Config,
    /// Program and arguments; `None` = login shell.
    pub command: Option<Vec<String>>,
    /// Working directory; `None` = the caller's choice (inherit or home).
    pub cwd: Option<String>,
    /// Extra environment (default profile's entries, then this profile's).
    pub env: BTreeMap<String, String>,
}

/// `--profile NAME` names no profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownProfile(pub String);

impl fmt::Display for UnknownProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no profile named {:?}", self.0)
    }
}

impl std::error::Error for UnknownProfile {}

impl Profile {
    fn apply(&self, r: &mut Resolved) {
        for o in &self.overrides {
            (o.field.set)(&mut r.config, o.value.clone());
        }
        if let Some(c) = &self.command {
            r.command = Some(c.clone());
        }
        if let Some(c) = &self.cwd {
            r.cwd = Some(c.clone());
        }
        r.env
            .extend(self.env.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
}

impl Config {
    /// Effective settings of profile `name` (`None` = `general.default_profile`): the base
    /// config, then `[profiles.default]`, then the named profile.
    ///
    /// # Errors
    /// `name` is given and is neither `default` nor a defined profile. A missing
    /// `general.default_profile` is not an error here (the load already warned); it falls
    /// back to `default`.
    pub fn resolve(&self, name: Option<&str>) -> Result<Resolved, UnknownProfile> {
        let wanted = match name {
            Some(n) => {
                if n != "default" && !self.profiles.contains_key(n) {
                    return Err(UnknownProfile(n.to_owned()));
                }
                n
            }
            None if self.profiles.contains_key(&self.general.default_profile) => {
                &self.general.default_profile
            }
            None => "default",
        };
        let mut base = self.clone();
        base.profiles = BTreeMap::new();
        let mut r = Resolved {
            profile: wanted.to_owned(),
            config: base,
            command: None,
            cwd: None,
            env: BTreeMap::new(),
        };
        if let Some(p) = self.profiles.get("default") {
            p.apply(&mut r);
        }
        if wanted != "default"
            && let Some(p) = self.profiles.get(wanted)
        {
            p.apply(&mut r);
        }
        r.config.profiles.clone_from(&self.profiles);
        Ok(r)
    }

    /// Profile names for the "New tab / window with profile" menu (`default` first).
    #[must_use]
    pub fn profile_names(&self) -> Vec<&str> {
        let mut names = vec!["default"];
        names.extend(
            self.profiles
                .keys()
                .map(String::as_str)
                .filter(|n| *n != "default"),
        );
        names
    }
}
