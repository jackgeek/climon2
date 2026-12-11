# Set annotations

**Status: agreed specification, not implemented
([#607](https://github.com/jackgeek/climon2/issues/607)). Its declarations
are in the [planned header](client-v1-planned.h), not yet in the shipped
[header](client-v1.h); no client library accepts the tag yet.**
The [monitor](../../../../GLOSSARY.md#sessions) changes a session's
[annotations](../../../../GLOSSARY.md#annotations) through its
[client](../../../../GLOSSARY.md#sessions). Use the [overview](../README.md),
[glossary](../../../../GLOSSARY.md) and [terms](../TERMS.md).

## Schema and example

`CM1_SET_ANNOTATIONS` (12) uses `args.set_annotations`, a
`cm1_set_annotations`:

| Field | Meaning |
|---|---|
| `fields` | Which fields to change: a nonzero combination of `CM1_ANNOTATION_NAME` (1), `CM1_ANNOTATION_COLOR` (2) and `CM1_ANNOTATION_NOTE` (4), and no other bit. |
| `color` | With `CM1_ANNOTATION_COLOR`: `CM1_COLOR_NONE` (0) clears the colour; `CM1_COLOR_RED` to `CM1_COLOR_BRIGHT_WHITE` (1 to 14) set it. Otherwise zero. |
| `name` | With `CM1_ANNOTATION_NAME`: [UTF-8](../TERMS.md#unicode-and-utf-8) text, or empty (null and zero) to clear the name. Otherwise null and zero. |
| `note` | With `CM1_ANNOTATION_NOTE`: UTF-8 text, or empty to clear the note. Otherwise null and zero. |

The colour values run red, green, yellow, blue, magenta, cyan, white, then the
bright form of each in the same order. A field outside `fields` stays as it is. The
values obey the [wire limits](../daemon-client/request-set-annotations.md#values):
a name of 1 to 64 [Unicode scalar values](../TERMS.md#unicode-scalar-value)
without control characters, and a note of 1 to 4,096
[bytes](../TERMS.md#byte) whose only control characters are line feed and
tab. The caller converts each carriage return and line feed pair to a line
feed first.

Until the planned members join `cm1_request`, the example copies the
arguments into the argument union's storage, where `args.set_annotations`
will name them:

```c
static const uint8_t name[] = "api server";
cm1_set_annotations set = {0};
set.fields = CM1_ANNOTATION_NAME | CM1_ANNOTATION_COLOR;
set.color = CM1_COLOR_CYAN;
set.name = (cm1_bytes){name, sizeof name - 1};
cm1_request request = {0};
request.tag = CM1_SET_ANNOTATIONS;
request.request_id = 12;
memcpy(&request.args, &set, sizeof set);
return api->submit(communication, &request);
```

See [values](README.md#shared-values) and
[mapping](README.md#requests-and-result-mapping).

## Admission, authority and result

`submit` checks the shape: a known tag, `fields` nonzero with only the three
bits, inactive members zero, nonempty buffers readable, text valid UTF-8 and
within the limits, colour 0 to 14. Anything else is `CM1_INVALID_ARGUMENT`
(`invalid_argument`), synchronously, with no
[request ID](../TERMS.md#request-id) consumed. Like other commands,
the request then waits for the Initial metadata. The Open must have selected
`annotations-v1`; otherwise the library answers `CM1_REJECTED`
`unsupported_capability` and sends nothing. The daemon checks the values again
and changes all the named fields or none.

No [generation](../TERMS.md#connection-generation),
[control period](../../../../GLOSSARY.md#attachment-and-control) or
[restoration ID](../../../../GLOSSARY.md#protocol-and-plugin-concepts) is
carried. A passive, background or [revoked](../../../../GLOSSARY.md#attachment-and-control)
instance may send it as well as a
[controller](../../../../GLOSSARY.md#attachment-and-control): annotations
describe the session and are not input to it.

Success is `CM1_OK` with `CM1_ANNOTATIONS_RESULT` (13) and the existing
`changed` result member: 1 when a stored value changed, 0 when every named
field already held its value. A changed success is preceded by a
[CM1_ANNOTATIONS](event-annotations.md) record with the whole current value,
delivered on every instance whose Open selected the family, this one
included; on this instance it comes before the Response. Local acceptance only queues the request; a lost Response is
[indeterminate](../TERMS.md#indeterminate-outcome) and never replayed. The
library never logs annotation values.

See [wire Set annotations](../daemon-client/request-set-annotations.md) and
[ownership/errors](README.md#function-calls-and-ownership).
[#607](https://github.com/jackgeek/climon2/issues/607) owns the family and
these declarations.
