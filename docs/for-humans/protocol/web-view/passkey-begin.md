# passkey_begin

A [web view](../../../../GLOSSARY.md#web-monitor) asks for what its browser
needs to have a device make a [passkey](../TERMS.md#passkey): a challenge,
the value a device knows the user by, and the passkeys that exist already.
It is the first step of [adding a passkey](sign-in.md#adding-a-passkey), and
[`passkey_add`](passkey-add.md) is the second. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1361](https://github.com/jackgeek/climon2/issues/1361)), and in the page
([#1363](https://github.com/jackgeek/climon2/issues/1363)).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `passkey_begin` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |

## The web monitor answers

One [`result`](result.md). When its `error` is null it has three more
fields. [Bytes](../TERMS.md#byte) are [base64url](../TERMS.md#base64url)
text without padding.

| Field | Type | Meaning |
|---|---|---|
| `challenge` | text | 32 random bytes. The browser gives them to the device as the challenge. |
| `user` | text | 16 random bytes: the user ID the browser gives the device. A climon2 home has one value, drawn when its first passkey is begun. It names nobody. |
| `exclude` | list of text | The [credential ID](../TERMS.md#passkey-structures) of every passkey the [web monitor](../../../../GLOSSARY.md#web-monitor) keeps, oldest first. The browser gives them to the device, so that a device that holds one makes no second. |

Otherwise there are no such fields, and its `code` is one of:

| Code | When | `text` |
|---|---|---|
| `full` | 32 passkeys are kept. One must be removed first. | null |
| `unavailable` | The serving machine could not read or write its file of passkeys, or gave no random bytes. | The reason. |

## Rules

- **One challenge for each connection.** A challenge is good for one
  `passkey_add`, on the connection that was given it, for 2 minutes on the
  web monitor's own [monotonic clock](../TERMS.md#monotonic-clock). A second
  `passkey_begin` on the connection replaces the first one's challenge. One
  that is refused leaves the connection with no challenge.
- A challenge is kept in memory for its connection alone. It is never
  written to a file or a record, and it ends with its connection and with
  the web monitor.
- **The limit is judged here.** With 32 passkeys kept the request is
  refused, and nothing is removed to make room.
- Only a web view can send this message, so only a
  [paired browser](../../../../GLOSSARY.md#web-monitor) that has signed in
  can begin a passkey. The message names no browser.
- A `result` without an error proves nothing about a passkey: none exists
  until `passkey_add` was answered without an error.
- An `id` that does not rise, and a field that is missing, unknown or given
  twice, close the socket with code 4007. Nothing is begun.

## What the page does with it

The page asks the browser for a new passkey with the challenge, with `user`
as the user ID and `exclude` as the credentials to exclude. It asks for the
algorithm ES256 alone, a passkey the device can find by itself, user
verification required and no attestation. The
[relying party](../TERMS.md#passkey-structures) is the host name of the
address the page was loaded from. It asks the browser to wait for the device
no longer than the challenge is good for. What the browser returns goes into
[`passkey_add`](passkey-add.md), unchanged.

- The page asks for a challenge only when its user chose to add a passkey
  and gave it a name, and asks the device at once when the challenge comes.
  It keeps neither the challenge nor what the browser returned.
- A connection that is lost ends the adding: the page tells the browser to
  stop asking the device, and hands nothing over on another connection. A
  device that made a passkey all the same holds one that the web monitor
  does not know. The page says so, and that the user should remove it from
  the device.
- A `result` with these three fields is taken only when each is text and
  `error` is null. Any other shape closes the socket with code 4007, as
  [Framing](README.md#framing) says.

## Example

```text
-> {"type":"passkey_begin","id":4}
<- {"type":"result","id":4,"error":null,
    "challenge":"AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA",
    "user":"AQIDBAUGBwgJCgsMDQ4PEA",
    "exclude":["-_8"]}
```

With 32 passkeys kept:

```text
-> {"type":"passkey_begin","id":4}
<- {"type":"result","id":4,"error":{"code":"full","text":null}}
```
