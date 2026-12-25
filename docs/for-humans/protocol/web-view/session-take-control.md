# session_take_control

A web view takes control of the session whose take control screen it shows.
See the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and
the [technical terms](../TERMS.md).

**Status: implemented
([#1368](https://github.com/jackgeek/climon2/issues/1368)).**

The take control screen is what a
[web view](../../../../GLOSSARY.md#web-monitor) shows for a
[`selection`](selection.md) whose `view` is `placeholder`: the `message` of
that `selection` and a Take control button, with nothing of the session.

## The web view sends

When the user presses Take control. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `session_take_control` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `session` | text | The session reference of the web view's selected session. |

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the request was taken. Otherwise `code` and a null `text`, as the rules below say. |

Then, when the session was taken, a `selection` whose `view` is `live`, and a
[`show`](show.md) once the web monitor controls the session.

## Rules

- The session is taken from whoever has it, as
  [`session_select`](session-select.md) takes it. From another web view of
  this web monitor it passes in the
  [control period](../../../../GLOSSARY.md#attachment-and-control) that the web
  monitor already has, at this web view's size. From another client, or when
  nobody controls it, the web monitor takes control and a new control period
  starts.
- It acts once. While the web view's `selection` is not a `placeholder`, as
  after an earlier press that has taken the session, the request changes
  nothing and its `result` has no error.
- A take can change nothing that the web monitor says of the session: another
  client may have it again before the web view is told. No `selection` follows
  then, because a `selection` is sent only when it changed. The `result` is
  what says that the request is over, so a web view lets its user press Take
  control again once the `result` came, whatever it says.
- A `result` without an error proves that the web monitor took the request
  for this web view's selected session. It does not prove that the web view
  holds the session afterwards: another web view or another client may take
  it in turn, and the last one to take it has it. The `selection` says how
  that stands.
- `unavailable`: `session` is not the session that this web view has
  selected. Text that is no session reference gets this answer too. Nothing
  changes.
- The attention that the session asks for is acknowledged once the web view
  views it ([`session_acknowledge`](session-acknowledge.md#rules)).
- Input made before the next `show` reaches no session.
- The web monitor reads no further message from the web view until it has
  sent the `result`.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type close the socket with code 4007. Nothing is
  taken.

## Example

A web view that lost its session to another web view takes it back:

```text
<- {"type":"selection","session":"0b7c…","view":"placeholder",
    "control":"not_controlling",
    "message":"This session is being viewed elsewhere.","older_omitted":false}
-> {"type":"session_take_control","id":4,"session":"0b7c…"}
<- {"type":"result","id":4,"error":null}
<- {"type":"selection","session":"0b7c…","view":"live","control":"controlling",
    "message":null,"older_omitted":false}
<- {"type":"show","restoration":2,"session":"0b7c…","columns":120,"rows":40}
```
