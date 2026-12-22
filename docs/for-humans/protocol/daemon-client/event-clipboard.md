# Clipboard — `0x4e`

**Status: agreed and implemented
([#1273](https://github.com/jackgeek/climon2/issues/1273)), the
`clipboard-v1` amendment to revision 1 as
[ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)
rewrote it in place: no release spoke the earlier form
([#476](https://github.com/jackgeek/climon2/issues/476)), which sent each
copy by value.**
The [session daemon](../../../../GLOSSARY.md#sessions) holds the last
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) the command
made. This record tells a [client](../../../../GLOSSARY.md#sessions) that
selected `clipboard-v1` that the copy changed and how large it is, and
carries its [bytes](../TERMS.md#byte) only as the answer to a
[Pull clipboard](request-pull-clipboard.md). See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md), and inherited [wire rules](README.md).

## Binary body and examples

The body is binary, not [JSON](../TERMS.md#json). Its first byte is the
kind:

| Kind | Meaning | Bytes after the kind |
|---|---|---|
| `01` | Copied: the command made this copy, which the daemon now holds. | The copy number, then the copy's size in bytes: two unsigned 64-bit big-endian integers, neither zero. |
| `02` | Too large: the command wrote a copy larger than the session's limit. | The session's limit in bytes: one unsigned 64-bit big-endian integer, not zero. |
| `03` | Chunk: the next bytes of a pulled copy. | 1 to 65,535 copied bytes, exactly as decoded. |
| `04` | End: every byte of the pulled copy was sent. | None. |
| `05` | Held: the daemon already held this copy when the connection opened. | The copy number, then the copy's size, as for `01`. |

The copy number counts the session's copies from 1. A copied, a held and a
too-large record are **notices**: they never carry a copy's bytes. The copied
bytes are never text: a [NUL](../TERMS.md#nul) does not end them, and they
need not be valid [UTF-8](../TERMS.md#unicode-and-utf-8). No record has a
[request ID](../TERMS.md#request-id).

The session's third copy, five bytes long, as the command makes it:

```text
00 00 00 12 4e
01
00 00 00 00 00 00 00 03
00 00 00 00 00 00 00 05
```

The same copy, told to a connection that opens while the daemon holds it:

```text
00 00 00 12 4e
05
00 00 00 00 00 00 00 03
00 00 00 00 00 00 00 05
```

A write too large for a session whose limit is 1,048,576 bytes:

```text
00 00 00 0a 4e
02
00 00 00 00 00 10 00 00
```

The one chunk of a pulled copy of `Hello`, then its end:

```text
00 00 00 07 4e
03
48 65 6c 6c 6f
```

```text
00 00 00 02 4e
04
```

## What the daemon holds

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
  more `p` and nothing else) is not held. Every other selection is, an
  empty one (the default) included.
- An empty write (no `<data>`) and invalid base64 are dropped silently.
- A write whose data decodes to more bytes than the session's limit is too
  large. The daemon keeps the copy it held and sends the too-large notice.

Each write that is held replaces the copy before it and takes the next copy
number. The daemon holds the copy in memory only, never on disk, for as long
as the session lives: a copy ends with its session.

**The limit** is fixed when the session starts. `c2 exec` reads
`monitor.limits.payload.clipboard_kib`, in units of 1,024 bytes (1,024 by
default, 1 to 65,536), and gives it to the daemon it starts. Sessions can
have different limits, so the too-large notice states the limit of the
session that sent it.

The daemon holds a write whose body is up to the base64 length of the
largest copy and 4,096 bytes more, the room for `52;` and the selection,
across reads. A longer write is checked as it streams, without being held.
If its data stays valid base64 and its selection is not primary alone, it
is too large. Otherwise it is dropped silently. Every other control string
keeps the 4,096-byte bound. So a daemon holds about 2.4 times its limit: the
held copy and one write being read. While a pull of a copy that has since
been replaced is still being sent, it holds that copy too.

Every OSC 52 sequence, read or write, is stripped from the live output the
daemon sends to a [controller](../../../../GLOSSARY.md#attachment-and-control).
No setting lets one through.

## Order and guarantees

Requires selected `clipboard-v1`, which stands alone: it needs no other
optional family. Notices go to every connection that selected
`clipboard-v1`, whatever its control: passive, controlling in the background
or revoked. A connection that did not select it never receives a Clipboard.

- **A notice for each change.** A copied notice follows the
  [Display](event-display.md) of the output read with the write, in the
  order the command wrote the copies. A too-large notice does the same.
- **A notice on opening.** When the daemon holds a copy as a connection
  opens, a held notice for it follows the
  [Initial metadata](event-initial-metadata.md), after the
  [Annotations changed](event-annotations-changed.md) where that follows
  it. A client that opens later therefore knows that a copy is waiting. A
  daemon that holds none sends nothing. The two kinds let a client tell a
  copy that was already there from one made after it connected, which it
  could not tell from their order alone. A held notice is sent at no other
  time.
- **Chunks and the end** follow the Response to a Pull clipboard that named
  a copy, on that connection only. The chunks carry the copy's bytes in
  order, each chunk full but the last, and their lengths add up to the size
  the Response stated. They come from one snapshot taken when the request
  was served: a copy that changes during the pull finishes as the old one,
  and the new one has its own notice. Other records may pass between chunks.
  The daemon sends chunks as the connection takes them, so a pull never
  raises a frame limit or the output queue's bound.

A notice proves only that the command wrote a clipboard sequence. It does
not put anything on any clipboard, and neither does a pull. Only a
[monitor](../../../../GLOSSARY.md#sessions) writes a copy to its own host,
after the user runs its copy command
([clipboard write](../monitor-host/README.md)). The daemon logs each notice
and each pull with its size, never its bytes.

## Errors

A body is `invalid_record`, connection-fatal under
[shared validation](README.md#framing-and-validation), when it is empty, has
an unknown kind, is copied or held without exactly two nonzero integers, is
too large without exactly one, is a chunk with no bytes or more than 65,535, or is an
end with any bytes after the kind. A Clipboard on a connection that did not
select `clipboard-v1`, or before the Initial metadata, is invalid too, and
so is a chunk or an end that answers no Pull clipboard, a chunk past the
stated size, and an end before it.

## Related messages

- [Pull clipboard](request-pull-clipboard.md), which fetches the held copy.
- [Notification](event-notification.md), the other output the daemon
  interprets before filtering.
- The [native Clipboard record](../monitor-client/README.md), which the
  client library delivers for it.
