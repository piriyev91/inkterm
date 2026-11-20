# T-CI fixture: libtest says ok, the test returned early (silent skip pattern 1). Like real
# libtest with --nocapture: the test's own line continues the `test x ... ` line.
echo "     Running tests/t_gpu.rs (target/release/deps/t_gpu-0123abcd)"
echo "running 1 test"
echo "test gpu::stroke ... skipped: no Metal adapter (fixture)"
echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
