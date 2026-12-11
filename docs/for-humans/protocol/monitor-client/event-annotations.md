# Annotations

**Status: agreed specification, not implemented
([#607](https://github.com/jackgeek/climon2/issues/607)). Its declarations
are in the [planned header](client-v1-planned.h), not yet in the shipped
[header](client-v1.h); no client library delivers the record yet.**
The [session daemon](../../../../GLOSSARY.md#sessions) supplies a session's
[annotations](../../../../GLOSSARY.md#annotations) through its
[client](../../../../GLOSSARY.md#sessions) to the
[monitor](../../../../GLOSSARY.md#sessions). Use the [overview](../README.md),
[glossary](../../../../GLOSSARY.md) and [terms](../TERMS.md).

## Schema and example

`CM1_ANNOTATIONS` (16) uses `data.annotations`, a `cm1_annotations` holding
the whole current value:

| Field | Meaning |
|---|---|
| `color` | `CM1_COLOR_NONE` (0) when unset, otherwise `CM1_COLOR_RED` to `CM1_COLOR_BRIGHT_WHITE` (1 to 14). |
| `reserved` | Zero. |
| `name` | `cm1_optional_text`: `present` 0 when unset; 1 with a nonempty [UTF-8](../TERMS.md#unicode-and-utf-8) name. |
| `note` | `cm1_optional_text`: `present` 0 when unset; 1 with a nonempty UTF-8 note. |

A present name or note is never empty: the daemon stores an empty value as
unset. Values obey the
[wire limits](../daemon-client/request-set-annotations.md#values). See
[values](README.md#shared-values) and [mapping](README.md#events-and-ordering).

Until the planned member joins `cm1_record`, the example builds the value and
copies it into the data union's storage, where `data.annotations` will name
it:

```c
static const uint8_t name[] = "api server";
cm1_annotations annotations = {0};
annotations.color = CM1_COLOR_CYAN;
annotations.name = (cm1_optional_text){1, 0, {name, sizeof name - 1}};
cm1_record example = {0};
example.tag = CM1_ANNOTATIONS;
example.generation = 1;
memcpy(&example.data, &annotations, sizeof annotations);
(void)example;
return (cm1_call){0};
```

## Delivery

The record needs selected `annotations-v1` through library and daemon. It
arrives in two places:

- **The initial value.** Right after `CM1_INITIAL_METADATA`, with no record
  between them, the library delivers one `CM1_ANNOTATIONS` from the wire
  Annotations changed that directly follows the wire
  [Initial metadata](../daemon-client/event-initial-metadata.md). The two
  records together are the generation's initial barrier. `cm1_metadata` is
  unchanged, so a library of any release keeps the revision-1 layout. When
  `annotations-v1` was not selected, no record follows, and the selected
  tokens in the Open's [Response](response.md) show annotations unavailable:
  the monitor shows them read-only, never as fabricated unset values.
- **Each change.** After each wire
  [Annotations changed](../daemon-client/event-annotations-changed.md), in
  order, whatever the control: passive, background or revoked. A change made
  through this instance's own [Set annotations](request-set-annotations.md)
  precedes that request's Response.

There is no revision counter. While the user edits a field, a record with a
different value for that field means another monitor changed it: the monitor
compares the record with its draft. Render values literally, never as
terminal instructions. Cached annotations after a loss are stale, kept
read-only with the retained history.

The initial record counts as protected progress, as Initial metadata does; a
change record is ordinary work, as a Title is. Each is charged its record
plus its text. A record before the Initial metadata, one without the family
selected, a present empty value, or a value over the limits fails the
connection with transport `invalid_record`, never truncated. The library
never logs annotation values.

See [wire Annotations changed](../daemon-client/event-annotations-changed.md),
[limits](../../behaviour/monitor/operational-limits.md#annotations) and
[ownership/order/errors](README.md#function-calls-and-ownership).
[#607](https://github.com/jackgeek/climon2/issues/607) owns the family and
these declarations.
