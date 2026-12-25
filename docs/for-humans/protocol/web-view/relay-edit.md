# relay_edit

A [web view](../../../../GLOSSARY.md#web-monitor) changes the name that a relay is remembered by, the address that reaches it, or both. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1409](https://github.com/jackgeek/climon2/issues/1409)).**

## The web view sends

When its user saves the form of an edit, or names a relay that was just
paired with. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `relay_edit` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `relay` | text | The relay's key, as 64 lowercase hexadecimal digits: `relay` of its row of [`relays`](relays.md). |
| `name` | text or null | The new name, of at most 255 [bytes](../TERMS.md#byte). Null leaves the name as it is. |
| `address` | text or null | The new address, of at most 255 bytes. Null leaves the address as it is. |

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when it was done. Otherwise `code` and `text`, as the rules below say. |

What becomes of the relay is told to every web view, in `relays`.

## Rules

- A web view sends only what its user changed. With both fields null nothing
  is changed, and the answer has no error.
- `invalid`: the monitor library refuses the name or the address, as it does
  a name that another relay has. `text` says why. Nothing is changed.
- A new address is used the next time the link is dialled.
- `unavailable`: it could not be saved now. `text` says why.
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
- A `name` or an `address` of more than 255 bytes closes the socket with
  code 4007 too.

## Example

A relay is renamed. Then another web view tries to edit a relay that was
forgotten meanwhile:

```text
-> {"type":"relay_edit","id":4,"relay":"9f3a…","name":"buildbox","address":null}
<- {"type":"result","id":4,"error":null}
<- {"type":"relays","rows":[{"relay":"9f3a…","name":"buildbox", …}],"notice":false}
```

```text
-> {"type":"relay_edit","id":2,"relay":"41c0…","name":null,"address":"10.0.0.3:7222"}
<- {"type":"result","id":2,"error":{"code":"gone",
    "text":"this relay is no longer remembered"}}
```
