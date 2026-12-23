# Ready-made themes

Decisions D371..D382. The owner chose the first nine from the mockup on 2026-12-23 ("Hamisini
qur") and the thirty of FR-RT-7 the same day ("he hamisi eladi").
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

The Scheme row is a menu of every scheme. `--scheme` takes the same names. The group "Background"
has the four sliders of FR-RT-8..10; the three for the picture are dimmed when the scheme has none.

## FR-RT-7 Themes with a picture (D377, D378)

| Name | Stands on | What it is |
|---|---|---|
| `firefly` | night | A wood at night with fireflies. |
| `onyx` | night | Black marble with golden veins. |
| `baku` | night | Baku at night: the bay and the Flame Towers. |
| `nebula` | night | Gas clouds and bright stars. |
| `highlands` | night | Mountains in mist under the moon. |
| `rain` | night | City lights behind a wet window. |
| `dawn` | paper | Clouds at sunrise. |
| `caspian` | night | The sea floor under moving light. |
| `abyss` | night | Jellyfish in the deep sea. |
| `magma` | night | Cooling lava with glowing cracks. |
| `shebeke` | night | The coloured glass of a Sheki window. |
| `chalkboard` | night | A school blackboard with chalk. |
| `circuit` | night | A circuit board with golden tracks. |
| `sahara` | night | Dunes at sunset, a caravan. |
| `newsprint` | paper | Newspaper with halftone dots in the shadow. |
| `lanterns` | night | Sky lanterns over a lake. |
| `mushroom` | night | Glowing mushrooms in a dark wood. |
| `crystal` | night | An amethyst cave. |
| `lagoon` | night | Glowing waves under the stars. |
| `polar` | night | Northern lights over snowy mountains. |
| `bamboo` | night | A bamboo grove in moonlight. |
| `hanami` | night | Cherry blossom at night, paper lanterns. |
| `maple` | night | Autumn leaves and warm lights. |
| `meteor` | night | The Milky Way, falling stars, a tent. |
| `yanardag` | night | The burning hillside near Baku. |
| `malachite` | night | Green malachite with a golden vein. |
| `lapis` | night | Blue lapis with golden specks. |
| `geode` | night | Agate rings around an amethyst heart. |
| `kintsugi` | night | Dark pottery mended with gold. |
| `garnet` | night | Red marble with rose gold. |

- All but `newsprint` have a picture, `assets/themes/<name>.webp`: two layers of 2040 x 1200 px, the
  one the lamp lights above the one that shines by itself. `newsprint` prints halftone dots where
  the lamp does not reach, under the text.
- The pictures are our own scenes: `assets/themes-src/scenes.js`, rendered by `build.py`.
- The picture covers the whole window, keeps its shape and stands on the bottom edge. Only the
  picture of the theme in use is decoded, when the theme or the blur changes.
- The sidebar and the tab bar always show the soft copy of FR-RT-9.
- Plain mode, Increase Contrast and daylight draw no picture. A missing or broken file is logged and
  the theme stands on its plain paper.

## FR-RT-8 Blur and strength (D379)

- `background.blur` 0..1, default 0: at 1 only the colours of the picture are left.
- `background.strength` 0..1, default 1: 0 is the plain paper of the theme.

## FR-RT-9 Calm behind text (D380)

- `background.calm_text` 0..1, default 1. Near text the picture is drawn from a soft copy whose
  luminance does not pass the plain paper's: no brighter in a dark theme, no darker in a light one.
  So every ratio of FR-RT-3 holds on every picture. Away from text the picture is untouched.
- "Near" is a mask of the text cells, short gaps filled, that fades out over about two characters.
- Below 1 the ratios are not promised; the setting's text says so.

## FR-RT-10 Darkness outside the light (D381, D382)

- `background.shadow` 0..1, default 0.5: the scheme's own shadow, drawn as before.
- Towards 0 the shadow gets lighter until the whole sheet is lit, and the effects that live in it
  fade.
- Towards 1 the paper and the picture get darker where the lamp does not reach: black on dark paper;
  on light paper as far as the default ink keeps 4.5:1 and the colours 3:1.
- `paper` at 0.5 is already past that limit, so above 0.5 nothing changes there. `parchment`,
  `sakura`, `dawn` and `newsprint` do get darker.
- Text keeps its own light. Every scheme of the lamp theme with the lamp at the bottom; not in plain
  mode and not under Increase Contrast.

## Tests

| Test | What |
|---|---|
| `model::ready::tests` | Contrast of every ink, the light stands out, effects off in plain mode, tint |
| `chrome::tests::tabs_read_...` | Tab labels and dots, for every theme |
| `chrome_sidebar::tests` | The waiting label and the contrast table, for every theme |
| `rows::tests` | The menu lists every scheme; the paper and light rows dim under a theme |
| `t_gold` `a_picture_never_...` | Behind text no picture costs contrast, at shadow 0.5 and 1; without text it shows |
| `model::ready::tests` `every_ink_reads_at_every_shadow` | The contrast table over the shadow setting |
| `picture::tests` | Every picture theme has its file and no file is left over; blur; cover |
| `the_picture_rows_dim_...` | The picture rows dim without a picture |
| `t_gold` `ready_themes_...` | The themes draw, each differently; an effect touches few pixels |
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
| D377 | FR-RT-7 | Thirty more themes, 29 with a picture of our own scenes, drawn once and shipped as files. | The owner approved the mockups; a scene drawn by a shader every frame would cost battery. | Owner choice of the thirty; files are a builder default |
| D378 | FR-RT-7 | Each picture has a lit layer and a glowing layer. | The lamp must light the scene, and a firefly must shine without it. | Builder default |
| D379 | FR-RT-8 | Blur and strength of the picture are settings. | Letters must be easy to see. | Owner (2026-12-23) |
| D380 | FR-RT-9 | Behind text the picture is soft and never costs contrast; on by default. | Blur alone does not dim a bright moon. | Owner asked for a way; the way is a builder default |
| D381 | FR-RT-10 | `background.shadow` darkens what the lamp does not light, for every scheme of the lamp theme. | One setting from no shadow to black. | Owner (2026-12-23); the default 0.5 is a builder default |
| D382 | FR-RT-10 | Light paper stops at the contrast of its inks. | Dark ink on a black sheet cannot be read. | Builder default |
