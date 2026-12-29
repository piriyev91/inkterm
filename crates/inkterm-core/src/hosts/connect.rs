//! From a host of the list to the command of its pane (FR-HOST-4, FR-HOST-5).

use std::fmt::Write as _;

use inkterm_config::hosts::{
    Gateway, Host, HostLogin, Hosts, Kind, Login, Problem, Tokens, check_gateway, check_host, fill,
};

/// The person's own `ssh` settings, read after ours: the first value of a key wins (D423).
const INCLUDES: &str = "\
Host *
    Include ~/.ssh/config
    Include /etc/ssh/ssh_config
";

/// The Keychain item of a gateway.
#[must_use]
pub fn gateway_item(id: &str) -> String {
    format!("gw-{id}")
}

/// The Keychain item of a host with a password of its own.
#[must_use]
pub fn host_item(id: &str) -> String {
    format!("host-{id}")
}

/// One login on the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hop {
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

/// What the pane of a host runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// `ssh` over these hops, the end server (or the PAM in its name form) last.
    Ssh(Vec<Hop>),
    /// The person's own command.
    Command(Vec<String>),
}

fn gateway_login(g: &Gateway) -> Option<String> {
    (g.login == Login::Password).then(|| gateway_item(&g.id))
}

/// The way to `host`.
///
/// # Errors
/// The host or its gateway is not usable; the text is for the person.
pub fn plan(list: &Hosts, host: &Host) -> Result<Plan, Problem> {
    check_host(host, list)?;
    let through = list.through(host);
    if let Some(g) = through {
        check_gateway(g)?;
    }
    let end = |user, item| Hop {
        address: host.address.to_ascii_lowercase(),
        port: host.port,
        user,
        item,
    };
    let own = |fallback: Option<&Gateway>| match (&host.login, fallback) {
        (HostLogin::Own { user, login, .. }, _) => end(
            user.clone(),
            (*login == Login::Password).then(|| host_item(&host.id)),
        ),
        (HostLogin::Gateway, Some(g)) => end(Some(g.user.clone()), gateway_login(g)),
        (HostLogin::Gateway, None) => end(None, None),
    };
    let Some(g) = through else {
        return Ok(Plan::Ssh(vec![own(None)]));
    };
    let tokens = Tokens {
        user: &g.user,
        account: host
            .account
            .as_deref()
            .or(g.account.as_deref())
            .unwrap_or_default(),
        server: &host.address,
        port: host.port,
    };
    let unusable = || Problem {
        key: "form",
        text: "The name form has an unknown token".to_owned(),
    };
    if g.kind == Kind::Command {
        let argv = g.command.iter().map(|a| fill(a, tokens));
        return Ok(Plan::Command(
            argv.collect::<Option<_>>().ok_or_else(unusable)?,
        ));
    }
    let gateway = |user| Hop {
        address: g.address.to_ascii_lowercase(),
        port: g.port,
        user: Some(user),
        item: gateway_login(g),
    };
    Ok(Plan::Ssh(match &g.form {
        Some(f) => vec![gateway(fill(f, tokens).ok_or_else(unusable)?)],
        None => vec![gateway(g.user.clone()), own(Some(g))],
    }))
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

/// The config file of one connection, whose marks are in the folder `dir` (FR-HOST-4).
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
            out.push_str("    PermitLocalCommand yes\n    LocalCommand /bin/rm -f");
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

/// The tickets of a connection: the number of the hop and the content of its file (FR-HOST-7).
#[must_use]
pub fn tickets(hops: &[Hop]) -> Vec<(usize, String)> {
    hops.iter()
        .enumerate()
        .filter_map(|(i, h)| {
            let (item, user) = (h.item.as_deref()?, h.user.as_deref()?);
            Some((i + 1, format!("{item}\n{user}\n{}\n", h.address)))
        })
        .collect()
}

/// The Keychain items a connection may use.
#[must_use]
pub fn items(plan: &Plan) -> Vec<&str> {
    match plan {
        Plan::Ssh(hops) => hops.iter().filter_map(|h| h.item.as_deref()).collect(),
        Plan::Command(_) => Vec::new(),
    }
}

/// The end servers the item of the jump server `g` also answers at: "Same as the gateway".
#[must_use]
pub fn also(list: &Hosts, g: &Gateway) -> Vec<String> {
    if g.form.is_some() || g.kind == Kind::Command {
        return Vec::new();
    }
    let mut out: Vec<String> = list
        .users_of(&g.id)
        .filter(|h| h.login == HostLogin::Gateway)
        .map(|h| h.address.to_ascii_lowercase())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The helper's `set` input up to the password itself: `password=` ends it.
#[must_use]
pub fn item_head(
    user: &str,
    address: &str,
    form: Option<&str>,
    also: &[String],
    touch: bool,
) -> String {
    let mut out = format!("v1\nuser={user}\nhost={}\n", address.to_ascii_lowercase());
    if let Some(f) = form {
        let _ = writeln!(out, "form={f}");
    }
    for h in also {
        let _ = writeln!(out, "also={h}");
    }
    let _ = write!(out, "touch={}\npassword=", u8::from(touch));
    out
}

/// The way in words: `This Mac -> PAM -> 10.0.0.11`.
#[must_use]
pub fn path_line(list: &Hosts, host: &Host) -> String {
    let end = if host.address.is_empty() {
        "?"
    } else {
        &host.address
    };
    match list.through(host) {
        Some(g) => format!("This Mac \u{2192} {} \u{2192} {end}", g.name),
        None => format!("This Mac \u{2192} {end}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_config::hosts::parse;

    const LIST: &str = r#"
[gateways.pam]
name = "PAM"
kind = "pam"
address = "PAM.example.net"
user = "ink"
account = "root"
[gateways.jump]
kind = "jump"
address = "2001:db8::1"
port = 2222
user = 'CORP\ink'
[gateways.own]
kind = "command"
user = "ink"
command = ["tsh", "ssh", "-p", "{port}", "{user}@{server}"]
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
user = "postgres"
login = "password"
[[hosts]]
id = "edge"
address = "edge.example.net"
[[hosts]]
id = "cloud"
address = "node-1"
port = 3022
through = "own"
"#;

    fn list() -> Hosts {
        parse(LIST, None).expect("good list").0
    }

    fn hops(id: &str) -> Vec<Hop> {
        let l = list();
        match plan(&l, l.host(id).unwrap()).unwrap() {
            Plan::Ssh(h) => h,
            Plan::Command(c) => panic!("{c:?}"),
        }
    }

    #[test]
    fn pam_takes_the_server_in_the_name() {
        let h = hops("app");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].user.as_deref(), Some("ink@root@10.0.0.11"));
        assert_eq!(
            tickets(&h),
            [(
                1,
                "gw-pam\nink@root@10.0.0.11\npam.example.net\n".to_owned()
            )]
        );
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
    LocalCommand /bin/rm -f '/tmp/c/ab/ticket.1' '/tmp/c/ab/sent.1'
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
            tickets(&h)
                .iter()
                .map(|(n, t)| (*n, t.lines().next().unwrap()))
                .collect::<Vec<_>>(),
            [(1, "gw-jump"), (2, "gw-jump")]
        );
        let text = config_text(&h, "/tmp/c/ab");
        assert!(text.contains("    ProxyJump [2001:db8::1]\n"), "{text}");
        assert!(text.contains("    User \"CORP\\\\ink\"\n"), "{text}");
        assert_eq!(text.matches("LocalCommand /bin/rm").count(), 1);
        let own = hops("db2");
        assert_eq!(own[1].item.as_deref(), Some("host-db2"));
        assert_eq!(own[1].user.as_deref(), Some("postgres"));
        let l = list();
        assert_eq!(also(&l, l.gateway("jump").unwrap()), ["db-1.example.net"]);
        assert!(also(&l, l.gateway("pam").unwrap()).is_empty());
    }

    #[test]
    fn direct_host_uses_the_persons_keys() {
        let h = hops("edge");
        assert!(tickets(&h).is_empty());
        let text = config_text(&h, "/tmp/c/ab");
        assert!(!text.contains("User ") && !text.contains("PubkeyAuthentication"));
        assert!(!text.contains("StrictHostKeyChecking"));
    }

    #[test]
    fn own_command_is_an_argument_list() {
        let l = list();
        let p = plan(&l, l.host("cloud").unwrap()).unwrap();
        assert_eq!(
            p,
            Plan::Command(
                ["tsh", "ssh", "-p", "3022", "ink@node-1"]
                    .map(str::to_owned)
                    .into()
            )
        );
        assert!(items(&p).is_empty());
    }

    #[test]
    fn a_bad_entry_starts_nothing() {
        let mut l = list();
        let mut h = l.host("app").unwrap().clone();
        h.address = "a\nProxyCommand x".into();
        assert_eq!(plan(&l, &h).unwrap_err().key, "address");
        l.gateways[0].user = "a\"\n".into();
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
        assert_eq!(
            path_line(&l, l.host("app").unwrap()),
            "This Mac \u{2192} PAM \u{2192} 10.0.0.11"
        );
        assert_eq!(
            item_head("ink", "PAM.x", Some("{user}@{server}"), &["a".into()], true),
            "v1\nuser=ink\nhost=pam.x\nform={user}@{server}\nalso=a\ntouch=1\npassword="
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
                    "localcommand /bin/rm -f '/tmp/c/ab/ticket.1' '/tmp/c/ab/sent.1'",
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
