# notification_tap

A [web view](../../../../GLOSSARY.md#web-monitor) whose page is open says that
its user tapped a [notification](../../../../GLOSSARY.md#web-monitor). See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1424](https://github.com/jackgeek/climon2/issues/1424)).**

## The web view sends

When its user taps a notification while the page is open. A page that the
tap opened says the number in [`hello`](hello.md) instead. It is one text
message that holds a [JSON](../TERMS.md#json) object with exactly these
fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `notification_tap` |
| `notification` | whole number from 0 | The number that the [notification](notification.md) carried: the one after `#notification=` in its `navigate`. |

## The web monitor answers

Nothing.

## Rules

- When the number stands for a session, the web view goes to that session
  and takes it, as [`session_select`](session-select.md) does. A
  [`selection`](selection.md) follows, and a [`show`](show.md) once this
  web view has the session. A session that has ended shows its history.
- When the number stands for no session, or the session is no longer
  listed, nothing changes and nothing is sent. The web view is not told
  which of the two it was.
- The number 0 stands for no session, ever: it is the number of the
  notification that says that more occurred. A page that is open shows its
  sessions list when its user taps that one, and still sends this message.
- A number stands for a session only while the web monitor that drew it
  runs. It is no session reference, and no other message takes it.
- **What it proves.** Nothing. The message is taken only from a web view
  that has signed in, and it does only what that web view's user could do
  with `session_select`.
- The session is not kept as the one that the paired browser showed last
  ([Hello](README.md#hello)).
- It counts as the user doing something in the web view.
- A field that is missing, unknown, given twice or of another type, and a
  message before `hello`, close the socket with code 4007.

## Example

```text
-> {"type":"notification_tap","notification":4821093377190}
<- {"type":"selection","session":"0b7c…","view":"live",…}
<- {"type":"show","restoration":4,"session":"0b7c…",…}
```
