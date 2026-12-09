# Sidebar: compact rows, group separators, no bare "/" label

Draft 1, 2026-12-09. Branch `fix/settings-ring-and-copied-toast` (owner request; same hand-over).

## Problem

The session sidebar (workspaces tree) reads poorly and wastes space (owner's report, screenshot):

- rows are tall and the indent is wide, so a three-level tree fills the panel;
- there is no visual grouping between workspaces and their children;
- a workspace whose folder is the filesystem root is labelled `/` next to its disclosure
  triangle, which says nothing; the triangle must sit by a meaningful name.

The label letters are spaced by the chrome text grid (one cell per character); that is the
typewriter advance of the chrome layer and is not changed here (a proportional run would need
a new chrome text path and is out of scope of this fix).

## Decision

1. **Compact geometry** (`crates/inkterm-workspace/src/view.rs`): `ROW_PAD_PT` 6 -> 2,
   `ROW_MIN_PT` 22 -> 20, `INDENT_PT` 12 -> 10, `DISCLOSURE_PT` 16 -> 14, `ROW_GAP_PT` 4 -> 2.
   The header keeps its height rule. Nothing else moves: hit targets stay at least 20 pt.
2. **Separators**: a 1 pt line in the sidebar's ink at 12 % alpha above every workspace row
   after the first (a group separator) and under the header. No line between a workspace and
   its own children.
3. **No bare `/`**: `Space::display_name` keeps an explicit name; a folder name is used only
   when it is a real component (never `/`, never empty, never a whitespace-only string);
   otherwise `Workspace N`. So a workspace started at `/` reads `Workspace 1`, one at
   `/Users/azer/Documents/inkterm` reads `inkterm`.

## Implementation

- `view.rs`: the constants above; `RowView` gains `divider: bool` (a separator above the row).
- `sidebar.rs` (workspace crate): set `divider` on the space rows after the first; expose it on
  the public `SidebarRow` (render crate) and draw it in `chrome.rs` `sidebar(...)` as a 1 pt
  rect across the row, inset 8 pt on both sides, colour `ink` at 0.12 alpha (0.2 with Increase
  Contrast).
- `space.rs`: the `display_name` rule above, with unit tests.
- No configuration key, no state change, no file format change.

## Tests

- `space::tests::a_workspace_at_the_root_has_a_name_not_a_slash`: cwd `/` -> `Workspace 1`;
  cwd `/tmp` -> `tmp`; explicit `name = "infra"` -> `infra`; whitespace name is ignored.
- `view::tests` geometry: `row_height(19.0)` is 21 (was 25); the indent is 10 per depth; the
  space gap is 2.
- The sidebar view test that builds two workspaces asserts the second space row carries
  `divider = true` and its child rows do not.
- Existing sidebar e2e (`just ci full e2e-sidebar`) must stay green.

## Gates

`cargo fmt --all -- --check`, `just clippy`, `cargo test -p inkterm-workspace -p inkterm-app
-p inkterm-render --lib`, `caffeinate -dimsu just ci full e2e-sidebar test`.

## Rollback

`git revert` the commit: the constants, the label rule and the divider field go away together.

## Results

Built 2026-12-09: fmt and clippy clean; `cargo test --workspace` green; `just ci full test e2e-settings e2e-sidebar` PASS (settings self-test passes `focus_ring_follows_the_section`). The look is checked by the owner on the installed app.
