//! OSC 7501 Program Status Protocol, rev 0.4 (docs/specs/ai-motion.md section 1, D344..D347):
//! the report parser, the records of one terminal and the record a pane shows. Everything in a
//! report is untrusted input: every limit is checked before a record is touched.

use std::collections::HashMap;

use crate::types::{ProgramKind, ProgramState, ProgramStatus};

/// The reply to the feature-detection query `OSC 7501 ; ? ST`; it holds nothing of any report.
pub(crate) const QUERY_REPLY: &[u8] =
    b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";

/// Records per terminal; one more removes the least recently updated.
const MAX_RECORDS: usize = 256;
const KEY_MAX: usize = 16;
const APP_MAX: usize = 32;
const ID_MAX: usize = 128;
const SEGMENT_MAX: usize = 32;
const DEPTH_MAX: usize = 8;
/// Encoded and decoded limits of `title` and `msg`.
const TITLE_LIMITS: (usize, usize) = (256, 192);
const MSG_LIMITS: (usize, usize) = (2732, 2048);

/// One accepted OSC 7501 payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Report {
    /// `?`: feature detection.
    Query,
    /// Replaces the record `id` (empty: the root record) whole.
    Set { id: String, record: Record },
    /// Removes the record `id` and every record under it; empty: all of them.
    Clear { id: String },
}

/// What a record keeps of its report; `title` and `msg` are validated and dropped (D345).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    state: ProgramState,
    kind: Option<ProgramKind>,
    progress: Option<u8>,
    app: Option<String>,
}

fn value_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b)
}

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"_.+-".contains(&b)
}

fn valid_id(id: &str) -> bool {
    id.len() <= ID_MAX
        && id.split('/').count() <= DEPTH_MAX
        && id
            .split('/')
            .all(|s| (1..=SEGMENT_MAX).contains(&s.len()) && s.bytes().all(name_byte))
}

/// Standard base64, padding optional, nothing else accepted.
fn base64(text: &str) -> Option<Vec<u8>> {
    let body = text.trim_end_matches('=');
    let pad = text.len() - body.len();
    if pad > 2 || (pad > 0 && !text.len().is_multiple_of(4)) || body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() / 4 * 3 + 2);
    let (mut acc, mut bits) = (0_u32, 0_u32);
    for b in body.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// A free-text value is within its limits, decodes to UTF-8 and has no control character.
fn valid_text(value: &str, (encoded, decoded): (usize, usize)) -> bool {
    value.len() <= encoded
        && base64(value).is_some_and(|bytes| {
            bytes.len() <= decoded
                && std::str::from_utf8(&bytes).is_ok_and(|t| !t.chars().any(char::is_control))
        })
}

/// Parses the payload after `7501;`. `None`: the report is discarded whole.
pub(crate) fn parse(payload: &[u8]) -> Option<Report> {
    if payload.trim_ascii() == b"?" {
        return Some(Report::Query);
    }
    let (mut state, mut id, mut kind, mut progress, mut app) = (None, None, None, None, None);
    for pair in payload.split(|&b| b == b':') {
        let Some(eq) = pair.iter().position(|&b| b == b'=') else {
            continue;
        };
        let (key, value) = (pair[..eq].trim_ascii(), pair[eq + 1..].trim_ascii());
        if key.len() > KEY_MAX {
            return None;
        }
        if key.is_empty() || !key.iter().all(u8::is_ascii_lowercase) {
            continue;
        }
        if !value.iter().copied().all(value_byte) {
            // Skipping a malformed id would address the root record instead.
            if key == b"id" {
                return None;
            }
            continue;
        }
        let value = std::str::from_utf8(value).ok()?;
        match key {
            b"state" => state = Some(value),
            b"id" => {
                if !valid_id(value) {
                    return None;
                }
                id = Some(value);
            }
            b"kind" => {
                kind = match value {
                    "permission" => Some(ProgramKind::Permission),
                    "question" => Some(ProgramKind::Question),
                    "auth" => Some(ProgramKind::Auth),
                    _ => None,
                }
            }
            b"progress" => {
                progress = value
                    .bytes()
                    .all(|b| b.is_ascii_digit())
                    .then(|| value.parse::<u8>().ok())
                    .flatten()
                    .filter(|p| *p <= 100);
            }
            b"app" => {
                if value.len() > APP_MAX {
                    return None;
                }
                app = (!value.is_empty() && value.bytes().all(name_byte)).then(|| value.to_owned());
            }
            b"title" if !valid_text(value, TITLE_LIMITS) => return None,
            b"msg" if !valid_text(value, MSG_LIMITS) => return None,
            _ => {}
        }
    }
    let id = id.unwrap_or_default().to_owned();
    let state = match state? {
        "idle" => ProgramState::Idle,
        "working" => ProgramState::Working,
        "done" => ProgramState::Done,
        "blocked" => ProgramState::Blocked,
        "error" => ProgramState::Error,
        "clear" => return Some(Report::Clear { id }),
        _ => return None,
    };
    let busy = matches!(state, ProgramState::Working | ProgramState::Blocked);
    Some(Report::Set {
        id,
        record: Record {
            state,
            kind: kind.filter(|_| state == ProgramState::Blocked),
            progress: progress.filter(|_| busy),
            app,
        },
    })
}

/// How much a state asks for the user: the most demanding record is the one shown.
fn rank(state: ProgramState) -> u8 {
    match state {
        ProgramState::Idle => 0,
        ProgramState::Done => 1,
        ProgramState::Working => 2,
        ProgramState::Error => 3,
        ProgramState::Blocked => 4,
    }
}

#[derive(Debug, Clone)]
struct Entry {
    record: Record,
    /// The store's counter at the last update.
    serial: u64,
    replayed: bool,
}

/// The records of one terminal, by id.
#[derive(Debug, Default)]
pub(crate) struct StatusStore {
    records: HashMap<String, Entry>,
    serial: u64,
    /// What [`StatusStore::changed`] reported last.
    reported: Option<ProgramStatus>,
}

impl StatusStore {
    /// An empty store that goes on counting where `other` is (a replay engine takes the place of
    /// the engine that made it: a serial is never used twice).
    pub(crate) fn following(other: &Self) -> Self {
        Self {
            serial: other.serial,
            ..Self::default()
        }
    }

    pub(crate) fn set(&mut self, id: String, record: Record) {
        self.serial += 1;
        if !self.records.contains_key(&id)
            && self.records.len() >= MAX_RECORDS
            && let Some(oldest) = self
                .records
                .iter()
                .min_by_key(|(_, e)| e.serial)
                .map(|(k, _)| k.clone())
        {
            self.records.remove(&oldest);
        }
        self.records.insert(
            id,
            Entry {
                record,
                serial: self.serial,
                replayed: false,
            },
        );
    }

    pub(crate) fn clear(&mut self, id: &str) {
        if id.is_empty() {
            self.records.clear();
        } else {
            self.records.retain(|k, _| {
                k != id && !k.strip_prefix(id).is_some_and(|rest| rest.starts_with('/'))
            });
        }
    }

    /// A shell prompt began: what was running no longer is.
    pub(crate) fn end_running(&mut self) {
        self.records.retain(|_, e| {
            !matches!(
                e.record.state,
                ProgramState::Working | ProgramState::Blocked
            )
        });
    }

    /// Every record so far came from a replay.
    pub(crate) fn mark_replayed(&mut self) {
        for e in self.records.values_mut() {
            e.replayed = true;
        }
    }

    /// `app` of the record `id`, else of its nearest ancestor that has one (the root last).
    fn app_of(&self, id: &str) -> Option<String> {
        let mut at = id;
        loop {
            if let Some(app) = self.records.get(at).and_then(|e| e.record.app.as_ref()) {
                return Some(app.clone());
            }
            if at.is_empty() {
                return None;
            }
            at = at.rfind('/').map_or("", |i| &at[..i]);
        }
    }

    /// The most demanding record, the latest updated among equals.
    pub(crate) fn shown(&self) -> Option<ProgramStatus> {
        let (id, e) = self
            .records
            .iter()
            .max_by_key(|(_, e)| (rank(e.record.state), e.serial))?;
        Some(ProgramStatus {
            state: e.record.state,
            kind: e.record.kind,
            app: self.app_of(id),
            serial: e.serial,
            replayed: e.replayed,
        })
    }

    /// The shown record when it is not the one reported last.
    #[allow(clippy::option_option, reason = "changed, and to what")]
    pub(crate) fn changed(&mut self) -> Option<Option<ProgramStatus>> {
        let now = self.shown();
        if now == self.reported {
            return None;
        }
        self.reported.clone_from(&now);
        Some(now)
    }

    /// The shown record, taken as reported (the end of a replay).
    pub(crate) fn report(&mut self) -> Option<ProgramStatus> {
        self.reported = self.shown();
        self.reported.clone()
    }

    /// One report per record, the oldest update first, for the attach image (D-SS-18).
    pub(crate) fn replay(&self) -> Vec<u8> {
        let mut records: Vec<_> = self.records.iter().collect();
        records.sort_by_key(|(_, e)| e.serial);
        let mut out = String::new();
        for (id, e) in records {
            let r = &e.record;
            out.push_str("\x1b]7501;state=");
            out.push_str(match r.state {
                ProgramState::Idle => "idle",
                ProgramState::Working => "working",
                ProgramState::Done => "done",
                ProgramState::Blocked => "blocked",
                ProgramState::Error => "error",
            });
            if !id.is_empty() {
                out.push_str(":id=");
                out.push_str(id);
            }
            if let Some(kind) = r.kind {
                out.push_str(match kind {
                    ProgramKind::Permission => ":kind=permission",
                    ProgramKind::Question => ":kind=question",
                    ProgramKind::Auth => ":kind=auth",
                });
            }
            if let Some(p) = r.progress {
                out.push_str(":progress=");
                out.push_str(&p.to_string());
            }
            if let Some(app) = &r.app {
                out.push_str(":app=");
                out.push_str(app);
            }
            out.push_str("\x1b\\");
        }
        out.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(payload: &str) -> Option<(String, Record)> {
        match parse(payload.as_bytes()) {
            Some(Report::Set { id, record }) => Some((id, record)),
            _ => None,
        }
    }

    fn feed(s: &mut StatusStore, payload: &str) {
        match parse(payload.as_bytes()) {
            Some(Report::Set { id, record }) => s.set(id, record),
            Some(Report::Clear { id }) => s.clear(&id),
            other => panic!("{payload}: {other:?}"),
        }
    }

    fn state(s: &StatusStore) -> Option<ProgramState> {
        s.shown().map(|p| p.state)
    }

    #[test]
    fn states_and_the_query() {
        assert_eq!(parse(b"?"), Some(Report::Query));
        for (name, st) in [
            ("idle", ProgramState::Idle),
            ("working", ProgramState::Working),
            ("done", ProgramState::Done),
            ("blocked", ProgramState::Blocked),
            ("error", ProgramState::Error),
        ] {
            let (id, r) = record(&format!("state={name}")).expect(name);
            assert_eq!((id.as_str(), r.state), ("", st));
        }
        assert_eq!(
            parse(b"state=clear:id=a/b"),
            Some(Report::Clear { id: "a/b".into() })
        );
        for bad in ["", "state=", "state=paused", "app=x", "state", "state=Done"] {
            assert_eq!(parse(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn pairs_are_lenient_and_ids_are_not() {
        // Whitespace, unknown keys, malformed pairs, the last value of a repeated key.
        let (id, r) = record(" state = idle :x=1:junk:=v:Up=1:app=a b: state=working ").unwrap();
        assert_eq!(
            (id.as_str(), r.state, r.app),
            ("", ProgramState::Working, None)
        );
        let seg = "a".repeat(32);
        assert!(record(&format!("state=idle:id={seg}/b.c_d+e-f")).is_some());
        for bad in [
            format!("state=idle:id={seg}a"),
            "state=idle:id=".into(),
            "state=idle:id=a//b".into(),
            "state=idle:id=/a".into(),
            "state=idle:id=a!b".into(),
            "state=idle:id=a,b".into(),
            "state=idle:id=1/2/3/4/5/6/7/8/9".into(),
            format!("state=idle:id={}", [seg.as_str(); 4].join("/")),
        ] {
            assert_eq!(parse(bad.as_bytes()), None, "{bad}");
        }
        assert!(record("state=idle:id=1/2/3/4/5/6/7/8").is_some());
        assert!(record(&format!("state=idle:{}=1", "k".repeat(16))).is_some());
        assert_eq!(record(&format!("state=idle:{}=1", "k".repeat(17))), None);
    }

    #[test]
    fn kind_progress_and_app_fall_back_to_absent() {
        let kind = |p: &str| record(p).unwrap().1.kind;
        assert_eq!(kind("state=blocked:kind=auth"), Some(ProgramKind::Auth));
        assert_eq!(kind("state=blocked:kind=other"), None);
        assert_eq!(kind("state=working:kind=auth"), None);
        let progress = |p: &str| record(p).unwrap().1.progress;
        assert_eq!(progress("state=working:progress=0"), Some(0));
        assert_eq!(progress("state=blocked:progress=100"), Some(100));
        for absent in [
            "working:progress=101",
            "working:progress=-1",
            "working:progress=+5",
            "working:progress=",
            "done:progress=5",
        ] {
            assert_eq!(progress(&format!("state={absent}")), None, "{absent}");
        }
        let app = |p: &str| record(p).unwrap().1.app;
        assert_eq!(
            app("state=idle:app=claude-code").as_deref(),
            Some("claude-code")
        );
        assert_eq!(app("state=idle:app=a/b"), None);
        assert_eq!(record(&format!("state=idle:app={}", "a".repeat(33))), None);
    }

    #[test]
    fn free_text_is_checked() {
        // "ok" with and without padding, "Installing updates", an empty text.
        for good in ["b2s=", "b2s", "SW5zdGFsbGluZyB1cGRhdGVz", ""] {
            assert!(
                record(&format!("state=done:msg={good}")).is_some(),
                "{good}"
            );
        }
        // Bad length, bad padding, URL-safe alphabet, a newline, U+0085, invalid UTF-8.
        for bad in ["b", "b2s==", "b2=s", "-_-_", "YQpi", "woU=", "/w=="] {
            assert_eq!(record(&format!("state=done:msg={bad}")), None, "{bad}");
            assert_eq!(record(&format!("state=done:title={bad}")), None, "{bad}");
        }
        let text = |n: usize| "YWFh".repeat(n / 4);
        assert!(record(&format!("state=done:title={}", text(256))).is_some());
        assert_eq!(record(&format!("state=done:title={}", text(260))), None);
        // 2732 encoded characters are 2049 bytes: one over the decoded limit.
        assert!(record(&format!("state=done:msg={}", text(2728))).is_some());
        assert_eq!(record(&format!("state=done:msg={}", text(2732))), None);
        assert!(record(&format!("state=done:msg={}YWE=", text(2728))).is_some());
        assert_eq!(record(&format!("state=done:msg={}", text(2736))), None);
    }

    #[test]
    fn the_most_demanding_record_is_shown() {
        let mut s = StatusStore::default();
        assert_eq!(s.shown(), None);
        for (payload, want) in [
            ("state=idle:app=deploy", ProgramState::Idle),
            ("state=done:id=a", ProgramState::Done),
            ("state=working:id=b", ProgramState::Working),
            ("state=error:id=c", ProgramState::Error),
            ("state=blocked:id=d/e:kind=question", ProgramState::Blocked),
        ] {
            feed(&mut s, payload);
            assert_eq!(state(&s), Some(want), "{payload}");
        }
        let shown = s.shown().unwrap();
        assert_eq!(shown.kind, Some(ProgramKind::Question));
        // Inherited from the root: neither `d/e` nor `d` has one.
        assert_eq!(shown.app.as_deref(), Some("deploy"));
        // Among equals the latest update.
        feed(&mut s, "state=blocked:id=f:app=x");
        assert_eq!(s.shown().unwrap().app.as_deref(), Some("x"));
    }

    #[test]
    fn clearing_and_the_end_of_a_command() {
        let mut s = StatusStore::default();
        for id in ["build", "build/test", "builder"] {
            feed(&mut s, &format!("state=working:id={id}"));
        }
        feed(&mut s, "state=clear:id=build");
        assert_eq!(s.records.len(), 1);
        assert!(s.records.contains_key("builder"));
        feed(&mut s, "state=done:id=x");
        feed(&mut s, "state=blocked:id=y");
        s.end_running();
        assert_eq!(state(&s), Some(ProgramState::Done));
        assert_eq!(s.records.len(), 1);
        feed(&mut s, "state=clear");
        assert_eq!(s.shown(), None);
    }

    #[test]
    fn the_least_recently_updated_record_makes_room() {
        let mut s = StatusStore::default();
        for n in 0..MAX_RECORDS {
            feed(&mut s, &format!("state=idle:id=r{n}"));
        }
        feed(&mut s, "state=idle:id=r0");
        feed(&mut s, "state=idle:id=new");
        assert_eq!(s.records.len(), MAX_RECORDS);
        assert!(s.records.contains_key("r0") && !s.records.contains_key("r1"));
    }

    #[test]
    fn a_change_is_reported_once() {
        let mut s = StatusStore::default();
        assert_eq!(s.changed(), None);
        feed(&mut s, "state=done");
        let first = s.changed().flatten().unwrap();
        assert_eq!(s.changed(), None);
        // The same state again is a new report; a record under the shown one is not.
        feed(&mut s, "state=done");
        assert!(s.changed().flatten().unwrap().serial > first.serial);
        feed(&mut s, "state=idle:id=w");
        assert_eq!(s.changed(), None);
        s.clear("");
        assert_eq!(s.changed(), Some(None));
    }

    #[test]
    fn a_replay_rebuilds_the_records() {
        let mut s = StatusStore::default();
        for p in [
            "state=working:app=claude-code:progress=40",
            "state=blocked:id=a/b:kind=permission:msg=b2s=",
            "state=done:id=a",
        ] {
            feed(&mut s, p);
        }
        let bytes = s.replay();
        let mut t = StatusStore::following(&s);
        for part in bytes
            .split(|&b| b == 0x1b)
            .filter(|p| p.starts_with(b"]7501;"))
        {
            feed(&mut t, std::str::from_utf8(&part[6..]).unwrap());
        }
        t.mark_replayed();
        assert_eq!(t.replay(), bytes);
        let (a, b) = (s.shown().unwrap(), t.shown().unwrap());
        assert_eq!((a.state, a.kind, &a.app), (b.state, b.kind, &b.app));
        assert!(b.serial > s.serial && b.replayed && !a.replayed);
    }
}
