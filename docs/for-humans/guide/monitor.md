# The monitor

How to use the monitor: switching between sessions, finding the ones that
need you, and what it does when things go wrong.

## Opening it

`c2 monitor`, or `c2 m`, opens the monitor. It finds every live session on its
own, and keeps finding new ones while it runs. Bare, it takes no
arguments to start (an unknown word or flag is a usage error, status 2), and
needs a terminal on stdin and stdout. Its [verbs](links.md#the-c2-monitor-commands)
manage the relays it links with. It always runs the monitor from the newest installed version.

The monitor watches each session through a **passive** connection: it gets
the session's output and status without attaching to it. It uses its own
full screen, with a status row along the top. While there are no sessions, it
shows:

```text
No session selected
                         No sessions to show.
                     Press Ctrl+] then x to exit.
```

Before it touches your terminal, it reads `config.toml` once: your
`client.escape_prefix` and `client.take_control_key` settings (or their
defaults) and the `monitor` section. See [configuration](configuration.md).
A bad setting is reported, with status 125, before your
terminal changes. Editing the file while the monitor runs has no effect.

## Keys

Each of these is pressed after the escape prefix (Ctrl+] by default), in
lowercase:

| Key | Action |
| --- | --- |
| `s` | Open the session list (the **selector**) |
| `j` | Jump to the session that most recently started needing attention |
| `l` | Open the links dialog (see [Sessions on other machines](links.md#the-links-dialog)) |
| `c` | Send the session's last copy to your clipboard (see [Copies](#copies)) |
| `?` | Show the keys |
| `x` | Exit the monitor |

Every other key goes to the session you are viewing. An uppercase `J` is just
a `J`. Pasted text is never treated as a key, so pasting the prefix and `x`
does not exit, and a paste cancels a prefix you have started.

When you view a session, the monitor takes control of it: what you type goes to
that session, and the session takes the size of your terminal. A `null`
take-control key is fine here, because picking a session in the selector takes
control.

## When the monitor does not control a session

Only one client controls a session at a time, and the last one to ask wins.
If you attach to a session from another terminal while the monitor shows it,
that terminal takes control. The monitor's status row then says
`Not controlling`, and in place of the session the monitor shows only the
same [take control screen](commands.md#sessions) that `c2 attach` shows:

```text
                 This session is being viewed elsewhere.
                      Press Ctrl+T to take control
```

The monitor can also show a connected session that it has not taken control
of on its current connection to that session. Unless the monitor knows that
another terminal took the session, the status row says `Not controlling`, and
the take control screen says only that the monitor does not control it:

```text
                  This session is not controlled here.
                      Press Ctrl+T to take control
```

For example, the monitor shows this take control screen for:

- a session you picked in the selector while it was still starting, once it
  has started;
- a session that was unavailable, once the monitor connects to it on a later
  try;
- a session that was waiting for resources, once the monitor has room for it;
- the session the monitor shows next after you delete one, or after one is
  killed;
- a session the monitor reconnects to after losing its connection.

A new connection does not tell the monitor who controls the session, so
another terminal may control it even though the take control screen does not say so.

In both cases, the second line names your `client.take_control_key`.
Pressing that key takes control, and the session's screen shows. The monitor
never takes control by itself, and nothing else you type reaches the session
until it does. With `tui.show_key_hints` false, only the first line
shows. Picking the
session again in the selector also takes control.

## The session list

The selector lists every session with its status on the left and its title
(or its command, if it has no title) on the right. Sessions that need
attention come first. While the monitor remembers a relay, a machine column
sits between them: blank for this machine's sessions, and the relay's name on
a reversed patch, a chip, for a session on another machine (see
[Sessions on other machines](links.md#what-the-monitor-shows)).

| Key | Action |
| --- | --- |
| Type or paste | Search by status, machine and title |
| Left, Right, Home, End, Backspace | Edit the search |
| Up, Down, PageUp, PageDown | Move the highlight |
| Enter | Switch to the highlighted session |
| Esc | Cancel |
| Del | Delete the highlighted session |
| Click a row | Highlight it |
| Click outside | Cancel |
| Wheel | Scroll the list |

On macOS, Delete is shown as `Del (fn+⌫)`. Search is forgiving: the letters you
type must appear in order, but not next to each other. `bld` finds `Build`,
and `rgb` finds a `Running` session titled `Build`. The session you were
viewing keeps updating behind the list.

You can still view sessions that have disconnected or finished. Their history
is read-only.

**Deleting a session.** Del asks you to confirm, with Cancel as the default.
The confirmation is tied to that exact session, so it cannot hit a different
one. The session is ended, and it leaves the list once it has truly ended and
the monitor has cleaned up. It stays hidden only until the monitor exits.
The monitor does not switch you to another session in its place.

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
  session and the keys to jump to it (`Ctrl+] then j` by default);
- rings your terminal's bell, once per toast;
- tells your terminal that something needs attention, through its own
  [OSC 7501 reports](../protocol/README.md#monitor-to-host-status-and-bell).
  Your terminal can use this to flag the window or tab.

The escape prefix then `j` jumps to the session that most recently started
needing attention. That may not be the session the toast was about, if
another one came after it.

Attention is cleared when you go to the session on purpose: by picking it,
jumping to it, or closing the session list back to it. Highlighting it,
clicking a toast away, or just having the window in focus does not clear it.

The line holds three toasts, counting the one on screen. If more arrive, one
toast says `More events occurred. Check sessions list` after them. Click a toast to
dismiss it.

`bell = false` in the preferences file below turns off the bell, but not the
toasts or the reports to your terminal. `tui.show_key_hints` false removes
the key hints from toasts and the rest of the screen.

## Copies

When a program in a session copies text, it asks the terminal to put the
text on the clipboard. Agent CLIs such as Claude Code and Copilot CLI copy
this way, with an escape sequence called OSC 52. climon2 never lets a
session set your clipboard by itself. Instead the session keeps its last
copy, for as long as the session lives, and the monitor shows a toast
naming the session and the copy's size, never its text:
`Copilot: copied 1.2 KiB`.

`Ctrl+Y`, the Copy session clipboard command, fetches the copy from the
session you are viewing (or the one highlighted in the session list) and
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

## The key introduction

Until you turn it off, the monitor starts by showing its keys, using your
escape prefix and your take-control key (the line is left out when that key is
`null`):

```text
┌ Keys ─────────────────────────────────────────────────────────┐
│ Ctrl+] then x  Exit the monitor                               │
│ Ctrl+] then s  Open the session list                          │
│ Ctrl+] then j  Jump to the session that needs attention       │
│ Ctrl+] then l  Open the links dialog                          │
│ Ctrl+] then c  Send the session's last copy to your clipboard │
│ Ctrl+] then ?  Show this dialog                               │
│ Ctrl+T  Take control of the session                           │
│                                                               │
│ In the session list:                                          │
│ Type or paste  Search by status, machine and title            │
│ Left, Right, Home, End, Backspace  Edit the search            │
│ Up, Down, PageUp, PageDown  Move the highlight                │
│ Enter  Select the highlighted session                         │
│ Esc  Cancel                                                   │
│ Del  Delete the highlighted session                           │
│ Click a row  Highlight it                                     │
│ Click outside  Cancel                                         │
│ Wheel  Scroll the list                                        │
│                                                               │
│ In the links dialog:                                          │
│ p Pair  d Disconnect  r Reconnect                             │
│ e Edit  Del Forget  Esc Close                                 │
│                                                               │
│ [ ] Don't show again (Space)                                  │
│                                                               │
│ Continue (Enter)                                              │
└───────────────────────────────────────────────────────────────┘
```

- On a terminal too short to show it whole, the blank lines between its groups
  are left out.
- Enter closes it.
- Space ticks **Don't show again**, or unticks it, and saves your choice at
  once. While it is ticked, the monitor starts without the dialog. It also
  starts without it while `tui.show_key_hints` is false.
- The escape prefix then `?` always opens it again, as help. If you open help
  over the session list, closing it takes you back to your search.
- The dialog ignores every other key and any paste. The escape prefix then `x`
  still exits, and the escape prefix then `j` closes it and jumps.
- Pressing the escape prefix twice sends that key to the dialog. So with
  `Ctrl+M` (Enter) as the prefix, Enter Enter continues.
- A bare Escape closes it, unless `Ctrl+[` is your prefix. Then Escape is the
  prefix, so it cannot.

Your choice is saved in `<climon2 home>/monitor-preferences.toml`, apart from
`config.toml`, as `first_run_hint_shown = true`. The monitor writes it only
when you change the box: it writes a new file that only you can read, then
renames it over the old one, keeping your comments and anything it does not
know. If the file cannot be read or is broken, the monitor uses the defaults
and the dialog opens and says why. If saving fails, the dialog says so under
the box, and your choice still holds until you exit. With key hints off, the
empty screen shows these messages instead.

## When things go wrong

If the monitor loses a session, that session's last output stays, labelled
`Disconnected · Reconnecting... · read-only history` while it tries
again, waiting a little longer each time. It stops trying when
the session refuses for good or the config file is bad. It never resends
typing, requests or kills that may already have arrived. The monitor stays
open when there are no sessions, or all of them have finished.

When memory is short, a session's saved history shrinks, but its newest page
is always kept. The [operational limits](../behaviour/monitor/operational-limits.md)
set how much memory, time and work the monitor may use.

## Exiting

The escape prefix then `x` exits. Ctrl+C is just a key, not a way out.
SIGINT, SIGTERM and SIGHUP also exit cleanly. On the way out, the monitor
leaves every session it was controlling running, cleans up, and puts your
terminal back as it was, as [detaching](commands.md#sessions) does.

## Your terminal's title

While the monitor runs, your terminal's title is `🔗 climon2`, followed by the
number of sessions that need attention when there are any: `🔗 climon2 (2)`.
A session's own title never goes there. When the monitor exits, your
terminal's earlier title comes back. A terminal that cannot save its title
keeps `🔗 climon2` until something else changes it. There is no setting for
this.

| Status | Meaning |
| --- | --- |
| 0 | Exited with the escape prefix then `x`, and everything was cleaned up |
| 128 + signal | Exited on a signal, and everything was cleaned up |
| 2 | You gave it an argument |
| 125 | A bad setting, a lost terminal, a fatal error, or cleanup that failed or stalled |

A command failing in one session never changes the monitor's exit status.
Errors are printed only after your terminal is restored. The monitor logs to
the general log in the climon2 home, including the settings it used. It never
logs what you type.
