# challenge

The web monitor asks a browser to prove that it holds a paired key. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md). [Signing in and pairing](sign-in.md) holds
the whole exchange and the exact bytes that are signed.

**Status: implemented
([#1333](https://github.com/jackgeek/climon2/issues/1333)).**

## The web monitor sends

Once on each connection, as the first message after the upgrade to a
[WebSocket](../TERMS.md#websocket), to a page of its own build. It is one text
message that holds a [JSON](../TERMS.md#json) object with exactly two fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `challenge` |
| `nonce` | text | 32 random [bytes](../TERMS.md#byte) from the operating system, as [base64url](../TERMS.md#base64url) text without padding: 43 characters. |

## The web view answers

[sign_in](sign-in-message.md), within the time the connection has.

## Rules

- Every connection gets a nonce of its own, and a nonce is good for that
  connection alone. An answer made for one connection signs in on no other.
- The web monitor sends nothing else until the browser has signed in.
- A page of another build gets no challenge. Its socket is closed with code
  4000, so that it reloads itself.
- A web monitor that cannot get random bytes ends the connection without a
  challenge.
- No nonce is written to the log.

## Example

```text
<- {"type":"challenge","nonce":"q83vEjRWeJCrze8SNFZ4kKvN7xI0VniQq83vEjRWeJA"}
```
