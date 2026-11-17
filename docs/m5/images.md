# Inline images: manual checklist (FR-IMG-1..4)

Everything below is also covered headlessly (`sh tests/tools/m5/images.sh`); this list is for the owner's
eyes and the real tools. The three tools were not installed on the build machine and were not run
(`brew install kitty libsixel` gives `kitty` and `img2sixel`; `imgcat` is the iTerm2 utility script, any
imgcat speaking OSC 1337 works). The scene of step 0 was rendered in a real window headlessly (`images.sh shot`).

## Clean state (before every check)
Inkterm is single-instance. Quit it and start a fresh one with logging:
```sh
pkill -x inkterm; pkill -f Inkterm.app; cd ~/Documents/inkterm && INKTERM_LOG=info cargo run -p inkterm-app
```
Run the commands below inside that window. The log is `~/Library/Logs/Inkterm/inkterm.log`; images never
log their content, so a failure shows only as a missing image (see "Reading the log").

## 0. Sample image and built-in scene (no tools needed)
```sh
sh ~/Documents/inkterm/tests/tools/m5/images.sh png /tmp/inkterm-sample.png && sh ~/Documents/inkterm/tests/tools/m5/images.sh scene all
```
Expected: a small gradient (kitty), a red block (sixel) and a larger gradient (iTerm2), each followed by its
"after the ..." line directly below the image (cursor rules D90). Lamp lights the images like paper.

## 1. kitty graphics: `kitty +kitten icat`
```sh
kitty +kitten icat --transfer-mode=stream /tmp/inkterm-sample.png
```
(`--transfer-mode=stream` is direct transmission `t=d`; file transfer `t=f/t/s` is off by default, `icat`
detects that and falls back to stream.) Expected: the 64 x 48 gradient with a white border at the cursor,
prompt below it. Then `kitty +kitten icat --clear` removes it.

## 2. iTerm2 protocol: `imgcat`
```sh
imgcat /tmp/inkterm-sample.png
```
Expected: the same picture, shown scaled to its natural size, prompt below it.

## 3. sixel: `img2sixel`
```sh
img2sixel /tmp/inkterm-sample.png
```
Expected: the picture in up to 256 colours (`images.sixel_color_registers`), prompt on the line below.
`printf '\e[c'` answers `...?62;4;22c`, i.e. DA1 advertises sixel while `images.enabled` is on.

## 4. Scroll, clip, resize
After any image above: print 30 lines (`seq 30`) - the image scrolls up with the text and is cut at the top edge
(partly visible rows stay drawn), scroll back with the wheel and it returns whole. Split the window
(Cmd+D): the image is clipped by the pane edge. Zoom (Cmd+Plus / Cmd+Minus) or drag the window to a Retina
and a non-Retina display: the image stays anchored to its cell; natural-size images (kitty, sixel) keep their pixel size; the iTerm2 image (width=12 cells) follows the cell size (D97).
`clear` removes the visible images; `printf '\e[3J'` drops the ones in scrollback.

## 5. Config (live reload, `~/.config/inkterm/inkterm.toml`)
```toml
[images]
enabled = false
```
Save: new `icat`/`imgcat`/`img2sixel` output draws nothing and shows no garbage, DA1 no longer lists sixel.
Set `enabled = true` and `memory_limit_mb = 1`: showing a few large photos in a row evicts the oldest
(it disappears from scrollback); the newest stays. Set `memory_limit_mb = 0`: images are refused.

## Reading the log
`grep -iE 'image|config applied' ~/Library/Logs/Inkterm/inkterm.log | tail`. `config applied to the window`
after saving the file confirms the reload reached the panes. A decode failure or over-limit image is dropped
without a banner (kitty gets an error reply); the log has no per-image line.
