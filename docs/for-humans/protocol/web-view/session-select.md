# session_select

A web view selects a session and takes it. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1339](https://github.com/jackgeek/climon2/issues/1339),
[#1368](https://github.com/jackgeek/climon2/issues/1368)).**

## The web view sends

At any time after [`hello`](hello.md), for every deliberate choice of a
session by the user. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `session_select` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `session` | text | The session reference of the session to select. |

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the session is selected. Otherwise `code` and a null `text`, as the rules below say. |

Then a [`selection`](selection.md) that names the session, and a
[`show`](show.md) once the web monitor controls it.

## Rules

- A `result` without an error proves that the session is this web view's
  selection and that the web monitor has asked for control of it. It does not
  prove that control was granted: the `selection` says how that stands, and
  the `show` comes when it was.
- The web monitor takes control from whoever has it, a monitor in a terminal
  included. It does so only for this message, for
  [`attention_jump`](attention-jump.md) and for
  [`session_take_control`](session-take-control.md), never because a web
  view connected. A page that the user opens takes its session from another
  web view at most ([Hello](README.md#hello)).
- The session is then the one that this paired browser showed last. The web
  monitor saves that before it sends the `result`.
- A session that another web view of this web monitor shows is taken from
  that web view. The web monitor controls the session already, so no new
  [control period](../../../../GLOSSARY.md#attachment-and-control) starts, and the
  session takes this web view's size. The other web view is sent a
  `selection` whose `view` is `placeholder`, and from then on nothing of the
  session: what still waited to be sent to it is not sent, and its input
  reaches no session.
- Of several web views and clients that take one session, the last one has
  it. A web view that lost a session takes it again only when its user
  chooses it or presses Take control.
- The attention that the session asks for is acknowledged once the web view
  views it ([`session_acknowledge`](session-acknowledge.md#rules)). A panel
  that the choice was made in does not end that. A `covered`
  [`report`](report.md) after the choice does.
- From the request on, the web view draws no session until its next `show`,
  and input made for an earlier `show` reaches no session.
- Selecting the session that the web view already shows is allowed, and
  brings a new `show`.
- `gone`: no listed session has that session reference. Any text that is no
  session reference gets this answer too. The selection does not change.
- The web monitor reads no further message from the web view until it has
  sent the `result`.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type close the socket with code 4007. Nothing is
  selected.

## Example

```text
-> {"type":"session_select","id":3,"session":"0b7c…"}
<- {"type":"result","id":3,"error":null}
<- {"type":"selection","session":"0b7c…","view":"live","control":"acquiring",
    "message":null,"older_omitted":false}
<- {"type":"selection","session":"0b7c…","view":"live","control":"controlling",
    "message":null,"older_omitted":false}
<- {"type":"show","restoration":1,"session":"0b7c…","columns":120,"rows":40}
```
