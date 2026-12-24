# paste

A web view begins a paste into the session it shows. The text follows in
[`part`](part.md) messages. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1375](https://github.com/jackgeek/climon2/issues/1375)) for a paste of one
part. A paste of several parts, up to 1 MiB, comes with
[#1376](https://github.com/jackgeek/climon2/issues/1376).**

## The web view sends

When the user pastes into a session, after the first [`show`](show.md). It is
one text message that holds a [JSON](../TERMS.md#json) object with exactly
these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `paste` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `session` | text | The session reference of the session to paste into. |
| `restoration` | whole number, `u32` | The number of the `show` whose picture the user saw. |

Then the paste's [`part`](part.md) message, with the same `id`. Other
messages, and other requests, may come between the two.

## The web monitor answers

One [`result`](result.md), once the last part has come. It is a text message
with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the paste was handed to the session. Otherwise `code` and a null `text`, as the rules below say. |

## Rules

- The session gets the paste as one piece. The monitor library puts the
  [markers of a bracketed paste](../TERMS.md#bracketed-paste) around it when
  the session's program had asked for them, and not otherwise. The page never
  does.
- What is typed after the paste's last part comes after the paste.
- A `result` without an error proves that the web monitor handed the whole
  paste to the monitor library for the session. It does not prove that the
  program read it.
- `unavailable`: the session takes no paste now, and nothing of it reaches any
  session. That is so unless `restoration` is the latest `show`, that one is
  of `session`, the web view has acknowledged the whole of its
  [restoration](../../../../GLOSSARY.md#restoration-and-presentation), and the
  session takes input. It is so over a change of size too: a paste is never
  kept for later, as keys are.
- Nothing of a paste is used before its last part. When the connection is lost
  before that, the paste is lost with it.
- A second `paste` before the last part of the first, a `restoration` above
  that of the latest `show`, an `id` that does not rise, and a field that is
  missing, unknown, given twice or of another type close the socket with code
  4007. Nothing is pasted.

## Example

The program has asked for bracketed paste. The session is typed
`ESC [ 200 ~`, `one`, a carriage return, `two` and `ESC [ 201 ~`.

```text
-> {"type":"paste","id":4,"session":"0b7c…","restoration":1}
-> {"type":"part","id":4,"number":0,"text":"one\ntwo","last":true}
<- {"type":"result","id":4,"error":null}
```
