# Refactor handoff (2026-12-04)

The refactor coordinator role (D-R0-*, D-R1-*, D-R2-*, D-R3-*) moves to the overall coordinator
session on the owner's decision of 2026-12-04. This note is the complete state. It is untracked;
do not commit it unless the coordinator decides to.

## Commits (branch session-server, local only, no push, no trailer)

| Step | Commits | Spec |
|---|---|---|
| 0 | a4d8d4f | docs/specs/refactor-step0.md (D-R0-26a amendment rides in 1ddc5f0) |
| 1 | 128ae48 (A, tests/it layout), dc7ffbe (C, nextest for test-unit), 1ddc5f0 (D, measurements + docs); B empty by rule (S-R2 "no change") | docs/specs/refactor-step1.md, D-R1-1..139 |
| 2 | 6e23b60 (A, inkterm-app lib.rs + thin main.rs), d906e07 (B, measurements) | docs/specs/refactor-step2.md, D-R2-1..92 |

Step 1 results:
- Runner outcome is O-unit: `just test-unit` runs on nextest 0.9.152, and `just test` stays on cargo test, where nextest was 1.4x slower.
- In AC-9, T2 was -14.9 % and no row got worse.
- AC-8 found the release binary byte-identical to a4d8d4f.

Step 2 results:
- Build rows: T1 and T2 are about -1 %. T3-T5 (hot rebuilds) are +0.08..0.21 s; the coordinator accepted these as the extra bin link.
- Runtime rows are NOT VERIFIED (D-R2-88..92). The informational all-run medians BASE/tree are mem 146/146 MB, p50 18.18/18.52 ms, p99 24.43/24.45 ms and p99.9 29.11/33.36 ms.
- The earlier 164 MB tree memory reading did not reproduce.

## Step 3 (approved by the owner on 2026-12-04, relayed)

- Scope: the wakeup carries a PaneId, and only the changed window is redrawn. Step 4 and later need a new approval.
- Spec: docs/specs/refactor-step3.md is being written by a Fable writer agent. At 11:30 it had about 1077 lines and was still in progress. It has had no review yet.
- Writer finding: the wakeup is an opaque closure built in inkterm-app (win/mod.rs:1008, win/panes.rs:202). Step 3 therefore needs zero edits in inkterm-term and inkterm-mux. The WP-SS1..3 (OutputTap) risk becomes an empty-diff gate on those crates plus their existing tests.
- Instruction already given to the writer: never hardcode the live-app pid. The live app is any process whose executable is under /Applications/Inkterm.app; record it in a "before" listing and never signal it.
- Open questions: whatever the writer lists under "Open for coordinator" in the spec, plus the review findings that are still to come.
- Next steps:
  1. spec review by Fable or Opus;
  2. rulings recorded as D-R3-*;
  3. re-review until PASS;
  4. build by Sonnet;
  5. Opus review of every staged commit;
  6. the coordinator commits locally.

## Decisions pending

- Step 3: everything above (spec review and rulings).
- `docs/specs/refactor-step1-progress.md` is an untracked resume note. Never stage it.
- `.gitignore` has a pre-existing ` M` (+dist/). Never commit it within the refactor.

## Recipes that worked

**Spec writer (Fable for a new spec, Opus for amendments)**
- Inputs: the architecture page (brain wiki/decisions/inkterm-target-architecture.md and docs/specs/target-architecture.md) and the previous step's spec as the house style.
- It writes only the spec file: no code, no cargo build, no staging.
- Its output covers: decisions D-Rn-*, ACs with exact commands and expected output, exact git add lists and commit heredocs, the STOP rule, rollback, and an "Open for coordinator" list.
- It ends with its own sweep: "is there any point where the developer must choose?"

**Spec reviewer (Opus; Fable also used)**
- Read-only. It extracts embedded scripts, runs `bash -n` and stub dry runs in its own scratch directory, and removes its /tmp directories afterwards.
- It checks scope, technical correctness against the code, a choice-point sweep, safety and contradictions.
- It outputs PASS or FAIL with findings and line numbers.
- Expect 2 to 4 review rounds per spec. Each fix is a coordinator ruling recorded as a D-ID.

**Builder (Sonnet developer)**
- It follows the spec section by section and never decides. On any gap it STOPs and reports the spec line.
- Rulings go back as single lines (D-R2-78). A ruling that contains a newline or a tab makes the builder stop.
- It stages the exact list and stops at each commit point.
- Long runs use nohup with an EXIT marker, and progress goes to target/stepN-progress.md.

**Commit review (Opus)**
- It diffs the staged change against the spec text and recomputes every number from the raw evidence.
- It checks the file set, modes and commit message.
- After PASS, the coordinator commits with the spec heredoc.

**Timings**
- Build: an AC-9-style driver over git-archive copies of BASE and tree, with alternating rounds.
- Runtime: bench-only interleaved series; one `just ci full bench` takes about 8 min.
- baseline.sh takes 5 h or more per side and hangs in M2, so avoid it or bound it.
- Never run benches overnight: with the display asleep, every bench times out at 1800 s on both sides.

## Rules in force

- D-R0-26a (owner): no load wait. Record load1 and cores for every run. Keep only the guard that no cargo or rustc of ours runs. Absolute-number gates are NOT VERIFIED and do not block. A/B comparisons are same-session, interleaved, and judged on medians.
- The spec decides everything; the developer never chooses.
- An independent review comes before every commit; commits are local only, with no push and no AI trailer.
- The live app is hands-off. It is now 82634d8 at pid 21078 (it changes on restarts), together with its config, state, socket and `$(getconf DARWIN_USER_TEMP_DIR)inkterm-501`. Never pkill or kill by name.
- No git worktree and no installs without approval. Permanent deletion of leftovers is the owner's alone.
- At most 2 agents run in parallel.

## Leftovers and follow-ups

- /tmp: no r1-*, r2-* or rv-* directories remain as of 11:30 (the owner cleaned them).
- target/ holds the evidence directories r1-*, r2-*, step1-s2*, r2-rt*, r2-ac9 and the progress notes. They are gitignored and kept as evidence.
- Follow-up: in baseline.sh M2, the app (with about 70 `sleep 600` children) never exits.
- Follow-up: docs/specs/ci.md D251 still says "test-unit (cargo test --workspace --lib --bins ...)". This text is stale and predates step 2.
- Follow-up: the 7 pre-existing unused/dead_code warnings in tests/it under `--release` are not gated.
