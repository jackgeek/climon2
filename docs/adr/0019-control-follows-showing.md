# Control follows showing; yield and retake amend wire revision 1

A [monitor](../../GLOSSARY.md#sessions) used to keep control of every session it had ever controlled, in the background, until another client took it. The owner asked that a monitor, with a terminal interface or a web one, hold control only of a [shown session](../../GLOSSARY.md#attachment-and-control). We decided that a monitor [yields](../../GLOSSARY.md#attachment-and-control) a session it stops showing and [retakes](../../GLOSSARY.md#attachment-and-control) it when it is shown again, if nobody has controlled it since. Daemon wire revision 1 gains an optional capability family, `yield-v1`, with two requests: Yield and Retake. This reverses the agreed rule "switching away retains a client and its existing control" and amends the frozen wire as `focus-v1`, `break-v1` and `clipboard-v1` did: by an optional family, with the hello and every existing message unchanged. Decided on [#915](https://github.com/jackgeek/climon2/issues/915), following [#238](https://github.com/jackgeek/climon2/issues/238).

- **Yield** returns the connection to a passive monitor connection, so a monitor is an attachment only while it shows the session. Control is handed back to the most recently controlling remaining attachment and no successor is promoted. With no attachment left the session runs with no controller, whether ordinary or kept.
- **Retake** carries the control period the monitor last held. The session daemon grants it only if no control period has started since; otherwise it declines with no effect and the monitor shows the placeholder.
- Promotion is unchanged for every other departure. A monitor promoted for a session it is not showing yields at once, and that yield gives it nothing to retake.
- A monitor keeps today's behaviour with a session daemon that lacks `yield-v1`.
- The monitor-client interface and the monitor link carry both requests, the link under a new link capability (an amendment to link revision 1, [ADR 0010](0010-frozen-link-revisions-and-opening-exchange.md)). A relay yields each session it controls before leaving it when a link ends, and the hub monitor's retake after a reconnect is a Retake by period.

## Considered options

- **Leave, then register passively again.** Rejected, though it stays inside revision 1. A Leave promotes the newest successor, so two monitors that both look away promote each other without end, and a passive connection cannot learn that a client took control and left.
- **Report the latest control period to passive connections and compare before a plain Acquire.** Rejected. The comparison races with another client; only the session daemon can check and grant in one step.
- **Stop promoting successors.** Rejected. Promotion is what keeps an ordinary session alive when its last attachment is lost.

## Consequences

- An ordinary session whose only monitor yielded it and was then killed keeps running; before, it ended.
- A passive monitor connection still receives status, notifications, title and progress, so a monitor still raises toasts for a session it yielded.
- A web monitor waits 15 seconds after the last web view showing a session drops before yielding; a deliberate switch yields at once. Before an upgrade restart it yields everything at once and passes the remembered periods to the new process, never to disk.
- Stream opened's Controlled field stays in link revision 1 but no longer decides the retake after a reconnect.

## Amendment, 2026-12-22: the terminal monitor takes control of what it shows

The owner decided on [#1310](https://github.com/jackgeek/climon2/issues/1310): "if the user intends on viewing a session it should take control automatically", "there is only ever one user of climon2 so, yes take control", and, for a session the user did not choose, "take control automatically".

- Whenever the terminal monitor comes to show a session, it takes control of it at once with Take control, whoever controls it and whether or not anyone controlled it since the yield. The last takeover wins. This covers a session its user chooses, one the selection falls to because the row selected went away, the first session selected when the monitor starts, and the selected session once its client opens, whether it was still starting, could not be reached or lost its connection ([#1963](https://github.com/jackgeek/climon2/issues/1963)).
- Losing control to another client is never by itself a reason to take it back. The monitor that lost it shows the placeholder until its user acts or it comes to show a session anew, so two monitors showing one session settle.
- As a client opens, the terminal monitor does not take control in three cases ([#1963](https://github.com/jackgeek/climon2/issues/1963)). Another client took the session from this monitor, and the monitor itself dropped the client for an update over its memory limit: both hold however often the connection is lost since, until the user chooses the session again or takes control. The host is too small to show the session: the monitor takes control once there is room, since only then does it come to show it.
- The terminal monitor therefore sends no Retake. Yield, Retake and the session daemon's rule for granting a Retake stay in the protocol unchanged. The web view's rule from [#1137](https://github.com/jackgeek/climon2/issues/1137) is not changed by this: an explicit choice there is a Take control, and an automatic return is a Retake.
- Control of a session shown again before its Yield is answered is asked for only once that answer has come, and the session shows as Acquiring until then. Until the Yield takes effect the session daemon counts the monitor as the controller: it answers a controller's Take control with no grant and no restoration, and declines a Retake while anyone controls the session.
- After a reconnect the hub monitor takes control with Take control, and no longer asks whether the relay found the session with a controller, whether it controlled the session before, or whether the selection moved away and back meanwhile. Where this record says "the hub monitor's retake after a reconnect is a Retake by period", [#1312](https://github.com/jackgeek/climon2/issues/1312) settled it against this decision, below.

## Amendment, 2026-12-23: Yield and Retake across a monitor link

[#1312](https://github.com/jackgeek/climon2/issues/1312) built the link's part and settled the sentence left open above.

- Link revision 1 gains the link capability `yield-v1`. With it in use, a link carries Yield, Retake, their results and a yielded session's last screen. Every hub monitor and relay lists it. On a link without it in use, neither end sends them, the hub monitor does not ask for the `yield-v1` family for a remote session, and a remote session keeps its control in the background as before.
- The terminal monitor yields a remote session it stops showing, as it does a local one, and takes control of one it comes to show with Take control, also after a reconnect. It sends no Retake across a link either.
- Retake crosses the link for a holder that retakes: a web view returning to a remote session without its user choosing it sends a Retake by the control period it held, also after a reconnect, and the session daemon grants it only if no control period has started since.
- When a link with the capability ends, the relay yields each session it controls for the hub monitor before leaving it. A Yield promotes nobody, so no local monitor's passive connection takes the session, and where no local attachment is left no control period starts: a Retake after the reconnect can then be granted. A relay that is killed leaves and yields nothing.
- The relay decides nothing about either request. It submits each to the client library unchanged, so a Retake across a link is granted exactly where the session daemon would grant it to a local monitor.

## Amendment, 2026-12-24: a stream that falls behind is yielded too

The owner approved [#2127](https://github.com/jackgeek/climon2/issues/2127): a relay that leaves one stream because it fell behind first yields the session, if its client controls it, just as when a whole link ends.

- The rules are those of a link's end: only on a link with `yield-v1` in use, only for a client whose Open selected the family and that controls its session or awaits control, and with the same limit on the wait for the Yield's answer. Only that stream waits.
- From the moment a stream has fallen behind, the relay submits nothing more the hub monitor sends on it. A request already on its way could otherwise take control again after the Yield, and the Leave that follows would then promote a successor after all.
- The hub monitor's passive retry reopens the stream, and the terminal monitor takes control of the session it still shows with Take control, as after a reconnect. What a holder that retakes does then was changed the same day, below.
- A link that ends while a stream's Yield is unanswered asks for no second Yield.

## Amendment, 2026-12-24: a holder that retakes has a session back after its stream fell behind

The owner confirmed [#2139](https://github.com/jackgeek/climon2/issues/2139): a holder that retakes, such as a web view, takes back control by itself after its session's stream fell behind, by the rules that hold after a reconnect. Until then it took nothing back, and its view stayed without control until its user took it, though the relay had yielded the session so that nobody gained control by the leaving.

- Only a session the hub monitor controlled when the stream ended, that the holder showed and still shows, with no selection change in between.
- Once for each such end, as the session's new client opens. A stream that falls behind again is a new end.
- With a Retake for the control period held when the stream ended. The session daemon alone decides: it grants the Retake only if no control period has started since, so a monitor that took control in between keeps it, and the holder shows the placeholder until its user takes control.
- The hub monitor knows that a stream fell behind only from the reason its relay gives in Stream ended. It never infers it. Any other end of a client without a reconnect takes nothing back, as before.
- A stream whose link ended before its end was heard went with that link, and the rules after a reconnect hold for it.
- On a link without `yield-v1` in use no Retake can be sent, and the relay yielded nothing: the holder takes nothing back.
- The hub monitor gains no new request by this, and the relay still decides nothing. A relay can already have a hub monitor ask a Retake of a session on the relay's own machine by ending its link.
