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
check: fmt-check clippy test esc deny single-pane-guard

# inkterm-app must not see the renderer's single-pane shortcuts (they address PaneId::PRIMARY,
# not the app's layout-id panes): it has to build without them and never enable the feature.
single-pane-guard:
    cargo check -p inkterm-app --all-targets --locked --offline
    @if cargo tree --locked --offline -p inkterm-app -e features -i inkterm-render | grep -q single-pane; then echo "inkterm-app enables single-pane"; exit 1; fi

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

# D119: the hotkey panel shown, hidden, then quit or closed through the real window path
# (real windows: needs a GUI session, so not part of `just check`).
e2e-hotkey:
    cargo test --locked --offline -p inkterm-app --test hotkey_lifecycle -- --ignored --test-threads=1

# Advisory checks (need the network); run and record at the end of every milestone.
audit:
    @command -v cargo-audit >/dev/null || { echo "audit: cargo-audit is not installed (install it after owner approval: cargo install cargo-audit --locked)"; exit 1; }
    cargo audit
    cargo deny check advisories

# Run the terminal (M1: one window, one pane, clean rendering path); arguments go to inkterm.
run *ARGS:
    cargo run --release --locked -p inkterm-app -- {{ARGS}}

# arm64 only for now (universal arm64 + x86_64 via lipo is M6). Fonts and sounds are compiled
# into the binary (`include_bytes!`); the shell-integration scripts go to
# Contents/Resources/shell-integration/, where `inkterm shell-integration <shell>` looks (FR-SH-4).
# Build target/release/Inkterm.app (SPEC 5.8): release binary, Info.plist, icon, shell-integration scripts, ad-hoc signature.
bundle:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --release --locked -p inkterm-app
    version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
    app=target/release/Inkterm.app
    rm -rf "$app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    sed "s/@VERSION@/$version/g" assets/macos/Info.plist > "$app/Contents/Info.plist"
    plutil -lint -s "$app/Contents/Info.plist"
    printf 'APPL????' > "$app/Contents/PkgInfo"
    cp target/release/inkterm "$app/Contents/MacOS/inkterm"
    cp assets/macos/Inkterm.icns "$app/Contents/Resources/Inkterm.icns"
    mkdir -p "$app/Contents/Resources/shell-integration"
    for sh in zsh bash fish; do
        install -m 0644 "assets/shell-integration/inkterm.$sh" "$app/Contents/Resources/shell-integration/inkterm.$sh"
    done
    codesign --force --sign - --timestamp=none "$app"
    codesign --verify --strict "$app"
    echo "bundle: $app $version ($(lipo -archs "$app/Contents/MacOS/inkterm"))"

# Run after editing the SVG and commit both.
# Render assets/macos/icon.svg into assets/macos/Inkterm.icns (macOS sips + iconutil).
icon:
    #!/usr/bin/env bash
    set -euo pipefail
    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT
    set="$work/Inkterm.iconset"
    mkdir "$set"
    sips -s format png assets/macos/icon.svg --out "$work/1024.png" >/dev/null
    for s in 16 32 128 256 512; do
        sips -z "$s" "$s" "$work/1024.png" --out "$set/icon_${s}x${s}.png" >/dev/null
        d=$((s * 2))
        sips -z "$d" "$d" "$work/1024.png" --out "$set/icon_${s}x${s}@2x.png" >/dev/null
    done
    iconutil -c icns "$set" -o assets/macos/Inkterm.icns
    echo "icon: assets/macos/Inkterm.icns"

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

# Regenerate the M2 screenshots in docs/m2 (scripted scenes in tests/tools/m2) and the
# git-ignored side-by-side with reference screenshot 8 (needs ImageMagick `magick`).
# `--render-occluded --focus on`: also works on a locked screen, drawn as the key window.
shots-m2:
    cargo build --release --locked -p inkterm-app
    target/release/inkterm --render-occluded --focus on --shot-after 4500 docs/m2/lamp-shell.png -e /bin/sh tests/tools/m2/shell.sh
    target/release/inkterm --render-occluded --focus on --theme daylight --shot-after 4500 docs/m2/daylight.png -e /bin/sh tests/tools/m2/shell.sh
    target/release/inkterm --render-occluded --focus on --plain --shot-after 4500 docs/m2/plain.png -e /bin/sh tests/tools/m2/shell.sh
    target/release/inkterm --render-occluded --focus on --shot-after 3000 docs/m2/reading-mode.png -e /bin/sh tests/tools/m2/reading.sh
    target/release/inkterm --render-occluded --focus on --shot-after 3000 docs/m2/lamp-vim-colors.png -e /bin/sh tests/tools/m2/vim.sh
    target/release/inkterm --render-occluded --focus on --colors exact --shot-after 3000 docs/m2/lamp-vim-colors-exact.png -e /bin/sh tests/tools/m2/vim.sh
    target/release/inkterm --render-occluded --focus on --font-size 40 --cols 20 --rows 4 --shot-after 2500 target/m2-guide.png -e /bin/sh tests/tools/m2/guide.sh
    magick target/m2-guide.png -gravity center -crop 50%x60%+0+0 +repage -filter point -resize 200% docs/m2/cursor-guide.png
    @if [ -f docs/reference/ref-8.webp ]; then magick docs/reference/ref-8.webp -resize x1000 target/m2-ref8.png && magick target/m2-ref8.png docs/m2/lamp-shell.png +append docs/reference/compare-m2-ref8.png && echo "wrote docs/reference/compare-m2-ref8.png"; else echo "docs/reference/ref-8.webp missing: comparison skipped"; fi

# M2 look proposals for the owner's review (pending owner, docs/DEVIATIONS.md D52-D54):
# lamp-half45.png = spec 76 | half_angle 45; lamp-candidates.png = spec | candidate a | b;
# lamp-soft.png = spec | spec soft (top), candidate a soft | b soft (bottom), D55;
# font weights; shadow-legibility.png = current | emissive Y 0.80 | ambient 0.40 + vignette 0.
# Needs `magick`.
shots-m2-proposals:
    cargo build --release --locked -p inkterm-app
    target/release/inkterm --render-occluded --focus on --lamp-set half_angle=45 --shot-after 4500 target/m2-ha45.png -e /bin/sh tests/tools/m2/shell.sh
    target/release/inkterm --render-occluded --focus on --lamp-candidate a --shot-after 4500 target/m2-cand-a.png -e /bin/sh tests/tools/m2/shell.sh
    target/release/inkterm --render-occluded --focus on --lamp-candidate b --shot-after 4500 target/m2-cand-b.png -e /bin/sh tests/tools/m2/shell.sh
    magick docs/m2/lamp-shell.png target/m2-ha45.png -resize 50% +append docs/m2/lamp-half45.png
    magick docs/m2/lamp-shell.png target/m2-cand-a.png target/m2-cand-b.png -resize 50% +append docs/m2/lamp-candidates.png
    target/release/inkterm --render-occluded --focus on --lamp-soft --shot-after 4500 target/m2-soft.png -e /bin/sh tests/tools/m2/shell.sh
    target/release/inkterm --render-occluded --focus on --lamp-soft --lamp-candidate a --shot-after 4500 target/m2-soft-a.png -e /bin/sh tests/tools/m2/shell.sh
    target/release/inkterm --render-occluded --focus on --lamp-soft --lamp-candidate b --shot-after 4500 target/m2-soft-b.png -e /bin/sh tests/tools/m2/shell.sh
    magick \( docs/m2/lamp-shell.png target/m2-soft.png +append \) \( target/m2-soft-a.png target/m2-soft-b.png +append \) -append -resize 50% docs/m2/lamp-soft.png
    target/release/inkterm --render-occluded --focus on --emissive-y 0.80 --shot-after 4500 target/m2-shadow-y80.png -e /bin/sh tests/tools/m2/shell.sh
    target/release/inkterm --render-occluded --focus on --lamp-set ambient=0.40 --vignette 0 --shot-after 4500 target/m2-shadow-amb40.png -e /bin/sh tests/tools/m2/shell.sh
    magick docs/m2/lamp-shell.png target/m2-shadow-y80.png target/m2-shadow-amb40.png -resize 50% +append docs/m2/shadow-legibility.png
    target/release/inkterm --render-occluded --focus on --plain --cols 60 --rows 5 --shot-after 2000 target/m2-f1.png -e /bin/sh tests/tools/m2/fonts.sh "Courier Prime regular"
    target/release/inkterm --render-occluded --focus on --plain --cols 60 --rows 5 --font-weight bold --shot-after 2000 target/m2-f2.png -e /bin/sh tests/tools/m2/fonts.sh "Courier Prime --font-weight bold (real Bold face)"
    target/release/inkterm --render-occluded --focus on --plain --cols 60 --rows 5 --font-embolden 0.3 --shot-after 2000 target/m2-f3.png -e /bin/sh tests/tools/m2/fonts.sh "Courier Prime regular --font-embolden 0.3"
    target/release/inkterm --render-occluded --focus on --plain --cols 60 --rows 5 --font-weight medium --shot-after 2000 target/m2-f4.png -e /bin/sh tests/tools/m2/fonts.sh "Courier Prime --font-weight medium (synthetic)"
    target/release/inkterm --render-occluded --focus on --plain --cols 60 --rows 5 --font "IBM Plex Mono" --font-file assets/fonts/ibm-plex-mono/IBMPlexMono-Regular.ttf --font-file assets/fonts/ibm-plex-mono/IBMPlexMono-Bold.ttf --font-weight medium --shot-after 2000 target/m2-f5.png -e /bin/sh tests/tools/m2/fonts.sh "IBM Plex Mono medium (synthetic: no Medium face bundled)"
    target/release/inkterm --render-occluded --focus on --plain --cols 60 --rows 5 --font "IBM Plex Mono" --font-file assets/fonts/ibm-plex-mono/IBMPlexMono-Regular.ttf --font-file assets/fonts/ibm-plex-mono/IBMPlexMono-Bold.ttf --font-weight semibold --shot-after 2000 target/m2-f6.png -e /bin/sh tests/tools/m2/fonts.sh "IBM Plex Mono semibold (nearest face: Bold)"
    target/release/inkterm --render-occluded --focus on --plain --cols 60 --rows 5 --font "Monaspace Xenon" --font-file assets/fonts/monaspace-xenon/MonaspaceXenon-Regular.otf --font-file assets/fonts/monaspace-xenon/MonaspaceXenon-Bold.otf --font-weight medium --shot-after 2000 target/m2-f7.png -e /bin/sh tests/tools/m2/fonts.sh "Monaspace Xenon medium (synthetic: no Medium face bundled)"
    magick target/m2-f1.png target/m2-f2.png target/m2-f3.png target/m2-f4.png target/m2-f5.png target/m2-f6.png target/m2-f7.png -background '#0F0B0A' -gravity northwest -append +repage docs/m2/font-weights.png
