# T-CI fixture: a passing nextest run under another nextest version (runner=cargo-nextest-mismatch).
# Real cargo-nextest 0.9.152 output (S-R1c, 2026-12-03) after a `test-runner:` first line.
echo 'test-runner: nextest 0.9.999 runner=cargo-nextest-mismatch:0.9.999 (pinned 0.9.152)'
printf '%s\n' '────────────'
printf '%s\n' ' Nextest run ID e0a7a5e6-5485-43fb-ad86-80de0ddfba44 with nextest profile: ci'
printf '%s\n' '    Starting 5 tests across 2 binaries (6 tests skipped)'
printf '%s\n' '        PASS [   0.015s] (1/5) fx-term::it t_ref::sgr'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    t_ref printed a line'
printf '%s\n' '    test t_ref::sgr ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s'
echo
echo
printf '%s\n' '        PASS [   0.015s] (2/5) fx-term::it t_shell::inject_zsh'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    skipped: ZDOTDIR is set in the test environment'
printf '%s\n' '    test t_shell::inject_zsh ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s'
echo
echo
printf '%s\n' '        PASS [   0.015s] (3/5) fx-term tests::unit_ok'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test tests::unit_ok ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s'
echo
echo
printf '%s\n' '        PASS [   0.016s] (4/5) fx-term::it t_ref::cursor'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test t_ref::cursor ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s'
echo
echo
printf '%s\n' '        PASS [   0.016s] (5/5) fx-term::it t_shell::inject_other'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    skipped: the login shell is /bin/bash, not zsh'
printf '%s\n' '    test t_shell::inject_other ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s'
echo
printf '%s\n' '  stderr ───'
printf '%s\n' '    stderr line of a passing test'
echo
printf '%s\n' '────────────'
printf '%s\n' '     Summary [   0.017s] 5 tests run: 5 passed, 6 skipped'
echo "test-ignored: 2"
