//! Format-preserving edits of config text for the Settings window (FR-SET-3, D156).
//!
//! The text goes in and the new text comes out; nothing here touches the file system.
//!
//! - **An existing key** is replaced by splicing the new value over the old value's source span:
//!   the key, the whitespace around the value, a trailing comment and every other byte stay.
//! - **A new key** goes into the table in the form that table already has in the file: at the end
//!   of a `[table]`, as a new entry of an inline table (`window = { columns = 100 }`), or as a
//!   dotted key beside the existing dotted keys (`lamp.bottom.edge = 8`). A table that exists in
//!   no form is appended at the end of the file as `[table]`.
//! - **Removing a key** deletes its own line (with its trailing comment) only; the comment lines
//!   above it stay. A key that shares its line (inline table member) goes through `toml_edit`.
//!
//! Values are built as `toml_edit` values and printed by it, so a string cannot inject TOML.

use std::fmt;
use toml_edit::{
    Array, Document, DocumentMut, InlineTable, Item, Table, TableLike, Value as TomlValue,
};

use crate::schema::Val;

/// Why an edit was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The text is not TOML (`toml_edit`'s message, with position).
    Syntax(String),
    /// A table on the way is not a table (`[[array]]`, or a value where a table is needed).
    Shape(String),
    /// The value cannot be written (`Val::None`).
    Value,
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(m) => write!(f, "not valid TOML: {m}"),
            Self::Shape(m) => write!(f, "cannot edit: {m}"),
            Self::Value => f.write_str("no value to write"),
        }
    }
}

impl std::error::Error for EditError {}

/// A schema value as a `toml_edit` value. A float is the shortest decimal of its `f32` (`0.1`,
/// never `0.10000000149`).
fn toml_value(val: &Val) -> Result<TomlValue, EditError> {
    Ok(match val {
        Val::None => return Err(EditError::Value),
        Val::Bool(b) => TomlValue::from(*b),
        Val::Int(i) => TomlValue::from(*i),
        Val::Float(x) => TomlValue::from(shortest(*x)),
        Val::Str(s) => TomlValue::from(s.as_str()),
        Val::List(items) => {
            let mut a = Array::new();
            for i in items {
                a.push(i.as_str());
            }
            TomlValue::Array(a)
        }
    })
}

/// The `f64` whose shortest decimal text equals the shortest decimal text of `x`.
fn shortest(x: f32) -> f64 {
    x.to_string().parse().unwrap_or_else(|_| f64::from(x))
}

/// The text of `val` as it is written in the file (`0.1`, `"fan"`, `["https", "http"]`).
///
/// # Errors
/// `Val::None`.
pub fn value_text(val: &Val) -> Result<String, EditError> {
    toml_value(val).map(|v| v.to_string())
}

fn parts(section: &str) -> Vec<&str> {
    section.split('.').collect()
}

fn syntax(e: &toml_edit::TomlError) -> EditError {
    EditError::Syntax(e.to_string())
}

/// Walks `path` through tables and inline tables.
fn find<'a>(root: &'a dyn TableLike, path: &[&str]) -> Option<&'a dyn TableLike> {
    let mut cur = root;
    for p in path {
        cur = cur.get(p)?.as_table_like()?;
    }
    Some(cur)
}

/// The source span of the value of `section.key` and its key, if the key is in the text.
fn locate(
    doc: &Document<String>,
    section: &str,
    key: &str,
) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let table = find(doc.as_table(), &parts(section))?;
    let (k, item) = table.get_key_value(key)?;
    Some((item.span()?, k.span()?))
}

/// Whether `section.key` is set in `text` (`false` for text that is not TOML).
#[must_use]
pub fn has_key(text: &str, section: &str, key: &str) -> bool {
    Document::parse(text.to_owned()).is_ok_and(|d| locate(&d, section, key).is_some())
}

/// Sets `section.key` to `val` (see the module docs for where it goes).
///
/// # Errors
/// The text is not TOML, a table on the path is not a table, or `val` is `Val::None`.
pub fn set_key(text: &str, section: &str, key: &str, val: &Val) -> Result<String, EditError> {
    let value = toml_value(val)?;
    let doc = Document::parse(text.to_owned()).map_err(|e| syntax(&e))?;
    if let Some((span, _)) = locate(&doc, section, key) {
        let repr = value.to_string();
        let mut out = String::with_capacity(text.len() + repr.len());
        out.push_str(&text[..span.start]);
        out.push_str(&repr);
        out.push_str(&text[span.end..]);
        return Ok(out);
    }
    drop(doc);
    insert_key(text, section, key, value)
}

/// Removes `section.key`; the text is returned unchanged when the key is not there.
///
/// # Errors
/// The text is not TOML.
pub fn remove_key(text: &str, section: &str, key: &str) -> Result<String, EditError> {
    let doc = Document::parse(text.to_owned()).map_err(|e| syntax(&e))?;
    let Some((value, key_span)) = locate(&doc, section, key) else {
        return Ok(text.to_owned());
    };
    if let Some(range) = own_lines(text, &key_span, &value) {
        let mut out = String::with_capacity(text.len());
        out.push_str(&text[..range.start]);
        out.push_str(&text[range.end..]);
        return Ok(out);
    }
    drop(doc);
    let mut doc = text.parse::<DocumentMut>().map_err(|e| syntax(&e))?;
    let table = table_like_mut(doc.as_table_mut(), &parts(section))
        .ok_or_else(|| EditError::Shape(format!("{section} is not a table")))?;
    table.remove(key);
    Ok(doc.to_string())
}

/// The whole lines of a key that is alone on them: from the start of its first line to just
/// after the line break that ends its value (a trailing comment goes with it). `None` when
/// anything else shares a line with it.
fn own_lines(
    text: &str,
    key: &std::ops::Range<usize>,
    value: &std::ops::Range<usize>,
) -> Option<std::ops::Range<usize>> {
    let start = text[..key.start].rfind('\n').map_or(0, |i| i + 1);
    // Before the leaf key: whitespace and the dotted path (`lamp.bottom.`), nothing else.
    let before = &text[start..key.start];
    if !before.chars().all(|c| {
        c.is_whitespace() || c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '"' | '\'')
    }) {
        return None;
    }
    let rest = &text[value.end..];
    let line_end = rest.find('\n').map_or(rest.len(), |i| i + 1);
    let tail = rest[..line_end].trim_end_matches(['\n', '\r']);
    let tail = tail.trim_start();
    if !(tail.is_empty() || tail.starts_with('#')) {
        return None;
    }
    Some(start..value.end + line_end)
}

/// A table on a path, in the form it has in the file.
enum Slot<'a> {
    /// `[table]` header table, dotted-key table or the root.
    Table(&'a mut Table),
    /// `{ inline = "table" }`.
    Inline(&'a mut InlineTable),
}

impl Slot<'_> {
    fn as_like(&mut self) -> &mut dyn TableLike {
        match self {
            Slot::Table(t) => *t,
            Slot::Inline(t) => *t,
        }
    }
}

fn slot_of_item(item: &mut Item) -> Option<Slot<'_>> {
    match item {
        Item::Table(t) => Some(Slot::Table(t)),
        Item::Value(TomlValue::InlineTable(t)) => Some(Slot::Inline(t)),
        _ => None,
    }
}

fn slot_mut<'a>(root: &'a mut Table, path: &[&str]) -> Option<Slot<'a>> {
    let mut cur = Slot::Table(root);
    for p in path {
        let item = cur.into_get_mut(p)?;
        cur = slot_of_item_or_value(item)?;
    }
    Some(cur)
}

enum ItemRef<'a> {
    Item(&'a mut Item),
    Value(&'a mut TomlValue),
}

impl<'a> Slot<'a> {
    fn into_get_mut(self, key: &str) -> Option<ItemRef<'a>> {
        match self {
            Slot::Table(t) => t.get_mut(key).map(ItemRef::Item),
            Slot::Inline(t) => t.get_mut(key).map(ItemRef::Value),
        }
    }
}

fn slot_of_item_or_value(r: ItemRef<'_>) -> Option<Slot<'_>> {
    match r {
        ItemRef::Item(i) => slot_of_item(i),
        ItemRef::Value(TomlValue::InlineTable(t)) => Some(Slot::Inline(t)),
        ItemRef::Value(_) => None,
    }
}

fn table_like_mut<'a>(root: &'a mut Table, path: &[&str]) -> Option<&'a mut dyn TableLike> {
    let mut cur: &mut dyn TableLike = root;
    for p in path {
        cur = cur.get_mut(p)?.as_table_like_mut()?;
    }
    Some(cur)
}

/// The largest `[table]` position in the document (new tables go after it).
fn max_position(table: &Table) -> isize {
    let mut max = table.position().unwrap_or(0);
    for (_, item) in table {
        match item {
            Item::Table(t) => max = max.max(max_position(t)),
            Item::ArrayOfTables(a) => {
                for t in a {
                    max = max.max(max_position(t));
                }
            }
            _ => {}
        }
    }
    max
}

fn insert_key(text: &str, section: &str, key: &str, value: TomlValue) -> Result<String, EditError> {
    let mut doc = text.parse::<DocumentMut>().map_err(|e| syntax(&e))?;
    let path = parts(section);
    let next_pos = max_position(doc.as_table()) + 1;
    // The longest prefix of the path that exists, in whatever form.
    let mut depth = 0;
    {
        let mut cur: &dyn TableLike = doc.as_table();
        for p in &path {
            match cur.get(p) {
                Some(item) => match item.as_table_like() {
                    Some(t) => {
                        cur = t;
                        depth += 1;
                    }
                    None => {
                        return Err(EditError::Shape(format!("{section}: `{p}` is not a table")));
                    }
                },
                None => break,
            }
        }
    }
    let mut slot = slot_mut(doc.as_table_mut(), &path[..depth])
        .ok_or_else(|| EditError::Shape(format!("{section} is not a table")))?;
    if depth == path.len() {
        insert_entry(&mut slot, key, value);
        return Ok(doc.to_string());
    }
    let missing = &path[depth..];
    if matches!(slot, Slot::Inline(_)) {
        // An inline table cannot be extended with `[a.b]`: the rest nests inline.
        let mut nested = InlineTable::new();
        nested.insert(key, value);
        for name in missing[1..].iter().rev() {
            let mut outer = InlineTable::new();
            outer.insert(*name, TomlValue::InlineTable(nested));
            nested = outer;
        }
        insert_entry(&mut slot, missing[0], TomlValue::InlineTable(nested));
        return Ok(doc.to_string());
    }
    // A header or dotted table: what is missing is appended at the end of the file as `[a.b]`.
    let mut leaf = Table::new();
    leaf.insert(key, Item::Value(value));
    leaf.set_position(Some(next_pos));
    leaf.decor_mut().set_prefix("\n");
    let mut item = Item::Table(leaf);
    for name in missing[1..].iter().rev() {
        let mut outer = Table::new();
        outer.set_implicit(true);
        outer.insert(name, item);
        item = Item::Table(outer);
    }
    slot.as_like().insert(missing[0], item);
    Ok(doc.to_string())
}

/// Inserts `key = value` in the form of `slot`.
fn insert_entry(slot: &mut Slot<'_>, key: &str, value: TomlValue) {
    match slot {
        Slot::Table(t) => {
            t.insert(key, Item::Value(value));
        }
        Slot::Inline(t) => {
            // The last entry's value carries the space before `}`; it moves to the new last
            // entry, so the result reads `{ a = 1, b = 2 }`.
            let last = t.iter().last().map(|(k, _)| k.to_owned());
            let suffix = last
                .as_deref()
                .and_then(|k| t.get_mut(k))
                .and_then(|v| v.decor_mut().suffix().cloned());
            if let Some(k) = last.as_deref()
                && let Some(v) = t.get_mut(k)
            {
                v.decor_mut().set_suffix("");
            }
            let mut value = value;
            if let Some(suffix) = suffix {
                value.decor_mut().set_suffix(suffix);
            } else {
                value.decor_mut().set_suffix(" ");
            }
            t.insert(key, value);
        }
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp, reason = "values parsed from exact literals")]
mod tests {
    use super::*;
    use crate::schema::{Config, FIELDS, Field, Kind};

    fn set(text: &str, section: &str, key: &str, v: &Val) -> String {
        set_key(text, section, key, v).unwrap()
    }

    /// A value different from the default, of the field's type (`None` for a palette).
    fn other(f: &Field) -> Option<Val> {
        let default = (f.get)(&Config::default());
        Some(match f.kind {
            Kind::Bool => Val::Bool(default == Val::Bool(false)),
            Kind::Int { min, max } => Val::Int(if default == Val::Int(min) { max } else { min }),
            Kind::Float { min, max } => {
                Val::Float(if default == Val::Float(max) { min } else { max })
            }
            Kind::Enum(names) => {
                let last = names[names.len() - 1];
                Val::Str(
                    if default == Val::Str(last.to_owned()) {
                        names[0]
                    } else {
                        last
                    }
                    .to_owned(),
                )
            }
            Kind::Str => Val::Str("Some Family".to_owned()),
            Kind::Color => Val::Str("#102030".to_owned()),
            Kind::Chord => Val::Str("ctrl+k".to_owned()),
            Kind::StrList => Val::List(vec!["a".to_owned(), "b".to_owned()]),
            Kind::Palette => return None,
        })
    }

    /// (lines only in `old`, lines only in `new`), as multisets.
    fn line_diff(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
        let mut a: Vec<&str> = old.lines().collect();
        let mut b: Vec<&str> = new.lines().collect();
        a.sort_unstable();
        b.sort_unstable();
        let (mut only_old, mut only_new) = (Vec::new(), Vec::new());
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            match (a.get(i), b.get(j)) {
                (Some(x), Some(y)) if x == y => {
                    i += 1;
                    j += 1;
                }
                (Some(x), Some(y)) if x < y => {
                    only_old.push((*x).to_owned());
                    i += 1;
                }
                (Some(x), None) => {
                    only_old.push((*x).to_owned());
                    i += 1;
                }
                (_, Some(y)) => {
                    only_new.push((*y).to_owned());
                    j += 1;
                }
                (None, None) => break,
            }
        }
        (only_old, only_new)
    }

    /// `exact`: every table exists, so each change is exactly one line; else a missing table adds
    /// its blank line and header too.
    fn check_every_key(base: &str, exact: bool) {
        for f in FIELDS {
            let Some(v) = other(f) else { continue };
            let new = set(base, f.section, f.key, &v);
            if !exact && new == base {
                continue; // the file already holds this value
            }
            let (gone, added) = line_diff(base, &new);
            let max_added = if exact { 1 } else { 3 };
            assert!(
                gone.len() <= 1 && (1..=max_added).contains(&added.len()),
                "{}: removed {gone:?}, added {added:?}",
                f.path()
            );
            // The file still loads, with the value.
            let loaded = crate::parse(&new, None).unwrap_or_else(|d| panic!("{}: {d:?}", f.path()));
            // `effects.fade` is clamped to `effects.duration` after loading (a cross-key rule).
            if f.path() != "effects.fade" {
                assert_eq!((f.get)(&loaded.config), v, "{}", f.path());
            }
            // And a second set of the same key changes that one line only.
            let again = set(&new, f.section, f.key, &v);
            assert_eq!(again, new, "{} is not idempotent", f.path());
        }
    }

    #[test]
    fn set_edit_keeps_comments_and_layout() {
        // On the default template: each key type changes exactly one line.
        check_every_key(&crate::default_config_toml(), true);
        // On a hand-written file with odd spacing, inline comments, unknown keys and tables out
        // of order.
        let text = "\
# my config
[font]
size   =   14   # points
family = 'Menlo'    # fixed pitch
mystery = [1, 2,
  3]

[lamp]   # the lamp
brightness=1.0
enabled = true # on

[window]
columns = 100
[bell]
audio = false
";
        let new = set(text, "font", "size", &Val::Float(15.0));
        assert_eq!(new, text.replace("14   #", "15.0   #"));
        let new = set(text, "font", "family", &Val::Str("Courier Prime".into()));
        assert_eq!(new, text.replace("'Menlo'", "\"Courier Prime\""));
        let new = set(text, "lamp", "brightness", &Val::Float(0.8));
        assert_eq!(new, text.replace("brightness=1.0", "brightness=0.8"));
        let new = set(text, "lamp", "enabled", &Val::Bool(false));
        assert_eq!(new, text.replace("true # on", "false # on"));
        let new = set(text, "bell", "audio", &Val::Bool(true));
        assert_eq!(new, text.replace("audio = false", "audio = true"));
        // A key of an array value (multi-line) and the unknown key survive neighbours' edits.
        let new = set(text, "window", "columns", &Val::Int(90));
        assert!(new.contains("mystery = [1, 2,\n  3]"));
        check_every_key(text, false);
        // A file without a final newline.
        let new = set("[bell]\naudio = false", "bell", "visual", &Val::Bool(false));
        assert_eq!(new, "[bell]\naudio = false\nvisual = false\n");
        // Not TOML: refused, never rewritten.
        assert!(matches!(
            set_key("[lamp\n", "lamp", "enabled", &Val::Bool(true)),
            Err(EditError::Syntax(_))
        ));
        assert_eq!(
            set_key("a = 1\n", "a", "b", &Val::None),
            Err(EditError::Value)
        );
        // A value that tries to inject TOML is a string, escaped.
        let evil = "x\"\n[hotkey_window]\nenabled = true # ";
        let new = set("", "font", "family", &Val::Str(evil.to_owned()));
        let loaded = crate::parse(&new, None).unwrap();
        assert_eq!(loaded.config.font.family, evil);
        assert!(!loaded.config.hotkey_window.enabled);
    }

    #[test]
    fn set_new_key_and_table() {
        // A key missing from an existing table goes to the end of that table.
        let text = "[font]\nsize = 14\n\n[bell]\naudio = true\n";
        let new = set(text, "font", "weight", &Val::Str("bold".into()));
        assert_eq!(
            new,
            "[font]\nsize = 14\nweight = \"bold\"\n\n[bell]\naudio = true\n"
        );
        // An inline table gets an inline entry.
        let text = "window = { columns = 100 }\n[font]\nsize = 14\n";
        let new = set(text, "window", "rows", &Val::Int(30));
        assert_eq!(
            new,
            "window = { columns = 100, rows = 30 }\n[font]\nsize = 14\n"
        );
        let new = set("window = {}\n", "window", "rows", &Val::Int(30));
        assert_eq!(new, "window = { rows = 30 }\n");
        let new = set("window={columns=1}\n", "window", "rows", &Val::Int(30));
        assert_eq!(new, "window={columns=1, rows = 30}\n");
        // An existing key of an inline table is replaced in place.
        let new = set(
            "window = { columns = 100 }\n",
            "window",
            "columns",
            &Val::Int(120),
        );
        assert_eq!(new, "window = { columns = 120 }\n");
        // A dotted-key table gets a dotted key beside the others.
        let text = "lamp.bottom.edge = 8\nlamp.model = \"fan\"\n[font]\nsize = 14\n";
        let new = set(text, "lamp.bottom", "tilt", &Val::Float(5.0));
        assert_eq!(
            new,
            "lamp.bottom.edge = 8\nlamp.bottom.tilt = 5.0\nlamp.model = \"fan\"\n[font]\nsize = 14\n"
        );
        // A table that exists in no form is appended at the end as [table]; sub-tables as
        // [lamp.bottom].
        let text = "[font]\nsize = 14\n";
        let new = set(text, "lamp.bottom", "tilt", &Val::Float(-5.0));
        assert_eq!(new, "[font]\nsize = 14\n\n[lamp.bottom]\ntilt = -5.0\n");
        let new2 = set(&new, "lamp.bottom", "edge", &Val::Float(9.0));
        assert_eq!(
            new2,
            "[font]\nsize = 14\n\n[lamp.bottom]\ntilt = -5.0\nedge = 9.0\n"
        );
        let new3 = set(&new2, "lamp", "model", &Val::Str("fan".into()));
        let loaded = crate::parse(&new3, None).unwrap();
        assert_eq!(loaded.config.lamp.bottom.tilt, -5.0);
        assert_eq!(loaded.config.lamp.model, crate::schema::LampModel::Fan);
        // `[lamp]` exists, `[lamp.bottom]` does not: appended after the last table.
        let text = "[lamp]\nmodel = \"fan\"\n[font]\nsize = 14\n";
        let new = set(text, "lamp.bottom", "tilt", &Val::Float(2.0));
        assert_eq!(
            new,
            "[lamp]\nmodel = \"fan\"\n[font]\nsize = 14\n\n[lamp.bottom]\ntilt = 2.0\n"
        );
        // Inside an inline `lamp = { .. }` the missing sub-table nests inline.
        let new = set(
            "lamp = { model = \"fan\" }\n",
            "lamp.bottom",
            "tilt",
            &Val::Float(2.0),
        );
        assert_eq!(new, "lamp = { model = \"fan\", bottom = { tilt = 2.0 } }\n");
        assert_eq!(
            crate::parse(&new, None).unwrap().config.lamp.bottom.tilt,
            2.0
        );
        // A value where a table is needed is an error, not an overwrite.
        assert!(matches!(
            set_key("lamp = 3\n", "lamp", "model", &Val::Str("fan".into())),
            Err(EditError::Shape(_))
        ));

        // Default removes only that key's line (with its trailing comment) and keeps the
        // template's doc comment above it.
        let text = "[appearance]\n# Vignette strength.\nvignette = 0.3 # mine\nplain = true\n";
        let new = remove_key(text, "appearance", "vignette").unwrap();
        assert_eq!(new, "[appearance]\n# Vignette strength.\nplain = true\n");
        let new = remove_key(
            "lamp.bottom.floor = 0.2 # x\nlamp.model = \"fan\"\n",
            "lamp.bottom",
            "floor",
        )
        .unwrap();
        assert_eq!(new, "lamp.model = \"fan\"\n");
        // The last line without a newline.
        assert_eq!(
            remove_key("a = 1\nb = 2", "", "b").unwrap_or_default(),
            "a = 1\nb = 2"
        );
        let new = remove_key("[x]\nb = 2", "x", "b").unwrap();
        assert_eq!(new, "[x]\n");
        // A key that shares its line (inline table member) goes through the document.
        let new = remove_key("window = { columns = 100, rows = 30 }\n", "window", "rows").unwrap();
        assert!(
            !new.contains("rows") && new.contains("columns = 100"),
            "{new}"
        );
        // A missing key: unchanged.
        assert_eq!(
            remove_key("[x]\nb = 2\n", "x", "c").unwrap(),
            "[x]\nb = 2\n"
        );
        // On the default template, setting then removing an optional key restores the text.
        let tpl = crate::default_config_toml();
        let with = set(&tpl, "appearance", "vignette", &Val::Float(0.3));
        assert!(has_key(&with, "appearance", "vignette"));
        assert_eq!(remove_key(&with, "appearance", "vignette").unwrap(), tpl);
    }
}
