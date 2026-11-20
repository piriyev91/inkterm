# T-CI fixture: unusable timestamps (SKIP with proxy=); with the marker file
# $CI_FIXTURE_OUT/timestamps-variant the run also reports a failed test and exits 101.
echo "     Running tests/t_stroke.rs (target/release/deps/t_stroke-0123abcd)"
printf "test gpu::stroke_gpu ... "
echo "stroke_gpu: skipped, unusable timestamps (3 / 4 / 2 samples); wall-clock proxy: plain frame 1.20 ms, figure frame 1.31 ms, +0.110 ms"
if [ -e "$CI_FIXTURE_OUT/timestamps-variant" ]; then
    echo "test gpu::other ... FAILED"
    echo "test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
    exit 101
fi
echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
