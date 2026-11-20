# T-CI fixture (D264): fewer than 3 valid memory runs (the row is a FAIL, bench.sh exits 1).
printf '%-46s %-30s budget %-24s %s\n' "memory, one pane, 10 000 lines, 100x30 (footprint)" "2 valid runs of 5 (need 3)" "<= 150 MB" FAIL
echo "bench-mem: insufficient-runs runs=2"
exit 1
