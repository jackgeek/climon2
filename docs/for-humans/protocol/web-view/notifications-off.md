# notifications_off

A [web view](../../../../GLOSSARY.md#web-monitor) turns off the
[notifications](../../../../GLOSSARY.md#web-monitor) of its own
[paired browser](../../../../GLOSSARY.md#web-monitor): the
[web monitor](../../../../GLOSSARY.md#web-monitor) removes that browser's subscription. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1419](https://github.com/jackgeek/climon2/issues/1419)), for a web
monitor that offers notifications. No released web monitor offers them yet:
see [Where notifications are offered](notifications-key.md#where-notifications-are-offered).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `notifications_off` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |

No field names a browser. The subscription is always that of the paired
browser whose signed-in connection the message came on.

## The web monitor answers

One [`result`](result.md). Its `error` is null when the browser has no
subscription any more. Otherwise its `code` is `unavailable`, and `text`
says why: notifications are
[not offered](notifications-key.md#where-notifications-are-offered), or the
change could not be saved. The subscription is then still kept.

## Rules

- A `result` without an error proves that the web monitor holds no
  subscription of this browser and sends it nothing more. A notification
  that was handed to the [push service](../../../../GLOSSARY.md#web-monitor) before may
  still arrive.
- A browser that has no subscription is answered the same, and nothing
  changes.
- It does not remove the subscription at the browser's push service: that
  is the page's to do. It does not remove the home's notification key or
  another browser's subscription.
- An `id` that does not rise, and a field that is missing, unknown or given
  twice, close the socket with code 4007. Nothing is removed.

## Example

```text
-> {"type":"notifications_off","id":5}
<- {"type":"result","id":5,"error":null}
```
