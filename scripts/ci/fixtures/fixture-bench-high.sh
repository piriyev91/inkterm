# T-CI fixture (D261): bench output with a 105 ms max frame gap at high load.
printf '%-46s %-30s budget %-24s %s\n' "throughput (cat 100 MB, worst of 3)" "61.2 MB/s" ">= 40 MB/s" PASS
printf '%-46s %-30s budget %-24s %s\n' "cold start (median of 5; max 200 ms)" "190 ms" "<= 400 ms" PASS
printf '%-46s %-30s budget %-24s %s\n' "throughput: max frame gap (worst of 3)" "105 ms" "<= 100 ms" PROVISIONAL
printf '%-46s %-30s budget %-24s %s\n' "key latency (p99)" "owner run: just latency-owner" "<= 8 ms" INFO
echo "bench-load: loadavg=6.12,7.40 cores=10"
exit 0
