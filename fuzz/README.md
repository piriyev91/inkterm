# fuzz/

`cargo-fuzz` targets (SPEC 10, suite T-FUZZ): `pty_stream`, `kitty_graphics`, `sixel`,
`iterm_osc1337`, `key_encoder`, `config_parser`. Seed corpora are in `corpus/<target>`.
Run with `just fuzz <target> [secs]`, `just check-long` (2 min per target) and
`just fuzz-gate` (30 CPU-minutes per target). Details, input formats and the pinned nightly
toolchain (D103): `docs/TESTING.md`, section T-FUZZ. This crate is not part of the workspace.
