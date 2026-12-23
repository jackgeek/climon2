# browser_revoke

A web view revokes one
[paired browser](../../../../GLOSSARY.md#web-monitor), which may be its own.
See the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and
the [technical terms](../TERMS.md).

**Status: implemented
([#1355](https://github.com/jackgeek/climon2/issues/1355)).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `browser_revoke` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `browser` | text | The [browser ID](../../../../GLOSSARY.md#web-monitor) of the browser to revoke. |

## The web monitor answers

First it removes the browser from the file of paired browsers and closes
every [web view](../../../../GLOSSARY.md#web-monitor) of that browser with
[close code](README.md#close-codes) 4003. Then it sends one
[`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the browser is revoked. Otherwise `code` and `text`, as the rules below say. |

A web view that revokes its own browser gets no `result`. It is closed with
4003 as every other web view of that browser is.

## Rules

- Nothing is asked first, and nothing waits: a web view of the revoked browser
  is told nothing more from the moment the request is read, and nothing more
  is taken from it.
- A `result` without an error proves that the browser is out of the file and
  that each of its web views has been sent its close. From then on no
  [`sign_in`](sign-in-message.md) of that browser's key is accepted: each is
  closed with 4003, as that of any browser that is not paired.
- A browser that is paired at more than one address has one browser ID, and
  is revoked at every one of them.
- A pairing that the revoked browser started from one of its web views is
  cancelled.
- `gone`, with a null `text`: no paired browser has that browser ID. Any text
  that is no browser ID gets this answer too. Nothing is changed and nobody
  is closed.
- `unavailable`: the file of paired browsers could not be changed, and `text`
  says why. Nobody is revoked and nobody is closed.
- The web monitor does not remove the key that the browser keeps. A page
  whose own browser was revoked shows the pairing page, and its browser can
  be paired again.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type close the socket with code 4007. Nothing is
  changed.

## Example

A web view revokes another browser, then a browser that is already gone, then
its own.

```text
-> {"type":"browser_revoke","id":1,"browser":"5f2c91ab"}
<- {"type":"result","id":1,"error":null}
-> {"type":"browser_revoke","id":2,"browser":"5f2c91ab"}
<- {"type":"result","id":2,"error":{"code":"gone","text":null}}
-> {"type":"browser_revoke","id":3,"browser":"0c77e1d4"}
<- close 4003
```
