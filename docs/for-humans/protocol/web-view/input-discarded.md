# input_discarded

The session could not take some of what the user of a web view typed, pasted
or did with the mouse, or a Ctrl+Break. It is lost. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1376](https://github.com/jackgeek/climon2/issues/1376)).**

## The web monitor sends

To a web view whose selected session was not sent some of its input. It is one
text message that holds a [JSON](../TERMS.md#json) object with exactly this
field:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `input_discarded` |

## The web view answers

Nothing. The page tells its user for a few seconds.

## Rules

- It comes when input was made faster than the session takes it, when input
  was made while a long [`paste`](paste.md) still went to the session, and
  when a paste was cut short.
- What was discarded is never sent later. The user types it again if they
  want it.
- It says neither what was discarded nor how much. One message stands for all
  that was discarded since the last one.
- It comes to the web view that shows the session, and to no other. A web
  view whose session passed to another web view is not told that the rest of
  its paste was dropped, and neither is the web view that took the session.
- A paste that is refused whole has no `input_discarded`. Its
  [`result`](result.md) says so.
- It does not come for input that is dropped because it was made on a picture
  that the session no longer shows, or on one not yet drawn whole, or for a
  mouse report made while the web view is behind
  ([Terminal bytes](README.md#terminal-bytes)).

## Example

```text
-> binary: a key
<- {"type":"input_discarded"}
```
