#!/usr/bin/env python3
"""Summarise an INKTERM_LATENCY_LOG file (SPEC 9, D105): p50 / p95 / p99 of the key -> present
latency against the 8 ms budget. Lines look like `key_to_present_us 3120`; anything else is
ignored. Usage: latency-summary.py LOG [--budget-ms 8]. Exit 1 on FAIL or an empty log.

Mode `--e2e LOG [--load B,A] [--attempt K] [--cores N]` summarises the hidden harness
(docs/specs/refactor-step0.md, B4): it reads `key_e2e` and `latency_e2e_done` lines and prints one
`bench-latency:` line (metric key_to_gpu_done, not present or photon). In that line n is the
sample count (= the keys asked for minus lost). Status is not-verified when the load is missing or
at or above half the cores, when the done line is missing (lost is then `na`), when done n - lost
differs from the sample count, or when lost is more than 1% of done n (B-3). Exit 0 when the line
was printed, 1 when there are no samples."""
import math
import subprocess
import sys


def percentile(sorted_us, p):
    # Nearest rank: the smallest value with at least p percent of the samples at or below it.
    k = max(1, math.ceil(p / 100.0 * len(sorted_us)))
    return sorted_us[k - 1]


def median(sorted_us):
    return percentile(sorted_us, 50)


def logical_cores():
    try:
        out = subprocess.run(
            ["/usr/sbin/sysctl", "-n", "hw.logicalcpu"], capture_output=True, text=True, check=True
        ).stdout
        return int(out.strip())
    except (OSError, ValueError, subprocess.CalledProcessError):
        import os

        return os.cpu_count() or 1


def e2e_main(argv):
    args = argv[1:]
    opts = {}
    del args[args.index("--e2e")]
    for name in ("--load", "--attempt", "--cores"):
        if name in args:
            i = args.index(name)
            if i + 1 >= len(args):
                print(f"latency: {name} needs a value", file=sys.stderr)
                return 2
            opts[name] = args[i + 1]
            del args[i : i + 2]
    if len(args) != 1:
        print(
            "usage: latency-summary.py --e2e LOG [--load B,A] [--attempt K] [--cores N]",
            file=sys.stderr,
        )
        return 2
    try:
        cores = int(opts["--cores"]) if "--cores" in opts else logical_cores()
    except ValueError:
        print("latency: --cores needs an integer", file=sys.stderr)
        return 2
    load = None
    if "--load" in opts:
        try:
            b, a = (float(x) for x in opts["--load"].split(","))
            load = (b, a)
        except ValueError:
            print("latency: --load needs B,A numbers", file=sys.stderr)
            return 2
    keys = ("post_recv_us", "post_snap_us", "post_submit_us", "post_gpu_us")
    cols = {k: [] for k in keys}
    done = None  # (asked, lost) of the latency_e2e_done line
    try:
        with open(args[0], encoding="utf-8", errors="replace") as f:
            for line in f:
                parts = line.split()
                if not parts:
                    continue
                if parts[0] == "key_e2e":
                    kv = dict(p.split("=", 1) for p in parts[1:] if "=" in p)
                    if all(kv.get(k, "").isdigit() for k in keys):
                        for k in keys:
                            cols[k].append(int(kv[k]))
                elif parts[0] == "latency_e2e_done":
                    kv = dict(p.split("=", 1) for p in parts[1:] if "=" in p)
                    if kv.get("n", "").isdigit() and kv.get("lost", "").isdigit():
                        done = (int(kv["n"]), int(kv["lost"]))
    except OSError as e:
        print(f"latency: cannot read the log: {e.strerror}", file=sys.stderr)
        return 2
    gpu = sorted(cols["post_gpu_us"])
    if not gpu:
        print("latency: no key_e2e samples in the log", file=sys.stderr)
        return 1
    ms = lambda us: us / 1000.0  # noqa: E731
    # An unmeasured load, a load at or above half the cores, a run without its done line (the app
    # ended early), counts that do not add up, or more than 1% lost is never ok.
    ok = load is not None and min(load) < cores / 2.0 and done is not None
    if done is not None:
        asked, lost = done
        ok = ok and asked - lost == len(gpu) and lost * 100 <= asked
    load_text = "na,na" if load is None else f"{load[0]:.2f},{load[1]:.2f}"
    print(
        f"bench-latency: n={len(gpu)} lost={done[1] if done is not None else 'na'} "
        f"metric=key_to_gpu_done p50_ms={ms(percentile(gpu, 50)):.2f} "
        f"p99_ms={ms(percentile(gpu, 99)):.2f} p999_ms={ms(percentile(gpu, 99.9)):.2f} "
        f"max_ms={ms(gpu[-1]):.2f} "
        f"recv_p50_ms={ms(median(sorted(cols['post_recv_us']))):.2f} "
        f"snap_p50_ms={ms(median(sorted(cols['post_snap_us']))):.2f} "
        f"submit_p50_ms={ms(median(sorted(cols['post_submit_us']))):.2f} "
        f"load={load_text} cores={cores} status={'ok' if ok else 'not-verified'}"
    )
    return 0


def main(argv):
    if "--e2e" in argv[1:]:
        return e2e_main(argv)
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
