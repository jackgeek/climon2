# relay_forget

A [web view](../../../../GLOSSARY.md#web-monitor) forgets one relay, which ends the [pairing](../../../../GLOSSARY.md#monitor-links) with it. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1409](https://github.com/jackgeek/climon2/issues/1409)).**

## The web view sends

When its user confirms the dialog that names the relay and says what will happen. It is one text message that holds a [JSON](../TERMS.md#json) object
with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `relay_forget` |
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

- The link to the relay closes if one is up, its sessions leave
  [`sessions`](sessions.md), and its row leaves `relays`. Linking with it
  again needs a new pairing.
- The web monitor also prints one line on the serving machine's terminal,
  with the relay's name and the browser that asked.
- A web view that has a form open for the relay closes it and tells its
  user that the relay is no longer remembered.
- `unavailable`: it could not be forgotten now. `text` says why.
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
-> {"type":"relay_forget","id":9,"relay":"9f3a…"}
<- {"type":"result","id":9,"error":null}
<- {"type":"relays","rows":[],"notice":false}
```
