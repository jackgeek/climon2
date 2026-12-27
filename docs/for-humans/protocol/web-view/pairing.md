# pairing

The pairing of another browser that this
[web view](../../../../GLOSSARY.md#web-monitor)'s
[paired browser](../../../../GLOSSARY.md#web-monitor) started, as it stands
now. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1359](https://github.com/jackgeek/climon2/issues/1359)).**

## The web monitor sends

Once after [`hello`](hello.md), as the last of the state messages, and again
whenever what it shows changes. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `pairing` |
| `pairing` | object or null | Null when this paired browser has no pairing under way. Otherwise one of the two objects below. |

While the pairing waits for the new browser to enter the
[pairing code](../../../../GLOSSARY.md#web-monitor):

| Field of `pairing` | Type | Meaning |
|---|---|---|
| `state` | text | `code` |
| `address` | text | The [address](README.md#shared-terms) the pairing is for. Its code is good there and nowhere else. |
| `code` | text | The pairing code: 8 characters, to be shown as two groups of four. |
| `expires_ms` | whole number | The milliseconds the code had left when this message was made. |

Once a browser has entered the code:

| Field of `pairing` | Type | Meaning |
|---|---|---|
| `state` | text | `check` |
| `address` | text | The address the new browser used. |
| `check_number` | text | The [check number](../../../../GLOSSARY.md#web-monitor) of the new browser's key: six digits, to be compared with the six that browser shows. |
| `suggested_name` | text | The name the new browser gave itself, as plain text. |

## Rules

- It reaches every web view of the paired browser that started the pairing:
  the one that sent [`pairing_start`](pairing-start.md), each other one that
  is connected, and each that connects while the pairing is under way. A
  paired browser is one key at one address.
- A web view of any other paired browser is told null. Nothing it is sent
  holds another browser's pairing code or check number.
- It is sent when the pairing starts, when a browser has entered the code and
  when the pairing ends, and not as `expires_ms` falls. The page counts the
  time down itself. A web view that connects later gets the time left then.
- Each message replaces the one before it. A web view that is behind gets
  the newest alone.
- The pairing does not belong to a connection. It stays under way when the
  web view that started it loses its connection, and it is cancelled when its
  paired browser has had no web view connected for five minutes.
- Null after a pairing does not say how it ended. A pairing that ended with
  nobody paired is followed by a [`notice`](notice.md) that says why.
- A pairing that `c2 web pair` started is in no `pairing` message.
- It has no answer.

## Example

```text
<- {"type":"pairing","pairing":null}
-> {"type":"pairing_start","id":1,"address":"http://localhost:7280"}
<- {"type":"result","id":1,"error":null}
<- {"type":"pairing","pairing":{"state":"code",
    "address":"http://localhost:7280","code":"7KQ2MZ4T","expires_ms":120000}}
<- {"type":"pairing","pairing":{"state":"check",
    "address":"http://localhost:7280","check_number":"249807",
    "suggested_name":"Safari, iPhone"}}
```
