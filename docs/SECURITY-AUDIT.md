# Security audit (M6)

Pre-release security audit (SPEC 11 M6). Other sections are added by their work packages.

## Advisory comparison

Work package M6-WP3, read-only web research under D108 (public advisory pages only; the app
itself stays network-free, SEC-7). Researched 2026-11-18. Every `file:line` cite refers to
the working tree of `m6-wip` as of 2026-11-18 (including uncommitted changes), not to a
committed revision. The `fuzz/fuzz_targets/*` files cited below are work in progress.

### Sources and method

- GitHub Security Advisories, published lists (both pages read where paginated):
  Ghostty `github.com/ghostty-org/ghostty/security/advisories` (18),
  kitty `github.com/kovidgoyal/kitty/security/advisories` (13),
  WezTerm `github.com/wezterm/wezterm/security/advisories` (none published),
  Alacritty `github.com/alacritty/alacritty/security/advisories` (none published).
- CVE records (CVE.org public API `cveawg.mitre.org/api/cve/<id>`; NVD detail pages render
  client side and could not be read): the well-known terminal escape CVEs of xterm, iTerm2,
  mintty and two older kitty CVEs.
- WezTerm and Alacritty changelogs were **not** reviewed beyond their (empty) advisory lists
  (open item).
- Advisory text is summarised in our own words. Advisories whose detail page was read are
  marked (d); the others are summarised from their published title only (t).
- Each claim about Inkterm cites `file:line` in that working tree. "Covered+tested" means a test
  exercises the rule; "covered-untested" means the code enforces it but no test pins it;
  "gap" means the advisory class can reach Inkterm today. "Not exposed" means the feature
  the advisory needs does not exist in Inkterm (verified by grep, cited).

44 advisories reviewed: Ghostty 18, kitty 15 (13 GHSA + 2 CVE), xterm 6, iTerm2 4, mintty 1,
WezTerm 0, Alacritty 0.

### Advisory index

| ID | Product | Summary | Link |
|---|---|---|---|
| CVE-2024-56803 / GHSA-5hcq-3j4q-4v6p | Ghostty 1.0.0 | Title set by output, then reported back to the shell input (d via CVE) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-5hcq-3j4q-4v6p |
| GHSA-98wc-794w-gjx3 | Ghostty | File descriptors leaked to the shell (t) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-98wc-794w-gjx3 |
| GHSA-hfg5-8q2c-crhc | Ghostty | `write_*_file` actions created world-readable files (t) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-hfg5-8q2c-crhc |
| GHSA-q9fg-cpmh-c78x | Ghostty < 1.2.0 | Another local app launches executables through the terminal and inherits its TCC grants (d) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-q9fg-cpmh-c78x |
| CVE-2026-26982 / GHSA-4jxv-xgrp-5m3r | Ghostty | Control characters in paste and drag-and-drop run commands (t) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-4jxv-xgrp-5m3r |
| GHSA-cw69-wm67-5pv8 | Ghostty <= 1.3.1 | OSC 8 targets passed to Launch Services on Cmd-click; can launch local scripts, apps or custom schemes (d) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-cw69-wm67-5pv8 |
| GHSA-mfw9-xcr3-7gfp | Ghostty <= 1.3.1 | Detected (regex) links opened via Launch Services, incl. relative paths to executables (d) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-mfw9-xcr3-7gfp |
| GHSA-mxqx-236q-wrv7 | Ghostty <= 1.3.x | File-open confirmation hid control characters that were still typed into the shell (d) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-mxqx-236q-wrv7 |
| GHSA-mhff-mv4q-fp63 | Ghostty <= 1.3.1 | Kitty graphics: `$TMPDIR` prefix check accepted sibling dirs, placement arithmetic overflow, open race, shm bounds, PNG limit after decode (d) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-mhff-mv4q-fp63 |
| GHSA-4hwh-wx3w-3fqg | Ghostty | Carriage returns in paste bypassed the multi-line paste check (t) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-4hwh-wx3w-3fqg |
| GHSA-v8cw-fg4j-jcc4 | Ghostty | Dragged text bypassed paste protection on macOS (t) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-v8cw-fg4j-jcc4 |
| GHSA-3r5j-c6rj-xq2v | libghostty-vt | OSC 5522 clipboard transaction aliases leak memory without bound (d) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-3r5j-c6rj-xq2v |
| GHSA-2r63-vmw6-3m3c | Ghostty <= 1.3.x | zsh integration printed `$PWD` with escape expansion; a directory name injects sequences via OSC 7 (d) | https://github.com/ghostty-org/ghostty/security/advisories/GHSA-2r63-vmw6-3m3c |
| GHSA-hcr9-7hcr-mjm8, GHSA-hp9c-qp4q-cpw3 | Ghostty | tmux control mode crashes (scroll region, zero-size panes) (t) | https://github.com/ghostty-org/ghostty/security/advisories |
| GHSA-qjfx-r533-6vx3, GHSA-w9q4-5jvv-mcv4, GHSA-jqr7-69mm-v35h | Ghostty / libghostty-vt | Use-after-free / memory corruption / crash in page pruning and narrowing (t) | https://github.com/ghostty-org/ghostty/security/advisories |
| CVE-2026-54057 / GHSA-5gmr-9gwg-hhq6 | kitty <= 0.47.2 | OSC 21 colour query reply reflected unknown keys incl. newline into shell input (d) | https://github.com/kovidgoyal/kitty/security/advisories/GHSA-5gmr-9gwg-hhq6 |
| GHSA-86c2-9jg7-6v94 | kitty < 0.49.2 | OSC 133 command-line parser buffer underwrite (d) | https://github.com/kovidgoyal/kitty/security/advisories/GHSA-86c2-9jg7-6v94 |
| CVE-2026-33633 / GHSA-j68c-v8x4-269g | kitty <= 0.46.2 | Graphics `a=t,f=100` with a small `S=` overflows the heap buffer (d) | https://github.com/kovidgoyal/kitty/security/advisories/GHSA-j68c-v8x4-269g |
| CVE-2026-33642 / GHSA-qfgm-2c64-6x3x | kitty <= 0.46.2 | Graphics compose `a=c` bounds check wraps in 32-bit math (d) | https://github.com/kovidgoyal/kitty/security/advisories/GHSA-qfgm-2c64-6x3x |
| CVE-2026-42850 / GHSA-p64q-59hq-5q65 | kitty < 0.47.0 | Error text (shm open failure) echoed unescaped to the shell (d) | https://github.com/kovidgoyal/kitty/security/advisories/GHSA-p64q-59hq-5q65 |
| GHSA-q446-x7q6-vcxh, GHSA-r892-cv7q-fw8x | kitty | Symlink race / symlink following in file transmission and dnd staging (t) | https://github.com/kovidgoyal/kitty/security/advisories/GHSA-q446-x7q6-vcxh |
| GHSA-2c4w-h24w-q7gg, GHSA-w98g-hpvr-r332, GHSA-ccp2-q4v6-rw94 | kitty | `@kitty-edit` / `@kitty-echo` / `@kitty-ssh` DCS: directory deletion, in-process RCE via config include generation, child shell injection (t) | https://github.com/kovidgoyal/kitty/security/advisories |
| GHSA-wpff-qjx2-fw8r, GHSA-qw6v-xf9p-8349, GHSA-2cmm-wgmm-8jjr | kitty | Remote-control auth bypass, single-instance socket open to any local process, file transfer without interaction (t) | https://github.com/kovidgoyal/kitty/security/advisories |
| CVE-2020-35605 | kitty < 0.19.3 | Graphics error message included an attacker filename (CVE record) | https://www.cve.org/CVERecord?id=CVE-2020-35605 |
| CVE-2022-41322 | kitty < 0.26.2 | Desktop notification sequence leads to code execution on click (CVE record) | https://www.cve.org/CVERecord?id=CVE-2022-41322 |
| CVE-2003-0063 | xterm (XFree86 <= 4.2.0) | Title set then reported back into the command line (CVE record) | https://www.cve.org/CVERecord?id=CVE-2003-0063 |
| CVE-2008-2383 | xterm | DECRQSS request echoed with LF, injects commands (CVE record) | https://www.cve.org/CVERecord?id=CVE-2008-2383 |
| CVE-2022-45063 | xterm < 375 | OSC 50 font query reply carries control characters (CVE record) | https://www.cve.org/CVERecord?id=CVE-2022-45063 |
| CVE-2022-24130 | xterm <= 370 | Sixel `set_sixel` buffer overflow (CVE record) | https://www.cve.org/CVERecord?id=CVE-2022-24130 |
| CVE-2021-27135 | xterm < 366 | Crafted UTF-8 combining character sequence crashes / overflows (CVE record) | https://www.cve.org/CVERecord?id=CVE-2021-27135 |
| CVE-2023-40359 | xterm < 380 | ReGIS report of unchecked charset names (CVE record) | https://www.cve.org/CVERecord?id=CVE-2023-40359 |
| CVE-2024-38396 | iTerm2 3.5.x < 3.5.2 | Title report combined with tmux integration injects code (CVE record) | https://www.cve.org/CVERecord?id=CVE-2024-38396 |
| CVE-2019-9535 | iTerm2 <= 3.3.5 | tmux control mode integration runs commands from output (CVE record) | https://www.cve.org/CVERecord?id=CVE-2019-9535 |
| CVE-2023-46321, CVE-2023-46322 | iTerm2 < 3.5.0b12 | `x-man-page` and `ssh` URL handlers did not sanitise path / host (CVE record) | https://www.cve.org/CVERecord?id=CVE-2023-46321 |
| CVE-2022-47583 | mintty < 3.6.3 | Unescaped output to the terminal leads to code execution (CVE record) | https://www.cve.org/CVERecord?id=CVE-2022-47583 |

### Mapping by class

#### 1. Report-back injection (title, DECRQSS, colour and font queries, error replies)

Sources: CVE-2003-0063, CVE-2024-56803, CVE-2024-38396, CVE-2008-2383, CVE-2022-45063,
CVE-2026-54057 (kitty OSC 21), CVE-2026-42850, CVE-2020-35605, CVE-2023-40359, CVE-2022-47583.

- Exposed: report-back paths exist (DECRQSS, XTGETTCAP, OSC 4/10/11/12 queries, kitty replies).
- Coverage (SEC-1):
  - Title / icon reports, ENQ, DA3 not answered; tested at
    `crates/inkterm-term/tests/t_sec.rs:23` (`sec1_title_report_is_unanswered`).
  - DECRQSS answers only `m`, ` q`, `r` from state, otherwise the fixed invalid reply, never
    the request: `crates/inkterm-term/src/engine.rs:1746`; request capped at 64 bytes
    `crates/inkterm-term/src/preparse.rs:36`. Tested `t_sec.rs:27`,
    `crates/inkterm-term/src/tests/engine.rs:46`.
  - XTGETTCAP from a fixed table: `crates/inkterm-term/src/reports.rs:5`, `:50`; tested
    `t_sec.rs:28`, `reports.rs:195`.
  - Colour queries reply with a number and an RGB value built from state, no request text:
    `engine.rs:388`; exact replies tested `crates/inkterm-term/tests/m3_protocols.rs:343-373`.
  - Kitty graphics errors are fixed `(code, message)` pairs, never request data:
    `crates/inkterm-term/src/images/kitty.rs:233`; exact reply bytes for a missing file
    path tested in `crates/inkterm-term/tests/t_img_core.rs:452` (ENOENT / EFBIG / ENOTSUP).
  - OSC 50 is only the iTerm2 `CursorShape=` setter in the core (vte 0.15.0 `src/ansi.rs:1465`),
    no font query reply; OSC 21, ReGIS and other query OSCs are not implemented and fall to
    the core, which ignores them (`preparse.rs:668-688`).
- Status: **covered+tested**. The "unknown query OSCs stay silent" rule is pinned by
  `sec1_font_and_colour_control_queries_are_unanswered` (`t_sec.rs`): `OSC 50 ; ?`,
  `OSC 21 ; foreground=? ; x\nid`, `OSC 5522`, `OSC 1337 ; ReportVariable` and `ReportCellSize`
  give an empty `take_pty_output()` and no clipboard / title event (WP2).

#### 2. OSC 52 clipboard

Sources: GHSA-3r5j-c6rj-xq2v (OSC 5522 transaction leak); general class of clipboard read.

- Exposed: OSC 52 write yes; read only when enabled. OSC 5522 not implemented (not exposed).
- Coverage (SEC-2, SEC-6, D60, D61): payload cap `preparse.rs:685`, `:262`; read off by default
  and a confirmation naming the program when enabled `crates/inkterm-app/src/act/edit.rs:133`.
  Tested: `t_sec.rs:33` (read denied by default), `t_sec.rs:48` (write limit, bad base64),
  `t_sec.rs:112` (oversize OSC 52 dropped).
- Status: **covered+tested**. The app confirmation when read is enabled is pinned by
  `sec2_osc52_read_enabled_asks_before_answering` (`crates/inkterm-app/src/t_sec_app.rs`, WP2):
  declined sends nothing to the PTY and never reads the clipboard.

#### 3. Hyperlinks, detected URLs and URL schemes (OSC 8)

Sources: GHSA-cw69-wm67-5pv8, GHSA-mfw9-xcr3-7gfp, CVE-2023-46321, CVE-2023-46322.

- Exposed: yes (OSC 8 and regex detection, Cmd-click opens).
- Coverage (SEC-4, SEC-6, D62):
  - Scheme allow-list, default `http https mailto file`
    (`crates/inkterm-config/src/schema.rs:821`); `check_link` refuses controls, whitespace,
    over-long URIs and relative `file:` (`crates/inkterm-term/src/links.rs:135-138`).
    Tested `t_sec.rs:66` (incl. `x-man-page:`, `vscode:`, `javascript:`, `file:relative`,
    remote-host `file:`), `t_sec.rs:146` (URI / id limits).
  - Opening: URLs via `/usr/bin/open -- URL`, files only revealed with `open -R -- PATH`,
    no shell (`crates/inkterm-app/src/macos.rs:122-134`); only on Cmd-click
    (`crates/inkterm-app/src/win/input.rs:71`), target shown in the hover tip first
    (`win/input.rs:52-60`).
  - Ghostty's issue was Launch Services opening local executables / bundles: Inkterm never
    hands a `file:` target to `open` without `-R`, and relative paths are refused.
- Residual: a user-added scheme in `links.schemes` (e.g. `x-man-page`) is handed to its
  system handler as-is (iTerm2 CVE-2023-46321 class lives in that handler). Config-gated,
  default safe; worth one line in the user docs.
- Status: **covered+tested**. The `open` argument construction (reveal, never execute) is the
  pure function `macos::open_link_args`, pinned by
  `sec4_open_link_reveals_files_and_never_executes` (`t_sec_app.rs`, WP2).

#### 4. `file://` and OSC 7 / OSC 1337 CurrentDir paths

Sources: GHSA-2r63-vmw6-3m3c, GHSA-mxqx-236q-wrv7.

- Exposed: yes (OSC 7 consumed, shell integration emits it).
- Coverage (FR-SH-3, SEC-4):
  - Receiver: `parse_file_url` rejects control characters and invalid UTF-8
    (`reports.rs:99-111`); `parse_cwd_url` accepts only local hosts (`reports.rs:114`).
    Tested `crates/inkterm-term/tests/t_sh.rs:315`, `:358`, `:369`.
  - Emitters: `$PWD` is percent-encoded and passed as a `printf` argument, never as format:
    `assets/shell-integration/inkterm.zsh:22-23`, `inkterm.bash:49-50`, `inkterm.fish:16`.
    The host name (`$HOST`, `$HOSTNAME`, `$hostname`) is printed raw; a host name with ESC
    or BEL is not realistic (set by the administrator) but Ghostty now strips it.
  - Dropped file names lose control characters before reaching the shell
    (`crates/inkterm-app/src/paste.rs:160-182`); tested `paste.rs:295` (Ghostty mxqx class).
- Status: **covered+tested**. Emitter escaping of hostile directory names is pinned by
  `sh_osc7_hostile_directory_name_is_percent_encoded` (`t_sh.rs`, WP2): a directory with ESC,
  BEL, newline, a literal `\e` and `%` gives no `Title` / `ClipboardStore` / `Cwd` event (the
  receiver refuses the decoded control characters) and does not cut the OSC short; a name with
  `\e`, `%`, `$`, quotes and spaces but no control character round-trips to the exact path.
  zsh and bash were run; the fish case is skipped when fish is not installed (it was not on the
  machine of this run, so the fish emitter is **untested here**).

#### 5. Image protocols: memory / DoS and arithmetic

Sources: GHSA-mhff-mv4q-fp63, CVE-2026-33633, CVE-2026-33642, CVE-2022-24130.

- Exposed: yes (kitty, iTerm2, sixel decoders).
- Coverage (SEC-5, SEC-6, D93): safe Rust (`#![deny(unsafe_code)]`,
  `crates/inkterm-term/src/lib.rs:10`); header limits before allocation; compose `a=c` and
  animation refused (`kitty.rs:8`); bounded decode queue. Tested
  `t_img_core.rs:343` (zlib bomb), `:381`, `:396` (PNG header over limit before allocation),
  `:763` (sixel limits), `:1526` (16-bit PNG peak memory), proptests `:1252-1308`
  (`kitty_never_panics`, `kitty_structured_never_panics`, `sixel_never_panics`, ...),
  `crates/inkterm-term/tests/t_img.rs:288` (`a=c` refused); fuzz targets
  `fuzz/fuzz_targets/kitty_graphics.rs`, `sixel.rs`, `iterm_osc1337.rs`.
- Status: **covered+tested**.

#### 6. Image protocols: file-path transmission (kitty `t=f` / `t=t` / `t=s`)

Sources: GHSA-mhff-mv4q-fp63 (sibling `$TMPDIR` prefix, open race), GHSA-q446-x7q6-vcxh,
GHSA-r892-cv7q-fw8x, CVE-2020-35605.

- Exposed: only when `images.kitty_file_transfer = true` (off by default); `t=s` always
  `ENOTSUP` (D84; `kitty.rs:553`, `:692`), but no test sends `t=s` (covered-untested).
- Coverage (SEC-5): `read_file` `kitty.rs:686-737`: absolute path, `t=t` never a symlink,
  canonicalised, `/dev` `/proc` `/sys` denied, `O_NOFOLLOW | O_NONBLOCK`, rules re-checked on
  the opened descriptor (`F_GETPATH`), regular file only, size cap, `t=t` deleted only if the
  same inode. `check_allowed` uses component-wise `Path::starts_with` (`kitty.rs:741-754`),
  so `/tmpX` is not inside `/tmp` (the Ghostty bug). Tested `t_img_core.rs:437` (off by
  default), `:452` (outside temp dir, plain name, symlink, `/dev/null`, `/dev/zero`, size).
- Residual: when enabled, `t=f` reads any regular file the user can read; the error codes
  (ENOENT / EINVAL / EFBIG) are a file-existence oracle for a program that can already run
  as the user. Accepted by SPEC (opt-in).
- Status: **covered+tested**, including (WP2, `t_img_core.rs`)
  `sec5_kitty_temp_sibling_dir_is_refused` (temp dir `/x/t`, file in `/x/tX/...`, also through a
  `..` hop), `sec5_kitty_file_fifo_is_refused_without_blocking` (`t=f` and `t=t`) and
  `sec5_kitty_shm_medium_is_refused` (`t=s` answers `ENOTSUP` with transfer on and off).

#### 7. Font / glyph and combining-character DoS

Sources: CVE-2021-27135 (xterm combining sequence).

- Exposed: **yes**. The core appends every zero-width character to the previous cell without
  a cap (`alacritty_terminal` 0.26.0 `src/term/mod.rs:1083`, `src/term/cell.rs:164`); the
  handler forwards `input` unchanged (`crates/inkterm-term/src/handler.rs:610`). The
  snapshot caps the per-cell copy at `u16::MAX` marks (`crates/inkterm-term/src/engine.rs:1525-1527`),
  and the renderer copies what the snapshot holds (`crates/inkterm-app/src/convert.rs:157-163`).
  The core storage itself stays unbounded: a stream of combining marks grows one cell
  without limit, and up to 65 535 marks per cell reach every frame. Memory safe (no
  overflow) but an unbounded-memory and frame-time DoS, contrary to the SEC-6 "no unbounded
  buffering" intent. Not measured (unverified impact on frame time).
- Status: **fixed (WP2, D122)**. Our handler (`crates/inkterm-term/src/handler.rs`,
  `MAX_ZEROWIDTH_PER_CELL`) keeps at most 16 zero-width marks per cell and drops the rest
  silently; the core (`alacritty_terminal`) is unchanged and still has no cap, so the cap
  restores the cell's storage after a call that would have grown it past 16. Pinned by
  `sec6_zero_width_flood_per_cell_is_capped` and `sec6_zero_width_cap_keeps_real_text`
  (`t_sec.rs`). With the cap the snapshot copies at most 16 marks per cell. The proposed
  `render_zero_width_flood_keeps_frame_budget` was **not added**: the frame budget needs a GPU
  frame and timing, which is not a cheap test; the bound is the 16-mark cap itself.

#### 8. Paste protection (bracketed-paste escape, CR, drag-and-drop)

Sources: GHSA-4jxv-xgrp-5m3r, GHSA-4hwh-wx3w-3fqg, GHSA-v8cw-fg4j-jcc4, GHSA-mxqx-236q-wrv7.

- Exposed: yes (Cmd+V, file drop).
- Coverage (SEC-3, D58): `plan_with` strips `ESC[201~` and C0/C1 except TAB/LF/CR inside
  brackets and counts both LF and CR as a line break (`paste.rs:80-120`, `:88`); confirmation
  shows controls visibly (`paste.rs:127`). Tested `paste.rs:227`
  (`bracketed_wraps_and_strips_controls`), `:253` (CR-only input confirmed), `:184`.
  Every route ends in `paste_text` (`crates/inkterm-app/src/act/edit.rs:164`): Cmd+V
  (`edit.rs:155-160`) and file drops (`crates/inkterm-app/src/app.rs:1134-1137`). Dropped
  text (as opposed to files) has no handler in Inkterm (grep for `registerForDraggedTypes`,
  `performDragOperation`, `readSelectionFromPasteboard` finds none); whether winit's view
  accepts a text drag was not verified.
- Status: **covered+tested**. The drop route is `paste::dropped_text` then `paste_text`
  (`app.rs` `DroppedFile`); `sec3_dropped_file_goes_through_the_paste_plan` (`t_sec_app.rs`,
  WP2) pins that a dropped path with `\n`, ESC, `ESC[201~` and metacharacters reaches the PTY
  escaped and without control bytes, wrapped when bracketed paste is on.

#### 9. Shell-integration injection (OSC 133 parsing)

Sources: GHSA-86c2-9jg7-6v94, GHSA-2r63-vmw6-3m3c.

- Exposed: OSC 133 is consumed by the pre-parser; there is no quoted-string / shlex parser
  (only marks and an exit status), payload capped at 4096 bytes
  (`preparse.rs:42`, `:603-618`). Safe Rust.
- Coverage: `crates/inkterm-term/tests/t_sh.rs:106-306` (marks, edge cases, duplicates);
  T-PRE property tests (`crates/inkterm-term/src/tests/preparse_props.rs`); fuzz
  `fuzz/fuzz_targets/pty_stream.rs`.
- Status: **covered+tested** (emitter side see class 4).

#### 10. Process launch, local IPC and remote control

Sources: GHSA-q9fg-cpmh-c78x, GHSA-qw6v-xf9p-8349, GHSA-wpff-qjx2-fw8r, GHSA-2c4w-h24w-q7gg,
GHSA-w98g-hpvr-r332, GHSA-ccp2-q4v6-rw94, GHSA-2cmm-wgmm-8jjr.

- Escape-sequence remote control (`@kitty-*` DCS, kitten file transfer, dnd): **not exposed**
  (no such DCS handling). Every other DCS and every SOS/PM/APC string is discarded by the
  pre-parser (`crates/inkterm-term/src/preparse.rs:17-18`), which also rules out DCS/APC
  passthrough.
- Open-documents Apple event: a file opens a window at its parent folder, never runs it
  (`crates/inkterm-app/src/apple_events.rs:83`); tested `apple_events.rs:526`, `:555`.
- IPC socket (FR-CFG-6, SEC-7): mode 0600 in a 0700 directory, `getpeereid` on both ends,
  only `NewWindow` accepted (`crates/inkterm-app/src/ipc.rs:20-23`, `:232`, `:358`, `:384`);
  tested `ipc.rs:596`, `:698` (`peer_uid_is_checked`), `:718`
  (`protocol_accepts_only_new_window`).
- Residual (Ghostty q9fg class): `NewWindow` may carry `command`
  (`ipc.rs:56-63`), so any same-uid process can have Inkterm start a program that inherits
  Inkterm's TCC grants (e.g. Full Disk Access given to the terminal) without a prompt.
  Same-uid is the SPEC boundary, so this meets SEC-7 as written; Ghostty fixed the same
  class with a confirmation.
- Status: **fixed (WP2, D121)**. An IPC `new_window` that carries a `command` now shows an
  app-modal `NSAlert` (`macos::confirm_ipc_command`) before anything runs, from `App::open`
  through `instance::command_allowed`: the exact command (quoted, control characters made
  visible), the folder and the requester (`LOCAL_PEERPID` pid and process path, resolved before
  the reply because a CLI client exits right after it; pid only or "an unknown process" when
  unresolved). Cancel is the default button (Return and Escape do not run it). A request without
  a command, and every Launch Services request, gets no dialog. A command longer than 4000
  displayed characters is refused without a dialog. Logs carry the outcome only. Pinned by
  `sec7_ipc_command_request_asks_first` and `sec7_ipc_prompt_falls_back_and_refuses_unreadable_commands`
  (`t_sec_app.rs`). The client is answered `ok` when the request is accepted, before the user
  answers; a cancelled command is therefore not reported back to the `inkterm` client.

#### 11. Config-file code execution

Sources: GHSA-w98g-hpvr-r332 (config include generation reached from an escape sequence).

- Exposed: no. The config is TOML without includes or generators
  (`crates/inkterm-config/src/` has no include handling; `Command::new` appears only in a
  test helper `parse.rs:890`); no escape sequence writes or reloads the config. Profile
  `command` (`crates/inkterm-config/src/profile.rs:26`, `:44`) is user-authored.
- Status: **not exposed**.

#### 12. Desktop notifications and titles

Sources: CVE-2022-41322.

- Exposed: no for OSC-driven notifications (OSC 9 / 99 / 777 are not implemented,
  `preparse.rs:668-688`); the only notification is "command finished" with status and
  duration text (`crates/inkterm-app/src/notify.rs:146`, `:167-170`), tested `notify.rs:367`.
  Titles are sanitised (SEC-8, `engine.rs:392-395`, `links.rs:199`), tested `t_sec.rs:165`.
- Status: **covered+tested** / not exposed.

#### 13. File descriptors and file modes

Sources: GHSA-98wc-794w-gjx3, GHSA-hfg5-8q2c-crhc.

- Coverage (SEC-10, SEC-11): child gets no inherited descriptors above stdio (`FD_CLOEXEC` set
  before the spawn, `crates/inkterm-term/src/sys.rs:156`, called from `crates/inkterm-term/src/terminal.rs:83`),
  tested `crates/inkterm-term/src/tests/pty.rs:123`; log `0600`, and an existing log directory and
  rotated log are made private too (`crates/inkterm-app/src/logging.rs:76-96`, tested
  `log_file_is_private`); scrollback export `0600` (`crates/inkterm-app/src/export.rs:117`, tested
  `:285`); IPC socket `0600` (tested `ipc.rs:603`).
- Status: **covered+tested**.

#### 14. Parser memory safety, tmux control mode

Sources: GHSA-qjfx-r533-6vx3, GHSA-w9q4-5jvv-mcv4, GHSA-jqr7-69mm-v35h, GHSA-hcr9-7hcr-mjm8,
GHSA-hp9c-qp4q-cpw3, CVE-2019-9535, CVE-2024-38396.

- tmux control mode: **not exposed** (no tmux integration; grep for control mode finds none).
- Page pruning / reflow memory corruption: the grid is safe Rust (`alacritty_terminal`);
  a panic would be contained per pane by `guarded` (`crates/inkterm-term/src/pane.rs:249-256`,
  SEC-6). Oversize strings tested `crates/inkterm-term/src/tests/engine.rs:86`; fuzz
  `pty_stream.rs`.
- Status: **covered+tested**. Per-pane panic containment is pinned by
  `sec6_pty_thread_panic_closes_only_the_pane` (`crates/inkterm-term/src/tests/pty.rs`, WP2): a
  real PTY child's output makes the parser panic (test-only marker in `pane.rs`, compiled in
  test builds only), the pane reports `TermEvent::Fault` and stops, a sibling pane keeps parsing.

### Summary

| Class | Status | WP2 test |
|---|---|---|
| 1 Report-back | covered+tested (unknown query OSCs: WP2) | `sec1_font_and_colour_control_queries_are_unanswered` |
| 2 OSC 52 | covered+tested (app read confirmation: WP2) | `sec2_osc52_read_enabled_asks_before_answering` |
| 3 Links / schemes | covered+tested (`open` arguments: WP2) | `sec4_open_link_reveals_files_and_never_executes` |
| 4 OSC 7 / file paths | covered+tested (emitter: WP2; fish not run) | `sh_osc7_hostile_directory_name_is_percent_encoded` |
| 5 Image DoS | covered+tested | - |
| 6 Kitty file transfer | covered+tested (sibling prefix, FIFO, `t=s`: WP2) | `sec5_kitty_temp_sibling_dir_is_refused`, `sec5_kitty_file_fifo_is_refused_without_blocking`, `sec5_kitty_shm_medium_is_refused` |
| 7 Combining / glyph DoS | **fixed** (D122, WP2) | `sec6_zero_width_flood_per_cell_is_capped`, `sec6_zero_width_cap_keeps_real_text` (render frame-budget test not added) |
| 8 Paste | covered+tested (drop route: WP2) | `sec3_dropped_file_goes_through_the_paste_plan` |
| 9 OSC 133 | covered+tested | - |
| 10 IPC / launch | **fixed** (D121, WP2) | `sec7_ipc_command_request_asks_first` |
| 11 Config exec | not exposed | - |
| 12 Notifications / titles | covered+tested / not exposed | - |
| 13 FDs / file modes | covered+tested | - |
| 14 Parser safety / tmux | covered+tested (panic containment: WP2) | `sec6_pty_thread_panic_closes_only_the_pane` |

Open items: WezTerm and Alacritty changelogs not reviewed; the kitty advisories marked (t)
were summarised from titles only; frame-time impact of class 7 not measured (bounded by the 16-mark cap, D122).

## Session server (WP-SS11)

Audit of the `inkterm-mux` session server, the note shim and the Claude hook install
(`docs/specs/session-server.md` FR-SS-5, FR-SS-7, FR-SS-8), 2026-12-11, read-only review plus the
suites named below. Trust boundary: the user's own uid (D-SS-26); another process of the same
user is not defended against beyond the token of `Agent.Note`.

Held:

- Directory and socket: opened through an `O_NOFOLLOW | O_DIRECTORY` descriptor, type, owner and
  mode checked on it and tightened to 0700; a symlinked or foreign directory is refused; lock 0600
  `O_NOFOLLOW`; the socket is unlinked only when it is a socket, bound, then 0600
  (`sec::a_symlinked_or_foreign_directory_is_refused`).
- Peer uid (`getpeereid`) checked on every accepted connection before any read, and by the client.
- Note clients may send `Agent.Note` only; the token is 128 bits from `/dev/urandom`, compared in
  constant time, never logged or written to the state file (Redacted `Debug`).
- The shim resolves the socket itself and only compares `INKTERM_MUX_SOCKET` with it; 200 ms
  deadline, 1 MiB stdin cap, prints nothing.
- Resume line: a strict lowercase UUID in a fixed single-quoted template, re-checked with the
  folder on every restore; never built from OSC 7.
- Limits: control frames 4 MiB, data frames 64 KiB (checked from the header), held input 16 MiB,
  connection, pane and env limits, 2 s handshake timeout.
- Environment: the server's is cleared and rebuilt from an allow-list before any thread exists;
  the GUI starts it with an empty environment; every descriptor is close-on-exec before exec.
- State file: `O_EXCL` temporary at 0600, fsync, rename, directory fsync; size-capped read.
- Claude hooks: the command is single-quoted for `sh -c`, then JSON-encoded; backup 0600
  `create_new`; the file mode is kept; malformed, deep or non-UTF-8 files are refused unedited.
- Test hooks: `INKTERM_MUX_TEST_PROTO` is compiled only in debug builds, the GUI's
  `INKTERM_E2E_*` only with the `e2e-hooks` feature (`just mux-guard`, `hook_guard`).

Fixed in this pass (all low, D-SS-89):

| Finding | Fix | Test |
|---|---|---|
| Restart Sessions could `SIGTERM` a reused pid (alerts may stay open for minutes) | only a process named `inkterm-mux` is signalled; another name means the old server is gone | `compat::restart_never_signals_a_reused_pid` |
| `options.env` could set `INKTERM_PANE_ID` (fails closed, breaks notes) | the three server-owned names are dropped from `options.env` too | `sec::the_server_owned_variables_win_over_options_env` |
| Resume line and held input written on the event thread (a full PTY queue stalls all panes) | written from a thread of its own in writes of at most 64 KiB; input keeps queueing behind it in order, and a full hold makes the connection wait instead of dropping keys (D-SS-74) | `agent::*` resume tests |
| Duplicate JSON keys in `settings.json` (Claude keeps the last, the edit the first) | a repeated member name makes the file unreadable, unedited | `claude_hooks::unreadable_shapes_are_refused` |
| Temporary files of the hook install followed symlinks, not exclusive | stale file removed, then `create_new` + `O_NOFOLLOW`; the shim is streamed into it | `claude_hooks::*` |
| A large `Model.Put` could make the next start drop the session and overwrite the file | `Put` refused when its file would pass the read cap minus 512 KiB; an oversized file is set aside as `.bad`; a file form over the cap is never written (the last good file stays) | `model::put_checks_*`, `state::*` |
| Enable installed the shim before validating the settings text | text first, then the shim | `claude_hooks::*` |
| Shim panicked on a non-UTF-8 argument | `args_os` | - |
| A hand-run `inkterm-mux --version` started a server in the real directory | only no argument or `--detach` start a server; `--version`, usage exit 2 | `compat::only_the_server_arguments_start_a_server` |

Accepted (documented, not changed):

- The resume line is typed at the first OSC 133 A of the pane, also when a profile command runs
  instead of the login shell (for example `ssh` to a host with shell integration). The text is
  fixed and validated, so this is a wrong target, not an injection. Refusing a resume when
  `options.command` is set would need the GUI to stop sending the login shell as a command;
  re-check in the real-use test.
- `INKTERM_MUX_DIR` and `INKTERM_MUX_IDLE_GRACE_MS` are honoured in release builds (server, GUI,
  shim): whoever sets the hook's environment can point the shim at its own socket. Same uid only
  (D-SS-26).
- `is_ours` matches the shim path as a substring; Remove also removes a foreign command that
  contains `/Inkterm/bin/inkterm-note`.
- The atomic rename breaks a hard link to `settings.json` and drops its xattrs and ACLs; a write
  by Claude Code between read and rename is lost (the backup keeps it).
- `.bak` copies of `settings.json` (0600) are never cleaned up and may hold `env` keys.
- `claude_hooks` uses `$HOME` (as Claude Code's `~` does), the server the passwd record.
- Existing `mux.log` and `mux.lock` are not re-tightened to 0600; both sit in 0700 directories.

NOT VERIFIED: Claude Code's handling of duplicate keys (assumed last-wins); whether Claude Code's
bash sandbox blocks the shim's socket; `LOCAL_PEERPID` against a real older release server (only
the tests' protocol-0 server); the hook command with a non-UTF-8 `HOME`.

## Supply chain (WP12)

Work package M6-WP12, 2026-11-18. Analysis only: no dependency, `Cargo.toml`, `Cargo.lock` or
`deny.toml` change was made. Tool: `cargo-deny 0.20.2` with the advisory DB fetched on
2026-11-18; graph targets `aarch64-apple-darwin` and `x86_64-apple-darwin` (`deny.toml`).
Version facts come from the crates.io API and the public `pop-os/cosmic-text` repository.

### `cargo deny check`

| Check | Result |
|---|---|
| advisories | ok: 0 errors, 0 warnings, 2 notes (the ignored RUSTSEC-2026-0192 and its "ignored here" note). No yanked crate (yanked is reported by this check). |
| bans | ok: 0 errors, 0 warnings (`multiple-versions = "allow"`, `wildcards = "deny"`) |
| licenses | ok: 0 errors, 0 warnings (189 notes are the per-crate licence listing) |
| sources | ok: 0 errors, 0 warnings |

With the ignore removed (scratch copy of `deny.toml`, `--config`), `advisories` fails on
RUSTSEC-2026-0192 only. It is therefore still the only ignore and still needed.

### D99 / D118 re-check: RUSTSEC-2026-0192 (`ttf-parser` 0.25.1 unmaintained)

- Path: `ttf-parser 0.25.1 <- fontdb 0.23.0 <- cosmic-text 0.19.0 <- inkterm-render`. No other
  crate uses `ttf-parser`. The advisory names `skrifa` as the maintained alternative; the graph
  already contains `skrifa` 0.40.0 / 0.44.0 and `read-fonts` 0.37.0 / 0.41.0 (via cosmic-text
  and swash).
- `fontdb` 0.24.0 (2026-07-29) no longer depends on `ttf-parser` (its dependencies are `log`,
  `slotmap`, `tinyvec`, optional `fontconfig-parser` and `memmap2`).
- `cosmic-text` 0.19.0 (2026-04-22) is still the latest release and requires `fontdb ^0.23`.
  Its `main` branch moved to `fontdb 0.24` ("bump fontdb to 0.24; drop ttf-parser cargo deny
  clause", 2026-09-20), `harfrust 0.12` (from 0.5), `skrifa >= 0.40, <= 0.44`, and also
  changed shaping ("Decouple decoration from shaping", #511, 2026-10-27). It is unreleased.
- **Recommendation: keep the ignore.** No released `cosmic-text` drops `ttf-parser`; a git
  dependency would break the `sources` policy, and patching `fontdb` 0.24 under 0.19 is not
  semver compatible. Upgrade to the first `cosmic-text` release that carries `fontdb >= 0.24`
  (expected 0.20) and then delete the ignore in the same change.
- API-change risk of that upgrade: medium. `cosmic-text` 0.x minors break APIs; #511 touches
  the shaping / decoration path that `inkterm-render` uses, and `harfrust` jumps 0.5 -> 0.12
  (shaping output may change, so render snapshots need a review). `fontdb` 0.24 changes face
  loading (no `ttf-parser` face parse), which touches font discovery and fallback. Gate the
  upgrade on the render snapshot tests and the font fallback tests.
- Risk of keeping it: low. The notice is "unmaintained", not a vulnerability; `ttf-parser` is
  only used by `fontdb` to read face metadata of system and bundled fonts, not to parse
  attacker-supplied data from the PTY.

### Dependency hygiene

macOS graph (normal, build and dev edges): 235 packages; `Cargo.lock` holds 391 (other
platforms included).

- **Duplicate versions** (`cargo tree -d`, macOS): `bitflags` 1.3.2 / 2.13.2, `block2` 0.5.1 /
  0.6.2, `objc2` 0.5.3 / 0.6.5, `objc2-app-kit` 0.2.2 / 0.3.2, `objc2-foundation` 0.2.2 /
  0.3.2 (all through `winit` 0.30.13), `font-types` 0.11 / 0.12, `read-fonts` 0.37 / 0.41,
  `skrifa` 0.40 / 0.44 (cosmic-text vs swash), `miniz_oxide` 0.8 / 0.9, `rustc-hash` 1 / 2,
  `smol_str` 0.2 / 0.3, `syn` 2 / 3. Cost is build time and binary size only; no action.
- **Git or path sources:** none from git. Path sources are only the six workspace crates.
  (The test tool `esctest2` is cloned by `just setup` at a pinned commit into the git-ignored
  `tools/esctest2/`; it is not a Cargo dependency.)
- **Yanked versions:** none (advisories check).
- **Build scripts** (31) are almost all from large, well-known projects (rust-lang, dtolnay,
  gfx-rs/wgpu, rust-windowing, serde, crossbeam, objc2, tauri for `muda`). Single-maintainer
  crates with build code or proc-macros: `alloca` 0.4.0 (owner `playX18`, compiles C through
  `cc`; dev-only through `criterion`), `document-features` (`ogoffart`, proc-macro), `slotmap`
  (`orlp`), `zmij` (`dtolnay`). Single-maintainer runtime crates: `self_cell` (`Voultapher`),
  `pxfm` / `moxcms` (`awxkee`, image colour management under `image`). None is a finding;
  keep the exact pins (`=x.y.z`) and review their diffs on upgrade.
- **Proc-macros** (7): `bytemuck_derive`, `document-features`, `foreign-types-macros`,
  `serde_derive`, `thiserror-impl`, `tracing-attributes`, `zerocopy-derive`.
- **FFI / unsafe-heavy:** the `objc2` family (AppKit, Foundation, Metal, CoreAudio,
  UserNotifications), `core-foundation` / `core-graphics`, `coreaudio-rs` / `cpal` (sound),
  `wgpu-hal` (Metal, plus `libloading`), `libc`, `rustix` / `rustix-openpty` (PTY), `memmap2`
  (font files via `fontdb`), `zerocopy`, `bytemuck`. All are the expected platform layer of a
  native macOS app; no unexpected native code.
- **Network and TLS crates: none in the macOS graph.** No `tokio`, `mio`, `hyper`, `reqwest`,
  `rustls`, `native-tls`, `openssl`, `ring`, `url` or socket crate. `tokio` and `mio` exist in
  `Cargo.lock` only for other platforms (`tokio` via `winit` default features ->
  `wasm-bindgen-futures` on wasm; `mio` via `notify` on Linux); `cargo tree -i` for the macOS
  target prints nothing for either. Consistent with SEC-7. Low hygiene item: `winit` is used
  with default features (`wayland`, `x11`), which only adds lock-file noise on macOS.

### Licences

All third-party licences are permissive and compatible with publishing under the planned
`MIT OR Apache-2.0` (SPEC 11 M6 release readiness; licence files are WP9): MIT, Apache-2.0
(two with LLVM-exception), BSD-2/3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0 (`notify`).
Copyleft check: `self_cell` 1.3.0 is `Apache-2.0 OR GPL-2.0-only`; the Apache-2.0 option is
taken, so no copyleft obligation. `Unlicense` (`memchr`, `aho-corasick`, `walkdir`,
`same-file`, `byteorder-lite`) and `0BSD` (`adler2`) appear only as one option of an
`OR MIT` expression. No MPL-2.0, LGPL or GPL-only crate is in the graph. The six workspace
crates show as "Unlicensed" until WP9 sets `license = "MIT OR Apache-2.0"`; `deny.toml`
ignores private crates, so this needs no deny change. Unicode-3.0 and CC0-1.0 still await
owner approval (D4).

### Esctest known-fail summary

`tests/esctest/known-fail.txt` has 260 lines: 3 header lines and **257 entries** (matches
`docs/TESTING.md`; VPA moved to known-good in WP4, so the margins group is 80, was 81). The suite was not re-run; this review reads the list.
"Security-relevant" means the test involves a reply to the host, a query, or a mode that
changes what input is sent.

| Group | Count | Security-relevant | Verdict |
|---|---|---|---|
| Left/right margins (DECLRMM / DECSLRM) | 80 | no | accepted (core limitation of `alacritty_terminal`, same as Alacritty; vttest differences get a D entry in WP4) |
| VT420 rectangle / column editing (DECCRA, DECFRA, DECERA, DECSERA, DECIC, DECDC, DECBI, DECFI) | 34 | no (DECRQCRA exists only behind the test `esctest-harness` feature) | accepted (core limitation; WP4 D entry for vttest section 11) |
| Selective erase / protection (DECSCA, SPA / EPA, DECSED, DECSEL) | 22 | no | accepted (core limitation; WP4 D entry) |
| Reverse wraparound (DECSET 45) | 10 | no | accepted (core limitation) |
| DECALN homing, mode 47 alt-screen contents (D23) | 2 | no | accepted (kept for T-REF fixture / D23) |
| xterm window operations (move, resize, iconify, push/pop, window and icon label reports) | 28 | yes: `ReportIconLabel`, `ReportWindowLabel` are title reports | accepted (SEC-1: title / label reports must never be answered; programmatic window changes are deliberately not offered) |
| 132-column switching (DECCOLM), DECSCL | 4 | no | accepted (not in scope; a program may not resize the window) |
| DECRQM for unknown modes answers 0 | 22 | yes: query answered (reply echoes only the parsed numeric mode with state 0; no raw input); includes KAM, SRM, DECBKM, which change input | accepted (no raw input is echoed; not implementing KAM / SRM / DECBKM means no program can lock the keyboard, turn on local echo or change Backspace) |
| VT420 extended DSR (DECCKSR, DECMSR, keyboard, printer, locator, UDK, ...) | 9 | yes: queries | accepted (not answering is the safe default) |
| DECRQSS other than `m`, ` q`, `r` | 5 | yes: report-back | accepted (SEC-1 by design; request text never echoed) |
| Title report after RIS (`RIS_ResetTitleMode`) | 1 | yes: title report | accepted (SEC-1) |
| DA1 / DA2 levels (DA1 `?6c`, or `?62;4;22c` with images on, `handler.rs:690-694`; own DA2; not VT525) | 4 | yes: query answered with a fixed reply | accepted (constant reply, no injection surface) |
| xterm special colours OSC 5 / OSC 105 | 19 | minor: OSC 5 has a query form | accepted (not implemented, so nothing is answered) |
| X11 Xcms colour specs (CIE*, TekHVC, RGBi) | 14 | no (parse of set requests) | accepted (Xlib feature) |
| XTSAVE / XTRESTORE (CSI ? s / CSI ? r) | 2 | indirect: saved modes include input modes | accepted (xterm extension; not having it cannot enable an input mode) |
| xterm more(1) fix (DECSET 41) | 1 | no | accepted (xterm-specific) |

Total 257. No known failure is a security finding: every report-back related entry fails
because Inkterm answers less than xterm (SEC-1), never more. No group needs a WP2 fix. For
WP4 (vttest complete pass, D109), the core-limitation groups (margins, rectangle editing,
selective erase, reverse wrap) need D entries where vttest sections 8 and 11 show them.

### Open items

- Remove the RUSTSEC-2026-0192 ignore when a `cosmic-text` release with `fontdb >= 0.24` is
  published (D118); re-run this section's checks then.
- `cargo audit` (0.22.2, 1527 advisories loaded, 391 lock entries scanned): no
  vulnerability; one allowed warning, RUSTSEC-2026-0192 (unmaintained). `cargo audit` scans
  every platform in `Cargo.lock`, `cargo deny` only the macOS targets; both agree.

## Repository hygiene (WP11)

Scan date 2026-11-18, on everything that would be published: all 7 commits reachable from
`main` (6) and `m6-wip` (7) (`git log --all`; no tags, no stash), all 698 blobs in the
history including replaced versions (no path was ever deleted), and the `m6-wip` working
tree with every untracked, non-ignored file (`git ls-files -co --exclude-standard`, 659
files, `fuzz/` and `tests/tools/` included). Text and binary files were both searched. The
owner's identity is referred to as "the current identity"; values are never written here.

| Category | Result |
|---|---|
| Secrets | 0. Private-key and certificate headers, AWS / GitHub / GitLab / Slack / OpenAI / Anthropic / Google key formats, `api/secret/access key/token = <value>`, `password = "<value>"`: no hit. No `.env`, `.pem`, `.key`, `.p12`, `.crt`, `id_rsa`, `.netrc`, `credentials` file in history or tree. |
| Local absolute paths | 0 real home paths: the current account name has 0 hits in history and tree (binaries included). Synthetic test paths only (`/Users/me`, `/Users/a`, `/Users/o`, `/Users/someone`) in `crates/inkterm-app/src/{apple_events,cli,ipc,paste,session_glue,t_sec_app}.rs`, `crates/inkterm-app/src/layout/tests.rs`, `crates/inkterm-term/src/reports.rs`, and the literal prefix `/Users/` in `docs/TESTING.md`, `docs/DEVIATIONS.md` (D124 check). The upstream Alacritty fixtures (`crates/inkterm-term/tests/ref/upstream/*/alacritty.recording`) contain Alacritty maintainers' home paths, user and host names; they are unmodified Apache-2.0 fixtures already public upstream (NOTICE 2.4). Accepted. |
| Identity in file contents | 0. Full name, e-mail, e-mail local part and domain, last name and account name: no hit in history or tree. The first name matches only as a substring inside an unrelated English word in `docs/DEVIATIONS.md` (false positive). Commit messages: 0 hits, no AI-attribution trailers. |
| Identity in commit metadata | All 7 commits carry the current identity as author and committer (one distinct value per field). Fixed by the D100 rewrite at the publish stage (`scripts/rewrite-history.sh`, below). The commit dates carry a non-UTC time-zone offset; the rewrite keeps each UTC instant and sets every offset to `+0000` (D100, owner decision 2026-11-18). |
| Large binaries | No file over 7.3 MB. 32 blobs over 1 MiB; all history blobs 107 MiB uncompressed (object store 70 MiB). Screenshots `docs/m0..m4/*.png`: 38 blobs, 59.5 MiB, largest `docs/m4/lamp-tilt.png` 7.3 MB and `docs/m0/fonts-side-by-side.png` 7.0 MB. Goldens `tests/golden/*.png`: 66 blobs, 24.1 MiB. 25 PNG paths have more than one version in history. Not a security finding; size only (see open items). |
| Junk | No `.DS_Store`, editor backup, log, `target/` or profiling file in history or tree. Fixed in WP11: the untracked `tests/tools/m1/__pycache__/vttest-s2-sgr.cpython-314.pyc` was deleted and `.gitignore` now ignores `.DS_Store`, `__pycache__/` and `*.pyc` (no global excludes file is configured, so the repository file must carry them). |
| Third-party content | Every third-party file is listed with source and licence in `NOTICE` and `assets/ASSETS.md`: Courier Prime, IBM Plex Mono, Cutive Mono, Monaspace Xenon (OFL-1.1, licence files beside the fonts), Alacritty reference fixtures (Apache-2.0, `LICENSE-APACHE` beside them), xterm modified-keys table, vttest screen snapshots. esctest2 (GPL-2.0) lives only in the git-ignored `tools/`; reference screenshots stay in the git-ignored `docs/reference/`. Sounds and icon are generated in the repository. Fuzz seed corpora (`fuzz/corpus/*`, 14 binary seeds) are the project's own (`fuzz/README.md`). No unlicensed content found. |
| Internal / company references | 0. No corporate or bank domain, internal host name, intranet, ticket-system or chat URL, and no private IPv4 address. "bank" occurs only as the sound bank (`crates/inkterm-audio`), `.local` only as the test host `mac.local`, a shader field and in the upstream fixtures. |
| Screenshots | All 36 `docs/m0..m4/*.png` and all 41 `tests/golden/*.png` inspected visually: each shows only an Inkterm window or prototype with synthetic content (prompts `ink@inkwell`, `user@inkterm`, demo listings, SPEC text, vttest screens). No desktop, menu bar, other application, notification or personal data. PNG metadata: only `date:create` / `date:modify` text chunks (5 files), no path or user name. |

### History rewrite (D100)

`scripts/rewrite-history.sh --source <repo> --mirror <new path> --name <AUTHOR_NAME>
--email <AUTHOR_EMAIL>` clones a fresh `git clone --mirror --no-local`, refuses a mirror path
that exists or lies inside the source repository, a target that is not a bare mirror, and
unfilled placeholders (`<...>`, `AUTHOR_NAME`, `AUTHOR_EMAIL`) and any annotated tag (its
tagger would not be rewritten); it disables the mirror's push URL, rewrites author and
committer and sets both date offsets to `+0000` with the same epoch (same UTC instant) with
`git filter-branch --env-filter --tag-name-filter cat -- --all`, removes `refs/original` and
prunes old objects. It then verifies, over every ref except `refs/original`: commit count
(non-zero), ref set, per-ref `git log --format=%T` (non-empty), `%at` / `%ct` epochs, parent
counts and messages per commit, every offset `+0000`, and 0 old-identity values in
`git log --all --format='%an %ae %cn %ce'`. Content is never changed: superseded screenshot
versions stay in history (D100, owner decision). It never pushes; it prints the next steps.

Dry run (2026-11-18) on a scratch mirror of the real repository, identity
`Test Author <test@example.invalid>`: commit count 7 before and 7 after; tree hashes 13
per-ref entries identical, and `git log --all --format=%T` identical to the source (7 lines);
`%at` / `%ct` epochs identical to the source for all 7 commits, parent counts and messages
identical; 26 author / committer offsets checked per ref, 0 not `+0000`; old-identity hits 0
in `git log` and 0 in every commit object of the mirror; all 7 commits on the new identity.
The source refs were unchanged; the mirror was deleted afterwards. Guards checked: mirror
inside the source, existing path, `<...>` and `AUTHOR_NAME` placeholders and missing
`--email` are each refused with exit 2.

### Open items

- Decided (owner, 2026-11-18, D100): commit dates become `+0000` with the same UTC instant;
  the 59.5 MiB of documentation screenshots, with earlier versions of 25 PNGs, stay in
  history (the rewrite changes identity and dates only).
- At publish: run `scripts/rewrite-history.sh` with the D101 identity, re-run this scan on
  the rewritten mirror, push only with the owner's approval.
