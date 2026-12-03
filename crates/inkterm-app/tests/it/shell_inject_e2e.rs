//! The shell integration with no rc edit, through the production path (`shell_integration.inject`): the real
//! debug binary runs HIDDEN (`--bench-hidden`, D133: no window is ever shown) with its default
//! command, the login shell through `login(1)`, and no profile command. The user's zsh startup
//! files are a temporary `ZDOTDIR` that carries no Inkterm line. The debug-only hook
//! `INKTERM_SI_E2E` types `true` and `false` at the shell's real prompt, and `INKTERM_LOG=debug`
//! writes one `result mark what=Start` line per finished command to the log.
//!
//! `login(1)` resets `HOME` for the shell, so the shell's `~` is the real home; only the
//! `ZDOTDIR` (set for the app and kept by `login(1)`) keeps the user's files in the temporary
//! folder. The app's own log and state stay in the temporary HOME. The injection folder is a
//! read-only copy of the shipped files (`INKTERM_SI_E2E_SCRIPTS`, read only in `e2e-hooks`
//! builds): the shell must never write into it, and the test checks that it is unchanged.
//! Needs a logged-in GUI session (a hidden window still talks to the window server), so it is
//! ignored by `cargo test` and run with `just e2e-si` (cargo feature `e2e-hooks`). Nothing outside
//! `target/` and the temporary folders is touched.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::process::ExitStatusExt as _;
use std::path::Path;
use std::process::Command;

/// Copies the shipped injection files to `dst` and removes every write bit (a read-only folder).
fn read_only_scripts(dst: &Path) {
    fn lock(path: &Path) {
        let meta = std::fs::symlink_metadata(path).unwrap();
        let mode = meta.permissions().mode() & !0o222;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        if meta.is_dir() {
            for entry in std::fs::read_dir(path).unwrap() {
                lock(&entry.unwrap().path());
            }
        }
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/shell-integration");
    for file in [
        "inkterm.zsh",
        "inkterm.bash",
        "zsh/.zshenv",
        "bash/bashrc",
        "vim/vimrc",
        "vim/colors/inkterm.vim",
    ] {
        let to = dst.join(file);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(src.join(file), &to).unwrap();
    }
    lock(dst);
}

/// Every path under `root` with its mode and modification time, sorted.
fn snapshot(root: &Path) -> Vec<(std::path::PathBuf, u32, Option<std::time::SystemTime>)> {
    fn walk(
        root: &Path,
        path: &Path,
        out: &mut Vec<(std::path::PathBuf, u32, Option<std::time::SystemTime>)>,
    ) {
        let meta = std::fs::metadata(path).unwrap();
        out.push((
            path.strip_prefix(root).unwrap().to_path_buf(),
            meta.permissions().mode(),
            meta.modified().ok(),
        ));
        if meta.is_dir() {
            for entry in std::fs::read_dir(path).unwrap() {
                walk(root, &entry.unwrap().path(), out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

#[test]
#[ignore = "needs a GUI session (a hidden window): just e2e-si"]
fn login_zsh_reports_ok_and_fail_marks_without_an_rc_edit() {
    fn unlock(path: &Path) {
        let meta = std::fs::symlink_metadata(path).unwrap();
        let bits = if meta.is_dir() { 0o700 } else { 0o600 };
        std::fs::set_permissions(
            path,
            std::fs::Permissions::from_mode(meta.permissions().mode() | bits),
        )
        .unwrap();
        if meta.is_dir() {
            for entry in std::fs::read_dir(path).unwrap() {
                unlock(&entry.unwrap().path());
            }
        }
    }
    let tmp = tempfile::Builder::new()
        .prefix("ik-si-e2e-")
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "config", "state", "tmp", "zdotdir", "scripts"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    read_only_scripts(&dir.join("scripts"));
    let before = snapshot(&dir.join("scripts"));
    // The user's zsh startup file: a prompt, and no line that mentions Inkterm.
    std::fs::write(dir.join("zdotdir/.zshrc"), "PS1='e2e> '\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_inkterm"))
        .env("HOME", dir.join("home"))
        .env("ZDOTDIR", dir.join("zdotdir"))
        .env("INKTERM_SI_E2E_SCRIPTS", dir.join("scripts"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_LOG", "debug")
        .env("INKTERM_SI_E2E", "1")
        .env("RUST_BACKTRACE", "1")
        .args([
            "--bench-hidden",
            "--exit-after",
            "7000",
            "--no-flicker",
            "--cursor-blink",
            "off",
        ])
        .output()
        .expect("start inkterm");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        snapshot(&dir.join("scripts")),
        before,
        "the injection folder was changed"
    );
    assert!(
        out.status.signal().is_none() && out.status.code() == Some(0),
        "inkterm ended with {:?}\n{stderr}",
        out.status.code()
    );
    assert!(!stderr.contains("panicked"), "panic\n{stderr}");
    assert_eq!(
        stderr.matches("shell e2e: typed").count(),
        2,
        "the hook did not type both commands\n{stderr}"
    );
    let log = std::fs::read_to_string(dir.join("home/Library/Logs/Inkterm/inkterm.log"))
        .unwrap_or_default();
    let marks: Vec<&str> = log
        .lines()
        .filter(|l| l.contains("result mark what=Start"))
        .collect();
    assert!(
        marks.iter().any(|l| l.contains("status=Some(0)")),
        "no OK mark (status=Some(0)) in the log\n{log}"
    );
    assert!(
        marks.iter().any(|l| l.contains("status=Some(1)")),
        "no failure mark (status=Some(1)) in the log\n{log}"
    );
    // Make the temporary read-only folder removable again.
    unlock(&dir.join("scripts"));
}
