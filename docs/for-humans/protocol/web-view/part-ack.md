# part_ack

The web monitor has taken parts of a [`paste`](paste.md), so the web view may
send more. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1376](https://github.com/jackgeek/climon2/issues/1376)) for a paste. The
one that a page sends, for a clipboard copy or a snapshot, comes with the
tickets of those.**

## The web monitor sends

After it took a [`part`](part.md) that is not the last of its paste. It is one
text message that holds a [JSON](../TERMS.md#json) object with exactly these
fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `part_ack` |
| `id` | whole number | The `id` of the `paste`. |
| `number` | whole number from 0 | The latest part it has taken. |

## The web view answers

Nothing. It may send more parts, as long as at most 8 are unacknowledged.

## Rules

- It stands for the part `number` and for every part before it. The web
  monitor may take several parts and send one `part_ack` for them.
- The last part has no `part_ack`. The [`result`](result.md) of the paste
  follows it.
- It proves that the web monitor holds the parts. It does not prove that any
  of the paste reached the session: nothing does before the last part.
- When the connection is lost, the parts that were taken are gone with it. The
  page does not send the rest on another connection.

## Example

```text
-> {"type":"paste","id":4,"session":"0b7c…","restoration":1}
-> {"type":"part","id":4,"number":0,"text":"…","last":false}
-> {"type":"part","id":4,"number":1,"text":"…","last":false}
<- {"type":"part_ack","id":4,"number":1}
-> {"type":"part","id":4,"number":2,"text":"…","last":true}
<- {"type":"result","id":4,"error":null}
```
