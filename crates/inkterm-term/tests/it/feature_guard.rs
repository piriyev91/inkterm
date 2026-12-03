//! The `esctest-harness` feature (DECRQCRA, discloses screen content) must never reach the app
//! build (SPEC 10). `just esc` additionally checks the resolved feature graph of `inkterm-app`
//! with `cargo tree`.

use std::path::Path;

#[test]
fn no_other_crate_enables_the_esctest_harness_feature() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut checked = 0;
    for entry in std::fs::read_dir(&crates).expect("crates dir").flatten() {
        let manifest = entry.path().join("Cargo.toml");
        if entry.file_name() == "inkterm-term" || !manifest.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&manifest).expect("manifest");
        assert!(
            !text.contains("esctest-harness"),
            "{} enables esctest-harness",
            manifest.display()
        );
        checked += 1;
    }
    assert!(checked >= 4, "workspace crates not found");
    let workspace = std::fs::read_to_string(crates.join("../Cargo.toml")).expect("workspace");
    assert!(!workspace.contains("esctest-harness"));
}
