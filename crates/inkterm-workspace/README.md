# inkterm-workspace

The sidebar's workspace model (`docs/specs/sidebar.md`, FR-SB-1..FR-SB-7, D271..D297): spaces
(shown as "workspaces") of tabs of panes inside one window, the per-pane status tracker, the
sidebar view model with its pure geometry, and the additive session schema.

## Boundaries

- No dependency on `inkterm-app`, AppKit, wgpu, a PTY or a clock. Tabs and panes are opaque
  ids (`TabRef`, `PaneRef`, `SpaceId`) that the app maps to its own objects.
- Time is a `std::time::Duration` passed in with each event or view input.
- No interior mutability is exposed. The app drives the model with `Command`s and reads the
  `SidebarView` it returns; the renderer draws rectangles and does not compute layout.
- `#![forbid(unsafe_code)]`. The only runtime dependency is `serde` (session schema).

## Modules and API

| Module | Contents |
|---|---|
| `space` | `Workspaces`, `Space`, `Tab`, `Removal`, `PaneTarget`; limits `MAX_PANES_PER_TAB` (16), `MAX_PANES_PER_WINDOW` (64); naming `cwd_name`, `sanitise_name` |
| `nav` | `Dir`, `cycle`, `goto_number` (1..8, 9 = last), `after_removal` (the one below, else above) |
| `status` | `StatusTracker`, `PaneStatus`, `Event`, `Mark` (bell > running > failed > ok), `aggregate`, `format_elapsed`, `next_elapsed_change` |
| `sidebar` | `Sidebar` (facade: `apply(Command)`, `view(ViewInput, &dyn Labels)`, `next_deadline`, `capture`, `restore`, `from_restored`), `Labels`, `ViewInput` |
| `command` | `Command` (window inputs: `SetWindowKey`, `SetWindowVisible`), `RowTarget` |
| `view` | `SidebarView`, `RowView`, `StripCell`, `Rect`, `Button`, `Hit`, `RowPart`, `DropPosition`, row geometry constants |
| `config` | `SidebarConfig`, `Mode`, `Collapse`, `Detail`, `Presentation`, `presentation`, `clamp_width` |
| `session` | `SpacesSession`, `SpaceState`, `SidebarState`, `capture`, `repair`, `restore` (drops repeated ids, applies the pane limits on load, reports `dropped_panes`) |
| `error` | `Error` |

Example: `Sidebar::apply(Command::AddSpace { cwd, tab, pane }, now)` creates a space after the
shown one; `sidebar.view(&input, &labels)` returns the rows in view, the strip cells, the header
and the hit rectangles; `SidebarView::hit_test(x, y)` returns the `Hit`.

## Window inputs

- `SetWindowKey(bool)` and `SetWindowVisible(bool)` are separate inputs. A pane counts as
  seen (result marks, unseen flags, D281) only when the window is key and visible. The running
  time and its deadline (D280) need only a visible window: a visible non-key window keeps them,
  and an occluded or minimised window has none. The app must send both accurately.

## Session

The app adds the fields to its window record with `#[serde(default)]` (or flattens
`SpacesSession`). The session version stays 1. `tabs` stays the flat list of tabs in space order,
and the window's `active_tab` is the flat index of the shown tab, so an older build reads a new
file as one space and opens on the same tab. `SpaceState::active_tab` is also a flat index.
Statuses are never saved. The sidebar width is saved only when the user overrode it
(`width_pt` absent otherwise). A space written without `expanded` reads as expanded.

Restore takes `(TabRef, Vec<PaneRef>)` per tab and expects unique ids. A repeated id is dropped
with a warning (listed in `dropped_panes`) and never kept twice. Out-of-range indices are
reported by `repair`.

## Display rules

- The strip digits 1..8 match Cmd+Ctrl+1..8 (Cmd+Ctrl+9 selects the last workspace). A space at
  position 9 or later keeps its letter.
- The 10 pt resize handle is checked before the close button, so the handle wins in the 3 pt
  where the two overlap.
- The header is fixed: a point inside it never reaches a row scrolled under it.
- The elapsed text changes every second for a minute, every minute up to 24 h, then every hour.

## Tests

`cargo test -p inkterm-workspace --offline` runs the unit tests and the suites, each test tagged
with its T-SB id in a doc comment: `t_sb_model` (proptests of random operation sequences, which
are weighted toward pane growth to reach the limits, and of the shown-tab and below-else-above
rules), `t_sb_session`, `t_sb_status`, `t_sb_layout` (geometry, presentation, strip, deadlines,
and the T-SB-NOAGENTS source guard), `t_sb_hit` (hit testing, drops, the header and handle
cases). Shared fixtures are in `tests/common/mod.rs`.
