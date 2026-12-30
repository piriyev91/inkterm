//! T-HOST in the app (`docs/specs/hosts.md`): the real `inkterm` binary, hidden, with the cargo
//! feature `e2e-hooks`. `INKTERM_SSH_EXE` and `INKTERM_ASKPASS_EXE` name stubs, so nothing opens a
//! connection and nothing touches a Keychain; `INKTERM_HOSTS_E2E` gives the steps. The real `ssh`
//! and the real helper are tested in `inkterm-askpass`.
//!
//! Every run is isolated like those of `session_e2e`, whose homes it uses. Needs a logged-in GUI
//! session, so the tests are ignored by `cargo test` and run with `just e2e-hosts`.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use super::session_e2e::{Home, alive, kill, mux_exe, mux_root, server_pid};

const LIST: &str = r#"# mine
[logins.main]
user = "ink"
domain = "corp.example"

[gateways.both]
name = "Main PAM"
login = "main"
[[gateways.both.steps]]
address = "jump.example.net"
next = "name"
account = "svc-pam"
[[gateways.both.steps]]
address = "10.0.0.5"
next = "type"

[[hosts]]
name = "app-01"
address = "10.0.0.11"
through = "both"
"#;

/// The rest of the stub of `ssh`: a jump server that asks for a code, a PAM server with a shell,
/// and a host that takes [`PASSWORD`]. `AT` is the folder of the stubs.
const WAY: &str = r#"D="$INKTERM_CONNECT_DIR"
printf '(ink@svc-pam@10.0.0.5@jump.example.net) Verification code: ' | tee "$D/ask"
read -r x; rm -f "$D/ask"; echo "code $x" >> AT/typed.log; rm -f "$D/login"
printf '\n[svc-pam@pam ~]$ '; read -r x; echo "command $x" >> AT/typed.log
stty -echo
while :; do
  printf "ink@corp.example@10.0.0.11's password: "; read -r x; echo
  echo "password $x" >> AT/typed.log
  [ "$x" = PASSWORD ] && break
  echo 'Permission denied, please try again.'
done
stty echo; printf 'Last login: today\n[ink@app-01 ~]$ '
read -r x; echo "more $x" >> AT/typed.log"#;

/// Not a password of anything.
const PASSWORD: &str = "e2e-not-a-password";

struct Run {
    _tmp: tempfile::TempDir,
    mux: tempfile::TempDir,
    home: Home,
    stubs: PathBuf,
    persistent: bool,
}

impl Run {
    /// `ends`: what the stub of `ssh` does after it wrote its line.
    fn new(persistent: bool, ends: &str) -> Self {
        Self::with(persistent, ends, "none")
    }

    /// `saved`: the password the stub of the helper has.
    fn with(persistent: bool, ends: &str, saved: &str) -> Self {
        let tmp = tempfile::Builder::new().prefix("ik-ho-").tempdir().unwrap();
        let home = Home::new(tmp.path(), "a");
        if !persistent {
            std::fs::write(
                home.dir.join("cfg/inkterm.toml"),
                "[shell_integration]\ninject = false\n\n[session]\npersistent = false\n",
            )
            .unwrap();
        }
        let list = home.dir.join("cfg/hosts.toml");
        std::fs::write(&list, LIST).unwrap();
        std::fs::set_permissions(&list, std::fs::Permissions::from_mode(0o600)).unwrap();
        let stubs = tmp.path().join("stubs");
        std::fs::create_dir_all(&stubs).unwrap();
        let exec = |name: &str, body: String| {
            let path = stubs.join(name);
            std::fs::write(&path, body).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            // macOS checks a new program before its first start, which can take seconds.
            let warm = std::process::Command::new(&path).arg("warm").status();
            assert!(warm.unwrap().success(), "{name}");
        };
        let at = stubs.display();
        let ends = ends
            .replace("AT/", &format!("{at}/"))
            .replace("PASSWORD", PASSWORD);
        exec(
            "ssh",
            format!(
                "#!/bin/sh\n[ \"$1\" = warm ] && exit 0\nuser=$(sed -n 's/^ *User //p' \"$2\" | head -1)\n\
                 echo \"$$ $# $1 $3 $user $(basename \"$SSH_ASKPASS\") $SSH_ASKPASS_REQUIRE\" >> '{at}/ssh.log'\n\
                 {ends}\n"
            ),
        );
        exec(
            "helper",
            format!(
                "#!/bin/sh\n[ \"$1\" = warm ] && exit 0\necho \"$*\" >> '{at}/helper.log'\n\
                 case \"$1\" in set) cat > '{at}/helper.in';;\n\
                 give) cd \"$INKTERM_CONNECT_DIR\"; mv ticket.$2 sent.$2; echo '{saved}';; esac\n"
            ),
        );
        Self {
            _tmp: tmp,
            mux: mux_root(),
            home,
            stubs,
            persistent,
        }
    }

    /// One run of the app with `steps`; it ends by itself after `ms`.
    fn app(&self, steps: &str, ms: u64) -> String {
        let mut cmd = self.home.command(self.mux.path(), ms);
        cmd.env("INKTERM_HOSTS_E2E", steps)
            .env("INKTERM_SSH_EXE", self.stubs.join("ssh"))
            .env("INKTERM_ASKPASS_EXE", self.stubs.join("helper"))
            .env("INKTERM_MUX_EXE", mux_exe());
        if self.persistent {
            // A hidden run writes the session file only for a session scenario; this one does
            // nothing before the run has ended.
            cmd.env("INKTERM_WINDOW_E2E", "session-report-late");
        }
        let out = cmd.output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(0), "{err}\n{}", self.home.log());
        assert!(!err.contains("panicked"), "{err}");
        err
    }

    fn read(&self, stub_file: &str) -> Vec<String> {
        std::fs::read_to_string(self.stubs.join(stub_file))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The files under the run's folders with `needle` in them, the stubs' own apart.
    fn files_with(&self, needle: &str) -> Vec<PathBuf> {
        fn walk(dir: &Path, needle: &[u8], out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let (path, kind) = (e.path(), e.file_type().unwrap());
                if kind.is_dir() {
                    walk(&path, needle, out);
                } else if kind.is_file()
                    && let Ok(b) = std::fs::read(&path)
                    && b.windows(needle.len()).any(|w| w == needle)
                {
                    out.push(path);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.home.dir, needle.as_bytes(), &mut out);
        walk(self.mux.path(), needle.as_bytes(), &mut out);
        out
    }

    fn connect_dir(&self) -> PathBuf {
        let tmp = self.home.dir.join("tmp");
        let inner = std::fs::read_dir(&tmp)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("inkterm-"))
            .expect("no folder of the app in TMPDIR");
        inner.path().join("connect")
    }
}

/// The way of one click: the login name of the PAM, the helper in the environment. A refusal puts
/// the password on hold, the pane stays, and Enter connects in its place.
#[test]
#[ignore = "needs a logged-in GUI session (hidden window); run with `just e2e-hosts`"]
fn a_click_connects_and_a_refusal_puts_the_password_on_hold() {
    let run = Run::new(
        false,
        "mv \"$INKTERM_CONNECT_DIR/ticket.1\" \"$INKTERM_CONNECT_DIR/sent.1\"; exit 255",
    );
    run.app("700 connect app-01; 1700 key enter", 2900);
    let log = run.read("ssh.log");
    assert_eq!(log.len(), 2, "one connection a click: {log:?}");
    for line in &log {
        let (_pid, rest) = line.split_once(' ').unwrap();
        assert_eq!(
            rest,
            "3 -F jump.example.net \"ink@svc-pam@10.0.0.5\" helper force"
        );
    }
    let left: Vec<String> = std::fs::read_dir(run.connect_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        left,
        ["hold.login-main"],
        "the folders of the connections go"
    );
    // The log names neither the server nor the person (SEC-10).
    let log = run.home.log();
    assert!(log.contains("a connection started"), "{log}");
    for private in ["10.0.0.11", "jump.example.net", "ink@", "corp.example"] {
        assert!(!log.contains(private), "{private} is in the log\n{log}");
    }
}

/// The whole way: the person gives the code in the window; Inkterm types the command on the PAM
/// server and answers the host with the saved password. The password is in no file.
#[test]
#[ignore = "needs a logged-in GUI session (hidden window); run with `just e2e-hosts`"]
fn a_code_then_the_command_and_the_saved_password() {
    let run = Run::with(false, WAY, PASSWORD);
    run.app("700 connect app-01; 1500 answer 123456", 6000);
    assert_eq!(
        run.read("typed.log"),
        [
            "code 123456".to_owned(),
            "command ssh ink@corp.example@10.0.0.11".to_owned(),
            format!("password {PASSWORD}"),
        ],
        "{}",
        run.home.log()
    );
    assert_eq!(run.read("helper.log"), ["give 2"]);
    assert_eq!(run.files_with(PASSWORD), Vec::<PathBuf>::new());
    let log = run.home.log();
    assert!(log.contains("the host is reached"), "{log}");
    for private in ["10.0.0.11", "jump.example.net", "123456", "ink@"] {
        assert!(!log.contains(private), "{private} is in the log\n{log}");
    }
}

/// The host wants a code behind the password and then clears the screen: the window asks once more, and
/// the password counts as taken although its question is gone.
#[test]
#[ignore = "needs a logged-in GUI session (hidden window); run with `just e2e-hosts`"]
fn a_code_behind_the_password_and_a_cleared_screen() {
    let way = WAY.replace(
        "stty echo; printf 'Last",
        "stty echo; printf 'Verification code: '; read -r x; echo \"host code $x\" >> AT/typed.log\n\
         printf '\\033[H\\033[2J'; printf 'Last",
    );
    assert_ne!(way, WAY);
    let run = Run::with(false, &way, PASSWORD);
    run.app(
        "700 connect app-01; 1500 answer 123456; 5500 answer 654321",
        8000,
    );
    let log = run.home.log();
    let typed = run.read("typed.log");
    assert_eq!(
        typed[2..],
        [
            format!("password {PASSWORD}"),
            "host code 654321".to_owned()
        ],
        "{log}"
    );
    assert!(log.contains("the host is reached"), "{log}");
    let held = run.connect_dir().join("hold.login-main");
    assert!(!held.exists(), "a good password is on hold");
}

/// The host refuses the saved password: it is sent once, the window asks for the new one, and that
/// one is saved after the host took it.
#[test]
#[ignore = "needs a logged-in GUI session (hidden window); run with `just e2e-hosts`"]
fn a_refused_password_is_asked_and_saved_once_it_works() {
    let run = Run::with(false, WAY, "an-old-one");
    run.app(
        &format!("700 connect app-01; 1500 answer 123456; 5000 answer {PASSWORD}"),
        8000,
    );
    assert_eq!(
        run.read("typed.log")[2..],
        [
            "password an-old-one".to_owned(),
            format!("password {PASSWORD}")
        ],
        "{}",
        run.home.log()
    );
    assert_eq!(run.read("helper.log"), ["give 2", "set login-main"]);
    assert_eq!(
        run.read("helper.in").join("\n"),
        format!("v1\nuser=ink\ndomain=corp.example\ntouch=1\npassword={PASSWORD}")
    );
    let held = run.connect_dir().join("hold.login-main");
    assert!(!held.exists(), "the new password is still on hold");
    assert_eq!(run.files_with(PASSWORD), Vec::<PathBuf>::new());
}

/// Cancel closes only the window: the question stays in the pane and nothing is sent.
#[test]
#[ignore = "needs a logged-in GUI session (hidden window); run with `just e2e-hosts`"]
fn a_closed_window_answers_nothing() {
    let run = Run::with(false, WAY, PASSWORD);
    run.app("700 connect app-01; 1500 dismiss", 4000);
    assert_eq!(run.read("typed.log"), Vec::<String>::new());
    assert_eq!(run.read("helper.log"), Vec::<String>::new());
}

/// `sec_no_secret` for the form: the password goes to the helper's standard input and nowhere else.
#[test]
#[ignore = "needs a logged-in GUI session (hidden window); run with `just e2e-hosts`"]
fn a_form_saves_the_password_through_the_helper_only() {
    let run = Run::new(false, "exit 0");
    run.app(
        &format!(
            "700 gateway; 800 fill way pam; 810 fill name Two; 820 fill at.0 two.example.net; \
             830 fill hosts root; 840 fill login +; 850 fill user eve; 900 act save; \
             1000 fill password {PASSWORD}; 1100 act save; \
             3000 host; 3100 fill address 10.0.0.12; 3200 act connect"
        ),
        5000,
    );
    // The first Save had no password: it changed nothing. The host comes late: macOS checks a new
    // program before its first start, and the form stays until the helper has answered.
    assert_eq!(run.read("helper.log"), ["set login-eve"]);
    assert_eq!(
        run.read("helper.in").join("\n"),
        format!("v1\nuser=eve\ntouch=1\npassword={PASSWORD}")
    );
    let file = std::fs::read_to_string(run.home.dir.join("cfg/hosts.toml")).unwrap();
    assert!(
        file.starts_with(LIST.trim_end()) || file.starts_with("# mine\n"),
        "{file}"
    );
    assert!(
        ["[logins.eve]", "[gateways.two]", "10.0.0.12"]
            .iter()
            .all(|t| file.contains(t)),
        "{file}"
    );
    assert_eq!(run.files_with(PASSWORD), Vec::<PathBuf>::new());
    // Save and connect: the new host went to the first gateway of the list.
    let log = run.read("ssh.log");
    assert!(
        log.len() == 1 && log[0].contains("\"ink@svc-pam@10.0.0.5\""),
        "{log:?}"
    );
}

/// FR-HOST-10: quit keeps the connection in the session server and the next start finds it; after
/// the server is lost the pane comes back and nothing connects until Enter.
#[test]
#[ignore = "needs a logged-in GUI session and the inkterm-mux binary; run with `just e2e-hosts`"]
fn a_connection_outlives_a_quit_and_a_reboot_only_offers_it() {
    let run = Run::new(true, "exec sleep 120");
    run.app("900 connect app-01", 2600);
    let server = server_pid(&run.home.log()).expect("never attached");
    let started = |n: usize, when: &str| {
        let log = run.read("ssh.log");
        assert_eq!(log.len(), n, "{when}: {log:?}\n{}", run.home.log());
        log[n - 1]
            .split(' ')
            .next()
            .unwrap()
            .parse::<u32>()
            .unwrap()
    };
    let first = started(1, "the click");
    let kept = alive(first);
    // The host is open: the click goes to its pane.
    run.app("900 connect app-01", 2400);
    let after = (alive(first), run.read("ssh.log").len());
    kill(server);
    assert!(kept, "quit ended the connection");
    assert_eq!(
        after,
        (true, 1),
        "attach started another connection\n{}",
        run.home.log()
    );

    run.app("", 2400);
    let offered = run.read("ssh.log").len();
    let pids = |log: &str| log.lines().filter_map(server_pid).collect::<Vec<u32>>();
    run.app("1200 key enter", 3000);
    let again = run.read("ssh.log").len();
    for pid in pids(&run.home.log()) {
        if pid != server && alive(pid) {
            kill(pid);
        }
    }
    assert_eq!(offered, 1, "a cold start connected by itself");
    assert_eq!(again, 2, "Enter did not connect\n{}", run.home.log());
}
