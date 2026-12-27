# paste

A web view begins a paste into the session it shows. The text follows in
[`part`](part.md) messages. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1375](https://github.com/jackgeek/climon2/issues/1375),
[#1376](https://github.com/jackgeek/climon2/issues/1376)).**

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

Then the paste's text, in one or more [`part`](part.md) messages with the same
`id`. Other messages, and other requests, may come between them.

## The web monitor answers

A [`part_ack`](part-ack.md) for the parts before the last one, and then one
[`result`](result.md), once the last part has come. The `result` is a text
message with exactly these fields:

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
- The text is 1 MiB at most: 1,048,576 [bytes](../TERMS.md#byte) as
  [UTF-8](../TERMS.md#unicode-and-utf-8). The page refuses a longer paste
  before it sends anything, and tells its user the limit.
- The session is given a long paste as fast as it takes it. Until all of it
  has gone to the session, other input for that session, a
  [`break`](break.md) included, is discarded, since it would come in the middle of the paste. The web view is told so with
  [`input_discarded`](input-discarded.md). Another paste is `unavailable`
  meanwhile. Input that comes after that follows the paste.
- A paste is cut short when the session is restored again before all of it
  went, as after a change of size, or when the session refuses a part of it.
  The rest is discarded, and the web view is told with `input_discarded`. A
  bracketed paste still gets its end marker.
- A `result` without an error proves that the web monitor handed the whole
  paste to the monitor library for the session. It does not prove that all of
  it went to the session, or that the program read it.
- `unavailable`: the session takes no paste now, or an earlier one still goes, and nothing of it reaches any
  session. That is so unless `restoration` is the latest `show`, that one is
  of `session`, the web view has acknowledged the whole of its
  [restoration](../../../../GLOSSARY.md#restoration-and-presentation), and the
  session takes input. It is so over a change of size, and while the web view
  is [behind](README.md#the-acknowledged-window), too: keys reach the session
  then and a paste does not. A paste is never kept for later.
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
