# Refactor step 5: the window keeps its panes in a store keyed by `PaneId`, the load/park swap is deleted - implementation specification

Status: **draft 2, reviewed PASS 2026-12-07.** Step 5 of the 13-step migration
(`docs/specs/target-architecture.md`, row 5: "Replace the window's load-and-park pane swapping
with per-pane structs keyed by `PaneId`", gain "removes the wrong-pane trap"; the decision page
of the vault adds the runtime gain "no per-pane `mem::replace` swaps per frame"). The owner
approved step 5 on 2026-12-07 (relayed by the coordinator). Step 3b (hidden-pane atomic, the
events-queued fix in `inkterm-term`), step 4b (the macro settings table) and step 6 and later
are out of scope. Decisions **D-R5-1..D-R5-48** (section 14). Section 21 lists the items raised
for the coordinator: O-1..O-6 are closed by rulings; none is open.

**Owner rule (in force from 2026-12-03): the spec decides everything before the build** (names,
paths, contents, commands, expected numbers); the developer never chooses. A point this spec does
not close is a gap: **the developer stops and reports it** (section 19.3).

Claims marked **(verified)** were checked on 2026-12-07 in `~/Documents/inkterm`, branch
`session-server`, HEAD `1cf5f03` (`docs: step 4 records`), by reading the files cited or by the
read-only command named. **(spike)** = proven on 2026-12-07 in a throw-away copy of `1cf5f03`
(`git archive`, outside the repository, removed afterwards; D-R5-40): both parts were applied
there and `cargo check` (default, `e2e-hooks`, `soak`), `just clippy`, the release build and
the library unit tests ran; no app was started and nothing ran in the repository. **(sourced)** =
taken from the step 4 record (`docs/specs/refactor-step4.md` section 17, `target/r4-b-artifacts/`),
not re-measured. **(computed)** = counted on that tree by a throw-away script over the source
text (a regular-expression call graph, not the compiler); the build is what proves it.
**(unverified)** = not yet run; section 15 collects those. Line numbers are of that tree; **the
quoted anchor text is normative, the line number is a hint**. An anchor that is not found exactly
as often as stated is a gap (stop and report).

All Rust text in this spec is normative up to what `cargo fmt --all` changes (D-R5-31): the
developer types it as written, runs `cargo fmt --all`, and keeps the formatter's result.

---

## 0. Parts, files and order

| Part | What | Files written |
|---|---|---|
| A | Preparation on BASE: three source-text tests stop depending on byte offsets and on the spelling `self.pane`. **No behaviour change, no production line changed** | `crates/inkterm-app/src/sound.rs` (test module, numstat 3/2), `crates/inkterm-app/src/sidebar_keys.rs` (test module, numstat 3/4), `docs/specs/refactor-step5.md` (this spec) |
| B | The change: `Panes` (the per-pane store), `Win.panes` instead of `Win.pane` / `loaded` / `parked` / `geo` / `skin`, an explicit pane id `pn` for the 63 methods of 5.4, `load` / `with_pane` / `Restore` / `in_pane` deleted, 8 unit tests of the store, one `docs/MAP.md` line | the 31 source files of the list below, `docs/MAP.md`; plus `docs/specs/refactor-step5.md` only when a D-R5 ruling was recorded after commit A |

The 31 source files of Part B (computed; D-R5-30), all under `crates/inkterm-app/src/`:

```
act/app.rs act/edit.rs act/mod.rs act/scroll.rs act/shell.rs act/view.rs app.rs notify.rs
win/banner.rs win/config.rs win/events.rs win/fall.rs win/fall_e2e.rs win/frame.rs win/ime.rs
win/input.rs win/lamp_e2e.rs win/mark.rs win/mod.rs win/panes.rs win/quickbar.rs
win/shell_e2e.rs win/sidebar.rs win/sidebar_e2e.rs win/sidebar_focus.rs win/sidebar_glue.rs
win/sidebar_input.rs win/sidebar_menu.rs win/sidebar_rename.rs win/tabbar.rs win/wanderer.rs
```

No file is created, renamed or deleted in the repository by any part.

Order (D-R5-23, the owner's rule of D-R3-83): preconditions, AC-0 capture; Part A, its fast
gates, review, commit A; Part B on the tree at commit A, its fast gates, review, commit B; then
every heavy gate once on the final tree (step 9: `caffeinate -dimsu just ci full` once, AC-10,
the wake and key checks of AC-11, the session-server check of AC-12); then the record of
section 17 as commit D (records only). Step 5 measures nothing beyond the gates of section 12
(D-R5-39).

Both parts are applied from patch files, not typed (D-R5-40): `target/r5-base-keep/r5-part-a.patch`
and `target/r5-base-keep/r5-part-b.patch`, with one sha256 manifest each
(`r5-part-a.sha256`, `r5-part-b.sha256`) that lists every file the part writes. Sections 4 and 5
describe the contents of the patches for the reviewer; the patches are the normative text.

Not touched by any part (the list `U` of section 8): `crates/inkterm-term`,
`crates/inkterm-mux`, `crates/inkterm-mux-proto`, `crates/inkterm-render`,
`crates/inkterm-workspace`, `crates/inkterm-input`, `crates/inkterm-audio`,
`crates/inkterm-config`, `crates/inkterm-app/Cargo.toml`, `crates/inkterm-app/tests`,
`crates/inkterm-app/proptest-regressions`, every file of `crates/inkterm-app/src` that is not
named above (among them `pane.rs`, `layout/`, `settings/`, `config_bridge.rs`, `cli.rs`,
`lib.rs`, `arch_rules.rs`, `win/key_e2e.rs`, `win/wake_e2e.rs`), `fuzz`, `Cargo.toml`,
`Cargo.lock`, `clippy.toml`, `rustfmt.toml`, `justfile`, `scripts`, `tests/tools`,
`ARCHITECTURE.md`, `docs/specs/session-server.md`, `docs/specs/target-architecture.md`,
`docs/specs/settings-window.md`, `docs/audit`, `docs/PERF.md`, `.github`,
`.config/nextest.toml`.

---

## 1. Facts this spec builds on

### 1.1 The load/park mechanism today (verified)

- `Win` holds one pane in working fields and the others in a map:
  `pub(crate) pane: Pane`, `pub(crate) loaded: PaneId`,
  `pub(crate) parked: HashMap<PaneId, Slot>` (`win/mod.rs:334-336`),
  `pub(crate) geo: Geometry` (`win/mod.rs:384`), `pub(crate) skin: Skin` (`win/mod.rs:401`).
  `Slot` is `{ pane: Pane, geo: Geometry, skin: Skin }` (`win/panes.rs:43-47`).
- `Win::load(id)` swaps a parked pane into the working fields with three `std::mem::replace`
  calls and parks the old one (`win/panes.rs:162-176`). `Win::with_pane(id, f)` loads `id`,
  runs `f` and loads the previous pane again through the drop guard `Restore`
  (`win/panes.rs:89-97`, `180-188`).
- The module header states the rule the trap comes from: "The per-pane code of the single-pane
  days (`self.pane`, `self.geo`, `self.skin`) keeps working on the **loaded** pane. Outside
  [`Win::with_pane`] the loaded pane is the focused one" (`win/panes.rs:4-6`). A method that
  reads `self.pane` works on whichever pane happens to be loaded: that is the wrong-pane trap
  of the architecture page (problem 1, `win/mod.rs:325`, `win/panes.rs:163-189` there).
- The macro `content!($s)` is `$s.renderer.add_pane($crate::win::rid($s.loaded))`
  (`win/mod.rs:5-10`); it is used 17 times (16 `content!(self)`, 1 `content!(w)`; counted by
  `grep -rn 'content!(' crates/inkterm-app/src | wc -l`).
- `with_pane` has 12 call sites: `win/fall.rs:40`, `win/frame.rs:482`, `497`, `586`, `602`,
  `849`, `856`, `win/events.rs:55`, `win/panes.rs:277`, `425`, `win/mod.rs:1350`,
  `win/input.rs:818` (inside `in_pane`); `in_pane` has 3 call sites: `win/input.rs:908`,
  `963`, `1028` (`grep -rnE 'with_pane|in_pane\(' crates/inkterm-app/src`).
- `self.load(` is called 6 times: `win/panes.rs:185` (in `with_pane`), `272` (`settle_focus`),
  `582` (`take_tab`), `1052` (`close_pane_id`), `1112` (`close_tab_now`), `1307`
  (`restore_layout`).
- Swaps per frame today: `redraw` runs `with_pane` twice for every visible pane
  (`win/frame.rs:586`, `602`) and `submit_map_jobs` once more (`win/frame.rs:482`). For the
  loaded pane `load` returns at once (`win/panes.rs:163-165`); for every other visible pane
  each `with_pane` is two swaps (in and back) of three `mem::replace` each. A window with one
  visible pane never swaps; a window with `n` visible panes does up to `6 * (n - 1)` swaps per
  frame, each moving a `Pane`, a `Geometry` and a `Skin`.
- `std::mem::replace` under `crates/inkterm-app/src/win`: 9 lines. Five belong to load/park
  (`win/panes.rs:170-172`, `568`, `569`); four are unrelated (`win/config.rs:109`,
  `win/fall_e2e.rs:43`, `win/sidebar_e2e.rs:550`, `win/lamp_e2e.rs:49`).

### 1.2 The accessors that already name a pane (verified)

`win/panes.rs:100-153`: `all_panes()` ("Every pane of the window, loaded one first"),
`all_panes_mut()`, `has_pane(id)`, `pane_ref(id)`, `pane_mut(id)`, `slot_view(id)`,
`slot_geo(id)`, `each_skin(f)`; plus `insert_slot(id, slot)` (`:513`), the free function
`take_slot(slots, id)` (`:83`) and the types `Slot`, `Taken`, `Adopted`. They are used by about
75 call sites that are not pane-bound today (for example `App::pane_wakeup` asks
`w.has_pane(pane)`, `app.rs:1953`, the step 3 wakeup routing). None of their callers depends on
the iteration order beyond "all panes": the callers of `all_panes()` are `pty_list`
(`win/panes.rs:722`), `mark_sync` (`win/mark.rs:244`), the mark deadline (`win/mark.rs:270`,
`281`) and `sync_palette` (`win/mod.rs:1322`); the callers of `all_panes_mut()` set a flag on
every pane (`app.rs:193`, `win/config.rs:123`, `157`, `169`, `246`, `win/input.rs:834`); the
callers of `each_skin` apply one setting to every skin (`win/config.rs:186`, `329`,
`win/mod.rs:1200`, `act/view.rs:64`). No caller takes the first element of an iterator
(`grep -rn 'all_panes()\s*\.next\|all_panes_mut()\s*\.next' crates/inkterm-app/src` prints
nothing).

### 1.3 Who touches the working fields (computed)

A throw-away script read every method of `impl Win` (370 methods in `crates/inkterm-app/src`)
and classified it; the numbers are of the BASE tree:

| Set | Meaning | Count |
|---|---|---|
| direct | the body contains `self.pane`, `self.geo`, `self.skin`, `self.loaded`, `self.parked` or `content!(self)` (the eleven accessors and helpers of 1.2 and `load`, `with_pane`, `in_pane`, `drop_pane` not counted) | 105 |
| pane-bound | "direct", or calls a pane-bound method through `self.` or `Self::` (transitive closure) | 251 |
| roots | methods run inside a `with_pane` / `in_pane` closure: `end_carry`, `mouse_button_in`, `mouse_moved_in`, `occluded_pane_output`, `pane_events`, `set_drawn_cursor`, `update_content`, `wheel_in` | 8 |
| **S** | pane-bound methods reachable from a root: they can run for a pane that is not the focused one | 65 |
| **A** | "direct" methods outside S: they only ever run for the focused pane | 57 |

Counting every match of the pattern `\b(self|w|win|r)\s*\.\s*(pane|geo|skin|loaded|parked)\b`
in `crates/inkterm-app/src` (the command `OLD` of section 12) gives **487** (verified by
running it). 467 of them are in `impl Win` methods; the other 20 are: `app.rs:188`, `190`,
`1161`, `1724`, `1850`, `2416` (6), `win/fall_e2e.rs:46`, `win/shell_e2e.rs:73`,
`win/sidebar_e2e.rs:413`, `win/lamp_e2e.rs:125`, `128`, `129` (6), three in the comment
`win/panes.rs:4`, the test literal `sidebar_keys.rs:539`, and four that are fields of other
types and stay (`sidebar_pty.rs:89`, `102`, `134`: `Rig::pane`; `wanderer.rs:76`: `Ctx::pane`).

No root reaches `load`, `settle_focus`, `with_pane` or `in_pane` (computed): the loaded pane
never changes inside a `with_pane` closure. Free functions that receive the window inside an S
method: `lamp_e2e::moved(self, kind, &stamp)` reads `win.loaded` and `win.skin`
(`win/lamp_e2e.rs:119-131`, called at `win/frame.rs:387`); `fall_e2e::started` and
`mark_e2e::started` read only `win.frames` / `win.mark_frames` (`win/fall_e2e.rs:50-56`,
`win/mark.rs:567-577`).

The geometry of a pane is written in two places only: `w.geo = geo;` (`win/panes.rs:433`,
`apply_relayout`) and `self.geo = slot.geo;` (`win/panes.rs:676`, `restore_only_tab`)
(`grep -rn '\.geo\s*=[^=]' crates/inkterm-app/src`).

### 1.4 Facts the store design uses (verified)

- Pane, tab and window ids come from one process-wide counter and never repeat
  (`layout/model.rs:25-31`); a restored layout gets fresh ids (`layout/session.rs:227`).
- `tombstone_pane()` builds a pane around `Terminal::headless` (1 x 1, no child process, no
  thread; `win/panes.rs:67-80`, `crates/inkterm-term/src/terminal.rs:272-278`); the test
  `the_tombstone_has_no_child_process_or_pty` pins that (`win/panes.rs:1333-1337`).
- `Geometry` is `Copy` (`crates/inkterm-render/src/model/geometry.rs:84`); `Skin::new()` takes
  no argument (`crates/inkterm-render/src/skin.rs:228`, used at `win/panes.rs:236`).
- Lints: `unwrap_used` and `expect_used` warn in the whole workspace, `clippy::pedantic` is on
  (`Cargo.toml:80-85`), and `just clippy` runs with `-D warnings` over the default, `soak` and
  `e2e-hooks` builds (`justfile:82-85`). The store therefore has no `unwrap`, `expect` or panic
  in non-test code.
- `rustfmt.toml`: `edition = "2024"`, `max_width = 100`.
- `PaneId` is imported in `win/events.rs`, `win/input.rs`, `win/mark.rs`, `win/mod.rs`,
  `win/panes.rs`, `win/sidebar.rs`, `win/sidebar_glue.rs`, `win/sidebar_input.rs`,
  `win/sidebar_rename.rs` and inside the debug `mod imp` of `win/lamp_e2e.rs:16`; it is **not**
  imported in `act/app.rs`, `act/edit.rs`, `notify.rs`, `win/fall.rs`, `win/frame.rs`,
  `win/ime.rs`, `win/sidebar_focus.rs` (`win/frame.rs:439` already writes
  `crate::layout::tree::PaneId` in full).

### 1.5 Source-text tests that read the files Part B rewrites (verified)

| Test | What it reads | Effect of the rewrite |
|---|---|---|
| `sound::tests::mech_call_is_first_in_win_key` (`sound.rs:1113-1167`) | the first 4000 bytes of `Win::key` (`&src[start..start + 4000]`, `sound.rs:1116`); its last needle `self.bindings` sits at byte 3920 of that text | 8 `self.pane` before the needle grow by at least 15 bytes each: the needle leaves the window and the test panics. `Win::key` is 8220 bytes long and ends at the first `"\n    }\n"` after its start; every needle is inside it. A second effect (spike): the needle `consumed.release(` disappears, because rustfmt breaks the longer line `self.panes.active().pane.consumed.release(` before `.release(`; the text `.release(` occurs once in `Win::key` before and after Part B, after the `mech_event` call |
| `sidebar_keys::tests::focus_mode_ends_with_the_expanded_sidebar` (`sidebar_keys.rs:527-542`) | the literal `if self.pane.carry.held() && !mods.super_key()` in `win/input.rs` (`:328`) and the literal `sidebar_focus_validate()` within 600 bytes of `pub(crate) fn sidebar_changed` in `win/sidebar_glue.rs` | both literals change (`self.panes.active().pane.carry.held()`, possibly wrapped by rustfmt; `sidebar_focus_validate(pn)`). The comment line `// shortcuts are classified below.` (`win/input.rs:327`, once in the file) is directly above the condition and is not edited by Part B |
| `sidebar_keys::tests::the_ime_entry_points_are_gated_by_focus_mode` (`sidebar_keys.rs:565-577`) | 600 bytes after `fn ime_preedit_sel(` and `fn ime_commit(` in `win/ime.rs`; the needle `sidebar_focus_active()` is at bytes 186 and 227 | unaffected (both methods are in set A; the text before the needle does not change) |
| `audit_b_tests::bug_b_002_window_title_falls_back_to_process_and_cwd` (`audit_b_tests.rs:464-471`) | the body of `fn refresh_title` up to the first `"\n    }\n"` | unaffected (searches by name, no offset) |
| `audit_b_tests` `UI_SOURCES` and `bug_b_014` (`audit_b_tests.rs:361-385`, `499-511`), `fall::tests` (`fall.rs:696-699`), `win/sidebar_glue.rs:847-860` | substring searches for names that Part B does not touch | unaffected |

### 1.6 Behaviour that exists today and must survive, including four quirks (verified)

Inside the event path of a pane that is not the focused one (`process_pane_events` ->
`with_pane(id, ..)` -> `pane_events`, `win/events.rs:53-55`; that pane may sit in a background
tab), four window-level reads go to the **event pane** because it is the loaded one:

- **Q-1** `sidebar_view_input` takes scale, cell size, padding and window size from
  `self.geo` (`win/sidebar_glue.rs:272-279`). A relayout gives fresh geometry only to the panes
  of the active tab (`layout/model.rs:303-334`), so for an event of a background-tab pane the
  sidebar's view input is built from that pane's last geometry.
- **Q-2** `mark_layout` uses `self.pane.title` / `auto_title` as the window title that the mark
  must avoid (`win/mark.rs:195-197`): the event pane's title, not the focused pane's.
- **Q-3** `focus_mode_redraw` sets `self.pane.snapshot_due` and redraws the cursor of the
  loaded pane (`win/sidebar_focus.rs:131-136`): reached from `sidebar_status` ->
  `sidebar_changed` -> `sidebar_focus_validate` -> `sidebar_leave_focus`, it acts on the event
  pane.
- **Q-4** A notice shown from the event path (`command_finished` -> `show_notice`, or the
  clipboard arms of `pane_events`) is stored in the event pane's `notice`
  (`win/mod.rs:1258-1266`) and drawn on that pane.

Step 5 keeps all four exactly (D-R5-16); what to do about Q-1..Q-3 is left to the follow-up step 5b (D-R5-41).

### 1.7 Counts at BASE (sourced: step 4 record R4-REC-1, `target/r4-b-artifacts/`)

BASE is `1cf5f03`. `git diff --name-only fba45f2 1cf5f03` prints only
`docs/specs/refactor-step4.md` (verified), so the artifacts of step 4's final block, taken on
`fba45f2`, describe BASE's code.

| Item | Value | Source |
|---|---|---|
| listings (tests/ignored) | default 1833/50, e2e 784/57, soak 684/3 | `wc -l` of `target/r4-b-artifacts/list-*.txt`, `ign-*.txt` (verified) |
| `ci fast` | `stage test-unit PASS ... passed=1148 failed=0 ignored=4 runner=nextest` | `target/r4-b-artifacts/ci-fast-last.txt` |
| `ci full` header | `ci full FAIL run=20261207T092212Z-66025 sha=fba45f2 dirty=1 t=1817s pass=26 fail=1 skip=2` | `target/r4-b-artifacts/ci-full-last.txt` line 1 |
| stages | 29; all `PASS` except `e2e-hotkey SKIP`, `bench-wanderer FAIL`, `bench-stroke-gpu SKIP` | same file |
| `test` | `passed=1788 failed=0 ignored=50` | same file |
| `wanderer-hook-guard` | `passed=14` | same file |
| `e2e-wake` | `passed=2`; log: `wake e2e: window=busy wakes=103`, `window=idle wakes=0`, `key e2e: focused_marks=2 other_marks=0`, no `key e2e: error=` | same file; `target/ci/20261207T092212Z-66025/e2e-wake.log` (verified) |
| `bench` | `mem=146.0MB p50=21.03ms p99=25.82ms p999=31.29ms` | same file |
| `bench-wanderer FAIL` | absolute-number gate, ruled NOT VERIFIED in step 4 (R4-REC-2) | `docs/specs/refactor-step4.md` section 17 |
| session-server tests | 5 `test result` lines | `target/r4-b-artifacts/ss-tests.txt` |
| `arch_rules` | 21 tests | `docs/specs/refactor-step4.md` section 9 |
| logical cores | 10 | `/usr/sbin/sysctl -n hw.logicalcpu` (verified) |

### 1.8 The load rule, quoted (D-R0-26a, `docs/specs/refactor-step0.md` 2.1)

The Mac is always loaded. No step waits for a quiet machine. Every run records `load1` and the
core count; an A/B comparison runs both sides in one session, interleaved, and is judged on
medians; absolute-number gates (the five bench stages) are recorded as NOT VERIFIED and never
block; every long run is wrapped in `caffeinate -dimsu`; no bench run is started in the evening
for the night or left running with the screen locked.

---

## 2. Goal

1. `Win` keeps every pane of the window in one store, `Panes`, keyed by `PaneId`; each pane
   has its own `Slot` (`pane`, `geo`, `skin`) for as long as the window holds it. The working
   fields `Win.pane`, `Win.geo`, `Win.skin`, `Win.loaded` and the map `Win.parked` are gone.
2. No pane is swapped to be worked on: `load`, `with_pane`, the guard `Restore` and `in_pane`
   are deleted; the five load/park `mem::replace` lines of 1.1 are gone. Code that works on one
   pane names it: the 63 methods of 5.4 take the pane id as the parameter `pn`.
3. The wrong-pane trap is closed by construction: there is no implicit "current pane" a method
   can read by accident. The one remaining notion is the **active** pane (the pane with the
   keys), and reading it is explicit (`self.panes.active()`, `self.panes.active_id()`).
4. User-visible behaviour is identical, including Q-1..Q-4 of 1.6. The only differences are
   ones nobody can observe: no per-frame moves of pane state (1.1), one more headless
   terminal per window (the store's inert slot, D-R5-4), and the drop order of a window's
   skins (D-R5-5).

## 3. Scope and non-goals

In scope: the store and its unit tests; the mechanical rewrite of the 31 files; the two test
edits of Part A; one line of `docs/MAP.md`.

Not in scope (each is in section 21 when the architecture pages name it):

- `inkterm-core` and "per-pane UI state keyed by `PaneId`" inside it (row 7).
- One tab model (row 6); the layout model, the sidebar and `Pane` itself (`pane.rs`) are not
  edited.
- Step 3b and step 4b.
- Any fix of Q-1..Q-4, any change to which pane a notice, a title or a sidebar input comes
  from.
- Renaming or re-signing the accessors of 1.2; changing `Slot`, `Taken`, `Adopted`.
- Any change in `inkterm-term`, `inkterm-render` or another crate.

---

## 4. Part A: the source-text tests stop depending on the old spelling (no behaviour change)

Part A runs on BASE code. It edits two test functions and one test helper so that they keep
testing what they test today and still find their text after Part B (1.5). It is applied from
its patch (sha256 in P-3), never typed:

```bash
git apply --check target/r5-base-keep/r5-part-a.patch; echo "rc=$?"         # rc=0
git apply target/r5-base-keep/r5-part-a.patch; echo "rc=$?"                 # rc=0
shasum -a 256 -c target/r5-base-keep/r5-part-a.sha256 | grep -vc ': OK$'    # 0 (both files are byte for byte the spike's)
cargo fmt --all --check; echo "rc=$?"                                        # rc=0
```

4.1 and 4.2 describe the patch. The edits pass on BASE code (spike: the four filters of AC-3
passed and the library ran 676 tests, 0 failed), so commit A
proves them on the unchanged production code; **Part B then edits no existing test** (D-R5-19).
No new characterization test is written: the behaviour Part B must keep is pinned by the
existing real-path suites, which already drive windows with more than one pane (D-R5-20):
`lamp_e2e::enter_slides_clear_and_pane_switch_crossfade` and
`lamp_e2e::hidden_tab_output_then_switch_does_not_sweep`
(`crates/inkterm-app/tests/it/lamp_e2e.rs:93`, `:202`; split, new tab, focus change, the
`lamp e2e: move pane=` lines), `wake_e2e::a_pane_wakeup_serves_its_window` and
`wake_e2e::a_key_marks_only_the_focused_pane` (`tests/it/wake_e2e.rs:34`, `:124`; step 3's
T-WAKE and T-KEY), the sidebar, mark, fall, wanderer, reopen, settings, shell-integration and
audit suites of `just ci full`, and the render goldens. Their BASE result is the sourced record
of 1.7.

### 4.1 `crates/inkterm-app/src/sound.rs` (test module; two edits, numstat 3/2)

Anchor (found once; `sound.rs:1116`):

```rust
        &src[start..start + 4000]
```

Replacement:

```rust
        let end = start + src[start..].find("\n    }\n").unwrap();
        &src[start..end]
```

The function `win_key_source` then returns the whole body of `Win::key` (1.5: it ends at the
first `"\n    }\n"` after its start). Its doc comment and its first two lines stay.

Second edit (D-R5-44): in `mech_call_is_first_in_win_key` the line `            "consumed.release(",`
(found once) becomes `            ".release(",`. The assertion is the same one: the `mech_event`
call precedes the release of a swallowed key.

### 4.2 `crates/inkterm-app/src/sidebar_keys.rs` (test module; two edits, numstat 3/4)

Anchor 1 (found once; `sidebar_keys.rs:536`):

```rust
        assert!(glue[at..at + 600].contains("sidebar_focus_validate()"));
```

Replacement 1:

```rust
        assert!(glue[at..at + 600].contains("sidebar_focus_validate("));
```

Anchor 2 (found once; `sidebar_keys.rs:538-541`):

```rust
        let at = input
            .find("if self.pane.carry.held() && !mods.super_key()")
            .unwrap();
        assert!(input[at..at + 250].contains("!self.sidebar_focus_active()"));
```

Replacement 2:

```rust
        let at = input.find("// shortcuts are classified below.").unwrap();
        assert!(input[at..at + 250].contains("carry.held()"));
        assert!(input[at..at + 250].contains("!self.sidebar_focus_active()"));
```

Nothing else in either file changes.

---

## 5. Part B: the per-pane store

Part B runs on the tree at commit A. **Its normative text is the patch
`target/r5-base-keep/r5-part-b.patch`** (5049 lines; 32 files: the 31 of section 0 and
`docs/MAP.md`; 1474 lines in, 917 out; sha256 in P-3). The developer applies it with this block
and types nothing by hand (D-R5-40):

```bash
git apply --check target/r5-base-keep/r5-part-b.patch; echo "rc=$?"         # rc=0
git apply target/r5-base-keep/r5-part-b.patch; echo "rc=$?"                 # rc=0
shasum -a 256 -c target/r5-base-keep/r5-part-b.sha256 | grep -vc ': OK$'    # 0 (each of the 32 files is byte for byte the spike's)
cargo fmt --all --check; echo "rc=$?"                                        # rc=0 (the patch is formatted)
```

The patch was made in the spike by exactly the steps 5.1 to 5.8 describe: the explicit texts of
5.1, 5.2, 5.3 and 5.6, the signatures of 5.4, the rules of 5.5 driven by the compiler, the
comments of 5.7, the line of 5.8, `cargo fmt --all`. Those subsections are the description the
reviewer checks the patch against, pattern by pattern. Where a subsection and the patch differ,
that is a gap: stop and report (19.3); the developer does not edit either. The spike result
(spike): the three `cargo check` commands of AC-5 print `rc=0` and no warning, `just clippy`
exits 0, the release build exits 0, the library unit tests pass (684 in the default build, 689
with `e2e-hooks`, 0 failed), and Part B changes exactly the 32 files.

Vocabulary used below: **the active pane** is the pane whose id `Panes::active_id()` returns
(what was "the loaded pane outside `with_pane`"); **`pn`** is the name of the parameter that
carries the id of the pane a method works on (D-R5-8).

### 5.1 `crates/inkterm-app/src/win/panes.rs`

**E-P1, the module header.** The first seven lines of the file (from
`//! The panes of a window: parked slots, loading one into the working fields, focus, and the`
to `//! load the pane they need for the length of the call.`) are replaced by:

```rust
//! The panes of a window: the per-pane store [`Panes`] (one [`Slot`] per `PaneId`), focus, and
//! the workspace operations (tabs, splits, closes) behind the actions of [`crate::act`].
//!
//! Per-pane code names its pane (refactor step 5): a method that works on one pane takes the
//! pane's id as `pn` and reads it with `self.panes.at(pn)`. Keyboard, IME and menu actions
//! pass the **active** pane (`self.panes.active_id()`, the pane with the keys); drawing, the
//! event path and pointer routing pass the pane they work on. No pane is moved to be used.
```

**E-P2.** The line `/// Per-pane state of a pane that is not loaded.` (once) becomes
`/// The state of one pane of a window: the pane, its geometry and its skin.`

**E-P3, the store and the accessors.** The region that starts with the line
`/// Loads the previous pane again when it drops, also while a panic unwinds.` (`:88`) and ends
with the closing `    }` of `with_pane` (`:188`, the line before the blank line above
`    /// The light the window shows now (the focused pane's, or the focus crossfade).`) is
replaced by exactly this text. It removes `Restore`, `load` and `with_pane`:

```rust
/// The panes of one window, each with its geometry and skin, keyed by [`PaneId`] (refactor
/// step 5). One of them is the **active** pane: the pane with the keys, the one keyboard, IME
/// and menu actions work on; it follows the model's focused pane (`Win::settle_focus`). No
/// pane is moved to be used: code names the pane it works on and reads its slot here.
pub(crate) struct Panes {
    /// Id of the active pane; always one of `slots`.
    active: PaneId,
    /// Every pane of the window, in the order they joined it.
    slots: Vec<(PaneId, Slot)>,
    /// An inert slot (a tombstone pane) that [`Panes::at`] and [`Panes::at_mut`] hand out for
    /// an id this window does not hold, so that they never fail. Reaching it is a bug.
    void: Slot,
}

impl Panes {
    /// A store whose only pane, `active`, is the active one.
    pub(crate) fn new(active: PaneId, slot: Slot) -> Self {
        let void = Slot {
            pane: tombstone_pane(),
            geo: slot.geo,
            skin: Skin::new(),
        };
        Self {
            active,
            slots: vec![(active, slot)],
            void,
        }
    }

    pub(crate) fn active_id(&self) -> PaneId {
        self.active
    }

    pub(crate) fn has(&self, id: PaneId) -> bool {
        self.slots.iter().any(|(p, _)| *p == id)
    }

    pub(crate) fn get(&self, id: PaneId) -> Option<&Slot> {
        self.slots.iter().find(|(p, _)| *p == id).map(|(_, s)| s)
    }

    pub(crate) fn get_mut(&mut self, id: PaneId) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|(p, _)| *p == id).map(|(_, s)| s)
    }

    /// The slot of pane `id`, which the caller knows this window holds.
    pub(crate) fn at(&self, id: PaneId) -> &Slot {
        debug_assert!(self.has(id), "pane {} is not in this window", id.0);
        self.get(id).unwrap_or(&self.void)
    }

    /// The slot of pane `id`, which the caller knows this window holds.
    pub(crate) fn at_mut(&mut self, id: PaneId) -> &mut Slot {
        debug_assert!(self.has(id), "pane {} is not in this window", id.0);
        if let Some(at) = self.slots.iter().position(|(p, _)| *p == id) {
            &mut self.slots[at].1
        } else {
            &mut self.void
        }
    }

    pub(crate) fn active(&self) -> &Slot {
        self.at(self.active)
    }

    pub(crate) fn active_mut(&mut self) -> &mut Slot {
        self.at_mut(self.active)
    }

    /// Makes pane `id` the active one; nothing changes when this window does not hold it.
    pub(crate) fn activate(&mut self, id: PaneId) {
        if self.has(id) {
            self.active = id;
        }
    }

    /// Adds pane `id`. An id already held gets the new slot (ids never repeat, so that does
    /// not happen).
    pub(crate) fn insert(&mut self, id: PaneId, slot: Slot) {
        if let Some(old) = self.get_mut(id) {
            *old = slot;
        } else {
            self.slots.push((id, slot));
        }
    }

    /// Takes pane `id` out. The active pane stays (`None`), and so does an id not held.
    pub(crate) fn remove(&mut self, id: PaneId) -> Option<Slot> {
        if id == self.active {
            return None;
        }
        let at = self.slots.iter().position(|(p, _)| *p == id)?;
        Some(self.slots.remove(at).1)
    }

    /// Puts `slot` in the active pane's place under the same id and returns what was there
    /// (a window that gives away or takes back its only tab, B-009).
    pub(crate) fn swap_active(&mut self, slot: Slot) -> Slot {
        std::mem::replace(self.active_mut(), slot)
    }

    /// Every slot with its id, the active pane first.
    pub(crate) fn each(&self) -> impl Iterator<Item = (PaneId, &Slot)> {
        let active = self.active;
        self.slots
            .iter()
            .filter(move |(p, _)| *p == active)
            .chain(self.slots.iter().filter(move |(p, _)| *p != active))
            .map(|(p, s)| (*p, s))
    }

    /// Every slot with its id, in no particular order.
    pub(crate) fn each_mut(&mut self) -> impl Iterator<Item = (PaneId, &mut Slot)> {
        self.slots.iter_mut().map(|(p, s)| (*p, s))
    }
}

impl Win {
    /// Every pane of the window, the active one first.
    pub(crate) fn all_panes(&self) -> impl Iterator<Item = &Pane> {
        self.panes.each().map(|(_, s)| &s.pane)
    }

    /// Every pane of the window, in no particular order.
    pub(crate) fn all_panes_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        self.panes.each_mut().map(|(_, s)| &mut s.pane)
    }

    pub(crate) fn has_pane(&self, id: PaneId) -> bool {
        self.panes.has(id)
    }

    pub(crate) fn pane_ref(&self, id: PaneId) -> Option<&Pane> {
        self.panes.get(id).map(|s| &s.pane)
    }

    pub(crate) fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        self.panes.get_mut(id).map(|s| &mut s.pane)
    }

    /// Pane and skin of pane `id`, read only.
    pub(crate) fn slot_view(&self, id: PaneId) -> Option<(&Pane, &Skin)> {
        self.panes.get(id).map(|s| (&s.pane, &s.skin))
    }

    /// Geometry and skin of pane `id`.
    pub(crate) fn slot_geo(&self, id: PaneId) -> Option<(Geometry, &Skin)> {
        self.panes.get(id).map(|s| (s.geo, &s.skin))
    }

    /// Runs `f` on the skin and geometry of every pane (look changes reach all of them).
    pub(crate) fn each_skin(&mut self, mut f: impl FnMut(&mut Skin, &Geometry)) {
        for (_, s) in self.panes.each_mut() {
            f(&mut s.skin, &s.geo);
        }
    }

    /// Pane `pn` is the one with the keys (the window has key status too, and the sidebar
    /// does not hold the keyboard focus, FR-SB-11).
    pub(crate) fn pane_focused(&self, pn: PaneId) -> bool {
        self.focused && pn == self.model.focused() && !self.sidebar_focus_active()
    }
```

The methods that follow in the file (`window_light`, `spawn_slot`, `inherited_cwd`, ...) keep
their text except where an E-P item or a rule of 5.5 changes it.

**E-P4, `settle_focus`.** Anchor (once; `:271-283`):

```rust
        let new = self.model.focused();
        self.load(new);
        if prev == new {
            return;
        }
        if self.has_pane(prev) {
            self.with_pane(prev, |w| {
                w.end_carry();
                w.pane.term.focus_changed(false);
                w.pane.snapshot_due = true;
                w.set_drawn_cursor();
            });
        }
```

Replacement:

```rust
        let new = self.model.focused();
        self.panes.activate(new);
        if prev == new {
            return;
        }
        if self.panes.has(prev) {
            self.end_carry(prev);
            let pane = &mut self.panes.at_mut(prev).pane;
            pane.term.focus_changed(false);
            pane.snapshot_due = true;
            self.set_drawn_cursor(prev);
        }
```

The doc line above the function,
`/// Moves the keys to the model's focused pane after a change of the model. `prev` is the`,
stays. The rest of the body follows 5.5.

**E-P5, `apply_relayout`.** Anchor (once; `:422-443`): the `for pg in &r.geos {` loop, from its
first line to its closing `        }`:

```rust
        for pg in &r.geos {
            let geo = pg.geo;
            let id = rid(pg.id);
            self.with_pane(pg.id, |w| {
                let changed = w.geo != geo || w.pane.fresh_layout;
                w.pane.fresh_layout = false;
                if std::mem::take(&mut w.pane.hidden) {
                    w.pane.reconvert = true;
                    w.pane.snapshot_due = true;
                    w.pane.lamp_reset = true;
                }
                w.geo = geo;
                w.renderer.add_pane(id).set_layout(&geo);
                if changed {
                    w.skin.set_layout(&geo, &eff);
                    w.pane.snapshot_due = true;
                    // The grid was reflowed: place the lamp from the fresh snapshot.
                    w.pane.lamp_reset = true;
                    w.set_drawn_cursor();
                }
            });
        }
```

Replacement:

```rust
        for pg in &r.geos {
            let geo = pg.geo;
            let id = rid(pg.id);
            let Some(slot) = self.panes.get_mut(pg.id) else {
                continue;
            };
            let changed = slot.geo != geo || slot.pane.fresh_layout;
            slot.pane.fresh_layout = false;
            if std::mem::take(&mut slot.pane.hidden) {
                slot.pane.reconvert = true;
                slot.pane.snapshot_due = true;
                slot.pane.lamp_reset = true;
            }
            slot.geo = geo;
            self.renderer.add_pane(id).set_layout(&geo);
            if changed {
                slot.skin.set_layout(&geo, &eff);
                slot.pane.snapshot_due = true;
                // The grid was reflowed: place the lamp from the fresh snapshot.
                slot.pane.lamp_reset = true;
                self.set_drawn_cursor(pg.id);
            }
        }
```

(Statement for statement the old closure, with `slot` for `w`'s pane, geometry and skin; `slot`
borrows only `self.panes`, so the renderer call between its uses is allowed, and its last use
is before `set_drawn_cursor`.)

**E-P6, `insert_slot` and `drop_pane`.** Two whole lines, each found once after E-P3 was applied:
`        self.parked.insert(id, slot);` becomes `        self.panes.insert(id, slot);`, and
`        self.parked.remove(&id);` becomes `        self.panes.remove(id);`.

**E-P7, `take_tab`.** Anchor (once; `:563-590`): from the line `        if emptied {` to the
closing `        }` of the loop `for id in &panes {`:

```rust
        if emptied {
            // The window's only tab left. Its loaded pane cannot be loaded away, so a tombstone
            // (a headless pane: no child, no thread) takes its place; the window closes after
            // the move and the tombstone is dropped with it, so no PTY is ended here.
            let loaded = std::mem::replace(&mut self.pane, tombstone_pane());
            let skin = std::mem::replace(&mut self.skin, Skin::new());
            slots.push((
                self.loaded,
                Slot {
                    pane: loaded,
                    geo: self.geo,
                    skin,
                },
            ));
        } else {
            // The loaded pane must stay here: load a survivor before the moved slots are taken.
            let new = self.model.focused();
            if panes.contains(&self.loaded) {
                self.load(new);
            }
        }
        for id in &panes {
            if let Some(slot) = self.parked.remove(id) {
                slots.push((*id, slot));
            }
            self.release_pane(*id);
        }
```

Replacement:

```rust
        if emptied {
            // The window's only tab left. The store always has an active pane, so a tombstone
            // (a headless pane: no child, no thread) takes its place; the window closes after
            // the move and the tombstone is dropped with it, so no PTY is ended here.
            let geo = self.panes.active().geo;
            let taken = self.panes.swap_active(Slot {
                pane: tombstone_pane(),
                geo,
                skin: Skin::new(),
            });
            slots.push((self.panes.active_id(), taken));
        } else {
            // The active pane must stay here: a survivor becomes the active pane before the
            // moved slots are taken.
            let new = self.model.focused();
            if panes.contains(&self.panes.active_id()) {
                self.panes.activate(new);
            }
        }
        for id in &panes {
            if let Some(slot) = self.panes.remove(*id) {
                slots.push((*id, slot));
            }
            self.release_pane(*id);
        }
```

**E-P8, `restore_only_tab`.** Anchor (once; `:673-677`):

```rust
        if let Some(slot) = take_slot(&mut slots, self.loaded) {
            self.pane = slot.pane;
            self.skin = slot.skin;
            self.geo = slot.geo;
        }
```

Replacement:

```rust
        if let Some(slot) = take_slot(&mut slots, self.panes.active_id()) {
            self.panes.swap_active(slot);
        }
```

and in the doc comment of the function the text
`pane gives way to the loaded pane that was taken with it.` (once) becomes
`pane gives way to the active pane that was taken with it.`

**E-P9, `close_pane_id` and `close_tab_now`.** Anchor 1 (once; `:1049-1053`):

```rust
        // Load the survivor before the closed pane's slot is dropped.
        let new = self.model.focused();
        if gone.contains(&self.loaded) {
            self.load(new);
        }
```

Replacement 1:

```rust
        // The survivor becomes the active pane before the closed pane's slot is dropped.
        let new = self.model.focused();
        if gone.contains(&self.panes.active_id()) {
            self.panes.activate(new);
        }
```

Anchor 2 (once; `:1110-1114`, the form indented by eight spaces and followed by `for p in panes {`):

```rust
        let new = self.model.focused();
        if panes.contains(&self.loaded) {
            self.load(new);
        }
        for p in panes {
```

Replacement 2:

```rust
        let new = self.model.focused();
        if panes.contains(&self.panes.active_id()) {
            self.panes.activate(new);
        }
        for p in panes {
```

**E-P10, `restore_layout`.** Anchor (once; `:1304-1307`):

```rust
        // The focused pane of the active tab takes the working fields; the start-up pane
        // (parked by the swap) and any other old pane go.
        let focus = self.model.focused();
        self.load(focus);
```

Replacement:

```rust
        // The focused pane of the active tab becomes the active pane; the start-up pane and
        // any other old pane go.
        let focus = self.model.focused();
        self.panes.activate(focus);
```

**E-P11.** In `mod tombstone_tests` the doc text
`/// B-009 only-tab move: the pane that takes the loaded pane's place has no child process`
(once) becomes
`/// B-009 only-tab move: the pane that takes the active pane's place has no child process`.

**E-P12, the unit tests of the store.** Appended at the end of the file, after the closing `}`
of `mod tombstone_tests`, separated from it by one blank line:

```rust
#[cfg(test)]
mod store_tests {
    use super::{Panes, Slot, tombstone_pane};
    use crate::layout::tree::PaneId;
    use inkterm_render::model::geometry::Geometry;
    use inkterm_render::skin::Skin;

    /// A slot told apart by its pane name and its window width.
    fn slot(name: &str, width: u32) -> Slot {
        let mut pane = tombstone_pane();
        pane.name = Some(name.to_owned());
        Slot {
            pane,
            geo: Geometry::fit(width, 600, 1.0, 8, 16),
            skin: Skin::new(),
        }
    }

    fn name(slot: &Slot) -> &str {
        slot.pane.name.as_deref().unwrap_or("")
    }

    /// Panes 1 (active), 2 and 3.
    fn three() -> Panes {
        let mut panes = Panes::new(PaneId(1), slot("one", 801));
        panes.insert(PaneId(2), slot("two", 802));
        panes.insert(PaneId(3), slot("three", 803));
        panes
    }

    fn ids(panes: &Panes) -> Vec<u64> {
        panes.each().map(|(id, _)| id.0).collect()
    }

    #[test]
    fn a_new_store_holds_its_first_pane_as_the_active_one() {
        let panes = Panes::new(PaneId(7), slot("seven", 807));
        assert_eq!(panes.active_id(), PaneId(7));
        assert!(panes.has(PaneId(7)));
        assert!(!panes.has(PaneId(8)));
        assert!(panes.get(PaneId(8)).is_none());
        assert_eq!(name(panes.active()), "seven");
        assert_eq!(ids(&panes), [7]);
    }

    #[test]
    fn every_id_reads_its_own_slot() {
        let panes = three();
        for (id, want, width) in [(1, "one", 801), (2, "two", 802), (3, "three", 803)] {
            let slot = panes.at(PaneId(id));
            assert_eq!(name(slot), want);
            assert_eq!(slot.geo.window_w, width);
            assert_eq!(panes.get(PaneId(id)).map(name), Some(want));
        }
    }

    #[test]
    fn activating_a_pane_moves_no_slot() {
        let mut panes = three();
        panes.activate(PaneId(3));
        assert_eq!(panes.active_id(), PaneId(3));
        assert_eq!(name(panes.active()), "three");
        assert_eq!(name(panes.at(PaneId(1))), "one");
        assert_eq!(panes.at(PaneId(1)).geo.window_w, 801);
        // A pane this window does not hold cannot become the active one.
        panes.activate(PaneId(9));
        assert_eq!(panes.active_id(), PaneId(3));
    }

    #[test]
    fn a_write_through_one_id_reaches_only_that_pane() {
        let mut panes = three();
        panes.at_mut(PaneId(2)).geo = Geometry::fit(1202, 600, 1.0, 8, 16);
        panes.active_mut().pane.name = Some("uno".to_owned());
        assert_eq!(name(panes.at(PaneId(1))), "uno");
        assert_eq!(name(panes.at(PaneId(2))), "two");
        assert_eq!(panes.at(PaneId(1)).geo.window_w, 801);
        assert_eq!(panes.at(PaneId(2)).geo.window_w, 1202);
        assert_eq!(panes.at(PaneId(3)).geo.window_w, 803);
        if let Some(slot) = panes.get_mut(PaneId(3)) {
            slot.pane.name = None;
        }
        assert_eq!(name(panes.at(PaneId(3))), "");
    }

    #[test]
    fn the_active_pane_is_never_removed() {
        let mut panes = three();
        assert!(panes.remove(PaneId(1)).is_none());
        assert!(panes.has(PaneId(1)));
        assert!(panes.remove(PaneId(9)).is_none());
        let gone = panes.remove(PaneId(2));
        assert_eq!(gone.as_ref().map(name), Some("two"));
        assert!(!panes.has(PaneId(2)));
        assert_eq!(ids(&panes), [1, 3]);
        // After the keys moved, the pane that had them can go.
        panes.activate(PaneId(3));
        let gone = panes.remove(PaneId(1));
        assert_eq!(gone.as_ref().map(name), Some("one"));
        assert_eq!(ids(&panes), [3]);
    }

    #[test]
    fn swapping_the_active_slot_keeps_its_id() {
        let mut panes = three();
        let old = panes.swap_active(slot("stand-in", 899));
        assert_eq!(name(&old), "one");
        assert_eq!(panes.active_id(), PaneId(1));
        assert_eq!(name(panes.active()), "stand-in");
        assert_eq!(ids(&panes), [1, 2, 3]);
        let stand_in = panes.swap_active(old);
        assert_eq!(name(&stand_in), "stand-in");
        assert_eq!(name(panes.active()), "one");
    }

    #[test]
    fn the_active_pane_comes_first() {
        let mut panes = three();
        assert_eq!(ids(&panes), [1, 2, 3]);
        panes.activate(PaneId(2));
        assert_eq!(ids(&panes), [2, 1, 3]);
        let mut seen: Vec<u64> = panes.each_mut().map(|(id, _)| id.0).collect();
        seen.sort_unstable();
        assert_eq!(seen, [1, 2, 3]);
    }

    #[test]
    fn inserting_a_held_id_replaces_its_slot() {
        let mut panes = three();
        panes.insert(PaneId(2), slot("deux", 902));
        assert_eq!(ids(&panes), [1, 2, 3]);
        assert_eq!(name(panes.at(PaneId(2))), "deux");
        assert_eq!(panes.at(PaneId(2)).geo.window_w, 902);
    }
}
```

The `use` lines at the top of `win/panes.rs` are not edited: `HashMap` stays in use
(`session_state`, `:1224`, `:1231`), and `Geometry`, `Skin`, `Pane` are used by the new text.

### 5.2 `crates/inkterm-app/src/win/mod.rs`

**E-M1, the macro.** Anchor (once; `:5-10`):

```rust
/// The renderer content of the loaded pane.
macro_rules! content {
    ($s:expr) => {
        $s.renderer.add_pane($crate::win::rid($s.loaded))
    };
}
```

Replacement:

```rust
/// The renderer content of pane `$id` of window `$s`.
macro_rules! content {
    ($s:expr, $id:expr) => {
        $s.renderer.add_pane($crate::win::rid($id))
    };
}
```

**E-M2.** The line `pub(crate) use panes::{Adopted, Slot, Taken, rid};` (once) becomes
`pub(crate) use panes::{Adopted, Panes, Slot, Taken, rid};`.

**E-M3.** The line `use std::collections::{HashMap, VecDeque};` (once) becomes
`use std::collections::VecDeque;`.

**E-M4, the fields of `Win`.** Anchor (once; `:332-336`):

```rust
    /// The pane currently loaded into `pane` / `geo` / `skin` (the focused pane except inside
    /// [`Win::with_pane`]); every other pane of the window is parked in `parked`.
    pub(crate) pane: Pane,
    pub(crate) loaded: PaneId,
    pub(crate) parked: HashMap<PaneId, Slot>,
```

Replacement:

```rust
    /// Every pane of the window with its geometry and skin, keyed by `PaneId`; one of them is
    /// the active pane (the pane with the keys).
    pub(crate) panes: Panes,
```

and two whole lines of the struct are deleted, each found once: `    pub(crate) geo: Geometry,`
(`:384`) and `    pub(crate) skin: Skin,` (`:401`).

**E-M5, `Win::new_with`.** Anchor (once; `:1067-1068`):

```rust
            loaded: first,
            parked: HashMap::new(),
```

Replacement:

```rust
            panes: Panes::new(first, Slot { pane, geo, skin }),
```

and three whole lines of the same struct literal are deleted, each found once in the file:
`            geo,` (`:1099`), `            skin,` (`:1110`), `            pane,` (`:1119`). No
other line of `new_with` changes: the locals `pane`, `geo` and `skin` are built as before, and
no later field of the literal reads them (verified: lines 1066-1164 name them only in those
three lines).

**E-M6, `Win::focus`.** Anchor (once; `:1344-1351`):

```rust
        self.skin.set_focused(focused);
        for slot in self.parked.values_mut() {
            slot.skin.set_focused(focused);
        }
        // The cursor of every pane follows the window's key state (hollow when unfocused).
        for id in self.model.all_panes() {
            self.with_pane(id, Self::set_drawn_cursor);
        }
```

Replacement:

```rust
        for (_, slot) in self.panes.each_mut() {
            slot.skin.set_focused(focused);
        }
        // The cursor of every pane follows the window's key state (hollow when unfocused).
        for id in self.model.all_panes() {
            if self.panes.has(id) {
                self.set_drawn_cursor(id);
            }
        }
```

The rest of `focus` follows 5.5.

### 5.3 `crates/inkterm-app/src/win/frame.rs`

**E-F1, `redraw` and `shot`.** The whole line
`            self.with_pane(id, |w| w.update_content(now));` is found **twice** (`:586`, `:849`);
both become:

```rust
            if self.panes.has(id) {
                self.update_content(id, now);
            }
```

**E-F2, `redraw`, the skin step.** Anchor (once; `:602-606`):

```rust
            self.with_pane(id, |w| {
                w.skin.set_clock(clock);
                w.skin.step(&eff, dt);
                w.skin.set_lamp_dim(dim);
            });
```

Replacement:

```rust
            if let Some(slot) = self.panes.get_mut(id) {
                slot.skin.set_clock(clock);
                slot.skin.step(&eff, dt);
                slot.skin.set_lamp_dim(dim);
            }
```

**E-F3, `redraw`, the ink-map result.** Anchor (once; `:616-620`):

```rust
            let skin = if id == self.loaded {
                Some(&mut self.skin)
            } else {
                self.parked.get_mut(&id).map(|s| &mut s.skin)
            };
```

Replacement:

```rust
            let skin = self.panes.get_mut(id).map(|s| &mut s.skin);
```

**E-F4, `submit_map_jobs`.** Anchor (once; `:481-483`):

```rust
            let job = self
                .with_pane(id, |w| w.skin.take_map_job_with(&w.geo, eff, &light))
                .flatten();
```

Replacement:

```rust
            let job = self
                .panes
                .get_mut(id)
                .and_then(|s| s.skin.take_map_job_with(&s.geo, eff, &light));
```

**E-F5, `occluded_output`.** The line `                self.with_pane(id, Self::occluded_pane_output);`
(once; `:497`) becomes `                self.occluded_pane_output(id);`.

**E-F6, `shot`, the map and the cursor.** Anchor (once; `:856-863`):

```rust
            self.with_pane(id, |w| {
                w.skin.set_lamp_dim(dim);
                if w.skin.update_map_with(&w.geo, &eff, &light) {
                    w.renderer.upload_pane_ink_map(super::rid(id), w.skin.map());
                }
                // Screenshots show the cursor whatever the blink phase (deterministic shots).
                content!(w).set_cursor(w.pane.drawn_cursor);
            });
```

Replacement:

```rust
            if let Some(slot) = self.panes.get_mut(id) {
                slot.skin.set_lamp_dim(dim);
                if slot.skin.update_map_with(&slot.geo, &eff, &light) {
                    self.renderer
                        .upload_pane_ink_map(super::rid(id), slot.skin.map());
                }
                // Screenshots show the cursor whatever the blink phase (deterministic shots).
                content!(self, id).set_cursor(slot.pane.drawn_cursor);
            }
```

**E-F7, the lamp hook call.** The line `            super::lamp_e2e::moved(self, kind, &stamp);`
(once; `:387`) becomes `            super::lamp_e2e::moved(self, pn, kind, &stamp);`.

Everything else in `frame.rs` follows 5.4 and 5.5.

### 5.4 The methods that take the pane id (D-R5-8, D-R5-9)

Each method below gets the parameter `pn` directly after the receiver; its visibility, its
other parameters, its return type and its doc comment stay (5.7 lists the doc lines that are
reworded). `pane_events` and `mark_finished` keep their signature: their existing parameter
`id` is the pane they work on (their only callers pass it so: `win/events.rs:55`, `:167`). The
type is written `PaneId` where the file imports it and `crate::layout::tree::PaneId` in the
seven files that do not (1.4); **no `use` line is added or removed in any file other than
E-M2 and E-M3**. This table is the complete list: a method that is not in it gets no `pn` (spike: the compiler
asked for no other signature). Row 50, `pane_focused`, is already written with `pn` in E-P3.

| # | At BASE | Method | Signature after step 5 (after the visibility) |
|---|---|---|---|
| 1 | `act/app.rs:60` | `context_menu_wanted` | `fn context_menu_wanted(&self, pn: crate::layout::tree::PaneId) -> bool` |
| 2 | `act/app.rs:72` | `show_context_menu` | `fn show_context_menu(&mut self, pn: crate::layout::tree::PaneId)` |
| 3 | `act/edit.rs:48` | `search_edit` | `fn search_edit(&mut self, pn: crate::layout::tree::PaneId)` |
| 4 | `act/edit.rs:73` | `search_changed` | `fn search_changed(&mut self, pn: crate::layout::tree::PaneId)` |
| 5 | `act/edit.rs:110` | `search_type` | `fn search_type(&mut self, pn: crate::layout::tree::PaneId, text: &str)` |
| 6 | `act/edit.rs:121` | `copy_selection` | `fn copy_selection(&mut self, pn: crate::layout::tree::PaneId)` |
| 7 | `act/edit.rs:134` | `clipboard_load_request` | `fn clipboard_load_request(&mut self, pn: crate::layout::tree::PaneId)` |
| 8 | `act/edit.rs:228` | `selection_changed` | `fn selection_changed(&mut self, pn: crate::layout::tree::PaneId)` |
| 9 | `notify.rs:209` | `command_finished` | `fn command_finished(&mut self, pn: crate::layout::tree::PaneId, status: Option<i32>, duration: Duration, in_active_tab: bool)` |
| 10 | `win/events.rs:73` | `pane_events` | unchanged (`id` is the pane) |
| 11 | `win/fall.rs:104` | `fall_apply` | `fn fall_apply(&mut self, pn: crate::layout::tree::PaneId, clears: &[ClearSnapshot], now: Instant)` |
| 12 | `win/frame.rs:110` | `note_snapshot` | `fn note_snapshot(&mut self, pn: crate::layout::tree::PaneId, damaged: bool)` |
| 13 | `win/frame.rs:130` | `update_content` | `fn update_content(&mut self, pn: crate::layout::tree::PaneId, now: Instant)` |
| 14 | `win/frame.rs:243` | `set_drawn_cursor` | `fn set_drawn_cursor(&mut self, pn: crate::layout::tree::PaneId)` |
| 15 | `win/frame.rs:263` | `update_notice` | `fn update_notice(&mut self, pn: crate::layout::tree::PaneId, now: Instant)` |
| 16 | `win/frame.rs:277` | `refresh_gutter_marks` | `fn refresh_gutter_marks(&mut self, pn: crate::layout::tree::PaneId)` |
| 17 | `win/frame.rs:284` | `refresh_images` | `fn refresh_images(&mut self, pn: crate::layout::tree::PaneId)` |
| 18 | `win/frame.rs:291` | `refresh_marks` | `fn refresh_marks(&mut self, pn: crate::layout::tree::PaneId)` |
| 19 | `win/frame.rs:329` | `update_lamp` | `fn update_lamp(&mut self, pn: crate::layout::tree::PaneId)` |
| 20 | `win/frame.rs:504` | `occluded_pane_output` | `fn occluded_pane_output(&mut self, pn: crate::layout::tree::PaneId)` |
| 21 | `win/ime.rs:193` | `commit` | `fn commit(&mut self, pn: crate::layout::tree::PaneId, text: &str)` |
| 22 | `win/ime.rs:206` | `ime_cell` | `fn ime_cell(&self, pn: crate::layout::tree::PaneId) -> Option<(u32, u32)>` |
| 23 | `win/ime.rs:213` | `ime_event` | `fn ime_event(&mut self, pn: crate::layout::tree::PaneId, ev: Ev<'_>) -> bool` |
| 24 | `win/ime.rs:285` | `composing` | `fn composing(&mut self, pn: crate::layout::tree::PaneId) -> bool` |
| 25 | `win/ime.rs:310` | `ime_flush` | `fn ime_flush(&mut self, pn: crate::layout::tree::PaneId)` |
| 26 | `win/ime.rs:345` | `sync_ime` | `fn sync_ime(&mut self, pn: crate::layout::tree::PaneId)` |
| 27 | `win/input.rs:58` | `update_link_hover` | `fn update_link_hover(&mut self, pn: PaneId)` |
| 28 | `win/input.rs:97` | `click_link` | `fn click_link(&mut self, pn: PaneId) -> bool` |
| 29 | `win/input.rs:114` | `update_pointer_icon` | `fn update_pointer_icon(&mut self, pn: PaneId)` |
| 30 | `win/input.rs:152` | `pointer_on_lit` | `fn pointer_on_lit(&self, pn: PaneId) -> bool` |
| 31 | `win/input.rs:163` | `carry_follow` | `fn carry_follow(&mut self, pn: PaneId, transition: Transition)` |
| 32 | `win/input.rs:172` | `return_lamp` | `fn return_lamp(&mut self, pn: PaneId)` |
| 33 | `win/input.rs:198` | `end_carry` | `fn end_carry(&mut self, pn: PaneId)` |
| 34 | `win/input.rs:205` | `pointer_point` | `fn pointer_point(&self, pn: PaneId) -> (ViewportPoint, inkterm_term::Side)` |
| 35 | `win/input.rs:235` | `typed` | `fn typed(&mut self, pn: PaneId)` |
| 36 | `win/input.rs:248` | `write` | `fn write(&self, pn: PaneId, bytes: &[u8])` |
| 37 | `win/input.rs:253` | `try_write` | `fn try_write(&self, pn: PaneId, bytes: &[u8]) -> Result<(), inkterm_term::QueueFull>` |
| 38 | `win/input.rs:517` | `cell_at` | `fn cell_at(&self, pn: PaneId, pos: PhysicalPosition<f64>) -> (u32, u32, u32, u32)` |
| 39 | `win/input.rs:525` | `report_mouse` | `fn report_mouse(&self, pn: PaneId, kind: MouseEventKind) -> bool` |
| 40 | `win/input.rs:556` | `mouse_button_in` | `fn mouse_button_in(&mut self, pn: PaneId, state: ElementState, button: winit::event::MouseButton)` |
| 41 | `win/input.rs:695` | `mouse_moved_in` | `fn mouse_moved_in(&mut self, pn: PaneId, pos: PhysicalPosition<f64>)` |
| 42 | `win/input.rs:739` | `wheel_in` | `fn wheel_in(&mut self, pn: PaneId, delta: MouseScrollDelta)` |
| 43 | `win/mark.rs:172` | `mark_gate` | `fn mark_gate(&self, pn: PaneId, id: PaneId, shown: bool, search: bool) -> Gate` |
| 44 | `win/mark.rs:183` | `mark_layout` | `fn mark_layout(&self, pn: PaneId, id: PaneId, kind: MarkKind) -> Option<geom::MarkLayout>` |
| 45 | `win/mark.rs:215` | `mark_finished` | unchanged (`id` is the pane) |
| 46 | `win/mark.rs:243` | `mark_sync` | `fn mark_sync(&mut self, pn: PaneId)` |
| 47 | `win/mod.rs:1248` | `show_notice` | `fn show_notice(&mut self, pn: PaneId, msg: &str)` |
| 48 | `win/mod.rs:1253` | `show_notice_for` | `fn show_notice_for(&mut self, pn: PaneId, msg: &str, duration: Duration)` |
| 49 | `win/mod.rs:1258` | `show_banner` | `fn show_banner(&mut self, pn: PaneId, msg: &str, duration: Duration, kind: BannerKind)` |
| 50 | `win/panes.rs:157` | `pane_focused` | `fn pane_focused(&self, pn: PaneId) -> bool` |
| 51 | `win/panes.rs:399` | `refresh_title` | `fn refresh_title(&mut self, pn: PaneId)` |
| 52 | `win/sidebar.rs:481` | `build_sidebar_view` | `fn build_sidebar_view(&self, pn: PaneId, now: Instant) -> SidebarView` |
| 53 | `win/sidebar_focus.rs:112` | `sidebar_focus_validate` | `fn sidebar_focus_validate(&mut self, pn: crate::layout::tree::PaneId)` |
| 54 | `win/sidebar_focus.rs:121` | `sidebar_leave_focus` | `fn sidebar_leave_focus(&mut self, pn: crate::layout::tree::PaneId)` |
| 55 | `win/sidebar_focus.rs:131` | `focus_mode_redraw` | `fn focus_mode_redraw(&mut self, pn: crate::layout::tree::PaneId)` |
| 56 | `win/sidebar_glue.rs:267` | `sidebar_view_input` | `fn sidebar_view_input<'a>(&self, pn: PaneId, config: &'a SidebarConfig, now: Instant) -> ViewInput<'a>` |
| 57 | `win/sidebar_glue.rs:290` | `sidebar_refresh` | `fn sidebar_refresh(&mut self, pn: PaneId, now: Instant)` |
| 58 | `win/sidebar_glue.rs:318` | `sidebar_changed` | `fn sidebar_changed(&mut self, pn: PaneId)` |
| 59 | `win/sidebar_glue.rs:331` | `sidebar_status` | `fn sidebar_status(&mut self, pn: PaneId, id: PaneId, event: Event)` |
| 60 | `win/sidebar_glue.rs:350` | `sidebar_output` | `fn sidebar_output(&mut self, pn: PaneId, id: PaneId, output: bool)` |
| 61 | `win/sidebar_glue.rs:364` | `sidebar_cwd` | `fn sidebar_cwd(&mut self, pn: PaneId, id: PaneId, host: Option<String>, path: String)` |
| 62 | `win/sidebar_glue.rs:402` | `sidebar_output_wanted` | `fn sidebar_output_wanted(&self, pn: PaneId) -> bool` |
| 63 | `win/sidebar_input.rs:213` | `sidebar_with_view` | `fn sidebar_with_view<R>(&self, pn: PaneId, f: impl FnOnce(&inkterm_workspace::SidebarView) -> R) -> Option<R>` |
| 64 | `win/sidebar_rename.rs:19` | `sidebar_label_of` | `fn sidebar_label_of(&self, pn: PaneId, target: RowTarget) -> Option<(String, Option<Rect>)>` |
| 65 | `win/sidebar_rename.rs:74` | `validate_sidebar_rename` | `fn validate_sidebar_rename(&mut self, pn: PaneId)` |

`sidebar_status`, `sidebar_output` and `sidebar_cwd` keep their own parameter `id` (the pane
the sidebar event is about) next to the new `pn`; on the event path both carry the same pane
(the cleanup is the follow-up step 5b, D-R5-41).

The 57 methods of set A (1.3) touch the old fields but run only for the active pane. **Their
signatures do not change**; their bodies follow 5.5 with the active pane. Listed for the
reviewer (computed; name and BASE line):

| File | Count | Methods |
|---|---|---|
| `act/app.rs` | 1 | `menu_action` (41) |
| `act/edit.rs` | 8 | `open_search` (20), `close_search` (32), `search_step` (61), `search_key` (82), `paste_text` (165), `select_all` (207), `toggle_search_regex` (234), `toggle_search_case` (242) |
| `act/scroll.rs` | 4 | `scroll_view` (8), `jump_prompt` (14), `clear_scrollback` (24), `view_changed` (30) |
| `act/shell.rs` | 5 | `clear_buffer` (25), `output_text` (37), `select_output_at` (94), `copy_output_at` (104), `select_output` (134) |
| `act/view.rs` | 1 | `toggle_blink` (82) |
| `win/banner.rs` | 4 | `content_area` (16), `banner_chrome` (28), `pill_layout` (50), `pill_chrome` (63) |
| `win/frame.rs` | 4 | `flicker_running` (103), `scene_params` (393), `redraw` (569), `shot` (829) |
| `win/ime.rs` | 2 | `ime_preedit_sel` (240), `ime_commit` (256) |
| `win/input.rs` | 8 | `autoscroll_step` (214), `key` (274), `cmd_named_key` (463), `plain_named_key` (488), `send_typed` (509), `pt` (810), `mouse_moved` (841), `mouse_button` (918) |
| `win/mod.rs` | 1 | `focus` (1327) |
| `win/panes.rs` | 11 | `window_light` (191), `spawn_slot` (198), `inherited_cwd` (248), `settle_focus` (270), `poll_title` (299), `title_poll_due` (391), `take_tab` (540), `restore_only_tab` (662), `close_pane_id` (1012), `close_tab_now` (1086), `restore_layout` (1250) |
| `win/quickbar.rs` | 1 | `quick_layout` (53) |
| `win/sidebar.rs` | 1 | `sidebar_chrome` (503) |
| `win/sidebar_focus.rs` | 1 | `sidebar_focus_press` (306) |
| `win/sidebar_input.rs` | 3 | `sidebar_point` (201), `sidebar_row_step` (207), `sidebar_wheel` (512) |
| `win/tabbar.rs` | 1 | `chrome_metrics` (323) |
| `win/wanderer.rs` | 1 | `wan_conditions` (151) |

### 5.5 The rules the patch follows in every body (D-R5-10..D-R5-15)

The explicit texts of 5.1, 5.2, 5.3 and 5.6 come first and win over the rules. Everything else
in the patch follows the rules below and nothing else. In the spike the compiler named the
sites: after the explicit texts and the signatures of 5.4, every remaining site was an error of
`cargo check`, fixed by exactly these rules. The reviewer checks the patch against them; the
developer applies the patch and uses no rule himself.

**The pane expression `P`** of a piece of code is fixed by the function item it is written in
(a closure belongs to the function that contains it):

| The code is in | `P` |
|---|---|
| a method of table 5.4 that has the parameter `pn` | `pn` |
| `pane_events` or `mark_finished` | `id` |
| any other method or associated function of `impl Win` | `self.panes.active_id()` |
| code outside `impl Win` that holds the window in an expression `R` (`w`, `win`, `r`, `src`) | `R.panes.active_id()` |

**M1, the old names (D-R5-10).** Each token of the first column is replaced by the cell of the
row; no other spelling occurs in the patch.

| Old | In a 5.4 method (`P` is `pn` or `id`) | Elsewhere in `impl Win` | Outside `impl Win`, window `R` |
|---|---|---|---|
| `self.pane` | `self.panes.at(P).pane` | `self.panes.active().pane` | `R.panes.active().pane` |
| `self.geo` | `self.panes.at(P).geo` | `self.panes.active().geo` | `R.panes.active().geo` |
| `self.skin` | `self.panes.at(P).skin` | `self.panes.active().skin` | `R.panes.active().skin` |
| `self.loaded` | `P` | `self.panes.active_id()` | `R.panes.active_id()` |
| `content!(self)` | `content!(self, P)` | `content!(self, self.panes.active_id())` | does not occur |

A `&` or `&mut` in front of an old token stays in front of the new expression. Outside
`impl Win` the rule applies at 9 places (spike): `app.rs` 6 (`w.pane` and `w.loaded` in the
`Marks::Focused` arm, and four more uses through `w` / `r`), and 3 in the `e2e-hooks` files
`win/shell_e2e.rs`, `win/fall_e2e.rs`, `win/sidebar_e2e.rs`. The old-field count `OLD` of
section 12 goes from 486 to 4 (spike).

**M2, mutable access (D-R5-11).** An access is `at(P)` / `active()`. It is `at_mut(P)` /
`active_mut()` exactly where the compiler reported E0596 ("cannot borrow ... as mutable") or
E0594 ("cannot assign") on it; in the spike that was 107 accesses.

**C1, calls of the 5.4 methods (D-R5-12).** Every call of a method that got `pn` passes the
pane as its first argument, and the argument is `P` of the calling code (table above):
`self.m(a)` is `self.m(pn, a)` in a 5.4 method, `self.m(id, a)` in `pane_events` and
`mark_finished`, `self.m(self.panes.active_id(), a)` elsewhere in `impl Win`, and `R.m(a)` is
`R.m(R.panes.active_id(), a)` outside it. In the spike that was 241 calls besides the explicit
texts: 235 reported as E0061 (an argument missing) and the 6 calls of `sidebar_with_view`,
whose closure argument made the compiler report E0282 instead (`win/sidebar_input.rs` 4,
`win/sidebar_rename.rs` 1, `win/sidebar_e2e.rs` 1). `pane_events` and `mark_finished` are
called as before. No 5.4 method is named as a path (`Self::m`) after E-M6 and E-F5.

**M3, the nine borrow sites (D-R5-13; exact, from the spike).** The old fields were three
separate fields of `Win`; the new expressions go through one field, so nine statements that
used two parts of one pane at once were refused with E0502. Each got one `let` directly above
it and nothing else; no statement was reordered, no `clone()` added, no `&self` changed to
`&mut self`. `Geometry` is `Copy`, and a pane's geometry is written only in E-P5 and E-P8
(1.3), so a copy taken by F2 equals the slot's value where it is used.

| # | File, method | Form | Text in the patch |
|---|---|---|---|
| 1 | `act/edit.rs`, `search_edit` | F1 | `let pslot = self.panes.at_mut(pn);` above `let Some(ui) = &mut pslot.pane.search else {`; the next use is `ui.invalid = pslot.pane.term.set_search_query(q.as_ref()).is_err();` |
| 2 | `win/frame.rs`, `update_content` | F1 | `let pslot = self.panes.at_mut(pn);` above `if pslot.pane.snapshot_due && pslot.pane.term.snapshot_into(&mut pslot.pane.snap) {` (only the condition uses `pslot`) |
| 3 | `win/frame.rs`, `refresh_images` | F1 | `let pslot = self.panes.at_mut(pn);` above `convert::images_into(&pslot.pane.snap, cell, &mut pslot.pane.images);` |
| 4 | `win/frame.rs`, `occluded_pane_output` | F1 | `let pslot = self.panes.at_mut(pn);` above `if !pslot.pane.term.snapshot_into(&mut pslot.pane.snap) {` |
| 5 | `win/frame.rs`, `update_lamp`, arm `LampPlan::Place` | F2 | `let pgeo = self.panes.at(pn).geo;` above `self.panes.at_mut(pn).skin.place_cursor(&pgeo, &eff, col, row);` |
| 6 | `win/frame.rs`, `update_lamp`, arm `LampPlan::Move` | F2 | `let pgeo = self.panes.at(pn).geo;` above the `move_target(&pgeo, &eff, LampTarget::Cell { col, row }, transition)` call |
| 7 | `win/input.rs`, `carry_follow` | F2 | `let pgeo = self.panes.at(pn).geo;` above the `move_target(&pgeo, &eff, LampTarget::Point { x, y }, transition)` call |
| 8 | `win/input.rs`, `return_lamp` | F2 | `let pgeo = self.panes.at(pn).geo;` above the `move_target(&pgeo, &eff, LampTarget::Cell { col, row }, Transition::Sweep)` call |
| 9 | `win/input.rs`, `mouse_moved_in` | F2 | `let pgeo = self.panes.at(pn).geo;` above the `if` whose condition calls `.carry.drag([pos.x as f32 / pgeo.scale, pos.y as f32 / pgeo.scale])` |

Form F1 is one mutable borrow of the slot, used for two disjoint fields of it; form F2 is a
copy of the geometry. No argument had to be hoisted. The names `pgeo` and `pslot` occur on 19
lines of the patched source and nowhere at BASE (AC-0 item 6, AC-7).

**M4, clippy (D-R5-14, D-R5-45; exact, from the spike).** `just clippy` reported two lints, and
the patch contains exactly these two answers:

1. `clippy::too_many_lines` on `update_content` (`win/frame.rs`, 120 lines of 100): the
   attribute below sits directly above its `fn` line, below its doc comment.
   ```rust
       #[allow(
           clippy::too_many_lines,
           reason = "one snapshot: rows, strikes, selection, marks, falls, cursor, blink, hold"
       )]
   ```
2. `clippy::collapsible_if` on the wheel caller of E-I2: clippy's own suggestion is applied
   (the text shown in E-I2).

**M5, nothing else (D-R5-15).** No statement, condition, constant, log line or test changes
beyond what 5.1 to 5.8 name. No helper is added. The `use` lines that change are E-M2 and E-M3
and the four of `store_tests` (AC-7 counts them: 8).

### 5.6 The other explicit texts

**E-E1, `win/events.rs`, `process_pane_events`.** The line
`        match self.with_pane(id, |w| w.pane_events(id, on_exit, focused_tab)) {` (once; `:55`)
becomes:

```rust
        let flow = if self.panes.has(id) {
            Some(self.pane_events(id, on_exit, focused_tab))
        } else {
            None
        };
        match flow {
```

The arms of the `match` stay as they are.

**E-L1, `win/fall.rs`, `occlusion_ended`.** Anchor (once; `:40-43`):

```rust
            self.with_pane(id, |w| {
                w.pane.snapshot_due = true;
                w.pane.reconvert = true;
            });
```

Replacement:

```rust
            if let Some(pane) = self.pane_mut(id) {
                pane.snapshot_due = true;
                pane.reconvert = true;
            }
```

**E-I1, `win/input.rs`, `in_pane` is deleted.** Anchor (once; `:815-822`), removed together
with the blank line above it:

```rust
    /// Runs `f` on pane `id` with the pointer position set (the pane may be parked).
    fn in_pane(&mut self, id: PaneId, f: impl FnOnce(&mut Self)) {
        let ptr = self.ptr;
        self.with_pane(id, |w| {
            w.pane.mouse.pos = ptr;
            f(w);
        });
    }
```

**E-I2, `win/input.rs`, its three callers.** Each line is found once.

`        self.in_pane(target, |w| w.mouse_moved_in(pos));` (`:908`) becomes:

```rust
        if self.panes.has(target) {
            self.panes.at_mut(target).pane.mouse.pos = self.ptr;
            self.mouse_moved_in(target, pos);
        }
```

`        self.in_pane(target, |w| w.mouse_button_in(state, button));` (`:963`) becomes:

```rust
        if self.panes.has(target) {
            self.panes.at_mut(target).pane.mouse.pos = self.ptr;
            self.mouse_button_in(target, state, button);
        }
```

`            self.in_pane(t, |w| w.wheel_in(delta));` (`:1028`) becomes:

```rust
            if self.panes.has(t) {
                self.panes.at_mut(t).pane.mouse.pos = self.ptr;
                self.wheel_in(t, delta);
            }
```

and, because that leaves an `if` nested alone in `if let Some(t) = target {`, the two are
written as one condition, as clippy requires (`collapsible_if`, M4 item 2; D-R5-45). The whole
statement in the patch is:

```rust
        if let Some(t) = target
            && self.panes.has(t)
        {
            self.panes.at_mut(t).pane.mouse.pos = self.ptr;
            self.wheel_in(t, delta);
        }
```

The line `            .unwrap_or(self.loaded);` (`:962`) follows M1
(`.unwrap_or(self.panes.active_id());`).

**E-A1, `win/lamp_e2e.rs`, `moved`.** In the debug `mod imp` the anchor (once; `:117-131`):

```rust
    /// One lamp move of the loaded pane: `first`, `place`, `slide` (on a new line) or
    /// `crossfade`, whether a crossfade is running now and whether the lamp still moves.
    pub(crate) fn moved(win: &Win, kind: &str, stamp: &CursorStamp) {
        if scenario().is_none() {
            return;
        }
        eprintln!(
            "lamp e2e: move pane={} kind={kind} line={} alt={} fading={} moving={}",
            win.loaded.0,
            stamp.line,
            u8::from(stamp.alt),
            win.skin.crossfading(),
            win.skin.animating()
        );
    }
```

Replacement:

```rust
    /// One lamp move of pane `pn`: `first`, `place`, `slide` (on a new line) or
    /// `crossfade`, whether a crossfade is running now and whether the lamp still moves.
    pub(crate) fn moved(win: &Win, pn: PaneId, kind: &str, stamp: &CursorStamp) {
        if scenario().is_none() {
            return;
        }
        eprintln!(
            "lamp e2e: move pane={} kind={kind} line={} alt={} fading={} moving={}",
            pn.0,
            stamp.line,
            u8::from(stamp.alt),
            win.panes.at(pn).skin.crossfading(),
            win.panes.at(pn).skin.animating()
        );
    }
```

In the release `mod imp` the line
`    pub(crate) fn moved(_: &Win, _: &str, _: &CursorStamp) {}` (once; `:141`) becomes
`    pub(crate) fn moved(_: &Win, _: crate::layout::tree::PaneId, _: &str, _: &CursorStamp) {}`.
The printed line is byte for byte the old one: on this path the loaded pane was `pn`.

**E-B1, `app.rs`, the comment of `Marks::Focused`.** Anchor (once; `:185-186`):

```rust
        // Outside `Win::with_pane` the loaded pane is the focused one (`win/panes.rs`
        // header); an action that shows another pane marks it itself (refactor step 3).
```

Replacement:

```rust
        // The active pane is the focused one (`win/panes.rs` header); an action that shows
        // another pane marks it itself (refactor step 3).
```

**The remaining sites outside `impl Win`** follow M1 and C1 with the window expression of the
line; they are listed so that the reviewer can tick them (verified at BASE by `grep`; the
compiler finds the same ones):

- M1 (old field read through a window binding): `app.rs:188` (`w.pane`), `:190` (`w.loaded`),
  `:1161`, `:1724`, `:1850`, `:2416`; `win/shell_e2e.rs:73`; `win/fall_e2e.rs:46`;
  `win/sidebar_e2e.rs:413`.
- C1 (call of a 5.4 method through a window binding): `app.rs:627`, `:757`, `:762`, `:1030`,
  `:1323`, `:1376`, `:1507`, `:1519`, `:1633`, `:2201`, `:2212`, `:2213`, `:2439`, `:2792`,
  `:2794`; `win/sidebar_e2e.rs:504`, `:532`.

### 5.7 Comments that name the loaded pane

Each row is a phrase found **once** in its file; it is replaced by the right column and
nothing else of the line changes. (The comments of `win/panes.rs`, `win/mod.rs:5`,
`win/mod.rs:332-333`, `win/input.rs:815`, `win/lamp_e2e.rs:117` and `app.rs:185-186` are
already covered by 5.1, E-M1, E-M4, E-I1, E-A1 and E-B1.)

| File (BASE line) | Phrase | Becomes |
|---|---|---|
| `win/events.rs` (68) | ``Events of the loaded pane `id`.`` | ``Events of pane `id`.`` |
| `win/fall.rs` (101) | `the clear snapshots the loaded pane just published` | ``the clear snapshots pane `pn` just published`` |
| `win/frame.rs` (185) | `The loaded pane's content, not` | ``The content of pane `pn`, not`` |
| `win/frame.rs` (404) | `The loaded pane is the focused one here:` | `The active pane is the focused one here:` |
| `win/frame.rs` (502) | `The loaded pane's share of` | ``Pane `pn`'s share of`` |
| `win/ime.rs` (204) | `The cursor cell of the loaded pane (row, col)` | ``The cursor cell of pane `pn` (row, col)`` |
| `win/ime.rs` (211) | `against the loaded pane's composition` | ``against pane `pn`'s composition`` |
| `win/ime.rs` (284) | `Whether the loaded pane shows a composition.` | ``Whether pane `pn` shows a composition.`` |
| `win/ime.rs` (306) | `the composition of the loaded pane when` | ``the composition of pane `pn` when`` |
| `win/ime.rs` (343) | `on the loaded pane's cursor` | ``on the cursor of pane `pn` `` (no space before the `;` that follows) |
| `win/mark.rs` (195) | `The window title is the loaded (focused) pane's title or` | ``The title read here is the title of pane `pn` or`` |
| `win/mark.rs` (213) | ``of pane `id` (loaded):`` | ``of pane `id`:`` |
| `win/mod.rs` (484) | `Last write to the loaded pane and` | `Last write to a pane and` |
| `win/mod.rs` (950) | `its focused pane is the loaded one` | `its focused pane is the active one` |
| `win/sidebar_glue.rs` (329) | `The loaded pane's running start` | ``The running start of pane `pn` `` (one space before `mirrors`) |
| `win/sidebar_glue.rs` (400) | `an output event of the loaded pane would` | ``an output event of pane `pn` would`` |

After 5.7 the command
`grep -rnE '//.*\b(loaded pane|parked|with_pane|in_pane|working fields)\b' crates/inkterm-app/src`
prints nothing (AC-6).

### 5.8 `docs/MAP.md`

In the line that starts `- crates/inkterm-app/src/win/panes.rs (742) - ` (once; line 62) the
text `parked pane slots, `with_pane` (loads a pane into the working fields), focus` becomes
``the per-pane store `Panes` (one `Slot` per `PaneId`, one of them active), focus`` and the
text `` `Slot`, `rid` `` at its end becomes `` `Panes`, `Slot`, `rid` ``. The number `(742)`
stays (the map's counts are approximate by its own header, `docs/MAP.md:5`).

---

## 6. Behaviour rules (normative)

- **R-1** Every read and write that went to the loaded pane goes to the same pane. Where the
  loaded pane was the focused one (everything outside the old `with_pane` paths) that is the
  active pane; on the old `with_pane` paths (the event path, the frame, pointer routing, the
  focus hand-over, the relayout, occlusion) it is the pane the path named.
- **R-2** The active pane changes exactly where `load` was called outside `with_pane`:
  `settle_focus`, `take_tab`, `close_pane_id`, `close_tab_now`, `restore_layout` (1.1). At
  each of them it becomes the same pane as before (`self.model.focused()`), under the same
  condition as before.
- **R-3** A pane id the window does not hold is skipped, as `with_pane` skipped it by returning
  `None`: its events give `Outcome::None`, it is not drawn, the pointer call is dropped, its
  map job is not taken.
- **R-4** The order of effects inside every rewritten function is the old order, statement for
  statement. The only reorderings are the ones 5.5 M3 allows: a geometry copy or an argument
  taken one statement earlier, where nothing observable lies between.
- **R-5** Q-1..Q-4 of 1.6 stay as they are: on the event path the sidebar's view input, the
  title the mark avoids, the focus-mode redraw and a notice all use the event pane.
- **R-6** Every line the hooks print keeps its text and its values: `lamp e2e: move pane=`,
  `wake e2e:`, `key e2e:`, the fall, mark, sidebar and shell hooks. No hook is added or
  removed; no `INKTERM_*` variable is added or removed (AC-9).
- **R-7** A pane's state is created and dropped at the same points as before (`spawn_slot`,
  `insert_slot`, `drop_pane`, the tombstone of `take_tab`). Two differences nobody can
  observe: each window holds one more headless terminal for its whole life (the store's inert
  slot: no child process, no thread, 1 x 1 cells; D-R5-4), and when a window is dropped its
  panes' skins are dropped together with their panes instead of as a separate field (D-R5-5).
- **R-8** `Panes::at` and `Panes::at_mut` for an id the store does not hold are a bug. A debug
  build stops on the `debug_assert!`; a release build reads or writes the inert slot, so the
  call has no effect on any real pane and nothing crashes. Every caller in this spec guards the
  id first (`has`, `get`, `get_mut`) or passes the active pane.
- **R-9** No setting, key binding, menu item, escape sequence, file format, state file, usage
  text or log line changes.

---

## 7. Tests

### 7.1 Unit tests of the store (Part B; `win/panes.rs`, `mod store_tests`, E-P12)

| Test | Pins |
|---|---|
| `a_new_store_holds_its_first_pane_as_the_active_one` | `new`, `active_id`, `has`, `get`, `active`, `each` on one pane |
| `every_id_reads_its_own_slot` | `at` and `get` return the slot of the id asked for (pane and geometry) |
| `activating_a_pane_moves_no_slot` | `activate` changes only the active id; an id not held is ignored |
| `a_write_through_one_id_reaches_only_that_pane` | `at_mut`, `active_mut`, `get_mut`: the wrong-pane trap, stated as a test |
| `the_active_pane_is_never_removed` | `remove` refuses the active pane and an unknown id; removes any other |
| `swapping_the_active_slot_keeps_its_id` | `swap_active` (the tombstone of `take_tab`, the return of `restore_only_tab`) |
| `the_active_pane_comes_first` | `each` order (the contract of `all_panes`), `each_mut` reaches every pane |
| `inserting_a_held_id_replaces_its_slot` | `insert` on an id already held (what `HashMap::insert` did) |

They build panes with `tombstone_pane()` (no child process, no thread) and need no window, no
GPU and no display.

### 7.2 The real path (existing suites; no file under `crates/inkterm-app/tests` changes)

| Suite (stage of `just ci full`) | What it proves for step 5 |
|---|---|
| `e2e-lamp` (3 tests) | split, new tab, focus change, output in a hidden tab: every `lamp e2e: move pane=` line names the right pane and the crossfade runs on it |
| `e2e-wake` (2 tests: T-WAKE, T-KEY) | a wakeup serves only its window; a key typed into pane 1 of a two-pane window marks pane 1 and not pane 2 (AC-11) |
| `e2e-sidebar` (4), `e2e-mark` (1), `e2e-fall` (1), `e2e-wanderer` (1) | the event path of a pane reaches the sidebar, the mark, the fall and the scheduler as before |
| `e2e-reopen` (1), `e2e-settings` (1), `e2e-si` (4), `e2e-audit` (24) | restore of a layout, settings re-apply over all panes, shell integration, the audit regressions (tab moves, closes, B-009) |
| `test` (1796 after Part B) | every unit and integration test, the render goldens, `hook_guard` |
| `wanderer-hook-guard` (14) | the release build carries no hook |

### 7.3 The source-text tests (Part A)

`sound::tests::mech_call_is_first_in_win_key`, `sound::tests::mech_call_site_events`,
`sidebar_keys::tests::focus_mode_ends_with_the_expanded_sidebar`,
`sidebar_keys::tests::the_ime_entry_points_are_gated_by_focus_mode` and
`audit_b_tests::bug_b_002_window_title_falls_back_to_process_and_cwd` pass at commit A (on
BASE code) and at commit B (AC-3, AC-8).

### 7.4 Expected listing counts (D-R5-25)

| Listing | BASE | Commit A | Commit B |
|---|---|---|---|
| default | 1833/50 | 1833/50 | 1841/50 |
| e2e | 784/57 | 784/57 | 792/57 |
| soak | 684/3 | 684/3 | 692/3 |
| `test-unit` passed (ci fast) | 1148 | 1148 | 1156 |
| `test` passed (ci full) | 1788 | not run | 1796 |

Part A adds no test. Part B adds the 8 tests of 7.1 to the app library, which is in all three
listings. No test is removed, renamed or marked `#[ignore]` (`ignored` stays 50 / 57 / 3 and
`test-unit ignored=4`). The spike ran the app's library tests: 676 passed at commit A and 684
at commit B in the default build (3 ignored both times), so the difference of 8 is proven;
the listing totals and the two `ci` counts of the Commit B column follow from it and are
confirmed by AC-6, AC-8 and AC-10 (U-5).

---

## 8. Untouched paths and the session-server code (D-R5-24)

Step 5 does not need the session-server code: the store lives in the app's window code, and a
pane's terminal (`inkterm-term`) is used through the same calls as before. So `inkterm-term`,
`inkterm-mux`, `inkterm-mux-proto` and `docs/specs/session-server.md` are not edited at all,
and the proof is mechanical:

1. **Empty diff** over every path of the "not touched" list of section 0. `U` is the list (80
   paths; verified at BASE: every path exists, W-1 and W-2 print `0`); the array form works in
   `bash` and in `zsh`:
   ```bash
   BASE=1cf5f03
   U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-input crates/inkterm-audio crates/inkterm-config crates/inkterm-app/Cargo.toml crates/inkterm-app/tests crates/inkterm-app/proptest-regressions crates/inkterm-app/src/a11y.rs crates/inkterm-app/src/act/workspace.rs crates/inkterm-app/src/apple_events.rs crates/inkterm-app/src/arch_rules.rs crates/inkterm-app/src/audit_b_tests.rs crates/inkterm-app/src/carry.rs crates/inkterm-app/src/cli.rs crates/inkterm-app/src/close.rs crates/inkterm-app/src/config_bridge crates/inkterm-app/src/config_bridge.rs crates/inkterm-app/src/convert.rs crates/inkterm-app/src/dock.rs crates/inkterm-app/src/export.rs crates/inkterm-app/src/fall.rs crates/inkterm-app/src/hotkey.rs crates/inkterm-app/src/hotkey_panel.rs crates/inkterm-app/src/image_e2e.rs crates/inkterm-app/src/instance.rs crates/inkterm-app/src/ipc.rs crates/inkterm-app/src/keys.rs crates/inkterm-app/src/lamp_pty.rs crates/inkterm-app/src/layout crates/inkterm-app/src/lib.rs crates/inkterm-app/src/logging.rs crates/inkterm-app/src/macos.rs crates/inkterm-app/src/main.rs crates/inkterm-app/src/mark.rs crates/inkterm-app/src/mark_pty.rs crates/inkterm-app/src/menu.rs crates/inkterm-app/src/menu_glue.rs crates/inkterm-app/src/pane.rs crates/inkterm-app/src/paste.rs crates/inkterm-app/src/print.rs crates/inkterm-app/src/responder.rs crates/inkterm-app/src/search.rs crates/inkterm-app/src/secure_input.rs crates/inkterm-app/src/select.rs crates/inkterm-app/src/session_glue.rs crates/inkterm-app/src/settings crates/inkterm-app/src/shell_inject_pty.rs crates/inkterm-app/src/shortcuts.rs crates/inkterm-app/src/sidebar_menu.rs crates/inkterm-app/src/sidebar_pty.rs crates/inkterm-app/src/sidebar_rename.rs crates/inkterm-app/src/soak.rs crates/inkterm-app/src/t_sec_app.rs crates/inkterm-app/src/tab_editor.rs crates/inkterm-app/src/ui_selftest.rs crates/inkterm-app/src/wanderer.rs crates/inkterm-app/src/win/key_e2e.rs crates/inkterm-app/src/win/latency.rs crates/inkterm-app/src/win/latency_e2e.rs crates/inkterm-app/src/win/wake_e2e.rs fuzz Cargo.toml Cargo.lock clippy.toml rustfmt.toml justfile scripts tests/tools ARCHITECTURE.md docs/specs/session-server.md docs/specs/target-architecture.md docs/specs/settings-window.md docs/audit docs/PERF.md .github .config/nextest.toml)
   git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '                         # W-1: 0 (working tree against BASE)
   git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '     # W-2: 0 (no new file there)
   git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '         # H-1: 0 (committed; run after each commit)
   ```
   W-1 and W-2 run before each commit (AC-4, AC-7, before commit C or the amend, AC-12, AC-14);
   H-1 runs after each commit (13.1 to 13.4). `.gitignore` is in H-1 only: its ` M` at BASE
   (pre-existing, never staged) makes the working-tree form non-empty by design.
   `sound.rs` and `sidebar_keys.rs` are not in `U` (Part A edits them); AC-7 proves that Part B
   leaves them alone.
2. **Their tests still run and pass with the same counts as BASE** (the BASE lines are the
   `ss-tests.txt` of AC-0): the function `SS` of section 12.
3. **The full gate.** `just ci full`: `stage test` covers all of the above again;
   `stage bench-session-prov` stays `PASS`.
4. **`arch_rules`** (section 9).

## 9. `arch_rules` impact

None expected. No crate, target, dependency or feature changes; `Panes` is a type of the app's
window module. Gate:
`cargo test -p inkterm-app --lib --locked --offline arch_rules:: 2>&1 | grep -E '^running|^test result'`
prints `running 21 tests` and a line that starts with
`test result: ok. 21 passed; 0 failed; 0 ignored` at commit A and at commit B. A rule that fails
is a stop (the developer does not edit a rule).

---

## 10. (Removed)

The measurement part of draft 1 (a bench A/B of commit A against commit B as a regression
guard, its scratch driver, its verdict, AC-13 and the record R5-REC-3) was dropped by the owner
on 2026-12-07 (D-R5-39), as in step 4 (D-R4-38). The `bench` stage drives one pane in one
window, where BASE never swapped a pane, so it could not have shown the row's gain; that the
swap is gone is proven structurally (AC-7). Step 5 measures nothing beyond the gates of section
12; the bench stages of `just ci full` are recorded as NOT VERIFIED as always (AC-10). The
number of this section is kept so that sections 11 to 21 keep their numbers.

---

## 11. Order of steps

Preconditions (any that fails: stop and report):

- **P-1** `git rev-parse --short HEAD` prints `1cf5f03` and `git log -1 --format=%s` prints
  `docs: step 4 records`. That commit is **BASE**.
- **P-2** `git status --short` prints exactly these 4 lines:
  ```
   M .gitignore
  ?? docs/specs/refactor-handoff.md
  ?? docs/specs/refactor-step1-progress.md
  ?? docs/specs/refactor-step5.md
  ```
- **P-3** `git worktree list | wc -l | tr -d ' '` prints `1`; `cargo nextest --version | head -1`
  prints `cargo-nextest 0.9.152`; `test -x target/r2-list.sh && echo ok` prints `ok`;
  `test -f target/r4-b-artifacts/ci-full-last.txt && test -f target/r4-b-artifacts/loadavg-ci-full.txt && test -f target/r4-b-artifacts/ss-tests.txt && echo ok`
  prints `ok` (the sourced BASE reference of AC-0 item 4, D-R5-22);
  `test -f target/r5-base-keep/e2e-wake.log && cmp target/r5-base-keep/last.txt target/r4-b-artifacts/ci-full-last.txt && echo ok`
  prints `ok` (BASE's `e2e-wake` log and the `last.txt` of its run, copied on 2026-12-07 from
  `target/ci/20261207T092212Z-66025/`, which the CI driver deletes after five more runs,
  `scripts/ci/run.sh:913-923`; D-R5-46). The two patches and their manifests are the spike's:
  `shasum -a 256 target/r5-base-keep/r5-part-a.patch target/r5-base-keep/r5-part-a.sha256 target/r5-base-keep/r5-part-b.patch target/r5-base-keep/r5-part-b.sha256`
  prints exactly these 4 lines (anything else: stop):
  ```
  c4dc6e1e5db392dcdad78c924158ba3a3b56ffa6095c3fde04cee506716b470c  target/r5-base-keep/r5-part-a.patch
  f451fa46c449bfa0d68dff75765adcafe2b923251cd8bf4b8ecb62ea90e350bc  target/r5-base-keep/r5-part-a.sha256
  60808b25f7212dcde043c52ca4df318aa75c2866d327b4b5f513f68b010d7134  target/r5-base-keep/r5-part-b.patch
  2f0db291db3e76f56873935da3d605bb263d5f3ad0ac8b7ba44eb7bb59db9686  target/r5-base-keep/r5-part-b.sha256
  ```
  If one of these four files is missing under `target/r5-base-keep/` (not: present with another
  hash), it is copied back from the second copy (D-R5-47) and the command above is run again:
  `mkdir -p target/r5-base-keep && cp ~/.local/share/inkterm-refactor/r5-base-keep/<file> target/r5-base-keep/<file>`.
  The 4 lines must then be exactly those above; a hash that differs, or a file missing in both
  places: stop. The developer never writes to `~/.local/share/inkterm-refactor/`.
- **P-4** both patches apply to their base: the two `git apply --check` lines of sections 4 and
  5 print `rc=0` when their turn comes (Part B's is checked on the tree at commit A). The
  anchors quoted in 4.1, 4.2 and 5.1 to 5.8 are what the patches replace (spike: each was found
  exactly as often as stated); the developer does not search for them.
- **P-5** `git config --get core.hooksPath; ls .git/hooks | grep -v '\.sample$'` prints nothing.
- **P-6** Commit approval is recorded (D-R5-28): the owner approved step 5 on 2026-12-07, and
  the owner's rule relayed with the request is that the commits of the step are made locally,
  each by the coordinator right after the independent review of its staged diff says PASS,
  with no push and no trailer. The developer never commits: he runs only the staging block of
  13.x, stops and hands off; the coordinator runs the commit block.
- **P-7** The rulings of section 21 are recorded (D-R5-39..D-R5-47); no item is open.

The coordinator line `go ci full` means the owner is at the Mac with the display awake for the
run. The developer starts the `just ci full` of AC-10 only after that line.

Execution order (D-R5-23; the owner's rule of D-R3-83: all code first, heavy gates once): Parts
A and B run only the fast gates before their commits: `just fmt-check`, the builds
(`cargo check` of AC-1 / AC-5, `just clippy`, the release build of AC-0 / AC-9), the listings
(AC-2 / AC-6, compile only), the named `cargo test` filters of AC-3 and AC-8 (seconds each),
`just ci fast` (`fmt-check`, `clippy-fast`, `test-unit`) and `arch_rules` (21 tests). The `test`
stage, every `e2e-*` stage, `wanderer-hook-guard`, the bench stages and the session-server run
of section 8 item 2 run only in step 9, once, on the final tree. BASE gets no `just ci full`
run of its own: its reference is the step 4 record of the same code (D-R5-22).

| # | Step | Done when |
|---|---|---|
| 1 | Live-app listing `before` (19.1) | file written |
| 2 | AC-0 (BASE capture) | as AC-0 |
| 2a | Live-app check `after-1` | `cmp` exits 0 |
| 3 | Part A: the apply block of section 4 | every line prints its value; `just fmt-check` exits 0; `git status --short` prints exactly the 6 lines of block S-A below |
| 4 | Gates of Part A: AC-1, AC-2, AC-3, AC-4 | as stated |
| 4a | Live-app check `after-2` | `cmp` exits 0 |
| 5 | Hand-off of Part A; the staging block of 13.1; stop. The coordinator has the staged diff reviewed and, after review PASS, runs the commit block of 13.1 (P-6) | commit A exists; `target/r5-commit-a.txt` holds its sha |
| 6 | Part B: the apply block of section 5 | every line prints its value; `just fmt-check` exits 0; `git status --short` prints exactly the 35 lines of block S-B below (36 when a D-R5 ruling was recorded in this spec after commit A: then ` M docs/specs/refactor-step5.md` is the last ` M` line, after ` M docs/MAP.md`) |
| 7 | Fast gates of Part B: AC-5, AC-6, AC-7, AC-8, AC-9 (no `just ci full`) | as stated |
| 7a | Live-app check `after-3` | `cmp` exits 0 |
| 8 | Hand-off of Part B; the staging block of 13.2; stop. After review PASS the coordinator runs the commit block of 13.2 | commit B exists |
| 9 | Final heavy block on the committed tree, each gate once: after the line `go ci full`, AC-10 (`caffeinate -dimsu just ci full`), then AC-11, then AC-12; then the final-block report to the coordinator (the outputs of AC-10, AC-11 and AC-12 named there) | every gate as stated; any failure: H-STOP below |
| 9a | Live-app check `after-4` | `cmp` exits 0 |
| 10 | Only after step 9 passed: section 17 of this spec filled (D-R5-37); the staging block of 13.4; AC-14; hand-off of the record; stop. After review PASS the coordinator runs the commit block of 13.4 | commit D exists |

**H-STOP (D-R5-34).** A heavy gate of step 9 that fails (a stop of AC-10, AC-11 or AC-12; step
10 has not started, so section 17 is still unfilled): the
developer stops, reports the failing output and the files named in that gate, and changes
nothing. The coordinator rules the fix: its exact edits, the counts it changes, and whether it
lands as **(a)** a fix-up amend of commit B or **(b)** a new **commit C** (13.3). The developer
then:

1. makes exactly the ruled edits, `cargo fmt --all`, and runs the fast gates of step 7 with the
   counts of the ruling;
2. runs the staging block of 13.3 with the paths the ruling names; stops; the coordinator has
   the staged diff reviewed and, after review PASS, runs the 13.3 commit block of the ruled
   form (a) or (b);
3. moves the artifacts of the failed try aside, with `n` = 1 for the first fix, 2 for the
   second, and so on (exactly):
   ```bash
   n=1; mkdir target/r5-final-try$n && for x in target/r5-b-artifacts/ci-full-last.txt target/r5-b-artifacts/loadavg-ci-full.txt target/r5-b-artifacts/e2e-sound-rerun.txt target/r5-b-artifacts/loadavg-e2e-sound-rerun.txt target/r5-b-artifacts/e2e-wake.log target/r5-b-artifacts/ss-tests.txt; do if [ -e "$x" ]; then mv "$x" target/r5-final-try$n/; fi; done; ls target/r5-final-try$n
   ```
4. runs step 9 again from its start (after a new `go ci full`); a second failure is H-STOP
   again.

Block S-A (`git status --short` after step 3):

```
 M .gitignore
 M crates/inkterm-app/src/sidebar_keys.rs
 M crates/inkterm-app/src/sound.rs
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
?? docs/specs/refactor-step5.md
```

Block S-B (`git status --short` after step 6):

```
 M .gitignore
 M crates/inkterm-app/src/act/app.rs
 M crates/inkterm-app/src/act/edit.rs
 M crates/inkterm-app/src/act/mod.rs
 M crates/inkterm-app/src/act/scroll.rs
 M crates/inkterm-app/src/act/shell.rs
 M crates/inkterm-app/src/act/view.rs
 M crates/inkterm-app/src/app.rs
 M crates/inkterm-app/src/notify.rs
 M crates/inkterm-app/src/win/banner.rs
 M crates/inkterm-app/src/win/config.rs
 M crates/inkterm-app/src/win/events.rs
 M crates/inkterm-app/src/win/fall.rs
 M crates/inkterm-app/src/win/fall_e2e.rs
 M crates/inkterm-app/src/win/frame.rs
 M crates/inkterm-app/src/win/ime.rs
 M crates/inkterm-app/src/win/input.rs
 M crates/inkterm-app/src/win/lamp_e2e.rs
 M crates/inkterm-app/src/win/mark.rs
 M crates/inkterm-app/src/win/mod.rs
 M crates/inkterm-app/src/win/panes.rs
 M crates/inkterm-app/src/win/quickbar.rs
 M crates/inkterm-app/src/win/shell_e2e.rs
 M crates/inkterm-app/src/win/sidebar.rs
 M crates/inkterm-app/src/win/sidebar_e2e.rs
 M crates/inkterm-app/src/win/sidebar_focus.rs
 M crates/inkterm-app/src/win/sidebar_glue.rs
 M crates/inkterm-app/src/win/sidebar_input.rs
 M crates/inkterm-app/src/win/sidebar_menu.rs
 M crates/inkterm-app/src/win/sidebar_rename.rs
 M crates/inkterm-app/src/win/tabbar.rs
 M crates/inkterm-app/src/win/wanderer.rs
 M docs/MAP.md
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
```

Nothing is committed between the steps of one part. A live-app step is never skipped.

---

## 12. Acceptance criteria

Every cargo command that builds, checks, tests, lints or lists is written in full below and
carries `--locked --offline`; `cargo fmt --all` and `cargo nextest --version` take neither flag
and are written as shown. `BASE=1cf5f03`: every command that uses `$BASE` runs in the same shell
call as the assignment `BASE=1cf5f03`, and every command that uses `${U[@]}` in the same shell
call as the `U=(...)` line of section 8 item 1. `CA` stands for `"$(cat target/r5-commit-a.txt)"`
and is typed in full.

Shared shell definitions used below: every shell call that uses `X`, `SS` or `OLD` first runs
that definition line of this block in the same call.

```bash
X='^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) '      # the five absolute-number bench stages
SS() { cargo test -p inkterm-mux --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-mux-proto --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-term --lib --locked --offline -- tests::mirror tests::pty 2>&1 | grep '^test result'; }   # section 8 item 2
OLD() { find crates/inkterm-app/src -name '*.rs' -print0 | xargs -0 perl -0777 -ne 'while (/\b(self|w|win|r)\s*\.\s*(pane|geo|skin|loaded|parked)\b/g) { $n++ } END { print $n+0, "\n" }'; }   # uses of the old working fields (1.3)
```

- **AC-0 BASE capture (before the first edit).** In this order:
  1. `test ! -e target/r5-base-artifacts && echo ok` prints `ok` (else stop).
  2. `target/r2-list.sh target/r5-base-artifacts lib` prints exactly
     `default tests=1833 ignored=50`, `e2e tests=784 ignored=57`, `soak tests=684 ignored=3`.
     Then `cp target/r5-base-keep/e2e-wake.log target/r5-base-artifacts/e2e-wake.log; echo "rc=$?"`
     prints `rc=0` (P-3).
  3. `just ci fast; cp target/ci/last.txt target/r5-base-artifacts/ci-fast-last.txt`; the file
     has `stage test-unit PASS ... passed=1148 failed=0 ignored=4 runner=nextest`.
  4. The full-gate reference of BASE is sourced, not run (D-R5-22). Each line prints the value
     in its comment:
     ```bash
     git diff --name-only fba45f2 1cf5f03 | tr '\n' ' '                                  # docs/specs/refactor-step4.md
     sed -n 1p target/r4-b-artifacts/ci-full-last.txt | grep -c '^ci full FAIL .* sha=fba45f2 .* pass=26 fail=1 skip=2$'   # 1
     cp target/r4-b-artifacts/ci-full-last.txt target/r4-b-artifacts/loadavg-ci-full.txt target/r4-b-artifacts/ss-tests.txt target/r5-base-artifacts/
     grep -c '^stage test PASS .* passed=1788 failed=0 ignored=50' target/r5-base-artifacts/ci-full-last.txt   # 1
     grep -c '^stage ' target/r5-base-artifacts/ci-full-last.txt                         # 29
     awk '$1=="stage"{print $2, $3}' target/r5-base-artifacts/ci-full-last.txt | grep -v ' PASS$' | tr '\n' ';'   # e2e-hotkey SKIP;bench-wanderer FAIL;bench-stroke-gpu SKIP;
     awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r5-base-artifacts/ci-full-last.txt > target/r5-base-artifacts/e2e-sound-final.txt; cat target/r5-base-artifacts/e2e-sound-final.txt   # e2e-sound PASS
     grep -c '^test result' target/r5-base-artifacts/ss-tests.txt                        # 5
     awk '$1 == "logs" { print $2 }' target/r5-base-artifacts/ci-full-last.txt           # target/ci/20261207T092212Z-66025/ (the run the kept log of P-3 comes from)
     grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' target/r5-base-artifacts/e2e-wake.log   # key e2e: focused_marks=2 other_marks=0
     ```
     (`bench-wanderer FAIL` is BASE's own status: an absolute-number gate, ruled NOT VERIFIED
     in step 4, R4-REC-2.)
  5. `cargo build --release --locked --offline -q -p inkterm-app --bin inkterm && cp target/release/inkterm target/r5-base-artifacts/inkterm-release`
     (the binary is never run; AC-9 reads its strings).
  6. The structural numbers of BASE; each line prints the value in its comment:
     ```bash
     OLD                                                                       # 487
     grep -rn 'with_pane' crates/inkterm-app/src | wc -l | tr -d ' '           # 16
     grep -rn 'in_pane(' crates/inkterm-app/src | wc -l | tr -d ' '            # 4
     grep -rn 'parked' crates/inkterm-app/src | wc -l | tr -d ' '              # 22
     grep -rn 'mem::replace' crates/inkterm-app/src/win | wc -l | tr -d ' '    # 9
     grep -rn 'self\.load(' crates/inkterm-app/src/win | wc -l | tr -d ' '     # 6
     grep -rn 'content!(' crates/inkterm-app/src | wc -l | tr -d ' '           # 17
     grep -rn 'struct Restore<' crates/inkterm-app/src | wc -l | tr -d ' '     # 1
     grep -rnE '\bpn\b|\bpgeo\b|\bpslot\b' crates/inkterm-app/src | wc -l | tr -d ' '   # 0 (the names step 5 introduces are free; verified)
     ```
  Any other number or output: stop and report.
- **AC-1 (A) Builds clean.** Each of these three lines prints `rc=0` and then `0`:
  ```bash
  cargo check --locked --offline -p inkterm-app --all-targets > target/r5-check-default.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r5-check-default.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features e2e-hooks > target/r5-check-e2e.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r5-check-e2e.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features soak > target/r5-check-soak.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r5-check-soak.txt
  ```
  and `just clippy` exits 0.
- **AC-2 (A) Listings unchanged.** `target/r2-list.sh target/r5-a-artifacts lib` prints
  `default tests=1833 ignored=50`, `e2e tests=784 ignored=57`, `soak tests=684 ignored=3`. For
  each `n` of `default`, `e2e`, `soak`,
  `diff target/r5-base-artifacts/list-$n.txt target/r5-a-artifacts/list-$n.txt` prints nothing.
- **AC-3 (A) The edited tests pass on BASE code.** Each line prints `1`:
  ```bash
  cargo test --locked --offline -p inkterm-app --lib sound::tests::mech_call 2>&1 | grep -c '^test result: ok. 2 passed; 0 failed; 0 ignored'
  cargo test --locked --offline -p inkterm-app --lib sidebar_keys::tests::focus_mode_ends_with_the_expanded_sidebar 2>&1 | grep -c '^test result: ok. 1 passed; 0 failed; 0 ignored'
  cargo test --locked --offline -p inkterm-app --lib sidebar_keys::tests::the_ime_entry_points_are_gated_by_focus_mode 2>&1 | grep -c '^test result: ok. 1 passed; 0 failed; 0 ignored'
  cargo test --locked --offline -p inkterm-app --lib audit_b_tests::bug_b_002_window_title_falls_back_to_process_and_cwd 2>&1 | grep -c '^test result: ok. 1 passed; 0 failed; 0 ignored'
  ```
  Then `just ci fast; cp target/ci/last.txt target/r5-a-artifacts/ci-fast-last.txt`: every stage
  `PASS`; the file has `stage test-unit PASS ... passed=1148 failed=0 ignored=4 runner=nextest`.
  (Spike: all four passed on BASE code.) A test that fails here: stop and report the assertion
  text; the developer changes neither the test nor the production code.
- **AC-4 (A) Nothing else changed.** Section 9 command: `running 21 tests`, `21 passed`.
  Section 8 item 1 W-1 and W-2 print `0` and `0`. `OLD` prints `486` (the literal of
  `sidebar_keys.rs` is gone; no production line changed).
  `git diff "$BASE" --name-only | LC_ALL=C sort` (working tree, before commit A) prints exactly
  these 3 lines:
  ```
  .gitignore
  crates/inkterm-app/src/sidebar_keys.rs
  crates/inkterm-app/src/sound.rs
  ```
  `git diff "$BASE" --numstat -- crates/inkterm-app/src/sound.rs` prints
  `3	2	crates/inkterm-app/src/sound.rs` and
  `git diff "$BASE" --numstat -- crates/inkterm-app/src/sidebar_keys.rs` prints
  `3	4	crates/inkterm-app/src/sidebar_keys.rs` (the separators are tabs; verified in the spike;
  the unchanged `assert!` line of 4.2 is not counted by `git`).
  `shasum -a 256 -c target/r5-base-keep/r5-part-a.sha256 | grep -vc ': OK$'` prints `0`.
- **AC-5 (B) Builds clean.** The three lines of AC-1 (they overwrite the three files) each print
  `rc=0` and `0`; `just clippy` exits 0 (spike: all four as stated).
- **AC-6 (B) Listings and comments.** `target/r2-list.sh target/r5-b-artifacts lib` prints
  `default tests=1841 ignored=50`, `e2e tests=792 ignored=57`, `soak tests=692 ignored=3`.
  For each `n` of `default`, `e2e`, `soak`,
  `diff target/r5-a-artifacts/list-$n.txt target/r5-b-artifacts/list-$n.txt | grep '^[<>]' | LC_ALL=C sort`
  prints exactly these 8 lines:
  ```
  > inkterm-app win::panes::store_tests::a_new_store_holds_its_first_pane_as_the_active_one
  > inkterm-app win::panes::store_tests::a_write_through_one_id_reaches_only_that_pane
  > inkterm-app win::panes::store_tests::activating_a_pane_moves_no_slot
  > inkterm-app win::panes::store_tests::every_id_reads_its_own_slot
  > inkterm-app win::panes::store_tests::inserting_a_held_id_replaces_its_slot
  > inkterm-app win::panes::store_tests::swapping_the_active_slot_keeps_its_id
  > inkterm-app win::panes::store_tests::the_active_pane_comes_first
  > inkterm-app win::panes::store_tests::the_active_pane_is_never_removed
  ```
  and for each `n`, `diff target/r5-a-artifacts/ign-$n.txt target/r5-b-artifacts/ign-$n.txt`
  prints nothing.
  `grep -rnE '//.*\b(loaded pane|parked|with_pane|in_pane|working fields)\b' crates/inkterm-app/src`
  prints nothing.
- **AC-7 (B) The code is the spec's.** Each command prints the value in its comment:
  ```bash
  OLD                                                                       # 4 (Rig::pane three times in sidebar_pty.rs, Ctx::pane in wanderer.rs)
  grep -rn 'with_pane' crates/inkterm-app/src | wc -l | tr -d ' '           # 0
  grep -rn 'in_pane(' crates/inkterm-app/src | wc -l | tr -d ' '            # 0
  grep -rn 'parked' crates/inkterm-app/src | wc -l | tr -d ' '              # 0
  grep -rn 'mem::replace' crates/inkterm-app/src/win | wc -l | tr -d ' '    # 5 (the four unrelated ones of 1.1 and Panes::swap_active)
  grep -rn 'self\.load(' crates/inkterm-app/src/win | wc -l | tr -d ' '     # 0
  grep -rn 'content!(' crates/inkterm-app/src | wc -l | tr -d ' '           # 17
  grep -rn 'content!(self)\|content!(w)' crates/inkterm-app/src | wc -l | tr -d ' '   # 0
  grep -rn 'struct Restore<' crates/inkterm-app/src | wc -l | tr -d ' '     # 0
  grep -c '^pub(crate) struct Panes {$' crates/inkterm-app/src/win/panes.rs # 1
  grep -c '^    pub(crate) panes: Panes,$' crates/inkterm-app/src/win/mod.rs   # 1
  grep -rnE '\bpn: (crate::layout::tree::)?PaneId\b' crates/inkterm-app/src | wc -l | tr -d ' '   # 64 (the 63 methods of 5.4 and lamp_e2e::moved)
  grep -rnE '\bpgeo\b|\bpslot\b' crates/inkterm-app/src | wc -l | tr -d ' '   # 19 (the nine sites of 5.5 M3)
  git diff CA -- crates/inkterm-app/src | grep -cE '^[+-] *(pub\(crate\) )?use '   # 8 (E-M2 and E-M3, one line out and one in each; the 4 use lines of store_tests)
  git diff --quiet CA -- crates/inkterm-app/src/sound.rs crates/inkterm-app/src/sidebar_keys.rs; echo "rc=$?"   # rc=0
  git diff CA --numstat -- docs/MAP.md                                      # 1	1	docs/MAP.md
  git status --porcelain --untracked-files=all -- crates | grep -c '^??'    # 0 (no new file)
  shasum -a 256 -c target/r5-base-keep/r5-part-b.sha256 | grep -vc ': OK$'   # 0 (the 32 files are the spike's, byte for byte)
  ```
  (Spike: every number above except the manifest line was measured on the patched tree.)
  Section 8 item 1 W-1 and W-2 print `0` and `0`.
  `git diff CA --name-only | LC_ALL=C sort` prints exactly these 33 lines, plus the line
  `docs/specs/refactor-step5.md` at the end only when a D-R5 ruling was recorded in this spec
  after commit A:
  ```
  .gitignore
  crates/inkterm-app/src/act/app.rs
  crates/inkterm-app/src/act/edit.rs
  crates/inkterm-app/src/act/mod.rs
  crates/inkterm-app/src/act/scroll.rs
  crates/inkterm-app/src/act/shell.rs
  crates/inkterm-app/src/act/view.rs
  crates/inkterm-app/src/app.rs
  crates/inkterm-app/src/notify.rs
  crates/inkterm-app/src/win/banner.rs
  crates/inkterm-app/src/win/config.rs
  crates/inkterm-app/src/win/events.rs
  crates/inkterm-app/src/win/fall.rs
  crates/inkterm-app/src/win/fall_e2e.rs
  crates/inkterm-app/src/win/frame.rs
  crates/inkterm-app/src/win/ime.rs
  crates/inkterm-app/src/win/input.rs
  crates/inkterm-app/src/win/lamp_e2e.rs
  crates/inkterm-app/src/win/mark.rs
  crates/inkterm-app/src/win/mod.rs
  crates/inkterm-app/src/win/panes.rs
  crates/inkterm-app/src/win/quickbar.rs
  crates/inkterm-app/src/win/shell_e2e.rs
  crates/inkterm-app/src/win/sidebar.rs
  crates/inkterm-app/src/win/sidebar_e2e.rs
  crates/inkterm-app/src/win/sidebar_focus.rs
  crates/inkterm-app/src/win/sidebar_glue.rs
  crates/inkterm-app/src/win/sidebar_input.rs
  crates/inkterm-app/src/win/sidebar_menu.rs
  crates/inkterm-app/src/win/sidebar_rename.rs
  crates/inkterm-app/src/win/tabbar.rs
  crates/inkterm-app/src/win/wanderer.rs
  docs/MAP.md
  ```
- **AC-8 (B) Fast gates.** Each prints `1`:
  ```bash
  cargo test --locked --offline -p inkterm-app --lib win::panes::store_tests:: 2>&1 | grep -c '^test result: ok. 8 passed; 0 failed; 0 ignored'
  cargo test --locked --offline -p inkterm-app --lib win::panes::tombstone_tests:: 2>&1 | grep -c '^test result: ok. 1 passed; 0 failed; 0 ignored'
  ```
  and the four lines of AC-3 each print `1` again. Then
  `just ci fast; cp target/ci/last.txt target/r5-b-artifacts/ci-fast-last.txt`: every stage
  `PASS`; `test-unit passed=1156 failed=0 ignored=4`. Section 9 command: `running 21 tests`,
  `21 passed`.
- **AC-9 (B) The release build.** The release configuration compiles the other `mod imp` of
  `win/lamp_e2e.rs` (E-A1), which `cargo check` does not see:
  ```bash
  cargo build --release --locked --offline -q -p inkterm-app --bin inkterm; echo "rc=$?"                 # rc=0
  diff <(strings - target/r5-base-artifacts/inkterm-release | grep -E '^INKTERM_[A-Z0-9_]+$' | sort -u) <(strings - target/release/inkterm | grep -E '^INKTERM_[A-Z0-9_]+$' | sort -u) | wc -l | tr -d ' '   # 0
  ```
  The binary is not run.
- **AC-10 (step 9) Gates.** On the committed tree, after the line `go ci full`:
  `caffeinate -dimsu just ci full; cp target/ci/last.txt target/r5-b-artifacts/ci-full-last.txt; /usr/sbin/sysctl -n vm.loadavg > target/r5-b-artifacts/loadavg-ci-full.txt`.
  `test passed=1796 failed=0 ignored=50`; `wanderer-hook-guard passed=14`; `e2e-wake passed=2`.
  Stages `bench`, `bench-wanderer`, `bench-mark`, `bench-sidebar`, `bench-stroke-gpu` are
  absolute-number gates (D-R0-26a): a status or `fail bench` subject differing from BASE is
  recorded in the final-block report as NOT VERIFIED with loadavg, and the developer continues.
  Every other stage except `e2e-sound` must match BASE exactly, in status and in its
  `passed` / `failed` / `ignored` numbers (the `test` stage in status only: its count is the one
  above), or stop; `e2e-sound` follows the rule after the block (the real audio device,
  D-R3-82). The commands:
  ```bash
  X='^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) '
  diff <(awk '$1=="stage"{print $2, $3}' target/r5-base-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound ') <(awk '$1=="stage"{print $2, $3}' target/r5-b-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound ') | grep -c '^[<>]'
  #   prints 0 (no stage is added in step 5; `e2e-hotkey SKIP` is on both sides)
  diff <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' target/r5-base-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound \|^test ') <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' target/r5-b-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound \|^test ') | grep -c '^[<>]'
  #   prints 0 (every e2e stage, esc and the hook guard ran the same number of tests with the same results)
  grep -c '^stage test PASS .* passed=1796 failed=0 ignored=50' target/r5-b-artifacts/ci-full-last.txt   # 1
  diff target/r5-base-artifacts/e2e-sound-final.txt <(awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r5-b-artifacts/ci-full-last.txt)
  #   prints nothing: e2e-sound equals BASE's status; otherwise the rerun below
  diff <(awk '$1=="stage"{print $2, $3}' target/r5-base-artifacts/ci-full-last.txt | grep -E "$X") <(awk '$1=="stage"{print $2, $3}' target/r5-b-artifacts/ci-full-last.txt | grep -E "$X")
  diff <(grep -E '^fail (bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) ' target/r5-base-artifacts/ci-full-last.txt | awk '{print $2, $4}' | sort -u) <(grep -E '^fail (bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) ' target/r5-b-artifacts/ci-full-last.txt | awk '{print $2, $4}' | sort -u)
  #   the last two outputs and both loadavg-ci-full.txt files go into the final-block report, marked NOT VERIFIED
  ```
  The `e2e-sound` rule: when the `e2e-sound-final.txt` diff above printed anything, rerun that
  one stage once, right away, with exactly
  `caffeinate -dimsu just ci full e2e-sound; cp target/ci/last.txt target/r5-b-artifacts/e2e-sound-rerun.txt; /usr/sbin/sysctl -n vm.loadavg > target/r5-b-artifacts/loadavg-e2e-sound-rerun.txt`,
  then `awk '$1=="stage"{print $2, $3}' target/r5-b-artifacts/e2e-sound-rerun.txt` prints
  exactly `e2e-sound PASS` (pass) or exactly `e2e-sound FAIL` (**stop** and report; BASE's
  status is `e2e-sound PASS`, AC-0 item 4). Anything else: stop.
- **AC-11 (step 9) Pane routing on the real path (T-WAKE and T-KEY of step 3).** Right after
  AC-10 (the `e2e-wake` stage of that run):
  ```bash
  log="$(awk '$1 == "logs" { print $2 }' target/r5-b-artifacts/ci-full-last.txt)e2e-wake.log"
  grep -o 'wake e2e: window=busy wakes=[0-9]*' "$log" | sed 's/.*=//'     # b: one line, b >= 20
  grep -o 'wake e2e: window=idle wakes=[0-9]*' "$log" | sed 's/.*=//'     # one line: 0
  grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' "$log"       # one line
  grep -o 'key e2e: focused_marks=[0-9]*' "$log" | sed 's/.*=//'          # f: one line, f >= 1
  grep -o 'other_marks=[0-9]*' "$log" | sed 's/.*=//'                    # one line: 0
  grep -o 'key e2e: error=[a-z-]*' "$log" | wc -l | tr -d ' '              # 0
  cp "$log" target/r5-b-artifacts/e2e-wake.log
  ```
  A key typed into pane 1 of a two-pane window changes pane 2's mark count by 0 and pane 1's by
  at least 1; a wakeup of one window serves no other window. Then
  `grep -c '^stage e2e-lamp PASS .* passed=3 failed=0 ignored=0' target/r5-b-artifacts/ci-full-last.txt`
  prints `1` (the pane named in every lamp move is the right one, 7.2).
- **AC-12 (step 9) Session-server code untouched and passing.** Right after AC-11:
  `SS > target/r5-b-artifacts/ss-tests.txt; diff <(sed -E 's/finished in [0-9.]+s//' target/r5-base-artifacts/ss-tests.txt) <(sed -E 's/finished in [0-9.]+s//' target/r5-b-artifacts/ss-tests.txt)`
  prints nothing; `grep -c '^stage bench-session-prov PASS ' target/r5-b-artifacts/ci-full-last.txt`
  prints `1`; section 8 item 1 W-1 and W-2 print `0` and `0`.
- **AC-13** (Removed with Part M, D-R5-39; the number is kept.)
- **AC-14 (step 10) Record, after the staging block of 13.4.** Each command prints the value in
  its comment:
  ```bash
  grep -c '^### R5-REC-[12] ' docs/specs/refactor-step5.md                                         # 2
  sed -n '/^## 17\. Results/,/^## 18\. Rollback/p' docs/specs/refactor-step5.md | grep -c '<'      # 0 (no placeholder left)
  git diff --cached --name-only                                                                    # docs/specs/refactor-step5.md (the only staged path)
  git diff --name-only                                                                             # .gitignore (the only unstaged change)
  ```
  and section 8 item 1 W-1 and W-2 print `0` and `0`.
- **AC-15 (all parts) Live app.** Every `cmp` of 19.1 exits 0.

---

## 13. Commits

Three commits (A, B, D), four when a heavy-gate fix lands as commit C (H-STOP); commit D holds
the records of section 17 only (D-R5-37). Local only: no push, no trailer of any kind (no
`Co-Authored-By`, no "Generated with" line; D-R5-28); never staged: `.gitignore`,
`docs/specs/refactor-step1-progress.md`, `docs/specs/refactor-handoff.md`, anything under
`target/`. No `git add -A`, `git add .` or `git commit -a`. Each lands only after its acceptance
criteria are met and the independent review of its staged diff against this spec says PASS; the
coordinator then makes it right away (P-6). Each subsection has a **staging block** (the
developer runs it, checks its output, then stops and hands off) and a **commit block** (the
coordinator runs it after the review PASS; every line of it, in order).

`UL` below stands for the two assignment lines `BASE=1cf5f03` and `U=(...)` of section 8 item 1,
typed in full in the same shell call.

### 13.1 Commit A

Staging block:

```bash
git add -- crates/inkterm-app/src/sound.rs crates/inkterm-app/src/sidebar_keys.rs docs/specs/refactor-step5.md
git diff --cached --name-only | LC_ALL=C sort
```

The second command prints exactly these 3 lines (anything else: stop, nothing is committed):

```
crates/inkterm-app/src/sidebar_keys.rs
crates/inkterm-app/src/sound.rs
docs/specs/refactor-step5.md
```

Commit block:

```bash
git commit -F - <<'EOF'
test: step 5 part A, source-text tests no longer depend on the loaded pane

Two tests read the source of Win::key and of the key handler as text.
mech_call_is_first_in_win_key read the first 4000 bytes of Win::key; it
now reads the whole function, and looks for ".release(" instead of
"consumed.release(". focus_mode_ends_with_the_expanded_sidebar
searched for the literal "if self.pane.carry.held() && ..."; it now
finds the same condition through the comment line above it, and accepts
sidebar_focus_validate with an argument.

Both tests assert what they asserted before and pass on the unchanged
production code. No behaviour change: only two test functions.

Spec: docs/specs/refactor-step5.md (section 4, D-R5-21, D-R5-44).
EOF
git log -1 --format=%s    # test: step 5 part A, source-text tests no longer depend on the loaded pane
git rev-parse HEAD > target/r5-commit-a.txt
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.2 Commit B

Staging block (one `git add` line; the paths are the 31 files of section 0, `docs/MAP.md` and
this spec):

```bash
git add -- crates/inkterm-app/src/act/app.rs crates/inkterm-app/src/act/edit.rs crates/inkterm-app/src/act/mod.rs crates/inkterm-app/src/act/scroll.rs crates/inkterm-app/src/act/shell.rs crates/inkterm-app/src/act/view.rs crates/inkterm-app/src/app.rs crates/inkterm-app/src/notify.rs crates/inkterm-app/src/win/banner.rs crates/inkterm-app/src/win/config.rs crates/inkterm-app/src/win/events.rs crates/inkterm-app/src/win/fall.rs crates/inkterm-app/src/win/fall_e2e.rs crates/inkterm-app/src/win/frame.rs crates/inkterm-app/src/win/ime.rs crates/inkterm-app/src/win/input.rs crates/inkterm-app/src/win/lamp_e2e.rs crates/inkterm-app/src/win/mark.rs crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/win/panes.rs crates/inkterm-app/src/win/quickbar.rs crates/inkterm-app/src/win/shell_e2e.rs crates/inkterm-app/src/win/sidebar.rs crates/inkterm-app/src/win/sidebar_e2e.rs crates/inkterm-app/src/win/sidebar_focus.rs crates/inkterm-app/src/win/sidebar_glue.rs crates/inkterm-app/src/win/sidebar_input.rs crates/inkterm-app/src/win/sidebar_menu.rs crates/inkterm-app/src/win/sidebar_rename.rs crates/inkterm-app/src/win/tabbar.rs crates/inkterm-app/src/win/wanderer.rs docs/MAP.md docs/specs/refactor-step5.md
git diff --cached --name-only | LC_ALL=C sort
```

Exactly these 33 lines (anything else: stop, nothing is committed):

```
crates/inkterm-app/src/act/app.rs
crates/inkterm-app/src/act/edit.rs
crates/inkterm-app/src/act/mod.rs
crates/inkterm-app/src/act/scroll.rs
crates/inkterm-app/src/act/shell.rs
crates/inkterm-app/src/act/view.rs
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/notify.rs
crates/inkterm-app/src/win/banner.rs
crates/inkterm-app/src/win/config.rs
crates/inkterm-app/src/win/events.rs
crates/inkterm-app/src/win/fall.rs
crates/inkterm-app/src/win/fall_e2e.rs
crates/inkterm-app/src/win/frame.rs
crates/inkterm-app/src/win/ime.rs
crates/inkterm-app/src/win/input.rs
crates/inkterm-app/src/win/lamp_e2e.rs
crates/inkterm-app/src/win/mark.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/panes.rs
crates/inkterm-app/src/win/quickbar.rs
crates/inkterm-app/src/win/shell_e2e.rs
crates/inkterm-app/src/win/sidebar.rs
crates/inkterm-app/src/win/sidebar_e2e.rs
crates/inkterm-app/src/win/sidebar_focus.rs
crates/inkterm-app/src/win/sidebar_glue.rs
crates/inkterm-app/src/win/sidebar_input.rs
crates/inkterm-app/src/win/sidebar_menu.rs
crates/inkterm-app/src/win/sidebar_rename.rs
crates/inkterm-app/src/win/tabbar.rs
crates/inkterm-app/src/win/wanderer.rs
docs/MAP.md
docs/specs/refactor-step5.md
```

(`docs/specs/refactor-step5.md` is staged in B only if it changed since commit A, by a
coordinator ruling recorded in section 14; if it did not change, the list has 32 lines, without
that line, and the `git add` reports nothing for it.)

Commit block:

```bash
git commit -F - <<'EOF'
refactor: step 5 part B, the window keeps its panes in a store keyed by PaneId

Win held one pane in working fields (pane, geo, skin, loaded) and the
others in a map (parked); code that needed another pane swapped it in
with Win::load / Win::with_pane and back. A method that read self.pane
worked on whichever pane happened to be loaded.

Win now holds Panes: one Slot (pane, geometry, skin) per PaneId, with
one of them marked active (the pane with the keys). Nothing is swapped:
load, with_pane, the Restore guard and in_pane are deleted. The methods
that can run for a pane other than the active one (63) take the pane id
as their first parameter pn; the event path, the frame and pointer
routing pass the pane they work on, everything else the active pane.
content! takes the pane id.

No behaviour change. Not observable: no per-frame moves of pane state in
windows with several visible panes; one more headless terminal per
window (the store's inert slot for an id it does not hold).

Tests: eight unit tests of the store.

Spec: docs/specs/refactor-step5.md (sections 5 and 6, D-R5-1..D-R5-18,
D-R5-36, D-R5-38).
EOF
git log -1 --format=%s    # refactor: step 5 part B, the window keeps its panes in a store keyed by PaneId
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
git log -1 --format=%s    # refactor: step 5 part B, the window keeps its panes in a store keyed by PaneId
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

Commit block, form (b), commit C (the coordinator; the two angle-bracket fields are copied
verbatim from the ruling: its one-line summary and its D-R5 id):

```bash
git commit -F - <<'EOF'
fix: step 5, <the ruling's one-line summary>

Fix of a heavy gate of step 9 (H-STOP), as ruled by the coordinator.

Spec: docs/specs/refactor-step5.md (D-R5-34, <the ruling's D-R5 id>).
EOF
git log -1 --format=%s    # fix: step 5, <the ruling's one-line summary>
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.4 Commit D (records)

Runs in step 10, only after step 9 passed and section 17 is filled (D-R5-37). Staging
block:

```bash
git add -- docs/specs/refactor-step5.md
git diff --cached --name-only | LC_ALL=C sort    # exactly docs/specs/refactor-step5.md
```

Then AC-14; anything else: stop, nothing is committed.

Commit block (the coordinator, right after the review PASS of the staged diff):

```bash
git commit -F - <<'EOF'
docs: step 5 records

Fill section 17 of the step 5 spec: the commits of step 5, the test
listings of BASE, commit A and commit B, and the coordinator rulings of
the run. Records only: step 5 measures nothing (no bench A/B run).

Spec: docs/specs/refactor-step5.md (section 17, D-R5-37, D-R5-39).
EOF
git log -1 --format=%s    # docs: step 5 records
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

---

## 14. Decisions

| ID | Decision | Reason |
|---|---|---|
| D-R5-1 | Scope is migration row 5 only: the load/park swap is replaced by a per-pane store keyed by `PaneId`. Whatever the architecture pages imply beyond the row is listed in section 21, not built | The request; one change per step |
| D-R5-2 | The store is one new type, `Panes`, in the existing file `win/panes.rs`; `Slot`, `Taken`, `Adopted`, `take_slot` and `rid` stay as they are. No new file, no new crate | The file already owns the pane slots; row 7 (`inkterm-core`) is a later step |
| D-R5-3 | `Panes` keeps `Vec<(PaneId, Slot)>` in joining order and looks an id up by a linear search; not a `HashMap` | A window holds a handful of panes; no hashing on every access; a fixed iteration order |
| D-R5-4 | `Panes` holds one inert slot `void` (a tombstone pane, the first pane's geometry, a new skin). `at` / `at_mut` return it for an id the store does not hold | The workspace lints forbid `unwrap`, `expect` and panics in non-test code (1.4); 487 uses would otherwise each need an `Option`. Cost: one headless terminal per window (R-7) |
| D-R5-5 | `Win.pane`, `Win.loaded`, `Win.parked`, `Win.geo` and `Win.skin` are replaced by the single field `Win.panes`, placed where `pane` / `loaded` / `parked` were. The skins are then dropped with their panes when a window is dropped | One owner of per-pane state; nothing reads the old drop order (skins hold no window resource that another field's drop needs; unverified, U-11) |
| D-R5-6 | Two families of accessors: `get` / `get_mut` return `Option` (for an id that may be gone: events, frames, pointer); `at` / `at_mut` / `active` / `active_mut` are total and carry a `debug_assert!` (for an id the caller has checked or the active pane) | The call sites stay as short as the old field reads; a wrong id is loud in debug builds and harmless in release (R-8) |
| D-R5-7 | The notion "active pane" stays: `Panes::active` is the id of the pane with the keys. `activate` ignores an id the store does not hold; `remove` refuses the active pane; `swap_active` exchanges the active slot and keeps its id | Exactly what `load` guaranteed (`load` returned early for an id that was not parked; the loaded pane was never in `parked`) |
| D-R5-8 | The parameter that names the pane a method works on is called `pn`, of type `PaneId`, and is the first parameter after the receiver | `pn` occurs nowhere in the app's source at BASE (AC-0 item 6), so it clashes with no parameter or local; `id` and `pane` are taken in many of the methods |
| D-R5-9 | `pn` is added to the 63 methods of table 5.4: the pane-bound methods that can run for a pane other than the active one (set S of 1.3) minus `pane_events` and `mark_finished`, whose parameter `id` already is that pane. The 57 methods of set A and every other method keep their signatures and use the active pane | The smallest signature change that removes the implicit pane from every path that had `with_pane` above it; keyboard, IME and menu code never ran for another pane |
| D-R5-10 | Rule M1 (5.5): one fixed spelling per old token and place | No choice for the developer; a reviewer can check the diff by pattern |
| D-R5-11 | Rule M2: `at` / `active` first; `_mut` only where the compiler asks for it | The compiler decides mutability, not the developer |
| D-R5-12 | Rule C1: the pane argument of a call is fixed by the function the call is written in | Same |
| D-R5-13 | Rule M3: borrow errors are answered by one `let` above the statement, in one of two forms: F1 (one mutable borrow of the slot, `pslot`) or F2 (a copy of the geometry, `pgeo`). The nine sites are listed in 5.5 with their text | The spike found exactly nine E0502 sites and each fits a form; draft 1's third form (hoisting an argument) was never needed and is gone |
| D-R5-14 | Rule M4: clippy suggestions are applied as given on lines this step wrote; one `#[allow]` is decided in advance (`update_content`); anything else is a stop | Same |
| D-R5-15 | Rule M5: nothing beyond 5.1 to 5.8; a failing or non-compiling existing test is a stop | Scope control |
| D-R5-16 | The quirks Q-1..Q-4 (1.6) are kept exactly: the nine window-level readers reached from the event path take `pn` and read that pane, as they read the loaded pane before | "User-visible behaviour must be identical"; changing which pane they read is a behaviour change and belongs to O-3 |
| D-R5-17 | The accessors of 1.2 (`all_panes`, `all_panes_mut`, `has_pane`, `pane_ref`, `pane_mut`, `slot_view`, `slot_geo`, `each_skin`, `insert_slot`, `drop_pane`) keep their names and signatures; their bodies read the store. `all_panes` still yields the active pane first | About 75 callers stay untouched |
| D-R5-18 | Every old `with_pane(id, ..)` becomes a guarded direct call: `if self.panes.has(id) { .. }` or `if let Some(slot) = self.panes.get_mut(id) { .. }` | `with_pane` returned `None` and ran nothing for an id the window did not hold (R-3) |
| D-R5-19 | Part B changes the code of no existing test function (one doc line of `tombstone_tests`, E-P11, is the only edit inside a test module besides the new `store_tests`) | The tests that passed on BASE are the proof that behaviour is unchanged |
| D-R5-20 | No new characterization test at BASE: the existing real-path suites already drive several panes, tabs and windows (section 4, 7.2), and a window cannot be built in a unit test | A new e2e hook would be new production code in a step that must not change behaviour |
| D-R5-21 | Part A makes the two source-text tests independent of byte offsets and of the spelling `self.pane` before the rewrite, on BASE code | Otherwise Part B would have to edit tests in the same commit as the code they guard |
| D-R5-22 | BASE gets no `just ci full` run: `1cf5f03` differs from `fba45f2` only in `docs/specs/refactor-step4.md`, so step 4's final-block artifacts are the reference | Saves one 30-minute run (as D-R4-22) |
| D-R5-23 | Order: all code first with fast gates, each heavy gate once on the final tree | The owner's rule (D-R3-83) |
| D-R5-24 | Heavy gates: `caffeinate -dimsu just ci full` (AC-10), the wake and key checks of step 3 on its `e2e-wake` log (AC-11), the session-server check (AC-12); empty-diff gates W-1, W-2, H-1 over the 80 paths of `U` | The step touches pane routing; the session-server work must not be disturbed |
| D-R5-25 | Expected counts: Part A adds no test; Part B adds the 8 store tests to all three listings | 7.4 |
| D-R5-26 | (Superseded by D-R5-39.) Draft 1 specified an optional bench A/B, Part M | - |
| D-R5-27 | (Superseded by D-R5-39.) Draft 1's design of Part M | - |
| D-R5-28 | Commits are local, made by the coordinator right after each one's own review PASS; no push; no trailer of any kind | The owner's rule relayed with the request (P-6) |
| D-R5-29 | Living docs: one line of `docs/MAP.md`. `ARCHITECTURE.md` (it does not mention the mechanism), `docs/specs/target-architecture.md` and the vault page are not edited | Smallest true update; stale architecture pages are O-4 |
| D-R5-30 | The 31-file list, the sets S and A and table 5.4 were computed from the source text by a call-graph script and then confirmed by the compiler in the spike: the patch changes exactly those 31 files and `docs/MAP.md`, and no other signature was needed | D-R5-40 |
| D-R5-31 | Rust text in this spec is normative up to `cargo fmt --all` | The formatter is the house style |
| D-R5-32 | The live app is hands-off; it is identified by executable path in a `before` listing and compared after every part (19.1) | Owner rule |
| D-R5-33 | STOP rule (19.3): the developer never decides | Owner rule of 2026-12-03 |
| D-R5-34 | H-STOP: a failed heavy gate is ruled by the coordinator as an amend of B or a commit C | As D-R4 H-STOP |
| D-R5-35 | Structural gates prove the deletion: `OLD` 487 to 486 to 4, and the counts of AC-7 | "Removes the wrong-pane trap" is a claim about code that no longer exists; it is checked as such |
| D-R5-36 | The debug hook `lamp_e2e::moved` takes `pn`; the line it prints is unchanged | It read `win.loaded` and `win.skin` |
| D-R5-37 | Section 17 is filled after step 9 and committed as commit D, records only | As D-R4-49 |
| D-R5-38 | The macro `content!` takes the pane id as its second argument | It read `$s.loaded` |
| D-R5-39 | **Owner ruling (2026-12-07), closes O-1:** Part M (the bench A/B) is dropped with everything tied to it: its driver, AC-13, the record R5-REC-3, steps 9b and 9c. Section 10 keeps only a note; commit D stays records only | As D-R4-38; the bench cannot show the row's gain |
| D-R5-40 | **Coordinator ruling (2026-12-07), closes O-2 as (b):** the spec author ran a throw-away spike in a `git archive` copy of `1cf5f03` outside the repository, applied both parts by the rules of draft 1, and ran `cargo check` (default, `e2e-hooks`, `soak`), `just clippy`, the release build and the library unit tests until clean; the copy was removed. Its result is the normative text of both parts: `target/r5-base-keep/r5-part-a.patch` and `r5-part-b.patch` with their sha256 manifests (P-3). The developer applies the patches and never rewrites by rule | The developer never decides; a rule-driven rewrite of 31 files would have meant repeated stops |
| D-R5-41 | **Coordinator ruling, closes O-3:** the nine window-level readers keep `pn`, and `sidebar_status` / `sidebar_output` / `sidebar_cwd` keep `pn` and `id`, in step 5; the cleanup and any change to Q-1..Q-3 is a follow-up step 5b with its own spec | Out of scope: it changes behaviour |
| D-R5-42 | **Coordinator ruling, closes O-4:** the stale parts of `docs/specs/target-architecture.md` and of the vault page are a docs follow-up after commit B | Out of scope (D-R5-29) |
| D-R5-43 | **Coordinator ruling, closes O-5:** Q-4 stays exactly as at BASE (a notice raised on the event path of a pane is stored on that pane), like Q-1..Q-3; the independent review of this spec follows this draft | Owner rule: identical behaviour |
| D-R5-44 | Part A has a third edit: the needle `consumed.release(` of `mech_call_is_first_in_win_key` becomes `.release(` | Spike finding: after Part B rustfmt breaks the line before `.release(`, and the test fails with the old needle; `.release(` occurs once in `Win::key` on both trees and after the `mech_event` call |
| D-R5-45 | The wheel caller of E-I2 is written as one `if let ... && self.panes.has(t)` condition; `update_content` carries the `too_many_lines` attribute of 5.5 M4 | Spike finding: the only two clippy lints; the first answer is clippy's own suggestion |
| D-R5-46 | The inputs that must outlive the CI driver's retention and the spike live in `target/r5-base-keep/`: BASE's `e2e-wake.log` and `last.txt`, the two patches, the two manifests. P-3 checks them by hash | Coordinator ruling; `scripts/ci/run.sh` keeps only the newest 5 run folders |
| D-R5-47 | **Coordinator ruling (2026-12-07), closes O-6 as (a)+(b):** `target/r5-base-keep/` stays the place the build reads; the two patches and the two manifests also lie in `~/.local/share/inkterm-refactor/r5-base-keep/` (copied and their four sha256 values verified there on 2026-12-07). P-3 restores a missing file from that copy and re-checks the hashes | `target/` is untracked and `cargo clean` deletes it; the patches can otherwise be rebuilt only by repeating the spike |
| D-R5-48 | Review PASS (2026-12-07) with two wording fixes and no change of content: the M1 paragraph of 5.5 counts the 9 sites outside `impl Win` as `app.rs` 6 and the `e2e-hooks` files 3 (it said 5 and 4), and the status line says reviewed | Review finding; the BASE source has 6 such uses in `app.rs` and one in each of the three files (verified by grep) |

## 15. Unverified statements (collected)

The spike (D-R5-40) proved the build-time statements of draft 1; they are listed with their
result so that nothing silently changes status. What stays unverified needs the real gates
(the app's integration and e2e tests never ran outside `just ci`).

| # | Statement | Status | Checked by |
|---|---|---|---|
| U-1 | The tree compiles after Part B in the default, `e2e-hooks`, `soak` and release configurations | **proven (spike)**: three `cargo check --all-targets` runs `rc=0`, 0 warnings; release build `rc=0` | AC-5, AC-9 again in the repository |
| U-2 | Table 5.4, set A and the 31-file list are complete and exact | **proven (spike)**: the patch changes exactly those files; `pn` count 64 | AC-7 |
| U-3 | Every borrow error fits a closed form | **proven (spike)**: nine E0502 sites, forms F1 and F2 only (5.5 M3) | AC-7 (`pgeo` / `pslot` on 19 lines) |
| U-4 | `just clippy` is clean | **proven (spike)** with the two answers of 5.5 M4 | AC-5 |
| U-5 | The counts of 7.4 after Part B | **partly proven (spike)**: the library runs 8 more tests (676 to 684, default build). The listing totals 1841 / 792 / 692 and `test-unit` 1156, `test` 1796 were not run | AC-6, AC-8, AC-10 |
| U-6 | The five source-text tests of 7.3 pass after Part B | **proven (spike)** after the third edit of Part A (D-R5-44); without it one of them failed | AC-8 |
| U-7 | The structural numbers after Part B (`OLD` 4, `pn` 64, `use` lines 8, `content!(` 17, `mem::replace` 5, the zeros of AC-7) | **proven (spike)** | AC-7 |
| U-8 | (Removed with Part M, D-R5-39) | - | - |
| U-9 | The memory and frame cost of the inert slot and of the lookup in `Panes::at` is not measurable | **not verified** (no A/B is run, D-R5-39) | the `bench` stage of AC-10 runs once and is recorded NOT VERIFIED, as every absolute gate |
| U-10 | `swap_active`, `each`, `each_mut` and the `impl Iterator` accessors compile as written | **proven (spike)** | AC-5 |
| U-11 | Dropping the skins together with their panes (D-R5-5) has no observable effect | **not verified** | AC-10 (every stage closes windows); review |
| U-12 | Q-1..Q-4 are preserved: no test pins them; they follow from M1 applied mechanically | **not verified** by a test | review of commit B against 1.6 |
| U-13 | No method of table 5.4 is reached with a `pn` the store no longer holds | **not verified** on the real path (computed, 1.3; the library tests reach no such call) | the `debug_assert!` of `at` in the debug e2e runs of AC-10 |
| U-14 | The integration and e2e suites (`crates/inkterm-app/tests`, every `e2e-*` stage, the render goldens) pass on the patched tree | **not verified**: the spike ran only the library unit tests | AC-10, AC-11 |
| U-15 | The release binary carries the same `INKTERM_*` names as BASE's | **not verified**: the spike built the release binary but had no BASE binary to compare | AC-9 |

## 16. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| A rewritten body reads the active pane where it must read `pn` (or the reverse) | The wrong pane is drawn, typed into or marked: the very trap the step removes, introduced by hand | M1 and C1 leave one spelling per place: the body of a 5.4 method contains no `self.panes.active`, and the reviewer checks exactly that for each of the 65 bodies; `e2e-lamp`, T-KEY and `e2e-sidebar` run the paths |
| The patch files are lost or altered before the build (`target/` is untracked; `cargo clean` deletes it) | Part B cannot be applied, or a different text is applied | P-3 checks the four sha256 values; the manifests are checked after each apply; a missing file is restored from the second copy and re-checked (P-3, D-R5-47) |
| The computed sets are wrong | A method lacks `pn` or a file is missing from the list | Proven exact in the spike (U-2); AC-7's name list and manifest |
| A pane closes while one of its own calls is running | `at(pn)` reaches the inert slot | Computed as impossible (U-13); `debug_assert!` in debug runs; harmless in release (R-8) |
| Collision with the session-server work | WP-SS breaks | No file of the three crates is edited; section 8, AC-12 |
| The lookup in `Panes::at` costs frame time | Latency regression | A scan over a `Vec` of a few entries; not measured (D-R5-39); the `bench` stage of AC-10 is recorded |
| A test disturbs the owner's running Inkterm | Lost work | Tests run only through `just ci` (isolated state); live-app listing before and after every part; no signal by name (19.1) |
| The `e2e-sound` stage flakes on the real audio device | A false stop | The rerun rule of AC-10 (D-R3-82) |

## 17. Results

Filled in step 10, after step 9 passed, by the developer from the named files only, and
committed as commit D (13.4, D-R5-37). Every angle-bracket placeholder below is replaced, no
other text is typed. The two headings below are unique in this file.

### R5-REC-1 Commits and counts

BASE `1cf5f03`; commit A `<short sha of commit A>`; commit B `<short sha of commit B>`; commit C `<short sha of commit C, or the word none>`.

| Listing | BASE | Commit A | Commit B |
|---|---|---|---|
| default | <t>/<i> | <t>/<i> | <t>/<i> |
| e2e | <t>/<i> | <t>/<i> | <t>/<i> |
| soak | <t>/<i> | <t>/<i> | <t>/<i> |

(each cell is tests/ignored: tests = `wc -l target/r5-SIDE-artifacts/list-NAME.txt | awk '{print $1}'`,
ignored = `wc -l target/r5-SIDE-artifacts/ign-NAME.txt | awk '{print $1}'`, with SIDE `base`,
`a`, `b` for the columns BASE, Commit A, Commit B and NAME `default`, `e2e`, `soak` for the rows.
Commit A: `git rev-parse --short "$(cat target/r5-commit-a.txt)"`. Commit B:
`git log --format=%h --grep='^refactor: step 5 part B' -1`. Commit C:
`git log --format=%h --grep='^fix: step 5' -1`, or the word `none` when that prints nothing.
This paragraph stays as written.)

### R5-REC-2 Coordinator rulings

<one line per ruling of the run, copied from the coordinator's message: date, what was ruled, its D-R5 id; or the word None>

## 18. Rollback

Parts A and B are one commit each, and an H-STOP fix is commit C or an amend of B; there is no
data, file-format or state migration (no setting, no state file and no file syntax changes);
the shipped app (`/Applications/Inkterm.app`) is not built, replaced or signalled by any step.
Commit D changes this spec only.

- **Triggers:** an AC count that differs; a non-empty diff of section 8 item 1; a ci stage
  whose status or test counts differ from BASE's; any behaviour
  report from the owner (a pane that shows another pane's text, cursor, title, notice or
  selection; keys or the pointer reaching the wrong pane; a wrong pane after a tab move, a
  close or a restore).
- **Before a commit:** the developer does not restore anything on his own; he reports the state
  and the coordinator decides.
- **After commit B:** `git revert --no-edit <commit B>` brings back the working fields, `load`,
  `with_pane` and `in_pane` and keeps the Part A test edits (they pass on both forms); about 2
  minutes plus one rebuild. After commit D: revert D, then C when it exists, then B. Commit A
  is reverted only if its test edits themselves are unwanted (`git revert --no-edit <commit A>`
  after B's revert). A revert is a new commit: the developer only proposes the exact command;
  it runs after a fresh owner approval relayed by the coordinator.
- **Verify the rollback of B:** `OLD` (section 12) prints `486`;
  `grep -c 'pub(crate) fn with_pane' crates/inkterm-app/src/win/panes.rs` prints `1`;
  `grep -c 'struct Panes' crates/inkterm-app/src/win/panes.rs` prints `0`; the four lines of
  AC-3 print `1`; `just ci fast` gives `test-unit ... passed=1148`.

## 19. Constraints for the implementer

### 19.1 The live app (D-R5-32)

- The live app is **any process whose executable path is under `/Applications/Inkterm.app`**.
  It, its config (`~/.config/inkterm/`), state, logs and
  `$(getconf DARWIN_USER_TEMP_DIR)inkterm-<uid>/` are hands-off: not written, not signalled, not
  read beyond the listing below. No pid is assumed anywhere.
- Listing, taken when no test of ours runs (`<name>` is `before`, `after-1`, `after-2`,
  `after-3`, `after-4`, as section 11 says):
  ```bash
  { for p in $(pgrep -x inkterm); do printf '%s %s\n' "$p" "$(ps -o comm= -p "$p")"; done; ls -l "$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/" 2>/dev/null; } > target/r5-liveapp-<name>.txt
  cmp target/r5-liveapp-before.txt target/r5-liveapp-after-<n>.txt
  ```
  A difference: stop and report; nothing is "fixed". (If the owner restarts the app during the
  work the pid line differs: that is reported, and the coordinator rules a new `before`.)
- No `pkill`, `killall` or `kill` by name. `kill <pid>` only for a pid whose
  `ps -o comm= -p <pid>` path is under this repository's `target/`, and only on a coordinator
  ruling. **Never a pid whose path is under
  `/Applications`.**
- Not run in step 5: `cargo run`, `just run`, `just bundle`, `just dist`, `just bench` (bare),
  `just soak`, `just latency-owner`, `tests/tools/baseline.sh`, any `inkterm` binary by hand
  (the release binaries of AC-0 and AC-9 are built and read with `strings`, never started).
- App starts happen only through `just ci ...` (isolated state and configuration). The store tests of E-P12 start no app,
  no window and no child process.

### 19.2 Repository rules

- Only the commits of section 13; no push, no stash, no `git worktree`, no `--no-verify`.
- No new crate or dependency; `Cargo.lock` byte-identical; no tool install.
- Only the files of section 0 are written in the repository; scratch only under `target/`
  (names `r5-*`). `target/r5-base-keep/` is read only: the developer never writes or deletes
  a file in it.
- No test is marked `#[ignore]`; no `std::env::temp_dir()` call is added.
- No file is created, renamed or deleted in the repository.

### 19.3 STOP rule (D-R5-33)

The developer stops, changes nothing further and reports to the coordinator (what was run, the
exact output, the state of the tree) when:

- a precondition fails, or an anchor is not found exactly as often as stated;
- a command prints something other than its expected output and the spec names no next action;
- a patch does not apply, a manifest line is not `OK`, or a sha256 of P-3 differs;
- the compiler reports any error or warning on the patched tree;
- `clippy` or `rustfmt` asks for a change this spec does not contain (an `#[allow]` other than
  the one of M4, a visibility change, a different signature, an import, a rewritten test);
- an existing test fails;
- anything requires a choice between two ways of doing it.

A stop is never resolved by the developer's own judgement, by a re-run "to see", by editing an
expectation, or by editing a file outside section 0. The coordinator's ruling is written into
section 14 as a new D-R5 id before the work continues.

## 20. Definition of done

- AC-0..AC-12, AC-14 and AC-15 met (AC-13 was removed); the outputs are in the hand-offs of Parts A and B and the final-block report
  of step 9 (with the NOT VERIFIED bench records of AC-10); section 17 filled and committed as
  commit D (AC-14).
- `Win.pane`, `Win.geo`, `Win.skin`, `Win.loaded`, `Win.parked`, `load`, `with_pane`, `Restore`
  and `in_pane` no longer exist; every pane of a window lives in `Panes` under its `PaneId`;
  the 63 methods of 5.4 name their pane.
- No existing test function was edited in Part B; the listings differ from BASE by exactly the
  8 store tests.
- Independent review of each commit's diff against this spec says PASS; the commits as in
  section 13 (A, B, D, and C only after an H-STOP ruling), each made by the coordinator after
  its review PASS.
- `inkterm-term`, `inkterm-mux`, `inkterm-mux-proto` and every other path of `U` byte-identical
  to BASE.
- The live-app listing is identical before and after.

---

## 21. Open for coordinator

O-1..O-6 are closed by rulings of 2026-12-07; they stay listed with the decision that closed
them. No item is open.

| # | Item | Status |
|---|---|---|
| O-1 | Part M, the bench A/B: run it or drop it (about 75 to 80 minutes; it could not show the row's gain) | **Closed (D-R5-39, owner):** dropped with everything tied to it |
| O-2 | The body rewrite was rule-driven and had not been compiled | **Closed (D-R5-40, coordinator):** the spike was run; both parts are exact text (patches with sha256), every build-time statement is proven (section 15) |
| O-3 | Nine window-level readers carry a pane id they should not need; three sidebar methods carry `pn` and `id`; Q-1..Q-3 read window-wide values from the event pane | **Closed (D-R5-41, coordinator):** follow-up step 5b, out of scope |
| O-4 | `docs/specs/target-architecture.md` and the vault page say more than row 5 (per-pane UI state inside `inkterm-core`, row 7) and cite lines that vanish after commit B | **Closed (D-R5-42, coordinator):** docs follow-up |
| O-5 | No independent review yet; Q-4 (a notice from a background pane's event is stored on that pane) undecided | **Closed (D-R5-43, coordinator):** BASE behaviour is kept exactly; the independent review follows this draft |
| O-6 | **Where the exact text of Part B lives.** It is `target/r5-base-keep/r5-part-b.patch` (5049 lines) with a sha256 manifest, referenced by hash from P-3, not printed in this spec; `target/` is untracked, so `cargo clean` or a manual cleanup deletes it, and the reviewer has to open the patch next to the spec. Alternatives: (a) keep it so; (b) also copy the four files to a second place outside `target/` that the coordinator names; (c) print the patch as an appendix of this spec (about 5000 more lines, committed with commit A) | **Closed (D-R5-47, coordinator):** (a) plus (b); the second copy is `~/.local/share/inkterm-refactor/r5-base-keep/` |
