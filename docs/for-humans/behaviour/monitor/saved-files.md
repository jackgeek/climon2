# Files the monitor saves

**Agreed specification, partly implemented**, from
[Specify the tui settings and the preference and key binding files](https://github.com/jackgeek/climon2/issues/614),
part of the redesigned monitor interface whose design record is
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
small_width = 32
chrome = true
drawers_hidden = false
bell = true
first_run_hint_shown = true
```

| Field | Values | When missing | Changed by |
|---|---|---|---|
| `version` | A whole number, at least 1 | The file is broken | Every write; this release writes 1 |
| `key_mode` | `"direct"` or `"prefixed"` | `tui.keys.mode` | The key mode commands ([keys](keys.md#key-modes)) |
| `sessions_drawer` | `"hidden"` or `"small"` | `"hidden"` | Opening and closing the drawer ([sessions drawer](sessions-drawer.md#states-focus-and-saving)) |
| `small_width` | A whole number of cells, 8 to 65535 | The small width setting | `+`, `-` and dragging the drawer's edge |
| `chrome` | `true` or `false` | `true` | "Toggle chrome" ([chrome](chrome.md#chrome-on-and-off)) |
| `drawers_hidden` | `true` or `false` | `false` | "Hide all drawers" ([chrome](chrome.md#hiding-every-drawer)) |
| `bell` | `true` or `false` | `true` | "Toggle bell" ([toasts](toasts.md#the-bell)) |
| `first_run_hint_shown` | `true` or `false` | `false` | The first-run toast ([keys](keys.md#key-hints-and-the-first-run-toast)) |

`small_width` is saved in cells, even when the setting is a percentage, and is
kept within the drawer's limits each time the drawer is drawn. There is no
command to forget it: removing the line from the file brings back the setting.

## The saved key bindings file

```toml
version = 1

[bindings]
"clipboard.copy" = ["Ctrl+Y"]
"session.delete" = []
```

`bindings` maps a command ID, in quotes, to a key or a list of up to two
keys, written as the
[configuration guide](../../guide/configuration.md#the-terminal-interface-tui)
says; `[]` means no keys. This file is the only place a command's keys are
saved: `config.toml` holds only the escape prefix and the take-control key. A single key, such as
`"links.open" = "Ctrl+L"`, is the same as a list of that one key,
`["Ctrl+L"]`. The key bindings screen adds or
changes a command's entry when a key is captured or deleted, and removes it
when the command is reset. A saved entry replaces the command's default keys, and takes its keys
from any other command that had them.

## Versions

Both files start at version 1. Later versions only add fields, so a release
reads a file of any version, ignoring the fields it does not know.

## Reading

The monitor reads both files once, at start-up. A missing file means nothing
is saved.

- A file that is not valid TOML, or whose `version` is missing or not a whole
  number of at least 1, counts as missing.
- In the preferences file, a field with the wrong type or a value out of
  range takes its default; the other fields are kept.
- In the saved key bindings file, an entry is ignored, and its command keeps
  its default keys, when it is not a key or a list of up
  to two keys, holds a key that is not valid or cannot be bound, names
  `session.take_control`, or shares a key with another saved entry. A saved
  key that is the current prefix is dropped from its entry.

Each file with a problem shows one notice toast at start-up, naming the first
problem: `Monitor preferences: <problem>; using defaults`, or
`Saved key bindings: <problem>; using defaults for <command>`. The key
bindings screen shows an ignored entry's command with the source `default`.

## Writing

The monitor writes a file only when a choice changes. A width changed with `+`
or `-` is saved at each press, and a drag when it ends.

1. It reads the file again.
2. It changes only the field or command entry that changed, keeping comments,
   layout and anything it does not know. When the file is missing or counts
   as missing, it starts a new one with every current value.
3. It writes a new file that only the user can read, then renames it over the
   old one.

So two monitors running on one home keep each other's other choices. A
running monitor does not pick up a choice another one saves.

When a write of the preferences file fails, a notice toast says
`Could not save preferences: <reason>`. When a write of the saved key bindings
file fails, the [key bindings screen](keys.md#key-bindings-screen), the only
place that writes it, says `Could not save key bindings: <reason>`, and no
toast is shown. Either way the new choice still holds for the rest of the
run.

## Today's monitor

Today's monitor reads and writes the preferences file as this page says,
and shows its problems and failed writes as notice toasts. The saved key
bindings file's problem is a notice toast at start-up and also shows on the
key bindings screen, where a failed write of that file shows too.

## Acceptance

SET-01 to SET-08 in the
[acceptance matrix](acceptance.md#settings-and-saved-files-redesigned-interface).
