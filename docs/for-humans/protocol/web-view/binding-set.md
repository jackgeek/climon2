# binding_set

A web view gives a command another key. There is one set of keys, which every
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
| `type` | text | `binding_set` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `command` | text | The command's ID, as [`bindings`](bindings.md) has it. |
| `key` | text | The key's name, spelled as `bindings` spells it: `Ctrl+S`. |
| `replace` | true or false | Whether the key is taken from another command that has it. |

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the key is bound and saved. Otherwise one of the codes below. |

| `code` | `text` | When |
|---|---|---|
| `invalid` | Why, in the terminal monitor's words, such as `Tab moves between areas`. | No command may have the key, or the keys of this command cannot be changed. |
| `conflict` | The ID of the command that has the key. | `replace` is false, and another command has the key where this one's would act. |
| `not_saved` | Why, as the operating system says it. | The key is bound, and could not be written to the file. |

Then every web view, this one too, gets the new [`bindings`](bindings.md), if
they changed.

## Rules

- A command has two keys at most. A new key goes beside the first and takes the
  place of a second.
- With `replace` true, the key is taken from whichever command has it when the
  request is read. The page asks its user first, with the command that a
  `conflict` named. That can be another command by then, if another web view
  changed the keys meanwhile.
- With `invalid` and `conflict` nothing is changed or written.
- The key of Take control is the setting `client.take_control_key`, and the
  keys of the commands that move between areas are fixed. A request for one
  of these is `invalid`.
- A `key` that names no key is `invalid`, not a protocol violation: the page
  sends what its user pressed, and the web monitor judges it.
- A key that a browser uses or keeps for itself is not refused, and `bindings`
  has no warning for it. The page tells its user, because it knows the
  browser.
- A key that the command has already is not written again, and its `result` has
  no error.
- With `not_saved` the change applies all the same, in every web view, until
  the web monitor stops. Sending the same request again does not try to save it
  again, because the command has the key.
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
-> {"type":"binding_set","id":4,"command":"exit","key":"Ctrl+K","replace":false}
<- {"type":"result","id":4,"error":{"code":"conflict","text":"session.delete"}}
-> {"type":"binding_set","id":5,"command":"exit","key":"Ctrl+K","replace":true}
<- {"type":"result","id":5,"error":null}
<- {"type":"bindings",…}
```
