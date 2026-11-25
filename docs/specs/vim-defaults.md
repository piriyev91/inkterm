# Vim syntax highlighting out of the box (spec)

Author: coordinator (Opus 5.5), 2026-11-24. Owner request: "mobaexterm-deki kimi vim ile fayli acanda syntax
highlight olsun". Owner choice: "Inkterm ozu getirsin (Recommended)".

## Problem (verified)

- Inkterm already renders colours: `TERM=xterm-256color`, `COLORTERM=truecolor` (`inkterm-term/src/sys.rs:239-240`).
  `colors.mode = "ink"` keeps hues, mapping them to ink tones (SPEC 3.6).
- macOS `/usr/share/vim/vimrc` does not turn on `syntax`. A user with no `~/.vimrc` therefore gets vim without any
  highlighting. That is the owner's case: there is no `~/.vimrc` and no `~/.vim`.
- MobaXterm highlights because it ships its own vim defaults. Inkterm will do the same, without touching user files.

## Decisions (placeholders until the D267+ merge)

| ID | Decision |
|---|---|
| D-VIM-1 | Mechanism: the shell integration (zsh and bash, the injected `inkterm.zsh` / `inkterm.bash`) exports `VIMINIT` that points at a bundled vimrc. It does this ONLY when all of the following hold: the new key `shell_integration.editor_defaults` is on, `VIMINIT` is not already set, and none of `~/.vimrc`, `~/.vim/vimrc` and `$XDG_CONFIG_HOME/vim/vimrc` exists. No wrapper functions, no aliases, and no write to any user file. |
| D-VIM-2 | The bundled vimrc first checks again for a user vimrc. If one exists by now (created after the shell started), it sources it and stops. Otherwise it applies the defaults below. |
| D-VIM-3 | Defaults: `syntax on`, `filetype plugin indent on`, `set background=` light for the paper scheme and dark for night, and `colorscheme inkterm`. It changes nothing else: no mappings, no plugins, no `set number`. Neovim: the file is safe to source (no vim9script; guarded by `has('nvim')` where needed). Neovim already has syntax on by default. |
| D-VIM-4 | The colour scheme `inkterm.vim` uses ONLY the 16 ANSI colour indexes (`ctermfg` / `ctermbg` 0-15, `notermguicolors`). Inkterm then maps them through its own ink palette, the paper palette or the night palette, so one scheme fits both looks and follows a live scheme change. |
| D-VIM-5 | The scheme tells vim the background through `INKTERM_SCHEME=paper|night`, exported by the app at spawn. A scheme switch reaches new shells only; vim already running keeps its `background`, and the colours still follow the palette (D-VIM-4). |
| D-VIM-6 | Opt-out: the new config key `shell_integration.editor_defaults` (bool, default `true`) and a Settings row "Vim colours when you have no vimrc" (Advanced > Shell integration, hint "Highlights code in vim; your own vimrc always wins; new shells only"). It depends on `shell_integration.inject`, so the row is dimmed when injection is off. |

## Highlight groups of `colors/inkterm.vim`

The ANSI indexes are interpreted through SPEC 3.6. The typewriter feel: red ribbon for keywords, quiet comments.

| Group | ctermfg light (paper) | Attr | ctermfg dark (night) |
|---|---|---|---|
| Normal | NONE |  | same |
| Comment | 8 | italic | 7 |
| Constant, String, Character | 2 |  | same |
| Number, Boolean, Float | 5 |  | same |
| Identifier, Function | 4 |  | same |
| Statement, Keyword, Conditional, Repeat, Operator, Exception | 1 | bold | same |
| PreProc, Include, Define, Macro | 5 |  | same |
| Type, StorageClass, Structure, Typedef | 6 |  | same |
| Special, SpecialChar, Delimiter, Tag | 3 |  | same |
| Todo | 1 | bold,reverse | same |
| Error, ErrorMsg | 9 | bold | same |
| WarningMsg | 3 | bold | same |
| LineNr, NonText, EndOfBuffer | 8 |  | 7 |
| CursorLineNr | 1 | bold | same |
| Visual | NONE | reverse | same |
| Search, IncSearch | NONE | reverse,bold | same |
| MatchParen | 1 | bold,underline | same |
| StatusLine | NONE | reverse,bold | same |
| StatusLineNC, VertSplit | 8 | reverse | 7 |
| Pmenu | NONE | reverse | same |
| PmenuSel | 1 | reverse,bold | same |
| DiffAdd 2, DiffDelete 1, DiffChange 3, DiffText 3 | as given | bold for DiffText | same |
| Title, Directory | 4 | bold | same |

Contrast, WCAG 2.x, computed from the app's palettes (`INK_PALETTE`, `NIGHT_INK_PALETTE`,
`NIGHT_INK`) and the paper values of `docs/specs/night-scheme.md` 1.2. The night ink is lit by the
lamp (`ink.rgb * lit`), so it is scaled by the lamp factor `L` of each place. Light (paper
`#EADBD0`, lamp centre `#E9C7B7`): body groups 4.66:1 to 13.66:1 (the lowest is Type, StorageClass,
Structure, Typedef at the lamp centre). Dark (night paper at the lamp centre `#423B39`, L 1.044; at the
mid falloff `#2C2725`, L 0.704): index 8 gives 4.33:1 and 4.16:1, below 4.5:1, so the grey groups use
index 7 on the dark background (6.70:1 and 6.30:1); the other indexes used for body text give 5.32:1 to
6.79:1. Without the lamp scaling of the ink, index 8 gives 4.17:1 at the lamp centre. Light index 9
(Error, ErrorMsg) gives 4.39:1 on the default paper and 3.76:1 at the lamp centre; it is not a body
group, so the light branch is unchanged. The test `body_groups_reach_4_5_on_the_night_paper` and
`body_groups_reach_4_5_on_the_paper` (crates/inkterm-app/tests/vim_defaults.rs) check the body groups
against the colour file in both branches.

The file starts with `hi clear`, `if exists('syntax_on') | syntax reset | endif`, `let g:colors_name = 'inkterm'`.

## Files

- New: `assets/shell-integration/vim/vimrc` and `assets/shell-integration/vim/colors/inkterm.vim`. They live under
  the shell-integration bundle, so the existing bundle recipe copies them. Add them to that recipe and to the
  byte-identity check if it lists files explicitly.
- `inkterm.zsh` and `inkterm.bash`: an `__inkterm_vim_defaults` block that runs once at load. The script knows its
  own directory, so the path is relative to it. It follows D-VIM-1 and exports
  `VIMINIT="source <dir>/vim/vimrc"`. In zsh use `${${(%):-%x}:A:h}`; in bash, the existing variable the script
  already uses for its own directory.
- The vimrc puts `<dir>/vim` at the front of `runtimepath` (`set runtimepath^=<dir>/vim`), so `colorscheme inkterm`
  resolves without a copy into the user's home.
- The app exports `INKTERM_SCHEME` and `INKTERM_EDITOR_DEFAULTS=0|1` in the pane environment, at the place where
  `TERM` / `COLORTERM` are set (`sys.rs:239`). Pass the values from `Options`. The script reads
  `INKTERM_EDITOR_DEFAULTS` and skips everything when it is `0`.
- Config crate: the schema `field!` for `shell_integration.editor_defaults`, a row in `rows.rs` with
  `.dep(Key("shell_integration.inject"))` and the D-VIM-6 hint, plus the bridge into `Options`. Add the key to the
  audit matrix tests (S1/C1) the way other keys are listed.
- Docs: a row in `docs/specs/settings-window.md` FR-SET-2, a short note in the shell-integration section of README,
  and the D-VIM rows in DEVIATIONS when D267+ merge.

## Tests

1. PTY, in the same harness as `shell_inject_pty`: a temp HOME with no vimrc, injected zsh, then `echo "$VIMINIT"`
   contains `/vim/vimrc`. With an empty `~/.vimrc` created first, `VIMINIT` is empty. With `INKTERM_EDITOR_DEFAULTS=0`,
   it is empty. Repeat for bash.
2. Vim behaviour, skipped with a visible skip line if `/usr/bin/vim` is missing:
   `VIMINIT=... vim -Nu NONE -es -c 'source <dir>/vim/vimrc' -c 'redir! > $T/out' -c 'echo exists("g:syntax_on") g:colors_name &background' -c 'redir END' -c 'qa!'`
   gives `1 inkterm light`, and `dark` with `INKTERM_SCHEME=night`.
3. User vimrc wins: create `~/.vimrc` containing `let g:user_rc = 1` after the shell has started, source the
   bundled vimrc, and `g:user_rc` is 1 while `g:colors_name` is unset.
4. Render, hidden e2e with `INKTERM_TEST_SHELL`: open a small Rust file in vim with the injected defaults, take a
   screenshot after 1.5 s, and assert at least 4 distinct ink hues in the text area (OKLab hue clusters), against
   1 with `editor_defaults = false`. Run it under both the paper and the night scheme.
5. Config: the S1 write chain and the C1 consumer test cover the new key, and the row is dimmed when injection is off.

## Done

All tests green, `just ci` full green, and the owner opens a file with vim in the test .app and sees highlighting in
both the paper and the night scheme.

## Amendment (coordinator, 2026-11-24)

- The colour scheme branches on `&background`. For `dark` (night), every group must reach at least 4.5:1 at the lamp
  centre and at mid falloff on the default night paper. Comment moves from 8 to the first of 7 / 15 that passes; other
  groups are swapped the same way where needed. The highlight table gets a "dark" column, and a contrast test covers
  both schemes.
