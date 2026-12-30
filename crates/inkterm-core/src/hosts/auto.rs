//! The typed part of a way (FR-HOST-7): when to type the command, when its question for the
//! password is on the screen, and whether the server took the answer. Pure: the caller gives the
//! screen, the time and whether the person typed, and does what it is told.
//!
//! Everything on the screen comes from servers and is not trusted. When something is unsure
//! nothing is typed (D448).

use std::time::Duration;

use super::connect::Typed;

/// The shell's line has to stand still this long.
const STILL: Duration = Duration::from_millis(400);
/// The same for a question.
const STILL_QUESTION: Duration = Duration::from_millis(150);
/// A prompt that may be a passing one: behind the command, behind the password. The same for a
/// question that is none for the password.
const STILL_LONG: Duration = Duration::from_millis(1000);
/// Longest wait for the shell's prompt, from the last change.
const PROMPT_WAIT: Duration = Duration::from_secs(30);
/// Longest wait for the question.
const QUESTION_WAIT: Duration = Duration::from_secs(60);
/// Other output for this long after the password: the server took it.
const TAKEN: Duration = Duration::from_secs(10);
/// Longest wait for an answer to the password.
const ANSWER_WAIT: Duration = Duration::from_secs(120);

/// Starts of a line that say no to a password.
const REFUSED: [&str; 8] = [
    "permission denied",
    "access denied",
    "authentication failed",
    "login incorrect",
    "connection closed",
    "connection reset",
    "received disconnect",
    "disconnected from",
];
/// Starts of a line that say that the command did not get there.
const FAILED: [&str; 3] = [
    "ssh: ",
    "host key verification failed",
    "kex_exchange_identification",
];
/// Words that make a question more than a request for the login password; the list of the helper
/// (`prompt.rs` of `inkterm-askpass`).
pub(super) const NOT_THE_PASSWORD: [&str; 16] = [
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

/// The screen of the pane; rows that belong to one line are joined.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Screen {
    /// The lines above the cursor's, top to bottom.
    pub above: Vec<String>,
    /// The cursor's line up to the cursor.
    pub line: String,
    /// A full-screen program has the pane.
    pub full: bool,
}

/// Why nothing more is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The person typed.
    Person,
    /// No prompt was found.
    NoPrompt,
    /// No question was found.
    NoQuestion,
    /// The command did not lead to the server.
    Failed,
    /// The server refused the password and asks no more.
    Refused,
    /// The server did not answer the password.
    NoAnswer,
}

/// What the caller has to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    /// Type this and Enter.
    Type(String),
    /// Get the password for command `n`: the saved one, or for `false` the person's. When it is
    /// there, ask [`Auto::may_answer`].
    Password {
        /// The command's place.
        n: usize,
        /// The saved one may be used.
        saved: bool,
    },
    /// The password of command `n` was accepted, or none was needed.
    Accepted(usize),
    /// The password of command `n` was refused.
    Refused(usize),
    /// Nothing more is typed.
    Stop(Why),
    /// The end host is reached.
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// The local `ssh` logs in.
    Login,
    /// The shell's prompt.
    Prompt,
    /// The command is typed; `prompt` is the line it was typed on.
    Question {
        prompt: String,
    },
    /// The caller gets the password for this question.
    Answer {
        prompt: String,
        question: String,
    },
    /// The password went out. `question` is the last one on the way: a code may be asked for behind
    /// the password.
    Sent {
        prompt: String,
        question: String,
    },
    Over,
}

/// The typed part of one connection.
#[derive(Debug, Clone)]
pub struct Auto {
    steps: Vec<Typed>,
    at: usize,
    state: State,
    /// Since when the state is this one.
    since: Duration,
    /// The last screen and since when it stands still.
    seen: Screen,
    still: Duration,
    /// The saved password was used for this command.
    used: bool,
    /// The question on the cursor's line, also while its answer is typed behind it.
    open: Option<String>,
    /// The screen when the last answer went out.
    out_on: Screen,
    /// Since then the cursor's line was another one: there was an answer, even if the screen looks
    /// the same again, as in a small pane.
    moved: bool,
}

/// Whether `line` starts with one of `words`, without regard to case, or does so after the
/// `USER@HOST: ` that `ssh` writes before its last word.
fn starts(line: &str, words: &[&str]) -> bool {
    let line = line.trim_start().to_ascii_lowercase();
    let text = line
        .split_once(": ")
        .filter(|(who, _)| who.contains('@') && !who.contains(' '))
        .map_or(line.as_str(), |(_, text)| text);
    words
        .iter()
        .any(|w| line.starts_with(w) || text.starts_with(w))
}

/// Whether the person is asked something on this line.
fn is_question(line: &str) -> bool {
    let line = line.trim_end();
    line.ends_with([':', '?']) || line.contains("(yes/no")
}

fn is_prompt(line: &str, own: Option<&str>) -> bool {
    let line = line.trim_end();
    match own {
        Some(end) => !line.is_empty() && line.ends_with(end.trim_end()),
        None => line.ends_with(['$', '#', '>', '%', '\u{276f}']) && line.chars().count() < 200,
    }
}

/// Whether `line` asks for the login password on the server of `step`, and for nothing else.
fn asks_password(line: &str, step: &Typed) -> bool {
    let line = line.trim();
    if let Some(end) = &step.password {
        return !line.is_empty() && line.ends_with(end.trim());
    }
    let line = line.to_ascii_lowercase();
    // `USER@HOST's password:` or `(USER@HOST) TEXT`: the names are no part of the question, and
    // they have to name this server, not one whose name contains it.
    let text = match line.split_once(' ') {
        Some((who, text)) if who.contains('@') => {
            let who = who
                .strip_suffix("'s")
                .or_else(|| who.strip_prefix('(')?.strip_suffix(')'));
            let host = who.and_then(|w| w.rsplit_once('@')).map(|(_, h)| h);
            if !host.is_some_and(|h| h.eq_ignore_ascii_case(&step.server)) {
                return false;
            }
            text
        }
        _ => &line,
    };
    text.contains("password")
        && text.ends_with(':')
        && !NOT_THE_PASSWORD.iter().any(|w| text.contains(w))
}

/// Whether the lines above the question `asked` are the same `now` as `then`. A resize takes some away
/// at the top or brings them back, and may cut the first one; a refusal or an answered question among
/// those is new output.
fn same_lines(then: &[String], now: &[String], asked: &str) -> bool {
    let (long, short) = if now.len() < then.len() {
        (then, now)
    } else {
        (now, then)
    };
    let (more, rest) = long.split_at(long.len() - short.len());
    let cut = |a: &str, b: &str| {
        a == b || !a.is_empty() && !b.is_empty() && (a.ends_with(b) || b.ends_with(a))
    };
    let mut pairs = rest.iter().zip(short);
    if !pairs.next().is_none_or(|(a, b)| cut(a, b)) || !pairs.all(|(a, b)| a == b) {
        return false;
    }
    if now.len() < then.len() {
        return !now.is_empty();
    }
    !more
        .iter()
        .any(|l| l.contains(asked) || starts(l, &REFUSED))
}

/// The lines after the last one in `above` that contains `text`; `None` when none does.
fn after<'a>(above: &'a [String], text: &str) -> Option<&'a [String]> {
    let i = above.iter().rposition(|l| l.contains(text))?;
    above.get(i + 1..)
}

impl Auto {
    /// The typed part of a way, before the local `ssh` is logged in.
    #[must_use]
    pub fn new(steps: Vec<Typed>, now: Duration) -> Self {
        Self {
            steps,
            at: 0,
            state: State::Login,
            since: now,
            seen: Screen::default(),
            still: now,
            used: false,
            open: None,
            out_on: Screen::default(),
            moved: false,
        }
    }

    /// The command in work.
    #[must_use]
    pub fn step(&self) -> Option<&Typed> {
        self.steps.get(self.at)
    }

    /// The place of the command in work.
    #[must_use]
    pub fn at(&self) -> usize {
        self.at
    }

    /// Whether there is nothing more to do.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.state == State::Over
    }

    /// Whether the local `ssh` still logs in.
    #[must_use]
    pub fn in_login(&self) -> bool {
        self.state == State::Login
    }

    /// Whether a password is wanted now.
    #[must_use]
    pub fn wants_password(&self) -> bool {
        matches!(self.state, State::Answer { .. })
    }

    fn go(&mut self, state: State, now: Duration) {
        self.state = state;
        self.since = now;
    }

    fn stop(&mut self, why: Why, now: Duration) -> Do {
        self.go(State::Over, now);
        Do::Stop(why)
    }

    /// An answer goes out on `screen`, or a further question stands there.
    fn sent_on(&mut self, screen: &Screen) {
        self.out_on = screen.clone();
        self.moved = false;
    }

    /// The command led to its server.
    fn arrived(&mut self, now: Duration) -> Do {
        let n = self.at;
        self.at += 1;
        self.used = false;
        self.go(State::Prompt, now);
        Do::Accepted(n)
    }

    /// Looks at the pane. `logged_in`: the local `ssh` is through; `typed`: the person typed since
    /// the last look.
    pub fn look(
        &mut self,
        now: Duration,
        logged_in: bool,
        typed: bool,
        screen: &Screen,
    ) -> Option<Do> {
        let before = std::mem::replace(&mut self.seen, screen.clone());
        if before != *screen {
            self.still = now;
        }
        let line = screen.line.trim_end();
        let answered = self.open.take();
        self.open = if is_question(line) {
            Some(line.to_owned())
        } else {
            answered.clone().filter(|q| line.starts_with(q.as_str()))
        };
        let still = now.saturating_sub(self.still);
        let waited = now.saturating_sub(self.since);
        let state = self.state.clone();
        if state == State::Over {
            return None;
        }
        if state == State::Login {
            if logged_in {
                self.still = now;
                self.go(State::Prompt, now);
            }
            return None;
        }
        let Some(step) = self.steps.get(self.at).cloned() else {
            self.go(State::Over, now);
            return Some(Do::Done);
        };
        // An answer to a question is the person's part; anything else means they took over.
        if typed && matches!(state, State::Prompt | State::Question { .. }) {
            let line = before.line.trim_end();
            let asked = answered.is_some_and(|q| line.starts_with(&q));
            if !asked || is_prompt(line, step.prompt.as_deref()) {
                return Some(self.stop(Why::Person, now));
            }
        }
        match state {
            State::Prompt => {
                if still >= STILL && !screen.full && is_prompt(&screen.line, step.prompt.as_deref())
                {
                    let prompt = screen.line.trim_end().to_owned();
                    self.go(State::Question { prompt }, now);
                    return Some(Do::Type(step.command));
                }
                if still >= PROMPT_WAIT && waited >= PROMPT_WAIT {
                    return Some(self.stop(Why::NoPrompt, now));
                }
                None
            }
            State::Question { prompt } => {
                if typed {
                    self.since = now;
                }
                self.question(now, still, waited, &step, prompt, screen)
            }
            State::Answer { prompt, question } => {
                if typed {
                    self.sent_on(screen);
                    self.go(State::Sent { prompt, question }, now);
                } else if screen.line != question && still >= STILL_QUESTION {
                    self.go(State::Question { prompt }, now);
                }
                None
            }
            State::Sent { prompt, question } => {
                if typed {
                    self.since = now;
                }
                self.sent(now, still, waited, &step, (prompt, question), screen)
            }
            State::Login | State::Over => None,
        }
    }

    fn question(
        &mut self,
        now: Duration,
        still: Duration,
        waited: Duration,
        step: &Typed,
        prompt: String,
        screen: &Screen,
    ) -> Option<Do> {
        let line = screen.line.trim_end();
        let below = after(&screen.above, &step.command);
        // The command's own line may be gone (a cleared screen); then only a line that stands.
        let ours = below.is_some() || (line != prompt && still >= STILL_LONG);
        if ours && !screen.full && still >= STILL_QUESTION && asks_password(line, step) {
            let saved = !self.used && step.item.is_some();
            let question = screen.line.clone();
            self.go(State::Answer { prompt, question }, now);
            return Some(Do::Password { n: self.at, saved });
        }
        if still >= STILL_LONG && below.is_some() {
            let out = below.unwrap_or_default();
            let failed = |l: &String| starts(l, &FAILED) || starts(l, &REFUSED);
            if line == prompt || out.iter().any(failed) {
                return Some(self.stop(Why::Failed, now));
            }
            // Another prompt: the server asked for no password.
            if self.is_shell(line) {
                return Some(self.arrived(now));
            }
        }
        if waited >= QUESTION_WAIT && still >= STILL_LONG && !is_question(line) {
            return Some(self.stop(Why::NoQuestion, now));
        }
        None
    }

    fn sent(
        &mut self,
        now: Duration,
        still: Duration,
        waited: Duration,
        step: &Typed,
        (prompt, question): (String, String),
        screen: &Screen,
    ) -> Option<Do> {
        let line = screen.line.trim_end();
        let asked = question.trim_end();
        // Without a new line the server has not said anything yet. An earlier question with the same
        // words may stand above this one.
        self.moved |= !line.starts_with(asked);
        if !self.moved && same_lines(&self.out_on.above, &screen.above, asked) {
            let late = waited >= ANSWER_WAIT && asks_password(asked, step);
            return late.then(|| self.stop(Why::NoAnswer, now));
        }
        // A long text has pushed the question out, or the screen was cleared: what was above it is
        // gone as well.
        let out = after(&screen.above, asked).unwrap_or(&screen.above);
        let no = out.iter().any(|l| starts(l, &REFUSED)) || starts(line, &REFUSED);
        if !screen.full && still >= STILL_QUESTION && asks_password(line, step) {
            let question = screen.line.clone();
            self.go(State::Answer { prompt, question }, now);
            return Some(Do::Refused(self.at));
        }
        if no {
            if still < STILL_LONG {
                return None;
            }
            self.go(State::Over, now);
            return Some(Do::Refused(self.at));
        }
        // The prompt from before the command: nobody can say whose shell it is. Only a bare `$`
        // says nothing at all, and `ssh` never fails without a word.
        let same = line == prompt;
        if same && still >= STILL_LONG && prompt.chars().any(char::is_alphanumeric) {
            return Some(self.stop(Why::Failed, now));
        }
        let calm = if same { STILL_LONG } else { STILL };
        let shell = still >= calm && self.is_shell(line);
        // Another question: from here on only what follows it says something about the password.
        if !shell && !same && still >= STILL_QUESTION && is_question(line) {
            self.sent_on(screen);
            let question = line.to_owned();
            self.go(State::Sent { prompt, question }, now);
            return None;
        }
        let talk = !same && (out.iter().any(|l| !l.trim().is_empty()) || !line.is_empty());
        if shell || (waited >= TAKEN && talk && !is_question(line)) {
            return Some(self.arrived(now));
        }
        if waited >= ANSWER_WAIT && !is_question(line) {
            return Some(self.stop(Why::NoAnswer, now));
        }
        None
    }

    /// The person answered the question of [`Auto::asks_else`] in the window.
    pub fn answered(&mut self, now: Duration) {
        self.since = now;
    }

    /// Whether `line` is the prompt of a shell, or the one that the next step waits for.
    fn is_shell(&self, line: &str) -> bool {
        let next = self.steps.get(self.at + 1);
        is_prompt(line, None) || next.is_some_and(|n| is_prompt(line, n.prompt.as_deref()))
    }

    /// The question below the command on the last screen that is not for the password: a code, a
    /// reason. The person answers it. `None` for the one about a host key (D421).
    #[must_use]
    pub fn asks_else(&self, now: Duration) -> Option<&str> {
        let step = self.step()?;
        let line = self.seen.line.trim_end();
        let below = match &self.state {
            State::Question { prompt } => {
                line != prompt && after(&self.seen.above, &step.command).is_some()
            }
            State::Sent { prompt, .. } => line != prompt,
            _ => false,
        };
        let stands = now.saturating_sub(self.still) >= STILL_LONG;
        let other = is_question(line) && !line.contains("(yes/no") && !asks_password(line, step);
        (below && stands && other && !self.seen.full).then_some(line)
    }

    /// The password is there: whether the question still stands on `screen`, so that it may be
    /// written now. `saved`: it is the saved one, which is given once for each command.
    #[must_use]
    pub fn may_answer(&mut self, now: Duration, screen: &Screen, saved: bool) -> bool {
        let State::Answer { prompt, question } = &self.state else {
            return false;
        };
        if screen.full || screen.line != *question || (saved && self.used) {
            return false;
        }
        let state = State::Sent {
            prompt: prompt.clone(),
            question: question.clone(),
        };
        self.used |= saved;
        self.sent_on(screen);
        self.go(state, now);
        true
    }
}

#[cfg(test)]
mod tests;
