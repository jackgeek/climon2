# ack

A web view says how much of its session it has drawn. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1339](https://github.com/jackgeek/climon2/issues/1339),
[#1382](https://github.com/jackgeek/climon2/issues/1382)).** The web monitor
uses it to know when a restoration is drawn whole, and how much more it may
send ([The acknowledged window](README.md#the-acknowledged-window)).

## The web view sends

After a [`show`](show.md), as it draws the binary messages that follow. It is
one text message that holds a [JSON](../TERMS.md#json) object with exactly
these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `ack` |
| `restoration` | whole number from 0 to 4,294,967,295 | The [restoration number](README.md#shared-terms) of the `show` it draws. |
| `bytes` | whole number from 0 | How many [bytes](../TERMS.md#byte) it has drawn since that `show`, in all. |

## The web monitor answers

Nothing. It may send more of the session now, or a new [`show`](show.md) when
the web view had fallen behind.

## Rules

- `bytes` counts every byte of the binary messages after the `show`, the
  [restoration](../../../../GLOSSARY.md#restoration-and-presentation) and what
  followed it alike. It never goes down for one `show`.
- Once `bytes` reaches the length of the restoration, the restoration is
  drawn whole. Only then does the web monitor count the session as seen by
  this web view, and only then does it take input for that `show`
  ([Terminal bytes](README.md#terminal-bytes)).
- A web view must send an `ack` at each of these moments. Without them the
  web monitor may wait for an `ack` that never comes, and send nothing more:
  - for each `show`, with `bytes` 0, once it has drawn or dropped all that came
    before it. That says that nothing sent before the `show` is on its way any
    more;
  - when it has drawn the last byte it holds.
- It should also send one for each binary message it has drawn, so that more
  is on its way while it draws. It need not send one more often.
- It goes on acknowledging the latest `show` until the next one comes, also
  after its user selected another session and while it is hidden. Bytes that it
  drops because it shows that session no longer count as drawn.
- An `ack` for a `show` before the latest one says nothing any more and is
  ignored.
- An `ack` proves nothing to the web monitor about what the user saw. The web
  monitor holds it only to what it sent: an `ack` that names a `show` the web
  view was not sent, more bytes than it was sent since that `show`, or fewer
  bytes than an earlier `ack` for it, closes the socket with code 4007.
- So does an `ack` before the first `show`, and a field that is missing,
  unknown, given twice or out of range.

## Example

```text
<- {"type":"show","restoration":1,"session":"0b7c…","columns":120,"rows":40}
<- binary: 18,211 bytes, the restoration
-> {"type":"ack","restoration":1,"bytes":0}
-> {"type":"ack","restoration":1,"bytes":18211}
<- binary: 40 bytes
-> {"type":"ack","restoration":1,"bytes":18251}
```
