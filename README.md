# Inkterm

[![CI](https://github.com/piriyev91/inkterm/actions/workflows/ci.yml/badge.svg)](https://github.com/piriyev91/inkterm/actions/workflows/ci.yml)
[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue.svg)](#licence)

![Typing in Inkterm, then Ctrl+L: the lamp follows the cursor and the cleared letters fall](docs/readme/hero.gif)

**The terminal that reacts.** Inkterm looks like a typewriter page under a lamp, and it is alive:
the light follows your cursor, cleared letters fall off the page, snow piles up at the bottom, and
when Claude Code needs you, the window tells you which session is waiting, why, and for how long.

Behind the look it is a full xterm-compatible terminal for macOS: truecolor, tabs and splits,
workspaces, search, image protocols and a global hotkey window, drawn on the GPU in Rust.

**[User guide](docs/GUIDE.md)**: every gesture, shortcut and game, configuration and shell
integration.

**[Download](https://github.com/piriyev91/inkterm/releases)** ·
[Claude Code](#made-for-claude-code) · [Looks](#forty-one-looks) ·
[SSH](#ssh-in-one-click) · [Things to play with](#things-to-play-with) · [Install](#install)

## Made for Claude Code

![Four sessions in the sidebar: one works, one is done, two wait for an answer; a robot, a bell and a party popper play in the corner](docs/readme/claude-status.webp)

Run Claude in as many tabs as you like. You no longer have to click through them to find the one
that stopped to ask something.

- **See who waits for you.** Every session shows its state in the sidebar: working, waiting with
  the reason and the time ("permission 3m"), done, or failed. Tabs you
  have not looked at since the launch count too.
- **Cmd+J takes you there.** It jumps to the session that has waited the longest, in any window.
  Press it again for the next one. The **N waiting** pill in the sidebar does the same.
- **The lamp points the way.** When a session has waited for 30 seconds, the lamp shakes and leans
  its light to that row in the sidebar, once a minute and never while you type.
- **A little company in the corner.** 62 animations react to what Claude is doing: a robot or a
  brain while it thinks, a bell when it needs you, confetti when it is done, a skull or a bug when
  it fails. A new one is picked at random each time, or pin your favourites in Settings.
- **It notices you, too.** Late at night an owl or a ghost may show up; after two hours, a coffee.
- **Your sessions can outlive the window.** Turn on **Keep sessions after quit** and Claude keeps
  working while Inkterm is closed. Enable **Claude resume** as well, and conversations come back in
  their own panes after a reboot.

There is nothing to configure for the states: Claude Code 2.1.295 or later reports them by itself.
Any other tool that speaks the OSC 7501 program status protocol works the same way. Press
**Cmd+B** if the sidebar is hidden.

## Forty-one looks

![Nine terminal windows: warm brown, blueprint blue with a grid, emerald, darkroom red, amber with scan lines, green and violet, indigo with stars, parchment, pink](docs/readme/themes.webp)

Pick one in **Settings > Scheme**. The lamp lights every one of them, and each brings its own paper,
ink and light.

- **Dusk**, **Emerald** and **Darkroom**: a warm brown night, green marble with gold, a red safelight.
- **Blueprint** has its drafting grid, **Phosphor** the scan lines of an old amber monitor.
- **Aurora** has two lights, green and violet. In **Cosmos** the stars come out where the lamp does
  not reach.
- **Parchment** and **Sakura** are light: an old manuscript and pale pink paper.
- **Paper** and **Night** are the originals, and take any paper colour you like.

Thirty more came later, 29 of them with a picture behind the text:

![Twelve terminal windows with a picture behind the text: fireflies in a forest, black marble with gold, the Baku skyline, a nebula, sky lanterns, a pink dawn, burning hills, crystals, northern lights, maple leaves, a geode, gold-mended stone](docs/readme/picture-themes.webp)

- **Night scenes**: Firefly, Baku, Highlands, Rain, Lanterns, Mushroom, Lagoon, Polar, Bamboo, Hanami,
  Maple, Meteor, Yanardag, Nebula, Abyss, Caspian, Sahara.
- **Stone and light**: Onyx, Magma, Crystal, Malachite, Lapis, Geode, Kintsugi, Garnet.
- **Drawn by hand**: Shebeke, Chalkboard, Circuit, and the light ones, Dawn and Newsprint.

The picture turns soft and dim behind letters, so text stays easy to read. **Settings > Appearance >
Background** has the blur, the strength, that calm behind text, and how dark it gets where the lamp
does not reach.

## SSH in one click

![Hosts, gateways and logins in the sidebar; the form of a host with the whole way written under it: jump server, PAM server, host](docs/readme/hosts.webp)

Servers behind a jump server, a PAM gateway or both: set the way and your login up once, then click.

- **One login, saved once.** Domain, user and password; every gateway and host uses it.
- **The way is up to you.** Jump server, PAM, both, up to four servers, or a command of your own such as `tsh`.
  Where a server wants the next `ssh` typed by hand, Inkterm types it.
- **Only the one-time code is left to type**, in a small window. It is never saved.
- **The password stays in the macOS Keychain**, behind Touch ID, and goes only to servers you have agreed to.
  A refused one is not sent again, so an old password does not lock your account.

Start with **Shell > New Gateway...**, or **Shell > New Host...** for a server you reach directly.
[Step by step in the user guide](docs/GUIDE.md#hosts-and-gateways).

## Things to play with

Clear the screen and the letters fall off the page. Pick the lamp up with the mouse and it becomes a
toy: shoot balloons with its beam, or blast the letters themselves and watch them fly home. There
is a ray-traced emerald maze, rain and snow with a plow to clear it, and visitors in the dark
corner: an astronaut, a ninja, a duck that scores your screen, a hunter who shoots at your letters,
in winter Father Frost.

| Lamp game | Letter blast | Emerald maze |
|---|---|---|
| ![Balloons falling around the lamp's narrow beam while it shoots](docs/readme/lamp-game.webp) | ![A blast in the text: some letters are missing and lie at the bottom of the page](docs/readme/letter-blast.webp) | ![A corridor of polished emerald marble with gold veins and a mini map](docs/readme/maze.webp) |

Need to concentrate? **Cmd+Shift+P** turns off every effect that touches legibility, the
animations have their own switches in Settings, and macOS Reduce Motion is respected.

## Features

- **The look**: two themes (lamp and daylight), 41 colour schemes, 29 with a picture, ink styles, paper texture, a lamp that follows
  the cursor, and a one-switch plain mode that removes every legibility-affecting effect.
- **AI sessions**: live state of Claude Code in the sidebar and the pane's corner, Cmd+J to the
  one that waits, sessions that survive a quit and resume after a reboot (both optional).
- **Terminal**: xterm/VT emulation on `alacritty_terminal`, truecolor, 10 000 lines of
  scrollback, kitty keyboard protocol, modifyOtherKeys, bracketed paste, mouse reporting.
- **Work**: tabs, n-pane splits, a session sidebar with workspaces, profiles, live-reloaded TOML
  configuration, session restore (layout and working directories).
- **Hosts**: servers behind jump servers and PAM gateways in the sidebar, one click to connect; passwords
  stay in the macOS Keychain behind Touch ID ([how to set it up](docs/GUIDE.md#hosts-and-gateways)).
- **Text**: selection with copy-on-select, search with regular expressions, links (OSC 8 and
  detected URLs), a paste guard for multi-line and control-character input.
- **Shell integration**: OSC 133 marks, prompt jumps, result marks, command-finished
  notifications; automatic in zsh, scripts for bash and fish.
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

## Updates

Inkterm updates itself with [Sparkle](https://sparkle-project.org). Once a day it checks the
newest GitHub release; when there is a new version it shows what changed and installs it only
when you click **Install Update**. **Inkterm > Check for Updates…** checks at once. Every
update is verified against the project's EdDSA signing key before it is installed.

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
