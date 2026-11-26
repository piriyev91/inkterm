# Persistent sessions (session server) - specification draft

Status: **draft for the owner's review (2026-11-25), amended the same day: review findings
fixed and open questions Q-SS-1..Q-SS-10 resolved into decision rows (D-SS-44..D-SS-66).**
Separate annex; `SPEC.md` and `docs/DEVIATIONS.md` are not edited until the owner approves it
(merge map in section 9). Decisions **D-SS-1..D-SS-66** (section 8). Suite name **T-SS**,
requirement prefix **FR-SS**.

Claims marked "(verified)" were checked in this repository on 2026-11-25 at `ee29986` (branch
`m10-night-theme`); `app.rs`, `session_glue.rs`, `apple_events.rs` and the new, uncommitted
`dock.rs` of `crates/inkterm-app/src/` are being edited by another package (D-APP-REOPEN-1),
so they are cited by function name and the builder re-greps the lines. "Unverified" marks everything
else; section 10 collects those statements.

Owner decisions (relayed by the coordinator, 2026-11-25; settled, not reopened here):

| # | Decision | Meaning here |
|---|---|---|
| S1 | Inkterm's own background server owns the PTYs and the terminal state; the GUI is a client over a local Unix socket; no tmux dependency | FR-SS-1..FR-SS-4 |
| S2 | The red X of a window and Cmd+Q only detach the GUI; processes keep running. Killing is explicit: closing a pane, tab or workspace (the Cmd+W path with the existing dialogs) and a new "Quit and End All Sessions". Reopening the app or clicking the Dock icon reattaches and brings the windows back | FR-SS-9 |
| S3 | After a reboot behave like herdr: restore workspaces, tabs, splits, names, focus and cwd, and resume AI agent sessions automatically; plain shells start fresh in their cwd | FR-SS-6, FR-SS-7 |
| S4 | An `inkterm attach` CLI (other terminals, SSH) comes later; the protocol must fit it, the CLI is not specified now | FR-SS-3 (D-SS-15, D-SS-18), non-goals |

Feature in one line: a small per-user server process holds every shell and agent; the app
window is a view that can be closed, quit, crash or be updated without ending anything, and a
reboot brings back the layout and resumes the agents.

---

## 1. Scope

### 1.1 In scope

- A new binary `inkterm-mux` (the session server) and a protocol crate; the GUI as its client.
- Detach and reattach semantics for quit, window close, Dock reopen; explicit ending.
- The on-disk state for reboot restore, and agent resume (Claude Code first).
- Tests, bench rows, ci stages, work packages.

### 1.2 Non-goals

- The `inkterm attach` CLI, attach from another terminal, attach over SSH, more than one GUI
  client at a time (S4; a second GUI replaces the first, D-SS-54). The protocol leaves room for
  all three (D-SS-15, D-SS-18).
- Restoring terminal contents after a reboot (unchanged: SPEC Q6 "layout and cwd only",
  `SPEC.md:2709`, verified). Scrollback is never written to disk.
- An agents panel, agent state detection or agent lifecycle marks (unchanged non-goal of
  `docs/specs/sidebar.md` 1.2). Only the session id needed for resume is recorded.
- A general socket API for scripting (herdr's `api`, `pane`, `agent` subcommands).
- A launchd agent, a login item, a menu-bar item, any network listener.
- Live handoff of a running server to a new binary (possible later, D-SS-39).

---

## 2. Research

### 2.1 herdr 0.8.2 (installed, verified read-only 2026-11-25)

| Fact | Evidence |
|---|---|
| Server and client are one binary: `herdr` launches or attaches, `herdr server` runs headless, `herdr server stop` ends it, `--no-session` runs monolithically | `herdr --help` |
| Update keeps the server; a live handoff exists but is opt-in | `herdr update [--handoff]` in `herdr --help` |
| Session file is JSON, `version` 3: `workspaces[]` (`id`, `custom_name`, `identity_cwd`, `active_tab`) -> `tabs[]` (`custom_name`, `focused`, `layout`) -> `layout` is a `Split { direction, ratio, first, second }` / `Pane` tree -> `panes{<n>}` with `cwd` and optional `agent_session { source, agent, kind, value }` | key paths of `~/.config/herdr/session.json` (values not copied) |
| The only `agent_session` shape present is source `herdr:claude`, agent `claude`, kind `id` (the value is the agent's session id) | same file |
| The file is mode 0644 | `stat` |
| herdr learns the id from a **hook the agent itself runs**: `herdr integration install` writes a hook script per agent (17 agents listed by `herdr integration status`); the Claude Code hook reads the hook's JSON input (`session_id`, `transcript_path`, `hook_event_name`, `source`) and sends it to herdr's Unix socket; it exits at once unless `HERDR_ENV=1`, `HERDR_SOCKET_PATH` and `HERDR_PANE_ID` are set in the pane's environment | `herdr integration --help`, `herdr integration status`, the installed Claude hook script |
| What herdr runs on restore (the exact command, staggering) | not found in the help output: unverified |

### 2.2 Other terminals (from common knowledge, not re-read: unverified)

- tmux, Zellij, WezTerm mux: a per-user server started on demand by the first client, socket in
  a per-user 0700 directory, same-uid trust. The server parses the output and the client's
  terminal parses it a second time. After an upgrade the old server keeps running; an
  incompatible client is refused until the server is restarted.
- iTerm2 session restoration: a minimal helper keeps each PTY open while the app restarts.

---

## 3. Existing pieces this builds on (verified unless marked)

| Piece | Where | Fact that matters |
|---|---|---|
| What is persisted today | `crates/inkterm-app/src/layout/session.rs:1-7`, `:27`, `:39-98` | One file, `~/Library/Application Support/Inkterm/session.json`: `Session { version: 1, windows }`; `WindowState { frame, fullscreen, active_tab, spaces (flattened), tabs }`; `TabState { title, focused, zoomed, layout }`; `NodeState::{Pane, Split { axis, ratios, children }}`; `PaneState { profile, cwd, name }`. No terminal contents, no process state, no ids. Nothing else is persisted for sessions. |
| Atomic write and safe load | `layout/session.rs:447-480` (`write_atomic`), `:407-437` (`load`), `:29-33` | Temp file + fsync + rename + directory fsync, file 0600, directory 0700; load refuses symlinks, FIFOs, files over 4 MiB, more than 256 panes, trees deeper than 32; another `version` is ignored. No `deny_unknown_fields`: additive keys are compatible both ways (the D275 precedent, `docs/specs/sidebar.md` FR-SB-3). |
| Writer | `crates/inkterm-app/src/session_glue.rs` `Saver`, `fn capture`, `fn load_restored`, `fn restore_cwd`, `fn pane_cwd`; `app.rs` `fn session_enabled`, `fn restore_session`, `fn exiting` | Change check every 250 ms, write after a 1 s debounce and on exit; off for `-e` and automation runs; a restored pane starts a new shell in the saved cwd (home when the folder is gone); cwd is the OSC 7 report, else the foreground process's cwd (`macos.rs:505`). |
| Workspace model | `crates/inkterm-workspace/src/sidebar.rs:162` (`Sidebar::apply`), `:196` (`import_status`), `session.rs:279` (`restore`), `status.rs:227` (`StatusTracker`) | Pure crate; one `Sidebar` per window is authoritative for spaces, tab order and status (D-SB-j). `import_status` already exists for moving status between windows. `PaneStatus` has no serde derive. |
| Terminal | `crates/inkterm-term/src/terminal.rs:47`, `:67` (`spawn`), `:115` (`with_source`), `:143` (`headless`), `:244` (`snapshot_into`), `:293` (`take_events`) | `Terminal` hides the engine behind `&self` methods (snapshot with damage, selection, search, links, scroll, input modes). `with_source` and `headless` already run an engine without a PTY. |
| PTY thread | `crates/inkterm-term/src/pane.rs:23-36`, `:266`, `:282` | One thread per pane; parse under a fair mutex, yielding every 64 KiB or 2 ms; one ordered write queue (input 16 MiB cap -> `QueueFull`, replies 1 MiB cap); wakeups coalesced; panics contained by `guarded`. |
| Events | `crates/inkterm-term/src/types.rs:502-540` | `Title`, `ResetTitle`, `Bell`, `ClipboardStore`, `ClipboardLoadRequest`, `Cwd`, `PromptMark`, `CommandFinished`, `CommandRunning`, `ChildExit`, and render-side ones. |
| Spawn inputs | `types.rs:802-818` (`PtyOptions`), `:610` (`TerminalConfig`) | Command, cwd, env, `INKTERM_PANE_ID`, locale, shell-integration injection (bundle path), scheme; scrollback, palette, OSC 52 policy. Neither type has serde today. |
| Child environment | `crates/inkterm-term/src/sys.rs:237` (`environment`), `terminal.rs:79` | `environment` only **adds** keys (`TERM`, `COLORTERM`, `INKTERM_*`, `TERM_PROGRAM*`, `LANG`, profile env, injection); the map goes to the PTY library as `Options.env`, so the child also inherits the spawning process's whole environment (verified for the add-only map; that the library keeps the inherited environment is the review's finding, library source not re-read: unverified). |
| Single instance and socket hardening | `crates/inkterm-app/src/ipc.rs:1-24`, `:52`, `:232` (`peer_uid`), `:348` (`ensure_dir`), `:442` (`claim`) | `$TMPDIR/inkterm-<uid>/` 0700, owned by the uid and not a symlink; `flock` on `ipc.lock` decides the instance; socket 0600; both ends check `getpeereid`; 2 s I/O timeouts; frames = 4-byte big-endian length + JSON, 64 KiB cap; socket path at most 103 bytes. The pattern is reused, the GUI's own `new_window` socket is unchanged. |
| Quit and close today | `app.rs` `fn quit_all`, `fn close_win`, `fn keeps_running`, the `WindowEvent::CloseRequested` arm; `crates/inkterm-app/src/close.rs:13-21`, `:68`; `apple_events.rs:180`, `:277` | Cmd+Q and the quit Apple Event ask once when programs run, then end everything; the red X asks (`confirm_close_window`) and closes the window with its panes; the app stays open with no window; Reopen focuses a window or opens a new one (`fn open`). |
| Menus | `crates/inkterm-app/src/menu.rs:223-224`, `:250`, `:300` | Actions `ClosePane`, `CloseWindow`, `CloseWorkspace`, `Quit`. |
| Dock (in progress, uncommitted working tree) | `crates/inkterm-app/src/dock.rs` module doc (D-APP-REOPEN-1) | Another package adds `applicationShouldHandleReopen:hasVisibleWindows:` and `applicationDockMenu:` to winit's delegate class at run time, with a Dock menu of "New Window" and the open windows fed by a snapshot (`set_windows`). FR-SS-9 extends that menu; it does not add a second mechanism. Not committed at `ee29986`: re-check when WP-SS7 starts. |
| Budgets | `SPEC.md:2306-2348`, `docs/PERF.md:258-275` | Key latency p99 <= 8 ms; throughput >= 40 MB/s with no frame gap over 100 ms; idle 0 frames and <= 0.3% CPU; cold start <= 400 ms; 150 MB one pane, 40 MB per additional pane (phys_footprint, D264). |
| ci | `scripts/ci/run.sh:24`, `:42`, `:68`, `:121`; `docs/specs/ci.md` 2.2, 3 | Stage list, timeouts, gui flag, kind; every stage runs with its own `HOME` and `TMPDIR`. |

---

## 4. Functional requirements

### FR-SS-1 Process model

- **D-SS-1 A separate binary.** The server is `inkterm-mux`, built from a new crate
  `crates/inkterm-mux` (server library + binary) on top of a pure crate
  `crates/inkterm-mux-proto` (frames, messages, version negotiation; serde only,
  `#![forbid(unsafe_code)]`). It depends on `inkterm-term` and `inkterm-workspace` and on **no**
  winit, wgpu or AppKit crate. It ships in the bundle beside `inkterm`
  (`Contents/MacOS/inkterm-mux`) and is signed with it. Reason: no Dock presence, a small
  footprint for a process that lives for weeks, and a crash in rendering code cannot reach the
  shells. (Alternative considered: `inkterm --server`, herdr's shape; rejected because the
  process would map the whole GUI stack.)
- **D-SS-2 Started on demand.** The GUI spawns it when it needs a session and none answers:
  double fork (the GUI reaps the short-lived middle child at once, so the server is never the
  GUI's child and never a zombie under a live GUI: D-SS-56), `setsid`, stdio on `/dev/null`,
  working directory `/`, every descriptor close-on-exec, default QoS (no background class,
  D-SS-62), environment per D-SS-46. No launchd job. The spawn starts before GPU initialisation
  so both run in parallel (cold start budget, FR-SS-4).
- **D-SS-46 A defined server environment.** The server starts from an empty environment plus an
  allow-list built from the **login** environment, never copied from the GUI that spawned it:
  `HOME`, `USER`, `LOGNAME`, `SHELL` from the account record (`getpwuid`), `TMPDIR` from the
  per-user temp directory (`confstr`), `PATH=/usr/bin:/bin:/usr/sbin:/sbin` (the login shell
  builds the rest), and `SSH_AUTH_SOCK`, `__CF_USER_TEXT_ENCODING` from launchd's user
  environment (lookup mechanism: unverified, the builder picks it). Each `Pane.Spawn` carries the
  pane's complete environment additions (today's `environment()` map, profile env included); the
  server spawns the child from its own allow-list plus those additions with the inherited
  environment cleared. So a first launch from a herdr or tmux pane leaks no `HERDR_*`, `TMUX`
  or other key into any pane, and a Finder launch and a CLI launch give identical pane
  environments. Monolithic mode keeps today's inheritance (unchanged).
- **D-SS-3 One per user and state directory.** The holder of an exclusive `flock` on
  `mux.lock` in the server directory is the server (the `ipc.rs:442` pattern); a second start
  exits 0 at once. A socket file found beside a lock that was just taken is stale and replaced.
  Server directory (hardening: D-SS-24): `~/Library/Application Support/Inkterm/mux/`; when the socket
  path would exceed 103 bytes, `$TMPDIR/inkterm-<uid>/`. `INKTERM_MUX_DIR` overrides it (tests).
- **D-SS-4 Lifetime.** The server survives every GUI exit. It exits on its own when it has no
  live pane **and** no connected client (checked on each pane exit and client disconnect, no
  timer), after a final state write. `SIGTERM`: write state, hang up every pane, exit; exits it
  causes itself create no tombstone (D-SS-53) and clear no note. `SIGHUP` and `SIGPIPE` are
  ignored.
- **D-SS-45 Freeze before the system ends things.** On a logout, restart or shutdown quit
  (D-SS-64) and on `NSWorkspaceWillPowerOffNotification` the GUI sends `Server.Freeze` before it
  exits. The server writes the state at once and then persists **no** further change (note
  clears, tombstones, exits, `Model.Put`) until a `gui` client attaches again (which lifts the
  freeze, e.g. after a cancelled logout). Agents, hooks and the server then receive `SIGTERM` in
  any order without touching the saved notes.
- **D-SS-5 Crashes.** GUI crash: nothing ends; the next launch reattaches. Server crash: the
  PTYs close, so the processes end; the GUI notices the closed socket, starts a new server and
  runs the cold restore of FR-SS-6 (layout, cwd, agent resume) with one notice per window
  ("The session server stopped; sessions were restarted."). Per-pane panics stay contained
  (`pane.rs:266`), end that pane only and are reported as `PaneEvent::Fault` (D-SS-58).
- **D-SS-57 Crash-loop cap.** The GUI respawns a server at most 3 times in 60 s. After that it
  stops, shows one notice ("The session server keeps stopping; this run uses in-app sessions.")
  and runs monolithic until the next launch; the state file is left as the last server wrote it.
- **D-SS-62 App Nap and QoS.** The server is a plain process without AppKit, so App Nap as such
  does not apply to it (unverified); it is spawned with the default QoS, never sets a background
  class or `setpriority`, and its idle cost is gated by `ss_idle_detached`. Throttling of a
  detached server is a real-app checklist item (5.1 item 7).
- **D-SS-6 Monolithic mode stays.** With `session.persistent = false`, `--no-session`, an `-e`
  run or an automation run (`instance.rs:284`), panes are in-process exactly as today. It keeps
  exit-code semantics for `-e`, keeps every existing e2e and bench stage valid, and is the
  baseline of the A/B bench rows.
- **D-SS-7 Development builds never touch the live server.** A binary that does not run from an
  `.app` bundle uses the server only when `INKTERM_MUX_DIR` is set; otherwise it runs monolithic
  and logs one line.

Acceptance:

- AC-1.1 Quit the GUI with a `sleep 600` in a pane: the `sleep` pid and the server pid are alive
  afterwards; the Dock shows no Inkterm process icon.
- AC-1.2 Two concurrent starts in one directory leave exactly one server; the other exits 0.
- AC-1.3 Closing the last pane with no client connected ends the server within 1 s and removes
  `mux.sock`; `mux.lock` may stay.
- AC-1.4 `kill -9` of the server while a GUI is attached: within 2 s every window shows the
  notice and restored panes in the saved layout and folders.
- AC-1.5 `cargo tree -p inkterm-mux` lists no `winit`, `wgpu`, `objc2-app-kit`; `otool -L` of
  the shipped binary lists no AppKit, Metal or WebKit framework.
- AC-1.6 A client started with `HERDR_PANE_ID`, `TMUX` and `FOO` set spawns a server and a pane:
  the pane's `env` contains none of them; a second run with a minimal (`env -i HOME=..`) client
  gives a byte-identical sorted pane `env` apart from `INKTERM_PANE_ID` and
  `INKTERM_PANE_TOKEN` (T-SS-REAL `env_isolation`).
- AC-1.7 The server exits while a GUI stays attached: `ps` shows no zombie child of the GUI.
- AC-1.8 A server that dies at once on every start: the GUI makes exactly 4 starts (first plus
  3 respawns), then shows the notice and a working monolithic window.

### FR-SS-2 State split

| State | Server | GUI |
|---|---|---|
| PTY, child process, write queue | owns | - |
| VT engine: grid, scrollback, modes, title, palette overrides, prompt marks | **authoritative** engine per pane | a **mirror** engine per subscribed pane, fed the same bytes (D-SS-8) |
| Replies to queries (DSR, DA, colour queries, focus reports) | answers, attached or not | mirror replies are dropped (D-SS-9) |
| Pane facts: alive, exit status, cwd, foreground program, agent note | owns, pushes changes | cached copy |
| Status marks: running since, last result, bell / output / result unseen | owns (`StatusTracker` per pane), pushes events | feeds the sidebar from them (D-SS-11) |
| Workspace model: windows, spaces, tabs, split trees, names, focus, frames | stores the current document and writes it to disk | the only writer while attached (D-SS-10) |
| Rendering, lamp and look, fonts, effects (fall, mark, wanderer) | - | owns |
| Selection, search, link detection, scroll position | - | owns (on the mirror) |
| Key and mouse encoding, IME, shortcuts | - | owns (reads modes from the mirror) |
| Clipboard (OSC 52 store and confirmed load), notifications, sounds, Dock badge | - | owns |
| Configuration | never reads `config.toml` | sends what a pane needs with each spawn |

- **D-SS-8 Two engines, one byte stream.** The server parses every byte for its own state and
  forwards the same bytes, in order, to the subscribed GUI, which parses them into a mirror
  engine. The whole public `Terminal` surface (`terminal.rs:47`) keeps working locally and
  unchanged for `win/` and the renderer; damage is still computed by the engine that feeds the
  renderer. (Alternative considered: a thin client that receives cells; rejected for v1 because
  selection, search, links and scrolling would all become round trips, and a foreign-terminal
  client (S4) needs a byte stream anyway.)
- **D-SS-9 Mirror mode.** A mirror engine never writes replies. Exceptions go through the GUI
  on purpose: a confirmed OSC 52 load answer and nothing else. The server engine never answers
  an OSC 52 load itself. While no GUI is attached, OSC 52 stores, bells and notifications are
  dropped (the unseen flags record that something happened).
- **D-SS-10 The model document.** The server keeps one document: today's `Session`
  (`layout/session.rs:39`) plus the additive fields of FR-SS-6. The GUI replaces it with
  `Model.Put { rev, doc }` through the existing debounce (`Saver` targets the server instead of
  the file); the server rejects a stale `rev`. The server overlays the per-pane facts it owns
  (cwd, agent note) when it writes the file. Command-level mutation is deferred until a second
  writer exists (S4). Reconciliation on attach: a live pane that no document row references is
  added as a tab of the front window (never ended silently); a row whose key has a tombstone
  (D-SS-53) gets today's on-exit rule and is never restarted; only a row whose key is neither
  live nor tombstoned (a new server after a reboot or crash) is started cold.
- **D-SS-53 Tombstones per key.** The server records a tombstone `{ key, status }` when a pane is
  ended by `Pane.Kill` or its child exits (detached or not), except exits the server causes
  itself on `SIGTERM` / shutdown and anything while frozen (D-SS-45). Tombstones are kept in
  memory and in the state file (`mux.tombstones`, keys and exit status only) and pruned when a
  `Model.Put` no longer references the key. A pane killed before the next `Model.Put`, or one
  that exited while detached, is therefore never resurrected as a cold row.
- **D-SS-11 One status source.** Sidebar status, sounds, notifications and the Dock badge are
  driven by the server's `PaneEvent`s for **every** pane, subscribed or not. Effects tied to a
  drawn frame (gutter prompt marks, result mark, letter fall, lamp targeting) keep using the
  mirror's events. The GUI reports `Pane.Seen` when its sidebar marks a pane seen, so the
  server's unseen flags follow.
- **D-SS-12 Lazy mirrors.** A pane is subscribed when its tab is first shown in this GUI run,
  and stays subscribed. Panes of tabs never shown have no mirror, so their scrollback is held
  once. The duplicated scrollback of a shown pane is accepted (owner, was Q-SS-6); a thin
  client or shared memory is reconsidered only on a failed `ss_mem` row, and eviction of
  long-hidden mirrors is added only then (the D-SB-y approach).
- **D-SS-13 Exited panes.** A child that exits while detached leaves a held pane (contents and
  exit status kept, key tombstoned, D-SS-53) until a GUI attaches and applies today's on-exit
  rule.
- **D-SS-14 Hotkey window.** Its panes are server panes like any other and survive detach;
  closing the hotkey window still ends its session (unchanged, `app.rs` `fn close_win`).

Acceptance:

- AC-2.1 A program that sends a cursor-position query while no GUI is attached gets its answer
  (T-SS-REAL `detached_reply`).
- AC-2.2 After any byte sequence of the reference corpus, the mirror's snapshot equals the
  server's (cells, cursor, modes, marks, links, colour overrides) (T-SS-MIRROR).
- AC-2.3 A command that finishes in a never-shown tab sets its sidebar mark and plays its sound
  with no mirror created for that pane (hook counter `mirrors`).
- AC-2.4 `kill -9` of the GUI between a split and the next `Model.Put`: after relaunch the new
  pane is present as a tab; no process was ended.
- AC-2.5 `Pane.Kill` then `kill -9` of the GUI before the next `Model.Put`: after relaunch the
  pane is not restarted. A shell that runs `exit` while no GUI is attached: after relaunch it is
  not restarted and today's on-exit rule applies (T-SS-MODEL, T-SS-E2E).

### FR-SS-3 Wire protocol

- **D-SS-15 Transport.** `AF_UNIX` stream sockets only. One **control** connection per client
  (model, spawn, kill, facts, events) and one **data** connection per subscribed pane (output
  down, input up). Per-pane connections give each pane its own kernel flow control, so a
  flooding pane never delays another, and one data connection is exactly what a single-pane
  remote client (S4) will carry.
- **D-SS-16 Framing.** Every frame: 4-byte big-endian length, 1-byte type, payload (the
  `ipc.rs` length convention plus a type byte). Control payloads are JSON (unknown fields
  ignored, unknown message kinds answered with `Unsupported`, never fatal); `Input`, `Bytes`
  and `Replay` payloads are raw bytes. Caps: control 4 MiB (the session file cap,
  `session.rs:29`), data 64 KiB (`pane.rs:23`). An oversized or malformed frame closes that
  connection only.
- **D-SS-17 Versioning.** First frame each way: `Hello { proto_min, proto_max, build, kind }`
  -> `Welcome { proto, build, server_pid, started, caps }` or `Refuse { reason, proto_min,
  proto_max }`. `proto` is one integer, raised only for incompatible changes; additive fields
  and new message kinds need no raise. `kind` is `gui` or `note` (FR-SS-7); `attach` is
  reserved.
- **D-SS-54 The newest GUI takes over.** When a second `gui` client is welcomed, the server sends
  the old one `Bye { reason: "replaced" }`, closes its control and data connections and keeps
  every pane (tmux `attach -d`). An old GUI that reads `replaced` exits without ending anything;
  one that is hung is simply cut off. This covers a fast quit and relaunch (the old process still
  tearing down) and a hung GUI. The single-instance lock of the GUI (`ipc.rs:442`) is unchanged;
  the takeover only matters when that lock has already been released.

Control messages (requests carry an `id`; the reply is `Ok { id, .. }` or `Err { id, code }`):

| Direction | Message | Purpose |
|---|---|---|
| C -> S | `Model.Get` | the document, its `rev`, and `PaneFacts` for every pane |
| C -> S | `Model.Put { rev, doc }` | replace the document (D-SS-10) |
| C -> S | `Pane.Spawn { key?, options, env, config, size, resume }` | start a pane (new, or a cold row) with its complete environment additions (D-SS-46); the reply carries the `key` |
| C -> S | `Pane.Kill { keys }` | hang up panes (explicit close paths only) |
| C -> S | `Pane.Procs { keys }` | foreground program per pane, for the close dialogs |
| C -> S | `Pane.Config { key, config }` | palette and policy changes (live reload, scheme switch) |
| C -> S | `Pane.Seen { key }` | clear unseen flags |
| C -> S | `Server.Shutdown { end_sessions }` | "Quit and End All Sessions", and the version banner's restart |
| C -> S | `Server.Freeze` | logout, restart, shutdown (D-SS-45) |
| C -> S | `Agent.Note { pane, token, agent, event, session_id?, cwd? }` | from `kind = note` only (FR-SS-7) |
| S -> C | `PaneEvent { key, event }` | `Title`, `Cwd`, `Bell`, `CommandRunning`, `CommandFinished`, `Output` (first output since `Seen`, edge-triggered), `Exit`, `Fault { code }` (spawn failure or contained panic, D-SS-58) |
| S -> C | `PaneFacts { key, .. }` | changed facts (foreground program, cwd, agent note present) |
| S -> C | `Bye { reason }` | server is going away |

Data connection (first frame `Subscribe { key, cols, rows }`):

| Direction | Frame | Purpose |
|---|---|---|
| S -> C | `Sized { cols, rows }` | the size the following bytes were produced for |
| S -> C | `Replay` (raw, repeated) then `Live` | the attach image (D-SS-18) |
| S -> C | `Bytes` (raw) | PTY output, in order |
| S -> C | `Exit { status }` | the child ended |
| C -> S | `Input` (raw) | keys, paste, mouse reports; refused with `InputFull` when the 16 MiB queue is full (`QueueFull` today) |
| C -> S | `Resize { cols, rows, px }` | request a size |
| C -> S | `Focus { focused }` | focus reporting (mode 1004) |

- **D-SS-18 Snapshot on attach = a replay stream.** On `Subscribe` the server, under the pane
  lock, serialises its engine into a VT byte stream that rebuilds the state in an empty engine
  of the same size, and registers the subscriber at that exact stream position; live `Bytes`
  follow with no gap and no overlap. Covered: scrollback and both screens (text, attributes,
  wide and zero-width characters, soft-wrap flags), cursor and its style, modes (mouse,
  bracketed paste, focus, application keys, Kitty keyboard flags), scroll region and tab stops,
  title, OSC 4/10/11/12 overrides, OSC 8 links, OSC 133 marks with exit status, OSC 7 cwd.
  **Not covered in v1: images** (their cells replay blank; owner, was Q-SS-8). While a mirror consumes `Replay` it
  suppresses every side effect (bell, clipboard, notifications, effects, status events).
  Reasons: stable across versions (no binary dump of engine internals, FR-SS-8) and directly
  usable by a foreign-terminal client (S4). After the attach, "incremental damage" is the byte
  stream itself: the mirror computes `Snapshot.damage` as today.
- **D-SS-19 Resize ordering (reworked for the one-frame row, D-SS-48).** The server alone
  resizes the PTY and its engine, then emits `Sized` in the output stream; the mirror resizes
  only when it reads `Sized`, so both engines reflow at the same stream position. To fit one
  frame: the server's data-connection reader applies a `Resize` at once (PTY `ioctl` and engine
  reflow under the pane lock, never queued behind PTY reads); if the subscriber's queue then
  holds more than 256 KiB, the server drops it and sends `Sized` + `Replay` + `Live` instead (a
  D-SS-20 resync), so `Sized` never waits behind a backlog. The GUI coalesces drag steps to one
  `Resize` per frame, keeps at most one in flight (latest wins), and on `Sized` reflows the
  mirror and draws in the same frame; until then it draws the last snapshot: never a blank
  frame.
- **D-SS-20 Backpressure.** The server never stops reading a PTY because a client is slow.
  Each data connection has a bounded server-side queue (8 MiB). On overflow the server drops
  that queue and marks the subscriber stale; when the socket is writable again it sends a fresh
  `Sized` + `Replay` + `Live` (a resync), at most 4 per second per pane. Input keeps today's
  limits. Control events are small and never dropped; a control connection that cannot be
  written for 5 s is closed (the GUI reattaches).
- **D-SS-58 `PaneEvent::Fault`.** A spawn that fails (bad cwd after fallback, `fork` error) or a
  pane whose thread panicked (`guarded`, `pane.rs:266`) is reported as `Fault { code }` with a
  fixed code, never free text; the GUI shows the pane's existing error state. The key is
  tombstoned like an exit.

Acceptance:

- AC-3.1 Decoder: every frame type round-trips; truncated, oversized and unknown frames give
  the specified error and never a panic (unit + fuzz target `mux_frames`).
- AC-3.2 Attach during a flood (`yes` running): the mirror equals the server engine once the
  stream is paused (no lost or duplicated byte around the attach point).
- AC-3.3 A client that stops reading for 10 s during `cat` of 100 MB: the `cat` finishes in the
  same time as with no client; the client then shows the final screen after one resync.
- AC-3.4 500 random resizes during output: mirror equals server at the end; no frame was blank
  (frame hook).
- AC-3.5 A `Hello` with a disjoint version range gets `Refuse` and nothing else.
- AC-3.6 A second `gui` client attaches while the first is connected (or stopped with
  `SIGSTOP`): the first gets `Bye { replaced }` and is disconnected; every pane pid is unchanged
  and the second client's replay shows them.
- AC-3.7 A spawn into an impossible environment (fault injected) gives `Fault` with its code and
  no panic of the server.

### FR-SS-4 Latency and cost

- **D-SS-21 A socket, not shared memory.** Recommendation: plain Unix sockets. A keystroke adds
  two socket hops and two thread wake-ups (expected well under 0.2 ms: unverified until WP-SS0
  measures it); shared memory would save the second parse and the second copy of scrollback but
  needs a cell layout shared across versions, cross-process locking and a second mechanism for
  remote clients. It is reconsidered only if a row below fails.
- **D-SS-22 Order of work on the hot path.** Server PTY thread: read -> parse under the pane
  lock -> append the same chunk to each subscriber queue -> unlock -> write the sockets. GUI:
  one thread per subscribed pane reads its data connection and feeds the mirror (the
  `with_source` shape, `terminal.rs:115`), then the existing coalesced wakeup.
- **D-SS-23 / D-SS-59 Timers, stated honestly.** The server blocks in `poll`; it has no periodic
  timer. It has one-shot deadlines, each armed only by an event and disarmed when it fires or
  is no longer needed: the 1 s state-write debounce (armed by a change, D-SS-34); the 5 s
  control-write deadline (armed only while a control write is pending, D-SS-20); the resync
  limit (armed only while a subscriber is stale, D-SS-20); the 5 s first-prompt deadline (armed
  only during an agent resume, D-SS-51). Foreground facts are pushed without polling: the
  foreground program is sampled on `CommandRunning` / `CommandFinished`, on `Pane.Procs` and at
  write time, never on a clock. With nothing changing, no deadline is armed, `poll` waits
  without a timeout and the server makes 0 wake-ups (gated by `ss_idle_detached`). The note
  shim's 200 ms limit (D-SS-36) is in the shim process, not the server.
- **D-SS-47 Key latency is gated against a measured baseline.** The SPEC 9 key-latency row was
  never measured (`docs/PERF.md:275`, "open: owner run", D105) and its probe expects real
  typing (`win/latency.rs:1-4`), so a scripted absolute gate would contradict D105. WP-SS0
  therefore measures a **monolithic baseline and session mode with the same harness**: keys
  injected inside the app at the entry of `Win::key` by an `e2e-hooks` hook (no Accessibility,
  no OS event injection, so D105's reasons still hold), echo stamped by the existing probe.
  The gate is **session p99 <= monolithic p99 + 1 ms** (X = 1 ms proposed: two socket hops and a
  second parse are expected well under it, D-SS-21; a frame at 120 Hz is 8.3 ms, so 1 ms is a
  visible-noise floor, not a budget transfer). The absolute 8 ms row stays D105's owner run,
  done once in session mode at WP-SS11.
- **D-SS-48 Combined memory and resize rows.** Session mode adds a GUI + server memory row (sum of
  both `phys_footprint`, D264 protocol) and measures the SPEC 9 resize row ("reflow + redraw
  within one frame for 10 000 lines; no blank frames", `SPEC.md:2326`) in both modes; D-SS-19 is
  shaped to meet it.

Budgets (the existing SPEC 9 rows stay the gates, measured **in session mode**; new rows are
proposals to confirm at WP-SS0 / WP-SS11):

| Row | Budget | How |
|---|---|---|
| Key latency p99, session mode, relative | <= monolithic p99 + 1 ms (D-SS-47, proposed X) | `ss_latency`: the WP-SS0 harness, both modes, 5 rounds |
| Key latency p99, absolute | <= 8 ms (unchanged gate, D105) | owner run of `just latency-owner` in session mode, WP-SS11 |
| Throughput, `cat` 100 MB to the last line **on screen** | >= 40 MB/s, no frame gap > 100 ms (unchanged gate, D261 load rule) | `ss_cat` |
| Idle, GUI attached, flicker and blink off | GUI: 0 frames, <= 0.3%; server: 0 wake-ups, <= 0.1% (proposed) | `ss_idle`, 30 s |
| Idle, no GUI, 8 idle shells | server 0 wake-ups, 0.00 s CPU in 30 s (proposed) | `ss_idle_detached` |
| Cold start to first frame, server not running | <= 400 ms (unchanged gate) | `ss_cold` |
| Reattach: launch to first frame of an existing pane with 10 000 lines | <= 400 ms (proposed: the same gate) | `ss_attach` |
| First show of a hidden pane with 10 000 lines (replay + parse) | <= 50 ms (proposed) | `ss_attach` |
| Memory, GUI process | the two SPEC 9 rows unchanged | `ss_mem` (D264 protocol) |
| Memory, server: base / per pane with 10 000 lines | <= 15 MB / <= 25 MB (proposed; set from the first measurement) | `ss_mem` |
| Memory, GUI + server combined: one shown pane with 10 000 lines / per additional shown pane / per never-shown pane | <= 180 MB / <= 65 MB / <= 25 MB (proposed: SPEC 9 rows plus the server rows; set at WP-SS0) | `ss_mem`, sum of both footprints |
| Resize (live drag), session mode | reflow + redraw within one frame for 10 000 lines, no blank frame (SPEC 9 row; idle pane). Under a flood: no blank frame | `ss_resize`: scripted resize steps, `Resize` sent -> frame of the new size presented, p95 <= one refresh interval; A/B with monolithic; frame hook for blanks |

Acceptance: every row above PASS in `bench-session`; the monolithic rows of `bench` unchanged.

### FR-SS-5 Security

- **D-SS-24 Socket and directory.** The server directory is created 0700, must be a real
  directory owned by the uid (never a symlink), the socket and lock are 0600
  (`ipc.rs:348` rules). Both ends check the peer's effective uid with `getpeereid` and close on
  a mismatch (`ipc.rs:232`). Every descriptor is close-on-exec: no pane inherits the socket,
  the lock or another pane's PTY (SEC-11, the `SPAWN_LOCK` rule of `terminal.rs:26` moves to
  the server).
- **D-SS-25 No network.** No `AF_INET` / `AF_INET6` socket, ever; a remote client (S4) will
  ride on SSH's own forwarding, never on a listener in Inkterm. `net-guard` covers the two new
  crates (SEC-7).
- **D-SS-26 Trust boundary, stated.** Any process running as the user can connect, read every
  pane and type into it. This is the boundary tmux, Zellij and WezTerm use (unverified, 2.2)
  and equals what such a process can already do to the user's files. `kind = note` clients are
  limited to `Agent.Note`; that is an interface limit, not a security boundary. Accepted by the
  owner (was Q-SS-10); a code-signature check of the peer is not added (it would break unsigned
  development builds and a later SSH attach).
- **D-SS-27 Pane token.** Each pane gets a random 128-bit `INKTERM_PANE_TOKEN` in its
  environment, with `INKTERM_PANE_ID` and `INKTERM_MUX_SOCKET` (no binary path: D-SS-49). An
  `Agent.Note` must carry the pane's token, so terminal output alone (a `cat` of a hostile
  file) cannot plant a note. The token lives in memory only: never in the state file or a log.
- **D-SS-28 Files.** State file 0600 in a 0700 directory, atomic write, safe load (unchanged
  code). It holds layout, names, folders, and per agent pane the agent name and session id. No
  terminal contents, no environment, no command lines, no token, no transcript path. Server log
  `~/Library/Logs/Inkterm/mux.log`, 0600, under the SEC-10 rule (no terminal content, no input,
  no session ids).
- **D-SS-29 Restore runs fixed commands only.** What runs after a reboot is the login shell and,
  for an agent pane, a command built from a built-in template and a validated id (FR-SS-7).
  Nothing from the state file is passed to a shell unvalidated.
- **D-SS-30 `unsafe`.** `inkterm-mux` may contain audited `unsafe` for `getpeereid`, the
  process-cwd lookup and `setsid` only (SEC-13 amended); the helpers move out of
  `inkterm-app` (`ipc.rs`, `macos.rs:505`) into it and the app uses them from there.

Acceptance:

- AC-5.1 Modes: directory 0700, socket 0600, lock 0600, state 0600, log 0600 (T-SS-SEC).
- AC-5.2 A directory that is a symlink, or owned by another uid, is refused; a peer with another
  uid is closed (the uid is injected in the test, the `accept_one_checked` pattern of `ipc.rs`).
- AC-5.3 An `Agent.Note` with a wrong token, an unknown agent or an id that fails validation is
  rejected and logged by outcome only.
- AC-5.4 `lsof` of a pane's shell shows no `mux.sock`, no `mux.lock` and no other pane's PTY.
- AC-5.5 grep of the state file and the log after T-SS-E2E finds no token and no typed text.
- AC-5.6 A pane with `INKTERM_MUX_BIN` and `INKTERM_MUX_SOCKET` pointed at a fake program and a
  fake socket: the installed hook runs only the shim at its absolute path, and the shim sends
  nothing to the fake socket (D-SS-49).

### FR-SS-6 On-disk state and reboot restore

- **D-SS-31 Same format, same version, additive fields.** The format stays today's `Session`,
  `version` 1. New optional keys, all `#[serde(default)]`: `PaneState.key` (stable pane key,
  `u64`), `PaneState.agent { agent, kind, value, cwd }`, `WindowState.hidden` (FR-SS-9),
  top-level `mux { next_key, ended, tombstones }`. An older build ignores them and restores the
  layout as today. No migration step is needed now.
- **D-SS-61 A separate file for the server, so an old build is never a second writer.** A build
  from before this feature knows nothing of `mux.lock` and would write the top-level
  `session.json` while a live server writes it too. The server therefore writes
  `~/Library/Application Support/Inkterm/mux/session.json` (same format, same rules); the
  top-level `session.json` belongs to monolithic runs only. A server with no file of its own
  imports the top-level file once, read-only, as its cold model. A downgrade to an old build
  restores the last monolithic layout (stated, accepted). New builds keep D-SS-33: a monolithic
  run while `mux.lock` is held writes nothing.
- **D-SS-32 Later breaking changes.** A future `version` 2 ships with a `v1 -> v2` reader. A
  file with a **newer** version than the build knows is not used and is renamed to
  `session.json.v<N>.bak` (0600) before anything is written, so a downgrade never destroys it
  (today such a file is ignored and then overwritten).
- **D-SS-33 One writer.** In session mode only the server writes the file; the GUI never does.
  In monolithic mode the GUI writes as today, except that a monolithic run started while a
  server holds `mux.lock` writes nothing.
- **D-SS-34 When it is written.** Debounced 1 s after: a `Model.Put`, a pane's cwd change
  (`Cwd` event, or the process cwd sampled on `CommandFinished`), an agent note change that may
  be persisted (D-SS-44), a pane exit or tombstone; and immediately on `Server.Freeze`, on
  `SIGTERM`, on shutdown and before the server exits. Nothing after a freeze (D-SS-45). Atomic
  write as today (`session.rs:447`). No periodic write.
- **D-SS-35 Cold restore.** A new server loads the file and reports every pane row as `cold`.
  The GUI rebuilds windows, spaces, tabs, splits, names and focus with the existing restore
  path (`fn restore_session`, limits and repair unchanged), then sends `Pane.Spawn` for each
  row with the options resolved from the current configuration, cwd from the row (home when the
  folder is gone, `session_glue.rs` `fn restore_cwd`). Shown tabs are spawned first.

Acceptance:

- AC-6.1 Round trip with the new keys; a fixture v1 file without them loads as a cold model; a
  copy of today's structs parses a new file and keeps every tab (the T-SB-SESSION pattern).
- AC-6.2 A fixture with `version` 99 is renamed to `.v99.bak` and a fresh state is written.
- AC-6.3 `kill -9` of the server at any point of T-SS-E2E leaves a file that loads (never a
  truncated one).
- AC-6.4 Reboot simulation (server killed, then relaunch): 2 windows, 3 workspaces, nested
  splits, renamed tabs and panes, focus and folders are back; shells are new processes.
- AC-6.5 With a server running, a monolithic run (new build) and a writer simulating an old build
  on the top-level `session.json` never change `mux/session.json`; a first server with only a
  top-level file imports it and leaves it byte-identical.

### FR-SS-7 Agent resume

- **D-SS-36 The agent reports its own id.** Inkterm learns an agent's session id from a hook
  the agent runs, as herdr does (2.1): the hook runs the shim of D-SS-49 with `--agent claude`,
  which reads the hook's JSON on stdin, takes `session_id`, `hook_event_name` and the cwd of
  D-SS-50, and sends `Agent.Note` with the pane id and token. It prints nothing, exits 0 in every
  case, gives up after 200 ms, and does nothing outside an Inkterm pane (variables unset).
- **D-SS-49 The hook calls a fixed shim, never a path from the environment.** The hook entry
  names an absolute path installed by Inkterm:
  `~/Library/Application Support/Inkterm/bin/inkterm-note` (0700 directory, 0755 file, owned
  by the uid), a copy of the bundle's `inkterm-mux` note entry point written by the install
  button (D-SS-63) and refreshed by the app when the bundle's build changes. Nothing in a pane's
  environment chooses the program that runs. The shim resolves the socket itself with the
  D-SS-3 rule (`INKTERM_MUX_DIR` honoured as for the server) and checks the directory with
  D-SS-24; `INKTERM_MUX_SOCKET` is only compared with it, and a mismatch means "do nothing".
  Alternatives rejected: an OSC written
  by the hook to the terminal (can interleave with the agent's own drawing, and plain output
  could forge it without the token); **process inspection** (reading the agent's files or
  arguments to guess the id: guessing, and it reads another program's private data).
- Privacy note: only the agent name and its session id are stored, in the 0600 state file.
  The id names a conversation that already lives in the agent's own files; Inkterm never
  reads those files, never stores the transcript path, a prompt or output, and never logs the
  id.
- **D-SS-63 The hook is installed only by a button (owner, was Q-SS-2).** Settings has one
  explicit action, **Enable Claude resume**. One click: back up `~/.claude/settings.json` to a
  timestamped `.bak` beside it (0600), install the D-SS-49 shim, then merge Inkterm's hook
  entries into the file: existing hooks (herdr's included) are never overwritten or reordered,
  a second click changes nothing (idempotent), the write is atomic and keeps the file's mode.
  A matching **Remove Claude resume** removes exactly Inkterm's entries (and the shim), again
  after a backup. Nothing is written to the agent's settings without that click: no automatic
  install, no CLI install command, no prompt at first launch. Settings shows the current state
  (enabled / not enabled / file unreadable). The hook events used: session start (new id, also
  after a clear or resume) and session end. The exact settings schema is unverified: the builder
  checks the current Claude Code hooks documentation.
- **D-SS-37 Note lifetime.** The newest note of a pane wins. In memory a note is cleared on the
  agent's session-end event, when the pane's foreground returns to the shell (`CommandRunning
  false` / process check at write time), and when the pane is ended explicitly. A note is
  written to the file only while the agent is still the pane's foreground program.
- **D-SS-44 A clear is persisted only after later liveness evidence.** At logout or shutdown the
  agent, its hook and the server get `SIGTERM` in any order, so a session-end hook or the
  foreground returning to the shell can be the last thing before the final write. A clear from
  those two sources is therefore written to the file only after later evidence that the user
  goes on in that pane: the next `CommandRunning true` there, or client `Input` to it. Until
  then the file keeps the last note. Explicit ends (`Pane.Kill`, "Quit and End All Sessions")
  clear at once. With D-SS-45 (freeze) this covers both kill orders.
- **D-SS-50 The resume folder is the agent's, not OSC 7.** The note's `cwd` is the hook input's
  `cwd` key (key name unverified), else the shim's own working directory; it must be an
  absolute path to an existing directory. The resume runs in that folder; OSC 7, which any
  output can forge, is never used for an agent row. A pane's plain-shell cwd keeps today's rule.
- **D-SS-38 What runs on restore.** For a cold row with an agent note, when
  `session.resume_agents` allows it and the note's folder still exists: start the login shell in
  that folder as for any pane; at the shell's first prompt (OSC 133 `A`, present with the
  default shell-integration injection, FR-SH-4) the server types the template and Enter.
  Template for Claude Code: `claude --resume '<id>'`; the agent name must be in the built-in
  table. The agent therefore starts through the user's own shell and `PATH`, and the shell is
  there when the agent exits. All agent rows resume at once at launch (D-SS-65).
- **D-SS-51 No prompt, nothing typed; input held while typing.** If no prompt mark arrives
  within 5 s, nothing is typed: the pane stays a plain shell and the GUI shows one notice line
  ("Agent not resumed: the shell showed no prompt."). From spawn until the resume line and Enter
  are written (or the 5 s pass), client `Input` for that pane is held in order (within the
  16 MiB input cap) and released afterwards, so typed keys never interleave with the resume
  line.
- **D-SS-52 Strict id check and quoting.** A session id is accepted only if it matches
  `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$` (lowercase, 36 bytes);
  anything else is rejected when the note arrives and again when the row is restored (a
  hand-edited file). The id is typed inside single quotes; with the charset above no quote,
  space or shell metacharacter can reach the shell.
- **D-SS-65 Resume timing (owner, was Q-SS-3).** After a reboot every agent row resumes at
  launch, shown tabs or not. Staggering is not added in v1.
- Agents: **Claude Code** in v1. Later, one table row and one verified hook each: Codex CLI,
  opencode, Gemini CLI and the others herdr lists (2.1). No generic "run this command on
  restore" field.
- Config: `session.resume_agents = "auto" | "off"`, default `"auto"` (the opt-out key).

Acceptance:

- AC-7.1 With a stub `claude` on `PATH` (records its arguments and cwd): the shim fed a fixture
  hook input, then the reboot simulation -> the stub ran once in that pane with
  `--resume <fixture id>` in the hook's folder (not an OSC 7 folder printed later); a
  plain-shell pane ran nothing.
- AC-7.2 `resume_agents = "off"`: the stub does not run; the pane is a fresh shell.
- AC-7.3 The agent exited and the user typed in the shell afterwards, before the reboot
  simulation: no resume.
- AC-7.4 An id that fails D-SS-52 (upper case, `'; rm`, 37 bytes) in a note or a hand-edited
  state file: rejected, no resume, one warning.
- AC-7.5 The shim outside Inkterm (variables unset) exits 0 in under 50 ms and prints nothing.
- AC-7.6 Enable, enable again, remove on a fixture settings file: a backup each time, one entry,
  then none; foreign hooks byte-identical; nothing written before the action is called.
- AC-7.7 Logout orders (`logout_order`): with `Server.Freeze` sent, (a) `SIGTERM` the stub agent
  (its session-end hook fires, the shell regains the foreground), then the server; (b) the
  server first, then the agent; and without a freeze (c) agent ended, hook clear, server
  `SIGTERM` with no input or command in between. In all three the next start resumes the agent.
- AC-7.8 A shell with shell integration disabled (no OSC 133): nothing is typed, the notice
  appears; keys sent during the 5 s arrive in order after it.

### FR-SS-8 App and server versions after an update

- **D-SS-39 The old server stays (owner, was Q-SS-1).** An update replaces
  the app; the running server keeps its sessions. Each build speaks protocol `N` and `N-1`, so
  a GUI one protocol step newer attaches normally. When the ranges do not overlap, the GUI
  ends nothing: it shows a banner "Sessions are running on an older Inkterm. Restart them to
  finish the update." with **Restart Sessions** (the "End All Sessions" confirmation, then a
  new server and a cold restore with agent resume) and **Later** (the app opens a monolithic
  window meanwhile). This is what tmux and WezTerm do (unverified, 2.2); herdr adds an opt-in
  live handoff, which may follow later as its own package.
- The attach image is a VT stream (D-SS-18), so no engine-internal format crosses versions.
- **D-SS-60 Bundle overwrite is checked first.** Whether replacing the bundle while the server
  runs kills it (in-place overwrite of a signed binary: unverified) is tested in **WP-SS0**, not
  at release: a signed test bundle is overwritten in place (copy over, and `ditto` of a new
  bundle) while its `inkterm-mux` runs, and the server must keep running and answering. If it
  fails, the server runs from a private copy in the server directory, and that is specified
  before WP-SS3.

Acceptance:

- AC-8.1 A recorded `N-1` control transcript (fixture) replays against the current server
  without an error; the current client parses a recorded `N-1` server transcript.
- AC-8.2 A fake server answering `Refuse`: the banner appears, no `Pane.Kill` or
  `Server.Shutdown` is sent until **Restart Sessions** is confirmed.

### FR-SS-9 Windows, Dock and menus (session mode)

| Action | Result |
|---|---|
| Cmd+Q, menu Quit, Dock Quit, AppleScript `quit` | Detach: the GUI exits at once, **no dialog**; every session keeps running (D-SS-40). |
| Logout, restart, shutdown (quit event with a logout / restart / shutdown reason) | Today's D80 dialog stays: with running programs the event is cancelled and the aggregate dialog is shown, because the processes really end there (D-SS-64). With no running program, or after the user agrees: `Server.Freeze` (D-SS-45), then the GUI exits; the system ends the server and the sessions; the next launch is a cold restore with agent resume. |
| Red X of a window, `Close Window` | The window is **hidden**: its sessions keep running, `WindowState.hidden = true`, no dialog (D-SS-41; the menu item equals the red X, owner, was Q-SS-4). |
| Cmd+W and the close paths of a pane, tab or workspace (sidebar buttons included) | Unchanged: the existing dialogs (`close.rs`), then `Pane.Kill`. The foreground programs for the dialog come from `Pane.Procs`. Closing the last pane of a window closes that window for good. |
| `Close Window and End Sessions` (Option alternate of `Close Window`) | The `Scope::Window` dialog, then every pane of the window is ended. |
| **Quit and End All Sessions** (application menu, Option alternate of Quit, Option+Cmd+Q, D-SS-66) | One aggregate dialog (the `Scope::App` texts of today), then `Server.Shutdown { end_sessions: true }`; the server hangs up every pane, writes the state with agent notes cleared and `mux.ended = true`, and exits; the GUI quits (D-SS-42). The next launch restores layout and folders with fresh shells and no agent resume (owner, was Q-SS-5). |
| Launch, or Dock click with no visible window | Attach; every window of the model comes back, hidden ones included (`hidden` cleared), on the frames and tabs they had. |
| Dock click with a visible window | Focus the front window (unchanged). Hidden windows are reachable from the menus. |
| Window menu | Lists visible windows (unchanged) and a "Hidden Windows" group, one item per hidden window (workspace name - title), plus "Show All Windows". |
| Dock menu | The Dock menu of D-APP-REOPEN-1 (`dock.rs`, section 3: "New Window" and the open windows) gains the same "Hidden Windows" group and "Quit and End All Sessions"; its snapshot is refreshed when a window is hidden or shown. If that package does not land, the list lives in the Window menu only. |

- **D-SS-40** Quit is a detach. **D-SS-41** Closing a window hides it. **D-SS-42** Ending is
  always a named action with a dialog. **D-SS-43** Hidden windows are never lost: they are in
  the model, in the menus, and all return on the next launch.
- **D-SS-64 Logout keeps the D80 dialog (owner, was Q-SS-7).** The quit Apple Event's reason
  attribute (logout, restart, shutdown versus a plain quit; attribute name and values:
  unverified, the builder checks them) separates the system's quit from Dock Quit and
  AppleScript `quit`. The system's quit keeps today's D80 handling (`apple_events.rs`
  `quit_reply`) because the processes really end; Cmd+Q, Dock Quit, AppleScript `quit` and the
  red X detach with no dialog.
- **D-SS-66 Shortcut (owner, was Q-SS-9).** "Quit and End All Sessions" is Option+Cmd+Q, shown
  as the Option alternate of Quit. The default chord table binds only `cmd+q` to Quit
  (`crates/inkterm-config/src/keys.rs:471`) and has no `alt+cmd+q` (verified by grep); it is
  added as a new `KeyAction` and passes the clash check.
- `general.confirm_close_running` keeps its meaning for the ending actions.
- Monolithic mode: every row behaves as today.

Acceptance:

- AC-9.1 Cmd+Q with `vim` open: no dialog, the GUI is gone in under 1 s, relaunch shows the same
  `vim` screen, same pid.
- AC-9.2 Red X on one of two windows: its pids stay; it appears under "Hidden Windows"; choosing
  it restores the window with frame, tabs and contents.
- AC-9.3 Close every window with the red X, click the Dock icon: all windows return.
- AC-9.4 "Quit and End All Sessions" with two running programs: one dialog naming both; after
  confirming, no pane pid and no server pid remain; relaunch shows the layout with new shells
  and no agent resume.
- AC-9.5 Cmd+W on a pane running `sleep`: the pane dialog as today; after confirming only that
  pid ends.
- AC-9.6 A quit event with a logout reason and `sleep` running: the D80 dialog appears; after
  agreeing, `Server.Freeze` is sent before the GUI exits. The same event without a reason
  (Dock Quit): no dialog, detach (a quit event synthesized in the test).

### FR-SS-10 Configuration

```toml
[session]
# persistent = true          # false: panes live inside the app, as before (D-SS-6);
#                            # default false until WP-SS11 (D-SS-55)
# resume_agents = "auto"     # "off": after a restart, agent panes start as plain shells
```

Both keys get Settings rows (General) and pass `set_every_key_is_placed`
(`crates/inkterm-config/src/rows.rs`). `persistent` applies to the next launch; a change while
sessions run ends nothing. CLI: `--no-session` (one run, monolithic). The Claude hook is not a
config key: it is the Settings action of D-SS-63 (its state is read from the agent's file).

---

## 5. Tests (suite T-SS)

All tests use their own `INKTERM_MUX_DIR`, `HOME` and `TMPDIR` (RAII temp dirs, D257); none may
reach the installed app, its state, or `$TMPDIR/inkterm-<uid>`. Every server a test starts is
killed by pid in its teardown, never by name.

| Test | Where / stage | Checks |
|---|---|---|
| T-SS-PROTO | `inkterm-mux-proto` unit / `test`, `test-unit` | Frame codec, caps, unknown kinds, version negotiation table (AC-3.1, AC-3.5). |
| T-SS-FUZZ `mux_frames` | `fuzz/` / `fuzz-check` (type-check), milestone fuzz run | Decoder and control JSON never panic or over-allocate. |
| T-SS-MIRROR | `inkterm-term` tests / `test` | Property: corpus and random streams (the `pty_stream` fuzz corpus, T-ESC recordings) fed to a server engine; a mirror fed the same chunks equals it; a fresh mirror fed `replay()` equals it, viewport and scrollback (AC-2.2); replay mode emits no events; mirror mode writes no reply. |
| T-SS-RESIZE | same | Random interleaving of output and `Sized` markers (AC-3.4). |
| T-SS-MODEL | `inkterm-mux` unit / `test` | `Model.Put` revision rule, reconciliation (orphan pane, missing pane, tombstoned key: AC-2.5), facts overlay, note lifetime and deferred clear (D-SS-37, D-SS-44), freeze (D-SS-45), armed deadlines (D-SS-59: none armed when idle) on a fake clock. |
| T-SS-STATE | `inkterm-mux` + `layout/session.rs` tests / `test` | AC-6.1, AC-6.2, AC-6.5; write triggers and debounce on a fake clock; safe-load refusals unchanged. |
| T-SS-SEC | `inkterm-mux` tests / `test` | AC-5.1..AC-5.3, AC-5.6; frames from a `note` client other than `Agent.Note` are refused; D-SS-52 id table. |
| **T-SS-REAL** `mux_real` | `crates/inkterm-mux/tests/` / `test` (real OS path, no GUI) | A real `inkterm-mux` process and a real PTY: helper client process A spawns `/bin/sh`, sets a shell variable, prints a marker, starts `sleep`, then **exits**; the server pid, the shell pid and the `sleep` pid are still alive; client process B attaches, its replay contains the marker, `echo $VAR` returns the value (same shell); `detached_reply` (AC-2.1); AC-3.2, AC-3.3, AC-3.6, AC-3.7; `env_isolation` (AC-1.6); `Pane.Kill` ends the shell; the server exits when empty and removes the socket (AC-1.2, AC-1.3); AC-5.4. |
| T-SS-AGENT | same / `test` | AC-7.1..AC-7.5, AC-7.7 (`logout_order`: stub agent and server killed in both orders), AC-7.8, with the stub agent and the reboot simulation (server killed with `SIGKILL`, restarted, client drives the cold restore). |
| T-SS-INTEG | `inkterm-app` unit / `test` | AC-7.6 on fixture settings files (merge, backup, remove, foreign hooks untouched). |
| **T-SS-E2E** `session_e2e` | `crates/inkterm-app/tests/session_e2e.rs` / `e2e-session` | Real `inkterm` binary hidden (`--bench-hidden --no-flicker`, `e2e-hooks`, hook `INKTERM_SESSION_E2E=script:<name>`), real server, real PTYs: type a marker, quit (detach), relaunch, the hook dump shows the marker and the same child pid (AC-9.1); AC-1.1, AC-1.4, AC-1.7, AC-1.8, AC-2.3..AC-2.5, AC-6.3, AC-6.4, AC-9.2..AC-9.6, AC-8.2 (fake server). |
| T-SS-COMPAT | `inkterm-mux` tests / `test` | AC-8.1 with recorded transcripts kept in `tests/`. |
| T-BENCH `ss_latency`, `ss_cat`, `ss_idle`, `ss_idle_detached`, `ss_cold`, `ss_attach`, `ss_mem`, `ss_resize` | `tests/tools/bench.sh` additions / `bench-session` | The FR-SS-4 table, release, hidden, median of 5, A/B against monolithic where stated (the WP-SS0 harness for `ss_latency`). |
| Regression rule | - | Every existing e2e and bench stage keeps running monolithic and unchanged; `e2e-sidebar` and `e2e-si` gain one session-mode case each. |

### 5.1 Real-app checklist (not testable headless)

1. Update: replace the installed bundle while sessions run; they survive; relaunch attaches or
   shows the FR-SS-8 banner (the mechanism itself is settled in WP-SS0, D-SS-60).
2. Privacy prompts: after quit and relaunch, a command in an old pane that reads `~/Documents`
   does not prompt again, and one in a new pane behaves as before the feature (which process
   the system holds responsible for a detached server: unverified).
3. Logout with a running agent: the D80 dialog; after login and launch, cold restore with agent
   resume (D-SS-44, D-SS-45, D-SS-64).
4. Sleep and wake with the lid closed for an hour: sessions intact.
5. Dock menu and Option alternates in the menus.
6. A real Claude Code session: **Enable Claude resume** in Settings, quit, reboot, launch: the
   conversation is back; **Remove** restores the settings file to its earlier hooks.
7. App Nap and QoS (D-SS-62): with no GUI for 30 min, a pane running `ping -i 1` keeps
   1-second output (no batching over 2 s) and `ps -o pri` / `taskinfo` of the server show the
   default class, not a throttled or background one.

---

## 6. Work packages

Process as in `docs/specs/sidebar.md` 6 (one package per commit, reviewed before the next,
`just ci fast` green after each, `full` before the milestone closes). Each package is testable
on its own. **`session.persistent` defaults to `false` until WP-SS11** (D-SS-55): the server
path is opt-in for testing, and the default flips only after quit and close (WP-SS7) and
recovery (WP-SS8) have landed.

| # | Package | Content | Done when |
|---|---|---|---|
| WP-SS0 | Measure first | A throwaway harness: `echo-loop` behind a relay process over a Unix socket, and a double-parse `cat`. The D-SS-47 key harness run against **monolithic** (baseline) and the relay; the combined-memory and resize baselines (D-SS-48); the in-place bundle overwrite check (D-SS-60). Numbers into `docs/PERF.md`. | The D-SS-21 assumption holds (relative latency, throughput, memory, resize within FR-SS-4), X and the proposed memory rows are confirmed or amended, D-SS-60 has a result; else the spec is amended before any other package. |
| WP-SS1 | Protocol crate | `inkterm-mux-proto`: frames, messages, negotiation. | T-SS-PROTO, fuzz target type-checks. |
| WP-SS2 | Engine support | Mirror mode, replay mode, `replay()` serialiser, in-stream resize; serde for `PtyOptions` / `TerminalConfig` wire forms. | T-SS-MIRROR, T-SS-RESIZE. |
| WP-SS3 | Server core | Directory, lock, peer check, lifetime, allow-listed environment and per-pane env (D-SS-46), spawn, kill, `Fault`, data connections, backpressure, GUI takeover (D-SS-54), log. | T-SS-REAL (without model and agent parts), T-SS-SEC, AC-1.5 guard. |
| WP-SS4 | Server model and state | Document store, facts, events, status tracker, tombstones (D-SS-53), freeze (D-SS-45), stated deadlines (D-SS-59), own state file and import (D-SS-61), writer and cold load. | T-SS-MODEL, T-SS-STATE. |
| WP-SS5a | GUI client: transport | Spawn-on-demand (double fork, D-SS-56), crash-loop cap (D-SS-57), handshake, `Bye { replaced }` handling, `session.persistent` (default `false`), `--no-session`, D-SS-7. | AC-1.7, AC-1.8; all existing stages green monolithic. |
| WP-SS5b | GUI client: pane backend | Remote pane backend behind the unchanged `Terminal` surface: mirror feed, input, focus, clipboard path. | T-SS-E2E attach cases (AC-9.1 shape, opt-in config). |
| WP-SS5c | GUI client: resize | D-SS-19 as reworked: coalesced `Resize`, `Sized` handling, no blank frame. | AC-3.4 through the GUI; `ss_resize` measured (gate in WP-SS11). |
| WP-SS6 | GUI model sync | `Saver` -> `Model.Put`, reconciliation with tombstones, server-driven status, sounds and notifications, lazy mirrors. | AC-2.3..AC-2.5; `e2e-sidebar` session case. |
| WP-SS7 | Quit, close, menus | FR-SS-9 complete: detach, hidden windows, both ending actions, dialogs through `Pane.Procs`, logout handling with D80 and freeze (D-SS-64, D-SS-45), Option+Cmd+Q, Window and Dock menus. | AC-9.1..AC-9.6; render check of the menus and the notice. |
| WP-SS8 | Cold restore and recovery | D-SS-35, server-crash recovery (D-SS-5), `.bak` rule. | AC-1.4, AC-6.2..AC-6.4. |
| WP-SS9a | Agent notes | Shim entry point (D-SS-49), pane token and environment, `Agent.Note` with cwd (D-SS-50), id check (D-SS-52), note lifetime and deferred clear (D-SS-37, D-SS-44). | AC-5.6, AC-7.4, AC-7.5, AC-7.7. |
| WP-SS9b | Agent resume | Resume on restore (D-SS-38, D-SS-51, D-SS-65), `resume_agents`. | AC-7.1..AC-7.3, AC-7.8. |
| WP-SS9c | Claude hook install | Settings actions **Enable / Remove Claude resume** (D-SS-63): backup, shim install, merge, remove; render check of the Settings rows. | T-SS-INTEG (AC-7.6). |
| WP-SS10 | Version handling | `N-1` support, transcripts, banner. | T-SS-COMPAT, AC-8.2. |
| WP-SS11 | Budgets, default and release | Bench rows, ci stages, bundle and signing of `inkterm-mux`, `docs/MAP.md`, security audit pass (`docs/SECURITY-AUDIT.md`), D105 owner run in session mode, real-app checklist with the owner, then **`session.persistent` defaults to `true`**. | `bench-session` PASS; `just ci` green; checklist 5.1 done; the default flip is the last commit of the package. |

---

## 7. ci stages (`docs/specs/ci.md` 2.2, 2.3)

Each new recipe goes into `scripts/ci/run.sh` `FULL_STAGES` (`:24`), `stage_timeout` (`:42`),
`stage_needs_gui` (`:68`) and `stage_kind` (`:121`), and into the `ci.md` 2.2 table and its
D254 `gui` row (the five places of `docs/specs/sidebar.md` section 7).

| Stage | Runs | Needs | Timeout | Estimate |
|---|---|---|---|---|
| `mux-guard` | `cargo tree -p inkterm-mux` has no GUI crate; release `inkterm-mux` links no AppKit / Metal / WebKit (AC-1.5) | - | 900 s | 20 s (unverified) |
| `e2e-session` | T-SS-E2E, real binaries, hidden, `e2e-hooks` | gui | 900 s | 1-2 min (unverified) |
| `bench-session` | T-BENCH `ss_*`, release, hidden, median of 5 | gui | 1800 s | 8-10 min (unverified) |

T-SS-PROTO, T-SS-MIRROR, T-SS-RESIZE, T-SS-MODEL, T-SS-STATE, T-SS-SEC, T-SS-REAL, T-SS-AGENT,
T-SS-INTEG and T-SS-COMPAT run inside the existing `test` stage (real PTYs need no Aqua
session). `net-guard` gains the two crates; the hook string `INKTERM_SESSION_E2E` goes into the
`hook_guard` list; the per-stage `HOME` / `TMPDIR` isolation (ci.md 3) already keeps every
stage away from the live server, and the leak check (ci.md 8.3) additionally fails a stage that
leaves an `inkterm-mux` process of its own behind.

---

## 8. Decisions (rows for `docs/DEVIATIONS.md`)

Status "default" = mainstream default chosen by the spec author; "owner" = S1..S4 or an owner
answer of 2026-11-25 to a former open question ("was Q-SS-n"; the open-questions section is closed); "review" = a fix for a
finding of the independent review of 2026-11-25.

| # | Section | Decision | Status |
|---|---|---|---|
| D-SS-1 | FR-SS-1 | Separate binary `inkterm-mux`, crates `inkterm-mux` and `inkterm-mux-proto`, no GUI dependencies | default (S1) |
| D-SS-2 | FR-SS-1 | Spawned on demand by the GUI (double fork), `setsid`, default QoS, no launchd | default (tmux, WezTerm) |
| D-SS-3 | FR-SS-1 | One server per user and directory, `flock` on `mux.lock` | default |
| D-SS-4 | FR-SS-1 | Survives GUI exit; exits with no pane and no client; clean on `SIGTERM`, which creates no tombstone and clears no note | owner (S1, S2) |
| D-SS-5 | FR-SS-1 | GUI crash loses nothing; server crash -> automatic cold restore with a notice | default |
| D-SS-6 | FR-SS-1 | Monolithic mode kept (`session.persistent`, `--no-session`, `-e`, automation) | default (herdr `--no-session`) |
| D-SS-7 | FR-SS-1 | Development builds use a server only with `INKTERM_MUX_DIR` | default (protects the live instance) |
| D-SS-8 | FR-SS-2 | Authoritative engine in the server, mirror engine in the GUI, one byte stream | default (tmux model, minus the re-render) |
| D-SS-9 | FR-SS-2 | Mirror writes no replies; clipboard only through the GUI | default |
| D-SS-10 | FR-SS-2 | Server stores the model document; the GUI is its single writer by revision; only untombstoned, non-live rows start cold | default (v1 scope); review (MED 5) |
| D-SS-11 | FR-SS-2 | Status, sounds, notifications from server events; frame-tied effects from the mirror | default |
| D-SS-12 | FR-SS-2 | Mirrors are created on first show and kept; duplicated scrollback accepted | owner (was Q-SS-6) |
| D-SS-13 | FR-SS-2 | A pane that exits while detached is held until attach | default |
| D-SS-14 | FR-SS-2 | Hotkey window panes are server panes; its close still ends them | default |
| D-SS-15 | FR-SS-3 | Unix stream sockets: one control connection, one data connection per pane | default |
| D-SS-16 | FR-SS-3 | Frame = 4-byte BE length + type byte + payload; JSON control, raw data; caps 4 MiB / 64 KiB | default |
| D-SS-17 | FR-SS-3 | `Hello` / `Welcome` / `Refuse` with a protocol range; additive changes need no raise; second `gui` per D-SS-54 | default |
| D-SS-18 | FR-SS-3 | Attach image is a VT replay stream; images blank after reattach in v1 | owner (was Q-SS-8) |
| D-SS-19 | FR-SS-3 | The server owns the size; `Sized` marker in the stream; `Resize` applied at once, resync instead of a backlog, one `Resize` per frame | default; reworked (review MED 3) |
| D-SS-20 | FR-SS-3 | Bounded per-subscriber queue, drop and resync; the PTY is never blocked by a client | default (tmux) |
| D-SS-21 | FR-SS-4 | Sockets, not shared memory | default; re-opened only by a failed budget |
| D-SS-22 | FR-SS-4 | Hot-path order: parse, enqueue under the lock, write outside it | default |
| D-SS-23 | FR-SS-4 | No periodic timer in the server; superseded in detail by D-SS-59 | default (zero-idle rule) |
| D-SS-24 | FR-SS-5 | 0700 directory, 0600 socket, `getpeereid` both ends, close-on-exec | owner (task brief), `ipc.rs` pattern |
| D-SS-25 | FR-SS-5 | No network listener, now or for remote attach | owner (SEC-7) |
| D-SS-26 | FR-SS-5 | Same-uid trust boundary, stated; no code-signature check | owner (was Q-SS-10) |
| D-SS-27 | FR-SS-5 | Per-pane random token for agent notes, memory only; no binary path in the pane environment | default; review (MED 4) |
| D-SS-28 | FR-SS-5 | State and log contents and modes | owner (task brief) |
| D-SS-29 | FR-SS-5 | Restore runs only the shell and validated agent templates | default |
| D-SS-30 | FR-SS-5 | Audited `unsafe` allowed in `inkterm-mux` for three calls (SEC-13 amended) | default |
| D-SS-31 | FR-SS-6 | Session format stays version 1 with additive keys (file path per D-SS-61) | default (D275 precedent) |
| D-SS-32 | FR-SS-6 | Newer-version files are kept as `.bak`, never overwritten | default |
| D-SS-33 | FR-SS-6 | The server is the only writer in session mode | default |
| D-SS-34 | FR-SS-6 | Change-driven writes, 1 s debounce, atomic | default (FR-WIN-2) |
| D-SS-35 | FR-SS-6 | Cold restore is driven by the GUI with current configuration | default |
| D-SS-36 | FR-SS-7 | Agent session id from the agent's own hook through the Inkterm shim | owner (was Q-SS-2) |
| D-SS-37 | FR-SS-7 | Note lifetime: newest wins, cleared on end, on return to the shell, on explicit end; persisted per D-SS-44 | default |
| D-SS-38 | FR-SS-7 | Resume = template typed at the first prompt of a normal shell, in the note's folder; Claude Code first; `session.resume_agents` | owner (S3) |
| D-SS-39 | FR-SS-8 | Old server stays; `N` and `N-1`; banner, never an automatic end | owner (was Q-SS-1) |
| D-SS-40 | FR-SS-9 | Cmd+Q, Dock Quit, AppleScript `quit` detach without a dialog; logout per D-SS-64 | owner (S2) |
| D-SS-41 | FR-SS-9 | Red X and `Close Window` hide the window; Option alternate ends its sessions | owner (S2; was Q-SS-4) |
| D-SS-42 | FR-SS-9 | "Quit and End All Sessions" and "Close Window and End Sessions", each with a dialog; notes cleared; next launch fresh shells, no resume | owner (S2; was Q-SS-5) |
| D-SS-43 | FR-SS-9 | Hidden windows listed in the Window and Dock menus; all return on launch | default |
| D-SS-44 | FR-SS-7 | A note clear from session end or return to the shell is persisted only after later liveness in that pane (`CommandRunning true` or client `Input`) | review (HIGH 1) |
| D-SS-45 | FR-SS-1 | `Server.Freeze` on a logout / restart / shutdown quit and on power-off: immediate write, then nothing persisted until a GUI attaches | review (HIGH 1) |
| D-SS-46 | FR-SS-1 | Server environment = allow-list from the login environment; `Pane.Spawn` carries the per-pane env; inherited env cleared; Finder and CLI launches equal | review (HIGH 2) |
| D-SS-47 | FR-SS-4 | Key latency gate = session p99 <= monolithic p99 + 1 ms with one harness measured from WP-SS0; absolute 8 ms stays the D105 owner run | review (MED 3); X proposed |
| D-SS-48 | FR-SS-4 | Combined GUI + server memory row; SPEC 9 resize row measured in both modes (`ss_resize`) | review (MED 3); budgets proposed |
| D-SS-49 | FR-SS-7 | The hook runs a fixed shim installed by Inkterm; never a program path from the environment; socket resolved by the shim | review (MED 4) |
| D-SS-50 | FR-SS-7 | Resume folder from the hook input / shim cwd, never OSC 7 | review (MED 4) |
| D-SS-51 | FR-SS-7 | No prompt mark in 5 s: nothing typed, one notice; client input held while the resume line is typed | review (MED 4) |
| D-SS-52 | FR-SS-7 | Session id: strict lowercase UUID charset, checked on note and on restore, typed single-quoted | review (MED 4) |
| D-SS-53 | FR-SS-2 | Per-key tombstones for killed and exited panes, persisted, pruned by `Model.Put` | review (MED 5) |
| D-SS-54 | FR-SS-3 | The newest `gui` client takes over; the old one gets `Bye { replaced }` (tmux `attach -d`) | review (MED 6) |
| D-SS-55 | 6 | `session.persistent` defaults to `false` until WP-SS11; WP-SS5 and WP-SS9 split into a/b/c | review (MED 7) |
| D-SS-56 | FR-SS-1 | Double fork: the server is never the GUI's child, so never a zombie under a live GUI | review (LOW 8) |
| D-SS-57 | FR-SS-1 | Respawn cap: 3 in 60 s, then a notice and monolithic for that run | review (LOW 8) |
| D-SS-58 | FR-SS-3 | `PaneEvent::Fault { code }` for spawn failures and contained panics | review (LOW 8) |
| D-SS-59 | FR-SS-4 | Timers stated: event-armed one-shot deadlines only; idle = none armed = 0 wake-ups; foreground facts sampled on events | review (LOW 8) |
| D-SS-60 | FR-SS-8 | In-place bundle overwrite under a running server is tested in WP-SS0 | review (LOW 8) |
| D-SS-61 | FR-SS-6 | Server state in `mux/session.json`; top-level file for monolithic only; one-time read-only import | review (LOW 8) |
| D-SS-62 | FR-SS-1 | Server at default QoS, no background class; throttling checked on the real app | review (LOW 8) |
| D-SS-63 | FR-SS-7 | Claude hook only via Settings **Enable / Remove Claude resume**: backup, merge, never overwrite other hooks | owner (was Q-SS-2) |
| D-SS-64 | FR-SS-9 | Logout, restart, shutdown keep the D80 dialog; Cmd+Q and the red X detach without one | owner (was Q-SS-7) |
| D-SS-65 | FR-SS-7 | All agents resume at launch after a reboot | owner (was Q-SS-3) |
| D-SS-66 | FR-SS-9 | "Quit and End All Sessions" = Option+Cmd+Q, Option alternate of Quit | owner (was Q-SS-9) |

---

## 9. Merge map (after approval)

| Target | Change |
|---|---|
| `SPEC.md` 4 (FR-PTY-5, FR-WIN-2), 5 (architecture), 7 (`[session]`), 8 (SEC-7, SEC-10, SEC-11, SEC-13), 9 (new rows), 10 (T-SS), 14 (Q6 unchanged, Q18 m amended) | per the sections above |
| `docs/DEVIATIONS.md` | the rows of section 8 |
| `docs/specs/sidebar.md` 1.2 | "no detach/attach server" non-goal now points here |
| `docs/specs/ci.md` 2.2, 5 | the rows of section 7 |
| `docs/MAP.md`, `docs/TESTING.md`, `docs/PERF.md`, `RELEASE.md` | new crates, test instructions, bench rows, bundle contents |

---

## 10. Unverified statements (collected)

- tmux, Zellij, WezTerm and iTerm2 behaviour in 2.2 (common knowledge, not re-read).
- What herdr runs on restore and whether it staggers resumes (2.1).
- The cost of a Unix socket hop and of the second parse (D-SS-21): WP-SS0 measures both.
- Every budget marked "proposed" in FR-SS-4.
- Which process macOS privacy prompts treat as responsible for a detached server, and whether
  replacing the bundle on disk affects a running signed binary (5.1 items 1 and 2, FR-SS-8).
- The Dock menu mechanism of D-APP-REOPEN-1 (`dock.rs`) is uncommitted work of another package
  (FR-SS-9 depends on it).
- The Claude Code hook settings schema and event names (FR-SS-7); the `--resume <id>` form is
  the owner's statement, and the hook input keys are as read by herdr's installed hook.
- Whether long-lived files under `$TMPDIR` are removed by periodic system cleanup (the reason
  D-SS-3 prefers Application Support).
- Stage durations in section 7.
- That the PTY library keeps the spawning process's environment under `Options.env` (3,
  child environment), and how the server reads launchd's user values of `SSH_AUTH_SOCK` and
  `__CF_USER_TEXT_ENCODING` (D-SS-46).
- The quit Apple Event's reason attribute for logout, restart and shutdown (D-SS-64).
- The `cwd` key of the Claude Code hook input (D-SS-50).
- That App Nap does not apply to a process without AppKit (D-SS-62).
- X = 1 ms of D-SS-47 and the combined memory budgets of D-SS-48 (proposed, set at WP-SS0).
- Lines of the files under edit by another package (`app.rs`, `session_glue.rs`,
  `apple_events.rs`), cited by function name where possible; `apple_events.rs:180`, `:277`
  and `instance.rs:284` were read today and may move.
