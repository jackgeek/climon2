# relay_reconnect

A [web view](../../../../GLOSSARY.md#web-monitor) has the [monitor link](../../../../GLOSSARY.md#monitor-links) to one relay dialled again. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1409](https://github.com/jackgeek/climon2/issues/1409)).**

## The web view sends

When its user runs Reconnect on a relay in the links dialog. It is one text message that holds a [JSON](../TERMS.md#json) object
with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `relay_reconnect` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `relay` | text | The relay's key, as 64 lowercase hexadecimal digits: `relay` of its row of [`relays`](relays.md). |

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when it was done. Otherwise `code` and `text`, as the rules below say. |

What becomes of the relay is told to every web view, in `relays`.

## Rules

- The row of the relay says in `commands` whether `reconnect` applies now.
- A `result` without an error proves that the link is being dialled. It does
  not prove that the link came up: the relay's row says how it stands.
- `unavailable`: it cannot be dialled now, as for a relay that must be paired
  with again first. `text` says why.
- `gone`: no relay with that key is remembered. Another web view or another
  monitor may have forgotten it. `text` is
  `this relay is no longer remembered`.
- The web monitor records the request in its general log, done or not, with
  the browser ID and the name of the
  [paired browser](../../../../GLOSSARY.md#web-monitor) that asked.
- Like every request, it is never sent again. A web view whose connection
  was lost before the `result` reads in its next [`relays`](relays.md) how
  the relay stands.
- A `relay` that is not 64 lowercase hexadecimal digits closes the socket
  with code 4007, as does an `id` that does not rise, and a field that is
  missing, unknown, given twice or of another type. Nothing is changed.

## Example

```text
-> {"type":"relay_reconnect","id":8,"relay":"9f3a…"}
<- {"type":"result","id":8,"error":null}
<- {"type":"relays","rows":[{"relay":"9f3a…","name":"desk","down":false,
    "state":"dialling", …}],"notice":false}
```
