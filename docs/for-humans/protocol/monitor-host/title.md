# Set the host's title

**Agreed** in [#1455](https://github.com/jackgeek/climon2/issues/1455)
(resolution [#1303](https://github.com/jackgeek/climon2/issues/1303)),
**implemented** by the monitor
([#1504](https://github.com/jackgeek/climon2/issues/1504)).
The [monitor](../../../../GLOSSARY.md#sessions) sets its
[host](../../../../GLOSSARY.md#sessions)'s window title to its own fixed
title with a count of the sessions that need
[attention](../../../../GLOSSARY.md#status-and-attention), so that the user
can see attention from the window list. It saves the host's title when it
starts and restores it when it exits. Use the
[shared host contract](../README.md#monitor-to-host-status-and-bell), the
[chrome specification](../../behaviour/monitor/chrome.md#the-hosts-title),
the [domain glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

The title is separate from the [OSC](../TERMS.md#osc) 7501
[status reports](report-attention.md): it carries the same count as text for
the user, and a host may show both, either or neither.

## The title

The monitor writes the title as one OSC 2 sequence:
`ESC ] 2 ;`, the title in [UTF-8](../TERMS.md#unicode-and-utf-8), then
[BEL](../TERMS.md#bel).

| Count | Title |
|---|---|
| n sessions need attention, n at least 1 | `🔗 climon2 (n)` |
| None | `🔗 climon2` |

`🔗` is U+1F517, the bytes `F0 9F 94 97`. One space follows it and one
precedes `(`. n is written in decimal ASCII digits, with no leading zero and
no upper limit.

The count is [host attention](../../../../GLOSSARY.md#status-and-attention),
counted as the [attention report](report-attention.md) decides it: every
connected session the monitor shows, local and remote, whose status is
`Needs attention`. Acknowledged, final and disconnected sessions do not count.
The sessions search, chrome, a
[text selection](../../../../GLOSSARY.md#restoration-and-presentation),
toasts and the bell do not change it.

With two sessions needing attention:

```rust
b"\x1b]2;\xf0\x9f\x94\x97 climon2 (2)\x07"
```

With none:

```rust
b"\x1b]2;\xf0\x9f\x94\x97 climon2\x07"
```

## The title stack

Many hosts keep a [title stack](../TERMS.md#title-stack): the push saves the
host's titles and the pop restores the title the host had before.

```rust
b"\x1b[22;0t" // push, at start
b"\x1b[23;0t" // pop, at orderly exit
```

## When

1. While it sets up the host terminal, the monitor pushes the host's title.
2. Once the host terminal is set up, it writes the title once.
3. After that, it writes the title only when the count changes. A redraw,
   resize, switch or toast writes nothing.
4. At orderly exit, as part of restoring the host and next to the
   [root clear](report-clear.md), it writes `🔗 climon2` without a count,
   then pops the title.

Each write is queued whole between frames, never inside one.

A host that has not yet taken what the monitor wrote before is not sent every
change of the count. Once it has taken that, the monitor writes only the
newest title, after the [attention report](report-attention.md) when that
changed too, and nothing when the count is the one the host last heard
([#1905](https://github.com/jackgeek/climon2/issues/1905)). So a host can miss
counts that came and went while it took no output, and what waits for it does
not grow with them.

## Guarantees and limits

- A session's own title never reaches the host. Titles a session's program
  sets are kept as labels inside the monitor and never written as OSC 2,
  OSC 0 or any other title sequence.
- The monitor never asks the host for its title and reads no reply.
- There is no setting, and the bell toggle does not affect the title.
- A host without a title stack ignores the push and the pop, so after exit it
  keeps `🔗 climon2`, the title written just before the pop. This is a stated
  limit, not a failure.
- A host may ignore OSC 2, or show the title only in some places. Writing it
  proves nothing about what the user sees.
- A monitor that fails after it saved the host's title but before its first
  attention report writes only the pop.
- A panic, crash, abort or uncatchable signal has no cleanup promise, so the
  pop may not be written. Broken output makes the pop best-effort, as for the
  [root clear](report-clear.md).
- No acknowledgement is expected, no session is acknowledged, and no daemon
  [FSM](../TERMS.md#fsm) changes.

See the [attention report](report-attention.md) and the [bell](bell.md).
