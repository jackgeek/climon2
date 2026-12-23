# passkey_revoke

A web view removes one [passkey](../TERMS.md#passkey) of the
[web monitor](../../../../GLOSSARY.md#web-monitor). See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1361](https://github.com/jackgeek/climon2/issues/1361)). A passkey cannot
be used to pair yet
([#1362](https://github.com/jackgeek/climon2/issues/1362)), and no message
lists the passkeys yet
([#1356](https://github.com/jackgeek/climon2/issues/1356)).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `passkey_revoke` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `passkey` | text | The [passkey ID](sign-in.md#the-passkey-id) of the passkey to remove. |

## The web monitor answers

First it removes the passkey from the file of passkeys. Then it sends one
[`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the passkey is removed. Otherwise `code` and `text`, as the rules below say. |

## Rules

- Nothing is asked first. Any paired browser removes any passkey, whichever
  browser added it.
- A `result` without an error proves that the passkey is out of the file.
  The web monitor keeps no copy of the file: it reads it whenever it is asked
  about a passkey. So from then on the passkey is not among the `exclude` of
  [`passkey_begin`](passkey-begin.md), and nothing the web monitor does later
  can accept it.
- No web view is closed. A web view is signed in with its browser's own
  key, however that browser was paired, and a pairing ends with
  [`browser_revoke`](browser-revoke.md).
- Passkeys that share one passkey ID are all removed. An ID is 8 digits of
  a longer number, so two passkeys can share one by accident.
- `gone`, with a null `text`: no passkey has that passkey ID. Any text that
  is no passkey ID gets this answer too, a passkey's name among it. Nothing
  is changed.
- `unavailable`: the file of passkeys could not be changed, and `text` says
  why. No passkey is removed.
- The web monitor does not remove what the device keeps. The device may
  still offer the passkey, and the web monitor then refuses it as it refuses
  one it never knew.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type close the socket with code 4007. Nothing is
  changed.

## Example

A web view removes a passkey, and then asks for the same again.

```text
-> {"type":"passkey_revoke","id":1,"passkey":"1fe5bd18"}
<- {"type":"result","id":1,"error":null}
-> {"type":"passkey_revoke","id":2,"passkey":"1fe5bd18"}
<- {"type":"result","id":2,"error":{"code":"gone","text":null}}
```
