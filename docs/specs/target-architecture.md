# Target architecture and migration (planned)

Status: **planned.** Nothing on this page exists yet unless it says so. Today's structure is in
`ARCHITECTURE.md`; the dependency-rule test (`arch_rules` in `inkterm-app`) already carries the
rules of the planned crates and activates them when the crates appear. Gains named below are
expectations (planned, unmeasured); step 0 produces the baselines they are judged against
(`docs/specs/refactor-step0.md`).

## Goals (planned)

1. Development speed for people and for agents that start every session cold: one change touches
   few files, the checks are fast, and the blast radius is small.
2. A fast, smooth app: idle near zero CPU, key-to-photon of at most one frame at 120 Hz with a
   p99.9 under two frames, and no frame gaps under flood.

## Crate map (planned)

Dependencies point down only; there is one leaf binary. New crates are `inkterm-types`,
`inkterm-core` and `inkterm-macos`.

| Layer | Crate | Owns (planned) | Depends on / must not (planned) |
|---|---|---|---|
| vocabulary | `inkterm-types` (new) | ids (`PaneId`, `TabId`, `WindowId`), cell, row and damage types (term produces, render consumes), the `Msg` and `Effect` enums as owned values, an owned key-event type with no `winit` type | no dependencies; never `winit` |
| core, no I/O | `inkterm-input` | key encoding (exists, no dependencies) | nothing |
| | `inkterm-workspace` | the only spaces, tabs, splits and panes model and the session format | never `winit`, `wgpu`, `objc2` |
| | `inkterm-core` (new) | `AppState` and `update(&mut AppState, Msg) -> Vec<Effect>`: routing, bindings, sidebar, search, focus, overrides, settings preview, per-pane UI state keyed by `PaneId` | types, input, workspace, config; never `winit`, `wgpu`, `objc2`, PTY. It inherits config's carrier wall, so the Objective-C runtime is allowed only through `notify` |
| | `inkterm-config` | one declarative settings table giving schema, defaults, ranges, rows, the typed `Config` and layered resolve (defaults, file, profile, CLI, runtime), plus `diff` | no GUI crates; the Objective-C runtime only through `notify` |
| I/O adapters | `inkterm-term` | engine, PTY thread, snapshot into the types rows; `Backend::{Local, Mirror}` | types; never `winit`, `wgpu`, `objc2` |
| | `inkterm-render` | the `wgpu` renderer, glyph and shape caches, the effects composite | types; never term; no direct `objc2`; the Objective-C runtime only through `wgpu` (render may reach `wgpu`, that is its job) |
| | `inkterm-audio`, `inkterm-mux-proto`, `inkterm-mux` | unchanged roles | no GUI crates |
| platform | `inkterm-macos` (new) | `objc2` and AppKit glue: menu, dock, Apple Events, notifications, secure input, hotkey panel, display-link shim, the settings window views; one main-thread registry replaces the `thread_local!` set | only `inkterm-types` and `inkterm-config`; converts `winit` and AppKit input into the types key event; speaks `Msg` and `Effect` |
| leaf | `inkterm-app` | `main`, the `winit` loop, thread wiring, the effect executor; a thin crate (well under 10k lines, a heuristic) | everything above |

Test fakes come from `test-support` features instead of debug- or feature-gated hooks.

## Thread model (planned)

- **Main**: `winit` and AppKit events become `Msg`; it runs `update`, executes effects and owns
  display-link start and stop. It renders first, holding the terminal lock only to copy the
  damaged rows, and never waits in `get_current_texture`. A render thread is considered only if
  that acceptance check fails (step 10).
- **One PTY I/O and parse thread per pane** (kept): bounded slices, `try_lock_unfair`, an
  ordered write queue, plus adaptive output coalescing (under 1 KiB is delivered at once). Only
  the renderer's quality-of-service follows window visibility.
- **Helpers** (kept): ink-map, image decode, config watch, settings writer, IPC, audio. Every
  cross-thread message is an owned value tagged with its `PaneId` or `WindowId`.

## Data flows (planned)

- **Key to PTY**: `KeyboardInput` is converted (in `inkterm-macos` or `inkterm-app`) to the owned
  key event, becomes `Msg::Key`, `update` routes it (IME, search, sidebar, bindings) and emits
  `Effect::Write` and `Effect::Sound`; the write goes to `Terminal::write_input`. Only the
  focused pane is marked for an immediate frame.
- **PTY to frame**: parse under the lock, set a per-pane dirty flag and send a coalesced wake
  carrying the `PaneId`; the main thread marks only that window dirty; on the display-link tick
  it locks, copies damaged rows and unlocks, rebuilds instances for dirty rows, draws the cached
  effects composite, acquires a drawable without blocking the main thread and presents. Hidden
  panes take no snapshot; their activity comes from the flag.
- **Config**: the watcher parses and produces a `Config` with a generation counter, or keeps the
  old one and shows a banner; `Msg::ConfigReloaded` triggers a `diff` and per-consumer effects.
  The settings window writes through the writer thread; a drag preview is a runtime layer. A new
  setting is one table row plus its consumer.

## Test pyramid (planned)

1. Unit tests, data-driven with one `check(input, expect)` per area (`update`, config resolve and
   diff, encoding, layout).
2. Snapshot tests of grid dumps, layout trees, sidebar items, settings diffs and `Msg` replay logs.
3. Headless integration: `Msg` streams through `inkterm-core` with a fake platform and clock.
4. A real-I/O tier, one binary per crate, gated at run time (`INKTERM_SLOW_TESTS=1`): real PTY,
   real shell, Metal goldens.
5. A few real-binary smoke tests. 6. Benchmarks and soak, load-gated and nightly, known failures
   quarantined with an expiry date.

## Migration: 13 steps, 0 to 12 (planned; each step ships alone, merged green)

| # | Step | Planned gain |
|---|---|---|
| 0 | Baselines (`just timings`, idle CPU, per-pane memory), the hidden key-latency harness, `ARCHITECTURE.md` and the dependency-rule test (`docs/specs/refactor-step0.md`). The rules follow the measured graph: render may reach `wgpu`, config may reach the Objective-C runtime through `notify`, term and workspace never reach it | later steps are judged by numbers; a codemap for agents |
| 1 | Build hygiene: one `tests/it/main.rs` per crate, `doctest = false`, a faster dev profile, nextest | fewer linked test binaries, faster test builds |
| 2 | `inkterm-app` gets a `lib.rs` and a thin `main.rs` | tests can call app code; unblocks steps 3 to 8 |
| 3 | The wakeup carries a `PaneId`; only the affected window is processed and redrawn; hidden panes use a flag; a key marks only the focused pane | idle and flood cost stop scaling with windows times panes |
| 4 | One settings table in `inkterm-config` with the CLI as a layer; delete the hand-written option merge | one-file setting changes |
| 5 | Replace the window's load-and-park pane swapping with per-pane structs keyed by `PaneId` | removes the wrong-pane trap |
| 6 | One tab model: `inkterm-workspace` is authoritative; delete the app's mirror and the second session format | tab and sidebar changes in one place |
| 7 | Extract `inkterm-core` feature by feature (sidebar first), deleting each matching hook in the same step | headless tests, a smaller app crate, fewer feature combinations |
| 8 | Extract `inkterm-macos`; one main-thread registry for AppKit callbacks | AppKit `unsafe` isolated |
| 9 | Render pipeline: lock only for the snapshot, per-row instance cache, cached composite, display-link pacing, renderer quality-of-service by visibility, resize coalescing, a measured drawable count, and the real present timestamp for the key-latency harness. Acceptance: no main-thread stall in `get_current_texture` under a `cat` flood | lower frame time and tails |
| 10 | Render-thread spike, only if step 9 fails its acceptance | AppKit stalls off the frame path |
| 11 | Integrate the session server through the `Backend` seam with simplified sync (resync on attach, overflow, request and build skew; credit flow control) | one PTY ownership model; sessions survive app quit |
| 12 | Merge gates: a fast gate on every merge, the full tier nightly, small commits per step | a trusted green or red |
