# Night scheme of the lamp theme - specification draft

Status: **implemented (2026-11-23/24), owner-tested on a test build.** Separate annex, merged into
`SPEC.md` 3.3-3.11, 4.13 and 7 later (list in section 7). Decisions **D298..D315** (section 6),
written as they should appear in `docs/DEVIATIONS.md`.

**MERGE PENDING (do not forget):** the D298..D315 rows and the SPEC.md text are NOT yet in
`docs/DEVIATIONS.md` / `SPEC.md`, on purpose: the numbering check requires D1..Dn without gaps, and
D267..D297 (the cat decisions in a git stash and the sidebar spec) are still unmerged. When those
merge, add these rows in order after them and update the numbering note (coordinator, 2026-11-24).

Owner request (relayed by the coordinator, 2026-11-23, translated): "Keep this same theme but add
a colour change: the lamp should look like it scatters light into darkness; where the lamp does
not reach it is black, where the light falls it is dark grey."

Scope: **only colours change.** The lamp models (bottom, fan), the light field, falloff, floor
levels, vignette, carry, follow, fixture, ink styles, strike animation, letter fall, wanderer,
corner actors, result marks, shapes and layout are unchanged. The night scheme is a second
colour scheme of the `lamp` theme (SPEC 3.10); the existing look is the `paper` scheme.

Evidence marks: **(v)** verified in the tree at the cited `path:line`; **(c)** computed by the
writer with a Python replica of the bottom model (100x30 at 1x, cells 9x19 px, 28 pt title strip,
14 pt padding, fixture under column 50, default lamp; it reproduces the measured paper pool
`#E9C7B8` of `docs/STACK.md` "Mock match" as `#E9C7B7`); T-CONTRAST recomputes every (c) number
and is the authority; **(u)** unverified.

---

## 1. Mechanism (simplest robust)

1. **Config:** `appearance.scheme = "paper" | "night"` (default `paper`) and `paper.night_color`
   (optional colour). The scheme applies only while `appearance.theme = "lamp"`; with `daylight`
   it is ignored (D298, D313).
2. **Model:** `Look` gets `scheme: Scheme` and `night_paper_colour: Option<u32>`.
   `Look::effective()` (`crates/inkterm-render/src/model/look.rs:904-989` (v)) sets a new
   `EffectiveLook.night: bool` (= theme lamp and scheme night) and, when night, replaces
   `theme.paper` by the night albedo (1.2) and forces `glow = false`. Every consumer reads
   colours through two new accessors on `EffectiveLook`: `default_ink() -> Rgb` (`INK_BLACK` or
   `NIGHT_INK`) and `scheme() -> Scheme`.
3. **One shader flag**, no layout change: `Post.strike_n.w` (packed as `0.0` today,
   `crates/inkterm-render/src/gpu.rs:2202-2205` (v); WGSL comment "unused",
   `shaders/pass_b.wgsl:35` (v)) carries `night` (0/1).
4. **Paper response:** in night the paper (and washes and the lit chrome rectangles) is lit by
   `s(L) = L_s^2`; text ink, images, the cursor and the letter fall keep the linear `L_s`. This is
   the whole "light into darkness" effect: it maps the same light field to dark grey under the
   lamp and near-black outside it, while the text stays lit linearly and readable. The light
   field itself is unchanged.
5. **Ink composite: no change.** Pass B already draws ink as an *over* composite with lit ink,
   `paper * (1 - a) + ink.rgb * lit` (`shaders/pass_b.wgsl:465` (v); `ink.rgb` is premultiplied
   by pass A, `shaders/pass_a.wgsl:56-62` (v)), not a multiply, so light ink on dark paper works
   as is. No additive flip is needed.
6. **Emissive ink is not used in night** (D307): emissive ink is unlit with a fixed luminance
   (`pass_b.wgsl:113-140, 461-463` (v)); using it for all text would make the text ignore the
   lamp and give *lower* contrast in the pool than in the corners. Lit light ink is simpler (no
   ink-state switching, no hysteresis) and keeps the lamp on the text.
7. **Palette:** a night ink palette (16 colours, default ink) and night tone-mapping constants in
   `crates/inkterm-render/src/model/palette.rs`; `map_fg`, `map_bg`, `map_cell`
   (`palette.rs:115-176` (v)) take a `Scheme` argument.

### 1.1 Constants (sRGB; linear conversion as `model::color::hex`)

| Name | Paper scheme (today) | Night | Rule / note |
|---|---|---|---|
| Paper key | `paper.color`, default theme `#EADBD0` (`look.rs:23` (v)) | `paper.night_color`, default **`#3A3A3A`** (`NIGHT_PAPER`) | the lit-centre grey (D302) |
| Paper albedo used by pass B | `#EADBD0` | `night_color / Y(light_colour)` (linear, per channel; `light_colour` = `eff.light_colour`) | at `L = 1` the lit paper has the luminance of `night_color`; lamp off: albedo = `night_color` |
| Paper light | `L_s` | `L_s^2` | D307 |
| Dim-paper tint (3.3.2) | on (bottom model) | **off** (`bottom.w = 0`, `InkLuma.tint = 0`) | keeps the greys neutral |
| Desk | `#0F0B0A` | `#0F0B0A` (unchanged) | desk spill uses the night albedo, so it is negligible |
| Lamp colour | `lamp.bottom.colour` `#F9E3DD` / `warmth` | unchanged | it warms the grey slightly |
| Fixture body / dots | `#1B1411` / `#F2A33A` | unchanged | dots stay emissive |
| Vignette | theme default 0.55 | 0.55 (unchanged) | |
| Paper texture | +-2.5% fibre, +-1% grain, multiplicative | unchanged | invisible below about L 0.5 (section 4) |
| Default ink | `#1A1210` (= index 0) | **`#F0E6D8`** (`NIGHT_INK`, separate from index 0) | |
| Emissive ink | `#CDB9A6` (fan model only) | not drawn (`glow = false`) | D307 |
| Selection | `#E8B45A` at 38% (multiply wash) | **`#8C6A2E`** at 38% (over wash) | `colors.selection` still overrides |
| Search match / current | `#E8B45A` 30% / 60% (capped 55%), 1 px ink outline | `#8C6A2E` 30% / 55%, 1 px outline in `NIGHT_INK` | |
| Link hover underline, IME, cursor | `INK_BLACK` | `NIGHT_INK` | `colors.cursor` still overrides |
| Tab pills (lit, x local paper) | active 0.85, hover 0.88, inactive 0.92 (`chrome.rs:176-184` (v)) | active **2.0**, hover **1.75**, inactive **1.5** | lifted (lighter) pills; inactive labels stay 60% |
| Floating pill / raised (`PILL_BG`, `PILL_RAISED`, `chrome.rs:14-16` (v)) | `#1E1815` / `#2E2520` | **`#34302C`** / **`#45403B`** | on near-black `#1E1815` is 1.14:1 (c) |
| Pill text `CREAM`, `AMBER`, `RED`, banner error `#4A1F18` | as today | unchanged | cream on `#34302C` 9.47:1 (c) |
| Scrollbar | cream 35% | unchanged | |

Night ink palette (`NIGHT_INK_PALETTE`, replaces `INK_PALETTE`, `palette.rs:50-67` (v), when
night):

| Index | Name | Night ink | | Index | Name | Night ink |
|---|---|---|---|---|---|---|
| 0 | black | `#8E847C` | | 8 | bright black | `#A89E96` |
| 1 | red | `#FA9E8C` | | 9 | bright red | `#FFB6A8` |
| 2 | green | `#A6C886` | | 10 | bright green | `#BEDAA0` |
| 3 | yellow | `#E6C474` | | 11 | bright yellow | `#F2DA98` |
| 4 | blue | `#9CBAEE` | | 12 | bright blue | `#ABC6F0` |
| 5 | magenta | `#E2A2D2` | | 13 | bright magenta | `#E8B4DC` |
| 6 | cyan | `#84C8C8` | | 14 | bright cyan | `#A6DCDC` |
| 7 | white | `#CFC5B8` | | 15 | bright white | `#FAF4EA` |

"Black" maps to a dim warm grey (not invisible on the dark paper), "white" to light inks; this
mirrors the paper scheme's intent (3.6) for a dark page.

Tone mapping (`colors.mode = "ink"`, 3.6), night:

- 256-colour and truecolor **foregrounds**: hue kept, chroma x 0.90 (as today), OKLab
  `L_out = 0.76 + 0.22 * L_in` (paper: `0.18 + 0.34 * L_in`). 0.76 is about Y 0.44, i.e. about
  4.5:1 at the lamp centre (c).
- **Backgrounds**: hue kept, chroma x 0.6, `L_out = 0.30 + 0.25 * L_in` (paper:
  `0.62 + 0.30 * L_in`), applied as an *over* wash (2.3).
- **Contrast guard**: same 0.30 OKLab L threshold; the push direction is reversed: night pushes
  the foreground **lighter** first (`bl + 0.30`, if `<= 1.0`), else darker (`bl - 0.30`).
  (`palette.rs:164-172` (v) pushes darker first.)
- `colors.mode = "exact"`: colours as sent; default background = the night albedo
  (`night_color` before the `1 / Y(light)` factor), default foreground = `NIGHT_INK`.
- `colors.foreground/background/palette` overrides apply in both schemes unchanged (user's
  explicit colours).

### 1.2 Paper colour and falloff (`paper.night_color`)

- `paper.color` applies to the **paper scheme and the daylight theme** only (it already applies to
  both themes today: `crates/inkterm-app/src/config_bridge.rs:753-770` (v) test
  `paper_colour_reaches_the_look_for_both_themes`). `paper.night_color` applies to the **night
  scheme only** (D302).
- `paper.night_color` is the **lit-centre grey**: the paper's colour at `L = 1` under the lamp
  (luminance exact, hue tinted by the lamp colour). The falloff is a **scale, not a blend**: the
  lit paper is `albedo * light_colour * L_s^2`, so it goes toward black (no separate unlit
  colour) with the existing field. The squared response is what makes the unlit area black.
- Resulting paper, default `#3A3A3A`, cursor and fixture at column 50 (c):

| Place | `L` (c) | Night paper | Y | Paper scheme there |
|---|---|---|---|---|
| Lamp centre (cell 50,29, above the fixture) | 1.044 | `#423B39` | 0.046 | `#E9C7B7` |
| Pool (cell 50,24) | 1.120 | `#47403E` | 0.053 | |
| Mid falloff (cell 25,10) | 0.704 | `#2C2725` | 0.021 | |
| Top centre (cell 50,0) | 0.580 | `#231F1E` | 0.014 | |
| Top-left corner (cell 0,0) | 0.245 | `#0A0808` | 0.0025 | `#7D6657` |
| Low-left corner (cell 0,29) | 0.099 | `#020101` | 0.0004 | |

  With the plain linear response (`L` instead of `L^2`) the top corners would be `#231F1E`, not
  near-black; that is why the paper response is squared.
- **Validation (D305):** any colour is accepted as is, also a light one (the owner may want it).
  Text contrast is then not guaranteed; the row hint says so (section 4). No warning banner.

---

## 2. Every colour consumer and its night rule

### 2.1 Pass B (`shaders/pass_b.wgsl`) - the only shader with real changes

Exact edits inside `fs_main` (line numbers (v)):

1. `:399-400` after `let ls = floored(light_s);` add
   `let night = u.strike_n.w > 0.5;` `let lp = select(ls, ls * ls, night);`
   `let lit_p = u.light_col.rgb * lp;` and keep `lit = u.light_col.rgb * ls;` (ink light).
2. `:415-421` tint: no shader change; the host packs `bottom.w = 0` in night
   (`gpu.rs:2210` (v): `if eff.bottom && !eff.night { 1.0 } else { 0.0 }`).
3. `:423-428` image below the text: `albedo = albedo * (1.0 - im.a) + im.rgb * tint * k_img`,
   `k_img = select(1.0, 1.0 / max(ls, 1e-3), night)`; after step 5 the image is therefore lit
   by the linear `ls` like ink (2.6).
4. `:429-430` wash: night uses an over composite,
   `albedo = albedo * (1.0 - WASH_STRENGTH * wash.a) + WASH_STRENGTH * wash.rgb`
   (wash is premultiplied, `pass_a.wgsl:58-61` (v)); paper keeps the multiply.
5. `:431` `var paper = albedo * lit_p;`
6. `:432-444` figures: unchanged (unlit). `:446-467` ink: unchanged (`ink.rgb * lit`, linear);
   the emissive branch is never taken (`glow.w = 0`). `:468-472` image above the text: unchanged
   (`im.rgb * lit * tint`, linear; tint is 1 in night).
7. Desk (`:386-393`), type-guide dots (`:477-485`), fixture (`:489-505`, `fs_fixture`),
   `finish` / dither (`:332-349`): unchanged.

Functions that change: **`fs_main` only**. `lamp_f`, `lamp_f_bottom`, `lamp_light`, `vignette`,
`floored`, `paper_texture`, `emissive_for`, `finish_with` are unchanged.

### 2.2 Other shaders

- `shaders/fall.wgsl` (letter fall): glyphs are lit like ink (`rgb * lit`, linear), unchanged. The
  alpha fit over the bare paper (`let paper = u.paper.rgb * lit;`, `:86` (v)) becomes
  `u.paper.rgb * lit * select(1.0, l, night)` with `l = floored(lamp_light(px, dim) * vignette(px))`
  (the same `L^2` as the sheet). Comment "dark ink on paper" updated.
- `shaders/chrome.wgsl` `fs_chrome` (`:58-62` (v)): lit **rectangles** (`misc.x < 0.5`) in night
  get the extra factor `l` (`colour * light_col * l * l`), lit **glyphs** stay linear. Unlit chrome
  unchanged.
- `pass_a.wgsl`, `ink_common.wgsl`, `image.wgsl`, `stroke.wgsl`: unchanged (colours arrive as
  instance data; images stay premultiplied linear).

### 2.3 Washes, selection, search, cursor

- Cell backgrounds: night tone map (1.1) + over wash (2.1 step 4); the same path serves exact mode.
- Selection: `content.rs:955-980` (v) uses `SELECTION` / `SELECTION_ALPHA`; night uses
  `NIGHT_SELECTION = #8C6A2E` with the same alpha (38% over). Search marks (`:982-1010` (v)): same
  colour, 30% / 55%; outline and link underline in `eff.default_ink()` (replaces `INK_BLACK` at
  `content.rs:985` (v)). IME composition: `content.rs:1102` (v) likewise.
- Cursor: I-beam / block / underline / hollow in `cursor_colour.unwrap_or(eff.default_ink())`
  (`content.rs:1235` (v)); block cursor glyph knocked out to the (dark) paper: unchanged mechanism.
- Reverse video: solid ink block (light) with paper-coloured (dark) glyphs: unchanged mechanism.
- Box drawing / block / braille / powerline: ordinary ink instances, no change.

### 2.4 Ink-state map, contrast model, floors, gates

- `InkLuma` (`crates/inkterm-render/src/model/ink.rs:17-77` (v)): `for_default_fg` uses
  `eff.default_ink()`; `yp(lv)` returns `paper * lv * lv` in night (tint 0). `contrast_at` already
  uses the order-independent WCAG ratio (`color.rs:50-53` (v)), so it works for light ink.
  `best_state` / `next_state` with `glow_allowed = false` always return dark (= lit ink).
- `model::lamp` `LampField` and `light()` unchanged; the wanderer (L <= 0.25 check) and the
  corner actors are unaffected.
- **Night floor** (`gates_floor_for`, `look.rs:1007-1023` (v), assumes ink darker than paper):
  add `night_gates_floor(paper_lit_y, ink_lit_y, gates)`: the lowest `L` in `[0, 2]` (bisection,
  20 steps, on a monotone bracket found by a 0.01 scan) where
  `contrast(P L^2, I L) >= T1` and `contrast(P L^2, 0.90 I L + 0.10 P L^2) >= T2`, times 1.03.
  `P = Y(albedo * light_colour)`, `I = Y(NIGHT_INK * light_colour)`. Values (c): **strict 0.6911**,
  **midway 0.3059**; strict is above 0.6002 (D301). Contrast at the lamp peaks near `L = 1.0`
  (7.54:1 (c)) because the paper grows with `L^2`; the strict gate holds for `L` 0.67..1.50 (c);
  only `brightness` near its 1.6 maximum pushes the hottest point slightly below 7:1 (about
  6.8:1 at `L` 1.63 (c)) - accepted, T-CONTRAST runs at the defaults.
- **Gate sets:** night + bottom `"mock"` and night + fan model use `GateSet::NightRelaxed`: a
  measured regression floor `NIGHT_RELAXED_GATES` (worst cell minus 0.07, as `RELAXED_GATES`,
  `look.rs:896` (v)); expected worst about 2.0:1 at the low corner opposite the fixture (c).
  `"midway"` / `"strict"`: the 3.11 hard gates with the night floor. Plain mode, lamp off and
  Increase Contrast keep the "everywhere" column (7 / 4.5).

### 2.5 Chrome (app and render)

- Tab bar (`crates/inkterm-app/src/win/tabbar.rs:15-20, 103-109` (v), its own copy of the paper
  values): use `eff.theme.paper` encoded to sRGB and `eff.default_ink()`; pill factors from 1.1
  chosen by `eff.night` in `chrome::tab_bar` (`chrome.rs:166-185` (v)). Hairline: ink at 14%,
  unchanged (a faint light line).
- Title-bar strip: paper lit like the sheet (`L^2`); title text in the default ink, linear.
- Search pill, quick bar, banner, tip: `PILL_BG` / `PILL_RAISED` by scheme (1.1); text colours
  unchanged.
- Visual bell: unchanged final multiplier (+25%); in night it brightens only the pool visibly
  (section 4).
- **Settings window:** keeps its own paper look in both schemes (FR-SET-1,
  `crates/inkterm-app/src/settings/mod.rs:170-173` (v); palette `settings/logic.rs:14` (v)).
- **OSC 4/10/11/12 answers** (`crates/inkterm-app/src/win/mod.rs:878-893` (v), also a paper
  copy): night answers background = `night_color`, foreground and cursor = `NIGHT_INK`, so
  programs that probe the background (vim, delta, bat) pick their dark variants.

### 2.6 Images, figures, marks, actors, wanderer, letter fall, sidebar

- Images (kitty, iTerm2, sixel; below and above the text): lit by the linear `L_s` in night (2.1
  steps 3, 6), so pictures are not crushed by the squared paper; washes over them as for paper.
- Wanderer (white line art), Lottie result marks (own colours, D235/D236) and corner actors (grey
  tones, FR-LOT-3): unchanged, unlit, composited over the paper (`pass_b.wgsl:432-444` (v)). On
  night paper every mark shape lighter than the D236 dark-corner reference `#3A2E28` (Y 0.030)
  reads at least as well as in that column (>= 3.28:1); exact night numbers are recomputed by
  `mark_contrast` (u).
- Letter fall: 2.2.
- Fixture: unchanged; its body `#1B1411` on the pool paper measures 1.6:1 (c) (a dark object in
  dim light; the amber dots carry it).
- **Sidebar** (`docs/specs/sidebar.md`, not built; amended 2026-11-25 by sidebar D-SB-ag): the
  sidebar is part of the desk and uses **the scheme's desk/chrome colours** - the tab bar's
  colour set of the scheme (bar tone, `default_ink()` labels, `tab_factors(scheme)`,
  `pill_colours(scheme)`), lit - not a separate paper panel; status marks in the night palette
  at the bright indices red 9, green 10, blue 12, yellow 11 (sidebar D-SB-an, 2026-11-25; was
  red 1, green 2, blue 4, yellow 3), with a per-pixel luminance floor of 3:1 against the lit
  background; T-SB-CONTRAST adds the night column
  (labels >= 4.5:1 where a floor of at least 0.6002 exists); D296 applies unchanged (no AA
  guarantee without a floor of at least 0.6002).

---

## 3. Contrast (computed)

WCAG ratio in linear light; glyph pixel `Y = (1 - d) * Yp + d * Yi`; `Yp = Y(albedo * lamp) *
L^2`, `Yi = Y(ink * lamp) * L`; lamp `#F9E3DD` (Y 0.803); paper default `#3A3A3A`; no texture,
flicker 1, no floor (`"mock"`), `ink.darkness` 1.0 (outside the 3.11 definition, like today).
Columns: L 1.044 (centre), 0.704 (mid falloff), 0.245 (top-left), 0.099 (low-left); "Fresh 0.94",
"Seasoned 0.90" and "faint 0.6" at the centre; "L = 1 white" = lamp off / plain mode (paper =
`#3A3A3A`). All (c).

| Ink | Centre | Mid | Top-left | Low-left | Fresh 0.94 | Seasoned 0.90 | Faint 0.6 | Lamp off |
|---|---|---|---|---|---|---|---|---|
| default `#F0E6D8` | 7.54 | 7.11 | 3.96 | 2.26 | 7.15 | 6.88 | 4.92 | 9.22 |
| 0 `#8E847C` | 2.60 | 2.61 | 1.85 | 1.37 | 2.51 | 2.44 | 1.96 | 3.11 |
| 1 `#FA9E8C` | 4.80 | 4.61 | 2.79 | 1.77 | 4.57 | 4.42 | 3.28 | 5.60 |
| 2 `#A6C886` | 4.94 | 4.74 | 2.85 | 1.79 | 4.70 | 4.54 | 3.36 | 6.08 |
| 3 `#E6C474` | 5.64 | 5.38 | 3.15 | 1.92 | 5.37 | 5.18 | 3.79 | 6.78 |
| 4 `#9CBAEE` | 4.66 | 4.49 | 2.73 | 1.74 | 4.44 | 4.30 | 3.20 | 5.78 |
| 5 `#E2A2D2` | 4.71 | 4.53 | 2.75 | 1.75 | 4.48 | 4.33 | 3.22 | 5.60 |
| 6 `#84C8C8` | 4.80 | 4.61 | 2.79 | 1.77 | 4.57 | 4.42 | 3.28 | 6.00 |
| 7 `#CFC5B8` | 5.49 | 5.24 | 3.08 | 1.89 | 5.22 | 5.04 | 3.69 | 6.68 |
| 8 `#A89E96` | 3.59 | 3.51 | 2.27 | 1.55 | 3.43 | 3.33 | 2.55 | 4.33 |
| 9 `#FFB6A8` | 5.72 | 5.45 | 3.18 | 1.93 | 5.44 | 5.25 | 3.83 | 6.78 |
| 10 `#BEDAA0` | 6.03 | 5.74 | 3.32 | 1.99 | 5.73 | 5.53 | 4.02 | 7.43 |
| 11 `#F2DA98` | 6.82 | 6.46 | 3.66 | 2.13 | 6.47 | 6.24 | 4.49 | 8.26 |
| 12 `#ABC6F0` | 5.27 | 5.05 | 2.99 | 1.85 | 5.02 | 4.85 | 3.56 | 6.54 |
| 13 `#E8B4DC` | 5.41 | 5.17 | 3.05 | 1.88 | 5.15 | 4.97 | 3.65 | 6.50 |
| 14 `#A6DCDC` | 6.03 | 5.74 | 3.32 | 1.99 | 5.73 | 5.53 | 4.02 | 7.52 |
| 15 `#FAF4EA` | 8.48 | 7.97 | 4.37 | 2.43 | 8.03 | 7.73 | 5.49 | 10.40 |

- Default text: >= 7:1 in the lit area (L about 0.7..1.5); all colours 1..15 except 8 >= 4.4:1 at
  the centre; index 0 (2.6:1) and 8 (3.6:1) are the dim/secondary inks by design (their paper
  scheme counterparts are also the low-contrast entries).
- Selection `#8C6A2E` at 38% over the centre paper: wash `#674D34`, default text on it 5.41:1;
  focused search match at 55%: `#745331`, 4.81:1 (c).
- Tab bar at the top centre (L 0.58): active label 5.4:1, inactive 60% label 3.96:1, pill vs bar
  1.22 / 1.11 (c). Activity dot (palette 3) 4.65:1, bell dot (palette 1) 3.91:1 on the inactive pill (c).
- **Near-black corners:** the top corners render about `#0A0808` and the bottom corners
  `#020101`; default text there is about 4.0:1 (top) and 2.3:1 (bottom). Under the no-floor
  levels (`"mock"`, `"midway"` where its floor is below 0.6002, fan model) the dark corners are
  **not guaranteed AA**, the same owner-accepted trade as D296; with `"strict"` (night floor
  0.6911) and in uniform light (lamp off, plain mode) the 3.11 gates hold everywhere (D301).

---

## 4. Configuration, CLI, Settings

- **Schema** (`crates/inkterm-config/src/schema.rs`): `config_enum! Scheme default Paper { Paper =
  "paper", Night = "night" }` next to `Theme` (`:293-300` (v)); `Appearance.scheme: Scheme`
  (`:478-487` (v)); `Paper.night_color: Option<Color>` (`:596-600` (v)); `field!` rows next to
  `appearance.theme` (`:1250` (v)) and `paper.color` (`:1307` (v)):
  `"Colour scheme of the lamp theme: paper (light paper, dark ink) or night (dark grey under the
  lamp, black outside it, light ink); ignored in daylight."` and `"Night scheme: the paper's grey
  where the lamp is brightest (default #3A3A3A); it falls off toward black. Any colour is
  accepted; text contrast is guaranteed only for dark greys."`. Default-file snapshot
  (`crates/inkterm-config/src/snapshots/inkterm_config__tests__default_file_snapshot.snap`) is
  regenerated.
- **Bridge** (`crates/inkterm-app/src/config_bridge.rs:48-54, 131, 225` (v)): `Tuning` gets
  `night_paper_colour`, read like `paper_colour` (the `paper.color` path a Haiku agent is wiring
  now; the night work extends the same `Tuning` / `apply_look` path), and `Options.scheme` from
  `appearance.scheme` unless `--scheme` is given (same `given(..)` pattern as `--theme`).
- **CLI** (`crates/inkterm-app/src/cli.rs:171-172, 378, 464` (v) has `--theme`): add
  `--scheme paper|night` ("colour scheme of the lamp theme (default paper)"), mapped to
  `appearance.scheme` in the flag-to-key table (`config_bridge.rs:620` (v)).
- **Live apply:** the scheme rides the reload path of `appearance.theme` (FR-SET-4, D158;
  `win/config.rs:218-233` (v) builds the window look from the file), so it applies at once to every
  pane and window (every window reloads the same file; the hotkey window too). Changing it
  invalidates all rows (`Content::set_look` compares the whole `EffectiveLook`,
  `content.rs:392-400` (v)) and crossfades nothing (an instant colour change, like the theme
  switch). No shortcut and no menu item in v1.
- **Settings rows** (`crates/inkterm-config/src/rows.rs`):
  - "Scheme" `appearance.scheme`, `Segmented(&[("Paper", "paper"), ("Night", "night")])`,
    Appearance, directly below "Theme" (`:392-397` (v)); dimmed while the theme is daylight via a
    new `Dep::LampTheme`.
  - The colour row (`:432-438` (v), group "Paper and ink") edits the **active scheme's key**: a
    new row field `alt: Option<(&'static str, &'static str)>` = `("paper.night_color", "Night
    paper")` and a resolver `active_key(row, cfg)` that returns the alt key and label when the
    theme is lamp and the scheme night, else `("paper.color", "Paper colour")`. Labels:
    **"Paper colour"** (paper scheme, daylight) and **"Night paper"** (night). Hints: "Sheet
    colour of this theme." / "Grey where the lamp is brightest; it falls off toward black.
    Light colours are accepted, but text contrast is then not guaranteed." Writes and the
    Default button (which removes the key) act on the resolved key only. While the other scheme
    is active its key is not shown and not touched; when the scheme changes (row, file reload),
    the row rebinds on the same refresh: label, hint, well colour (the key's value or its
    default: the theme paper `#EADBD0` / `#EFE6D6`, or `#3A3A3A`) and the Default button state. The
    `optional` list test (`rows.rs:1186-1197` (v)) adds `paper.night_color`.
  - **Swatch border (D304):** a colour well (`settings/build.rs:803-809` (v), `NSColorWell`) gets a
    1 pt border in `SWITCH_OFF_BORDER` `#806B5D` (`settings/widgets.rs:27` (v); already asserted
    >= 3:1 on the Settings paper, `settings/logic.rs:422` (v)) whenever the WCAG contrast between
    the well's colour and the Settings paper `#E6D6C9` (`logic.rs:14` (v)) is below **1.5:1**;
    recomputed on every value change. The default paper `#EADBD0` measures about 1.05:1 there,
    so it gets the border; `#3A3A3A` does not. Applies to every `Control::Colour` row. How the
    border is drawn (layer border on the well or a wrapping box) is the builder's choice (u: the
    AppKit API for a bordered `NSColorWell` is not checked).

---

## 5. Work packages (in order; each ends green in `just ci`)

No new CI stage: every test below lives in an existing test file run by the `test` stage
(`docs/specs/ci.md` 2.2 row 5 (v)); `ci-meta` (2.3) is unaffected because no `e2e-*` or `bench*`
recipe is added (v). Existing paper-scheme goldens must stay byte-identical (regression check).

**WP-N1 Model (render crate, no GPU).** `Scheme`, `Look.scheme`, `Look.night_paper_colour`,
`EffectiveLook.night`, `default_ink()`, night albedo, `glow = false`, tint off; night palette,
tone maps and guard direction; `InkLuma` night `yp`; `night_gates_floor`; `GateSet::NightRelaxed`.
Tests: unit tests in `look.rs`, `palette.rs`, `ink.rs` (constants round-trip, albedo luminance at
`L = 1` equals `Y(night_color)`, guard pushes lighter, `map_fg(Default, Night) == NIGHT_INK`);
`tests/t_render_config.rs`: renderer paper for each scheme (paper `#EADBD0`, night
`night_color / Y(light)`, lamp off = `night_color`, daylight ignores the scheme, `paper.color`
does not reach night and `paper.night_color` does not reach paper); `tests/t_contrast.rs`:
`night_contrast_table` (prints section 3), `night_relaxed_gates` (measures and asserts
`NIGHT_RELAXED_GATES`, zero emissive cells), `night_midway_gates`, `night_strict_gates` (floor
0.6911 +- 2%), `plain_night` and `increase_contrast_night` (>= 4.5:1).

**WP-N2 GPU path.** `strike_n.w` packing, `bottom.w` rule, `pass_b.wgsl` edits (2.1),
`fall.wgsl`, `chrome.wgsl` (2.2), `content.rs` ink / selection / search / IME / cursor colours.
Tests: `tests/model_vs_render.rs`: a night scene (paper at cell centres = model `yp` within 2%,
squared response); `tests/t_gold.rs`: scenes `night` (shell + colours + boxes), `night_strict`,
`plain_night`, `night_selected` (selection + search marks), `night_images` (`img_selected` and
`img_z_above` in night), `night_wide` (CJK/emoji); `tests/t_fall.rs` one night frame;
`tests/t_images.rs` one night case (image lit linearly).

**WP-N3 Chrome and app colours.** `chrome.rs` scheme pills and tab factors; `tabbar.rs` and
`win/mod.rs` `sync_palette` take paper and ink from `EffectiveLook` (removes the two duplicated
paper tables). Tests: `chrome.rs` unit test of the night factors; `tests/t_multipane.rs` a night
tab-bar scene (`t_multipane.rs:962, 1194` (v) build `TabBarSpec` with the paper value); an app
unit test that OSC 10/11 answer `#F0E6D8` / `night_color` in night.

**WP-N4 Config, CLI, Settings.** Schema keys, snapshot, bridge, `--scheme`, rows (Scheme row,
active-key resolver, `Dep::LampTheme`), swatch border. Tests: `schema.rs` parse/print of both keys;
`config_bridge.rs` (both keys reach the look, each only in its scheme, `--scheme` wins over the
file, the scheme switch on reload changes `EffectiveLook.night`); `rows.rs` table test
(`paper.night_color` optional, control fits kind); `settings/logic.rs` (active key per scheme and
theme, a Settings write lands in the active key only, Default removes only that key, swatch
border on for `#EADBD0` and off for `#3A3A3A`, threshold 1.5).

**WP-N5 Record and demo.** T-CONTRAST night numbers and `NIGHT_RELAXED_GATES` recorded in
`docs/STACK.md` ("Night scheme" section); screenshots `docs/m10/night-*.png`; owner check
(section 6 list); then the SPEC/DEVIATIONS merge (section 7).

---

## 6. Hot spots and risks; owner visual check

Risks:

- **Banding in the grey falloff.** `L^2` from `#47403E` to `#020101` spans about 70 sRGB steps
  over the sheet height, about 8-10 px per step at 1x; the +-0.5 LSB dither (`pass_b.wgsl:332-349`
  (v), SPEC 3.2) must stay on. Check the top corners at 1x on a non-Retina display.
- **Warm cast.** The lamp `#F9E3DD` tints the grey (`#423B39`, not `#424242`). If the owner
  wants neutral grey, the fix is a cooler `paper.night_color` (no code change).
- **Light-on-dark text weight.** Linear-light blending makes light text look heavier than dark
  text; with `font.weight = "medium"` and `ink.darkness` 1.2 the night text may look bold.
  Possible later fix: a night default `ink.darkness` of 1.0 (not in this spec).
- **Paper texture** is multiplicative and becomes invisible below about L 0.5 (less than 1 LSB);
  the pool keeps a faint grain. Acceptable; no change.
- **Floating pills** on near-black corners are 1.53:1 (`#34302C`, c): visible but quiet.
- **Visual bell** (+25% multiplier) barely shows outside the pool.
- **Dividers** (desk `#0F0B0A`) between splits vanish where the paper is near-black (top
  corners); they stay visible in the lit area.
- **High `brightness`** (> about 1.5) lowers the pool's peak contrast below 7:1 (2.4).
- **Exact mode** programs that set their own dark backgrounds blend at 55% over the dark grey;
  colours look as sent, only softened.

Owner check list (one window 100x30, then a 2x2 split):

1. Pool is dark grey, top corners black, no visible rings or steps (1x and 2x).
2. Default text readable everywhere in the lit area; corners faint but legible (as accepted).
3. `ls --color`, `git diff`, `htop`: all 16 colours readable; dim (8) still readable.
4. Selection, search highlight and current match visible; text on them readable.
5. Block cursor, I-beam and hollow cursor visible; reverse video correct.
6. Tab bar (two tabs), search pill (Cmd+F), quick bar: visible and readable in the dark top area.
7. An image (kitty / iTerm2) in the pool and in a corner: not crushed.
8. Wanderer and a result mark (OK, fail) on the dark paper.
9. `clear` letter fall: falling glyphs light, landing behind the fixture.
10. Switch the scheme in Settings: everything changes at once in all windows; the paper colour row
    shows "Night paper"; switch back: "Paper colour" with its own value.
11. Lamp off (Cmd+L) and plain mode: uniform `#3A3A3A` with light text.
12. `vim` / `bat` pick their dark themes (OSC 11).

---

## 7. Decisions (for `docs/DEVIATIONS.md`) and merge map

| ID | Where | Decision | Reason | Status |
|---|---|---|---|---|
| D298 | 3.10, 7, 4.13 | A second colour scheme of the lamp theme: `appearance.scheme = "paper" \| "night"`, default `paper`; Settings row "Scheme"; CLI `--scheme`; live-applied through the config reload like `appearance.theme`; one value for all windows and panes. The coordinator's `look.scheme` lands in `[appearance]` because the schema has no `[look]` table and the theme key lives there. | Owner's night-lamp request; mainstream place for the key. | Owner/Coordinator (2026-11-23) |
| D299 | 3.5, 3.6, 3.9 | In night, text ink and chrome flip to light tones; Lottie marks keep their own colours (D235/D236) and actors their grey tones; the wanderer's white line art unchanged. | Owner: only colours change. | Owner/Coordinator (2026-11-23) |
| D300 | 3.4 | Lit grey about `#3A3A3A`-`#4A4A4A` at the lamp centre falling to about `#0B0B0B` in the unlit corners, tuned for text contrast: default `#3A3A3A` gives `#423B39` at the centre and `#0A0808` in the top corners (c). | Owner's look; 7:1 for default text in the lit area. | Owner/Coordinator (2026-11-23) |
| D301 | 3.11 | Under the no-floor levels (`"mock"`, `"midway"` below 0.6002, fan model) the night corners are not guaranteed AA (as D296); the 3.11 gates are targets with a floor of at least 0.6002 (`"strict"`, night floor 0.6911) and in uniform light. | Same trade the owner accepted for the sidebar. | Owner/Coordinator (2026-11-23) |
| D302 | 3.4, 7 | Each scheme has its own paper key: `paper.color` (paper scheme and daylight), `paper.night_color` (night only, default `#3A3A3A`), the lit-centre grey; the falloff is a scale by `L_s^2` toward black (albedo = `night_color / Y(light_colour)`), no separate unlit colour. | A single override must not leave light paper under light ink. | Coordinator (2026-11-23) |
| D303 | 4.13 | The Settings colour row edits the active scheme's key ("Paper colour" / "Night paper"); its Default button resets that key; the row rebinds live when the scheme changes; the inactive key is neither shown nor touched. | One row, no confusion between keys. | Coordinator (2026-11-23) |
| D304 | 4.13 | Colour wells get a 1 pt `#806B5D` border when their colour is below 1.5:1 against the Settings paper `#E6D6C9`. | The default paper swatch was nearly invisible. | Coordinator (2026-11-23) |
| D305 | 7 | A light `paper.night_color` is accepted as is; text contrast is then not guaranteed (hint text, no banner). | The owner may want it. | Coordinator (2026-11-23) |
| D306 | 10 | Tests: both keys, the scheme switch, Settings writes to the active key, the renderer paper per scheme, a golden per scheme, night T-CONTRAST, model-vs-render night scene (section 5). | Definition of done. | Coordinator (2026-11-23) |
| D307 | 3.3, 3.5, 5.6 | Night mechanism: `EffectiveLook.night`, flag in `Post.strike_n.w`; paper, washes and lit chrome rectangles lit by `L_s^2`, ink / images / cursor / fall by `L_s`; ink composite unchanged (already over with lit ink); no emissive ink in night (both models); dim-paper tint off. | Smallest change that gives black corners with readable lit text; emissive ink would invert the contrast. | Proposed: writer (2026-11-23) |
| D308 | 3.6 | Night palette and default ink `#F0E6D8` (table 1.1); foreground tone map `L = 0.76 + 0.22 L_in`, background `L = 0.30 + 0.25 L_in`, chroma as today; contrast guard pushes lighter first. | >= 4.4:1 for colours 1..15 except 8 at the centre (c). | Proposed: writer (2026-11-23) |
| D309 | 3.4, 3.9 | Night washes composite over (not multiply); selection and search `#8C6A2E` (38% / 30% / 55%), outlines in the night ink. | A multiply cannot lighten dark paper. | Proposed: writer (2026-11-23) |
| D310 | 4.8 | Images are lit by the linear light in night. | The squared paper response would crush pictures. | Proposed: writer (2026-11-23) |
| D311 | 3.9 | Night chrome: tab pills x 2.0 / 1.75 / 1.5 (lighter), floating pills `#34302C` / raised `#45403B`; Settings window unchanged (paper look). | Darker pills disappear on near-black. | Proposed: writer (2026-11-23) |
| D312 | 3.3.2, 3.11 | Night floor solved for light ink on squared paper (strict 0.6911, midway 0.3059 (c)); `GateSet::NightRelaxed` regression floors for `"mock"` and the fan model, measured by T-CONTRAST. | The paper formula assumes dark ink. | Proposed: writer (2026-11-23) |
| D313 | 3.10 | The scheme applies to the lamp theme only; daylight ignores it; `follow_system` keeps selecting daylight / lamp, and lamp then uses the scheme. | Daylight is the light theme. | Proposed: writer (2026-11-23) |
| D314 | 4.2 (FR-VT-5) | OSC 10/11/12 answer the night ink and `night_color` in night. | Programs choose their dark variants. | Proposed: writer (2026-11-23) |
| D315 | sidebar FR-SB-6 | The sidebar uses the scheme's desk/chrome colours (the tab bar's colour set of the scheme, lit) and the night palette for status marks (bright indices 9 / 10 / 11 / 12, sidebar D-SB-an); T-SB-CONTRAST adds the night column; D296 unchanged. (Amended 2026-11-25 by sidebar D-SB-ag; was "panel paper = scheme paper". Amended 2026-11-25 by sidebar D-SB-an for the mark indices.) | One look across chrome. | Proposed: writer (2026-11-23) |

Merge map (after approval, not now): `SPEC.md` 3.4 (night paper, `L^2`), 3.5 (no emissive in
night), 3.6 (night palette, tone maps, guard), 3.9 (selection, pills, tab factors), 3.10 (scheme),
3.11 (night gates and floor), 4.13 (Scheme row, colour row, swatch border), 5.6 (shader flag), 7
(`appearance.scheme`, `paper.night_color`, `--scheme`), 10 (tests); `docs/DEVIATIONS.md` rows
D298..D315; `docs/STACK.md` new "Night scheme" record (WP-N5); `docs/specs/sidebar.md` FR-SB-6
and T-SB-CONTRAST (D315).
