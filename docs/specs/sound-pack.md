# Mechanical keyboard sound pack - specification draft

Status: reviewed (Opus PASS 2026-11-19), merged into SPEC.md; awaiting owner approval. This file is the detailed annex.

History: **draft for owner approval** (2026-11-19). Written as a separate file so it can be merged
into `SPEC.md` later; section "Merge map" at the end lists where each part goes. Decisions carry
D164..D171 (clear-fall uses D142..D153, the Settings window D154..D163).

Owner decision this draft is built on (relayed by the coordinator on 2026-11-19, label verbatim):

| Topic | Owner's choice | Meaning in this spec |
|---|---|---|
| Typing sound | "Tactile, yumshaq thock (Recommended)" | A new default pack `mechanical`: recorded tactile switches (Brown or Holy Panda class), soft low "thock", no click jacket. The current synthesised bank stays as pack `typewriter`. |

Coordinator constraints (2026-11-19): real recorded samples, not synthesis; separate sets per key
class; key-down and a softer key-up; 3-5 round-robin variants per class plus the existing pitch
and gain jitter; FR-SND latency, polyphony and repeat caps and Secure Input mute unchanged; the
clear-fall landing ticks use the active pack; CC0 or public domain only, source, licence and
SHA-256 in `assets/ASSETS.md` and `NOTICE`; samples compiled in (D95) with a stated size budget;
a Settings row and a Play sample button. **Downloading any sample needs the owner's approval
first** (candidates in section 6; nothing is downloaded by this draft).

---

## 1. Behaviour summary

With `sound.enabled = true` and `sound.pack = "mechanical"` (the new default pack), every user key
press sounds like a soft tactile mechanical keyboard: a key-down "thock" and, when the key is
released, a quieter key-up. Space, Enter and Backspace have their own deeper, longer samples
(stabilised keys), modifiers their own lighter ones. `sound.pack = "typewriter"` gives exactly
today's behaviour. Sounds stay **off by default** (`sound.enabled = false`, FR-SND-1 unchanged);
the pack decides only what plays once they are on.

---

## 2. Functional requirements

### FR-SND-5 Packs (D164)

- `sound.pack = "mechanical" | "typewriter"`, default `"mechanical"`. Unknown value: config
  error (SPEC 7 rules: the last good value stays, error banner).
- `typewriter` is the current bank (`key`, `space`, `return`, `backspace`, synthesised,
  FR-SND-4, D95) with today's key mapping (`kind_for_key` and its call site in
  `crates/inkterm-app/src/win/input.rs`, unchanged); it has no key-up and no modifier sounds.
  The only behaviour change for it is the rate-limit fix of FR-SND-9.
- The bell (`bell.audio`, `bell.strength`) is **not** part of a pack; both packs use the existing
  bell sounds.
- A pack change applies to the next sound (live reload, no restart, no device reopen); voices
  already playing finish.
- **API (audio crate):** `SoundKind` gains `Mech { class: MechClass, up: bool }` (`MechClass` =
  `Alpha | Space | Enter | Backspace | Modifier`); the engine's settings gain `pack: AtomicU8`,
  read per request; `Audio::play_sample(pack, volume)` serves the Settings button (it uses the
  given pack and volume, not the configured ones). `Player::play` gains `repeat: bool` (the typewriter call site passes `event.repeat`); `Player` gains `key_down(code, class,
  repeat)`, `key_up(code)` and `clear_pressed()` (FR-SND-7).

### FR-SND-6 Key classes in the mechanical pack (D165)

| Class | Keys (winit logical key) | Down | Up |
|---|---|---|---|
| `alpha` | every key `kind_for_key` maps to `Key` today (printable, incl. Option-typed characters); plus Tab, Escape, Delete (forward), arrows, Home, End, Page Up, Page Down, F1-F20 | yes | yes |
| `space` | Space | yes | yes |
| `enter` | Enter, keypad Enter | yes | yes |
| `backspace` | Backspace | yes | yes |
| `modifier` | Shift, Control, Option, Command (left or right) | yes | yes |
| `modifier` | Caps Lock | yes, on every Caps Lock event | never |

- **Call site:** one call at the **top of `Win::key`** (`win/input.rs`), right after
  `modifier_only` is computed and before every filter and early return (IME `track_key`,
  `consumed.release`, hold, carry, search, bindings, Cmd shortcuts), using `KeyboardInput`
  events only, never `ModifiersChanged`. So shortcuts (Cmd+C, bound keys), keys typed into the
  find bar, keys during an IME composition and the releases Inkterm swallows all sound: the pack
  models the physical keyboard. The typewriter call site stays where it is.
- **Caps Lock:** macOS reports Pressed when Caps Lock turns on and Released when it turns off,
  and nothing for the physical release. Each Caps Lock event (Pressed or Released) plays one
  `modifier` down and never an up; it is not entered in the pressed table.
- A dead key (`Key::Dead`) plays `alpha`. Fn, Globe and media keys never reach `Win::key` and are silent. Keys typed in the Settings
  window and in dialogs do not reach `Win::key` and are silent.

### FR-SND-7 Key-down and key-up (D166)

- The app sends `key_down(code, class, repeat)` on a press and `key_up(code)` on a release, with
  the physical key code. The **audio worker** owns the pressed table (one per app, at most 32
  entries; a 33rd concurrent press is not tracked and its up is silent) and plays an up only for
  a code whose down it actually started (after the rate limit, stale drop, queue and mixer
  decisions), so a release after a dropped, muted or rate-limited down, or after a press in
  another app, is silent.
- Auto-repeat presses (`KeyEvent::repeat`) play the down set; repeats never add an up; the
  single release at the end plays one up.
- `clear_pressed()` is sent when the window loses key status, on Secure Input start and on
  `sound.enabled` turning off (a release after that is silent).
- Up level: the up samples are recorded quieter; in addition the mixer applies a fixed
  **-6 dB** to every up sound so a pack whose ups are recorded too loud still sits under the
  downs.

### FR-SND-8 Variants and jitter (D167)

- Every class has **3 to 5** down variants and **3 to 5** up variants (the coordinator's range;
  FR-SND-2's "at least 4" is relaxed to "at least 3" for the mechanical pack only, because
  well-matched CC0 recordings are scarce). The typewriter pack keeps its 4-5.
- Choice: the existing `Chooser` (random, no immediate repeat) per class and direction.
- Jitter: the existing +-4% pitch and +-2 dB gain (`PITCH_SPREAD`, `GAIN_SPREAD_DB`) on every
  mechanical sound.

### FR-SND-9 Engine limits (D168)

- Latency: key event to first audible sample <= 20 ms (SPEC 9 "Sound latency"); every committed
  down and up sample starts within **2 ms** of its first audible sample (onset trimmed, section 4).
- **Rate limit (fix, both packs):** today `Worker::play` (`crates/inkterm-audio/src/lib.rs`)
  runs the 12/s `RateLimiter` on every non-bell sound, so a typist above 12 strokes per second
  already loses sounds, contrary to FR-SND-2 ("Key repeat plays at most 12 sounds per second").
  From now on the limiter counts **only auto-repeat downs** (the play command carries
  `repeat: bool`); first-press downs, ups and `Land` are not rate-limited (ups are bounded by
  downs, `Land` by FR-FX-6's 30/s).
- Polyphony: the global 8 voices (`MAX_VOICES`). `Voice` gains `class: Down | Up | Land | Bell`.
  When all 8 are busy: a Down or Bell steals the oldest Up or Land voice if there is one, else
  the oldest voice (today's rule, `VoiceMixer::start`); an Up or Land request is dropped.
  Typewriter sounds are class Down, so their stealing is unchanged.
- Secure Input mute (FR-SND-3) covers downs, ups and `Land` alike.
- Stale-drop (`STALE_AFTER` 50 ms) and the 30 s idle device close unchanged.

### FR-SND-10 Clear-fall landing ticks (D169; amends FR-FX-6 / D151)

- `Land` uses the **active pack**: `typewriter` plays the synthesised paper tick of FR-FX-6;
  `mechanical` plays the `alpha` **up** set (the softest recorded click; 3-5 variants, an
  exception to FR-FX-6's "at least 4"), at the FR-FX-6 level (`sound.volume` x 0.25 x impact
  factor; the -6 dB up offset is not added on top).
- All other FR-FX-6 gates (user-caused only, 2 voices, 30 per second per window, key window
  only, never steals) are unchanged.

---

## 3. Configuration (SPEC 7, `[sound]`)

```toml
[sound]
enabled = false
pack = "mechanical"              # mechanical | typewriter
volume = 0.5
mute_on_secure_input = true
```

`pack` is global like the rest of `[sound]` (not nestable in profiles). Settings window (amends
`docs/specs/settings-window.md` FR-SET-2, Sound section; D170):

| Row | Key | Control | Depends on |
|---|---|---|---|
| Typing sounds (was "Typewriter sounds" on the artboard) | `sound.enabled` | Toggle | |
| Sound pack (new, directly below) | `sound.pack` | Pop-up: "Mechanical (soft tactile)", "Typewriter" | Typing sounds |
| Volume, Mute during Secure Keyboard Entry | unchanged | unchanged | Typing sounds |
| Try it | none | Button "Play sample": plays a short fixed phrase (`ls -la` + Return: 5 alpha, 1 space, 1 enter key strokes, each down then up 70 ms later, 120 ms apart) with the pack and volume **shown** in the window, even before the change is written (`Audio::play_sample`); disabled and dimmed while Typing sounds is off (D163); respects the Secure Input mute | Typing sounds |

The Sound section lede changes from "Typewriter keys while you type, and the bell." to "Key
sounds while you type, and the bell." (the artboard text named the old only pack).

---

## 4. Assets (D171)

- **Source rule:** CC0 1.0 or a public-domain dedication stated on the source page **for each
  file**; no CC-BY (it adds attribution duties in every binary we ship; not needed when CC0
  exists), no CC-BY-SA, GPL, "free for personal use", "royalty free" without a licence text,
  unclear or missing licence, AI-generated sets of unknown provenance, or files extracted from
  other apps (Mechvibes, Klack) whose pack licences are unknown. One recording session per pack
  is preferred so all classes share a keyboard and room; mixing sources is allowed only when the
  owner approves the listening test.
- **Download:** only after the owner approves the exact source URLs (coordinator rule). The
  builder records for each source file: URL, author, licence name and URL, the licence text as
  shown on the page (quoted in ASSETS.md), download date, original filename, original SHA-256.
- **Processing** (reproducible, scripted in `tools/sounds/import-mechanical.sh`, checked in;
  macOS built-in `afconvert` only, no new dependency):
  1. convert to mono 16-bit PCM 48 kHz WAV (`afconvert -f WAVE -d LEI16@48000 -c 1 --mix -r 127 --src-complexity bats`: stereo is mixed down, resampling at the highest quality; Core Audio decodes FLAC since macOS 10.13). The step is reproducible only on the macOS version recorded in ASSETS.md;
  2. (stroke detection, up pairing and class assignment: D173) cut into one stroke per file (down and up separately), cut points listed in a checked-in
     `tools/sounds/mechanical-cuts.toml` (source file, start, end in samples);
  3. trim the onset so the first sample above -40 dBFS is within 2 ms of the file start, cut the
     tail where it stays below -60 dBFS, 5 ms linear fade-out;
  4. normalise each class's **loudest** down variant to -3 dBFS peak and apply the same gain to
     the class's downs and ups alike (keeps natural variation);
  5. write `assets/sounds/mech_<class>_<down|up>_<n>.wav`, n = 0..4.
  Steps 3-5 are done by a new `inkterm-audio` bin `trim-sounds` (reuses `wav.rs`, no new crate).
- **Import tooling integrity:** `import-mechanical.sh` runs with `set -euo pipefail`; it first
  checks each source's SHA-256 against the value recorded in ASSETS.md and aborts on a mismatch;
  it accepts only regular files (no symlinks) directly in `assets/sounds-src/`; `trim-sounds`
  rejects cut ranges outside the decoded length and outputs over the length caps.
  `assets/sounds-src/` is added to `.gitignore` in the same change.
- **Format and size budget:** the committed files are the uncompressed mono 16-bit 48 kHz WAVs
  `wav.rs` already reads (no compressed codec: a decoder would add a dependency and a parser of
  untrusted-at-build-time data for a saving of a few hundred KiB). Lengths: alpha and modifier
  down <= 120 ms, up <= 80 ms; space, enter and backspace down <= 220 ms, up <= 120 ms.
  **Budget: all `mech_*.wav` together <= 768 KiB** (worst case at the length caps and 5 variants:
  683,800 B = 667.8 KiB: 2 x (120 + 80 ms) x 5 + 3 x (220 + 120 ms) x 5 at 96,000 B/s plus 50 x 44 B headers), enforced by a unit test. Today's bank is 1,448,608 bytes; the binary grows by
  at most 768 KiB.
- **Provenance enforcement:** `assets/ASSETS.md` gets a "Sounds (recorded, mechanical pack)"
  section with one row per committed file (file, SHA-256, source file, cut range) plus one block
  per source (fields above, licence text quoted). `NOTICE` section 1.2 gains the sources (author,
  URL, "CC0 1.0" or "Public domain"). The combined SHA-256 line in ASSETS.md ("32 files, 1,448,608 bytes") is scoped to the synthesised files only. A unit test parses ASSETS.md and fails when a `mech_*.wav`
  has no row or its SHA-256 differs, or when a source block lacks a licence of `CC0-1.0` or
  `public-domain`.

---

## 5. Tests (additions to T-SND)

| Test | What it asserts |
|---|---|
| `pack_typewriter_unchanged` | With `pack = "typewriter"`, the full existing `kind_for_key` table and the existing T-SND tests give identical results; no key-up and no modifier sound. |
| `mech_class_mapping` | Table test over winit keys: printable, Option-typed, Tab, Escape, arrows, F5 -> alpha; Space; Enter and keypad Enter; Backspace; Shift/Control/Option/Command left and right and Caps Lock -> modifier; Cmd+C plays alpha; `Key::Dead` -> alpha; a key during preedit -> its class (see `mech_call_site`); Fn -> silent (never reaches `Win::key`). |
| `mech_key_up_pairing` | At the audio worker with a fake `Backend`: down then up plays down+up; an up whose down was rate-limited, stale-dropped, muted or never seen plays nothing; a 2 s auto-repeat plays <= 25 downs and exactly one up; `clear_pressed` empties the table; 33 concurrent presses track 32; Caps Lock Pressed and Released each play one modifier down and no up. |
| `mech_call_site` | `Win::key` with the mechanical pack: Cmd+C press and its swallowed release, a key typed into the find bar and a key during IME composition each produce `key_down`/`key_up`; `ModifiersChanged` alone produces nothing; with the typewriter pack the existing call site and `kind_for_key` results are unchanged. |
| `rate_limit_repeat_only` | Worker, both packs: 10 distinct keys per second, each down+up, for 5 s: nothing dropped; auto-repeat downs capped at 12/s; `Land` not counted. |
| `mech_up_gain` | Up sounds reach the mixer at the class gain -6 dB (+- jitter bounds). |
| `mech_voice_priority` | 8 voices busy with ups: a down steals the oldest up; 8 busy with downs: a down steals the oldest down (today's rule), an up and a `Land` are dropped; a bell steals an up first; typewriter sounds steal as today. |
| `mech_pack_switch_live` | Config reload from typewriter to mechanical mid-typing: the next press uses the new pack, playing voices are not cut, the device is not reopened. |
| `mech_land_uses_pack` | Clear-fall `Land` with each pack plays the pack's sound at the FR-FX-6 level. |
| `mech_assets_format` | Every `mech_*.wav` decodes with `wav.rs` (mono, 16-bit, 48 kHz), 3-5 variants per class and direction, lengths within the caps, first sample above -40 dBFS within 2 ms (96 samples), total bytes <= 768 KiB. |
| `mech_assets_provenance` | ASSETS.md row and SHA-256 per file; every source licence is `CC0-1.0` or `public-domain`; NOTICE names every source. |
| `sound_latency_mech` (T-BENCH, real device) | The existing sound-latency measurement run with the mechanical pack: p99 <= 20 ms. |
| Settings `set_sound_pack_row` (T-SET) | The pop-up writes `sound.pack`; Play sample uses the shown pack and volume before the write; disabled with Typing sounds off (D163). |
| Manual (T-APP row) | Owner listening test: soft tactile thock, ups quieter than downs, Space/Enter deeper, no clicks or cut tails, typing at 100 wpm without audible voice dropping. |

---

## 6. Candidate sources (for owner approval; nothing downloaded)

Licence read on each Freesound page by the builder on 2026-11-19: every one shows "Creative
Commons 0" with the text "You can copy, modify, distribute and perform the sound, even for
commercial purposes, all without the need of asking permission to the author." Freesound needs a
login to download, so the **owner downloads** the approved files into
`assets/sounds-src/` (repo-relative) (git-ignored, never committed); the builder hashes and
imports them from there. Third-party packs (e.g. the Thock Linux app, which lists several of these
sources) were used only to find candidates; files are taken from the original uploads only.

| # | Source page | Author | Switch | File | Use | Rank |
|---|---|---|---|---|---|---|
| S1 | https://freesound.org/people/majod/sounds/400167/ | majod | Cherry MX Brown (tactile) | FLAC, 1:03.8, 48 kHz, 16-bit, stereo, 5.8 MB | All classes and ups sliced from one session (one keyboard and room, real round-robin variants) | Recommended |
| S2 | https://freesound.org/people/Foxfire-/sounds/570754/ and https://freesound.org/people/Foxfire-/sounds/570755/ | Foxfire- | Cherry MX Brown | WAV, 0.36 s / 0.35 s, 44.1 kHz, mono; one isolated press and one release | Clean alpha down/up reference; only one take each, so variants would be jitter copies (fallback only) | Fallback |
| S3 | https://freesound.org/people/DarcyConroy/sounds/249889/ | DarcyConroy | Cherry MX Brown (Kinesis Advantage) | WAV, 0:34.8, 44.1 kHz, stereo, 5.8 MB, noise-reduced | Alternative single-session source if S1 has room noise or few large-key strokes | Alternative |
| S4 | https://freesound.org/people/Capt.Jack/sounds/813210/ | Capt.Jack | unspecified mechanical, large key | WAV, 0.39 s, 44.1 kHz, mono | Space/Enter/Backspace only if S1 lacks clean large-key strokes | Optional |
| S5 | https://freesound.org/people/Xemptful/sounds/660387/ | Xemptful | unspecified mechanical | MP3, 5.7 s, 48 kHz, stereo | Not recommended: lossy MP3 source, switch type unknown | Rejected |

Holy Panda: no source with a clear CC0 or public-domain licence was found (Mechvibes packs are
"personal use"); Cherry MX Brown is the closest licensable tactile switch. If no candidate passes
the owner's listening test, the pack is not shipped and the default stays `typewriter` (D171) (passed 2026-11-19: D178).

---

## 7. Decisions (rows for `docs/DEVIATIONS.md`)

| D | SPEC ref | Decision | Reason | Status |
|---|---|---|---|---|
| D164 | FR-SND-5, 7 | `sound.pack = mechanical \| typewriter`, default mechanical; typewriter keeps today's bank and call site (only the FR-SND-9 rate-limit fix applies); the bell is pack-independent; a switch applies to the next sound; API `SoundKind::Mech`, `pack: AtomicU8`, `Audio::play_sample`. | Owner chose a soft tactile mechanical sound; keeping typewriter avoids taking away the existing one. | Owner (2026-11-19, "Tactile, yumshaq thock") + builder details |
| D165 | FR-SND-6 | Mechanical classes alpha / space / enter / backspace / modifier; navigation, Tab, Escape and F-keys use alpha; one call at the top of `Win::key` before every filter, `KeyboardInput` only, so shortcuts, find-bar keys, IME keys and swallowed releases sound; Caps Lock plays one modifier down per event and never an up. | A real keyboard sounds on every stroke (Klack, Mechvibes behave so); the typewriter rule is a typewriter metaphor. | Proposed: builder decision (2026-11-19) |
| D166 | FR-SND-7 | The audio worker owns the pressed table (one per app, 32 entries) and plays an up only for a code whose down it started; repeats add no up; ups at a fixed -6 dB; `clear_pressed` on focus loss, Secure Input and sounds off. | No orphan ups; bounded state. | Proposed: builder decision (2026-11-19) |
| D167 | FR-SND-8 | Mechanical pack needs 3-5 variants per class and direction (FR-SND-2's 4 relaxed to 3 for it only). | Coordinator range; matched CC0 recordings are scarce. | Proposed: coordinator range (2026-11-19) |
| D168 | FR-SND-9 | The 12/s limiter counts only auto-repeat downs (both packs; fixes today's cap on all typing); `Voice.class` Down/Up/Land/Bell: Down and Bell steal the oldest Up/Land first, else the oldest voice; Up and Land never steal; onset within 2 ms. | Keeps the 20 ms budget and the 8-voice cap at 100+ wpm with ups doubling the sound count. | Proposed: builder decision (2026-11-19) |
| D169 | FR-SND-10, FR-FX-6 | `Land` uses the active pack: typewriter paper tick, mechanical alpha up set, at the FR-FX-6 level. | Coordinator rule; the up click is the softest recorded sound. | Proposed: coordinator rule (2026-11-19) |
| D170 | FR-SET-2 | Settings Sound section: "Typing sounds" toggle label, new "Sound pack" pop-up, lede reworded; Play sample uses the shown pack and volume. | The artboard text named the typewriter as the only pack. | Proposed: builder decision (2026-11-19); visible text change for owner review |
| D171 | FR-SND-4, 8 | Recorded mechanical samples: CC0 / public domain only, owner-approved URLs, scripted reproducible import, uncompressed mono 16-bit 48 kHz, <= 768 KiB, provenance and size test-enforced; owner downloads (Freesound login) into git-ignored `assets/sounds-src/`; if no source passes the owner's listening test the pack does not ship and the default stays `typewriter`. Amends Q3 ("Synthesised") for this pack only. | Smallest safe path: no decoder dependency, provenance auditable. | Proposed: builder decision (2026-11-19) |
| D173 | FR-SND-6, 4 | Source policy and cutting: the 6 MB S1 FLAC stays out of git (`assets/sounds-src/` and `.DS_Store` git-ignored); only the cut `mech_*.wav` are committed (SPEC budget). S1 is one typing session, so `trim-sounds --propose` detects strokes (onset above -40 dBFS) and pairs each down with the next transient 30..200 ms later as its up; classes are assigned by measured features: large stabilised keys (space, enter, backspace) = the lowest spectral centroid and longest decay, modifiers = the quietest downs, alpha = the rest; the builder reviews the proposal, the chosen cuts are fixed in `tools/sounds/mechanical-cuts.toml`, and the owner's listening test confirms the class assignment. | A typing recording is not labelled by key; measurable features give a reproducible first cut, the owner's ear is the final check. Source hash `225e0dfe...78704` recorded in ASSETS.md. | Accepted: builder decision (2026-11-19) |
| D175 | FR-SND-5..9, FR-FX-6 | Audio API details left open (WP3a): `play_with(kind, repeat)` beside the unchanged `play`; `play_land(impact)` (impact clamped 0.2..1.0); `key_down`/`key_tap` are silent with the typewriter pack, `key_up` works with any pack; Caps Lock uses `key_tap` (down only, untracked, not rate-limited); a repeat down that started is tracked; the mechanical Land keeps its own no-repeat chooser over the alpha up set; up gain 0.5012 (-6 dB) applied in the worker; typewriter Land = 5 synthesised 40 ms ticks (`land_0..4.wav`); `inkterm-audio` uses the workspace `toml` to read the cut list; `.gitignore` `/tools/*` with `!/tools/sounds/` so the import tooling is committed. | Keeps the existing app API compiling; the rest follows the spec's intent with the least new surface. | Accepted: builder decision (2026-11-19) |
| D176 | FR-SND-6, 4 | Owner (2026-11-19, "S1-in oz seslerinden duzelt"): the classes S1 does not separate are derived from S1's own strokes. Space, enter and backspace: the 15 strokes with the lowest spectral centroid and longest decay that alpha does not use, 5 different strokes per class, resampled down (pitch and length) by a windowed-sinc resampler in `trim-sounds`: space x0.84, enter x0.88, backspace x0.92. Modifier: the 5 quietest downs alpha does not use, -3 dB; ups from the same strokes when paired, else the quietest unused ups. Noise floor (about -35 dBFS): every cut, alpha included, passes a downward expander (threshold 10 dB above the measured floor, ratio 1:4, 1 ms attack, 15 ms release), then the tail is cut where the gated envelope stays below -60 dBFS for 5 ms, with a 5 ms fade-out. `mechanical-cuts.toml` records `pitch` and `gain_db` per cut; ASSETS.md rows show them. | Every sound stays from one real keyboard with no new download; the derived classes are audibly lower like real stabilised keys; the gate keeps the room noise between strokes inaudible. The owner's listening test decides. | Owner choice + builder parameters (2026-11-19) |
| D177 | FR-SND-6, 4 | D176 refinements (WP3a): the expander looks 1 ms ahead so the attack does not eat the click onset; strokes are picked only if the down peak is at least -30 dBFS and the gated cut still reaches -34 dBFS (near-noise candidates skipped, so the derived classes differ slightly from the raw ranking); `gain_db` applies after the per-class normalisation (modifier peaks about -6 dBFS); measured floor -34.9 dBFS, threshold -24.9 dBFS. Result: 50 files, 186,344 bytes. | Keeps transients intact and avoids picking strokes that are mostly room noise. | Accepted: builder decision (2026-11-19) |
| D178 | FR-SND-5, 7 | Owner listening test passed (2026-11-19, "Beyendim, default et", on the offline demo of the D176/D177 samples): `sound.pack` defaults to `"mechanical"` in the config schema, the template, the Settings window and the tests; the D171 fallback to `typewriter` no longer applies. `sound.enabled` stays `false` by default (FR-SND-1). | Owner decision after listening. | Owner (2026-11-19) |
| D180 | FR-SND-5, FR-SND-6, FR-SND-7 | App wiring details (WP3b): the typewriter call site plays only with the typewriter pack (no double sound); `key_up` is gated on `sound.enabled` only so a key held across a pack switch still gets its up; the mechanical class map sends every non-empty `Character` (control characters such as Ctrl+C included) to alpha, models the physical keyboard; unidentified keys and F21+ are silent; the physical key code is `event.physical_key` via `to_scancode()` (macOS virtual key code; keys without one share `u32::MAX`); `clear_pressed` on key-status loss uses the pinned focus state (never fires under `--focus on`), on Secure Input start and on sounds turning off. The find-bar and IME call-site cases are guarded by a source-order test because winit's `KeyEvent` cannot be built in tests. | Matches the spec's physical-keyboard model with the least new surface. | Accepted: builder decision (2026-11-19) |
| D181 | FR-SND-4, FR-SND-9, 9 | Pre-warm (coordinator decision 2026-11-19, mainstream default): when typing sounds are enabled (launch, config reload, Settings toggle) the audio output stream is opened and started at once and the bank touched once by playing silence; the stream stays running while `sound.enabled` is true (the 30 s idle close then applies only while sounds are off, e.g. to the bell) and is closed when sounds are disabled. `just e2e-sound` asserts the first stroke after enable is <= 20 ms; idle CPU with sounds on and the stream warm is measured against the SPEC 9 idle rows. | The measured cold first stroke was 22-28 ms, over the 20 ms budget; a warm stream costs nothing while sounds are off. | Coordinator decision (2026-11-19) |

---

## 8. Merge map (where this goes in SPEC.md)

- 4.10: FR-SND-1 gains "the active pack (FR-SND-5) decides the sound"; FR-SND-2 notes the
  mechanical pack's 3-variant minimum; FR-SND-4 adds "or CC0 / public-domain recordings
  (mechanical pack, D171)"; new FR-SND-5..FR-SND-10.
- 7: `pack` in `[sound]`.
- 9: Sound latency row unchanged; binary size note +768 KiB max.
- 10: T-SND additions above.
- 11: a work package in the next milestone, after the owner approves the sources.
- 14: Q3 note: "mechanical pack uses CC0 recordings (D171)".
- `docs/specs/clear-fall.md` FR-FX-6 / D151: pointer to FR-SND-10 and its 3-variant exception for the mechanical `Land`; FR-SND-2 "starting another steals the oldest" amended by FR-SND-9 (voice classes) and its rate-limit sentence by the repeat-only rule.
- `.gitignore`: `assets/sounds-src/`. 5.x audio section: pressed table in the worker, `Voice.class`.
- `docs/specs/settings-window.md` FR-SET-2 Sound rows and D163: section 3 above.
- `docs/DEVIATIONS.md`: rows D164..D171. `assets/ASSETS.md`, `NOTICE`: at import time.
