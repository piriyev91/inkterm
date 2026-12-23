//! The fully commented default config file, generated from the schema (FR-CFG-3): printed by
//! `inkterm --print-default-config` and written when "Settings..." finds no file.

use std::fmt::Write as _;

use crate::keys::default_bindings;
use crate::schema::{Config, FIELDS, Kind, SECTIONS, Val};

/// TOML basic string with escapes.
fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A value as TOML source.
fn render(v: &Val) -> String {
    match v {
        Val::None => String::new(),
        Val::Bool(b) => b.to_string(),
        Val::Int(i) => i.to_string(),
        Val::Float(f) => {
            let s = format!("{f}");
            if s.contains(['.', 'e', 'E']) || s.contains("inf") || s.contains("NaN") {
                s
            } else {
                format!("{s}.0")
            }
        }
        Val::Str(s) => quote(s),
        Val::List(l) => {
            let items: Vec<String> = l.iter().map(|s| quote(s)).collect();
            format!("[{}]", items.join(", "))
        }
    }
}

fn kind_note(kind: Kind) -> Option<String> {
    let show = |x: f32| format!("{x}");
    match kind {
        Kind::Int { min, max } => Some(format!("Range {min}..{max}.")),
        Kind::Float { min, max } => Some(format!("Range {}..{}.", show(min), show(max))),
        Kind::Enum(names) => Some(format!("One of: {}.", names.join(" | "))),
        _ => None,
    }
}

/// Width of comment text (after `# `).
const WRAP: usize = 92;

/// Writes `text` as `# ` comment lines, keeping its line breaks and wrapping longer lines at
/// word boundaries.
fn comment(out: &mut String, text: &str) {
    for line in text.lines() {
        if line.is_empty() {
            out.push_str("#\n");
            continue;
        }
        let mut current = String::new();
        for word in line.split(' ') {
            if !current.is_empty() && current.len() + 1 + word.len() > WRAP {
                let _ = writeln!(out, "# {current}");
                current.clear();
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        let _ = writeln!(out, "# {current}");
    }
}

const HEADER: &str = "\
Inkterm configuration (SPEC 7).

Location: $XDG_CONFIG_HOME/inkterm/inkterm.toml, else ~/.config/inkterm/inkterm.toml
(`inkterm --config PATH` selects another file). Every key is optional: this file lists
each key with its default. Changes apply live (200 ms after saving). A numeric value outside
its range is clamped with a warning; a wrong type or an unknown name rejects the whole file
and the last good configuration stays active; unknown keys are ignored with a warning.";

/// The default config file: every key of SPEC 7 with its default and a comment. Parsing it
/// yields exactly [`Config::default`].
#[must_use]
pub fn default_config_toml() -> String {
    let defaults = Config::default();
    let mut out = String::new();
    comment(&mut out, HEADER);
    for (section, doc) in SECTIONS {
        out.push('\n');
        comment(&mut out, doc);
        let _ = writeln!(out, "[{section}]");
        for f in FIELDS.iter().filter(|f| f.section == *section) {
            let mut text = f.doc.to_owned();
            if let Some(note) = kind_note(f.kind) {
                text.push(' ');
                text.push_str(&note);
            }
            comment(&mut out, &text);
            match ((f.get)(&defaults), f.example) {
                (Val::None, Some(example)) => {
                    let _ = writeln!(out, "# {} = {example}", f.key);
                }
                (v, _) => {
                    let _ = writeln!(out, "{} = {}", f.key, render(&v));
                }
            }
        }
    }
    out.push('\n');
    comment(
        &mut out,
        "Key bindings: \"chord\" = \"action\" (SPEC 6). Modifiers cmd, ctrl, opt, shift; keys are\n\
         characters or names (enter, tab, escape, space, backspace, delete, up, down, left,\n\
         right, home, end, page_up, page_down, f1..f20, grave, plus, ...). \"none\" removes a\n\
         default binding. `inkterm --list-actions` lists the actions. The defaults:",
    );
    out.push_str("[keybindings]\n");
    for (chord, action) in default_bindings() {
        let _ = writeln!(out, "# {} = {}", quote(chord), quote(action.name()));
    }
    out.push('\n');
    comment(
        &mut out,
        "Profiles (FR-CFG-2): named override sets. `default` applies to every window; another\n\
         profile is chosen with `--profile NAME`, the menu or general.default_profile, and is\n\
         applied over `default`. A profile may set command, cwd, env and the tables\n\
         [appearance] [lamp] [lamp.bottom] [paper] [background] [ink] [colors] [font] [cursor]\n\
         [scrollback] nested under it, for example [profiles.work.font] or [profiles.work.lamp.bottom].",
    );
    out.push_str("[profiles.default]\n");
    out.push_str("# command = [\"/bin/zsh\", \"-l\"]\n");
    out.push_str("# cwd = \"~\"\n");
    out.push_str("# env = { KEY = \"value\" }\n");
    out.push_str("# font = { size = 16.0 }\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_escapes() {
        assert_eq!(quote(" \t\"'`"), r#"" \t\"'`""#);
        assert_eq!(quote("a\\b\u{1}"), r#""a\\b\u0001""#);
    }

    #[test]
    fn floats_keep_a_decimal_point() {
        assert_eq!(render(&Val::Float(60.0)), "60.0");
        assert_eq!(render(&Val::Float(0.015)), "0.015");
    }
}
