# binding_remove

A web view takes a key from a command. There is one set of keys, which every
[web view](../../../../GLOSSARY.md#web-monitor) shares. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1395](https://github.com/jackgeek/climon2/issues/1395)).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `binding_remove` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `command` | text | The command's ID, as [`bindings`](bindings.md) has it. |
| `key` | text | The key's name, as `bindings` has it. |

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the command does not have the key, and that is saved. Otherwise one of the codes below. |

| `code` | `text` | When |
|---|---|---|
| `invalid` | Why, in the terminal monitor's words, such as `Its key is fixed`. | The keys of this command cannot be changed. Nothing is changed or written. |
| `not_saved` | Why, as the operating system says it. | The key is removed, and that could not be written to the file. |

Then every web view, this one too, gets the new [`bindings`](bindings.md), if
they changed.

## Rules

- A command that does not have the key needs nothing: the `result` has no
  error, and nothing is written. So two web views may remove the same key at
  the same time.
- A command with no key left keeps none until it is given one or
  [reset](binding-reset.md). The command palette still reaches it.
- With `not_saved` the change applies all the same, in every web view, until
  the web monitor stops. Sending the same request again does not try to save it
  again, because the key is gone.
- The keys are saved in `keybindings.toml` in the climon2 home, and only the
  entries that the request changes are written. A terminal monitor reads that
  file when it starts, so one that runs keeps its keys until then.
- A `command` that names no command, an `id` that does not rise, and a field
  that is missing, unknown or given twice close the socket with code 4007.
  Nothing is changed or written.
- The web monitor reads nothing more from a web view until it has taken the
  `result` of its last request. Requests may still be sent without waiting:
  they are answered in order.

## Example

```text
-> {"type":"binding_remove","id":6,"command":"sessions.next","key":"Down"}
<- {"type":"result","id":6,"error":null}
<- {"type":"bindings",…}
```
