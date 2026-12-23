# notifications_hide_names

A [web view](../../../../GLOSSARY.md#web-monitor) chooses whether the
[notifications](../../../../GLOSSARY.md#web-monitor) of its own
[paired browser](../../../../GLOSSARY.md#web-monitor) name a session or say fixed words, so
that the user decides what appears on a lock screen. See the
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
| `type` | text | `notifications_hide_names` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `hide` | true or false | True for fixed words and no session's name. False for the session's label. |

No field names a browser. The choice is always that of the paired browser
whose signed-in connection the message came on.

## The web monitor answers

One [`result`](result.md). Its `error` is null when the choice is saved.
Otherwise its `code` is `unavailable`, and `text` says why: notifications
are [not offered](notifications-key.md#where-notifications-are-offered),
they are not on in this browser, or the choice could not be saved. Nothing
changes then.

## Rules

- A `result` without an error proves that every notification made for this
  browser from now on says what was chosen. The
  [payload's page](notification.md) has both wordings.
- The choice is kept with the browser's subscription, so only a browser
  whose notifications are on has it. A new subscription of the same browser
  keeps it. After [`notifications_off`](notifications-off.md) it is gone,
  and the next subscription shows session names.
- An `id` that does not rise, a `hide` that is not true or false, and a
  field that is missing, unknown or given twice close the socket with code
  4007. Nothing changes.

## Example

```text
-> {"type":"notifications_hide_names","id":6,"hide":true}
<- {"type":"result","id":6,"error":null}
-> {"type":"notifications_hide_names","id":7,"hide":false}
<- {"type":"result","id":7,"error":{"code":"unavailable",
    "text":"Notifications are not on in this browser."}}
```
