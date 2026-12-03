//! Inkterm binary: only calls the library entry point, `inkterm::run` (`src/lib.rs`).
//!
//! This file stays this thin (`arch_rules` R-M1); application code belongs in the library.

fn main() -> std::process::ExitCode {
    inkterm::run()
}
