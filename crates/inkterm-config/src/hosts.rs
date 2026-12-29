//! `hosts.toml` (FR-HOST-9): the gateways and hosts of `docs/specs/hosts.md`. The file holds no
//! secret; a password is in the login Keychain and only the helper reads it.
//!
//! [`parse()`] gives the whole list or the located errors that reject the file; the edits keep
//! every comment and every other entry as it is.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;
use std::path::Path;

use toml_edit::{Array, ArrayOfTables, Document, DocumentMut, Item, Table, TableLike, Value};

use crate::diag::{Diagnostic, Severity};
use crate::edit::EditError;

/// The file's name, beside `inkterm.toml`.
pub const FILE: &str = "hosts.toml";
/// Most hosts, and most gateways, of one file.
pub const MAX_ENTRIES: usize = 2000;
/// The name form of a PAM that takes the end server in the user name (D431).
pub const DEFAULT_FORM: &str = "{user}@{account}@{server}";
/// `form = "jump"`: the PAM is passed as a jump server.
const JUMP_FORM: &str = "jump";
/// Longest name, group or profile, characters.
const MAX_TEXT: usize = 80;
/// Longest gateway or host id.
pub const MAX_ID: usize = 48;

/// What a gateway is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A privileged-access server: the end server goes into the user name, or it is a jump.
    Pam,
    /// A plain `ProxyJump` server.
    Jump,
    /// A command of the person's own.
    Command,
}

impl Kind {
    /// The word of the file.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Pam => "pam",
            Self::Jump => "jump",
            Self::Command => "command",
        }
    }
}

/// How a login is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    /// A password from the Keychain.
    Password,
    /// A key of the person: `~/.ssh` or the agent.
    Key,
}

impl Login {
    fn word(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Key => "key",
        }
    }
}

/// A PAM, a jump server or a command that leads to the hosts behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gateway {
    /// The key of `[gateways.ID]`; also names the Keychain item. Never changes.
    pub id: String,
    /// The shown name.
    pub name: String,
    /// What it is.
    pub kind: Kind,
    /// Host name or IP address; empty for a command.
    pub address: String,
    /// The port of its `ssh`.
    pub port: u16,
    /// The person's user there.
    pub user: String,
    /// How the person logs in there.
    pub login: Login,
    /// The name form; `None` = the server is reached through `ProxyJump`.
    pub form: Option<String>,
    /// The user on the end servers, for the name form.
    pub account: Option<String>,
    /// Touch ID before use. Shown only: the Keychain item decides.
    pub touch: bool,
    /// The argument list of [`Kind::Command`], with the tokens of the name form.
    pub command: Vec<String>,
}

/// How a host is logged in to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HostLogin {
    /// The gateway's user and login (the default behind a gateway).
    #[default]
    Gateway,
    /// A login of the host's own (needed for a direct host).
    Own {
        /// The user; `None` leaves it to `ssh`.
        user: Option<String>,
        /// The way.
        login: Login,
        /// Touch ID before use of the password. Shown only.
        touch: bool,
    },
}

/// One end server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    /// Names the host in the session file and its Keychain item. Never changes.
    pub id: String,
    /// The shown name.
    pub name: String,
    /// The group it is listed under.
    pub group: Option<String>,
    /// Host name or IP address of the end server.
    pub address: String,
    /// The port of its `ssh`.
    pub port: u16,
    /// The id of the gateway; `None` = direct.
    pub through: Option<String>,
    /// The user on this server, for the name form; `None` = the gateway's `account`.
    pub account: Option<String>,
    /// How the person logs in on it.
    pub login: HostLogin,
    /// The profile of its window; `None` = a tab of the window in use.
    pub profile: Option<String>,
}

/// The content of `hosts.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hosts {
    /// In the order of the file.
    pub gateways: Vec<Gateway>,
    /// In the order of the file.
    pub hosts: Vec<Host>,
}

impl Hosts {
    /// Nothing to show.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.gateways.is_empty() && self.hosts.is_empty()
    }

    /// The gateway `id`.
    #[must_use]
    pub fn gateway(&self, id: &str) -> Option<&Gateway> {
        self.gateways.iter().find(|g| g.id == id)
    }

    /// The host `id`.
    #[must_use]
    pub fn host(&self, id: &str) -> Option<&Host> {
        self.hosts.iter().find(|h| h.id == id)
    }

    /// The gateway of `host`.
    #[must_use]
    pub fn through(&self, host: &Host) -> Option<&Gateway> {
        self.gateway(host.through.as_deref()?)
    }

    /// The hosts that go through the gateway `id`.
    pub fn users_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Host> {
        self.hosts
            .iter()
            .filter(move |h| h.through.as_deref() == Some(id))
    }
}

/// A host name or an IP address, nothing that `ssh` or its config file could read otherwise. The
/// helper has the same rule (`tests/data/names.txt` of `inkterm-askpass`).
#[must_use]
pub fn valid_host(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_:".contains(&b))
}

/// A user name, or a filled name form.
#[must_use]
pub fn valid_user(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 512
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+@\\$#:".contains(&b))
}

/// The account of the name form: a user without an `@`, so that it cannot take the server's place.
#[must_use]
pub fn valid_account(s: &str) -> bool {
    valid_user(s) && !s.contains('@')
}

/// The id of a gateway or host.
#[must_use]
pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A name, group or profile: one line of plain text.
#[must_use]
pub fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= MAX_TEXT && !s.chars().any(char::is_control)
}

/// One part of a name form or of a command's argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part<'a> {
    Text(&'a str),
    Token(&'a str),
}

/// The parts of `form`; `None` for an unknown token or a lone brace.
fn parts(form: &str) -> Option<Vec<Part<'_>>> {
    let mut out = Vec::new();
    let mut rest = form;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('{') {
            let (name, r) = r.split_once('}')?;
            if !["user", "account", "server", "port"].contains(&name) {
                return None;
            }
            out.push(Part::Token(name));
            rest = r;
        } else {
            let end = rest.find('{').unwrap_or(rest.len());
            out.push(Part::Text(&rest[..end]));
            rest = &rest[end..];
        }
    }
    Some(out)
}

/// A usable name form: known tokens, the user and the server once each, text between two tokens.
#[must_use]
pub fn valid_form(form: &str) -> bool {
    let Some(p) = parts(form) else { return false };
    let once = |t| p.iter().filter(|x| **x == Part::Token(t)).count() == 1;
    let text = |t: &str| {
        t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+@\\$#:".contains(&b))
    };
    once("user")
        && once("server")
        && p.iter().all(|x| !matches!(x, Part::Text(t) if !text(t)))
        && p.windows(2)
            .all(|w| matches!(w[0], Part::Text(_)) || matches!(w[1], Part::Text(_)))
}

/// Whether `form` has the token `name` (without braces).
#[must_use]
pub fn has_token(form: &str, name: &str) -> bool {
    parts(form).is_some_and(|p| p.contains(&Part::Token(name)))
}

/// The values of the tokens.
#[derive(Debug, Clone, Copy)]
pub struct Tokens<'a> {
    /// `{user}`
    pub user: &'a str,
    /// `{account}`
    pub account: &'a str,
    /// `{server}`
    pub server: &'a str,
    /// `{port}`
    pub port: u16,
}

/// `form` with its tokens filled in; `None` for an unknown token.
#[must_use]
pub fn fill(form: &str, t: Tokens<'_>) -> Option<String> {
    let mut out = String::new();
    for p in parts(form)? {
        match p {
            Part::Text(s) => out.push_str(s),
            Part::Token("user") => out.push_str(t.user),
            Part::Token("account") => out.push_str(t.account),
            Part::Token("server") => out.push_str(t.server),
            Part::Token(_) => out.push_str(&t.port.to_string()),
        }
    }
    Some(out)
}

/// Why a gateway or host cannot be saved or used. The text is shown in the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The key of the file the problem is about.
    pub key: &'static str,
    /// What is wrong.
    pub text: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

fn problem(key: &'static str, text: impl Into<String>) -> Problem {
    Problem {
        key,
        text: text.into(),
    }
}

/// Checks one gateway by itself.
///
/// # Errors
/// The first field that is not usable.
pub fn check_gateway(g: &Gateway) -> Result<(), Problem> {
    if !valid_id(&g.id) {
        return Err(problem("id", "The id may have letters, digits, - and _"));
    }
    if !valid_text(&g.name) {
        return Err(problem("name", "Enter a name"));
    }
    if g.kind == Kind::Command {
        let Some(program) = g.command.first() else {
            return Err(problem("command", "Enter the command"));
        };
        if program.is_empty() || program.contains(['{', '}']) {
            return Err(problem(
                "command",
                "The program must be a plain name or path",
            ));
        }
        if g.command
            .iter()
            .any(|a| parts(a).is_none() || a.chars().any(char::is_control))
        {
            return Err(problem(
                "command",
                "Use only {user}, {account}, {server} and {port} in the command",
            ));
        }
        if !g.command.iter().any(|a| has_token(a, "server")) {
            return Err(problem("command", "The command needs {server}"));
        }
        if !g.user.is_empty() && !valid_user(&g.user) {
            return Err(problem(
                "user",
                "The user has a character that is not allowed",
            ));
        }
    } else {
        if !valid_host(&g.address) {
            return Err(problem("address", "Enter a host name or an IP address"));
        }
        if !valid_user(&g.user) {
            return Err(problem("user", "Enter the user"));
        }
    }
    if g.port == 0 {
        return Err(problem("port", "The port must be 1 to 65535"));
    }
    if g.form.as_deref().is_some_and(|f| !valid_form(f)) {
        return Err(problem(
            "form",
            "The name form needs {user} and {server} once each, with text between two tokens",
        ));
    }
    if g.account.as_deref().is_some_and(|a| !valid_account(a)) {
        return Err(problem(
            "account",
            "The account has a character that is not allowed",
        ));
    }
    Ok(())
}

/// Checks one host against the gateways of `list`.
///
/// # Errors
/// The first field that is not usable.
pub fn check_host(h: &Host, list: &Hosts) -> Result<(), Problem> {
    if !valid_id(&h.id) {
        return Err(problem("id", "The id may have letters, digits, - and _"));
    }
    if !valid_host(&h.address) {
        return Err(problem("address", "Enter a host name or an IP address"));
    }
    if !valid_text(&h.name) {
        return Err(problem("name", "Enter a name"));
    }
    if h.port == 0 {
        return Err(problem("port", "The port must be 1 to 65535"));
    }
    if h.group.as_deref().is_some_and(|g| !valid_text(g)) {
        return Err(problem(
            "group",
            "The group has a character that is not allowed",
        ));
    }
    if h.profile.as_deref().is_some_and(|p| !valid_text(p)) {
        return Err(problem(
            "profile",
            "The profile has a character that is not allowed",
        ));
    }
    if h.account.as_deref().is_some_and(|a| !valid_account(a)) {
        return Err(problem(
            "account",
            "The account has a character that is not allowed",
        ));
    }
    if let HostLogin::Own { user, login, .. } = &h.login {
        if user.as_deref().is_some_and(|u| !valid_user(u)) {
            return Err(problem(
                "user",
                "The user has a character that is not allowed",
            ));
        }
        if *login == Login::Password && user.is_none() {
            return Err(problem("user", "A saved password needs the user"));
        }
    }
    let Some(id) = h.through.as_deref() else {
        if h.login == HostLogin::Gateway {
            return Err(problem("login", "A direct host needs its own login"));
        }
        return Ok(());
    };
    let Some(g) = list.gateway(id) else {
        return Err(problem("through", format!("There is no gateway \"{id}\"")));
    };
    // Whether the tokens for the account and the port have a place.
    let (account, port) = if g.kind == Kind::Command {
        let needs = |t| g.command.iter().any(|a| has_token(a, t));
        (needs("account"), needs("port"))
    } else if let Some(f) = &g.form {
        (has_token(f, "account"), has_token(f, "port"))
    } else if h.address.eq_ignore_ascii_case(&g.address) {
        return Err(problem("address", "The host is its own gateway"));
    } else {
        return Ok(());
    };
    if h.login != HostLogin::Gateway {
        return Err(problem(
            "login",
            format!("\"{}\" makes the login on the server itself", g.name),
        ));
    }
    if account && h.account.is_none() && g.account.is_none() {
        return Err(problem("account", "Enter the account on the server"));
    }
    if !port && h.port != 22 {
        return Err(problem(
            "port",
            format!("\"{}\" has no {{port}} in its name form", g.name),
        ));
    }
    Ok(())
}

/// Reads the text of `hosts.toml`.
///
/// # Errors
/// The located errors; the whole file is then rejected.
pub fn parse(text: &str, file: Option<&Path>) -> Result<(Hosts, Vec<Diagnostic>), Vec<Diagnostic>> {
    let at = |span: Option<Range<usize>>, severity, message| {
        Diagnostic::at(severity, file, text, span.map_or(0, |s| s.start), message)
    };
    let doc = Document::parse(text).map_err(|e| {
        let first = e.message().lines().next().unwrap_or("not valid TOML");
        vec![at(e.span(), Severity::Error, first.to_owned())]
    })?;
    let mut r = Reader {
        errors: Vec::new(),
        warnings: Vec::new(),
        at: &at,
    };
    let mut out = Hosts::default();
    for (key, item) in doc.as_table() {
        match key {
            "gateways" => {
                let Some(t) = item.as_table_like() else {
                    r.error(item.span(), "gateways must be a table");
                    continue;
                };
                for (id, g) in t.iter() {
                    match g.as_table_like() {
                        Some(t) => out.gateways.extend(r.gateway(id, t, g.span())),
                        None => r.error(g.span(), &format!("gateways.{id} must be a table")),
                    }
                }
            }
            "hosts" => {}
            _ => r.warn(item.span(), &format!("unknown key {key}")),
        }
    }
    if let Some(item) = doc.as_table().get("hosts") {
        if let Some(list) = item.as_array_of_tables() {
            for t in list {
                if let Some(h) = r.host(t) {
                    r.add_host(&mut out, h, t.span());
                }
            }
        } else {
            r.error(item.span(), "hosts must be written as [[hosts]]");
        }
    }
    if out.hosts.len() > MAX_ENTRIES || out.gateways.len() > MAX_ENTRIES {
        r.error(None, &format!("more than {MAX_ENTRIES} entries"));
    }
    if r.errors.is_empty() {
        Ok((out, r.warnings))
    } else {
        Err(r.errors)
    }
}

type At<'a> = &'a dyn Fn(Option<Range<usize>>, Severity, String) -> Diagnostic;

struct Reader<'a> {
    errors: Vec<Diagnostic>,
    warnings: Vec<Diagnostic>,
    at: At<'a>,
}

impl Reader<'_> {
    fn error(&mut self, span: Option<Range<usize>>, m: &str) {
        self.errors
            .push((self.at)(span, Severity::Error, m.to_owned()));
    }

    fn warn(&mut self, span: Option<Range<usize>>, m: &str) {
        self.warnings
            .push((self.at)(span, Severity::Warning, m.to_owned()));
    }

    fn str(&mut self, t: &dyn TableLike, key: &str) -> Option<String> {
        let item = t.get(key)?;
        if let Some(s) = item.as_str() {
            return Some(s.to_owned());
        }
        self.error(item.span(), &format!("{key} must be a string"));
        None
    }

    fn port(&mut self, t: &dyn TableLike) -> u16 {
        let Some(item) = t.get("port") else { return 22 };
        let port = item.as_integer().and_then(|i| u16::try_from(i).ok());
        if let Some(p) = port.filter(|p| *p > 0) {
            return p;
        }
        self.error(item.span(), "port must be 1 to 65535");
        22
    }

    fn flag(&mut self, t: &dyn TableLike, key: &str) -> bool {
        let Some(item) = t.get(key) else { return true };
        item.as_bool().unwrap_or_else(|| {
            self.error(item.span(), &format!("{key} must be true or false"));
            true
        })
    }

    /// The word of `key` as one of `words`.
    fn word<T: Copy>(&mut self, t: &dyn TableLike, key: &str, words: &[(&str, T)]) -> Option<T> {
        let s = self.str(t, key)?;
        let found = words.iter().find(|(w, _)| *w == s).map(|(_, v)| *v);
        if found.is_none() {
            let all: Vec<&str> = words.iter().map(|(w, _)| *w).collect();
            self.error(
                t.get(key).and_then(Item::span),
                &format!("{key} must be one of: {}", all.join(", ")),
            );
        }
        found
    }

    fn unknown(&mut self, t: &dyn TableLike, known: &[&str]) {
        for (k, item) in t.iter() {
            if !known.contains(&k) {
                self.warn(item.span(), &format!("unknown key {k}"));
            }
        }
    }

    fn check(&mut self, t: &dyn TableLike, whole: Option<Range<usize>>, p: &Problem) {
        let span = t.get(p.key).and_then(Item::span).or(whole);
        self.error(span, &format!("{}: {}", p.key, p.text));
    }

    fn gateway(
        &mut self,
        id: &str,
        t: &dyn TableLike,
        span: Option<Range<usize>>,
    ) -> Option<Gateway> {
        let before = self.errors.len();
        self.unknown(
            t,
            &[
                "name", "kind", "address", "port", "user", "login", "form", "account", "touch_id",
                "command",
            ],
        );
        let kind = self.word(
            t,
            "kind",
            &[
                ("pam", Kind::Pam),
                ("jump", Kind::Jump),
                ("command", Kind::Command),
            ],
        );
        if t.get("kind").is_none() {
            self.error(span.clone(), &format!("gateways.{id} has no kind"));
        }
        let kind = kind.unwrap_or(Kind::Jump);
        let form = match self.str(t, "form") {
            Some(f) if f == JUMP_FORM => None,
            Some(f) => Some(f),
            None if kind == Kind::Pam => Some(DEFAULT_FORM.to_owned()),
            None => None,
        };
        if form.is_some() && kind != Kind::Pam {
            self.error(
                t.get("form").and_then(Item::span),
                "form is for kind = \"pam\"",
            );
        }
        let mut command = Vec::new();
        if let Some(item) = t.get("command") {
            match item.as_array() {
                Some(a) if a.iter().all(|v| v.as_str().is_some()) => {
                    command.extend(a.iter().filter_map(Value::as_str).map(str::to_owned));
                }
                _ => self.error(item.span(), "command must be a list of strings"),
            }
        }
        let g = Gateway {
            id: id.to_owned(),
            name: self.str(t, "name").unwrap_or_else(|| id.to_owned()),
            kind,
            address: self.str(t, "address").unwrap_or_default(),
            port: self.port(t),
            user: self.str(t, "user").unwrap_or_default(),
            login: self.login(t).unwrap_or(Login::Password),
            form,
            account: self.str(t, "account"),
            touch: self.flag(t, "touch_id"),
            command,
        };
        if self.errors.len() == before
            && let Err(p) = check_gateway(&g)
        {
            self.check(t, span, &p);
        }
        (self.errors.len() == before).then_some(g)
    }

    fn login(&mut self, t: &dyn TableLike) -> Option<Login> {
        self.word(
            t,
            "login",
            &[("password", Login::Password), ("key", Login::Key)],
        )
    }

    fn host(&mut self, t: &dyn TableLike) -> Option<Host> {
        let before = self.errors.len();
        self.unknown(
            t,
            &[
                "id", "name", "group", "address", "port", "through", "account", "user", "login",
                "touch_id", "profile",
            ],
        );
        let address = self.str(t, "address").unwrap_or_default();
        let name = self.str(t, "name");
        let id = self
            .str(t, "id")
            .unwrap_or_else(|| slug(name.as_deref().unwrap_or(&address)));
        let through = self.str(t, "through");
        let user = self.str(t, "user");
        let login = self.login(t);
        let own = through.is_none() || user.is_some() || login.is_some();
        let touch = self.flag(t, "touch_id");
        let h = Host {
            id,
            name: name.unwrap_or_else(|| address.clone()),
            group: self.str(t, "group"),
            address,
            port: self.port(t),
            through,
            account: self.str(t, "account"),
            login: if own {
                HostLogin::Own {
                    user,
                    login: login.unwrap_or(Login::Key),
                    touch,
                }
            } else {
                HostLogin::Gateway
            },
            profile: self.str(t, "profile"),
        };
        (self.errors.len() == before).then_some(h)
    }

    fn add_host(&mut self, out: &mut Hosts, h: Host, span: Option<Range<usize>>) {
        if out.host(&h.id).is_some() {
            self.error(span, &format!("two hosts have the id \"{}\"", h.id));
        } else if let Err(p) = check_host(&h, out) {
            self.error(span, &format!("host \"{}\": {}: {}", h.id, p.key, p.text));
        } else {
            out.hosts.push(h);
        }
    }
}

/// An id made from a name: lower-case letters, digits and single dashes.
#[must_use]
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= MAX_ID {
            break;
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() { "host" } else { out }.to_owned()
}

/// [`slug`] of `name` that `taken` does not have yet.
#[must_use]
pub fn free_id(name: &str, taken: &BTreeSet<String>) -> String {
    let base = slug(name);
    if !taken.contains(&base) {
        return base;
    }
    let base: String = base.chars().take(MAX_ID - 6).collect();
    // One more number than there are ids: one of them is free.
    (2..taken.len() + 3)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken.contains(id))
        .unwrap_or(base)
}

/// The head of a new file.
const HEAD: &str = "\
# Hosts and gateways of Inkterm. There is no password in this file: it can be given to a colleague,
# who enters a password of their own.
";

/// A document under edit, with the comments of a file that has nothing else in it: `toml_edit`
/// would put a new table above them.
struct Edit {
    head: String,
    doc: DocumentMut,
}

fn open(text: &str) -> Result<Edit, EditError> {
    let doc = text
        .parse::<DocumentMut>()
        .map_err(|e| EditError::Syntax(e.to_string()))?;
    if !doc.as_table().is_empty() {
        let head = String::new();
        return Ok(Edit { head, doc });
    }
    let text = if text.trim().is_empty() { HEAD } else { text };
    Ok(Edit {
        head: format!("{}\n\n", text.trim_end()),
        doc: DocumentMut::new(),
    })
}

impl Edit {
    fn text(&self) -> String {
        let doc = self.doc.to_string();
        if self.head.is_empty() {
            return doc;
        }
        format!("{}{}", self.head, doc.trim_start_matches('\n'))
    }
}

/// Sets `key`, or removes it for `None`. The value keeps the comment behind it.
fn put(t: &mut dyn TableLike, key: &str, value: Option<Value>) {
    let Some(mut v) = value else {
        t.remove(key);
        return;
    };
    if let Some(old) = t.get(key).and_then(Item::as_value) {
        *v.decor_mut() = old.decor().clone();
    }
    match t.get_mut(key) {
        Some(item) => *item = Item::Value(v),
        None => {
            t.insert(key, Item::Value(v));
        }
    }
}

fn port(p: u16) -> Option<Value> {
    (p != 22).then(|| Value::from(i64::from(p)))
}

/// `text` with the gateway `g` added, or changed in its place.
///
/// # Errors
/// The text is not TOML, or `gateways` is not a table.
pub fn set_gateway(file: &str, g: &Gateway) -> Result<String, EditError> {
    let mut edit = open(file)?;
    let doc = &mut edit.doc;
    let gateways = doc.entry("gateways").or_insert_with(|| {
        let mut t = Table::new();
        t.set_implicit(true);
        Item::Table(t)
    });
    let shape = || EditError::Shape("gateways is not a table".to_owned());
    let all = gateways.as_table_like_mut().ok_or_else(shape)?;
    if all.get(&g.id).is_none() {
        all.insert(&g.id, Item::Table(Table::new()));
    }
    let t = all
        .get_mut(&g.id)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(shape)?;
    let ssh = g.kind != Kind::Command;
    put(t, "name", Some(Value::from(&g.name)));
    put(t, "kind", Some(Value::from(g.kind.word())));
    put(t, "address", ssh.then(|| Value::from(&g.address)));
    put(t, "port", port(g.port));
    put(
        t,
        "user",
        (!g.user.is_empty()).then(|| Value::from(&g.user)),
    );
    put(t, "login", ssh.then(|| Value::from(g.login.word())));
    let form = (g.kind == Kind::Pam).then(|| g.form.as_deref().unwrap_or(JUMP_FORM));
    put(t, "form", form.map(Value::from));
    put(t, "account", g.account.as_deref().map(Value::from));
    let touch = ssh && g.login == Login::Password;
    put(t, "touch_id", touch.then(|| Value::from(g.touch)));
    let command =
        (!ssh).then(|| Value::Array(g.command.iter().map(String::as_str).collect::<Array>()));
    put(t, "command", command);
    Ok(edit.text())
}

/// `text` without the gateway `id`.
///
/// # Errors
/// The text is not TOML.
pub fn remove_gateway(file: &str, id: &str) -> Result<String, EditError> {
    let mut edit = open(file)?;
    let doc = &mut edit.doc;
    if let Some(t) = doc.get_mut("gateways").and_then(Item::as_table_like_mut) {
        t.remove(id);
    }
    Ok(edit.text())
}

/// `text` with the host `h` added at the end, or changed in its place.
///
/// # Errors
/// The text is not TOML, or `hosts` is not `[[hosts]]`.
pub fn set_host(file: &str, h: &Host) -> Result<String, EditError> {
    let mut edit = open(file)?;
    let doc = &mut edit.doc;
    let list = doc
        .entry("hosts")
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()))
        .as_array_of_tables_mut()
        .ok_or_else(|| EditError::Shape("hosts is not [[hosts]]".to_owned()))?;
    let at = list.iter().position(|t| id_of(t).as_deref() == Some(&h.id));
    if at.is_none() {
        list.push(Table::new());
    }
    let at = at.unwrap_or(list.len() - 1);
    let t = list
        .get_mut(at)
        .ok_or_else(|| EditError::Shape("hosts is not [[hosts]]".to_owned()))?;
    put(t, "id", Some(Value::from(h.id.as_str())));
    put(t, "name", Some(Value::from(&h.name)));
    put(t, "group", h.group.as_deref().map(Value::from));
    put(t, "address", Some(Value::from(&h.address)));
    put(t, "port", port(h.port));
    put(t, "through", h.through.as_deref().map(Value::from));
    put(t, "account", h.account.as_deref().map(Value::from));
    let (user, login, touch) = match &h.login {
        HostLogin::Gateway => (None, None, None),
        HostLogin::Own { user, login, touch } => (
            user.as_deref(),
            Some(login.word()),
            (*login == Login::Password).then_some(*touch),
        ),
    };
    put(t, "user", user.map(Value::from));
    put(t, "login", login.map(Value::from));
    put(t, "touch_id", touch.map(Value::from));
    put(t, "profile", h.profile.as_deref().map(Value::from));
    Ok(edit.text())
}

/// The id [`parse()`] gives to the host of `t`.
fn id_of(t: &Table) -> Option<String> {
    let get = |k| t.get(k).and_then(Item::as_str);
    get("id")
        .map(str::to_owned)
        .or_else(|| get("name").or_else(|| get("address")).map(slug))
}

/// `text` without the host `id`.
///
/// # Errors
/// The text is not TOML.
pub fn remove_host(file: &str, id: &str) -> Result<String, EditError> {
    let mut edit = open(file)?;
    let doc = &mut edit.doc;
    if let Some(list) = doc.get_mut("hosts").and_then(Item::as_array_of_tables_mut) {
        list.retain(|t| id_of(t).as_deref() != Some(id));
    }
    Ok(edit.text())
}

#[cfg(test)]
mod tests;
