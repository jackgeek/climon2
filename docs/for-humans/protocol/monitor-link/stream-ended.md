# Stream ended — `0x24`

**Status: agreed in [#480](https://github.com/jackgeek/climon2/issues/480). The `climon2-link` crate implements its layout, its reasons and its order; the relay ends each stream with it, with reason 2 once the stream has fallen behind under `relay.limits` ([#514](https://github.com/jackgeek/climon2/issues/514)), after yielding a session it controls ([#2127](https://github.com/jackgeek/climon2/issues/2127)). The hub monitor reads its run report as a local client's (#503); no released program speaks it yet.**
The [relay](../../../../GLOSSARY.md#monitor-links) reports that a stream's
client has ended. It is always the stream's last record. See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## Body

| Field | Type | Meaning |
|---|---|---|
| Reason | `u8` | 1 the client ended, 2 the stream fell behind, 3 stream violation. |
| Workers cleanup | `u32` | From the client's run report. |
| Generation | `u64` | The run report's connection generation. |
| Client outcome | `u32` | Stopped or failed. |
| Retry | `u32` | None, passive or permanent. |
| Leave | `u32` | What became of the deliberate Leave. |
| Attachment detached | `u8` | 1 when an attachment was detached. |
| Connection closed | `u8` | 1 when the daemon connection closed. |
| Error | `error` | The client's final error, when there is one. |

The fields after Reason are the client interface's run report, with the
values the [client interface](../monitor-client/README.md) defines.

## Reasons

- **1, the client ended.** By itself, or after
  [Close stream](stream-close.md).
- **2, the stream fell behind.** The events the relay had taken from the
  client waited to be sent, for [credit](credit.md) or for room on the link
  (see [flow control](README.md#flow-control)), so that the client was not
  drained, for three quarters of the relay's delivery stall deadline. The
  wait starts when the first of them cannot be sent at once. Sending only
  some of them does not end it; it ends once all of them have gone. The
  events still waiting are dropped, and Stream ended goes ahead of any
  other stream's waiting events.
  The relay sent a deliberate Leave so that a slow link never ends a busy
  session. On a link with the [`yield-v1`](README.md#capabilities) link
  capability in use, it first yielded the session if the stream's client
  controlled it, so the Leave handed control to nobody
  ([#2127](https://github.com/jackgeek/climon2/issues/2127)). A
  [request](request.md) sent on the stream after it fell behind is neither
  submitted nor answered. The
  [hub monitor](../../../../GLOSSARY.md#monitor-links)'s ordinary passive
  retry opens a new stream. So Retry is passive: the relay shut the client
  down, and a client shut down asks for no retry, but the relay reports
  passive in its place. A client that asked for a permanent retry keeps it.
- **3, stream violation.** The hub monitor broke a rule of this stream. See
  [protocol violations](README.md#protocol-violations).

## Example

A client that stopped after Close stream, with its Leave confirmed:

```text
24 01 00 00 00 01 00 00 00 00 00 00 00 03 00 00
00 01 00 00 00 01 00 00 00 02 00 01 00 00 00 00
00 00 00 00 00 00 00 00
```

## Rules

- It needs no credit and is always sendable.
- [Events](event.md) the relay could not send for lack of credit are dropped
  when the stream ends.
- The hub monitor treats the run report as it treats a local client's.
- Reason 2 also tells the hub monitor that the stream ended with its link
  still up. A view that takes nothing from anyone asks for the session
  again by itself only after that reason, or after a new link
  ([#2139](https://github.com/jackgeek/climon2/issues/2139)): see
  [recovery](../../behaviour/monitor/lifecycle.md). The hub monitor never
  infers the reason.
- When the link itself ends, no Stream ended is sent. The hub monitor ends
  every stream of that link as a lost connection.

Owned by [#195](https://github.com/jackgeek/climon2/issues/195) and
[#198](https://github.com/jackgeek/climon2/issues/198).
