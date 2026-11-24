# T-CI fixture: libtest says ok, the zsh injection test returned early because ZDOTDIR is set in
# the test environment (silent skip pattern, shell_inject_pty.rs). Like real libtest with --nocapture.
echo "     Running unittests src/main.rs (target/release/deps/inkterm-0123abcd)"
echo "running 1 test"
echo "test shell_inject_pty::zdotdir_unset_case ... skipped: ZDOTDIR is set in the test environment (run with env -i)"
echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
