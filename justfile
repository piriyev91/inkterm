# Inkterm task runner. `just check` must pass offline on a clean checkout after `just setup`.

set shell := ["bash", "-euo", "pipefail", "-c"]

# List recipes.
default:
    @just --list

# esctest2 (GPL-2.0 test tool, run as a separate process, never vendored or shipped).
esctest2_url := "https://github.com/ThomasDickey/esctest2.git"
esctest2_rev := "2798f12149a19c3295e9b4853ab2da4b2eff1b2b"

# Fetch pinned crates and the pinned test tools into tools/ (git-ignored). Needs the network.
setup:
    cargo fetch --locked
    @if [ ! -d tools/esctest2/.git ]; then mkdir -p tools && git clone --quiet {{esctest2_url}} tools/esctest2; fi
    @git -C tools/esctest2 cat-file -e {{esctest2_rev}}^{commit} 2>/dev/null || git -C tools/esctest2 fetch --quiet origin
    @git -C tools/esctest2 -c advice.detachedHead=false checkout --quiet {{esctest2_rev}}
    @echo "setup: esctest2 at {{esctest2_rev}} in tools/esctest2"

# Full offline gate: format, clippy (pedantic, -D warnings), tests, T-ESC, licences/bans/sources.
check: fmt-check clippy test esc deny

fmt-check:
    cargo fmt --all -- --check

clippy:
    cargo clippy --workspace --all-targets --locked --offline -- -D warnings

test:
    cargo test --workspace --locked --offline

# T-ESC (SPEC 10): esctest2 in a PTY pane at 80x24 through the production path, compared with
# tests/esctest/known-good.txt (must pass) and known-fail.txt. Also checks that no other crate
# enables the `esctest-harness` feature (DECRQCRA discloses screen content).
esc:
    @if [ ! -f tools/esctest2/esctest/esctest.py ]; then echo "T-ESC: tools/esctest2 is missing - run 'just setup'"; exit 1; fi
    @if [ "$(git -C tools/esctest2 rev-parse HEAD)" != "{{esctest2_rev}}" ]; then echo "T-ESC: tools/esctest2 is not at the pinned commit - run 'just setup'"; exit 1; fi
    @tree="$(cargo tree --locked --offline -p inkterm-app -e features -i inkterm-term)" || { echo "T-ESC: cargo tree failed; cannot check the esctest-harness feature guard"; exit 1; }; if grep -q esctest-harness <<<"$tree"; then echo "T-ESC: inkterm-app enables esctest-harness"; exit 1; fi
    cargo run --locked --offline -q -p inkterm-term --features esctest-harness --bin esctest-harness -- tools/esctest2 tests/esctest

# vttest sections 1, 2, 8 (M1 acceptance) through the production path at 80x24, compared with
# hand-checked insta snapshots. Needs vttest (Homebrew); not part of `just check`.
vttest:
    @if ! command -v vttest >/dev/null && [ ! -x /opt/homebrew/bin/vttest ]; then echo "vttest: SKIPPED - vttest is not installed (brew install vttest)"; exit 0; fi
    cargo test --locked --offline -p inkterm-term --test vttest -- --ignored --nocapture

# Regenerate tests/esctest/*.new from a fresh run (then categorise known-fail entries by hand).
esc-lists:
    cargo run --locked --offline -q -p inkterm-term --features esctest-harness --bin esctest-harness -- tools/esctest2 tests/esctest --write-lists

deny:
    cargo deny --offline check licenses bans sources

# Advisory checks (need the network); run and record at the end of every milestone.
audit:
    @command -v cargo-audit >/dev/null || { echo "audit: cargo-audit is not installed (install it after owner approval: cargo install cargo-audit --locked)"; exit 1; }
    cargo audit
    cargo deny check advisories

# Run the terminal (M1: one window, one pane, clean rendering path); arguments go to inkterm.
run *ARGS:
    cargo run --release --locked -p inkterm-app -- {{ARGS}}

# Throughput of SPEC 9: `cat` of a generated 100 MB mixed ASCII/UTF-8 file inside Inkterm.
# Add --render-occluded when the screen is locked (no drawable).
bench-cat *ARGS:
    cargo build --release --locked -p inkterm-app
    tests/tools/throughput.sh {{ARGS}}

# Regenerate the M1 smoke screenshots in docs/m1 (scripted scenes in tests/tools/m1).
shots-m1:
    cargo build --release --locked -p inkterm-app
    target/release/inkterm --render-occluded --shot-after 2500 docs/m1/shell.png -e /bin/sh tests/tools/m1/shell.sh
    target/release/inkterm --render-occluded --shot-after 2500 docs/m1/colors.png -e /bin/sh tests/tools/m1/colors.sh
    target/release/inkterm --render-occluded --cols 100 --rows 26 --shot-after 2500 docs/m1/boxdraw.png -e /bin/sh tests/tools/m1/boxdraw.sh

# M0 look prototype window; extra arguments are passed through (see `just proto --help`).
proto *ARGS:
    cargo run --release --locked -p inkterm-render --example proto -- {{ARGS}}

# Regenerate the M0 comparison images in docs/m0 (and the reference comparisons, git-ignored:
# reference | spec preset | ref preset). The cursor zoom crop needs ImageMagick (`magick`).
shots:
    cargo build --release --locked -p inkterm-render --example proto
    target/release/examples/proto --shot docs/m0/proto-lamp-seasoned.png
    target/release/examples/proto --preset ref --shot docs/m0/proto-ref-preset.png
    target/release/examples/proto --cursor 50,15 --shot docs/m0/proto-lamp-cursor-centre.png
    target/release/examples/proto --theme daylight --shot docs/m0/proto-daylight.png
    target/release/examples/proto --plain --shot docs/m0/proto-plain.png
    target/release/examples/proto --fonts-side-by-side docs/m0/fonts-side-by-side.png
    target/release/examples/proto --compare docs/reference/ref-4.webp docs/reference/compare-ref4.png
    target/release/examples/proto --compare docs/reference/ref-8.webp docs/reference/compare-ref8.png
    target/release/examples/proto --shot target/proto-shots/cursor-full.png
    magick target/proto-shots/cursor-full.png -crop 120x70+614+1134 +repage -filter point -resize 800% docs/m0/cursor-zoom.png

# Pass A / pass B timings at 2x for docs/PERF.md.
bench-proto:
    cargo run --release --locked -p inkterm-render --example proto -- --bench
