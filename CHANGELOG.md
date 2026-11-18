# Changelog

All notable changes to Inkterm are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - Unreleased

First public release.

### Added

- Terminal core (M1): login shell on a PTY with `TERM=xterm-256color`, VT100/VT220/xterm
  emulation on `alacritty_terminal` 0.26.0 behind an own wrapper and pre-parser, truecolor,
  Unicode with wide characters, combining marks and emoji, scrollback with reflow on resize,
  GPU rendering through wgpu (Metal) with an own glyph atlas, font fallback and procedural box
  drawing, block, braille and Powerline glyphs.
- Skin (M2): paper texture, ink model with stable per-glyph seeds, the bottom lamp (default)
  and the fan lamp, `lamp` and `daylight` themes, muted ink palette or exact colours, plain
  mode, typewriter guide cursor with blinking, Reduce Motion and Increase Contrast support.
- Interaction and protocols (M3): character, word, line and rectangular selection with copy on
  select, paste protection with bracketed paste, search with regex, mouse reporting in all
  modes and encodings, focus events, synchronized output, OSC 8 hyperlinks and URL detection,
  OSC 52 clipboard (read off by default), kitty keyboard protocol and `modifyOtherKeys`, colour
  queries, drag and drop, carrying the lamp with Option+click.
- Application shell (M4): windows, tabs and splits in one surface, native menus, quick bar,
  profiles, TOML configuration with live reload and an error banner, font zoom, IME, Option as
  Meta, Secure Keyboard Entry, close confirmations, command-line flags, single instance over a
  local Unix socket and Apple Events, Finder services for folders, context menu, Export Text,
  Print, session restore, `Inkterm.app` bundle with an original icon.
- Extras (M5): shell integration for zsh, bash and fish (prompt marks, prompt jumps, select
  command output, failed-command marks, command-finished notifications, OSC 7), kitty graphics,
  iTerm2 inline images and sixel with size and memory limits, hotkey drop-down window that also
  appears over fullscreen Spaces, synthesised typewriter sounds (off by default).
- Hardening (M6): fuzz targets for the PTY stream, kitty graphics, sixel, iTerm2 OSC 1337, the
  key encoder and the config parser; scripted vttest sections; panic records in `inkterm.log`;
  universal (arm64 + x86_64) build with an ad-hoc signed DMG (`just dist`); pre-release
  security audit (`docs/SECURITY-AUDIT.md`); dual `MIT OR Apache-2.0` licence, `NOTICE`,
  `README.md`, `CONTRIBUTING.md`, `SECURITY.md` and this changelog.

### Security

- An IPC request from another process that would run a command opens a confirmation dialog
  with the exact command, its folder and the requesting process first; Cancel is the default.
- Zero-width marks (combining marks, ZWJ, variation selectors) are capped at 16 per cell, so a
  flood of marks cannot stall rendering.
- A panic in a PTY thread closes only its pane.
- `just dist` builds remap source paths so no build-machine home path ships in the binary.

[Unreleased]: https://github.com/<GITHUB_USER>/<REPO>/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/<GITHUB_USER>/<REPO>/releases/tag/v0.1.0
