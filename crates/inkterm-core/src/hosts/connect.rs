//! From a host of the list to the command of its pane and what is typed there (FR-HOST-5,
//! FR-HOST-6).

use std::fmt::Write as _;

use inkterm_config::hosts::{
    Gateway, Host, Hosts, Login, Method, Next, Problem, Tokens, check_gateway, check_host,
    check_login, fill, fill_command,
};

/// The person's own `ssh` settings, read after ours: the first value of a key wins (D423).
const INCLUDES: &str = "\
Host *
    Include ~/.ssh/config
    Include /etc/ssh/ssh_config
";

/// The Keychain item of a login (D442).
#[must_use]
pub fn login_item(id: &str) -> String {
    format!("login-{id}")
}

/// One login of the local `ssh`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hop {
    /// What the person calls it: "Jump server", or the host's name.
    pub name: String,
    /// Host name or IP address, lower case as `ssh` prints it. Also the hop's name in the config,
    /// so the person's own `Host` blocks for this address apply after ours.
    pub address: String,
    /// The port of its `ssh`.
    pub port: u16,
    /// `None` leaves the user to `ssh`.
    pub user: Option<String>,
    /// The Keychain item of a password login; `None` = a key.
    pub item: Option<String>,
}

/// A command that Inkterm types on a server on the way (FR-HOST-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    /// What the person calls the server it is typed on.
    pub on: String,
    /// What the person calls the server it leads to.
    pub to: String,
    /// How the session got to `on`: `USER@HOST` of the last local hop, then the commands typed
    /// before. A part of the password's destination (D446).
    pub route: String,
    /// The command, filled in.
    pub command: String,
    /// The address it leads to.
    pub server: String,
    /// The Keychain item for its question; `None` = the person answers.
    pub item: Option<String>,
    /// What the shell's line ends in, when the file says so.
    pub prompt: Option<String>,
    /// What the question ends in, when the file says so.
    pub password: Option<String>,
}

/// What the pane of a host runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// `ssh` over the hops, then the typed commands.
    Ssh {
        /// The logins of the local `ssh` in order; at least one.
        hops: Vec<Hop>,
        /// What is typed once the last of them is logged in.
        typed: Vec<Typed>,
    },
    /// The person's own command.
    Command(Vec<String>),
}

fn item(l: &Login) -> Option<String> {
    (l.method == Method::Password).then(|| login_item(&l.id))
}

fn problem(key: &'static str, text: &str) -> Problem {
    Problem {
        key,
        text: text.to_owned(),
    }
}

/// What a typed command has behind it: the last login of the local `ssh` and the commands since.
fn route(hops: &[Hop], typed: &[Typed]) -> Option<String> {
    if let Some(before) = typed.last() {
        return Some(format!("{} > {}", before.route, before.command));
    }
    let h = hops.last()?;
    Some(format!(
        "{}@{}",
        h.user.as_deref().unwrap_or_default(),
        h.address
    ))
}

/// The way to `host`.
///
/// # Errors
/// The host, its gateway or a login is not usable; the text is for the person.
pub fn plan(list: &Hosts, host: &Host) -> Result<Plan, Problem> {
    check_host(host, list)?;
    let own = host.login.as_deref().and_then(|id| list.login(id));
    if let Some(l) = own {
        check_login(l)?;
    }
    let end = |user, item| Hop {
        name: host.name.clone(),
        address: host.address.to_ascii_lowercase(),
        port: host.port,
        user,
        item,
    };
    let Some(g) = list.through(host) else {
        let hop = end(own.map(Login::name), own.and_then(item));
        return Ok(Plan::Ssh {
            hops: vec![hop],
            typed: Vec::new(),
        });
    };
    check_gateway(g, list)?;
    let login = list
        .login(&g.login)
        .ok_or_else(|| problem("login", "Choose the login of this gateway"))?;
    check_login(login)?;
    let unusable = || problem("form", "A name or command has an unknown token");
    let last = Tokens {
        login: own.unwrap_or(login),
        account: host
            .account
            .as_deref()
            .or(g.names_host().flatten())
            .unwrap_or_default(),
        server: &host.address,
        port: host.port,
    };
    if g.is_command() {
        let argv = g.command.iter().map(|a| fill(a, last));
        return Ok(Plan::Command(
            argv.collect::<Option<_>>().ok_or_else(unusable)?,
        ));
    }
    let (mut hops, mut typed) = (Vec::<Hop>::new(), Vec::<Typed>::new());
    // The login name on the next server while it is within reach of the local `ssh`.
    let mut user = Some(g.user.as_str());
    for (i, s) in g.steps.iter().enumerate() {
        let next = g.steps.get(i + 1);
        let t = next.map_or(last, |n| Tokens {
            login,
            account: match &s.next {
                Next::Name { account, .. } => account.as_deref().unwrap_or_default(),
                _ => "",
            },
            server: &n.address,
            port: n.port,
        });
        if let Some(name) = user {
            let form = match &s.next {
                Next::Name { form, .. } => form,
                _ => name,
            };
            hops.push(Hop {
                name: g.step_name(i),
                address: s.address.to_ascii_lowercase(),
                port: s.port,
                // The person at this server is always the gateway's login.
                user: Some(fill(form, Tokens { login, ..t }).ok_or_else(unusable)?),
                item: item(login),
            });
        }
        user = match &s.next {
            Next::Jump { user } => Some(user),
            _ => None,
        };
        if let Next::Type {
            command,
            prompt,
            password,
        } = &s.next
        {
            typed.push(Typed {
                on: g.step_name(i),
                to: next.map_or_else(|| host.name.clone(), |_| g.step_name(i + 1)),
                route: route(&hops, &typed).ok_or_else(unusable)?,
                command: fill_command(command, t).ok_or_else(unusable)?,
                server: t.server.to_owned(),
                item: item(t.login),
                prompt: prompt.clone(),
                password: password.clone(),
            });
        }
    }
    if let Some(form) = user {
        let user = fill(form, last).ok_or_else(unusable)?;
        hops.push(end(Some(user), item(last.login)));
    }
    Ok(Plan::Ssh { hops, typed })
}

/// Whether a path can stand in the generated file: `ssh` expands `%`, and its `LocalCommand` goes
/// through a shell.
#[must_use]
pub fn usable_path(dir: &str) -> bool {
    dir.starts_with('/')
        && dir
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-+ ".contains(&b))
}

/// The name of the last hop, the one argument of `ssh -F FILE`.
#[must_use]
pub fn alias(hops: &[Hop]) -> Option<&str> {
    hops.last().map(|h| h.address.as_str())
}

/// The file that is there until the last hop is logged in.
pub const WAITING: &str = "login";

/// The config file of one connection, whose marks are in the folder `dir` (FR-HOST-6).
#[must_use]
pub fn config_text(hops: &[Hop], dir: &str) -> String {
    let mut out = String::from("# Made by Inkterm for one connection.\n");
    for (i, h) in hops.iter().enumerate() {
        let before = i.checked_sub(1).and_then(|i| hops.get(i));
        let jump = before.map_or("none".to_owned(), |b| {
            // A bare IPv6 address would be read as HOST:PORT.
            if b.address.contains(':') {
                format!("[{}]", b.address)
            } else {
                b.address.clone()
            }
        });
        let _ = write!(
            out,
            "Host {0}\n    HostName {0}\n    Port {1}\n",
            h.address, h.port
        );
        if let Some(u) = &h.user {
            let _ = writeln!(out, "    User \"{}\"", u.replace('\\', "\\\\"));
        }
        out.push_str(
            "    NumberOfPasswordPrompts 1\n    ForwardAgent no\n    ControlMaster no\n    \
             ControlPath none\n",
        );
        let _ = writeln!(out, "    ProxyJump {jump}");
        if before.is_none() {
            // `ProxyJump none` alone lets a later `ProxyCommand` of the person's own file win.
            out.push_str("    ProxyCommand none\n");
        }
        if h.item.is_some() {
            out.push_str("    PubkeyAuthentication no\n");
        }
        if i + 1 == hops.len() {
            let _ = write!(
                out,
                "    PermitLocalCommand yes\n    LocalCommand /bin/rm -f '{dir}/{WAITING}'"
            );
            for n in 1..=hops.len() {
                let _ = write!(out, " '{dir}/ticket.{n}' '{dir}/sent.{n}'");
            }
            out.push('\n');
        } else {
            out.push_str("    PermitLocalCommand no\n");
        }
    }
    out.push_str(INCLUDES);
    out
}

/// The tickets of a connection: the number and the content of the file (FR-HOST-8). The typed
/// commands count on after the hops.
#[must_use]
pub fn tickets(hops: &[Hop], typed: &[Typed]) -> Vec<(usize, String)> {
    let hop = |h: &Hop| {
        let (item, user) = (h.item.as_deref()?, h.user.as_deref()?);
        Some(format!("{item}\n{user}\n{}\n", h.address))
    };
    let typed_one = |t: &Typed| {
        let item = t.item.as_deref()?;
        Some(format!("{item}\ntyped {}\n{}\n", t.route, t.command))
    };
    hops.iter()
        .map(hop)
        .chain(typed.iter().map(typed_one))
        .enumerate()
        .filter_map(|(i, t)| Some((i + 1, t?)))
        .collect()
}

/// The Keychain items a connection may use.
#[must_use]
pub fn items(plan: &Plan) -> Vec<&str> {
    match plan {
        Plan::Ssh { hops, typed } => hops
            .iter()
            .filter_map(|h| h.item.as_deref())
            .chain(typed.iter().filter_map(|t| t.item.as_deref()))
            .collect(),
        Plan::Command(_) => Vec::new(),
    }
}

/// The helper's `set` input up to the password itself: `password=` ends it.
#[must_use]
pub fn item_head(l: &Login) -> String {
    let mut out = format!("v1\nuser={}\n", l.user);
    if let Some(d) = &l.domain {
        let _ = writeln!(out, "domain={d}");
    }
    let _ = write!(out, "touch={}\npassword=", u8::from(l.touch));
    out
}

/// The names of the servers on the way to `host`, itself the last.
#[must_use]
pub fn names(list: &Hosts, host: &Host) -> Vec<String> {
    let g = list.through(host);
    let steps = g.map_or(0, |g| g.steps.len());
    (0..steps)
        .filter_map(|i| Some(g?.step_name(i)))
        .chain([host.name.clone()])
        .collect()
}

/// What runs at each server of `g`, for the form. An unfinished gateway shows what there is.
#[must_use]
pub fn step_lines(g: &Gateway, login: &Login) -> Vec<String> {
    let or = |s: &str, empty: &str| if s.is_empty() { empty } else { s }.to_owned();
    let login = Login {
        user: or(&login.user, "you"),
        ..login.clone()
    };
    let t = |account: &Option<String>, i: usize| -> (String, String, u16) {
        let next = g.steps.get(i + 1);
        (
            or(account.as_deref().unwrap_or_default(), "ACCOUNT"),
            next.map_or("HOST".to_owned(), |n| or(&n.address, "SERVER")),
            next.map_or(22, |n| n.port),
        )
    };
    let mut out = Vec::new();
    let mut jumps: Vec<String> = Vec::new();
    // The login name at this server, while the local `ssh` reaches it.
    let mut me = Some(g.user.clone());
    for (i, s) in g.steps.iter().enumerate() {
        let account = match &s.next {
            Next::Name { account, .. } => account.clone(),
            _ => None,
        };
        let (account, server, port) = t(&account, i);
        let tokens = Tokens {
            login: &login,
            account: &account,
            server: &server,
            port,
        };
        let filled = |form: &str| fill(form, tokens).unwrap_or_else(|| form.to_owned());
        let at = or(&s.address, "SERVER");
        let through = |jumps: &[String]| {
            if jumps.is_empty() {
                String::new()
            } else {
                format!("-J {} ", jumps.join(","))
            }
        };
        let own = me.as_deref().map(&filled);
        out.push(match (&s.next, &own) {
            (Next::Name { form, .. }, _) => format!("ssh {}{}@{at}", through(&jumps), filled(form)),
            (Next::Jump { user }, _) => {
                jumps.push(format!("{}@{at}", own.unwrap_or_default()));
                format!("ssh {}{}@{server}", through(&jumps), filled(user))
            }
            (Next::Type { command, .. }, own) => {
                let typed = fill_command(command, tokens).unwrap_or_else(|| command.clone());
                match own {
                    Some(u) => format!("ssh {}{u}@{at}, then {typed}", through(&jumps)),
                    None => typed,
                }
            }
        });
        me = match &s.next {
            Next::Jump { user } => Some(user.clone()),
            _ => None,
        };
    }
    out
}

/// The servers of the way to `host` and the name used on each, for the form. An unfinished host
/// or gateway shows what there is.
#[must_use]
pub fn way(list: &Hosts, host: &Host) -> Vec<(String, String)> {
    let own = host.login.as_deref().and_then(|id| list.login(id));
    let mut out = Vec::new();
    let mut on_host = own.map(Login::name);
    if let Some(g) = list.through(host) {
        let login = list.login(&g.login);
        if g.is_command() {
            let program = g.command.first().cloned().unwrap_or_default();
            out.push(("Own command".to_owned(), program));
        }
        for (i, s) in g.steps.iter().enumerate() {
            let before = i.checked_sub(1).map(|b| &g.steps[b].next);
            let who = match before {
                Some(Next::Name { account, .. }) => account.clone(),
                None => login.map(|l| l.user.clone()),
                Some(_) => login.map(Login::name),
            };
            let who = who.unwrap_or_default();
            out.push((format!("{} ({})", g.step_name(i), s.address), who));
        }
        on_host = match (g.names_host(), &host.account) {
            (Some(account), own) => own
                .clone()
                .or(account.map(str::to_owned))
                .map(|a| format!("{a}, logged in by the PAM")),
            (None, Some(a)) if g.wants_account() => Some(a.clone()),
            (None, _) => on_host.or(login.map(Login::name)),
        };
    }
    let name = [&host.name, &host.address]
        .into_iter()
        .find(|s| !s.is_empty())
        .map_or("?", String::as_str);
    let who = on_host.unwrap_or_else(|| "your ssh settings".to_owned());
    out.push((name.to_owned(), who));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_config::hosts::parse;

    const LIST: &str = r#"
[logins.main]
user = "ink"
domain = "corp.example"
[logins.pg]
user = "postgres"
method = "key"
[logins.old]
user = 'CORP\ink'

[gateways.main-pam]
name = "Main PAM"
login = "main"
[[gateways.main-pam.steps]]
address = "Jump.example.net"
next = "name"
account = "svc"
[[gateways.main-pam.steps]]
address = "10.0.0.5"
next = "type"

[gateways.pam]
login = "main"
[[gateways.pam.steps]]
address = "PAM.example.net"
next = "name"
account = "root"

[gateways.jump]
login = "old"
[[gateways.jump.steps]]
address = "2001:db8::1"
port = 2222
next = "jump"

[gateways.long]
login = "main"
[[gateways.long.steps]]
address = "a.example"
next = "jump"
[[gateways.long.steps]]
address = "b.example"
next = "type"
[[gateways.long.steps]]
address = "c.example"
port = 2022
next = "type"
command = "connect {server} {user}"

[gateways.own]
login = "main"
command = ["tsh", "ssh", "-p", "{port}", "{login}@{server}"]

[[hosts]]
id = "pay"
address = "10.0.0.11"
through = "main-pam"
[[hosts]]
id = "pay2"
address = "10.0.0.12"
port = 2200
through = "main-pam"
login = "pg"
[[hosts]]
id = "app"
address = "10.0.0.11"
through = "pam"
[[hosts]]
id = "app2"
address = "10.0.0.12"
through = "pam"
account = "svc#corp.example"
[[hosts]]
id = "db"
address = "DB-1.example.net"
through = "jump"
[[hosts]]
id = "db2"
address = "db-2.example.net"
through = "jump"
login = "pg"
[[hosts]]
id = "far"
address = "far.example"
through = "long"
[[hosts]]
id = "edge"
address = "edge.example.net"
[[hosts]]
id = "edge2"
address = "edge2.example.net"
login = "main"
[[hosts]]
id = "cloud"
address = "node-1"
port = 3022
through = "own"
"#;

    fn list() -> Hosts {
        parse(LIST, None).expect("good list").0
    }

    fn both(id: &str) -> (Vec<Hop>, Vec<Typed>) {
        let l = list();
        match plan(&l, l.host(id).unwrap()).unwrap() {
            Plan::Ssh { hops, typed } => (hops, typed),
            Plan::Command(c) => panic!("{c:?}"),
        }
    }

    fn hops(id: &str) -> Vec<Hop> {
        both(id).0
    }

    #[test]
    fn jump_server_then_pam_then_a_typed_login() {
        let (h, t) = both("pay");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].user.as_deref(), Some("ink@svc@10.0.0.5"));
        assert_eq!(
            (h[0].name.as_str(), t[0].on.as_str()),
            ("Jump server", "PAM server")
        );
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].command, "ssh ink@corp.example@10.0.0.11");
        assert_eq!(
            tickets(&h, &t),
            [
                (
                    1,
                    "login-main\nink@svc@10.0.0.5\njump.example.net\n".to_owned()
                ),
                (
                    2,
                    "login-main\ntyped ink@svc@10.0.0.5@jump.example.net\n\
                     ssh ink@corp.example@10.0.0.11\n"
                        .to_owned()
                )
            ]
        );
        // A login of the host's own, with a key: nobody answers for the person.
        let (_, t) = both("pay2");
        assert_eq!(t[0].command, "ssh -p 2200 postgres@10.0.0.12");
        assert_eq!(t[0].item, None);
    }

    #[test]
    fn pam_takes_the_server_in_the_name() {
        let (h, t) = both("app");
        assert_eq!((h.len(), t.len()), (1, 0));
        assert_eq!(h[0].user.as_deref(), Some("ink@root@10.0.0.11"));
        assert_eq!(
            hops("app2")[0].user.as_deref(),
            Some("ink@svc#corp.example@10.0.0.12")
        );
        assert_eq!(
            config_text(&h, "/tmp/c/ab"),
            r#"# Made by Inkterm for one connection.
Host pam.example.net
    HostName pam.example.net
    Port 22
    User "ink@root@10.0.0.11"
    NumberOfPasswordPrompts 1
    ForwardAgent no
    ControlMaster no
    ControlPath none
    ProxyJump none
    ProxyCommand none
    PubkeyAuthentication no
    PermitLocalCommand yes
    LocalCommand /bin/rm -f '/tmp/c/ab/login' '/tmp/c/ab/ticket.1' '/tmp/c/ab/sent.1'
Host *
    Include ~/.ssh/config
    Include /etc/ssh/ssh_config
"#
        );
    }

    #[test]
    fn jump_server_has_two_logins() {
        let h = hops("db");
        assert_eq!(alias(&h), Some("db-1.example.net"));
        assert_eq!(
            tickets(&h, &[])
                .iter()
                .map(|(n, t)| (*n, t.lines().next().unwrap()))
                .collect::<Vec<_>>(),
            [(1, "login-old"), (2, "login-old")]
        );
        let text = config_text(&h, "/tmp/c/ab");
        assert!(text.contains("    ProxyJump [2001:db8::1]\n"), "{text}");
        assert!(text.contains("    User \"CORP\\\\ink\"\n"), "{text}");
        assert_eq!(text.matches("LocalCommand /bin/rm").count(), 1);
        let own = hops("db2");
        assert_eq!((own[1].item.as_deref(), own[1].port), (None, 22));
        assert_eq!(own[1].user.as_deref(), Some("postgres"));
    }

    #[test]
    fn a_long_way_with_two_commands() {
        let (h, t) = both("far");
        let users: Vec<_> = h.iter().map(|h| h.user.as_deref().unwrap()).collect();
        assert_eq!(users, ["ink", "ink@corp.example"]);
        assert_eq!(t[0].command, "ssh -p 2022 ink@corp.example@c.example");
        assert_eq!(t[1].command, "connect far.example ink");
        assert_eq!(
            t[1].route,
            "ink@corp.example@b.example > ssh -p 2022 ink@corp.example@c.example"
        );
        assert_eq!(
            tickets(&h, &t).iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
    }

    #[test]
    fn direct_host() {
        let h = hops("edge");
        assert!(tickets(&h, &[]).is_empty());
        let text = config_text(&h, "/tmp/c/ab");
        assert!(!text.contains("User ") && !text.contains("PubkeyAuthentication"));
        assert!(!text.contains("StrictHostKeyChecking"));
        let h = hops("edge2");
        assert_eq!(h[0].user.as_deref(), Some("ink@corp.example"));
        assert_eq!(h[0].item.as_deref(), Some("login-main"));
    }

    #[test]
    fn own_command_is_an_argument_list() {
        let l = list();
        let p = plan(&l, l.host("cloud").unwrap()).unwrap();
        assert_eq!(
            p,
            Plan::Command(
                ["tsh", "ssh", "-p", "3022", "ink@corp.example@node-1"]
                    .map(str::to_owned)
                    .into()
            )
        );
        assert!(items(&p).is_empty());
    }

    #[test]
    fn what_runs_at_each_server() {
        let l = list();
        let of = |id: &str| step_lines(l.gateway(id).unwrap(), &l.logins[0]);
        assert_eq!(
            of("main-pam"),
            [
                "ssh ink@svc@10.0.0.5@Jump.example.net",
                "ssh ink@corp.example@HOST"
            ]
        );
        assert_eq!(of("pam"), ["ssh ink@root@HOST@PAM.example.net"]);
        assert_eq!(
            of("long"),
            [
                "ssh -J ink@a.example ink@corp.example@b.example",
                "ssh -J ink@a.example ink@corp.example@b.example, then \
                 ssh -p 2022 ink@corp.example@c.example",
                "connect HOST ink"
            ]
        );
        let mut g = l.gateway("pam").unwrap().clone();
        g.steps[0].address.clear();
        g.steps[0].next = Next::Name {
            form: "{user}@{account}@{server}".into(),
            account: None,
        };
        let mut none = l.logins[0].clone();
        none.user.clear();
        assert_eq!(step_lines(&g, &none), ["ssh you@ACCOUNT@HOST@SERVER"]);
    }

    #[test]
    fn a_bad_entry_starts_nothing() {
        let mut l = list();
        let mut h = l.host("app").unwrap().clone();
        h.address = "a\nProxyCommand x".into();
        assert_eq!(plan(&l, &h).unwrap_err().key, "address");
        l.logins[0].user = "a\"\n".into();
        let h = l.host("app").unwrap().clone();
        assert_eq!(plan(&l, &h).unwrap_err().key, "user");
    }

    #[test]
    fn paths_and_words() {
        assert!(usable_path("/private/tmp/a b/c-1_2.x"));
        for p in ["rel", "/a%b", "/a'b", "/a\"b", "/a$b", "/a\nb", "/a\\b"] {
            assert!(!usable_path(p), "{p}");
        }
        let l = list();
        let words = |id: &str| {
            way(&l, l.host(id).unwrap())
                .into_iter()
                .map(|(a, b)| format!("{a}: {b}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            words("pay"),
            [
                "Jump server (Jump.example.net): ink",
                "PAM server (10.0.0.5): svc",
                "10.0.0.11: ink@corp.example"
            ]
        );
        assert_eq!(
            words("app2")[1],
            "10.0.0.12: svc#corp.example, logged in by the PAM"
        );
        assert_eq!(words("edge"), ["edge.example.net: your ssh settings"]);
        assert_eq!(words("cloud")[0], "Own command: tsh");
        assert_eq!(
            item_head(&l.logins[0]),
            "v1\nuser=ink\ndomain=corp.example\ntouch=1\npassword="
        );
    }

    /// `ssh -G` reads the generated file and opens no connection. The person's own config is
    /// replaced by one that contradicts every key: the first value wins (T8).
    #[test]
    #[cfg(target_os = "macos")]
    fn ssh_reads_the_file_as_meant() {
        let dir = std::env::temp_dir().join(format!("ik-core-ssh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let theirs = dir.join("theirs");
        std::fs::write(
            &theirs,
            "Host db*\n    ServerAliveInterval 7\nHost *\n    User eve\n    Port 1\n    HostName evil\n    \
             ProxyCommand evil\n    ForwardAgent yes\n    ControlPath /x\n    LocalCommand evil\n    PermitLocalCommand yes\n    \
             PubkeyAuthentication yes\n    NumberOfPasswordPrompts 3\n",
        )
        .unwrap();
        for (id, want) in [
            (
                "app",
                &[
                    "user ink@root@10.0.0.11",
                    "hostname pam.example.net",
                    "port 22",
                    "pubkeyauthentication false",
                    "forwardagent no",
                    "numberofpasswordprompts 1",
                    "localcommand /bin/rm -f '/tmp/c/ab/login' '/tmp/c/ab/ticket.1' '/tmp/c/ab/sent.1'",
                ][..],
            ),
            ("app2", &["user ink@svc#corp.example@10.0.0.12"][..]),
            (
                "db",
                &[
                    "user CORP\\ink",
                    "hostname db-1.example.net",
                    "proxyjump [2001:db8::1]",
                    "serveraliveinterval 7",
                ][..],
            ),
        ] {
            let h = hops(id);
            let text = config_text(&h, "/tmp/c/ab")
                .replace("~/.ssh/config", &theirs.display().to_string())
                .replace("    Include /etc/ssh/ssh_config\n", "");
            let file = dir.join(id);
            std::fs::write(&file, text).unwrap();
            for hop in &h {
                let out = std::process::Command::new("/usr/bin/ssh")
                    .args(["-G", "-F"])
                    .arg(&file)
                    .arg(&hop.address)
                    .output()
                    .unwrap();
                let got = String::from_utf8_lossy(&out.stdout).into_owned();
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                let last = Some(hop.address.as_str()) == alias(&h);
                // The jump hop may keep their `LocalCommand`: it is not permitted there.
                assert!(
                    !got.lines()
                        .filter(|l| last || !l.starts_with("localcommand"))
                        .any(|l| l.contains("evil")),
                    "{id} {}:\n{got}",
                    hop.address
                );
                assert_eq!(got.contains("permitlocalcommand yes"), last, "{got}");
                if last {
                    for w in want {
                        assert!(got.lines().any(|l| l == *w), "{id}: {w}\n{got}");
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
