# Readable text in every theme: the bottom lamp keeps the strict contrast gates

Draft 1, 2026-12-09. Branch `fix/ink-readability`, from `main` at `ceaa00d`.

## Problem

The owner reported that text is faint outside the lamp's cone ("the colour does not change
properly, the brightness is too low, it looks washed out"), in both schemes. The bottom lamp's
default gate was `lamp.bottom.gates = "mock"`: no light floor at all, so the corners of the sheet
are as dark as the design mock and the shadow text is intentionally faint (owner decision Q17 of
the 1.1 spec). That is exactly what he now rejects.

## Decision

The default `lamp.bottom.gates` becomes `"strict"`: the light floor is derived from G1 7:1 and
G2 4.5:1, so every cell, in the cone and in the corners, clears the readability gates in both
the paper and the night scheme. `"midway"` (G1 4.5:1 / G2 3.0:1) and `"mock"` (the old look)
stay selectable with `lamp.bottom.gates` and through the existing Cmd+Option+Shift+G cycle.

Only the default changes; no new key, no new renderer path. The measured floors are recorded by
T-CONTRAST, which already sweeps both schemes, both themes and the cursor positions.

## Tests

- T-CONTRAST (`cargo test -p inkterm-render --test it t_contrast`): every scene meets G1/G2 with
  the new default; the `mock` and `midway` variants keep their own expectations.
- T-GOLD: the golden scenes pin their presets explicitly, so the default change does not move
  them (verified: `cargo test -p inkterm-render --test it`, 131 passed).
- The owner sees the default look on the installed build.

## Rollback

Change the default back to `mock` (one line in the config schema and the enum's `#[default]`).
