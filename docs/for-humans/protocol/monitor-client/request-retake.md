# Retake

**Status: implemented by the
[client library](../../../../GLOSSARY.md#sessions)
([#1309](https://github.com/jackgeek/climon2/issues/1309)), part of the
`yield-v1` amendment
([ADR 0019](../../../adr/0019-control-follows-showing.md)). The
[monitor](../../../../GLOSSARY.md#sessions) submits it when its user returns
to a session of its own machine that it yielded
([#1310](https://github.com/jackgeek/climon2/issues/1310)). Its
declarations are in the [header](client-v1.h).**
A monitor that shows again a [session](../../../../GLOSSARY.md#sessions) it
[yielded](request-yield.md) asks its [client](../../../../GLOSSARY.md#sessions)
to [retake](../../../../GLOSSARY.md#attachment-and-control) control. The
session daemon grants it only if nobody has controlled the session since.
Use the [overview](../README.md), [glossary](../../../../GLOSSARY.md) and
[terms](../TERMS.md).

## Schema and example

`CM1_RETAKE` (15) uses `args.retake`, a `cm1_retake`:

| Field | Value |
|---|---|
| `generation` | The nonzero current opened [generation](../TERMS.md#connection-generation). |
| `period` | The nonzero [control period](../../../../GLOSSARY.md#attachment-and-control) the monitor last held: the period of the grant its Yield ended, on this connection or an earlier one. |

```c
cm1_request request = {0};
request.tag = CM1_RETAKE;
request.request_id = 8;
request.args.retake.generation = generation;
request.args.retake.period = period;
return api->submit(communication, &request);
```

See [values](README.md#shared-values) and
[mapping](README.md#requests-and-result-mapping).

## Admission and result

`submit` checks the tag, the reserved field and the
[request ID](../TERMS.md#request-id), as for every request, and rejects a
zero generation or period with `CM1_INVALID_ARGUMENT`. Like other commands,
the request then waits for the Initial metadata. A generation other than
the current one is `CM1_REJECTED` `stale_generation`, and an Open that did
not select `yield-v1` makes it `CM1_REJECTED` `unsupported_capability`.
Either way nothing is sent.

A Retake has two successful answers, both `CM1_OK`:

- **Granted** when the session has no
  [controller](../../../../GLOSSARY.md#attachment-and-control) and no
  control period has started since `period`. The instance first receives
  [CM1_GRANTED](event-control.md) with reason `CM1_RETAKE_CONTROL` (5), a
  new period, then [CM1_RESTORATION_BEGIN](event-restoration-start.md).
  The Response follows with `CM1_RETAKEN` (16) and the `authority` result
  member: `changed` 1 and the period and restoration ID now held. The
  restoration's Display records and
  [CM1_RESTORATION_COMPLETE](event-restoration-complete.md) follow. A grant
  is not [readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts).
- **Declined** otherwise: another client controlled the session since
  `period`, the session has a controller (this instance included), or
  `period` was never issued. The Response is `CM1_RETAKE_DECLINED` (17)
  with no active result member, and nothing else changes. A monitor then
  shows the placeholder, and its user takes control with
  [Take control](request-take-control.md).

Retake does not identify a client: the daemon compares the period alone,
so a monitor may retake on a new connection after a reconnect. It grants
nothing that Take control does not already grant to every client able to
connect. Local acceptance only queues the request; a lost Response is
[indeterminate](../TERMS.md#indeterminate-outcome) and never replayed.

See [wire Retake](../daemon-client/request-retake.md),
[Yield](request-yield.md) and
[ownership/errors](README.md#function-calls-and-ownership).
