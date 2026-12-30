//! The forms of a login, a gateway and a host without their window (FR-HOST-2 to FR-HOST-4): which
//! fields there are, what they start with, and what **Save** and **Delete** do. The window is
//! `settings::host_form`.

use std::collections::{BTreeMap, BTreeSet};

use inkterm_config::edit::EditError;
use inkterm_config::hosts::{
    self, DEFAULT_COMMAND, DEFAULT_FORM, DEFAULT_NAME, FIRST_NAME, Gateway, Host, Hosts, Login,
    MAX_STEPS, Method, Next, Problem, Step, has_token,
};
use inkterm_core::hosts::connect::{item_head, login_item, step_lines, way};

use super::helper::{Order, Secret};

/// Something the person did in the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// A field has another value.
    Changed,
    /// The button of this row.
    Press(Key),
    /// Save.
    Save,
    /// Save, then connect.
    Connect,
    /// Delete was pressed.
    Delete,
    /// Delete was confirmed.
    DeleteNow,
    /// Cancel, or the window was closed.
    Cancel,
}

/// A row of a form. A number is the place of a server on the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    /// The shown name.
    Name,
    /// The host's address.
    Address,
    /// The host's group.
    Group,
    /// The host's gateway.
    Through,
    /// Which login.
    Login,
    /// A login's domain.
    Domain,
    /// A login's user.
    User,
    /// Password or key.
    Method,
    /// The password.
    Password,
    /// When Touch ID is asked.
    Touch,
    /// The ready ways.
    Way,
    /// The person's own command.
    Command,
    /// The title of a server's card, with **Remove**.
    Card(u8),
    /// The server's address.
    At(u8),
    /// The account on it, which the server before gives.
    Account(u8),
    /// Opens what belongs to the way to the next server.
    Fold(u8),
    /// How the next server is reached.
    Next(u8),
    /// The person's login name at the first server.
    First,
    /// The login name with the next server in it.
    Form(u8),
    /// The login name on the server behind a jump.
    Jump(u8),
    /// The command to type.
    Typed(u8),
    /// The port of the server.
    Port(u8),
    /// The account on the hosts, which the last server gives.
    HostAccount,
    /// One more server.
    Add,
    /// Opens the host's rare fields.
    More,
    /// The host's port.
    HostPort,
    /// The host's profile.
    Profile,
    /// The answer to a question of a server; it may be seen.
    Code,
    /// Whether a typed password is saved.
    Keep,
}

/// How a field is filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Input {
    Text,
    /// A password: never filled in by the app.
    Secret,
    /// One of these: the value and its title.
    Pick(Vec<(String, String)>),
    /// The same as a row of segments.
    Segments(Vec<(String, String)>),
    /// A title; `true` with a **Remove** button.
    Title(bool),
    /// A button that looks like text.
    Button,
    /// A check mark with the label behind it.
    Check,
}

/// One row of a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) key: Key,
    pub(crate) label: &'static str,
    pub(crate) input: Input,
}

/// The values of the fields but the password.
pub(crate) type Values = BTreeMap<Key, String>;

/// What a row shows now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Look {
    pub(crate) on: bool,
    /// The small text under it.
    pub(crate) note: Option<String>,
    /// The grey text in an empty field.
    pub(crate) hint: String,
    /// The text of a title or a button, or the first choice of a pick.
    pub(crate) text: Option<String>,
    /// A title's **Remove** can be used.
    pub(crate) remove: bool,
}

/// What changes in `hosts.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Edit {
    SetLogin(Box<Login>),
    SetGateway(Box<Gateway>),
    SetHost(Box<Host>),
    RemoveLogin(String),
    RemoveGateway(String),
    RemoveHost(String),
}

impl Edit {
    fn apply(&self, file: &str) -> Result<String, EditError> {
        match self {
            Self::SetLogin(l) => hosts::set_login(file, l),
            Self::SetGateway(g) => hosts::set_gateway(file, g),
            Self::SetHost(h) => hosts::set_host(file, h),
            Self::RemoveLogin(id) => hosts::remove_login(file, id),
            Self::RemoveGateway(id) => hosts::remove_gateway(file, id),
            Self::RemoveHost(id) => hosts::remove_host(file, id),
        }
    }
}

/// The work of **Save** or **Delete**: the helper first, then the file, so that a password that
/// could not be saved leaves everything as it was.
#[derive(Debug, Default)]
pub(crate) struct Job {
    pub(crate) orders: Vec<Order>,
    pub(crate) edits: Vec<Edit>,
    /// The item with a new password: it is no longer on hold.
    pub(crate) fresh: Option<String>,
}

impl Job {
    /// The file's text after the change.
    pub(crate) fn apply(&self, file: &str) -> Result<String, EditError> {
        self.edits
            .iter()
            .try_fold(file.to_owned(), |text, e| e.apply(&text))
    }

    /// The host that was saved.
    pub(crate) fn host(&self) -> Option<&str> {
        self.edits.iter().find_map(|e| match e {
            Edit::SetHost(h) => Some(h.id.as_str()),
            _ => None,
        })
    }
}

/// What a form is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Login,
    Gateway,
    Host,
}

/// The entry a form is about; `None`: a new one.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Login(Option<Box<Login>>),
    Gateway(Option<Box<Gateway>>),
    Host(Option<Box<Host>>),
}

/// An open form.
#[derive(Debug)]
pub(crate) struct Form {
    entry: Entry,
    profiles: Vec<String>,
    /// Whether the Keychain has the login's password, once the helper said so.
    pub(crate) saved: Option<bool>,
    /// The ready way that is shown ([`WAYS`]).
    way: String,
    /// The number of servers.
    steps: u8,
    /// The server whose way on is open.
    open: Option<u8>,
    /// The rare fields of a host are open.
    more: bool,
}

/// The value of [`Key::Login`] for a login that is written in this form. Not an id.
const NEW: &str = "+";
/// The ready ways.
const WAYS: [(&str, &str); 4] = [
    ("jump", "Jump"),
    ("pam", "PAM"),
    ("both", "Jump + PAM"),
    ("command", "Own command"),
];
const LAST: u8 = MAX_STEPS as u8;

/// A field and what is wrong with it.
pub(crate) type Wrong = (Option<Key>, String);

fn wrong(key: Key, text: &str) -> Wrong {
    (Some(key), text.to_owned())
}

/// The field of a [`Problem`] of a login or a host.
fn of(p: Problem) -> Wrong {
    let key = match p.key {
        "address" => Key::Address,
        "port" => Key::HostPort,
        "group" => Key::Group,
        "through" => Key::Through,
        "login" => Key::Login,
        "user" => Key::User,
        "domain" => Key::Domain,
        "account" => Key::HostAccount,
        "command" => Key::Command,
        "profile" => Key::Profile,
        _ => Key::Name,
    };
    (Some(key), p.text)
}

fn pick(options: &[(&str, &str)]) -> Vec<(String, String)> {
    options
        .iter()
        .map(|(v, t)| ((*v).to_owned(), (*t).to_owned()))
        .collect()
}

/// `s` without the spaces around it, `None` when nothing is left.
fn some(s: &str) -> Option<String> {
    Some(s.trim()).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// Splits a command line into its arguments: spaces separate, `'` and `"` group. `None`: a quote
/// is left open.
fn split_args(line: &str) -> Option<Vec<String>> {
    let (mut out, mut word, mut quote) = (Vec::new(), None::<String>, None);
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => out.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    quote.is_none().then_some(out)
}

/// The command line [`split_args`] reads back as `args`.
fn join_args(args: &[String]) -> String {
    let quoted = |a: &String| {
        if !a.is_empty() && !a.contains(|c: char| c.is_whitespace() || c == '\'' || c == '"') {
            return a.clone();
        }
        // A piece without `'` in `'`, the `'` itself in `"`.
        let pieces: Vec<String> = a.split('\'').map(|p| format!("'{p}'")).collect();
        pieces.join("\"'\"")
    };
    args.iter().map(quoted).collect::<Vec<_>>().join(" ")
}

fn is(v: &Values, k: Key, s: &str) -> bool {
    v.get(&k).is_some_and(|x| x == s)
}

fn text(v: &Values, k: Key) -> String {
    v.get(&k).and_then(|s| some(s)).unwrap_or_default()
}

fn port(v: &Values, k: Key) -> Result<u16, Wrong> {
    match v.get(&k).and_then(|s| some(s)) {
        None => Ok(22),
        Some(p) => p
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(|| wrong(k, "The port must be 1 to 65535")),
    }
}

fn ids<'a>(all: impl Iterator<Item = &'a String>) -> BTreeSet<String> {
    all.cloned().collect()
}

/// `a, b, c and 2 more`.
fn few(names: &[&str]) -> String {
    let more = names.len().saturating_sub(3);
    let shown = names[..names.len() - more].join(", ");
    if more == 0 {
        shown
    } else {
        format!("{shown} and {more} more")
    }
}

fn set_defaults(v: &mut Values, i: u8) {
    v.insert(Key::Form(i), DEFAULT_FORM.into());
    v.insert(Key::Jump(i), DEFAULT_NAME.into());
    v.insert(Key::Typed(i), DEFAULT_COMMAND.into());
    v.insert(Key::Port(i), "22".into());
}

fn set_login(v: &mut Values, l: Option<&Login>) {
    let get = |f: fn(&Login) -> String| l.map(f).unwrap_or_default();
    v.insert(Key::Domain, get(|l| l.domain.clone().unwrap_or_default()));
    v.insert(Key::User, get(|l| l.user.clone()));
    let method = l.map_or(Method::Password, |l| l.method);
    v.insert(Key::Method, method.word().into());
    let touch = l.is_none_or(|l| l.touch);
    v.insert(Key::Touch, if touch { "yes" } else { "no" }.into());
}

/// The keys of one server's card.
fn card(i: u8) -> [Key; 9] {
    [
        Key::Card(i),
        Key::At(i),
        Key::Account(i),
        Key::Fold(i),
        Key::Next(i),
        Key::Form(i),
        Key::Jump(i),
        Key::Typed(i),
        Key::Port(i),
    ]
}

impl Form {
    /// The form of the entry `id` of `list` (`None`: a new one); `None` when it is gone.
    pub(crate) fn new(
        list: &Hosts,
        kind: Kind,
        id: Option<&str>,
        profiles: Vec<String>,
    ) -> Option<Self> {
        let entry = match (kind, id) {
            (Kind::Login, None) => Entry::Login(None),
            (Kind::Login, Some(id)) => Entry::Login(Some(Box::new(list.login(id)?.clone()))),
            (Kind::Gateway, None) => Entry::Gateway(None),
            (Kind::Gateway, Some(id)) => Entry::Gateway(Some(Box::new(list.gateway(id)?.clone()))),
            (Kind::Host, None) => Entry::Host(None),
            (Kind::Host, Some(id)) => Entry::Host(Some(Box::new(list.host(id)?.clone()))),
        };
        let steps = match &entry {
            Entry::Gateway(Some(g)) => u8::try_from(g.steps.len()).unwrap_or(1),
            _ => 1,
        };
        let more = matches!(&entry, Entry::Host(Some(h)) if h.port != 22 || h.profile.is_some());
        Some(Self {
            entry,
            profiles,
            saved: None,
            way: String::new(),
            steps: steps.clamp(1, LAST),
            open: None,
            more,
        })
    }

    pub(crate) fn kind(&self) -> Kind {
        match self.entry {
            Entry::Login(_) => Kind::Login,
            Entry::Gateway(_) => Kind::Gateway,
            Entry::Host(_) => Kind::Host,
        }
    }

    /// The window's title and the sentence that says what this is.
    pub(crate) fn title(&self) -> (&'static str, &'static str) {
        match self.kind() {
            Kind::Login => (
                "Login",
                "Who you are. Saved once, used wherever it is needed.",
            ),
            Kind::Gateway => ("Gateway", "The way to your servers. You set it up once."),
            Kind::Host => ("Host", "One server that you want to open."),
        }
    }

    /// The id of the entry; `None` for a new one.
    pub(crate) fn id(&self) -> Option<&str> {
        match &self.entry {
            Entry::Login(l) => l.as_ref().map(|l| l.id.as_str()),
            Entry::Gateway(g) => g.as_ref().map(|g| g.id.as_str()),
            Entry::Host(h) => h.as_ref().map(|h| h.id.as_str()),
        }
    }

    /// The Keychain item of the entry.
    pub(crate) fn item(&self) -> Option<String> {
        match &self.entry {
            Entry::Login(Some(l)) if l.method == Method::Password => Some(login_item(&l.id)),
            _ => None,
        }
    }

    /// The rows from top to bottom; [`Form::look`] says which are seen.
    pub(crate) fn fields(&self, list: &Hosts) -> Vec<Field> {
        let field = |key, label, input| Field { key, label, input };
        let login = [
            field(Key::Domain, "Domain", Input::Text),
            field(Key::User, "User", Input::Text),
            field(
                Key::Method,
                "Log in with",
                Input::Pick(pick(&[
                    ("password", "Password"),
                    ("key", "SSH key or agent"),
                ])),
            ),
            field(Key::Password, "Password", Input::Secret),
            field(
                Key::Touch,
                "Touch ID",
                Input::Pick(pick(&[
                    ("yes", "Ask before the password is used"),
                    ("no", "Never ask"),
                ])),
            ),
        ];
        let mut logins: Vec<(String, String)> = list
            .logins
            .iter()
            .map(|l| (l.id.clone(), l.name()))
            .collect();
        logins.push((NEW.to_owned(), "New login...".to_owned()));
        match &self.entry {
            Entry::Login(_) => login.into(),
            Entry::Gateway(_) => {
                let mut out = vec![
                    field(Key::Name, "Name", Input::Text),
                    field(Key::Login, "Log in as", Input::Pick(logins)),
                ];
                out.extend(login);
                out.push(field(Key::Way, "The way", Input::Segments(pick(&WAYS))));
                out.push(field(Key::Command, "Command", Input::Text));
                for i in 0..LAST {
                    out.extend([
                        field(Key::Card(i), "", Input::Title(true)),
                        field(Key::At(i), "Address", Input::Text),
                        field(Key::Account(i), "Account", Input::Text),
                        field(Key::Fold(i), "", Input::Button),
                        field(
                            Key::Next(i),
                            "How",
                            Input::Pick(pick(&[
                                ("name", "It goes in the login name"),
                                ("jump", "Passes through (ssh -J)"),
                                ("type", "Inkterm types a command"),
                            ])),
                        ),
                    ]);
                    if i == 0 {
                        out.push(field(Key::First, "Login name", Input::Text));
                    }
                    out.extend([
                        field(Key::Form(i), "Login name", Input::Text),
                        field(Key::Jump(i), "Name there", Input::Text),
                        field(Key::Typed(i), "Command", Input::Text),
                        field(Key::Port(i), "Port", Input::Text),
                    ]);
                }
                out.push(field(Key::HostAccount, "On the hosts", Input::Text));
                out.push(field(Key::Add, "", Input::Button));
                out
            }
            Entry::Host(h) => {
                let mut through = vec![(String::new(), "None, connect directly".to_owned())];
                through.extend(list.gateways.iter().map(|g| (g.id.clone(), g.name.clone())));
                logins.insert(0, (String::new(), String::new()));
                let mut profile = vec![(String::new(), "Same as the window".to_owned())];
                profile.extend(self.profiles.iter().map(|p| (p.clone(), p.clone())));
                // A profile that is gone stays visible: saving does not drop it silently.
                if let Some(p) = h.as_ref().and_then(|h| h.profile.as_ref())
                    && !self.profiles.contains(p)
                {
                    profile.push((p.clone(), format!("{p} (not found)")));
                }
                let mut out = vec![
                    field(Key::Address, "Address", Input::Text),
                    field(Key::Name, "Name", Input::Text),
                    field(Key::Group, "Group", Input::Text),
                    field(Key::Through, "Gateway", Input::Pick(through)),
                    field(Key::HostAccount, "Account", Input::Text),
                    field(Key::Login, "Log in as", Input::Pick(logins)),
                ];
                out.extend(login);
                out.extend([
                    field(Key::More, "", Input::Button),
                    field(Key::HostPort, "Port", Input::Text),
                    field(Key::Profile, "Profile", Input::Pick(profile)),
                ]);
                out
            }
        }
    }

    /// What the fields start with.
    pub(crate) fn values(&self, list: &Hosts) -> Values {
        let some_text = |o: &Option<String>| o.clone().unwrap_or_default();
        let mut v = Values::new();
        match &self.entry {
            Entry::Login(l) => set_login(&mut v, l.as_deref()),
            Entry::Gateway(g) => {
                set_login(&mut v, None);
                let first = list.logins.first().map_or(NEW, |l| &l.id);
                let g = g.as_deref();
                v.insert(Key::Login, g.map_or(first, |g| &g.login).to_owned());
                v.insert(Key::Name, g.map(|g| g.name.clone()).unwrap_or_default());
                v.insert(Key::First, g.map_or(FIRST_NAME, |g| &g.user).to_owned());
                v.insert(
                    Key::Command,
                    g.map(|g| join_args(&g.command)).unwrap_or_default(),
                );
                for i in 0..LAST {
                    set_defaults(&mut v, i);
                    v.insert(Key::Next(i), "jump".into());
                }
                let steps = g.map_or(&[][..], |g| &g.steps);
                for (s, i) in steps.iter().zip(0u8..) {
                    v.insert(Key::At(i), s.address.clone());
                    v.insert(Key::Port(i), s.port.to_string());
                    v.insert(Key::Next(i), s.next.word().into());
                    match &s.next {
                        Next::Name { form, account } => {
                            v.insert(Key::Form(i), form.clone());
                            let at = if usize::from(i) + 1 == steps.len() {
                                Key::HostAccount
                            } else {
                                Key::Account(i + 1)
                            };
                            v.insert(at, some_text(account));
                        }
                        Next::Jump { user } => {
                            v.insert(Key::Jump(i), user.clone());
                        }
                        Next::Type { command, .. } => {
                            v.insert(Key::Typed(i), command.clone());
                        }
                    }
                }
                let way = if g.is_some_and(Gateway::is_command) {
                    "command"
                } else {
                    self.ready(&v)
                };
                v.insert(Key::Way, way.into());
            }
            Entry::Host(None) => {
                set_login(&mut v, None);
                let through = list.gateways.first().map_or("", |g| &g.id);
                v.insert(Key::Through, through.into());
                v.insert(Key::HostPort, "22".into());
            }
            Entry::Host(Some(h)) => {
                set_login(&mut v, None);
                v.extend([
                    (Key::Address, h.address.clone()),
                    (Key::Name, own_name(h).to_owned()),
                    (Key::Group, some_text(&h.group)),
                    (Key::Through, some_text(&h.through)),
                    (Key::HostAccount, some_text(&h.account)),
                    (Key::Login, some_text(&h.login)),
                    (Key::HostPort, h.port.to_string()),
                    (Key::Profile, some_text(&h.profile)),
                ]);
            }
        }
        v
    }

    /// The ready way that the servers are.
    fn ready(&self, v: &Values) -> &'static str {
        if (0..self.steps).all(|i| is(v, Key::Next(i), "jump")) {
            "jump"
        } else if self.steps == 1 {
            "pam"
        } else {
            "both"
        }
    }

    /// Makes the values fit each other after a change: a ready way fills the servers in, and a
    /// server that the local `ssh` cannot reach any more goes on by typing (D444).
    pub(crate) fn settle(&mut self, v: &mut Values) {
        if self.kind() != Kind::Gateway {
            return;
        }
        let chosen = v.get(&Key::Way).cloned().unwrap_or_default();
        if !self.way.is_empty() && self.way != chosen {
            self.take_way(&chosen, v);
        }
        let mut reach = true;
        for i in 0..self.steps {
            if !reach {
                v.insert(Key::Next(i), "type".into());
            }
            reach = reach && is(v, Key::Next(i), "jump");
        }
        if chosen != "command" {
            v.insert(Key::Way, self.ready(v).into());
        }
        self.way = text(v, Key::Way);
    }

    /// Fills the servers in for the ready way `way`. Addresses that were typed stay.
    fn take_way(&mut self, way: &str, v: &mut Values) {
        self.open = None;
        match way {
            "jump" => {
                self.steps = 1;
                v.insert(Key::Next(0), "jump".into());
            }
            "pam" => {
                // The PAM is the last server.
                for _ in 1..self.steps {
                    self.remove(0, v);
                }
                if is(v, Key::Next(0), "jump") {
                    v.insert(Key::Next(0), "name".into());
                }
            }
            "both" => {
                if self.steps == 1 {
                    if self.way == "pam" {
                        self.insert_first(v);
                    } else {
                        self.add(v);
                    }
                }
                v.insert(Key::Next(0), "name".into());
                v.insert(Key::Next(self.steps - 1), "type".into());
            }
            _ => {}
        }
    }

    fn add(&mut self, v: &mut Values) {
        if self.steps >= LAST {
            return;
        }
        let i = self.steps;
        for k in card(i) {
            v.remove(&k);
        }
        set_defaults(v, i);
        let jump = is(v, Key::Next(i - 1), "jump");
        v.insert(Key::Next(i), if jump { "jump" } else { "type" }.into());
        self.steps += 1;
    }

    /// Moves the card `from` to the place `to`.
    fn shift(v: &mut Values, from: u8, to: u8) {
        for (a, b) in card(from).into_iter().zip(card(to)) {
            match v.remove(&a) {
                Some(x) => v.insert(b, x),
                None => v.remove(&b),
            };
        }
    }

    fn insert_first(&mut self, v: &mut Values) {
        for i in (0..self.steps).rev() {
            Self::shift(v, i, i + 1);
        }
        set_defaults(v, 0);
        self.steps += 1;
    }

    fn remove(&mut self, at: u8, v: &mut Values) {
        if self.steps < 2 || at >= self.steps {
            return;
        }
        for i in at + 1..self.steps {
            Self::shift(v, i, i - 1);
        }
        self.steps -= 1;
        self.open = None;
    }

    /// The button of the row `key` was pressed.
    pub(crate) fn press(&mut self, key: Key, v: &mut Values) {
        match key {
            Key::Add => self.add(v),
            Key::Card(i) => self.remove(i, v),
            // One at a time: the window has to fit on the screen.
            Key::Fold(i) => self.open = (self.open != Some(i)).then_some(i),
            Key::More => self.more = !self.more,
            _ => {}
        }
    }

    /// Opens what hides the field `key`.
    pub(crate) fn reveal(&mut self, key: Key) {
        match key {
            Key::Next(i) | Key::Form(i) | Key::Jump(i) | Key::Typed(i) | Key::Port(i) => {
                self.open = Some(i);
            }
            Key::First => self.open = Some(0),
            Key::HostPort | Key::Profile => self.more = true,
            _ => {}
        }
    }

    /// The gateway as the fields say it, finished or not.
    fn gateway(&self, v: &Values) -> Gateway {
        let account = |i: u8| {
            let last = i + 1 == self.steps;
            let key = if last {
                Key::HostAccount
            } else {
                Key::Account(i + 1)
            };
            v.get(&key).and_then(|s| some(s))
        };
        let old = match &self.entry {
            Entry::Gateway(Some(g)) => g.steps.as_slice(),
            _ => &[],
        };
        let step = |i: u8| {
            let address = text(v, Key::At(i));
            // The texts that are only in the file stay with their server.
            let (prompt, password) = old
                .iter()
                .find(|s| s.address == address)
                .and_then(|s| match &s.next {
                    Next::Type {
                        prompt, password, ..
                    } => Some((prompt.clone(), password.clone())),
                    _ => None,
                })
                .unwrap_or_default();
            let form = text(v, Key::Form(i));
            Step {
                port: port(v, Key::Port(i)).unwrap_or(0),
                next: match v.get(&Key::Next(i)).map(String::as_str) {
                    Some("name") => Next::Name {
                        account: account(i).filter(|_| has_token(&form, "account")),
                        form,
                    },
                    Some("type") => Next::Type {
                        command: text(v, Key::Typed(i)),
                        prompt,
                        password,
                    },
                    _ => Next::Jump {
                        user: text(v, Key::Jump(i)),
                    },
                },
                address,
            }
        };
        let command = is(v, Key::Way, "command");
        Gateway {
            id: self.id().unwrap_or_default().to_owned(),
            name: text(v, Key::Name),
            login: text(v, Key::Login),
            user: text(v, Key::First),
            steps: (0..self.steps).filter(|_| !command).map(step).collect(),
            command: split_args(&text(v, Key::Command))
                .filter(|_| command)
                .unwrap_or_default(),
        }
    }

    /// The login the fields say: a saved one, or the one written here.
    fn login(&self, list: &Hosts, v: &Values) -> Login {
        let saved = v
            .get(&Key::Login)
            .and_then(|id| list.login(id))
            .filter(|_| self.kind() != Kind::Login);
        saved.cloned().unwrap_or_else(|| Login {
            id: self.id().unwrap_or_default().to_owned(),
            user: text(v, Key::User),
            domain: v.get(&Key::Domain).and_then(|s| some(s)),
            method: if is(v, Key::Method, "key") {
                Method::Key
            } else {
                Method::Password
            },
            touch: !is(v, Key::Touch, "no"),
        })
    }

    /// How the row of `key` looks with these values.
    pub(crate) fn look(&self, list: &Hosts, v: &Values, key: Key) -> Look {
        let mut out = Look {
            on: true,
            ..Look::default()
        };
        let note = |s: &str| Some(s.to_owned());
        match key {
            Key::Domain | Key::User | Key::Method | Key::Password | Key::Touch => {
                let here = self.kind() == Kind::Login
                    || (is(v, Key::Login, NEW) && self.look(list, v, Key::Login).on);
                let password = !is(v, Key::Method, "key");
                out.on = here && (password || !matches!(key, Key::Password | Key::Touch));
                match key {
                    Key::Domain => out.hint = "Leave empty if there is none".into(),
                    Key::Method if !password => {
                        out.note = note("Nothing is saved. A password is asked when it is needed.");
                    }
                    Key::Password => {
                        out.note = note("Saved in the macOS Keychain, never in a file.");
                        out.hint = match self.saved.filter(|_| self.item().is_some()) {
                            Some(true) => "Saved - type to change".to_owned(),
                            Some(false) => "Not saved yet".to_owned(),
                            None => String::new(),
                        };
                    }
                    _ => {}
                }
                return out;
            }
            _ => {}
        }
        match self.kind() {
            Kind::Login => {}
            Kind::Gateway => self.look_gateway(list, v, key, &mut out),
            Kind::Host => self.look_host(list, v, key, &mut out),
        }
        out
    }

    fn look_gateway(&self, list: &Hosts, v: &Values, key: Key, out: &mut Look) {
        let command = is(v, Key::Way, "command");
        let here = |i: u8| !command && i < self.steps;
        let opened = |i: u8| here(i) && self.open == Some(i);
        let next = |i: u8, w: &str| is(v, Key::Next(i), w);
        let note = |s: &str| Some(s.to_owned());
        let name = |i: u8| self.server(v, i);
        match key {
            Key::Login => {
                out.note = note("Used on the whole way and on the hosts.");
            }
            Key::Way => {
                out.note = note(match self.way.as_str() {
                    "jump" => "You pass through a server and log in on the host.",
                    "pam" => "You log in on a PAM server, which takes you to the host.",
                    "both" => "First the jump server, then the PAM server, then the host.",
                    _ => "A program of your own connects, for example tsh.",
                });
            }
            Key::Command => {
                out.on = command;
                out.hint = "tsh ssh {login}@{server}".into();
                out.note = note(
                    "With {server}; also {login}, {user}, {domain}, {account} and {port}. It gets no saved password.",
                );
            }
            Key::Card(i) => {
                out.on = here(i);
                out.text = Some(format!("{}  {}", i + 1, name(i)));
                out.remove = self.steps > 1;
            }
            Key::At(i) => {
                out.on = here(i);
                out.hint = "Host name or IP address".into();
            }
            Key::Account(i) => {
                out.on = here(i)
                    && i > 0
                    && next(i - 1, "name")
                    && has_token(&text(v, Key::Form(i - 1)), "account");
                out.note = i
                    .checked_sub(1)
                    .map(|b| format!("Your user on this server. {} logs you in.", the(&name(b))));
            }
            Key::HostAccount => {
                let last = self.steps - 1;
                out.on = here(last)
                    && next(last, "name")
                    && has_token(&text(v, Key::Form(last)), "account");
                out.note = note("Your user on the hosts. The PAM logs you in.");
                out.hint = "root".into();
            }
            Key::Fold(i) => {
                out.on = here(i);
                self.look_fold(list, v, i, out);
            }
            Key::Next(i) => {
                out.on = opened(i);
                if i > 0 && !next(i - 1, "jump") {
                    out.note = note("Behind the server before only a typed command is possible.");
                }
            }
            Key::First => {
                out.on = opened(0) && !next(0, "name");
                out.note = note("Your name at this server: {user}, {login} or {domain}\\{user}.");
            }
            Key::Form(i) => {
                out.on = opened(i) && next(i, "name");
                out.note = note("With {user} and {server}; also {login}, {account} and {port}.");
            }
            Key::Jump(i) => {
                out.on = opened(i) && next(i, "jump");
                out.note = note("Your name on the next server: {login} is user@domain.");
            }
            Key::Typed(i) => {
                out.on = opened(i) && next(i, "type");
                out.note =
                    note("With {server}; {login} is user@domain. Also {user}, {domain}, {port}.");
            }
            Key::Port(i) => out.on = opened(i),
            Key::Add => {
                out.on = !command && self.steps < LAST;
                out.text = note("+ Add a server on the way");
            }
            _ => {}
        }
    }

    /// The line that opens the way on from server `i`, and the command that runs there.
    fn look_fold(&self, list: &Hosts, v: &Values, i: u8, out: &mut Look) {
        let to = if i + 1 == self.steps {
            "the host".to_owned()
        } else {
            let n = the(&self.server(v, i + 1));
            n.strip_prefix("The ")
                .map_or_else(|| lower(&n), |n| format!("the {n}"))
        };
        let how = match text(v, Key::Next(i)).as_str() {
            "name" => "in the login name",
            "type" => "Inkterm types the command",
            _ => "passes through",
        };
        let open = self.open == Some(i);
        let mark = if open { "\u{25be}" } else { "\u{25b8}" };
        out.text = Some(format!("{mark} To {to}: {how}"));
        let lines = step_lines(&self.gateway(v), &self.login(list, v));
        out.note = lines.get(usize::from(i)).cloned();
    }

    /// The name of server `i`.
    fn server(&self, v: &Values, i: u8) -> String {
        let jumps = self.ready(v) == "jump";
        hosts::step_name(usize::from(i), usize::from(self.steps), jumps)
    }

    fn look_host(&self, list: &Hosts, v: &Values, key: Key, out: &mut Look) {
        let g = v.get(&Key::Through).and_then(|t| list.gateway(t));
        match key {
            Key::Address => out.hint = "Host name or IP address".into(),
            Key::Name => out.hint = text(v, Key::Address),
            Key::Group => out.hint = "For example Payments".into(),
            Key::HostAccount => {
                out.on = g.is_some_and(Gateway::wants_account);
                let own = g.and_then(|g| g.names_host().flatten());
                out.hint = own.map_or_else(String::new, |a| format!("Same as the gateway: {a}"));
                out.note = Some("Your user on this host.".to_owned());
            }
            Key::Login => {
                out.on = g.is_none_or(|g| g.names_host().is_none());
                out.text = Some(match g.map(|g| list.login(&g.login)) {
                    Some(l) => format!(
                        "From the gateway: {}",
                        l.map(Login::name).unwrap_or_default()
                    ),
                    None => "Your ssh settings".to_owned(),
                });
            }
            Key::More => {
                let mark = if self.more { "\u{25be}" } else { "\u{25b8}" };
                out.text = Some(format!("{mark} More: port, profile"));
            }
            Key::HostPort => out.on = self.more,
            Key::Profile => {
                out.on = self.more;
                if !text(v, key).is_empty() {
                    out.note = Some("Opens a window with this profile.".to_owned());
                }
            }
            _ => {}
        }
    }

    /// The lines under the fields: the way to a host, or where a login is used.
    pub(crate) fn summary(&self, list: &Hosts, v: &Values) -> Option<String> {
        match &self.entry {
            Entry::Gateway(_) => None,
            Entry::Login(l) => {
                let users = list.users_of_login(&l.as_ref()?.id);
                Some(if users.is_empty() {
                    "Not used yet.".to_owned()
                } else {
                    format!("Used by {}.", few(&users))
                })
            }
            Entry::Host(_) => {
                let mut list = list.clone();
                let h = self.host(&mut list, v);
                let lines = way(&list, &h);
                let lines: Vec<String> = lines
                    .iter()
                    .zip(1..)
                    .map(|((server, who), n)| format!("{n}  {server}: {who}"))
                    .collect();
                Some(lines.join("\n"))
            }
        }
    }

    /// The host as the fields say it. A login written in the form is added to `list`.
    fn host(&self, list: &mut Hosts, v: &Values) -> Host {
        let on = |k: Key| {
            v.get(&k)
                .filter(|_| self.look(list, v, k).on || matches!(k, Key::HostPort | Key::Profile))
                .and_then(|s| some(s))
        };
        let address = text(v, Key::Address);
        let mut h = Host {
            id: self.id().unwrap_or_default().to_owned(),
            name: on(Key::Name).unwrap_or_else(|| address.clone()),
            group: on(Key::Group),
            address,
            port: port(v, Key::HostPort).unwrap_or(0),
            through: on(Key::Through),
            account: on(Key::HostAccount),
            login: on(Key::Login),
            profile: on(Key::Profile),
        };
        if h.login.as_deref() == Some(NEW) {
            let mut l = self.login(list, v);
            l.id = hosts::free_id(&l.user, &ids(list.logins.iter().map(|l| &l.id)));
            h.login = Some(l.id.clone());
            list.logins.push(l);
        }
        h
    }

    /// Checks the form and says what **Save** has to do. `password` is empty when nothing was
    /// typed.
    ///
    /// # Errors
    /// The field and the text to show.
    pub(crate) fn save(&self, list: &Hosts, v: &Values, password: &str) -> Result<Job, Wrong> {
        let mut job = Job::default();
        let mut next = list.clone();
        match &self.entry {
            Entry::Login(old) => {
                let mut l = self.login(list, v);
                if old.is_none() {
                    l.id = hosts::free_id(&l.user, &ids(list.logins.iter().map(|l| &l.id)));
                }
                login_job(&mut job, old.as_deref(), l, password)?;
            }
            Entry::Gateway(old) => {
                let mut g = self.gateway(v);
                if g.name.is_empty() {
                    return Err(wrong(Key::Name, "Enter a name"));
                }
                if g.login == NEW {
                    let mut l = self.login(list, v);
                    l.id = hosts::free_id(&l.user, &ids(list.logins.iter().map(|l| &l.id)));
                    g.login.clone_from(&l.id);
                    next.logins.push(l.clone());
                    login_job(&mut job, None, l, password)?;
                }
                if old.is_none() {
                    g.id = hosts::free_id(&g.name, &ids(list.gateways.iter().map(|g| &g.id)));
                }
                self.check_gateway(&g, &next, v)?;
                // The hosts behind it still have to work.
                next.gateways.retain(|o| o.id != g.id);
                next.gateways.push(g.clone());
                for h in next.users_of(&g.id) {
                    hosts::check_host(h, &next)
                        .map_err(|p| (None, format!("The host \"{}\": {}", h.name, p.text)))?;
                }
                job.edits.push(Edit::SetGateway(Box::new(g)));
            }
            Entry::Host(old) => {
                port(v, Key::HostPort)?;
                let mut h = self.host(&mut next, v);
                if old.is_none() {
                    h.id = hosts::free_id(&h.name, &ids(list.hosts.iter().map(|h| &h.id)));
                }
                hosts::check_host(&h, &next).map_err(|p| match p.key {
                    // The name is the address when it is empty.
                    "name" => wrong(Key::Address, "Enter a host name or an IP address"),
                    _ => of(p),
                })?;
                if next.logins.len() > list.logins.len()
                    && let Some(l) = next.logins.last()
                {
                    login_job(&mut job, None, l.clone(), password)?;
                }
                job.edits.push(Edit::SetHost(Box::new(h)));
            }
        }
        Ok(job)
    }

    fn check_gateway(&self, g: &Gateway, list: &Hosts, v: &Values) -> Result<(), Wrong> {
        if is(v, Key::Way, "command") {
            if split_args(&text(v, Key::Command)).is_none() {
                return Err(wrong(Key::Command, "A quote is not closed"));
            }
        } else {
            for i in 0..self.steps {
                port(v, Key::Port(i))?;
            }
            hosts::check_steps(&g.steps).map_err(|(i, p)| {
                let i = u8::try_from(i).unwrap_or(0);
                let key = match p.key {
                    "address" => Key::At(i),
                    "port" => Key::Port(i),
                    "next" => Key::Next(i),
                    "form" => Key::Form(i),
                    "user" => Key::Jump(i),
                    "command" => Key::Typed(i),
                    // The account that this server gives stands on the next one's card.
                    "account" if i + 1 < self.steps => Key::Account(i + 1),
                    "account" => Key::HostAccount,
                    _ => Key::Card(i),
                };
                (Some(key), p.text)
            })?;
        }
        hosts::check_gateway(g, list).map_err(|p| match p.key {
            "user" => (Some(Key::First), p.text),
            _ => of(p),
        })
    }

    /// What **Delete** asks, or why it cannot.
    ///
    /// # Errors
    /// What still uses the entry.
    pub(crate) fn delete_question(&self, list: &Hosts) -> Result<String, String> {
        let (word, name, users) = match &self.entry {
            Entry::Login(Some(l)) => ("login", l.name(), list.users_of_login(&l.id)),
            Entry::Gateway(Some(g)) => (
                "gateway",
                g.name.clone(),
                list.users_of(&g.id).map(|h| h.name.as_str()).collect(),
            ),
            Entry::Host(Some(h)) => ("host", h.name.clone(), Vec::new()),
            _ => return Ok(String::new()),
        };
        if users.is_empty() {
            Ok(format!("Delete the {word} \"{name}\"?"))
        } else {
            Err(format!("This {word} is still used by {}", few(&users)))
        }
    }

    /// The work of a confirmed **Delete**; `None` for a new entry.
    pub(crate) fn delete(&self) -> Option<Job> {
        let id = self.id()?.to_owned();
        let edit = match self.kind() {
            Kind::Login => Edit::RemoveLogin(id),
            Kind::Gateway => Edit::RemoveGateway(id),
            Kind::Host => Edit::RemoveHost(id),
        };
        Some(Job {
            orders: self.item().map(Order::Delete).into_iter().collect(),
            edits: vec![edit],
            fresh: None,
        })
    }
}

/// The name the person gave the host; empty when it only repeats the address, which may change.
fn own_name(h: &Host) -> &str {
    if h.name == h.address { "" } else { &h.name }
}

/// `Jump server` inside a sentence; `PAM server` stays.
fn lower(name: &str) -> String {
    let mut c = name.chars();
    match (c.next(), c.clone().next()) {
        (Some(a), Some(b)) if b.is_lowercase() => a.to_lowercase().chain(c).collect(),
        _ => name.to_owned(),
    }
}

/// `The jump server` at the start of a sentence; `Server 2` has no article.
fn the(name: &str) -> String {
    if name.starts_with("Server ") {
        name.to_owned()
    } else {
        format!("The {}", lower(name))
    }
}

/// Adds the login `l` to `job`: what the helper has to do for it, and its entry in the file.
fn login_job(job: &mut Job, old: Option<&Login>, l: Login, password: &str) -> Result<(), Wrong> {
    hosts::check_login(&l).map_err(of)?;
    let had = old.filter(|o| o.method == Method::Password);
    let item = login_item(&l.id);
    if l.method == Method::Key {
        job.orders.extend(had.map(|_| Order::Delete(item)));
    } else if !password.is_empty() {
        let payload = Secret::new(&item_head(&l), password);
        job.orders.push(Order::Set(item.clone(), payload));
        job.fresh = Some(item);
    } else {
        let o = had.ok_or_else(|| wrong(Key::Password, "Enter the password"))?;
        if (&o.user, &o.domain) != (&l.user, &l.domain) {
            let text = "Another user or domain needs the password again";
            return Err(wrong(Key::Password, text));
        }
        if o.touch != l.touch {
            job.orders.push(Order::Touch(item, l.touch));
        }
    }
    job.edits.push(Edit::SetLogin(Box::new(l)));
    Ok(())
}

#[cfg(test)]
mod tests;
