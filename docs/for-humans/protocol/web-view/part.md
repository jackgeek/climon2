# part

One part of the text of a [`paste`](paste.md), of the rows that a
[`snapshot_take`](snapshot-take.md) asked for, or of the copy that a
[`clipboard_pull`](clipboard-pull.md) asked for. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1375](https://github.com/jackgeek/climon2/issues/1375),
[#1376](https://github.com/jackgeek/climon2/issues/1376)) for a paste,
([#1380](https://github.com/jackgeek/climon2/issues/1380)) for a snapshot, and
([#1411](https://github.com/jackgeek/climon2/issues/1411)) for a clipboard
copy.**

## The web view sends

The parts of a paste, after the `paste` with the same `id`. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `part` |
| `id` | whole number from 0 | The `id` of the `paste`. |
| `number` | whole number from 0 | Which part it is: 0 for the first, and one more for each after it. |
| `text` | text | The next piece of the text as the clipboard holds it, with its line ends as they are. It may be empty in the last part only. |
| `last` | boolean | Whether it is the paste's last part. |

## The web monitor answers

A [`part_ack`](part-ack.md) for a part that is not the last, or for several of
them at once. After the last part comes the `paste`'s [`result`](result.md)
instead.

## The web monitor sends

The parts of a snapshot, after the `snapshot_take` with the same `id`. Each is
one text message that holds a JSON object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `part` |
| `id` | whole number | The `id` of the `snapshot_take`. |
| `number` | whole number from 0 | Which part it is: 0 for the first, and one more for each after it. |
| `rows` | list of objects | The next rows, from the top. Never empty but in the only part of a snapshot without rows. |
| `last` | true or false | Whether it is the snapshot's last part. |

| Field of a row | Type | Meaning |
|---|---|---|
| `text` | text | The row's characters without colour. Blanks at its end are left out, unless its text goes on in the next row. |
| `wrapped` | true or false | Whether the text goes on in the next row: the program wrote both as one line. False for the rows that were on the session's screen when the web monitor connected to it, which it is not told. |

The parts of a clipboard copy, after the `clipboard_pull` with the same `id`.
Each is one text message that holds a JSON object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `part` |
| `id` | whole number | The `id` of the `clipboard_pull`. |
| `number` | whole number from 0 | Which part it is: 0 for the first, and one more for each after it. |
| `text` | text | The next piece of the copy, exactly as the session copied it. Never empty. |
| `last` | true or false | Whether it is the copy's last part. |

## The web view answers

A `part_ack` for a part that is not the last, or for several of them at once.

## Rules of a paste

- The web monitor makes the session's [bytes](../TERMS.md#byte) of the whole
  text. Each line end, `CR LF`, `LF` or `CR`, becomes one `CR`, as the Enter
  key sends. A tab stays. Every other [C0](../TERMS.md#c0) control, `DEL` and
  every [C1](../TERMS.md#c1-and-del) control is left out, so no text can end
  its own paste or press a key.
- Like every message, a `part` is 65,536 bytes at most
  ([Framing](README.md#framing)). A text that needs more is cut into parts,
  between [Unicode scalar values](../TERMS.md#unicode-scalar-value). A line
  end may be cut in two: it is still one line end.
- At most 8 parts are unacknowledged. The web view sends the ninth once a
  `part_ack` has come.
- These close the socket with code 4007, and nothing is pasted: a `part` with
  no `paste` under way or with another `id`; a `number` that is not the next
  one; a ninth unacknowledged part; a part that takes the text over 1 MiB; an
  empty `text` in a part that is not the last; and a field that is missing,
  unknown, given twice or of another type.

## Rules of a snapshot

- Each part has as many whole rows as fit one message.
- A row of more than 8,192 bytes, which has many marks on its characters, is
  sent as several, each but the last of them with `wrapped` true. So the lines
  that a page joins are right all the same.
- At most 8 parts are unacknowledged. Other messages pass between the parts,
  and the session's bytes pass while the web monitor waits for a `part_ack`.
- Nothing of it is used before the [`result`](result.md) that follows the last
  part.

## Rules of a clipboard copy

- Each part has as much text as fits one message, cut between
  [Unicode scalar values](../TERMS.md#unicode-scalar-value). Nothing is left
  out, added or changed: a control and a line end stay as they are.
- At most 8 parts are unacknowledged. Other messages pass between the parts.
- Nothing of it is used before the [`result`](result.md) that follows the
  last part, and only when that has no error.
- The parts stop when the copy is abandoned
  ([`clipboard_pull`](clipboard-pull.md)): its `result` then has an error,
  and the page discards the parts it has.

## Example

```text
-> {"type":"part","id":4,"number":0,"text":"one\r\ntwo","last":false}
<- {"type":"part_ack","id":4,"number":0}
-> {"type":"part","id":4,"number":1,"text":" and three","last":true}
<- {"type":"result","id":4,"error":null}
```
