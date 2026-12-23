# Ready-made themes

Decisions D371..D376. The owner chose all nine from the mockup on 2026-12-23 ("Hamisini qur").
A theme is one more value of `appearance.scheme`, beside `paper` and `night`: it brings its own
paper, light, inks and lamp, and three of them draw something on the sheet.

---

## FR-RT-1 The themes (D371)

| Name | Stands on | What it is |
|---|---|---|
| `dusk` | night | Warm brown night. |
| `blueprint` | night | Pale lines on blue drafting paper, with its grid. |
| `emerald` | night | Green marble under golden light, like the maze. |
| `darkroom` | night | A photographer's red safelight. |
| `phosphor` | night | An old amber monitor with scan lines. |
| `aurora` | night | Two lights: green on the left of the lamp, violet on the right. |
| `cosmos` | night | Stars come out where the lamp does not reach. |
| `parchment` | paper | An old manuscript by candle light. |
| `sakura` | paper | Pale pink paper with plum ink. |

- One table, `READY` in `crates/inkterm-render/src/model/ready.rs`. `Scheme` in the renderer stays
  the light/dark axis; a theme names the one it stands on, so every rule for paper and night holds.
- The lamp theme only, as for `night` (D298). Daylight ignores it. `paper` stays the default.

## FR-RT-2 What a theme replaces (D372)

- `paper.color`, `paper.night_color` and `lamp.bottom.colour` have no effect under a theme; their
  rows in Settings are dimmed. `lamp.bottom.floor` still overrides the light in the shadow;
  `lamp.bottom.gates` does not apply.
- Colours 0..15 come from the theme's table. The other colours a program sends go through the
  scheme's tone map; Phosphor and Darkroom also turn their hue to the ink's (0.7 and 0.6).
  `colors.mode = "exact"` is untouched.
- OSC 10 and 11 answer with the theme's ink and paper, so programs pick their dark or light
  colours right.
- The tab bar's dots and the sidebar's marks take the theme's colours.

## FR-RT-3 Readability (D373)

Tested for every theme, in full light and in the shadow, for both lights of Aurora:

| What | In the light | In the shadow |
|---|---|---|
| Default ink | 7:1 | 4.5:1 |
| Colours 1..7 and 9..15 | 4.5:1 | 3:1 |
| Colours 0 and 8 (dim by design) | 3:1 | 2.4:1 |

The shadow is darker than `night` with the strict gates (7:1 there): the dark corner is what these
themes are about. Sidebar text and marks meet the table of `sidebar.md`; the dark themes lift the
hovered and the selected row, and the tabs, less than night does, because their paper is lighter.

These are measured on solid ink. On one row of three, Phosphor's scan lines darken paper and ink
together to 0.65, which the table does not include: there the default ink has 5.8:1 in the light and
3.4:1 in the shadow.

## FR-RT-4 Effects (D374)

- Grid: a 1 pt line every 20 pt, a stronger one every 100 pt, under the text.
- Scan lines: one point of every three is darker, over the text.
- Stars: only in the shadow, and never within a character of any ink, so that no star reads as a
  dot or a comma.
- Nothing moves and no frame is added. Plain mode and Increase Contrast remove the effects and
  keep the colours.

## FR-RT-5 Drawing (D375)

Two `vec4` after `sel` in `Post`: the right light with the effect, and the fixture's body with the
theme kind. Without a theme both are inert and the frame is the same bit for bit (`t_gold`).
`light_rgb` in `shaders/lamp_common.wgsl` is the one place that mixes the two lights.

## FR-RT-6 Settings (D376)

The Scheme row is a menu of eleven entries. `--scheme` takes the same names.

## Tests

| Test | What |
|---|---|
| `model::ready::tests` | Contrast of every ink, the light stands out, effects off in plain mode, tint |
| `chrome::tests::tabs_read_...` | Tab labels and dots, for every theme |
| `chrome_sidebar::tests` | The waiting label and the contrast table, for every theme |
| `rows::tests` | The menu lists every scheme; the paper and light rows dim under a theme |
| `t_gold` `ready_themes_...` | The nine themes draw, each differently; an effect touches few pixels |
| `config_bridge` `every_scheme_name_...` | Every name in the configuration has a theme, which wins over `paper.color` |

## Decisions

| ID | Where | Decision | Why | Source |
|---|---|---|---|---|
| D371 | FR-RT-1 | Nine values of `appearance.scheme`, one table. | No second setting to combine. | Owner choice of the nine; the place is a builder default |
| D372 | FR-RT-2 | A theme wins over the paper and light colours. | Its inks are tuned to its own paper. | Builder default |
| D373 | FR-RT-3 | Own shadow level instead of the gates. | The mockup's dark corners. | Builder default |
| D374 | FR-RT-4 | Static effects, off in plain mode. | Battery and readability. | Builder default |
| D375 | FR-RT-5 | Two new uniform rows. | The default look stays bit-exact. | Builder default |
| D376 | FR-RT-6 | A menu instead of two segments. | Eleven names do not fit. | Builder default |
