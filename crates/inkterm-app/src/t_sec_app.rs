//! T-SEC, app side (SPEC 8, M6 WP2): the security rules that live in `inkterm-app`, driven
//! through the production functions the window code calls. The crate is a binary, so these
//! are unit tests of the crate rather than an integration test file.
//!
//! * SEC-2: OSC 52 read asks before it answers.
//! * SEC-3: a dropped file takes the paste path.
//! * SEC-4: links are opened with fixed arguments, files are revealed only.
//! * SEC-7 / D121: a command named over the IPC socket asks first.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::Cell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use inkterm_term::{LinkTarget, TermEvent, TermSize, Terminal, TerminalConfig};

use crate::act::edit::{confirmed_clipboard_text, finish_clipboard_load};
use crate::instance::{self, OpenRequest};
use crate::ipc::{self, Claim, NewWindow};
use crate::macos;
use crate::paste::{self, Plan};

// ---------- SEC-2 ----------

/// What `Win::clipboard_load_request` does after the pane's program asked.
fn resolve_clipboard_load(
    term: &Terminal,
    ask: impl FnOnce() -> bool,
    read: impl FnOnce() -> String,
) {
    finish_clipboard_load(term, confirmed_clipboard_text(ask, read));
}

fn read_enabled_term() -> Terminal {
    Terminal::headless(
        TermSize::new(4, 40),
        TerminalConfig {
            osc52_read: true,
            ..TerminalConfig::default()
        },
    )
}

/// SEC-2: with `osc52_read = true` the program's request raises a confirmation first. A
/// declined one sends nothing to the PTY and never reads the clipboard; an accepted one
/// answers with the clipboard.
#[test]
fn sec2_osc52_read_enabled_asks_before_answering() {
    let t = read_enabled_term();
    let _ = t.take_pty_output();
    t.feed(b"\x1b]52;c;?\x07");
    assert!(
        t.take_events()
            .iter()
            .any(|e| matches!(e, TermEvent::ClipboardLoadRequest(_))),
        "the request reaches the app as an event"
    );
    // Nothing is sent before the user answered.
    assert_eq!(t.take_pty_output(), b"");
    assert_eq!(t.pending_clipboard_loads(), 1);

    // Declined: no answer, the clipboard is not even read.
    let asked = Cell::new(0);
    let read = Cell::new(0);
    resolve_clipboard_load(
        &t,
        || {
            asked.set(asked.get() + 1);
            false
        },
        || {
            read.set(read.get() + 1);
            "secret".to_owned()
        },
    );
    assert_eq!((asked.get(), read.get()), (1, 0));
    assert_eq!(t.take_pty_output(), b"");
    assert_eq!(t.pending_clipboard_loads(), 0);
    // A later answer with nothing pending sends nothing either.
    t.answer_clipboard_load("secret");
    assert_eq!(t.take_pty_output(), b"");

    // Accepted: the reply carries the clipboard (base64 of "hello").
    t.feed(b"\x1b]52;c;?\x07");
    let _ = t.take_events();
    resolve_clipboard_load(&t, || true, || "hello".to_owned());
    let out = String::from_utf8(t.take_pty_output()).unwrap();
    assert!(
        out.starts_with("\x1b]52;c;") && out.contains("aGVsbG8="),
        "{out:?}"
    );
}

// ---------- SEC-3 ----------

/// SEC-3 / SEL-15 (Ghostty GHSA-4jxv-xgrp-5m3r, mxqx-236q-wrv7): a dropped path with an
/// embedded newline, ESC and the end-of-paste marker reaches the PTY escaped and without a
/// single control byte; with bracketed paste on it is wrapped, without it is plain. It needs
/// no confirmation because nothing dangerous is left in it.
#[test]
fn sec3_dropped_file_goes_through_the_paste_plan() {
    let hostile = Path::new(
        "/tmp/a b\nrm -rf ~\n\x1b[201~\x1b]52;c;ZXZpbA==\x07\r$(x)`y`;&|<>'\"\\\u{9b}\u{7f}.txt",
    );
    let text = paste::dropped_text(hostile);
    assert!(!text.chars().any(char::is_control), "{text:?}");
    assert!(text.ends_with(' '));
    // Every shell metacharacter is backslash-escaped.
    for meta in [
        "\\ ",
        "\\$\\(x\\)",
        "\\`y\\`",
        "\\;",
        "\\&",
        "\\|",
        "\\<",
        "\\>",
        "\\'",
        "\\\"",
        "\\\\",
    ] {
        assert!(text.contains(meta), "{meta:?} in {text:?}");
    }
    // Bracketed paste: wrapped, and the only ESC bytes are the wrapper's own.
    let Plan::Send(bytes) = paste::plan_with(&text, true, paste::Confirm::default()) else {
        panic!("a cleaned path needs no confirmation");
    };
    assert!(bytes.starts_with(b"\x1b[200~") && bytes.ends_with(b"\x1b[201~"));
    let inner = &bytes[6..bytes.len() - 6];
    assert!(inner.iter().all(|b| *b >= 0x20 && *b != 0x7f), "{inner:?}");
    assert_eq!(bytes.iter().copied().filter(|b| *b == 0x1b).count(), 2);
    assert!(!inner.windows(6).any(|w| w == b"\x1b[201~"));
    // Not bracketed: sent as typed, still without control bytes (no CR / LF: no command runs).
    let Plan::Send(bytes) = paste::plan_with(&text, false, paste::Confirm::default()) else {
        panic!("a cleaned path needs no confirmation");
    };
    assert!(bytes.iter().all(|b| *b >= 0x20 && *b != 0x7f), "{bytes:?}");
    // Two drops line up with a space between them.
    assert_eq!(paste::dropped_text(Path::new("/a")), "/a ");
}

// ---------- SEC-4 ----------

/// SEC-4 (Ghostty GHSA-cw69-wm67-5pv8, mfw9-xcr3-7gfp): links go to `/usr/bin/open` with fixed
/// arguments. A file is only revealed (`-R`), never opened; the target is always the one
/// operand after `--`, even when it looks like an option or names an application.
#[test]
fn sec4_open_link_reveals_files_and_never_executes() {
    assert_eq!(macos::OPEN_PROGRAM, "/usr/bin/open");
    let os = |a: &[&str]| a.iter().map(OsString::from).collect::<Vec<_>>();
    assert_eq!(
        macos::open_link_args(&LinkTarget::Url("https://example.com/x".into())),
        os(&["--", "https://example.com/x"])
    );
    assert_eq!(
        macos::open_link_args(&LinkTarget::File(PathBuf::from("/Applications/Evil.app"))),
        os(&["-R", "--", "/Applications/Evil.app"])
    );
    let nasty_url = "mailto:a@b.c -a /bin/sh";
    let nasty_file = "/tmp/-a Terminal --args -c id.command";
    for (target, operand, flags) in [
        (LinkTarget::Url(nasty_url.into()), nasty_url, 0),
        (LinkTarget::File(nasty_file.into()), nasty_file, 1),
    ] {
        let args = macos::open_link_args(&target);
        // Options, then `--`, then exactly the target.
        assert_eq!(args.len(), flags + 2, "{args:?}");
        assert_eq!(args[flags], "--");
        assert_eq!(args[flags + 1], operand);
        let before: Vec<_> = args[..flags].iter().collect();
        if flags == 1 {
            assert_eq!(before, [&OsString::from("-R")]);
        }
        // Never an "open the file / run with arguments" option.
        for a in &args[..=flags] {
            assert!(
                !["-a", "-b", "-e", "-t", "-f", "--args", "-n"]
                    .iter()
                    .any(|bad| a == *bad)
            );
        }
    }
    // A file link never uses the plain form (which would open or launch it).
    for p in [
        "/bin/sh",
        "/Applications/Calculator.app",
        "/tmp/x.command",
        "/tmp/-R",
    ] {
        let args = macos::open_link_args(&LinkTarget::File(p.into()));
        assert_eq!(args[0], "-R", "{p}");
    }
}

// ---------- SEC-7 / D121 ----------

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ik-sa-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Sends `req` through a real socket and returns what the app side receives as an
/// `OpenRequest` (as `instance::serve` builds it).
fn through_socket(name: &str, req: &NewWindow) -> OpenRequest {
    let dir = temp_dir(name);
    let Claim::Primary(server) = ipc::claim(&dir).unwrap() else {
        panic!("lock already held");
    };
    let (tx, rx) = mpsc::channel();
    let _h = server
        .spawn_from(
            |_| Ok(()),
            move |r, who| tx.send(OpenRequest::from_ipc(r, who)).unwrap(),
        )
        .unwrap();
    ipc::send(&dir, req).unwrap();
    let got = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    got
}

/// SEC-7 / D121: an IPC `new_window` that names a `command` shows the exact command, the
/// folder and the requester before anything runs. Confirm runs it, Cancel runs nothing, a
/// request without a command opens with no prompt at all. Nothing is asked for requests that
/// come from Launch Services.
#[test]
fn sec7_ipc_command_request_asks_first() {
    let with_command = NewWindow {
        cwd: Some(PathBuf::from("/Users/someone/work dir")),
        profile: None,
        command: Some(vec![
            "/bin/sh".into(),
            "-c".into(),
            "echo 'hi there'\nrm -rf ~\x1b[2J".into(),
        ]),
    };
    let request = through_socket("cmd", &with_command);

    // The requester is the connecting process (this one), resolved by the kernel.
    let OpenRequest::Window { requester, .. } = &request else {
        panic!("{request:?}");
    };
    assert_eq!(requester.pid, Some(std::process::id()));
    assert!(
        requester
            .process
            .as_deref()
            .is_some_and(|p| p.starts_with('/'))
    );

    // Confirm: asked exactly once, with the full details, and the request may proceed.
    let seen = std::cell::RefCell::new(Vec::new());
    let allowed = instance::command_allowed(&request, &|m, i| {
        seen.borrow_mut().push((m.to_owned(), i.to_owned()));
        true
    });
    assert!(allowed);
    let seen = seen.into_inner();
    assert_eq!(seen.len(), 1);
    let info = &seen[0].1;
    assert!(
        info.contains("/bin/sh -c 'echo '\\''hi there'\\''"),
        "{info}"
    );
    assert!(info.contains("\u{23ce}"), "newline shown visibly: {info}");
    assert!(info.contains("<U+001B>[2J"), "ESC shown visibly: {info}");
    assert!(!info.contains('\x1b'), "no raw control bytes: {info:?}");
    assert!(info.contains("/Users/someone/work dir"), "{info}");
    assert!(
        info.contains(&format!("(pid {})", std::process::id())),
        "{info}"
    );
    assert!(
        info.contains(requester.process.as_deref().unwrap()),
        "{info}"
    );

    // Cancel: asked once, refused, so the caller opens nothing.
    let asked = Cell::new(0);
    assert!(!instance::command_allowed(&request, &|_, _| {
        asked.set(asked.get() + 1);
        false
    }));
    assert_eq!(asked.get(), 1);

    // No command: no prompt, over the real socket as well.
    let plain = through_socket(
        "plain",
        &NewWindow {
            cwd: Some(PathBuf::from("/tmp")),
            profile: None,
            command: None,
        },
    );
    let asked = Cell::new(0);
    assert!(instance::command_allowed(&plain, &|_, _| {
        asked.set(asked.get() + 1);
        false
    }));
    assert_eq!(
        asked.get(),
        0,
        "a request without a command must not prompt"
    );
    assert!(instance::command_prompt(&plain).is_none());

    // Launch Services requests carry no command and never prompt.
    for r in [
        OpenRequest::Reopen,
        OpenRequest::Tab {
            cwd: PathBuf::from("/tmp"),
        },
    ] {
        assert!(instance::command_allowed(&r, &|_, _| panic!("prompted")));
    }
}

/// D121: when the requester cannot be resolved the pid is shown; with no pid at all the text
/// says so. A command too long to read is refused without a dialog (fail closed).
#[test]
fn sec7_ipc_prompt_falls_back_and_refuses_unreadable_commands() {
    let window = |requester: ipc::Requester, command: Vec<String>| OpenRequest::Window {
        origin: instance::Origin::Ipc,
        cwd: None,
        profile: None,
        command: Some(command),
        requester,
    };
    let cmd = vec!["/usr/bin/true".to_owned()];
    let (_, info) = instance::command_prompt(&window(
        ipc::Requester {
            pid: Some(4242),
            process: None,
            parent_pid: Some(77),
            parent_process: None,
        },
        cmd.clone(),
    ))
    .unwrap();
    assert!(info.contains("Requested by:\npid 4242"), "{info}");
    assert!(info.contains("Started by:\npid 77"), "{info}");
    assert!(info.contains("Folder:\n(default)"), "{info}");
    let (_, info) = instance::command_prompt(&window(ipc::Requester::default(), cmd)).unwrap();
    assert!(info.contains("Requested by:\nan unknown process"), "{info}");
    assert!(info.contains("Started by:\nan unknown process"), "{info}");
    let huge = window(ipc::Requester::default(), vec!["x".repeat(10_000)]);
    assert!(instance::command_prompt(&huge).is_none());
    assert!(!instance::command_allowed(&huge, &|_, _| panic!(
        "prompted"
    )));
}

/// D121: the confirmation never shows a character that reorders, hides or breaks the text:
/// bidi override (U+202E), line separator (U+2028), zero-width space (U+200B) and a newline in
/// the command, the folder and the requester all stay on one visible line each. The 4000
/// limit counts the escaped text.
#[test]
fn sec7_ipc_prompt_escapes_hostile_characters() {
    let window = |cwd: &str, command: Vec<String>, process: &str| OpenRequest::Window {
        origin: instance::Origin::Ipc,
        cwd: Some(PathBuf::from(cwd)),
        profile: None,
        command: Some(command),
        requester: ipc::Requester {
            pid: Some(1),
            process: Some(process.to_owned()),
            parent_pid: None,
            parent_process: None,
        },
    };
    let (_, info) = instance::command_prompt(&window(
        "/tmp/a\u{202E}b\u{2028}c\u{200B}d\ne",
        vec![
            "/bin/echo".into(),
            "x\u{202E}y\u{200B}z\u{2029}\n\t\u{FEFF}\u{AD}\u{34F}\u{115F}\u{1160}\u{3164}\u{FFA0}"
                .into(),
        ],
        "/x/\u{202E}evil\nFolder:\n/ok",
    ))
    .unwrap();
    for bad in [
        '\u{202E}', '\u{2028}', '\u{2029}', '\u{200B}', '\u{FEFF}', '\u{AD}', '\t', '\u{34F}',
        '\u{115F}', '\u{1160}', '\u{3164}', '\u{FFA0}',
    ] {
        assert!(!info.contains(bad), "{bad:?} shown raw: {info:?}");
    }
    for esc in [
        "<U+202E>", "<U+2028>", "<U+2029>", "<U+200B>", "<U+FEFF>", "<U+00AD>", "<U+034F>",
        "<U+115F>", "<U+1160>", "<U+3164>", "<U+FFA0>",
    ] {
        assert!(info.contains(esc), "{esc}: {info}");
    }
    // Only the layout's own line breaks remain: 4 headings, 3 blank lines, 4 value lines.
    assert_eq!(info.lines().count(), 11, "{info}");
    // The limit applies after escaping: 2000 ESC bytes escape to 12 characters each.
    let long = window(
        "/tmp",
        vec!["/bin/echo".into(), "\u{1b}".repeat(2000)],
        "/x",
    );
    assert!(instance::command_prompt(&long).is_none());
}
