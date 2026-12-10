# Pairing confirmation

**Status: agreed in [#480](https://github.com/jackgeek/climon2/issues/480). The `climon2-link` crate implements it; no released program speaks it yet.**
The last two messages of a pairing connection. Each end proves it derived the
same key from the PIN, and hands over its static public key and a suggested
name. The relay's also says whether it paired. See the [overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## Keys

Both ends hold the 64-[byte](../TERMS.md#byte) key that
[CPace](../TERMS.md#cpace) produced from the two
[pairing shares](pairing-share.md). Each derives four 32-byte keys from it
with [HKDF](../TERMS.md#hkdf) using SHA-512, an empty salt and these ASCII
info strings:

| Key | Info string |
|---|---|
| Hub confirmation key | `climon2 link pairing hub confirm` |
| Relay confirmation key | `climon2 link pairing relay confirm` |
| Hub box key | `climon2 link pairing hub box` |
| Relay box key | `climon2 link pairing relay box` |

## Layout

The [hub monitor](../../../../GLOSSARY.md#monitor-links) sends its
confirmation first. The [relay](../../../../GLOSSARY.md#monitor-links)
answers with its own. Both have the same layout; only the relay's box holds
one byte more:

| Field | Size | Meaning |
|---|---|---|
| Length | `u16` | Size of the rest: 113 to 177 from the hub monitor, 114 to 178 from the relay. |
| Confirmation | 64 bytes | [HMAC](../TERMS.md#hmac) with SHA-512 under the sender's confirmation key, over the [opening transcript](README.md#cryptography), then the hub monitor's share, then the relay's share. Each share is the 32-byte Share field of its [pairing share](pairing-share.md), without the Length before it. |
| Box | 49 to 113 bytes from the hub monitor, 50 to 114 from the relay | The sender's key and name, encrypted, and the relay's answer. |

The box is ChaCha20-Poly1305 [AEAD](../TERMS.md#aead) under the sender's box
key, with a nonce of twelve zero bytes and the Confirmation field as
associated data. Each box key is used once. Its plaintext is:

| Field | Size | Meaning |
|---|---|---|
| Answer | `u8` | In the relay's box only: 0 when it paired, 1 when it remembers as many hub monitors as it can and paired with none. Any other value is a box that does not open. |
| Static public key | 32 bytes | The sender's X25519 public key for the [pinned-key handshake](handshake-initiation.md). |
| Name length | `u8` | 0 to 64. |
| Name | Name length bytes | A suggested display name, [UTF-8](../TERMS.md#unicode-and-utf-8), the hostname by default. |

The hub monitor sends a key pair it made for this pairing alone. The relay
sends its one identity key.

## Rules

- A Length outside 113 to 177 ends the connection as soon as it arrives,
  before the bytes behind it. At the relay the attempt counts.
- The relay checks the hub monitor's Confirmation and opens its box before it
  sends anything. If either fails, it closes the connection with no reply and
  the attempt counts. A dialler that does not know the PIN therefore never
  receives a message it can test a guess against.
- On success the relay pins the hub monitor's key, uses up the invitation and
  sends its own confirmation with the answer 0.
- A relay that already remembers as many hub monitors as it can (64, the
  [limit](README.md#limits)) pins nothing. It sends its confirmation with the
  answer 1. The invitation stays live and the attempt does not count,
  because the hub monitor held the PIN. Its user can forget a hub monitor and
  the same PIN pairs. Only a hub monitor that proved the PIN learns that the
  relay is full, and the answer is under the box key, so nobody on the path
  can forge it.
- The hub monitor checks the relay's Confirmation and opens its box. If
  either fails, pairing has failed and it keeps nothing. If the answer is 1,
  the relay refused the pairing because it is full: the hub monitor keeps
  nothing and dials no link, and tells its user to forget a hub monitor on
  the relay.
- The connection closes after the relay's confirmation. No session traffic
  ever runs on a pairing connection. Bytes that arrive behind the last
  message an end reads are ignored, because that end then closes.
- The hub monitor then dials a link connection at once. It reports "paired"
  only when that link's [Hello](hello.md) exchange succeeds. If it never gets
  that far, the relay keeps an entry that its user can forget.
- A name is a label and never an identity. Each end treats the other's name
  as hostile text.

Owned by [#193](https://github.com/jackgeek/climon2/issues/193).
