//! Writes the synthesised sound bank to `assets/sounds/` (or checks that it is up to date).
//!
//! `cargo run -p inkterm-audio --bin gen-sounds` writes; adding `-- --check` compares the
//! committed files (decoded samples within 1 LSB, header and length exact) with the generator output and exits 1 on any difference.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use inkterm_audio::synth;

fn sounds_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sounds")
}

fn main() -> ExitCode {
    let check = std::env::args().skip(1).any(|a| a == "--check");
    let dir = sounds_dir();
    let files = synth::all_files();
    if check {
        let bad = synth::mismatches(&dir);
        if !bad.is_empty() {
            for name in &bad {
                eprintln!("missing or differs: {name}");
            }
            eprintln!(
                "{} of {} sound files out of date; run gen-sounds",
                bad.len(),
                files.len()
            );
            return ExitCode::FAILURE;
        }
        println!("{} sound files match the generator", files.len());
        return ExitCode::SUCCESS;
    }
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("cannot create {}: {e}", dir.display());
        return ExitCode::FAILURE;
    }
    let mut total = 0;
    for (name, bytes) in &files {
        if let Err(e) = std::fs::write(dir.join(name), bytes) {
            eprintln!("cannot write {name}: {e}");
            return ExitCode::FAILURE;
        }
        total += bytes.len();
    }
    println!(
        "wrote {} files, {total} bytes, to {}",
        files.len(),
        dir.display()
    );
    ExitCode::SUCCESS
}
