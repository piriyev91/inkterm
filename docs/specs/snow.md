# Snow: small themed flakes drifting down the sheet

Draft 1, 2026-12-09. Branch `feat/snow`, from `main` at `77c3593`.

## Request

The owner wants a configuration switch under Appearance: when it is on, small snow-like
particles fall slowly over the sheet, tiny and matching the theme, each flake with a visible
colour.

## Decision

- New key `[effects] snow = true|false`, default `false`, live-reloaded like the other effects.
  The Settings window's **Appearance** section gains a switch row bound to it (`effects.snow`,
  the existing row style with the key line under the label).
- When on (and macOS Reduce Motion is off, the same rule as the other effects), every window
  draws about 24 flakes per pane over the content: radius 0.9-1.6 pt (device pixels rounded),
  alpha 0.22-0.45, drifting down at 8-18 pt/s with a small horizontal sway.
- Colours come from the theme: the paper theme uses the ink palette tints (umbers and warm
  greys), the night theme the light palette tints; every flake takes one of four tints by its
  stable seed, so the flakes are visibly coloured, not white.
- The flakes are drawn in the chrome layer, above the paper and above the glyphs (a flake
  crossing a letter is a soft speck, never opaque), so no new shader or render pass is needed.
- Nothing else changes: no new file, no state, no effect on input.

## Implementation

- `crates/inkterm-config/src/schema.rs`: `Effects.snow: bool` (default false, in the commented
  template under `[effects]`).
- `crates/inkterm-app/src/cli.rs`: `Effects` mirror gains `snow`.
- `crates/inkterm-app/src/config_bridge.rs`: `effects_of` copies it.
- `crates/inkterm-app/src/win/snow.rs` (new): a pure `flake(i, area, t, m) -> Option<(f32, f32,
  f32, [f32; 4])>` (x, y, radius, colour) and `snow_chrome(ch, m, area, t, scheme)` adding the
  discs; `t` is seconds since the window start. Positions are deterministic in `(i, t)` so a
  dropped frame never jumps.
- `crates/inkterm-app/src/win/tabbar.rs` `chrome()`: add the snow last (front of the chrome) when
  enabled.
- `crates/inkterm-app/src/win/frame.rs`: while snow runs, the per-frame deadline includes the
  next 1/30 s tick (like flicker), so the flakes animate without other events.
- Settings: `crates/inkterm-app/src/settings/build.rs`: an Appearance row with a `Switch`
  bound to `effects.snow`.

## Tests

- `win::snow::tests`: a flake stays inside the sheet, moves down by the expected distance for a
  time step, wraps at the bottom, and takes a colour from the scheme's set; two different seeds
  differ.
- `schema` round-trip: the default file contains `snow = false` under `[effects]` and parses.
- The config precedence matrix and the default-file snapshot are updated.
- The Settings self-test gains `snow_row_toggles_effects_snow`.
- T-GOLD is unaffected (snow is off by default and is chrome, not content).

## Gates

`cargo fmt --all -- --check`, `just clippy`, `cargo test --workspace`, the Settings e2e stage,
and one local screenshot with snow on (the owner checks the look).

## Rollback

`git revert`: the key, the chrome call and the Settings row go together; old config files keep
working because the key has a default.
