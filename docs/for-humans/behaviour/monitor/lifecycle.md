# Monitor lifecycle, exit and failure

**Status: agreed specification, partly implemented (below).** This resolves
[Define monitor exit and failure behavior](https://github.com/jackgeek/climon2/issues/61)
within [the monitor planning map](https://github.com/jackgeek/climon2/issues/57).
It amends the earlier selector/history and session-management scope decisions.
Numerical deadlines, retry intervals and retention budgets are specified in
[operational limits](operational-limits.md); complete native
declarations are agreed in [revision 1](../../protocol/monitor-client/README.md).

Read the [domain glossary](../../../../GLOSSARY.md), [status mechanics](../session-status.md),
[selector](selector.md), [terminal contract](../../protocol/terminal-integration.md),
[embedding](../../protocol/library-embedding.md) and
[daemon wire](../../protocol/daemon-client/README.md) together with this document.

**Implemented with packaged evidence:** the empty
[monitor](../../../../GLOSSARY.md#sessions) of [#74](https://github.com/jackgeek/climon2/issues/74),
and kept-session creation and lifetime of [#78](https://github.com/jackgeek/climon2/issues/78),
specified [below](#kept-session-creation-and-existing-cli-kill), and
[selector Delete](#sessions-drawer-delete-terminate-and-remove) of
[#117](https://github.com/jackgeek/climon2/issues/117). The
[monitor and selection lifetime](#monitor-and-selection-lifetime) is
implemented with discovery and passive clients
([#106](https://github.com/jackgeek/climon2/issues/106)), selection
([#108](https://github.com/jackgeek/climon2/issues/108),
[#110](https://github.com/jackgeek/climon2/issues/110)), bounded history
([#119](https://github.com/jackgeek/climon2/issues/119)) and
resource-blocked rows ([#120](https://github.com/jackgeek/climon2/issues/120)),
and [history and passive recovery](#history-and-passive-recovery) by
[#116](https://github.com/jackgeek/climon2/issues/116) (see the
[monitor README](../../../../crates/climon2-monitor/README.md)). Not implemented: the
explicit coordinated monitor failure when required identities cannot be
retained.
[Coordinated shutdown](#coordinated-shutdown) and the [exit status](#exit-status)
are **implemented with packaged evidence** by
[#118](https://github.com/jackgeek/climon2/issues/118): one deadline that
includes settling accepted input (owner decision on #118), separate
evidence per instance, the `Exiting: waiting for N sessions` screen, the
root attention `clear` after host restoration and before any diagnostic
(once the monitor has started, #114),
nothing printed on a clean exit, and the bounded fail-stop; the
[monitor README](../../../../crates/climon2-monitor/README.md#exit-and-coordinated-shutdown-118)
documents the exit statuses. Keyboard Ctrl+C is not an exit.

## Monitor and selection lifetime

The monitor stays open when initial discovery finds no sessions, when all clients
are unavailable, and when every known command finishes. It shows an explicit
empty state or retained session rows and continues discovery until exit.

Connection loss, completion, control revocation and failed acquisition preserve
selected-session identity. Reordering preserves selection and selector highlight
identity. Never automatically acquire a different session or redirect queued
input because the chosen one fails. Partial eager-startup failure leaves the
affected row unavailable; successful clients remain usable.

Keep known completed/failed outcomes after closure. Otherwise show disconnected
with stale cached metadata, not a fabricated final outcome. Keep session identity
and metadata for this monitor run unless explicitly removed. Terminal models and
local scrollback are bounded by the operational-limits decision. Memory pressure
shortens captured history to its newest page, never completely erases that page
or silently evicts a live client. Sessions with no received cache say so
truthfully. Resource-blocked live rows remain visible and retry admission;
failure to retain required identities is an explicit coordinated monitor failure.
No persisted startup archive is implied.

## Control follows showing

**Implemented ([#1310](https://github.com/jackgeek/climon2/issues/1310))**
for the sessions of the monitor's own machine, as
[ADR 0019](../../../adr/0019-control-follows-showing.md) and
[Define how a monitor yields control of a session it no longer views](https://github.com/jackgeek/climon2/issues/915)
decided. This replaces the earlier rule that switching away retains control
in the background.

The selected session is the monitor's
[shown session](../../../../GLOSSARY.md#attachment-and-control). The monitor
controls only that one. The rules below apply where the session daemon
offers `yield-v1`; the last two paragraphs say what happens elsewhere.

**Leaving a session.** When another session is chosen, or the selection
falls away, the monitor
[yields](../../../../GLOSSARY.md#attachment-and-control) the session it
leaves, if its connection is an
[attachment](../../../../GLOSSARY.md#attachment-and-control): it controls
the session, or another client took its control and it stayed attached.
From that moment the monitor holds nothing of the session. It sends it no
input, resize, focus or viewing, and paints none of its content. It does
not wait for the Yield's answer to do so, because no
[revocation](../../../../GLOSSARY.md#attachment-and-control) follows a
Yield. The connection stays open and its row keeps its title, status and
toasts.

**Showing a session.** Whenever the monitor comes to show a session, it
takes control of it at once, from whoever has it, and the last takeover
wins. The owner decided this on 2026-12-22: "if the user intends on viewing
a session it should take control automatically", and "there is only ever one
user of climon2 so, yes take control". It holds whether or not this monitor
yielded the session, and whether or not another client controlled it since.
The monitor comes to show a session when:

- its user chooses it: Enter or a click on a row of the sessions list,
  including the row of the session already selected; the keys that switch
  to the next or the previous session; and the attention jump, which then
  acknowledges the session's attention once it is viewed;
- the row selected goes away, by a confirmed Delete or a forgotten relay,
  and the selection falls to another session;
- the monitor starts, and selects its first session;
- the client of the session selected opens, after it was starting, could not
  be reached or lost its connection
  ([taking control as a client opens](#taking-control-as-a-client-opens)).

Stepping past several sessions with the switch keys takes control of each
in turn, with no pause, and yields it again. A client that controlled one
of them loses its control and does not get it back by itself.

**Losing control is never a reason to take it back.** When another client
takes control of the session a monitor shows, that monitor shows the
[take control screen](../../../../GLOSSARY.md#attachment-and-control), saying the
session is viewed elsewhere, until its user presses the take-control key or
chooses the session again. So two monitors that show the same session
settle: the one whose user acted last controls it, and the other waits.

**A promotion.** A
[promotion](../../../../GLOSSARY.md#attachment-and-control) for the session
the monitor shows gives it control, which it keeps. One for a session it is
not showing is yielded at once.

**Retake is not used.** The terminal monitor sends no
[Retake](../../../../GLOSSARY.md#attachment-and-control), and remembers no
[control period](../../../../GLOSSARY.md#attachment-and-control). The
request and the session daemon's rule for it stay in the protocol for the
web monitor ([#1137](https://github.com/jackgeek/climon2/issues/1137)).

**Races.** Requests on one connection are served in the order sent, and
their records come back in the session daemon's order:

| Race | What it comes to |
|---|---|
| The session is left and chosen again before the Yield is answered. | The session shows as Acquiring at once. The Take control goes only once the Yield is answered, because until the Yield takes effect the session daemon counts the monitor as the controller, and a controller's Take control brings no restoration. A grant that arrives before the Yield's answer is one the Yield ends, so the monitor does not hold it. Leaving the session again, or the end of its command or connection, calls the Take control off. |
| Another client takes control after the Yield. | When the monitor next shows the session it takes control from that client. |
| Control is granted for a session not shown. | It is yielded at once: a promotion, and a grant that answers the user's own choice of that session but arrives after they chose another. |
| The connection or the session daemon ends in between. | The Yield ends with the connection. A session not shown stays as it is on its next connection, and choosing it takes control of it. |
| The session's command ends while it is yielded. | Its row shows the outcome, and the session shows its last screen (below). |
| The Yield finds no room among the requests awaiting answers. | It goes once an answer frees room. Until it is answered the monitor holds no grant for the session, and a Take control for it waits. |
| The Yield is refused for another reason. | The monitor logs it and holds nothing. The session daemon may still count the monitor as the controller until another client takes control. If the session was chosen again meanwhile, it shows the refusal and the take control screen. Whenever control of it is asked for next, a new Yield goes first. |

**Consequences.** A yielded session runs on with no controller. An
[ordinary session](../../../../GLOSSARY.md#sessions) whose only monitor
yielded it keeps running when that monitor exits or is killed.

**The last screen**
([#1913](https://github.com/jackgeek/climon2/issues/1913)). While a yielded
session runs, the monitor receives none of its output. When its command
ends, its session daemon sends the monitor the session's final screen and
history once, before the outcome, and the monitor shows it read-only, as it
shows any session that ended.

| Question | Answer |
|---|---|
| Who receives it? | Only the connection that yielded control of the session last, while nobody has controlled the session since, and while that connection is still open. |
| Who does not? | A monitor that never controlled the session. A monitor whose yielded session another client controlled afterwards, even if that client has gone too. A monitor that connected again after yielding: its new connection yielded nothing. |
| What does it grant? | Nothing: no control, no attachment and no input. The monitor answers it with no Ready and never shows the session as controlled. |
| When is it shown? | Once the outcome is known. A last screen cut short by the end of the connection is dropped. |
| What if it is too large? | A last screen over the session daemon's bound of 8 MiB for that connection, or over the monitor's memory limits, is not shown. The session then shows its outcome and no terminal content. |
| Can a monitor that reads slowly, or not at all, hold the session up? | No. The session daemon queues it in one step and waits for no reader, as for the outcome itself. |

A session whose monitor is owed no last screen shows its outcome and no
terminal content, as does a session that ends without a confirmed result.

**A session daemon without `yield-v1`.** The monitor sends neither request.
It keeps its control in the background until another client takes it, and
choosing the session again acquires it, as before.

**Remote sessions** are yielded as local ones are, and a remote session
that ends while yielded shows its last screen in the same way
([#1312](https://github.com/jackgeek/climon2/issues/1312)). Both need a
monitor link that carries the two requests, which every link between a hub
monitor and a relay of this release does
([link capabilities](../../protocol/monitor-link/README.md#capabilities)).
On a link that does not, a remote session keeps its control in the
background, as with a session daemon without `yield-v1`.
[Taking control as a client opens](#taking-control-as-a-client-opens)
applies to them as to local sessions.

## History and passive recovery

Disconnected sessions expose their retained terminal/history read-only, under
the read-only history tab. Missing cache says so truthfully, with exactly
`Reconnecting...` under it while an automatic passive attempt is scheduled or
running, or why recovery stopped. Completed and
failed sessions allow retained history without retry.

**The read-only history tab** (agreed in
[#1455](https://github.com/jackgeek/climon2/issues/1455), implemented by
[#1483](https://github.com/jackgeek/climon2/issues/1483)) is a tab over a
final, disconnected or link-lost session's retained history, which names its
status, what happens next (`Reconnecting...` during a scheduled or running
attempt, `Not reconnecting: <why>` once recovery stops) and
`read-only history`. [Chrome](chrome.md#read-only-history) gives its look and
its exact wording for each state. The line that marks discarded older history
is unchanged. The `Reconnecting...` wording of
[ADR 0007](../../../adr/0007-daemon-owned-virtual-terminal.md) now lives in
this tab.

A connected session controlled elsewhere shows the normal
[take control screen](../../../../GLOSSARY.md#attachment-and-control), not its
revoked cached terminal. There is no separate revoked-cache inspection route.
This removes the earlier planned requirement for such a route. No prefix+h,
prefix+r or additional history/retry binding is added. Wherever the
take control screen is not shown, Take control is unavailable with the reason `Only on the take control screen`.

Selector Enter retains its agreed behavior: acquire a connected nonfinal session,
or explicitly open disconnected/final retained history read-only. Read-only
inspection sends no application input, acquisition or acknowledgement.

A key meant for the session that goes nowhere flashes the reason already on
screen, as [dropped keys](keys.md#dropped-keys) describes
([#1503](https://github.com/jackgeek/climon2/issues/1503)). That holds on the take control screen
(the take-control key included, where it cannot act), over read-only history,
on a session not yet connected and on a host too small. The key is still
thrown away.

[Snapshot mode](text-selection.md#snapshot-mode) ends when the session it shows ends or loses its link, as it
does on a switch of session or a resize.

Use automatic exponential backoff for uncertain transport loss, recoverable
startup failures (including a missing library), and safely contained worker
panics. A repaired installation can recover automatically. Confirmed permanent
protocol/interface rejection and invalid configuration remain explicit errors
and stop automatic retries; definitive completion also stops retry. So does
missing session metadata: its daemon removes the metadata only once the session
is over, so the client library ends the client with `metadata_gone` and no
retry, and its row says the session no longer exists
([#293](https://github.com/jackgeek/climon2/issues/293),
[#985](https://github.com/jackgeek/climon2/issues/985)). Metadata that exists
but cannot be read proves nothing and keeps the passive retry. Numerical
initial delay, cap and any jitter belong to operational limits.

Each fresh client attempt waits for the preceding instance's deliveries, handles,
workers and client thread to finish cleanup and join. Never overlap replacement
instances while old code may still run. Cleanup that cannot be proven complete
uses the fail-stop policy below, not another retry. Every successfully opened
library handle remains loaded until process exit, including later-rejected ones.

Recovery is passive: refresh metadata and reconcile retained state, but never
replay indeterminate requests/input. The one exception is
[taking control as a client opens](#taking-control-as-a-client-opens),
for the session the monitor has selected. A session the monitor
yielded is taken again when the monitor next shows it
([control follows showing](#control-follows-showing)).
Remove the
reconnection overlay (with #1455, the read-only history tab) after
reconnect; a selected non-controller shows its connected take control
screen until explicit acquisition. Daemon-initiated passive
succession remains valid under the agreed wire rules, not a monitor takeover
request. Control, current restoration and readiness still gate live input.

Stop initiating retry during shutdown or a confirmed pending termination/removal.
Recovery needed to learn an indeterminate Kill's outcome remains passive and
must never replay Kill.

## Remote sessions and link loss

**Implemented ([#504](https://github.com/jackgeek/climon2/issues/504))**
for the [hub monitor](../../../../GLOSSARY.md#monitor-links), as
[Define what a lost monitor link means for sessions the hub monitor controls](https://github.com/jackgeek/climon2/issues/198)
and
[Define keepalive, dead-link detection and redial backoff for monitor links](https://github.com/jackgeek/climon2/issues/477)
decided. The [monitor links](../monitor-link/README.md) specifications hold
the rest.

A hub monitor reaches each
[remote session](../../../../GLOSSARY.md#monitor-links) through its
monitor link to a [relay](../../../../GLOSSARY.md#monitor-links). Each end of
a link sends a keepalive after 5 seconds of sending nothing and declares the
link lost after 15 seconds of receiving nothing it can authenticate; neither
number is a setting.

When a link ends, however it ends, the relay leaves every session it holds
for the hub monitor at once, so no session ends because a link ended and
control passes by the existing succession: to a local attachment, else to
a local monitor's passive connection, else the session runs detached. A
relay that is killed outright leaves nothing, so an ordinary session whose
only participant it was ends, as it does when a monitor is killed.

Where the link carried Yield and Retake, the relay first yields each session
it controls for the hub monitor, and then leaves it
([#1312](https://github.com/jackgeek/climon2/issues/1312)). Control then
goes back to the local attachment that had it last, if one remains. No local
monitor's passive connection is promoted, so with no attachment the session
runs with no controller and no new control period starts: a monitor that
retakes it after the reconnect can be granted. The relay waits for a
Yield's answer no longer than `deadlines.operation_ms` of `relay.limits`
before it leaves anyway.

The relay does the same when it leaves a single session because that
session's stream fell behind, while the link carries on
([#2127](https://github.com/jackgeek/climon2/issues/2127)). It yields the
session first if it controls it for the hub monitor, by the same rules,
and no other session of the link waits for that. The hub monitor then
opens the session again by itself, as it does after any recoverable end.

On the hub monitor, every remote session of that relay becomes Disconnected
and keeps its retained history read-only, under the
[read-only history tab](#history-and-passive-recovery):
`Link lost · Reconnecting... · read-only history` while the relay is
redialled, or the reason once the ending is final.
Input typed during the gap is discarded, and a Kill in flight is never
replayed: its outcome is learned passively after the reconnect.

The hub monitor redials by itself, with no PIN:

- After a lost link, a relay stopping or restarting for an upgrade, or a
  failed dial, it waits the `retry` backoff of
  [operational limits](operational-limits.md), kept per relay, with no end.
  The backoff starts again from its first delay only after a link has stayed
  up 15 seconds.
- After the relay refuses it (on hold, cut, busy, replaced, incompatible or
  a protocol violation) it redials every 60 seconds, varied by the same
  jitter.
- After the relay has forgotten it, and after its own user's disconnect, it
  never dials.
- A starting monitor dials every relay at once, and Reconnect or an edit of
  a relay's address dials it at once. A pending redial keeps the wait it had
  left across a sleep; nothing treats sleep specially. A TCP connect that has
  not completed in 10 seconds is a failed dial.

The relay never dials. It keeps listening, says on its screen that it waits
for the hub monitor whose link was lost, and takes that hub monitor's new
connection in place of an old, half-dead one. A drop sets no hold, lifts
none and forgets nobody.

When the version that is current on the relay's machine changes, the relay
restarts into it in the same terminal
([#509](https://github.com/jackgeek/climon2/issues/509)). It closes the link
as "restarting for an upgrade", leaves every session as above, and starts the
new version with its original arguments, keeping its port open throughout.
The hub monitor redials as after a lost link and links again with no PIN. A
live link invitation holds the restart back until it ends, for at most 5
minutes. A new version that fails to start shows its error, and the relay
does not fall back to the old one.

### Taking control as a client opens

**Implemented ([#505](https://github.com/jackgeek/climon2/issues/505),
[#1963](https://github.com/jackgeek/climon2/issues/1963))** as the owner's
decision of 2026-12-22 on
[#1310](https://github.com/jackgeek/climon2/issues/1310) says: "take control
automatically". It replaces item 9 of the resolution of
[#198](https://github.com/jackgeek/climon2/issues/198), which took back only
a session controlled when its link was lost.

A session can be selected while the monitor has no open client for it: its
row is Starting, Awaiting resources, Unavailable or Disconnected, and it is
shown read-only. When its client opens, for the first time or again, and the
session is still selected, the monitor sends one Acquire, as Enter does, and
takes control from whoever has it. It holds for local and
[remote sessions](../../../../GLOSSARY.md#monitor-links) alike, whether or
not the monitor controlled the session before, and whether or not the
selection moved away and back meanwhile. A session that is not selected
stays as it is.

In three cases the monitor does not take control then:

| Case | Until when |
|---|---|
| Another client took the session from this monitor. Losing control is never by itself a reason to take it back. | The user chooses the session again, also while it has no client, or takes control. |
| The monitor dropped the session's client itself, because an update was over its memory limit. Taking control would bring the same update again. | The same. |
| The terminal is too small to show a session. | There is room: the monitor then comes to show the session, and takes control of it. |

The first two hold however often the connection is lost and comes back
meanwhile, and end if the session daemon gives the monitor control by a
[promotion](../../../../GLOSSARY.md#attachment-and-control). While one of
them holds, the session shows the take control screen.

For a remote session the relay's
[Stream opened](../../protocol/monitor-link/stream-opened.md) still says
whether it found the session with a controller, and the monitor does not use
it to decide. A stream that ended because it fell behind and is opened again
is a client that opens like any other: the terminal monitor takes control of
the session if it still shows it, as after a link's end.

A view that takes nothing from anyone also has the session back by itself
after its stream fell behind, by the rules that hold for it after a link's
end ([#2139](https://github.com/jackgeek/climon2/issues/2139)):

- only a session the monitor controlled when the stream ended and that the
  view still shows, with no selection change in between;
- once, as the session's new client opens;
- with a Retake for the control period it held, which the session daemon
  grants only if nobody has controlled the session since the relay yielded
  it. A monitor that took control in between keeps it, and the view shows
  the take control screen until its user takes control.

The monitor knows that a stream fell behind only from the reason the relay
gives for the stream's end. After any other end of a client with no link
lost, such a view takes nothing back. Nor does it where the link does not
carry Yield and Retake.

**What a user at another client sees.** If a link keeps dropping, each drop
leaves the session to the session daemon's succession, which may give
control to another attached client, and each reconnect takes it back for
the monitor. A user at that other client sees the session come alive when
the link drops and the take control screen return when it comes back. Their own
take-control key ends this: the monitor then no longer controls the session
when its link next drops, so it takes nothing back.

## Sessions drawer Delete: terminate and remove

**Implemented ([#117](https://github.com/jackgeek/climon2/issues/117))** as
the [monitor README](../../../../crates/climon2-monitor/README.md#delete-in-the-sessions-drawer-117)
details. A session whose daemon discovery proved gone is offered Remove alone
(owner decision on [#116](https://github.com/jackgeek/climon2/issues/116)); the
monitor's own enclosing session is not listed, so it is never deleted (owner
decision on #117).

Delete in the session chooser captures the highlighted session's immutable GUID
and opens a modal confirmation showing its title and state. This explicitly
reopens the planning map's earlier exclusion of selector session killing/removal;
session creation in the selector remains out of scope.

Default to **Cancel**. Offer explicit **Terminate and remove**, or **Remove** for
an already-final session. Cancel/Escape makes no request and changes nothing.
As agreed in #1455, the confirmation is a
[dialog](chrome.md#dialogs) that ends with the buttons
`[ Cancel ] [ Terminate and remove ]`, the second in red, and a click outside
it is Cancel. A remote session's machine shows in it as a
[machine chip](chrome.md#the-machine-chip).
Rows reordering never retargets the dialog; dialog input never leaks to a session.
If the captured session becomes final while the dialog is open, confirmation may
skip Kill, but it still concerns the same GUID. Unknown/disconnected is not proof
of termination. Repeated Delete never creates duplicate pending Kill operations.

After confirmation, display termination pending while unrelated sessions remain
usable. Use the existing Kill semantics: termination is committed, succession
does not override it, and concurrent kill requests join the same termination
without restarting grace. A successful Kill confirms actual command exit and
daemon cleanup, not zero command status or completion of client-thread cleanup.

Remove only after an authoritative final outcome or successful Kill establishes
termination, followed by release of deliveries/handles and cleanup/join of the
owned client instance. An already-final row skips Kill but not required local
cleanup. A stalled cleanup uses the process-level fail-stop policy.

On rejection or failure, keep the row and report the error. A lost response is
unconfirmed: keep the row and recover passively without automatically replaying
Kill. Later definitive completion may satisfy the already-confirmed removal
intent. Disappearance from discovery alone is not definitive completion.

Removal dismisses this GUID and discards its retained monitor cache for this
monitor run only. Discovery must not immediately re-add it in the same run.
Do not delete diagnostics, installation files or metadata beyond normal daemon
cleanup, and do not persist a cross-startup dismissal/archive.

When removing the selected row, select the remaining row at its old index, or the
previous row if it was last. If none remains, show the empty state. The monitor
now shows the row the selection fell to, so it takes control of it as Enter on a
connected row does, and routes no application input by itself (owner decision,
2026-12-22, [control follows showing](#control-follows-showing); before, the
fallback acquired nothing). Removing another row
preserves the selected session's identity.

## Failure ownership

Missing/incompatible libraries, per-client startup/communication failures and
containable worker panics are local to the affected row where ownership and
cleanup can be proven safe. Show an actionable diagnostic; unrelated sessions
remain usable. Distinguish recoverable unavailability from permanent rejection.

Failure of rendering, host output or shared monitor infrastructure is fatal to
interactive operation and initiates coordinated shutdown. A partially started
instance remains owned and accounted for during cleanup; neither a startup error
nor a final event erases that obligation.

Trusted native code may fault or abort the entire monitor and every hosted client.
There is no thread-level native-crash containment, forced library unloading or
universal session-survival promise. Ordinary sessions still use the
established leave policy and agreed passive succession.

## Coordinated shutdown

Prefix+x and catchable SIGINT/SIGTERM/SIGHUP enter one shutdown path:

1. Stop new application input, acquisition, discovery and retry scheduling.
2. Request shutdown for every owned instance concurrently through its thread-safe,
   nonblocking shutdown control. Include passive, attached, partially started and
   failing instances. One slow instance must not serialize unrelated cleanup.
3. Keep draining outcomes and releasing outstanding deliveries. Each client
   attempts atomic Leave where required, then closes its connection and cleans
   up its workers on its owner thread. Leave removes passive successor
   registration and any attachment, including a promotion racing with shutdown.
4. Finish handle release after concurrent use ends and join every owned client
   thread. Never successfully destroy an instance with outstanding deliveries.
5. Restore the host terminal and emit the specified root attention `clear` before
   final shell diagnostics. Restoration failure must be reported, not described
   as success. Next to that `clear`, write
   `🔗 climon2` and pop the host's title from the title stack (see the host's
   title below).

**The host's title** (#1504). While it sets up the host terminal, the monitor
pushes the host's title on the title stack; once that is done, it writes
[its own title](chrome.md#the-hosts-title). At orderly exit it writes `🔗 climon2` without a count, then pops the title stack, next
to the root attention `clear`, so the host's title comes back. A host without
a title stack keeps `🔗 climon2` after exit.

Record separate evidence for daemon-accepted deliberate detach/passive
deregistration, connection closure, final client outcome, worker cleanup and
thread join. A Leave response proves only its stated daemon action. A lost
response stays failed/unconfirmed/indeterminate; neither closure nor a final
event proves successful Leave or local shutdown. Never replay indeterminate work.

Repeated exit requests or catchable signals neither restart the shutdown deadline
nor skip cleanup. Keyboard Ctrl+C remains application input according to the
input contract; it is not a monitor exit binding.

If cleanup stalls beyond the shutdown deadline (`deadlines.shutdown_ms` in
[operational limits](operational-limits.md)), attempt host restoration and root
attention clear, report the affected instances and unconfirmed Leave/cleanup,
then terminate the entire monitor process with failure. Never kill an individual
thread, unload running code or claim a stalled thread joined. Whole-process
termination is the bounded fail-stop boundary, not a clean detach.

A [remote session](../../../../GLOSSARY.md#monitor-links)'s client runs on
its [relay](../../../../GLOSSARY.md#monitor-links), not in the hub monitor,
so only its Leave can stay unconfirmed. A remote session whose relay has not
reported its client's end by the shutdown deadline is given up at the
deadline (owner decision on
[#516](https://github.com/jackgeek/climon2/issues/516)): the hub monitor
has closed its stream and holds nothing of it, so the exit fails naming
that session's Leave as unconfirmed, and it is never a fail-stop.

Forgetting a relay deletes its pairing from the home's store, so the hub
monitor no longer links to it. A relay's sessions stop being the hub
monitor's once the relay is forgotten, so an exit judges none of them,
however it was forgotten: in this monitor's links dialog, with `c2 monitor
forget`, or by another monitor of the same home. Before the exit asks any
session to leave, it reads the store once, and it gives up the sessions of
every relay the store no longer holds, as this monitor's own forget does.
Those sessions need no Leave confirmation (owner decision on
[#1113](https://github.com/jackgeek/climon2/issues/1113), recorded as
[an amendment to the monitor links spec](https://github.com/jackgeek/climon2/issues/488#issuecomment-7692828818)).

When output is broken, restoration/attention clear and diagnostics are
best-effort through available channels. Return failure and never promise the host
was restored. Native crash, abort and uncatchable signals have no cleanup promise.

## Exit status

Explicit prefix+x succeeds only after required current Leave outcomes, local
cleanup/joins and host restoration succeed. Session command failures or safely
resolved session-local client errors do not by themselves poison a later clean
monitor exit. Never inherit the selected command's exit status.

A prior uncertain transport loss remains recorded as unconfirmed; it does not
permanently force exit failure after its connection/registration is gone and
local cleanup is complete. Do not retroactively describe it as accepted detach.
This includes a connection that its session daemon ended before the client sent
any Leave, even when the monitor hears of it only after shutdown has begun
([#2143](https://github.com/jackgeek/climon2/issues/2143)), and a client that
found its session's metadata gone, which proves the session over
([#2610](https://github.com/jackgeek/climon2/issues/2610)), but not while a Kill
of that session is unanswered or its answer was lost.
A live or possibly active connection closed during this shutdown without a
confirmed required Leave makes this exit fail.

Monitor-wide fatal error, required Leave failure/uncertainty, incomplete cleanup
or failed host restoration uses the existing climon2 error code. Catchable
signal-initiated exit uses signal-style status after successful cleanup; cleanup
failure instead uses the climon2 error code.

## Kept-session creation and existing CLI kill

**Implemented** (#78, #423). `c2 exec --detached <command> [args...]` starts
a kept session with no interactive client and returns success only after
daemon-confirmed successful session creation. `c2 exec --keep` creates the
session the same way, then attaches to it as `c2 attach` would; if that attach
fails, it reports the failure, says the session is still running and names it. A later command outcome is the session's outcome, not the
already-returned CLI's status. Creation failure must be reported truthfully.

`c2 exec` may give any session, kept or ordinary, its
[annotations](../../../../GLOSSARY.md#annotations) with `--name`, `--color`
and `--note` ([#600](https://github.com/jackgeek/climon2/issues/600)). They are
part of creation: a value the [session daemon](../../../../GLOSSARY.md#sessions)
would refuse is a usage error before anything starts, and a session daemon
that cannot take them fails creation, so a session never runs without the
annotations asked for. The first client or monitor to connect sees them.

Kept is an explicit, durable per-session
[lifetime policy](../../../../GLOSSARY.md#sessions) chosen at creation: zero clients are
allowed from startup and throughout that session's lifetime, including after the
last client unexpectedly disappears. The session ends on command completion or
explicit Kill. [Ordinary sessions](../../../../GLOSSARY.md#sessions) retain their
existing leave policy; deliberate detach retains its established behavior.
This narrowly scoped kept lifetime exception does not make every session
persistent or add native-crash isolation.
The developer confirmed on 2026-11-08 that a kept session reports the
existing `detached` lifecycle whenever it has no attachment, from startup on;
the five-second initial attach window and its exit hold do not apply. The owner
decided on 2026-11-13 that success means the session was created: when its
session ID cannot be written to stdout, the session keeps running and the CLI
still exits 0.

`c2 kill <session>` already exists. Preserve it and require it to terminate
kept sessions using the same authoritative Kill semantics. Selector
Delete adds confirmation and run-local dismissal, not a different wire Kill.
CLI kill does not dismiss rows in an independently running monitor.

## Required automated implementation evidence

Later implementation must demonstrate the following with automated tests, not
manual screenshots or assertions about this documentation:

- Empty startup/all-final lifetime, selection identity through reordering/loss/
  acquisition failure, and independent partial eager-startup failures.
- Passive/attached/partially-started shutdown; promotion racing with atomic Leave;
  lost Leave response, closure, final event and join as distinct evidence.
- Concurrent cleanup, outstanding deliveries/handles, worker/thread stalls and
  bounded whole-process failure without false join/detach claims.
- Safe local panic versus whole-monitor native crash/abort exposure, without
  assuming affected ordinary sessions survive.
- Exponential passive recovery after transport/startup/panic failure, permanent
  rejection and final stopping, no overlapping instances, takeover or work replay.
- Disconnected read-only cache with exact reconnecting/error overlay, cache loss,
  recovery to non-controller take control screen and prohibited connected
  revoked history.
- Terminal modes/termios and root attention clear on orderly exit, with
  the title stack's push at start and pop at exit; broken output,
  shared failure, signals and repeated shutdown with truthful exit outcomes.
- Identity-safe default-Cancel Delete, completion racing with confirmation,
  duplicate suppression, kill rejection/indeterminate outcome, cleanup before
  dismissal, no same-run rediscovery and a selection fallback that takes control.
- Kept-session creation acknowledgement and zero-client survival before/after
  attachment loss; command completion and existing CLI kill of kept sessions.
  Delivered as HDL-01 evidence in the daemon's lifecycle tests and the packaged
  kept-session tests; their mappings are in the
  [daemon](../../../../crates/climon2-daemon/README.md#monitor-acceptance-scenarios) and
  [packaged-test](../../../../crates/climon2-e2e/README.md#kept-sessions-spec-73-acceptance-matrix-hdl-01)
  READMEs.

These obligations supplement [final monitor acceptance](https://github.com/jackgeek/climon2/issues/62).
Exact budgets are in [operational limits](operational-limits.md);
complete native schemas are published in [revision 1](../../protocol/monitor-client/README.md). No
production test conformance is claimed by this specification.
