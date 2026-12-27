# browser_mute

A web view turns off the
[notifications](../../../../GLOSSARY.md#web-monitor) of one
[paired browser](../../../../GLOSSARY.md#web-monitor), which may be its own.
No message turns another browser's notifications on. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1423](https://github.com/jackgeek/climon2/issues/1423)), in a web monitor
that offers notifications: see
[Where notifications are offered](notifications-key.md#where-notifications-are-offered).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `browser_mute` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `browser` | text | The [browser ID](../../../../GLOSSARY.md#web-monitor) of the browser whose notifications are turned off. |

## The web monitor answers

First it deletes that browser's subscription from the file of subscriptions.
Then it sends one [`result`](result.md), a text message with exactly these
fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the browser's notifications are off. Otherwise `code` and `text`, as the rules below say. |

## Rules

- The message has no field that says on or off. It turns notifications off
  and nothing else. Only the browser itself turns them on, with
  [`notifications_on`](notifications-on.md) on its own connection.
- A `result` without an error proves that the web monitor holds no
  subscription for that browser, and that no notification is handed to its
  [push service](../../../../GLOSSARY.md#web-monitor) from then on. It does
  not prove anything about a notification that was handed over before.
- A browser that is paired at more than one address has one browser ID, and
  its notifications are turned off at every one of them.
- A browser whose notifications were off already stays as it is. That is no
  error.
- Every web view is then sent [`browsers`](browsers.md), in which the browser
  has `notifications` false. A web view of that browser shows its switch as
  off, and removes what it kept in its browser for notifications.
- Nothing else of the pairing changes: the browser stays paired, and its web
  views stay connected.
- `gone`, with a null `text`: no paired browser has that browser ID. Any text
  that is no browser ID gets this answer too. Nothing is changed.
- `unavailable`: notifications are
  [not offered](notifications-key.md#where-notifications-are-offered), or the
  file of subscriptions could not be changed. `text` says why. Nothing is
  changed.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type close the socket with
  [close code](README.md#close-codes) 4007. Nothing is changed.
- `c2 web edit --notifications off` does the same from the serving machine,
  with the web monitor running or stopped.

## Example

A web view turns another browser's notifications off, and then asks the same
of a browser that is paired no longer.

```text
-> {"type":"browser_mute","id":1,"browser":"5f2c91ab"}
<- {"type":"result","id":1,"error":null}
-> {"type":"browser_mute","id":2,"browser":"0c77e1d4"}
<- {"type":"result","id":2,"error":{"code":"gone","text":null}}
```
