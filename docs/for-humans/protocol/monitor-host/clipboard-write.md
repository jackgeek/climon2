# Write a copy to the host's clipboard

**Agreed** in [#414](https://github.com/jackgeek/climon2/issues/414),
**implemented** by the monitor ([#476](https://github.com/jackgeek/climon2/issues/476)).
The [monitor](../../../../GLOSSARY.md#sessions) writes one
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) to its
[host](../../../../GLOSSARY.md#sessions)'s clipboard as one
[OSC](../TERMS.md#osc) 52 write. Use the
[shared host contract](../README.md#monitor-to-host-status-and-bell),
[domain glossary](../../../../GLOSSARY.md) and [technical terms](../TERMS.md).

## Bytes

`ESC ] 52 ; c ;`, the copy's bytes in standard base64 with padding, then
[BEL](../TERMS.md#bel). The selection is always `c`, the clipboard, whatever
selection the session wrote to. A copy of `Hello`:

```rust
b"\x1b]52;c;SGVsbG8=\x07"
```

The copy holds 1 to 65,536 bytes, so the write is at most 87,392 bytes.

## When

Under `client.clipboard` `"offer"`, the default, only when the user presses
the prefix then `c`, and the active session holds a copy. The active session
is the session list's highlighted row while the list is open, and otherwise
the selected session. The key works whether or not the list, the key
introduction or the Delete confirmation is open. Each press writes once, so
two presses write twice. With no copy held, nothing is written. Afterwards
the monitor shows `Sent to your terminal's clipboard` for a moment, outside
the toast queue.

Under `"passthrough"`, the monitor writes a copy as soon as its report
arrives, and only when its session is the selected one, on screen with the
session list closed. A copy from any other session is dropped, and prefix+c
writes nothing.

The write is queued whole between frames, never inside one.

## Guarantees

The monitor never asks the host anything: there is no clipboard read and no
detection of whether the host honours the write. Writing does not prove the
host's clipboard changed; some terminals need clipboard writes switched on
(see the [terminals guide](../../guide/terminals.md)). The copied text is
never drawn, logged or kept in history.
