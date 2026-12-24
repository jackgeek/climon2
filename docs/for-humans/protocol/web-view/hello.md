# hello

A web view that has signed in says that it is ready, why it connected and how
it presents its session. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1337](https://github.com/jackgeek/climon2/issues/1337)). The web monitor
checks every field and answers with the state messages. Its `report` is
acted on as every [`report`](report.md) is
([#1339](https://github.com/jackgeek/climon2/issues/1339)). An `opened`
that is `user` is acted on
([#1370](https://github.com/jackgeek/climon2/issues/1370)). The other two,
`session` and `notification` are not acted on yet: such a web view shows a
session only once its user selects one.**

## The web view sends

Once, after [`sign_in`](sign-in-message.md). It may send both without
waiting in between. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `hello` |
| `opened` | text | Why the page connected: `user`, `notification` or `itself`. See [Hello](README.md#hello). |
| `session` | text or null | The session reference of the session it showed last. |
| `notification` | whole number from 0, or null | The number of the notification that opened the page. |
| `report` | object | The first report: the six fields below. |

| Field of `report` | Type | Meaning |
|---|---|---|
| `visible` | true or false | Whether the page can be seen. |
| `focused` | true or false | Whether the page has the keyboard focus. |
| `presence` | text | How much of the session shows: `covered`, `glanced` or `viewed`. |
| `size` | object or null | `columns`, from 2 to 500, and `rows`, from 1 to 200: a size a session can have. Null when there is no room for a terminal. |
| `scrolled` | true or false | Whether the page is scrolled back from the newest output. |
| `highlighted` | text or null | The session reference of the highlighted row, if one is. |

A field that may be null must still be there.

## The web monitor answers

Each of these once, in this order: [`setup`](setup.md),
[`monitor`](monitor.md), [`sessions`](sessions.md),
[`selection`](selection.md), [`preferences`](preferences.md) and
[`pairing`](pairing.md). A long list takes several `sessions` messages.
From then on it sends one of them again only when it changes.

## Rules

- The connection has 10 seconds from the moment it was signed in. After that
  the web monitor ends it without a close code.
- The web monitor sends nothing between `challenge` and `hello`.
- After `sign_in`, any other first message closes the socket with code 4007.
  So do a second `hello`, a field that is missing, unknown, given twice or
  out of range, and a binary message.
- A first message that is `hello` instead of `sign_in` is an answer to the
  challenge that signs nobody in: it gets code 4003.
- When `opened` is `user`, the web view goes to the session that its paired
  browser showed last, as [Hello](README.md#hello) says. That comes after the
  answers: a second [`selection`](selection.md) that names the session, and a
  [`show`](show.md) once this web view has it. There is no `result`, because
  the web view made no request.
- With no session to go to, the first `selection` stays, whose `session` is
  null, and no error is sent. The page then shows its sessions list.

## Example

```text
-> {"type":"hello","opened":"user","session":null,"notification":null,
    "report":{"visible":true,"focused":true,"presence":"viewed",
    "size":{"columns":120,"rows":40},"scrolled":false,"highlighted":null}}
<- {"type":"setup",…}
<- {"type":"monitor",…}
<- {"type":"sessions",…}
<- {"type":"selection",…}
<- {"type":"preferences",…}
<- {"type":"pairing","pairing":null}
<- {"type":"selection","session":"0b7c…",…}
<- {"type":"show","restoration":1,"session":"0b7c…",…}
```
