# A session's clipboard copy is held by the session daemon and pulled on demand

The [session daemon](../../GLOSSARY.md#sessions) used to send each [clipboard copy](../../GLOSSARY.md#status-and-attention) by value to every [monitor](../../GLOSSARY.md#sessions) connected at that moment, and each monitor held a session's last copy in memory. A monitor that connected later, or whose [monitor link](../../GLOSSARY.md#monitor-links) was down, never had it, and every monitor paid for every session's copy whether or not the user wanted it. We decided that the session daemon alone holds a session's last copy, in memory, for the session's life. Monitors are told only that the copy changed and how large it is, and a monitor fetches the bytes at the moment the user runs its copy command. The largest copy becomes a setting whose default is 1,048,576 bytes, up from a fixed 65,536. Decided on [#1263](https://github.com/jackgeek/climon2/issues/1263) (2026-12-17). It rewrites the `clipboard-v1` family of [daemon wire revision 1](../for-humans/protocol/daemon-client/README.md) in place: no release ever spoke it.

## What was decided

- **One holder.** The session daemon holds the last copy and nothing else does. A monitor, a [relay](../../GLOSSARY.md#monitor-links) and the web monitor keep a copy's bytes only between receiving them and handing them on, then free them.
- **A notice, never the bytes.** Each copy raises a notice that carries its size and a copy number, a counter that starts at 1 for each session. The notice goes to every connection that selected `clipboard-v1`, whatever its control, and follows the Initial metadata whenever a copy is held, so a monitor that connects later knows one is waiting.
- **Toasts.** A monitor shows a toast when it learns a copy number newer than the one it knew. It shows none for a copy already there on its first connection to a session. A copy made while a connection or a link was down therefore shows a toast on reconnecting.
- **The pull.** Any connection that selected `clipboard-v1` may pull, a passive monitor connection included. The answer names the copy number and size, then carries the bytes in chunks no larger than a Display's, then an end record, all from one snapshot taken at the request. One pull is in flight for each connection. The same request and records cross a monitor link under the session stream's credit.
- **Consent is unchanged.** The copy command is the only act that writes the user's clipboard, and nothing is pulled ahead of it. A session still cannot read the user's clipboard.
- **The limit.** `monitor.limits.payload.clipboard_kib`, in units of 1,024 bytes, default 1024, range 1 to 65,536. `c2 exec` reads it as the largest copy the new session's daemon holds, fixed for the session's life. A monitor reads it at start as the largest copy it pulls. A monitor refuses a larger copy without asking for it.

## Considered options

- **Keep sending by value and raise the limit.** Rejected. Every monitor and every link would carry up to the whole limit for each copy of each session, and a monitor that was not connected would still never have it.
- **Have the daemon push its held copy to every monitor just before the command ends.** Rejected. It keeps a copy usable after its session ends, at the cost of the whole limit for each finished session in every monitor and across every link, wanted or not.
- **Name the family `clipboard-v2`.** Rejected. Nothing released ever spoke `clipboard-v1`, so there is no first version to stay compatible with.
- **A `c2` command that pulls without a monitor.** Left out. The pull makes it possible later; nothing here decides it.

## Consequences

- A copy lasts exactly as long as its session. The session daemon exits with its command, so a copy made by a command that copies and then exits can no longer be sent afterwards, where a monitor used to keep it. The copy command says that the copy went with the session.
- A monitor's memory no longer counts a held copy for each session. It counts room for one pulled copy and its encoding for the host, once, and `memory.total_bytes` must hold it.
- A session daemon holds up to about 2.4 times the limit: the held copy and one write being read. For a moment it holds one copy more, when a copy changes during a pull.
- Sessions can hold copies under different limits, so the too-large notice names the limit of the session that raised it.
- A monitor's write to its host terminal can now be longer than some terminals accept. The monitor cannot tell what the terminal did, and says so when the write is long ([findings](https://github.com/jackgeek/climon2/blob/research/web-monitor-clipboard-pull/docs/research/web-monitor-clipboard-pull.md)).
