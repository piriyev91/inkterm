# AI motion catalog

Candidate animations for the AI status actor (`docs/specs/ai-motion.md`). Collected and checked on
2026-12-21 from Google Noto Animated Emoji: free, licence **CC BY 4.0** (credit "Noto Emoji
Animation by Google, CC BY 4.0"). Every file is Lottie JSON, 1024 x 1024, 60 fps.

- Shipped form: `https://fonts.gstatic.com/s/e/notoemoji/latest/<code>/512.webp`, resized to 96 px by
  `scripts/noto-motion.py` (all 62; groups as shipped are in `scripts/noto-motion.tsv`).
- Lottie source: `https://fonts.gstatic.com/s/e/notoemoji/latest/<code>/lottie.json`
- Index of all 881 animations: `https://googlefonts.github.io/noto-emoji-animation/data/api.json`
- "Features" and "Plays now" describe the Lottie files: what each uses beyond plain shapes and
  fills, and whether the Lottie layer (`crates/inkterm-render/src/lottie.rs`) could draw it as made.
  14 could, 48 could not, which is why the app ships the rendered WebP files (D357).

The groups below are as collected; three clips ship in another group (snail in working,
heart-eyes-cat in done, scream-cat in error, D349).

## Working (Claude is thinking or running a tool)

| Code | Name | Length (s) | Features | Plays now |
|---|---|---|---|---|
| `1f914` | thinking-face | 2.0 | gradient, matte | no |
| `1f9e0` | brain | 1.7 | matte | no |
| `1f916` | robot | 2.7 | expr, gradient, matte | no |
| `1f9d0` | monocle | 3.4 | gradient, matte | no |
| `1f913` | nerd-face | 3.0 | gradient, matte | no |
| `270d_fe0f` | writing-hand | 2.1 | matte | no |
| `1f4bb` | laptop | 3.3 | gradient, image | no |
| `2699_fe0f` | gear | 5.0 | none | yes |
| `23f3` | hourglass | 2.2 | matte | no |
| `1f4a1` | light-bulb | 2.4 | none | yes |
| `1f52e` | crystal-ball | 2.4 | gradient, matte | no |
| `1fa84` | magic-wand | 1.7 | expr, gradient | no |
| `2728` | sparkles | 2.0 | none | yes |
| `1f50e` | magnifying-glass | 2.8 | gradient, matte | no |
| `1f440` | eyes | 2.0 | gradient | yes |
| `1f4ac` | speech-bubble | 4.1 | none | yes |
| `1f4da` | books | 3.0 | matte | no |
| `1f373` | cooking | 2.2 | none | yes |

## Blocked (Claude waits for you)

| Code | Name | Length (s) | Features | Plays now |
|---|---|---|---|---|
| `1f6ce_fe0f` | bellhop-bell | 1.3 | matte | no |
| `1f514` | bell | 0.8 | matte | no |
| `1f44b` | wave | 1.5 | matte | no |
| `1f928` | raised-eyebrow | 1.4 | gradient, matte | no |
| `1f512` | locked | 2.5 | matte | no |
| `26a0_fe0f` | warning | 1.6 | gradient, matte | no |
| `1f64f` | folded-hands | 2.0 | matte | no |

## Done (turn or task finished)

| Code | Name | Length (s) | Features | Plays now |
|---|---|---|---|---|
| `2705` | check-mark | 1.7 | none | yes |
| `1f389` | party-popper | 1.5 | gradient, matte | no |
| `1f38a` | confetti-ball | 2.4 | gradient, matte | no |
| `1f973` | partying-face | 1.8 | gradient, matte | no |
| `1f680` | rocket | 0.7 | matte | no |
| `1f3c6` | trophy | 2.3 | mask, matte | no |
| `1f4af` | 100 | 2.2 | matte | no |
| `1f44f` | clap | 0.7 | none | yes |
| `1f44d` | thumbs-up | 1.2 | matte | no |
| `1fae1` | salute | 2.0 | gradient, matte | no |
| `1f3af` | direct-hit | 2.3 | matte | no |
| `1f386` | fireworks | 2.1 | gradient, matte | no |
| `1f929` | star-struck | 2.0 | gradient, matte | no |
| `1f60e` | sunglasses | 2.4 | gradient, matte | no |

## Error (failed and stopped)

| Code | Name | Length (s) | Features | Plays now |
|---|---|---|---|---|
| `274c` | cross-mark | 2.0 | none | yes |
| `1f480` | skull | 5.0 | gradient, matte | no |
| `1f635` | x-eyes | 2.8 | gradient, matte | no |
| `1fae0` | melting | 3.8 | gradient, matte | no |
| `1f92f` | mind-blown | 2.9 | gradient, matte | no |
| `1f4a5` | collision | 1.3 | gradient, matte | no |
| `1f4a3` | bomb | 2.3 | gradient, mask, matte | no |
| `1f41b` | bug | 3.9 | matte | no |
| `1f525` | fire | 1.1 | gradient, matte | no |
| `26d3_fe0f_200d_1f4a5` | broken-chain | 2.4 | expr | no |
| `1f613` | sweat | 2.2 | gradient, matte | no |
| `1f644` | rolling-eyes | 3.3 | gradient, matte | no |

## Mood (idle, late night, long session)

| Code | Name | Length (s) | Features | Plays now |
|---|---|---|---|---|
| `2615` | coffee | 2.0 | none | yes |
| `1f971` | yawn | 2.4 | gradient, matte | no |
| `1f634` | sleep | 2.0 | gradient, matte | no |
| `1f47b` | ghost | 2.4 | gradient, matte | no |
| `1f989` | owl | 2.8 | gradient | yes |
| `1f40c` | snail | 2.7 | none | yes |
| `1f63a` | smiley-cat | 2.5 | matte | no |
| `1f63b` | heart-eyes-cat | 2.8 | matte | no |
| `1f640` | scream-cat | 2.4 | matte | no |
| `1f423` | hatching-chick | 3.5 | none | yes |
| `1f331` | plant | 5.8 | none | yes |

## Other free sources (not checked file by file)

- LottieFiles free animations (`ai`, `ai-chat`, `thinking` categories): Lottie Simple License,
  commercial use allowed without credit, but each file's own page must be checked.
- Lordicon free icons (about 9,700): commercial use only with the credit "Animated icons by
  Lordicon.com".
- The owner's own clips in `assets/lottie-src/` (Loader cat, Love cat, Live chatbot, M10 spec).
