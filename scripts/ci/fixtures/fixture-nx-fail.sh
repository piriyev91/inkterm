# T-CI fixture: a nextest run with one forced failure (FAIL line repeated after the Summary line).
# Real cargo-nextest 0.9.152 output (S-R1c, 2026-12-03) after a `test-runner:` first line.
echo 'test-runner: nextest 0.9.152 runner=nextest'
printf '%s\n' '────────────'
printf '%s\n' ' Nextest run ID d8a67855-3084-45da-8205-cd30c4e6d753 with nextest profile: ci'
printf '%s\n' '    Starting 2 tests across 2 binaries (9 tests skipped)'
printf '%s\n' '        PASS [   0.008s] (1/2) fx-term::it t_ref::sgr'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    t_ref printed a line'
printf '%s\n' '    test t_ref::sgr ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s'
echo
echo
printf '%s\n' '        FAIL [   0.008s] (2/2) fx-term::it t_bad::forced_failure'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    before the failure'
printf '%s\n' '    test t_bad::forced_failure ... FAILED'
echo
printf '%s\n' '    failures:'
echo
printf '%s\n' '    failures:'
printf '%s\n' '        t_bad::forced_failure'
echo
printf '%s\n' '    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s'
echo
printf '%s\n' '  stderr ───'
echo
printf '%s\n' '    thread '"'"'t_bad::forced_failure'"'"' (3530795) panicked at fx-term/tests/it/t_bad.rs:4:5:'
printf '%s\n' '    assertion `left == right` failed: forced failure for S-R1c'
printf '%s\n' '      left: 2'
printf '%s\n' '     right: 3'
printf '%s\n' '    stack backtrace:'
printf '%s\n' '       0: __rustc::rust_begin_unwind'
printf '%s\n' '       1: core::panicking::panic_fmt'
printf '%s\n' '       2: core::panicking::assert_failed_inner'
printf '%s\n' '       3: core::panicking::assert_failed::<i32, i32>'
printf '%s\n' '       4: it::t_bad::forced_failure'
printf '%s\n' '                 at ./tests/it/t_bad.rs:4:5'
printf '%s\n' '       5: it::t_bad::forced_failure::{closure#0}'
printf '%s\n' '                 at ./tests/it/t_bad.rs:2:20'
printf '%s\n' '       6: <it::t_bad::forced_failure::{closure#0} as core::ops::function::FnOnce<()>>::call_once'
printf '%s\n' '                 at /opt/homebrew/Cellar/rust/1.98.1/lib/rustlib/src/rust/library/core/src/ops/function.rs:250:5'
printf '%s\n' '    note: Some details are omitted, run with `RUST_BACKTRACE=full` for a verbose backtrace.'
echo
printf '%s\n' '────────────'
printf '%s\n' '     Summary [   0.009s] 2 tests run: 1 passed, 1 failed, 9 skipped'
printf '%s\n' '        FAIL [   0.008s] (2/2) fx-term::it t_bad::forced_failure'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    before the failure'
printf '%s\n' '    test t_bad::forced_failure ... FAILED'
echo
printf '%s\n' '    failures:'
echo
printf '%s\n' '    failures:'
printf '%s\n' '        t_bad::forced_failure'
echo
printf '%s\n' '    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s'
echo
printf '%s\n' '  stderr ───'
echo
printf '%s\n' '    thread '"'"'t_bad::forced_failure'"'"' (3530795) panicked at fx-term/tests/it/t_bad.rs:4:5:'
printf '%s\n' '    assertion `left == right` failed: forced failure for S-R1c'
printf '%s\n' '      left: 2'
printf '%s\n' '     right: 3'
printf '%s\n' '    stack backtrace:'
printf '%s\n' '       0: __rustc::rust_begin_unwind'
printf '%s\n' '       1: core::panicking::panic_fmt'
printf '%s\n' '       2: core::panicking::assert_failed_inner'
printf '%s\n' '       3: core::panicking::assert_failed::<i32, i32>'
printf '%s\n' '       4: it::t_bad::forced_failure'
printf '%s\n' '                 at ./tests/it/t_bad.rs:4:5'
printf '%s\n' '       5: it::t_bad::forced_failure::{closure#0}'
printf '%s\n' '                 at ./tests/it/t_bad.rs:2:20'
printf '%s\n' '       6: <it::t_bad::forced_failure::{closure#0} as core::ops::function::FnOnce<()>>::call_once'
printf '%s\n' '                 at /opt/homebrew/Cellar/rust/1.98.1/lib/rustlib/src/rust/library/core/src/ops/function.rs:250:5'
printf '%s\n' '    note: Some details are omitted, run with `RUST_BACKTRACE=full` for a verbose backtrace.'
echo
printf '%s\n' 'error: test run failed'
echo "test-ignored: 2"
exit 1
