# Monitor commands, key modes, the palette and key bindings

**Agreed specification, implemented**, from
[Specify commands, key modes, the palette and the key bindings screen](https://github.com/jackgeek/climon2/issues/611),
part of the monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md); the full command table, default keys
and binding vocabulary are in its [keyboard design](../../../tui/keyboard.md).
It replaces the [selector's key introduction](selector.md#key-introduction-and-help)
and amends INP-01. [Chrome](chrome.md) defines the band, the key mode
and dialogs; the [sessions drawer](sessions-drawer.md) defines the
highlighted row. The
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)
renamed the annotations drawer the [annotations editor](annotations.md).
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455)
amended it: one default key a command, areas and prefix `Tab`, a search on
the key bindings screen, relay commands that open the links dialog from the
palette, and a cue for keys that go nowhere.

## Terms

The **prefix** is the
[client escape prefix](../../../../GLOSSARY.md#attachment-and-control),
`Ctrl+]` by default, shown as `Ctrl+5`. A **command** is anything the monitor
can do, with a stable ID, a name, a group that the palette and the key
bindings screen list it under, one default key, and up to two keys once the
user changes them. A **prefix command** is one whose key is pressed only
after the prefix, such as a plain character. The **command palette** lists
every command and runs the one chosen. The **key bindings screen** lists every
command's keys and lets the user change them. The **dialogs** are the palette,
the sessions list (the large sessions drawer), the key bindings screen, the
links dialog and confirmations; [chrome](chrome.md#dialogs) draws them all
alike. A **modal** element takes every key and click while it is open: each
dialog, and the annotations editor while it holds the keys, though the editor
is also an [area](#areas-and-tab), so the focus commands still move the keys
out of it.

## Every key that works everywhere is a command

Every key that works everywhere runs a command, and every command is in the
palette: no such key exists without a command. Keys that work only in one
place, such as a drawer's keys or the key bindings screen's, are not commands.
A few commands have keys that act only inside one element: Revert field
in the annotations editor, the
[links dialog's relay commands](links-dialog.md#relay-commands), and Take
control on the
[take control screen](../../../../GLOSSARY.md#attachment-and-control), the
screen a monitor shows for a session it does not control. They are commands
all the same, in the palette. Take control elsewhere is unavailable with the
reason `Only on the take control screen`. The command table is in the
[keyboard design](../../../tui/keyboard.md#commands-and-default-keys).

### Focus, collapse, copy and snapshot

These commands were added with the web view's look. The two focus commands are
in [Areas and Tab](#areas-and-tab). A
[text selection](../../../../GLOSSARY.md#restoration-and-presentation) is text the user marks with
the mouse to copy, and [Snapshot mode](../../../../GLOSSARY.md#restoration-and-presentation) freezes
the whole screen so that anything on it can be selected; both are specified in
[text selection](text-selection.md).

| ID | Name | Group | Default key | Available |
|---|---|---|---|---|
| `focus.next` | Focus next area | Screen | prefix `Tab`, fixed | Always |
| `focus.previous` | Focus previous area | Screen | prefix `Shift+Tab`, fixed | Always |
| `sessions.collapse` | Toggle collapsed sessions drawer | Sessions | None | Always |
| `selection.copy` | Copy selection | Session | None | While there is a text selection, or in Snapshot mode; otherwise `No text selected` |
| `session.snapshot` | Toggle snapshot mode | Session | None | Always |

Toggle collapsed sessions drawer is in the
[sessions drawer](sessions-drawer.md#the-collapsed-drawer), and Copy selection
and Toggle snapshot mode in [copying](text-selection.md#copying) and
[Snapshot mode](text-selection.md#snapshot-mode). Under a modal element their
keys act as [any other command's](#commands-while-a-modal-element-is-open).

## The same keys in a browser

The [web view](../../../../GLOSSARY.md#web-monitor) uses the same commands
and default keys, so the defaults are chosen for an ordinary browser tab. The
monitor library holds what the two share: every command, its ID, name, group
and reasons for being unavailable, the default key table, and the refusals of
`Tab` and `Shift+Tab`. The terminal interface holds only what it draws and how
it reads the mouse.

A default `Ctrl` key is one
of `Ctrl+B`, `E`, `F`, `G`, `K`, `L`, `O`, `P`, `R`, `S`, `U`, `Y`, `Ctrl+]`,
`Ctrl+^` and `Ctrl+_`: each reaches a page in a browser tab, and a terminal
sends each as a byte no other key sends, even without the
[kitty keyboard protocol](../../protocol/TERMS.md#kitty-keyboard-protocol).
The other defaults use `Alt` with an arrow, or the prefix and then a key. No
default uses Cmd or Super.

## Showing the prefix

`]` needs AltGr on many keyboard layouts, and `Ctrl+5` sends the same byte as
`Ctrl+]`. So wherever the monitor shows the prefix (the palette hint, the
palette, the key bindings screen, toasts and notices) it names `Ctrl+]` as
`Ctrl+5`, `Ctrl+^` as `Ctrl+6` and `Ctrl+_` as `Ctrl+7`. Settings accept
either spelling as the same key.

## Routing a key

While the session has the keys:

| Key | Direct mode (default) | Prefixed mode |
|---|---|---|
| A Ctrl or Alt key bound to a command | Runs the command | Goes to the session |
| Prefix, then that key | Sends only the key to the session | Runs the command |
| Prefix, then a prefix command's key | Runs the command | Runs the command |
| Prefix, then `Tab` or `Shift+Tab` | Focus next area, or Focus previous area | The same |
| Prefix, then a key bound to nothing | Sends the prefix, then the key, to a session that takes input; otherwise [`No command on`](#dropped-keys) | The same |
| Prefix, then the prefix | Sends one prefix | The same |
| Any other key | Goes to the session, or [flashes](#dropped-keys) where it cannot | The same |

While the sessions drawer, the annotations editor or a dialog has the keys,
that element takes every key not bound to a command. While the drawer or a
dialog has them, the prefix then a key bound to nothing shows `No command on`.
A key that reaches the session also
ends a [text selection](text-selection.md#text-selection) and
[Snapshot mode](text-selection.md#snapshot-mode).

Key names ignore case, and a letter names its key, so `j` and `J` are the
same binding; an upper-case J after the prefix is `Shift+J`, a different
binding. The monitor always shows a letter in upper case and modifiers in the
order Ctrl, Alt, Shift. The spellings are in the
[configuration guide](../../guide/configuration.md#the-terminal-interface-tui).
These rules are older than the key modes, and unchanged:

- A lone prefix waits for the next key, with no timer, however the host splits
  reads. From the prefix's press until the next key is taken, or until a
  second prefix sends one through, the key-mode slot shows the
  [pending-prefix cue](chrome.md#the-pending-prefix-cue) (KEY-15).
- A pending prefix is dropped when the selected session, what covers it, or
  control changes. A resize changes none of them: the prefix still waits, and
  keys typed while the session is redrawn at its new size reach it.
- A command runs whether or not the selected session is ready: Exit typed
  while the session is being restored leaves the monitor at once. A prefix
  pressed after control was granted still waits when the restoration ends.
- A paste after a pending prefix gives a session that takes input one literal
  prefix, then the paste. A paste never runs or completes a command.
- A lone Escape is classified by the byte after it. One typed for the session
  goes to it at once, with no timer, but only when no more input waits at that
  moment. If more waits, the monitor reads on first, so the Escape that begins
  a mouse report or a key never reaches the session as a key of its own
  ([#2316](https://github.com/jackgeek/climon2/issues/2316)). After a
  read of 1,022 bytes or more, as much as a full macOS terminal holds, the
  terminal's writer goes on only once the monitor has read, so the monitor
  gives the next byte up to 20 ms to come before the Escape goes
  ([#2367](https://github.com/jackgeek/climon2/issues/2367)). Where the
  rest of a sequence comes later than that, the session gets the Escape and
  then the rest.
- Any other lone Escape, as one that closes a drawer or a dialog, acts by
  itself, on a terminal without the kitty keyboard protocol too: once 20 ms
  have passed since the monitor read it and nothing waits behind it
  ([#2385](https://github.com/jackgeek/climon2/issues/2385)). It closes only
  the topmost of what is open. The rest of a cursor key or a mouse report
  that comes within that time completes it, and nothing closes. Where the
  rest comes later, as it can over a slow remote connection, the Escape acts
  first, and the rest is read as keys of their own: a search loses its text,
  a links form its fields, and the session may get the rest as text. The
  [annotations editor](annotations.md) saves on Escape, and where it cannot,
  the first Escape only warns; a second one cut in the same way discards the
  draft.
- Host replies never become keys.
- Bytes for the session in one read are sent before a command in that read
  runs.

When the prefix is `Ctrl+[`, a bare Escape on a legacy host is the prefix, so
it cannot close the palette, a drawer or a dialog: the accepted limitation
stays. On a host speaking the
[kitty keyboard protocol](../../protocol/TERMS.md#kitty-keyboard-protocol),
the Escape key and `Ctrl+[` arrive as different keys, and Escape closes as
usual.

## Default keys

Each command has one default key, the same in both key modes. Direct mode
presses it alone where a free key exists; Prefixed mode presses the prefix,
then the same key. So Edit annotations is `Ctrl+E` in Direct mode and
`Ctrl+5 then Ctrl+E` in Prefixed mode. The full table is in the
[keyboard design](../../../tui/keyboard.md#commands-and-default-keys).

- **Direct `Ctrl` keys:** `Ctrl+P` Command palette, `Ctrl+S` Open sessions
  drawer, `Ctrl+G` Open sessions list and `Ctrl+Y` Copy session clipboard, as
  before, and eight more:

  | Key | Command |
  |---|---|
  | `Ctrl+E` | Edit annotations |
  | `Ctrl+O` | Hide all drawers |
  | `Ctrl+F` | Jump to session needing attention |
  | `Ctrl+L` | Monitor links |
  | `Ctrl+B` | Key bindings |
  | `Ctrl+K` | Delete session |
  | `Ctrl+R` | Rename session |
  | `Ctrl+U` | Colour session |

- **Dropped second defaults:** prefix `P`, `G`, `J`, `K`, `D`, `R`, `C`, `H`,
  `?` and `L` are no longer keys.
- **The one exception:** Next session and Previous session keep prefix `Down`
  and prefix `Up` beside `Alt+Down` and `Alt+Up`, because on macOS `Alt` with
  an arrow arrives only while the terminal sends Option as Alt.
- **Prefix-only keys,** the same in both modes: `1` and `2` for the
  [key modes](#key-modes), `N` for Edit session note, `X` for Exit, `Tab` and
  `Shift+Tab` for the [focus commands](#areas-and-tab), and the prefix itself
  for Send prefix to session.
- **No default key:** Toggle collapsed sessions drawer, Copy selection and
  Toggle snapshot mode. Any of them can be given a key on the key bindings
  screen.
- **In the annotations editor,** while it holds the keys, `Ctrl+R` is Revert
  field, not Rename session.

In Direct mode these keys are taken from the session's program: a shell uses
`Ctrl+R` for reverse search, `Ctrl+L` to clear the screen and `Ctrl+E` for the
end of the line. The prefix, then the key, still sends that key to the
program. The band's palette hint names the real key: `Ctrl+P: Commands` in
Direct mode and `Ctrl+5 then Ctrl+P: Commands` in Prefixed mode.

## Areas and Tab

An [area](../../../../GLOSSARY.md#monitor-interface) is a part of the screen that can hold
the keys: the session, the small sessions drawer (shown small or
[collapsed](sessions-drawer.md#the-collapsed-drawer)), and the annotations
editor while it is open. Each area has **stops**, the places within it that
take the keys: the drawer's list is one stop, and the editor's Name, Colour and
Note are three. Dialogs and the band are not areas. Moving the keys out of the session into
the drawer or the editor is moving them into the monitor's **interface**.

Focus next area (`focus.next`) and Focus previous area (`focus.previous`) are
fixed on prefix `Tab` and prefix `Shift+Tab` in both key modes. They are built
into routing, as the prefix then the prefix is, so they cannot be removed or
given another key. The palette shows their keys as
`Ctrl+5 then Tab (fixed)`, and the key bindings screen gives their source as
`fixed` and refuses to change them with `Its key is fixed`. A saved entry for
either is ignored with the same reason.

Most terminals send `Tab` and `Ctrl+I` as one byte. With `Ctrl+I` as the
prefix, `Tab` is the prefix too, so the prefix then `Tab` sends one prefix, and
Focus next area is reached from the palette.

- **From the session,** both move the keys into the small drawer, with the
  highlight on the selected session, as `Ctrl+S` does from the session. They
  always give the small drawer, even when the drawer was last used large or is
  collapsed. A closed drawer opens small, a collapsed one
  widens to small, and a hidden one comes back small along with every other
  hidden drawer. Each of these clears the saved collapse, as
  [Toggle collapsed sessions drawer](sessions-drawer.md#the-collapsed-drawer)
  does.
- **Inside the interface,** they jump a whole area at a time, in the order
  session, drawer, editor (while it is open), and come back to the session
  after the last area: `focus.next` forward and `focus.previous` the other
  way. The editor takes the keys on the field it last had. The drawer takes
  them from the editor with the highlight on the session edited, and as it is
  drawn: a collapsed one stays collapsed. A drawer that is closed or hidden,
  or has no row left above the editor, is not an area there, so
  `focus.previous` goes from the editor to the session.
- **Leaving the editor** saves its focused field and leaves the editor open
  without a cursor. A field that cannot be saved keeps the keys and shows its
  message.
- **Focus and viewing.** Moving the keys between the session and the
  interface gives the session's program the same focus-out and focus-in, and
  the same viewing and acknowledgement, as `Ctrl+S` and Escape do.
- **Under a dialog** both do nothing and use up their key. The annotations
  editor is an area, so from it they move the keys on even while it holds
  them.

Plain `Tab` and `Shift+Tab` inside the interface walk the stops in order: the
drawer's list, then the editor's Name, Colour and Note while it is open. They
wrap within the interface and never reach the session. So the editor's `Tab`
from Note, and its `Shift+Tab` from Name, go on to the drawer, and the
drawer's `Tab` and `Shift+Tab` go to Name and to Note. Escape, a click
in the session, or the focus commands give the keys back to the session.
Inside a dialog, plain `Tab` keeps walking the dialog's own fields and
buttons.

Open sessions drawer (`Ctrl+S`) has three steps: open the drawer, move the keys
into it, and [collapse](sessions-drawer.md#the-collapsed-drawer) it, the keys
going back to the session. From a collapsed drawer it starts again with the
small one. No key closes the drawer alone; Hide all drawers hides it with the
others.

**Reserved keys.** `Tab` and `Shift+Tab` are outside the binding vocabulary,
so no command can take them. Capture on the key bindings screen refuses them
with `Tab moves between areas` and `Shift+Tab moves between areas`. An entry
in the saved key bindings file that binds either is ignored with the same
reason, as an entry with any other key that cannot be bound is
([saved files](saved-files.md#the-saved-key-bindings-file)). `Ctrl+I` keeps
its own refusal, `Ctrl+I is Tab`. `Shift+Tab` arrives the same way on every
host, so it needs no kitty keyboard protocol.

KEY-14 covers this section.

## Dropped keys

Implemented by [#1503](https://github.com/jackgeek/climon2/issues/1503).

A key meant for the session that goes nowhere flashes the reason already on
screen: it turns reversed for one beat.

| Where | What flashes |
|---|---|
| The take control screen | Its text |
| [Read-only history](chrome.md#read-only-history) of a final, disconnected or link-lost session | The history tab, which turns plain for the beat |
| A session not yet connected | `No terminal content is available.` |
| A host too small for the session | `Terminal too small`, whose row is reversed already and turns plain for the beat |

The take-control key on a screen where it cannot act flashes in the same way.
No bell rings and nothing moves.

Only one flash shows at a time. A key pressed during a flash neither restarts
nor lengthens it, so a held key blinks slowly: the next flash begins only once
the screen has been drawn without the last. A paste counts as one key. On a
terminal without the kitty keyboard protocol, a lone Escape flashes after
20 ms, because until then it may be the start of another key.

`tui.animation_ms.key_dropped` sets the beat: 0 to 5000 milliseconds, 350 by
default, and 0 turns the flash off. It still applies when `tui.animations` is
false, because the flash is a signal, not motion.

The prefix, then a key bound to nothing, shows the notice
`No command on Ctrl+5 then X` when the sessions drawer or a dialog has the
keys, or the session cannot take input. It is spelled for the actual prefix,
as [the prefix is shown](#showing-the-prefix) everywhere, merges with an
identical notice as every notice does, and replaces the flash. On a host too
small for a toast it waits until there is room, as every toast does. The
notice calls Enter, Tab, Space, Backspace and Esc by those names, any other key
what the key bindings screen calls it, and a key the monitor has no name for,
such as `F5`, `that key`. When the session takes input, the prefix and the key
are still sent to it, with no message, because a program in the session may
want them.

INP-06 covers this section.

## Commands while a modal element is open

- `exit` works.
- `attention.jump` closes the modal element first, saving an open annotations
  field and cancelling an open confirmation, then jumps.
- The element's own commands work: Revert field in the annotations editor,
  the relay commands in the links dialog, and Toggle collapsed sessions drawer
  in the sessions list, which it
  [closes to the collapsed drawer](sessions-drawer.md#the-collapsed-drawer).
- Over the links dialog, the palette command opens the palette, so the relay
  commands can run from it, as it opens over the key bindings screen. It does
  not open while that screen captures a key, which takes the palette's key as
  any other, or asks for a confirmation, which is a modal element of its own.
- Focus next area and Focus previous area do nothing under a dialog. From the
  annotations editor they move the keys to the next area, as
  [Areas and Tab](#areas-and-tab) says.
- Every other command does nothing. Its key is used up and never reaches the
  session, in either mode.

The annotations editor is modal only while it holds the keys. While it is open
without them, every command works as usual, and Edit annotations, a click on
the editor or prefix `Tab` to it gives it the keys back
([annotations](annotations.md)).

While a pairing runs in the links dialog, only `exit` works, and the two keys
for a pairing that waits on what its transport plugin asks
([while a pairing runs](links-dialog.md#while-a-pairing-runs)).

## What session commands act on

A command that acts on a session acts on the highlighted row while the
sessions drawer has focus, and on the selected session otherwise. The palette
records which of those it was opened over, so a command run from it acts on
what its key would have. With no such session the command is unavailable,
with the reason `No session selected`.

Send prefix to session and Send next key to session are the exception: while
the small sessions drawer has the focus they stay available and act on the
selected session, not the highlighted row, so the prefix twice, or the prefix
and a bound key in Direct mode, still reach the session on screen.

## Next and previous session

Next session and Previous session select the session after or before the
selected one, in the order of the sessions list. At either end they go round:
after the last session comes the first, and before the first the last. With no
session selected, Next session selects the first and Previous session the
last. With only one session, and that one selected, they do nothing. This is
the owner's decision of 2026-12-25, for the web monitor too. The highlight in
the sessions list and the small drawer does not go round.

## Key modes

Prefix `1` (Direct) and prefix `2` (Prefixed), or their palette commands,
switch the mode at once and save it in `<climon2 home>/monitor-preferences.toml`.
The band's key-mode slot and the palette hint's wording change with
it; no toast is shown. Choosing the mode already in use does nothing.

## Command palette

`Ctrl+P` (Direct mode) or prefix `Ctrl+P` (Prefixed mode) opens it, unless a
modal element other than the links dialog or the key bindings screen is open; in Direct mode, prefix then
`Ctrl+P` sends `Ctrl+P` to the session. It is a [dialog](chrome.md#dialogs)
with no title, centred and at most 72 cells wide. Its first row is the query
field, `[ Type a command ]` while it is empty, with
`Type a command` as its [placeholder](../../../../GLOSSARY.md#attachment-and-control); then up to 12 entries, scrolling beyond
that. The palette is centred on its full height, the height that shows 12
entries, so the field stays put while the list filters.

Each entry is the command's name with its keys right-aligned, spelled for the
current mode (`Ctrl+S`, or `Ctrl+5 then Ctrl+S`). A command that cannot run
now is shown in italic with its reason, not hidden. Keys, reasons and
headings use the default foreground, never bright black.

- **Matching.** The query matches a command's name with the session search's
  ordered-subsequence matcher, ignoring case. Entries sort by match score,
  ties keeping the table order. The matched letters use `palette.match`. When
  nothing matches, the list says `No command matches` in italic.
- **Empty query.** Commands run in this run come first, the most recent first,
  then the rest in table order. Recent use is not saved across restarts.
- **Keys.** Typing, Backspace, Left, Right, Home and End edit the query; a
  paste goes in as one line, as in the session search. Up, Down, PageUp and
  PageDown move the highlight, which uses `tui.theme.palette.highlight`:
  brightened where the host allows, reversed otherwise. Enter runs the
  highlighted command and closes the palette; on an unavailable command it
  does nothing. Escape closes.
- **Mouse.** A click on an entry runs it, as Enter does. A click outside
  closes the palette and does nothing else. Each notch of the wheel anywhere
  over the palette moves the highlight one row; it stops at the ends, never
  wraps, and never runs a command.

**Relay commands.** While the links dialog is closed, the relay commands are
not unavailable: each entry shows its key in the dialog, such as
`P in the dialog`. Choosing one opens the links dialog:

- Pair relay goes straight to its form.
- Edit, Disconnect, Reconnect and Forget relay open the dialog with the focus
  on that command's button. Up and Down choose the relay, and the focus stays
  on the command as the buttons change. If the button disappears, the focus
  moves to Close.

Over an open links dialog, a relay command run from the palette acts on the
relay highlighted when the palette opened, as
[relay commands](links-dialog.md#relay-commands) says.

The palette is modal, so the session is not
[viewed](../../../../GLOSSARY.md#status-and-attention) while it is open.

## Key bindings screen

Key bindings (`Ctrl+B`, or prefix `Ctrl+B` in Prefixed mode) opens it, unless
a modal element is open. It is a [dialog](chrome.md#dialogs), centred, at most
96 cells wide and 80% of the host's height. Its title also says
`Enhanced keys` or `Legacy keys` for this host and names the actual prefix.

At the top is a search field, with `Search commands` as its [placeholder](../../../../GLOSSARY.md#attachment-and-control).
Typed characters go to it and filter the list with the palette's matcher: the
matched letters are bold yellow (`palette.match`), and the best match comes
first within its group. When nothing matches, the list says
`No command matches` in italic. A paste goes in as one line, as in the
palette. A changed search highlights the first command listed. Typing while a
button has the focus moves the focus back to the search, so a space typed next
is part of the search and presses nothing.

Each row shows a command's
name, its keys in Direct mode, its keys in Prefixed mode, and where they come
from: `default`, `saved`, `settings` for a
take-control key that `client.take_control_key` sets, or `fixed` for the focus
commands' keys. Rows sit under their
group's heading, which shows only while a command is left under it. A heading
is bold bright white on a band between the drawer tint and the highlight, or
bold and underlined without 24-bit colour. The relay
commands are under the heading `Links dialog`; their key acts in the dialog
without the prefix, so the Direct and Prefixed columns show the same key. The
focus commands' keys cannot be changed or removed. A key that needs the kitty protocol,
or that browsers keep for themselves, carries a marker; the highlighted row
shows the reason in full. The source column is 9 cells
and the command column as wide as the longest name; the Direct and Prefixed
columns share the rest equally. Keys that do not fit are cut with `…`, and the
highlighted row's line below shows them in full.

Under the list are the buttons `[ Change ] [ Remove ] [ Reset ] [ Reset all ] [ Close ]`.
Change captures a new key for the highlighted command, Remove removes one of
its keys, Reset resets its keys to the default, removing its saved entry, and
Reset all resets every command's keys after a confirmation.

| Key | Does |
|---|---|
| Typed characters, Backspace, Home, End, and Left and Right in the search | Edit the search |
| Up, Down, PageUp, PageDown | Move the highlight |
| Enter | Captures a new key for the highlighted command, as Change does |
| Delete | Removes one of its keys, as Remove does |
| Tab, Shift+Tab | Walk the list and the buttons |
| Left, Right on a button | Move between the buttons |
| Space, Enter on a button | Press it |
| Escape | Closes |

While a key is being captured or a confirmation is open, neither the search
nor these buttons take any key or click.

`R` and `Shift+R` are no longer keys here: they go to the search. Each notch of
the wheel anywhere over the screen moves the highlight one row, never
wrapping; the wheel does nothing while a key is being captured.

**Capturing a key.** The screen asks for the key and records exactly what the
terminal sends. Escape cancels on every host; on a legacy host whose prefix is
`Ctrl+[`, the prefix cancels too. A paste is never captured. It refuses, then
waits for another key:

- the prefix: `This is the prefix`;
- `Tab` or `Shift+Tab`: `Tab moves between areas` or
  `Shift+Tab moves between areas`;
- a key that cannot be bound, with its reason: `Ctrl+I is Tab`;
- `Ctrl+Alt` with a letter: `Ctrl+Alt is AltGr on Windows`;
- `Alt+Shift+O`: `Alt+Shift+O looks like the start of another key`;
- `session.take_control`'s key: `Set client.take_control_key instead`;
- a focus command's key: `Its key is fixed`;
- a key outside the binding vocabulary, such as an F-key:
  `The monitor cannot bind this key`.

A plain character, or `Shift` with a letter, becomes a prefix command,
except for a relay command, where it is the key itself in the links dialog. A
relay command's key clashes only with another relay command's, and with the
keys of the commands that act over the dialog. A key
with `Alt` and a letter is marked: `May not work on macOS unless Option sends
Alt`. On a legacy host a key the kitty
protocol would tell apart is named as sent: `Your terminal sends this as
Ctrl+S`. When another command has the key, a confirmation asks first, Cancel
focused, as the [keyboard design](../../../tui/keyboard.md#key-bindings-screen)
words it. Saved keys go to `<climon2 home>/keybindings.toml`. When that
write fails, the screen says `Could not save key bindings: <reason>`, and no
toast is shown; the new key still holds for the rest of the run, as
[saved files](saved-files.md#writing) says.

## Key hints and the first-run toast

The key hints are the command palette's, in the band or the status bar, the
key letters on the links dialog's [buttons](links-dialog.md#the-look), and the
key in the annotations editor's `Ctrl+R: Revert field` cue. They show while
`tui.show_key_hints` is on; with it off the buttons keep their names and the
cue reads `Revert field`. The band and the
status bar drop their hint while the
[annotations editor](annotations.md#layout) is open. The selector footer, the
take control screen's take-control line, the empty screen's exit line and the
toast jump hint go.

There is no key introduction. Instead, at the first start of a
[climon2 home](../../../../GLOSSARY.md#installation) where
`first_run_hint_shown` in the [preferences file](saved-files.md) is false or
missing, and only while key hints are on, one toast says
`Press Ctrl+P for commands` in Direct mode, or
`Press Ctrl+5 then Ctrl+P for commands` in Prefixed mode, spelled for the
actual prefix. The toast counts as shown, and the monitor sets
`first_run_hint_shown` to true, once its title has been drawn, that is once
the frame showing its full text has been written to the host, not after its
hold. A toast dismissed, or a monitor that exits, before then leaves the
preference as it was. So does a monitor that
[could not read the file](saved-files.md#a-file-that-cannot-be-read).

Later starts share a [tip](toasts.md#tips) instead, never together with this
toast. A tip that names a key is a key hint too, so it is left out while key
hints are off. The setting `tui.show_tips` turns every tip off, and does not
change the key hints or the first-run toast.

## Acceptance

KEY-01 to KEY-15 in the
[acceptance matrix](acceptance.md#keys-and-commands-redesigned-interface),
and INP-06 under
[terminal and input](acceptance.md#actual-terminal-and-input-integration).
