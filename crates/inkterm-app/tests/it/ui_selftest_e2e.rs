//! Runs `inkterm --ui-selftest` (debug builds): the paste sheet and the tab editor field are built
//! on the main thread without a window, so a wrong AppKit selector or encoding fails here.
//! Needs a macOS session. Run: `cargo test -p inkterm-app --test ui_selftest_e2e -- --ignored`.

use std::process::Command;

#[cfg(debug_assertions)]
#[test]
#[ignore = "needs a macOS session (AppKit views on the main thread): cargo test -p inkterm-app --test ui_selftest_e2e -- --ignored"]
fn paste_sheet_and_tab_editor_views_build() {
    let home = tempfile::TempDir::new().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_inkterm"))
        .arg("--ui-selftest")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home.path())
        .env("TMPDIR", home.path())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "status {:?}: {text}", out.status);
    for check in [
        "PASS paste sheet builds (short)",
        "PASS paste sheet builds (200 000 lines)",
        "PASS tab editor field holds its text",
    ] {
        assert!(text.contains(check), "missing {check:?}: {text}");
    }
}
