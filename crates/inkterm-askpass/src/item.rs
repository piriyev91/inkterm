//! The content of one Keychain item: a password and everything that decides who may have it. It is
//! kept together so that a changed `hosts.toml` alone cannot send a password to another machine.
//!
//! Stored as text, one `key=value` a line after the version line, the password last:
//!
//! ```text
//! v1
//! user=ink
//! host=pam.example.net
//! form={user}@{account}@{server}
//! touch=1
//! password=...
//! ```

use crate::secret::Secret;

/// Longest payload read or written, bytes.
pub const MAX: usize = 16 * 1024;
const VERSION: &str = "v1";

/// One saved login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The user at the gateway.
    pub user: String,
    /// The gateway's address, as `ssh` names it.
    pub host: String,
    /// The pattern of the name form (`{user}@{account}@{server}`); `None` = the plain user.
    pub form: Option<String>,
    /// End servers behind a jump server that this password is also for.
    pub also: Vec<String>,
    /// Touch ID before use (D422).
    pub touch: bool,
    /// The password: not empty, one line.
    pub password: Secret,
}

/// Why a payload is refused. Names the key, never a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bad(pub &'static str);

/// A host name or an IP address, nothing that `ssh` or its config file could read otherwise.
#[must_use]
pub fn valid_host(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_:".contains(&b))
}

/// A user name, or the name form filled in.
#[must_use]
pub fn valid_user(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 512
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+@\\$#:".contains(&b))
}

impl Item {
    /// Reads a payload.
    ///
    /// # Errors
    /// An unknown version or key, a missing or invalid value.
    pub fn parse(bytes: &[u8]) -> Result<Self, Bad> {
        if bytes.len() > MAX {
            return Err(Bad("size"));
        }
        let mut rest = bytes;
        let mut line = || -> Option<&[u8]> {
            if rest.is_empty() {
                return None;
            }
            let end = rest.iter().position(|b| *b == b'\n');
            let (l, r) = end.map_or((rest, &[][..]), |i| (&rest[..i], &rest[i + 1..]));
            rest = r;
            Some(l)
        };
        if line() != Some(VERSION.as_bytes()) {
            return Err(Bad("version"));
        }
        let (mut user, mut host, mut form, mut touch, mut password) =
            (None, None, None, None, None);
        let mut also = Vec::new();
        while let Some(l) = line() {
            if password.is_some() {
                return Err(Bad("password"));
            }
            if let Some(p) = l.strip_prefix(b"password=") {
                if p.is_empty() || p.len() > 1024 || p.contains(&0) {
                    return Err(Bad("password"));
                }
                password = Some(Secret::new(p.to_vec()));
                continue;
            }
            let l = std::str::from_utf8(l).map_err(|_| Bad("text"))?;
            let (k, v) = l.split_once('=').ok_or(Bad("line"))?;
            match k {
                "user" if user.is_none() && valid_user(v) => user = Some(v.to_owned()),
                "user" => return Err(Bad("user")),
                "host" if host.is_none() && valid_host(v) => host = Some(v.to_owned()),
                "host" => return Err(Bad("host")),
                "form" if form.is_none() && valid_form(v) => form = Some(v.to_owned()),
                "form" => return Err(Bad("form")),
                "also" if valid_host(v) => also.push(v.to_owned()),
                "also" => return Err(Bad("also")),
                "touch" if touch.is_none() && (v == "0" || v == "1") => touch = Some(v == "1"),
                "touch" => return Err(Bad("touch")),
                _ => return Err(Bad("key")),
            }
        }
        Ok(Self {
            user: user.ok_or(Bad("user"))?,
            host: host.ok_or(Bad("host"))?,
            form,
            also,
            touch: touch.ok_or(Bad("touch"))?,
            password: password.ok_or(Bad("password"))?,
        })
    }

    /// The payload of this item.
    #[must_use]
    pub fn payload(&self) -> Secret {
        let mut out = Vec::with_capacity(MAX);
        let mut put = |k: &str, v: &str| {
            out.extend_from_slice(k.as_bytes());
            out.push(b'=');
            out.extend_from_slice(v.as_bytes());
            out.push(b'\n');
        };
        put("user", &self.user);
        put("host", &self.host);
        if let Some(f) = &self.form {
            put("form", f);
        }
        for h in &self.also {
            put("also", h);
        }
        put("touch", if self.touch { "1" } else { "0" });
        let mut all = Vec::with_capacity(out.len() + 1100);
        all.extend_from_slice(VERSION.as_bytes());
        all.push(b'\n');
        all.extend_from_slice(&out);
        all.extend_from_slice(b"password=");
        all.extend_from_slice(self.password.bytes());
        Secret::new(all)
    }

    /// Whether the password is for the login `user` at `host`.
    #[must_use]
    pub fn is_for(&self, user: &str, host: &str) -> bool {
        if host.eq_ignore_ascii_case(&self.host) {
            return match &self.form {
                None => user == self.user,
                Some(f) => fits(f, &self.user, user),
            };
        }
        user == self.user && self.also.iter().any(|h| h.eq_ignore_ascii_case(host))
    }
}

/// One part of a name form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part<'a> {
    Text(&'a str),
    User,
    Account,
    Server,
    Port,
}

/// The parts of `form`; `None` for an unknown token or a lone brace.
fn parts(form: &str) -> Option<Vec<Part<'_>>> {
    let mut out = Vec::new();
    let mut rest = form;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('{') {
            let (name, r) = r.split_once('}')?;
            out.push(match name {
                "user" => Part::User,
                "account" => Part::Account,
                "server" => Part::Server,
                "port" => Part::Port,
                _ => return None,
            });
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
    let once = |x| p.iter().filter(|y| **y == x).count() == 1;
    once(Part::User)
        && once(Part::Server)
        && p.iter()
            .all(|x| !matches!(x, Part::Text(t) if !valid_text(t)))
        && p.windows(2)
            .all(|w| matches!(w[0], Part::Text(_)) || matches!(w[1], Part::Text(_)))
}

fn valid_text(t: &str) -> bool {
    t.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-+@\\$#:".contains(&b))
}

/// Whether `name` is `form` with this user and a valid value for each other token.
fn fits(form: &str, user: &str, name: &str) -> bool {
    parts(form).is_some_and(|p| fits_parts(&p, user, name))
}

fn fits_parts(parts: &[Part<'_>], user: &str, name: &str) -> bool {
    let Some((first, rest)) = parts.split_first() else {
        return name.is_empty();
    };
    let ok: fn(&str) -> bool = match first {
        Part::Text(t) => {
            return name
                .strip_prefix(t)
                .is_some_and(|n| fits_parts(rest, user, n));
        }
        Part::User => {
            return name
                .strip_prefix(user)
                .is_some_and(|n| fits_parts(rest, user, n));
        }
        // No `@`: the account must not take over the server's place.
        Part::Account => |s| valid_user(s) && !s.contains('@'),
        Part::Server => valid_host,
        Part::Port => |s| s.parse::<u16>().is_ok_and(|p| p > 0),
    };
    (1..=name.len())
        .filter(|i| name.is_char_boundary(*i))
        .any(|i| ok(&name[..i]) && fits_parts(rest, user, &name[i..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pam() -> Item {
        Item {
            user: "ink".into(),
            host: "pam.example.net".into(),
            form: Some("{user}@{account}@{server}".into()),
            also: vec![],
            touch: true,
            password: Secret::new(b"p=a ss\xc3\xa9".to_vec()),
        }
    }

    #[test]
    fn payload_round_trip() {
        let mut i = pam();
        assert_eq!(Item::parse(i.payload().bytes()), Ok(i.clone()));
        i.form = None;
        i.touch = false;
        i.also = vec!["10.0.0.11".into(), "10.0.0.12".into()];
        assert_eq!(Item::parse(i.payload().bytes()), Ok(i));
    }

    /// The text that the app writes (`inkterm-core`, the test of `item_head`), byte for byte: the
    /// two crates share no code.
    #[test]
    fn reads_what_the_app_writes() {
        let head = "v1\nuser=ink\nhost=pam.x\nform={user}@{server}\nalso=a\ntouch=1\npassword=";
        let item = Item::parse(format!("{head}p=w").as_bytes()).unwrap();
        assert_eq!(
            (item.user.as_str(), item.host.as_str(), item.touch),
            ("ink", "pam.x", true)
        );
        assert_eq!(item.form.as_deref(), Some("{user}@{server}"));
        assert_eq!(item.also, ["a"]);
        assert_eq!(item.password.bytes(), b"p=w");
    }

    #[test]
    fn refuses_bad_payloads() {
        for (text, why) in [
            ("", "version"),
            ("v2\nuser=a", "version"),
            ("v1\nuser=a\nhost=b\ntouch=1", "password"),
            ("v1\nuser=a\nhost=b\ntouch=1\npassword=", "password"),
            (
                "v1\nuser=a\nhost=b\ntouch=1\npassword=x\nalso=c",
                "password",
            ),
            ("v1\nuser=a\nhost=b\npassword=x", "touch"),
            (
                "v1\nuser=-oProxyCommand\nhost=b\ntouch=1\npassword=x",
                "user",
            ),
            ("v1\nuser=a\nhost=b c\ntouch=1\npassword=x", "host"),
            ("v1\nuser=a\nhost=b\nhost=c\ntouch=1\npassword=x", "host"),
            (
                "v1\nuser=a\nhost=b\nform={user}{server}\ntouch=1\npassword=x",
                "form",
            ),
            ("v1\nuser=a\nhost=b\nother=1\ntouch=1\npassword=x", "key"),
        ] {
            assert_eq!(Item::parse(text.as_bytes()), Err(Bad(why)), "{text:?}");
        }
    }

    #[test]
    fn password_is_for_its_own_login_only() {
        let i = pam();
        assert!(i.is_for("ink@root@10.0.0.11", "pam.example.net"));
        assert!(i.is_for("ink@root#corp.example@db-1.example", "PAM.example.net"));
        for (user, host) in [
            ("ink@root@10.0.0.11", "other.example.net"),
            ("ink@root@10.0.0.11", "pam.example.net.evil"),
            ("eve@root@10.0.0.11", "pam.example.net"),
            ("ink2@root@10.0.0.11", "pam.example.net"),
            ("ink", "pam.example.net"),
            ("ink@10.0.0.11", "pam.example.net"),
            ("ink@root@x@10.0.0.11", "pam.example.net"),
            ("ink@root@", "pam.example.net"),
            ("ink", "10.0.0.11"),
        ] {
            assert!(!i.is_for(user, host), "{user} {host}");
        }
    }

    #[test]
    fn jump_server_also_answers_at_allowed_servers() {
        let mut i = pam();
        i.form = None;
        i.also = vec!["10.0.0.11".into()];
        assert!(i.is_for("ink", "pam.example.net"));
        assert!(i.is_for("ink", "10.0.0.11"));
        assert!(!i.is_for("ink", "10.0.0.12"));
        assert!(!i.is_for("root", "10.0.0.11"));
    }

    #[test]
    fn forms() {
        for f in [
            "{user}@{server}",
            "{user}@{account}@{server}",
            "{user}+{server}#{port}",
        ] {
            assert!(valid_form(f), "{f}");
        }
        for f in [
            "",
            "{user}",
            "{server}",
            "{user}@{x}@{server}",
            "{user}@{server",
            "{user} {server}",
            "{user}@{user}@{server}",
        ] {
            assert!(!valid_form(f), "{f}");
        }
        assert!(fits("{user}+{server}#{port}", "ink", "ink+db-1#2222"));
        assert!(!fits("{user}+{server}#{port}", "ink", "ink+db-1#0"));
    }

    /// The app keeps the same rules (`inkterm_config::hosts`) and reads the same table.
    #[test]
    fn the_shared_table() {
        for line in include_str!("../tests/data/names.txt").lines() {
            let mut it = line.splitn(3, ' ');
            let (kind, yes, value) = (it.next(), it.next(), it.next().unwrap_or_default());
            let got = match kind {
                Some("host") => valid_host(value),
                Some("user") => valid_user(value),
                Some("form") => valid_form(value),
                _ => continue,
            };
            assert_eq!(got, yes == Some("yes"), "{line}");
        }
    }
}
