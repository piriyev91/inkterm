# T-CI fixture: a failing libtest block (exit 101, like cargo test).
echo "     Running tests/fx.rs (target/debug/deps/fx-0123abcd)"
echo "running 2 tests"
echo "test fx::passes ... ok"
echo "test fx::fails ... FAILED"
echo
echo "failures:"
echo "    fx::fails"
echo
echo "test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
exit 101
