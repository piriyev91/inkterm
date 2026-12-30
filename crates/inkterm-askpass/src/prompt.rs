//! What to do with a question of `ssh` (FR-HOST-8).
//!
//! `ssh` writes `USER@HOST` itself; the rest of a keyboard-interactive question comes from the
//! server and is not trusted.

/// Who answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The saved password of the ticket at this index.
    Saved(usize),
    /// The person, on the pane's terminal.
    Person {
        /// The typed text may be seen: only the host key question.
        echo: bool,
        /// Enter alone is an answer, as for a code that is sent to a phone. For a password it
        /// would be a failed login.
        empty: bool,
    },
}

/// Words that make a question more than a request for the login password.
const NOT_THE_PASSWORD: [&str; 16] = [
    "code",
    "token",
    "otp",
    "one-time",
    "one time",
    "verification",
    "authenticator",
    "pin",
    "new",
    "old",
    "current",
    "change",
    "expire",
    "confirm",
    "retype",
    "again",
];

/// Who answers `question`, given the logins (`user`, `host`) that still have a ticket.
#[must_use]
pub fn decide(question: &str, tickets: &[(&str, &str)]) -> Answer {
    for (i, (user, host)) in tickets.iter().enumerate() {
        if asks_password(question, user, host) {
            return Answer::Saved(i);
        }
    }
    Answer::Person {
        echo: (question.starts_with("The authenticity of host '") && question.contains("(yes/no"))
            || question.starts_with("Please type 'yes', 'no' or the fingerprint"),
        empty: question.starts_with('(') && !question.to_ascii_lowercase().contains("password"),
    }
}

/// Whether `question` shows that `ssh` is past the login of `user` at `host`: it is about another
/// login or about the key of a further server. `ssh` logs in on the way one server after the other.
#[must_use]
pub fn is_past(question: &str, user: &str, host: &str) -> bool {
    // With a saved password `ssh` uses no key, so a key's question is not of that login.
    if matches!(decide(question, &[]), Answer::Person { echo: true, .. })
        || question.starts_with("Enter passphrase for key '")
    {
        return true;
    }
    let named = question.strip_prefix('(').unwrap_or(question);
    let by_ssh = named.len() < question.len() || question.ends_with("'s password: ");
    by_ssh
        && !after_login(named, user, host)
            .is_some_and(|r| r.starts_with(") ") || r.starts_with("'s password: "))
}

/// Whether `question` is `ssh`'s request for the password of `user` at `host`, and nothing else.
#[must_use]
pub fn asks_password(question: &str, user: &str, host: &str) -> bool {
    // `USER@HOST's password: ` (password authentication): all of it is written by `ssh`.
    if after_login(question, user, host).is_some_and(|r| r == "'s password: ") {
        return true;
    }
    // `(USER@HOST) TEXT` (keyboard-interactive): `TEXT` is the server's.
    let Some(text) = question
        .strip_prefix('(')
        .and_then(|q| after_login(q, user, host))
        .and_then(|r| r.strip_prefix(") "))
    else {
        return false;
    };
    let text = text.to_ascii_lowercase();
    text.contains("password") && !NOT_THE_PASSWORD.iter().any(|w| text.contains(w))
}

/// What follows `user@host` at the start of `s`; the host without regard to case.
fn after_login<'a>(s: &'a str, user: &str, host: &str) -> Option<&'a str> {
    let s = s.strip_prefix(user)?.strip_prefix('@')?;
    let (h, rest) = s.split_at_checked(host.len())?;
    h.eq_ignore_ascii_case(host).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAM: (&str, &str) = ("ink@root@10.0.0.11", "pam.example");

    /// The person is asked and the text stays hidden.
    fn hidden(a: Answer) -> bool {
        matches!(a, Answer::Person { echo: false, .. })
    }

    #[test]
    fn the_password_questions_of_ssh() {
        for q in [
            "ink@root@10.0.0.11@pam.example's password: ",
            "ink@root@10.0.0.11@PAM.example's password: ",
            "(ink@root@10.0.0.11@pam.example) Password: ",
            "(ink@root@10.0.0.11@pam.example) Password:",
            "(ink@root@10.0.0.11@pam.example) Vault Password: ",
        ] {
            assert_eq!(decide(q, &[PAM]), Answer::Saved(0), "{q}");
        }
    }

    #[test]
    fn everything_else_goes_to_the_person() {
        for q in [
            // Another login, or only a part of ours.
            "ink@root@10.0.0.11@pam.example.evil's password: ",
            "ink@root@10.0.0.12@pam.example's password: ",
            "eve@pam.example's password: ",
            "root@10.0.0.11's password: ",
            // The server prints our name inside its own text.
            "(eve@bad.example) ink@root@10.0.0.11@pam.example's password: ",
            "(eve@bad.example) (ink@root@10.0.0.11@pam.example) Password: ",
            // More than the password.
            "(ink@root@10.0.0.11@pam.example) Verification code: ",
            "(ink@root@10.0.0.11@pam.example) Password or token: ",
            "(ink@root@10.0.0.11@pam.example) One-time password: ",
            "(ink@root@10.0.0.11@pam.example) New password: ",
            "(ink@root@10.0.0.11@pam.example) Current password: ",
            "(ink@root@10.0.0.11@pam.example) Your password has expired. Password: ",
            "(ink@root@10.0.0.11@pam.example) Enter PASSCODE: ",
            "(ink@root@10.0.0.11@pam.example) Reason: ",
            "Enter ink@root@10.0.0.11@pam.example's new password: ",
            "Enter passphrase for key '/k': ",
            "",
        ] {
            assert!(hidden(decide(q, &[PAM])), "{q}");
        }
        assert!(hidden(decide(
            "ink@root@10.0.0.11@pam.example's password: ",
            &[]
        )));
    }

    #[test]
    fn a_host_key_is_never_accepted_for_the_person() {
        let q = "The authenticity of host 'pam.example (10.0.0.1)' can't be established.\n\
                 Are you sure you want to continue connecting (yes/no/[fingerprint])? ";
        assert!(matches!(
            decide(q, &[PAM]),
            Answer::Person {
                echo: true,
                empty: false
            }
        ));
        // Only `ssh` itself starts a question this way; a server's text stays hidden.
        assert!(hidden(decide(
            "(a@b) The authenticity of host '(yes/no",
            &[PAM]
        )));
    }

    #[test]
    fn enter_alone_answers_a_code_but_never_a_password() {
        let empty = |q| matches!(decide(q, &[]), Answer::Person { empty: true, .. });
        assert!(empty(
            "(ink@pam.example) Press Enter for a push, or type a code: "
        ));
        assert!(!empty("(ink@pam.example) Vault Password: "));
        assert!(!empty("ink@pam.example's password: "));
    }

    #[test]
    fn a_question_of_the_next_server() {
        let past = |q| is_past(q, "ink", "jump.example");
        for q in [
            "ink@10.0.0.5's password: ",
            "(ink@10.0.0.5) Verification code: ",
            "The authenticity of host '10.0.0.5 (10.0.0.5)' can't be established.\n(yes/no)? ",
            "Enter passphrase for key '/k': ",
        ] {
            assert!(past(q), "{q}");
        }
        for q in [
            "ink@jump.example's password: ",
            "(ink@JUMP.example) Verification code: ",
            "(ink@jump.example) eve@other's password: ",
            "(ink@jump.example) Enter passphrase for key '/k': ",
        ] {
            assert!(!past(q), "{q}");
        }
    }

    #[test]
    fn each_hop_has_its_own_ticket() {
        let hops = [("ink", "jump.example"), ("ink", "10.0.0.11")];
        assert_eq!(
            decide("ink@10.0.0.11's password: ", &hops),
            Answer::Saved(1)
        );
        assert_eq!(
            decide("ink@jump.example's password: ", &hops),
            Answer::Saved(0)
        );
    }
}
