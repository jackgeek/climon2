# Yield

**Status: implemented by the
[client library](../../../../GLOSSARY.md#sessions)
([#1309](https://github.com/jackgeek/climon2/issues/1309)), part of the
`yield-v1` amendment
([ADR 0019](../../../adr/0019-control-follows-showing.md)). The
[monitor](../../../../GLOSSARY.md#sessions) submits it for a session of its
own machine that it stops showing
([#1310](https://github.com/jackgeek/climon2/issues/1310)). Its
declarations are in the [header](client-v1.h).**
The monitor tells its [client](../../../../GLOSSARY.md#sessions) to
[yield](../../../../GLOSSARY.md#attachment-and-control) a
[session](../../../../GLOSSARY.md#sessions) it stops
[showing](../../../../GLOSSARY.md#attachment-and-control): the connection
gives up its [attachment](../../../../GLOSSARY.md#attachment-and-control)
and any control, and stays open as a
[passive monitor connection](../../../../GLOSSARY.md#attachment-and-control).
Use the [overview](../README.md), [glossary](../../../../GLOSSARY.md) and
[terms](../TERMS.md).

## Schema and example

`CM1_YIELD` (14) uses `args.generation`, the nonzero current opened
[generation](../TERMS.md#connection-generation), as
[Take control](request-take-control.md) does. There is no
[control period](../../../../GLOSSARY.md#attachment-and-control) or
[restoration ID](../../../../GLOSSARY.md#protocol-and-plugin-concepts).

```c
cm1_request request = {0};
request.tag = CM1_YIELD;
request.request_id = 7;
request.args.generation = generation;
return api->submit(communication, &request);
```

See [values](README.md#shared-values) and
[mapping](README.md#requests-and-result-mapping).

## Admission, effect and result

`submit` checks the tag, the reserved field and the
[request ID](../TERMS.md#request-id), as for every request, and rejects
generation zero with `CM1_INVALID_ARGUMENT`. Like other commands, the
request then waits for the Initial metadata. A generation other than the
current one is `CM1_REJECTED` `stale_generation`, and an Open that did not
select `yield-v1` makes it `CM1_REJECTED` `unsupported_capability`. Either
way nothing is sent. A monitor-mode Open asks for `yield-v1` as an optional
family; the library offers it only to a daemon whose hello advertises it.

What a Yield does depends on what the connection is:

- **The [controller](../../../../GLOSSARY.md#attachment-and-control).** It
  receives the release of its presentation as
  [CM1_DISPLAY](event-display.md) records, under the authority it held,
  before the success. The success ends that control period: no
  [CM1_REVOKED](event-control.md) follows, and the period and restoration
  it held are no longer current. A restoration that had not completed is
  over too. Control is
  [handed back](../../../../GLOSSARY.md#attachment-and-control) to the most
  recently controlling remaining attachment, and nobody is
  [promoted](../../../../GLOSSARY.md#attachment-and-control).
- **An attachment that does not control.** It stops being an attachment.
- **A passive monitor connection.** Nothing changes.

Success is `CM1_OK` with `CM1_YIELDED` (15) and the `changed` result member:
1 when the connection was an attachment until then, 0 for the passive
no-op. Afterwards the instance still receives the metadata of the families
its Open selected, and may take control again with
[Take control](request-take-control.md) or [Retake](request-retake.md).

Success proves that the session daemon no longer counts the connection as
an attachment. It does not prove that another client now controls the
session. Local acceptance only queues the request; a lost Response is
[indeterminate](../TERMS.md#indeterminate-outcome) and never replayed.

See [wire Yield](../daemon-client/request-yield.md),
[Retake](request-retake.md) and
[ownership/errors](README.md#function-calls-and-ownership).

If the session ends while nobody has controlled it since this Yield, the
monitor receives its [last screen](event-last-screen.md) once, before
`CM1_FINAL`.
