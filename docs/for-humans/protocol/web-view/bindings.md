# bindings

The commands and their keys. A [web view](../../../../GLOSSARY.md#web-monitor)
decides from it what each key press does, as [Keys](README.md#keys) says. See
the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1391](https://github.com/jackgeek/climon2/issues/1391),
[#1395](https://github.com/jackgeek/climon2/issues/1395)).**

## The web monitor sends

Once after [`hello`](hello.md), and again whenever a field changes: a web view
changed the keys with [`binding_set`](binding-set.md),
[`binding_remove`](binding-remove.md) or [`binding_reset`](binding-reset.md).
It is one text message that holds a [JSON](../TERMS.md#json) object with
exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `bindings` |
| `prefix` | text | The [client escape prefix](../../../../GLOSSARY.md#attachment-and-control), as the setting `client.escape_prefix` gives it. |
| `take_control` | text | The key of Take control, as the setting `client.take_control_key` gives it. |
| `commands` | list | Every command of the [monitor library](../../../../crates/climon2-monitor/README.md), in the order of its table. |
| `notice` | text or null | What is wrong with the saved key bindings file. Text over 300 [bytes](../TERMS.md#byte) as JSON is cut and ends with `…`. Null when nothing is, or no longer. |

A command has exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `id` | text | The command's ID, such as `sessions.next`. |
| `name` | text | The command's name, as the command palette shows it: `Next session`. |
| `group` | text | The heading that the key bindings screen lists it under: `Monitor`, `Sessions`, `Session`, `Screen`, `Links` or `Links dialog`. |
| `session` | text or null | The session the command acts on. `target` is the session of the highlighted row while a list of sessions has the keyboard, and otherwise the selected session. `selected` is always the selected session. Null when the command acts on none. |
| `scope` | text | Where its keys act: `everywhere`, `placeholder` (the [take control screen](../../../../GLOSSARY.md#attachment-and-control)), `annotations_editor` or `links_dialog`. |
| `source` | text | Where its keys come from, or that it has none: a `source` of the next table. |
| `ignored` | true or false | Whether the saved key bindings file has an entry for it that cannot be used. |
| `keys` | list | Its keys. Empty when it has none. |

A key has exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `key` | text | The key's name, such as `Ctrl+S` or `Alt+Down`. |
| `source` | text | Where it comes from: `default`, `settings` for one that a setting gives, `saved` for the saved key bindings file, or `fixed` for one that nobody can change. |
| `warnings` | list of text | Why the key may not work everywhere. Usually empty. |

## Rules

- Key names are spelled as the
  [configuration guide](../../guide/configuration.md) spells them, with a
  letter in upper case. `Shift` is named when it is part of the key.
- The keys are the defaults with the user's saved key bindings file,
  `keybindings.toml`, over them. The web monitor reads the file once, when it
  starts. What a terminal monitor changes there later, no web view is told
  until the web monitor starts again.
- What is wrong in the file never refuses a start or a restart for an upgrade.
  An entry that is not valid is ignored and its command keeps its defaults.
  The other entries hold. The web monitor says the first problem on its
  terminal and in `notice`. Its log says only that there is one. `ignored`
  marks each command whose entry is not valid.
- `ignored` is false again once a web view changes or resets that command.
  `notice` is null from the first such change on, or from the first change
  that is saved when the file as a whole could not be used.
- One key never has two commands in one `scope`. The same key may have
  another command where only that screen or dialog hears it.
- A command that the page cannot run is listed too. Its key still belongs to
  it: the page does not type it.
- In a text field of the page, the keys that edit text there are the
  browser's, although a command has them. [Keys](README.md#keys) says more.
- It has no answer.

## Example

```text
<- {"type":"bindings","prefix":"Ctrl+5","take_control":"T","commands":[
    {"id":"sessions.next","name":"Next session","group":"Sessions",
     "session":null,"scope":"everywhere","source":"default","ignored":false,
     "keys":[
     {"key":"Alt+Down","source":"default","warnings":[]},
     {"key":"Down","source":"default","warnings":[]}]},
    {"id":"exit","name":"Exit the monitor","group":"Monitor",
     "session":null,"scope":"everywhere","source":"saved","ignored":false,
     "keys":[
     {"key":"Alt+X","source":"saved",
      "warnings":["May not work on macOS unless Option sends Alt"]}]},…],
    "notice":null}
```
