# T-CI fixture (D264): bench memory rows, settled, peak within 300 MB.
printf '%-46s %-30s budget %-24s %s\n' "cold start (median of 5; max 200 ms)" "190 ms" "<= 400 ms" PASS
printf '%-46s %-30s budget %-24s %s\n' "memory, one pane, 10 000 lines, 100x30 (footprint)" "125.4 MB (median, 5 runs, 0 unsettled)" "<= 150 MB" PASS
printf '%-46s %-30s budget %-24s %s\n' "memory peak, 100x30 (footprint, max of 5)" "255.0 MB (phys_footprint_peak)" "<= 300 MB" PASS
printf '%-46s %-30s budget %-24s %s\n' "memory split, 100x30 (info)" "graphics 68.1 MB, malloc 45.2 MB" "none (D264)" INFO
echo "bench-mem: mem=125.4MB peak=255.0MB gpu=68.1MB runs=5 unsettled=0"
exit 0
