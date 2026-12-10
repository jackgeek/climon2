# Monitor selector and attention presentation

> The redesigned interface replaces the selector with the
> [sessions drawer](sessions-drawer.md), an agreed specification not yet
> implemented, and its key introduction with the
> [key bindings screen and command palette](keys.md), and its toast
> placement and bell setting with [toasts](toasts.md). This page stays the
> specification of what ships until then.

**Agreed specification from [Shape the overlaid session selector](https://github.com/jackgeek/climon2/issues/60).**
The [monitor](../../../../GLOSSARY.md#sessions) grew from the empty walking skeleton of
[#74](https://github.com/jackgeek/climon2/issues/74), whose packaged tests show
that typed prefix+x exits it, with the
[key introduction and help](#key-introduction-and-help) of
[#105](https://github.com/jackgeek/climon2/issues/105).
That dialog closes on a bare Escape when Escape is not the prefix
([#109](https://github.com/jackgeek/climon2/issues/109)), and opens over the
selector ([#113](https://github.com/jackgeek/climon2/issues/113)). The basic [selector](../../../../GLOSSARY.md#attachment-and-control) of
[#106](https://github.com/jackgeek/climon2/issues/106) is implemented: prefix+s
overlays the captionless double border with status and title columns and a
reversed highlight, Up and Down move it without wrapping, and Escape closes
it, without resizing an application or acquiring anything (#113 adds the
search, separator and footer below). Rows show the
effective status their daemons report (Needs attention, Acknowledged,
Running, Idle), Succeeded or Failed with the exact exit code or signal, or a
not-connected label (Starting, Unavailable or Disconnected, or Awaiting
resources for a resource-blocked row of
[#120](https://github.com/jackgeek/climon2/issues/120)), and list in the
status order of the
[session-status mechanics](../session-status.md#reporting-ordering-and-initial-selection)
([#107](https://github.com/jackgeek/climon2/issues/107)); a row never seen
connected is dropped once its session is proven gone. The monitor's own
enclosing session is not listed at all (owner
decision on [#110](https://github.com/jackgeek/climon2/issues/110),
2026-11-14), which amends the earlier non-selectable "This monitor" row
whose Enter explained why. Its keys come from the input router of
[#109](https://github.com/jackgeek/climon2/issues/109) (INP-02), which uses no timer (owner decision on #109): a lone Escape is
classified by the byte after it, so a cursor key split across host reads,
even right after its Escape, never closes the selector, and Escape closes it
when the next key arrives, which is then routed as itself (Escape followed by
a key in one read behaves the same). The same holds for the key
introduction. Bytes bound for the selected session, a lone Escape included,
go to it at once. Enter selects the highlighted row
([#108](https://github.com/jackgeek/climon2/issues/108)): a connected row not
known to be final is acquired, and a Starting row or an Unavailable row
without a connected client is selected without acquiring
([#110](https://github.com/jackgeek/climon2/issues/110)), as is an Awaiting
resources row (#120); disconnected and
final rows are selected read-only
([#116](https://github.com/jackgeek/climon2/issues/116)). The full selector of
[#113](https://github.com/jackgeek/climon2/issues/113) is implemented: the
always-focused search with its separator, `SkimMatcherV2` ordered-subsequence
matching in row order, typed and pasted search text within `ui.search_bytes`,
Up/Down/PageUp/PageDown without wrapping, the highlight rules for edits and
live updates, row clicks, the wheel, cancelling by a click outside the box
(owner decision on #113), and the key-hint footer, which names only select,
cancel and help (owner decision on #113). Delete
([#117](https://github.com/jackgeek/climon2/issues/117)) is implemented as
[below](#delete-terminate-and-remove). Toasts, their four-row lane below the
selector and the bell
([#115](https://github.com/jackgeek/climon2/issues/115)) are implemented as
[below](#toasts-and-bell). Prefix+j, viewing,
acknowledgement and the host attention reports
([#114](https://github.com/jackgeek/climon2/issues/114)) are implemented as
below. Initial selection
([#266](https://github.com/jackgeek/climon2/issues/266)) selects and
acquires a row at startup without closing an open selector or moving its
highlight.
The [throwaway prototype](https://github.com/jackgeek/climon2/pull/72) is a
primary source, not monitor implementation or real daemon/client acceptance.
Use the [terminal contract](../../protocol/terminal-integration.md) and
[session-status mechanics](../session-status.md) for existing authority and attention rules.
The later [lifecycle specification](lifecycle.md) amends history,
recovery, exit and selector termination/removal, implemented by
[#116](https://github.com/jackgeek/climon2/issues/116),
[#117](https://github.com/jackgeek/climon2/issues/117) and
[#118](https://github.com/jackgeek/climon2/issues/118).

## Key introduction and help

On monitor startup, automatically open a modal key introduction only when
`monitor.show_key_hints` is enabled and the user has not saved **Don't show
again**. Its initial content lists these actions using the actual configured
prefix:

| Binding | Action |
|---|---|
| prefix+x | Exit the monitor |
| prefix+s | Open the session list |
| prefix+j | Jump to the session that needs attention |
| prefix+l | Open the links dialog |
| prefix+c | Send the session's last copy to your clipboard ([#476](https://github.com/jackgeek/climon2/issues/476)) |
| prefix+? | Show this dialog |

Below them it lists the selector's own keys under **In the session list**:
typing or pasting to search, the search's editing keys, Up/Down/PageUp/PageDown,
the select and cancel keys (as the footer names them), Delete (`Del`, or
`Del (fn+⌫)` on macOS, owner decision on #117), clicking a row or outside the
box, and the wheel (owner decision on #113: the footer names only select,
cancel and help, and help lists everything else). It lists the search as
`Type or paste  Search by status, machine and title`, because a search also
matches machine names (see the machine column [below](#selector)).

Between the prefix actions and the selector's keys, when the take-control key
is enabled, it lists that key as `<key>  Take control of the session`, which
is pressed without the prefix. After the selector's keys it lists the links
dialog's keys under **In the links dialog**: `p Pair  d Disconnect  r
Reconnect` and `e Edit  Del Forget  Esc Close`, with Delete as the selector
names it, and the prefix twice for close when Escape is the prefix. On a host
too short to show the dialog whole, its blank separator lines are dropped
first.

Provide an initially unchecked **Don't show again** checkbox. Persist the
selected preference separately from the user's configuration, per climon2 home
across monitor restarts and releases. Closing without checking it keeps automatic
startup display enabled. Report save failures explicitly; never claim the choice
was saved when it was not. Reopening the dialog shows the saved choice and lets
the user reverse it. This preference does not change `monitor.show_key_hints`.

Prefix+? opens this dialog even when key hints are disabled or automatic display
is suppressed. Repeating it while the dialog is open is a no-op.
Provide an explicit Continue/Close action usable with Enter. Escape closes only
when the configured prefix does not consume it; prefix+x still exits.
The dialog owns application input, retains selection/control and leaves
background clients and terminal models updating. It does not resize the
application. Opening over the selector preserves its search/highlight and
returns to it on close. Showing or closing help does not itself acquire a
session or acknowledge attention. Existing modal focus/viewing and stale-input
rules apply.

## Links dialog

**Amended for monitor links** ([#474](https://github.com/jackgeek/climon2/issues/474#issuecomment-7228329441);
implemented by [#512](https://github.com/jackgeek/climon2/issues/512)).
Prefix+l opens the links dialog, a modal box titled `Links`, over a session or
over the selector, with the same input rules as the key introduction; while it
is open prefix+s does nothing, prefix+? opens help over it, and a jump closes
it. Escape, or with Escape as the prefix the prefix twice, closes it, back to
what it covered.

The dialog lists every relay the [hub monitor](../../../../GLOSSARY.md#monitor-links)
remembers, one row each: its name, its state, the release its relay named on
its last link in this run (`-` until then), the address the monitor dials, and
the day in UTC it last linked. The states are `Linked`, `Link lost`, `On hold`,
`Relay full`, `Upgrade` and `Disconnected`, as the selector's labels [above](#selector) map
them, `Pair again` for a relay that no longer remembers this monitor, and
`Dialling` while a dial is under way and until a dial says how it went. A
relay marked as forgotten by its relay shows `Pair again` at once, in every
monitor of the home. A monitor whose link to it is still up keeps listing that
relay's sessions, usable over the link, until the relay closes it. Up and Down
move the highlight. A
detail strip under the table gives the highlighted relay's key fingerprint and
pairing date and, while its link is down, the reason and what happens next, as
the selector's status strip says them. A key bar under that lists what applies
to the highlighted relay: `p` pairs (`p Pair again` for a relay showing
`Pair again`), `d` disconnects while the relay is dialled, `r` reconnects it
while it is disconnected or waiting to be dialled again, `e` edits it, Del
forgets it, and Escape closes. Disconnect and reconnect act at once. With no
relays the dialog says what a relay is and how to get a PIN: run `c2 relay` on
the other machine and press `p` there.

Pair asks for the address that reaches the relay and its PIN, which shows as
one `•` per character typed and is never drawn. A PIN that is not 8 digits,
hyphens and spaces ignored, or a missing address, is refused before anything
is dialled. While it pairs the form says so; a failure names which of the
three happened (unreachable, no invitation open, or the pairing failed) and
the form stays filled to try again. A new relay is then named: the form shows
the name it suggested and its key fingerprint, to compare with the relay's
screen, in a name field that Enter keeps and typing changes. The relay is
remembered under its suggested name meanwhile, with the first free suffix
(`buildbox-2`) when another relay has that name, and Escape keeps that one.
For a relay showing `Pair again`, pair reuses its address and name and asks
only for the PIN.

Edit changes the name and the address in one form, with no PIN; a changed
address is dialled at once while the relay waits to be dialled again. A name
another relay already has is refused, when naming and when editing, and the
form asks for another. Forget asks first, `Forget <relay>?`, saying that its
link closes now if one is up, that its sessions leave the list, and that
linking with it again needs a new PIN, with `[ Cancel ]` focused before
`[ Forget ]`; Tab, Left and Right move the focus, Enter acts on it and Escape
cancels. A change the monitor refuses is said under the table, or in its form.
Every name, address and release is shown as inert text.

While the monitor cannot read the home's pairing store, the dialog and the
status strip carry a notice that names the file and the error, `relay changes
not followed: <error>`: at once for a store found damaged, and after five
seconds of failed looks for one that cannot be opened or read. The first good
look clears it. It is not a link state, and the last good reading stays in use
meanwhile.

Every monitor of a climon2 home has this dialog in full, with the state of
its own links ([#709](https://github.com/jackgeek/climon2/issues/709)). A
change made in another monitor's dialog, or by command, shows here within a
second, and each monitor applies it to its own link. Changes made at the
same moment are applied to the home's remembered relays in the order they
arrive. The edit form writes only the fields its user changed, so a name
changed elsewhere while the form was open stands. An edit, a disconnect or a reconnect of a
relay forgotten meanwhile is refused with `this relay is no longer
remembered`, and forgetting it again succeeds and says nothing.

## Selector

The selector overlays the [host](../../../../GLOSSARY.md#sessions) without resizing the
[session](../../../../GLOSSARY.md#sessions)'s terminal. Its outer box is double-lined,
without captions. Search occupies the first interior line; a single horizontal
separator joins the edges with U+255F and U+2562. Below it are two borderless
columns: effective status on the left and literal title/command fallback on the
right.

**Amended for monitor links** ([#199](https://github.com/jackgeek/climon2/issues/199#issuecomment-7225800159),
item 1; implemented by [#502](https://github.com/jackgeek/climon2/issues/502)).
A [hub monitor](../../../../GLOSSARY.md#monitor-links) lists its
[remote sessions](../../../../GLOSSARY.md#monitor-links) and its
[local sessions](../../../../GLOSSARY.md#monitor-links) in this one list, in
the same order. While the monitor remembers at least one
[relay](../../../../GLOSSARY.md#monitor-links), a third column sits between
status and title: `local` for this machine's sessions, otherwise the name the
monitor knows the relay by. It is as wide as the widest name and shown
literally. A monitor that remembers no relay has no machine column. A remote
session's client runs over a session stream of its relay's link
([#503](https://github.com/jackgeek/climon2/issues/503)), so its row shows the
status that stream reports, Enter selects and acquires it, and Delete offers
what it offers a local row, its Kill crossing the stream. A row whose stream
the relay refuses is `Unavailable`. A relay that refuses the link because the
two share no [link revision](../../../../GLOSSARY.md#monitor-links) has every row without a final outcome say
`Upgrade` ([#199](https://github.com/jackgeek/climon2/issues/199#issuecomment-7225800159),
item 2; implemented by [#508](https://github.com/jackgeek/climon2/issues/508)),
sorting where Disconnected rows sort, until a link to it is established
again.

**Amended for link state** ([#199](https://github.com/jackgeek/climon2/issues/199#issuecomment-7225800159),
items 2 to 4 and 6; implemented by [#511](https://github.com/jackgeek/climon2/issues/511)).
While a relay's link is down, each of its rows without a final outcome
says why in place of its status, sorting where Disconnected rows sort,
until a link to it is established again. Every way a link ends maps onto
one of the first five labels, and a dial its user asked for shows the
sixth until it links or fails:

| Label | The link ended because | What the hub monitor does |
|---|---|---|
| `Link lost` | it was lost, or a dial failed; the relay stopped, restarted for an upgrade, or took a newer connection from this monitor; either end broke the protocol | redials it after the backoff (every minute after a protocol violation) |
| `On hold` | the relay's user cut the link or holds the relay, or another [hub home](../../../../GLOSSARY.md#monitor-links) has it or replaced this one | retries every minute |
| `Relay full` | the relay already links 8 monitors of this climon2 home ([#708](https://github.com/jackgeek/climon2/issues/708)) | retries every minute |
| `Upgrade` | the two share no link revision | retries every minute, until one machine upgrades |
| `Disconnected` | this monitor's user disconnected the relay, the relay no longer remembers this monitor, the relay was forgotten, or the monitor stopped | does not dial it |
| `Dialling` | a dial the user asked for, by reconnecting the relay or pairing with it again, is under way; the links dialog also says it from the start for each relay the monitor dials, which has no rows until it links ([#512](https://github.com/jackgeek/climon2/issues/512), owner decision 2026-11-29) | dials it now |

While the monitor remembers a relay, a **status strip** sits on the row
above the key-hint footer, or on the box's last row with key hints off. While
a row whose link is down is highlighted, it names the relay, the reason and
what happens next: `○ <relay>: <reason>; <next>`, or `○ <relay>: dialling`
while a dial its user asked for is under way, where next is
redialling or retrying every minute with the next attempt in whole seconds,
the machine to upgrade, or that the relay is not dialled until it is
reconnected or paired again. With `Relay full` the reason is followed by
`(see c2 monitor list)`, the one place that lists the home's monitors holding
the relay's slots ([#781](https://github.com/jackgeek/climon2/issues/781),
item 3): `○ buildbox: relay full (see c2 monitor list); retrying every minute,
next attempt in 60s`. A session stream the relay refuses as out of resources
says it the same way in its `Awaiting resources` row's reason: `relay out of
resources (see c2 monitor list)`. Otherwise it shows one state mark per relay, `●`
while linked and `○` while not. Enter on such a row opens its retained
history read-only as for any disconnected row
([below](#confirmed-selection-and-history)): the status slot says the label,
the error slot `<relay>: <reason>` (`<relay>: dialling` while it is
dialled), and the overlay is `Reconnecting...` while the relay is redialled
or dialled, otherwise `Not reconnecting: <relay>: <reason>`. A
relay's name defaults to the host name it suggests inside the encrypted
pairing; the name its user chooses never crosses the link. The selector gains
no link actions: pairing, naming, disconnecting, reconnecting and forgetting
belong to the [links dialog](#links-dialog) and the `c2 monitor` commands
(`pair`, `list`, `edit`, `disconnect`, `reconnect` and `forget`, built by
[#501](https://github.com/jackgeek/climon2/issues/501) and #513). There is no details pane/view, working-directory display, control-elsewhere
suffix, current-session marker or buttons. A distinct highlight
identifies the candidate, not a newly selected session.

When `monitor.show_key_hints` is enabled, show a key-hint footer at the bottom
inside the selector, below the session list. Keep it visible while the list
scrolls or search has no matches. Show the available selector actions using
their actual bindings; configured-prefix actions use the configured prefix.
Do not advertise Escape as cancellation when the prefix consumes it.
Clip hints safely to the available display cells without wrapping into the list
or changing application geometry. When hints are disabled, omit the footer
and its reserved space; bindings and selector behavior remain unchanged.

Use the latest nonempty daemon title, otherwise command plus arguments.
No menu [GUIDs](../../protocol/TERMS.md#guid) are displayed. Future user-assigned names must appear alongside
titles and participate in search when naming ships; this release adds neither
naming nor persistence. Duplicate labels are deliberately not distinguished by
working-directory details.

Rows follow the existing effective-status/time/internal-GUID order.
Opening starts with empty search and highlights the selected session if present,
otherwise the first row. Opening an already-open selector is a no-op.
Search is always focused; Tab/Shift+Tab do nothing. Typing, Backspace and
Left/Right/Home/End edit it. Up/Down and PageUp/PageDown navigate the highlight,
without wrapping, and keep it visible. Enter confirms the highlight from search.
Clicking a row only highlights it; wheel scrolls the list without selecting.
Delete opens the termination/removal confirmation below, not search editing.

Search is case-insensitive ordered-subsequence matching against one string:
displayed status (including failure details), one space, then the displayed
title/command fallback. With a machine column the string is status, one space,
machine, one space, then title, so searching a relay's name finds its sessions. Hidden command arguments are not searched separately.
All query characters must occur in order across that text; nonmatching
characters are skipped. For example, `bld` matches `Build`, `blr` matches
`Build Replica`, and `Fo Br` matches `foo bar`. Matches may span the status/title
boundary: `rgb` matches a `Running` session titled `Build`. Spaces in the query
participate in matching.
Exact substrings also match. Query characters cannot be reordered, substituted
or absent.
Use `fuzzy-matcher`'s `SkimMatcherV2` for this ordered-subsequence matching, not
trigram similarity or edit-distance typo matching. There is no similarity
cutoff or special short-query rule. Match scores never change the
status/time/internal-GUID order.
Status matching uses the effective display state (for example Disconnected),
not a stale underlying activity status. Search changes retain a still-matching
highlight, otherwise highlight the first match. Clearing search does not resurrect an old
highlight. Bracketed paste inserts search data only: line breaks/tabs become
spaces, other controls are discarded, and pasted commands never execute.
Session-provided text remains inert, with
[display-cell](../../protocol/TERMS.md#display-cell)-safe clipping.

Status/title/discovery changes apply while the selector is open. Reordering
preserves highlighted identity. Except for confirmed Delete's fallback below,
if an asynchronous update removes that row or its search match, clear the
highlight and require explicit navigation/click
before Enter can select another row. Retained disconnected rows stay listed.
Menu input never reaches the application, acquires control or acknowledges
attention merely through highlighting.

Ordinary Escape cancels without changing selection or held control. Configured
prefix handling runs first. When Ctrl+[ is the prefix, bare Escape waits and
cannot cancel: the developer accepted this limitation, with no alternate
selector-cancel action. Prefix+x remains exit, prefix+j remains dynamic attention
navigation, and prefix+? opens the key introduction/help dialog.
Keep the existing literal-prefix, paste, fragmented-input and stale-input rules.

## Confirmed selection and history

Enter captures the exact highlighted identity. A connected nonfinal session
is explicitly selected/acquired as needed, then restored and painted under
the existing [readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts) barriers.
Attention acknowledgement still waits for ready, unobstructed presentation.
Control retained by other monitor clients is not released merely by switching.

Enter on a disconnected or definitive final session explicitly opens its retained
history read-only, without acquisition. Chrome says Disconnected, Succeeded or
Failed, including the actual known exit code or signal for failure.
Succeeded is a display label for existing `completed`, not a new daemon status.
Missing cache is explicit; never invent terminal content or a final result.
The agreed [operational limits](operational-limits.md) shorten already-
captured history to its newest page under pressure, never erase that page
entirely or silently evict live clients. Resource-blocked sessions stay visible.
History inspection cannot accept application input or acknowledge attention.
Disconnected history overlays exactly `Reconnecting...` while passive recovery
is scheduled or active; permanent rejection instead shows a disconnected/error
overlay. On reconnect, remove that overlay and show the non-controller
[placeholder](../../../../GLOSSARY.md#attachment-and-control) until explicit acquisition.
There is no connected revoked-cache inspection route or prefix+h/prefix+r binding.

An unavailable/disconnected target during switching never redirects acquisition
or buffered input to another session. Preserve selection through loss,
completion, revocation and failed acquisition. The monitor remains open through
empty startup, all-unavailable and all-final states, continuing discovery.
There are no selector create/rename actions.

## Delete: terminate and remove

The [lifecycle decision](lifecycle.md#selector-delete-terminate-and-remove)
explicitly reopens the planning map's earlier selector killing/removal exclusion.
[#117](https://github.com/jackgeek/climon2/issues/117) implements this section
with these owner decisions: only forward Delete (`CSI 3 ~`) opens the
confirmation; Tab and Left/Right move its focus, Enter activates and Escape
cancels; either decision returns to the selector, a confirmed one showing the
row as pending termination; inside it prefix+x exits, prefix+j cancels it and
jumps, and prefix+s and prefix+? do nothing; a session whose daemon discovery
proved gone is offered Remove, as a final one is (owner decision on #116). The
monitor's own enclosing session is not listed, so Delete never reaches it: spec
#73's scenario deleting it through a Kill-only instance is dropped (owner
decision, 2026-11-16). The exact strings are in the
[monitor README](../../../../crates/climon2-monitor/README.md#on-screen-strings).
Delete captures the highlighted session's immutable GUID and opens a modal
showing its title and state. Default to **Cancel**; offer **Terminate and remove**,
or **Remove** when already final. Cancel/Escape changes nothing and sends nothing.
Reordering cannot retarget the dialog, and modal input never reaches a session.
Completion while the dialog is open may skip Kill, never change its target.

After confirmation, keep a pending row while unrelated sessions remain usable.
Suppress duplicate pending Kill operations. Use the existing
[Kill](../../../../GLOSSARY.md#attachment-and-control) semantics; concurrent kills join
termination without restarting grace. Remove only after authoritative final
outcome or successful Kill establishes termination, then release deliveries/
handles and complete local instance cleanup/thread join. Final rows skip Kill,
not cleanup. Stalled cleanup follows bounded whole-process fail-stop.

Rejection/failure keeps the row with an error. A lost response is unconfirmed:
recover passively without replaying Kill; later definitive completion may
satisfy confirmed removal intent. Discovery disappearance is not completion.
Dismiss the GUID and discard its retained cache for this run only; discovery
must not re-add it in the same run. Do not delete diagnostics/installations or
persist dismissal across starts.

Removing the selected row selects the row at its old index, or the previous row
if last; none remaining shows the empty state. This fallback changes highlight/
selection only, never acquires control or routes input. Explicit Enter is needed
to acquire another session. Removing another row preserves selected identity.

## Toasts and bell

Use the existing once-per-unviewed-episode/final-outcome notification rules.
The selected terminal continues updating under the modal selector, while
[viewing](../../../../GLOSSARY.md#status-and-attention) and application keyboard focus
remain gated. Nonmodal toasts retain the existing viewing/gesture semantics.
Highlighting, opening, dismissing a toast and host focus do not acknowledge
attention. Closing or cancelling the selector back to the session does, once
it is ready and unobstructed (Confirmed 2026-11-08; spec #73).

A toast appears bottom-right outside selector hit targets, in a stable lane:
the selector always leaves the host's bottom four rows to toasts, shrinking by
them (owner decision on #115). Only needs-attention toasts carry the hint
row.
Its yellow border draws clockwise from the top-left across top/right/bottom/left;
the title appears after the border completes. Main content is just the session
label. Width is at most 40% of host width, with one-line display-cell-safe
ellipsis on overflow. Height is three rows including border, or four rows when
`monitor.show_key_hints` adds a separate configured-prefix+j hint row.
The hint describes dynamic newest attention, not the toast's fixed session.

On disappearance, title and optional hint fade to the toast background,
then the border erases in the same clockwise order. Clicking starts dismissal
without selection, acquisition or acknowledgement. During early dismissal,
erase only the border already drawn. Distinct eligible episodes queue and
repeated requests within a pending episode do not duplicate notifications.
The queue holds three toasts, the one shown among them; when more arrive, one
extra toast says `More events occurred. Check sessions list` in their place,
without a hint, and nothing fails a connection (owner decision on #115).
No toast announces a final outcome the monitor already knew at startup or at
its first connection to the session: only one learned after the row was seen
running (owner decision on #115).
Animation never blocks session switching, selector input, resize or exit.

### Clipboard copy toasts

**Implemented ([#476](https://github.com/jackgeek/climon2/issues/476), owner
decisions of 2026-11-29 and 2026-11-30).** Every
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) a connected
session reports raises a toast through the same queue, viewed or not, with
no deduplication. Its title names the session and the size, never the copied
text: `<label>: copied <size>`, the size in bytes below 1 KiB (`512 B`) and
otherwise in KiB to one decimal place (`1.2 KiB`, `64 KiB`). Its hint row
says how to send it: `<prefix> then c sends it to your clipboard` for the
active session (the selected one, or the selector's highlighted row while
the selector is open), and `select it and press <prefix> then c` for another
one. A copy too large to offer toasts `<label>: copy too large to offer
(over 64 KiB)`, with the row `the previous copy is still available` when the
session still holds one. `monitor.show_key_hints` false drops the key hints,
not that row. Prefix+c's `Sent to your terminal's clipboard` is a notice in
the top row's error slot, like prefix+j's, not a toast. Every session's
copies toast this way: there is no setting that lets a copy reach the
host's clipboard without prefix+c (pass-through was removed on 2026-11-30).

Accepted prototype timings are 400 ms drawing, 2 seconds title hold,
300 ms text fade, then 400 ms erasure, and the monitor uses them (#115). The
hold starts when the frame showing
the full title has finished writing to the host (owner decision on #115,
2026-11-17). These are visual trials;
final operational/rendering/queue budgets are specified in
[operational limits](operational-limits.md#ui-sampling-and-responsiveness).
Too-small screens remain explicit, retain clients/control/models and global
commands, and never send invalid application geometry or buffer input.

`monitor.bell` is boolean, default true. It controls one
[host bell](../../protocol/monitor-host/bell.md) when each toast's full title is
first shown, once that frame has been written to the host, including initial
and queued presentations, not every frame, resize, hint change, dismissal or
coalesced request, and not for a toast dismissed before its title showed. Missing file/object/field uses the default.
Read one [climon2-home](../../../../GLOSSARY.md#installation)
[TOML](../../protocol/TERMS.md#toml) snapshot before terminal setup; wrong types/null,
duplicate known fields or unreadable/malformed input fail explicitly.
Unknown/unrelated settings are ignored. There is no live reload.
Disabling bell changes neither visual toasts nor host program-status reports.
Host settings determine whether a bell is audible.

## Monitor-to-host attention

The monitor generates its own [OSC](../../protocol/TERMS.md#osc) 7501
[reports](../../protocol/README.md#monitor-to-host-status-and-bell),
not raw session-output forwarding. Advertise pending attention while any
currently connected session reports `needs_attention`, regardless of toast
visibility/dismissal. Exclude acknowledged, disconnected and final reports.
Use root `blocked`/`kind=question` while pending, `working` while monitoring
without pending attention, and root `clear` on orderly exit.
Report initial state and changes only; no heartbeat or capability query.
These reports neither acknowledge sessions nor amend the enclosing daemon
[FSM](../../protocol/TERMS.md#fsm). The monitor sends them
([#114](https://github.com/jackgeek/climon2/issues/114)); the root `clear`
follows the host's release on exit.

## Automated acceptance obligations

Later implementation must test real monitor input/terminal behavior, not just
the prototype's synthetic state: exact borders/columns and search cursor,
bottom key hints enabled/disabled (including reclaimed list space, scrolling,
empty search results, configured bindings and narrow-screen clipping),
literal labels and Unicode clipping, exact and fuzzy filtering (including
Unicode, short queries and unchanged ordering), editing/paste isolation,
identity-preserving reorder/removal, explicit confirmation and switch races,
readiness-gated acknowledgement, disconnected/final read-only history,
truthful result/no-cache display, resize/too-small/global progress,
toast ordering/fade/dismissal/coalescing, once-per-presentation bell and startup
configuration validation/snapshot, and transition-only OSC reports/cleanup.
Include default-Cancel immutable-GUID Delete, completion/reordering races,
duplicate suppression, rejection/lost response without Kill replay, definitive
termination and local cleanup/join before dismissal, no same-run rediscovery,
non-acquiring fallback, and prohibited connected revoked-cache inspection.
Include startup help with hints enabled/disabled and suppression saved/unsaved,
the four actual-prefix bindings, reversible suppression across restarts and
releases, explicit save errors, and prefix+? despite either suppression.
Cover repeated help, Enter/Escape/prefix handling, underlying selector
search/highlight preservation, background progress, and modal input isolation
without implicit acquisition or attention acknowledgement.
The agreed [acceptance matrix](acceptance.md) assigns final scenarios
and evidence layers for #62. The crate READMEs map tests to its scenarios, and
[release qualification](https://github.com/jackgeek/climon2/issues/122)
records each release candidate's conformance against it; no release's
conformance is claimed here.
