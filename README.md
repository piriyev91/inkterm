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

## Using Inkterm

The gestures that make Inkterm different from other terminals. On the first launch a short
guide window shows the main ones with clips; it opens again from **Help > Inkterm Guide**
(Cmd+Shift+/). Every keyboard shortcut can be rebound in `[keybindings]`;
`inkterm --list-actions` prints the full list.

### The lamp and the page

| Gesture | What it does |
|---|---|
| **Ctrl+L** (or `clear`) | Clears the screen: the letters fall off the page. |
| **Option + click** on the lit area | Picks the lamp up: it follows the mouse until you type or press Esc, then goes back to the cursor. |
| **Option + Shift + click** | The same in programs that use the mouse (tmux, herdr, vim, htop), where a plain Option-click goes to the program. |
| **Option + drag** | Rectangular (block) selection. |
| **Cmd+L** | Lamp on / off. |
| **Cmd+Shift+L** | Lamp theme / daylight theme. |
| **Cmd+Option+[ / ]** | Narrows / widens the light. |
| **Cmd+Option+, / .** | Tilts the light left / right. |
| **Cmd+Shift+P** | Plain mode: every effect that affects legibility off, one switch. |
| **Round button** on the right edge (or View > Change Weather) | Weather: clear, rain, snow. Rain and snow fall only where the lamp does not light the page (everywhere in daylight); drops splash, snow piles up and melts. Off while Reduce Motion is on. |

### Weather

![The weather button: rain splashing, then snow, outside the lamp's light and on daylight paper](docs/readme/weather.gif)

The small round button in the middle of the window's right edge (or **View > Change Weather**)
cycles the weather: clear, rain, snow.

- Rain and snow fall only where the lamp does not light the page; in daylight, and with the
  lamp off, they fall over the whole sheet.
- Drops splash when they hit the bottom. Snow piles up along the bottom and now and then melts
  away; switching back to clear melts what is left.
- Their colours are picked per sheet (light rain and white snow on dark sheets, deep blue rain and
  outlined snow on paper), so both stay visible with any theme.
- The choice is saved as `effects.weather` (`clear`, `rain` or `snow`) and is also in
  Settings > Appearance. It is off while macOS Reduce Motion or plain mode is on.

### Mouse

| Gesture | What it does |
|---|---|
| Drag / double click / triple click | Selects characters / a word / a line (copied on select). |
| **Shift + drag** | Selects text in programs that use the mouse. |
| **Cmd + click** | Opens a link (OSC 8 or a detected URL). |

### Commands and output

These need the [shell integration](#shell-integration).

| Shortcut | What it does |
|---|---|
| **Cmd+Up / Cmd+Down** | Jumps to the previous / next prompt. |
| **Cmd+Shift+A** | Selects the last command's output. |
| **Cmd+F**, **Cmd+G / Cmd+Shift+G** | Search, next / previous match (Cmd+Option+R regex, Cmd+Option+C case). |
| **Cmd+K** / **Cmd+Option+K** | Clears the buffer / the scrollback. |
| **Cmd+S** / **Cmd+P** | Saves / prints the text. |

### Tabs, splits and workspaces

| Shortcut | What it does |
|---|---|
| **Cmd+T** / **Cmd+N** | New tab / new window. |
| **Cmd+D** / **Cmd+Shift+D** | Splits right / down. |
| **Cmd+Option+Arrows**, **Cmd+[ / ]** | Moves between panes. |
| **Cmd+Ctrl+Arrows** | Resizes the pane. |
| **Cmd+Shift+Enter** | Zooms the pane. |
| **Cmd+1..9**, **Cmd+Shift+[ / ]** | Goes to a tab (hold Cmd to see the numbers in the sidebar). |
| **Cmd+B** / **Cmd+Shift+E** | Shows / focuses the session sidebar. |
| **Cmd+Shift+N**, **Cmd+Ctrl+1..9** | New workspace, goes to a workspace. |
| **Cmd+,** | Settings. |
| **Cmd+Shift+/** | Opens the guide window (Help > Inkterm Guide). |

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

## Updates

Inkterm updates itself with [Sparkle](https://sparkle-project.org). Once a day it checks the
newest GitHub release; when there is a new version it shows what changed and installs it only
when you click **Install Update**. **Inkterm > Check for Updates…** checks at once. Every
update is verified against the project's EdDSA signing key before it is installed.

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
