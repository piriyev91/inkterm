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
| `sidebar` | `Sidebar` (facade: `apply(Command) -> Applied`, `can_add_pane(TabRef)`, `view(ViewInput, &dyn Labels)`, `next_deadline`, `capture`, `restore`, `from_restored`), `Applied`, `Labels`, `ViewInput` |
| `command` | `Command` (window inputs: `SetWindowKey`, `SetWindowVisible`), `RowTarget` |
| `view` | `SidebarView`, `RowView`, `StripCell`, `Rect`, `Button`, `Hit`, `RowPart`, `DropPosition`, row geometry constants |
| `config` | `SidebarConfig`, `Mode`, `Collapse`, `Detail`, `Presentation`, `presentation`, `clamp_width`, `settle_narrow` (the D-SB-v hysteresis: enter narrow below the threshold, leave 32 px past it) |
| `session` | `SpacesSession`, `SpaceState`, `SidebarState`, `capture`, `repair`, `restore` (drops placeholders, repeated ids and over-limit panes on load, reports `dropped_panes` and one diagnostic) |
| `error` | `Error` |

Example: `Sidebar::apply(Command::AddSpace { cwd, tab, pane })` creates a space after the shown
one and returns `Applied { removal, changed }`; `changed` is `false` for a no-op (a status write
that sets an already-set flag, a setting that is already set), so the app can keep its cached
view. `Sidebar::can_add_pane(tab)` answers whether a split or a new pane in `tab` fits the D272
limits (16 per tab, 64 per window) without changing anything, so the app can refuse before it
spawns a PTY. `Sidebar::can_add_tab()` is the window check for `AddTab` and `AddSpace` (64 per
window), read-only like `can_add_pane`.
`Sidebar::import_status(pane, status)` sets the status of a pane that moved in with its tab from another window
(B-009, D-SB-z); the status keeps its running start, so a moved pane's elapsed time is unchanged (D-SB-l).

`apply` clones the sidebar to compute `changed`, so it costs the size of the model on every
call. The app must not call it per PTY output chunk: it gates `Event::Output` in the app and
sends one per unseen transition (the first output while unseen, FR-SB-16 R4).

`sidebar.view(&input, &labels)` returns the rows in view, the strip cells, the header and the
hit rectangles; `SidebarView::hit_test(x, y)` returns the `Hit`.

Narrow-window state (FR-SB-5, D-SB-v): the caller owns the hysteresis. It keeps a `bool`, settles
it with `config::settle_narrow(prev, window_w, expanded_w, min_pane_w, band)` on each resize, and
passes it as `ViewInput::narrow: Some(flag)`. `view` and `next_deadline` then use that flag, so the
drawn presentation matches the caller's layout at the band edges. `narrow: None` computes the
state statelessly from `window_w` and `pane_area_min_w` (no hysteresis), as before.

## Window inputs

- Output in an occluded window (D-SB-al) is sent once per unseen transition through the app's
  gate, like any other output; the app requests no frame for a status change while occluded.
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

Restore takes `(TabRef, Vec<PaneRef>)` per tab, in flat order, so the saved indices address that
list directly. The app skips a tab that would pass a D272 limit (D-SB-o) by passing it with an
empty pane list. Such a placeholder keeps the indices aligned, is dropped without a diagnostic,
and a shown tab or space that was skipped falls back to its neighbour. A repeated id is dropped
(listed in `dropped_panes`) and never kept twice. The crate also cuts panes over the limits on
load as a safety net. A restore reports at most one diagnostic line: the first problem, with a
count of the others. Out-of-range indices are reported by `repair`, which keeps its full list.

## Display rules

- The strip digits 1..8 match Cmd+Ctrl+1..8 (Cmd+Ctrl+9 selects the last workspace). A space at
  position 9 or later keeps its letter.
- The 10 pt resize handle is checked before the close button, so the handle wins in the 3 pt
  where the two overlap.
- The header is fixed: a point inside it never reaches a row scrolled under it.
- The elapsed text changes every second for a minute, every minute up to 24 h, then every hour.
- A tab with exactly one pane shows its running state and elapsed text on the tab row (D-SB-ak);
  a tab with 2+ panes shows them on its pane rows. `next_deadline` covers both rows.

## Tests

`cargo test -p inkterm-workspace --offline` runs the unit tests and the suites, each test tagged
with its T-SB id in a doc comment: `t_sb_model` (proptests of random operation sequences, which
are weighted toward pane growth to reach the limits, and of the shown-tab and below-else-above
rules), `t_sb_session` (round trips, old v1 files, placeholders, repair, load-time limits),
`t_sb_apply` (the `Applied` change flag, refused commands, `can_add_pane`, no-op status writes),
`t_sb_status`, `t_sb_layout` (geometry, presentation, strip, deadlines, single-pane tab rows and the T-SB-NOAGENTS
source guard), `t_sb_hit` (hit testing, drops, the header and handle cases), `t_sb_program` (program states, the
order of Cmd+J, the header's pill). Shared fixtures are
in `tests/common/mod.rs`.
