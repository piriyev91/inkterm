# Inkterm - Third-party and original assets

Every file under `assets/` is listed here with its origin, licence and SHA-256. Fonts are
bundled unmodified (so the Reserved Font Names of the OFL are not affected). Nothing is
taken from the reference app of SPEC 3.1.

## Fonts (M0 candidates, SPEC 3.7)

All four are SIL Open Font License 1.1 (SPDX `OFL-1.1`); each directory carries the licence
text shipped with the font. Monospace metrics were checked in M0 (docs/STACK.md, "Font
licences and monospace metrics"). The default stays Courier Prime until the owner picks one at
the M0 review (SPEC Q8); the others are removed from the bundle afterwards.

| File | Source | Licence file | SHA-256 |
|---|---|---|---|
| `fonts/courier-prime/CourierPrime-Regular.ttf` | github.com/google/fonts, `ofl/courierprime/` (branch `main`, fetched 2026-11-16) | `fonts/courier-prime/OFL.txt` (Copyright 2015 The Courier Prime Project Authors) | `72f793376f8e2841656bf21d77a5de010f2929bd6956a22ee848ad0c7eb978af` |
| `fonts/courier-prime/CourierPrime-Bold.ttf` | same | same | `ff1f38786c849d1c41fa8e447960abdb2bd75fdfb0cfcdeb524fad65a5af3638` |
| `fonts/courier-prime/CourierPrime-Italic.ttf` | same | same | `f1b9a5829789f7e56432a9f3bc7665ef4531dbba1c112639e48bef39621a006b` |
| `fonts/courier-prime/CourierPrime-BoldItalic.ttf` | same | same | `3355273f3ea6d6362658f9564f4e83d59e156cf1a182e3c1592b5c5943627dcc` |
| `fonts/courier-prime/OFL.txt` | same | - | `9a755af092b494944c99f471be6fddd19b006a448fefdc4717e4ee0aa09a97b0` |
| `fonts/ibm-plex-mono/IBMPlexMono-Regular.ttf` | github.com/google/fonts, `ofl/ibmplexmono/` (branch `main`, fetched 2026-11-16) | `fonts/ibm-plex-mono/OFL.txt` (Copyright 2017 IBM Corp., Reserved Font Name "Plex") | `6a3412f058c7d8dfd9170c41e85ade48e5156ecb89356110ca57a0a27734af46` |
| `fonts/ibm-plex-mono/IBMPlexMono-Bold.ttf` | same | same | `ac27abd6450a64dd94467580a02fe6235156d5b92f2926ebbc8e7489df64e0be` |
| `fonts/ibm-plex-mono/OFL.txt` | same | - | `7e6b2818edbd8f6a01ae80641cc8f16a51080d08fb4e532be3a0b6f74adb07da` |
| `fonts/monaspace-xenon/MonaspaceXenon-Regular.otf` | github.com/githubnext/monaspace, release v1.400 static OTF | `fonts/monaspace-xenon/LICENSE` (Copyright 2023 GitHub, Reserved Font Name "Monaspace" incl. "Xenon") | `59535a868f21a992ff2c86daea6927ed255d1dbf77aac022491fa77d63732345` |
| `fonts/monaspace-xenon/MonaspaceXenon-Bold.otf` | same | same | `c56778a7136b41f79797259529a810b89e82b44d43c5cfbfde6719e163b05935` |
| `fonts/monaspace-xenon/LICENSE` | same | - | `0e84e5f7dd6f05e74a00f2fb828ca43e489d954f5509ff0fa439ea18c0d35fe9` |
| `fonts/cutive-mono/CutiveMono-Regular.ttf` | github.com/google/fonts, `ofl/cutivemono/` (branch `main`, fetched 2026-11-16) | `fonts/cutive-mono/OFL.txt` (Copyright 2012 The Cutive Project Authors) | `96a36a00079058684982f61ee334323f8b501d7b68dcecd6049a4f9177e3a62c` |
| `fonts/cutive-mono/OFL.txt` | same | - | `ca83490f9c203cdaa5437202c44cb636e0c3c11b44b6dc5318bbe5678156e3f4` |

Not bundled: Special Elite (Apache-2.0) is proportional and single-style (docs/STACK.md D7).

## Procedural assets

Paper texture, box drawing / block / braille / sextant / Powerline separator glyphs and the
type-guide cursor are generated in code (`shaders/pass_b.wgsl`,
`crates/inkterm-render/src/boxdraw.rs`); no bitmap assets.

## Icon, shell integration

None yet (M4 / M5). Sounds are listed in their own section below.

## Test fixtures (not shipped)

| Path | Source | Licence | Notes |
|---|---|---|---|
| `crates/inkterm-term/tests/ref/upstream/*/` (39 directories: `alacritty.recording`, `grid.json`, `size.json`, `config.json`) | `alacritty_terminal` 0.26.0 crate package, `tests/ref/` (crates.io, as fetched by `cargo fetch`) | Apache-2.0, text in `crates/inkterm-term/tests/ref/upstream/LICENSE-APACHE` | Copied unmodified. Every upstream fixture of at most 700 KB is included (39 of 45); `underline` (768 KB), `vim_large_window_scroll` (1.1 MB), `grid_reset` (1.2 MB), `vim_24bitcolors_bce` (2.0 MB), `history` (9.5 MB) and `row_reset` (18.8 MB) are left out for repository size. Used by T-REF (`src/tests/ref_upstream.rs`). |
| `crates/inkterm-term/tests/ref/ours/*.bin`, `*.size` | written for Inkterm | project | T-REF streams for scroll regions, alt screen (1049, 47, 1047), wrap, wide chars, combining and emoji, tabs, charsets, SGR, erase, insert/delete line, origin mode, cursor save/restore, DECALN/RIS, hyperlinks, history, consumed protocols. |

## App bundle (original, SPEC 5.8)

Drawn and written for Inkterm; no third-party material.

| File | Origin | Licence | SHA-256 |
|---|---|---|---|
| `macos/icon.svg` | original drawing for Inkterm (typed sheet in a typewriter platen under a desk lamp), not derived from any other artwork | project | `86d6f7423fecee6f1cd88e821e9683754da0ccda016a9653f4d11ddf44578d22` |
| `macos/Inkterm.icns` | generated from `macos/icon.svg` by `just icon` (macOS `sips` + `iconutil`) | project | `8ebda850ba9adab993d42cbf7f45b5c086536a3420a2ddd5b756c4afbafc7a92` |
| `macos/Info.plist` | written for Inkterm; `just bundle` fills in the version | project | `abef9c56e316ec6379cf89b99bdd4cdd2719b9f32a82ad80a6650206295dfb59` |

## Sounds (original, synthesised, SPEC 4.10)

Generated by `cargo run -p inkterm-audio --bin gen-sounds` (`crates/inkterm-audio/src/synth.rs`) from damped sine
rings, filtered noise and a fixed-seed noise source. No recording, sample library or third-party code is involved.
`gen-sounds --check` (also a unit test) fails when a committed file differs from the generator output. All files are
48 kHz mono 16-bit PCM WAV, embedded into the binary with `include_bytes!`.

| Files in `sounds/` | Content | Licence |
|---|---|---|
| `key_0..4.wav` | typewriter key strike, five variants (about 75 ms) | project |
| `space_0..4.wav` | space bar thunk (about 170 ms) | project |
| `return_0..4.wav` | carriage return: lever, ratchet slide, end stop (about 520 ms) | project |
| `backspace_0..4.wav` | backspace tick (about 90 ms) | project |
| `bell_soft_0..3.wav`, `bell_medium_0..3.wav`, `bell_strong_0..3.wav` | typewriter bell at three strengths, four variants each (0.7 s, 0.9 s, 1.1 s) | project |

32 files, 1,448,608 bytes. SHA-256 of the sorted `shasum -a 256 sounds/*.wav` listing: `9caac49aaf89014ea28d230324dd5b8a55e37a3c73469c776b895fbc11f3d190`.

## Test tools (fetched, not in the repository)

| Path | Source | Licence | Notes |
|---|---|---|---|
| `tools/esctest2/` (git-ignored) | github.com/ThomasDickey/esctest2, commit `2798f12149a19c3295e9b4853ab2da4b2eff1b2b` (pinned in the `justfile`, fetched by `just setup`) | GPL-2.0 | T-ESC test driver, run as a separate process by the test harness only; never vendored, linked or shipped. |

## Test data (not shipped)

Files used only by tests, outside `assets/`, listed for their origin.

| File | Source | Licence | SHA-256 |
|---|---|---|---|
| `crates/inkterm-input/tests/data/xterm-modified-keys-us-apple.tsv` | https://invisible-island.net/xterm/modified-keys-us-apple.html (fetched 2026-11-16), table cells only | Copyright Thomas E. Dickey; table of factual key-to-byte output; generated by xterm vttests/modify-keys.pl (MIT-X11). Test data, not shipped | `a08db028264b79a4db75136d93cb3839de3b1fa366956582478c8317804b7d10` |
