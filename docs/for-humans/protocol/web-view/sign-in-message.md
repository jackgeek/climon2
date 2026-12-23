# sign_in

A browser answers its [challenge](challenge.md) with a signature of its
paired key. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).
[Signing in and pairing](sign-in.md) holds the whole exchange and the exact
bytes that are signed.

**Status: implemented
([#1333](https://github.com/jackgeek/climon2/issues/1333)). What a signed-in
web view then sends and receives comes with
[#1337](https://github.com/jackgeek/climon2/issues/1337): until then the web
monitor keeps the connection open, reads what the web view sends and sends
nothing.**

## The web view sends

Once, as its first message. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly three fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `sign_in` |
| `key` | text | The browser's public key: the 65 [bytes](../TERMS.md#byte) of the uncompressed P-256 point, as [base64url](../TERMS.md#base64url) text without padding. |
| `signature` | text | The [ECDSA](../TERMS.md#ecdsa) signature of the bytes that [sign-in](sign-in.md#signing-in) gives, with [SHA-256](../TERMS.md#sha-256-and-sha-512): 64 bytes, `r` then `s`, encoded the same way. |

## The web monitor answers

Nothing, when the browser is signed in: the connection is a web view's from
then on.

Otherwise it closes the socket with code 4003, "not paired", and no reason
text, and ends the connection.

## Rules

- A browser is signed in when all of these hold. The key is the key of a
  paired browser. That browser was paired at the address this connection
  came to. The signature checks for this connection's nonce, that key and
  that address.
- Everything else gets the same close: a key that is not paired, a pairing
  made at another address, a signature that does not check, a field that is
  missing, given twice or cannot be read, and a first message that is not `sign_in` at
  all. The close is the same bytes each time, and the web monitor does the
  same work before it sends them, so the answer does not say what was wrong.
- The web monitor reads the list of paired browsers from its file for each
  `sign_in`, so a pairing that was removed signs nobody in from then on. A
  file that cannot be read signs nobody in.
- The connection has 10 seconds from the moment the web monitor accepted it
  to a `sign_in` that signs it in. After that the web monitor ends the
  connection without a close code: being late says nothing about a pairing.
- A browser signs in on every connection it opens, and may hold several.
- No key, signature or nonce is written to the log.

## Example

```text
<- {"type":"challenge","nonce":"q83vEjRWeJCrze8SNFZ4kKvN7xI0VniQq83vEjRWeJA"}
-> {"type":"sign_in","key":"BF…","signature":"MX…"}
```

A browser that is not paired:

```text
<- {"type":"challenge","nonce":"q83vEjRWeJCrze8SNFZ4kKvN7xI0VniQq83vEjRWeJA"}
-> {"type":"sign_in","key":"BK…","signature":"Qz…"}
<- close 4003
```
