# session_acknowledge

A web view says that its user came back to its session, which acknowledges
the attention that the session asks for. See the [shared rules](README.md),
the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1371](https://github.com/jackgeek/climon2/issues/1371)).**

## The web view sends

When the user of a [web view](../../../../GLOSSARY.md#web-monitor) comes back
from browsing the sessions to the session it shows, without choosing one:
they close the sessions list, or leave the sidebar for the session. It is one
text message that holds a [JSON](../TERMS.md#json) object with exactly these
fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `session_acknowledge` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `session` | text | The session reference of the web view's selected session. |

The [`report`](report.md) that says that nothing covers the session any more
goes before it. A `covered` session ends the request.

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the request was taken. Otherwise `code` and a null `text`, as the rules below say. |

When the attention is acknowledged, the session's row in
[`sessions`](sessions.md) has the state `acknowledged`.

## Rules

- The attention is acknowledged once the session is viewed: when this web
  view holds it, live, has drawn it whole ([`ack`](ack.md)), and reports that
  it is `visible`, `focused`, `viewed` and not `scrolled`. The request waits
  for that.
- The request ends unmet when the web view covers the session, selects
  another one or loses control of it before it is viewed.
- On the take control screen and on history it changes nothing, and its
  `result` has no error.
- It is needed only for a return.
  [`session_select`](session-select.md),
  [`attention_jump`](attention-jump.md) and
  [`session_take_control`](session-take-control.md) acknowledge by
  themselves.
- Nothing else acknowledges: not a new `report`, a connection, or attention
  that is asked for while the session is viewed.
- A `result` without an error proves that the web monitor took the request.
  It does not prove that anything was acknowledged.
- `unavailable`: `session` is not the session that this web view has
  selected. Text that is no session reference gets this answer too.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type close the socket with code 4007.

## Example

A user closes the sessions list, and the session asked for attention
meanwhile:

```text
-> {"type":"report","visible":true,"focused":true,"presence":"viewed",
    "size":{"columns":120,"rows":40},"scrolled":false,"highlighted":null}
-> {"type":"session_acknowledge","id":6,"session":"0b7c…"}
<- {"type":"result","id":6,"error":null}
<- {"type":"sessions","rows":[{"session":"0b7c…","state":"acknowledged",…}],
    "gone":[],"complete":true}
```
