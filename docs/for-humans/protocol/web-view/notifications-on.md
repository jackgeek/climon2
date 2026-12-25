# notifications_on

A [web view](../../../../GLOSSARY.md#web-monitor) turns on the
[notifications](../../../../GLOSSARY.md#web-monitor) of its own
[paired browser](../../../../GLOSSARY.md#web-monitor): it gives the
[web monitor](../../../../GLOSSARY.md#web-monitor) the subscription that the browser made at
its [push service](../../../../GLOSSARY.md#web-monitor) with the key from
[`notifications_key`](notifications-key.md). See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1419](https://github.com/jackgeek/climon2/issues/1419)), for a web
monitor that offers notifications:
see [Where notifications are offered](notifications-key.md#where-notifications-are-offered).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `notifications_on` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `endpoint` | text | Where the browser's notifications are sent: the subscription's address at its push service. An `https` address of at most 2,048 [bytes](../TERMS.md#byte), with a host name in lower case, no port, and a path of visible [ASCII](../TERMS.md#ascii) characters. |
| `key` | text | The subscription's public key (`p256dh`): an uncompressed P-256 point of 65 bytes, as [base64url](../TERMS.md#base64url) without padding. |
| `secret` | text | The subscription's secret (`auth`): 16 bytes, as base64url without padding. |
| `renewal` | true or false | False when the user turned notifications on. True when the page made the subscription again by itself, for one that the push service [ended](browsers.md). |

No field names a browser. The subscription is always that of the paired
browser whose signed-in connection the message came on.

## The web monitor answers

One [`result`](result.md). Its `error` is null when the subscription is
kept. Otherwise its `code` is one of:

| Code | Meaning |
|---|---|
| `push_host` | `endpoint` is not an address the web monitor sends to: it is no `https` address of the form above, or its host is neither a known push host nor a listed one. `text` is null: the web view is told no reason. |
| `unavailable` | Notifications are [not offered](notifications-key.md#where-notifications-are-offered), or the subscription could not be saved. `text` says why. |

In both cases nothing is kept and nothing is sent.

After a `result` without an error to a request whose `renewal` is false, the
web monitor sends the browser one test notification through its push
service: the [payload](notification.md) with the title `climon2` and the
body `Notifications are on`. A renewal is kept in the same way and gets no
test notification: nobody pressed anything, so nothing is shown.

## Rules

- A `result` without an error proves that the subscription is saved on the
  serving machine and that the home has its notification key. It does not
  prove that the test notification arrived, or that the push service took
  it: what became of a send is recorded on the serving machine alone.
- `renewal` decides only whether the test notification is sent. The web
  monitor does not check it against what it knows of the subscription: a
  user can turn notifications on while the earlier subscription is marked
  as ended, and that is no renewal.
- **One subscription for each paired browser.** A new one takes the place
  of the one the browser had, also of one that its push service
  [ended](browsers.md), and keeps that one's choice of
  [`notifications_hide_names`](notifications-hide-names.md). A browser
  that subscribes for the first time shows session names.
- Subscriptions are kept in a file only the user of the serving machine can
  read. A notification is sent only to a browser that is paired at that
  moment, at the [address](README.md#shared-terms) it was paired at.
- Only a web view can send this message, and only for itself. Any web view
  ([`browser_mute`](browser-mute.md)) and the serving machine
  (`c2 web edit --notifications off`) can turn another browser's
  notifications off; none can turn them on.
- The subscription lasts as long as the pairing. When the pairing is
  revoked, forgotten or ends because it was not used for its days, the web
  monitor deletes the subscription.
- A browser that was paired at an address the web monitor is not served at
  now is sent nothing, and nothing is kept to send it later.
- **Which hosts are sent to.** A subscription is taken only when the host
  of `endpoint` is a known push host or one the user of the serving machine
  listed by its exact name in `web.notifications.extra_push_hosts`
  ([ADR 0020](../../../adr/0020-notifications-use-web-push.md)). A known
  push host is any host under `push.apple.com`, `notify.windows.com` or
  `push.services.mozilla.com`, and `fcm.googleapis.com` and
  `jmt17.google.com` exactly. Any other host is refused with `push_host`.
  The web view is told no reason. The serving machine's terminal, its log
  and `c2 web status` name the host and the setting, and nothing else of
  the address.
- **One form of a host name.** A host is compared by its exact name as
  `endpoint` writes it: labels of `a-z`, `0-9` and `-` joined by dots, in
  lower case. A name with a capital letter or with a dot after it, an
  address that names a port, the HTTPS port among them, and an address
  written as numbers are each refused with `push_host`, at a known push
  host as at any other. A browser writes its push service's address in
  none of these ways.
- The host is checked again for every notification. A subscription whose
  host is no longer listed is kept and sent nothing. The serving machine
  says at its start that it is not working, and `c2 web status` marks it
  `not working`. It is sent to again once the web monitor is started with
  the host listed.
- A `key` or `secret` that is not as the table has it, an `id` that does not
  rise, and a field that is missing, unknown or given twice close the socket
  with code 4007. Nothing is kept. Where notifications are not offered the
  answer is `unavailable`, whatever the fields hold.

## Example

```text
-> {"type":"notifications_on","id":2,
    "endpoint":"https://push.example.net/push/JzLQ3raZJfFBR0aqvOMsLrt54w4rJUsV",
    "key":"BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
    "secret":"BTBZMqHH6r4Tts7J_aSIgg"}
<- {"type":"result","id":2,"error":null}
```

An address that is not sent to, here because nobody listed its host:

```text
-> {"type":"notifications_on","id":3,"endpoint":"https://push.example.org/a",
    "key":"BCVx…","secret":"BTBZ…"}
<- {"type":"result","id":3,"error":{"code":"push_host","text":null}}
```
