# Clipboard — `0x4e`

**Status: agreed and implemented** ([#476](https://github.com/jackgeek/climon2/issues/476)),
an amendment to revision 1 decided in
[#414](https://github.com/jackgeek/climon2/issues/414).
The [session daemon](../../../../GLOSSARY.md#sessions) reports one
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) the command
made, by value, to a [client](../../../../GLOSSARY.md#sessions) that selected
`clipboard-v1`. See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md), and inherited
[wire rules](README.md).

## Binary body and example

The body is binary, not [JSON](../TERMS.md#json). Its first
[byte](../TERMS.md#byte) is the kind:

| Kind | Meaning | Bytes after the kind |
|---|---|---|
| `01` | Copy | The copied bytes, 1 to 65,536 of them, exactly as decoded. |
| `02` | Too large | None. |

The copied bytes are never text: a [NUL](../TERMS.md#nul) does not end them,
and they need not be valid [UTF-8](../TERMS.md#unicode-and-utf-8). 65,536 is
a release constant, not a setting. There is no
[request ID](../TERMS.md#request-id), and the copy is never split across
frames.

A copy of `Hello`:

```text
00 00 00 07 4e
01
48 65 6c 6c 6f
```

Length 7 is one type byte, one kind byte and five copied bytes.

A write too large to offer:

```text
00 00 00 02 4e
02
```

## What the daemon reports

The command's output is read for [OSC](../TERMS.md#osc) 52 clipboard writes
before the live output policy filters it. A write is
`ESC ] 52 ; <selection> ; <data>`, ended by BEL or ST:

- `<data>` is base64, decoded by the rule the daemon uses for every base64
  it reads ([source normalization](README.md#source-normalization)): the
  standard alphabet, and padding that is optional but correct when present.
- `<data>` of `?` is a read: the session asks for the host's clipboard. A
  read is never reported and never answered. A session cannot read the
  user's clipboard.
- A write aimed only at the primary selection (a `<selection>` of one or
  more `p` and nothing else) is not reported. Every other selection is, an
  empty one (the default) included.
- An empty write (no `<data>`) and invalid base64 are dropped silently.
- A write whose data decodes to more than 65,536 bytes is reported as too
  large, with no content.

The daemon holds a write of up to 91,480 body bytes, the base64 of the
largest copy with room for `52;` and the selection, across reads. A longer
write is checked as it streams, without being held. If its data stays valid
base64 and its selection is not primary alone, it is reported as too large.
Otherwise it is dropped silently. Every other control string keeps the
4,096-byte bound.

Every OSC 52 sequence, read or write, is stripped from the live output the
daemon sends to a [controller](../../../../GLOSSARY.md#attachment-and-control),
unless the session was started with `client.clipboard` set to
`"passthrough"` (see [Passthrough](#passthrough)).

## Order and guarantees

Requires selected `clipboard-v1`, which stands alone: it needs no other
optional family. Each Clipboard follows the
[Display](event-display.md) of the output read with it, in the order the
command wrote the copies, after the [Initial metadata](event-initial-metadata.md).
It goes to every connection that selected `clipboard-v1`, whatever its
control: passive, controlling in the background or revoked. A connection
that did not select it never receives one.

Nothing is retained: a client that opens later does not learn earlier
copies. The daemon logs that a copy was offered, with its size, never its
bytes.

Receiving a Clipboard proves only that the command wrote a clipboard
sequence. It does not put anything on any clipboard. Only a
[monitor](../../../../GLOSSARY.md#sessions), after the user presses its
consent key, writes a copy to its own host
([clipboard write](../monitor-host/README.md)).

## Errors

A body that is empty, has an unknown kind, is a copy with no bytes or more
than 65,536, or is too large with any bytes after the kind, is
`invalid_record`, connection-fatal under
[shared validation](README.md#framing-and-validation). A Clipboard on a
connection that did not select `clipboard-v1`, or before the Initial
metadata, is invalid too.

## Passthrough

`client.clipboard` is a setting of the user's
[configuration](../../guide/configuration.md). `c2 exec` passes it to the
daemon when the session starts, and it stays fixed for the session's
lifetime: a later `c2 attach` follows the session's setting, not its own
configuration. Under `"passthrough"` the live output policy forwards each
held clipboard write to the controller exactly as the command wrote it,
primary selection included. Reads stay stripped, and a write too long to
hold is still dropped. Clipboard records are sent as under `"offer"`.

Writes pass only with live output: while a direct attach is drawn from the
daemon's copy of the screen (its host is smaller than the session), no
write reaches it.

## Related messages

- [Notification](event-notification.md), the other output the daemon
  interprets before filtering.
- The [native Clipboard record](../monitor-client/README.md), which the client
  library delivers for it.
