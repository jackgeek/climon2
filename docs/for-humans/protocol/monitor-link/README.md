# Monitor link, link revision 1

What a [hub monitor](../../../../GLOSSARY.md#monitor-links) and a
[relay](../../../../GLOSSARY.md#monitor-links) send each other over a
[monitor link](../../../../GLOSSARY.md#monitor-links): the opening exchange,
pairing, the pinned-key handshake and the records of
[link revision](../../../../GLOSSARY.md#monitor-links) 1.

**Status: developer-agreed specification in
[#480](https://github.com/jackgeek/climon2/issues/480). The opening exchange,
pairing, the pinned-key handshake, Hello, Close, the framing of units,
keepalives, the records of advertisement and session streams, credit, the
record and queue limits and stream violations are implemented in the
`climon2-link` crate. The relay and `c2 monitor pair` run pairing and the
first link over it. A running hub monitor links to each relay it remembers,
and the relay advertises its sessions over that link (#502). The hub
monitor opens a session stream for each remote session it starts a client
for, and the relay runs that session's client for it (#503). The relay
links one remembered hub home at a time, by up to 8 of its monitors (#708).
Its user can cut the link and hold, and every deliberate close the relay
and the hub monitor make carries its reason (#506). Either side can forget the other: the relay closes a
forgotten hub monitor's live link with "not paired", and the hub monitor
closes a forgotten relay's with "forgotten by the hub monitor" (#507). The
relay runs within `relay.limits`, holding at most 8 connections that have
not authenticated (#514). The pinned-key handshake is amended by the
[hybrid link handshake ADR, ADR 0016](../../../adr/0016-hybrid-link-handshake.md).** No climon2 release
contains a relay or speaks any part of this protocol. The
[acceptance criteria](../../behaviour/monitor-link/acceptance.md) say what
automated evidence shows the protocol is met.

**Builds on:** [monitor-client](../monitor-client/README.md). A
[session stream](../../../../GLOSSARY.md#monitor-links) carries that
interface's requests and events, so the pages here link straight to the call
or record each one carries.

**Audience:** Integrators and Contributors.

## Shared terms

Use the [overview](../README.md), the
[domain glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md) alongside every page. The words below are used
on every page of this folder.

- The **dialler** is the end that opens the [TCP](../TERMS.md#tcpip)
  connection. It is always the hub monitor. The relay listens and never dials.
- The **opening exchange** is the first message each way on every connection.
  It picks the link revision before anything is authenticated.
- A **pairing connection** exchanges and pins two public keys using a
  [link invitation](../../../../GLOSSARY.md#monitor-links). A **link
  connection** uses those pinned keys and carries everything else.
- A **static key** is a long-term key pair that identifies one end. The relay
  has one. The hub monitor has one for each relay it has paired with.
- A **unit** is one authenticated, encrypted message on a link connection.
- A **stream** is a numbered lane inside a link connection. Stream 0 carries
  control and advertisement. Every other stream is a session stream.
- A **record** is one message with a tag and a body. A record travels as one
  or more units of its stream.
- Text shown in backticks as a wire value, such as a marker or an info
  string, is [ASCII](../TERMS.md#ascii).
- [SHA-256 and SHA-512](../TERMS.md#sha-256-and-sha-512) are the hash
  functions used throughout.
- **Credit** is the number of [bytes](../TERMS.md#byte) of events the hub
  monitor is ready to receive on one session stream.

## Contents

Every connection starts with the opening exchange, frozen across all link
revisions:

| Message | Direction | Purpose |
|---|---|---|
| [Opening request](opening-request.md) | Hub monitor -> relay | State the purpose and the supported link revisions. |
| [Opening reply](opening-reply.md) | Relay -> hub monitor | Choose a revision, or refuse. |

A pairing connection then carries four messages and closes:

| Message | Direction | Purpose |
|---|---|---|
| [Pairing share](pairing-share.md) | Hub monitor -> relay, then relay -> hub monitor | Each end's public share of the PIN key exchange. |
| [Pairing confirmation](pairing-confirmation.md) | Hub monitor -> relay, then relay -> hub monitor | Prove knowledge of the PIN and hand over a static public key and a name. |

A link connection carries the handshake, then units:

| Message | Direction | Purpose |
|---|---|---|
| [Handshake initiation](handshake-initiation.md) | Hub monitor -> relay | Begin the pinned-key handshake. |
| [Handshake reply](handshake-reply.md) | Relay -> hub monitor | Complete the pinned-key handshake. |
| [Keepalive](keepalive.md) | Both | Show the sender is alive when it has nothing else to send. |

Records on stream 0:

| Record | Tag | Direction | Purpose |
|---|---|---|---|
| [Hello](hello.md) | `0x01` | Both | State release, name, capabilities, the largest record accepted and the monitor instance ID. |
| [Close](close.md) | `0x02` | Both | End or refuse the link with a reason. |
| [Session](session.md) | `0x10` | Relay -> hub monitor | Advertise one session, new or changed. |
| [Session withdrawn](session-withdrawn.md) | `0x11` | Relay -> hub monitor | Withdraw a session proven stale. |
| [Snapshot complete](snapshot-complete.md) | `0x12` | Relay -> hub monitor | Mark the end of the first advertisement pass. |

Records on a session stream:

| Record | Tag | Direction | Purpose |
|---|---|---|---|
| [Open stream](stream-open.md) | `0x20` | Hub monitor -> relay | Ask the relay to start a client for one session. |
| [Stream opened](stream-opened.md) | `0x21` | Relay -> hub monitor | Report the client started, with its capabilities and whether the session had a controller. |
| [Stream refused](stream-refused.md) | `0x22` | Relay -> hub monitor | Report the client could not start. |
| [Close stream](stream-close.md) | `0x23` | Hub monitor -> relay | Ask the relay to stop the client. |
| [Stream ended](stream-ended.md) | `0x24` | Relay -> hub monitor | Report the client's end. Always the stream's last record. |
| [Credit](credit.md) | `0x25` | Hub monitor -> relay | Grant more event bytes. |
| [Request refused](request-refused.md) | `0x26` | Relay -> hub monitor | Report a request the client library did not accept. |
| [Request](request.md) | `0x41` to `0x4f` | Hub monitor -> relay | One client interface request. |
| [Event](event.md) | `0x81` to `0x91` | Relay -> hub monitor | One client interface event. |

## Connection lifecycle

1. The hub monitor connects. A connect that has not completed in 10 seconds
   is a failed dial.
2. The two ends run the opening exchange.
3. On a pairing connection they exchange two shares and two confirmations.
   The connection then closes. The hub monitor at once dials a link
   connection, and reports "paired" only when that link is established.
4. On a link connection they exchange the two handshake messages. Everything
   after that is units.
5. The hub monitor sends [Hello](hello.md). The relay answers with its own
   Hello, or refuses with [Close](close.md) alone. A relay links up to 8
   monitors of one [hub home](../../../../GLOSSARY.md#monitor-links) at
   once. Each connection is one
   [linked monitor](../../../../GLOSSARY.md#monitor-links), told from the
   others by the
   [monitor instance ID](../../../../GLOSSARY.md#monitor-links) its Hello
   states. Close gives the
   [order](close.md#rules) in which the relay decides.
6. The relay advertises its sessions. The hub monitor opens session streams.
7. Either end sends Close to end the link deliberately. A connection that
   ends without Close is a lost link; Close says
   [what an end still reads](close.md#rules) when its connection fails.
   Each connection ends by itself: the
   relay is linked while at least one connection of the hub home is up.

The relay allows 30 seconds from accepting a connection to the end of a
pairing run, or to receiving the hub monitor's Hello. A connection that
passes the deadline is closed with no reply.

The relay allows at most 8 connections that have not yet completed pairing or
the handshake. It closes any further connection immediately.

## Cryptography

Link revision 1 fixes these choices. Changing any of them needs a new link
revision.

| Job | Choice |
|---|---|
| PIN key exchange | [CPace](../TERMS.md#cpace) on ristretto255 with SHA-512, as [`draft-irtf-cfrg-cpace-21`](https://datatracker.ietf.org/doc/html/draft-irtf-cfrg-cpace-21) specifies it |
| Pairing key derivation and confirmation | [HKDF](../TERMS.md#hkdf) and [HMAC](../TERMS.md#hmac) with SHA-512 |
| Pinned-key handshake | [Noise](../TERMS.md#noise) pattern `IK` with hybrid forward secrecy: X25519 and [ML-KEM](../TERMS.md#ml-kem)-768 on every connection, named `Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256` |
| Units | ChaCha20-Poly1305 [AEAD](../TERMS.md#aead) under the two keys the handshake ends with |

The **transcript of the opening exchange** is the 26 bytes of the opening
request followed by the 20 bytes of the opening reply, exactly as sent. Both
key exchanges take it as input, so an attacker who edits either message makes
the key exchange fail and cannot force an older revision.

Neither end sends a public key, a name or a release version before the peer
is authenticated.

The keys of a link connection depend on both an X25519 exchange and an
ML-KEM-768 exchange. Someone who records the connection and later breaks
X25519 still cannot read its content. The parameter set is fixed: there is no
negotiation and no classical-only handshake.

The `climon2-link` crate carries the handshake and the unit encryption
itself, over crates pinned to exact versions. Neither has had a formal audit.
This is an accepted risk, recorded with the known-answer tests that guard it
in the [crate's README](../../../../crates/climon2-link/README.md#cryptography).

### Pinned-key handshake

The [handshake initiation](handshake-initiation.md) and the
[handshake reply](handshake-reply.md) are the two messages of one fixed
handshake. This section is the whole computation behind them. The message
pages give each message's layout and what an end does when one is wrong.

**Operations.** These are
[Noise revision 34](https://noiseprotocol.org/noise.html)'s, with SHA-256 and
ChaCha20-Poly1305. The two ML-KEM steps come from the
[Noise hybrid forward secrecy draft](https://github.com/noiseprotocol/noise_hfs_spec)
of 2018; this section, not that draft, is the contract.

- `h` is the handshake hash and `ck` the chaining key, 32 bytes each. `k` is
  the current key and `n` its counter.
- `‖` joins two byte strings, the left one first.
- `MixHash(x)`: `h = SHA-256(h ‖ x)`.
- `MixKey(x)`: `(ck, k) = HKDF(ck, x)` with
  [HMAC](../TERMS.md#hmac)-SHA-256 and two 32-byte outputs; `n = 0`. Here
  `HKDF(ck, x)` is [HKDF](../TERMS.md#hkdf) with `ck` as the salt, `x` as the
  input key and an empty info string.
- `Encrypt(p)`: ChaCha20-Poly1305 of `p` under `k`, with `h` as associated
  data. The nonce is four zero bytes, then `n` as 64 bits, little-endian.
  Then `MixHash` of the result, and `n` rises by one.
- `X25519(a, B)` is the X25519 function of [RFC 7748](https://www.rfc-editor.org/rfc/rfc7748)
  on the private key `a` and the public key `B`. Each step names the sender's
  key first. The receiver computes the same 32 bytes from its own private key
  and the sender's public key.

The tables below give the sender's steps. The receiver takes the same steps
in the same order, and decrypts where the sender encrypts: it decrypts under
`k` with `h` as associated data, then does `MixHash` of the bytes as they
were sent.

**Start.** The name is 44 ASCII bytes, so `h = SHA-256(name)` and `ck = h`.
Then `MixHash(opening transcript)`, then
`MixHash(the relay's static public key)`.

**Initiation**, by the hub monitor:

| Step | Token | Action |
|---|---|---|
| 1 | `e` | Send the ephemeral public key in the clear. `MixHash` it. |
| 2 | `es` | `MixKey(X25519(ephemeral, relay static))`. |
| 3 | `e1` | Make an ML-KEM-768 key pair. Send `Encrypt(encapsulation key)`. |
| 4 | `s` | Send `Encrypt(static public key)`. |
| 5 | `ss` | `MixKey(X25519(static, relay static))`. |
| 6 | | Send `Encrypt(empty)`. |

**Reply**, by the relay:

| Step | Token | Action |
|---|---|---|
| 1 | `e` | Send the ephemeral public key in the clear. `MixHash` it. |
| 2 | `ee` | `MixKey(X25519(ephemeral, hub monitor ephemeral))`. |
| 3 | `ekem1` | Encapsulate to the hub monitor's encapsulation key. Send `Encrypt(ciphertext)`, then `MixKey(shared secret)`. |
| 4 | `se` | `MixKey(X25519(ephemeral, hub monitor static))`. |
| 5 | | Send `Encrypt(empty)`. |

**End.** `HKDF(ck, empty)` gives two 32-byte keys. The first encrypts the hub
monitor's units, the second the relay's.

**Rules.**

- The ML-KEM shared secret enters `ck` only, never `h`.
- Neither end checks for an all-zero X25519 output; Noise revision 34 §12.1
  advises against the check.
- Noise's limit of 65,535 bytes for one message is never reached: the
  handshake messages have fixed sizes and a unit's ciphertext is at most
  16,384 bytes.

### Key fingerprints

Each end shows its user the other end's static public key as a
[key fingerprint](../../../../GLOSSARY.md#monitor-links), so that the two
users can compare their screens. It never crosses the link. A fingerprint is
the first 16 [bytes](../TERMS.md#byte) of the SHA-256 of the key's 32 bytes,
written as eight groups of four lowercase hexadecimal digits joined by
colons. The key whose 32 bytes are `00` to `1f` has the fingerprint
`630d:cd29:66c4:3366:9112:5448:bbb2:5b4f`. Every release computes it the same
way, so two releases show the same fingerprint for one key.

## What links do not defend

The threat model ([#192](https://github.com/jackgeek/climon2/issues/192))
defends an active attacker on the network path, and says what it leaves out.
An implementation and its users must not read more into the protocol than this:

- **Traffic analysis is not defended.** The link's existence, timing, volume
  and keystroke timing are visible to the path. The units' sizes and timing
  are not padded or hidden.
- **An administrator is outside the threat model.** Administrator or root on
  either machine is trusted with everything the link carries and the keys that
  authenticate it.
- **A quantum computer is defended against in one way only.** Someone who
  records a link connection and later gets a quantum computer cannot read its
  content. Nothing else is defended against that attacker. Once the computer
  exists, they can impersonate a paired end, because authentication rests on
  X25519 alone. From a recording they can learn which hub monitor linked to
  which relay, and from a recorded pairing run the two static keys and the
  names exchanged.
- **The cryptographic code is unaudited, an accepted risk.** The handshake
  and the unit encryption are climon2's own code over pinned crates. Neither
  that code nor the ML-KEM crate has had a formal audit, and the hybrid
  construction has no published security analysis. See
  [Cryptography](#cryptography).
- **`links/` holds secrets.** Each end keeps its private key and its remembered
  pairings in the `links/` folder of its climon2 home, in owner-only files with
  no keychain or passphrase. A key read from it impersonates that end until the
  peer forgets it.
- **Copying a home clones its keys.** A copy of a home, or of `links/`, holds
  the same identity. The protocol authenticates a peer by its key alone, so it
  cannot tell the copies apart.

The [user guide](../../guide/links.md#security) says the same to users.

## Integers and byte strings

Every integer is unsigned and [big-endian](../TERMS.md#big-endian). `u8`,
`u16`, `u32` and `u64` name integers of 1, 2, 4 and 8 bytes.

Inside records:

- `bytes` is a `u32` length followed by that many bytes.
- `text` is `bytes` holding valid [UTF-8](../TERMS.md#unicode-and-utf-8).
- `tokens` is a `u32` count followed by that many `text` values.
- `error` is a `u32` origin, a `text` code and a `text` message, the three
  meaningful fields of the client interface's `cm1_error`. An absent error is
  origin 0 with both texts empty.

There is no padding, no alignment and no optional trailing field. A record
whose body is shorter or longer than its layout is a protocol violation.

## Units

After the handshake, each direction is a sequence of units. A unit on the
wire is:

| Field | Size | Meaning |
|---|---|---|
| Length | `u16` | Size of the ciphertext that follows, 21 to 16,384. |
| Ciphertext | Length bytes | The plaintext below under ChaCha20-Poly1305, with its 16-byte tag. |

The plaintext of a unit is:

| Field | Size | Meaning |
|---|---|---|
| Stream | `u32` | 0 for control and advertisement, otherwise a session stream. |
| Flags | `u8` | Bit 0 set means more of this record follows. Every other bit is zero. |
| Fragment | 0 to 16,363 bytes | Part of one record. |

Rules:

- A record is the fragments of its stream's units, in order, up to and
  including the first unit with bit 0 clear.
- Fragments of one record are never mixed with another record of the same
  stream. Units of other streams may be sent between them. This lets control
  and advertisement overtake a large event.
- A fragment is empty only in a [keepalive](keepalive.md).
- Each direction has its own key from the
  [pinned-key handshake](#pinned-key-handshake) and its own counter, which
  starts at 0 and rises by one with each unit. The nonce is four zero bytes,
  then the counter as 64 bits, little-endian. The associated data is empty. A
  unit that does not decrypt ends the connection as a lost link. There is no
  rekeying. An end never sends a unit with the counter at 2^64 − 1; it ends
  the connection instead.
- Receiving any unit that decrypts resets the receiver's 15-second silence
  timer. Bytes that have not yet formed a whole unit do not.

A reassembled record is:

| Field | Size | Meaning |
|---|---|---|
| Tag | `u8` | The record type, from the tables above. |
| Body | The rest | The layout on the record's page. |

## Streams

The hub monitor numbers session streams. The first is 1, each later one is
the previous number plus one, and a number is never used twice on one link
connection. A reconnect starts again from 1.

A session stream begins with [Open stream](stream-open.md) and ends with
[Stream ended](stream-ended.md) or [Stream refused](stream-refused.md). A
record on a stream that has not begun, or has ended, is ignored when it is
from the hub monitor and could have crossed the ending on the wire. Anything
else on such a stream is a protocol violation.

When the link ends, every stream ends with it. No Stream ended is sent.

## Flow control

[Events](event.md) are the only records that use
[credit](credit.md). An Event uses as many bytes of credit as its record is
long, tag included. The relay sends an Event only when the stream holds
enough credit for all of it, and never buffers more for a stream than the
credit it holds.

The relay also sends an Event only when the link has room for it: when
nothing it sent before still waits to leave its machine, and then at most
16 KiB of events at a time, the streams taking turns. Its socket holds at
most 16 KiB unsent. Every other Event waits on the relay, with its stream.
So credit bounds what a stream may have on its way, and room bounds what
the link carries ahead of the next record; the
[operational limits](../../behaviour/monitor/operational-limits.md) give
the details.

Every other record is small and is always sendable, so it goes ahead of the
Events that wait for room. Stream 0 never waits for a session stream.

## Limits

| Limit | Value | When broken |
|---|---|---|
| Ciphertext of one unit | 16,384 bytes | Protocol violation. |
| Hello record | 4,096 bytes | Protocol violation. |
| Hello ceiling, the least an end may state | 16,384 bytes | Protocol violation. |
| Any other record | The receiver's Hello ceiling | Protocol violation. |
| First credit of a stream, the least | 16,384 bytes | Protocol violation. |
| Advertised sessions per link connection | 128 | Protocol violation. |
| Queued stream-0 records | 1,048,576 bytes and 1,024 records | Protocol violation. |
| Credit held by one stream | 4,294,967,295 bytes | That stream ends. |
| Name | 64 bytes | Protocol violation. |
| Release version | 64 bytes | Protocol violation. |
| Capability tokens | 64 tokens of at most 64 bytes | Protocol violation. |
| [Annotations](../../../../GLOSSARY.md#annotations) record | The [annotations limits](../../behaviour/monitor/operational-limits.md#annotations), checked again by the hub monitor | That stream ends. |
| Hub monitors a relay remembers | 64 | A new pairing is refused with the answer "full" in the relay's [pairing confirmation](pairing-confirmation.md). |
| Linked monitors of one hub home | 8 | One more is refused with [Close](close.md) reason 10, "relay full". |

The stream-0 queue holds records an end has received and not yet processed.
An honest relay stays far below its bound, because it keeps at most one
pending advertisement change for each session.

These are release constants except the Hello ceiling, which each end takes
from its own configuration, and a stream's first credit, which the hub
monitor takes from its event queue. Both least values, 16,384 bytes, leave
room for the largest [annotations](../../../../GLOSSARY.md#annotations)
record, 8,494 bytes, with its framing
([#616](https://github.com/jackgeek/climon2/issues/616)). They are part of
link revision 1, which has not shipped; the frozen opening exchange states
neither. The
[operational limits](../../behaviour/monitor/operational-limits.md) own the
configured values.

## Protocol violations

Each end treats everything it receives as hostile. An unknown tag, a
malformed body, a broken limit or a record sent in the wrong direction is a
protocol violation. It is never skipped.

- A violation that concerns one session stream's own records ends that
  stream. The relay sends Stream ended with the reason "stream violation".
  The hub monitor sends Close stream.
- Any other violation ends the link. The end that detects it sends
  [Close](close.md) with the reason "protocol violation" and closes the
  connection.

## Timings

These are part of link revision 1 and are the same in every release.

| Timing | Value |
|---|---|
| Opening request, from accept | 10 seconds |
| Opening reply, from sending the request | 10 seconds |
| Pairing run or handshake through Hello, from accept | 30 seconds |
| Keepalive interval | 5 seconds without sending |
| Silence threshold | 15 seconds without receiving a unit |

## Capabilities

Each Hello lists the sender's link capability tokens. Each end keeps the
tokens the other end lists. A capability is in use when both ends list it, so
both ends of a link hold the same set of capabilities in use. A token an end
does not list itself means nothing to it and is ignored. Capabilities are the
only way to add a record without a new link revision. Link revision 1 defines
one:

| Token | What it adds | Without it in use |
|---|---|---|
| `yield-v1` | The Yield and Retake [requests](request.md) `0x4e` and `0x4f`, their results in a Response, and the Last screen begin [event](event.md) `0x91`. | Neither end sends any of them, and one that arrives is an unknown tag: a [protocol violation](#protocol-violations). The hub monitor does not ask for the `yield-v1` client family, so a remote session is never yielded and keeps its control in the background. |

Every hub monitor and every relay lists `yield-v1`
([#1312](https://github.com/jackgeek/climon2/issues/1312),
[ADR 0019](../../../adr/0019-control-follows-showing.md)). A capability
changes what a link carries and nothing about what a request is allowed to
do: each request is still submitted to the client library unchanged, and the
[session daemon](../../../../GLOSSARY.md#sessions) decides it as it does for
a local monitor.

When a link with `yield-v1` in use ends, the relay sends a Yield for each
session it controls for the hub monitor, or has asked to control with no
answer yet, before it leaves that session. It waits for the answer no
longer than the client library's operation deadline, then leaves whatever
came. On any other link it leaves at once, as before.

The relay does the same for one stream that
[fell behind](stream-ended.md#reasons)
([#2127](https://github.com/jackgeek/climon2/issues/2127)): it sends the
Yield first, by the same rules, and only that stream waits for the answer.
The hub monitor sees neither the Yield nor its answer. From the moment the
stream has fallen behind, the relay submits no further
[request](request.md) the hub monitor sends on it and answers none: the
stream's [Stream ended](stream-ended.md) is all that follows.

Before any release, link revision 1 was changed in place so that each end
learns the other's tokens
([#1311](https://github.com/jackgeek/climon2/issues/1311)). Before, a Hello
listed none and tokens received were dropped. The bytes on the wire did not
change. `yield-v1` was the first capability defined.

Link capabilities are separate from the client library's capabilities, which
[Stream opened](stream-opened.md) passes through for each session. A
client interface family travels as that interface's own records, so it needs
no link capability: the planned
[`annotations-v1`](../monitor-client/event-annotations.md) family joined link
revision 1 in place, before any release, as the Set annotations
[request](request.md) `0x4c` and the Annotations [event](event.md) `0x90`
([#616](https://github.com/jackgeek/climon2/issues/616)). The `clipboard-v1`
family did the same when
[ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)
rewrote it: the Pull clipboard request `0x4d`, its Clipboard result and the
Clipboard event `0x8f`
([#1273](https://github.com/jackgeek/climon2/issues/1273)).

## Owning decisions

| Decision | Owner |
|---|---|
| The relay is a client of its own daemons; the link carries client interface records | [ADR 0009](../../../adr/0009-relay-terminates-daemon-wire.md) |
| Frozen link revisions and the opening exchange | [ADR 0010](../../../adr/0010-frozen-link-revisions-and-opening-exchange.md) |
| The hybrid pinned-key handshake, and climon2's own handshake code | [ADR 0016](../../../adr/0016-hybrid-link-handshake.md) |
| Threat model | [#192](https://github.com/jackgeek/climon2/issues/192) |
| Pairing ceremony | [#193](https://github.com/jackgeek/climon2/issues/193) |
| Advertisement and session streams | [#195](https://github.com/jackgeek/climon2/issues/195) |
| Refusals, cut and hold | [#197](https://github.com/jackgeek/climon2/issues/197) |
| What a lost link means for sessions | [#198](https://github.com/jackgeek/climon2/issues/198) |
| Stored pairings and forgetting | [#407](https://github.com/jackgeek/climon2/issues/407) |
| Limits | [#412](https://github.com/jackgeek/climon2/issues/412) |
| Keepalive and redial | [#477](https://github.com/jackgeek/climon2/issues/477) |
| Bytes, records and layouts | [#480](https://github.com/jackgeek/climon2/issues/480) |
| Annotations across a link | [#616](https://github.com/jackgeek/climon2/issues/616) |
| Yield, Retake and the last screen across a link | [ADR 0019](../../../adr/0019-control-follows-showing.md), [#1312](https://github.com/jackgeek/climon2/issues/1312) |
| A clipboard copy is held by the session daemon and pulled across a link | [ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md) |
