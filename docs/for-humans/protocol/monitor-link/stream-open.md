# Open stream — `0x20`

**Status: agreed in [#480](https://github.com/jackgeek/climon2/issues/480). The `climon2-link` crate implements its layout and the numbering rule; the relay starts a client for each one, with startup limits from `relay.limits`, once its admission holds what the client needs ([#514](https://github.com/jackgeek/climon2/issues/514)), and the hub monitor opens one for each remote session it starts a client for (#503); no released program speaks it yet.**
The [hub monitor](../../../../GLOSSARY.md#monitor-links) asks the
[relay](../../../../GLOSSARY.md#monitor-links) to start a client for one
advertised session. It is the first record of a new
[session stream](../../../../GLOSSARY.md#monitor-links). See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## Body

| Field | Type | Meaning |
|---|---|---|
| Session ID | 16 [bytes](../TERMS.md#byte) | The ID from the session's [Session](session.md) record. |
| Generation | `u64` | The hub monitor's [connection generation](../TERMS.md#connection-generation) for this client. Every [Event](event.md) on the stream repeats it. |
| Interface revision | `u32` | The client interface revision the stream carries. Link revision 1 allows only 1. |
| Credit | `u32` | The stream's first [credit](credit.md), in bytes. At least 16,384. |

## Example

Session `0123…cdef`, generation 3, interface revision 1, 1,048,576 bytes of
credit, sent on a stream number not used before:

```text
20 01 23 45 67 89 ab cd ef 01 23 45 67 89 ab cd
ef 00 00 00 00 00 00 00 03 00 00 00 01 00 10 00
00
```

## What the relay does

The relay loads the client library of the session's own release, as a monitor
does, and [creates](../monitor-client/request-create.md) and runs one client
instance. It fills the instance's startup values from its own configuration.
It answers with [Stream opened](stream-opened.md) or
[Stream refused](stream-refused.md).

The first load of a release's client library can take long, as the operating
system may check a library it has not seen before. The relay goes on serving
the link meanwhile, [keepalives](keepalive.md) included, and answers the
stream once the load is over
([#740](https://github.com/jackgeek/climon2/issues/740)).

Opening a stream does not open a connection to the session daemon. The hub
monitor does that next, with an Open [request](request.md).

## Rules

- The hub monitor decides when to open a stream, by its own scheduling,
  admission and retry rules. The relay never opens one and never retries.
- One stream serves one client instance. A reconnect of that client is a new
  stream with a new Generation.
- The stream number follows the [numbering rule](README.md#streams). A number
  that breaks it is a [protocol violation](README.md#protocol-violations)
  that ends the link.
- Credit is at least 16,384 bytes, so that every stream can carry the
  largest [annotations](../../../../GLOSSARY.md#annotations) record with
  its framing ([#616](https://github.com/jackgeek/climon2/issues/616)). A
  smaller Credit is a protocol violation that ends the link, as a broken
  numbering rule is. The stream has no answer yet, so it has no Stream
  ended to end with. The hub monitor never sends one: it grants its whole
  event queue, and refuses at start an event queue smaller than this.
- Until the relay answers, the hub monitor sends nothing else on the stream
  except [Close stream](stream-close.md).
- The hub monitor gives up a stream the relay has not answered within its own
  `deadlines.start_ms`, and every unanswered stream when it stops, by sending
  [Close stream](stream-close.md). It treats the stream as a client that
  could not start. A slow or silent relay never holds a start slot or the
  hub monitor's exit.

Owned by [#195](https://github.com/jackgeek/climon2/issues/195) and
[#196](https://github.com/jackgeek/climon2/issues/196). The least Credit is
owned by [#616](https://github.com/jackgeek/climon2/issues/616).
