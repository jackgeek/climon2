# part

One part of the text of a [`paste`](paste.md). See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1375](https://github.com/jackgeek/climon2/issues/1375),
[#1376](https://github.com/jackgeek/climon2/issues/1376)) for a paste. The
parts of a clipboard copy and of a snapshot, which the web monitor sends, come
with their own tickets.**

## The web view sends

After the `paste` with the same `id`. It is one text message that holds a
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

## Rules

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

## Example

```text
-> {"type":"part","id":4,"number":0,"text":"one\r\ntwo","last":false}
<- {"type":"part_ack","id":4,"number":0}
-> {"type":"part","id":4,"number":1,"text":" and three","last":true}
<- {"type":"result","id":4,"error":null}
```
