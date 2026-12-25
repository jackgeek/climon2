# Signing in and pairing

**Status: agreed in
[#1143](https://github.com/jackgeek/climon2/issues/1143). Implemented so far
([#1332](https://github.com/jackgeek/climon2/issues/1332)): pairing with a
code that `c2 web pair` starts at `localhost`, up to `paired`, with the check
number and the browser ID. With
[#1333](https://github.com/jackgeek/climon2/issues/1333): signing in on the
socket, with [challenge](challenge.md) and [sign_in](sign-in-message.md).
With [#1336](https://github.com/jackgeek/climon2/issues/1336): the page's
side of both, for a code that is typed or pasted. The page does not read a
code from its address yet. With
[#1361](https://github.com/jackgeek/climon2/issues/1361): the web monitor's
side of [adding a passkey](#adding-a-passkey), and removing one
([`passkey_revoke`](passkey-revoke.md)). With
[#1362](https://github.com/jackgeek/climon2/issues/1362): the web monitor's
side of [pairing with a passkey](#pairing-with-a-passkey), and the limit of
32 paired browsers. With
[#1363](https://github.com/jackgeek/climon2/issues/1363): the page's side of
both.**
How a browser proves its credential on every connection, and the two ways it
gets one. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).
The credential itself is decided in
[ADR 0018](../../../adr/0018-web-credential-is-a-non-exportable-signing-key.md).

## Encodings

- The credential is an [ECDSA](../TERMS.md#ecdsa) key on the curve P-256. A
  **public key** is its 65-[byte](../TERMS.md#byte) uncompressed point.
- A **signature** is 64 bytes, `r` then `s`, over
  [SHA-256](../TERMS.md#sha-256-and-sha-512). This is what a browser produces.
  A passkey's device writes the same two numbers as one ASN.1 DER sequence,
  and [`POST /passkey`](post-passkey.md) carries that as the device wrote it.
- Bytes inside [JSON](../TERMS.md#json) are
  [base64url](../TERMS.md#base64url) text.
- `‖` joins byte strings. A label is [ASCII](../TERMS.md#ascii) text followed
  by one zero byte, so no two uses of a key or hash can be confused.

## Signing in

The web monitor sends `challenge` with a `nonce` of 32 random bytes, new for
each connection. The page signs:

```text
"climon2 web sign-in" 00 ‖ nonce ‖ public key ‖ address
```

`address` is the address the page was loaded from, as the browser states it:
`https://buildbox.example.net` or `http://localhost:7280`. The web monitor
computes the same bytes with the address the request came to. A signature
made for one address or one connection is therefore worth nothing at another.

The page sends `sign_in` with `key` and `signature`. The web monitor closes
with code 4003, "not paired", when it does not know the key, the pairing was
made at another address, or the signature does not check. It does not say
which: the close is the same for each, and for a first message that is no
`sign_in` at all.

The connection has 10 seconds to sign in, from the moment the web monitor
accepted it. A connection that has not signed in by then is ended without a
close code.

A signature proves that the browser holds the key. It does not prove to the
browser that it reached the web monitor.

## Pairing with a code

A [pairing code](../../../../GLOSSARY.md#web-monitor) is 8 characters from
`23456789ABCDEFGHJKMNPQRSTUVWXYZ`, shown as two groups of four. Case, spaces
and hyphens are ignored. It is started by `pairing_start` in a paired web view
or by `c2 web pair`. A QR code holds `<address>/#pair=<code>`. A page that
is opened with such an address:

- puts the address without the `#` and what follows it in place of its own,
  in the same entry of the tab's history, before it reads its storage, opens
  a socket or sends a request. The code is then in the address bar no
  longer and in no history entry, and no reload or step back brings it
  back;
- then enters the code once, as if it had been typed, when the browser is
  not paired. A paired browser signs in and the code is dropped;
- enters nothing when what follows `#pair=` is not exactly the 8 characters
  of a code, and takes it out of the address all the same;
- does not use a code that it could not take out of its address.

A browser gives a page a secure context at an `https://` address and at
`localhost`, and nowhere else. A page without one does not run, so it does
none of this: it leaves its address as it was opened and enters nothing.

No request carries the code in its address: a browser sends nothing after a
`#`, and the code goes only in the body of [`POST /pair`](post-pair.md).

1. The new browser makes its key and sends [`POST /pair`](post-pair.md) with
   `code`, `key` and `name`, a suggestion such as `Safari, iPhone`.
2. The answer is `{"result":"waiting","started_by":…}`, with the name of the
   paired browser that started the pairing, or null for the serving machine.
   Any failure is `{"result":"refused"}`: a wrong, used or expired code, or
   none outstanding.
3. Both sides show the [check number](../../../../GLOSSARY.md#web-monitor).
   The place that started the pairing also shows the address the new browser
   used.
4. The new browser sends [`POST /pair/status`](post-pair-status.md) with
   `key` every 2 seconds. The answer is `waiting`, `paired`, `unanswered`
   or `ended`.
5. On `paired` it opens the socket and signs in.

Sending `POST /pair` again with the same code and key while it waits gives the
same answer, so a lost answer costs nothing. Five wrong codes cancel the
pairing.

A browser waits five minutes for its approval at most, counted from the
`POST /pair` that was first answered `waiting`. Then the pairing ends with
nobody paired, the answer to its `POST /pair/status` is `unanswered`, and
the place that started the pairing says that the time ran out too. A new
pairing needs a new code.

### The check number

```text
SHA-256("climon2 web check number" 00 ‖ public key)
```

The first 8 bytes, read as a [big-endian](../TERMS.md#big-endian) number,
modulo 1,000,000. It is shown as six digits in two groups, such as `041 977`.
Each side computes it for itself. It is never sent to the new browser.

Comparing it shows that the browser being approved is the one in front of the
user, provided that browser is showing climon2's own page. The
[threat model](../../threat-model.md#how-a-browser-is-paired) states this
limit and what the user should do.

### The browser ID

```text
SHA-256("climon2 web browser ID" 00 ‖ public key)
```

The first 4 bytes, written as eight hexadecimal digits in lower case, such as
`5f2c91ab`. It is the
[browser ID](../../../../GLOSSARY.md#web-monitor) of the paired browser that
holds the key, and anyone who has the public key can work it out. It names a
browser in lists and records. It is not a secret and proves nothing: two keys
can share one, and a browser is recognised by its whole key only.

## Adding a passkey

A [passkey](../TERMS.md#passkey) lets a browser that lost its key pair again
without a code. It is added from a paired web view, over the socket.

1. [`passkey_begin`](passkey-begin.md) has no fields. Its `result` holds
   `challenge` (32 random bytes, good for one `passkey_add` on this
   connection within 2 minutes), `user` (16 bytes, one value for each
   climon2 home) and `exclude`, the credential IDs already added.
2. The page asks the browser for a discoverable ES256 credential with user
   verification required and no attestation. The relying party is the
   address's host name.
3. [`passkey_add`](passkey-add.md) sends `name`, `credential`, `client_data`
   and `attestation`, as the browser returned them. The web monitor checks
   them and stores only the public part.

The web monitor keeps a passkey only when its device says that it verified
its user, and only for the challenge, the address and the relying party of
the connection that adds it. [`passkey_add`](passkey-add.md) lists every
check. At most 32 passkeys are kept: a 33rd is refused when it is begun.

### The passkey ID

```text
SHA-256("climon2 web passkey ID" 00 ‖ public key)
```

The first 4 bytes, written as eight hexadecimal digits in lower case. The
public key is the passkey's, as a 65-byte uncompressed point. It names a
passkey in lists and records as the [browser ID](#the-browser-id) names a
browser, and like it is no secret and proves nothing.
[`passkey_revoke`](passkey-revoke.md) and `c2 web revoke` remove a passkey by
it.

## Pairing with a passkey

1. The new browser makes its key and sends
   [`POST /passkey/challenge`](post-passkey-challenge.md) with `key`. The
   answer holds `challenge`.
2. The user approves the passkey.
3. The browser sends [`POST /passkey`](post-passkey.md) with `key`, `name`,
   `credential`, `client_data`, `authenticator_data` and `signature`.
4. The answer is `paired`, `refused`, or `full` when 32 browsers are already
   paired. `full` is said only for a passkey that checked.
5. On `paired` it opens the socket and signs in.

The pairing is a new [paired browser](../../../../GLOSSARY.md#web-monitor),
saved and recorded as one that a code paired. No code is entered, no check
number is shown and nobody approves it: the passkey stands for its user.

The web monitor keeps nothing between the two requests, because a transport
may carry them on different connections and a person may take longer than a
connection may last. The challenge is 40 bytes:

```text
expiry ‖ HMAC-SHA-256(secret, "climon2 web passkey" 00 ‖ expiry ‖ public key ‖ address)
```

- `expiry` is a `u64` in milliseconds on the web monitor's own
  [monotonic clock](../TERMS.md#monotonic-clock), 2 minutes ahead, as 8
  [big-endian](../TERMS.md#big-endian) bytes. A challenge is good up to and
  at that millisecond.
- `secret` is 32 random bytes that a web monitor draws once, when it is
  first asked for a challenge, and keeps only in memory, so a restart ends
  every challenge.
- `public key` is the new browser's. An approval can therefore admit that key
  and no other, and sending it twice changes nothing: the browser is paired
  already, and is left as it is.
- `address` is the address the request for the challenge came to, as a
  browser names it.

The web monitor also requires that the passkey is still listed, that the user
was verified, and that the address and relying party are the ones the request
came to. The passkey must have been added at that address.
[`POST /passkey`](post-passkey.md) lists every check.

### A passkey and its address

A device makes a passkey for one
[relying party](../TERMS.md#passkey-structures), which is the host name of
the address the page was loaded from, and a browser offers it to a page at
that host name alone. The web monitor is stricter: it accepts a passkey only
at the address it was added at, port included.

| A passkey added at | pairs a browser at | and not at |
|---|---|---|
| `http://localhost:7280` | `http://localhost:7280` | any public address, or `localhost` on another port |
| a public address | that public address | `localhost`, or any other public address |

So each address needs a passkey of its own. At another address the device
offers none of this web monitor's, or offers one that is answered `refused`
as every other refusal is. When a public address changes, the passkeys
added at the old one pair nobody, and stay listed until they are removed.

## The limit of paired browsers

At most 32 browsers are paired. One more pairing is refused when it is
started: [`pairing_start`](pairing-start.md) with `full`, `c2 web pair` with
its own message, and a passkey that checked with `full`. The limit is judged
again when a browser is saved, so pairings that were started with room
cannot together make one more: the browser that is approved once 32 are
paired is not paired, and its place is told `full`. Nothing is removed to
make room. A pairing that ended without use does not count.
