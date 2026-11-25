# Inkterm - baseline behaviour parity audit

Scope: what a user of Terminal.app / iTerm2 / Alacritty / WezTerm / Ghostty expects from a
terminal **by default**, compared with what Inkterm does today (M0-M2 done) and what SPEC.md
schedules. Written 2026-11-16 against the working tree; no project file other than this one
was changed.

## Method and confidence

- **Alacritty** (alacritty/alacritty, Apache-2.0/MIT), **WezTerm** (wez/wezterm, MIT) and
  **Ghostty** (ghostty-org/ghostty, MIT) were shallow-cloned and read: default config structs,
  default key/mouse bindings, event handling. Source pointers are paths relative to each repo
  (`A:` Alacritty, `W:` WezTerm, `G:` Ghostty). Function and constant names are given where line
  numbers would rot.
- **Terminal.app** and **iTerm2**: documented / remembered behaviour only (iTerm2 is GPL: no
  code was read or taken). Marked `(doc)` and NOT source-verified; treat as leads.
- **Inkterm now** comes from reading `crates/inkterm-app`, `-render`, `-input`, `-term` and
  from one run of the release binary (`--render-occluded --focus off --shot-after`), which
  confirmed the unfocused hollow cursor and the focus dim. Nothing else was exercised
  interactively (no key repeat, IME or trackpad test): items depending on that say so.
- Status legend: PRESENT / MISSING-CHEAP (basic expectation, under about half a day, no design
  decision) / MISSING-SCHEDULED (spec milestone Mx) / MISSING-NOT-IN-SPEC (spec gap, milestone
  proposed) / TRADE-OFF (owner decision). MISSING-CHEAP is judged on effort, not on the
  milestone: an item the spec schedules for M3 can still be cheap.

## Audit table

### Cursor

| ID | Behaviour | Reference defaults | Inkterm now | SPEC | Status |
|---|---|---|---|---|---|
| CUR-1 | Blink by default, interval, DECSCUSR + mode 12 | A: `blinking = Off`, 750 ms, timeout 5 s (`config/cursor.rs`). W: steady block, `cursor_blink_rate` 800 (`config.rs`, `DefaultCursorStyle`). G: `cursor-style-blink` null = blinks, honours mode 12, 600 ms (`renderer/Thread.zig` `CURSOR_BLINK_INTERVAL`). Terminal.app, iTerm2: blink off by default (doc) | Never blinks for the default skin; only a DECSCUSR-requested blinking shape blinks (`app.rs` `update_content`: gated on `cursor_style_requested`), so mode 12 alone does nothing either. Another agent is fixing this now | 3.8 on by default, 1000 ms, T-BLINK | PRESENT |
| CUR-2 | Blink restarts solid on key / output / cursor move, resumes after idle | A: `update_cursor_blinking` (`event.rs`) re-armed on input. G: `reset_cursor_blink` (`Thread.zig`) | No blink state machine yet | 3.8 rules, T-BLINK | PRESENT |
| CUR-3 | DECSCUSR 0..6 shapes, DECTCEM hide | All honour; default shape is a block | Honoured (`convert::cursor`); default shape is the type-guide skin by design | 3.8 | PRESENT |
| CUR-4 | Hollow steady outline when unfocused | A: `unfocused_hollow = true`. G: `.block_hollow` (`renderer/cursor.zig`) | Hollow outline, never blinks (`content.rs` `!c.focused`); confirmed in a screenshot | 3.8 | PRESENT |
| CUR-5 | Focus / unfocus visual state of the window | A, W: cursor change only. G: `unfocused-split-opacity` 0.7 (splits). Terminal.app dims title bar (doc) | Scene dims to 70% over 200 ms, flicker stops (`skin.set_focused`); focus events 1004 sent to the app | 3.3, 3.11 | PRESENT |

### Selection, clipboard, paste

| ID | Behaviour | Reference defaults | Inkterm now | SPEC | Status |
|---|---|---|---|---|---|
| SEL-1 | Drag selects characters | A: `on_left_click` -> `SelectionType::Simple` (`input/mod.rs`). G, W: same | Nothing. `Terminal::start_selection/update_selection/selection_text` exist in `inkterm-term` but the app never calls them | FR-SEL-1, M3 | PRESENT |
| SEL-2 | Double-click word | A: `Semantic`, chars ``,│`|:"' ()[]{}<>\t`` (`alacritty_terminal` `SEMANTIC_ESCAPE_CHARS`). W: `selection_word_boundary` `" \t\n{[}]()\"'`"`. G: `selection-word-chars` (`selection_codepoints.zig`) | Nothing | FR-SEL-1, `[selection] word_separators`, M3 | PRESENT |
| SEL-3 | Triple-click line (follows wraps) | A: `SelectionType::Lines`. W, G: same | Nothing | FR-SEL-1, M3 | PRESENT |
| SEL-4 | Option+drag rectangle | G (macOS): Option (`surface_mouse.zig` `isRectangleSelectState`). A: Ctrl+drag. W: Alt+drag. Terminal.app: Option+drag (doc) | Nothing (and Option+click is reserved for lamp carry) | FR-SEL-1, 3.3.1, M3 | MISSING-SCHEDULED |
| SEL-5 | Shift-click extends | A: right-click / Ctrl+right-click `ExpandSelection` (`config/bindings.rs`). G, W: Shift+click | Nothing; Shift is already routed to "local selection" in `report_mouse` | FR-SEL-1, M3 | PRESENT |
| SEL-6 | Auto-scroll at the edges while dragging | A: `SELECTION_SCROLLING_INTERVAL` 15 ms, step 20 px (`input/mod.rs`). G: `left_drag_autoscroll` | Nothing | FR-SEL-1, M3 | PRESENT |
| SEL-7 | Selection highlight is drawn | All | Renderer has no selection wash (pass A1 slot reserved, 5.6) | 3.9 `#E8B45A` 38%, T-GOLD, M3 | PRESENT |
| SEL-8 | Cmd+C copies (wrapped lines joined, trailing spaces trimmed) | A: Cmd+C `Action::Copy` (`platform_key_bindings`, macOS). W: `commands.rs` `CopyTo(Clipboard)` Cmd+C. G: `clipboard-trim-trailing-spaces` true | Cmd+C is swallowed (`app.rs` `key`: every Cmd chord returns without reaching the PTY) | FR-SEL-2, M3 | PRESENT |
| SEL-9 | Cmd+A select all | G, A: Cmd+A / menu. Terminal.app: Cmd+A | Swallowed | Section 6, FR-MENU-1, M3/M4 | PRESENT |
| SEL-10 | Typing clears the selection | A: `on_terminal_input_start` clears selection and scrolls to bottom (`event.rs`). G: `selection-clear-on-typing` true (`Config.zig`) | n/a | Silent (only "survives scrolling and new output") | PRESENT |
| SEL-11 | Copy-on-select default | W: on, to system clipboard (`inputmap.rs`: mouse-up -> `ClipboardAndPrimarySelection`). iTerm2: on (doc). A: no-op on macOS (no selection clipboard: `clipboard.rs`). G: `primary` = private pasteboard, system clipboard untouched (`Config.zig` `copy-on-select`). Terminal.app: off (doc) | n/a | `selection.copy_on_select = false` | TRADE-OFF |
| SEL-12 | Cmd+V paste: bracketed markers when mode 2004, `\n` -> `\r` otherwise, dangerous control chars stripped, viewport to bottom | A: `paste()` strips ESC and ETX in bracketed mode, `\r\n`/`\n` -> `\r` otherwise (`event.rs`). G: xterm strip list in `input/paste.zig` | Cmd+V swallowed. Mode 2004 is tracked (`InputModes.bracketed_paste`), nothing consumes it. `arboard` is pinned in the workspace but not a dependency of `inkterm-app` | FR-IN-4, SEC-3, M3 | PRESENT |
| SEL-13 | Paste confirmation (multi-line without bracketed paste, control chars) | G: `clipboard-paste-protection` true, bracketed counts as safe (`Config.zig`). iTerm2: multi-line warning (doc). A, W: none | Nothing | SEC-3, `[paste]` keys, M3 | MISSING-SCHEDULED |
| SEL-14 | OSC 52 clipboard write | G: `clipboard-write` allow, read `ask`. A: `terminal.osc52` default copy-only | `TermEvent::ClipboardStore` is matched and dropped (`app.rs` `pane_events`) | FR-VT-6, SEC-2, M3 | MISSING-SCHEDULED |
| SEL-15 | Drag-and-drop files pastes the path | A: `DroppedFile` -> `paste(path + " ")`, unescaped (`event.rs`). G, W, Terminal.app, iTerm2: shell-escaped (doc for the last two) | `WindowEvent::DroppedFile` falls into `_ => {}` | FR-IN-6, M3 | PRESENT |

### Scrolling

| ID | Behaviour | Reference defaults | Inkterm now | SPEC | Status |
|---|---|---|---|---|---|
| SCR-1 | Mouse wheel scrolls the scrollback | A: multiplier 3 (`config/scrolling.rs`). G: discrete 3 (`mouse-scroll-multiplier`). All | 3 lines per notch (`app.rs` `wheel`: `y * 3.0`), 10 000 lines default | FR-VT-3, FR-IN-5 | PRESENT |
| SCR-2 | Trackpad precise (pixel) scrolling | G: precision multiplier 1. A: pixel delta x multiplier 3 (`mouse_wheel_input`, so trackpad is 3x faster than the finger). Terminal.app: 1:1 (doc) | `PixelDelta / cell_h` accumulated in fractions, 1:1 (matches G); not tested by hand | FR-IN-5 | PRESENT |
| SCR-3 | Momentum / inertia | Native NSEvent phases, passed through | `wheel()` ignores the touch phase, so winit's momentum events scroll like any others; not tested by hand | - | PRESENT |
| SCR-4 | Scroll multiplier configurable | A `scrolling.multiplier`; G `mouse-scroll-multiplier` (separate precision / discrete) | Hard-coded 3 | `[scroll] multiplier = 3`, M4 config | MISSING-SCHEDULED |
| SCR-5 | Alt screen without mouse mode: wheel -> arrow keys | A: `ALT_SCREEN \| ALTERNATE_SCROLL` -> `ESC O A/B` (`input/mod.rs`). Terminal.app "Scroll alternate screen" on (doc) | 3 arrows per notch, SS3 under DECCKM (`inkterm_input::alt_screen_wheel_arrows`); always on, DECSET 1007 is not consulted (minor) | FR-IN-5 | PRESENT |
| SCR-6 | Key input returns the viewport to the bottom | A: `on_terminal_input_start`. G: `scroll-to-bottom` `keystroke` default (`Config.zig`) | Yes for encoded keys and IME commit (`key`, `commit`); paste will need the same | - | PRESENT |
| SCR-7 | New output while scrolled back keeps the viewport | G: default `no-output`. A: core keeps offset | Same core behaviour | - | PRESENT |
| SCR-8 | Cmd+Home/End, Cmd+PageUp/PageDown, Shift+PageUp/PageDown, Cmd+Up/Down line scroll | G (macOS): Cmd+Home/End top/bottom, Cmd+PageUp/Down page (`Config.zig` macOS default keybinds). A: Shift+PageUp/Down, Shift+Home/End. W: Shift+PageUp/Down. Terminal.app: Cmd+Home/End, PageUp/Down (doc) | All Cmd chords are swallowed; PageUp/Down/Home/End and Shift+PageUp go to the app. `Scroll::{Top,Bottom,PageUp,PageDown,Lines}` already exist | Section 6 (no milestone named; menus M4) | MISSING-CHEAP |
| SCR-9 | Scroll position indicator (scrollbar) | G: `scrollbar = system` (macOS overlay). Terminal.app, iTerm2: system scroller. A: none. W: `enable_scroll_bar` off | Overlay scrollbar per pane (B-013, `chrome::scrollbar`) | 3.9 scrollbar (4 pt overlay), but no milestone lists it; M2 says "full section 3" | PRESENT |
| SCR-10 | Cmd+K clears the buffer | A: Cmd+K sends `^L` then `ClearHistory`, so the prompt redraws (`platform_key_bindings`). W: `ClearScrollback(ScrollbackOnly)` (`commands.rs`). G: `clear_screen`. Terminal.app, iTerm2: Cmd+K (doc) | Swallowed. No clear API on `Terminal`; ED 3 already handled in `handler.rs` | Section 6, FR-MENU-1 "Clear Buffer" (M4 menus) | PRESENT |
| SCR-11 | Meaning of Cmd+Up/Down | G, Terminal.app: jump to previous / next prompt (`Config.zig` "matches Terminal.app"). Spec: line scroll, with prompt jumps on Cmd+Shift+Up/Down | Swallowed | Section 6 | TRADE-OFF |

### Bell and attention

| ID | Behaviour | Reference defaults | Inkterm now | SPEC | Status |
|---|---|---|---|---|---|
| BEL-1 | Audible bell on BEL | W: `AudibleBell::SystemBeep` default, `NSBeep()` (`window/src/os/macos/connection.rs`). Terminal.app, iTerm2: system alert (doc). G: silent by default (`BellFeatures`: system off, audio off). A: silent | `TermEvent::Bell` -> `tracing::debug!` only (D34) | FR-VT-8, `bell.audio = true`, sample M5 (FR-SND-1) | MISSING-CHEAP (interim `NSBeep`, replaced by the M5 sample) |
| BEL-2 | Visual bell | A: `bell.duration` 0 = off (`config/bell.rs`). Terminal.app / iTerm2: option, flash (doc) | Visual bell pulse: 1.25 at the bell, back to 1.0 over 120 ms, `bell.visual` (D-FIX-03, B-012) | 3.9 pulse +25% 120 ms, `bell.visual = true`; in no milestone | PRESENT |
| BEL-3 | Dock bounce / badge when the app is inactive | G: `attention` on by default = one dock bounce on macOS, plus bell emoji in the title (`BellFeatures`, `Config.zig`). Terminal.app: dock badge (doc) | None | FR-VT-8 "Dock badge", no milestone | MISSING-CHEAP (bounce via winit `request_user_attention`; the badge needs `NSDockTile`, unscheduled) |

### Links

| ID | Behaviour | Reference defaults | Inkterm now | SPEC | Status |
|---|---|---|---|---|---|
| LNK-1 | URL detection, hover underline, pointer change, open | G: `link-url` true, Cmd-click (`Config.zig`). A: default URL hint, mouse highlight with **no** modifier (`ui_config.rs` `Hints::default`). W: `default_hyperlink_rules`, plain click opens (`inputmap.rs`). iTerm2 Cmd-click, Terminal.app Cmd-double-click (doc) | None | FR-LNK-1, SEC-4, M3 | MISSING-SCHEDULED |
| LNK-2 | OSC 8 hyperlinks | All | Core stores ids (`Terminal::hyperlink`); app does not use them | FR-VT-6, FR-LNK-1, M3 | MISSING-SCHEDULED |

### Keyboard and pointer

| ID | Behaviour | Reference defaults | Inkterm now | SPEC | Status |
|---|---|---|---|---|---|
| KEY-1 | Option-as-Meta default | A: `option_as_alt = None`. W: left = Alt, right composes (`send_composed_key_when_left_alt_is_pressed` false / right true). G: unset = both for US layouts, else none (`macos-option-as-alt`). Terminal.app off, iTerm2 per profile "Normal" (doc) | Left Option = Meta, right composes (`OptionAsAlt::OnlyLeft` + encoder), same as WezTerm | FR-IN-2 default `left` | PRESENT |
| KEY-2 | Option+Left/Right jumps a word in the shell | G: default keybinds Opt+Left -> `ESC b`, Opt+Right -> `ESC f` ("natural text editing", `Config.zig`). Terminal.app default mapping (doc) | Sends `CSI 1;3D` / `CSI 1;3C` (`legacy.rs` modifier parameter); stock zsh does not bind these, so the keys print junk or do nothing | Silent | PRESENT |
| KEY-3 | Cmd+Left/Right = line start/end, Cmd+Backspace = kill line | G: Cmd+Left `\x01`, Cmd+Right `\x05`, Cmd+Backspace `\x15` (same block). iTerm2 "Natural Text Editing" preset (doc) | Swallowed (nothing reaches the shell) | Silent (no conflict: Cmd+Left/Right are free in section 6) | PRESENT |
| KEY-4 | Key repeat when a key is held (no accent popup) | G registers `ApplePressAndHoldEnabled = false` at start-up "so repeated key events make it through" (`macos/Sources/App/AppDelegate.swift`). Terminal.app has no popup (doc) | Not set; `set_ime_allowed(true)` routes keys through the text input system, so holding a letter such as `e` or `a` may show the accent chooser instead of repeating. **Unverified**: needs a held-key test | FR-IN-1 (repeat events encoded) | MISSING-CHEAP (verify first) |
| KEY-5 | Hide the mouse pointer while typing | W: `hide_mouse_cursor_when_typing` true (`config.rs`). A, G: false. Terminal.app via the system setting (doc) | Not done | Silent | PRESENT |
| KEY-6 | I-beam pointer over the text; arrow when an app has the mouse | A: `CursorIcon::Text`, `Default` in mouse mode (`display/window.rs`, `input/mod.rs` `cursor_state`). G: `keyToMouseShape` | Never calls `set_cursor`; the pointer stays an arrow | Silent | PRESENT |
| KEY-7 | First click that activates the window | W: swallowed on macOS (`swallow_mouse_click_on_window_focus`, `config.rs`). Terminal.app, iTerm2: only activates (doc). A: delivered | winit default `acceptsFirstMouse = true`: the click is delivered (would start a selection or reach tmux) | Silent | MISSING-NOT-IN-SPEC |
| KEY-8 | Option+click moves the shell cursor | G: `cursor-click-to-move` true. Terminal.app, iTerm2 (doc) | Not implemented | Option+click = lamp carry (3.3.1) | TRADE-OFF |
| KEY-9 | Secure Keyboard Entry | Terminal.app, iTerm2, G (menu) | None | FR-IN-7, M4 | MISSING-SCHEDULED |
| KEY-10 | Automatic secure input / lock cursor at password prompts | W: `detect_password_input` true (`config.rs`). G: lock cursor (`cursor.zig` `password_input`) | None | Silent | MISSING-NOT-IN-SPEC |
| KEY-11 | Cmd+F search | A: Cmd+F `SearchForward`. W: Cmd+F. G: Cmd+F. Terminal.app, iTerm2 | Swallowed. `Terminal::set_search/search_next` exist, no UI | FR-SEA-1, M3 | MISSING-SCHEDULED |

### Window, app shell, session

| ID | Behaviour | Reference defaults | Inkterm now | SPEC | Status |
|---|---|---|---|---|---|
| WIN-1 | Default window size | A: 80x24 (dimensions unset). W: `initial_cols/rows` 80x24 (`config.rs`). G: `window-width/height` 0 = default. Terminal.app 80x24, iTerm2 80x25 (doc) | `cli.rs` default 80x24 | Section 7 `[window] columns = 100, rows = 30` | MISSING-CHEAP (align with spec, or confirm 80x24) |
| WIN-2 | Title follows OSC 0/2 | All | `Title` -> `set_title(sanitize_title)`, `ResetTitle` -> "Inkterm" | FR-VT-6 | PRESENT |
| WIN-3 | Title fallback (process / cwd) and cwd tracking | Terminal.app title shows process and cwd; iTerm2 shows job name (doc). G, W: OSC or process | Fallback title `<foreground process> — <cwd basename>` when no OSC 0/2 title (B-002, D-FIX-13). **Practical trap**: macOS zsh emits OSC 7 only when `TERM_PROGRAM=Apple_Terminal` (`/etc/zshrc` line 74 sources `/etc/zshrc_$TERM_PROGRAM`), so Inkterm gets no cwd from a stock shell and needs the `proc_pidinfo` fallback | FR-WIN-1, FR-PTY-6, FR-SH-3, M4 | PRESENT |
| WIN-4 | New window / tab, close, Cmd+W, Cmd+M | All | Cmd+N (new window), Cmd+T (new tab), Cmd+W (close pane), Cmd+M (minimise) are bound (`keys.rs`, `menu.rs`) | FR-WIN-1, FR-TAB-1, FR-MENU-1, M4 | PRESENT |
| WIN-5 | Close confirmation when a job is running; quit confirmation | W: `window_close_confirmation = AlwaysPrompt`. G: `confirm-close-surface` true (`Config.zig`). Terminal.app, iTerm2 (doc). A: none | Red button and Cmd+Q end the app at once (`finish`), killing the shell and its jobs | FR-PTY-5, M4 | MISSING-SCHEDULED |
| WIN-6 | Right-click context menu | G: `right-click-action = context-menu`. Terminal.app, iTerm2 | Right button is reported to mouse-mode apps, otherwise ignored | FR-MENU-3, M4 | MISSING-SCHEDULED |
| WIN-7 | Font zoom Cmd+= / Cmd+- / Cmd+0 | A: Cmd+0/=/- (`platform_key_bindings`). G, W, Terminal.app, iTerm2 | Not wired; `Renderer::set_font_size` and the relayout path (`scale_changed`) exist | FR-CFG-4, section 6, 3.7 (1 pt steps), M4 | MISSING-CHEAP |
| WIN-8 | Native fullscreen Cmd+Ctrl+F | A: Cmd+Ctrl+F. G: same. All | No shortcut. Green-button behaviour with winit's default window not checked | FR-WIN-1, section 6, M4 | PRESENT |
| WIN-9 | Window restore on relaunch | G: `window-save-state` default (macOS state restoration, `Config.zig`). Terminal.app restores windows (doc). A, W: no | None | FR-WIN-2, M4 | MISSING-SCHEDULED |
| WIN-10 | Resize reflows wrapped lines | A core | Reflow with line-identity mapping (D20-D22), resize reaches the PTY | FR-VT-3 | PRESENT |
| WIN-11 | Size overlay "cols x rows" while dragging | G: `resize-overlay = after-first`, centre, 750 ms (`Config.zig`). Terminal.app, iTerm2 show the size (doc). A, W: none | None. No overlay layer exists yet (banners, search pill, tab bar are the same layer, 5.6 pass B) | Silent | MISSING-NOT-IN-SPEC |
| WIN-12 | Free pixel resize vs cell-snapped | A: `resize_increments` false. G: `window-step-resize` false. Terminal.app, iTerm2 snap (doc) | Free resize, spare pixels become padding | FR-WIN-1 | PRESENT |
| WIN-13 | Native menu bar (Edit/Window, Cmd+, etc.) | All | winit's default app menu only (Services, Hide, Hide Others, Quit) | FR-MENU-1/2, M4 | MISSING-SCHEDULED |
| WIN-14 | IME candidate window at the cursor | A, G: IME area set at the cursor cell | No `set_ime_cursor_area` call anywhere, so macOS places the candidate window at the winit default origin | FR-IN-3, M4 | MISSING-CHEAP |
| WIN-15 | IME marked text drawn at the cursor, dead keys | A draws pre-edit; G: `StyleOptions.preedit` forces a block cursor (`cursor.zig`) | Only `Ime::Commit` is handled; `Ime::Preedit` is dropped, so Japanese / Chinese / Korean composition is invisible. Dead keys end up as a commit. The FR-PTY-4 hold message already writes an overlay into renderer rows, which is a usable pattern | FR-IN-3, T-IME, M4 | MISSING-SCHEDULED |
| WIN-16 | Login shell | A: `/usr/bin/login -flp` plus `exec -a -zsh` (`alacritty_terminal/src/tty/unix.rs`). Terminal.app: login | Same recipe (`sys.rs`: `login -flp`, `argv0 = -zsh`, `.hushlogin` honoured) | FR-PTY-1 | PRESENT |
| WIN-17 | TERM, COLORTERM, LANG | W: `xterm-256color` (`config.rs` `default_term`). A: `alacritty` with fallback. G: `xterm-ghostty`. G queries Cocoa for LANG when launched as an app (`os/locale.zig`) | `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=Inkterm`; `LANG=en_US.UTF-8` fallback when unset (UTF-8 is guaranteed, the system region is not read) | FR-PTY-2 | PRESENT |
| WIN-18 | Mouse reporting modes and focus reporting for tmux / vim | All | All modes and encodings, Shift forces local, focus in/out sent | FR-VT-4, FR-IN-5 | PRESENT |
| WIN-19 | Scrollback size default | A: 10 000. W: 3 500 | 10 000 (`TerminalConfig`) | FR-VT-3 | PRESENT |

## Fix now (MISSING-CHEAP)

Each line: what, how, and the upstream approach it follows. CUR-1/CUR-2 are being fixed by
another agent and are not repeated.

1. **SEL-12 Cmd+V paste.** Read the text with `arboard` (already pinned), scroll to bottom, then
   write `ESC[200~` + text + `ESC[201~` when `InputModes.bracketed_paste`, else the text with
   LF/CRLF -> CR. Strip C0/C1 except TAB/LF/CR (SEC-3; Alacritty `paste()` strips only ESC and
   ETX, Ghostty `input/paste.zig` uses the longer xterm list). Interim rule for SEC-3 (a): an
   unbracketed multi-line paste is refused with a beep until the M3 confirmation sheet exists.
2. **SEL-15 drag-and-drop.** Handle `WindowEvent::DroppedFile`: backslash-escape the path
   (Ghostty / Terminal.app style, not Alacritty's raw path), append a space, push it through
   the SEL-12 path.
3. **SCR-8 scrolling keys.** In `App::key`: Cmd+Home/End -> `Scroll::Top/Bottom`, Cmd+PageUp/Down
   and Shift+PageUp/Down -> `Scroll::PageUp/PageDown` (Shift always; plain PageUp/Down only off
   the alt screen), Cmd+Up/Down -> `Scroll::Lines(+-1)` per spec section 6. Ghostty macOS
   default keybinds, Alacritty Shift+PageUp.
4. **SCR-10 Cmd+K.** Add `Terminal::clear_buffer()` that runs the existing ED 3 path
   (`handler.rs` `ClearMode::Saved`) and clears the screen, then write `^L` to the PTY so the
   shell redraws the prompt (Alacritty `platform_key_bindings`: `Esc("\x0c")` + `ClearHistory`).
5. **BEL-1 audible bell.** On `TermEvent::Bell` call `NSBeep()` (extern "C" from AppKit, WezTerm
   `window/src/os/macos/connection.rs`), rate-limited; swap for the M5 bell sample later.
6. **BEL-3 Dock bounce.** On `Bell` while the window is unfocused call
   `Window::request_user_attention(Some(Informational))` (Ghostty `attention` default).
7. **KEY-2 Option+Left/Right.** For the legacy protocol send `ESC b` / `ESC f` (Ghostty "natural
   text editing" defaults); leave kitty / modifyOtherKeys encodings alone.
8. **KEY-3 Cmd+Left/Right/Backspace.** Send `\x01` / `\x05` / `\x15` instead of swallowing
   (same Ghostty block).
9. **KEY-4 key repeat.** First test by holding `e` in the running app. If the accent chooser
   appears, register `ApplePressAndHoldEnabled = false` through `NSUserDefaults` at start-up
   (Ghostty `AppDelegate.swift`); needs the `NSUserDefaults` feature of `objc2-foundation`.
10. **KEY-5 hide pointer while typing.** `NSCursor setHiddenUntilMouseMoves(true)` when a key sends bytes
    (D140; the OS shows the pointer again on mouse movement; was winit `set_cursor_visible`
    per pane, Alacritty `event.rs`, WezTerm `hide_mouse_cursor_when_typing`).
11. **KEY-6 I-beam pointer.** `window.set_cursor(CursorIcon::Text)` at init, `Default` while a
    mouse mode is active and Shift is not held (Alacritty `cursor_state`).
12. **WIN-1 default size.** Change the CLI default from 80x24 to the spec's 100x30, or confirm
    80x24 with the owner (every reference terminal uses 80x24).
13. **WIN-7 font zoom.** Cmd+= / Cmd+- / Cmd+0 change `font_size` by 1 pt (3.7) and call
    `Renderer::set_font_size` plus the relayout used by `scale_changed` (Alacritty bindings).
14. **WIN-8 fullscreen.** Cmd+Ctrl+F -> `set_fullscreen(Some(Fullscreen::Borderless(None)))`,
    which is native fullscreen on macOS in winit (Alacritty / Ghostty binding).
15. **WIN-14 IME candidate position.** Call `set_ime_cursor_area` with the cursor cell rectangle
    whenever the cursor moves (Alacritty / winit `Window::set_ime_cursor_area`).

Not cheap, but worth pulling forward from M3/M4 because the owner will hit them in the first
minute: selection with copy (the engine API exists, the work is the highlight in pass A1 and
the mouse state machine, about 1-2 days), Cmd+W / Cmd+N / Cmd+T plus close confirmation, IME
pre-edit drawing, URL hover and Cmd-click, Cmd+F.

## Spec gaps to close (MISSING-NOT-IN-SPEC)

| ID | Proposed milestone and wording |
|---|---|
| SEL-10 | M3: typing (any byte sent to the PTY) clears the selection, as Alacritty and Ghostty do |
| SCR-9 | M4: build the 3.9 overlay scrollbar with the other overlays (the milestone lists never name it) |
| BEL-2 | M5, with sounds: the 3.9 visual-bell pulse (needs the final-multiplier hook that focus dim already uses) |
| KEY-7 | M3, with selection: `with_accepts_first_mouse(false)`, so the click that activates the window is not delivered; make it configurable |
| KEY-10 | M6 or later, optional: detect a password prompt (echo off on the PTY) and show a lock cursor / enable secure input |
| WIN-11 | M4, with the overlay layer: resize overlay `cols x rows`, after the first resize, about 750 ms. Interim hack: put the size in the window title while dragging |
| Process | M2 is recorded as "full section 3", yet 3.9 items (scrollbar, visual bell, selection colour, chrome) are not built. Either move them to named milestones or reword M2 |

## Trade-offs for the owner

1. **Copy-on-select (SEL-11).** Spec default is off. WezTerm and iTerm2 copy to the system
   clipboard on mouse-up by default; Terminal.app, Alacritty (macOS) and Ghostty (private
   pasteboard) do not touch it. Options: keep off (safest for the clipboard), on to system
   clipboard (iTerm2 habit), or Ghostty-style separate selection pasteboard with Cmd+Shift+V.
2. **Option+click (KEY-8).** Spec gives it to lamp carry. Terminal.app, iTerm2 and Ghostty use
   it to move the shell cursor. Options: keep carry (spec), move the cursor on Option+click
   without drag only when the lamp is not under the pointer, or move carry to another gesture.
3. **Cmd+Up / Cmd+Down (SCR-11).** Spec: scroll one line (prompt jump on Cmd+Shift+Up/Down).
   Terminal.app and Ghostty: jump to previous / next prompt. Options: follow the spec, or swap
   (prompt jumps on the plain chord, which only works with shell integration from M5).

Decisions already made in the spec that differ from some references, listed so they are not
rediscovered as bugs: blink on by default (owner request; Terminal.app, iTerm2 and Alacritty
ship it off), Option-as-Meta `left` (Terminal.app off, Alacritty off, WezTerm same), audible
bell on by default (WezTerm and Terminal.app yes, Alacritty and Ghostty no), trackpad scroll
1:1 (Alacritty applies its x3 multiplier to trackpads too), window size 100x30.

## Counts by status

66 rows: PRESENT 17, MISSING-CHEAP 17 (15 in the fix-now list plus CUR-1 and CUR-2 in progress
elsewhere), MISSING-SCHEDULED 23, MISSING-NOT-IN-SPEC 6, TRADE-OFF 3.
