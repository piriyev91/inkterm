# Refactor step 6: one tab model - the window's tab order and shown tab live in `inkterm-workspace` alone, the app's mirror and the second session carrier are deleted - implementation specification

Status: **draft 2, reviewed PASS 2026-12-07.** Step 6 of the 13-step migration
(`docs/specs/target-architecture.md:85`, row 6: "One tab model: `inkterm-workspace` is
authoritative; delete the app's mirror and the second session format", gain "tab and sidebar
changes in one place"; the decision page of the vault adds the runtime gain "fewer double
updates"). The owner approved step 6 on 2026-12-07 (relayed by the coordinator).
Steps 3b, 4b, 5b and 7 and later are out of scope; the session server (`crates/inkterm-mux`,
`crates/inkterm-mux-proto`, `docs/specs/session-server.md`) is not touched. Decisions
**D-R6-1..D-R6-49** (section 14). Section 21 lists the items raised for the coordinator:
**O-1..O-9 are closed** at draft 2 by the rulings D-R6-37..D-R6-45 (2026-12-07).

**Owner rule (in force from 2026-12-03): the spec decides everything before the build** (names,
paths, contents, commands, expected numbers); the developer never chooses. A point this spec does
not close is a gap: **the developer stops and reports it** (section 19.3).

Claims marked **(verified)** were checked on 2026-12-07 in `~/Documents/inkterm`, branch
`session-server`, HEAD `15be1ba` (`docs: step 5 records`), by reading the files cited or by the
read-only command named. **(spike)** = proven on 2026-12-07 in a throw-away copy of `15be1ba`
(`git archive`, outside the repository, removed afterwards; D-R6-34): both parts were written
and applied there and `cargo fmt --all -- --check`, the three `cargo clippy` runs of
`just clippy`, the release build and the app's library unit tests ran; no app was started, no
session file of the owner was read, and nothing ran in the repository except read-only commands.
**(sourced)** = taken from the step 5 record (`docs/specs/refactor-step5.md` section 17,
`target/r5-b-artifacts/`), not re-measured. **(computed)** = derived from a measured number by
the arithmetic shown. **(unverified)** = not yet run; section 15 collects those. Line numbers
are of the BASE tree; they are hints for the reviewer, not anchors: nothing in this step is
typed or searched for by hand.

Both parts are applied from patch files (D-R6-25); the patches are the normative text and are
formatted (`cargo fmt --all -- --check` is clean on both trees, spike).

---

## 0. Parts, files and order

| Part | What | Files written |
|---|---|---|
| A | Preparation on BASE logic. (1) `Model` gets accessors for everything callers read from `model.window`, and every caller outside `layout/model.rs` and `layout/space.rs` uses them (one use stays until Part B, 4.1). (2) Two characterization suites recorded from BASE logic: T-R6-TRACE (a recorded run of the tab model) and T-R6-FILE (recorded session files: what restoring them gives and what the next save writes). **No behaviour change; the mirror is still there** | the 27 files of list A below, `docs/specs/refactor-step6.md` (this spec) |
| B | The change: `Model` keeps its tabs in `store: HashMap<TabId, Tab>` with no order and no shown tab; both are read from the window's `inkterm_workspace::Sidebar`. `layout::window::Window`, `Workspace`, `TabMoved`, `sync_active`, `mirror_order`, `remove_tab_storage`, `sidebar_from_window`, `Session::capture(&Workspace, ..)` and the `hook_guard` test module are deleted. The session file is built from the windows directly | the 12 files of list B below; plus `docs/specs/refactor-step6.md` only when a D-R6 ruling was recorded after commit A |

List A (27 files; numstat in 4.3):

```
crates/inkterm-app/src/act/workspace.rs
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/layout/mod.rs
crates/inkterm-app/src/layout/model.rs
crates/inkterm-app/src/layout/session.rs
crates/inkterm-app/src/layout/session_file_tests.rs      (new)
crates/inkterm-app/src/layout/space.rs
crates/inkterm-app/src/layout/trace_tests.rs             (new)
crates/inkterm-app/src/soak.rs
crates/inkterm-app/src/win/events.rs
crates/inkterm-app/src/win/frame.rs
crates/inkterm-app/src/win/panes.rs
crates/inkterm-app/src/win/sidebar.rs
crates/inkterm-app/src/win/sidebar_e2e.rs
crates/inkterm-app/src/win/sidebar_input.rs
crates/inkterm-app/src/win/sidebar_rename.rs
crates/inkterm-app/src/win/tabbar.rs
crates/inkterm-app/tests/data/r6/session-damaged.json            (new)
crates/inkterm-app/tests/data/r6/session-damaged.resaved.json    (new)
crates/inkterm-app/tests/data/r6/session-damaged.restored.txt    (new)
crates/inkterm-app/tests/data/r6/session-legacy.json             (new)
crates/inkterm-app/tests/data/r6/session-legacy.resaved.json     (new)
crates/inkterm-app/tests/data/r6/session-legacy.restored.txt     (new)
crates/inkterm-app/tests/data/r6/session-spaces.json             (new)
crates/inkterm-app/tests/data/r6/session-spaces.restored.txt     (new)
crates/inkterm-app/tests/data/r6/trace.txt                       (new)
docs/MAP.md
```

List B (12 files; numstat in 5.9):

```
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/audit_b_tests.rs
crates/inkterm-app/src/layout/mod.rs
crates/inkterm-app/src/layout/model.rs
crates/inkterm-app/src/layout/session.rs
crates/inkterm-app/src/layout/session_file_tests.rs
crates/inkterm-app/src/layout/space.rs
crates/inkterm-app/src/layout/tests.rs
crates/inkterm-app/src/layout/window.rs
crates/inkterm-app/src/session_glue.rs
crates/inkterm-app/src/win/panes.rs
docs/MAP.md
```

Part A creates 11 files (2 source files, 9 data files in the new directory
`crates/inkterm-app/tests/data/r6/`). Part B creates, renames and deletes no file. Part B does
not change `layout/trace_tests.rs` or any file under `crates/inkterm-app/tests/data/r6/`: the
recordings made from BASE logic are the proof that the new storage behaves the same (D-R6-17).

Order (D-R6-19, the owner's rule of D-R3-83): preconditions, AC-0 capture; Part A, its fast
gates, review, commit A; Part B on the tree at commit A, its fast gates, review, commit B; then
every heavy gate once on the final tree (step 9: `caffeinate -dimsu just ci full` once, AC-10,
the wake and key checks of AC-11, the session-server check of AC-12); then the record of
section 17 as commit D (records only). Step 6 measures nothing beyond the gates of section 12
(D-R6-22).

The patches (D-R6-25): `target/r6-base-keep/r6-part-a.patch` and
`target/r6-base-keep/r6-part-b.patch`, with one sha256 manifest each (`r6-part-a.sha256`,
`r6-part-b.sha256`) that lists every file the part writes. Sections 4 and 5 describe the
contents of the patches for the reviewer; the patches are the normative text.

Not touched by any part (the list `U` of section 8, 103 paths): `crates/inkterm-workspace`,
`crates/inkterm-term`, `crates/inkterm-mux`, `crates/inkterm-mux-proto`,
`crates/inkterm-render`, `crates/inkterm-input`, `crates/inkterm-audio`,
`crates/inkterm-config`, `crates/inkterm-app/Cargo.toml`, `crates/inkterm-app/tests/it`,
`crates/inkterm-app/proptest-regressions`, every file of `crates/inkterm-app/src` that is not in
list A or list B (among them `layout/tab.rs`, `layout/tree.rs`, `layout/geom.rs`,
`layout/sidebar_drop.rs`, `win/mod.rs`, `pane.rs`, `cli.rs`, `instance.rs`, `lib.rs`,
`arch_rules.rs`, `win/key_e2e.rs`, `win/wake_e2e.rs`), `fuzz`, `Cargo.toml`, `Cargo.lock`,
`clippy.toml`, `rustfmt.toml`, `justfile`, `scripts`, `tests/tools`, `ARCHITECTURE.md`,
`docs/specs/session-server.md`, `docs/specs/target-architecture.md`, `docs/specs/sidebar.md`,
`docs/audit`, `docs/PERF.md`, `.github`, `.config/nextest.toml`.

---

## 1. Facts this spec builds on

All paths of this section are under `crates/inkterm-app/src/` unless they start with `crates/`
or `docs/`.

### 1.1 The two tab models of a window today (verified)

- `layout/model.rs:120` `pub window: Window` and `:123` `sidebar: inkterm_workspace::Sidebar`
  are both fields of `Model` (`Model::new` at `:144`). `layout/window.rs:92` `Window` is a flat
  `Vec<Tab>` with an `active` index, an id, a frame and a full-screen flag. The sidebar
  (`crates/inkterm-workspace`) holds the spaces, each with its tabs in order, the shown tab and
  the pane limits (`docs/specs/sidebar.md`, D-SB-j, lines 5, 150, 181).
- So the order of the tabs and the shown tab exist twice. `layout/space.rs` (the adapter) keeps
  the two equal by hand: `sync_active` (`space.rs:242`), `mirror_order` (`:418`),
  `remove_tab_storage` (`:395`), `Window::arrange` (`window.rs:231`), `sidebar_from_window`
  (`space.rs:77`). The test-only `assert_mirror` (`space.rs:823`) checks the equality after
  operations, and the source-text test module `hook_guard` (`space.rs:2345`) forbids call sites
  outside the adapter from changing `window.tabs`. This pair is **the app's mirror** of row 6.
- `layout/window.rs:329` `Workspace` (a list of `Window`s with tab moves between them) and
  `:322` `TabMoved` are a second, older model. No production code keeps a `Workspace` of the
  running windows; it is built only to carry windows into and out of the session file:
  `Session::capture(&Workspace, ..)` (`layout/session.rs:187`), `Restored.workspace` (`:101`),
  `restore_inner` (`:244`), `session_glue.rs:150`, `:157`, `:183`, and tests. This is what this
  spec deletes as **"the second session format"** of row 6 (D-R6-2).
- The vault page says "two session formats" (problem 5 of its list, verified). On disk there is
  one file (1.2), but it is made of two schemas: the app's (`Session`, `WindowState`,
  `TabState`, `PaneState` in `layout/session.rs`: windows, tabs, split trees, panes) and the
  workspace crate's `SpacesSession` (spaces, the active space, the sidebar state), which the
  app flattens into each window. Step 6 keeps both schemas where they are and changes no byte
  of the file; whether row 6 also meant to move the app's schema into the crate was **O-1**,
  ruled by the owner: this reading stands, the schema move is a later step (D-R6-37).
- `inkterm_workspace` already answers every question the mirror answers:
  `Workspaces::flat_tabs` (`crates/inkterm-workspace/src/space.rs:317`), `shown_tab` (`:289`),
  `tab_count` (`:301`).

### 1.2 Every on-disk format the app writes or reads for tabs and sessions (verified)

- **One file: `~/Library/Application Support/Inkterm/session.json`** (`layout/session.rs:440`
  `default_path`), `SESSION_VERSION = 1` (`:27`), written atomically with mode 0600 in a 0700
  directory (`write_atomic`, `:447`; `save` `:401`, `load` `:407`). The schema is `Session`,
  `WindowState`, `TabState`, `PaneState` (`:39`..`:100`); the spaces are flattened into each
  window (`#[serde(flatten)] spaces`, `:55`).
- **The shape written before spaces existed** (builds before commit `13fab64`, 2026-11-25): the
  same file without the keys `spaces`, `active_space`, `sidebar` and without a pane `name`. The
  current code reads it (missing keys default) and builds one space per window.
- The configuration file (toml), `NSUserDefaults`, and the IPC socket are not tab or session
  formats and are not read or written by any code this step changes.
- A session file is written only when `session_enabled` holds (`app.rs:2579`); an automation
  run (`instance.rs:284` `is_automation`) never writes one, and `--bench-hidden` requires
  `--exit-after` (`cli.rs:795`). So no hidden real-binary run of the test suites writes or reads
  a session file, and the `e2e-reopen` stage does not cover session files. **No existing test
  drives a session restore through the real binary** (O-3, ruled D-R6-39: library proof plus
  an owner check before the next install).
- The glue between the file and the windows: `app.rs:716`, `:736`, `:1196`, `:2571`, `:2584`;
  `win/panes.rs:1290` (`session_state`), `:1316` (`restore_layout`), `:1324`, `:1362`.

### 1.3 Who reads the mirror (verified at BASE by the commands of AC-0 item 6)

| Count | BASE |
|---|---|
| G1: uses of `model.window` in the app's source | 32 |
| G2: uses of `sync_active`, `mirror_order`, `remove_tab_storage`, `sidebar_from_window`, `assert_mirror` | 82 |
| G3: `self.window.` in `layout/model.rs` and `layout/space.rs` | 47 |
| G6: `Workspace::new()`, `window::Workspace`, `TabMoved` | 22 |
| G7: `LayoutWindow` (the app's alias of `layout::window::Window`) | 5 |
| G10: `Session::capture(` | 13 |

`Model::adopt_window` (`space.rs:754`) has two callers, `win/panes.rs:737` and `win/mod.rs:954`;
`Model::replace_window` (`space.rs:772`) is the restore entry (with `:784`, `:795`). The
fixtures of `audit_b_tests.rs` (`:17`, `:201`) and of `layout/tests.rs` and `session_glue.rs`
build `Workspace` values.

### 1.4 Behaviour that exists today and must survive, including one quirk (verified)

- **Marks.** A tab's activity and bell marks are cleared at the moment it becomes the shown tab
  (by any path: selection, a close that shows a neighbour, a move, a space switch), and a tab
  that enters a window by a tab move or a pane move arrives without marks. `note_activity` /
  `note_bell` set a mark only for a tab that is not shown and return whether this call set it.
- **Q-1 (quirk, kept).** A tab torn off into a new window (`adopt_window`) keeps the marks it
  had. Nothing clears them there at BASE; nothing clears them after step 6 (D-R6-9, D-R6-40).
- **Ids.** Tab, pane and window ids come from one process-wide counter (`layout/model.rs:29`
  `alloc_id`). `Model::new` takes a pane id, then a window id, then a tab id; a restore takes,
  per window, each tab's id, then its pane ids, then the window id. A saved file holds no ids.
- **Restore is two steps:** `replace_window` puts the stored tabs in with a sidebar of one
  space, the shells are started at the sizes of that layout, then `install_restored_sidebar`
  swaps in the saved spaces if they describe the same tabs; if a shell cannot be started the
  window is put back (`restore_window`).
- **The order of windows in the file** is the order of their window ids (oldest first).

### 1.5 Counts at BASE (sourced: step 5 record R5-REC-1, `target/r5-b-artifacts/`)

BASE is `15be1ba`. `git diff --name-only 80df644 15be1ba` prints only
`docs/specs/refactor-step5.md` (verified), so the artifacts of step 5's final block, taken on
`80df644`, describe BASE's code.

| Item | Value | Source |
|---|---|---|
| listings (tests/ignored) | default 1841/50, e2e 792/57, soak 692/3 | `wc -l` of `target/r5-b-artifacts/list-*.txt`, `ign-*.txt` (verified) |
| `ci fast` | `stage test-unit PASS ... passed=1156 failed=0 ignored=4 runner=nextest` | `target/r5-b-artifacts/ci-fast-last.txt` |
| `ci full` header | `ci full FAIL run=20261207T113540Z-30488 sha=80df644 dirty=1 t=1858s pass=26 fail=1 skip=2` | `target/r5-b-artifacts/ci-full-last.txt` line 1 |
| stages | 29; all `PASS` except `e2e-hotkey SKIP`, `bench-wanderer FAIL`, `bench-stroke-gpu SKIP` | same file |
| `test` | `passed=1796 failed=0 ignored=50` | same file |
| `wanderer-hook-guard` | `passed=14` | same file |
| `e2e-lamp` / `e2e-sidebar` / `e2e-reopen` / `e2e-wake` / `e2e-sound` | `passed=3` / `passed=4` / `passed=1` / `passed=2` / `PASS passed=1` | same file |
| `e2e-wake` log | `key e2e: focused_marks=2 other_marks=0` | `target/r5-b-artifacts/e2e-wake.log` (verified) |
| `bench-wanderer FAIL` | absolute-number gate, recorded NOT VERIFIED in step 5 (loadavg `{ 3.07 3.11 2.81 }`) | `target/r5-b-artifacts/loadavg-ci-full.txt` |
| session-server tests | 5 `test result` lines | `target/r5-b-artifacts/ss-tests.txt` |
| `arch_rules` | 21 tests | spike: `running 21 tests`, `21 passed` on the tree at commit B |
| app library unit tests, default build | 684 passed, 3 ignored | spike, on the copy of BASE |

### 1.6 The load rule, quoted (D-R0-26a, `docs/specs/refactor-step0.md` 2.1)

The Mac is always loaded. No step waits for a quiet machine. Every run records `load1` and the
core count; an A/B comparison runs both sides in one session, interleaved, and is judged on
medians; absolute-number gates (the five bench stages) are recorded as NOT VERIFIED and never
block; every long run is wrapped in `caffeinate -dimsu`; no bench run is started in the evening
for the night or left running with the screen locked.

---

## 2. Goal

After step 6 a window has **one** place that says which tabs it has, in which order, in which
space, and which one is shown: its `inkterm_workspace::Sidebar`. The app keeps, per tab id, only
what the workspace crate does not own (the split tree with its geometry, focus, zoom, title and
marks). A change to tabs or to the sidebar is made in one place (`layout/space.rs`, through the
sidebar first); there is no second structure to keep equal and no code that could forget to.
The session file is produced from the windows directly, not through a second window model.

What a user sees and what is on disk do not change: every operation gives the same tabs, the
same shown tab, the same marks, the same pane sizes and the same refusals as at BASE, and
`session.json` is written and read byte for byte as at BASE (section 6).

## 3. Scope and non-goals

In scope: the 27 files of list A, the 12 files of list B, this spec.

Not in scope (D-R6-1; each is listed in section 21 where it needs a ruling):

- Moving the split trees, the tab payload (`layout/tab.rs`, `layout/tree.rs`, `layout/geom.rs`)
  or the session schema (`layout/session.rs`) into `crates/inkterm-workspace` (the crate map's
  "the only spaces, tabs, splits and panes model and the session format"): D-R6-37, D-R6-38.
- Any change to the on-disk format, its version, its path or its permissions (D-R6-3).
- Any change to `crates/inkterm-workspace` (it is in `U`).
- A new end-to-end hook or a real-binary restore test (D-R6-39).
- Changing Q-1 (D-R6-40). Steps 3b, 4b, 5b, 7 and later. The session server.
- `ARCHITECTURE.md`, `docs/specs/target-architecture.md`, `docs/specs/sidebar.md` and the vault
  page (D-R6-45).

---

## 4. Part A: accessors on `Model` and the recordings (no behaviour change)

Part A runs on BASE. **Its normative text is the patch `target/r6-base-keep/r6-part-a.patch`**
(5034 lines; the 27 files of list A; 3848 lines in, 246 out; sha256 in P-3). The developer
applies it with this block and types nothing by hand:

```bash
git apply --check target/r6-base-keep/r6-part-a.patch; echo "rc=$?"         # rc=0
git apply target/r6-base-keep/r6-part-a.patch; echo "rc=$?"                 # rc=0
shasum -a 256 -c target/r6-base-keep/r6-part-a.sha256 | grep -vc ': OK$'    # 0 (each of the 27 files is byte for byte the spike's)
cargo fmt --all -- --check; echo "rc=$?"                                    # rc=0 (the patch is formatted)
```

(Verified: `git apply --check` of this patch on the repository at `15be1ba` printed `rc=0`;
it is a read-only check.) 4.1 to 4.3 describe the patch for the reviewer. Where a subsection
and the patch differ, that is a gap: stop and report (19.3); the developer edits neither.

### 4.1 The accessors (D-R6-5)

`layout/model.rs` gets these methods on `Model`. At commit A each one delegates to the mirror
(`self.window`), so nothing changes; at commit B the same names read the store and the sidebar.

| Method | Returns / does |
|---|---|
| `tabs(&self) -> Vec<&Tab>` | the tabs in flat order |
| `tab_count(&self) -> usize` | number of tabs |
| `tab_at(&self, index: usize) -> Option<&Tab>` | the tab at a flat index |
| `active_tab(&self) -> Option<&Tab>`, `active_tab_mut(&mut self) -> Option<&mut Tab>` | the shown tab |
| `active_index(&self) -> usize` | the flat index of the shown tab |
| `tab(&self, id: TabId) -> Option<&Tab>`, `tab_mut(&mut self, id: TabId) -> Option<&mut Tab>` | a tab by id |
| `index_of(&self, id: TabId) -> Option<usize>` | the flat index of a tab |
| `tab_of(&self, pane: PaneId) -> Option<&Tab>` | the tab that holds a pane |
| `rename_tab(&mut self, id: TabId, title: Option<&str>) -> bool` | sets or clears a tab's title |
| `note_activity(&mut self, pane: PaneId) -> bool`, `note_bell(&mut self, pane: PaneId) -> bool` | the marks of 1.4 |
| `window_id(&self) -> WindowId` | the window's id in the session order |
| `set_frame(&mut self, frame: Frame)`, `set_fullscreen(&mut self, fullscreen: bool)` | what the window glue records for the session file |

Every caller of `model.window.<something>` outside `layout/model.rs` and `layout/space.rs`
uses these instead: `act/workspace.rs`, `app.rs`, `soak.rs`, `win/events.rs`, `win/frame.rs`,
`win/panes.rs`, `win/sidebar.rs`, `win/sidebar_e2e.rs`, `win/sidebar_input.rs`,
`win/sidebar_rename.rs`, `win/tabbar.rs`, and the tests inside `layout/space.rs`. One use of
`model.window` stays at commit A, `win/panes.rs` `session_state` (`self.model.window.clone()`),
because the session carrier still takes a `Window`; Part B removes it. `layout/session.rs`
changes one line of one of its tests (`model.window.active_index()` becomes
`model.active_index()`). `layout/mod.rs` declares the two new test modules. `docs/MAP.md` gets two lines
for them (4.3).

Structural numbers at commit A (spike): G1 32 to 1, G12 (uses of the new accessors through
`model.`) 0 to 41, everything else as at BASE (AC-4).

### 4.2 The recordings (D-R6-6, D-R6-7, D-R6-32)

Both suites are test modules of the app library (`#[cfg(test)]`), so they are in all three
listings and in `just ci fast`. They read their recorded files from
`crates/inkterm-app/tests/data/r6/` (the trace by `include_str!`, the session samples from
`CARGO_MANIFEST_DIR` at run time). On a mismatch a test fails with the first differing line and
writes what it produced to `target/r6-actual/<name>`, a path resolved from
`CARGO_MANIFEST_DIR` to the repository's `target/`, not from `CARGO_TARGET_DIR` (D-R6-49); it never
rewrites a recorded file. They start no app, no window, no shell and no thread, and write only
into a `tempfile` directory with the prefix `inkterm-r6-` (as `export.rs`, `ipc.rs`,
`instance.rs` and `lamp_pty.rs` already do) and into `target/r6-actual/`.

**T-R6-TRACE** (`layout/trace_tests.rs`, 584 lines; recording `trace.txt`, 1634 lines):

- Two `Model`s (two windows). For each seed of `[1, 2, 3, 5, 8]` a xorshift64* generator
  makes 200 times a 34-way weighted choice between 22 kinds of operation on one of the
  windows: new tab, split, new space, close pane, close tab, cycle, select by number, select by
  index, select space, move space, move a tab to a space, move a tab to a new space, move a
  pane into a tab, move a pane to a new tab, reorder tabs, rename space, rename tab, a bell or
  activity note, zoom or focus change, a sidebar command (pane status, window key, window
  visible, expand or collapse, shown, focus pane), move a tab to the other window (put back
  when refused; the emptied source adopts it), tear a tab off into the other window
  (`adopt_window`). Refused operations are part of the run.
- After every operation the test dumps both windows through `Model` and its sidebar only (tab
  count, shown index, the space range, the tab bar cells, focus, every tab with index, title,
  focus, zoom, marks, tree panes and sidebar panes, every space, every pane's status, the PTY
  sizes the relayout asked for, `sidebar_rev`) and appends the FNV-1a hash of the dump to the
  trace; every 50 operations the whole dump is appended. Ids are printed as the ordinal of
  their first appearance (`t1`, `p1`, ...), because the id counter is shared with other tests.
- Tests: `the_tab_model_replays_the_recorded_run` (the trace equals `trace.txt`) and
  `the_run_is_the_same_twice` (the run is deterministic inside one process).
- The file contains no name of the storage: it compiles unchanged at commit B.

**T-R6-FILE** (`layout/session_file_tests.rs`, 416 lines at commit A):

| Recorded file | What it is |
|---|---|
| `session-spaces.json` (177 lines) | the bytes BASE's `Session::save` writes for a sample of two windows. The first: a space renamed `api` with a tab of three panes (renamed, zoomed) and a second tab, a collapsed space with a folder and two tabs (one split), and a third space; the sidebar hidden and resized; the first tab of the second space shown; a frame. The second: one tab of two panes, a frame, full screen. Panes with and without a folder, a name and a profile |
| `session-spaces.restored.txt` | the state BASE's restore builds from that file (the dump of T-R6-TRACE's kind) |
| `session-legacy.json` (133 lines) | the same sample in the shape written before spaces existed (1.2): produced by serializing mirror structs of the schema at `13fab64^` |
| `session-legacy.restored.txt`, `session-legacy.resaved.json` | what BASE's restore builds from the legacy file, and the bytes BASE's next save writes (the file is upgraded to the current shape) |
| `session-damaged.json` (233 lines) | the sample with damage a load repairs: a tab with a broken split (it keeps its place as a placeholder), indices out of range, a frame without width, a title with control characters, and a third window whose only tab is broken (the window is dropped) |
| `session-damaged.restored.txt`, `session-damaged.resaved.json` | what BASE's restore builds from the damaged file and the bytes BASE's next save writes |

The samples were produced in the spike by BASE's own production code (`Session::capture`,
`Session::save` into a temporary directory, `session_glue::load_restored` for the way back);
no app was started and no file of the owner was read (D-R6-7, D-R6-33). Tests:

| Test | Pins |
|---|---|
| `capture_and_save_write_the_recorded_sample` | capture and `Session::save` of the sample give `session-spaces.json` byte for byte (file mode and directory included in `save`) |
| `the_sample_with_spaces_restores_and_saves_as_recorded` | restore of `session-spaces.json` gives `session-spaces.restored.txt`; saving the restored windows gives `session-spaces.json` again |
| `the_sample_of_a_build_before_spaces_restores_and_saves_as_recorded` | the legacy file restores to its `.restored.txt` and saves as its `.resaved.json` |
| `the_damaged_sample_restores_and_saves_as_recorded` | the damaged file restores to its `.restored.txt` and saves as its `.resaved.json` |
| `a_restore_that_fails_puts_the_window_back` | `replace_window` followed by `restore_window` leaves the window id, the session capture and the dump as they were (`sidebar_rev` two higher) |

Three helper functions of this file know how a window stores its tabs: `capture`, `install`
and `swap_in_and_back`. Part B rewrites exactly those (numstat 6/4); no test function and no
recorded file changes.

### 4.3 Numstat of Part A (spike; `git diff --numstat` of BASE against the tree at commit A)

```
1	1	crates/inkterm-app/src/act/workspace.rs
4	4	crates/inkterm-app/src/app.rs
4	0	crates/inkterm-app/src/layout/mod.rs
90	10	crates/inkterm-app/src/layout/model.rs
1	1	crates/inkterm-app/src/layout/session.rs
416	0	crates/inkterm-app/src/layout/session_file_tests.rs
108	136	crates/inkterm-app/src/layout/space.rs
584	0	crates/inkterm-app/src/layout/trace_tests.rs
1	1	crates/inkterm-app/src/soak.rs
1	1	crates/inkterm-app/src/win/events.rs
1	1	crates/inkterm-app/src/win/frame.rs
15	45	crates/inkterm-app/src/win/panes.rs
0	1	crates/inkterm-app/src/win/sidebar.rs
9	19	crates/inkterm-app/src/win/sidebar_e2e.rs
8	20	crates/inkterm-app/src/win/sidebar_input.rs
1	1	crates/inkterm-app/src/win/sidebar_rename.rs
4	5	crates/inkterm-app/src/win/tabbar.rs
233	0	crates/inkterm-app/tests/data/r6/session-damaged.json
164	0	crates/inkterm-app/tests/data/r6/session-damaged.resaved.json
32	0	crates/inkterm-app/tests/data/r6/session-damaged.restored.txt
133	0	crates/inkterm-app/tests/data/r6/session-legacy.json
157	0	crates/inkterm-app/tests/data/r6/session-legacy.resaved.json
33	0	crates/inkterm-app/tests/data/r6/session-legacy.restored.txt
177	0	crates/inkterm-app/tests/data/r6/session-spaces.json
35	0	crates/inkterm-app/tests/data/r6/session-spaces.restored.txt
1634	0	crates/inkterm-app/tests/data/r6/trace.txt
2	0	docs/MAP.md
```

`docs/MAP.md` gains two lines after the `layout/tests.rs` line: `layout/trace_tests.rs (584)`
and `layout/session_file_tests.rs (416)`, each with a one-line description. `docs/MAP.md` is
not read by any test or script.

Spike result for the tree at commit A: `cargo fmt --all -- --check` rc=0; the three `clippy`
commands of `just clippy` rc=0; the app's library tests in the default build: 691 passed, 0
failed, 3 ignored (684 at BASE plus the 7 new ones).

---

## 5. Part B: the store

Part B runs on the tree at commit A. **Its normative text is the patch
`target/r6-base-keep/r6-part-b.patch`** (3327 lines; the 12 files of list B; 671 lines in, 1174
out; sha256 in P-3). The developer applies it with this block and types nothing by hand:

```bash
git apply --check target/r6-base-keep/r6-part-b.patch; echo "rc=$?"         # rc=0
git apply target/r6-base-keep/r6-part-b.patch; echo "rc=$?"                 # rc=0
shasum -a 256 -c target/r6-base-keep/r6-part-b.sha256 | grep -vc ': OK$'    # 0 (each of the 12 files is byte for byte the spike's)
cargo fmt --all -- --check; echo "rc=$?"                                    # rc=0 (the patch is formatted)
```

5.1 to 5.9 describe the patch for the reviewer. Where a subsection and the patch differ, that
is a gap: stop and report (19.3). Spike result for the tree at commit B: `cargo fmt --all --
--check` rc=0; the three `clippy` commands of `just clippy` rc=0; the release build rc=0; the
app's library tests in the default build: 687 passed, 0 failed, 3 ignored, with every recorded
file of Part A unchanged; the round trip "clean copy of BASE, apply A, manifest, apply B,
manifest" gives the spike's final tree byte for byte.

### 5.1 `Model` (`layout/model.rs`; D-R6-8)

The field `pub window: Window` is replaced by four fields, in this order, before `sidebar`:

```rust
    pub(super) id: WindowId,
    pub(super) frame: Option<Frame>,
    pub(super) fullscreen: bool,
    pub(super) store: HashMap<TabId, Tab>,
```

`store` holds the split tree, focus, zoom, title and marks of every tab by id. **It holds no
order and no shown tab.** Its keys are the sidebar's tabs; only `layout/space.rs` adds and
removes entries. Two private readers give the order and the shown tab:

- `order(&self) -> impl Iterator<Item = TabId> + '_`: the tab ids of every space in space
  order, read from `sidebar.workspaces().spaces()` without allocating; it equals
  `flat_tabs()`.
- `shown_id(&self) -> Option<TabId>`: `sidebar.workspaces().shown_tab()`.

The accessors of 4.1 keep their names and signatures and now read `order()`, `shown_id()` and
`store`. `note_activity` / `note_bell` go through one private `mark`: no mark and `false` when
the pane's tab is the shown one or the mark is already set.

`Model::new` takes its ids in the order of 1.4 (pane, window, tab). `window_id()` already exists at commit A and
now returns `self.id`; the only new method at B is `session_window(&self, info: impl Fn(PaneId) -> PaneState)
-> WindowState`, which builds the window's part of the session file from the frame, the full-screen
flag, `tabs()`, `sidebar.capture()` and `info` (5.5).

### 5.2 The marks (`layout/space.rs`; D-R6-9)

The mirror cleared marks inside `Window` whenever its `active` changed. The store has no
`active`, so the rule of 1.4 is stated once and called where the shown tab can change:

- `follow_shown(&mut self, was: Option<TabId>)`: when the shown tab is not `was`, clear the
  activity and bell marks of the shown tab.
- `store_tab(&mut self, tab: Tab)`: insert a tab with both marks cleared.
- Every operation that can change the shown tab reads `let was = self.shown_id();` before its
  sidebar command and calls `self.follow_shown(was)` after it (select, cycle, number, last tab,
  close tab, close pane, move tab, switch space, sidebar commands).
- `receive_tab` (a tab arriving from another window) and new tab / new space (`attach_tab`,
  `attach_space`): `store_tab`, then `follow_shown(Some(id))` of the new tab (D-R6-46).
- `move_pane` keeps a local `followed`: set to the new tab's id when the pane becomes a new
  tab; after the source tab closed, `follow_shown(followed)` and `followed = shown_id()`; a
  final `follow_shown(followed)`.
- `adopt_window` clears nothing (Q-1).

That this reproduces BASE exactly is what T-R6-TRACE pins (the dump contains both marks of
every tab after each of the 1000 operations, and the 22 kinds of operation reach every path
above); the spike also compared 120000 operations (5.8).

### 5.3 What is deleted (D-R6-11)

| Deleted | Where it was | Replaced by |
|---|---|---|
| `struct Window` and its `impl` (tabs, `active`, `arrange`, tab operations) | `layout/window.rs` | `Model.store` + the sidebar; `StoredWindow` for the hand-over (5.4) |
| `struct Workspace`, `struct TabMoved` and their `impl` | `layout/window.rs` | nothing (dead model; its tests are ported, 5.7) |
| `sync_active`, `mirror_order`, `remove_tab_storage` | `layout/space.rs` | nothing: there is nothing to keep equal |
| `sidebar_from_window` | `layout/space.rs` | `sidebar_from_tabs(tabs, shown)` |
| the disagreement fallback of `space_range` | `layout/space.rs` | nothing: the range is computed from the sidebar alone |
| `assert_mirror` | `layout/space.rs` (tests) | `assert_model` (5.6) |
| `mod hook_guard` (1 test) | `layout/space.rs` | nothing: the field it guarded does not exist; the store is `pub(super)` and the compiler enforces what the text test enforced |
| `Session::capture(&Workspace, ..)`, `Restored.workspace` | `layout/session.rs` | 5.5 |
| the alias `LayoutWindow` | `app.rs`, `win/panes.rs` | `StoredWindow`, `LayoutWindowId` |

`layout/window.rs` goes from 479 to 161 lines and keeps `WindowId`, `TabBarMode`, `Frame`,
`Closed`, `cycle_target`, `number_target`, `TabRename`, `rename_value`.

### 5.4 The hand-over values (D-R6-10)

- `layout::window::StoredWindow { pub id: WindowId, tabs: Vec<Tab>, active: usize, pub frame:
  Option<Frame>, pub fullscreen: bool }` with `new(id, tabs, active)`, `tabs()`,
  `active_index()`, `active_tab()`, `into_parts()`. It is the tabs of a window that is not open
  yet (a restored window). It is a value handed over once; it is never kept beside an open
  window and has no operations.
- `layout::space::Replaced` (private fields: id, frame, full-screen flag, store, sidebar): what
  `replace_window` took out, for `restore_window`.
- `Model::replace_window(&mut self, window: StoredWindow) -> Result<Replaced, SidebarError>`;
  `Model::restore_window(&mut self, old: Replaced)`;
  `Model::install_restored_sidebar(&mut self, sidebar: Sidebar) -> bool` with the same four
  checks as at BASE (same flat tabs, same shown tab, same pane count, same pane set per tab).
  The restore stays two steps (1.4, D-R6-14).
- `Model::adopt_window` builds its sidebar with `sidebar_from_tabs([&tab], Some(tab.id))`,
  takes a new window id, clears frame and full-screen flag and stores the one tab as it is.

### 5.5 The session file path (D-R6-12, D-R6-13)

| BASE | Commit B |
|---|---|
| `Session::capture(&Workspace, info, spaces)` | `WindowState::capture(frame, fullscreen, tabs, captured_spaces, info)` per window, and `Session::new(windows: Vec<WindowState>)` |
| `Win::session_state() -> (LayoutWindow, HashMap<PaneId, PaneState>)` | `Win::session_state() -> (LayoutWindowId, WindowState)` (through `Model::session_window`) |
| `session_glue::capture` builds a `Workspace` from the windows | `session_glue::capture(Vec<(WindowId, WindowState)>)` sorts by window id and calls `Session::new` |
| `Restored { workspace: Workspace, .. }` | `Restored { windows: Vec<StoredWindow>, panes, sidebars: HashMap<WindowId, Sidebar>, warnings }` |
| `Session::restore()` allocates ids through a `Workspace` | `Session::restore()` uses its own counter 1, 2, ...; `restore_with(alloc)` (used by the app with the process-wide counter) takes ids in the order of 1.4 |

The serde types `Session`, `WindowState`, `TabState`, `PaneState`, their field names, their
field order, `SESSION_VERSION`, `default_path`, `write_atomic`, `save` and `load` are not
changed by any line of the patch. A test-only module `layout::session::testing` (`Ids`,
`capture_stored`) builds hand-made `StoredWindow`s for the tests of `layout/tests.rs` and
`session_glue.rs`.

### 5.6 `assert_model` (tests only)

`assert_mirror` is renamed `assert_model` (57 uses) and checks more than equality of two
copies: the store has exactly one entry per sidebar tab; `tabs()` in order equals
`flat_tabs()`; the shown tab is stored; every stored tab's tree holds exactly the sidebar's
panes for that tab; the pane limits hold. (The pane membership of a tab still exists twice, in
the workspace crate's tab and in the tree's leaves; that is outside row 6, D-R6-38.)

### 5.7 Tests ported and removed (D-R6-16)

Part B changes tests only where they named a deleted type. The listing differs from commit A
by exactly these six names (AC-6):

| Change | Test | Why |
|---|---|---|
| removed | `layout::space::hook_guard::no_call_site_mutates_the_window_tabs_outside_the_adapter` | 5.3 |
| removed | `layout::tests::tab_operations` | it drove the deleted `Workspace` / `Window`; the same operations on `Model` are pinned by T-R6-TRACE and by the ported tests of `audit_b_tests.rs`; its tab-bar part stays as the new test below |
| removed | `layout::tests::close_pane_cascades_to_tab_and_window` | same; `Model::close_pane` is covered by the tests of `layout/space.rs` and T-R6-TRACE |
| removed | `layout::tests::closing_active_tab_activates_right_neighbour_then_left` | same; the rule is now asserted on `Model` in `audit_b_tests::closing_tabs_moves_the_active_index_correctly` |
| removed | `layout::tests::move_tab_between_windows` | same; tab moves between two `Model`s are covered by the tests of `layout/space.rs` and T-R6-TRACE |
| added | `layout::tests::tab_bar_visibility_by_mode` | the `TabBarMode::visible` assertions of `tab_operations` |

Ported without a change of name or of what they assert, now driving `Model` (`navigate`,
`reorder_tabs`, `close_tab`, `rename_tab`) instead of the dead `Workspace`: the fixture
`window_with_tabs(n) -> (Model, Vec<TabId>)` of `audit_b_tests.rs` and its tests
(`goto_tab_n_cycle_and_last_tab`, the single-tab cycle test, the reorder test, the marks test,
`closing_tabs_moves_the_active_index_correctly`, the 64-pane test, which asserts
`Err(SplitRefused::WindowFull)`, and the rename test); the fixture `m4_workspace()` of
`layout/tests.rs` and `two_windows()` of `session_glue.rs` (now `Vec<StoredWindow>` built with
`Ids`); in `layout/space.rs` the tests use `sidebar_from_tabs`, `m.store`, `m.session_window`
and `assert_model`. The reviewer reads this part of the diff line by line (D-R6-43).

The rename assertion of the removed `tab_operations` (`"  build\u{7}  "` becomes `"build"`) has
no named replacement: it is covered by the unchanged `Tab::set_title` and by
`layout/tests.rs:765` on the restore path; accepted under D-R6-43 (D-R6-47). The results
`Some(Closed::Tab)` / `Some(Closed::Pane)` of `close_tab` / `close_pane` and
`close_pane(unknown) == None` are pinned only by the hashes of T-R6-TRACE.

### 5.8 What the spike proved about equality of behaviour (spike)

Besides the recorded suites, the spike ran a differential: the generator of T-R6-TRACE with
seeds 1000 to 1399 and 300 operations each (120000 operations), full text dump after every
operation, once on the tree at commit A (BASE logic) and once on the tree at commit B. The two
outputs (16852742 bytes each) were byte-identical: tabs, order, shown tab, marks (3865
successful notes), `sidebar_rev`, the order of PTY resizes, and every refusal. The differential
ran before two later edits of the spike (the order iterator of 5.1 stopped allocating; the
rollback test of 4.2 was added); after them only the recorded suites and the library tests were
re-run (687 passed). The differential is not part of the build and is not repeated.

### 5.9 Numstat of Part B and structural numbers (spike)

```
4	8	crates/inkterm-app/src/app.rs
58	59	crates/inkterm-app/src/audit_b_tests.rs
8	4	crates/inkterm-app/src/layout/mod.rs
101	41	crates/inkterm-app/src/layout/model.rs
131	72	crates/inkterm-app/src/layout/session.rs
6	4	crates/inkterm-app/src/layout/session_file_tests.rs
242	419	crates/inkterm-app/src/layout/space.rs
35	155	crates/inkterm-app/src/layout/tests.rs
19	337	crates/inkterm-app/src/layout/window.rs
52	64	crates/inkterm-app/src/session_glue.rs
11	8	crates/inkterm-app/src/win/panes.rs
4	3	docs/MAP.md
```

`docs/MAP.md`: the `layout/model.rs` and `layout/window.rs` lines are rewritten, a
`layout/space.rs (2319)` line is added, and the `session_file_tests.rs` count becomes 418.
The line counts of `docs/MAP.md` are not maintained for `layout/model.rs` (stale since BASE);
the patch is not changed for it (D-R6-49).

| Count (commands in AC-0 item 6) | BASE | Commit A | Commit B |
|---|---|---|---|
| G1 `model.window` | 32 | 1 | 0 |
| G2 the five mirror helpers | 82 | 82 | 0 |
| G3 `self.window.` in `model.rs`, `space.rs` | 47 | 60 | 0 |
| G4 `pub struct` `Window` / `Workspace` / `TabMoved` / `StoredWindow` in `window.rs` | 1 1 1 0 | 1 1 1 0 | 0 0 0 1 |
| G5 field `pub window: Window` / field `pub(super) store: HashMap<TabId, Tab>` | 1 0 | 1 0 | 0 1 |
| G6 `Workspace::new()`, `window::Workspace`, `TabMoved` | 22 | 22 | 0 |
| G7 `LayoutWindow` | 5 | 5 | 0 |
| G8 `mod hook_guard` | 1 | 1 | 0 |
| G9 `assert_model` | 0 | 0 | 57 |
| G10 `Session::capture(` | 13 | 13 | 0 |
| G11 `fn follow_shown`, `store_tab`, `session_window`, `window_id`, `shown_id`, `order` | 0 | 1 | 6 |
| G12 the accessors of 4.1 through `model.` | 0 | 41 | 41 |

Line counts (BASE / A / B): `layout/window.rs` 479 / 479 / 161; `layout/model.rs` 1112 / 1192 /
1252; `layout/space.rs` 2524 / 2496 / 2319; `layout/session.rs` 1002 / 1002 / 1061.

---

## 6. Behaviour rules (normative)

- **R-1 Identical behaviour.** For every operation on a window (tab, pane, space, sidebar,
  move between windows, restore) the tabs, their order, the shown tab, the marks, the focus,
  the zoom, the pane sizes sent to the PTYs, the refusals and `sidebar_rev` are what BASE
  gives. Pinned by T-R6-TRACE and by every existing test that was not removed (5.7).
- **R-2 The file on disk.** `session.json` is written with the same bytes as at BASE for the
  same windows (same keys, same key order, same values, `"version": 1`, same path, mode 0600 in
  a 0700 directory, atomic replace). Pinned by `capture_and_save_write_the_recorded_sample`.
- **R-3 Files already on disk.** A file written by BASE (with spaces), a file written by a
  build before spaces existed, and a file whose spaces do not match its tabs restore to the
  same windows as at BASE and are saved again with the same bytes as at BASE. Pinned by the
  three sample tests of 4.2. No file is migrated, renamed or rewritten at startup by this step.
- **R-4 Both directions.** Because R-2 holds, a build at BASE (the installed app, or a
  rollback) reads a file written after step 6 exactly as its own.
- **R-5 Ids.** The order in which ids are taken (1.4) is unchanged, so pane ids, the
  `INKTERM_PANE_ID` a shell sees and every log line that names a pane are the same.
- **R-6 A failed restore** leaves the window as it was (id, frame, tabs, spaces). Pinned by
  `a_restore_that_fails_puts_the_window_back`.
- **R-7 Q-1 is kept** (1.4; pinned by the hashes of T-R6-TRACE only, no named test, a
  reviewer probe confirmed it at A and B, D-R6-48). **R-8** No production path gains a panic: the store is read with
  `get` / `get_mut` and `Option`s as the workspace lints require; an id the store does not hold
  gives `None` exactly where the mirror's lookup gave `None`.

---

## 7. Tests

### 7.1 New at commit A (7 tests; 4.2)

`layout::trace_tests::the_tab_model_replays_the_recorded_run`,
`layout::trace_tests::the_run_is_the_same_twice`,
`layout::session_file_tests::capture_and_save_write_the_recorded_sample`,
`layout::session_file_tests::the_sample_with_spaces_restores_and_saves_as_recorded`,
`layout::session_file_tests::the_sample_of_a_build_before_spaces_restores_and_saves_as_recorded`,
`layout::session_file_tests::the_damaged_sample_restores_and_saves_as_recorded`,
`layout::session_file_tests::a_restore_that_fails_puts_the_window_back`.

They pass on BASE logic at commit A (spike) and, unchanged except for the three helpers of
4.2, at commit B (spike).

### 7.2 Changed at commit B

The six names of 5.7 (five removed, one added) and the ported fixtures. No test is marked
`#[ignore]`.

### 7.3 The real path (existing suites; no file under `crates/inkterm-app/tests/it` changes)

| Suite (stage of `just ci full`) | What it proves for step 6 |
|---|---|
| `e2e-sidebar` (4 tests) | spaces, tab rows, moves and the sidebar on a real window (`win/sidebar_e2e.rs:53` reads the model through the accessors of 4.1) |
| `e2e-lamp` (3), `e2e-wake` (2: T-WAKE, T-KEY) | new tab, split, focus change, a hidden tab; a key marks only the focused pane (AC-11) |
| `e2e-audit` (24), `e2e-reopen` (1), `e2e-mark`, `e2e-fall`, `e2e-wanderer`, `e2e-settings`, `e2e-si` | tab moves, closes, B-009 (tear-off), reopen of a window, the event path |
| `test` (1799 after Part B, computed) | every unit and integration test, the render goldens |
| `wanderer-hook-guard` (14) | the release build carries no hook |

None of them restores a session file through the real binary (1.2, D-R6-39).

### 7.4 Expected listing counts (D-R6-21)

| Listing | BASE | Commit A | Commit B |
|---|---|---|---|
| default | 1841/50 | 1848/50 | 1844/50 |
| e2e | 792/57 | 799/57 | 795/57 |
| soak | 692/3 | 699/3 | 695/3 |
| `test-unit` passed (ci fast) | 1156 | 1163 | 1159 |
| `test` passed (ci full) | 1796 | not run | 1799 |

Part A adds the 7 tests of 7.1 to the app library, which is in all three listings; Part B
removes 5 and adds 1 (5.7). `ignored` stays 50 / 57 / 3 and `test-unit ignored=4`. Measured in
the spike: the names of the app's library tests in the default build (`cargo test -p
inkterm-app --lib -- --list`) are 687 at BASE, 694 at commit A and 690 at commit B, and the two
differences are exactly the names of 7.1 and 5.7; 684 / 691 / 687 pass and 3 are ignored. The
listing totals and the two `ci` counts of the columns Commit A and Commit B are computed from
that (BASE + 7, then - 4) and are confirmed by AC-2, AC-3, AC-6, AC-8 and AC-10 (U-3).

---

## 8. Untouched paths and the session-server code (D-R6-20)

Step 6 does not need the workspace crate to change (it already answers every question, 1.1)
and does not come near the session-server code. So `crates/inkterm-workspace`,
`inkterm-term`, `inkterm-mux`, `inkterm-mux-proto` and `docs/specs/session-server.md` are not
edited at all, and the proof is mechanical:

1. **Empty diff** over every path of the "not touched" list of section 0. `U` is the list (103
   paths; verified at BASE: every path exists, W-1 and W-2 print `0`); the array form works in
   `bash` and in `zsh`:
   ```bash
   BASE=15be1ba
   U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-input crates/inkterm-audio crates/inkterm-config crates/inkterm-app/Cargo.toml crates/inkterm-app/tests/it crates/inkterm-app/proptest-regressions crates/inkterm-app/src/a11y.rs crates/inkterm-app/src/act/app.rs crates/inkterm-app/src/act/edit.rs crates/inkterm-app/src/act/mod.rs crates/inkterm-app/src/act/scroll.rs crates/inkterm-app/src/act/shell.rs crates/inkterm-app/src/act/view.rs crates/inkterm-app/src/apple_events.rs crates/inkterm-app/src/arch_rules.rs crates/inkterm-app/src/carry.rs crates/inkterm-app/src/cli.rs crates/inkterm-app/src/close.rs crates/inkterm-app/src/config_bridge crates/inkterm-app/src/config_bridge.rs crates/inkterm-app/src/convert.rs crates/inkterm-app/src/dock.rs crates/inkterm-app/src/export.rs crates/inkterm-app/src/fall.rs crates/inkterm-app/src/hotkey.rs crates/inkterm-app/src/hotkey_panel.rs crates/inkterm-app/src/image_e2e.rs crates/inkterm-app/src/instance.rs crates/inkterm-app/src/ipc.rs crates/inkterm-app/src/keys.rs crates/inkterm-app/src/lamp_pty.rs crates/inkterm-app/src/layout/geom.rs crates/inkterm-app/src/layout/sidebar_drop.rs crates/inkterm-app/src/layout/tab.rs crates/inkterm-app/src/layout/tree.rs crates/inkterm-app/src/lib.rs crates/inkterm-app/src/logging.rs crates/inkterm-app/src/macos.rs crates/inkterm-app/src/main.rs crates/inkterm-app/src/mark.rs crates/inkterm-app/src/mark_pty.rs crates/inkterm-app/src/menu.rs crates/inkterm-app/src/menu_glue.rs crates/inkterm-app/src/notify.rs crates/inkterm-app/src/pane.rs crates/inkterm-app/src/paste.rs crates/inkterm-app/src/print.rs crates/inkterm-app/src/responder.rs crates/inkterm-app/src/search.rs crates/inkterm-app/src/secure_input.rs crates/inkterm-app/src/select.rs crates/inkterm-app/src/settings crates/inkterm-app/src/shell_inject_pty.rs crates/inkterm-app/src/shortcuts.rs crates/inkterm-app/src/sidebar_keys.rs crates/inkterm-app/src/sidebar_menu.rs crates/inkterm-app/src/sidebar_pty.rs crates/inkterm-app/src/sidebar_rename.rs crates/inkterm-app/src/sound.rs crates/inkterm-app/src/t_sec_app.rs crates/inkterm-app/src/tab_editor.rs crates/inkterm-app/src/ui_selftest.rs crates/inkterm-app/src/wanderer.rs crates/inkterm-app/src/win/banner.rs crates/inkterm-app/src/win/config.rs crates/inkterm-app/src/win/fall.rs crates/inkterm-app/src/win/fall_e2e.rs crates/inkterm-app/src/win/ime.rs crates/inkterm-app/src/win/input.rs crates/inkterm-app/src/win/key_e2e.rs crates/inkterm-app/src/win/lamp_e2e.rs crates/inkterm-app/src/win/latency.rs crates/inkterm-app/src/win/latency_e2e.rs crates/inkterm-app/src/win/mark.rs crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/win/quickbar.rs crates/inkterm-app/src/win/shell_e2e.rs crates/inkterm-app/src/win/sidebar_focus.rs crates/inkterm-app/src/win/sidebar_glue.rs crates/inkterm-app/src/win/sidebar_menu.rs crates/inkterm-app/src/win/wake_e2e.rs crates/inkterm-app/src/win/wanderer.rs fuzz Cargo.toml Cargo.lock clippy.toml rustfmt.toml justfile scripts tests/tools ARCHITECTURE.md docs/specs/session-server.md docs/specs/target-architecture.md docs/specs/sidebar.md docs/audit docs/PERF.md .github .config/nextest.toml)
   git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '                         # W-1: 0 (working tree against BASE)
   git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '     # W-2: 0 (no new file there)
   git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '         # H-1: 0 (committed; run after each commit)
   ```
   W-1 and W-2 run before each commit (AC-4, AC-7, before commit C or the amend, AC-12, AC-14);
   H-1 runs after each commit (13.1 to 13.4). `.gitignore` is in H-1 only: its ` M` at BASE
   (pre-existing, never staged) makes the working-tree form non-empty by design.
   `crates/inkterm-app/tests` as a whole is not in `U` (Part A creates
   `crates/inkterm-app/tests/data/r6/` there); `crates/inkterm-app/tests/it`, the only entry of
   that directory at BASE, is.
2. **Their tests still run and pass with the same counts as BASE** (the BASE lines are the
   `ss-tests.txt` of AC-0): the function `SS` of section 12.
3. **The full gate.** `just ci full`: `stage test` covers all of the above again (the
   workspace crate's own tests among them); `stage bench-session-prov` stays `PASS`.
4. **`arch_rules`** (section 9).

## 9. `arch_rules` impact

None. No crate, target, dependency or feature changes; the store is a field of the app's
layout module, and the app already depends on `inkterm-workspace`. Gate:
`cargo test -p inkterm-app --lib --locked --offline arch_rules:: 2>&1 | grep -E '^running|^test result'`
prints `running 21 tests` and a line that starts with
`test result: ok. 21 passed; 0 failed; 0 ignored` at commit A and at commit B (spike: as stated
on the tree at commit B). A rule that fails is a stop (the developer does not edit a rule).

---

## 10. Measurement (none; D-R6-22)

Step 6 runs no bench A/B. The row's gain is about where changes are made, not about speed; the
structural gates G1..G12 prove it. Two costs exist and are not measured (U-6, D-R6-41): `tabs()`
builds a `Vec<&Tab>` per call, and a tab is found by a `HashMap` lookup after reading the order
from the sidebar. Windows hold a handful of tabs. The bench stages of `just ci full` run once
and are recorded as NOT VERIFIED as always (AC-10).

---

## 11. Order of steps

Preconditions (any that fails: stop and report):

- **P-1** `git rev-parse --short HEAD` prints `15be1ba` and `git log -1 --format=%s` prints
  `docs: step 5 records`. That commit is **BASE**.
- **P-2** `git status --short` prints exactly these 4 lines:
  ```
   M .gitignore
  ?? docs/specs/refactor-handoff.md
  ?? docs/specs/refactor-step1-progress.md
  ?? docs/specs/refactor-step6.md
  ```
- **P-3** `git worktree list | wc -l | tr -d ' '` prints `1`; `cargo nextest --version | head -1`
  prints `cargo-nextest 0.9.152`; `test -x target/r2-list.sh && echo ok` prints `ok`;
  `test -f target/r5-b-artifacts/ci-full-last.txt && test -f target/r5-b-artifacts/loadavg-ci-full.txt && test -f target/r5-b-artifacts/ss-tests.txt && test -f target/r5-b-artifacts/e2e-wake.log && echo ok`
  prints `ok` (the sourced BASE reference of AC-0 item 4, D-R6-18);
  `test ! -e crates/inkterm-app/tests/data && test ! -e target/r6-actual && echo ok` prints
  `ok`. The two patches and their manifests are the spike's:
  `shasum -a 256 target/r6-base-keep/r6-part-a.patch target/r6-base-keep/r6-part-a.sha256 target/r6-base-keep/r6-part-b.patch target/r6-base-keep/r6-part-b.sha256`
  prints exactly these 4 lines (anything else: stop):
  ```
  2d083712c094d3cd1cdf85c3dba517e629482974e9905b4a20c0f67eec3cb3d1  target/r6-base-keep/r6-part-a.patch
  96941c0a9dbcf092ff67eb2311b645df03b0f09325c53baf746274f9d9c85ce9  target/r6-base-keep/r6-part-a.sha256
  3ee3f8d11884b1fba5ec4d32684ac90258a4da3b8f1103a036226d817fdd65c7  target/r6-base-keep/r6-part-b.patch
  36cc8da8c13c29bf223508e12576152b392ecd76aa8338b8c74e0fca2ef05ed3  target/r6-base-keep/r6-part-b.sha256
  ```
  If one of these four files is missing under `target/r6-base-keep/` (not: present with another
  hash), it is copied back from the second copy (D-R6-25) and the command above is run again:
  `mkdir -p target/r6-base-keep && cp ~/.local/share/inkterm-refactor/r6-base-keep/<file> target/r6-base-keep/<file>`.
  The 4 lines must then be exactly those above; a hash that differs, or a file missing in both
  places: stop. The developer never writes to `~/.local/share/inkterm-refactor/`.
- **P-4** both patches apply to their base: the two `git apply --check` lines of sections 4 and
  5 print `rc=0` when their turn comes (Part B's is checked on the tree at commit A).
- **P-5** `git config --get core.hooksPath; ls .git/hooks | grep -v '\.sample$'` prints nothing.
- **P-6** Commit approval is recorded (D-R6-23): the owner approved step 6 on 2026-12-07, and
  the owner's rule relayed with the request is that the commits of the step are made locally,
  each by the coordinator right after the independent review of its staged diff says PASS,
  with no push and no trailer. The developer never commits: he runs only the staging block of
  13.x, stops and hands off; the coordinator runs the commit block.
- **P-7** The items of section 21 are ruled and the rulings are recorded in section 14 as new
  D-R6 ids. **Holds at draft 2:** O-1..O-9 were ruled on 2026-12-07 and are recorded as
  D-R6-37..D-R6-45; section 21 has no open item. The build may start once this draft's
  independent review says PASS.

The coordinator line `go ci full` means the owner is at the Mac with the display awake for the
run. The developer starts the `just ci full` of AC-10 only after that line.

Execution order (D-R6-19; the owner's rule of D-R3-83: all code first, heavy gates once): Parts
A and B run only the fast gates before their commits: `just fmt-check`, the builds
(`cargo check` of AC-1 / AC-5, `just clippy`, the release build of AC-0 / AC-9), the listings
(AC-2 / AC-6, compile only), the named `cargo test` filters of AC-3 and AC-8 (seconds each),
`just ci fast` (`fmt-check`, `clippy-fast`, `test-unit`) and `arch_rules` (21 tests). The `test`
stage, every `e2e-*` stage, `wanderer-hook-guard`, the bench stages and the session-server run
of section 8 item 2 run only in step 9, once, on the final tree. BASE gets no `just ci full`
run of its own: its reference is the step 5 record of the same code (D-R6-18).

| # | Step | Done when |
|---|---|---|
| 1 | Live-app listing `before` (19.1) | file written |
| 2 | AC-0 (BASE capture) | as AC-0 |
| 2a | Live-app check `after-1` | `cmp` exits 0 |
| 3 | Part A: the apply block of section 4 | every line prints its value; `git status --short` prints exactly the 23 lines of block S-A below |
| 4 | Gates of Part A: AC-1, AC-2, AC-3, AC-4 | as stated |
| 4a | Live-app check `after-2` | `cmp` exits 0 |
| 5 | Hand-off of Part A; the staging block of 13.1; stop. The coordinator has the staged diff reviewed and, after review PASS, runs the commit block of 13.1 (P-6) | commit A exists; `target/r6-commit-a.txt` holds its sha |
| 6 | Part B: the apply block of section 5 | every line prints its value; `git status --short` prints exactly the 15 lines of block S-B below (16 when a D-R6 ruling was recorded in this spec after commit A: then ` M docs/specs/refactor-step6.md` is the last ` M` line, after ` M docs/MAP.md`) |
| 7 | Fast gates of Part B: AC-5, AC-6, AC-7, AC-8, AC-9, AC-13 (no `just ci full`) | as stated |
| 7a | Live-app check `after-3` | `cmp` exits 0 |
| 8 | Hand-off of Part B; the staging block of 13.2; stop. After review PASS the coordinator runs the commit block of 13.2 | commit B exists |
| 9 | Final heavy block on the committed tree, each gate once: after the line `go ci full`, AC-10 (`caffeinate -dimsu just ci full`), then AC-11, then AC-12; then the final-block report to the coordinator (the outputs of AC-10, AC-11 and AC-12 named there) | every gate as stated; any failure: H-STOP below |
| 9a | Live-app check `after-4` | `cmp` exits 0 |
| 10 | Only after step 9 passed: section 17 of this spec filled (D-R6-31); the staging block of 13.4; AC-14; hand-off of the record; stop. After review PASS the coordinator runs the commit block of 13.4 | commit D exists |

**H-STOP (D-R6-29).** A heavy gate of step 9 that fails (a stop of AC-10, AC-11 or AC-12; step
10 has not started, so section 17 is still unfilled): the developer stops, reports the failing
output and the files named in that gate, and changes nothing. The coordinator rules the fix:
its exact edits, the counts it changes, and whether it lands as **(a)** a fix-up amend of
commit B or **(b)** a new **commit C** (13.3). The developer then:

1. makes exactly the ruled edits, `cargo fmt --all`, and runs the fast gates of step 7 with the
   counts of the ruling;
2. runs the staging block of 13.3 with the paths the ruling names; stops; the coordinator has
   the staged diff reviewed and, after review PASS, runs the 13.3 commit block of the ruled
   form (a) or (b);
3. moves the artifacts of the failed try aside, with `n` = 1 for the first fix, 2 for the
   second, and so on (exactly):
   ```bash
   n=1; mkdir target/r6-final-try$n && for x in target/r6-b-artifacts/ci-full-last.txt target/r6-b-artifacts/loadavg-ci-full.txt target/r6-b-artifacts/e2e-sound-rerun.txt target/r6-b-artifacts/loadavg-e2e-sound-rerun.txt target/r6-b-artifacts/e2e-wake.log target/r6-b-artifacts/ss-tests.txt; do if [ -e "$x" ]; then mv "$x" target/r6-final-try$n/; fi; done; ls target/r6-final-try$n
   ```
4. runs step 9 again from its start (after a new `go ci full`); a second failure is H-STOP
   again.

Block S-A (`git status --short` after step 3):

```
 M .gitignore
 M crates/inkterm-app/src/act/workspace.rs
 M crates/inkterm-app/src/app.rs
 M crates/inkterm-app/src/layout/mod.rs
 M crates/inkterm-app/src/layout/model.rs
 M crates/inkterm-app/src/layout/session.rs
 M crates/inkterm-app/src/layout/space.rs
 M crates/inkterm-app/src/soak.rs
 M crates/inkterm-app/src/win/events.rs
 M crates/inkterm-app/src/win/frame.rs
 M crates/inkterm-app/src/win/panes.rs
 M crates/inkterm-app/src/win/sidebar.rs
 M crates/inkterm-app/src/win/sidebar_e2e.rs
 M crates/inkterm-app/src/win/sidebar_input.rs
 M crates/inkterm-app/src/win/sidebar_rename.rs
 M crates/inkterm-app/src/win/tabbar.rs
 M docs/MAP.md
?? crates/inkterm-app/src/layout/session_file_tests.rs
?? crates/inkterm-app/src/layout/trace_tests.rs
?? crates/inkterm-app/tests/data/
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
?? docs/specs/refactor-step6.md
```

Block S-B (`git status --short` after step 6):

```
 M .gitignore
 M crates/inkterm-app/src/app.rs
 M crates/inkterm-app/src/audit_b_tests.rs
 M crates/inkterm-app/src/layout/mod.rs
 M crates/inkterm-app/src/layout/model.rs
 M crates/inkterm-app/src/layout/session.rs
 M crates/inkterm-app/src/layout/session_file_tests.rs
 M crates/inkterm-app/src/layout/space.rs
 M crates/inkterm-app/src/layout/tests.rs
 M crates/inkterm-app/src/layout/window.rs
 M crates/inkterm-app/src/session_glue.rs
 M crates/inkterm-app/src/win/panes.rs
 M docs/MAP.md
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
```

(The tracked and untracked lines of both blocks except the `.gitignore` and `docs/specs` lines
were printed by `git status --short` in the spike copy after each apply.) Nothing is committed
between the steps of one part. A live-app step is never skipped.

---

## 12. Acceptance criteria

Every cargo command that builds, checks, tests, lints or lists is written in full below and
carries `--locked --offline`; `cargo fmt --all` and `cargo nextest --version` take neither flag
and are written as shown. `BASE=15be1ba`: every command that uses `$BASE` runs in the same shell
call as the assignment `BASE=15be1ba`, and every command that uses `${U[@]}` in the same shell
call as the `U=(...)` line of section 8 item 1. `CA` stands for `"$(cat target/r6-commit-a.txt)"`
and is typed in full.

Shared shell definitions used below: every shell call that uses `X`, `SS`, `GN6` or `RT6`
first runs that definition (the line, or for `GN6` its 13 lines) of this block in the same call.

```bash
X='^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) '      # the five absolute-number bench stages
SS() { cargo test -p inkterm-mux --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-mux-proto --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-term --lib --locked --offline -- tests::mirror tests::pty 2>&1 | grep '^test result'; }   # section 8 item 2
RT6() { cargo test --locked --offline -p inkterm-app --lib "$1" 2>&1 | grep '^test result' | sed -E 's/; [0-9]+ measured.*//'; }   # one named filter of the app's library tests
GN6() { S=crates/inkterm-app/src; n() { wc -l | tr -d ' '; }
  echo "G1 $(grep -rn 'model\.window\b' $S | n)"
  echo "G2 $(grep -rnE '\b(sync_active|mirror_order|remove_tab_storage|sidebar_from_window|assert_mirror)\b' $S | n)"
  echo "G3 $(grep -rnE '\bself\.window\.' $S/layout/model.rs $S/layout/space.rs | n)"
  echo "G4 $(for p in Window Workspace TabMoved StoredWindow; do grep -c "^pub struct $p {\$" $S/layout/window.rs; done | tr '\n' ' ')"
  echo "G5 $(grep -c '^    pub window: Window,$' $S/layout/model.rs) $(grep -c '^    pub(super) store: HashMap<TabId, Tab>,$' $S/layout/model.rs)"
  echo "G6 $(grep -rnE '\bWorkspace::new\(\)|window::Workspace\b|\bTabMoved\b' $S | n)"
  echo "G7 $(grep -rnE '\bLayoutWindow\b' $S | n)"
  echo "G8 $(grep -c '^mod hook_guard {$' $S/layout/space.rs)"
  echo "G9 $(grep -rnE '\bassert_model\b' $S | n)"
  echo "G10 $(grep -rnE 'Session::capture\(' $S | n)"
  echo "G11 $(grep -rnE '\b(fn follow_shown|fn store_tab|fn session_window|fn window_id|fn shown_id|fn order)\b' $S/layout | n)"
  echo "G12 $(grep -rnE 'model\.(tabs\(\)|tab_at|tab_count|active_tab|active_tab_mut|active_index|tab\(|tab_mut|index_of|tab_of|rename_tab|note_activity|note_bell|set_frame|set_fullscreen)' $S | n)"; }
```

`GN6` prints 12 lines, named G1 to G12; the `G4` line ends with one space. (Spike: the
definition as printed here was sourced in `bash` and in `zsh` on the tree at commit B and
printed the 12 lines of AC-7 in both.)

- **AC-0 BASE capture (before the first edit).** In this order:
  1. `test ! -e target/r6-base-artifacts && echo ok` prints `ok` (else stop).
  2. `target/r2-list.sh target/r6-base-artifacts lib` prints exactly
     `default tests=1841 ignored=50`, `e2e tests=792 ignored=57`, `soak tests=692 ignored=3`.
  3. `just ci fast; cp target/ci/last.txt target/r6-base-artifacts/ci-fast-last.txt`; the file
     has `stage test-unit PASS ... passed=1156 failed=0 ignored=4 runner=nextest`.
  4. The full-gate reference of BASE is sourced, not run (D-R6-18). Each line prints the value
     in its comment:
     ```bash
     git diff --name-only 80df644 15be1ba | tr '\n' ' '                                  # docs/specs/refactor-step5.md
     sed -n 1p target/r5-b-artifacts/ci-full-last.txt | grep -c '^ci full FAIL .* sha=80df644 .* pass=26 fail=1 skip=2$'   # 1
     cp target/r5-b-artifacts/ci-full-last.txt target/r5-b-artifacts/loadavg-ci-full.txt target/r5-b-artifacts/ss-tests.txt target/r5-b-artifacts/e2e-wake.log target/r6-base-artifacts/
     grep -c '^stage test PASS .* passed=1796 failed=0 ignored=50' target/r6-base-artifacts/ci-full-last.txt   # 1
     grep -c '^stage ' target/r6-base-artifacts/ci-full-last.txt                         # 29
     awk '$1=="stage"{print $2, $3}' target/r6-base-artifacts/ci-full-last.txt | grep -v ' PASS$' | tr '\n' ';'   # e2e-hotkey SKIP;bench-wanderer FAIL;bench-stroke-gpu SKIP;
     awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r6-base-artifacts/ci-full-last.txt > target/r6-base-artifacts/e2e-sound-final.txt; cat target/r6-base-artifacts/e2e-sound-final.txt   # e2e-sound PASS
     grep -c '^test result' target/r6-base-artifacts/ss-tests.txt                        # 5
     grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' target/r6-base-artifacts/e2e-wake.log   # key e2e: focused_marks=2 other_marks=0
     ```
     (`bench-wanderer FAIL` is BASE's own status: an absolute-number gate, recorded NOT
     VERIFIED in step 5.)
  5. `cargo build --release --locked --offline -q -p inkterm-app --bin inkterm && cp target/release/inkterm target/r6-base-artifacts/inkterm-release`
     (the binary is never run; AC-9 reads its strings).
  6. The structural numbers of BASE: `GN6` prints exactly
     ```
     G1 32
     G2 82
     G3 47
     G4 1 1 1 0 
     G5 1 0
     G6 22
     G7 5
     G8 1
     G9 0
     G10 13
     G11 0
     G12 0
     ```
  Any other number or output: stop and report.
- **AC-1 (A) Builds clean.** Each of these three lines prints `rc=0` and then `0`:
  ```bash
  cargo check --locked --offline -p inkterm-app --all-targets > target/r6-check-default.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r6-check-default.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features e2e-hooks > target/r6-check-e2e.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r6-check-e2e.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features soak > target/r6-check-soak.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r6-check-soak.txt
  ```
  and `just clippy` exits 0 (spike: the three `clippy` commands of that recipe exited 0).
- **AC-2 (A) Listings.** `target/r2-list.sh target/r6-a-artifacts lib` prints
  `default tests=1848 ignored=50`, `e2e tests=799 ignored=57`, `soak tests=699 ignored=3`. For
  each `n` of `default`, `e2e`, `soak`,
  `diff target/r6-base-artifacts/list-$n.txt target/r6-a-artifacts/list-$n.txt | grep '^[<>]' | LC_ALL=C sort`
  prints exactly these 7 lines:
  ```
  > inkterm-app layout::session_file_tests::a_restore_that_fails_puts_the_window_back
  > inkterm-app layout::session_file_tests::capture_and_save_write_the_recorded_sample
  > inkterm-app layout::session_file_tests::the_damaged_sample_restores_and_saves_as_recorded
  > inkterm-app layout::session_file_tests::the_sample_of_a_build_before_spaces_restores_and_saves_as_recorded
  > inkterm-app layout::session_file_tests::the_sample_with_spaces_restores_and_saves_as_recorded
  > inkterm-app layout::trace_tests::the_run_is_the_same_twice
  > inkterm-app layout::trace_tests::the_tab_model_replays_the_recorded_run
  ```
  and for each `n`, `diff target/r6-base-artifacts/ign-$n.txt target/r6-a-artifacts/ign-$n.txt`
  prints nothing.
- **AC-3 (A) The recordings pass on BASE logic.** Each line prints the text in its comment
  (spike: as stated):
  ```bash
  RT6 layout::trace_tests::            # test result: ok. 2 passed; 0 failed; 0 ignored
  RT6 layout::session_file_tests::     # test result: ok. 5 passed; 0 failed; 0 ignored
  RT6 layout::                         # test result: ok. 127 passed; 0 failed; 0 ignored
  RT6 audit_b_tests::                  # test result: ok. 31 passed; 0 failed; 1 ignored
  RT6 session_glue::                   # test result: ok. 7 passed; 0 failed; 0 ignored
  test ! -e target/r6-actual && echo ok   # ok (no test left a differing output)
  ```
  Then `just ci fast; cp target/ci/last.txt target/r6-a-artifacts/ci-fast-last.txt`: every stage
  `PASS`; the file has `stage test-unit PASS ... passed=1163 failed=0 ignored=4 runner=nextest`.
  A test that fails here: stop and report the assertion text and the files under
  `target/r6-actual/`; the developer changes neither a test, nor a recorded file, nor the
  production code.
- **AC-4 (A) Nothing else changed.** Section 9 command: `running 21 tests`, `21 passed`.
  Section 8 item 1 W-1 and W-2 print `0` and `0`. `GN6` prints the 12 lines of AC-0 item 6 with
  these four lines instead of theirs: `G1 1`, `G3 60`, `G11 1`, `G12 41`.
  `shasum -a 256 -c target/r6-base-keep/r6-part-a.sha256 | grep -vc ': OK$'` prints `0`.
  `git diff "$BASE" --name-only | LC_ALL=C sort` (working tree, before commit A) prints exactly
  these 17 lines:
  ```
  .gitignore
  crates/inkterm-app/src/act/workspace.rs
  crates/inkterm-app/src/app.rs
  crates/inkterm-app/src/layout/mod.rs
  crates/inkterm-app/src/layout/model.rs
  crates/inkterm-app/src/layout/session.rs
  crates/inkterm-app/src/layout/space.rs
  crates/inkterm-app/src/soak.rs
  crates/inkterm-app/src/win/events.rs
  crates/inkterm-app/src/win/frame.rs
  crates/inkterm-app/src/win/panes.rs
  crates/inkterm-app/src/win/sidebar.rs
  crates/inkterm-app/src/win/sidebar_e2e.rs
  crates/inkterm-app/src/win/sidebar_input.rs
  crates/inkterm-app/src/win/sidebar_rename.rs
  crates/inkterm-app/src/win/tabbar.rs
  docs/MAP.md
  ```
  and `git status --porcelain --untracked-files=all | grep '^??' | LC_ALL=C sort` prints exactly
  these 14 lines:
  ```
  ?? crates/inkterm-app/src/layout/session_file_tests.rs
  ?? crates/inkterm-app/src/layout/trace_tests.rs
  ?? crates/inkterm-app/tests/data/r6/session-damaged.json
  ?? crates/inkterm-app/tests/data/r6/session-damaged.resaved.json
  ?? crates/inkterm-app/tests/data/r6/session-damaged.restored.txt
  ?? crates/inkterm-app/tests/data/r6/session-legacy.json
  ?? crates/inkterm-app/tests/data/r6/session-legacy.resaved.json
  ?? crates/inkterm-app/tests/data/r6/session-legacy.restored.txt
  ?? crates/inkterm-app/tests/data/r6/session-spaces.json
  ?? crates/inkterm-app/tests/data/r6/session-spaces.restored.txt
  ?? crates/inkterm-app/tests/data/r6/trace.txt
  ?? docs/specs/refactor-handoff.md
  ?? docs/specs/refactor-step1-progress.md
  ?? docs/specs/refactor-step6.md
  ```
- **AC-5 (B) Builds clean.** The three lines of AC-1 (they overwrite the three files) each print
  `rc=0` and `0`; `just clippy` exits 0 (spike: the three `clippy` commands exited 0).
- **AC-6 (B) Listings.** `target/r2-list.sh target/r6-b-artifacts lib` prints
  `default tests=1844 ignored=50`, `e2e tests=795 ignored=57`, `soak tests=695 ignored=3`.
  For each `n` of `default`, `e2e`, `soak`,
  `diff target/r6-a-artifacts/list-$n.txt target/r6-b-artifacts/list-$n.txt | grep '^[<>]' | LC_ALL=C sort`
  prints exactly these 6 lines:
  ```
  < inkterm-app layout::space::hook_guard::no_call_site_mutates_the_window_tabs_outside_the_adapter
  < inkterm-app layout::tests::close_pane_cascades_to_tab_and_window
  < inkterm-app layout::tests::closing_active_tab_activates_right_neighbour_then_left
  < inkterm-app layout::tests::move_tab_between_windows
  < inkterm-app layout::tests::tab_operations
  > inkterm-app layout::tests::tab_bar_visibility_by_mode
  ```
  and for each `n`, `diff target/r6-a-artifacts/ign-$n.txt target/r6-b-artifacts/ign-$n.txt`
  prints nothing.
- **AC-7 (B) The code is the spec's.** `GN6` prints exactly (spike):
  ```
  G1 0
  G2 0
  G3 0
  G4 0 0 0 1 
  G5 0 1
  G6 0
  G7 0
  G8 0
  G9 57
  G10 0
  G11 6
  G12 41
  ```
  Each command prints the value in its comment:
  ```bash
  git diff --quiet CA -- crates/inkterm-app/src/layout/trace_tests.rs crates/inkterm-app/tests/data; echo "rc=$?"   # rc=0 (the recordings and the trace test are those of commit A)
  git diff CA --numstat -- crates/inkterm-app/src/layout/session_file_tests.rs    # 6	4	crates/inkterm-app/src/layout/session_file_tests.rs
  git diff CA --numstat -- docs/MAP.md                                            # 4	3	docs/MAP.md
  wc -l < crates/inkterm-app/src/layout/window.rs | tr -d ' '                     # 161
  git status --porcelain --untracked-files=all -- crates | grep -c '^??'          # 0 (no new file)
  shasum -a 256 -c target/r6-base-keep/r6-part-b.sha256 | grep -vc ': OK$'        # 0 (the 12 files are the spike's, byte for byte)
  ```
  (the separators of the numstat lines are tabs). Section 8 item 1 W-1 and W-2 print `0` and
  `0`. `git diff CA --name-only | LC_ALL=C sort` prints exactly these 13 lines, plus the line
  `docs/specs/refactor-step6.md` at the end only when a D-R6 ruling was recorded in this spec
  after commit A:
  ```
  .gitignore
  crates/inkterm-app/src/app.rs
  crates/inkterm-app/src/audit_b_tests.rs
  crates/inkterm-app/src/layout/mod.rs
  crates/inkterm-app/src/layout/model.rs
  crates/inkterm-app/src/layout/session.rs
  crates/inkterm-app/src/layout/session_file_tests.rs
  crates/inkterm-app/src/layout/space.rs
  crates/inkterm-app/src/layout/tests.rs
  crates/inkterm-app/src/layout/window.rs
  crates/inkterm-app/src/session_glue.rs
  crates/inkterm-app/src/win/panes.rs
  docs/MAP.md
  ```
- **AC-8 (B) Fast gates: the recordings of BASE logic pass on the new storage.** Each line
  prints the text in its comment (spike: as stated):
  ```bash
  RT6 layout::trace_tests::            # test result: ok. 2 passed; 0 failed; 0 ignored
  RT6 layout::session_file_tests::     # test result: ok. 5 passed; 0 failed; 0 ignored
  RT6 layout::                         # test result: ok. 123 passed; 0 failed; 0 ignored
  RT6 audit_b_tests::                  # test result: ok. 31 passed; 0 failed; 1 ignored
  RT6 session_glue::                   # test result: ok. 7 passed; 0 failed; 0 ignored
  test ! -e target/r6-actual && echo ok   # ok
  ```
  Then `just ci fast; cp target/ci/last.txt target/r6-b-artifacts/ci-fast-last.txt`: every stage
  `PASS`; `test-unit passed=1159 failed=0 ignored=4`. Section 9 command: `running 21 tests`,
  `21 passed`. A failure of `layout::trace_tests` or `layout::session_file_tests` here means the
  new storage behaves differently from BASE, or would write or read the session file
  differently: **stop**; the recorded files are never edited.
- **AC-9 (B) The release build.**
  ```bash
  cargo build --release --locked --offline -q -p inkterm-app --bin inkterm; echo "rc=$?"                 # rc=0
  diff <(strings - target/r6-base-artifacts/inkterm-release | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u) <(strings - target/release/inkterm | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u) | wc -l | tr -d ' '   # 0
  strings - target/release/inkterm | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u | wc -l | tr -d ' '          # 8
  ```
  The binary is not run. (Spike: `rc=0`; 8 lines on the tree at commit B; an earlier spike
  build of Part B was compared with a BASE build and gave the same lines. Step 5's form of this
  check, `grep -E '^INKTERM_[A-Z0-9_]+$'`, selects nothing and is not used.)
- **AC-10 (step 9) Gates.** On the committed tree, after the line `go ci full`:
  `caffeinate -dimsu just ci full; cp target/ci/last.txt target/r6-b-artifacts/ci-full-last.txt; /usr/sbin/sysctl -n vm.loadavg > target/r6-b-artifacts/loadavg-ci-full.txt`.
  `test passed=1799 failed=0 ignored=50`; `wanderer-hook-guard passed=14`; `e2e-wake passed=2`.
  Stages `bench`, `bench-wanderer`, `bench-mark`, `bench-sidebar`, `bench-stroke-gpu` are
  absolute-number gates (D-R0-26a): a status or `fail bench` subject differing from BASE is
  recorded in the final-block report as NOT VERIFIED with loadavg, and the developer continues.
  Every other stage except `e2e-sound` must match BASE exactly, in status and in its
  `passed` / `failed` / `ignored` numbers (the `test` stage in status only: its count is the one
  above), or stop; `e2e-sound` follows the rule after the block (the real audio device,
  D-R3-82). The commands:
  ```bash
  X='^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) '
  diff <(awk '$1=="stage"{print $2, $3}' target/r6-base-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound ') <(awk '$1=="stage"{print $2, $3}' target/r6-b-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound ') | grep -c '^[<>]'
  #   prints 0 (no stage is added in step 6; `e2e-hotkey SKIP` is on both sides)
  diff <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' target/r6-base-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound \|^test ') <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' target/r6-b-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound \|^test ') | grep -c '^[<>]'
  #   prints 0 (every e2e stage, esc and the hook guard ran the same number of tests with the same results)
  grep -c '^stage test PASS .* passed=1799 failed=0 ignored=50' target/r6-b-artifacts/ci-full-last.txt   # 1
  diff target/r6-base-artifacts/e2e-sound-final.txt <(awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r6-b-artifacts/ci-full-last.txt)
  #   prints nothing: e2e-sound equals BASE's status; otherwise the rerun below
  diff <(awk '$1=="stage"{print $2, $3}' target/r6-base-artifacts/ci-full-last.txt | grep -E "$X") <(awk '$1=="stage"{print $2, $3}' target/r6-b-artifacts/ci-full-last.txt | grep -E "$X")
  diff <(grep -E '^fail (bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) ' target/r6-base-artifacts/ci-full-last.txt | awk '{print $2, $4}' | sort -u) <(grep -E '^fail (bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) ' target/r6-b-artifacts/ci-full-last.txt | awk '{print $2, $4}' | sort -u)
  #   the last two outputs and both loadavg-ci-full.txt files go into the final-block report, marked NOT VERIFIED
  ```
  The `e2e-sound` rule: when the `e2e-sound-final.txt` diff above printed anything, rerun that
  one stage once, right away, with exactly
  `caffeinate -dimsu just ci full e2e-sound; cp target/ci/last.txt target/r6-b-artifacts/e2e-sound-rerun.txt; /usr/sbin/sysctl -n vm.loadavg > target/r6-b-artifacts/loadavg-e2e-sound-rerun.txt`,
  then `awk '$1=="stage"{print $2, $3}' target/r6-b-artifacts/e2e-sound-rerun.txt` prints
  exactly `e2e-sound PASS` (pass) or exactly `e2e-sound FAIL` (**stop** and report; BASE's
  status is `e2e-sound PASS`, AC-0 item 4). Anything else: stop.
- **AC-11 (step 9) Tabs and panes on the real path (T-WAKE and T-KEY of step 3, the sidebar and
  the reopen stage).** Right after AC-10 (the `e2e-wake` stage of that run):
  ```bash
  log="$(awk '$1 == "logs" { print $2 }' target/r6-b-artifacts/ci-full-last.txt)e2e-wake.log"
  grep -o 'wake e2e: window=busy wakes=[0-9]*' "$log" | sed 's/.*=//'     # b: one line, b >= 20
  grep -o 'wake e2e: window=idle wakes=[0-9]*' "$log" | sed 's/.*=//'     # one line: 0
  grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' "$log"       # one line
  grep -o 'key e2e: focused_marks=[0-9]*' "$log" | sed 's/.*=//'          # f: one line, f >= 1
  grep -o 'other_marks=[0-9]*' "$log" | sed 's/.*=//'                    # one line: 0
  grep -o 'key e2e: error=[a-z-]*' "$log" | wc -l | tr -d ' '              # 0
  cp "$log" target/r6-b-artifacts/e2e-wake.log
  grep -c '^stage e2e-lamp PASS .* passed=3 failed=0 ignored=0' target/r6-b-artifacts/ci-full-last.txt      # 1
  grep -c '^stage e2e-sidebar PASS .* passed=4 failed=0 ignored=0' target/r6-b-artifacts/ci-full-last.txt   # 1
  grep -c '^stage e2e-reopen PASS .* passed=1 failed=0 ignored=0' target/r6-b-artifacts/ci-full-last.txt    # 1
  ```
- **AC-12 (step 9) Session-server code untouched and passing.** Right after AC-11:
  `SS > target/r6-b-artifacts/ss-tests.txt; diff <(sed -E 's/finished in [0-9.]+s//' target/r6-base-artifacts/ss-tests.txt) <(sed -E 's/finished in [0-9.]+s//' target/r6-b-artifacts/ss-tests.txt)`
  prints nothing; `grep -c '^stage bench-session-prov PASS ' target/r6-b-artifacts/ci-full-last.txt`
  prints `1`; section 8 item 1 W-1 and W-2 print `0` and `0`.
- **AC-13 (B) The session file code is not touched where the file is defined.** With `BASE`
  set, each line prints the value in its comment (spike: the two regions gave these hashes on
  the copy of BASE, on the tree at commit A and on the tree at commit B):
  ```bash
  git show "$BASE:crates/inkterm-app/src/layout/session.rs" | sed -n '/^pub const SESSION_VERSION/,/^pub struct Restored/p' | grep -vE '^[[:space:]]*///' | shasum -a 256 | cut -c1-64   # 5e595006369db2f1f7f50cee1909e7a7d2f4085dfbcb5b5385cd35b3da2c1398
  sed -n '/^pub const SESSION_VERSION/,/^pub struct Restored/p' crates/inkterm-app/src/layout/session.rs | grep -vE '^[[:space:]]*///' | shasum -a 256 | cut -c1-64   # 5e595006369db2f1f7f50cee1909e7a7d2f4085dfbcb5b5385cd35b3da2c1398
  git show "$BASE:crates/inkterm-app/src/layout/session.rs" | sed -n '/^    pub fn to_json/,/^pub struct Debounce/p' | shasum -a 256 | cut -c1-64   # f30d21eb00c73c1b26de25834b027ed8e3ddb545c1e177514e73ce850efb472a
  sed -n '/^    pub fn to_json/,/^pub struct Debounce/p' crates/inkterm-app/src/layout/session.rs | shasum -a 256 | cut -c1-64   # f30d21eb00c73c1b26de25834b027ed8e3ddb545c1e177514e73ce850efb472a
  git diff "$BASE" -- crates/inkterm-app/src/layout/session.rs | grep -cE '^[+-].*(serde|SESSION_VERSION|session\.json|0o600|0o700|Application Support)'   # 0
  ```
  The first region is the version constant and the four serde types (`Session`, `WindowState`,
  `TabState`, `PaneState`) without their doc comments: no key, no key order and no attribute
  changed. The second is `to_json`, `from_json`, `save`, `load`, `default_path` and
  `write_atomic`, byte for byte with comments.
- **AC-14 (step 10) Record, after the staging block of 13.4.** Each command prints the value in
  its comment:
  ```bash
  grep -c '^### R6-REC-[12] ' docs/specs/refactor-step6.md                                         # 2
  sed -n '/^## 17\. Results/,/^## 18\. Rollback/p' docs/specs/refactor-step6.md | grep -c '<'      # 0 (no placeholder left)
  git diff --cached --name-only                                                                    # docs/specs/refactor-step6.md (the only staged path)
  git diff --name-only                                                                             # .gitignore (the only unstaged change)
  ```
  and section 8 item 1 W-1 and W-2 print `0` and `0`.
- **AC-15 (all parts) Live app.** Every `cmp` of 19.1 exits 0.

---

## 13. Commits

Three commits (A, B, D), four when a heavy-gate fix lands as commit C (H-STOP); commit D holds
the records of section 17 only (D-R6-31). Local only: no push, no trailer of any kind (no
`Co-Authored-By`, no "Generated with" line; D-R6-23); never staged: `.gitignore`,
`docs/specs/refactor-step1-progress.md`, `docs/specs/refactor-handoff.md`, anything under
`target/`. No `git add -A`, `git add .` or `git commit -a`. Each lands only after its acceptance
criteria are met and the independent review of its staged diff against this spec says PASS; the
coordinator then makes it right away (P-6). Each subsection has a **staging block** (the
developer runs it, checks its output, then stops and hands off) and a **commit block** (the
coordinator runs it after the review PASS; every line of it, in order).

`UL` below stands for the two assignment lines `BASE=15be1ba` and `U=(...)` of section 8 item 1,
typed in full in the same shell call.

### 13.1 Commit A

Staging block (one `git add` line; the 27 files of list A and this spec):

```bash
git add -- crates/inkterm-app/src/act/workspace.rs crates/inkterm-app/src/app.rs crates/inkterm-app/src/layout/mod.rs crates/inkterm-app/src/layout/model.rs crates/inkterm-app/src/layout/session.rs crates/inkterm-app/src/layout/session_file_tests.rs crates/inkterm-app/src/layout/space.rs crates/inkterm-app/src/layout/trace_tests.rs crates/inkterm-app/src/soak.rs crates/inkterm-app/src/win/events.rs crates/inkterm-app/src/win/frame.rs crates/inkterm-app/src/win/panes.rs crates/inkterm-app/src/win/sidebar.rs crates/inkterm-app/src/win/sidebar_e2e.rs crates/inkterm-app/src/win/sidebar_input.rs crates/inkterm-app/src/win/sidebar_rename.rs crates/inkterm-app/src/win/tabbar.rs crates/inkterm-app/tests/data/r6/session-damaged.json crates/inkterm-app/tests/data/r6/session-damaged.resaved.json crates/inkterm-app/tests/data/r6/session-damaged.restored.txt crates/inkterm-app/tests/data/r6/session-legacy.json crates/inkterm-app/tests/data/r6/session-legacy.resaved.json crates/inkterm-app/tests/data/r6/session-legacy.restored.txt crates/inkterm-app/tests/data/r6/session-spaces.json crates/inkterm-app/tests/data/r6/session-spaces.restored.txt crates/inkterm-app/tests/data/r6/trace.txt docs/MAP.md docs/specs/refactor-step6.md
git diff --cached --name-only | LC_ALL=C sort
git diff --cached --numstat | awk '{a+=$1; d+=$2} END {print NR, d}'
```

The second command prints exactly these 28 lines (anything else: stop, nothing is committed):

```
crates/inkterm-app/src/act/workspace.rs
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/layout/mod.rs
crates/inkterm-app/src/layout/model.rs
crates/inkterm-app/src/layout/session.rs
crates/inkterm-app/src/layout/session_file_tests.rs
crates/inkterm-app/src/layout/space.rs
crates/inkterm-app/src/layout/trace_tests.rs
crates/inkterm-app/src/soak.rs
crates/inkterm-app/src/win/events.rs
crates/inkterm-app/src/win/frame.rs
crates/inkterm-app/src/win/panes.rs
crates/inkterm-app/src/win/sidebar.rs
crates/inkterm-app/src/win/sidebar_e2e.rs
crates/inkterm-app/src/win/sidebar_input.rs
crates/inkterm-app/src/win/sidebar_rename.rs
crates/inkterm-app/src/win/tabbar.rs
crates/inkterm-app/tests/data/r6/session-damaged.json
crates/inkterm-app/tests/data/r6/session-damaged.resaved.json
crates/inkterm-app/tests/data/r6/session-damaged.restored.txt
crates/inkterm-app/tests/data/r6/session-legacy.json
crates/inkterm-app/tests/data/r6/session-legacy.resaved.json
crates/inkterm-app/tests/data/r6/session-legacy.restored.txt
crates/inkterm-app/tests/data/r6/session-spaces.json
crates/inkterm-app/tests/data/r6/session-spaces.restored.txt
crates/inkterm-app/tests/data/r6/trace.txt
docs/MAP.md
docs/specs/refactor-step6.md
```

The third command prints `28 246` (28 staged files; 246 lines out, all of them Part A's: the
spec is a new file).

Commit block:

```bash
git commit -F - <<'EOF'
test: step 6 part A, Model accessors and recordings of the tab model

Callers read a window's tabs through model.window, the flat copy of
the tab order that the layout keeps next to the sidebar. Model now has
accessors for everything they read (tabs, tab_count, tab_at,
active_tab, active_index, tab, index_of, tab_of, rename_tab,
note_activity, note_bell, window_id, set_frame, set_fullscreen) and the
callers outside the layout use them. The accessors delegate to the
same fields as before.

Two recorded suites pin what the next commit must keep:
- trace_tests: a fixed pseudo-random run of 1000 operations on two
  windows; tabs, order, shown tab, marks, spaces and pane sizes after
  every operation are compared with tests/data/r6/trace.txt.
- session_file_tests: three session files (current shape, the shape
  written before spaces existed, a damaged file), what restoring each
  gives and the bytes the next save writes; a failed restore puts the
  window back.

No behaviour change.

Spec: docs/specs/refactor-step6.md (section 4, D-R6-4..D-R6-7).
EOF
git log -1 --format=%s    # test: step 6 part A, Model accessors and recordings of the tab model
git rev-parse HEAD > target/r6-commit-a.txt
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.2 Commit B

Staging block (one `git add` line; the 12 files of list B and this spec):

```bash
git add -- crates/inkterm-app/src/app.rs crates/inkterm-app/src/audit_b_tests.rs crates/inkterm-app/src/layout/mod.rs crates/inkterm-app/src/layout/model.rs crates/inkterm-app/src/layout/session.rs crates/inkterm-app/src/layout/session_file_tests.rs crates/inkterm-app/src/layout/space.rs crates/inkterm-app/src/layout/tests.rs crates/inkterm-app/src/layout/window.rs crates/inkterm-app/src/session_glue.rs crates/inkterm-app/src/win/panes.rs docs/MAP.md docs/specs/refactor-step6.md
git diff --cached --name-only | LC_ALL=C sort
```

Exactly these 13 lines (anything else: stop, nothing is committed):

```
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/audit_b_tests.rs
crates/inkterm-app/src/layout/mod.rs
crates/inkterm-app/src/layout/model.rs
crates/inkterm-app/src/layout/session.rs
crates/inkterm-app/src/layout/session_file_tests.rs
crates/inkterm-app/src/layout/space.rs
crates/inkterm-app/src/layout/tests.rs
crates/inkterm-app/src/layout/window.rs
crates/inkterm-app/src/session_glue.rs
crates/inkterm-app/src/win/panes.rs
docs/MAP.md
docs/specs/refactor-step6.md
```

(`docs/specs/refactor-step6.md` is staged in B only if it changed since commit A, by a
coordinator ruling recorded in section 14; if it did not change, the list has 12 lines, without
that line, and the `git add` reports nothing for it.)

Review note (D-R6-43): the independent reviewer of commit B's staged diff reads the ported
tests in `crates/inkterm-app/src/audit_b_tests.rs`, `crates/inkterm-app/src/layout/tests.rs`
and `crates/inkterm-app/src/session_glue.rs` line by line against the table of 5.7 (names and
assertions kept, each removed test covered as the table says). A review that did not do this
is not a PASS.

Commit block:

```bash
git commit -F - <<'EOF'
refactor: step 6 part B, one tab model: order and shown tab live in the sidebar

A window kept its tabs twice: in layout::window::Window (a flat list
with an active index) and in its inkterm_workspace::Sidebar (spaces,
tab order, shown tab). layout/space.rs kept the two equal by hand
(sync_active, mirror_order, remove_tab_storage). A third model,
Workspace, existed only to carry windows into the session file.

Model now stores each tab's split tree by TabId and nothing else: the
order and the shown tab are read from the sidebar. Window, Workspace,
TabMoved, the mirror helpers, the hook_guard text test and
Session::capture(&Workspace) are deleted. A restored window arrives as
a StoredWindow; the session file is built per window by
Model::session_window. Marks are cleared by one rule (follow_shown).

No behaviour change and no change of session.json: the recordings of
part A, made from the old code, pass unchanged. Tests of the deleted
Workspace model are ported to Model or removed (5 removed, 1 added).

Spec: docs/specs/refactor-step6.md (sections 5 and 6, D-R6-8..D-R6-17).
EOF
git log -1 --format=%s    # refactor: step 6 part B, one tab model: order and shown tab live in the sidebar
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.3 Commit C, or the fix-up amend of commit B (only on an H-STOP ruling)

Runs only when the coordinator ruled a fix under H-STOP; the ruling names the form, (a) amend or
(b) commit C, and the paths. Staging block (the developer):

```bash
git add -- <each path the ruling names, in the ruling's order>
git diff --cached --name-only | LC_ALL=C sort    # exactly the ruling's paths, LC_ALL=C sorted
UL; git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '; git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '    # W-1: 0, W-2: 0
```

Commit block, form (a), fix-up amend of commit B (the coordinator):

```bash
git commit --amend --no-edit
git log -1 --format=%s    # refactor: step 6 part B, one tab model: order and shown tab live in the sidebar
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

Commit block, form (b), commit C (the coordinator; the two angle-bracket fields are copied
verbatim from the ruling: its one-line summary and its D-R6 id):

```bash
git commit -F - <<'EOF'
fix: step 6, <the ruling's one-line summary>

Fix of a heavy gate of step 9 (H-STOP), as ruled by the coordinator.

Spec: docs/specs/refactor-step6.md (D-R6-29, <the ruling's D-R6 id>).
EOF
git log -1 --format=%s    # fix: step 6, <the ruling's one-line summary>
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.4 Commit D (records)

Runs in step 10, only after step 9 passed and section 17 is filled (D-R6-31). Staging
block:

```bash
git add -- docs/specs/refactor-step6.md
git diff --cached --name-only | LC_ALL=C sort    # exactly docs/specs/refactor-step6.md
```

Then AC-14; anything else: stop, nothing is committed.

Commit block (the coordinator, right after the review PASS of the staged diff):

```bash
git commit -F - <<'EOF'
docs: step 6 records

Fill section 17 of the step 6 spec: the commits of step 6, the test
listings of BASE, commit A and commit B, and the coordinator rulings of
the run. Records only: step 6 measures nothing (no bench A/B run).

Spec: docs/specs/refactor-step6.md (section 17, D-R6-31, D-R6-22).
EOF
git log -1 --format=%s    # docs: step 6 records
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

---

## 14. Decisions

| ID | Decision | Reason |
|---|---|---|
| D-R6-1 | Scope is migration row 6 only: one place for a window's tab order and shown tab. Whatever the architecture pages imply beyond the row is listed in section 21, not built | The request; one change per step |
| D-R6-2 | "The app's mirror" is read as `layout::window::Window` inside `Model` with the helpers that keep it equal to the sidebar; "the second session format" is read as the in-memory carrier `Workspace` / `Session::capture(&Workspace)`. The two schemas that make up the one file (the app's and the crate's `SpacesSession`, 1.1) both stay | These are the two duplicates of the tab model the code has. Merging the two schemas would move the session schema into the crate (O-2) and puts the bytes of the owner's file at risk for no gain named by the row. The reading is O-1 |
| D-R6-3 | The on-disk format does not change in any byte: same file, same path, same version 1, same keys in the same order, same permissions, same atomic write. No migration, no startup rewrite | Compatibility in both directions (R-2..R-4): the installed app and a rollback keep reading the same file; the owner's saved session keeps restoring |
| D-R6-4 | Two parts. A: accessors, caller migration and the recordings, all on BASE logic. B: the storage change | Commit A proves the recordings on the unchanged logic; commit B is then judged by recordings it did not write |
| D-R6-5 | The accessors of 4.1, with those names and signatures, are the only way code outside `layout/model.rs` and `layout/space.rs` reads a window's tabs | 32 uses of `model.window` become 0; the names say what callers ask, not how it is stored |
| D-R6-6 | T-R6-TRACE: seeds `[1, 2, 3, 5, 8]`, 200 operations each, xorshift64*, FNV-1a per operation, a full dump every 50 operations, ids as first-seen ordinals; one recorded file of 1634 lines | Deterministic on every machine and toolchain; small enough to review, wide enough to reach every operation of the adapter |
| D-R6-7 | T-R6-FILE: three sample files (current shape, the shape before spaces, a damaged file) produced by BASE's own production code in temporary directories; never from the owner's `session.json` | The request: real sample files from BASE code in isolated state; the owner's live state is hands-off |
| D-R6-8 | Storage is `store: HashMap<TabId, Tab>` in `Model`, with no order and no shown tab; `order()` reads the sidebar without allocating | The smallest structure that cannot disagree with the sidebar; a `Vec` in order would be a mirror again |
| D-R6-9 | One marks rule (`follow_shown`, `store_tab`) called where the shown tab can change; Q-1 kept | Reproduces what `Window` did implicitly; "user-visible behaviour identical" |
| D-R6-10 | `StoredWindow` (tabs and shown index of a window that is not open) and `Replaced` (the rollback value) are hand-over values without operations | A restore needs the tabs before a sidebar exists, and a failed restore needs the old state back |
| D-R6-11 | Deleted: the items of table 5.3 | They exist only to hold or to guard the duplicate |
| D-R6-12 | The session file is built per window (`Model::session_window`, `WindowState::capture`, `Session::new`); `Restored` carries `Vec<StoredWindow>`; windows are written in window-id order | Removes the carrier model; the bytes are the same (R-2) |
| D-R6-13 | Ids are taken in the same order as at BASE | R-5 |
| D-R6-14 | The restore stays two steps (`replace_window`, then `install_restored_sidebar`) | The shells are started at the sizes of the same layout as at BASE |
| D-R6-15 | `assert_mirror` becomes `assert_model` and checks the store against the sidebar (5.6) | The invariant that remains |
| D-R6-16 | Tests that named a deleted type are ported to `Model` with the same names and assertions; five tests are removed and one added (5.7) | They tested a model that no longer exists; what they pinned on the live model is pinned elsewhere, as 5.7 names per test |
| D-R6-17 | Part B does not change `layout/trace_tests.rs` or any recorded file, and in `layout/session_file_tests.rs` only the three helpers of 4.2 | The recordings are the proof; a recording edited in the commit it judges proves nothing |
| D-R6-18 | BASE gets no `just ci full` run: `15be1ba` differs from `80df644` only in `docs/specs/refactor-step5.md`, so step 5's final-block artifacts are the reference | Saves one 30-minute run (as D-R5-22) |
| D-R6-19 | Order: all code first with fast gates, each heavy gate once on the final tree | The owner's rule (D-R3-83) |
| D-R6-20 | Heavy gates: `caffeinate -dimsu just ci full` (AC-10), the wake and key checks of step 3 with the lamp, sidebar and reopen stages (AC-11), the session-server check (AC-12); empty-diff gates W-1, W-2, H-1 over the 103 paths of `U` | The step touches tab routing; the workspace crate and the session-server work must not be disturbed |
| D-R6-21 | Expected counts: Part A adds 7 tests; Part B removes 5 and adds 1 (7.4) | Measured on the library in the spike |
| D-R6-22 | No bench A/B and no other measurement | The row's gain is structural; the owner's rule is no A/B unless clearly needed. The unmeasured costs are O-5 |
| D-R6-23 | Commits are local, made by the coordinator right after each one's own review PASS; no push; no trailer of any kind | The owner's rule relayed with the request (P-6) |
| D-R6-24 | Living docs: lines of `docs/MAP.md` only. `ARCHITECTURE.md`, `docs/specs/target-architecture.md`, `docs/specs/sidebar.md` and the vault page are not edited | Smallest true update; stale pages are O-9 |
| D-R6-25 | Both parts are exact text: `target/r6-base-keep/r6-part-a.patch`, `r6-part-b.patch` and their manifests, with a second copy in `~/.local/share/inkterm-refactor/r6-base-keep/` (written and their four sha256 values verified in both places on 2026-12-07). P-3 checks the hashes and restores a missing file from the second copy | The developer never decides; `target/` is untracked and `cargo clean` deletes it (as D-R5-40, D-R5-47) |
| D-R6-26 | The patches are formatted; `cargo fmt --all -- --check` must be clean right after each apply | The formatter is the house style |
| D-R6-27 | The live app is hands-off; it is identified by executable path in a `before` listing and compared after every part (19.1) | Owner rule |
| D-R6-28 | STOP rule (19.3): the developer never decides | Owner rule of 2026-12-03 |
| D-R6-29 | H-STOP: a failed heavy gate is ruled by the coordinator as an amend of B or a commit C | As D-R5-34 |
| D-R6-30 | Structural gates G1..G12 prove the deletion (5.9) | "One tab model" is a claim about code that no longer exists; it is checked as such |
| D-R6-31 | Section 17 is filled after step 9 and committed as commit D, records only | As D-R5-37 |
| D-R6-32 | The recorded files live in `crates/inkterm-app/tests/data/r6/`; a mismatch writes to `target/r6-actual/` and never to a recorded file | Data next to the crate's tests and outside `src`; a failing run leaves a diffable output and cannot bless itself |
| D-R6-33 | No step of the build reads or writes a session file outside a `tempfile` directory; no step starts the app outside `just ci` (which runs automation, and automation writes no session file, 1.2) | The owner's live state |
| D-R6-34 | The spike: a `git archive` copy of `15be1ba` outside the repository; both parts written there until `fmt`, the three `clippy` runs, the release build and the library tests were clean; the differential of 5.8; the copy removed. Its result is the two patches | The request's recommended way; the developer applies exact text |
| D-R6-35 | AC-13 pins the session file code by hash: the version constant and the four serde types (without doc comments) and the functions from `to_json` to `write_atomic` (byte for byte) are those of BASE | A direct, mechanical statement of D-R6-3, independent of the tests |
| D-R6-36 | The release-binary check of AC-9 uses `grep -oE 'INKTERM_[A-Z0-9_]+'` | Step 5's form (`^...$`) selected no line (spike), so it compared nothing |
| D-R6-37 | (2026-12-07, owner; closes O-1) The reading of D-R6-2 stands: `session.json` stays byte-identical, both schemas (the app's and the crate's `SpacesSession`) are kept, and only the in-memory carrier `Workspace` / `Session::capture(&Workspace)` and the mirror `layout::window::Window` are deleted. Moving the session schema into `inkterm-workspace` is a later step (6b, or with step 7) | Owner ruling; the bytes of the owner's file are not put at risk in this step |
| D-R6-38 | (2026-12-07, coordinator; closes O-2) The further crate-map items (the split trees, the tab payload `layout/tab.rs`, `layout/tree.rs`, `layout/geom.rs`, the session schema `layout/session.rs` moving into the crate, and the duplicate pane membership checked by `assert_model`) go to the same later step as D-R6-37; out of scope for step 6 | One change per step (D-R6-1); the schema move needs its own compatibility plan |
| D-R6-39 | (2026-12-07, owner; closes O-3) The real-binary restore is accepted on (a) the library proof, T-R6-FILE on the BASE-produced samples (D-R6-7), plus (b) a manual check by the owner before the next install of a build that contains step 6: open several tabs in two windows, quit, reopen, confirm they restore. (b) is an owner action, not a builder step: no step of this spec performs it, it is recorded in section 17 (R6-REC-3) and section 20 as **NOT VERIFIED** until the owner reports it. No new e2e hook (option (c)) in step 6 | Owner ruling; the owner's live state is hands-off for the build (D-R6-33) |
| D-R6-40 | (2026-12-07, coordinator; closes O-4) Q-1 is kept exactly: a torn-off tab keeps its activity and bell marks in its new window, as at BASE (identical behaviour rule, section 6) | Step 6 changes no behaviour |
| D-R6-41 | (2026-12-07, coordinator on the owner's pattern of steps 4 and 5; closes O-5) No bench A/B; D-R6-22 stands. The bench stages of AC-10 run once and are recorded NOT VERIFIED (U-6) | The owner's rule: no A/B unless clearly needed |
| D-R6-42 | (2026-12-07, coordinator; closes O-6 and O-8) `StoredWindow` keeps its flat tab list and shown index as a hand-over value (O-6), and the recordings live in the new directory `crates/inkterm-app/tests/data/r6/` (O-8, D-R6-32), both as specified | Accepted as specified |
| D-R6-43 | (2026-12-07, coordinator; closes O-7) The five removed and seven ported tests of 5.7 are accepted; the reviewer of commit B reads the ported tests line by line against 5.7 (review note of 13.2) | The ported tests are the only check that the removed `Workspace` tests lost nothing |
| D-R6-44 | (2026-12-07, coordinator) The pre-build rulings D-R6-37..D-R6-45 are this spec's text at commit A; they are not repeated in R6-REC-2, which records only rulings made during the run | Keeps the record of the run separate from the spec's own decisions |
| D-R6-45 | (2026-12-07, coordinator; closes O-9) The stale citations in `docs/specs/target-architecture.md`, `ARCHITECTURE.md`, `docs/specs/sidebar.md` and the vault page are a docs follow-up after commit B; out of scope (D-R6-24 stands) | As D-R5-42 |
| D-R6-46 | (2026-12-07, spec review) 5.2: new tab and new space (`attach_tab`, `attach_space`) follow the `receive_tab` rule (`store_tab`, then `follow_shown(Some(id))`), not the read-`was`-before rule | Matches the patch of Part B; text fix only |
| D-R6-47 | (2026-12-07, spec review) 5.7: the removed rename assertion of `tab_operations` has no named replacement (covered by `Tab::set_title` and `layout/tests.rs:765`); the `Closed` results of `close_tab` / `close_pane` and `close_pane(unknown) == None` are pinned only by T-R6-TRACE hashes | Accepted under D-R6-43; text fix only |
| D-R6-48 | (2026-12-07, spec review) Q-1 (U-10, R-7) is pinned by the trace hashes only; a reviewer probe confirmed it at commits A and B; no named test is added | Accepted; D-R6-40 stands |
| D-R6-49 | (2026-12-07, spec review) Text fixes: `window_id()` already exists at commit A, only `session_window` is new at B (5.1); `target/r6-actual` resolves from `CARGO_MANIFEST_DIR` to the repository's `target/`, not `CARGO_TARGET_DIR` (4.2); `docs/MAP.md` line counts are not maintained for `layout/model.rs`, stale since BASE (5.9) | Text matches the patches; no patch, hash or keep file changes |

## 15. Unverified statements (collected)

The spike (D-R6-34) proved the build-time statements; they are listed with their result so that
nothing silently changes status. What stays unverified needs the real gates (the app's
integration and e2e tests never ran outside `just ci`).

| # | Statement | Status | Checked by |
|---|---|---|---|
| U-1 | The tree compiles and lints clean after each part in the default, `soak`, `e2e-hooks` configurations; release at commit B | **proven (spike)**: the three `clippy --all-targets -D warnings` runs rc=0 on both trees; release build rc=0 at commit B. The three `cargo check` lines of AC-1 / AC-5 themselves were not run (clippy covers them) | AC-1, AC-5, AC-9 in the repository |
| U-2 | The recordings pass on BASE logic (commit A) and unchanged on the new storage (commit B) | **proven (spike)**: 691 and 687 library tests passed; the filters of AC-3 and AC-8 printed the stated lines on the tree at commit B, and `layout::` 127 / 123 | AC-3, AC-8 |
| U-3 | The listing totals of 7.4 for commits A and B, `test-unit` 1163 / 1159, `test` 1799 | **computed**, not run: BASE's sourced numbers plus the measured difference of the library's test names (+7, then -4) | AC-2, AC-3, AC-6, AC-8, AC-10 |
| U-4 | The structural numbers G1..G12 of 5.9 | **proven (spike)** at BASE, commit A and commit B | AC-0, AC-4, AC-7 |
| U-5 | Behaviour is identical beyond the recorded 1000 operations | **partly proven (spike)**: 120000 operations byte-identical, before two later edits (5.8) | AC-8; AC-10 (every stage) |
| U-6 | The cost of `tabs()` allocating and of the `HashMap` lookups is not noticeable | **not verified** (no A/B, D-R6-22) | the bench stages of AC-10 run once and are recorded NOT VERIFIED (D-R6-41) |
| U-7 | The integration and e2e suites (`crates/inkterm-app/tests/it`, every `e2e-*` stage, the render goldens) pass on the patched tree | **not verified**: the spike ran only the library unit tests | AC-10, AC-11 |
| U-8 | A session file restores through the real app exactly as at BASE (frames, shells started in the saved folders, the saved spaces) | **not verified and not verifiable by an existing gate**: no suite restores a session through the real binary (1.2). The library path from file bytes to `Model` and back is pinned (4.2); the window glue around it (`Win::restore_layout`, `app.rs`) changed only in types (5.5) | review of commit B; the owner's check of D-R6-39 (R6-REC-3), NOT VERIFIED until he reports it |
| U-9 | The release binary carries the same `INKTERM_*` names as BASE's | **partly proven (spike)**: an earlier spike build of Part B equalled a BASE build; the final tree printed 8 lines but was not compared again | AC-9 |
| U-10 | Q-1 is preserved | **proven (spike)** as far as T-R6-TRACE reaches `adopt_window` (two of the 22 kinds of operation); no test names it: pinned by the trace hashes only; a reviewer probe confirmed it holds at commits A and B (accepted, D-R6-48) | review of commit B against 5.2 |
| U-11 | `git apply --check` of Part B on the tree at commit A, and both manifests | **proven (spike)** on a clean copy (round trip of section 5); Part A's check also on the repository itself | the apply blocks |
| U-12 | `target/r2-list.sh` and `just ci fast` behave on the patched tree as on BASE (the new directory `tests/data` and the 141 KB `trace.txt` disturb no script) | **partly proven (spike)**: `scripts/ci/meta.sh` exited 0 on the copy at commit B; the listing script and `just ci` were not run | AC-2, AC-3 |

## 16. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| The new storage differs from BASE on a path the recordings do not reach | A wrong shown tab, stale or missing marks, a wrong order after a move | 22 kinds of operation with refusals, 1000 recorded steps and 120000 compared in the spike; every existing layout, audit and sidebar test still runs; the e2e stages of AC-10 and AC-11 |
| The session file changes in a byte | The installed app or a rollback reads it differently; the owner's saved session restores differently | D-R6-3; three byte-exact sample tests; AC-13's hashes; R-4 |
| A restore through the real window differs although the library path is equal | A restored window with wrong sizes or spaces after the next start of a new build | The glue changed in types only (5.5); the rollback path is pinned (R-6); not covered by a real-binary gate; the owner checks a restore before the next install (D-R6-39, R6-REC-3) |
| The patch files are lost or altered before the build | A part cannot be applied, or a different text is applied | P-3 checks the four sha256 values; the manifests are checked after each apply; second copy (D-R6-25) |
| Collision with the session-server work or with the workspace crate | WP-SS breaks | No file of those crates is edited; section 8, AC-12 |
| The removed tests pinned something nothing else pins | A regression goes unnoticed later | 5.7 names for each removed test what covers it; the reviewer reads the ported tests line by line against that table (D-R6-43, 13.2) |
| `tabs()` allocates per call on the frame path | Frame time | Not measured (D-R6-41); the bench stage of AC-10 is recorded |
| A test disturbs the owner's running Inkterm | Lost work | Tests run only through `just ci` (isolated state) and `cargo test` (no app); the new tests start nothing; live-app listing before and after every part; no signal by name (19.1) |
| The `e2e-sound` stage flakes on the real audio device | A false stop | The rerun rule of AC-10 (D-R3-82) |

## 17. Results

Filled in step 10, after step 9 passed, by the developer from the named files only, and
committed as commit D (13.4, D-R6-31). Every angle-bracket placeholder below is replaced, no
other text is typed. The three headings below are unique in this file; R6-REC-3 is not
filled by the developer.

### R6-REC-1 Commits and counts

BASE `15be1ba`; commit A `2b16e9f`; commit B `e579d93`; commit C `none`.

| Listing | BASE | Commit A | Commit B |
|---|---|---|---|
| default | 1841/50 | 1848/50 | 1844/50 |
| e2e | 792/57 | 799/57 | 795/57 |
| soak | 692/3 | 699/3 | 695/3 |

(each cell is tests/ignored: tests = `wc -l target/r6-SIDE-artifacts/list-NAME.txt | awk '{print $1}'`,
ignored = `wc -l target/r6-SIDE-artifacts/ign-NAME.txt | awk '{print $1}'`, with SIDE `base`,
`a`, `b` for the columns BASE, Commit A, Commit B and NAME `default`, `e2e`, `soak` for the rows.
Commit A: `git rev-parse --short "$(cat target/r6-commit-a.txt)"`. Commit B:
`git log --format=%h --grep='^refactor: step 6 part B' -1`. Commit C:
`git log --format=%h --grep='^fix: step 6' -1`, or the word `none` when that prints nothing.
This paragraph stays as written.)

### R6-REC-2 Coordinator rulings

(Rulings made during the run only; the pre-build rulings D-R6-37..D-R6-45 are in section 14,
D-R6-44.)

D-R6-50 (2026-12-08, coordinator ruling on the review of commit B): in `closing_tabs_moves_the_active_index_correctly` the old `assert!(ws.windows().is_empty())` was dropped because `Model` has no window list; `Closed::Window` is still asserted.

### R6-REC-3 Owner restore check (owner action, not a builder step)

Status: **NOT VERIFIED.** Before the next install of a build that contains step 6, the owner
opens several tabs in two windows, quits, reopens and confirms that they restore (D-R6-39).
This status stays as written at commit D; the coordinator records the owner's report later.

## 18. Rollback

Parts A and B are one commit each, and an H-STOP fix is commit C or an amend of B. **There is
no data, file-format or state migration**: `session.json` has the same bytes before and after
(D-R6-3), so a rollback needs no conversion and a file written by either build is read by the
other; no setting and no file syntax changes; the shipped app (`/Applications/Inkterm.app`) is
not built, replaced or signalled by any step. Commit D changes this spec only.

- **Triggers:** an AC count that differs; a non-empty diff of section 8 item 1; a ci stage
  whose status or test counts differ from BASE's; a recording that fails; any behaviour report
  from the owner (a wrong tab shown after a close, a move or a space switch; a mark that stays
  or is missing; a wrong tab order in the tab bar or the sidebar; a session that restores with
  other tabs, spaces, sizes or folders than it was saved with).
- **Before a commit:** the developer does not restore anything on his own; he reports the state
  and the coordinator decides.
- **After commit B:** `git revert --no-edit <commit B>` brings back `Window`, `Workspace`, the
  mirror helpers and the removed tests and keeps Part A (the accessors and the recordings pass
  on both forms); about 2 minutes plus one rebuild. After commit D: revert D, then C when it
  exists, then B. Commit A is reverted only if its accessors or recordings themselves are
  unwanted (`git revert --no-edit <commit A>` after B's revert). A revert is a new commit: the
  developer only proposes the exact command; it runs after a fresh owner approval relayed by
  the coordinator.
- **Verify the rollback of B:** `GN6` (section 12) prints the lines of AC-4 (the 12 lines of
  AC-0 item 6 with `G1 1`, `G3 60`, `G11 1`, `G12 41`); the five `RT6` lines of AC-3 print
  their texts; `just ci fast` gives `test-unit ... passed=1163`.

## 19. Constraints for the implementer

### 19.1 The live app (D-R6-27)

- The live app is **any process whose executable path is under `/Applications/Inkterm.app`**.
  It, its config (`~/.config/inkterm/`), its state
  (`~/Library/Application Support/Inkterm/`, the session file among it), logs and
  `$(getconf DARWIN_USER_TEMP_DIR)inkterm-<uid>/` are hands-off: not written, not signalled, not
  read beyond the listing below. No pid is assumed anywhere. **`session.json` of the owner is
  never opened, copied or listed**, not even to compare.
- Listing, taken when no test of ours runs (`<name>` is `before`, `after-1`, `after-2`,
  `after-3`, `after-4`, as section 11 says):
  ```bash
  { for p in $(pgrep -x inkterm); do printf '%s %s\n' "$p" "$(ps -o comm= -p "$p")"; done; ls -l "$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/" 2>/dev/null; } > target/r6-liveapp-<name>.txt
  cmp target/r6-liveapp-before.txt target/r6-liveapp-after-<n>.txt
  ```
  A difference: stop and report; nothing is "fixed". (If the owner restarts the app during the
  work the pid line differs: that is reported, and the coordinator rules a new `before`.)
- No `pkill`, `killall` or `kill` by name. `kill <pid>` only for a pid whose
  `ps -o comm= -p <pid>` path is under this repository's `target/`, and only on a coordinator
  ruling. **Never a pid whose path is under `/Applications`.**
- Not run in step 6: `cargo run`, `just run`, `just bundle`, `just dist`, `just bench` (bare),
  `just soak`, `just latency-owner`, `tests/tools/baseline.sh`, any `inkterm` binary by hand
  (the release binaries of AC-0 and AC-9 are built and read with `strings`, never started).
- App starts happen only through `just ci ...` (isolated state and configuration). The tests of
  4.2 start no app, no window, no shell and no thread.

### 19.2 Repository rules

- Only the commits of section 13; no push, no stash, no `git worktree`, no `--no-verify`.
- No new crate or dependency; `Cargo.lock` byte-identical; no tool install.
- Only the files of section 0 are written in the repository; scratch only under `target/`
  (names `r6-*`). `target/r6-base-keep/` is read only: the developer never writes or deletes a
  file in it. `target/r6-actual/` is written only by a failing test and is never copied over a
  recorded file.
- No test is marked `#[ignore]`; no `std::env::temp_dir()` call is added (the patches add none).
- The only files created in the repository are the 11 new files of list A; nothing is renamed
  or deleted.

### 19.3 STOP rule (D-R6-28)

The developer stops, changes nothing further and reports to the coordinator (what was run, the
exact output, the state of the tree) when:

- a precondition fails;
- a command prints something other than its expected output and the spec names no next action;
- a patch does not apply, a manifest line is not `OK`, or a sha256 of P-3 differs;
- the compiler reports any error or warning on the patched tree;
- `clippy` or `rustfmt` asks for any change (the patches are clean in the spike);
- an existing test or a recording fails;
- anything requires a choice between two ways of doing it.

A stop is never resolved by the developer's own judgement, by a re-run "to see", by editing an
expectation or a recorded file, or by editing a file outside section 0. The coordinator's
ruling is written into section 14 as a new D-R6 id before the work continues.

## 20. Definition of done

- AC-0..AC-15 met; the outputs are in the hand-offs of Parts A and B and the final-block report
  of step 9 (with the NOT VERIFIED bench records of AC-10); section 17 filled and committed as
  commit D (AC-14).
- `layout::window::Window`, `Workspace`, `TabMoved`, `sync_active`, `mirror_order`,
  `remove_tab_storage`, `sidebar_from_window` and `Session::capture(&Workspace, ..)` no longer
  exist; a window's tab order and shown tab are read from its `inkterm_workspace::Sidebar`
  alone; `Model.store` holds the tabs by id.
- The recordings of commit A pass unchanged at commit B; the session file code of AC-13 is
  BASE's; the listings differ from BASE by exactly the names of AC-2 and AC-6.
- Independent review of each commit's diff against this spec says PASS; the commits as in
  section 13 (A, B, D, and C only after an H-STOP ruling), each made by the coordinator after
  its review PASS.
- `crates/inkterm-workspace`, `inkterm-term`, `inkterm-mux`, `inkterm-mux-proto` and every
  other path of `U` byte-identical to BASE.
- The live-app listing is identical before and after.
- **Owner action (D-R6-39, not a builder step):** before the next install of a build that
  contains step 6, the owner opens several tabs in two windows, quits, reopens and confirms
  they restore. **NOT VERIFIED** until the owner reports it (R6-REC-3); it does not block
  commits A, B or D.

---

## 21. Open for coordinator

All nine items are **closed** at draft 2 (2026-12-07); each ruling is recorded in section 14
(column Ruling). No item is open, so P-7 holds. Items that touch what the owner sees are
marked **(user-visible)**.

| # | Item | Recommendation | Ruling |
|---|---|---|---|
| O-1 | **The reading of row 6.** There is one session file. It is made of two schemas: the app's (windows, tabs, split trees, panes) and the workspace crate's `SpacesSession` (spaces, active space, sidebar), flattened into each window (1.1). This spec deletes the in-memory carrier `Workspace` / `Session::capture(&Workspace)` as "the second session format" and keeps both schemas and every byte of the file (D-R6-2). The file also stores each window's flat tab list and `active_tab` next to the spaces, so that builds before spaces can read it; that duplicate on disk stays too. If the row meant "one schema, owned by `inkterm-workspace`", that part is **not done by step 6** | Accept the reading for step 6; the schema move is O-2 and needs its own compatibility plan | **Closed, D-R6-37** (owner): the reading stands; schema move in a later step (6b or with step 7) |
| O-2 | **Beyond the row: the crate map** says `inkterm-workspace` owns "the only spaces, tabs, splits and panes model and the session format". After step 6 the split trees and the tab payload (`layout/tab.rs`, `layout/tree.rs`, `layout/geom.rs`) and the session schema (`layout/session.rs`) are still in the app, and a tab's pane membership still exists twice (the workspace crate's tab and the tree's leaves; `assert_model` checks them) | A follow-up step 6b with its own spec, or fold it into step 7; not in step 6 | **Closed, D-R6-38** (coordinator): to the same later step as D-R6-37; out of scope |
| O-3 | **(user-visible) No gate restores a session through the real binary.** Automation runs never write or read `session.json` (1.2), so `just ci full` cannot show that a real start of a new build restores the owner's saved session as before. The library path from file bytes to the window model and back is pinned byte for byte; the window glue changed in types only. The remaining risk is seen only at the first real start of a build that contains commit B (not in this step: no step installs or starts the app). Options: (a) accept the library proof; (b) before the owner installs such a build, a manual check by the owner: quit, copy `session.json` aside, start the new build, compare the restored windows, quit, `cmp` the rewritten file's structure; (c) a new e2e hook that lets an automation run load a session file from an isolated state directory (new production code, its own step) | (a) for step 6, and (b) as a note for the next install; (c) as a later step if wanted | **Closed, D-R6-39** (owner): (a) plus the owner's manual check before the next install (owner action, R6-REC-3, NOT VERIFIED until reported); no (c) |
| O-4 | **(user-visible, unchanged) Q-1:** a tab torn off into a new window keeps its activity and bell marks, although it is then the shown tab of that window. Step 6 keeps this exactly | Keep in step 6; fix in a follow-up if the owner wants it | **Closed, D-R6-40**: Q-1 kept exactly |
| O-5 | **No bench A/B is proposed.** `tabs()` allocates a `Vec` per call and tab lookups are `HashMap` reads; both are on per-frame paths (tab bar, relayout). An interleaved A/B of commit A against commit B with the `bench` and `bench-sidebar` stages would take about 75 to 80 minutes (step 5's estimate for the same kind of run) and, under D-R0-26a, would be judged on medians only | Do not run it; if a later profile shows the allocation, `tabs()` becomes an iterator in a follow-up | **Closed, D-R6-41**: no bench A/B |
| O-6 | `StoredWindow` still holds a flat list of tabs and a shown index. It is a hand-over value for a window that is not open yet (the sidebar is built from it), not a live model, and nothing keeps it beside an open window | Accept | **Closed, D-R6-42**: accepted as specified |
| O-7 | **Five tests are removed and seven fixtures or tests are ported** from the dead `Workspace` model to `Model` (5.7). The ported tests keep their names and assertions; the removed ones are covered as the table says | The reviewer of commit B reads `audit_b_tests.rs`, `layout/tests.rs` and `session_glue.rs` line by line against 5.7 | **Closed, D-R6-43**: accepted; the reviewer of commit B reads the ported tests line by line against 5.7 (13.2) |
| O-8 | **A new directory in the repository:** `crates/inkterm-app/tests/data/r6/` with 9 recorded files (the largest, `trace.txt`, is 141689 bytes). Step 5's untouched list named all of `crates/inkterm-app/tests`; step 6 narrows it to `crates/inkterm-app/tests/it` | Accept; the alternative (recordings inside `src/layout/`) puts data files among source files | **Closed, D-R6-42**: accepted as specified |
| O-9 | `docs/specs/target-architecture.md`, `ARCHITECTURE.md`, `docs/specs/sidebar.md` (D-SB-j describes the mirror) and the vault page cite `Window`, `mirror_order` and line numbers that vanish after commit B | A docs follow-up after commit B (as D-R5-42) | **Closed, D-R6-45**: docs follow-up, out of scope |
