# Retake — `0x3d`

**Status: agreed ([ADR 0019](../../../adr/0019-control-follows-showing.md),
decided on [#915](https://github.com/jackgeek/climon2/issues/915)) and
implemented by the session daemon
([#1308](https://github.com/jackgeek/climon2/issues/1308)) as an additive
amendment to wire revision 1, with [Yield](request-yield.md).** The
[client library](../../../../GLOSSARY.md#sessions) sends it
([#1309](https://github.com/jackgeek/climon2/issues/1309); see the
[native interface](../monitor-client/README.md)), but no
[monitor](../../../../GLOSSARY.md#sessions) uses it yet
([#1310](https://github.com/jackgeek/climon2/issues/1310)).
A monitor that shows again a
[session](../../../../GLOSSARY.md#sessions) it yielded asks the
[session daemon](../../../../GLOSSARY.md#sessions) to
[retake](../../../../GLOSSARY.md#attachment-and-control) control of it. The
daemon grants the request only if nobody has controlled the session since.
See the [overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md), and inherited [wire rules](README.md).

## Body, support and example

One [JSON](../TERMS.md#json) [frame](../TERMS.md#frame) with two required
fields, both [Counters](README.md#shared-types). There are no optional
fields, defaults or unknown members.

| Field | Value |
|---|---|
| `request_id` | This request's ID. |
| `period` | The [control period](../../../../GLOSSARY.md#attachment-and-control) the monitor last held: the `period` of the [Control granted](event-control-granted.md) that its Yield ended. |

```json
{"request_id":"13","period":"4"}
```

`0x3d` follows `0x3c` Yield; it changes no existing code. Retake requires
the selected optional core [capability](../../../../GLOSSARY.md#sessions)
`yield-v1`, which only a monitor-mode [Open](request-open.md) selects, as
[Yield](request-yield.md#body-support-and-example) describes. A monitor
whose session daemon does not advertise `yield-v1` never yields, so it has
nothing to retake.

## The rule

The daemon grants a Retake only if both of these hold when it reads the
request:

1. The session has no
   [controller](../../../../GLOSSARY.md#attachment-and-control).
2. No control period has started since `period`: it is the latest period
   the session has issued.

Otherwise the daemon declines it. Every
[grant](../../../../GLOSSARY.md#attachment-and-control) starts a new period,
whatever its reason, so the second condition fails as soon as any client
has controlled the session after the yield, even if that control has ended
too. The daemon checks and grants in one step, so no other client's request
can fall between the two.

## Granted

The [passive monitor connection](../../../../GLOSSARY.md#attachment-and-control)
becomes an [attachment](../../../../GLOSSARY.md#attachment-and-control) and
the controller at once, exactly as by its [Acquire](request-acquire.md). It
receives Control granted with reason `retake`, a new period and the
[Restoration begin](event-restoration-begin.md) of its first
[restoration](../../../../GLOSSARY.md#restoration-and-presentation), then
the success [Response](response.md), whose result
`{"kind":"retaken","period":<Counter>,"restoration_id":<Counter>}` names the
authority it now holds:

```json
{"request_id":"13","outcome":"ok","result":{"kind":"retaken","period":"5","restoration_id":"9"},"error":null}
```

The restoration's [Display](event-display.md) chunks and
[Restoration complete](event-restoration-complete.md) follow the success.
The grant keeps the session's current geometry and sends the command
nothing. A grant is not
[readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts).

## Declined

A declined Retake is answered with outcome `ok` and the result
`{"kind":"retake_declined"}`: it is an answer, not an error.

```json
{"request_id":"13","outcome":"ok","result":{"kind":"retake_declined"},"error":null}
```

A decline changes nothing: no period is used, nothing is revoked, and the
connection stays what it was. The daemon declines when:

- another client has controlled the session since `period`;
- the session has a controller, whichever connection it is and whatever
  period the request names. The requester's own control is no exception: a
  connection that controls has nothing to retake;
- `period` is one the session never issued.

A monitor whose Retake is declined shows the
[take control screen](../../../../GLOSSARY.md#attachment-and-control), and its user
takes control with an explicit [Acquire](request-acquire.md), which is
granted as always.

## Rejection and failure

The daemon checks a Retake in this order and stops at the first that
applies. Each rejection has no effects, and the stream goes on.

1. The connection's Open selected `yield-v1`, otherwise
   `unsupported_capability`, with the message `yield-v1 was not selected`.
   A connection that opened nothing selected nothing.
2. The session is not in committed termination, otherwise
   `session_terminating`.
3. [The rule](#the-rule) holds, otherwise the Retake is declined.
4. A new control period and
   [restoration ID](../../../../GLOSSARY.md#protocol-and-plugin-concepts)
   can still be issued, otherwise `resource_limit`: the counters
   [never wrap](README.md#implemented-bounds).

Wrong types or members, malformed framing or IDs and the wrong direction are
[fatal](README.md#framing-and-validation). A lost response leaves the
outcome [indeterminate](../TERMS.md#indeterminate-outcome); Retake is never
replayed.

## What Retake does not promise

Retake does not identify a client. The daemon compares the period alone,
not which connection held it, so that a monitor can retake on a new
connection after it reconnects. A Retake therefore grants nothing that
Acquire does not already grant to every client able to connect to the
session daemon. It is the rule a monitor follows for its own automatic
return to a session, so that it never takes control back from a client that
used the session meanwhile. It is not a protection between clients.

Related: [Yield](request-yield.md), [Acquire](request-acquire.md),
[Control granted](event-control-granted.md) and
[membership and succession](README.md#membership-and-succession).
