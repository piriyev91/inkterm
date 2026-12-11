//! T-SS-REAL (WP-SS3 part): a real `inkterm-mux` process, real PTYs, real Unix sockets, helper
//! client processes. Every test has its own `INKTERM_MUX_DIR` in a temp directory; servers and
//! leftover children are ended by pid, never by name. No model and no agent parts yet.
// Test code: a failed expectation is the failure (`clippy.toml` exempts unit tests only).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::common::*;
use inkterm_mux_proto::{ClientKind, Control, DataFrame, PaneEventKind};
use serde_json::json;

fn run_helper(name: &str, role: &str, sock: &Path, work: &Path, key: u64) -> String {
    let out = Command::new(std::env::current_exe().expect("current exe"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("MUX_TEST_ROLE", role)
        .env("MUX_TEST_SOCK", sock)
        .env("MUX_TEST_WORK", work)
        .env("MUX_TEST_KEY", key.to_string())
        .output()
        .expect("run helper");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "helper {name} failed:\n{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    text
}

fn result_field(text: &str, key: &str) -> String {
    text.lines()
        .find_map(|l| l.split_once("RESULT ").map(|(_, rest)| rest))
        .and_then(|l| {
            l.split_whitespace()
                .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
        })
        .unwrap_or_else(|| panic!("no {key} in helper output:\n{text}"))
        .to_owned()
}

/// Helper client process A: spawns a shell, sets a variable, prints a marker, starts `sleep`,
/// then exits (the process ends, its sockets close). Does nothing unless run by the test below.
#[test]
fn helper_a() {
    if std::env::var("MUX_TEST_ROLE").as_deref() != Ok("a") {
        return;
    }
    let (Ok(sock), Ok(work)) = (
        std::env::var("MUX_TEST_SOCK"),
        std::env::var("MUX_TEST_WORK"),
    ) else {
        return;
    };
    let mut ctl = Ctl::gui(Path::new(&sock));
    let key = ctl.spawn(shell(Path::new(&work)), 100, 30);
    let mut data = DataClient::subscribe(Path::new(&sock), key, 100, 30);
    data.input("VAR=hello42; echo MARK-$VAR; sleep 600 &\n");
    data.input("echo SHELLPID=$$ SLEEPPID=$!\n");
    assert!(data.pump_until(|c| find_number(&c.text(), "SLEEPPID=").is_some()));
    let text = data.text();
    println!(
        "RESULT key={key} shell={} sleep={}",
        find_number(&text, "SHELLPID=").expect("shell pid"),
        find_number(&text, "SLEEPPID=").expect("sleep pid"),
    );
}

/// Helper client process B: attaches to the pane A left, checks the replay and the variable.
#[test]
fn helper_b() {
    if std::env::var("MUX_TEST_ROLE").as_deref() != Ok("b") {
        return;
    }
    let (Ok(sock), Ok(key)) = (
        std::env::var("MUX_TEST_SOCK"),
        std::env::var("MUX_TEST_KEY"),
    ) else {
        return;
    };
    let Ok(key) = key.parse::<u64>() else { return };
    let (_ctl, server_pid) = Ctl::welcome(Path::new(&sock), ClientKind::Gui);
    let mut data = DataClient::subscribe(Path::new(&sock), key, 100, 30);
    assert!(data.pump_until(|c| c.live));
    let marker = data.text().contains("MARK-hello42");
    data.input("echo VAL=$VAR\n");
    let same = data.pump_until_text("VAL=hello42");
    data.input("echo SHELLPID=$$\n");
    assert!(data.pump_until(|c| find_number(&c.text(), "SHELLPID=").is_some()));
    let shell = find_number(&data.text(), "SHELLPID=").expect("pid");
    println!("RESULT marker={marker} same_shell={same} server={server_pid} shell={shell}");
}

#[test]
fn a_session_outlives_its_client_and_a_second_client_finds_it() {
    let td = TestDir::new();
    let work = td.scratch();
    let server = ServerProc::start(td.path(), &[]);
    let a = run_helper("mux_real::helper_a", "a", &td.sock(), &work, 0);
    let key: u64 = result_field(&a, "key").parse().expect("key");
    let shell_pid: u32 = result_field(&a, "shell").parse().expect("shell pid");
    let sleep_pid: u32 = result_field(&a, "sleep").parse().expect("sleep pid");

    // Client process A has exited: the server, the shell and the sleep are all still alive.
    assert!(alive(server.pid()), "server died with its client");
    assert!(alive(shell_pid), "shell died with its client");
    assert!(alive(sleep_pid), "sleep died with its client");

    let b = run_helper("mux_real::helper_b", "b", &td.sock(), &work, key);
    assert_eq!(
        result_field(&b, "marker"),
        "true",
        "replay lacks the marker:\n{b}"
    );
    assert_eq!(
        result_field(&b, "same_shell"),
        "true",
        "not the same shell:\n{b}"
    );
    assert_eq!(result_field(&b, "shell"), shell_pid.to_string());
    assert_eq!(result_field(&b, "server"), server.pid().to_string());
    kill_pid(sleep_pid);
}

#[test]
fn a_query_is_answered_while_no_client_is_attached() {
    // AC-2.1 detached_reply: the program asks for the cursor position after the only client has
    // gone; the answer comes from the server's engine.
    let td = TestDir::new();
    let work = td.scratch();
    let _server = ServerProc::start(td.path(), &[]);
    let reply = work.join("reply.bin");
    let script = format!(
        "sleep 1; stty raw -echo; printf '\\033[6n'; dd bs=1 count=6 2>/dev/null > '{}'; stty sane",
        reply.display()
    );
    {
        let mut ctl = Ctl::gui(&td.sock());
        ctl.spawn(sh(&script, &work), 80, 24);
    } // the client is gone
    assert!(
        wait_for(Duration::from_secs(20), || std::fs::read(&reply)
            .is_ok_and(|b| b.len() >= 6)),
        "the program never got an answer"
    );
    assert_eq!(std::fs::read(&reply).expect("reply"), b"\x1b[1;1R");
}

fn env_lines(sock: &Path) -> Vec<String> {
    let mut ctl = Ctl::gui(sock);
    let key = ctl.spawn(json!({ "command": ["/usr/bin/env"] }), 300, 60);
    let mut data = DataClient::subscribe(sock, key, 300, 60);
    data.pump_until_exit();
    let mut lines: Vec<String> = data
        .text()
        .lines()
        .map(|l| l.trim_end().to_owned())
        .filter(|l| !l.is_empty())
        .collect();
    lines.sort();
    lines
}

#[test]
fn env_isolation_a_polluted_client_and_a_minimal_one_give_the_same_pane_environment() {
    // AC-1.6: HERDR_PANE_ID, TMUX and FOO in the environment that starts the server reach no
    // pane; a second run from a minimal environment gives the same sorted pane environment apart
    // from INKTERM_PANE_ID and INKTERM_PANE_TOKEN.
    let td = TestDir::new();
    let polluted = {
        let mut server = ServerProc::start(
            td.path(),
            &[
                ("HERDR_PANE_ID", "p9"),
                ("HERDR_ENV", "1"),
                ("TMUX", "/tmp/tmux-1/default,1,0"),
                ("FOO", "bar"),
            ],
        );
        let lines = env_lines(&td.sock());
        // The pane ended and the client is gone: the server ends by itself.
        assert!(
            server
                .wait_exit(Duration::from_secs(5))
                .is_some_and(|s| s.success()),
            "server did not exit"
        );
        lines
    };
    let minimal = {
        let mut server = ServerProc::start(td.path(), &[("HOME", "/nonexistent-home")]);
        let lines = env_lines(&td.sock());
        assert!(
            server
                .wait_exit(Duration::from_secs(5))
                .is_some_and(|s| s.success()),
            "server did not exit"
        );
        lines
    };
    for lines in [&polluted, &minimal] {
        for forbidden in ["HERDR_", "TMUX", "FOO=", "INKTERM_MUX_DIR"] {
            assert!(
                !lines.iter().any(|l| l.starts_with(forbidden)),
                "{forbidden} leaked into a pane:\n{lines:#?}"
            );
        }
        assert!(
            lines.contains(&"PATH=/usr/bin:/bin:/usr/sbin:/sbin".to_owned()),
            "{lines:#?}"
        );
        assert!(lines.contains(&"TERM_PROGRAM=Inkterm".to_owned()));
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("HOME=/") && !l.contains("nonexistent")),
            "HOME is the account's"
        );
        let token = lines
            .iter()
            .find_map(|l| l.strip_prefix("INKTERM_PANE_TOKEN="))
            .expect("token");
        assert_eq!(token.len(), 32);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("INKTERM_MUX_SOCKET=") && l.ends_with("mux.sock"))
        );
    }
    let strip = |v: &[String]| -> Vec<String> {
        v.iter()
            // The second server continues the first one's keys (state file, D-SS-31), so the
            // pane id differs too; AC-1.6 exempts both.
            .filter(|l| !l.starts_with("INKTERM_PANE_TOKEN=") && !l.starts_with("INKTERM_PANE_ID="))
            .cloned()
            .collect()
    };
    assert_eq!(
        strip(&polluted),
        strip(&minimal),
        "pane environments differ"
    );
}

#[test]
fn killing_a_pane_ends_its_shell_and_an_empty_server_exits_and_removes_its_socket() {
    // Pane.Kill ends the shell; AC-1.3: with no client and no live pane the server ends within
    // 1 s and removes mux.sock (mux.lock may stay).
    let td = TestDir::new();
    let work = td.scratch();
    let mut server = ServerProc::start(td.path(), &[]);
    let mut ctl = Ctl::gui(&td.sock());
    let key = ctl.spawn(shell(&work), 80, 24);
    let mut data = DataClient::subscribe(&td.sock(), key, 80, 24);
    data.input("echo SHELLPID=$$\n");
    assert!(data.pump_until(|c| find_number(&c.text(), "SHELLPID=").is_some()));
    let shell_pid = find_number(&data.text(), "SHELLPID=").expect("pid");
    assert!(alive(shell_pid));

    let reply = ctl.request(|id| Control::PaneKill {
        id,
        keys: vec![key],
    });
    assert!(matches!(reply, Control::Ok { .. }), "{reply:?}");
    assert!(
        wait_for(Duration::from_secs(5), || !alive(shell_pid)),
        "the shell survived Pane.Kill"
    );
    // The data connection says so and closes.
    assert!(data.pump_until(|c| c.exit.is_some()));
    // D-SS-74.6: after the Exit of a killed pane the server closes the data connection.
    assert!(
        data.next_frame().is_none(),
        "the data connection of a killed pane stayed open"
    );
    let again = ctl.request(|id| Control::PaneKill {
        id,
        keys: vec![key],
    });
    assert!(
        matches!(again, Control::Err { ref code, .. } if code == "no_such_pane"),
        "{again:?}"
    );

    assert!(alive(server.pid()), "the server must wait for its client");
    drop(data);
    drop(ctl);
    let status = server
        .wait_exit(Duration::from_secs(1))
        .expect("server did not exit within 1 s");
    assert!(status.success());
    assert!(!td.sock().exists(), "mux.sock was left behind");
    assert!(td.path().join("mux.lock").exists());
}

#[test]
fn a_child_that_exits_is_reported_and_the_server_ends_when_the_client_leaves() {
    let td = TestDir::new();
    let work = td.scratch();
    let mut server = ServerProc::start(td.path(), &[]);
    let mut ctl = Ctl::gui(&td.sock());
    let key = ctl.spawn(sh("echo bye; exit 3", &work), 80, 24);
    let mut data = DataClient::subscribe(&td.sock(), key, 80, 24);
    let status = data.pump_until_exit();
    assert_eq!(status.code, Some(3));
    assert!(data.text().contains("bye"));
    let event = ctl.wait_event(|e| matches!(e, PaneEventKind::Exit { .. }));
    assert!(matches!(event, PaneEventKind::Exit { status } if status.code == Some(3)));
    // A dead pane is held while a client is connected.
    assert!(alive(server.pid()));
    drop(data);
    drop(ctl);
    assert!(
        server
            .wait_exit(Duration::from_secs(1))
            .is_some_and(|s| s.success())
    );
    assert!(!td.sock().exists());
}

#[test]
fn two_concurrent_starts_leave_exactly_one_server() {
    // AC-1.2.
    let td = TestDir::new();
    let spawn = || {
        Command::new(env!("CARGO_BIN_EXE_inkterm-mux"))
            .env_clear()
            .env("INKTERM_MUX_DIR", td.path())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn")
    };
    let mut a = spawn();
    let mut b = spawn();
    wait_for_socket(&td.sock());
    // Whichever lost exits with status 0 at once.
    assert!(wait_for(Duration::from_secs(5), || a
        .try_wait()
        .ok()
        .flatten()
        .is_some()
        || b.try_wait().ok().flatten().is_some()));
    let (winner, loser) = if a.try_wait().ok().flatten().is_some() {
        (&mut b, &mut a)
    } else {
        (&mut a, &mut b)
    };
    assert!(
        loser.wait().expect("wait").success(),
        "the second start must exit 0"
    );
    assert!(
        winner.try_wait().expect("try_wait").is_none(),
        "exactly one server must stay"
    );
    assert_eq!(Ctl::welcome(&td.sock(), ClientKind::Gui).1, winner.id());
    let _ = winner.kill();
    let _ = winner.wait();
}

#[test]
fn a_disjoint_protocol_range_gets_refuse_and_nothing_else() {
    // AC-3.5.
    let td = TestDir::new();
    let _server = ServerProc::start(td.path(), &[]);
    let mut c = Ctl::connect(&td.sock());
    c.send(&Control::Hello {
        proto_min: 7,
        proto_max: 9,
        build: "future".into(),
        kind: ClientKind::Gui,
    });
    match c.recv() {
        Some(Control::Refuse {
            reason,
            proto_min,
            proto_max,
        }) => {
            assert_eq!(reason, "no_common_protocol");
            assert_eq!((proto_min, proto_max), (1, 1));
        }
        other => panic!("expected Refuse, got {other:?}"),
    }
    assert!(c.recv().is_none(), "something followed the Refuse");
}

#[test]
fn the_newest_gui_takes_over_and_every_pane_keeps_running() {
    // AC-3.6: the first GUI (which does not even read) gets Bye { replaced } and is cut off; the
    // pane's pid is unchanged and the second client's replay shows it.
    let td = TestDir::new();
    let work = td.scratch();
    let server = ServerProc::start(td.path(), &[]);
    let mut first = Ctl::gui(&td.sock());
    let key = first.spawn(shell(&work), 80, 24);
    let mut d1 = DataClient::subscribe(&td.sock(), key, 80, 24);
    d1.input("echo SHELLPID=$$\n");
    assert!(d1.pump_until(|c| find_number(&c.text(), "SHELLPID=").is_some()));
    let pid = find_number(&d1.text(), "SHELLPID=").expect("pid");

    // `first` stays silent, as a stopped process would.
    let (second, server_pid) = Ctl::welcome(&td.sock(), ClientKind::Gui);
    assert_eq!(server_pid, server.pid());
    assert!(matches!(first.recv_reply(), Some(Control::Bye { reason }) if reason == "replaced"));
    assert!(
        first.recv_reply().is_none(),
        "the old control connection must be closed"
    );
    assert!(
        !d1.pump_until(|_| false),
        "the old data connection must be closed"
    );

    assert!(alive(pid), "the takeover ended a pane");
    let mut d2 = DataClient::subscribe(&td.sock(), key, 80, 24);
    assert!(
        d2.pump_until_text(&format!("SHELLPID={pid}")),
        "the replay does not show the old pane"
    );
    d2.input("echo AGAIN=$$\n");
    assert!(d2.pump_until(|c| find_number(&c.text(), "AGAIN=") == Some(pid)));
    drop(second);
}

#[test]
fn a_bad_working_directory_is_a_fault_and_the_server_keeps_serving() {
    // AC-3.7 (the cwd part; an injected spawn failure is in `inproc.rs`).
    let td = TestDir::new();
    let work = td.scratch();
    let _server = ServerProc::start(td.path(), &[]);
    let mut ctl = Ctl::gui(&td.sock());
    let reply = ctl.spawn_raw(
        json!({ "command": ["/bin/sh"], "cwd": "/definitely/not/a/folder" }),
        &[],
        80,
        24,
    );
    assert!(matches!(reply, Control::Ok { .. }), "{reply:?}");
    assert!(ctl.pushed.is_empty(), "the Fault arrived before the Ok");
    let event = ctl.wait_event(|e| matches!(e, PaneEventKind::Fault { .. }));
    assert!(matches!(event, PaneEventKind::Fault { code } if code == "bad_cwd"));
    // Still alive and useful.
    let key = ctl.spawn(sh("echo still-here", &work), 80, 24);
    let mut data = DataClient::subscribe(&td.sock(), key, 80, 24);
    assert!(data.pump_until_text("still-here"));
}

#[test]
fn sigterm_hangs_up_every_pane_tells_the_client_and_removes_the_socket() {
    let td = TestDir::new();
    let work = td.scratch();
    let mut server = ServerProc::start(td.path(), &[]);
    let mut ctl = Ctl::gui(&td.sock());
    let key = ctl.spawn(shell(&work), 80, 24);
    let mut data = DataClient::subscribe(&td.sock(), key, 80, 24);
    data.input("echo SHELLPID=$$\n");
    assert!(data.pump_until(|c| find_number(&c.text(), "SHELLPID=").is_some()));
    let pid = find_number(&data.text(), "SHELLPID=").expect("pid");

    rustix::process::kill_process(
        rustix::process::Pid::from_raw(i32::try_from(server.pid()).expect("pid")).expect("pid"),
        rustix::process::Signal::TERM,
    )
    .expect("kill");
    assert!(matches!(ctl.recv_reply(), Some(Control::Bye { reason }) if reason == "shutdown"));
    assert!(
        server
            .wait_exit(Duration::from_secs(5))
            .is_some_and(|s| s.success())
    );
    assert!(
        wait_for(Duration::from_secs(5), || !alive(pid)),
        "the pane survived SIGTERM"
    );
    assert!(!td.sock().exists());
}

#[test]
fn sighup_and_a_broken_pipe_do_not_end_the_server() {
    let td = TestDir::new();
    let work = td.scratch();
    let server = ServerProc::start(td.path(), &[]);
    let mut ctl = Ctl::gui(&td.sock());
    let key = ctl.spawn(shell(&work), 80, 24);
    rustix::process::kill_process(
        rustix::process::Pid::from_raw(i32::try_from(server.pid()).expect("pid")).expect("pid"),
        rustix::process::Signal::HUP,
    )
    .expect("kill");
    // A client that vanishes in the middle of a write (EPIPE / SIGPIPE).
    {
        let mut d = DataClient::subscribe(&td.sock(), key, 80, 24);
        d.input("seq 1 20000\n");
        d.pump_until(|c| c.live);
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(alive(server.pid()));
    let mut again = DataClient::subscribe(&td.sock(), key, 80, 24);
    assert!(again.pump_until(|c| c.live));
}

#[test]
fn a_pane_shell_holds_no_server_file_and_no_other_panes_pty() {
    // AC-5.4: lsof of a pane's shell shows no mux.sock, no mux.lock and only its own tty.
    let td = TestDir::new();
    let work = td.scratch();
    let _server = ServerProc::start(td.path(), &[]);
    let mut ctl = Ctl::gui(&td.sock());
    let k1 = ctl.spawn(shell(&work), 200, 40);
    let k2 = ctl.spawn(shell(&work), 200, 40);
    for key in [k2, k1] {
        let mut d = DataClient::subscribe(&td.sock(), key, 200, 40);
        d.input("echo OPEN-ALL=$(lsof -p $$ -Fn 2>/dev/null | wc -l | tr -d ' ')\n");
        d.input("echo OPEN-MUX=$(lsof -p $$ -Fn 2>/dev/null | grep -c 'mux\\.')\n");
        d.input("echo OPEN-TTYS=$(lsof -p $$ -Fn 2>/dev/null | grep -o '/dev/ttys[0-9]*' | sort -u | wc -l | tr -d ' ')\n");
        assert!(
            d.pump_until(|c| find_number(&c.text(), "OPEN-TTYS=").is_some()),
            "{}",
            d.text()
        );
        let text = d.text();
        assert!(
            find_number(&text, "OPEN-ALL=").is_some_and(|n| n > 3),
            "lsof printed nothing:\n{text}"
        );
        assert_eq!(find_number(&text, "OPEN-MUX="), Some(0), "{text}");
        assert_eq!(find_number(&text, "OPEN-TTYS="), Some(1), "{text}");
    }
}

#[test]
fn a_data_frame_other_than_the_documented_ones_closes_only_that_connection() {
    let td = TestDir::new();
    let work = td.scratch();
    let _server = ServerProc::start(td.path(), &[]);
    let mut ctl = Ctl::gui(&td.sock());
    let key = ctl.spawn(shell(&work), 80, 24);
    let mut good = DataClient::subscribe(&td.sock(), key, 80, 24);
    let mut bad = DataClient::subscribe(&td.sock(), key, 80, 24);
    assert!(bad.pump_until(|c| c.live));
    bad.send(&DataFrame::Live); // a server-to-client frame
    assert!(bad.next_frame().is_none() || bad.next_frame().is_none());
    good.input("echo ok-after-bad\n");
    assert!(good.pump_until_text("ok-after-bad"));
}

#[test]
fn a_server_with_no_client_and_no_pane_exits_after_the_idle_grace() {
    // D-SS-74 (grace shortened through the test-only variable).
    let td = TestDir::new();
    let mut server = ServerProc::start(td.path(), &[("INKTERM_MUX_IDLE_GRACE_MS", "400")]);
    let started = std::time::Instant::now();
    let status = server
        .wait_exit(Duration::from_secs(10))
        .expect("server did not exit");
    assert!(status.success());
    assert!(started.elapsed() >= Duration::from_millis(100));
    assert!(!td.sock().exists());
    // With a client connected the grace does not apply.
    let mut busy = ServerProc::start(td.path(), &[("INKTERM_MUX_IDLE_GRACE_MS", "300")]);
    let _ctl = Ctl::gui(&td.sock());
    std::thread::sleep(Duration::from_millis(900));
    assert!(
        alive(busy.pid()),
        "the grace ended a server that has a client"
    );
    assert!(busy.wait_exit(Duration::from_millis(1)).is_none());
}

fn thread_count(pid: u32) -> usize {
    let out = Command::new("/bin/ps")
        .args(["-M", "-p", &pid.to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .count()
        .saturating_sub(1)
}

#[test]
fn many_probe_connections_do_not_grow_threads_and_the_idle_deadline_moves() {
    // D-SS-74.8: one timer thread, one deadline. 150 connect-and-leave cycles add no thread, and
    // each one pushes the deadline out (grace 1.5 s): the server outlives the last probe by the
    // grace, not the first.
    let td = TestDir::new();
    let mut server = ServerProc::start(td.path(), &[("INKTERM_MUX_IDLE_GRACE_MS", "1500")]);
    let before = thread_count(server.pid());
    assert!(before > 0, "ps -M showed no threads");
    let first = std::time::Instant::now();
    for _ in 0..150 {
        drop(std::os::unix::net::UnixStream::connect(td.sock()).expect("probe"));
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(100));
    let after = thread_count(server.pid());
    assert!(after <= before + 3, "threads grew from {before} to {after}");
    let last_probe = std::time::Instant::now();
    assert!(alive(server.pid()));
    let status = server
        .wait_exit(Duration::from_secs(10))
        .expect("no idle exit");
    assert!(status.success());
    // Measured from the last probe (about 1.5 s), not from the start of the run.
    assert!(
        last_probe.elapsed() >= Duration::from_millis(900),
        "exited early"
    );
    assert!(first.elapsed() > Duration::from_millis(1500));
}

#[test]
fn killing_a_pane_that_already_exited_closes_its_data_connection() {
    // Review F1: the writer had already sent Exit, so the later kill must still end the stream.
    let td = TestDir::new();
    let work = td.scratch();
    let _server = ServerProc::start(td.path(), &[]);
    let mut ctl = Ctl::gui(&td.sock());
    let key = ctl.spawn(sh("echo gone", &work), 80, 24);
    let mut data = DataClient::subscribe(&td.sock(), key, 80, 24);
    assert_eq!(data.pump_until_exit().code, Some(0));
    let reply = ctl.request(|id| Control::PaneKill {
        id,
        keys: vec![key],
    });
    assert!(matches!(reply, Control::Ok { .. }), "{reply:?}");
    assert!(
        !data.pump_until(|_| false),
        "the data connection of a pane killed after its exit stayed open"
    );
}
