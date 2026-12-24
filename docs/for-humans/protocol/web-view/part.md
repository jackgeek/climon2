# part

One part of the text of a [`paste`](paste.md). See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1375](https://github.com/jackgeek/climon2/issues/1375)) for a paste whose
one part is its first and its last. Runs of several parts, and their
`part_ack`, come with
[#1376](https://github.com/jackgeek/climon2/issues/1376).**

## The web view sends

After the `paste` with the same `id`. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `part` |
| `id` | whole number from 0 | The `id` of the `paste`. |
| `number` | whole number from 0 | Which part it is. So far always 0. |
| `text` | text | The text as the clipboard holds it, with its line ends as they are. |
| `last` | boolean | Whether it is the paste's last part. So far always true. |

A `part` has no answer of its own. The `paste` has its
[`result`](result.md) after the last one.

## Rules

- The web monitor makes the session's [bytes](../TERMS.md#byte) of the whole
  text. Each line end, `CR LF`, `LF` or `CR`, becomes one `CR`, as the Enter
  key sends. A tab stays. Every other [C0](../TERMS.md#c0) control, `DEL` and
  every [C1](../TERMS.md#c1-and-del) control is left out, so no text can end
  its own paste or press a key.
- Like every message, a `part` is 65,536 bytes at most
  ([Framing](README.md#framing)). The page sends nothing of a paste that would
  need more.
- A `part` with no `paste` under way, with another `id`, with a `number` other
  than 0 or with a false `last` closes the socket with code 4007, and so does
  a field that is missing, unknown, given twice or of another type. Nothing is
  pasted.

## Example

```text
-> {"type":"part","id":4,"number":0,"text":"one\r\ntwo","last":true}
```
