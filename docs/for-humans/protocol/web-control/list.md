# list

A command asks the [web monitor](../../../../GLOSSARY.md#web-monitor) which
[paired browsers](../../../../GLOSSARY.md#web-monitor) are connected now.
See the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and
the [technical terms](../TERMS.md).

**Status: implemented
([#1356](https://github.com/jackgeek/climon2/issues/1356)), with how each
browser's notifications stand
([#1423](https://github.com/jackgeek/climon2/issues/1423)). `c2 web list`
sends it.**

## The command sends

Allowed once, after the [opening](hello.md), in place of any other command,
from a command of the web monitor's own build.

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `list` |

## The web monitor answers

One message, and ends the connection:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `list` |
| `browsers` | list of objects | One for each pairing, as in the `browsers` message of [web-view](../web-view/README.md). |
| `passkeys` | list of objects | One for each passkey, as in that message. |

## Rules

- The answer is made of what the files hold when it is made, and of the
  [web views](../../../../GLOSSARY.md#web-monitor) connected then. It says
  nothing of the past.
- It changes nothing, and nobody is disconnected.
- `c2 web list` reads the files itself, so it lists every browser and passkey
  with no web monitor running. It takes from the answer `views` and
  `since` of each browser, which the web monitor alone knows, and the four
  fields that say how its notifications stand. It finds a browser's object
  by `id` and `address`.
- With no web monitor running, `c2 web list` says how notifications stand by
  the file of subscriptions and the settings: on where the file holds a
  subscription for the browser, not working where the host of that
  subscription is not among those the settings send to, and off everywhere
  when `web.notifications.enabled` is off. When that file cannot be read it
  says that they are not known and ends with the
  [climon2 error code](../../../../GLOSSARY.md#installation).
- With no web monitor running, no browser is connected. A pairing that was
  not used for its days has ended and is not listed, by the command or by
  the answer, though the file may still hold it.
- `c2 web list` waits 5 seconds for the answer. With no answer, and with a
  web monitor of another build, it lists what the files hold, says that who
  is connected is not known, stops nothing and ends with the
  [climon2 error code](../../../../GLOSSARY.md#installation).
- A `list` from a command of another build, one with another field or with a
  field twice, and one that is not the first message after the opening close
  the connection.

## Example

```text
-> {"type":"hello","build":"9f31c2d07a4be815"}
<- {"type":"hello","build":"9f31c2d07a4be815","version":"0.4.0"}
-> {"type":"list"}
<- {"type":"list","browsers":[{"id":"5f2c91ab","name":"Phone","address":"http://localhost:7280","paired":1797498720,"last_used":1797585120,"views":1,"since":1797980709,"notifications":true,"notifications_working":true,"notifications_ended":false,"hide_names":false}],"passkeys":[]}
```
