# Close — `0x02`

**Status: agreed in [#480](https://github.com/jackgeek/climon2/issues/480). The `climon2-link` crate implements its layout, its codes and "not paired" for a key the relay does not remember. The relay sends "cut", "relay stopping", "on hold", "busy", "replaced" and "superseded", and the hub monitor sends "hub monitor disconnected" and "hub monitor stopped" (#506). The hub monitor redials at the pace each reason gives (#504). The relay sends "not paired" on a live link when its user forgets that hub monitor (#510), and the hub monitor sends "forgotten by the hub monitor" when its user forgets that relay (#507). No released program speaks it yet, and nothing yet sends "relay restarting for an upgrade". The reasons were restated for several monitors of one hub home, and "relay full" added, in [#687](https://github.com/jackgeek/climon2/issues/687): the relay links up to 8 monitors of one hub home, supersedes by monitor instance and refuses a ninth with "relay full" (#708). A hub monitor whose home made the new pairing redials at once after "replaced by a new pairing" ([#710](https://github.com/jackgeek/climon2/issues/710)).**
Either end ends or refuses a [monitor link](../../../../GLOSSARY.md#monitor-links)
deliberately, giving the reason. See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

## Body

| Field | Type | Meaning |
|---|---|---|
| Reason | `u16` | One of the codes below. |

There is no text. Each end logs its own detail.

## Reasons

Sent by the [relay](../../../../GLOSSARY.md#monitor-links):

| Code | Reason | The hub monitor then |
|---|---|---|
| 1 | Cut by the relay's user | Redials every 60 seconds. |
| 2 | Relay stopping | Redials with its ordinary backoff. |
| 3 | Relay restarting for an upgrade | Redials with its ordinary backoff. |
| 4 | Not paired | Stops redialling, and so does every other monitor of its home. The relay needs a new pairing. |
| 5 | On [hold](../../../../GLOSSARY.md#monitor-links) | Redials every 60 seconds. |
| 6 | Busy with another [hub home](../../../../GLOSSARY.md#monitor-links) | Redials every 60 seconds. |
| 7 | Replaced by a new pairing | A monitor of the home that made the new pairing redials at once on seeing it. Any other redials every 60 seconds. |
| 9 | Superseded by your own new connection | Does nothing. A newer connection that states the same [monitor instance ID](../../../../GLOSSARY.md#monitor-links) is the link. |
| 10 | Relay full | Redials every 60 seconds. |

Sent by the [hub monitor](../../../../GLOSSARY.md#monitor-links):

| Code | Reason | The relay then |
|---|---|---|
| 32 | Hub monitor disconnected by its user | Shows it and waits. |
| 33 | Forgotten by the hub monitor | Deletes its entry for that hub monitor. |
| 34 | Hub monitor stopped | Shows it and waits. |

Sent by either end:

| Code | Reason | Effect |
|---|---|---|
| 8 | Protocol violation | The hub monitor redials every 60 seconds. |

## Examples

A relay on hold refuses a link:

```text
02 00 05
```

A relay that already has 8
[linked monitors](../../../../GLOSSARY.md#monitor-links) refuses one more:

```text
02 00 0a
```

## Rules

- Close is the sender's last record. It closes the connection once the record
  is written.
- A link that ends without Close is a lost link. The hub monitor redials with
  its ordinary backoff.
- An end whose connection fails while it sends or receives first reads what
  had already arrived, without waiting. A Close among those bytes ends the
  link for the reason it gives. Those bytes are checked as every other
  [unit](README.md#units) is, and the end sends nothing more.
  The end reads at most 1 MiB this way, so a Close behind more than that is
  not read, and the link is lost. A system that discards what a connection
  had received when the connection is reset leaves nothing to read: Windows
  does, so there such a link is lost
  ([#1992](https://github.com/jackgeek/climon2/issues/1992)).
- "Not paired" answers a hub monitor whose key the relay does not remember.
  When the relay's user forgets a hub home, the relay also sends it on every
  live connection of that hub home. A hub monitor that was offline when its
  home was forgotten learns it on its next dial.
- The relay sends a refusal (codes 4 to 7 and 10) only after the handshake
  and the hub monitor's [Hello](hello.md), in place of its own Hello. A
  probe that cannot complete the handshake learns nothing.
- When a hub monitor's Hello arrives, the relay decides in this order:
  1. not paired (4);
  2. on hold (5);
  3. busy with another hub home (6), while at least one connection of
     another hub home is up;
  4. a connection that stated the same monitor instance ID is already up:
     the new connection is admitted, and the old one is closed with
     "superseded by your own new connection" (9);
  5. relay full (10), when 8 monitors of the hub home are linked already.

  Superseding comes before the full check, so a monitor that redials its
  own half-dead connection is never refused while 8 are linked. A relay
  reserved for a new pairing refuses every other hub home with "replaced
  by a new pairing" (7), after the busy check, for 30 seconds or until a
  monitor of the newly paired home has linked.
- A relay's deliberate close of a link, for "cut", "relay stopping", "relay
  restarting for an upgrade", "not paired" or "replaced by a new pairing",
  is sent on every connection of the hub home.
- A reason the receiver does not know, or one sent by the wrong end, is
  handled as code 8.
- However a link ends, the relay sends a deliberate
  [Leave](../monitor-client/request-detach.md) on every client it holds for
  the hub monitor, so no session ends because a link ended. A relay that
  stops or restarts waits a limited time for those clients, then ends as if
  it had been killed
  ([operational limits](../../behaviour/monitor/operational-limits.md#the-relays-limits)).

Owned by [#197](https://github.com/jackgeek/climon2/issues/197),
[#407](https://github.com/jackgeek/climon2/issues/407) and
[#477](https://github.com/jackgeek/climon2/issues/477). Codes 9 and 34 were
added in [#480](https://github.com/jackgeek/climon2/issues/480). Code 10
was added, and codes 4, 6, 7 and 9 restated, in
[#687](https://github.com/jackgeek/climon2/issues/687).
