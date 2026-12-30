//! What a question of the local `ssh` wants from the person (FR-HOST-9). The text of a
//! keyboard-interactive question comes from the server: it only decides how the window looks.

use super::auto::NOT_THE_PASSWORD;
use super::connect::Hop;

/// Longest text shown.
const MAX: usize = 200;

/// What is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The login password.
    Password,
    /// Something that is not shown while it is typed: a PIN, a passphrase, a new password.
    Hidden,
    /// A code; it may be seen.
    Code,
}

/// A question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The hop that asks, when the question names it.
    pub hop: Option<usize>,
    /// What is asked for.
    pub kind: Kind,
    /// The question without the login in front of it, one line.
    pub text: String,
}

/// Reads `question`, as `ssh` over `hops` writes it.
#[must_use]
pub fn asked(hops: &[Hop], question: &str) -> Asked {
    let hop_of = |who: &str| {
        hops.iter().position(|h| {
            let user = h.user.as_deref().unwrap_or_default();
            who.strip_prefix(user)
                .and_then(|r| r.strip_prefix('@'))
                .is_some_and(|r| r.eq_ignore_ascii_case(&h.address))
        })
    };
    if let Some(who) = question.trim_end().strip_suffix("'s password:") {
        return Asked {
            hop: hop_of(who),
            kind: Kind::Password,
            text: "Password".to_owned(),
        };
    }
    let split = question.strip_prefix('(').and_then(|q| q.split_once(") "));
    let (hop, text) = match split {
        Some((who, text)) if who.contains('@') => (hop_of(who), text),
        _ => (None, question),
    };
    let line: Vec<&str> = text.split_whitespace().collect();
    let shown = line.join(" ");
    let shown = shown.chars().filter(|c| !c.is_control());
    let line: String = shown.take(MAX).collect();
    let low = line.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let kind = if has(&[
        "code",
        "otp",
        "one-time",
        "one time",
        "token",
        "authenticator",
    ]) {
        Kind::Code
    } else if split.is_some() && low.contains("password") && !has(&NOT_THE_PASSWORD) {
        Kind::Password
    } else if has(&["password", "passphrase", "pin"]) {
        Kind::Hidden
    } else {
        Kind::Code
    };
    Asked {
        hop,
        kind,
        text: line,
    }
}

/// The way with the server that asks: `✓ Jump server → ● PAM server → app-01`.
#[must_use]
pub fn strip(names: &[String], at: usize) -> String {
    let mark = |(i, n): (usize, &String)| match i.cmp(&at) {
        std::cmp::Ordering::Less => format!("\u{2713} {n}"),
        std::cmp::Ordering::Equal => format!("\u{25cf} {n}"),
        std::cmp::Ordering::Greater => n.clone(),
    };
    let all: Vec<String> = names.iter().enumerate().map(mark).collect();
    all.join(" \u{2192} ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hops() -> Vec<Hop> {
        [("ink", "jump.example"), ("ink@corp.example", "10.0.0.5")]
            .map(|(user, address)| Hop {
                name: String::new(),
                address: address.into(),
                port: 22,
                user: Some(user.into()),
                item: None,
            })
            .into()
    }

    #[test]
    fn what_a_question_wants() {
        use Kind::*;
        for (q, hop, kind, text) in [
            (
                "ink@jump.example's password: ",
                Some(0),
                Password,
                "Password",
            ),
            (
                "(ink@jump.example) Password: ",
                Some(0),
                Password,
                "Password:",
            ),
            (
                "(ink@corp.example@10.0.0.5) Verification code: ",
                Some(1),
                Code,
                "Verification code:",
            ),
            (
                "(ink@jump.example) One-time password: ",
                Some(0),
                Code,
                "One-time password:",
            ),
            (
                "(ink@jump.example) Enter OTP password: ",
                Some(0),
                Code,
                "Enter OTP password:",
            ),
            (
                "(ink@jump.example) New password: ",
                Some(0),
                Hidden,
                "New password:",
            ),
            ("(eve@x) Enter\n  PIN: ", None, Hidden, "Enter PIN:"),
            (
                "Enter passphrase for key '/k': ",
                None,
                Hidden,
                "Enter passphrase for key '/k':",
            ),
        ] {
            let a = asked(&hops(), q);
            assert_eq!((a.hop, a.kind, a.text.as_str()), (hop, kind, text), "{q}");
        }
        assert_eq!(asked(&[], &"x".repeat(9000)).text.len(), MAX);
        assert_eq!(asked(&[], "a\u{1b}[2J\u{7}b:").text, "a[2Jb:");
    }

    #[test]
    fn the_strip() {
        let names = ["Jump server", "PAM server", "app"].map(str::to_owned);
        assert_eq!(
            strip(&names, 1),
            "\u{2713} Jump server \u{2192} \u{25cf} PAM server \u{2192} app"
        );
    }
}
