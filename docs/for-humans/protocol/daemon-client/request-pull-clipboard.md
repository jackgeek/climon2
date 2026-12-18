# Pull clipboard — `0x3c`

**Status: agreed and implemented
([#1273](https://github.com/jackgeek/climon2/issues/1273)), part of the
`clipboard-v1` amendment to wire revision 1 as
[ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)
rewrote it.** The [client library](../../../../GLOSSARY.md#sessions) sends
it for a [monitor](../../../../GLOSSARY.md#sessions).
The [client](../../../../GLOSSARY.md#sessions) asks the
[session daemon](../../../../GLOSSARY.md#sessions) for the
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) it holds.
See the [overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md), and inherited [wire rules](README.md).

## Body, support, and example

One [JSON](../TERMS.md#json) [frame](../TERMS.md#frame) with required
`request_id`, a [Counter](README.md#shared-types). There are no optional
fields, defaults or unknown members.

```json
{"request_id":"12"}
```

`0x3c` is the next unused [request](../TERMS.md#request) code after `0x3b`
Set annotations; it changes no existing code. Pull clipboard requires the
selected optional core [capability](../../../../GLOSSARY.md#sessions)
`clipboard-v1`, selected by [Open](request-open.md).

## Acceptance and response

Pull clipboard needs `clipboard-v1` and nothing else: no attachment, no
[control](../../../../GLOSSARY.md#attachment-and-control), no authority IDs
and no readiness. A passive monitor connection may pull. It changes nothing
in the session: it is not viewing, an acknowledgement or user activity.

Success [Response](response.md) result is `kind:"clipboard"` with one
member, `copy`. When the daemon holds a copy, `copy` names it: `number`, a
Counter, is its copy number, and `size` is its length in
[bytes](../TERMS.md#byte), a positive integer.

```json
{"request_id":"12","outcome":"ok","result":{"kind":"clipboard","copy":{"number":"3","size":5}},"error":null}
```

The copy's bytes then follow on the same connection as
[Clipboard](event-clipboard.md) chunks and one end record. The pull is **in
flight** from this Response until that end record.

When the daemon holds no copy, the answer is still `ok`, `copy` is null,
and nothing follows:

```json
{"request_id":"12","outcome":"ok","result":{"kind":"clipboard","copy":null},"error":null}
```

Success proves which copy the daemon held when it served the request. It
puts nothing on any clipboard.

A Pull clipboard whose Open did not select `clipboard-v1` is rejected:

```json
{"request_id":"12","outcome":"rejected","result":null,"error":{"code":"unsupported_capability","message":"clipboard-v1 was not selected"}}
```

## Rejection and failure

- `unsupported_capability`: the connection's Open did not select
  `clipboard-v1`, or the connection opened nothing.
- `invalid_state`: a pull is already in flight on this connection. One
  connection has one pull at a time; another connection's pull is
  unaffected.

Each rejection has no effects, and the stream goes on. Wrong types or
members, malformed framing or IDs and the wrong direction are
[fatal](README.md#framing-and-validation). A rejected Pull clipboard is
never replayed.

Related: [Clipboard](event-clipboard.md) and the
[native Pull clipboard](../monitor-client/README.md).
