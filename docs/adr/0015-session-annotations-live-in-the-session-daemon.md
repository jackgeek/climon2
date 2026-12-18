# Session annotations live in the session daemon, not in session metadata

A user can now give a [session](../../GLOSSARY.md#sessions) a name, a colour and a note: its [annotations](../../GLOSSARY.md#annotations). [ADR 0005](0005-frozen-session-metadata-core.md) left user naming deferred, because persisting a name would mean revisiting its write-once [session metadata](../../GLOSSARY.md#sessions). We decided that the [session daemon](../../GLOSSARY.md#sessions) holds the annotations in memory for the session's whole life and sends them, and every change, to each client that selects the optional `annotations-v1` family of [daemon wire revision 1](../for-humans/protocol/daemon-client/README.md). Session metadata stays write-once and gains no field. Decided on [#607](https://github.com/jackgeek/climon2/issues/607).

## Considered options

- **Rewrite session metadata when a user changes an annotation.** Rejected. Every release's `c2 list` reads every release's metadata, and ADR 0005 relies on only the owning daemon writing the file once. Rewrites would race readers in other releases, and dynamic state would start to live in a file that is frozen forever.
- **Keep annotations in each monitor.** Rejected. Two monitors would disagree, and annotations would vanish when the monitor that set them exits. The daemon already owns the title and status that every monitor shares.
- **A separate annotations file beside the metadata.** Rejected for now. It would bring a second cross-release file format to freeze before anything needs annotations to outlive the daemon.

## Consequences

- Annotations last exactly as long as the session's daemon: they survive monitors coming and going, and end with the session.
- A daemon without `annotations-v1`, or a connection that did not select it, reports annotations unavailable, and a client shows them read-only.
- A session can start with annotations ([#600](https://github.com/jackgeek/climon2/issues/600)). `c2 exec` hands them to the new daemon in its environment, and the daemon removes them from there before it starts the command. They are part of creation, so a session that cannot have them does not start. They are not daemon arguments, which other users of the machine can read for as long as the session runs, and not a Set annotations after creation, which could fail with the command already running.
- `c2 list` shows names without a version-matched client: the hello reply carries the current annotations as an optional field, the growth [ADR 0001](0001-version-matched-client-and-frozen-hello.md) allows. It does not read them from session metadata, which still holds none.
- When sessions persist across reboots, which is not yet designed, the annotations must be persisted to disk with them. That design decides where, within the limits ADR 0005 sets.
- A [monitor link](../../GLOSSARY.md#monitor-links) carries annotations as ordinary session-stream records of link revision 1: the relay forwards them unchanged, and the hub monitor reads and edits a remote session's annotations as it does a local one's, checking every value again ([#616](https://github.com/jackgeek/climon2/issues/616), [link protocol](../for-humans/protocol/monitor-link/README.md#capabilities)).
