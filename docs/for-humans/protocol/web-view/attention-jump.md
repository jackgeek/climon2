# attention_jump

A web view goes to the newest session that needs attention. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1397](https://github.com/jackgeek/climon2/issues/1397)).**

## The web view sends

At any time after [`hello`](hello.md), when its user asks for the attention
jump. It is one text message that holds a [JSON](../TERMS.md#json) object with
exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `attention_jump` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |

It names no session. What the web view was told may be past, so the web
monitor finds the session when it takes the request.

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when a session is selected. Otherwise `code` and `text`, as the rules below say. |

Then a [`selection`](selection.md) that names the session, if the web view was
on another one, and a [`show`](show.md) once the web monitor controls it.

## Rules

- The session is the connected one that
  [needs attention](../../../../GLOSSARY.md#status-and-attention) and whose
  status its session daemon changed last. It may be another
  machine's, and it may be the one that the web view shows already.
- It is selected and taken as [`session_select`](session-select.md#rules)
  selects and takes one, with the same rules for control, for other web views,
  for input and for what the paired browser showed last.
- Its attention is acknowledged once the web view views it. A panel that the
  jump was made in does not end that. A `covered` [`report`](report.md) after
  the jump does.
- `unavailable`: no connected session needs attention. `text` says so in the
  monitor library's words, and nothing changes. A web view therefore closes
  its panels only when the `result` has no error.
- A `result` without an error proves that the session is this web view's
  selection. It does not prove that control was granted, or that anything was
  acknowledged.
- The web monitor reads no further message from the web view until it has
  sent the `result`.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type close the socket with code 4007. Nothing is
  selected.

## Example

One session needs attention, and after it none:

```text
-> {"type":"attention_jump","id":4}
<- {"type":"result","id":4,"error":null}
<- {"type":"selection","session":"0b7c…","view":"live","control":"acquiring",
    "message":null,"older_omitted":false}
-> {"type":"attention_jump","id":5}
<- {"type":"result","id":5,"error":{"code":"unavailable",
    "text":"No sessions need attention"}}
```
