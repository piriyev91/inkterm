//! Process entry: environment, directory, signals, serve.

use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::dir::{LOG_NAME, resolve_dir};
use crate::env::{allow_list, launchd_getenv};
use crate::server::{Config, Start, StopReason, start};
use crate::state::StatePaths;
use crate::sys;

/// Only no argument (a foreground server, the tests) and `--detach` start a server; any other
/// argument must never start one in the user's directory by accident. `Some` is the exit code
/// of a run that is not a server: `--version`, or the usage (2).
fn not_a_server(args: &[std::ffi::OsString]) -> Option<ExitCode> {
    match args.first().and_then(|a| a.to_str()) {
        None | Some("--detach") if args.len() <= 1 => None,
        Some("--version") if args.len() == 1 => {
            println!("inkterm-mux {}", crate::server::BUILD);
            Some(ExitCode::SUCCESS)
        }
        _ => {
            eprintln!(
                "usage: inkterm-mux [--detach | --version]\n(the Inkterm session server; Inkterm starts it)"
            );
            Some(ExitCode::from(2))
        }
    }
}

/// Test only, debug builds: play a server of an older protocol (WP-SS10). Read before the
/// environment is cleared.
fn test_proto() {
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var("INKTERM_MUX_TEST_PROTO")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
    {
        crate::server::set_test_proto(p);
    }
}

/// Runs the server in this process: exit 0 when another server already runs or after a clean
/// stop, 1 when it cannot start.
///
/// Call it first thing in `main`, before any thread exists: it replaces the process
/// environment (D-SS-46).
#[must_use]
pub fn run_main() -> ExitCode {
    // The note shim (D-SS-49) is this binary too; it never becomes a server.
    if crate::agent::is_shim_invocation(&std::env::args_os().collect::<Vec<_>>()) {
        return crate::agent::shim_main();
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(code) = not_a_server(&args) {
        return code;
    }
    // `--detach`: started by a GUI (D-SS-2, D-SS-56); the parent of this fork reports to it.
    let ready = if args.first().is_some_and(|a| a == "--detach") {
        match sys::detach() {
            Ok(w) => Some(w),
            Err(e) => {
                eprintln!("inkterm-mux: detach: {e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    let uid = sys::own_uid();
    // Read before the environment is cleared; never forwarded to a pane.
    let override_dir = std::env::var_os("INKTERM_MUX_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    // Test only: shortens the idle grace (D-SS-74). Read before the environment is cleared.
    let idle_grace = std::env::var("INKTERM_MUX_IDLE_GRACE_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(
            crate::server::DEFAULT_IDLE_GRACE,
            std::time::Duration::from_millis,
        );
    test_proto();
    let Some(account) = sys::account(uid) else {
        eprintln!("inkterm-mux: no account record for uid {uid}");
        return ExitCode::FAILURE;
    };
    let tmp = sys::user_temp_dir();
    let vars = allow_list(&account, uid, tmp.as_deref(), &launchd_getenv);
    // Still single-threaded here (see `replace_environment_once`).
    sys::replace_environment_once(&vars);
    let _ = sys::raise_nofile_limit();
    // Handlers before `start`: no window in which SIGTERM / SIGHUP have their default action.
    let signals = sys::install_signal_handlers();

    let overridden = override_dir.is_some();
    let dir = match resolve_dir(override_dir, &account.home, tmp.as_deref(), uid) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("inkterm-mux: {e}");
            return ExitCode::FAILURE;
        }
    };
    // D-SS-28: `~/Library/Logs/Inkterm/mux.log`; with an overridden directory (tests) the log
    // stays inside it, so a test never writes into the real user's folders.
    let log_path = if overridden {
        dir.join(LOG_NAME)
    } else {
        account.home.join("Library/Logs/Inkterm").join(LOG_NAME)
    };
    // The default directory imports the monolithic file beside it once (D-SS-61); an
    // overridden or temp-dir server imports nothing.
    let state = StatePaths::for_dir(&dir, !overridden && dir.ends_with("Inkterm/mux"));
    let config = Config {
        dir,
        allowed_uid: uid,
        idle_grace,
        log_path: Some(log_path),
        spawner: None,
        state: Some(state),
    };
    let started = start(config);
    // Serving (the socket is bound) or another server serves: the GUI may connect now.
    if started.is_ok()
        && let Some(w) = ready
    {
        sys::report_ready(w);
    }
    let handle = match started {
        Ok(Start::Running) => return ExitCode::SUCCESS,
        Ok(Start::Started(h)) => h,
        Err(e) => {
            eprintln!("inkterm-mux: {e}");
            return ExitCode::FAILURE;
        }
    };
    match signals {
        Ok(mut signals) => {
            let inner = handle.shutdown_handle();
            let _ = std::thread::Builder::new()
                .name("mux-signals".into())
                .spawn(move || {
                    let mut byte = [0u8; 1];
                    while let Ok(n) = signals.read(&mut byte) {
                        if n == 1 && i32::from(byte[0]) != libc::SIGHUP {
                            inner();
                            break;
                        }
                    }
                });
        }
        Err(e) => eprintln!("inkterm-mux: signal handlers: {e}"),
    }
    match handle.wait() {
        StopReason::Empty | StopReason::Terminated | StopReason::Requested => ExitCode::SUCCESS,
    }
}
