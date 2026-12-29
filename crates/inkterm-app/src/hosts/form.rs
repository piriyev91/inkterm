//! The forms of a gateway and a host without their window (FR-HOST-2, FR-HOST-3): which fields
//! there are, what they start with, and what **Save** and **Delete** do. The window is
//! `settings::host_form`.

use std::collections::{BTreeMap, BTreeSet};

use inkterm_config::edit::EditError;
use inkterm_config::hosts::{
    self, DEFAULT_FORM, Gateway, Host, HostLogin, Hosts, Kind, Login, Problem,
};
use inkterm_core::hosts::connect::{also, gateway_item, host_item, item_head, path_line};

use super::helper::{Order, Secret};

/// Something the person did in the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// A field has another value.
    Changed,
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

/// A field of a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    Name,
    Kind,
    Address,
    Port,
    Group,
    Through,
    Login,
    User,
    Password,
    /// Where the server goes: the default name form, a pattern of one's own, or a jump.
    Form,
    Pattern,
    Account,
    Command,
    Touch,
    Profile,
}

impl Key {
    /// The field a [`Problem`] is about.
    pub(crate) fn of(p: &Problem) -> Self {
        match p.key {
            "address" => Self::Address,
            "port" => Self::Port,
            "group" => Self::Group,
            "through" => Self::Through,
            "login" => Self::Login,
            "user" => Self::User,
            "password" => Self::Password,
            "form" => Self::Pattern,
            "account" => Self::Account,
            "command" => Self::Command,
            "profile" => Self::Profile,
            _ => Self::Name,
        }
    }
}

/// How a field is filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Input {
    Text,
    /// A password: never filled in by the app.
    Secret,
    /// One of these: the value and its title.
    Pick(Vec<(String, String)>),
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

/// What changes in `hosts.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Edit {
    SetGateway(Box<Gateway>),
    SetHost(Box<Host>),
    RemoveGateway(String),
    RemoveHost(String),
}

impl Edit {
    /// The file's text after the change.
    pub(crate) fn apply(&self, file: &str) -> Result<String, EditError> {
        match self {
            Self::SetGateway(g) => hosts::set_gateway(file, g),
            Self::SetHost(h) => hosts::set_host(file, h),
            Self::RemoveGateway(id) => hosts::remove_gateway(file, id),
            Self::RemoveHost(id) => hosts::remove_host(file, id),
        }
    }
}

/// The work of **Save** or **Delete**: the helper first, then the file, so that a password that
/// could not be saved leaves everything as it was.
#[derive(Debug)]
pub(crate) struct Job {
    pub(crate) orders: Vec<Order>,
    pub(crate) edit: Edit,
    /// The item with a new password: it is no longer on hold.
    pub(crate) fresh: Option<String>,
}

/// The entry a form is about.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Gateway(Option<Box<Gateway>>),
    Host(Option<Box<Host>>),
}

/// An open form.
#[derive(Debug)]
pub(crate) struct Form {
    entry: Entry,
    profiles: Vec<String>,
    /// Whether the Keychain has the entry's password, once the helper said so.
    pub(crate) saved: Option<bool>,
}

fn problem(key: &'static str, text: &str) -> Problem {
    Problem {
        key,
        text: text.to_owned(),
    }
}

fn pick(options: &[(&str, &str)]) -> Input {
    Input::Pick(
        options
            .iter()
            .map(|(v, t)| ((*v).to_owned(), (*t).to_owned()))
            .collect(),
    )
}

fn login_word(l: Login) -> &'static str {
    match l {
        Login::Password => "password",
        Login::Key => "key",
    }
}

fn touch_word(on: bool) -> String {
    if on { "yes" } else { "no" }.to_owned()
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

impl Form {
    /// The form of the gateway or host `id` of `list` (`None`: a new one); `None` when it is gone.
    pub(crate) fn new(
        list: &Hosts,
        id: Option<&str>,
        gateway: bool,
        profiles: Vec<String>,
    ) -> Option<Self> {
        let entry = match (gateway, id) {
            (true, None) => Entry::Gateway(None),
            (true, Some(id)) => Entry::Gateway(Some(Box::new(list.gateway(id)?.clone()))),
            (false, None) => Entry::Host(None),
            (false, Some(id)) => Entry::Host(Some(Box::new(list.host(id)?.clone()))),
        };
        Some(Self {
            entry,
            profiles,
            saved: None,
        })
    }

    pub(crate) fn is_gateway(&self) -> bool {
        matches!(self.entry, Entry::Gateway(_))
    }

    /// The id of the entry; `None` for a new one.
    pub(crate) fn id(&self) -> Option<&str> {
        match &self.entry {
            Entry::Gateway(g) => g.as_ref().map(|g| g.id.as_str()),
            Entry::Host(h) => h.as_ref().map(|h| h.id.as_str()),
        }
    }

    /// The Keychain item the entry has now, by its own file.
    pub(crate) fn item(&self) -> Option<String> {
        match &self.entry {
            Entry::Gateway(g) => g
                .as_deref()
                .filter(|g| gateway_password(g))
                .map(|g| gateway_item(&g.id)),
            Entry::Host(h) => h
                .as_deref()
                .filter(|h| own_password(h).is_some())
                .map(|h| host_item(&h.id)),
        }
    }

    /// The rows from top to bottom; [`Form::shown`] says which are seen.
    pub(crate) fn fields(&self, list: &Hosts) -> Vec<Field> {
        let field = |key, label, input| Field { key, label, input };
        let touch = pick(&[("yes", "Ask every time"), ("no", "Do not ask")]);
        if self.is_gateway() {
            return vec![
                field(Key::Name, "Name", Input::Text),
                field(
                    Key::Kind,
                    "Type",
                    pick(&[
                        ("pam", "PAM"),
                        ("jump", "Jump server"),
                        ("command", "Own command"),
                    ]),
                ),
                field(Key::Address, "Address", Input::Text),
                field(Key::Port, "Port", Input::Text),
                field(Key::User, "User", Input::Text),
                field(
                    Key::Login,
                    "Login",
                    pick(&[("password", "Password"), ("key", "SSH key or agent")]),
                ),
                field(Key::Password, "Password", Input::Secret),
                field(
                    Key::Form,
                    "Server goes in",
                    pick(&[
                        ("name", "user@account@server"),
                        ("own", "Own pattern"),
                        ("jump", "Jump (ProxyJump)"),
                    ]),
                ),
                field(Key::Pattern, "Pattern", Input::Text),
                field(Key::Command, "Command", Input::Text),
                field(Key::Account, "Account", Input::Text),
                field(Key::Touch, "Touch ID", touch),
            ];
        }
        let mut through: Vec<(String, String)> = list
            .gateways
            .iter()
            .map(|g| (g.id.clone(), g.name.clone()))
            .collect();
        through.push((String::new(), "Direct".to_owned()));
        let mut profile = vec![(String::new(), "Same as the window".to_owned())];
        profile.extend(self.profiles.iter().map(|p| (p.clone(), p.clone())));
        // A profile that is gone stays visible: saving does not drop it silently.
        if let Entry::Host(Some(h)) = &self.entry
            && let Some(p) = &h.profile
            && !self.profiles.contains(p)
        {
            profile.push((p.clone(), format!("{p} (not found)")));
        }
        vec![
            field(Key::Address, "Address", Input::Text),
            field(Key::Name, "Name", Input::Text),
            field(Key::Group, "Group", Input::Text),
            field(Key::Through, "Through", Input::Pick(through)),
            field(Key::Account, "Account", Input::Text),
            field(Key::Port, "Port", Input::Text),
            field(
                Key::Login,
                "Login",
                pick(&[
                    ("gateway", "Same as the gateway"),
                    ("password", "Own password"),
                    ("key", "SSH key or agent"),
                ]),
            ),
            field(Key::User, "User", Input::Text),
            field(Key::Password, "Password", Input::Secret),
            field(Key::Touch, "Touch ID", touch),
            field(Key::Profile, "Profile", Input::Pick(profile)),
        ]
    }

    /// What the fields start with.
    pub(crate) fn values(&self, list: &Hosts) -> Values {
        let text = |o: &Option<String>| o.clone().unwrap_or_default();
        match &self.entry {
            Entry::Gateway(None) => Values::from([
                (Key::Kind, "pam".into()),
                (Key::Port, "22".into()),
                (Key::Login, "password".into()),
                (Key::Form, "name".into()),
                (Key::Pattern, DEFAULT_FORM.into()),
                (Key::Touch, "yes".into()),
            ]),
            Entry::Gateway(Some(g)) => Values::from([
                (Key::Name, g.name.clone()),
                (Key::Kind, g.kind.word().into()),
                (Key::Address, g.address.clone()),
                (Key::Port, g.port.to_string()),
                (Key::User, g.user.clone()),
                (Key::Login, login_word(g.login).into()),
                (
                    Key::Form,
                    match (g.kind, g.form.as_deref()) {
                        (Kind::Pam, None) => "jump",
                        (Kind::Pam, Some(f)) if f != DEFAULT_FORM => "own",
                        _ => "name",
                    }
                    .into(),
                ),
                (
                    Key::Pattern,
                    g.form.clone().unwrap_or_else(|| DEFAULT_FORM.into()),
                ),
                (Key::Account, text(&g.account)),
                (Key::Command, join_args(&g.command)),
                (Key::Touch, touch_word(g.touch)),
            ]),
            Entry::Host(None) => Values::from([
                (Key::Port, "22".into()),
                (
                    Key::Through,
                    list.gateways.first().map_or("", |g| &g.id).to_owned(),
                ),
                (Key::Login, "gateway".into()),
                (Key::Touch, "yes".into()),
            ]),
            Entry::Host(Some(h)) => {
                let (login, user, touch) = match &h.login {
                    HostLogin::Gateway => ("gateway", String::new(), true),
                    HostLogin::Own { user, login, touch } => {
                        (login_word(*login), text(user), *touch)
                    }
                };
                Values::from([
                    (Key::Address, h.address.clone()),
                    (Key::Name, h.name.clone()),
                    (Key::Group, text(&h.group)),
                    (Key::Through, text(&h.through)),
                    (Key::Account, text(&h.account)),
                    (Key::Port, h.port.to_string()),
                    (Key::Login, login.into()),
                    (Key::User, user),
                    (Key::Touch, touch_word(touch)),
                    (Key::Profile, text(&h.profile)),
                ])
            }
        }
    }

    /// Makes the picks fit each other: a direct host has a login of its own, and behind a PAM that
    /// makes the login itself there is no other one.
    pub(crate) fn settle(&self, list: &Hosts, v: &mut Values) {
        if self.is_gateway() {
            return;
        }
        let through = v.get(&Key::Through).and_then(|t| list.gateway(t));
        let login = v.get(&Key::Login).map_or("", String::as_str);
        let fixed = match through {
            None if login == "gateway" => "password",
            Some(g) if names_server(g) => "gateway",
            _ => return,
        };
        v.insert(Key::Login, fixed.to_owned());
    }

    /// Whether the row of `key` is seen with these values.
    pub(crate) fn shown(&self, list: &Hosts, v: &Values, key: Key) -> bool {
        let is = |k: Key, s: &str| v.get(&k).is_some_and(|x| x == s);
        if self.is_gateway() {
            let command = is(Key::Kind, "command");
            let named = is(Key::Kind, "pam") && !is(Key::Form, "jump");
            return match key {
                Key::Address | Key::Port | Key::Login => !command,
                Key::Password | Key::Touch => !command && is(Key::Login, "password"),
                Key::Form => is(Key::Kind, "pam"),
                Key::Pattern => named && is(Key::Form, "own"),
                Key::Account => named || command,
                Key::Command => command,
                _ => true,
            };
        }
        let through = v.get(&Key::Through).and_then(|t| list.gateway(t));
        match key {
            Key::Account => through.is_some_and(names_server),
            Key::Login => !through.is_some_and(names_server),
            Key::User => !is(Key::Login, "gateway"),
            Key::Password | Key::Touch => is(Key::Login, "password"),
            _ => true,
        }
    }

    /// The small text under the row of `key`.
    pub(crate) fn note(&self, v: &Values, key: Key) -> Option<&'static str> {
        let is = |k: Key, s: &str| v.get(&k).is_some_and(|x| x == s);
        Some(match (self.is_gateway(), key) {
            (_, Key::Password) => "Saved in the macOS Keychain, never in a file.",
            (true, Key::Form) => "How this PAM learns which server you want.",
            (true, Key::Pattern) => "With {user} and {server}; also {account} and {port}.",
            (true, Key::Command) => {
                "With {server}; also {user}, {account} and {port}. It gets no saved password."
            }
            (true, Key::Account) => "The user on the end servers.",
            (false, Key::Address) => "The end server.",
            (false, Key::Through) if !is(Key::Through, "") && is(Key::Login, "gateway") => {
                "User and password come from here."
            }
            (false, Key::Profile) if !is(Key::Profile, "") => "Opens a window with this profile.",
            _ => return None,
        })
    }

    /// The grey text in the empty field of `key`.
    pub(crate) fn hint(&self, list: &Hosts, v: &Values, key: Key) -> String {
        match key {
            Key::Password if self.item().is_some() && self.saved == Some(true) => {
                "Saved - type to change".to_owned()
            }
            Key::Password if self.item().is_some() && self.saved == Some(false) => {
                "Not saved yet".to_owned()
            }
            Key::Account if !self.is_gateway() => v
                .get(&Key::Through)
                .and_then(|t| list.gateway(t)?.account.clone())
                .map_or_else(String::new, |a| format!("Same as the gateway: {a}")),
            Key::Name if !self.is_gateway() => v.get(&Key::Address).cloned().unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// The line `This Mac -> PAM -> 10.0.0.11` of a host.
    pub(crate) fn way(&self, list: &Hosts, v: &Values) -> Option<String> {
        let Entry::Host(_) = self.entry else {
            return None;
        };
        let get = |k: Key| v.get(&k).and_then(|s| some(s));
        Some(path_line(
            list,
            &Host {
                id: String::new(),
                name: String::new(),
                group: None,
                address: get(Key::Address).unwrap_or_default(),
                port: 22,
                through: get(Key::Through),
                account: None,
                login: HostLogin::Gateway,
                profile: None,
            },
        ))
    }

    /// Checks the form and says what **Save** has to do. `password` is empty when nothing was
    /// typed.
    ///
    /// # Errors
    /// The field and the text to show.
    pub(crate) fn save(&self, list: &Hosts, v: &Values, password: &str) -> Result<Job, Problem> {
        let get = |k: Key| {
            v.get(&k)
                .filter(|_| self.shown(list, v, k))
                .and_then(|s| some(s))
        };
        let port = match get(Key::Port) {
            None => 22,
            Some(p) => p
                .parse::<u16>()
                .ok()
                .filter(|p| *p > 0)
                .ok_or_else(|| problem("port", "The port must be 1 to 65535"))?,
        };
        let login = match get(Key::Login).as_deref() {
            Some("key") => Login::Key,
            _ => Login::Password,
        };
        let touch = v.get(&Key::Touch).is_none_or(|t| t != "no");
        match &self.entry {
            Entry::Gateway(old) => {
                let kind = match v.get(&Key::Kind).map(String::as_str) {
                    Some("jump") => Kind::Jump,
                    Some("command") => Kind::Command,
                    _ => Kind::Pam,
                };
                let form = match (kind, v.get(&Key::Form).map(String::as_str)) {
                    (Kind::Pam, Some("own")) => Some(get(Key::Pattern).unwrap_or_default()),
                    (Kind::Pam, Some("jump")) | (Kind::Jump | Kind::Command, _) => None,
                    (Kind::Pam, _) => Some(DEFAULT_FORM.to_owned()),
                };
                let name = get(Key::Name).unwrap_or_default();
                let command = match get(Key::Command) {
                    Some(c) => {
                        split_args(&c).ok_or_else(|| problem("command", "A quote is not closed"))?
                    }
                    None => Vec::new(),
                };
                let g = Gateway {
                    id: old.as_ref().map_or_else(
                        || hosts::free_id(&name, &ids(list.gateways.iter().map(|g| &g.id))),
                        |g| g.id.clone(),
                    ),
                    name,
                    kind,
                    address: get(Key::Address).unwrap_or_default(),
                    port,
                    user: get(Key::User).unwrap_or_default(),
                    login,
                    form,
                    account: get(Key::Account),
                    touch,
                    command,
                };
                hosts::check_gateway(&g)?;
                gateway_job(list, old.as_deref(), g, password)
            }
            Entry::Host(old) => {
                let address = get(Key::Address).unwrap_or_default();
                let name = get(Key::Name).unwrap_or_else(|| address.clone());
                let h = Host {
                    id: old.as_ref().map_or_else(
                        || hosts::free_id(&name, &ids(list.hosts.iter().map(|h| &h.id))),
                        |h| h.id.clone(),
                    ),
                    name,
                    group: get(Key::Group),
                    address,
                    port,
                    through: get(Key::Through),
                    account: get(Key::Account),
                    login: if v.get(&Key::Login).is_some_and(|l| l == "gateway") {
                        HostLogin::Gateway
                    } else {
                        HostLogin::Own {
                            user: get(Key::User),
                            login,
                            touch,
                        }
                    },
                    profile: get(Key::Profile),
                };
                hosts::check_host(&h, list)?;
                host_job(list, old.as_deref(), h, password)
            }
        }
    }

    /// What **Delete** asks, or why it cannot.
    ///
    /// # Errors
    /// The hosts that still use the gateway.
    pub(crate) fn delete_question(&self, list: &Hosts) -> Result<String, String> {
        match &self.entry {
            Entry::Gateway(g) => {
                let Some(g) = g else { return Ok(String::new()) };
                let users: Vec<&str> = list.users_of(&g.id).map(|h| h.name.as_str()).collect();
                if users.is_empty() {
                    return Ok(format!("Delete the gateway \"{}\"?", g.name));
                }
                let more = users.len().saturating_sub(3);
                let mut names = users[..users.len() - more].join(", ");
                if more > 0 {
                    names = format!("{names} and {more} more");
                }
                Err(format!("Hosts still use this gateway: {names}"))
            }
            Entry::Host(h) => Ok(h
                .as_ref()
                .map_or_else(String::new, |h| format!("Delete the host \"{}\"?", h.name))),
        }
    }

    /// The work of a confirmed **Delete**; `None` for a new entry.
    pub(crate) fn delete(&self) -> Option<Job> {
        let edit = match &self.entry {
            Entry::Gateway(g) => Edit::RemoveGateway(g.as_ref()?.id.clone()),
            Entry::Host(h) => Edit::RemoveHost(h.as_ref()?.id.clone()),
        };
        Some(Job {
            orders: self.item().map(Order::Delete).into_iter().collect(),
            edit,
            fresh: None,
        })
    }
}

fn ids<'a>(all: impl Iterator<Item = &'a String>) -> BTreeSet<String> {
    all.cloned().collect()
}

/// Whether the login at `g` names the end server, so that `g` makes the login there.
fn names_server(g: &Gateway) -> bool {
    g.form.is_some() || g.kind == Kind::Command
}

/// Whether `g` has a password in the Keychain.
fn gateway_password(g: &Gateway) -> bool {
    g.kind != Kind::Command && g.login == Login::Password
}

/// The user and the Touch ID choice of a host with a password of its own.
fn own_password(h: &Host) -> Option<(&str, bool)> {
    match &h.login {
        HostLogin::Own {
            user,
            login: Login::Password,
            touch,
        } => Some((user.as_deref().unwrap_or_default(), *touch)),
        _ => None,
    }
}

/// The order for an item: `now` and `old` are who it is for and its Touch ID choice, `None`
/// without a password.
fn item_order<T: PartialEq>(
    item: String,
    old: Option<(T, bool)>,
    now: Option<(T, bool)>,
    password: &str,
    head: impl FnOnce() -> String,
) -> Result<Option<Order>, Problem> {
    let Some((who, touch)) = now else {
        return Ok(old.map(|_| Order::Delete(item)));
    };
    if !password.is_empty() {
        return Ok(Some(Order::Set(item, Secret::new(&head(), password))));
    }
    match old {
        None => Err(problem("password", "Enter the password")),
        Some((was, _)) if was != who => Err(problem(
            "password",
            "A new address or user needs the password again",
        )),
        Some((_, was)) => Ok((was != touch).then(|| Order::Touch(item, touch))),
    }
}

fn job(orders: Vec<Order>, edit: Edit) -> Job {
    let fresh = orders.iter().find_map(|o| match o {
        Order::Set(item, _) => Some(item.clone()),
        _ => None,
    });
    Job {
        orders,
        edit,
        fresh,
    }
}

fn gateway_job(
    list: &Hosts,
    old: Option<&Gateway>,
    g: Gateway,
    password: &str,
) -> Result<Job, Problem> {
    let who = |g: &Gateway| {
        gateway_password(g).then(|| {
            let at = (g.user.clone(), g.address.to_ascii_lowercase());
            ((at, g.form.clone()), g.touch)
        })
    };
    let order = item_order(
        gateway_item(&g.id),
        old.and_then(who),
        who(&g),
        password,
        || {
            let also = also(list, &g);
            item_head(&g.user, &g.address, g.form.as_deref(), &also, g.touch)
        },
    )?;
    Ok(job(
        order.into_iter().collect(),
        Edit::SetGateway(Box::new(g)),
    ))
}

fn host_job(list: &Hosts, old: Option<&Host>, h: Host, password: &str) -> Result<Job, Problem> {
    let who = |h: &Host| {
        own_password(h).map(|(user, touch)| {
            let at = (user.to_owned(), h.address.to_ascii_lowercase());
            (at, touch)
        })
    };
    let order = item_order(
        host_item(&h.id),
        old.and_then(who),
        who(&h),
        password,
        || {
            let (user, touch) = own_password(&h).unwrap_or_default();
            item_head(user, &h.address, None, &[], touch)
        },
    )?;
    let mut orders: Vec<Order> = order.into_iter().collect();
    // "Same as the gateway" behind a jump server: its password may be used at this server too.
    let shares = |h: &Host| {
        let g = list.through(h)?;
        (h.login == HostLogin::Gateway && !names_server(g) && gateway_password(g))
            .then(|| (gateway_item(&g.id), h.address.to_ascii_lowercase()))
    };
    if let Some((item, server)) = shares(&h)
        && old.and_then(shares) != shares(&h)
    {
        orders.push(Order::Allow(item, server));
    }
    Ok(job(orders, Edit::SetHost(Box::new(h))))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"
[gateways.pam]
name = "PAM"
kind = "pam"
address = "pam.example.net"
user = "ink"
account = "root"

[gateways.jump]
kind = "jump"
address = "jump.example.net"
user = "ink"

[[hosts]]
name = "app-01"
address = "10.0.0.11"
through = "pam"

[[hosts]]
name = "runner"
address = "10.0.2.11"
through = "jump"
"#;

    fn list() -> Hosts {
        hosts::parse(LIST, None).unwrap().0
    }

    fn form(id: Option<&str>, gateway: bool) -> (Hosts, Form, Values) {
        let list = list();
        let form = Form::new(&list, id, gateway, vec!["prod".into()]).unwrap();
        let mut values = form.values(&list);
        form.settle(&list, &mut values);
        (list, form, values)
    }

    fn orders(j: &Job) -> Vec<String> {
        j.orders
            .iter()
            .map(|o| match o {
                Order::Set(i, _) => format!("set {i}"),
                Order::Has(i) => format!("has {i}"),
                Order::Delete(i) => format!("delete {i}"),
                Order::Allow(i, h) => format!("allow {i} {h}"),
                Order::Touch(i, on) => format!("touch {i} {on}"),
            })
            .collect()
    }

    /// The file after `j`, read again.
    fn after(j: &Job) -> Hosts {
        hosts::parse(&j.edit.apply(LIST).unwrap(), None).unwrap().0
    }

    #[test]
    fn an_unchanged_entry_saves_the_same_and_asks_the_helper_nothing() {
        for (id, gateway) in [
            ("pam", true),
            ("jump", true),
            ("app-01", false),
            ("runner", false),
        ] {
            let (list, form, v) = form(Some(id), gateway);
            let j = form.save(&list, &v, "").unwrap();
            assert_eq!(orders(&j), Vec::<String>::new(), "{id}");
            assert_eq!(after(&j), list, "{id}");
        }
    }

    #[test]
    fn a_new_gateway_needs_its_password() {
        let (list, form, mut v) = form(None, true);
        assert_eq!(form.save(&list, &v, "x").unwrap_err().key, "name");
        v.insert(Key::Name, "PAM".into());
        v.insert(Key::Address, " pam2.example.net ".into());
        v.insert(Key::User, "ink".into());
        assert_eq!(form.save(&list, &v, "").unwrap_err().key, "password");
        let j = form.save(&list, &v, "x").unwrap();
        // The name is taken: the id is another one.
        let Edit::SetGateway(g) = &j.edit else {
            panic!()
        };
        assert_ne!(g.id, "pam");
        assert_eq!((g.address.as_str(), g.touch), ("pam2.example.net", true));
        assert_eq!(orders(&j), [format!("set gw-{}", g.id)]);
        assert_eq!(j.fresh, Some(format!("gw-{}", g.id)));
        assert_eq!(after(&j).gateways.len(), 3);
    }

    #[test]
    fn a_password_belongs_to_one_user_at_one_address() {
        for (key, value) in [
            (Key::Address, "other.example.net"),
            (Key::User, "other"),
            (Key::Form, "jump"),
        ] {
            let (list, form, mut v) = form(Some("pam"), true);
            v.insert(key, value.into());
            assert_eq!(form.save(&list, &v, "").unwrap_err().key, "password");
            assert_eq!(orders(&form.save(&list, &v, "x").unwrap()), ["set gw-pam"]);
        }
        let (list, form, mut v) = form(Some("pam"), true);
        v.insert(Key::Name, "Other".into());
        v.insert(Key::Account, "oracle".into());
        v.insert(Key::Touch, "no".into());
        assert_eq!(
            orders(&form.save(&list, &v, "").unwrap()),
            ["touch gw-pam false"]
        );
        v.insert(Key::Login, "key".into());
        assert_eq!(
            orders(&form.save(&list, &v, "").unwrap()),
            ["delete gw-pam"]
        );
    }

    #[test]
    fn a_host_behind_a_jump_server_is_added_to_its_password() {
        let (list, form, mut v) = form(None, false);
        // The first gateway is the start; it makes the login itself.
        assert_eq!(v[&Key::Through], "pam");
        assert!(!form.shown(&list, &v, Key::Login) && form.shown(&list, &v, Key::Account));
        assert_eq!(
            form.hint(&list, &v, Key::Account),
            "Same as the gateway: root"
        );
        v.insert(Key::Address, "Db.example".into());
        let j = form.save(&list, &v, "").unwrap();
        assert_eq!(orders(&j), Vec::<String>::new());
        let Edit::SetHost(h) = &j.edit else { panic!() };
        assert_eq!(h.name, "Db.example");
        v.insert(Key::Through, "jump".into());
        form.settle(&list, &mut v);
        assert!(form.shown(&list, &v, Key::Login) && !form.shown(&list, &v, Key::Account));
        assert_eq!(
            orders(&form.save(&list, &v, "").unwrap()),
            ["allow gw-jump db.example"]
        );
    }

    #[test]
    fn a_direct_host_has_its_own_login() {
        let (list, form, mut v) = form(Some("app-01"), false);
        v.insert(Key::Through, String::new());
        form.settle(&list, &mut v);
        assert_eq!(v[&Key::Login], "password");
        assert_eq!(form.save(&list, &v, "x").unwrap_err().key, "user");
        v.insert(Key::User, "root".into());
        assert_eq!(form.save(&list, &v, "").unwrap_err().key, "password");
        assert_eq!(
            orders(&form.save(&list, &v, "x").unwrap()),
            ["set host-app-01"]
        );
        v.insert(Key::Login, "key".into());
        let j = form.save(&list, &v, "").unwrap();
        assert_eq!(orders(&j), Vec::<String>::new());
        assert!(after(&j).host("app-01").unwrap().through.is_none());
        assert_eq!(form.way(&list, &v).unwrap(), "This Mac \u{2192} 10.0.0.11");
    }

    #[test]
    fn a_gateway_in_use_is_not_deleted() {
        let (list, pam, _) = form(Some("pam"), true);
        let why = pam.delete_question(&list).unwrap_err();
        assert!(why.contains("app-01"), "{why}");
        let (list, host, _) = form(Some("app-01"), false);
        assert!(host.delete_question(&list).unwrap().contains("app-01"));
        let j = host.delete().unwrap();
        assert_eq!(orders(&j), Vec::<String>::new());
        let list = after(&j);
        assert!(pam.delete_question(&list).is_ok());
        assert_eq!(orders(&pam.delete().unwrap()), ["delete gw-pam"]);
    }

    #[test]
    fn a_command_line_reads_back() {
        for line in [
            "tsh ssh {account}@{server}",
            "x 'a b' \"it's\"",
            "x '' \"'\"",
        ] {
            let args = split_args(line).unwrap();
            assert_eq!(split_args(&join_args(&args)).unwrap(), args, "{line}");
        }
        assert_eq!(split_args("x 'a b' c").unwrap(), ["x", "a b", "c"]);
        assert!(split_args("x 'a").is_none());
    }

    #[test]
    fn a_wrong_port_is_named() {
        let (list, form, mut v) = form(Some("jump"), true);
        for bad in ["0", "70000", "ssh"] {
            v.insert(Key::Port, bad.into());
            assert_eq!(form.save(&list, &v, "").unwrap_err().key, "port", "{bad}");
        }
    }
}
