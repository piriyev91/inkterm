//! Child process setup: login shell (FR-PTY-1) and environment (FR-PTY-2, SEC-11).

use std::collections::HashMap;
use std::ffi::CStr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::types::PtyOptions;

/// The user's account entry from the directory service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Account {
    pub(crate) user: String,
    pub(crate) home: String,
    pub(crate) shell: String,
}

/// Reads the current user's passwd entry (`getpwuid_r`, which on macOS consults the
/// directory service).
#[allow(unsafe_code)]
pub(crate) fn account() -> Option<Account> {
    let uid = rustix::process::getuid().as_raw();
    let mut buf = vec![0 as libc::c_char; 16 * 1024];
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::zeroed();
    let mut result: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: every pointer is valid for the duration of the call: `entry` is writable storage
    // for one `passwd`, `buf` is a writable buffer of `buf.len()` bytes that the strings of
    // the entry point into, and `result` is a writable pointer slot.
    let rc = unsafe {
        libc::getpwuid_r(
            uid,
            entry.as_mut_ptr(),
            buf.as_mut_ptr(),
            buf.len(),
            &raw mut result,
        )
    };
    if rc != 0 || result.is_null() {
        return None;
    }
    // SAFETY: `getpwuid_r` returned 0 with a non-null result, so it initialised `entry`.
    let entry = unsafe { entry.assume_init() };
    let field = |p: *const libc::c_char| -> Option<String> {
        if p.is_null() {
            return None;
        }
        // SAFETY: non-null fields of a successful `getpwuid_r` are NUL-terminated strings
        // inside `buf`, which outlives this closure.
        let s = unsafe { CStr::from_ptr(p) };
        s.to_str().ok().map(str::to_owned)
    };
    Some(Account {
        user: field(entry.pw_name)?,
        home: field(entry.pw_dir)?,
        shell: field(entry.pw_shell)?,
    })
}

fn is_executable_file(path: &str) -> bool {
    let p = Path::new(path);
    p.is_absolute()
        && std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Login shell: directory service, then `$SHELL`, then `/bin/zsh` (FR-PTY-1).
pub(crate) fn login_shell(account: Option<&Account>, env_shell: Option<&str>) -> String {
    account
        .map(|a| a.shell.as_str())
        .filter(|s| is_executable_file(s))
        .or(env_shell.filter(|s| is_executable_file(s)))
        .unwrap_or("/bin/zsh")
        .to_owned()
}

/// Variables the core's `tty` sets unconditionally that must not reach the child.
const STRIP_ENV: [&str; 2] = ["ALACRITTY_WINDOW_ID", "WINDOWID"];

/// Program and arguments for the child. The command runs through `/usr/bin/env -u ...` so the
/// core's `ALACRITTY_WINDOW_ID` / `WINDOWID` are removed. The default command is the login
/// shell started through `login(1)` (a tty session, like Terminal.app), with argv[0]
/// prefixed by `-`.
pub(crate) fn command(options: &PtyOptions) -> (String, Vec<String>) {
    let mut args: Vec<String> = Vec::new();
    for var in STRIP_ENV {
        args.push("-u".to_owned());
        args.push(var.to_owned());
    }
    if let Some(command) = options.command.as_ref().filter(|c| !c.is_empty()) {
        // `--` ends env's options (argv[0] may start with '-'); env would still read an
        // argv[0] containing '=' as an assignment, so such a program runs through `sh`, which
        // gets it as a positional parameter.
        args.push("--".to_owned());
        if command[0].contains('=') {
            args.extend([
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                "exec -- \"$0\" \"$@\"".to_owned(),
            ]);
        }
        args.extend(command.iter().cloned());
    } else {
        let account = account();
        let env_shell = std::env::var("SHELL").ok();
        let shell = login_shell(account.as_ref(), env_shell.as_deref());
        let user = account
            .as_ref()
            .map(|a| a.user.clone())
            .or_else(|| std::env::var("USER").ok())
            .unwrap_or_default();
        let home = account
            .as_ref()
            .map(|a| a.home.clone())
            .or_else(|| std::env::var("HOME").ok())
            .unwrap_or_default();
        let name = shell.rsplit('/').next().unwrap_or("zsh").to_owned();
        // -f: no authentication (already logged in), -l: keep the working directory,
        // -p: keep the environment, -q: quiet (when ~/.hushlogin exists; `login` itself
        // only looks in the working directory).
        let hush = !home.is_empty() && Path::new(&home).join(".hushlogin").exists();
        args.extend([
            "/usr/bin/login".to_owned(),
            if hush { "-qflp" } else { "-flp" }.to_owned(),
            user,
            "/bin/zsh".to_owned(),
            "-fc".to_owned(),
            "exec -a \"$0\" \"$1\"".to_owned(),
            format!("-{name}"),
            shell,
        ]);
    }
    ("/usr/bin/env".to_owned(), args)
}

/// Environment for the child (FR-PTY-2); profile entries are applied last.
pub(crate) fn environment(options: &PtyOptions, lang_present: bool) -> HashMap<String, String> {
    let mut env = HashMap::new();
    env.insert("TERM".to_owned(), "xterm-256color".to_owned());
    env.insert("COLORTERM".to_owned(), "truecolor".to_owned());
    env.insert("TERM_PROGRAM".to_owned(), "Inkterm".to_owned());
    env.insert("TERM_PROGRAM_VERSION".to_owned(), crate::VERSION.to_owned());
    env.insert("INKTERM_PANE_ID".to_owned(), options.pane_id.to_string());
    if !lang_present {
        let locale = options
            .locale
            .clone()
            .filter(|l| !l.is_empty() && !l.contains(['\0', '\n']))
            .unwrap_or_else(|| "en_US.UTF-8".to_owned());
        env.insert("LANG".to_owned(), locale);
    }
    for (key, value) in &options.env {
        if !key.is_empty() && !key.contains(['=', '\0']) && !value.contains('\0') {
            env.insert(key.clone(), value.clone());
        }
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_fallback_order() {
        let a = Account {
            user: "u".into(),
            home: "/".into(),
            shell: "/bin/sh".into(),
        };
        assert_eq!(login_shell(Some(&a), Some("/bin/bash")), "/bin/sh");
        let bad = Account {
            shell: "/nonexistent/shell".into(),
            ..a
        };
        assert_eq!(login_shell(Some(&bad), Some("/bin/bash")), "/bin/bash");
        assert_eq!(login_shell(None, Some("relative")), "/bin/zsh");
    }

    #[test]
    fn account_lookup_works() {
        let a = account().expect("passwd entry");
        assert!(!a.user.is_empty());
        assert!(a.shell.starts_with('/'));
    }

    #[test]
    fn environment_contents() {
        let options = PtyOptions {
            pane_id: 7,
            env: vec![
                ("TERM".into(), "custom".into()),
                ("BAD=KEY".into(), "x".into()),
            ],
            ..PtyOptions::default()
        };
        let env = environment(&options, false);
        assert_eq!(env["TERM"], "custom", "profile env is applied last");
        assert_eq!(env["COLORTERM"], "truecolor");
        assert_eq!(env["TERM_PROGRAM"], "Inkterm");
        assert_eq!(env["INKTERM_PANE_ID"], "7");
        assert_eq!(env["LANG"], "en_US.UTF-8");
        assert!(!env.contains_key("BAD=KEY"));
        assert!(!environment(&options, true).contains_key("LANG"));
    }

    #[test]
    fn command_argv0_with_dash_or_equals_is_not_an_env_option() {
        let dash = PtyOptions {
            command: Some(vec!["-x".into()]),
            ..Default::default()
        };
        let (_, args) = command(&dash);
        assert_eq!(args[4..], ["--", "-x"]);
        let eq = PtyOptions {
            command: Some(vec!["/tmp/a=b".into(), "1".into()]),
            ..Default::default()
        };
        let (_, args) = command(&eq);
        assert_eq!(
            args[4..],
            [
                "--",
                "/bin/sh",
                "-c",
                "exec -- \"$0\" \"$@\"",
                "/tmp/a=b",
                "1"
            ]
        );
    }

    #[test]
    fn command_strips_core_variables() {
        let options = PtyOptions {
            command: Some(vec!["/bin/echo".into(), "hi".into()]),
            ..Default::default()
        };
        let (program, args) = command(&options);
        assert_eq!(program, "/usr/bin/env");
        assert_eq!(
            args,
            [
                "-u",
                "ALACRITTY_WINDOW_ID",
                "-u",
                "WINDOWID",
                "--",
                "/bin/echo",
                "hi"
            ]
        );
        let (_, login) = command(&PtyOptions::default());
        assert_eq!(login[4], "/usr/bin/login");
        assert!(login.last().is_some_and(|s| s.starts_with('/')));
    }
}
