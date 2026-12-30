//! A default build of the application contains no trace of the e2e hook (T-WAN): the hook's
//! environment variable name is compiled in only with the cargo feature `e2e-hooks`, so a
//! default (release or dist) binary does not carry it. The test reads the binary cargo built for
//! this test run: `cargo test --release` checks the default release build (`just
//! wanderer-hook-guard`), `just check` the default debug build; with the feature on the string
//! must be there (this proves the check is sensitive).

use std::path::Path;

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn default_build_has_no_wanderer_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_WANDERER_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The snow demo hook (`INKTERM_SNOW_E2E`) exists only with `e2e-hooks`, like the wanderer's.
#[test]
fn default_build_has_no_snow_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_SNOW_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The lamp game's demo hook (`INKTERM_GAME_E2E`) exists only with `e2e-hooks`.
#[test]
fn default_build_has_no_game_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_GAME_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The lamp hook (`INKTERM_LAMP_E2E`, D245) is debug-only like the letter fall's: a debug build
/// carries its name, a release build does not.
#[test]
fn release_build_has_no_lamp_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_LAMP_E2E");
    assert_eq!(
        has,
        cfg!(debug_assertions),
        "hook string present: {has}, debug assertions: {}",
        cfg!(debug_assertions)
    );
}

/// The mark hook (`INKTERM_MARK_E2E`) is compiled in only with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_mark_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_MARK_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The shell-integration e2e hook (`INKTERM_SI_E2E`, `src/win/shell_e2e.rs`) is compiled in only
/// with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_shell_e2e_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_SI_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The shell-integration test folder override (`INKTERM_SI_E2E_SCRIPTS`, `src/cli.rs`) is compiled
/// in only with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_shell_e2e_scripts_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_SI_E2E_SCRIPTS");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The e2e test shell override (`INKTERM_TEST_SHELL`, D-FIX-22, `win/mod.rs` `test_shell`) is
/// compiled in only with the cargo feature `e2e-hooks`: a release build spawns the login shell.
#[test]
fn default_build_has_no_test_shell_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_TEST_SHELL");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The pointing lamp's shorter wait (`INKTERM_POINT_AFTER_MS`, `win/point.rs`) is compiled in only
/// with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_point_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_POINT_AFTER_MS");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The live-settings perf gate (P-5): the burst hook and its report switch are compiled in only
/// with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_settings_burst_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_PERF_SETTINGS_BURST");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// `INKTERM_PERF_E2E` (the counter report of `win/mod.rs`) is compiled in only with `e2e-hooks`.
#[test]
fn default_build_has_no_perf_report_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_PERF_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The sidebar gallery hook (`INKTERM_SIDEBAR_E2E`, `src/win/sidebar_e2e.rs`) is compiled in only
/// with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_sidebar_e2e_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_SIDEBAR_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The scripted sidebar scenarios (`INKTERM_SIDEBAR_E2E=script:<name>`, its span variable and the
/// `sidebar e2e:` report lines of `src/win/sidebar_e2e.rs`) are compiled in only with the cargo
/// feature `e2e-hooks`.
#[test]
fn default_build_has_no_sidebar_script_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    for needle in [
        &b"INKTERM_SIDEBAR_E2E_SPAN"[..],
        &b"sidebar e2e: span"[..],
        &b"sidebar e2e: bench64 tabs"[..],
    ] {
        let has = contains(&bin, needle);
        assert_eq!(
            has,
            cfg!(feature = "e2e-hooks"),
            "{:?} present: {has}, feature e2e-hooks: {}",
            String::from_utf8_lossy(needle),
            cfg!(feature = "e2e-hooks")
        );
    }
}

/// The reopen e2e hook (`INKTERM_REOPEN_E2E`, `src/app.rs`) is compiled in only with the cargo
/// feature `e2e-hooks`.
#[test]
fn default_build_has_no_reopen_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_REOPEN_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The key-latency harness (`INKTERM_LATENCY_E2E`, `src/win/latency_e2e.rs`) is compiled in only
/// with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_latency_e2e_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_LATENCY_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The wake probe (`INKTERM_WAKE_E2E`, `src/win/wake_e2e.rs`, refactor step 3) is compiled in
/// only with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_wake_e2e_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_WAKE_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The key-mark probe (`INKTERM_KEY_E2E`, `src/win/key_e2e.rs`, refactor step 3) is compiled in
/// only with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_key_e2e_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_KEY_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The real-window probe (`INKTERM_WINDOW_E2E`, `src/win/window_e2e.rs`, bugfix-1) is compiled in
/// only with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_window_e2e_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_WINDOW_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The session hooks (`INKTERM_SESSION_E2E`, `INKTERM_MUX_EXE`, WP-SS5a) are compiled in only with
/// the cargo feature `e2e-hooks`: a default build never lets an automation run use a server or
/// a server binary named by the environment.
#[test]
fn default_build_has_no_session_hooks() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    for hook in [
        &b"INKTERM_SESSION_E2E"[..],
        b"INKTERM_MUX_EXE",
        b"INKTERM_E2E_OLD_SERVER",
        b"INKTERM_E2E_CONFIRM",
    ] {
        assert_eq!(
            contains(&bin, hook),
            cfg!(feature = "e2e-hooks"),
            "{}",
            String::from_utf8_lossy(hook)
        );
    }
}

/// The maze game's demo hook (`INKTERM_MAZE_E2E`) exists only with `e2e-hooks`.
#[test]
fn default_build_has_no_maze_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_MAZE_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}

/// The hosts hook (`INKTERM_HOSTS_E2E`) and the paths that replace `ssh` and the password helper
/// exist only with `e2e-hooks`: a shipped build cannot be pointed at another program.
#[test]
fn default_build_has_no_hosts_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    for name in [
        "INKTERM_HOSTS_E2E",
        "INKTERM_SSH_EXE",
        "INKTERM_ASKPASS_EXE",
    ] {
        let has = contains(&bin, name.as_bytes());
        assert_eq!(has, cfg!(feature = "e2e-hooks"), "{name} present: {has}");
    }
}
