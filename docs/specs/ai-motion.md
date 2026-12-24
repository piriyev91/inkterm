# AI status actor (OSC 7501) - specification

Status: **in progress, 2026-12-22** (reviewed by Opus 2026-12-22; the review's findings are applied).
Decisions D344..D358. The owner asked for small motion reactions while the Claude CLI runs, picked
the answers below in two grilling rounds (all the recommended options) and, after the review,
chose rendered WebP files over an extended Lottie engine and gave the go for the download and the
code (2026-12-22).

The developer never decides: on any gap or any number this spec does not fix, STOP and report.

## 0. Summary

A program in a pane reports its status with the **OSC 7501 Program Status Protocol** (rev 0.4,
https://www.superlogical.com/rex/docs/build/program-status): idle, working, blocked (waiting on
the user), done, error. Claude Code v2.1.295 and later sends it once the terminal answers the
protocol's query. Inkterm:

1. answers the query and keeps per-pane status records (section 1);
2. shows a small animated **actor** (48 pt, bottom-right of the pane) chosen at random from the
   group for the pane's state: working, blocked, done, error, plus a mood group on time rules
   (section 2);
3. ships 62 Google Noto animated emoji (CC BY 4.0) inside the app as 96 px animated WebP
   (section 3) and draws them through the figure atlas by CPU upload (section 4).

Grilling answers (owner, 2026-12-21): signal = OSC 7501 only; files inside the app; random from
the group with an optional pin per state in Settings; bottom-right 48 pt; done and error play once
for about 2.5 s then fade; mood group on time rules; no macOS notification of our own. An
animation is picked at random **once per episode** (a new state) and stays for the whole episode;
the next episode of the same group never repeats the previous pick; a pin replaces the random pick.

---

## 1. OSC 7501 in the terminal (crate `inkterm-term`)

### FR-PS-1 Parsing (D344)

- `crates/inkterm-term/src/preparse.rs`: `osc_decide` gains `b"7501" => OscKind::Osc7501`, a
  consumed kind like `Osc133`, cap `OSC7501_MAX`: the whole sequence from `ESC ]`
  through ST is at most 4096 bytes, so 4087 for the payload after `7501;`. Over the cap the sequence is discarded (as `osc_byte` does for 133). `osc_end` emits
  `PreEvent::Osc7501(Vec<u8>)` (payload after `7501;`). Both terminators (ST `ESC \` and BEL)
  are accepted.
- New module `crates/inkterm-term/src/status.rs` holds the parser and the store. `parse(payload)`:
  - Payload `?` exactly is the query.
  - Otherwise `key=value` pairs separated by `:`; ASCII whitespace around keys and values is
    removed. A malformed pair (no `=`, a key that is not `a-z`, a value byte outside
    `A-Z a-z 0-9 _ . , + / = -`) is skipped, except a malformed `id` value, which discards the
    report (it must not fall back to the root record). Unknown keys are ignored. The last value of
    a repeated key wins.
  - Discarded whole: a key over 16 bytes; `id` over 128 bytes, 8 segments or 32 bytes per segment,
    or with an empty segment; `app` over 32 bytes; `title` over 256 or `msg` over 2732 encoded
    bytes (checked before decoding); base64 that does not decode; decoded text over 192 / 2048
    bytes, not UTF-8, or with a control character (C0, DEL, C1); no `state` or an unknown one.
  - Treated as absent: an unknown `kind`, a `kind` without `blocked`; a `progress` that is not an
    integer 0..=100 or comes with a state other than `working` / `blocked`; an `app` that is empty
    or has a byte outside `A-Z a-z 0-9 _ . + -`.
  - `title` and `msg`: standard base64 alphabet, padding optional, decoded by a strict in-tree
    function (no new crate). They are validated and then dropped: v1 neither shows nor stores
    them (D345).

### FR-PS-2 Records and the shown state (D346)

- `StatusStore` per engine: up to 256 records keyed by id; the 257th evicts the least recently
  updated. A report replaces its record whole. `clear` with an id removes that record and every
  record under it; without an id, every record.
- A record without `app` takes its nearest ancestor's (root last) at read time.
- **Shown record:** `blocked > error > working > done > idle`; among equals the latest updated.
- **Lifetime** (protocol): `working` and `blocked` are removed on OSC 133 `A` (before the
  `marks_enabled` return of `prompt_mark`) and when the child exits. `done`, `error` and `idle`
  stay until replaced or cleared. RIS (`reset_state`) removes every record; a soft reset and
  alternate-screen switches do not.
- `ProgramStatus { state, kind, app, serial, replayed }` of the shown record. `serial` is the
  store's counter at that record's last update. `replayed` is true when the record came from a
  replay (below).
- `TermEvent::ProgramStatus(Option<ProgramStatus>)` is emitted when the shown record or its
  `serial` changed (`None` = no records).
- **Child exit:** the app treats `TermEvent::ChildExit` as the end of `working` / `blocked` in the
  pane; the store is not read after it.
- **Replay (D-SS-18):** `replay()` appends one `ESC ] 7501 ; ... ST` per record, oldest update
  first (state, id, kind, progress, app; never title or msg), after the screen. `finish_replay`
  marks every record `replayed`; `mirror_end_replay` then posts `ProgramStatus` once, `None`
  included, so a mirror never keeps a stale status.
- **Session server:** `map_event` keeps returning `None` for it: the mirror parses the same bytes
  and is the only source.

### FR-PS-3 Feature detection (D347)

- On `Report::Query` the engine calls `st.reply(...)` with exactly
  `ESC ] 7501 ; ? : states=idle,working,done,blocked,error : kinds=permission,question,auth ESC \`
  written without any spaces: `b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"`.
- The reply goes through the same ordered queue as the core's DA reply (`Pending::Reply` /
  `Pending::Core`, drained in stream order), so `OSC 7501;? CSI c` gets the 7501 reply first. A
  mirror never answers (D-SS-9).
- A session server started by an older build does not answer until it restarts.

---

## 2. The actor (crate `inkterm-app`)

### FR-ACT-1 Groups and the state map (D348)

| Pane summary | Group | Behaviour |
|---|---|---|
| `working` | `working` | loops until the group changes |
| `blocked` (any kind) | `blocked` | loops until the group changes |
| `done` | `done` | plays once: 2.2 s visible + 0.3 s fade |
| `error` | `error` | plays once: 2.2 s visible + 0.3 s fade |
| `idle` | `mood` only if a mood rule fires (FR-ACT-4) | plays once: 2.2 s + 0.3 s |
| `None` | none | actor fades out |

Group membership (62 clips; `scripts/noto-motion.tsv` is the source, D349):

- **working (19):** thinking-face, brain, robot, monocle, nerd-face, writing-hand, laptop, gear,
  hourglass, light-bulb, crystal-ball, magic-wand, sparkles, magnifying-glass, eyes,
  speech-bubble, books, cooking, snail.
- **blocked (7):** bellhop-bell, bell, wave, raised-eyebrow, locked, warning, folded-hands.
- **done (15):** check-mark, party-popper, confetti-ball, partying-face, rocket, trophy, 100,
  clap, thumbs-up, salute, direct-hit, fireworks, star-struck, sunglasses, heart-eyes-cat.
- **error (13):** cross-mark, skull, x-eyes, melting, mind-blown, collision, bomb, bug, fire,
  broken-chain, sweat, rolling-eyes, scream-cat.
- **mood (8):** coffee, yawn, sleep, ghost, owl, smiley-cat, hatching-chick, plant.

### FR-ACT-2 Episodes and the pick (D351)

- An **episode** starts when the pane's group changes. A repeated report of the same looping group
  does not start a new one. `done` and `error` start one for every new `serial`, except while a
  clip of the same group plays (it is that result, reported again); an older `serial` that is
  in view again because the record above it was cleared plays nothing.
- A `done` or `error` that is `replayed` plays nothing (the owner saw it before the reattach);
  replayed `working` and `blocked` do.
- `idle` without a mood rule: a running one-shot finishes, a loop fades out. A mood waits for the
  end of a running result; a result that is held goes before a mood.
- A result that could not start for 5 s (no slot, no drawable) is dropped.
- A change that comes while a clip is being decoded waits for the decoder (one decode per pane).
- **Pick:** the pinned clip of the group (`effects.ai_motion_<group>`), else uniform random among
  the group's clips without the clip of the group's previous episode in this window. Generator:
  xorshift64*, seeded per window from the clock (`win::wanderer::seed`); tests inject the seed.
- **Minimum show time:** 0.6 s from the start of the fade-in. A change that arrives earlier is held
  and applied at 0.6 s; only the latest held change counts.
- **Transitions:** the old clip fades out in 150 ms, then the new one fades in over 150 ms. Linear.
- **Playback:** the file's own frame durations (about 30 fps). Loops wrap. One-shots start at frame
  0, loop if shorter than 2.2 s, and fade over 0.3 s from 2.2 s on while they keep playing.
- **Loading:** a clip is decoded on its own short-lived thread when it is picked; the episode's
  clock starts when it arrives. A clip that fails to decode ends the episode (one `warn`).
  Decoded frames live as long as an actor uses them; nothing is decoded at startup.

### FR-ACT-3 Placement (D352)

- Box: 48 x 48 pt, the whole file (the Noto artboard has its own margin).
- Home position: right edge = `geo.sheet.x1` - 10 pt (clears the scrollbar track), bottom edge =
  `geo.sheet.y1` - 8 pt, floored to whole device px.
- **Blank-cell rule:** candidates are the home position, then the same x moved up by whole rows
  while the box top stays at or below the middle of the sheet. The first one whose touched cells
  are all blank wins; if none, home. Blank = character space, default background, no INVERSE,
  underline or strikeout flag, no wide-character spacer, and no image on the row. Evaluated at
  episode start and then after the pane's snapshot changed, at most once per 250 ms. While its
  place is still blank the box stays there, else it jumps.
- The actor composites through the existing FigBox loop in `shaders/pass_b.wgsl`: above the
  paper and **below the ink**, so text over it stays readable.
- No actor in a pane smaller than 300 x 160 pt, while the pane's search is open, in plain mode, in
  the lamp game, or with `effects.ai_motion = false`. A closed gate ends the actor at once; when it
  opens again during a looping episode the clip fades in again.
- At most 4 actors per window: running ones keep their place, then the focused pane, then the
  latest episode.
- The result mark (top-right) and the actor coexist, in the same pane too. Father Frost ends
  at once (`wan_end`) when an actor starts in his pane and does not start in a pane with an actor;
  the other visitors stand beside it (`visitors.md` FR-VIS-9).

### FR-ACT-4 Mood rules (D353)

Mood clips play only when the pane's summary is `idle`, checked when the summary becomes `idle`
(not periodically). At most one mood episode per pane per 60 minutes (any rule). First match wins:

1. **Night:** local time 01:00:00 .. 05:59:59 -> random among ghost, owl, sleep, yawn.
2. **Long session:** the pane has had a non-`None` summary continuously for >= 2 h (the
   timestamp of the first summary after the last `None`) -> coffee.
3. **Session start:** this is the first `idle` after the summary went from `None` to non-`None`
   -> random among hatching-chick, plant, smiley-cat.

Pins do not apply to mood (no `ai_motion_mood` pick key; `effects.ai_motion_mood` is on/off).
The 60-minute limit and the long-session start are per pane, in memory, reset when the pane
closes.

### FR-ACT-5 Frames, Reduce Motion, occlusion (D354)

- `Win::actor_deadline()` (`None` when nothing shows, the window is occluded or `pace_waiting`),
  joined into `App::next_deadline` and its tick next to `mark_deadline`; the work is
  `Win::actor_frame` in `win/frame.rs` next to `mark_frame`, and its result joins the "nothing to
  draw" test there. A frame is due when the file frame changes or, during a fade, every 1/30 s.
- No frames and no timers when no actor shows.
- **Reduce Motion:** the frame at 40 % of the clip's length, still, with the same fades.
- Unfocused but visible windows animate. A hidden tab or occluded window draws nothing; a loop
  continues when shown again, a one-shot whose time passed does not play.
- **Budget:** CPU of one actor step (frame choice, scaling, upload) <= 0.50 ms median at 2x. The
  CPU use of the whole app during a loop is measured and reported to the owner.

### FR-ACT-6 Configuration and Settings (D355)

New keys in `[effects]` (`crates/inkterm-config/src/schema.rs` `Effects`, the `FIELDS` table,
the app mirror `cli.rs` `Effects` and `config_bridge.rs` `effects_of`, the goldens):

| Key | Kind | Default | Meaning |
|---|---|---|---|
| `ai_motion` | Bool | `true` | the actor on/off |
| `ai_motion_mood` | Bool | `true` | mood rules on/off |
| `ai_motion_working` | Enum(`random` + the 19 working names) | `"random"` | pin |
| `ai_motion_blocked` | Enum(`random` + 7 names) | `"random"` | pin |
| `ai_motion_done` | Enum(`random` + 15 names) | `"random"` | pin |
| `ai_motion_error` | Enum(`random` + 13 names) | `"random"` | pin |

Field docs: the strings of the `FIELDS` table (`schema.rs`).

Settings (`crates/inkterm-config/src/rows.rs`, Appearance > "Motion", after the Weather row):

1. Toggle "AI status animations", key `effects.ai_motion`, hint "Shows what Claude and other AI
   tools are doing (OSC 7501)".
2. Toggle "Mood animations", key `effects.ai_motion_mood`, `.dep("effects.ai_motion")`, hint
   "Night owl, coffee after two hours, welcome".
3. Four `Select(Options::Fixed(...))` rows "While working", "Waiting for you", "Done", "Failed"
   with keys `effects.ai_motion_working|blocked|done|error`, `.dep("effects.ai_motion")`;
   entries: ("Random", "random") first, then one per clip with its label = the clip name with `-`
   as space and the first letter capitalised ("Thinking face"), in catalog order.

No macOS notification is posted by this feature (D356).

---

## 3. Assets (D357)

- Source: Google Noto Animated Emoji,
  `https://fonts.gstatic.com/s/e/notoemoji/latest/<code>/512.webp`, CC BY 4.0. Owner's OK for the
  download of these 62 files: 2026-12-22.
- `scripts/noto-motion.py` (run with `uv run`, Pillow pinned) reads `scripts/noto-motion.tsv`
  (code, name, group), keeps the downloads in `target/noto-src/` and writes
  `assets/motion/<name>.webp`: 96 x 96 px, every frame and duration kept, lossy WebP quality 80,
  alpha quality 90. Total 10 MB.
- `assets/ASSETS.md`: a table with name, group, code, frames, length and SHA-256 of each file.
  `NOTICE` section 6: credit, licence URL, "resized to 96 px and re-encoded as WebP", and one
  "(shipped as assets/motion/<name>.webp)" line per file. `scripts/release-guard.sh` checks those
  lines for `assets/motion/*.webp` as it does for `assets/lottie/*.json`.
- Shipping: the files lie in `Contents/Resources/motion/` of the bundle (`just bundle`, `just dist`)
  and are read when a clip is picked (`crates/inkterm-app/src/resources.rs`; a development build
  reads `assets/motion/`). They are not compiled in: a universal binary would hold them twice.
  The catalog of names is in `crates/inkterm-render/src/actor.rs`.

---

## 4. Drawing (crate `inkterm-render`, D358)

- `actor.rs`: `Clip::decode(bytes)` reads the animated WebP with the `image` crate (composited
  full frames) and stores each frame as premultiplied **linear** RGBA8 (the wanderer's encoding,
  `srgb_to_linear`), plus the end time of each frame. `Clip::frame_at(t)`.
- `Clip::scaled(frame, side)`: identity at 96 px (2x), otherwise an area average down to
  `side = min(ceil(48 x scale), 96)` px (48 px at 1x). Pass B reads the atlas 1:1.
- Atlas: a row of `ACTOR_SLOTS = 4` squares of `ceil(48 x scale)` px under the mark row.
  `MARK_SLOTS` becomes the literal 7, `FIGURES = 1 + MARK_SLOTS + ACTOR_SLOTS = 12`, regions
  8..=11; `array<FigBox, 12>` in `lamp_common.wgsl`; `POST_PARAM_VEC4S` follows. The stroke layer's
  buffers and parameter slots do not change.
- `Figures::set_actors(&[ActorDraw])` with `ActorDraw { pane, origin, fade, rgba: Arc<Vec<u8>>,
  version }`: one slot per pane, kept while the pane lists an actor; the pixels are
  uploaded with `write_texture` when `version` changed, the slot was reassigned or the atlas was
  recreated. `release_if_idle` also requires no actors.

---

## 5. Tests (suite T-ACT)

| Test | Where | Checks |
|---|---|---|
| `status::tests` | `inkterm-term` unit | every rule of FR-PS-1 and FR-PS-2: limits, absent vs discarded, base64 with and without padding, clear by subtree, eviction, app inheritance, shown order, `serial` |
| `t_status` | `inkterm-term` it | through `Terminal`: query then `CSI c` are answered in that order; 7501 bytes exact; BEL and ST; over 4096 bytes discarded; 133 `A` drops working, keeps done; RIS clears, DECSTR keeps; a mirror answers nothing; replay carries the records, marks them replayed and clears a stale one |
| `actor::tests` | `inkterm-app` unit, fake clock | group map, pick with seed, no repeat, pin, 0.6 s hold, fades, one-shot length, new `serial`, replayed done, idle, mood windows and limits, admission |
| `place` tests | `inkterm-app` unit | home, climb, half limit, inverse / background / spacer cells, small pane |
| `catalog` tests | `inkterm-render` unit | 62 entries, group counts, names match `noto-motion.tsv` and the schema enums, every file decodes with the frame count and length of ASSETS.md, square 96 px |
| `t_actor` | `inkterm-render` it (GPU) | pixels of a solid actor on the paper; a mark and an actor in one pane; fade; released atlas; slot reuse shows no old pixels |
| `actor_e2e` | `inkterm-app` it, hidden window | a child reports working, blocked, done: these episodes in this order, no frame after the last one; a pin; the switch |
| `actor_cpu` | `inkterm-app` it, release, hidden | CPU while a clip loops (reported), main-thread step <= 0.50 ms median |

---

## 6. Work packages

1. **WP1** OSC 7501 (section 1), then a check with the real `claude` binary that it sends reports.
2. **WP2** assets and drawing (sections 3 and 4).
3. **WP3** the actor, config and Settings (section 2).
4. **WP4** docs (MAP, TESTING, DEVIATIONS), Opus review of the diff, demo in an isolated HOME.

Done per WP: fmt, clippy in default and `e2e-hooks` builds, tests. The owner approves every commit,
push and PR.

---

## 7. Decisions (rows for `docs/DEVIATIONS.md`)

| ID | Where | Decision | Why | Source |
|---|---|---|---|---|
| D344 | FR-PS-1 | OSC 7501 rev 0.4 is consumed by the pre-parser, 4096 bytes at most, with the protocol's reject rules. | Claude Code reports its state this way once the terminal answers the query; no hooks or heuristics. | Owner (2026-12-21) |
| D345 | FR-PS-1 | `title` and `msg` are validated and dropped. | The owner asked for animations, not text; program text needs its own design. | Builder default |
| D346 | FR-PS-2 | 256 records, shown order blocked > error > working > done > idle; the replay carries the records. | The protocol's rules; a reattached pane must know its state. | Protocol, review |
| D347 | FR-PS-3 | Exact query reply, before the DA reply, never from a mirror. | Feature detection is the query followed by DA. | Protocol, D-SS-9 |
| D348 | FR-ACT-1 | working and blocked loop; done, error and mood play 2.2 s + 0.3 s fade. | Owner: "Play once ~2.5 s, then fade". | Owner (2026-12-21) |
| D349 | FR-ACT-1 | snail joins working, heart-eyes-cat done, scream-cat error. | They read as states, not moods. | Builder default |
| D350 | FR-ACT-2 | A replayed done or error plays nothing. | It would play again on every reattach. | Builder default |
| D351 | FR-ACT-2 | Random per episode without repeating the last pick, pin per state, 0.6 s minimum, 150 ms fades. | Owner: "Random from group + Settings", clarified the same day. | Owner (2026-12-21) |
| D352 | FR-ACT-3 | 48 pt at the bottom-right, climbs to blank rows up to mid-sheet, below the ink, 4 per window. | Owner: "Bottom-right corner, 48 pt"; text stays readable. | Owner, builder |
| D353 | FR-ACT-4 | Mood: night 01:00-05:59, 2 h session, session start; once per pane per hour; only on idle. | Owner: "Yes, time rules". | Owner (2026-12-21) |
| D354 | FR-ACT-5 | The file's own frame rate, nothing when idle, a still frame under Reduce Motion. | Smooth, and free when nothing happens. | Builder default |
| D355 | FR-ACT-6 | Keys `effects.ai_motion*`; Settings rows in Appearance > Motion. | One place with the other motion switches. | Builder default |
| D356 | section 2 | No macOS notification from this feature. | Owner: "No, animation only". | Owner (2026-12-21) |
| D357 | section 3 | 62 Noto clips shipped as 96 px WebP (10 MB) instead of an extended Lottie engine. | velato ignores effects, expressions and merge paths some of them need, so they would look wrong. | Owner: "Ready WebP" (2026-12-22) |
| D358 | section 4 | Actors are uploaded into 4 new atlas regions by the CPU, like the wanderer. | No new GPU pass; the marks are untouched. | Builder default |
