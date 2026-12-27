# pairing_start

A [web view](../../../../GLOSSARY.md#web-monitor) starts the pairing of
another browser, as `c2 web pair` does on the serving machine. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1359](https://github.com/jackgeek/climon2/issues/1359)).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `pairing_start` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `address` | text | The [address](README.md#shared-terms) the new browser will use. It must be one the web monitor is served at: a public address exactly as it is listed, or `http://localhost` with any port or none. The code is good at this address alone ([POST /pair](post-pair.md)). climon2's page sends the address its own browser was paired at. |

## The web monitor answers

One [`result`](result.md). Its `error` is null when the pairing was started.
Otherwise nothing was started, and its `code` is:

| `code` | When | `text` |
|---|---|---|
| `full` | 32 browsers are paired already. One must be revoked first. | null |
| `unavailable` | The web monitor could not read its file of paired browsers or make a [pairing code](../../../../GLOSSARY.md#web-monitor). | Why. |

Then every web view of this
[paired browser](../../../../GLOSSARY.md#web-monitor) gets a
[`pairing`](pairing.md) with the code.

## Rules

- A `result` without an error proves that the code is outstanding, for two
  minutes. It does not prove that any browser will enter it.
- The pairing is the same one `c2 web pair` starts: the same code, the same
  [check number](../../../../GLOSSARY.md#web-monitor), the same approval and
  the same limits. [POST /pair](post-pair.md) has them.
- There is one pairing at a time. A new one ends the one under way at once,
  whoever started it, and that one's code is refused from then on. The web
  view that sent the request is then told so in a
  [`notice`](notice.md).
- The pairing belongs to the paired browser, one key at one address, and to
  no connection. Any web view of that browser may send
  [`pairing_approve`](pairing-approve.md) or
  [`pairing_cancel`](pairing-cancel.md) for it.
- Only a web view can send this message, so only a paired browser that has
  signed in can start a pairing. Nothing a browser sends before that starts
  one.
- An `address` the web monitor is not served at, an `id` that does not rise,
  and a field that is missing, unknown or given twice close the socket with
  code 4007. Nothing is started.
- **The limit is judged here**
  ([#1362](https://github.com/jackgeek/climon2/issues/1362)), and again
  when the browser is approved ([`pairing_approve`](pairing-approve.md)). A
  pairing that is refused with `full` takes nobody's place: one that is
  under way goes on. Nothing is removed to make room, and a pairing that
  ended without use does not count against the 32.

## Example

```text
-> {"type":"pairing_start","id":1,"address":"http://localhost:7280"}
<- {"type":"result","id":1,"error":null}
<- {"type":"pairing","pairing":{"state":"code",
    "address":"http://localhost:7280","code":"7KQ2MZ4T","expires_ms":120000}}
```
