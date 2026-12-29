# Architecture

This file is the map for someone who starts cold. It is short on purpose: it names things
instead of linking to them, and it describes only what exists today. File-level detail lives in
`docs/MAP.md`; decisions live in `docs/DEVIATIONS.md`; the requirements are in `SPEC.md`.

## Bird's-eye view

Inkterm is a macOS terminal written in Rust. It draws through `winit` and `wgpu` on Metal, uses
`alacritty_terminal` as the terminal engine, and renders a "lamp and ink" look (a moving light
field over ink-state text). One process, one `App` that owns the windows, no async runtime.

Threads:

- **Main**: the `winit` event loop and every AppKit call (menus, dock, settings window, hotkey
  panel). It also runs rendering.
- **One I/O + parse thread per pane**: reads the PTY, parses under a `FairMutex<Engine>` in
  bounded slices, and wakes the main thread.
- **Helpers**: ink-map, image decode (a small pool), config watch, settings writer, IPC for the
  single-instance socket, audio.

One keystroke: `App::window_event` receives the `winit` event and hands it to the window, where
`Win::key` routes it (IME, search, sidebar, key bindings, then the terminal). `encode_key`
(crate `inkterm-input`) turns it into bytes for the pane's keyboard protocol and
`Terminal::write_input` queues them to the PTY (an ordered write queue plus a poller wake).
Sound is triggered from the same routing.

One PTY read: the pane thread reads and parses the bytes under the engine lock, then sends a
coalesced wake that names the pane. The main thread receives `UserEvent::Wakeup(PaneId)`,
`pane_wakeup` takes that pane's events in the one window that holds it,
that window asks for a redraw, the frame takes a `Snapshot` of the damaged rows, the renderer
(`inkterm-render`) rebuilds its instances and draws, and the frame is presented. A window that
is on screen draws at most one frame per refresh of its display: a frame asked for sooner
waits for the next tick of the window's display link (`Win::frame_tick`), which runs only while
a frame waits.

A session server (`inkterm-mux`, with its wire protocol in `inkterm-mux-proto`) exists as a
separate process and library. It is not wired into the app: the app depends on neither crate.

## Codemap

### inkterm-term

The terminal core wrapper over `alacritty_terminal`. Entry points: `Terminal` (write input,
resize, snapshot), `Snapshot` (the plain-data copy of damaged rows), the private `Backend`
(a local PTY, or a mirror fed by a server), the `images` module (kitty, iTerm and sixel
images), the protocol pre-parser and the handler wrapper that add line identity and modes the
engine lacks. Invariant: nothing from `alacritty_terminal` leaks out, and the crate never
depends on a window, GPU or AppKit crate.

### inkterm-input

Key and mouse encoders: legacy xterm, modifyOtherKeys and the kitty keyboard protocol
(`encode_key`, `encode_mouse`, `KeyEvent`, `MouseEvent`). Pure functions. Invariant: no
dependencies at all.

### inkterm-config

Configuration: the typed tables in `schema`, `parse` with located warnings and errors,
profiles, `cli` (the command line as the last layer of the settings table: `FLAGS`, `CliLayer`,
`Config::resolve_layered`; precedence defaults, file, profile, command line), the default file,
`rows` (the settings rows), `store`, `keys` (chords and actions), and live reload
(`ConfigWatcher`, `LiveConfig`) that keeps the last good config. Invariant: no
window, GPU or AppKit crate; the Objective-C runtime is reached only through the file-watch
crate `notify`.

### inkterm-audio

The sound bank and engine. `Audio` is the front end: `play` never blocks, the output device is
opened lazily on a worker thread. Samples are generated or embedded (`synth`, `bank`), mixed in
`mixer`, and played through `device`. Invariant: the Objective-C runtime is reached only
through the audio crate `rodio`.

### inkterm-render

The renderer. The headless look model (`model`), text shaping and atlases (`text`, `atlas`),
the render-side `grid`, the `content` instance lists, the `gpu` module (the `wgpu` renderer
with its passes, and the process-wide device-lost latch that the device callback sets and the
app takes once, `gpu::take_device_lost`), the `skin` and effect layers, the window scene and
chrome. Invariant: only
this crate reaches `wgpu`; it never reaches `winit` in its normal graph and never depends on
`inkterm-term` (the app fills its grid from a snapshot).

### inkterm-workspace

The sidebar model: spaces, tabs and panes as opaque ids (`Workspaces`, `TabRef`, `PaneRef`),
navigation, the per-pane status state machine, the `sidebar` facade (commands in, view model
out) and the additive `session` schema. Invariant: no window, GPU, AppKit or PTY code, and no
clock reads (time is passed in).

### inkterm-core

The application core without I/O. Today it holds one feature slice: the sidebar's pure
decisions (`sidebar::drop`, `sidebar::keys`, `sidebar::menu`, `sidebar::rename`): where a
dragged row lands, what a key means in the sidebar's focus mode, the context menus as plain
data, and the rules of the inline rename. A key press arrives as the crate's own `Logical` key,
never as a window-system type. Invariant: it depends only on `inkterm-config` and
`inkterm-workspace` among the Inkterm crates (`inkterm-input` is also allowed), and never on a
window, GPU, AppKit, terminal, renderer or audio crate.

### inkterm-macos

The macOS platform glue: AppKit and Objective-C calls and their `unsafe` code. Today it holds
one slice: the Launch Services entry points (`apple_events`), the Dock click and Dock menu
(`dock`), Secure Keyboard Entry (`secure_input`), the small AppKit and process calls (`macos`),
the display link of a window (`display_link`, frame pacing)
and the private `registry`, the one set of main-thread state that AppKit callbacks reach. The
rest of the app's AppKit code (menus, responder, hotkey panel, settings window) is still in
`inkterm-app`. Invariant: it depends on no terminal, renderer or GPU crate, and among the
Inkterm crates only `inkterm-config` is allowed (it uses none today).

### inkterm-mux-proto

The wire protocol of the session server: the frame codec, typed control messages, data frames,
version negotiation, and the redacted pane token. Pure and synchronous. Invariant: it depends on
`serde` and `serde_json` only.

### inkterm-mux

The session server: a per-user process that owns PTYs and the authoritative engine of each pane
over a local Unix socket (`server`, `pane`, `dir`, `env`, `log`, `sys`). Invariant: depends only
on `inkterm-term` and `inkterm-mux-proto`; no window, GPU or AppKit crate.

### inkterm-askpass

The program that `ssh` asks for a saved password (`docs/specs/hosts.md`, draft; the app does not use it
yet). It alone reads and writes the Keychain items. macOS ties an item to the bytes of the program that
made it, so the helper has a version of its own, few dependencies and no crate of the app.

### inkterm-app

The application and the only leaf: a library target `inkterm` (`src/lib.rs`: every module and
the entry point `run`) plus the binary `inkterm` whose `src/main.rs` only calls
`inkterm::run()`. The library holds `App` and `UserEvent`, `Win` (one window: panes, tabs,
sidebar, frame loop), menus, IPC, settings window, hotkey panel, the
bridge from config values to runtime options, and the test hooks. The sidebar's pure decisions
are not here but in `inkterm-core`; the app keeps the window glue that calls them
(`win/sidebar_*.rs`). The Dock, Apple Events and Secure Keyboard Entry glue is not here but in
`inkterm-macos`; the app wires it to the event loop. Its only public item is `run`. It and
`inkterm-macos` are the only crates allowed to use `winit`, AppKit and the other GUI crates.

## Invariants

Only invariants a check enforces are listed, each with its guard.

- **Library crates other than `inkterm-macos` never reach `winit`, `objc2-app-kit`, `muda`,
  `arboard`, `global-hotkey` or `objc2-user-notifications`; only `inkterm-app` and
  `inkterm-macos` do.** Guard: the `arch_rules` test in `inkterm-app`.
- **Only `inkterm-render` reaches `wgpu`, `naga` or `raw-window-handle`, and it never reaches
  `winit` in its normal graph.** Guard: `arch_rules`.
- **Objective-C runtime crates reach a library crate only through its named carrier (config
  through `notify`, audio through `rodio`, render through `wgpu`); no library crate other
  than `inkterm-macos` has a direct `objc2*` or `block2` dependency.** Guard: `arch_rules`.
- **Layering: input, workspace, config, audio, term, render and mux-proto depend on no other
  Inkterm crate; core depends only on input, workspace and config and never reaches term,
  render, audio, mux or the app; macos depends on no Inkterm crate except config and never
  reaches term, render or a GPU crate; mux depends only on term and mux-proto; the app is the
  only leaf.** Guard: `arch_rules`.
- **`inkterm-input` has no dependencies; `inkterm-mux-proto` depends only on `serde` and
  `serde_json`.** Guard: `arch_rules`.
- **No `unsafe` in config, audio, workspace, input, core and mux-proto (`forbid`), and none in term,
  render and mux except audited, annotated spots (`deny`).** Guard: the
  `#![forbid(unsafe_code)]` / `#![deny(unsafe_code)]` attribute in each `lib.rs`.
- **A default build carries no end-to-end test hook.** Guard: `crates/inkterm-app/tests/it/hook_guard.rs`
  (run in release by the `wanderer-hook-guard` stage).
- **Each crate has at most one integration test target, `tests/it/main.rs`, with module names unique
  across crates; libraries have no doctests; binaries without unit tests are not test targets.**
  Guard: `arch_rules` (`test_layout_holds`).
- **`inkterm-app` is the library `inkterm` plus a thin binary: `src/main.rs` holds only
  `fn main` calling `inkterm::run()`, and the library keeps the name `inkterm` (module paths
  and log targets stay `inkterm::...`).** Guard: `arch_rules` (`thin_main_holds`,
  `test_layout_holds`).
- **No network crate or network API anywhere (SEC-7).** Guard: `just net-guard`.
- **The `esctest-harness` and `single-pane` features are never enabled by the app.** Guard:
  `just single-pane-guard` and `just esc`.

## Cross-cutting concerns

- **Tests.** `just ci fast` is the quick gate (formatting, lint, unit tests); `just ci` runs the
  full tier including GUI, benchmark and soak stages. Every ci stage runs isolated (its own
  `HOME` and `TMPDIR`). The stages are described in `docs/specs/ci.md`.
- **Test hooks** are gated by the cargo features `e2e-hooks` and `soak`, or by
  `debug_assertions`, and are checked absent from default builds by `hook_guard`.
- **Performance budgets** are in `SPEC.md` section 9 and measured in `docs/PERF.md`.
- **Decisions** that deviate from or extend the spec are numbered in `docs/DEVIATIONS.md`.
- **Process** is spec first: the behaviour is in the spec before the code (`docs/MAP.md`,
  "Development process").

## Target architecture

The planned structure and its migration steps are in `docs/specs/target-architecture.md`.

## Keeping this file true

A change that adds a crate or a cross-crate edge updates this file and the rule table in
`arch_rules.rs` in the same commit.
