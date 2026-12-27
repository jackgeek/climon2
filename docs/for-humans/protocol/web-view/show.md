# show

The web monitor tells a web view to draw a session from the start. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1339](https://github.com/jackgeek/climon2/issues/1339)) for a session that
the web monitor controls, and
([#1372](https://github.com/jackgeek/climon2/issues/1372)) for the history of
one that ended or is not connected.**

## The web monitor sends

After [`hello`](hello.md), whenever what the web view has drawn is no longer a
picture of its session. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `show` |
| `restoration` | whole number from 1 | The [restoration number](README.md#shared-terms) of this `show`. It is above that of every earlier `show` on the connection. |
| `session` | text | The session reference of the session to draw. |
| `columns` | whole number from 2 to 500 | The width to draw at. |
| `rows` | whole number from 1 to 200 | The height to draw at. |

The binary messages that follow hold the
[restoration](../../../../GLOSSARY.md#restoration-and-presentation), and then
what the session writes after it ([Terminal bytes](README.md#terminal-bytes)).
The message does not say where the restoration ends: the web view draws the
bytes as they come.

## The web view answers

[`ack`](ack.md): with no bytes once its blank picture is there, and then as it
draws the bytes.

## Rules

- The web view discards everything it drew, takes exactly `columns` by
  `rows`, and draws the binary messages that follow.
- For a live session `columns` and `rows` are the size in the web view's
  latest [`report`](report.md), and the web monitor sends no `show` at
  another size. For [history](selection.md) they are the size that the history
  has, which may be larger or smaller than the web view: the user pans what
  does not fit. A web view that reported no size is sent no `show`.
- A web view that reads history and reports another size is sent no new
  `show`. Nothing of the history changes with its size.
- After a history come terminal bytes that turn off mouse reports and hide the
  cursor, so that the user can select text in it.
- The web monitor sends a `show` when the user selects a session
  ([`session_select`](session-select.md)), when the web view reports another
  size, when the web monitor gains control of the selected session again,
  when the web view fell behind ([The acknowledged
  window](README.md#the-acknowledged-window)), and when the session daemon
  restored the session again because the web monitor [fell
  behind](../daemon-client/README.md#falling-behind).
- A new `show` replaces everything of the one before that the web monitor has
  not sent yet. Bytes of the old `show` that are already on their way arrive
  before the new `show`, never after it.
- A restoration may be larger than the web monitor sends without an `ack`. The
  rest comes as the web view acknowledges.
- A web view that fell behind gets one new `show`, when it acknowledges
  again. Until then it gets none, whatever else changes: a `show` for another
  session or size comes at that moment too.
- A `show` follows every state message that is due: the
  [`selection`](selection.md) that names the session comes before the `show`
  of that session.
- A `show` of a live session proves that the web monitor controlled it when it
  made the restoration. It does not prove that it still does: a
  [`selection`](selection.md) says when that changes.
- Nothing is sent for a session whose screen alone is larger than
  `web.limits.show_bytes`. The `selection` then has the `view` `too_large`.
  A `show` comes once the session fits again: at once when its screen was
  replaced, as for another size, and a second or two after it wrote something
  otherwise.

## Example

```text
<- {"type":"show","restoration":1,"session":"0b7c…","columns":120,"rows":40}
<- binary: the restoration
<- binary: what the session wrote since
```
