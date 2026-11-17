# Hotkey window: manual checklist (FR-HK-1..3)

Needs a human: the fullscreen-Space behaviour cannot be verified headlessly.

## Setup
Config file `~/.config/inkterm/inkterm.toml` (`/inkterm/inkterm.toml` when that is set):

```toml
[hotkey_window]
enabled = true
key = "ctrl+grave"
```

Start `target/release/Inkterm.app` or `cargo run -p inkterm-app`. Saving the file applies it live.

Note: the login shell of the panel may print `compinit ... _kubectl ... no such file` (oh-my-zsh cache of the
owner's account); it is not an Inkterm message, ignore it.

## Real press over a fullscreen Space (the important one)
Put Safari in native fullscreen (its own Space) and leave another app (for example Finder) as the one you used
before. With the real keyboard press the hotkey:
- no Space switch: the fullscreen Safari stays on screen and the panel slides down over it;
- typing works at once in the panel (type `echo ok`);
- press the hotkey again: the panel slides away and the previous application (Safari) has the keyboard again
  (type in its address field to check) and its menu bar comes back.
Then read the timing lines (see check 10): each slide logs `target N Hz / achieved M Hz`. On a 120 Hz
display expect `target 120 Hz / achieved 1xx Hz`; the line looks like
`slide Show: frames 25, target 120 Hz / achieved 120 Hz, refresh 8.33 ms, max interval 8.33 ms, failures 0, first frame 9.0 ms after the hotkey`.
`target` is the display's `maximumFramesPerSecond`, `achieved` is measured over the slide. Paste a few lines.

## If the key does nothing (diagnosis)
Stop old instances (`pkill -x inkterm; pkill -f Inkterm.app`), start `INKTERM_LOG=info target/debug/inkterm`, press
the key and run `grep -E 'hotkey|slide' ~/Library/Logs/Inkterm/inkterm.log | tail -15`. Lines in order:
`hotkey service started secure_event_input=..`, `hotkey registered ..` (at start), `hotkey event from Carbon ..`
(the system delivered the press), `hotkey event received by the app ..`, `slide start ..`, `slide Show: .. direction ok`.
The last line present shows where the chain stops. `secure_event_input=true` means another process holds
Secure Input.

## Checks
1. From Safari (normal window, Inkterm in the background): press Ctrl+` (the key left of `1` on an ISO keyboard,
   the key above Tab on ANSI). The panel slides down from the top of the screen under the mouse, full width,
   45% height; paper, ink, lamp fixture at the bottom edge; it takes typing at once. Press again: it slides up.
2. From a fullscreen app (Safari fullscreen): same key. The panel appears over the fullscreen Space, the
   Space does not change, the other app stays frontmost (its title area and menu bar do not change).
3. No Accessibility prompt appears at any point (System Settings > Privacy > Accessibility has no Inkterm entry).
4. Session kept: type `echo kept`, hide, show: the text is still there; `cd /tmp` survives too.
5. hide_on_blur: click into another app: the panel slides away (`hide_on_blur = false` keeps it).
6. Reduce Motion (System Settings > Accessibility > Display): the panel cross-fades (about 150 ms) instead of sliding.
7. Second display: the panel appears on the display under the mouse.
8. Set `enabled = false`: the key stops working at once and nothing is registered; the menu item
   "Hotkey Window" says it is off.
9. Another app holds the key (e.g. set `key` to something taken): a red banner says it could not be registered.
10. Timing: `grep 'slide ' ~/Library/Logs/Inkterm/inkterm.log | tail`: failures 0 and first frame within
    one refresh interval of the hotkey.
