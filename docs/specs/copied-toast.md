# A "Copied" pill at the bottom of the window after a copy

Draft 1, 2026-12-09. Branch `fix/settings-ring-and-copied-toast`, from `main` at `e80aa40`.

## Problem

Copying text gives no feedback: the selection may be scrolled away or the copy may come from
the menu or copy-on-select, and the owner cannot tell whether anything reached the clipboard.

## Decision

Every copy that writes to the clipboard shows a small "Copied" pill centred at the bottom of
the focused pane's sheet for 1.2 s, fading out over its last 250 ms. It is drawn in the chrome
layer (the same layer as the search pill and the banner), above the paper and below nothing
else; it takes no pointer events and never blocks typing.

Shown on: Cmd+C / Edit > Copy, the context menu's Copy (and Copy command output), and a
copy-on-select release that wrote text. Not shown when there is nothing to copy or the
clipboard write failed. One pill per window: a second copy restarts the timer. The night
scheme uses the same pill colours as the banner.

No configuration key: the duration and the text are fixed. The text is exactly `Copied`.

## Implementation

- `Win` gains `copied_at: Option<Instant>` and `pub(crate) fn show_copied(&mut self)`, which
  sets it to `Instant::now()`, requests a redraw and returns the redraw deadline.
- The expiry joins the window's other deadlines (`next_deadline`), so the pill disappears
  without another event; the last 250 ms multiply its alpha by the remaining fraction.
- `chrome.rs` gains `toast(ch, m, area, text, alpha)`: a rounded pill like `banner_scheme`
  (same colours per scheme), bottom-centred with an 8 pt margin, text centred; alpha 0..1.
- Call sites: `act::edit::copy_selection` (after a successful `set_text` with non-empty text),
  `act::shell::copy_output_at`, and the copy-on-select path. A failed write logs as today and
  shows nothing.
- No shader change: the chrome shader already fills rounded rects and draws text with alpha.

## Tests

- Unit test of the alpha curve (`toast_alpha(elapsed, shown)`): 1 before 950 ms, linear to 0 at
  1200 ms, 0 after.
- Unit test of the rectangle: bottom-centred inside the sheet, 8 pt margin, width capped to the
  sheet width.
- The hidden `window_e2e` layer gains a scenario `copied-toast`: select the whole first line,
  `Act(Copy)`, `Report("copied")` with the state field `toast=shown`, then a second report after
  the duration with `toast=none`; the test asserts both. The pill's presence is the state flag,
  not a pixel check (T-GOLD does not run the app).

## Gates

`cargo fmt --all -- --check`, `just clippy`, the workspace lib tests, `just ci full test
e2e-window` (the new scenario), then the non-bench heavy block.

## Rollback

`git revert` the commit: the pill state and the chrome helper go away together.

## Results

Built 2026-12-09: fmt and clippy clean; `cargo test --workspace` green (render lib 174); `just ci full test e2e-window` PASS with the new `hidden_a_copied_pill_appears_and_goes_away` (17 hidden). The pill is checked by the owner on the installed app.
