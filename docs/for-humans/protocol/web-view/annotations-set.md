# annotations_set

A web view saves one field of a session's
[annotations](../../../../GLOSSARY.md#annotations): its name, its colour or
its note. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1403](https://github.com/jackgeek/climon2/issues/1403)).**

## The web view sends

When the user has changed a field and leaves it, or chooses a colour. It is
one text message that holds a [JSON](../TERMS.md#json) object with `type`,
`id`, `session` and exactly one of `name`, `colour` and `note`:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `annotations_set` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `session` | text | The session reference of the session. |
| `name` | text or null | The name to save: 1 to 64 [Unicode scalar values](../TERMS.md#unicode-scalar-value), none of them a control character ([C0](../TERMS.md#c0), [DEL or C1](../TERMS.md#c1-and-del)). |
| `colour` | text or null | The colour to save, as one of the sixteen names below. |
| `note` | text or null | The note to save: 1 to 4,096 [bytes](../TERMS.md#byte) of [UTF-8](../TERMS.md#unicode-and-utf-8), whose only control characters are line feed and tab. |

The sixteen colour names are `black`, `red`, `green`, `yellow`, `blue`,
`magenta`, `cyan`, `white`, and each with `bright-` before it, such as
`bright-blue`. They are written in small letters, exactly so.

Null unsets the field. Empty text unsets a name or a note too.

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the session's daemon stored the value. Otherwise `code` and `text`, as the rules below say. |

The session's row then says the new value, in a
[`sessions`](sessions.md) message to every web view.

## Rules

- The web monitor checks the value itself, against the limits above, which
  are those of a session daemon. A value that fails is refused with
  `invalid`, and neither the session nor its daemon hears of it. `text` then
  names the field and the limit, and never holds the value or a part of it.
  The limits are counted on the text as it was sent: nothing is cut, cleaned
  or changed to make it fit.
- A web view may save for any session that is listed: the one it has
  selected or any other, and whether it shows that session's own screen, its
  take control screen or nothing of it. Saving selects nothing and takes
  control of nothing.
- `gone`: no session with that session reference is listed, or it stopped
  being listed before its daemon answered. Text that is no session
  reference gets this answer too.
- `unavailable`: the value was not stored. `text` says why, in the words of
  the monitor, the session's daemon or its relay: the session has ended, it
  is not connected, its daemon cannot store annotations, its daemon refused
  or did not answer in time, or the connection was lost before the answer.
  While a row's `annotate` is not null, a save for it gets this answer with
  that text. A reason that takes more than 24,000 bytes as JSON is cut
  between characters and ends with `…`.
- After `unavailable` for a lost connection or a late answer the daemon may
  have stored the value all the same. The session's row says what is stored.
- A `result` without an error proves that the session's daemon stored the
  value at that moment. It does not prove that the value is still stored:
  another web view or another monitor may have saved another since. The last
  save that a daemon takes wins, and the session's row says which that is.
- The `sessions` message that holds the new value may come before the
  `result` or after it.
- Every request has exactly one `result`, whatever becomes of the session.
  The web monitor reads no further message from the web view until it has
  sent it, so one save of a web view waits at a time.
- A value that another web view or another monitor saved arrives as the
  session's row in `sessions`, like any other change of a row. No other
  message says so.
- An `id` that does not rise, and a message that has none or more than one of
  `name`, `colour` and `note`, a value that is neither text nor null, or a
  field that is missing, unknown or given twice close the socket with code
  4007. Nothing is saved.
- The web monitor writes no name and no note to its log, saved or refused.

## Example

A web view names a session, and then sends a note that is too long:

```text
-> {"type":"annotations_set","id":7,"session":"0b7c…","name":"api"}
<- {"type":"result","id":7,"error":null}
<- {"type":"sessions","rows":[{"session":"0b7c…","machine":null,"name":"api",…}],
    "gone":[],"complete":true}
-> {"type":"annotations_set","id":8,"session":"0b7c…","note":"…4,097 bytes…"}
<- {"type":"result","id":8,"error":{"code":"invalid",
    "text":"note is not 1 to 4,096 bytes without control characters but line feed and tab"}}
-> {"type":"annotations_set","id":9,"session":"0b7c…","colour":null}
<- {"type":"result","id":9,"error":null}
```
