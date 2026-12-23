# Persistent sessions (session server) - specification draft

Status: **draft for the owner's review (2026-11-25), amended the same day: review findings
fixed and open questions Q-SS-1..Q-SS-10 resolved into decision rows (D-SS-44..D-SS-66); WP-SS0
results (2026-11-26) recorded as D-SS-67..D-SS-71 and the amendments they cause; WP-SS2 results (2026-11-26) recorded as D-SS-73.**
Separate annex; `SPEC.md` and `docs/DEVIATIONS.md` are not edited until the owner approves it
(merge map in section 9). Decisions **D-SS-1..D-SS-89** (section 8). Suite name **T-SS**,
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
  long-hidden mirrors is added only then (the D-SB-y approach). Amended by D361: a pane that runs a
  command is also subscribed while hidden, one pane per turn of the event loop, because only its mirror knows what
  the program reports (OSC 7501); idle shells stay lazy.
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
| S -> C | `Sized { cols, rows, resync }` | the size the following bytes were produced for; `resync` (bool, default `false`, omitted from the JSON when `false`) marks the leading `Sized` of a resync, so the client needs no lookahead (D-SS-73) |
| S -> C | `Replay` (raw, repeated) then `Live` | the attach image (D-SS-18) |
| S -> C | `Bytes` (raw) | PTY output, in order |
| S -> C | `Exit { status }` | the child ended |
| C -> S | `Input` (raw) | keys, paste, mouse reports; never dropped: while the PTY write queue is full the server stops reading this connection (D-SS-74) |
| C -> S | `Resize { cols, rows, px }` | request a size |
| C -> S | `Focus { focused }` | focus reporting (mode 1004) |
| C -> S | `Resync` (type `0x0B`, empty payload) | the client asks for a resync (`Sized { resync: true }` + `Replay` + `Live`, D-SS-20) when its bookkeeping says the mirror may differ (D-SS-73) |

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
- **D-SS-19 Resize ordering (reworked for the one-frame row, D-SS-48). SUPERSEDED by D-SS-69
  (concurrent reflow, WP-SS0 result); the text below is kept for the record and the `Sized`
  marker, `Replay` + `Live` resync and the 256 KiB threshold stay.** The server alone
  resizes the PTY and its engine, then emits `Sized` in the output stream; the mirror resizes
  only when it reads `Sized`, so both engines reflow at the same stream position. To fit one
  frame: the server's data-connection reader applies a `Resize` at once (PTY `ioctl` and engine
  reflow under the pane lock, never queued behind PTY reads); if the subscriber's queue then
  holds more than 256 KiB, the server drops it and sends `Sized` + `Replay` + `Live` instead (a
  D-SS-20 resync), so `Sized` never waits behind a backlog. The GUI coalesces drag steps to one
  `Resize` per frame, keeps at most one in flight (latest wins), and on `Sized` reflows the
  mirror and draws in the same frame; until then it draws the last snapshot: never a blank
  frame.
- **D-SS-69 Concurrent reflow (replaces the sequential resize of D-SS-19; coordinator, WP-SS0).**
  On a local resize the GUI reflows its mirror immediately (it draws the new size in the same
  frame) and sends `Resize`; the server reflows in parallel (PTY `ioctl` and engine reflow under
  the pane lock, as before); `Sized` in the stream confirms. A mismatch in grid size or in the
  client-side bookkeeping of D-SS-73 gap 1 (which replaces the "sequence number") between the
  mirror and `Sized` triggers the resync (`Sized` + `Replay` + `Live`, D-SS-20).
  The GUI still coalesces drag steps to one `Resize` per frame, at most one in flight, latest
  wins. Reason: reflow of 10 000 lines costs about 5.5 ms and the sequential design pays it twice
  (WP-SS0: relay idle resize p50/p95 9.6/16.6 ms against monolithic 5.6/9.4 ms; flood relay
  p95 14.4 ms, max 30 ms). The gate is relative (D-SS-48 row), the absolute one-frame target is
  dropped as unfair, since monolithic itself is 9.4 ms p95. Prototyped and measured in WP-SS2.
- **D-SS-72 Wire details (WP-SS1, coordinator).**
  1. Type byte: `0x01` Control (JSON, 4 MiB cap); data frames (64 KiB cap): Subscribe `0x02`,
     Sized `0x03`, Replay `0x04`, Live `0x05`, Bytes `0x06`, Exit `0x07`, Input `0x08`, Resize
     `0x09`, Focus `0x0A`, Resync `0x0B` (D-SS-73); any other value is `UnknownType`. Payload: JSON
     for Subscribe, Sized, Exit, Resize, Focus; raw for Replay, Bytes, Input; Live and Resync are
     empty (a non-empty Resync is `BadPayload`). A Replay larger than
     64 KiB is chunked into consecutive Replay frames and Live marks its end.
  2. `FrameError { Oversized { len, cap } (checked from the header before any allocation),
     UnknownType(u8), Truncated, BadPayload }`; a zero-length frame is rejected.
  3. Control JSON is internally tagged by the member `msg` (`{"msg":"Pane.Spawn","id":..}`;
     not `kind`, which `Hello.kind` uses) with the kinds of the table below; a catch-all `Unknown` is answered with `Err { code: "unsupported" }`. `Err`
     codes: `unsupported`, `stale_rev`, `no_such_pane`, `bad_request`. `Fault`
     codes (D-SS-58): `spawn_failed`, `bad_cwd`, `panic`.
  4. `Hello` / `Welcome`: `build` String, `server_pid` u32, `started` u64 (unix s), `caps`
     Vec<String>. `Refuse` / `Bye` reason is a String (`"replaced"` is known). Client kind is
     `gui | note | attach`; `attach` is parsed, negotiation refuses it.
  5. `Pane.Spawn`: `options` / `config` are opaque JSON until the WP-SS2 wire forms; `size
     { cols, rows }`, `env` map, `key` u64, `resume` Option<{ `agent`, `session_id`, `cwd` }>.
     Events: `Title`, `Cwd`, `Bell`, `CommandRunning(bool)`, `CommandFinished { exit }`,
     `Output`, `Exit { status }`, `Fault { code }`. Facts (optional fields): `alive`,
     `exit_status`, `cwd`, `foreground`, `agent_note` (bool).
  6. Exit status = `{ code: Option<i32>, signal: Option<i32> }`.
  7. `negotiate`: the ranges overlap when `max(mins) <= min(maxes)`; the protocol is
     `min(maxes)`; disjoint ranges give `Refuse` only; property-tested.
  8. The `Agent.Note` token is `Redacted<String>`: no `Display`, `Debug` prints `Redacted(..)`
     (never the value), serde-transparent, compared in constant time, never in logs (a test
     greps a debug log). The `Env` debug form prints variable names only, so a token in a pane
     environment never reaches `Debug`.
  9. `Resize.px` is `Option<{ w, h }>`. `PaneEvent`'s `event` is a nested object tagged `type`.
     `PaneFacts` flattens its optional facts. `answer_hello` `Refuse` reasons:
     `no_common_protocol`, `invalid_range`, `attach_unsupported`. `PROTO_MIN = PROTO_MAX = 1`.
     The data frame length counts the type byte plus the payload.
- **D-SS-20 Backpressure.** The server never stops reading a PTY because a client is slow.
  Each data connection has a bounded server-side queue (8 MiB). On overflow the server drops
  that queue and marks the subscriber stale; when the socket is writable again it sends a fresh
  `Sized` + `Replay` + `Live` (a resync), at most 4 per second per pane. Input is never
  dropped and never refused (D-SS-74). Control events are small and never dropped; a control connection that cannot be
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
  two socket hops and two thread wake-ups (measured in WP-SS0, D-SS-67: key p99 +0.09 ms);
  shared memory would save the second parse and the second copy of scrollback but
  needs a cell layout shared across versions, cross-process locking and a second mechanism for
  remote clients. It is reconsidered only if a row below fails. **Result (WP-SS0, D-SS-67,
  release, engine level, 100x30, 10 000 lines, M5, load 3-5):** the socket and the second parse
  hold for latency and throughput (`cat` 100 MB: monolithic 70.2 MB/s, relay with double parse
  64.7 MB/s, min 52.8, max frame gap 10.5 ms).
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
  The gate is **session p99 <= monolithic p99 + 1 ms** (X = 1 ms, **confirmed by WP-SS0,
  D-SS-67**: measured key p99 monolithic 0.60 ms, relay 0.69 ms, +0.09 ms, the server parse
  costs about 0; a frame at 120 Hz is 8.3 ms, so 1 ms is a visible-noise floor, not a budget
  transfer). The absolute 8 ms row stays D105's owner run,
  done once in session mode at WP-SS11.
- **D-SS-48 Combined memory and resize rows.** Session mode adds a GUI + server memory row (sum of
  both `phys_footprint`, D264 protocol) and measures the SPEC 9 resize row ("reflow + redraw
  within one frame for 10 000 lines; no blank frames", `SPEC.md:2326`) in both modes. D-SS-19
  was shaped to meet it; WP-SS0 showed that the sequential design cannot, so the resize row is
  now relative and met by D-SS-69. The memory budgets are amended by D-SS-68 and the resize
  and resync gates by D-SS-69 and D-SS-70.
- **D-SS-68 Memory budgets from measurement (coordinator, WP-SS0; amends D-SS-48).** At 100x30
  with 10 000 lines of scrollback the harness measured: server per pane 30 MB, mirror per pane
  30 MB, server base 1.2 MB (harness only, real binary NOT VERIFIED), GUI monolithic with 1 pane
  128 MB, combined one shown pane about 161 MB. New budgets: server per pane <= 35 MB,
  never-shown pane <= 35 MB, extra shown pane (server + mirror) <= 70 MB; one shown pane
  <= 180 MB and server base <= 15 MB unchanged. The per-pane cost scales with the width:
  WP-SS2 also measures 200x60 and reports it; if 200x60 exceeds 2x these values, stop and
  report.
- **D-SS-70 Resync is a hot path (coordinator, WP-SS0).** Under a flood, `Sized` was queued behind
  more than 256 KiB in up to 20% of the resize steps (up to 1.64 MB), so the D-SS-20 resync is
  frequent, not rare. WP-SS2 measures its cost and gates it: no blank frame, resync p95 <= one
  frame at 60 Hz (16.7 ms). If it fails, stop and report.
- **D-SS-73 WP-SS2 results and decisions (coordinator, WP-SS2; amends D-SS-69, D-SS-70).**
  (a) **Flood gate amended.** Session-mode resize p95 under a flood <= monolithic p95 + 2.0 ms
  AND absolute p95 <= 8.3 ms (half a 60 Hz frame); idle stays <= monolithic p95 + 1.0 ms; zero
  blank frames in both. The reported figure is the MEDIAN of the rounds, not the worst.
  **Status: PROVISIONAL, NOT VERIFIED, re-gated in WP-SS5c / WP-SS11. No pass is claimed.**
  WP-SS2 numbers (engine-level harness `ss_resize`, release, 100x30, 10 000 lines, flood,
  120 steps per round; the machine was NOT quiet, 1-minute load average 3.6-7.9 in every round):
  final run `resize_v5_chunk.txt`, 7 rounds. Idle median p95: mono 9.62 ms, session 10.29 ms
  (+0.67 ms, idle limit +1.0 ms). Flood p95 per round (mono / session / delta, ms; load
  average at the mono and at the session run of the round):
  r1 5.29 / 7.91 / +2.62 (load 3.94, 3.86); r2 11.91 / 14.63 / +2.72 (3.60, 4.40);
  r3 5.78 / 7.47 / +1.70 (6.14, 5.75); r4 10.30 / 13.01 / +2.71 (4.47, 4.40);
  r5 5.61 / 7.57 / +1.96 (5.31, 5.10); r6 5.64 / 9.31 / +3.66 (4.88, 4.83);
  r7 5.31 / 7.13 / +1.81 (7.94, 7.17). Delta of the medians **+2.26 ms (7.91 - 5.64; median of per-round deltas +2.62 ms): the +2.0 ms gate is NOT met
  (miss 0.26 ms)**; median absolute session p95 7.91 ms against 8.3 ms (met on this machine,
  not verified quiet). Earlier runs, for history only: `resize_v3_final.txt` (5 rounds, load
  2.99-4.52) delta of the medians +1.63 ms (median of per-round deltas +1.66 ms) / 6.84 ms absolute, and `resize_v4_lock.txt` (5 rounds, load
  3.45-5.90); the v3 figures were previously quoted as a pass and are superseded, they are not a
  pass. Raw files: `ss2/results/` of the WP-SS2 scratch directory (not in the repository).
  (d) **Hard gates, WP-SS5c and WP-SS11 (coordinator).** Both gates, the flood resize delta of (a)
  and the resync p95 <= 16.7 ms of D-SS-70, become HARD gates in WP-SS5c (after resync
  avoidance) and in WP-SS11, measured on the real GUI path on a quiet machine: the 1-minute load below half the logical cores and no cargo/rustc process or agent of ours running (D-R0-26, refactor-step0.md),
  load and core count recorded per round, any round at or above it DISCARDED (not counted).
  WP-SS11 cannot close, and the `session.persistent` default cannot flip, until both pass there.
  If the resync p95 stays > 16.7 ms on a quiet machine: STOP and report (a design issue, not
  noise). The provisional in-repo bench `just bench-session-prov` (stage `bench-session-prov`,
  `crates/inkterm-term/benches/session_provisional.rs`) shows the trend in every `just ci`
  run; it prints WARN on a miss, never fails, and is not a gate.
  (e) **Other WP-SS2 outcomes (all PROVISIONAL, NOT VERIFIED, re-gated in WP-SS5c / WP-SS11).**
  Resync apply p95 per run of the final run (flood, 120 resyncs per round, ms, load as in (a)):
  13.5 / 24.2 / 13.8 / 21.4 / 12.7 / 16.3 / 13.7; limit 16.7 ms, 3 of 7 rounds above; the
  earlier run `resize_v3_final.txt` 12.8-14.2 ms (load 2.99-4.52), `resize_v4_lock.txt`
  14.0-27.9 ms. Blank frames 0, wrong-size frames 0. Memory 200x60 (10 000 lines): server pane
  57.7 MB, server + mirror 111.0 MB, that is 1.65x / 1.59x of the 35 / 70 MB budgets of D-SS-68
  (under the 2x stop limit, so no stop; budgets are NOT amended here); 100x30: 30.6 / 57.8 MB
  (`ss2/results/mem.txt`, 3 repetitions, spread <= 0.1 MB; machine load 2.43 at the start, 1.95 at
  the end, so NOT quiet by the < 2.0 rule).
  Replay cost (in-process, 10 000 lines, median of 40, p50 / p95 ms): 100x30 serialise 4.1 / 4.5,
  apply 6.8 / 7.5; 200x60 serialise 7.9 / 8.5, apply 12.3 / 13.1.
  (b) **Resync avoidance moves to WP-SS5c.** If only output bytes arrived while the sizes
  differed (no mode, alternate-screen or scroll-region change), the client reflows the mirror
  locally and resyncs only when the post-reflow grid digest differs from the server's; this needs
  a cheap grid digest in `Sized`, designed in WP-SS5c. The flood gate returns to +1.0 ms as a
  STRETCH target there; if (b) misses it, WP-SS5c does not stop (the +2.0 ms / 8.3 ms gate holds).
  (c) **Gaps closed.**
  1. Client-side bookkeeping replaces the "sequence number" of D-SS-69: bytes parsed while the
     sizes differ, reflow steps since the last agreement, and `Resize` frames in flight. Any one
     of them non-zero when `Sized` arrives means resync.
  2. New client -> server data frame `Resync`, type byte `0x0B`, empty payload, same 64 KiB cap
     class as Input, Resize and Focus.
  3. `Sized` gains an explicit field `resync: bool` (serde default `false`, skipped in the JSON
     when `false`, so the old form stays byte-identical). It marks the leading `Sized` of a resync;
     the client needs no lookahead.
  4. WP-SS3 builds the PTY output tap that registers a subscriber at the exact replay position
     (no byte lost or doubled between the `Replay` image and `Live`).
  5. Reading the hidden primary screen (alternate-grid park / swap) relies on
     `alacritty_terminal` internals: the dependency is pinned exactly `=0.26.0` and the guard test
     `replay_alt_screen_guard` (`crates/inkterm-term/src/tests/mirror.rs`) must fail loudly on a
     version bump; a bump re-checks the replay first.
  6. The server never calls `answer_clipboard_load` (D-SS-9); the test
     `a_server_never_answers_an_osc52_read_by_itself` covers it, and a mirror never writes either.

- **D-SS-74 WP-SS3 decisions (coordinator, WP-SS3).**
  1. **A data connection belongs to the GUI that is current when its `Subscribe` arrives** (`Subscribe`
     carries no identity); a takeover (D-SS-54) closes it with the control connection. With no GUI
     connected it is unowned (the later S4 attach).
  2. `Subscribe.cols/rows` are informational: the server sends `Sized` at its own size and the
     client sends `Resize` when it differs (D-SS-69).
  3. A `note` client may send `Agent.Note` only; anything else gets `Err bad_request` and the
     connection is closed. A wrong token, another pane's token or an unknown pane gets `bad_request`
     (logged by outcome only); a right token gets `unsupported` until WP-SS9a. A `gui` client
     sending `Agent.Note` gets `bad_request`. The pane token is generated by the server from
     WP-SS3 on (`env_isolation` names it).
  4. A failed spawn replies `Ok { key }` and then pushes `PaneEvent Fault { code }`; the key is not
     kept as a pane.
  5. **Input is never dropped and `InputFull` is removed** (error code list, tables, proto). When
     the PTY write queue (16 MiB) is full the server stops reading that pane's data connection, so
     the kernel socket buffer fills and the client's writes block (the tmux / ssh behaviour); only
     that connection waits, the rest of the server stays responsive. GUI side (WP-SS5b): the input
     writer is non-blocking with its own queue capped at 16 MiB; a paste that would overflow it is
     refused whole with a visible banner and never sent partly. Test: stalled PTY reader plus 18 MiB
     of input loses 0 bytes (`input_to_a_stalled_pty_loses_no_byte_and_blocks_only_its_own_connection`).
  6. `Pane.Kill` with a missing key answers `Err no_such_pane` after killing the keys that exist; a
     killed pane sends `Exit { signal: 1 }` to its subscribers and closes their connections.
  7. A dead pane is held while any client is connected and does not count as live for D-SS-4.
  8. **Idle grace.** Besides D-SS-4, a server with no client and no live pane exits after 30 s,
     counted from its start or from the last connection closing (one-shot deadline, D-SS-59 list).
     `INKTERM_MUX_IDLE_GRACE_MS` shortens it; it is for tests only and is never set by the app. A
     probe that connects and leaves without a `Hello` / `Subscribe` is not a client and does not
     trigger the immediate exit of D-SS-4, only the grace.
  9. The log is `~/Library/Logs/Inkterm/mux.log`, or `<INKTERM_MUX_DIR>/mux.log` when the directory
     is overridden (tests never write into the real user folders).
  10. The two session variables of D-SS-46 come from `launchctl getenv` (500 ms limit);
      `__CF_USER_TEXT_ENCODING` falls back to `0x<uid hex>:0:0`.
  11. Defensive limits: grid at most 1024 x 1024 (spawn and `Resize`; others are `bad_request` or
      ignored), 512 connections, 512 panes, 1024 environment entries and 1 MiB of environment per spawn.
  12. Deferred requests are answered `Err unsupported` until their package (listed in section 6):
      `Model.Get` / `Model.Put` WP-SS4; `Server.Freeze` WP-SS4 (server) and WP-SS7 (GUI); `Pane.Seen`
      WP-SS6; `Pane.Procs`, `Server.Shutdown` WP-SS7; `Pane.Config` WP-SS5b; the `resume` field of
      `Pane.Spawn` (ignored) WP-SS9b.
  13. `ExitStatus.signal` is `None` for a natural exit: the terminal event carries only a code.
      TODO(owning WP not assigned in this spec; the coordinator picks one, WP-SS7 or WP-SS8 are the
      candidates): reap the child ourselves to learn the exit signal.
  14. **AC-3.3 full scale, NOT VERIFIED (load >= 2.0).** One release run, 144.8 MB `cat`, client
      silent 10.0 s: 5.41 s without a client, 8.75 s with the stalled one, 1 resync path taken, final
      screen equal; load average 5.42 before and 15.81 after, so no pass is claimed. The scaled
      release run (16.4 MB, load 16-17) measured 0.72 / 0.88 s and 0.64 / 0.48 s, also NOT VERIFIED.
      Re-run on a quiet machine in WP-SS11.
  15. **Descriptors.** The server raises its soft `RLIMIT_NOFILE` toward `min(hard, 10240)` at start
      (a pane costs about 5 descriptors, a connection 3) and backs off 50 ms after a failed `accept`
      (logged once per burst), so descriptor exhaustion cannot spin the accept thread.
  16. **Queue bound.** The 8 MiB bound of D-SS-20 counts the bytes queued plus the bytes the writer
      has taken and not yet written out, so a subscriber never holds more than 8 MiB.
  17. **Hang-up.** `Pane.Kill` and `SIGTERM` stop the pane through `Terminal::hangup`: the pane thread
      sends SIGHUP to the child it owns; the server never signals a pid itself (a reaped, reused pid
      cannot be hit). The idle grace uses one timer thread and one moving deadline. A killed pane's
      data connections are closed after `Exit`.
  18. **Hand-offs to WP-SS5b / WP-SS5.** The server's input retry loop cannot notice a dead client
      while the pane queue is full and silent; the GUI must detect it. Dead (exited) panes stay in
      the pane map until `Pane.Kill`, so the GUI must always send `Pane.Kill` for exited panes. The
      mirror must keep consuming and applying the data stream (`Sized`, resync image) after `Exit`:
      a `Resize` after the exit still produces `Sized` or a resync.
  19. **Key reservation.** A spawn reserves its key under the state lock before the slow spawn and
      releases it after the pane is inserted, so two concurrent spawns of one key cannot both pass:
      exactly one succeeds, the others get `Err bad_request` (test
      `concurrent_spawns_of_one_key_let_exactly_one_through`).
  20. **Kill after exit.** `Pane.Kill` of a pane that already exited still closes its data
      connections (test `killing_a_pane_that_already_exited_closes_its_data_connection`).

Budgets (the existing SPEC 9 rows stay the gates, measured **in session mode**; new rows are
proposals to confirm at WP-SS0 / WP-SS11):

| Row | Budget | How |
|---|---|---|
| Key latency p99, session mode, relative | <= monolithic p99 + 1 ms (D-SS-47, X = 1 ms confirmed, D-SS-67) | `ss_latency`: the WP-SS0 harness, both modes, 5 rounds |
| Key latency p99, absolute | <= 8 ms (unchanged gate, D105) | owner run of `just latency-owner` in session mode, WP-SS11 |
| Throughput, `cat` 100 MB to the last line **on screen** | >= 40 MB/s, no frame gap > 100 ms (unchanged gate, D261 load rule) | `ss_cat` |
| Idle, GUI attached, flicker and blink off | GUI: 0 frames, <= 0.3%; server: 0 wake-ups, <= 0.1% (proposed) | `ss_idle`, 30 s |
| Idle, no GUI, 8 idle shells | server 0 wake-ups, 0.00 s CPU in 30 s (proposed) | `ss_idle_detached` |
| Cold start to first frame, server not running | <= 400 ms (unchanged gate) | `ss_cold` |
| Reattach: launch to first frame of an existing pane with 10 000 lines | <= 400 ms (proposed: the same gate) | `ss_attach` |
| First show of a hidden pane with 10 000 lines (replay + parse) | <= 50 ms (proposed) | `ss_attach` |
| Memory, GUI process | the two SPEC 9 rows unchanged | `ss_mem` (D264 protocol) |
| Memory, server: base / per pane with 10 000 lines | <= 15 MB / <= 35 MB (D-SS-68; per pane measured 30 MB at 100x30; base 1.2 MB measured in the harness only, real binary NOT VERIFIED) | `ss_mem` |
| Memory, GUI + server combined: one shown pane with 10 000 lines / per additional shown pane / per never-shown pane | <= 180 MB / <= 70 MB / <= 35 MB (D-SS-68, set from WP-SS0: one shown pane measured about 161 MB; 200x60 to be measured in WP-SS2) | `ss_mem`, sum of both footprints |
| Resize (live drag), session mode | **relative (D-SS-69, replaces the absolute one-frame target of SPEC 9 for session mode):** idle pane: resize p95 <= monolithic p95 + 1 ms on the same harness (monolithic itself measured 9.4 ms p95 idle); **under a flood (D-SS-73): <= monolithic p95 + 2.0 ms AND absolute p95 <= 8.3 ms, median of the rounds; +1.0 ms is a stretch target of WP-SS5c; HARD gate in WP-SS5c / WP-SS11 on the real GUI path, quiet machine (1-minute load below half the logical cores and no cargo/rustc process or agent of ours running (D-R0-26, refactor-step0.md), load and core count recorded per round, rounds at or above it discarded); WP-SS2 final run PROVISIONAL: delta of the medians +2.26 ms (median of per-round deltas +2.62 ms) (gate NOT met), 7.91 ms absolute, load 3.6-7.9, NOT VERIFIED, re-gated in WP-SS5c / WP-SS11**; 0 blank frames in both | `ss_resize`: scripted resize steps, local resize -> frame of the new size presented; A/B with monolithic; frame hook for blanks |
| Resync (D-SS-70), session mode | no blank frame; resync p95 <= 16.7 ms (one frame at 60 Hz); measured under a flood; **HARD gate in WP-SS5c / WP-SS11 (D-SS-73 d)**: real GUI path, quiet machine (1-minute load below half the logical cores and no cargo/rustc process or agent of ours running (D-R0-26, refactor-step0.md), load and core count recorded per round, rounds at or above it discarded); WP-SS2 provisional: 3 of 7 rounds above 16.7 ms (13.5 / 24.2 / 13.8 / 21.4 / 12.7 / 16.3 / 13.7), NOT VERIFIED | `ss_resize` flood case |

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
- **D-SS-30 `unsafe`.** `inkterm-mux` denies `unsafe_code` at the crate root; it is allowed only in
  `src/sys.rs` (guard test `unsafe_code_is_confined_to_sys`), for exactly: `geteuid`,
  `getpeereid`, `getpwuid_r` (+ `sysconf`), `confstr`, `getrlimit` / `setrlimit`, `std::mem::zeroed` (out-parameters of `getpwuid_r` and `sigaction`), `CStr::from_ptr` (the strings of the `getpwuid_r` record), `sigaction` /
  `sigemptyset` and the signal handler's `write` / errno access, and `std::env::set_var` /
  `remove_var` (D-SS-46; sound only because it runs before the first thread of the process, a
  contract of `run_main` that is NOT mechanically verified). `flock`, `setsid`-class calls and
  signalling go through `rustix` or `inkterm-term` (no pid is signalled from outside the pane
  thread, D-SS-74.17). The process-cwd lookup (`macos.rs:505`) stays in `inkterm-app` until the
  package that needs it moves it (SEC-13 amended).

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
- **D-SS-60 Bundle overwrite is checked first. RESOLVED by D-SS-71 (WP-SS0).** Whether replacing
  the bundle while the server runs kills it was tested in **WP-SS0**, not at release: a test
  bundle was overwritten in place (copy over, and `ditto` of a new bundle) while its
  `inkterm-mux` runs. Result and decision: D-SS-71. The fallback "server from a private copy in
  the server directory" stays available.
- **D-SS-71 Bundle replacement method (coordinator, WP-SS0; resolves D-SS-60).** Test with an
  ad-hoc signed stub, a fresh bundle per method: an in-place `cp` of the binary and a `cp -R`
  over the bundle leave the running process alive but every NEW launch of the path is SIGKILLed
  (exit 137); `ditto` of a new bundle and an `mv` swap are safe (valid signature, a new launch
  works, the old process survives); `rm` + `cp` and `cp` to a temporary path + `mv` keep
  launching but break the bundle seal. Decision: the updater and the install recipe use `ditto`
  or an `mv` swap, never `cp` over the binary. "Server from a private copy in the server
  directory" stays as the fallback. The check with a real Developer ID signature and
  notarisation moves to WP-SS11 (checklist 5.1 item 1).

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
| T-SS-PROTO | `inkterm-mux-proto` unit / `test`, `test-unit` | Frame codec, caps, unknown kinds, version negotiation table (AC-3.1, AC-3.5). D-SS-73: `Resync` `0x0B` round trip, a non-empty `Resync` is `BadPayload`, `Sized.resync` default `false`, skipped when `false` (old form byte-identical). D-SS-72: oversize checked before allocation, zero-length and unknown type rejected, `negotiate` property test, 10k-line replay across many Replay frames, `Redacted` token absent from a debug log. |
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
   shows the FR-SS-8 banner. Method per D-SS-71 (`ditto` or `mv` swap, never `cp`); repeat the
   overwrite check with the real Developer ID signed and notarised bundle here (ad-hoc stub
   only in WP-SS0).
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
| WP-SS0 | Measure first | A throwaway harness: `echo-loop` behind a relay process over a Unix socket, and a double-parse `cat`. The D-SS-47 key harness run against **monolithic** (baseline) and the relay; the combined-memory and resize baselines (D-SS-48); the in-place bundle overwrite check (D-SS-60). Numbers into `docs/PERF.md`. | **DONE (2026-11-26).** Results recorded as D-SS-67..D-SS-71: D-SS-21 holds for latency and throughput, X = 1 ms confirmed, memory budgets amended, resize redesigned (D-SS-69), resync gate added (D-SS-70), D-SS-60 resolved (D-SS-71). Numbers into `docs/PERF.md`. |
| WP-SS1 | Protocol crate | `inkterm-mux-proto`: frames, messages, negotiation. | T-SS-PROTO, fuzz target type-checks. |
| WP-SS2 | Engine support | Mirror mode, replay mode, `replay()` serialiser, in-stream resize; serde for `PtyOptions` / `TerminalConfig` wire forms. Prototype of the concurrent reflow (D-SS-69); measurement of 200x60 memory (D-SS-68). | T-SS-MIRROR, T-SS-RESIZE; session-mode resize p95 gate as amended by D-SS-73 (flood <= +2.0 ms and <= 8.3 ms absolute, idle +1.0 ms, 0 blank frames; measured flood delta of the medians +2.26 ms (median of per-round deltas +2.62 ms) = gate NOT met, 7.91 ms absolute, PROVISIONAL, NOT VERIFIED, re-gated in WP-SS5c / WP-SS11, D-SS-73); resync p95 <= 16.7 ms with no blank frame (D-SS-70): measured 3 of 7 rounds above, PROVISIONAL, NOT VERIFIED, re-gated in WP-SS5c / WP-SS11; 200x60 per-pane cost reported, stop and report if above 2x the D-SS-68 values. |
| WP-SS3 | Server core | Directory, lock, peer check, lifetime, allow-listed environment and per-pane env (D-SS-46), spawn, kill, `Fault`, data connections, the PTY output tap that registers a subscriber at the exact replay position (D-SS-73 gap 4), backpressure, GUI takeover (D-SS-54), log; the server never calls `answer_clipboard_load` (D-SS-73 gap 6). Input backpressure and the idle grace (D-SS-74); `InputFull` is gone. | T-SS-REAL (without model and agent parts), T-SS-SEC, AC-1.5 guard. |
| WP-SS4 | Server model and state | Document store, facts, events, status tracker, tombstones (D-SS-53), freeze (D-SS-45), stated deadlines (D-SS-59), own state file and import (D-SS-61), writer and cold load. Also answers `Model.Get`, `Model.Put`, `Server.Freeze` (server side), deferred from WP-SS3 (D-SS-74). | T-SS-MODEL, T-SS-STATE. **DONE (2026-12-11)**: D-SS-75, D-SS-76; `Pane.Seen` (server side) too. T-SS-MODEL and T-SS-STATE are `crates/inkterm-mux/tests/it/model.rs`. Stated deadlines (D-SS-59) are not separate code: the writer sleeps until its debounce deadline and nothing else waits on a clock. |
| WP-SS5a | GUI client: transport | Spawn-on-demand (double fork, D-SS-56), crash-loop cap (D-SS-57), handshake, `Bye { replaced }` handling, `session.persistent` (default `false`), `--no-session`, D-SS-7. | AC-1.7, AC-1.8; all existing stages green monolithic. **DONE (2026-12-11)**: D-SS-77. AC-1.7 and AC-1.8 in `crates/inkterm-mux/tests/it/client.rs` (real server binary) and `crates/inkterm-app/tests/it/session_e2e.rs` (real GUI binary, hidden, `just e2e-session`; the takeover case too). |
| WP-SS5b | GUI client: pane backend | Remote pane backend behind the unchanged `Terminal` surface: mirror feed, input, focus, clipboard path. Also `Pane.Config` (deferred from WP-SS3) and the input writer of D-SS-74 (own 16 MiB queue, a paste that would overflow is refused whole with a banner). The GUI also owns two server hand-offs (D-SS-74.18): it must detect a dead client while the server's input retry loop is blocked on a full silent pane queue, and it must always send `Pane.Kill` for exited panes (they stay in the server's map until killed). The mirror must also keep consuming and applying the data stream (`Sized`, resync image) after `Exit`, because a `Resize` after the exit still produces `Sized` or a resync. | T-SS-E2E attach cases (AC-9.1 shape, opt-in config). **DONE (2026-12-11)**: D-SS-78. Tests `remote::*` (mux, real PTYs and sockets) and `session_e2e::the_first_pane_runs_in_the_server_and_outlives_the_gui`. |
| WP-SS5c | GUI client: resize | D-SS-69 (concurrent reflow, replaces D-SS-19 ordering): coalesced `Resize`, immediate mirror reflow, `Sized` confirmation and resync on mismatch, no blank frame; resync avoidance (D-SS-73 b): local reflow and a grid digest in `Sized`, resync only when the digests differ. | AC-3.4 through the GUI; `ss_resize` measured (gate in WP-SS11); **HARD gates (D-SS-73 d)**, on the real GUI path, quiet machine (1-minute load below half the logical cores and no cargo/rustc process or agent of ours running (D-R0-26, refactor-step0.md), load and core count recorded per round, a round at or above it discarded), after resync avoidance: flood p95 <= mono + 2.0 ms and <= 8.3 ms, and resync p95 <= 16.7 ms; +1.0 ms stays a stretch target; if the resync p95 stays > 16.7 ms on a quiet machine: STOP and report. **DONE (2026-12-11)**: D-SS-79. `just bench-ss-resize`, 6 A/B rounds, 10 cores, load 4.4-6.5: flood resize median p95 mono 850 us, session 1 227 us, delta +377 us (gate +2.0 ms and 8.3 ms: PASS; +1.0 ms stretch: met); session frame p95 29 us while resyncs happen (gate 16.7 ms: PASS); NOT VERIFIED where a round's load was at or above half the cores (owner rule 2026-12-03: measure now, do not wait). The window part of the GUI path stays for WP-SS11. |
| WP-SS6a | GUI model sync | `Saver` -> `Model.Put`, the restore from `Model.Get`, reconciliation with tombstones (D-SS-80). | AC-2.4, AC-2.5. **DONE (2026-12-11)**: D-SS-80. `session_e2e::a_split_made_just_before_a_crash_comes_back_as_a_tab`, `a_pane_killed_just_before_a_crash_is_not_restarted`, `a_shell_that_exits_while_detached_is_not_restarted` (real GUI and server, SIGKILL of the GUI, 3 runs green); `mux_link` and `layout::session` unit tests. |
| WP-SS6b | GUI status from the server | Server-driven status, sounds and notifications (D-SS-11), lazy mirrors (D-SS-12). Also `Pane.Seen` (deferred from WP-SS3). Split from WP-SS6 on 2026-12-11 (D-SS-80). | AC-2.3; `e2e-sidebar` session case. **DONE (2026-12-11)**: D-SS-81. `session_e2e::a_command_in_a_never_shown_tab_sets_its_mark_without_a_mirror` (AC-2.3: mark `Bell`, bell rung, `mirrors=1` of 2 panes), `sidebar_e2e::sidebar_statuses_through_the_session_server` (the `status` scenario with every pane in the server: running, failed, ok marks and 0 frames / applies / outputs over 5 s idle); both fail when the GUI ignores the server's events (checked). `remote::a_prepared_mirror_subscribes_only_when_asked`. |
| WP-SS7a | Quit and the ending actions | Split from WP-SS7 on 2026-12-11 (D-SS-82). `Pane.Procs` and `Server.Shutdown` (deferred from WP-SS3), close dialogs through `Pane.Procs`, Cmd+Q / menu / Dock / AppleScript quit as a detach, "Quit and End All Sessions" (Option+Cmd+Q, Option alternate of Quit), the system's quit with the D80 dialog and `Server.Freeze` (D-SS-64, D-SS-45). | AC-9.1, AC-9.4..AC-9.6. **DONE (2026-12-11)**: `session_e2e::a_quit_with_a_running_program_detaches_without_a_dialog` (AC-9.1, also checks the Quit alternate is installed), `ending_all_sessions_asks_once_and_leaves_no_process` (AC-9.4), `closing_a_busy_pane_asks_and_ends_only_that_pane` (AC-9.5), `a_logout_asks_then_freezes_and_a_dock_quit_detaches` (AC-9.6); mux `model::pane_procs_names_the_foreground_program_of_each_pane`, `model::a_shutdown_ends_every_pane_writes_ended_and_stops`; unit tests of `system_quit`, `quit_asks`, server-pane names. Real logout / restart: NOT VERIFIED (the reason codes are Apple's documented constants; the test synthesizes the event). |
| WP-SS7b | Hidden windows, Window and Dock menus | FR-SS-9 rest: red X and Close Window hide the window (D-SS-41), "Close Window and End Sessions", the "Hidden Windows" group of the Window and Dock menus, "Show All Windows", Dock click with no visible window shows them, launch brings every hidden window back. | AC-9.2, AC-9.3. **DONE (2026-12-11)**: `session_e2e::the_red_x_hides_the_window_and_the_dock_click_shows_it` (AC-9.2, also checks the Close Window alternate is installed), `closing_a_window_and_its_sessions_asks_once_and_ends_its_panes` (AC-9.3); unit tests of the Dock menu entries, its tags and the reopen decision with hidden windows. Render check of the Window and Dock menus: NOT VERIFIED (e2e runs are off screen; the entries are unit-tested). |
| WP-SS8 | Cold restore and recovery | D-SS-35, server-crash recovery (D-SS-5), `.bak` rule. | AC-1.4, AC-6.2..AC-6.4. **DONE (2026-12-11)**: `session_e2e::a_server_crash_restarts_every_pane_in_place_with_a_notice` (AC-1.4: `kill -9`, three panes back in place under their keys in a new server, the folder kept, the notice; AC-6.3: the killed server's file loads, no `.bad`), `a_reboot_brings_back_windows_workspaces_splits_names_and_folders` (AC-6.4, from a server state fixture: 2 windows, 3 workspaces, nested splits, tab and pane names, focus, 7 rows started cold in their folders); mux `model::a_newer_version_file_is_kept_as_bak_and_a_fresh_state_is_written` (AC-6.2); unit test `a_row_folder_is_found_by_key_in_nested_splits`. AC-6.3 "at any point": NOT VERIFIED beyond the atomic write (temp file, `fsync`, `rename`) and the one crash point of the e2e. |
| WP-SS9a | Agent notes | Shim entry point (D-SS-49), pane token and environment, `Agent.Note` with cwd (D-SS-50), id check (D-SS-52), note lifetime and deferred clear (D-SS-37, D-SS-44). | AC-5.6, AC-7.4, AC-7.5, AC-7.7. **DONE (2026-12-11)** for the note side (D-SS-85): mux `agent::a_note_reaches_the_file_and_bad_notes_are_rejected_with_one_warning` (AC-7.4 note part, AC-5.3: upper case, `'; rm`, 37 bytes, unknown agent, bad folder; one log line each, no id, token or folder in the log), `a_cleared_note_stays_in_the_file_until_the_user_goes_on_in_the_pane` (D-SS-37, D-SS-44: session end and OSC 133 `D` keep the file's note through later writes; input or the next `C` clears it; fails when the clear is written at once), `the_shim_outside_inkterm_exits_zero_fast_and_prints_nothing` (AC-7.5, as `inkterm-mux note` and as an `inkterm-note` copy), `the_shim_talks_only_to_the_socket_it_resolves_itself` (AC-5.6), `the_shim_in_a_pane_sets_the_note`; unit tests in `agent.rs`, `model.rs`. AC-7.7 (logout orders, with the resume) and AC-7.4 restore side: WP-SS9b. |
| WP-SS9b | Agent resume | Resume on restore (D-SS-38, D-SS-51, D-SS-65), `resume_agents`. Also the `resume` field of `Pane.Spawn` (ignored by WP-SS3). | AC-7.1..AC-7.3, AC-7.8. **DONE (2026-12-11)** (D-SS-86): mux `agent::a_reboot_resumes_the_agent_in_its_folder_and_nothing_else` (AC-7.1 with a stub `claude` that reports through the real shim and prints a later OSC 7; AC-7.3: the agent ended and the user typed, no resume), `a_hand_edited_bad_id_is_not_resumed` (AC-7.4 restore side, one warning), `no_prompt_mark_means_nothing_typed_a_notice_and_held_keys_in_order` (AC-7.8), `every_logout_order_keeps_the_note_for_the_next_start` (AC-7.7 orders a, b, c); `session_e2e::a_reboot_resumes_the_agent_row_unless_resume_agents_is_off` (AC-7.1 and AC-7.2 through the real GUI, the agent row in a tab not shown at launch, D-SS-65; fails when the GUI sends no resume). |
| WP-SS9c | Claude hook install | Settings actions **Enable / Remove Claude resume** (D-SS-63): backup, shim install, merge, remove; render check of the Settings rows. | T-SS-INTEG (AC-7.6). **DONE (2026-12-11)** (D-SS-87): `claude_hooks::tests::enable_enable_remove_backs_up_each_time_and_restores_the_bytes` (AC-7.6 on a fixture home: a backup per action at 0600, one entry after two enables, the file back to its exact bytes after remove, mode kept, shim 0755 in a 0700 folder, then gone), `enable_adds_one_entry_per_event_and_keeps_the_rest_byte_for_byte`, `a_shared_group_keeps_its_foreign_handler`, `unreadable_shapes_are_refused`, `the_written_command_runs_the_shim_through_sh` (real `sh -c`, a path with a space and a quote); settings self-test `claude_resume_button_switches`; General rendered with `--render-settings` and checked. |
| WP-SS10 | Version handling | `N-1` support, transcripts, banner. | T-SS-COMPAT, AC-8.2. **DONE (2026-12-11)** (D-SS-88): mux `compat::a_recorded_protocol_1_session_replays_against_this_server` (AC-8.1: `fixtures/proto1-gui.jsonl`, frozen client bytes incl. a `Pane.Spawn` without `resume` and an unknown request kind, replays with every request answered; `fixtures/proto1-server.jsonl`, recorded once with `INKTERM_RECORD_FIXTURES=1`, parses in this client), `newer_server_messages_parse_in_this_client`, `an_older_server_is_named_by_pid_and_restart_replaces_it`; `session_e2e::an_older_server_is_kept_on_later_and_replaced_on_restart` (AC-8.2 through the real GUI against a real server playing protocol 0; fails when Restart does not stop it). |
| WP-SS11 | Budgets, default and release | Bench rows, ci stages, bundle and signing of `inkterm-mux`, `docs/MAP.md`, security audit pass (`docs/SECURITY-AUDIT.md`), D105 owner run in session mode, real Developer ID / notarised bundle overwrite check (D-SS-71), real-app checklist with the owner, then **`session.persistent` defaults to `true`**. | `bench-session` PASS **including the two hard gates of D-SS-73 (d) (flood resize delta, resync p95 <= 16.7 ms) on the real GUI path, quiet machine (1-minute load below half the logical cores and no cargo/rustc process or agent of ours running (D-R0-26, refactor-step0.md)), load and core count recorded per round; the package cannot close and `session.persistent` cannot flip until both pass**; `just ci` green; checklist 5.1 done; the default flip is the last commit of the package. **PARTLY DONE (2026-12-11)** (D-SS-89): bundle and `dist` carry the signed `inkterm-mux` (inside-out signing verified on a scratch bundle: `codesign --verify --deep --strict` ok, identifier `dev.inkterm.Inkterm.mux`, flags `adhoc,runtime`); ci stages `mux-guard`, `e2e-session`, `bench-session`; `docs/MAP.md`, `TESTING.md`, `RELEASE.md`; security audit pass with nine low fixes. `bench-session` PASS (flood delta +457 us, resync p95 30 us) but at load 4.3-4.6 of 10 cores with an agent of ours running: **NOT VERIFIED** as the quiet-machine gate. Open, owner: D105 owner latency run in session mode, Developer ID / notarised overwrite check, checklist 5.1, quiet-machine gate run, real-use test with `persistent = true`, then the default flip. |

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
| `bench-session-prov` | PROVISIONAL (D-SS-73), `session_provisional` bench, release, in-process: replay serialise + apply at 100x30 / 200x60, flood-resize step mirror vs monolithic; WARN on a miss, never FAIL, not a gate | - | 900 s | 5 s |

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
| D-SS-19 | FR-SS-3 | The server owns the size; `Sized` marker in the stream; `Resize` applied at once, resync instead of a backlog, one `Resize` per frame | default; reworked (review MED 3); superseded by D-SS-69 |
| D-SS-20 | FR-SS-3 | Bounded per-subscriber queue, drop and resync; the PTY is never blocked by a client | default (tmux) |
| D-SS-21 | FR-SS-4 | Sockets, not shared memory | default; re-opened only by a failed budget; held in WP-SS0 (D-SS-67) |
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
| D-SS-47 | FR-SS-4 | Key latency gate = session p99 <= monolithic p99 + 1 ms with one harness measured from WP-SS0; absolute 8 ms stays the D105 owner run | review (MED 3); X = 1 ms confirmed (D-SS-67) |
| D-SS-48 | FR-SS-4 | Combined GUI + server memory row; SPEC 9 resize row measured in both modes (`ss_resize`) | review (MED 3); budgets amended (D-SS-68), resize row relative (D-SS-69) |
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
| D-SS-60 | FR-SS-8 | In-place bundle overwrite under a running server is tested in WP-SS0; resolved by D-SS-71 | review (LOW 8) |
| D-SS-61 | FR-SS-6 | Server state in `mux/session.json`; top-level file for monolithic only; one-time read-only import | review (LOW 8) |
| D-SS-62 | FR-SS-1 | Server at default QoS, no background class; throttling checked on the real app | review (LOW 8) |
| D-SS-63 | FR-SS-7 | Claude hook only via Settings **Enable / Remove Claude resume**: backup, merge, never overwrite other hooks | owner (was Q-SS-2) |
| D-SS-64 | FR-SS-9 | Logout, restart, shutdown keep the D80 dialog; Cmd+Q and the red X detach without one | owner (was Q-SS-7) |
| D-SS-65 | FR-SS-7 | All agents resume at launch after a reboot | owner (was Q-SS-3) |
| D-SS-66 | FR-SS-9 | "Quit and End All Sessions" = Option+Cmd+Q, Option alternate of Quit | owner (was Q-SS-9) |
| D-SS-67 | FR-SS-4 | (D-SS-47 X) X stays 1 ms: key p99 monolithic 0.60 ms, relay 0.69 ms (+0.09 ms), server parse about 0; `cat` 100 MB mono 70.2 MB/s, relay 64.7 MB/s (min 52.8), max frame gap 10.5 ms; D-SS-21 holds | coordinator, WP-SS0 |
| D-SS-68 | FR-SS-4 | (D-SS-48 memory) At 100x30 / 10 000 lines: server pane 30 MB, mirror 30 MB, server base 1.2 MB (harness only), GUI mono 128 MB, combined about 161 MB. Budgets: server pane <= 35 MB, never-shown <= 35 MB, extra shown pane <= 70 MB; 180 MB and base 15 MB unchanged; 200x60 measured in WP-SS2 (stop if above 2x) | coordinator, WP-SS0 |
| D-SS-69 | FR-SS-3, FR-SS-4 | Concurrent reflow replaces the sequential resize of D-SS-19: GUI reflows its mirror at once and sends `Resize`, server reflows in parallel, `Sized` confirms, mismatch -> resync; gate relative: resize p95 <= monolithic p95 + 1 ms, 0 blank frames; prototype in WP-SS2 | coordinator, WP-SS0 |
| D-SS-70 | FR-SS-4 | Resync is a hot path (`Sized` behind > 256 KiB in up to 20% of flood steps, up to 1.64 MB): WP-SS2 gates it, no blank frame, p95 <= 16.7 ms, else stop and report | coordinator, WP-SS0 |
| D-SS-71 | FR-SS-8 | (resolves D-SS-60) Bundle replacement by `ditto` or `mv` swap, never `cp` over the binary (in-place `cp` and `cp -R` make every new launch SIGKILL, exit 137); private-copy fallback stays; real Developer ID / notarised check in WP-SS11 | coordinator, WP-SS0 |
| D-SS-72 | FR-SS-3 | Wire details: type bytes 0x01..0x0B and caps, `FrameError`, Control tagging (`msg`) and `Err` / `Fault` codes, `Hello` / `Welcome` fields, spawn and fact fields, exit status, `negotiate` rule, `Redacted` token, `Refuse` reasons, `PROTO_MIN = PROTO_MAX = 1`, frame length rule | coordinator, WP-SS1 |
| D-SS-73 | FR-SS-3, FR-SS-4 | WP-SS2 results: flood resize gate <= mono p95 + 2.0 ms and absolute p95 <= 8.3 ms (median of the rounds; final provisional run delta of the medians +2.26 ms (median of per-round deltas +2.62 ms) / 7.91 ms: delta gate NOT met, NOT VERIFIED, re-gated as HARD gates in WP-SS5c / WP-SS11 on a quiet machine, 1-minute load below half the logical cores and no cargo/rustc process or agent of ours running (D-R0-26, refactor-step0.md)), idle stays +1.0 ms; resync p95 <= 16.7 ms likewise a hard gate there (3 of 7 provisional rounds above); resync avoidance and a +1.0 ms stretch go to WP-SS5c; client bookkeeping replaces the sequence number; `Resync` frame `0x0B`; `Sized.resync`; WP-SS3 PTY output tap; exact `alacritty_terminal =0.26.0` pin with guard test; the server never answers an OSC 52 load | coordinator, WP-SS2 |
| D-SS-74 | FR-SS-3, FR-SS-1 | WP-SS3 decisions: data connection ownership, note client limit, spawn fault shape, input never dropped (`InputFull` removed, server stops reading), 30 s idle grace with a test-only override, log path, defensive limits, deferred requests per WP, exit signal TODO | coordinator, WP-SS3 |
| D-SS-75 | FR-SS-2, FR-SS-6 | WP-SS4: the server keeps the document as opaque JSON (`serde_json::Value`). It reads only `version`, the pane rows (`windows[].tabs[].layout`, nodes tagged `type: pane`, split trees walked to depth 64) and their `key`/`cwd`, and it writes the top-level `mux { next_key, tombstones }` (`ended` is dropped: no reader needs it). It never depends on the app's `Session` structs, so `inkterm-mux` builds without the GUI crates (AC-1.5) and keeps every field a newer app adds. A `Model.Put` must be a version-1 object with a `windows` array, else `bad_request`; a client's own `mux` member is discarded. On load, the next key is the larger of `mux.next_key` and (highest row key + 1), and tombstones of keys no row references are dropped. A file over 4 MiB is a read error and starts empty. An unreadable file is renamed to `session.json.bad`. A spawn under a tombstoned key removes the tombstone. | Owner lean-mode rule (2026-12-11: amend as I go); no second schema to keep in sync. | Coordinator (2026-12-11) |
| D-SS-76 | FR-SS-2, FR-SS-3 | WP-SS4: the server's status of each pane is an `inkterm_workspace::PaneStatus` driven by its own events, all applied as unseen (the server cannot know what is shown). The wire and file form is `StatusSnapshot` (`running_for_ms`, `result` 0 = ok else the failed code, `result_unseen`, `bell_unseen`, `output_unseen`; empty fields omitted). The running start travels as an age because the two processes have different clock origins. It is carried in the additive `Facts.status` (opaque JSON in the protocol crate, which stays serde-only); the `inkterm-workspace` dependency of the server is serde-only. `CommandFinished` gains `ran` (default `true` for an older peer) so the GUI tracker keeps D197. `Output` is edge-triggered by the output tap and re-armed by `Pane.Seen`. On `CommandFinished` the process folder is sampled (`proc_pidinfo`, copied into `sys`), but only when the shell reports none through OSC 7. | Lets a reattaching GUI rebuild every sidebar mark without a mirror (AC-2.3). | Coordinator (2026-12-11) |
| D-SS-77 | FR-SS-1 | WP-SS5a: the GUI's transport is `inkterm_mux::client` (the app depends on `inkterm-mux`, which stays free of GUI crates). The double fork: the GUI runs `inkterm-mux --detach` (empty environment plus `INKTERM_MUX_DIR`, stdio `/dev/null`, cwd `/`) and waits for it; that process forks once, the child calls `setsid` and serves, and the parent exits as soon as the child writes one byte on a pipe after `start` (serving, or another server serves) or the pipe closes (start failed, exit 3). So the GUI's wait reaps the middle process, its socket is up when the wait returns, and no retry timer exists: a start whose server never comes up counts against the cap and the next attempt starts again. The connect runs on thread `mux-connect` right after the event loop exists (before any window or GPU). The peer uid of the socket must be the GUI's. A refused handshake or any other connect error gives in-app panes for the run and one log line (the version banner is WP-SS9); only the cap shows the D-SS-57 notice. `Bye { replaced }` quits the GUI without ending anything; a lost connection reconnects within the cap (the cold restore is WP-SS8). `session.persistent` has a General Settings row with the hint that it applies at the next launch. Test hooks (cargo feature `e2e-hooks` only, `hook_guard`): `INKTERM_SESSION_E2E` lets a hidden automation run use the server, `INKTERM_MUX_EXE` names the server binary. | Deterministic readiness without polling; one code path for the GUI and the tests. | Coordinator (2026-12-11) |
| D-SS-78 | FR-SS-1 | WP-SS5b: a remote pane is `Terminal::remote(size, config, sink, wakeup)`, a mirror whose `RemoteSink` takes input (whole or not at all), focus, resize and configuration; `Terminal::mirror_feed()` gives the data thread a `MirrorFeed` (`feed`, `begin_replay`, `end_replay`, `sized`, `exited`). `inkterm_mux::remote::Remote` makes panes over the live control connection: `spawn` sends `Pane.Spawn` (options with their env inside, empty env map) and attaches; each pane has one data connection with a reader thread (first `Sized` or a `resync` one begins a replay, a later one is checked by `sized` and a `Resync` verdict sends `Resync`; `Replay`/`Bytes` feed, `Live` ends the replay, `Exit` posts `ChildExit`; it keeps reading after `Exit`; a connection that ends without `Exit` also shows the pane as ended) and a writer thread with the 16 MiB input queue of D-SS-74 (a write that would overflow fails with `QueueFull`, which the existing paste banner reports). A remote resize reflows the mirror at once and sends `Resize` with the pixel size (D-SS-69). `Pane.Config` is served (`no_such_pane`, `bad_request` for a malformed configuration). App: every spawn site goes through `mux_link::spawn_terminal`, which uses the server when this run has one and otherwise (or when the remote spawn fails, logged) an in-app PTY; the first window waits up to 5 s for the launch's connect (`Link::settle`). Closing a pane or a window sends `Pane.Kill` (so exited panes leave the server's map, D-SS-74.18); quitting only drops the data connections (detach). A lost control connection ends every data connection. Mirrors have no child pid, foreground job or PTY descriptor. The server's accept loop polls `stopping` every 500 ms, because a server whose socket file was removed could not be woken by a connect and never stopped on `SIGTERM` (test `a_server_without_its_socket_file_still_stops`). |
| D-SS-79 | FR-SS-3, FR-SS-4 | WP-SS5c, resync avoidance (D-SS-73 b): an answering `Sized` carries `digest` (u64, JSON integer, skipped when absent), the server's grid digest at that stream position, computed under the engine lock by the output tap only when a client is subscribed. The digest (`Engine::grid_digest`, non-cryptographic) covers dimensions, scrollback length, both cursors with their pending wrap, the scroll region, the mode bits, and every cell (character, flags, colours) of the screen and the newest 1 000 scrollback rows; a tab cell counts as the space a replay writes and a wrap flag only on the last column (the core leaves stale ones mid-row on a widened alternate screen). On the alternate screen it is `None` (the hidden primary is not reachable without swapping) and the plain D-SS-69 verdict applies. Client: at the same size a digest decides alone (equal: `Confirmed`, the steps and divergence are forgotten; different: `Resync`), otherwise D-SS-69 as before. A live drag is coalesced: a `Resize` merges into the last queued item when that is a `Resize` not yet sent (`RemoteSink::resize` returns `false`, no `resize_sent`), so order with input and focus is kept. `RemotePane::resyncs()` counts resync images. Tests: `a_coalesced_drag_is_confirmed_by_the_digest_without_a_resync`, the digest variant of T-SS-RESIZE (`random_resizes_with_digests_end_with_the_mirror_equal_to_the_server`), `a_drag_ends_at_the_last_size_without_a_resync` (real server; fails with 1 resync when the digest is ignored). Not covered: custom tab stops (a shrink-then-grow keeps default ones on both sides alike in practice), scrollback older than 1 000 rows. Found, pre-existing, not fixed here: `PROPTEST_RNG_SEED=1` makes T-SS-RESIZE fail at its fresh-replay comparison (a replay serialiser gap, also on 42395ec), for WP-SS11. |
| D-SS-80 | FR-SS-2 | WP-SS6a, the GUI side of D-SS-10. In session mode the GUI's `Saver` keeps its change detection and debounce but sends the document with `Model.Put` (a stale revision is read again with `Model.Get` and put once more) and never writes a file (D-SS-33); `PaneState.key` (optional `u64`, skipped when absent, D-SS-31) carries each pane's server key. At attach the GUI reads `Model.Get` once: the document is the session it restores (a model with no windows restores nothing), and the facts sort every key into held (the server still has the pane, running or ended, D-SS-74.18), tombstoned, or unknown. A restored row then attaches (held: the replay shows the pane, and an ended one reports its end, so the on-exit rule applies), ends at once without a child (tombstoned: a `Pane.Kill` tombstone, hung up with no code, counts as exit 0 so the default rule closes it as the user did; any other tombstone keeps its code), or starts cold under its old key (unknown; a key the server refuses as taken starts under a new one). Held running panes no row took are opened as tabs of the front window after the restore (never ended silently). The start-up pane of a restored window starts nothing (an inert terminal), so a restore spawns no pane it kills at once. WP-SS6 is split: 6a is this; status from the server for every pane, lazy mirrors and `Pane.Seen` are WP-SS6b. |
| D-SS-81 | FR-SS-2, FR-SS-3 | WP-SS6b, the GUI side of D-SS-11 and D-SS-12. For a server pane the sidebar status (bell, running, finished, exit), the bell sound and Dock badge, the tab's bell mark and the command notification come from the server's `PaneEvent`s only; its mirror's events keep the drawn effects (result and prompt marks, title of a shown pane, exit lifecycle). `Output` from the server counts only for a pane without a mirror (a shown pane's output is judged per frame as before). `CommandFinished` gains `duration_ms` (additive, omitted by an older server) for the notification threshold. AC-2.3's "sound" is the bell: the app has no completion sound. Restored and orphan rows are prepared, not subscribed: the data connection opens when a frame first lays the pane out (any window, occluded or not), then the pane asks for its size; a server `Exit` for a pane without a mirror subscribes it so the on-exit rule runs. The server's `StatusSnapshot` of each held pane is imported into the sidebar once after the restore. `Pane.Seen` is sent when a pane the server reported something unseen for shows no unseen flag in the GUI's sidebar (checked after every sidebar command). Test runs give the server's shells their folders through the profile's `env` (the server's environment is defined, D-SS-46). |
| D-SS-82 | FR-SS-9 | WP-SS7 is split into 7a (quit and the ending actions) and 7b (hidden windows and the menus). `Pane.Procs { keys }` answers `Ok { procs: [{ key, foreground }] }` for the keys it knows (`foreground` is the process name, `null` for an idle shell or an ended pane), sampled at the request. `Server.Shutdown { end_sessions }` replies `Ok`, then writes the state (`mux.ended = end_sessions`, omitted when false; a loaded file's `ended` is for WP-SS9, the new server's own writes start without it), hangs up every pane without tombstones, says `Bye` and exits (`StopReason::Requested`). The GUI marks itself as leaving before `Server.Shutdown` and `Server.Freeze`, so the connection that closes next starts no new server. Quit kinds: Plain (Cmd+Q, menu, Dock, AppleScript) asks nothing in session mode; EndSessions and System ask with the `Scope::App` dialog over every pane (session-server panes through one `Pane.Procs`), flush the session to the server, then send `Server.Shutdown { end_sessions: true }` or `Server.Freeze`. The quit event's reason is its `keyAEQuitReason` (`'why?'`) attribute, enumeration then type code; `logo`, `rlgo`, `rrst`, `rsdn`, `rest`, `shut` are the system's. `muda` has no alternate items: the "Quit and End All Sessions" item is made the Option alternate of Quit through `NSMenuItem.setAlternate` after the bar is installed. In monolithic mode "Quit and End All Sessions" behaves as Quit. e2e runs answer close dialogs with `INKTERM_E2E_CONFIRM` and synthesize quit events on the main queue. |
| D-SS-83 | FR-SS-9 | In session mode the red X and Close Window hide the window (`set_visible(false)`), with no dialog; the hotkey window and monolithic mode keep the old close. A hidden window keeps its `Win`, its mirrors and its server panes; the session file saves it with `hidden: true` (omitted when false), and a launch ignores the flag, so every window comes back shown (D-SS-43). "Close Window and End Sessions" (`close_window_end_sessions`, Option+Shift+Cmd+W) is the Option alternate of Close Window (`NSMenuItem.setAlternate`), asks with the `Scope::Window` dialog and closes the window as before session mode, ending its server panes (`Pane.Kill`). The Window menu has a "Hidden Windows" submenu, disabled when empty, with one item per hidden window, "workspace name - title" (the title alone without a workspace name), then a separator and "Show All Windows". The Dock menu lists the shown windows, then a "Hidden Windows" title (disabled), the hidden windows indented, "Show All Windows", a separator, "New Window" and, in session mode, "Quit and End All Sessions" (tags -1 and -2; a window tag is its non-zero id). A Dock click with no shown window and at least one hidden window shows every hidden window (`ReopenAction::ShowHidden`); a shown window, minimised or not, wins over hidden ones. Picking a hidden window shows it on its frame and brings it forward. A hidden window is never the menu target while a shown window exists. |
| D-SS-84 | FR-SS-1, FR-SS-6 | Server-crash recovery (D-SS-5). A data connection that ends without the pane's `Exit` frame marks its `RemotePane` as `lost`; the mirror still reports an end, and the GUI applies no on-exit rule to a lost pane (no close, no hold message). The lost control connection makes the link reconnect within the cap (D-SS-57) and, once that attempt ends, return `Outcome::Recover`: every window starts each of its server panes that had not really ended (no `hold`) again in place: the same `PaneId`, size, name and profile, `Plan::Cold(key)` so the new server keeps the key (a taken key starts under a new one), the folder from the mirror (OSC 7), else from the new server's document row for that key (`Session::row_cwd`), else home. The new server's document is taken and not restored as new windows. Each window then shows the banner "The session server stopped; sessions were restarted."; when the cap is reached the panes start in the app and the banner is the D-SS-57 text. A pane that fails to start shows "[session server stopped]". |
| D-SS-85 | FR-SS-7 | Agent notes (WP-SS9a). The shim is the `inkterm-mux` binary itself, entered when argv[0] is named `inkterm-note` (the installed copy, D-SS-49) or the first argument is `note`; it runs in a thread under the 200 ms deadline (stdin included) and the process exits 0 when the deadline passes. It never starts a server. It sends `Agent.Note` with the hook's `hook_event_name` as `event`. The server: unknown agent, a token mismatch or an ended pane are rejected; `SessionEnd` clears (in memory, D-SS-44) without checking the id; any other event needs an id that passes D-SS-52 and a folder that passes D-SS-50, then sets the note (newest wins) and arms a write. Rejections are logged as `agent note rejected: token|agent|id|cwd`, nothing else. The file keeps the note as the pane row's `agent` member `{ "name", "session_id", "cwd" }`, overlaid by key from live panes (a live pane without a note removes it; a row with no live pane keeps the document's). A file loaded with `mux.ended` drops every row's `agent` (D-SS-42). The in-memory clear sources are `SessionEnd` and `CommandRunning false`; the liveness evidence is `CommandRunning true` and client `Input`. The "process check at write time" of D-SS-37 is not added: without OSC 133 the session end hook is the clear source, and a write-time check would clear the note of a resumed pane before its resume line runs. |
| D-SS-86 | FR-SS-7 | Agent resume (WP-SS9b). The GUI reads every row's `agent` member from `Model.Get` at attach (unless `session.resume_agents = "off"`) and sends it as the `resume` of that row's cold `Pane.Spawn`, once; a server-crash recovery (D-SS-84) resumes the same way from the new server's file. The server checks the resume (agent in the table, folder D-SS-50, id D-SS-52; a failure logs `agent resume rejected: agent|cwd|id` and the pane is a plain shell), starts the shell in the note's folder, sets the pane's note at once (live) and waits for the first OSC 133 `A` the server's engine reports (so `shell_integration.prompt_marks = false` means no resume and the notice); it types `claude --resume '<id>'` and CR, then the held input. After `RESUME_WAIT` (5 s) without a prompt it types nothing, releases the held input in order, treats the note as left (D-SS-44) and sends `PaneEvent` `Notice { code: "resume_no_prompt" }`; the GUI shows "Agent not resumed: the shell showed no prompt." in that pane's window. Held input beyond 16 MiB is dropped. `PaneEventKind` gains `Notice` and an `Other` catch-all for kinds of a newer peer. `session.resume_agents` has a Settings row (General). |
| D-SS-87 | FR-SS-7 | Claude resume install (WP-SS9c). Settings, General: a `session.resume_agents` row and a **Claude resume** button whose title is the action ("Enable Claude resume" / "Remove Claude resume"; "Claude settings unreadable", disabled, when `~/.claude/settings.json` is not a JSON object with object/array `hooks`). The state is read when the window is built, each time it is shown and after a press. Enable: a copy of the file to `settings.json.<unix time>.bak` (0600), the bundle's `inkterm-mux` copied (write beside, rename) to `~/Library/Application Support/Inkterm/bin/inkterm-note` (folder 0700, file 0755), then one matcher group without `matcher` (every occurrence) per event `SessionStart` and `SessionEnd` with one `{"type": "command", "command": "'<shim>' --agent claude"}` (single-quoted for `sh -c`, which Claude Code runs). Ours = a command containing `/Inkterm/bin/inkterm-note`. The file is edited as text with byte spans (no reserialisation), so foreign keys, hooks, order and formatting stay byte-identical; atomic write, mode kept, a symlinked file edited at its target. Remove: backup, exactly our handlers removed (a group, event or `hooks` member that held only ours goes too), the shim deleted. A failure shows an alert and changes nothing but the backup. At launch an installed shim that differs from the bundle's `inkterm-mux` is replaced (D-SS-49). Facts from the Claude Code hooks reference: hook stdout of `SessionStart` goes into Claude's context (the shim prints nothing); `SessionEnd` hooks share a 1.5 s budget (the shim's own deadline is 200 ms). |
| D-SS-88 | FR-SS-8 | Older server after an update (WP-SS10). Protocol 1 is the first released protocol, so `N-1` does not exist yet: the recorded protocol-1 transcripts are the `N-1` fixtures of the next protocol step and must keep replaying when `PROTO_MAX` becomes 2 (then `PROTO_MIN` = 1). A `Refuse { no_common_protocol }` whose `proto_max` is below this build's `PROTO_MIN` is `ConnectError::OldServer { pid, proto_max }`; the pid is the socket peer's (`LOCAL_PEERPID`, read before `Hello`: macOS fails socket options once the refusing server closed, which also turned every `Refuse` into an `EINVAL` I/O error before). A server newer than the GUI stays a plain refusal (in-app panes). The GUI asks before its first window: an alert "Sessions are running on an older Inkterm." with **Restart Sessions** / **Later**, then for Restart the confirmation "End all sessions?" (**End Sessions** / Cancel); nothing is sent to the older server before both. Restart sends `SIGTERM` to the peer pid (what a logout does: panes hung up, state kept), waits up to 5 s for it to end, then connects again, which starts a server of this build; the windows open from its cold restore with agent resume (D-SS-86). Later, a cancelled confirmation or a server that does not end: in-app panes for this run and the banner text of D-SS-39 in the window. An older server found only after the windows opened (the connect outlived the settle wait): the banner, no alert; the next launch asks. Debug builds only: `INKTERM_MUX_TEST_PROTO=<n>` makes a server speak only protocol `n` (the tests' older server). `inkterm-mux` starts a server only with no argument (foreground) or `--detach`; `--version` prints the build, any other argument prints the usage and exits 2 (a hand-run `--version` used to start a server in the user's directory; `compat::only_the_server_arguments_start_a_server`). |
| D-SS-89 | FR-SS-5, NFR | WP-SS11 security pass and release plumbing. Fixes from the audit (`docs/SECURITY-AUDIT.md`, "Session server"): Restart Sessions signals the stored pid only while `proc_name` says `inkterm-mux` (any other name: the old server is gone; this amends D-SS-30, which allowed no signal outside the pane thread); `INKTERM_PANE_ID`, `INKTERM_PANE_TOKEN`, `INKTERM_MUX_SOCKET` are dropped from `options.env` as from `env`; the resume line and held input are written by a thread of the pane, never the event thread, in writes of at most 64 KiB, and input keeps queueing behind them in order (a full hold while draining makes the connection wait, D-SS-74; before the prompt the D-SS-51 cap still drops); a `settings.json` with a repeated member name is unreadable (unedited); hook-install temporaries are `create_new` + `O_NOFOLLOW` after removing a stale one; `Model.Put` is refused when its pretty form passes `MAX_FILE_BYTES` - 512 KiB, an oversized state file is set aside as `.bad`, and a file form over the cap is never written; Enable validates the text before installing the shim. Bundle: `just bundle` / `just dist` build `inkterm-mux` with the app, copy it to `Contents/MacOS/inkterm-mux` and sign it first (identifier `dev.inkterm.Inkterm.mux`, hardened runtime in `dist`, no entitlements), then the app, then `codesign --verify --deep --strict`. ci: `mux-guard` (AC-1.5 plus no test hook in the release binary), `e2e-session` (GUI), `bench-session` (the two D-SS-73 (d) gates from `ss_resize`; FAIL on a miss with the load below half the cores, NOT VERIFIED otherwise). The other FR-SS-4 bench rows are not automated in this package. |

---

## 9. Merge map (after approval)

| Target | Change |
|---|---|
| `SPEC.md` 4 (FR-PTY-5, FR-WIN-2), 5 (architecture), 7 (`[session]`), 8 (SEC-7, SEC-10, SEC-11, SEC-13), 9 (new rows), 10 (T-SS), 14 (Q6 unchanged, Q18 m amended) | per the sections above |
| `docs/DEVIATIONS.md` | the rows of section 8 |
| `docs/specs/sidebar.md` 1.2 | "no detach/attach server" non-goal now points here |
| `docs/specs/ci.md` 2.2, 5 | the rows of section 7 |
| `docs/MAP.md`, `docs/TESTING.md`, `docs/PERF.md`, `RELEASE.md` | new crates, test instructions, bench rows, bundle contents |

### Known limits (WP-SS2)

For WP-SS11 to re-check. Source: the header of `crates/inkterm-term/src/engine/replay.rs`
(`Engine::replay`, D-SS-18). A replay or a resync rebuilds the state exactly except for:

- The order of the marks, and the running-command state when the mark that started the command
  was evicted or marks are off; the marks of a primary screen resized while the alternate one hid it.
- A pending-wrap cursor that is not on the last column (a tab motion leaves it so) or that sits
  on a cell with the wrap flag; a cursor outside the scroll region under origin mode.
- Halves of wide characters in the last column, next to another half, or at the end of a wrapped
  row; grids of two or three columns holding wide characters.
- `Row::occ` (the per-row count of the last cell written) after heavy erasing: about 3% of heavy
  random resize schedules differ after resync + reflow. Also the attributes of a leading spacer
  and the alternate screen's saved cursor while it is hidden.
- Selection, search and scroll position are lost on a resync (accepted; the GUI owns them).
- Images are not covered (D-SS-18): their cells replay blank.

---

## 10. Unverified statements (collected)

- tmux, Zellij, WezTerm and iTerm2 behaviour in 2.2 (common knowledge, not re-read).
- What herdr runs on restore and whether it staggers resumes (2.1).
- The cost of a Unix socket hop and of the second parse (D-SS-21) is measured (D-SS-67, harness at
  engine level, release, 100x30, 10 000 lines, M5, load 3-5). Still NOT VERIFIED: the real
  `Win::key` path (the harness injects at engine level), the real `inkterm-mux` base memory
  (1.2 MB is the harness only), the resync cost (D-SS-70: WP-SS2 provisional, 3 of 7 rounds above 16.7 ms at load 3.6-7.9, NOT VERIFIED, re-gated as a HARD gate in WP-SS5c / WP-SS11 on a quiet machine, 1-minute load below half the logical cores and no cargo/rustc process or agent of ours running (D-R0-26, refactor-step0.md)) and 200x60 memory (D-SS-68: WP-SS2 measured 57.7 MB server, 111.0 MB server + mirror, 1.65x / 1.59x of budget, harness only, NOT VERIFIED on the real path in WP-SS11).
- Every budget still marked "proposed" in FR-SS-4 (idle, attach, first show rows).
- Which process macOS privacy prompts treat as responsible for a detached server (5.1
  item 2). Replacing the bundle under a running ad-hoc signed stub is measured (D-SS-71); with a real Developer ID / notarised bundle it is NOT VERIFIED until WP-SS11 (5.1 item 1).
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
- The concurrent-reflow resize gate of D-SS-69: prototyped and measured in WP-SS2, amended by D-SS-73; WP-SS2 final run delta of the medians +2.26 ms (median of per-round deltas +2.62 ms) (gate +2.0 ms NOT met), 7.91 ms absolute, load 3.6-7.9: PROVISIONAL, NOT VERIFIED, re-gated as a HARD gate in WP-SS5c / WP-SS11 on the real GUI path, quiet machine (1-minute load below half the logical cores and no cargo/rustc process or agent of ours running (D-R0-26, refactor-step0.md), load and core count recorded per round, rounds at or above it discarded).
- Lines of the files under edit by another package (`app.rs`, `session_glue.rs`,
  `apple_events.rs`), cited by function name where possible; `apple_events.rs:180`, `:277`
  and `instance.rs:284` were read today and may move.
