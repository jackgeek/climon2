# Clipboard copy

**Status: agreed revision-1 amendment
([#476](https://github.com/jackgeek/climon2/issues/476), decided in
[#414](https://github.com/jackgeek/climon2/issues/414)), implemented by the
[client library](../../../../GLOSSARY.md#sessions) and read by the
[monitor](../../../../GLOSSARY.md#sessions), which requests `clipboard-v1` as
optional at Open; see [implemented behavior](README.md#implemented-behavior).**
The [session daemon](../../../../GLOSSARY.md#sessions) reports each
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) the command
made through its [client](../../../../GLOSSARY.md#sessions) to the monitor,
by value. Use the [overview](../README.md),
[glossary](../../../../GLOSSARY.md) and [terms](../TERMS.md).

## Schema and example

`CM1_CLIPBOARD` (15) / `data.clipboard` is a `cm1_clipboard`:

| Field | Value |
|---|---|
| `kind` | `CM1_COPIED` (1): a copy, whose bytes follow; or `CM1_COPY_TOO_LARGE` (2): a write too large to offer, or too large for the instance's event allowance, with no bytes. |
| `reserved` | Zero. |
| `bytes` | For a copy, its 1 to 65,536 bytes exactly as the command's base64 decoded: binary, never text, possibly not [UTF-8](../TERMS.md#unicode-and-utf-8). For too large, null and zero. |

See the [header](client-v1.h), [values](README.md#shared-values) and
[mapping](README.md#events-and-ordering).

```c
static const uint8_t copied[] = "Hello";
cm1_record example = {0};
example.tag = CM1_CLIPBOARD;
example.generation = 1;
example.data.clipboard.kind = CM1_COPIED;
example.data.clipboard.bytes = (cm1_bytes){copied, sizeof copied - 1};
(void)example;
return (cm1_call){0};
```

## Order and guarantees

Requires selected `clipboard-v1`, which stands alone. Each record follows
the Initial metadata, in the order the command made the copies, whatever
the control: passive, background or revoked. Nothing is retained or
replayed: a later Open learns no earlier copy.

The library asks for `clipboard-v1` only when one delivery can hold the
largest copy: with `drain_payload_bytes` below 65,536 an optional
`clipboard-v1` is not requested. A copy that `event_bytes` could never hold
beside its record's charge, the progress reserve and the outcomes of
outstanding requests arrives as `CM1_COPY_TOO_LARGE`
([limits](README.md#implemented-behavior),
[#1267](https://github.com/jackgeek/climon2/issues/1267)); the default limits
hold every copy. A copy is charged its record and its
bytes. A record does not grant screen or input access, and it puts nothing
on any clipboard: a monitor writes a copy to its own host only after its
consent key ([monitor to host](../monitor-host/README.md)).

Across a [monitor link](../monitor-link/README.md) the record travels as the
[link event](../monitor-link/event.md) `0x8f`: kind `u32`, then the copied
bytes. The hub monitor applies its own 65,536-byte bound to it.

## Errors

A copy that no delivery's `drain_payload_bytes` holds fails the connection
with library `resource_limit`. A Clipboard the daemon sends before the
Initial metadata or without `clipboard-v1` selected, and one its
[wire page](../daemon-client/event-clipboard.md) calls invalid, fail it
with transport `invalid_record`. The connection's terminal evidence then
asks for passive retry.

See [wire Clipboard](../daemon-client/event-clipboard.md) and
[ownership/limits](README.md#function-calls-and-ownership).
