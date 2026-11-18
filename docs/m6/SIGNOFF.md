# M6 sign-off pack (WP13, 2026-11-18)

The owner's checklist for closing M6 (SPEC 11 "M6 - Hardening") and publishing 0.1.0. Part 1
states where each M6 deliverable stands, with the evidence. Part 2 holds the owner-only steps
with exact commands and expected results. Part 3 proposes the M6 commit split.

Rules for every step below:

- Run the commands from the repository root in Terminal.app (not inside Inkterm, unless the step
  says so). No step publishes, pushes or changes the git history except the publish stage (H),
  and each command there is run only after the owner's typed approval.
- Placeholders in angle brackets (`<GITHUB_USER>`, `<REPO>`, `<TAP>`, `<AUTHOR_NAME>`,
  `<AUTHOR_EMAIL>`) are filled by the owner at the publish stage (D101); nothing personal goes
  into a tracked file before that.
- After each step, paste the printed result into the session. The builder then records it in the
  file named by the step and reports what is still open.

Status words: **DONE** = finished and evidenced; **DONE-AUTOMATED + OWNER-PENDING** = the
automated part is finished, a step needs the owner; **OPEN** = not finished, needs work or a
decision.

## Part 1. M6 Definition of Done

| Deliverable (SPEC 11 M6) | Status | Evidence |
|---|---|---|
| Full fuzz gate (T-FUZZ: 30 CPU-minutes per target) | DONE | docs/TESTING.md "T-FUZZ", gate run 2026-11-18: kitty_graphics 12.0 M runs, sixel 12.6 M, iterm_osc1337 9.4 M, config_parser 49.6 M clean in the first pass; pty_stream crashed there (fixed: D123 and the line-tracker fix); key_encoder failed to build (missing `line_feed_new_line` field, D130), not a crash. The 1800 s rerun of both was clean: key_encoder 966,446,895 runs, pty_stream 1,626,039 runs. Logs `target/fuzz-gate.log`, `target/fuzz-gate-rerun.log` (not tracked). Re-run `just fuzz-gate` before the tag (RELEASE.md step 1), because later engine changes are not covered |
| T-SOAK (8 h, 4 panes, resize, tabs) | DONE-AUTOMATED + OWNER-PENDING | Driver and gate: D112, D134, docs/TESTING.md "T-SOAK". 5-minute hidden smoke with the aligned gate PASS (footprint +0.37%, threads 13 -> 14, descriptors 30 -> 30, 0 panics; `target/soak/soak-20261118-140815.csv`). The 8 h run is step E |
| Complete T-APP matrix | DONE-AUTOMATED + OWNER-PENDING | Matrix written in WP13: docs/TESTING.md "T-APP (M6 WP7, manual matrix)", 21 rows, none run. 11 tools are missing on the build machine (fish, nvim, tmux, htop, lazygit, emacs, mc, kitty, imgcat, img2sixel, chafa); D102 does not approve installing them, so those rows are `skipped (D102)` unless the owner installs them. T-IME human matrix (docs/TESTING.md "T-IME (M4)") not run yet. Step F |
| vttest complete pass (D109) | DONE-AUTOMATED + OWNER-PENDING | Scripted sections 1, 2, 3, 6, 8, 10: docs/TESTING.md "vttest" and "vttest M6: sections 3, 6 and 10": every mismatch has a D entry (D38, D127, D128); counts 1: 4/2, 2: 13/2, 3: 0/5, 6: 7/2, 8: 9/5, 10: 6/0 (match / mismatch). Manual sections 4, 5, 7, 9, 11 and 3.13 (= 5.3): checklist written, not run. Step F |
| All budgets of SPEC 9 verified and recorded | OPEN | docs/PERF.md "M6 - budget run" (Apple M5, not the SPEC reference M1): PASS throughput 59.4 / 60.4 MB/s, cold start 198-220 ms, idle static 0.00%, memory 122.2 MB median at 100x30 (D136), frame CPU 0.24-0.26 ms / 0.10 ms, GPU 3.27 ms, sound 5.00 ms, snapshot 0.05 ms. Frame gap: PASS on the median (52.4 ms) but 1 of 5 runs 105.1 ms. FAIL rows idle blink 0.83% (<= 0.5) and flicker 6.7% (<= 3) were measured before D132 and in a mode docs/PERF.md "Hidden-mode measurements" says is not the real measurement; no number after D132 is recorded. Not measured: key latency (step B), memory per additional pane, occluded 0 frames, live resize (manual, no hook). Reference machine: PERF says re-measure on an M1 before sign-off (owner decision O3) |
| Universal binary, `dist` profile, DMG | DONE-AUTOMATED + OWNER-PENDING | docs/TESTING.md "Distribution build", run 2026-11-18 with D124-D126: `lipo -archs` = `x86_64 arm64`, system libraries only, 0 `/Users/` strings, `adhoc,runtime`, signature valid on the mounted DMG, arm64 launch exit 0, DMG 14 917 879 bytes. The x86_64 slice runs only in CI (`x86_64-smoke` job, D104), which has never run (step H) |
| Licences, `NOTICE` | DONE-AUTOMATED + OWNER-PENDING | `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `license = "MIT OR Apache-2.0"` in the workspace and all six crates; the bundle and DMG ship NOTICE, both licences and the Courier Prime OFL (`justfile` bundle and dist). docs/SECURITY-AUDIT.md "Licences": all permissive. Pending: D4 (Unicode-3.0, CC0-1.0 in `deny.toml`) awaits the owner (O1); `LICENSE-MIT` and `NOTICE` carry `<AUTHOR_NAME>` (step H2). The `deny.toml` licence comment is up to date |
| Docs: README, CONTRIBUTING, SECURITY, CHANGELOG, final DEVIATIONS | DONE-AUTOMATED + OWNER-PENDING | Files present (README 217 lines, CONTRIBUTING, SECURITY with GitHub private reporting only (D106), CHANGELOG with `[0.1.0] - Unreleased`). OPEN: SPEC scope asks for "README.md with screenshots"; README has no image. DEVIATIONS: D100-D138 complete (docs/DEVIATIONS.md "M6 closeout"), but 63 rows from M0-M4 are still Pending (O2) |
| Pre-publication security audit | DONE-AUTOMATED + OWNER-PENDING | docs/SECURITY-AUDIT.md: 14 classes, 2 fixed (D121, D122), the rest covered and tested or not exposed; supply chain clean (`cargo deny` 0 errors, `cargo audit` 0 vulnerabilities, one allowed unmaintained warning, D99 / D118 ignore still needed); hygiene scan clean. Its open items: WezTerm and Alacritty changelogs not reviewed, kitty (t) advisories from titles only, class 7 frame time not measured. SEC-7 regression guard: resolved by D138 (`just net-guard` in `just check`; O5). The owner reviews the audit (O4) |
| CI and release workflow, tap cask | DONE-AUTOMATED + OWNER-PENDING | `.github/workflows/ci.yml` (jobs `gate`, `msrv`, `x86_64-smoke`), `release.yml` (`build`, `draft`, D117), `packaging/homebrew/inkterm.rb` (D116, D135), RELEASE.md. Never run (no remote). 5 action SHA placeholders and `<SHA256_OF_THE_DMG>` unresolved. Step H |
| Repository hygiene, history rewrite | DONE-AUTOMATED + OWNER-PENDING | docs/SECURITY-AUDIT.md "Repository hygiene": 0 secrets, 0 home paths, 0 identity hits in contents; all commits carry the current identity, fixed by D100. `scripts/rewrite-history.sh` dry run 2026-11-18 passed (7 commits, trees, epochs, messages identical, all offsets `+0000`, 0 old-identity hits). Real run: step H3 |
| `just check` green, `just bundle` on a clean checkout | DONE (`just check`) + OPEN (`just bundle`) | `just check` re-verified in WP13: exit 0, including `net-guard` (D138) and `fuzz-check` (D130). `just bundle` on a clean checkout not re-run: run it before the M6 commits (Part 3) |
| Demo: one working day as the only terminal | OWNER-PENDING | Step H9 |

### Owner decisions still open

- **O1** D4: allow `Unicode-3.0` and `CC0-1.0` in `deny.toml` (both permissive; without them
  `just check` fails). Recommended: approve.
- **O2** 63 DEVIATIONS rows from M0-M4 have a status that starts with Pending: D1-D7, D9-D13,
  D15, D16, D18-D22, D24-D27, D29-D33, D35-D39, D41-D44, D46-D50, D53, D56, D59, D61-D64, D66,
  D69, D72-D83. Twelve of them name the owner explicitly: D4, D22, D38, D53, D59, D64, D72, D73, D76, D77, D78, D80.
  SPEC 13.8: entries touching a MUST need owner approval. Recommended: one review pass, the owner
  answers per entry "accept" or "change".
- **O3** Budgets were measured on an Apple M5; SPEC 9 names an M1. Re-measure on an M1, or
  accept M5 figures for 0.1.0 with a note in docs/PERF.md.
- **O4** Review docs/SECURITY-AUDIT.md (plan: owner step before the M6 commits).
- **O5** SEC-7 regression test: **resolved** by D138 (builder decision: `just net-guard`, part
  of `just check`, fails on a network or TLS crate in the macOS dependency graph). The owner may
  override this decision.
- **O6** README screenshots (SPEC release scope): add one or two, or drop the requirement.

## Part 2. Owner-only steps

Order: A, B, C, D can run in one sitting (about 30 minutes); E is overnight; F and G are
hands-on sessions; H is the publish stage, after Part 3 is committed.

### A. Visible budget run: blink and flicker idle CPU

Why: the hidden mode of `just bench` (the default, D133) renders offscreen without a present,
so its blink and flicker rows are not the real budget (docs/PERF.md "Hidden-mode measurements").

1. Quit other Inkterm instances (they add CPU noise; the run itself never touches them).
2. Run:

   ```
   INKTERM_BENCH_GUI_FLAGS="" just bench 2>&1 | tee target/bench/visible-run.txt
   ```

   Windows open and close by themselves for several minutes, and a hotkey panel flashes for
   about 2 s (the hotkey-slide row, step C). Do not type into them. On a locked screen use
   `INKTERM_BENCH_GUI_FLAGS="--render-occluded --focus on"` instead (no present, so the blink
   and flicker rows are then not the real measurement either).
3. Expected: one line per budget row with PASS / FAIL / INFO; the rows to read are
   `Idle CPU, cursor blink on` (budget <= 0.5%) and `Idle CPU, flicker on` (<= 3%). The exit
   code is 1 if any row fails. Earlier hidden-mode figures were 0.83% and 6.7% (before D132).
   A line with `PROVISIONAL (fuzz load)` means a fuzz run was alive: stop it and repeat.

Afterwards the builder can: record the figures in docs/PERF.md "M6", and if a row fails, investigate
(no budget is changed without the owner). Needs the owner's typed approval: changing a budget
or accepting a FAIL for 0.1.0.

### B. Key latency (`just latency-owner`, D105)

1. Close heavy apps.
2. Run `just latency-owner`. A 200x60 Inkterm window opens with `echo-loop` and closes by
   itself after 60 s.
3. Click the window and type at normal speed for the whole minute: letters, spaces, Return,
   no pasting (300 keys or more; the summary warns below 200).
4. Expected: one line such as
   `key latency: 412 keys, p50 3.57 ms, p95 4.83 ms, p99 5.26 ms, max 5.68 ms; budget p99 <= 8 ms PASS`.

Afterwards the builder can: record the line in docs/PERF.md "M6". Needs typed approval: nothing
(recording a measurement), unless the result is a FAIL to accept.

### C. Hotkey slide

The visible run of step A prints the row `hotkey slide (debug build)` (INFO: SPEC 9 has no
number, D86 is a 200 ms ease-out). For the release build with the real key:

1. Config `~/.config/inkterm/inkterm.toml`:

   ```toml
   [hotkey_window]
   enabled = true
   key = "ctrl+grave"
   ```

2. `just bundle && open target/release/Inkterm.app`, switch to Safari, press Ctrl+` twice.
3. `grep 'slide ' ~/Library/Logs/Inkterm/inkterm.log | tail -4`
4. Expected (docs/m5/hotkey.md check 10): the panel slides down and up smoothly; each line reads
   `slide Show: frames N, target 120 Hz / achieved M Hz, ... failures F, first frame T ms after the hotkey`
   with `failures 0` and the first frame within one refresh interval. The debug figures in
   docs/PERF.md (82-92 Hz, 4 failures) are a trend only.

Afterwards the builder can: record the lines in docs/PERF.md "M6". Needs typed approval: nothing,
unless a slow slide is to be accepted.

### D. D121 dialog, live check

Use `/bin/echo` only, never another command.

1. `just bundle && open target/release/Inkterm.app` (leave it running).
2. In Terminal.app (another app, not Inkterm):

   ```
   target/release/Inkterm.app/Contents/MacOS/inkterm -e /bin/echo hi
   ```

3. Expected: a dialog with the caution icon, the command box showing `/bin/echo hi`, then
   Folder, Requested by and Started by; **Cancel highlighted (default) at the right, Run to its
   left**. Press Return: the dialog closes, no window opens, nothing runs.
4. Repeat step 2 and click Run once: a window opens and shows `hi`.
5. Report: button order, which button was highlighted, what Return did, and whether Escape did
   anything (D121 marks Escape unverified).

Afterwards the builder can: record the result in docs/TESTING.md "M5 manual checks", row "IPC command
confirmation (D121)". If Cancel is not the right-hand default, the D121 fallback is a custom
panel: that is new code and needs the owner's typed approval.

### E. 8-hour soak (T-SOAK)

1. Power plugged in, heavy apps closed. The run opens a visible window with 4 panes of
   scrolling output; lock the screen instead of closing the lid.
2. From an interactive terminal:

   ```
   caffeinate -dimsu just soak 480 --visible
   ```

   It builds the soak binary (a minute or two), runs 480 minutes (plus at most a 2-minute safety
   cap) and ends by itself. Without `--visible` or a TTY it refuses with exit 2.
3. In the morning:

   ```
   f="$(ls -t target/soak/soak-*.csv | head -1)"; echo "$f"; grep '^# ' "$f"
   ```

4. Expected verdict lines: `footprint_growth: ... PASS` (growth below 5% after the 1-hour
   warm-up, phase-aligned samples, D134), `threads: ... PASS` (at most +2), `handles: ... PASS`
   (at most +4), `panics=0 PASS`, `verdict: PASS`; exit code 0. No `verdict` line means a crash
   or early exit (FAIL). On a FAIL see docs/TESTING.md "T-SOAK", owner steps 4 and the run log
   `target/soak/soak-<stamp>.log`.

Afterwards the builder can: summarise the CSV and record it in docs/TESTING.md "T-SOAK" and the
"Manual matrix records". Needs typed approval: accepting a FAIL.

### F. T-APP / T-IME manual matrix and the vttest manual sections

1. T-APP: docs/TESTING.md "T-APP (M6 WP7, manual matrix)", 21 rows. Rows whose tool is missing
   are `skipped (D102)` unless you install the tool yourself (an install is your decision, D102).
2. T-IME: docs/TESTING.md "T-IME (M4)", 7 rows, plus Option-as-Meta left / right and Option+click
   carry with either Option key.
3. vttest: docs/TESTING.md "vttest M6: manual checklist, sections 4, 5, 7, 9 and 11": in an
   Inkterm window at 80x24 run `vttest`, then sections 4, 5 (5.3 covers 3.13), 7, 9, 11. Expected
   gaps already have D entries (D38, D129); write `pass`, `fail` or `D<n>` per row.

Report per row: pass, or what was seen. Afterwards the builder can: write the results with the date
into those tables and "Manual matrix records", open a defect for each fail and fix it with a
regression test (code changes go through the normal plan). Needs typed approval: accepting a fail
without a fix.

### G. Hotkey run 3b and the D89 menu-bar point (open since M5)

1. In Terminal.app (this stops every running Inkterm, so save work in it first):

   ```
   pkill -x inkterm; pkill -f Inkterm.app; sleep 1; cargo build -p inkterm-app 2>&1 | tail -1 && INKTERM_LOG=info target/debug/inkterm
   ```

2. Switch to Finder or Safari and press Ctrl+` twice.
3. In another Terminal.app window:

   ```
   grep -E 'hotkey|slide' ~/Library/Logs/Inkterm/inkterm.log | tail -15
   ```

4. Expected: the panel slides down from the top of the screen under the mouse (about 0.2 s),
   the second press slides it up. Log lines in order: `hotkey service started secure_event_input=false`,
   `hotkey registered ...`, `hotkey event from Carbon ...`, `hotkey event received by the app ...`,
   `slide start dir=Show ...`, `slide ... direction ok`. The last line present shows where a
   failure stops.
5. D89 point (docs/m5/hotkey.md "Real press over a fullscreen Space" and check 2): with Safari in
   native fullscreen, press the hotkey. Expected: no Space switch, typing works at once, the
   menu bar shows Inkterm while the panel is shown (D89, decision (a)); press again: Safari has
   the keyboard and its menu bar back. Report what the menu bar showed in both states.

Afterwards the builder can: record the result in docs/m5/hotkey.md and close the D89 open point in
docs/DEVIATIONS.md. Needs typed approval: a change of the D89 behaviour.

### H. Publish stage (in this order)

Before H: Part 3 committed (each commit after the owner's typed approval), `just check` green,
steps A-G recorded, O1-O6 decided. Every H step that pushes, creates a repository, tags,
publishes or rewrites history needs the owner's typed approval in the session, step by step.

**H1. GitHub user decision.** The owner gives: public name (D101: the real first and last
name), GitHub user, the noreply e-mail (GitHub > Settings > Emails), repository name, tap name.
The builder can do nothing before this.

**H2. Fill the D101 placeholders.** The builder replaces `<AUTHOR_NAME>`, `<GITHUB_USER>`, `<REPO>`,
`<TAP>` in `Cargo.toml`, `CHANGELOG.md`, `LICENSE-MIT`, `NOTICE`, `README.md`, `SECURITY.md`,
`packaging/homebrew/inkterm.rb` (not in docs/DEVIATIONS.md, docs/SECURITY-AUDIT.md, RELEASE.md
and `scripts/rewrite-history.sh`, which describe the placeholders), shows the diff, and
commits after typed approval. Check: `grep -rnE '<(AUTHOR_NAME|GITHUB_USER|REPO|TAP)>' Cargo.toml CHANGELOG.md LICENSE-MIT NOTICE README.md SECURITY.md`
prints nothing.

**H3. Rewrite the history on a mirror** (D100: identity only, offsets `+0000`, screenshots kept).
Merge `m6-wip` into `main` first (typed approval). Then:

```
scripts/rewrite-history.sh --source . --mirror ../inkterm-public.git \
    --name "<AUTHOR_NAME>" --email "<AUTHOR_EMAIL>"
```

Expected: `== all checks passed`, commit count before = after, `0 not +0000`, `old identity
hits: 0`, `commits not fully on the new identity: 0`; exit 0. The source repository is not
changed and the mirror cannot push (`disabled://`). Then the builder re-runs the hygiene scan of
docs/SECURITY-AUDIT.md "Repository hygiene" on the mirror and reports. The builder can run the script
and the scan after typed approval (it writes only the new mirror path).

Repositories in H4-H6: the **source** (the current working repository, never pushed and never
given the rewritten history), the **mirror** `../inkterm-public.git` (bare, from H3) and the
**work clone** `../inkterm-work` (a normal clone of the mirror, where every new commit and the
tag are made). Every push below needs the owner's typed approval.

**H4. Work clone, then resolve the 5 action SHAs.** In the parent directory of the source:

```
git clone ../inkterm-public.git ../inkterm-work
cd ../inkterm-work
git config user.name "<AUTHOR_NAME>"
git config user.email "<AUTHOR_EMAIL>"
```

The clone's `origin` is the mirror (a local path; the mirror's own disabled push URL only blocks
pushes *from* the mirror's `origin`). In the work clone, replace `<SHA_ACTIONS_CHECKOUT>`,
`<SHA_ACTIONS_CACHE>`, `<SHA_DTOLNAY_RUST_TOOLCHAIN>`, `<SHA_ACTIONS_UPLOAD_ARTIFACT>`,
`<SHA_ACTIONS_DOWNLOAD_ARTIFACT>` in `.github/workflows/*.yml`: for each,
`git ls-remote https://github.com/<owner>/<action> refs/tags/<tag>` with the tag named in the
comment beside it; the full 40-character SHA replaces the placeholder. Needs network: the
builder runs it after typed approval. Commit in the work clone (typed approval), then push the
commit to the mirror (typed approval):

```
git -C ../inkterm-work push origin main
```

Alternative: resolve the SHAs in the source before H3, so one commit carries all placeholders.

**H5. Create the repository and push from the mirror.** The owner creates `<GITHUB_USER>/<REPO>`
on GitHub (private first, RELEASE.md "Before the first run" step 3) and turns on private
vulnerability reporting (Settings > Security; D106). Then, in the mirror, after typed approval:

```
git --git-dir=../inkterm-public.git remote add public https://github.com/<GITHUB_USER>/<REPO>.git
git --git-dir=../inkterm-public.git push public refs/heads/main:refs/heads/main
```

(`push public --mirror`, which the script suggests, would also push `m6-wip` and every other
ref.) Expected: CI `gate`, `msrv`, `x86_64-smoke` green. The builder can read the CI results with
`gh`; fixes are new commits in the work clone, pushed work clone -> mirror -> public, each push
with typed approval. The owner switches the repository to public when he decides.

**H6. Tag v0.1.0.** In the work clone: RELEASE.md "Release" steps 1-2: set the CHANGELOG date,
`just check`, `just fuzz-gate` (3 hours), commit, then a lightweight tag (the rewrite script
refuses annotated tags, D100, but this tag comes after the rewrite). Push the commit and the tag
to the mirror, then from the mirror to the public remote defined there in H5:

```
git -C ../inkterm-work tag v0.1.0
git -C ../inkterm-work push origin main v0.1.0
git --git-dir=../inkterm-public.git push public refs/heads/main:refs/heads/main refs/tags/v0.1.0:refs/tags/v0.1.0
```

Typed approval for the commit, the tag and the push. Expected: the `release` workflow creates a
**draft** release `Inkterm 0.1.0` with `Inkterm-0.1.0.dmg` and its `.sha256` (D117).

**H7. Review and publish the draft.** Download, then `shasum -a 256 -c Inkterm-0.1.0.dmg.sha256`,
`lipo -archs` (expected `x86_64 arm64`), `codesign --verify --deep --strict`, mount, start the app
(Gatekeeper steps in README), edit the notes. Publishing (`gh release edit v0.1.0 --draft=false`
or the GitHub UI) is the owner's typed approval; the builder can run the checks.

**H8. Tap repository and cask sha256.** The owner creates the tap repository (Homebrew maps
`<GITHUB_USER>/<TAP>` to the GitHub repository `homebrew-<TAP>`). The builder copies
`packaging/homebrew/inkterm.rb` to `Casks/inkterm.rb`, sets `version`, the placeholders and the
DMG's SHA-256 in place of `<SHA256_OF_THE_DMG>`, then runs
`brew audit --cask --strict <GITHUB_USER>/<TAP>/inkterm` and
`brew install --cask <GITHUB_USER>/<TAP>/inkterm` (RELEASE.md "Release" step 6). Commit and push
of the tap: typed approval.

**H9. One working day as the only terminal** (SPEC M6 demo). Defects found are fixed with
regression tests before sign-off. Afterwards the owner signs off M6 in the session.

## Part 3. Proposed M6 commit split (text only)

Repository style: Conventional Commit subjects in lower case (`feat:`, `fix:`, `docs:`), no
body trailer, no AI attribution. M4 and M5 were one commit each (`feat: ... (M5)`), so a single
commit `feat: hardening and release readiness (M6)` is the style-consistent alternative; the
split below is for a reviewable history.

Files from `git status --short` at 21c5109 plus WP13. Files marked **(mixed)** carry hunks of
more than one group: staging them per group needs hunk-level staging (`git add -p`, or a patch
file per group applied with `git apply --cached`), and each commit should pass `just check`
before the next one. Placed whole into the last group that needs them, the intermediate commits
may not build.

1. `docs: record M6 release decisions D100-D118`
   SPEC.md (mixed), docs/DEVIATIONS.md (mixed).
2. `feat: fuzz gate with six cargo-fuzz targets and engine fixes`
   fuzz/Cargo.toml, fuzz/Cargo.lock, fuzz/README.md, fuzz/fuzz_targets/*.rs (6),
   fuzz/corpus/** (26 seeds), crates/inkterm-term/src/types.rs, crates/inkterm-render/src/model/geometry.rs,
   crates/inkterm-app/src/layout/model.rs, crates/inkterm-term/src/tests/line_identity.rs,
   crates/inkterm-term/tests/t_img.rs, crates/inkterm-term/src/handler.rs (mixed: TAB line
   tracker; D122 in 3; CPR in 4), crates/inkterm-term/src/tests/engine.rs (mixed: D123; CPR in 4),
   justfile (mixed), .gitignore (mixed). Note: `fuzz/fuzz_targets/key_encoder.rs` uses the
   `line_feed_new_line` field of commit 4, so commit 4 must come first or the field goes here.
3. `feat: security regression tests and IPC command confirmation`
   crates/inkterm-app/src/t_sec_app.rs, ipc.rs, instance.rs, act/edit.rs, act/mod.rs, paste.rs,
   crates/inkterm-app/src/macos.rs (mixed: D121, `open_link_args`; memory relief in 6),
   crates/inkterm-app/src/main.rs (mixed), crates/inkterm-app/src/app.rs (mixed),
   crates/inkterm-app/Cargo.toml (mixed: AppKit features), crates/inkterm-term/src/pane.rs,
   crates/inkterm-term/src/tests/pty.rs, crates/inkterm-term/tests/t_sec.rs, t_img_core.rs,
   t_sh.rs, crates/inkterm-term/src/handler.rs (mixed), crates/inkterm-term/Cargo.toml (mixed:
   `unicode-width` test dependency), Cargo.lock, docs/SECURITY-AUDIT.md (mixed: WP3, WP11, WP12).
4. `feat: vttest sections 3, 6, 10 and LNM / CPR fixes`
   crates/inkterm-term/tests/vttest.rs, crates/inkterm-term/tests/snapshots/vttest__vttest_s{3,6,10}_*.snap (20),
   crates/inkterm-term/src/engine.rs, crates/inkterm-input/src/legacy.rs, protocol.rs,
   crates/inkterm-input/tests/t_key.rs, t_key_kitty.rs, t_key_mok.rs, crates/inkterm-app/src/keys.rs,
   tests/esctest/known-fail.txt, tests/esctest/known-good.txt, handler.rs (mixed),
   src/tests/engine.rs (mixed), justfile (mixed).
5. `feat: universal dist build and DMG`
   Cargo.toml (mixed: `[profile.dist]`), justfile (mixed: `dist`, licence files in the bundle),
   crates/inkterm-app/src/cli.rs (mixed: D124 fallback; D133 in 6).
6. `perf: repaint only the overlay on cursor-only frames and hidden bench runs`
   crates/inkterm-render/src/content.rs, crates/inkterm-render/src/gpu.rs,
   crates/inkterm-render/tests/t_gold.rs (mixed: D132 tests; skip helper in 9),
   crates/inkterm-render/tests/t_multipane.rs (mixed), app.rs (mixed: burst memory relief, D133),
   macos.rs (mixed), cli.rs (mixed), main.rs (mixed), crates/inkterm-app/src/win/mod.rs (mixed).
7. `feat: budget bench, key-latency probe and soak driver`
   crates/inkterm-term/src/bin/echo_loop.rs, crates/inkterm-term/Cargo.toml (mixed: `[[bin]]`),
   crates/inkterm-app/src/win/latency.rs, win/frame.rs, win/input.rs, win/mod.rs (mixed),
   crates/inkterm-app/src/soak.rs, app.rs (mixed), main.rs (mixed), crates/inkterm-app/Cargo.toml
   (mixed: `soak` feature), tests/tools/bench.sh, latency-owner.sh, latency-summary.py, rusage.py,
   soak.sh, soak-output.sh, justfile (mixed), docs/PERF.md.
8. `docs: licences, notice, readme and project docs`
   LICENSE-MIT, LICENSE-APACHE, NOTICE, README.md, CONTRIBUTING.md, SECURITY.md, CHANGELOG.md,
   Cargo.toml (mixed: licence fields), crates/inkterm-{audio,config,input,render}/Cargo.toml,
   crates/inkterm-app/Cargo.toml and crates/inkterm-term/Cargo.toml (mixed), deny.toml.
9. `ci: workflows, release draft and homebrew cask`
   .github/workflows/ci.yml, .github/workflows/release.yml, RELEASE.md,
   packaging/homebrew/inkterm.rb, crates/inkterm-render/tests/common/mod.rs,
   crates/inkterm-render/tests/model_vs_render.rs, t_render_config.rs, t_gold.rs (mixed),
   t_multipane.rs (mixed), Cargo.toml (mixed: `rust-version = "1.91"`, D137), docs/STACK.md.
10. `chore: history rewrite script and repository hygiene`
    scripts/rewrite-history.sh, .gitignore (mixed: `/tools/` anchor, `.DS_Store`, `__pycache__/`,
    `*.pyc`; fuzz paths in 2).
11. `chore: track the test tool scripts`
    tests/tools/m1/*, tests/tools/m2/*, tests/tools/m5/images.sh, tests/tools/bottom/*,
    tests/tools/throughput.sh. These existed since M1-M5 but were never committed: the old
    unanchored `tools/` pattern in `.gitignore` also ignored `tests/tools/`; commit 10 anchors it
    to `/tools/`, which makes them visible. They were in the WP11 hygiene scan.
12. `docs: M6 deviations closeout, testing records and sign-off pack`
    docs/TESTING.md (mixed across 2, 3, 4, 5, 7, 9), docs/m6/SIGNOFF.md, and the remaining
    SPEC.md and docs/DEVIATIONS.md hunks (D119-D137, closeout).

Mixed files in short: SPEC.md, docs/DEVIATIONS.md, docs/TESTING.md, docs/SECURITY-AUDIT.md,
justfile, Cargo.toml, .gitignore, crates/inkterm-app/{Cargo.toml, src/app.rs, src/main.rs,
src/macos.rs, src/cli.rs, src/win/mod.rs}, crates/inkterm-term/{Cargo.toml, src/handler.rs,
src/tests/engine.rs}, crates/inkterm-render/tests/{t_gold.rs, t_multipane.rs}.

Each commit is made only after the owner's typed approval.
