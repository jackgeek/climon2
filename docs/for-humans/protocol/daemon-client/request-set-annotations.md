# Set annotations — `0x3b`

**Status: implemented**
([#607](https://github.com/jackgeek/climon2/issues/607),
[#850](https://github.com/jackgeek/climon2/issues/850)), an additive
amendment to wire revision 1 like [Focus](request-focus.md) and
[Break](request-break.md). Every session daemon serves it, and the client
library sends it.
The [client](../../../../GLOSSARY.md#sessions) asks the
[session daemon](../../../../GLOSSARY.md#sessions) to change the session's
[annotations](../../../../GLOSSARY.md#annotations): its name, colour and note.
See the [overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md), and inherited [wire rules](README.md).
The daemon holds annotations for the session's life, never in
[session metadata](../../../../GLOSSARY.md#sessions)
([ADR 0015](../../../adr/0015-session-annotations-live-in-the-session-daemon.md)).

## Body

One bounded [UTF-8](../TERMS.md#unicode-and-utf-8) [JSON](../TERMS.md#json)
[frame](../TERMS.md#frame). `request_id` is required. `name`, `color` and
`note` are each optional, and the request names at least one of them:

| Field | Type/value |
|---|---|
| `request_id` | [Counter](README.md#shared-types), strictly increasing on this connection. |
| `name` | Optional. A string, or null to clear. |
| `color` | Optional. A colour token, or null to clear. |
| `note` | Optional. A string, or null to clear. |

These three are the only optional members in revision 1. Every other
[shared rule](README.md#framing-and-validation) still holds: no unknown or
duplicate members, and a member of the wrong JSON type is connection-fatal.

A field present in the request replaces that field. A field left out is
untouched. Null clears the field. An empty `name` or `note` clears it too: the
daemon stores and reports it as null, so each field has exactly one unset
form. An empty `color` is not a token and is rejected.

A session may already have annotations before any request: those
[`c2 exec`](../../guide/commands.md#naming-a-session) was given, checked by
the same rules ([#600](https://github.com/jackgeek/climon2/issues/600)).

```json
{"request_id":"12","name":"api server","color":"cyan"}
```

This names the session and colours it, and leaves its note alone. The next
request clears the colour and writes a two-line note:

```json
{"request_id":"13","color":null,"note":"Deploys from main.\nAsk Sam before killing it."}
```

## Values

The daemon checks every field the request names. It never clamps, truncates,
trims or rewrites a value to make it fit:

- **Name.** 1 to 64 [Unicode scalar values](../TERMS.md#unicode-scalar-value),
  none of them a control character: no [C0](../TERMS.md#c0) character, no
  [C1 or DEL](../TERMS.md#c1-and-del). A name is therefore one line, at most
  256 UTF-8 [bytes](../TERMS.md#byte).
- **Note.** 1 to 4,096 UTF-8 bytes. Line feed (U+000A) and tab (U+0009) are
  allowed. Carriage return (U+000D) and every other control character are
  rejected. A client converts each carriage return and line feed pair to a
  line feed before sending.
- **Colour.** One of the sixteen tokens `black`, `red`, `green`, `yellow`,
  `blue`, `magenta`, `cyan`, `white`, `bright-black`, `bright-red`,
  `bright-green`, `bright-yellow`, `bright-blue`, `bright-magenta`,
  `bright-cyan` and `bright-white`.

The request is atomic: if any field it names is invalid, nothing changes.

## Support and authority

`0x3b` is the next unused [request](../TERMS.md#request) code after `0x3a`
Break; it changes no existing code. Set annotations requires the optional
core [capability](../../../../GLOSSARY.md#sessions) `annotations-v1`,
advertised in the existing [hello](../../../../GLOSSARY.md#sessions)
capability array and selected by [Open](request-open.md). The family depends
on no other family. It needs no hello field of its own, release-number
inference or extension negotiation; the hello reply's
[`annotations`](hello-reply.md#optional-fields) is only a snapshot for readers
that open nothing. A session whose daemon lacks `annotations-v1` stays
usable; its annotations are only unavailable.

Any connection whose Open selected `annotations-v1` may send it:
[passive monitor connections](../../../../GLOSSARY.md#attachment-and-control)
and [attachments](../../../../GLOSSARY.md#attachment-and-control), whether or
not they hold [control](../../../../GLOSSARY.md#attachment-and-control).
Annotations describe the session; they are not input to it. So, unlike Input,
Resize, Ready, Set viewing, Acknowledge, Focus and Break, the request carries
no [control period](../../../../GLOSSARY.md#attachment-and-control) or
[restoration ID](../../../../GLOSSARY.md#protocol-and-plugin-concepts) and
needs neither an attachment, control nor
[readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts).
When two connections change the same field, the request the daemon executes
last wins.

The daemon checks, in this order, and rejects the first unmet condition
without effects; the stream goes on:

1. The connection's Open selected `annotations-v1`, otherwise
   `unsupported_capability`. A standalone [Kill](request-kill.md)'s
   connection opened nothing, so it gets this too.
2. The connection has a role, otherwise `invalid_state`.
3. The session is not in committed termination, otherwise
   `session_terminating`.
4. The request names at least one field, and every field it names is valid,
   otherwise `invalid_argument`.

## Response and event

Success [Response](response.md) result is
`{"kind":"annotations","changed":<bool>}`. `changed` is true when at least one
field's stored value changed. Changes are by value: a request that sets every
field it names to the value already stored is a success with `changed:false`.

```json
{"request_id":"12","outcome":"ok","result":{"kind":"annotations","changed":true},"error":null}
```

When the request changes a stored value, the daemon sends one
[Annotations changed](event-annotations-changed.md) with the whole current
annotations to every connection that selected `annotations-v1`, this one
included, and then this Response with `changed:true`. On the sender's
connection the event precedes the Response, as the
[shared ordering rule](README.md#ordering-and-authority) requires of every
immediate causal change. A success with `changed:false` sends no event. A
rejection sends no event.

An invalid value is rejected, never stored:

```json
{"request_id":"14","outcome":"rejected","result":null,"error":{"code":"invalid_argument","message":"color is not a colour token"}}
```

The Response proves the daemon stored the values. It does not prove that any
other monitor has shown them. Well-formed rejected requests consume their
wire IDs. A lost Response leaves the outcome
[indeterminate](../TERMS.md#indeterminate-outcome); a client does not resend
the request on another connection after a loss.

## Privacy and bounds

The daemon never logs annotation values, as it never logs titles. Error
messages name the field, never its value. The largest request body is well
under the advertised request frame limit; the bounds are in
[operational limits](../../behaviour/monitor/operational-limits.md#annotations).

Related: [Annotations changed](event-annotations-changed.md),
[Initial metadata](event-initial-metadata.md), and the
[native request](../monitor-client/request-set-annotations.md).
