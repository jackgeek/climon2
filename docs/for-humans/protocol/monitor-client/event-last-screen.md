# Last screen

**Status: agreed and implemented**
([#1913](https://github.com/jackgeek/climon2/issues/1913)), with `yield-v1`
([ADR 0019](../../../adr/0019-control-follows-showing.md)).
The [client](../../../../GLOSSARY.md#sessions) delivers the last screen of a
[session](../../../../GLOSSARY.md#sessions) that ends while the
[monitor](../../../../GLOSSARY.md#sessions) has
[yielded](../../../../GLOSSARY.md#attachment-and-control) it. Use the
[overview](../README.md), [glossary](../../../../GLOSSARY.md) and
[terms](../TERMS.md).

## Schema and example

`CM1_LAST_SCREEN_BEGIN` / `data.restoration` has the layout of a
[Restoration start](event-restoration-start.md): a nonzero
[period](../../../../GLOSSARY.md#attachment-and-control) and
[restoration ID](../../../../GLOSSARY.md#protocol-and-plugin-concepts), and
the session's [geometry](../TERMS.md#geometry), scoped by record
[generation](../TERMS.md#connection-generation). See the
[header](client-v1.h).

```c
cm1_record example = {0};
example.tag = CM1_LAST_SCREEN_BEGIN;
example.generation = 1;
example.data.restoration = (cm1_restoration){2, 5, {80, 24}};
(void)example;
return (cm1_call){0};
```

## What follows it

Zero or more [Display](event-display.md) records and one
[Restoration completion](event-restoration-complete.md) follow, with the
same period and restoration ID. Together they hold the session's screen and
[retained history](../../../../GLOSSARY.md#restoration-and-presentation) for
a fresh terminal of exactly the geometry given, as a restoration's bytes do.
The session's `CM1_FINAL` comes after them.

## Who receives it, and when

The session daemon sends it once, as the command's result becomes final, to
the one connection that yielded control of the session last, and only while
nobody has controlled the session since. The
[wire record](../daemon-client/event-restoration-begin.md#last-screen) says
exactly who is owed it and when it is not sent. A monitor that is owed none
receives `CM1_FINAL` alone. While the session runs, a yielded connection
receives no Display.

## What it grants

Nothing. No `CM1_GRANTED` precedes it and the role holds no
control through it or after it: its period and
restoration ID name these records only. The monitor must not send Ready,
Input or any other request under them, and must not show the session as
controlled.

## What the client checks

The library accepts a last screen once for a role, only when the role's
Open selected `yield-v1` and the role holds no control. Its Display and its
completion must name it. Anything else is a protocol fault of the
connection: a last screen for a role in control, a second one, a Display
under its IDs once it is complete, or a `CM1_GRANTED` before it is complete.

## What the monitor does with it

The monitor builds a separate model from it and replaces its model whole at
the completion, as for a restoration, and sends no Ready. It shows the
result once `CM1_FINAL` arrives, read-only, as it shows any session that
ended. A last screen that is not complete when the connection ends is
dropped, and so is one that does not fit the monitor's memory limits: the
session then shows its outcome alone.
