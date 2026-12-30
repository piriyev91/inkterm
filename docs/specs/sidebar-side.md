# The sidebar at the left or the right side

2026-12-30. Extends `docs/specs/sidebar.md`. Decisions D460..D462.

## Problem

The sidebar lists workspaces, tabs and panes, but only at the left edge of the window. Some people keep such a
list at the right, so the text starts at the same place with and without it. Showing it all the time, also with
one workspace, needs nothing new: `sidebar.mode = "always"`.

## FR-SS-1 The setting (D460)

- `sidebar.side = "left" | "right"`, default `"left"`. With the default every pixel stays as it was.
- Settings: General > Sidebar > Side, under "Show sidebar"; dimmed while `sidebar.mode` is Never.
- It applies live, in the Settings preview too, to every window. The Cmd+B choice and the width of a window stay.
- One side for the app: it is not saved per window and profiles cannot set it.

## FR-SS-2 Layout (D460)

- At the right side the sidebar is the same sidebar moved: rows, marks, buttons, header, hosts, gateways and logins
  are not mirrored. It is flush at the right window edge, in its full height, expanded or as the 40 pt strip.
- The pane area and the tab bar start at the left window edge and end at the sidebar. Everything placed in a pane
  or in the pane area (quick bar, weather buttons, result marks, visitors, games) follows it.
- The rule is at the sidebar's left edge and its shadow falls to the left, on the sheet.
- The width is the same at both sides, so the side itself is a reason to lay the panes out again. Not while the
  sidebar is hidden.
- The lamp stays where it is and lights the sidebar from there; the colours and the contrast rules are those of the
  left side (FR-SB-6). The bottom lamp stands under the cursor, mostly at the left, so the right side is often
  outside its cone. The labels are at 2.6:1 to 3.4:1 there with the default `paper` look, against 5.2:1 to 7.3:1 in
  the light at the left (measured on the same rows). This is the dark corner of D296; `lamp.bottom.gates = "strict"`
  has a floor.

## FR-SS-3 The width handle (D461)

- The handle is at the inner edge; a drag to the left makes the sidebar wider.
- Its hit area is 10 pt, 8 of them over the sheet's margin and 2 over the rule. At the left side it is centred. A
  centred one would take clicks from the disclosure triangles, which start 3 pt inside this edge.

## FR-SS-4 The title strip (D462)

- The window buttons stay at the top left, now over the pane area. The first row of the sidebar keeps its height.
- The Games pill keeps its distance from the right end of the pane area, not of the window, so it never covers the
  sidebar's header. It hides when the pane area is narrower than 400 pt, as it does in a window that narrow.
- The title editor without a tab bar is centred over the pane area.

## Implementation

- `inkterm-workspace`: `config::Side` (`origin`), `SidebarConfig::side`. `Sidebar::view` lays the view out at x = 0 and
  moves it once at the end (`SidebarView::move_right`); `hit_test` reads the sidebar's rectangle.
- `inkterm-app`: `Viewport::sidebar_side` (`layout/tab.rs`), `Model::sidebar_insets_pt`, `sync_sidebar` (width and side),
  `HandlePress`, `drag_width`, `ghost_line`, the hosts panel's area, the quick bar, the Games pill, `barless_editor`.
- `inkterm-render`: `SidebarSpec::right` (the rule and the shadow).

## Tests

- `t_sb_hit_right_side_is_the_left_side_moved` (every point of the expanded sidebar and of the strip),
  `t_sb_hit_right_side_handle_leaves_the_triangles`.
- `a_sidebar_at_the_right_side_leaves_the_left_part`, `a_new_side_relayouts_only_a_shown_sidebar`,
  `the_tab_bar_ends_at_a_strip_at_the_right_side`, `a_drag_at_the_right_side_grows_to_the_left`.
- `a_sidebar_at_the_right_side_has_its_separator_at_the_left`; `golden_images` unchanged.
- The real app, hidden: `hidden_a_handle_drag_widens_the_sidebar_at_either_side` (`just e2e-window`).
