# Inkterm - Stack

Verification date: 2026-11-16 (M0, step "crate/API verification").
Method: versions and licences from the crates.io API (`https://crates.io/api/v1/crates/<name>`);
API facts from the published crate sources fetched with `cargo fetch` into the local registry
(`~/.cargo/registry/src/index.crates.io-*/<crate>-<version>/`), cited below as
`<crate>-<version>/<path>:<line>`. A scratch crate with every dependency below pinned exactly
(`=x.y.z`) resolved and passed `cargo check` on aarch64-apple-darwin, including a probe that
names `alacritty_terminal::{tty, vte, Term}`, `winit::platform::macos::{OptionAsAlt,
WindowExtMacOS}`, `wgpu::Backends::METAL`, `cosmic_text::FontSystem`,
`swash::scale::ScaleContext`, `global_hotkey::GlobalHotKeyManager` and `muda::Menu`.
Compile-checked only: nothing here has been run interactively yet (IME, hotkey, panel).

The alacritty_terminal capability audit is the section "alacritty_terminal capability audit"
below (merged from the former `docs/STACK-audit.md`).

## Toolchain

| Item | Value |
|---|---|
| rustc / cargo | 1.98.1 (Homebrew, rustc 2026-09-01, cargo 2026-08-05) |
| Host | macOS 27, arm64 (Darwin 27.0.0) |
| Edition | 2024 |
| Workspace `rust-version` | 1.91 (D137: `notify-types` 2.3.1 requires 1.91; before that `muda` 1.90 was the highest MSRV in the table) |
| cargo-nextest | 0.9.152 (Homebrew, `/opt/homebrew/bin/cargo-nextest`); exact pin checked by `scripts/test-run.sh`, minimum in `.config/nextest.toml`; runs `just test-unit` (refactor step 1, D-R1-59) |

Note: `cargo fetch` of `libloading` fails on this network (the download is truncated at
16 KiB). Workaround used: fetch the `.crate` in two HTTP range requests, verify its SHA-256
against the crates.io index / `Cargo.lock`, and place it in
`~/.cargo/registry/cache/index.crates.io-*/`. Two versions were fetched this way, both with
checksums matching the index:

| Version | Published | SHA-256 | Pulled by |
|---|---|---|---|
| 0.8.9 | 2025-09-21 | `d7c4b02199fee7c5d21a5ae7d8cfa79a6ef5bb2fc834d6e9058e89c825efdc55` | `wgpu-hal` 30.0.2 (`libloading = "0.8"`); the only version in the workspace `Cargo.lock` |
| 0.9.1 | 2026-11-13 (3 days old at verification) | `a1832accd5a4ca2795ace4d05d15c4039be15b62d3b950eff99746a990e3cc10` | only `x11rb` 0.14.0 (`>=0.8.0, <0.10.0`), the X11 backend of the winit 0.31.0-beta.4 probe crate used during API verification; not in the workspace graph |

The workspace resolves to libloading 0.8.9 only, without downgrading any pinned crate
(`cargo tree -i libloading`: wgpu-hal is the sole user). `libloading` is ISC.

## Pinned versions

Licences are the SPDX strings published on crates.io for that exact version.

| Crate | Version | Licence | MSRV | Notes |
|---|---|---|---|---|
| alacritty_terminal | 0.26.0 | Apache-2.0 | 1.85 | Exposes `tty`, `Term`, `vte` re-export; depends on `vte 0.15.0` (features `std`, `ansi`) |
| winit | 0.30.13 | Apache-2.0 | 1.70 | Latest stable. 0.31.0-beta.4 (2026-10-24) exists; see API fact 1 |
| wgpu | 30.0.2 | MIT OR Apache-2.0 | 1.87 | Released 2026-11-12. `default-features = false`, features `metal`, `wgsl`, `std`, `parking_lot` |
| cosmic-text | 0.19.0 | MIT OR Apache-2.0 | 1.89 | `default-features = false`, features `std`, `swash` (drops `fontconfig`). Shapes with `harfrust` |
| swash | 0.2.10 | Apache-2.0 OR MIT | - | Same version cosmic-text uses (unified) |
| muda | 0.21.2 | Apache-2.0 OR MIT | 1.90 | Dev-depends on winit 0.30 |
| objc2 | 0.6.5 | MIT | 1.71 | |
| objc2-app-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | 1.71 | |
| objc2-foundation | 0.3.2 | MIT | 1.71 | |
| objc2-user-notifications | 0.3.2 | Zlib OR Apache-2.0 OR MIT | 1.71 | Command-finished notification (FR-SH-2, D94); bundled app only |
| arboard | 3.7.0 | MIT OR Apache-2.0 | 1.71 | |
| rodio | 0.23.0 | MIT OR Apache-2.0 | 1.87 | Pulls cpal 0.18.2 |
| cpal | 0.18.2 | Apache-2.0 | 1.85 | M5, transitive via rodio (CoreAudio output) |
| dasp_sample | 0.11.0 | MIT OR Apache-2.0 | - | M5, transitive via cpal |
| global-hotkey | 0.10.0 | Apache-2.0 OR MIT | 1.77 | Released 2026-11-09 |
| serde | 1.0.229 | MIT OR Apache-2.0 | 1.56 | |
| toml | 1.2.1+spec-1.1.0 | MIT OR Apache-2.0 | 1.76 | Major version is 1.x now (spec says "latest") |
| toml_edit | 0.25.19+spec-1.1.0 | MIT OR Apache-2.0 | 1.85 | D156, Settings window: format-preserving edits of the config file in `inkterm-config` (`edit.rs`); `default-features = false`, features `parse` + `display`; via `[workspace.dependencies]`; was already in `Cargo.lock` (Android-only path through `num_enum`), now also pulls `toml_writer` (already locked, 1.2.0) for `display` |
| notify | 8.2.2 | **CC0-1.0** | 1.88 | 9.0.0-rc.9 exists, not stable. Licence not in the spec allow-list, see deviations |
| image | 0.25.10 | MIT OR Apache-2.0 | 1.88 | `default-features = false`, features `png`, `jpeg`, `gif`, `webp`, `bmp` |
| gif | 0.14.2 | MIT OR Apache-2.0 | 1.62 | M5, transitive via `image` feature `gif`; pulls `weezl` 0.1.12 (MIT OR Apache-2.0) and `color_quant` 1.1.0 (MIT) |
| flate2 | 1.1.11 | MIT OR Apache-2.0 | 1.67 | M5, direct in `inkterm-term`: kitty `o=z` inflate with a hard output cap (zlib-bomb guard, `images/kitty.rs` `inflate`); `default-features = false`, feature `rust_backend` (miniz_oxide, no C zlib) |
| tiny-skia | 0.11.4 | BSD-3-Clause | 1.63 | M8 wanderer (D190, `docs/specs/wanderer.md` FR-WAN-6): CPU stroking of the figure in `inkterm-render` (`wanderer/raster.rs`); `default-features = false`, features `std`, `simd`; was locked only via `sctk-adwaita` (Linux), now also compiled on macOS; pulls `tiny-skia-path` 0.11.4, `strict-num`, `arrayref`, `arrayvec`, `bytemuck`, `cfg-if`, `log` (all already locked) |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | 1.77 | |
| anyhow | 1.0.104 | MIT OR Apache-2.0 | 1.68 | binary crate only |
| tracing | 0.1.44 | MIT | 1.65 | |
| insta | 1.49.0 | Apache-2.0 | 1.66 | dev |
| proptest | 1.12.0 | MIT OR Apache-2.0 | 1.88 | dev |
| criterion | 0.8.2 | Apache-2.0 OR MIT | 1.86 | dev |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 | - | M1, `inkterm-term`: `FairMutex` around each pane's engine (already in the graph via alacritty_terminal) |
| polling | 3.11.0 | Apache-2.0 OR MIT | - | M1, `inkterm-term`: the PTY thread's poller (same version the core's `tty` registers with) |
| libc | 0.2.191 | MIT OR Apache-2.0 | - | M1, `inkterm-term`: `getpwuid_r` for the login shell (FR-PTY-1) |
| rustix | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | - | M1, `inkterm-term`: features `std`, `termios` (`tcsetwinsize`), `process` (`getuid`) |
| serde_json | 1.0.154 | MIT OR Apache-2.0 | - | M1, dev: loads the upstream ref fixtures (T-REF) |
| velato | 0.12.0 | Apache-2.0 OR MIT | - | M9 WP1d, `inkterm-render` (`default-features = false`, no vello): parses and evaluates Lottie clips; our flattening `RenderSink` draws them (FR-LOT-1, D216, D228). The owner approved the fetch (2026-11-20) |
| kurbo | 0.13.1 | Apache-2.0 OR MIT | - | M9 WP1d, `inkterm-render`: path types and flattening for the Lottie sink (a velato dependency; also a direct dependency for `PathEl`, `Affine`, `flatten`) |
| peniko | 0.6.1 | Apache-2.0 OR MIT | - | M9 WP1d, `inkterm-render` (`default-features = false`): the brush types of velato's `RenderSink` (solid colours and gradients); re-exports `color` |
| color | 0.3.3 | Apache-2.0 OR MIT | - | M9 WP1d: colour types of peniko (transitive) |
| serde_repr | 0.1.21 | MIT OR Apache-2.0 | - | M9 WP1d: velato's schema (transitive proc macro) |
| polycool | 0.4.0 | MIT OR Apache-2.0 | - | M9 WP1d: kurbo's root finding (transitive; not in the D228 list, found by `cargo tree`) |
| euclid | 0.22.14 | MIT OR Apache-2.0 | - | M9 WP1d: appears in `Cargo.lock` only (an optional dependency of kurbo/peniko that no enabled feature uses); not in the build graph (`cargo tree -i euclid` is empty) |

### Compatibility of the resolved graph (aarch64-apple-darwin, 451 packages locked)

- `raw-window-handle`: a single version, 0.6.2, shared by winit 0.30.13 and wgpu 30.0.2.
- cosmic-text does not depend on wgpu at all (only `glyphon` does, which we do not use), so
  there is no wgpu version constraint from text.
- `vte`: a single version, 0.15.0, only through alacritty_terminal. No direct `vte` dependency.
- Duplicates worth knowing (compile time / binary size only, no conflict):
  - `objc2` 0.5.3 + `objc2-app-kit`/`objc2-foundation` 0.2.2 come only from winit 0.30.13;
    everything else (muda, arboard, global-hotkey, wgpu-hal, cpal, our code) uses objc2 0.6.5 /
    0.3.2. Consequence: objects obtained from winit 0.30 (e.g. the `NSView` behind
    `raw-window-handle`) must be passed to our objc2 0.6 code as raw pointers, not as winit's
    typed `Retained<...>`. winit 0.31 uses objc2 0.6 and removes this duplicate.
  - `skrifa` 0.40 (cosmic-text) + 0.44 (swash); `read-fonts`/`font-types` likewise.
  - `smol_str` 0.2 (winit) + 0.3 (cosmic-text); `syn` 2 + 3; `bitflags` 1 + 2.
- Licences in the full graph: all MIT / Apache-2.0 / BSD / ISC / Zlib / MPL-2.0 or dual with
  one of those, except: `notify` (CC0-1.0 only) and `unicode-ident` (`(MIT OR Apache-2.0) AND
  Unicode-3.0`), both need allow-list entries in `deny.toml`; `self_cell` is `Apache-2.0 OR
  GPL-2.0-only` (we take Apache-2.0).

## Verified API facts

### 1. winit on macOS (IME, Option-as-Alt, dead keys, NSTextInputClient, delegate, panel)

Version decision: winit 0.31 is **not** released; latest is 0.31.0-beta.4 (2026-10-24,
MSRV 1.86). Recommendation: pin **0.30.13** now (stable; muda's own dev-dependency; the M0
prototype does not need panel or delegate features). Re-evaluate at the start of M4: if 0.31.0
stable is out by then, migrate before the application shell is written, because 0.31 solves
risks 11 and 13 directly (see below). The 0.30 -> 0.31 API change is large (trait-object
windows, new IME request API), so do it once, early, not mid-M4.

Facts for 0.30.13:

- IME events exist: `WindowEvent::Ime(Ime::Enabled | Preedit(String, Option<(usize, usize)>) |
  Commit(String) | Disabled)`. `Window::set_ime_allowed` (`winit-0.30.13/src/window.rs:1283`)
  must be called with `true`, otherwise `interpretKeyEvents` is never called
  (`src/platform_impl/macos/view.rs:466`, `keyDown:` guarded by `ime_allowed`).
  `Window::set_ime_cursor_area(position, size)` (`src/window.rs:1248`) is implemented on macOS
  (`src/platform_impl/macos/window_delegate.rs:1553`) and is what `firstRectForCharacterRange`
  returns, converted to screen coordinates (`view.rs:377-391`), so the candidate window can be
  placed at the cursor cell. `set_ime_purpose` is a no-op on macOS (`window_delegate.rs:1570`).
  Preedit cursor range is converted from UTF-16 to UTF-8 byte offsets and clamped
  (`view.rs:314-332`).
- `NSTextInputClient` is implemented by `WinitView` (`view.rs:243`) but **not fully**:
  `selectedRange` always returns `{NSNotFound, 0}` (`view.rs:263-267`),
  `validAttributesForMarkedText` returns an empty array (`view.rs:355-358`),
  `attributedSubstringForProposedRange` returns `None` (`view.rs:361-368`),
  `characterIndexForPoint` returns 0 (`view.rs:371-374`), and the `replacementRange` arguments
  of `setMarkedText`/`insertText` are ignored (`view.rs:276`, `view.rs:394`, both with
  `TODO`). Effects: no reconversion, no IME access to surrounding text, no
  replacement-range edits. Basic Japanese/Chinese/Korean composition and commit are supported;
  whether the T-IME matrix passes must be checked by running it (risk 1 stays open).
- Option-as-Alt: `WindowExtMacOS::set_option_as_alt(OptionAsAlt)` (`src/platform/macos.rs:161`)
  with `OptionAsAlt::{OnlyLeft, OnlyRight, Both, None}` (`macos.rs:518-533`), also settable at
  build time via `WindowAttributesExtMacOS`. Implementation replaces the `NSEvent` with one whose
  characters are `charactersIgnoringModifiers` when the chosen Option key is held without
  Ctrl/Cmd (`view.rs:1109-1135`). This maps 1:1 to FR-IN-2 `option_as_meta`
  (`left`/`right`/`both`/`none`); the other Option key still composes.
- Dead keys: the logical key of a dead key is reported as `Key::Dead(Option<char>)`
  (`src/platform_impl/macos/event.rs:87`). With IME allowed, AppKit's text input system turns a
  dead key into marked text and the composed character into `insertText`, i.e. the app sees
  `Ime::Preedit("´")` then `Ime::Commit("é")`. FR-IN-3 therefore rides on the IME path; to be
  confirmed with US-International in the manual matrix.
- `NSApplication` delegate: winit 0.30 **does** install its own delegate
  (`src/platform_impl/macos/event_loop.rs:240`, `app.setDelegate(...)`), class
  `WinitApplicationDelegate`, which implements only `applicationDidFinishLaunching:` and
  `applicationWillTerminate:` (`src/platform_impl/macos/app_state.rs:63-73`). It also overrides
  `-[NSApplication sendEvent:]` (`src/platform_impl/macos/app.rs:69`). So `application:openURLs:`,
  `applicationShouldHandleReopen:` etc. are not delivered: risk 13 is **confirmed** for 0.30.
  The spec's mitigation (Apple Event handlers on `NSAppleEventManager` + `servicesProvider`,
  installed after launch) is compatible with this code; it is not yet run.
- Panel: winit 0.30 windows are always class `WinitWindow`, a subclass of `NSWindow`
  (`src/platform_impl/macos/window.rs:100-102`); there is no panel option. A `CAMetalLayer`
  view can live in an `NSPanel` we create ourselves: wgpu's Metal backend accepts any
  `NSView` through `RawWindowHandle::AppKit` (`wgpu-hal-30.0.2/src/metal/mod.rs:166-169`, calls
  `raw_window_metal::Layer::from_ns_view`, `raw-window-metal-1.1.0/src/lib.rs:402`, which only
  requires an `NSView` on the main thread). So the FR-HK-3 fallback ("AppKit panel +
  `CAMetalLayer`-backed view") is feasible with wgpu; keyboard/IME for that view would then be
  ours (own `NSTextInputClient`), since winit does not own it.

Facts for 0.31.0-beta.4 (for the M4 decision, `winit-appkit-0.31.0-beta.4/`):

- Winit "guarantees that it will not register an application delegate"; the app registers its
  own (`src/lib.rs:8-63`, includes an `application:openURLs:` example). Resolves risk 13.
- `WindowAttributesMacOS::with_panel(bool)`: `NSPanel` with the `NonactivatingPanel` style mask
  (`src/lib.rs:502-512`, class `WinitPanel` at `src/window.rs:389-404`, which also overrides
  `canBecomeKeyWindow`), plus `with_fullscreen_auxiliary` / `set_fullscreen_auxiliary`
  (`src/lib.rs:207`, `src/lib.rs:520`). Covers most of FR-HK-3 without our own window.
- Uses objc2 0.6 and raw-window-handle 0.6 (same as the rest of the stack).
- IME API is reworked (`Window::request_ime_update(ImeRequest)`, `ImeCapabilities`,
  `Ime::DeleteSurrounding`; `winit-core-0.31.0-beta.4/src/window.rs:1420`, `src/event.rs:1073`);
  `NSTextInputClient` is still on the winit view (`winit-appkit .../src/view.rs:238`).

### 2. global-hotkey: Carbon `RegisterEventHotKey`, no Accessibility permission

Confirmed for 0.10.0. Ordinary key combinations are registered with Carbon
`RegisterEventHotKey` (`global-hotkey-0.10.0/src/platform_impl/macos/mod.rs:118`) after
`InstallEventHandler` on `GetApplicationEventTarget()` (`mod.rs:59`); the FFI links
`Carbon.framework` (`ffi.rs:92`, declarations at `ffi.rs:105-122`). This API needs no
Accessibility permission. Exception: **media keys** (`Code::Media*`, `is_media_key`, `mod.rs:147`,
`mod.rs:536`) use a `CGEventTapCreate` tap (`mod.rs:213`), which does need permission and
returns `Error::FailedToWatchMediaKeyEvent` when it fails. Inkterm must reject media keys as
`hotkey_window.key`. Registration errors are returned from `register` (OSStatus included,
`mod.rs:134`), which feeds the FR-HK-2 banner. The handler runs on the main run loop, which
winit drives.

### 3. muda with winit

muda 0.21.2 (2026-10-08) is the latest. It is built and tested against winit 0.30 (its
`[dev-dependencies] winit = "0.30"`). On macOS `Menu::init_for_nsapp()` simply calls
`NSApplication::setMainMenu` (`muda-0.21.2/src/platform_impl/macos/mod.rs:168-172`), so it
works with winit's `NSApplication`; build the event loop with
`EventLoopBuilderExtMacOS::with_default_menu(false)` so winit does not install its own menu.
README "Note for winit or tao users" (`README.md:135-150`): forward `MenuEvent`s through
`MenuEvent::set_event_handler` + `EventLoopProxy` so the loop wakes on menu activation.

### 4. wgpu: latest and Metal-only features

wgpu 30.0.2 (2026-11-12) is the latest. Default features are
`std, parking_lot, dx12, metal, gles, vulkan, wgsl, webgpu` (`wgpu-30.0.2/Cargo.toml`,
`[features]`). Metal only:

```toml
wgpu = { version = "=30.0.2", default-features = false, features = ["metal", "wgsl", "std", "parking_lot"] }
```

and create the instance with `backends: wgpu::Backends::METAL`. `std` must be kept explicitly
when default features are off. This combination resolved and compiled in the scratch crate.

### 5. cosmic-text + swash: shaping/fallback in cosmic-text, own rasterisation via swash

Yes, supported by the public API (cosmic-text 0.19.0, swash 0.2.10):

- Shaping is done by `harfrust` inside cosmic-text (`cosmic-text-0.19.0/Cargo.toml:132`,
  `src/shape.rs:89-94`). Results: `ShapeLine` (`src/shape.rs:1193`) or `Buffer::layout_runs`
  (`src/buffer.rs:1134`) give `LayoutGlyph`s with font id, glyph id and position;
  `LayoutGlyph::physical(offset, scale)` (`src/layout.rs:89`) yields a `CacheKey`
  (`src/glyph_cache.rs:19`) with subpixel bin.
- `FontSystem::get_font(id, weight)` (`src/font/system.rs:302`) returns the `Font`, and
  `Font::as_swash()` (`src/font/mod.rs:111`, feature `swash`) returns a `swash::FontRef`. With
  our own `swash::scale::ScaleContext` + `Render` we rasterise into our own atlas;
  cosmic-text's `SwashCache` (`src/swash.rs:132`) is optional and can be ignored.
- swash is the same version on both sides (cosmic-text requires `swash ^0.2.6`), so the
  `FontRef` type is shared.
- Font fallback in cosmic-text is **not** CoreText cascade lists: on macOS it is a static
  name list (`src/font/fallback/macos.rs:30` `common_fallback`: ".SF NS", "Menlo",
  "Apple Color Emoji", "Geneva", "Arial Unicode MS"; plus per-script lists at line 61) applied
  over fonts loaded by `fontdb` from the system font directories. See deviation D3.

### 6. Font licences and monospace metrics

Fonts were downloaded into the scratchpad only (google/fonts `main` and githubnext/monaspace
`main`, release v1.400); not added to the project. Advance widths were read from `hmtx` via
`cmap` with a small parser. Zero advances on combining marks (U+0300 block) are expected and
not counted as defects.

| Font | Licence (file) | Styles available | Monospace result | Coverage notes |
|---|---|---|---|---|
| Courier Prime | SIL OFL 1.1 (`ofl/courierprime/OFL.txt`, "Copyright 2015 The Courier Prime Project Authors") | Regular, Bold, Italic, Bold Italic | Strict: every mapped glyph 1228/2048 em, `post.isFixedPitch = 1`, PANOSE monospaced, all 4 styles | 383 code points; no box drawing, no block elements, no Powerline -> procedural glyphs + fallback needed |
| Cutive Mono | SIL OFL 1.1 (`ofl/cutivemono/OFL.txt`) | Regular only | Nearly: 1240/2048 for ASCII and Latin-1, but U+00B7 MIDDLE DOT has advance 165; `post.isFixedPitch = 0` | 447 code points; no box/blocks; no bold or italic face (bold would be synthetic) |
| IBM Plex Mono | SIL OFL 1.1 (`ofl/ibmplexmono/OFL.txt`, RFN "Plex") | full family | Strict: 600/1000 em, `isFixedPitch = 1` | 930 code points; full box drawing and block elements; no Powerline |
| Monaspace Xenon | SIL OFL 1.1 (repo `LICENSE`, RFN "Monaspace", incl. "Xenon") | full family (static OTF), plus variable | Strict: every mapped glyph 1240/2000 em, `isFixedPitch = 1` | 2460 code points; box drawing, blocks, 38 Powerline PUA glyphs; ships texture-healing `calt`, which must stay off with ligatures off |
| Special Elite | Apache-2.0 (`apache/specialelite/LICENSE.txt`) | Regular only | **Proportional**: dozens of distinct ASCII advances (402 to 1429 / 2048 em), `isFixedPitch = 0` | 368 code points; no box/blocks; no bold/italic |

Reserved Font Names (Plex, Monaspace, Courier Prime per OFL) only matter if we modify and
redistribute a font; we bundle unmodified files.

## alacritty_terminal capability audit (version 0.26.0)

- Audited crate: `alacritty_terminal = "=0.26.0"` (latest on crates.io as of 2026-11-16, `cargo search`),
  re-exported parser `alacritty_terminal::vte` = `vte 0.15.0`. Edition 2024, MSRV 1.85.
- Paths below: `at/` = `~/.cargo/registry/src/index.crates.io-*/alacritty_terminal-0.26.0/src/`,
  `vte/` = `~/.cargo/registry/src/index.crates.io-*/vte-0.15.0/src/`.
- Test program: `Term<Capture>` driven by `alacritty_terminal::vte::ansi::Processor`, with an
  `EventListener` that records every `Event` (`PtyWrite` replies, and the callback events
  `TextAreaSizeRequest` / `ColorRequest` / `ClipboardLoad` evaluated with a fixed input). It lives
  outside the repo (session scratchpad `audit/src/main.rs`, output in `audit/out.txt`) and is not
  part of the project.

### Capability table

| # | Item | Native? | Evidence | Consume list |
|---|---|---|---|---|
| 1 | OSC 7 (cwd) | No | `vte/ansi.rs:1349-1525` `osc_dispatch` has no `b"7"` arm, falls to `unhandled`; test: no event | **keep** (ours) |
| 2 | OSC 133 (prompt marks) | No | same match, no `b"133"` arm; test: no event | **keep** (ours) |
| 3 | XTVERSION `CSI > q` | No | `vte/ansi.rs:1711` only `('q', [b' '])` (DECSCUSR); test `CSI > q`, `CSI > 0 q`: no reply | **keep** (ours, `DCS > \| Inkterm <v> ST`) |
| 4 | Mode 1016 (SGR-pixel) + DECRQM | No | `vte/ansi.rs:898-918` `PrivateMode::new` has no 1016 -> `Unknown`, ignored by `at/term/mod.rs:1934`; test `CSI ?1016h CSI ?1016$p` -> `CSI ?1016;0$y` (not recognised) | **keep** (ours, mode store + DECRQM reply 1/2) |
| 5a | `CSI 14 t` | Yes (via event) | `vte/ansi.rs:1739-1745` -> `at/term/mod.rs:2259` emits `Event::TextAreaSizeRequest(fn(WindowSize))` -> `CSI 4;{lines*cell_h};{cols*cell_w} t`; test: `ESC[4;432;720t` for 24x80, 9x18 cells | **remove**; the listener must evaluate the callback and push the reply into the ordered PTY write queue |
| 5b | `CSI 16 t` | No | no arm for 16 (`vte/ansi.rs:1739-1745`); test: no event | **keep** (ours, `CSI 6;cell_h;cell_w t`) |
| 5c | `CSI 18 t` | Yes | `at/term/mod.rs:2268` `PtyWrite("ESC[8;{lines};{cols}t")`; test: `ESC[8;24;80t` | **remove** |
| 5d | `CSI 21 t` (title report) | Not answered (good) | `vte/ansi.rs:1739-1745` -> `unhandled`; test: only `Title` event, no reply | nothing to do (SEC rule holds natively) |
| 6 | DECRQSS `DCS $ q` | No | `vte/ansi.rs:1311-1327` `hook`/`put`/`unhook` only log - no DCS is handled at all; test `DCS $qm ST`, `DCS $qr ST`: no reply | **keep** (ours, `m`, ` q`, `r` only, never echo) |
| 7 | XTGETTCAP `DCS + q` | No | same (`hook` unhandled); test `DCS +q544e ST`: no reply | **keep** (ours, fixed table) |
| 8 | Kitty keyboard flag stack | Yes, per screen, **gated and buggy** | `vte/ansi.rs:1746-1764`; `at/term/mod.rs:1275-1330` (push/pop/report/set), stacks `keyboard_mode_stack` / `inactive_keyboard_mode_stack` swapped in `swap_alt` `at/term/mod.rs:726`. Only active when `Config::kitty_keyboard = true` (default false: test -> no reply). Test (enabled): push 1 -> `?1u`, push 5 -> `?5u`, enter 1049 -> `?0u`, alt push 3 -> `?3u`, leave alt -> `?5u`, pop -> `?1u`, pop 5 -> `?0u`. **Bug A:** `CSI = 8;2 u` changes `TermMode` but not the stack top, so `CSI ? u` still reports `?3u` (`at/term/mod.rs:1323-1329` + `1029-1039`). **Bug B (DoS):** push beyond 4096 entries calls `self.title_stack.remove(0)` instead of trimming the keyboard stack (`at/term/mod.rs:1295-1301`); with an empty title stack it **panics** (test: 4097 x `CSI > 1 u` -> `removal index (is 0) should be < len (is 0)`) | **forward**, but guard in the handler wrapper (see Spec impact 3) |
| 9 | DECRQCRA `CSI ... * y` | No | no `('y', [b'*'])` arm in `csi_dispatch` (`vte/ansi.rs:1558-1769`); test: no reply | keep as specified (only under `esctest-harness`) |
| 10 | Sync updates (2026) buffered inside `Processor` | Yes, buffers; disable-able | `vte/ansi.rs:36` `SYNC_UPDATE_TIMEOUT = 150 ms`, `:39` buffer cap `0x20_0000` (2 MiB, overflow ends the sync), `:298-312` `advance` diverts to `advance_sync` while `Timeout::pending_timeout()`; BSU detected in `csi_dispatch` `:1603-1612` for **any** `CSI ? ...2026... h` (also combined), ESU/extension inside the buffer only for the exact 8 bytes `ESC[?2026h/l` (`:400-418`). `StdSyncHandler` (`:443-470`) **never expires on its own**: `pending_timeout()` is `timeout.is_some()`; the caller must poll `sync_timeout().sync_timeout()` (an `Instant`) and call `Processor::stop_sync(handler)` (`:315`). Test (std): after BSU+`abc` grid empty, 3 bytes buffered; 200 ms later + `d` still buffered; ESU flushes `abcd`; DECRQM 2026 sent during sync is answered only at ESU and says `?2026;2$y` (reset) - `at/term/mod.rs:2084` always reports Reset. Legacy `DCS = 1 s` is not recognised (test: printed immediately). **Disable:** `Processor<T: Timeout>` is generic; a custom `Timeout` whose `pending_timeout()` returns `false` turns buffering off (test `Processor<NoSync>`: BSU+`abc` visible at once, 0 bytes buffered). `Term` treats `SyncUpdate` set/unset as no-op (`at/term/mod.rs:1992, 2041`) | **keep** consuming `CSI ?2026 h/l`, `DCS =1/2 s`, DECRQM 2026 (ours). Additionally use a never-pending `Timeout` (belt and braces) |
| 11 | SGR 5/6 blink kept in cell flags | No | `vte/ansi.rs:1844-1845` parses `Attr::BlinkSlow/BlinkFast`, but `at/term/mod.rs:1881-1930` `terminal_attribute` ignores them and `at/term/cell.rs` `Flags` (u16) has no BLINK bit; test: `ESC[1;5mA` -> `Flags(BOLD)` only | n/a (blink is drawn steady anyway, see Spec impact 6) |
| 12 | Damage info | Yes: per viewport line, one inclusive column span | `at/term/mod.rs:137-215` `LineDamageBounds { line, left, right }`, `TermDamage::{Full, Partial(TermDamageIterator)}`, `Term::damage(&mut self)` `:458`, `Term::reset_damage()` `:489`. Span is a min/max union per line (gaps included), old and new cursor cells are always added, lines are viewport indices, any scroll (LF at bottom, region scroll `:762, :789`), display-offset change, alt swap, resize, colour change or insert mode -> `Full`. Test: writes -> `[{0,0,0} (old cursor), {2,3,8}, {9,4,20}]`; LF at bottom -> `Full`; `EL 2` -> `{4,0,79}` | n/a; spans usable for image invalidation only when `Partial`, `Full` must be treated as "span unknown" |
| 13 | Row-only resize | Yes (no reflow), rules below | `at/term/mod.rs:655-711` `Term::resize` -> `at/grid/resize.rs:14-96`. **Shrink** (`shrink_lines` `:72-96`): only `max(0, cursor_line + 1 - new_lines)` top rows are scrolled into history (`scroll_up` -> `increase_scroll_limit`, evicting the oldest row when history is full); **all rows below the cursor that no longer fit are discarded** (`raw.rotate` + `shrink_visible_lines`). **Grow** (`grow_lines` `:43-65`): `from_history = min(history_size, added)` rows are pulled out of history (cursor moves down by that), the remaining `added - from_history` rows are new blank rows at the bottom. Test: 5->3 rows, history 4->6 (2 pushed, cursor (4)->(2)); 3->7, history 6->2; 7->12, history 2->0, 3 blank rows at the bottom; full history cap 3: 5->3 evicts L1, L2; cursor on row 1 with text on row 5: 6->3 drops row 5 (`A5`) entirely, no history growth | n/a (wrapper rule, see Spec impact 4) |
| 14a | DA1 / DA2 | Yes | `vte/ansi.rs:1572` -> `at/term/mod.rs:1257-1272`; test DA1 -> `ESC[?6c`, DA2 -> `ESC[>0;2600;1c`; DA3 `ESC[=c` -> nothing | DA1 not on list; see Spec impact 7 (sixel bit) |
| 14b | DSR 5/6 | Yes | `at/term/mod.rs:1332-1345`; test `ESC[0n`, `ESC[3;7R` | - |
| 14c | DECRQM | Yes, ANSI and DEC | `vte/ansi.rs:1703-1710` -> `at/term/mod.rs:2046-2096, 2135-2150`; replies `CSI ? Ps;Pm $ y` with 0 (unknown), 1, 2; test `?2004` -> 1, `?1049` -> 2, `?9999` -> 0, `?9` -> 0, `?1047` -> 0, ANSI `4` -> 1, `20` -> 2, `99` -> 0; `?2026` always 2 | keep DECRQM 2026 and 1016 ours; all others native |
| 14d | OSC 4 / 10 / 11 / 12 queries | Yes (via event) | `vte/ansi.rs:1366-1391, 1422-1454` -> `at/term/mod.rs:1675` `Event::ColorRequest(index, fn(Rgb) -> String)`; index 0..255, 256 fg, 257 bg, 258 cursor; reply `OSC n;rgb:rrrr/gggg/bbbb` with the request's terminator; test OK | - (listener supplies the effective exact-mode colour) |
| 14e | OSC 52 | Yes, policy-gated | `vte/ansi.rs:1483-1494` -> `at/term/mod.rs:1705-1740`; `Config::osc52` default `OnlyCopy`; test store -> `ClipboardStore(Clipboard, "hello")`, load ignored by default, with `CopyPaste` -> `ClipboardLoad(cb, fn)` | - |
| 14f | OSC 8 | Yes | `vte/ansi.rs:1393-1420` -> `Term::set_hyperlink` `at/term/mod.rs:1874`; per cell `Cell::hyperlink()` (`at/term/cell.rs:219`); test OK | - |
| 14g | modifyOtherKeys `CSI > 4 ; n m` / `CSI ? 4 m` | Parsed, not implemented | `vte/ansi.rs:1685-1700` calls `set_modify_other_keys` / `report_modify_other_keys`, which are default no-ops (`vte/ansi.rs:723, 728`), `Term` does not override; test: no reply | new item, see Spec impact 8 |
| 14h | Alt screen 47 / 1047, mouse mode 9 | No | not in `PrivateMode::new` (`vte/ansi.rs:898-918`); only 1049 swaps screens | new item, see Spec impact 9 |
| 16 | PTY fds CLOEXEC; child exit | CLOEXEC yes (non-atomic on macOS); exit via SIGCHLD self-pipe | `tty::new` (`at/tty/unix.rs:195`) uses `rustix_openpty::openpty`, which on macOS calls `libc::openpty` and then sets `FD_CLOEXEC` with `fcntl` (`rustix-openpty-0.2.0/src/lib.rs:60-107`): a window exists where a concurrent `fork` in another thread inherits the fds. Master set `O_NONBLOCK` (`:439`). Child: `setsid`, `TIOCSCTTY`, closes master/slave, resets SIGCHLD/HUP/INT/QUIT/TERM/ALRM (`:248-275`). Exit: `signal_hook::low_level::pipe::register(SIGCHLD, UnixStream)` (`:278-286`, process-global handler, one per Pty); `EventedPty::next_child_event(&mut self)` (`:382-404`) reads one byte from the pipe and `child.try_wait()` -> `ChildEvent::Exited(Option<ExitStatus>)`. Without `EventLoop`: `EventedReadWrite::register(&Arc<polling::Poller>, ...)` (`:328-346`) adds the PTY file (key 0) and the signal pipe (key 1, level) to a `polling::Poller`; or call `next_child_event()` after each read/EOF. `Drop for Pty` sends SIGHUP and **blocks in `child.wait()`** (`:309-320`) | - |

### API names (0.26.0)

- Crate root: `alacritty_terminal::{Term, Grid, vte}`; modules `event`, `event_loop` (unused), `grid`,
  `index`, `selection`, `sync`, `term`, `thread`, `tty`, `vi_mode`.
- PTY: `tty::new(config: &tty::Options, window_size: event::WindowSize, window_id: u64) -> io::Result<tty::Pty>`;
  `tty::from_fd(config, window_id, master: OwnedFd, slave: OwnedFd)`;
  `tty::Options { shell: Option<tty::Shell>, working_directory: Option<PathBuf>, drain_on_exit: bool, env: HashMap<String, String> }`;
  `tty::Shell::new(program: String, args: Vec<String>)`; `tty::setup_env()` (sets process-wide `TERM`/`COLORTERM`
  via `env::set_var` - do not call it; set env through `Options::env`);
  `Pty::child(&self) -> &Child`, `Pty::file(&self) -> &File`;
  traits `tty::EventedReadWrite { register, reregister, deregister, reader, writer }`,
  `tty::EventedPty::next_child_event(&mut self) -> Option<tty::ChildEvent>`, `tty::ChildEvent::Exited(Option<ExitStatus>)`;
  resize: `event::OnResize::on_resize(&mut self, WindowSize)` (TIOCSWINSZ; `die!` on failure).
- `event::WindowSize { num_lines: u16, num_cols: u16, cell_width: u16, cell_height: u16 }`.
- `event::EventListener { fn send_event(&self, event: Event) }`; `event::VoidListener`;
  `event::Event::{MouseCursorDirty, Title(String), ResetTitle, ClipboardStore(ClipboardType, String),
  ClipboardLoad(ClipboardType, Arc<dyn Fn(&str) -> String>), ColorRequest(usize, Arc<dyn Fn(Rgb) -> String>),
  PtyWrite(String), TextAreaSizeRequest(Arc<dyn Fn(WindowSize) -> String>), CursorBlinkingChange, Wakeup,
  Bell, Exit, ChildExit(ExitStatus)}`.
- `Term::new<D: Dimensions>(config: term::Config, dimensions: &D, event_proxy: T) -> Term<T>`;
  `term::Config { scrolling_history: usize, default_cursor_style, vi_mode_cursor_style, semantic_escape_chars,
  kitty_keyboard: bool, osc52: term::Osc52 }` (`Osc52::{Disabled, OnlyCopy (default), OnlyPaste, CopyPaste}`);
  `Term::set_options(Config)`; `Term::resize<S: Dimensions>(S)`; `Term::mode() -> &TermMode`;
  `Term::grid() / grid_mut()`; `Term::renderable_content() -> RenderableContent { display_iter, selection,
  cursor, display_offset, colors, mode }`; `Term::colors()`, `Term::cursor_style()`, `Term::swap_alt()`, `Term::exit()`.
  `term::test::TermSize::new(columns, screen_lines)` implements `Dimensions` (public, usable in production).
- Parser: `vte::ansi::Processor<T: Timeout = StdSyncHandler>`; `Processor::new()`;
  `Processor::advance<H: Handler>(&mut self, handler: &mut H, bytes: &[u8])`; `stop_sync(&mut self, &mut H)`;
  `sync_timeout(&self) -> &T`; `sync_bytes_count()`; trait `vte::ansi::Timeout { set_timeout(Duration),
  clear_timeout(), pending_timeout() -> bool }` (requires `Default`); trait `vte::ansi::Handler` (implemented by
  `impl<T: EventListener> Handler for Term<T>`, `at/term/mod.rs:1059`; every method has a default, so a
  delegating wrapper must forward each one explicitly).
- `grid::Dimensions { total_lines(), screen_lines(), columns(), last_column(), topmost_line(), bottommost_line(),
  history_size() }` (implemented by `Term` and `Grid`); `Grid::display_offset()`, `Grid::cursor` (pub field),
  `Grid::update_history(usize)`, `Grid::clear_history()`; indexing `grid[Line(i32)][Column(usize)]`,
  history rows are negative `Line`s down to `topmost_line()`.
- Viewport: `Term::scroll_display(&mut self, grid::Scroll)` with `Scroll::{Delta(i32), PageUp, PageDown, Top, Bottom}`.
- Damage: `Term::damage(&mut self) -> TermDamage<'_>`, `Term::reset_damage()`,
  `term::TermDamage::{Full, Partial(TermDamageIterator)}`, `term::LineDamageBounds { line, left, right }`.
- Selection: `selection::Selection::new(SelectionType, Point, index::Side)`, `update(Point, Side)`,
  `rotate`, `is_empty`, `include_all`, `to_range(&Term) -> Option<SelectionRange>`;
  `SelectionType::{Simple, Block, Semantic, Lines}`; `Term::selection: Option<Selection>` (pub field);
  `Term::selection_to_string()`, `Term::bounds_to_string(start, end)`.
- Search: `term::search::RegexSearch::new(&str) -> Result<RegexSearch, Box<BuildError>>`;
  `Term::search_next(&self, &mut RegexSearch, origin: Point, index::Direction, Side, max_lines: Option<usize>)
  -> Option<Match>` (`Match = RangeInclusive<Point>`); `regex_search_left/right(&mut RegexSearch, start, end)`;
  `term::search::RegexIter::new(start, end, Direction, &Term, &mut RegexSearch)`; also `bracket_search`,
  `semantic_search_left/right`, `inline_search_left/right`, `line_search_left/right`.

### Spec impact

1. **5.4 consume list, final state for 0.26.0.** Remove `CSI 14 t` and `CSI 18 t` (native; 14 needs the
   `TextAreaSizeRequest` callback answered by our listener). Keep everything else marked *audit*:
   OSC 133, OSC 7, XTVERSION, `CSI ?1016 h/l` + its DECRQM, `CSI 16 t`, DECRQSS, XTGETTCAP are all
   absent from the core. Kitty keyboard stays forwarded (core tracks a per-screen stack), with the guard in item 3.
2. **5.3 sync output.** The assumption "processor buffers between BSU and ESU" is correct, but details differ:
   the 150 ms timeout is **not** enforced by the core (`StdSyncHandler` never expires; the upstream
   `EventLoop` polls `sync_timeout()` and calls `stop_sync`); BSU is also detected inside combined
   `CSI ? ...;2026 h`; legacy `DCS = 1/2 s` is not supported; DECRQM 2026 always answers "reset" and is
   delayed until ESU while buffering. A supported off-switch exists: `Processor<T: Timeout>` with a custom
   `Timeout` whose `pending_timeout()` returns `false`. Recommendation: keep consuming 2026 in the pre-parser
   (as specified) **and** instantiate `Processor<NeverSync>`, so a 2026 that slips through (e.g. a split
   combined sequence) can never stall the grid. Record in `docs/STACK.md`.
3. **FR-VT-7 kitty keyboard.** Native stack works per screen only with `Config::kitty_keyboard = true`
   (must be set). Two upstream defects: (a) `CSI > u` pushed past 4096 entries panics when the title stack
   is empty (`title_stack.remove(0)` typo) - a **remote DoS by any program** (SEC); (b) `CSI = flags ; mode u`
   does not update the stack top, so `CSI ? u` reports stale flags. The spec's "forwarded if the core tracks
   the flag stack" is not enough: the delegating `Handler` wrapper (5.3) must intercept
   `push_keyboard_mode` / `pop_keyboard_modes` / `set_keyboard_mode` / `report_keyboard_mode`, keep its own
   per-screen stacks (bounded, oldest dropped), and drive `Term` only via `set_keyboard_mode(mode, Replace)`;
   or the pre-parser consumes these sequences. Either way the core's push path must never be reached.
4. **5.3 row-only resize.** "Shrinking pushes top rows into history" is only partly true: the core pushes
   exactly `max(0, cursor_line + 1 - new_lines)` rows into history (evicting oldest if full) and **discards**
   rows below the cursor that no longer fit (their content is lost, not moved). Growing pulls
   `min(history_size, added)` rows from history and appends `added - pulled` blank rows at the bottom.
   The wrapper must: count `pushed = max(0, cursor_line + 1 - new_lines)`, `evicted += pushed - growth of
   history`, and **retire the ids (and anchors: images, prompt marks) of the discarded bottom rows**; new
   bottom rows on grow get fresh ids. The T-SEED property test must include "cursor not on the last row".
   On the alt screen `Term::resize` resizes without reflow and with no history.
5. **5.3 damage / generation counters.** Damage is per viewport line with one inclusive `left..=right`
   union span; any scroll, alt swap, resize or display-offset change yields `TermDamage::Full` with no
   per-line info, and the old/new cursor cells are always reported. So "bump generation for every row the
   core reports as damaged" degrades to "all visible rows" on `Full`; the wrapper's own observation of
   scroll / erase / insert-delete-line operations is required, as the spec already lists. Damage is
   viewport-relative (`line` index), must be read before `reset_damage()`, and `Term::damage` takes
   `&mut self`.
6. **3.5 / FR-VT-1 blink.** `Term` drops SGR 5/6: there is no blink bit in `Flags` (u16 bitflags, all bits
   but one used). "Accepted and drawn steady" is satisfied trivially (rendered as normal text). If the
   look ever needs to know blink cells, the wrapper must record it from `terminal_attribute(Attr::BlinkSlow/
   BlinkFast/CancelBlink)` itself.
7. **FR-VT-5 DA1.** Core answers `CSI ? 6 c` (VT102, no attributes). If sixel (4.8) is advertised, DA1 must
   carry `4` (e.g. `CSI ? 62 ; 4 ; 22 c`), so DA1 (`CSI c` / `CSI 0 c`) must be added to the consume list.
   DA2 reports `CSI > 0 ; 2600 ; 1 c` (alacritty_terminal version), acceptable or consume if Inkterm wants
   its own version there.
8. **FR-VT-7 modifyOtherKeys.** Parsed by vte but `Term` implements neither set nor report (no-op defaults):
   the wrapper `Handler` must implement `set_modify_other_keys` / `report_modify_other_keys` itself and keep
   the level in our mode store (the input encoder has no `TermMode` bit for it).
9. **FR-VT-1 / FR-VT-4 modes not in the core.** Alternate screen `47` and `1047` (only `1049` exists),
   mouse mode `9` (X10) and `1016` are unknown to the core (DECRQM answers 0). Either add `47/1047` and `9`
   to the consume list (47/1047 implemented by calling `Term::swap_alt` without cursor save/restore) or
   drop them from FR-VT-1/FR-VT-4 in `docs/DEVIATIONS.md`.
10. **5.3 child exit / PTY.** No `child_watcher`: `tty::Pty` installs a process-global SIGCHLD handler
    (signal-hook self-pipe, one registration per pane) and exposes `EventedPty::next_child_event()` plus
    `EventedReadWrite::register` for a `polling::Poller` (keys 0 = PTY, 1 = child event). Our read loop can
    reuse that or call `next_child_event()` on EOF/EIO. `Drop for Pty` sends SIGHUP then **blocks** in
    `waitpid` - drop panes off the main thread. CLOEXEC on the PTY fds is set non-atomically on macOS
    (fork race with other threads); avoid spawning other processes concurrently with pane creation, or
    accept and document the race. Do not call `tty::setup_env()` (process-global `set_var`, sets
    `TERM=alacritty` when that terminfo exists); set `TERM`/`COLORTERM`/`TERM_PROGRAM` via `Options::env`.
    The child also gets `ALACRITTY_WINDOW_ID` and `WINDOWID` env vars unconditionally.
11. **5.3 "exact names unverified".** Resolved by the API list above; `Processor::advance` takes the
    handler first (`advance(&mut handler, bytes)`), and `Term`'s replies arrive only through
    `EventListener::send_event` on the parser thread, so the listener must enqueue them in stream order
    into the single PTY write queue (including the three callback events).

## M1 terminal core decisions (`inkterm-term`, 2026-11-16)

Built against the audit above; every item was exercised by a test (docs/TESTING.md).

- **Read loop.** One thread per pane (`pane.rs`): `polling::Poller` with the PTY master and the
  core's SIGCHLD self-pipe registered through `EventedReadWrite::register` (one `unsafe` call
  required by that API, `// SAFETY:` in place; key 0 = PTY, key 1 = child), level-triggered,
  writable interest only while the write queue is non-empty. Read 64 KiB at a time, at most
  1 MiB per wake before servicing writes. Child exit: `EventedPty::next_child_event` on key 1
  or on EOF/EIO (retried for up to 100 ms when the SIGCHLD byte trails the EOF).
- **Lock and yield.** The engine sits in a `parking_lot::FairMutex`; one lock acquisition parses
  at most 64 KiB, and `FairMutexGuard::bump` hands the lock to a waiter whenever 2 ms have
  passed (checked every 4 KiB) (SPEC 5.5).
- **Processor.** `Processor<NeverSync>`: a `Timeout` whose `pending_timeout()` is always `false`,
  so `vte` never buffers (audit impact 2). The pre-parser still consumes 2026 itself.
- **Write queue.** One ordered `VecDeque<u8>` for input and every reply (core `PtyWrite`, the
  `TextAreaSizeRequest` / `ColorRequest` callbacks resolved at drain time with the current size
  and the exact-mode palette colour, our pre-parser and wrapper replies). Back-pressure: input and
  reply bytes are counted separately; replies are dropped only while more than 1 MiB of
  *replies* is queued (a program flooding queries without reading cannot grow memory; a large
  paste never causes a dropped reply); input beyond 16 MiB queued is refused with `QueueFull`.
- **Resize.** The grid is resized under the lock on the caller's thread; the PTY gets
  `TIOCSWINSZ` through `rustix::termios::tcsetwinsize` on a dup of the master. The core's
  `OnResize::on_resize` is not used: it calls `std::process::exit(1)` when the ioctl fails.
  Rows and columns are applied as two core resizes (rows first, the same order the core uses)
  so the row step keeps every id exactly and only the column step reflows. On the alternate
  screen the same split is used: the row step is replayed on the hidden primary grid's ids
  (D22), the column step marks them for a rebuild.
- **Drop.** `Terminal::drop` only sets a flag and wakes the poller; the pane thread drops the
  `Pty`, whose `Drop` sends SIGHUP and blocks in `waitpid`, so the main thread never blocks
  (test: a child ignoring SIGHUP).
- **Wakeups.** One `AtomicBool` per pane: the callback runs once until the owner acknowledges
  with `snapshot_into` or `take_events`. No snapshot wakeup is posted while a synchronized
  update holds publishing; `snapshot_into` returns `false` then.
- **Fault isolation.** The pane thread body runs under `catch_unwind`; a panic posts
  `TermEvent::Fault(message)` and stops only that pane (SEC-6). `parking_lot` locks do not
  poison, so the last grid stays readable.
- **Environment and child (FR-PTY-1/2, SEC-11).** `Options::env` only (never
  `tty::setup_env`): `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=Inkterm`,
  `TERM_PROGRAM_VERSION`, `INKTERM_PANE_ID`, `LANG` (app locale, else `en_US.UTF-8`) when the
  app has none, profile `env` last. The core sets `ALACRITTY_WINDOW_ID` / `WINDOWID`
  unconditionally, so every command runs through `/usr/bin/env -u ALACRITTY_WINDOW_ID -u
  WINDOWID ...`. Default command: `/usr/bin/login -flp <user> /bin/zsh -fc 'exec -a "$0" "$1"'
  -<name> <shell>` (`-q` when `~/.hushlogin` exists), shell from `getpwuid_r` (directory
  service), then `$SHELL`, then `/bin/zsh`. The core sets `FD_CLOEXEC` after `openpty`
  non-atomically, so PTY creation is serialised by a process-wide lock; all other fds are
  created by std / polling / rustix with close-on-exec. Test: the child lists its fds with
  `lsof`; only stdio (and lsof's own pipes) appear.
  Residual risk: `SPAWN_LOCK` only serialises this crate's own spawns. `rustix-openpty` sets
  `FD_CLOEXEC` on the new master/slave after `openpty` returns, so a `fork` by any other code
  in the process (another crate, a future helper process) racing with pane creation can still
  inherit those two fds. Today nothing else in Inkterm forks; any future spawn site must take
  the same lock (or the PTY creation must move to an atomic `posix_openpt(O_CLOEXEC)` path).
- **History headroom (line identity).** The core's primary history limit is the user's
  scrollback plus `2 * lines + 16`; after every handler call history above the user's limit is
  trimmed (`Grid::update_history(limit)` then `update_history(limit + headroom)`, cheap: the
  core's storage keeps up to 1000 cached rows). So history growth across one call equals the
  rows pushed, exactly, without mirroring the core's scroll paths; the trim is the eviction.
- **Line ids.** Explicit per-row ids from a monotonic counter in a `VecDeque` aligned with the
  core's rows (history oldest first, then screen), see docs/DEVIATIONS.md D20. The wrapper
  mirrors the core's private scroll region (DECSTBM, resize, RIS, DECCOLM) to place fresh rows
  at the end of the scrolled region. Generation = batch stamp of the last content change,
  set by the wrapper per operation (not from `Term::damage`, which always adds the cursor cells).
- **Reflow anchors.** Prompt marks are converted to (logical line, offset) before a column
  change and back afterwards; logical lines before and after are aligned by a content hash
  (prefix, suffix, then lines unique on both sides in order), because the core's reflow can
  drop rows at either end, clamp the cursor, and occasionally merge two logical lines through a
  stale wrap flag (found by the property test). Unmatched anchors are dropped.
- **Consume list as implemented.** Pre-parser: `CSI ? 2026 h/l` (also inside lists; the rest
  is forwarded rebuilt), `DCS = 1 s` / `DCS = 2 s`, `CSI ? 2026 $ p`, `CSI > q` / `CSI > 0 q`,
  `CSI 16 t`, DECSTR `CSI ! p` and DECXCPR `CSI ? 6 n` (D28), DECRQSS (`m`, ` q`, `r`; otherwise `DCS 0 $ r ST`, never echoed), XTGETTCAP
  (fixed table: `TN name Co colors RGB Tc Ms Ss Se Smulx Setulc Sync kbs`; unknown names get
  `DCS 0 + r ST` without echo), OSC 7, OSC 133, OSC 1337 (`File=`... discarded, `CurrentDir=`
  as cwd), kitty APC and sixel DCS (discarded in O(1) memory until M5), DECRQCRA only with
  `esctest-harness`; plus every other DCS and SOS/PM/APC (D18). Size limits: OSC 1 MiB,
  title 4096, OSC 8 URI 2083 / id 250, CSI buffered up to 256 bytes (longer ones pass through),
  DCS header 64, DECRQSS 64, XTGETTCAP 4096, cwd 8192, OSC 133 4096. Removed per audit:
  `CSI 14 t` and `CSI 18 t` (core). Handler wrapper (same stream position, simpler than
  re-tokenising): modes 5 (DECSCNM), 9, 66 (DECNKM), 1016, 47, 1047, 1048 and their DECRQM, the kitty keyboard stack
  (32 entries per screen, oldest dropped; the core's push path is never reached),
  `modifyOtherKeys` set/report (`CSI > 4 ; n m`).
- **T-ESC harness (SPEC 10).** esctest2 (github.com/ThomasDickey/esctest2, commit
  `2798f12149a19c3295e9b4853ab2da4b2eff1b2b`, 2026-09-13, GPL-2.0) is fetched by `just setup`
  into the git-ignored `tools/esctest2/`. It is a separate Python process (run with `python3`
  from `PATH`; checked with Python 3.14), never linked, vendored or shipped, so its licence does
  not reach Inkterm. Invocation (verified in `esctest/escargs.py` at that commit):
  `esctest.py --expected-terminal=xterm --xterm-checksum=334 --max-vt-level=5 --timeout=0.3
  --no-print-logs --v=2 --include=<regex> --logfile=<file>`; results are read from the log
  file (`Run test:` / `Passed.` / `*** TEST ... FAILED` / `Fails as expected` / `Skipped`).
  `--xterm-checksum=334` selects xterm's current DECRQCRA convention: the plain 16-bit sum of
  the characters, erased cells counting as spaces. The harness binary `esctest-harness`
  (`required-features = ["esctest-harness"]`) starts esctest2 with `Terminal::spawn` at 80x24,
  i.e. through the production path; only the feature adds the DECRQCRA reply (honouring
  DECOM). esctest2 asks to resize to 25x80 with `CSI 8 t` in every reset; the core ignores
  it, so all tests run at 24 rows, as specified. A full run takes about 25 s.
- **Measured (release, Apple M5).** `snapshot_into` 200x60 with mixed SGR, wide and combining
  cells: 72 us (budget 300 us). Parse throughput of the whole pipeline (pre-parser, processor,
  wrapper, core, 10 000 lines scrollback, 200x60): 114 MiB/s (`cargo bench -p inkterm-term`).

## M3 terminal core decisions (`inkterm-term`, 2026-11-16)

Additive public API only (no existing item changed or removed); tests in docs/TESTING.md
"Suites of the terminal core (M3)" and "T-SEC".

- **OSC 52 (SEC-2).** Still parsed and base64-decoded by the core (`Term::clipboard_store`,
  invalid base64 and non-UTF-8 dropped there). The core's `Osc52` mode is derived from
  `TerminalConfig::osc52_write` / `osc52_read`; on top, the engine drops stores over
  `osc52_max_bytes` (decoded; default 786 432, the most that fits in 1 MiB of base64) and maps
  every selector to `ClipboardKind::Clipboard`. The pre-parser caps an OSC 52 at the base64
  length of `osc52_max_bytes` (at most the SEC-6 1 MiB) plus 16 bytes for `52;` and the
  selector, so an over-limit write is dropped while it streams in (D60). Reads stay a
  `ClipboardLoadRequest` event; the core's reply closure is queued (16 at most) and only
  `Terminal::answer_clipboard_load` writes a reply, `deny_clipboard_load` drops it, turning
  reading off clears the queue.
- **Hyperlinks (FR-LNK-1, SEC-6).** `Snapshot::hyperlinks` lists `HyperlinkInfo { number, id,
  uri }` for every link referenced by viewport cells (`Snapshot::hyperlink_of`). `id` is `None`
  for the core-generated `<n>_alacritty` ids. The 2083 / 250 byte limits are checked by the
  pre-parser and again in the handler wrapper (`set_hyperlink`).
- **URL detection.** `Terminal::detect_links(&LinkPolicy)` runs the core's `RegexSearch` /
  `RegexIter` over the viewport widened to whole logical lines (`line_search_left/right`), so a
  URL soft-wrapped over rows is one match, as Alacritty's hints do; the URL character class is
  Alacritty's default hint regex (Apache-2.0). Prefixes are `scheme://` for authority schemes
  (`http`, `https`, `ftp`, `git`, `ssh`, ...) and `scheme:` otherwise; trailing sentence
  punctuation and unbalanced `)` / `]` are trimmed (linear: bracket counts are taken once).
  A candidate longer than 2083 bytes is skipped before trimming (a bound on its cell count
  first, so a 200 000-character run is never turned into a string); a candidate overlapping
  any OSC 8 cell is skipped. The compiled detector is cached per scheme
  set. Results carry viewport cell ranges (inclusive), the URI and a `LinkTarget` from
  `check_link` (scheme allowed, no whitespace/controls, 2083 bytes, `file:` only for an empty
  host, `localhost` or `LinkPolicy::local_hosts`; the core does not look up the host name, the
  app passes it). OSC 8 runs with an allowed scheme are listed first; detected text inside an
  OSC 8 run is skipped (D62).
- **Colour queries (FR-VT-5).** The core's `ColorRequest` callback is resolved at drain time
  with the effective colour: OSC override if set, else `TerminalConfig::palette`, which the app
  replaces with `Terminal::set_palette` (exact-mode colours). `Terminal::color(slot)` exposes
  the same value. OSC 104/110/111/112 are the core's `reset_color`.
- **Focus (FR-VT-4).** `Terminal::focus_changed(bool)` queues `CSI I` / `CSI O` as a reply only
  while mode 1004 is set (`InputModes::focus_reporting`).
- **Mouse (FR-VT-4).** `InputModes` already had everything the encoder needs: `mouse`
  (9/1000/1002/1003, last one set wins, 9 cleared by the others and vice versa), `mouse_encoding`
  (1005/1006/1016, 1016 cleared by 1005/1006), `alternate_scroll`, `alt_screen`; the cell size
  for 1016 is the app's. Nothing added.
- **Search (FR-SEA-1).** `set_search_query(SearchQuery { pattern, regex, case_sensitive })`:
  a literal is regex-escaped; the case mode is an inline `(?i)` / `(?-i)` that overrides the
  core's smart case (plain `set_search` keeps smart case). The focused match is stored as a
  `LineRange` of absolute line ids and converted back through the line tracker, so it survives
  new output; next/previous start one cell past the focused match and wrap around the buffer
  (`Term::search_next` with no line limit). `search_viewport_matches` returns viewport matches
  in line ids (widened to whole logical lines, at most 1000); `search_status` counts matches
  over screen and scrollback (at most 10 000, `capped` beyond) with the focused index, cached
  until the next output batch, resize, config change or history clear (D63). Snapshot search
  matches now also include matches that start above or end below the viewport.
- **SEC-8.** `sanitize_text(text, max_bytes)` removes C0/C1 controls and bidi override /
  isolate characters (U+202A..U+202E, U+2066..U+2069) and caps the UTF-8 length in bytes on a
  character boundary; title events are passed through it in the core (4096 bytes, the SEC-6
  title limit, same unit as the pre-parser). The app's own title cap
  stays its choice.
- **New public items.** Types `LinePoint`, `LineRange`, `SearchQuery`, `SearchStatus`,
  `HyperlinkInfo`, `DetectedLink`, `LinkSource`, `LinkPolicy`, `LinkTarget`; constants
  `SEARCH_COUNT_MAX`, `OSC52_MAX_BYTES_DEFAULT`; functions `check_link`, `sanitize_text`;
  fields `TerminalConfig::osc52_write`, `TerminalConfig::osc52_max_bytes`,
  `Snapshot::hyperlinks`; methods `Snapshot::hyperlink_of`, `Terminal::{set_search_query,
  search_next_range, search_focused, search_viewport_matches, search_status, hyperlink_info,
  detect_links, set_palette, color, focus_changed, deny_clipboard_load,
  pending_clipboard_loads}`. Behaviour change of an existing method: `search_next` no longer
  re-finds the focused match.

## M1 renderer and application decisions (`inkterm-render`, `inkterm-app`, 2026-11-16)

- **Render model.** `inkterm-render` has no `inkterm-term` types: `inkterm_render::grid`
  (`GridRow` of `GridCell` with colours, flags, zero-width characters and the line id;
  `GridCursor`) is filled by `inkterm-app/src/convert.rs` from the snapshot. Dim colour slots
  become faint, `LEADING_WIDE_CHAR_SPACER` and wide spacers draw only their background,
  alternate-screen line ids get bit 63 so seeds never collide with primary ids.
- **Damage.** `Renderer::row_mut(row)` marks one row; `content.rs` keeps per-row instance lists
  (washes, ink, knockouts) and rebuilds only marked rows, then concatenates all rows plus the
  cursor overlay into one instance buffer (one upload; at 200x60 about 0.8 MB). The cursor is
  an overlay rebuilt each prepared frame, so moving it never rebuilds a row. Layout, look or
  font changes mark every row.
- **Shaping and fallback.** `TextSystem::with_chain(bundled, configured, size, scale)` loads
  the system fonts once plus the bundled Courier Prime (compiled in with `include_bytes!`).
  A cell is shaped as one cluster; per family of the chain the result is accepted only if
  every glyph is from that family; otherwise cosmic-text's fallback is used. Shaping results
  are cached per (char | cluster, bold, italic, wide). Synthetic bold (embolden) when the face
  is not bold, synthetic italic (14 degree skew) for chain faces without italic. A scale change
  (`Renderer::set_font_size`) recomputes metrics without reloading fonts.
- **Rasterisation and atlas.** Key per SPEC 5.6: font id, glyph id, pixel size, subpixel
  bucket (4 in x), synthetic bold/italic, weight, plus the ink style (bleed). swash sources in
  order: colour outline, colour bitmap, outline, bitmap; `Content::Color` goes to the RGBA
  atlas (`Rgba8UnormSrgb`), masks to the `R8Unorm` atlas; both are `texture_2d_array`s of
  2048² pages, grown on demand to 4 layers (GPU copy of old layers) and then evicted per page
  (D29). Atlas layer travels in bits 16..24 of the instance flags; `FLAG_COLOR` makes pass A
  sample the colour atlas (density only, no ribbon or darkness). Procedural glyphs (box,
  blocks, braille, sextants, Powerline `E0B0..E0B3`) and patterned underlines (curly, dotted,
  dashed; one cell, tiling) are rasterised by `boxdraw.rs` into the mask atlas.
- **Clean path.** M1 renders `Look { plain: true, .. }` (D30) through the same pass A / pass B;
  the ink-state map is all "dark" and uploaded on resize only. `FrameParams::clean` gives the
  static pass B inputs.
- **Frame scheduling.** `Terminal::spawn` gets a wakeup closure that sends
  `UserEvent::Wakeup(PaneId)` through winit's `EventLoopProxy` (it is `Send + Sync` in 0.30.13). On a
  wakeup the app drains `take_events` of that pane and calls `request_redraw` on the window that
  holds it (refactor step 3); `RedrawRequested` copies the
  snapshot (`snapshot_into`), converts the damaged rows, and renders only if a row, the cursor,
  the layout or focus changed. `ControlFlow::Wait` otherwise (timers only for the measurement
  flags). Verified: 0 frames over 5 s at an idle prompt (docs/PERF.md).
- **Surface.** Metal-only instance, `Bgra8Unorm` (pass B encodes sRGB and dithers),
  `AutoVsync`, frame latency 2, `Opaque` alpha. `Device::on_uncaptured_error` logs wgpu
  validation errors instead of panicking. `Outdated`/`Lost` reconfigure and redraw;
  `Occluded`/`Timeout` skip the frame (or, with `--render-occluded`, render offscreen at 60 Hz,
  D35).
- **Layout.** `Geometry::fit` (desk margin 8 pt D9, padding 14 pt, remaining pixels centred).
  The initial window is sized for 80x24 from the primary monitor's scale before the window
  exists, so fonts load once. Every change of rows, columns or cell size calls
  `Terminal::resize` (rows, columns, pixel size: FR-PTY-3); `ScaleFactorChanged` re-rasterises
  at the new scale.
- **Keyboard.** `WindowAttributesExtMacOS::with_option_as_alt(OptionAsAlt::OnlyLeft)` matches
  `option_as_meta = "left"`; `keys::map_key` builds `inkterm_input::Key` from winit's logical
  key (Shift and composing Option, not Ctrl), `key_without_modifiers` as `base`, and the US/ANSI
  character of the physical `KeyCode` as `physical_base`; keypad keys by physical code when
  `location == Numpad`; dead keys are left to IME. Option sides come from winit's
  `lalt_state`/`ralt_state` (filled from `NX_DEVICE*ALTKEYMASK` on macOS). The protocol follows
  the snapshot modes (kitty flags, `modifyOtherKeys`). `set_ime_allowed(true)`;
  `Ime::Commit` is written as UTF-8; pre-edit drawing is M4. Cmd+Q quits (winit's default menu
  also has Quit); other Cmd shortcuts are ignored until M3/M4. A key press scrolls the viewport
  back to the bottom.
- **Mouse.** Wheel: line deltas count 3 lines per notch, pixel deltas `px / cell_h` lines,
  accumulated with sign reset; `wheel_action` routes to scrollback (`Scroll::Lines`), alternate
  screen arrows (`alt_screen_wheel_arrows`, one notch = 3 lines), or reports (`encode_mouse`,
  one wheel press per notch). Button presses, releases and motion (cell changes, every pixel in
  SGR-Pixels) are reported when a mouse mode is on; Shift suppresses reports (selection is M3).
- **Child exit (FR-PTY-4).** `TermEvent::ChildExit(Some(0))` closes the window with `auto`;
  other statuses and `Fault` hold with an overlay message until a key (D32).
- **Titles.** OSC 0/2 titles go to `Window::set_title` after removing control characters and
  capping at 256 characters (SEC-8); logged only at `trace` (SEC-10).
- **Logging.** Own subscriber (D36). Events of other crates are capped at `warn` unless `INKTERM_LOG=trace` (winit's debug lines contain whole queued window events, which can include typed text: SEC-10). Info-level lines carry only metadata: start, font chain,
  grid size, startup and first-frame milliseconds, child exit status, frame count at the end.
  Each frame is a `debug` line (`frame=N rows=<rebuilt> pass_a_us=...`), which is the frame
  counter used for the idle check.
- **Dependencies added to `inkterm-app`.** `winit`, `wgpu`, `tracing` (default features, which
  adds `tracing-attributes`, MIT, already a crates.io crate of the tracing project), `image`
  with `png` (already pinned). No new crates in `inkterm-render`. No `unsafe` in either crate.

## Spec deviations proposed

- **D1 - winit version and risks 11/13 (section 5.1, 4.9 FR-HK-3, 12 risk 11 and 13).**
  Verified: winit 0.30 installs its own app delegate and has no panel support; 0.31 (beta)
  installs no delegate and offers `with_panel` + `with_fullscreen_auxiliary`. Proposed change:
  table entry "winit 0.30.13 pinned; migrate to 0.31.x stable at the start of M4 if released
  by then"; risk 13 text "confirmed for 0.30 (event_loop.rs:240); removed by 0.31";
  FR-HK-3 add "with winit 0.31 the panel is a winit window (`with_panel(true)`)". If 0.31 is
  not stable by M4, the spec's current objc2 plans stand (both verified as feasible).
- **D2 - IME through winit is partial (FR-IN-3, risk 1).** `selectedRange`,
  `attributedSubstringForProposedRange`, `characterIndexForPoint` are stubs and replacement
  ranges are ignored in winit 0.30. Proposed change to risk 1: "winit's NSTextInputClient is a
  partial implementation (no reconversion/surrounding text); budget the own
  `NSTextInputClient` view in M4 as likely, not optional, if any T-IME case fails". No change
  to the MUST.
- **D3 - Font fallback (section 3.7).** cosmic-text does not use CoreText per-codepoint
  fallback; it uses `fontdb` plus static macOS name lists. Proposed change: "Fallback chain:
  configured family -> bundled font -> Menlo -> cosmic-text/fontdb fallback (static
  per-script lists including Apple Color Emoji); a CoreText `CTFontCreateForString` lookup
  through objc2 (`objc2-core-text`, already in the graph via arboard/muda) is added only if
  the CJK/emoji test cases miss glyphs".
- **D4 - Licence allow-list (section 5.1).** `notify` 8.2.2 is CC0-1.0 only and
  `unicode-ident` requires Unicode-3.0. Proposed change: add `CC0-1.0` and `Unicode-3.0` to
  the allowed licences for code (both permissive; Unicode-3.0 covers data tables), with this
  reason recorded in `deny.toml`.
- **D5 - Version cells in 5.1.** wgpu "30.x" -> 30.0.2 with the explicit feature set of
  fact 4; `toml` is 1.x (1.2.1); `notify` stays on 8.2.2 (9.0 is still RC); add the MSRV floor
  `rust-version = "1.90"` (superseded by D137: 1.91). Everything else in the table matches the
  verified latest versions.
- **D6 - Global hotkey (FR-HK-2).** Mark as verified: global-hotkey 0.10.0 uses Carbon
  `RegisterEventHotKey`; add "media keys are not accepted as `hotkey_window.key` because the
  crate registers them with a CGEventTap that needs the Accessibility permission".
- **D7 - Fonts (section 3.7, Q8).** Courier Prime licence and strict monospace are verified for
  all four styles; it lacks box drawing/blocks/Powerline, so procedural glyphs are required,
  not optional. Special Elite is proportional (confirmed) and single-style: propose dropping
  it from the candidate list. Cutive Mono is single-style with one off-width glyph (U+00B7):
  usable only with forced cell advance and synthetic bold. IBM Plex Mono and Monaspace Xenon
  are strictly monospace OFL families and remain valid candidates.

## Contrast table

Recomputed in M0 with the final colours by the model that also builds the ink-state map
(`crates/inkterm-render/src/model/`), printed by
`cargo test -p inkterm-render --test it t_contrast::contrast_table -- --nocapture`.
Scene: 100x30 window at 2x (Courier Prime 15 pt, cells 18 x 38 px), cursor at column 50,
row 15, defaults of SPEC 3.3. Luminances are computed per channel (`Y(albedo x lamp colour)`)
rather than as a product of luminances: paper `Y(#EADBD0 x lamp)` = 0.5160 (spec estimate
0.504), dark ink `Y(#1A1210 x lamp)` = 0.0051, emissive ink `Y` = 0.5029 (cream `#CDB9A6`
hue-shifted toward the default ink by half its OKLab a/b, see `model::look::emissive_for`).
The vignette distance `r` is normalised per axis by the window half size (corners at
`r = sqrt(2)`, `v = 0.45`), which is the reading that reproduces the spec's "far corner
v = 0.45".

| Place | `light * v` | `Yp` | Ink used | Contrast at density 1.0 | At Seasoned minimum 0.90 |
|---|---|---|---|---|---|
| Lamp origin (brightest point) | 1.160 | 0.599 | dark | 11.6:1 | 5.63:1 |
| Cursor cell (`d` = 0.16) | 1.092 | 0.564 | dark | 11.0:1 | 5.51:1 |
| Inside the fan at `d` = 0.5 | 0.729 | 0.376 | dark | 7.9:1 | 4.69:1 |
| Switch point, fresh decision | 0.229 | 0.118 | either | 3.3:1 | 2.68:1 |
| Worst case with hysteresis 1.10 (dark kept) | 0.214 | 0.110 | dark | 3.1:1 | 2.58:1 |
| Worst case with hysteresis 1.10 (emissive kept) | 0.245 | 0.127 | emissive | 3.1:1 | 2.92:1 |
| Ambient only (`d` = 2, `v` = 1) | 0.181 | 0.093 | emissive | 3.9:1 | 3.57:1 |
| Corner cell (0,0), `v` = 0.45 | 0.125 | 0.065 | emissive | 4.8:1 | 4.44:1 |

Other themes (dark ink, density 1.0 / Seasoned 0.90 / Fresh 0.94 / Worn 0.78):

| Scene | `Yp` | 1.0 | Seasoned | Fresh | Worn |
|---|---|---|---|---|---|
| Daylight, window centre | 0.798 | 14.9:1 | 6.23:1 | 8.13:1 | 3.67:1 |
| Daylight, corner cell (`v` = 0.85) | 0.678 | 13.0:1 | 5.92:1 | 7.57:1 | 3.57:1 |
| Plain mode, lamp theme (everywhere) | 0.727 | 13.7:1 | 6.03:1 | 7.76:1 | 3.61:1 |

### Default lamp after the owner's decision (D40, D52, D55 accepted, 2026-11-16)

`LampParams::default()` is now the soft lamp with candidate b's cone and `follow_ms` 60:
`half_angle` 56, `edge` 18, `band_height` 2.0, `soft` true, `follow_ms` 60 (constants
`DEFAULT_*` in `model/look.rs`); every other parameter as SPEC 3.3. For comparison:
`--lamp-candidate spec` (76 / 12 / 0.9, Cmd+Option+Shift+9), `a` (Cmd+Option+Shift+1), `b` (Cmd+Option+Shift+2),
`default` (Cmd+Option+Shift+0), `--lamp-hard` (1.0 formula, Cmd+Option+Shift+S toggles),
`--lamp-follow-ms 120`, `--look-preset ref` (unchanged: keeps band 0.9, follow 120, hard).
The table above was recomputed with these defaults (same scene, cursor at column 50, row 15):
lamp origin, cursor cell, fan at `d = 0.5`, the switch points and ambient are **unchanged**
(all on the fan axis or decided by `light * v` alone); only the corner cell moved:

| Place | `light * v` | `Yp` | Ink used | Contrast at density 1.0 | At Seasoned minimum 0.90 |
|---|---|---|---|---|---|
| Lamp origin (brightest point) | 1.160 | 0.599 | dark | 11.6:1 | 5.63:1 |
| Cursor cell (`d` = 0.16) | 1.092 | 0.564 | dark | 11.0:1 | 5.51:1 |
| Inside the fan at `d` = 0.5 | 0.729 | 0.376 | dark | 7.9:1 | 4.69:1 |
| Switch point, fresh decision | 0.229 | 0.118 | either | 3.3:1 | 2.68:1 |
| Worst case with hysteresis 1.10 (dark kept) | 0.214 | 0.110 | dark | 3.1:1 | 2.58:1 |
| Worst case with hysteresis 1.10 (emissive kept) | 0.245 | 0.127 | emissive | 3.1:1 | 2.92:1 |
| Ambient only (`d` = 2, `v` = 1) | 0.181 | 0.093 | emissive | 3.9:1 | 3.57:1 |
| Far corner cell (0,0), `v` = 0.45 | 0.110 | 0.057 | emissive | 5.2:1 | 4.77:1 |

Fan edge per row (`t_contrast::diagnostic_fan_edge_crossings`, snapped lamp, cell centres;
columns counted from the cursor column, the fan is symmetric): where `theta` passes
`half_angle` (middle of the 18 degree soft edge) and where a fresh ink decision turns
emissive. The band term is `exp(-(rows / 2.0)^2)`: **0.78 one row and 0.37 two rows away,
as SPEC 3.3 says** (confirmed).

| Row | band | fan edge at | dark -> emissive at |
|---|---|---|---|
| 5 above | 0.00 | 29 columns | 37 columns |
| 4 above | 0.02 | 26 columns | 36 columns |
| 3 above | 0.11 | 22 columns | 37 columns |
| 2 above | 0.37 | 19 columns | 43 columns |
| 1 above | 0.78 | 16 columns | not within 49 (whole row dark) |
| 1 below | 0.78 | 10 columns | not within 49 (whole row dark) |
| 2 below | 0.37 | 7 columns | 44 columns |
| 3 below | 0.11 | 4 columns | 34 columns |
| 4 below | 0.02 | 0 (below the lamp's fan) | 19 columns |
| 5 below | 0.00 | 0 | 17 columns |

The ink switch sits 8-24 columns beyond the fan edge above the cursor (radial reach, band and
the soft union keep the light above the switch point past the edge), so no cell within 20
columns of the cursor in the three rows above changes state while a line is typed
(`lamp_candidates_a_and_b`: 0 flips, eased lamp; `diagnostic_rows_above_while_typing`: 0).
T-CONTRAST with the new defaults: identical minima to the table below (spec preset row:
G1 7.96 / 3.29, after sweep 3.13; Seasoned G2 4.69 / 2.68, after sweep 2.59; Fresh 5.62 /
2.89, 2.78; Worn 3.14 / 2.19, 2.13), all gates pass; the rows "spec" below now mean these
defaults. Follow: tau 60 ms reaches 95% of a one-cell step after 0.29 s and settles (0.3 px)
after 0.39 s (D40).

T-GOLD goldens regenerated deliberately (`INKTERM_UPDATE_GOLDEN=1`); changed (lamp-lit
scenes, narrower soft fan): default, default_2x, style_fresh, style_worn, style_clean,
increase_contrast, colors_ink, colors_exact, boxdraw, wide_emoji, cursor_block,
cursor_underline, cursor_bar, cursor_unfocused, cursor_on_reverse. Unchanged: daylight,
plain, plain_daylight, ref_preset, reading_mode.

### Preset "ref" (tuned toward the reference, docs/DEVIATIONS.md D17)

coverage 0.22, brightness 1.5, ambient 0.05, half_angle 52, edge 7, tail 0.20, drop 2.5,
core_radius 3.0, lamp-theme vignette 0.80; other parameters as the spec.

| Place | `light * v` | `Yp` | Ink used | Contrast at density 1.0 | At Seasoned minimum 0.90 |
|---|---|---|---|---|---|
| Lamp origin (brightest point) | 1.550 | 0.800 | dark | 14.7:1 | 6.20:1 |
| Cursor cell (`d` = 0.18) | 1.443 | 0.745 | dark | 13.9:1 | 6.06:1 |
| Inside the fan at `d` = 0.5 | 0.928 | 0.479 | dark | 9.7:1 | 5.18:1 |
| Switch point, fresh decision | 0.229 | 0.118 | either | 3.3:1 | 2.68:1 |
| Worst case with hysteresis 1.10 (dark kept) | 0.214 | 0.110 | dark | 3.1:1 | 2.58:1 |
| Worst case with hysteresis 1.10 (emissive kept) | 0.245 | 0.127 | emissive | 3.1:1 | 2.92:1 |
| Ambient only (`d` = 2, `v` = 1) | 0.068 | 0.035 | emissive | 6.5:1 | 5.95:1 |
| Corner cell (0,0), `v` = 0.20 | 0.013 | 0.007 | emissive | 9.7:1 | 8.84:1 |

Daylight and plain mode are unaffected by the preset (same numbers as above).

### T-CONTRAST results

`crates/inkterm-render/tests/it/t_contrast.rs`, minimum per region over all 3000 cells. "After
sweep" is the final scene after the cursor sweep (SPEC 3.11), hysteresis history kept.

| Look | G1 fan / else (>= 7 / 3) | G2 fan / else (>= 4.5 / 2.5; Worn >= 3 / 2) | Result |
|---|---|---|---|
| spec, cursor at centre (1x and 2x) | 7.96 / 3.29 | Fresh 5.62 / 2.89, Seasoned 4.69 / 2.68, Worn 3.14 / 2.19 | pass |
| spec, after sweep | 7.96 / 3.13 | Fresh 5.62 / 2.78, Seasoned 4.69 / 2.59, Worn 3.14 / 2.13 | pass |
| ref, cursor at centre (1x and 2x) | 9.67 / 3.29 | Fresh 6.36 / 2.89, Seasoned 5.18 / 2.68, Worn 3.33 / 2.19 | pass |
| ref, after sweep | 9.67 / 3.13 | Fresh 6.36 / 2.80, Seasoned 5.18 / 2.60, Worn 3.33 / 2.14 | pass |
| daylight (all styles) and plain mode, both presets, both scenes | >= 13.04 everywhere (>= 7) | Seasoned 5.92, Worn 3.57 (>= 4.5 / 3) | pass |

Every gate holds with margin for the emissive switch and hysteresis (worst 3.13:1 against
3.0:1, 2.59:1 against 2.5:1), so neither a brighter emissive ink nor a smaller hysteresis
factor is needed. Non-gating diagnostic (ignored test): taking the minimum over every frame
of the sweep, i.e. with the cursor next to a window edge, the spec preset's fan cells drop to
G1 4.24:1 because of the vignette (docs/DEVIATIONS.md D8, owner option). The model-vs-render
check (`tests/it/model_vs_render.rs`) finds a worst relative paper error of 0.09% (gate 2%)
over all cells in four scenes.

## M0 build notes (wgpu 30.0.2 API facts met while building)

- `RequestAdapterOptions` has a new required field `apply_limit_buckets` (set `false`).
- `VertexState::buffers` is `&[Option<VertexBufferLayout>]`; `PipelineLayoutDescriptor` has
  `bind_group_layouts: &[Option<&BindGroupLayout>]` and `immediate_size` (no push-constant
  ranges); `RenderPipelineDescriptor` and `RenderPassDescriptor` have `multiview_mask`.
- `Surface::get_current_texture()` returns the enum `CurrentSurfaceTexture`
  (`Success`, `Suboptimal`, `Timeout`, `Occluded`, `Outdated`, `Lost`, ...), and presenting is
  `Queue::present(SurfaceTexture)`, not `SurfaceTexture::present()`.
- `InstanceDescriptor::new_without_display_handle()` replaces `Default`; `Device::poll` takes
  `PollType::wait_indefinitely()`.
- WGSL (naga 30): `meta` is a reserved word.
- Timestamp queries (`Features::TIMESTAMP_QUERY`) are available on the Apple M5, but
  beginning/end-of-pass samples of a full-screen pass come back out of order (end before
  begin) on this tile-based GPU, so pass B GPU time is measured as wall time of back-to-back
  frames instead (docs/PERF.md).
- Uncaptured wgpu validation errors panic by default; the M1 renderer installs an error
  handler (`Device::on_uncaptured_error`) that logs and drops the frame instead.

## Advisories (`just audit`, 2026-11-16, end of M0)

`cargo audit` (advisory-db with 1509 advisories, 271 crates in `Cargo.lock`): no
vulnerabilities; one warning. `cargo deny check advisories` reports the same item as an error,
so `just audit` currently fails:

| Advisory | Crate | Kind | Path | Assessment |
|---|---|---|---|---|
| RUSTSEC-2026-0192 (2026-06-28) | `ttf-parser` 0.25.1 | unmaintained (no fix available) | `fontdb` 0.23.0 <- `cosmic-text` 0.19.0 (pinned) | Font parsing of bundled and system fonts only (no font download, SEC-7). No safe upgrade exists in the pinned graph. Proposal for the owner: accept with an `ignore` entry in `deny.toml` that names this advisory and the reason, and re-check when cosmic-text moves `fontdb` off `ttf-parser`. Not added without approval. |

## M2 skin decisions (`inkterm-render::skin`, `inkterm-app`, 2026-11-16)

- **One skin state for app, tests and prototype.** `inkterm_render::skin::Skin` holds the
  time-dependent part of SPEC 3 for one pane: lamp follower (critically damped spring,
  `follow_ms` as tau, D10/D40/D41), far-jump crossfade (150 ms, D245; the 40% rule only
  for the carry grab), reduced-motion crossfade (100 ms for every move), reading-mode ease (200 ms),
  window-blur dim (to 0.70 over 200 ms, a final multiplier apart from `light`), strike
  animations (D42), the flicker clock and the ink-state map. No GPU types; T-GOLD renders
  through it and its unit tests check the lamp path (monotone, continuous, no overshoot,
  settles), the ink map while typing, crossfades, dim and strikes.
- **Frame loop.** Each redraw advances the skin by the real interval since the previous
  frame (vsync / `ProMotion` paced through `request_redraw`), never per PTY event; the first
  frame after an idle period uses `dt = 0` so idle time never becomes one long step. While
  `Skin::animating()` is true the next frame is requested; when it turns false (lamp within
  0.3 px of its target) no further frame is rendered. A frame whose content did not change
  re-runs pass B only (pass A targets are reused). Flicker: evaluated at most every 1/30 s,
  only while the window is key and not occluded; a flicker-only frame is drawn when the
  brightness moved by >= 0.4% (D44). A hidden cursor schedules one wakeup at +500 ms for
  reading mode; a blinking cursor schedules its phase changes (none while steady, D57).
- **Ink-state map.** Recomputed only when the light (eased pose, crossfade or reading mix),
  layout, look or the viewport's line ids changed; uploaded only when a byte changed. States
  follow their line on scroll (D43). Threshold form of the hysteresis decision and fast paths
  of the lamp field keep it at about 0.2 ms for 8 600 cells on the build machine.
- **Shader fix.** The fan angle in `pass_b.wgsl` is `acos(-w.y / |w|)`, not `atan2(|w.x|,
  -w.y)`: Metal returned a negative angle for `w.y = -0.0`, which opened the fan along the
  whole pixel row through the lamp origin (a bright line across the window at 1x). Regression
  test `model_vs_render::lamp_origin_row_matches_model` (fails with the old line).
- **Cursor.** DECSCUSR 1..6 are honoured as requested (block, underline, bar; blinking ones
  blink, steady ones do not, D57); DECSCUSR 0 / RIS select the skin: `guide` (type-guide with housing and the
  two amber dots drawn in pass B, D16) or `classic` (block). Unfocused: hollow outline (D31).
  The renderer tells the cases apart by `Snapshot::cursor_style_requested` (D39).
- **Accessibility (SPEC 3.11).** `src/a11y.rs` (the only `unsafe` in the workspace) reads
  `NSWorkspace.accessibilityDisplayShouldReduceMotion` / `...ShouldIncreaseContrast` at start
  and registers a block observer for
  `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification` on the workspace notification
  centre (queue `nil`: the block runs on the posting thread and only sends a winit user
  event). Crates: `objc2` 0.6.5, `objc2-foundation` / `objc2-app-kit` 0.3.2 (now with
  `default-features = false` in the workspace and per-crate features), `block2` 0.6.2 (all
  already in the lock file). Increase contrast: style Clean, vignette 0,
  `ambient = max(ambient, 0.40)`; reduce motion: D48.
- **Look switches until the M4 config.** CLI `--look-preset spec|ref` (default from
  `INKTERM_LOOK_PRESET`, else `spec`; D17 still pending), `--theme`, `--follow-system`
  (winit `ThemeChanged`), `--plain`, `--ink-style`, `--colors ink|exact`, `--cursor-skin`,
  `--lamp on|off`, `--lamp-follow-ms`, `--no-flicker`, `--reduce-motion`,
  `--increase-contrast`, `--focus on|off` (D49). Shortcuts Cmd+L (lamp), Cmd+Shift+L
  (theme), Cmd+Shift+P (plain mode; the underlying settings are kept and restored); every
  Cmd key stays in the app and never reaches the PTY.
- **Geometry-critical glyphs** (`boxdraw::is_geometry_critical`): the procedural ranges plus
  Powerline `U+E0A0..E0B3` drawn from fonts are exempt from offset, rotation and bleed
  (rasterised without bleed), density at 30%.
- **Look proposals plumbing (pending owner, D52-D54).** `LampParams::set(name, value)`
  (clamped, all numeric `[lamp]` keys) behind `--lamp-set NAME=VALUE` / `--lamp-half-angle`;
  `LampCandidate` (spec / a / b) applied over the preset before `--lamp-set`, switchable live
  with Cmd+Shift+1/2/0; `Look::emissive_y` with `model::look::emissive_for_y` and its WGSL
  twin (`u.glow.x`); `--vignette`; `text::FontWeight` with in-family CSS weight matching and
  outline emboldening (`RasterKey::embolden_64`), `Renderer::set_font_weight`, `--font-weight`,
  `--font-embolden`, `--font-file`. `just shots-m2-proposals` renders the comparison images.
- **Lamp target.** `skin::LampTarget` (`Cell` or `Point` in window px) is what the lamp
  follows; the app feeds the cursor cell. The carried lamp (mouse) is M3 with the owner's
  rules and will feed `LampTarget::Point` through the same follow / crossfade / ink-map path.
- **M2 review fixes.** Soft lamp variant (D55, flag), candidates with wider fan edges,
  ink-state map on the `ink-map` thread with one frame of latency (D56; the event loop is
  woken by `UserEvent::MapReady`, at most one job per rendered frame so the thread never
  spins the loop), `LampField::light_grid` (per-column `exp` and per-row terms, precomputed
  fan cosines), `fxhash::FxHashMap` for the atlas and shaping caches (keys chosen by the
  renderer; `SipHash` was 10% of a full-damage frame), lamp settle at 0.3 px / 3 px/s, synthetic
  medium emboldening 0.25 pt per 100 weight units.

## Cursor blink (D57, 2026-11-16)

Upstream read (MIT / Apache, nothing vendored; sources in the session scratchpad):

- **Ghostty** `src/renderer/Thread.zig`: `CURSOR_BLINK_INTERVAL = 600` ms timer toggling
  `cursor_blink_visible`; on focus loss the timer is cancelled (`renderer/cursor.zig` then
  draws `block_hollow`, steady), on focus gain the cursor is shown at once and the timer
  restarts; `reset_cursor_blink` (sent by `termio/Termio.zig` on PTY output, throttled to one
  per 500 ms, and on typing) shows the cursor and restarts the interval. Blinks forever.
  `config/Config.zig` `cursor-style-blink: ?bool = null`: null = blink by default and honour
  mode 12; `terminal/Terminal.zig` `setCursorStyle(.default)` = configured blink, `orelse true`.
- **Alacritty** `alacritty/src/config/cursor.rs`: `blink_interval` 750 ms, `blink_timeout` 5 s
  (stop blinking after idle to save power; 0 = never); `event.rs` restarts the blink and its
  timeout on key input and on PTY output that moved the cursor. `alacritty_terminal` 0.26:
  DECSCUSR sets `cursor_style` (`None` for 0); mode 12 sets / clears `style.blinking` on a
  copy of the default style (`term/mod.rs` `set_private_mode`), which is why the wrapper
  tracks the request itself.
- **WezTerm** `config/src/config.rs`: `cursor_blink_rate` 800 ms with
  `cursor_blink_ease_in/out` (eased fade, needs frames during each fade).

Choice: Ghostty's 600 ms half period (equal to SPEC 3.8's 1.2 s) and its show-on-activity
reset, hard on/off like Ghostty, iTerm2 and Terminal.app (two frames per period, crisp, nothing
to switch off under Reduce Motion; WezTerm's ease would cost about 15 extra frames per period),
no idle timeout by default (blinks forever while focused, as Terminal.app and Ghostty;
Alacritty's `blink_timeout` is available as `--cursor-blink-timeout`), steady when unfocused,
occluded (SPEC 3.11) or under Reduce motion (SPEC 3.8). The phase is
a pure function of the time since the last activity (`inkterm-render::model::blink`), so tests
use a frozen clock. Activity: a key press that produces bytes, an IME commit, and a cursor
position change in the snapshot (echo and programs moving the cursor). A blink frame only
changes the cursor overlay (`Content::set_cursor`): no row is rebuilt; pass A is re-encoded
from cached instances and pass B runs as usual.

## Interaction pulled forward (D58, 2026-11-16)

Upstream approaches followed (docs/PARITY.md fix-now list): paste from Alacritty `paste()`
(LF/CRLF -> CR) and Ghostty `input/paste.zig` (xterm C0/C1 strip list in bracketed mode);
dropped paths backslash-escaped like Ghostty / Terminal.app; Cmd+Home/End/PageUp/PageDown,
Cmd+Left/Right/Backspace (`^A`/`^E`/`^U`) and Option+Left/Right (`ESC b`/`ESC f`, legacy
protocol only) from Ghostty's macOS default keybinds; Cmd+K = ED 3 through the wrapper
(`Engine::clear_history`, keeps line identity) + `^L` (Alacritty); `NSBeep` (WezTerm
`SystemBeep`) and `request_user_attention(Informational)` (Ghostty `attention`);
`ApplePressAndHoldEnabled = NO` via `registerDefaults` (Ghostty `AppDelegate.swift`, the one
new `unsafe` call, in `src/macos.rs`); I-beam / arrow pointer and hide-while-typing (Alacritty
`cursor_state`, WezTerm `hide_mouse_cursor_when_typing`); `set_ime_cursor_area` at the cursor
cell (Alacritty). Selection uses the existing `alacritty_terminal` selection through
`Terminal::{start,update,clear}_selection` (semantic escape chars = SPEC 7 `word_separators`,
`types::WORD_SEPARATORS`); text from `selection_to_string` (wrapped lines joined, trailing
blanks trimmed). The highlighter is drawn with the cursor overlay (`Content::set_selection`):
one wash rect per selected row span, `#E8B45A` with alpha 0.38 / 0.55 so pass B's wash
strength 0.55 gives the 38% mix of SPEC 3.9 and the ink is untouched; a selection change
rebuilds no row. Prompt jump: `Engine::jump_to_prompt` scrolls the nearest OSC 133 `A` mark
above / below the viewport top to the top row (primary screen). New dependency edge:
`arboard` 3.7.0 (already pinned in the workspace and the lockfile) for the clipboard.

## Bottom lamp model (SPEC 3.3.2 / 3.3.3, default since the 1.1 update, 2026-11-16)

Since D71 (2026-11-17) the bottom field is the physical cone of SPEC 3.3.2 (56 / 8, no band /
reach / ellipse, vignette 0.77 r); the text below is the 1.1 history. D71 uniforms
(`crates/inkterm-render/src/gpu.rs`, `shaders/pass_b.wgsl` `lamp_f_bottom`): `strike_n.y` /
`strike_n.z` carry sin / cos of the tilt (beam axis), `lamp2.zw` the cone's cos bounds
(`cos_lo` / `cos_hi`, acos only inside the penumbra), `lamp1.z` = `h` for the bottom model.

- **Model switch.** `LampParams::model` (`LampModel::Bottom` default, `Fan` = the M2 soft fan
  56 / 18 / 2.0), `[lamp.bottom]` = `BottomParams` (76 / 12 / 0.9, `gates` mock / midway /
  strict, from which the floor is derived; see "Default without a floor" below). Flags until
  M4: `--lamp-model bottom|fan`, `--lamp-gates mock|midway|strict`, `--lamp-floor F` (debug
  override), `--desk-margin PT`. The "ref" preset
  stays a fan look. Both models share `LampField` (radial term, soft union, blended reach);
  the bottom model always uses the soft variant, its own cone values, `v` over `0.85 r`, the
  soft floor `L_s = (L^4 + floor^4)^(1/4)` on sheets (`LampField::floored`, used by
  `light_v`, the ink-state map and T-CONTRAST, unflickered there; the shader floors the
  rendered, flickered `L`) and the dim-paper tint on paper only (`InkLuma::tint` adds its
  luminance change to `yp`, so contrast, ink map and model-vs-render include it).
- **Pose.** `LampPose::for_cursor` puts the bottom origin at `(clamp(cell centre x), sheet
  bottom - pad_b / 2)`; the follower eases `(x, band_y)` and the fixture `y` stays fixed
  (`Skin::follow_point`); `LampPose::reading_for` = fixture at the sheet's centre x; carry hook
  `LampTarget::Point` -> `LampPose::carried` (fixture 1.5 cell heights below the pointer, band
  off; the follower switches to 2D while carried and back on release, eased both ways).
- **Floor ("gates"), computed:** `gates_floor(paper, lamp_colour)` = `1.03 * max(L_G1, L_G2)`
  with the final colours: **0.6850** (lamp theme, warmth 0.55; spec estimate 0.70).
- **T-CONTRAST bottom gates** (`t_contrast::bottom_gates_everywhere`, 100x30 at 2x; scenes:
  cursor centre and the four corner cells, reading mode, fixture carried over a 7x5 grid of the
  window; zero emissive cells asserted in every scene):

  | Look | min G1 (cell, scene) | min G2 (cell, scene) | gate G1 / G2 |
  |---|---|---|---|
  | lamp Fresh | 7.60 ((0,29), carried to the top-left corner) | 5.44 (same) | 7 / 4.5 |
  | lamp Seasoned | 7.60 (same) | 4.58 (same) | 7 / 4.5 |
  | lamp Worn | 7.60 (same) | 3.10 ((0,29), carried to the bottom-left corner) | 7 / 3.0 |
  | lamp Clean | 7.60 (same) | 7.60 (same) | 7 / 4.5 |
  | lamp plain | 13.66 | 13.66 | 7 / 4.5 |
  | daylight (lamp off by default) Fresh / Seasoned / Worn / Clean / plain | 13.04 / 13.04 / 13.04 / 13.04 / 14.90 | 7.57 / 5.92 / 3.57 / 13.04 / 14.90 | 7 / 4.5 (Worn 3.0) |

  With the floor off (the mock's formula) the darkest dark-ink cell is 1.82:1 (cursor bottom
  left), so the floor is what makes the bottom model pass. A 2x2 split does not exist before M4;
  unfocused sheets get the same field and floor. Model-vs-render: four bottom scenes added
  (default, cursor top-left, floor off, daylight), worst error over all ten scenes 0.09%.
- **Fixture** in pass B after lighting, before the final dim: pill `2 fs x 0.667 fs`, flat
  `#1B1411`; dots `r = 0.113 fs` at `+-0.333 fs`, emissive `#F2A33A`; the dots' glow is the CSS
  box-shadow of a blurred disc (Gaussian sigma = blur radius / 2 = `0.2 fs`, peak `0.9 * (1 -
  exp(-r^2 / 2 sigma^2))`), multiplied by `flicker(t)` and clipped to the bottom padding. A
  first version with a flat 90% glow painted the whole pill amber; the blurred-disc form
  matches the mock (small dots, faint halo).
- **Cursor.** `CursorStyle::IBeam` (`boxdraw::ibeam_cursor`: stem `0.12 fs`, serifs `0.533 fs`
  x `0.107 fs`, `0.133 fs` from the cell edges), no dots; the app maps the default type-guide
  to it with the bottom model (the fan keeps the guide and its dots).
- **Layout** (`Geometry::fit_with`, `LayoutOpts`): `window.desk_margin` default 0 (paper edge
  to edge; corner radius and the darker 1 px edge only with a margin > 0), the title-bar strip
  `TITLEBAR_PT` 28 pt at the top is paper with no cells, bottom padding
  `max(window.padding, (0.667 + 2 * 0.133) fs)` while the fixture is shown. Desk spill
  (`0.045 L paper lamp_colour`) and the contact shadow (`1 - 0.55 exp(-dist / 7 pt)`) are drawn
  only where desk is visible (margin > 0; goldens `bottom_desk_margin`, `fan_desk_margin`).
- **Title bar.** winit macOS `with_titlebar_transparent(true)` + `with_fullsize_content_view
  (true)`: the content (paper) runs under the bar, the traffic lights stay native. The native
  title text colour cannot be set through winit; the window is given the light appearance
  (`with_theme(Some(Theme::Light))`), which makes AppKit draw the title in its dark label
  colour, readable on the paper tone. Not done with `--follow-system` (the system appearance
  is needed there; in Dark the title is then light text on paper). Drawing the title in ink
  ourselves (title hidden) is the fallback if the owner wants the exact ink tone.
- **Comparison** `docs/reference/compare-bottom-mock9.png` (`tests/tools/bottom/compare.sh`,
  script `mock9.sh` prints the mock's session at 15 pt): mock | default (gates floor) | floor
  off. Finding: the shape matches (pool around the fixture, falloff to the top corners, no
  horizon), but **the app's lit paper is more orange than the mock**: peak pixel `#F6BC98`
  against the mock's `#F0CCBD` (blue / red 0.62 against 0.79). SPEC 3.3.2 says the mock's lit
  paper equals paper `#EADBD0` x `lamp_colour` at `warmth` 0.55; with the current lamp colour
  interpolation that product is warmer. Not retuned here (a `warmth` / lamp colour change
  moves every theme and the contrast tables): open for the owner.

## Mock match (owner approved the design mock's look, 2026-11-16)

Sampled with `magick` (max channel over an 11x11 box at sheet fractions; mock paper rect
24,62-1308,1052 of `design-mock-9.webp`, app sheet below the 28 pt title strip; same session
printed by `tests/tools/bottom/mock9.sh`, 15 pt, 2x). dE76 in CIELAB (D65):

| Sample (x, y of sheet) | Mock | App default (gates floor) | dE | App floor off | dE |
|---|---|---|---|---|---|
| pool (0.45, 0.90) | `#F1CDBE` | `#E9C7B8` | 2.4 | `#E9C6B7` | 2.6 |
| mid (0.45, 0.55) | `#CDAB9B` | `#CDAD9C` | 1.1 | `#CBAB9A` | 1.0 |
| upper left (0.08, 0.08) | `#6D594D` | `#B99A89` | 26.8 | `#D0B7A2` | 36.7 (fan side: cursor column differs) |
| upper right (0.92, 0.08) | `#6A5548` | `#BA9B8A` | 28.6 | `#645143` | 2.2 |
| mid right (0.92, 0.55) | `#A38677` | `#BC9D8C` | 8.9 | `#9D8170` | 2.4 |
| low left (0.06, 0.92) | `#665244` | `#BB9C8B` | 30.4 | `#635043` | 1.2 |
| low right (0.94, 0.92) | `#5B493D` | `#BC9D8B` | 34.8 | `#564539` | 1.9 |

Before the retune the pool was `#F6BC98` (orange; dE about 12). The floor-off variant now
reproduces the mock within dE 2.6 wherever the cursor column matches; the default matches the
pool and the mid-sheet and stops at L* 66 in the dark regions. That stop is the contrast gate,
not a tuning choice: dark ink `#1A1210` at 7:1 (G1) and 4.5:1 at density 0.90 (G2) needs paper
luminance >= 0.35 (L* about 65); the mock's corners are L* 33-39 (about 2.5:1, SPEC 3.3.2).
The closest the default can get is the floor itself; "midway" therefore means: the pool and the
falloff above it as in the mock, the corners at the gate minimum. The sharper floor (p = 8)
keeps the falloff shape down to the floor instead of lifting it 19% (p = 4); the computed floor
is now **0.6002** (gates, new lamp colour). T-CONTRAST bottom gates: lamp Fresh G1 7.59 /
G2 5.44, Seasoned 4.57, Worn 3.10, Clean 7.59 (minimum at the corner cell (0,0)), zero
emissive cells; all other suites green; all goldens regenerated.

Changed defaults (keys for the spec):

- `[lamp.bottom] colour = "#F9E3DD"` (new key; the bottom model's lamp colour instead of the
  `warmth` interpolation; `#EADBD0` paper under it at the pool gives the mock's `#F1CDBE`).
  `warmth` 0.55 stays for the fan model.
- Light floor soft maximum `(L^8 + floor^8)^(1/8)` (3.3.2 had exponent 4; `2^(1/8)` = 1.09 x
  floor at `L = floor` instead of 1.19).
- `font.weight = "medium"` (3.7; Courier Prime Medium is synthesised by outline emboldening,
  D54); bold stays the Bold face (700).
- `ink.style = "fresh"` (3.5; crisp: density 0.94..1.00, bleed 0.35). The floor formula keeps
  Seasoned 0.90 as in 3.3.2.
- `colors` ink palette (3.6): 1 red `#8A2216`, 2 green `#2E4A20`, 3 yellow `#6A4A12` (from the
  mock; were `#8E2B22`, `#3E5B2C`, `#8A6A1E`).
- 3.6 foreground tone mapping chroma x 0.90 (was 0.75); the 0.30 OKLab L contrast guard is
  unchanged.
- Fixture, I-beam and the dim-paper tint unchanged.

Images: `docs/reference/compare-bottom-mock9.png` (mock | default | floor off),
`docs/reference/compare-bottom-mock9-closeup.png` (top-left and bottom-centre, mock left, at the
same scale), `docs/m2/bottom-default.png`, `docs/m2/bottom-floor-off.png`,
`docs/m2/bottom-fan-model.png`.

Blink frames and pass A (SPEC 3.8 "no pass A"): kept as is. The cursor is an instance of pass
A's ink layer (the atlas glyph, the paper-coloured glyph under a block cursor, knockouts on
reversed cells); drawing it in pass B instead needs the atlas and the cell's glyph in pass B,
which is not cheap. A blink frame rebuilds no row and does no lamp or map work; it re-encodes
pass A from cached instances (D59 (5)).


### Midway variant (`--lamp-gates midway`, 2026-11-16)

`BottomGates::Midway`: the floor from G1 4.5:1 / G2 3.0:1 at the Seasoned minimum density
(`gates_floor_for`, `MIDWAY_GATES`), measured **0.3206** (estimate 0.321). T-CONTRAST
`bottom_midway_gates` (cursor centre, four corners, reading mode; zero emissive cells): G1 4.64,
G2 Fresh 3.81 / Seasoned 3.40 / Worn 2.58 / Clean 4.64. Sampled against the mock: pool
`#E9C6B7` (dE 2.6), mid `#CBAB9A` (1.0), mid right `#9E8372` (1.9), corners `#8D7463` to
`#8F7665` (L* 51-52 against the mock's 33-39; dE 11.7-19.3; sampled before the vignette
change below). Variants (now): `mock` (default), `midway`, `strict`; images listed under
"Default without a floor".
`Look::default()` now uses ink style Fresh like the CLI.

### Default is the strict gate (readability pass, 2026-12-09)

The schema default of `lamp.bottom.gates` is `strict` (G1 7:1 / G2 4.5:1), the same value
`LampBottom::default()` uses: the two had drifted apart, so the settings audit saw no effect when
it set `strict`. `"mock"` (the Q17 exact-mock corners, below) stays selectable.

### Default without a floor (owner decision Q17, 2026-11-16)

The bottom model's default is now `lamp.bottom.gates = "mock"` (no floor: corners as dark as
the design mock); `--lamp-gates midway|strict` select the gate floors (`off` is a hidden alias
of `mock`; `--lamp-floor F` overrides the derived floor for debugging). Dark ink everywhere: the bottom model never uses emissive
shadow ink (`EffectiveLook::glow` is false for it), so no cell changes ink state while typing
or moving (`bottom_relaxed_gates` runs the typing check). Legibility in the dark corners without
lightening the paper: `ink.darkness = 1.2` by default (ink alpha x 1.2, capped at full
density: full-density strokes and darker anti-aliased edges), ink style Fresh (bleed 0.35),
medium weight. Bleed is baked per style into the atlas, so it cannot drop with the light
without a second glyph set; not done.

Relaxed gates of this default (`GateSet::Relaxed`, `RELAXED_GATES`), measured by
`t_contrast::bottom_relaxed_gates` (100x30 at 2x; cursor at the centre and the four corner
cells, reading mode; G2 at the style minimum x darkness, capped at 1.0):

| Style | G1 worst (density 1.0) | G2 worst (style minimum) | Where | Asserted floor (G1 / G2) |
|---|---|---|---|---|
| Fresh | 1.97:1 | 1.97:1 | cell (99,29), fixture at the far left (cursor (0,0)) | 1.90 / 1.90 |
| Seasoned | 1.97:1 | 1.97:1 | same | 1.90 / 1.90 |
| Worn | 1.97:1 | 1.86:1 | same | 1.90 / 1.80 |
| Clean | 1.97:1 | 1.97:1 | same | 1.90 / 1.90 |

(Measured with the bottom vignette factor 0.77 below; with 0.85 it was 1.86 / Worn 1.76.)
Strict and midway keep their gates (`bottom_gates_everywhere`, `bottom_midway_gates`).

**Aligned re-sampling and vignette.** The earlier dE figures used the max channel of a box and
the app sheet without the title strip, which a review could not reproduce (it found dE about 11
upper left, 13.6 upper right). Re-sampled with `tests/tools/bottom/sample.py` (11x11 box, mean
of the brighter half of the pixels so glyph strokes are excluded; sheet-relative points; mock
paper rect 24,62-1308,1052; app sheet = the whole window, since the light field and the
vignette are relative to the window, title strip included) and `delta_e.py` (dE76): with the
SPEC factor `0.85 * r` the app's top was slightly darker than the mock (top dE 3.9, upper right
inner 4.7, L* 3-5 lower). The bottom vignette radius factor is now **0.77** (`BOTTOM_VIGNETTE_R`;
spec key: `v = 1 - vignette * smoothstep(0.55, 1.15, 0.77 * r)` for the bottom model). Result,
default (mock gates):

| Point (x, y of the sheet) | Mock | App | dE76 |
|---|---|---|---|
| upper left (0.03, 0.04) | `#5D4C40` | `#5C4B3E` | 0.8 |
| upper left inner (0.10, 0.10) | `#715C4E` | `#6F5A4C` | 0.8 |
| top centre (0.50, 0.04) | `#836B5C` | `#7E6757` | 1.9 |
| upper right (0.97, 0.04) | `#5C4A3E` | `#59473B` | 1.3 |
| upper right inner (0.90, 0.10) | `#6E5A4C` | `#6A5648` | 1.7 |
| mid left (0.03, 0.50) | `#9B7F72` | `#9F8473` | 2.8 |
| mid (0.45, 0.55) | `#CCAA9A` | `#C7A796` | 1.6 |
| mid right (0.97, 0.50) | `#947869` | `#8F7665` | 2.0 |
| low left (0.03, 0.96) | `#514137` | `#544438` | 1.7 |
| pool (0.45, 0.90) | `#F0CCBD` | `#EECBBC` | 0.6 |
| low right (0.97, 0.96) | `#4F3F32` | `#504035` | 1.4 |
Images: `docs/reference/compare-bottom-mock9.png` and `-closeup.png` (mock | default |
midway | strict), `docs/m2/bottom-default.png`, `docs/m2/bottom-strict.png`,
`docs/m2/bottom-midway.png`. Goldens: all regenerated (default changed); the
`bottom_floor_off` scene became `bottom_strict` (the default is now floor-off).
Defaults for the spec: `lamp.bottom.floor = 0`, `ink.darkness = 1.2`, bottom model without
emissive ink (`ink.glow_in_shadow` has no effect with `lamp.model = "bottom"`).

## M3-C app wiring (2026-11-16, uncommitted)

- **Lamp carry** (`inkterm-app/src/carry.rs`, pure state machine): Option (either key) +
  mouse-down on the lit area (cells whose ink state is dark; the whole sheet with the bottom
  model), mouse-up within 4 pt grabs; past 4 pt it becomes a rectangular (block) selection
  from the press point; with a mouse mode only Shift+Option grabs and plain Option+click is
  reported; Ctrl / Cmd never carry; plain mode / lamp off disable it. While held: no mouse
  event is forwarded, local gestures as without a mouse mode, the wheel scrolls scrollback only,
  reading-mode triggers are suspended, closed-hand pointer (open hand over the lit area while
  the carry modifiers are held). Release: a key delivered to the PTY (delivered), Esc
  (consumed), paste, Cmd+L / Cmd+Shift+L / Cmd+Shift+P / Cmd+V / Cmd+F / lamp-model switch;
  ends on focus loss, occlusion, lamp off or plain mode. Skin transitions
  (`skin::Transition`): the grab follows the 40% crossfade rule, pointer motion never
  crossfades, the return is always a sweep (reduced motion: 100 ms crossfade for grab and
  return, the lamp sits at the pointer). Bottom model: the fixture detaches 1.5 cell heights
  below the pointer (glow no longer clipped to the bottom padding); fan model: the source moves.
  Not done: Ctrl-click context menu while held (no context menu before M4); config keys
  `lamp.carry` / `carry_modifier` (no config before M4; carry is on).
- **Mouse reporting:** modes 9 / 1000 / 1002 / 1003 with 1005 / 1006 / 1016 through
  `inkterm_input::encode_mouse` (unchanged M2 path) with the carry gate in front; Shift forces
  local selection, Shift+Option drag is a local rectangle; the wheel is reported in a mouse
  mode. Not verified against vim / tmux in a real window: injecting mouse or key events needs
  the Accessibility permission, which this session does not have.
- **Paste confirmation (SEC-3):** `paste::plan` sends single-line text and bracketed text
  without controls directly and asks first (app-modal `NSAlert`, first 24 lines / 2000
  characters, control characters as control pictures, line ends as `⏎`) for unbracketed text
  with a line break or any text with C0 / C1 controls other than TAB / LF / CR; the interim
  refusal is gone. Applies to Cmd+V and drag-and-drop; services and middle-click paste do not
  exist yet. Confirmed unbracketed text is sent with LF -> CR and its controls as they are.
- **Rectangular selection:** Option+drag past 4 pt (`SelectionKind::Block`), highlighted per
  row, copied by Cmd+C / copy-on-select (core `selection_to_string`).
- **Term APIs wired:** focus events through `Terminal::focus_changed`; OSC 52 store to the
  clipboard, OSC 52 read asks (`NSAlert` naming the pane's program and window; "Don't Allow"
  is the default) then `answer_clipboard_load` / `deny_clipboard_load`; colour queries answer
  with the exact-mode colours (`set_palette`: xterm 16, ink foreground and cursor, theme paper
  background), re-synced on look changes; titles via `sanitize_text` (1024-byte cap, bidi
  controls removed).
- **Search** (Cmd+F, interim UI): the bar is drawn in reverse video on the top row (query,
  `n/total` counter with `+` when capped at 10 000, `[.*]` regex Cmd+Option+R, `[Aa]` case
  Cmd+Option+C) until the M4 overlay layer draws the 3.9 pill; typing edits the query (IME
  commits too), Enter / Cmd+G = older match, Shift+Enter / Cmd+Shift+G = newer, Esc closes and
  restores the viewport; all viewport matches #E8B45A at 30%, the focused one at 55% (the wash
  strength caps 60%) with a 1 px ink outline; reading-mode light while open; Cmd+F ends a carry.
- **Links:** Cmd-hover runs `detect_links` (OSC 8 and detected URLs, scheme filter, this
  machine's host name in `local_hosts`), underlines the link and shows its target on the last
  row; Cmd-click opens it with `/usr/bin/open -- URL`, `file://` targets with
  `open -R -- PATH` (revealed, never executed).

## Layout (M4, `inkterm-app/src/layout/`, 2026-11-17, uncommitted)

Pure module (points, device pixels, pane ids; no winit / wgpu / AppKit types), tested by
T-LAYOUT. Not yet wired into `app.rs`.

- **Split tree** (`tree.rs`): n-ary; a split holds an axis (`X` side by side, `Y` stacked),
  children and ratios (finite, positive, sum 1). Same-axis nesting is flattened, so repeated
  split right gives one split and equalise gives equal shares per split. Splitting inside a
  same-axis split inserts a sibling that shares the target's ratio; otherwise the pane becomes
  a 50% two-pane split. Closing gives the space to the previous sibling (the next one when the
  pane was first); a one-child split collapses and flattens into its grandparent.
- **Rectangles** (`tab.rs`, `Viewport` -> `Computed`): all geometry is integer device pixels:
  content, `desk_margin`, title-bar inset, tab bar (30 pt, shown per `TabBarMode`: auto = more
  than one tab) and the 6 pt divider are rounded once to pixels, children are cut at rounded
  cumulative ratios, so sheets and dividers tile the area with no gap or overlap at any scale.
  With `desk_margin` 0 and no tab bar the sheet starts at y 0 under the title strip and
  `grid_top_inset` tells the renderer where text may start (3.9); with a margin the strip is
  desk. `Edges` marks the sheet edges facing desk (radius and darker edge, 3.2). If a split is
  too small for its dividers they collapse to 0 px instead of leaving the area.
- **Minimum pane size:** `MIN_PANE_COLS` x `MIN_PANE_ROWS` = 10 x 3 cells plus 2 x padding
  (`min_pane_size`; not in SPEC, chosen so a prompt stays usable). `can_split` refuses a split
  that would put a new pane below it or shrink another pane below it; divider moves are
  clamped by the minimum extent of each side's whole subtree. Window shrinking is not clamped
  (sheets may fall below the minimum; the window glue should set a minimum window size).
- **Focus by direction:** candidates lie beyond the focused sheet's edge and overlap it across
  the axis; nearest edge wins, then the largest overlap, then the most recently focused (MRU
  kept per tab). Next/previous pane is tree order (left/top first), wrapping. Any focus change
  ends zoom; zoom lays out the focused pane over the whole area with no dividers.
- **Keyboard resize** (`RESIZE_STEP_PT` = 20 pt): in the deepest ancestor split on the arrow's
  axis, the divider on the arrow's side of the pane (else the other side) moves in the arrow
  direction. **Divider drag:** hit area 10 pt centred on the 6 pt bar; at T junctions the bar
  under the pointer wins, then the nearest centre line; the grab offset is kept while dragging.
- **Tabs** (`window.rs`): new tabs go to the end and are activated; closing the active tab
  activates its right neighbour, else the left; Cmd+1..8 / Cmd+9 = last; reorder keeps the
  active tab; rename strips control characters, caps 256 characters, blank clears; activity and
  bell flags are set only for background tabs and cleared on activation. `Workspace` owns the
  windows and one id counter for panes, tabs and windows, so moving a tab between windows (or
  out into a new one) keeps every id unique; an emptied window closes.
- **Session** (`session.rs`): `session.json` holds `version` 1, windows (frame, fullscreen,
  active tab), tabs (title override, focused pane index, zoom) and the split tree with ratios;
  each pane only `profile` and `cwd` (no scrollback, Q6; unknown keys are ignored on load and
  never written back). Restore allocates fresh ids and returns the panes to spawn; the caller
  checks the cwd still exists. Write: parent directory created / tightened to 0700, data to a
  `create_new` (O_EXCL, never follows a planted symlink) 0600 temp file in the same directory,
  `fsync`, `rename`, directory `fsync`. Load never panics: missing file is silent; unreadable,
  over 4 MiB, corrupt, other-version files, more than 256 panes or trees deeper than 32 are
  ignored with a `tracing` warning; bad ratios become equal shares, invalid frames and tabs are
  dropped. `Debounce` (1 s, caller-supplied `Instant`): the first change arms the deadline and
  later changes do not push it back, so steady output still saves once per second; `flush` on
  quit.
- **Float note:** serde_json (without its `float_roundtrip` feature) may parse a saved ratio
  1 ulp off, which can move a boundary that sat exactly on .5 px by 1 px after restore; the
  property test allows that 1 px.

## Config (`inkterm-config`, M4, 2026-11-17)

- **Crates.** `toml` 1.2.1 (default features; the crate uses only `toml::de::DeTable` from
  `parse`) and `notify` 8.2.2 (default feature `macos_fsevent`: FSEvents through
  `objc2-core-services` 0.3.2), both already pinned above; dev: `insta` 1.49.0. No serde derive:
  `DeTable::parse` (`toml-1.2.1+spec-1.1.0/src/de/parser/detable.rs:20`) keeps a byte span on
  every key and value (`serde_spanned::Spanned::span`), which gives line and column for every
  warning and error; `toml::de::Error::span` / `message` locate syntax errors. Integers come as
  `DeInteger::as_str` + `radix` (`i64::from_str_radix`), floats as decoded text parsed as
  `f32` (so `0.55` is exactly `0.55_f32`). `cargo deny check licenses bans sources`: ok
  (CC0-1.0 for `notify` is in `deny.toml`, D4).
- **Schema.** One static field table (`schema::FIELDS`: table, key, kind with range or enum
  names, comment, getter, setter) drives validation, profile overrides and the default file,
  so the three cannot drift; `default_config_toml()` is generated from it and a test parses
  it back to exactly `Config::default()`. Defaults equal the implemented ones
  (`inkterm-render::model::look`, `inkterm-app::cli`, `inkterm-term::types`). Numbers outside
  their range are clamped with a warning; a wrong type, invalid enum value, colour, chord or
  action rejects the whole file (FR-CFG-1); unknown keys warn. Diagnostics carry file, line,
  column and message (`Display`: `file:line:col: warning: message`).
- **Ranges not written in SPEC 7** (builder's choice, recorded in the generated file):
  `window.columns` 2..1000 and `rows` 1..500 (the CLI clamps), `window.padding` 0..100 pt,
  `paper.texture` 0..2 (renderer clamp), `font.size` 4..96 (app zoom range), `line_height`
  0.8..3, `letter_spacing` -2..10 pt, `cursor.blink_interval_ms` 100..5000,
  `blink_timeout_s` and `shell_integration.notify_after_s` 0..86400, `scroll.multiplier`
  1..100, `images.max_pixels` 1..268435456, `max_dimension` 1..65535, `memory_limit_mb`
  0..4096, `sixel_color_registers` 2..4096, `hotkey_window.height` 0.1..1,
  `clipboard.osc52_max_bytes` 0..786432 (D60: larger values act as 786 432). Lamp, ink and
  vignette ranges are SPEC 3.3 / 3.5 (same as `LampParams::clamp`).
- **Profiles.** `[profiles.NAME]` with `command`, `cwd`, `env` and the nested tables
  `[appearance] [lamp] [lamp.bottom] [paper] [background] [ink] [colors] [font] [cursor] [scrollback]`,
  validated with the same field table; other tables inside a profile warn and are ignored.
  `Config::resolve(name)`: base, then `[profiles.default]`, then the named profile (env merged
  per variable); `None` = `general.default_profile` (a missing one warns at load and falls
  back to `default`); an unknown `--profile` name is an error for the caller.
- **Keybindings.** Chords `cmd|ctrl|opt|shift + key` (aliases `command`, `super`, `control`,
  `option`, `alt`; key names `enter`, `page_up`, `f1`..`f20`, `grave`, `plus`, ...), canonical
  form `cmd+ctrl+opt+shift+key`; a character key needs a modifier. Actions are the rows of
  SPEC 6 (`keys::Action`, `list_actions()` for `--list-actions`); `"none"` removes a default.
  "Scroll page" is bound to Shift+PageUp / Shift+PageDown; the "plain PageUp when the
  application does not use it" rule of SPEC 6 is context, not a chord, and stays in the app.
- **Live reload.** `ConfigWatcher` watches the file's directory (non-recursive), not the
  file, so atomic saves (temp file + rename) are seen; while the directory is missing, the
  nearest existing ancestor is watched and the watch moves down as directories appear; a
  symlinked file also watches its target's directory. Every event schedules a read 200 ms
  after the last event (at most 1 s while events keep coming); the read compares bytes with
  the last delivered content, so identical saves and unrelated files deliver nothing, and a
  deleted file keeps the current config. The callback runs on the `config-watch` thread.
  `LiveConfig` keeps the last good config and the banner diagnostics.
- **Path.** `$XDG_CONFIG_HOME/inkterm/inkterm.toml` when the variable is absolute (the XDG
  spec ignores relative values), else `$HOME/.config/inkterm/inkterm.toml`;
  `create_default_file` opens with `create_new` and never overwrites.
- **SPEC 7 text vs implemented defaults** (the config follows the code): `clipboard.osc52_max_bytes`
  786432, not 1048576 (D60); `cursor.blink_interval_ms` 600 (half period, D57), not 1000;
  `lamp.enabled` absent = theme default (lamp on, daylight off), not a plain `true`;
  `paper.color` absent = theme default (written commented out); `font.embolden` is a regular
  key with default 0.0 (SPEC: commented PROPOSED); the soft lamp (D55, always on) and the
  bottom vignette factor 0.77 have no key; `lamp.bottom.gates` accepts only
  `mock|midway|strict` (the CLI's hidden alias `off` is not a config value).

## macOS glue (M4, `inkterm-app` `menu.rs` / `ipc.rs` / `apple_events.rs` / `secure_input.rs`, 2026-11-17, uncommitted)

New modules only; `app.rs` is not wired yet (each `mod` line in `main.rs` carries a
`dead_code` allow with that reason). New dependencies of `inkterm-app`: `muda` (workspace pin,
now `default-features = false`: the default `gtk3` feature pulled 40 Linux-only crates into
`Cargo.lock`; with it off only `muda`, `keyboard-types`, `crossbeam-channel` are added),
`serde` (derive), `serde_json`, `libc`; extra `objc2-foundation` / `objc2-app-kit` features
(`NSAppleEventDescriptor`, `NSAppleEventManager`, `NSURL`, `NSPasteboard`,
`NSPasteboardItem`). `cargo deny` licences / bans / sources stay green.

- **Apple Events with winit's delegate (risk 13, spike done).** winit 0.30 keeps its
  `WinitApplicationDelegate`; we never replace it. `apple_events::install(mtm, sink)`
  registers `kAEOpenDocuments`, `kAEReopenApplication` and `kAEGetURL` handlers on
  `NSAppleEventManager` (through `msg_send!` with `u32` codes; the typed binding would pull in
  `objc2-core-services`) and sets one object of our class `InktermLaunchServicesHandler` as
  `NSApp.servicesProvider`. Finding: handlers registered only before `run_app` or only after
  `StartCause::Init` are not enough. AppKit installs its own `odoc` / `rapp` handlers inside
  `finishLaunching` (overwriting ours) and dispatches the launch `odoc` before
  `applicationDidFinishLaunching`, so it was lost. `install` therefore also observes
  `NSApplicationWillFinishLaunchingNotification` and `...DidFinishLaunchingNotification` and
  registers again from them. `GURL` is not touched by AppKit. Call `install` after
  `EventLoop::build()` and before `run_app`.
- **How the spike was verified.** A throwaway bundle `Spike.app` in the session scratchpad:
  a winit 0.30.13 event loop with one window, `apple_events.rs` included unchanged by
  `#[path]`, Info.plist from `assets/macos/Info.plist` with the bundle id, executable and
  service names changed (so the real names were never registered), ad-hoc signed. It logged
  every `Request` to a file. Results, with the screen locked: `open -a Spike.app ~/Documents`
  (not running) -> `OpenFolder(~/Documents)` at 0.17 s, before winit's `Init`;
  `open -a Spike.app DIR/file.sh` while running -> `OpenFolder(DIR)`, the script not run;
  `open -a Spike.app` while running -> `Reopen`; `open -a Spike.app DIR /etc/hosts` -> two
  folders (`/private/etc`, resolved by `fileURLValue`); `osascript ... «event GURLGURL»
  "file:///tmp/"` -> `OpenFolder(/tmp/)`. Services: `lsregister -f` plus `pbs -update`
  listed both services (`pbs -dump_pboard`); a small Swift helper calling
  `NSPerformService(name, pasteboard with a file URL)` returned `true` for both, and the
  spike received `OpenFolder(.., Window)` and `OpenFolder(/tmp, Tab)`. The spike was then
  unregistered (`lsregister -u`, `pbs -update`, 0 entries left). Not verified: the Finder
  right-click Services menu by hand, and the real `Inkterm.app` (not wired yet).
- **Folder rule (FR-CFG-7).** `folder_for`: absolute, existing; a directory opens itself
  (`dir/` normalised to `dir`), anything else opens its parent; only `stat` is used, nothing
  is opened or executed. Requests are deduplicated per event. `file_url_path` accepts only
  `file:` URLs with an empty or `localhost` host, percent-decoded to UTF-8, no NUL, no query;
  other `GURL` URLs are ignored (no `CFBundleURLTypes` are declared).
- **IPC (FR-CFG-6).** `ipc::claim(dir)` takes `flock(LOCK_EX|LOCK_NB)` on `ipc.lock`
  (`O_NOFOLLOW`, 0600) in `$TMPDIR/inkterm-<uid>` (created 0700; a symlink or foreign owner is
  refused, loose bits are tightened). The lock holder is the instance, so a leftover
  `ipc.sock` is stale and replaced (a race-free stale check; connect-probing is not needed).
  Socket chmod 0600 after bind (the 0700 directory closes the window). `getpeereid` on both
  ends. Frames: 4-byte big-endian length + JSON, 64 KiB cap checked from the header before
  allocating; request `{"verb":"new_window","cwd","profile","command"}` with
  `deny_unknown_fields`; reply `{"ok":true}` / `{"ok":false,"error":..}`; 2 s I/O timeouts;
  one connection at a time on the `inkterm-ipc` thread. `ipc::send` retries for 2 s while the
  instance is starting. All descriptors are `CLOEXEC` (std default), SEC-11.
  `NewWindow::from_cli` resolves a relative `--working-directory` against the client's cwd and
  defaults to it. Every primary instance claims the socket at startup (`instance::acquire`
  from `main.rs`), whether launched from a shell, Finder, the Dock or `open`; only automation
  runs (screenshot, benchmark, timed exit) neither claim nor forward (`instance::is_automation`).
  Logs carry the outcome only, never the command or path (SEC-10). Tested with
  real sockets in a private temp directory (round trip, stale socket, refusal, size limit at
  the header and at the client, foreign uid simulated through the server's allowed uid, no
  instance).
- **Secure Keyboard Entry (FR-IN-7, SEC-9).** `EnableSecureEventInput` /
  `DisableSecureEventInput` / `IsSecureEventInputEnabled` linked from Carbon. The menu state is
  persisted in the user defaults (`SecureKeyboardEntry`, bundle-id domain) and applied only
  while Inkterm is the active application (as Terminal.app / iTerm2 do), with at most one
  enable outstanding and a release on drop. "Active" is the application's: `secure_input::track`
  (installed by `menu_glue::install`) drives it from `NSApplicationDidBecomeActiveNotification`
  / `NSApplicationDidResignActiveNotification`, never from per-window focus, so moving between
  Inkterm windows does not toggle the system switch (D68). Verified by `cargo test -p inkterm-app
  secure_input -- --ignored`: `IsSecureEventInputEnabled` goes true on enable and back to its
  previous value on disable (run once, passed).
- **Menus (FR-MENU-1/2/3).** `inkterm_config::keys` is the single source of the action list
  (`Action`, `parse`, `name`), the chord syntax (`Chord::parse`) and the default / effective
  bindings (`default_bindings`, `effective_bindings`); `menu.rs` has no copy of them. The bar
  is built at startup by `menu_glue::install` from the config's effective keybindings
  (`main.rs`) and refreshed from them on every config reload that changes them (`app.rs`). It adds
  the titles (`menu::title`, an exhaustive `match`, so a new config action does not compile
  until it has one), the menu bar and context menu as data, `menu::Shortcuts` (the chord shown
  per action: a user chord first, then the first default that still maps to the action),
  `menu::accelerator` / `display_chord` (any config chord, incl. space, backspace, delete,
  insert, F1..F20; `plus` has no muda code and shows no equivalent) and the muda realisation
  (`AppMenu::build/install/set_checked/refresh_shortcuts`, `build_context`, `show_context`
  taking winit's `ns_view` as a raw pointer because winit links objc2 0.5). The muda `MenuId`
  is the config name; `ContextAction` (`open_link`, `copy_link`, `reveal_in_finder`,
  `select_command_output`, id `context:<name>`) are pointer-position items and not config
  actions. Config actions added for the menu: `clear_scrollback` (Cmd+Opt+K),
  `secure_keyboard_entry` (no default chord), `help` (Cmd+Shift+/). A test requires every
  config action to be in the bar or in `menu::MENU_LESS` (`scroll_page_up/down`,
  `toggle_hotkey_window`). View has Narrow / Widen / Tilt Light Left / Right. The Edit menu
  uses muda predefined selector items (Undo, Redo, Cut, Copy, Paste, Select All) so native
  text fields keep their keys; the terminal view must answer `copy:`, `paste:`, `selectAll:`
  itself (integrator note in the `menu.rs` module docs), and a user rebinding of those three
  is not shown in the menu. Additions beyond FR-MENU-1: Services, Hide Others, Show All, Find
  Next / Previous, Select Last Command Output, Scroll to Top / Bottom, Select Tab / Focus Pane /
  Resize Pane submenus (every Cmd chord of section 6 has a menu item, so the menu shows it and
  AppKit matches it). Quit is our own item (close confirmations), not `terminate:`. Build the
  winit event loop with `with_default_menu(false)`. To check in the real app: shifted
  punctuation equivalents (`Cmd+Shift+]`, `Cmd+Shift+[`) are muda `Code` accelerators with
  Shift and may need AppKit's key-equivalent localisation.
- **Bundle (5.8).** `just bundle` builds the release binary and writes
  `target/release/Inkterm.app` (Info.plist from `assets/macos/Info.plist` with the workspace
  version, `PkgInfo`, `Resources/Inkterm.icns`, `codesign --force --sign - --timestamp=none`,
  then `codesign --verify --strict`). arm64 only; universal is M6. `just icon` renders the
  original `assets/macos/icon.svg` (typed sheet in a platen under a desk lamp, drawn for
  Inkterm) with `sips` (it rasterises SVG) and packs 16-1024 px with `iconutil`.

## Lamp shadow reach and angle control (D70, 2026-11-17, uncommitted)

Superseded by the physical cone (D71, SPEC 3.3.2): `reach`, the band and the `ry` ellipse are
gone from the bottom model, the half-angle range is 20..90 (default 56, `edge` 8). The notes
below are history; tilt and the live shortcuts carried over.

- `BottomParams::reach` (default `BOTTOM_REACH` 0.8) and `tilt` (0); `LampField::spread`
  gives `g = reach * (1 - exp(-(|w| / ry)^2))`, `LampField::cone(w, len2, g)` uses the inner
  edge `(half_angle - edge) * (1 - g)` and the axis turned by the tilt; the band is scaled by
  `1 - g`. The shader mirrors it (`strike_n.y` = reach, `strike_n.z` = tilt in radians, two
  previously unused uniform slots). Fast paths: exactly 1 inside `(half_angle - edge) *
  (1 - reach)`, exactly 0 beyond `half_angle + edge`. Model-vs-render scene added (half angle
  44, tilt -16, reach 1); worst error over all scenes 0.09%.
- Live: `Shortcut::LampHalfAngle` / `LampTilt` (Cmd+Option+[ / ] and , / .), 2-degree steps
  clamped to 40..90 / -30..30 (`shortcuts::step_lamp`, notice e.g. "lamp half angle 74°");
  the stepped value also becomes the base re-applied by the candidate / soft shortcuts and
  drops the matching command-line override.
- Config keys for the config / menu work (not wired yet): `lamp.bottom.half_angle` (40..90,
  default 76, exists), `lamp.bottom.reach` (0..1, default 0.8), `lamp.bottom.tilt` (-30..30,
  default 0); menu items "Narrow light" Cmd+Option+[, "Widen light" Cmd+Option+],
  "Tilt light left" Cmd+Option+, , "Tilt light right" Cmd+Option+. .
- Goldens regenerated (every bottom-model scene): default, default_2x, style_seasoned,
  style_worn, style_clean, increase_contrast, colors_ink, colors_exact, boxdraw, wide_emoji,
  bottom_strict, bottom_desk_margin, bottom_cursor_corner, carried, cursor_block,
  cursor_underline, cursor_bar, cursor_unfocused, cursor_on_reverse. Fan scenes unchanged.
- Tests: `lamp::shadow_reaches_the_top_row`, `shadow_reach_keeps_the_pool_and_is_smooth`,
  `tilt_turns_the_fan`, `t_contrast::bottom_relaxed_gates_any_angle`,
  `shortcuts::lamp_angle_shortcuts_step_and_clamp`.

## M4 render (window-level scene, 2026-11-17, uncommitted)

- One scene per window: pass A is re-rendered only for panes whose content is damaged (into
  the shared window-sized pass A targets), then a single pass B lights every sheet with the
  lamp in window coordinates (pane table of up to `MAX_PANES` = 16 rows, D79), and the chrome
  (tab bar, search pill, banner) is drawn after pass B (`shaders/chrome.wgsl`).
  Code: `crates/inkterm-render/src/gpu.rs`, `src/window.rs`.
- `PaneFocus` crossfades the lamp from the old pane to the new one over 150 ms (100 ms under
  reduced motion); the unfocused-pane dim on the lamp term eases with it (D77). Code:
  `crates/inkterm-render/src/skin.rs`.
- One glyph cache per window, shared by all panes (`GlyphCache` in `src/content.rs`); its
  `epoch` increments when the cache is cleared (size, scale or font change), and a pane whose instances were built under an
  older epoch rebuilds them.

## Hotkey window (M5, FR-HK-1..3, 2026-11-17)

- Crate: `global-hotkey` =0.10.0, `Apache-2.0 OR MIT`. For ordinary keys its macOS backend is Carbon
  `InstallEventHandler` + `RegisterEventHotKey` (`kEventHotKeyExclusive`): no Accessibility permission.
  `CGEventTapCreate` is used only for media keys, which `hotkey.rs` refuses (D6). Registered by physical key:
  `ctrl+grave` -> 0x32 (ANSI grave) and 0x0A (`kVK_ISO_Section`, the key left of `1` on ISO keyboards; the
  owner's Mac is ISO, spike run 2 confirmed it fires). `enabled = false` registers nothing (no manager).
- Spike result (class swap works): winit 0.30.13's `WinitWindow` has no ivars, so
  `object_setClass(window, InktermHotkeyPanel)` (an `NSPanel` subclass: `canBecomeKeyWindow = YES`,
  `canBecomeMainWindow = NO`, `constrainFrameRect:toScreen:` unchanged) followed by `styleMask |=
  NonactivatingPanel`, collection behaviour `canJoinAllSpaces | fullScreenAuxiliary | stationary` (0x111),
  level 25 (status), `hidesOnDeactivate = NO` gives a normal winit window (input, IME, wgpu surface,
  renderer, config) that is a non-activating panel. Gotcha: winit registers a KVO observer on the window, so
  AppKit has already swapped the window to `NSKVONotifying_WinitWindow`; the original class must be put
  back before the window is released (`Win::drop` -> `restore_class`), or removing the observer throws and
  aborts ("panic in a function that cannot unwind"). The direct `NSPanel` + `CAMetalLayer` spike
  (run 1 and 2) stays as the documented fallback; it was not needed.
- Slide: the window frame stays fixed at its shown place (no Resized events, nothing leaks onto a screen
  above); a `CADisplayLink` of the target screen (`NSScreen displayLinkWithTarget:selector:`, macOS 14, added to
  the main run loop with the real `kCFRunLoopCommonModes` constant: CoreFoundation compares that marker by
  address, an equal NSString never ticks) translates the content layer inside it each refresh
  (`CATransaction` with actions disabled, `setAffineTransform` translation); the window clips. 200 ms
  ease-out (cubic) on show, mirrored ease-in on hide; Reduce Motion: 150 ms alpha cross-fade (D86). During
  the motion the window is transparent, shadowless and mouse-transparent (`end_motion` restores opaque,
  shadow, `invalidateShadow`). One fresh frame is rendered before the sheet starts; nothing renders during
  the slide (the display link has the main thread), rendering resumes when it ends. Spike run 2 spent ~350 ms
  between the hotkey and the panel because `setFrame:display:animate:` blocks the main thread for the whole
  animation (twice per toggle); the display link does not block.
- Class swap guard: `class_getInstanceSize` of the window's class and of `InktermHotkeyPanel` must be equal
  or the panel is refused. The KVO appearance observer of winit is lost by the swap, so the system theme is
  read again on every show (`follow_system`).
- Layer: the wgpu `CAMetalLayer` is a sublayer of the view's backing layer; that sublayer is the one
  translated (the backing layer is AppKit's), and `end_motion` clears its transform. The display link asks
  for 80..120 Hz with 120 preferred (`setPreferredFrameRateRange:`, guarded by `respondsToSelector:`).
- Focus proof (headless, `INKTERM_HOTKEY_SELFTEST`, TextEdit made frontmost with `open -a TextEdit`):
  after a show the panel is key (`isKeyWindow`), winit delivers `Focused(true)` (`focused_events=1/..`), a
  synthetic key event posted to the application reaches the pane (`key_events=1`), `NSApp.isActive()` is
  true in AppKit's sense while `NSWorkspace.frontmostApplication` stays `com.apple.TextEdit` (the
  non-activating panel does not become the frontmost application); after the hide the frontmost
  application is still TextEdit. The native-NSPanel fallback (SPEC FR-HK-3) was not needed.
- Timing log (`INKTERM_LOG=info`, `~/Library/Logs/Inkterm/inkterm.log`): one `slide ...` line per slide:
  frames, refresh interval, longest interval, failures (an interval over 1.5 refresh intervals), time from
  the hotkey press to the first frame.
- Wide sheets: the bottom cone widens on windows wider than 2:1 (D87, `lamp.rs`).
