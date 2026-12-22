# Annotations changed — `0x4f`

**Status: implemented**
([#607](https://github.com/jackgeek/climon2/issues/607),
[#850](https://github.com/jackgeek/climon2/issues/850)), an additive
amendment to wire revision 1. Every session daemon sends it, and the client
library relays it.
The [session daemon](../../../../GLOSSARY.md#sessions) sends a session's
current [annotations](../../../../GLOSSARY.md#annotations) to a subscribed
[client](../../../../GLOSSARY.md#sessions) right after Initial metadata and after each change.
See the [overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md), and inherited [wire rules](README.md).

## Body

One [JSON](../TERMS.md#json) [frame](../TERMS.md#frame) holding the whole
current `Annotations` value of the [shared types](README.md#shared-types):
`name`, `color` and `note`, all required, each a value or explicit null
(unset). The daemon never sends an empty string. A session with no
annotations is all null.

```json
{"name":"api server","color":"cyan","note":"Deploys from main.\nAsk Sam before killing it."}
```

Every value obeys the limits of
[Set annotations](request-set-annotations.md#values). There are no defaults
or unknown members.

## Delivery and interpretation

`0x4f` is the next unused server code after `0x4e` Clipboard. It requires
selected `annotations-v1`; no unselected-family event may be sent.

The daemon sends Annotations changed at two points:

- **The initial value.** Right after [Initial metadata](event-initial-metadata.md),
  with nothing between them, it sends one carrying the current annotations,
  those the session was started with included, all null when none are set. Initial metadata has no annotations member;
  the two records together are the connection's initial barrier, captured
  atomically, and any interactive
  [grant](../../../../GLOSSARY.md#attachment-and-control) follows them. A
  connection that did not select the family gets neither this record nor
  later ones, and its annotations are unavailable. Where the connection also
  selected `clipboard-v1` and the daemon already holds a copy, the
  [Clipboard](event-clipboard.md) notice of that copy follows this record
  ([#1273](https://github.com/jackgeek/climon2/issues/1273)).
- **Each change.** After each [Set annotations](request-set-annotations.md)
  that changed a stored value, to every connection that selected the family,
  the sender included. On the sender's connection it precedes that request's
  success [Response](response.md), as every immediate causal change does.
  Changes are by value: a Set that changes nothing sends nothing.

The event always carries the whole object, not only the fields that changed.
Changes follow the initial record gap-free and in order, including while passive, background,
[revoked](../../../../GLOSSARY.md#attachment-and-control) or not
[ready](../../../../GLOSSARY.md#protocol-and-plugin-concepts), exactly as
[Title changed](event-title-changed.md) does. It needs no control and grants
none. It does not acknowledge
[attention](../../../../GLOSSARY.md#status-and-attention) or change
[session status](../../../../GLOSSARY.md#status-and-attention).

There is no revision counter. A client that is editing a field and receives a
different value for it learns that another client changed it by comparing the
event with its own draft. Values are inert
[Unicode](../TERMS.md#unicode-and-utf-8) text: render them literally, never as
terminal instructions.

No response or [request ID](../TERMS.md#request-id) belongs to the event.
Malformed events, and events whose values break the limits, follow the fatal
[validation rules](README.md#framing-and-validation). Required healthy-stream
updates cannot silently disappear under congestion. The daemon never logs
annotation values. Record size bounds are in
[operational limits](../../behaviour/monitor/operational-limits.md#annotations).

Related: [native annotations record](../monitor-client/event-annotations.md).
