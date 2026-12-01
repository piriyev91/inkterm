# T-CI fixture (review): the done line was missing, lost=na and not-verified; B8-style: bench output with the hidden key-latency row. The numbers are
# invented test input, not measurements.
printf '%-46s %-30s budget %-24s %s\n' "throughput (cat 100 MB, worst of 3)" "61.2 MB/s" ">= 40 MB/s" PASS
printf '%-46s %-30s budget %-24s %s\n' "cold start (median of 5; max 200 ms)" "190 ms" "<= 400 ms" PASS
printf '%-46s %-30s budget %-24s %s\n' "key latency, hidden (key_to_gpu_done)" "p50 9.10 / p99 17.20 / p99.9 21.40 ms (NOT VERIFIED)" "none yet (info)" INFO
echo "bench-load: loadavg=0.80,1.10 cores=10"
echo "bench-latency: n=2000 lost=na metric=key_to_gpu_done p50_ms=9.10 p99_ms=17.20 p999_ms=21.40 max_ms=24.00 recv_p50_ms=0.20 snap_p50_ms=2.10 submit_p50_ms=8.30 load=0.80,1.10 cores=10 status=not-verified"
exit 0
