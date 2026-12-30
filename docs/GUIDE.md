# Using Inkterm

[Back to the README](../README.md)

[Things to play with](#things-to-play-with) · [Lamp and page](#the-lamp-and-the-page) ·
[Weather](#weather) · [Games](#games) · [Visitors](#visitors) · [Mouse](#mouse) ·
[Commands and output](#commands-and-output) ·
[Tabs, splits and workspaces](#tabs-splits-and-workspaces) ·
[Hosts and gateways](#hosts-and-gateways) · [Configuration](#configuration) ·
[Shell integration](#shell-integration)

On the first launch a short guide window shows the main gestures with clips; it opens again from
**Help > Inkterm Guide** (Cmd+Shift+/). Every keyboard shortcut can be rebound in `[keybindings]`;
`inkterm --list-actions` prints the full list.

## Things to play with

| Try this | What happens |
|---|---|
| Press **Ctrl+L** | The letters lose their grip and fall off the page. |
| **Option + click** on the light | You pick the lamp up and carry it with the mouse. |
| Then click **Start game** | The lamp becomes a gun: its beam shoots down falling balloons. |
| Or click **Letter blast** | Every click blasts the letters around it off the page, a held button fires by itself. Esc brings them all back. |
| Or click **Break** | The window breaks like a pane of glass and falls into a dark room. Esc repairs it. |
| Click **Games** at the top right | A ray-traced emerald maze opens, 15 levels deep. |
| Click the round button on the right | Rain, then snow, falling in the dark around the light. |
| Click the plow below it when it snows | A snow plow drives in and clears the page. |
| Run any command | A thumbs-up pops up when it works, a red X when it fails. |
| Wait a minute in the lamp theme | Somebody visits the dark corner: an astronaut, a ninja after a bug, a duck that scores your screen, a hunter who shoots letters off the page (they fly back), in winter Father Frost. |

## The lamp and the page

| Gesture | What it does |
|---|---|
| **Ctrl+L** (or `clear`) | Clears the screen: the letters fall off the page. |
| **Option + click** on the lit area | Picks the lamp up: it follows the mouse until you type or press Esc, then goes back to the cursor. |
| **Option + Shift + click** | The same in programs that use the mouse (tmux, herdr, vim, htop), where a plain Option-click goes to the program. |
| **Option + drag** | Rectangular (block) selection. |
| **Cmd+L** | Lamp on / off. |
| **Cmd+Shift+L** | Lamp theme / daylight theme. |
| **Cmd+Option+[ / ]** | Narrows / widens the light. |
| **Cmd+Option+, / .** | Tilts the light left / right. |
| **Cmd+Shift+P** | Plain mode: every effect that affects legibility off, one switch. |
| **Round button** on the right edge (or View > Change Weather) | Weather: clear, rain, snow. Rain and snow fall only where the lamp does not light the page (everywhere in daylight); drops splash, snow piles up and melts. Off while Reduce Motion is on. |

## Weather

![The weather button: rain splashing, then snow, outside the lamp's light and on daylight paper](readme/weather.gif)

The small round button in the middle of the window's right edge (or **View > Change Weather**)
cycles the weather: clear, rain, snow.

- Rain and snow fall only where the lamp does not light the page; in daylight, and with the
  lamp off, they fall over the whole sheet.
- Drops splash when they hit the bottom. Snow piles up along the bottom and now and then melts
  away; switching back to clear melts what is left. While it snows, a second button below the
  first sends a snow plow across the page.
- Their colours are picked per sheet (light rain and white snow on dark sheets, deep blue rain and
  outlined snow on paper), so both stay visible with any theme.
- The choice is saved as `effects.weather` (`clear`, `rain` or `snow`) and is also in
  Settings > Appearance. It is off while macOS Reduce Motion or plain mode is on.

## Games

### Lamp game

**Option + click** on the lit area, then **Start game**. The lamp becomes a gun that fires by
itself: aim with the mouse, drag the lamp to move it. A balloon that gets through costs one of three
lives. **Esc** goes back to the terminal.

### Letter blast

**Option + click** on the lit area, then **Letter blast**.

| Gesture | What it does |
|---|---|
| **Click** | Blasts the letters around the pointer off the page; they fall to the bottom and stay there. |
| **Hold** for 2 seconds | Fires by itself, every 0.4 s, until you let go. |
| **Esc** | Ends the game; the letters fly back to their places. |

Only the picture of the letters moves: the text of the terminal, and what a program prints meanwhile,
stay as they are.

### Break

**Option + click** on the lit area, then **Break**. The window cracks where you clicked, and its
pieces fall to the floor of the room behind it. **Esc** puts them together again.

The room takes its colours from the theme. The terminal goes on behind the glass: nothing in it is
lost, and new output shows on the pieces.

### Emerald maze

Click **Games** at the top right. **W A S D** or the arrows walk, a drag looks around, **M** shows or
hides the map (levels 1 to 10), **Esc** goes back to the levels.

## Visitors

In the lamp theme somebody comes to the dark corner while you rest. **Settings > General > Visitors**
has a switch for each of them and the time between two visits. Father Frost is on automatic: he comes from
December to February.

## Mouse

| Gesture | What it does |
|---|---|
| Drag / double click / triple click | Selects characters / a word / a line (copied on select). |
| **Shift + drag** | Selects text in programs that use the mouse. |
| **Cmd + click** | Opens a link (OSC 8 or a detected URL). |

## Commands and output

These need the [shell integration](#shell-integration).

| Shortcut | What it does |
|---|---|
| **Cmd+Up / Cmd+Down** | Jumps to the previous / next prompt. |
| **Cmd+Shift+A** | Selects the last command's output. |
| **Cmd+F**, **Cmd+G / Cmd+Shift+G** | Search, next / previous match (Cmd+Option+R regex, Cmd+Option+C case). |
| **Cmd+K** / **Cmd+Option+K** | Clears the buffer / the scrollback. |
| **Cmd+S** / **Cmd+P** | Saves / prints the text. |

## Tabs, splits and workspaces

| Shortcut | What it does |
|---|---|
| **Cmd+T** / **Cmd+N** | New tab / new window. |
| **Cmd+D** / **Cmd+Shift+D** | Splits right / down. |
| **Cmd+Option+Arrows**, **Cmd+[ / ]** | Moves between panes. |
| **Cmd+Ctrl+Arrows** | Resizes the pane. |
| **Cmd+Shift+Enter** | Zooms the pane. |
| **Cmd+1..9**, **Cmd+Shift+[ / ]** | Goes to a tab (hold Cmd to see the numbers in the sidebar). |
| **Cmd+B** / **Cmd+Shift+E** | Shows / focuses the session sidebar. Settings > General > Sidebar keeps it open and puts it at the left or the right. |
| **Cmd+J** | Goes to the session that waits for you the longest, in any window. |
| **Cmd+Shift+N**, **Cmd+Ctrl+1..9** | New workspace, goes to a workspace. |
| **Cmd+,** | Settings. |
| **Cmd+Shift+/** | Opens the guide window (Help > Inkterm Guide). |

## Hosts and gateways

One click opens a shell on a server over SSH, also behind a jump server, a PAM or both. The way and your login
are set up once. Three words are enough:

| Word | What it is |
|---|---|
| **Login** | Who you are: domain, user, password. Saved once, used by every gateway and host that names it. |
| **Gateway** | The way to your servers: the jump server, the PAM server, or both. |
| **Host** | One server that you want to open. |

### Set it up

1. **Shell > New Gateway...** Give it a name. Under **Log in as** choose **New login...** the first time and
   enter domain, user and password. Then choose **The way** and fill the numbered servers in:

   | Choose | When you log in like this today |
   |---|---|
   | **Jump** | You log in to a jump server, and `ssh` goes through it to the host. |
   | **PAM** | You log in to a PAM server, and the host stands in the login name: `ssh user@root@host@pam`. |
   | **Jump + PAM** | The jump server takes you to the PAM server; there you type `ssh user@domain@host`. |
   | **Own command** | A program of your own connects, for example `tsh`. |

   **Account** is the user that the server before logs you in with, when it is not your own. The small line under each
   server is the command that runs there: compare it with what you type today. Is it another one, for example
   a PAM where you type `ssh` yourself? Click the line above it and change it.

   ![The form of a gateway with a jump server and a PAM server, each with its address and the command that runs there](readme/hosts-gateway.webp)

2. **Shell > New Host...** The address of the server, a name and a group if you like, and the gateway it goes
   through (**None** for a server you reach directly). The whole way is written at the bottom.
3. Click the host in the sidebar, or use **Shell > Connect**. Touch ID asks before the password is used. When a
   server wants a one-time code (OTP), a small window asks for it. The rest goes by itself.

### Every day

| Action | What it does |
|---|---|
| Click on a host | Connects in a new tab, or goes to the pane that is open. |
| **Cmd+click** | Opens one more connection. |
| Pencil, right button | Edits the host, the gateway or the login. |
| **Cmd+Shift+E**, then Down | Goes to the hosts; type to search, **Enter** connects. |
| **Enter** on a connection that has ended | Connects again. |

A filled dot means that you have a pane open there. Inkterm never checks whether a server is up.

### Passwords

- They are in the macOS Keychain and in no file. `hosts.toml`, beside `inkterm.toml`, holds only the list, with the
  addresses and user names; a colleague who gets it enters a password of their own.
- **Leave Touch ID on.** With **Never ask**, any program that runs under your user can get the password.
- A new server or another command always asks for Touch ID first, whatever you chose.
- One-time codes are never saved. The question about a new host key is always yours to answer, on the pane.
- When macOS asks whether another program may read the item `dev.inkterm.Inkterm.login`, choose **Deny**.
- Your password has changed? Pencil on the login under **LOGINS**, type the new one, **Save**. Once is enough.
- To remove a password, delete the hosts and gateways that use the login, then the login itself.
- Ask your company whether its password may be saved on your Mac.

### When it does not connect

| What you see | What to do |
|---|---|
| A red mark on the login | The password was refused, or nobody knows whether it was taken. It is not sent again by itself, so an old one cannot lock your account. Enter the new one, or right button on the login: **Try the Saved Password Again**. |
| A notice that Inkterm stopped on the way | It did not see the prompt it waits for, or you began to type. Go on by hand; the notice says what to type. If it always stops there, set `prompt` for that server in `hosts.toml` ([the file](specs/hosts.md#fr-host-11-the-file)). |
| The connection ends at once | Read what `ssh` wrote on the pane, then press **Enter** to try again. |
| **Save** says "Choose the login of this gateway" although you chose one | Another gateway in `hosts.toml` names no login, or one that is not there. Correct or remove it there, then restart Inkterm. |

## Configuration

The configuration file lives at `~/.config/inkterm/inkterm.toml` (or `$XDG_CONFIG_HOME`). It is
created on first start, reloaded live while the app runs, and every key is documented in
[SPEC.md](../SPEC.md) section 7. `inkterm --print-default-config` prints the commented default file
and `inkterm --list-actions` lists every bindable action with its default chord.

## Shell integration

Prompt marks, prompt jumps, result marks and command-finished notifications work out of the box in
zsh and in interactive non-login bash. For login bash, fish, or with
`shell_integration.inject = false`, add the line of your shell to its rc file:

```sh
eval "$(inkterm shell-integration bash)"    # or zsh
inkterm shell-integration fish | source     # fish
```

The scripts are inert unless `TERM_PROGRAM=Inkterm`.
