# Inkterm task runner. `just check` must pass offline on a clean checkout after `just setup`.

set shell := ["bash", "-euo", "pipefail", "-c"]
set positional-arguments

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

# Automated test run (D250..D260, docs/specs/ci.md): every stage of the profile (`full` by default,
# `fast` for the pre-commit hook) isolated from the environment, one log per stage and the
# summary target/ci/last.txt. Stage names run only those stages: `just ci full e2e-fall`.
ci profile="full" *stages:
    scripts/ci/run.sh "$@"

# Static checks of the ci tooling (recipe coverage, workflow pins, hooks, temp dirs); a `just ci` stage.
ci-meta:
    scripts/ci/meta.sh

# T-CI (D260): the ci driver and the git hooks against fixtures; a `just ci` stage.
ci-selftest:
    scripts/ci/selftest.sh

# Activate the versioned git hooks of scripts/hooks (pre-commit: `just ci fast`; pre-push: `just ci`).
install-hooks:
    #!/usr/bin/env bash
    set -euo pipefail
    cur="$(git config --local --get core.hooksPath || true)"
    if [ -n "$cur" ] && [ "$cur" != "scripts/hooks" ]; then echo "install-hooks: core.hooksPath is already set to '$cur'; not changing it"; exit 1; fi
    git config --local core.hooksPath scripts/hooks
    echo "install-hooks: core.hooksPath = $(git config --local --get core.hooksPath)"

# Install the client-side push guard (scripts/git/pre-push) into .git/hooks/pre-push.
setup-hooks:
    #!/usr/bin/env bash
    set -euo pipefail
    hooks="$(git rev-parse --git-path hooks)"
    mkdir -p "$hooks"
    install -m 0755 scripts/git/pre-push "$hooks/pre-push"
    echo "setup-hooks: installed $hooks/pre-push"

# Remove the git hooks again (only when core.hooksPath is scripts/hooks).
uninstall-hooks:
    #!/usr/bin/env bash
    set -euo pipefail
    cur="$(git config --local --get core.hooksPath || true)"
    if [ "$cur" = "scripts/hooks" ]; then git config --local --unset core.hooksPath; echo "uninstall-hooks: core.hooksPath unset"; else echo "uninstall-hooks: core.hooksPath is '${cur:-unset}', not scripts/hooks; nothing changed"; fi

# Full offline gate: format, clippy (pedantic, -D warnings), tests, T-ESC, licences/bans/sources.
check: fmt-check clippy test esc deny single-pane-guard net-guard fuzz-check

# Pre-release gate (D232): `just check`, then the asset credits (no `TODO(owner)` in ASSETS.md or
# NOTICE, every shipped Lottie file has a NOTICE entry, assets/lottie-src/ is not tracked).
check-release: check
    scripts/release-guard.sh

# inkterm-app must not see the renderer's single-pane shortcuts (they address PaneId::PRIMARY,
# not the app's layout-id panes): it has to build without them and never enable the feature.
single-pane-guard:
    cargo check -p inkterm-app --all-targets --locked --offline
    @if cargo tree --locked --offline -p inkterm-app -e features -i inkterm-render | grep -q single-pane; then echo "inkterm-app enables single-pane"; exit 1; fi

# SEC-7 / D138: the app opens no network sockets. Fails when a networking crate shows up in the
# normal or build dependency tree of either macOS target, or when the app's own non-test source
# uses a direct network API. The IPC uses a Unix socket (UnixStream / UnixListener are allowed).
# `url` is not on the list: it is not in the graph today, and it is only a parser (no sockets).
net_crates := "hyper|reqwest|ureq|rustls|native-tls|openssl|openssl-sys|ring|socket2|tokio|mio|h2|quinn|curl|curl-sys|objc2-web-kit"
net_apis := "TcpStream|UdpSocket|TcpListener|WKWebView|NSURLRequest|NSURLSession|NSURLConnection|CFNetwork|CFSocket|CFStream|NWConnection|ToSocketAddrs|SocketAddr|libc::socket|libc::connect"

# SEC-7 no-network guard: no network crates in the dependency tree, no direct network APIs in app source.
net-guard:
    @for target in aarch64-apple-darwin x86_64-apple-darwin; do tree="$(cargo tree -e normal,build --target "$target" --locked --offline --prefix none)" || { echo "net-guard: cargo tree failed for $target"; exit 1; }; grep -q '^inkterm-app v' <<<"$tree" || { echo "net-guard: empty tree for $target"; exit 1; }; hits="$(grep -E '^({{net_crates}}) v' <<<"$tree" | sort -u || true)"; if [ -n "$hits" ]; then echo "net-guard: network crate in the $target dependency tree (SEC-7):"; echo "$hits"; exit 1; fi; done
    @hits="$(grep -rnwE '{{net_apis}}' crates --include='*.rs' | grep -vE '/(tests?|benches)/|/tests\.rs:' || true)"; if [ -n "$hits" ]; then echo "net-guard: direct network API in app source (SEC-7):"; echo "$hits"; exit 1; fi
    @echo "net-guard: ok (no network crates on aarch64 / x86_64, no direct network APIs)"

fmt-check:
    cargo fmt --all -- --check

clippy:
    cargo clippy --workspace --all-targets --locked --offline -- -D warnings
    cargo clippy -p inkterm-app --all-targets --features soak --locked --offline -- -D warnings
    cargo clippy -p inkterm-app --all-targets --features e2e-hooks --locked --offline -- -D warnings
    cargo clippy -p inkterm-askpass --all-targets --features test-keychain --locked --offline -- -D warnings

# Every line runs even when an earlier one fails (D251); the recipe still fails.
test:
    #!/usr/bin/env bash
    set -uo pipefail
    rc=0
    cargo test --workspace --locked --offline --no-fail-fast -- --nocapture || rc=1
    cargo test -p inkterm-app --features soak --locked --offline --no-fail-fast --lib soak:: -- --nocapture || rc=1
    just askpass-test || rc=1
    exit "$rc"

# T-HOST: the password helper with the real ssh over a pipe and a keychain file of its own. No port,
# no network, and never the login keychain.
askpass-test:
    cargo test -p inkterm-askpass --features test-keychain --locked --offline

# By hand: shows one Touch ID question on the screen, with a test password and no network.
askpass-touch:
    cargo test -p inkterm-askpass --features test-keychain --locked --offline --test it -- --ignored --nocapture touch_id_on_the_screen

# `just ci fast` stage (D251): the workspace line of `clippy` only.
clippy-fast:
    cargo clippy --workspace --all-targets --locked --offline -- -D warnings

# `just ci fast` stage (D251): unit tests in src/ only (no tests/ targets, no doc tests), through
# scripts/test-run.sh (refactor step 1, D-R1-11, D-R1-58).
test-unit:
    @scripts/test-run.sh unit

# T-ESC (SPEC 10): esctest2 in a PTY pane at 80x24 through the production path, compared with
# tests/esctest/known-good.txt (must pass) and known-fail.txt. Also checks that no other crate
# enables the `esctest-harness` feature (DECRQCRA discloses screen content).
esc:
    @if [ ! -f tools/esctest2/esctest/esctest.py ]; then echo "T-ESC: tools/esctest2 is missing - run 'just setup'"; exit 1; fi
    @if [ "$(git -C tools/esctest2 rev-parse HEAD)" != "{{esctest2_rev}}" ]; then echo "T-ESC: tools/esctest2 is not at the pinned commit - run 'just setup'"; exit 1; fi
    @tree="$(cargo tree --locked --offline -p inkterm-app -e features -i inkterm-term)" || { echo "T-ESC: cargo tree failed; cannot check the esctest-harness feature guard"; exit 1; }; if grep -q esctest-harness <<<"$tree"; then echo "T-ESC: inkterm-app enables esctest-harness"; exit 1; fi
    cargo run --locked --offline -q -p inkterm-term --features esctest-harness --bin esctest-harness -- tools/esctest2 tests/esctest

# vttest sections 1, 2, 3, 6, 8, 10 (M1 acceptance, D109) through the production path at 80x24,
# compared with hand-checked insta snapshots; sections 4, 5, 7, 9, 11 are the manual checklist in
# docs/TESTING.md. Needs vttest (Homebrew); skips with a message without it; not part of `just check`.
vttest:
    @if ! command -v vttest >/dev/null && [ ! -x /opt/homebrew/bin/vttest ]; then echo "vttest: SKIPPED - vttest is not installed (brew install vttest)"; exit 0; fi
    cargo test --locked --offline -p inkterm-term --test it -- --ignored --nocapture vttest::

# Regenerate tests/esctest/*.new from a fresh run (then categorise known-fail entries by hand).
esc-lists:
    cargo run --locked --offline -q -p inkterm-term --features esctest-harness --bin esctest-harness -- tools/esctest2 tests/esctest --write-lists

deny:
    cargo deny --offline check licenses bans sources

# T-FUZZ (SPEC 10, D103): cargo-fuzz targets in fuzz/, built with one pinned nightly through
# rustup (keg-only Homebrew formula); the stable build never uses it. Seed corpora are checked
# in at fuzz/corpus/<target>; runs write new inputs to target/fuzz-work/<target>, never to the
# checked-in corpus. Reproducers land in fuzz/artifacts/<target>/.
fuzz_nightly := "nightly-2026-11-15"
fuzz_targets := "pty_stream kitty_graphics sixel iterm_osc1337 key_encoder config_parser mux_frames"

# D130: type-check the fuzz crate (its own workspace, so the steps above never build it) so API
# drift fails the gate. Skipped with a notice when the pinned nightly is not installed.
fuzz-check:
    #!/usr/bin/env bash
    set -euo pipefail
    export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
    if ! command -v rustup >/dev/null || ! rustup run {{fuzz_nightly}} rustc -V >/dev/null 2>&1; then echo "fuzz-check: SKIPPED - toolchain {{fuzz_nightly}} is not installed (D103)"; exit 0; fi
    cargo +{{fuzz_nightly}} check --locked --offline --manifest-path fuzz/Cargo.toml --bins

# Fuzz one target for SECS seconds (default 60): pty_stream kitty_graphics sixel iterm_osc1337 key_encoder config_parser mux_frames.
fuzz target secs="60":
    #!/usr/bin/env bash
    set -euo pipefail
    export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
    case " {{fuzz_targets}} " in *" {{target}} "*) ;; *) echo "fuzz: unknown target '{{target}}' (one of: {{fuzz_targets}})"; exit 1;; esac
    command -v cargo-fuzz >/dev/null || { echo "fuzz: cargo-fuzz is not installed (cargo +{{fuzz_nightly}} install cargo-fuzz --locked)"; exit 1; }
    mkdir -p "target/fuzz-work/{{target}}"
    cargo +{{fuzz_nightly}} fuzz run --fuzz-dir fuzz "{{target}}" "target/fuzz-work/{{target}}" "fuzz/corpus/{{target}}" -- -max_total_time={{secs}} -rss_limit_mb=2048

# `just check-long` fuzz part: 2 minutes per target (T-FUZZ).
check-long: (fuzz-all "120")

# M6 gate (T-FUZZ): 30 CPU-minutes (one process, 1800 s) per target, 3.5 hours for the seven targets.
fuzz-gate: (fuzz-all "1800")

# Every fuzz target for SECS seconds each; a crash does not stop the others, the recipe fails at the end.
fuzz-all secs:
    #!/usr/bin/env bash
    set -uo pipefail
    failed=""
    for t in {{fuzz_targets}}; do
        echo "== fuzz $t ({{secs}} s) =="
        just fuzz "$t" {{secs}} || failed="$failed $t"
    done
    if [ -n "$failed" ]; then echo "fuzz: crashes or failures in:$failed (reproducers in fuzz/artifacts/)"; exit 1; fi
    echo "fuzz: all targets clean"

# D119: the hotkey panel shown, hidden, then quit or closed through the real window path
# (real windows: needs a GUI session, so not part of `just check`).
e2e-hotkey:
    cargo test --locked --offline -p inkterm-app --test it -- --ignored --test-threads=1 hotkey_lifecycle::

# T-FALL real path: the real binary, hidden (--bench-hidden, never a visible window), a real PTY
# clearing its screen: a fall ran, ended, and nothing rendered afterwards (needs a GUI session).
e2e-fall:
    cargo test --locked --offline -p inkterm-app --test it -- --ignored --test-threads=1 fall_e2e::

# T-LAMP real path (D245): the real binary, hidden (--bench-hidden, never a visible window), a child
# that types, presses Enter, clears and prints in a hidden tab: Enter slides, clear and a pane
# switch crossfade, a hidden tab's output never sweeps (needs a GUI session).
e2e-lamp:
    cargo test --locked --offline -p inkterm-app --test it -- --ignored --test-threads=1 lamp_e2e::

# T-WAN real path: the real binary, hidden (--bench-hidden, never a visible window), a debug hook
# forcing the next appearance due: ~24 fps for 8.4 s, then no frame for 5 s (needs a GUI session).
e2e-wanderer:
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --test-threads=1 wanderer_e2e::

# Weather real path (D333): the real binary, hidden (--bench-hidden, never a visible window), snow from
# the demo hook and nothing else animating: the weather alone renders about 60 fps (needs a GUI session).
e2e-snow:
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --test-threads=1 snow_e2e::

# T-MARK mark_idle real path: the real binary, hidden (--bench-hidden, never a visible window), a
# shell printing OSC 133 `D;0` and `D;1`: an OK and a failure mark of 2.0 s each, at most 61
# frames each, then no frame for 5 s (needs a GUI session).
e2e-mark:
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --test-threads=1 mark_e2e::

# AI status actor real path (docs/specs/ai-motion.md): the real binary, hidden (--bench-hidden, never a
# visible window), a shell reporting states with OSC 7501: the episodes in order, a pin, the switch,
# no frame after the last end (needs a GUI session).
e2e-actor:
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --test-threads=1 actor_e2e::

# T-SB-E2E (FR-SB-7, FR-SB-15, FR-SB-16 R2 and R7): the workspace sidebar through the production path: the real
# binary, hidden (--bench-hidden, never a visible window), the hook INKTERM_SIDEBAR_E2E=script:<name>: three
# workspaces with `true` / `false` / `sleep 3` in real zsh PTYs (OSC 133), a workspace switch, 0 frames / applies /
# deadline recomputes over 5 s idle with the sidebar shown, no view built while it is hidden, and a long-running
# child that keeps its pid when its tab moves to another window (needs a GUI session).
e2e-sidebar:
    cargo build --locked --offline -p inkterm-mux
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --test-threads=1 sidebar_e2e::

# T-HOST in the app: the real binary, hidden, with a stub for `ssh` and one for the password helper: connect, refusal
# and hold, the forms, quit and reboot. No connection, no Keychain (needs a GUI session).
e2e-hosts:
    cargo build --locked --offline -p inkterm-mux
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --test-threads=1 hosts_e2e::

# Dock reopen (D-APP-REOPEN-1): the real binary, hidden, closes its last window the way the red X does and
# the reopen request must open one again (needs a GUI session).
# Session server transport (WP-SS5a, T-SS-E2E): the real binary, hidden, with the real inkterm-mux beside it.
e2e-session:
    cargo build --locked --offline -p inkterm-mux
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --test-threads=1 session_e2e::

e2e-reopen:
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --test-threads=1 reopen_e2e::

# Pane wakeups (refactor step 3): the real binary, hidden, two windows; an echo loop in one window's real
# /bin/sh; each window reports the pane wakeups it was served; T-KEY: a real key marks only the focused pane (needs a GUI session).
e2e-wake:
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --nocapture --test-threads=1 wake_e2e::

# T-WIN (docs/specs/bugfix-1.md section 4): regression tests through a real window, the hook
# INKTERM_WINDOW_E2E=<scenario> (src/win/window_e2e.rs). The `hidden_` tests run the real binary hidden
# (--bench-hidden, never a visible window; needs a GUI session). With CI_VISIBLE=1 the `visible_` tests run
# too: each shows one test window in front for a few seconds (own HOME, config and TMPDIR; an automation
# run, so no instance lock) and drives it with AppKit events; they need an unlocked screen and fail on a
# locked one.
e2e-window:
    #!/usr/bin/env bash
    set -euo pipefail
    filters="window_e2e::hidden_"
    if [ "${CI_VISIBLE:-}" = 1 ]; then
        reg="$(/usr/sbin/ioreg -n Root -d1)" || { echo "e2e-window: cannot read the screen state"; exit 1; }
        if [ "$(printf '%s\n' "$reg" | grep -c '"IOConsoleLocked" = Yes')" != 0 ]; then
            echo "e2e-window: the screen is locked; the visible tests need an unlocked screen"
            exit 1
        fi
        filters="$filters window_e2e::visible_"
    fi
    # Each filter must list at least one test (D-R1-24): a typo would silently drop tests.
    for f in $filters; do
        out="$(cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --list --format terse --ignored "$f")" \
            || { echo "e2e-window: build or list failed for filter $f"; exit 1; }
        n="$(printf '%s\n' "$out" | grep -c ': test$' || true)"
        [ "$n" -gt 0 ] || { echo "e2e-window: filter $f matches no test"; exit 1; }
    done
    for f in $filters; do
        cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --nocapture --test-threads=1 "$f"
    done

# Shell integration without an rc edit (`shell_integration.inject`): the real binary, hidden, runs the default login
# zsh with a temporary ZDOTDIR whose .zshrc has no Inkterm line; `true` and `false` at its real prompt
# give result marks with status 0 and 1 in the log (needs a GUI session). The injection folder is read-only
# in the test (a copy with no write bit); nothing may be written into it. Also the vim defaults
# (shell_integration.editor_defaults): a hidden window shows vim with at least four ink hues on paper and at night, and one without them.
e2e-si:
    #!/usr/bin/env bash
    set -euo pipefail
    # Each filter must list at least one test (D-R1-24): a typo would silently drop tests.
    for f in shell_inject_e2e:: vim_render_e2e::; do
        out="$(cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --list --format terse --ignored "$f")" \
            || { echo "e2e-si: build or list failed for filter $f"; exit 1; }
        n="$(printf '%s\n' "$out" | grep -c ': test$' || true)"
        [ "$n" -gt 0 ] || { echo "e2e-si: filter $f matches no test"; exit 1; }
    done
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --test-threads=1 shell_inject_e2e:: vim_render_e2e::

# T-BENCH mark_cost (FR-MARK-9): whole-window CPU of one OK mark (5 rounds, median, hidden RELEASE
# binary with the e2e hook minus a no-mark baseline) against the 150 ms target; needs a GUI session.
bench-mark:
    cargo test --release --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --nocapture --test-threads=1 mark_cpu::

# T-BENCH sb_cpu, sb_mem and sb_mem64 (FR-SB-15, FR-SB-16 R6 and R7, D264): whole-window CPU of the sidebar
# over one minute (3 workspaces, `sleep 120` with OSC 133 marks; shown minus hidden, median of 5 rounds,
# <= 0.3% of one core, <= 2 frames), the memory delta shown vs hidden (<= 2 MB) and 64 panes in one window
# (<= 40 MB per additional pane, 0 frames idle); hidden RELEASE binary with the e2e hook, about 12 minutes;
# needs a GUI session. INKTERM_SB_BENCH_SMOKE=1 runs one short round without gates.
bench-sidebar:
    cargo test --release --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --nocapture --test-threads=1 sidebar_cpu::

# T-BENCH session_provisional (D-SS-73): PROVISIONAL, never fails. replay() serialise + apply at 100x30 and
# 200x60 (10 000 lines) and a flood-resize step on a mirror vs a monolithic Terminal, in-process, with the load
# average per round (a round with load >= 2.0 is DISCARDED). A miss prints WARN and still exits 0; the real gates
# are hard in WP-SS5c / WP-SS11 on the GUI path. Needs no GUI session.
bench-session-prov:
    cargo bench -p inkterm-term --bench session_provisional --locked --offline

# T-BENCH ss_resize (WP-SS5c, D-SS-79): a live drag under an output flood on the real client path minus the
# window (remote pane over the server socket) against a monolithic PTY pane; A/B rounds with the load and core
# count; prints PASS/MISS for the flood resize gate and the resync frame gate, NOT VERIFIED when load >= cores/2.
bench-ss-resize:
    cargo bench -p inkterm-mux --bench ss_resize --locked --offline

# T-BENCH session gates (WP-SS11, D-SS-73 d): `ss_resize` on the client path (flood resize delta and
# absolute p95, resync frame p95). FAIL on a MISS measured on a quiet machine; a MISS under load
# (>= cores/2) is NOT VERIFIED and reported, exit 0. The other FR-SS-4 rows are not automated yet.
bench-session:
    #!/usr/bin/env bash
    set -euo pipefail
    out="$(cargo bench -p inkterm-mux --bench ss_resize --locked --offline 2>&1)"
    printf '%s\n' "$out"
    verdicts="$(printf '%s\n' "$out" | grep -E '^ss_resize (flood|resync)' || true)"
    [ "$(printf '%s\n' "$verdicts" | grep -c .)" -eq 2 ] || { echo "bench-session: no verdict lines"; exit 1; }
    if printf '%s\n' "$verdicts" | grep -v 'NOT VERIFIED' | grep -q ' MISS'; then echo "bench-session: a hard gate missed on a quiet machine (D-SS-73 d)"; exit 1; fi
    if printf '%s\n' "$verdicts" | grep -q 'NOT VERIFIED'; then echo "bench-session: NOT VERIFIED (load >= cores/2)"; else echo "bench-session: PASS"; fi

# AC-1.5 (FR-SS-1, ci stage `mux-guard`): no GUI crate in the server's dependency tree; the release
# `inkterm-mux` links no GUI framework and carries no test hook.
mux-guard:
    #!/usr/bin/env bash
    set -euo pipefail
    if cargo tree --locked --offline -p inkterm-mux -e normal,build --prefix none | grep -Eq '^(winit|wgpu|objc2-app-kit|objc2-metal|objc2-quartz-core|objc2-web-kit|inkterm-render|inkterm-macos|inkterm-app) '; then echo "mux-guard: a GUI crate is in the inkterm-mux tree (AC-1.5)"; exit 1; fi
    cargo build --release --locked --offline -p inkterm-mux
    bin=target/release/inkterm-mux
    if otool -L "$bin" | grep -Eq 'AppKit|Metal|WebKit|QuartzCore'; then echo "mux-guard: inkterm-mux links a GUI framework (AC-1.5)"; exit 1; fi
    if grep -aq 'INKTERM_MUX_TEST_PROTO' "$bin"; then echo "mux-guard: the release inkterm-mux carries a test hook"; exit 1; fi
    echo "mux-guard: PASS"

# T-BENCH wan_cpu (FR-WAN-8): CPU of one appearance (5 rounds, median, hidden RELEASE binary with the
# e2e hook minus a no-hook baseline) against the D192 budgets (12% over the appearance, 1.5% over 60 s hard); needs a GUI session.
# `just bench-wanderer duck` measures another visitor (FR-VIS-8).
bench-wanderer visitor="father_frost":
    INKTERM_BENCH_VISITOR={{visitor}} cargo test --release --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --nocapture --test-threads=1 wanderer_cpu::

# T-BENCH actor_cpu: the application's CPU while an AI status clip loops, and its step on the main
# thread (<= 0.50 ms). Run it alone.
bench-actor:
    cargo test --release --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --nocapture --test-threads=1 actor_cpu::

# T-BENCH stroke_gpu (FR-MARK-9): GPU time of a frame that renders the synthetic stroke figure
# (stroke passes + composite) minus a plain frame at 2x, <= 0.10 ms, with wgpu timestamp queries on
# the headless Metal adapter (skips and reports without TIMESTAMP_QUERY).
bench-stroke-gpu:
    #!/usr/bin/env bash
    set -euo pipefail
    # Each filter must list at least one test (D-R1-24): a typo would silently drop tests.
    for f in t_stroke::stroke_gpu t_stroke::mark_gpu t_stroke::mark_cpu; do
        out="$(cargo test --release --locked --offline -p inkterm-render --test it -- --list --format terse --ignored "$f")" \
            || { echo "bench-stroke-gpu: build or list failed for filter $f"; exit 1; }
        n="$(printf '%s\n' "$out" | grep -c ': test$' || true)"
        [ "$n" -gt 0 ] || { echo "bench-stroke-gpu: filter $f matches no test"; exit 1; }
    done
    cargo test --release --locked --offline -p inkterm-render --test it -- --ignored --nocapture --test-threads=1 t_stroke::stroke_gpu t_stroke::mark_gpu t_stroke::mark_cpu

# T-BENCH visitors (FR-VIS-8): a frame of every visitor on the CPU (<= 0.3 ms) and the GPU time of its
# stroke passes, offscreen at 2x.
bench-visitors:
    cargo test --release --locked --offline -p inkterm-render --test it -- --include-ignored --nocapture --test-threads=1 t_visitor::visitor_cost t_visitor::visitor_gpu

# A default RELEASE build carries no trace of the e2e hook (the same test runs in `just test`
# against the debug build).
wanderer-hook-guard:
    cargo test --release --locked --offline -p inkterm-app --test it hook_guard::

# T-SET real path: the real Settings window in an offscreen NSWindow (never shown) on a temp
# config file, driven with sendAction (needs a window-server connection).
e2e-settings:
    cargo test --locked --offline -p inkterm-app --test it -- --ignored --test-threads=1 settings_e2e::set_offscreen_window_writes_file

# Real OS path of the app key path: the real audio engine on the real device at an inaudible level
# (volume 1e-4), a down and an up through `Sounds::mech_event`; prints the latency probe.
e2e-sound:
    cargo test --locked --offline -p inkterm-app --lib -- --ignored --nocapture mech_key_path_reaches_the_real_device

# Functional audit (2026-11, docs/audit/): the real-binary tests of the Settings window (area A,
# tests/it/audit_e2e_settings.rs) and of every other user-facing feature (area B, tests/it/audit_e2e_features.rs),
# hidden windows and isolated state only (needs a GUI session). Tests of deferred items are named
# `deferred_<id>_...` and carry `#[ignore = "DEFERRED <id>: ..."]` (DEVIATIONS.md); `--skip deferred_`
# leaves them out, so the recipe stays green. Run one on its own with
# `cargo test ... --test it -- --ignored audit_e2e_features::deferred_b_NNN`.
e2e-audit:
    #!/usr/bin/env bash
    set -euo pipefail
    # Each filter must list at least one test (D-R1-24): a typo would silently drop tests.
    for f in audit_e2e_settings:: audit_e2e_features::; do
        out="$(cargo test --release --locked --offline --features e2e-hooks -p inkterm-app --test it -- --list --format terse --ignored --skip deferred_ "$f")" \
            || { echo "e2e-audit: build or list failed for filter $f"; exit 1; }
        n="$(printf '%s\n' "$out" | grep -c ': test$' || true)"
        [ "$n" -gt 0 ] || { echo "e2e-audit: filter $f matches no test"; exit 1; }
    done
    cargo test --release --locked --offline --features e2e-hooks -p inkterm-app --test it -- --ignored --test-threads=1 --skip deferred_ audit_e2e_settings:: audit_e2e_features::

# Advisory checks (need the network); run and record at the end of every milestone.
audit:
    @command -v cargo-audit >/dev/null || { echo "audit: cargo-audit is not installed (install it after owner approval: cargo install cargo-audit --locked)"; exit 1; }
    cargo audit
    cargo deny check advisories

# Run the terminal (M1: one window, one pane, clean rendering path); arguments go to inkterm.
run *ARGS:
    cargo run --release --locked -p inkterm-app -- {{ARGS}}

# arm64 only: the universal (arm64 + x86_64) release bundle and DMG come from `just dist`. Fonts and sounds are compiled
# into the binary (`include_bytes!`); the shell-integration scripts go to
# Contents/Resources/shell-integration/, where `inkterm shell-integration <shell>` looks (FR-SH-4).
# Build target/release/Inkterm.app (SPEC 5.8): release binary, Info.plist, icon, shell-integration scripts, ad-hoc signature.
bundle:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --release --locked -p inkterm-app -p inkterm-mux
    just sparkle
    just askpass-fetch
    version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
    app=target/release/Inkterm.app
    rm -rf "$app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    sed "s/@VERSION@/$version/g" assets/macos/Info.plist > "$app/Contents/Info.plist"
    plutil -lint -s "$app/Contents/Info.plist"
    printf 'APPL????' > "$app/Contents/PkgInfo"
    cp target/release/inkterm "$app/Contents/MacOS/inkterm"
    # The session server beside the GUI (D-SS-71: the GUI starts `sibling_exe`).
    cp target/release/inkterm-mux "$app/Contents/MacOS/inkterm-mux"
    # The password helper, byte for byte with its own signature (FR-HOST-8): it is not signed again below.
    cp target/askpass-pin/inkterm-askpass "$app/Contents/MacOS/inkterm-askpass"
    cp assets/macos/Inkterm.icns "$app/Contents/Resources/Inkterm.icns"
    # Licences ship with the app (the OFL requires the font licence to travel with the font).
    install -m 0644 NOTICE LICENSE-MIT LICENSE-APACHE "$app/Contents/Resources/"
    install -m 0644 assets/fonts/courier-prime/OFL.txt "$app/Contents/Resources/OFL.txt"
    mkdir -p "$app/Contents/Resources/shell-integration"
    for sh in zsh bash fish; do
        install -m 0644 "assets/shell-integration/inkterm.$sh" "$app/Contents/Resources/shell-integration/inkterm.$sh"
    done
    # shell_integration.inject: the zsh startup files (ZDOTDIR) and the bash rcfile (--rcfile).
    mkdir -p "$app/Contents/Resources/shell-integration/zsh" "$app/Contents/Resources/shell-integration/bash"
    for f in .zshenv; do
        install -m 0644 "assets/shell-integration/zsh/$f" "$app/Contents/Resources/shell-integration/zsh/$f"
    done
    install -m 0644 assets/shell-integration/bash/bashrc "$app/Contents/Resources/shell-integration/bash/bashrc"
    # shell_integration.editor_defaults: the vimrc and colour scheme that VIMINIT points at (vim/ next to inkterm.zsh).
    mkdir -p "$app/Contents/Resources/shell-integration/vim/colors"
    install -m 0644 assets/shell-integration/vim/vimrc "$app/Contents/Resources/shell-integration/vim/vimrc"
    install -m 0644 assets/shell-integration/vim/colors/inkterm.vim "$app/Contents/Resources/shell-integration/vim/colors/inkterm.vim"
    # The guide window's clips (src/guide.rs).
    mkdir -p "$app/Contents/Resources/guide"
    install -m 0644 assets/guide/*.mp4 "$app/Contents/Resources/guide/"
    # The AI status clips (src/win/actor.rs): here and not in the binary, which holds two slices.
    mkdir -p "$app/Contents/Resources/motion"
    install -m 0644 assets/motion/*.webp "$app/Contents/Resources/motion/"
    # The pictures of the ready-made themes (src/win/picture.rs).
    mkdir -p "$app/Contents/Resources/themes"
    install -m 0644 assets/themes/*.webp "$app/Contents/Resources/themes/"
    # Sparkle 2 for updates (src/update.rs), fetched and verified by `just sparkle`.
    test -d target/sparkle/Sparkle.framework || { echo "run just sparkle first"; exit 1; }
    mkdir -p "$app/Contents/Frameworks"
    ditto target/sparkle/Sparkle.framework "$app/Contents/Frameworks/Sparkle.framework"
    install -m 0644 target/sparkle/LICENSE "$app/Contents/Resources/Sparkle-LICENSE"
    # Inside out: the nested server first, then the bundle (its seal covers the signed server).
    codesign --force --sign - --identifier dev.inkterm.Inkterm.mux --timestamp=none "$app/Contents/MacOS/inkterm-mux"
    codesign --force --sign - --timestamp=none "$app"
    codesign --verify --deep --strict "$app"
    cmp target/askpass-pin/inkterm-askpass "$app/Contents/MacOS/inkterm-askpass"
    echo "bundle: $app $version ($(lipo -archs "$app/Contents/MacOS/inkterm"))"

# D104, D110, SPEC 5.8: universal (arm64 + x86_64) Inkterm.app and a compressed DMG in target/dist-pkg/.
# Builds both targets with the `dist` profile through the pinned rustup toolchain (D102; the
# Homebrew rustc on PATH is not used) with home and workspace paths remapped (D124), joins the
# slices with `lipo`, assembles the bundle like `just bundle`, signs it ad hoc with the hardened
# runtime and one entitlement, library validation off for Sparkle (D125; no notarization, no network) and runs `hdiutil create` on
# Inkterm.app plus an /Applications symlink (D126; LZMA, readable from macOS 10.15 on; `hdiutil create` is deprecated in favour of
# `diskutil image` and is kept on purpose). The x86_64 slice is only inspected locally (no
# Rosetta, D104); its smoke run is a CI job.
dist_toolchain := "1.98.1"
# As LSMinimumSystemVersion. Without it the x86_64 slice is built for a macOS so old that it looks for
# the Swift libraries beside itself and stops at launch (D458).
min_macos := "14.0"

sparkle_version := "2.10.1"
sparkle_sha256 := "1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27"

# `just bundle` runs it; CI runs it before the offline `just dist`.
# Fetch Sparkle 2 (updater framework and signing tools) into target/sparkle/, pinned by SHA-256.
sparkle:
    #!/usr/bin/env bash
    set -euo pipefail
    dir=target/sparkle
    if [ -f "$dir/.version" ] && [ "$(cat "$dir/.version")" = "{{sparkle_version}}" ]; then exit 0; fi
    rm -rf "$dir" && mkdir -p "$dir"
    archive="$dir/Sparkle-{{sparkle_version}}.tar.xz"
    curl -fsSL -o "$archive" "https://github.com/sparkle-project/Sparkle/releases/download/{{sparkle_version}}/Sparkle-{{sparkle_version}}.tar.xz"
    echo "{{sparkle_sha256}}  $archive" | shasum -a 256 -c - >/dev/null
    tar -xJf "$archive" -C "$dir" Sparkle.framework bin LICENSE
    rm "$archive"
    echo "{{sparkle_version}}" > "$dir/.version"
    echo "sparkle: {{sparkle_version}} in $dir"

# FR-HOST-8: a saved password opens only to the bytes that saved it, so the helper is not built with
# each release. This recipe makes a candidate; its published file, not a rebuild, is what ships.
# Build the password helper (universal, ad-hoc signed) into target/askpass-pkg/ and print its hashes.
askpass-build:
    #!/usr/bin/env bash
    set -euo pipefail
    export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
    export MACOSX_DEPLOYMENT_TARGET={{min_macos}}
    export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo/registry/src=/cargo --remap-path-prefix=$(pwd -P)=/inkterm"
    target="${CARGO_TARGET_DIR:-target}"
    for t in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo +{{dist_toolchain}} build --profile dist --locked --offline -p inkterm-askpass --target "$t"
    done
    out="$target/askpass-pkg"
    rm -rf "$out" && mkdir -p "$out"
    bin="$out/inkterm-askpass"
    lipo -create -output "$bin" "$target"/{aarch64,x86_64}-apple-darwin/dist/inkterm-askpass
    codesign --force --sign - --identifier dev.inkterm.Inkterm.askpass --options runtime --timestamp=none "$bin"
    codesign --verify --strict "$bin"
    if grep -qa INKTERM_ASKPASS_TEST "$bin"; then echo "askpass: a test build"; exit 1; fi
    if grep -qaF "$HOME" "$bin"; then echo "askpass: a home path is in the binary"; exit 1; fi
    for a in arm64 x86_64; do
        libs="$(otool -arch "$a" -L "$bin" | sed 1d)"
        grep -q LocalAuthentication <<<"$libs" || { echo "askpass: no LocalAuthentication ($a)"; exit 1; }
        if grep -vE '^[[:space:]]+(/usr/lib/|/System/Library/)' <<<"$libs"; then echo "askpass: a foreign library ($a)"; exit 1; fi
        info="$(codesign -d --verbose=4 --arch "$a" "$bin" 2>&1)"
        grep -q 'flags=.*runtime' <<<"$info" || { echo "askpass: no hardened runtime ($a)"; exit 1; }
        echo "$a $(grep '^CDHash=' <<<"$info")"
    done
    shasum -a 256 "$bin"
    just _askpass-source > "$out/source.sha256"

# What the helper is built from, as one hash.
_askpass-source:
    @cat crates/inkterm-askpass/Cargo.toml $(find crates/inkterm-askpass/src -name '*.rs' | LC_ALL=C sort) | shasum -a 256 | cut -d' ' -f1

askpass_version := "1.0.0"
askpass_sha256 := "8541746e8d1e4ef56e24dfc05eb29c5aa84fc781eb17e459dec68880572c4c2d"
# `just _askpass-source` of the sources it was built from.
askpass_source := "51c673e0cfbf822ce0e9baf92d0ed5be10c043b160c1fda26a9b62c59d561dae"

# `just bundle` runs it; CI runs it before the offline `just dist`. Other bytes would lose access to
# the saved passwords (FR-HOST-8, D457), so a file with another hash is an error, never a rebuild.
# Fetch the published password helper into target/askpass-pin/, pinned by SHA-256.
askpass-fetch:
    #!/usr/bin/env bash
    set -euo pipefail
    dir=target/askpass-pin
    if ! just _askpass-check 2>/dev/null; then
        rm -rf "$dir" && mkdir -p "$dir"
        curl -fsSL -o "$dir/inkterm-askpass" "https://github.com/piriyev91/inkterm/releases/download/askpass-{{askpass_version}}/inkterm-askpass"
        chmod 755 "$dir/inkterm-askpass"
        just _askpass-check
    fi
    if [ "$(just _askpass-source)" != "{{askpass_source}}" ]; then
        echo "askpass: WARNING: the sources have changed since the pinned helper {{askpass_version}} (docs/RELEASING.md)"
    fi

# The helper in target/askpass-pin/ is the published one.
_askpass-check:
    #!/usr/bin/env bash
    set -euo pipefail
    bin=target/askpass-pin/inkterm-askpass
    test -x "$bin" || { echo "run just askpass-fetch first" >&2; exit 1; }
    echo "{{askpass_sha256}}  $bin" | shasum -a 256 -c - >/dev/null || { echo "askpass: $bin is not the pinned helper" >&2; exit 1; }
    echo "askpass: {{askpass_version}} in $bin"

# Build target/dist-pkg/Inkterm.app (universal, ad-hoc signed) and target/dist-pkg/Inkterm-<version>.dmg.
dist:
    #!/usr/bin/env bash
    set -euo pipefail
    export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
    export MACOSX_DEPLOYMENT_TARGET={{min_macos}}
    # D124: no home or workspace path ships in the binary (panic locations, file!()).
    export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo/registry/src=/cargo --remap-path-prefix=$(pwd -P)=/inkterm"
    for t in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo +{{dist_toolchain}} build --profile dist --locked --offline -p inkterm-app -p inkterm-mux --target "$t"
    done
    version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
    out=target/dist-pkg
    rm -rf "$out"
    app="$out/Inkterm.app"
    dmg="$out/Inkterm-$version.dmg"
    rm -rf "$app" "$dmg"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    lipo -create -output "$app/Contents/MacOS/inkterm" \
        target/aarch64-apple-darwin/dist/inkterm target/x86_64-apple-darwin/dist/inkterm
    # The session server beside the GUI (D-SS-71: the GUI starts `sibling_exe`).
    lipo -create -output "$app/Contents/MacOS/inkterm-mux" \
        target/aarch64-apple-darwin/dist/inkterm-mux target/x86_64-apple-darwin/dist/inkterm-mux
    # The password helper, byte for byte with its own signature (FR-HOST-8): it is not signed again below.
    just _askpass-check
    cp target/askpass-pin/inkterm-askpass "$app/Contents/MacOS/inkterm-askpass"
    sed "s/@VERSION@/$version/g" assets/macos/Info.plist > "$app/Contents/Info.plist"
    plutil -lint -s "$app/Contents/Info.plist"
    printf 'APPL????' > "$app/Contents/PkgInfo"
    cp assets/macos/Inkterm.icns "$app/Contents/Resources/Inkterm.icns"
    # Licences ship with the app (the OFL requires the font licence to travel with the font).
    install -m 0644 NOTICE LICENSE-MIT LICENSE-APACHE "$app/Contents/Resources/"
    install -m 0644 assets/fonts/courier-prime/OFL.txt "$app/Contents/Resources/OFL.txt"
    mkdir -p "$app/Contents/Resources/shell-integration"
    for sh in zsh bash fish; do
        install -m 0644 "assets/shell-integration/inkterm.$sh" "$app/Contents/Resources/shell-integration/inkterm.$sh"
    done
    # shell_integration.inject: the zsh startup files (ZDOTDIR) and the bash rcfile (--rcfile).
    mkdir -p "$app/Contents/Resources/shell-integration/zsh" "$app/Contents/Resources/shell-integration/bash"
    for f in .zshenv; do
        install -m 0644 "assets/shell-integration/zsh/$f" "$app/Contents/Resources/shell-integration/zsh/$f"
    done
    install -m 0644 assets/shell-integration/bash/bashrc "$app/Contents/Resources/shell-integration/bash/bashrc"
    # shell_integration.editor_defaults: the vimrc and colour scheme that VIMINIT points at (vim/ next to inkterm.zsh).
    mkdir -p "$app/Contents/Resources/shell-integration/vim/colors"
    install -m 0644 assets/shell-integration/vim/vimrc "$app/Contents/Resources/shell-integration/vim/vimrc"
    install -m 0644 assets/shell-integration/vim/colors/inkterm.vim "$app/Contents/Resources/shell-integration/vim/colors/inkterm.vim"
    # The guide window's clips (src/guide.rs).
    mkdir -p "$app/Contents/Resources/guide"
    install -m 0644 assets/guide/*.mp4 "$app/Contents/Resources/guide/"
    # The AI status clips (src/win/actor.rs): here and not in the binary, which holds two slices.
    mkdir -p "$app/Contents/Resources/motion"
    install -m 0644 assets/motion/*.webp "$app/Contents/Resources/motion/"
    # The pictures of the ready-made themes (src/win/picture.rs).
    mkdir -p "$app/Contents/Resources/themes"
    install -m 0644 assets/themes/*.webp "$app/Contents/Resources/themes/"
    # Sparkle 2 for updates (src/update.rs), fetched and verified by `just sparkle`.
    test -d target/sparkle/Sparkle.framework || { echo "run just sparkle first"; exit 1; }
    mkdir -p "$app/Contents/Frameworks"
    ditto target/sparkle/Sparkle.framework "$app/Contents/Frameworks/Sparkle.framework"
    install -m 0644 target/sparkle/LICENSE "$app/Contents/Resources/Sparkle-LICENSE"
    # Inside out: the nested server first (hardened runtime, no entitlements: it loads no
    # framework and needs no exception), then the bundle.
    codesign --force --sign - --options runtime --identifier dev.inkterm.Inkterm.mux --timestamp=none "$app/Contents/MacOS/inkterm-mux"
    codesign --force --sign - --options runtime --entitlements assets/macos/Inkterm.entitlements --timestamp=none "$app"
    codesign --verify --deep --strict "$app"
    cmp target/askpass-pin/inkterm-askpass "$app/Contents/MacOS/inkterm-askpass"
    # D458: a library that is looked for beside the app and is not there stops it at launch.
    for a in arm64 x86_64; do
        for b in inkterm inkterm-mux; do
            if otool -arch "$a" -L "$app/Contents/MacOS/$b" | grep -q "@rpath/libswift"; then echo "dist: $b ($a) wants its own Swift libraries"; exit 1; fi
        done
    done
    # D162 / SEC-7: the Settings window is native controls, no web view: WebKit is not linked.
    if otool -L "$app/Contents/MacOS/inkterm" | grep -q "WebKit"; then echo "dist: the binary links WebKit (SEC-7, D162)"; exit 1; fi
    # AC-1.5 / mux-guard: the server links no GUI framework and carries no test hook.
    if otool -L "$app/Contents/MacOS/inkterm-mux" | grep -Eq "AppKit|Metal|WebKit|QuartzCore"; then echo "dist: inkterm-mux links a GUI framework (AC-1.5)"; exit 1; fi
    if grep -aq "INKTERM_MUX_TEST_PROTO" "$app/Contents/MacOS/inkterm-mux"; then echo "dist: inkterm-mux carries a test hook"; exit 1; fi
    stage="$out/dmg-stage"
    rm -rf "$stage"
    mkdir -p "$stage"
    cp -R "$app" "$stage/Inkterm.app"
    ln -s /Applications "$stage/Applications"
    hdiutil create -volname Inkterm -srcfolder "$stage" -fs HFS+ -format ULMO -ov "$dmg" >/dev/null
    rm -rf "$stage"
    echo "dist: $app $version ($(lipo -archs "$app/Contents/MacOS/inkterm"))"
    echo "dist: $dmg ($(du -h "$dmg" | cut -f1))"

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

# SPEC 9 budgets (T-BENCH, M6 WP5): every automatable measurement, each printed next to its budget
# with PASS / FAIL (PROVISIONAL while a fuzz run loads the machine): throughput, cold start, idle
# CPU, RSS, sound latency, hotkey slide (informational), frame CPU / GPU time, criterion benches.
# Key latency (D105) is `just latency-owner`; GUI runs are separate instances (tests/tools/bench.sh).
bench:
    tests/tools/bench.sh

# Build timings of the workspace (refactor step 0, docs/specs/refactor-step0.md 2.2): cold build, test
# targets and hot check / build after touching the app or term, in the dedicated target/timings
# (the owner's target/debug is never cleaned). Needs a quiet machine; owner-run, not a ci stage.
timings:
    tests/tools/timings.sh

# Idle CPU and per-pane memory baselines of the release app (refactor step 0, 2.3): rows I1..I4 and
# M1..M3, 5 isolated hidden runs each. Needs a quiet machine; owner-run, not a ci stage.
baseline:
    tests/tools/baseline.sh

# Key latency of SPEC 9 (D105, D113): you type for 60 s in a live Inkterm window running
# `echo-loop`; the app's own key -> present timestamps are summarised as p50 / p95 / p99 (<= 8 ms).
latency-owner:
    tests/tools/latency-owner.sh

# T-SOAK (SPEC 10, D112): the in-app soak driver (cargo feature `soak`, release build) for MINUTES.
# Up to 9 minutes it is hidden (D133). Longer runs, such as the 8-hour overnight run
# (`caffeinate -dimsu just soak 480 --visible`), open a VISIBLE window and are refused unless
# `--visible` (or INKTERM_SOAK_VISIBLE=1) is given and stdin is a terminal.
# The phys_footprint growth (< 5 % after the first hour, D134), thread, handle and panic
# criteria are printed; RSS is information only.
soak minutes *flags:
    tests/tools/soak.sh {{minutes}} {{flags}}

# T-SOAK smoke: 5 minutes in hidden mode (warm-up 60 s instead of the SPEC hour); no window.
soak-smoke:
    tests/tools/soak.sh 5 60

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
