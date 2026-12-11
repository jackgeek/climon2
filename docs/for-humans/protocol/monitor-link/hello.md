# Hello — `0x01`

**Status: agreed in [#480](https://github.com/jackgeek/climon2/issues/480), and amended in place by [#687](https://github.com/jackgeek/climon2/issues/687), which added Monitor instance. The `climon2-link` crate implements its layout, limits and order; no released program speaks it yet. The relay decides whether to admit a remembered hub monitor when its Hello arrives, and closes that hub monitor's older connection as superseded (#506). Until a relay admits several monitors of one climon2 home ([#708](https://github.com/jackgeek/climon2/issues/708)), it closes the older connection this way whatever Monitor instance the two state. The relay records the name a hub monitor's Hello suggests; the hub monitor does not store the name a relay's Hello suggests.**
The first record each way on stream 0 of a link connection. Each end states
its release, its name, its link [capabilities](README.md#capabilities), the
largest record it accepts and its
[monitor instance ID](../../../../GLOSSARY.md#monitor-links). See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## Body

| Field | Type | Meaning |
|---|---|---|
| Release | `text`, 1 to 64 [bytes](../TERMS.md#byte) | The sender's climon2 release version. |
| Name | `text`, 0 to 64 bytes | The sender's suggested display name, its hostname by default. |
| Capabilities | `tokens`, at most 64 of at most 64 bytes | The sender's link capability tokens. Empty in link revision 1. |
| Largest record | `u32`, at least 4,096 | The longest record, tag included, that the sender accepts. |
| Monitor instance | 16 bytes exactly, with no length prefix | The sender's monitor instance ID. |

Monitor instance is the last field, so the fields before it have the bytes
they had without it. A Hello record is at most 4,096 bytes.

## Example

Release `2.4.0`, name `atlas`, no capabilities, records up to 1,048,576
bytes, monitor instance `8f3a…c2d1`:

```text
01 00 00 00 05 32 2e 34 2e 30 00 00 00 05 61 74
6c 61 73 00 00 00 00 00 10 00 00 8f 3a 51 0c e7
44 9b 20 d6 18 a3 7f 05 be c2 d1
```

## Order

1. The [hub monitor](../../../../GLOSSARY.md#monitor-links) sends Hello as
   its first record, straight after the
   [handshake reply](handshake-reply.md).
2. The [relay](../../../../GLOSSARY.md#monitor-links) checks that the Hello
   is valid and decides whether to accept the link.
3. To accept, the relay sends its own Hello. The link is established. A
   connection already up whose Hello stated the same Monitor instance is
   closed with the reason "superseded by your own new connection".
4. To refuse, the relay sends [Close](close.md) and no Hello, so a refused
   caller learns no name and no release.

The hub monitor's Hello is what defeats a replayed handshake initiation.
Until the relay has received it, the relay changes nothing.

## Rules

- No behaviour branches on Release. It is for display and diagnostics.
- The relay stores the hub monitor's Name as that hub monitor's suggested
  name, replacing the one it held. The hub monitor ignores the relay's Name
  once its user has named the relay.
- Each end treats the other's Release and Name as hostile text.
- Largest record is a receive ceiling taken from the sender's own
  `payload.wire_frame_bytes`. It does not limit what the sender itself may
  send. A record longer than the receiver's ceiling is a
  [protocol violation](README.md#protocol-violations), so an honest sender
  never sends one.
- When either end's ceiling is below 8,494 bytes, the hub monitor does not
  select `annotations-v1` on a session stream: the [Event](event.md#rules)
  rules give the allowance.
- A monitor process fills Monitor instance from the operating system's
  random source once, when it starts. It sends the same value on every
  dial to every relay, so a relay can tell a redial from another monitor
  of the same climon2 home. Any 16 bytes are valid.
- Two monitors that state the same Monitor instance supersede each other.
  That is a known limit and not a checked error.
- The relay sends 16 zero bytes as its Monitor instance. The hub monitor
  neither checks nor uses them.
- A Hello without Monitor instance is a protocol violation, as any body
  that ends early is. A build from before the field sends such a Hello, so
  both machines must run builds from the same side of the change. Nothing
  detects or explains the mismatch: the hub monitor shows `Link lost` and
  redials every minute.
- Any record before Hello, or a second Hello, is a protocol violation.

Owned by [#480](https://github.com/jackgeek/climon2/issues/480). Monitor
instance is owned by
[#687](https://github.com/jackgeek/climon2/issues/687). Release
exchange is owned by [#196](https://github.com/jackgeek/climon2/issues/196).
The receive ceiling sharpens "neither end sends limits to the other" in
[#412](https://github.com/jackgeek/climon2/issues/412): each machine still
governs its own resources.
