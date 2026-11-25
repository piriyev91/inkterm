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

/// The shell integration injected into a child (`shell_integration.inject`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Injection {
    /// zsh, through `ZDOTDIR` (its startup files are read from the injection folder).
    Zsh,
    /// A bare `bash` that runs interactively, through `--rcfile`.
    Bash,
}

/// The last component of a program path.
fn basename(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

/// The login shell the default command starts, as the directory service or `$SHELL` gives it.
pub(crate) fn login_program() -> String {
    let account = account();
    let env_shell = std::env::var("SHELL").ok();
    login_shell(account.as_ref(), env_shell.as_deref())
}

/// The zsh arguments that keep the injection: only interactive or login flags. `-c`, `-f`,
/// `--no-rcs`, a script file or any other argument runs zsh as something else, so it gets none.
fn zsh_args_allow_injection(args: &[String]) -> bool {
    args.iter().all(|a| {
        matches!(
            a.as_str(),
            "-i" | "-l" | "-il" | "-li" | "--login" | "--interactive"
        )
    })
}

/// The injection for this child, given the login shell it would start (used only without a
/// profile command). Nothing is injected when the option is off, for a login bash (`login(1)`
/// starts it as a login shell, which ignores `--rcfile` and reads only the profile files), for
/// a zsh that runs a command, a script or without its startup files, and for a profile command
/// that is neither zsh nor a bare bash.
pub(crate) fn injection_for(options: &PtyOptions, login_shell: &str) -> Option<Injection> {
    options.inject.as_ref()?;
    match options.command.as_deref().filter(|c| !c.is_empty()) {
        Some(command) => match basename(&command[0]) {
            "zsh" => zsh_args_allow_injection(&command[1..]).then_some(Injection::Zsh),
            "bash" if command.len() == 1 => Some(Injection::Bash),
            _ => None,
        },
        None => (basename(login_shell) == "zsh").then_some(Injection::Zsh),
    }
}

/// The injection for this child, looking up the login shell only when it is needed.
fn injection(options: &PtyOptions) -> Option<Injection> {
    options.inject.as_ref()?;
    let login = if options.command.as_ref().is_none_or(Vec::is_empty) {
        login_program()
    } else {
        String::new()
    };
    injection_for(options, &login)
}

/// The `bash --rcfile` file of the injection folder.
fn bash_rcfile(options: &PtyOptions) -> Option<String> {
    let inject = options.inject.as_ref()?;
    Some(
        inject
            .scripts
            .join("bash")
            .join("bashrc")
            .to_string_lossy()
            .into_owned(),
    )
}

/// Sets `FD_CLOEXEC` on every descriptor above stdio (SEC-11), so the child loses each inherited
/// descriptor on exec (Metal's cache files, the other panes' PTY masters). `alacritty_terminal`
/// spawns with `std::process::Command` and offers no pre-exec hook, so the flag is set in the
/// parent right before the fork instead. The PTY pair of the new pane does not exist yet.
#[allow(unsafe_code)]
pub(crate) fn set_cloexec_above_stdio() {
    let Ok(entries) = std::fs::read_dir("/dev/fd") else {
        return;
    };
    let fds: Vec<libc::c_int> = entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|fd| *fd > 2)
        .collect();
    for fd in fds {
        // SAFETY: fcntl only reads and changes the descriptor flags of the number given; a
        // number that is not open fails with EBADF and is ignored.
        unsafe {
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
    }
}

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
        let mut words = command.clone();
        if injection(options) == Some(Injection::Bash)
            && let Some(rcfile) = bash_rcfile(options)
        {
            // A bare `bash` (checked by `injection_for`): interactive and not a login shell.
            words.extend(["--rcfile".to_owned(), rcfile]);
        }
        args.extend(words);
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
    // The vim defaults of the shell integration (vim/colors/inkterm.vim reads the scheme).
    let scheme = if options.night_scheme {
        "night"
    } else {
        "paper"
    };
    env.insert("INKTERM_SCHEME".to_owned(), scheme.to_owned());
    let editor_defaults = if options.editor_defaults { "1" } else { "0" };
    env.insert(
        "INKTERM_EDITOR_DEFAULTS".to_owned(),
        editor_defaults.to_owned(),
    );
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
    if let Some(kind) = injection(options)
        && let Some(inject) = options.inject.as_ref()
    {
        env.insert("INKTERM_SHELL_INTEGRATION".to_owned(), "1".to_owned());
        if kind == Injection::Zsh {
            // The profile's ZDOTDIR (if any) is the user's, else the app's; the injected
            // startup files restore it (empty = unset, which zsh reads as $HOME).
            let orig = env
                .get("ZDOTDIR")
                .cloned()
                .or_else(|| inject.zdotdir.clone())
                .unwrap_or_default();
            env.insert("INKTERM_ORIG_ZDOTDIR".to_owned(), orig);
            env.insert(
                "ZDOTDIR".to_owned(),
                inject.scripts.join("zsh").to_string_lossy().into_owned(),
            );
            // The folder with inkterm.zsh, which the injected .zshenv loads before the first prompt.
            env.insert(
                "INKTERM_SHELL_INTEGRATION_DIR".to_owned(),
                inject.scripts.to_string_lossy().into_owned(),
            );
        }
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ShellInjection;
    use std::path::PathBuf;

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

    fn injected(command: Option<Vec<String>>, zdotdir: Option<&str>) -> PtyOptions {
        PtyOptions {
            command,
            inject: Some(ShellInjection {
                scripts: PathBuf::from("/app/Contents/Resources/shell-integration"),
                zdotdir: zdotdir.map(str::to_owned),
            }),
            ..PtyOptions::default()
        }
    }

    #[test]
    fn zsh_injection_sets_zdotdir_and_keeps_the_original() {
        let options = injected(Some(vec!["/bin/zsh".into()]), Some("/Users/u/zdot"));
        let env = environment(&options, true);
        assert_eq!(
            env["ZDOTDIR"],
            "/app/Contents/Resources/shell-integration/zsh"
        );
        assert_eq!(env["INKTERM_ORIG_ZDOTDIR"], "/Users/u/zdot");
        assert_eq!(
            env["INKTERM_SHELL_INTEGRATION_DIR"],
            "/app/Contents/Resources/shell-integration"
        );
        assert_eq!(env["INKTERM_SHELL_INTEGRATION"], "1");
        // The command itself is unchanged.
        let (_, args) = command(&options);
        assert_eq!(args[4..], ["--", "/bin/zsh"]);
    }

    #[test]
    fn zsh_injection_marks_an_unset_zdotdir_as_empty() {
        let options = injected(Some(vec!["zsh".into(), "-il".into()]), None);
        let env = environment(&options, true);
        assert_eq!(env["INKTERM_ORIG_ZDOTDIR"], "");
        assert!(env["ZDOTDIR"].ends_with("/zsh"));
    }

    #[test]
    fn a_profile_zdotdir_is_the_original_one() {
        let mut options = injected(Some(vec!["/bin/zsh".into()]), Some("/app/zdot"));
        options.env = vec![("ZDOTDIR".into(), "/profile/zdot".into())];
        let env = environment(&options, true);
        assert_eq!(env["INKTERM_ORIG_ZDOTDIR"], "/profile/zdot");
    }

    #[test]
    fn login_zsh_is_injected_and_login_bash_is_not() {
        let options = injected(None, None);
        assert_eq!(injection_for(&options, "/bin/zsh"), Some(Injection::Zsh));
        assert_eq!(
            injection_for(&options, "/opt/homebrew/bin/zsh"),
            Some(Injection::Zsh)
        );
        assert_eq!(injection_for(&options, "/bin/bash"), None);
        assert_eq!(injection_for(&options, "/usr/local/bin/fish"), None);
        let (_, args) = command(&options);
        assert_eq!(args[4], "/usr/bin/login");
    }

    #[test]
    fn opt_out_sets_nothing() {
        let off = PtyOptions {
            command: Some(vec!["/bin/zsh".into()]),
            ..PtyOptions::default()
        };
        let env = environment(&off, true);
        for key in [
            "ZDOTDIR",
            "INKTERM_ORIG_ZDOTDIR",
            "INKTERM_SHELL_INTEGRATION",
            "INKTERM_SHELL_INTEGRATION_DIR",
        ] {
            assert!(!env.contains_key(key), "{key} set without injection");
        }
        assert_eq!(injection_for(&off, "/bin/zsh"), None);
        let (_, args) = command(&off);
        assert_eq!(args[4..], ["--", "/bin/zsh"]);
    }

    /// The vim defaults variables are set for every pane, whatever the command, from the options.
    #[test]
    fn vim_defaults_variables_follow_the_options() {
        let paper = PtyOptions::default();
        let env = environment(&paper, true);
        assert_eq!(env["INKTERM_SCHEME"], "paper");
        assert_eq!(env["INKTERM_EDITOR_DEFAULTS"], "0");
        let night = PtyOptions {
            night_scheme: true,
            editor_defaults: true,
            command: Some(vec!["/bin/sh".into()]),
            ..PtyOptions::default()
        };
        let env = environment(&night, true);
        assert_eq!(env["INKTERM_SCHEME"], "night");
        assert_eq!(env["INKTERM_EDITOR_DEFAULTS"], "1");
    }

    #[test]
    fn bare_bash_gets_an_rcfile_and_other_bash_commands_do_not() {
        let options = injected(Some(vec!["bash".into()]), None);
        let (_, args) = command(&options);
        assert_eq!(
            args[4..],
            [
                "--",
                "bash",
                "--rcfile",
                "/app/Contents/Resources/shell-integration/bash/bashrc"
            ]
        );
        let env = environment(&options, true);
        assert_eq!(env["INKTERM_SHELL_INTEGRATION"], "1");
        assert!(!env.contains_key("ZDOTDIR"));
        for command_line in [
            vec!["bash".into(), "-c".into(), "true".into()],
            vec!["bash".into(), "-l".into()],
        ] {
            let options = injected(Some(command_line.clone()), None);
            assert_eq!(injection_for(&options, ""), None, "{command_line:?}");
            let (_, args) = command(&options);
            assert!(!args.iter().any(|a| a == "--rcfile"), "{command_line:?}");
        }
    }

    #[test]
    fn zsh_injection_only_for_interactive_or_login_zsh() {
        for command_line in [
            vec!["zsh"],
            vec!["/bin/zsh"],
            vec!["zsh", "-i"],
            vec!["zsh", "-l"],
            vec!["zsh", "-il"],
            vec!["zsh", "-li"],
            vec!["zsh", "--login"],
            vec!["zsh", "--interactive"],
        ] {
            let options = injected(
                Some(command_line.iter().map(|s| (*s).into()).collect()),
                None,
            );
            assert_eq!(
                injection_for(&options, ""),
                Some(Injection::Zsh),
                "{command_line:?}"
            );
        }
        for command_line in [
            vec!["zsh", "-c", "x"],
            vec!["zsh", "-lc", "x"],
            vec!["zsh", "script.zsh"],
            vec!["zsh", "-f"],
            vec!["zsh", "--no-rcs"],
            vec!["zsh", "-l", "-f"],
            vec!["zsh", "-il", "-c", "x"],
        ] {
            let options = injected(
                Some(command_line.iter().map(|s| (*s).into()).collect()),
                None,
            );
            assert_eq!(injection_for(&options, ""), None, "{command_line:?}");
            let env = environment(&options, true);
            assert!(!env.contains_key("ZDOTDIR"), "{command_line:?}");
            assert!(
                !env.contains_key("INKTERM_SHELL_INTEGRATION"),
                "{command_line:?}"
            );
            let (_, args) = command(&options);
            assert_eq!(args[4..][1..], command_line[..], "{command_line:?}");
        }
    }

    #[test]
    fn a_non_shell_command_gets_nothing() {
        let options = injected(Some(vec!["/bin/echo".into(), "zsh".into()]), Some("/x"));
        assert_eq!(injection_for(&options, "/bin/zsh"), None);
        let env = environment(&options, true);
        assert!(!env.contains_key("ZDOTDIR"));
        assert!(!env.contains_key("INKTERM_ORIG_ZDOTDIR"));
        assert!(!env.contains_key("INKTERM_SHELL_INTEGRATION"));
        assert!(!env.contains_key("INKTERM_SHELL_INTEGRATION_DIR"));
        let (_, args) = command(&options);
        assert_eq!(args[4..], ["--", "/bin/echo", "zsh"]);
    }
}
