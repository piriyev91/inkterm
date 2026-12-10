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
| `land_0..4.wav` | clear-fall landing tick of the typewriter pack, soft paper tick, five variants (about 40 ms; SPEC FR-FX-6, FR-SND-10) | project |

Synthesised files only (not `mech_*.wav`): 37 files, 1,468,028 bytes. SHA-256 of the listing `cd assets/sounds && shasum -a 256 $(ls | LC_ALL=C sort | grep -v '^mech_') | shasum -a 256`: `e313573c03065478a68f20c405253da8229e6dcfb5a69e9889a81b0939a18990`.

## Sounds (recorded, mechanical pack, SPEC FR-SND-5..10, D164..D171)

Source recordings are kept out of git (`assets/sounds-src/` is git-ignored, D171); only the cut, trimmed
`sounds/mech_*.wav` files are committed (added by M7 WP3, one row per file below with its cut range and SHA-256).
`tools/sounds/import-mechanical.sh` verifies the source SHA-256 below before it reads the file.

### Source S1

| Field | Value |
|---|---|
| Title | Mechanical Keyboard Cherry MX Brown |
| Author | majod |
| URL | https://freesound.org/people/majod/sounds/400167/ |
| Licence | CC0-1.0 (Creative Commons 0, https://creativecommons.org/publicdomain/zero/1.0/); source page: "You can copy, modify, distribute and perform the sound, even for commercial purposes" |
| Licence checked | 2026-11-19 on the source page by the builder |
| Downloaded | 2026-11-19 by the project owner (Freesound login) |
| Original filename | `400167__majod__mechanical-keyboard-cherry-mx-brown.flac` |
| Format | FLAC, 2 ch, 48 kHz, 16-bit, 63.761 s, 6,047,680 bytes |
| SHA-256 (original) | `225e0dfe9cfe4eea89d5d15b0822cecefd506b8104fb74b2bb30633bdbb78704` |

| Files in `sounds/` | Source | Cut range (samples) | Pitch | Gain | SHA-256 |
|---|---|---|---|---|---|
| `mech_alpha_down_0.wav` | S1 | 2423424..2428416 | x1.00 | 0.0 dB | `fa741f0351e2631b8a2db9e3165694c9d25a6fe438e22f2f45a5d44caf18caa4` |
| `mech_alpha_down_1.wav` | S1 | 2905824..2908992 | x1.00 | 0.0 dB | `d742f0e9dba51bc2c7494bf8d195fe771e66c461f8186af43513367ef1165ac0` |
| `mech_alpha_down_2.wav` | S1 | 2748912..2754671 | x1.00 | 0.0 dB | `17203237339349e890c83b5bcd1debd060ac422986273644fbd02419f0d82a8e` |
| `mech_alpha_down_3.wav` | S1 | 2913360..2918448 | x1.00 | 0.0 dB | `39dcf1818b3be04b0c1cd5964b7de5eddfbaa7699da484aa06967b6d35209dd1` |
| `mech_alpha_down_4.wav` | S1 | 1567152..1571184 | x1.00 | 0.0 dB | `2837f2ed8e9184f237c24ff63d19201aca07c54c83d31a794aa39d333dcb01d1` |
| `mech_alpha_up_0.wav` | S1 | 2428464..2432303 | x1.00 | 0.0 dB | `d0b8c71555a24cd16df0d19e6adf76cbd6a30d58dd53bbbfa512833067612b19` |
| `mech_alpha_up_1.wav` | S1 | 2909040..2912879 | x1.00 | 0.0 dB | `b32d111877f9b14ce0c684f1e021fa6f19d5b0064f462f3688b6c7577531b6a0` |
| `mech_alpha_up_2.wav` | S1 | 2755248..2759040 | x1.00 | 0.0 dB | `14669c6302b8d403ce125a768d5fcc86ac02776eeb6778997a25404dcad9df35` |
| `mech_alpha_up_3.wav` | S1 | 2918496..2922335 | x1.00 | 0.0 dB | `4ca14fd722887bc5d8b6cd20cb3b1bbb4346ad95bff9ef2a952bc9c9cacbdbe9` |
| `mech_alpha_up_4.wav` | S1 | 1571232..1573296 | x1.00 | 0.0 dB | `2bcc6c0d2f2196d333dcc2dbc3920218115cdb38fcfa286b3488611116fb3bd2` |
| `mech_space_down_0.wav` | S1 | 2066208..2070960 | x0.84 | 0.0 dB | `bef94a8fb9133f141e662a6903505041b6f50794d7dc6e32f166bc009364717c` |
| `mech_space_down_1.wav` | S1 | 353424..356976 | x0.84 | 0.0 dB | `85e2bacc81eee5c53ebd7eb4afba874601b247e3d99ed0aed41ffdfbb386a569` |
| `mech_space_down_2.wav` | S1 | 2759088..2763840 | x0.84 | 0.0 dB | `60994cc7c4450e5fbbb8eaf229f712d9312f2ad832b034992d16c27cea10f3a4` |
| `mech_space_down_3.wav` | S1 | 1404960..1411104 | x0.84 | 0.0 dB | `bb4fffc2b994121b2b8938ad74c174edc3852e7c0c56c46e3d4c20fbda91fb1f` |
| `mech_space_down_4.wav` | S1 | 544368..549264 | x0.84 | 0.0 dB | `570e16a41b4768657ca1823d6710a64a1a64a8142956aa3d185530b1b00d7de6` |
| `mech_space_up_0.wav` | S1 | 1593648..1596432 | x0.84 | 0.0 dB | `d91db872e24315367c0284a09b25fdc968f35c4e7d3f42c2478b7f72fa13b415` |
| `mech_space_up_1.wav` | S1 | 487488..490416 | x0.84 | 0.0 dB | `bbf5536f69ed5179cad3d8f3c44353b4a326c1de87835b30cb85974057ee2444` |
| `mech_space_up_2.wav` | S1 | 1577184..1581888 | x0.84 | 0.0 dB | `8d30b72572cf00c5a112d1e4fae36c925041df3ff11ef3b2b0f3fe75de586930` |
| `mech_space_up_3.wav` | S1 | 1261248..1264896 | x0.84 | 0.0 dB | `0c869d24002a7b22d5040173031df6acb6999faaf8e63c9199ad3734164b33b4` |
| `mech_space_up_4.wav` | S1 | 1438656..1442880 | x0.84 | 0.0 dB | `968f32d87e7ceb16e71179fb2054bcb2c29fdc34cf2fe020c79f61da7065680a` |
| `mech_enter_down_0.wav` | S1 | 217296..219504 | x0.88 | 0.0 dB | `d8b3b3065e77d8680a57d66dce1ec068d864dbbf5407e1a4184bca971fc64749` |
| `mech_enter_down_1.wav` | S1 | 2580432..2587296 | x0.88 | 0.0 dB | `900b21e4f095e8f8d39621c44696ca9f524644f93b16444d059000f6ebef10c6` |
| `mech_enter_down_2.wav` | S1 | 1536768..1540752 | x0.88 | 0.0 dB | `a40a2846b6af83fbb354dc234e9bac7de1c61f55a740cb151b3dd13bc6db6923` |
| `mech_enter_down_3.wav` | S1 | 471648..476112 | x0.88 | 0.0 dB | `1c5e583e808e9bce3d8223817fc1bbe84ada5d1233aa8752eeb98dc314b67f33` |
| `mech_enter_down_4.wav` | S1 | 675408..678960 | x0.88 | 0.0 dB | `71ed2d97f0f061b48de08fc4ca567a4411bb0513ce830cd7958187b7e4803cb7` |
| `mech_enter_up_0.wav` | S1 | 349632..353376 | x0.88 | 0.0 dB | `ffa10067a706dfede83746556f9f235d95a546f4c3292db9249e9d64913900f8` |
| `mech_enter_up_1.wav` | S1 | 2168880..2170944 | x0.88 | 0.0 dB | `e811a7d70b3e22fa4efbf7c935aa1e41dcd4ddde72bfbca65e9bada373e39855` |
| `mech_enter_up_2.wav` | S1 | 332400..336240 | x0.88 | 0.0 dB | `86de5dfb0549861e1e28b128fc0320ff733efd9a54caf438da92fca5da75106a` |
| `mech_enter_up_3.wav` | S1 | 379824..383808 | x0.88 | 0.0 dB | `1419ebf0cddea4da6826ae20c865895637c3aad8f0d797fa5b8ed37441aee13c` |
| `mech_enter_up_4.wav` | S1 | 679008..684047 | x0.88 | 0.0 dB | `bb1db8c6e7e2e0496a030dfcbd36cc713af2c0112f2a191f5732b44bb20fd71a` |
| `mech_backspace_down_0.wav` | S1 | 1371984..1375680 | x0.92 | 0.0 dB | `8478759b08d5d37507c63ee6e376549de351ebfe8d87ae569f19f8c0868fc6f4` |
| `mech_backspace_down_1.wav` | S1 | 1448544..1452096 | x0.92 | 0.0 dB | `b1b161b1f1aaf9dea0fa31f9c5144a155a84a75724dfa93ef4577f0cf135bc5b` |
| `mech_backspace_down_2.wav` | S1 | 2763888..2766528 | x0.92 | 0.0 dB | `a6c19a184d7e98294a8688e92dd7d407119fd06751b0161f95aef74ac7a89456` |
| `mech_backspace_down_3.wav` | S1 | 1134096..1137648 | x0.92 | 0.0 dB | `70a4835207397f7070364f94fbcea9940e5a56386a835b055166bb9522bb148e` |
| `mech_backspace_down_4.wav` | S1 | 1010016..1014336 | x0.92 | 0.0 dB | `114962f9f06412d9b0549a23b440f7542f8ae54923a3568a8b0fa2a513dfd379` |
| `mech_backspace_up_0.wav` | S1 | 269616..271872 | x0.92 | 0.0 dB | `7ec5d71c559b08abc00158351df6c944601ee3cfbbbef78deecce7a43b6061fb` |
| `mech_backspace_up_1.wav` | S1 | 2380032..2385311 | x0.92 | 0.0 dB | `4e70d21f2d13755017b97aa22fe6ebb31f24aeda3e8e82995d674c865509e45f` |
| `mech_backspace_up_2.wav` | S1 | 1299072..1303056 | x0.92 | 0.0 dB | `21bc4ba64e9d3ce2e6b31a38e52b8031695b904e2d2acb80517f66f0dd5acdb6` |
| `mech_backspace_up_3.wav` | S1 | 2115888..2121167 | x0.92 | 0.0 dB | `c5f31fcc6a2ca1d5c77734b562012fd998fbfeabfc59b6ec83387a68e5179bd2` |
| `mech_backspace_up_4.wav` | S1 | 1919760..1921440 | x0.92 | 0.0 dB | `3d80a041525df3292d7ecbea73e98a4efb2590767940f7c210cc70de59203357` |
| `mech_modifier_down_0.wav` | S1 | 3031872..3037631 | x1.00 | -3.0 dB | `e8bdd0e277aa4a6470987ee907fc32432c0b57c716024666558d1ef7e3bc46ed` |
| `mech_modifier_down_1.wav` | S1 | 490464..494496 | x1.00 | -3.0 dB | `7470a0628838ab3846821b9ac772f05fafbc16538ff1322301f2628cb4bdfcd0` |
| `mech_modifier_down_2.wav` | S1 | 1495824..1501583 | x1.00 | -3.0 dB | `48870d24ee30d2120782002da2de1abc4ff0ab5d4c89a3a5336b14d90b1fdad0` |
| `mech_modifier_down_3.wav` | S1 | 336288..339888 | x1.00 | -3.0 dB | `ed597870374a7c2b89f52d8414e6711fc2cd058927a63a15337ef5cd29a1f930` |
| `mech_modifier_down_4.wav` | S1 | 1269696..1272624 | x1.00 | -3.0 dB | `7d57a396a4dfe2832ed14744d7d58fbf60d0a0e6143dfd59b111a2ded18de70c` |
| `mech_modifier_up_0.wav` | S1 | 2291376..2295215 | x1.00 | -3.0 dB | `9caf29f142663a07e7304cf00ae1421422328218ef6c1eeda61f7bb8e97c4c8f` |
| `mech_modifier_up_1.wav` | S1 | 413712..415344 | x1.00 | -3.0 dB | `8f879c6e0e18492348e5cc11c737bda4b5a382f711e25347bb87fd0f5f93b9ff` |
| `mech_modifier_up_2.wav` | S1 | 2127600..2130480 | x1.00 | -3.0 dB | `e8410a89735d68105afec7014492d6d2c593421ab83b739f3a1553b6001aae5d` |
| `mech_modifier_up_3.wav` | S1 | 322416..324288 | x1.00 | -3.0 dB | `044006466f32c1c3aa6739e08a5ef2c2df731dfa73fc8c2cceea27fa85a89dcc` |
| `mech_modifier_up_4.wav` | S1 | 1141296..1145135 | x1.00 | -3.0 dB | `7a0c14dd4b6fc563e877d5e12b830f183eb1dbd808991eb6eb9fc8721eb9c833` |

Cut ranges are sample indices of the converted source (mono 16-bit 48 kHz, `afconvert` of macOS 27.0.1 as
recorded by `tools/sounds/import-mechanical.sh`); the same ranges, pitch and gain are in
`tools/sounds/mechanical-cuts.toml` (a test compares both). Files, rows and hashes are rebuilt with
`tools/sounds/import-mechanical.sh`.

Processing beyond the cut (D176): every cut passes a downward expander (threshold = measured noise floor
-34.9 dBFS + 10 dB = -24.9 dBFS, ratio 1:4, 1 ms attack, 15 ms release, 1 ms look-ahead), then the tail is cut
where the gated envelope stays below -60 dBFS for 5 ms, then a 5 ms fade-out. Pitch `x0.84`, `x0.88`, `x0.92`
(space, enter, backspace) is a windowed-sinc resample that lowers the pitch and lengthens the sound; the class
gain `-3.0 dB` (modifier) is applied after the per-class normalisation. S1 is one continuous typing session with no
labelled keys: space, enter and backspace are derived from its 15 lowest-centroid, longest-decay strokes that
alpha does not use, and modifier from the 5 quietest unused downs; the owner's listening test decides.

## Test tools (fetched, not in the repository)

| Path | Source | Licence | Notes |
|---|---|---|---|
| `tools/esctest2/` (git-ignored) | github.com/ThomasDickey/esctest2, commit `2798f12149a19c3295e9b4853ab2da4b2eff1b2b` (pinned in the `justfile`, fetched by `just setup`) | GPL-2.0 | T-ESC test driver, run as a separate process by the test harness only; never vendored, linked or shipped. |

## Test data (not shipped)

Files used only by tests, outside `assets/`, listed for their origin.

| File | Source | Licence | SHA-256 |
|---|---|---|---|
| `crates/inkterm-input/tests/data/xterm-modified-keys-us-apple.tsv` | https://invisible-island.net/xterm/modified-keys-us-apple.html (fetched 2026-11-16), table cells only | Copyright Thomas E. Dickey; table of factual key-to-byte output; generated by xterm vttests/modify-keys.pl (MIT-X11). Test data, not shipped | `a08db028264b79a4db75136d93cb3839de3b1fa366956582478c8317804b7d10` |

## Lottie sources (owner's LottieFiles downloads)

The owner's original files live in `assets/lottie-src/` (git-ignored, never committed). Author,
page and licence were read by the coordinator from each public LottieFiles page (2026-11-20);
each page says "Free to use under the Lottie Simple License" (https://lottiefiles.com/page/license).
The public `lottiefiles.com/free-animation` URL is the primary link; the `app.lottiefiles.com`
download ID is kept as secondary provenance. Shipped copies under `assets/lottie/` get their
own SHA-256 when they are added (today `mark-ok.json`, byte-identical to `like button.json`, so the
same SHA-256, and `mark-fail.json`, see "Lottie (derived)").

| Original (`assets/lottie-src/`) | Shipped as (`assets/lottie/`) | Author | LottieFiles page (primary) | Download ID (secondary) | Licence | Modification | SHA-256 of the original |
|---|---|---|---|---|---|---|---|
| `Loader cat.json` | `loader-cat.json` | Diane Picchiottino | https://lottiefiles.com/free-animation/loader-cat-dWUie0iIVk | https://app.lottiefiles.com/animation/380e0535-52d1-4cfd-b81f-be6c87559eb8 | Lottie Simple License (https://lottiefiles.com/page/license) | Modified: normalised once for velato (3D layer 10 flattened to 2D, D217). | `f29c67a5766dda089af7f6851da0e1ebde16f317c518e1436115aa8750b8c2b9` |
| `Cat feeling love emotionsexpression. Emojisticker animation.json` | `love-cat.json` | Abdul Latif | https://lottiefiles.com/free-animation/cat-feeling-love-emotionsexpression-emojisticker-animation-lr3WdNpMuP | https://app.lottiefiles.com/animation/9f3f2e69-3a0c-4915-aa29-1e7444ccbdbb | Lottie Simple License (https://lottiefiles.com/page/license) | Unmodified (byte-identical). The author's page asks that it not be modified and re-published; it is never baked, normalised or altered. | `cbbe34757b278afff42d66b44be44760374ddb336bacd28f8d4870ff145a9722` |
| `Live chatbot.json` | `ai-buddy.json` | Abdul Latif | https://lottiefiles.com/free-animation/live-chatbot-umPtBW5amb | https://app.lottiefiles.com/animation/6717728c-5b63-4b07-ba46-3b0374dff0c4 | Lottie Simple License (https://lottiefiles.com/page/license) | Unmodified (byte-identical). | `e66487243f2f9222763fa13a562982861a291af258a264cbbc5f066ddf862cbf` |
| `like button.json` | `mark-ok.json` | Amanuel G | https://lottiefiles.com/free-animation/like-button-xR8uq6JUKq | https://app.lottiefiles.com/animation/d510f079-3671-40e5-b199-658fd71d090e | Lottie Simple License (https://lottiefiles.com/page/license) | Unmodified (byte-identical). | `b293af1f1a9a594cc2f46e5394c01dcae72c4d493c65008ee260049fd27f59e3` |
| `Bouncy Fail.json` | `mark-fail.json` | Crimson Motion | https://lottiefiles.com/free-animation/bouncy-fail-pYm8M0IhXD | https://app.lottiefiles.com/animation/c77c9d18-1553-4bd7-96d1-1c37e56f53ee | Lottie Simple License (https://lottiefiles.com/page/license) | Modified: we ship a keyframe-baked derivative (expressions baked into keyframes, `x` and `ef` removed, D246). | `cbd7a6b064bb19826018df09317782261d36cbd39b6b792a42912eb81618943e` |

## Lottie (derived)

| File | Source | Licence | Notes |
|---|---|---|---|
| `assets/lottie/mark-fail.json` | `assets/lottie-src/Bouncy Fail.json` (owner's file, Bodymovin 5.7.11, 30 fps, 60 frames, 512x512), SHA-256 `cbd7a6b064bb19826018df09317782261d36cbd39b6b792a42912eb81618943e` | Lottie Simple License (https://lottiefiles.com/page/license), "Bouncy Fail" by Crimson Motion (see "Lottie sources"); a keyframe-baked derivative (D246) | Derived by `scripts/lottie-bake-fail.mjs`. Output SHA-256 `7dab24f3b7f0a0eb8eb306a7fb4b5df89942953711b5c1a3424ee37a102546c3`. The 8 After Effects expressions (the "Bounce & Drop" inertial bounce on o/r/p/s of layers "Circle 1" and "Circle 2") are baked so that a renderer without expression support (velato 0.12) shows the bounce. Only the scale expression is active (inertial bounce enabled, amp 0.8, freq 4, decay 8); the o/r/p expressions evaluate to the plain value, so their `x` is dropped and their values are unchanged. Scale of both layers is now one linear keyframe per frame 0..59. All `x` keys and the `ef` effect arrays are removed; the rest of the JSON is identical to the source. |

Regenerate (the script verifies the source hash and self-checks the result):

```
env -i PATH=/opt/homebrew/bin:/usr/bin:/bin node scripts/lottie-bake-fail.mjs "assets/lottie-src/Bouncy Fail.json" assets/lottie/mark-fail.json
```

## Guide clips

`assets/guide/*.mp4` are screen recordings of Inkterm itself, made by the owner on 2026-12-10
and cut with ffmpeg (H.264, 960 px wide, 30 fps, no audio). They show only Inkterm's own
window and sample text, and are under the project licence (MIT OR Apache-2.0).

| File | Shows |
|---|---|
| `follow.mp4` | The lamp follows the cursor while typing (daylight sheet). |
| `fall.mp4` | Ctrl+L: the letters fall off the page (lamp theme). |
| `carry.mp4` | Option + click: the lamp carried with the mouse. |
| `daylight.mp4` | Ctrl+L on the daylight sheet. |
