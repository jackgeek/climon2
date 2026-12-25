# The notification payload

What a [notification](../../../../GLOSSARY.md#web-monitor) holds, and the
request that carries it. It is the one message of this protocol that does
not travel on the web view's connection: the web monitor hands it to the
browser's [push service](../../../../GLOSSARY.md#web-monitor) by
[Web Push](../TERMS.md#web-push), and the push service delivers it to the
device. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: the payload, its encryption and the request are implemented
([#1418](https://github.com/jackgeek/climon2/issues/1418)), and so are the
test notification and the record of each send
([#1419](https://github.com/jackgeek/climon2/issues/1419)), what a tap
brings ([#1424](https://github.com/jackgeek/climon2/issues/1424)), that
one is sent only when nobody is looking
([#1421](https://github.com/jackgeek/climon2/issues/1421)), and how many one
browser is sent, and what is tried again
([#1422](https://github.com/jackgeek/climon2/issues/1422)). It is sent
over HTTPS by a web monitor that
[offers notifications](notifications-key.md#where-notifications-are-offered).**

## The web monitor sends

One payload for each subscribed browser when a session comes to need
attention, and when a session reaches its final outcome. One more goes to a
browser whose user has just turned notifications on with
[`notifications_on`](notifications-on.md): the test notification. And when
more happened than a browser is told of, one says so. It is a
[JSON](../TERMS.md#json) object in the declarative format of Web Push,
which a browser shows as it is, with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `web_push` | whole number | `8030`: the format's own mark. |
| `notification` | object | What to show: the four fields below and no other. |

| Field of `notification` | Type | Meaning |
|---|---|---|
| `title` | text | The session's label: its machine and `: ` first when it is a relay's, then its name and ` • ` when it has one, then its title or command. At most 100 characters. For a browser that hides session names: `climon2`. |
| `body` | text | `Needs attention`, `Succeeded` or `Failed`. For a browser that hides session names: `A session needs attention`, `A session succeeded` or `A session failed`. |
| `navigate` | text | The address a tap opens: the one the browser was paired at, then `/#notification=` and the number of `tag`. |
| `tag` | text | A whole number from 0 to 9,007,199,254,740,991, in decimal. It stands for the session. A device that honours it replaces the session's older notification. |

The test notification is about no session. Its `title` is `climon2` and its
`body` is `Notifications are on`, for every browser, and its number stands
for no session.

The notification that says that more occurred is about no session either. Its
`title` is `climon2` and its `body` is `More events occurred. Open climon2`,
for every browser. Its number is always 0, which is never the number of a
session, so a device that honours `tag` replaces an older one with it. A tap
on it opens the sessions list.

## Rules

- **Text.** `title` and `body` are plain text. A title holds no control
  character and no character that changes the direction of text. A label
  longer than 100 characters is cut to 99 and ends with `…`.
- **The number** is drawn at random when a session is first told of, and
  stays the same while the web monitor runs. It means nothing to anybody
  else. A page that was opened by a tap gives it back in
  [`hello`](hello.md), and a page that was open already in
  [`notification_tap`](notification-tap.md).
- **In the browser.** A browser that shows a declared payload itself
  needs no worker, and gets none. In any other, the page registers the
  notification worker of [`/notify/worker.js`](http.md) when its user
  turns notifications on, and unregisters it when they are off. The
  worker shows the title, the body and the tag of a payload that is
  exactly as above, and fixed words that name no session for anything
  else. On a tap it opens or focuses the page at the page's own address,
  with the number when `navigate` is exactly that address and a number,
  and never any other address. It keeps nothing and answers no request.
- **Encryption.** The payload is encrypted to the subscription's key as
  [RFC 8291](https://www.rfc-editor.org/rfc/rfc8291) says, with a new
  sender key and salt each time, as one record of the `aes128gcm` content
  coding ([RFC 8188](https://www.rfc-editor.org/rfc/rfc8188)). The payload
  is padded inside the encrypted part so that the body of every request is
  exactly 2,048 [bytes](../TERMS.md#byte), whatever it says.
- **The request** is `POST` to the subscription's address, over HTTPS, with
  these headers and no other: `Host`, `Authorization`, `Content-Encoding:
  aes128gcm`, `Content-Type: application/octet-stream`, `Content-Length`,
  `TTL: 3600`, `Urgency: high` and `Connection: close`. So a push service
  may hold a notification for at most an hour. There is never a `Topic`
  header.
- **`Authorization`** is `vapid t=<token>, k=<key>`
  ([RFC 8292](https://www.rfc-editor.org/rfc/rfc8292)). The key is the
  climon2 home's notification key, the same that
  [`notifications_key`](notifications-key.md) gives a browser to subscribe
  with. The token's claims
  are `aud`, the origin of the subscription's address; `exp`, 12 hours
  after it was made; and `sub`,
  `https://github.com/jackgeek/climon2`.
- **What it proves.** Nothing. A notification grants nothing, and a tap
  opens the web view, which signs in as always.
- **Who is sent one.** Only a browser that is paired at that moment, at
  the address it was paired at. A subscription whose browser is no longer
  paired is sent nothing. Nor is a browser with a web view that is
  `visible` by its last [`report`](report.md): that web view shows the
  [toast](toast.md). Nor is one whose web view said
  [`toast_shown`](toast-shown.md) of that event while it was held.
- **When it is sent.** At once when no web view of any browser is `visible`
  and `focused`. While one is, it is held for the seconds of
  `web.notifications.hold_seconds`, or until none is. A web view whose
  connection was lost or closed is neither.
- **When it is dropped.** While it is held, a notification is dropped for
  every browser when a web view sends
  [`toast_dismissed`](toast-dismissed.md) for its toast, when its session is
  viewed in a web view, when a session that needed attention no longer
  does, and when its session is no longer listed.
- The test notification is sent at once, whoever is looking.
- **Where it is sent.** Only to a known push host or to a host the user
  listed, as [`notifications_on`](notifications-on.md) says, and the host
  is checked again for each one. A subscription whose host is no longer
  listed is kept and sent nothing.
- **How many.** One browser is sent at most five notifications of sessions in
  any 60 seconds. When there are more, it is sent the one that says that more
  occurred, at most once in 60 seconds, and nothing of the rest. One that the
  push service did not take does not count. The count starts again when a web
  view of that browser is `visible` and `focused`. The test notification is
  not counted, and nothing holds it back.
- **What is not repeated.** While the last notification that a browser was
  sent of a session said that it needs attention, that browser is not sent it
  again until the session was viewed: in a web view of any browser, or in a
  terminal while the session still needed attention. An outcome is sent
  whatever came before it.
- **The connection.** The push service's certificate is always checked,
  against the certificate authorities compiled into the web monitor
  ([ADR 0024](../../../adr/0024-web-monitor-links-a-closed-list-of-crates.md))
  and for the host the subscription names. A redirect is never followed:
  such an answer counts as a refusal. No proxy is used. A host name that
  leads to an address of the serving machine or of a private network is
  not contacted. A send has 10 seconds in all, and each request has a
  connection of its own.
- **How many at once.** At most four sends are under way at one time, and at
  most one for each browser. So one browser's notifications arrive at the push
  service in the order they were made, except one that is sent again. A push
  service that does not answer keeps no other browser waiting, unless four
  sends are without an answer at once. At most nine wait for one browser: five of sessions,
  the one that says that more occurred, the test notification, the one that
  says that a browser was paired and the one that says that the browser's
  pairing ends.
- **What is sent again.** A notification that did not reach the push service,
  or that it answered with status 429 or 503, is sent again 5 seconds after
  that, and once more 30 seconds after the second failure. It is encrypted
  anew each time, and everything on this page is judged again. It is not sent
  again when its session was viewed, its toast was dismissed, the session no
  longer needs attention or is no longer listed, or when a newer notification
  of the session waits. A `Retry-After` header is not read.
- **What is not sent again.** One that got no answer in its 10 seconds, for
  the push service may have it; and one that the push service refused. No web
  view is told of either.
- **A subscription that is gone.** When the push service answers with status
  404 or 410, the web monitor deletes the subscription. Every web view is told
  so in [`browsers`](browsers.md), and the browser subscribes again when it is
  next open, if its user still allows notifications.
- **The record.** Each send is one record on the serving machine: the
  [browser ID](../../../../GLOSSARY.md#web-monitor), the push host, the kind
  (`attention`, `outcome`, `more` or `test`), the
  session reference, the result
  (`accepted`, `gone`, `asked to wait`, `refused`, `unreachable`, `too slow`
  or `not made`) and, when it is sent again, in how many milliseconds. It holds nothing
  else of the subscription or of the session. A notification that is
  withheld is recorded only at the most detailed level.
- Outside the encrypted part, the requests about two sessions differ in
  nothing but the moment a token ends.

## Example

The payload, before it is encrypted:

```text
{"notification":{"body":"Needs attention",
    "navigate":"http://localhost:7280/#notification=4821093377190",
    "tag":"4821093377190","title":"laptop: web • npm run dev"},
 "web_push":8030}
```

The request:

```text
POST /push/JzLQ3raZJfFBR0aqvOMsLrt54w4rJUsV HTTP/1.1
Host: push.example.net
Authorization: vapid t=eyJ0eXAi…, k=BA1Hxzyi…
Content-Encoding: aes128gcm
Content-Type: application/octet-stream
Content-Length: 2048
TTL: 3600
Urgency: high
Connection: close

(2,048 bytes)
```
