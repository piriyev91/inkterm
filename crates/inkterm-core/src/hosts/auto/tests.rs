use super::*;

const COMMAND: &str = "ssh ink@corp.example@10.0.0.11";
const PROMPT: &str = "[svc@pam ~]$ ";
const ASK: &str = "ink@corp.example@10.0.0.11's password: ";

fn step(command: &str, server: &str) -> Typed {
    Typed {
        on: "PAM server".into(),
        to: "app".into(),
        route: "ink@jump".into(),
        command: command.into(),
        server: server.into(),
        item: Some("login-main".into()),
        prompt: None,
        password: None,
    }
}

/// A pane with a clock: the text so far, the last line without its newline.
struct Pane {
    auto: Auto,
    now: Duration,
    text: String,
    typed: bool,
}

impl Pane {
    fn new(steps: Vec<Typed>) -> Self {
        let mut p = Self {
            auto: Auto::new(steps, Duration::ZERO),
            now: Duration::ZERO,
            text: String::new(),
            typed: false,
        };
        p.auto.look(p.now, true, false, &p.screen());
        p
    }

    fn one() -> Self {
        Self::new(vec![step(COMMAND, "10.0.0.11")])
    }

    fn screen(&self) -> Screen {
        let mut above: Vec<String> = self.text.split('\n').map(str::to_owned).collect();
        let line = above.pop().unwrap_or_default();
        Screen {
            above,
            line,
            full: false,
        }
    }

    /// Prints `text` and looks for `ms` milliseconds; what had to be done.
    fn run(&mut self, text: &str, ms: u64) -> Vec<Do> {
        self.text.push_str(text);
        let end = self.now + Duration::from_millis(ms);
        let mut out = Vec::new();
        while self.now < end {
            self.now += Duration::from_millis(100);
            let s = self.screen();
            out.extend(self.auto.look(self.now, true, self.typed, &s));
            self.typed = false;
        }
        out
    }

    /// To the question for the password.
    fn asked() -> Self {
        let mut p = Self::one();
        assert_eq!(p.run(PROMPT, 1000), [Do::Type(COMMAND.into())]);
        let want = Do::Password { n: 0, saved: true };
        assert_eq!(p.run(&format!("{COMMAND}\n{ASK}"), 1000), [want]);
        p
    }

    fn answer(&mut self, saved: bool) -> bool {
        let s = self.screen();
        self.auto.may_answer(self.now, &s, saved)
    }
}

#[test]
fn the_whole_way() {
    let mut p = Pane::one();
    assert!(
        p.run("Welcome to the PAM\n* all is recorded *\n", 900)
            .is_empty()
    );
    assert_eq!(p.run(PROMPT, 1000), [Do::Type(COMMAND.into())]);
    p.run(&format!("{COMMAND}\n"), 3000);
    assert_eq!(
        p.run(ASK, 1000),
        [Do::Password { n: 0, saved: true }],
        "once"
    );
    assert!(p.answer(true));
    assert!(!p.answer(true), "a second time");
    assert!(p.run("", 3000).is_empty(), "no answer yet");
    assert_eq!(
        p.run("\nLast login: today\n[ink@app-01 ~]$ ", 1000),
        [Do::Accepted(0), Do::Done]
    );
    assert!(p.auto.is_over() && p.run("$ ", 5000).is_empty());
}

#[test]
fn two_commands_in_turn() {
    let mut p = Pane::new(vec![step("ssh a@b", "b"), step("ssh a@c", "c")]);
    assert_eq!(p.run("one$ ", 1000), [Do::Type("ssh a@b".into())]);
    // A key let us in: no question.
    assert_eq!(
        p.run("ssh a@b\ntwo$ ", 2000),
        [Do::Accepted(0), Do::Type("ssh a@c".into())]
    );
    assert_eq!(
        p.run("ssh a@c\n(a@c) Password: ", 500),
        [Do::Password { n: 1, saved: true }]
    );
}

#[test]
fn a_refused_password_is_not_sent_again() {
    let mut p = Pane::asked();
    assert!(p.answer(true));
    let again = format!("\nPermission denied, please try again.\n{ASK}");
    assert_eq!(p.run(&again, 2000), [Do::Refused(0)]);
    assert!(p.auto.wants_password());
    assert!(!p.answer(true), "the saved one");
    assert!(p.answer(false), "the person's");
    assert_eq!(
        p.run("\n[ink@app-01 ~]$ ", 1500),
        [Do::Accepted(0), Do::Done]
    );

    let mut p = Pane::asked();
    assert!(p.answer(true));
    assert_eq!(
        p.run(
            &format!("\nink@10.0.0.11: Permission denied (password).\n{PROMPT}"),
            3000
        ),
        [Do::Refused(0)],
        "back in the shell before"
    );
    assert!(p.auto.is_over());
    let mut p = Pane::asked();
    assert!(p.answer(true));
    assert_eq!(
        p.run("\nConnection closed by 10.0.0.11 port 22\n", 3000),
        [Do::Refused(0)]
    );
}

#[test]
fn the_same_prompt_as_before() {
    // The name of the server on the way: not where the command should lead.
    let mut p = Pane::asked();
    assert!(p.answer(true));
    let done = p.run(&format!("\nbye\n{PROMPT}"), 15_000);
    assert_eq!(done, [Do::Stop(Why::Failed)]);
    // A bare one names nobody.
    let mut p = Pane::one();
    p.run("$ ", 1000);
    p.run(&format!("{COMMAND}\n{ASK}"), 1000);
    assert!(p.answer(true));
    assert_eq!(p.run("\nWelcome\n$ ", 2000), [Do::Accepted(0), Do::Done]);
    let mut p = Pane::one();
    p.run("$ ", 1000);
    p.run(&format!("{COMMAND}\n{ASK}"), 1000);
    assert!(p.answer(true));
    let no = "\nink@corp.example@10.0.0.11: Permission denied (password).\n$ ";
    assert_eq!(p.run(no, 15_000), [Do::Refused(0)]);
}

#[test]
fn a_failed_command_gets_no_password() {
    for out in [
        format!("ssh: connect to host 10.0.0.11 port 22: Connection refused\n{PROMPT}"),
        format!("bash: ssh: command not found\n{PROMPT}"),
        "Host key verification failed.\n[svc@pam ~]$ [1] ".to_owned(),
    ] {
        let mut p = Pane::one();
        p.run(PROMPT, 1000);
        let done = p.run(&format!("{COMMAND}\n{out}"), 3000);
        assert_eq!(done, [Do::Stop(Why::Failed)], "{out}");
    }
}

#[test]
fn a_host_key_question_is_the_persons() {
    let mut p = Pane::one();
    p.run(PROMPT, 1000);
    let q = "Are you sure you want to continue connecting (yes/no/[fingerprint])? ";
    assert!(p.run(&format!("{COMMAND}\n{q}"), 90_000).is_empty());
    p.typed = true;
    assert!(p.run("yes", 300).is_empty());
    p.typed = true;
    assert_eq!(
        p.run(&format!("\nWarning: added.\n{ASK}"), 1000),
        [Do::Password { n: 0, saved: true }]
    );
}

#[test]
fn the_person_takes_over() {
    let mut p = Pane::one();
    p.run(PROMPT, 100);
    p.typed = true;
    assert_eq!(p.run("ls", 1000), [Do::Stop(Why::Person)]);

    let mut p = Pane::one();
    p.run(PROMPT, 1000);
    p.run(&format!("{COMMAND}\n"), 200);
    p.typed = true;
    assert_eq!(p.run("^C", 300), [Do::Stop(Why::Person)]);
    assert!(p.run(ASK, 1000).is_empty());

    // They answer the question by hand: ours is not written on top.
    let mut p = Pane::asked();
    p.typed = true;
    p.run("", 100);
    assert!(!p.answer(true));
    assert_eq!(p.run("\n[ink@app ~]$ ", 1000), [Do::Accepted(0), Do::Done]);
}

#[test]
fn questions_that_are_not_ours() {
    for q in [
        "ink@corp.example@10.0.0.99's password: ",
        "(ink@corp.example@10.0.0.11) Verification code: ",
        "(ink@corp.example@10.0.0.11) One-time password: ",
        "Enter new password: ",
        "Enter passphrase for key '/k': ",
        "Your password will never be asked here ",
        "Password",
    ] {
        let mut p = Pane::one();
        p.run(PROMPT, 1000);
        let done = p.run(&format!("{COMMAND}\n{q}"), 5000);
        assert!(done.is_empty(), "{q}: {done:?}");
    }
    for q in [
        "(ink@corp.example@10.0.0.11) Password: ",
        "Password:",
        "CORP password: ",
    ] {
        let mut p = Pane::one();
        p.run(PROMPT, 1000);
        let done = p.run(&format!("{COMMAND}\n{q}"), 1000);
        assert_eq!(done, [Do::Password { n: 0, saved: true }], "{q}");
    }
    // Before the command nothing is a question.
    let mut p = Pane::one();
    assert!(p.run("Password: ", 5000).is_empty());
}

#[test]
fn the_question_may_be_gone_when_the_password_comes() {
    let mut p = Pane::asked();
    p.text.extend(["\nConnection closed\n", PROMPT]);
    assert!(!p.answer(true));
    assert_eq!(p.run("", 3000), [Do::Stop(Why::Failed)]);
    let mut p = Pane::asked();
    let mut s = p.screen();
    s.full = true;
    assert!(!p.auto.may_answer(p.now, &s, true));
}

#[test]
fn time_limits_and_own_texts() {
    let mut p = Pane::one();
    let menu = "1) app\n2) db\nYour choice";
    assert_eq!(p.run(menu, 40_000), [Do::Stop(Why::NoPrompt)]);
    let mut own = step("10.0.0.11", "10.0.0.11");
    own.prompt = Some("choice ".into());
    own.password = Some("Kennwort:".into());
    let mut p = Pane::new(vec![own]);
    assert_eq!(p.run(menu, 1000), [Do::Type("10.0.0.11".into())]);
    assert_eq!(
        p.run(" 10.0.0.11\nKennwort: ", 1000),
        [Do::Password { n: 0, saved: true }]
    );

    let mut p = Pane::one();
    p.run(PROMPT, 1000);
    assert_eq!(
        p.run(&format!("{COMMAND}\nplease wait"), 70_000),
        [Do::Stop(Why::NoQuestion)]
    );
    // A server without a prompt we know: other output counts after a while.
    let mut p = Pane::asked();
    assert!(p.answer(true));
    assert!(p.run("\nWelcome", 5000).is_empty());
    assert_eq!(p.run("", 7000), [Do::Accepted(0), Do::Done]);
}

/// What was printed before is gone from the screen.
#[test]
fn a_long_text_or_a_cleared_screen_behind_the_password() {
    let mut p = Pane::asked();
    assert!(p.answer(true));
    p.text = "rule 41\nrule 42\n[ink@app-01 ~]$ ".into();
    assert_eq!(p.run("", 1000), [Do::Accepted(0), Do::Done]);

    let mut p = Pane::asked();
    assert!(p.answer(true));
    p.text = "Permission denied, please try again.\n".into();
    assert_eq!(p.run(ASK, 1500), [Do::Refused(0)]);

    // Nothing at all: the question still stands.
    let mut p = Pane::asked();
    assert!(p.answer(true));
    assert_eq!(p.run("", 130_000), [Do::Stop(Why::NoAnswer)]);
}

/// A question that still stands is no new refusal, also when the same words stand above it.
#[test]
fn the_second_try_waits_for_its_own_answer() {
    let again = format!("\nPermission denied, please try again.\n{ASK}");
    for by_hand in [false, true] {
        let mut p = Pane::asked();
        assert!(p.answer(true));
        assert_eq!(p.run(&again, 1000), [Do::Refused(0)]);
        if by_hand {
            p.typed = true;
        } else {
            assert!(p.answer(false));
        }
        assert!(p.run("", 3000).is_empty(), "{by_hand}");
        p.typed = by_hand;
        assert!(p.run("", 3000).is_empty(), "{by_hand}");
        // A small pane loses lines at the top.
        p.text = p.text.split_once('\n').unwrap().1.to_owned();
        assert!(p.run("", 1000).is_empty(), "{by_hand}");
        assert_eq!(p.run(&again, 1000), [Do::Refused(0)], "{by_hand}");
        assert!(p.answer(false));
        assert_eq!(
            p.run("\n[ink@app-01 ~]$ ", 1000),
            [Do::Accepted(0), Do::Done]
        );
    }
    // Two commands with the same words.
    let mut p = Pane::new(vec![step("ssh a@b", "b"), step("ssh a@c", "c")]);
    p.run("one$ ", 1000);
    p.run("ssh a@b\nPassword: ", 1000);
    assert!(p.answer(true));
    p.run("\ntwo$ ", 1000);
    p.run("ssh a@c\nPassword: ", 1000);
    assert!(p.answer(true));
    assert!(p.run("", 3000).is_empty());
}

/// A menu that clears the screen: its question is on the first row.
#[test]
fn a_question_on_the_first_row() {
    let mut p = Pane::one();
    p.run(PROMPT, 1000);
    p.text.clear();
    let want = Do::Password { n: 0, saved: true };
    assert_eq!(p.run("Password: ", 1500), [want]);
    assert!(p.answer(true));
    assert!(p.run("", 1000).is_empty());
    for _ in 0..3 {
        assert_eq!(p.run("\nAccess denied\nPassword: ", 1000), [Do::Refused(0)]);
        assert!(p.answer(false));
        assert!(p.run("", 1000).is_empty());
    }
    // Cleared again, with nothing above.
    p.run("\nAccess denied\nPassword: ", 1000);
    assert!(p.answer(false));
    p.text.clear();
    p.run("one moment", 300);
    p.text.clear();
    assert_eq!(p.run("Password: ", 1000), [Do::Refused(0)]);
}

/// The same picture before and after a refusal: a pane of a few rows, and one that is cleared.
#[test]
fn a_screen_that_looks_the_same_again() {
    let full = format!("denied\n{ASK}\nAccess denied\n{ASK}");
    for picture in [full.as_str(), "Password: "] {
        let mut p = Pane::asked();
        assert!(p.answer(true));
        p.text = "\nAccess denied\n".into();
        p.run("", 300);
        p.text = picture.into();
        assert_eq!(p.run("", 1000), [Do::Refused(0)], "{picture}");
        for _ in 0..2 {
            assert!(p.answer(false));
            assert!(p.run("", 2000).is_empty(), "{picture}");
            p.text = "\n".into();
            p.run("", 300);
            p.text = picture.into();
            assert_eq!(p.run("", 1000), [Do::Refused(0)], "{picture}");
        }
    }
}

#[test]
fn what_a_resize_changes_and_what_is_new() {
    let same = |then: &[&str], now: &[&str]| {
        let own = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        same_lines(&own(then), &own(now), "Password:")
    };
    let full = ["a long banner", "x", "ssh a@b"];
    assert!(same(&full, &full) && same(&[], &[]));
    assert!(same(&full, &full[1..]) && same(&full[1..], &full));
    assert!(same(&full, &["banner", "x", "ssh a@b"]));
    assert!(same(&["banner", "x", "ssh a@b"], &full));
    // Drawn anew in one go, without a new line behind the password.
    assert!(!same(&[], &["Access denied"]));
    assert!(!same(&["PAM"], &["Access denied", "PAM"]));
    assert!(!same(&["x"], &["Password: ", "x"]));
    assert!(!same(&full, &[]) && !same(&full, &["x", "Access denied"]));
    assert!(!same(&[""], &["Access denied"]));
}

/// The menu that the command was typed in comes back: its prompt is no question of the server.
#[test]
fn back_in_a_menu() {
    let mut own = step("7", "10.0.0.11");
    own.prompt = Some("choice:".into());
    let mut p = Pane::new(vec![own]);
    assert_eq!(p.run("Your choice: ", 1000), [Do::Type("7".into())]);
    p.run("7\nPassword: ", 1500);
    assert!(p.answer(true));
    let done = p.run("\nConnection to app closed.\nYour choice: ", 5000);
    assert_eq!(done, [Do::Stop(Why::Failed)]);
}

/// The code goes out from the window, long after the password: silence is no yes.
#[test]
fn a_code_from_the_window_does_not_accept_the_password() {
    let code = "\nVerification code: ";
    let mut p = Pane::asked();
    assert!(p.answer(true));
    assert!(p.run(code, 60_000).is_empty());
    assert!(p.auto.asks_else(p.now).is_some());
    p.auto.answered(p.now);
    assert!(p.run("\n", 30_000).is_empty());
    let no = p.run(
        &format!("Permission denied, please try again.\n{ASK}"),
        1000,
    );
    assert_eq!(no, [Do::Refused(0)]);
    // Before the password: the wait begins again with the answer.
    let mut p = Pane::one();
    p.run(PROMPT, 1000);
    assert!(p.run(&format!("{COMMAND}{code}"), 90_000).is_empty());
    p.auto.answered(p.now);
    assert!(p.run("\n", 5000).is_empty());
    let want = Do::Password { n: 0, saved: true };
    assert_eq!(p.run(ASK, 1000), [want]);
}

#[test]
fn a_password_only_for_the_server_that_was_named() {
    for q in [
        "ink@10.0.0.110's password: ",
        "ink@110.0.0.11's password: ",
        "10.0.0.11@bastion's password: ",
        "(10.0.0.11@bastion) Password: ",
        "x@10.0.0.11, password: ",
    ] {
        let mut p = Pane::one();
        p.run(PROMPT, 1000);
        assert!(p.run(&format!("{COMMAND}\n{q}"), 5000).is_empty(), "{q}");
        assert_eq!(p.auto.asks_else(p.now), Some(q.trim_end()));
    }
}

#[test]
fn a_code_behind_the_command_is_the_persons() {
    let code = "(ink@corp.example@10.0.0.11) Verification code: ";
    // Before the password. The code is seen while it is typed.
    let mut p = Pane::one();
    p.run(PROMPT, 1000);
    assert!(p.run(&format!("{COMMAND}\n{code}"), 500).is_empty());
    assert_eq!(p.auto.asks_else(p.now), None, "it has to stand");
    p.run("", 1000);
    assert_eq!(p.auto.asks_else(p.now), Some(code.trim_end()));
    for key in ["1", "2", "3"] {
        p.typed = true;
        assert!(p.run(key, 300).is_empty(), "{key}");
    }
    p.typed = true;
    let want = Do::Password { n: 0, saved: true };
    assert_eq!(p.run(&format!("\n{ASK}"), 1000), [want]);
    // Behind it, for as long as the person needs.
    assert!(p.answer(true));
    assert!(p.run(&format!("\n{code}"), 200_000).is_empty());
    assert_eq!(p.auto.asks_else(p.now), Some(code.trim_end()));
    p.typed = true;
    assert_eq!(
        p.run("\n[ink@app-01 ~]$ ", 1000),
        [Do::Accepted(0), Do::Done]
    );
    // A host key is a question for the pane only.
    let mut p = Pane::one();
    p.run(PROMPT, 1000);
    p.run(
        &format!("{COMMAND}\nContinue (yes/no/[fingerprint])? "),
        3000,
    );
    assert_eq!(p.auto.asks_else(p.now), None);
}

#[test]
fn a_full_screen_program_is_left_alone() {
    let mut p = Pane::one();
    let mut s = p.screen();
    s.line = PROMPT.into();
    s.full = true;
    for _ in 0..50 {
        p.now += Duration::from_millis(100);
        assert_eq!(p.auto.look(p.now, true, false, &s), None);
    }
}
