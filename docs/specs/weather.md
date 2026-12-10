# Weather

Rain or snow on the sheet, chosen with a round button on the right edge of the window.
Replaces the faint snow effect (`effects.snow`).

## Setting

- `effects.weather` = `clear` | `rain` | `snow`, default `clear`. Settings > Appearance > Motion
  shows it as three segments.
- The old `snow = true` still reads as `weather = "snow"` when the same `[effects]` table has no
  `weather` key.
- The weather is off (drawn as clear, the sky emptied) while macOS Reduce Motion or plain mode is on.

## Button and action

- A 26 pt circle, 12 pt in from the right edge of the content area (below the title strip),
  centred vertically. A translucent dark disc with a light ring, so it reads on any sheet; the
  icon shows the current weather (sun, drop, flake). Hover raises its opacity.
- A click runs `cycle_weather` (also View > Change Weather; no default chord): clear -> rain ->
  snow -> clear. The new value goes to every window at once, the focused one shows a short notice,
  and `effects.weather` is written to the config file on a worker thread.

## Where it falls

- Particles are chrome rects in "shade" mode (`misc.y = 2` in `shaders/chrome.wgsl`): alpha is
  multiplied by `1 - smoothstep(0.08, 0.35, lamp share)`, so nothing shows inside the lamp's light.
- In daylight (no lamp) and with the lamp off the share is 0: the weather shows everywhere.

## Rain

- 110 drops per second per 892 pt of width, 527..697 pt/s, streaks 5..9 pt long and 0.8 pt wide,
  slanted by a wind of 0.13.
- At the bottom a drop splashes: 2..4 droplets (vx +-35, vy -100..-50 pt/s, gravity 900 pt/s^2,
  life 0.28..0.45 s) and a thin ripple for 0.3 s. Rain leaves no pile.

## Snow

- 40 flakes per second per 892 pt, 45..80 pt/s, radius 1.1..2.5 pt, sway 6..16 pt.
- The bottom keeps a pile in 2 pt columns, at most 18 pt high. A landing flake adds
  `0.9 * exp(-k^2/4) * r` over +-3 columns; neighbouring columns settle when they differ by more
  than 1.6 pt.
- The pile melts every 30..50 s while it snows, and always once the weather is not snow, at
  `1.2 + 1.4 t` pt/s, then disappears.

## Colours

| Scheme | Rain | Snow | Rim |
|---|---|---|---|
| Night (dark sheets) | `#A8D0FF` 0.85 | white 0.95 | black 0.35 |
| Paper and daylight | `#2460C4` 0.85 | white 0.95 | `#323C50` 0.8 |

The flake rim is 1 pt wider than the flake on each side, so white snow reads on light paper.

## Limits

- At most 700 drops, 700 flakes and 500 spray droplets; a step is at most 0.05 s.
- 60 fps while the weather runs or particles are still falling or melting; idle otherwise.
