# selection

What a web view shows. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1337](https://github.com/jackgeek/climon2/issues/1337),
[#1339](https://github.com/jackgeek/climon2/issues/1339),
[#1381](https://github.com/jackgeek/climon2/issues/1381)). The web view draws
a session only for `live`, after a [`show`](show.md). For `history` nothing
is drawn yet, and `placeholder` has no `message` yet.**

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
- For the `view` `too_large` the `message` is
  `This session's screen is too large to show here`. The web view shows it and
  nothing of the session, and what the user types there reaches no session.
  The web monitor goes on controlling the session, and another monitor or a
  terminal may show it. Once the session's screen fits again, a `selection`
  with the `view` `live` and then a [`show`](show.md) come without a request.
- `older_omitted` is about the picture as the latest `show` began it. A
  program that clears its history afterwards has no older output, and no new
  `selection` says so.
- It has no answer.

## Example

A web view that shows no session, one whose session the web monitor
controls, and one whose session is too large:

```text
<- {"type":"selection","session":null,"view":"none","control":null,
    "message":null,"older_omitted":false}
<- {"type":"selection","session":"0b7c…","view":"live","control":"controlling",
    "message":null,"older_omitted":false}
<- {"type":"selection","session":"0b7c…","view":"too_large",
    "control":"controlling",
    "message":"This session's screen is too large to show here",
    "older_omitted":false}
```
