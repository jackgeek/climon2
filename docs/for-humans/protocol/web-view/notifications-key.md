# notifications_key

A [web view](../../../../GLOSSARY.md#web-monitor) asks for the key its browser needs to
subscribe to [notifications](../../../../GLOSSARY.md#web-monitor): the public half of the
climon2 home's notification key, which signs every notification the
[web monitor](../../../../GLOSSARY.md#web-monitor) sends by [Web Push](../TERMS.md#web-push).
It is the first step of turning notifications on, and
[`notifications_on`](notifications-on.md) is the second. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1419](https://github.com/jackgeek/climon2/issues/1419)), for a web
monitor that offers notifications. No released web monitor offers them yet:
see [Where notifications are offered](#where-notifications-are-offered).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `notifications_key` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |

## The web monitor answers

One [`result`](result.md). When its `error` is null it has one more field:

| Field | Type | Meaning |
|---|---|---|
| `key` | text | The public half of the notification key: an uncompressed P-256 point of 65 [bytes](../TERMS.md#byte), as [base64url](../TERMS.md#base64url) without padding. It is what a browser's push manager takes as the application server key. |

Otherwise its `code` is `unavailable`, and `text` says why: notifications
are not offered, or the key could not be made or read. There is no `key`
then.

## Rules

- **Made on first use.** A climon2 home has no notification key until a web
  view first sends this message, or first sends `notifications_on`. The
  request that finds none makes one and keeps it in a file only the user of
  the serving machine can read. Every later request gives the same key, to
  every [paired browser](../../../../GLOSSARY.md#web-monitor) of the home.
- A `result` without an error proves that the home has that key now. It
  does not prove that any browser subscribed, and nothing is sent because
  of it.
- The key is public. It lets nobody send a notification and nobody sign in.
- Only a web view can send this message, so only a paired browser that has
  signed in can cause the key to be made.
- An `id` that does not rise, and a field that is missing, unknown or given
  twice, close the socket with code 4007. No key is made.

## Where notifications are offered

[`setup`](setup.md) says in `notifications` whether this web monitor offers
them. It does not when the setting `web.notifications.enabled` of the
serving machine is off, when the home's file of subscriptions or of paired
browsers is damaged, and in a build that has nothing to carry a request to a
[push service](../../../../GLOSSARY.md#web-monitor). That last case is every released web
monitor so far: sending needs TLS, which comes with a later change.

Where notifications are not offered, this message,
[`notifications_on`](notifications-on.md),
[`notifications_off`](notifications-off.md) and
[`notifications_hide_names`](notifications-hide-names.md) are each answered
with `unavailable` and the reason. No key is made, no subscription is kept
or changed, and nothing is sent.

## Example

```text
-> {"type":"notifications_key","id":1}
<- {"type":"result","id":1,"error":null,
    "key":"BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs"}
```

With the setting off:

```text
-> {"type":"notifications_key","id":1}
<- {"type":"result","id":1,"error":{"code":"unavailable",
    "text":"Notifications are turned off on the serving machine."}}
```
