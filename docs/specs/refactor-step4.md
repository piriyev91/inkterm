# Refactor step 4: the command line is a layer of the settings table, the hand-written option merge is deleted - implementation specification

Status: **draft 2 (2026-12-07), review of draft 1 and the rulings D-R4-37..D-R4-49 applied.** Step 4 of the 13-step migration
(`docs/specs/target-architecture.md`, row 4: "One settings table in `inkterm-config` with the
CLI as a layer; delete the hand-written option merge"). The owner approved step 4 on 2026-12-07
(relayed by the coordinator): "Settings single source (table in inkterm-config, CLI as a layer);
delete effective_options". Step 5 and later are out of scope. Decisions **D-R4-1..D-R4-49**
(section 14). Section 21 lists the items raised for the coordinator; every one is closed.

**Owner rule (in force from 2026-12-03): the spec decides everything before the build** (names,
paths, contents, commands, expected numbers); the developer never chooses. A point this spec does
not close is a gap: **the developer stops and reports it** (section 19.3).

Claims marked **(verified)** were checked on 2026-12-07 in `~/Documents/inkterm`, branch
`session-server`, HEAD `79c1776` (`docs: step 3 part C, measurements`), by reading the files
cited (no build, no test and no app was run for this spec). **(sourced)** = taken from the step 3
record (`docs/specs/refactor-step3.md` section 17, `target/r3-b-artifacts/`), not re-measured.
**(unverified)** = not yet run; section 15 collects those. Line numbers are of that tree; **the
quoted anchor text is normative, the line number is a hint**. An anchor that is not found exactly
as often as stated is a gap (stop and report).

All Rust text in this spec is normative up to what `cargo fmt --all` changes (D-R4-32): the
developer types it as written, runs `cargo fmt --all`, and keeps the formatter's result.

---

## 0. Parts, files and order

| Part | What | Files written |
|---|---|---|
| A | Characterization on BASE: the precedence tests and the golden matrix of the options. **No behaviour change, no production line changed** except one `mod` line under `#[cfg(test)]` | `crates/inkterm-app/src/config_bridge/precedence_tests.rs` (new), `crates/inkterm-app/src/config_bridge/precedence.golden` (new), `crates/inkterm-app/src/config_bridge.rs` (2 lines), `docs/MAP.md` (1 line), `docs/specs/refactor-step4.md` (this spec) |
| B | The change: `inkterm_config::cli` (the flag table and the layer), `Config::resolve_layered`, `derive_options` instead of `effective_options`, the parser hands table flags to the layer, living docs | `crates/inkterm-config/src/cli.rs` (new), `crates/inkterm-config/src/lib.rs`, `crates/inkterm-app/src/cli.rs`, `crates/inkterm-app/src/config_bridge.rs`, `crates/inkterm-app/src/config_bridge/audit_a_tests.rs`, `crates/inkterm-app/src/config_bridge/precedence_tests.rs`, `ARCHITECTURE.md`, `docs/MAP.md`; plus `docs/specs/refactor-step4.md` only when a D-R4 ruling was recorded after commit A |

There is no third part: the measurements part and its commit were dropped by the owner
(D-R4-38). The record of section 17 is filled in step 10, after step 9 passed, and lands as
commit D (records only, no measurements; D-R4-49).

Order (D-R4-23, the rule of D-R3-83): preconditions, AC-0 capture; Part A, its fast gates,
review, commit A; Part B on the tree at commit A, its fast gates, review, commit B; then every
heavy gate once on the final tree (step 9: `caffeinate -dimsu just ci full` once, AC-10, and
AC-11); then the record, its review and commit D (step 10). Three commits (A, B, D); four when
a heavy-gate fix lands as commit C (H-STOP, section 11). Each commit is made by the coordinator right after its own review
PASS, local only (D-R4-37).

**Not touched by any part (D-R4-26):** every file of `crates/inkterm-term`,
`crates/inkterm-mux`, `crates/inkterm-mux-proto`, `crates/inkterm-render`,
`crates/inkterm-workspace`, `crates/inkterm-input`, `crates/inkterm-audio`; in
`crates/inkterm-config` everything except `src/cli.rs` (new) and `src/lib.rs` (so `Cargo.toml`,
`src/diag.rs`, `src/edit.rs`, `src/keys.rs`, `src/parse.rs`, `src/path.rs`, `src/profile.rs`,
`src/rows.rs`, `src/schema.rs`, `src/settings.rs`, `src/store.rs`, `src/template.rs`,
`src/watch.rs`, `src/snapshots/`); `crates/inkterm-app/Cargo.toml`, `crates/inkterm-app/tests/`;
`fuzz/`; `docs/specs/session-server.md`, `docs/specs/settings-window.md`,
`docs/specs/target-architecture.md`, `docs/audit/`, `docs/PERF.md` (D-R4-38); the workspace
`Cargo.toml`, `Cargo.lock`, `.gitignore`, `.github/`, `.config/nextest.toml`, `tests/tools/`, `scripts/`, `justfile`,
`clippy.toml`; every file of `crates/inkterm-app/src/` not named in the table above (in
particular `app.rs`, `instance.rs`, `lib.rs`, `win/`). Section 8 item 1 checks these paths
mechanically; the files of `crates/inkterm-app/src/` are checked by the exact file lists of AC-4
and AC-7.

---

## 1. Facts this spec builds on

### 1.1 The settings table that exists today (verified)

- `crates/inkterm-config/src/schema.rs:1330` `pub static FIELDS: &[Field]` is the settings table:
  120 rows (`field!(` count of lines 1330-1552), one per configuration key. A row
  (`schema.rs:1207-1221`) has `section`, `key`, `kind: Kind`, `doc`, `example`, and the function
  pointers `get: fn(&Config) -> Val` and `set: fn(&mut Config, Val)`. `set` converts with
  `ConfVal::from_val` and writes the field; it does **not** clamp (`schema.rs:1312-1316`).
- `Kind` (`schema.rs:67-96`): `Bool`, `Int { min: i64, max: i64 }`, `Float { min: f32, max: f32 }`,
  `Str`, `Enum(&'static [&'static str])`, `Color`, `Palette`, `StrList`, `Chord`. `Val`
  (`schema.rs:50-63`): `None`, `Bool`, `Int(i64)`, `Float(f32)`, `Str`, `List`.
- `schema::field(section, key) -> Option<&'static Field>` (`schema.rs:1554`); `Field::path()` is
  `"{section}.{key}"` (`schema.rs:1233`).
- Layers that exist: `Config::default()` (defaults), the file (`parse`), `[profiles.default]` and
  the named profile (`Config::resolve(name) -> Result<Resolved, UnknownProfile>`,
  `crates/inkterm-config/src/profile.rs:88-118`). `Resolved` has `profile`, `config`, `command`,
  `cwd`, `env`.
- The command line is **not** a layer today. It is merged by hand in the app (1.2).
- `inkterm-config` is a dependency of `inkterm-app` (`crates/inkterm-app/Cargo.toml:40`) and of
  the fuzz crate (`fuzz/Cargo.toml:18`, which calls only `inkterm_config::parse`,
  `fuzz/fuzz_targets/config_parser.rs:8`). `inkterm-term`, `inkterm-mux` and `inkterm-mux-proto`
  do not depend on it (no `inkterm-config` line in their manifests; `grep` over every
  `Cargo.toml` of the repository on 2026-12-07).

### 1.2 The hand-written merge today (verified)

- `crates/inkterm-app/src/cli.rs:144-328` `pub struct Options`, 87 public fields (counted by
  command). `impl Default for Options` is hand-written (`cli.rs:330-427`).
  `Options::given: BTreeSet<String>` (`cli.rs:155`) records every argument that starts with `--`
  (`cli.rs:818-820`).
- `cli::parse_with_env` (`cli.rs:808-930`) writes flag values straight into `Options` fields:
  eight flags in its own `match` (`--font`, `--font-size`, `--font-weight`, `--font-embolden`,
  `--cols`, `--rows`, `--hold`, `--close`; `cli.rs:855-894`) and the rest in `look_flag`
  (`cli.rs:574-705`). `--scheme` is stored in `Options::scheme: Option<SchemeArg>`
  (`cli.rs:222`, `cli.rs:47-65`, `cli.rs:582`).
- `crates/inkterm-app/src/config_bridge.rs:178-366` `effective_options(cli, r, inherit_command)`
  clones `cli` and assigns one field per configuration key from `r.config`. For 26 flags the
  assignment is guarded by `given(&["--flag"])` (`config_bridge.rs:180`), so the flag's value in
  `cli` survives. The 26 flag-to-key pairs are written a second time in `given_keys`
  (`config_bridge.rs:842-876`), which feeds the Settings window's "Overridden on the command
  line" note (`ConfigState::command_line_keys`, `config_bridge.rs:835`, used at `app.rs:1337`).
- The value ranges of the flags are written a third time, as literals in the parser
  (`cli.rs:861-863`, `874-876`, `881-883`, `888-890`, `619-621`, `627-629`, `641-643`,
  `680-682`). They equal the `Kind` ranges of the rows (`schema.rs:1337`, `1338`, `1341`, `1366`,
  `1394`, `1410`, `1447`, `1454`). The one flag without a range is `--cursor-blink-timeout`
  (`cli.rs:612-615`, any `u64`); its row is `int(0, 86_400)` (`schema.rs:1464`).
- Callers of `effective_options`: `ConfigState::options_for` (`config_bridge.rs:593`) and four
  test calls in `config_bridge/audit_a_tests.rs:71`, `72`, `124`, `125`. Callers of `given_keys`:
  `command_line_keys` and one test (`config_bridge.rs:1096`, `1103`).
- Other readers of `Options::given`, which stay as they are: `instance.rs:291` (`ignored_flags`),
  the test at `instance.rs:763`, and `win/mod.rs:817-818` (`--font-size`, `--cols`, `--rows` for
  the first window's grid).
- `SchemeArg` and `Options::scheme` are used only in `cli.rs` and `config_bridge.rs:308-315`.
- No code builds an `Options { .. }` literal outside `impl Default for Options` (`grep` on
  2026-12-07).
- The parse output is read, before the configuration is loaded, only by
  `config_bridge::ConfigState::load` (`lib.rs:147`), `instance::acquire` (`lib.rs:157`;
  `working_directory`, `profile`, `command`, `instance.rs:311-316`) and
  `instance::ignored_flags` (`lib.rs:159`; `given`).

### 1.3 The 26 flags, their keys and how today's code treats them (verified)

Order as in `given_keys` (`config_bridge.rs:843-870`). "Merge today" is the `effective_options`
line.

| # | Flag | Key | Value today | Range / names today | Merge today |
|---|---|---|---|---|---|
| 1 | `--font FAMILY` | `font.family` | text | - | `:196` not given and the file's family differs from the default: `Some(family)` |
| 2 | `--font-size PT` | `font.size` | `f32` | 4..=96 | `:199` |
| 3 | `--font-weight NAME` | `font.weight` | `FontWeight::parse` | regular, medium, semibold, bold | `:202` |
| 4 | `--font-embolden PX` | `font.embolden` | `f32` | 0..=1 | `:207` |
| 5 | `--cols N` | `window.columns` | `u16` | 2..=1000 | `:212` |
| 6 | `--rows N` | `window.rows` | `u16` | 1..=500 | `:215` |
| 7 | `--hold` | `general.on_exit` | none | - | `:218` |
| 8 | `--close` | `general.on_exit` | none | - | `:218` |
| 9 | `--desk-margin PT` | `window.desk_margin` | `f32` | 0..=40 | `:221` |
| 10 | `--theme NAME` | `appearance.theme` | `ThemeKind::parse` | lamp, daylight | `:253` |
| 11 | `--scheme NAME` | `appearance.scheme` | `SchemeArg::parse` | paper, night | `:308` |
| 12 | `--follow-system` | `appearance.follow_system` | none | - | `:260-264` |
| 13 | `--plain` | `appearance.plain` | none | - | `:265` (`cli.plain \|\| file`) |
| 14 | `--vignette X` | `appearance.vignette` | `f32` | 0..=1 | `:266` (`cli.vignette.or(file)`) |
| 15 | `--ink-style NAME` | `ink.style` | `InkStyle::parse` | fresh, seasoned, worn, clean | `:267` |
| 16 | `--colors NAME` | `colors.mode` | `ColorMode::parse` | ink, exact | `:272` |
| 17 | `--cursor-skin NAME` | `cursor.skin` | inline match | guide, classic | `:277` |
| 18 | `--lamp on\|off` | `lamp.enabled` | inline match | on, off | `:280` |
| 19 | `--lamp-model NAME` | `lamp.model` | `LampModel::parse` | bottom, fan | `:286` |
| 20 | `--lamp-gates NAME` | `lamp.bottom.gates` | `BottomGates::parse` | mock, midway, strict, and `off` = mock (`crates/inkterm-render/src/model/look.rs:155`) | `:291` |
| 21 | `--lamp-floor X` | `lamp.bottom.floor` | `f32` | 0..=1 | `:296` |
| 22 | `--lamp-follow-ms MS` | `lamp.follow_ms` | `f32` | 0..=400 | `:299` |
| 23 | `--copy-on-select on\|off` | `selection.copy_on_select` | inline match | on, off | `:333` |
| 24 | `--bell-audio on\|off` | `bell.audio` | inline match | on, off | `:336` |
| 25 | `--cursor-blink on\|off` | `cursor.blink` | inline match | on, off | `:357` |
| 26 | `--cursor-blink-timeout S` | `cursor.blink_timeout_s` | `u64` | none | `:360` |

The names the render-side `parse` functions accept equal the `config_enum!` names of the schema
(`schema.rs:273-403`) for every row; the single extra name is `off` of row 20 (verified by
reading `look.rs:41-42`, `74-75`, `120-121`, `155-157`, `palette.rs:32-33`, and the schema enums;
`FontWeight` and `InkStyle` by their variants and the schema names). Error messages of the parser
(`number` at `cli.rs:542-546`, `choice` at `cli.rs:564-567`, and the literals named in 1.2):

- missing value: `{flag} needs a value`; for `--font`: `--font needs a family` (`cli.rs:855`);
- not a number: `{flag}: not a valid number: {value:?}`;
- out of range: `{flag} must be between {min} and {max}`;
- unknown name: `{flag}: unknown value {value:?}`.

Flags that set **no** configuration key and stay in the app's parser: `--look-preset`,
`--lamp-soft`, `--lamp-hard`, `--lamp-candidate`, `--lamp-half-angle`, `--lamp-set`,
`--no-flicker`, `--emissive-y`, `--reduce-motion`, `--increase-contrast`, `--focus`
(`look_flag`), and every flag of the `match` in `parse_with_env` other than the eight of 1.2.

### 1.4 Special rules of the merge that must survive (verified)

- **R-a** `--font`: the default family is written into `Options::font` only when `--font` names
  it; a file that names the default family leaves `font` at `None` (`config_bridge.rs:196-198`).
- **R-b** `--lamp-model`, `--lamp-gates`: the file's default value yields `None`, a flag yields
  `Some` even for the default name (`config_bridge.rs:286-295`).
- **R-c** `--lamp-follow-ms`: the file's default (60) yields `None`, a flag yields `Some`
  (`config_bridge.rs:299-302`).
- **R-d** `--theme` without `--follow-system` forces `follow_system = false`, whatever the file
  says; otherwise `follow_system` is the flag or the file (`config_bridge.rs:260-264`).
- **R-e** `--lamp-set` / `--lamp-half-angle` entries come after the file's numeric lamp values
  in `Options::lamp_set` (`config_bridge.rs:304-305`).
- **R-f** `--bench-cat FILE` sets `on_exit = Close` in the parse output (`cli.rs:927`), but the
  merge keeps that only when `--hold` or `--close` was also given; with `--bench-cat` alone the
  file's `general.on_exit` applies (`config_bridge.rs:218-220`). With `--bench-cat --hold` the
  result is `Close`.
- **R-g** A flag wins over the named profile and over `[profiles.default]`, for every window,
  also after a live reload (`options_for` is called with the stored command line,
  `config_bridge.rs:583-594`).
- **R-h** The drag preview of the Settings window is part of `ConfigState::effective()`
  (`config_bridge.rs:589`), below the profile and below the flags.

### 1.5 Counts at BASE (sourced: step 3 record R3-REC-1, `target/r3-b-artifacts/`)

`79c1776` differs from `f0b1222` (step 3 commit B) only in `docs/PERF.md` and
`docs/specs/refactor-step3.md` (verified: `git diff --stat f0b1222 79c1776`), so the numbers of
`f0b1222` are the numbers of BASE.

| What | Value at BASE |
|---|---|
| listings (`target/r2-list.sh`) | `default tests=1818 ignored=50`, `e2e tests=777 ignored=57`, `soak tests=677 ignored=3` |
| `just ci fast` | `stage test-unit PASS ... passed=1133 failed=0 ignored=4 runner=nextest` |
| `just ci full` | 29 stages; `stage test PASS ... passed=1773 failed=0 ignored=50`; `wanderer-hook-guard passed=14`; `e2e-wake passed=2`; `e2e-hotkey SKIP`; `bench-stroke-gpu SKIP`; every other stage `PASS` (`e2e-sound PASS`) |
| session-server tests (`SS`, section 12) | 5 `test result` lines: `23 passed`, `40 passed; 0 failed; 1 ignored`, `0 passed`, `23 passed`, `29 passed; 0 failed; 1 ignored; 0 measured; 118 filtered out` |
| `arch_rules` | 21 tests |
| cores | 10 (`sysctl -n hw.logicalcpu`) |
| `git status --short` | ` M .gitignore`, `?? docs/specs/refactor-handoff.md`, `?? docs/specs/refactor-step1-progress.md`, and this spec once it is written |

### 1.6 The load rule, quoted (D-R0-26a, `docs/specs/refactor-step0.md` 2.1)

The Mac is always loaded. No step waits for a quiet machine. Every run records `load1` and the
core count; an A/B comparison runs both sides in one session, interleaved, and is judged on
medians; absolute-number gates (the five bench stages) are recorded as NOT VERIFIED and never
block; every long run is wrapped in `caffeinate -dimsu`; no bench run is started in the evening
for the night or left running with the screen locked.

---

## 2. Goal

After step 4:

1. `inkterm-config` owns the command line as a layer of the settings table: one table
   (`inkterm_config::cli::FLAGS`) says which flag sets which key and how its value is read; the
   value ranges and the enum names come from the key's row of `schema::FIELDS`.
2. `Config::resolve_layered` resolves defaults, file, `[profiles.default]`, the named profile and
   then the command line, in this order.
3. The app's `effective_options` and `given_keys` are deleted. `derive_options` copies the
   resolved configuration into `Options` without asking which flag was given, except for the
   four rules R-a..R-d of 1.4 (five fields, six `pins` calls), which ask the layer
   (`CliLayer::pins`).
4. Nothing a user can observe changes: every configuration key, every flag, every default, every
   error message and the precedence defaults < file < profile < command line are as at BASE,
   proven by tests written on BASE in Part A and unchanged in Part B. **The single stated
   exception (D-R4-40):** a `--cursor-blink-timeout` value above `u32::MAX` (4294967295) seconds
   is stored as `u32::MAX` (R-7, D-R4-7).

## 3. Scope and non-goals

In scope: exactly the three goals above and their tests and docs.

Out of scope (each is listed in section 21 when the architecture pages imply it):

- Unifying the schema structs, `FIELDS` and `rows::ROWS` into one `macro_rules!` table (the
  coordinator default D4 of the architecture page). `FIELDS` stays as it is. This moves to a
  later step 4b (owner, D-R4-39).
- Removing `Options` as the consumer view, or generating `impl Default for Options` from the
  schema. `Options` keeps its 87 fields minus `scheme` plus `layer` (D-R4-10, D-R4-11). This
  moves to a later step 4b (owner, D-R4-39).
- A `diff` of two resolved configurations, a generation counter, fewer re-applies on reload.
- Moving the Settings window's drag preview above the profile and the flags (a "runtime layer").
- Making `--lamp-set`, `--lamp-half-angle`, `--lamp-soft`, `--lamp-hard`, `--look-preset` or any
  other flag of 1.3's last paragraph a layer entry; adding, renaming or removing any flag or key.
- Changing `win/mod.rs:817-818` or `instance.rs:291` (they keep reading `Options::given`).
- Fixing R-f (the `--bench-cat` rule) or any other behaviour found while reading; it is kept
  byte for byte and listed in section 21.
- Any edit of `docs/specs/settings-window.md` (it names `Options::given`, which still exists).

---

## 4. Part A: the precedence tests and the golden matrix (no behaviour change)

Part A runs on BASE and changes no production code. It pins down, through the real path (a real
file, the real parser, `ConfigState::load`), what the options are for the defaults, for a file,
for the flags, and for both. Part B must leave every expectation and the golden file unchanged.

### 4.1 `crates/inkterm-app/src/config_bridge/precedence_tests.rs` (new, exact text at commit A)

```rust
//! Precedence of the options (refactor step 4, `docs/specs/refactor-step4.md` section 4):
//! built-in defaults, then the configuration file, then the command line.
//!
//! Every case starts the configuration the way the app does: a real file in a temporary folder,
//! the real argument parser and [`ConfigState::load`]. [`fingerprint`] names every field of
//! [`Options`]; a new field does not compile until it is shown or skipped here.

use super::*;
use crate::cli::{Parsed, parse_with_env};
use inkterm_config::schema::{FIELDS, Field, Kind, Val};

/// What every key of the settings table and every case of [`CASES`] does to the options, as
/// recorded before the command line became a layer of the table.
const GOLDEN: &str = include_str!("precedence.golden");

/// The 26 flags that set a configuration key.
const FLAGS: [&str; 26] = [
    "--font",
    "--font-size",
    "--font-weight",
    "--font-embolden",
    "--cols",
    "--rows",
    "--hold",
    "--close",
    "--desk-margin",
    "--theme",
    "--scheme",
    "--follow-system",
    "--plain",
    "--vignette",
    "--ink-style",
    "--colors",
    "--cursor-skin",
    "--lamp",
    "--lamp-model",
    "--lamp-gates",
    "--lamp-floor",
    "--lamp-follow-ms",
    "--copy-on-select",
    "--bell-audio",
    "--cursor-blink",
    "--cursor-blink-timeout",
];

/// One precedence case: the flags, a file that sets the same key to another value, the field of
/// the fingerprint the key drives, and that field with neither, with the file alone, with the
/// flags alone and with both.
struct Case {
    args: &'static [&'static str],
    file: &'static str,
    field: &'static str,
    neither: &'static str,
    file_only: &'static str,
    flags_only: &'static str,
    both: &'static str,
}

const fn case(
    args: &'static [&'static str],
    file: &'static str,
    field: &'static str,
    neither: &'static str,
    file_only: &'static str,
    flags_only: &'static str,
    both: &'static str,
) -> Case {
    Case {
        args,
        file,
        field,
        neither,
        file_only,
        flags_only,
        both,
    }
}

const CASES: &[Case] = &[
    case(&["--font", "Menlo"], "[font]\nfamily = \"Monaco\"\n", "font", "None", "Some(\"Monaco\")", "Some(\"Menlo\")", "Some(\"Menlo\")"),
    case(&["--font", "Courier Prime"], "[font]\nfamily = \"Monaco\"\n", "font", "None", "Some(\"Monaco\")", "Some(\"Courier Prime\")", "Some(\"Courier Prime\")"),
    case(&["--font-size", "12"], "[font]\nsize = 18\n", "font_size", "15.0", "18.0", "12.0", "12.0"),
    case(&["--font-weight", "bold"], "[font]\nweight = \"regular\"\n", "font_weight", "Medium", "Regular", "Bold", "Bold"),
    case(&["--font-embolden", "0.5"], "[font]\nembolden = 0.25\n", "font_embolden", "0.0", "0.25", "0.5", "0.5"),
    case(&["--cols", "120"], "[window]\ncolumns = 90\n", "cols", "100", "90", "120", "120"),
    case(&["--rows", "40"], "[window]\nrows = 20\n", "rows", "30", "20", "40", "40"),
    case(&["--hold"], "[general]\non_exit = \"close\"\n", "on_exit", "Auto", "Close", "Hold", "Hold"),
    case(&["--close"], "[general]\non_exit = \"hold\"\n", "on_exit", "Auto", "Hold", "Close", "Close"),
    case(&["--hold", "--close"], "[general]\non_exit = \"hold\"\n", "on_exit", "Auto", "Hold", "Close", "Close"),
    case(&["--desk-margin", "8"], "[window]\ndesk_margin = 20\n", "desk_margin", "0.0", "20.0", "8.0", "8.0"),
    case(&["--theme", "lamp"], "[appearance]\ntheme = \"daylight\"\n", "theme", "Lamp", "Daylight", "Lamp", "Lamp"),
    case(&["--scheme", "paper"], "[appearance]\nscheme = \"night\"\n", "tuning.scheme", "Paper", "Night", "Paper", "Paper"),
    case(&["--scheme", "night"], "[appearance]\nscheme = \"paper\"\n", "tuning.scheme", "Paper", "Paper", "Night", "Night"),
    case(&["--follow-system"], "[appearance]\nfollow_system = false\n", "follow_system", "false", "false", "true", "true"),
    case(&["--theme", "daylight"], "[appearance]\nfollow_system = true\n", "follow_system", "false", "true", "false", "false"),
    case(&["--theme", "daylight", "--follow-system"], "[appearance]\nfollow_system = false\n", "follow_system", "false", "false", "true", "true"),
    case(&["--plain"], "[appearance]\nplain = false\n", "plain", "false", "false", "true", "true"),
    case(&["--vignette", "0.25"], "[appearance]\nvignette = 0.75\n", "vignette", "None", "Some(0.75)", "Some(0.25)", "Some(0.25)"),
    case(&["--ink-style", "worn"], "[ink]\nstyle = \"clean\"\n", "ink_style", "Fresh", "Clean", "Worn", "Worn"),
    case(&["--colors", "ink"], "[colors]\nmode = \"exact\"\n", "colors", "Ink", "Exact", "Ink", "Ink"),
    case(&["--cursor-skin", "guide"], "[cursor]\nskin = \"classic\"\n", "cursor_skin", "Guide", "Classic", "Guide", "Guide"),
    case(&["--lamp", "off"], "[lamp]\nenabled = true\n", "lamp", "None", "Some(true)", "Some(false)", "Some(false)"),
    case(&["--lamp-model", "bottom"], "[lamp]\nmodel = \"fan\"\n", "lamp_model", "None", "Some(Fan)", "Some(Bottom)", "Some(Bottom)"),
    case(&["--lamp-gates", "off"], "[lamp.bottom]\ngates = \"strict\"\n", "lamp_gates", "None", "Some(Strict)", "Some(Mock)", "Some(Mock)"),
    case(&["--lamp-floor", "0.5"], "[lamp.bottom]\nfloor = 0.25\n", "lamp_floor", "None", "Some(0.25)", "Some(0.5)", "Some(0.5)"),
    case(&["--lamp-follow-ms", "60"], "[lamp]\nfollow_ms = 120\n", "follow_ms", "None", "Some(120.0)", "Some(60.0)", "Some(60.0)"),
    case(&["--copy-on-select", "on"], "[selection]\ncopy_on_select = false\n", "copy_on_select", "true", "false", "true", "true"),
    case(&["--bell-audio", "on"], "[bell]\naudio = false\n", "bell_audio", "true", "false", "true", "true"),
    case(&["--cursor-blink", "on"], "[cursor]\nblink = false\n", "cursor_blink", "true", "false", "true", "true"),
    case(&["--cursor-blink-timeout", "30"], "[cursor]\nblink_timeout_s = 90\n", "cursor_blink_timeout", "None", "Some(90s)", "Some(30s)", "Some(30s)"),
    case(&["--cursor-blink-timeout", "0"], "[cursor]\nblink_timeout_s = 90\n", "cursor_blink_timeout", "None", "Some(90s)", "None", "None"),
    case(&["--cursor-blink-timeout", "100000"], "[cursor]\nblink_timeout_s = 90\n", "cursor_blink_timeout", "None", "Some(90s)", "Some(100000s)", "Some(100000s)"),
    case(&["--bench-cat", "/x"], "[general]\non_exit = \"hold\"\n", "on_exit", "Auto", "Hold", "Auto", "Hold"),
    case(&["--bench-cat", "/x", "--hold"], "[general]\non_exit = \"hold\"\n", "on_exit", "Auto", "Hold", "Close", "Close"),
    case(&["--bench-cat", "/x", "--close"], "[general]\non_exit = \"hold\"\n", "on_exit", "Auto", "Hold", "Close", "Close"),
];

fn text<T: std::fmt::Debug>(v: &T) -> String {
    format!("{v:?}")
}

/// The shown fields of an [`Options`] as `(name, Debug text)`, in the order given. The pattern
/// has no `..`: it names every field, so the list cannot fall behind the struct.
macro_rules! fingerprint_of {
    ($o:expr; show: $($f:ident),+ $(,)?; skip: $($s:ident),+ $(,)?) => {{
        let Options { $($f,)+ $($s: _,)+ } = $o;
        vec![$((stringify!($f), text($f)),)+]
    }};
}

/// Every field of `o` that a setting can drive. Skipped: `config` (the path of the temporary
/// file) and `scheme` (the parser's own record of `--scheme`; its effect is `tuning.scheme`).
fn fingerprint(o: &Options) -> Vec<(&'static str, String)> {
    let mut out = fingerprint_of!(o;
        show: command, profile, working_directory, given, cwd, env, keybindings, scrollback,
            osc52_read, osc52_write, osc52_max_bytes, blink_half_period, tuning, carry,
            option_as_meta, color_policy, paste_confirm, confirm_close_running, restore,
            new_tab_home, font, font_size, font_files, font_weight, font_embolden, cols, rows,
            on_exit, bench_cat, shot, exit_after, render_occluded, bench_hidden, preset, theme,
            plain, ink_style, colors, cursor_skin, select, copy_on_select, bell_audio,
            bell_strength, sound_enabled, sound_pack, sound_volume, sound_mute_on_secure,
            effects, prompt_marks, notify_after_s, shell_inject, editor_defaults, images,
            cursor_blink, cursor_blink_timeout, lamp, follow_ms, lamp_soft, lamp_model,
            lamp_gates, lamp_floor, desk_margin, lamp_candidate, lamp_set, no_flicker, vignette,
            emissive_y, follow_system, reduce_motion, increase_contrast, focus, padding_pt,
            tab_bar, quick_bar, line_height, letter_spacing, ligatures, scroll_multiplier,
            alt_screen_arrows, link_schemes, detect_urls, word_separators, bell_visual,
            cursor_colour, selection_colour;
        skip: config, scheme);
    out.push(("tuning.scheme", text(&o.tuning.scheme)));
    out
}

/// The state and the first window's options of a start with `args` over a configuration file
/// that holds `file`. The folder is removed on return; nothing reads the file again.
fn start(file: &str, args: &[&str]) -> (ConfigState, Options) {
    let dir = tempfile::Builder::new()
        .prefix("ik-prec-")
        .tempdir()
        .unwrap();
    let path = dir.path().join("inkterm.toml");
    std::fs::write(&path, file).unwrap();
    let mut all = vec!["--config".to_owned(), path.to_str().unwrap().to_owned()];
    all.extend(args.iter().map(|s| (*s).to_owned()));
    let cli = match parse_with_env(all, None) {
        Ok(Parsed::Run(o)) => *o,
        other => panic!("{args:?}: {other:?}"),
    };
    let (state, o) = ConfigState::load(&cli).unwrap();
    assert!(!state.banner_is_error(), "{file:?}: the file was rejected");
    (state, o)
}

fn load(file: &str, args: &[&str]) -> Vec<(&'static str, String)> {
    fingerprint(&start(file, args).1)
}

fn value(print: &[(&'static str, String)], field: &str) -> String {
    print
        .iter()
        .find(|(name, _)| *name == field)
        .map_or_else(|| panic!("no field {field}"), |(_, v)| v.clone())
}

/// A value of `f`'s kind that differs from `cur` and that the loader accepts.
fn alt(f: &Field, cur: &Val) -> Val {
    match f.kind {
        Kind::Bool => Val::Bool(*cur != Val::Bool(true)),
        Kind::Int { min, max } => Val::Int(if *cur == Val::Int(min) {
            max.min(min + 7)
        } else {
            min
        }),
        Kind::Float { min, max } => Val::Float(if *cur == Val::Float(min) { max } else { min }),
        Kind::Str => Val::Str(format!("{}-audit", f.key)),
        Kind::Enum(names) => {
            let cur_name = match cur {
                Val::Str(s) => s.as_str(),
                _ => "",
            };
            Val::Str(
                names
                    .iter()
                    .find(|n| **n != cur_name)
                    .expect("an enum has two names")
                    .to_string(),
            )
        }
        Kind::Color => Val::Str(if *cur == Val::Str("#123456".into()) {
            "#654321".into()
        } else {
            "#123456".into()
        }),
        Kind::StrList => Val::List(vec!["audit".to_owned()]),
        Kind::Chord => Val::Str("cmd+shift+f12".to_owned()),
        Kind::Palette => Val::List(
            (0..16_u32)
                .map(|i| format!("#{i:02x}{i:02x}{i:02x}"))
                .collect(),
        ),
    }
}

/// The lines of `print` that differ from `base`, or `(no change)`.
fn changed(base: &[(&'static str, String)], print: &[(&'static str, String)]) -> String {
    let lines: Vec<String> = base
        .iter()
        .zip(print)
        .filter(|((_, was), (_, now))| was != now)
        .map(|((name, _), (_, now))| format!("{name}={now}\n"))
        .collect();
    if lines.is_empty() {
        "(no change)\n".to_owned()
    } else {
        lines.concat()
    }
}

/// The defaults in full; then, per key of the settings table, what a file that sets only that
/// key changes; then, per case, what the flags change alone and over the case's file.
fn matrix() -> String {
    let base = load("", &[]);
    let mut out = vec!["[defaults]\n".to_owned()];
    out.extend(base.iter().map(|(name, v)| format!("{name}={v}\n")));
    let defaults = Config::default();
    for f in FIELDS {
        let val = alt(f, &(f.get)(&defaults));
        let file = inkterm_config::edit::set_key("", f.section, f.key, &val).unwrap();
        let shown = inkterm_config::edit::value_text(&val).unwrap();
        out.push(format!("[file {} = {shown}]\n", f.path()));
        out.push(changed(&base, &load(&file, &[])));
    }
    for case in CASES {
        let flags = case.args.join(" ");
        out.push(format!("[flags {flags}]\n"));
        out.push(changed(&base, &load("", case.args)));
        out.push(format!(
            "[file+flags {flags} | {}]\n",
            case.file.trim_end().replace('\n', " ")
        ));
        out.push(changed(&base, &load(case.file, case.args)));
    }
    out.concat()
}

#[test]
fn the_matrix_matches_the_golden() {
    let report = matrix();
    assert!(
        report == GOLDEN,
        "\n-----BEGIN PRECEDENCE MATRIX-----\n{report}-----END PRECEDENCE MATRIX-----\n"
    );
}

#[test]
fn every_flag_wins_over_the_file_and_the_file_over_the_defaults() {
    let neither = load("", &[]);
    for case in CASES {
        let at = |print: &[(&'static str, String)]| value(print, case.field);
        assert_eq!(at(&neither), case.neither, "{:?}: neither", case.args);
        assert_eq!(
            at(&load(case.file, &[])),
            case.file_only,
            "{:?}: the file alone",
            case.args
        );
        assert_eq!(
            at(&load("", case.args)),
            case.flags_only,
            "{:?}: the flags alone",
            case.args
        );
        assert_eq!(
            at(&load(case.file, case.args)),
            case.both,
            "{:?}: the flags over the file",
            case.args
        );
    }
    let covered: std::collections::BTreeSet<&str> = CASES
        .iter()
        .flat_map(|c| c.args.iter().copied())
        .collect();
    for flag in FLAGS {
        assert!(covered.contains(flag), "{flag}: no precedence case");
    }
}

#[test]
fn a_later_window_keeps_the_command_line_over_its_profile() {
    let file = "[font]\nsize = 18\n[profiles.big.font]\nsize = 22\n";
    let size = |o: &Options| o.font_size.to_bits();
    let (state, first) = start(file, &[]);
    assert_eq!(size(&first), 18.0_f32.to_bits(), "the file");
    assert_eq!(
        size(&state.options_for(Some("big"), false).unwrap()),
        22.0_f32.to_bits(),
        "the profile over the file"
    );
    let (_, first) = start(file, &["--profile", "big"]);
    assert_eq!(size(&first), 22.0_f32.to_bits(), "--profile");
    let (state, first) = start(file, &["--profile", "big", "--font-size", "12"]);
    assert_eq!(size(&first), 12.0_f32.to_bits(), "the flag over the profile");
    for profile in ["big", "default"] {
        assert_eq!(
            size(&state.options_for(Some(profile), false).unwrap()),
            12.0_f32.to_bits(),
            "{profile}: a later window keeps the flag"
        );
    }
    assert_eq!(
        size(&state.hotkey_panel_options("big").unwrap()),
        12.0_f32.to_bits(),
        "the hotkey panel keeps the flag"
    );
}
```

The `CASES` rows are typed one per line as above; `cargo fmt --all` then wraps them (D-R4-32).
The 36 cases cover each of the 26 flags at least once (D-R4-19); the second case is R-a (`--font`
naming the default family `Courier Prime`, `schema.rs:710`, D-R4-44). The expected texts are the
`Debug` forms of the field values at BASE (unverified until AC-3; a mismatch on BASE is a stop,
never an edit of the expectation by the developer).

### 4.2 `crates/inkterm-app/src/config_bridge.rs` (2 lines)

Anchor (found once):

```rust
#[cfg(test)]
mod audit_a_tests;
```

becomes

```rust
#[cfg(test)]
mod audit_a_tests;
#[cfg(test)]
mod precedence_tests;
```

### 4.3 `crates/inkterm-app/src/config_bridge/precedence.golden` (new; captured, never typed)

The golden file is the output of `matrix()` on BASE. It is produced by exactly these commands,
after 4.1 and 4.2 and `cargo fmt --all` (D-R4-17); the comment after `#` is the expected output:

```bash
printf 'PENDING\n' > crates/inkterm-app/src/config_bridge/precedence.golden
cargo test --locked --offline -p inkterm-app --lib -- --exact config_bridge::precedence_tests::the_matrix_matches_the_golden --nocapture --test-threads=1 > target/r4-golden-capture.txt 2>&1; echo "rc=$?"   # rc=101
grep -c '^-----BEGIN PRECEDENCE MATRIX-----$' target/r4-golden-capture.txt   # 1
grep -c '^-----END PRECEDENCE MATRIX-----$' target/r4-golden-capture.txt     # 1
awk '/^-----END PRECEDENCE MATRIX-----$/{exit} f{print} /^-----BEGIN PRECEDENCE MATRIX-----$/{f=1}' target/r4-golden-capture.txt > crates/inkterm-app/src/config_bridge/precedence.golden
sed -n 1p crates/inkterm-app/src/config_bridge/precedence.golden              # [defaults]
grep -c '^\[' crates/inkterm-app/src/config_bridge/precedence.golden          # 193
grep -c '^\[file [a-z0-9_.]* = ' crates/inkterm-app/src/config_bridge/precedence.golden   # 120
grep -c '^\[flags ' crates/inkterm-app/src/config_bridge/precedence.golden    # 36
grep -c '^\[file+flags ' crates/inkterm-app/src/config_bridge/precedence.golden   # 36
sed -n '2,87p' crates/inkterm-app/src/config_bridge/precedence.golden | grep -c '^[a-z0-9_.]*='   # 86
grep -c 'PENDING\|/var/folders\|/tmp/\|/Users/' crates/inkterm-app/src/config_bridge/precedence.golden   # 0
cargo test --locked --offline -p inkterm-app --lib -- --exact config_bridge::precedence_tests::the_matrix_matches_the_golden --test-threads=1 > target/r4-golden-check.txt 2>&1; echo "rc=$?"   # rc=0
cp crates/inkterm-app/src/config_bridge/precedence.golden target/r4-golden-a.txt
```

Counts: 1 `[defaults]` header + 120 `[file ...]` headers (one per row of `FIELDS`, 1.1) + 36
`[flags ...]` + 36 `[file+flags ...]` = 193; the defaults block has 85 shown fields plus
`tuning.scheme` = 86 lines. The one path a case may show is `/x` of `--bench-cat /x`
(`command=Some(["/bin/cat", "/x"])`, `bench_cat=Some("/x")`): it is not matched by the last
`grep`. Any other output of any line: stop and report `target/r4-golden-capture.txt`; the
developer never edits the golden by hand and never edits a test to make it match.

The golden is not formatted by `rustfmt` and is not read by any build other than the test build
(`include_str!` in a `#[cfg(test)]` module).

### 4.4 `docs/MAP.md` (1 line)

Anchor (found once): the line that starts with
`- crates/inkterm-app/src/config_bridge.rs (957) - config file -> app/render options;`.
Directly after that line, insert:

```markdown
- crates/inkterm-app/src/config_bridge/precedence_tests.rs - precedence of the options through the real path (defaults < file < profile < command line): `CASES`, `fingerprint` (names every `Options` field), the golden matrix `precedence.golden` (captured, never typed; `docs/specs/refactor-step4.md` 4.3)
```

---

## 5. Part B: the command line as a layer

Part B runs on the tree at commit A. Order of the edits: 5.1, 5.2, 5.3, 5.4, 5.5, 5.6, 5.7, then
`cargo fmt --all`.

### 5.1 `crates/inkterm-config/src/cli.rs` (new, exact text)

```rust
//! The command line as a layer of the settings table (refactor step 4).
//!
//! [`FLAGS`] names, for every command-line flag that sets a configuration key, the key and how
//! the flag's value is read; the value's range and names come from the key's row of
//! [`schema::FIELDS`]. A [`CliLayer`] holds the values the user gave, in the order given.
//! [`Config::resolve_layered`] applies them over the resolved profile, so the precedence is:
//! defaults, the file, `[profiles.default]`, the named profile, the command line.
//!
//! Flags that set no configuration key (measurement, look candidates) stay in the app's parser.

use std::collections::BTreeSet;

use crate::profile::{Resolved, UnknownProfile};
use crate::schema::{self, Config, Kind, Val};

/// How a flag reads its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Take {
    /// The next argument, as text.
    Text,
    /// The next argument, a number inside the key's range.
    Float,
    /// The next argument, a whole number from 0 to 65535 inside the key's range.
    Int,
    /// The next argument, whole seconds. Any `u64` is accepted and no range applies; a value
    /// above `u32::MAX` is stored as `u32::MAX`.
    Seconds,
    /// The next argument, one of the key's names or an alias of the flag.
    Name,
    /// The next argument, `on` or `off`.
    OnOff,
    /// No argument: the key becomes `true`.
    True,
    /// No argument: the key becomes this name.
    Fixed(&'static str),
}

/// One command-line flag that sets a configuration key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    /// The flag as typed (`"--font-size"`).
    pub name: &'static str,
    /// Table of the key (`"lamp.bottom"` for the nested table).
    pub section: &'static str,
    /// Key.
    pub key: &'static str,
    /// How the value is read.
    pub take: Take,
    /// What the flag needs, for the message `--font needs a family`.
    pub need: &'static str,
    /// Extra names a [`Take::Name`] flag accepts, as `(typed, stored)`.
    pub aliases: &'static [(&'static str, &'static str)],
}

const fn entry(
    name: &'static str,
    section: &'static str,
    key: &'static str,
    take: Take,
) -> Flag {
    Flag {
        name,
        section,
        key,
        take,
        need: "a value",
        aliases: &[],
    }
}

/// Every flag that sets a configuration key (26 rows), in the order in which the app listed
/// them before the table moved here.
pub static FLAGS: &[Flag] = &[
    Flag {
        name: "--font",
        section: "font",
        key: "family",
        take: Take::Text,
        need: "a family",
        aliases: &[],
    },
    entry("--font-size", "font", "size", Take::Float),
    entry("--font-weight", "font", "weight", Take::Name),
    entry("--font-embolden", "font", "embolden", Take::Float),
    entry("--cols", "window", "columns", Take::Int),
    entry("--rows", "window", "rows", Take::Int),
    entry("--hold", "general", "on_exit", Take::Fixed("hold")),
    entry("--close", "general", "on_exit", Take::Fixed("close")),
    entry("--desk-margin", "window", "desk_margin", Take::Float),
    entry("--theme", "appearance", "theme", Take::Name),
    entry("--scheme", "appearance", "scheme", Take::Name),
    entry("--follow-system", "appearance", "follow_system", Take::True),
    entry("--plain", "appearance", "plain", Take::True),
    entry("--vignette", "appearance", "vignette", Take::Float),
    entry("--ink-style", "ink", "style", Take::Name),
    entry("--colors", "colors", "mode", Take::Name),
    entry("--cursor-skin", "cursor", "skin", Take::Name),
    entry("--lamp", "lamp", "enabled", Take::OnOff),
    entry("--lamp-model", "lamp", "model", Take::Name),
    Flag {
        name: "--lamp-gates",
        section: "lamp.bottom",
        key: "gates",
        take: Take::Name,
        need: "a value",
        aliases: &[("off", "mock")],
    },
    entry("--lamp-floor", "lamp.bottom", "floor", Take::Float),
    entry("--lamp-follow-ms", "lamp", "follow_ms", Take::Float),
    entry("--copy-on-select", "selection", "copy_on_select", Take::OnOff),
    entry("--bell-audio", "bell", "audio", Take::OnOff),
    entry("--cursor-blink", "cursor", "blink", Take::OnOff),
    entry("--cursor-blink-timeout", "cursor", "blink_timeout_s", Take::Seconds),
];

/// The flag named `name` (`"--font-size"`).
#[must_use]
pub fn flag(name: &str) -> Option<&'static Flag> {
    FLAGS.iter().find(|f| f.name == name)
}

/// One value given on the command line.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The flag as typed.
    pub flag: &'static str,
    /// Table of the key.
    pub section: &'static str,
    /// Key.
    pub key: &'static str,
    /// The value, already checked against the key's kind and range.
    pub value: Val,
}

/// The command-line layer: the values of the flags of [`FLAGS`] that were given, in the order
/// given. A later entry of the same key wins.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CliLayer {
    entries: Vec<Entry>,
}

impl CliLayer {
    /// Reads the value of `flag` from `args` (the arguments after the flag) and records it.
    ///
    /// # Errors
    /// The message the command line prints: a missing value, a value that is not a number, a
    /// number outside the key's range, or a name the key does not have.
    pub fn take(
        &mut self,
        flag: &'static Flag,
        args: &mut impl Iterator<Item = String>,
    ) -> Result<(), String> {
        let name = flag.name;
        let kind = schema::field(flag.section, flag.key).map(|f| f.kind);
        let mut next = || {
            args.next()
                .ok_or_else(|| format!("{name} needs {}", flag.need))
        };
        let value = match flag.take {
            Take::Text => Val::Str(next()?),
            Take::Float => {
                let v = next()?;
                let x: f32 = v
                    .parse()
                    .map_err(|_| format!("{name}: not a valid number: {v:?}"))?;
                if let Some(Kind::Float { min, max }) = kind
                    && !(min..=max).contains(&x)
                {
                    return Err(format!("{name} must be between {min} and {max}"));
                }
                Val::Float(x)
            }
            Take::Int => {
                let v = next()?;
                let n: u16 = v
                    .parse()
                    .map_err(|_| format!("{name}: not a valid number: {v:?}"))?;
                let n = i64::from(n);
                if let Some(Kind::Int { min, max }) = kind
                    && !(min..=max).contains(&n)
                {
                    return Err(format!("{name} must be between {min} and {max}"));
                }
                Val::Int(n)
            }
            Take::Seconds => {
                let v = next()?;
                let secs: u64 = v
                    .parse()
                    .map_err(|_| format!("{name}: not a valid number: {v:?}"))?;
                Val::Int(i64::from(u32::try_from(secs).unwrap_or(u32::MAX)))
            }
            Take::Name => {
                let v = next()?;
                let stored = flag
                    .aliases
                    .iter()
                    .find(|(typed, _)| *typed == v)
                    .map_or(v.as_str(), |(_, stored)| *stored);
                match kind {
                    Some(Kind::Enum(names)) if names.contains(&stored) => {
                        Val::Str(stored.to_owned())
                    }
                    _ => return Err(format!("{name}: unknown value {v:?}")),
                }
            }
            Take::OnOff => {
                let v = next()?;
                match v.as_str() {
                    "on" => Val::Bool(true),
                    "off" => Val::Bool(false),
                    _ => return Err(format!("{name}: unknown value {v:?}")),
                }
            }
            Take::True => Val::Bool(true),
            Take::Fixed(stored) => Val::Str(stored.to_owned()),
        };
        self.entries.push(Entry {
            flag: name,
            section: flag.section,
            key: flag.key,
            value,
        });
        Ok(())
    }

    /// The values given, in the order given.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Whether a flag gave the key `path` (`"font.size"`, `"lamp.bottom.floor"`).
    #[must_use]
    pub fn pins(&self, path: &str) -> bool {
        self.entries.iter().any(|e| {
            path.strip_prefix(e.section)
                .and_then(|rest| rest.strip_prefix('.'))
                == Some(e.key)
        })
    }

    /// The paths of the keys the flags gave (`"font.size"`).
    #[must_use]
    pub fn keys(&self) -> BTreeSet<String> {
        self.entries
            .iter()
            .map(|e| format!("{}.{}", e.section, e.key))
            .collect()
    }

    /// Writes the values over `config`, in the order given.
    pub fn apply(&self, config: &mut Config) {
        for e in &self.entries {
            if let Some(f) = schema::field(e.section, e.key) {
                (f.set)(config, e.value.clone());
            }
        }
    }
}

impl Config {
    /// [`Config::resolve`], then the command line over the resolved profile.
    ///
    /// # Errors
    /// As [`Config::resolve`].
    pub fn resolve_layered(
        &self,
        name: Option<&str>,
        cli: &CliLayer,
    ) -> Result<Resolved, UnknownProfile> {
        let mut r = self.resolve(name)?;
        cli.apply(&mut r.config);
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(args: &[&str]) -> Result<CliLayer, String> {
        let mut l = CliLayer::default();
        let mut it = args.iter().map(|s| (*s).to_owned());
        while let Some(arg) = it.next() {
            let f = flag(&arg).unwrap_or_else(|| panic!("{arg}: not a flag of the table"));
            l.take(f, &mut it)?;
        }
        Ok(l)
    }

    #[test]
    fn every_flag_names_a_field_of_a_fitting_kind() {
        let mut seen = BTreeSet::new();
        for f in FLAGS {
            assert!(seen.insert(f.name), "duplicate {}", f.name);
            let field = schema::field(f.section, f.key)
                .unwrap_or_else(|| panic!("{}: no such key", f.name));
            let fits = match (f.take, field.kind) {
                (Take::Text, Kind::Str)
                | (Take::Float, Kind::Float { .. })
                | (Take::Int | Take::Seconds, Kind::Int { .. })
                | (Take::Name, Kind::Enum(_))
                | (Take::OnOff | Take::True, Kind::Bool) => true,
                (Take::Fixed(stored), Kind::Enum(names)) => names.contains(&stored),
                _ => false,
            };
            assert!(fits, "{}: {:?} does not fit {:?}", f.name, f.take, field.kind);
            for (typed, stored) in f.aliases {
                let Kind::Enum(names) = field.kind else {
                    panic!("{}: an alias needs an enum key", f.name);
                };
                assert!(names.contains(stored), "{}: alias target {stored}", f.name);
                assert!(!names.contains(typed), "{}: alias {typed} is a name", f.name);
            }
            if let (Take::Int, Kind::Int { min, max }) = (f.take, field.kind) {
                assert!(
                    min >= 0 && max <= i64::from(u16::MAX),
                    "{}: the range does not fit a u16",
                    f.name
                );
            }
        }
    }

    #[test]
    fn flags_pin_the_keys_of_the_old_table() {
        // The table `given_keys` of the app before step 4, in its order.
        const OLD: [(&str, &str); 26] = [
            ("--font", "font.family"),
            ("--font-size", "font.size"),
            ("--font-weight", "font.weight"),
            ("--font-embolden", "font.embolden"),
            ("--cols", "window.columns"),
            ("--rows", "window.rows"),
            ("--hold", "general.on_exit"),
            ("--close", "general.on_exit"),
            ("--desk-margin", "window.desk_margin"),
            ("--theme", "appearance.theme"),
            ("--scheme", "appearance.scheme"),
            ("--follow-system", "appearance.follow_system"),
            ("--plain", "appearance.plain"),
            ("--vignette", "appearance.vignette"),
            ("--ink-style", "ink.style"),
            ("--colors", "colors.mode"),
            ("--cursor-skin", "cursor.skin"),
            ("--lamp", "lamp.enabled"),
            ("--lamp-model", "lamp.model"),
            ("--lamp-gates", "lamp.bottom.gates"),
            ("--lamp-floor", "lamp.bottom.floor"),
            ("--lamp-follow-ms", "lamp.follow_ms"),
            ("--copy-on-select", "selection.copy_on_select"),
            ("--bell-audio", "bell.audio"),
            ("--cursor-blink", "cursor.blink"),
            ("--cursor-blink-timeout", "cursor.blink_timeout_s"),
        ];
        let now: Vec<(String, String)> = FLAGS
            .iter()
            .map(|f| (f.name.to_owned(), format!("{}.{}", f.section, f.key)))
            .collect();
        let old: Vec<(String, String)> = OLD
            .iter()
            .map(|(f, k)| ((*f).to_owned(), (*k).to_owned()))
            .collect();
        assert_eq!(now, old);
    }

    #[test]
    fn values_are_taken_and_applied_in_order() {
        let l = layer(&[
            "--font",
            "Menlo",
            "--font-size",
            "12",
            "--cols",
            "120",
            "--hold",
            "--close",
            "--theme",
            "daylight",
            "--lamp-gates",
            "off",
            "--lamp",
            "off",
            "--plain",
            "--vignette",
            "0.25",
            "--cursor-blink-timeout",
            "30",
        ])
        .unwrap();
        assert_eq!(l.entries().len(), 11);
        let mut c = Config::default();
        l.apply(&mut c);
        assert_eq!(c.font.family, "Menlo");
        assert_eq!(c.font.size.to_bits(), 12.0_f32.to_bits());
        assert_eq!(c.window.columns, 120);
        assert_eq!(c.general.on_exit, schema::OnExit::Close, "the later flag wins");
        assert_eq!(c.appearance.theme, schema::Theme::Daylight);
        assert_eq!(
            c.lamp.bottom.gates,
            schema::BottomGates::Mock,
            "off is an alias of mock"
        );
        assert_eq!(c.lamp.enabled, Some(false));
        assert!(c.appearance.plain);
        assert_eq!(
            c.appearance.vignette.map(f32::to_bits),
            Some(0.25_f32.to_bits())
        );
        assert_eq!(c.cursor.blink_timeout_s, 30);
    }

    #[test]
    fn error_messages_are_the_old_ones() {
        let cases: [(&[&str], &str); 20] = [
            (&["--font"], "--font needs a family"),
            (&["--font-size"], "--font-size needs a value"),
            (&["--font-size", "big"], "--font-size: not a valid number: \"big\""),
            (&["--font-size", "3"], "--font-size must be between 4 and 96"),
            (&["--font-size", "nan"], "--font-size must be between 4 and 96"),
            (&["--font-weight", "heavy"], "--font-weight: unknown value \"heavy\""),
            (&["--font-embolden", "2"], "--font-embolden must be between 0 and 1"),
            (&["--cols", "1"], "--cols must be between 2 and 1000"),
            (&["--cols", "70000"], "--cols: not a valid number: \"70000\""),
            (&["--rows", "501"], "--rows must be between 1 and 500"),
            (&["--desk-margin", "41"], "--desk-margin must be between 0 and 40"),
            (&["--theme"], "--theme needs a value"),
            (&["--theme", "dark"], "--theme: unknown value \"dark\""),
            (&["--vignette", "1.5"], "--vignette must be between 0 and 1"),
            (&["--lamp", "maybe"], "--lamp: unknown value \"maybe\""),
            (&["--lamp-gates", "none"], "--lamp-gates: unknown value \"none\""),
            (&["--lamp-floor", "-0.1"], "--lamp-floor must be between 0 and 1"),
            (&["--lamp-follow-ms", "401"], "--lamp-follow-ms must be between 0 and 400"),
            (&["--cursor-blink", "yes"], "--cursor-blink: unknown value \"yes\""),
            (
                &["--cursor-blink-timeout", "-1"],
                "--cursor-blink-timeout: not a valid number: \"-1\"",
            ),
        ];
        for (args, message) in cases {
            assert_eq!(layer(args), Err(message.to_owned()), "{args:?}");
        }
    }

    #[test]
    fn seconds_saturate_at_u32_max() {
        let value = |text: &str| {
            layer(&["--cursor-blink-timeout", text]).unwrap().entries()[0]
                .value
                .clone()
        };
        assert_eq!(value("0"), Val::Int(0));
        assert_eq!(value("100000"), Val::Int(100_000), "above the key's range: kept");
        assert_eq!(value("4294967295"), Val::Int(i64::from(u32::MAX)));
        assert_eq!(value("4294967296"), Val::Int(i64::from(u32::MAX)));
    }

    #[test]
    fn resolve_layered_puts_flags_over_the_profile() {
        let file = crate::parse("[font]\nsize = 18\n[profiles.big.font]\nsize = 22\n", None)
            .expect("a valid file")
            .config;
        let none = CliLayer::default();
        let given = layer(&["--font-size", "12"]).unwrap();
        let size = |name: Option<&str>, l: &CliLayer| -> u32 {
            file.resolve_layered(name, l)
                .unwrap()
                .config
                .font
                .size
                .to_bits()
        };
        assert_eq!(size(None, &none), 18.0_f32.to_bits(), "the file");
        assert_eq!(size(Some("big"), &none), 22.0_f32.to_bits(), "the profile");
        assert_eq!(size(None, &given), 12.0_f32.to_bits(), "the flag over the file");
        assert_eq!(
            size(Some("big"), &given),
            12.0_f32.to_bits(),
            "the flag over the profile"
        );
        assert!(file.resolve_layered(Some("missing"), &given).is_err());
        let defaults = Config::default().resolve_layered(None, &none).unwrap();
        assert_eq!(defaults.config.font.size.to_bits(), 15.0_f32.to_bits());
    }

    #[test]
    fn pins_and_keys() {
        let l = layer(&["--lamp-floor", "0.5", "--lamp", "on", "--hold"]).unwrap();
        for path in ["lamp.bottom.floor", "lamp.enabled", "general.on_exit"] {
            assert!(l.pins(path), "{path}");
        }
        for path in ["lamp.bottom.gates", "lamp.bottom", "lamp", "font.size", ""] {
            assert!(!l.pins(path), "{path}");
        }
        let keys: Vec<String> = l.keys().into_iter().collect();
        assert_eq!(keys, ["general.on_exit", "lamp.bottom.floor", "lamp.enabled"]);
    }

    #[test]
    fn an_empty_layer_changes_nothing() {
        let l = CliLayer::default();
        assert!(l.entries().is_empty());
        assert!(l.keys().is_empty());
        assert!(!l.pins("font.size"));
        let mut c = Config::default();
        l.apply(&mut c);
        assert_eq!(c, Config::default());
        let plain = Config::default().resolve(None).unwrap();
        let layered = Config::default().resolve_layered(None, &l).unwrap();
        assert_eq!(layered.config, plain.config);
        assert_eq!(layered.profile, plain.profile);
    }
}
```

The eight tests are the unit tests of the layer (7.1). `FLAGS` has 26 rows; no row is added,
removed or reordered by the developer.

### 5.2 `crates/inkterm-config/src/lib.rs` (3 edits)

1. Anchor (once) `//! - [`Config::resolve`]: profiles (FR-CFG-2).` : directly after it insert the
   line
   `//! - [`cli`]: the command line as the last layer of the settings table ([`Config::resolve_layered`]).`
2. Anchor (once) `pub mod diag;` : directly before it insert the line `pub mod cli;`.
3. Anchor (once) `pub use diag::{Diagnostic, Severity};` : directly before it insert the line
   `pub use cli::CliLayer;`.

No other line of the crate changes; `Cargo.toml` of the crate is not touched (no new dependency).

### 5.3 `crates/inkterm-app/src/cli.rs`

**B1 (module doc).** Anchor (once), the first three lines of the file:

```rust
//! Command line (SPEC FR-CFG-5, plus measurement and look flags). Flags given on the command
//! line override the configuration file: [`Options::given`] records them, and
//! [`crate::config_bridge`] fills every other field from the configuration.
```

become

```rust
//! Command line (SPEC FR-CFG-5, plus measurement and look flags). A flag that sets a
//! configuration key is read by the flag table of `inkterm-config`
//! ([`inkterm_config::cli::FLAGS`]) into [`Options::layer`], the command-line layer of the
//! settings table; [`crate::config_bridge`] fills the options from the resolved configuration.
```

**B2 (`SchemeArg`).** Delete the whole block from the line
`/// `--scheme paper|night` (D298): the colour scheme of the lamp theme. The app maps it to`
through the closing `}` of `impl SchemeArg { ... }` (19 lines, `cli.rs:47-65` at BASE), and the
one empty line that follows it.

**B3 (`Options::given`, `Options::layer`).** Anchor (once):

```rust
    /// Flags given on the command line, as typed (`--font-size`): they win over the
    /// configuration file.
    pub given: BTreeSet<String>,
```

becomes

```rust
    /// Every `--flag` given on the command line, as typed (`--font-size`).
    pub given: BTreeSet<String>,
    /// The flags that set a configuration key, as the command-line layer of the settings
    /// table: they win over the configuration file and over every profile.
    pub layer: inkterm_config::cli::CliLayer,
```

**B4 (`Options::scheme`).** Delete these two lines (anchor, once):

```rust
    /// `--scheme paper|night` (`None` = not given: the file's `appearance.scheme` applies).
    pub scheme: Option<SchemeArg>,
```

**B5 (`impl Default for Options`).** Directly after the line (once)
`            given: BTreeSet::new(),` insert
`            layer: inkterm_config::cli::CliLayer::default(),`. Delete the line (once)
`            scheme: None,`. No other line of the `Default` changes (D-R4-11).

**B6 (`look_flag`).** The whole item, from the doc line
`/// Look flags (temporary until the M4 config). Returns `false` for an unknown flag.` through
the closing `}` of `fn look_flag` (`cli.rs:569-705` at BASE; including the `#[allow(...)]`
attribute), is replaced by exactly:

```rust
/// Look flags that set no configuration key (candidates, accessibility overrides). Returns
/// `false` for an unknown flag.
fn look_flag(
    o: &mut Options,
    arg: &str,
    it: &mut impl Iterator<Item = String>,
) -> Result<bool, String> {
    match arg {
        "--look-preset" => o.preset = choice(arg, it.next(), Preset::parse)?,
        "--lamp-soft" => o.lamp_soft = Some(true),
        "--lamp-hard" => o.lamp_soft = Some(false),
        "--lamp-candidate" => {
            o.lamp_candidate = choice(arg, it.next(), LampCandidate::parse)?;
        }
        "--lamp-half-angle" => {
            let deg: f32 = number(arg, it.next())?;
            if !(20.0..=90.0).contains(&deg) {
                return Err("--lamp-half-angle must be between 20 and 90".to_owned());
            }
            o.lamp_set.push(("bottom.half_angle".to_owned(), deg));
        }
        "--lamp-set" => {
            let v = it.next().ok_or("--lamp-set needs NAME=VALUE")?;
            let (name, value) = v
                .split_once('=')
                .ok_or_else(|| format!("--lamp-set: expected NAME=VALUE, got {v:?}"))?;
            let value: f32 = value
                .parse()
                .map_err(|_| format!("--lamp-set {name}: not a valid number: {value:?}"))?;
            let mut probe = inkterm_render::model::look::LampParams::default();
            probe
                .set(name, value)
                .map_err(|e| format!("--lamp-set: {e}"))?;
            if let Some((lo, hi)) = inkterm_render::model::look::LampParams::range(name)
                && !(lo..=hi).contains(&value)
            {
                return Err(format!("--lamp-set {name} must be between {lo} and {hi}"));
            }
            o.lamp_set.push((name.to_owned(), value));
        }
        "--no-flicker" => o.no_flicker = true,
        "--emissive-y" => {
            let y: f32 = number(arg, it.next())?;
            if !(0.30..=0.95).contains(&y) {
                return Err("--emissive-y must be between 0.30 and 0.95".to_owned());
            }
            o.emissive_y = Some(y);
        }
        "--reduce-motion" => o.reduce_motion = true,
        "--increase-contrast" => o.increase_contrast = true,
        "--focus" => {
            o.focus = Some(choice(arg, it.next(), |s| match s {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            })?);
        }
        _ => return Ok(false),
    }
    Ok(true)
}
```

The eleven arms that stay are copied unchanged from BASE; the seventeen arms of the eighteen table flags
(`--theme`, `--scheme`, `--plain`, `--ink-style`, `--colors`, `--cursor-skin`,
`--copy-on-select | --bell-audio`, `--cursor-blink`, `--cursor-blink-timeout`, `--lamp-model`,
`--lamp-floor`, `--lamp-gates`, `--desk-margin`, `--lamp`, `--lamp-follow-ms`, `--vignette`,
`--follow-system`) and the `#[allow(clippy::too_many_lines, ...)]` attribute are gone (D-R4-16).

**B7 (`parse_with_env`).** Four edits inside the function:

1. Delete these eight arms of the `match arg.as_str()` (each found once), with their bodies:
   `"--font" => o.font = Some(it.next().ok_or("--font needs a family")?),`; the arm
   `"--font-size" => { ... }` (7 lines); `"--font-weight" => o.font_weight = choice(&arg, it.next(), FontWeight::parse)?,`;
   the arm `"--font-embolden" => { ... }` (7 lines); the arm `"--cols" => { ... }` (7 lines); the
   arm `"--rows" => { ... }` (7 lines); `"--hold" => o.on_exit = OnExit::Hold,`;
   `"--close" => o.on_exit = OnExit::Close,`. The arms `"--select"` and `"--font-file"` between
   them stay.
2. Anchor (once):
   ```rust
               other => {
                   if !look_flag(&mut o, other, &mut it)? {
                       return Err(format!("unknown argument {other:?}\n\n{USAGE}"));
                   }
               }
   ```
   becomes
   ```rust
               other => {
                   if let Some(flag) = inkterm_config::cli::flag(other) {
                       o.layer.take(flag, &mut it)?;
                   } else if !look_flag(&mut o, other, &mut it)? {
                       return Err(format!("unknown argument {other:?}\n\n{USAGE}"));
                   }
               }
   ```
3. Directly before the line (once) `    if o.bench_hidden {` insert:
   ```rust
       // The command line alone: the flags of the settings table over the built-in defaults.
       let defaults = inkterm_config::Config::default()
           .resolve_layered(None, &o.layer)
           .map_err(|e| e.to_string())?;
       let mut o = crate::config_bridge::derive_options(&o, &defaults, true);
   ```
4. Anchor (once) `        o.on_exit = OnExit::Close;` (the last statement of the
   `if let Some(file) = &o.bench_cat {` block): directly after it insert
   ```rust
           // A flag that pinned `general.on_exit` stays pinned, now to `close`; without such a
           // flag the configuration file's `general.on_exit` applies to the window (R-f).
           if o.layer.pins("general.on_exit")
               && let Some(close) = inkterm_config::cli::flag("--close")
           {
               o.layer.take(close, &mut std::iter::empty::<String>())?;
           }
   ```

The `#[allow(clippy::too_many_lines, reason = "one match over every flag")]` of
`parse_with_env`, the `USAGE` text and every other arm stay as they are. The `use` lines of the
file stay as they are (every imported name is still used: the look types are field types of
`Options`).

**B8 (tests of `cli.rs`).**

1. The test `scheme_flag_is_parsed_and_unset_by_default` (found once), from its `#[test]` line
   through its closing `}`, is replaced by:
   ```rust
       #[test]
       fn scheme_flag_is_parsed_and_unset_by_default() {
           let unset = run(&[]);
           assert_eq!(unset.tuning.scheme, Scheme::Paper, "absent: the default scheme");
           assert!(
               !unset.layer.pins("appearance.scheme"),
               "absent: the file decides"
           );
           let paper = run(&["--scheme", "paper"]);
           assert_eq!(paper.tuning.scheme, Scheme::Paper);
           assert!(paper.layer.pins("appearance.scheme"));
           assert_eq!(run(&["--scheme", "night"]).tuning.scheme, Scheme::Night);
           assert_eq!(
               run(&["--theme", "lamp", "--scheme", "night"]).tuning.scheme,
               Scheme::Night
           );
           assert!(parse(["--scheme".to_owned(), "dark".to_owned()]).is_err());
           assert!(parse(["--scheme".to_owned()]).is_err());
       }
   ```
2. Directly after the closing `}` of that test, insert these two tests, preceded by one empty
   line:
   ```rust
       #[test]
       fn every_layer_flag_is_in_the_usage_text() {
           for f in inkterm_config::cli::FLAGS {
               assert!(USAGE.contains(f.name), "{}", f.name);
           }
       }

       #[test]
       fn the_built_in_defaults_are_the_schema_defaults() {
           // `Options::default()` is written by hand; the parser derives its output from
           // `Config::default()`. The two must not drift apart.
           assert_eq!(run(&[]), Options::default());
       }
   ```

No other test of `cli.rs` changes. A test of `cli.rs` that fails after these edits is a stop
(19.3), not a test to adapt.

### 5.4 `crates/inkterm-app/src/config_bridge.rs`

**C1 (module doc).** Anchor (once):

```rust
//! [`ConfigState`] loads the file (`--config`, else the default location), resolves the profile
//! (`--profile`, else `general.default_profile`) and turns the result into [`Options`] with
//! [`effective_options`]: every setting comes from the file unless the same flag was given on
//! the command line (`Options::given`), so command-line flags keep winning after a live reload.
```

becomes

```rust
//! [`ConfigState`] loads the file (`--config`, else the default location), resolves the profile
//! (`--profile`, else `general.default_profile`) with the command line as the last layer
//! (`Config::resolve_layered`, `Options::layer`) and turns the result into [`Options`] with
//! [`derive_options`], so command-line flags keep winning after a live reload.
```

**C2 (`effective_options` -> `derive_options`).** The whole item, from the doc line
`/// The options of a window: `cli` (the command line) with every setting it did not give taken`
through the closing `}` of `fn effective_options` (`config_bridge.rs:170-366` at BASE), is
replaced by exactly:

```rust
/// The options of a window: `base` (the command line as parsed) with every setting of the
/// settings table taken from `r`, the resolved profile with the command line already applied
/// as its last layer ([`Config::resolve_layered`]). `inherit_command` keeps the command line's
/// `-e` command (the first window); a window opened later starts the profile's command (or the
/// login shell).
#[allow(
    clippy::too_many_lines,
    reason = "one assignment per setting of the file"
)]
pub(crate) fn derive_options(base: &Options, r: &Resolved, inherit_command: bool) -> Options {
    let c = &r.config;
    // Whether a command-line flag gave this key (the few rules that need to know).
    let pins = |path: &str| base.layer.pins(path);
    let mut o = base.clone();
    o.command = if inherit_command {
        base.command.clone().or_else(|| r.command.clone())
    } else {
        r.command.clone()
    };
    o.cwd = base
        .working_directory
        .as_ref()
        .map(|d| std::path::absolute(d).unwrap_or_else(|_| d.clone()))
        .or_else(|| r.cwd.as_deref().map(expand_tilde));
    o.env = r.env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    o.keybindings.clone_from(&c.keybindings);

    // Font (SPEC 3.7). The default family is left to the bundled chain unless `--font` names it.
    o.font = (pins("font.family") || c.font.family != schema::Font::default().family)
        .then(|| c.font.family.clone());
    o.font_size = c.font.size.clamp(4.0, 96.0);
    if let Some(w) = FontWeight::parse(c.font.weight.name()) {
        o.font_weight = w;
    }
    o.font_embolden = c.font.embolden.clamp(0.0, 1.0);

    // Window and process.
    o.cols = c.window.columns.clamp(2, 1000);
    o.rows = c.window.rows.clamp(1, 500);
    o.on_exit = on_exit(c.general.on_exit);
    o.desk_margin = c.window.desk_margin.clamp(0.0, 40.0);
    o.padding_pt = c.window.padding.clamp(0.0, 100.0);
    o.tab_bar = match c.window.tab_bar {
        schema::TabBar::Auto => TabBarMode::Auto,
        schema::TabBar::Always => TabBarMode::Always,
        schema::TabBar::Never => TabBarMode::Never,
    };
    o.quick_bar = c.window.quick_bar;
    o.line_height = c.font.line_height.clamp(0.8, 3.0);
    o.letter_spacing = c.font.letter_spacing.clamp(-2.0, 10.0);
    o.ligatures = c.font.ligatures;
    o.scroll_multiplier = c.scroll.multiplier.clamp(1, 100) as f32;
    o.alt_screen_arrows = c.scroll.alt_screen_arrows;
    o.link_schemes.clone_from(&c.links.schemes);
    o.detect_urls = c.links.detect_urls;
    o.word_separators.clone_from(&c.selection.word_separators);
    o.cursor_colour = c.colors.cursor.map(|colour| colour.0);
    o.bell_visual = c.bell.visual;
    o.selection_colour = c.colors.selection.map(|colour| colour.0);
    o.confirm_close_running = c.general.confirm_close_running;
    o.restore = c.window.restore;
    o.new_tab_home = c.window.new_tab_cwd == schema::NewTabCwd::Home;
    o.scrollback = usize::try_from(c.scrollback.lines)
        .unwrap_or(usize::MAX)
        .min(1_000_000);
    o.osc52_read = c.clipboard.osc52_read;
    o.osc52_write = c.clipboard.osc52_write;
    o.osc52_max_bytes = usize::try_from(c.clipboard.osc52_max_bytes).unwrap_or(usize::MAX);

    // Look (SPEC 3.3 to 3.10).
    if let Some(t) = ThemeKind::parse(c.appearance.theme.name()) {
        o.theme = t;
    }
    // `--theme` without `--follow-system` pins the theme: the system appearance no longer
    // picks it.
    o.follow_system = if pins("appearance.theme") && !pins("appearance.follow_system") {
        false
    } else {
        c.appearance.follow_system
    };
    o.plain = c.appearance.plain;
    o.vignette = c.appearance.vignette;
    if let Some(s) = InkStyle::parse(c.ink.style.name()) {
        o.ink_style = s;
    }
    if let Some(m) = ColorMode::parse(c.colors.mode.name()) {
        o.colors = m;
    }
    o.cursor_skin = cursor_skin(c.cursor.skin);
    o.lamp = c.lamp.enabled;
    // Option is the only modifier SPEC 7 allows besides `none` (no command-line flag exists).
    o.carry = c.lamp.carry && c.lamp.carry_modifier != schema::CarryModifier::None;
    // The file's defaults leave the preset's model and gates alone; a flag names them.
    o.lamp_model = (pins("lamp.model") || c.lamp.model != schema::LampModel::default())
        .then(|| LampModel::parse(c.lamp.model.name()))
        .flatten();
    o.lamp_gates = (pins("lamp.bottom.gates")
        || c.lamp.bottom.gates != schema::BottomGates::default())
    .then(|| BottomGates::parse(c.lamp.bottom.gates.name()))
    .flatten();
    o.lamp_floor = c.lamp.bottom.floor;
    o.follow_ms = (pins("lamp.follow_ms")
        || differs(c.lamp.follow_ms, schema::Lamp::default().follow_ms))
    .then_some(c.lamp.follow_ms.clamp(0.0, 400.0));
    // The file's lamp values first, so `--lamp-set` and `--lamp-half-angle` override them.
    o.lamp_set = lamp_overrides(&c.lamp);
    o.lamp_set.extend(base.lamp_set.iter().cloned());
    o.tuning = tuning(c);
    o.option_as_meta = match c.input.option_as_meta {
        schema::OptionAsMeta::None => inkterm_input::OptionAsMeta::None,
        schema::OptionAsMeta::Left => inkterm_input::OptionAsMeta::Left,
        schema::OptionAsMeta::Right => inkterm_input::OptionAsMeta::Right,
        schema::OptionAsMeta::Both => inkterm_input::OptionAsMeta::Both,
    };
    o.color_policy = ColorPolicy {
        bold_is_bright: c.font.bold_is_bright,
        palette: c.colors.palette.map(|p| p.map(|colour| colour.0)),
        foreground: c.colors.foreground.map(|colour| colour.0),
    };
    o.paste_confirm = Confirm {
        multiline: c.paste.confirm_multiline,
        control_chars: c.paste.confirm_control_chars,
    };

    // Behaviour.
    o.copy_on_select = c.selection.copy_on_select;
    o.bell_audio = c.bell.audio;
    o.bell_strength = match c.bell.strength {
        schema::BellStrength::Soft => inkterm_audio::BellStrength::Soft,
        schema::BellStrength::Medium => inkterm_audio::BellStrength::Medium,
        schema::BellStrength::Strong => inkterm_audio::BellStrength::Strong,
    };
    o.sound_enabled = c.sound.enabled;
    o.sound_pack = match c.sound.pack {
        schema::SoundPack::Mechanical => inkterm_audio::Pack::Mechanical,
        schema::SoundPack::Typewriter => inkterm_audio::Pack::Typewriter,
    };
    o.sound_volume = c.sound.volume.clamp(0.0, 1.0);
    o.sound_mute_on_secure = c.sound.mute_on_secure_input;
    o.effects = effects_of(&c.effects);
    o.prompt_marks = c.shell_integration.prompt_marks;
    o.notify_after_s = c.shell_integration.notify_after_s;
    o.shell_inject = c.shell_integration.inject;
    o.editor_defaults = c.shell_integration.editor_defaults;
    o.images = image_config(&c.images);
    o.cursor_blink = c.cursor.blink;
    o.cursor_blink_timeout = (c.cursor.blink_timeout_s > 0)
        .then(|| Duration::from_secs(u64::from(c.cursor.blink_timeout_s)));
    o.blink_half_period = Duration::from_millis(u64::from(c.cursor.blink_interval_ms.max(1)));
    o
}
```

Compared with BASE: every `if !given(&[...])` guard is gone; the `given` closure is replaced by
`pins`; `cli` is renamed `base`; the `--scheme` block after `o.tuning = tuning(c);` is gone
(`tuning` reads `appearance.scheme`, which the layer already wrote); `o.plain`, `o.vignette` and
the `else` branch of `o.follow_system` no longer read the command-line struct. Every line that
had no guard at BASE is unchanged. `base.lamp_set` holds only the `--lamp-set` /
`--lamp-half-angle` entries: the parser derives its output from the built-in defaults, whose
`lamp_overrides` is empty.

**C3 (`ConfigState::options_for`).** Two anchors:

- the doc line (once) `    /// profile). See [`effective_options`] for `inherit_command`.`
  becomes `    /// profile). See [`derive_options`] for `inherit_command`.`
- (once)
  ```rust
          let resolved = config
              .resolve(wanted)
              .map_err(|e| format!("{e}; defined: {}", config.profile_names().join(", ")))?;
          Ok(effective_options(&self.cli, &resolved, inherit_command))
  ```
  becomes
  ```rust
          let resolved = config
              .resolve_layered(wanted, &self.cli.layer)
              .map_err(|e| format!("{e}; defined: {}", config.profile_names().join(", ")))?;
          Ok(derive_options(&self.cli, &resolved, inherit_command))
  ```

**C4 (`command_line_keys`, `given_keys`).** Anchor (once):

```rust
    pub(crate) fn command_line_keys(&self) -> std::collections::BTreeSet<String> {
        given_keys(&self.cli)
    }
```

becomes

```rust
    pub(crate) fn command_line_keys(&self) -> std::collections::BTreeSet<String> {
        self.cli.layer.keys()
    }
```

Delete the whole item `given_keys`: from the doc line
`/// The config keys that command-line flags in `cli.given` pin (the flags `effective_options``
through the closing `}` of `pub(crate) fn given_keys` (`config_bridge.rs:840-876` at BASE), and
the one empty line that follows it.

**C5 (one test of `mod tests`).** In `scheme_flag_overrides_the_file_and_is_a_command_line_key`:

- (once) `        assert!(given_keys(&o).contains("appearance.scheme"));` becomes
  `        assert!(o.layer.pins("appearance.scheme"));`
- (once) `        assert!(!given_keys(&f).contains("appearance.scheme"));` becomes
  `        assert!(!f.layer.pins("appearance.scheme"));`

No other test of `config_bridge.rs` changes. The `use` lines of the file stay as they are.

### 5.5 `crates/inkterm-app/src/config_bridge/audit_a_tests.rs` (4 replacements)

The text `effective_options(` is found exactly 4 times (lines 71, 72, 124, 125 at BASE); each
becomes `derive_options(`. Nothing else changes (the calls keep `.resolve(None)`: the audit runs
without flags).

### 5.6 `crates/inkterm-app/src/config_bridge/precedence_tests.rs` (Part B edits)

1. (once) `        skip: config, scheme);` becomes `        skip: config, layer);`.
2. The doc of `fingerprint` (once):
   ```rust
   /// Every field of `o` that a setting can drive. Skipped: `config` (the path of the temporary
   /// file) and `scheme` (the parser's own record of `--scheme`; its effect is `tuning.scheme`).
   ```
   becomes
   ```rust
   /// Every field of `o` that a setting can drive. Skipped: `config` (the path of the temporary
   /// file) and `layer` (the flags as given; their effect is in the other fields).
   ```
3. At the end of the file, append:
   ```rust

   #[test]
   fn the_flag_table_lists_the_same_flags() {
       let table: Vec<&str> = inkterm_config::cli::FLAGS.iter().map(|f| f.name).collect();
       assert_eq!(table, FLAGS);
   }

   #[test]
   fn deriving_the_parse_output_again_changes_nothing() {
       // `--bench-cat` alone is left out: the parser reports `on_exit = Close` for the bench run
       // itself while the window takes the file's `general.on_exit` (R-f of the spec).
       for case in CASES.iter().filter(|c| !c.args.contains(&"--bench-cat")) {
           let cli = match parse_with_env(case.args.iter().map(|s| (*s).to_owned()), None) {
               Ok(Parsed::Run(o)) => *o,
               other => panic!("{:?}: {other:?}", case.args),
           };
           let defaults = Config::default()
               .resolve_layered(None, &cli.layer)
               .unwrap();
           assert_eq!(
               derive_options(&cli, &defaults, true),
               cli,
               "{:?}",
               case.args
           );
       }
   }
   ```

`CASES`, `FLAGS`, every expectation, `matrix()` and the three tests of Part A are not edited.
`crates/inkterm-app/src/config_bridge/precedence.golden` is **not** edited, regenerated or
re-captured in Part B: it must be byte-identical to commit A (AC-7).

### 5.7 Living docs

**`ARCHITECTURE.md`.** Anchor (once), in the `### inkterm-config` section:

```markdown
Configuration: the typed tables in `schema`, `parse` with located warnings and errors,
profiles, the default file, `rows` (the settings rows), `store`, `keys` (chords and actions),
and live reload (`ConfigWatcher`, `LiveConfig`) that keeps the last good config. Invariant: no
```

becomes

```markdown
Configuration: the typed tables in `schema`, `parse` with located warnings and errors,
profiles, `cli` (the command line as the last layer of the settings table: `FLAGS`, `CliLayer`,
`Config::resolve_layered`; precedence defaults, file, profile, command line), the default file,
`rows` (the settings rows), `store`, `keys` (chords and actions), and live reload
(`ConfigWatcher`, `LiveConfig`) that keeps the last good config. Invariant: no
```

**`docs/MAP.md`.** Five edits; each anchor is a substring found once (verified 2026-12-07):

1. `` `Options` (incl. `Options.images`, set from the config file only) `` becomes
   `` flags that set a config key go to `Options.layer` (`inkterm_config::cli`); `Options` (incl. `Options.images`, set from the config file only) ``.
2. `` config file -> app/render options; `apply_look` `` becomes
   `` resolved config (file, profile, command-line layer) -> app/render options; `derive_options`, `apply_look` ``.
3. `cli.rs (flag overrides).` becomes
   `cli.rs (app-only flags); the command line as a layer of the settings table in inkterm-config/src/cli.rs.`
4. `` (`reload_sink`, `given_keys`) `` becomes `` (`reload_sink`, `command_line_keys`) ``.
5. Directly after the line that contains (once)
   `` profiles as override sets; `Profile`, `Resolved`, `resolve`, `profile_names` `` insert the
   line:
   ```markdown
   - crates/inkterm-config/src/cli.rs - the command line as the last layer of the settings table: `FLAGS` (flag -> key, how the value is read), `Take`, `Flag`, `CliLayer` (`take`, `pins`, `keys`, `apply`), `Config::resolve_layered`
   ```

The line counts in parentheses of `docs/MAP.md` are not updated by this step (D-R4-27). No other
doc is edited: `docs/specs/settings-window.md` names `Options::given`, which still exists and
still holds every flag as typed; `docs/audit/*` and the earlier specs are historical records.

---

## 6. Behaviour rules (normative)

- **R-1** Precedence of every setting: built-in default < configuration file <
  `[profiles.default]` < named profile < command-line flag. The Settings window's drag preview
  stays where it is at BASE: inside the configuration the profile is resolved from (R-h of 1.4).
- **R-2** The 26 flags of 1.3 keep their names, their value syntax, their accepted names and
  ranges, and their four error message forms, byte for byte (5.1 test
  `error_messages_are_the_old_ones`; AC-9 on the real binary, where the four value flags given
  without a value cover the missing-value form and the other cases the three other forms).
- **R-3** A flag given twice, or two flags of the same key (`--hold --close`): the later one wins.
- **R-4** Rules R-a..R-h of 1.4 hold unchanged. R-a..R-d are the only places where
  `derive_options` asks the layer which key a flag gave (`pins`).
- **R-5** `Options::given` still holds every argument that starts with `--`, table flag or not.
- **R-6** `ConfigState::command_line_keys` returns the same set as at BASE for every command
  line: the paths of the keys of the table flags that were given (5.1 test
  `flags_pin_the_keys_of_the_old_table`).
- **R-7** `--cursor-blink-timeout S`: any `u64` is accepted. `0` means no timeout. A value above
  the key's file range (86400) is kept as given. **The one intended difference from BASE
  (D-R4-7):** a value above 4294967295 seconds (136 years) is stored as 4294967295; no user can
  observe the difference.
- **R-8** The parse output (`cli::parse`) is the options the command line gives over the
  built-in defaults. Two fields of it differ from BASE and are read by nothing before
  `ConfigState::load` replaces them (1.2 last item; D-R4-14): `cwd` (now the absolute
  `--working-directory`, `None` at BASE) and `tuning.scheme` (now the `--scheme` value, the
  default at BASE). `Options::scheme` no longer exists.
- **R-9** No configuration key, default value, clamp, file syntax, Settings row or usage text
  changes.

---

## 7. Tests

### 7.1 Unit tests of the layer (Part B; `crates/inkterm-config/src/cli.rs`, `mod tests`)

Eight tests, exact text in 5.1: `every_flag_names_a_field_of_a_fitting_kind`,
`flags_pin_the_keys_of_the_old_table`, `values_are_taken_and_applied_in_order`,
`error_messages_are_the_old_ones`, `seconds_saturate_at_u32_max`,
`resolve_layered_puts_flags_over_the_profile`, `pins_and_keys`,
`an_empty_layer_changes_nothing`.

### 7.2 The real path (Part A adds, Part B must not change)

`crates/inkterm-app/src/config_bridge/precedence_tests.rs` (4.1): a real file in a `tempfile`
folder, the real `parse_with_env`, `ConfigState::load`, `options_for`, `hotkey_panel_options`.

| Test | Proves | Part |
|---|---|---|
| `the_matrix_matches_the_golden` | what each of the 120 keys does when the file sets it, and what each of the 36 flag cases does alone and over a file: identical to BASE, field by field over every `Options` field | A; unchanged in B |
| `every_flag_wins_over_the_file_and_the_file_over_the_defaults` | default < file < command line for each of the 26 flags, with literal expected values | A; unchanged in B |
| `a_later_window_keeps_the_command_line_over_its_profile` | file < profile < command line, for the first window, a later window and the hotkey panel | A; unchanged in B |
| `the_flag_table_lists_the_same_flags` | `inkterm_config::cli::FLAGS` is the list of 26 | B |
| `deriving_the_parse_output_again_changes_nothing` | the parse output is `derive_options` of the defaults plus the layer | B |

Two tests in `crates/inkterm-app/src/cli.rs` (5.3 B8, Part B): `every_layer_flag_is_in_the_usage_text`,
`the_built_in_defaults_are_the_schema_defaults`.

The binary-level check of the flag errors (the real executable, base against tree) is AC-9
(section 12, D-R4-21).

### 7.3 Existing tests that cover the path (unchanged unless named in 5.3 B8, 5.4 C5, 5.5)

`config_bridge::tests::*` (among them `the_default_file_leaves_the_options_at_their_defaults`,
`scheme_flag_overrides_the_file_and_is_a_command_line_key`,
`hotkey_profile_change_yields_the_new_profile_look`), `config_bridge::audit_a_tests::*` (every
consumed key reaches the options), `config_bridge::preview_tests::*`, `cli::tests::*`,
`instance::tests::*`, and the `full` stages `e2e-settings` and `e2e-audit` (the real app with a
configuration file).

### 7.4 Expected listing counts (D-R4-33)

`target/r2-list.sh` lists `default` over the whole workspace and `e2e` / `soak` over
`inkterm-app` only (1.5; `target/r2-list.sh` lines 36-38).

| Listing | BASE | Commit A | Commit B |
|---|---|---|---|
| default | 1818/50 | 1821/50 | 1833/50 |
| e2e | 777/57 | 780/57 | 784/57 |
| soak | 677/3 | 680/3 | 684/3 |
| `test-unit` passed (ci fast) | 1133 | 1136 | 1148 |
| `test` passed (ci full) | 1773 | not run | 1788 |

Part A adds 3 tests to the app library. Part B adds 4 tests to the app library (2 in
`precedence_tests`, 2 in `cli::tests`) and 8 to `inkterm-config`. No test is removed, renamed or
marked `#[ignore]` (`ignored` stays 50 / 57 / 3 and `test-unit ignored=4`).

---

## 8. Untouched paths and the session-server code (D-R4-26)

Step 4 does not need the session-server code: `inkterm-term`, `inkterm-mux` and
`inkterm-mux-proto` do not depend on `inkterm-config` and take no settings from it (1.1); the
settings reach a pane only through `Options` in the app. So those crates and
`docs/specs/session-server.md` are not edited at all, and the proof is mechanical:

1. **Empty diff** over every path of the "not touched" list of section 0. `U` is the list; the
   array form works in `bash` and in `zsh`:
   ```bash
   BASE=79c1776
   U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-input crates/inkterm-audio crates/inkterm-config/Cargo.toml crates/inkterm-config/src/diag.rs crates/inkterm-config/src/edit.rs crates/inkterm-config/src/keys.rs crates/inkterm-config/src/parse.rs crates/inkterm-config/src/path.rs crates/inkterm-config/src/profile.rs crates/inkterm-config/src/rows.rs crates/inkterm-config/src/schema.rs crates/inkterm-config/src/settings.rs crates/inkterm-config/src/store.rs crates/inkterm-config/src/template.rs crates/inkterm-config/src/watch.rs crates/inkterm-config/src/snapshots crates/inkterm-app/Cargo.toml crates/inkterm-app/tests crates/inkterm-app/src/app.rs crates/inkterm-app/src/instance.rs crates/inkterm-app/src/lib.rs crates/inkterm-app/src/win fuzz Cargo.toml Cargo.lock clippy.toml justfile scripts tests/tools docs/specs/session-server.md docs/specs/settings-window.md docs/specs/target-architecture.md docs/audit docs/PERF.md .github .config/nextest.toml)
   git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '                         # W-1: 0 (working tree against BASE)
   git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '     # W-2: 0 (no new file there)
   git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '         # H-1: 0 (committed; run after each commit)
   ```
   W-1 and W-2 run before each commit (AC-4, AC-7, before commit C or the amend, AC-12 before
   commit D); H-1 runs after each commit (13.1, 13.2, 13.3 when it runs, 13.4).
   `.gitignore` is in H-1 only: its ` M` at BASE (pre-existing, never staged) makes the
   working-tree form non-empty by design.
2. **Their tests still run and pass with the same counts as BASE** (the BASE lines are the
   `ss-tests.txt` of AC-0):
   ```bash
   cargo test -p inkterm-mux --locked --offline 2>&1 | grep '^test result'
   cargo test -p inkterm-mux-proto --locked --offline 2>&1 | grep '^test result'
   cargo test -p inkterm-term --lib --locked --offline -- tests::mirror tests::pty 2>&1 | grep '^test result'
   ```
3. **The full gate.** `just ci full`: `stage test` covers all of the above again;
   `stage bench-session-prov` stays `PASS`.
4. **`arch_rules`** (section 9).

## 9. `arch_rules` impact

None expected. No crate, target, dependency or feature changes; the new module is a module of
`inkterm-config`, which already has no window, GPU or AppKit dependency and gains none; the app
already depends on `inkterm-config`. Gate:
`cargo test -p inkterm-app --lib --locked --offline arch_rules:: 2>&1 | grep -E '^running|^test result'`
prints `running 21 tests` and a line that starts with `test result: ok. 21 passed; 0 failed; 0 ignored`
at commit A and at commit B. A rule that fails is a stop (the developer does not edit a rule).

---

## 10. (Removed)

The measurements part of draft 1 (the bench A/B regression guard, its scratch driver and
verdict, the `docs/PERF.md` section and their commit) was dropped by the owner on 2026-12-07
(D-R4-38). Step 4 measures nothing beyond the gates of section 12. The number of this section
is kept so that sections 11 to 21 keep the numbers cited throughout this spec.

---

## 11. Order of steps

Preconditions (any that fails: stop and report):

- **P-1** `git rev-parse --short HEAD` prints `79c1776` and `git log -1 --format=%s` prints
  `docs: step 3 part C, measurements`. That commit is **BASE**.
- **P-2** `git status --short` prints exactly these 4 lines:
  ```
   M .gitignore
  ?? docs/specs/refactor-handoff.md
  ?? docs/specs/refactor-step1-progress.md
  ?? docs/specs/refactor-step4.md
  ```
- **P-3** `git worktree list | wc -l | tr -d ' '` prints `1`; `cargo nextest --version | head -1`
  prints `cargo-nextest 0.9.152`; `test -x target/r2-list.sh && echo ok` prints `ok`;
  `test -f target/r3-b-artifacts/ci-full-last.txt && test -f target/r3-b-artifacts/loadavg-ci-full.txt && test -f target/r3-b-artifacts/ss-tests.txt && echo ok`
  prints `ok` (the sourced BASE reference of AC-0 item 4, D-R4-22).
- **P-4** every anchor of 4.2, 4.4, 5.2, 5.3 (B1..B8), 5.4 (C1..C5), 5.5 and 5.7 is found exactly
  as often as stated (once, unless the text says otherwise). The anchors that Part A creates
  (the two of 5.6 items 1 and 2) exist only after commit A and are counted in step 6, before the
  Part B edits.
- **P-5** `git config --get core.hooksPath; ls .git/hooks | grep -v '\.sample$'` prints nothing.
- **P-6** Commit approval is recorded (D-R4-37, closes O-1): the owner approved on 2026-12-07
  that the commits of step 4 are made locally, each by the coordinator right after the
  independent review of its staged diff says PASS, with no push and no trailer (as D-R3-61 did
  for step 3). The developer never commits: he runs only the staging block of 13.x, stops and
  hands off; the coordinator runs the commit block.

The coordinator line `go ci full` means the owner is at the Mac with the display awake for the
run. The developer starts the `just ci full` of AC-10 only after that line.

Execution order (D-R4-23; the owner's rule of D-R3-83: all code first, heavy gates once): Parts A
and B run only the fast gates before their commits: `just fmt-check`, the builds (`cargo check`
of AC-1 / AC-5, `just clippy`, the release build of AC-0 / AC-9), the listings (AC-2 / AC-6,
compile only), the named `cargo test` filters of AC-2, AC-3 and AC-8 (seconds each), `just ci fast`
(`fmt-check`, `clippy-fast`, `test-unit`) and `arch_rules` (21 tests). The `test` stage, every
`e2e-*` stage, `wanderer-hook-guard`, the bench stages and the session-server run of section 8
item 2 run only in step 9, once, on the final tree. BASE gets no
`just ci full` run of its own: its reference is the step 3 record of the same code (D-R4-22).

| # | Step | Done when |
|---|---|---|
| 1 | Live-app listing `before` (19.1) | file written |
| 2 | AC-0 (BASE capture) | as AC-0 |
| 2a | Live-app check `after-1` | `cmp` exits 0 |
| 3 | Part A edits 4.1, 4.2, 4.4, then `cargo fmt --all`, then the capture block of 4.3 | `just fmt-check` exits 0; every line of 4.3 prints its expected value; `git status --short` prints exactly the 8 lines of block S-A below |
| 4 | Gates of Part A: AC-1, AC-2, AC-3, AC-4 | as stated |
| 4a | Live-app check `after-2` | `cmp` exits 0 |
| 5 | Hand-off of Part A; the staging block of 13.1; stop. The coordinator has the staged diff reviewed and, after review PASS, runs the commit block of 13.1 (P-6) | commit A exists; `target/r4-commit-a.txt` holds its sha |
| 6 | The Part-A-created anchor counts (P-4); Part B edits 5.1..5.7, then `cargo fmt --all` | `just fmt-check` exits 0; `git status --short` prints exactly the 11 lines of block S-B below (12 when a D-R4 ruling was recorded in this spec after commit A: then ` M docs/specs/refactor-step4.md` is the last ` M` line, after ` M docs/MAP.md`) |
| 7 | Fast gates of Part B: AC-5, AC-6, AC-7, AC-8, AC-9 (no `just ci full`) | as stated |
| 7a | Live-app check `after-3` | `cmp` exits 0 |
| 8 | Hand-off of Part B; the staging block of 13.2; stop. After review PASS the coordinator runs the commit block of 13.2 | commit B exists |
| 9 | Final heavy block on the committed tree, each gate once: after the line `go ci full`, AC-10 (`caffeinate -dimsu just ci full`), then AC-11; then the final-block report to the coordinator (the outputs of AC-10 and AC-11 named there) | every gate as stated; any failure: H-STOP below |
| 9a | Live-app check `after-4` | `cmp` exits 0 |
| 10 | Only after step 9 passed: section 17 of this spec filled (D-R4-49); the staging block of 13.4; AC-12; hand-off of the record; stop. After review PASS the coordinator runs the commit block of 13.4 (D-R4-37) | commit D exists |

**H-STOP.** A heavy gate of step 9 that fails (a stop of AC-10 or AC-11; step 10 has not started,
so section 17 is still unfilled and no record file exists): the
developer stops, reports the failing output and the files named in that gate, and changes
nothing. The coordinator rules the fix: its exact edits, the counts it changes, and whether it
lands as **(a)** a fix-up amend of commit B or **(b)** a new **commit C** (13.3). The developer
then:

1. makes exactly the ruled edits, `cargo fmt --all`, and runs the fast gates of step 7 with the
   counts of the ruling;
2. runs the staging block of 13.3 with the paths the ruling names; stops; the coordinator has the
   staged diff reviewed and, after review PASS, runs the 13.3 commit block of the ruled form
   (a) or (b);
3. moves the artifacts of the failed try aside, with `n` = 1 for the first fix, 2 for the
   second, and so on (exactly):
   ```bash
   n=1; mkdir target/r4-final-try$n && for x in target/r4-b-artifacts/ci-full-last.txt target/r4-b-artifacts/loadavg-ci-full.txt target/r4-b-artifacts/e2e-sound-rerun.txt target/r4-b-artifacts/loadavg-e2e-sound-rerun.txt target/r4-b-artifacts/ss-tests.txt; do if [ -e "$x" ]; then mv "$x" target/r4-final-try$n/; fi; done; ls target/r4-final-try$n
   ```
4. runs step 9 again from its start (after a new `go ci full`); a second failure is H-STOP again.

Block S-A (`git status --short` after step 3):

```
 M .gitignore
 M crates/inkterm-app/src/config_bridge.rs
 M docs/MAP.md
?? crates/inkterm-app/src/config_bridge/precedence.golden
?? crates/inkterm-app/src/config_bridge/precedence_tests.rs
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
?? docs/specs/refactor-step4.md
```

Block S-B (`git status --short` after step 6):

```
 M .gitignore
 M ARCHITECTURE.md
 M crates/inkterm-app/src/cli.rs
 M crates/inkterm-app/src/config_bridge.rs
 M crates/inkterm-app/src/config_bridge/audit_a_tests.rs
 M crates/inkterm-app/src/config_bridge/precedence_tests.rs
 M crates/inkterm-config/src/lib.rs
 M docs/MAP.md
?? crates/inkterm-config/src/cli.rs
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
```

The red check of the golden test is part of 4.3: with the golden holding `PENDING` the test
exits 101, with the captured golden it exits 0. Nothing is committed between the steps of one
part. A live-app step is never skipped.

---

## 12. Acceptance criteria

Every cargo command that builds, checks, tests, lints or lists is written in full below and
carries `--locked --offline`; `cargo fmt --all` and `cargo nextest --version` take neither flag
and are written as shown. `BASE=79c1776`: every command that uses `$BASE` runs in the same shell
call as the assignment `BASE=79c1776`, and every command that uses `${U[@]}` in the same shell
call as the `U=(...)` line of section 8 item 1.

Shared shell definitions used below: every shell call that uses `X` or `SS` first runs that
definition line of this block in the same call.

```bash
X='^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) '      # the five absolute-number bench stages
SS() { cargo test -p inkterm-mux --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-mux-proto --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-term --lib --locked --offline -- tests::mirror tests::pty 2>&1 | grep '^test result'; }   # section 8 item 2
```

The scratch script `target/r4-cli.sh` (mode 755, created in AC-0 item 6, exact text; D-R4-21):

```bash
#!/usr/bin/env bash
# Flag errors of a built inkterm binary (docs/specs/refactor-step4.md AC-0, AC-9): scratch, never committed.
# usage: target/r4-cli.sh <binary> <outfile>
# Every case ends in the parser before the configuration, the instance lock or a window is
# touched: the four BARE cases are a value flag with no value (exit 2, "needs ..."); every other
# case is followed by two arguments no build knows (exit 2; a flag takes at most one value, so at
# least one of the two is read as a flag); --help and --version print and exit 0.
set -u
bin="${1:-}"; out="${2:-}"
if [ ! -x "$bin" ] || [ -z "$out" ] || [ -e "$out" ]; then echo "usage: target/r4-cli.sh <binary> <outfile> (outfile must not exist)"; exit 2; fi
case "$bin" in /Applications/*|*Inkterm.app*) echo "r4-cli: STOP never the installed app"; exit 3 ;; esac
home="$(cd "$(dirname "$0")" && pwd)/r4-cli-home"
mkdir -p "$home" || exit 2
n=0; bad=0
one() { # SUFFIX ARGS: one case, its output and its exit code
  n=$((n + 1))
  printf '### %s\n' "$2" >> "$out"
  # shellcheck disable=SC2086
  env -i HOME="$home" TMPDIR="$home/" PATH=/usr/bin:/bin "$bin" $2 $1 >> "$out" 2>&1 < /dev/null
  rc=$?
  printf 'rc=%s\n' "$rc" >> "$out"
  case "$rc" in 0|2) ;; *) bad=$((bad + 1)) ;; esac
}
while IFS= read -r line; do one "" "$line"; done <<'BARE'
--font
--font-size
--theme
--scheme
BARE
while IFS= read -r line; do one "--r4-no-such-flag --r4-no-such-flag" "$line"; done <<'CASES'

--font-size big
--font-size 3
--font-size 97
--font-size nan
--font-weight heavy
--font-embolden 2
--cols 1
--cols 1001
--cols 70000
--rows 0
--rows 501
--desk-margin 41
--theme dark
--scheme dark
--vignette 1.5
--ink-style new
--colors rgb
--cursor-skin block
--lamp maybe
--lamp-model spot
--lamp-gates none
--lamp-floor 2
--lamp-follow-ms 401
--copy-on-select yes
--bell-audio yes
--cursor-blink yes
--cursor-blink-timeout -1
--cursor-blink-timeout soon
--cursor-blink-timeout 99999999999
--lamp-half-angle 10
--lamp-set nope=1
--emissive-y 2
--focus maybe
--look-preset nope
--hold --close --plain --follow-system
--font Menlo --font-size 12 --font-weight bold --font-embolden 0.5 --cols 120 --rows 40 --desk-margin 8 --theme daylight --scheme night --vignette 0.25 --ink-style worn --colors exact --cursor-skin classic --lamp off --lamp-model fan --lamp-gates off --lamp-floor 0.5 --lamp-follow-ms 60 --copy-on-select off --bell-audio off --cursor-blink off --cursor-blink-timeout 30
--help
--version
CASES
if [ "$bad" -ne 0 ]; then echo "r4-cli: STOP cases=$n bad=$bad"; exit 3; fi
echo "r4-cli: cases=$n ok"
```

It has 43 cases: the 4 cases of `BARE` (`--font`, `--font-size`, `--theme`, `--scheme`, each
without a value and without the two unknown arguments, so that the missing-value message is what
is compared; D-R4-45), then the 39 cases of `CASES` (the first is the empty line), each followed
by the two unknown arguments. It starts no window and reads no configuration: 41 cases end in
the parser with exit 2 (the 4 of `BARE` with `needs ...`), `--help` and `--version` print and
exit 0. It is the only place where an `inkterm` binary is run by hand in step 4 (19.1).

- **AC-0 BASE capture (before the first edit).** In this order:
  1. `test ! -e target/r4-base-artifacts && echo ok` prints `ok` (else stop).
  2. `target/r2-list.sh target/r4-base-artifacts lib` prints exactly
     `default tests=1818 ignored=50`, `e2e tests=777 ignored=57`, `soak tests=677 ignored=3`.
  3. `just ci fast; cp target/ci/last.txt target/r4-base-artifacts/ci-fast-last.txt`; the file
     has `stage test-unit PASS ... passed=1133 failed=0 ignored=4 runner=nextest`.
  4. The full-gate reference of BASE is sourced, not run (D-R4-22). Each line prints the value
     in its comment:
     ```bash
     git diff --name-only f0b1222 79c1776 | LC_ALL=C sort | tr '\n' ' '                 # docs/PERF.md docs/specs/refactor-step3.md
     sed -n 1p target/r3-b-artifacts/ci-full-last.txt | grep -c '^ci full PASS .* sha=f0b1222 '   # 1
     cp target/r3-b-artifacts/ci-full-last.txt target/r3-b-artifacts/loadavg-ci-full.txt target/r3-b-artifacts/ss-tests.txt target/r4-base-artifacts/
     grep -c '^stage test PASS .* passed=1773 failed=0 ignored=50' target/r4-base-artifacts/ci-full-last.txt   # 1
     grep -c '^stage ' target/r4-base-artifacts/ci-full-last.txt                        # 29
     awk '$1=="stage"{print $2, $3}' target/r4-base-artifacts/ci-full-last.txt | grep -v ' PASS$' | tr '\n' ';'   # e2e-hotkey SKIP;bench-stroke-gpu SKIP;
     awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r4-base-artifacts/ci-full-last.txt > target/r4-base-artifacts/e2e-sound-final.txt; cat target/r4-base-artifacts/e2e-sound-final.txt   # e2e-sound PASS
     grep -c '^test result' target/r4-base-artifacts/ss-tests.txt                       # 5
     ```
  5. `cargo build --release --locked --offline -q -p inkterm-app --bin inkterm && cp target/release/inkterm target/r4-base-artifacts/inkterm-release`.
  6. Write `target/r4-cli.sh` (text above), `chmod 755 target/r4-cli.sh`, then
     `target/r4-cli.sh target/r4-base-artifacts/inkterm-release target/r4-base-artifacts/cli.txt`
     prints `r4-cli: cases=43 ok`; `grep -c '^rc=2$' target/r4-base-artifacts/cli.txt` prints
     `41`; `grep -c '^rc=0$' target/r4-base-artifacts/cli.txt` prints `2`;
     `grep -c '^inkterm: unknown argument "--r4-no-such-flag"$' target/r4-base-artifacts/cli.txt`
     prints a number of at least `3` (the empty case, the four-flag case and the all-flags case
     reach the unknown argument).
  Any other number or output: stop and report.
- **AC-1 (A) Builds clean.** Each of these three lines prints `rc=0` and then `0`:
  ```bash
  cargo check --locked --offline -p inkterm-app --all-targets > target/r4-check-default.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r4-check-default.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features e2e-hooks > target/r4-check-e2e.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r4-check-e2e.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features soak > target/r4-check-soak.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r4-check-soak.txt
  ```
  and `just clippy` exits 0.
- **AC-2 (A) Listings and golden.** `target/r2-list.sh target/r4-a-artifacts lib` prints
  `default tests=1821 ignored=50`, `e2e tests=780 ignored=57`, `soak tests=680 ignored=3`. For
  each `n` of `default`, `e2e`, `soak`,
  `diff target/r4-base-artifacts/list-$n.txt target/r4-a-artifacts/list-$n.txt | grep '^[<>]'`
  prints exactly these 3 lines:
  ```
  > inkterm-app config_bridge::precedence_tests::a_later_window_keeps_the_command_line_over_its_profile
  > inkterm-app config_bridge::precedence_tests::every_flag_wins_over_the_file_and_the_file_over_the_defaults
  > inkterm-app config_bridge::precedence_tests::the_matrix_matches_the_golden
  ```
  `cmp crates/inkterm-app/src/config_bridge/precedence.golden target/r4-golden-a.txt` exits 0.
- **AC-3 (A) The precedence tests pass on BASE code.**
  `cargo test --locked --offline -p inkterm-app --lib config_bridge::precedence_tests:: 2>&1 | grep -c '^test result: ok. 3 passed; 0 failed; 0 ignored'`
  prints `1`. Then `just ci fast; cp target/ci/last.txt target/r4-a-artifacts/ci-fast-last.txt`:
  every stage `PASS`; the file has `stage test-unit PASS ... passed=1136 failed=0 ignored=4 runner=nextest`.
  A failing expectation of `CASES` here means this spec misread BASE: stop and report the
  assertion text; the developer changes neither the expectation nor the production code.
- **AC-4 (A) Nothing else changed.** Section 9 command: `running 21 tests`, `21 passed`.
  Section 8 item 1 W-1 and W-2 print `0` and `0`.
  `git diff "$BASE" --name-only | LC_ALL=C sort` (working tree, before commit A) prints exactly
  these 3 lines:
  ```
  .gitignore
  crates/inkterm-app/src/config_bridge.rs
  docs/MAP.md
  ```
  `git diff "$BASE" --numstat -- crates/inkterm-app/src/config_bridge.rs` prints
  `2	0	crates/inkterm-app/src/config_bridge.rs` (two lines added, none removed) and
  `git diff "$BASE" --numstat -- docs/MAP.md` prints `1	0	docs/MAP.md`.
- **AC-5 (B) Builds clean.** The three lines of AC-1 (they overwrite the three files) each print
  `rc=0` and `0`; `just clippy` exits 0;
  `cargo check --locked --offline -p inkterm-config --all-targets > target/r4-check-config.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r4-check-config.txt`
  prints `rc=0` and `0`.
- **AC-6 (B) Listings.** `target/r2-list.sh target/r4-b-artifacts lib` prints
  `default tests=1833 ignored=50`, `e2e tests=784 ignored=57`, `soak tests=684 ignored=3`.
  For each `n` of `e2e`, `soak`,
  `diff target/r4-a-artifacts/list-$n.txt target/r4-b-artifacts/list-$n.txt | grep '^[<>]'`
  prints exactly these 4 lines:
  ```
  > inkterm-app cli::tests::every_layer_flag_is_in_the_usage_text
  > inkterm-app cli::tests::the_built_in_defaults_are_the_schema_defaults
  > inkterm-app config_bridge::precedence_tests::deriving_the_parse_output_again_changes_nothing
  > inkterm-app config_bridge::precedence_tests::the_flag_table_lists_the_same_flags
  ```
  and for `default` those 4 lines followed by these 8 (12 lines):
  ```
  > inkterm-config cli::tests::an_empty_layer_changes_nothing
  > inkterm-config cli::tests::error_messages_are_the_old_ones
  > inkterm-config cli::tests::every_flag_names_a_field_of_a_fitting_kind
  > inkterm-config cli::tests::flags_pin_the_keys_of_the_old_table
  > inkterm-config cli::tests::pins_and_keys
  > inkterm-config cli::tests::resolve_layered_puts_flags_over_the_profile
  > inkterm-config cli::tests::seconds_saturate_at_u32_max
  > inkterm-config cli::tests::values_are_taken_and_applied_in_order
  ```
- **AC-7 (B) The code is the spec's.** Each command prints the value in its comment:
  ```bash
  grep -rn 'effective_options\|given_keys\|SchemeArg' crates | wc -l | tr -d ' '                 # 1 (the comment line of flags_pin_the_keys_of_the_old_table)
  grep -rn 'effective_options\|given_keys\|SchemeArg' crates | grep -c 'inkterm-config/src/cli.rs:.*The table `given_keys` of the app before step 4'   # 1
  grep -c 'given(&\[' crates/inkterm-app/src/config_bridge.rs                                    # 0
  grep -c '^pub(crate) fn derive_options(base: &Options, r: &Resolved, inherit_command: bool) -> Options {$' crates/inkterm-app/src/config_bridge.rs   # 1
  grep -o 'pins("' crates/inkterm-app/src/config_bridge.rs | wc -l | tr -d ' '                   # 8
  grep -c 'resolve_layered(' crates/inkterm-app/src/config_bridge.rs                             # 1
  grep -c 'resolve_layered(' crates/inkterm-app/src/cli.rs                                       # 1
  grep -c 'must be between' crates/inkterm-app/src/cli.rs                                        # 3
  grep -c '^    entry(\|^        name: "--' crates/inkterm-config/src/cli.rs                     # 26
  git diff --quiet "$(cat target/r4-commit-a.txt)" -- crates/inkterm-app/src/config_bridge/precedence.golden; echo "rc=$?"   # rc=0
  cmp crates/inkterm-app/src/config_bridge/precedence.golden target/r4-golden-a.txt; echo "rc=$?"   # rc=0
  ```
  (`must be between`: 3 = `--lamp-half-angle`, `--lamp-set`, `--emissive-y`; the eight range
  literals of the table flags are gone. `pins("`: 8 = the six `pins` calls of the four rules
  R-a..R-d (five fields) in `derive_options` and the two of the test edited in 5.4 C5. Flag
  rows: 26 = 24 `entry(` calls, whose opening line `    entry(` stays whether or not
  `cargo fmt` wraps the arguments, and the 2 `Flag { name: "--...` literals; D-R4-42.)
  Section 8 item 1 W-1 and W-2 print `0` and `0`.
  `git diff "$(cat target/r4-commit-a.txt)" --name-only | LC_ALL=C sort` prints exactly these 8
  lines, plus the line `docs/specs/refactor-step4.md` at the end only when a D-R4 ruling was
  recorded in this spec after commit A:
  ```
  .gitignore
  ARCHITECTURE.md
  crates/inkterm-app/src/cli.rs
  crates/inkterm-app/src/config_bridge.rs
  crates/inkterm-app/src/config_bridge/audit_a_tests.rs
  crates/inkterm-app/src/config_bridge/precedence_tests.rs
  crates/inkterm-config/src/lib.rs
  docs/MAP.md
  ```
  and `git status --porcelain --untracked-files=all -- crates | grep '^??'` prints exactly
  `?? crates/inkterm-config/src/cli.rs` (the only new file under `crates`).
- **AC-8 (B) Fast gates.** Each prints `1`:
  ```bash
  cargo test --locked --offline -p inkterm-app --lib config_bridge::precedence_tests:: 2>&1 | grep -c '^test result: ok. 5 passed; 0 failed; 0 ignored'
  cargo test --locked --offline -p inkterm-config --lib cli::tests:: 2>&1 | grep -c '^test result: ok. 8 passed; 0 failed; 0 ignored'
  cargo test --locked --offline -p inkterm-app --lib config_bridge::audit_a_tests:: 2>&1 | grep -c '^test result: ok\. [0-9]* passed; 0 failed; 0 ignored'
  cargo test --locked --offline -p inkterm-app --lib cli::tests:: 2>&1 | grep -c '^test result: ok\. [0-9]* passed; 0 failed; 0 ignored'
  ```
  Then `just ci fast; cp target/ci/last.txt target/r4-b-artifacts/ci-fast-last.txt`: every stage
  `PASS`; `test-unit passed=1148 failed=0 ignored=4`. Section 9 command: `running 21 tests`,
  `21 passed`.
- **AC-9 (B) The flag errors of the real binary are the same as BASE (D-R4-21).**
  ```bash
  cargo build --release --locked --offline -q -p inkterm-app --bin inkterm; echo "rc=$?"                 # rc=0
  target/r4-cli.sh target/release/inkterm target/r4-b-artifacts/cli.txt                                   # r4-cli: cases=43 ok
  cmp target/r4-base-artifacts/cli.txt target/r4-b-artifacts/cli.txt; echo "rc=$?"                        # rc=0
  diff <(strings - target/r4-base-artifacts/inkterm-release | grep -E '^INKTERM_[A-Z0-9_]+$' | sort -u) <(strings - target/release/inkterm | grep -E '^INKTERM_[A-Z0-9_]+$' | sort -u) | wc -l | tr -d ' '   # 0
  ```
  The `cmp` covers the usage text (it follows every unknown-argument error and `--help`), the
  version line and 41 error outputs with their exit codes: 4 missing-value messages (`BARE`) and
  37 outputs of the other cases.
- **AC-10 (step 9) Gates.** On the committed tree, after the line `go ci full`:
  `caffeinate -dimsu just ci full; cp target/ci/last.txt target/r4-b-artifacts/ci-full-last.txt; /usr/sbin/sysctl -n vm.loadavg > target/r4-b-artifacts/loadavg-ci-full.txt`.
  `test passed=1788 failed=0 ignored=50`; `wanderer-hook-guard passed=14`; `e2e-wake passed=2`.
  Stages `bench`, `bench-wanderer`, `bench-mark`, `bench-sidebar`, `bench-stroke-gpu` are
  absolute-number gates (D-R0-26a): a status or `fail bench` subject differing from BASE is
  recorded in the final-block report as NOT VERIFIED with loadavg, and the developer continues.
  Every other stage except `e2e-sound` must match BASE exactly, or stop; `e2e-sound` follows the
  rule after the block (the real audio device, D-R3-82). The commands:
  ```bash
  X='^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) '
  diff <(awk '$1=="stage"{print $2, $3}' target/r4-base-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound ') <(awk '$1=="stage"{print $2, $3}' target/r4-b-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound ') | grep -c '^[<>]'
  #   prints 0 (no stage is added in step 4; `e2e-hotkey SKIP` is on both sides)
  diff target/r4-base-artifacts/e2e-sound-final.txt <(awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r4-b-artifacts/ci-full-last.txt)
  #   prints nothing: e2e-sound equals BASE's status; otherwise the rerun below
  diff <(awk '$1=="stage"{print $2, $3}' target/r4-base-artifacts/ci-full-last.txt | grep -E "$X") <(awk '$1=="stage"{print $2, $3}' target/r4-b-artifacts/ci-full-last.txt | grep -E "$X")
  diff <(grep -E '^fail (bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) ' target/r4-base-artifacts/ci-full-last.txt | awk '{print $2, $4}' | sort -u) <(grep -E '^fail (bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) ' target/r4-b-artifacts/ci-full-last.txt | awk '{print $2, $4}' | sort -u)
  #   the last two outputs and both loadavg-ci-full.txt files go into the final-block report, marked NOT VERIFIED
  ```
  The `e2e-sound` rule: when the `e2e-sound-final.txt` diff above printed anything, rerun that
  one stage once, right away, with exactly
  `caffeinate -dimsu just ci full e2e-sound; cp target/ci/last.txt target/r4-b-artifacts/e2e-sound-rerun.txt; /usr/sbin/sysctl -n vm.loadavg > target/r4-b-artifacts/loadavg-e2e-sound-rerun.txt`,
  then `awk '$1=="stage"{print $2, $3}' target/r4-b-artifacts/e2e-sound-rerun.txt` prints
  exactly `e2e-sound PASS` (pass) or exactly `e2e-sound FAIL` (**stop** and report; BASE's
  status is `e2e-sound PASS`, AC-0 item 4). Anything else: stop.
- **AC-11 (step 9) Session-server code untouched and passing.** Right after AC-10:
  `SS > target/r4-b-artifacts/ss-tests.txt; diff <(sed -E 's/finished in [0-9.]+s//' target/r4-base-artifacts/ss-tests.txt) <(sed -E 's/finished in [0-9.]+s//' target/r4-b-artifacts/ss-tests.txt)`
  prints nothing; `grep -c '^stage bench-session-prov PASS ' target/r4-b-artifacts/ci-full-last.txt`
  prints `1`; section 8 item 1 W-1 and W-2 print `0` and `0`.
- **AC-12 (step 10) Record, after the staging block of 13.4.** Each command prints the value in
  its comment:
  ```bash
  grep -c '^### R4-REC-[12] ' docs/specs/refactor-step4.md                                         # 2
  sed -n '/^## 17\. Results/,/^## 18\. Rollback/p' docs/specs/refactor-step4.md | grep -c '<'      # 0 (no placeholder left)
  git diff --cached --name-only                                                                    # docs/specs/refactor-step4.md (the only staged path)
  git diff --name-only                                                                             # .gitignore (the only unstaged change)
  ```
  and section 8 item 1 W-1 and W-2 print `0` and `0` (D-R4-49).
- **AC-13 (all parts) Live app.** Every `cmp` of 19.1 exits 0.

---

## 13. Commits

Three commits (A, B, D), four when a heavy-gate fix lands as commit C (H-STOP); commit D holds
the records of section 17 only, no measurements (D-R4-38, D-R4-49). Local only: no push, no trailer of any kind (no `Co-Authored-By`,
no "Generated with" line; D-R4-28); never staged: `.gitignore`,
`docs/specs/refactor-step1-progress.md`, `docs/specs/refactor-handoff.md`, anything under
`target/`. No `git add -A`, `git add .` or `git commit -a`. Each lands only after its acceptance
criteria are met and the independent review of its staged diff against this spec says PASS; the
coordinator then makes it right away (P-6, D-R4-37). Each subsection has a **staging block** (the developer runs it, checks its
output, then stops and hands off) and a **commit block** (the coordinator runs it after the
review PASS; every line of it, in order).

`UL` below stands for the two assignment lines `BASE=79c1776` and `U=(...)` of section 8 item 1,
typed in full in the same shell call.

### 13.1 Commit A

Staging block:

```bash
git add -- crates/inkterm-app/src/config_bridge/precedence_tests.rs crates/inkterm-app/src/config_bridge/precedence.golden crates/inkterm-app/src/config_bridge.rs docs/MAP.md docs/specs/refactor-step4.md
git diff --cached --name-only | LC_ALL=C sort
```

The second command prints exactly these 5 lines (anything else: stop, nothing is committed):

```
crates/inkterm-app/src/config_bridge.rs
crates/inkterm-app/src/config_bridge/precedence.golden
crates/inkterm-app/src/config_bridge/precedence_tests.rs
docs/MAP.md
docs/specs/refactor-step4.md
```

Commit block:

```bash
git commit -F - <<'EOF'
test: step 4 part A, precedence matrix of the options

Add config_bridge::precedence_tests: through a real configuration file,
the real argument parser and ConfigState::load they record what the
options are for the defaults, for a file, for the flags and for both.

every_flag_wins_over_the_file_and_the_file_over_the_defaults holds a
literal table for each of the 26 flags that set a configuration key;
the_matrix_matches_the_golden compares every Options field for each of
the 120 keys and each flag case with precedence.golden, captured from
this tree; a_later_window_keeps_the_command_line_over_its_profile covers
profiles, later windows and the hotkey panel.

No behaviour change: only tests, a golden file and one docs/MAP.md line.

Spec: docs/specs/refactor-step4.md (section 4, D-R4-17..D-R4-20, D-R4-44).
EOF
git log -1 --format=%s    # test: step 4 part A, precedence matrix of the options
git rev-parse HEAD > target/r4-commit-a.txt
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.2 Commit B

Staging block:

```bash
git add -- crates/inkterm-config/src/cli.rs crates/inkterm-config/src/lib.rs crates/inkterm-app/src/cli.rs crates/inkterm-app/src/config_bridge.rs crates/inkterm-app/src/config_bridge/audit_a_tests.rs crates/inkterm-app/src/config_bridge/precedence_tests.rs ARCHITECTURE.md docs/MAP.md docs/specs/refactor-step4.md
git diff --cached --name-only | LC_ALL=C sort
```

Exactly these 9 lines (anything else: stop, nothing is committed):

```
ARCHITECTURE.md
crates/inkterm-app/src/cli.rs
crates/inkterm-app/src/config_bridge.rs
crates/inkterm-app/src/config_bridge/audit_a_tests.rs
crates/inkterm-app/src/config_bridge/precedence_tests.rs
crates/inkterm-config/src/cli.rs
crates/inkterm-config/src/lib.rs
docs/MAP.md
docs/specs/refactor-step4.md
```

(`docs/specs/refactor-step4.md` is staged in B only if it changed since commit A, by a
coordinator ruling recorded in section 14; if it did not change, the list has 8 lines, without
that line, and the `git add` reports nothing for it.)

Commit block:

```bash
git commit -F - <<'EOF'
refactor: step 4 part B, the command line is a layer of the settings table

inkterm-config gains cli: FLAGS names, for each of the 26 flags that set
a configuration key, the key and how the value is read; the ranges and
the names come from the key's row of schema::FIELDS. CliLayer holds the
values given, and Config::resolve_layered applies them over the resolved
profile: defaults, file, profile, command line.

The app's parser hands those flags to the layer. effective_options is
replaced by derive_options, without the per-flag "was it given" guards:
derive_options copies the resolved configuration into Options and asks
the layer only for the rules that need it (--font, --lamp-model,
--lamp-gates, --lamp-follow-ms, --theme with --follow-system). given_keys, SchemeArg and Options::scheme
are deleted; Options::layer is new; Options::given stays.

No behaviour change: the precedence tests and the golden matrix of part
A pass unchanged, and the flag errors of the release binary are byte
identical to the previous build. One intended difference nobody can
observe: --cursor-blink-timeout above u32::MAX seconds is stored as
u32::MAX.

Tests: eight unit tests of the layer, four in the app.

Spec: docs/specs/refactor-step4.md (sections 5 and 6, D-R4-1..D-R4-16,
D-R4-39, D-R4-40).
EOF
git log -1 --format=%s    # refactor: step 4 part B, the command line is a layer of the settings table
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
git log -1 --format=%s    # refactor: step 4 part B, the command line is a layer of the settings table
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

Commit block, form (b), commit C (the coordinator; the two angle-bracket fields are copied
verbatim from the ruling: its one-line summary and its D-R4 id):

```bash
git commit -F - <<'EOF'
fix: step 4, <the ruling's one-line summary>

Fix of a heavy gate of step 9 (H-STOP), as ruled by the coordinator.

Spec: docs/specs/refactor-step4.md (D-R4-23, <the ruling's D-R4 id>).
EOF
git log -1 --format=%s    # fix: step 4, <the ruling's one-line summary>
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.4 Commit D (records)

Runs in step 10, only after step 9 passed and section 17 is filled (D-R4-49). Staging block:

```bash
git add -- docs/specs/refactor-step4.md
git diff --cached --name-only | LC_ALL=C sort    # exactly docs/specs/refactor-step4.md
```

Then AC-12; anything else: stop, nothing is committed.

Commit block (the coordinator, right after the review PASS of the staged diff; D-R4-37):

```bash
git commit -F - <<'EOF'
docs: step 4 records

Fill section 17 of the step 4 spec: the commits of step 4 and the test
listings of BASE, commit A and commit B, and the coordinator rulings of
the run. Records only: step 4 measures nothing (no bench A/B run).

Spec: docs/specs/refactor-step4.md (section 17, D-R4-38, D-R4-49).
EOF
git log -1 --format=%s    # docs: step 4 records
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

---

## 14. Decisions

| ID | Decision |
|---|---|
| D-R4-1 | **Scope reading.** `schema::FIELDS` already is the settings table of `inkterm-config`. Step 4 adds the command line to it as a layer and deletes the hand-written merge (`effective_options`, `given_keys`). Everything else the architecture pages say about settings is out of scope and listed in section 21. Amended by D-R4-39 (owner): the macro-generated single table (coordinator default D4 of the architecture page) and the removal of the `Options` mirror move to a later step 4b. |
| D-R4-2 | The layer lives in the new file `crates/inkterm-config/src/cli.rs`, module `inkterm_config::cli`. In the crate only `src/lib.rs` changes besides (3 lines). No new dependency, no manifest change, `Cargo.lock` byte-identical. |
| D-R4-3 | `FLAGS` has exactly the 26 rows of 5.1, in the order of the app's former `given_keys` table (1.3). The test `flags_pin_the_keys_of_the_old_table` holds the old table as a literal. |
| D-R4-4 | A flag's value is read by its `Take`: `Text`, `Float` (`f32`), `Int` (`u16`, as the parser did), `Seconds` (`u64`), `Name`, `OnOff`, `True`, `Fixed`. The range of a `Float` / `Int` flag and the names of a `Name` flag come from the key's `Kind` in `schema::FIELDS`; the range literals of the parser are deleted. They were equal (1.2). |
| D-R4-5 | The four error message forms of 1.3 are produced by `CliLayer::take` byte for byte; `Flag::need` carries the one special wording (`--font needs a family`). Range bounds are printed with `Display` of `f32` / `i64`, which gives `4`, `96`, `0`, `1`, `40`, `400`, `2`, `1000`, `500` as the old literals. |
| D-R4-6 | `--lamp-gates off` stays valid through `Flag::aliases` (`off` is stored as `mock`). No other flag has an alias. The file key `lamp.bottom.gates` does not gain `off`. |
| D-R4-7 | `--cursor-blink-timeout` keeps having no range. The value is stored in the `u32` key; a value above `u32::MAX` seconds is stored as `u32::MAX`. This is the one intended difference from BASE (R-7); it is unobservable (136 years). Accepted as the single stated exception of Goal 4 (D-R4-40, closes O-9). |
| D-R4-8 | `CliLayer` keeps the entries in the order given; `apply` writes them in that order through `Field::set` (no clamp: the values were checked by `take`), so the later flag of a key wins as before (R-3). `CliLayer` exposes `take`, `entries`, `pins`, `keys`, `apply` and nothing else. |
| D-R4-9 | `Config::resolve_layered(name, cli)` = `Config::resolve(name)`, then `cli.apply`. Precedence: defaults < file < `[profiles.default]` < named profile < command line. `Config::resolve` itself is not changed. The Settings drag preview stays inside `ConfigState::effective()`, below profile and flags (R-h). |
| D-R4-10 | `Options::given` stays (three readers outside the bridge, 1.2). `Options::layer: inkterm_config::cli::CliLayer` is added directly after it. `Options::scheme` and `cli::SchemeArg` are deleted (`--scheme` is a table flag; its effect is `tuning.scheme`). |
| D-R4-11 | `Options` and the hand-written `impl Default for Options` stay. The test `the_built_in_defaults_are_the_schema_defaults` (`run(&[]) == Options::default()`) keeps the hand-written defaults equal to the schema's. |
| D-R4-12 | `effective_options` is deleted. `derive_options(base, r, inherit_command)` (5.4 C2) assigns every setting from `r.config` unconditionally. It asks `base.layer.pins` only in the four rules R-a..R-d (five fields, six `pins` calls): `font` (R-a), `lamp_model` and `lamp_gates` (R-b), `follow_ms` (R-c), `follow_system` (R-d, two calls). The clamps of BASE stay (they are no-ops for flag values, which are inside the ranges). |
| D-R4-13 | `given_keys` is deleted; `ConfigState::command_line_keys` returns `self.cli.layer.keys()` (R-6). |
| D-R4-14 | `parse_with_env` derives its output from the built-in defaults and the layer (`Config::default().resolve_layered(None, &o.layer)`, then `derive_options(.., true)`), directly after the argument loop. So the parse output keeps carrying the flag values in the `Options` fields (the tests of `cli.rs` and the readers of 1.2 see what they saw). Two fields of the parse output differ from BASE and are read by nothing (R-8). |
| D-R4-15 | The `--bench-cat` rule R-f is kept exactly: the parser sets `on_exit = Close` on its output, and adds a `--close` entry to the layer only when a flag already pinned `general.on_exit`. It is listed as O-8, not fixed. |
| D-R4-16 | `look_flag` keeps the eleven flags that set no key, unchanged; its `too_many_lines` allow is removed (the function is under the limit). No flag is added to or removed from the usage text. |
| D-R4-17 | Part A is characterization: the tests are written and pass on BASE code before any production line changes. The golden file is captured by the commands of 4.3 (placeholder `PENDING`, failing run, extraction between the two marker lines, passing run); it is never typed or edited by hand. No environment variable, no `#[ignore]` test and no test-only writer is used. |
| D-R4-18 | `fingerprint` destructures `Options` without `..`, so a field that is added later does not compile until it is shown or skipped. Skipped: `config` (a temporary path) and, at commit A, `scheme` / at commit B, `layer`. The only Part B edits of the test file are that skip name, its doc line and two appended tests (5.6). |
| D-R4-19 | `CASES` has 36 literal cases (amended by D-R4-44); each of the 26 flags appears in at least one (asserted by the test itself against `FLAGS`). The extra cases cover R-a, R-3, R-d, R-f, the timeout edge values and both `--scheme` values. |
| D-R4-20 | `precedence.golden` at commit B is byte-identical to commit A (AC-7: `git diff --quiet` and `cmp` with `target/r4-golden-a.txt`). A difference is a behaviour change and a stop. |
| D-R4-21 | The real-binary check: `target/r4-cli.sh` runs the release binary of BASE and of the tree with 43 argument lists and compares the outputs byte for byte (AC-9). Amended by D-R4-45: the 4 lists of `BARE` are a value flag without a value and run alone; the other 39 lists are followed by two unknown arguments; so no run can pass the parser; the runs get an empty environment with `HOME` and `TMPDIR` under `target/`. This is the only hand-started `inkterm` binary of step 4. |
| D-R4-22 | BASE gets no `just ci full` run. `79c1776` differs from `f0b1222` only in two docs files, so the step 3 final-block artifacts (`target/r3-b-artifacts/ci-full-last.txt`, `loadavg-ci-full.txt`, `ss-tests.txt`) are BASE's reference; AC-0 item 4 checks the sha line and the diff. If those files are missing (P-3), the developer stops and the coordinator rules (a BASE run or another reference). |
| D-R4-23 | Execution order as D-R3-83: Parts A and B run fast gates only; every heavy gate runs once on the final tree in step 9; a heavy-gate failure is H-STOP (the coordinator rules an amend of B or commit C). |
| D-R4-24 | **Replaced by D-R4-38.** (Was: the measurements part is a bench-only A/B regression guard (3 alternating rounds, medians; limits x1.05 mem, x1.15 p50 and p99, x1.25 p999; round 4 once for a NOT-VERIFIED row). No benefit is claimed. `baseline.sh` is not run (D-R2-88).) |
| D-R4-25 | Load rule D-R0-26a applies as quoted in 1.6 (amended by D-R4-38: with no A/B run it governs the `just ci full` of AC-10): no wait for a quiet machine, the load recorded (`loadavg-ci-full.txt`), absolute-number bench stages NOT VERIFIED and non-blocking, always `caffeinate -dimsu`, never overnight or with a locked screen. |
| D-R4-26 | The session-server code (`inkterm-term`, `inkterm-mux`, `inkterm-mux-proto`, `docs/specs/session-server.md`) is not needed by step 4 and is not touched: those crates do not depend on `inkterm-config`. Section 8 proves it by empty diffs and by their unchanged test results. |
| D-R4-27 | Living docs: `ARCHITECTURE.md` (one paragraph) and `docs/MAP.md` (1 line in A; 4 substrings and 1 line in B). The line counts in parentheses of `docs/MAP.md` are not updated. `docs/specs/settings-window.md`, `docs/specs/target-architecture.md`, `docs/audit/*`, `docs/STACK.md` and earlier specs are not edited (O-10). |
| D-R4-28 | Commits: A `test: step 4 part A, precedence matrix of the options`; B `refactor: step 4 part B, the command line is a layer of the settings table`; C only on an H-STOP ruling; D `docs: step 4 records` (D-R4-49). (Amended by D-R4-38 and D-R4-49: the measurements commit of draft 1 is dropped; commit D holds the records only.) Local only, no push, no trailer of any kind. Never staged: `.gitignore`, `docs/specs/refactor-handoff.md`, `docs/specs/refactor-step1-progress.md`, anything under `target/`. |
| D-R4-29 | **Replaced by D-R4-37.** (Was: open until the coordinator records the owner's approval of local commits after review PASS, O-1.) |
| D-R4-30 | The live app is identified by executable path under `/Applications/Inkterm.app` in a `before` listing; it is never signalled, its config, state and socket are never written; every test and every binary run uses an isolated build and state (19.1). |
| D-R4-31 | STOP rule as 19.3. A failing expectation, a compiler or clippy demand outside this text, a count that differs, or any choice between two ways is a stop. |
| D-R4-32 | Rust text in this spec is typed as written and then formatted by `cargo fmt --all`; the formatter's result is the normative layout. Greps of the acceptance criteria that depend on layout were chosen so that formatting cannot change their result (amended by D-R4-42: the `FLAGS` row count of AC-7 matches the line `    entry(`, which stays when rustfmt wraps a row, and the two `        name: "--` lines). |
| D-R4-33 | Expected test counts: 7.4. Part A +3 (app library). Part B +4 (app library) and +8 (`inkterm-config`). No test removed, renamed or ignored. |
| D-R4-34 | Flags without a value stay one-way as at BASE: `--plain` and `--follow-system` can only set `true`, `--hold` / `--close` set a fixed name. No negative form is added. |
| D-R4-35 | A `Name` flag is validated against the key's schema names instead of the render-side `parse` function. The two name sets are equal for all nine `Name` flags (1.3); the one alias is D-R4-6. `derive_options` still maps schema names to render types through the same `parse` functions as BASE. |
| D-R4-36 | New public API of `inkterm-config`: the module `cli` (`Take`, `Flag`, `FLAGS`, `flag`, `Entry`, `CliLayer`), `Config::resolve_layered`, and the re-export `inkterm_config::CliLayer`. Nothing existing is renamed or removed, so the fuzz crate (`inkterm_config::parse` only) is unaffected and is not rebuilt for this step beyond the `fuzz-check` stage of `ci full`. |
| D-R4-37 | **Owner ruling (2026-12-07), closes O-1:** local commits of step 4 are approved. Each commit is made by the coordinator right after the independent review PASS of its own staged diff; no push, no trailer. The developer never commits (P-6). Replaces D-R4-29. |
| D-R4-38 | **Owner ruling (2026-12-07), closes O-12:** the measurements part of draft 1 (bench A/B regression guard, its scratch driver, verdict, `docs/PERF.md` section and record placeholders) and its commit are dropped. Section 10 keeps only its number and a note; its ACs are removed and the ACs renumbered (old AC-12 removed, the record is the new AC-12, the live-app check is AC-13); section 17 keeps R4-REC-1 (commits and counts) and R4-REC-2 (coordinator rulings); step 11 is removed. Section 17 is filled in step 10 (amended by D-R4-49: it is committed as commit D). `docs/PERF.md` joins the untouched paths (section 0, section 8 item 1). The heavy work of step 4 is `caffeinate -dimsu just ci full` once (AC-10, step 9) plus the real-binary CLI check AC-9 (release build and `target/r4-cli.sh`, step 7, before commit B; confirmed by D-R4-48). Replaces D-R4-24; amends D-R4-25, D-R4-28. |
| D-R4-39 | **Owner ruling (2026-12-07), closes O-2 and O-3:** the scope of step 4 stays as written. The macro-generated single table (coordinator default D4 of the architecture page) and the removal of the `Options` mirror move to a later step 4b. Amends D-R4-1 and section 3. The commit B message says that `effective_options` is replaced by `derive_options`. |
| D-R4-40 | **Coordinator ruling (2026-12-07), closes O-9:** the `--cursor-blink-timeout` saturation at `u32::MAX` (D-R4-7, R-7) is accepted as the single stated exception of Goal 4. |
| D-R4-41 | **Ruling relayed by the coordinator (2026-12-07):** O-4, O-5, O-6, O-7, O-8, O-10, O-11, O-13 and O-15 are recorded as accepted or out of scope (follow-ups) and closed, each with the default of section 21. O-14 is closed by the review of draft 1 (findings D-R4-42..D-R4-47). Section 21 has no open item. |
| D-R4-42 | **Review of draft 1:** the `FLAGS` row count of AC-7 counts the lines of `crates/inkterm-config/src/cli.rs` that start with `    entry(` or with `        name: "--` (exact command in AC-7) and expects 26. The draft 1 pattern `^    entry("--` gave 24 after `cargo fmt --all`, because two rows wrap. Amends D-R4-32. |
| D-R4-43 | **Review of draft 1:** the `resolve_layered(` count of AC-7 is two single-file `grep -c` commands, each with its own expected `1`; the multi-file form printed its files in an unstable order. |
| D-R4-44 | **Review of draft 1:** R-a (`--font` naming the default family) had no case. `CASES` gains, directly after the `--font Menlo` row, `case(&["--font", "Courier Prime"], "[font]\nfamily = \"Monaco\"\n", "font", "None", "Some(\"Monaco\")", "Some(\"Courier Prime\")", "Some(\"Courier Prime\")")` (default family `Courier Prime`, `crates/inkterm-config/src/schema.rs:710`, verified). Counts: 36 cases; golden 193 header lines (`[flags ` 36, `[file+flags ` 36). The test counts of 7.4 do not change (one more case, no new test). Amends D-R4-19. |
| D-R4-45 | **Review of draft 1:** in `target/r4-cli.sh`, the appended `--r4-no-such-flag` was read as the value of the bare `--font`, `--font-size`, `--theme`, `--scheme`, so the missing-value message was never compared. These four run alone (block `BARE`, exit 2) and are compared against the BASE binary like every case; the other 39 keep the two unknown arguments. Totals unchanged: 43 cases, 41 `rc=2`, 2 `rc=0`. Amends D-R4-21 and R-2. |
| D-R4-46 | **Review of draft 1:** 5.3 B8 says exactly what is replaced (from the test's `#[test]` line through its closing `}`) and where the two new tests go (directly after that `}`, preceded by one empty line). |
| D-R4-47 | **Review of draft 1, wording:** Goal 3, D-R4-12 and AC-7 say "the four rules R-a..R-d (five fields, six `pins` calls)"; 5.4 C4 gives `given_keys` as `config_bridge.rs:840-876` at BASE (verified by reading). The status line reads draft 2. |
| D-R4-48 | **Coordinator ruling (2026-12-07):** AC-9 (the real-binary CLI check) stays in step 7, before commit B, as placed in D-R4-38; it is not rerun in step 9. |
| D-R4-49 | **Coordinator ruling (2026-12-07):** section 17 does not stay uncommitted. After step 9 passed, step 10 fills section 17 and stages exactly `docs/specs/refactor-step4.md` (13.4); AC-12 expects that path staged and `.gitignore` the only unstaged change; the coordinator commits it after its own review PASS (D-R4-37) as commit D, `docs: step 4 records` (records only, no measurements, a short body and a `Spec:` line, no trailer). Amends D-R4-28 and D-R4-38; the H-STOP move list is unchanged because step 10 starts only after step 9 passed. |

## 15. Unverified statements (collected)

| # | Statement | Closed by |
|---|---|---|
| U-1 | The Rust text of 4.1, 5.1, 5.3, 5.4 and 5.6 compiles and is clippy-clean as written (pedantic, `-D warnings`), including the let-chains, the `fingerprint_of!` macro and the `const fn` rows of `FLAGS` | AC-1, AC-5; a finding is a stop |
| U-2 | The expected texts of `CASES` are the `Debug` forms at BASE (variant names `Medium`, `Regular`, `Bold`, `Fresh`, `Clean`, `Worn`, `Ink`, `Exact`, `Guide`, `Classic`, `Lamp`, `Daylight`, `Paper`, `Night`, `Fan`, `Bottom`, `Strict`, `Mock`, `Auto`, `Hold`, `Close`; `Duration` as `90s`) | AC-3; a mismatch is a stop |
| U-3 | For each of the 120 keys, the file written by `edit::set_key("", section, key, alt)` is loaded without an error banner (warnings are allowed: `general.default_profile` and `hotkey_window.profile` name a profile that does not exist), including the nested table `[lamp.bottom]` | the capture of 4.3 (`rc=101` with both markers, then `rc=0`) |
| U-4 | The assertion message of `the_matrix_matches_the_golden` reaches the capture file with both marker lines at line start exactly once, and the extracted text equals `matrix()` byte for byte | 4.3 (the second run exits 0) |
| U-5 | The counts of 7.4: `test-unit` and `test` include the unit tests of `inkterm-config`; the listings count as described | AC-2, AC-3, AC-6, AC-8, AC-10 |
| U-6 | `run(&[]) == Options::default()` after Part B (inferred from the BASE test `the_default_file_leaves_the_options_at_their_defaults`) | AC-8 |
| U-7 | `target/r4-cli.sh`: 41 cases exit 2 (the 4 of `BARE` with the missing-value message), 2 exit 0, on BASE and on the tree; the outputs are byte-identical | AC-0 item 6, AC-9 |
| U-8 | The golden has 193 header lines and an 86-line defaults block, and contains no temporary path | 4.3 |
| U-9 | `arch_rules` (21 tests) passes with the new module and the app's use of `inkterm_config::cli` | AC-4, AC-8 |
| U-10 | Durations: listings and release builds a few minutes each; `just ci full` about 30 minutes (O-11) | recorded in the hand-offs and the final-block report |
| U-11 | `Display` of the `f32` and `i64` range bounds prints the old literals (D-R4-5) | 5.1 test `error_messages_are_the_old_ones`, AC-9 |
| U-12 | The step 3 artifacts of P-3 are still in `target/` | P-3 |
| U-13 | Every existing test of `cli::tests`, `config_bridge::tests`, `config_bridge::preview_tests`, `instance::tests` and `tests/it` passes unchanged after Part B | AC-8 (unit), AC-10 (full) |
| U-14 | The anchors of 5.3 B2..B7 and 5.4 C2..C4 were read on 2026-12-07, not counted by command; the anchors of 4.2, 5.3 B5, B6 (doc line), 5.7 and the `effective_options(` count of 5.5 were counted by command | P-4 |

## 16. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| A setting behaves differently after the merge is rewritten | A user's flag or file value is ignored or wins wrongly | Part A pins every `Options` field for 120 file cases and 36 flag cases on BASE; Part B may not touch the golden or an expectation (D-R4-20); AC-9 compares the real binaries |
| The parse-time derive changes what a reader of the parse output sees | A wrong first window or a wrong forward to the running instance | The readers are listed in 1.2 and read fields the derive does not change; `deriving_the_parse_output_again_changes_nothing`; `instance::tests`; `e2e-reopen`, `e2e-settings`, `e2e-audit` in step 9 |
| Collision with the session-server work | WP-SS breaks | No file of the three crates is edited; section 8, AC-11 |
| The hand-written `Options::default()` and the schema defaults drift | A start without a file differs from a start with the default file | `the_built_in_defaults_are_the_schema_defaults` (new) and `the_default_file_leaves_the_options_at_their_defaults` (existing) |
| `r4-cli.sh` starts a real window or reaches the running instance | It could disturb the owner's running Inkterm | Every case fails in the parser before the configuration and the instance lock (a value flag without a value, or two unknown arguments after the case); empty environment; the script refuses a path under `/Applications`; live-app listing before and after |
| The golden holds something machine-dependent | The test fails on another machine or day | `config` (the only path) is skipped; the last `grep` of 4.3; the second run of 4.3; `just ci fast` in AC-3 runs it again through nextest |

## 17. Results

Filled in step 10, after step 9 passed, by the developer from the named files only, and
committed as commit D (13.4, D-R4-49). Every angle-bracket placeholder below is replaced, no
other text is typed. The two headings below are unique in this file.

### R4-REC-1 Commits and counts

BASE `79c1776`; commit A `6921cdd`; commit B `fba45f2`; commit C `none`.

| Listing | BASE | Commit A | Commit B |
|---|---|---|---|
| default | 1818/50 | 1821/50 | 1833/50 |
| e2e | 777/57 | 780/57 | 784/57 |
| soak | 677/3 | 680/3 | 684/3 |

(each cell is tests/ignored: tests = `wc -l target/r4-SIDE-artifacts/list-NAME.txt | awk '{print $1}'`,
ignored = `wc -l target/r4-SIDE-artifacts/ign-NAME.txt | awk '{print $1}'`, with SIDE `base`,
`a`, `b` for the columns BASE, Commit A, Commit B and NAME `default`, `e2e`, `soak` for the rows.
Commit A: `git rev-parse --short "$(cat target/r4-commit-a.txt)"`. Commit B:
`git log --format=%h --grep='^refactor: step 4 part B' -1`. Commit C:
`git log --format=%h --grep='^fix: step 4' -1`, or the word `none` when that prints nothing. This
paragraph stays as written.)

### R4-REC-2 Coordinator rulings

2026-12-07: bench-wanderer FAIL in AC-10 (median 1.50% of one core > 1.5%, wanderer_cpu.rs:121; load1 3.10 at the start of ci full, { 1.56 1.58 1.87 } after it per loadavg-ci-full.txt): absolute bench gate, NOT VERIFIED under D-R0-26a, not an H-STOP (coordinator); the same stage also failed at step 3 BASE.

## 18. Rollback

Parts A and B are one commit each, and an H-STOP fix is commit C or an amend of B; there is no
data, file-format or state migration (no configuration key and no file syntax changes); the
shipped app (`/Applications/Inkterm.app`) is not built, replaced or signalled by
any step. Commit D changes this spec only.

- **Triggers:** an AC count that differs; a difference of the golden or of `cli.txt`; a
  non-empty diff of section 8 item 1; a ci stage whose status differs from BASE's; any behaviour
  report from the owner (a flag that no longer wins, a file value that is ignored, a changed error text, a wrong first window).
- **Before a commit:** the developer does not restore anything on his own; he reports the state
  and the coordinator decides.
- **After commit B:** `git revert --no-edit <commit B>` brings back `effective_options`,
  `given_keys` and the parser arms and keeps the Part A tests; about 2 minutes plus one rebuild.
  After commit D: revert D, then C when it exists, then B. Commit A is reverted only if the tests themselves are unwanted (`git revert --no-edit <commit A>` after B's revert). A revert is
  a new commit: the developer only proposes the exact command; it runs after a fresh owner
  approval relayed by the coordinator.
- **Verify the rollback of B:** `grep -c 'pub(crate) fn effective_options' crates/inkterm-app/src/config_bridge.rs`
  prints `1`; `test ! -e crates/inkterm-config/src/cli.rs && echo ok` prints `ok`; the AC-3
  command prints `1` (3 tests pass); `just ci fast` gives `test-unit ... passed=1136`.

## 19. Constraints for the implementer

### 19.1 The live app (D-R4-30)

- The live app is **any process whose executable path is under `/Applications/Inkterm.app`**. It,
  its config (`~/.config/inkterm/`), state, logs and
  `$(getconf DARWIN_USER_TEMP_DIR)inkterm-<uid>/` are hands-off: not written, not signalled, not
  read beyond the listing below. No pid is assumed anywhere.
- Listing, taken when no test of ours runs (`<name>` is `before`, `after-1`, `after-2`,
  `after-3`, `after-4`, as section 11 says):
  ```bash
  { for p in $(pgrep -x inkterm); do printf '%s %s\n' "$p" "$(ps -o comm= -p "$p")"; done; ls -l "$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/" 2>/dev/null; } > target/r4-liveapp-<name>.txt
  cmp target/r4-liveapp-before.txt target/r4-liveapp-after-<n>.txt
  ```
  A difference: stop and report; nothing is "fixed". (If the owner restarts the app during the
  work the pid line differs: that is reported, and the coordinator rules a new `before`.)
- No `pkill`, `killall` or `kill` by name. `kill <pid>` only for a pid whose
  `ps -o comm= -p <pid>` path is under this repository's `target/`, and only
  on a coordinator ruling. **Never a pid whose path is under `/Applications`.**
- Not run in step 4: `cargo run`, `just run`, `just bundle`, `just dist`, `just bench` (bare),
  `just soak`, `just latency-owner`, `tests/tools/baseline.sh`, any `inkterm` binary by hand
  **except** through `target/r4-cli.sh` (AC-0 item 6 and AC-9), whose every run ends in the
  argument parser.
- App starts happen only through `just ci ...` (isolated). The tests of 4.1 and 5.1 start no
  app: they call the parser and `ConfigState::load` in the test process, with a configuration
  file in a `tempfile` folder and never the default configuration path.

### 19.2 Repository rules

- Only the commits of section 13; no push, no stash, no `git worktree`, no `--no-verify`.
- No new crate or dependency; `Cargo.lock` byte-identical; no tool install.
- Only the files of section 0 are written in the repository; scratch only under `target/`
  (names `r4-*`).
- No test is marked `#[ignore]`; no `std::env::temp_dir()` call is added (`scripts/ci/meta.sh`
  rejects it; the tests use `tempfile`).

### 19.3 STOP rule (D-R4-31)

The developer stops, changes nothing further and reports to the coordinator (what was run, the
exact output, the state of the tree) when:

- a precondition fails, or an anchor is not found exactly as often as stated;
- a command prints something other than its expected output and the spec names no next action;
- the compiler, `clippy` or `rustfmt` asks for a change this spec does not contain (an
  `#[allow]`, a visibility change, a different signature, an import, a rewritten test);
- an expectation of `CASES`, the golden, or an existing test fails;
- anything requires a choice between two ways of doing it.

A stop is never resolved by the developer's own judgement, by a re-run "to see", by editing an
expectation, or by editing a file outside section 0.

## 20. Definition of done

- AC-0..AC-13 met; the outputs are in the hand-offs of Parts A and B and the final-block report
  of step 9 (with the NOT VERIFIED bench records of AC-10); section 17 filled and committed as
  commit D (AC-12, D-R4-49).
- `effective_options`, `given_keys`, `SchemeArg` and `Options::scheme` no longer exist; the 26
  flags are one table in `inkterm-config`; the golden of commit A is unchanged.
- Independent review of each commit's diff against this spec says PASS; the commits as in
  section 13 (A, B, D, and C only after an H-STOP ruling), each made by the coordinator after its
  review PASS (D-R4-37).
- `inkterm-term`, `inkterm-mux`, `inkterm-mux-proto` byte-identical to BASE.
- The live-app listing is identical before and after.

---

## 21. Open for coordinator

Nothing below is in the scope of this spec. **Every item is closed** (D-R4-37..D-R4-41); nothing
is open for the coordinator and nothing blocks the build. The items stay listed with the ruling
that closed them; the follow-ups (O-2, O-3 in step 4b; O-4..O-8, O-10, O-15) are outside step 4.

| # | Item | Closed by |
|---|---|---|
| O-1 | Commit approval for step 4: the owner approved the step on 2026-12-07; whether that covers local commits after review PASS (as D-R3-61 recorded for step 3) was not stated in the request | **Closed (D-R4-37, owner):** local commits approved; the coordinator makes each right after its own review PASS; no push (P-6) |
| O-2 | Coordinator default D4 of the architecture page: one `macro_rules!` table that generates the schema structs, `FIELDS` and the Settings rows | **Closed (D-R4-39, owner):** scope stays; the single table moves to a later step 4b. `FIELDS` stays the table in step 4 (D-R4-1) |
| O-3 | Row 4 promises "one-file setting changes". After step 4 a new setting still needs its schema row, an `Options` field, a line in `derive_options` and its consumer (`win/config.rs`); the as-is note of the architecture page counts six places. Step 4 removes the per-flag places (parser arm, range literal, `given` guard, `given_keys` row) but not the `Options` mirror | **Closed (D-R4-39, owner):** removing the `Options` mirror moves to a later step 4b; `Options` and its hand-written `Default` stay in step 4 (D-R4-11) |
| O-4 | The config data flow of the architecture page: a generation counter, `diff` of two resolved configurations, fewer full re-applies on reload (brain page: "kills the 'key with no consumer' class; fewer full re-applies on reload") | **Closed (D-R4-41):** out of scope, follow-up; not done |
| O-5 | The crate map names the layers "defaults, file, profile, CLI, runtime". The runtime layer (Settings drag preview) sits below profile and CLI today (R-h) | **Closed (D-R4-41):** accepted; kept as at BASE |
| O-6 | `--lamp-set NAME=VALUE`, `--lamp-half-angle`, `--lamp-soft` / `--lamp-hard`, `--look-preset` and the other look flags overlap in meaning with `lamp.*` keys but set no key | **Closed (D-R4-41):** out of scope, follow-up; they stay in the app's parser, not in `FLAGS` |
| O-7 | `win/mod.rs:817-818` and `instance.rs:291` read `Options::given` (flag strings) instead of the layer | **Closed (D-R4-41):** out of scope, follow-up; unchanged, `given` stays (D-R4-10) |
| O-8 | R-f: `--bench-cat FILE` alone lets the configuration file's `general.on_exit` apply to the bench window, although the parser sets `Close`; with `--hold` it becomes `Close` | **Closed (D-R4-41):** accepted, kept byte for byte (D-R4-15); the latent bug of BASE is a follow-up |
| O-9 | `--cursor-blink-timeout` has no range on the command line (the file key is 0..86400). After step 4 a value above 4294967295 s is stored as 4294967295 | **Closed (D-R4-40, coordinator):** the single stated exception of Goal 4 (D-R4-7, R-7) |
| O-10 | `docs/specs/target-architecture.md` (migration row 4 has no status column; its as-is line cites `effective_options` at `config_bridge.rs:178-385`), the brain page `wiki/decisions/inkterm-target-architecture.md`, and `docs/specs/settings-window.md` (`Options::given` wording) become partly stale after commit B | **Closed (D-R4-41):** out of scope, follow-up; not edited by this step (D-R4-27); the vault is never edited from a repository session |
| O-11 | BASE has no `just ci full` run of its own; the step 3 final-block artifacts of the same code are the reference (D-R4-22) | **Closed (D-R4-41):** accepted; sourced, saves one 30-minute run |
| O-12 | The measurements part of draft 1 spent about 70 minutes of an awake display on a step that claims no speed or memory change | **Closed (D-R4-38, owner):** dropped with its measurements commit; section 10 keeps only a note; commit D holds the records only (D-R4-49) |
| O-13 | The parse output changes in two internal fields (`cwd`, `tuning.scheme`; R-8, D-R4-14) | **Closed (D-R4-41):** accepted; no reader before `ConfigState::load` |
| O-14 | Draft 1 had had no independent review; U-1..U-14 stay unverified until the build (section 15) | **Closed (D-R4-41):** the review of draft 1 is done; its findings are D-R4-42..D-R4-47 |
| O-15 | The line counts in parentheses in `docs/MAP.md` are stale for `cli.rs` and `config_bridge.rs` already at BASE | **Closed (D-R4-41):** out of scope, follow-up; not updated (D-R4-27) |
