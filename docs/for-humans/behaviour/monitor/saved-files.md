# Files the monitor saves

**Agreed specification, implemented**, from
[Specify the tui settings and the preference and key binding files](https://github.com/jackgeek/climon2/issues/614),
part of the monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). The settings themselves, including how
keys are written, are in the
[configuration guide](../../guide/configuration.md#the-terminal-interface-tui).
[Chrome](chrome.md), the [sessions drawer](sessions-drawer.md),
[keys](keys.md) and [toasts](toasts.md) say when each choice changes.

## Terms

A **preference** is a choice the user makes in the monitor that it remembers
between runs. The **preferences file** is
`<climon2 home>/monitor-preferences.toml`, and the **saved key bindings file**
is `<climon2 home>/keybindings.toml`. Both are [TOML](https://toml.io/en/v1.0.0)
files the monitor writes; a user may edit them too. climon2 writes
`config.toml` only when you run `c2 config set` or `c2 config unset`, and the
settings there never change these files.

## The preferences file

```toml
version = 1
key_mode = "direct"
sessions_drawer = "small"
sessions_drawer_collapsed = false
small_width = 32
chrome = true
drawers_hidden = false
bell = true
first_run_hint_shown = true
tip_attention_jump_shown = 2
tip_name_and_colour_shown = 1
tip_snapshot_mode_shown = 0
tip_machine_links_shown = 0
tip_vscode_title_shown = 0
```

The **preferences registry**
([`preferences.rs`](../../../../crates/climon2-core/src/preferences.rs)) is the
one list of these fields. The table below is generated from it, and tests hold
the monitor's reader and writer to it.

<!-- The table below is generated from the preferences registry. -->

| Field | Values | When missing | Changed by |
|---|---|---|---|
| `version` | A whole number, at least 1 | The file counts as missing | A write, which raises it to 1, this release's version, and never lowers it |
| `key_mode` | `"direct"` or `"prefixed"` | The setting `tui.keys.mode` | The key mode commands ([keys](keys.md#key-modes)) |
| `sessions_drawer` | `"hidden"` or `"small"` | `"hidden"` | Opening and closing the drawer ([sessions drawer](sessions-drawer.md#states-focus-and-saving)) |
| `sessions_drawer_collapsed` | `true` or `false` | `false` | "Toggle collapsed sessions drawer" ([sessions drawer](sessions-drawer.md#the-collapsed-drawer)); the [focus commands](keys.md#areas-and-tab) clear it |
| `small_width` | A whole number, 8 to 65535 | The setting `tui.chrome_dimensions.session_drawer.small.width` | `+`, `-` and dragging the drawer's edge |
| `chrome` | `true` or `false` | `true` | "Toggle chrome" ([chrome](chrome.md#chrome-on-and-off)) |
| `drawers_hidden` | `true` or `false` | `false` | "Hide all drawers" ([chrome](chrome.md#hiding-every-drawer)) |
| `bell` | `true` or `false` | `true` | "Toggle bell" ([toasts](toasts.md#the-bell)) |
| `first_run_hint_shown` | `true` or `false` | `false` | The first-run toast ([keys](keys.md#key-hints-and-the-first-run-toast)) |
| `tip_attention_jump_shown` | A whole number, 0 to 65535 | `0` | Each showing of the [tip](toasts.md#tips) about jumping to a session that needs attention |
| `tip_name_and_colour_shown` | A whole number, 0 to 65535 | `0` | Each showing of the tip about naming and colouring a session |
| `tip_snapshot_mode_shown` | A whole number, 0 to 65535 | `0` | Each showing of the tip about Snapshot mode |
| `tip_machine_links_shown` | A whole number, 0 to 65535 | `0` | Each showing of the tip about linking another machine |
| `tip_vscode_title_shown` | A whole number, 0 to 65535 | `0` | Each showing of the tip about VS Code's terminal tab |

<!-- End of the generated table. -->

`small_width` is saved in cells, even when the setting is a percentage, and is
kept within the drawer's limits each time the drawer is drawn. There is no
command to forget it: removing the line from the file brings back the setting.

The setting `tui.chrome_dimensions.session_drawer.small.min_width` floors only
a percentage width, so a `small_width` saved in cells may be under it. A host
too narrow for the small drawer shows it
[collapsed](sessions-drawer.md#small-hosts) and changes neither `small_width`
nor `sessions_drawer_collapsed`.

`sessions_drawer_collapsed` is kept apart from `sessions_drawer`, as
`drawers_hidden` is, so the drawer's state and whether it is collapsed are
saved separately. A file without the field shows the small drawer as before.

Each `tip_…_shown` field counts how often one [tip](toasts.md#tips) has shown.
A tip at 2 or more shows no more; setting its count to `0`, or removing the
line, brings it back. A tip this release does not have keeps its count, as
[any name a release does not know](#compatibility-across-releases) does.

## The saved key bindings file

```toml
version = 1

[bindings]
"clipboard.copy" = ["Ctrl+Y"]
"session.delete" = []
```

A **command ID** is the fixed name of a [command](keys.md#terms), such as
`session.delete`. The **command ID registry**
([`commands.rs`](../../../../crates/climon2-core/src/commands.rs)) is the one
list of them for this file. The
[keyboard design](../../../tui/keyboard.md#commands-and-default-keys) lists
each with its name and default keys, and tests hold that list, the monitor's
commands and the file's reader to the registry.

`bindings` maps a command ID, in quotes, to a key or a list of up to two
keys, written as the
[configuration guide](../../guide/configuration.md#the-terminal-interface-tui)
says; `[]` means no keys. This file is the only place a command's keys are
saved: `config.toml` holds only the escape prefix and the take-control key.
A single key, such as `"links.open" = "Ctrl+L"`, is the same as a list of that
one key,
`["Ctrl+L"]`. The key bindings screen adds or changes a command's entry when a
key is captured or deleted, and removes it when the command is reset, even an
entry the monitor [ignores](#reading). A saved entry replaces the command's
default keys, and takes its keys from any other command that had them.

## Compatibility across releases

A file written by any release loads in any other, older or newer, and no
release damages what another wrote. Both files follow the rules of
[ADR 0022](../../../adr/0022-config-toml-compatibility.md):

- **A name is never dropped or changed.** A field or a command ID keeps its
  name, type and meaning in every release. A redesign adds a new one.
- **One no longer used is retired.** A file may keep it with any value; it is
  ignored without a notice, and its name is never used again. No field and no
  command ID has been retired yet.
- **Allowed values may widen, never narrow.** Defaults are free to change.
- **What a release does not know is ignored,** and every write keeps it.
- **`version` never goes down.** Both files start at version 1, and a release
  reads a file of any version. A write raises a version lower than the
  release's own and keeps a higher one.

A value that only a newer release knows, such as a third `sessions_drawer`
state, is out of range to an older one: the field takes its default, with a
notice, and the value stays in the file until the user changes that choice.

In the saved key bindings file, that means:

- **An entry for a command the release does not have,** because it is unknown
  or retired, shows no notice and takes no key from any other command. No
  write removes it, not even a reset of every command.
- **An entry with a key only a newer release can bind** is ignored with a
  notice, because the monitor cannot tell it from a typing mistake. It stays
  in the file until the user changes or resets that command, or resets every
  command.

## Reading

The monitor reads both files once, at start-up. A missing file means nothing
is saved.

- A file that is there but cannot be read does not count as missing, because
  the monitor does not know what it holds. It uses the defaults for that run,
  and [never replaces the file](#a-file-that-cannot-be-read).
- A file that was read but is not valid TOML, or whose `version` is missing or
  not a whole number of at least 1, counts as missing. It is left as it is
  until the next save ([writing](#writing)).
- In the preferences file, a field with the wrong type or a value out of
  range takes its default; the other fields are kept.
- In the saved key bindings file, a known command's entry is ignored, and the
  command keeps its default keys, when the entry is not a key or a list of up
  to two keys, holds a key that is not valid or cannot be bound, names
  `session.take_control` or a [focus command](keys.md#areas-and-tab), whose key
  is fixed, or shares a key with another saved entry. A saved key that is the
  current prefix is dropped from its entry. No release could
  bind `Tab` or `Shift+Tab`, so an entry that names one was always ignored;
  the notice now says why, as in
  `exit: Tab cannot be bound: Tab moves between areas`. Every other entry in
  the file keeps its meaning.

Each file with a problem shows one notice toast at start-up, naming the first
problem: `Monitor preferences: <problem>; using defaults`, or
`Saved key bindings: <problem>; using defaults for <command>`. For a file that
cannot be read or counts as missing, the second ends at `using defaults`. The
key bindings screen shows an ignored entry's command with the source
`default`, or `fixed` for a focus command. Resetting that command removes the
entry, and so its notice at the next start, even though its keys stay the same.

### A file that cannot be read

On Windows another program, such as a virus scanner, an indexer or a backup
tool, can refuse a read or a replace of a file for as long as it has it open.
The monitor then tries again for up to a second, as climon2 does for its
[private key files](../../../adr/0013-windows-link-security.md). A start waits one
second for both files together, not one each, and before it changes the
terminal. On macOS and Linux no program can do this, so nothing is tried again.

A file that still cannot be read, for this or any other reason, such as its
permissions or a folder in its place, is left alone for the whole run:

- At start-up the notice names the reason:
  `Monitor preferences: cannot read monitor-preferences.toml: <reason>; using defaults`,
  or `Saved key bindings: cannot read keybindings.toml: <reason>; using defaults`.
- A choice the user makes holds for the rest of the run and is not saved. The
  monitor says so as for any [failed write](#writing), with the reason
  `<file> could not be read when the monitor started`.
- This stays so when the file can be read again, because this run's choices
  started from the defaults and not from the file. Other monitors read and
  write it as usual, and the next start reads it.
- The [first-run toast](keys.md#key-hints-and-the-first-run-toast) may show,
  as it does by default. That it has shown is not saved either, and gives no
  notice, since the user chose nothing.
- No [tip](toasts.md#tips) shows, because the file may say that every tip has
  shown twice.

The other file is not affected: it is read and saved as usual.

## Writing

The monitor writes a file only when a choice changes. A width changed with `+`
or `-` is saved at each press, and a drag when it ends.

1. It reads the file again. When the file is there but cannot be read, the
   write fails and the file is not replaced. The next write tries again.
2. It changes only the field or command entry that changed, and `version` when
   it is lower than the release's own. Every other byte stays as it was:
   comments, layout, line endings and anything the release does not know. An
   entry that is removed takes any comment on its own line with it. When
   the file is missing or counts as missing, it starts a new one with every
   current value. Only where a user has written `bindings` inline or with
   dotted keys, or a field or an entry as a table, can the write change the
   layout elsewhere; it still keeps every other value.
3. It writes a new file that only the user can read, beside the old one.
4. When the old file counts as missing but is there, it may be another
   release's, or a mistake the user can repair. The monitor keeps it as a
   **backup** beside the new file, with its contents and permissions: the
   file's name with `.1.bak` after it, such as `monitor-preferences.toml.1.bak`,
   or the next number that is free. A later backup never overwrites an earlier
   one, and the monitor never reads or removes a backup.
5. It renames the new file over the old one. When the backup could not be made,
   the old file is not replaced and the write fails.

On Windows one write waits up to a second in all for a program that holds the
file, and then fails.

So two monitors running on one home keep each other's other choices. A
running monitor does not pick up a choice another one saves. A tip's count is
one such: two monitors that share the same tip at the same time save one
showing, not two.

When a write of the preferences file fails, a notice toast says
`Could not save preferences: <reason>`. When a write of the saved key bindings
file fails, the [key bindings screen](keys.md#key-bindings-screen), the only
place that writes it, says `Could not save key bindings: <reason>`, and no
toast is shown. Either way the new choice still holds for the rest of the
run.

## Where problems show

The preferences
file's problems and failed writes are notice toasts. The saved key bindings
file's problem is a notice toast at start-up and also shows on the key bindings
screen, where a failed write of that file shows too.

## Acceptance

SET-01 to SET-08 in the
[acceptance matrix](acceptance.md#settings-and-saved-files-redesigned-interface).
