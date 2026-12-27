# Monitor links dialog

**Agreed specification, implemented**, from
[Specify the links dialog and pairing in the redesigned TUI](https://github.com/jackgeek/climon2/issues/838),
part of the monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). The dialog's table, states, forms,
forgetting, store notice and sharing between monitors came first
([#512](https://github.com/jackgeek/climon2/issues/512),
[#709](https://github.com/jackgeek/climon2/issues/709)); the relay commands,
the mouse rules and the link toasts followed ([#863](https://github.com/jackgeek/climon2/issues/863)), and the
links slot
([#855](https://github.com/jackgeek/climon2/issues/855)).
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455)
amended the look, the buttons, the empty dialog, the mouse and the wheel, and
let the palette's relay commands open the dialog.
[Answer transport prompt](https://github.com/jackgeek/climon2/issues/2406)
added what a relay's transport plugin asks, and
[the transport chooser](https://github.com/jackgeek/climon2/issues/2405)
added the `Transport` field. The
[selector page](selector.md#links-dialog) describes how the monitor before
the redesign draws it. [Chrome](chrome.md)
defines chrome on and off, the [dialogs](chrome.md#dialogs) this one is
drawn as, the [band](chrome.md#the-band) and the links slot;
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
for what an action needs. The **relay commands** are the six commands that
act on the dialog's highlighted relay. A **button** is a bracketed command at
the foot of the dialog, a form or a confirmation, such as `[ Esc Close ]`,
that the keys can focus and press.

## Opening and closing

The command "Monitor links" (`links.open`) opens the dialog, unless a modal
element is open. Its default key is `Ctrl+L`, after the prefix in Prefixed
mode ([default keys](keys.md#default-keys)). A relay command chosen in the
palette also opens it ([below](#from-the-palette)). The dialog is a full
panel ([what covers what](chrome.md#what-covers-what)) and modal: while it is
open the session is not
[viewed](../../../../GLOSSARY.md#status-and-attention).
Escape, or the `[ Esc Close ]` button, closes it, back to what it covered;
with `Ctrl+[` as the prefix on a legacy host, a bare Escape is the prefix and
cannot close it, as everywhere. A click outside it closes it too, unless a
form is open ([Mouse](#mouse)). The attention jump closes it first, then
jumps. Exit works.

## The look

The dialog is drawn as every [dialog](chrome.md#dialogs) is: one gray rounded
line with ` links ` set into its top edge, never the session's colour,
centred, never over the band, and at most 92 cells wide; everything behind it
is darkened where the host allows. It is as tall as its content, up to the
host's height minus 4; the table scrolls beyond that, with a
[scroll bar](chrome.md#scroll-bars). **Chrome off**, it has no line, only the
bold heading `links` inside it, on the drawer tint.

```text
╭─ links ────────────────────────────────────────────────────────────────────╮
│ NAME       STATE       VERSION   ADDRESS               LAST LINKED         │
│ buildbox   Linked      0.9.0     10.0.0.7:7222         2026-12-11          │
│ yak        Link lost   0.9.0     yak.lan:7222          2026-12-10          │
├────────────────────────────────────────────────────────────────────────────┤
│ Fingerprint 5f2c 91ab 0d3e 77c4 · paired 2026-11-30                        │
├────────────────────────────────────────────────────────────────────────────┤
│ [ P Pair ] [ E Edit ] [ D Disconnect ] [ Del Forget ] [ Esc Close ]        │
╰────────────────────────────────────────────────────────────────────────────╯
```

From the top:

1. **The table.** One row per relay: its name, its state, the release its
   relay named on its last link in this run (`-` until then), the address the
   monitor dials, and the day in UTC a monitor of the home last linked with
   it. The headings are bold, in the default foreground.
2. **The detail strip**, after a rule: the highlighted relay's key
   fingerprint and pairing date; its transport line when its record names a
   transport plugin ([below](#the-transport-line)); and, while its link is
   down, the reason and what happens next, worded as the
   [selector's status strip](selector.md#selector) words them.
3. **The message line**, only while there is a message: a change the monitor
   refused, or the store notice ([below](#the-store-notice)).
4. **The buttons**, after a rule ([below](#buttons)).

The rules inside join the dialog's line. Every name, address and release is
shown as inert text, cut with `…` at a cell-safe width. The table keeps its
order, which the links slot follows (LNK-07).

**States.** The STATE column shows `Linked`, `Link lost`, `On hold`,
`Relay full`, `Upgrade`, `Disconnected`, `Pair again`, `No transport` or
`Dialling`, with
the meanings of the [selector's labels](selector.md#selector). `Pair again`
marks a relay that no longer remembers this home, and shows in every monitor
of the home at once. `No transport` marks a relay that is not dialled because
only its transport plugin could use its address, and the plugin is not loaded
([below](#a-relay-that-needs-its-transport)). Each state but `Linked` is drawn in its
[state's colour and style](../session-status.md#how-the-labels-are-drawn):
`Relay full` as ST-19, `Pair again` as ST-20 and `No transport` as ST-21.
`Linked` is in the default
foreground.

**The highlight.** Up, Down, PageUp, PageDown, Home and End move it,
without wrapping, and the table scrolls to keep it in view. They move it
wherever the focus is, a button included. The highlighted row takes the
highlight (`tui.theme.drawer.highlight`) across the dialog's width: brightened
where the host allows, as in the [sessions drawer](sessions-drawer.md), and
reversed otherwise, except its STATE, which keeps its state's style.

**With no relays** the table's place says what a relay is and how to get a
PIN, with the Pair button below it:

> A relay is a program on another machine that offers that machine's sessions
> to this monitor. Run `c2 relay` on the other machine and press `p` there to
> get a PIN.

### The transport line

A relay whose record names a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts) has
one more line in the detail strip, in the default foreground with no state
colour. Its form is
`Transport <name> · <state>: <reason> · <ending>`:

```text
Transport tailscale · Up · linked through 100.101.102.103:7222
Transport tailscale · Retrying: the program it drives is missing or too old
Transport mytunnel · Not loaded: its metadata file is missing · dialling the stored address
```

- **The state** is `Starting`, `Sign-in needed`, `Up`, `Retrying`, `Failed`,
  `Not loaded` or `Restarting`, as this monitor's own process of the plugin
  stands. A plugin that nothing in this monitor needs shows no state.
- **The reason** is climon2's own sentence, then the plugin's words, if it
  sent any, as `; the plugin says "<its message>"`: always in quotes,
  without control characters, and at most 500 characters.
- **The ending**, while the relay is linked, is `linked through <host>:<port>`
  for an address the plugin gave, or `linked through the stored address` when
  it gave none. It goes when the link ends, and the pairing store never holds
  it. While a relay is dialled at its stored address because the plugin is
  not loaded, the ending is `dialling the stored address`.
- **While the plugin asks its user something**, the line ends with
  ` · S answers its question`, with the key the user has for
  [Answer transport prompt](#what-a-transport-plugin-asks). With key hints
  off, or no key for the command, it ends with ` · it asks a question`. The
  rest of the line is cut to leave this whole.
- **Too long for its row**, the line is cut in the reason and keeps its
  ending. `c2 monitor list --json` gives the whole reason.

### A relay that needs its transport

A stored address is either a host and a port, which climon2 can dial, or a
**transport address**: 1 to 255 printable ASCII characters without spaces,
which means something only to the relay's plugin. climon2 checks that form,
hands the address to the plugin, and never dials it. A host is any name the
machine's resolver might know, so `build_box:7222` can be dialled.

While the plugin is not loaded, a relay with a transport address shows
`No transport`, and nothing is dialled. The reason names the plugin and says
why it is not loaded, in the detail strip and, after `○ <relay>: `, in the
selector's status strip:

```text
needs transport mytunnel: not installed; checking again every minute
```

The monitor looks at the plugin's files again every minute, and at once on
Reconnect. Once the plugin is installed, or the permission it was refused for
is fixed, it starts and the relay is dialled, with no monitor restart and no
new pairing. In every other case the relay's ordinary state stands. A relay
whose stored address can be dialled is dialled there, and its plugin is looked
at again only on Reconnect. One whose plugin is loaded but gave no address
shows `Link lost` and is tried again after the backoff.

### Buttons

The buttons are always shown, whether key hints are on or off. There is one
for each relay command that applies to the highlighted relay, in the
[relay commands](#relay-commands) table's order, then `[ Esc Close ]`. While
`tui.show_key_hints` is on, each button shows its key in the dialog before its
name (`[ P Pair ]`); while it is off, the name alone (`[ Pair ]`). A relay
showing `Pair again` has `[ P Pair again ]` in place of `[ P Pair ]`. With no
relays the buttons are `[ P Pair ] [ Esc Close ]`.

The Delete key is shown as `Del`, on macOS too, so that every button of a relay
waiting to be redialled keeps its key letter. When that relay's plugin asks
something too, the six buttons do not fit with their keys, and are shown
without.

Tab and Shift+Tab walk the table, then each button. Left and Right move
between buttons, and Space or Enter presses the focused one. The focused
button is bold on the highlight's fill. A relay command's key still works
wherever the focus is.

The dialog opens with the focus on the table. The focus stays on its command
while the buttons change with the highlighted relay, and moves to
`[ Esc Close ]` when that command's button goes. A link can change at any
moment, so once the focus has moved that way, or the highlighted relay is
gone, Space, Enter and a click press nothing until the screen has shown it. A
relay command's key waits in the same way: it never acts on a relay the screen
has not yet shown highlighted, unless the user's own key or wheel moved the
highlight there.
After a form or the Forget confirmation closes, the focus is
back on the button that opened it.

A row of buttons too wide for the dialog drops the key letters first, then
whole buttons from its end, but never the focused one; the keys of the buttons
it drops still work. On a host too short for the whole dialog the buttons
stay, and what is between the table and them goes first.

## Relay commands

The relay commands are in the command registry and the palette like
every [command](keys.md#every-key-that-works-everywhere-is-a-command). Their
default keys act only in the dialog, without the prefix, and never reach a
session.

| ID | Name | Default key in the dialog | Available when the highlighted relay |
|---|---|---|---|
| `links.pair` | Pair relay | `P` | is any relay, or there is none |
| `links.edit` | Edit relay | `E` | is any relay |
| `links.disconnect` | Disconnect relay | `D` | is dialled: neither `Disconnected` nor `Pair again` |
| `links.reconnect` | Reconnect relay | `R` | is `Disconnected` by its user, or waiting to be dialled again |
| `links.answer` | Answer transport prompt | `S` | is reached through a transport plugin that asks its user something |
| `links.forget` | Forget relay | `Delete` | is any relay |

While the dialog is open, a relay command that does not apply is unavailable
with its reason, it has no button, and its key does nothing. The command
palette opens over the dialog, so they can run from there too; run from it, a
relay command acts on the relay highlighted when the palette opened.

The button of Answer transport prompt is `[ S Answer ]`. Unavailable, the
command says `No transport prompt is waiting`.

Disconnect and reconnect act at once, with no confirmation, and the
top of the screen does not change: the
[links slot](chrome.md#the-links-slot) already names the selected session's
machine.

### From the palette

While the dialog is closed, the palette shows the relay commands as
available, each with its key in the dialog (`P in the dialog`). Choosing one
opens the dialog:

- **Pair** opens it on the Pair form for a new relay, which asks for an
  address, whatever relay the dialog would highlight.
- **Edit, Disconnect, Reconnect, Answer and Forget** open it with the focus on that
  command's button. Up and Down choose the relay, and the focus stays on the
  command as the buttons change with the highlighted relay's state. When the
  button disappears, the focus moves to `[ Esc Close ]`. Space or Enter then
  runs the command on the highlighted relay.

Choosing a command only opens the dialog: nothing runs on a relay until the
screen has shown it highlighted and the user has pressed the button, as
[Buttons](#buttons) says. Forget still asks first, with the focus on Cancel.
When the highlighted relay has no button for the command as the dialog opens,
or no relay is remembered, the focus is on `[ Esc Close ]`.

## Forms

A form replaces the table, the detail strip and the buttons inside
the dialog, keeping its line and its place. Its fields look like the
[annotations editor's](annotations.md#layout) (renamed by the
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)): a label in the default
foreground in a fixed column, then the field, with the terminal's cursor
shown in the focused field. An empty field shows an italic
[placeholder](../../../../GLOSSARY.md#attachment-and-control) inside its brackets:
`host:port` for the address and `8 digits` for the PIN. The message line shows
what the monitor refused.

Each form ends with its own buttons:

| Form | Buttons |
|---|---|
| Pair | `[ Cancel ] [ Pair ]` |
| Edit | `[ Cancel ] [ Save ]` |
| Naming | `[ Keep name ]` |

Tab and Shift+Tab walk the fields, then the buttons. Left and Right move
between buttons, and Space or Enter presses the focused one. Enter in a field
still does the form's default: it submits the Pair and Edit forms and keeps
the name in the naming form. `[ Cancel ]` and Escape return to the table.

- **Pair** asks for the address that reaches the relay, the
  [transport](#the-transport-chooser) to reach it through and its PIN, which
  shows as one `•` per character typed and is never drawn. A PIN that is not 8
  digits, hyphens and spaces ignored, or a missing address, is refused before
  anything is dialled. A failure names which of the three happened
  (unreachable, no invitation open, or the pairing failed), on as many lines
  as it takes, and the form stays filled to try again. For a relay showing
  `Pair again`, pair reuses its address, name and transport and asks only for
  the PIN.
- **Naming.** After a new relay pairs, the form says
  `Paired. Suggested name: <name>.`, with the name the relay suggested, or
  `relay` when that is [`local` or empty](#the-names-a-relay-can-have). It
  shows the relay's key fingerprint, to compare with the relay's screen, and
  the suggested name in a name field that `[ Keep name ]` and Enter keep and
  typing changes. Meanwhile the relay is remembered under its suggested name,
  with the first free suffix (`buildbox-2`) when another relay has that name,
  and Escape keeps that one.
- **Edit** changes the name, the address and the
  [transport](#the-transport-chooser) in one form, with no PIN. A changed
  address or transport is dialled at once while the relay waits to be dialled
  again. The form writes only the fields its user changed.

### The transport chooser

The `Transport` field of the Pair and Edit forms chooses the
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts) the
relay is reached through. It shows one choice at a time, between two arrows:

```text
Address    [ my-pc.tail1234.ts.net:7222                                  ]
Transport  ‹ tailscale ›
PIN        [ ••••••••                                                    ]
```

- **The choices** are `none`, then the names in the order of `c2 plugin list`.
  A plugin that cannot find the way to a relay is left out. One that cannot
  load is listed dimmed, with climon2's own reason and never the plugin's
  words: `mytunnel (its metadata file is missing)`.
- **Keys.** While the field has the focus, Left and Right step through the
  choices without wrapping, and a letter goes to the next name that starts
  with it. Tab, Shift+Tab, Up and Down leave the field and Enter submits the
  form, as in every field.
- **Mouse.** A click on `‹` or `›` steps too, and leaves the focus where it is.
- **A plugin that cannot load** can be stepped over but not chosen. Submitting
  the form on one is refused with `transport <name> not loaded: <reason>`.
- **Pair** starts on `none`. **Edit** opens on the name in the relay's record,
  even one that cannot load, such as `devtunnel (not installed)`. It keeps that
  name unless the user moves the choice. Once moved away from, a name that is
  not listed is offered no more.

Listing the plugins starts none of them. The monitor looks for them each time
the dialog or one of these forms opens, without making the interface wait; an
open form lists them as soon as they are found. If the `plugins` folder cannot
be read, the form says why.

A pairing with a transport chosen asks this monitor's own process of that
plugin where the relay is and dials there. The plugin is never given the PIN.
One that is not loaded is looked at again first, so a plugin installed or
mended since is found without a restart of the monitor. A plugin that is not
ready is waited for, at most 30 seconds. With a plugin that gives no address,
the typed address is dialled if it is a host and a port. If the pairing then
fails, the form says first what was wrong with the plugin, in the words of
`c2 monitor pair`.

### While a pairing runs

While a pairing runs, the form says so and every key is ignored
except the exit command: Escape, the jump and every other command do nothing
until it ends. There is one exception, for a pairing that waits on its user.

**The plugin asks something.** While the pairing waits on a
[prompt](#what-a-transport-plugin-asks) of the transport plugin it goes
through, the form has one more line, in the words of a relay's transport line:

```text
Pairing with the relay at my-pc.tail1234.ts.net:7222...
Transport tailscale · S answers its question
```

- The key of Answer transport prompt, or a click on that line, opens the
  prompt's box over the form. Nothing opens it by itself. With key hints off,
  or no key for the command, the line ends with `it asks a question`.
- Escape in the form gives the pairing up: nothing is dialled, the plugin is
  told that its path is not needed, and the form stays filled to try again.
- Every other key still waits.

The pairing waits as long as the prompt does. Once the user has answered or
dismissed it, the plugin is asked again where the relay is, and has 30 seconds
again if it is not ready. Escape in the box answers that the user cancelled:
the pairing then dials the typed address if it is a host and a port, and
otherwise ends with the reason. The PIN is used only once the relay is dialled,
so if it has expired by then, the form shows the relay's refusal.

**Forget** asks first, in a confirmation over the dialog, drawn as every
[dialog](chrome.md#dialogs) is: `Forget <relay>?`, saying that its link closes
now if one is up, that its sessions leave the list, and that linking with it
again needs a new PIN, and ending with `[ Cancel ] [ Forget ]`, `[ Cancel ]`
focused. Tab, Shift+Tab, Left and Right move the focus, and Space or Enter
presses the focused button. Escape, and a click outside the confirmation,
cancel.

### The names a relay can have

A relay's name tells its sessions from this machine's, which the
[links slot](chrome.md#the-links-slot) names `local`.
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

## What a transport plugin asks

A relay's transport plugin may need its user, most often to sign in to the
service it works with. It then sends a **prompt**: a message to read, with a
web address and a code if it has them, or a question to answer in one line. A
prompt waits as long as it takes. It never opens by itself and never takes a
key typed elsewhere: only Answer transport prompt, or a click on the line that
offers it in the pairing form, opens it. One plugin may
serve several relays; its prompt is then offered for each of them and is
answered once.

The prompt opens in a box over the dialog, titled with the plugin's name:

```text
╭─ transport tailscale ──────────────────────────────────────────────────────╮
│ From the transport plugin tailscale, not from climon2:                     │
│ Sign in to Tailscale at this address to connect this machine to your       │
│ tailnet.                                                                   │
│ Open  https://login.tailscale.com/a/1a2b3c4d5e6f                           │
│                                                                            │
│ Enter Done  C Copy address  Esc Cancel                                     │
╰────────────────────────────────────────────────────────────────────────────╯
```

- **The first line** is climon2's and always there. Below it are the plugin's
  words, as plain text. When they do not fit, Up and Down scroll them under
  that line. A host with no room for the line and one row of the words shows
  none of the prompt, only `Enlarge the terminal`, and takes only Escape.
- **A message** has its address after `Open` and its code after `Code`. Enter
  dismisses it. `C` copies the address, as
  [every copy](text-selection.md) goes to the clipboard, and leaves the box
  open. climon2 opens no browser and draws no QR code.
- **A question** has the answer after `Answer`. If the plugin wants it hidden,
  each character shows as `•`. Enter sends it and Backspace takes back a
  character. Pasted text is only ever text: a line break in it is left out and
  sends nothing. An answer has at most 4,096 characters.
- **Escape** answers that the user cancelled, and closes the box.
- **Mouse.** A click or the wheel does nothing while the box is open, so a
  click outside does not cancel the prompt.

Nothing typed counts until the screen has shown the box, and after it closes
no relay command runs until the screen has shown the dialog again.

**A prompt that goes.** The plugin can take its prompt back, as it does once
its user has signed in, and it ends with its plugin. A message then closes,
and the dialog's message line says `transport <name> no longer needs an
answer`. A question is emptied and says `The plugin no longer asks this. What
you typed is gone.` until Enter or Escape closes it. What was typed never
goes to another prompt.

A pairing that waits on a prompt has it offered in its
[form](#while-a-pairing-runs), in the same box.

**The answer** goes to the plugin that asked, and climon2 puts it in no log
and no file. Closing the dialog in another way, such as the attention jump,
or running another relay command, drops what was typed and leaves the prompt
waiting.

## Mouse

- A click on a relay's row highlights it.
- A click on a button presses it.
- A click outside the dialog closes it and does nothing else. A form stays
  open, and a click outside the Forget confirmation is Cancel.
- A click on a toast still dismisses it. Every other click inside the dialog
  does nothing.

**The wheel.** Each notch anywhere over the dialog moves the highlight one
row, as Up and Down do, and the buttons follow the highlighted relay. It stops
at the ends, never wraps, and scrolls the table only to keep the highlight in
sight. It never presses or focuses a button. The wheel does nothing while a
form or a plugin's prompt is open, over the Forget confirmation, or over the darkened backdrop,
where it does not close the dialog either.

## The store notice

While the monitor cannot read the home's pairing store, the dialog's
message line says `relay changes not followed: <error>`, naming the file and
the error: at once for a store found damaged, and after five seconds of failed
looks for one that cannot be opened or read. The first good look clears it.
Outside the dialog it shows as a [link toast](toasts.md#link-toasts) and in
the band's [links slot](chrome.md#the-links-slot). It is not a link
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
