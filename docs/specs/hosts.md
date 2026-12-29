# Hosts and gateways - specification draft

Status: **draft for the owner's review (2026-12-29).** The look and the flow are agreed from an
interactive mock-up (2026-12-29). `SPEC.md` and `docs/DEVIATIONS.md` are not edited until the owner
approves this draft (section 9). WP1 to WP3 are written; the login through a real PAM has not been tried
(section 8) and nothing is released. Decisions **D415..D440**, requirement prefix **FR-HOST**, suite name
**T-HOST**.

"(tested)" marks what was tried on 2026-12-29 on macOS 27.0.1 with OpenSSH 10.3p1; section 2 says how.
Everything not tried is collected in section 8.

Feature in one line: the address and the password of a PAM or jump server are saved once, a host holds
only the address of the end server, and one click opens a pane that is logged in.

## 1. Scope

In scope: hosts, groups, search, gateways (PAM, jump server, own command), saved passwords, one-click
connect, one-time codes typed by the person, reconnect.

Not in scope: an SFTP panel, a list of port forwards, snippets, session logs (`SPEC.md` 1.3), sync or
sharing through a server, import from Termius, driving a menu that a PAM shows after the login,
Telnet and serial.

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

- The sidebar has two more sections under the workspaces: **HOSTS**, with a search field and groups,
  and **GATEWAYS**. They use its colours, factors and contrast floors (FR-SB-6). A long list scrolls by
  itself, so the workspaces stay in sight (D434).
- Without a host and a gateway neither section is drawn: the default look stays the same pixel for
  pixel. The first host comes from **Shell > New Host...**.
- A row shows the name, `PAM`, `jump` or `direct`, and a filled dot while a pane of this host is open.
- A click connects in a new tab. On a host that is open it goes to that pane; Cmd+click always opens
  one more. The pencil, shown under the pointer, opens the form. In the search field Enter connects to the
  first match. The menu of the right button has the same commands.
- A filled red mark: the saved password of this row is on hold (FR-HOST-7).
- The tab, the window title and the sidebar row of a connection carry the host's name, not the title that
  the server sets (D437).
- Keyboard: Cmd+Shift+E, then Down past the last workspace; typing searches, Enter connects, Esc leaves
  (FR-SB-11). The search field is drawn and typed into as the sidebar's own rows are; it is not a native
  field (D435). **Shell > Connect** lists the hosts for VoiceOver; the rows themselves are silent, as the
  other sidebar rows are (D288).

### FR-HOST-2 The gateway form

Name; type (PAM, Jump server, Own command); address; port (22); user; login (Password, SSH key or
agent); password; **Server goes in** (FR-HOST-5, for a PAM); account (the user on the end servers);
**Touch ID before use**.

- The form is a small native AppKit window in the paper look of the Settings window; the password field is
  an `NSSecureTextField`. A saved password is never shown again: the empty field says "Saved - type to
  change" (D436).
- A new address or user needs the password again: a password belongs to one user at one address.
- **Save** gives the password to the helper first and writes the file only when the helper has it, so the
  list never names a gateway without its item because of a failed save (D438). A failure stays in the form.
- A gateway that hosts use cannot be deleted; the message names them. Deleting asks first.
- There is no field for a one-time code: it is always typed on the pane (D421).

### FR-HOST-3 The host form

Address (the end server); name; group; **Through** (a gateway or Direct); **Account** ("Same as the
gateway" by default; for a PAM in the name form); port; **Login** ("Same as the
gateway" by default, or its own user with a password or key); **Profile**.

- With a jump server the end server asks for a login of its own. "Same as the gateway" lets the
  gateway's item answer there too: **Save** adds the end server's address to the item, through the
  helper, without typing the password again (FR-HOST-6).
- A profile belongs to a window (SS-5). "Same as the window" opens a tab; a named profile, for example
  a red one for production, opens a window with it.
- A line under the fields shows the way: `This Mac -> PAM -> 10.0.0.11`.

### FR-HOST-4 Connecting

- The pane's command is `/usr/bin/ssh -F FILE ALIAS`, an argument list without a shell. The app opens
  no socket (SEC-7).
- Every connect makes a folder of its own, `$TMPDIR/inkterm-<uid>/connect/<nonce>/` (0700), with the
  generated config and the marks of FR-HOST-7 (0600). It holds no secret. It goes when the pane ends;
  leftovers are removed at launch when no live pane uses them.
- `ALIAS` is the address of the last hop as `ssh` should name it in its questions, so `USER@HOST` in a
  prompt can be compared with the item (D433).
- The generated file has one block for each hop, then `Host *`, `Include ~/.ssh/config` and
  `Include /etc/ssh/ssh_config`. Each block sets `HostName`, `Port`, `User`, `NumberOfPasswordPrompts
  1`, `ForwardAgent no`, `ControlMaster no`, `ControlPath none` and `ProxyJump`; a hop reached directly has
  `ProxyJump none` and `ProxyCommand none`, so the person's own `Host *` cannot send it elsewhere.
  With a password login it also sets `PubkeyAuthentication no`, so that keys of the agent do not use up
  the server's attempts. It never sets `StrictHostKeyChecking`. The end server's
  block also has `PermitLocalCommand yes` and a `LocalCommand` that removes the marks of FR-HOST-7:
  `/bin/rm -f` with quoted paths that Inkterm made itself (`$TMPDIR`, a hexadecimal nonce), never with
  text from a form.
- Addresses, users and ports are checked before they are written: a host name or an IP address, a user
  of letters, digits and `. _ - + @ \ $ # :` (the colon for an IPv6 server in the name form), no leading `-`, no space, quote, control character or `%`.
  Anything else is refused in the form and on load.
- A jump hop has `PermitLocalCommand no`.
- `known_hosts` is the person's own. An unknown host key is asked on the pane; a changed one stops the
  connection, as `ssh` does it.

### FR-HOST-5 How the PAM learns the server

| Type | What Inkterm does |
|---|---|
| PAM, name form | `ssh` to the gateway with a user built from a pattern, by default `{user}@{account}@{server}`. Tokens: `{user}` (the person at the PAM), `{account}` (the user on the end server), `{server}`, `{port}` |
| PAM, jump form; Jump server | `ProxyJump` through the gateway |
| Own command | An argument list with the same tokens, for example a vendor's tool. It gets no saved password and no `SSH_ASKPASS` |

The default is the form the owner's PAM takes (owner, 2026-12-29, from the settings of a client that
works): `ssh` goes to the PAM's address, and the name holds the person, the account and the end server.
It is the form of CyberArk's PSM for SSH, where `#` adds a domain to the account or a port to the server
(`root#corp.example`, `10.0.0.11#2222`). Its password question is reported as `Vault Password:` through
keyboard-interactive, which rule 2 of FR-HOST-7 takes as a password; a second factor follows as a
question of its own and goes to the person. The product and its questions are not confirmed (section 8).

### FR-HOST-6 Saved passwords

- They are in the login Keychain and nowhere else: not in a file, an argument, the environment, the
  session, a log or a crash report (SEC-10). Logs name neither addresses nor users.
- Only **`inkterm-askpass`**, a small program in the bundle, reads and writes them. The app hands a new
  password over through a pipe and never reads one back. The helper has no command that shows one.
- One item holds the password with everything that decides who may have it: the user, the gateway's
  address, the pattern of the name form, the end servers it may also answer (jump server, "Same as the
  gateway") and the Touch ID choice. `hosts.toml` alone cannot send a password to another machine.
- An end server that is new in a copied or hand-edited `hosts.toml` is not in the item yet: the first
  connect asks once whether this password may be used for it.
- The helper's bytes stay the same from release to release (T10, T11). It is built once under its own
  tag, pinned by SHA-256 and fetched by `just dist` as Sparkle is, and signed ad hoc with the hardened
  runtime. The bundle is never signed with `--deep`. When its pin has to change, the release notes say
  that passwords must be entered again.
- Deleting a gateway deletes its item. Items are named `gw-<id>` and `host-<id>`, the latter for a host
  with a login of its own.
- The list of end servers in an item only grows: deleting a host, or giving it another address, does not
  take the old address out. Setting the password again starts a new list (section 8).
- The app's commands: `set ID` (the item on the standard input), `has ID`, `delete ID`,
  `allow ID HOST` (one more end server) and `touch ID on|off`. None of them prints anything about an
  item. `ssh` always passes exactly one argument, so a question can never be read as a command.

### FR-HOST-7 When a password is given

The helper answers by itself only when **all** of this holds; every other question goes to the person,
on the pane, with echo off for anything but the host key:

1. The `USER@HOST` of the prompt fits the item (host without regard to case):
   - password at the gateway: `HOST` is its address and `USER` is the user, or, in the name form, the
     item's pattern with a valid server and account in its places (`ink@root@10.0.0.11` for
     `{user}@{account}@{server}`). `USER@HOST` is split at the last `@`;
   - at an end server: `HOST` is in the item's list and `USER` is the item's user.
2. For `(USER@HOST) TEXT`, the text asks for a password and for nothing else: "password" is in it and
   none of the words of `NOT_THE_PASSWORD` in `prompt.rs` (code, token, OTP, PIN, new, change, expire and
   the like).
3. This connection still has its ticket for this item **and** this address. The app writes one for each
   hop at the click; the helper removes it as it answers. So each hop gets a password once.
4. The item is not on hold: there is no `hold.<item>` beside the connect folders.
5. `/usr/bin/ssh` started the helper. This is no barrier against another program (section 4).

- A one-time code is always typed by the person. Enter alone is an answer to such a question, not to one
  for a password.
- Without an answer (Touch ID refused, an empty line, Ctrl+C) the helper ends `ssh`, which would
  otherwise send an empty password (T13, D432).
- **No lock-outs.** On answering, the helper leaves the mark `sent`; a login removes it (T9), and so
  does the next hop's prompt. A pane that ends with the mark still there puts the item on hold: nothing
  is sent by itself until the person picks **Try the Saved Password Again** in the row's menu or saves a
  new password in the form.
  The app writes `hold.<item>` first and only then removes the folder; it keeps the hold in its own state
  (`hosts-on-hold` in the state folder, names of items only) and writes the file again before every connect, because macOS may clear `$TMPDIR` and a missing file
  means no hold. While one answer is open, other connections with the same item wait.
- **Touch ID before use** (on by default, D422): the helper asks for Touch ID, or the Mac's password,
  before it gives the password out: once for each connection, twice behind a jump server whose password is
  used on the end server too. The choice is kept in the item; while it is on, switching it off and adding
  an end server to the item need Touch ID as well.

### FR-HOST-8 The end of a connection, quit and reboot

- `ssh` ends with 255 (refused, unreachable, cut off) or by SIGTERM (the helper had no answer, D432): the
  pane stays and offers Enter to connect again.
  Any other end follows `on_exit`.
- The pane belongs to the session server like every other: it goes on after quit and update.
  `SSH_ASKPASS`, `SSH_ASKPASS_REQUIRE` and `INKTERM_CONNECT_DIR` travel in the `env` of `Pane.Spawn`
  (D-SS-46), so an older server that still runs needs no change.
- After a reboot, or when the server was lost, a host pane comes back with "Enter to connect". It never
  connects by itself. The session file gets an optional `host` id; an older build ignores it.
- When the app is killed in the moment between the click and the write of the session file, the connection
  comes back as a plain tab (D-SS-10): it goes on, but its row in the list shows no dot.

### FR-HOST-9 The file

`hosts.toml` beside `inkterm.toml`, 0600, written atomically with comments kept, reloaded on change. It
has no secret, so it can be handed to a colleague, who enters a password of their own.

```toml
[gateways.pam]
name = "PAM"
kind = "pam"                      # pam | jump | command
address = "pam.example.net"
user = "ink"
login = "password"                # password | key
form = "{user}@{account}@{server}" # or "jump"
account = "root"                  # on the end servers; a host may name another
touch_id = true                   # the default
# command = ["tool", "{server}"]  # for kind = "command" only

[[hosts]]
id = "payments-app-01"
name = "payments-app-01"
group = "Payments"
address = "10.0.0.11"
through = "pam"                   # absent = direct
# profile = "production"          # opens a window with this profile
```

A faulty file keeps the last good list and shows the banner of FR-CFG-1.

## 4. Security

| Threat | Answer |
|---|---|
| A file, a backup or a log leaks | No secret is in any of them |
| Another program reads the item | The Keychain does not give it out by itself (T12); it may ask the person, whose answer has to be Deny |
| Another program starts the helper to get the password | Touch ID, which names the gateway. **With Touch ID off any program of the same user can get the password this way** |
| `hosts.toml` or the generated config is changed | The address in the item has to match. A program that also controls `ssh`'s name for the host can get around it; Touch ID is the last barrier |
| An end server prints a false password prompt | `USER@HOST` comes from the local `ssh`; one ticket for each item |
| Another program overwrites the item | Possible (T12). It learns nothing; the login fails once and goes on hold |
| A program of the same user watches the keyboard or the terminal | Not covered, as for every terminal |

The PAM still sees, records and limits every session: the way to the server is the same as in any
other `ssh` client.

## 5. Code

- `crates/inkterm-config/src/hosts.rs`: the file, its checks, edits that keep comments.
- `crates/inkterm-core/src/hosts/`: list, search, the generated config, the form patterns.
- `crates/inkterm-askpass`: the helper with the prompt rules, tickets and hold; a crate built and tagged
  apart from the app, with a version of its own. `just askpass-build` makes the signed universal file and
  checks it; `arch_rules` R-13 fixes its dependencies.
- `crates/inkterm-render/src/chrome_sidebar/hosts.rs`: the two sections.
- `crates/inkterm-app/src/hosts/`: connect folder, the form's rules, the calls to the helper;
  `src/app/{hosts,host_form}.rs`, `src/settings/host_form.rs`: the app's side and the form's window;
  `src/win/{hosts,hosts_panel}.rs`: the pane of a host, the sections' input; `mux_link.rs`: a cold host row
  starts nothing.
- `just bundle` and `just dist` put `target/askpass-pkg/inkterm-askpass` into the bundle without signing it
  again and compare the bytes after the bundle is signed. `just askpass` builds it only when there is none
  and warns when its sources have changed. It is **not pinned yet** (`docs/RELEASING.md`).

## 6. Tests (T-HOST)

- Unit: the generated file against golden files; refused characters; every prompt of section 2 and
  hostile ones (new password, code, another host, a prompt with two names); ticket used twice; hold.
- With the real `/usr/bin/ssh` and `sshd -i` over a pipe, as in section 2: one answer per connection,
  hold after a refusal, a code typed on the pane, a changed host key. Two hops use an `ssh` inside
  `ProxyCommand`, because a real `ProxyJump` that succeeds opens a TCP connection. `ProxyJump` itself is
  checked with `ssh -G` against golden output, for an alias that is not in the last block.
- The helper with a keychain file of its own: an updated bundle still reads, an unrelated program does
  not. CI never touches the login Keychain.
- `sec_no_secret`: after a full run the password is in no file, log, argument list or environment.
- `golden_images` without hosts unchanged; the new sections through the contrast tests.
- Session: quit and attach keep the pane; a cold start makes no `ssh` process.
- `just e2e-hosts`: the real app, hidden, with stubs for `ssh` and the helper (`INKTERM_SSH_EXE`,
  `INKTERM_ASKPASS_EXE`, steps in `INKTERM_HOSTS_E2E`; a default build has none of the three, `hook_guard`):
  connect, refusal and hold, Enter, both forms, no password in any file, quit, attach and reboot.
- By the owner, once, on a host of their choice: the login through the real PAM.

## 7. Work packages

| WP | Content | Done when |
|---|---|---|
| WP1 | The helper, its pin and signing; Touch ID from a process that `ssh` starts | T10..T12 repeated with the real helper, a prompt seen on the screen, the owner's login through the real PAM from a hand-written `hosts.toml` |
| WP2 | File, generated config, connect, hold, reconnect, session | T-HOST without the sidebar passes; **Shell > Connect** lists the hosts |
| WP3 | Sidebar sections, search, forms | Compared with the mock-up; contrast, keyboard, VoiceOver |
| WP4 | Guide, SPEC and DEVIATIONS rows, release | `just ci` |

WP1 was to pass first because it can still stop the feature. On 2026-12-29 the owner asked for WP2 and WP3
before the login through the real PAM; until that login works, nothing is released and the helper is not
pinned, because its rules for the PAM's questions may still have to change.

## 8. Not verified

- A **successful** password login through the helper: every password run was a refusal by design. That
  `ssh` gets the exact password is tested; the successful run used a key with a passphrase.
- The owner's PAM: that it is CyberArk's (concluded from the form of the name), that the host's address
  is the PAM and the address in the name the end server, the order of password and code, the wording of
  its prompts. The vendor's own pages could not be read (404); the wording is from search results.
- The login Keychain: T10..T12 used a keychain file of their own with interaction off. There macOS may
  show a question to another program instead of refusing at once, and the person could allow it.
- What macOS shows after a new pin of the helper.
- A login on both hops of a jump server with one item.
- VoiceOver on the form; the colour of its main button in a window that has the keyboard.
- The Intel half of the helper: built and signed, never run.
- The pinned download of the helper in `just dist`: it needs a published file first.
- That `LocalCommand` stays silent for a jump hop; the rule in FR-HOST-7 does not rely on it.
- That a universal helper built once keeps its code hash through Sparkle's installation.

## 9. Decisions and open questions

They become rows of `docs/DEVIATIONS.md`, and SEC-7, SEC-10, 1.3 and 4.6 of `SPEC.md` are amended, when
the owner approves. SEC-7 still says "no updater", which Sparkle has made untrue; that is corrected
there as well.

| ID | Decision | Source |
|---|---|---|
| D415 | Hosts and gateways: the PAM or jump server is saved once, a host has only the end server's address, one click connects | Owner |
| D416 | The system's `ssh` makes the connection; no SSH library, no socket of the app's own (SEC-7) | Builder, proposed to the owner on 2026-12-29 |
| D417 | Inkterm saves passwords, in the login Keychain only | Owner, 2026-12-29 (OQ-3) |
| D418 | A separate helper with pinned bytes owns the items | Owner, 2026-12-29 (OQ-4) |
| D419 | An item binds the password to one user and to the addresses the person agreed to | Builder default |
| D420 | One automatic answer per connection, then a hold: a stale password must not lock the account | Builder default |
| D421 | One-time codes and unknown host keys always go to the person | Builder default |
| D422 | Touch ID before use, once for each connection, on by default | Owner, 2026-12-29 (OQ-1) |
| D423 | A generated config for each connection, before the person's own | Builder, from T6..T8 |
| D424 | No reachability check of any kind | Owner's rule |
| D425 | `hosts.toml`, apart from `inkterm.toml` and `~/.ssh/config`: groups and gateways have no place in the latter | Builder default |
| D426 | A host pane never reconnects by itself after a reboot | Builder default |
| D427 | A host with a profile of its own opens a window: colours belong to a window | Builder default; differs from the mock-up's "Theme" |
| D428 | A host can have its own login, needed behind a jump server | Builder default; not in the mock-up |
| D429 | The sections are hidden until there is a host or a gateway | Builder default (`golden_images`) |
| D430 | A click on an open host goes to its pane | Builder default |
| D431 | The name form is `{user}@{account}@{server}` at the PAM's address; the account is set on the gateway and can differ for a host | Owner (OQ-2); the fields are the builder's |
| D432 | Without an answer the helper ends `ssh` instead of letting it send an empty password | Builder, from T13 |
| D433 | The alias in the generated file is the address, not the host's name: a prompt then names what the item names | Builder |
| D434 | The two sections have a scroll of their own | Builder default; the mock-up scrolls the whole sidebar |
| D435 | The search field belongs to the sidebar's keyboard mode, not to AppKit | Builder default |
| D436 | The form is a window of its own with Delete, Cancel and Save, not a sheet in the page | Builder default; differs from the mock-up |
| D437 | A connection is named by its host everywhere, over the title the server sets | Builder default |
| D438 | Save: the helper first, the file second | Builder default |
| D439 | The search field has the tone of a selected row: on the tint of the `+` the text fell under 4.5:1 in seven schemes | Builder, from the contrast table |
| D440 | WP2 and WP3 before the login through the real PAM | Owner, 2026-12-29 |

OQ-1 (D422), OQ-2 (D431), OQ-3 (D417) and OQ-4 (D418) are answered. OQ-3 is the owner's decision; whether
the rules of a PAM's operator allow it is for each user to know. A Developer ID (a paid account) can replace the
pinned helper later.
