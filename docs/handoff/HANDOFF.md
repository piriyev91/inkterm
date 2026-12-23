# Inkterm hand-off (2026-12-09)

> **Historical.** bugfix-1 and bugfix-2 are done and merged. The current state is in `AGENTS.md`.

Entry point for whoever continues the work from a fresh clone of the repository. Every fact
below names its source. "verified" = checked on 2026-12-09 by a read-only command in the owner's
checkout; "sourced" = taken from a spec or record, not re-checked; **NOT VERIFIED** = could not
be confirmed.

## 1. Current state

- Branch `session-server`. HEAD = the hand-off commit (the one that adds this file; its parent
  is `a46a877` "docs: bugfix-1 spec"); BASE of bugfix-1 is HEAD at build start (A1 23.2).
- **Refactor steps 0-9 are done and committed** (verified: `git log`):

  | Step | Commits |
  |---|---|
  | 0 | `e00c798` |
  | 1 | `f2f9665` (A), `135d9a6` (C), `d9332be` (D); part B empty by rule |
  | 2 | `4d31656`, `45df030` |
  | 3 | `948cdbe`, `bc2be0b`, `cfffbe2` |
  | 4 | `9440500`, `c45179d`, `e02f594` |
  | 5 | `005ea11`, `bfb88a7`, `ef3aa26` |
  | 6 | `e25266e`, `1985f92`, `6a14212` |
  | 7 | `97c91fe`, `b30d62c`, `9000c90` |
  | 8 | `22ec201`, `bac157f`, `a75f524` |
  | 9 | `236101a`, `8bec082`, `9a3cc82` (records) |

  Step 10 (render-thread spike) did not run: step 9's acceptance was met under ruling R9-H1
  (`docs/specs/refactor-step9.md:1671`, `:1701`, `:1703`; D-R9-50).
- **Bug hunt done: 29 findings** (TS-1..TS-8, SK-1..SK-7, SS-1..SS-5, MR-1..MR-7, VS-1, VS-2)
  in `docs/handoff/bughunt/ALL.md`; per-area files next to it (section 6).
- **bugfix-1 spec written**: `docs/specs/bugfix-1.md`, draft 3, decisions D-BF1-1..D-BF1-79.
  It fixes 14 bugs in code commits A-E (A: SK-1, SK-2 + real-window test layer T-WIN;
  B: SS-1..SS-4; C: TS-3, TS-2, TS-8; D: SK-3; E: TS-1, TS-4, VS-1, TS-7) and a records
  commit F. The other 15 are decided for `bugfix-2` in its section 21; MR-1 is the first commit
  of `bugfix-2` (D-BF1-77), MR-2 next (D-BF1-78).
- Review status: draft 3 was reviewed on 2026-12-08 with verdict PASS; the reviewer's text
  notes N1 and U-12 are applied. Amendment A1 (section 23, 2026-12-09) has not been reviewed
  (spec status header).
- **bugfix-1 is NOT built.** The visible-window tests on the draft 3 tree did not run
  (U-1, NOT VERIFIED); AC-9 is the gate for Part E (`docs/specs/bugfix-1.md` section 12,
  D-BF1-71). Until AC-9 passes, TS-1, TS-4 and VS-1 are not called fixed (section 20).
- Working tree: the hand-off commit commits every change that was open (`.gitignore` with its
  `dist/` line, the A1 amendment, `docs/handoff/`, and the two specs below), so the tree at
  BASE is clean (A1 section 23.2). `docs/specs/refactor-handoff.md` and
  `docs/specs/refactor-step1-progress.md` are **historical**: they describe the state of
  2026-12-01 / 2026-12-04 and cite commit ids from before a history rewrite (e.g. step 0 is
  `a4d8d4f` there, `e00c798` on the branch). Do not follow them as current state.

## 2. Next step: build bugfix-1

The spec is normative; follow its sections 0, 11, 12, 13 and 19 exactly, with **Amendment A1
(`docs/specs/bugfix-1.md` section 23)** in force where it restates a check. A1 handles the
history rewrite (`bcd62f7` -> `9a3cc82`, same tree), defines BASE as HEAD at build start, adds
step P-0 (copies `docs/handoff/patches/bf1/*` to `target/bf1-base-keep/`,
`docs/handoff/artifacts/r2-list.sh` to `target/bf1-r2-list.sh`, records BASE in
`target/bf1-base.txt`) and restates P-1, P-2, P-3, AC-6, AC-7 and AC-8 to read only the
repository. A1 needs its own review PASS before the build (P-7). P-0 also checks the tools
(`just`, `cargo-nextest`, `cargo-deny`, `python3`, the cargo version, the pinned nightly with
`cargo-fuzz`, a GUI session) and runs `just setup` (A1 23.3). The build is specified for the
owner's Mac; on any other Mac these tools must be present first, and installing them needs the
owner's OK.

The `bf1-part-<x>.sha256` files are manifests of the files **after** applying part `<x>`; the
spec's `AP` function checks them after each `git apply`, so they fail before the part is
applied (verified: they fail at `a46a877`, as expected).

1. `git clone https://github.com/piriyev91/inkterm.git` without `--depth`, then
   `git switch session-server` (P-1 needs commit `9a3cc82` in the history).
2. Build only on the owner's word.
3. Start with P-0, then P-1..P-7, then section 11 row by row. P-0 runs `just setup`
   (`cargo fetch --locked` and the pinned esctest2 into the git-ignored `tools/esctest2`;
   network once), only after the owner's explicit OK for that download (section 4); `RT8` and
   `r2-list.sh` run cargo with `--offline`, and stage `esc` of AC-6 needs esctest2.
4. The live-app listing (19.1) and P-4 (`launchctl managername` = `Aqua`) need the owner's Mac
   with a logged-in GUI session.

## 3. Process used so far

Sources: `docs/specs/refactor-handoff.md` (historical, "Recipes that worked"), the step specs
`docs/specs/refactor-step0.md`..`refactor-step9.md`, `docs/specs/bugfix-1.md` sections 11-13, 19.

- **Spec decides everything** before the build: names, paths, contents, commands, expected
  output and numbers, commit lists and messages. The builder never decides; at any gap or any
  unexpected output it STOPs and reports (command, full output, tree state). The coordinator
  rules, the ruling is written into the spec as a new D-* id, then the build resumes. A ruling
  is passed to the builder as one line.
- Every spec review asks explicitly: "is there any point where the developer must choose?";
  2-4 review rounds per spec were normal. Reviewers are read-only and check scripts with
  `bash -n` / stub dry runs in their own scratch dir.
- The builder applies patches / writes code and runs the gates; it **stops at each commit
  point**. An **independent review of the staged diff** against the spec (recompute every
  number from raw evidence, check file set, modes, message) comes before each commit; the
  coordinator commits with the spec's heredoc.
- **Heavy block** = `just ci full` with the non-bench stages only (bench stages ran only in
  step 9). Long runs wrapped in `caffeinate -dimsu`; long background runs use `nohup` plus an
  EXIT marker and a progress file under `target/`.
- **e2e-sound** may be rerun alone (`caffeinate -dimsu just ci full e2e-sound`) at most twice;
  a PASS on a rerun is recorded as real-device timing; a third FAIL is a stop (D-R8-27,
  `docs/specs/refactor-step8.md` AC-10).
- Each step ends with a **records commit** (`docs: step N records`; for bugfix-1, commit F)
  filling the spec's results section.
- Commit style (verified from `git log`): `refactor: ...`, `test: ...`, `docs: ...`, `fix: ...`;
  body explains why, ends with `Spec: docs/specs/<file> (section, D-ids).`

## 4. Owner rules (Inkterm)

- **The live app is hands-off**: any process whose executable is under
  `/Applications/Inkterm.app`, its config `~/.config/inkterm/`, its state
  `~/Library/Application Support/Inkterm/` (incl. `session.json`, never opened, copied or
  listed), its socket and `$TMPDIR/inkterm-501` (`$(getconf DARWIN_USER_TEMP_DIR)inkterm-<uid>`).
  Never kill, signal, open, write or `open -a` it; no `pkill`/`killall`/kill by name; no
  `lsregister`; never overwrite the installed app. Replacing `/Applications/Inkterm.app` is
  done by the owner himself from a command you hand him.
- **Tests use their own `target/` build with isolated HOME, config and TMPDIR**, hidden
  (`--bench-hidden --exit-after`) and only through `just ci ...`. No `inkterm` started by hand.
  Never type `cargo test --ignored`/`--include-ignored` by hand (an ignored test flips the real
  Secure Keyboard Entry switch).
- **Visible-window tests** only when
  `/usr/sbin/ioreg -n Root -d1 | grep -c '"IOConsoleLocked" = Yes'` prints `0` **and** the
  owner has said he is hands-off; nobody types or clicks while they run. `CI_VISIBLE=1` is set
  for that one command only.
- **`just setup` downloads dependencies and esctest2. It runs only after the owner's explicit
  OK for that download; without it, STOP.**
- **No installs** (tools, crates, dependencies) without the owner's OK; no `Cargo.toml` /
  `Cargo.lock` change unless the spec says so; no `cargo update`.
- **One checkout, git branches**; no `git worktree`, no sibling folders, no stash in a build.
- **No AI attribution anywhere**: no `Co-Authored-By`, no "Generated with", in commits, files
  or hand-offs.
- **Commits only after an independent review and the owner's OK. Never push without the
  owner's OK.**
- **No waiting for low load**: the owner's Mac always has background load (load1 about 6).
  Measure now, record load1 and core count per run; A/B rounds interleaved and judged on
  medians; an absolute-number gate measured under load is NOT VERIFIED, not blocking. Never
  run two of our own heavy jobs at once. Never run benches overnight (display asleep: every
  bench times out at 1800 s).
- A bug that turns out to be a refactor regression is fixed at once (the refactor promised
  identical behaviour).
- Tool quirks: the workspace is Rust edition 2024, so single-file formatting is
  `rustfmt --edition 2024 <file>` (2021 reorders imports and fails fmt-check); macOS has no GNU
  `timeout`; `baseline.sh` takes 5 h or more and hangs in M2 (avoid or bound it); `just
  test-unit` runs on nextest (0.9.152 at step 1, sourced). The owner's network once cut crate
  downloads at 16 KiB: fetch in byte ranges and check the SHA-256 against `Cargo.lock` before
  placing the `.crate` in the cargo cache; never skip the check.

## 5. Checks by the owner's hand

After AC-9 of bugfix-1 (D-BF1-74, about five minutes; a note in BF1-REC-2, not a gate):
1. Title text is no longer shown while the tab bar is shown.
2. Rename Tab with one tab opens its field in the title strip.
3. A drag on the empty title band moves the window (U-3).
4. After restoring a zoomed tab, un-zoom shows both panes at their sizes (U-8).
5. One tab + expanded sidebar: the strip above the sidebar drags the window and runs the
   title-bar double-click action; the width handle still resizes (D-BF1-45).
6. Quit, start with `--working-directory DIR`, quit, start plainly: the folder window comes
   back with the session (R-5).
7. A real double-click on a tab does not zoom the window (U-2).

Not covered by the bug hunt, need a real hand (`docs/handoff/bughunt/ALL.md` "Not covered"):
Dock menu and Dock click/reopen; Cmd+Q / red X / Dock Quit / logout ordering; Secure Keyboard
Entry in the hotkey window with the real system switch (MR-1, `bugfix-2`). All open,
NOT VERIFIED.

Owner's earlier notes (found on build `6a784ba`, 2026-12-08) mapped to `ALL.md`:
- Double-click on a tab label zooms the window -> **TS-1** (same root: TS-4 tab drag moves the
  window, VS-1 title text field eats tab clicks); bugfix-1 Part E.
- Window > Rename Tab... does nothing -> **TS-3** (every inline rename cancels itself) and
  **TS-2** (no editor anchor with one tab); bugfix-1 Part C (with TS-8).
- No test drives rename through the real event path -> the T-WIN layer of bugfix-1 section 4
  (Part A), extended by every later part.

## 6. Plan after bugfix-1

1. `bugfix-2`: written after bugfix-1's commit F, on its tip, with its own spike; MR-1 first,
   then MR-2 and the other crash items; decisions per bug in `bugfix-1.md` section 21 (MR-6 only
   gets a log-and-save callback; full GPU-loss recovery is deferred beyond it, D-BF1-75).
2. Then the owner's own feature changes (not specified yet).
- Session server work package WP-SS4 was paused on 2026-12-01 until the refactor ends; its
  place in this order is NOT VERIFIED (ask the owner).

## 7. File map

| Read | For |
|---|---|
| `README.md`, `CONTRIBUTING.md` | setup, spec-first rule |
| `ARCHITECTURE.md` | cold-start map of the crates and how they connect |
| `SPEC.md` | product specification (MUSTs); `docs/DEVIATIONS.md` lists departures from it |
| `docs/MAP.md` | repository map: look up files here first, then read ranges |
| `docs/TESTING.md` | gates (`just check`, `just test`, e2e, soak) and how to run them |
| `docs/specs/ci.md` | `just ci fast` / `just ci full` stages; every stage has a row |
| `docs/specs/target-architecture.md` | the refactor's target and migration rows |
| `docs/specs/refactor-step0.md`..`refactor-step9.md` | house style of a step spec; D-R* decisions; results in section 17 |
| `docs/specs/bugfix-1.md` | the next build: parts, ACs, commits, rollback, bugfix-2 decisions |
| `docs/specs/refactor-handoff.md`, `refactor-step1-progress.md` | historical; process recipes only |
| `docs/handoff/bughunt/ALL.md` | the 29 findings, verdicts, roots, visible-pass results |
| `docs/handoff/bughunt/{tabs-sidebar,split-keyboard,session-settings,macos-render}.md` | per-area hunt detail; `visible-progress.md` = timeline of the visible pass |
| `docs/handoff/patches/bf1/` | the five bugfix-1 patches and their manifests (copy to `target/bf1-base-keep/`) |
| `docs/handoff/artifacts/` | step 9 reference heavy block (`ci-full-last.txt`) and the listing script `r2-list.sh` (A1 P-0 copies it to `target/bf1-r2-list.sh`) |
