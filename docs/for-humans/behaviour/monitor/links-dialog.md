# Monitor links dialog

**Agreed specification**, from
[Specify the links dialog and pairing in the redesigned TUI](https://github.com/jackgeek/climon2/issues/838),
part of the redesigned monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). The dialog's table, states, forms,
forgetting, store notice and sharing between monitors came first
([#512](https://github.com/jackgeek/climon2/issues/512),
[#709](https://github.com/jackgeek/climon2/issues/709)); the look, the relay
commands, the mouse rules and the link toasts are implemented on the redesign
branch ([#863](https://github.com/jackgeek/climon2/issues/863)), and the
links slot with the status drawer
([#855](https://github.com/jackgeek/climon2/issues/855)). The
[selector page](selector.md#links-dialog) describes how the monitor before
the redesign draws it. [Chrome](chrome.md)
defines chrome on and off, full panels and the status drawer's links slot;
[keys](keys.md) defines commands, modal elements and the command palette;
[toasts](toasts.md) defines the link toasts.

## Terms

A [relay](../../../../GLOSSARY.md#monitor-links) is a program on another
machine that offers that machine's sessions to this monitor over an encrypted
connection, a **link**. This monitor, in that role, is the
[hub monitor](../../../../GLOSSARY.md#monitor-links). The first time, the user
**pairs** the two: the relay shows a one-time **PIN** and the user types it
here; after that every monitor of the
[climon2 home](../../../../GLOSSARY.md#installation) **remembers** the relay
and links with it without a PIN. A session reached through a link is a
**remote session**, and its relay's name is its **machine**.

The **links dialog** lists every relay the home remembers and is where the
user pairs, edits, disconnects, reconnects and forgets them. Its **forms** ask
for what an action needs. The **relay commands** are the five commands that
act on the dialog's highlighted relay.

## Opening and closing

The command "Monitor links" (`links.open`, prefix `L`) opens the
dialog, unless a modal element is open. The dialog is a full panel
([what covers what](chrome.md#what-covers-what)) and modal: while it is open
the session is not [viewed](../../../../GLOSSARY.md#status-and-attention).
Escape closes it, back to what it covered; with `Ctrl+[` as the prefix on a
legacy host, a bare Escape is the prefix and cannot close it, as everywhere.
The attention jump closes it first, then jumps. Exit works.

## The look

The dialog is a centred box just below the status drawer or status
bar, like the [command palette](keys.md#command-palette), 80% of the host's
width and as tall as its content, up to the host's height minus 4; the table
scrolls beyond that. **Chrome on**, it has a rounded border in the selected
session's colour, or bright black without one, with ` links ` set into its
top border. **Chrome off**, it has no frame and sits on the drawer tint, as
the palette does.

```text
╭─ links ──────────────────────────────────────────────────────────────────╮
│ NAME       STATE       VERSION   ADDRESS               LAST LINKED       │
│ buildbox   Linked      0.9.0     10.0.0.7:7222         2026-12-11        │
│ yak        Link lost   0.9.0     yak.lan:7222          2026-12-10        │
│ ──────────────────────────────────────────────────────────────────────── │
│ Fingerprint 5f2c 91ab 0d3e 77c4 · paired 2026-11-30                       │
│ ──────────────────────────────────────────────────────────────────────── │
│ P Pair  D Disconnect  E Edit  Del Forget  Esc Close                       │
╰──────────────────────────────────────────────────────────────────────────╯
```

From the top:

1. **The table.** One row per relay: its name, its state, the release its
   relay named on its last link in this run (`-` until then), the address the
   monitor dials, and the day in UTC a monitor of the home last linked with
   it. The headings are bold, in the default foreground.
2. **The detail strip**, after a `─` separator: the highlighted relay's key
   fingerprint and pairing date and, while its link is down, the reason and
   what happens next, worded as the
   [selector's status strip](selector.md#selector) words them.
3. **The message line**, only while there is a message: a change the monitor
   refused, or the store notice ([below](#the-store-notice)).
4. **The key bar**, after a `─` separator, while key hints are on.

The separators use `tui.theme.drawer.separator`. Every name, address and
release is shown as inert text, cut with `…` at a cell-safe width.

**States.** The STATE column shows `Linked`, `Link lost`, `On hold`,
`Relay full`, `Upgrade`, `Disconnected`, `Pair again` or `Dialling`, with
the meanings of the [selector's labels](selector.md#selector). `Pair again`
marks a relay that no longer remembers this home, and shows in every monitor
of the home at once. Each state but `Linked` is drawn in its
[state's colour and style](../session-status.md#how-the-labels-are-drawn):
`Relay full` as ST-19 and `Pair again` as ST-20. `Linked` is in the default
foreground.

**The highlight.** Up, Down, PageUp, PageDown, Home and End move it,
without wrapping, and the table scrolls to keep it in view. The highlighted
row is reversed (`tui.theme.drawer.highlight`) across the box's width, except
its STATE, which keeps its state's style. With no relays the table says what a
relay is and how to get a PIN: run `c2 relay` on the other machine and press
`p` there.

**The key bar** lists the relay commands that apply to the
highlighted relay, each with its key in the dialog, then `Esc Close`. A
relay showing `Pair again` has `P Pair again` in place of `P Pair`. It is a
key hint, so `tui.show_key_hints` false hides it.

## Relay commands

The relay commands are in the command registry and the palette like
every [command](keys.md#every-key-that-works-everywhere-is-a-command), but
are available only while the links dialog is open; elsewhere the palette
shows them unavailable, with the reason `Open the links dialog first`. Their
default keys act only in the dialog, without the prefix, and never reach a
session.

| ID | Name | Default key in the dialog | Available when the highlighted relay |
|---|---|---|---|
| `links.pair` | Pair relay | `P` | is any relay, or there is none |
| `links.edit` | Edit relay | `E` | is any relay |
| `links.disconnect` | Disconnect relay | `D` | is dialled: neither `Disconnected` nor `Pair again` |
| `links.reconnect` | Reconnect relay | `R` | is `Disconnected` by its user, or waiting to be dialled again |
| `links.forget` | Forget relay | `Delete` | is any relay |

A relay command that does not apply is unavailable with its reason, and its
key does nothing. The command palette opens over the dialog, so they can run
from there too; run from it, a relay command acts on the relay highlighted
when the palette opened.

Disconnect and reconnect act at once, with no confirmation, and the
top of the screen does not change: a remote session's machine is already in
the [status drawer's label](chrome.md#the-status-drawer).

## Forms

A form replaces the table, the detail strip and the key bar inside
the dialog, keeping its border and its place. Its fields look like the
[annotations editor's](annotations.md#layout) (renamed by the
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)): a label in the default
foreground in a fixed column, then the field, with the terminal's cursor
shown in the focused field. Tab and Shift+Tab move between fields, Enter
submits and Escape returns to the table. The message line shows what the
monitor refused.

- **Pair** asks for the address that reaches the relay and its PIN, which
  shows as one `•` per character typed and is never drawn. A PIN that is not
  8 digits, hyphens and spaces ignored, or a missing address, is refused
  before anything is dialled. A failure names which of the three happened
  (unreachable, no invitation open, or the pairing failed), and the form
  stays filled to try again. For a relay showing `Pair again`, pair reuses
  its address and name and asks only for the PIN.
- **Naming.** After a new relay pairs, the form says
  `Paired. Suggested name: <name>.`, with the name the relay suggested, or
  `relay` when that is [`local` or empty](#the-names-a-relay-can-have). It
  shows the relay's key fingerprint, to compare with the relay's screen, and
  the suggested name in a name field that Enter keeps and typing changes.
  Meanwhile the relay is remembered under its suggested name, with the first
  free suffix (`buildbox-2`) when another relay has that name, and Escape
  keeps that one.
- **Edit** changes the name and the address in one form, with no PIN. A
  changed address is dialled at once while the relay waits to be dialled
  again. The form writes only the fields its user changed.

While a pairing runs, the form says so and every key is ignored
except the exit command: Escape, the jump and every other command do nothing
until it ends.

**Forget** asks first, in a confirmation over the dialog:
`Forget <relay>?`, saying that its link closes now if one is up, that its
sessions leave the list, and that linking with it again needs a new PIN, with
`[ Cancel ]` focused before `[ Forget ]`. Tab, Left and Right move the focus,
Enter acts on it and Escape cancels.

### The names a relay can have

A relay's name tells its sessions from this machine's, which the
[large sessions drawer](sessions-drawer.md) lists under the machine `local`.
So, by the
[owner decision on #1199](https://github.com/jackgeek/climon2/issues/1199), a
relay can have any name but these:

- **`local`**, in any letter case;
- **an empty name**;
- **a name another relay already has.**

A name is kept without control characters or surrounding spaces, and cut to 64
bytes. Whether it is `local` or empty is judged as it will be shown, so
characters that take no room on the screen, such as a zero-width space, don't
count: adding them to `local` does not make it another name, and a name made
only of them is empty.

**A name the user types** that a relay cannot have is refused, when naming and
when editing. The form says why and asks for another:

- `a relay cannot be named local: that name is this machine's`
- `a relay needs a name`
- `another relay is already named <name>`

The `--name` of `c2 monitor pair` and `c2 monitor edit` is refused in the same
words, and `pair` then dials nothing.

**A name the relay suggests** is never refused. When it is `local` or empty,
climon2 takes `relay` as the suggested name instead, with the usual suffix
(`relay-2`) when another relay has that.

## Mouse

A click on a relay's row highlights it. Every other click inside the
dialog or outside it, and the wheel, does nothing. A click on a toast still
dismisses it.

## The store notice

While the monitor cannot read the home's pairing store, the dialog's
message line says `relay changes not followed: <error>`, naming the file and
the error: at once for a store found damaged, and after five seconds of failed
looks for one that cannot be opened or read. The first good look clears it.
Outside the dialog it shows as a [link toast](toasts.md#link-toasts) and in
the status drawer's [links slot](chrome.md#the-links-slot). It is not a link
state, and the last good reading stays in use meanwhile.

## Every monitor of a home

Every monitor of a climon2 home has this dialog in full, with the
state of its own links ([#709](https://github.com/jackgeek/climon2/issues/709)).
A change made in another monitor's dialog, or by command, shows here within a
second, and each monitor applies it to its own link. Changes made at the same
moment are applied in the order they arrive. An edit, a disconnect or a
reconnect of a relay forgotten meanwhile is refused with `this relay is no
longer remembered`, and forgetting it again succeeds and says nothing.

## Acceptance

LNK-01 to LNK-10 in the
[acceptance matrix](acceptance.md#links-dialog-redesigned-interface), and the
TUI-facing rows of the
[monitor link acceptance criteria](../monitor-link/acceptance.md#sessions-drawer-and-links-dialog).
