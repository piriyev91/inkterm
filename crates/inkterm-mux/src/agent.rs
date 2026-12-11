//! Agent notes and resume (FR-SS-7): the built-in agent table, the strict id and folder checks,
//! and the note shim, the entry point the agent's hook runs (D-SS-36, D-SS-49).
//!
//! The shim prints nothing, exits 0 in every case, gives up after [`SHIM_DEADLINE`] and does
//! nothing outside an Inkterm pane. It never starts a server, and it talks only to the socket it
//! resolves itself: `INKTERM_MUX_SOCKET` is compared with that path, never used as one.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

use inkterm_mux_proto::{ClientKind, Control, Redacted};
use serde_json::Value;

use crate::dir::{SOCKET_NAME, check_dir, resolve_dir};
use crate::sys;

/// The agents Inkterm resumes (D-SS-38): one row each, with a verified hook.
pub const AGENTS: &[&str] = &["claude"];
/// The whole shim run, stdin included (D-SS-36).
pub const SHIM_DEADLINE: Duration = Duration::from_millis(200);
/// Larger hook input is not read.
const MAX_HOOK_INPUT: u64 = 1024 * 1024;
/// The hook event that ends an agent session (Claude Code `SessionEnd`).
pub const SESSION_END: &str = "SessionEnd";

/// D-SS-52: a lowercase UUID, `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`.
#[must_use]
pub fn valid_session_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, &c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_digit() || (b'a'..=b'f').contains(&c),
        })
}

/// D-SS-50: an absolute path to an existing directory.
#[must_use]
pub fn valid_folder(path: &str) -> bool {
    let p = Path::new(path);
    p.is_absolute() && p.is_dir()
}

/// Whether `name` is in the built-in table.
#[must_use]
pub fn known_agent(name: &str) -> bool {
    AGENTS.contains(&name)
}

/// The line typed at the first prompt of a resumed agent pane (D-SS-38), from the built-in
/// template and a checked id only (D-SS-29, D-SS-52); `None` for anything else.
#[must_use]
pub fn resume_line(agent: &str, session_id: &str) -> Option<String> {
    if !valid_session_id(session_id) {
        return None;
    }
    match agent {
        "claude" => Some(format!("claude --resume '{session_id}'")),
        _ => None,
    }
}

/// What the shim takes from the hook's JSON input (D-SS-36, D-SS-50).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct HookInput {
    /// `session_id`.
    pub session_id: Option<String>,
    /// `hook_event_name`.
    pub event: String,
    /// `cwd`.
    pub cwd: Option<String>,
}

/// Parses the hook input; unknown or malformed fields are left out.
#[must_use]
pub fn parse_hook_input(bytes: &[u8]) -> HookInput {
    let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
        return HookInput::default();
    };
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    HookInput {
        session_id: s("session_id"),
        event: s("hook_event_name").unwrap_or_default(),
        cwd: s("cwd"),
    }
}

/// Whether the shim was started as such: argv[0] named `inkterm-note` (the installed copy,
/// D-SS-49) or the first argument `note`.
#[must_use]
pub fn is_shim_invocation(args: &[std::ffi::OsString]) -> bool {
    let named = args
        .first()
        .and_then(|a| Path::new(a).file_name())
        .is_some_and(|n| n == "inkterm-note");
    named || args.get(1).is_some_and(|a| a == "note")
}

/// The shim's entry point: always exit 0, print nothing.
#[must_use]
pub fn shim_main() -> ExitCode {
    // `args_os`: a non-UTF-8 argument must not panic (exit 0, print nothing).
    let args: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let agent = args
        .windows(2)
        .find(|w| w[0] == "--agent")
        .map(|w| w[1].clone())
        .unwrap_or_default();
    // Outside an Inkterm pane: nothing at all, not even stdin.
    let (Ok(pane), Ok(token), Ok(socket)) = (
        std::env::var("INKTERM_PANE_ID"),
        std::env::var("INKTERM_PANE_TOKEN"),
        std::env::var("INKTERM_MUX_SOCKET"),
    ) else {
        return ExitCode::SUCCESS;
    };
    let Ok(pane) = pane.parse::<u64>() else {
        return ExitCode::SUCCESS;
    };
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("inkterm-note".into())
        .spawn(move || {
            send_note(&agent, pane, token, &socket);
            let _ = tx.send(());
        });
    // The deadline bounds stdin, connect and reply alike; a late thread dies with the process.
    let _ = rx.recv_timeout(SHIM_DEADLINE);
    ExitCode::SUCCESS
}

/// The socket the shim may talk to: resolved with the server's own rule (D-SS-3), its directory
/// checked (D-SS-24), and equal to what the pane was told; `None` otherwise.
#[must_use]
pub fn shim_socket(told: &str) -> Option<PathBuf> {
    let uid = sys::own_uid();
    let account = sys::account(uid)?;
    let override_dir = std::env::var_os("INKTERM_MUX_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let tmp = sys::user_temp_dir();
    let dir = resolve_dir(override_dir, &account.home, tmp.as_deref(), uid).ok()?;
    check_dir(&dir, uid).ok()?;
    let socket = dir.join(SOCKET_NAME);
    (socket.as_os_str() == told).then_some(socket)
}

fn send_note(agent: &str, pane: u64, token: String, told: &str) {
    let Some(socket) = shim_socket(told) else {
        return;
    };
    let mut input = Vec::new();
    let _ = std::io::stdin()
        .take(MAX_HOOK_INPUT)
        .read_to_end(&mut input);
    let hook = parse_hook_input(&input);
    let cwd = hook.cwd.or_else(|| {
        std::env::current_dir()
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    });
    let msg = Control::AgentNote {
        id: 1,
        pane,
        token: Redacted::new(token),
        agent: agent.to_owned(),
        event: hook.event,
        session_id: hook.session_id,
        cwd,
    };
    let _ = crate::client::send_once(&socket, ClientKind::Note, &msg, SHIM_DEADLINE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_id_check_takes_lowercase_uuids_only() {
        assert!(valid_session_id("0123abcd-0000-4000-8000-00000000beef"));
        for bad in [
            "0123ABCD-0000-4000-8000-00000000BEEF",
            "'; rm -rf ~; echo '0000-4000-8000-0000",
            "0123abcd-0000-4000-8000-00000000beef0",
            "0123abcd-0000-4000-8000-00000000bee",
            "0123abcd00000-4000-8000-00000000beef",
            "0123abcd-0000-4000-8000-00000000be f",
            "",
        ] {
            assert!(!valid_session_id(bad), "{bad}");
        }
    }

    #[test]
    fn the_resume_line_quotes_a_checked_id_and_knows_only_the_table() {
        let id = "0123abcd-0000-4000-8000-00000000beef";
        assert_eq!(
            resume_line("claude", id).as_deref(),
            Some("claude --resume '0123abcd-0000-4000-8000-00000000beef'")
        );
        assert_eq!(resume_line("codex", id), None);
        assert_eq!(resume_line("claude", "x'; rm"), None);
    }

    #[test]
    fn folders_must_be_absolute_existing_directories() {
        assert!(valid_folder("/"));
        assert!(!valid_folder("tmp"));
        assert!(!valid_folder("/no/such/folder/inkterm"));
        assert!(!valid_folder("/etc/hosts"));
    }

    #[test]
    fn the_hook_input_is_read_leniently() {
        let h = parse_hook_input(
            br#"{"session_id":"abc","hook_event_name":"SessionStart","cwd":"/w","source":"startup","transcript_path":"/t"}"#,
        );
        assert_eq!(
            h,
            HookInput {
                session_id: Some("abc".into()),
                event: "SessionStart".into(),
                cwd: Some("/w".into()),
            }
        );
        assert_eq!(parse_hook_input(b"not json"), HookInput::default());
    }

    #[test]
    fn the_shim_is_found_by_name_or_by_argument() {
        let os = |v: &[&str]| v.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
        assert!(is_shim_invocation(&os(&[
            "/x/bin/inkterm-note",
            "--agent",
            "claude"
        ])));
        assert!(is_shim_invocation(&os(&[
            "inkterm-mux",
            "note",
            "--agent",
            "claude"
        ])));
        assert!(!is_shim_invocation(&os(&["inkterm-mux", "--detach"])));
        assert!(!is_shim_invocation(&os(&["inkterm-mux"])));
    }
}
