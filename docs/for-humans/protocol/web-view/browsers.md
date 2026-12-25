# browsers

Every [paired browser](../../../../GLOSSARY.md#web-monitor) and every passkey
of the climon2 home, and which browsers are connected now. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1356](https://github.com/jackgeek/climon2/issues/1356)), with the two
fields of a browser that say whether it has notifications on and whether
they hide names
([#1424](https://github.com/jackgeek/climon2/issues/1424)), the one that
says that they ended
([#1422](https://github.com/jackgeek/climon2/issues/1422)), and the one that
says whether they are sent
([#1423](https://github.com/jackgeek/climon2/issues/1423)).**

## The web monitor sends

Once after [`hello`](hello.md), before [`pairing`](pairing.md), and again to
every [web view](../../../../GLOSSARY.md#web-monitor) whenever anything in it
changes. It is one text message that holds a [JSON](../TERMS.md#json) object
with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `browsers` |
| `browsers` | list of objects | One for each pairing, in the order they were made. |
| `passkeys` | list of objects | One for each passkey, in the order they were added. |

A browser:

| Field | Type | Meaning |
|---|---|---|
| `id` | text | Its [browser ID](../../../../GLOSSARY.md#web-monitor). |
| `name` | text | Its name. |
| `address` | text | The [address](README.md#shared-terms) it was paired at. |
| `paired` | whole number | When it was paired, in seconds since the Unix epoch. |
| `last_used` | whole number | When it was last used, in seconds since the Unix epoch. For a browser that was never used since, when it was paired. |
| `views` | whole number from 0 | How many web views it has now. |
| `since` | whole number or null | When the earliest of those web views connected, in seconds since the Unix epoch. Null when it has none. |
| `notifications` | true or false | Whether its [notifications](../../../../GLOSSARY.md#web-monitor) are on: the web monitor holds a subscription for it. False where notifications are [not offered](notifications-key.md#where-notifications-are-offered). |
| `notifications_working` | true or false | Whether its notifications are on and are sent. False while `notifications` is false, and while the host of its [push service](../../../../GLOSSARY.md#web-monitor) is not among those the web monitor [sends to](notifications-on.md): then they are on in the browser, and nothing arrives. |
| `notifications_ended` | true or false | Whether its notifications were on and its push service said that the subscription is gone. The web monitor has deleted it. True until the browser subscribes again or turns notifications off, and false while `notifications` is true. |
| `hide_names` | true or false | Whether its notifications say fixed words in place of a session's name ([`notifications_hide_names`](notifications-hide-names.md)). False while `notifications` is false. |

A passkey:

| Field | Type | Meaning |
|---|---|---|
| `id` | text | Its [passkey ID](sign-in.md#the-passkey-id). |
| `name` | text | Its name. |
| `added` | whole number | When it was added, in seconds since the Unix epoch. |
| `last_used` | null | The web monitor does not keep when a passkey was last used. |

## Rules

- Each message replaces the one before it. A web view that is behind gets the
  newest alone.
- A browser that is paired at two addresses has one browser ID and two
  objects. Each counts the web views of its own address.
- A web view counts for its browser from the moment its
  [`sign_in`](sign-in-message.md) was accepted, whatever it has said since.
- `last_used` is what the file of paired browsers holds. For a browser with
  `views` above 0 it may be up to an hour old: such a browser is in use now.
- A name is text that a browser supplied. It is plain data here, never
  markup, and has no control character.
- The message follows a change within a moment of it, whoever made the
  change: a web view, a `c2 web` command, or a browser that connects or
  leaves. A web view that asked for the change gets its
  [`result`](result.md) first.
- `notifications` says what the web monitor holds, and not whether the
  browser still shows notifications: a browser whose user took the
  permission away stays `true` until its subscription is removed. A web
  view shows its own browser's switches from its own object here.
- Any web view can turn a browser's notifications off
  ([`browser_mute`](browser-mute.md)). None turns another browser's on.
- A pairing that ended, by whatever means, has no subscription: the web
  monitor deletes it when the pairing ends.
- A web view whose own browser has `notifications_ended` subscribes again, by
  itself, with [`notifications_key`](notifications-key.md) and
  [`notifications_on`](notifications-on.md), once on each connection. It does
  so only where the browser says that its user allows notifications, and it
  never asks the user for that. The new subscription keeps the choice to hide
  names that the old one had. The web view says that it is a renewal, so
  no test notification is sent for it.
- A pairing that ended because it was not used for its days is not in the
  list, from the moment it ended.
- A file that cannot be read gives an empty list. The message does not say
  so.
- The message says who is connected now and nothing of the past: there is no
  history of connections, and nothing in it ends one. To cut a browser off,
  [revoke](browser-revoke.md) it.
- It has no answer.

## Example

```text
<- {"type":"browsers","browsers":[
     {"id":"5f2c91ab","name":"Phone","address":"http://localhost:7280",
      "paired":1797498720,"last_used":1797585120,"views":2,"since":1797980709,
      "notifications":true,"notifications_working":true,
      "notifications_ended":false,"hide_names":false},
     {"id":"0c77e1d4","name":"Laptop","address":"https://buildbox.example.net",
      "paired":1797585120,"last_used":1797585120,"views":0,"since":null,
      "notifications":false,"notifications_working":false,
      "notifications_ended":false,"hide_names":false}],
    "passkeys":[
     {"id":"1fe5bd18","name":"Key","added":1797498720,"last_used":null}]}
```

The message is one line. It is broken here to fit the page.
