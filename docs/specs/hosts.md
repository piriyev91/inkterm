# Hosts, gateways and logins

Status: **approved and built (2026-12-30).** The first version (D415..D440) took the server in the name of a PAM login for
the end server. The owner corrected that: behind it is one more server, and the feature must fit other
companies too. The owner approved a second mock-up on 2026-12-29; this text describes that one. The
login through a real jump server and PAM to an end server was tried by a user of the test build on 2026-12-30.
What is still open is in section 8. Decisions **D415..D458**, requirement prefix **FR-HOST**, suite name
**T-HOST**.

Feature in one line: a person saves one login and the way to the servers once; then one click opens a pane
that is logged in on the end server, and only a one-time code is typed.

## 1. Scope

In scope: hosts, groups, search; gateways of one to four servers in any allowed order; logins with a saved
password; one-click connect; commands that Inkterm types on a server on the way; a window for codes and
passwords; reconnect.

Not in scope: an SFTP panel, a list of port forwards, snippets, session logs (`SPEC.md` 1.3), sync or sharing
through a server, import from Termius, menus that need more than one typed line, Telnet and serial.

**Never:** a check whether a host is up. Inkterm opens no connection, probes no port and pings nothing
unless the person asked for that one connection. The list shows only what Inkterm itself has open.

## 2. What was tested

All runs were local: `ssh` talked to a private `sshd -i` over a pipe (`ProxyCommand`), with no port and
no network, throwaway keys and an account that does not exist. The Keychain runs used a keychain file
of their own, with user interaction switched off.

| # | Question | Result |
|---|---|---|
| T1 | Does `ssh` take secrets from a helper inside a terminal? | Yes, with `SSH_ASKPASS` and `SSH_ASKPASS_REQUIRE=force`, for passwords, key passphrases and keyboard-interactive |
| T2 | What does the helper see? | `USER@HOST's password: ` or `(USER@HOST) TEXT`; `USER@HOST` is written by the local `ssh`, `TEXT` comes from the server |
| T3 | What else goes to the helper? | The question about an unknown host key, too, with no hint that it is one |
| T4 | Can the helper ask the person? | Yes, on `/dev/tty` of the pane. Echo must be off before the prompt is printed |
| T5 | How many attempts? | 3 by default, one with `NumberOfPasswordPrompts 1` |
| T6 | PAM name form `user@account@server@gateway`? | `User "ink@root@10.0.0.11"` with `HostName pam.example` works in a config file, also with `#` in it; the prompt reads `ink@root@10.0.0.11@pam.example's password: ` |
| T7 | Jump server? | `ProxyJump` in the same file works; the hop's prompt reaches the same helper under the hop's own name |
| T8 | Which value wins, ours or that of an included user file? | The first one: our blocks stand first. `Include` needs a `Host *` line before it, or it counts only for the block above it |
| T9 | Can a successful login be seen? | Yes: `LocalCommand` runs after a login and does not run after a refusal |
| T10 | Does an update of Inkterm lose the saved password? | **Yes**, when the app itself saves it: the build is signed ad hoc, the new build has a new code hash, and the read fails (-25293). With interaction on, macOS may ask instead (section 8) |
| T11 | Does a helper with unchanged bytes keep access? | **Yes**, inside an updated and re-signed bundle and from another path |
| T12 | Can another program read the password? | No (-25293), neither the app nor an unrelated program. It **can overwrite** it |
| T13 | What does `ssh` do when the helper has no answer? | It sends an **empty password**, which can count as a failed login |
| T14 | Can a library be loaded into the helper? | Not with the hardened runtime (`DYLD_INSERT_LIBRARIES` is ignored); a copy signed without it loads the library |
| T15 | Does a second build give the same helper? | Yes, byte for byte, from two empty build folders on one Mac |
| T16 | Does Touch ID work from the helper that `ssh` starts? | Yes: signed ad hoc with the hardened runtime, the question was confirmed by the owner and the test password went out once (`just askpass-touch`) |

T1..T4, T10, T11 and T13 are also tests of the real helper (`just askpass-test`), and so is one attempt
for each connection.

## 3. Requirements

### FR-HOST-1 The list

- The sidebar has three more sections under the workspaces: **HOSTS**, with a search field and groups,
  **GATEWAYS** and **LOGINS**. They use its colours, factors and contrast floors (FR-SB-6). A long list
  scrolls by itself, so the workspaces stay in sight (D434).
- Without any entry no section is drawn: the default look stays the same pixel for pixel. The first entry
  comes from **Shell > New Host...**, **New Gateway...** or **New Login...**.
- A host shows its name, `PAM`, `jump`, `cmd` or `direct`, and a filled dot while a pane of it is open.
- A click on a host connects in a new tab. On a host that is open it goes to that pane; Cmd+click always
  opens one more. The pencil, shown under the pointer, opens the form; a click on a gateway or login does too. In
  the search field Enter connects to the first match. The menu of the right button has the same commands.
- A filled red mark on a login: its saved password is on hold (FR-HOST-8).
- The tab, the window title and the sidebar row of a connection carry the host's name, not the title that
  the server sets (D437).
- Keyboard: Cmd+Shift+E, then Down past the last workspace; typing searches, Enter connects, Esc leaves
  (FR-SB-11). **Shell > Connect** lists the hosts for VoiceOver (D288, D435).

### FR-HOST-2 The login form

Domain (may be empty); user; **Log in with** (Password, SSH key or agent); password; Touch ID (Ask before the
password is used, Never ask); a line that says where the login is used.

- The forms are small native AppKit windows in the paper look of the Settings window; the password field is
  an `NSSecureTextField`. A saved password is never shown again: the empty field says "Saved - type to
  change" (D436).
- Another user or domain needs the password again.
- **Save** gives the password to the helper first and writes the file only when the helper has it (D438).
- A login that a gateway or host uses cannot be deleted; the message names them. Deleting asks first and
  removes the Keychain item.

### FR-HOST-3 The gateway form

Name; **Log in with** (a saved login or **New login...**, whose fields then stand in this form, D454); four
ready ways: **Jump**, **PAM**, **Jump + PAM**, **Own command**. A way fills in the cards of its servers:

- A card has the server's address and, folded away, how the next server is reached (FR-HOST-5). Under it
  stands the command that will run.
- The account that the server before gives to this one stands on this card; the account on the end hosts
  stands on the last card.
- **+ Add a server on the way** and **Remove** change the list: one to four servers (D453).
- A gateway that hosts use cannot be deleted; the message names them.

### FR-HOST-4 The host form

Address; name; group; **Gateway** (or "None, connect directly"); **Log in as** (the gateway's login, another
one, New login...; for a direct host also "SSH key or your ssh settings"); **Account** instead of it when
the PAM makes the login on the host; port; profile (D427). The lines under the fields show the whole way
with the name used at each server.

### FR-HOST-5 The way

A gateway is a list of servers. Each says how the next one, or the end host after the last, is reached (D441):

| `next` | What happens | Text that can be changed, and its default |
|---|---|---|
| `name` | The next server stands in the login name; the server takes the person there and makes the login itself | `form = "{user}@{account}@{server}"` |
| `jump` | `ProxyJump` through this server; the next one asks for a login of its own | `user = "{login}"`, the login name on the next server |
| `type` | Inkterm types a command in the shell of this server | `command = "ssh {login}@{server}"` |

- Tokens: `{user}`; `{domain}`; `{login}` = `user@domain`, or the user alone without a domain; `{account}`;
  `{server}` and `{port}` of the next server. At the first server the login name is `{user}` unless the
  gateway's `user` says otherwise (D452).
- **Order (D444).** Only `jump` keeps the next server within reach of the local `ssh`. Behind `name` and
  `type` the session is already on the server, so every later server must say `type`. Anything else is
  refused in the form and on load.
- **Own command:** an argument list with the same tokens, for example `tsh ssh {login}@{server}`. It gets no
  saved password and no `SSH_ASKPASS`.
- A direct host is one hop with the login `{login}`; without a login `ssh` decides.

| Case | Servers |
|---|---|
| Jump server only | `jump` |
| Several jump servers | `jump`, `jump` |
| PAM with the host in the name (CyberArk, One Identity, BeyondTrust and WALLIX with their own patterns) | `name` |
| PAM with a shell, no jump server | `type` |
| Jump server that forbids forwarding | `type` |
| Jump server with the PAM in the name, then `ssh` (the owner's) | `name`, `type` |

### FR-HOST-6 Connecting

- The pane's command is `/usr/bin/ssh -F FILE ALIAS`, an argument list without a shell. The app opens
  no socket (SEC-7).
- Every connect makes a folder of its own, `$TMPDIR/inkterm-<uid>/connect/<nonce>/` (0700), with the
  generated config and the marks of FR-HOST-8 (0600). It holds no secret. It goes when the pane ends;
  leftovers are removed at launch when no live pane uses them.
- `ALIAS` is the address of the last hop of the local `ssh`, so `USER@HOST` in a prompt can be compared
  with the ticket (D433).
- The generated file has one block for each hop, then `Host *`, `Include ~/.ssh/config` and
  `Include /etc/ssh/ssh_config`. Each block sets `HostName`, `Port`, `User`, `NumberOfPasswordPrompts
  1`, `ForwardAgent no`, `ControlMaster no`, `ControlPath none` and `ProxyJump`; a hop reached directly has
  `ProxyJump none` and `ProxyCommand none`, so the person's own `Host *` cannot send it elsewhere.
  With a password login it also sets `PubkeyAuthentication no`. It never sets `StrictHostKeyChecking`. The
  last hop also has `PermitLocalCommand yes` and a `LocalCommand` that removes the marks of the hops and the
  file `login`: `/bin/rm -f` with quoted paths that Inkterm made itself, never with text from a form. The
  others have `PermitLocalCommand no`.
- Addresses, users and ports are checked before they are written: a host name or an IP address, a user
  of letters, digits and `. _ - + @ \ $ # :`, no leading `-`, no space, quote, control character or `%`.
- `known_hosts` is the person's own. An unknown host key is asked on the pane; a changed one stops the
  connection, as `ssh` does it.

### FR-HOST-7 The typed part (D443, D448)

A pure state machine (`inkterm_core::hosts::auto`) looks at the text up to the cursor; the app gives it the
screen, the time and whether the person typed.

1. **Login.** It waits until the file `login` is gone: the local `ssh` is logged in (T9).
2. **Prompt.** The cursor's line ends in `$`, `#`, `>` or `%` (or in the step's `prompt`) and nothing has changed for
   0.4 s. Then it types the command and Enter. No prompt within 30 s: it stops.
3. **Question.** Within 60 s, below its own command, the cursor's line must be a request for a password:
   "password" and a colon at the end, and, outside the login and server names, none of the words of
   `NOT_THE_PASSWORD` (or it ends in the step's `password`). Then the saved password is sent, **once** for
   each command.
4. **Answer.** Another password question, or a line that starts as a refusal ("Permission denied", "Access
   denied", "Authentication failed", "Login incorrect", "Connection closed", "Connection reset"), means
   refused, also behind the `USER@HOST: ` that `ssh` puts before it. A prompt, or 10 s of other output, means
   accepted, also when a long text or a cleared screen has taken the question off the pane. The prompt from
   before the command means that the command failed; a bare `$` without a name
   counts as accepted after 1 s. The next command follows, or it is done.

- It types nothing more once the person has typed, except an answer to a question (a line that ends in `:` or `?`,
  or the host key's `(yes/no`). A full-screen program, a prompt that is the same as before the command
  (the command failed) and every time limit also stop it. **It fails by doing nothing**, and a notice on
  the pane says where it stopped and what to type.
- Just before the password is written, the cursor's line is checked again: it must still be the same question of
  the same command, and the person must not have begun to type. A password that comes too late is dropped.
- A question that names a server (`USER@HOST's password:`, `(USER@HOST) TEXT`) must name exactly this one.
- While the person has scrolled back, nothing is looked at and nothing is typed.
- A second question behind the password, for a code for example, waits for the person without a limit. Only what
  the server writes after that answer says whether the password was taken.
- When it stops after the password without an answer, the password goes on hold: nobody knows whether it was
  taken.
- Token values with a character that a shell could read are put in `'`. A command is one line of
  printable ASCII with `{server}` in it. `ssh` without `{port}` gets `-p PORT` when the port is not 22.
- The state is not kept over a quit of the app: a pane that is attached again goes on without it.

### FR-HOST-8 Saved passwords and when they are given

- They are in the login Keychain and nowhere else: not in a file, an argument, the environment, the
  session, a log or a crash report (SEC-10). Logs name neither addresses nor users.
- Only **`inkterm-askpass`**, a small program in the bundle, reads and writes them. One item, `login-<id>`,
  holds the password of one login, its user and domain, the Touch ID choice and the **destinations** it
  may be sent to (D442, D445):
  - `ssh HOST`: a question of the local `ssh` about this address;
  - `typed HOP > COMMAND`: a question below this very command, typed behind this hop, `HOP` being
    `USER@HOST` of the last local hop and any command typed before (D446).
- **A new destination always needs Touch ID**, also with "Never ask"; the question names the address, or the
  command and the hop. A yes adds it to the item. So a changed or copied `hosts.toml` alone cannot send a
  password to another machine, by another way or with another command.
- Touch ID before use is on by default (D422): one question for each use, so two for a way with two
  password questions.
- The helper answers a question of `ssh` by itself only when `USER@HOST` is that of an unused ticket of this
  connection; for `(USER@HOST) TEXT` the text asks for a password and for nothing else; and `/usr/bin/ssh`
  started it. Every other question goes to the person.
- For a typed command the app calls `give N`; the helper reads the ticket `N` of the connection, applies the
  same rules and writes the password to a pipe. The app writes it to the pane at once and clears its copy.
  This is the one way a password reaches the app (D447); it is never logged, shown or kept.
- **No lock-outs (D420, D449).** Before a password goes out its ticket becomes the mark `sent.<n>`; the login
  removes it, for a typed command when the app sees the answer. While a mark is open no other connection sends
  this password. A question of a later server removes the mark as well. A refusal (the same server asks for the
  password again), or a pane that ends with the mark there, puts the login on hold: nothing is
  sent by itself until the person gives a new password or picks **Try the Saved Password Again**.
- Without an answer (Touch ID refused, an empty line, Ctrl+C) the helper ends `ssh`, which would otherwise
  send an empty password (T13, D432). At a typed question the pane simply keeps it.
- The helper's bytes stay the same from release to release (T10, T11). It is built once under its own
  tag, pinned by SHA-256 and fetched by `just dist` as Sparkle is, and signed ad hoc with the hardened
  runtime. The bundle is never signed with `--deep`. When its pin has to change, the release notes say
  that passwords must be entered again.
- The app's commands: `set ID` (the item on the standard input; the destinations of the same user and
  domain stay), `has ID`, `delete ID`, `touch ID on|off` and `give N`. `ssh` always passes exactly one argument,
  so a question can never be read as a command. An item is at most 64 KiB; the oldest destinations go first.

### FR-HOST-9 The window for codes and passwords (D450)

- When the person has to answer, a small window asks: the host, the servers of the way with the ones
  passed, the question and one field. A one-time code (OTP) is shown as it is typed and is never
  saved; a password, PIN or passphrase is not shown.
- The question stands on the pane as well and can be answered there; the window then closes. Cancel closes only
  the window. The answer goes to the pane's terminal, so nothing else has to change.
- For a login with a saved password it says why it asks (refused, or not saved) and offers **Save it in the
  login**. The password is saved only after the server has accepted it (D451).
- A question below a typed command that is not for the password (a code, a reason) is asked there as well,
  with the server's own words, once it has stood still for 1 s.
- Each typed password is kept for its own server until that one has accepted it. When the server asks for it
  again, it was refused and is forgotten.
- A host key is never asked there: that decision needs the whole text of `ssh` on the pane (D421).
- The helper leaves the question in the file `ask` of the connection's folder while it waits on the terminal.
  The text comes from the server: control characters are removed and its length is limited.

### FR-HOST-10 The end of a connection, quit and reboot

- `ssh` ends with 255 (refused, unreachable, cut off) or by SIGTERM (the helper had no answer, D432): the
  pane stays and offers Enter to connect again. Any other end follows `on_exit`.
- The pane belongs to the session server like every other: it goes on after quit and update (D-SS-46).
- After a reboot, or when the server was lost, a host pane comes back with "Enter to connect". It never
  connects by itself (D426). The session file gets an optional `host` id; an older build ignores it.
- When the app is killed between the click and the write of the session file, the connection comes back as
  a plain tab (D-SS-10): it goes on, but its row in the list shows no dot.

### FR-HOST-11 The file

`hosts.toml` beside `inkterm.toml`, 0600, written atomically with comments kept, reloaded on change. It
has no secret, so it can be handed to a colleague, who enters a password of their own.

```toml
[logins.main]
user = "ink"
domain = "corp.example"      # optional
method = "password"          # password | key
touch_id = true              # the default

[gateways.main-pam]
name = "Main PAM"
login = "main"
# user = "{user}"            # the login name at the first server; not for next = "name"

[[gateways.main-pam.steps]]
address = "jump.example.net"
next = "name"                # name | jump | type
account = "svc-pam"

[[gateways.main-pam.steps]]
address = "10.0.0.5"
next = "type"
command = "ssh {login}@{server}"
# prompt = "$ "              # what the shell's line ends in, when it is not found by itself
# password = "Password: "    # the same for the question

[gateways.tool]
login = "main"
command = ["tsh", "ssh", "{login}@{server}"]

[[hosts]]
id = "payments-app-01"
name = "payments-app-01"
group = "Payments"
address = "10.0.0.11"
through = "main-pam"         # absent = direct
# login = "other"            # instead of the gateway's
# account = "oracle"         # behind a server with next = "name"
# profile = "production"     # opens a window with this profile
```

`prompt` and `password` are only in the file (D455). A faulty file keeps the last good list and shows the banner of
FR-CFG-1.

## 4. Security

| Threat | Answer |
|---|---|
| A file, a backup or a log leaks | No secret is in any of them |
| Another program reads the item | The Keychain does not give it out by itself (T12); it may ask the person, whose answer has to be Deny |
| Another program starts the helper to get the password | Touch ID, which names the destination. **With Touch ID off any program of the same user can get the password this way** |
| `hosts.toml` is changed or comes from someone else | A new address, hop or command is a new destination and needs Touch ID |
| The server on the way is hostile | **It sees the password typed on it**, as it does when a person types it there. Only a typed step has this; the way `jump` has not |
| The server on the way prints a false question | The password goes out once, only below Inkterm's own command, to a server the person has agreed to |
| The command failed and the shell is back | The line is no password question: nothing is sent, so nothing lands in the shell's history |
| An end server prints a false question to the local `ssh` | `USER@HOST` comes from the local `ssh`; one ticket for each hop |
| Another program overwrites the item | Possible (T12). It learns nothing; the login fails once and goes on hold |
| The password in the app's memory | For the time between the helper's answer and the write to the pane; the copy is cleared, that of the terminal's queue is freed |
| A program of the same user watches the keyboard or the terminal | Not covered, as for every terminal |

The PAM still sees, records and limits every session: the way to the server is the same as in any
other `ssh` client.

## 5. Code

- `crates/inkterm-config/src/hosts.rs`: the file, its checks, edits that keep comments.
- `crates/inkterm-core/src/hosts/`: list, search, the generated config (`connect`), the typed part (`auto`).
- `crates/inkterm-askpass`: the helper with the prompt rules, tickets, destinations and hold; a crate built and
  tagged apart from the app, with a version of its own. `just askpass-build` makes the signed universal
  file and checks it; `arch_rules` R-13 fixes its dependencies.
- `crates/inkterm-render/src/chrome_sidebar/hosts.rs`: the sections.
- `crates/inkterm-app/src/hosts/`: connect folder, the forms' rules, the calls to the helper;
  `src/app/{hosts,host_form,host_ask}.rs` and `src/settings/{host_form,host_ask}.rs`: the app's side and the windows;
  `src/win/{hosts,host_auto,hosts_panel}.rs`: the pane of a host, its typed part, the sections' input.
- `just bundle` and `just dist` put `target/askpass-pin/inkterm-askpass` into the bundle without signing it
  again and compare the bytes after the bundle is signed. The file is the published one, pinned by SHA-256 (D457, `docs/RELEASING.md`).

## 6. Tests (T-HOST)

- Unit: the generated file; refused characters and orders; every prompt of section 2 and hostile ones;
  ticket used twice; hold; the state machine against transcripts: the owner's way, a menu, a failed command, a
  refusal, a host key question, a person who types, a false question, a banner that looks like one.
- With the real `/usr/bin/ssh` and `sshd -i` over a pipe, as in section 2.
- The helper with a keychain file of its own. CI never touches the login Keychain.
- `sec_no_secret`: after a full run, a typed password included, it is in no file, log, argument list or environment.
- `golden_images` without hosts unchanged; the sections through the contrast tests.
- `just e2e-hosts`: the real app, hidden, with stubs for `ssh` and the helper: the whole way with two typed answers,
  refusal and hold, Enter, the forms, quit, attach and reboot.
- By a person, once: the login through a real jump server and PAM (done on 2026-12-30).

## 7. Work packages

All are done: WP1 to WP3 (file and plan, state machine, helper, app, forms, tests) and WP4 (guide, SPEC and
DEVIATIONS rows, the pinned helper).

## 8. Not verified

- Any other jump server or PAM than the one of the trial: the order of password and code, the wording of the
  prompts, the look of the shell prompt. On the trial's servers a refused password was not tried.
- The ways of other products are from search summaries, not tried.
- The login Keychain: T10..T12 used a keychain file of their own with interaction off. There macOS may
  show a question to another program instead of refusing at once, and the person could allow it.
- What macOS shows after a new pin of the helper.
- VoiceOver on the forms; the colour of the main button in a window that has the keyboard.
- The Intel half of the helper on an Intel Mac.
- That a universal helper built once keeps its code hash through Sparkle's installation.

## 9. Decisions

They are also rows of `docs/DEVIATIONS.md`; 1.3, 4.6, SEC-7 and SEC-10 of `SPEC.md` are amended.

| ID | Decision | Source |
|---|---|---|
| D415 | Hosts and gateways: the PAM or jump server is saved once, a host has only the end server's address, one click connects | Owner |
| D416 | The system's `ssh` makes the connection; no SSH library, no socket of the app's own (SEC-7) | Builder, proposed to the owner on 2026-12-29 |
| D417 | Inkterm saves passwords, in the login Keychain only | Owner, 2026-12-29 (OQ-3) |
| D418 | A separate helper with pinned bytes owns the items | Owner, 2026-12-29 (OQ-4) |
| D419 | An item binds the password to one user and to the addresses the person agreed to | Builder default. **Replaced by D445** |
| D420 | One automatic answer per connection, then a hold: a stale password must not lock the account | Builder default |
| D421 | One-time codes and unknown host keys always go to the person | Builder default |
| D422 | Touch ID before use, once for each connection, on by default | Owner, 2026-12-29 (OQ-1) |
| D423 | A generated config for each connection, before the person's own | Builder, from T6..T8 |
| D424 | No reachability check of any kind | Owner's rule |
| D425 | `hosts.toml`, apart from `inkterm.toml` and `~/.ssh/config`: groups and gateways have no place in the latter | Builder default |
| D426 | A host pane never reconnects by itself after a reboot | Builder default |
| D427 | A host with a profile of its own opens a window: colours belong to a window | Builder default; differs from the mock-up's "Theme" |
| D428 | A host can have its own login, needed behind a jump server | Builder default; not in the mock-up. **Replaced by D442** |
| D429 | The sections are hidden until there is a host or a gateway | Builder default (`golden_images`) |
| D430 | A click on an open host goes to its pane | Builder default |
| D431 | The name form is `{user}@{account}@{server}` at the PAM's address; the account is set on the gateway and can differ for a host | Owner (OQ-2); the fields are the builder's. **Replaced by D441; its pattern is the default of the way "in the login name"** |
| D432 | Without an answer the helper ends `ssh` instead of letting it send an empty password | Builder, from T13 |
| D433 | The alias in the generated file is the address, not the host's name: a prompt then names what the item names | Builder |
| D434 | The two sections have a scroll of their own | Builder default; the mock-up scrolls the whole sidebar |
| D435 | The search field belongs to the sidebar's keyboard mode, not to AppKit | Builder default |
| D436 | The form is a window of its own with Delete, Cancel and Save, not a sheet in the page | Builder default; differs from the mock-up |
| D437 | A connection is named by its host everywhere, over the title the server sets | Builder default |
| D438 | Save: the helper first, the file second | Builder default |
| D439 | The search field has the tone of a selected row: on the tint of the `+` the text fell under 4.5:1 in seven schemes | Builder, from the contrast table |
| D440 | WP2 and WP3 before the login through the real PAM | Owner, 2026-12-29 |
| D441 | A gateway is a list of servers, each with one of three ways to the next: in the login name, `ProxyJump`, a typed command; or it is an own command | Owner, 2026-12-29: it must fit other companies; the ways are the builder's |
| D442 | A login (domain, user, password) is an entry of its own, saved once and used wherever it is needed | Owner, 2026-12-29 |
| D443 | Inkterm types the command on the server on the way and answers its password question | Owner, 2026-12-29 |
| D444 | Behind "in the login name" and "typed" only "typed" can follow | Builder: the local `ssh` does not reach further |
| D445 | An item learns its destinations: the first use for each needs Touch ID, whatever the login says | Builder default |
| D446 | The destination of a typed password is the hop and the full command, not the end address alone | Builder default |
| D447 | For a typed question the helper hands the password to the app through a pipe | Builder: the terminal belongs to the app |
| D448 | The typed part stops when the person types, when it is unsure and after a time limit; it fails by doing nothing | Builder default |
| D449 | A typed password follows the same marks and hold as one of `ssh` | Builder default |
| D450 | Codes and passwords are asked in a small window as well as on the pane | Owner, 2026-12-29 |
| D451 | A password from that window is saved only after it was accepted | Builder default |
| D452 | `{user}` at the first server, `{login}` with the domain behind it; both can be changed | Owner's way; the tokens are the builder's |
| D453 | At most four servers on a way | Builder default |
| D454 | A new login can be written in the gateway's and the host's form | Builder default; the mock-up has it for the host |
| D455 | The texts that find a prompt can be set in the file only | Builder default |
| D456 | No migration: the first version's file was never released | Builder |
| D457 | The helper is published once as `askpass-<version>`, pinned by SHA-256; `just dist` never builds it | Builder, from D418; the file is the one of the trial |
| D458 | `just dist` builds for macOS 14.0 on both architectures | Builder: the Intel half stopped at launch; the owner keeps both platforms |

OQ-1 (D422), OQ-3 (D417) and OQ-4 (D418) are answered. OQ-3 is the owner's decision; whether the rules of a
PAM's operator allow a saved password is for each user to know. A Developer ID (a paid account) can replace
the pinned helper later.
