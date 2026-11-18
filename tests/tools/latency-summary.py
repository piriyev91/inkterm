#!/usr/bin/env python3
"""Summarise an INKTERM_LATENCY_LOG file (SPEC 9, D105): p50 / p95 / p99 of the key -> present
latency against the 8 ms budget. Lines look like `key_to_present_us 3120`; anything else is
ignored. Usage: latency-summary.py LOG [--budget-ms 8]. Exit 1 on FAIL or an empty log."""
import math
import sys


def percentile(sorted_us, p):
    # Nearest rank: the smallest value with at least p percent of the samples at or below it.
    k = max(1, math.ceil(p / 100.0 * len(sorted_us)))
    return sorted_us[k - 1]


def main(argv):
    budget_ms = 8.0
    args = argv[1:]
    if "--budget-ms" in args:
        i = args.index("--budget-ms")
        try:
            budget_ms = float(args[i + 1])
        except (IndexError, ValueError):
            print("latency: --budget-ms needs a number", file=sys.stderr)
            return 2
        del args[i : i + 2]
    if len(args) != 1:
        print("usage: latency-summary.py LOG [--budget-ms MS]", file=sys.stderr)
        return 2
    samples = []
    try:
        with open(args[0], encoding="utf-8", errors="replace") as f:
            for line in f:
                parts = line.split()
                if len(parts) == 2 and parts[0] == "key_to_present_us" and parts[1].isdigit():
                    samples.append(int(parts[1]))
    except OSError as e:
        print(f"latency: cannot read the log: {e.strerror}", file=sys.stderr)
        return 2
    if not samples:
        print("latency: no samples in the log")
        return 1
    samples.sort()
    p50, p95, p99 = (percentile(samples, p) / 1000.0 for p in (50, 95, 99))
    status = "PASS" if p99 <= budget_ms else "FAIL"
    print(
        f"key latency: {len(samples)} keys, p50 {p50:.2f} ms, p95 {p95:.2f} ms, "
        f"p99 {p99:.2f} ms, max {samples[-1] / 1000.0:.2f} ms; budget p99 <= {budget_ms:g} ms {status}"
    )
    if len(samples) < 200:
        print("latency: fewer than 200 keys; type for the full 60 s")
    return 0 if status == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
