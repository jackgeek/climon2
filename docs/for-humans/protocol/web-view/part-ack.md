# part_ack

The side that takes a run of [`part`](part.md) messages has taken some, so the
other may send more: the web monitor for a [`paste`](paste.md), and the web
view for a snapshot ([`snapshot_take`](snapshot-take.md)) and for a clipboard
copy ([`clipboard_pull`](clipboard-pull.md)). See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1376](https://github.com/jackgeek/climon2/issues/1376)) for a paste,
([#1380](https://github.com/jackgeek/climon2/issues/1380)) for a snapshot, and
([#1411](https://github.com/jackgeek/climon2/issues/1411)) for a clipboard
copy.**

## The web monitor sends

After it took a `part` that is not the last of its paste. It is one
text message that holds a [JSON](../TERMS.md#json) object with exactly these
fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `part_ack` |
| `id` | whole number | The `id` of the `paste`. |
| `number` | whole number from 0 | The latest part it has taken. |

## The web view answers

Nothing. It may send more parts, as long as at most 8 are unacknowledged.

## The web view sends

After it took a `part` that is not the last of its snapshot or of its
clipboard copy: the same message with the same fields. `id` is that of the
`snapshot_take` or of the `clipboard_pull`. The web monitor answers nothing,
and may send more parts.

## Rules

- It stands for the part `number` and for every part before it. The web
  monitor may take several parts and send one `part_ack` for them.
- The last part has no `part_ack`. The [`result`](result.md) of the paste
  follows it.
- It proves that the web monitor holds the parts. It does not prove that any
  of the paste reached the session: nothing does before the last part.
- When the connection is lost, the parts that were taken are gone with it. The
  page does not send the rest on another connection.
- A `part_ack` of a web view that names another request than its latest
  snapshot or its latest `clipboard_pull`, a part that was not sent, the last
  part, or a `number` that is not above the one before it closes the socket
  with code 4007. One that was on its way when the snapshot or the copy ended
  is taken and changes nothing.

## Example

```text
-> {"type":"paste","id":4,"session":"0b7c…","restoration":1}
-> {"type":"part","id":4,"number":0,"text":"…","last":false}
-> {"type":"part","id":4,"number":1,"text":"…","last":false}
<- {"type":"part_ack","id":4,"number":1}
-> {"type":"part","id":4,"number":2,"text":"…","last":true}
<- {"type":"result","id":4,"error":null}
```
