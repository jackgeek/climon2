# POST /passkey

A browser that holds no pairing returns its challenge with the
[passkey](../TERMS.md#passkey) that was used for it, and is
[paired](../../../../GLOSSARY.md#web-monitor) with no
[pairing code](../../../../GLOSSARY.md#web-monitor) and nobody's approval.
See the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md)
and the [technical terms](../TERMS.md).
[Signing in and pairing](sign-in.md#pairing-with-a-passkey) holds the whole
exchange, and [HTTP paths](http.md) the checks every request passes first.

**Status: implemented
([#1362](https://github.com/jackgeek/climon2/issues/1362)) in the
[web monitor](../../../../GLOSSARY.md#web-monitor), and in the page
([#1363](https://github.com/jackgeek/climon2/issues/1363)).**

## Request

`POST /passkey?build=<build>`, sent by the page with its own `Origin`, after
the browser used a passkey for the challenge of
[POST /passkey/challenge](post-passkey-challenge.md). The page asks the
browser for a passkey of this address's host name, with user verification
required, and sends what the browser returned unchanged. The body is one
[JSON](../TERMS.md#json) object with exactly these fields, each once and
each text. All but `name` are [base64url](../TERMS.md#base64url) without
padding.

| Field | Meaning |
|---|---|
| `key` | The new browser's [public key](sign-in.md), the one the challenge was asked for. |
| `name` | What the browser calls itself, such as `Safari, iPhone`. The web monitor removes control characters and keeps at most 64 [bytes](../TERMS.md#byte). Empty text pairs it as `Browser`. |
| `credential` | The [credential ID](../TERMS.md#passkey-structures) of the passkey that was used. |
| `client_data` | The [client data](../TERMS.md#passkey-structures), as the browser wrote it. |
| `authenticator_data` | The [authenticator data](../TERMS.md#passkey-structures), as the device wrote it. |
| `signature` | The device's signature, in the encoding a device gives it: the two numbers of an [ECDSA](../TERMS.md#ecdsa) signature as one ASN.1 DER sequence. |

## Answer

Status 200 with `Cache-Control: no-store` and one JSON object,
`{"result":…}`:

| `result` | When |
|---|---|
| `paired` | The passkey checked, and the browser with `key` is a paired browser at this address. It can open the socket and [sign in](sign-in.md). |
| `full` | The passkey checked, and 32 browsers are paired already. Nobody was paired. One must be revoked first. |
| `refused` | Anything else. The answer does not say what. |

## What is checked

A browser is paired only when all of this holds:

- The client data says `webauthn.get`, names the challenge, and names this
  request's address as its origin. It does not say that the passkey was used
  inside another site's page.
- The challenge it names is one this web monitor gave, for `key`, at this
  address, at most 2 minutes ago, since it started.
- A passkey with this credential ID is listed now, and was added at this
  address.
- The authenticator data is exactly 37 bytes: the hash of this address's
  host name, flags that say the user was present and **verified**, with
  neither a new credential nor an extension following, and a counter.
- The signature is that passkey's, over the authenticator data followed by
  the [SHA-256](../TERMS.md#sha-256-and-sha-512) of the client data.

## Rules

- **A new paired browser.** `paired` proves that the browser is saved in the
  serving machine's file of paired browsers, as one that a code paired is,
  with this moment as its pairing and its last use. It is recorded and
  printed on the serving machine with the passkey's name and
  [passkey ID](sign-in.md#the-passkey-id).
- **Every `refused` is the same answer**, in every byte of its headers and
  body: a challenge that is late, another's, another address's or an
  earlier run's; a passkey that is not listed, was removed, was added at
  another address or whose device did not verify its user; a signature that
  does not check; and a field that is no base64url text.
- **`full` is said only for a passkey that checked.** Nothing is removed to
  make room. A pairing that ended without use does not count against the 32.
- **Sending it twice changes nothing.** The web monitor remembers no
  challenge, so it cannot spend one. A browser that is paired at this
  address already is answered `paired` and left as it is, with its name and
  its dates, and nothing is recorded again.
- **The file of passkeys is read at each request.** A passkey that was
  removed pairs nobody from that moment on, whenever its challenge was
  given.
- **The counter is not read.** A passkey that a password manager syncs has
  none, so a copy of a passkey is not told from the passkey. Which make of
  device holds it is not checked either.
- **What revoking a browser does not do.** While a passkey stays listed,
  whoever holds it can pair a browser. So revoking a browser that a passkey
  paired keeps out nobody who holds that passkey. Remove the passkey too
  ([`passkey_revoke`](passkey-revoke.md), or `c2 web revoke`).
- The answer comes at once and the connection then closes.
- A body that is not this object, that gives a field twice, or whose `key`
  is not a point on the curve in that exact encoding, gets the 400 of
  [HTTP paths](http.md), and nothing of it is looked at.

## What the page does

The pairing page offers "Pair again with a passkey" in a browser that has
passkeys, while no pairing is under way.

- The page makes a new key, asks for its challenge, and asks the browser for
  a passkey of the host name of the address it was loaded from. It names no
  passkey: the device offers those it holds for that host name.
- A passkey is made for a host name, and the web monitor accepts it only at
  the address it was added at. So at another address of the same web monitor
  the device offers no passkey of this one, or one that is `refused`:
  `localhost` and each public address need a passkey of their own, added at
  that address.
- On `paired` the page keeps the new key in place of any that the browser
  kept, opens the socket and signs in. On `full` and on `refused` it says
  so, discards the key and takes a pairing code again. When the browser
  returns no passkey, nothing is sent to this path.
- An answer that is lost leaves the key for the next try: the passkey may
  have paired it, and is then answered `paired` again.

## Example

```text
POST /passkey?build=9f31c2d07a4be815
{"key":"BGsX0fLh…Ze_UfU","name":"Safari, iPhone","credential":"kQ3vJmX0c1hF2aB7Zt9Y8g",
 "client_data":"eyJ0eXBlIjoid2ViYXV0aG4uZ2V0Iiwi…","authenticator_data":"SZYN5YgO…HQAAAAA",
 "signature":"MEUCIQDv1Isqr…"}

200
{"result":"paired"}
```
