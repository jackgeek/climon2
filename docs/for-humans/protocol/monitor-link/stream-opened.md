# Stream opened — `0x21`

**Status: agreed in [#480](https://github.com/jackgeek/climon2/issues/480); the Controlled field was added by the owner's decision on [#505](https://github.com/jackgeek/climon2/issues/505) before link revision 1 shipped, and the Largest input field by [#1281](https://github.com/jackgeek/climon2/issues/1281). The `climon2-link` crate implements its layout and its order; the relay sends it once a stream's client exists, saying what its latest discovery pass found of the session's controller, and the hub monitor then sends monitor Open, asking for the families a local monitor asks for (#503), and reads Controlled without acting on it: by the owner's decision of 2026-12-22 ([#1310](https://github.com/jackgeek/climon2/issues/1310)) it no longer decides whether to take control back after a reconnect (#505); no released program speaks it yet.**
The [relay](../../../../GLOSSARY.md#monitor-links) reports that the client
asked for by [Open stream](stream-open.md) has started. See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## Body

| Field | Type | Meaning |
|---|---|---|
| Capabilities | `tokens` | The capability list from the client library's description, unchanged. |
| Controlled | `u8` | 1 when the relay's latest [discovery pass](../../../../GLOSSARY.md#sessions) found the session with a [controller](../../../../GLOSSARY.md#attachment-and-control), or could not tell; 0 when it found none. No other value is allowed. |
| Largest input | `u32`, at least 1 | The most [bytes](../TERMS.md#byte) that this client accepts in one [Input](request.md). |

## Example

A library that offers `status-v1`, for a session the relay found with no
controller, whose client accepts 65,536 bytes in one Input:

```text
21 00 00 00 01 00 00 00 09 73 74 61 74 75 73 2d
76 31 00 00 01 00 00
```

The tag `21`, one token of 9 bytes, `status-v1`, then Controlled 0 and
Largest input 65,536.

## Rules

- The [hub monitor](../../../../GLOSSARY.md#monitor-links) chooses required
  and optional [capabilities](../../../../GLOSSARY.md#sessions) from this
  list for its Open [request](request.md), as it does for a local session.
- When the list holds `annotations-v1`, the hub monitor selects it, as it
  does for a local session. Every link and stream has room for its largest
  record (see the [event rules](event.md#rules)), so nothing else is
  checked. The
  relay forwards the Open and its selection unchanged. A session whose
  daemon lacks the family shows its
  [annotations](../../../../GLOSSARY.md#annotations) read-only with the
  daemon's reason, as a local one does; there is no separate reason for a
  relay ([#616](https://github.com/jackgeek/climon2/issues/616)).
- These are the client library's capabilities for this session. They are
  separate from the [link capabilities](README.md#capabilities) in Hello.
- Stream opened proves the library loaded and the instance is running. It
  does not prove the session daemon was reached.
- After it, the hub monitor may send requests and the relay may send
  [Events](event.md) within the stream's credit.
- Controlled comes from the
  [session daemon](../../../../GLOSSARY.md#sessions)'s hello reply
  ([daemon client interface](../daemon-client/README.md)), as the relay's
  latest discovery pass, at most about a second old, received it: its
  `state.controlled` when the daemon advertises `state-v1`. A daemon that
  states no session state counts as controlled. Discovery only probes, so
  reading it registers nothing with the session and takes no control.
- Controlled says nothing about which client controls the session, and
  nothing about the time before the pass: a client that took control and
  left again before it leaves no trace.
- As the session's client opens, after a reconnect too, the hub monitor
  takes control of it by itself when it is the selected one, whatever
  Controlled says (owner decision, 2026-12-22; the cases in which it does
  not are in the
  [lifecycle](../../behaviour/monitor/lifecycle.md#taking-control-as-a-client-opens)).
  The field stays in the record.
- The hub monitor never puts more than Largest input bytes in one Input on
  this stream. It splits longer input into ordered Inputs, by this number or
  by its own limits, whichever is less. The relay takes the number from its
  own `relay.limits`
  ([operational limits](../../behaviour/monitor/operational-limits.md#queues-and-transfers)),
  less where the client's chunk limit is lowered to fit the link
  ([event rules](event.md#rules)).
  An Input that is too long is not a violation: the library refuses it, and
  the relay answers [Request refused](request-refused.md).
- Largest input says what one Input may hold. It does not promise that the
  client has room for one at any moment.
- A Controlled value other than 0 or 1, or a Largest input of 0, breaks the
  record's layout, which is
  a [protocol violation](README.md#protocol-violations) that ends the link.

Owned by [#196](https://github.com/jackgeek/climon2/issues/196).
Largest input is owned by [#1281](https://github.com/jackgeek/climon2/issues/1281).
Selecting `annotations-v1` is owned by
[#616](https://github.com/jackgeek/climon2/issues/616).
