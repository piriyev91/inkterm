//! The model document and its file form (WP-SS4: D-SS-10, D-SS-31, D-SS-32, D-SS-53, D-SS-61).
//!
//! The server keeps the GUI's session document as opaque JSON (D-SS-75): it never depends on
//! the app's `Session` structs, so the server builds without the GUI crates (AC-1.5) and keeps
//! every field an app build adds. It reads only what it owns: the pane rows' `key` and `cwd`
//! (`windows[].tabs[].layout`, nodes tagged `"type": "pane"`) and the top-level `version`, and it
//! writes the `mux` object (next key and tombstones). Everything here is pure; the file I/O is in
//! `state.rs`.

use std::collections::{BTreeMap, BTreeSet};

use inkterm_mux_proto::ExitStatus;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The file format version this build reads and writes (D-SS-31).
pub const VERSION: u64 = 1;
/// Larger files are not read (the app's session cap).
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Deeper split trees are not walked (the app's own limit is 32).
const MAX_DEPTH: usize = 64;

/// One tombstone of the file's `mux` object (D-SS-53).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tombstone {
    /// Pane key.
    pub key: u64,
    /// How the pane ended.
    pub status: ExitStatus,
}

/// The server's `mux` object in the file (D-SS-31).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MuxSection {
    /// The next pane key, so a cold server never reuses a key of the file.
    #[serde(default)]
    pub next_key: u64,
    /// Keys that ended and must never be started cold.
    #[serde(default)]
    pub tombstones: Vec<Tombstone>,
    /// The sessions were ended on purpose ("Quit and End All Sessions", D-SS-42): the next
    /// launch restores layout and folders with fresh shells and no agent resume.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ended: bool,
}

/// Why a `Model.Put` was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PutError {
    /// The client based it on another revision.
    Stale,
    /// Not a session document of this version.
    Bad,
}

/// The current document, its revision and the tombstones.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// Revision; every accepted `Model.Put` raises it by one.
    pub rev: u64,
    /// The document (no `mux` member: that is written from the fields below).
    pub doc: Value,
    /// Ended keys (D-SS-53).
    pub tombstones: BTreeMap<u64, ExitStatus>,
    /// Written as `mux.ended` (D-SS-42); set only by `Server.Shutdown`.
    pub ended: bool,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            rev: 0,
            doc: empty_doc(),
            tombstones: BTreeMap::new(),
            ended: false,
        }
    }
}

/// A document with no window.
#[must_use]
pub fn empty_doc() -> Value {
    json!({ "version": VERSION, "windows": [] })
}

/// Whether `doc` is a session document this build accepts: an object with `version` 1 and a
/// `windows` array.
#[must_use]
pub fn is_session(doc: &Value) -> bool {
    doc.get("version").and_then(Value::as_u64) == Some(VERSION)
        && doc.get("windows").is_some_and(Value::is_array)
}

impl Model {
    /// Replaces the document (D-SS-10): `rev` must be the current revision. Tombstones whose
    /// key the new document no longer references are pruned (D-SS-53).
    ///
    /// # Errors
    /// [`PutError::Stale`] for another revision, [`PutError::Bad`] for a document that is not a
    /// version-1 session.
    pub fn put(&mut self, rev: u64, mut doc: Value) -> Result<u64, PutError> {
        if rev != self.rev {
            return Err(PutError::Stale);
        }
        if !is_session(&doc) {
            return Err(PutError::Bad);
        }
        if let Some(obj) = doc.as_object_mut() {
            obj.remove("mux");
        }
        let keys = referenced_keys(&doc);
        self.tombstones.retain(|k, _| keys.contains(k));
        self.doc = doc;
        self.rev += 1;
        Ok(self.rev)
    }

    /// Records that `key` ended (D-SS-53).
    pub fn tombstone(&mut self, key: u64, status: ExitStatus) {
        self.tombstones.insert(key, status);
    }

    /// The file bytes: the document with the server's facts overlaid (`cwd` by key) and the
    /// `mux` object (D-SS-10, D-SS-31).
    #[must_use]
    pub fn file_bytes(&self, cwds: &BTreeMap<u64, String>, next_key: u64) -> Vec<u8> {
        let mut doc = overlaid(&self.doc, cwds);
        let mux = MuxSection {
            next_key,
            tombstones: self
                .tombstones
                .iter()
                .map(|(&key, &status)| Tombstone { key, status })
                .collect(),
            ended: self.ended,
        };
        if let Some(obj) = doc.as_object_mut() {
            obj.insert(
                "mux".to_owned(),
                serde_json::to_value(mux).unwrap_or(Value::Null),
            );
        }
        let mut bytes = serde_json::to_vec_pretty(&doc).unwrap_or_default();
        bytes.push(b'\n');
        bytes
    }
}

/// Calls `f` on every pane row of the document (windows -> tabs -> layout tree).
fn visit_rows(doc: &Value, f: &mut impl FnMut(&Map<String, Value>)) {
    fn node(n: &Value, depth: usize, f: &mut impl FnMut(&Map<String, Value>)) {
        let Some(obj) = n.as_object() else { return };
        if depth > MAX_DEPTH {
            return;
        }
        match obj.get("type").and_then(Value::as_str) {
            Some("pane") => f(obj),
            Some("split") => {
                for c in obj
                    .get("children")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    node(c, depth + 1, f);
                }
            }
            _ => {}
        }
    }
    for w in doc
        .get("windows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for t in w
            .get("tabs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(layout) = t.get("layout") {
                node(layout, 0, f);
            }
        }
    }
}

/// Mutable form of [`visit_rows`].
fn visit_rows_mut(doc: &mut Value, f: &mut impl FnMut(&mut Map<String, Value>)) {
    fn node(n: &mut Value, depth: usize, f: &mut impl FnMut(&mut Map<String, Value>)) {
        let Some(obj) = n.as_object_mut() else { return };
        if depth > MAX_DEPTH {
            return;
        }
        match obj.get("type").and_then(Value::as_str) {
            Some("pane") => f(obj),
            Some("split") => {
                if let Some(children) = obj.get_mut("children").and_then(Value::as_array_mut) {
                    for c in children {
                        node(c, depth + 1, f);
                    }
                }
            }
            _ => {}
        }
    }
    let Some(windows) = doc.get_mut("windows").and_then(Value::as_array_mut) else {
        return;
    };
    for w in windows {
        let Some(tabs) = w.get_mut("tabs").and_then(Value::as_array_mut) else {
            continue;
        };
        for t in tabs {
            if let Some(layout) = t.get_mut("layout") {
                node(layout, 0, f);
            }
        }
    }
}

/// The pane keys the document references.
#[must_use]
pub fn referenced_keys(doc: &Value) -> BTreeSet<u64> {
    let mut keys = BTreeSet::new();
    visit_rows(doc, &mut |row| {
        if let Some(k) = row.get("key").and_then(Value::as_u64) {
            keys.insert(k);
        }
    });
    keys
}

/// A copy of `doc` with each keyed row's `cwd` replaced by the server's (D-SS-10).
#[must_use]
pub fn overlaid(doc: &Value, cwds: &BTreeMap<u64, String>) -> Value {
    let mut doc = doc.clone();
    if !cwds.is_empty() {
        visit_rows_mut(&mut doc, &mut |row| {
            let cwd = row
                .get("key")
                .and_then(Value::as_u64)
                .and_then(|k| cwds.get(&k));
            if let Some(cwd) = cwd {
                row.insert("cwd".to_owned(), Value::String(cwd.clone()));
            }
        });
    }
    doc
}

/// What a state file holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Loaded {
    /// A version-1 file: the model (revision 0) and the next key.
    Model(Model, u64),
    /// A newer version than this build knows (D-SS-32).
    Newer(u64),
    /// Not a session document.
    Corrupt,
}

/// Parses a state file (or the monolithic file being imported, which has no `mux` object).
#[must_use]
pub fn parse_file(bytes: &[u8]) -> Loaded {
    let Ok(mut doc) = serde_json::from_slice::<Value>(bytes) else {
        return Loaded::Corrupt;
    };
    match doc.get("version").and_then(Value::as_u64) {
        Some(v) if v > VERSION => return Loaded::Newer(v),
        Some(VERSION) => {}
        _ => return Loaded::Corrupt,
    }
    if !is_session(&doc) {
        return Loaded::Corrupt;
    }
    let mux = doc
        .as_object_mut()
        .and_then(|o| o.remove("mux"))
        .and_then(|m| serde_json::from_value::<MuxSection>(m).ok())
        .unwrap_or_default();
    let keys = referenced_keys(&doc);
    let next_key = mux
        .next_key
        .max(keys.iter().next_back().map_or(1, |k| k.saturating_add(1)))
        .max(1);
    let tombstones = mux
        .tombstones
        .into_iter()
        .filter(|t| keys.contains(&t.key))
        .map(|t| (t.key, t.status))
        .collect();
    Loaded::Model(
        Model {
            rev: 0,
            doc,
            tombstones,
            // A loaded file's `ended` is read by the agent resume (WP-SS9); this server's
            // sessions are new, so its own writes start without it.
            ended: false,
        },
        next_key,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        json!({
            "version": 1,
            "windows": [{
                "frame": null,
                "extra_app_field": [1, 2],
                "tabs": [
                    { "layout": { "type": "pane", "key": 3, "cwd": "/old" } },
                    { "title": "t", "layout": {
                        "type": "split", "axis": "x", "ratios": [0.5, 0.5],
                        "children": [
                            { "type": "pane", "key": 7, "name": "n" },
                            { "type": "pane" }
                        ]
                    } }
                ]
            }]
        })
    }

    #[test]
    fn keys_are_found_in_nested_splits_and_rows_without_a_key_are_skipped() {
        assert_eq!(referenced_keys(&doc()), BTreeSet::from([3, 7]));
        assert!(referenced_keys(&empty_doc()).is_empty());
    }

    #[test]
    fn put_checks_the_revision_and_prunes_tombstones_no_row_references() {
        let mut m = Model::default();
        assert_eq!(m.put(5, doc()), Err(PutError::Stale));
        assert_eq!(
            m.put(0, json!({ "version": 2, "windows": [] })),
            Err(PutError::Bad)
        );
        assert_eq!(m.put(0, json!([1])), Err(PutError::Bad));
        m.tombstone(
            3,
            ExitStatus {
                code: Some(0),
                signal: None,
            },
        );
        m.tombstone(99, ExitStatus::default());
        assert_eq!(m.put(0, doc()), Ok(1));
        assert_eq!(m.tombstones.keys().copied().collect::<Vec<_>>(), [3]);
        // A client's own `mux` member never reaches the document.
        let mut with_mux = doc();
        with_mux["mux"] = json!({ "next_key": 1000 });
        assert_eq!(m.put(1, with_mux), Ok(2));
        assert!(m.doc.get("mux").is_none());
    }

    #[test]
    fn the_file_overlays_cwd_by_key_keeps_unknown_fields_and_round_trips() {
        let mut m = Model::default();
        m.put(0, doc()).unwrap();
        m.tombstone(
            7,
            ExitStatus {
                code: Some(1),
                signal: None,
            },
        );
        let cwds = BTreeMap::from([(3, "/new".to_owned()), (42, "/gone".to_owned())]);
        let bytes = m.file_bytes(&cwds, 9);
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["windows"][0]["tabs"][0]["layout"]["cwd"], "/new");
        assert_eq!(v["windows"][0]["extra_app_field"], json!([1, 2]));
        assert!(
            v["windows"][0]["tabs"][1]["layout"]["children"][1]
                .get("cwd")
                .is_none()
        );
        assert_eq!(v["mux"]["next_key"], 9);
        let Loaded::Model(back, next) = parse_file(&bytes) else {
            panic!("loads");
        };
        assert_eq!(next, 9);
        assert_eq!(back.tombstones, m.tombstones);
        assert!(back.doc.get("mux").is_none());
        assert_eq!(back.doc["windows"][0]["tabs"][0]["layout"]["cwd"], "/new");
    }

    #[test]
    fn a_monolithic_file_loads_with_next_key_above_every_row_and_others_are_refused() {
        let Loaded::Model(m, next) = parse_file(&serde_json::to_vec(&doc()).unwrap()) else {
            panic!("loads");
        };
        assert_eq!((m.rev, next), (0, 8));
        assert!(m.tombstones.is_empty());
        assert_eq!(
            parse_file(br#"{"version": 99, "windows": []}"#),
            Loaded::Newer(99)
        );
        assert_eq!(parse_file(b"{ truncated"), Loaded::Corrupt);
        assert_eq!(parse_file(br#"{"version": 1}"#), Loaded::Corrupt);
        assert_eq!(parse_file(br#"{"windows": []}"#), Loaded::Corrupt);
        // Tombstones of keys no row references are dropped on load.
        let f = br#"{"version":1,"windows":[],"mux":{"next_key":4,"tombstones":[{"key":2,"status":{"code":0,"signal":null}}]}}"#;
        let Loaded::Model(m, next) = parse_file(f) else {
            panic!("loads");
        };
        assert!(m.tombstones.is_empty());
        assert_eq!(next, 4);
    }
}
