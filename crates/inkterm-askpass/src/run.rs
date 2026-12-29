//! The program: one argument is a question of `ssh`, more are a command of the app.

use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

use crate::item::{Item, MAX, valid_host};
use crate::keychain::{self, Error};
use crate::prompt::{Answer, decide};
use crate::secret::Secret;
use crate::ticket::{Connection, PATIENCE, Ticket, valid_id};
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
        ["allow", id, host] if valid_host(host) => change(id, |i| {
            if !i.is_for(&i.user, host) {
                i.also.push(host.to_owned());
            }
        }),
        ["touch", id, on @ ("on" | "off")] => change(id, |i| i.touch = on == "on"),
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

/// Answers `ssh` (FR-HOST-7). Without an answer `ssh` is ended, not left to send an empty one.
fn answer(question: &str) -> ExitCode {
    let connection = std::env::var_os(DIR).and_then(|d| Connection::open(Path::new(&d)).ok());
    let tickets = connection.as_ref().map(Connection::tickets);
    let logins: Vec<(&str, &str)> = tickets
        .iter()
        .flatten()
        .map(|t| (t.user.as_str(), t.host.as_str()))
        .collect();
    let (mut echo, mut empty) = (false, false);
    match decide(question, &logins) {
        Answer::Saved(i) => {
            if let (Some(c), Some(t)) = (&connection, tickets.iter().flatten().nth(i)) {
                match saved(c, t) {
                    Saved::Password(p) => return give(&p),
                    Saved::Cancelled => {
                        parent::end_ssh();
                        return ExitCode::from(CANCELLED);
                    }
                    Saved::None => {}
                }
            }
        }
        Answer::Person { echo: e, empty: m } => (echo, empty) = (e, m),
    }
    match tty::ask(question, echo) {
        Some(typed) if empty || !typed.bytes().is_empty() => give(&typed),
        _ => {
            parent::end_ssh();
            ExitCode::from(CANCELLED)
        }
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
    if !parent::is_ssh() {
        return Saved::None;
    }
    c.passed_before(t.n);
    if !c.wait_clear(&t.item, PATIENCE) {
        return Saved::None;
    }
    // The ticket comes from a file; the item has the last word on whom the password is for.
    let Ok(item) = keychain::read(&t.item) else {
        return Saved::None;
    };
    if !item.is_for(&t.user, &t.host) {
        return Saved::None;
    }
    if item.touch && !touch::confirmed(&format!("log in to {} as {}", t.host, t.user)) {
        return Saved::Cancelled;
    }
    if !c.claim(t, PATIENCE) {
        return Saved::None;
    }
    Saved::Password(item.password.clone())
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
        (true, Ok(item)) => done(keychain::write(id, &item)),
        _ => ExitCode::from(USAGE),
    }
}

/// Changes an item without its password being typed again; the person confirms it.
fn change(id: &str, f: impl FnOnce(&mut Item)) -> ExitCode {
    if !valid_id(id) {
        return ExitCode::from(USAGE);
    }
    let mut item = match keychain::read(id) {
        Ok(i) => i,
        Err(e) => return done(Err(e)),
    };
    let before = item.clone();
    f(&mut item);
    if item == before {
        return ExitCode::SUCCESS;
    }
    if before.touch && !touch::confirmed(&format!("change the saved login for {}", item.host)) {
        return ExitCode::from(CANCELLED);
    }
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
