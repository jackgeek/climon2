# relay_pair

A [web view](../../../../GLOSSARY.md#web-monitor) has the web monitor pair with a relay: a new one, by its address, or a remembered one that forgot this monitor. The [pairing](../../../../GLOSSARY.md#monitor-links) is made by the web monitor, on the serving machine, with the PIN of the [link invitation](../../../../GLOSSARY.md#monitor-links) that the relay shows. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1409](https://github.com/jackgeek/climon2/issues/1409)).**

## The web view sends

When its user submits the pairing form of the links dialog. It is one text
message that holds a [JSON](../TERMS.md#json) object with exactly these
fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `relay_pair` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `relay` | text or null | To pair again with a remembered relay: its key, as 64 lowercase hexadecimal digits. The web monitor uses the address that it remembers. Null for a new relay. |
| `address` | text or null | For a new relay: the address that reaches it, of at most 255 [bytes](../TERMS.md#byte). Null when `relay` is given. |
| `pin` | text | The PIN as typed. It is 8 digits. Hyphens and spaces in it are ignored. |

## The web monitor answers

One [`result`](result.md), when the pairing has ended. Refused, it has
exactly the fields `type`, `id` and `error`. Paired, it is a text message
with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | null | |
| `relay` | text | The key of the relay that was paired with, as in [`relays`](relays.md). |
| `name` | text | The name that the relay is remembered by now. |
| `suggested` | text | The name that the relay suggests for itself. |
| `fingerprint` | text | The [key fingerprint](../../../../GLOSSARY.md#monitor-links) of the relay, for the user to compare with the relay's own screen. |
| `known` | true or false | True when the relay was remembered already, and so keeps its name. A web view asks for a name only when it is false. |

## Rules

- A pairing takes as long as the relay takes to answer. Other requests of
  the web view are read and answered meanwhile.
- The pairing belongs to the web monitor once it is asked for. It ends the
  same whether or not the web view that asked stays connected. A web view
  that is gone is sent no `result`: it reads in its next `relays` whether
  the relay is there.
- One pairing runs at a time, for the whole web monitor. `busy`: one runs
  already, from this web view or another. `text` is
  `a pairing is already under way`. Nothing is begun, and the web view keeps
  its form as its user filled it.
- `invalid`: there is no address, or `pin` is not a PIN. `text` says which.
  Nothing is begun.
- `gone`: `relay` names no remembered relay.
- `unavailable`: the pairing was begun and failed, as with a wrong PIN or a
  relay that cannot be reached. `text` says why, in the monitor library's
  words.
- The PIN is used for this one pairing. The web monitor keeps it nowhere
  afterwards and writes it in no record, at any level of detail. A web view
  shows a mark for each digit, keeps the PIN nowhere in the browser, and
  clears its field when its connection is lost.
- The PIN crosses the connection between the browser and the web monitor.
  Whoever provides that connection, where it is not the serving machine's
  own, could see it. A web view says so beside the field.
- The web monitor records the request in its general log when it ends,
  paired or not, with the browser ID and the name of the
  [paired browser](../../../../GLOSSARY.md#web-monitor) that asked. A relay
  that was paired with is also one line on the serving machine's terminal.
  A request that is refused as `busy` while a pairing of the same web view
  runs is not recorded.
- Every web view is sent the new row in `relays`. No toast is raised.
- Like every request, it is never sent again.
- Both `relay` and `address` given closes the socket with code 4007, as does
  a `relay` that is not 64 lowercase hexadecimal digits, an `address` of
  more than 255 bytes, an `id` that does not rise, and a field that is
  missing, unknown, given twice or of another type. Nothing is begun.

## Example

A new relay is paired with, and then named:

```text
-> {"type":"relay_pair","id":9,"relay":null,"address":"buildbox.lan:7222","pin":"…"}
<- {"type":"result","id":9,"error":null,"relay":"9f3a…","name":"buildbox",
    "suggested":"buildbox","fingerprint":"1a2b-3c4d-5e6f-7a8b","known":false}
<- {"type":"relays","rows":[{"relay":"9f3a…","name":"buildbox", …}],"notice":false}
```

A second pairing while one runs:

```text
-> {"type":"relay_pair","id":3,"relay":null,"address":"desk.lan:7222","pin":"…"}
<- {"type":"result","id":3,"error":{"code":"busy",
    "text":"a pairing is already under way"}}
```
