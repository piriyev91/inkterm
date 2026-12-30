//! The content of one Keychain item: the password of one login and the destinations it may be sent
//! to (D442, D445). They are kept together so that a changed `hosts.toml` alone cannot send a
//! password anywhere else.
//!
//! Stored as text, one `key=value` a line after the version line, the password last:
//!
//! ```text
//! v1
//! user=ink
//! domain=corp.example
//! for=ssh pam.example.net
//! for=typed ink@jump.example.net > ssh ink@corp.example@10.0.0.11
//! touch=1
//! password=...
//! ```

use crate::secret::Secret;

/// Longest payload read or written, bytes.
pub const MAX: usize = 64 * 1024;
/// Longest password.
const PASSWORD: usize = 1024;
/// Longest destination.
const DESTINATION: usize = 4096;
const VERSION: &str = "v1";

/// One saved login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The user.
    pub user: String,
    /// The user's domain.
    pub domain: Option<String>,
    /// Where the password may go ([`ssh_to`], [`typed`]), the oldest first.
    pub to: Vec<String>,
    /// Touch ID before every use (D422).
    pub touch: bool,
    /// The password: not empty, one line.
    pub password: Secret,
}

/// The destination of a question of the local `ssh` about `host`.
#[must_use]
pub fn ssh_to(host: &str) -> String {
    format!("ssh {}", host.to_ascii_lowercase())
}

/// The destination of a question below `command`, typed behind `route` (D446).
#[must_use]
pub fn typed(route: &str, command: &str) -> String {
    format!("typed {route} > {command}")
}

/// One line of printable ASCII.
#[must_use]
pub fn valid_line(s: &str) -> bool {
    !s.is_empty() && s.len() <= DESTINATION && s.bytes().all(|b| (b' '..=b'~').contains(&b))
}

fn valid_destination(s: &str) -> bool {
    match s.split_once(' ') {
        Some(("ssh", host)) => valid_host(host),
        Some(("typed", rest)) => valid_line(rest) && rest.contains(" > "),
        _ => false,
    }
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

/// A login name: a user, or one with the next server in it.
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
        let (mut user, mut domain, mut touch, mut password) = (None, None, None, None);
        let mut to = Vec::new();
        while let Some(l) = line() {
            if password.is_some() {
                return Err(Bad("password"));
            }
            if let Some(p) = l.strip_prefix(b"password=") {
                if p.is_empty() || p.len() > PASSWORD || p.contains(&0) {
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
                "domain" if domain.is_none() && valid_host(v) => domain = Some(v.to_owned()),
                "domain" => return Err(Bad("domain")),
                "for" if valid_destination(v) => to.push(v.to_owned()),
                "for" => return Err(Bad("for")),
                "touch" if touch.is_none() && (v == "0" || v == "1") => touch = Some(v == "1"),
                "touch" => return Err(Bad("touch")),
                _ => return Err(Bad("key")),
            }
        }
        Ok(Self {
            user: user.ok_or(Bad("user"))?,
            domain,
            to,
            touch: touch.ok_or(Bad("touch"))?,
            password: password.ok_or(Bad("password"))?,
        })
    }

    /// The payload of this item. The oldest destinations go when it would be too long: they are
    /// asked for again.
    #[must_use]
    pub fn payload(&self) -> Secret {
        let mut head = format!("{VERSION}\nuser={}\n", self.user);
        if let Some(d) = &self.domain {
            head.extend(["domain=", d, "\n"]);
        }
        let tail = format!("touch={}\npassword=", u8::from(self.touch));
        let mut room = MAX.saturating_sub(head.len() + tail.len() + self.password.bytes().len());
        let mut first = self.to.len();
        while let Some(t) = first.checked_sub(1).and_then(|i| self.to.get(i)) {
            let Some(left) = room.checked_sub("for=\n".len() + t.len()) else {
                break;
            };
            room = left;
            first -= 1;
        }
        for t in self.to.iter().skip(first) {
            head.extend(["for=", t, "\n"]);
        }
        head += &tail;
        // The room is there from the start: a buffer that grows leaves a copy behind.
        let mut all = Vec::with_capacity(head.len() + self.password.bytes().len());
        all.extend_from_slice(head.as_bytes());
        all.extend_from_slice(self.password.bytes());
        Secret::new(all)
    }

    /// Whether the password may go to `destination` without a new yes of the person.
    #[must_use]
    pub fn is_for(&self, destination: &str) -> bool {
        self.to.iter().any(|t| t == destination)
    }

    /// The destinations of `old`, when it is the same person's login: a new password for it.
    pub fn keep(&mut self, old: &Self) {
        if (&old.user, &old.domain) == (&self.user, &self.domain) {
            self.to.clone_from(&old.to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login() -> Item {
        Item {
            user: "ink".into(),
            domain: Some("corp.example".into()),
            to: vec![
                ssh_to("PAM.example.net"),
                typed("ink@jump.example.net", "ssh ink@corp.example@10.0.0.11"),
            ],
            touch: true,
            password: Secret::new(b"p=a ss\xc3\xa9".to_vec()),
        }
    }

    #[test]
    fn payload_round_trip() {
        let mut i = login();
        assert_eq!(Item::parse(i.payload().bytes()), Ok(i.clone()));
        i.domain = None;
        i.touch = false;
        i.to.clear();
        assert_eq!(Item::parse(i.payload().bytes()), Ok(i));
    }

    /// The text that the app writes (`inkterm-core`, the test of `item_head`), byte for byte: the
    /// two crates share no code.
    #[test]
    fn reads_what_the_app_writes() {
        let head = "v1\nuser=ink\ndomain=corp.example\ntouch=1\npassword=";
        let item = Item::parse(format!("{head}p=w").as_bytes()).unwrap();
        assert_eq!((item.user.as_str(), item.touch), ("ink", true));
        assert_eq!(item.domain.as_deref(), Some("corp.example"));
        assert!(item.to.is_empty());
        assert_eq!(item.password.bytes(), b"p=w");
    }

    #[test]
    fn refuses_bad_payloads() {
        for (text, why) in [
            ("", "version"),
            ("v2\nuser=a", "version"),
            ("v1\nuser=a\ntouch=1", "password"),
            ("v1\nuser=a\ntouch=1\npassword=", "password"),
            ("v1\nuser=a\ntouch=1\npassword=x\nfor=ssh c", "password"),
            ("v1\nuser=a\npassword=x", "touch"),
            ("v1\nuser=-oProxyCommand\ntouch=1\npassword=x", "user"),
            ("v1\nuser=a\ndomain=b c\ntouch=1\npassword=x", "domain"),
            ("v1\nuser=a\nuser=c\ntouch=1\npassword=x", "user"),
            ("v1\nuser=a\nfor=ssh a b\ntouch=1\npassword=x", "for"),
            ("v1\nuser=a\nfor=typed a\ntouch=1\npassword=x", "for"),
            ("v1\nuser=a\nfor=scp a\ntouch=1\npassword=x", "for"),
            ("v1\nuser=a\nother=1\ntouch=1\npassword=x", "key"),
        ] {
            assert_eq!(Item::parse(text.as_bytes()), Err(Bad(why)), "{text:?}");
        }
    }

    #[test]
    fn a_password_goes_where_it_was_allowed() {
        let i = login();
        assert!(i.is_for(&ssh_to("pam.example.net")));
        assert!(i.is_for(&typed(
            "ink@jump.example.net",
            "ssh ink@corp.example@10.0.0.11"
        )));
        for to in [
            ssh_to("pam.example.net.evil"),
            ssh_to("10.0.0.11"),
            typed("ink@other.example", "ssh ink@corp.example@10.0.0.11"),
            typed("ink@jump.example.net", "ssh ink@corp.example@10.0.0.12"),
            typed(
                "ink@jump.example.net",
                "cat; ssh ink@corp.example@10.0.0.11",
            ),
        ] {
            assert!(!i.is_for(&to), "{to}");
        }
    }

    #[test]
    fn a_new_password_keeps_the_destinations_of_the_same_login() {
        let old = login();
        let mut new = Item {
            to: Vec::new(),
            ..login()
        };
        new.keep(&old);
        assert_eq!(new.to, old.to);
        let mut other = Item {
            domain: None,
            to: Vec::new(),
            ..login()
        };
        other.keep(&old);
        assert!(other.to.is_empty());
    }

    #[test]
    fn a_full_item_forgets_the_oldest() {
        let mut i = login();
        i.to = (0..5000)
            .map(|n| ssh_to(&format!("host-{n}.example")))
            .collect();
        let p = i.payload();
        assert!(p.bytes().len() <= MAX);
        let back = Item::parse(p.bytes()).unwrap();
        assert!(back.to.len() > 1000 && back.to.last() == i.to.last());
        assert_eq!(back.password, i.password);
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
                // `form`: only the app has name forms.
                _ => continue,
            };
            assert_eq!(got, yes == Some("yes"), "{line}");
        }
    }
}
