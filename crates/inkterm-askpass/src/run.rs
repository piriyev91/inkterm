//! The program: one argument is a question of `ssh`, more are a command of the app.

use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

use crate::item::{Item, MAX};
use crate::keychain::{self, Error};
use crate::prompt::{Answer, decide};
use crate::secret::Secret;
use crate::ticket::{Connection, PATIENCE, Ticket, To, valid_id};
use crate::{parent, touch, tty};

/// The folder of the connection, set by the app for `ssh`.
pub const DIR: &str = "INKTERM_CONNECT_DIR";

const NO: u8 = 1;
const USAGE: u8 = 2;
const KEYCHAIN: u8 = 3;
const CANCELLED: u8 = 4;

/// Runs the program.
#[must_use]
pub fn main() -> ExitCode {
    no_core_dump();
    let args: Option<Vec<String>> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string().ok())
        .collect();
    let args = args.unwrap_or_default();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // `ssh` always passes exactly one argument, so no question can be read as a command.
    match args[..] {
        [question] => answer(question),
        ["set", id] => set(id),
        ["has", id] if valid_id(id) => done(keychain::read(id).map(drop)),
        ["delete", id] if valid_id(id) => done(keychain::delete(id)),
        ["touch", id, on @ ("on" | "off")] => set_touch(id, on == "on"),
        ["give", n] => give_typed(n),
        _ => ExitCode::from(USAGE),
    }
}

/// A crash must not leave a password on the disk.
fn no_core_dump() {
    let none = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: a valid `rlimit` that lives through the call.
    unsafe { libc::setrlimit(libc::RLIMIT_CORE, &raw const none) };
}

/// The folder of the connection this program was started for.
fn connection() -> Option<Connection> {
    Connection::open(Path::new(&std::env::var_os(DIR)?)).ok()
}

/// Answers `ssh` (FR-HOST-8). Without an answer `ssh` is ended, not left to send an empty one.
fn answer(question: &str) -> ExitCode {
    let connection = connection();
    if let Some(c) = &connection {
        c.passed_by(question);
    }
    let tickets = connection.as_ref().map(Connection::tickets);
    let logins: Vec<(&Ticket, (&str, &str))> = tickets
        .iter()
        .flatten()
        .filter_map(|t| match &t.to {
            To::Ssh { user, host } => Some((t, (user.as_str(), host.as_str()))),
            To::Typed { .. } => None,
        })
        .collect();
    let names: Vec<(&str, &str)> = logins.iter().map(|l| l.1).collect();
    let (mut echo, mut empty) = (false, false);
    let mut instead = None;
    match decide(question, &names) {
        Answer::Saved(i) => {
            if let (Some(c), Some((t, _)), true) = (&connection, logins.get(i), parent::is_ssh()) {
                match saved(c, t) {
                    Saved::Password(p) => return give(&p),
                    Saved::Cancelled => {
                        parent::end_ssh();
                        return ExitCode::from(CANCELLED);
                    }
                    Saved::None => instead = Some(t.n),
                }
            }
        }
        Answer::Person { echo: e, empty: m } => (echo, empty) = (e, m),
    }
    // The question about a host key is only on the terminal: it needs the whole text (D421).
    let shown = connection.filter(|_| !echo);
    if let Some(c) = &shown {
        c.asks(&tty::printable(question));
    }
    let typed = tty::ask(question, echo);
    if let Some(c) = &shown {
        c.answered();
    }
    match typed {
        Some(typed) if empty || !typed.bytes().is_empty() => {
            if let (Some(c), Some(n)) = (&shown, instead) {
                c.spend(n);
            }
            give(&typed)
        }
        _ => {
            parent::end_ssh();
            ExitCode::from(CANCELLED)
        }
    }
}

/// Gives the app the password for the command it typed: ticket `n` (D447).
fn give_typed(n: &str) -> ExitCode {
    let Some(c) = connection() else {
        return ExitCode::from(USAGE);
    };
    let all = c.tickets();
    let typed = |t: &&Ticket| matches!(t.to, To::Typed { .. }) && t.n.to_string() == n;
    let Some(t) = all.iter().find(typed) else {
        return ExitCode::from(NO);
    };
    match saved(&c, t) {
        Saved::Password(p) => give(&p),
        Saved::Cancelled => ExitCode::from(CANCELLED),
        Saved::None => ExitCode::from(NO),
    }
}

enum Saved {
    Password(Secret),
    /// The person said no to Touch ID.
    Cancelled,
    /// Nothing may be sent by itself; the person is asked.
    None,
}

fn saved(c: &Connection, t: &Ticket) -> Saved {
    c.passed_before(t.n);
    if !c.wait_clear(&t.item, PATIENCE) {
        return Saved::None;
    }
    let Ok(item) = keychain::read(&t.item) else {
        return Saved::None;
    };
    // The ticket comes from a file; the item has the last word on where the password may go, and
    // the person on what is new in it (D445).
    let to = t.to.destination();
    let known = item.is_for(&to);
    if (item.touch || !known) && !touch::confirmed(&reason(&t.to, known)) {
        return Saved::Cancelled;
    }
    if !c.claim(t, PATIENCE) {
        return Saved::None;
    }
    // Read again: the person may have saved a new password while Touch ID was open or another
    // connection had its answer open. The open mark keeps the other connections off the item.
    let Ok(mut item) = keychain::read(&t.item) else {
        c.take_back(t.n);
        return Saved::None;
    };
    if !item.is_for(&to) {
        item.to.push(to);
        // Writing replaces the item, so a failure would lose the password: once more then.
        if keychain::write(&t.item, &item).is_err() {
            let _ = keychain::write(&t.item, &item);
        }
    }
    Saved::Password(item.password.clone())
}

/// What macOS writes behind "inkterm-askpass is trying to".
fn reason(to: &To, known: bool) -> String {
    let first = if known { "" } else { " for the first time" };
    match to {
        To::Ssh { user, host } => format!("log in to {host} as {user}{first}"),
        To::Typed { route, command } => {
            format!(
                "give your saved password to \u{201c}{command}\u{201d}, typed behind {route}{first}"
            )
        }
    }
}

fn give(answer: &Secret) -> ExitCode {
    let mut line = answer.bytes().to_vec();
    line.push(b'\n');
    let line = Secret::new(line);
    // Straight to the descriptor: `Stdout` would keep a copy in its buffer.
    let mut out = std::mem::ManuallyDrop::new(stdout_file());
    match out.write_all(line.bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(NO),
    }
}

fn stdout_file() -> std::fs::File {
    use std::os::fd::FromRawFd;
    // SAFETY: descriptor 1 is open for the whole run; the caller never closes this handle.
    unsafe { std::fs::File::from_raw_fd(libc::STDOUT_FILENO) }
}

/// Saves the payload on the standard input.
fn set(id: &str) -> ExitCode {
    let mut buf = Vec::with_capacity(MAX + 1);
    let read = std::io::stdin().take(MAX as u64 + 1).read_to_end(&mut buf);
    let payload = Secret::new(buf);
    match (valid_id(id) && read.is_ok(), Item::parse(payload.bytes())) {
        (true, Ok(mut item)) => {
            if let Ok(old) = keychain::read(id) {
                item.keep(&old);
            }
            done(keychain::write(id, &item))
        }
        _ => ExitCode::from(USAGE),
    }
}

/// Changes when the person is asked, without the password being typed again. To be asked less
/// often needs a yes itself.
fn set_touch(id: &str, on: bool) -> ExitCode {
    if !valid_id(id) {
        return ExitCode::from(USAGE);
    }
    let mut item = match keychain::read(id) {
        Ok(i) => i,
        Err(e) => return done(Err(e)),
    };
    if item.touch == on {
        return ExitCode::SUCCESS;
    }
    if !on
        && !touch::confirmed(&format!(
            "use the saved password of {} without asking",
            item.user
        ))
    {
        return ExitCode::from(CANCELLED);
    }
    item.touch = on;
    done(keychain::write(id, &item))
}

/// The exit code; an error names the system's status and nothing else.
fn done(r: Result<(), Error>) -> ExitCode {
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(Error::Missing) => ExitCode::from(NO),
        Err(e) => {
            eprintln!("inkterm-askpass: keychain: {e:?}");
            ExitCode::from(KEYCHAIN)
        }
    }
}
