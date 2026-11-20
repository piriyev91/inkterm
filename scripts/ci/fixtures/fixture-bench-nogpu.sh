# T-CI fixture (D264): the graphics category is missing: gpu=n/a, never a silent 0.
printf '%-46s %-30s budget %-24s %s\n' "memory, one pane, 10 000 lines, 100x30 (footprint)" "125.4 MB (median, 5 runs, 0 unsettled)" "<= 150 MB" PASS
printf '%-46s %-30s budget %-24s %s\n' "memory peak, 100x30 (footprint, max of 5)" "255.0 MB (phys_footprint_peak)" "<= 300 MB" PASS
printf '%-46s %-30s budget %-24s %s\n' "memory split, 100x30 (info)" "graphics n/a (category missing), malloc 45.2 MB" "none (D264)" INFO
printf '%-46s %-30s budget %-24s %s\n' "cold start (median of 5; max 200 ms)" "190 ms" "<= 400 ms" PASS
echo "bench-mem: mem=125.4MB peak=255.0MB gpu=n/a runs=5 unsettled=0"
