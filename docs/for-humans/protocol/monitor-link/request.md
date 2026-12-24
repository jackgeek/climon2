# Request — `0x41` to `0x4f`

**Status: agreed in [#480](https://github.com/jackgeek/climon2/issues/480). The `climon2-link` crate implements the encoding of every request and its order; the hub monitor sends a remote session's requests with it and the relay submits each as it arrives (#503); no released program speaks it yet. Set annotations `0x4c` is added by [#616](https://github.com/jackgeek/climon2/issues/616); the hub monitor sends it and the relay submits it unchanged ([#862](https://github.com/jackgeek/climon2/issues/862)). Pull clipboard `0x4d` is added by [#1273](https://github.com/jackgeek/climon2/issues/1273); the hub monitor sends it when its copy command runs and the relay submits it unchanged. Yield `0x4e` and Retake `0x4f` are added by [#1312](https://github.com/jackgeek/climon2/issues/1312) under the `yield-v1` link capability; the hub monitor sends them as it does for a local session and the relay submits them unchanged.**
The [hub monitor](../../../../GLOSSARY.md#monitor-links) sends one client
interface [request](../TERMS.md#request) on a
[session stream](../../../../GLOSSARY.md#monitor-links). The
[relay](../../../../GLOSSARY.md#monitor-links) submits it to the stream's
client instance unchanged. See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

This page owns only the encoding. What each request means, when it is
allowed and what its response proves belong to the
[client interface](../monitor-client/README.md) page linked in each row.

## Encoding rule

Every request record is built from its C structure in the client interface
[header](../monitor-client/client-v1.h) by one rule:

1. The tag is `0x40` plus the request's `CM1_` number.
2. The body starts with the request ID as a `u64`.
3. The fields of the request's arguments follow, in the header's order.
4. A reserved field is left out. A pointer with a length becomes `bytes`. A
   token list becomes `tokens`.

Two shared groups appear below. **Authority** is three `u64` values:
generation, control period and restoration ID. **Geometry** is two `u32`
values: columns and rows.

## Layouts

| Tag | Request | Body after the request ID |
|---|---|---|
| `0x41` | [Open](../monitor-client/request-open.md) | Mode `u32`, Geometry, required `tokens`, optional `tokens`. |
| `0x42` | [Input](../monitor-client/request-input.md) | Authority, input `bytes`. |
| `0x43` | [Resize](../monitor-client/request-resize.md) | Authority, Geometry. |
| `0x44` | [Take control](../monitor-client/request-take-control.md) | Generation `u64`. |
| `0x45` | [Ready](../monitor-client/request-ready.md) | Authority. |
| `0x46` | [Set viewing](../monitor-client/request-viewing.md) | Authority, value `u8`. |
| `0x47` | [Acknowledge](../monitor-client/request-acknowledge.md) | Authority. |
| `0x48` | [Leave](../monitor-client/request-detach.md) | Generation `u64`. |
| `0x49` | [Kill](../monitor-client/request-kill.md) | Required `tokens`. |
| `0x4a` | [Focus](../monitor-client/request-focus.md) | Authority, value `u8`. |
| `0x4b` | [Break](../monitor-client/request-break.md) | Authority. |
| `0x4c` | [Set annotations](../monitor-client/request-set-annotations.md) | Fields `u32`, colour `u32`, name `bytes`, note `bytes`. |
| `0x4d` | [Pull clipboard](../monitor-client/request-pull-clipboard.md) | Nothing: the body is the request ID alone. |
| `0x4e` | [Yield](../monitor-client/request-yield.md) | Generation `u64`. Only with the [`yield-v1`](README.md#capabilities) link capability in use. |
| `0x4f` | [Retake](../monitor-client/request-retake.md) | Generation `u64`, control period `u64`. Only with the `yield-v1` link capability in use. |

## Example

Input, request 9, generation 3, control period 2, restoration 1, the three
[bytes](../TERMS.md#byte) `ls` and a carriage return:

```text
42 00 00 00 00 00 00 00 09 00 00 00 00 00 00 00
03 00 00 00 00 00 00 00 02 00 00 00 00 00 00 00
01 00 00 00 03 6c 73 0d
```

A Set annotations that clears the name and sets the colour to cyan (7),
request 12, so the name and the note are both empty:

```text
4c 00 00 00 00 00 00 00 0c 00 00 00 03 00 00 00
07 00 00 00 00 00 00 00 00
```

The tag `4c`, request ID 12, fields 3 (name and colour), colour 7, then an
empty name and an empty note. A field left out of the fields still travels,
as zero or empty.

A Pull clipboard, request 9:

```text
4d 00 00 00 00 00 00 00 09
```

A Retake, request 10, generation 3, of control period 2:

```text
4f 00 00 00 00 00 00 00 0a 00 00 00 00 00 00 00
03 00 00 00 00 00 00 00 02
```

## Rules

- Requests are allowed after [Stream opened](stream-opened.md) and before the
  hub monitor's [Close stream](stream-close.md).
- The relay submits requests in the order they arrive. It never invents,
  repeats, reorders or drops one.
- An Input holds at most the Largest input that the stream's
  [Stream opened](stream-opened.md) stated. The hub monitor splits longer
  input before it sends it.
- A request the library accepts is answered by a Response
  [event](event.md). One it does not accept is answered by
  [Request refused](request-refused.md).
- Requests use no [credit](credit.md). The library's own request queue bounds
  them: when it is full the request is refused.
- Input typed while a link is down is discarded by the hub monitor. It is
  never queued or replayed.
- Delete on the hub monitor is a Kill request followed by a dismissal the hub
  monitor keeps for itself. The relay never deletes anything.
- A tag from `0x41` to `0x4f` with a malformed body is a
  [stream violation](README.md#protocol-violations).
- Set annotations is sent only on a stream whose Open selected
  `annotations-v1`, as for a local session. Any connected hub monitor may
  send it, controlling or not. The relay forwards it unchanged and checks
  nothing more than its layout: the client library and the
  [session daemon](../../../../GLOSSARY.md#sessions) check the values. Its
  Response carries the Changed result. A relay that drops or alters a Set
  annotations is lying about its own sessions, which the threat model
  allows ([Event](event.md#rules)).
- Pull clipboard is sent only on a stream whose Open selected
  `clipboard-v1`, and only when the hub monitor's copy command runs for the
  session: nothing is pulled ahead of it. Any connected hub monitor may send
  it, controlling or not. It is an ordinary request: the relay submits it
  unchanged, holds no copy and answers nothing itself. Its Response carries
  the Clipboard result, and the copy's bytes follow as Clipboard
  [events](event.md#rules).
- Yield and Retake cross only a link with the
  [`yield-v1`](README.md#capabilities) link capability in use. On such a
  link the hub monitor asks for the `yield-v1` client family among its
  Open's optional tokens, as it does for a local session, and sends the two
  requests only on a stream whose Open selected it. The relay submits each
  unchanged and decides nothing: the client library and the
  [session daemon](../../../../GLOSSARY.md#sessions) apply their own rules,
  so a Retake is granted only where the session daemon would grant it to a
  local monitor, and neither request gives a hub monitor anything a Take
  control would not.
- On a link without that capability in use, neither end sends `0x4e` or
  `0x4f`, and the hub monitor's Open does not ask for the `yield-v1`
  family, so a remote session keeps its control in the background as
  before. Either tag arriving on such a link is an unknown tag: a
  [protocol violation](README.md#protocol-violations) that ends the link.

Owned by [#195](https://github.com/jackgeek/climon2/issues/195) for what is
carried and [#480](https://github.com/jackgeek/climon2/issues/480) for the
encoding. [#616](https://github.com/jackgeek/climon2/issues/616) owns Set
annotations on a link,
[#1273](https://github.com/jackgeek/climon2/issues/1273) Pull clipboard, and
[#1312](https://github.com/jackgeek/climon2/issues/1312) Yield and Retake.
