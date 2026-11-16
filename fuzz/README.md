# fuzz/

`cargo-fuzz` targets (SPEC 10, suite T-FUZZ). Empty in M0: targets arrive with the code they
cover, per milestone:

| Target | Arrives in |
|---|---|
| PTY stream into pre-parser + core with interleaved resizes | M1 |
| Key encoder | M1 (legacy), M3 (kitty, modifyOtherKeys) |
| Kitty graphics parser, sixel decoder, iTerm2 OSC 1337 | M5 |
| Config parser | M4 |

Corpora are checked in next to their targets. Gate: 2 CPU-minutes per target in
`just check-long`, 30 CPU-minutes per target at M6. `cargo-fuzz` is installed only after the
owner agrees (SPEC 13.11).
