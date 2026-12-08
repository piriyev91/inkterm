# Refactor step 8, slice 8a: the crate `inkterm-macos` exists and holds the Launch Services, Dock, secure-input and small AppKit glue behind one main-thread registry - implementation specification

Status: **draft 3, 2026-12-08: the coordinator's rulings on O-1..O-12 recorded (D-R8-47..D-R8-52; D-R8-53 records where the pre-build rulings live); reviewed (PASS-WITH-FIXES), fixes applied.** Step 8 of the 13-step migration
(`docs/specs/target-architecture.md:87`, row 8: "Extract `inkterm-macos`; one main-thread
registry for AppKit callbacks", gain "AppKit `unsafe` isolated"). This spec builds **the first
slice only (8a)**; slices 8b, 8c, 8d and 8e of row 8 are deferred follow-ups (D-R8-1, section
21 O-1). Steps 3b, 4b, 5b, the step 6 follow-up, slices 7b-7d and steps 9 and later are out of
scope; the session server (`crates/inkterm-mux`, `crates/inkterm-mux-proto`,
`docs/specs/session-server.md`) is not touched. Decisions **D-R8-1..D-R8-53** (section 14).
Section 21 lists the items raised for the coordinator: O-1..O-12 are closed at draft 2 by the
rulings D-R8-47..D-R8-52; D-R8-53 records where the pre-build rulings live.

**Owner rule (in force from 2026-12-03): the spec decides everything before the build** (names,
paths, contents, commands, expected numbers); the developer never chooses. A point this spec does
not close is a gap: **the developer stops and reports it** (section 19.3).

Claims marked **(verified)** were checked on 2026-12-08 in `~/Documents/inkterm`, branch
`session-server`, HEAD `8be5c95` (`docs: step 7 records`), by reading the files cited or by the
read-only command named. **(spike)** = proven on 2026-12-08 in a throw-away copy of `8be5c95`
(`git archive`, outside the repository, own `CARGO_TARGET_DIR`; D-R8-36): both parts were
written and applied there and `cargo fmt --all -- --check`, the three `cargo clippy` runs of
`just clippy`, `cargo check --all-targets` in the default, `e2e-hooks` and `soak` builds, the
release build, the app's library unit tests and the new crate's tests ran; no app was started,
and nothing ran in the repository except read-only commands. **(sourced)** = taken from the
step 7 record (`docs/specs/refactor-step7.md` section 17, `target/r7-b-artifacts/`), not
re-measured. **(computed)** = derived from a measured number by the arithmetic shown.
**(unverified)** = not yet run; section 15 collects those. Line numbers are of the BASE tree;
they are hints for the reviewer, not anchors: nothing in this step is typed or searched for by
hand.

Both parts are applied from patch files (D-R8-33); the patches are the normative text and are
formatted (`cargo fmt --all -- --check` is clean on both trees, spike).

---

## 0. Parts, files and order

| Part | What | Files written |
|---|---|---|
| A | Preparation in place, in the app crate. The four modules `apple_events`, `dock`, `macos`, `secure_input` lose every use of another app module: their five `thread_local!` statics become the slots of one new module `registry` (the main-thread registry), the link opener leaves `macos.rs` for a new app module `links.rs`, the duplicate Carbon query of `hotkey.rs` is replaced by the one of `secure_input.rs`, the dialog-render helper takes its texts as arguments, the items the app will import become `pub`, and every log call names its target. **No behaviour change; no crate is added** | the 13 files of list A below, `docs/specs/refactor-step8.md` (this spec) |
| B | The move: the new workspace crate `crates/inkterm-macos` gets the five modules `apple_events`, `dock`, `macos`, `registry`, `secure_input`, **byte for byte**; the app depends on it and its callers are re-pointed. `ARCHITECTURE.md` and `docs/MAP.md` name the crate | the 36 paths of list B below; plus `docs/specs/refactor-step8.md` only when a D-R8 ruling was recorded after commit A |

List A (13 files; numstat in 4.7):

```
crates/inkterm-app/src/act/app.rs
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/apple_events.rs
crates/inkterm-app/src/dock.rs
crates/inkterm-app/src/hotkey.rs
crates/inkterm-app/src/lib.rs
crates/inkterm-app/src/links.rs                          (new)
crates/inkterm-app/src/macos.rs
crates/inkterm-app/src/registry.rs                       (new)
crates/inkterm-app/src/secure_input.rs
crates/inkterm-app/src/t_sec_app.rs
crates/inkterm-app/src/win/input.rs
docs/MAP.md
```

List B (36 paths: 24 changed, 5 deleted, 7 new; numstat in 5.5):

```
ARCHITECTURE.md
Cargo.lock
Cargo.toml
crates/inkterm-app/Cargo.toml
crates/inkterm-app/src/act/edit.rs
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/apple_events.rs                   (deleted: moved)
crates/inkterm-app/src/audit_b_tests.rs
crates/inkterm-app/src/close.rs
crates/inkterm-app/src/dock.rs                           (deleted: moved)
crates/inkterm-app/src/hotkey.rs
crates/inkterm-app/src/instance.rs
crates/inkterm-app/src/ipc.rs
crates/inkterm-app/src/lib.rs
crates/inkterm-app/src/macos.rs                          (deleted: moved)
crates/inkterm-app/src/menu_glue.rs
crates/inkterm-app/src/registry.rs                       (deleted: moved)
crates/inkterm-app/src/secure_input.rs                   (deleted: moved)
crates/inkterm-app/src/session_glue.rs
crates/inkterm-app/src/settings/selftest.rs
crates/inkterm-app/src/sidebar_pty.rs
crates/inkterm-app/src/ui_selftest.rs
crates/inkterm-app/src/win/input.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/panes.rs
crates/inkterm-app/src/win/sidebar.rs
crates/inkterm-app/src/win/sidebar_glue.rs
crates/inkterm-app/src/win/tabbar.rs
crates/inkterm-macos/Cargo.toml                          (new)
crates/inkterm-macos/src/apple_events.rs                 (new: moved)
crates/inkterm-macos/src/dock.rs                         (new: moved)
crates/inkterm-macos/src/lib.rs                          (new)
crates/inkterm-macos/src/macos.rs                        (new: moved)
crates/inkterm-macos/src/registry.rs                     (new: moved)
crates/inkterm-macos/src/secure_input.rs                 (new: moved)
docs/MAP.md
```

Not touched by any part (the list `U` of section 8, 102 paths): every other crate
(`inkterm-term`, `-mux`, `-mux-proto`, `-render`, `-workspace`, `-input`, `-audio`, `-config`,
`-core`); `crates/inkterm-app/tests`, `crates/inkterm-app/proptest-regressions`; every file of
`crates/inkterm-app/src` that is in neither list (among them `arch_rules.rs`, `a11y.rs`,
`responder.rs`, `tab_editor.rs`, `hotkey_panel.rs`, `menu.rs`, the whole `layout/` directory,
every `settings/` file except `settings/selftest.rs`); `fuzz`, `clippy.toml`, `rustfmt.toml`,
`deny.toml`, `justfile`, `scripts`, `tests`, `shaders`, `assets`, `packaging`,
`docs/specs/session-server.md`, `docs/specs/target-architecture.md`, `docs/specs/sidebar.md`,
`docs/specs/ci.md`, `docs/specs/refactor-step7.md`, `docs/audit`, `docs/PERF.md`,
`docs/STACK.md`, `docs/SECURITY-AUDIT.md`, `docs/DEVIATIONS.md`, `SPEC.md`, `README.md`,
`.github`, `.config/nextest.toml`.

Order: AC-0 (BASE capture) -> Part A -> fast gates -> commit A -> Part B -> fast gates ->
commit B -> the heavy block, once, on the committed tree -> records (commit D). Section 11 has
the steps.

---

## 1. Facts this spec builds on

### 1.1 What the architecture asks of `inkterm-macos` (verified)

- Crate map (`docs/specs/target-architecture.md:31`): `inkterm-macos` (new) holds the `objc2`
  and AppKit glue (menu, dock, Apple Events, notifications, secure input, hotkey panel,
  display-link shim, the settings window views); "one main-thread registry replaces the
  `thread_local!` set"; it may depend only on `inkterm-types`.
- Migration row 8 (`docs/specs/target-architecture.md:87`) is quoted in the status line above.
- `inkterm-types` does not exist (verified: no `crates/inkterm-types`); no migration row
  creates it (step 7, O-2).
- `inkterm-macos` does not exist at BASE (verified: `test ! -e crates/inkterm-macos`).

### 1.2 The AppKit and `unsafe` code of the app at BASE (verified by the counter `UN8` of section 12)

`UN8` counts the word `unsafe` on lines that are not `//` comment lines. At BASE:

| Scope | Files with `unsafe` | Tokens |
|---|---|---|
| `crates/inkterm-app/src` | 24 | 261 |
| whole `crates/` tree (the app, the other crates, their tests and benches) | 33 | 295 |

The 261 tokens of the app by group:

| Group | Files (tokens) | Tokens | Slice |
|---|---|---|---|
| Launch Services, Dock, small AppKit calls, secure input | `apple_events.rs` (15), `dock.rs` (13), `macos.rs` (20), `secure_input.rs` (7) | 55 | **8a (this spec)** |
| Duplicate Carbon query in the hotkey module | 2 of the 7 tokens of `hotkey.rs` | 2 | **8a: removed, not moved** (4.3) |
| Accessibility query, tab editor, responder | `a11y.rs` (3), `tab_editor.rs` (10), `responder.rs` (11) | 24 | 8b |
| Hotkey panel and the Carbon hotkey externs | `hotkey_panel.rs` (27), `hotkey.rs` (5) | 32 | 8c |
| Settings window views | `settings/build.rs` (9), `classes.rs` (31), `mod.rs` (16), `selftest.rs` (14), `widgets.rs` (49) | 119 | 8d |
| Menu, IME, tab bar, e2e helpers, and `libc` calls that are not AppKit | `menu.rs` (3), `menu_glue.rs` (5), `win/ime.rs` (2), `win/tabbar.rs` (1), `win/key_e2e.rs` (4), `win/latency_e2e.rs` (5), `close.rs` (1), `ipc.rs` (5), `layout/session.rs` (1), `soak.rs` (2) | 29 | 8e |

(55 + 2 + 24 + 32 + 119 + 29 = 261.)

The four modules of slice 8a at BASE (line counts by `wc -l`):

| File at BASE | Lines | What it does | What ties it to the app at BASE |
|---|---|---|---|
| `apple_events.rs` | 613 | open-document, reopen, get-URL and quit Apple Events; the Finder services; delivers `Request` values to the app | three `thread_local!` statics (`QUIT`, `STATE`, `SINK`) in two blocks; private items the app reaches by `crate::` paths |
| `dock.rs` | 487 | the Dock icon click (`reopen_action`) and the Dock menu, added to winit's application delegate at run time | two statics (`WINDOWS`, `TARGET`) in one block |
| `macos.rs` | 589 | beep, alerts, the paste sheet, the Dock badge, process name / path / cwd, host name, uid | `open_link` takes the app's `LinkTarget` type; `render_ipc_dialog` calls `crate::instance::sample_command_prompt()` |
| `secure_input.rs` | 409 | Secure Keyboard Entry (FR-IN-7, SEC-9) | its two log calls read `crate::hotkey::secure_input_enabled()`; its own query `system_enabled` exists only under `#[cfg(test)]` |

Facts used by Part A:

- The app has 19 `thread_local!` blocks at BASE (gate G6); three of them are the blocks of
  `apple_events.rs` (2) and `dock.rs` (1). The other 16 are one each in `hotkey_panel.rs`,
  `menu_glue.rs`, `responder.rs`, `settings/build.rs`, `settings/mod.rs`, `settings/selftest.rs`,
  `wanderer.rs`, `win/fall_e2e.rs`, `win/ime.rs`, `win/key_e2e.rs`, `win/lamp_e2e.rs`,
  `win/latency_e2e.rs`, `win/mark.rs`, `win/shell_e2e.rs`, `win/sidebar_e2e.rs`,
  `win/wanderer.rs`. They stay where they are in this slice (D-R8-5).
- The log line the app writes prints the event's **target**, not its module path or file
  (`crates/inkterm-app/src/logging.rs:160-175`), and the filter accepts the targets `inkterm`,
  `inkterm::...` and `inkterm_...`. The default target of a `tracing` call is the module path of
  the call, so a call moved to another crate would print `inkterm_macos::dock` where BASE prints
  `inkterm::dock`. The four modules hold 17 `tracing` calls at BASE (gate G7).
- `hotkey.rs` declares `IsSecureEventInputEnabled` in its own `unsafe extern "C"` block and
  wraps it as `secure_input_enabled()`, used by `hotkey.rs`, `app.rs` and the two log calls of
  `secure_input.rs`; `secure_input.rs` declares the same Carbon function a second time, under
  `#[cfg(test)]`, and wraps it as `system_enabled()` (same body: the call compared with 0).
- `a11y.rs` (3 tokens) cannot move in this slice: it implements the app's trait
  `crate::fall::MotionPolicy` for its type `SystemMotion` (a crate that does not own the trait
  or the type's user cannot hold that impl without a new seam), and a test of `fall.rs` reads
  `a11y.rs` by `include_str!` (D-R8-20).

### 1.3 Who checks the moved code today (verified)

- 28 unit tests live in the four modules plus the new `registry` (after Part A): 7
  `apple_events`, 9 `dock`, 4 `macos`, 5 `secure_input` (one of them,
  `secure_input::tests::system_switch_round_trip`, is `#[ignore]`: it flips the real system
  switch and no stage runs it), 3 `registry` (new).
- `audit_b_tests.rs` reads `macos.rs` by `include_str!("macos.rs")` in two places (gate G11).
- `t_sec_app.rs` tests `OPEN_PROGRAM` and `open_link_args` (6 tests).
- **No ci stage drives the real AppKit entry points of the four modules** (the Dock menu, the
  delegate methods added at run time, an Apple Event from Launch Services, the quit event, the
  Finder services, the alerts, the paste sheet, the Secure Keyboard Entry toggle).
  `tests/it/reopen_e2e.rs` (stage `e2e-reopen`) covers only the app side of a reopen request;
  `ui_selftest_e2e` (which opens the paste sheet) is an ignored test that no stage runs. This
  is why Part B is a byte-identical move checked by hash, and why section 21 O-11 proposes a
  by-hand check for the owner.

### 1.4 `arch_rules` already knows the crate (verified)

`crates/inkterm-app/src/arch_rules.rs` (1116 lines): `inkterm-macos` is in `KNOWN` (`:201`);
rule R-F3 (`:370-388`) says what the crate may reach: among the Inkterm crates only
`inkterm-types` and `inkterm-config`; no GPU crate (`wgpu*`, `naga`, `metal`); never
`inkterm-term` or `inkterm-render`. Rule R-7 (no direct `objc2` / AppKit dependency in a
library crate) does not list `inkterm-macos`: the crate is the place for those dependencies.
While the crate is absent the test prints, once per target triple,
`rule R-F3 inactive: inkterm-macos absent` (spike, on the tree at commit A, which adds no crate: 2 such lines). The rule becomes
active by itself when the crate appears; **no line of `arch_rules.rs` changes** (section 9).

### 1.5 Counts at BASE (sourced: step 7 record R7-REC-1, `target/r7-b-artifacts/`)

BASE is `8be5c95`. `git diff --name-only 7c1383d 8be5c95` prints only
`docs/specs/refactor-step7.md` (verified), so the artifacts of step 7's final block, taken on
`7c1383d`, describe BASE's code.

| Item | Value | Source |
|---|---|---|
| listings (tests/ignored) | default 1848/50, e2e 743/57, soak 643/3 | `wc -l` of `target/r7-b-artifacts/list-*.txt`, `ign-*.txt` (verified) |
| `ci fast` | `stage test-unit PASS ... passed=1163 failed=0 ignored=4 runner=nextest` | `target/r7-b-artifacts/ci-fast-last.txt` (verified) |
| heavy block header | `ci full FAIL run=20261208T073936Z-4593 sha=7c1383d dirty=1 t=410s pass=21 fail=1 skip=1 subset=1` | `target/r7-b-artifacts/ci-full-last.txt` line 1 (verified) |
| stages | 23 (the non-bench stages); all `PASS` except `e2e-sound FAIL` (passed on its second rerun, `e2e-sound-rerun2.txt`: `e2e-sound PASS`, record R7-H1) and `e2e-hotkey SKIP` (`reason=visible`) | same files (verified) |
| `test` | `passed=1803 failed=0 ignored=50` | same file (verified) |
| `esc` | `passed=267 failed=257 notrun=43` | same file |
| `wanderer-hook-guard` | `passed=14` | same file |
| `e2e-fall` / `-lamp` / `-wanderer` / `-mark` / `-sidebar` / `-reopen` / `-wake` / `-si` / `-settings` / `-audit` | `passed=` 1 / 3 / 1 / 1 / 4 / 1 / 2 / 4 / 1 / 24 | same file |
| `e2e-wake` log | `key e2e: focused_marks=2 other_marks=0`; `window=busy wakes=103`; `window=idle wakes=0` | `target/r7-b-artifacts/e2e-wake.log` (verified) |
| session-server tests | 5 `test result` lines | `target/r7-b-artifacts/ss-tests.txt` (verified) |
| `arch_rules` | 21 tests | spike, on the copy of BASE |
| release binary | 8 distinct `INKTERM_*` names; the release build prints no warning | spike |

### 1.6 How the ci driver runs a chosen set of stages (verified in step 7, 1.6; used once there)

- `just ci full <stage> ...` runs only the named stages of the profile, in the profile's order;
  the summary header then ends with `subset=1`. Step 7's heavy block ran exactly the 23-name
  form this spec uses (header in 1.5).
- The 23 non-bench stages of the profile `full`, in its order: `ci-meta ci-selftest fmt-check
  clippy test esc deny single-pane-guard net-guard fuzz-check wanderer-hook-guard e2e-fall
  e2e-lamp e2e-wanderer e2e-mark e2e-sidebar e2e-reopen e2e-wake e2e-si e2e-settings e2e-sound
  e2e-audit e2e-hotkey` (verified: the 23 stage names of `target/r7-b-artifacts/ci-full-last.txt`).
- `CI_SKIP` exists but `docs/specs/ci.md` forbids agents to add it. It is not used (D-R8-26).

### 1.7 The load rule, quoted (D-R0-26a, `docs/specs/refactor-step0.md` 2.1)

The Mac is always loaded. No step waits for a quiet machine. Every run records `load1` and the
core count; an A/B comparison runs both sides in one session, interleaved, and is judged on
medians; absolute-number gates (the bench stages) are recorded as NOT VERIFIED and never block;
every long run is wrapped in `caffeinate -dimsu`; no bench run is started in the evening for the
night or left running with the screen locked.

---

## 2. Goal

After this step the workspace has a crate `inkterm-macos` that the architecture rule R-F3
checks. It holds the Launch Services, Dock, secure-input and small AppKit glue of the app with
their 55 `unsafe` tokens, and the one main-thread registry through which their AppKit
callbacks reach Rust state. The app crate has 57 `unsafe` tokens fewer (261 -> 204) and three
`thread_local!` blocks fewer (19 -> 16). What the user sees and what the app does is identical
to BASE in every case: no menu, Dock entry, dialog, key, setting, file or log line changes.

## 3. Scope and non-goals

In scope: the 13 files of list A, the 36 paths of list B, this spec.

Non-goals (each is a stop if a step seems to need it):

- No other module moves: `a11y.rs`, `tab_editor.rs`, `responder.rs`, `hotkey_panel.rs`,
  `hotkey.rs`, `menu.rs`, `menu_glue.rs`, the `settings/` views and `win/` stay in the app
  (slices 8b-8e, D-R8-1).
- The other 16 `thread_local!` blocks of the app are not folded into the registry (D-R8-5).
- The two known bugs are **not fixed** (D-R8-44; O-7, O-8): the double click on a tab label
  that zooms the window, and Window > Rename Tab doing nothing.
- No e2e hook, environment variable, cargo feature or `cfg` is added, removed or renamed
  (D-R8-45). Every file under `crates/inkterm-app/tests` is byte-identical to BASE.
- `arch_rules.rs` is not edited (section 9).
- No `inkterm-types`; `inkterm-macos` depends on no Inkterm crate.
- No third-party dependency is added to the workspace; the app's own dependency lines and
  feature lists do not change (D-R8-13, D-R8-14).
- No `#![deny(unsafe_code)]` on the app yet (it still holds 204 tokens).
- No file under `scripts/`, no `justfile` change, no new ci stage.
- `docs/specs/target-architecture.md`, `docs/STACK.md`, `docs/SECURITY-AUDIT.md`,
  `docs/DEVIATIONS.md` and the vault page are not edited (O-9).
- No bench stage, no bench A/B and no other measurement (section 10).
- No push; no installed app is built, replaced, started or signalled.

---

## 4. Part A: the four modules made free of the app, and the registry (no behaviour change)

Part A runs on BASE. **Its normative text is the patch `target/r8-base-keep/r8-part-a.patch`**
(890 lines; the 13 files of list A; 262 lines in, 150 out; sha256 in P-3). The developer
applies it with this block and types nothing by hand:

```bash
git apply --check target/r8-base-keep/r8-part-a.patch; echo "rc=$?"         # rc=0
git apply target/r8-base-keep/r8-part-a.patch; echo "rc=$?"                 # rc=0
shasum -a 256 -c target/r8-base-keep/r8-part-a.sha256 | grep -vc ': OK$'    # 0 (each of the 13 files is byte for byte the spike's)
cargo fmt --all -- --check; echo "rc=$?"                                    # rc=0 (the patch is formatted)
```

(Verified: `git apply --check` of this patch on the repository at `8be5c95` printed `rc=0`; it
is a read-only check.) 4.1 to 4.7 describe the patch for the reviewer. Where a subsection and
the patch differ, that is a gap: stop and report (19.3); the developer edits neither.

### 4.1 The one main-thread registry (D-R8-4, D-R8-5)

New module `crates/inkterm-app/src/registry.rs` (102 lines; `mod registry;` in `lib.rs`):

```rust
pub(crate) struct Registry {
    pub(crate) quit: RefCell<Option<Rc<apple_events::QuitHook>>>,
    pub(crate) launch: RefCell<Option<apple_events::State>>,
    pub(crate) sink: RefCell<Option<apple_events::Sink>>,
    pub(crate) dock_windows: RefCell<Vec<dock::DockWindow>>,
    pub(crate) dock_target: RefCell<Option<Retained<dock::Target>>>,
}
thread_local! { static REGISTRY: Registry = const { Registry { /* every slot empty */ } }; }
pub(crate) fn with<R>(f: impl FnOnce(&Registry) -> R) -> R { REGISTRY.with(f) }
```

| BASE static | Module | Slot |
|---|---|---|
| `QUIT` | `apple_events.rs` | `quit` |
| `STATE` | `apple_events.rs` | `launch` |
| `SINK` | `apple_events.rs` | `sink` |
| `WINDOWS` | `dock.rs` | `dock_windows` |
| `TARGET` | `dock.rs` | `dock_target` |

Each slot keeps its own `RefCell` with the type and the initial value its static had; every
`X.with(|c| ...)` of the two modules becomes `registry::with(|r| ... r.slot ...)` with the same
borrow (`borrow`, `borrow_mut`, `replace`, `take`) at the same place; in the three plain
assignments the new value is built just before the borrow instead of inside it, which cannot
conflict. Like the statics it
replaces, the registry is one value per thread: the main thread's holds the state, another
thread's is empty. `apple_events::State` and `apple_events::Sink`, and `dock::Target`, become
`pub(crate)` so that the registry can name them. The two `thread_local!` blocks of
`apple_events.rs` and the one of `dock.rs` are gone (gate G6: 19 -> 17 blocks in the app, the
registry's being the new one).

Three new unit tests, `registry::tests::a_fresh_thread_has_an_empty_registry`,
`slots_are_borrowed_independently` and `the_registry_is_per_thread`; they start a plain thread
and no AppKit object.

### 4.2 Log targets are named (D-R8-6)

Every `tracing` call of `apple_events.rs` (7), `dock.rs` (4) and `secure_input.rs` (5) gets
`target: "inkterm::apple_events"`, `"inkterm::dock"` or `"inkterm::secure_input"`: the target
the call has at BASE by default (1.2). The 17th call, the warning of `open_link`, moves with
that function to `links.rs` and names `target: "inkterm::macos"`, its BASE target. After Part A
`macos.rs` holds no `tracing` call (gate G7: `16 16`). Message texts and fields do not change.

### 4.3 One Carbon query for "secure input is on" (D-R8-7)

`hotkey.rs` loses its `unsafe extern "C"` block for `IsSecureEventInputEnabled` and its
function `secure_input_enabled()` (13 lines out); its caller in `hotkey.rs` and the one in
`app.rs` call `crate::secure_input::system_enabled()`, and the two log calls of
`secure_input.rs` call `system_enabled()`. In `secure_input.rs` the declaration of
`IsSecureEventInputEnabled` and `system_enabled()` lose their `#[cfg(test)]` and the function
becomes `pub`. Same Carbon function, same comparison with 0. `hotkey.rs` goes from 7 `unsafe` tokens to 5; this is the
only change of the `unsafe` count in Part A (AC-4).

### 4.4 The link opener stays in the app (D-R8-8)

New module `crates/inkterm-app/src/links.rs` (30 lines; `mod links;` in `lib.rs`) holds
`OPEN_PROGRAM`, `open_link_args` and `open_link`, moved whole from `macos.rs`: they take the
app's `LinkTarget`, start `/usr/bin/open` and make no AppKit call. `act/app.rs`,
`win/input.rs` and `t_sec_app.rs` name `links::` instead of `macos::` (`t_sec_app.rs`: 6 lines; its 6 tests keep
their names and assertions).

### 4.5 The dialog-render helper takes its texts (D-R8-9)

`macos::render_ipc_dialog(path)` becomes `render_ipc_dialog(path, message, info)`; the one
caller, the `--render-ipc-dialog` branch of `lib.rs`, passes
`instance::sample_command_prompt()`, which the function called itself at BASE. `macos.rs` no
longer names `crate::instance`.

### 4.6 Visibility and lint attributes (D-R8-10)

The items the app will import across the crate border become `pub` in place (in a private
module of the app that changes nothing): in `apple_events.rs` `folder_requests`; in `dock.rs`
`ReopenAction`, `WinInfo` and `DockWindow` with their fields, `reopen_action`, `signature`,
`set_windows`, `install`; in `macos.rs` `paste_sheet`. `clippy::pedantic` asks `pub` functions
for `#[must_use]`: `dock::reopen_action`, `macos::paste_sheet` and
`macos::release_free_memory` get it, and `dock::set_windows` gets
`#[allow(clippy::must_use_candidate, reason = "the app refreshes the list and has no use for the answer")]`.
All of this is done in Part A so that Part B moves the files without changing a byte.

### 4.7 Numstat of Part A (spike; `git diff --numstat` of BASE against the tree at commit A)

```
1	2	crates/inkterm-app/src/act/app.rs
1	1	crates/inkterm-app/src/app.rs
45	43	crates/inkterm-app/src/apple_events.rs
36	35	crates/inkterm-app/src/dock.rs
1	13	crates/inkterm-app/src/hotkey.rs
12	7	crates/inkterm-app/src/lib.rs
30	0	crates/inkterm-app/src/links.rs
7	34	crates/inkterm-app/src/macos.rs
102	0	crates/inkterm-app/src/registry.rs
17	7	crates/inkterm-app/src/secure_input.rs
6	6	crates/inkterm-app/src/t_sec_app.rs
1	1	crates/inkterm-app/src/win/input.rs
3	1	docs/MAP.md
```

13 files, 262 lines in, 150 out. `docs/MAP.md`: the `macos.rs` line loses the link opener and
two lines are added (`links.rs`, `registry.rs`). Spike result for the tree at commit A:
`cargo fmt --all -- --check` rc=0; the three `clippy` commands of `just clippy` rc=0;
`cargo check -p inkterm-app --all-targets` in the default, `e2e-hooks` and `soak` builds rc=0
with no warning; the release build rc=0 with no warning; the app's library tests in the default
build: 638 passed, 0 failed, 3 ignored (641 names).

---

## 5. Part B: the crate and the move

Part B runs on the tree at commit A. **Its normative text is the patch
`target/r8-base-keep/r8-part-b.patch`** (666 lines, with rename headers; the 36 paths of list B;
134 lines in, 49 out with rename detection; sha256 in P-3). The developer applies it with this
block and types nothing by hand:

```bash
git apply --check target/r8-base-keep/r8-part-b.patch; echo "rc=$?"         # rc=0
git apply target/r8-base-keep/r8-part-b.patch; echo "rc=$?"                 # rc=0
shasum -a 256 -c target/r8-base-keep/r8-part-b.sha256 | grep -vc ': OK$'    # 0 (each of the 31 files that exist after the move is byte for byte the spike's)
for m in apple_events dock macos registry secure_input; do test ! -e crates/inkterm-app/src/$m.rs && echo gone; done   # gone, 5 times
cargo fmt --all -- --check; echo "rc=$?"                                    # rc=0 (the patch is formatted)
```

5.1 to 5.5 describe the patch for the reviewer. Where a subsection and the patch differ, that
is a gap: stop and report (19.3). Spike: the round trip "clean copy of BASE, apply A, manifest,
apply B, manifest" gives the spike's final tree byte for byte (`diff -r` empty). `git apply
--check` of Part B was run on copies of the tree at commit A only, not in the repository (U-11).

### 5.1 The crate (D-R8-2, D-R8-12, D-R8-13)

`crates/inkterm-macos/Cargo.toml` (29 lines): package fields from the workspace like every
other crate; `[lib] doctest = false`; `[lints] workspace = true`; dependencies, all at the
workspace's versions: `objc2`, `objc2-app-kit` (24 features), `objc2-foundation` (6 features),
`block2`, `libc`, `tracing`; dev-dependency `tempfile`; no feature; **no Inkterm dependency**.

- `objc2-app-kit` features: `NSApplication`, `NSResponder`, `NSMenu`, `NSMenuItem`,
  `NSPasteboard`, `NSPasteboardItem`, `NSAlert`, `NSButton`, `NSControl`, `NSView`, `NSWindow`,
  `NSCursor`, `NSFont`, `NSParagraphStyle`, `NSScrollView`, `NSTextView`, `NSText`,
  `NSTextField`, `NSTextContainer`, `NSBitmapImageRep`, `NSImageRep`, `NSGraphics`, `NSCell`,
  `objc2-core-foundation`.
- `objc2-foundation` features: `NSOperation`, `block2`, `NSUserDefaults`,
  `NSAppleEventDescriptor`, `NSAppleEventManager`, `NSEnumerator`.

Every one of these features is already enabled in the app's build at BASE, so the binary's
feature sets do not change (gate `FT`, AC-7).

`crates/inkterm-macos/src/lib.rs` (21 lines): crate doc and
`pub mod apple_events; pub mod dock; pub mod macos; mod registry; pub mod secure_input;`. The
registry is a private module: the app cannot reach a slot. The crate has no
`unsafe_code` attribute: it is the place for `unsafe`.

Workspace wiring: root `Cargo.toml` gets the member `"crates/inkterm-macos"` and the workspace
dependency `inkterm-macos = { path = "crates/inkterm-macos" }` (2 lines); `Cargo.lock` gets the
package entry and one line in the app's dependency list (14 lines, no other line changes);
`crates/inkterm-app/Cargo.toml` gets `inkterm-macos.workspace = true` with a comment (2 lines).
No other line of the app's manifest changes: the app keeps its own `objc2*` dependencies for
the AppKit code it still holds.

The crate's normal dependency tree (spike, `cargo tree -p inkterm-macos --edges normal`)
contains no `wgpu*`, `naga`, `metal`, `winit`, `muda` and no Inkterm crate (AC-7 prints `0`).

### 5.2 The five moves (D-R8-11)

| From (`crates/inkterm-app/src/`) | To (`crates/inkterm-macos/src/`) | Lines | sha256, first 12 hex digits (same before and after) |
|---|---|---|---|
| `apple_events.rs` | `apple_events.rs` | 615 | `b2386efb6484` |
| `dock.rs` | `dock.rs` | 488 | `3a9d5acd7559` |
| `macos.rs` | `macos.rs` | 562 | `9a07d7297703` |
| `registry.rs` | `registry.rs` | 102 | `78eddd57f1d2` |
| `secure_input.rs` | `secure_input.rs` | 419 | `aecde3bd28fd` |

**No byte of the five files changes** (rename similarity 100%; AC-7 checks the hashes against
the text at commit A). `pub(crate)` items stay `pub(crate)`: in the new crate that keeps them
private to it, which is what the registry and its slot types need. The 28 unit tests of the
five modules move with them.

### 5.3 The app's callers

Only `use` lines and paths change (numstat in 5.5):

| At commit A | At commit B |
|---|---|
| `crate::macos` | `inkterm_macos::macos` |
| `crate::dock` | `inkterm_macos::dock` |
| `crate::apple_events` | `inkterm_macos::apple_events` |
| `crate::secure_input` | `inkterm_macos::secure_input` |

`lib.rs` loses the five `mod` lines and gets `use inkterm_macos::{apple_events, dock};`; its
`--render-ipc-dialog` branch names `inkterm_macos::macos::render_ipc_dialog` by its full path
(a `use` of `macos` there would be unused in a release build, where the branch is compiled
out; AC-9 gates release warnings). `ipc.rs` and `sidebar_pty.rs` each get one statement
reflowed by the formatter (6/4 and 2/1 lines). `audit_b_tests.rs` reads the moved file as
`include_str!("../../inkterm-macos/src/macos.rs")` in its two places (D-R8-16; gate G11).
The app does not name `inkterm_macos::registry` (it is private).

### 5.4 Living docs (D-R8-21)

- `ARCHITECTURE.md` (22 lines in, 9 out): a codemap entry `### inkterm-macos`; the app
  paragraph, the GUI-crate rule, the `objc2` rule and the layering sentence name the crate.
- `docs/MAP.md` (9 lines in, 4 out): a section `### inkterm-macos` with one line per file of the
  crate; the four lines of the moved app files are removed.

### 5.5 Numstat of Part B (spike; `git diff -M --numstat` of commit A against the tree at commit B)

```
22	9	ARCHITECTURE.md
14	0	Cargo.lock
2	0	Cargo.toml
2	0	crates/inkterm-app/Cargo.toml
1	1	crates/inkterm-app/src/act/edit.rs
8	8	crates/inkterm-app/src/app.rs
2	2	crates/inkterm-app/src/audit_b_tests.rs
1	1	crates/inkterm-app/src/close.rs
1	1	crates/inkterm-app/src/hotkey.rs
1	1	crates/inkterm-app/src/instance.rs
6	4	crates/inkterm-app/src/ipc.rs
2	6	crates/inkterm-app/src/lib.rs
1	1	crates/inkterm-app/src/menu_glue.rs
1	1	crates/inkterm-app/src/session_glue.rs
1	1	crates/inkterm-app/src/settings/selftest.rs
2	1	crates/inkterm-app/src/sidebar_pty.rs
2	2	crates/inkterm-app/src/ui_selftest.rs
1	1	crates/inkterm-app/src/win/input.rs
1	1	crates/inkterm-app/src/win/mod.rs
1	1	crates/inkterm-app/src/win/panes.rs
1	1	crates/inkterm-app/src/win/sidebar.rs
1	1	crates/inkterm-app/src/win/sidebar_glue.rs
1	1	crates/inkterm-app/src/win/tabbar.rs
29	0	crates/inkterm-macos/Cargo.toml
0	0	crates/{inkterm-app => inkterm-macos}/src/apple_events.rs
0	0	crates/{inkterm-app => inkterm-macos}/src/dock.rs
21	0	crates/inkterm-macos/src/lib.rs
0	0	crates/{inkterm-app => inkterm-macos}/src/macos.rs
0	0	crates/{inkterm-app => inkterm-macos}/src/registry.rs
0	0	crates/{inkterm-app => inkterm-macos}/src/secure_input.rs
9	4	docs/MAP.md
```

31 lines with rename detection (134 in, 49 out). Without it (`--no-renames`, the form every
staging check of this spec uses, because rename detection hides the five deleted paths) the same
change is 36 paths, 2320 in, 2235 out.

Spike result for the tree at commit B: `cargo fmt --all -- --check` rc=0; the three `clippy`
commands of `just clippy` rc=0; `cargo check -p inkterm-app --all-targets` in the default,
`e2e-hooks` and `soak` builds and `cargo check -p inkterm-macos --all-targets` rc=0 with no
warning; `cargo test -p inkterm-macos`: `running 28 tests`, 27 passed, 1 ignored; the app's
library tests: 611 passed, 0 failed, 2 ignored (613 names); `arch_rules` 21 passed with no
`R-F3 inactive` note; `scripts/ci/meta.sh` rc=0; `cargo deny --offline check licenses bans
sources` ok; `just net-guard` and `just single-pane-guard` ok; the release build rc=0 with no
warning and the same 8 `INKTERM_*` names as BASE's.

---

## 6. Behaviour rules (normative)

- **R-1** Every Apple Event, Finder service, Dock click, Dock menu entry, alert, paste sheet,
  Dock badge and Secure Keyboard Entry action does what it did at BASE: the code that handles
  it is the BASE code, changed only as 4.1 to 4.6 say and then moved without a byte changed.
- **R-2** The state AppKit callbacks reach is held per thread exactly as at BASE: one
  `RefCell` per former static, same type, same initial value, same borrow at the same place;
  in the three plain assignments the new value is built just before the borrow instead of
  inside it, which cannot conflict.
- **R-3** Every log line of the moved code has the same target, level, text and fields as at
  BASE (`inkterm::apple_events`, `inkterm::dock`, `inkterm::secure_input`, `inkterm::macos`).
- **R-4** `secure_event_input` in the hotkey start-up log and the secure-input check of
  `app.rs` read the same Carbon function as at BASE.
- **R-5** A checked link is opened by the same program with the same arguments
  (`t_sec_app.rs`, 6 tests unchanged in assertion).
- **R-6** No environment variable, hook, feature, setting, file or path is added or removed;
  the release binary carries the same 8 `INKTERM_*` names (AC-9).
- **R-7** The number of `unsafe` tokens in the workspace does not grow: 295 at BASE, 293 at
  commit A and at commit B; at commit B the per-file counts equal commit A's after the path
  change of the four moved files (AC-7).
- **R-8** `inkterm-macos` depends on no Inkterm crate, no GPU crate, no `winit` and no `muda`
  (R-F3 and AC-7).

---

## 7. Tests

### 7.1 New at commit A (4.1)

Against BASE the app's library has three names more and none less:

```
> inkterm-app registry::tests::a_fresh_thread_has_an_empty_registry
> inkterm-app registry::tests::slots_are_borrowed_independently
> inkterm-app registry::tests::the_registry_is_per_thread
```

No recording (characterization file) is added (D-R8-19): what moves is AppKit callback code
with no pure function whose output could be recorded without a window server; its existing
unit tests move with it unchanged, and Part B is checked byte for byte.

### 7.2 Changed at commit B

No test is added, removed or edited. 28 tests change their package and keep their module path:
`inkterm-app apple_events::` (7), `dock::` (9), `macos::` (4), `registry::` (3),
`secure_input::` (5) become `inkterm-macos apple_events::` and so on. One of them is the
ignored `secure_input::tests::system_switch_round_trip`: in the `default` listing it changes
its package in the ignored list too; in the app-only listings (`e2e`, `soak`) it leaves.

### 7.3 The real path (existing suites; no file under `crates/inkterm-app/tests` changes)

The heavy block (AC-10, AC-11) runs the real binary with real OS input: every `e2e-*` stage
starts the app, so the registrations of `apple_events::install` / `dock::install` and the
process and host-name calls of `macos` run on every one of them; `e2e-reopen` checks the
app side of a reopen request. The AppKit entry points of 1.3 that no stage drives stay
unverified (U-6; O-11).

### 7.4 Expected listing counts (D-R8-39; computed: BASE's sourced numbers plus the measured name differences of 7.1 and 7.2)

| Listing (`target/r2-list.sh`) | BASE | Commit A | Commit B |
|---|---|---|---|
| default (`--workspace`) | 1848/50 | 1851/50 | 1851/50 |
| e2e (`-p inkterm-app --features e2e-hooks`) | 743/57 | 746/57 | 718/56 |
| soak (`-p inkterm-app --features soak`) | 643/3 | 646/3 | 618/2 |

`just ci fast` `test-unit` (`--workspace --lib`): 1163 at BASE, 1166 at commit A, 1166 at commit
B, `ignored=4` at each. `just ci full` stage `test`: 1803 at BASE, 1806 at commit B,
`ignored=50`. `arch_rules`: 21 at every commit.

---

## 8. Untouched paths and the session-server code (D-R8-28)

Step 8a does not come near the session-server code or any existing crate other than the app.
The proof is mechanical:

1. **Empty diff** over every path of the "not touched" list of section 0. `U` is the list (102
   paths; spike: every path exists at BASE, and W-1, W-2 and H-1 print `0` at BASE and on the
   tree at commit B); the array form works in `bash` and in `zsh`:
   ```bash
   BASE=8be5c95
   U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-input crates/inkterm-audio crates/inkterm-config crates/inkterm-core crates/inkterm-app/tests crates/inkterm-app/proptest-regressions crates/inkterm-app/src/a11y.rs crates/inkterm-app/src/act/mod.rs crates/inkterm-app/src/act/scroll.rs crates/inkterm-app/src/act/shell.rs crates/inkterm-app/src/act/view.rs crates/inkterm-app/src/act/workspace.rs crates/inkterm-app/src/arch_rules.rs crates/inkterm-app/src/carry.rs crates/inkterm-app/src/cli.rs crates/inkterm-app/src/config_bridge.rs crates/inkterm-app/src/config_bridge crates/inkterm-app/src/convert.rs crates/inkterm-app/src/export.rs crates/inkterm-app/src/fall.rs crates/inkterm-app/src/hotkey_panel.rs crates/inkterm-app/src/image_e2e.rs crates/inkterm-app/src/keys.rs crates/inkterm-app/src/lamp_pty.rs crates/inkterm-app/src/layout crates/inkterm-app/src/logging.rs crates/inkterm-app/src/main.rs crates/inkterm-app/src/mark.rs crates/inkterm-app/src/mark_pty.rs crates/inkterm-app/src/menu.rs crates/inkterm-app/src/notify.rs crates/inkterm-app/src/pane.rs crates/inkterm-app/src/paste.rs crates/inkterm-app/src/print.rs crates/inkterm-app/src/responder.rs crates/inkterm-app/src/search.rs crates/inkterm-app/src/select.rs crates/inkterm-app/src/settings/build.rs crates/inkterm-app/src/settings/burst.rs crates/inkterm-app/src/settings/classes.rs crates/inkterm-app/src/settings/logic.rs crates/inkterm-app/src/settings/mod.rs crates/inkterm-app/src/settings/selftest crates/inkterm-app/src/settings/widgets.rs crates/inkterm-app/src/settings/writer.rs crates/inkterm-app/src/shell_inject_pty.rs crates/inkterm-app/src/shortcuts.rs crates/inkterm-app/src/sidebar_record_tests.rs crates/inkterm-app/src/soak.rs crates/inkterm-app/src/sound.rs crates/inkterm-app/src/tab_editor.rs crates/inkterm-app/src/wanderer.rs crates/inkterm-app/src/win/banner.rs crates/inkterm-app/src/win/config.rs crates/inkterm-app/src/win/events.rs crates/inkterm-app/src/win/fall.rs crates/inkterm-app/src/win/fall_e2e.rs crates/inkterm-app/src/win/frame.rs crates/inkterm-app/src/win/ime.rs crates/inkterm-app/src/win/key_e2e.rs crates/inkterm-app/src/win/lamp_e2e.rs crates/inkterm-app/src/win/latency.rs crates/inkterm-app/src/win/latency_e2e.rs crates/inkterm-app/src/win/mark.rs crates/inkterm-app/src/win/quickbar.rs crates/inkterm-app/src/win/shell_e2e.rs crates/inkterm-app/src/win/sidebar_e2e.rs crates/inkterm-app/src/win/sidebar_focus.rs crates/inkterm-app/src/win/sidebar_input.rs crates/inkterm-app/src/win/sidebar_menu.rs crates/inkterm-app/src/win/sidebar_rename.rs crates/inkterm-app/src/win/wake_e2e.rs crates/inkterm-app/src/win/wanderer.rs fuzz clippy.toml rustfmt.toml deny.toml justfile scripts tests shaders assets packaging docs/specs/session-server.md docs/specs/target-architecture.md docs/specs/sidebar.md docs/specs/ci.md docs/specs/refactor-step7.md docs/audit docs/PERF.md docs/STACK.md docs/SECURITY-AUDIT.md docs/DEVIATIONS.md SPEC.md README.md .github .config/nextest.toml)
   git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '                         # W-1: 0 (working tree against BASE)
   git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '     # W-2: 0 (no new file there)
   git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '         # H-1: 0 (committed; run after each commit)
   ```
   W-1 and W-2 run before each commit (AC-4, AC-7, before commit C or the amend, AC-12, AC-13);
   H-1 runs after each commit (13.1 to 13.4). `.gitignore` is in H-1 only: its ` M` at BASE
   (pre-existing, never staged) makes the working-tree form non-empty by design. `Cargo.toml`,
   `Cargo.lock`, `crates/inkterm-app/Cargo.toml` and `ARCHITECTURE.md` are **not** in `U`: Part B
   edits them, and AC-7 pins exactly how.
2. **The session-server tests still run and pass with the same counts as BASE** (the BASE lines
   are the `ss-tests.txt` of AC-0): the function `SS` of section 12.
3. **The heavy block** (AC-10): the `test` stage covers every crate's tests again.
4. **`arch_rules`** (section 9).

## 9. `arch_rules` impact

No edit. The crate `inkterm-macos` is already in the rule file (1.4); adding the crate turns
rule R-F3 on for it. Gates:

```bash
cargo test -p inkterm-app --lib --locked --offline arch_rules:: 2>&1 | grep -E '^running|^test result' | sed -E 's/; [0-9]+ measured.*//'
cargo test -p inkterm-app --lib --locked --offline arch_rules::dependency_rules_hold -- --nocapture 2>&1 | grep -c 'rule R-F3 inactive: inkterm-macos absent'
```

The first prints `running 21 tests` and `test result: ok. 21 passed; 0 failed; 0 ignored` at
BASE, commit A and commit B (spike: at commit A and at commit B). The second prints `2` at BASE
and at commit A (the rule is inactive on both target triples; spike: `2` at commit A) and `0`
at commit B (spike; the only `inactive` notes left are the 2 of R-F1, `inkterm-types absent`).
A rule that fails is a stop: the developer edits neither a rule nor the crate.

---

## 10. Measurement (none; D-R8-29)

Step 8a runs no bench stage, no bench A/B and no other measurement. Part A replaces five
thread-local accesses by accesses to fields of one thread-local value, on paths that run when
an Apple Event arrives or the Dock menu opens; Part B moves code between crates of one binary.
Neither is on a per-frame path. That the step costs nothing at run time is not measured
(U-10). By the owner's ruling bench stages run only in migration step 9 (D-R8-25), so no bench
number is taken or recorded in this step.

---

## 11. Order of steps

Preconditions (any that fails: stop and report):

- **P-1** `git rev-parse --short HEAD` prints `8be5c95` and `git log -1 --format=%s` prints
  `docs: step 7 records`. That commit is **BASE**.
- **P-2** `git status --short` prints exactly these 4 lines:
  ```
   M .gitignore
  ?? docs/specs/refactor-handoff.md
  ?? docs/specs/refactor-step1-progress.md
  ?? docs/specs/refactor-step8.md
  ```
- **P-3** `git worktree list | wc -l | tr -d ' '` prints `1`; `cargo nextest --version | head -1`
  prints `cargo-nextest 0.9.152`; `test -x target/r2-list.sh && echo ok` prints `ok`;
  `for f in ci-fast-last.txt ci-full-last.txt loadavg-ci-full.txt e2e-sound-rerun2.txt ss-tests.txt e2e-wake.log list-default.txt list-e2e.txt list-soak.txt ign-default.txt ign-e2e.txt ign-soak.txt; do test -f target/r7-b-artifacts/$f || echo "missing $f"; done; echo done`
  prints only `done` (the sourced BASE reference of AC-0, D-R8-22);
  `test ! -e crates/inkterm-macos && test ! -e crates/inkterm-app/src/registry.rs && test ! -e crates/inkterm-app/src/links.rs && echo ok`
  prints `ok`. The two patches and their manifests are the spike's:
  `shasum -a 256 target/r8-base-keep/r8-part-a.patch target/r8-base-keep/r8-part-a.sha256 target/r8-base-keep/r8-part-b.patch target/r8-base-keep/r8-part-b.sha256`
  prints exactly these 4 lines (anything else: stop):
  ```
  f53e5bd94989dfede0942cb44197c8f0182580777303a53df66263d50e943b0a  target/r8-base-keep/r8-part-a.patch
  01ecd9d20d5d8c917681fa0768afb9667373c7ca352aab1b468dfd953218d1a5  target/r8-base-keep/r8-part-a.sha256
  9617b200cd5ffb189a0e69f1667591b4e36f34cada6342154ca4bcc39b027872  target/r8-base-keep/r8-part-b.patch
  5ab78130139eada1fadee9d985317943ecfe678a172f5857da1be180bcbc7282  target/r8-base-keep/r8-part-b.sha256
  ```
  If one of these four files is missing under `target/r8-base-keep/` (not: present with another
  hash), it is copied back from the second copy (D-R8-33) and the command above is run again:
  `mkdir -p target/r8-base-keep && cp ~/.local/share/inkterm-refactor/r8-base-keep/<file> target/r8-base-keep/<file>`.
  The 4 lines must then be exactly those above; a hash that differs, or a file missing in both
  places: stop. The developer never writes to `~/.local/share/inkterm-refactor/`.
- **P-4** both patches apply to their base: the two `git apply --check` lines of sections 4 and
  5 print `rc=0` when their turn comes (Part B's is checked on the tree at commit A).
- **P-5** `git config --get core.hooksPath; ls .git/hooks | grep -v '\.sample$'` prints nothing.
- **P-6** Commit approval (D-R8-31): the owner's rule relayed with the request is that the
  commits of the step are made locally, each by the coordinator right after the independent
  review of its staged diff says PASS, with no push and no trailer. The developer never commits:
  he runs only the staging block of 13.x, stops and hands off; the coordinator runs the commit
  block.
- **P-7** The items of section 21 are ruled and the rulings are recorded in section 14 as new
  D-R8 ids. **Holds:** D-R8-47..D-R8-52 (and D-R8-53). The build starts only after this spec's independent
  review says PASS.
- **P-8** No cargo build runs on the Mac when the work starts:
  `ps -axo comm= | grep -cE '(^|/)(cargo|rustc)$'` prints `0` (the command matches by executable
  name only, so it does not count itself). If it prints another number: stop and report (another
  agent may be building in this repository; the developer waits for the coordinator's word, he
  does not kill anything).

The coordinator line `go heavy block` means the owner is at the Mac with the display awake for
the run. The developer starts the command of AC-10 only after that line.

Execution order (D-R8-23; the owner's rule: all code first, heavy gates once): Parts A and B run
only the fast gates before their commits: `cargo fmt --all -- --check`, the builds (`cargo
check` of AC-1 / AC-5, `just clippy`, the release build of AC-0 / AC-9), the listings (AC-2 /
AC-6, compile only), the named `cargo test` filters of AC-3 and AC-8 (seconds each),
`just ci fast` (`fmt-check`, `clippy-fast`, `test-unit`) and `arch_rules` (21 tests). The `test`
stage, every `e2e-*` stage, `deny`, `wanderer-hook-guard` and the session-server run of section
8 item 2 run only in row 9, once, on the final tree. BASE gets no heavy run of its own: its
reference is the step 7 record of the same code (D-R8-22).

| # | Step | Done when |
|---|---|---|
| 1 | Live-app listing `before` (19.1) | file written |
| 2 | AC-0 (BASE capture) | as AC-0 |
| 2a | Live-app check `after-1` | `cmp` exits 0 |
| 3 | Part A: the apply block of section 4 | every line prints its value; `git status --short` prints exactly the 17 lines of block S-A below |
| 4 | Gates of Part A: AC-1, AC-2, AC-3, AC-4 | as stated |
| 4a | Live-app check `after-2` | `cmp` exits 0 |
| 5 | Hand-off of Part A; the staging block of 13.1; stop. The coordinator has the staged diff reviewed and, after review PASS, runs the commit block of 13.1 (P-6) | commit A exists; `target/r8-commit-a.txt` holds its sha |
| 6 | Part B: the apply block of section 5 | every line prints its value; `git status --short` prints exactly the 33 lines of block S-B below (34 when a D-R8 ruling was recorded in this spec after commit A: then ` M docs/specs/refactor-step8.md` is the last tracked line, after ` M docs/MAP.md`) |
| 7 | Fast gates of Part B: AC-5, AC-6, AC-7, AC-8, AC-9 (no heavy run) | as stated |
| 7a | Live-app check `after-3` | `cmp` exits 0 |
| 8 | Hand-off of Part B; the staging block of 13.2; stop. After review PASS the coordinator runs the commit block of 13.2 | commit B exists |
| 9 | Final heavy block on the committed tree, each gate once: after the line `go heavy block`, AC-10, then AC-11, then AC-12; then the final-block report to the coordinator (the outputs of AC-10, AC-11 and AC-12 named there) | every gate as stated; any failure: H-STOP below |
| 9a | Live-app check `after-4` | `cmp` exits 0 |
| 10 | Only after row 9 passed: section 17 of this spec filled (D-R8-35); the staging block of 13.4; AC-13; hand-off of the record; stop. After review PASS the coordinator runs the commit block of 13.4 | commit D exists |

**H-STOP (D-R8-34).** A heavy gate of section 11 row 9 that fails (a stop of AC-10, AC-11 or
AC-12; row 10 has not started, so section 17 is still unfilled): the developer stops, reports the
failing output and the files named in that gate, and changes nothing. The coordinator rules the
fix: its exact edits, the counts it changes, and whether it lands as **(a)** a fix-up amend of
commit B or **(b)** a new **commit C** (13.3). The developer then:

1. first moves the artifacts of the failed try and the listings of row 7 aside, with `n` = 1 for
   the first fix, 2 for the second, and so on (exactly; `target/r2-list.sh` exits 3 with
   `STOP listings exist` when a listing file is still in place):
   ```bash
   n=1; mkdir target/r8-final-try$n && for x in target/r8-b-artifacts/ci-full-last.txt target/r8-b-artifacts/loadavg-ci-full.txt target/r8-b-artifacts/e2e-sound-rerun.txt target/r8-b-artifacts/loadavg-e2e-sound-rerun.txt target/r8-b-artifacts/e2e-sound-rerun2.txt target/r8-b-artifacts/loadavg-e2e-sound-rerun2.txt target/r8-b-artifacts/e2e-wake.log target/r8-b-artifacts/ss-tests.txt target/r8-b-artifacts/list-default.txt target/r8-b-artifacts/list-e2e.txt target/r8-b-artifacts/list-soak.txt target/r8-b-artifacts/ign-default.txt target/r8-b-artifacts/ign-e2e.txt target/r8-b-artifacts/ign-soak.txt target/r8-b-artifacts/ci-fast-last.txt target/r8-unsafe-b.txt; do if [ -e "$x" ]; then mv "$x" target/r8-final-try$n/; fi; done; ls target/r8-final-try$n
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
 M crates/inkterm-app/src/act/app.rs
 M crates/inkterm-app/src/app.rs
 M crates/inkterm-app/src/apple_events.rs
 M crates/inkterm-app/src/dock.rs
 M crates/inkterm-app/src/hotkey.rs
 M crates/inkterm-app/src/lib.rs
 M crates/inkterm-app/src/macos.rs
 M crates/inkterm-app/src/secure_input.rs
 M crates/inkterm-app/src/t_sec_app.rs
 M crates/inkterm-app/src/win/input.rs
 M docs/MAP.md
?? crates/inkterm-app/src/links.rs
?? crates/inkterm-app/src/registry.rs
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
?? docs/specs/refactor-step8.md
```

Block S-B (`git status --short` after step 6):

```
 M .gitignore
 M ARCHITECTURE.md
 M Cargo.lock
 M Cargo.toml
 M crates/inkterm-app/Cargo.toml
 M crates/inkterm-app/src/act/edit.rs
 M crates/inkterm-app/src/app.rs
 D crates/inkterm-app/src/apple_events.rs
 M crates/inkterm-app/src/audit_b_tests.rs
 M crates/inkterm-app/src/close.rs
 D crates/inkterm-app/src/dock.rs
 M crates/inkterm-app/src/hotkey.rs
 M crates/inkterm-app/src/instance.rs
 M crates/inkterm-app/src/ipc.rs
 M crates/inkterm-app/src/lib.rs
 D crates/inkterm-app/src/macos.rs
 M crates/inkterm-app/src/menu_glue.rs
 D crates/inkterm-app/src/registry.rs
 D crates/inkterm-app/src/secure_input.rs
 M crates/inkterm-app/src/session_glue.rs
 M crates/inkterm-app/src/settings/selftest.rs
 M crates/inkterm-app/src/sidebar_pty.rs
 M crates/inkterm-app/src/ui_selftest.rs
 M crates/inkterm-app/src/win/input.rs
 M crates/inkterm-app/src/win/mod.rs
 M crates/inkterm-app/src/win/panes.rs
 M crates/inkterm-app/src/win/sidebar.rs
 M crates/inkterm-app/src/win/sidebar_glue.rs
 M crates/inkterm-app/src/win/tabbar.rs
 M docs/MAP.md
?? crates/inkterm-macos/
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
and are written as shown. `BASE=8be5c95`: every command that uses `$BASE` runs in the same shell
call as the assignment `BASE=8be5c95`, and every command that uses `${U[@]}` in the same shell
call as the `U=(...)` line of section 8 item 1. The sha of commit A is always written
as `"$(cat target/r8-commit-a.txt)"`, typed in full. Never put the sha in a shell variable followed by `:` (zsh reads `$VAR:c`
as a modifier); if a variable is used, write `"${VAR}":path`.

Shared shell definitions used below: every shell call that uses `SS`, `RT8`, `UN8`, `FT` or
`GN8` first runs that definition (the line, or for `GN8` its 13 lines) of this block in the same
call.

```bash
SS() { cargo test -p inkterm-mux --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-mux-proto --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-term --lib --locked --offline -- tests::mirror tests::pty 2>&1 | grep '^test result'; }   # section 8 item 2
RT8() { cargo test --locked --offline -p "$1" --lib "$2" 2>&1 | grep '^test result' | sed -E 's/; [0-9]+ measured.*//'; }   # one named filter of one crate's library tests
UN8() { for d in "$@"; do find "$d" -name '*.rs' -type f 2>/dev/null; done | LC_ALL=C sort | while read -r f; do n=$(grep -vE '^[[:space:]]*//' "$f" | grep -ow unsafe | wc -l | tr -d ' '); [ "$n" != 0 ] && echo "$n $f"; done; }   # per file: the word unsafe on lines that are not comment lines
FT() { cargo tree -p inkterm-app --locked --offline -e normal,build -f '{p} {f}' --prefix none | grep -E '^(objc2|block2|libc|tracing)' | sed -E 's/ \(\*\)$//' | LC_ALL=C sort -u; }   # the feature sets of the objc2 family, block2, libc and tracing in the app's build
GN8() { A=crates/inkterm-app/src; M=crates/inkterm-macos; n() { wc -l | tr -d ' '; }
  F5() { for m in apple_events dock macos registry secure_input; do for d in $A $M/src; do test -e $d/$m.rs && echo $d/$m.rs; done; done; }
  echo "G1 $(find $M -type f 2>/dev/null | n)"
  echo "G2 $(grep -rnE 'crate::(apple_events|dock|macos|registry|secure_input)([^a-z_]|$)' $A | n)"
  echo "G3 $(grep -rn 'inkterm_macos::' $A | n)"
  echo "G4 $(for m in apple_events dock macos registry secure_input; do test -e $A/$m.rs && echo x; done | n)"
  echo "G5 $(F5 | xargs grep -nE '(winit|wgpu|muda|inkterm_[a-z_]+)::|(crate|super)::[a-z_]+' | grep -vE '(crate|super)::(apple_events|dock|macos|registry|secure_input)([^a-z_]|$)' | grep -vE 'super::(\*|plural)' | n)"
  echo "G6 $(grep -rnE '^[[:space:]]*thread_local! \{' $A | n) $(grep -rnE '^[[:space:]]*thread_local! \{' $M/src 2>/dev/null | n)"
  echo "G7 $(F5 | xargs grep -hoE 'tracing::[a-z]+!' | n) $(F5 | xargs grep -hoE 'target: "inkterm::(apple_events|dock|secure_input)"' | n)"
  echo "G8 $(grep -rn 'e2e-hooks' $A $M 2>/dev/null | n) $(grep -rhoE 'INKTERM_[A-Z0-9_]+' $A $M 2>/dev/null | sort -u | n)"
  echo "G9 $(grep -c '"crates/inkterm-macos",' Cargo.toml) $(grep -c '^name = "inkterm-macos"$' Cargo.lock) $(grep -c '^inkterm-macos' crates/inkterm-app/Cargo.toml)"
  echo "G10 $(grep -c 'fn secure_input_enabled' $A/hotkey.rs) $(F5 | xargs grep -c 'pub fn system_enabled' | grep -c ':1$') $(test -e $A/links.rs && echo 1 || echo 0) $(grep -rn 'macos::open_link\|macos::OPEN_PROGRAM' $A | n)"
  echo "G11 $(grep -rn 'include_str!("macos.rs")' $A | n) $(grep -rn 'include_str!("../../inkterm-macos/src/macos.rs")' $A | n)"; }
```

`GN8` prints 11 lines, named G1 to G11. (Spike: the definitions of `GN8` and `UN8` as printed
here were sourced in `bash` and in `zsh` on the trees at BASE, commit A and commit B and
printed the values of AC-0, AC-4 and AC-7.) What the lines count: G1 files of the crate; G2
uses of the five modules by their app path; G3 uses of the crate by the app; G4 how many of the
five files are still in the app; G5 uses of a GUI crate, another Inkterm crate or another app
module inside the five modules, wherever they are; G6 `thread_local!` blocks in the app and in
the crate; G7 `tracing` calls in the five modules and how many of them name their target; G8
`e2e-hooks` lines and distinct `INKTERM_*` names in the app and the crate together (no hook
changes); G9 the workspace wiring; G10 the secure-input and link seams of Part A; G11 the two
forms of the source read of `audit_b_tests.rs`.

- **AC-0 BASE capture (before the first edit).** In this order:
  1. `test ! -e target/r8-base-artifacts && test ! -e target/r8-a-artifacts && test ! -e target/r8-b-artifacts && echo ok`
     prints `ok` (else stop).
  2. The reference of BASE is sourced, not run (D-R8-22). Each line prints the value in its
     comment:
     ```bash
     git diff --name-only 7c1383d 8be5c95 | tr '\n' ' '                                  # docs/specs/refactor-step7.md
     sed -n 1p target/r7-b-artifacts/ci-full-last.txt | grep -c '^ci full FAIL .* sha=7c1383d .* pass=21 fail=1 skip=1 subset=1$'   # 1
     mkdir target/r8-base-artifacts && cp target/r7-b-artifacts/ci-fast-last.txt target/r7-b-artifacts/ci-full-last.txt target/r7-b-artifacts/loadavg-ci-full.txt target/r7-b-artifacts/e2e-sound-rerun2.txt target/r7-b-artifacts/ss-tests.txt target/r7-b-artifacts/e2e-wake.log target/r7-b-artifacts/list-default.txt target/r7-b-artifacts/list-e2e.txt target/r7-b-artifacts/list-soak.txt target/r7-b-artifacts/ign-default.txt target/r7-b-artifacts/ign-e2e.txt target/r7-b-artifacts/ign-soak.txt target/r8-base-artifacts/
     for n in default e2e soak; do echo "$n tests=$(wc -l < target/r8-base-artifacts/list-$n.txt | tr -d ' ') ignored=$(wc -l < target/r8-base-artifacts/ign-$n.txt | tr -d ' ')"; done   # default tests=1848 ignored=50 / e2e tests=743 ignored=57 / soak tests=643 ignored=3
     grep -c '^stage test-unit PASS .* passed=1163 failed=0 ignored=4 runner=nextest' target/r8-base-artifacts/ci-fast-last.txt   # 1
     grep -c '^stage test PASS .* passed=1803 failed=0 ignored=50' target/r8-base-artifacts/ci-full-last.txt   # 1
     grep -c '^stage ' target/r8-base-artifacts/ci-full-last.txt                         # 23
     awk '$1=="stage"{print $2, $3}' target/r8-base-artifacts/ci-full-last.txt | grep -v ' PASS$' | tr '\n' ';'   # e2e-sound FAIL;e2e-hotkey SKIP;
     awk '$1=="stage"{print $2, $3}' target/r8-base-artifacts/e2e-sound-rerun2.txt       # e2e-sound PASS
     grep -c '^test result' target/r8-base-artifacts/ss-tests.txt                        # 5
     grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' target/r8-base-artifacts/e2e-wake.log   # key e2e: focused_marks=2 other_marks=0
     ```
     (Verified on 2026-12-08: every one of these read-only commands, run on the files of
     `target/r7-b-artifacts/`, printed the stated value.)
  3. The release build of BASE (the binary is never run; AC-9 reads its strings). Each line
     prints the value in its comment:
     ```bash
     cargo build --release --locked --offline -q -p inkterm-app --bin inkterm 2> target/r8-release-base.txt; echo "rc=$?"   # rc=0
     grep -c '^warning' target/r8-release-base.txt                                       # 0
     cp target/release/inkterm target/r8-base-artifacts/inkterm-release
     strings - target/r8-base-artifacts/inkterm-release | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u | wc -l | tr -d ' '   # 8
     ```
  4. The structural numbers of BASE: `GN8` prints exactly
     ```
     G1 0
     G2 30
     G3 0
     G4 4
     G5 7
     G6 19 0
     G7 17 0
     G8 110 33
     G9 0 0 0
     G10 1 1 0 7
     G11 2 0
     ```
  5. The `unsafe` accounting of BASE (R-7). Each line prints the value in its comment:
     ```bash
     UN8 crates > target/r8-unsafe-base.txt; awk '{s+=$1} END {print NR, s}' target/r8-unsafe-base.txt   # 33 295
     grep ' crates/inkterm-app/src/' target/r8-unsafe-base.txt | awk '{s+=$1} END {print NR, s}'          # 24 261
     ```
  6. The feature sets of BASE: `FT > target/r8-ft-base.txt; wc -l < target/r8-ft-base.txt | tr -d ' '; shasum -a 256 < target/r8-ft-base.txt | cut -c1-12`
     prints `22` and `21ffd5d76155` (verified: run in the repository at BASE; `cargo tree`
     builds nothing).
  7. The two commands of section 9 print `running 21 tests`,
     `test result: ok. 21 passed; 0 failed; 0 ignored` and `2`.
  Any other number or output: stop and report.
- **AC-1 (A) Builds clean.** Each of these three lines prints `rc=0` and then `0`:
  ```bash
  cargo check --locked --offline -p inkterm-app --all-targets > target/r8-check-default.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r8-check-default.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features e2e-hooks > target/r8-check-e2e.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r8-check-e2e.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features soak > target/r8-check-soak.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r8-check-soak.txt
  ```
  and `just clippy` exits 0 (spike: all as stated).
- **AC-2 (A) Listings.** `target/r2-list.sh target/r8-a-artifacts lib` prints
  `default tests=1851 ignored=50`, `e2e tests=746 ignored=57`, `soak tests=646 ignored=3`. For
  each `n` of `default`, `e2e`, `soak`,
  `diff target/r8-base-artifacts/list-$n.txt target/r8-a-artifacts/list-$n.txt | grep '^[<>]' | LC_ALL=C sort`
  prints exactly the 3 lines of 7.1, and
  `diff target/r8-base-artifacts/ign-$n.txt target/r8-a-artifacts/ign-$n.txt` prints nothing.
- **AC-3 (A) The registry's tests and the tests of the changed modules pass.** Each line prints
  the text in its comment (spike: the counts as stated):
  ```bash
  RT8 inkterm-app registry::          # test result: ok. 3 passed; 0 failed; 0 ignored
  RT8 inkterm-app apple_events::      # test result: ok. 7 passed; 0 failed; 0 ignored
  RT8 inkterm-app dock::              # test result: ok. 9 passed; 0 failed; 0 ignored
  RT8 inkterm-app macos::             # test result: ok. 4 passed; 0 failed; 0 ignored
  RT8 inkterm-app secure_input::      # test result: ok. 4 passed; 0 failed; 1 ignored
  RT8 inkterm-app t_sec_app::         # test result: ok. 6 passed; 0 failed; 0 ignored
  RT8 inkterm-app audit_b_tests::     # test result: ok. 31 passed; 0 failed; 1 ignored
  RT8 inkterm-app hotkey::            # test result: ok. 9 passed; 0 failed; 0 ignored
  ```
  Then `just ci fast; cp target/ci/last.txt target/r8-a-artifacts/ci-fast-last.txt`: every stage
  `PASS`; the file has `stage test-unit PASS ... passed=1166 failed=0 ignored=4 runner=nextest`.
  A test that fails here: stop and report the assertion text; the developer changes neither a
  test nor the production code. No command of this spec passes `--ignored` or
  `--include-ignored` (19.1).
- **AC-4 (A) Nothing else changed.** The two commands of section 9: `running 21 tests`,
  `21 passed`, and `2`. Section 8 item 1 W-1 and W-2 print `0` and `0`. `GN8` prints the 11
  lines of AC-0 item 4 with these six lines instead of theirs: `G2 34`, `G4 5`, `G5 0`,
  `G6 17 0`, `G7 16 16`, `G10 0 1 1 0`.
  `shasum -a 256 -c target/r8-base-keep/r8-part-a.sha256 | grep -vc ': OK$'` prints `0`. The
  `unsafe` accounting and the feature sets; each line prints the value in its comment:
  ```bash
  UN8 crates > target/r8-unsafe-a.txt; awk '{s+=$1} END {print NR, s}' target/r8-unsafe-a.txt       # 33 293
  grep ' crates/inkterm-app/src/' target/r8-unsafe-a.txt | awk '{s+=$1} END {print NR, s}'            # 24 259
  diff target/r8-unsafe-base.txt target/r8-unsafe-a.txt | grep '^[<>]' | tr '\n' ';'                  # < 7 crates/inkterm-app/src/hotkey.rs;> 5 crates/inkterm-app/src/hotkey.rs;
  diff target/r8-ft-base.txt <(FT) | wc -l | tr -d ' '                                                # 0
  ```
  `git diff "$BASE" --name-only | LC_ALL=C sort` (working tree, before commit A) prints exactly
  these 12 lines:
  ```
  .gitignore
  crates/inkterm-app/src/act/app.rs
  crates/inkterm-app/src/app.rs
  crates/inkterm-app/src/apple_events.rs
  crates/inkterm-app/src/dock.rs
  crates/inkterm-app/src/hotkey.rs
  crates/inkterm-app/src/lib.rs
  crates/inkterm-app/src/macos.rs
  crates/inkterm-app/src/secure_input.rs
  crates/inkterm-app/src/t_sec_app.rs
  crates/inkterm-app/src/win/input.rs
  docs/MAP.md
  ```
  and `git status --porcelain --untracked-files=all -- crates | grep '^??' | LC_ALL=C sort`
  prints exactly these 2 lines:
  ```
  ?? crates/inkterm-app/src/links.rs
  ?? crates/inkterm-app/src/registry.rs
  ```
- **AC-5 (B) Builds clean.** Each of these four lines prints `rc=0` and then `0`:
  ```bash
  cargo check --locked --offline -p inkterm-app --all-targets > target/r8-check-default.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r8-check-default.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features e2e-hooks > target/r8-check-e2e.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r8-check-e2e.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features soak > target/r8-check-soak.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r8-check-soak.txt
  cargo check --locked --offline -p inkterm-macos --all-targets > target/r8-check-macos.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r8-check-macos.txt
  ```
  and `just clippy` exits 0 (spike: all as stated).
- **AC-6 (B) Listings.** `target/r2-list.sh target/r8-b-artifacts lib` prints
  `default tests=1851 ignored=50`, `e2e tests=718 ignored=56`, `soak tests=618 ignored=2`. Each
  line prints the value in its comment:
  ```bash
  D() { diff target/r8-a-artifacts/list-$1.txt target/r8-b-artifacts/list-$1.txt; }
  D default | grep -c '^< '; D default | grep -c '^> '                                   # 28 and 28
  diff <(D default | grep '^< ' | sed -E 's/^< inkterm-app /> inkterm-macos /' | LC_ALL=C sort) <(D default | grep '^> ' | LC_ALL=C sort) | wc -l | tr -d ' '   # 0 (the 28 names moved to the crate under the same module path and nothing else changed)
  D default | grep '^< ' | sed -E 's/^< inkterm-app ([a-z_]+)::.*/\1/' | sort | uniq -c | tr -s ' ' | tr '\n' ';'   #  7 apple_events; 9 dock; 4 macos; 3 registry; 5 secure_input;
  for n in e2e soak; do D $n | grep -c '^> '; diff <(D default | grep '^< ') <(D $n | grep '^< ') | wc -l | tr -d ' '; done   # 0 0 0 0 (in the app-only listings the same 28 names leave and none arrives)
  diff target/r8-a-artifacts/ign-default.txt target/r8-b-artifacts/ign-default.txt | grep '^[<>]' | LC_ALL=C sort | tr '\n' ';'   # < inkterm-app secure_input::tests::system_switch_round_trip;> inkterm-macos secure_input::tests::system_switch_round_trip;
  for n in e2e soak; do diff target/r8-a-artifacts/ign-$n.txt target/r8-b-artifacts/ign-$n.txt | grep '^[<>]' | tr '\n' ';'; echo; done   # twice: < inkterm-app secure_input::tests::system_switch_round_trip;
  ```
- **AC-7 (B) The move is a move, and nothing else changed.** `GN8` prints exactly
  ```
  G1 7
  G2 0
  G3 30
  G4 0
  G5 0
  G6 16 1
  G7 16 16
  G8 110 33
  G9 1 1 1
  G10 0 1 1 0
  G11 0 2
  ```
  Each line prints the value in its comment (spike: as stated):
  ```bash
  for m in apple_events dock macos registry secure_input; do echo "$m $(git show "$(cat target/r8-commit-a.txt)":crates/inkterm-app/src/$m.rs | shasum -a 256 | cut -c1-12) $(shasum -a 256 < crates/inkterm-macos/src/$m.rs | cut -c1-12)"; done
  #   prints exactly these 5 lines (the text at commit A and the moved file are the same bytes):
  #   apple_events b2386efb6484 b2386efb6484
  #   dock 3a9d5acd7559 3a9d5acd7559
  #   macos 9a07d7297703 9a07d7297703
  #   registry 78eddd57f1d2 78eddd57f1d2
  #   secure_input aecde3bd28fd aecde3bd28fd
  UN8 crates > target/r8-unsafe-b.txt; awk '{s+=$1} END {print NR, s}' target/r8-unsafe-b.txt       # 33 293
  grep ' crates/inkterm-app/src/' target/r8-unsafe-b.txt | awk '{s+=$1} END {print NR, s}'            # 20 204
  grep ' crates/inkterm-macos/' target/r8-unsafe-b.txt | tr '\n' ';'                                  # 15 crates/inkterm-macos/src/apple_events.rs;13 crates/inkterm-macos/src/dock.rs;20 crates/inkterm-macos/src/macos.rs;7 crates/inkterm-macos/src/secure_input.rs;
  diff <(sed -E 's#crates/inkterm-app/src/(apple_events|dock|macos|secure_input)\.rs#crates/inkterm-macos/src/\1.rs#' target/r8-unsafe-a.txt | LC_ALL=C sort -k2) <(LC_ALL=C sort -k2 target/r8-unsafe-b.txt) | wc -l | tr -d ' '   # 0 (every file has the count it had at commit A; four files changed their path)
  diff target/r8-ft-base.txt <(FT) | wc -l | tr -d ' '                                                # 0 (the app's build enables the same features of the same crates as at BASE)
  git diff --quiet "$(cat target/r8-commit-a.txt)" -- crates/inkterm-app/src/arch_rules.rs crates/inkterm-app/tests; echo "rc=$?"   # rc=0
  git diff "$(cat target/r8-commit-a.txt)" --numstat -- Cargo.lock Cargo.toml crates/inkterm-app/Cargo.toml crates/inkterm-app/src/audit_b_tests.rs | tr '\t' ' ' | tr '\n' ';'   # 14 0 Cargo.lock;2 0 Cargo.toml;2 0 crates/inkterm-app/Cargo.toml;2 2 crates/inkterm-app/src/audit_b_tests.rs;
  cargo tree -p inkterm-macos --locked --offline --edges normal --prefix none | grep -cE '^(wgpu[a-z-]*|naga|metal|winit|muda|inkterm-(app|term|render|audio|mux|mux-proto|input|core|workspace|config)) '   # 0
  git status --porcelain --untracked-files=all -- crates | grep '^??' | LC_ALL=C sort | tr '\n' ';'   # ?? crates/inkterm-macos/Cargo.toml;?? crates/inkterm-macos/src/apple_events.rs;?? crates/inkterm-macos/src/dock.rs;?? crates/inkterm-macos/src/lib.rs;?? crates/inkterm-macos/src/macos.rs;?? crates/inkterm-macos/src/registry.rs;?? crates/inkterm-macos/src/secure_input.rs;
  shasum -a 256 -c target/r8-base-keep/r8-part-b.sha256 | grep -vc ': OK$'               # 0 (the 31 files are the spike's, byte for byte)
  ```
  The two commands of section 9 print `running 21 tests`, `21 passed`, and `0` (R-F3 is active
  and holds). Section 8 item 1 W-1 and W-2 print `0` and `0`.
  `git diff "$(cat target/r8-commit-a.txt)" --name-only | LC_ALL=C sort` prints exactly these 30
  lines, plus the line `docs/specs/refactor-step8.md` at the end only when a D-R8 ruling was
  recorded in this spec after commit A:
  ```
  .gitignore
  ARCHITECTURE.md
  Cargo.lock
  Cargo.toml
  crates/inkterm-app/Cargo.toml
  crates/inkterm-app/src/act/edit.rs
  crates/inkterm-app/src/app.rs
  crates/inkterm-app/src/apple_events.rs
  crates/inkterm-app/src/audit_b_tests.rs
  crates/inkterm-app/src/close.rs
  crates/inkterm-app/src/dock.rs
  crates/inkterm-app/src/hotkey.rs
  crates/inkterm-app/src/instance.rs
  crates/inkterm-app/src/ipc.rs
  crates/inkterm-app/src/lib.rs
  crates/inkterm-app/src/macos.rs
  crates/inkterm-app/src/menu_glue.rs
  crates/inkterm-app/src/registry.rs
  crates/inkterm-app/src/secure_input.rs
  crates/inkterm-app/src/session_glue.rs
  crates/inkterm-app/src/settings/selftest.rs
  crates/inkterm-app/src/sidebar_pty.rs
  crates/inkterm-app/src/ui_selftest.rs
  crates/inkterm-app/src/win/input.rs
  crates/inkterm-app/src/win/mod.rs
  crates/inkterm-app/src/win/panes.rs
  crates/inkterm-app/src/win/sidebar.rs
  crates/inkterm-app/src/win/sidebar_glue.rs
  crates/inkterm-app/src/win/tabbar.rs
  docs/MAP.md
  ```
- **AC-8 (B) Fast gates: the crate's tests and the app's.** Each line prints the text in its
  comment (spike: as stated):
  ```bash
  cargo test --locked --offline -p inkterm-macos 2>&1 | grep -E '^running|^test result' | sed -E 's/; [0-9]+ measured.*//' | tr '\n' ';'   # running 28 tests;test result: ok. 27 passed; 0 failed; 1 ignored;
  RT8 inkterm-macos registry::        # test result: ok. 3 passed; 0 failed; 0 ignored
  RT8 inkterm-macos apple_events::    # test result: ok. 7 passed; 0 failed; 0 ignored
  RT8 inkterm-macos dock::            # test result: ok. 9 passed; 0 failed; 0 ignored
  RT8 inkterm-macos macos::           # test result: ok. 4 passed; 0 failed; 0 ignored
  RT8 inkterm-macos secure_input::    # test result: ok. 4 passed; 0 failed; 1 ignored
  RT8 inkterm-app t_sec_app::         # test result: ok. 6 passed; 0 failed; 0 ignored
  RT8 inkterm-app audit_b_tests::     # test result: ok. 31 passed; 0 failed; 1 ignored
  RT8 inkterm-app hotkey::            # test result: ok. 9 passed; 0 failed; 0 ignored
  ```
  Then `just ci fast; cp target/ci/last.txt target/r8-b-artifacts/ci-fast-last.txt`: every stage
  `PASS`; `test-unit passed=1166 failed=0 ignored=4`. A failure here: **stop**.
- **AC-9 (B) The release build.** Each line prints the value in its comment:
  ```bash
  cargo build --release --locked --offline -q -p inkterm-app --bin inkterm 2> target/r8-release-b.txt; echo "rc=$?"   # rc=0
  grep -c '^warning' target/r8-release-b.txt                                                              # 0 (no code is left unused in the release build)
  diff <(strings - target/r8-base-artifacts/inkterm-release | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u) <(strings - target/release/inkterm | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u) | wc -l | tr -d ' '   # 0
  strings - target/release/inkterm | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u | wc -l | tr -d ' '          # 8
  ```
  The binary is not run. (Spike: as stated, against a release build of the copy of BASE.)
- **AC-10 (section 11 row 9) The heavy block: `ci full` without the bench stages (D-R8-24, D-R8-25).** On
  the committed tree, after the line `go heavy block`, exactly these two lines, the `echo` line
  first (it prints `unset unset`, else stop; the 23 stage names are the profile's first 23, in
  its order):
  ```bash
  echo "${CI_VISIBLE:-unset} ${CI_SKIP:-unset}"   # unset unset (else stop)
  caffeinate -dimsu just ci full ci-meta ci-selftest fmt-check clippy test esc deny single-pane-guard net-guard fuzz-check wanderer-hook-guard e2e-fall e2e-lamp e2e-wanderer e2e-mark e2e-sidebar e2e-reopen e2e-wake e2e-si e2e-settings e2e-sound e2e-audit e2e-hotkey; cp target/ci/last.txt target/r8-b-artifacts/ci-full-last.txt; { /usr/sbin/sysctl -n vm.loadavg; /usr/sbin/sysctl -n hw.ncpu; } > target/r8-b-artifacts/loadavg-ci-full.txt
  ```
  Every stage except `e2e-sound` must match BASE exactly, in status and in its `passed` /
  `failed` / `ignored` / `notrun` numbers (the `test` stage in status only: its count is the one
  below), or stop; `e2e-sound` follows the rule after the block. Each line prints the value in
  its comment:
  ```bash
  sed -n 1p target/r8-b-artifacts/ci-full-last.txt | grep -c '^ci full .* subset=1$'                # 1
  grep -c '^stage ' target/r8-b-artifacts/ci-full-last.txt                                           # 23
  awk '$1=="stage"{print $2}' target/r8-b-artifacts/ci-full-last.txt | grep -c '^bench'             # 0 (no bench stage ran)
  diff <(awk '$1=="stage"{print $2, $3}' target/r8-base-artifacts/ci-full-last.txt | grep -v '^e2e-sound ') <(awk '$1=="stage"{print $2, $3}' target/r8-b-artifacts/ci-full-last.txt | grep -v '^e2e-sound ') | grep -c '^[<>]'
  #   prints 0 (the same 22 stages with the same status; `e2e-hotkey SKIP` is on both sides)
  diff <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' target/r8-base-artifacts/ci-full-last.txt | grep -v '^e2e-sound \|^test ') <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' target/r8-b-artifacts/ci-full-last.txt | grep -v '^e2e-sound \|^test ') | grep -c '^[<>]'
  #   prints 0 (every e2e stage, esc and the hook guard ran the same number of tests with the same results)
  grep -c '^stage test PASS .* passed=1806 failed=0 ignored=50' target/r8-b-artifacts/ci-full-last.txt   # 1
  grep -c '^stage deny PASS ' target/r8-b-artifacts/ci-full-last.txt                                 # 1 (the new crate passes the licence and dependency audit)
  awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r8-b-artifacts/ci-full-last.txt          # e2e-sound PASS, or e2e-sound FAIL: the rule below
  ```
  **The `e2e-sound` rule (D-R8-27; decided here, no coordinator ruling is needed).** `RUN` below
  is the run id of a summary file: `sed -n 1p <file> | grep -o 'run=[^ ]*' | sed 's/run=//'`.
  - The last line above printed exactly `e2e-sound PASS`: the stage passed. The record line is
    `R8-S: e2e-sound PASS in the heavy block (run <RUN of ci-full-last.txt>).`
  - It printed exactly `e2e-sound FAIL`: rerun that one stage once, right away, with exactly
    `caffeinate -dimsu just ci full e2e-sound; cp target/ci/last.txt target/r8-b-artifacts/e2e-sound-rerun.txt; { /usr/sbin/sysctl -n vm.loadavg; /usr/sbin/sysctl -n hw.ncpu; } > target/r8-b-artifacts/loadavg-e2e-sound-rerun.txt`.
    Then `awk '$1=="stage"{print $2, $3}' target/r8-b-artifacts/e2e-sound-rerun.txt`:
    - exactly `e2e-sound PASS`: the stage passed. The record line is
      `R8-S: e2e-sound FAIL in the heavy block (run <RUN of ci-full-last.txt>), PASS on rerun 1 (run <RUN of e2e-sound-rerun.txt>); real-device timing (D-R8-27), no code change.`
    - exactly `e2e-sound FAIL`: rerun once more, with exactly
      `caffeinate -dimsu just ci full e2e-sound; cp target/ci/last.txt target/r8-b-artifacts/e2e-sound-rerun2.txt; { /usr/sbin/sysctl -n vm.loadavg; /usr/sbin/sysctl -n hw.ncpu; } > target/r8-b-artifacts/loadavg-e2e-sound-rerun2.txt`.
      Then
      `awk '$1=="stage"{print $2, $3}' target/r8-b-artifacts/e2e-sound-rerun2.txt`: exactly
      `e2e-sound PASS`: the stage passed, and the record line is
      `R8-S: e2e-sound FAIL in the heavy block (run <RUN of ci-full-last.txt>) and on rerun 1 (run <RUN of e2e-sound-rerun.txt>), PASS on rerun 2 (run <RUN of e2e-sound-rerun2.txt>); real-device timing (D-R8-27), no code change.`
      Exactly `e2e-sound FAIL` (the third failure in a row): **stop** and report (H-STOP).
  - Any other output at any point: stop and report. There is no third rerun.
  The first word after `ci full` in the header (`PASS` or `FAIL`) is copied into the
  final-block report and is not a gate by itself: the stage lines above are.
- **AC-11 (section 11 row 9) Keys, tabs, the sidebar and reopen on the real path.** Right after
  AC-10 (the `e2e-wake` stage of that run):
  ```bash
  log="$(awk '$1 == "logs" { print $2 }' target/r8-b-artifacts/ci-full-last.txt)e2e-wake.log"
  grep -o 'wake e2e: window=busy wakes=[0-9]*' "$log" | sed 's/.*=//'     # b: one line, b >= 20
  grep -o 'wake e2e: window=idle wakes=[0-9]*' "$log" | sed 's/.*=//'     # one line: 0
  grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' "$log"       # one line
  grep -o 'key e2e: focused_marks=[0-9]*' "$log" | sed 's/.*=//'          # f: one line, f >= 1
  grep -o 'other_marks=[0-9]*' "$log" | sed 's/.*=//'                    # one line: 0
  grep -o 'key e2e: error=[a-z-]*' "$log" | wc -l | tr -d ' '              # 0
  cp "$log" target/r8-b-artifacts/e2e-wake.log
  grep -c '^stage e2e-lamp PASS .* passed=3 failed=0 ignored=0' target/r8-b-artifacts/ci-full-last.txt      # 1
  grep -c '^stage e2e-sidebar PASS .* passed=4 failed=0 ignored=0' target/r8-b-artifacts/ci-full-last.txt   # 1
  grep -c '^stage e2e-reopen PASS .* passed=1 failed=0 ignored=0' target/r8-b-artifacts/ci-full-last.txt    # 1
  ```
- **AC-12 (section 11 row 9) Session-server code untouched and passing.** Right after AC-11:
  `SS > target/r8-b-artifacts/ss-tests.txt; diff <(sed -E 's/finished in [0-9.]+s//' target/r8-base-artifacts/ss-tests.txt) <(sed -E 's/finished in [0-9.]+s//' target/r8-b-artifacts/ss-tests.txt)`
  prints nothing; section 8 item 1 W-1 and W-2 print `0` and `0`.
- **AC-13 (section 11 row 10) Record, after the staging block of 13.4.** Each command prints the value in
  its comment:
  ```bash
  grep -c '^### R8-REC-[12] ' docs/specs/refactor-step8.md                                         # 2
  sed -n '/^## 17\. Results/,/^## 18\. Rollback/p' docs/specs/refactor-step8.md | grep -c '<'      # 0 (no placeholder left)
  git diff --cached --name-only                                                                    # docs/specs/refactor-step8.md (the only staged path)
  git diff --name-only                                                                             # .gitignore (the only unstaged change)
  ```
  and section 8 item 1 W-1 and W-2 print `0` and `0`.
- **AC-14 (all parts) Live app.** Every `cmp` of 19.1 exits 0.

---

## 13. Commits

Three commits (A, B, D), four when a heavy-gate fix lands as commit C (H-STOP); commit D holds
the records of section 17 only (D-R8-35). Local only: no push, no trailer of any kind (no
`Co-Authored-By`, no "Generated with" line, no other attribution; D-R8-31); never staged:
`.gitignore`, `docs/specs/refactor-step1-progress.md`, `docs/specs/refactor-handoff.md`,
anything under `target/`. No `git add -A`, `git add .` or `git commit -a`. Each lands only after
its acceptance criteria are met and the independent review of its staged diff against this spec
says PASS; the coordinator then makes it right away (P-6). Each subsection has a **staging
block** (the developer runs it, checks its output, then stops and hands off) and a **commit
block** (the coordinator runs it after the review PASS; every line of it, in order).

`UL` below stands for the two assignment lines `BASE=8be5c95` and `U=(...)` of section 8 item 1,
typed in full in the same shell call.

### 13.1 Commit A

Staging block (one `git add` line; the 13 files of list A and this spec):

```bash
git add -- crates/inkterm-app/src/act/app.rs crates/inkterm-app/src/app.rs crates/inkterm-app/src/apple_events.rs crates/inkterm-app/src/dock.rs crates/inkterm-app/src/hotkey.rs crates/inkterm-app/src/lib.rs crates/inkterm-app/src/links.rs crates/inkterm-app/src/macos.rs crates/inkterm-app/src/registry.rs crates/inkterm-app/src/secure_input.rs crates/inkterm-app/src/t_sec_app.rs crates/inkterm-app/src/win/input.rs docs/MAP.md docs/specs/refactor-step8.md
git diff --cached --name-only | LC_ALL=C sort
git diff --cached --numstat | awk '{a+=$1; d+=$2} END {print NR, d}'
```

The second command prints exactly these 14 lines (anything else: stop, nothing is committed):

```
crates/inkterm-app/src/act/app.rs
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/apple_events.rs
crates/inkterm-app/src/dock.rs
crates/inkterm-app/src/hotkey.rs
crates/inkterm-app/src/lib.rs
crates/inkterm-app/src/links.rs
crates/inkterm-app/src/macos.rs
crates/inkterm-app/src/registry.rs
crates/inkterm-app/src/secure_input.rs
crates/inkterm-app/src/t_sec_app.rs
crates/inkterm-app/src/win/input.rs
docs/MAP.md
docs/specs/refactor-step8.md
```

The third command prints `14 150` (14 staged files; 150 lines out, all of them Part A's: the
spec is a new file).

Commit block:

```bash
git commit -F - <<'EOF'
refactor: step 8 part A, AppKit glue freed of the app behind one main-thread registry

The Launch Services, Dock, secure-input and small AppKit modules
(apple_events, dock, macos, secure_input) are to move into a crate of
their own. They still named app-only things and kept their callback
state in five separate thread_local statics.

- registry.rs: one thread-local Registry whose slots replace the
  statics QUIT, STATE, SINK (apple_events) and WINDOWS, TARGET (dock);
  same cell, type and borrow per slot.
- every tracing call of the modules names its log target, so the log
  lines stay the same after the move.
- hotkey.rs drops its own Carbon declaration of
  IsSecureEventInputEnabled and uses secure_input::system_enabled.
- the link opener (open_link, /usr/bin/open, no AppKit) leaves
  macos.rs for links.rs; render_ipc_dialog takes its texts as
  arguments.
- the items the app will import become pub, with must_use where
  clippy asks for it.

No behaviour change. The unsafe count of the app goes from 261 to 259
(the duplicate Carbon query).

Spec: docs/specs/refactor-step8.md (section 4, D-R8-3..D-R8-10).
EOF
git log -1 --format=%s    # refactor: step 8 part A, AppKit glue freed of the app behind one main-thread registry
git rev-parse HEAD > target/r8-commit-a.txt
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.2 Commit B

Staging block (one `git add` line; the 36 paths of list B, the five deleted files among them,
and this spec; every check uses `--no-renames`, D-R8-41):

```bash
git add -- ARCHITECTURE.md Cargo.lock Cargo.toml crates/inkterm-app/Cargo.toml crates/inkterm-app/src/act/edit.rs crates/inkterm-app/src/app.rs crates/inkterm-app/src/apple_events.rs crates/inkterm-app/src/audit_b_tests.rs crates/inkterm-app/src/close.rs crates/inkterm-app/src/dock.rs crates/inkterm-app/src/hotkey.rs crates/inkterm-app/src/instance.rs crates/inkterm-app/src/ipc.rs crates/inkterm-app/src/lib.rs crates/inkterm-app/src/macos.rs crates/inkterm-app/src/menu_glue.rs crates/inkterm-app/src/registry.rs crates/inkterm-app/src/secure_input.rs crates/inkterm-app/src/session_glue.rs crates/inkterm-app/src/settings/selftest.rs crates/inkterm-app/src/sidebar_pty.rs crates/inkterm-app/src/ui_selftest.rs crates/inkterm-app/src/win/input.rs crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/win/panes.rs crates/inkterm-app/src/win/sidebar.rs crates/inkterm-app/src/win/sidebar_glue.rs crates/inkterm-app/src/win/tabbar.rs crates/inkterm-macos/Cargo.toml crates/inkterm-macos/src/apple_events.rs crates/inkterm-macos/src/dock.rs crates/inkterm-macos/src/lib.rs crates/inkterm-macos/src/macos.rs crates/inkterm-macos/src/registry.rs crates/inkterm-macos/src/secure_input.rs docs/MAP.md docs/specs/refactor-step8.md
git diff --cached --no-renames --name-only | LC_ALL=C sort
git diff --cached --no-renames --diff-filter=D --name-only | wc -l | tr -d ' '; git diff --cached --no-renames --diff-filter=A --name-only | wc -l | tr -d ' '
git diff --cached --no-renames --numstat -- . ':(exclude)docs/specs/refactor-step8.md' | awk '{a+=$1; d+=$2} END {print NR, a, d}'
git diff --cached -M100% --name-status | grep -c '^R100'
```

The second command prints exactly these 37 lines (anything else: stop, nothing is committed):

```
ARCHITECTURE.md
Cargo.lock
Cargo.toml
crates/inkterm-app/Cargo.toml
crates/inkterm-app/src/act/edit.rs
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/apple_events.rs
crates/inkterm-app/src/audit_b_tests.rs
crates/inkterm-app/src/close.rs
crates/inkterm-app/src/dock.rs
crates/inkterm-app/src/hotkey.rs
crates/inkterm-app/src/instance.rs
crates/inkterm-app/src/ipc.rs
crates/inkterm-app/src/lib.rs
crates/inkterm-app/src/macos.rs
crates/inkterm-app/src/menu_glue.rs
crates/inkterm-app/src/registry.rs
crates/inkterm-app/src/secure_input.rs
crates/inkterm-app/src/session_glue.rs
crates/inkterm-app/src/settings/selftest.rs
crates/inkterm-app/src/sidebar_pty.rs
crates/inkterm-app/src/ui_selftest.rs
crates/inkterm-app/src/win/input.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/panes.rs
crates/inkterm-app/src/win/sidebar.rs
crates/inkterm-app/src/win/sidebar_glue.rs
crates/inkterm-app/src/win/tabbar.rs
crates/inkterm-macos/Cargo.toml
crates/inkterm-macos/src/apple_events.rs
crates/inkterm-macos/src/dock.rs
crates/inkterm-macos/src/lib.rs
crates/inkterm-macos/src/macos.rs
crates/inkterm-macos/src/registry.rs
crates/inkterm-macos/src/secure_input.rs
docs/MAP.md
docs/specs/refactor-step8.md
```

(`docs/specs/refactor-step8.md` is staged in B only if it changed since commit A, by a
coordinator ruling recorded in section 14; if it did not change, the list has 36 lines, without
that line, and the `git add` reports nothing for it.) The third command prints `5` and `7` (the
five moved files leave the app, seven files arrive in the crate). The fourth prints
`36 2320 2235`. The fifth prints `5` (the five moves are exact renames).

Review note: the independent reviewer of commit B's staged diff reads it with rename detection
(`git diff --cached -M`), where the five moves show no content change at all (5.2, AC-7's five
hash lines). A review that read the moves as 2200 new lines is not a PASS.

Commit block:

```bash
git commit -F - <<'EOF'
refactor: step 8 part B, new crate inkterm-macos with the Launch Services, Dock and secure-input glue

The target architecture isolates the AppKit and Objective-C code, and
with it the unsafe code, in a platform crate, inkterm-macos. This is
its first slice: the crate, and in it five modules moved from the app
without a byte changed:

  apple_events.rs  -> inkterm_macos::apple_events
  dock.rs          -> inkterm_macos::dock
  macos.rs         -> inkterm_macos::macos
  secure_input.rs  -> inkterm_macos::secure_input
  registry.rs      -> inkterm_macos::registry (private)

The crate depends on objc2, objc2-app-kit, objc2-foundation, block2,
libc and tracing at the workspace versions, with features the app's
build already enables, and on no Inkterm crate; the arch_rules test
already names it, so rule R-F3 now checks it. The app's callers are
re-pointed. The 28 unit tests of the modules run by
cargo test -p inkterm-macos.

No behaviour change. 55 unsafe tokens leave the app (259 -> 204); the
workspace total stays 293.

Spec: docs/specs/refactor-step8.md (section 5, D-R8-11..D-R8-18).
EOF
git log -1 --format=%s    # refactor: step 8 part B, new crate inkterm-macos with the Launch Services, Dock and secure-input glue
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
git log -1 --format=%s    # refactor: step 8 part B, new crate inkterm-macos with the Launch Services, Dock and secure-input glue
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

Commit block, form (b), commit C (the coordinator; the two angle-bracket fields are copied
verbatim from the ruling: its one-line summary and its D-R8 id):

```bash
git commit -F - <<'EOF'
fix: step 8, <the ruling's one-line summary>

Fix of a heavy gate of section 11 row 9 (H-STOP), as ruled by the coordinator.

Spec: docs/specs/refactor-step8.md (D-R8-34, <the ruling's D-R8 id>).
EOF
git log -1 --format=%s    # fix: step 8, <the ruling's one-line summary>
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.4 Commit D (records)

Runs in section 11 row 10, only after row 9 passed and section 17 is filled (D-R8-35). Staging block:

```bash
git add -- docs/specs/refactor-step8.md
git diff --cached --name-only | LC_ALL=C sort    # exactly docs/specs/refactor-step8.md
```

Then AC-13; anything else: stop, nothing is committed.

Commit block (the coordinator, right after the review PASS of the staged diff):

```bash
git commit -F - <<'EOF'
docs: step 8 records

Fill section 17 of the step 8 spec: the commits of slice 8a, the test
listings and the unsafe counts of BASE, commit A and commit B, and the
rulings of the run. Records only: the step measures nothing, and its
heavy block ran ci full without the bench stages.

Spec: docs/specs/refactor-step8.md (section 17, D-R8-35, D-R8-24).
EOF
git log -1 --format=%s    # docs: step 8 records
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

---

## 14. Decisions

| ID | Decision | Reason |
|---|---|---|
| D-R8-1 | Scope is the first slice of migration row 8, called 8a: the crate exists, holds `apple_events`, `dock`, `macos`, `secure_input` (55 `unsafe` tokens) and the main-thread registry. Deferred, each its own spec: **8b** `a11y`, `tab_editor`, `responder` (24 tokens); **8c** `hotkey_panel` and the Carbon externs of `hotkey` (32); **8d** the settings window views (119); **8e** `menu`, `menu_glue`, `win/ime`, `win/tabbar`, the e2e helpers, the remaining `thread_local!` blocks, then `deny(unsafe_code)` on the app (29 tokens, among them `libc` calls that are not AppKit) | The whole row is 24 files and 261 tokens; 204 of them sit in modules tied to other crates (`inkterm-render` fonts and `inkterm-audio` packs in the settings views, `winit` in IME and the tab bar, the `e2e-hooks` feature) or to app traits (`a11y`), and each needs a seam of its own. The four modules of 8a need none beyond Part A, their move is checkable byte for byte, and they hold the callback state that makes the registry real. One coherent, reviewable change per step |
| D-R8-2 | The crate is `crates/inkterm-macos`, package `inkterm-macos`; the modules keep their names (`inkterm_macos::apple_events`, `::dock`, `::macos`, `::secure_input`, private `registry`) | The name the architecture and `arch_rules` already use; unchanged module names keep the test names and the log targets (O-4 names the stutter `inkterm_macos::macos`) |
| D-R8-3 | Two parts. A: the seams and the registry, in place. B: the move | Commit A changes code and is reviewed line by line; commit B is then a move that a hash can check |
| D-R8-4 | The registry is one `thread_local!` value of a struct `Registry` with one named `RefCell` slot per former static, reached through `registry::with`; it is `pub(crate)` in the app at commit A and a private module of the crate at commit B | "One main-thread registry replaces the `thread_local!` set" with the least change of behaviour: each slot keeps its cell, type, initial value and borrow sites, so re-entrancy and drop behaviour per slot are those of BASE. A type map or a `MainThreadMarker`-gated global would change borrow and panic behaviour in callback code no ci stage drives (O-2) |
| D-R8-5 | Only the five statics of the moved modules become slots. The other 16 `thread_local!` blocks of the app stay until their modules move (8b-8e) | A slot can only name a type its crate can see; the other statics hold types of modules that stay in the app |
| D-R8-6 | Every `tracing` call of the moved modules names its target, `inkterm::apple_events`, `inkterm::dock`, `inkterm::secure_input`; the link opener's warning names `inkterm::macos` | The log line prints the target (1.2). Without the name the lines would read `inkterm_macos::...` after the move; R-3 keeps them byte-identical (O-3) |
| D-R8-7 | The Carbon query "is secure event input on" is declared once, in `secure_input.rs` (`system_enabled`, now unconditional and `pub`); `hotkey.rs` loses its copy | One `unsafe extern` declaration instead of two; `secure_input` may not name the app's `hotkey` module once it lives in another crate. The `unsafe` count falls by 2 by removal, not by a move (O-10) |
| D-R8-8 | `OPEN_PROGRAM`, `open_link_args`, `open_link` stay in the app, in the new module `links.rs` | They take the app's `LinkTarget`, spawn `/usr/bin/open` and call no AppKit; the platform crate may not name an app type |
| D-R8-9 | `render_ipc_dialog` takes `message` and `info` as arguments; the caller passes `instance::sample_command_prompt()` | Removes the module's last use of an app module; same texts |
| D-R8-10 | The visibility changes and the `#[must_use]` / `#[allow]` attributes that `clippy::pedantic` asks of `pub` items are made in Part A | Part B then moves the five files without a byte changed |
| D-R8-11 | The five files move with their tests and with **no content change**; AC-7 checks the sha256 of each against commit A and the staging check counts five `R100` renames | The real AppKit paths of this code are driven by no ci stage (1.3); a move that is provably only a move is the strongest evidence available |
| D-R8-12 | The crate's manifest: workspace package fields, `doctest = false`, workspace lints, the six dependencies of 5.1 at workspace versions, dev-dependency `tempfile`, no feature, no Inkterm dependency, no `unsafe_code` attribute | The smallest set the five modules need; within R-F3 |
| D-R8-13 | Workspace wiring: member and workspace dependency in the root `Cargo.toml`, the app's dependency line, `Cargo.lock` plus exactly 14 lines. The app's other dependency lines and feature lists do not change | `--locked` builds keep working; AC-7 pins the numstat. The app still holds AppKit code and needs its own `objc2*` lines |
| D-R8-14 | Gate `FT`: the feature sets of the `objc2` family, `block2`, `libc` and `tracing` in the app's build are byte-identical at BASE, commit A and commit B (22 lines, `21ffd5d76155`) | A new crate can silently enable a feature for the whole binary; the gate proves the build of the third-party code did not change |
| D-R8-15 | The app's callers are re-pointed by path only (5.3); nothing is re-exported from the crate root; `lib.rs` names `render_ipc_dialog` by its full path | Imports by module path, as in step 7; the full path avoids an import that is unused in release builds |
| D-R8-16 | `audit_b_tests.rs` reads the moved file as `include_str!("../../inkterm-macos/src/macos.rs")` | The two audit checks keep reading the same text; a test of the app may read a sibling crate's source by relative path |
| D-R8-17 | `arch_rules.rs` is not edited. Gates: 21 tests pass and the `R-F3 inactive` note goes from 2 lines to 0 | The rule was written for this crate in step 0; an edit would weaken the check that judges the step |
| D-R8-18 | Gate `UN8`, the `unsafe` accounting: per file, the word `unsafe` on non-comment lines. Workspace 295 -> 293 -> 293; app 261 -> 259 -> 204; crate 55; at commit B every file has commit A's count | The row's gain is "AppKit `unsafe` isolated"; the gate shows the tokens moved, none appeared and none vanished in the move |
| D-R8-19 | No recording (characterization file) is added | The moved code is AppKit callback code; it has no pure output to record without a window server. Its unit tests move unchanged and the move is byte-identical |
| D-R8-20 | `a11y.rs` is not in slice 8a | It implements the app's trait `fall::MotionPolicy` and a test of `fall.rs` reads its source; moving it needs a seam in `fall.rs` (slice 8b) |
| D-R8-21 | Living docs: `ARCHITECTURE.md` and `docs/MAP.md`. `docs/specs/target-architecture.md`, `docs/STACK.md`, `docs/SECURITY-AUDIT.md`, `docs/DEVIATIONS.md` and the vault page are not edited | A new crate must be on the map; the rest is a docs follow-up (O-9) |
| D-R8-22 | BASE gets no heavy run and no listing run: `8be5c95` differs from `7c1383d` only in `docs/specs/refactor-step7.md`, so step 7's final-block artifacts (`target/r7-b-artifacts/`) are the reference | Saves a heavy run and a listing build (as D-R7-18) |
| D-R8-23 | Order: all code first with fast gates, each heavy gate once on the final tree | The owner's rule (D-R3-83) |
| D-R8-24 | **(owner ruling, relayed by the coordinator with the request)** The heavy block is `caffeinate -dimsu just ci full` followed by the 23 non-bench stage names in profile order, after the line `echo "${CI_VISIBLE:-unset} ${CI_SKIP:-unset}"`, which must print `unset unset` (AC-10) | Owner ruling; same block as step 7 (D-R7-20) |
| D-R8-25 | **(owner ruling, relayed by the coordinator with the request)** No bench stage runs in this step; bench stages run only in migration step 9 | Owner ruling |
| D-R8-26 | `CI_SKIP` is not used | `docs/specs/ci.md` forbids agents to add it; the stage list reaches the same set |
| D-R8-27 | **The `e2e-sound` rule, decided before the build.** If the stage is not `PASS` in the heavy block it is rerun alone, once; if that fails, once more. `PASS` in the block or in either rerun is a pass and is recorded by the fixed `R8-S` line of AC-10 with the run ids; no coordinator ruling is needed. A third failure in a row is a stop (H-STOP). The result is not compared with BASE's status | The stage plays through the real audio device and failed for timing in step 7 (record R7-H1: two failures, pass on the second rerun, no code change). Step 8a touches no audio code and no file of `inkterm-audio`. Two reruns is the number step 7 needed; a rule fixed in advance removes a stop that would only repeat that ruling |
| D-R8-28 | Empty-diff gates W-1, W-2, H-1 over the 102 paths of `U`; the session-server check is the `SS` test function plus the empty diff | The step must not disturb the other crates or the session-server work |
| D-R8-29 | No bench A/B and no other measurement | The row's gain is structural; nothing of the step is on a per-frame path (section 10) |
| D-R8-30 | The release build is a gate at BASE and at commit B: exit 0, **no warning**, and the same 8 `INKTERM_*` names | Proves no hook or variable appeared or vanished in the shipped build. The warning check exists because the spike found an import that was unused only in the release build; `cargo check` does not see that |
| D-R8-31 | Commits are local, made by the coordinator right after each one's own review PASS; no push; no trailer or attribution of any kind | The owner's rule relayed with the request (P-6) |
| D-R8-32 | The patches are formatted; `cargo fmt --all -- --check` must be clean right after each apply | The formatter is the house style. (`rustfmt` does not format a `tracing` call that carries `target:`; those calls were laid out by hand in the spike and the check accepts them) |
| D-R8-33 | Both parts are exact text: `target/r8-base-keep/r8-part-a.patch`, `r8-part-b.patch` and their manifests, with a second copy in `~/.local/share/inkterm-refactor/r8-base-keep/` (written and their four sha256 values verified in both places on 2026-12-08). P-3 checks the hashes and restores a missing file from the second copy | The developer never decides; `target/` is untracked and `cargo clean` deletes it |
| D-R8-34 | H-STOP: a failed heavy gate is ruled by the coordinator as an amend of B or a commit C | As D-R7-28 |
| D-R8-35 | Section 17 is filled after section 11 row 9 and committed as commit D, records only | As D-R7-29 |
| D-R8-36 | The spike: a `git archive` copy of `8be5c95` outside the repository (the writer's session scratch directory) with its own `CARGO_TARGET_DIR`; both parts written there until `fmt`, the three `clippy` runs, the `cargo check` runs, the release build, the app's library tests and the crate's tests were clean. Its result is the two patches. No cargo build, check or test ran in the repository. The copy is scratch: it is not needed by the build and may be deleted | The request's way; another agent may be building in the repository |
| D-R8-37 | The live app is hands-off; it is identified by executable path in a `before` listing and compared after every part (19.1) | Owner rule |
| D-R8-38 | STOP rule (19.3): the developer never decides | Owner rule of 2026-12-03 |
| D-R8-39 | Expected counts: Part A adds 3 names to the app's library; Part B moves 28 names (one of them ignored) to the crate (7.4) | Measured on the libraries in the spike; totals computed from BASE's sourced numbers |
| D-R8-40 | Structural gates G1..G11 prove the seams and the move | "The modules are free of the app" and "the app no longer holds them" are claims about code; they are checked as such |
| D-R8-41 | Every staging check uses `--no-renames`; the five deleted files are named in the `git add` line; one extra check counts the exact renames | With rename detection `git diff --cached --name-only` hides the deleted paths, so a missed deletion would not show |
| D-R8-42 | P-8: the build does not start while another cargo build runs | Two builds would share `target/` and its lock |
| D-R8-43 | The load rule of 1.7 applies: no waiting for a quiet machine; the heavy block and each rerun record `vm.loadavg` and `hw.ncpu`; every long run is wrapped in `caffeinate -dimsu`; absolute bench numbers are NOT VERIFIED and never block (none is taken in this step) | Owner rule (D-R0-26a) |
| D-R8-44 | The two known bugs are not fixed and no line written for them: the tab-label double click that zooms the window, and Window > Rename Tab doing nothing | Owner instruction with the request; O-7 and O-8 say where each fix belongs |
| D-R8-45 | No e2e hook, environment variable, cargo feature or `cfg` changes; the new crate has no feature | None of the moved code is behind `e2e-hooks` (gate G8 is `110 33` on all three trees) |
| D-R8-46 | The AppKit entry points of the moved code that no ci stage drives (1.3) are not gated in this step; a by-hand check list for the owner is proposed in O-11 | A developer build may not be started next to the live app (19.1), and no automatic stage exists for a Dock click, an Apple Event from Launch Services or the Secure Keyboard Entry toggle |
| D-R8-47 | **(2026-12-08, coordinator; closes O-1)** Step 8 is slice 8a only; slices 8b, 8c, 8d and 8e are deferred follow-ups, like 3b-7b. The record is the fixed line `Migration row 8: slice 8a done; slices 8b, 8c, 8d, 8e deferred (D-R8-1).` of R8-REC-1; `docs/specs/target-architecture.md` is not edited (D-R8-21). The order of the follow-ups is ruled when 8b is requested | Coordinator ruling |
| D-R8-48 | **(2026-12-08, coordinator; closes O-2, O-3, O-4)** The registry is the struct of slots (D-R8-4 stands); the log targets stay `inkterm::<module>` (D-R8-6 stands); the module name `inkterm_macos::macos` is accepted (D-R8-2 stands) | Coordinator ruling |
| D-R8-49 | **(2026-12-08, coordinator; closes O-5, O-6, O-10)** Accepted: the `libc` process calls move with `macos.rs`; Carbon declarations exist in two crates until slice 8c; the duplicate Carbon query of `hotkey.rs` is removed (D-R8-7 stands) | Coordinator ruling |
| D-R8-50 | **(2026-12-08, coordinator; closes O-7, O-8)** The notes on the two known bugs are recorded as written in section 21; neither is fixed in step 8 (D-R8-44 stands) | Coordinator ruling |
| D-R8-51 | **(2026-12-08, coordinator; closes O-9)** The docs of O-9 are a follow-up after commit B, out of scope of this step (D-R8-21 stands) | Coordinator ruling |
| D-R8-52 | **(2026-12-08, coordinator; closes O-11, O-12)** The by-hand list of O-11 is a note for the owner and not a gate (D-R8-46 stands); `ui_selftest_e2e` is not run in step 8 (19.1 stands) | Coordinator ruling |
| D-R8-53 | **(2026-12-08, coordinator)** The rulings made before the build are this spec's text at commit A and are not repeated in R8-REC-2 | As D-R7-43 in step 7 |

## 15. Unverified statements (collected)

The spike (D-R8-36) proved the build-time statements; they are listed with their result so that
nothing silently changes status. What stays unverified needs the real gates (the app's
integration and e2e tests never ran outside `just ci`) or the owner's hands.

| # | Statement | Status | Checked by |
|---|---|---|---|
| U-1 | The tree compiles and lints clean after each part in the default, `e2e-hooks`, `soak` configurations; the crate alone; the release build without a warning | **proven (spike)**: the three `clippy` runs, the three app `cargo check --all-targets` runs and (at B) the crate's `cargo check` rc=0 with no warning on both trees; release build rc=0 with no warning on the copies of BASE, commit A and commit B | AC-1, AC-5, AC-0 item 3, AC-9 in the repository |
| U-2 | The unit tests pass at commit A and commit B | **proven (spike)**: app library 638 passed / 3 ignored at A; 611 / 2 at B plus the crate's 27 passed / 1 ignored; the named filters of AC-3 and AC-8 printed the stated lines. The spike ran the app's library tests with a short `TMPDIR` and its own `HOME` (the scratch path was too long for a unix socket); in the repository the full library tests run only through `just ci` | AC-3, AC-8, AC-10 |
| U-3 | The listing totals of 7.4, `test-unit` 1166, `test` 1806, and the exact output lines of AC-2 and AC-6 | **computed**, not run: BASE's sourced numbers plus the measured name differences (+3 at A; 28 names re-homed at B, one of them ignored). `target/r2-list.sh` was not run in the spike | AC-2, AC-3, AC-6, AC-8, AC-10 |
| U-4 | The structural numbers G1..G11, the `UN8` numbers and the `FT` fingerprint | **proven (spike)** at BASE, commit A and commit B; `GN8` and `UN8` as extracted from this file, in `bash` and (`GN8`, `UN8` at B) in `zsh`; `FT` at BASE also in the repository itself | AC-0, AC-4, AC-7 |
| U-5 | The integration and e2e suites (`crates/inkterm-app/tests/it`, every `e2e-*` stage, the render goldens, `esc`) pass on the patched tree | **not verified**: the spike ran only library unit tests | AC-10, AC-11 |
| U-6 | The real AppKit paths of the moved code behave as at BASE: the Dock menu and its entries, the Dock click with minimised windows, the delegate methods added at run time, open-document / reopen / get-URL Apple Events, the quit event with a running program, the Finder services, the alerts, the paste sheet, the Dock badge, the Secure Keyboard Entry toggle | **not verified**, and no gate of this spec verifies it: no ci stage drives them (`e2e-reopen` covers the app side of a reopen only; `ui_selftest_e2e` is ignored and run by no stage). Evidence is indirect: Part A's diff is reviewed line by line, Part B is byte-identical | review of commit A; O-11 (owner, by hand) |
| U-7 | `--render-ipc-dialog` writes the same image as at BASE | **not verified** (not run; the branch exists in debug builds only). By reading: same texts, passed as arguments | review of commit A against 4.5 |
| U-8 | The slots of the registry are dropped at thread exit without a difference that matters (five statics had five independent destructors; one struct drops its fields in declaration order: `quit`, `launch`, `sink`, `dock_windows`, `dock_target`) | **by reading only**: the main thread's thread-locals are not relied on to be dropped at process exit, and no slot's `Drop` reads another slot. After the registry's destructor starts, any `registry::with` panics for every slot (BASE: per static); no slot value's Drop calls the registry (QuitHook, State, Sink, Retained<Target> have no such Drop), so no path reaches it. Not observed at run time | review of commit A against 4.1 |
| U-9 | Log lines of the moved code are byte-identical | **by reading**: the format prints the target (`logging.rs:160-175`) and every call names its BASE target (gate G7 `16 16`, plus the link warning). Not observed at run time. Panic locations and `tracing`'s `module_path` / `file` metadata now name `crates/inkterm-macos`; the log line prints neither | review of commit A against 4.2 |
| U-10 | The step costs nothing noticeable at run time | **not verified** (no measurement, D-R8-29; no bench stage runs, D-R8-25) | nothing in this step |
| U-11 | `git apply --check` of Part B on the tree at commit A, both manifests, the staging lines of 13.1 and 13.2 and the status blocks S-A and S-B, in the repository | **proven (spike)** on clean copies (round trip of section 5; the name lists, `5` deletions, `7` additions and `5` exact renames between the spike's commits); Part A's `git apply --check` also on the repository itself. The lines of S-A and S-B that name `docs/specs` files were not printed by a spike | the apply blocks; 13.1, 13.2 |
| U-12 | The `deny`, `ci-meta`, `net-guard`, `single-pane-guard` stages accept the new crate; `ci-selftest`, `fuzz-check`, `wanderer-hook-guard` are not disturbed | **partly proven (spike)** on the tree at commit B: `scripts/ci/meta.sh` rc=0, `cargo deny --offline check licenses bans sources` ok, `just net-guard` ok, `just single-pane-guard` ok. `ci-selftest`, `fuzz-check` and `wanderer-hook-guard` not run | AC-10 |
| U-13 | A stage-list run of `just ci full` with the 23 names writes `subset=1`, 23 stage lines and the `logs` line AC-11 reads | **sourced**: step 7's heavy block was this command (header in 1.5); not run for this step | AC-10, AC-11 |
| U-14 | `target/r2-list.sh` labels the crate's tests `inkterm-macos` and lists them only in the `default` listing | **read** in the script and seen for `inkterm-core` in step 7's listings; not run | AC-6 |
| U-15 | The second command of section 9 prints `2` at BASE | **computed** (spike: `2` on the tree at commit A, which adds no crate; `0` at commit B) | AC-0 item 7 |
| U-16 | The release binary's 8 `INKTERM_*` names are those of BASE | **proven (spike)** between release builds of the copies of BASE and commit B | AC-0 item 3, AC-9 |

## 16. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| A slot of the registry is borrowed differently from its static (a borrow held across a call that re-enters) | A panic inside an AppKit callback: the Dock menu, an Apple Event or the quit event aborts the app | Each slot keeps its own `RefCell` and every borrow site is BASE's (4.1); commit A's diff of `apple_events.rs` and `dock.rs` is 45/43 and 36/35 lines and is reviewed line by line; 3 registry tests; U-6, O-11 |
| A log target was mistyped | A log line changes its target; a filter on it misses | Gate G7 counts 16 calls and 16 named targets of the three allowed values |
| The new crate enables a feature for the whole binary | Different third-party code in the app | Gate `FT` (D-R8-14) |
| The new crate breaks a ci stage that inspects the workspace (`deny`, `ci-meta`, guards) | The heavy block stops | U-12 (four of them ran in the spike); H-STOP |
| `Cargo.lock` drifts beyond the 14 lines | Another dependency version in the build | The patch is the text; AC-7 pins `14 0 Cargo.lock`; every cargo command carries `--locked --offline` |
| Code unused only in a release build | A warning in the shipped build, or dead code | AC-9 gates release warnings (D-R8-30) |
| The patch files are lost or altered before the build | A part cannot be applied, or a different text is applied | P-3 checks the four sha256 values; the manifests are checked after each apply; second copy (D-R8-33) |
| Collision with the session-server work | WP-SS breaks | No file of those crates is edited; section 8, AC-12 |
| A concurrent cargo build by another agent | Lock waits, half-built artifacts read by a gate | P-8; stop and report |
| The moved AppKit paths are driven by no automatic stage | A regression there would be seen only by the owner | Byte-identical move (AC-7); line-by-line review of commit A; the by-hand list of O-11 at the next install |
| A test disturbs the owner's running Inkterm | Lost work | Tests run only through `just ci` (isolated state) and `cargo test` (no app); the ignored test that flips the real secure-input switch is never run (no `--ignored`); live-app listing before and after every part; no signal by name (19.1) |
| The `e2e-sound` stage flakes on the real audio device | A false stop | The rerun rule of AC-10 (D-R8-27) |

## 17. Results

Filled in section 11 row 10, after row 9 passed, by the developer from the named files only, and
committed as commit D (13.4, D-R8-35). Every angle-bracket placeholder below is replaced, no
other text is typed; the fixed lines (the `Migration row 8` line and the closing paragraph of
R8-REC-1) stay as written. The two headings below are unique in this file.

### R8-REC-1 Commits and counts

BASE `8be5c95`; commit A `<commit A>`; commit B `<commit B>`; commit C `<commit C or none>`.

| Listing | BASE | Commit A | Commit B |
|---|---|---|---|
| default | 1848/50 | <a default> | <b default> |
| e2e | 743/57 | <a e2e> | <b e2e> |
| soak | 643/3 | <a soak> | <b soak> |

| `unsafe` tokens (files/tokens) | BASE | Commit A | Commit B |
|---|---|---|---|
| workspace (`crates`) | 33/295 | <a workspace> | <b workspace> |
| `crates/inkterm-app/src` | 24/261 | <a app> | <b app> |
| `crates/inkterm-macos` | 0/0 | 0/0 | <b macos> |

Heavy block header: `<line 1 of target/r8-b-artifacts/ci-full-last.txt>`; loadavg and cores
`<the two lines of target/r8-b-artifacts/loadavg-ci-full.txt, joined by one blank>`. Bench
stages: not run (D-R8-25).

Migration row 8: slice 8a done; slices 8b, 8c, 8d, 8e deferred (D-R8-1).

(each listing cell is tests/ignored: tests = `wc -l target/r8-SIDE-artifacts/list-NAME.txt | awk '{print $1}'`,
ignored = `wc -l target/r8-SIDE-artifacts/ign-NAME.txt | awk '{print $1}'`, with SIDE `a`, `b`
for the columns Commit A, Commit B and NAME `default`, `e2e`, `soak` for the rows. Each
`unsafe` cell is files/tokens with the blank of the output replaced by a slash: workspace =
`awk '{s+=$1} END {print NR, s}' target/r8-unsafe-SIDE.txt`, app =
`grep ' crates/inkterm-app/src/' target/r8-unsafe-SIDE.txt | awk '{s+=$1} END {print NR, s}'`,
crate = `grep ' crates/inkterm-macos/' target/r8-unsafe-b.txt | awk '{s+=$1} END {print NR, s}'`.
Commit A: `git rev-parse --short "$(cat target/r8-commit-a.txt)"`. Commit B:
`git log --format=%h --grep='^refactor: step 8 part B' -1`. Commit C:
`git log --format=%h --grep='^fix: step 8' -1`, or the word `none` when that prints nothing.
This paragraph stays as written.)

### R8-REC-2 Rulings of the run

(Rulings made during the run only; rulings made before the build are in section 14.)

<the R8-S line of AC-10, with its run ids>

<one line per coordinator ruling made during the run, in the form "R8-Hn, date, coordinator: text"; or the single word none>

## 18. Rollback

Parts A and B are one commit each, and an H-STOP fix is commit C or an amend of B. **There is
no data, file-format or state migration**: no file the app writes or reads changes, no setting,
no hook; the shipped app (`/Applications/Inkterm.app`) is not built, replaced or signalled by
any step. Commit D changes this spec only.

- **Triggers:** an AC count that differs; a non-empty diff of section 8 item 1; a ci stage whose
  status or test counts differ from BASE's (with the `e2e-sound` rule of AC-10); an `arch_rules`
  failure; an `unsafe` count that differs; any behaviour report from the owner (a Dock menu
  that misses a window or does not raise it, a Dock click that does not reopen or unminimise,
  a folder or file opened from Finder that does not arrive, Quit from the Dock that does not
  ask about a running program, a missing alert or paste sheet, Secure Keyboard Entry that does
  not toggle, a changed log line).
- **Before a commit:** the developer does not restore anything on his own; he reports the state
  and the coordinator decides.
- **After commit B:** `git revert --no-edit <commit B>` moves the five files back into the app,
  removes `crates/inkterm-macos` and restores `Cargo.toml`, `Cargo.lock` and the docs; Part A
  stays (its seams work in both forms); about 2 minutes plus one rebuild. After commit D:
  revert D, then C when it exists, then B. Commit A is reverted only if the registry or the
  seams themselves are unwanted (`git revert --no-edit <commit A>` after B's revert). A revert
  is a new commit: the developer only proposes the exact command; it runs after a fresh owner
  approval relayed by the coordinator.
- **Verify the rollback of B:** `GN8` (section 12) prints the lines of AC-4 (the 11 lines of
  AC-0 item 4 with `G2 34`, `G4 5`, `G5 0`, `G6 17 0`, `G7 16 16`, `G10 0 1 1 0`);
  `test ! -e crates/inkterm-macos && echo ok` prints `ok`; the eight `RT8` lines of AC-3 print
  their texts; the second command of section 9 prints `2`;
  `UN8 crates | awk '{s+=$1} END {print NR, s}'` prints `33 293`; `just ci fast` gives
  `test-unit ... passed=1166`.

## 19. Constraints for the implementer

### 19.1 The live app (D-R8-37)

- The live app is **any process whose executable path is under `/Applications/Inkterm.app`**.
  It, its config (`~/.config/inkterm/`, `inkterm.toml` among it), its state
  (`~/Library/Application Support/Inkterm/`, the session file among it), its socket, its logs
  and `$(getconf DARWIN_USER_TEMP_DIR)inkterm-<uid>/` are hands-off: not written, not signalled,
  not opened, not read beyond the listing below. No pid is assumed anywhere. **`session.json`
  of the owner is never opened, copied or listed.**
- Listing, taken when no test of ours runs (`<name>` is `before`, `after-1`, `after-2`,
  `after-3`, `after-4`, as section 11 says):
  ```bash
  { for p in $(pgrep -x inkterm); do printf '%s %s\n' "$p" "$(ps -o comm= -p "$p")"; done; ls -l "$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/" 2>/dev/null; } > target/r8-liveapp-<name>.txt
  cmp target/r8-liveapp-before.txt target/r8-liveapp-after-<n>.txt
  ```
  A difference: stop and report; nothing is "fixed". (If the owner restarts the app during the
  work the pid line differs: that is reported, and the coordinator rules a new `before`.)
- No `pkill`, `killall` or `kill` by name. `kill <pid>` only for a pid whose
  `ps -o comm= -p <pid>` path is under this repository's `target/`, and only on a coordinator
  ruling. **Never a pid whose path is under `/Applications`.**
- Not run in step 8: `cargo run`, `just run`, `just bundle`, `just dist`, `just bench` (bare or
  with arguments), `just soak`, `just latency-owner`, `tests/tools/baseline.sh`,
  `tests/tools/bench.sh`, any `inkterm` binary by hand with any argument (`--ui-selftest` and
  `--render-ipc-dialog` among them; the release binaries of AC-0 and AC-9 are built and read
  with `strings`, never started), `just ci full` without the 23 stage names of AC-10 (that form
  would run the bench stages), and any `cargo test` with `--ignored` or `--include-ignored`
  (the ignored test `secure_input::tests::system_switch_round_trip` flips the real system
  switch).
- App starts happen only through `just ci ...` (isolated state and configuration). The tests of
  4.1 and the crate's tests start no app and no window.

### 19.2 Repository rules

- Only the commits of section 13; no push, no stash, no `git worktree`, no `--no-verify`, no
  `CI_SKIP`.
- Exactly one new crate, `crates/inkterm-macos`, with the dependencies of 5.1; no third-party
  dependency is added to the workspace; `Cargo.lock` changes by exactly the 14 lines of the
  patch; no tool install; no `cargo update`.
- Only the files of section 0 are written in the repository; scratch only under `target/`
  (names `r8-*`). `target/r8-base-keep/` is read only: the developer never writes or deletes a
  file in it.
- No test is marked `#[ignore]`; no `std::env::temp_dir()` call is added (the patches add none).
- The only files created in the repository are the 2 new files of list A and the 7 of list B;
  the only files deleted are the 5 moved files of list B.
- Nothing under `scripts/`, `tests/`, `.github/` or the `justfile` is edited.
- No commit message, file or hand-off carries an AI attribution of any kind.

### 19.3 STOP rule (D-R8-38)

The developer stops, changes nothing further and reports to the coordinator (what was run, the
exact output, the state of the tree) when:

- a precondition fails;
- a command prints something other than its expected output and the spec names no next action;
- a patch does not apply, a manifest line is not `OK`, or a sha256 of P-3 differs;
- the compiler reports any error or warning on the patched tree;
- `clippy` or `rustfmt` asks for any change (the patches are clean in the spike);
- an existing test or an `arch_rules` rule fails;
- anything requires a choice between two ways of doing it.

A stop is never resolved by the developer's own judgement, by a re-run "to see" (the two
`e2e-sound` reruns of AC-10 are the only reruns, and they are prescribed), by editing an
expectation or a rule, or by editing a file outside section 0. The coordinator's ruling is
written into section 14 as a new D-R8 id before the work continues.

## 20. Definition of done

- AC-0..AC-14 met; the outputs are in the hand-offs of Parts A and B and the final-block report
  of section 11 row 9; section 17 filled and committed as commit D (AC-13).
- The crate `inkterm-macos` exists, is a workspace member, depends on no Inkterm crate, and
  `arch_rules` R-F3 is active for it and passes (21 tests, no `R-F3 inactive` note).
- `inkterm_macos::{apple_events, dock, macos, secure_input}` and the private registry hold the
  five modules; the app holds none of them (G4 `0`) and reaches them only through the crate
  (G2 `0`, G3 `30`); their 28 tests run by `cargo test -p inkterm-macos`.
- The five moved files are byte for byte their text at commit A (AC-7).
- `unsafe` accounting: workspace 293 (BASE 295), app 204 (BASE 261), crate 55; the app has 16
  `thread_local!` blocks (BASE 19), the crate 1.
- The app's build enables the same features of the `objc2` family, `block2`, `libc` and
  `tracing` as at BASE (`FT`); the release build has no warning and the same 8 `INKTERM_*`
  names.
- The heavy block ran every non-bench stage of `ci full` once on the final tree with BASE's
  statuses and counts (`test` 1806; `e2e-sound` by the rule of AC-10); no bench stage ran.
- Independent review of each commit's diff against this spec says PASS; the commits as in
  section 13 (A, B, D, and C only after an H-STOP ruling), each made by the coordinator after
  its review PASS, none with an attribution trailer.
- Every path of `U` byte-identical to BASE, the session-server crates and
  `docs/specs/session-server.md` among them.
- The live-app listing is identical before and after.
- **Not done by this slice, by decision:** slices 8b-8e of row 8 (204 `unsafe` tokens and 16
  `thread_local!` blocks stay in the app; D-R8-1, D-R8-5); the two known bugs (D-R8-44); the
  by-hand check of the AppKit entry points (D-R8-46, O-11).

---

## 21. Items raised for the coordinator (all closed)

All twelve items are closed (D-R8-47..D-R8-52; D-R8-53 records where the pre-build rulings
live); each recommendation was accepted as written and the ruling is recorded in section 14
(P-7). Items that touch what the owner sees are marked
**(user-visible)**.

| # | Item | Recommendation | Closed by |
|---|---|---|---|
| O-1 | **Row 8 stays open after this step.** 8a moves 55 of the app's 261 `unsafe` tokens and removes 2; 204 tokens and 16 `thread_local!` blocks stay in the app. Proposed order of the follow-ups, each its own spec: 8b `a11y` + `tab_editor` + `responder` (24), 8c `hotkey_panel` + the Carbon externs of `hotkey` (32), 8d the settings window views (119; needs seams to `inkterm_render::text::bundled_family`, `inkterm_audio::Pack`, the perf counters and the `e2e-hooks` code in them), 8e the rest and `deny(unsafe_code)` on the app (29, among them 9 tokens of `libc` calls in `close.rs`, `ipc.rs`, `layout/session.rs`, `soak.rs` that are not AppKit and need a ruling of their own) | Accept slice 8a as step 8's scope and record the row as "slice 8a done; 8b-8e deferred", as rows 3 to 7 were. Rule the order when 8b is requested | **closed:** D-R8-47 |
| O-2 | **The registry's shape.** 8a builds a struct of named slots in one `thread_local!`, each slot its own `RefCell` (D-R8-4). Alternatives not taken: a type-keyed map (any module registers any type; lookups can fail at run time), or a global gated by `MainThreadMarker` (a compile-time proof of the main thread, but every accessor changes signature and off-main-thread access changes from "sees an empty registry" to "cannot compile or panics") | Keep the struct of slots: it is the only form that leaves the borrow and thread behaviour of callback code exactly as at BASE, and that code has no automatic test (U-6). Revisit the `MainThreadMarker` form in 8e, when all slots are in the crate | **closed:** D-R8-48 |
| O-3 | **Log targets stay `inkterm::<module>`** although the code now lives in the crate `inkterm_macos` (D-R8-6). The alternative, targets `inkterm_macos::<module>`, passes the app's filter too but changes 16 log lines | Keep (no visible change in this step). If the owner prefers crate-true targets, change them in one later commit of their own | **closed:** D-R8-48 |
| O-4 | **The module name `inkterm_macos::macos`** stutters. Renaming it (for example to `sys` or `appkit`) would change 4 test names, the `audit_b_tests.rs` path and about 20 call sites | Accept for 8a; rename, if wanted, in the slice that splits the module (its process and host-name calls are `libc`, not AppKit) | **closed:** D-R8-48 |
| O-5 | **`libc` process calls moved with `macos.rs`** (`proc_pidpath`, the process cwd, `gethostname`, `geteuid`): they are platform code but not AppKit, so the crate depends on `libc`. R-F3 does not forbid it | Accept; they are macOS-only system calls and belong on the platform side | **closed:** D-R8-49 |
| O-6 | **Secure Keyboard Entry is Carbon, not AppKit**, and it moved; the hotkey module's other Carbon externs (5 tokens) stay in the app until 8c. After 8a Carbon declarations exist in two crates | Accept until 8c | **closed:** D-R8-49 |
| O-7 | **Bug 1 (user-visible, not fixed): a double click on a tab label zooms the window.** winit 0.30.13's view class does not override `mouseDownCanMoveWindow`, so AppKit treats the tab bar as title-bar drag area (`win/mod.rs`, about lines 826-827, is where the app configures the title bar). Is the registry the natural home? **Yes, for the state.** The fix would be a new module of `inkterm-macos` that adds `mouseDownCanMoveWindow` to winit's view class at run time (the way `dock.rs` adds its two methods to winit's delegate) and answers from a registry slot holding the tab-bar rectangles per window. The fix is neither designed nor verified here | Fix after the refactor steps, as its own spec, in `inkterm-macos`. Not in step 8 | **closed:** D-R8-50 |
| O-8 | **Bug 2 (user-visible, not fixed): Window > Rename Tab does nothing.** `begin_tab_rename` (`win/tabbar.rs`, about line 181) returns `false` without a log line when it finds no cell or no view. Is the registry the natural home? **No.** The failure is in the app's window code (`win/tabbar.rs` and the tab editor), not in callback state; its root cause is NOT VERIFIED. `tab_editor.rs` moves in slice 8b | Fix in the app after the refactor steps, with a log line on the `false` path first so that the cause can be read. Not in step 8, and not blocked by 8b | **closed:** D-R8-50 |
| O-9 | **Docs not updated:** `docs/specs/target-architecture.md` (the crate map still says `inkterm-macos` is new and "only `inkterm-types`"; `arch_rules` R-F3 also allows `inkterm-config`), `docs/STACK.md` (about lines 883, 962), `docs/SECURITY-AUDIT.md` (about lines 129, 263), `docs/DEVIATIONS.md` (about line 119), a comment in `crates/inkterm-app/Cargo.toml` (line 53) that names the app as the home of all `objc2` use, and the vault page | A docs follow-up after commit B (as D-R7-40) | **closed:** D-R8-51 |
| O-10 | **The `unsafe` count falls by 2 through removal:** `hotkey.rs` had its own declaration of `IsSecureEventInputEnabled`; Part A deletes it in favour of the one in `secure_input.rs` (D-R8-7). This is the only production logic Part A touches beyond mechanical seams | Accept: same Carbon function, same comparison | **closed:** D-R8-49 |
| O-11 | **(user-visible risk) The AppKit entry points of the moved code have no automatic test** (U-6). Proposed by-hand list for the owner at the next install of a build that contains commit B: the Dock menu lists the open windows and raises the chosen one; a Dock click with all windows minimised brings one back; `open -a Inkterm <dir>` and the Finder service open a tab in that folder; Quit from the Dock menu with a running program asks first; the close alert and the paste sheet appear; Edit > Secure Keyboard Entry toggles and survives a restart | Accept as a note for the owner; it cannot be a gate of this step because a developer build may not run next to the live app. The coordinator relays the list with the step's report | **closed:** D-R8-52 |
| O-12 | **An extra real-AppKit check exists but is outside `just ci`:** the ignored test `ui_selftest_e2e` starts the debug binary with `--ui-selftest`, which opens the paste sheet (moved code) and exits before the command line is parsed and before the single-instance claim (`lib.rs:120-123`), so it should not touch the live app's socket or state. That last statement is by reading only | Do not run it in step 8 (19.1 keeps "app starts only through `just ci`"). If the owner wants more than O-11, rule it as a one-off with the owner at the Mac | **closed:** D-R8-52 |
