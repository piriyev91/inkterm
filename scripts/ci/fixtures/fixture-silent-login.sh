# T-CI fixture: libtest says ok, the login zsh test returned early because the login shell is not
# zsh (silent skip pattern, shell_inject_pty.rs). Like real libtest with --nocapture.
echo "     Running unittests src/main.rs (target/release/deps/inkterm-0123abcd)"
echo "running 1 test"
echo "test shell_inject_pty::login_zsh_with_a_custom_zdotdir_reports_the_marks ... skipped: the login shell is /bin/bash, not zsh"
echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
