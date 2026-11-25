# Inkterm

Inkterm is a native macOS terminal emulator written in Rust. It aims at the functional scope of
Terminal.app and the iTerm2 core, and draws the terminal as typewriter text on a sheet of paper
lit by a warm lamp that follows the cursor. One switch ("plain mode") removes every effect that
affects legibility.

Version 0.1.0. macOS 14 or later, Apple Silicon and Intel.

<!-- Screenshots: to be added before publication. -->

## Features

- **Terminal core**: login shell on a PTY, VT100/VT220/xterm emulation on
  `alacritty_terminal`, truecolor, Unicode with wide characters, combining marks and emoji,
  scrollback (10 000 lines by default) with reflow on resize, mouse reporting (SGR, SGR-pixel,
  UTF-8), bracketed paste, focus events, synchronized output.
- **Keyboard**: legacy xterm, `modifyOtherKeys` and the kitty keyboard protocol; Option as Meta
  per side; IME with inline pre-edit text; Secure Keyboard Entry.
- **Look**: paper, ink and lamp rendered on the GPU (wgpu, Metal); `lamp` (dark) and
  `daylight` themes; a muted ink palette or exact colours; plain mode; the lamp can be picked up
  with Option+click ("carry") and put back by typing or Esc. Respects Reduce Motion and
  Increase Contrast.
- **Windows**: multiple windows, tabs, splits in any depth with directional focus, zoom and
  equalise, native fullscreen, session restore of windows, tabs, splits and folders (no
  scrollback content).
- **Selection and search**: character, word, line and rectangular selection, copy on select
  (default on), search over screen and scrollback with literal or regex matching.
- **Links**: OSC 8 hyperlinks and detected URLs, opened with Cmd+click only.
- **Clipboard**: OSC 52 write; OSC 52 read is off by default and asks every time when enabled.
- **Shell integration** for zsh, bash and fish: prompt marks (OSC 133), jump to the previous or
  next prompt, select the last command output, failed-command marks, a "command finished"
  notification for long commands, and working-directory tracking (OSC 7).
- **Images**: kitty graphics, iTerm2 inline images and sixel, anchored to the text and limited
  in size and memory.
- **Hotkey window**: a drop-down window on a global hotkey, also over another app's fullscreen
  Space. Off by default.
- **Sounds**: typewriter key and bell sounds, original and synthesised. Off by default.
- **macOS integration**: native menus, single instance, "New Inkterm Window / Tab at Folder"
  Finder services, Export Text, Print.

## Install

Inkterm is not notarized and has no Developer ID signature; releases are ad-hoc signed. macOS
Gatekeeper therefore blocks the first launch until you allow it.

### DMG

1. Download `Inkterm-<version>.dmg` from the releases page of `https://github.com/<GITHUB_USER>/<REPO>`.
2. Open the DMG and drag `Inkterm.app` to `Applications`.
3. Start Inkterm once. When macOS refuses to open it, open System Settings > Privacy & Security
   and click "Open Anyway" for Inkterm.

### Homebrew

Inkterm is distributed as a cask in the project's own tap (not `homebrew/cask`). The tap and
cask names are placeholders until publication:

```sh
brew install --cask <GITHUB_USER>/<TAP>/inkterm
```

The cask does not remove the quarantine attribute; it prints the Gatekeeper steps above.

### Build from source

Requirements: macOS 14+, Rust 1.91 or newer (the project is developed with 1.98.1),
[`just`](https://github.com/casey/just), Xcode command line tools.

```sh
git clone https://github.com/<GITHUB_USER>/<REPO> inkterm
cd inkterm
just run                 # build and run a release build from the tree
just bundle              # target/release/Inkterm.app (host architecture, ad-hoc signed)
```

`just dist` builds the universal (arm64 + x86_64) `Inkterm.app` and a DMG in
`target/dist-pkg/`. It needs `rustup` with toolchain 1.98.1 and both macOS targets
(see `CONTRIBUTING.md`).

## Configuration

The configuration is one TOML file:

- `$XDG_CONFIG_HOME/inkterm/inkterm.toml`, by default `~/.config/inkterm/inkterm.toml`;
- **Settings...** (Cmd+,) opens it in the default editor and creates a fully commented default
  file if none exists;
- `inkterm --print-default-config` prints that commented default with every key and its range;
- `inkterm --config PATH` uses another file.

Every key is optional. The file is reloaded on save. An invalid file never crashes the app:
the last good configuration stays active and a banner shows the file, line and message. Numeric
values outside their range are clamped with a warning.

```toml
[appearance]
theme = "lamp"              # lamp | daylight
plain = false               # true removes every legibility-affecting effect

[font]
family = "Courier Prime"
size = 15.0

[colors]
mode = "ink"                # ink (muted palette) | exact

[sound]
enabled = false

[hotkey_window]
enabled = false
key = "ctrl+grave"

[keybindings]
"cmd+shift+d" = "split_down"

[profiles.work]
cwd = "~/src"
```

- **Profiles** (`[profiles.<name>]`) override font, colours, theme, lamp, ink, command, cwd,
  environment and scrollback. Choose one with `--profile NAME` or "New ... with Profile".
- **Keybindings**: every shortcut can be rebound; `inkterm --list-actions` prints the action
  names with their default chords.
- **Command line**: `inkterm [--config PATH] [--profile NAME] [--working-directory DIR]
  [-e CMD ARGS...]`, `--version`, `--help`. When Inkterm is already running, the command opens
  a new window in the running instance.

Common shortcuts: Cmd+T new tab, Cmd+D / Cmd+Shift+D split right / down, Cmd+F find,
Cmd+L lamp on/off, Cmd+Shift+L lamp / daylight theme, Cmd+Shift+P plain mode,
Cmd+Up / Cmd+Down previous / next prompt, Cmd+Shift+/ help.

## Shell integration

Inkterm injects the integration automatically into zsh and into a bare `bash` (one started
without arguments) that runs in a pane. Set `shell_integration.inject = false` in your config to
opt out. Fish and a login bash are not injected: for those, and when injection is off, add the
integration to your rc file yourself. Print the line to append with
`inkterm shell-integration zsh`, `inkterm shell-integration bash` or
`inkterm shell-integration fish`, or add it by hand:

```sh
source '/Applications/Inkterm.app/Contents/Resources/shell-integration/inkterm.zsh'
```

Adding the line while injection is on is safe: the script guards against a double load.

From an installed app, run the binary inside the bundle, for example
`/Applications/Inkterm.app/Contents/MacOS/inkterm shell-integration zsh`. The scripts live in
`Inkterm.app/Contents/Resources/shell-integration/`. They are active only inside Inkterm
(`TERM_PROGRAM=Inkterm`) and never change how your prompt looks.

With the integration loaded you get prompt jumps (Cmd+Up / Cmd+Down), Select Command Output
(Cmd+Shift+A), a red mark next to failed commands, new tabs and splits in the current folder,
and a notification when a command that ran longer than `shell_integration.notify_after_s`
(30 s by default) finishes in a pane you are not looking at.

Vim highlights code out of the box when you have no vimrc of your own: with the integration
loaded, `VIMINIT` points at a bundled vimrc (syntax on, the Inkterm colour scheme, light or dark
with the scheme). A vimrc of yours in `~/.vimrc`, `~/.vim/vimrc` or `$XDG_CONFIG_HOME/vim/vimrc`
always wins, and nothing is written to your files. Turn it off with
`shell_integration.editor_defaults = false`; new shells only.

## Security model

Terminal output is treated as untrusted input. In short:

- **No network access.** Inkterm opens no network connection: no update check, telemetry,
  crash upload or font download. Updates come only as a new DMG or through the Homebrew tap.
- **Local IPC only.** The single-instance socket is a Unix domain socket in a per-user
  directory (`$TMPDIR/inkterm-<uid>/`, modes 0700 / 0600), restricted to the same user. A
  request from another process to open a window that runs a **command** shows a confirmation
  dialog with the exact command, its folder and the requesting process; Cancel is the default.
- **Clipboard and paste**: OSC 52 read is off by default and confirmed per read when enabled;
  pasted text cannot end bracketed paste early, and multi-line or control-character pastes are
  shown for confirmation first.
- **Links** open only on Cmd+click and only for the schemes in `links.schemes`; `file://`
  targets are revealed in Finder, never executed.
- **No echo-back** of attacker-controlled strings (title report, DECRQSS), size limits on every
  escape sequence and image, and kitty file transfer off by default.
- **Logs** never contain terminal content, pasted text or clipboard data unless you set
  `INKTERM_LOG=trace`.

See [`SECURITY.md`](SECURITY.md) to report a vulnerability and
[`docs/SECURITY-AUDIT.md`](docs/SECURITY-AUDIT.md) for the pre-release audit.

## Troubleshooting

- **Log file**: `~/Library/Logs/Inkterm/inkterm.log` (directory mode 0700, file mode 0600).
  The level comes from `INKTERM_LOG` (`error`, `warn`, `info` (default), `debug`, `trace`).
  A file larger than 8 MiB is renamed to `inkterm.log.1` at the next start.
- **Crashes**: a panic writes one record to the same `inkterm.log` (time, thread, source
  location, the start of the message and a backtrace) before the app exits, including panics
  in places that abort. Attach this record when you report a crash, and check it first: the
  message start can contain text from the terminal.
- **"Inkterm can't be opened"**: see the Gatekeeper steps under [Install](#install).
- **Configuration has no effect**: look for the error banner in the window; it names the file,
  line and problem. `inkterm --print-default-config` shows the valid keys.
- **Prompt jumps or command marks do not work**: load the shell integration (above) and open a
  new tab; without marks, Cmd+Up / Cmd+Down scroll one line.
- **The hotkey does nothing**: the hotkey window is off by default; set
  `hotkey_window.enabled = true`. No Accessibility permission is needed.
- **No sound**: sounds are off by default (`sound.enabled = true`). They are muted while Secure
  Keyboard Entry is on unless `sound.mute_on_secure_input = false`.
- **Session state**: `~/Library/Application Support/Inkterm/session.json`; delete it (with
  Inkterm closed) to start without restoring windows, or set `window.restore = false`.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Changes are listed in
[`CHANGELOG.md`](CHANGELOG.md).

## Licence

Licensed under either of

- Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE))
- MIT License ([`LICENSE-MIT`](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in the work by you, as defined in the Apache-2.0 licence, shall be dual licensed as above,
without any additional terms or conditions.

The bundled Courier Prime font is under the SIL Open Font License 1.1; see [`NOTICE`](NOTICE)
for all third-party material.
