# Input — `0x31`

**Status: agreed and implemented** ([#87](https://github.com/jackgeek/climon2/issues/87)), owned by [#67](https://github.com/jackgeek/climon2/issues/67).
The [client library](../../../../GLOSSARY.md#sessions) sends it ([#94](https://github.com/jackgeek/climon2/issues/94)); the [client executable](../../../../GLOSSARY.md#sessions)'s ordinary attach ([#101](https://github.com/jackgeek/climon2/issues/101)) and the
[monitor](../../../../GLOSSARY.md#sessions) ([#109](https://github.com/jackgeek/climon2/issues/109), [#111](https://github.com/jackgeek/climon2/issues/111)) use it.
The [client](../../../../GLOSSARY.md#sessions) sends actual user application
[bytes](../TERMS.md#byte) to the
[session daemon](../../../../GLOSSARY.md#sessions), only as current
[ready](../../../../GLOSSARY.md#protocol-and-plugin-concepts)
[controller](../../../../GLOSSARY.md#attachment-and-control).
See the [overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md), and inherited [wire rules](README.md).

## Binary body and example

The 24-byte header is three nonzero [big-endian](../TERMS.md#big-endian)
[unsigned 64-bit integers](../TERMS.md#unsigned-integer): [request ID](../TERMS.md#request-id),
[control period](../../../../GLOSSARY.md#attachment-and-control),
[restoration ID](../../../../GLOSSARY.md#protocol-and-plugin-concepts).
Nonempty application bytes follow unchanged, including [NUL](../TERMS.md#nul)
and invalid [UTF-8](../TERMS.md#unicode-and-utf-8).
This is not [JSON](../TERMS.md#json). Length includes type, header and [payload](../TERMS.md#payload); chunk within the
advertised [request](../TERMS.md#request) limit, with a separate request ID per chunk.

```text
00 00 00 1c 31
00 00 00 00 00 00 00 02
00 00 00 00 00 00 00 01
00 00 00 00 00 00 00 01
00 ff 41
```

Length 28 is one type + 24 header + 3 payload bytes. Request 2, period 1,
restoration 1 forwards the exact payload `00 ff 41`, not text.

## Acceptance and failures

Validate current [control period](../../../../GLOSSARY.md#attachment-and-control),
[restoration](../../../../GLOSSARY.md#restoration-and-presentation) and
[readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts).
Accept the full payload for forwarding or reject; never partially accept.
Success [Response](response.md) result is
`{"kind":"input_accepted","accepted_bytes":<positive u32>}`, equal to the full
payload size. It does not prove application consumption.
Accepted real user input clears pending/acknowledged
[attention](../../../../GLOSSARY.md#status-and-attention) under the
[status mechanics](../../behaviour/session-status.md#attention); terminal replies and
unmarked injected work are not core Input.

Stale authority, no [attachment](../../../../GLOSSARY.md#attachment-and-control)/
control/readiness, empty input, terminating
[session](../../../../GLOSSARY.md#sessions) and resource/[I/O](../TERMS.md#io) failure report explicit
[operational errors](README.md#errors-and-bounded-delivery).
Invalid [framing](../TERMS.md#frame)/header/IDs is fatal. A body shorter than the 24-byte header
is `invalid_record`, whatever bytes it holds. In a complete header, a zero
request ID is `invalid_request_id`, and a zero period or restoration ID with
a nonzero request ID is `invalid_record`.
Well-formed rejected requests consume
wire IDs; loss never permits automatic resending. There are no optional fields,
text conversion or defaults. Core [capability](../../../../GLOSSARY.md#sessions)
is required; bounds/policy #69
and [monitor](../../../../GLOSSARY.md#sessions) routing/application #63 remain separate.
Related: [Ready](request-ready.md), [Display](event-display.md).

The [#63 input contract](../terminal-integration.md#transparent-keyboard-and-exact-paste)
requires supported cursor/keypad encoding, exact paste payload with markers only
when application paste mode is on, and translated application-rectangle mouse
events. Monitor input additionally waits for coherent selected paint, excluding
modal [UI](../TERMS.md#ui)/stale/too-small targets, not nonmodal
[toast](../TERMS.md#toast) coverage. [Host](../../../../GLOSSARY.md#sessions) replies stay
monitor-local and application focus uses non-user [Focus](request-focus.md);
neither enters real-user Input or clears attention.
The monitor implements these input rules ([#109](https://github.com/jackgeek/climon2/issues/109), [#111](https://github.com/jackgeek/climon2/issues/111)).

## Implemented behavior

The [session daemon](../../../../GLOSSARY.md#sessions) applies the header
rules above as connection-fatal validation, whether Input is a connection's
first frame after [hello](../../../../GLOSSARY.md#sessions) or arrives on an
[attachment](../../../../GLOSSARY.md#attachment-and-control), whose loss is
then an unexpected departure. It accepts Input that passes
the [authority checks](README.md#implemented-authority-checks), which need
readiness: it comes from the ready controller under its current period and
restoration ID, or, while a controller that
[fell behind](README.md#falling-behind) is restored again, under the one
before. An empty payload is then `invalid_argument`. Every rejection
has no effects, and the stream goes on. An accepted payload is queued whole
for the command's terminal, after the Input and [Focus](request-focus.md)
reports accepted before it, in request order whatever the read boundaries;
the success reports its length. A payload that holds only focus reports
(`1b 5b 49` or `1b 5b 4f`) is still accepted and forwarded, but is not
user input: it changes no activity or attention, as
[Status changed](event-status-changed.md) describes. Payload bytes reach the application exactly,
including `00 ff 41`, NUL and invalid UTF-8, and a payload larger than one
frame is sent as several Input requests, each with its own request ID.

### When the controller stops controlling

Accepted input can still wait in the daemon, because the command has not read
what came before it. What happens to it depends on how the controller stops:

- **It leaves on purpose**, by [Leave](request-leave.md) or
  [Yield](request-yield.md). Its accepted input and Focus reports stay and
  are still written, in order, ahead of any input of the next controller
  ([#2251](https://github.com/jackgeek/climon2/issues/2251)). An
  application paste it left open is then closed with its end marker.
- **It loses control or its connection, or the session is being ended.** On
  a [revocation](../../../../GLOSSARY.md#attachment-and-control), an
  unexpected departure or a committed termination, its input and Focus
  reports not yet written are discarded, and an open application paste is
  closed with its end marker. Input that an earlier controller left on
  purpose stays, except that nothing is written to a command that was hung up.

Input left on purpose holds up a later controller for at most five seconds.
The time starts when that controller's own Input or Focus report is accepted
and has to wait behind it. After five seconds the daemon drops all that is
still unwritten of the input left on purpose, by whichever controllers, closes
a paste it leaves open, and goes on with the later controller's input. The
drop can cut one Input short. No message reports it. While no later
controller's input waits, there is no time limit.

The later controller is granted control, restored and shown output at once:
only its input waits. The success of an Input or of a departure never proves
that the command read the input.
