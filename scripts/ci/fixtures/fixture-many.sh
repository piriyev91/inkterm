# T-CI fixture: 30 failing libtest tests (exit 101).
echo "     Running tests/many.rs (target/debug/deps/${FIXTURE_BIN:-many}-0123abcd)"
n=1
while [ "$n" -le 30 ]; do
    echo "test m::t$n ... FAILED"
    n=$((n + 1))
done
echo "test result: FAILED. 0 passed; 30 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
exit 101
