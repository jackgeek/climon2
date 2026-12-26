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
([#1370](https://github.com/jackgeek/climon2/issues/1370)), and so is one
that is `itself`, with `page` and `session`
([#1388](https://github.com/jackgeek/climon2/issues/1388)), and one that
is `notification`, with `notification`
([#1424](https://github.com/jackgeek/climon2/issues/1424)).**

## The web view sends

Once, after [`sign_in`](sign-in-message.md). It may send both without
waiting in between. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `hello` |
| `opened` | text | Why the page connected: `user`, `notification` or `itself`. See [Hello](README.md#hello). |
| `page` | text | The page's identifier: 32 lower-case hexadecimal digits. The page makes it at random when it loads, gives the same one on every connection, and keeps it nowhere. |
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
[`monitor`](monitor.md), [`sessions`](sessions.md), [`relays`](relays.md),
[`selection`](selection.md), [`bindings`](bindings.md),
[`availability`](availability.md), [`preferences`](preferences.md),
[`browsers`](browsers.md) and [`pairing`](pairing.md). A long list takes
several `sessions` messages.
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
- When `opened` is `itself` and `session` is not null, the web view comes
  back to that session, as [Hello](README.md#hello) says. The first
  [`selection`](selection.md) already names the session and says how it
  stands. A [`show`](show.md) follows when this web view has it. There is no
  `result`. The answers may wait for a moment until the web monitor knows
  how the session stands.
- When `opened` is `notification` and `notification` is the number of a
  [notification](notification.md) that this web monitor sent, the web view
  goes to that notification's session and takes it, as
  [`session_select`](session-select.md) does, whatever its paired browser
  showed last. A second [`selection`](selection.md) names the session, and
  a [`show`](show.md) follows once this web view has it. A session that has
  ended shows its history. There is no `result`.
- A number that stands for no session, a session that is no longer listed,
  and a `notification` that is null leave the first `selection`, whose
  `session` is null. The web view is not told which it was. The page then
  shows its sessions list.
- The number proves nothing. It is acted on only in the `hello` of a web
  view that has signed in, and only when `opened` is `notification`. The
  session is not kept as the one that the paired browser showed last.
- A page that is already open when its user taps a notification sends
  [`notification_tap`](notification-tap.md).
- `opened` is `itself` also when the page reloaded itself because it was of
  another [build](README.md#versions). `page` is then new, and `session` is
  that of the page before it, null if that one showed none.
- `opened` is `user` also when the user pressed Reconnect. `session` is then
  null, though the page has shown one.
- When `opened` is `user`, the web monitor does not act on `session`.
- With [16 web views](README.md#how-many-web-views) connected, one whose
  `opened` is `itself` is closed with code 4005, and nothing of its `hello` is
  acted on. Any other displaces one.
- With no [memory](README.md#memory-for-a-web-view) for the web view it is
  closed with code 4006 in place of the answers, and nothing of its `hello` is
  acted on.
- With no session to go to, the first `selection` stays, whose `session` is
  null, and no error is sent. The page then shows its sessions list.

## Example

```text
-> {"type":"hello","opened":"user",
    "page":"9c1f04d27ab35e8860f1b2c3d4e5f607","session":null,"notification":null,
    "report":{"visible":true,"focused":true,"presence":"viewed",
    "size":{"columns":120,"rows":40},"scrolled":false,"highlighted":null}}
<- {"type":"setup",…}
<- {"type":"monitor",…}
<- {"type":"sessions",…}
<- {"type":"selection",…}
<- {"type":"bindings",…}
<- {"type":"availability",…}
<- {"type":"preferences",…}
<- {"type":"pairing","pairing":null}
<- {"type":"selection","session":"0b7c…",…}
<- {"type":"show","restoration":1,"session":"0b7c…",…}
```

The same page, which lost that connection and connected again by itself. Its
session was left alone:

```text
-> {"type":"hello","opened":"itself",
    "page":"9c1f04d27ab35e8860f1b2c3d4e5f607","session":"0b7c…",
    "notification":null,"report":{…}}
<- {"type":"setup",…}
<- {"type":"monitor",…}
<- {"type":"sessions",…}
<- {"type":"selection","session":"0b7c…","view":"live",…}
<- {"type":"bindings",…}
<- {"type":"availability",…}
<- {"type":"preferences",…}
<- {"type":"pairing","pairing":null}
<- {"type":"show","restoration":1,"session":"0b7c…",…}
```
