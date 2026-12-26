# selection

What a web view shows. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1337](https://github.com/jackgeek/climon2/issues/1337),
[#1339](https://github.com/jackgeek/climon2/issues/1339),
[#1369](https://github.com/jackgeek/climon2/issues/1369),
[#1372](https://github.com/jackgeek/climon2/issues/1372),
[#1374](https://github.com/jackgeek/climon2/issues/1374),
[#1381](https://github.com/jackgeek/climon2/issues/1381)). The web view draws
a session only for `live` and `history`, after a [`show`](show.md). For `placeholder` it shows the take control screen
([#1368](https://github.com/jackgeek/climon2/issues/1368)).**

## The web monitor sends

Once after [`hello`](hello.md), and again whenever one of its fields changes.
It is one text message that holds a [JSON](../TERMS.md#json) object with
exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `selection` |
| `session` | text or null | The session reference of the selected session. Null when none is selected. |
| `view` | text | What the web view draws in the session's place. See [Selection](README.md#selection). |
| `control` | text or null | The control state of the session. |
| `message` | text or null | What to say in the session's place. |
| `older_omitted` | true or false | Whether the latest `show` left older output out to stay within `web.limits.show_bytes`. |

## Rules

- Each message replaces the one before it.
- The `selection` that names a session comes before the `show` of that
  session. A `selection` whose `control` is no longer `controlling` says that
  what the web view drew is no longer kept up to date, and that its input
  reaches no session until the next `show`.
- A `placeholder` is the take control screen: the web view shows `message`
  and a Take control button, which sends
  [`session_take_control`](session-take-control.md), and nothing of the
  session. Its `control` is `not_controlling`, and its `message` is one of
  two sentences:

  | `message` | When |
  |---|---|
  | `This session is being viewed elsewhere.` | Another web view or another client took the session from this web view, and has not let go of it since. |
  | `This session is not controlled here.` | Otherwise. |

- A `placeholder` can be followed by a `selection` with `live` and a `show`
  that the web view did not ask for: the session came back to it, as
  [Selection](README.md#selection) says. No `result` comes with them.
- When the selected session is deleted, a `selection` of the session that takes
  its place in the list comes without a request, or one of none. Nothing is
  taken for it: a connected session is a `placeholder`, as
  [`session_delete`](session-delete.md) says.
- A `selection` that names a session can also come without a request soon
  after a [`hello`](hello.md) whose `opened` is `user`.
- A web view that is sent a `placeholder` is sent nothing more of the session
  until its next `show`. Terminal bytes that were sent before the
  `placeholder` may still arrive after it; the web view acknowledges them
  and draws none of them.
- `history` is what was kept of a session that ended or that is not
  connected. Any number of web views may read it at once, and none controls
  the session. `control` is `history`, and `message` is the banner that the
  web view shows over it: the session's status, what is done to reach it
  again, and that this is history. The [acceptance
  page](../../behaviour/web-monitor/acceptance-sessions.md#retained-history)
  lists the words for each state.
- When a `live` session becomes `history` and the web view had drawn it, that
  picture is the history. It stays, and no new `show` is needed for it. The
  user keeps the place they had scrolled to.
- On `history` the web view sends no input. What it sends all the same reaches
  no session, and a paste is refused as `unavailable`.
- When the session is connected again, each web view is sent a `selection`
  with another `view`, and shows nothing of the history from then on. The web
  view that held the session when it was lost gets `live`, and any other gets
  `placeholder`. Having read the history gives no claim to the session.
- `empty` is a session that is not connected and of which nothing was kept,
  such as one that still starts. Its `control` is null, and its `message` says
  how it stands and what is done to reach it again: the banner's words without
  `· read-only history`, such as `Starting`, or
  `Unavailable · Not reconnecting: <why>`. `<why>` is another party's words,
  written without any character that changes the direction of text. The web view shows
  `No terminal content is available.` with `message` under it.
- For `none` the web view says what [`monitor`](monitor.md) and
  [`sessions`](sessions.md) tell: how far the monitor's start has come, or that
  there are no sessions to show, or that none is selected.
- For the `view` `too_large` the `message` is
  `This session's screen is too large to show here`. The web view shows it and
  nothing of the session, and what the user types there reaches no session.
  History can be too large as well: its `control` is then `history`. For a
  live session the web monitor goes on controlling the session, and another monitor or a
  terminal may show it. Once the session's screen fits again, a `selection`
  with the `view` `live` and then a [`show`](show.md) come without a request.
- `older_omitted` is about the picture as the latest `show` began it. A
  program that clears its history afterwards has no older output, and no new
  `selection` says so.
- It has no answer.

## Example

A web view that shows no session, one whose session the web monitor
controls, one that lost that session to another web view, one that reads the
history of a session that failed, and one whose session is too large:

```text
<- {"type":"selection","session":null,"view":"none","control":null,
    "message":null,"older_omitted":false}
<- {"type":"selection","session":"0b7c…","view":"live","control":"controlling",
    "message":null,"older_omitted":false}
<- {"type":"selection","session":"0b7c…","view":"placeholder",
    "control":"not_controlling",
    "message":"This session is being viewed elsewhere.","older_omitted":false}
<- {"type":"selection","session":"0b7c…","view":"history","control":"history",
    "message":"Failed (exit 2) · read-only history","older_omitted":false}
<- {"type":"selection","session":"0b7c…","view":"too_large",
    "control":"controlling",
    "message":"This session's screen is too large to show here",
    "older_omitted":false}
```
