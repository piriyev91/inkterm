# Refactor step 7, slice 7a: the crate `inkterm-core` exists and holds the sidebar's pure decisions (drop, keys, menus, rename), tested without the app - implementation specification

Status: **draft 2, 2026-12-08: the findings of the independent review of draft 1 (PASS-WITH-FIXES) applied; not yet reviewed again.** Step 7 of the 13-step migration
(`docs/specs/target-architecture.md:86`, row 7: "Extract `inkterm-core` feature by feature
(sidebar first), deleting each matching hook in the same step", gain "headless tests, a smaller
app crate, fewer feature combinations"). The owner approved step 7 on 2026-12-08 (relayed by the
coordinator). This spec builds **the first slice only (7a)**; slices 7b, 7c and 7d of row 7 are
deferred follow-ups (D-R7-39, section 21). Steps 3b, 4b, 5b, the step 6 follow-up (session schema into
`inkterm-workspace`) and steps 8 and later are out of scope; the session server
(`crates/inkterm-mux`, `crates/inkterm-mux-proto`, `docs/specs/session-server.md`) is not
touched. Decisions **D-R7-1..D-R7-43** (section 14). Section 21 lists the items raised for the
coordinator: O-1..O-9 are closed at draft 2 by the rulings D-R7-37..D-R7-43 (2026-12-08).

**Owner rule (in force from 2026-12-03): the spec decides everything before the build** (names,
paths, contents, commands, expected numbers); the developer never chooses. A point this spec does
not close is a gap: **the developer stops and reports it** (section 19.3).

Claims marked **(verified)** were checked on 2026-12-08 in `~/Documents/inkterm`, branch
`session-server`, HEAD `6a784ba` (`docs: step 6 records`), by reading the files cited or by the
read-only command named. **(spike)** = proven on 2026-12-08 in a throw-away copy of `6a784ba`
(`git archive`, outside the repository, own `CARGO_TARGET_DIR`, removed afterwards; D-R7-30):
both parts were written and applied there and `cargo fmt --all -- --check`, the three
`cargo clippy` runs of `just clippy`, `cargo check --all-targets` in the default, `e2e-hooks`
and `soak` builds, the release build, the app's library unit tests and the new crate's tests
ran; no app was started, and nothing ran in the repository except read-only commands.
**(sourced)** = taken from the step 6 record (`docs/specs/refactor-step6.md` section 17,
`target/r6-b-artifacts/`), not re-measured. **(computed)** = derived from a measured number by
the arithmetic shown. **(unverified)** = not yet run; section 15 collects those. Line numbers
are of the BASE tree; they are hints for the reviewer, not anchors: nothing in this step is
typed or searched for by hand.

Both parts are applied from patch files (D-R7-27); the patches are the normative text and are
formatted (`cargo fmt --all -- --check` is clean on both trees, spike).

---

## 0. Parts, files and order

| Part | What | Files written |
|---|---|---|
| A | Preparation in place, in the app crate, on BASE logic. The four pure sidebar modules lose every use of `winit`, `muda`, `tracing` and of other app modules: an owned key type replaces the `winit` key in the focus-mode key functions, the native (`muda`) menu is built in `menu_glue.rs`, the rename's name rule comes from `inkterm-workspace`, the double-click interval is defined once, and the tests that read app source files move next to the glue. One characterization suite, T-R7-REC, is recorded from BASE logic. **No behaviour change; no crate is added** | the 13 files of list A below, `docs/specs/refactor-step7.md` (this spec) |
| B | The move: the new workspace crate `crates/inkterm-core` gets the four modules as `inkterm_core::sidebar::{drop, keys, menu, rename}` (content unchanged except `pub(crate)` -> `pub`); the app depends on it and its callers are re-pointed. `ARCHITECTURE.md` and `docs/MAP.md` name the crate | the 32 paths of list B below; plus `docs/specs/refactor-step7.md` only when a D-R7 ruling was recorded after commit A |

List A (13 files; numstat in 4.6):

```
crates/inkterm-app/src/lib.rs
crates/inkterm-app/src/menu_glue.rs
crates/inkterm-app/src/sidebar_keys.rs
crates/inkterm-app/src/sidebar_menu.rs
crates/inkterm-app/src/sidebar_record_tests.rs           (new)
crates/inkterm-app/src/sidebar_rename.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/sidebar_focus.rs
crates/inkterm-app/src/win/tabbar.rs
crates/inkterm-app/tests/data/r7/double-click.txt        (new)
crates/inkterm-app/tests/data/r7/focus-keys.txt          (new)
crates/inkterm-app/tests/data/r7/names.txt               (new)
docs/MAP.md
```

List B (32 paths: 21 changed, 4 deleted, 7 new; numstat in 5.5):

```
ARCHITECTURE.md
Cargo.lock
Cargo.toml
crates/inkterm-app/Cargo.toml
crates/inkterm-app/src/act/workspace.rs
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/layout/mod.rs
crates/inkterm-app/src/layout/sidebar_drop.rs            (deleted: moved)
crates/inkterm-app/src/lib.rs
crates/inkterm-app/src/menu.rs
crates/inkterm-app/src/menu_glue.rs
crates/inkterm-app/src/sidebar_keys.rs                   (deleted: moved)
crates/inkterm-app/src/sidebar_menu.rs                   (deleted: moved)
crates/inkterm-app/src/sidebar_record_tests.rs
crates/inkterm-app/src/sidebar_rename.rs                 (deleted: moved)
crates/inkterm-app/src/win/ime.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/panes.rs
crates/inkterm-app/src/win/sidebar.rs
crates/inkterm-app/src/win/sidebar_focus.rs
crates/inkterm-app/src/win/sidebar_input.rs
crates/inkterm-app/src/win/sidebar_menu.rs
crates/inkterm-app/src/win/sidebar_rename.rs
crates/inkterm-app/src/win/tabbar.rs
crates/inkterm-core/Cargo.toml                           (new)
crates/inkterm-core/src/lib.rs                           (new)
crates/inkterm-core/src/sidebar/drop.rs                  (new: moved)
crates/inkterm-core/src/sidebar/keys.rs                  (new: moved)
crates/inkterm-core/src/sidebar/menu.rs                  (new: moved)
crates/inkterm-core/src/sidebar/mod.rs                   (new)
crates/inkterm-core/src/sidebar/rename.rs                (new: moved)
docs/MAP.md
```

Not touched by any part (the list `U` of section 8, 104 paths): every other crate
(`inkterm-term`, `-mux`, `-mux-proto`, `-render`, `-workspace`, `-input`, `-audio`, `-config`);
`crates/inkterm-app/tests/it`, `crates/inkterm-app/tests/data/r6`,
`crates/inkterm-app/proptest-regressions`; every file of `crates/inkterm-app/src` that is in
neither list (among them `arch_rules.rs`, `win/sidebar_e2e.rs`, `win/sidebar_glue.rs`,
`win/input.rs`, the whole `layout/` directory except `layout/mod.rs` and
`layout/sidebar_drop.rs`); `fuzz`, `clippy.toml`, `rustfmt.toml`, `deny.toml`, `justfile`,
`scripts`, `tests/tools`, `docs/specs/session-server.md`, `docs/specs/target-architecture.md`,
`docs/specs/sidebar.md`, `docs/specs/ci.md`, `docs/audit`, `docs/PERF.md`, `.github`,
`.config/nextest.toml`.

Order: AC-0 (BASE capture) -> Part A -> fast gates -> commit A -> Part B -> fast gates ->
commit B -> the heavy block, once, on the committed tree -> records (commit D). Section 11 has
the steps.

---

## 1. Facts this spec builds on

### 1.1 What the architecture asks of `inkterm-core` (verified)

- Crate map (`docs/specs/target-architecture.md:26`): `inkterm-core` (new) holds `AppState` and
  `update(&mut AppState, Msg) -> Vec<Effect>` with routing, bindings, sidebar, search, focus,
  overrides, settings preview and per-pane UI state; it may depend on `inkterm-types`,
  `inkterm-input`, `inkterm-workspace`, `inkterm-config` and never on `winit`, `wgpu`, the
  `objc2` family, `inkterm-term`, `inkterm-render`, `inkterm-audio` or the app.
- Migration row 7 (`docs/specs/target-architecture.md:86`) is quoted in the status line above.
- `inkterm-types` does not exist (verified: no `crates/inkterm-types`), and **no migration row
  creates it**; `Msg`, `Effect` and the owned key-event type are planned to live there.
- `inkterm-macos` does not exist; row 8 creates it.

### 1.2 The sidebar code at BASE (verified; line counts by `wc -l`)

The sidebar is 17 files and about 10000 lines in `crates/inkterm-app/src`. Four of them are
decision code that touches no window, GPU, shell or clock:

| File at BASE | Lines | What it decides | What ties it to the app at BASE |
|---|---|---|---|
| `layout/sidebar_drop.rs` | 631 | where a dragged row lands (`locate`, `resolve`) | nothing: it uses `inkterm_workspace` only |
| `sidebar_keys.rs` | 749 | workspace chords, Cmd+B, the focus mode's keys | `use winit::keyboard::{Key, NamedKey}` (`:11`), read by `focus_key` (`:125`) and `route_in_focus` (`:213`); three tests read app sources by `include_str!` (`win/sidebar_glue.rs`, `win/input.rs`, `win/ime.rs`) |
| `sidebar_menu.rs` | 768 | the context menus as data, menu ids | builds the `muda` menu (`append_all` `:344`, `build` `:381`), logs with `tracing::warn!("sidebar menu: {e}")` (`:374`), uses `crate::menu::{Shortcuts, item_accelerator}` (`:16`) |
| `sidebar_rename.rs` | 373 | the inline rename and the row double-click rule | `crate::layout::tab::sanitise_title` (`:11`), `crate::win::tabbar::DOUBLE_CLICK` (`:12`) |

Facts used by Part A:

- `layout/tab.rs:205` `sanitise_title` and `crates/inkterm-workspace/src/space.rs:190`
  `sanitise_name` have the same body: drop control characters, keep at most `TITLE_MAX_CHARS`
  (256) characters, trim, `None` when empty (verified by reading both; pinned by the recording
  `names.txt`, 4.5).
- `win/tabbar.rs:167` `DOUBLE_CLICK` is 500 ms.
- Callers of the four modules (verified by `grep`; 24 lines match the pattern of gate G2 at
  BASE): `app.rs:565-574`, `menu.rs:875,888,897`, `menu_glue.rs:91,441,451`, `win/ime.rs:261`,
  `win/sidebar.rs:29,474`, `win/sidebar_menu.rs:21`, `win/sidebar_input.rs:20,23`,
  `win/sidebar_focus.rs:18,321`, `win/sidebar_rename.rs:13`, `win/panes.rs:14`,
  `act/workspace.rs:9`, `win/mod.rs:368`; the module declarations are `lib.rs:59-63` and
  `layout/mod.rs:28`.

Not decision code today, and **not moved in this slice** (section 21, O-3): `SidebarFeed`
(`win/sidebar_glue.rs`, the status feed with its timers), `SidebarPaint` (`win/sidebar.rs`, the
draw list), the pointer and focus state of `win/sidebar_input.rs` / `win/sidebar_focus.rs`,
and `win/sidebar_e2e.rs`.

### 1.3 The sidebar's e2e hook at BASE (verified)

One environment variable, `INKTERM_SIDEBAR_E2E`, read by `win/sidebar_e2e.rs` (623 lines, built
only with the feature `e2e-hooks`):

| Hook value | What it does | Who uses it |
|---|---|---|
| `rows`, `hover` (gallery) | draws fixed sidebar states for a by-hand look | `tests/it/sidebar_gallery_e2e.rs`, an ignored test that no ci stage runs |
| `script:status`, `status2`, `idle`, `move` | drives real shells in a real window and reports what the sidebar shows | `tests/it/sidebar_e2e.rs`, 4 tests = the ci stage `e2e-sidebar` |
| `script:cpu`, `mem`, `bench64` | measures the frame loop and memory with a real window | `tests/it/sidebar_cpu.rs` = the ci stage `bench-sidebar`; `tests/tools/bench.sh:530,546`; `tests/tools/baseline.sh:148,160` |

Counters that exist only under `e2e-hooks`: `SidebarPaint::builds` (`win/sidebar.rs:137,279,289`)
and the counters and `report()` of `SidebarFeed` (`win/sidebar_glue.rs:77-89,240`).

Every one of these checks a real PTY, a real window or the frame loop. **None of them checks
anything that the four modules of 1.2 decide**, so no headless test of this slice replaces one
(D-R7-16).

### 1.4 `arch_rules` already knows the crate (verified)

`crates/inkterm-app/src/arch_rules.rs` (1116 lines): `inkterm-core` is in `KNOWN` (`:200`);
rule R-F2 (`:332-369`) says what the crate may reach (`inkterm-types`, `inkterm-input`,
`inkterm-workspace`, `inkterm-config`; no GUI crate; `objc2` crates only behind `notify`; never
`inkterm-term`, `-render`, `-audio`, `-mux`, the app) and rule R-7 (`:287`) forbids a direct
`objc2` / AppKit dependency. While the crate is absent the test prints, once per target triple,
`rule R-F2 inactive: inkterm-core absent` (verified at BASE: 2 such lines). The rules become
active by themselves when the crate appears; **no line of `arch_rules.rs` changes** (section 9).

### 1.5 Counts at BASE (sourced: step 6 record R6-REC-1, `target/r6-b-artifacts/`)

BASE is `6a784ba`. `git diff --name-only e579d93 6a784ba` prints only
`docs/specs/refactor-step6.md` (verified), so the artifacts of step 6's final block, taken on
`e579d93`, describe BASE's code.

| Item | Value | Source |
|---|---|---|
| listings (tests/ignored) | default 1844/50, e2e 795/57, soak 695/3 | `wc -l` of `target/r6-b-artifacts/list-*.txt`, `ign-*.txt` (verified) |
| `ci fast` | `stage test-unit PASS ... passed=1159 failed=0 ignored=4 runner=nextest` | `target/r6-b-artifacts/ci-fast-last.txt` (verified) |
| `ci full` header | `ci full FAIL run=20261208T060331Z-13938 sha=e579d93 dirty=1 t=1874s pass=26 fail=1 skip=2` | `target/r6-b-artifacts/ci-full-last.txt` line 1 (verified) |
| stages | 29; all `PASS` except `e2e-hotkey SKIP` (`reason=visible`), `bench-wanderer FAIL`, `bench-stroke-gpu SKIP` | same file |
| `test` | `passed=1799 failed=0 ignored=50` | same file |
| `esc` | `passed=267 failed=257 notrun=43` | same file |
| `wanderer-hook-guard` | `passed=14` | same file |
| `e2e-fall` / `-lamp` / `-wanderer` / `-mark` / `-sidebar` / `-reopen` / `-wake` / `-si` / `-settings` / `-sound` / `-audit` | `passed=` 1 / 3 / 1 / 1 / 4 / 1 / 2 / 4 / 1 / 1 / 24 | same file |
| `e2e-wake` log | `key e2e: focused_marks=2 other_marks=0`; `window=busy wakes=102`; `window=idle wakes=0` | `target/r6-b-artifacts/e2e-wake.log` (verified) |
| session-server tests | 5 `test result` lines | `target/r6-b-artifacts/ss-tests.txt` (verified) |
| `arch_rules` | 21 tests | spike, on the copy of BASE |
| app library unit tests, default build | 687 passed, 3 ignored (690 names) | spike, on the copy of BASE |
| release binary | 8 distinct `INKTERM_*` names | spike |

### 1.6 How the ci driver runs a chosen set of stages (verified)

- `just ci full <stage> ...` runs only the named stages of the profile, in the profile's order
  (`justfile:24-26`; `scripts/ci/run.sh:948-966`); a name that is not a stage of the profile is a
  usage error, exit 2. The summary header then ends with `subset=1` (`scripts/ci/run.sh:350`).
- The profile `full` has 29 stages (`scripts/ci/run.sh:24`): `ci-meta ci-selftest fmt-check
  clippy test esc deny single-pane-guard net-guard fuzz-check wanderer-hook-guard e2e-fall
  e2e-lamp e2e-wanderer e2e-mark e2e-sidebar e2e-reopen e2e-wake e2e-si e2e-settings e2e-sound
  e2e-audit e2e-hotkey bench bench-wanderer bench-mark bench-sidebar bench-stroke-gpu
  bench-session-prov`.
- The six `bench*` stages are benches; `bench-session-prov` is
  `cargo bench -p inkterm-term --bench session_provisional` (`justfile:252`).
- A second mechanism exists, the variable `CI_SKIP` (`scripts/ci/run.sh:404-413`, a skipped stage
  is reported `SKIP reason=declared`), but `docs/specs/ci.md:521-523,746` forbids agents to add
  `CI_SKIP`. It is not used (D-R7-21).

### 1.7 The load rule, quoted (D-R0-26a, `docs/specs/refactor-step0.md` 2.1)

The Mac is always loaded. No step waits for a quiet machine. Every run records `load1` and the
core count; an A/B comparison runs both sides in one session, interleaved, and is judged on
medians; absolute-number gates (the bench stages) are recorded as NOT VERIFIED and never block;
every long run is wrapped in `caffeinate -dimsu`; no bench run is started in the evening for the
night or left running with the screen locked.

---

## 2. Goal

After this step the workspace has a crate `inkterm-core` that the architecture rules R-F2 and
R-7 check, and the sidebar's four decision modules live in it. Their 56 unit tests run by
`cargo test -p inkterm-core` without compiling `winit`, `wgpu`, `muda`, AppKit, the terminal or
the renderer. The app crate is smaller by those four files and calls the crate. What the user
sees and what the app does is identical to BASE in every case: no key, menu, rename, drop,
setting, file or log line changes.

## 3. Scope and non-goals

In scope: the 13 files of list A, the 32 paths of list B, this spec.

Non-goals (each is a stop if a step seems to need it):

- No `Msg`, `Effect`, `AppState` or `update` function, and no crate `inkterm-types`
  (D-R7-3; O-2).
- No e2e hook, environment variable, cargo feature or `cfg` is added, removed or renamed
  (D-R7-16; O-1). `win/sidebar_e2e.rs` and every file under `crates/inkterm-app/tests/it` are
  byte-identical to BASE.
- `SidebarFeed`, `SidebarPaint`, the pointer and focus state and the row view are not moved
  (O-3; slices 7b-7d deferred, D-R7-39).
- `arch_rules.rs` is not edited (section 9).
- No change in `inkterm-workspace` or any other existing crate; the duplicate
  `sanitise_title` / `sanitise_name` stays (O-4).
- No file under `scripts/`, no `justfile` change, no new ci stage.
- `docs/specs/target-architecture.md`, `docs/specs/sidebar.md` and the vault page are not
  edited (O-5).
- No bench A/B and no other measurement (section 10).
- No push; no installed app is built, replaced, started or signalled.

---

## 4. Part A: the four modules made free of the app, and the recordings (no behaviour change)

Part A runs on BASE. **Its normative text is the patch `target/r7-base-keep/r7-part-a.patch`**
(2300 lines; the 13 files of list A; 1846 lines in, 152 out; sha256 in P-3). The developer
applies it with this block and types nothing by hand:

```bash
git apply --check target/r7-base-keep/r7-part-a.patch; echo "rc=$?"         # rc=0
git apply target/r7-base-keep/r7-part-a.patch; echo "rc=$?"                 # rc=0
shasum -a 256 -c target/r7-base-keep/r7-part-a.sha256 | grep -vc ': OK$'    # 0 (each of the 13 files is byte for byte the spike's)
cargo fmt --all -- --check; echo "rc=$?"                                    # rc=0 (the patch is formatted)
```

(Verified: `git apply --check` of this patch on the repository at `6a784ba` printed `rc=0`; it
is a read-only check.) 4.1 to 4.6 describe the patch for the reviewer. Where a subsection and
the patch differ, that is a gap: stop and report (19.3); the developer edits neither.

### 4.1 An owned key for the focus mode (D-R7-5)

`sidebar_keys.rs` no longer imports `winit`. It defines the key the focus mode reads:

```rust
pub(crate) enum Logical<'a> { Named(Named), Text(&'a str), Other }
pub(crate) enum Named { ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Home, End, Enter, Space, Escape, F2, Backspace }
```

`focus_key(key: Logical<'_>, mods: Mods)` and `route_in_focus(key: Logical<'_>, mods: Mods,
bound: bool)` take it; `commit_focus_key` passes `Logical::Text(text)`. The 11 names are exactly
the named keys the BASE code matched; every other named key is `Other`, as the BASE code's
fall-through arm treated it.

The conversion from the `winit` key is in `win/sidebar_focus.rs`:

- `pub(crate) fn focus_route(key: &winit::keyboard::Key, mods: Mods, bound: bool) -> FocusRoute`
  = `route_in_focus(logical(key), mods, bound)`;
- private `fn logical(key) -> Logical<'_>`: the 11 named keys map to their `Named` value,
  `Key::Character(text)` maps to `Logical::Text(text)`, everything else (`Dead`, `Unidentified`,
  every other named key) to `Logical::Other`.

`sidebar_focus_press` calls `focus_route`. `win/mod.rs` changes `mod sidebar_focus;` to
`pub(crate) mod sidebar_focus;` so that the recording test of 4.5 can call `focus_route`.

### 4.2 The native menu is built by the glue (D-R7-8)

The two functions that turn the menu data into a `muda` menu leave `sidebar_menu.rs` and become
private functions of `menu_glue.rs`: `sidebar_menu_append` and
`sidebar_menu_native(shortcuts, items: &[SidebarEntry]) -> Menu`, with the same bodies. The
warning keeps its text and its log target:
`tracing::warn!(target: "inkterm::sidebar_menu", "sidebar menu: {e}")` (at BASE the target was
the module path of the macro call, `inkterm::sidebar_menu`; after the move it would have become
`inkterm::menu_glue`, so it is named). `sidebar_menu.rs` no longer uses `muda`, `tracing` or
`crate::menu`.

### 4.3 The rename's two outside uses (D-R7-6, D-R7-7)

- `committed_name` calls `inkterm_workspace::space::sanitise_name(text)` instead of
  `crate::layout::tab::sanitise_title` (same body, 1.2; pinned by `names.txt`).
- `sidebar_rename.rs` defines `pub(crate) const DOUBLE_CLICK: Duration = Duration::from_millis(500)`;
  `win/tabbar.rs` keeps its name as `DOUBLE_CLICK = crate::sidebar_rename::DOUBLE_CLICK`. One
  value, defined once, in the module that will move.

### 4.4 Tests that read app source files stay in the app (D-R7-9)

Two checks in `sidebar_keys.rs` read app source text with `include_str!`; a crate outside the
app cannot hold them. They move to the tests of `win/sidebar_focus.rs`:

| BASE test (in `sidebar_keys::tests`) | After Part A |
|---|---|
| `the_ime_entry_points_are_gated_by_focus_mode` | moved whole, same name, to `win::sidebar_focus::tests` |
| `focus_mode_ends_with_the_expanded_sidebar` | keeps its three pure assertions in place; its `include_str!` half becomes the new test `win::sidebar_focus::tests::every_path_that_changes_the_sidebar_rechecks_the_focus_mode` |

The other tests of `sidebar_keys.rs` are ported to the owned key with the same names and
assertions (`Tab` and `F5`, which the BASE tests used as "some other named key", become
`Logical::Other`).

### 4.5 The recordings: T-R7-REC (D-R7-10)

New test module `crates/inkterm-app/src/sidebar_record_tests.rs` (233 lines; `#[cfg(test)] mod
sidebar_record_tests;` in `lib.rs`) with three tests and three recorded files in
`crates/inkterm-app/tests/data/r7/`:

| Test | Recorded file | What a line holds |
|---|---|---|
| `the_focus_mode_routes_every_key_as_recorded` | `focus-keys.txt`, 1260 lines | the `FocusRoute` of one `winit` key, through `focus_route`: 39 keys (20 named, 16 texts, a dead key with and without a character, an unidentified key) x the 16 modifier combinations x bound 0 / 1 = 1248 lines; then 12 lines of `commit_focus_key` |
| `a_committed_rename_stores_the_recorded_name` | `names.txt`, 20 lines | `committed_name` of 20 inputs as escaped code points (empty, blanks, tab and line feed inside a name, BEL, an escape sequence, NUL, U+0085, U+200B, no-break spaces, a non-ASCII letter, an emoji, four long inputs around the length limit) |
| `a_row_double_click_is_the_recorded_interval` | `double-click.txt`, 98 lines | `is_row_double` for pairs of rows and intervals around `DOUBLE_CLICK` (0, 1, 499, 500, 501 ms and later), then the two edge cases `no earlier press` and `clock went back` |

The three files were produced in the spike by this test module on **BASE logic** (the copy of
BASE plus only the pass-through `focus_route` and the module itself) and pass unchanged on the
tree at commit A and at commit B (spike). A mismatch writes the output to
`target/r7-actual/<file name>` (resolved from `CARGO_MANIFEST_DIR/../../target`, the
repository's `target/`) and fails; a test never writes a recorded file. The tests start no app,
window, shell or thread, and take one `Instant::now()` only as the origin of fixed offsets.

### 4.6 Numstat of Part A (spike; `git diff --numstat` of BASE against the tree at commit A)

```
2	0	crates/inkterm-app/src/lib.rs
49	3	crates/inkterm-app/src/menu_glue.rs
101	85	crates/inkterm-app/src/sidebar_keys.rs
5	51	crates/inkterm-app/src/sidebar_menu.rs
233	0	crates/inkterm-app/src/sidebar_record_tests.rs
9	7	crates/inkterm-app/src/sidebar_rename.rs
1	1	crates/inkterm-app/src/win/mod.rs
64	3	crates/inkterm-app/src/win/sidebar_focus.rs
3	2	crates/inkterm-app/src/win/tabbar.rs
98	0	crates/inkterm-app/tests/data/r7/double-click.txt
1260	0	crates/inkterm-app/tests/data/r7/focus-keys.txt
20	0	crates/inkterm-app/tests/data/r7/names.txt
1	0	docs/MAP.md
```

13 files, 1846 lines in, 152 out. `docs/MAP.md` gets one line (the new test module, after the
`sidebar_pty.rs` line). Spike result for the tree at commit A: `cargo fmt --all -- --check`
rc=0; the three `clippy` commands of `just clippy` rc=0; `cargo check -p inkterm-app
--all-targets` in the default, `e2e-hooks` and `soak` builds rc=0 with no warning; the app's
library tests in the default build: 691 passed, 0 failed, 3 ignored (694 names).

---

## 5. Part B: the crate and the move

Part B runs on the tree at commit A. **Its normative text is the patch
`target/r7-base-keep/r7-part-b.patch`** (1027 lines, with rename headers; the 32 paths of list B;
182 lines in, 124 out with rename detection; sha256 in P-3). The developer applies it with this
block and types nothing by hand:

```bash
git apply --check target/r7-base-keep/r7-part-b.patch; echo "rc=$?"         # rc=0
git apply target/r7-base-keep/r7-part-b.patch; echo "rc=$?"                 # rc=0
shasum -a 256 -c target/r7-base-keep/r7-part-b.sha256 | grep -vc ': OK$'    # 0 (each of the 28 files that exist after the move is byte for byte the spike's)
for f in crates/inkterm-app/src/layout/sidebar_drop.rs crates/inkterm-app/src/sidebar_keys.rs crates/inkterm-app/src/sidebar_menu.rs crates/inkterm-app/src/sidebar_rename.rs; do test ! -e "$f" && echo gone; done   # gone, 4 times
cargo fmt --all -- --check; echo "rc=$?"                                    # rc=0 (the patch is formatted)
```

5.1 to 5.5 describe the patch for the reviewer. Where a subsection and the patch differ, that
is a gap: stop and report (19.3). Spike: the round trip "clean copy of BASE, apply A, manifest,
apply B, manifest" gives the spike's final tree byte for byte.

### 5.1 The crate (D-R7-2, D-R7-12)

`crates/inkterm-core/Cargo.toml` (22 lines): package fields from the workspace like every other
crate; `[lib] doctest = false`; `[lints] workspace = true`; two dependencies,
`inkterm-config.workspace = true` (the chord and action types `keys::Action`, `keys::Mods`) and
`inkterm-workspace = { path = "../inkterm-workspace" }` (the sidebar model); no
dev-dependency, no feature.

`crates/inkterm-core/src/lib.rs` (12 lines): crate doc, `#![forbid(unsafe_code)]`,
`pub mod sidebar;`. `crates/inkterm-core/src/sidebar/mod.rs` (13 lines): module doc and
`pub mod drop; pub mod keys; pub mod menu; pub mod rename;`.

Workspace wiring: root `Cargo.toml` gets the member `"crates/inkterm-core"` and the workspace
dependency `inkterm-core = { path = "crates/inkterm-core" }` (2 lines); `Cargo.lock` gets the
package entry and one line in the app's dependency list (9 lines, no other line changes);
`crates/inkterm-app/Cargo.toml` gets `inkterm-core.workspace = true` with a comment (2 lines).

The crate's whole dependency tree (spike, `cargo tree -p inkterm-core --edges normal`):
`inkterm-config`, `inkterm-workspace` and what `inkterm-config` brings (`serde`, `toml`, and its
file watcher `notify` with `objc2-core-foundation` / `objc2-core-services`). No `winit`, `wgpu`,
`muda`, `objc2-app-kit`, `objc2` itself, and no `inkterm-term`, `-render`, `-audio`, `-mux`,
`-input` or the app. R-F2 permits `objc2` crates behind `notify` (1.4).

### 5.2 The four moves (D-R7-11)

| From (`crates/inkterm-app/src/`) | To (`crates/inkterm-core/src/sidebar/`) | Lines after | Rename similarity |
|---|---|---|---|
| `layout/sidebar_drop.rs` | `drop.rs` | 627 | 98% |
| `sidebar_keys.rs` | `keys.rs` | 761 | 95% |
| `sidebar_menu.rs` | `menu.rs` | 722 | 97% |
| `sidebar_rename.rs` | `rename.rs` | 364 | 91% |

The only content change is `pub(crate)` -> `pub` at the start of an item, followed by the
formatter's reflow of lines that became shorter. Gate (AC-7): for each file, the text at commit
A with that one substitution and the text after the move are equal once blanks, line ends and
commas are removed. The moved modules contain no `tracing`, no environment, file or clock read
(spike: gate G7 and reading). The clock part of R-7 is checked by reading only: G7 does not grep
for a clock read.

### 5.3 The app's callers

Only `use` lines and paths change (numstat in 5.5):

| At commit A | At commit B |
|---|---|
| `crate::sidebar_keys` | `inkterm_core::sidebar::keys` |
| `crate::sidebar_menu` | `inkterm_core::sidebar::menu` (imported `{self as sidebar_menu, ...}` where the short name is used) |
| `crate::sidebar_rename` | `inkterm_core::sidebar::rename` (`{self as sidebar_rename, ...}`) |
| `crate::layout::sidebar_drop` | `inkterm_core::sidebar::drop` (`{self as sidebar_drop, ...}`) |

`lib.rs` loses the three `mod` lines, `layout/mod.rs` loses one. `sidebar_record_tests.rs`
changes in its two `use` lines only; the three recorded files do not change (D-R7-10).

### 5.4 Living docs (D-R7-17)

- `ARCHITECTURE.md` (17 lines in, 5 out): a codemap entry `### inkterm-core`; the layering
  sentence, the `forbid(unsafe_code)` list and the app paragraph name the crate.
- `docs/MAP.md` (9 lines in): a section `### inkterm-core` with one line per file of the crate.

### 5.5 Numstat of Part B (spike; `git diff -M --numstat` of commit A against the tree at commit B)

```
17	5	ARCHITECTURE.md
9	0	Cargo.lock
2	0	Cargo.toml
2	0	crates/inkterm-app/Cargo.toml
1	1	crates/inkterm-app/src/act/workspace.rs
3	3	crates/inkterm-app/src/app.rs
0	1	crates/inkterm-app/src/layout/mod.rs
0	3	crates/inkterm-app/src/lib.rs
3	3	crates/inkterm-app/src/menu.rs
3	3	crates/inkterm-app/src/menu_glue.rs
2	2	crates/inkterm-app/src/sidebar_record_tests.rs
1	1	crates/inkterm-app/src/win/ime.rs
1	1	crates/inkterm-app/src/win/mod.rs
2	2	crates/inkterm-app/src/win/panes.rs
2	2	crates/inkterm-app/src/win/sidebar.rs
2	2	crates/inkterm-app/src/win/sidebar_focus.rs
2	2	crates/inkterm-app/src/win/sidebar_input.rs
2	2	crates/inkterm-app/src/win/sidebar_menu.rs
2	2	crates/inkterm-app/src/win/sidebar_rename.rs
1	1	crates/inkterm-app/src/win/tabbar.rs
22	0	crates/inkterm-core/Cargo.toml
12	0	crates/inkterm-core/src/lib.rs
7	11	crates/{inkterm-app/src/layout/sidebar_drop.rs => inkterm-core/src/sidebar/drop.rs}
24	28	crates/{inkterm-app/src/sidebar_keys.rs => inkterm-core/src/sidebar/keys.rs}
16	16	crates/{inkterm-app/src/sidebar_menu.rs => inkterm-core/src/sidebar/menu.rs}
13	0	crates/inkterm-core/src/sidebar/mod.rs
22	33	crates/{inkterm-app/src/sidebar_rename.rs => inkterm-core/src/sidebar/rename.rs}
9	0	docs/MAP.md
```

28 lines with rename detection (182 in, 124 out). Without it (`--no-renames`, the form every
staging check of this spec uses, because rename detection hides the four deleted paths) the same
change is 32 paths, 2587 in, 2529 out.

Spike result for the tree at commit B: `cargo fmt --all -- --check` rc=0; the three `clippy`
commands of `just clippy` rc=0; `cargo check -p inkterm-app --all-targets` in the default,
`e2e-hooks` and `soak` builds and `cargo check -p inkterm-core --all-targets` rc=0 with no
warning; `cargo test -p inkterm-core`: `running 56 tests`, 56 passed; the app's library tests:
635 passed, 0 failed, 3 ignored (638 names); the 56 names of the crate are the names of the four
modules at commit A after the prefix mapping of AC-6, and every other app test name is
unchanged; `scripts/ci/meta.sh` rc=0 (`ci-meta: ok`); the release build rc=0.

---

## 6. Behaviour rules (normative)

- **R-1** Every key in the sidebar's focus mode gives the same `FocusRoute` as at BASE, for
  every modifier combination, bound or not (T-R7-REC `focus-keys.txt`).
- **R-2** A committed rename stores the same name as at BASE (`names.txt`).
- **R-3** A second click on a row is a double click under the same rule and interval as at BASE
  (`double-click.txt`); the tab bar's double-click interval is the same value.
- **R-4** The sidebar's context menus have the same entries, order, enabled states, accelerators
  and ids; a `muda` error is logged with the same text and the same target
  `inkterm::sidebar_menu`.
- **R-5** A drop lands where it landed at BASE (the 7 tests of the drop module, unchanged).
- **R-6** No environment variable, hook, feature, setting, file or path is added or removed; the
  release binary carries the same 8 `INKTERM_*` names (AC-9).
- **R-7** `inkterm-core` contains no `unsafe`, logs nothing, and its non-test code reads no
  environment variable, file or clock.

---

## 7. Tests

### 7.1 New and moved at commit A (4.4, 4.5)

Against BASE the app's library has one name less and five more (net +4):

```
< inkterm-app sidebar_keys::tests::the_ime_entry_points_are_gated_by_focus_mode
> inkterm-app sidebar_record_tests::a_committed_rename_stores_the_recorded_name
> inkterm-app sidebar_record_tests::a_row_double_click_is_the_recorded_interval
> inkterm-app sidebar_record_tests::the_focus_mode_routes_every_key_as_recorded
> inkterm-app win::sidebar_focus::tests::every_path_that_changes_the_sidebar_rechecks_the_focus_mode
> inkterm-app win::sidebar_focus::tests::the_ime_entry_points_are_gated_by_focus_mode
```

### 7.2 Changed at commit B

No test is added, removed or edited. 56 tests change their package and module prefix:
`inkterm-app layout::sidebar_drop::` (7), `sidebar_keys::` (18), `sidebar_menu::` (19),
`sidebar_rename::` (12) become `inkterm-core sidebar::drop::`, `sidebar::keys::`,
`sidebar::menu::`, `sidebar::rename::`. They are the headless tests of the row: they run with
`cargo test -p inkterm-core`, which builds neither the app nor a GUI crate.

### 7.3 The real path (existing suites; no file under `crates/inkterm-app/tests/it` changes)

The keys, menus, rename and drop reach the user through the real window; that path is covered,
as before, by the stages `e2e-sidebar` (4 tests), `e2e-wake` (T-WAKE and T-KEY of step 3),
`e2e-lamp`, `e2e-reopen` and `e2e-audit` of the heavy block (AC-10, AC-11). They run the real
binary with real OS input.

### 7.4 Expected listing counts (D-R7-33; computed: BASE's sourced numbers plus the measured name differences of 7.1 and 7.2)

| Listing (`target/r2-list.sh`) | BASE | Commit A | Commit B |
|---|---|---|---|
| default (`--workspace`) | 1844/50 | 1848/50 | 1848/50 |
| e2e (`-p inkterm-app --features e2e-hooks`) | 795/57 | 799/57 | 743/57 |
| soak (`-p inkterm-app --features soak`) | 695/3 | 699/3 | 643/3 |

`just ci fast` `test-unit` (`--workspace --lib`): 1159 at BASE, 1163 at commit A, 1163 at commit
B. `just ci full` stage `test`: 1799 at BASE, 1803 at commit B. `arch_rules`: 21 at every
commit.

---

## 8. Untouched paths and the session-server code (D-R7-22)

Step 7a does not come near the session-server code or any existing crate other than the app.
The proof is mechanical:

1. **Empty diff** over every path of the "not touched" list of section 0. `U` is the list (104
   paths; verified at BASE: every path exists; spike: W-1 and W-2 print `0` on the tree at
   commit B); the array form works in `bash` and in `zsh`:
   ```bash
   BASE=6a784ba
   U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-input crates/inkterm-audio crates/inkterm-config crates/inkterm-app/tests/it crates/inkterm-app/tests/data/r6 crates/inkterm-app/proptest-regressions crates/inkterm-app/src/a11y.rs crates/inkterm-app/src/act/app.rs crates/inkterm-app/src/act/edit.rs crates/inkterm-app/src/act/mod.rs crates/inkterm-app/src/act/scroll.rs crates/inkterm-app/src/act/shell.rs crates/inkterm-app/src/act/view.rs crates/inkterm-app/src/apple_events.rs crates/inkterm-app/src/arch_rules.rs crates/inkterm-app/src/audit_b_tests.rs crates/inkterm-app/src/carry.rs crates/inkterm-app/src/cli.rs crates/inkterm-app/src/close.rs crates/inkterm-app/src/config_bridge.rs crates/inkterm-app/src/config_bridge crates/inkterm-app/src/convert.rs crates/inkterm-app/src/dock.rs crates/inkterm-app/src/export.rs crates/inkterm-app/src/fall.rs crates/inkterm-app/src/hotkey.rs crates/inkterm-app/src/hotkey_panel.rs crates/inkterm-app/src/image_e2e.rs crates/inkterm-app/src/instance.rs crates/inkterm-app/src/ipc.rs crates/inkterm-app/src/keys.rs crates/inkterm-app/src/lamp_pty.rs crates/inkterm-app/src/layout/geom.rs crates/inkterm-app/src/layout/model.rs crates/inkterm-app/src/layout/session.rs crates/inkterm-app/src/layout/session_file_tests.rs crates/inkterm-app/src/layout/space.rs crates/inkterm-app/src/layout/tab.rs crates/inkterm-app/src/layout/tests.rs crates/inkterm-app/src/layout/trace_tests.rs crates/inkterm-app/src/layout/tree.rs crates/inkterm-app/src/layout/window.rs crates/inkterm-app/src/logging.rs crates/inkterm-app/src/macos.rs crates/inkterm-app/src/main.rs crates/inkterm-app/src/mark.rs crates/inkterm-app/src/mark_pty.rs crates/inkterm-app/src/notify.rs crates/inkterm-app/src/pane.rs crates/inkterm-app/src/paste.rs crates/inkterm-app/src/print.rs crates/inkterm-app/src/responder.rs crates/inkterm-app/src/search.rs crates/inkterm-app/src/secure_input.rs crates/inkterm-app/src/select.rs crates/inkterm-app/src/session_glue.rs crates/inkterm-app/src/settings crates/inkterm-app/src/shell_inject_pty.rs crates/inkterm-app/src/shortcuts.rs crates/inkterm-app/src/sidebar_pty.rs crates/inkterm-app/src/soak.rs crates/inkterm-app/src/sound.rs crates/inkterm-app/src/t_sec_app.rs crates/inkterm-app/src/tab_editor.rs crates/inkterm-app/src/ui_selftest.rs crates/inkterm-app/src/wanderer.rs crates/inkterm-app/src/win/banner.rs crates/inkterm-app/src/win/config.rs crates/inkterm-app/src/win/events.rs crates/inkterm-app/src/win/fall.rs crates/inkterm-app/src/win/fall_e2e.rs crates/inkterm-app/src/win/frame.rs crates/inkterm-app/src/win/input.rs crates/inkterm-app/src/win/key_e2e.rs crates/inkterm-app/src/win/lamp_e2e.rs crates/inkterm-app/src/win/latency.rs crates/inkterm-app/src/win/latency_e2e.rs crates/inkterm-app/src/win/mark.rs crates/inkterm-app/src/win/quickbar.rs crates/inkterm-app/src/win/shell_e2e.rs crates/inkterm-app/src/win/sidebar_e2e.rs crates/inkterm-app/src/win/sidebar_glue.rs crates/inkterm-app/src/win/wake_e2e.rs crates/inkterm-app/src/win/wanderer.rs fuzz clippy.toml rustfmt.toml deny.toml justfile scripts tests/tools docs/specs/session-server.md docs/specs/target-architecture.md docs/specs/sidebar.md docs/specs/ci.md docs/audit docs/PERF.md .github .config/nextest.toml)
   git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '                         # W-1: 0 (working tree against BASE)
   git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '     # W-2: 0 (no new file there)
   git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '         # H-1: 0 (committed; run after each commit)
   ```
   W-1 and W-2 run before each commit (AC-4, AC-7, before commit C or the amend, AC-12, AC-13);
   H-1 runs after each commit (13.1 to 13.4). `.gitignore` is in H-1 only: its ` M` at BASE
   (pre-existing, never staged) makes the working-tree form non-empty by design. `Cargo.toml`,
   `Cargo.lock`, `crates/inkterm-app/Cargo.toml` and `ARCHITECTURE.md`, which were in step 6's
   list, are **not** in `U`: Part B edits them, and AC-7 pins exactly how.
2. **The session-server tests still run and pass with the same counts as BASE** (the BASE lines
   are the `ss-tests.txt` of AC-0): the function `SS` of section 12.
3. **The heavy block** (AC-10): the `test` stage covers every crate's tests again.
4. **`arch_rules`** (section 9).

## 9. `arch_rules` impact

No edit. The crate `inkterm-core` is already in the rule file (1.4); adding the crate turns the
rules R-F2 and R-7 on for it. Gates:

```bash
cargo test -p inkterm-app --lib --locked --offline arch_rules:: 2>&1 | grep -E '^running|^test result' | sed -E 's/; [0-9]+ measured.*//'
cargo test -p inkterm-app --lib --locked --offline arch_rules::dependency_rules_hold -- --nocapture 2>&1 | grep -c 'rule R-F2 inactive: inkterm-core absent'
```

The first prints `running 21 tests` and `test result: ok. 21 passed; 0 failed; 0 ignored` at
BASE, commit A and commit B (spike: at BASE and at commit B). The second prints `2` at BASE and
at commit A (the rule is inactive on both target triples; spike: `2` at BASE; commit A adds no
crate, so its `2` is computed) and `0` at commit
B (spike: the only `inactive` notes left are R-F1, `inkterm-types absent`, and R-F3,
`inkterm-macos absent`). A rule that fails is a stop: the developer edits neither a rule nor the
crate.

---

## 10. Measurement (none; D-R7-23)

Step 7a runs no bench A/B and no other measurement. Part A adds one function call and one
`match` per key press in the focus mode; Part B moves code between crates of one binary. Neither
is on a per-frame path. That the move costs nothing at run time is not measured (U-9). By the
owner's ruling of 2026-12-08 the heavy block runs without the bench stages (D-R7-20), so no
bench number is taken or recorded in this step.

---

## 11. Order of steps

Preconditions (any that fails: stop and report):

- **P-1** `git rev-parse --short HEAD` prints `6a784ba` and `git log -1 --format=%s` prints
  `docs: step 6 records`. That commit is **BASE**.
- **P-2** `git status --short` prints exactly these 4 lines:
  ```
   M .gitignore
  ?? docs/specs/refactor-handoff.md
  ?? docs/specs/refactor-step1-progress.md
  ?? docs/specs/refactor-step7.md
  ```
- **P-3** `git worktree list | wc -l | tr -d ' '` prints `1`; `cargo nextest --version | head -1`
  prints `cargo-nextest 0.9.152`; `test -x target/r2-list.sh && echo ok` prints `ok`;
  `for f in ci-fast-last.txt ci-full-last.txt loadavg-ci-full.txt ss-tests.txt e2e-wake.log list-default.txt list-e2e.txt list-soak.txt ign-default.txt ign-e2e.txt ign-soak.txt; do test -f target/r6-b-artifacts/$f || echo "missing $f"; done; echo done`
  prints only `done` (the sourced BASE reference of AC-0, D-R7-18);
  `test ! -e crates/inkterm-core && test ! -e crates/inkterm-app/tests/data/r7 && test ! -e target/r7-actual && echo ok`
  prints `ok`. The two patches and their manifests are the spike's:
  `shasum -a 256 target/r7-base-keep/r7-part-a.patch target/r7-base-keep/r7-part-a.sha256 target/r7-base-keep/r7-part-b.patch target/r7-base-keep/r7-part-b.sha256`
  prints exactly these 4 lines (anything else: stop):
  ```
  6cd6eb043284f1ef30e8dafcb5bdc8d03a9d8446f3cf68bdb92b2643b5177074  target/r7-base-keep/r7-part-a.patch
  ad3e0af2a074eb1b29fa9a21be34c12d2f76a9c7ed3178533c1ac3f2202ae679  target/r7-base-keep/r7-part-a.sha256
  cd965cac789b8c3231d723be787d5df4aa0e82d6bed13d050980d61a429157b2  target/r7-base-keep/r7-part-b.patch
  a1078a307a5cdac89fb2cfce91163cb00d83d4a872a48b3b7583f5fdc1907113  target/r7-base-keep/r7-part-b.sha256
  ```
  If one of these four files is missing under `target/r7-base-keep/` (not: present with another
  hash), it is copied back from the second copy (D-R7-27) and the command above is run again:
  `mkdir -p target/r7-base-keep && cp ~/.local/share/inkterm-refactor/r7-base-keep/<file> target/r7-base-keep/<file>`.
  The 4 lines must then be exactly those above; a hash that differs, or a file missing in both
  places: stop. The developer never writes to `~/.local/share/inkterm-refactor/`.
- **P-4** both patches apply to their base: the two `git apply --check` lines of sections 4 and
  5 print `rc=0` when their turn comes (Part B's is checked on the tree at commit A).
- **P-5** `git config --get core.hooksPath; ls .git/hooks | grep -v '\.sample$'` prints nothing.
- **P-6** Commit approval is recorded (D-R7-25): the owner approved step 7 on 2026-12-08, and
  the owner's rule relayed with the request is that the commits of the step are made locally,
  each by the coordinator right after the independent review of its staged diff says PASS,
  with no push and no trailer. The developer never commits: he runs only the staging block of
  13.x, stops and hands off; the coordinator runs the commit block.
- **P-7** The items of section 21 are ruled and the rulings are recorded in section 14 as new
  D-R7 ids. **Holds:** D-R7-37..D-R7-43. The build starts only after this spec's independent
  review says PASS.
- **P-8** No cargo build runs on the Mac when the work starts:
  `ps -axo comm= | grep -cE '(^|/)(cargo|rustc)$'` prints `0` (verified on 2026-12-08: the
  command matches by executable name only, so it does not count itself). If it prints another
  number: stop and report (another agent may be building in this repository; the developer waits
  for the coordinator's word, he does not kill anything).

The coordinator line `go heavy block` means the owner is at the Mac with the display awake for
the run. The developer starts the command of AC-10 only after that line.

Execution order (D-R7-19; the owner's rule: all code first, heavy gates once): Parts A and B run
only the fast gates before their commits: `cargo fmt --all -- --check`, the builds (`cargo
check` of AC-1 / AC-5, `just clippy`, the release build of AC-0 / AC-9), the listings (AC-2 /
AC-6, compile only), the named `cargo test` filters of AC-3 and AC-8 (seconds each),
`just ci fast` (`fmt-check`, `clippy-fast`, `test-unit`) and `arch_rules` (21 tests). The `test`
stage, every `e2e-*` stage, `deny`, `wanderer-hook-guard` and the session-server run of section
8 item 2 run only in row 9, once, on the final tree. BASE gets no heavy run of its own: its
reference is the step 6 record of the same code (D-R7-18).

| # | Step | Done when |
|---|---|---|
| 1 | Live-app listing `before` (19.1) | file written |
| 2 | AC-0 (BASE capture) | as AC-0 |
| 2a | Live-app check `after-1` | `cmp` exits 0 |
| 3 | Part A: the apply block of section 4 | every line prints its value; `git status --short` prints exactly the 15 lines of block S-A below |
| 4 | Gates of Part A: AC-1, AC-2, AC-3, AC-4 | as stated |
| 4a | Live-app check `after-2` | `cmp` exits 0 |
| 5 | Hand-off of Part A; the staging block of 13.1; stop. The coordinator has the staged diff reviewed and, after review PASS, runs the commit block of 13.1 (P-6) | commit A exists; `target/r7-commit-a.txt` holds its sha |
| 6 | Part B: the apply block of section 5 | every line prints its value; `git status --short` prints exactly the 29 lines of block S-B below (30 when a D-R7 ruling was recorded in this spec after commit A: then ` M docs/specs/refactor-step7.md` is the last tracked line, after ` M docs/MAP.md`) |
| 7 | Fast gates of Part B: AC-5, AC-6, AC-7, AC-8, AC-9 (no heavy run) | as stated |
| 7a | Live-app check `after-3` | `cmp` exits 0 |
| 8 | Hand-off of Part B; the staging block of 13.2; stop. After review PASS the coordinator runs the commit block of 13.2 | commit B exists |
| 9 | Final heavy block on the committed tree, each gate once: after the line `go heavy block`, AC-10, then AC-11, then AC-12; then the final-block report to the coordinator (the outputs of AC-10, AC-11 and AC-12 named there) | every gate as stated; any failure: H-STOP below |
| 9a | Live-app check `after-4` | `cmp` exits 0 |
| 10 | Only after row 9 passed: section 17 of this spec filled (D-R7-29); the staging block of 13.4; AC-13; hand-off of the record; stop. After review PASS the coordinator runs the commit block of 13.4 | commit D exists |

**H-STOP (D-R7-28).** A heavy gate of section 11 row 9 that fails (a stop of AC-10, AC-11 or
AC-12; row 10 has not started, so section 17 is still unfilled): the developer stops, reports the
failing output and the files named in that gate, and changes nothing. The coordinator rules the
fix: its exact edits, the counts it changes, and whether it lands as **(a)** a fix-up amend of
commit B or **(b)** a new **commit C** (13.3). The developer then:

1. first moves the artifacts of the failed try and the listings of row 7 aside, with `n` = 1 for
   the first fix, 2 for the second, and so on (exactly; `target/r2-list.sh` exits 3 with
   `STOP listings exist` when a listing file is still in place):
   ```bash
   n=1; mkdir target/r7-final-try$n && for x in target/r7-b-artifacts/ci-full-last.txt target/r7-b-artifacts/loadavg-ci-full.txt target/r7-b-artifacts/e2e-sound-rerun.txt target/r7-b-artifacts/loadavg-e2e-sound-rerun.txt target/r7-b-artifacts/e2e-wake.log target/r7-b-artifacts/ss-tests.txt target/r7-b-artifacts/list-default.txt target/r7-b-artifacts/list-e2e.txt target/r7-b-artifacts/list-soak.txt target/r7-b-artifacts/ign-default.txt target/r7-b-artifacts/ign-e2e.txt target/r7-b-artifacts/ign-soak.txt target/r7-b-artifacts/ci-fast-last.txt; do if [ -e "$x" ]; then mv "$x" target/r7-final-try$n/; fi; done; ls target/r7-final-try$n
   ```
2. makes exactly the ruled edits, `cargo fmt --all`, and runs the fast gates of row 7 with the
   counts of the ruling;
3. runs the staging block of 13.3 with the paths the ruling names; stops; the coordinator has
   the staged diff reviewed and, after review PASS, runs the 13.3 commit block of the ruled
   form (a) or (b);
4. runs row 9 again from its start (after a new `go heavy block`); a second failure is H-STOP
   again.

Block S-A (`git status --short` after step 3):

```
 M .gitignore
 M crates/inkterm-app/src/lib.rs
 M crates/inkterm-app/src/menu_glue.rs
 M crates/inkterm-app/src/sidebar_keys.rs
 M crates/inkterm-app/src/sidebar_menu.rs
 M crates/inkterm-app/src/sidebar_rename.rs
 M crates/inkterm-app/src/win/mod.rs
 M crates/inkterm-app/src/win/sidebar_focus.rs
 M crates/inkterm-app/src/win/tabbar.rs
 M docs/MAP.md
?? crates/inkterm-app/src/sidebar_record_tests.rs
?? crates/inkterm-app/tests/data/r7/
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
?? docs/specs/refactor-step7.md
```

Block S-B (`git status --short` after step 6):

```
 M .gitignore
 M ARCHITECTURE.md
 M Cargo.lock
 M Cargo.toml
 M crates/inkterm-app/Cargo.toml
 M crates/inkterm-app/src/act/workspace.rs
 M crates/inkterm-app/src/app.rs
 M crates/inkterm-app/src/layout/mod.rs
 D crates/inkterm-app/src/layout/sidebar_drop.rs
 M crates/inkterm-app/src/lib.rs
 M crates/inkterm-app/src/menu.rs
 M crates/inkterm-app/src/menu_glue.rs
 D crates/inkterm-app/src/sidebar_keys.rs
 D crates/inkterm-app/src/sidebar_menu.rs
 M crates/inkterm-app/src/sidebar_record_tests.rs
 D crates/inkterm-app/src/sidebar_rename.rs
 M crates/inkterm-app/src/win/ime.rs
 M crates/inkterm-app/src/win/mod.rs
 M crates/inkterm-app/src/win/panes.rs
 M crates/inkterm-app/src/win/sidebar.rs
 M crates/inkterm-app/src/win/sidebar_focus.rs
 M crates/inkterm-app/src/win/sidebar_input.rs
 M crates/inkterm-app/src/win/sidebar_menu.rs
 M crates/inkterm-app/src/win/sidebar_rename.rs
 M crates/inkterm-app/src/win/tabbar.rs
 M docs/MAP.md
?? crates/inkterm-core/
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
and are written as shown. `BASE=6a784ba`: every command that uses `$BASE` runs in the same shell
call as the assignment `BASE=6a784ba`, and every command that uses `${U[@]}` in the same shell
call as the `U=(...)` line of section 8 item 1. `CA` stands for `"$(cat target/r7-commit-a.txt)"`
and is typed in full. Never put the sha in a shell variable followed by `:` (zsh reads `$VAR:c`
as a modifier); if a variable is used, write `"${VAR}":path`.

Shared shell definitions used below: every shell call that uses `X`, `SS`, `RT7`, `CH7` or `GN7`
first runs that definition (the line, or for `GN7` its 11 lines) of this block in the same call.

```bash
X='^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu|bench-session-prov) '      # the six bench stages, not run in this step (D-R7-20)
SS() { cargo test -p inkterm-mux --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-mux-proto --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-term --lib --locked --offline -- tests::mirror tests::pty 2>&1 | grep '^test result'; }   # section 8 item 2
RT7() { cargo test --locked --offline -p "$1" --lib "$2" 2>&1 | grep '^test result' | sed -E 's/; [0-9]+ measured.*//'; }   # one named filter of one crate's library tests
CH7() { tr -d ' \n\t,' | shasum -a 256 | cut -c1-12; }   # a text without blanks, line ends and commas, as 12 hex digits
GN7() { A=crates/inkterm-app/src; C=crates/inkterm-core; n() { wc -l | tr -d ' '; }
  echo "G1 $(find $C -type f 2>/dev/null | n)"
  echo "G2 $(grep -rnE 'crate::(sidebar_keys|sidebar_menu|sidebar_rename|layout::sidebar_drop)\b' $A | n)"
  echo "G3 $(grep -rn 'inkterm_core::' $A | n)"
  echo "G4 $(for f in $A/sidebar_keys.rs $A/sidebar_menu.rs $A/sidebar_rename.rs $A/layout/sidebar_drop.rs; do test -e $f && echo x; done | n)"
  echo "G5 $(grep -rnE '\b(winit|wgpu|objc2|muda|tracing)::|\binkterm_(term|render|audio|input)::|\bcrate::(menu|layout|win)\b' $A/sidebar_keys.rs $A/sidebar_menu.rs $A/sidebar_rename.rs $A/layout/sidebar_drop.rs $C/src 2>/dev/null | n)"
  echo "G6 $(grep -rn 'pub(crate)' $C/src 2>/dev/null | n)"
  echo "G7 $(grep -rnE 'include_str!|std::env|std::fs|std::process' $A/sidebar_keys.rs $A/sidebar_menu.rs $A/sidebar_rename.rs $A/layout/sidebar_drop.rs $C/src 2>/dev/null | n)"
  echo "G8 $(grep -rn 'e2e-hooks' $A | n) $(grep -rhoE 'INKTERM_[A-Z0-9_]+' $A | sort -u | n)"
  echo "G9 $(grep -c '"crates/inkterm-core",' Cargo.toml) $(grep -c '^name = "inkterm-core"$' Cargo.lock) $(grep -c '^inkterm-core' crates/inkterm-app/Cargo.toml)"
  echo "G10 $(grep -c 'fn sidebar_menu_native\|fn sidebar_menu_append' $A/menu_glue.rs) $(grep -c 'fn focus_route\|^fn logical' $A/win/sidebar_focus.rs)"; }
```

`GN7` prints 10 lines, named G1 to G10. (Spike: the definition as printed here was sourced in
`bash` and in `zsh` on the tree at commit B and printed the 10 lines of AC-7 in both.) What the
lines count: G1 files of the crate; G2 uses of the four modules by their app path; G3 uses of
the crate by the app; G4 how many of the four files are still in the app; G5 uses of a GUI,
logging or app-internal path inside the four modules, wherever they are; G6 `pub(crate)` left in
the crate; G7 source-text or OS reads inside the four modules; G8 the app's `e2e-hooks` lines
and distinct `INKTERM_*` names (no hook changes); G9 the workspace wiring; G10 the two seams of
Part A.

- **AC-0 BASE capture (before the first edit).** In this order:
  1. `test ! -e target/r7-base-artifacts && test ! -e target/r7-a-artifacts && test ! -e target/r7-b-artifacts && echo ok`
     prints `ok` (else stop).
  2. The reference of BASE is sourced, not run (D-R7-18). Each line prints the value in its
     comment:
     ```bash
     git diff --name-only e579d93 6a784ba | tr '\n' ' '                                  # docs/specs/refactor-step6.md
     sed -n 1p target/r6-b-artifacts/ci-full-last.txt | grep -c '^ci full FAIL .* sha=e579d93 .* pass=26 fail=1 skip=2$'   # 1
     mkdir target/r7-base-artifacts && cp target/r6-b-artifacts/ci-fast-last.txt target/r6-b-artifacts/ci-full-last.txt target/r6-b-artifacts/loadavg-ci-full.txt target/r6-b-artifacts/ss-tests.txt target/r6-b-artifacts/e2e-wake.log target/r6-b-artifacts/list-default.txt target/r6-b-artifacts/list-e2e.txt target/r6-b-artifacts/list-soak.txt target/r6-b-artifacts/ign-default.txt target/r6-b-artifacts/ign-e2e.txt target/r6-b-artifacts/ign-soak.txt target/r7-base-artifacts/
     for n in default e2e soak; do echo "$n tests=$(wc -l < target/r7-base-artifacts/list-$n.txt | tr -d ' ') ignored=$(wc -l < target/r7-base-artifacts/ign-$n.txt | tr -d ' ')"; done   # default tests=1844 ignored=50 / e2e tests=795 ignored=57 / soak tests=695 ignored=3
     grep -c '^stage test-unit PASS .* passed=1159 failed=0 ignored=4 runner=nextest' target/r7-base-artifacts/ci-fast-last.txt   # 1
     grep -c '^stage test PASS .* passed=1799 failed=0 ignored=50' target/r7-base-artifacts/ci-full-last.txt   # 1
     grep -c '^stage ' target/r7-base-artifacts/ci-full-last.txt                         # 29
     awk '$1=="stage"{print $2, $3}' target/r7-base-artifacts/ci-full-last.txt | grep -v ' PASS$' | tr '\n' ';'   # e2e-hotkey SKIP;bench-wanderer FAIL;bench-stroke-gpu SKIP;
     awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r7-base-artifacts/ci-full-last.txt > target/r7-base-artifacts/e2e-sound-final.txt; cat target/r7-base-artifacts/e2e-sound-final.txt   # e2e-sound PASS
     grep -c '^test result' target/r7-base-artifacts/ss-tests.txt                        # 5
     grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' target/r7-base-artifacts/e2e-wake.log   # key e2e: focused_marks=2 other_marks=0
     ```
  3. `cargo build --release --locked --offline -q -p inkterm-app --bin inkterm && cp target/release/inkterm target/r7-base-artifacts/inkterm-release`
     (the binary is never run; AC-9 reads its strings);
     `strings - target/r7-base-artifacts/inkterm-release | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u | wc -l | tr -d ' '`
     prints `8`.
  4. The structural numbers of BASE: `GN7` prints exactly
     ```
     G1 0
     G2 24
     G3 0
     G4 4
     G5 7
     G6 0
     G7 3
     G8 110 33
     G9 0 0 0
     G10 0 0
     ```
  5. The two commands of section 9 print `running 21 tests`,
     `test result: ok. 21 passed; 0 failed; 0 ignored` and `2`.
  Any other number or output: stop and report.
- **AC-1 (A) Builds clean.** Each of these three lines prints `rc=0` and then `0`:
  ```bash
  cargo check --locked --offline -p inkterm-app --all-targets > target/r7-check-default.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r7-check-default.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features e2e-hooks > target/r7-check-e2e.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r7-check-e2e.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features soak > target/r7-check-soak.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r7-check-soak.txt
  ```
  and `just clippy` exits 0 (spike: all as stated).
- **AC-2 (A) Listings.** `target/r2-list.sh target/r7-a-artifacts lib` prints
  `default tests=1848 ignored=50`, `e2e tests=799 ignored=57`, `soak tests=699 ignored=3`. For
  each `n` of `default`, `e2e`, `soak`,
  `diff target/r7-base-artifacts/list-$n.txt target/r7-a-artifacts/list-$n.txt | grep '^[<>]' | LC_ALL=C sort`
  prints exactly the 6 lines of 7.1, and
  `diff target/r7-base-artifacts/ign-$n.txt target/r7-a-artifacts/ign-$n.txt` prints nothing.
- **AC-3 (A) The recordings pass on BASE logic, and the four modules' tests pass.** Each line
  prints the text in its comment (spike: the counts as stated):
  ```bash
  RT7 inkterm-app sidebar_record_tests::     # test result: ok. 3 passed; 0 failed; 0 ignored
  RT7 inkterm-app sidebar_keys::             # test result: ok. 18 passed; 0 failed; 0 ignored
  RT7 inkterm-app sidebar_menu::             # test result: ok. 19 passed; 0 failed; 0 ignored
  RT7 inkterm-app sidebar_rename::           # test result: ok. 12 passed; 0 failed; 0 ignored
  RT7 inkterm-app layout::sidebar_drop::     # test result: ok. 7 passed; 0 failed; 0 ignored
  RT7 inkterm-app win::sidebar_focus::       # test result: ok. 4 passed; 0 failed; 0 ignored
  test ! -e target/r7-actual && echo ok      # ok (no test left a differing output)
  ```
  Then `just ci fast; cp target/ci/last.txt target/r7-a-artifacts/ci-fast-last.txt`: every stage
  `PASS`; the file has `stage test-unit PASS ... passed=1163 failed=0 ignored=4 runner=nextest`.
  A test that fails here: stop and report the assertion text and the files under
  `target/r7-actual/`; the developer changes neither a test, nor a recorded file, nor the
  production code.
- **AC-4 (A) Nothing else changed.** The two commands of section 9: `running 21 tests`,
  `21 passed`, and `2`. Section 8 item 1 W-1 and W-2 print `0` and `0`. `GN7` prints the 10
  lines of AC-0 item 4 with these four lines instead of theirs: `G2 27`, `G5 0`, `G7 0`,
  `G10 2 2`. `shasum -a 256 -c target/r7-base-keep/r7-part-a.sha256 | grep -vc ': OK$'` prints
  `0`. `git diff "$BASE" --name-only | LC_ALL=C sort` (working tree, before commit A) prints
  exactly these 10 lines:
  ```
  .gitignore
  crates/inkterm-app/src/lib.rs
  crates/inkterm-app/src/menu_glue.rs
  crates/inkterm-app/src/sidebar_keys.rs
  crates/inkterm-app/src/sidebar_menu.rs
  crates/inkterm-app/src/sidebar_rename.rs
  crates/inkterm-app/src/win/mod.rs
  crates/inkterm-app/src/win/sidebar_focus.rs
  crates/inkterm-app/src/win/tabbar.rs
  docs/MAP.md
  ```
  and `git status --porcelain --untracked-files=all -- crates | grep '^??' | LC_ALL=C sort`
  prints exactly these 4 lines:
  ```
  ?? crates/inkterm-app/src/sidebar_record_tests.rs
  ?? crates/inkterm-app/tests/data/r7/double-click.txt
  ?? crates/inkterm-app/tests/data/r7/focus-keys.txt
  ?? crates/inkterm-app/tests/data/r7/names.txt
  ```
- **AC-5 (B) Builds clean.** Each of these four lines prints `rc=0` and then `0`:
  ```bash
  cargo check --locked --offline -p inkterm-app --all-targets > target/r7-check-default.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r7-check-default.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features e2e-hooks > target/r7-check-e2e.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r7-check-e2e.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features soak > target/r7-check-soak.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r7-check-soak.txt
  cargo check --locked --offline -p inkterm-core --all-targets > target/r7-check-core.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r7-check-core.txt
  ```
  and `just clippy` exits 0 (spike: all as stated).
- **AC-6 (B) Listings.** `target/r2-list.sh target/r7-b-artifacts lib` prints
  `default tests=1848 ignored=50`, `e2e tests=743 ignored=57`, `soak tests=643 ignored=3`. With
  `M='s/^< inkterm-app /> inkterm-core /; s/ layout::sidebar_drop::/ sidebar::drop::/; s/ sidebar_keys::/ sidebar::keys::/; s/ sidebar_menu::/ sidebar::menu::/; s/ sidebar_rename::/ sidebar::rename::/'`
  set in the same shell call, each line prints the value in its comment:
  ```bash
  D() { diff target/r7-a-artifacts/list-$1.txt target/r7-b-artifacts/list-$1.txt; }
  D default | grep -c '^< '; D default | grep -c '^> '                                   # 56 and 56
  diff <(D default | grep '^< ' | sed -E "$M" | LC_ALL=C sort) <(D default | grep '^> ' | LC_ALL=C sort) | wc -l | tr -d ' '   # 0 (the 56 names moved to the crate and nothing else changed)
  D default | grep '^< ' | sed -E 's/^< inkterm-app ([a-z_:]*sidebar_[a-z]+)::.*/\1/' | sort | uniq -c | tr -s ' ' | tr '\n' ';'   #  7 layout::sidebar_drop; 18 sidebar_keys; 19 sidebar_menu; 12 sidebar_rename;
  for n in e2e soak; do D $n | grep -c '^> '; diff <(D default | grep '^< ') <(D $n | grep '^< ') | wc -l | tr -d ' '; done   # 0 0 0 0 (in the app-only listings the same 56 names leave and none arrives)
  for n in default e2e soak; do diff target/r7-a-artifacts/ign-$n.txt target/r7-b-artifacts/ign-$n.txt | wc -l | tr -d ' '; done   # 0 0 0
  ```
- **AC-7 (B) The move is a move, and nothing else changed.** `GN7` prints exactly
  ```
  G1 7
  G2 0
  G3 27
  G4 0
  G5 0
  G6 0
  G7 0
  G8 110 33
  G9 1 1 1
  G10 2 2
  ```
  Each line prints the value in its comment (spike: as stated):
  ```bash
  echo "$(git show CA:crates/inkterm-app/src/layout/sidebar_drop.rs | sed -E 's/^( *)pub\(crate\) /\1pub /' | CH7) $(CH7 < crates/inkterm-core/src/sidebar/drop.rs)"   # 39c92b9b8978 39c92b9b8978
  echo "$(git show CA:crates/inkterm-app/src/sidebar_keys.rs | sed -E 's/^( *)pub\(crate\) /\1pub /' | CH7) $(CH7 < crates/inkterm-core/src/sidebar/keys.rs)"          # 5d9a83932aa0 5d9a83932aa0
  echo "$(git show CA:crates/inkterm-app/src/sidebar_menu.rs | sed -E 's/^( *)pub\(crate\) /\1pub /' | CH7) $(CH7 < crates/inkterm-core/src/sidebar/menu.rs)"          # d6240c20a2fb d6240c20a2fb
  echo "$(git show CA:crates/inkterm-app/src/sidebar_rename.rs | sed -E 's/^( *)pub\(crate\) /\1pub /' | CH7) $(CH7 < crates/inkterm-core/src/sidebar/rename.rs)"      # 95d5f3c35407 95d5f3c35407
  git diff --quiet CA -- crates/inkterm-app/tests/data crates/inkterm-app/src/arch_rules.rs; echo "rc=$?"   # rc=0 (the recordings and the rule file are those of commit A)
  git diff CA --numstat -- crates/inkterm-app/src/sidebar_record_tests.rs Cargo.lock Cargo.toml crates/inkterm-app/Cargo.toml | tr '\t' ' ' | tr '\n' ';'   # 9 0 Cargo.lock;2 0 Cargo.toml;2 0 crates/inkterm-app/Cargo.toml;2 2 crates/inkterm-app/src/sidebar_record_tests.rs;
  cargo tree -p inkterm-core --locked --offline --edges normal --prefix none | grep -cE '^(winit|wgpu|muda|objc2|objc2-app-kit|inkterm-app|inkterm-term|inkterm-render|inkterm-audio|inkterm-mux|inkterm-mux-proto|inkterm-input) '   # 0
  git status --porcelain --untracked-files=all -- crates | grep '^??' | LC_ALL=C sort | tr '\n' ';'   # ?? crates/inkterm-core/Cargo.toml;?? crates/inkterm-core/src/lib.rs;?? crates/inkterm-core/src/sidebar/drop.rs;?? crates/inkterm-core/src/sidebar/keys.rs;?? crates/inkterm-core/src/sidebar/menu.rs;?? crates/inkterm-core/src/sidebar/mod.rs;?? crates/inkterm-core/src/sidebar/rename.rs;
  shasum -a 256 -c target/r7-base-keep/r7-part-b.sha256 | grep -vc ': OK$'               # 0 (the 28 files are the spike's, byte for byte)
  ```
  The two commands of section 9 print `running 21 tests`, `21 passed`, and `0` (R-F2 is active
  and holds). Section 8 item 1 W-1 and W-2 print `0` and `0`.
  `git diff CA --name-only | LC_ALL=C sort` prints exactly these 26 lines, plus the line
  `docs/specs/refactor-step7.md` at the end only when a D-R7 ruling was recorded in this spec
  after commit A:
  ```
  .gitignore
  ARCHITECTURE.md
  Cargo.lock
  Cargo.toml
  crates/inkterm-app/Cargo.toml
  crates/inkterm-app/src/act/workspace.rs
  crates/inkterm-app/src/app.rs
  crates/inkterm-app/src/layout/mod.rs
  crates/inkterm-app/src/layout/sidebar_drop.rs
  crates/inkterm-app/src/lib.rs
  crates/inkterm-app/src/menu.rs
  crates/inkterm-app/src/menu_glue.rs
  crates/inkterm-app/src/sidebar_keys.rs
  crates/inkterm-app/src/sidebar_menu.rs
  crates/inkterm-app/src/sidebar_record_tests.rs
  crates/inkterm-app/src/sidebar_rename.rs
  crates/inkterm-app/src/win/ime.rs
  crates/inkterm-app/src/win/mod.rs
  crates/inkterm-app/src/win/panes.rs
  crates/inkterm-app/src/win/sidebar.rs
  crates/inkterm-app/src/win/sidebar_focus.rs
  crates/inkterm-app/src/win/sidebar_input.rs
  crates/inkterm-app/src/win/sidebar_menu.rs
  crates/inkterm-app/src/win/sidebar_rename.rs
  crates/inkterm-app/src/win/tabbar.rs
  docs/MAP.md
  ```
- **AC-8 (B) Fast gates: the headless tests and the recordings.** Each line prints the text in
  its comment (spike: as stated):
  ```bash
  cargo test --locked --offline -p inkterm-core 2>&1 | grep -E '^running|^test result' | sed -E 's/; [0-9]+ measured.*//' | tr '\n' ';'   # running 56 tests;test result: ok. 56 passed; 0 failed; 0 ignored;
  RT7 inkterm-core sidebar::drop::           # test result: ok. 7 passed; 0 failed; 0 ignored
  RT7 inkterm-core sidebar::keys::           # test result: ok. 18 passed; 0 failed; 0 ignored
  RT7 inkterm-core sidebar::menu::           # test result: ok. 19 passed; 0 failed; 0 ignored
  RT7 inkterm-core sidebar::rename::         # test result: ok. 12 passed; 0 failed; 0 ignored
  RT7 inkterm-app sidebar_record_tests::     # test result: ok. 3 passed; 0 failed; 0 ignored
  RT7 inkterm-app win::sidebar_focus::       # test result: ok. 4 passed; 0 failed; 0 ignored
  test ! -e target/r7-actual && echo ok      # ok
  ```
  Then `just ci fast; cp target/ci/last.txt target/r7-b-artifacts/ci-fast-last.txt`: every stage
  `PASS`; `test-unit passed=1163 failed=0 ignored=4`. A failure of `sidebar_record_tests` here
  means the moved code answers differently from BASE: **stop**; the recorded files are never
  edited.
- **AC-9 (B) The release build.**
  ```bash
  cargo build --release --locked --offline -q -p inkterm-app --bin inkterm; echo "rc=$?"                 # rc=0
  diff <(strings - target/r7-base-artifacts/inkterm-release | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u) <(strings - target/release/inkterm | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u) | wc -l | tr -d ' '   # 0
  strings - target/release/inkterm | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u | wc -l | tr -d ' '          # 8
  ```
  The binary is not run. (Spike: `rc=0`; the 8 names of the tree at commit B equal those of a
  build of step 6's BASE, `target/r6-base-artifacts/inkterm-release`.)
- **AC-10 (section 11 row 9) The heavy block: `ci full` without the bench stages (D-R7-20).** On the
  committed tree, after the line `go heavy block`, exactly these two lines (the first prints `unset unset`, else stop; the 23
  stage names are the profile's first 23, in its order):
  ```bash
  echo "${CI_VISIBLE:-unset} ${CI_SKIP:-unset}"   # unset unset (else stop)
  caffeinate -dimsu just ci full ci-meta ci-selftest fmt-check clippy test esc deny single-pane-guard net-guard fuzz-check wanderer-hook-guard e2e-fall e2e-lamp e2e-wanderer e2e-mark e2e-sidebar e2e-reopen e2e-wake e2e-si e2e-settings e2e-sound e2e-audit e2e-hotkey; cp target/ci/last.txt target/r7-b-artifacts/ci-full-last.txt; /usr/sbin/sysctl -n vm.loadavg > target/r7-b-artifacts/loadavg-ci-full.txt
  ```
  Every stage except `e2e-sound` must match BASE exactly, in status and in its `passed` /
  `failed` / `ignored` / `notrun` numbers (the `test` stage in status only: its count is the one
  below), or stop; `e2e-sound` follows the rule after the block (the real audio device,
  D-R3-82). Each line prints the value in its comment:
  ```bash
  X='^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu|bench-session-prov) '
  sed -n 1p target/r7-b-artifacts/ci-full-last.txt | grep -c '^ci full .* subset=1$'                # 1
  grep -c '^stage ' target/r7-b-artifacts/ci-full-last.txt                                           # 23
  awk '$1=="stage"{print $2, $3}' target/r7-b-artifacts/ci-full-last.txt | grep -cE "$X"            # 0 (no bench stage ran)
  diff <(awk '$1=="stage"{print $2, $3}' target/r7-base-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound ') <(awk '$1=="stage"{print $2, $3}' target/r7-b-artifacts/ci-full-last.txt | grep -v '^e2e-sound ') | grep -c '^[<>]'
  #   prints 0 (the same 22 stages with the same status; `e2e-hotkey SKIP` is on both sides)
  diff <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' target/r7-base-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound \|^test ') <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' target/r7-b-artifacts/ci-full-last.txt | grep -v '^e2e-sound \|^test ') | grep -c '^[<>]'
  #   prints 0 (every e2e stage, esc and the hook guard ran the same number of tests with the same results)
  grep -c '^stage test PASS .* passed=1803 failed=0 ignored=50' target/r7-b-artifacts/ci-full-last.txt   # 1
  grep -c '^stage deny PASS ' target/r7-b-artifacts/ci-full-last.txt                                 # 1 (the new crate passes the licence and dependency audit)
  diff target/r7-base-artifacts/e2e-sound-final.txt <(awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r7-b-artifacts/ci-full-last.txt)
  #   prints nothing: e2e-sound equals BASE's status; otherwise the rerun below
  ```
  The `e2e-sound` rule: when the `e2e-sound-final.txt` diff above printed anything, rerun that
  one stage once, right away, with exactly
  `caffeinate -dimsu just ci full e2e-sound; cp target/ci/last.txt target/r7-b-artifacts/e2e-sound-rerun.txt; /usr/sbin/sysctl -n vm.loadavg > target/r7-b-artifacts/loadavg-e2e-sound-rerun.txt`,
  then `awk '$1=="stage"{print $2, $3}' target/r7-b-artifacts/e2e-sound-rerun.txt` prints
  exactly `e2e-sound PASS` (pass) or exactly `e2e-sound FAIL` (**stop** and report; BASE's
  status is `e2e-sound PASS`, AC-0 item 2). Anything else: stop.
  The first word after `ci full` in the header (`PASS` or `FAIL`) is copied into the
  final-block report and is not a gate by itself: the stage lines above are.
- **AC-11 (section 11 row 9) Keys, tabs and the sidebar on the real path (T-WAKE and T-KEY of step 3, the
  sidebar, lamp and reopen stages).** Right after AC-10 (the `e2e-wake` stage of that run):
  ```bash
  log="$(awk '$1 == "logs" { print $2 }' target/r7-b-artifacts/ci-full-last.txt)e2e-wake.log"
  grep -o 'wake e2e: window=busy wakes=[0-9]*' "$log" | sed 's/.*=//'     # b: one line, b >= 20
  grep -o 'wake e2e: window=idle wakes=[0-9]*' "$log" | sed 's/.*=//'     # one line: 0
  grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' "$log"       # one line
  grep -o 'key e2e: focused_marks=[0-9]*' "$log" | sed 's/.*=//'          # f: one line, f >= 1
  grep -o 'other_marks=[0-9]*' "$log" | sed 's/.*=//'                    # one line: 0
  grep -o 'key e2e: error=[a-z-]*' "$log" | wc -l | tr -d ' '              # 0
  cp "$log" target/r7-b-artifacts/e2e-wake.log
  grep -c '^stage e2e-lamp PASS .* passed=3 failed=0 ignored=0' target/r7-b-artifacts/ci-full-last.txt      # 1
  grep -c '^stage e2e-sidebar PASS .* passed=4 failed=0 ignored=0' target/r7-b-artifacts/ci-full-last.txt   # 1
  grep -c '^stage e2e-reopen PASS .* passed=1 failed=0 ignored=0' target/r7-b-artifacts/ci-full-last.txt    # 1
  ```
- **AC-12 (section 11 row 9) Session-server code untouched and passing.** Right after AC-11:
  `SS > target/r7-b-artifacts/ss-tests.txt; diff <(sed -E 's/finished in [0-9.]+s//' target/r7-base-artifacts/ss-tests.txt) <(sed -E 's/finished in [0-9.]+s//' target/r7-b-artifacts/ss-tests.txt)`
  prints nothing; section 8 item 1 W-1 and W-2 print `0` and `0`. (The stage
  `bench-session-prov` is a bench and is not run, D-R7-20; O-6.)
- **AC-13 (section 11 row 10) Record, after the staging block of 13.4.** Each command prints the value in
  its comment:
  ```bash
  grep -c '^### R7-REC-[12] ' docs/specs/refactor-step7.md                                         # 2
  sed -n '/^## 17\. Results/,/^## 18\. Rollback/p' docs/specs/refactor-step7.md | grep -c '<'      # 0 (no placeholder left)
  git diff --cached --name-only                                                                    # docs/specs/refactor-step7.md (the only staged path)
  git diff --name-only                                                                             # .gitignore (the only unstaged change)
  ```
  and section 8 item 1 W-1 and W-2 print `0` and `0`.
- **AC-14 (all parts) Live app.** Every `cmp` of 19.1 exits 0.

---

## 13. Commits

Three commits (A, B, D), four when a heavy-gate fix lands as commit C (H-STOP); commit D holds
the records of section 17 only (D-R7-29). Local only: no push, no trailer of any kind (no
`Co-Authored-By`, no "Generated with" line; D-R7-25); never staged: `.gitignore`,
`docs/specs/refactor-step1-progress.md`, `docs/specs/refactor-handoff.md`, anything under
`target/`. No `git add -A`, `git add .` or `git commit -a`. Each lands only after its acceptance
criteria are met and the independent review of its staged diff against this spec says PASS; the
coordinator then makes it right away (P-6). Each subsection has a **staging block** (the
developer runs it, checks its output, then stops and hands off) and a **commit block** (the
coordinator runs it after the review PASS; every line of it, in order).

`UL` below stands for the two assignment lines `BASE=6a784ba` and `U=(...)` of section 8 item 1,
typed in full in the same shell call.

### 13.1 Commit A

Staging block (one `git add` line; the 13 files of list A and this spec):

```bash
git add -- crates/inkterm-app/src/lib.rs crates/inkterm-app/src/menu_glue.rs crates/inkterm-app/src/sidebar_keys.rs crates/inkterm-app/src/sidebar_menu.rs crates/inkterm-app/src/sidebar_record_tests.rs crates/inkterm-app/src/sidebar_rename.rs crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/win/sidebar_focus.rs crates/inkterm-app/src/win/tabbar.rs crates/inkterm-app/tests/data/r7/double-click.txt crates/inkterm-app/tests/data/r7/focus-keys.txt crates/inkterm-app/tests/data/r7/names.txt docs/MAP.md docs/specs/refactor-step7.md
git diff --cached --name-only | LC_ALL=C sort
git diff --cached --numstat | awk '{a+=$1; d+=$2} END {print NR, d}'
```

The second command prints exactly these 14 lines (anything else: stop, nothing is committed):

```
crates/inkterm-app/src/lib.rs
crates/inkterm-app/src/menu_glue.rs
crates/inkterm-app/src/sidebar_keys.rs
crates/inkterm-app/src/sidebar_menu.rs
crates/inkterm-app/src/sidebar_record_tests.rs
crates/inkterm-app/src/sidebar_rename.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/sidebar_focus.rs
crates/inkterm-app/src/win/tabbar.rs
crates/inkterm-app/tests/data/r7/double-click.txt
crates/inkterm-app/tests/data/r7/focus-keys.txt
crates/inkterm-app/tests/data/r7/names.txt
docs/MAP.md
docs/specs/refactor-step7.md
```

The third command prints `14 152` (14 staged files; 152 lines out, all of them Part A's: the
spec is a new file).

Commit block:

```bash
git commit -F - <<'EOF'
test: step 7 part A, sidebar decision modules freed of the app, with recordings

The sidebar's four decision modules (drop, keys, menus, rename) are to
move into a crate of their own. Three of them still named app-only
things: the winit key type, the muda menu, tracing, the tab title rule
and the tab bar's double-click constant.

- sidebar_keys takes an owned key (Logical, Named) in focus_key and
  route_in_focus; win/sidebar_focus converts the winit key
  (focus_route).
- the muda menu of sidebar_menu is built in menu_glue
  (sidebar_menu_native); the warning keeps its text and log target.
- sidebar_rename takes the name rule from inkterm_workspace
  (sanitise_name, same body) and defines DOUBLE_CLICK; the tab bar
  uses that value.
- the two checks that read app sources by include_str! move to the
  tests of win/sidebar_focus.

sidebar_record_tests pins, from the old code, the route of every
focus-mode key under every modifier combination, the name a rename
stores and the row double-click rule (tests/data/r7).

No behaviour change.

Spec: docs/specs/refactor-step7.md (section 4, D-R7-4..D-R7-10).
EOF
git log -1 --format=%s    # test: step 7 part A, sidebar decision modules freed of the app, with recordings
git rev-parse HEAD > target/r7-commit-a.txt
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.2 Commit B

Staging block (one `git add` line; the 32 paths of list B, the four deleted files among them,
and this spec; every check uses `--no-renames`, D-R7-35):

```bash
git add -- ARCHITECTURE.md Cargo.lock Cargo.toml crates/inkterm-app/Cargo.toml crates/inkterm-app/src/act/workspace.rs crates/inkterm-app/src/app.rs crates/inkterm-app/src/layout/mod.rs crates/inkterm-app/src/layout/sidebar_drop.rs crates/inkterm-app/src/lib.rs crates/inkterm-app/src/menu.rs crates/inkterm-app/src/menu_glue.rs crates/inkterm-app/src/sidebar_keys.rs crates/inkterm-app/src/sidebar_menu.rs crates/inkterm-app/src/sidebar_record_tests.rs crates/inkterm-app/src/sidebar_rename.rs crates/inkterm-app/src/win/ime.rs crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/win/panes.rs crates/inkterm-app/src/win/sidebar.rs crates/inkterm-app/src/win/sidebar_focus.rs crates/inkterm-app/src/win/sidebar_input.rs crates/inkterm-app/src/win/sidebar_menu.rs crates/inkterm-app/src/win/sidebar_rename.rs crates/inkterm-app/src/win/tabbar.rs crates/inkterm-core/Cargo.toml crates/inkterm-core/src/lib.rs crates/inkterm-core/src/sidebar/drop.rs crates/inkterm-core/src/sidebar/keys.rs crates/inkterm-core/src/sidebar/menu.rs crates/inkterm-core/src/sidebar/mod.rs crates/inkterm-core/src/sidebar/rename.rs docs/MAP.md docs/specs/refactor-step7.md
git diff --cached --no-renames --name-only | LC_ALL=C sort
git diff --cached --no-renames --diff-filter=D --name-only | wc -l | tr -d ' '; git diff --cached --no-renames --diff-filter=A --name-only | wc -l | tr -d ' '
git diff --cached --no-renames --numstat -- . ':(exclude)docs/specs/refactor-step7.md' | awk '{a+=$1; d+=$2} END {print NR, a, d}'
```

The second command prints exactly these 33 lines (anything else: stop, nothing is committed):

```
ARCHITECTURE.md
Cargo.lock
Cargo.toml
crates/inkterm-app/Cargo.toml
crates/inkterm-app/src/act/workspace.rs
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/layout/mod.rs
crates/inkterm-app/src/layout/sidebar_drop.rs
crates/inkterm-app/src/lib.rs
crates/inkterm-app/src/menu.rs
crates/inkterm-app/src/menu_glue.rs
crates/inkterm-app/src/sidebar_keys.rs
crates/inkterm-app/src/sidebar_menu.rs
crates/inkterm-app/src/sidebar_record_tests.rs
crates/inkterm-app/src/sidebar_rename.rs
crates/inkterm-app/src/win/ime.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/panes.rs
crates/inkterm-app/src/win/sidebar.rs
crates/inkterm-app/src/win/sidebar_focus.rs
crates/inkterm-app/src/win/sidebar_input.rs
crates/inkterm-app/src/win/sidebar_menu.rs
crates/inkterm-app/src/win/sidebar_rename.rs
crates/inkterm-app/src/win/tabbar.rs
crates/inkterm-core/Cargo.toml
crates/inkterm-core/src/lib.rs
crates/inkterm-core/src/sidebar/drop.rs
crates/inkterm-core/src/sidebar/keys.rs
crates/inkterm-core/src/sidebar/menu.rs
crates/inkterm-core/src/sidebar/mod.rs
crates/inkterm-core/src/sidebar/rename.rs
docs/MAP.md
docs/specs/refactor-step7.md
```

(`docs/specs/refactor-step7.md` is staged in B only if it changed since commit A, by a
coordinator ruling recorded in section 14; if it did not change, the list has 32 lines, without
that line, and the `git add` reports nothing for it.) The third command prints `4` and `7` (the
four moved files leave the app, seven files arrive in the crate). The fourth prints
`32 2587 2529`.

Review note: the independent reviewer of commit B's staged diff reads it with rename detection
(`git diff --cached -M`), where the four moves show only the `pub(crate)` -> `pub` change and
the formatter's reflow (5.2, AC-7's four hash lines). A review that read the moves as 2500 new
lines is not a PASS.

Commit block:

```bash
git commit -F - <<'EOF'
refactor: step 7 part B, new crate inkterm-core with the sidebar's pure decisions

The target architecture has an application core without I/O,
inkterm-core, that the app calls and that is tested without a window.
This is its first slice: the crate, and in it the sidebar's four
decision modules, moved from the app as they are:

  layout/sidebar_drop.rs -> inkterm_core::sidebar::drop
  sidebar_keys.rs        -> inkterm_core::sidebar::keys
  sidebar_menu.rs        -> inkterm_core::sidebar::menu
  sidebar_rename.rs      -> inkterm_core::sidebar::rename

Only visibility changes (pub(crate) -> pub). The crate depends on
inkterm-config and inkterm-workspace; the arch_rules test already
names it, so rules R-F2 and R-7 now check it. The app's callers are
re-pointed. Their 56 unit tests run by cargo test -p inkterm-core.

No behaviour change: the recordings of part A pass unchanged. No e2e
hook is removed in this slice: none of them tests what moved.

Spec: docs/specs/refactor-step7.md (section 5, D-R7-11..D-R7-17).
EOF
git log -1 --format=%s    # refactor: step 7 part B, new crate inkterm-core with the sidebar's pure decisions
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.3 Commit C, or the fix-up amend of commit B (only on an H-STOP ruling)

Runs only when the coordinator ruled a fix under H-STOP; the ruling names the form, (a) amend or
(b) commit C, and the paths. Staging block (the developer):

```bash
git add -- <each path the ruling names, in the ruling's order>
git diff --cached --no-renames --name-only | LC_ALL=C sort    # exactly the ruling's paths, LC_ALL=C sorted
UL; git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '; git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '    # W-1: 0, W-2: 0
```

Commit block, form (a), fix-up amend of commit B (the coordinator):

```bash
git commit --amend --no-edit
git log -1 --format=%s    # refactor: step 7 part B, new crate inkterm-core with the sidebar's pure decisions
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

Commit block, form (b), commit C (the coordinator; the two angle-bracket fields are copied
verbatim from the ruling: its one-line summary and its D-R7 id):

```bash
git commit -F - <<'EOF'
fix: step 7, <the ruling's one-line summary>

Fix of a heavy gate of section 11 row 9 (H-STOP), as ruled by the coordinator.

Spec: docs/specs/refactor-step7.md (D-R7-28, <the ruling's D-R7 id>).
EOF
git log -1 --format=%s    # fix: step 7, <the ruling's one-line summary>
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.4 Commit D (records)

Runs in section 11 row 10, only after row 9 passed and section 17 is filled (D-R7-29). Staging block:

```bash
git add -- docs/specs/refactor-step7.md
git diff --cached --name-only | LC_ALL=C sort    # exactly docs/specs/refactor-step7.md
```

Then AC-13; anything else: stop, nothing is committed.

Commit block (the coordinator, right after the review PASS of the staged diff):

```bash
git commit -F - <<'EOF'
docs: step 7 records

Fill section 17 of the step 7 spec: the commits of slice 7a, the test
listings of BASE, commit A and commit B, and the coordinator rulings of
the run. Records only: the step measures nothing, and its heavy block
ran ci full without the bench stages.

Spec: docs/specs/refactor-step7.md (section 17, D-R7-29, D-R7-20).
EOF
git log -1 --format=%s    # docs: step 7 records
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

---

## 14. Decisions

| ID | Decision | Reason |
|---|---|---|
| D-R7-1 | Scope is the first slice of migration row 7, called 7a: the crate exists and holds the sidebar's four pure decision modules. Slices 7b, 7c, 7d are deferred (D-R7-39) | The whole sidebar is 17 files and about 10000 lines tied to the window, the frame loop and timers; one coherent, reviewable change per step |
| D-R7-2 | The crate is `crates/inkterm-core`, package `inkterm-core`, with the top module `sidebar` | The name the architecture and `arch_rules` already use; "feature by feature" gives one module per feature |
| D-R7-3 | No `Msg`, `Effect`, `AppState`, `update` and no `inkterm-types` in this slice. The four modules stay plain functions over plain values | They already are pure; wrapping them in a message loop changes call sites across the window code and needs `inkterm-types`, which no row creates (O-2) |
| D-R7-4 | Two parts. A: the seams and the recordings, in place, on BASE logic. B: the move | Commit A proves the recordings on unchanged logic; commit B is then a move that a hash can check |
| D-R7-5 | The focus mode's key is the owned type `Logical<'a>` / `Named` (4.1), defined in the keys module; the `winit` conversion is `win::sidebar_focus::focus_route` | The core may not name `winit`. The type lives with its only user until `inkterm-types` exists (O-2) |
| D-R7-6 | `committed_name` uses `inkterm_workspace::space::sanitise_name` | Same body as the app's `sanitise_title` (1.2); the core may depend on the workspace crate, not on the app |
| D-R7-7 | `DOUBLE_CLICK` (500 ms) is defined in the rename module; the tab bar uses that value | One definition, in the module that moves; the tab bar's value cannot drift from it |
| D-R7-8 | The `muda` menu is built by private functions of `menu_glue.rs`; the warning names its log target `inkterm::sidebar_menu` | The core may not name `muda` or log; the log line stays byte-identical for anyone filtering on the target |
| D-R7-9 | Checks that read app source files by `include_str!` live in the app, in the tests of `win/sidebar_focus.rs` (4.4) | A crate outside the app cannot hold them, and they test the app's glue |
| D-R7-10 | T-R7-REC: three recorded files in `crates/inkterm-app/tests/data/r7/`, produced from BASE logic through the `winit` entry point; a mismatch writes to `target/r7-actual/` and never to a recorded file; Part B changes two `use` lines of the test module and no recorded file | The recordings judge both the seam of Part A and the move of Part B; a recording edited in the commit it judges proves nothing |
| D-R7-11 | The four files move with their tests and with no content change except `pub(crate)` -> `pub` and the formatter's reflow; AC-7 checks it by hash | A move that is provably only a move needs no line-by-line review of 2500 lines |
| D-R7-12 | The crate's manifest: workspace package fields, `doctest = false`, workspace lints, dependencies `inkterm-config` and `inkterm-workspace` only, no feature, `#![forbid(unsafe_code)]` | The smallest set the four modules need; within R-F2 |
| D-R7-13 | Workspace wiring: member and workspace dependency in the root `Cargo.toml`, the app's dependency line, `Cargo.lock` plus exactly 9 lines | `--locked` builds keep working; AC-7 pins the numstat |
| D-R7-14 | `arch_rules.rs` is not edited. Gates: 21 tests pass and the `R-F2 inactive` note goes from 2 lines to 0 | The rules were written for this crate in step 0; an edit would weaken the check that judges the step |
| D-R7-15 | Items of the moved modules that were `pub(crate)` become `pub`; nothing is re-exported from the crate root | Needed across the crate border; the app imports by module path |
| D-R7-16 | No e2e hook is deleted in slice 7a | Every sidebar hook drives a real window, shell or frame loop (1.3); none tests what the four modules decide, so no headless test replaces one. Deleting one would remove a gate, not move it (O-1) |
| D-R7-17 | Living docs: `ARCHITECTURE.md` (codemap and layering) and `docs/MAP.md`. `docs/specs/target-architecture.md`, `docs/specs/sidebar.md` and the vault page are not edited | A new crate must be on the map; the rest is a docs follow-up (O-5) |
| D-R7-18 | BASE gets no heavy run and no listing run: `6a784ba` differs from `e579d93` only in `docs/specs/refactor-step6.md`, so step 6's final-block artifacts (`target/r6-b-artifacts/`) are the reference | Saves a 30-minute run and a listing build (as D-R6-18) |
| D-R7-19 | Order: all code first with fast gates, each heavy gate once on the final tree | The owner's rule (D-R3-83) |
| D-R7-20 | **(2026-12-08, owner ruling relayed by the coordinator; for step 7 and later steps except migration step 9 (render pipeline))** The heavy block runs `ci full` without the bench stages `bench`, `bench-wanderer`, `bench-mark`, `bench-sidebar`, `bench-stroke-gpu` and `bench-session-prov` (a bench, 1.6). It uses the driver's own stage selection: `just ci full` followed by the 23 other stage names, in profile order (AC-10). Every non-bench stage runs | Owner ruling. The stage list is an existing, documented feature of the driver (1.6); nothing under `scripts/ci` changes |
| D-R7-21 | `CI_SKIP` is not used | `docs/specs/ci.md` forbids agents to add it; a stage list reaches the same set without declaring a skip |
| D-R7-22 | Empty-diff gates W-1, W-2, H-1 over the 104 paths of `U`; the session-server check is the `SS` test function plus the empty diff | The step must not disturb the other crates or the session-server work; `bench-session-prov` is not part of the check any more (D-R7-20, O-6) |
| D-R7-23 | No bench A/B and no other measurement | The row's gains are structural; the owner's rule is no A/B unless clearly needed (O-7) |
| D-R7-24 | The release binary's `INKTERM_*` names are compared with a BASE build (AC-9) | Proves no hook or variable appeared or vanished in the shipped build |
| D-R7-25 | Commits are local, made by the coordinator right after each one's own review PASS; no push; no trailer of any kind | The owner's rule relayed with the request (P-6) |
| D-R7-26 | The patches are formatted; `cargo fmt --all -- --check` must be clean right after each apply | The formatter is the house style |
| D-R7-27 | Both parts are exact text: `target/r7-base-keep/r7-part-a.patch`, `r7-part-b.patch` and their manifests, with a second copy in `~/.local/share/inkterm-refactor/r7-base-keep/` (written and their four sha256 values verified in both places on 2026-12-08). P-3 checks the hashes and restores a missing file from the second copy | The developer never decides; `target/` is untracked and `cargo clean` deletes it |
| D-R7-28 | H-STOP: a failed heavy gate is ruled by the coordinator as an amend of B or a commit C | As D-R6-29 |
| D-R7-29 | Section 17 is filled after section 11 row 9 and committed as commit D, records only | As D-R6-31 |
| D-R7-30 | The spike: a `git archive` copy of `6a784ba` outside the repository with its own `CARGO_TARGET_DIR`; both parts written there until `fmt`, the three `clippy` runs, the `cargo check` runs, the release build, the app's library tests and the crate's tests were clean; the copy removed. Its result is the two patches. No cargo build, check or test ran in the repository | The request's way; another agent may be building in the repository |
| D-R7-31 | The live app is hands-off; it is identified by executable path in a `before` listing and compared after every part (19.1) | Owner rule |
| D-R7-32 | STOP rule (19.3): the developer never decides | Owner rule of 2026-12-03 |
| D-R7-33 | Expected counts: Part A changes the app's library by -1 +5 names; Part B moves 56 names to the crate (7.4) | Measured on the libraries in the spike; totals computed from BASE's sourced numbers |
| D-R7-34 | Structural gates G1..G10 prove the seam and the move | "The modules are free of the app" and "the app no longer holds them" are claims about code; they are checked as such |
| D-R7-35 | Every staging check uses `--no-renames`; the four deleted files are named in the `git add` line | With rename detection `git diff --cached --name-only` hides the deleted paths, so a missed deletion would not show |
| D-R7-36 | P-8: the build does not start while another cargo build runs | Two builds would share `target/` and its lock; a release build by another agent was possible on 2026-12-08 |
| D-R7-37 | **(2026-12-08, coordinator; closes O-1)** No e2e hook is deleted in 7a; D-R7-16 stands | Coordinator ruling |
| D-R7-38 | **(2026-12-08, coordinator; closes O-2)** No `inkterm-types`, `Msg`, `Effect`, `AppState` or `update`; the owned key type stays in `inkterm_core::sidebar::keys`; D-R7-3 and D-R7-5 stand | Coordinator ruling |
| D-R7-39 | **(2026-12-08, owner ruling relayed by the coordinator; closes O-3)** Slices 7b, 7c and 7d are deferred follow-ups, like 3b-6b; step 7 is slice 7a only. The record is the fixed line `Migration row 7: slice 7a done; slices 7b, 7c, 7d deferred (D-R7-39).` of R7-REC-1; `docs/specs/target-architecture.md` is not edited (D-R7-17) | Owner ruling |
| D-R7-40 | **(2026-12-08, coordinator; closes O-4, O-5, O-8)** Deferred follow-ups, out of scope of this step | Coordinator ruling |
| D-R7-41 | **(2026-12-08, owner ruling relayed by the coordinator; closes O-6, O-7)** D-R7-20 and D-R7-23 stand; bench stages run only in migration step 9 (render pipeline) | Owner ruling |
| D-R7-42 | **(2026-12-08, coordinator; closes O-9)** Both widenings are accepted: `win::sidebar_focus` becomes `pub(crate)`, and the recordings directory `crates/inkterm-app/tests/data/r7/` is added | Coordinator ruling |
| D-R7-43 | **(2026-12-08, coordinator)** The rulings made before the build are this spec's text at commit A and are not repeated in R7-REC-2 | As D-R6-44 in step 6 |

## 15. Unverified statements (collected)

The spike (D-R7-30) proved the build-time statements; they are listed with their result so that
nothing silently changes status. What stays unverified needs the real gates (the app's
integration and e2e tests never ran outside `just ci`).

| # | Statement | Status | Checked by |
|---|---|---|---|
| U-1 | The tree compiles and lints clean after each part in the default, `e2e-hooks`, `soak` configurations; the crate alone; release at commit B | **proven (spike)**: the three `clippy` runs, the three app `cargo check --all-targets` runs and (at B) the crate's `cargo check` rc=0 with no warning on both trees; release build rc=0 at commit B | AC-1, AC-5, AC-9 in the repository |
| U-2 | The recordings pass on BASE logic, at commit A and unchanged at commit B | **proven (spike)**: produced on the copy of BASE plus the pass-through seam; 691 app tests passed at A; 635 app + 56 crate tests at B; the filters of AC-3 and AC-8 printed the stated lines | AC-3, AC-8 |
| U-3 | The listing totals of 7.4, `test-unit` 1163, `test` 1803 | **computed**, not run: BASE's sourced numbers plus the measured name differences (+4 at A; 56 names re-homed at B). The check lines of AC-6 were run on name lists built from `cargo test -- --list`, not on `r2-list.sh` output | AC-2, AC-3, AC-6, AC-8, AC-10 |
| U-4 | The structural numbers G1..G10 | **proven (spike)** at BASE, commit A and commit B, in `bash` and `zsh` | AC-0, AC-4, AC-7 |
| U-5 | The integration and e2e suites (`crates/inkterm-app/tests/it`, every `e2e-*` stage, the render goldens, `esc`) pass on the patched tree | **not verified**: the spike ran only library unit tests | AC-10, AC-11 |
| U-6 | The `deny` stage accepts the new crate | **not verified** (not run). The manifest takes `license` and `publish` from the workspace like every other crate and adds no third-party dependency | AC-10 |
| U-7 | A stage-list run of `just ci full` writes a summary with `subset=1`, 23 stage lines and the `logs` line AC-11 reads | **read** in `scripts/ci/run.sh` (1.6), **not run** with 23 names; step 6 ran the one-stage form (`just ci full e2e-sound`) as specified there | AC-10, AC-11 |
| U-8 | `ci-meta`, `ci-selftest`, `net-guard`, `fuzz-check`, `single-pane-guard`, `wanderer-hook-guard` are not disturbed by a new workspace member | **partly proven (spike)**: `scripts/ci/meta.sh` rc=0 on the tree at commit B; the others not run | AC-10 |
| U-9 | The move costs nothing noticeable at run time | **not verified** (no measurement, D-R7-23; no bench stage runs, D-R7-20) | nothing in this step (O-7) |
| U-10 | `target/r2-list.sh` labels the crate's tests `inkterm-core` and lists them only in the `default` listing | **read** in the script (the label is the package name; `e2e` and `soak` list `-p inkterm-app` only), not run | AC-6 |
| U-11 | `git apply --check` of Part B on the tree at commit A, both manifests, and the staging line of 13.2 | **proven (spike)** on a clean copy (round trip of section 5; the staging line staged 32 paths, 4 of them deletions); Part A's check also on the repository itself | the apply blocks; 13.2 |
| U-12 | The release binary carries the same `INKTERM_*` names as BASE's | **proven (spike)** against `target/r6-base-artifacts/inkterm-release` (a build of `15be1ba`); not against a build of `6a784ba` itself | AC-0 item 3, AC-9 |
| U-13 | The warning's log target at BASE is `inkterm::sidebar_menu` | **by reading** (library crate `inkterm`, module `sidebar_menu`, `tracing`'s default target is the module path); not observed at run time: the branch needs a `muda` error | review of commit A against 4.2 |
| U-14 | The second command of section 9 prints `2` at commit A | **computed** (commit A adds no crate; spike: `2` at BASE, `0` at B) | AC-4 |

## 16. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| The owned key maps a `winit` key differently from BASE | A focus-mode key does something else or is swallowed | 1248 recorded routes through the `winit` entry point, made from BASE logic; the unit tests of the keys module; `e2e-wake` T-KEY on the real path |
| `sanitise_name` and `sanitise_title` differ on some input | A renamed row stores another name | Same body by reading; 20 recorded inputs; O-4 names the remaining duplicate |
| The new crate breaks a ci stage that inspects the workspace (`deny`, `ci-meta`, guards) | The heavy block stops | U-6, U-8; H-STOP |
| `Cargo.lock` drifts beyond the 9 lines | Another dependency version in the build | The patch is the text; AC-7 pins `9 0 Cargo.lock`; every cargo command carries `--locked --offline` |
| The patch files are lost or altered before the build | A part cannot be applied, or a different text is applied | P-3 checks the four sha256 values; the manifests are checked after each apply; second copy (D-R7-27) |
| Collision with the session-server work | WP-SS breaks | No file of those crates is edited; section 8, AC-12 |
| A concurrent cargo build by another agent | Lock waits, half-built artifacts read by a gate | P-8; stop and report |
| The step's cost at run time is not measured and no bench stage runs | A slowdown would not be seen in this step | Not on a per-frame path (section 10); migration step 9 (render pipeline) runs the benches again (D-R7-20, D-R7-41) |
| A test disturbs the owner's running Inkterm | Lost work | Tests run only through `just ci` (isolated state) and `cargo test` (no app); the new tests start nothing; live-app listing before and after every part; no signal by name (19.1) |
| The `e2e-sound` stage flakes on the real audio device | A false stop | The rerun rule of AC-10 (D-R3-82) |

## 17. Results

Filled in section 11 row 10, after row 9 passed, by the developer from the named files only, and
committed as commit D (13.4, D-R7-29). Every angle-bracket placeholder below is replaced, no
other text is typed; the fixed lines (the `Migration row 7` line and the closing paragraph of
R7-REC-1) stay as written. The two headings below are unique in this file.

### R7-REC-1 Commits and counts

BASE `6a784ba`; commit A `dc99a83`; commit B `7c1383d`; commit C `none`.

| Listing | BASE | Commit A | Commit B |
|---|---|---|---|
| default | 1844/50 | 1848/50 | 1848/50 |
| e2e | 795/57 | 799/57 | 743/57 |
| soak | 695/3 | 699/3 | 643/3 |

Heavy block header: `ci full FAIL run=20261208T073936Z-4593 sha=7c1383d dirty=1 t=410s pass=21 fail=1 skip=1 subset=1`; loadavg
`{ 2.88 3.24 3.30 }`. Bench stages: not run (D-R7-20).

Migration row 7: slice 7a done; slices 7b, 7c, 7d deferred (D-R7-39).

(each cell is tests/ignored: tests = `wc -l target/r7-SIDE-artifacts/list-NAME.txt | awk '{print $1}'`,
ignored = `wc -l target/r7-SIDE-artifacts/ign-NAME.txt | awk '{print $1}'`, with SIDE `base`,
`a`, `b` for the columns BASE, Commit A, Commit B and NAME `default`, `e2e`, `soak` for the rows.
Commit A: `git rev-parse --short "$(cat target/r7-commit-a.txt)"`. Commit B:
`git log --format=%h --grep='^refactor: step 7 part B' -1`. Commit C:
`git log --format=%h --grep='^fix: step 7' -1`, or the word `none` when that prints nothing.
This paragraph stays as written.)

### R7-REC-2 Coordinator rulings

(Rulings made during the run only; rulings made before the build are in section 14.)

R7-H1, 2026-12-08, coordinator: e2e-sound failed twice (run ids 20261208T073936Z-4593, 20261208T074642Z-18055) and passed on rerun2 (run id 20261208T075047Z-20080); real-device timing (D-R3-82), no code change, no commit C.

## 18. Rollback

Parts A and B are one commit each, and an H-STOP fix is commit C or an amend of B. **There is
no data, file-format or state migration**: no file the app writes or reads changes, no setting,
no hook; the shipped app (`/Applications/Inkterm.app`) is not built, replaced or signalled by
any step. Commit D changes this spec only.

- **Triggers:** an AC count that differs; a non-empty diff of section 8 item 1; a ci stage whose
  status or test counts differ from BASE's; a recording that fails; an `arch_rules` failure; any
  behaviour report from the owner (a sidebar key that does something else in the focus mode, a
  context menu with other entries or shortcuts, a rename that stores another name, a row double
  click that does not open the rename, a drop that lands elsewhere).
- **Before a commit:** the developer does not restore anything on his own; he reports the state
  and the coordinator decides.
- **After commit B:** `git revert --no-edit <commit B>` moves the four files back into the app,
  removes `crates/inkterm-core` and restores `Cargo.toml`, `Cargo.lock` and the docs; Part A
  stays (its seams and recordings pass on both forms); about 2 minutes plus one rebuild. After
  commit D: revert D, then C when it exists, then B. Commit A is reverted only if its seams or
  recordings themselves are unwanted (`git revert --no-edit <commit A>` after B's revert). A
  revert is a new commit: the developer only proposes the exact command; it runs after a fresh
  owner approval relayed by the coordinator.
- **Verify the rollback of B:** `GN7` (section 12) prints the lines of AC-4 (the 10 lines of
  AC-0 item 4 with `G2 27`, `G5 0`, `G7 0`, `G10 2 2`); `test ! -e crates/inkterm-core && echo ok`
  prints `ok`; the first six `RT7` lines of AC-3 print their texts; the second command of
  section 9 prints `2`; `just ci fast` gives `test-unit ... passed=1163`.

## 19. Constraints for the implementer

### 19.1 The live app (D-R7-31)

- The live app is **any process whose executable path is under `/Applications/Inkterm.app`**.
  It, its config (`~/.config/inkterm/`), its state
  (`~/Library/Application Support/Inkterm/`, the session file among it), logs and
  `$(getconf DARWIN_USER_TEMP_DIR)inkterm-<uid>/` are hands-off: not written, not signalled, not
  read beyond the listing below. No pid is assumed anywhere. **`session.json` of the owner is
  never opened, copied or listed.**
- Listing, taken when no test of ours runs (`<name>` is `before`, `after-1`, `after-2`,
  `after-3`, `after-4`, as section 11 says):
  ```bash
  { for p in $(pgrep -x inkterm); do printf '%s %s\n' "$p" "$(ps -o comm= -p "$p")"; done; ls -l "$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/" 2>/dev/null; } > target/r7-liveapp-<name>.txt
  cmp target/r7-liveapp-before.txt target/r7-liveapp-after-<n>.txt
  ```
  A difference: stop and report; nothing is "fixed". (If the owner restarts the app during the
  work the pid line differs: that is reported, and the coordinator rules a new `before`.)
- No `pkill`, `killall` or `kill` by name. `kill <pid>` only for a pid whose
  `ps -o comm= -p <pid>` path is under this repository's `target/`, and only on a coordinator
  ruling. **Never a pid whose path is under `/Applications`.**
- Not run in step 7: `cargo run`, `just run`, `just bundle`, `just dist`, `just bench` (bare or
  with arguments), `just soak`, `just latency-owner`, `tests/tools/baseline.sh`,
  `tests/tools/bench.sh`, any `inkterm` binary by hand (the release binaries of AC-0 and AC-9
  are built and read with `strings`, never started), and `just ci full` without the 23 stage
  names of AC-10 (that form would run the bench stages).
- App starts happen only through `just ci ...` (isolated state and configuration). The tests of
  4.5 and the crate's tests start no app, no window, no shell and no thread.

### 19.2 Repository rules

- Only the commits of section 13; no push, no stash, no `git worktree`, no `--no-verify`, no
  `CI_SKIP`.
- Exactly one new crate, `crates/inkterm-core`, with the two path dependencies of 5.1; no
  third-party dependency is added; `Cargo.lock` changes by exactly the 9 lines of the patch; no
  tool install; no `cargo update`.
- Only the files of section 0 are written in the repository; scratch only under `target/`
  (names `r7-*`). `target/r7-base-keep/` is read only: the developer never writes or deletes a
  file in it. `target/r7-actual/` is written only by a failing test and is never copied over a
  recorded file.
- No test is marked `#[ignore]`; no `std::env::temp_dir()` call is added (the patches add none).
- The only files created in the repository are the 4 new files of list A and the 7 of list B;
  the only files deleted are the 4 moved files of list B.
- Nothing under `scripts/`, `tests/tools/`, `.github/` or the `justfile` is edited.

### 19.3 STOP rule (D-R7-32)

The developer stops, changes nothing further and reports to the coordinator (what was run, the
exact output, the state of the tree) when:

- a precondition fails;
- a command prints something other than its expected output and the spec names no next action;
- a patch does not apply, a manifest line is not `OK`, or a sha256 of P-3 differs;
- the compiler reports any error or warning on the patched tree;
- `clippy` or `rustfmt` asks for any change (the patches are clean in the spike);
- an existing test, a recording or an `arch_rules` rule fails;
- anything requires a choice between two ways of doing it.

A stop is never resolved by the developer's own judgement, by a re-run "to see", by editing an
expectation, a recorded file or a rule, or by editing a file outside section 0. The
coordinator's ruling is written into section 14 as a new D-R7 id before the work continues.

## 20. Definition of done

- AC-0..AC-14 met; the outputs are in the hand-offs of Parts A and B and the final-block report
  of section 11 row 9; section 17 filled and committed as commit D (AC-13).
- The crate `inkterm-core` exists, is a workspace member, has `#![forbid(unsafe_code)]`, and
  `arch_rules` R-F2 and R-7 are active for it and pass (21 tests, no `R-F2 inactive` note).
- `inkterm_core::sidebar::{drop, keys, menu, rename}` hold the four modules; the app holds none
  of them (G4 `0`) and reaches them only through the crate (G2 `0`, G3 `27`); their 56 tests
  pass by `cargo test -p inkterm-core`.
- The recordings of commit A pass unchanged at commit B; the four moved files equal their text
  at commit A up to `pub(crate)` -> `pub` and formatting (AC-7).
- The heavy block ran every non-bench stage of `ci full` once on the final tree with BASE's
  statuses and counts (`test` 1803); no bench stage ran (D-R7-20).
- Independent review of each commit's diff against this spec says PASS; the commits as in
  section 13 (A, B, D, and C only after an H-STOP ruling), each made by the coordinator after
  its review PASS.
- Every path of `U` byte-identical to BASE, the session-server crates and
  `docs/specs/session-server.md` among them.
- The live-app listing is identical before and after.
- **Not done by this slice, by decision:** no e2e hook is deleted (D-R7-16), no `Msg` / `Effect`
  / `update` exists (D-R7-3); slices 7b-7d of row 7 are deferred (D-R7-39).

---

## 21. Items raised for the coordinator (all closed)

All nine items are closed (D-R7-37..D-R7-43); each ruling is recorded in section 14 (P-7). Items that touch what the owner sees are marked **(user-visible)**; none is.

| # | Item | Recommendation | Closed by |
|---|---|---|---|
| O-1 | **No hook is deleted in slice 7a**, although row 7 says "deleting each matching hook in the same step". Reading taken: a hook is deleted when a headless test replaces what it checks. The sidebar's hook `INKTERM_SIDEBAR_E2E` checks real shells, a real window and the frame loop (1.3); nothing that moved was tested through it. Deleting it fully needs: the status feed (`SidebarFeed`) and the draw list (`SidebarPaint`) in the core with a fake clock, headless tests for what `script:status`, `status2`, `idle`, `move` assert, and a decision on the stages `e2e-sidebar` and `bench-sidebar`, `tests/tools/bench.sh` and `baseline.sh`, which use the hook. The gallery values `rows` / `hover` have only a by-hand consumer (an ignored test no stage runs) and could go earlier, but that removes the owner's by-hand gallery | Accept the reading for 7a. Decide the hook with the slice that moves `SidebarFeed` (O-3) | **closed:** D-R7-37 |
| O-2 | **`inkterm-types`, `Msg`, `Effect`, `AppState`, `update` are not introduced.** The architecture puts `Msg`, `Effect` and the owned key event in `inkterm-types`, and no migration row creates that crate. In 7a the owned key (`Logical`, `Named`) lives in `inkterm_core::sidebar::keys` and the modules are called as plain functions | Accept for 7a. Rule which step creates `inkterm-types` (a slice of step 7, or its own row) before the first feature that needs a message loop | **closed:** D-R7-38 |
| O-3 | **Row 7 stays open.** Proposed next slices for the sidebar, each its own spec: 7b `SidebarFeed` (status tracking and its timers behind an injected clock; the `e2e-hooks` counters with it), 7c `SidebarPaint` (the draw list as data; its `builds` counter), 7d the pointer and focus state of `win/sidebar_input.rs` / `win/sidebar_focus.rs`; then the other features the crate map names (routing, bindings, search, focus, overrides, settings preview) | ~~Rule the order; 7b first, because it decides O-1~~ (superseded by D-R7-39) | **closed:** D-R7-39 |
| O-4 | **The duplicate name rule stays:** `layout::tab::sanitise_title` (app, tab titles) and `inkterm_workspace::space::sanitise_name` have the same body. 7a makes the rename use the workspace one and leaves the app's for tab titles. The step 6 follow-up (session schema into `inkterm-workspace`) was **not** a prerequisite for 7a | Fold the duplicate into the step 6 follow-up | **closed:** D-R7-40 |
| O-5 | **Docs not updated:** `docs/specs/target-architecture.md` (the crate map still says `inkterm-core` is new and describes it by `update`), `docs/specs/sidebar.md` (3 mentions of the moved files' old paths) and the vault page | A docs follow-up after commit B (as D-R6-45) | **closed:** D-R7-40 |
| O-6 | **The session-server check lost its bench stage.** Steps 4 to 6 required `stage bench-session-prov PASS`. It is a bench (`cargo bench -p inkterm-term --bench session_provisional`), so the ruling of D-R7-20 removes it; the check is now the `SS` tests plus the empty diff over the session-server crates. 7a touches no line of `inkterm-term` or `inkterm-mux*` | Accept; the stage runs again in migration step 9 (render pipeline) | **closed:** D-R7-41 |
| O-7 | **No bench A/B is proposed, and no bench stage runs at all in this step.** If wanted: an interleaved A/B of commit A against commit B with `bench` and `bench-sidebar` would take about 75 to 80 minutes (step 5's estimate for the same kind of run) and be judged on medians only (D-R0-26a) | Do not run it: 7a adds one `match` per focus-mode key press and moves code between crates | **closed:** D-R7-41 |
| O-8 | **The crate's dependency tree is wider than its two direct dependencies suggest:** through `inkterm-config` it contains `serde`, `toml` and the file watcher `notify` with `objc2-core-foundation` / `objc2-core-services`. R-F2 allows `objc2` crates behind `notify`, and `arch_rules` passes. A headless `cargo test -p inkterm-core` therefore still compiles those. Splitting the chord and action types out of `inkterm-config` (into `inkterm-types` or `inkterm-input`) would make the core's tree minimal | Accept for 7a; decide with O-2 | **closed:** D-R7-40 |
| O-9 | **Two small widenings in the app:** `win::sidebar_focus` becomes `pub(crate)` (was private to `win`) so that the recording test reaches `focus_route`; and a second recordings directory, `crates/inkterm-app/tests/data/r7/` (3 files, the largest 1260 lines) | Accept | **closed:** D-R7-42 |
