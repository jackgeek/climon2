# Monitor terminal integration

**Status: agreed specification from [#63](https://github.com/jackgeek/climon2/issues/63), implemented as stated below.**
This also records the confirmed input/configuration amendments to
[#64](https://github.com/jackgeek/climon2/issues/64) and
[attention](../../../GLOSSARY.md#status-and-attention)-jump amendment to
[#59](https://github.com/jackgeek/climon2/issues/59). This document supplies no
executable changes or evidence itself.

The screen this document describes in passing, with a permanent top row, a
selector, a key introduction and prefix letters, is the earlier interface. The
[chrome](../behaviour/monitor/chrome.md),
[sessions drawer](../behaviour/monitor/sessions-drawer.md),
[keys](../behaviour/monitor/keys.md) and
[toasts](../behaviour/monitor/toasts.md) specifications replaced it, and hold
wherever they differ. The rules here for input, output, history and focus apply
to both.

**Implemented with packaged evidence ([#74](https://github.com/jackgeek/climon2/issues/74), [#105](https://github.com/jackgeek/climon2/issues/105)):**
the [monitor](../../../GLOSSARY.md#sessions)'s own screen and exits, first
with no [sessions](../../../GLOSSARY.md#sessions) to show. It takes its own alternate screen
with one permanent top row, enables [host](../../../GLOSSARY.md#sessions)
bracketed-paste, mouse and focus reporting, and never gives the host a
session's title.
Then only the typed [client escape prefix](../../../GLOSSARY.md#attachment-and-control)
followed by x (exit) or ? (the modal
[key introduction](../behaviour/monitor/selector.md#key-introduction-and-help), also opened at
startup while key hints are on and its suppression is unsaved) acted (s and j
came with the selector and the attention jump, below), and the
open dialog takes the other typed keys, a doubled prefix as one literal prefix,
acting only on Enter and Space: pasted [bytes](TERMS.md#byte) are data, never
complete a pending prefix and leave none pending. A host resize repaints the
whole screen without blanking it or showing the cursor. Every exit writes the
[release](../../../GLOSSARY.md#restoration-and-presentation) bytes to the host
before any diagnostic.

**Implemented with crate tests only ([#83](https://github.com/jackgeek/climon2/issues/83)):**
`climon2-vt`'s read-only Rust views of a monitor's
[virtual terminal](../../../GLOSSARY.md#sessions), described
[below](#ownership-representation-and-fidelity).

**Implemented with Contract evidence ([#87](https://github.com/jackgeek/climon2/issues/87)):**
the [session daemon](../../../GLOSSARY.md#sessions)'s side of
[application focus](#host-focus-and-application-focus), served as
[wire Focus](daemon-client/request-focus.md#implemented-behavior). It
remembers the desired focus for the current
[control period](../../../GLOSSARY.md#attachment-and-control), forwards each
change as the application's focus report while the application has focus
reporting on, in request order after earlier input, and sends the known
state once when reporting is newly enabled.

**Implemented with Contract evidence ([#89](https://github.com/jackgeek/climon2/issues/89)):**
the session daemon's side of
[canonical monitor presentation](#canonical-monitor-presentation-amendment-to-daemon-wire-revision-1).
A [passive monitor connection](../../../GLOSSARY.md#attachment-and-control) that
its Acquire or a [promotion](../../../GLOSSARY.md#attachment-and-control) makes an
[attachment](../../../GLOSSARY.md#attachment-and-control) is granted at the
session's current [geometry](TERMS.md#geometry), receives
[restorations](../../../GLOSSARY.md#restoration-and-presentation) with
[canonical presentation](../../../GLOSSARY.md#restoration-and-presentation),
serialized at the effective session geometry for a fresh terminal of that
size, and receives a new restoration at every new effective geometry before
any byte at it.

**Implemented with packaged evidence ([#108](https://github.com/jackgeek/climon2/issues/108)):** selection
and painting. Enter in the selector on a connected row not known to be final
selects it and takes [control](../../../GLOSSARY.md#attachment-and-control); at
startup only initial selection ([#266](https://github.com/jackgeek/climon2/issues/266)) selects a row, and no arrival moves
the selection. Since
[#110](https://github.com/jackgeek/climon2/issues/110), Enter on a Starting
row or an Unavailable row without a connected client selects it without
acquiring (no terminal content, its condition), and the monitor's own
session has no row; Enter on disconnected and final rows selects them
read-only ([#116](https://github.com/jackgeek/climon2/issues/116)). A
selected connected session the monitor does not control shows only the
[take control screen](../../../GLOSSARY.md#attachment-and-control) (with the
[take-control key](../../../GLOSSARY.md#attachment-and-control)'s hint while
one is bound and key hints are on), never its cache; that key, unprefixed,
acquires it and is consumed, even on a host too small to show it (owner
decision on #110), does nothing in a modal and is ordinary input for a
ready controller. Switching away yields the session left where its
session daemon offers `yield-v1`, and otherwise keeps background control
([Retained control](README.md#retained-control)); the monitor
never takes control back by itself from another client. Each
[session](../../../GLOSSARY.md#sessions) has one allocation-bounded model, kept for
the monitor's run: each [restoration](../../../GLOSSARY.md#restoration-and-presentation)
is staged and replaces the model whole once complete, and only then is
[Ready](monitor-client/request-ready.md) submitted. A model from an earlier
[control period](../../../GLOSSARY.md#attachment-and-control) is never shown, a
Display at a [geometry](TERMS.md#geometry) the model lacks marks it stale
until the next restoration, and a finished session's view freezes at its
Command final only if a restoration was applied in the control period held
then (never an earlier period's cache or a blank model); no Resize goes to a
finished session. The selected session is painted directly below the top row at
its effective geometry, with blank margins, its cells (at the engine's widths),
colours (ANSI colours as their own SGR; an underline colour only on underlined
cells, in SGR 58's colon form) and cursor, never in the top row; the top row
shows its label and any error from the left, then fixed-width slots separated
by `|` for its status (Unavailable until status reaches the monitor), control
and, with key hints on, a hint. Host resizes go only to the selected
controller, as the host width by its height less one, after every grant too; a
host under four rows or five columns shows `Terminal too small` and sends no
resize. Input readiness (applied, Ready accepted and a frame that shows the
restoration now: selected, uncovered and with room) is tracked for the input
router ([#109](https://github.com/jackgeek/climon2/issues/109)), which
forwards keys to the selected session only while that readiness holds, or
[keeps them](#transparent-keyboard-and-exact-paste) while the session is
restored again in its control period ([#1919](https://github.com/jackgeek/climon2/issues/1919)).

**Implemented with packaged evidence ([#111](https://github.com/jackgeek/climon2/issues/111)):**
[exact paste](#transparent-keyboard-and-exact-paste), mouse and focus for
the selected session. A bracketed paste reaches the target that took input
when it began, exactly, with the application's markers only while its
bracketed-paste mode is on; a pending prefix before it becomes one literal
prefix for that target, and none is left pending. A paste or gesture whose
target stops taking input (a modal, a switch, a new control period or
restoration, revocation or disconnect) is discarded through its end marker
or release, and a pending prefix is discarded on such a change, except a new
restoration in the same control period. A bracketed
paste cut short while its control period lasts (a new restoration, a host
too small) owes its application the end marker, sent under the session's
current authority once that restoration is ready (owner decision on #111);
after revocation or disconnect the daemon closes it. A paste the
client's input queue refuses partway shows `Paste truncated`, which
[stays](../behaviour/monitor/operational-limits.md#queues-and-transfers)
through later restorations; the rest is discarded and the application is sent the end marker (owner decision on
#111). Mouse reports are hit-tested and translated below the top row, in
the application's reporting mode and encoding; chrome and overlay events
stay local, and each gesture keeps the target where it began. The host's
mouse tracking mirrors the level (1000, 1002 or 1003) of the application
whose canvas is shown uncovered, otherwise the monitor's own button-event
tracking (owner decision on #111). With
`focus-v1`, [Focus](monitor-client/request-focus.md) follows selection,
modal UI and host focus reports, once per change and once more for each
newly ready restoration; without it no Focus is sent. Both that and a host
that never reports focus (assumed focused) are documented limitations only,
never shown on screen (owner decisions on #111). Toasts
([#115](https://github.com/jackgeek/climon2/issues/115)) are nonmodal: one
covering the selected session's canvas clears viewing while ready keys still
reach it, a gesture begun before a toast appeared keeps its target over it,
and a new click on a toast only dismisses it.

**Implemented ([#109](https://github.com/jackgeek/climon2/issues/109), [#112](https://github.com/jackgeek/climon2/issues/112) to [#116](https://github.com/jackgeek/climon2/issues/116)):** the input router,
including Escape closing the dialog when Escape is not the prefix
([#109](https://github.com/jackgeek/climon2/issues/109)); history and synchronized updates ([#112](https://github.com/jackgeek/climon2/issues/112)); the selector
([#113](https://github.com/jackgeek/climon2/issues/113)); the attention jump, hints and host reports ([#114](https://github.com/jackgeek/climon2/issues/114)); toasts
and the bell ([#115](https://github.com/jackgeek/climon2/issues/115)); and read-only disconnected history with passive
recovery ([#116](https://github.com/jackgeek/climon2/issues/116)), as each section below says; selector Delete
([#117](https://github.com/jackgeek/climon2/issues/117)); coordinated shutdown, its bounded fail-stop and
root clear ([#118](https://github.com/jackgeek/climon2/issues/118)); memory accounting and bounded history
([#119](https://github.com/jackgeek/climon2/issues/119)); and admission and fair scheduling
([#120](https://github.com/jackgeek/climon2/issues/120)). Native host selection and
copy is a manual check, not an automated test. The
[monitor README](../../../crates/climon2-monitor/README.md#specification-mapping)
lists the cases its tests do not yet claim.

The later [selector and attention-presentation decision](../behaviour/monitor/selector.md)
confirms the captionless double-bordered selector, always-focused search,
explicit read-only disconnected/final history selection and animated
[toasts](TERMS.md#toast).
It also adds the monitor's own
[host program-status reports and configurable bell](README.md#monitor-to-host-status-and-bell).
These are presentation/host signals, not session-byte passthrough or changed daemon
[FSMs](TERMS.md#fsm); the monitor emits them ([#114](https://github.com/jackgeek/climon2/issues/114), [#115](https://github.com/jackgeek/climon2/issues/115)).

The [monitor](../../../GLOSSARY.md#sessions) provides an
[RDP-like](TERMS.md#rdp) remote terminal experience, not a read-only viewer.
Use the [overview](README.md), [domain glossary](../../../GLOSSARY.md), and
[technical terms](TERMS.md) with this contract. The
[session-status mechanics](../behaviour/session-status.md) and their state machines remain
unchanged. Selector layout belongs to [#60](https://github.com/jackgeek/climon2/issues/60),
lifecycle/cleanup/selection fallback to the [agreed lifecycle contract](../behaviour/monitor/lifecycle.md),
numerical limits to the [agreed operational specification](../behaviour/monitor/operational-limits.md), native
declarations to the agreed [native revision 1](monitor-client/README.md), and the final
acceptance matrix to [#62](https://github.com/jackgeek/climon2/issues/62).

## Ownership, representation, and fidelity

The [session daemon](../../../GLOSSARY.md#sessions) remains the sole authority for
terminal state and terminal-query replies. In-process exact-release
[client libraries](../../../GLOSSARY.md#sessions) deliver ordered, exact terminal
[bytes](TERMS.md#byte) and explicit
[control](../../../GLOSSARY.md#attachment-and-control)/
[restoration](../../../GLOSSARY.md#restoration-and-presentation) authority through
the existing bounded [C-compatible](TERMS.md#c-abi)
[record queues](README.md#shared-in-process-communication-contract).
There is no new serialized in-process [envelope](TERMS.md#envelope) or
cross-release cell [schema](TERMS.md#schema).

The monitor parses those bytes into its own per-[session](../../../GLOSSARY.md#sessions)
[virtual terminal](../../../GLOSSARY.md#sessions), using `climon2-vt`, and Ratatui
paints its read-only Rust views. `climon2-vt` provides these views of cells,
modes, cursor, screens and history ([#83](https://github.com/jackgeek/climon2/issues/83)),
and the monitor paints its selected session from them
([#108](https://github.com/jackgeek/climon2/issues/108)). It also uses the crate
for its release bytes and, before the host terminal changes, to check that its
configured limits hold one session's mandatory model allocation
([#167](https://github.com/jackgeek/climon2/issues/167)). The monitor runs as its own
`climon2-monitor` executable, beside the other executables of its release
([ADR 0004](../../adr/0004-crate-layout-and-dependency-direction.md)); this contract
chooses no workspace crate.
The [allocation-aware prerequisite](../behaviour/monitor/operational-limits.md#allocation-aware-terminal-prerequisite)
explicitly reopens the unbounded combining-data/infallible-interface assumptions
for monitor qualification. `climon2-vt`'s monitor model meets it on the
unchanged engine, charging each update before the engine sees it
([#76](https://github.com/jackgeek/climon2/issues/76)), and the monitor
accounts every model against its limits
([#119](https://github.com/jackgeek/climon2/issues/119)).
Never write session bytes directly to the [host](../../../GLOSSARY.md#sessions).
The monitor parser must not send duplicate query replies; host replies remain
monitor-local and bypass shortcut detection and real-user application input.
The monitor's only queries to the host are its own start-up ones: OSC 4 for
indexes 0 to 15, OSC 10 and OSC 11 (the colours), the
[kitty keyboard protocol](TERMS.md#kitty-keyboard-protocol) query `CSI ? u`,
the Alt-sends-Escape mode report request `CSI ? 1036 $ p`, and last
[primary device attributes](TERMS.md#primary-device-attributes)
(`CSI c`), sent once per run and never on a session's behalf. The monitor
recognises their replies at any time and drops them, so a late reply never
reaches a session or a shortcut. Nothing waits for the replies: the first
frame paints at once and typed keys are routed at once. The primary device
attributes reply ends the wait; without it the wait ends after 1 second,
which is not configurable, and a feature whose reply has not arrived by then
stays off for the rest of the run. A monitor that exits during the wait,
as one that fails at start-up does, first reads and drops host input until
the wait ends, so a late reply never reaches the shell as typed input. A
kitty flag the monitor pushed is popped,
and a mode 1036 it set is reset, on every exit path: orderly exit, a signal,
a panic and every screen that hands the terminal back. Ordinary attach sends
no host query. Acceptance scenarios TRM-02 and TRM-07 to TRM-10 in the
[monitor acceptance matrix](../behaviour/monitor/acceptance.md#actual-terminal-and-input-integration)
cover these rules. The
[design](../../tui/terminal-queries.md) gives the timing and what each reply
turns on.
There is no arbitrary terminal-reply injection operation.

Preserve supported normal/alternate-screen storage, wide/combining characters,
colors/rendition, cursor, modes, and
[retained history](../../../GLOSSARY.md#restoration-and-presentation).
This is fidelity to the
[qualified engine and filtering/restoration limits](../../adr/0007-daemon-owned-virtual-terminal.md),
not a claim of complete xterm support. The current engine supports alternate
screen mode 1049, not 47/1047. Current restoration omits palette changes, keyboard-protocol modes, and hyperlinks;
the normal saved-cursor exception and moving history restoration still apply.
Keyboard-protocol negotiation, [OSC](TERMS.md#osc) clipboard and hyperlinks
remain filtered, not newly supported by choosing a renderer: a session's
clipboard writes reach the host only through the monitor's consent key
([below](#session-clipboard-copies)). Invalid
[UTF-8](TERMS.md#unicode-and-utf-8) application bytes alone are not a protocol error.

**Implemented ([#1892](https://github.com/jackgeek/climon2/issues/1892)):** a
restoration also carries state that paints nothing itself but decides what
later output paints. After the screen it sends, in this order and only where
they differ from a fresh terminal's:

1. The tab stops: `ESC [ 3 g`, then `ESC [ n G` and `ESC H` for each stop.
2. The character sets G0 and G1 as text or line drawing (`ESC ( 0`,
   `ESC ) 0`), and `SO` when G1 is in use. The saved cursor's sets are sent
   with the saved cursor.
3. The character that `ESC [ n b` repeats: it is printed once more over a cell
   that already shows it, or on a blank cell that is then erased, so the
   screen does not change.
4. The scroll region, `ESC [ top ; bottom r`. In origin mode the cursor is then
   positioned from the region's top row.

When the cursor waits to wrap after the last column, the character there is
printed again after the scroll region, with the character sets and the repeated
character. The restoration's first bytes put a host an earlier stream used back
to text in both sets, `SI` and the usual tab stops, and so does the release;
the tab stops with `ESC [ ? 5 W`, which some terminals ignore. A client or
renderer needs nothing new: it applies the bytes in order. Left out are:

- a repeated character that is a combining mark, one that the screen neither
  shows nor has a blank cell for, and one that is not the character before
  a waiting wrap;
- a cursor above the scroll region in origin mode, which no sequence can
  position: it goes to the region's top row;
- the character sets G2 and G3, which the engine never puts in use;
- a wrap waiting at the saved cursor, and which rows of the screen a wrap
  joined, which matters only when the terminal is resized;
- a tab stop in the last column, where a tab stops anyway: it is missing only
  once the terminal is widened.

**Implemented ([#179](https://github.com/jackgeek/climon2/issues/179)):** the
session's virtual terminal starts with alternate scroll (mode 1007) off, as
xterm starts, although the Alacritty engine on its own starts with it on. The
application turns it on with `ESC [ ? 1007 h`; `ESC [ ? 1007 l` and a full
reset (`ESC c`) turn it off again. Every restoration sends the mode as the
application left it, so a restoration before the application set it sends
`ESC [ ? 1007 l`, and one after sends `ESC [ ? 1007 h`. **Decided (owner,
2026-11-13):** for ordinary attaches this was then the one intended change to
the restoration bytes, which used to send `ESC [ ? 1007 h` although no application
asked for it. A monitor's model starts the same way, so its views report
alternate scroll only once the application enables it.

## Canonical monitor presentation: amendment to daemon wire revision 1

For connections opened in monitor mode, **all daemon display/restoration bytes
are serialized against effective session [geometry](TERMS.md#geometry)**,
including passive promotion and background
[grants](../../../GLOSSARY.md#attachment-and-control). They are not serialized
against the outer host or an unclamped requested size. The geometry in
[Grant](daemon-client/event-control-granted.md),
[Restoration begin](daemon-client/event-restoration-begin.md), and
[Geometry](daemon-client/event-geometry.md) is authoritative.
The monitor parses at those dimensions and paints local margins itself.
No additional presentation-geometry field is introduced.

The session daemon implements this amendment
([#89](https://github.com/jackgeek/climon2/issues/89)), and the monitor parses
and paints at the effective geometry ([#108](https://github.com/jackgeek/climon2/issues/108)). Ordinary-client restoration can use host
coordinates: a 600x250 host around a 500x200 session cannot safely be
reparsed as a 500x200 model. The single wire geometry suffices only with this
monitor policy. A monitor model is never reflowed in place: every change of
the effective geometry is followed by a
[Restoration begin](daemon-client/event-restoration-begin.md) at that
geometry before any [Display](daemon-client/event-display.md) at it
(developer decision on [#76](https://github.com/jackgeek/climon2/issues/76),
2026-11-13).
Ordinary interactive attach,
[direct/derived presentation](../../../GLOSSARY.md#restoration-and-presentation),
[native scrollback](../../../GLOSSARY.md#restoration-and-presentation), and
[release](../../../GLOSSARY.md#restoration-and-presentation) remain unchanged.
Monitor-mode canonical presentation must not
inherit ordinary host-history preservation or host-size-dependent serialization.

Background [controllers](../../../GLOSSARY.md#attachment-and-control) apply fresh
restorations and maintain live models without
selection or paint. Passive clients that have never controlled have no terminal
history. [Revocation](../../../GLOSSARY.md#attachment-and-control) still means a
[take control screen](../../../GLOSSARY.md#attachment-and-control), not live core mirroring.

## Host canvas, geometry, and coherent readiness

The monitor uses its own alternate screen regardless of the application's
normal/alternate mode. Reserve one permanent top status row, with no border or
sidebar. Desired application geometry is host width by `(host height - 1)`.
While the selected monitor client [controls](../../../GLOSSARY.md#attachment-and-control)
the session, the daemon must resize toward that desire subject to explicit
supported limits. Effective daemon geometry, not desired geometry, determines
the session rectangle: top-left immediately below chrome, unused right/bottom
cells blank. Do not locally fake [PTY](TERMS.md#pseudo-terminal-pty) reflow.
Background clients receive neither monitor resize nor application input.

Opening/closing overlays does not resize the application. Actual host resize
still updates the selected controller under an overlay. Overlay layout follows
host dimensions immediately, independently of daemon acknowledgement; the daemon
does not size or move monitor [UI](TERMS.md#ui).
If there is too little supported application space, show explicit
`Terminal too small`, retain clients/control/models, set
[viewing](../../../GLOSSARY.md#status-and-attention) false, and send neither
application input nor invalid resize. Global commands remain usable.
Nothing marquees, neither chrome nor the application canvas
([owner decision on #112](https://github.com/jackgeek/climon2/issues/112), 2026-11-16).

During resize/restoration retain the last coherent frame clipped/padded to the
current area; do not repeatedly blank or flash a restoring screen. Construct the
replacement model separately and swap one new coherent frame when ready.
[Restoration](../../../GLOSSARY.md#restoration-and-presentation) transactionally
replaces the complete model/history; never union or deduplicate old and new rows.
Partial or superseded models never become current. A held transition
frame is not a current/input-ready model and adds no connected revoked-cache
inspection route. Replacement can discard older local
history absent from the authoritative restoration.

There are distinct barriers:

1. Matching complete restoration received and applied to the current model
   permits [Ready](monitor-client/request-ready.md) and resize progress, including
   in the background. It does not require painting an old oversized screen.
2. Selected application input additionally requires current authority,
   applied [readiness](../../../GLOSSARY.md#protocol-and-plugin-concepts),
   a coherent current frame painted in a usable area, and a
   live keyboard target with no modal UI or stale inspection.
3. Viewing additionally requires the live unobstructed viewport and host focus
   when reportable. A nonmodal notification may gate viewing without gating keys.

Coalesce only **unsent** resize intent. Preserve every submitted request's
correlated outcome; never replay an
[indeterminate](TERMS.md#indeterminate-outcome) request. New restoration,
revocation, disconnect, and invalid target gate input immediately.
Respect supported synchronized updates for coherent frames, but do not stall
required UI, selector, or exit progress. Numerical scheduling/rendering budgets
are in [operational limits](../behaviour/monitor/operational-limits.md#ui-sampling-and-responsiveness).

**Implemented ([#112](https://github.com/jackgeek/climon2/issues/112)):** while the application's synchronized update
(`CSI ? 2026 h`) is open in the monitor's model, the monitor keeps painting
the canvas it painted before the update, for that session at that host
size, and draws the top row and overlays as ever; the update shows whole at
its end (`CSI ? 2026 l`), which the session daemon sends a controller once
vte's 150 ms timeout passes. The monitor never writes a synchronized update
to its host. Resize and restoration keep the last coherent frame clipped or
padded until the restoration at the new geometry is applied, and the
monitor submits each desired size at once. A resize intent is unsent only
while the client library has no room for it: the latest size then goes
[once an answer frees room](../behaviour/monitor/operational-limits.md#queues-and-transfers).

## Normal history, alternate screen, and stale inspection

**Implemented ([#112](https://github.com/jackgeek/climon2/issues/112)), with stale inspection and recovery below by [#116](https://github.com/jackgeek/climon2/issues/116):**
normal history scrolling, anchoring, eviction, return to live, the
alternate-screen wheel and the cursor rules of this section and the next.
The wheel moves one row a notch; while scrolled back the top row's control
slot says `History`; the truncation notice sits above the oldest kept row
(owner decisions, 2026-11-16).

Normal-screen history is bounded internal
[retained history](../../../GLOSSARY.md#restoration-and-presentation), not host
[native scrollback](../../../GLOSSARY.md#restoration-and-presentation).
Normal live scrolling is terminal-style: wheel without application mouse capture
scrolls retained normal history. The viewport stays anchored while output updates
the live model. Typing returns to live and forwards to the selected controlling
ready target; no separate live-history inspection mode consumes ordinary keys.
Scrolling alone changes neither application keyboard focus nor attention.

On eviction, move an invalidated anchor to the oldest retained row and show an
explicit [truncation notice](../../../GLOSSARY.md#restoration-and-presentation).
Do not pin unbounded history or jump automatically to live.
Under memory pressure, [operational limits](../behaviour/monitor/operational-limits.md#memory-history-and-admission)
preserves the newest captured page and current screen state; never erase that
page to admit another client.
The alternate screen displays its own buffer; wheel never reveals normal history.
Returning to normal restores that buffer/history. Without application mouse
capture, alternate wheel becomes arrows only when alternate-scroll mode is on;
otherwise it does not scroll normal history.

Disconnected retained output is read-only; selector Enter explicitly opens it
without Acquire or acknowledgement. Connected revoked selection shows
the take control screen, with no separate revoked-cache inspection route.
Completed/failed sessions may show retained terminal content directly read-only.
Passive clients with no cache say no terminal content is available.
On reconnect remove the tab; a non-controller shows its take control
screen until explicit acquisition.

The [read-only history tab](../behaviour/monitor/chrome.md#read-only-history)
sits in the session frame's top edge over every final, disconnected or
link-lost session's retained history
([#1483](https://github.com/jackgeek/climon2/issues/1483)). It says the
status, what happens next and `read-only history`: for example
`Disconnected · Reconnecting... · read-only history` while recovery is
scheduled or active, and `<label> · Not reconnecting: <why> · read-only history`
once it stops. The control slot reads `Read-only` over retained history.
Keys meant for the session that reach none are never buffered or sent; they
[flash the tab](../behaviour/monitor/keys.md#dropped-keys). Cache alone cannot become a live model.
The [lifecycle contract](../behaviour/monitor/lifecycle.md) keeps the monitor open through
empty/all-final states, preserves selected identity and forbids automatic
replacement acquisition. Recovery is automatic exponential passive backoff for
transport loss, recoverable startup failure (including missing libraries), and
safe worker panics; permanent rejection/invalid configuration and final outcomes
stop it. Fresh instances wait for prior cleanup/join. No indeterminate work is
replayed. Numerical backoff/budgets are in
[operational limits](../behaviour/monitor/operational-limits.md). The monitor implements
this behavior ([#116](https://github.com/jackgeek/climon2/issues/116)).

## Chrome, cursor, and host copy

Nothing marquees ([owner decision on #112](https://github.com/jackgeek/climon2/issues/112), 2026-11-16).
A title/fallback **label** that overflows its room is truncated statically:
it ends with `…` at the available width, and truncation respects
[display cells](TERMS.md#display-cell), including wide/combining characters.
Status/control/error information stays stationary.
Full details remain accessible in the selector. Session titles are inert labels,
not host-title updates: no session's own title ever reaches the host's
title. The monitor sets the host's title to its own fixed text,
`🔗 climon2 (n)` or `🔗 climon2`, saving the host's title at start and
restoring it at orderly exit, as the [title page](monitor-host/title.md)
says ([#1504](https://github.com/jackgeek/climon2/issues/1504)).

Support the qualified cursor's position, visibility, shape, and blink. Hide it
when the live cursor is outside the scrolled viewport, covered, or unavailable;
never place it in chrome.

Native host selection/copy is allowed through the host's mouse-capture bypass
gesture, for example Shift-drag where supported. It copies visible text only.
There is no promise that every host's default drag or bypass gesture is
identical.

**Agreed in [#1455](https://github.com/jackgeek/climon2/issues/1455),
implemented:** the monitor has its own
[text selection](../../../GLOSSARY.md#restoration-and-presentation), as the
[text selection specification](../behaviour/monitor/text-selection.md) says.
It selects in the session only while the session's application takes no mouse
reports; while it takes them, every press goes to the application, and no
modifier changes that. The host's bypass gesture stays the host's own: the
monitor never sees it. A drag held past the session's edge scrolls normal
history, so a text selection can span more than a screen.
[Snapshot mode](../../../GLOSSARY.md#restoration-and-presentation) freezes the
whole screen so that every press selects, even over an application that takes
the mouse. A copy, by right-click or Copy selection, is one
[clipboard write](monitor-host/README.md) of the text as shown, at most
64 KiB; nothing reaches the session. A host may also paste its clipboard on
that right-click: a bracketed paste that begins between the press that copied
and its release is
[dropped](../behaviour/monitor/text-selection.md#a-right-click-that-the-host-also-pastes-on)
([#2048](https://github.com/jackgeek/climon2/issues/2048)).

### Session clipboard copies

**Amended by [#414](https://github.com/jackgeek/climon2/issues/414),
implemented ([#476](https://github.com/jackgeek/climon2/issues/476)), and
amended again by
[ADR 0023](../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)
([#1273](https://github.com/jackgeek/climon2/issues/1273)).** A
session's [OSC](TERMS.md#osc) 52 clipboard write never reaches the host by
itself. The [session daemon](../../../GLOSSARY.md#sessions) holds the
session's last [clipboard copy](../../../GLOSSARY.md#status-and-attention)
in memory, for as long as the session lives, up to the session's limit. It
tells each monitor only that a copy was made and how large it is, in a
[Clipboard](daemon-client/event-clipboard.md) notice under `clipboard-v1`.
A monitor holds no copy. Its toast names the session and the copy's size,
never its text, when it learns of a copy newer than the one it knew: a copy
already there when it first connects to a session raises none, and one made
while its connection was down raises one when it connects again. Only when
the user runs the monitor's copy command does the monitor pull the active
session's copy from the daemon, and once every byte has arrived it writes
it to the host as one [clipboard write](monitor-host/README.md). Each run
pulls again, and nothing is pulled ahead of the command. Nothing else ever
writes a session's copy (the text selection copies above write only
what the user selected), nothing partial is ever written, and the monitor
never reads the host's clipboard or asks whether the host honours the write.
Session clipboard reads stay stripped and unanswered. No setting lets a
copy through without the command: every session's copies are announced and
pulled this way. A monitor refuses a copy larger than its own limit without
pulling it. A copy ends with its session. **The developer's
acceptance of these limitations is provisional**, subject to implementation trial;
honest native-selection coverage may require manual checks.

## Transparent keyboard and exact paste

The goal is transparent terminal input, not prescribed fixed host modes or a
mandatory translation mechanism. Honor supported application cursor/keypad modes
through host-mode management or encoding as appropriate. Every ordinary key
outside agreed monitor actions/UI routing reaches the application with expected
encoding. Preserve literal/control/unrecognized bytes when encodings match;
do not invent distinctions between identical host encodings.
Supported legacy semantics do not imply new keyboard protocols for sessions:
a session always receives the bytes its host would send in legacy encoding,
and a session's request for another keyboard protocol never reaches the host.
The monitor alone may switch on the kitty keyboard protocol's disambiguate
flag on its host, when the host answers `CSI ? u`; it then re-encodes every
key a session receives into exactly the legacy bytes that host would have sent
without the flag, honouring the session's cursor and keypad modes. Likewise,
when the host reports Alt-sends-Escape (mode 1036) reset, the monitor alone
sets it, and restores it wherever it pops the flag; a session then receives
Alt keys as Escape and the key. Ordinary attach never queries the host and
never switches the flag or the mode on.

Use the shared `client.escape_prefix` and `client.take_control_key`, existing
defaults and [C0](TERMS.md#c0)-key vocabulary from
[#64's resolution](https://github.com/jackgeek/climon2/issues/64#issuecomment-6599174136).
Both keys always exist; a missing one takes its default. Ordinary attach semantics are unchanged.
Keys run commands from the monitor's command registry
([keys](../behaviour/monitor/keys.md), [#851](https://github.com/jackgeek/climon2/issues/851)):
by default `Ctrl+G` opens the sessions list, prefix+x requests exit, and
`Ctrl+B` opens the
[key bindings screen](../behaviour/monitor/keys.md#key-bindings-screen), even
when implicit hints are disabled. Prefix+d has no monitor detach meaning.
Prefix twice emits one literal prefix; unknown suffixes emit prefix+suffix without
second interpretation, including a prefixed take-control key.
A lone prefix waits indefinitely; Escape is not cancellation.
The unprefixed takeover key only takes control of the selected revoked target,
is consumed rather than replayed, and is ordinary input when controlling/ready.
Selector/modal UI owns nonglobal keys/paste and never takes over via that key.
Empty, revoked, restoring, stale-inspection, and too-small targets do not buffer
application input for later. There is one exception ([#1919](https://github.com/jackgeek/climon2/issues/1919)):
a resize, or a monitor that [fell behind](daemon-client/README.md#falling-behind),
restores the session again within its control period, and the user goes on
typing at the same session. Once a restoration of that period has taken input,
keys typed while the session is restored again are kept, at most 64 KiB, and sent
once, in order, when the new restoration is ready. Keys the daemon refused
without effect because that restoration overtook them are sent again before
them. The top row says so when more is typed, and that message
[stays](../behaviour/monitor/operational-limits.md#queues-and-transfers) after
the restoration. Kept keys never outlive the control period. Mouse reports and pastes are
not kept.
When a session's client ends with keys or a paste unanswered or kept, or a
new restoration cuts a paste, the monitor library tells the interface that
the input may not have arrived. It never sends it again
([ADR 0027](../../adr/0027-a-client-that-falls-behind-is-restored-not-dropped.md)).

Ctrl+[ remains allowed as prefix: bare Escape waits, and legacy
Alt+x or Alt+n can be identical to prefix+x or prefix+n.
Identical encodings receive identical treatment.
Recognized mouse reports, host replies, and non-key terminal events bypass
shortcut detection. Unbracketed paste remains indistinguishable from typing.
Behavior must be independent of read fragmentation/coalescing; process subsequent
input against the screen/state then in force, not discard an arbitrary read tail.
Once exit starts, accept no further application input.
Selector Delete is modal, default-Cancel and tied to the captured immutable
[session ID](../../../GLOSSARY.md#protocol-and-plugin-concepts); it never retargets
or leaks input. [Termination/removal](../behaviour/monitor/selector.md#delete-terminate-and-remove)
requires definitive termination followed by owned-instance cleanup/join before
run-local dismissal; fallback selection never acquires another session.

Host bracketed-paste detection is on. Preserve the payload exactly; send
application start/end markers **only if the application's bracketed-paste mode
is enabled**, otherwise payload alone. Paste never executes shortcuts, including
prefix+j. If paste begins after a pending prefix, emit one literal prefix to the
current accepting target (otherwise discard it), then handle paste as data.
Pasted bytes never complete a pending command; paste end leaves no pending prefix.

Opening/closing modal UI, switching target, changing control period,
disconnect/revocation, or otherwise losing input validity clears
pending prefix and invalidates an open paste. A new restoration in the same
control period, which a resize or falling behind brings, invalidates an open paste but
leaves a pending prefix waiting for its key ([#1919](https://github.com/jackgeek/climon2/issues/1919)). Discard remaining payload through
its end marker even if a target later becomes ready. Never forward an old paste
or gesture to another session/generation/authority.

## Mouse, gestures, and notifications

Hit-test the application rectangle and translate coordinates past the top row
before encoding supported application mouse modes. Chrome and selector input
never goes to the application. Wheel follows application capture when enabled,
otherwise the normal/alternate rules above. Under the
[text selection](#chrome-cursor-and-host-copy) rules of
[#1455](https://github.com/jackgeek/climon2/issues/1455), a press in the
session selects only while the application takes no mouse reports, and goes
to the application otherwise; in Snapshot mode every press selects and
nothing goes to the application.

Each gesture owns its initial target. A newly appearing
[toast](TERMS.md#toast) does not steal an existing application drag. A new click
on a toast is monitor-owned and dismisses it, without implicit takeover.
If target/control becomes invalid, discard the remainder through gesture end;
do not send it to a background or replacement session. Paste and gestures share
the same target-validity principle.

Nonmodal notifications may cover application cells. They clear viewing when
covering the application but retain control, applied restoration, and keyboard
focus: ready keys still forward. Hiding one restores viewing when the viewport is
live, focused, ready and unobstructed, **without automatically acknowledging**.
Modal menus clear viewing and application keyboard focus without releasing control.
Toast appearance is not a target change for an existing paste or drag.

## Host focus and application focus

When the host reports focus loss, clear viewing, not control or applied readiness.
Focus-in alone never acknowledges attention. Without host focus reports there is
no invented detector: use best-effort assumed host focus, and document the limitation.

Application focus is a separate non-user core path,
[Focus](monitor-client/request-focus.md), mapped to
[wire Focus](daemon-client/request-focus.md). A selected ready host-focused
session without modal UI is keyboard-focused; normal scrollback and nonmodal
toasts do not change it. Switch/menu opening sends focus-out when authority and
readiness remain valid. A retained background controller may send this non-user
focus-out, but not application input. While restoring keep the latest local
desired focus; when newly ready synchronize current state, not old requests.

The daemon remembers desired focus for the current [attachment](../../../GLOSSARY.md#attachment-and-control) even when
application focus-reporting mode is off. With reporting on and known state, emit
the matching sequence. Repeated state emits no duplicate; newly enabled reporting
emits current known state once. Focus never clears/acknowledges attention or counts
as real user input. Revocation/generation change never replays indeterminate work.

`focus-v1` is an **optional core [capability](../../../GLOSSARY.md#sessions)**,
not a [plugin extension](../../../GLOSSARY.md#protocol-and-plugin-concepts). Missing
library/daemon support keeps the session usable with an explicit focus limitation;
do not claim support silently or infer it from a release number.
Frozen hello remains unchanged apart from optional capability advertisement.

## Attention jump and configurable hints

The attention jump, **`Ctrl+F`** by default, selects the most recent currently
connected `needs_attention` session at keypress time, by newest daemon status-change
time (attention time), with the existing ascending full
[GUID](TERMS.md#guid) tie-breaker. Exclude acknowledged, final, and stale/disconnected
rows; never use an old toast's session as the decision.
It works from selector, cache, take control, and empty screens. Close overlays,
explicitly select, acquire only if needed, restore/apply/paint, then submit pending
acknowledgement once unobstructed and ready. Cancel deferred acknowledgement if
the target context changes. No eligible session keeps selection and visibly says
`No sessions need attention`. A pasted key is data.

`tui.show_key_hints` is a boolean setting,
default `true`, controlling **all implicit monitor hints**, which
[keys](../behaviour/monitor/keys.md#key-hints-and-the-first-run-toast) lists. It changes neither bindings nor application text.
Validate one startup snapshot before terminal changes. If present, `tui`
must be a table and `show_key_hints` a boolean; missing means default,
wrong type or duplicate known field is an explicit error, unknown/unrelated
settings remain ignored, and there is no live reload.
No new monitor-specific binding settings are introduced.
The monitor rings the bell with its toasts
([#115](https://github.com/jackgeek/climon2/issues/115)) until the user turns it
off with the [Toggle bell command](../behaviour/monitor/toasts.md#the-bell).
It emits one [host bell](monitor-host/bell.md) for each eligible toast once
the frame first showing its full title has been written, not per animation
frame. Turning it off does not hide toasts or suppress monitor-generated OSC
7501 reports. The [configuration guide](../guide/configuration.md) documents
the settings, which the current parser validates.

## Required implementation evidence

Automated end-to-end tests must drive the real monitor host and shell/
[TUI](TERMS.md#tui) [fixtures](../../../GLOSSARY.md#testing), not just parser/render helpers:

- Normal/alternate storage, internal history/anchoring/eviction, return-to-live
  typing, complete replacement of history, and no native host-history leakage.
- Supported cursor/keypad/mouse modes, translated coordinates, alternate scroll,
  exact paste with modes on/off, fragmented markers/prefixes and stale draining.
- Unicode wide/combining cells, rendition/colors, cursor visibility/shape/blink,
  coherent synchronized updates, and no duplicate query side effects.
- Capped/rapid resize, stable host-relative overlays, retained transition frames,
  applied-versus-painted gates, too-small recovery and responsive global commands.
- Background promotion/restoration, passive absence of history, revoked
  take control screens without a cache-inspection route, disconnected
  read-only cache/exact reconnect wording, superseded restorations and late
  authority.
- Host/application focus, disabled/newly enabled reporting, truthful Focus
  outcomes, focus-in not acknowledging, scrollback/toast focus retention.
- Gesture ownership under toast appearance, new toast clicks without takeover,
  target invalidation, modal isolation, and no background/cross-session input.
- Dynamic jump ordering, no eligible target, pasted literal behavior, actual-prefix hints, hiding every implicit hint, startup defaults/
  validation before terminal changes, and no live reload.
- The first-run toast gated by hints and shown once, the palette and the key
  bindings screen with the actual prefix, save errors and modal isolation.
- Sessions drawer and list layout, search and columns, identity-safe confirmation and cached history,
  nonblocking toast animation/coalescing/dismissal, once-per-toast
  bell, and initial/transition-only monitor OSC 7501 advertising/exit clearing.
- Parser/presentation/render failures, exact invalid-UTF-8 binary handling,
  bounded backpressure, and independent selector/exit/other-client progress.
- From [#1455](https://github.com/jackgeek/climon2/issues/1455): text
  selection and Snapshot mode, with the exact OSC 52 write of each copy and
  presses reaching an application that takes the mouse; the exact OSC 2
  title, its push and pop, and no session title reaching the host.

Containable per-target presentation/parser incompatibility makes that target
explicitly unavailable, with app input/viewing off and disconnected retained
cache read-only where safe; other clients/selector/exit remain usable. It is not
evidence of command completion. Rendering, host-output or shared-infrastructure
failure initiates coordinated shutdown, not merely a row error.
The [shutdown contract](../behaviour/monitor/lifecycle.md#coordinated-shutdown),
implemented by [#118](https://github.com/jackgeek/climon2/issues/118), concurrently
requests all owned instances, drains/releases deliveries, attempts required
atomic [Leave](daemon-client/request-leave.md), closes connections and joins
cleaned-up workers/client threads.
Leave acceptance, closure, final outcome and join are separate evidence.
Prefix+x and catchable signals share this path; Ctrl+C remains application input.
Restore host modes/terminal settings and emit root
[attention](../../../GLOSSARY.md#status-and-attention)
[clear](monitor-host/report-clear.md) before diagnostics.
Stalls use bounded whole-process failure, never thread killing/unloading or a
false cleanup claim. Broken output permits only best-effort restoration/clear;
report failure. The monitor implements this shutdown path
([#118](https://github.com/jackgeek/climon2/issues/118)) and the
[numeric budgets](../behaviour/monitor/operational-limits.md)
([#119](https://github.com/jackgeek/climon2/issues/119),
[#120](https://github.com/jackgeek/climon2/issues/120)) through the
[native calls](monitor-client/README.md). Executable conformance to the
[acceptance matrix](../behaviour/monitor/acceptance.md) is judged by release
qualification's evidence records
([#122](https://github.com/jackgeek/climon2/issues/122)) before a release is published; no release has been qualified yet.
No session-survival promise or containment of a native client crash is added.
Native selection/copy limitations are manually verified where automation cannot
honestly establish host-specific behavior. Documentation checks prove none of
the executable behavior above.
