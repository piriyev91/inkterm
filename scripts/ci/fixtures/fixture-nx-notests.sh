# T-CI fixture: a nextest run whose filter matches no test (`0 tests run`, exit 1).
# Real cargo-nextest 0.9.152 output (S-R1c, 2026-12-03) after a `test-runner:` first line.
echo 'test-runner: nextest 0.9.152 runner=nextest'
printf '%s\n' '────────────'
printf '%s\n' ' Nextest run ID a29d2da7-b351-46b3-b52c-f8daf3431544 with nextest profile: ci'
printf '%s\n' '    Starting 0 tests across 1 binary (660 tests skipped)'
printf '%s\n' '────────────'
printf '%s\n' '     Summary [   0.000s] 0 tests run: 0 passed, 660 skipped'
printf '%s\n' 'error: no tests to run'
printf '%s\n' '(hint: use `--no-tests` to customize)'
echo "test-ignored: 0"
exit 1
