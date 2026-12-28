# Event — `0x81` to `0x91`

**Status: agreed in [#480](https://github.com/jackgeek/climon2/issues/480). The `climon2-link` crate implements the encoding of every event, its order and its credit; the relay sends each record its client delivers with it, and the hub monitor reads each one with the reader it reads a local client's records with (#503); no released program speaks it yet. Clipboard `0x8f` is added by [#517](https://github.com/jackgeek/climon2/issues/517) and rewritten in place, before any release, by [#1273](https://github.com/jackgeek/climon2/issues/1273): a notice or a pulled copy's bytes, with the Clipboard result that answers a pull. Annotations `0x90` is added by [#616](https://github.com/jackgeek/climon2/issues/616); the relay forwards it unchanged and the hub monitor checks each one against the annotations limits before it reads it ([#862](https://github.com/jackgeek/climon2/issues/862)). Last screen begin `0x91` and the results of Yield and Retake are added by [#1312](https://github.com/jackgeek/climon2/issues/1312) under the `yield-v1` link capability.**
The [relay](../../../../GLOSSARY.md#monitor-links) sends one client interface
[event](../TERMS.md#event) on a
[session stream](../../../../GLOSSARY.md#monitor-links), exactly as the
stream's client instance delivered it. See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

This page owns only the encoding. What each event means and what order events
arrive in belong to the [client interface](../monitor-client/README.md) page
linked in each row.

## Encoding rule

Every event record is built from its C structure in the client interface
[header](../monitor-client/client-v1.h) by the rule the
[request](request.md) page gives, with two differences:

1. The tag is `0x80` plus the record's `CM1_` number.
2. The body starts with the record's
   [connection generation](../TERMS.md#connection-generation) as a `u64`.

A union is encoded as its active member alone.

## Shared groups

| Group | Layout |
|---|---|
| Geometry | Columns `u32`, rows `u32`. |
| Optional text | Present `u32`, value `text`. The value is empty when absent. |
| Title | State `u32`, value `bytes`. |
| Status | State `u32`, episode present `u32`, episode ID `u64`, changed at 24 [bytes](../TERMS.md#byte). |
| Available status | Available `u32`, Status. |
| Progress | State `u32`, percent present `u32`, percent `u32`. |
| Available progress | Available `u32`, Progress. |
| Command result | Kind `u32`, value `u32`, signal name as Optional text. |
| Optional command | Present `u32`, Command result. |

## Layouts

| Tag | Event | Body after the generation |
|---|---|---|
| `0x81` | [Response](../monitor-client/response.md) | Request ID `u64`, outcome `u32`, result tag `u32`, `error`, then the result below. |
| `0x82` | [Initial metadata](../monitor-client/event-initial-metadata.md) | Title, Available status, Available progress, Optional command. |
| `0x83` | [Title](../monitor-client/event-title.md) | Title. |
| `0x84` | [Session status](../monitor-client/event-session-status.md) | Status. |
| `0x85` | [Notification](../monitor-client/event-notification.md) | Source `u32`, episode present `u32`, episode ID `u64`, then source ID, title and body, each as Optional text. |
| `0x86` | [Progress](../monitor-client/event-progress.md) | Progress. |
| `0x87` | [Control granted](../monitor-client/event-control.md) | Period `u64`, restoration ID `u64`, Geometry, reason `u32`. |
| `0x88` | [Control revoked](../monitor-client/event-control.md) | Period `u64`, restoration ID `u64`, reason `u32`. |
| `0x89` | [Restoration start](../monitor-client/event-restoration-start.md) | Period `u64`, restoration ID `u64`, Geometry. |
| `0x8a` | [Display](../monitor-client/event-display.md) | Period `u64`, restoration ID `u64`, display `bytes`. |
| `0x8b` | [Restoration complete](../monitor-client/event-restoration-complete.md) | Period `u64`, restoration ID `u64`. |
| `0x8c` | [Session ended](../monitor-client/event-session-ended.md) | Command result, Available status. |
| `0x8d` | [Geometry](../monitor-client/event-geometry.md) | Period `u64`, Geometry. |
| `0x8e` | [Diagnostic](../monitor-client/event-diagnostic.md) | `error`. |
| `0x8f` | [Clipboard copy](../monitor-client/event-clipboard.md) | Kind `u32`, copy number `u64`, size `u64`, copied `bytes`. A field the kind does not name is zero or empty. |
| `0x90` | [Annotations](../monitor-client/event-annotations.md) | Colour `u32`, then name and note, each as Optional text. |
| `0x91` | [Last screen begin](../monitor-client/event-last-screen.md) | Period `u64`, restoration ID `u64`, Geometry. Only with the [`yield-v1`](README.md#capabilities) link capability in use. |

### Response results

A Response ends with the result member that its result tag selects, as the
client interface's
[result mapping](../monitor-client/README.md#requests-and-result-mapping)
states. Each member is encoded as:

| Result member | Layout |
|---|---|
| None | Nothing. |
| Opened | Connection ID 16 bytes, selected `tokens`. |
| Accepted bytes | `u32`. |
| Authority result | Changed `u8`, period `u64`, restoration ID `u64`. A granted Retake's result, `CM1_RETAKEN`, uses it too; a declined one, `CM1_RETAKE_DECLINED`, has no member. |
| Flag result | Changed `u8`, value `u8`, accepted bytes `u32`. |
| Changed | `u8`. Set annotations' result, `CM1_ANNOTATIONS_RESULT`, and Yield's, `CM1_YIELDED`, use it too. |
| Attachment detached | `u8`. |
| Termination | Optional command, cleanup `u32`. |
| Known final | Command result. |
| Clipboard result | Held `u8`, copy number `u64`, size `u64`. Pull clipboard's result, `CM1_CLIPBOARD_RESULT`. |

## Example

Display, generation 3, control period 2, restoration 1, the two bytes `hi`:

```text
8a 00 00 00 00 00 00 00 03 00 00 00 00 00 00 00
02 00 00 00 00 00 00 00 01 00 00 00 02 68 69
```

The Clipboard notice of a session's third copy, five bytes long, in
generation 3: kind 1, copy number 3, size 5, and no bytes.

```text
8f 00 00 00 00 00 00 00 03 00 00 00 01 00 00 00
00 00 00 00 03 00 00 00 00 00 00 00 05 00 00 00
00
```

## Rules

- Events are allowed after [Stream opened](stream-opened.md) and before
  [Stream ended](stream-ended.md).
- The relay sends events in the order the library delivered them. It never
  invents, repeats or reorders one while the stream lives, and drops none that
  the hub monitor can accept.
- Each event uses [credit](credit.md) equal to its record's length. The relay
  waits for credit; it does not split an event across what credit it has.
- So that every event can cross, the relay starts each stream's client with a
  chunk limit that fits the link: a Display or Clipboard event is never longer
  as a record than the hub monitor's [Hello](hello.md) ceiling, nor than the
  first credit of its stream. The client splits longer output into several
  events, in order
  ([#2203](https://github.com/jackgeek/climon2/issues/2203)). No other event
  can be split. With the default `relay.limits` none is longer than the least
  ceiling. A relay whose own payload limits are raised can hold one that is
  longer than the hub monitor's ceiling: it does not send that event, and logs
  "event too long to relay".
- An event may be far larger than a [unit](README.md#units). It then travels
  as several units, and stream-0 records may overtake it.
- The session's status and notifications arrive only as events on its stream.
  Nothing raised while the link was down is replayed. After a reconnect, the
  new client's Initial metadata carries the current status.
- A [clipboard copy](../../../../GLOSSARY.md#status-and-attention)'s
  notices cross as ordinary events of the stream, and the hub monitor asks
  for `clipboard-v1` in its Open as it does for a local session. A notice
  names a copy's number and size and carries no bytes. After a reconnect,
  the new client's notice of the copy its session holds follows its Initial
  metadata, so a copy made while the link was down is announced then.
- A pulled copy's bytes cross as ordinary Clipboard events under the
  stream's [credit](credit.md), after the Response that names the copy, and
  end with the end event. The relay holds no copy and adds no bound of its
  own: no record carries a whole copy.
- The hub monitor trusts none of it. It applies its own limit
  ([`payload.clipboard_kib`](../../behaviour/monitor/operational-limits.md#payloads-and-parser-state))
  to the size a Clipboard result states and to the bytes that arrive. Over
  either, at an end before the size stated, and when the link drops first,
  it drops the content and writes nothing. It ignores a notice that names
  no copy, an empty chunk, an unknown kind, any bytes a notice carries, and
  chunks and ends that answer no pull of its own. It writes a copy only on
  its copy command, as for a local session, and only once every byte has
  arrived.
- Annotations cross as ordinary events of the stream. The
  [hub monitor](../../../../GLOSSARY.md#monitor-links) asks for
  `annotations-v1` in its Open whenever [Stream opened](stream-opened.md)
  lists it, as it does for a local session, and the relay forwards each
  record unchanged. One record follows Initial metadata directly, then one
  follows each change; on the stream that sent a Set annotations, its record
  comes before that request's Response.
- The hub monitor checks every Annotations record again against the
  [annotations limits](../../behaviour/monitor/operational-limits.md#annotations):
  a name of 1 to 64 [Unicode scalar values](../TERMS.md#unicode-scalar-value)
  with no control character, a note of 1 to 4,096
  [bytes](../TERMS.md#byte) whose only control characters are line feed and
  tab, a colour from 0 to 16, a Present of 0 or 1 with an empty value when
  0, and valid [UTF-8](../TERMS.md#unicode-and-utf-8). A record that breaks
  any of these, comes before Initial metadata, or arrives on a stream whose
  Open did not select the family is a
  [stream violation](README.md#protocol-violations): the hub monitor closes
  that stream, as a local client's `invalid_record` fails its connection.
  The value is never truncated, and its notes are shown as inert text.
- An Annotations record is at most 4,381 bytes by its layout, and a Set
  annotations [request](request.md) at most 4,377. The least
  [Hello](hello.md) ceiling and the least first credit of a stream are each
  16,384 bytes, room for 8,494 bytes, the bound of the
  [session daemon](../../../../GLOSSARY.md#sessions)'s own Annotations
  changed body, with its framing. So every link and every stream can carry
  the family, and the hub monitor selects it with no size condition. A
  session's annotations are unavailable only when its daemon lacks the
  family.
- With the [`yield-v1`](README.md#capabilities) link capability in use,
  the results of Yield and Retake cross as ordinary Responses, and a
  [last screen](../monitor-client/event-last-screen.md) crosses as
  ordinary events: Last screen begin `0x91`, then Display and Restoration
  complete under its IDs. Without it in use, the relay sends none of them,
  and one that arrives is an unknown tag or an unknown result tag: a
  [protocol violation](README.md#protocol-violations) that ends the link.
- The hub monitor checks a last screen as the client library does. It
  takes a Last screen begin once on a stream, and only on a stream whose
  Open selected the `yield-v1` family. Any other is a
  [stream violation](README.md#protocol-violations), and so is an answer
  to Open that selects the `yield-v1` family when the hub monitor's Open
  did not ask for it. A last screen grants
  nothing: the hub monitor shows it read-only, ignores one for a session it
  controls, and bounds it by its own memory limits, as for a local session.
- A relay may show a hub monitor a false last screen of its own session,
  or none, as it may lie about that session's display. Neither can be
  detected, and the threat model allows both.
- A relay may lie about its own sessions' annotations, or drop a change,
  and nothing else. Neither can be detected, and the threat model allows
  both.
- The hub monitor treats every byte of every event as hostile, as it treats
  the output of a local session.
- The client's final run report is not an event. It travels in
  [Stream ended](stream-ended.md).

Owned by [#195](https://github.com/jackgeek/climon2/issues/195) for what is
carried and [#480](https://github.com/jackgeek/climon2/issues/480) for the
encoding. [#616](https://github.com/jackgeek/climon2/issues/616) owns
Annotations on a link, and
[#1312](https://github.com/jackgeek/climon2/issues/1312) Yield, Retake and
the last screen.
