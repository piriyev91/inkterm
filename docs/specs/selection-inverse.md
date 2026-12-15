# Selection visibility: the selected cells show their own colours inverted

Draft 1, 2026-12-09. Branch `fix/selection-inverse`, from `main` at `0e4e582`.

## Problem

The selection highlighter is one fixed warm colour (`#E8B45A`, 38 % over paper, `#8C6A2E` on
the night scheme) painted as a **multiply wash** over the cell. It is chosen against the paper,
not against the cell's own background, so three cases are unreadable:

- a cell with an ANSI background colour (a program that paints its own blocks, vim colour
  schemes, `ls --color` blocks): the wash multiplies into an already coloured background and
  disappears;
- white or bright text on such a background: the washed paper and the text end up close in
  luminance, so neither the cells nor the text edge is visible;
- the night scheme, where the wash is a dark brown over a dark paper.

The owner's report: "when the terminal colours change, I select something to copy and the
colours are invisible; I cannot see what I selected". The owner asked for the selection to be
the **inverse** of the colour under it, so it is always visible.

## Decision

Selection is drawn as **reverse video** of the selected cells: for every selected cell the
foreground and the background swap, exactly as an `SGR 7` reverse-video cell is drawn today.
The selected region therefore always differs from itself unselected, whatever colours the
program set, and the contrast ratio is unchanged because contrast is symmetric
(`contrast(a, b) == contrast(b, a)`): a pair that was readable stays readable when swapped.

A computed complement wash was rejected: the wash layer is a multiply of the paper in pass B,
so it can only darken and cannot produce a lighter or true complement, and an alpha-composited
layer would have to sit between the background and the glyphs, which the layer order
(washes, ink, knockouts, ink over knockouts) does not provide without a new pipeline stage.

The `colors.selection` override keeps today's wash behaviour when the user sets it: an explicit
colour stays an explicit highlighter. The default (no override) becomes the inverse.

## Behaviour

1. Every cell inside the selection is drawn inverted: its foreground takes the cell's
   background colour and its background the cell's foreground colour. The selection **sets**
   the reverse flag; a cell that already carries `SGR 7` therefore shows one inversion, not
   two. On a `DECSCNM` screen (the whole screen reversed) the selected cells are reversed too,
   so they differ from their neighbours in both cases.
2. The default amber / brown selection wash is no longer painted. The `colors.selection`
   setting, when present, still paints it, and no cell is inverted then.
3. The selection over an inline image keeps the image pixels (the image is not a cell
   background); the text over the image inverts as usual.
4. Search matches, the cursor and the hovered link keep their own drawing; a search match
   inside a selection still shows its outline.
5. The night scheme needs no separate colour: the inversion is the cell's own pair.
6. Copying is unchanged; the selection model and the spans are untouched.

## Implementation

- `crates/inkterm-app/src/convert.rs`: `row_into`/`cell_into` receive the row's selection span
  and OR `CellFlags::INVERSE` into every cell of the span. `selection_spans` stays the source of
  truth; `convert` already has it for the overlay.
- `crates/inkterm-app/src/win/frame.rs` and `pane.rs`: pass the override flag so conversion knows
  whether to invert (no override) or to keep the wash (override set). The existing
  `Content::set_selection` keeps receiving the spans for the override path (and for the search
  overlay bookkeeping) only when the override is set.
- `crates/inkterm-render/src/content.rs`: nothing changes for the override path.
- No new configuration key, no new shader stage, no dependency.

## Tests

- `convert::tests::a_selected_cell_is_reversed_and_the_neighbour_is_not`: a selected cell has
  `INVERSE`, the cell after the span does not; a cell with `SGR 7` and a selection keeps one
  inverse (not cancelled), as the core composes it.
- `convert::tests::a_selection_colour_override_keeps_the_wash`: with the override set, no cell is
  inverted and the spans are still reported.
- `content::tests` unchanged; the wash path only runs with the override.
- T-GOLD: no golden changes. The render harness (`t_gold.rs`) drives `Content::set_selection`
  of the render crate directly and never runs `app::convert::row_into`, so the golden scenes
  keep the wash path (now the override path); the conversion is covered by the unit tests
  above. `colors_exact.png` is machine jitter (1 pixel, delta 1) and is left untouched.
- The end-to-end look is checked by the owner on the built app: selecting over coloured
  backgrounds and over plain text.
- A model test that a reversed pair keeps its contrast ratio (symmetry), guarding the decision.

## Gates

`cargo fmt --all -- --check`; `just clippy`; `cargo test --workspace`; the T-GOLD diff reviewed;
`caffeinate -dimsu just ci full test e2e-window` (the conversion change touches every frame);
the full non-bench heavy block before the branch is offered; `just bundle` for the hand-over
build. No visible-window run is needed: the change is in the cell conversion and a golden.

## Results

Built 2026-12-09 on `fix/selection-inverse` from `main` `0e4e582`; commit `5db96b3`.

`cargo fmt --check` clean; `just clippy` clean; `cargo test --workspace` green (app lib 641,
render lib 172, render it 131); `just ci full test e2e-window` PASS `passed=16`; the full
non-bench heavy block PASS on every stage (23 PASS, `e2e-hotkey` SKIP reason=visible),
`stage test passed=1848`. No golden changed (`colors_exact.png` is pre-existing GPU jitter and
was reverted). The owner checks the look on the installed app.

## Rollback

`git revert` the single commit: the selection returns to the amber wash with no state or file
format change.

## Follow-up: contrast against the paper (D338, 2026-12-15)

The app now always sends the selected spans to the renderer. Each span marks its cells in the
wash layer (`FLAG_MARK`: red plus `SELECTION_MARK`, alpha 0, so the washes under it stay).
Pass B finds the mark and moves the selected cell lighter or darker, hue kept, until it has
1.5:1 against the plain paper there (`contrast_shift`). With reverse video
(`Renderer::set_selection_inverted`) no highlighter colour is added. With `colors.selection`
the highlighter colour and its 38% mix come from the pass B uniform. This keeps the selection
visible in the dark outside the lamp's cone as well.

