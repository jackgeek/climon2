# Clipboard copy

**Status: agreed revision-1 amendment
([#476](https://github.com/jackgeek/climon2/issues/476), decided in
[#414](https://github.com/jackgeek/climon2/issues/414)), rewritten in place
by [ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)
([#1273](https://github.com/jackgeek/climon2/issues/1273)): no release
delivered the earlier form, which carried each copy by value. Implemented by
the [client library](../../../../GLOSSARY.md#sessions) and read by the
[monitor](../../../../GLOSSARY.md#sessions), which requests `clipboard-v1` as
optional at Open; see [implemented behavior](README.md#implemented-behavior).**
The [session daemon](../../../../GLOSSARY.md#sessions) holds the last
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) the command
made. Through its [client](../../../../GLOSSARY.md#sessions) it tells the
monitor that the copy changed and how large it is, and sends the copy's
[bytes](../TERMS.md#byte) only as the answer to a
[Pull clipboard](request-pull-clipboard.md). Use the
[overview](../README.md), [glossary](../../../../GLOSSARY.md) and
[terms](../TERMS.md).

## Schema and example

`CM1_CLIPBOARD` (15) / `data.clipboard` is a `cm1_clipboard`:

| Field | Value |
|---|---|
| `kind` | One of the five kinds below. |
| `reserved` | Zero. |
| `number` | For `CM1_COPIED` and `CM1_COPY_HELD`, the copy number, which counts the session's copies from 1. Otherwise zero. |
| `size` | For `CM1_COPIED` and `CM1_COPY_HELD`, the copy's size in bytes, at least 1. For `CM1_COPY_TOO_LARGE`, the session's limit in bytes. Otherwise zero. |
| `bytes` | For `CM1_COPY_CHUNK`, the next bytes of the pulled copy, at least one, exactly as the command's base64 decoded: binary, never text, possibly not [UTF-8](../TERMS.md#unicode-and-utf-8). Otherwise null and zero. |

| `kind` | Meaning |
|---|---|
| `CM1_COPIED` (1) | The command made this copy, which the daemon now holds. |
| `CM1_COPY_TOO_LARGE` (2) | The command wrote a copy larger than the session's limit. The daemon keeps the copy it held. |
| `CM1_COPY_CHUNK` (3) | The next bytes of the copy a Pull clipboard named. |
| `CM1_COPY_END` (4) | Every byte of the pulled copy was delivered. |
| `CM1_COPY_HELD` (5) | The daemon already held this copy when the instance opened. |

`CM1_COPIED`, `CM1_COPY_HELD` and `CM1_COPY_TOO_LARGE` are **notices**: they
never carry a copy's bytes.

See the [header](client-v1.h), [values](README.md#shared-values) and
[mapping](README.md#events-and-ordering).

The notice of the session's third copy, five bytes long:

```c
cm1_record example = {0};
example.tag = CM1_CLIPBOARD;
example.generation = 1;
example.data.clipboard.kind = CM1_COPIED;
example.data.clipboard.number = 3;
example.data.clipboard.size = 5;
(void)example;
return (cm1_call){0};
```

The one chunk of that copy, pulled:

```c
static const uint8_t copied[] = "Hello";
cm1_record example = {0};
example.tag = CM1_CLIPBOARD;
example.generation = 1;
example.data.clipboard.kind = CM1_COPY_CHUNK;
example.data.clipboard.bytes = (cm1_bytes){copied, sizeof copied - 1};
(void)example;
return (cm1_call){0};
```

## Order and guarantees

Requires selected `clipboard-v1`, which stands alone. Every record follows
the Initial metadata, whatever the control: passive, background or revoked.

- **Notices.** A `CM1_COPIED` or a `CM1_COPY_TOO_LARGE` arrives for each
  clipboard write, in the order the command made them. When the daemon holds
  a copy as the instance opens, one `CM1_COPY_HELD` follows the Initial
  metadata, after the [Annotations](event-annotations.md) record where the
  Open selected that family too; it comes at no other time. The two kinds
  let a monitor tell a copy that was already there from one made while it
  watched. A later Open therefore learns of the copy held, but never of
  the copies before it.
- **Chunks and the end.** They follow the Response to a
  [Pull clipboard](request-pull-clipboard.md) whose result named a copy, on
  that instance only. The chunks carry the copy's bytes in order, and their
  lengths add up to the `size` the result stated; then one `CM1_COPY_END`.
  Other records may arrive between them. The library delivers each chunk
  as records of at most `chunk_bytes` bytes, as it does a
  [Display](event-display.md).

A notice is charged its record alone, and a chunk its record and its bytes,
as ordinary work ([limits](README.md#implemented-behavior)). Under limits
too small for a record of `chunk_bytes`, a chunk arrives as smaller
records, in order ([#1267](https://github.com/jackgeek/climon2/issues/1267)):
no copy is ever replaced by a too-large notice on its way through the
library. A record does not grant screen or input access, and it puts
nothing on any clipboard: a monitor writes a copy to its own host only
after its copy command ([monitor to host](../monitor-host/README.md)).

Across a [monitor link](../monitor-link/README.md) the record travels as the
[link event](../monitor-link/event.md) `0x8f`: kind `u32`, number `u64`,
size `u64`, then the bytes. The relay holds no copy and applies no bound.
The hub monitor applies its own limit to the size a pull's result states
and to the bytes that arrive.

## Errors

A Clipboard the daemon sends before the Initial metadata or without
`clipboard-v1` selected, and one its
[wire page](../daemon-client/event-clipboard.md) calls invalid, fail the
connection with transport `invalid_record`. So do a chunk or an end that
follows no pull's result, a chunk past the size that result stated, an end
before it, and a second result that names a copy while a pull is still
arriving. The connection's terminal evidence then asks for passive retry.

See [wire Clipboard](../daemon-client/event-clipboard.md) and
[ownership/limits](README.md#function-calls-and-ownership).
