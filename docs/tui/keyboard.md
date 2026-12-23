# Keyboard

How keys reach commands or the session, the command palette, and key
bindings. Decided with the owner on 2026-11-29, and amended by
[#1455](https://github.com/jackgeek/climon2/issues/1455) (map
[#1284](https://github.com/jackgeek/climon2/issues/1284), 2026-12-18): one
default key a command, areas and prefix `Tab`, key bindings search, and relay
commands that open the links dialog from the palette.

The **prefix** is `client.escape_prefix` (default `Ctrl+]`, shown as `Ctrl+5`:
see [Showing the prefix](#showing-the-prefix)). A **command** is
anything the TUI can do; each has a stable ID used in the saved key bindings
file, a name shown in
the palette, a group the palette and the key bindings screen list it under,
and one default key; the user may give it up to two keys.

## Two key modes

The **key mode** decides whether a command's Ctrl or Alt keys run it directly
or only after the prefix.

| | **Direct** (default) | **Prefixed** |
|---|---|---|
| A modified key bound to a command (`Ctrl+S`) | Runs the command | Goes to the session |
| Prefix + that key | Sends the key to the session | Runs the command |
| Prefix + a plain character bound to a command (`N`, `X`) | Runs the command | Runs the command |
| Prefix + `Tab` or `Shift+Tab` | Focus next or previous area | Focus next or previous area |
| Prefix + a key bound to nothing | Sends both to a session that takes input, else the notice `No command on Ctrl+5 then X` | The same |
| Prefix + prefix | Sends the prefix | Sends the prefix |
| Any other key | Goes to the session | Goes to the session |

So in Direct mode a plain character is never stolen: typed alone it reaches the
session, and only prefix + it is a command. Plain-character bindings are
therefore always **prefix commands**, the same in both modes.

The mode is global to the monitor, not per session. Prefix+1 (Direct) and prefix+2 (Prefixed)
switch it, and the palette has a command for each. The last mode used is saved
in `<climon2 home>/monitor-preferences.toml`; `tui.keys.mode` (`"direct"` or
`"prefixed"`, default `"direct"`) is the starting mode for a home with nothing saved. The
[band](drawers.md#the-status-drawer-and-the-status-bar) shows `Direct` or
`Prefixed`, so the user can always tell what a Ctrl key will do.

## Commands and default keys

Every key that works everywhere runs a command, and every command is in the
[palette](#command-palette); there is no such key without a command. Each
command should have a sensible, intuitive default key.

Keys that work only in one place are not commands: see
[Keys in one place](#keys-in-one-place).

### The commands and keys the monitor has today

Until [#1455](https://github.com/jackgeek/climon2/issues/1455) ships, the
monitor has these commands and default keys. KEY-13 checks this table against
the code; each ticket that changes a command, its group or a default key changes this
table in the same pull request.
[#1498](https://github.com/jackgeek/climon2/issues/1498) moved the defaults to
those of the planned table;
[#1507](https://github.com/jackgeek/climon2/issues/1507) and
[#1508](https://github.com/jackgeek/climon2/issues/1508) added Copy selection
and Toggle snapshot mode.
[#1501](https://github.com/jackgeek/climon2/issues/1501) gave them the six
groups, [#1479](https://github.com/jackgeek/climon2/issues/1479) added
`sessions.collapse`, and
[#1499](https://github.com/jackgeek/climon2/issues/1499) added the focus
commands.
Once all of them have shipped, this table is the planned one and the planned
heading goes.

| ID | Name | Group | Default keys |
|---|---|---|---|
| `palette` | Command palette | Monitor | `Ctrl+P` |
| `mode.direct` | Direct keys mode | Monitor | prefix `1` |
| `mode.prefixed` | Prefixed keys mode | Monitor | prefix `2` |
| `sessions.focus` | Open sessions drawer | Sessions | `Ctrl+S` |
| `sessions.large` | Open sessions list | Sessions | `Ctrl+G` |
| `sessions.collapse` | Toggle collapsed sessions drawer | Sessions | none; palette only |
| `sessions.next` | Next session | Sessions | `Alt+Down`, prefix `Down` |
| `sessions.previous` | Previous session | Sessions | `Alt+Up`, prefix `Up` |
| `attention.jump` | Jump to session needing attention | Sessions | `Ctrl+F` |
| `clipboard.copy` | Copy session clipboard | Session | `Ctrl+Y` |
| `selection.copy` | Copy selection | Session | none |
| `session.snapshot` | Toggle snapshot mode | Session | none |
| `session.take_control` | Take control | Session | `T`, on the take control screen only |
| `session.delete` | Delete session | Session | `Ctrl+K` |
| `session.annotations` | Edit annotations | Session | `Ctrl+E` |
| `session.rename` | Rename session | Session | `Ctrl+R` |
| `session.colour` | Colour session | Session | `Ctrl+U` |
| `session.note` | Edit session note | Session | prefix `N` |
| `session.revert_field` | Revert field | Session | `Ctrl+R`, in the annotations editor only |
| `session.send_prefix` | Send prefix to session | Session | prefix prefix |
| `session.send_key` | Send next key to session | Session | prefix, then the key |
| `drawers.toggle` | Hide all drawers | Screen | `Ctrl+O` |
| `focus.next` | Focus next area | Screen | prefix `Tab`, fixed |
| `focus.previous` | Focus previous area | Screen | prefix `Shift+Tab`, fixed |
| `chrome.toggle` | Toggle chrome | Screen | none; palette only |
| `bell.toggle` | Toggle bell | Screen | none; palette only |
| `keys.list` | Key bindings | Monitor | `Ctrl+B` |
| `links.open` | Monitor links | Links | `Ctrl+L` |
| `links.pair` | Pair relay | Links dialog | `P`, in the links dialog only |
| `links.edit` | Edit relay | Links dialog | `E`, in the links dialog only |
| `links.disconnect` | Disconnect relay | Links dialog | `D`, in the links dialog only |
| `links.reconnect` | Reconnect relay | Links dialog | `R`, in the links dialog only |
| `links.forget` | Forget relay | Links dialog | `Delete`, in the links dialog only |
| `exit` | Exit the monitor | Monitor | prefix `X` |

### Planned: one default key per command (#1455)

This part, to the next heading, is what
[#1455](https://github.com/jackgeek/climon2/issues/1455) specifies. The
default keys, the groups and the new commands are built
([#1498](https://github.com/jackgeek/climon2/issues/1498),
[#1501](https://github.com/jackgeek/climon2/issues/1501),
[#1479](https://github.com/jackgeek/climon2/issues/1479),
[#1499](https://github.com/jackgeek/climon2/issues/1499),
[#1507](https://github.com/jackgeek/climon2/issues/1507) and
[#1508](https://github.com/jackgeek/climon2/issues/1508)).

Each command has **one default key**, the same in both modes: Direct mode
presses it alone where a free key exists, and Prefixed mode presses the
prefix, then the same key (`Ctrl+E`, or `Ctrl+5 then Ctrl+E`). A key below
written "prefix `N`" is pressed after the prefix in both modes. The one
exception is Next and Previous session, which keep prefix `Down` and `Up`
beside `Alt+Down` and `Alt+Up`, because on macOS `Alt` with an arrow arrives
only while the terminal sends Option as Alt. The owner set this on 2026-12-18
([map 10:41 and 10:45](https://github.com/jackgeek/climon2/issues/1284#issuecomment-7838067142)),
dropping the second defaults prefix `P`, `G`, `J`, `K`, `D`, `R`, `C`, `H`,
`?` and `L`.

| ID | Name | Group | Default key |
|---|---|---|---|
| `palette` | Command palette | Monitor | `Ctrl+P` |
| `mode.direct` | Direct keys mode | Monitor | prefix `1` |
| `mode.prefixed` | Prefixed keys mode | Monitor | prefix `2` |
| `sessions.focus` | Open sessions drawer | Sessions | `Ctrl+S` |
| `sessions.large` | Open sessions list | Sessions | `Ctrl+G` |
| `sessions.collapse` | Toggle collapsed sessions drawer | Sessions | none |
| `sessions.next` | Next session | Sessions | `Alt+Down`, prefix `Down` |
| `sessions.previous` | Previous session | Sessions | `Alt+Up`, prefix `Up` |
| `attention.jump` | Jump to session needing attention | Sessions | `Ctrl+F` |
| `clipboard.copy` | Copy session clipboard | Session | `Ctrl+Y` |
| `selection.copy` | Copy selection | Session | none |
| `session.snapshot` | Toggle snapshot mode | Session | none |
| `session.take_control` | Take control | Session | `T`, on the take control screen only |
| `session.delete` | Delete session | Session | `Ctrl+K` |
| `session.annotations` | Edit annotations | Session | `Ctrl+E` |
| `session.rename` | Rename session | Session | `Ctrl+R` |
| `session.colour` | Colour session | Session | `Ctrl+U` |
| `session.note` | Edit session note | Session | prefix `N` |
| `session.revert_field` | Revert field | Session | `Ctrl+R`, in the annotations editor only |
| `session.send_prefix` | Send prefix to session | Session | prefix prefix |
| `session.send_key` | Send next key to session | Session | prefix, then the key |
| `drawers.toggle` | Hide all drawers | Screen | `Ctrl+O` |
| `focus.next` | Focus next area | Screen | prefix `Tab`, fixed |
| `focus.previous` | Focus previous area | Screen | prefix `Shift+Tab`, fixed |
| `chrome.toggle` | Toggle chrome | Screen | none; palette only |
| `bell.toggle` | Toggle bell | Screen | none; palette only |
| `keys.list` | Key bindings | Monitor | `Ctrl+B` |
| `links.open` | Monitor links | Links | `Ctrl+L` |
| `links.pair` | Pair relay | Links dialog | `P`, in the links dialog |
| `links.edit` | Edit relay | Links dialog | `E`, in the links dialog |
| `links.disconnect` | Disconnect relay | Links dialog | `D`, in the links dialog |
| `links.reconnect` | Reconnect relay | Links dialog | `R`, in the links dialog |
| `links.forget` | Forget relay | Links dialog | `Delete`, in the links dialog |
| `exit` | Exit the monitor | Monitor | prefix `X` |

The groups are listed in the order Monitor, Sessions, Session, Screen, Links,
Links dialog, as the accepted prototype groups them. `sessions.collapse`,
`selection.copy` and `session.snapshot` have no default key, because every
free `Ctrl` letter left is one a shell uses; any of them can be given one.
In Direct mode the `Ctrl` defaults are taken from the session's program (a
shell's `Ctrl+R` reverse search, `Ctrl+L` clear screen, `Ctrl+E` end of line);
the prefix, then the key, still sends it through. In Prefixed mode the band's
palette hint reads `Ctrl+5 then Ctrl+P: Commands`.

`Ctrl+S` opens the sessions drawer small, with focus in it; with the small
drawer already open it moves focus into it, and with focus already in it, it
closes the drawer. `Ctrl+G` opens it large. It was
`Ctrl+Shift+S` and prefix `S`; the owner moved it on 2026-12-11
([#838](https://github.com/jackgeek/climon2/issues/838)), because
`Ctrl+Shift+S` needs the kitty protocol and is not on the browser-safe list.

`sessions.next` and `sessions.previous` switch sessions in the sessions
drawer's order. Browsers keep `Ctrl+PageUp` and `Ctrl+PageDown` for their own
tabs, so those are not the defaults.

`session.delete` replaces today's Delete in the selector and "Kill current
session": it acts on the highlighted row while the sessions drawer has focus,
otherwise on the selected session, and always asks with the existing Delete
confirmation.

`session.revert_field` has a key only in the annotations editor, which is
modal while it holds the keys, so `Ctrl+R` there is Revert field, not Rename
session, and never reaches the session. The annotations editor was the annotations
drawer until the [owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574).

The `links.*` relay commands act on the links dialog's highlighted relay.
Their keys act only in the dialog, without the prefix; they are rebindable
like any command and listed under `Links dialog` on the key bindings screen.
Chosen in the palette while the dialog is closed, they open it: Pair relay
goes straight to its form, and the others open the dialog with the focus on
their button. The palette shows them with their key, `P in the dialog`, not
as unavailable
([map 10:18 and 10:24](https://github.com/jackgeek/climon2/issues/1284#issuecomment-7837602184)). The
[links dialog specification](../for-humans/behaviour/monitor/links-dialog.md)
has them in full.

`session.send_key` is what prefix + a bound key does in Direct mode. Run from the
palette, it waits for one key and sends it to the session unchanged.
`session.send_prefix` and `session.send_key` stay available while the small
sessions drawer has the focus, and act on the selected session, never the
highlighted row.

`Ctrl+C` cannot copy, for obvious reasons; `Ctrl+Y` does, and it is the copy's
only default key: today's planned prefix `C` (#476) is not kept. `Ctrl+Y`
copies what the session's program sent to the clipboard; `selection.copy`
copies the user's text selection, and is available only while there is one
or in Snapshot mode, otherwise unavailable with `No text selected`.

`session.take_control` acts only while the selected session shows the
take control screen for a session this monitor does not control; elsewhere it
is unavailable with `Only on the take control screen`. Typed keys do not
reach a session then, so the plain `T` is never stolen from it; with the
monitor in control, `T` is an ordinary key. Its key comes from
`client.take_control_key`, which now defaults to `t` and accepts a plain
character, for `c2 attach` as well as the monitor: its take control screen
passes no input either. It cannot be the prefix or `Ctrl+[`; a command's key
takes control on that screen and runs the command elsewhere. Browsers keep `Ctrl+T` for a new tab.

### Areas and stops

An **area** is a part of the screen that can hold the keys: the session, the
small sessions drawer, and the annotations editor while it is open. Its
**stops** take the keys within it: the drawer's list is one, and the editor's
Name, Colour and Note are three. Modal elements and the band are not areas
([#1292](https://github.com/jackgeek/climon2/issues/1292)).

`focus.next` and `focus.previous` are built into routing on prefix `Tab` and
prefix `Shift+Tab`, as prefix prefix is; they cannot be removed or rebound.
From the session both move the keys to the small drawer, opening it small,
widening it from collapsed or bringing it back if needed, and clear the saved
collapse; inside the interface they jump
a whole area at a time and come back to the session after the last. Plain
`Tab` and `Shift+Tab` inside the interface walk the stops and wrap within it.
Under a dialog both commands do nothing and use up their key; from the
annotations editor they move the keys on.
`sessions.focus` keeps its three steps and is still the only key that closes
the drawer. The keys specification has the full rules.

### Keys in one place

These keys work only inside one element and are not commands. They are
listed here so the design has them in one place:

| Where | Key | Does |
|---|---|---|
| Sessions drawer | Enter | Switches to the highlighted session |
| | Escape | Returns focus to the session; a small drawer stays open |
| | `+` / `-` | Widens or narrows the small drawer by one cell |
| | `/` | Opens the drawer large with the search focused |
| Small sessions drawer | Up / Down, PageUp / PageDown, Home / End | Move the highlight |
| | Tab / Shift+Tab | Next or previous stop: on to the annotations editor while it is open |
| | Other typed characters | Nothing; never sent to the session |
| | Delete | Runs `session.delete` on the highlighted row |
| Large sessions drawer | Typed characters | Go to the search, as in today's selector |
| Annotations editor, while it holds the keys | Tab / Shift+Tab | Next or previous field; from Note, or back from Name, on to the drawer |
| | Escape | Saves and closes it |
| Key bindings screen | Typed characters | Go to the search |
| | Enter / Delete | Change or remove the key |
| | Tab / Shift+Tab | Walk the list and the buttons |
| | Left / Right, Space or Enter | Move between buttons, press the focused one |
| | Escape | Closes |
| Confirmations | Enter | Runs the focused button |
| | Escape | Cancels |
| | Tab, Right / Shift+Tab, Left | Next or previous button |
| Palette | Enter / Escape | Runs the command / closes |
| Links dialog | Up / Down, PageUp / PageDown, Home / End | Move the highlight |
| | Tab / Shift+Tab | Walk the table and the buttons |
| | Left / Right, Space or Enter | Move between buttons, press the focused one |
| | Escape | Closes |
| Links dialog forms | Tab / Shift+Tab | Next or previous field |
| | Enter / Escape | Submits / returns to the table |

Moving in a list (Up, Down, PageUp, PageDown, Home, End) and editing text
(typing, Backspace, Left, Right) work as everywhere else.

## Compatibility

Most terminals send keys in the **legacy** encoding, where `Ctrl+Shift+S` and
`Ctrl+S` are the same byte (0x13). The **kitty keyboard protocol** tells them
apart.

At start-up, with the colour queries, the TUI sends `CSI ? u`. If the host
answers, it pushes the disambiguate flag and re-encodes every key into the
legacy bytes a session expects. The queries, their timing, the flag's lifetime
and the re-encoding are in [host queries](terminal-queries.md).

To keep the keys intuitive and working everywhere:

1. **Every default works in legacy encoding.** No default needs the kitty
   protocol: `sessions.large` is `Ctrl+G`, not `Ctrl+Shift+S`.
2. **A command has one default key, and the user may give it up to two**, so
   an enhanced key can sit beside a legacy one.
3. **Remapping records what the terminal sends.** The user presses the key
   rather than naming it, so a recorded binding always works on that terminal.
   Pressing `Ctrl+Shift+S` on a legacy terminal shows "Your terminal sends this
   as Ctrl+S".
4. **Warnings stay with the binding.** A key that needs the kitty protocol is
   marked in the key bindings list; when it is a command's only key, the user is
   told that on other terminals the command is reachable only from the palette.

### The same keys in a browser

A planned web monitor will run the monitor in a browser. It uses the same
command registry and the same default keys, and reads the same
`keybindings.toml`, so a key never means different things in the terminal and
in the browser. A host may add a key for a command, never change one. The
defaults are chosen for an ordinary browser tab in Chrome, Edge, Firefox and
Safari, the case that lets the page receive the fewest keys; an installed app
window or fullscreen only adds keys a user can remap to. No default uses Cmd
or Super. Direct mode is the default in both.

A default Ctrl key is one of `Ctrl+B`, `E`, `F`, `G`, `K`, `L`, `O`, `P`, `R`,
`S`, `U`, `Y`, `Ctrl+]`, `Ctrl+^` and `Ctrl+_`: each reaches a page in a
browser tab and is distinct in a legacy terminal. `Ctrl+A`, `Ctrl+V` and
`Ctrl+X` also reach both but stay out of the defaults, because the browser
uses them for select-all, paste and cut. A test of the default table enforces
this list. The eight `Ctrl` keys added on 2026-12-18 (`E`, `O`, `F`, `L`,
`B`, `K`, `R`, `U`) are all on it. Other defaults may use `Alt` with the
arrows, and the prefix. The
evidence is in the
[browser key findings](https://github.com/jackgeek/climon2/blob/research/web-monitor-keys/docs/research/web-monitor-keys.md).

A user may bind a key that browsers keep for themselves, such as `Ctrl+W`,
`Ctrl+T`, `Ctrl+N`, `Ctrl+Tab` or `Ctrl+PageUp`. The key bindings screen
warns "This key may not reach the web monitor", and the web monitor shows that
key as unavailable in its palette.

### Showing the prefix

On many layouts (German, French, Nordic) `]` needs AltGr, which makes
`Ctrl+]` hard to press. `Ctrl+5` sends the same byte in terminals and in the
web monitor's terminal emulator on every layout checked, so the TUI names the
prefix `Ctrl+5` wherever it shows it: hints, the palette, the key bindings
screen and the first-run toast. Settings accept `Ctrl+]` and `Ctrl+5` as the
same key. Likewise `Ctrl+^` is shown as `Ctrl+6` and `Ctrl+_` as `Ctrl+7`.

### Keys that cannot be bound

These belong to the terminal or shell and are refused everywhere, in the
saved key bindings file and on the key bindings screen, with the reason (for example "Ctrl+I is Tab"):
`Ctrl+C`, `Ctrl+D`, `Ctrl+Z`, `Ctrl+\`, `Ctrl+H` (Backspace), `Ctrl+I` (Tab),
`Ctrl+J` and `Ctrl+M` (Enter), and `Ctrl+[` (Escape).

`Tab` and `Shift+Tab` are reserved for moving between areas and stops. They
are outside the binding vocabulary: capture refuses them with
`Tab moves between areas` and `Shift+Tab moves between areas`, and an entry in
the saved key bindings file that binds either is ignored with that reason.
`Ctrl+I` keeps its own refusal.

Routing, commands under modal elements, the palette and the key bindings
screen are published in full in the
[keys specification](../for-humans/behaviour/monitor/keys.md); this file
stays the design record and holds the command table and key vocabulary.

## Command palette

A dialog with no title, centred under the band and at most 72 cells wide,
centred on its full height so its field stays put while the list filters. It
is modal: the session is not viewed while it is open.

- The first row is what the user types, `[ Type a command ]` while it is
  empty. Below it are the matching commands,
  each with its current keys right-aligned, spelled for the current mode
  (`Ctrl+S`, or `Ctrl+5 then Ctrl+S`).
- A command matches when the typed letters appear in its name in order,
  ignoring case. Best matches come first; with nothing typed, the most recently
  used come first.
  When nothing matches, the list says `No command matches`.
- Up and Down move the highlight, Enter runs the command, Escape closes.
  Clicking an entry runs it, as Enter does; a click outside closes the
  palette. The wheel moves the highlight one row a notch, never wrapping and
  never running a command.
- A command that cannot run now is shown in italic with the reason, not
  hidden: "Delete session" with no session, for example.

## Key bindings screen

`keys.list` opens a dialog listing every command with its keys in both modes and where
each key comes from: default or saved, or settings for a take-control key
`client.take_control_key` sets. Its title says
`Enhanced keys` or `Legacy keys` for this terminal and names the prefix. It
replaces today's key introduction.

A search field at the top, `[ Search commands ]` while empty, filters the
list with the palette's matcher, best match first within its group; a
group's heading shows only while a command is left under it, and with nothing
left the list says `No command matches`. Its buttons are
`[ Change ] [ Remove ] [ Reset ] [ Reset all ] [ Close ]`, reached with Tab;
Enter still captures a key and Delete still removes one, and typed letters go
to the search, so `R` and `Shift+R` are no longer keys
([map 10:18](https://github.com/jackgeek/climon2/issues/1284#issuecomment-7837461333)).

To remap:

1. Pick a command and press Enter or Change. The screen asks for the new key; Escape
   cancels.
2. It shows the key the terminal sent, with any compatibility warning or
   refusal.
3. If another command has that key, a box asks first: "`Ctrl+Y` is bound to
   Copy session clipboard. Replace it? Copy session clipboard will lose this
   key." with `[ Cancel ] [ Replace ]`, Cancel focused. If that leaves the
   other command with no key, it adds "It will then be reachable only from the
   command palette."
4. Delete or Remove removes a key. Reset restores one command's keys;
   Reset all restores every command's, after its own confirmation.

Remaps are saved in `<climon2 home>/keybindings.toml`, which the TUI writes and
which replaces a command's default keys. It is the only place a command's keys
are saved: `config.toml` holds only the prefix and the take-control key (owner,
2026-12-17, [#1274](https://github.com/jackgeek/climon2/issues/1274); the
`tui.keys.bindings` setting first designed here is gone). The TUI never writes
`config.toml`. The relay's TUI reads the same file. Reset removes the saved
entry.

## Key hints

The TUI shows these key hints: how to open the command palette, in the band
(or the chrome-off status bar), dropped while the annotations editor is open;
the key letters on the links dialog's buttons; and the key in the annotations
editor's `Ctrl+R: Revert field` cue. Every other hint goes: the selector
footer, the take control screen's take-control line, the empty screen's exit
line and the toast jump hint. `tui.show_key_hints` (formerly
`monitor.show_key_hints`) controls only these hints and the first-run toast;
with it off, buttons keep their names and the cue reads `Revert field`.

## First run

Instead of the key introduction opening at start-up, a one-off toast says
"Press Ctrl+P for commands" in Direct mode, or "Press Ctrl+5 then Ctrl+P for
commands" in Prefixed mode, spelled for the actual prefix. After that
only the band's hint remains. `first_run_hint_shown` in
`monitor-preferences.toml` records that this toast was shown, which it counts
as once its title has been drawn, not after its hold.

## Settings

`config.toml` holds the starting key mode:

```toml
[tui.keys]
mode = "direct"
```

`keybindings.toml` holds the keys:

```toml
version = 1

[bindings]
"sessions.large" = ["Ctrl+G", "G"]
"clipboard.copy" = "Ctrl+Y"
"session.delete" = []
```

`bindings` maps a command ID, in quotes, to a key, a list of up to two keys,
or `[]` for none; a command left out keeps its defaults. Key names ignore case, a letter
names its key (`t` and `T` are one key; an upper-case T is `Shift+T`), and the
TUI shows keys as Ctrl, Alt, Shift, then the key in upper case. Modifiers
`Ctrl`, `Ctrl+Shift`, `Alt` and `Alt+Shift` go with letters, `Shift` alone with
letters as a prefix command, and `Ctrl` or `Alt` with the named navigation
keys; `Ctrl+Alt` is refused as AltGr on Windows, and `Alt+Shift+O` because it
looks like the start of another key. On xterm the TUI turns on Alt sending
Escape ([host queries](terminal-queries.md#alt-sends-escape)). The full vocabulary, the
layering of defaults and saved keys, and every error message are in
the [configuration guide](../for-humans/guide/configuration.md#the-terminal-interface-tui);
the saved file is in
[the files the monitor saves](../for-humans/behaviour/monitor/saved-files.md).
