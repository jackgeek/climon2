# relay_disconnect

A [web view](../../../../GLOSSARY.md#web-monitor) closes the [monitor link](../../../../GLOSSARY.md#monitor-links) to one relay, which stays remembered. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1409](https://github.com/jackgeek/climon2/issues/1409)).**

## The web view sends

When its user runs Disconnect on a relay in the links dialog. It is one text message that holds a [JSON](../TERMS.md#json) object
with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `relay_disconnect` |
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

- The row of the relay says in `commands` whether `disconnect` applies now.
  The web monitor judges the request as the relay stands when it arrives.
- A disconnected link stays closed until a `relay_reconnect`. It is not
  counted as down, and raises no toast.
- `unavailable`: it could not be done now. `text` says why.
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
-> {"type":"relay_disconnect","id":7,"relay":"9f3a…"}
<- {"type":"result","id":7,"error":null}
<- {"type":"relays","rows":[{"relay":"9f3a…","name":"desk","down":false,
    "state":"link_disconnected", …}],"notice":false}
```
