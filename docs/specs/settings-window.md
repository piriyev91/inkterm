# Settings window - specification

Status: reviewed (Opus PASS 2026-11-19), merged into SPEC.md; awaiting owner approval. This file is the detailed annex.

History: **approved design** (owner approval of the canvas, "Beyendim", relayed by the coordinator
on 2026-11-19; the spec author did not see the approval first-hand). The behaviour details below
that the artboard does not show are builder decisions D154..D163 (they continue after the
clear-fall draft, D142..D153 in `docs/specs/clear-fall.md`). Written as a separate file to be
merged into `SPEC.md` later ("Merge map" at the end). This decides SPEC 14 Q1 ("TOML + quick bar
or a full Preferences window?"): a native Settings window **that edits the same TOML file**; the
file stays the single source of truth.

Design reference: the canvas "Inkterm Settings", artboard "Settings window"
(`project/Main.dc.html`, read 2026-11-19 as design data): a 920 x 660 pt window titled
"Settings", a 212 pt sidebar with seven sections, a scrolling content column (section title,
one-line lede, rows, sub-headings), and a footer with the text "Changes apply at once and are
saved to `<path>`" (the artboard shows `~/.config/inkterm/inkterm.toml`; the real window shows
the actual path, FR-SET-1) and an **Open config file** button. Each row shows a
label, an optional hint line and, under them, **the config key it edits** in the monospaced
font; the control sits on the right. Rows that depend on a switched-off toggle are dimmed and
disabled.

---

## 1. Functional requirements

### FR-SET-1 Window (D154)

- A native AppKit window built through `objc2-app-kit`: `NSWindow` with a sidebar of
  `NSButton`s (one per section), an `NSScrollView` content column of `NSStackView` rows, and
  native controls (2). **Not a web view**: no `WKWebView`, no WebKit framework link, no HTML.
  Not a winit window (it needs no GPU surface).
- One Settings window per app. Opening it again brings the existing one to front and makes it
  key. It is a normal titled, closable, miniaturisable window (not resizable in v1; the content
  column scrolls), size 920 x 660 pt, centred on the screen of the key terminal window on first
  open, its frame remembered by AppKit autosave (`setFrameAutosaveName`) between launches.
  `isReleasedWhenClosed = false` (the app keeps the one instance and re-shows it).
- **From the hotkey window:** the hotkey panel sits at `NSStatusWindowLevel`
  (`crates/inkterm-app/src/hotkey_panel.rs:234`, verified by review), above a normal window.
  Opening Settings while the hotkey panel is key hides the panel first (as on blur); because the
  panel is a `NonactivatingPanel` (`hotkey_panel.rs:228`) Inkterm may not be the active app, so it
  then activates the app (`activateIgnoringOtherApps`, as D121 does before its alert) and makes
  Settings key (asserted in `set_menu_and_actions`).
- **Footer path:** the footer shows the path the app actually edits: `$XDG_CONFIG_HOME/inkterm/
  inkterm.toml` when that variable is set, the `--config PATH` file when given, and for a
  symlink the resolved target (FR-SET-3); never a fixed `~/.config` string. A path under the home
  directory is shown with `~`.
- Sections in this order (artboard): **General, Appearance, Lamp, Text, Sound, Hotkey,
  Advanced** (the sidebar label of Hotkey is "Hotkey window", as in the artboard). The first
  open shows General; later opens in the same run show the last section.
- Look: the artboard's paper look in both macOS appearances (window background `#E6D6C9`,
  sidebar `#D6C4B6` at 55%, ink text `#2A2420`, secondary text `#5A4E45`, accent `#8A3C1C`
  for switches, slider tint and the selected sidebar item `#2A2420` with `#F3E9DF` text). Section
  titles and the key lines use the configured monospaced UI face of the artboard (Courier Prime,
  bundled); body text uses the system font (the artboard's IBM Plex Sans is a mock-up stand-in,
  D154). The window's `appearance` is set to `NSAppearanceNameAqua` (vibrancy off), so native
  controls render in their light variant in both system appearances and match the paper. Every
  text and control colour pair of an enabled row MUST reach 4.5:1; dimmed (disabled) rows are
  exempt from 4.5:1 but MUST reach 3:1 (both checked by the render test, 2).
- No custom animations (nothing to honour or skip for Reduce Motion); only AppKit's own control
  and window transitions.
- Keyboard: Cmd+W closes, Cmd+, brings it to front, Tab moves between controls (full keyboard
  access), Cmd+[ / Cmd+] or Up / Down in the sidebar change the section. Esc does nothing
  (macOS settings windows do not close on Esc).
- **Menu routing while Settings is key:** today `responder::key_window()` returns
  `KeyWindow::Other` for a non-terminal window and `item_enabled`
  (`crates/inkterm-app/src/menu.rs:327`, verified by review) then disables Close (`ClosePane`,
  Cmd+W); no item sends `performClose:`. A new `KeyWindow::Settings` variant is added: while it
  is the key window, Close and Close Window send `performClose:` to the Settings window, and
  Cmd+[ / Cmd+] (`PreviousPane` / `NextPane`) change the Settings section and never reach a
  terminal window. Other terminal actions stay disabled as for `KeyWindow::Other`.
- Each control's accessibility label is the row label, its help text the hint plus the key
  (VoiceOver is not a v1 requirement, Q7, but native controls carry it for free). Swatch chips
  get their own labels ("Rose", "Amber", "Candle", "Moon", "Custom") and report the selected
  state (`accessibilitySelected`); the sidebar uses a selected-state role (each section button
  reports selected / not selected, the group is a tab-like list).

### FR-SET-2 Rows and controls (D155)

Control types (artboard):

| Type | AppKit control | Writes |
|---|---|---|
| Toggle | `NSSwitch` | `true` / `false` |
| Segmented | `NSSegmentedControl`, single selection | the enum value |
| Slider | `NSSlider` + an editable `NSTextField` value label (artboard's value text; typed values allowed) | number, rounded to the slider step; float keys as the shortest decimal of the stepped value (`0.1`, never `0.10000000149`); integer kinds as TOML integers |
| Number | `NSTextField` with a number formatter + `NSStepper` | integer |
| Select | `NSPopUpButton` | the chosen string |
| Swatches | round `NSButton`s (artboard chips) + a "Custom" chip that opens `NSColorPanel` | `"#RRGGBB"`, the colour converted to sRGB first (`colorUsingColorSpace:` sRGB) |
| Colour | `NSColorWell` + "Default" button | `"#RRGGBB"` (converted to sRGB first, as above), or removes the key |
| Text | `NSTextField` | string or string list |
| Shortcut | a key-recorder view (artboard "Click, then press the new keys") | the chord in config syntax, e.g. `"ctrl+grave"` |
| Button | `NSButton` | no key (an action) |

Range rule: a slider's range is the key's schema range (`crates/inkterm-config/src/schema.rs`,
`FIELDS` at line 1157, verified) unless the artboard gives a **narrower range inside it**, which
then applies to the slider only; a value from the file outside the slider range is shown as is
in the value field with the knob at the end, and is never rewritten until the user changes it.
Where the artboard's slider range leaves the schema range (`lamp.brightness` 0..1.5 against
0.3..1.6, `lamp.unfocused_dim` 0..1 against 0.5..1), the schema range wins.

Optional keys whose absence means "theme default" (`appearance.vignette`, `lamp.enabled`,
`paper.color`, `lamp.bottom.floor`, `colors.foreground`, `colors.background`, `colors.cursor`,
`colors.selection`) show the theme-default value and a **Default** button that removes the key
from the file. `colors.mode` is not optional (a plain segmented row, no Default) and
`colors.palette` is file only. Toggling `lamp.enabled` writes it explicitly (the artboard has a
plain switch).

Select rows for profiles (`general.default_profile`, `hotkey_window.profile`) list the implicit
profile `"default"` first (it always exists, `crates/inkterm-config/src/profile.rs:91`, verified),
then the names of `[profiles.*]`.

Segment labels are display text; each segment writes the schema's enum value, which may differ
from the label: "Current folder" writes `"inherit"`, Off (option as Meta) writes `"none"`. The
row table states the written value where label and value differ.

**Full key map.** Every key of SPEC 7 (and of `schema::FIELDS`) has a row or is listed as file
only. "(artboard)" marks rows drawn on the artboard, in its order and with its labels; the other
rows follow them under sub-headings in the artboard's style ("Paper and ink", "Keyboard",
"Bell" are artboard sub-headings). "Dims with" names the toggle that disables the row.

**General** - lede "Windows, tabs and the clipboard."

| Label | Key | Control | Dims with |
|---|---|---|---|
| Tab bar (artboard) | `window.tab_bar` | Segmented Auto / Always / Never; hint "Hidden while the sidebar is open" (D297) | |
| New tab opens in (artboard) | `window.new_tab_cwd` | Segmented Current folder / Home (write `"inherit"` / `"home"`) | |
| Restore windows on launch (artboard) | `window.restore` | Toggle | |
| Quick bar (artboard) | `window.quick_bar` | Toggle | |
| Copy on select (artboard) | `selection.copy_on_select` | Toggle | |
| *Sub-heading "Sidebar"* (FR-SB-13, WP-SB9; after the ungrouped rows, so the ungrouped block stays whole) | | | |
| Show sidebar | `sidebar.mode` | Select Auto / Always / Never | |
| Side | `sidebar.side` | Segmented Left / Right (D460) | `sidebar.mode` is Never |
| Collapse to | `sidebar.collapsed` | Segmented Strip / Hidden | `sidebar.mode` is Never |
| Width | `sidebar.width` | Slider 160..400 pt, step 10; live preview through the drag path (a real pixel change of the sidebar only) | `sidebar.mode` is Never |
| Detail | `sidebar.detail` | Segmented Standard / Minimal | `sidebar.mode` is Never |
| Show running time | `sidebar.elapsed` | Toggle | `sidebar.mode` is Never, or Detail is Minimal |
| Animate session status | `sidebar.status_motion` | Toggle (FR-SP-8) | `sidebar.mode` is Never |
| Show waiting reason and time | `sidebar.status_detail` | Toggle (FR-SP-8) | `sidebar.mode` is Never, or Detail is Minimal |
| Lamp points to waiting session | `sidebar.lamp_points` | Toggle (FR-LP-2) | `sidebar.mode` is Never |
| *Sub-heading "Windows"* | | | |
| Columns / Rows of a new window | `window.columns`, `window.rows` | Number 2..1000 / 1..500 | |
| Confirm closing running programs | `general.confirm_close_running` | Toggle | |
| When the shell exits | `general.on_exit` | Segmented Close / Hold / Auto | |
| Default profile | `general.default_profile` | Select (`default`, then names of `[profiles.*]`) | |
| *Sub-heading "Scrolling"* | | | |
| Wheel lines per step | `scroll.multiplier` | Slider 1..100 | |
| Arrow keys for the wheel in full-screen apps | `scroll.alt_screen_arrows` | Toggle | |
| *Sub-heading "Visitors"* (FR-VIS-2) | | | |
| Time between visitors | `visitors.interval_s` | Slider 5..600 s, step 1 (D399), hint "Seconds between one visitor and the next" | |
| Father Frost | `visitors.father_frost` | Segmented Auto / On / Off, hint "Auto: December to February; visitors come to the dark corner while you rest" | |
| Astronaut, Sweeper robot, Bug hunter ninja, Rubber duck, 99% snail, Prankster raccoon, Prankster imp, Letter hunter | `visitors.astronaut`, `.robot`, `.ninja`, `.duck`, `.snail`, `.raccoon`, `.imp`, `.hunter` | Toggle (eight rows) | |

**Appearance** - lede "The sheet, the ink and the room light."

| Label | Key | Control | Dims with |
|---|---|---|---|
| Theme (artboard) | `appearance.theme` | Segmented Lamp / Daylight | |
| Follow system appearance (artboard) | `appearance.follow_system` | Toggle | |
| Plain mode (artboard) | `appearance.plain` | Toggle | |
| Scheme | `appearance.scheme` | Select: Paper, Night and the themes of `ready-themes.md` | |
| *Sub-heading "Background"* | | | |
| Picture blur, Picture strength, Calm behind text | `background.blur`, `background.strength`, `background.calm_text` | Slider 0..1, step 0.05 (three rows) | No picture in the scheme, daylight, plain mode |
| Darkness outside the light | `background.shadow` | Slider 0..1, step 0.05 | Lamp off, fan model, daylight, plain mode |
| *"Paper and ink" (artboard)* | | | |
| Paper texture (artboard) | `paper.texture` | Slider 0..2, step 0.1 | |
| Ink (artboard) | `ink.style` | Segmented Fresh / Seasoned / Worn / Clean | |
| Ink darkness (artboard) | `ink.darkness` | Slider 0.6..1.2, step 0.05 | |
| Paper colour | `paper.color` | Colour + Default | |
| Night paper | `paper.night_color` | Colour + Default | |
| Vignette | `appearance.vignette` | Slider 0..1 + Default | |
| Strike animation | `ink.strike_animation` | Toggle | |
| *Sub-heading "Colours"* | | | |
| Colour mode | `colors.mode` | Segmented Ink / Exact | |
| Foreground, Background, Cursor, Selection | `colors.foreground`, `colors.background`, `colors.cursor`, `colors.selection` | Colour + Default (four rows) | |
| *Sub-heading "Window"* | | | |
| Sheet padding | `window.padding` | Slider 0..100 pt | |
| Desk margin | `window.desk_margin` | Slider 0..40 pt | |
| *Sub-heading "Motion"* | | | |
| Letters fall when the screen clears | `effects.enabled` | Toggle, hint "Off while Reduce Motion is on" (row exists only while `effects.enabled` is in `schema::FIELDS`, i.e. once the clear-fall spec is merged) | |

**Lamp** - lede "The light at the bottom edge that follows your cursor."

| Label | Key | Control | Dims with |
|---|---|---|---|
| Lamp (artboard) | `lamp.enabled` | Toggle | |
| Cone width (artboard) | `lamp.bottom.half_angle` | Slider 20..90 degrees, hint "Cmd+Option+[ and ]" | Lamp |
| Tilt (artboard) | `lamp.bottom.tilt` | Slider -30..30 degrees, hint "Cmd+Option+, and ." | Lamp |
| Brightness (artboard) | `lamp.brightness` | Slider 0.3..1.6 shown as % (schema range, 2) | Lamp |
| Light colour (artboard) | `lamp.bottom.colour` | Swatches Rose `#F9E3DD`, Amber `#F7D6AE`, Candle `#FBF0DA`, Moon `#E9E6EF` + Custom | Lamp |
| Light on unfocused panes (artboard) | `lamp.unfocused_dim` | Slider 0.5..1 shown as % | Lamp |
| Carry the lamp with Option+click (artboard) | `lamp.carry` | Toggle, hint "Use Shift+Option+click in apps that use the mouse" | Lamp |
| *Sub-heading "Fine tuning"* | | | |
| Lamp model | `lamp.model` | Segmented Bottom / Fan | Lamp |
| Carry modifier | `lamp.carry_modifier` | Segmented Option / None | Lamp |
| Reading light when scrolled back | `lamp.reading_mode` | Toggle | Lamp |
| Corner legibility | `lamp.bottom.gates` | Segmented Mock / Midway / Strict | Lamp |
| Light floor | `lamp.bottom.floor` | Slider 0..1 + Default | Lamp |
| Cone edge softness | `lamp.bottom.edge` | Slider 2..30 degrees | Lamp |
| Coverage, Ambient, Core radius, Spill, Below ratio, Tail, Flicker, Follow time | `lamp.coverage`, `lamp.ambient`, `lamp.core_radius`, `lamp.spill`, `lamp.below_ratio`, `lamp.tail`, `lamp.flicker`, `lamp.follow_ms` | Slider each, schema ranges | Lamp |
| *Sub-heading "Fan model"* (rows also dim while `lamp.model = "bottom"`) | | | |
| Warmth, Drop, Fan half angle, Fan edge, Band height | `lamp.warmth`, `lamp.drop`, `lamp.half_angle`, `lamp.edge`, `lamp.band_height` | Slider each, schema ranges | Lamp, model |
| Glowing ink in shadow, Glow hysteresis | `ink.glow_in_shadow`, `ink.glow_hysteresis` | Toggle, Slider 1..1.25 | Lamp, model |

**Text** - lede "Typeface, size and the cursor."

| Label | Key | Control | Dims with |
|---|---|---|---|
| Font (artboard) | `font.family` | Select: installed fixed-pitch families (`NSFontManager`) plus the bundled Courier Prime; a family from the file that is not installed stays shown, marked "not installed" | |
| Size (artboard) | `font.size` | Slider 8..32 pt, step 0.5 (artboard; schema 4..96 via the value field) | |
| Line height (artboard) | `font.line_height` | Slider 0.8..2, step 0.05 (artboard; schema to 3 via the value field) | |
| Weight (artboard) | `font.weight` | Segmented Regular / Medium / Semibold / Bold | |
| Blinking cursor (artboard) | `cursor.blink` | Toggle | |
| *"Keyboard" (artboard)* | | | |
| Option key as Meta (artboard) | `input.option_as_meta` | Segmented Off / Left / Right / Both (Off writes `"none"`) | |
| *Sub-heading "Type details"* | | | |
| Letter spacing | `font.letter_spacing` | Slider -2..10 pt | |
| Ligatures | `font.ligatures` | Toggle | |
| Embolden | `font.embolden` | Slider 0..1 | |
| Bold text in bright colours | `font.bold_is_bright` | Toggle | |
| *Sub-heading "Cursor"* | | | |
| Cursor style | `cursor.skin` | Segmented Guide / Classic | |
| Blink speed | `cursor.blink_interval_ms` | Slider 100..5000 ms | Blinking cursor |
| Stop blinking after | `cursor.blink_timeout_s` | Number 0..86400 s (0 = never) | Blinking cursor |

**Sound** - lede "Typewriter keys while you type, and the bell."

Amended by `docs/specs/sound-pack.md` section 3 (D170).

| Label | Key | Control | Dims with |
|---|---|---|---|
| Typewriter sounds (artboard) | `sound.enabled` | Toggle | |
| Volume (artboard) | `sound.volume` | Slider 0..1 shown as % | Typewriter sounds |
| Mute during Secure Keyboard Entry (artboard) | `sound.mute_on_secure_input` | Toggle | Typewriter sounds |
| Try it (artboard) | none | Button "Play sample": plays one short line of key, space and return sounds at the shown volume through the existing audio engine; disabled while `sound.enabled` is off (D163) | Typewriter sounds |
| Landing ticks when letters fall | `effects.sound` | Toggle (row exists only while `effects.sound` is in `schema::FIELDS`, as for `effects.enabled`) | Typewriter sounds |
| *"Bell" (artboard)* | | | |
| Bell sound (artboard) | `bell.audio` | Toggle | |
| Flash the sheet (artboard) | `bell.visual` | Toggle | |
| Bell strength (artboard) | `bell.strength` | Segmented Soft / Medium / Strong | |

**Hotkey window** - lede "A sheet that slides down over any app."

| Label | Key | Control | Dims with |
|---|---|---|---|
| Hotkey window (artboard) | `hotkey_window.enabled` | Toggle, hint "Off by default: the key may clash with other apps" | |
| Shortcut (artboard) | `hotkey_window.key` | Shortcut recorder | Hotkey window |
| Height (artboard) | `hotkey_window.height` | Slider 10..100% (0.1..1), step 5% | Hotkey window |
| Hide when another app is active (artboard) | `hotkey_window.hide_on_blur` | Toggle | Hotkey window |
| Profile | `hotkey_window.profile` | Select (`default`, then names of `[profiles.*]`) | Hotkey window |

**Advanced** - lede "Paste safety, clipboard access and memory."

| Label | Key | Control | Dims with |
|---|---|---|---|
| Confirm multi-line paste (artboard) | `paste.confirm_multiline` | Toggle | |
| Confirm paste with control characters (artboard) | `paste.confirm_control_chars` | Toggle | |
| *"Clipboard and images" (artboard)* | | | |
| Let programs copy to the clipboard (artboard) | `clipboard.osc52_write` | Toggle | |
| Let programs read the clipboard (artboard) | `clipboard.osc52_read` | Toggle, hint "Off is safer" | |
| Inline images (artboard) | `images.enabled` | Toggle | |
| Scrollback (artboard) | `scrollback.lines` | Slider 1000..100000, step 1000 (artboard; schema 0..1000000 via the value field) | |
| Clipboard size limit | `clipboard.osc52_max_bytes` | Number 0..786432 | Let programs copy |
| Kitty file transfer | `images.kitty_file_transfer` | Toggle, hint "Lets programs ask Inkterm to read local files (SEC-5)"; turning it **on** first shows a confirmation sheet (FR-SET-7), turning it off does not | Inline images |
| Image pixels, image dimension, image memory, sixel colours | `images.max_pixels`, `images.max_dimension`, `images.memory_limit_mb`, `images.sixel_color_registers` | Number each, schema ranges | Inline images |
| *Sub-heading "Links and selection"* | | | |
| Clickable link schemes | `links.schemes` | Text, comma-separated; each item must match the URI scheme syntax `ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )` | |
| Detect URLs in text | `links.detect_urls` | Toggle | |
| Word separators | `selection.word_separators` | Text | |
| *Sub-heading "Shell integration"* | | | |
| Inject shell integration | `shell_integration.inject` | Toggle, hint "Zsh and bash started as interactive or login shells; new shells only" | |
| Vim colours when you have no vimrc | `shell_integration.editor_defaults` | Toggle, hint "Highlights code in vim; your own vimrc always wins; new shells only", dimmed while `shell_integration.inject` is off | D-VIM-6 (docs/specs/vim-defaults.md) |
| Prompt marks | `shell_integration.prompt_marks` | Toggle | |
| Notify when a command takes longer than | `shell_integration.notify_after_s` | Number 0..86400 s | |
| Show a mark when a command finishes | `effects.result_mark` | Toggle, hint "Needs shell integration" (result-mark annex FR-MARK-7, D205) | |
| *Sub-heading "Config file"* | | | |
| Keybindings, profiles, palette, clear-fall physics | `[keybindings]`, `[profiles.*]`, `colors.palette`, `effects.gravity` .. `effects.max_glyphs` (the `effects` keys only once they are in `schema::FIELDS`) | **File only**: one row with the button "Open config file" | |

A unit test (2) enumerates `schema::FIELDS` and fails when a key has neither a row nor a file-only
entry, so a new config key cannot be forgotten. The UI is built from one row table (key, label,
control, range, segment values, dims-with); the test reads that same table, not a copy.

**Shortcut recorder** (`hotkey_window.key`): Carbon `RegisterEventHotKey` consumes a registered
chord before any local `NSEvent` monitor sees it, so the app suspends the hotkey registration
while the recorder is recording and restores it when recording ends (record, cancel or the
window losing key). A key event is mapped from its physical key code to the chord name by a new
key-code-to-`ChordKey` function, the inverse of `hotkey.rs` `char_codes` / `named_code` (commit
7b71b4e), so the recorded name is layout independent. Test: for every chord the recorder can
produce, `named_code` / `char_codes` of the result contains the recorded key code (round trip),
including ISO 0x0A for grave. Esc cancels recording
(keeps the old chord); Delete clears the field without writing. A chord MUST include Ctrl,
Option or Cmd; a bare key or Shift-only chord is refused with an inline message. A chord that is
also bound in `[keybindings]` is accepted and written, with a conflict warning under the row
naming the bound action.

### FR-SET-3 Writing the file (D156, D157)

- **Format preservation:** edits use `toml_edit` (`DocumentMut`). The file is parsed, the one
  changed key is set in place and the document is serialised back: comments, blank lines, key
  order, table order, quoting style and the user's unknown keys stay as they were. When a key
  already exists, its value is replaced **keeping the value's decor** (the whitespace before it
  and the trailing comment on its line). A new key is inserted **in the form its table already
  has in the file**: at the end of a `[table]` header table; inside an existing inline table
  (`window = { columns = 100 }`) as a new inline entry; as a dotted key next to the existing
  dotted keys (`lamp.bottom.tilt = 5` beside `lamp.bottom.edge = 8`). Only a table that does not
  exist in any form is appended at the end of the file as `[table]` (sub-tables as
  `[lamp.bottom]`). Commented-out template lines (`# vignette = 0.55`) are left untouched.
  Removing a key ("Default") removes its line with its own trailing comment only; the
  template's leading doc comment above the key (the comment lines `template.rs:114` emits before
  each key) stays.
- **Dependency:** `toml_edit` becomes a direct dependency of `inkterm-config`, declared through
  `[workspace.dependencies]` like `toml = "=1.2.1"` (`Cargo.toml:39`, verified) and pinned
  `=0.25.19` (the version already in `Cargo.lock:2986`, today only reachable through an Android-only
  path, `num_enum` <- `android-activity`; verified with `cargo tree -i toml_edit --target all`),
  `default-features = false` plus `parse` and `display`; licence MIT OR Apache-2.0 and MSRV 1.85
  (verified by review). Recorded in `docs/STACK.md` (merge map, 4).
- **Before writing:** the target (after symlink resolution) is checked with `lstat` / `fstat`.
  The window does not write when the target:
  - lacks owner write permission (`st_mode & 0200 == 0`; `rename` would otherwise replace a 0400
    or 0444 file whenever the directory is writable),
  - has the `uchg` or `schg` flag,
  - is not a regular file,
  - is larger than `MAX_CONFIG_BYTES` (`crates/inkterm-config/src/parse.rs:104`, 1 MiB, verified),
  - has `st_nlink > 1` (a rename would split the hard link),
  - or is not owned by the current uid, or its directory is not owned by the current uid.

  In these cases all controls are disabled, a banner at the top of the window gives the reason,
  and it offers **Open config file**. A directory that is not writable (the temporary file cannot
  be created) shows its `EACCES` error the same way.
- **Atomic write:** the new text is written to a temporary file in the **same directory** as the
  target (`.inkterm.toml.<random>`, `O_CREAT | O_EXCL | O_CLOEXEC`, mode **0600**), `fsync`ed,
  then `rename`d over the target, then the directory is `fsync`ed. A crash leaves either the old
  or the new file, never a partial one; a failed write removes the temporary file and leaves the
  target untouched.
- **Symlinks:** when the config path is a symlink (dotfile managers), the link is resolved and
  the temporary file and rename happen in the **target's** directory, so the link survives.
- **Mode:** the written file is 0600 (it may tighten a 0644 file, never loosens one).
- **Missing file:** the window shows the defaults; the first change creates the fully commented
  default file (`create_default_file`, `crates/inkterm-config/src/path.rs:39`, mode 0600,
  verified) and then applies the change to it.
- **Unparseable file:** two cases.
  - (a) **TOML syntax error** (the text is not TOML): the window writes nothing. It shows the
    parse diagnostic (file, line, message) at the top of every section, disables all controls
    and offers **Open config file**. It never overwrites a file it cannot parse.
  - (b) **Schema error with valid TOML** (a wrong type or unknown enum value for a key): rows
    show the last good config; the row of each bad key shows its diagnostic under the key line.
    Only edits to a bad key are allowed (setting it to a valid value fixes the file); every other
    control is disabled until the file loads without errors.
- **External edits:** before each write the file is read again. If its text differs from the
  text the window last read, the window re-parses the new text, applies only its own single-key
  change on top and refreshes every row from the result. Immediately before `rename` the target
  is `fstat`ed again; if `(dev, ino, size, mtime_ns)` changed since that re-read, the window
  rebuilds from the new text and tries again, at most 3 times, then shows "The config file is
  changing; try again" under the row and writes nothing. The window never writes back a whole
  stale document.
- **`--config PATH`:** the window edits the file the app was started with.
- **Profiles:** the window edits top-level tables only. Profile resolution always applies
  `[profiles.default]` first and then the profile named by `general.default_profile`
  (`crates/inkterm-config/src/profile.rs:110-117`, verified). A key overridden in
  `[profiles.default]` **or** in the profile named by `general.default_profile` is shown
  read-only with the line "Set in [profiles.<name>]" (the last profile that sets it) and an
  "Open config file" button (D159). Windows opened with `--profile` or through
  `hotkey_window.profile` may show other values; the window shows the base file value.

### FR-SET-4 Live apply (D158)

- Changes apply **at once**: every control change is written to the file and the app reloads it
  through the existing path (`load_file`, `crates/inkterm-config/src/parse.rs:74`, then
  `LiveConfig::apply`, `crates/inkterm-config/src/watch.rs:226`, verified). There is no Apply or
  Save button and no second in-memory config.
- **Latency:** after its own write the window asks the app to reload immediately, without the
  watcher's 200 ms debounce (`watch::DEBOUNCE`, verified). New API
  `ConfigWatcher::note_written(bytes)` sets the watcher's last-delivered bytes to the written
  text, so the watcher event caused by that write is recognised and skipped and the file is
  loaded once per write. The window's reload goes through
  `config_bridge::ConfigState::apply` (`crates/inkterm-app/src/config_bridge.rs:537`, verified)
  as a `UserEvent::ConfigReloaded`, so command-line flags (`Options::given`) and the config
  banner behave exactly as for a watcher reload.
- **Drags:** while a slider is dragged, writes are coalesced to at most one every 100 ms plus a
  final write on release.
- **Hotkey:** a new chord is registered by the existing hotkey code on reload; a registration
  failure shows the existing banner (FR-HK-2) and the recorder row shows the same message.
- **Two-way:** when the file changes from outside (an editor, `sed`, a dotfile sync), the
  watcher's reload also refreshes the open window's rows.
- **File value versus effective value:** rows always show the **file** value (except under a schema error, case (b) of FR-SET-5, where they show the last good config). When the
  effective value differs, a small note appears under the row:
  - "Overridden on the command line" for a key given on the command line (`Options::given`,
    `crates/inkterm-app/src/config_bridge.rs:5-7`, verified by review);
  - "Changed in this window (Cmd+L)" for a lamp or theme key changed at run time in the last key
    terminal window (`App::target_win`, `app.rs:560`; the note follows that window while Settings
    is key) by Cmd+L, Cmd+Shift+L or the lamp step shortcuts (Cmd+Option+[ / ] and the others in
    SPEC 6; per-window overrides, `crates/inkterm-app/src/act/view.rs:15-155`, verified by
    review);
  - "Increase Contrast is on" where SPEC 3.11 replaces the value while the system setting is on.

  A Settings write to `lamp.*`, `lamp.bottom.*`, `lamp.enabled` or `appearance.theme` clears
  that key's run-time override in **every** window through a new explicit call
  (`Win::clear_runtime_override(key)`), even when the file value does not change; the old/new
  `Options` diff in `crates/inkterm-app/src/win/config.rs:131-190` alone does not do this (it
  resets only on a changed value, and Cmd+L's `lamp_enabled` only on a `lamp`, `theme` or
  `follow_system` change). So the written value is what every window shows afterwards
  (`set_effective_value_notes` covers writing the unchanged value back).
  Those shortcuts otherwise keep their current behaviour and do not write the file.

### FR-SET-5 Validation and errors (D161)

- Controls offer only valid values (enums, toggles, swatches, colour wells). Typed numbers are
  checked against the schema range with the same rule as the file (SPEC 7: clamped with a
  warning): the clamped value is written and the row shows the warning text under the key line.
  An invalid number (not a number) is not written; the field returns to the last good value.
- Text rows (`links.schemes`, `selection.word_separators`, `font.family`) are validated before
  writing: link schemes by the URI scheme syntax above, word separators as any printable string
  without control characters, the font family as a family the font manager knows or the bundled
  one.
- After each write the reload result is shown in the window: `Severity::Warning` diagnostics of
  the edited key appear under its row, `Severity::Error` (which should not happen after
  validation) appears at the top of the window with a **Revert** button that writes back the text
  the window replaced (kept in memory for the last write only). Diagnostic texts are the existing
  `Diagnostic` messages (`crates/inkterm-config/src/diag.rs:18`, verified), never new wording for
  the same error. The in-window banner of the terminal windows shows them as today (FR-CFG-1).

### FR-SET-6 Menu and shortcuts (D160)

- Inkterm > **Settings...** (Cmd+,), action `open_settings` (`crates/inkterm-config/src/keys.rs:335`
  and `:421`, verified), now opens the Settings window. Its action description becomes "Open the
  Settings window".
- New action **`open_config_file`** ("Open the config file in the default editor"; no default
  chord, bindable): the old FR-CFG-3 behaviour (creates the commented default file when missing,
  opens it with the default editor). The footer button "Open config file" and the file-only rows
  run it.
- The quick bar's "open config" icon (3.9) opens the Settings window.
- `inkterm --print-default-config` is unchanged.
- FR-CFG-3 is reworded to: "Menu Settings... (Cmd+,) opens the Settings window
  (`docs/specs/settings-window.md`); Open config file opens the file in the default editor,
  creating a fully commented default file if none exists."

### FR-SET-7 Security (D162)

- **No new privileges:** no entitlement, no new Info.plist usage description, no Accessibility or
  Input Monitoring permission (the shortcut recorder reads keys only from its own view while it
  is first responder, with a local `NSEvent` monitor scoped to the Settings window; no global
  event tap; the app's own Carbon hotkey registration is suspended while recording, FR-SET-2),
  hardened runtime unchanged (D125).
- **No network and no web content:** no WebKit (`WKWebView`, `WebView`) and no URL loading;
  `just net-guard` (D138) gains the source grep `WKWebView|NSURLRequest|NSURLSession` and adds
  `objc2-web-kit` to its `net_crates` list, and the dist check asserts `otool -L` of the binary
  lists no `WebKit.framework`.
- **File safety:** 0600, the pre-write checks (owner write bit, `uchg` / `schg`, regular file,
  size, link count, same-uid ownership), atomic rename in the target directory, `fstat` re-check
  before rename, symlink resolved (FR-SET-3). The window writes only the config file and its temporary file.
- **Values are data:** strings are written through `toml_edit`'s escaping, never by string
  concatenation; a font family name or a scheme cannot inject TOML.
- **Security-relevant toggles** (`clipboard.osc52_read`, `images.kitty_file_transfer`,
  `paste.confirm_*`, `links.schemes`) carry a hint saying what they allow. Turning
  `images.kitty_file_transfer` **on** shows a confirmation sheet first ("Programs running in
  Inkterm will be able to ask it to read local files by path and send their contents into the
  terminal (SEC-5). Turn on?" with Turn On / Cancel, Cancel the default); Cancel writes nothing.
  Turning it off, and every other toggle, needs no confirmation (the file can be edited the same
  way).
- **Logs:** writes are logged by outcome and key name only, never the value (`SEC-10`).

---

## 2. Tests (new suite T-SET)

| Test | What it asserts |
|---|---|
| `set_every_key_is_placed` | Reads the same row table the UI is built from. Every `schema::FIELDS` entry and `general.default_profile` maps to a row or to the file-only list; the `[effects]` keys and `sound.pack` are checked only when present in `FIELDS`; no row names a key the schema lacks; every slider range lies inside the key's schema range; every segmented row's written values equal its `Kind::Enum` `NAMES`. |
| `set_edit_keeps_comments_and_layout` | On the default template (`inkterm --print-default-config`) and on a hand-written file with odd spacing, inline comments, unknown keys and table order changes: setting each key type once changes exactly one line (`diff` of old and new text), the line's trailing comment stays. |
| `set_new_key_and_table` | A key missing from an existing table is appended to it; a key of an existing inline table (`window = {...}`) or dotted-key table is inserted in that form; a missing `[lamp.bottom]` is appended as a table; "Default" removes only that key's line and keeps the template's doc comment above it. |
| `set_value_format` | Floats are written as the shortest decimal of the stepped value (no `0.10000000149`); integer kinds as integers; a Display P3 colour from the colour panel is written as its sRGB `#RRGGBB`. |
| `set_atomic_write` | Temporary file in the target directory with mode 0600 and `O_EXCL`; a simulated failure before rename leaves the target byte-identical and no temporary file; the result file is 0600. |
| `set_symlink_kept` | With the config path a symlink to another directory: the link still points to the target, the target holds the new text. |
| `set_refuses_foreign_owner_and_bad_file` | A TOML syntax error is never written (window state: disabled, diagnostic shown); a schema error leaves only the bad key editable; a file not owned by the uid, a 0400 / 0444 file, a `uchg` file, a non-regular file, a file over `MAX_CONFIG_BYTES` and a file with `st_nlink > 1` are never written (controls disabled, banner with the reason and Open config file); a non-writable directory shows the `EACCES` error the same way (cases the test cannot create, such as a foreign owner or `schg`, are unit tests with an injected `stat`). |
| `set_rebases_external_edit` | The file changes on disk between the window's read and its write: the external change and the window's key are both in the result. With a change injected between the re-read and the rename, the `fstat` re-check rebuilds from the new text; a file that keeps changing gives up after 3 tries with "The config file is changing; try again" and writes nothing. |
| `set_live_reload_once` | A write through the window model produces exactly one `load_file` and one `UserEvent::ConfigReloaded` through `ConfigState::apply`; `ConfigWatcher::note_written` makes the watcher skip that write's event; command-line flags still win after the reload; an external write is picked up by the watcher and refreshes the rows. |
| `set_drag_coalescing` | With a fake clock, a slider drag of many steps writes at most one value per 100 ms plus one final write on release. |
| `set_effective_value_notes` | Rows show the file value; a key in `Options::given` shows "Overridden on the command line"; a per-window Cmd+L lamp override shows "Changed in this window (Cmd+L)"; a Settings write to that lamp key clears the per-window override in all windows. |
| `set_shortcut_recorder` | Unit: key code to chord name through the shared physical-key table (ANSI and a non-Latin layout give the same name); Esc cancels, Delete clears; a chord without Ctrl, Option or Cmd is refused; a chord bound in `[keybindings]` shows the conflict warning; the hotkey registration is suspended while recording and restored after. |
| `set_kitty_transfer_confirm` | Turning `images.kitty_file_transfer` on shows the confirmation sheet and writes only after Turn On; Cancel writes nothing; turning it off writes at once. |
| `set_validation` | Out-of-range typed numbers are clamped and show the existing warning text; a non-number is not written; invalid link schemes are refused; `Severity::Error` after a write offers Revert, which restores the previous text. |
| `set_profile_override_read_only` | A key overridden in `[profiles.default]`, and (separately) a key overridden in the profile named by `general.default_profile` (e.g. `"work"`), is shown read-only with "Set in [profiles.<name>]" and never written. |
| `set_menu_and_actions` | `open_settings` opens (or fronts) the one window; opening it while the hotkey panel is key hides the panel first; `open_config_file` runs the old open-file path; Cmd+, is the default chord of `open_settings`; with Settings key (`KeyWindow::Settings`) Cmd+W sends `performClose:` to it and Cmd+] / Cmd+[ change its section without reaching a terminal; `--list-actions` snapshot updated. |
| `set_no_webkit` | `just net-guard` greps (`WKWebView`, `NSURLRequest`, `NSURLSession`; `objc2-web-kit` in `net_crates`) pass; `otool -L` on the release binary lists no WebKit (dist check). |
| `set_offscreen_window_writes_file` | The real Settings view in an offscreen `NSWindow` on a temp config file: toggling an `NSSwitch` and moving an `NSSlider` via `sendAction` each change the file by exactly one line and fire `ConfigReloaded` once; every control has a non-empty `accessibilityLabel` equal to its row label (swatch chips their colour names). |
| `set_render_sections` (offscreen) | A debug-only `inkterm --render-settings DIR` (built like D121's `--render-ipc-dialog`: the same view code, drawn with `cacheDisplayInRect` to PNG, no window shown) writes one PNG per section; goldens for regression; the coordinator compares them against the artboard before the owner sees them. Contrast of every text colour pair of enabled rows >= 4.5:1, of dimmed rows >= 3:1. |
| Manual (T-APP row) | Change a slider while a terminal window is visible: the change shows within one frame of release; edit the file in an editor while the window is open: rows refresh; record a new hotkey; VoiceOver reads row labels. |

---

## 3. Decisions (rows for `docs/DEVIATIONS.md`)

| D | SPEC ref | Decision | Reason | Status |
|---|---|---|---|---|
| D154 | FR-SET-1, Q1 | Native AppKit Settings window (objc2-app-kit), one per app, 920 x 660 pt, seven sections in the artboard order, paper look in both appearances (window appearance Aqua, vibrancy off; 4.5:1 contrast, 3:1 for dimmed rows), Courier Prime for titles and key lines, system font for body text; footer shows the actual config path; new `KeyWindow::Settings` so Cmd+W closes it and Cmd+[ / ] stay in it; opening from the hotkey panel hides the panel first; `isReleasedWhenClosed = false`, no custom animations; no web view, no winit window. | Owner approved the artboard; native controls give keyboard access and accessibility; IBM Plex Sans is the mock-up's stand-in and would be a new bundled font. | Accepted: owner approved the design (relayed 2026-11-19); details builder decision |
| D155 | FR-SET-2, 7 | Every config key has a row or is file only (keybindings, profiles, palette, clear-fall physics); artboard rows first, the rest under sub-headings; slider ranges are the schema ranges unless the artboard's range is narrower and inside them; the schema wins otherwise. Floats written as the shortest decimal, colours as sRGB `#RRGGBB`; profile selects include `default`; image rows stay in the window (SPEC 7 note reworded); the shortcut recorder suspends the Carbon hotkey while recording and uses the shared physical-key table. | "Map every key" without inventing ranges; the file remains complete. | Accepted: builder decision (2026-11-19) |
| D156 | FR-SET-3, 5.1 | Edits through `toml_edit` `DocumentMut`, keeping value decor; new keys inserted in the table's existing form (header, inline or dotted); Default keeps the template doc comment; new direct dependency `toml_edit =0.25.19` via `[workspace.dependencies]` (already in `Cargo.lock`; MIT OR Apache-2.0, MSRV 1.85). | The user's comments and layout must survive; `toml` 1.2.1 (the current parser) does not round-trip a document. | Accepted: builder decision (2026-11-19) |
| D157 | FR-SET-3, SEC-10 | Atomic write (temp in the target directory, `O_EXCL`, 0600, `fsync`, rename, directory `fsync`); symlinks resolved; no write to a file that is foreign-owned, lacks the owner write bit, has `uchg` / `schg`, is not regular, exceeds `MAX_CONFIG_BYTES` or has `st_nlink > 1`; TOML syntax errors never written, schema errors allow only edits of the bad key; external edits re-based per key, with an `fstat` re-check before rename (3 tries). | Standard safe-save; dotfile symlinks must survive; the window must not destroy a file it cannot read. | Accepted: builder decision (2026-11-19) |
| D158 | FR-SET-4, FR-CFG-1 | Changes apply at once through the existing reload path (`ConfigState::apply`, `UserEvent::ConfigReloaded`); the window's own write triggers an immediate reload and `ConfigWatcher::note_written` makes the watcher skip that write; slider drags coalesced to 100 ms; rows show the file value with a note when the effective value differs (command line, per-window lamp override, Increase Contrast); a Settings write to a lamp key resets its per-window overrides in all windows. A Settings write to a lamp or theme key also clears that key's per-window run-time override in every window (`Win::clear_runtime_override`), even when the value is unchanged. | One source of truth (the file) without the 200 ms debounce lag on every control. | Accepted: builder decision (2026-11-19) |
| D159 | FR-SET-3, FR-CFG-2 | Keys overridden in `[profiles.default]` or in the profile named by `general.default_profile` are read-only in the window ("Set in [profiles.<name>]"); the window shows the base file value. | Writing the top-level key would have no visible effect and confuse. | Accepted: builder decision (2026-11-19) |
| D160 | FR-SET-6, FR-CFG-3, 6 | Cmd+, (`open_settings`) opens the window; new bindable action `open_config_file` (no default chord) keeps the old behaviour; the quick bar's config icon opens the window. | Owner request (relayed): the existing Settings item opens this window; the file stays one click away. | Accepted: owner request (relayed 2026-11-19); action name builder decision |
| D161 | FR-SET-5 | Validation with the existing schema rules and `Diagnostic` texts; clamped values written with an inline warning; Revert for the last write after an error. | One set of rules and messages for the file and the window. | Accepted: builder decision (2026-11-19) |
| D162 | FR-SET-7, SEC-7 | No new privileges or entitlements, a window-local key monitor for the recorder, no WebKit (net-guard grep `WKWebView`, `NSURLRequest`, `NSURLSession`, `objc2-web-kit` in `net_crates`, `otool -L` check), values only through `toml_edit` escaping, logs without values; turning `images.kitty_file_transfer` on needs a confirmation sheet (SEC-5). | The window must not widen the app's attack surface. | Accepted: builder decision (2026-11-19) |
| D163 | FR-SET-2 | "Play sample" is disabled while Typing sounds (`sound.enabled`) is off (dimmed with the row). | The artboard dims the row with the sounds toggle; a dimmed control that still plays would contradict it. (Separately, FR-SET-2: the `effects.*` rows exist only while those keys are in `schema::FIELDS`.) | Accepted: builder decision (2026-11-19) |
| D182 | FR-SET-1, FR-SET-2, FR-SET-7 | Settings window details (WP2): switches are a custom NSControl subclass drawn in the design colours (on: ember track #8a3c1c, off: #c7b2a3 with a 1 px inside border #806B5D so the off state reaches 3.55:1 on paper (WCAG 1.4.11; coordinator decision 2026-11-19), white knob) with accessibility role switch and value on/off, Space toggles, standard focus ring (NSSwitch has no tint API); segmented controls draw the selected segment in dark ink #2a2420 with paper text #f3e9df and keep the radio-group accessibility (coordinator decision 2026-11-19 after the capture check); the slider tint and selected sidebar item use the paper accent; captures are taken in the key-window (active) appearance; AppKit draws no `NSAlert` text offscreen, so the kitty confirmation capture shows the icon only and its texts are checked from a text dump; case (b) schema errors show per-row diagnostics and no top banner; `lamp.bottom.floor` shows 0 as its theme-default placeholder; the recorder refuses keypad Enter (the hotkey registry maps `enter` to the main Enter key, round-trip rule); dimmed rows use alpha 0.72 to meet 3:1; window 920x660 with frame autosave; the T-SET render check is a contrast unit test plus the offscreen render hook (`--render-settings DIR`), not a pixel golden; the real-window e2e (`tests/settings_e2e.rs`, `--settings-selftest`) needs a window-server session. | Platform limits and the least surprising choices; no change to approved behaviour. | Accepted: builder decision (2026-11-19) |

---

## 4. Merge map (where this goes in SPEC.md)

- 4.6: FR-CFG-3 reworded (FR-SET-6); new section "4.x Settings window" with FR-SET-1..FR-SET-7,
  numbered as the next free 4.x after clear-fall's 4.12 (4.13 only if clear-fall merges first).
- 4.11 FR-MENU-1: Inkterm menu "Settings..." opens the window.
- 5.1 / 5.2: `toml_edit` added to the stack; window code in `inkterm-app` (AppKit glue, `unsafe`
  only per SEC-13), the edit and write logic in `inkterm-config` (no AppKit, `forbid(unsafe_code)`
  kept).
- `docs/STACK.md`: new row `toml_edit =0.25.19` (MIT OR Apache-2.0, MSRV 1.85, via
  `[workspace.dependencies]`, features `parse` + `display`).
- 6: row "Settings (open config) Cmd+," becomes "Settings window Cmd+,"; new row
  `open_config_file` "Open the config file in the default editor", no default chord.
- 3.9: quick bar "open config" opens the Settings window.
- 7: the note "The limits and `kitty_file_transfer` are set in the config file only; there is no
  CLI flag for them" (`SPEC.md:1816-1817`) becomes "not settable on the command line; config file
  or Settings window only".
- 8: SEC-7 / SEC-10 notes of FR-SET-7 (net-guard grep and `net_crates` addition, SEC-5
  confirmation sheet).
- 10: suite T-SET.
- 14: Q1 row (`SPEC.md:2199`, default "TOML + quick bar") answered: "TOML + quick bar, plus a
  native Settings window that edits the same TOML file (D154)".
- `docs/MAP.md`: the new modules (Settings window in `inkterm-app`, the edit and write logic in
  `inkterm-config`).
- `--list-actions` snapshot: `open_config_file` added, `open_settings` description updated.
- `docs/DEVIATIONS.md`: rows D154..D163.
