use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const HELPER: &str = env!("CARGO_BIN_EXE_inkterm-askpass");
/// Never a real one: the account does not exist and the server is ours.
const PASSWORD: &str = "test-only 'p@ss=word'";
/// The name form of a PAM.
const LOGIN: &str = "inktest-none@root@10.0.0.11";
const PAM: &str = "pam.example";

struct Rig {
    dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        // Short: a long path does not matter here, but the folder must be closed to others.
        let dir = tempfile::Builder::new().prefix("ikap").tempdir().unwrap();
        let r = Self { dir };
        let p = r.path("");
        fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        for d in [
            "home/Library/Keychains",
            "home/Library/Preferences",
            "connect",
        ] {
            fs::create_dir_all(p.join(d)).unwrap();
        }
        r.private("connect");
        ok(Command::new("/usr/bin/security")
            .args(["create-keychain", "-p", "test"])
            .arg(r.path("t.keychain-db"))
            .env("HOME", r.path("home")));
        ok(Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(r.path("hostkey")));
        fs::write(
            r.path("sshd.conf"),
            format!(
                "HostKey {}\nStrictModes no\nUsePAM no\nLogLevel DEBUG1\nPidFile none\nPasswordAuthentication yes\n",
                r.path("hostkey").display()
            ),
        )
        .unwrap();
        r
    }

    fn path(&self, p: &str) -> PathBuf {
        self.dir.path().join(p)
    }

    fn private(&self, d: &str) {
        fs::set_permissions(self.path(d), fs::Permissions::from_mode(0o700)).unwrap();
    }

    fn env(&self, c: &mut Command) {
        c.env("HOME", self.path("home"))
            .env("SHELL", "/bin/sh")
            .env("INKTERM_ASKPASS_TEST_KEYCHAIN", self.path("t.keychain-db"))
            .env("INKTERM_ASKPASS_TEST_TOUCH", "no")
            .env_remove("SSH_AUTH_SOCK");
    }

    /// Runs a command of the app with `input` on its standard input.
    fn admin(&self, helper: &Path, args: &[&str], input: &str) -> Option<i32> {
        let mut c = Command::new(helper);
        self.env(&mut c);
        let mut child = c
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.stdout.is_empty(), "a command never prints anything");
        out.status.code()
    }

    fn save(&self, touch: u8) {
        self.save_with(Path::new(HELPER), touch);
    }

    fn save_with(&self, helper: &Path, touch: u8) {
        let item = format!(
            "v1\nuser=inktest-none\nhost={PAM}\nform={{user}}@{{account}}@{{server}}\ntouch={touch}\npassword={PASSWORD}"
        );
        assert_eq!(self.admin(helper, &["set", "pam"], &item), Some(0));
    }

    /// A connection folder with a ticket for the PAM.
    fn connection(&self, name: &str) -> PathBuf {
        let d = self.path("connect").join(name);
        fs::create_dir(&d).unwrap();
        self.private(&format!("connect/{name}"));
        fs::write(d.join("ticket.1"), format!("pam\n{LOGIN}\n{PAM}\n")).unwrap();
        d
    }

    /// `ssh` as the app starts it, to `sshd` on a pipe.
    fn ssh(&self, connection: &Path, known: bool) -> Command {
        let hosts = self.path("known");
        if known {
            let key = fs::read_to_string(self.path("hostkey.pub")).unwrap();
            fs::write(&hosts, format!("{PAM} {key}")).unwrap();
        } else {
            let _ = fs::remove_file(&hosts);
        }
        let conf = connection.join("config");
        fs::write(
            &conf,
            format!(
                "Host ink-h\n  HostName {PAM}\n  User \"{LOGIN}\"\n  NumberOfPasswordPrompts 1\n  \
                 PubkeyAuthentication no\n  UserKnownHostsFile {}\n  \
                 ProxyCommand /usr/sbin/sshd -e -i -f {} 2>>{}\n",
                hosts.display(),
                self.path("sshd.conf").display(),
                self.path("sshd.log").display()
            ),
        )
        .unwrap();
        let mut c = Command::new("/usr/bin/ssh");
        self.env(&mut c);
        c.arg("-F").arg(conf).arg("ink-h");
        c.env("SSH_ASKPASS", HELPER)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("INKTERM_CONNECT_DIR", connection);
        c
    }

    /// Passwords the server was sent, the empty one too. All of them are refused.
    fn sent(&self) -> usize {
        fs::read_to_string(self.path("sshd.log"))
            .unwrap_or_default()
            .matches(" method password")
            .count()
    }

    /// What the helper prints when `ssh` itself is its parent: `ssh` starts it as a proxy command.
    /// Descriptor 3 keeps the pipe open, so that `ssh` waits for it.
    fn printed(&self, helper: &Path, connection: &Path, question: &str) -> String {
        let (q, out) = (self.path("question"), self.path("out"));
        fs::write(&q, question).unwrap();
        let _ = fs::remove_file(&out);
        let mut c = Command::new("/usr/bin/ssh");
        self.env(&mut c);
        c.args(["-F", "/dev/null", "-o"])
            .arg(format!(
                "ProxyCommand={} \"$(cat {})\" 3>&1 >{}",
                helper.display(),
                q.display(),
                out.display()
            ))
            .arg("nowhere.example")
            .env("INKTERM_CONNECT_DIR", connection);
        no_terminal(&mut c);
        let _ = output(&mut c);
        fs::read_to_string(out).unwrap_or_default()
    }
}

fn ok(c: &mut Command) {
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

fn output(c: &mut Command) -> Output {
    c.stdin(Stdio::null()).output().unwrap()
}

/// A session without a controlling terminal.
fn no_terminal(c: &mut Command) {
    // SAFETY: `setsid` is async-signal-safe.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
}

/// Runs `c` on a terminal of its own; when `wait` shows up, `typed` is typed. The exit code and
/// everything on the screen.
fn on_terminal(mut c: Command, wait: &str, typed: &str) -> (Option<i32>, String) {
    let (mut a, mut b) = (0, 0);
    // SAFETY: two valid places; the other arguments may be null.
    let r = unsafe {
        libc::openpty(
            &raw mut a,
            &raw mut b,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(r, 0);
    // SAFETY: `openpty` handed both descriptors over to us.
    let (mut master, slave) = unsafe { (File::from_raw_fd(a), File::from_raw_fd(b)) };
    c.stdin(slave.try_clone().unwrap())
        .stdout(slave.try_clone().unwrap())
        .stderr(slave.try_clone().unwrap());
    // SAFETY: both calls are async-signal-safe; descriptor 0 is the terminal by then.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            libc::ioctl(0, libc::c_ulong::from(libc::TIOCSCTTY), 0);
            Ok(())
        });
    }
    let mut child = c.spawn().unwrap();
    drop(c);
    drop(slave);
    // SAFETY: our own descriptor.
    unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
    let (mut screen, mut left, end) = (Vec::new(), true, Instant::now() + Duration::from_secs(30));
    let mut buf = [0; 4096];
    loop {
        let n = master.read(&mut buf).unwrap_or(0);
        screen.extend_from_slice(&buf[..n]);
        if left && String::from_utf8_lossy(&screen).contains(wait) {
            left = false;
            master.write_all(typed.as_bytes()).unwrap();
        }
        if n == 0 {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            if Instant::now() > end {
                child.kill().unwrap();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let status = child.wait().unwrap();
    let screen = String::from_utf8_lossy(&screen).into_owned();
    assert!(Instant::now() < end, "no end; screen: {screen}");
    (status.code(), screen)
}

fn question() -> String {
    format!("{LOGIN}@{PAM}'s password: ")
}

/// One click: the password is given once, the refusal holds the next connection, and nothing asks
/// or shows it on the screen.
#[test]
fn one_answer_then_a_hold() {
    let r = Rig::new();
    r.save(0);
    let a = r.connection("a");
    let mut c = r.ssh(&a, true);
    no_terminal(&mut c);
    let o = output(&mut c);
    assert_eq!(o.status.code(), Some(255));
    assert_eq!(r.sent(), 1, "{}", String::from_utf8_lossy(&o.stderr));
    assert!(a.join("sent.1").exists() && !a.join("ticket.1").exists());

    // The mark is still there: the next one asks the person, who does not answer. No login is tried.
    let b = r.connection("b");
    let (_, screen) = on_terminal(r.ssh(&b, true), "password: ", "\r");
    assert!(screen.contains(&question()), "{screen}");
    assert_eq!(r.sent(), 1, "an empty answer must not reach the server");
    assert!(b.join("ticket.1").exists());

    // Typed by the person it goes through, and is not echoed.
    let c = r.connection("c");
    let (code, screen) = on_terminal(r.ssh(&c, true), "password: ", "typed-by-hand\r");
    assert_eq!((code, r.sent()), (Some(255), 2));
    assert!(!screen.contains("typed-by-hand"), "{screen}");
    assert!(!screen.contains(PASSWORD));
}

/// Touch ID: a no ends the connection before a login is tried and keeps the ticket.
#[test]
fn touch_id_decides() {
    let r = Rig::new();
    r.save(1);
    let d = r.connection("a");
    let (code, screen) = on_terminal(r.ssh(&d, true), "password: ", "typed\r");
    assert_ne!(code, Some(0));
    assert!(!screen.contains("password: "), "{screen}");
    assert_eq!(r.sent(), 0);
    assert!(d.join("ticket.1").exists() && !d.join("sent.1").exists());

    let mut c = r.ssh(&d, true);
    no_terminal(&mut c);
    output(c.env("INKTERM_ASKPASS_TEST_TOUCH", "yes"));
    assert_eq!(r.sent(), 1);
    assert!(d.join("sent.1").exists());

    // Turning it off, or a new server for the password, needs it too.
    let h = Path::new(HELPER);
    assert_eq!(r.admin(h, &["touch", "pam", "off"], ""), Some(4));
    assert_eq!(r.admin(h, &["allow", "pam", "10.0.0.11"], ""), Some(4));
}

/// Why the helper ends `ssh` when there is no answer: `ssh` would send an empty password.
#[test]
fn ssh_sends_an_empty_password_without_an_answer() {
    let r = Rig::new();
    let mut c = r.ssh(&r.connection("a"), true);
    no_terminal(&mut c);
    output(c.env("SSH_ASKPASS", "/usr/bin/false"));
    assert_eq!(r.sent(), 1);
}

/// `just askpass-touch`: a real question of macOS, from the signed helper that `ssh` starts.
#[test]
#[ignore = "shows a Touch ID question on the screen"]
fn touch_id_on_the_screen() {
    let r = Rig::new();
    let signed = r.path("inkterm-askpass");
    fs::copy(HELPER, &signed).unwrap();
    ok(Command::new("/usr/bin/codesign")
        .args([
            "--force",
            "--sign",
            "-",
            "--options",
            "runtime",
            "--identifier",
        ])
        .arg("dev.inkterm.Inkterm.askpass")
        .arg(&signed));
    r.save_with(&signed, 1);
    let d = r.connection("a");
    let mut c = r.ssh(&d, true);
    no_terminal(&mut c);
    let o = output(
        c.env("SSH_ASKPASS", &signed)
            .env_remove("INKTERM_ASKPASS_TEST_TOUCH"),
    );
    // A yes sends the test password once, to our own server; a no sends nothing.
    let yes = d.join("sent.1").exists();
    println!("answer: {}", if yes { "yes" } else { "no" });
    assert_eq!(
        r.sent(),
        usize::from(yes),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// On hold the person types the password, at once and with the ticket kept.
#[test]
fn a_hold_asks_the_person() {
    let r = Rig::new();
    r.save(0);
    fs::write(r.path("connect/hold.pam"), "").unwrap();
    let d = r.connection("a");
    let (_, screen) = on_terminal(r.ssh(&d, true), "password: ", "typed\r");
    assert!(screen.contains(&question()), "{screen}");
    assert_eq!(r.sent(), 1);
    assert!(d.join("ticket.1").exists() && !d.join("sent.1").exists());
}

/// The question about an unknown server goes to the person even with a ticket.
#[test]
fn an_unknown_host_key_is_asked() {
    let r = Rig::new();
    r.save(0);
    let d = r.connection("a");
    let (code, screen) = on_terminal(r.ssh(&d, false), "(yes/no", "no\r");
    assert_eq!(code, Some(255));
    assert!(screen.contains("Host key verification failed"), "{screen}");
    assert_eq!(r.sent(), 0);
    assert!(d.join("ticket.1").exists());
}

/// The exact password reaches `ssh`; not a question of another login, and no other program.
#[test]
fn whom_the_password_is_given_to() {
    let r = Rig::new();
    r.save(0);
    let h = Path::new(HELPER);
    let d = r.connection("a");
    let other = "inktest-none@root@10.0.0.11@other.example's password: ";
    assert_eq!(r.printed(h, &d, other), "");
    // The ticket is changed to another machine: the item does not go along.
    fs::write(d.join("ticket.1"), format!("pam\n{LOGIN}\nother.example\n")).unwrap();
    assert_eq!(r.printed(h, &d, other), "");
    fs::write(d.join("ticket.1"), format!("pam\n{LOGIN}\n{PAM}\n")).unwrap();
    // Started by something that is not `ssh`.
    let mut c = Command::new(h);
    r.env(&mut c);
    c.arg(question()).env("INKTERM_CONNECT_DIR", &d);
    no_terminal(&mut c);
    let o = output(&mut c);
    assert!(o.stdout.is_empty() && !o.status.success());
    assert!(d.join("ticket.1").exists());

    assert_eq!(r.printed(h, &d, &question()), format!("{PASSWORD}\n"));
    assert_eq!(r.printed(h, &d, &question()), "", "a second time");
}

/// An update of the app keeps the helper's bytes and so its access; another build has none.
#[test]
fn access_follows_the_bytes() {
    let r = Rig::new();
    let app = r.path("New.app/Contents/MacOS");
    fs::create_dir_all(&app).unwrap();
    let (first, moved, rebuilt) = (r.path("helper"), app.join("helper"), r.path("rebuilt"));
    fs::copy(HELPER, &first).unwrap();
    fs::copy(HELPER, &rebuilt).unwrap();
    for (f, id) in [(&first, "test.askpass"), (&rebuilt, "test.askpass.other")] {
        ok(Command::new("/usr/bin/codesign")
            .args([
                "--force",
                "--sign",
                "-",
                "--options",
                "runtime",
                "--identifier",
                id,
            ])
            .arg(f));
    }
    fs::copy(&first, &moved).unwrap();
    let item = format!("v1\nuser=a\nhost=b\ntouch=0\npassword={PASSWORD}");
    assert_eq!(r.admin(&first, &["has", "x"], ""), Some(1));
    assert_eq!(r.admin(&first, &["set", "x"], &item), Some(0));
    assert_eq!(r.admin(&moved, &["has", "x"], ""), Some(0));
    assert_eq!(r.admin(&rebuilt, &["has", "x"], ""), Some(3));
    assert_eq!(r.admin(&moved, &["delete", "x"], ""), Some(0));
    assert_eq!(r.admin(&moved, &["has", "x"], ""), Some(1));
}

/// "Same as the gateway" behind a jump server: allowed for one more address, without the password.
#[test]
fn allow_another_server() {
    let r = Rig::new();
    let h = Path::new(HELPER);
    let item = format!("v1\nuser=ink\nhost=jump.example\ntouch=0\npassword={PASSWORD}");
    assert_eq!(r.admin(h, &["set", "jump"], &item), Some(0));
    let d = r.connection("a");
    let q = "ink@10.0.0.11's password: ";
    fs::write(d.join("ticket.2"), "jump\nink\n10.0.0.11\n").unwrap();
    assert_eq!(r.printed(h, &d, q), "");
    assert_eq!(r.admin(h, &["allow", "jump", "10.0.0.11"], ""), Some(0));
    assert_eq!(r.printed(h, &d, q), format!("{PASSWORD}\n"));
    for bad in [
        &["allow", "jump", "-x"][..],
        &["set", "../x"],
        &["show", "jump"],
        &[],
    ] {
        assert_eq!(r.admin(h, bad, ""), Some(2), "{bad:?}");
    }
}
