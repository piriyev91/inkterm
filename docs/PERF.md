# Inkterm - Performance

Budgets are those of SPEC 9. Each milestone records its measurements here.

## M0 - pass A / pass B timings of the look prototype (2026-11-16)

Machine: Apple M5 (MacBook, built-in Retina 3024 x 1964), macOS 27.0.1, release build,
wgpu 30.0.2 on Metal. The reference machine of SPEC 9 is an M1, so these numbers are a lower
bound for it; re-measure on an M1 before M2 sign-off.

Command: `just bench-proto` (= `proto --bench`; `--preset ref` for the ref preset): headless, 2x scale, Courier Prime 15 pt,
default look (lamp theme, Seasoned, flicker on), 300 frames per row, offscreen `Rgba8Unorm`
target the size of the window.

- **Lamp-only frame**: the cursor moves 2 columns per frame and the lamp eases (120 ms
  follower), so the light changes every frame. CPU = ink-state map update for every cell
  (CPU lamp model) + map upload + pass B uniform write + encode + submit. Pass A is not
  re-rendered (it reuses its targets, SPEC 5.6).
- **Full redraw**: rebuild every pass A instance (whole-screen damage; glyphs already in the
  atlas) + pass A + pass B encode and submit.
- **GPU time**: begin/end-of-pass timestamp queries work for pass A but are unreliable for
  the full-screen pass B on this tile-based GPU (end sample earlier than begin in most
  frames; see docs/STACK.md "M0 build notes"). The GPU figure used against the budget is
  therefore the **wall time per frame of 300 back-to-back frames followed by a wait for the
  GPU**, which is an upper bound of GPU time per frame (it includes CPU submission, which is
  far below it).

Re-measured after the review fixes (cursor housing, presets), 2026-11-16:

| Preset, grid (window px at 2x) | Lamp-only CPU, median / p95 | of which ink map update + upload | Lamp-only wall time per frame (GPU upper bound) | Full redraw CPU, median / p95 | Full redraw pass A GPU (timestamps) | Full redraw wall time per frame |
|---|---|---|---|---|---|---|
| spec, 100x30 (1888 x 1228) | 0.078 / 0.120 ms | 0.059 / 0.101 ms | 0.573 ms | 0.127 / 0.135 ms | 0.105 ms | 0.687 ms |
| spec, 200x60 (3688 x 2368) | 0.144 / 0.148 ms | 0.124 / 0.128 ms | 2.103 ms | 0.161 / 0.173 ms | 0.272 ms | 2.404 ms |
| ref, 100x30 (1888 x 1228) | 0.060 / 0.084 ms | 0.039 / 0.054 ms | 0.586 ms | 0.116 / 0.131 ms | 0.105 ms | 0.700 ms |
| ref, 200x60 (3688 x 2368) | 0.143 / 0.154 ms | 0.123 / 0.131 ms | 2.108 ms | 0.158 / 0.178 ms | 0.272 ms | 2.385 ms |

Against SPEC 9:

| Budget | Limit | M0 measurement (200x60, 2x) | Status |
|---|---|---|---|
| Frame CPU time, lamp-only change (pass B only) | <= 1 ms | 0.144 ms median, 0.154 ms p95 (both presets) | met |
| Frame CPU time, full-screen damage (pass A + B encode) | <= 4 ms | 0.161 ms median, 0.178 ms p95 (cached glyphs) | met |
| GPU time per frame at 2x scale | <= 4 ms | <= 2.11 ms lamp-only, <= 2.40 ms full redraw (wall-time upper bound; the 200x60 window is 8.7 Mpx, larger than the built-in display) | met |

Notes:

- The ink-state map update is about 80% of the lamp-only CPU time (one lamp evaluation per
  cell, 12 000 cells at 200x60). It runs only when the eased lamp position, layout or settings
  change (SPEC 3.5).
- The full-redraw CPU figure excludes first-time glyph rasterisation (font change, new
  characters); that cost is paid once per glyph and style and is not per frame.
- Pass B cost scales with pixels (lamp field, paper fBm, emissive ink in OKLab per ink
  pixel); 0.57 ms at 2.3 Mpx and 2.1 ms at 8.7 Mpx.
- Not measured in M0 (no terminal core yet): key latency, throughput, idle CPU, memory,
  cold start, resize. Flicker frames are capped at 30 fps in the prototype window and no
  frames are requested while the window reports itself occluded.

## M1 - terminal core on screen (2026-11-16)

Machine as for M0 (Apple M5, macOS 27.0.1, release build, Courier Prime 15 pt at 2x, clean
rendering path). The screen was **locked** during these runs, so the window had no drawable:
all figures use `--render-occluded`, which renders every frame offscreen at the window size,
paced at 60 Hz, and waits for the GPU after each frame instead of presenting (D35).
Re-measure with a visible window at the M1 review.

### Throughput (`just bench-cat --render-occluded`, `tests/tools/throughput.sh`)

The script generates `target/bench/mixed-100mb.txt` once: exactly 100 000 000 bytes of lines
mixing ASCII words, Latin accents, Cyrillic, Greek, CJK, box drawing, emoji and SGR colour
changes. `inkterm --bench-cat FILE` runs `/bin/cat FILE` as the pane command, renders
normally and prints the result when the child exits. "Max frame gap" is the longest interval
between two rendered frames (including start -> first frame and last frame -> exit).

| Grid | Runs | MB/s | Frames | Max frame gap |
|---|---|---|---|---|
| 80x24 (1528 x 1000 px) | 4 | 89.2 / 89.8 / 90.1 / 90.3 | 53-54 in about 1.11 s | 25.8 - 42.3 ms |
| 200x60 (3688 x 2368 px) | 1 | 75.5 | 52 in 1.33 s | 38.3 ms |
| 80x24, no drawable and no fallback (parse only, for reference) | 1 | 95.7 | 0 | - |

Against SPEC 9 (`>= 40 MB/s`, no frame gap `> 100 ms`): **met** at both sizes. The last
screen after a held `cat` of the file shows the file's final partial line (`--hold`), so no
output is lost at child exit in these runs.

### Idle (`INKTERM_LOG=debug`, frame counter lines in `~/Library/Logs/Inkterm/inkterm.log`)

`inkterm --render-occluded --exit-after 8000 [-e /bin/sh]`, counting `frame` debug lines with
a timestamp of 3 s or later (the prompt is up after about 1 s):

| Pane command | Frames in total | Frames in 3 - 8 s (idle prompt, 5 s) |
|---|---|---|
| login shell (user's zsh with rc files) | 7 (start-up) | **0** |
| `/bin/sh` | 2 (start-up) | **0** |

Budget "0 frames rendered" at an idle static screen: **met**. Idle CPU was not measured.

### Start-up (informational)

`first frame after process start` (info log) with `-e /bin/sh -c 'printf ...'`, warm caches:
139 / 156 / 141 ms; fonts (system font database + bundled Courier Prime) load in 28-60 ms.
This is not yet the SPEC 9 cold-start metric (it needs `tests/tools/echo-loop` and a cold
cache); recorded for trend only.

Not measured in M1: key latency (needs a visible window and `tests/tools/echo-loop`), idle
CPU, memory, resize timing, GPU time with presents.
