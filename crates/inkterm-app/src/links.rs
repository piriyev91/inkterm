//! Opening a checked link (SEC-4) with the system `open` program: a URL goes to its handler, a
//! local file is only revealed in Finder. No AppKit call and no `unsafe`; the code came from
//! `macos.rs` in refactor step 8 (`docs/specs/refactor-step8.md`), because it names a terminal
//! type and the platform crate may not.

use inkterm_term::LinkTarget;

/// The program that opens links: the system `open`, by absolute path (no `PATH` lookup).
pub const OPEN_PROGRAM: &str = "/usr/bin/open";

/// The arguments of [`OPEN_PROGRAM`] for a checked link (SEC-4): a URL goes to the system
/// handler (`open -- URL`), a local file is only revealed in Finder (`open -R -- PATH`), never
/// opened or executed. `--` ends the options, so a target that starts with `-` is an operand.
#[must_use]
pub fn open_link_args(target: &LinkTarget) -> Vec<std::ffi::OsString> {
    match target {
        LinkTarget::Url(u) => vec!["--".into(), u.into()],
        LinkTarget::File(p) => vec!["-R".into(), "--".into(), p.into()],
    }
}

/// Opens a checked link (SEC-4), see [`open_link_args`]. Arguments go to `open` directly, no
/// shell.
pub fn open_link(target: &LinkTarget) {
    let mut cmd = std::process::Command::new(OPEN_PROGRAM);
    cmd.args(open_link_args(target));
    if let Err(e) = cmd.spawn() {
        tracing::warn!(target: "inkterm::macos", "open link: {e}");
    }
}
