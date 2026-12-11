//! Integration tests of `inkterm-mux`: one test target (`it`) per crate, one module per former
//! `tests/<file>.rs` (refactor step 1, `docs/specs/refactor-step1.md`, D-R1-2).

mod agent;
mod client;
mod common;
mod compat;
mod inproc;
mod model;
mod mux_real;
mod remote;
mod sec;
