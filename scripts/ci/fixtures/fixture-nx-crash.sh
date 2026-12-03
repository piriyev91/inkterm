# T-CI fixture: a nextest run with a test that aborts (SIGABRT line, repeated after the Summary line).
# Real cargo-nextest 0.9.152 output (S-R1c, 2026-12-03) after a `test-runner:` first line.
echo 'test-runner: nextest 0.9.152 runner=nextest'
printf '%s\n' '────────────'
printf '%s\n' ' Nextest run ID 7b939acd-e676-49d8-8f1c-36c86ec985bd with nextest profile: ci'
printf '%s\n' '    Starting 2 tests across 2 binaries (9 tests skipped)'
printf '%s\n' '     SIGABRT [   0.017s] (1/2) fx-term::it t_bad::forced_abort'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    before the abort'
echo
printf '%s\n' '    (test aborted with signal 6: SIGABRT)'
echo
printf '%s\n' '        PASS [   0.020s] (2/2) fx-term::it t_ref::cursor'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test t_ref::cursor ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s'
echo
echo
printf '%s\n' '────────────'
printf '%s\n' '     Summary [   0.020s] 2 tests run: 1 passed, 1 failed, 9 skipped'
printf '%s\n' '     SIGABRT [   0.017s] (1/2) fx-term::it t_bad::forced_abort'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    before the abort'
echo
printf '%s\n' '    (test aborted with signal 6: SIGABRT)'
echo
printf '%s\n' 'error: test run failed'
echo "test-ignored: 2"
exit 1
