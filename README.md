# Inkterm

[![CI](https://github.com/piriyev91/inkterm/actions/workflows/ci.yml/badge.svg)](https://github.com/piriyev91/inkterm/actions/workflows/ci.yml)
[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue.svg)](#licence)

![Typing in Inkterm, then Ctrl+L: the lamp follows the cursor and the cleared letters fall](docs/readme/hero.gif)

A terminal for macOS that looks like a typewriter page under a lamp: heavy slab type with
imperfect ink on textured paper, in a dark room where the only light is a warm cone that follows
the cursor. Behind the look it is a full xterm-compatible terminal: login shell over a PTY,
truecolor, scrollback, tabs and splits, search, image protocols and a global hotkey window.

## Features

- **The look**: two themes (lamp and daylight), ink styles, paper texture, a lamp that follows
  the cursor, and a one-switch plain mode that removes every legibility-affecting effect.
- **Terminal**: xterm/VT emulation on `alacritty_terminal`, truecolor, 10 000 lines of
  scrollback, kitty keyboard protocol, modifyOtherKeys, bracketed paste, mouse reporting.
- **Work**: tabs, n-pane splits, a session sidebar with workspaces, profiles, live-reloaded TOML
  configuration, session restore (layout and working directories).
- **Text**: selection with copy-on-select, search with regular expressions, links (OSC 8 and
  detected URLs), a paste guard for multi-line and control-character input.
- **Shell integration**: OSC 133 marks, prompt jumps, command-finished notifications, shell
  scripts for zsh, bash and fish.
- **Images**: kitty graphics, iTerm2 inline images and sixel, with per-pane memory limits.
- **Extras**: a global hotkey drop-down window, typewriter key sounds (off by default), IME,
  Secure Keyboard Entry.

## Requirements

- macOS 14 or later; Apple Silicon or Intel.
- To build: Rust 1.98.1 (`just setup` fetches the pinned crates and the test tools).

## Install

Download `Inkterm-<version>.dmg` from [Releases](https://github.com/piriyev91/inkterm/releases),
open it and drag Inkterm to Applications. The build is ad-hoc signed and not notarised, so the
first launch needs **System Settings > Privacy & Security > Open Anyway** (or
`xattr -d com.apple.quarantine /Applications/Inkterm.app`).

From source:

```sh
just setup
just bundle          # target/release/Inkterm.app
cp -R target/release/Inkterm.app /Applications/
```

## Configuration

The configuration file lives at `~/.config/inkterm/inkterm.toml` (or `$XDG_CONFIG_HOME`). It is
created on first start, reloaded live while the app runs, and every key is documented in
[SPEC.md](SPEC.md) section 7. `inkterm --print-default-config` prints the commented default file
and `inkterm --list-actions` lists every bindable action with its default chord.

## Shell integration

```sh
eval "$(inkterm shell-integration zsh)"    # or bash, fish
```

Add that line to your rc file; it enables prompt marks, prompt jumps and command-finished
notifications. The scripts are inert unless `TERM_PROGRAM=Inkterm`.

## Documentation

- [SPEC.md](SPEC.md): the product specification, the visual design and the test plan.
- [ARCHITECTURE.md](ARCHITECTURE.md): the crates and how they connect.
- [docs/](docs/): the repository map, deviations, parity audit, performance records, CI and
  release process, and the per-milestone work specs.

## Status

Pre-1.0. The look, the terminal core, the application shell and the extras are implemented and
tested; the release readiness work (fuzzing, soak, security audit) is tracked in SPEC.md
section 11.

## Licence

Dual licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Third-party assets and their licences are listed in [NOTICE](NOTICE) and
[assets/ASSETS.md](assets/ASSETS.md).
