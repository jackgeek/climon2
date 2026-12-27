# sessions

The sessions the monitor lists: which are new or changed, and which are no
longer listed. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1337](https://github.com/jackgeek/climon2/issues/1337)). `history`
is always false so far: [`selection`](selection.md) says of the session that
a web view selected whether it is history.**

## The web monitor sends

After [`hello`](hello.md), as many messages as the whole list takes, and at
least one. Later, one or more whenever rows change. Each is one text message
that holds a [JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `sessions` |
| `rows` | list of rows | Each row that is new or changed, whole. |
| `gone` | list of text | The session reference of each session that is no longer listed. |
| `complete` | true or false | False until the message that ends the first full list. True in that one and every later one. |

A row has exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `session` | text | Its session reference. |
| `machine` | text or null | The name of its [relay](../../../../GLOSSARY.md#monitor-links), as the user of the serving machine named it. Null for a session of the serving machine. |
| `name` | text or null | Its name, one of its [annotations](../../../../GLOSSARY.md#annotations): 1 to 64 [Unicode scalar values](../TERMS.md#unicode-scalar-value) and no control character. Null when unset. |
| `note` | text or null | Its note: 1 to 4,096 [bytes](../TERMS.md#byte) of [UTF-8](../TERMS.md#unicode-and-utf-8), whose only control characters are line feed and tab. Null when unset. |
| `colour` | text or null | Its colour, as one of the sixteen names of [`annotations_set`](annotations-set.md), such as `bright-blue`. Null when unset. |
| `title` | text or null | The latest title its program set. |
| `command` | text | Its command and arguments. |
| `state` | text | Its status as one of the words below. |
| `letter` | text or null | The one letter that stands for its status where there is no room for `status`: a session shown as a circle. The [table of statuses](../../behaviour/web-monitor/acceptance-interface.md#status-colours-and-letters) gives them. Null for `pair_again`, which no session has. |
| `status` | text | Its status in the monitor's own words, such as `Failed (exit 3)`. |
| `changed` | whole number | When its status changed, in milliseconds since the Unix epoch. |
| `order` | whole number from 0 | Its place among the monitor's groups. |
| `history` | true or false | Whether its earlier output is kept for this monitor. |
| `copy` | object or null | The latest [clipboard copy](../../../../GLOSSARY.md#status-and-attention) that the session announced: `number`, which counts the session's copies from 1, and `size` in [bytes](../TERMS.md#byte). Null while it announced none. Never the copy itself: a [`clipboard_pull`](clipboard-pull.md) fetches that. The copy of a session that has ended went with it. |
| `delete` | text | What Delete offers: `terminate`, `remove`, or `pending` while one is under way. See [`session_delete`](session-delete.md). |
| `delete_label` | text or null | What the button that confirms the Delete says, in the monitor's own words. Null while one is under way. |
| `delete_error` | text or null | Why the latest Delete did not end the session, or that nobody can tell whether it did. Null otherwise. Cut to 1,000 bytes as JSON. |
| `annotate` | text or null | Why its annotations cannot be changed now, if they cannot. |

`state` is one of `needs_attention`, `acknowledged`, `running`, `idle`,
`failed_exit`, `failed_signal`, `succeeded`, `starting`,
`awaiting_resources`, `unavailable`, `disconnected`, `link_lost`, `on_hold`,
`upgrade`, `link_disconnected`, `dialling`, `terminating`, `removing`,
`relay_full` and `pair_again`.

## Rules

- The web view keeps the rows it has and changes only those a message names.
  It first removes the sessions in `gone`, then takes each row in place of
  the one it had for that session.
- The page sorts by `order`, the smallest first, then by `changed`, the
  newest first, then by session ID, and by relay for two sessions of one ID.
  That is the monitor's order, which the rows of one message also have.
- The web monitor checks a name, a note and a colour that a session's
  daemon or a relay supplies against the limits above before it sends them.
  One that fails is sent as null, as if it were unset, and the session is
  still listed. The other two may be null with it, and the row may say that
  the session is not connected: the monitor ends a connection on which such
  a value came. No `colour` is ever sent that is not one of the sixteen
  names.
- A row always fits one message. A title or a command that takes more than
  24,000 bytes as JSON is cut between characters and ends
  with `…`.
- A relay may have any name, `local` too. Whether a session is of the serving
  machine is told by `machine` being null, and never by its text.
- Control characters in a title or a command are written out as text, such as
  `\u{1b}`. The page shows every text as text and never as markup, because a
  program in a session, perhaps on another machine, chose it.
- A web view that is behind gets the newest rows alone. It may never hear of
  a session that came and went.
- It has no answer.

## Example

```text
<- {"type":"sessions","rows":[{"session":"0b7c…","machine":null,"name":"api","title":null,
    "command":"cargo watch","colour":"bright-blue","note":null,
    "state":"running","letter":"R","status":"Running","changed":1797498720123,"order":2,
    "history":false,"copy":null,"delete":"terminate",
    "delete_label":"Terminate and remove","delete_error":null,"annotate":null}],
    "gone":[],"complete":true}
<- {"type":"sessions","rows":[],"gone":["0b7c…"],"complete":true}
```
