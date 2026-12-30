//! `hosts.toml` (FR-HOST-11): the logins, gateways and hosts of `docs/specs/hosts.md`. The file holds no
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
/// Most hosts, gateways or logins of one file.
pub const MAX_ENTRIES: usize = 2000;
/// The login name of [`Next::Name`] when the file has none (D441).
pub const DEFAULT_FORM: &str = "{user}@{account}@{server}";
/// The command of [`Next::Type`] when the file has none.
pub const DEFAULT_COMMAND: &str = "ssh {login}@{server}";
/// The login name on a server behind [`Next::Jump`] when the file has none (D452).
pub const DEFAULT_NAME: &str = "{login}";
/// The login name at the first server of a gateway when the file has none (D452).
pub const FIRST_NAME: &str = "{user}";
/// Most servers of one gateway (D453).
pub const MAX_STEPS: usize = 4;
/// Longest typed command.
const MAX_COMMAND: usize = 400;
/// Longest name, group or profile, characters.
const MAX_TEXT: usize = 80;
/// Longest gateway or host id.
pub const MAX_ID: usize = 48;

/// How a login proves itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// A password from the Keychain.
    Password,
    /// A key of the person: `~/.ssh` or the agent.
    Key,
}

impl Method {
    /// The word of the file.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Key => "key",
        }
    }
}

/// Who the person is: saved once, used wherever it is needed (D442).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    /// The key of `[logins.ID]`; also names the Keychain item. Never changes.
    pub id: String,
    /// The user, without the domain.
    pub user: String,
    /// The domain; `None` = a local user.
    pub domain: Option<String>,
    /// Password or key.
    pub method: Method,
    /// Touch ID before use. Shown only: the Keychain item decides.
    pub touch: bool,
}

impl Login {
    /// `user@domain`, or the user alone. Also the shown name.
    #[must_use]
    pub fn name(&self) -> String {
        match &self.domain {
            Some(d) => format!("{}@{d}", self.user),
            None => self.user.clone(),
        }
    }
}

/// How the server after this one is reached (FR-HOST-5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// It stands in the login name of this server, which makes the login there itself.
    Name {
        /// The login name with its tokens.
        form: String,
        /// The user on the next server.
        account: Option<String>,
    },
    /// Through this server with `ProxyJump`.
    Jump {
        /// The login name on the next server, with its tokens.
        user: String,
    },
    /// By a command that Inkterm types in this server's shell.
    Type {
        /// The command with its tokens.
        command: String,
        /// What the shell's line ends in, when it is not found by itself.
        prompt: Option<String>,
        /// What the question for the password ends in, when it is not found by itself.
        password: Option<String>,
    },
}

impl Next {
    /// The word of the file.
    #[must_use]
    pub fn word(&self) -> &'static str {
        match self {
            Self::Name { .. } => "name",
            Self::Jump { .. } => "jump",
            Self::Type { .. } => "type",
        }
    }
}

/// One server on the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Host name or IP address.
    pub address: String,
    /// The port of its `ssh`.
    pub port: u16,
    /// How it goes on from here.
    pub next: Next,
}

/// The way to the hosts behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gateway {
    /// The key of `[gateways.ID]`. Never changes.
    pub id: String,
    /// The shown name.
    pub name: String,
    /// The id of the login used on the way and on the hosts.
    pub login: String,
    /// The login name at the first server, unless the next one stands in it.
    pub user: String,
    /// The servers in order; empty for a command of the person's own.
    pub steps: Vec<Step>,
    /// The argument list of the person's own command, with the tokens.
    pub command: Vec<String>,
}

impl Gateway {
    /// Whether it is a command of the person's own.
    #[must_use]
    pub fn is_command(&self) -> bool {
        self.steps.is_empty()
    }

    /// The account the last server puts on the host; `None` when the host has a login of its own.
    #[must_use]
    pub fn names_host(&self) -> Option<Option<&str>> {
        match self.steps.last().map(|s| &s.next) {
            Some(Next::Name { account, .. }) => Some(account.as_deref()),
            _ => None,
        }
    }

    /// Whether the last server needs the account on the host.
    #[must_use]
    pub fn wants_account(&self) -> bool {
        match self.steps.last().map(|s| &s.next) {
            Some(Next::Name { form, .. }) => has_token(form, "account"),
            Some(Next::Type { command, .. }) => has_token(command, "account"),
            Some(Next::Jump { .. }) => false,
            None => self.command.iter().any(|a| has_token(a, "account")),
        }
    }

    /// The word on its chip.
    #[must_use]
    pub fn word(&self) -> &'static str {
        if self.is_command() {
            "cmd"
        } else if self
            .steps
            .iter()
            .all(|s| matches!(s.next, Next::Jump { .. }))
        {
            "jump"
        } else {
            "PAM"
        }
    }

    /// The shown name of the server at `i`.
    #[must_use]
    pub fn step_name(&self, i: usize) -> String {
        step_name(i, self.steps.len(), self.word() == "jump")
    }
}

/// The shown name of the server at `i` of `len`; `jumps`: all are jump servers.
#[must_use]
pub fn step_name(i: usize, len: usize, jumps: bool) -> String {
    match (i, jumps) {
        (0, true) if len == 1 => "Jump server".to_owned(),
        (_, true) => format!("Jump server {}", i + 1),
        _ if i + 1 == len => "PAM server".to_owned(),
        (0, _) => "Jump server".to_owned(),
        _ => format!("Server {}", i + 1),
    }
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
    /// The user on it, when the gateway makes the login; `None` = the gateway's own.
    pub account: Option<String>,
    /// The id of its login; `None` = the gateway's, or for a direct host what `ssh` decides.
    pub login: Option<String>,
    /// The profile of its window; `None` = a tab of the window in use.
    pub profile: Option<String>,
}

/// The content of `hosts.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hosts {
    /// In the order of the file.
    pub logins: Vec<Login>,
    /// In the order of the file.
    pub gateways: Vec<Gateway>,
    /// In the order of the file.
    pub hosts: Vec<Host>,
}

impl Hosts {
    /// Nothing to show.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.logins.is_empty() && self.gateways.is_empty() && self.hosts.is_empty()
    }

    /// The login `id`.
    #[must_use]
    pub fn login(&self, id: &str) -> Option<&Login> {
        self.logins.iter().find(|l| l.id == id)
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

    /// The names of the gateways and hosts that name the login `id`.
    #[must_use]
    pub fn users_of_login(&self, id: &str) -> Vec<&str> {
        let gateways = self.gateways.iter().filter(|g| g.login == id);
        let hosts = self.hosts.iter().filter(|h| h.login.as_deref() == Some(id));
        gateways
            .map(|g| g.name.as_str())
            .chain(hosts.map(|h| h.name.as_str()))
            .collect()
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

/// The id of a login, gateway or host.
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

/// The names in braces.
const TOKENS: [&str; 6] = ["user", "domain", "login", "account", "server", "port"];

/// The parts of `form`; `None` for an unknown token or a lone brace.
fn parts(form: &str) -> Option<Vec<Part<'_>>> {
    let mut out = Vec::new();
    let mut rest = form;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('{') {
            let (name, r) = r.split_once('}')?;
            if !TOKENS.contains(&name) {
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

/// Text of a login name: letters, digits and `. _ - + @ \\ $ # :`.
fn name_text(t: &str) -> bool {
    t.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-+@\\$#:".contains(&b))
}

/// A usable login name of [`Next::Name`]: known tokens, the person and the server once each, text
/// between two tokens.
#[must_use]
pub fn valid_form(form: &str) -> bool {
    let Some(p) = parts(form) else { return false };
    let count = |t| p.iter().filter(|x| **x == Part::Token(t)).count();
    count("user") + count("login") == 1
        && count("server") == 1
        && p.iter()
            .all(|x| !matches!(x, Part::Text(t) if !name_text(t)))
        && p.windows(2)
            .all(|w| matches!(w[0], Part::Text(_)) || matches!(w[1], Part::Text(_)))
}

/// A usable login name of the person: `{user}`, `{login}` or `{domain}\\{user}`, for example.
#[must_use]
pub fn valid_name(form: &str) -> bool {
    parts(form).is_some_and(|p| {
        p.iter().any(|x| matches!(x, Part::Token("user" | "login")))
            && p.iter().all(|x| match x {
                Part::Text(t) => name_text(t),
                Part::Token(t) => ["user", "login", "domain"].contains(t),
            })
    })
}

/// A command Inkterm may type: one line of printable ASCII, known tokens, the server in it.
#[must_use]
pub fn valid_command(command: &str) -> bool {
    command.len() <= MAX_COMMAND
        && command.bytes().all(|b| (b' '..=b'~').contains(&b))
        && has_token(command, "server")
}

/// Whether `form` has the token `name` (without braces).
#[must_use]
pub fn has_token(form: &str, name: &str) -> bool {
    parts(form).is_some_and(|p| p.contains(&Part::Token(name)))
}

/// The values of the tokens.
#[derive(Debug, Clone, Copy)]
pub struct Tokens<'a> {
    /// `{user}`, `{domain}` and `{login}`
    pub login: &'a Login,
    /// `{account}`
    pub account: &'a str,
    /// `{server}`
    pub server: &'a str,
    /// `{port}`
    pub port: u16,
}

impl Tokens<'_> {
    fn value(&self, token: &str) -> String {
        match token {
            "user" => self.login.user.clone(),
            "domain" => self.login.domain.clone().unwrap_or_default(),
            "login" => self.login.name(),
            "account" => self.account.to_owned(),
            "server" => self.server.to_owned(),
            _ => self.port.to_string(),
        }
    }
}

/// `form` with its tokens filled in; `None` for an unknown token.
#[must_use]
pub fn fill(form: &str, t: Tokens<'_>) -> Option<String> {
    fill_with(form, |k| t.value(k))
}

/// The command to type: a value that a shell could read otherwise stands in `'`, and an `ssh`
/// that says no port gets the one that is not 22.
#[must_use]
pub fn fill_command(command: &str, t: Tokens<'_>) -> Option<String> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"._-+@:".contains(&b);
    let out = fill_with(command, |k| {
        let v = t.value(k);
        if v.bytes().all(plain) {
            v
        } else {
            // No value has a `'` in it (`valid_user`, `valid_host`).
            format!("'{v}'")
        }
    })?;
    Some(match out.strip_prefix("ssh ") {
        Some(rest) if t.port != 22 && !has_token(command, "port") => {
            format!("ssh -p {} {rest}", t.port)
        }
        _ => out,
    })
}

fn fill_with(form: &str, value: impl Fn(&str) -> String) -> Option<String> {
    let parts = parts(form)?;
    Some(
        parts
            .into_iter()
            .map(|p| match p {
                Part::Text(s) => s.to_owned(),
                Part::Token(k) => value(k),
            })
            .collect(),
    )
}

/// Why an entry cannot be saved or used. The text is shown in the form.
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

const BAD_ID: &str = "The id may have letters, digits, - and _";
const NO_HOST: &str = "Enter a host name or an IP address";
const NO_PORT: &str = "The port must be 1 to 65535";
const BAD_ACCOUNT: &str = "The account has a character that is not allowed";
const TOKENS_OF_COMMAND: &str =
    "Use only {user}, {domain}, {login}, {account}, {server} and {port} in the command";

fn ensure(ok: bool, key: &'static str, text: &str) -> Result<(), Problem> {
    if ok { Ok(()) } else { Err(problem(key, text)) }
}

/// Checks one login by itself.
///
/// # Errors
/// The first field that is not usable.
pub fn check_login(l: &Login) -> Result<(), Problem> {
    ensure(valid_id(&l.id), "id", BAD_ID)?;
    ensure(!l.user.is_empty(), "user", "Enter the user")?;
    ensure(
        valid_user(&l.user),
        "user",
        "The user has a character that is not allowed",
    )?;
    // With the domain apart, an `@` in the user would make two.
    ensure(
        l.domain.is_none() || !l.user.contains('@'),
        "user",
        "Write the domain in its own field",
    )?;
    ensure(
        l.domain.as_deref().is_none_or(valid_host),
        "domain",
        "The domain has a character that is not allowed",
    )
}

/// Checks the way of one gateway by itself. The number is the server the problem is about.
///
/// # Errors
/// The first field that is not usable.
pub fn check_steps(steps: &[Step]) -> Result<(), (usize, Problem)> {
    if steps.is_empty() || steps.len() > MAX_STEPS {
        let text = format!("A way has one to {MAX_STEPS} servers");
        return Err((0, problem("steps", text)));
    }
    for (i, s) in steps.iter().enumerate() {
        check_step(s).map_err(|p| (i, p))?;
        let before = i.checked_sub(1).map(|b| &steps[b].next);
        // Only `ProxyJump` keeps the next server within reach of the local `ssh` (D444).
        if !matches!(before, None | Some(Next::Jump { .. })) && !matches!(s.next, Next::Type { .. })
        {
            let text = "From here on Inkterm can only type the way to the next server";
            return Err((i, problem("next", text)));
        }
        if let Some(Next::Name { form, account }) = before
            && account.is_none()
            && has_token(form, "account")
        {
            let text = "Enter the account on this server";
            return Err((i - 1, problem("account", text)));
        }
        if matches!(before, Some(Next::Name { form, .. }) if s.port != 22 && !has_token(form, "port"))
        {
            let text = "The login name before has no {port}";
            return Err((i, problem("port", text)));
        }
        if let Next::Type { command, .. } = &s.next
            && i + 1 < steps.len()
            && has_token(command, "account")
        {
            let text = "{account} is only for the last server: it is the user on the host";
            return Err((i, problem("command", text)));
        }
        if steps[..i]
            .iter()
            .any(|b| b.address.eq_ignore_ascii_case(&s.address))
        {
            return Err((i, problem("address", "This server is already on the way")));
        }
    }
    Ok(())
}

fn check_step(s: &Step) -> Result<(), Problem> {
    ensure(valid_host(&s.address), "address", NO_HOST)?;
    ensure(s.port != 0, "port", NO_PORT)?;
    match &s.next {
        Next::Name { form, account } => {
            ensure(
                valid_form(form),
                "form",
                "The login name needs {user} and {server} once each, with text between two tokens",
            )?;
            ensure(
                account.as_deref().is_none_or(valid_account),
                "account",
                BAD_ACCOUNT,
            )
        }
        Next::Jump { user } => ensure(
            valid_name(user),
            "user",
            "The login name needs {user} or {login}",
        ),
        Next::Type {
            command,
            prompt,
            password,
        } => {
            ensure(
                has_token(command, "server"),
                "command",
                "The command needs {server}",
            )?;
            ensure(valid_command(command), "command", TOKENS_OF_COMMAND)?;
            let text = |t: &Option<String>| t.as_deref().is_none_or(valid_text);
            ensure(text(prompt), "prompt", "The prompt is one line of text")?;
            ensure(
                text(password),
                "password",
                "The question is one line of text",
            )
        }
    }
}

/// Checks one gateway against the logins of `list`.
///
/// # Errors
/// The first field that is not usable.
pub fn check_gateway(g: &Gateway, list: &Hosts) -> Result<(), Problem> {
    ensure(valid_id(&g.id), "id", BAD_ID)?;
    ensure(valid_text(&g.name), "name", "Enter a name")?;
    ensure(
        list.login(&g.login).is_some(),
        "login",
        "Choose the login of this gateway",
    )?;
    ensure(
        valid_name(&g.user),
        "user",
        "The login name needs {user} or {login}",
    )?;
    if !g.is_command() {
        ensure(
            g.command.is_empty(),
            "command",
            "A gateway has servers or a command, not both",
        )?;
        return check_steps(&g.steps).map_err(|(_, p)| p);
    }
    let Some(program) = g.command.first() else {
        return Err(problem("command", "Enter the command"));
    };
    ensure(
        !program.is_empty() && !program.contains(['{', '}']),
        "command",
        "The program must be a plain name or path",
    )?;
    let bad = |a: &String| parts(a).is_none() || a.chars().any(char::is_control);
    ensure(!g.command.iter().any(bad), "command", TOKENS_OF_COMMAND)?;
    ensure(
        g.command.iter().any(|a| has_token(a, "server")),
        "command",
        "The command needs {server}",
    )
}

/// Checks one host against the logins and gateways of `list`.
///
/// # Errors
/// The first field that is not usable.
pub fn check_host(h: &Host, list: &Hosts) -> Result<(), Problem> {
    ensure(valid_id(&h.id), "id", BAD_ID)?;
    ensure(valid_host(&h.address), "address", NO_HOST)?;
    ensure(valid_text(&h.name), "name", "Enter a name")?;
    ensure(h.port != 0, "port", NO_PORT)?;
    ensure(
        h.group.as_deref().is_none_or(valid_text),
        "group",
        "The group has a character that is not allowed",
    )?;
    ensure(
        h.profile.as_deref().is_none_or(valid_text),
        "profile",
        "The profile has a character that is not allowed",
    )?;
    ensure(
        h.account.as_deref().is_none_or(valid_account),
        "account",
        BAD_ACCOUNT,
    )?;
    if let Some(id) = h.login.as_deref()
        && list.login(id).is_none()
    {
        return Err(problem("login", format!("There is no login \"{id}\"")));
    }
    let Some(id) = h.through.as_deref() else {
        return Ok(());
    };
    let Some(g) = list.gateway(id) else {
        return Err(problem("through", format!("There is no gateway \"{id}\"")));
    };
    if g.steps
        .iter()
        .any(|s| s.address.eq_ignore_ascii_case(&h.address))
    {
        return Err(problem("address", "The host is on its own way"));
    }
    // Whether the tokens for the account and the port have a place.
    let port = match g.steps.last().map(|s| &s.next) {
        Some(Next::Name { form, .. }) => has_token(form, "port"),
        // `ssh` takes it as `-p`; another command has to say where it goes.
        Some(Next::Type { command, .. }) => {
            command.starts_with("ssh ") || has_token(command, "port")
        }
        Some(Next::Jump { .. }) => true,
        None => g.command.iter().any(|a| has_token(a, "port")),
    };
    let named = g.names_host();
    if named.is_some() && h.login.is_some() {
        return Err(problem(
            "login",
            format!("\"{}\" makes the login on the host itself", g.name),
        ));
    }
    if g.wants_account() && h.account.is_none() && named.flatten().is_none() {
        return Err(problem("account", "Enter the account on the host"));
    }
    if h.port != 22 && !port {
        return Err(problem(
            "port",
            format!("\"{}\" has no {{port}} in its last step", g.name),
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
            "logins" => {
                let Some(t) = item.as_table_like() else {
                    r.error(item.span(), "logins must be a table");
                    continue;
                };
                for (id, l) in t.iter() {
                    match l.as_table_like() {
                        Some(t) => out.logins.extend(r.login(id, t, l.span())),
                        None => r.error(l.span(), &format!("logins.{id} must be a table")),
                    }
                }
            }
            "gateways" | "hosts" => {}
            _ => r.warn(item.span(), &format!("unknown key {key}")),
        }
    }
    // After the logins, wherever they stand in the file.
    if let Some(item) = doc.as_table().get("gateways") {
        if let Some(t) = item.as_table_like() {
            for (id, g) in t.iter() {
                let Some(t) = g.as_table_like() else {
                    r.error(g.span(), &format!("gateways.{id} must be a table"));
                    continue;
                };
                if let Some(g) = r.gateway(id, t, g.span(), &out) {
                    out.gateways.push(g);
                }
            }
        } else {
            r.error(item.span(), "gateways must be a table");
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
    if [out.hosts.len(), out.gateways.len(), out.logins.len()]
        .iter()
        .any(|n| *n > MAX_ENTRIES)
    {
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

    fn login(&mut self, id: &str, t: &dyn TableLike, span: Option<Range<usize>>) -> Option<Login> {
        let before = self.errors.len();
        self.unknown(t, &["user", "domain", "method", "touch_id"]);
        let l = Login {
            id: id.to_owned(),
            user: self.str(t, "user").unwrap_or_default(),
            domain: self.str(t, "domain"),
            method: self
                .word(
                    t,
                    "method",
                    &[("password", Method::Password), ("key", Method::Key)],
                )
                .unwrap_or(Method::Password),
            touch: self.flag(t, "touch_id"),
        };
        if self.errors.len() == before
            && let Err(p) = check_login(&l)
        {
            self.check(t, span, &p);
        }
        (self.errors.len() == before).then_some(l)
    }

    fn gateway(
        &mut self,
        id: &str,
        t: &dyn TableLike,
        span: Option<Range<usize>>,
        list: &Hosts,
    ) -> Option<Gateway> {
        let before = self.errors.len();
        self.unknown(t, &["name", "login", "user", "steps", "command"]);
        let mut steps = Vec::new();
        let mut spans = Vec::new();
        match t.get("steps") {
            None => {}
            Some(item) if item.is_array_of_tables() => {
                for s in item.as_array_of_tables().into_iter().flatten() {
                    steps.extend(self.step(s));
                    spans.push(s);
                }
            }
            Some(item) => self.error(
                item.span(),
                "steps must be written as [[gateways.ID.steps]]",
            ),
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
            login: self.str(t, "login").unwrap_or_default(),
            user: self.str(t, "user").unwrap_or_else(|| FIRST_NAME.to_owned()),
            steps,
            command,
        };
        if self.errors.len() == before {
            // The place of a problem on the way is its server's table.
            if let (false, Err((i, p))) = (g.is_command(), check_steps(&g.steps)) {
                match spans.get(i) {
                    Some(s) => self.check(*s, s.span(), &p),
                    None => self.check(t, span, &p),
                }
            } else if let Err(p) = check_gateway(&g, list) {
                self.check(t, span, &p);
            }
        }
        (self.errors.len() == before).then_some(g)
    }

    fn step(&mut self, t: &Table) -> Option<Step> {
        #[derive(Clone, Copy)]
        enum Way {
            Name,
            Jump,
            Type,
        }
        let before = self.errors.len();
        let way = self.word(
            t,
            "next",
            &[
                ("name", Way::Name),
                ("jump", Way::Jump),
                ("type", Way::Type),
            ],
        );
        if t.get("next").is_none() {
            self.error(t.span(), "a step has no next: name, jump or type");
        }
        let own: &[&str] = match way {
            Some(Way::Name) => &["form", "account"],
            Some(Way::Jump) => &["user"],
            Some(Way::Type) => &["command", "prompt", "password"],
            None => return None,
        };
        let known: Vec<&str> = ["address", "port", "next"]
            .iter()
            .chain(own)
            .copied()
            .collect();
        self.unknown(t, &known);
        let mut text = |k: &str, or: &str| self.str(t, k).unwrap_or_else(|| or.to_owned());
        let next = match way? {
            Way::Name => Next::Name {
                form: text("form", DEFAULT_FORM),
                account: self.str(t, "account"),
            },
            Way::Jump => Next::Jump {
                user: text("user", DEFAULT_NAME),
            },
            Way::Type => Next::Type {
                command: text("command", DEFAULT_COMMAND),
                prompt: self.str(t, "prompt"),
                password: self.str(t, "password"),
            },
        };
        let s = Step {
            address: self.str(t, "address").unwrap_or_default(),
            port: self.port(t),
            next,
        };
        (self.errors.len() == before).then_some(s)
    }

    fn host(&mut self, t: &dyn TableLike) -> Option<Host> {
        let before = self.errors.len();
        self.unknown(
            t,
            &[
                "id", "name", "group", "address", "port", "through", "account", "login", "profile",
            ],
        );
        let address = self.str(t, "address").unwrap_or_default();
        let name = self.str(t, "name");
        let id = self
            .str(t, "id")
            .unwrap_or_else(|| slug(name.as_deref().unwrap_or(&address)));
        let through = self.str(t, "through");
        let h = Host {
            id,
            name: name.unwrap_or_else(|| address.clone()),
            group: self.str(t, "group"),
            address,
            port: self.port(t),
            through,
            account: self.str(t, "account"),
            login: self.str(t, "login"),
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
# Logins, gateways and hosts of Inkterm. There is no password in this file: it can be given to a colleague,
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

/// The table `[KIND.ID]`, made when it is not there.
fn named<'a>(
    doc: &'a mut DocumentMut,
    kind: &'static str,
    id: &str,
) -> Result<&'a mut dyn TableLike, EditError> {
    let all = doc.entry(kind).or_insert_with(|| {
        let mut t = Table::new();
        t.set_implicit(true);
        Item::Table(t)
    });
    let shape = || EditError::Shape(format!("{kind} is not a table"));
    let all = all.as_table_like_mut().ok_or_else(shape)?;
    if all.get(id).is_none() {
        all.insert(id, Item::Table(Table::new()));
    }
    all.get_mut(id)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(shape)
}

/// Sets `key` when it is in the file already or not the default.
fn put_unless(t: &mut dyn TableLike, key: &str, value: &str, default: &str) {
    if value != default || t.get(key).is_some() {
        put(t, key, Some(Value::from(value)));
    }
}

/// `text` with the login `l` added, or changed in its place.
///
/// # Errors
/// The text is not TOML, or `logins` is not a table.
pub fn set_login(file: &str, l: &Login) -> Result<String, EditError> {
    let mut edit = open(file)?;
    let t = named(&mut edit.doc, "logins", &l.id)?;
    put(t, "user", Some(Value::from(&l.user)));
    put(t, "domain", l.domain.as_deref().map(Value::from));
    put(t, "method", Some(Value::from(l.method.word())));
    let touch = (l.method == Method::Password).then(|| Value::from(l.touch));
    put(t, "touch_id", touch);
    Ok(edit.text())
}

/// `text` with the gateway `g` added, or changed in its place.
///
/// # Errors
/// The text is not TOML, or `gateways` is not a table.
pub fn set_gateway(file: &str, g: &Gateway) -> Result<String, EditError> {
    let mut edit = open(file)?;
    let t = named(&mut edit.doc, "gateways", &g.id)?;
    put(t, "name", Some(Value::from(&g.name)));
    put(t, "login", Some(Value::from(&g.login)));
    put_unless(t, "user", &g.user, FIRST_NAME);
    let command = g
        .is_command()
        .then(|| Value::Array(g.command.iter().map(String::as_str).collect::<Array>()));
    put(t, "command", command);
    if g.is_command() {
        t.remove("steps");
        return Ok(edit.text());
    }
    if t.get("steps").is_none() {
        t.insert("steps", Item::ArrayOfTables(ArrayOfTables::new()));
    }
    let steps = t
        .get_mut("steps")
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| EditError::Shape("steps is not [[gateways.ID.steps]]".to_owned()))?;
    while steps.len() > g.steps.len() {
        steps.remove(steps.len() - 1);
    }
    while steps.len() < g.steps.len() {
        steps.push(Table::new());
    }
    for (t, s) in steps.iter_mut().zip(&g.steps) {
        set_step(t, s);
    }
    Ok(edit.text())
}

fn set_step(t: &mut Table, s: &Step) {
    put(t, "address", Some(Value::from(&s.address)));
    put(t, "port", port(s.port));
    if t.get("next").and_then(Item::as_str) != Some(s.next.word()) {
        for k in ["form", "account", "user", "command", "prompt", "password"] {
            t.remove(k);
        }
    }
    put(t, "next", Some(Value::from(s.next.word())));
    match &s.next {
        Next::Name { form, account } => {
            put_unless(t, "form", form, DEFAULT_FORM);
            put(t, "account", account.as_deref().map(Value::from));
        }
        Next::Jump { user } => put_unless(t, "user", user, DEFAULT_NAME),
        Next::Type {
            command,
            prompt,
            password,
        } => {
            put_unless(t, "command", command, DEFAULT_COMMAND);
            put(t, "prompt", prompt.as_deref().map(Value::from));
            put(t, "password", password.as_deref().map(Value::from));
        }
    }
}

/// `text` without the login `id`.
///
/// # Errors
/// The text is not TOML.
pub fn remove_login(file: &str, id: &str) -> Result<String, EditError> {
    remove_named(file, "logins", id)
}

/// `text` without the gateway `id`.
///
/// # Errors
/// The text is not TOML.
pub fn remove_gateway(file: &str, id: &str) -> Result<String, EditError> {
    remove_named(file, "gateways", id)
}

fn remove_named(file: &str, kind: &str, id: &str) -> Result<String, EditError> {
    let mut edit = open(file)?;
    if let Some(t) = edit.doc.get_mut(kind).and_then(Item::as_table_like_mut) {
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
    // A name that only repeats the address would stay behind when the address changes.
    let name = (h.name != h.address).then(|| Value::from(&h.name));
    put(t, "name", name);
    put(t, "group", h.group.as_deref().map(Value::from));
    put(t, "address", Some(Value::from(&h.address)));
    put(t, "port", port(h.port));
    put(t, "through", h.through.as_deref().map(Value::from));
    put(t, "account", h.account.as_deref().map(Value::from));
    put(t, "login", h.login.as_deref().map(Value::from));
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
