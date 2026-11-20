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
