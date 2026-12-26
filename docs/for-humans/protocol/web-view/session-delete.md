# session_delete

A web view deletes a session, as its user confirmed it. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1373](https://github.com/jackgeek/climon2/issues/1373)).**

What Delete does to a session depends on how the session stands, and the row
of [`sessions`](sessions.md) says which it is now:

| `delete` | `delete_label` | What Delete does |
|---|---|---|
| `terminate` | `Terminate and remove` | Ends the session, and then removes it from the list. A session that is not connected may still run, so it has this offer too. |
| `remove` | `Remove` | Removes from the list a session that ended or no longer exists. |
| `pending` | null | Nothing: a Delete is under way. |

## The web view sends

When the user confirms the dialog that names the session and says what will
happen. It is one text message that holds a [JSON](../TERMS.md#json) object
with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `session_delete` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `session` | text | The session reference of the session to delete. It need not be the selected one. |
| `offer` | text | What the dialog offered: `terminate` or `remove`. |

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the Delete was begun. Otherwise `code` and a null `text`, as the rules below say. |

What becomes of it is told to every web view, in `sessions`: first a row whose
`delete` is `pending`, then the session in `gone`.

## Rules

- The web monitor compares `offer` with what the session offers as it begins
  the Delete. Nothing can change between the two.
- `conflict`: the session offers something else now. It ended while the
  dialog was open, or a Delete of it is under way. Nothing is begun. The web
  view does not ask again by itself: its user opens the dialog again and
  confirms what that says.
- `gone`: `session` is not listed. Text that is no session reference gets
  this answer too.
- A `result` without an error proves that the Delete was begun. It does not
  prove that the session ended. Only `gone` in a `sessions` message proves
  that the session was removed.
- A session that was asked to end and refused keeps its row. Its `delete` is
  `terminate` again, and `delete_error` says why. When nobody can tell whether
  it ended, its row stays `pending` and `delete_error` says that. The session is
  not asked again.
- A Delete goes on when the web view that asked for it is gone. Like every
  request, it is never sent again: a web view whose connection was lost
  before the `result` reads in the rows of its next connection how the
  session stands.
- A web monitor that is stopping begins no Delete.
- The history that was kept of the session goes with it, from every web view
  that read it.
- Each web view that had the session selected is sent a
  [`selection`](selection.md) of the session that takes its place in the
  list, or of the last one, or of none when the list is empty. Nothing is
  taken for it: when that session is connected its `view` is
  `placeholder`, and whoever controls it goes on doing so.
- An `offer` that is another word closes the socket with code 4007, as does
  an `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type. Nothing is deleted.

## Example

A web view deletes the session it shows, and comes to the next one:

```text
-> {"type":"session_delete","id":5,"session":"0b7c…","offer":"terminate"}
<- {"type":"result","id":5,"error":null}
<- {"type":"sessions","rows":[{"session":"0b7c…","delete":"pending", …}],
    "gone":[],"complete":true}
<- {"type":"sessions","rows":[],"gone":["0b7c…"],"complete":true}
<- {"type":"selection","session":"51d2…","view":"placeholder",
    "control":"not_controlling",
    "message":"This session is not controlled here.","older_omitted":false}
```

A session that ended while its dialog was open:

```text
-> {"type":"session_delete","id":6,"session":"51d2…","offer":"terminate"}
<- {"type":"result","id":6,"error":{"code":"conflict","text":null}}
```
