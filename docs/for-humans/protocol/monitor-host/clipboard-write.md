# Write a copy to the host's clipboard

**Agreed** in [#414](https://github.com/jackgeek/climon2/issues/414),
**implemented** by the monitor ([#476](https://github.com/jackgeek/climon2/issues/476)).
Text selection copies are **agreed** in
[#1455](https://github.com/jackgeek/climon2/issues/1455) (resolution
[#1298](https://github.com/jackgeek/climon2/issues/1298)), **not
implemented**.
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

A session's copy holds 1 to 65,536 bytes, and a text selection's copy at
most 65,536 bytes of UTF-8 text, so the write is at most 87,392 bytes.

## When

A write happens only on one of these user actions. No setting writes
anything without one.

### A session's clipboard copy

When the user presses the prefix then `c`, and the active session holds
a copy. No setting writes a copy without the key. The active session is the
session list's highlighted row while the list is open, and otherwise the
selected session. The key works whether or not the list, the key
introduction or the Delete confirmation is open. Each press writes once, so
two presses write twice. With no copy held, nothing is written. Afterwards
the monitor shows `Sent to your terminal's clipboard` for a moment, outside
the toast queue.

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
host's clipboard changed; some terminals need clipboard writes switched on
(see the [terminals guide](../../guide/terminals.md)). A session's copied
text is never drawn, logged or kept in history. A text selection's copy is
what the user already sees; it is never logged or kept after the write.
