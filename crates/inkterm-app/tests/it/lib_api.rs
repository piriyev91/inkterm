//! The app library is reachable from the integration tests (refactor step 2,
//! `docs/specs/refactor-step2.md` 4.5): `inkterm-app` is the library `inkterm` plus a thin binary.
//!
//! The test only names `inkterm::run`; it never calls it. A call would start the application in
//! the test process, with the test's environment.

#[test]
fn the_lib_exports_run() {
    let run: fn() -> std::process::ExitCode = inkterm::run;
    assert_eq!(std::mem::size_of_val(&run), std::mem::size_of::<usize>());
}
