# snapshot_take

A web view asks for the screen and history of its session as plain text, which
its user reads, selects and copies in the copy panel. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1380](https://github.com/jackgeek/climon2/issues/1380)).**

## The web view sends

When the user of a [web view](../../../../GLOSSARY.md#web-monitor) opens the
copy panel or asks it for a new snapshot. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `snapshot_take` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `session` | text | The session reference of the session that the web view shows. |

## The web monitor answers

The rows in one or more [`part`](part.md) messages with the same `id`, and
then one [`result`](result.md). When the request is refused there is no part.
The `result` is a text message with these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when every row was sent. Otherwise `code` and a null `text`, as the rules below say. |
| `older_omitted` | true or false | Only when `error` is null: whether older history is missing, because it was left out to stay within the limit or the monitor had dropped it before. |

## Rules

- The snapshot is of the moment the web monitor takes it. Output that comes
  while its parts go is not in it.
- The rows are the session's history, the oldest first, and then its screen.
  Blank rows of the screen are among them. The text has no colour and no
  control.
- The snapshot is `web.limits.show_bytes` at most. The web monitor counts the
  bytes of the text and a small fixed cost for each row. What does not fit is
  left out from the oldest row on.
- `unavailable`: the web view does not show `session`, live or as its
  history, or there is nothing of it to show. A web view with the take control
  screen is refused too. Text that is no session reference gets this answer
  as well.
- `too_large`: the screen alone is over the limit.
- `no_room`: the monitor's memory has no room for it. The snapshot counts in
  `monitor.limits.memory.total_bytes` until its last part is sent.
- `busy`: a snapshot of this web view is still under way. That one goes on.
- When the web view comes to show another session, or loses its session to
  another web view or client, a snapshot under way ends there: no more of it
  is sent, and its `result` has the error `unavailable`. The page discards
  the parts it has.
- Nothing of a snapshot is used before a `result` without an error. A lost
  connection ends it, and no other connection goes on with it.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type close the socket with code 4007.

## Example

```text
-> {"type":"snapshot_take","id":8,"session":"0b7c…"}
<- {"type":"part","id":8,"number":0,"rows":[{"text":"$ ls","wrapped":false},…],
    "last":false}
-> {"type":"part_ack","id":8,"number":0}
<- {"type":"part","id":8,"number":1,"rows":[{"text":"$","wrapped":false}],
    "last":true}
<- {"type":"result","id":8,"error":null,"older_omitted":false}
```
