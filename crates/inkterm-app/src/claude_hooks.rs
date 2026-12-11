//! Enable / Remove Claude resume (D-SS-63, WP-SS9c): Inkterm's hook entries in
//! `~/.claude/settings.json`, and the note shim they run (D-SS-49).
//!
//! The settings file is edited as text: the JSON is parsed with byte spans, and only the bytes
//! of Inkterm's own entries are inserted or removed, so every other key, hook, order and
//! formatting stays byte-identical (`serde_json` without `preserve_order` would sort keys). Each
//! action first copies the file to a timestamped `.bak` (0600) beside it; the write is atomic and
//! keeps the file's mode. Nothing here runs without the Settings button.

use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

/// The hook events Inkterm uses (session start: a new id, also after `/clear` and a resume;
/// session end). No matcher: every occurrence.
pub(crate) const EVENTS: [&str; 2] = ["SessionStart", "SessionEnd"];
/// What marks a command as Inkterm's (the installed shim's path).
const SHIM_MARK: &str = "/Inkterm/bin/inkterm-note";

/// Where Claude resume stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// Inkterm's entries are in both events.
    Enabled,
    /// Not (or not fully) installed; a missing file counts here.
    NotEnabled,
    /// The file cannot be read or is not a JSON object with object/array hooks.
    Unreadable,
}

/// The installed shim (D-SS-49).
pub(crate) fn shim_path(home: &Path) -> PathBuf {
    home.join("Library/Application Support/Inkterm/bin/inkterm-note")
}

/// Claude Code's user settings file.
pub(crate) fn settings_path(home: &Path) -> PathBuf {
    home.join(".claude/settings.json")
}

/// The hook command: the shim's absolute path, single-quoted for `sh -c`, and the agent name.
pub(crate) fn command_for(shim: &Path) -> String {
    let p = shim.to_string_lossy().replace('\'', r"'\''");
    format!("'{p}' --agent claude")
}

fn is_ours(command: &str) -> bool {
    command.contains(SHIM_MARK)
}

// ---- a span-keeping JSON reader ----

#[derive(Debug)]
enum Node {
    Obj {
        start: usize,
        end: usize,
        members: Vec<(String, usize, Node)>,
    },
    Arr {
        start: usize,
        end: usize,
        items: Vec<Node>,
    },
    Str {
        start: usize,
        end: usize,
        value: String,
    },
    Other {
        start: usize,
        end: usize,
    },
}

impl Node {
    fn start(&self) -> usize {
        match self {
            Node::Obj { start, .. }
            | Node::Arr { start, .. }
            | Node::Str { start, .. }
            | Node::Other { start, .. } => *start,
        }
    }

    fn end(&self) -> usize {
        match self {
            Node::Obj { end, .. }
            | Node::Arr { end, .. }
            | Node::Str { end, .. }
            | Node::Other { end, .. } => *end,
        }
    }

    fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Obj { members, .. } => members.iter().find(|m| m.0 == key).map(|m| &m.2),
            _ => None,
        }
    }
}

/// Adds a member; `None` for a repeated name (Claude Code keeps the last, an edit here would
/// change the first, so such a file is not edited at all).
fn push_unique(members: &mut Vec<(String, usize, Node)>, m: (String, usize, Node)) -> Option<()> {
    if members.iter().any(|o| o.0 == m.0) {
        return None;
    }
    members.push(m);
    Some(())
}

struct Reader<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

const MAX_DEPTH: usize = 128;

impl Reader<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Option<()> {
        self.ws();
        (self.s.get(self.i) == Some(&c)).then(|| self.i += 1)
    }

    fn value(&mut self) -> Option<Node> {
        self.ws();
        let start = self.i;
        match *self.s.get(self.i)? {
            b'{' => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return None;
                }
                self.i += 1;
                let mut members = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b'}') {
                    self.i += 1;
                } else {
                    loop {
                        self.ws();
                        let key_at = self.i;
                        let Node::Str { value: key, .. } = self.value()? else {
                            return None;
                        };
                        self.eat(b':')?;
                        let v = self.value()?;
                        push_unique(&mut members, (key, key_at, v))?;
                        self.ws();
                        match self.s.get(self.i)? {
                            b',' => self.i += 1,
                            b'}' => {
                                self.i += 1;
                                break;
                            }
                            _ => return None,
                        }
                    }
                }
                self.depth -= 1;
                Some(Node::Obj {
                    start,
                    end: self.i,
                    members,
                })
            }
            b'[' => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return None;
                }
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                } else {
                    loop {
                        items.push(self.value()?);
                        self.ws();
                        match self.s.get(self.i)? {
                            b',' => self.i += 1,
                            b']' => {
                                self.i += 1;
                                break;
                            }
                            _ => return None,
                        }
                    }
                }
                self.depth -= 1;
                Some(Node::Arr {
                    start,
                    end: self.i,
                    items,
                })
            }
            b'"' => {
                self.i += 1;
                while *self.s.get(self.i)? != b'"' {
                    self.i += if self.s[self.i] == b'\\' { 2 } else { 1 };
                }
                self.i += 1;
                let value = serde_json::from_slice::<String>(&self.s[start..self.i]).ok()?;
                Some(Node::Str {
                    start,
                    end: self.i,
                    value,
                })
            }
            _ => {
                while self.i < self.s.len()
                    && !matches!(
                        self.s[self.i],
                        b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r'
                    )
                {
                    self.i += 1;
                }
                // Validates the scalar (number, true, false, null).
                serde_json::from_slice::<serde_json::Value>(&self.s[start..self.i]).ok()?;
                (self.i > start).then_some(Node::Other { start, end: self.i })
            }
        }
    }
}

/// The document's top object, or `None` for anything that is not one JSON object.
fn parse(text: &str) -> Option<Node> {
    let mut r = Reader {
        s: text.as_bytes(),
        i: 0,
        depth: 0,
    };
    let top = r.value()?;
    r.ws();
    (r.i == text.len() && matches!(top, Node::Obj { .. })).then_some(top)
}

/// The leading whitespace of the line holding byte `at`.
fn line_indent(text: &str, at: usize) -> &str {
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[line_start..];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// The indent of a container's members: the first member's line indent when it starts its own
/// line, else the container's indent plus two spaces.
fn member_indent(text: &str, container_start: usize, first: Option<usize>) -> String {
    if let Some(f) = first {
        let before = &text[..f];
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        if before[line_start..].trim().is_empty() {
            return before[line_start..].to_owned();
        }
    }
    format!("{}  ", line_indent(text, container_start))
}

/// Inserts `item` (already indented for continuation lines) as the last member/item of the
/// container spanning `start..end`, whose current entries start at `first`/end at `last_end`.
fn insert_last(
    text: &str,
    start: usize,
    end: usize,
    first: Option<usize>,
    last_end: Option<usize>,
    item: &str,
) -> String {
    let ind = member_indent(text, start, first);
    let close_ind = line_indent(text, start);
    let item = item.replace('\n', &format!("\n{ind}"));
    match last_end {
        Some(at) => format!("{},\n{ind}{item}{}", &text[..at], &text[at..]),
        None => format!(
            "{}\n{ind}{item}\n{close_ind}{}",
            &text[..=start],
            &text[end - 1..]
        ),
    }
}

/// Removes entry `k` of `entries` (spans), including one separating comma.
fn remove_entry(
    text: &str,
    open: usize,
    close: usize,
    entries: &[(usize, usize)],
    k: usize,
) -> String {
    let (s, e) = entries[k];
    if entries.len() == 1 {
        // The container becomes empty: `[]` / `{}`.
        return format!("{}{}", &text[..=open], &text[close - 1..]);
    }
    if k + 1 < entries.len() {
        format!("{}{}", &text[..s], &text[entries[k + 1].0..])
    } else {
        format!("{}{}", &text[..entries[k - 1].1], &text[e..])
    }
}

fn group_text(command: &str) -> String {
    let cmd = serde_json::to_string(command).unwrap_or_default();
    format!(
        "{{\n  \"hooks\": [\n    {{\n      \"type\": \"command\",\n      \"command\": {cmd}\n    }}\n  ]\n}}"
    )
}

/// Whether the group (a matcher group object) has a command hook that is ours.
fn group_is_ours(group: &Node) -> bool {
    match group.get("hooks") {
        Some(Node::Arr { items, .. }) => items
            .iter()
            .any(|h| matches!(h.get("command"), Some(Node::Str { value, .. }) if is_ours(value))),
        _ => false,
    }
}

/// The state of a settings text (`None`: the file does not exist).
pub(crate) fn state_of(text: Option<&str>) -> State {
    let Some(text) = text else {
        return State::NotEnabled;
    };
    let Some(top) = parse(text) else {
        return State::Unreadable;
    };
    let hooks = match top.get("hooks") {
        None => return State::NotEnabled,
        Some(h @ Node::Obj { .. }) => h,
        Some(_) => return State::Unreadable,
    };
    let mut all = true;
    for ev in EVENTS {
        match hooks.get(ev) {
            None => all = false,
            Some(Node::Arr { items, .. }) => all &= items.iter().any(group_is_ours),
            Some(_) => return State::Unreadable,
        }
    }
    if all {
        State::Enabled
    } else {
        State::NotEnabled
    }
}

/// The text with Inkterm's entries in both events; `None` when the text is not a settings
/// object this can edit. Unchanged when they are there already (idempotent).
pub(crate) fn enable_text(text: &str, command: &str) -> Option<String> {
    let mut text = if text.trim().is_empty() {
        "{}\n".to_owned()
    } else {
        text.to_owned()
    };
    for ev in EVENTS {
        let top = parse(&text)?;
        let Node::Obj {
            start,
            end,
            members,
        } = &top
        else {
            return None;
        };
        let Some(hooks) = top.get("hooks") else {
            let item = format!(
                "\"hooks\": {{\n  \"{ev}\": [\n    {}\n  ]\n}}",
                group_text(command).replace('\n', "\n    ")
            );
            text = insert_last(
                &text,
                *start,
                *end,
                members.first().map(|m| m.1),
                members.last().map(|m| m.2.end()),
                &item,
            );
            continue;
        };
        let Node::Obj {
            start: hs,
            end: he,
            members: hm,
        } = hooks
        else {
            return None;
        };
        match hooks.get(ev) {
            None => {
                let item = format!(
                    "\"{ev}\": [\n  {}\n]",
                    group_text(command).replace('\n', "\n  ")
                );
                text = insert_last(
                    &text,
                    *hs,
                    *he,
                    hm.first().map(|m| m.1),
                    hm.last().map(|m| m.2.end()),
                    &item,
                );
            }
            Some(Node::Arr {
                start: a,
                end: ae,
                items,
            }) => {
                if items.iter().any(group_is_ours) {
                    continue;
                }
                text = insert_last(
                    &text,
                    *a,
                    *ae,
                    items.first().map(Node::start),
                    items.last().map(Node::end),
                    &group_text(command),
                );
            }
            Some(_) => return None,
        }
    }
    Some(text)
}

/// The text without Inkterm's entries; containers that only held them go too. `None` when
/// the text is not a settings object this can edit.
pub(crate) fn remove_text(text: &str) -> Option<String> {
    let mut text = text.to_owned();
    loop {
        let top = parse(&text)?;
        let Some(hooks) = top.get("hooks") else {
            return Some(text);
        };
        let Node::Obj {
            start: hs,
            end: he,
            members: hm,
        } = hooks
        else {
            return None;
        };
        let mut edited = None;
        'find: for (mi, (_, _, ev)) in hm.iter().enumerate() {
            let Node::Arr {
                start: a,
                end: ae,
                items,
            } = ev
            else {
                continue;
            };
            for (gi, group) in items.iter().enumerate() {
                let Some(Node::Arr {
                    start: hs2,
                    end: he2,
                    items: handlers,
                }) = group.get("hooks")
                else {
                    continue;
                };
                for (k, h) in handlers.iter().enumerate() {
                    if !matches!(h.get("command"), Some(Node::Str { value, .. }) if is_ours(value))
                    {
                        continue;
                    }
                    edited = Some(if handlers.len() > 1 {
                        let spans: Vec<_> = handlers.iter().map(|n| (n.start(), n.end())).collect();
                        remove_entry(&text, *hs2, *he2, &spans, k)
                    } else if items.len() > 1 {
                        let spans: Vec<_> = items.iter().map(|n| (n.start(), n.end())).collect();
                        remove_entry(&text, *a, *ae, &spans, gi)
                    } else if hm.len() > 1 {
                        let spans: Vec<_> = hm.iter().map(|m| (m.1, m.2.end())).collect();
                        remove_entry(&text, *hs, *he, &spans, mi)
                    } else {
                        // `hooks` held only Inkterm's entries: the member goes.
                        let Node::Obj {
                            start,
                            end,
                            members,
                        } = &top
                        else {
                            return None;
                        };
                        let at = members.iter().position(|m| m.0 == "hooks")?;
                        let spans: Vec<_> = members.iter().map(|m| (m.1, m.2.end())).collect();
                        remove_entry(&text, *start, *end, &spans, at)
                    });
                    break 'find;
                }
            }
        }
        match edited {
            Some(t) => text = t,
            None => return Some(text),
        }
    }
}

// ---- the file and the shim ----

/// Reads the settings file: `Ok(None)` when it does not exist.
fn read(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The current state of `home`'s Claude settings.
pub(crate) fn state(home: &Path) -> State {
    match read(&settings_path(home)) {
        Ok(t) => state_of(t.as_deref()),
        Err(_) => State::Unreadable,
    }
}

/// Copies the file to `<name>.<unix time>[-n].bak` (0600) beside it.
fn backup(path: &Path, text: &str) -> std::io::Result<PathBuf> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    for n in 0..1000 {
        let suffix = if n == 0 {
            String::new()
        } else {
            format!("-{n}")
        };
        let bak = path.with_file_name(format!("{name}.{secs}{suffix}.bak"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&bak)
        {
            Ok(mut f) => {
                f.write_all(text.as_bytes())?;
                f.sync_all()?;
                return Ok(bak);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no backup name"))
}

/// Writes `text` to `path` atomically (a temporary file beside it, then a rename), with
/// `mode`.
fn write_atomic(path: &Path, text: &str, mode: u32) -> std::io::Result<()> {
    let tmp = path.with_file_name(format!(
        ".{}.inkterm-{}",
        path.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    {
        let mut f = new_private(&tmp, mode)?;
        f.set_permissions(std::fs::Permissions::from_mode(mode))?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// A fresh file at `tmp` for a write-then-rename: a stale one is removed first, the open never
/// follows a symlink and fails on anything already there (`O_EXCL | O_NOFOLLOW`).
fn new_private(tmp: &Path, mode: u32) -> std::io::Result<std::fs::File> {
    match std::fs::remove_file(tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(mode)
        .open(tmp)
}

/// The real file behind `path` (a symlinked settings file is edited where it lives).
fn target(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Copies `mux` (the bundle's `inkterm-mux`) to the shim path: 0700 directory, 0755 file,
/// written beside it and renamed in (never copied over a binary in place, D-SS-71).
pub(crate) fn install_shim(mux: &Path, shim: &Path) -> std::io::Result<()> {
    let dir = shim
        .parent()
        .ok_or_else(|| std::io::Error::other("no shim dir"))?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let tmp = dir.join(format!(".inkterm-note.{}", std::process::id()));
    {
        let mut out = new_private(&tmp, 0o755)?;
        out.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        std::io::copy(&mut std::fs::File::open(mux)?, &mut out)?;
        out.sync_all()?;
    }
    std::fs::rename(&tmp, shim).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// At launch: an installed shim that differs from this build's `inkterm-mux` is replaced
/// (D-SS-49, "refreshed when the bundle's build changes"); nothing when none is installed.
pub(crate) fn refresh_shim(mux: &Path, shim: &Path) {
    let (Ok(a), Ok(b)) = (std::fs::read(mux), std::fs::read(shim)) else {
        return;
    };
    if a != b {
        match install_shim(mux, shim) {
            Ok(()) => tracing::info!("claude resume: shim refreshed"),
            Err(e) => tracing::warn!(error = %e, "claude resume: shim refresh failed"),
        }
    }
}

/// Reads the settings for an action: the text (`None`: no file), the real path and its mode.
fn load(home: &Path) -> Result<(Option<String>, PathBuf, u32), String> {
    let path = settings_path(home);
    let text = read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if state_of(text.as_deref()) == State::Unreadable {
        return Err(format!("{} is not a JSON settings file", path.display()));
    }
    let real = target(&path);
    let mode = std::fs::metadata(&real).map_or(0o600, |m| m.permissions().mode() & 0o7777);
    if let Some(t) = &text {
        backup(&real, t).map_err(|e| format!("backup failed: {e}"))?;
    }
    Ok((text, real, mode))
}

/// **Enable Claude resume**: a backup, the shim (`mux` is the bundle's `inkterm-mux`), then
/// Inkterm's hook entries merged in. A second call changes nothing but another backup.
///
/// # Errors
/// A message for the Settings window.
pub(crate) fn enable(home: &Path, mux: &Path) -> Result<State, String> {
    let (text, real, mode) = load(home)?;
    let shim = shim_path(home);
    // The text first: a file of an unexpected shape changes nothing but the backup.
    let new = enable_text(text.as_deref().unwrap_or(""), &command_for(&shim))
        .ok_or("the settings file has an unexpected shape")?;
    install_shim(mux, &shim).map_err(|e| format!("cannot install the shim: {e}"))?;
    if text.as_deref() != Some(new.as_str()) {
        if let Some(dir) = real.parent() {
            let _ = std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir);
        }
        write_atomic(&real, &new, mode).map_err(|e| format!("write failed: {e}"))?;
    }
    Ok(state(home))
}

/// **Remove Claude resume**: a backup, exactly Inkterm's entries removed, then the shim.
///
/// # Errors
/// A message for the Settings window.
pub(crate) fn remove(home: &Path) -> Result<State, String> {
    let (text, real, mode) = load(home)?;
    if let Some(text) = text {
        let new = remove_text(&text).ok_or("the settings file has an unexpected shape")?;
        if new != text {
            write_atomic(&real, &new, mode).map_err(|e| format!("write failed: {e}"))?;
        }
    }
    let _ = std::fs::remove_file(shim_path(home));
    Ok(state(home))
}

/// The home directory (`$HOME`).
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// The bundle's `inkterm-mux`, beside this executable.
fn mux_exe() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|e| inkterm_mux::client::sibling_exe(&e))
}

/// The Settings button's action: `false` reads the state, `true` enables (when not enabled)
/// or removes (when enabled).
///
/// # Errors
/// A message for the user.
pub(crate) fn settings_action(act: bool) -> Result<State, String> {
    let home = home().ok_or("HOME is not set")?;
    if !act {
        return Ok(state(&home));
    }
    match state(&home) {
        State::Enabled => remove(&home),
        State::NotEnabled => {
            let mux = mux_exe().ok_or("cannot find inkterm-mux")?;
            if !mux.is_file() {
                return Err(format!("{} is missing", mux.display()));
            }
            enable(&home, &mux)
        }
        State::Unreadable => Err(format!(
            "{} is not a JSON settings file",
            settings_path(&home).display()
        )),
    }
}

/// At launch: refreshes an installed shim from this build (D-SS-49).
pub(crate) fn refresh_installed_shim() {
    if let (Some(home), Some(mux)) = (home(), mux_exe()) {
        refresh_shim(&mux, &shim_path(&home));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: &str =
        "'/Users/u/Library/Application Support/Inkterm/bin/inkterm-note' --agent claude";

    /// A settings file with foreign keys and a foreign (herdr-like) hook in each event.
    const FIXTURE: &str = r#"{
  "model": "opus",
  "permissions": {
    "allow": ["Bash(ls:*)"]
  },
  "hooks": {
    "SessionStart": [
      {
        "matcher": "startup",
        "hooks": [
          { "type": "command", "command": "herdr hook session-start" }
        ]
      }
    ],
    "Stop": [
      { "hooks": [{ "type": "command", "command": "afplay x.aiff" }] }
    ]
  },
  "zz_last": true
}
"#;

    fn json(t: &str) -> serde_json::Value {
        serde_json::from_str(t).expect("valid json")
    }

    #[test]
    fn enable_adds_one_entry_per_event_and_keeps_the_rest_byte_for_byte() {
        let on = enable_text(FIXTURE, CMD).unwrap();
        assert_eq!(state_of(Some(&on)), State::Enabled);
        let v = json(&on);
        assert_eq!(v["hooks"]["SessionStart"].as_array().unwrap().len(), 2);
        assert_eq!(v["hooks"]["SessionEnd"].as_array().unwrap().len(), 1);
        assert_eq!(v["hooks"]["SessionStart"][1]["hooks"][0]["command"], CMD);
        assert_eq!(
            v["hooks"]["SessionStart"][0],
            json(FIXTURE)["hooks"]["SessionStart"][0]
        );
        // Foreign text unchanged: every line of the fixture is still there, in order.
        let mut lines = on.lines();
        for l in FIXTURE.lines() {
            assert!(lines.any(|m| m == l), "lost or moved: {l}\n{on}");
        }
        // Again: nothing changes.
        assert_eq!(enable_text(&on, CMD).unwrap(), on);
        // Remove: back to the original bytes.
        let off = remove_text(&on).unwrap();
        assert_eq!(off, FIXTURE, "\n{off}");
        assert_eq!(state_of(Some(&off)), State::NotEnabled);
        assert_eq!(remove_text(&off).unwrap(), off);
    }

    #[test]
    fn enable_and_remove_on_files_without_hooks() {
        for start in [
            "",
            "{}",
            "{}\n",
            "{\n  \"model\": \"opus\"\n}\n",
            "{\"a\":1}",
        ] {
            let on = enable_text(start, CMD).unwrap();
            assert_eq!(state_of(Some(&on)), State::Enabled, "{start:?} -> {on}");
            let v = json(&on);
            assert_eq!(v["hooks"]["SessionEnd"][0]["hooks"][0]["type"], "command");
            let off = remove_text(&on).unwrap();
            assert!(json(&off).get("hooks").is_none(), "{off}");
            if !start.is_empty() {
                assert_eq!(json(&off), json(start));
            }
        }
    }

    #[test]
    fn a_shared_group_keeps_its_foreign_handler() {
        let t = format!(
            r#"{{"hooks":{{"SessionEnd":[{{"hooks":[{{"type":"command","command":"x"}},{{"type":"command","command":{}}}]}}]}}}}"#,
            serde_json::to_string(CMD).unwrap()
        );
        let off = remove_text(&t).unwrap();
        assert_eq!(
            json(&off),
            json(r#"{"hooks":{"SessionEnd":[{"hooks":[{"type":"command","command":"x"}]}]}}"#)
        );
    }

    #[test]
    fn unreadable_shapes_are_refused() {
        for bad in [
            "[]",
            "{",
            "{\"hooks\": []}",
            "{\"hooks\": {\"SessionStart\": {}}}",
            "nul",
            "{\"hooks\": {}, \"hooks\": {}}",
            "{\"hooks\": {\"SessionEnd\": [], \"SessionEnd\": []}}",
        ] {
            assert_eq!(state_of(Some(bad)), State::Unreadable, "{bad}");
            assert!(enable_text(bad, CMD).is_none(), "{bad}");
            if !bad.contains("SessionStart") {
                assert!(remove_text(bad).is_none(), "{bad}");
            }
        }
        assert_eq!(state_of(None), State::NotEnabled);
    }

    /// The command as written runs through `sh -c` (what Claude Code does) and reaches the
    /// shim with `--agent claude`, a path with a space and a quote included.
    #[test]
    fn the_written_command_runs_the_shim_through_sh() {
        let td = tempfile::tempdir().unwrap();
        let shim = td.path().join("App Support/it's/inkterm-note");
        std::fs::create_dir_all(shim.parent().unwrap()).unwrap();
        let out = td.path().join("argv");
        std::fs::write(
            &shim,
            format!("#!/bin/sh\nprintf '%s|' \"$@\" > '{}'\n", out.display()),
        )
        .unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
        let text = enable_text("{}", &command_for(&shim)).unwrap();
        let v = json(&text);
        let cmd = v["hooks"]["SessionStart"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        let st = std::process::Command::new("/bin/sh")
            .args(["-c", cmd])
            .status()
            .unwrap();
        assert!(st.success());
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "--agent|claude|");
    }

    #[test]
    fn the_command_quotes_the_path_for_sh() {
        assert_eq!(
            command_for(Path::new("/a b/inkterm-note")),
            "'/a b/inkterm-note' --agent claude"
        );
        assert_eq!(
            command_for(Path::new("/it's/x")),
            r"'/it'\''s/x' --agent claude"
        );
    }

    #[test]
    /// AC-7.6 (T-SS-INTEG): enable, enable again, remove on a fixture settings file: a backup
    /// each time, one entry, then none; foreign hooks byte-identical; the file's mode kept.
    fn enable_enable_remove_backs_up_each_time_and_restores_the_bytes() {
        let td = tempfile::tempdir().unwrap();
        let home = td.path();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let settings = settings_path(home);
        std::fs::write(&settings, FIXTURE).unwrap();
        std::fs::set_permissions(&settings, std::fs::Permissions::from_mode(0o640)).unwrap();
        let mux = home.join("fake-mux");
        std::fs::write(&mux, b"binary").unwrap();
        let baks = || {
            std::fs::read_dir(home.join(".claude"))
                .unwrap()
                .filter(|e| {
                    e.as_ref()
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .ends_with(".bak")
                })
                .count()
        };
        assert_eq!(state(home), State::NotEnabled);
        assert_eq!(baks(), 0, "something was written before the action");
        assert_eq!(enable(home, &mux), Ok(State::Enabled));
        assert_eq!(baks(), 1);
        let once = std::fs::read_to_string(&settings).unwrap();
        assert_eq!(enable(home, &mux), Ok(State::Enabled));
        assert_eq!(baks(), 2);
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), once);
        assert_eq!(
            json(&once)["hooks"]["SessionEnd"].as_array().unwrap().len(),
            1,
            "{once}"
        );
        let shim = shim_path(home);
        assert_eq!(std::fs::read(&shim).unwrap(), b"binary");
        assert_eq!(
            std::fs::metadata(&shim).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(
            std::fs::metadata(shim.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&settings).unwrap().permissions().mode() & 0o777,
            0o640
        );
        let on = std::fs::read_to_string(&settings).unwrap();
        assert!(on.contains(&command_for(&shim)));
        assert_eq!(remove(home), Ok(State::NotEnabled));
        assert_eq!(baks(), 3);
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), FIXTURE);
        assert!(!shim.exists());
        for e in std::fs::read_dir(home.join(".claude")).unwrap() {
            let e = e.unwrap();
            if e.file_name().to_string_lossy().ends_with(".bak") {
                assert_eq!(e.metadata().unwrap().permissions().mode() & 0o777, 0o600);
            }
        }
    }
}
