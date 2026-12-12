# Handshake reply

**Status: agreed in [#480](https://github.com/jackgeek/climon2/issues/480). The `climon2-link` crate implements it, amended by the
[hybrid link handshake ADR, ADR 0015](../../../adr/0015-hybrid-link-handshake.md); no released program speaks it yet.**
The [relay](../../../../GLOSSARY.md#monitor-links) completes the pinned-key
handshake. It is the second and last message of the
[Noise](../TERMS.md#noise) pattern `IK` with hybrid forward secrecy begun by
the [handshake initiation](handshake-initiation.md). The shared rules compute
it step by step under
[Pinned-key handshake](README.md#pinned-key-handshake). See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## Layout

| Field | Size | Meaning |
|---|---|---|
| Length | `u16` | Always 1152. |
| Ephemeral key | 32 [bytes](../TERMS.md#byte) | A fresh X25519 public key, in the clear. |
| Ciphertext | 1104 bytes | The [ML-KEM](../TERMS.md#ml-kem)-768 ciphertext of 1088 bytes and its 16-byte tag, encrypted. |
| Payload | 16 bytes | An empty payload's authentication tag. |

The message is 1154 bytes on the wire, Length included. The fields after
Length are the outputs of steps 1, 3 and 5 of the
[reply](README.md#pinned-key-handshake), in that order.

## Rules

- A Length other than 1152, or a message that does not decrypt, is a failed
  dial. The [hub monitor](../../../../GLOSSARY.md#monitor-links) redials with
  its ordinary backoff. An altered ML-KEM ciphertext needs no check of its
  own: it gives the hub monitor a different secret, and the payload's tag
  then fails.
- A reply that decrypts proves the relay holds the identity key the hub
  monitor pinned.
- Both ends now derive the two unit keys, one for each direction. Everything
  that follows is [units](README.md#units).
- The hub monitor sends [Hello](hello.md) at once. The relay sends nothing
  further until it has received it.

## Example

The `reply` of the module-level frozen vector, `[module]` in
[`handshake_vectors.txt`](../../../../crates/climon2-link/tests/vectors/handshake_vectors.txt),
is a whole handshake reply without its Length field, answering that vector's
`initiation`. The vector states the relay's ephemeral private key and its 32
bytes of encapsulation randomness, and the handshake hash and four units
that follow.

Owned by [#480](https://github.com/jackgeek/climon2/issues/480) and the
[hybrid link handshake ADR, ADR 0015](../../../adr/0015-hybrid-link-handshake.md).
