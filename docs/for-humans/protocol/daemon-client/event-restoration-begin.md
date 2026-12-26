# Restoration begin — `0x48`

**Status: agreed and implemented** for interactive attachments
([#87](https://github.com/jackgeek/climon2/issues/87)) and, with canonical
serialization, for monitor-mode connections
([#89](https://github.com/jackgeek/climon2/issues/89)), owned by [#67](https://github.com/jackgeek/climon2/issues/67).
The [session daemon](../../../../GLOSSARY.md#sessions) begins a distinct
[restoration](../../../../GLOSSARY.md#restoration-and-presentation) for the
controlling [client](../../../../GLOSSARY.md#sessions).
See the [overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md), and inherited [wire rules](README.md).

## Body

One [JSON](../TERMS.md#json) [frame](../TERMS.md#frame), all fields required:
`period: Counter`, `restoration_id: Counter`, `geometry: Geometry`,
`last_screen: boolean`.

```json
{"period":"2","restoration_id":"3","geometry":{"cols":80,"rows":24},"last_screen":false}
```

## Order and guarantees

Core support is required. [Grant](event-control-granted.md) precedes initial
begin; a later restoration may occur in the same period, such as after resize.
New begin invalidates previous/incomplete
[readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts). Identities are not reused.
For monitor-mode connections geometry is the effective serialization size,
including passive [promotion](../../../../GLOSSARY.md#attachment-and-control)/background
grants, not the outer host, and a later restoration is not optional: every
change of the effective geometry is followed by a Restoration begin at that
geometry before any [Display](event-display.md) at it, so a monitor model is
never reflowed in place (developer decision on
[#76](https://github.com/jackgeek/climon2/issues/76), 2026-11-13). Build a new
model/history separately; completion/application replaces both transactionally,
never union/dedup. Partial/superseded models never become current. The
[terminal contract](../terminal-integration.md) retains a coherent transition
frame and permits old cache only through explicit stale inspection.
Zero or more matching [Display](event-display.md) chunks precede matching
[Restoration complete](event-restoration-complete.md).
An empty restoration has no Display frames. Metadata may interleave without
reordering terminal [bytes](../TERMS.md#byte).

Begin is not completion, applied readiness,
[viewing](../../../../GLOSSARY.md#status-and-attention) or
[attention](../../../../GLOSSARY.md#status-and-attention) acknowledgement.
Superseded restoration must not get fabricated successful completion.
[Revocation](../../../../GLOSSARY.md#attachment-and-control) invalidates authority
and prohibits later old-authority Display.
No [request ID](../TERMS.md#request-id)/defaults/unknown fields; invalid records follow
[fatal validation](README.md#framing-and-validation).
Required boundaries are preserved or explicitly fail the affected connection.
[#63](https://github.com/jackgeek/climon2/issues/63) owns rendering/application;
#69 transfer budgets/deadlines/exhaustion.

## Implemented behavior

The [session daemon](../../../../GLOSSARY.md#sessions) sends Restoration begin
right after each [Control granted](event-control-granted.md), and on its
own when a [controller](../../../../GLOSSARY.md#attachment-and-control)'s host changes before
[readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts): that
replacement restoration keeps the
[control period](../../../../GLOSSARY.md#attachment-and-control) and gets a new
[restoration ID](../../../../GLOSSARY.md#protocol-and-plugin-concepts), and
the superseded restoration gets no completion. A controller that
[fell behind](README.md#falling-behind) its live output is restored so too,
after readiness and usually at an unchanged geometry; requests it sent under
the restoration before stay valid until its next
[Ready](request-ready.md). The geometry is the session
geometry. For an interactive attachment the restoration bytes are those of
an ordinary attach, serialized for the attachment's host with
[Direct](../../../../GLOSSARY.md#restoration-and-presentation) or
[Derived presentation](../../../../GLOSSARY.md#restoration-and-presentation), and the
daemon takes their snapshot once any synchronized update ends.

For a monitor-mode connection, once its Acquire or a promotion made it an
attachment, every restoration has
[canonical presentation](../../../../GLOSSARY.md#restoration-and-presentation):
the session serialized at the session geometry for a fresh terminal of
exactly that size, whatever host size any client reported. It resets the
modes that history rows rely on, writes any
[truncation notice](../../../../GLOSSARY.md#restoration-and-presentation) and the
[retained history](../../../../GLOSSARY.md#restoration-and-presentation) from the top of the fresh screen, scrolls off exactly the
lines it wrote, then sets the screen, cursor, modes and title; no host
content is preserved. Parsed into a fresh model of that geometry, it leaves
exactly the session's retained history and screen. Its snapshot likewise
waits for any synchronized update to end. A host change that keeps the
session geometry keeps the
current restoration, before readiness too. Once the connection is ready, a
[Resize](request-resize.md) that changes the effective geometry is followed,
when it applies, by [Geometry](event-geometry.md) and at once by a replacement
Restoration begin at that geometry, within the same period, before any
Display at it; readiness then needs a new [Ready](request-ready.md).

## Last screen

With `last_screen: true` the record begins the **last screen** of a session
that is ending ([#1913](https://github.com/jackgeek/climon2/issues/1913)),
not a restoration that comes with control. `last_screen` is `false` on
every other Restoration begin.

- **What is sent.** The session's screen and
  [retained history](../../../../GLOSSARY.md#restoration-and-presentation),
  with [canonical presentation](../../../../GLOSSARY.md#restoration-and-presentation)
  at the session geometry: this record, zero or more
  [Display](event-display.md) chunks, then
  [Restoration complete](event-restoration-complete.md), all under the same
  authority IDs.
- **To whom.** One connection at most: the monitor-mode connection that
  [yielded](request-yield.md) control of the session last, while no
  [control period](../../../../GLOSSARY.md#attachment-and-control) has
  started since that yield and the connection is still open as a
  [passive monitor connection](../../../../GLOSSARY.md#attachment-and-control).
  A connection that never controlled the session receives none. Neither
  does one that yielded an attachment without control, nor one whose
  yielded session another client has controlled since, whether or not that
  control has ended too.
- **When.** Once, when the command's result becomes final, right before
  that connection's [Command final](event-command-final.md). All of its
  records are queued in one step, so the session daemon waits for no
  reader, and neither its end nor any other connection is delayed.
- **What it grants.** Nothing. No [Control granted](event-control-granted.md)
  precedes it. The connection stays passive: it is no attachment, holds no
  authority and may send no [Input](request-input.md). `period` is the
  control period the connection yielded and `restoration_id` is new, so the
  IDs name these records only. A [Ready](request-ready.md) under them is
  rejected as any request from a connection that is not attached.
- **Limits.** The last screen is not sent when, with what is already queued
  for the connection, it would pass 8 MiB, half the live queue limit; when
  a synchronized update is pending as the result becomes final; or when
  the session can issue no further restoration ID. The connection then
  receives its Command final alone.
- **While the session runs** a yielded connection receives no Display, as
  before.

A session that ends without a confirmed command result sends no last
screen.
