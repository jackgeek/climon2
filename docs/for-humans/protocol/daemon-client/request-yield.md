# Yield — `0x3c`

**Status: agreed ([ADR 0019](../../../adr/0019-control-follows-showing.md),
decided on [#915](https://github.com/jackgeek/climon2/issues/915)) and
implemented by the session daemon
([#1308](https://github.com/jackgeek/climon2/issues/1308)) as an additive
amendment to wire revision 1, like [Focus](request-focus.md) and
[Break](request-break.md).** The
[client library](../../../../GLOSSARY.md#sessions) sends it
([#1309](https://github.com/jackgeek/climon2/issues/1309); see the
[native interface](../monitor-client/README.md)), but no
[monitor](../../../../GLOSSARY.md#sessions) uses it yet
([#1310](https://github.com/jackgeek/climon2/issues/1310)).
A monitor [yields](../../../../GLOSSARY.md#attachment-and-control) a
[session](../../../../GLOSSARY.md#sessions) it stops
[showing](../../../../GLOSSARY.md#attachment-and-control): it asks the
[session daemon](../../../../GLOSSARY.md#sessions) to end its
[attachment](../../../../GLOSSARY.md#attachment-and-control) and keep its
connection, which goes on as a
[passive monitor connection](../../../../GLOSSARY.md#attachment-and-control).
See the [overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md), and inherited [wire rules](README.md).

## Body, support and example

One [JSON](../TERMS.md#json) [frame](../TERMS.md#frame) with the sole
required field `request_id`, a [Counter](README.md#shared-types). There are
no optional fields, defaults or unknown members.

```json
{"request_id":"12"}
```

`0x3c` is the next unused [request](../TERMS.md#request) code after `0x3b`
Set annotations; it changes no existing code. Yield requires the selected
optional core [capability](../../../../GLOSSARY.md#sessions) `yield-v1`,
advertised in the existing [hello](../../../../GLOSSARY.md#sessions)
capability array and selected by [Open](request-open.md). Only a
monitor-mode Open selects it: in an interactive Open an optional `yield-v1`
is not selected, and a required one rejects the Open with
`unsupported_capability`. There is no new hello field, release-number
inference or extension negotiation. A session whose daemon does not
advertise `yield-v1` stays usable without it: a monitor then keeps the
control it has until another client takes it, as before this amendment.

## Acceptance, succession and response

Yield needs `yield-v1` and nothing else: no authority IDs, no control and no
[readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts). What it
does depends on what the connection is when the daemon reads it:

- **The [controller](../../../../GLOSSARY.md#attachment-and-control).** Its
  input is no longer admitted, though what was accepted before
  [still reaches the command](request-input.md#when-the-controller-stops-controlling),
  and it receives the
  [release](../../../../GLOSSARY.md#restoration-and-presentation) of its
  [presentation](../../../../GLOSSARY.md#restoration-and-presentation) as
  [Display](event-display.md). Control is
  [handed back](../../../../GLOSSARY.md#attachment-and-control) to the most
  recently controlling remaining attachment, which receives
  [Control granted](event-control-granted.md) with reason `hand_back`. No
  passive monitor connection is
  [promoted](../../../../GLOSSARY.md#attachment-and-control). With no
  attachment left the session runs on with no controller, whether it is an
  [ordinary session](../../../../GLOSSARY.md#sessions) or a
  [kept session](../../../../GLOSSARY.md#sessions), and the hello `state`
  reports `detached`, zero attachments and `controlled: false`.
- **An attachment that does not control**, because another client took
  control from it. It stops being an attachment, and nothing changes for
  the controller.
- **A passive monitor connection.** An explicit no-op: nothing changes.

In the first two cases the connection is a passive monitor connection from
then on, and the newest registration. It still receives the core metadata of
the families it selected and the
[Command final](event-command-final.md). It receives no Display and holds
no authority, so a request that needs an attachment is `not_attached`. It
may take control again with [Acquire](request-acquire.md) or
[Retake](request-retake.md), and a later departure that is not a yield and
leaves no attachment may promote it.

Success [Response](response.md) result is
`{"kind":"yielded","changed":<bool>}`. `changed` is true when the connection
was an attachment and false for the no-op:

```json
{"request_id":"12","outcome":"ok","result":{"kind":"yielded","changed":true},"error":null}
```

Everything a Yield causes precedes its success: the release Display on this
connection and the other attachment's
[grant](../../../../GLOSSARY.md#attachment-and-control). No Display follows the success,
and no [Control revoked](event-control-revoked.md) is sent: the success ends
the [control period](../../../../GLOSSARY.md#attachment-and-control) this
connection held.

Success proves that the daemon no longer counts the connection as an
attachment. It does not prove that another client now controls the session,
or that the command has read the input accepted before. A yield never
resizes the session, and sends the command nothing of its own but the end
marker of an application paste it cuts short.

The [leave policy](../../../../GLOSSARY.md#attachment-and-control) treats a
yield as a deliberate departure, so a yield never ends a session. A passive
monitor connection's later loss ends nothing either: an ordinary session
whose only monitor yielded it, and was then lost, keeps running.

## Rejection and failure

A Yield whose Open did not select `yield-v1` is rejected, and so is one on a
connection that opened nothing, a standalone [Kill](request-kill.md)'s
included:

```json
{"request_id":"12","outcome":"rejected","result":null,"error":{"code":"unsupported_capability","message":"yield-v1 was not selected"}}
```

During committed termination Yield is `session_terminating`: the attachment
stays one, and its control ends with the session. Each rejection has no
effects, and the stream goes on. Wrong types or members, malformed framing
or IDs and the wrong direction are [fatal](README.md#framing-and-validation).
A lost response leaves the outcome
[indeterminate](../TERMS.md#indeterminate-outcome); Yield is never replayed.

Yield needs no new control period, so it is never `resource_limit`. Once the
session has issued its last control period, a yielding controller hands
control back to nobody and the remaining attachments are failed, as
[Control granted](event-control-granted.md#implemented-behavior) describes
for any controller's departure.

## What Yield does not promise

Yield is how a monitor gives a session up; it reserves nothing. Any client
that can connect to the session daemon may take control with Acquire at any
time, before or after a yield. Who may connect is unchanged: the
[transport rules](README.md#transport-and-startup) decide that.

Related: [Retake](request-retake.md), [Acquire](request-acquire.md),
[Leave](request-leave.md) and
[membership and succession](README.md#membership-and-succession).

## The last screen

If the session ends while nobody has controlled it since this connection
yielded its control, and the connection is still open, the session daemon
sends it the session's
[last screen](event-restoration-begin.md#last-screen) once, before its
Command final. While the session runs, the yielded connection receives none
of its output.
