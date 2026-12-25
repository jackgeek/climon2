# Monitor commands, key modes, the palette and key bindings

**Agreed specification, not implemented**, from
[Specify commands, key modes, the palette and the key bindings screen](https://github.com/jackgeek/climon2/issues/611),
part of the redesigned monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md); the full command table, default keys
and binding vocabulary are in its [keyboard design](../../../tui/keyboard.md).
It replaces the [selector's key introduction](selector.md#key-introduction-and-help)
and amends INP-01. [Chrome](chrome.md) defines the status drawer, the key mode
and modal drawers; the [sessions drawer](sessions-drawer.md) defines the
highlighted row. The
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)
renamed the annotations drawer the [annotations editor](annotations.md).

## Terms

The **prefix** is the
[client escape prefix](../../../../GLOSSARY.md#attachment-and-control),
`Ctrl+]` by default, shown as `Ctrl+5`. A **command** is anything the monitor
can do, with a stable ID, a name and up to two keys. A **prefix command** is
one whose key is a plain character, so it runs only after the prefix. The
**command palette** lists every command and runs the one chosen. The **key
bindings screen** lists every command's keys and lets the user change them.
A **modal** element takes every key and click while it is open: the palette,
the large sessions drawer, the annotations editor, the key bindings screen,
confirmations and the links dialog.

## Every key that works everywhere is a command

Every key that works everywhere runs a command, and every command is in the
palette: no such key exists without a command. Keys that work only in one
place, such as a drawer's keys or the key bindings screen's, are not commands.
A few commands have keys that act only inside one modal element: Revert field
in the annotations editor, and the
[links dialog's relay commands](links-dialog.md#relay-commands). They are
commands all the same, in the palette, and available only while their element
is open. The command table is in the [keyboard design](../../../tui/keyboard.md#commands-and-default-keys).

## The same keys in a browser

A planned web monitor will use the same commands and default keys, so the
defaults are chosen for an ordinary browser tab. A default `Ctrl` key is one
of `Ctrl+B`, `E`, `F`, `G`, `K`, `L`, `O`, `P`, `R`, `S`, `U`, `Y`, `Ctrl+]`,
`Ctrl+^` and `Ctrl+_`: each reaches a page in a browser tab, and a terminal
sends each as a byte no other key sends, even without the
[kitty keyboard protocol](../../protocol/TERMS.md#kitty-keyboard-protocol). The other defaults use `Alt` with an arrow, the prefix
or a prefix command. No default uses Cmd or Super.

## Showing the prefix

`]` needs AltGr on many keyboard layouts, and `Ctrl+5` sends the same byte as
`Ctrl+]`. So wherever the monitor shows the prefix (the palette hint, the
palette, the key bindings screen and toasts) it names `Ctrl+]` as `Ctrl+5`,
`Ctrl+^` as `Ctrl+6` and `Ctrl+_` as `Ctrl+7`. Settings accept either
spelling as the same key.

## Routing a key

| Key | Direct mode (default) | Prefixed mode |
|---|---|---|
| A Ctrl or Alt key bound to a command | Runs the command | Goes to the session |
| Prefix, then that key | Sends only the key to the session | Runs the command |
| Prefix, then a plain character bound to a command | Runs the command | Runs the command |
| Prefix, then a key bound to nothing | Sends the prefix, then the key | The same |
| Prefix, then the prefix | Sends one prefix | The same |
| Any other key | Goes to the session | The same |

Key names ignore case, and a letter names its key, so `j` and `J` are the
same binding; an upper-case J after the prefix is `Shift+J`, a different
binding. The monitor always shows a letter in upper case and modifiers in the
order Ctrl, Alt, Shift. The spellings are in the
[configuration guide](../../guide/configuration.md#the-terminal-interface-tui).
These rules from today's monitor are kept unchanged:

- A lone prefix waits for the next key, with no timer, however the host splits
  reads.
- A pending prefix is dropped when the selected session, what covers it, or
  control changes. A resize changes none of them: the prefix still waits, and
  keys typed while the session is redrawn at its new size reach it.
- A paste after a pending prefix gives a session that takes input one literal
  prefix, then the paste. A paste never runs or completes a command.
- A lone Escape is classified by the byte after it.
- Host replies never become keys.
- Bytes for the session in one read are sent before a command in that read
  runs.

When the prefix is `Ctrl+[`, a bare Escape on a legacy host is the prefix, so
it cannot close the palette, a drawer or a dialog: the accepted limitation
stays. On a host speaking the
[kitty keyboard protocol](../../protocol/TERMS.md#kitty-keyboard-protocol),
the Escape key and `Ctrl+[` arrive as different keys, and Escape closes as
usual.

## Commands while a modal element is open

- `exit` works.
- `attention.jump` closes the modal element first, saving an open annotations
  field and cancelling an open confirmation, then jumps.
- The element's own commands work: Revert field in the annotations editor,
  and the relay commands in the links dialog.
- Over the links dialog, the palette command opens the palette, so the relay
  commands can run from it, as it opens over the key bindings screen.
- Every other command does nothing. Its key is used up and never reaches the
  session, in either mode.

While a pairing runs in the links dialog, only `exit` works
([forms](links-dialog.md#forms)).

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
The status drawer's key-mode slot and the palette hint's wording change with
it; no toast is shown. Choosing the mode already in use does nothing.

## Command palette

`Ctrl+P` (Direct mode) or prefix `P` (either mode) opens it, unless a modal
element other than the links dialog is open; in Direct mode, prefix then `Ctrl+P` sends `Ctrl+P` to the
session. A box just below the
status drawer or status bar, centred, 60% of the host width, titled
` commands `: the query line, then up to 12 entries, scrolling beyond that.
With chrome off it has no frame and sits on the drawer tint.

Each entry is the command's name with its keys right-aligned, spelled for the
current mode (`Ctrl+S`, or `Ctrl+5 then Ctrl+S`). A command that cannot run
now is shown in italic with its reason, not hidden. Keys, reasons and
headings use the default foreground, never bright black.

- **Matching.** The query matches a command's name with the session search's
  ordered-subsequence matcher, ignoring case. Entries sort by match score,
  ties keeping the table order. The matched letters use `palette.match`.
- **Empty query.** Commands run in this run come first, the most recent first,
  then the rest in table order. Recent use is not saved across restarts.
- **Keys.** Typing, Backspace, Left, Right, Home and End edit the query; a
  paste goes in as one line, as in the session search. Up, Down, PageUp and
  PageDown move the highlight, which is reversed. Enter runs the highlighted
  command and closes the palette; on an unavailable command it does nothing.
  Escape closes.
- **Mouse.** A click on an entry runs it, as Enter does. A click outside does
  nothing.

The palette is modal, so the session is not
[viewed](../../../../GLOSSARY.md#status-and-attention) while it is open.

## Key bindings screen

Prefix `?` opens it, unless a modal element is open. A modal box below the
status drawer, centred, 80% of the host width and up to the host's height
minus 4, titled ` key bindings `. Its header line shows `Enhanced keys` or
`Legacy keys` for this host, and the actual prefix. Each row shows a command's
name, its keys in Direct mode, its keys in Prefixed mode, and where they come
from, under bold headings: `default`, `saved`, or `settings` for a
take-control key that `client.take_control_key` sets. The relay
commands are under the heading `Links dialog`; their key acts in the dialog
without the prefix, so the Direct and Prefixed columns show the same key. A key that needs the kitty protocol,
or that browsers keep for themselves, carries a marker; the highlighted row
shows the reason in full. There is no search. The source column is 9 cells
and the command column as wide as the longest name; the Direct and Prefixed
columns share the rest equally. Keys that do not fit are cut with `…`, and the
highlighted row's line below shows them in full.

| Key | Does |
|---|---|
| Up, Down, PageUp, PageDown | Move the highlight |
| Enter | Captures a new key for the highlighted command |
| Delete | Removes one of its keys |
| `R` | Resets its keys to the default, removing its saved entry |
| `Shift+R` | Resets every command's keys, after a confirmation |
| Escape | Closes |

**Capturing a key.** The screen asks for the key and records exactly what the
terminal sends. Escape cancels on every host; on a legacy host whose prefix is
`Ctrl+[`, the prefix cancels too. A paste is never captured. It refuses, then
waits for another key:

- the prefix: `This is the prefix`;
- a key that cannot be bound, with its reason: `Ctrl+I is Tab`;
- `Ctrl+Alt` with a letter: `Ctrl+Alt is AltGr on Windows`;
- `Alt+Shift+O`: `Alt+Shift+O looks like the start of another key`;
- `session.take_control`'s key: `Set client.take_control_key instead`;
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

The only key hints are the command palette's, in the status drawer or status
bar, and the links dialog's [key bar](links-dialog.md#the-look), shown while
`tui.show_key_hints` is on. The status drawer and the status bar drop their
hint while the [annotations editor](annotations.md#layout) is open. The selector footer, the
placeholder's take-control line, the empty screen's exit line and the toast
jump hint go.

There is no key introduction. Instead, at the first start of a
[climon2 home](../../../../GLOSSARY.md#installation) where
`first_run_hint_shown` in the [preferences file](saved-files.md) is false or
missing, and only while key hints are on, one toast says
`Press Ctrl+P for commands` in Direct mode, or
`Press Ctrl+5 then P for commands` in Prefixed mode, spelled for the actual
prefix. The toast counts as shown, and the monitor sets `first_run_hint_shown`
to true, once its title has been drawn, that is once the frame showing its
full text has been written to the host, not after its hold. A toast dismissed,
or a monitor that exits, before then leaves the preference as it was. So does a
monitor that [could not read the file](saved-files.md#a-file-that-cannot-be-read).

## Acceptance

KEY-01 to KEY-13 in the [acceptance matrix](acceptance.md#keys-and-commands-redesigned-interface).
