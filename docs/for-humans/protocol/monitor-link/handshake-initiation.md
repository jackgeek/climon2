# Handshake initiation

**Status: agreed in [#480](https://github.com/jackgeek/climon2/issues/480). The `climon2-link` crate implements it, amended by the
[hybrid link handshake ADR, ADR 0015](../../../adr/0015-hybrid-link-handshake.md); no released program speaks it yet.**
The [hub monitor](../../../../GLOSSARY.md#monitor-links) begins the
pinned-key handshake on a link connection. It is the first message of the
[Noise](../TERMS.md#noise) pattern `IK` with hybrid forward secrecy, which
the shared rules compute step by step under
[Pinned-key handshake](README.md#pinned-key-handshake). See the
[overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

## Layout

| Field | Size | Meaning |
|---|---|---|
| Length | `u16` | Always 1296. |
| Ephemeral key | 32 [bytes](../TERMS.md#byte) | A fresh X25519 public key, in the clear. |
| Encapsulation key | 1200 bytes | A fresh [ML-KEM](../TERMS.md#ml-kem)-768 encapsulation key of 1184 bytes and its 16-byte tag, encrypted to the [relay](../../../../GLOSSARY.md#monitor-links)'s pinned key. |
| Static key | 48 bytes | The hub monitor's static public key for this relay and its tag, encrypted the same way. |
| Payload | 16 bytes | An empty payload's authentication tag. |

The message is 1298 bytes on the wire, Length included. The fields after
Length are the outputs of steps 1, 3, 4 and 6 of the
[initiation](README.md#pinned-key-handshake), in that order.

## Noise parameters

| Parameter | Value |
|---|---|
| Protocol name | `Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256` |
| Initiator | The hub monitor, with its static key for this relay. |
| Responder | The relay, with its identity key. |
| Prologue | The [opening transcript](README.md#cryptography). |
| Payloads | Empty in both handshake messages. |

## Rules

- The message carries nothing in the clear that identifies the hub monitor.
  The relay decrypts the static key and looks it up among its remembered hub
  monitors.
- A Length other than 1296, a message that does not decrypt, or an
  encapsulation key that fails the check
  [FIPS 203](https://csrc.nist.gov/pubs/fips/203/final) requires, ends the
  connection with no reply. The three are one rule: the relay does not show
  which step failed. This is what a hub monitor meets when the relay's
  identity key has changed.
- The relay sends a [handshake reply](handshake-reply.md) to any message that
  decrypts and passes the key check, whether or not it remembers the key. The
  decision to accept or
  refuse comes later, inside the encrypted link, in answer to
  [Hello](hello.md).
- This message can be replayed by anyone who recorded it. The relay therefore
  treats nothing as linked, and replaces no existing link, until it has
  received the hub monitor's Hello. A replayer cannot produce that.
- A replay costs the relay one encapsulation. The replayer still cannot read
  the reply's secret or produce Hello.

## Example

The `initiation` of the module-level frozen vector, `[module]` in
[`handshake_vectors.txt`](../../../../crates/climon2-link/tests/vectors/handshake_vectors.txt),
is a whole handshake initiation without its Length field. The vector states
every input: the opening transcript's stand-in (`prologue`), both static
private keys, the hub monitor's ephemeral private key and its 64-byte ML-KEM
key seed.

Owned by [#480](https://github.com/jackgeek/climon2/issues/480), the
[hybrid link handshake ADR, ADR 0015](../../../adr/0015-hybrid-link-handshake.md) and the
threat model in [#192](https://github.com/jackgeek/climon2/issues/192).
