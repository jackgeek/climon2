# passkey_add

A [web view](../../../../GLOSSARY.md#web-monitor) hands over the
[passkey](../TERMS.md#passkey) that a device just made for the challenge of
[`passkey_begin`](passkey-begin.md). The
[web monitor](../../../../GLOSSARY.md#web-monitor) keeps it only when the
device verified its user. It is the second step of
[adding a passkey](sign-in.md#adding-a-passkey). See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md), which name the
[structures of a passkey](../TERMS.md#passkey-structures).

**Status: implemented
([#1361](https://github.com/jackgeek/climon2/issues/1361)), and in the page
([#1363](https://github.com/jackgeek/climon2/issues/1363)). A passkey that
was added is listed in [`browsers`](browsers.md), removed with
[`passkey_revoke`](passkey-revoke.md), and pairs a browser with
[POST /passkey](post-passkey.md).**

## The web view sends

After a [`passkey_begin`](passkey-begin.md) on the same connection. It is one
text message that holds a [JSON](../TERMS.md#json) object with exactly these
fields. [Bytes](../TERMS.md#byte) are [base64url](../TERMS.md#base64url)
text without padding.

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `passkey_add` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `name` | text | What the user calls the passkey. It is cleaned and cut as a paired browser's name is, and must not be empty then. |
| `credential` | text | The credential ID the browser returned: 1 to 1,023 bytes. |
| `client_data` | text | The client data the browser returned, byte for byte. |
| `attestation` | text | The attestation object the browser returned, byte for byte. |

## The web monitor answers

One [`result`](result.md) with no field of its own. Its `error` is null when
the passkey is kept. Otherwise its `code` is one of:

| Code | When | `text` |
|---|---|---|
| `invalid` | The passkey is not accepted, for any reason under [What is accepted](#what-is-accepted), or one with its credential ID is kept already. | null |
| `full` | 32 passkeys are kept: another connection added the 32nd since this one began. | null |
| `unavailable` | The serving machine could not read or write its file of passkeys. | The reason. |

## What is accepted

A passkey is kept only when all of this holds. Every other one gets the same
`invalid`, which does not say what was wrong.

1. The connection was given a challenge by `passkey_begin` no more than 2
   minutes ago on the web monitor's own
   [monotonic clock](../TERMS.md#monotonic-clock), and sent no `passkey_add`
   since.
2. `name` is not empty once cleaned.
3. `client_data` is one JSON object that names no member twice. Its `type` is
   `webauthn.create`, its `challenge` is that challenge as base64url without
   padding, and its `origin` is exactly the address this connection's
   [paired browser](../../../../GLOSSARY.md#web-monitor) was paired at, such
   as `http://localhost:7280`. Its `crossOrigin` is false or absent. Other
   members are not read.
4. `attestation` is one [CBOR](../TERMS.md#passkey-structures) map with
   nothing after it, of exactly three members: `fmt` is the text `none`,
   `attStmt` is an empty map, and `authData` is a byte string.
5. The authenticator data begins with the SHA-256 hash of the relying party,
   which is the host name of that address. Its flags say that the user was
   present, that **the device verified the user**, and that a new credential
   follows. They do not say that extensions follow.
6. The credential ID in the authenticator data is `credential`.
7. The public key is one [COSE key](../TERMS.md#passkey-structures) with
   nothing after it, of exactly five members in this order: the key type EC2,
   the algorithm ES256, the curve P-256, and the coordinates `x` and `y` of 32
   bytes each, which are a point of the curve.

## Rules

- **A challenge is spent by its first `passkey_add`,** whatever that came
  to. A second one needs a new `passkey_begin`.
- **The web monitor keeps only the public part:** the credential ID, the
  public key, the name, the address and the date, in a file only the user of
  the serving machine can read. Nothing in that file lets anyone use the
  passkey.
- **What is not checked.** The web monitor asks for no attestation and
  accepts none, so it does not know which make of device holds a passkey.
  It relies on the device's own statement that it verified its user. A
  passkey that a password manager syncs to other devices is accepted: adding
  one is the user's own act.
- A passkey is added for the address its connection's browser was paired
  at, and for no other.
- The message names no browser. Only a web view can send it, so only a
  paired browser that has signed in can add a passkey.
- An added passkey is one record in the web monitor's log, with the
  passkey's name and [ID](sign-in.md#the-passkey-id) and the name and
  [browser ID](../../../../GLOSSARY.md#web-monitor) of the browser that added
  it. No record holds a challenge, a credential ID or a key.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or no text, close the socket with code 4007. Nothing is added, and
  the connection's challenge goes with it.

## Example

```text
-> {"type":"passkey_add","id":5,"name":"Phone",
    "credential":"mF3k0VZb9nq1c2QH7yJ4Tg",
    "client_data":"eyJ0eXBlIjoid2ViYXV0aG4uY3JlYXRlIiwiY2hhbGxlbmdlIjoi…",
    "attestation":"o2NmbXRkbm9uZWdhdHRTdG10oGhhdXRoRGF0YViU…"}
<- {"type":"result","id":5,"error":null}
```

The two long values are cut here. A passkey whose device did not verify its
user:

```text
<- {"type":"result","id":5,"error":{"code":"invalid","text":null}}
```
