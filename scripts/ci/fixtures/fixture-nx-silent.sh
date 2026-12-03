# T-CI fixture: a nextest run whose passing tests print the silent-skip line (stderr block, indented).
# Real cargo-nextest 0.9.152 output (S-R1c, 2026-12-03) after a `test-runner:` first line.
echo 'test-runner: nextest 0.9.152 runner=nextest'
printf '%s\n' '────────────'
printf '%s\n' ' Nextest run ID 4f29f9ff-36d3-4dc1-aaac-e6c2ff22833f with nextest profile: ci'
printf '%s\n' '    Starting 15 tests across 1 binary (645 tests skipped)'
printf '%s\n' '        PASS [   0.037s] ( 1/15) inkterm-app::bin/inkterm shell_inject_pty::the_shipped_zsh_folder_holds_only_zshenv'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::the_shipped_zsh_folder_holds_only_zshenv ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.00s'
echo
echo
printf '%s\n' '        PASS [   0.087s] ( 2/15) inkterm-app::bin/inkterm shell_inject_pty::bash_viminit_points_at_the_bundled_vimrc'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::bash_viminit_points_at_the_bundled_vimrc ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.07s'
echo
echo
printf '%s\n' '        PASS [   0.110s] ( 3/15) inkterm-app::bin/inkterm shell_inject_pty::bare_bash_reports_the_marks_through_rcfile'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::bare_bash_reports_the_marks_through_rcfile ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.09s'
echo
echo
printf '%s\n' '        PASS [   0.115s] ( 4/15) inkterm-app::bin/inkterm shell_inject_pty::a_nested_zsh_is_not_injected_again'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::a_nested_zsh_is_not_injected_again ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.08s'
echo
echo
printf '%s\n' '        PASS [   0.144s] ( 5/15) inkterm-app::bin/inkterm shell_inject_pty::bash_viminit_stays_unset_for_a_user_vimrc_or_the_option_off'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::bash_viminit_stays_unset_for_a_user_vimrc_or_the_option_off ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.12s'
echo
echo
printf '%s\n' '        PASS [   0.013s] ( 6/15) inkterm-app::bin/inkterm shell_inject_pty::zsh_with_no_zdotdir_keeps_history_and_rc_in_home'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::zsh_with_no_zdotdir_keeps_history_and_rc_in_home ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.00s'
echo
printf '%s\n' '  stderr ───'
printf '%s\n' '    skipped: ZDOTDIR is set in the test environment (run with env -i)'
echo
printf '%s\n' '        PASS [   0.164s] ( 7/15) inkterm-app::bin/inkterm shell_inject_pty::the_user_environment_is_restored_after_startup'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::the_user_environment_is_restored_after_startup ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.13s'
echo
echo
printf '%s\n' '        PASS [   0.086s] ( 8/15) inkterm-app::bin/inkterm shell_inject_pty::zsh_viminit_points_at_the_bundled_vimrc'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::zsh_viminit_points_at_the_bundled_vimrc ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.07s'
echo
echo
printf '%s\n' '        PASS [   0.206s] ( 9/15) inkterm-app::bin/inkterm shell_inject_pty::a_manual_source_line_adds_no_second_set_of_markers'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::a_manual_source_line_adds_no_second_set_of_markers ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.19s'
echo
echo
printf '%s\n' '        PASS [   0.207s] (10/15) inkterm-app::bin/inkterm shell_inject_pty::login_zsh_with_a_custom_zdotdir_reports_the_marks'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::login_zsh_with_a_custom_zdotdir_reports_the_marks ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.18s'
echo
echo
printf '%s\n' '        PASS [   0.124s] (11/15) inkterm-app::bin/inkterm shell_inject_pty::zsh_with_a_custom_zdotdir_keeps_history_in_zdotdir'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::zsh_with_a_custom_zdotdir_keeps_history_in_zdotdir ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.11s'
echo
echo
printf '%s\n' '        PASS [   0.174s] (12/15) inkterm-app::bin/inkterm shell_inject_pty::zsh_viminit_stays_unset_for_a_user_vimrc_or_the_option_off'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::zsh_viminit_stays_unset_for_a_user_vimrc_or_the_option_off ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.16s'
echo
echo
printf '%s\n' '        PASS [   0.295s] (13/15) inkterm-app::bin/inkterm shell_inject_pty::a_neovim_config_leaves_viminit_unset'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::a_neovim_config_leaves_viminit_unset ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.28s'
echo
echo
printf '%s\n' '        PASS [   0.526s] (14/15) inkterm-app::bin/inkterm shell_inject_pty::oh_my_zsh_style_rc_keeps_history_and_dump_in_zdotdir'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::oh_my_zsh_style_rc_keeps_history_and_dump_in_zdotdir ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 0.51s'
echo
echo
printf '%s\n' '        PASS [   5.050s] (15/15) inkterm-app::bin/inkterm shell_inject_pty::without_injection_a_zsh_reports_no_marks'
printf '%s\n' '  stdout ───'
echo
printf '%s\n' '    running 1 test'
printf '%s\n' '    test shell_inject_pty::without_injection_a_zsh_reports_no_marks ... ok'
echo
printf '%s\n' '    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 659 filtered out; finished in 5.03s'
echo
echo
printf '%s\n' '────────────'
printf '%s\n' '     Summary [   5.088s] 15 tests run: 15 passed, 645 skipped'
echo "test-ignored: 0"
