# Initial metadata — `0x41`

**Status: agreed and implemented** for the title, the status
([#91](https://github.com/jackgeek/climon2/issues/91)), progress
([#98](https://github.com/jackgeek/climon2/issues/98)) and a known command result, owned by
[#67](https://github.com/jackgeek/climon2/issues/67).
The [session daemon](../../../../GLOSSARY.md#sessions) supplies an atomic report
to the [client](../../../../GLOSSARY.md#sessions) after successful Open.
See the [overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md), and inherited [wire rules](README.md).

## Body

One [JSON](../TERMS.md#json) [frame](../TERMS.md#frame), all fields required:

| Field | Type/value |
|---|---|
| `title` | `Available<string>`; available value may be null, empty, nonempty. |
| `status` | `Available<Status>`; available requires nonnull value. |
| `progress` | `Available<Progress>`; available requires nonnull value. |
| `command_result` | `CommandResult` or explicit null. |

```json
{"title":{"available":true,"value":null},"status":{"available":true,"value":{"state":"needs_attention","changed_at":"2026-11-06T12:00:00.000Z","episode_id":"1"}},"progress":{"available":false,"value":null},"command_result":null}
```

Types, availability and family dependency rules are
[shared](README.md#shared-types). Unavailable always requires null.
When terminal status and result are both present they must agree: completed is
normal exit zero; failed is nonzero exit or signal.
There are no defaults/unknown members.

## Order and guarantees

Core sends this barrier after [Open response](response.md), atomically
capturing/subscribing before subsequent selected-family changes.
Interactive [grant](../../../../GLOSSARY.md#attachment-and-control)/
[restoration](../../../../GLOSSARY.md#restoration-and-presentation) follows this report.
Optional title/status/
progress availability reflects selected `title-v1`/`status-v1`/`progress-v1`;
it must not fabricate empty title, cleared
[attention](../../../../GLOSSARY.md#status-and-attention) or no-progress for
unsupported families. This record has no member for the session's
[annotations](../../../../GLOSSARY.md#annotations): with `annotations-v1`
selected, an [Annotations changed](event-annotations-changed.md) follows this
record directly, nothing between them, and the two form the initial barrier.
Without it, annotations are unavailable and a client shows them read-only.
That family is agreed, not implemented
([#607](https://github.com/jackgeek/climon2/issues/607)).

The report works while passive, background or revoked, without
[readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts). It does not
grant control, refresh retained screen content, replay notification payloads
or acknowledge attention. A known command result is distinct from uncertain
disconnection and does not prove client cleanup.
Malformed records/wrong directions are fatal under
[shared validation](README.md#framing-and-validation); bounded delivery must
preserve the report or explicitly fail, never silently skip the barrier.
Numeric bounds/policy remain #69.
Related: [Title changed](event-title-changed.md),
[Status changed](event-status-changed.md),
[Progress changed](event-progress-changed.md), [Command final](event-command-final.md),
[Annotations changed](event-annotations-changed.md).

## Implemented behavior

After each successful [Open](request-open.md), in either mode, the
[session daemon](../../../../GLOSSARY.md#sessions) captures the session's
current title and registers the connection for later changes in one step of
its loop, so no change falls between this record and the first
[Title changed](event-title-changed.md). For an interactive Open this record
precedes the [Control granted](event-control-granted.md) of its
[attachment](../../../../GLOSSARY.md#attachment-and-control), in the same step. With `title-v1` selected, `title` is
available with the application's title by value: null while unset, `""` when
set empty. Without it, `title` is unavailable. With `status-v1` selected
([#91](https://github.com/jackgeek/climon2/issues/91)), `status` is
available with the stored effective status, its change time and episode,
the same values later [Status changed](event-status-changed.md) records
build on: idle since the daemon's initialization until the first effective
change, never the connection's own time; once the result is final, the
final status that agrees with `command_result`. Without it, `status` is
unavailable. With `progress-v1` selected
([#98](https://github.com/jackgeek/climon2/issues/98)), `progress` is
available with the retained normalized progress (none until the program
reports any; see [Progress changed](event-progress-changed.md#implemented-behavior));
without it, `progress` is unavailable. `command_result` is null until the command's
result is final, then that result, which the connections open at that
moment received as [Command final](event-command-final.md#implemented-behavior);
a connection that receives the result here receives it as its one Command
final only when the session ends, however it ends
([#259](https://github.com/jackgeek/climon2/issues/259)).
