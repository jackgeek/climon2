# Write a copy to the host's clipboard

**Agreed** in [#414](https://github.com/jackgeek/climon2/issues/414),
**implemented** by the monitor ([#476](https://github.com/jackgeek/climon2/issues/476))
and amended by
[ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)
([#1273](https://github.com/jackgeek/climon2/issues/1273)): the copy is
pulled from its session when the command runs, and may be far larger.
Text selection copies were agreed in
[#1455](https://github.com/jackgeek/climon2/issues/1455) (resolution
[#1298](https://github.com/jackgeek/climon2/issues/1298)) and are
**implemented** ([#1505](https://github.com/jackgeek/climon2/issues/1505),
[#1507](https://github.com/jackgeek/climon2/issues/1507),
[#1508](https://github.com/jackgeek/climon2/issues/1508)).
The [monitor](../../../../GLOSSARY.md#sessions) writes one
[clipboard copy](../../../../GLOSSARY.md#status-and-attention), or one
[text selection](../../../../GLOSSARY.md#restoration-and-presentation) the
user copies, to its
[host](../../../../GLOSSARY.md#sessions)'s clipboard as one
[OSC](../TERMS.md#osc) 52 write. Use the
[shared host contract](../README.md#monitor-to-host-status-and-bell),
[domain glossary](../../../../GLOSSARY.md) and [technical terms](../TERMS.md).

## Bytes

`ESC ] 52 ; c ;`, the copy's bytes in standard base64 with padding, then
[BEL](../TERMS.md#bel). The OSC 52 selection parameter is always `c`, the
clipboard, whatever selection the session wrote to. A copy of `Hello`:

```rust
b"\x1b]52;c;SGVsbG8=\x07"
```

A copy is always one write, whatever its size: the monitor never splits a
copy across several writes. A session's copy holds at least 1 byte and at
most the monitor's limit, `monitor.limits.payload.clipboard_kib`
([operational limits](../../behaviour/monitor/operational-limits.md#payloads-and-parser-state)).
At the default of 1,024 KiB the write is at most 1,398,112 bytes, and at
the setting's largest value, 65,536 KiB, about 89.5 million.

A text selection's copy is at most 65,536 bytes of UTF-8 text, so its write
is at most 87,392 bytes.

## When

A write happens only on one of these user actions. No setting writes
anything without one.

### A session's clipboard copy

When the user runs the copy command, and only once the monitor has
pulled the active session's whole copy from its
[session daemon](../../../../GLOSSARY.md#sessions). The active session is the
session list's highlighted row while the list is open, and otherwise the
selected session. Each run pulls the copy again and writes once, so two runs write twice.
The monitor keeps no copy between runs.

A run always says how it ended, as a notice outside the toast queue, and
never writes part of a copy:

| How the run ended | Notice | Written |
|---|---|---|
| The whole copy arrived | `Sent to your terminal's clipboard` | The copy. |
| The whole copy arrived, and its write is over 600,000 bytes | `Sent to your terminal's clipboard. Check it: some terminals cut or drop a copy this large` | The copy. |
| The monitor knows of no copy for the session, or its daemon holds none | `This session has no copy` | Nothing. |
| The session has ended | `The copy went with the session` | Nothing. |
| The session, or the link to its machine, cannot be reached | `Cannot reach the session` | Nothing. |
| The connection or the link dropped during the pull, or the copy ended short | `The copy did not arrive` | Nothing. |
| The copy is larger than this monitor's limit | `Copy too large for this monitor (<size>, limit <limit>)` | Nothing. |
| More bytes arrived than the size the pull's answer stated | `Copy too large: more arrived than its size` | Nothing. |

While a pull has been arriving for a second, the notice reads
`Fetching the copy…`. The monitor has room for one pull. A run for another
session abandons a pull that has not finished: its remaining bytes are
discarded and nothing of it is written. A second run for the same session
is served by the pull already arriving.

The 600,000 bytes are a release constant, counted over the whole write.
Beyond it some terminals are known to cut a copy short or drop it, as the
[terminals guide](../../guide/terminals.md) describes, and the monitor
cannot tell.

### A text selection

When the user right-clicks a text selection, or runs Copy selection, as the
[text selection specification](../../behaviour/monitor/text-selection.md#copying)
says. In [Snapshot mode](../../../../GLOSSARY.md#restoration-and-presentation),
a right-click or Copy selection with no text selection copies the whole
screen. Each copy writes once. The copy is the text as shown: no styles, a
concealed cell as a space, and nothing for characters that draw nothing. A
copy over 65,536 bytes writes nothing, and the monitor shows
`Selection too large to copy (over 64 KiB)`. Otherwise it shows
`Sent to your terminal's clipboard`, as above. Nothing is sent to the
session.

The write is queued whole between frames, never inside one.

## Guarantees

The monitor never asks the host anything: there is no clipboard read and no
detection of whether the host honours the write. Writing does not prove the
host's clipboard changed; some terminals need clipboard writes switched on,
and some limit their size (see the
[terminals guide](../../guide/terminals.md)). A session's copied text is never
drawn, logged or kept in history. A text selection's copy is what the user
already sees; it is never logged or kept after the write.
