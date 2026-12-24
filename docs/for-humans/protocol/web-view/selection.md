# selection

What a web view shows. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1337](https://github.com/jackgeek/climon2/issues/1337),
[#1339](https://github.com/jackgeek/climon2/issues/1339),
[#1369](https://github.com/jackgeek/climon2/issues/1369)). The web view draws
a session only for `live`, after a [`show`](show.md). For `history` nothing
is drawn yet. For `placeholder` it shows the take control screen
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
- A web view that is sent a `placeholder` is sent nothing more of the session
  until its next `show`. Terminal bytes that were sent before the
  `placeholder` may still arrive after it; the web view acknowledges them
  and draws none of them.
- It has no answer.

## Example

A web view that shows no session, one whose session the web monitor
controls, and one that lost that session to another web view:

```text
<- {"type":"selection","session":null,"view":"none","control":null,
    "message":null,"older_omitted":false}
<- {"type":"selection","session":"0b7c…","view":"live","control":"controlling",
    "message":null,"older_omitted":false}
<- {"type":"selection","session":"0b7c…","view":"placeholder",
    "control":"not_controlling",
    "message":"This session is being viewed elsewhere.","older_omitted":false}
```
