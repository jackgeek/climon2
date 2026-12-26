# A client that falls behind is restored, not dropped

The [session daemon](../../GLOSSARY.md#sessions) used to end the connection of a client that left more than 16 MiB of a session's output unread. The keys typed into such a client were lost with it, and an interrupt key pressed to stop a flood is exactly the key that has to arrive. An ordinary session whose only client fell behind ended altogether. The daemon now skips the output the client did not read and restores the session for it again, on the same connection and in the same [control period](../../GLOSSARY.md#attachment-and-control), as it does after a resize. Owner decision on [#2114](https://github.com/jackgeek/climon2/issues/2114). It amends what [#90](https://github.com/jackgeek/climon2/issues/90) decided about output, which was that a client past the bound is lost.

## What was decided

- **Only output is skipped.** A screen can be drawn again from the daemon's own terminal, so output that comes too late has no value. Every other record, such as a title, a status, an answer or the command's result, is still delivered whole and in order.
- **When a client is behind.** Its live output queued and waiting would pass 16 MiB. From then on its output is skipped. What was queued before stays and is delivered.
- **When it is restored.** Once less than 1 MiB is left queued for it, and it has confirmed [Ready](../for-humans/protocol/daemon-client/request-ready.md) for the restoration before. A client that reads therefore sees each restoration whole before the next begins, however long the session floods: it always makes progress, and it asks the daemon for one snapshot at a time.
- **Input goes on.** Until the client confirms the new restoration, the daemon accepts its input under the restoration it was ready under or any since. The client can know nothing newer. Each key reaches the program once.
- **Memory stays bounded.** One connection holds at most 16 MiB of output and 16 MiB of other records. A client whose unread records alone would pass their 16 MiB still loses its connection, because none of them may be skipped.
- **A client that stops reading is still lost** after five seconds without progress, and one that never confirms its restoration is lost at the restoration deadline. Neither limit changed.
- **The monitor says what it cannot know.** When a connection ends with typed input unanswered, the monitor library tells its consumer that the input may not have arrived. It never sends the input again, because it may have arrived.

## Considered options

- **Keep ending the connection, and only tell the user that keys were lost:** rejected. The key the user needs most still does not arrive.
- **Send the lost keys again after reconnecting:** rejected. A key that did arrive would reach the program twice.
- **Raise the 16 MiB:** rejected. A flood passes any bound.
- **Stop reading the command's output until the client caught up:** rejected. One slow client would hold up the command and every other client.
- **Drop the output already queued as well:** rejected. A frame may be half written, and the client reads at most 16 MiB before it is restored.
- **Restore as soon as the queue has room, without waiting for Ready:** rejected. Under a flood without end, each restoration could be replaced before the client had shown it.

## Consequences

- A client that was behind does not receive the output it missed. Its restoration carries the [retained history](../../GLOSSARY.md#restoration-and-presentation), as after a resize.
- A paste that is still arriving when the session is restored is cut, as a resize cuts it. The monitor library now tells its consumer so.
- A restoration may now begin at the same geometry as the one before it, and after Ready with no resize. `c2 attach` treats it as a redraw and goes on typing.
- The relay needs no change: it forwards the new restoration as any other. It still ends a stream that it could not send for three quarters of `deadlines.delivery_stall_ms`.
