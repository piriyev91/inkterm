# Settings: the keyboard focus ring follows the selected section

Draft 1, 2026-12-09. Branch `fix/settings-ring-and-copied-toast`, from `main` at `e80aa40`.

## Problem

The Settings window's sidebar items are `InktermDrawnButton`s that accept the first responder,
so AppKit draws its blue keyboard focus ring around the key view. Clicking another row changes
the selection (the dark fill) but does not move the key view, so the ring stays on the row that
was focused first (reported: a blue frame stuck around "General" whatever is selected).

## Decision (superseded part: the system ring is now off)

Follow-up, 2026-12-09: the owner reported the blue ring itself as a stray frame around the
selected row. The sidebar items now carry `NSFocusRingTypeNone`; the selection fill is the only
focus sign, and the key view still moves with the selection so keyboard navigation and
accessibility are unchanged. No ring is drawn at all. The text below records the first round.

The selected sidebar item is always the key view. `Inner::show_section` already repaints every
item with its selected flag; it now also makes the selected item the window's first responder.
The system focus ring therefore always sits on the selected row and moves with the selection
(mouse, Up/Down, Cmd+] / Cmd+[), and it disappears when the window is not key, as AppKit does
for any focus ring.

No custom ring is drawn: the selection fill is the visible focus, the system ring is the
keyboard focus, and both are now the same row.

## Tests

- The offscreen Settings self-test gains `focus_ring_follows_the_section`: after
  `section_picked` for another section, `window.firstResponder` is that section's button and
  the button reports `selected`; after `step_section(1)` the same holds for the next one.
- Everything else in `EXPECTED` stays.

## Gates

`cargo fmt --all -- --check`, `just clippy`, `cargo test -p inkterm-app --lib`, and the
`e2e-settings` stage (`caffeinate -dimsu just ci full e2e-settings`), which runs the offscreen
self-test.

## Rollback

`git revert` the commit; the key view stays wherever AppKit left it.

## Results

Built 2026-12-09: fmt and clippy clean; `cargo test --workspace` green; `just ci full test e2e-settings e2e-sidebar` PASS (settings self-test passes `focus_ring_follows_the_section`). The look is checked by the owner on the installed app.
