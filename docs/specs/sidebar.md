# Workspace sidebar - specification draft

Status: **draft; the owner's four trade-offs decided 2026-11-20 (all recommended options); Sonnet
fact-check findings applied (Amendment 1, 2026-11-20); spec only, no code.** Separate annex, merged
into `SPEC.md` after approval (merge map in section 9). Decisions **D271..D297**, written here as
they should appear in `docs/DEVIATIONS.md` (section 8); `SPEC.md` and `docs/DEVIATIONS.md` are not
edited until the owner approves the sidebar (one pass). D266 is the shell-integration decision
(being written on another branch); D267..D270 are the corner-actor (cat) decisions, held in a
stash. Milestone name and slot are the coordinator's (proposed: M11; the sidebar lands **before**
the M10 cats, see D294).

Owner request (relayed by the coordinator, 2026-11-20):

| Topic | Owner's words / choice | Meaning here |
|---|---|---|
| Goal | a native workspace sidebar "so he can stop using herdr" | Everything he uses herdr for day to day must work in Inkterm alone (section 2.1). |
| Scope | herdr-like left sidebar listing workspaces/projects, their tabs and panes, with status (running command, last exit code, activity), keyboard navigation and a toggle | FR-SB-1..FR-SB-15. |
| Mouse | create, rename, reorder and close with the mouse; open splits or extra panes from it | FR-SB-8..FR-SB-10. |
| Not wanted | herdr's bottom-left "agents" panel (the list of agent names) and any task pane | Non-goals (1.2); test T-SB-NOAGENTS guards it. |
| Look | keep the paper/lamp look of Inkterm | FR-SB-6. |
| Defaults | mainstream (herdr, Warp's left panel, WezTerm's workspace switcher, VS Code explorer) | Each row of section 8 names its source. |
| SB-Q1 What a workspace is (2026-11-20) | "Pencere icinde tab qrupu (Recommended)" | A named group of tabs inside one window (FR-SB-1, D271). |
| SB-Q2 Default visibility (2026-11-20) | "2 workspace olanda ozu acilsin (Recommended)" | `sidebar.mode = "auto"` plus Cmd+B (FR-SB-4, D276). |
| SB-Q3 Dragging panes (2026-11-20) | "Beli, eyni pencere icinde (Recommended)" | Panes drag between tabs and workspaces within one window (FR-SB-10, D283). |
| SB-Q4 Status detail (2026-11-20) | "Standart (Recommended)" | Standard detail; the "rich" level and its former work package are dropped (FR-SB-7, D279). |
| Tab bar contrast (2026-11-20) | fix the two contrast findings to WCAG AA | Tab-bar activity dot >= 3:1 and inactive tab labels >= 4.5:1, in the drawing package (WP-SB5 after the Amendment 1 renumbering; D295). |

Feature in one line: a paper strip on the left of each window lists that window's workspaces, the
tabs in each and the panes of split tabs; a small mark beside each row says whether a command is
running (with its elapsed time), how the last one ended, and whether anything happened there
unseen; click, drag, double-click and the keyboard do the rest.

---

## 1. Scope

### 1.1 In scope

- A new model layer, the **workspace** (D271): a named, ordered group of tabs inside one window.
- The sidebar: layout, look in every theme and mode, status marks, mouse, keyboard, menu,
  accessibility, config keys, Settings rows, session restore, tests, ci stages, work packages.

### 1.2 Non-goals

- **No agents panel** (no list of agent names, no per-agent rows, no agent detection or agent
  lifecycle states such as herdr's `working` / `blocked`; herdr derives those from recognising
  each agent's screen, which conflicts with the "no guessing" rule of D197).
- **No task pane** and no checklist view.
- No herdr plugins (file viewer, fuzzy navigator, pluck, floating scratch shell, reviewr), no
  `--remote`, no detach/attach server, no git worktree helpers, no socket API, no sounds per state
  (section 2.1 lists them; each can be its own later request).
- No restore of terminal contents (unchanged, Q6) and no restore of running programs.
- No drag between windows (D283).
- No OSC 9 / OSC 777 desktop notifications as a status source: the engine does not parse them
  today (verified: no match for `OSC 9` / `777` in `crates/inkterm-term/src/preparse.rs` or
  `engine.rs`); a later request may add them as an "attention" source (D279 leaves the slot).

---

## 2. Research

### 2.1 herdr (installed: `~/.local/bin/herdr`, `herdr --version` = 0.8.2, verified)

Sources read (read-only): `herdr --help`, `herdr workspace|tab|pane --help`, `herdr --skill`,
`herdr --default-config`, the owner's `~/.config/herdr/config.toml`, the project memory notes
`herdr-setup-terminal-app.md` and `herdr-no-task-pane.md`, and
`~/Documents/work/brain/wiki/runbooks/task-checklists.md`. No herdr session was started, attached
or read; `session.json` and the logs under `~/.config/herdr/` were not opened.

- **Model.** Workspace -> tab -> pane (`herdr --skill`: "organizes terminals into workspaces,
  tabs, and panes"); ids `w1`, `w1:t1`, `w1:p1`; panes can be moved into another workspace
  (`pane move`, new id). New panes, tabs and workspaces take the cwd of the source pane by default
  (`[terminal] new_cwd = "follow"`). Workspace names: `prompt_new_workspace_name = false` by
  default (created without a prompt); tabs prompt for a name by default
  (`prompt_new_tab_name = true`). How an unnamed workspace is labelled is **unverified** (not in
  the help or the default config).
- **Sidebar.** Left; `toggle_sidebar = "prefix+b"`; width 26 columns default, 18..36
  (`[ui] sidebar_width`, `sidebar_min_width`, `sidebar_max_width`); starts expanded
  (`sidebar_start_collapsed = false`); collapsed mode `"compact"` (a narrow status rail, default)
  or `"hidden"` (zero width). Space rows default to `[["state_icon", "workspace"], ["branch",
  "git_status"]]`: a state icon, the name, then the git branch and status. A second, lower panel
  lists agents (`[ui.sidebar.agents]`, `agent_panel_sort`) - this is the panel the owner does not
  want. Status indicators `"dots"` (default) or `"symbols"`.
- **Status.** Agent states `idle`, `working`, `blocked`, `done`, `unknown`; `done` = finished
  while unseen in the background, cleared by focusing the tab ("`idle` means ... its tab has been
  seen"). Sounds and toasts on state changes in background workspaces (`[ui.sound]`,
  `[ui.toast]`).
- **Keys (prefix `ctrl+b`).** `new_workspace` prefix+shift+n, `rename_workspace` prefix+shift+w,
  `close_workspace` prefix+shift+d, `workspace_picker` prefix+w, `switch_workspace` unset
  (example prefix+shift+1..9), `previous_workspace` / `next_workspace` unset; `new_tab` prefix+c,
  `rename_tab` prefix+shift+t, `switch_tab` prefix+1..9, `close_tab` prefix+shift+x,
  `rename_pane` prefix+shift+p, `split_vertical` prefix+v, `split_horizontal` prefix+minus,
  `zoom` prefix+z, `focus_pane_*` prefix+h/j/k/l; a **navigate mode** where `up` / `down` move
  between workspaces and h/j/k/l between panes. `confirm_close = true` asks before closing a
  workspace. `hide_tab_bar_when_single_tab = false`; the tab row is at the top.
- **What the owner uses (inferred, unverified as to frequency).** He runs herdr inside a terminal
  (Terminal.app per the 2026-10-27 memory note; the 2026-11-20 task note mentions herdr inside
  Inkterm). His config keeps the default keys and adds plugins: file viewer (prefix+f), reviewr
  (prefix+y), fuzzy navigator (prefix+t, prefix+shift+l), pluck (prefix+u, prefix+i), floating
  shell (prefix+a), plugin manager (prefix+m), TTT editor (prefix+e); theme gruvbox. The
  sidebar (prefix+b), workspaces per project, split panes beside Claude Code sessions and the
  background-state dots are the parts this spec replaces. The plugins are out of scope (1.2).
  Memory note: Cmd chords never reached herdr inside Terminal.app; in Inkterm the sidebar's
  chords are Inkterm's own, so that problem does not arise.

### 2.2 Warp vertical tabs (public docs, `docs.warp.dev/terminal/windows/vertical-tabs`, read 2026-11-20)

- Turned on in Settings > Appearance > Tabs ("Use vertical tab layout"); a **resizable** left
  panel; the horizontal tab bar is **hidden** while it is on. Whether it is on by default is not
  stated (unverified).
- Two densities: Compact (default; icon + title, optional subtitle) and Expanded (title, cwd,
  branch, diff stats, PR badge). "View as: Panes" gives each split pane its own row.
- Status badges (in progress, done, error, cancelled, blocked) for CLI agents; an accent dot for
  **unread activity, cleared when the pane is focused**.
- Drag a group header to reorder; drag a pane onto another group to move it, or between groups
  to make a new tab. Double-click renames a tab inline (Enter confirms, Esc cancels); panes cannot
  be renamed. Panel-specific shortcuts are not documented (unverified).

### 2.3 WezTerm workspaces (public docs: `SwitchToWorkspace`, recipe "workspaces", read 2026-11-20)

- A workspace is "just a label" on each mux window; the GUI shows only the windows of the active
  workspace, the others stay alive hidden; `SwitchToWorkspace { name }` creates on switch;
  `ShowLauncherArgs { flags = 'FUZZY|WORKSPACES' }` is a fuzzy picker. No default key bindings
  (all examples are user bindings). Persistence across restarts is not covered by the pages
  read (unverified).

### 2.4 VS Code explorer (behaviour used as the keyboard/mouse default; from common knowledge, not re-read: unverified)

Cmd+B toggles the side bar, Cmd+Shift+E focuses the explorer; arrows move, Left/Right collapse
and expand, single click opens, F2 renames inline, drag reorders, the side bar width is dragged at
its edge and remembered.

---

## 3. Existing pieces this builds on (verified unless marked)

| Piece | Where | Fact that matters |
|---|---|---|
| Window model | `crates/inkterm-app/src/layout/window.rs:57-65` | `Window { id, tabs, active, frame, fullscreen }`; tab ops `push_tab`, `insert_tab`, `remove_tab`, `select`, `select_cycle`, `select_number`, `reorder`, `rename`, `note_activity`, `note_bell` (`:111-:205`). |
| App-wide model named `Workspace` | `layout/window.rs:246` | The existing struct called `Workspace` is the set of **all windows**. The new concept therefore gets the internal name `Space` (D271); the UI says "workspace". |
| Tab | `layout/tab.rs:176-188` | `title` override, split tree, focus, zoom, MRU; `activity` and `bell` flags set only for background tabs (`window.rs:209-226`). |
| Pane limit | `layout/model.rs:282`, `:302`, `:310`; `layout/window.rs:317` (`Workspace::split`), `:368` (`move_tab` into a window); `layout/session.rs:217` (per window on load) and `:27` (`MAX_PANES = 256`, the separate whole-session cap); the notice text `win/panes.rs:440-445`; `crates/inkterm-render/src/window.rs:14`; `gpu.rs:2324-2325` | The app refuses a split, a new tab or a moved tab when the **whole window** holds 16 panes; the renderer only draws at most 16 panes **per frame** (`MAX_PANES` = 16) and keeps per-pane content in a `Vec` searched with `position` (`gpu.rs:1375` `add_pane`). |
| Session | `layout/session.rs:23`, `:35-:84`, `:202`, `:282` | `SESSION_VERSION = 1`; a file with another version is ignored; `WindowState { frame, fullscreen, active_tab, tabs }`, `TabState { title, focused, zoomed, layout }`, `PaneState { profile, cwd }`; no `deny_unknown_fields` (unknown keys are ignored by serde, so additive fields are backward compatible). |
| Tab bar | `crates/inkterm-app/src/win/tabbar.rs:65-111`, `crates/inkterm-render/src/chrome.rs:5`, `:20`, `:22`, `:176-:184` | Chrome items drawn after the scene; paper of the theme and `INK_BLACK` (`0x1A1210`); tab pills at paper x 0.85 (active), 0.88 (hover), 0.92 (inactive); chrome text is the grid font, one cell per character; activity dot `AMBER` `#E8B45A` (1.40:1 on the inactive pill at light 1.0, about 1.3:1 at the floor), bell dot `RED` `#C2573B` (3.05:1 at 1.0, 2.79:1 at the floor); inactive labels at 60% ink density measure 2.25:1. |
| Chrome lighting | `crates/inkterm-render/src/window.rs:82-85`, `:100-:101`; `shaders/chrome.wgsl:4`, `:60`; SPEC 3.9 (`SPEC.md:1060`) | `ChromeRect.lit` / `ChromeText.lit`: a lit element's colour (text included) is multiplied by the lamp light at each pixel with the sheet's light floor; unlit elements keep their colour. The sheet floor is **0.6002** (`SPEC.md:42`, 3.3.2). There is no per-element floor. Colours are linear RGB with straight alpha. `ChromeText` already truncates with an ellipsis (`window.rs` doc of `text`) and has a bold face. |
| Tab rename UI | grep `rename` in `win/`, `act/`, `macos.rs` | **No tab rename UI exists** (only `Window::rename`); FR-TAB-1's double-click rename is not built. The inline editor of FR-SB-9 is new and also serves the tab bar. |
| Terminal events | `crates/inkterm-term/src/types.rs:502-532`, `:397-412`; `crates/inkterm-term/src/engine.rs:1721`, `:1729-:1759`; `crates/inkterm-app/src/win/events.rs:127-130` | `Title`, `ResetTitle`, `Bell`, `Cwd { host, path }`, `PromptMark` (A `PromptStart`, B `CommandStart`, C `OutputStart`, D `CommandEnd(status)`), `CommandFinished { status, ran, duration }`, `ChildExit`. `CommandFinished` is emitted before the marks gate; `PromptMark` is **gated** by `shell_integration.prompt_marks` (`marks_enabled`) and de-duplicated for redrawn prompts, so it cannot carry the running state. The app ignores `Cwd` and `PromptMark` today (`events.rs:127-130`). |
| Result classification | `crates/inkterm-app/src/mark.rs` `classify` (D198) | 0 OK; 130, 146, 148 none; else failure. |
| Running state | not present | No engine event and no app-side field says "a command is running since" today (`actor.rs` of the cats does not exist yet, verified `ls`). WP-SB3 adds the ungated `TermEvent::CommandRunning { running }` and `Pane.running_since` (D294); the cats reuse them (D270). |
| Idle gate | `win/frame.rs:580-581`, `gpu.rs:1505` (D263) | Frames only when a drawn pane or the chrome needs one; the event loop wakes at the earliest deadline of every source (`app.rs`, MAP). With lamp flicker on (30 fps tick), an idle window still draws frames (about 11 fps by D263's measurement), so every idle-frame gate here runs with `--no-flicker` (`cli.rs:554`). |
| Memory protocol | D264 | phys_footprint via `footprint -p`, settle protocol, median of 5. |
| Close confirmation | `crates/inkterm-app/src/close.rs:13`, `:159-:163` | `Scope::{Pane, Tab, Window, App}` with texts. |
| Shortcuts | `crates/inkterm-config/src/keys.rs:364-432`; commit `7b71b4e` | Default chord table; shortcuts resolve by the layout's Latin character or the US position of the physical key, tested over US, Azerbaijani, Turkish-Q and Russian layouts. |
| Settings | `crates/inkterm-config/src/rows.rs:13-25` | Sections General (windows, tabs, clipboard), Appearance, Lamp, Text, Sound, Hotkey, Advanced; test `set_every_key_is_placed`. |
| Accessibility | `crates/inkterm-app/src/a11y.rs:20-31` | Reduce Motion and Increase Contrast are observed; the terminal window exposes **no** VoiceOver elements today (grep `NSAccessibility` in `win/`: none). SPEC Q7 default: VoiceOver not needed in v1. |
| Hotkey window | `win/mod.rs:291-292`, `hotkey_panel.rs` | A normal `Win` with `hotkey: Some(Panel)`, full screen width. |
| Result mark / actors / wanderer | `docs/specs/result-mark.md` FR-MARK-3; `docs/specs/lottie.md:207` and D219 (the corner position; the lottie annex is being edited in a stash, so line numbers may move); `docs/specs/wanderer.md:56-66` | Mark: top-right band of each pane; actors: bottom-right of the focused pane at `(R - 40, B - 24)` pt; wanderer: enters and leaves through the pane's right edge, scissored to the sheet. All are pane-relative. |
| ci stages | `scripts/ci/run.sh:24`, `:42` (`stage_timeout`), `:66` (`stage_needs_gui`), `:111` (`stage_kind`); `docs/specs/ci.md` 2.2, 2.3, 5 (`:383`, D254) | `ci-meta` fails when an `e2e-*` or `bench*` recipe is neither a `full` stage nor excluded; gui stages are listed in the D254 skip table and in `stage_needs_gui`. |
| Shell-integration auto-inject | D266 (the shell-integration decision, being written on another branch) | This spec only assumes that with it most panes send OSC 133 and OSC 7 without user setup (unverified until D266 lands). |

---

## 4. Functional requirements

### FR-SB-1 What a workspace is (D271; owner SB-Q1, 2026-11-20)

- A **workspace** is a named, ordered group of tabs **inside one window**. A window holds 1..n
  workspaces; exactly one is active. Only the active workspace's tabs are shown (tab bar, panes);
  the other workspaces' panes keep running, hidden, exactly as background tabs do today.
- Every tab belongs to exactly one workspace; every pane to exactly one tab (unchanged).
- Internal names: `Space`, `SpaceId` (new `crates/inkterm-app/src/layout/space.rs`); `Window`
  gains `spaces: Vec<Space>` and `active_space: usize`; the tab list moves into `Space`.
  `layout::window::Workspace` (all windows) keeps its name.
- Tab actions are scoped to the active workspace: Cmd+T adds a tab to it; Cmd+1..8 / Cmd+9,
  next/previous tab and the tab bar address its tabs only (herdr behaviour).
- A window with one workspace behaves exactly as today (no visible change while the sidebar is
  hidden; FR-SB-4 `auto`).
- **This is a real refactor (WP-SB1).** `Window`'s `tabs` and `active` fields are private
  (`layout/window.rs:57-65`) and its tab API has many callers; each must say whether it means "the
  active workspace's tabs" or "every tab of the window". Callers of `tabs()`, `active_index()`,
  `active_tab(_mut)()`, `select_cycle`, `select_number`, `reorder`, `push_tab`, `insert_tab`,
  `remove_tab`, `move_tab`, `note_activity`, `note_bell` (grep, 2026-11-20; call sites per file):
  `layout/window.rs` 23, `layout/model.rs` 16, `layout/tests.rs` 38, `act/workspace.rs` 11,
  `win/panes.rs` 8, `layout/session.rs` 5 (and through `Session::capture` / `restore_with`,
  `session_glue.rs`), `win/tabbar.rs` 2, `app.rs` 1, `soak.rs` 1, `win/events.rs` 1,
  `win/frame.rs` 1, `win/input.rs` 1. Rule: anything drawn, numbered or cycled uses the active
  workspace; pane lookup (`tab_of`, `find_pane`), pane counts, session capture and close
  confirmation scan every tab.

### FR-SB-2 Limits, naming and ordering (D272, D273, D274)

- **Pane limit (D272):** at most 16 panes **per tab** (the renderer's per-frame limit, which a
  tab never exceeds because only one tab is drawn) and at most **64 panes per window** in total
  (memory bound: 64 x the 40 MB per-pane budget of SPEC 9 is the worst case with full scrollback;
  the common case is far below). Sites to change (WP-SB1): `layout/model.rs:282` (split),
  `:302` (new tab), `:310` (`pane_count`); `layout/window.rs:317` (`Workspace::split`) and `:368`
  (`move_tab` into a window); `layout/session.rs:217` (per-window check on load); the notice
  text `win/panes.rs:440-445` (" at most N panes per window ") becomes " at most 16 panes per
  tab " / " at most 64 panes per window " as the case may be. The whole-session cap
  `layout/session.rs:27` (`MAX_PANES = 256`, a separate constant) stays 256.
- **Naming (D273):** a new workspace is named automatically after the basename of its first
  pane's cwd (OSC 7, else the process cwd), and the automatic name follows that cwd until the
  user renames it (like tab auto-titles); `~` shows as `~`; fallback `Workspace N` (N = lowest
  free number). "Follows the cwd" needs the `Cwd` event, which the app ignores today
  (`win/events.rs:127-130`): WP-SB3 handles `TermEvent::Cwd` there (stores the pane's reported
  cwd, recomputes the automatic names, marks the sidebar dirty). A rename is sanitised with `tab::sanitise_title` rules (control characters
  stripped, `TITLE_MAX_CHARS`); an empty rename returns to the automatic name. Names need not be
  unique. Tabs keep today's label rule (rename, else the focused pane's OSC 0/2 title, else the
  process); panes get an optional name override (herdr `rename_pane`), else the pane's
  OSC 0/2 title, else the foreground process name.
- **Ordering and creation (D274):** a new workspace is inserted **after the active one** and
  becomes active, with one tab and one pane whose cwd follows the focused pane (FR-PTY-6
  inheritance; herdr `new_cwd = "follow"`). Reorder by drag (FR-SB-10) or keys (FR-SB-11).
- **Closing (D274):** closing a workspace closes all its tabs after one confirmation when
  programs run (`close.rs` gains `Scope::Workspace`, texts "Do you want to close this
  workspace?" / "Closing this workspace"; `general.confirm_close_running` applies). Closing the
  last pane of the last tab of a workspace closes the workspace; closing the last workspace closes
  the window (today's chain extended by one level). After a close the workspace below becomes
  active, else the one above.
- Window title: with 2+ workspaces in a window, the window title is `<workspace> - <title>`
  (herdr `window_title = "{hostname}: {workspace}"`, minus the host).

### FR-SB-3 Persistence and session restore (D275)

- `WindowState` gains, all `#[serde(default)]`: `spaces: Vec<SpaceState>` and
  `active_space: usize`, plus `sidebar: Option<SidebarState>`; `SpaceState { name:
  Option<String> (rename only), tabs: Vec<usize> (indices into WindowState.tabs), active_tab:
  usize, expanded: bool }`; `SidebarState { shown: Option<bool> (the per-window Cmd+B override,
  absent = follow config), width_pt: f64 }`; `PaneState` gains `name: Option<String>`.
- `tabs` stays the flat list of every tab of the window and `SESSION_VERSION` stays 1, so an
  older build reads a new file as one workspace with all tabs (unknown fields ignored), and a new
  build reads an old file as one workspace (empty `spaces`). Invalid index lists (out of range,
  duplicated, a tab in no workspace) are repaired by putting orphan tabs into the last workspace
  and dropping empty workspaces, with one warning; loading never panics (existing rule).
- **Downgrade safety:** `WindowState.active_tab` stays a valid index into the flat `tabs` list
  and names the tab shown at save time (the active workspace's shown tab), so an older build
  opens on the same tab.
- Saved on every model change through the existing 1 s debounce; restored with the window.
- Status (running, results, unseen) is never persisted.

### FR-SB-4 Showing and hiding (D276; owner SB-Q2, 2026-11-20)

- `sidebar.mode = "auto" | "always" | "never"`, default **`"auto"`**: shown when the window has
  2 or more workspaces, hidden with one (the same rule as `window.tab_bar = "auto"`, 3.9).
- `toggle_sidebar` (Cmd+B, FR-SB-11) flips the current window between expanded and collapsed
  (FR-SB-5) and stores a per-window override (`SidebarState.shown`), kept in the session. A
  config reload of `sidebar.mode` clears the overrides of every window (like FR-SET-4 run-time
  overrides).
- Creating a second workspace in `auto` shows the sidebar at once.
- The hotkey window never shows the sidebar and has no workspace actions (its menu items are
  disabled there); it is a short drop-down panel (D291).

### FR-SB-5 Layout (D277)

- Left edge of the window content, full content height, **beside** the pane area, never over
  it: the viewport gains `sidebar_w` (pt); the pane area starts at `x = sidebar_w`. Every
  pane-relative placement (result marks, actors, wanderer, search pill, banners, scrollbar, lamp
  fixture, clear fall) therefore needs no change.
- Width: default **220 pt**, range 160..400 pt (herdr 26 columns, 18..36, at the default 13 pt
  grid is about 200 pt, 140..280; widened for the paper margins, unverified against the owner's
  font size). A **resize handle** on the sidebar's right edge: 1 px rule in ink at 12% over paper,
  10 pt hit area (the divider hit width of 3.2), pointer `col-resize`; drag changes the width
  live; the PTYs of the visible panes get one resize when the drag ends (no per-frame SIGWINCH);
  double-click on the handle resets the width to `sidebar.width`. The width is per window and
  saved.
- **Collapsed** state, `sidebar.collapsed = "strip" | "hidden"`, default **`"strip"`** (herdr
  `compact`): a 40 pt strip showing one cell per workspace (its first letter in ink, or `1`..`8`
  when two names share a letter; cells at position 9 and later keep their first letter, and
  Cmd+Ctrl+9 always selects the last workspace) with the workspace's status mark (FR-SB-7) below it; click
  switches workspace; `"hidden"` gives zero width.
- **Narrow windows:** when `content_w - sidebar_w` would be below the minimum pane width plus
  20 columns, the sidebar draws collapsed (not saved as the user's choice); it expands again when
  the window is wide enough.
- **Title strip:** the transparent title bar (3.9) keeps the native traffic lights at top-left;
  the sidebar's paper runs under the strip, and its first row starts below the strip
  (`title_inset`), like Finder and VS Code. The window title text is centred over the pane area.
- **Tab bar (D297):** hidden in a window while its sidebar is expanded, **also when
  `window.tab_bar = "always"`** (`SPEC.md:1056`, section 7 schema) - the expanded sidebar lists
  the tabs, as vertical-tab UIs do (Warp hides its horizontal bar while vertical tabs are on).
  While the sidebar is collapsed or hidden, `window.tab_bar` applies unchanged, spanning the pane
  area only. The Settings row of `window.tab_bar` gets the hint "hidden while the sidebar is
  open".
- **Quick bar:** centred over the pane area, not the window (`chrome::quick_layout` takes the
  pane-area rectangle).
- **Rows:** header row (title "Workspaces" in secondary ink and a `+` button), then for each
  workspace a row, and when it is expanded one row per tab, and under a tab with 2+ panes, when
  that tab is expanded, one row per pane. Indents 0 / 12 / 24 pt. Row height
  `max(22 pt, cell_h + 6 pt)` (chrome text is the grid font, one cell per character,
  `chrome.rs:5`); 4 pt gap above each workspace row after the first. A vertical scroll offset
  when rows overflow (wheel and trackpad, no scrollbar beyond the 3.9 overlay style); only rows in
  view are emitted as chrome items.
- **Hit targets:** a row is clickable over its full width and height (>= 22 pt);
  `+` / close buttons 18 x 18 pt drawn, 22 x 22 pt hit; the disclosure triangle 16 pt drawn,
  whole indent area hit.
- **Font zoom** (Cmd+= / Cmd+-, FR-CFG-4) scales the sidebar text with the grid; the width in
  points is unchanged; labels are truncated by `ChromeText`'s own ellipsis rule (characters past
  `max_cols` are dropped and the last visible one becomes an ellipsis, `render/src/window.rs`).

### FR-SB-6 Look (D278, D296; Amendment 1 recomputed every ratio)

- Drawn in the chrome layer like the tab bar (no new window, no AppKit view for drawing, **no
  renderer change**): paper of the theme (`#EADBD0` lamp, `#EFE6D6` daylight), labels in
  `INK_BLACK` `#1A1210`, status marks in the palette inks below. A thin rule (FR-SB-5 handle)
  separates it from the pane sheet.
- **Lighting (D296, owner 2026-11-20: "Lampa onlara da tesir etsin").** Every sidebar and tab-bar
  item - paper, pills, labels, marks - is **always drawn lit** (`ChromeRect.lit = true`,
  `ChromeText.lit = true`), with the same light falloff as the terminal text, under every gate
  level and lamp model, `"mock"` included. The chrome shader multiplies each lit colour by the
  lamp light with the sheet's floor (`render/src/window.rs:82-85`, `:100-:101`; SPEC 3.9); there
  is no per-element floor and no renderer change. The only sheet floor is **0.6002**, which exists
  with `lamp.bottom.gates = "strict"` (or a user floor of at least 0.6002); uniform light (plain
  mode, daylight with the lamp off, `light = 1`) is above it everywhere. The default `"mock"`
  level (`BottomGates::Mock`, `model/look.rs:106-116`, default `:109-110`), `"midway"` (measured
  floor **0.3206**, `model/look.rs:980-982`, `MIDWAY_GATES` at `:1003`; `docs/STACK.md:1103-1106`)
  and the fan model (`model/look.rs:985-987`) have **no floor** (`SPEC.md:2100`; the floor
  derivation is `model/look.rs:976-988`, strict 0.6002 at `:979`). `"midway"` is therefore a
  no-floor case under D296 (0.3206 < 0.6002). A user floor (`--lamp-floor F`, `cli.rs:224`, or
  `lamp.bottom.floor`, `schema.rs:1299`) overrides the level's floor. Lit chrome text follows the
  lamp falloff down to the sheet floor (`shaders/chrome.wgsl:58-62`), and `floored`
  (`shaders/pass_b.wgsl:246-256`) returns the light unchanged when the floor is 0, so under
  `"mock"` and the fan model there is no lower bound, which is exactly the owner-accepted deviation (D296).
  - **Where a floor of at least 0.6002 exists** (`"strict"`, uniform light): WCAG AA is the
    target - 4.5:1 for text, 3:1 for dots and other marks - and the "lit at floor 0.6002" values
    below are the worst case.
  - **Where there is no floor** (`"mock"`, `"midway"` below 0.6002, fan model): contrast in the
    dark corners is **not guaranteed**, by the owner's choice; the sidebar and the tab bar darken
    there like the terminal text (towards the mock's corner value of about 2.5:1 for full ink,
    SPEC 3.11). This is an accepted deviation (D296).
- **Rows:** plain rows on the sidebar paper (x 1.0); hover as a pill at paper x **0.88** and the
  selected row (= the active workspace / the shown tab / the focused pane) as a lifted pill at
  paper x **0.85** - the tab bar's hover and active factors (`chrome.rs:176-184`); primary
  labels full ink; secondary text (cwd basename, elapsed time, header) at ink density **0.92**
  (straight alpha over the pill), never the tab bar's 60%. These inks and densities raise the
  contrast at every light level, with or without a floor.
- **Contrast** (WCAG formula from the colour values; ink and paper lit by the same light, as the
  chrome shader does; alpha blended in linear light; flicker frozen at 1.0 as in T-CONTRAST;
  computed 2026-11-20, recomputed by T-SB-CONTRAST from the model). Worst background = the
  selected pill (x 0.85). Values are "lit at floor 0.6002" (`"strict"`; uniform light is higher).

  | Element | Colour | Lamp, row x 1.0 | Lamp, hover x 0.88 | Lamp, selected x 0.85 | Daylight, selected x 0.85 | `"mock"`, `"midway"` < 0.6002, fan | Target (with a floor) | Met |
  |---|---|---|---|---|---|---|---|---|
  | Primary label | `#1A1210` | 8.98 | 8.02 | 7.78 | 8.44 | no floor, owner-accepted | text 4.5:1 | yes |
  | Secondary text, density 0.92 | ink over paper | 5.48 | 5.13 | 5.04 | 5.29 | no floor, owner-accepted | text 4.5:1 | yes |
  | (rejected) secondary at 0.86 | ink over paper | 4.24 | 4.04 | 3.99 | 4.13 | - | text 4.5:1 | no |
  | Exit status text and failure square | `#8A2216` (palette red) | 5.43 | 4.84 | 4.70 | 5.10 | no floor, owner-accepted | text 4.5:1 | yes |
  | OK dot | `#2E4A20` (palette green) | 5.82 | 5.20 | 5.04 | 5.47 | no floor, owner-accepted | non-text 3:1 | yes |
  | Running ring | `#24406E` (palette blue) | 6.00 | 5.36 | 5.20 | 5.64 | no floor, owner-accepted | non-text 3:1 | yes |
  | Bell badge | `#6A4A12` (palette yellow) | 4.96 | 4.43 | 4.29 | 4.66 | no floor, owner-accepted | non-text 3:1 | yes |
  | `!` in the badge | paper colour on `#6A4A12` | 4.96 | - | - | 5.39 | no floor, owner-accepted | non-text 3:1 | yes |
  | Unseen dot | `#1A1210` | 8.98 | 8.02 | 7.78 | 8.44 | no floor, owner-accepted | non-text 3:1 | yes |

  Minimum secondary density for 4.5:1 at the floor: 0.875 (row), 0.889 (hover), 0.893
  (selected) on lamp paper; 0.92 leaves a margin. **With a floor of at least 0.6002 every state
  meets 4.5:1 (text) / 3:1 (non-text).** Without a floor no state is guaranteed (owner-accepted,
  D296).
- **`window.desk_margin` > 0** (the 1.0 dark desk-margin chrome): it does **not exist in the code
  today** (no `#15100E` / `#2A211D` / `#E6DAC6` in `crates/` or `shaders/`); it is new work in
  WP-SB5 and is also drawn lit (D296). Values: desk panel `#15100E`
  with cream labels `#E6DAC6`, selected pill `#2A211D`; status colours fail `#F08A78` (lighter
  than the `#E06C5A` first proposed, which measures 4.01 on the desk and 3.56 on the pill lit at
  the floor), OK `#8FB573`, running `#8AA9D6`, bell `#D9B45A`; secondary cream at 60% opacity.
  Lit at floor 0.6002, desk / selected pill: cream 8.93 / 7.94, fail 5.22 / 4.64, OK 5.45 /
  4.85, running 5.28 / 4.70, bell 6.35 / 5.65, secondary cream 5.76 on the desk. No floor:
  owner-accepted.
- **Tab bar AA fix (D295, owner request 2026-11-20, built in WP-SB5).** Measured today on the
  inactive pill (x 0.92) lit at the 0.6002 floor: activity dot `AMBER` `#E8B45A` 1.29:1; bell dot
  `RED` `#C2573B` 2.79:1; inactive labels at 60% ink density 2.12:1. New values, same pill
  factors (0.85 / 0.88 / 0.92), always lit like the sidebar (D296):

  | Tab bar element | New value | Inactive x 0.92, lit at floor 0.6002 | Hover x 0.88, lit at floor | `"mock"`, `"midway"` < 0.6002, fan | Target (with a floor) |
  |---|---|---|---|---|---|
  | Activity dot | `#6A4A12` (palette yellow) | 4.60 | 4.43 | no floor, owner-accepted | non-text 3:1 |
  | Bell dot | `#8A2216` (palette red) | 5.04 | 4.84 | no floor, owner-accepted | non-text 3:1 |
  | Inactive label | ink density **0.92** (was 0.60) | 5.25 | 5.13 | no floor, owner-accepted | text 4.5:1 |
  | Active label (x 0.85) | full ink, bold face (`ChromeText` bold) | 7.78 | - | no floor, owner-accepted | text 4.5:1 |

  Lamp paper shown; daylight is higher in every cell. The active tab stays distinct by its darker
  pill and the bold label, since the label density no longer separates them. `chrome::AMBER` and
  `chrome::RED` stay for any other user that needs them (none in the sidebar).
- **Plain mode:** uniform light 1.0 (above the floor everywhere, so the AA targets hold); colours
  unchanged.
- **Increase Contrast:** secondary text at full ink, the selected row also gets a 1 px ink
  outline, the handle rule at 40% ink, hover tint off.
- **Reduce Motion and in general (D278):** no animation at all - expand, collapse, show, hide,
  reorder and switch are instant (VS Code behaviour; also avoids a PTY resize per animation frame).
  Nothing in the sidebar ever animates, so Reduce Motion changes nothing here.
- Shapes are chrome rounded rectangles and text only (no font symbol glyphs, which the grid font
  may lack): ring = two concentric circles; dot = circle; square = rounded square (radius 1.5 pt).

### FR-SB-7 Status marks (D279, D280, D281, D294; owner SB-Q4 "standard", 2026-11-20)

Per pane, from events only (never guessed, D197 spirit).

**Running source (D294, defined here, reused by the cats' D270).** `PromptMark` cannot carry the
running state: the engine drops it when `shell_integration.prompt_marks` is off and de-duplicates
it for redrawn prompts (`engine.rs:1729-1759`). WP-SB3 therefore adds a dedicated, **ungated**
engine event `TermEvent::CommandRunning { running: bool }`: `true` on every OSC 133 `C`; `false`
on an `A` that clears a pending `C` (the command ended without a `D`) and on `D`. It is emitted
before the marks gate, like `CommandFinished` (`engine.rs:1721`), and never de-duplicated. The
app keeps `Pane.running_since: Option<Instant>` (set on `true`, cleared on `false` and on child
exit). The sidebar lands before the M10 cats, so this event and field are introduced here and
the cats' D270 reuses them unchanged (the cat spec's D270 text says the same: "defined by the
sidebar's D294, reused").

| State | Source | Shown on the pane row | Clears when |
|---|---|---|---|
| Running | `CommandRunning { running: true }` (OSC 133 `C`) | blue **ring** (7 pt) + elapsed time right-aligned in secondary ink | `CommandRunning { running: false }` (`D`, or an `A` clearing a pending `C`), child exit |
| Last result OK | `CommandFinished` with `ran` (qualifying `D`, D197), `classify` = OK | small green **dot** (5 pt) | the next `C` (a new command) |
| Last result failed | `CommandFinished` with `ran`, `classify` = failure | red rounded **square** (7 pt) + exit status text in red right-aligned (e.g. `1`, `127`) | the next `C` |
| No result | `D` with 130, 146, 148 or no status (D198) | nothing | - |
| Bell (attention) | `Bell` while the pane is unseen | ochre **badge** with `!` (9 pt), replaces the left mark | the pane is seen |
| Unseen activity | output while unseen | 4 pt ink **dot** at the row's right end (left of the elapsed/exit text) | the pane is seen |

- **Priority of the left mark (D279):** bell > running > failed > OK > none. Shapes differ as
  well as colours (no state is told by colour alone, WCAG 1.4.1).
- **Aggregation (D279):** a tab row shows the highest-priority mark of its panes; a workspace
  row and its strip cell show the highest of its tabs. On tab and workspace rows a result (OK /
  failed) counts **only while unseen** (herdr `done`), so an old, seen failure does not keep a
  workspace red; the unseen dot shows when any pane below is unseen-active. Running counts always.
- **Seen (D281):** a pane is seen while it is in the shown tab of the active workspace of a
  window that is key, not minimised and not occluded (the crate takes `SetWindowKey` and
  `SetWindowVisible` separately: "seen" needs both, the elapsed-text deadline needs only visible).
  Becoming seen clears its bell and unseen
  flags and its unseen-result flag (Warp: "cleared when you focus the pane"; herdr: "focusing the
  tab marks it seen"). `Tab.activity` / `Tab.bell` (today's background-tab flags) become derived
  from the pane flags, and `Window::mark`'s `i == active` test becomes "tab shown and window
  seen", so a tab in a hidden workspace counts as background (today it would not exist).
- **Elapsed time (D280):** from the pane's `running_since` (`Instant` at `C`); formats `5s`,
  `59s`, `1m`, `59m`, `1h05`, `25h`; the text changes every second for the first minute, then
  every minute. The window keeps **one** deadline: the earliest next text change among rows that
  are **in view** in an **expanded, visible** sidebar of a window that is not occluded; it feeds
  the app's earliest-deadline wake-up (no repeating timer). Collapsed strip, hidden sidebar,
  occluded or minimised window, or no running command in view: no deadline at all.
- Without shell integration in a pane (no OSC 133 seen): no running, no result; bell and unseen
  activity still work.
- **Detail level (owner SB-Q4: "standard"):** pane rows show the label and, in secondary ink, the
  cwd basename; tab and workspace rows show the label only; running time and exit status as in
  the table. `sidebar.detail = "minimal"` (marks only, no elapsed, no exit status text) stays as a
  user option. The "rich" level (git branch, process name line) is dropped.
- No agent names, no agent rows, no per-agent lists anywhere (1.2).

### FR-SB-8 Mouse: click, double-click, buttons (D282, D284, D285)

- **Click** on a workspace row: switch to it (its remembered tab and pane get the focus). On a
  tab row: switch to its workspace if needed and show the tab. On a pane row: show its tab and
  focus the pane. Keyboard focus returns to the terminal (VS Code single-click opens). The lamp
  follows the newly focused pane with today's tab-switch rules (D245: no sweep for a hidden-tab
  switch).
- Click on the disclosure triangle: expand / collapse without switching.
- **Double-click** on a workspace, tab or pane label: inline rename (FR-SB-9). Double-click on
  empty sidebar space: new workspace.
- **`+` in the header:** new workspace (FR-SB-2). **`+` on a hovered workspace row:** new tab
  in that workspace. **Close `x`** on a hovered row (right end, replacing the elapsed/exit text
  while hovered): close that workspace / tab / pane with the FR-SB-2 confirmation.
- **Middle-click** on a row: close it (browser and VS Code tab convention), same confirmation.
- **Context menu** (right-click or Ctrl-click; native, through the existing `muda` context menu
  path, `menu_glue.rs`):
  - workspace: New Tab, Rename..., Move Up, Move Down, Move to New Window, Close Workspace;
  - tab: New Tab, Split Right, Split Down, Rename..., Move to Workspace > (list + "New
    Workspace"), Close Tab;
  - pane: Split Right, Split Down, Zoom, Rename..., Move to New Tab, Move to Workspace > (list),
    Close Pane;
  - empty space: New Workspace, Hide Sidebar.
  "Split Right / Down" on a tab splits that tab's focused pane; on a pane, that pane; the new
  pane inherits the cwd (today's `split`). "Move to New Window" uses the existing
  `move_tab_to_new_window` path per tab, creating one workspace there.
- Option+click on the sidebar is a plain click: the lamp carry (3.3.1) never starts on the
  sidebar.

### FR-SB-9 Inline rename (D285)

- An edit field replaces the label in place: the current name selected, typed text through the
  window's normal text input path, including IME preedit and commit (`win/ime.rs`); Enter
  confirms, Esc cancels, clicking elsewhere confirms (VS Code / Warp). Cmd+A, Cmd+C, Cmd+V,
  Left/Right, Backspace, Delete, Home/End work inside it; paste is sanitised like a rename
  (no control characters, length cap). While the field is open, keys never reach the PTY.
- The same editor serves FR-TAB-1's double-click rename on the tab bar (not built today).

### FR-SB-10 Drag and drop (D283; owner SB-Q3, 2026-11-20)

- Drag starts after 4 pt of movement with the button down; a 2 pt ink insertion line shows the
  drop position; Esc cancels; dropping outside the sidebar cancels (no tear-off to a new window
  from the sidebar).
- **Workspace rows:** reorder among workspaces.
- **Tab rows:** reorder within a workspace, or drop into another workspace (onto its row: at its
  end; between its tabs: at that position).
- **Pane rows (allowed within the window, also into another workspace):** drop onto a tab row: the pane leaves
  its split tree (the tree re-balances as on close, the PTY keeps running) and is added to the
  target tab as a split to the right of that tab's focused pane, refused with the "too small" /
  "at most" notice when it does not fit; drop between tab rows: becomes a new tab there. The
  pane keeps its process, scrollback and name. New model op `Window::move_pane(pane, target)`.
- Never across windows (each window owns its pane slots, `win/panes.rs`; out of scope).

### FR-SB-11 Keyboard (D286, D287)

New bindable actions and default chords (all checked against `keys.rs:364-432`: none is bound
today; system-wide macOS uses of these chords are unverified):

| Action | Default | Notes |
|---|---|---|
| `toggle_sidebar` | **Cmd+B** | VS Code; herdr prefix+b. View menu "Show Sidebar" (checked). |
| `focus_sidebar` | **Cmd+Shift+E** | VS Code "Show Explorer"; shows the sidebar if hidden; again returns focus to the terminal. |
| `new_workspace` | **Cmd+Shift+N** | herdr prefix+shift+n. |
| `close_workspace` | none (bindable) | Menu item; Cmd+W chain already reaches it. |
| `rename_workspace` | none (bindable) | Menu item; opens the inline editor (shows the sidebar if hidden). |
| `next_workspace` / `previous_workspace` | **Cmd+Ctrl+]** / **Cmd+Ctrl+[** | Parallel to Cmd+Shift+] / [ for tabs and Cmd+] / [ for panes. |
| `goto_workspace_1..8`, `last_workspace` | **Cmd+Ctrl+1..8**, **Cmd+Ctrl+9** | Parallel to Cmd+1..8 / Cmd+9 for tabs. |

- Chords resolve by physical key like every Inkterm shortcut (commit `7b71b4e`); the new chords
  join the layout table tests (US, Azerbaijani, Turkish-Q, Russian) and the
  `--list-actions` output; the shortcut recorder of the Settings window accepts them.
- **Sidebar focus mode (D287)** (VS Code explorer keys; herdr navigate mode): while the sidebar
  has the keyboard focus, these keys act on it and never reach the PTY: Up/Down move the
  selection; Left collapses or moves to the parent, Right expands or moves to the first child;
  Home/End first/last row; Enter or Space activates (as a click) and returns focus to the
  terminal; Esc returns focus without change; F2 renames; Cmd+Backspace closes (with
  confirmation); Cmd+Opt+Up/Down moves the selected workspace or tab up/down; typing a letter
  jumps to the next row starting with it. Every other app shortcut works as usual (Cmd+T,
  Cmd+D ...) and acts on the selected row's tab/pane where that makes sense, else on the focused
  pane. A click into a pane leaves focus mode. The selection is drawn as a 1.5 pt ink outline
  around the row (focus ring), distinct from the "selected" pill.
- While the sidebar has focus the terminal cursor shows as unfocused (today's unfocused-window
  cursor) and the lamp stays where it is.

### FR-SB-12 Accessibility (D288)

- VoiceOver: a transparent native `NSView` subclass (`define_class!`, the `settings/classes.rs`
  pattern) laid over the sidebar rect, returning `nil` from `hitTest:` so all mouse input still
  goes to the winit view, exposes role `AXOutline` with `AXRow` children (label = row label plus
  the state in words: "running 2 minutes", "failed, exit 1", "bell", "new output"), disclosure
  state, selection, and the actions press, rename (AXShowMenu opens the context menu). Focus mode
  moves the accessibility focus with the selection.
- This is the first VoiceOver surface of the terminal window (Q7 default "no VoiceOver in v1"
  is unchanged for the terminal grid). WP-SB11 starts with a spike; if the overlay cannot be
  attached without breaking winit's view, the spike result goes to the coordinator and
  FR-SB-12 moves to a later milestone (the rest does not depend on it).
- Hit targets, contrast and no-colour-only rules: FR-SB-5, FR-SB-6, FR-SB-7.

### FR-SB-13 Configuration and Settings (D289)

```toml
[sidebar]
# mode = "auto"          # "auto" (shown with 2+ workspaces), "always", "never"
# collapsed = "strip"    # what Cmd+B collapses to: "strip" (40 pt status rail) or "hidden"
# width = 220            # points, 160..400; dragging the edge changes the window's own width
# detail = "standard"    # "standard" or "minimal" (marks only)
# elapsed = true         # running time beside running commands
```

- Applies live (FR-CFG-1). Out-of-range `width` clamps with a diagnostic; unknown strings are
  schema errors (last good config stays).
- Profiles (`[profiles.*]`) cannot override `[sidebar]` (window-level, like `[window]` keys;
  the builder confirms how the schema marks window-only tables - unverified).
- Settings window (FR-SET-2), section **General**, new group "Sidebar" after the tab bar row:
  "Show sidebar" (popup Auto / Always / Never, `sidebar.mode`), "Collapse to" (Strip / Hidden),
  "Width" (slider 160..400 pt), "Detail" (Standard / Minimal), "Show running time"
  (toggle, dimmed when Detail is Minimal). The new actions appear in the shortcut list.
  `set_every_key_is_placed` covers the five keys.

### FR-SB-14 Coexistence (D291)

- **Result marks** (top-right band of each pane) and **corner actors** (bottom-right of the
  focused pane) are pane-relative and the sidebar is beside the panes, so they never overlap; no
  change to their code beyond the shifted pane origin (T-SB-COEXIST checks it).
- **Wanderer** enters and leaves through the pane's right edge, scissored to the sheet: no
  overlap. **Clear fall:** scissored per sheet: no overlap.
- **Lamp:** the fixture stays under the cursor column of the focused pane; the light field spans
  the window as today; the sidebar's floor (FR-SB-6) keeps it legible. The lamp carry never
  starts on the sidebar.
- **Hotkey window:** sidebar never shown, workspace actions disabled (FR-SB-4).
- **Settings window:** separate native window; Cmd+B and the workspace chords do nothing while it
  is key (`KeyWindow::Settings`).
- **Multi-window:** each window has its own workspaces, sidebar state and width; a new window
  starts with one workspace and the config's sidebar settings (no inheritance from the key
  window). "New Inkterm Tab at Folder" and IPC `new_window` are unchanged (a new tab goes to the
  active workspace of the key window).
- **Notifications (FR-SH-2):** a pane in a hidden workspace is not focused, so its long commands
  notify as for background tabs today (`notify.rs:113` uses `pane_focused && window_key`).
- **Visual bell pulse:** whole scene, sidebar included (unchanged rule).
- **Native fullscreen:** unchanged; the sidebar is part of the content.

### FR-SB-15 Cost (D290)

- **Idle:** with the sidebar shown, nothing running and lamp flicker **off** (`--no-flicker`,
  the condition of the SPEC 9 "0 frames" idle row), 0 frames and no timer; with flicker on the
  window draws its flicker frames as today (about 11 fps by D263) and the sidebar adds none. A status change produces at most one frame, and only when it changes a
  row in view (the row model is compared before the chrome is marked dirty). Output in a pane
  marks its unseen flag once (the flag write returns `false` when already set, as
  `Window::mark` does), so streaming output in a hidden pane causes **one** sidebar frame, not
  one per chunk.
- **Running command:** at most 60 sidebar frames in its first minute and 1 per minute after,
  per window, only under the FR-SB-7 conditions (D280).
- **CPU gate (`bench-sidebar`, release, hidden, `--no-flicker`):** 3 workspaces, sidebar expanded, one pane
  running `sleep 120` with OSC 133 marks: whole-window CPU over 60 s (after the first minute)
  minus a baseline with the sidebar hidden, median of 5 rounds, **<= 0.3% of one core** (hard);
  frame count over that minute <= 2 (hard).
- **Sidebar frame CPU:** building the sidebar chrome (200 rows in the model, 40 in view)
  <= 0.10 ms per frame at 2x (tight loop).
- **Memory gate (D264 protocol):** phys_footprint of 3 workspaces x 2 tabs x 1 pane with the
  sidebar shown, minus the same with it hidden: <= 2 MB (median of 5).
- No new threads, no polling of processes or files.

---

## 5. Tests (suite T-SB)

| Test | Where / stage | Checks |
|---|---|---|
| T-SB-MODEL | `layout/tests.rs` / `test` | Space create (after active, cwd follow), rename (sanitise, empty = auto), reorder, move tab within and across spaces, `move_pane` (re-balance, target split, new tab, refusals at 16 per tab and 64 per window), close cascade (pane -> tab -> space -> window), focus after close, tab ops scoped to the active space, `Window::mark` for hidden spaces. Proptest: random op sequences keep every invariant (each tab in exactly one space, active indices valid, pane counts within limits). |
| T-SB-SESSION | `layout/session.rs` tests / `test` | Round trip; an old v1 file (fixture without `spaces`) loads as one space; a new file parsed by a copy of the old `WindowState` struct keeps all tabs; repair of bad index lists; limits applied on load. |
| T-SB-STATUS | new `sidebar.rs` unit tests / `test` | State machine per pane on a fake clock: `CommandRunning` true -> running (also with `shell_integration.prompt_marks = false`), D;0 -> OK, D;1 -> failed + `1`, 130 -> none, A without C -> no result, bell and output while unseen, seen clears, priority and aggregation rules, unseen-only results on aggregates, elapsed formatting and the next-change deadline (none when collapsed / hidden / occluded / not in view). |
| T-SB-PTY `sidebar_pty_real` | `test` (real PTY, the `mark_pty_real` pattern) | `CommandRunning` arrives with prompt marks on and off; a `cd` emits `Cwd` and the automatic workspace name follows; zsh, `/bin/bash` 3.2 and, when installed, Homebrew bash and fish with the shipped integration: `sleep 1` shows running then OK; `false` -> failed `1`; Ctrl+C -> none; empty Enter -> no change; output from `yes | head -1000` while unseen sets the unseen flag once. |
| T-SB-LAYOUT | `layout/tests.rs` / `test` | Pane area starts at `sidebar_w` at scales 1, 1.5, 2, 3; handle hit area; strip width; auto-collapse on narrow windows; tab bar hidden while expanded; quick bar centred on the pane area; title strip rows start below `title_inset`. |
| T-SB-HIT | `sidebar.rs` / `test` | Row, disclosure, `+`, close and handle hit tests; drag insertion positions; scroll offset. |
| T-SB-KEYS | `shortcuts.rs`, `inkterm-config/src/keys.rs` tests / `test` | New defaults present, no duplicate default chord, all new chords resolve on US, Azerbaijani, Turkish-Q and Russian layouts; focus-mode keys never reach the PTY; app shortcuts still work in focus mode. |
| T-SB-CONFIG | `inkterm-config` / `test` | Schema, defaults, clamping, `set_every_key_is_placed`, the default-file snapshot. |
| T-SB-CONTRAST | `test` | Recomputes every FR-SB-6 ratio from the model (lamp, daylight, plain, desk-margin dark styling, Increase Contrast, selected and hover rows) and the tab bar's D295 values. With a floor of at least 0.6002 (`"strict"`, plain mode, daylight with the lamp off) it asserts the AA targets, failing below 4.5:1 (text) / 3:1 (non-text). In the no-floor cases (`"mock"`, `"midway"` below 0.6002, fan model) it asserts only that every sidebar and tab-bar item is drawn lit (`lit = true`) with the same light as the terminal text, and no ratio (D296, owner-accepted). |
| T-GOLD `sb_lamp`, `sb_strict`, `sb_day`, `sb_plain`, `sb_desk`, `sb_ic`, `sb_strip`, `tabbar_aa` | `t_sidebar.rs` / `test` | Real GPU path renders of a fixed scene (3 workspaces, one expanded with 3 tabs, one split tab with 2 panes, every state shown) at 1x and 2x, cropped to the sidebar, each <= 300 KiB; accepted only after the coordinator's render check against an approved mock. |
| T-SB-COEXIST | `t_sidebar.rs` / `test` | With the sidebar expanded: the result-mark box, the actor box and the wanderer box of the focused pane lie inside the pane sheet and outside the sidebar rect. |
| T-SB-NOAGENTS | `sidebar.rs` / `test` | The row model has exactly three row kinds (workspace, tab, pane); no row or string derived from a process list of agent names (guards 1.2). |
| T-SB-E2E `sidebar_e2e` | `crates/inkterm-app/tests/sidebar_e2e.rs` / `e2e-sidebar` | Real binary hidden (`--bench-hidden --no-flicker`), cargo feature `e2e-hooks`, hook `INKTERM_SIDEBAR_E2E`, temp HOME and TMPDIR: creates 3 workspaces through the real action dispatch, runs `true` / `false` / `sleep 3` with OSC 133 in real PTYs, reports row states to stderr (running, OK, failed `1`), switches workspaces, confirms 0 frames over 5 s idle with the sidebar shown (flicker off), quits, relaunches and finds the 3 workspaces and names restored. |
| T-SB-A11Y | `settings_e2e`-style offscreen window / `e2e-sidebar` | The overlay exposes `AXOutline` with the expected rows and state strings; `hitTest:` returns nil (mouse reaches the winit view). Present only when WP-SB11 lands. |
| T-BENCH `sb_cpu`, `sb_mem` | `crates/inkterm-app/tests/sidebar_cpu.rs` / `bench-sidebar` | FR-SB-15 CPU, frame-count and memory gates (D264 protocol). |
| hook guard | `tests/hook_guard.rs` / `test`, `wanderer-hook-guard` | A default (and release) build has no `INKTERM_SIDEBAR_E2E` string. |
| single-pane guard | `single-pane-guard` | Unchanged: no new `inkterm-render` feature; the guard stays green. |

---

## 6. Work packages

Process: a **Haiku** developer writes the code of one package; a **Sonnet** agent reviews it,
runs the tests and `just ci` (fast after each package, `full` before the milestone closes); the
**Opus** coordinator decides every gap and reviews the diff against this spec. Each package ends
with its listed tests passing and `just ci fast` green; a package touching the window ends with a
render check. One package per commit; no package starts before the previous one is reviewed.
(Amendment 1: the config skeleton moved ahead of the drawing work, so the packages after
WP-SB3 are renumbered; the owner's tab-bar AA fix, asked for "in WP-SB4", is in the drawing
package, now WP-SB5.)

1. **WP-SB1 Model (a real refactor).** `layout/space.rs` (`Space`, `SpaceId`); `Window` with
   spaces; every caller listed in FR-SB-1 updated to "active workspace" or "every tab";
   `move_tab` across spaces, `move_pane`, naming rules; the pane limits at all sites:
   `layout/model.rs:282`, `:302`, `:310`, `layout/window.rs:317` (`Workspace::split`), `:368`
   (`move_tab` into a window), `layout/session.rs:217`, the notice `win/panes.rs:440-445`; the
   session cap `layout/session.rs:27` (256) unchanged; `close.rs` `Scope::Workspace`. No UI.
   Tests: T-SB-MODEL, the existing layout tests adjusted.
2. **WP-SB2 Session.** Additive fields, repair, both-way compatibility, `active_tab` kept a valid
   flat index (downgrade safety); `session_glue.rs` capture/restore of spaces, pane names and
   sidebar state. Tests: T-SB-SESSION.
3. **WP-SB3 Engine event and status tracker.** `TermEvent::CommandRunning { running }` in
   `inkterm-term` (`types.rs`, emitted in `engine.rs` before the marks gate, D294);
   `Pane.running_since`; `win/events.rs:127-130` handles `Cwd` (pane cwd, automatic names) and
   `CommandRunning`; pure `crates/inkterm-app/src/sidebar.rs` part 1: per-pane status, seen
   logic, priority, aggregation, elapsed format and deadline; `Window::mark` change. Tests:
   T-SB-STATUS, T-SB-PTY, engine unit tests of the new event (gate off, redrawn prompt, `A`
   clearing a pending `C`).
4. **WP-SB4 Config skeleton.** `[sidebar]` in `inkterm-config/src/schema.rs` with defaults,
   ranges and the named constants (220 pt, 160..400, strip 40 pt, row height rule, factors 1.0 /
   0.88 / 0.85, density 0.92), `config_bridge.rs` into the window options, the default-file
   snapshot, live apply and the per-window override reset. No Settings rows yet (WP-SB9), so
   drawing and mouse work run against real config values. Tests: T-SB-CONFIG minus the Settings
   placement check (its rows are `FILE_ONLY` until WP-SB9, if the placement test needs that).
5. **WP-SB5 Layout and drawing.** Viewport `sidebar_w`, pane origin shift, `chrome::sidebar` in
   `inkterm-render/src/chrome.rs` (row items, marks, pills, handle, strip), every item drawn lit
   (D296), `win/sidebar.rs` glue, `tabbar.rs` (tab bar hide rule D297, quick bar centring, window
   title), **the tab-bar AA fix D295** (activity dot, bell dot, inactive label density, bold active
   label, always lit), the deadline into `app.rs`'s wake-up, the dirty-row comparison. Tests:
   T-SB-LAYOUT, T-SB-CONTRAST, T-GOLD, T-SB-COEXIST, T-SB-NOAGENTS. Render check by the
   coordinator before goldens are accepted.
   - **Dark tab bar is new work (verified 2026-11-20).** Today's code draws no dark-styled tab
     bar: `TabBarSpec` (`inkterm-render/src/chrome.rs:154-164`) has only `paper` and `ink`, and
     `tab_bar_chrome` always passes the paper tone and `INK_BLACK` (`inkterm-app/src/win/tabbar.rs:103-109`).
     The paper-toned bar is lit in every case (`chrome.rs:167`, `:175`, `:185`, `:189`, `:212`).
     The SPEC 1.0 dark styling (`SPEC.md:1063-1065`: `#15100E`, `#2A211D`, `#E6DAC6`) is not in
     `crates/` or `shaders/`. The `desk_margin` > 0 dark styling of FR-SB-6 (D278) is therefore
     NEW work in this package, not retained behaviour; the tab bar's dark variant is built by
     the same package, with the same lit rule (D296).
   - **Lit state to fix (verified).** The close "x" is drawn unlit (`chrome.rs:127`, `text_centred`
     passes `false`) and must be made lit under D296. The `disc()` dots (activity and bell,
     `chrome.rs:87-95`, `fill(..., false)` at `:93`) are also unlit today and must be made lit.
     T-SB-CONTRAST must assert the lit state of every dot and of the "x".
6. **WP-SB6 Mouse.** Hit testing (`model.rs` `Target::Sidebar`), click, disclosure, `+`, close,
   middle-click, resize handle, drag and drop with the insertion line (panes across workspaces in
   the window), context menus (`menu.rs`, `menu_glue.rs`), lamp-carry exclusion
   (`win/input.rs`). Tests: T-SB-HIT, model tests for drops.
   WP-SB6 also closes B-009 (cross-window tab moves, deferred as D-FIX-DEFER-B009): its live
   slot-transfer API moves tabs and their panes between windows.
7. **WP-SB7 Rename editor.** Inline field with IME (`win/ime.rs`), also wired to the tab bar's
   double-click (FR-TAB-1). Tests: unit tests of the edit model; IME commit path through the
   existing IME tests.
8. **WP-SB8 Keyboard, actions, menu.** New actions in `inkterm-config/src/keys.rs`,
   `keys::Action`, `act/workspace.rs`, `shortcuts.rs` layout table, focus mode routing in
   `win/input.rs`, menu items (File: New Workspace; Window: Next/Previous Workspace, Rename
   Workspace..., Close Workspace; View: Show Sidebar), `--list-actions`. Tests: T-SB-KEYS.
9. **WP-SB9 Settings rows.** `rows.rs` General > Sidebar group, the `window.tab_bar` hint, the
   shortcut list. Tests: `set_every_key_is_placed`, `settings_e2e`.
10. **WP-SB10 e2e, bench and ci.** `sidebar_e2e.rs` with the hook, `sidebar_cpu.rs`, justfile
    recipes `e2e-sidebar` and `bench-sidebar`, `scripts/ci/run.sh` (all four places, section 7),
    `ci.md` rows, `hook_guard.rs`, `docs/MAP.md`, `docs/TESTING.md`. Tests: T-SB-E2E, T-BENCH.
11. **WP-SB11 VoiceOver overlay (spike first).** FR-SB-12; T-SB-A11Y. Separable: if the spike
    fails, the coordinator moves it out and the milestone closes without it.

(The former WP-SB11 "rich" detail is dropped: owner SB-Q4 "standard".)

---

## 7. ci stages (`docs/specs/ci.md` 2.2 and 2.3)

New recipes `e2e-sidebar` and `bench-sidebar`. Each must be added in **all** of these places
(WP-SB10):

1. `scripts/ci/run.sh` `FULL_STAGES` (`:24`), after `e2e-mark` and `bench-mark`; otherwise
   `ci-meta` fails by 2.3 rule 1.
2. `scripts/ci/run.sh` `stage_timeout` (`:42`): 600 s and 1500 s.
3. `scripts/ci/run.sh` `stage_needs_gui` (`:66`): both, so they are SKIP with `reason=gui`
   without an Aqua session (D254).
4. `scripts/ci/run.sh` `stage_kind` (`:111`): `libtest` for both (cargo test targets).
5. `docs/specs/ci.md` 2.2 `full` table rows (below) and its estimate total; `ci.md` 5 (`:383`,
   D254) `gui` row's stage list.

Note: `scripts/ci/run.sh` and `justfile` have uncommitted edits from another work package on the
current branch; WP-SB10 rebases onto whatever lands first.


| Stage | Runs | Needs | Timeout | Estimate |
|---|---|---|---|---|
| `e2e-sidebar` | T-SB-E2E (and T-SB-A11Y when present), real binary hidden, `--no-flicker`, `e2e-hooks` | gui | 600 s | 40 s (unverified) |
| `bench-sidebar` | T-BENCH `sb_cpu` and `sb_mem`, release, hidden, `--no-flicker`, median of 5 | gui | 1500 s | 7-8 min (unverified: 5 x (60 s warm-up + 60 s measured) plus the memory protocol) |

Everything else (T-SB-MODEL ... T-GOLD, T-SB-PTY, hook guard) runs inside the existing `test`
stage (and `test-unit` of `fast` for the `src/` unit tests). Isolation (ci.md 3) applies
unchanged: temp HOME and TMPDIR keep the e2e away from the live app's session file and socket.
The new hook string goes into the `hook_guard` list. Total `full` time grows by about 8-9
minutes (unverified).

---

## 8. Decisions (rows for `docs/DEVIATIONS.md`)

| # | Section | Decision | Reason | Status |
|---|---|---|---|---|
| D271 | FR-SB-1 | A workspace is a named, ordered group of tabs inside one window; one active per window; hidden workspaces keep running like background tabs; internal type `Space` (the name `Workspace` is taken by the all-windows model); tab actions scoped to the active workspace. | herdr's model (workspace -> tab -> pane in one view); no new windows to manage. WP-SB1 is a real refactor of the `Window` tab API callers. | Owner (SB-Q1, 2026-11-20: "Pencere icinde tab qrupu (Recommended)") |
| D272 | FR-SB-2 | Pane limit 16 per tab (renderer per-frame limit) and 64 per window (memory bound), replacing 16 per window, at every site (`model.rs:282`, `:302`, `:310`; `window.rs:317`, `:368`; `session.rs:217`; notice `win/panes.rs:440-445`); the session cap 256 (`session.rs:27`) unchanged. | Several projects per window exceed 16 panes; the renderer only draws the shown tab. | Proposed: coordinator default (2026-11-20) |
| D273 | FR-SB-2 | Auto name = basename of the first pane's cwd, following it until renamed (the app starts handling `TermEvent::Cwd`, today ignored at `win/events.rs:127`); fallback `Workspace N`; rename sanitised like tab titles, empty = auto; names need not be unique; panes get an optional name override. | Workspaces are projects; herdr/WezTerm create without prompting; herdr has pane rename. | Proposed: coordinator default (2026-11-20) |
| D274 | FR-SB-2 | New workspace after the active one, active, cwd follows the focused pane; close cascade pane -> tab -> workspace -> window with `Scope::Workspace` confirmation; after close the one below, else above; window title `<workspace> - <title>` with 2+ workspaces. | herdr `new_cwd = "follow"`, `confirm_close`; mirrors tab behaviour. | Proposed: coordinator default (2026-11-20) |
| D275 | FR-SB-3 | Session stays version 1 with additive `spaces`, `active_space`, `sidebar`, pane `name`; `tabs` stays flat and `active_tab` stays a valid flat index of the shown tab (downgrade safety); old and new builds read each other's files; repair of bad indices; status never persisted. | A version bump would make older builds drop the whole session. | Proposed: coordinator default (2026-11-20) |
| D276 | FR-SB-4 | `sidebar.mode = "auto"` (shown with 2+ workspaces), Cmd+B per-window override kept in the session and cleared by a config change; never in the hotkey window. | Keeps today's single-workspace look for everyone; appears when needed; matches `window.tab_bar = "auto"`. | Owner (SB-Q2, 2026-11-20: "2 workspace olanda ozu acilsin (Recommended)") |
| D277 | FR-SB-5 | Left, beside the panes; 220 pt default, 160..400, drag handle 10 pt hit, one PTY resize at drag end, double-click resets; collapse to a 40 pt strip (or hidden); auto-collapse on narrow windows; rows below the title strip; tab bar hidden while expanded (D297); quick bar centred on the pane area; row height max(22 pt, cell_h + 6). | herdr width/compact rail, Warp resizable panel and hidden tab bar, VS Code. | Proposed: coordinator default (2026-11-20) |
| D278 | FR-SB-6 | Chrome-layer paper, no renderer change; rows x 1.0, hover pill x 0.88, selected pill x 0.85 (the tab bar factors); primary labels full ink, secondary ink density 0.92; palette status inks red `#8A2216`, green `#2E4A20`, blue `#24406E`, yellow `#6A4A12` with the FR-SB-6 ratios (worst 4.29:1 non-text, 4.70:1 text, 5.04:1 secondary, lit at the 0.6002 floor on the selected pill); dark styling for `desk_margin` > 0; plain flat; Increase Contrast outlines; no animation anywhere in the sidebar. | Paper/lamp look with WCAG AA (4.5:1 text, 3:1 non-text) wherever a floor of at least 0.6002 exists (D296); instant changes avoid PTY resize storms. | Proposed: coordinator default (2026-11-20) |
| D279 | FR-SB-7 | Pane states from events only: running (ring + elapsed), OK (dot), failed (square + exit status), bell (badge), unseen activity (dot); priority bell > running > failed > OK; aggregates take the highest and count results only while unseen; detail level "standard" ("minimal" as a user option; "rich" dropped). | Owner's status list; herdr `done`; Warp unread dot; shapes differ (no colour-only). | Coordinator default (2026-11-20); detail level owner (SB-Q4, 2026-11-20: "Standart (Recommended)") |
| D280 | FR-SB-7 | Elapsed text per second for the first minute, per minute after; one window deadline only for in-view rows of an expanded, visible, unoccluded sidebar; no repeating timer. | Zero idle cost (D263) with a useful running time. | Proposed: coordinator default (2026-11-20) |
| D281 | FR-SB-7 | Seen = shown tab of the active workspace of a key, visible window; seeing clears bell, unseen activity and unseen result; `Tab.activity/bell` derived from pane flags; hidden-workspace tabs count as background. | Warp/herdr clear-on-focus semantics. | Proposed: coordinator default (2026-11-20) |
| D282 | FR-SB-8 | Click switches/focuses and returns keyboard focus to the terminal; triangle expands only; double-click renames (empty space: new workspace); middle-click closes; Option+click never carries the lamp on the sidebar. | VS Code single-click open; browser middle-click close. | Proposed: coordinator default (2026-11-20) |
| D283 | FR-SB-10 | Drag reorders workspaces and tabs, moves tabs between workspaces, and moves panes into another tab or a new tab within the window; never across windows; 4 pt drag threshold, insertion line, Esc cancels. | Warp drags panes between groups; herdr `pane move`. | Owner (SB-Q3, 2026-11-20: "Beli, eyni pencere icinde (Recommended)") |
| D284 | FR-SB-8 | Header `+` new workspace, row `+` new tab, hover close `x`, native context menus per row kind with New Tab, Split Right/Down, Rename, Move Up/Down, Move to Workspace, Move to New Tab/Window, Zoom, Close. | Owner: create, close and open splits from the sidebar. | Proposed: coordinator default (2026-11-20) |
| D285 | FR-SB-9 | Inline rename field with IME, Enter/Esc/click-away; the same editor implements FR-TAB-1's tab-bar double-click rename (not built today). | Warp/VS Code inline rename; closes an existing gap. | Proposed: coordinator default (2026-11-20) |
| D286 | FR-SB-11 | Actions and defaults: `toggle_sidebar` Cmd+B, `focus_sidebar` Cmd+Shift+E, `new_workspace` Cmd+Shift+N, `next/previous_workspace` Cmd+Ctrl+] / [, `goto_workspace_1..8` Cmd+Ctrl+1..8, `last_workspace` Cmd+Ctrl+9, `close_workspace` and `rename_workspace` bindable without default; physical-key resolution. | VS Code and herdr keys; free in the default table; parallel to the tab and pane chords. | Proposed: coordinator default (2026-11-20); macOS system conflicts unverified |
| D287 | FR-SB-11 | Sidebar focus mode: arrows, Left/Right collapse/expand, Home/End, Enter/Space activate, Esc back, F2 rename, Cmd+Backspace close, Cmd+Opt+Up/Down move, type-to-jump; never reaches the PTY; other app shortcuts work; focus ring outline. | VS Code explorer; herdr navigate mode. | Proposed: coordinator default (2026-11-20) |
| D288 | FR-SB-12 | VoiceOver through a transparent native overlay view (`hitTest:` nil) exposing `AXOutline`/`AXRow` with state words; spike first; separable from the milestone. | First accessible surface of the terminal window without changing winit's view; Q7 unchanged for the grid. | Proposed: coordinator default (2026-11-20) |
| D289 | FR-SB-13 | `[sidebar]` keys `mode`, `collapsed`, `width`, `detail`, `elapsed`; window-level (no profile override); Settings General > Sidebar group with five rows. | One table, mainstream defaults, every key placed. | Proposed: coordinator default (2026-11-20) |
| D290 | FR-SB-15 | Idle 0 frames with flicker off (`--no-flicker`; flicker frames unchanged otherwise), no timer; one frame per visible row change; unseen flag set once; <= 60 frames in a running command's first minute then 1/min; `bench-sidebar` (with `--no-flicker`) <= 0.3% of one core and <= 2 frames per minute (hard), sidebar build <= 0.10 ms, memory delta <= 2 MB (D264). | Same discipline as D241/D263/D264. | Proposed: coordinator default (2026-11-20) |
| D291 | FR-SB-14 | Coexistence: marks, actors, wanderer, clear fall stay pane-relative beside the sidebar; hotkey window without sidebar or workspace actions; Settings window unaffected; per-window state, new windows start from config; notifications treat hidden workspaces as background. | No clash with the top-right marks or bottom-right actors by construction. | Proposed: coordinator default (2026-11-20) |
| D292 | 5, 6, 7 | Suite T-SB (model, session, status, PTY, layout, hit, keys, config, contrast, goldens, coexist, no-agents, e2e, a11y, bench); new `full` stages `e2e-sidebar` and `bench-sidebar`, added to `FULL_STAGES`, `stage_timeout`, `stage_needs_gui` (D254 gui skip) and `stage_kind` of `scripts/ci/run.sh` and to `ci.md` 2.2 and 5; both run with `--no-flicker`; hook `INKTERM_SIDEBAR_E2E` in the hook guard; work packages WP-SB1..WP-SB11 in the section 6 order (config skeleton before drawing; "rich" dropped); Haiku writes code, Sonnet reviews, tests and runs ci, the Opus coordinator decides. | Real-path e2e and gates for every requirement; ci-meta coverage (ci.md 2.3). | Proposed: coordinator default (2026-11-20) |
| D293 | 1.2 | Non-goals: no agents panel, no agent detection, no task pane, no herdr plugins, remote, server or worktrees, no drag across windows, no OSC 9/777 source in this milestone. | Owner's exclusions; keep the milestone to what replaces his herdr use. | Owner (exclusions, 2026-11-20) + coordinator (the rest) |
| D294 | FR-SB-7, 3 | New ungated engine event `TermEvent::CommandRunning { running }`: true on every OSC 133 `C`, false on an `A` that clears a pending `C` and on `D`; emitted before the `shell_integration.prompt_marks` gate and never de-duplicated; the app keeps `Pane.running_since`. Defined here (the sidebar lands before the M10 cats) and reused unchanged by the cats' D270. | `PromptMark` is gated and de-duplicated (`engine.rs:1729-1759`), so it cannot carry a running state. | Coordinator (2026-11-20) |
| D295 | FR-SB-6 | Tab bar to WCAG AA: activity dot `#6A4A12`, bell dot `#8A2216`, inactive labels at ink density 0.92, active label bold; same pill factors, always lit (D296); AA is the target where a floor of at least 0.6002 exists; built in WP-SB5. | Owner request (2026-11-20): the dot measured 1.40:1 and inactive labels 2.25:1. | Owner (2026-11-20) + coordinator values |
| D296 | FR-SB-6 | **Accepted deviation.** Sidebar and tab-bar items are always drawn lit, with the same light falloff as the terminal text, under every gate level and lamp model, `"mock"` included; no renderer change. WCAG AA (4.5:1 text, 3:1 dots and marks) is the target only where a floor of at least 0.6002 exists (`"strict"`, or uniform light: plain mode, daylight with the lamp off), and all FR-SB-6 values meet it there. Under `"mock"`, `"midway"` below 0.6002 and the fan model there is no floor, and contrast in the dark corners is not guaranteed. The darker inks and higher densities (D278, D295) stay, because they help at every light level. | Owner's wish that the lamp shade the sidebar and the tab bar like the text; `ChromeRect.lit` has no per-element floor. | Owner (2026-11-20): "Lampa onlara da tesir etsin" |
| D297 | FR-SB-5 | The tab bar is hidden while the sidebar is expanded, overriding `window.tab_bar = "always"`; `window.tab_bar` applies while the sidebar is collapsed or hidden; Settings hint on the tab bar row. | The expanded sidebar lists the tabs; vertical-tab UIs (Warp) hide the horizontal bar. | Coordinator (2026-11-20) |
| D-SB-a | FR-SB-7 | Elapsed text: `5s`, `59s` below 1 min; `1m`, `59m` below 1 h; `1h05` (HhMM) from 1 h to 24 h; `25h` (whole hours `Nh`) from 24 h. Wakeups every second in the first minute, every minute up to 24 h, hourly after. | Coordinator decision (2026-11-24); refines the elapsed rule of D280. | Coordinator-approved 2026-11-24 (taken by the inkterm-workspace crate, WP-SB1..SB3) |
| D-SB-b | FR-SB-3 | `SpaceState.active_tab` is the flat index into the window's tabs (robust to reordering); `WindowState.active_tab` stays flat for downgrade. | Robust to tab reordering; keeps the downgrade path of D275. | Coordinator-approved 2026-11-24 (taken by the inkterm-workspace crate, WP-SB1..SB3) |
| D-SB-c | FR-SB-8 | The row `+` (new tab) appears on workspace rows only, not on tab rows; the header `+` creates a workspace. | Coordinator decision (2026-11-24); separate actions for the header and the rows (D284). | Coordinator-approved 2026-11-24 (taken by the inkterm-workspace crate, WP-SB1..SB3) |
| D-SB-d | FR-SB-2 | Fallback workspace names `Workspace N`, N the lowest free number at creation, recomputed on restore (not saved); duplicate names allowed (D273). | Names are not saved, so restore recomputes them; duplicates follow D273. | Coordinator-approved 2026-11-24 (taken by the inkterm-workspace crate, WP-SB1..SB3) |
| D-SB-e | FR-SB-5 | Strip cell shows the first letter of the name; only when two names share a letter, every workspace with that letter shows its position digit 1..8 (matches Cmd+Ctrl+1..8); positions 9 and later keep the letter. | Digits match the Cmd+Ctrl+1..8 chords (D286). | Coordinator-approved 2026-11-24 (taken by the inkterm-workspace crate, WP-SB1..SB3) |
| D-SB-f | FR-SB-2 | Closing the last tab of the last workspace returns `Removal::Window`: the window closes, the model is left empty, and the app closes the window. | Coordinator decision (2026-11-24); the close cascade of D274 ends at the window. | Coordinator-approved 2026-11-24 (taken by the inkterm-workspace crate, WP-SB1..SB3) |
| D-SB-g | FR-SB-10 | `move_tab` does not change the target's shown tab. | Coordinator decision (2026-11-24). | Coordinator-approved 2026-11-24 (taken by the inkterm-workspace crate, WP-SB1..SB3) |
| D-SB-h | FR-SB-7 | `next_deadline` depends on visible and unoccluded only; 'seen' (D281) = key && visible, inputs `SetWindowKey` and `SetWindowVisible`. | Reversed during review (2026-11-24) from the earlier D281 wording. | Coordinator-approved 2026-11-24 (taken by the inkterm-workspace crate, WP-SB1..SB3) |
| D-SB-i | FR-SB-4 | Sidebar mode `never` ignores the Cmd+B override (always hidden); a narrow window draws the collapsed style without changing the saved override. | Coordinator decision (2026-11-24); keeps the saved override (D276) intact. | Coordinator-approved 2026-11-24 (taken by the inkterm-workspace crate, WP-SB1..SB3) |

---

## 9. Merge map (after the owner's approval)

- 1.1 change log: the sidebar milestone entry.
- 3.9 Chrome: a "Sidebar" bullet (FR-SB-5, FR-SB-6) and the tab bar rule "hidden while the
  sidebar is expanded, even with `always`" (D297); quick bar centred on the pane area; the tab
  bar's AA values (D295: activity dot, bell dot, inactive label density, bold active label);
  the sidebar and tab bar always lit, AA only where a floor of at least 0.6002 exists (D296,
  owner-accepted deviation; also a line in 3.11 next to the `"mock"` gate note).
- 4.2/4.7 Shell integration: `TermEvent::CommandRunning` (D294) next to `CommandFinished`.
- 3.11: one line - the sidebar never animates.
- 4.5 Windows, tabs, splits: FR-WIN-3 "Workspaces" (FR-SB-1..FR-SB-3 summary), FR-TAB-1 note that
  rename is the FR-SB-9 editor, the pane limit change (D272), FR-WIN-2 session fields (D275).
- 4.13 / `docs/specs/settings-window.md`: the General > Sidebar rows.
- 6 Default keybindings: the D286 rows.
- 7 Configuration schema: the `[sidebar]` table.
- 9 Performance budgets: the FR-SB-15 rows.
- 10 Test plan: suite T-SB; `docs/specs/ci.md` 2.2 rows and the estimate total.
- 11 Milestones: the new milestone with WP-SB1..WP-SB11 (order of section 6).
- 14 Open questions: SB-SB-Q1..SB-SB-Q4 of section 10 as answered rows Q19..Q22 (the next free
  numbers after Q18; the coordinator may renumber); Q7 note that the sidebar is the first
  VoiceOver surface.
- `docs/DEVIATIONS.md`: D271..D297; the numbering line updated to D1..D297. The cat annex's
  D270 text says that `CommandRunning` and `running_since` are defined by D294 and reused.
- `docs/MAP.md`: `layout/space.rs`, `sidebar.rs`, `win/sidebar.rs`, the tests.

---

## 10. Owner questions (all decided 2026-11-20)

| # | Question | Options offered | Owner's answer (verbatim) | Decision |
|---|---|---|---|---|
| SB-Q1 | What is a "workspace"? | (a) a named group of tabs inside one window; (b) each workspace is its own window; (c) a WezTerm-style name grouping several windows | "Pencere icinde tab qrupu (Recommended)" = (a) | D271 |
| SB-Q2 | Should the sidebar be on by default? | (a) automatic at 2+ workspaces, plus Cmd+B; (b) always on; (c) off until Cmd+B | "2 workspace olanda ozu acilsin (Recommended)" = (a) | D276 |
| SB-Q3 | Can panes be dragged between tabs and workspaces? | (a) yes, inside the same window; (b) no, workspaces and tabs only; (c) also across windows | "Beli, eyni pencere icinde (Recommended)" = (a) | D283 |
| SB-Q4 | How much status per row? | (a) standard; (b) minimal; (c) rich (git branch, program name) | "Standart (Recommended)" = (a) | D279; WP "rich" dropped |

The owner also asked (2026-11-20) that the tab bar's two contrast findings be fixed to WCAG AA
(D295). No question is open.

---

## 11. Unverified statements (collected)

- herdr: how an unnamed workspace is labelled; how often the owner uses each feature.
- Warp: whether vertical tabs are on by default; panel-specific shortcuts.
- WezTerm: default workspace name and persistence across restarts (not in the pages read).
- VS Code keys and behaviour (2.4) are from common knowledge, not re-read.
- macOS system-wide uses of Cmd+Ctrl+digits, Cmd+Ctrl+[ / ], Cmd+Shift+E, Cmd+Shift+N, Cmd+B
  (none known; the default-table check is verified).
- Whether the search pill's text input already handles IME preedit (FR-SB-9 assumes the window IME path can drive the field).
- That an overlay `NSView` with `hitTest:` nil works over winit's view for VoiceOver (WP-SB11
  spike).
- How the schema marks window-only tables that profiles cannot override.
- Default width 220 pt as an equivalent of herdr's 26 columns (depends on the owner's font size).
- The ci time estimates; the D266 auto-inject behaviour this spec assumes.
- Contrast numbers are computed from the colour values with the WCAG formula, ink and paper lit
  by the same light, straight alpha blended in linear light (python, 2026-11-20). Chrome colours
  are linear RGB with straight alpha (`render/src/window.rs`), but the shader's exact blend was
  not traced; T-SB-CONTRAST is the gate.
- That the stashed cat spec's D270 already defines `CommandRunning` the same way (relayed by the
  coordinator; the stash was not read).
- A real-shell PTY test of the status tracker and the whole app glue (WP-SB3 app part) is not written yet.
