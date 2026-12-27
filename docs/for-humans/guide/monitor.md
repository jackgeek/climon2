# The monitor

How to use the monitor: switching between sessions, finding the ones that
need you, copying text, and what it does when things go wrong.

## Opening it

`c2 monitor`, or `c2 m`, opens the monitor. It finds every live session on its
own, and keeps finding new ones while it runs. Bare, it takes no
arguments to start (an unknown word or flag is a usage error, status 2), and
needs a terminal on stdin and stdout. Its [verbs](links.md#the-c2-monitor-commands)
manage the relays it links with. It always runs the monitor from the newest installed version.

The monitor watches each session through a **passive** connection: it gets
the session's output and status without attaching to it. It uses its own
full screen. While there are no sessions, it shows:

```text
                         No sessions to show.
```

To exit, press `Ctrl+]`, let go, then press `X`. [Keys](#keys) lists the rest.

Before it touches your terminal, it reads `config.toml` once: your
`client.escape_prefix` and `client.take_control_key` settings (or their
defaults), and the `monitor` and `tui` sections. See
[configuration](configuration.md). A bad setting is reported, with status 125,
before your terminal changes. Editing the file while the monitor runs has no
effect.

The choices you make in the monitor itself, such as a drawer's width or the
key mode, are saved apart from `config.toml`, in
`<climon2 home>/monitor-preferences.toml`, and hold the next time you open it.

## What is on the screen

```text
 c2                       ⌕ ≪  api • vim notes.txt   Running   Controlling   Direct   Ctrl+P: Commands
▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄
█ api                Running ██
█▶                          ◀██ $ ls
█ vim notes.txt              ██ src  docs  Cargo.toml
▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀█ $
```

- **The band** is the top row. It names the session you are viewing, then its
  status, whether the monitor controls it, and the
  [key mode](#keys). A click on the session's name opens the
  [annotations editor](#names-colours-and-notes).
- **The sessions drawer**, on the left, lists your sessions. It is hidden
  until you open it with `Ctrl+S`.
- **The session frame** is the line round the session, in the session's
  colour.

The command **Toggle chrome** removes the frame and draws the band and the
drawer on a tinted background instead, which gives the session four more rows
and columns. A terminal under 8 rows is always drawn that way. **Hide all
drawers** (`Ctrl+O`) gives the session the whole terminal; press it again to
bring everything back. Both choices are saved.

## Keys

Everything the monitor can do is a **command**. `Ctrl+P` opens the **command
palette**, which lists every command with its keys: type part of a name, and
press Enter to run it. The first time you open a monitor in a climon2 home, a
note says `Press Ctrl+P for commands`.

Some commands use the **prefix**, your `client.escape_prefix` setting:
`Ctrl+]` by default. The monitor shows it as `Ctrl+5`, which sends the same
byte and is easier to type on many keyboards. "Prefix `X`" means: press the
prefix, let go, then press `X`. While the monitor waits for that second key,
the band says `prefix…`.

| Key | Command |
| --- | --- |
| `Ctrl+P` | Command palette |
| `Ctrl+S` | Open the sessions drawer, move into it, or shrink it to a column of status letters |
| `Ctrl+G` | Open the sessions list, with a search |
| `Alt+Down`, `Alt+Up`; or prefix `Down`, prefix `Up` | Next or previous session |
| `Ctrl+F` | Jump to the session that most recently started needing attention |
| Prefix `Tab`, prefix `Shift+Tab` | Move the keys between the session, the sessions drawer and the open [annotations editor](#names-colours-and-notes) |
| `Ctrl+E` | Edit the session's name, colour and note |
| `Ctrl+R`, `Ctrl+U`, prefix `N` | The same, starting at the name, the colour or the note |
| `Ctrl+Y` | Send the session's last copy to your clipboard (see [Copies](#copies)) |
| `Ctrl+K` | Delete the session, after asking |
| `Ctrl+L` | Monitor links (see [Sessions on other machines](links.md#the-links-dialog)) |
| `Ctrl+O` | Hide all drawers, or bring them back |
| `Ctrl+B` | Key bindings |
| Prefix `1`, prefix `2` | Direct or Prefixed key mode |
| Prefix `X` | Exit the monitor |

These commands have no key until you give them one: Toggle collapsed sessions
drawer, Copy selection, Toggle snapshot mode, Toggle chrome and Toggle bell.

Every other key goes to the session you are viewing. Pasted text is never
treated as a key, so pasting the prefix and `X` does not exit.

**The key modes.** In **Direct** mode, the default, the keys above work as
written. A program in the session that uses one of them, such as `Ctrl+R` in a
shell, gets it when you press the prefix first. In **Prefixed** mode it is the
other way round: `Ctrl+R` goes to the session, and prefix `Ctrl+R` runs the
command. In both modes, pressing the prefix twice sends it once to the session.

**Changing keys.** `Ctrl+B` opens the **key bindings screen**, which lists
every command with its keys in both modes. Type to search it. Enter, or the
Change button, records a new key for the highlighted command; Del removes one,
and the Reset buttons bring the defaults back. Your keys are saved in
`<climon2 home>/keybindings.toml`. `Tab` can never be given to a command, and
the keys of prefix `Tab` and prefix `Shift+Tab` are fixed.

**Keys that go nowhere.** When a key cannot reach the session, because the
monitor does not control it or it has ended, the text on screen that says why
flashes once. `tui.animation_ms.key_dropped` sets how long, and 0 turns it off.
The prefix and then a key that no command has goes on to the session; when it
cannot, the monitor says `No command on Ctrl+5 then` and the key.

When you switch to a session, the monitor takes control of it: what you type
goes to that session, and the session takes the size of the space it has on
your screen.

## When the monitor does not control a session

Only one client controls a session at a time, and the last one to ask wins.
If you attach to a session from another terminal while the monitor shows it,
that terminal takes control. The band then says
`Not controlling`, and in place of the session the monitor shows only a
**take control screen**:

```text
                 This session is being viewed elsewhere.
```

The monitor can also show a connected session that it has not taken control
of on its current connection to that session. Unless the monitor knows that
another terminal took the session, the take control screen says only that the
monitor does not control it:

```text
                  This session is not controlled here.
```

The monitor takes control by itself of every session it comes to show, also
one you picked while it was still starting, unavailable or waiting for
resources, once it connects. So it shows this take control screen only for:

- a session another terminal took from the monitor, once the monitor
  reconnects to it after losing its connection;
- a session the monitor disconnected from because its screen and history
  were over the monitor's memory limit, once it reconnects;
- a session that refused the monitor's request for control.

A new connection does not tell the monitor who controls the session, so
another terminal may control it even though the take control screen does not say so.

In both cases, press `T` to take control, and the session's screen shows. The
screen itself does not name the key; `client.take_control_key` changes it. The
key takes control only on this screen: anywhere else it goes to the session.
While this screen shows, the monitor does not take control by itself, and
nothing else you type reaches the session. Switching to the session again in
the sessions drawer also takes control.

## The sessions drawer

`Ctrl+S` opens the drawer beside the session. Each session has three lines:
its name and status, then its title, with its machine if it is on
[another machine](links.md#what-the-monitor-shows). A session without a name
shows its title (or its command, if it has no title) on the first line.
Sessions that need attention come first. The one you are viewing has a frame
in its colour, joined to the frame round the session.

The drawer opens with the **keys**: what you type goes to it, a line under the
session says so, and one row is highlighted. Escape gives the keys back to the
session and leaves the drawer open.

| In the drawer | Action |
| --- | --- |
| Up, Down, PageUp, PageDown, Home, End | Move the highlight |
| Enter | Switch to the highlighted session |
| Del | Delete the highlighted session |
| `/` | Open the sessions list, to search |
| `+`, `-` | Widen or narrow the drawer |
| Esc | Give the keys back to the session |
| Click a row | Switch to it |
| Drag the right edge | Change the width |
| Wheel | Scroll, without moving the highlight |

When rows are out of sight, `▲` or `▼` shows at that end with how many. It is
red while one of them needs attention.

### Collapsing the drawer

Press `Ctrl+S` in the drawer, click `≪` in the band, or run
**Toggle collapsed sessions drawer**, to fold
the drawer into a column five cells wide. Each session is then a block in its
colour with one letter for its status. Press `Ctrl+S`, click `≫`, or run the command again, to
unfold it. The choice is saved. To hide the drawer altogether, hide every
drawer with `Ctrl+O`.

| Letter | Status | Letter | Status |
| --- | --- | --- | --- |
| `N` | Needs attention | `D` | Disconnected |
| `R` | Running | `T` | Terminating |
| `I` | Idle | `X` | Removing |
| `S` | Succeeded | `W` | Awaiting resources |
| `F` | Failed | `H` | On hold |
| `A` | Acknowledged | `U` | Unavailable |
| `B` | Starting | `Q` | Relay full |
| `L` | Link lost, or Dialling | `G` | Upgrade |

The keys and the mouse work as in the full drawer, except that the width
cannot be changed. `Ctrl+S` or prefix `Tab` widens it again.

**On a small terminal.** When the drawer would leave the session under 60
columns, it shows collapsed by itself, with `c2` above it instead of `≫`, until
the terminal is wider. With the default width that is a terminal under 90
columns. `+` and dragging stop at the same limit. On a terminal under 14 rows
each session takes one line.

### The sessions list

`Ctrl+G` opens every session in one large box, with a search, columns for the
name, title, machine and status, and the highlighted session's note
underneath. Opening it never resizes the session, and drawers you hid with
`Ctrl+O` stay hidden. Type to search, Up and Down
to move, Enter to switch, Del to delete, and Escape or a click outside to
close. A click on a row switches to it.

The search is forgiving: the letters you type must appear in order, but not
next to each other. `bld` finds `Build`, and `rgb` finds a `Running` session
titled `Build`.

You can still view sessions that have disconnected or finished. Their history
is read-only: the band says `Read-only`, and a tab on the frame says what
happened, such as `Failed (exit 2) · read-only history`.

**Deleting a session.** Del, or `Ctrl+K`, asks you to confirm, with Cancel as
the default. The confirmation is tied to that exact session, so it cannot hit
a different one. The session is ended, and it leaves the list once it has
truly ended and the monitor has cleaned up. It stays hidden only until the
monitor exits.

## Names, colours and notes

`Ctrl+E` opens the **annotations editor** under the session, where you give
the session a name (up to 64 characters), one of 16 colours and a note (up to
4,096 bytes). The session is made shorter to fit it. The session keeps them,
so every monitor shows them.

Tab and Shift+Tab move between the fields, and on to the sessions drawer
beside them and back. Leaving a field saves it. A
colour is saved as you choose it. `Ctrl+R` puts back what the field held when
you came to it. Escape saves and closes the editor. If a save fails, the editor
says so and keeps your text; a second Escape then discards it. While the
editor has the keys it takes every key except exit, `Ctrl+F`, prefix `Tab` and
prefix `Shift+Tab`.

## Selecting and copying text

Drag over the session with the left button to select text, then **right-click
anywhere in the session's area** to copy it. The monitor says
`Sent to your terminal's clipboard`, and the selection ends.

| Gesture | Selects |
| --- | --- |
| Drag | The text from one point to the other. A long line that wrapped copies as one line |
| Alt and drag | A rectangle |
| Double-click | A word, a path or a web address |
| Triple-click | A whole line, with its wrapped rows |

- Drag past the top or bottom of the session to scroll its history while you
  select. Where there is no frame round the session, dragging to its first or
  last row does the same.
- A key that reaches the session, a left click, a switch or a resize ends the
  selection. So does the program changing the selected text.
- The **Copy selection** command copies too. It has no key until you
  [give it one](#keys).
- A selection over 64 KiB is not copied, and the monitor says
  `Selection too large to copy (over 64 KiB)`.
- The monitor cannot tell whether your terminal accepted the text. Some
  terminals need clipboard writes switched on, and some have none: see
  [Clipboard copies](terminals.md#clipboard-copies).

A program that uses the mouse, such as vim with its mouse on, gets every drag
and click itself, so you cannot select this way while it runs. Use Snapshot
mode, or your terminal's own selection, which in many terminals is Shift and
drag.

### Snapshot mode

**Toggle snapshot mode**, from the command palette, freezes the whole screen as
it is. You can then select any text on it: over a program that uses the mouse,
in the sessions drawer or in the band. The session keeps running; you see what
it did meanwhile when you leave.

- Drag, or Alt and drag, to select, and right-click to copy. With nothing
  selected, a right-click copies the whole screen. Each row copies as a line
  of its own.
- Copying leaves the mode on. Type any key to leave: the key goes on to the
  session. Resizing the terminal, or another client taking control, ends the
  mode too.
- The mode always says it is on: the band reads `Snapshot` where it otherwise
  says `Controlling`, and wherever it cannot, ` Snapshot ` shows at the right
  end of the first row. That marker is never part of a copy.
- The wheel does nothing, and new notices wait until you leave. The bell still
  rings.

## Attention

A session **needs attention** when it is waiting for you. climon2 works this
out from the session's output. For example, a session that was busy printing
and has gone quiet for ten seconds needs attention: a build that finished, or
an agent waiting for an answer. Programs can also report their status to
climon2 directly. The
[session status specification](../behaviour/session-status.md) has the full
rules.

When a session starts needing attention, the monitor:

- shows a **toast**, a short notice in the bottom-right corner that names the
  session (`tui.toast.position` moves it);
- rings your terminal's bell, once per toast;
- counts it in [your terminal's title](#your-terminals-title);
- tells your terminal that something needs attention, through its own
  [OSC 7501 reports](../protocol/README.md#monitor-to-host-status-and-bell).
  Your terminal can use this to flag the window or tab.

`Ctrl+F` jumps to the session that most recently started
needing attention. That may not be the session the toast was about, if
another one came after it.

Attention is cleared when you go to the session on purpose: by switching to
it, jumping to it, or giving it the keys back from the sessions drawer or
list. Highlighting it, clicking a toast away, or just having the window in
focus does not clear it.

The line holds three toasts, counting the one on screen. If more arrive, one
toast says `More events occurred. Check sessions list` after them. Click a toast to
dismiss it.

The **Toggle bell** command turns the bell off or on, and saves the choice. It
does not change the toasts or the reports to your terminal.

## Copies

This section is about text that a *program* copies. To copy text yourself
with the mouse, see [Selecting and copying text](#selecting-and-copying-text).

When a program in a session copies text, it asks the terminal to put the
text on the clipboard. Agent CLIs such as Claude Code and Copilot CLI copy
this way, with an escape sequence called OSC 52. climon2 never lets a
session set your clipboard by itself. Instead the session keeps its last
copy, for as long as the session lives, and the monitor shows a toast
naming the session and the copy's size, never its text:
`Copilot: copied 1.2 KiB`.

`Ctrl+Y`, the Copy session clipboard command, fetches the copy from the
session you are viewing (or the row highlighted in the sessions drawer) and
writes it to your terminal's clipboard. The monitor keeps no copy itself:
it fetches the copy each time you press the key, and never before. It then
says how that went:

| The monitor says | What happened |
|---|---|
| `Sent to your terminal's clipboard` | The whole copy was written to your terminal. |
| `Sent to your terminal's clipboard. Check it: some terminals cut or drop a copy this large` | The same, for a copy over about 439 KiB. See the [terminals guide](terminals.md#large-copies). |
| `Fetching the copy…` | The copy has been arriving for a second. Wait, or press the key for another session to give up on this one. |
| `This session has no copy` | Nothing has been copied in the session. |
| `The copy went with the session` | The session has ended. A copy lasts only as long as its session. |
| `Cannot reach the session` | The monitor is not connected to the session just now. Try again when it is. |
| `The copy did not arrive` | The connection dropped part way. Nothing was written. Try again. |
| `Copy too large for this monitor (1228.8 KiB, limit 1024 KiB)` | The copy is larger than this monitor accepts. See below. |
| `Copy too large: more arrived than its size` | More arrived than the session said the copy holds. Nothing was written. |

Nothing is ever written in part. A newer copy from the same session
replaces the one before it. Sizes are shown in bytes below 1,024 and in KiB
above, whatever the size.

**The largest copy** is `monitor.limits.payload.clipboard_kib` in
[`config.toml`](configuration.md), in units of 1,024 bytes: 1024 by
default, which is 1 MiB, and at most 65536. It is read twice:

- **When a session starts**, by `c2 exec`. The session keeps no larger copy
  for the rest of its life. A program that copies more gets nothing kept:
  the toast says `copy too large to offer (over 1024 KiB)`, with the
  session's own limit, and the session's previous copy stays. Changing the
  setting affects only sessions started afterwards.
- **When a monitor starts**, as the largest copy that monitor fetches. For
  a larger one its toast says
  `copy too large for this monitor (1228.8 KiB, limit 1024 KiB)`, and
  `Ctrl+Y` says the same without fetching anything.

A monitor started after a copy was made shows no toast for it, and `Ctrl+Y`
still fetches it. A copy made while the monitor had lost its connection to
the session shows its toast when the connection is back.

The monitor cannot tell whether your terminal accepted the copy. Some
terminals need clipboard writes switched on first, and some cut or drop a
large one; the [terminals guide](terminals.md#clipboard-copies) lists them.
Plain `c2 exec` and `c2 attach` never pass a copy on, and no setting lets a
copy reach your terminal without the key.

A copy made inside a session on another machine, reached through a link,
is offered the same way, and its toast starts with the machine's chip
(` yak ` then `Alpha: copied 5 B`). The copy stays on that machine until you
press the key. This monitor's own limit applies to it.

## When things go wrong

If the monitor loses a session, that session's last output stays, under a tab
that says `Disconnected · Reconnecting... · read-only history` while it tries
again, waiting a little longer each time. It stops trying when
the session refuses for good or the config file is bad. It never resends
typing, requests or kills that may already have arrived. The monitor stays
open when there are no sessions, or all of them have finished.

When memory is short, a session's saved history shrinks, but its newest page
is always kept. The [operational limits](../behaviour/monitor/operational-limits.md)
set how much memory, time and work the monitor may use.

## Exiting

Prefix `X` exits. Ctrl+C is just a key, not a way out.
SIGINT, SIGTERM and SIGHUP also exit cleanly. On the way out, the monitor
leaves every session it was controlling running, cleans up, and puts your
terminal back as it was, as [detaching](commands.md#sessions) does.

| Status | Meaning |
| --- | --- |
| 0 | Exited with the Exit command, prefix `X`, and everything was cleaned up |
| 128 + signal | Exited on a signal, and everything was cleaned up |
| 2 | You gave it an argument |
| 125 | A bad setting, a lost terminal, a fatal error, or cleanup that failed or stalled |

A command failing in one session never changes the monitor's exit status.
Errors are printed only after your terminal is restored. The monitor logs to
the general log in the climon2 home, including the settings it used. It never
logs what you type.

## Tips

The first time you open the monitor, a toast tells you how to open the command
palette. After that, each start shares one tip, picked at random, until it has
shown you each one twice. The tips are:

- how to jump to a session that [needs attention](#attention);
- how to [name and colour](#names-colours-and-notes) a session;
- how [Snapshot mode](#snapshot-mode) helps you copy text;
- how to [link another machine](links.md) and see its sessions here;
- in VS Code's terminal, how to show on its tab
  [how many sessions need attention](#your-terminals-title).

A tip stays for 8 seconds. It goes sooner when you click it, or when you switch
to a session it lies over. A toast about a session takes its place at once. A
tip shows only when all of it fits, so on a narrow terminal you may not see the
longer ones.

To turn tips off:

```sh
c2 config set tui.show_tips false
```

## Your terminal's title

While the monitor runs, your terminal's title is `🔗 climon2`, followed by the
number of sessions that need attention when there are any: `🔗 climon2 (2)`.
A session's own title never goes there. When the monitor exits, your
terminal's earlier title comes back. A terminal that cannot save its title
keeps `🔗 climon2` until something else changes it. There is no setting for
this.

**In VS Code** a terminal's tab shows the name of the program in it, not its
title, unless you ask for the title. Add `${sequence}`, which is the title the
program gives, to `terminal.integrated.tabs.title` in VS Code's settings:

```json
"terminal.integrated.tabs.title": "${sequence}"
```

The tab then reads `🔗 climon2 (2)` while two sessions need attention. The
setting applies to every terminal in VS Code. Another program that never sets a
title may then leave its tab without one; `"${process} ${sequence}"` keeps the
program's name in front.
