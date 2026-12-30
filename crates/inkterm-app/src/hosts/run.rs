//! A connection until its host is reached (FR-HOST-7, FR-HOST-9): follows the marks in its folder
//! and the pane's screen, and says what to type, what to ask the person and what to tell them. The
//! pane and the helper belong to `win/host_auto.rs`.

use std::cell::Cell;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use inkterm_core::hosts::ask::{Kind, asked, strip};
use inkterm_core::hosts::auto::{Auto, Screen, Why};
use inkterm_core::hosts::connect::{Hop, Typed};
use inkterm_term::Snapshot;

use super::Way;
use super::folder::Question;
use super::helper::Secret;

/// How often a connection is looked at.
pub(crate) const LOOK: Duration = Duration::from_millis(100);

/// What the window asks the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ask {
    /// Tells it from an earlier question.
    pub(crate) id: u64,
    /// The host that is connected.
    pub(crate) host: String,
    /// The way with the server that asks.
    pub(crate) strip: String,
    /// The question, for the person.
    pub(crate) text: String,
    pub(crate) kind: Kind,
    /// The item and the name of the login a typed password can be saved in.
    pub(crate) item: Option<String>,
    from: From,
}

/// Where a question stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum From {
    /// The local `ssh` asks, for the server at this place if the question names one.
    Ssh(Question, Option<usize>),
    /// A typed command asks for the password.
    Typed,
    /// A typed command asks for something else, on this line.
    Line(Screen),
}

/// A password of the person that a server has yet to accept.
#[derive(Debug)]
struct Kept {
    /// The place of the answer: the number of its ticket.
    n: usize,
    item: String,
    password: Secret,
}

/// A connection on its way.
#[derive(Debug)]
pub(crate) struct Run {
    pub(crate) nonce: String,
    pub(crate) auto: Auto,
    hops: Vec<Hop>,
    names: Vec<String>,
    typed_steps: usize,
    began: Instant,
    /// When to look next.
    pub(crate) next: Instant,
    /// The person typed since the last look.
    pub(crate) person: Cell<bool>,
    /// The helper gets the saved password for these typed commands. An entry stays until the helper
    /// has answered: its mark has to go when the password is not used.
    pub(crate) given: Vec<(usize, Receiver<Option<Secret>>)>,
    /// The open question.
    pub(crate) ask: Option<Ask>,
    /// The question that was answered or closed: it is not asked again.
    done: Option<From>,
    /// Passwords of the person, to be saved once they were accepted.
    keep: Vec<Kept>,
}

/// The next number of a question, a form or an order to the helper.
pub(crate) fn number() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Why the person is asked although a password can be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    /// There is none, or it was not given out.
    NotSaved,
    /// It is on hold.
    Held,
    /// The server has just refused it.
    Refused,
}

impl Reason {
    fn text(self) -> &'static str {
        match self {
            Self::NotSaved => "No saved password was used.",
            Self::Held => "The saved password was refused.",
            Self::Refused => "The server refused the password.",
        }
    }
}

impl Run {
    pub(crate) fn new(nonce: String, way: Way, now: Instant) -> Self {
        Self {
            nonce,
            typed_steps: way.typed.len(),
            auto: Auto::new(way.typed, Duration::ZERO),
            hops: way.hops,
            names: way.names,
            began: now,
            next: now + LOOK,
            person: Cell::new(false),
            given: Vec::new(),
            ask: None,
            done: None,
            keep: Vec::new(),
        }
    }

    /// The time for [`Auto`].
    pub(crate) fn time(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.began)
    }

    /// The number of the ticket of the typed command `n`.
    pub(crate) fn ticket(&self, n: usize) -> usize {
        self.hops.len() + n + 1
    }

    /// The question of `ssh` now is `raw`; `why`: the reason for an item.
    pub(crate) fn ssh_asks(&mut self, raw: Option<Question>, why: impl Fn(&str) -> Reason) {
        let Some(raw) = raw else {
            self.ask = None;
            self.done = None;
            return;
        };
        let is = |f: &From| matches!(f, From::Ssh(q, _) if *q == raw);
        if self.ask.as_ref().is_some_and(|a| is(&a.from)) || self.done.as_ref().is_some_and(is) {
            return;
        }
        let a = asked(&self.hops, &raw.text);
        if a.kind == Kind::Password {
            // Asked once more: what was typed before was refused.
            match a.hop {
                Some(i) => self.forget(i + 1),
                None => self.keep.clear(),
            }
        }
        let hop = a.hop.and_then(|i| self.hops.get(i));
        let item = hop
            .filter(|_| a.kind == Kind::Password)
            .and_then(|h| h.item.clone());
        let at = hop.map_or_else(
            || "The way".to_owned(),
            |h| format!("{} ({})", h.name, h.address),
        );
        let text = match (&item, a.kind) {
            (Some(i), _) => {
                let why = why(i);
                format!("{at} asks for the password. {}", why.text())
            }
            (None, Kind::Password) => format!("{at} asks for the password."),
            _ => format!("{at} asks: {}", a.text),
        };
        self.ask = Some(Ask {
            id: number(),
            host: self.names.last().cloned().unwrap_or_default(),
            strip: strip(&self.names, a.hop.unwrap_or(0)),
            text,
            kind: a.kind,
            item,
            from: From::Ssh(raw, a.hop),
        });
    }

    /// The place in the strip of the server behind the typed command `n`.
    fn place(&self, n: usize) -> usize {
        (self.names.len() + n).saturating_sub(self.typed_steps)
    }

    /// The typed command `n` needs a password of the person.
    pub(crate) fn typed_asks(&mut self, n: usize, why: Reason) {
        let Some(step) = self.auto.step() else { return };
        let at = self.place(n);
        self.ask = Some(Ask {
            id: number(),
            host: self.names.last().cloned().unwrap_or_default(),
            strip: strip(&self.names, at),
            text: format!("{} asks for the password. {}", step.to, why.text()),
            kind: Kind::Password,
            item: step.item.clone(),
            from: From::Typed,
        });
    }

    /// Follows the other questions of a typed command: a code, a reason (FR-HOST-9). `seen` is the
    /// screen of the last look.
    pub(crate) fn line_asks(&mut self, at: Duration, seen: &Screen) {
        let open = |f: &From| matches!(f, From::Line(s) if s.line == seen.line);
        let (Some(text), Some(step)) = (self.auto.asks_else(at), self.auto.step()) else {
            // Also while the answer is typed in the pane: the window goes.
            self.ask = None;
            return;
        };
        let done = From::Line(seen.clone());
        if self.done.as_ref() == Some(&done) {
            return;
        }
        if let Some(a) = self.ask.as_mut().filter(|a| open(&a.from)) {
            a.from = done;
            return;
        }
        let a = asked(&[], text);
        self.ask = Some(Ask {
            id: number(),
            host: self.names.last().cloned().unwrap_or_default(),
            strip: strip(&self.names, self.place(self.auto.at())),
            // As it stands there: the person sees who asks.
            text: format!("{} asks: {}", step.to, asked_line(text)),
            kind: a.kind,
            item: None,
            from: done,
        });
    }

    /// The person closed or answered the question. Returns it.
    pub(crate) fn take_ask(&mut self) -> Option<Ask> {
        let ask = self.ask.take()?;
        self.done = Some(ask.from.clone());
        Some(ask)
    }

    /// Whether `ask` still stands, so that its answer may be written now. `now`: the question of the
    /// local `ssh`; `seen`: the screen.
    pub(crate) fn stands(
        &mut self,
        ask: &Ask,
        at: Duration,
        now: Option<&Question>,
        seen: Option<&Screen>,
    ) -> bool {
        match (&ask.from, seen) {
            (From::Ssh(q, _), _) => now == Some(q),
            (From::Typed, Some(seen)) => self.auto.may_answer(at, seen, false),
            (From::Line(s), Some(seen)) => {
                s.line == seen.line && !seen.full && self.auto.asks_else(at).is_some()
            }
            (_, None) => false,
        }
    }

    /// Keeps the answer to `ask`, to be saved when the server has accepted it.
    pub(crate) fn keep(&mut self, ask: Ask, password: Secret) {
        let n = match ask.from {
            From::Ssh(_, Some(i)) => i + 1,
            From::Typed => self.ticket(self.auto.at()),
            _ => return,
        };
        self.forget(n);
        if let Some(item) = ask.item {
            self.keep.push(Kept { n, item, password });
        }
    }

    /// The answer at place `n` was refused.
    pub(crate) fn forget(&mut self, n: usize) {
        self.keep.retain(|k| k.n != n);
    }

    /// The answers up to place `n` were accepted: what to save, one password for each item.
    pub(crate) fn accepted(&mut self, n: usize) -> Vec<(String, Secret)> {
        let (yes, no) = std::mem::take(&mut self.keep)
            .into_iter()
            .partition(|k| k.n <= n);
        self.keep = no;
        let mut out: Vec<(String, Secret)> = Vec::new();
        for k in yes {
            out.retain(|(i, _)| *i != k.item);
            out.push((k.item, k.password));
        }
        out
    }

    /// The number of logins of the local `ssh`.
    pub(crate) fn logins(&self) -> usize {
        self.hops.len()
    }
}

/// A line of a server for the window.
fn asked_line(text: &str) -> String {
    let shown = text.chars().filter(|c| !c.is_control());
    shown.take(200).collect::<String>().trim().to_owned()
}

/// What to tell the person when nothing more is typed; `None`: they know.
pub(crate) fn stop_text(why: Why, step: &Typed) -> Option<String> {
    let (on, to) = (&step.on, &step.to);
    Some(match why {
        Why::Person => return None,
        Why::NoPrompt => format!(
            "No prompt was found on {on}. Go on by hand: {}",
            step.command
        ),
        Why::NoQuestion => format!("{to} did not ask for a password. Go on by hand"),
        Why::Failed => format!("The command did not lead to {to}. Go on by hand"),
        Why::Refused => format!("{to} refused the password"),
        Why::NoAnswer => format!("{to} did not answer. Go on by hand"),
    })
}

/// Bytes that the app sends by itself: reports about the focus and the mouse.
pub(crate) fn is_report(bytes: &[u8]) -> bool {
    [&b"\x1b[I"[..], b"\x1b[O", b"\x1b[M", b"\x1b[<"]
        .iter()
        .any(|p| bytes.starts_with(p))
}

/// The pane's screen for [`Auto`]: wrapped rows joined, the cursor's line up to the cursor. `None`
/// while the person has scrolled back: nobody knows what is below.
pub(crate) fn screen(s: &Snapshot) -> Option<Screen> {
    let mut out = Screen {
        full: s.modes.alt_screen,
        ..Screen::default()
    };
    let row = s.cursor.row.filter(|_| s.display_offset == 0)?;
    let wraps = |r: usize| {
        r.checked_mul(s.cols)
            .and_then(|i| s.cells.get(i + s.cols.checked_sub(1)?))
            .is_some_and(|c| c.flags.contains(inkterm_term::CellFlags::WRAPLINE))
    };
    let mut line = String::new();
    for r in 0..=row {
        let text = s.row_text(r);
        if r == row {
            let cut: String = text.chars().take(s.cursor.col).collect();
            line.push_str(&cut);
            // The blanks up to the cursor belong to a prompt.
            let blanks = s.cursor.col.saturating_sub(cut.chars().count());
            line.extend(std::iter::repeat_n(' ', blanks));
        } else if wraps(r) {
            line.push_str(&text);
        } else {
            line.push_str(&text);
            out.above.push(std::mem::take(&mut line));
        }
    }
    out.line = line;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way() -> Way {
        let hop = |name: &str, address: &str| Hop {
            name: name.into(),
            address: address.into(),
            port: 22,
            user: Some("ink".into()),
            item: Some("login-main".into()),
        };
        Way {
            hops: vec![hop("Jump server", "jump.example")],
            typed: vec![Typed {
                on: "PAM server".into(),
                to: "app-01".into(),
                route: "ink@jump.example".into(),
                command: "ssh ink@10.0.0.11".into(),
                server: "10.0.0.11".into(),
                item: Some("login-main".into()),
                prompt: None,
                password: None,
            }],
            names: ["Jump server", "PAM server", "app-01"]
                .map(str::to_owned)
                .into(),
        }
    }

    fn question(text: &str, made: u64) -> Question {
        Question::at(text, made)
    }

    #[test]
    fn the_questions_of_ssh() {
        let mut r = Run::new("n".into(), way(), Instant::now());
        let none = |_: &str| Reason::NotSaved;
        let code = question("(ink@jump.example) Verification code: ", 1);
        r.ssh_asks(Some(code.clone()), none);
        let a = r.ask.clone().unwrap();
        assert_eq!((a.kind, a.item.as_ref()), (Kind::Code, None));
        assert!(
            a.text
                .contains("Jump server (jump.example) asks: Verification code:")
        );
        assert!(a.strip.starts_with("\u{25cf} Jump server"), "{}", a.strip);
        // The same one stays, an answered one does not come back.
        r.ssh_asks(Some(code.clone()), none);
        assert_eq!(r.ask.as_ref().unwrap().id, a.id);
        assert!(r.take_ask().is_some());
        r.ssh_asks(Some(code), none);
        assert_eq!(r.ask, None);
        // Asked again with the same words: a second try.
        r.ssh_asks(
            Some(question("(ink@jump.example) Verification code: ", 2)),
            none,
        );
        assert!(r.ask.is_some());
        r.ssh_asks(Some(question("ink@jump.example's password: ", 3)), |i| {
            assert_eq!(i, "login-main");
            Reason::Held
        });
        let a = r.ask.clone().unwrap();
        assert_eq!(a.item.as_deref(), Some("login-main"));
        assert!(a.text.contains("password was refused"), "{}", a.text);
    }

    #[test]
    fn the_question_behind_a_typed_command() {
        let mut r = Run::new("n".into(), way(), Instant::now());
        assert_eq!(r.ticket(0), 2);
        r.typed_asks(0, Reason::Refused);
        let a = r.ask.unwrap();
        assert!(a.strip.ends_with("\u{25cf} app-01"), "{}", a.strip);
        let step = &way().typed[0];
        assert!(
            stop_text(Why::NoPrompt, step)
                .unwrap()
                .contains(&step.command)
        );
        assert_eq!(stop_text(Why::Person, step), None);
    }

    /// Only what a server has accepted is saved, each password for its own login.
    #[test]
    fn what_is_kept() {
        let mut way = way();
        way.hops.push(Hop {
            name: "PAM server".into(),
            address: "10.0.0.5".into(),
            port: 22,
            user: Some("eve".into()),
            item: Some("login-eve".into()),
        });
        let mut r = Run::new("n".into(), way, Instant::now());
        let answer = |r: &mut Run, q: &str, made, password: &str| {
            r.ssh_asks(Some(question(q, made)), |_| Reason::NotSaved);
            let a = r.take_ask().unwrap();
            r.keep(a, Secret::new("", password));
        };
        let jump = "ink@jump.example's password: ";
        answer(&mut r, jump, 1, "wrong");
        answer(&mut r, "eve@10.0.0.5's password: ", 2, "second");
        // The first server asks again, and the person answers in the pane.
        r.ssh_asks(Some(question(jump, 3)), |_| Reason::NotSaved);
        let saved = r.accepted(r.logins());
        assert_eq!(saved.len(), 1);
        assert_eq!(
            (saved[0].0.as_str(), saved[0].1.bytes()),
            ("login-eve", &b"second"[..])
        );
        answer(&mut r, jump, 4, "right");
        answer(&mut r, "eve@10.0.0.5's password: ", 5, "second");
        assert_eq!(r.accepted(r.logins()).len(), 2);
        assert!(r.accepted(r.logins()).is_empty());
    }

    #[test]
    fn reports_are_not_typing() {
        assert!(is_report(b"\x1b[I") && is_report(b"\x1b[<0;1;1M"));
        assert!(!is_report(b"\x1b[A") && !is_report(b"a"));
    }
}
