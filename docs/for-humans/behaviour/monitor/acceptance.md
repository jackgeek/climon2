# Monitor acceptance criteria

**Status: developer-confirmed specification for
[Define automated monitor acceptance criteria](https://github.com/jackgeek/climon2/issues/62),
not implementation or executed acceptance evidence.** The
[monitor](../../../../GLOSSARY.md#sessions) is the walking skeleton of
[#74](https://github.com/jackgeek/climon2/issues/74) with discovery, passive
clients and the basic selector of
[#106](https://github.com/jackgeek/climon2/issues/106), the row statuses,
final outcomes and status order of
[#107](https://github.com/jackgeek/climon2/issues/107), the selection,
control and painting of [#108](https://github.com/jackgeek/climon2/issues/108),
the input router of [#109](https://github.com/jackgeek/climon2/issues/109) and
the switching, revocation and take-control key of
[#110](https://github.com/jackgeek/climon2/issues/110),
and the initial selection of
[#266](https://github.com/jackgeek/climon2/issues/266), moved there from
#107, and the later monitor tickets
[#111](https://github.com/jackgeek/climon2/issues/111) to
[#121](https://github.com/jackgeek/climon2/issues/121): paste, mouse and focus,
the history viewport, selector search, viewing and the attention jump, toasts
and the bell, the disconnection, read-only history and passive recovery of
[#116](https://github.com/jackgeek/climon2/issues/116), Delete, the
coordinated shutdown and exit status of
[#118](https://github.com/jackgeek/climon2/issues/118), memory accounting,
admission and the measurement job, whose cases are mapped in the crate
READMEs' scenario-to-test tables.
The daemon wire is implemented. Packaged
[client libraries](../../../../GLOSSARY.md#sessions) implement their bootstrap and
description ([#75](https://github.com/jackgeek/climon2/issues/75)), their
local instance lifecycle
([#85](https://github.com/jackgeek/climon2/issues/85)), passive monitor
connections ([#93](https://github.com/jackgeek/climon2/issues/93)), control
and display ([#94](https://github.com/jackgeek/climon2/issues/94)), status,
viewing and acknowledgement
([#95](https://github.com/jackgeek/climon2/issues/95)), and Command final and
Kill ([#96](https://github.com/jackgeek/climon2/issues/96)),
which the monitor loads (#106); the client executable loads its own release's
library for `c2 kill`
([#100](https://github.com/jackgeek/climon2/issues/100)), the LIB-01 and LIB-02
executable cases, and for ordinary attach
([#101](https://github.com/jackgeek/climon2/issues/101)), the COM-01 Monitor
parity case, with its derived viewing and acknowledgement
([#102](https://github.com/jackgeek/climon2/issues/102)), the STA-08
ordinary-attach case. Session daemons speak only the frozen hello and daemon
wire revision 1 since the private post-hello protocol was retired
([#104](https://github.com/jackgeek/climon2/issues/104)), the COM-01
Contract after retirement case, mapped in the core, daemon and packaged-test
READMEs. The Library layer's
[second-release fixture](../../../../GLOSSARY.md#testing)
([#97](https://github.com/jackgeek/climon2/issues/97)) runs both releases'
libraries in one process, against sessions of each release's own daemon, for
LIB-01 and LIB-03. Kept-session
creation is implemented; its HDL-01 Contract cases and its Monitor-layer cases
through the packaged CLI are mapped in the daemon and packaged-test READMEs,
and its monitor-row case in the monitor README. Resolving this
specification does not pass a [release gate](../../../../GLOSSARY.md#testing).
[Release qualification](../../../../GLOSSARY.md#testing)
([#122](https://github.com/jackgeek/climon2/issues/122)) records every
scenario case's evidence with the candidate artifacts, as
[distribution](../../distribution.md#release-qualification) describes.

This document specifies evidence for the agreed thread-based Ratatui monitor.
Read the [domain glossary](../../../../GLOSSARY.md), [technical terms](../../protocol/TERMS.md)
and [protocol reference](../../protocol/README.md) together with it.
The owning specifications below supply exact values and behavior; this matrix
does not introduce another protocol, compatibility policy or configuration.
Later lifecycle amendments supersede earlier startup reranking and
connected-revoked history proposals.

## Evidence policy

Every scenario has a stable ID, source links, setup/action, observable result
and required evidence layers. Source links in each section apply to every row
in its table. Scenarios may share one test when all their outcomes are asserted;
splitting a scenario preserves its ID through named cases. Tests must fail when
the promised behavior is absent, not merely check constants or helper output.

| Layer | Required meaning |
|---|---|
| Contract | Deterministic behavior through the relevant public boundary, including daemon transitions, numerical boundaries and rejection. Pure state-machine tests supplement integration. |
| Library | Actual packaged production libraries loaded through the published [C ABI](../../protocol/TERMS.md#c-abi), not direct Rust calls, static linking or a mock function table. |
| Monitor | The actual packaged Ratatui monitor, reached through its public command and driven through a [PTY](../../protocol/TERMS.md#pseudo-terminal-pty), with real libraries and [session daemons](../../../../GLOSSARY.md#sessions) for normal paths. |
| Fault | Clearly labelled adversarial peers/libraries or narrowly scoped test-only hooks for otherwise impractical malformed input, timing, exhaustion, panic or native failure. |
| Measure | Reproducible resource, startup and sustained-display measurements tied to the tested artifacts and declared environment. |
| Docs | Existing documentation checks plus review of schema, examples, reachability and implemented/planned status. This proves no runtime behavior. |
| Host manual | Only host-native selection/copy limitations that cannot honestly be automated. Record the host, gesture, observed result and limitation separately. |

Multiple layers in a row are cumulative. A fault substitute cannot establish
successful production-library loading, compatibility or real rendering.
Use real-artifact cases as well as adversarial cases. Test hooks must not ship
in release artifacts. Native crash/abort cases run the monitor in a disposable
process: the monitor and every hosted client may fail together. Never assert
process-isolated client survival or invent an ordinary-session survival promise.
Installed libraries are trusted native code, not sandboxed by identity checks.

The terminal oracle combines expected visible cells/history/cursor/modes,
captured application input and host-output side effects as applicable.
Fixture expectations must be independently specified; comparing the monitor
with another invocation of its own renderer is insufficient. Do not require
byte-for-byte equality of entire host escape streams when several correct
paint sequences exist. Check exact bytes where the contract requires them.
Use deterministic clocks, controlled scheduling and bounded waits for races;
real-load latency measurements remain separate from simulated time.

The redesigned interface's animations (drawer slides and fades, toast draws
and fades) are proven in two parts. The terminal oracle checks each
animation's end state and side effects: the cells left on screen, how often
the session is resized, the bell, and where input during the animation went.
The frames in between, their timings and skipped frames are proven by the
monitor's pure tests with an injected clock, as a supplement. The packaged
monitor has no test clock, so no Monitor-layer test waits for a frame.

Focused deterministic and packaged-monitor scenarios run for relevant changes,
on x86-64 GNU/Linux. Every scenario in this matrix is neutral: no climon2
source decides its outcome differently on macOS, so its Linux run proves it,
and a pull request runs none of them on macOS. macOS runs its smoke test and
its one **platform scenario**, a whole-product scenario only macOS has:
Apple's vim and `less` in a session (`climon2-e2e/tests/scenarios_macos.rs`).
A push to `main` still runs every scenario on macOS
([What CI runs](../../development.md#what-ci-runs)).
Before release, require the complete supported-architecture conformance matrix,
native-fault evidence and operational measurements for the exact candidate
artifacts. Dedicated heavy jobs are allowed; an older build or informal demo
cannot discharge the gate. Qualify actual runtime behavior on x86-64 GNU/Linux
(Ubuntu 24.04) and on both supported macOS arm64 and x86_64 architectures; the
[Linux decision](https://github.com/jackgeek/climon2/issues/125) added Linux.
Cross-compilation alone proves no runtime support.

Windows (agreed, partly implemented,
[#216](https://github.com/jackgeek/climon2/issues/216),
[#327](https://github.com/jackgeek/climon2/issues/327)): the monitor and the
client library are full peers in the first Windows release, so x86-64 Windows
MSVC on `windows-2025` becomes a fourth qualified platform. Every monitor,
client-library and detached `exec` scenario runs in the Windows Test job, and
the programs inside its sessions run under `pwsh`. Since the Windows switch
([#1663](https://github.com/jackgeek/climon2/issues/1663)) that job runs on a
push to `main`, a tag and a release, in release qualification, and on a pull
request that changes a test file only Windows compiles
([#2009](https://github.com/jackgeek/climon2/issues/2009)); any other pull
request runs Windows's smoke test and, when its change affects Windows,
Windows's platform scenarios instead, the whole-product scenarios only Windows
has (`climon2-cli/tests/scenarios_windows.rs` and
`scenarios_windows_relays.rs`). Terminal-facing monitor
scenarios (rendering, input routing, resize, the selector, toasts, the bell
and attention reports) run under both
[Windows host models](../../windows/qualification.md#host-models);
every other scenario runs under the Windows Terminal model only. A scenario
Windows cannot pass needs an explicit documented decision, as in the Windows
foundation. The release checklist items `WINM-13` to `WINM-16` cover the
monitor in both real hosts.

## Retired and amended scenarios

A retired scenario's ID is never reused. These were retired when the
redesigned interface's scenarios were written
([#619](https://github.com/jackgeek/climon2/issues/619)):

| Retired | What it covered | Replaced by |
|---|---|---|
| SEL-01 | The selector's layout | DRW-02 |
| SEL-02 | Selector search, navigation and live updates | DRW-03, DRW-04, DRW-06 |
| SEL-03 | Enter and cancel in the selector | DRW-03, DRW-07 |
| HLP-01 | The key introduction and its saved suppression | KEY-08, KEY-10 |
| HLP-02 | The key introduction as modal help | KEY-03, KEY-04 |

The same change amended INP-01, INP-05, CTL-02, NOT-02, NOT-03, CFG-01 and
CLP-01 to CLP-03 to state the redesigned interface: the command registry's
keys, the take-control key `t`, toast placement, the `tui` settings and
`Ctrl+Y` for the copy.

Specifying the links dialog
([#838](https://github.com/jackgeek/climon2/issues/838)) amended KEY-04, so
that a modal element's own commands act and the palette opens over the links
dialog, and CHR-06, so that a click on the links slot opens the dialog. It
also moved the session-list key to `Ctrl+G` and prefix `G`, so every default
key meets KEY-11.

The owner's decision of 2026-12-17
([#1211](https://github.com/jackgeek/climon2/issues/1211)) reopened the
[links slot](chrome.md#the-links-slot) and amended LNK-07: the slot shows
where the selected session comes from, where it showed which relays were
linked and named the first one down.

The [owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)
moved annotation editing from a drawer at the bottom of the host into the
status drawer, which grows downward as the annotations editor, and retired the
term "annotations drawer". It amended ANN-01 to ANN-03, ANN-08, CHR-04,
CHR-06, CHR-08, CHR-12, KEY-04, TST-03 and LNK-04 to match. The owner's
answers of 2026-12-11 on that ticket further amended ANN-01 and ANN-02: under
8 rows the note is one line, under 5 rows the editor's commands are
unavailable with `Host too small`, the half-height cap limits only the note,
and the border drops the palette hint while the editor is open.

The owner's further answers of 2026-12-11 on #861 amended ANN-01, so that the
chrome-off status bar also hides its palette hint while the editor is open,
and ANN-02, so that on a 5-row host a message replaces the note line until the
next keypress. They added ANN-09: a host that shrinks under 5 rows closes the
editor as Escape does, with a `Host too small` notice toast.

The owner's decisions of 2026-12-11 on the TUI redo
([#845](https://github.com/jackgeek/climon2/issues/845)) added ANN-10: a host
that shrinks under 5 rows while a failed save's draft is pending keeps the
editor open with the draft, holds the `Host too small` toast back, and shows
the editor again when the host grows. They amended SET-07, so that a failed
write of `keybindings.toml` shows only on the key bindings screen, with no
toast, while the preferences file keeps its notice toast; KEY-10, so that the
first-run toast counts as shown once its title has been drawn, not after its
hold; and KEY-05, so that Send prefix to session and Send next key to session
stay available with the small sessions drawer focused and act on the selected
session, not the highlighted row. A further decision the same day amended ANN-10: at 4 rows the
editor shows the status bar, the field being edited and the message line.

The owner's decision of 2026-12-16
([#1203](https://github.com/jackgeek/climon2/issues/1203)) amended ANN-03, so
that a colour is saved the moment it is chosen, with no preview, and limited
ANN-04, ANN-06, ANN-07 and ANN-09 to the name and note where they describe a
draft, which the colour no longer has.

The owner's decision of 2026-12-17
([#1210](https://github.com/jackgeek/climon2/issues/1210)) gave sessions all
16 ANSI colours. It amended ANN-03, so that the picker has seventeen choices in two
rows; ANN-02, so that where the extra row does not fit the separator goes
first, then a message takes the note line's place; ANN-10, so that a 4-row
host shows both rows of the picker; and CHR-09 and CHR-10, so that they cover a
black and a bright black session.

The owner's decision of the same day on
[#1250](https://github.com/jackgeek/climon2/issues/1250) amended CHR-08 to say
which cells of a reversed status bar are not reversed.

The owner's decision of 2026-12-12 on
[#858](https://github.com/jackgeek/climon2/issues/858) amended DRW-01 and
DRW-11: the large sessions drawer opened while the drawers are hidden covers
the full-width session and does not narrow it, so neither opening nor closing
it resizes the session. Before, opening large from hidden first narrowed the
session to its small-drawer width and closing widened it again.

The owner's decision of 2026-12-17 on
[#974](https://github.com/jackgeek/climon2/issues/974) amended SET-06 and
SET-07: a preferences file that counts as missing is kept as a backup before a
save replaces it, and a save never lowers `version` or changes what another
release wrote.

The owner's decisions of the same day on
[#975](https://github.com/jackgeek/climon2/issues/975) amended SET-07 and
SET-08 to hold the saved key bindings file to the same rules, and keep the
start-up notice for a key this release cannot bind. SET-08 also says that a
reset removes an entry the monitor ignores, as
[saved files](saved-files.md#the-saved-key-bindings-file) already said of every
entry, and KEY-13 covers the keyboard design's list of commands.

The owner's decision of 2026-12-17 on
[#1259](https://github.com/jackgeek/climon2/issues/1259) amended SET-06 and
SET-08: a file that is there but cannot be read no longer counts as missing.
It is waited for as a key file is, and then that run uses the defaults, says
so and never replaces the file.

The owner's decision of 2026-12-17
([#1274](https://github.com/jackgeek/climon2/issues/1274)) amended KEY-02,
LNK-03, SET-02, SET-03, SET-04 and SET-08: key bindings stay out of
`config.toml`, apart from the escape prefix and the take-control key. The
`tui.keys.bindings` setting is gone, and a command's keys are its defaults
with the saved key bindings file's entries over them. Before, the setting
gave a command its keys, a mistake in it stopped start-up, and a saved entry
won over it.

Giving the TUI the web view's look
([#1455](https://github.com/jackgeek/climon2/issues/1455), from the map
[#1284](https://github.com/jackgeek/climon2/issues/1284)) amended CHR-01 to
CHR-08, CHR-10 and CHR-11 to CHR-14; DRW-01 to DRW-06 and DRW-08 to DRW-10, DRW-10
restated unchanged; KEY-01, KEY-04, KEY-06 to KEY-09, KEY-11 and KEY-12;
ANN-01 to ANN-05, ANN-07, ANN-08 and ANN-10; STA-09; TST-05 to TST-08; LNK-02,
LNK-03, LNK-05, LNK-06, LNK-08 and LNK-09; NOT-03, for the jump's new key, and NOT-04; CLP-01, CTL-02 and FOC-02;
TRM-01 to TRM-05 and TRM-10; INP-01 and INP-05; REC-02; SET-01, SET-03,
SET-05 and SET-06; and the terminal harness row. The sessions drawer gained
three-line rows framed like a tab and a collapsed state, the sessions list
four columns; the annotations editor moved under the session and resizes it;
only `Needs attention` is solid and a remote machine is a chip; dialogs share
one gray rounded frame with buttons that take the focus; each command has one
default key; the placeholder became the take control screen. It added DRW-12
and DRW-13 (the collapsed drawer and the out-of-sight cue), KEY-14 and KEY-15
(areas and the pending-prefix cue), CLP-04 and CLP-05 (text selection and
Snapshot mode), INP-06 (dropped keys) and STA-10 (the machine chip cannot be
imitated). It is built. Windows is proven by
[#1471](https://github.com/jackgeek/climon2/issues/1471) and [#1509](https://github.com/jackgeek/climon2/issues/1509).

Measuring the drawer fades
([#946](https://github.com/jackgeek/climon2/issues/946)) gave CHR-12 the
Measure layer that [#860](https://github.com/jackgeek/climon2/issues/860)
asked for: fades at the frame cap stay cheap on a large host with many
sessions, and are skipped once a frame overruns.

## Entry and discovery

Sources: [planning map and command spelling](https://github.com/jackgeek/climon2/issues/57),
[ownership](https://github.com/jackgeek/climon2/issues/58),
[startup and discovery](../../protocol/README.md#startup-and-control),
[status ordering](../session-status.md#reporting-ordering-and-initial-selection),
[discovery budgets](operational-limits.md#discovery-loading-and-start-scheduling),
and [selection lifetime](lifecycle.md#monitor-and-selection-lifetime).

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| ENT-01 | Start `c2 monitor` and `c2 m` from an installed release with equivalent settings and sessions. | All open the same real monitor behavior; the launcher/install route is exercised, not a renderer fixture. | Monitor |
| DSC-01 | Start with sessions having distinct creation times, effective statuses, change times and tied values; delay passive metadata. | Starts are bounded newest-created-first with ascending full [session ID](../../../../GLOSSARY.md#protocol-and-plugin-concepts) ties. Initial selection is the first eligible status/time row after bounded collection, not newest-created or first-connected; uncertainty is explicit. | Contract, Monitor |
| DSC-02 | Initially stall newer sessions or one release, then let work progress. | Older sessions/other releases get fair first-start progress; selector and exit remain responsive. Every live session is scheduled, never silently capped or omitted. | Monitor, Fault |
| DSC-03 | Start empty, add sessions continuously while the sessions drawer, the take control screen or the live display is active, and request discovery during a pass. | Immediate initial discovery; subsequent pass starts one second after completion, without overlap. New sessions get passive clients automatically; starting/retained clients are reused, and selection does not move. | Contract, Monitor |
| DSC-04 | Supply malformed/oversized metadata, mismatched hello IDs, slow/dead probes, inaccessible discovery and uncertain disappearance. | Validate metadata and the frozen two-second hello deadline with bounded probes. Report incomplete discovery/availability truthfully; do not delete metadata, label uncertainty as death, or tear down established clients on discovery evidence alone. | Contract, Monitor, Fault |
| DSC-05 | Reorder rows or lose/revoke/fail/complete the pinned selected target before or after [readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts); make every row final/unavailable. | Preserve selected/highlighted identity, never acquire a replacement or redirect input automatically. Empty/all-final/all-unavailable monitor stays open and continues discovery. | Monitor, Fault |
| DSC-06 | Discover nested/controlled-elsewhere sessions in independent resolved homes and exercise CLI list/attach/kill discovery after shared extraction. | Include every eligible live session in the correct home; shared discovery returns structured pass outcomes without owning caller scheduling/presentation. Existing CLI discovery behavior remains unchanged. | Contract, Monitor |

## Ownership and control

Sources: [startup/control and retained clients](../../protocol/README.md#startup-and-control),
[retained control](../../protocol/README.md#retained-control),
[membership and succession](../../protocol/daemon-client/README.md#membership-and-succession),
and [coherent readiness](../../protocol/terminal-integration.md#host-canvas-geometry-and-coherent-readiness).

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| CTL-01 | Discover sessions already controlled elsewhere and a detached session; start background clients and open/browse/cancel menus. | Passive registration never briefly acquires control, never acquires a detached session by registration alone, and is not an [attachment](../../../../GLOSSARY.md#attachment-and-control). Core metadata flows before control. | Contract, Library, Monitor |
| CTL-02 | Switch from the sessions drawer to another session and back: with nobody having controlled the session left, and after another client controlled it. Select a row whose client is not open, with Enter and by a selection that falls to it, and let its client open; repeat with another row selected before it opens. Take control with the take-control key (`t` by default, SET-05) on the take control screen, and let another client take control of the selected session; run Take control from the palette elsewhere. | Switching away [yields](../../../../GLOSSARY.md#attachment-and-control) the session left; the monitor holds nothing of it from then on. Whenever the monitor comes to show a session it takes control of it afresh, whoever controls it and whether or not this monitor yielded it (owner decisions, 2026-12-22): Enter or a click in the sessions list, the switch keys, the attention jump, a selection that falls to the session because the row selected went away, and the client of the selected session opening, with no key pressed, where the row was Starting, Awaiting resources or Unavailable, or its connection was lost ([#1963](https://github.com/jackgeek/climon2/issues/1963)). One no longer selected as its client opens is left alone. The terminal monitor sends no [Retake](../../../../GLOSSARY.md#attachment-and-control). Last accepted acquisition wins. The take-control key acts only on the take control screen; elsewhere Take control is unavailable with `Only on the take control screen`. Revoked selection shows the [take control screen](../../../../GLOSSARY.md#attachment-and-control), not current cached output or live core mirroring; no automatic retake. Rewritten by [ADR 0019](../../../adr/0019-control-follows-showing.md) ([#1310](https://github.com/jackgeek/climon2/issues/1310)): switching no longer keeps control in the background. | Contract, Library, Monitor |
| CTL-03 | Update title/status/progress/notifications before control, while background, under menus and after revocation. | Required supported core reports remain ordered and independent of screen access. Unsupported/unset/empty/stale values stay distinct; title fallback remains usable without optional support. No plugin endpoint is required. | Contract, Library, Monitor |
| CTL-04 | Depart a controller with remaining attachments and passive registrations; race promotion with Leave and committed Kill. | Most-recent controlling attachment has priority, then newest accepted passive registration. A monitor promoted for a session it is not showing yields at once, without selection/input/resize/acknowledgement, and that yield gives it nothing to retake: selecting the session later shows the take control screen until the user takes control (ADR 0019, #1310). With a daemon that lacks `yield-v1`, promotion updates background models as before (CTL-10). Atomic Leave removes membership before succession; termination overrides succession; final-participant leave policy remains applicable. | Contract, Library, Monitor, Fault |
| CTL-05 | Send keys and resize while selected, background, revoked, restoring or unavailable; inject stale authority and superseded restoration. | Only the selected valid controller gets application input/monitor resize. Current complete applied [restoration](../../../../GLOSSARY.md#restoration-and-presentation) permits Ready/resize progress; selected input additionally waits for a coherent usable painted frame. Late authority never re-enables input. Keys typed around a resize of the controlled session reach it in order, each once. | Contract, Library, Monitor, Fault |
| CTL-06 | With `yield-v1` selected, yield a session as its controller with other attachments and passive registrations present, as an attachment that does not control, as the only attachment of an ordinary and of a kept session, and as a passive monitor connection. | The yielding connection stays connected as a [passive monitor connection](../../../../GLOSSARY.md#attachment-and-control) and receives no session output. Control is handed back to the most recently controlling remaining attachment; no registration is ever promoted by a [yield](../../../../GLOSSARY.md#attachment-and-control). With no attachment left the session runs on with no controller, ordinary or kept, and reports `detached` with zero attachments. A passive monitor connection's Yield changes nothing. Input accepted from a controller before its Yield or Leave reaches the command whole, ahead of the next controller's, however late the command reads; it holds the next controller's input up for five seconds at most, and what is left of it is then dropped ([#2251](https://github.com/jackgeek/climon2/issues/2251)). Covers the [session daemon](../../../../GLOSSARY.md#sessions) ([#1308](https://github.com/jackgeek/climon2/issues/1308)) and the client library, which carries Yield and asks for `yield-v1` only where the daemon offers it ([#1309](https://github.com/jackgeek/climon2/issues/1309)); the monitor's cases are CTL-02, CTL-04 and CTL-08 to CTL-10 ([#1310](https://github.com/jackgeek/climon2/issues/1310)). | Contract |
| CTL-07 | [Retake](../../../../GLOSSARY.md#attachment-and-control) a yielded session naming the control period last held: with nobody having controlled it since, after another client controlled it and while one controls it. | Granted at once only while the session has no controller and no control period has started since the named one: Control granted with reason `retake`, then its restoration. Otherwise declined with no effect: no period is used and nothing is revoked. Retake identifies no client: it grants nothing an Acquire would not. Covers the session daemon (#1308) and the client library, which tells a grant from a decline (#1309); the monitor's cases are CTL-02 and CTL-09 (#1310). | Contract |
| CTL-08 | Select another session while the monitor is the only [attachment](../../../../GLOSSARY.md#attachment-and-control) of the session it shows, an ordinary one and a kept one; then exit the monitor. | The session left runs on with no controller and reports `detached` with zero attachments, and the monitor's row for it keeps its title, status and toasts. It receives no input, resize, focus or viewing from the monitor. The monitor's exit ends neither session. | Contract, Monitor |
| CTL-09 | Choose a yielded session while another client controls it. Let another client take the session shown, then lose and restore its connection twice. Show one session in two monitors. Race a switch away and back with the Yield's answer, also while the client has no room for the Yield, and end the connection or the session in between. | A session the monitor comes to show is taken from the client that controls it. A monitor that loses control to another client shows the take control screen and takes nothing back by itself, also as the session's client opens again, until its user chooses the session or takes control, so two monitors on one session settle on the one whose user acted last. The library's declined Retake is never taken for a grant, though the terminal monitor sends none. A grant that arrives before a Yield's answer is not held. Control wanted again is asked for only once the Yield is answered, and the session shows as Acquiring until then. The end of a connection ends its Yield. A session that ends while yielded shows its outcome and its last screen, read-only, with what it printed after the yield, and receives none of its output before that. The last screen brings no control. A monitor that never controlled the session, or whose yielded session another client controlled since, receives none and shows the outcome with no terminal content. A monitor that reads nothing delays neither the session's end nor another connection ([#1913](https://github.com/jackgeek/climon2/issues/1913)). | Contract, Monitor, Fault |
| CTL-10 | Run the monitor against a session daemon that does not offer `yield-v1`: switch away and back, and let the monitor be promoted in the background. | The monitor sends neither Yield nor Retake. It keeps its control in the background until another client takes it, a promotion keeps a background model live, and switching back shows the session at once, as before ADR 0019. | Contract, Monitor, Fault |

## Packaged library qualification

Sources: [embedding and lifetime](../../protocol/library-embedding.md),
[native declarations and compatibility](../../protocol/monitor-client/README.md),
and [runtime evidence](../../protocol/monitor-client/README.md#required-runtime-evidence).

Each supported architecture requires several simultaneous instances sharing
one packaged release and simultaneous independently packaged different-release
libraries. Distinct private-dependency behavior must expose accidental
cross-binding. Qualify each advertised supported revision/capability combination
and the specified rejection surface. Historical releases without this interface
are unsupported cases, not invented positive compatibility evidence.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| LIB-01 | Install several release directories; alter `current`, working directory and ambient search paths; exercise monitor and standalone executable lookup. | Absolute exact-session-release library lookup and executable's same-release sibling lookup prevail. Eager local symbol resolution and release-relative private dependencies avoid cross-binding; same-release instances share one load. | Library, Monitor |
| LIB-02 | Supply missing library/dependency/symbol, wrong release, unsupported revision, malformed description or incompatible architecture. | Explicit loader/identity/interface errors before create/connection; no substituted release or fabricated session completion. Opened handles, including later-rejected ones, stay loaded until process exit. | Library, Monitor, Fault |
| LIB-03 | Run instances with independent homes, native paths, settings, diagnostics and resources; mutate/free accepted caller startup buffers. | Creation copies validated inputs atomically and returns all three handles or none. Native paths survive losslessly; no instance mutates process-global arguments/environment/cwd/signals/standard streams or another instance's state. | Library, Fault |
| LIB-04 | Submit accepted/rejected buffers; retain batches/diagnostics, release through the owning library, race descriptor polling/closure and handle uses. | Accepted data is copied before return; rejected data is not retained. Immutable deliveries/diagnostics retain documented lifetimes; allocator pairing is correct. Borrowed descriptor ownership never transfers; busy destruction fails with live objects/handles. | Library, Fault |
| LIB-05 | Stall one instance/release, fail partial startup, trigger contained panics at exported boundaries and complete normal cleanup. | Other instances progress where safe; bounded submit/drain/release perform no daemon I/O or waits/joins. Owner-thread create/run/cleanup, worker completion, handle release and actual thread join remain distinct. No unwinding crosses the ABI. | Library, Monitor, Fault |
| LIB-06 | Crash/abort in loading or running a library; separately stall a loader/worker/client beyond cleanup budget. | Disposable monitor process reports whole-process failure exposure. Bounded fail-stop for stalls never kills one thread, unloads executing code or reports false joins/detach. Ordinary session survival is not assumed. | Monitor, Fault |

Memory/lifetime evidence must exercise the public interfaces, including release
and destruction sequencing; a successful screenshot or absence of a crash is
not proof of safety. Use applicable allocator/ownership diagnostics and
instrumented fault cases, clearly identifying instrumentation and its limits.
Invalid native addresses and wrong-library handles are not made safe by length
validation and must not be advertised as recoverable input.

## Communication and compatibility

Sources: [frozen hello](../../protocol/daemon-client/hello-request.md),
[daemon wire revision 1](../../protocol/daemon-client/README.md),
[in-process communication](../../protocol/README.md#shared-in-process-communication-contract),
and [native revision 1](../../protocol/monitor-client/README.md).

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| COM-01 | Exchange published hello/wire examples with compatible and incompatible peers; test additive fields/capabilities and required/optional support. | Frozen hello and agreed wire negotiation/intersection/rejection hold; support is never inferred from release identity. Ordinary attach/input/resize/escape/detach/Kill parity is retained. Ordinary attach drops keys typed before its restoration is ready, except that the detach keys detach at once ([#2213](https://github.com/jackgeek/climon2/issues/2213)). | Contract, Library, Monitor, Fault |
| COM-02 | Fragment/coalesce I/O; truncate frames; send wrong direction/type/fields, invalid JSON/text/IDs, unknown native tags or nonzero reserved fields. | Apply each boundary's exact framing, types and rejection/connection effects. Native active-member validation ignores padding/inactive storage; it is not serialized JSON or a wire frame and has no unknown core-tag skipping. | Contract, Library, Fault |
| COM-03 | Exercise every published request/result/event, local acceptance/rejection, queue-full, cancellation, timeout and lost daemon responses. | Rejection consumes no public ID, retains no arguments and produces no later response. Acceptance is not daemon effect. Public-to-wire correlation, ordering and exactly stated outcomes remain truthful; indeterminate work is never replayed. | Contract, Library, Monitor, Fault |
| COM-04 | Transfer arbitrary binary Input/Display including literal `00 ff 41`, embedded [NUL](../../protocol/TERMS.md#nul), invalid [UTF-8](../../protocol/TERMS.md#unicode-and-utf-8), and fragmented payloads. | Binary bytes survive unchanged at their boundaries. Text/native paths follow their own validation. Invalid application UTF-8 alone is not a protocol error; no implicit C-string truncation. | Contract, Library, Monitor |
| COM-05 | Race grants, restoration begin/chunks/end, geometry, metadata and operation results; reconnect with old deliveries in flight. | Causal ordering and immutable generation/period/restoration identities hold. Initial metadata is atomic and updates gap-free; old work never crosses a fresh attempt. Ready/applied/painted and Focus-state/forwarding outcomes stay distinct. | Contract, Library, Monitor, Fault |
| COM-06 | Deliver exit zero, arbitrary nonzero exit, signal, partial Kill result, known-final result, inconsistent repeats and disconnect without final evidence. | Exit differs from signal; status and result agree. Closure never invents completion, successful Leave or cleanup. Final result appears once, not as a duplicate status transition; known final evidence survives disconnect. | Contract, Library, Monitor, Fault |

## Actual terminal and input integration

Sources: [terminal integration](../../protocol/terminal-integration.md),
including its [host queries](../../protocol/terminal-integration.md#ownership-representation-and-fidelity),
[engine qualification and limitations](../../../adr/0007-daemon-owned-virtual-terminal.md),
[shared input configuration](https://github.com/jackgeek/climon2/issues/64),
[keys](keys.md) and the
[take-control key](../../guide/configuration.md#the-terminal-interface-tui).

Every terminal scenario runs through the real monitor, including continuous
output during overlay interaction. Isolated parser/render snapshots are
supplementary. Assert application observations as well as the painted host.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| TRM-01 | Emit normal/1049 alternate screens, wide/combining characters, colors/rendition, cursor positions/visibility/shape/blink and synchronized updates. | Qualified terminal fidelity survives monitor painting, inside the session frame's padding with chrome on and from the host's edge with chrome off; cursor stays out of chrome/covered or unavailable cells. Unsupported modes, hyperlinks and restoration omissions are not falsely advertised as supported. A session's clipboard writes never reach the host by themselves: only the copy command pulls and writes a session's copy (CLP-01 to CLP-03, #476, #1273) and only a user's copy writes a [text selection](text-selection.md#copying) (CLP-04). | Monitor |
| TRM-02 | Send session queries, host replies, title/control-looking text and invalid application bytes. | Daemon is the sole session-query responder; monitor does not duplicate replies or forward session bytes directly to the host. The monitor sends the host only its own [host queries](../../../tui/terminal-queries.md) (OSC 4 for indexes 0–15, OSC 10, OSC 11, `CSI ? u`, `CSI ? 1036 $ p`, then primary DA), once per run, never on a session's behalf and never because of session bytes; their replies reach no session and no shortcut, and one that comes after the wait for them ended is ignored (TRM-07). Host replies bypass shortcuts/application input. Titles are inert labels, never host-title instructions: the host's title is only the monitor's own (NOT-04). | Contract, Monitor |
| TRM-03 | Use host sizes 80x24, 200x60, boundary geometry and a larger-than-supported host; rapidly resize under the palette, dialogs, toasts and restoration, with chrome on and off, a small or collapsed drawer and the annotations editor open. | One permanent top row; desired app area is width by height minus one. In the redesigned interface ([chrome](chrome.md#the-sessions-area)), the area is the host minus the band's row, or the status bar's, or nothing while drawers are hidden; with chrome on from 8 rows, minus the session frame and padding's four rows and four columns; minus a small or collapsed sessions drawer's width; and minus the annotations editor's rows while it is open. Dialogs, the sessions list and toasts never change it. Canonical monitor bytes use effective session geometry, with blank local margins. Overlay layout is host-relative and never itself resizes the app; only actual host resize targets selected control. A narrowed session [reflows as a terminal does](chrome.md#the-sessions-area): each row a line gains by wrapping moves the session's first row into its history, where scrolling back shows it, and the row returns at the old width. | Monitor |
| TRM-04 | Delay/supersede restoration and resize results, shrink too small and recover while output continues; type while too small. | Retain clipped/padded coherent transition frame without flashing partial models; transactionally replace all history/model, never union/deduplicate. Only unsent resize intents coalesce. `Terminal too small` disables viewing/input/invalid resize without buffering, a key meant for the session flashes it (INP-06), and a session whose client opens meanwhile is taken control of only once there is room; global actions and clients keep progressing. A resize ends a text selection and Snapshot mode (CLP-04, CLP-05). | Monitor, Fault |
| TRM-05 | Scroll normal history while output continues, with and without a text selection, type from an anchored viewport, evict history and return from alternate screen. | Normal viewport stays anchored, with the control slot reading `History` and the [scroll bar](chrome.md#scroll-bars)'s thumb, drawn in eighth blocks, at its place; a text selection stays on its lines while output only scrolls and ends when they leave history; valid typing returns live and forwards. Evicted anchors move to oldest retained with explicit truncation. Alternate wheel never exposes normal history; capture/alternate-scroll modes determine app events. No monitor output leaks into native host history. | Monitor |
| TRM-06 | Change short/overflowing/empty titles with wide/combining text while chrome status/control/error changes. | Latest nonempty title or command/arguments fallback is literal. Nothing marquees (owner decision on #112, 2026-11-16): overflowing label text is truncated statically, ending with `…` at a cell-safe width; short labels/status/control/error stay stationary. | Monitor |
| TRM-07 | Answer the host queries fully, partly, late (after the primary device attributes reply, and after 1 second without it) and not at all; type during the wait. | The first frame paints at once in ANSI colours and typed keys are routed at once. The primary device attributes reply ends the wait; without it the wait ends after 1 second. A feature whose reply has not arrived by then stays off for the whole run, and the late reply reaches no session and no shortcut. | Monitor |
| TRM-08 | On hosts that answer `CSI ? u` and report mode 1036 reset, and on hosts that do not, leave the monitor by prefix exit, each catchable signal, a panic and a shared render failure. | The kitty disambiguate flag is pushed only when `CSI ? u` was answered, and mode 1036 set only when reported reset; every exit path pops the flag and resets the mode before the alternate screen is left. Nothing else is pushed or set. | Monitor, Fault |
| TRM-09 | On a kitty host, type Escape, Alt keys, `Ctrl+Shift+S`, cursor and keypad keys to sessions in each cursor and keypad mode; have a session ask for the kitty protocol. | Each session receives exactly the legacy bytes the host would have sent without the flag (`Ctrl+Shift+S` as `0x13`, Escape as `ESC`); the session's request never reaches the host and gets the daemon's answer. | Monitor |
| TRM-10 | Attach with `c2 attach` on a kitty host and a legacy host; press the take-control key on the take control screen. | Ordinary attach sends no host query, never pushes the kitty flag or sets mode 1036, and never sets the host's title; the take-control key works with legacy keys. | Monitor |
| INP-01 | Use default/custom prefix and take-control key settings, missing/invalid configuration, literal double prefix, unknown suffix and a lone prefix, in both key modes. | Shared settings/defaults apply; neither key can be turned off. Each command's one [default key](keys.md#default-keys) works: alone in Direct mode, the prefix then the same key in Prefixed mode; in Direct mode the prefix then that key sends the key to the session. Double prefix emits one literal; an unknown suffix emits both to a session that takes input without reinterpreting the take-control key, and otherwise shows `No command on <prefix> then <key>` (INP-06); a lone prefix waits, showing the pending-prefix cue (KEY-15). | Contract, Monitor |
| INP-02 | Fragment/coalesce prefix, ordinary keys and mode-dependent cursor/keypad encodings; use Ctrl+[ prefix and identical Escape/Alt encodings; end a read after the Escape of a mouse report and of a cursor key whose rest already waits, with text selected and history open, then press Escape alone, and as the last of 1,022 bytes. In a drawer, a dialog and one dialog over another, press Escape alone, and cut a cursor key and a mouse report after their Escape. | Routing is independent of read boundaries and honors supported app modes. The session gets no Escape of a report or key whose rest waits: the text selection and history stay, and the key arrives once, whole. An Escape with nothing behind it reaches the session at once, with no timer; one that ends a read of 1,022 bytes or more, which emptied a full terminal, after at most 20 ms and with no other key ([#2367](https://github.com/jackgeek/climon2/issues/2367)). In a drawer or a dialog an Escape alone closes the topmost one after 20 ms, with no other key; a cut sequence whose rest comes sooner closes nothing ([#2385](https://github.com/jackgeek/climon2/issues/2385)). Subsequent bytes use the current screen/state. Identical encodings receive identical treatment. Where the host does not distinguish Escape from Alt (legacy keys), the accepted ambiguity is documented, not guessed away; where it does (the kitty keyboard protocol), the monitor uses the distinction and still sends sessions the legacy bytes. | Monitor |
| INP-03 | Paste exact binary payload with app bracketed-paste on/off, prefix commands inside it, a pending prefix, and fragmented markers. | Preserve payload; app markers appear only when app mode is on. Paste never executes shortcuts/completes pending commands. Pending prefix becomes one literal only for a currently accepting target; paste end clears it. Unbracketed paste remains indistinguishable from typing. | Contract, Monitor |
| INP-04 | Start paste/prefix/gesture, then open/close modal UI, switch target, revoke, restore or disconnect; later regain readiness. | Invalidation clears pending prefix and drains stale paste/gesture remainder to its end without cross-session/generation forwarding or delayed buffering. A restoration that only a resize brings is no such change for keys: a pending prefix still waits, and keys typed meanwhile arrive once it is ready. Toast appearance alone does not retarget an existing gesture/paste. | Monitor, Fault |
| INP-05 | Send mouse/drag/wheel events to app, chrome, the sessions drawer, dialogs, the backdrop and toast, to a program that takes mouse reports and one that does not; make a toast appear during app drag; press the take-control key with and without the take control screen. | Hit-testing translates app coordinates inside the session frame's padding, beside the drawers and below the band. Initial gesture owns its target until release; new toast clicks only dismiss. A press in the session reaches a program that takes mouse reports and, for one that does not, starts a text selection (CLP-04); a right-click copies only a selection. Modal/chrome input stays local; a click outside a dialog closes it (Cancel for a confirmation; a form stays open) and does nothing else; the take-control key (`t` by default, SET-05) acts only on the selected revoked target's take control screen and is consumed, otherwise ordinary ready input. | Monitor |
| INP-06 | On the take control screen, over a final, a disconnected and a link-lost session's read-only history, before the session connects and on a terminal too small, press a key, hold one, paste, and press the take-control key where it cannot act; set `tui.animation_ms.key_dropped` to 0, 350 and 5000, with `tui.animations` on and off. Press the prefix then an unbound key with the drawer or a dialog holding the keys, with the session unable to take input, and with it able, on a legacy and a kitty host. | The reason already on screen flashes reversed for one beat: the take control screen's text, the read-only history tab (which turns plain), `No terminal content is available.` or `Terminal too small` (whose row turns plain). No bell rings and nothing moves. Only one flash shows at a time: a key during it neither restarts nor lengthens it, so a held key blinks slowly, and a paste counts as one key. 0 turns the flash off, and the setting applies with animations off. The prefix then an unbound key shows `No command on Ctrl+5 then X`, spelled for the actual prefix as KEY-12 shows it, merging like any notice, instead of a flash; a session that takes input gets the pair with no message. | Monitor |
| INP-07 | On Windows, in Windows Terminal 1.25 and an older one, press Ctrl+Break while a local and a remote session takes input, with a dialog open, after the prefix, and over a session on a machine without Ctrl+Break. | The console of the session taking input gets Ctrl+Break once, and the session never gets Ctrl+C or any other byte. Everywhere else it does nothing: no dialog closes, a pending prefix stays pending and no error shows. | Library, Monitor |
| FOC-01 | Report host focus loss/in; scroll history, open menus, cover/uncover with toasts and toggle application focus-reporting mode. | Viewing and app keyboard focus follow separate rules. Toasts/history retain ready keys; menus gate them. No visibility/focus-in/toast disappearance auto-acknowledges. Desired optional Focus emits no duplicates, newly enabled reporting emits current known state, and new readiness synchronizes latest intent without replay. | Contract, Library, Monitor |
| FOC-02 | Omit host focus reporting or optional library/daemon `focus-v1`; use host-native capture-bypass copy (Shift-drag on most hosts) over a program that takes the mouse. | Session remains usable with explicit best-effort focus limitations. Record visible-only native copy and host-specific bypass limitations; the monitor's own text selection (CLP-04) and Snapshot mode (CLP-05) are the automated ways to copy, and the monitor never takes a press from a program that takes the mouse outside Snapshot mode. A session's own copies are offered separately (CLP-01, #476), never through native selection. | Monitor, Host manual |

## Monitor notifications, clipboard and configuration

Sources: [selector toasts and copies](selector.md#toasts-and-bell),
[toast placement](toasts.md),
[text selection and Snapshot mode](text-selection.md),
[the host's title](../../protocol/monitor-host/title.md),
[keys](keys.md),
[configuration](../../guide/configuration.md),
[terminal attention jump](../../protocol/terminal-integration.md#attention-jump-and-configurable-hints),
[notification identities](../session-status.md#titles-and-notifications),
and [host reports/bell](../../protocol/README.md#monitor-to-host-status-and-bell).

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| NOT-01 | Request attention repeatedly, re-arm after acknowledgement, reconnect, open menus after suppressed pending attention, and report final while viewed/unviewed. | Once-per-episode/final-outcome deduplication persists for the monitor run. New pending attention while already viewed is not auto-acknowledged. Menu opens make never-toasted pending attention eligible immediately; a viewed final result is suppressed forever, not resurrected later. Other monitors' viewing never suppresses this one's toast. | Contract, Monitor |
| NOT-02 | Queue distinct episodes; redraw/resize/dismiss mid-animation and change hints/bell. | Title-only content with safe ellipsis, placed and shaped as TST-01 to TST-05 say. Clockwise border draw, hold from when the full title's frame is written to the host, text fade and border erase, at the `tui.animation_ms` toast values (400, 2000, 300 and 400 ms by default), skip obsolete paints without blocking input/exit; one bell when the full title is first written, never per frame/resize/coalesced request or for a toast dismissed before its title showed. | Monitor, Measure |
| NOT-03 | Run the attention jump (`Ctrl+F` by default, the prefix then `Ctrl+F` in Prefixed mode) from every UI state with changing attention order, tied times and no eligible target. | Choose newest currently connected pending attention by time/full-ID tie, not toast target; exclude stale/final/acknowledged. Close modal elements (KEY-04) and leave the sessions drawer (DRW-10), acquire only as needed and acknowledge once ready/unobstructed; cancel deferred acknowledgement on context change. None leaves selection and says `No sessions need attention`; pasted text is literal. | Monitor, Fault |
| NOT-04 | Change aggregate connected pending attention, local and remote, dismiss toasts, disable bell, search, select text and give sessions titles, then exit; run on hosts with and without a title stack. | Initial/transition-only root `app=climon2-monitor` OSC 7501 blocked/question or working, then clear on orderly exit. No heartbeat/query/session text/child records/raw forwarding. The [host's title](../../protocol/monitor-host/title.md) is pushed on the title stack (`CSI 22 ; 0 t`) at start, set by OSC 2 to `🔗 climon2 (n)`, or `🔗 climon2` with none, once after setup and then only when n changes, n counting host attention as the OSC 7501 report does; it is popped (`CSI 23 ; 0 t`) at orderly exit next to the clear, and a host without a title stack keeps `🔗 climon2`. No session's title, search, chrome, text selection, toast or the bell changes it. Bell visibility/audibility never proves acknowledgement or host interpretation. | Contract, Monitor |
| CLP-01 | Copy from a session that is selected, highlighted in the sessions drawer, and neither, local and remote; copy again; write a copy larger than the session's limit, and one larger than this monitor's limit; start the monitor with a copy already held; make a copy while the monitor's connection is down; remove the session. Press `Ctrl+Y` ("Copy session clipboard") for a session with no copy, twice with one held, for a second session before the first copy has arrived, after the session ended, with the connection dropped part way, with the sessions drawer focused and over a modal element ([#476](https://github.com/jackgeek/climon2/issues/476), [#1273](https://github.com/jackgeek/climon2/issues/1273)). | The session daemon holds the last copy for the session's life; the monitor holds none. Each copy newer than the one the monitor knew toasts the session and size, never the text, a remote session's machine shown as a [chip](chrome.md#the-machine-chip); the copy already there at the first connection toasts nothing, and one made while disconnected toasts on reconnection. A write over the session's limit keeps the earlier copy and names that limit; a copy over this monitor's limit is refused without being pulled, naming size and limit. Nothing is pulled and nothing reaches the host clipboard without the copy command. Each run pulls the copy of the session it acts on (KEY-05) again and, once every byte has arrived, writes it as exactly one OSC 52 write ending in BEL, whatever its size; every other ending writes nothing and shows its own notice, never part of a copy. The newest run wins the one pull. Over a modal element the key does nothing (KEY-04). Copy selection (CLP-04) is a separate command and leaves the session's copy alone. | Contract, Monitor |
| CLP-02 | Write OSC 52 copies split across reads, at the session's limit in decoded bytes and one past, too long to hold, as reads, to the primary selection only, empty and with invalid base64, with and without `clipboard-v1` selected. Start sessions with `payload.clipboard_kib` at its default, at 1 and at 65,536. Pull with no copy held, with one held, twice at once, while the command replaces the copy, and on a connection that reads slowly ([#476](https://github.com/jackgeek/climon2/issues/476), [#1273](https://github.com/jackgeek/climon2/issues/1273)). | Exactly one notice per write: copied, with the copy number and size, up to the session's limit; larger is one too-large notice carrying that limit, and the earlier copy stays. Reads, primary-only, empty and invalid writes raise none. A connection that opens while a copy is held gets one held notice after its initial metadata. A pull answers with no copy, or with the copy number and size and then exactly that many bytes from one copy, in chunks of at most 65,535 bytes and an end record, even when the copy is replaced meanwhile. A second pull before the first ends is refused. No notice carries a byte of a copy; a pull raises neither the frame ceiling nor the output queue's bound; only connections that selected the family receive a notice or may pull; nothing reaches the host through live output or direct attach. | Contract, Library, Monitor |
| CLP-03 | Leave `client.clipboard`, a retired setting, in the configuration as `"passthrough"`, `"offer"` or an invalid value; copy from a session under direct attach, on the monitor's screen and elsewhere. Set `payload.clipboard_kib` out of its range, and beside a `memory.total_bytes` too small for its pull allowance, set and unset ([#476](https://github.com/jackgeek/climon2/issues/476), pass-through removed by the owner on 2026-11-30; [#1273](https://github.com/jackgeek/climon2/issues/1273)). | The retired setting is ignored like any unknown field, never refused. A direct attach strips every write and reads stay stripped; the monitor announces every copy as in CLP-01, the session on screen's included, and nothing reaches the host clipboard without the copy command. A limit out of range is refused, as are a limit and a total the file both sets that do not fit; an unset limit falls to what a set total holds. `exec` passes the limit to the session daemon it starts, and it holds for the session's life. | Contract, Monitor |
| CLP-04 | Run a program that takes no mouse reports and one that does. Drag, Alt-drag, double-click and triple-click in the session over soft-wrapped and hard-broken lines with trailing spaces, in history, in read-only history and on the alternate screen; hold a drag past the top and bottom edges, and with chrome off and with the drawers hidden drag to the session's first and last rows; press on the session while the small drawer has the keys, with and without a drag. Then type, click, switch session, resize, rewrite a selected cell, let output scroll, turn the wheel and run commands. Right-click on and off a text selection; run Copy selection with and without one; select more than 65,536 bytes; select concealed cells and characters that draw nothing. Have the host send a bracketed paste between a right-click's press and its release, and after it. | The monitor selects only while the program takes no mouse reports; every press over one that does reaches it. A drag selects a run, an Alt-drag a rectangle, a double-click a word of letters, digits and `-_./~:@%+=#?&`, a triple-click the logical line, and a drag after either extends by words or lines. Soft wraps are joined, hard breaks kept, and trailing spaces trimmed only at real line ends. Held past an edge, a drag scrolls history a row at a time on the normal screen and stays at the edge on the alternate screen. Where no session frame shows, a drag that reaches the session's first or last row scrolls the same way, and a press on such a row or a drag along it scrolls nothing; with the session frame only a drag past the session's rows scrolls. The selection takes the highlight fill and keeps each cell's text colour. A key that reaches the session (which still gets it), any left click, switching, a resize, a copy, a rewritten selected cell or its lines leaving history end it; the wheel, command keys and output that only scrolls keep it. A press from the drawer moves the keys and starts a selection; without a drag it only moves the keys. A right-click anywhere in the session's area while there is a selection, or Copy selection, writes exactly one OSC 52 of what is shown, a concealed cell as a space and characters that draw nothing left out, ends the selection and shows `Sent to your terminal's clipboard` for 3 seconds, not as a toast; a right-click with no selection does nothing, and Copy selection is unavailable without one. The paste that begins between the press that copied and its release is dropped whole, and every other paste arrives. Over 65,536 bytes nothing is written and the notice reads `Selection too large to copy (over 64 KiB)`. Nothing is sent to the session, and control, viewing and attention do not change. | Monitor |
| CLP-05 | Turn Snapshot mode on with chrome on and off and with the drawers hidden, on hosts of every size, with `tui.status_bar.items` listing the control slot, leaving it out and cutting it, over a session, the drawers and a toast, and over a program that takes the mouse; let output, attention, a bell and toasts arrive; select runs and rectangles across the whole screen and copy them; right-click with no text selection and run Copy selection; have the host send a bracketed paste between a right-click's press and its release; open the palette and run other commands; turn the wheel; then in turn type a key meant for the session, switch session, resize, end the session, lose its link and run the toggle. | The whole screen stays as it was, chrome included, while output is received; new toasts wait until the mode ends, the bell still rings and attention still arrives; the cursor is hidden and the session is not viewed. Every press selects text, a press on a drawer row included. Each row copies as one line of the characters shown, with no styles, under the 64 KiB cap; with no text selection the whole screen copies, without the cue; copying keeps the mode on, and so does the paste within a right-click that copied, which is dropped. The wheel does nothing. With chrome on the control slot reads `Snapshot`; with chrome off turning the mode on shows `Snapshot: select and right-click to copy, type to return`. Wherever the control slot does not show `Snapshot` whole (chrome off, the drawers hidden, the band sliding in, a host too small, the slot left out or cut by the setting or dropped by a narrow header), the marker ` Snapshot `, bold and reversed, shows at the right end of the host's first row for as long as the mode is on, over the picture and the palette, whatever the session prints, so the slot or the marker always says the mode and never both; the header keeps clear of the marker's cells; no copy holds it. The palette opens over the picture; Copy selection keeps the mode, and any other command ends it, then runs. The toggle, a key meant for the session (which still reaches it), switching, a resize, the session ending and a lost link each end the mode. | Monitor |
| CFG-01 | Validate missing/default/unknown settings, wrong types, duplicate fields, unreadable/malformed TOML, the `tui` section and the retired settings `monitor.bell` and `monitor.show_key_hints`; change the file while running. | One startup snapshot before terminal setup; explicit known-setting errors, ignored unrelated fields and no live reload. The `tui` section is checked as SET-01 says. `tui.show_key_hints` false hides the palette hint, the first-run toast and the tips that name a key, never a binding or application text. A retired setting is accepted with any value and ignored: `monitor.bell` is not read, as the bell is a saved choice (TST-07), and `monitor.show_key_hints` leaves `tui.show_key_hints` at its default. Documentation preserves Escape/Alt warning. | Contract, Monitor, Docs |

## Chrome (redesigned interface)

Sources: [chrome](chrome.md), including its
[colour](chrome.md#colour), [status bar items](chrome.md#choosing-the-items), [what covers what](chrome.md#what-covers-what)
and [animation](chrome.md#animation) rules. Implemented.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| CHR-01 | Drive every monitor state (starting up, no sessions, none selected, not connected, take control screen, acquiring, controlling, scrolled back, final and disconnected history, Snapshot mode) with chrome on. | The band's label, status, control, key-mode and error slots match the per-state table exactly; the control slot reads `History` over a live session scrolled back, `Read-only` over retained history and `Snapshot` in Snapshot mode, which wins over both; the key-mode slot always shows; status labels use their state's style, padded one space each side. | Monitor |
| CHR-02 | Use labels with and without a name, long titles, and hosts too narrow for the header's items, the prefix waiting and not; select sessions with and without a colour. | The band holds the drawer's heading (`c2`, `⌕`, `≪`) and the header on one line, with a rule under it; the label carries no machine; the hint goes first, then the error and the links slot, then the title is cut with `…`, then the name; the pending-prefix cue is never dropped while it shows; nothing marquees; the session frame takes the session's colour, or bright black without one, and no dialog takes it. | Monitor |
| CHR-03 | Run "Toggle chrome" and restart; then resize a chrome-on host across 8 rows and below 4 rows or 5 columns. | Chrome on frames the session in half blocks with one cell of padding, costing four rows and four columns; chrome off shows the status bar with the same slots and no session frame or padding; the choice survives restarts, and a home with nothing saved starts with chrome on; below 8 rows the bar replaces the band and the frame at once, without sliding; the too-small and exit screens replace both. | Monitor |
| CHR-04 | Hide all drawers from each state, with a small, collapsed or large sessions drawer and the annotations editor open; open a drawer or the editor while hidden; restart. | The session gets the whole host, and the keys if a drawer had them; the command is unavailable with a reason while the large sessions drawer or the annotations editor is open; a command that gives the small drawer or the editor the keys, or a second hide, restores every drawer as it was, a collapsed drawer coming back collapsed; the sessions list opens and closes with every drawer still hidden; a restart while hidden starts hidden, without sliding, with the `Drawers hidden` notice only while key hints are on, and restoring then brings back the saved states; "Toggle chrome" while hidden saves the choice and leaves the drawers hidden. | Monitor |
| CHR-05 | Raise jump, session-error and late-discovery notices while drawers are hidden. | Each appears as a toast with the notice border, rounded, instead of in the hidden error slot. | Monitor |
| CHR-06 | Click the hint, the label, `⌕`, `≪`, `≫`, the links slot and other cells of the band and of the bar; wheel over them. | The hint opens the palette, the label opens the annotations editor, `⌕` opens the sessions list, `≪` and `≫` run Toggle collapsed sessions drawer, the links slot opens the links dialog, and nothing else acts or reaches the session. | Monitor |
| CHR-07 | Start, hide, restore and exit with animations on and off. | The band and drawers slide in at start-up and on restore and out on hide only with animations on; the 8-row switch and exit never animate; the session is resized once per change, not per frame. | Monitor |
| CHR-08 | With chrome off, open every drawer, the annotations editor and the palette on dark and light themes, on a host that answers no colour queries, in monochrome, and with `drawer.background` set to a colour. | Drawers and the status bar take the background blended 8% toward the foreground, or the set colour, and dialogs show no line, only a bold heading on the tint; without the host's colours or in monochrome, side drawers draw a bright black `│` edge, the annotations editor a bright black `─` edge along its top, and the status bar is reversed, but for the cells that take a style of their own: the status label's, a down relay's mark and a coloured session's label, which is in its colour and not reversed; in monochrome that mark and the session's label are reversed with the bar; the drawer focus cue is reversed on the session's last line; toasts keep their borders. | Monitor |
| CHR-09 | Run on hosts whose bright black and background reply with a contrast below 4.5:1, above it, late and not at all, with the bright black states and `drawer.separator` left at their defaults and set, and with a black and a bright black session selected. | The first frame paints at once; a low-contrast reply before the wait for the replies ends repaints once, drawing those labels and separators, and the name and titles of a black or bright black session, in the default foreground; above the ratio, without the replies, with a reply that comes after the wait ended, which is ignored, or with the colour set they stay bright black. Bright black draws only lines, those labels and the text of those two sessions, whose borders and marks never change; no cell is ever dim. | Monitor |
| CHR-10 | Run with `tui.color` `"auto"` and `"never"`, `NO_COLOR` empty and nonempty, and each `tui.theme` element set to `default`, an ANSI name, a `bright-` name, `color(<n>)` and `#rrggbb`, with bold, inverted and italic; select sessions with no colour, black, bright black and another colour. | With `"never"` or a nonempty `NO_COLOR` no cell has a colour while bold and inverted still apply; otherwise each element takes its setting and a missing field its default; the session frame, the selected row's frame and name and the band's label follow the selected session's colour, bright black without one, and no dialog's line ever does; a black session's frames and marks are black, and its name and label bright black. | Monitor |
| CHR-11 | Open the palette over the key bindings screen, a confirmation from the palette, and toasts over drawers, dialogs and confirmations, on hosts with and without the colour replies and 24-bit colour; shrink below 4 rows and exit with each open; click and wheel where elements overlap, below a modal one and on the backdrop. | Every dialog is centred, never over the band, within its width cap (palette 72, links 92, key bindings 96 and 80% of the height, sessions list 110), else the screen less one cell each side, else the area under the band; its title sits in the top edge of one gray rounded line. The palette shows over drawers and dialogs, a confirmation over whatever opened it, the palette included, and toasts over all of them, clear of a confirmation. Where the host allows, every cell behind a dialog moves 50% toward black, 40% behind a confirmation, a dialog over a dialog darkening the first again, and toasts are never darkened. The too-small and exit screens replace everything, toasts included. A click goes to the topmost element under it; a click outside a dialog closes it and does nothing else (Cancel for a confirmation; a form stays open), a click on a toast dismisses it, and the wheel over the backdrop does nothing. | Monitor |
| CHR-12 | With animations on, open and close the sessions list, the annotations editor and the band on hosts with and without the colour replies; type, click and resize during each; then turn animations off. | Each animation ends in the state it was heading for, and the sessions list and the annotations editor never slide; input during it acts on that end state at once (a key pressed while a drawer opens goes to the drawer); without the colour replies nothing fades; with animations off every change is immediate; the session is resized once per change. At the frame cap, on a 500x200 host with 100 sessions answering the colour queries, no frame of a change between small and large overruns the frame interval, and a change whose frame overruns skips its fades from then on. | Monitor, Measure |
| CHR-13 | Start with no `tui.status_bar.items`, with chrome on and off, a relay remembered and not, on wide and narrow hosts. | The band and bar match the layout without the setting exactly: the drawer's heading, then the header's label, status 18, control 15, key mode 8, error and links, with the hint against the right edge; the bar the label, slots, links and hint. When too narrow, the hint goes first, then the error and the links slot, then the key mode, control and status, and the label is cut title first, then name; the pending-prefix cue is never dropped. | Monitor |
| CHR-14 | Set items in several orders, leaving some out, with widths in cells, percentages and none, and with content shorter and longer than each width; use an empty list. Turn chrome on and off. | One list drives the band's header and the bar: items show in list order three spaces apart, left-out items are hidden, `label` first and `palette_hint` against the right edge; a set width is padded or cut with `…` to exactly its cells, a percentage of the row rounded down and at least 1; an item without a width takes its content's width; an empty list shows no item. | Monitor |
| CHR-15 | With items set, narrow the host one column at a time; change the content of items without a width. | Items are dropped from the end of the list first, one at a time, until the rest fit; when the first alone does not fit it is cut with `…`; no other cut rule applies. | Monitor |
| CHR-16 | Set an unknown item, an item twice, a width of 0, 65536, `"0%"`, `"101%"`, `"5.5%"` and a wrong type; start the monitor, `exec` and `attach`; change the setting while running. | Each fails at start-up with status 125 and the listed message naming the entry, as SET-01 and SET-04 do; `attach` ignores it; a change while running has no effect until restart. | Monitor |

## Sessions drawer (redesigned interface)

Sources: [sessions drawer](sessions-drawer.md). Implemented. These replace the [retired](#retired-and-amended-scenarios) SEL-01 to SEL-03.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| DRW-01 | Move between hidden, small, collapsed and large by every key and command, from each state; exit from each; restart. | `Ctrl+S` gives the small drawer the focus, opening it or restoring a collapsed one, and from the focused small drawer collapses it with the focus back in the session; large returns to the state it came from; moving between small or collapsed and large never resizes the session, moving between small and collapsed resizes it once, and large opened from hidden covers the full-width session and closes back to hidden without resizing it; `sessions_drawer` saves only `hidden` or `small` and `sessions_drawer_collapsed` whether it shows collapsed, a large drawer saving its origin; a saved small or collapsed drawer starts at the narrowed width, slides in with the band, and leaves focus in the session. | Monitor |
| DRW-02 | Render the small drawer and the sessions list with named, unnamed, local, remote, link-down, pending-Delete, long and Unicode rows, with no sessions and with a search matching none, chrome on and off, on hosts with and without the colour replies and 24-bit colour; focus the drawer and leave it. | Small rows are three lines of one height: the name, or the title if unnamed, bold in the session's colour (default colour if none) with the status at the right; an empty line; a named session's plain title with a remote machine as plain bright black text at the right; a bright black `─` rule under the band and after each row; one blank cell from the drawer's edge and from any frame; the machine cut first, then the title, with cell-safe `…`. The selected row is framed in half blocks in its colour, bright black without one, with `▶ ◀` on its middle line and a bold title, joined to the session frame like a tab with chrome on; no `▌` marker. The highlight shows only while the drawer has the keys, filling the row's three lines inside the margins, never the rule or frame: the background moved 22% toward the foreground with every character keeping its colour where the host allows, reverse video otherwise; while focused, `Keys go to the sessions drawer · Esc returns to the session` shows. The sessions list is a dialog of one line per row: name (at most 24 cells), title, machine as a chip (at most 16 cells, only while a relay is remembered) and left-aligned status, gaps of 2 cells from 80 cells inside and 1 under, the machine column going once the title would get under 10 cells and then `name • title`; `▶` marks the selected session; the read-only annotations pane under it takes 30% and at least 5 rows and goes first when the list would get under 6 rows; the search first and the links strip last, no footer; `No sessions to show.`, `No session matches` in italic, and a blank small drawer with no sessions. | Monitor |
| DRW-03 | Press every key in the [keys table](sessions-drawer.md#keys) in each of the small, collapsed and large forms, with and without a session selected. | Each key does exactly what the table says; typed characters in the small drawer reach no session; the highlight never wraps and never switches sessions; with `Ctrl+[` as prefix, bare Escape cannot close. | Monitor |
| DRW-04 | Click rows of the small and collapsed drawers and the sessions list, the session while the small drawer has focus, with and without a drag, and outside the sessions list; wheel over each with and without focus, and over the backdrop. | A row click switches; a click on the session moves focus and reaches no program, and a drag there also starts a text selection (CLP-04); a click outside the sessions list closes it and does nothing else; over the small and collapsed drawers the wheel scrolls one session a notch without moving the highlight or the keys; over the sessions list each notch moves the highlight one row, never wrapping, never switching, with the annotations pane following; over the backdrop the wheel does nothing. | Monitor |
| DRW-05 | Move focus into and out of the small and collapsed drawers and open and close the large one while the selected session needs attention. | Focus-out and focus-in reach the session's program; the session is viewed only with focus in it beside a small or collapsed drawer; acknowledgement waits for focus to return or the large drawer to close, then for ready, unobstructed presentation; highlighting never acknowledges. | Library, Monitor, Fault |
| DRW-06 | Search by status, name, title and machine, crossing their boundaries; then update names, titles and statuses asynchronously. | The selector's matcher against `status name • title` for a local session and `status machine: name • title` for a remote one, so a machine name finds its sessions though the machine is drawn as a chip; the search field shows `Search sessions` in italic while empty, with no label before it; order unchanged by scores; reorder keeps the highlight; removal or a lost match clears it until explicit navigation. | Contract, Monitor |
| DRW-07 | Enter or click connected, starting, awaiting, unavailable, disconnected and final rows during reorder, loss or takeover. | The selector's acquisition and read-only history rules hold, with no misdirected acquisition or input. | Monitor, Fault |
| DRW-08 | Delete from the small, collapsed and large drawers and by command, with the target and others selected, local and remote; cancel by button, Escape and a click outside, and confirm. | The selector's Delete rules hold; the confirmation ends `[ Cancel ] [ Terminate and remove ]`, the second in red, and names a remote session's machine as a chip; a click outside is Cancel; pending labels show in every form; focus returns to the drawer after either answer. | Monitor, Fault |
| DRW-09 | Leave the small width unset and set it as a percentage and in cells, with `small.min_width` at its default and set; change it with `+`, `-` and a drag across the limits, below `min_width` and until the session would get under 60 cells, with chrome on and off; press them over a collapsed drawer; narrow the host until the session would get under 60 cells, and under 15 columns; shorten it under 14 rows; restart. | The default is 15% of the host and at least 30 cells; `min_width` floors only a percentage; a width set by `+`, `-` or a drag is saved in cells and may be under `min_width`, and is at least 8 cells; `+` and a drag stop where the session beside the drawer keeps 60 cells, frame and padding included, `+` then changing and saving nothing, so neither makes the drawer show collapsed (owner decision of 2026-12-23); a width from `config.toml` or saved earlier is never rewritten, and counts as at most the host less 10; the session is resized once per change (once at the drag's end); `+` and `-` do nothing to a collapsed drawer. On a narrow host the drawer shows collapsed with `c2` in the band and `+` and `-` doing nothing, and under 15 columns not at all; under 14 rows each row is one line with the selected row still tab-framed and no title, machine or `▶ ◀`; neither changes the saved state or width, and each change of form resizes the session once. The width survives restarts. | Monitor |
| DRW-10 | Jump to attention from a focused small drawer and from a large drawer; lose a relay's link with the small drawer open. | The jump returns focus or closes the large drawer first, then jumps; a down relay shows in its rows' labels and the band's error slot, and the links strip only in the sessions list. | Monitor, Fault |
| DRW-11 | With animations on, open, collapse, restore and hide the small drawer, open and close the large one from small and from hidden, also with `drawer_text_fade_in` set, and press keys during each, on hosts with and without the colour replies. | Opening and restoring resize the session once, when the drawer stops; closing and collapsing resize it first, then the drawer leaves or narrows to its blocks, its left edge still; small and large never resize it, nor does large opened from or closed to hidden; the large drawer never moves, there at once where it opens, or its text fading in for a `drawer_text_fade_in` over 0, and its text fading out before it goes, with nothing beside it or under it fading; keys during a slide or a fade act on its end state; without the colour replies nothing fades. | Monitor |
| DRW-12 | Run Toggle collapsed sessions drawer from the palette, `≪` and `≫` with the drawer small, collapsed, hidden, large opened from small and from collapsed, and every drawer hidden, with the keys in the session, the small drawer and the large drawer; in the collapsed drawer press `Ctrl+S`, `+`, `-` and the drawer's keys, click and turn the wheel; restart, also from a preferences file without `sessions_drawer_collapsed`. | Small and collapsed swap, hidden opens collapsed, large closes to collapsed, and with every drawer hidden only the saved choice flips; the keys stay where they were, but keys in the large drawer move into the collapsed drawer. Each block is three cells in the session's colour, bright black without one, holding its status letter in black or white, whichever contrasts better; `▶ ◀` mark the selected block in its frame colour and the focused block takes the highlight fill. The large drawer opened from collapsed does not reflow the session and closes back to collapsed; `Ctrl+S` restores the small drawer with the keys in it, and there collapses it again with the keys back in the session; `+` and `-` do nothing; keys, clicks and the wheel act as in the small drawer. The collapse survives restarts, and a file without the preference starts as before. | Monitor |
| DRW-13 | Hold more sessions than fit in the small drawer, its one-line rows on a host under 14 rows and the collapsed drawer; scroll so that sessions lie above and below; make a session out of sight need attention; move the highlight. | `▲` on the first row or `▼` on the last shows while sessions lie out of sight that way, `▼ 5 more` where it fits and the arrow alone when collapsed; it is bright black, or red and bold while a session it stands for needs attention; the drawer scrolls to keep the highlighted row, or else the selected one, in sight. | Monitor |

## Keys and commands (redesigned interface)

Sources: [keys](keys.md). Implemented. These replace the
[retired](#retired-and-amended-scenarios) HLP-01 and HLP-02.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| KEY-01 | In each mode press every bound Ctrl and Alt key alone and after the prefix, bound and unbound plain characters after the prefix, prefix `Tab` and prefix `Shift+Tab`, and the prefix twice, with a session that takes input and one that cannot. | Each follows the routing table exactly; in Direct mode the prefix then a bound Ctrl key sends that key to the session; prefix `Tab` and `Shift+Tab` are fixed routes to the focus commands (KEY-14); an unbound key after the prefix sends both to a session that takes input, and otherwise shows `No command on <prefix> then <key>` (INP-06); the doubled prefix sends one; while the prefix waits the pending-prefix cue shows (KEY-15). | Monitor |
| KEY-02 | Bind `r` and `Shift+R` to different commands; save `R` and `r` for two commands in the saved key bindings file; type `J` and `Shift+J` after the prefix. | `r` and `R` are one binding (the two saved entries are ignored as a shared key), `Shift+R` is another; an unbound key after the prefix is sent with the prefix; every key shows its letter in upper case. | Monitor |
| KEY-03 | Use `Ctrl+[` as the prefix on legacy and kitty hosts with the palette, drawers and dialogs open. | On legacy hosts a bare Escape is the prefix: it cannot close the palette, the large sessions drawer or a dialog, nor take the focus from the small sessions drawer. On kitty hosts Escape closes them, gives the session the focus back from the small drawer, and `Ctrl+[` is the prefix. | Monitor |
| KEY-04 | Open each modal element, the annotations editor holding the keys and not, and press every command's key, prefix `Tab` and prefix `Shift+Tab`, in both modes. | Only exit, the jump and the element's own commands act (the links dialog's relay commands, Revert field in the annotations editor, Toggle collapsed sessions drawer in the sessions list), the jump closing the element first (saving annotations, cancelling confirmations), and the palette opens over the links dialog and the key bindings screen, but not while that screen captures a key or asks for a confirmation; under a dialog the focus commands do nothing and use up their key; other keys reach no session. The annotations editor is a modal element only while it holds the keys, and from it the focus commands move the keys to the next area (KEY-14). | Monitor |
| KEY-05 | Run session commands from keys and the palette with the drawer focused, unfocused and with no session; with the small drawer focused and its highlight on another row, press the prefix twice and, in Direct mode, the prefix then a bound key, and run Send prefix to session and Send next key to session from the palette. | They act on the highlighted row with the drawer focused, else the selected session; from the palette, on what was current when it opened; with none, unavailable with `No session selected`. Send prefix to session and Send next key to session are the exception: with the small drawer focused they stay available and send to the selected session, never the highlighted row. | Monitor |
| KEY-06 | Switch modes by key and palette, to the same and the other mode; restart. | The switch is immediate, saved and shown in the key-mode slot and hint, which reads `Ctrl+P: Commands` in Direct mode and `Ctrl+5 then Ctrl+P: Commands` in Prefixed mode; the same mode does nothing; no toast. | Monitor |
| KEY-07 | Type, edit and paste palette queries; empty query after running commands; query with no match; click entries and outside; turn the wheel over it; Enter on unavailable commands; choose a relay command with the links dialog closed. | The untitled palette opens on its `[ Type a command ]` field, centred on its full height so the field stays put while the list filters; ordered-subsequence matching by name, score order with table-order ties, recent-first empty list for this run only, 12 visible entries scrolling, unavailable entries italic with reasons, `No command matches` in italic when nothing matches; Enter on an unavailable entry does nothing, and a click outside closes the palette and does nothing else; each wheel notch moves the highlight one row, never wrapping and never running a command; relay rows show `P in the dialog` and so on and open the links dialog (LNK-03). | Monitor |
| KEY-08 | Open the key bindings screen on legacy and kitty hosts with default, settings and saved keys; search it, including a query with no match; navigate by keys and the wheel, Tab to its buttons, capture, remove and reset one and all by buttons, Enter and Delete; type `R` and `Shift+R`. | A dialog at most 96 cells wide and 80% of the height, its title naming `Enhanced keys` or `Legacy keys` and the prefix; a search field with the placeholder `Search commands` filters with the palette's matcher, matched letters bold yellow and the best match first within its group, a heading showing only while a command is left under it, `No command matches` when none is; column widths (source 9, command to the longest name, Direct and Prefixed sharing the rest, cut keys shown in full on the reason line), sources, markers, fixed focus keys and highlighted reasons are correct; `[ Change ] [ Remove ] [ Reset ] [ Reset all ] [ Close ]` are reached with Tab, Enter captures and Delete removes, and `R` and `Shift+R` go to the search; reset all asks first; changes are saved to `keybindings.toml`. | Monitor |
| KEY-09 | Capture the prefix, unbindable keys, `Tab`, `Shift+Tab`, `Ctrl+Alt` with a letter, `Alt` and `Alt+Shift` with a letter, `Alt+Shift+O`, `Shift` with a letter, F-keys, take control's key, a paste, Escape, a plain character, a kitty-only key on a legacy host and a key used by another command. | Each refusal names its reason and capture continues, `Tab` and `Shift+Tab` with `Tab moves between areas` and `Shift+Tab moves between areas`; `Alt` keys are captured and marked; `Shift` with a letter becomes a prefix command; Escape (and the prefix where it is `Ctrl+[` on legacy hosts) cancels; a paste is ignored; replacement asks with Cancel focused. | Monitor |
| KEY-10 | Start fresh homes with key hints on and off, with `first_run_hint_shown` false, missing and true; dismiss the toast, or exit, before its title is drawn and again during its hold; restart. | The toast shows once, only with hints on and the preference not true, spelled for the actual prefix; the preference is saved true once the frame showing the toast's full title has been written to the host, without waiting for the hold, so dismissing or exiting during the hold still saves it, while dismissing or exiting before the title is drawn does not. | Monitor, Fault |
| KEY-11 | Check every command's default keys. | Each command has one default key, used alone in Direct mode where it is a free key and after the prefix in Prefixed mode; the one exception is Next and Previous session, which keep prefix `Down` and `Up` beside `Alt+Down` and `Alt+Up`; Toggle collapsed sessions drawer, Copy selection and Toggle snapshot mode have none. Every default `Ctrl` key, the eight new ones included, is on the [browser-safe list](keys.md#the-same-keys-in-a-browser); the other defaults use `Alt` with an arrow, the prefix or a prefix command; none uses Cmd or Super. | Contract |
| KEY-12 | Show the prefix `Ctrl+]`, `Ctrl+^` and `Ctrl+_`, set in either spelling, in the palette hint in both modes, the palette, the key bindings screen, the first-run toast, the drawers-hidden notice and the `No command on` notice. | Each shows as `Ctrl+5`, `Ctrl+6` or `Ctrl+7`, never in its bracket spelling; both spellings in settings are one key. | Monitor |
| KEY-13 | Enumerate, through the command registry, every key that works everywhere and every command. | Every key that works everywhere runs a registered command, and every command is in the palette; a key without a command, or a command missing from the palette, fails. The keyboard design lists exactly these commands, with their IDs, names and default keys. | Contract |
| KEY-14 | In both key modes, with chrome on and off, press prefix `Tab` and prefix `Shift+Tab` in the session with the drawer last small, last large, closed and hidden, and with the annotations editor open and closed; with the drawer collapsed, open and closed; press them and plain `Tab` and `Shift+Tab` inside the interface, with a field that cannot be saved; press them under each modal element; capture `Tab` and `Shift+Tab` and save them in the saved key bindings file. | From the session both move the keys into the small drawer, with the highlight on the selected session, opening a closed drawer small, widening a collapsed one to small, or bringing back every hidden drawer with this one small, even when large was used last; each clears the saved collapse, so a restart starts small. Inside the interface they jump a whole area (session, drawer, then the editor while open) and come back to the session; leaving the editor saves its focused field, and a field that cannot be saved keeps the keys. Plain `Tab` and `Shift+Tab` walk the drawer's list and the editor's fields, wrapping within the interface, and never reach the session. Focus-out, focus-in, viewing and acknowledgement follow `Ctrl+S` and Escape. Under a dialog both do nothing and use up their key; from the annotations editor holding the keys they move on. Capture refuses the keys with `Tab moves between areas` and `Shift+Tab moves between areas`, a saved entry with them is ignored with that reason, and the palette and key bindings screen show the commands' keys as fixed. | Monitor |
| KEY-15 | In both key modes press the prefix, then a command's key, an unbound key, or the prefix again; repeat with the header too narrow for its items, with chrome off and with every drawer hidden. | From the prefix's press until the next key is taken, or the double prefix sends it, the key-mode slot reads `Direct · prefix…` or `Prefixed · prefix…` in bold, then goes back; on a narrow header it reads `prefix…`, and the header drops its other items before it; the chrome-off status bar shows the same cue; with every drawer hidden nothing shows. | Monitor |

## Toasts (redesigned interface)

Sources: [toasts](toasts.md). Implemented.
NOT-02 and CFG-01 are [amended](#retired-and-amended-scenarios) to match.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| TST-01 | Show toasts at all nine positions with chrome on and off, a small or large drawer open, every drawer hidden, and odd viewport sizes. | Each sits at its spot in the viewport with its margin; odd cells go right or down; covering drawers do not move it; width is at most 40% of the viewport. | Monitor |
| TST-02 | Shrink the viewport until the toast cannot fit with its margin, then at all; reach the too-small and exit screens. | The margin shrinks first, then the toast waits; the too-small and exit screens show none and the queue waits. | Monitor |
| TST-03 | Raise toasts over a confirmation, the palette, the capture prompt and a focused annotations editor field, from every position, including with no clear spot. | The toast never covers them, moving a row at a time away from its edge (centre: down, then up), or waits. | Monitor |
| TST-04 | Open and close drawers, raise a confirmation and resize while a toast shows. | It is placed again at once without animating; with no fit or clear spot it is erased and shown again in full later, without a second bell. | Monitor |
| TST-05 | Toast named, unnamed, local, remote, long and Unicode sessions, copies and copy too large. | Three rows with the session-coloured name; for a remote session the machine as a chip, a space, then the label, never a `laptop: ` prefix, a copy toast naming its relay the same way; cell-safe `…`; no hint rows; copy too large keeps its information line. | Monitor |
| TST-06 | Queue session toasts, notices, the first-run toast and repeated identical notices beyond three; raise toasts while Snapshot mode is on, then end it. | Every kind shares the queue and the overflow toast; an identical notice is not queued twice; toasts raised in Snapshot mode wait in the queue and show once it ends. | Monitor |
| TST-07 | Raise every kind of toast with the bell on and off, and while Snapshot mode holds them; toggle it from the palette; restart. | Only attention and final-outcome toasts ring, once, when the full title is written, and in Snapshot mode the bell rings when the toast is held, not again when it shows; the toggle shows `Bell on` or `Bell off`, names the state in the palette and survives restarts; `monitor.bell` is not read. | Monitor |
| TST-08 | Show each border colour with RGB values known and unknown, over a dialog and its backdrop; click toasts over modal elements; start a drag before a toast appears. | Rounded borders in the colours of the table without bold, inverted or fill, a link toast's in its label's colour; toasts are never darkened behind a dialog; the fade uses RGB or one step; a click only dismisses; the drag stays with its owner. | Monitor |
| TST-09 | Start the monitor again and again on a fresh climon2 home; with `tui.show_tips` and `tui.show_key_hints` on and off; in both key modes; with a tip's command bound to another key and to none; in VS Code's terminal, outside it and in tmux inside it; at 120 and 80 columns; raise a session's toast over a tip. | The start with the first-run toast shares no tip; each later one shares one at random among those that apply, none a third time, then none. A tip names the key as bound in the present key mode, and is left out without one or with key hints off; VS Code's shows only in its terminal; none shows with `tui.show_tips` false. It shows whole on at most three lines broken at spaces, or waits; in the hint colour, without a bell; for 8 seconds whatever `toast_hold` says, or until a click. Any other toast takes its place, and it does not come back in that run. | Monitor, Fault |
| TST-10 | Dismiss a tip, or exit, while its border draws and during its hold; restart; start with a preferences file that is missing, broken, unreadable, or holds a count that is not a number or one of a tip this release does not have. | A tip's count goes up by one once a frame with its full text is written, not before, and once a start; it is kept across restarts, with every other tip's and unknown ones. A missing or broken file and a bad count read as 0, as [saved files](saved-files.md#reading) says; with an unreadable file no tip shows and the file is left alone. | Monitor, Fault |
| TST-11 | Lose the connection of a named, an unnamed and a remote session with typed keys unanswered, viewed and not, once and again while the toast shows; on wide and 80-column hosts, with a long name; end a session's command with keys unanswered. | One toast per loss names the session, or its title, after a remote one's chip, and says to check before typing the keys again, in the session's error's colour, without a bell; an identical one is not queued twice; it takes at most four lines, and the name is cut, never the words; the keys are never sent again; a session whose command ended raises none. | Library, Monitor |

## Annotations editor (redesigned interface)

Sources: [annotations editor](annotations.md), as amended by the
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574). Implemented.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| ANN-01 | Open the editor by each command and by a click on the band's label, with the sessions drawer focused and not, with no session, and on hosts of 5 rows and of 4 rows; run a command again while the editor is open without the keys; with key hints on, chrome on and off, close it again. | It opens holding the keys on the highlighted row with the sessions drawer focused, else the selected session, on the command's field; unavailable with no session, and on a host under 5 rows, where the palette shows Edit annotations, Rename, Colour and Note unavailable with the reason `Host too small`. It sits under the session's frame, beside the small or collapsed drawer, and resizes the session once on opening and once on closing, never covering it; its heading row reads `Annotations` and the session's label, bold in its colour. Run again while open without the keys, a command gives the editor the keys on its field. The band, and with chrome off the status bar, shows no command-palette hint while the editor is open, and the hint returns when it closes. | Monitor |
| ANN-02 | Render with chrome on and off, with and without the tint, beside a small, a collapsed and no sessions drawer, with 80, 59 and 39 cells beside the drawer, short and long notes, and hosts of 16 rows or more, of 15 to 10 rows, and of 9, 8, 7, 6 and 5 rows; raise a message on each, then press a key. | From 16 rows with at least 60 cells beside the drawer: the heading row with the Revert cue only once the focused field has changed, captions above the fields (the focused one bold), the 24-cell column of name, `Colour` with the colour's name or `none`, and the two-row picker, and two cells to its right a fixed 4-line note that wraps and scrolls with a scroll bar and never grows: 6 rows, plus a message row only while a message shows, each change resizing the session once. Under 16 rows or under 60 cells: one row per field with inline labels, no heading and no Revert cue, 4 rows plus the message row; under 40 cells it takes the host's whole width under the drawer. With chrome on it sits under the session frame from 10 rows, 11 with a message; with chrome off or under 8 rows it sits on the tint with no frame, or under a bright black `─` edge on a row of its own where the tint cannot be made and a row is left for it. Every field always shows: at 5 rows it takes every row under the band and a message replaces the note line; at 6 and 7 rows the session keeps one and two rows, or one fewer with a message or the edge; what gave way comes back at the next keypress. | Monitor |
| ANN-03 | In the picker, press Left and Right past both ends of each row, Up and Down on every colour, on its bright form and on none, and click every swatch, then leave the field or Escape; hold an arrow key while a Set is unanswered; Revert; fail a colour save, then press Escape once; change the colour from another connection while the picker has the focus and while a choice waits. | Seventeen choices in two rows: none and the eight colours from black to white, then the bright form of each under it, with nothing under none. Left and Right wrap within their row; Up and Down each move between a colour and its bright form, and do nothing on none; a click on a swatch chooses it. The mark moves at once, the colour being picked shows on the session's frame, the selected row's frame and name and the band's label, and each choice sends one Set with that colour; leaving the field or Escape sends none, and neither does the stored colour chosen again. While a Set is unanswered no other is sent, then one with the latest choice. Revert sends one Set with the colour from when the picker got the focus. A failed save puts the picker back on the stored colour with an error naming only the field, and one Escape closes the editor. A colour changed elsewhere moves the picker in place with no message and drops a waiting choice. | Library, Monitor, Contract, Fault |
| ANN-04 | Press every key in the keys table in each field, including Tab from Note and Shift+Tab from Name; Revert by `Ctrl+R` and by a click on the Revert cue; click fields, the session, a drawer row and the editor again; press Escape with and without the keys in the editor; turn the wheel over the note and elsewhere over the editor. | Each key does what the table says; Tab from Note and Shift+Tab from Name go on to the drawer; leaving the name or note saves only it and only when changed; Revert restores the value from focus time; a click in the session or on a drawer row saves the focused field and gives the keys back, the editor staying open with no cursor and following the selected session, and a click on the editor gives it the keys back; Escape closes the editor only while it holds the keys and otherwise reaches the session; while the editor does not hold the keys the session is viewed and acknowledged as usual; the wheel over the note scrolls it a line a notch without moving the cursor or taking the keys, and does nothing elsewhere over the editor. | Monitor |
| ANN-05 | Type and paste past the name and note limits; paste control characters, CR LF, tabs and multi-byte characters that cross a limit; clear fields; type surrounding spaces. | A key that would pass a limit is ignored with no message; a paste is cleaned per field, then cut to the longest start that fits, on whole UTF-8 characters, with no message; cleared fields are sent as unset; no trimming. | Monitor, Contract |
| ANN-06 | Make saves of the name and note fail (terminating session, rejection, lost connection); press Escape once and twice. | The draft and focus stay with an error naming only the field; the first Escape warns, the second discards and closes. | Monitor, Fault |
| ANN-07 | Change the focused name or note and other fields from another monitor, with the cursor inside and past the new value's end; then leave the field, and separately change it again and save; Revert. | The focused field shows the new value at once and drops the draft, with no message; the cursor keeps its place, or moves to the end if the new value is shorter; leaving the field then sends nothing; a later change saves; Revert restores the new value; other fields update in place. | Contract, Monitor |
| ANN-08 | Open on a session without the family, an ended one and a disconnected one; lose the connection while editing; jump and exit with a draft, with the editor holding the keys and not. | Read-only with the matching reason and no Revert cue; a draft after loss cannot be saved and is discarded on close; jump and exit save first, then close, giving the editor's rows back to the session; acknowledgement waits for ready, unobstructed presentation. | Monitor, Fault |
| ANN-09 | With key hints on, chrome on and off, and a draft in the name and the note in turn, shrink the host from 5 rows to 4, and from 5 rows to 3, while the editor is open. | The editor closes as Escape closes it, saving the focused field's draft, and the palette hint returns; a `Host too small` notice toast says why, waiting in the queue while the too-small screen shows. | Monitor |
| ANN-10 | Make a save fail and press Escape once, so `Not saved. Esc again discards it` shows; shrink the host from 5 rows to 4, then to 3, then grow it back to 5; repeat, pressing Escape again at 4 rows; repeat, letting a later save succeed at 4 rows. | The editor stays open with the draft, the focus and the message, and no `Host too small` toast is raised; at 4 rows it shows the band, the field being edited (both rows of the colour picker) and the message row; under 4 rows the too-small screen covers everything; grown back, the editor shows again with the draft. The second Escape discards the draft and closes the editor with no toast. Once the draft is saved, the editor closes as ANN-09 says, with the `Host too small` toast. | Monitor, Fault |


## Links dialog (redesigned interface)

Sources: [links dialog](links-dialog.md), the [links slot](chrome.md#the-links-slot),
the [link toasts](toasts.md#link-toasts) and the
[sessions drawer's labels](sessions-drawer.md#what-a-row-shows). Implemented. KEY-04 and CHR-06 are
[amended](#retired-and-amended-scenarios) to match.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| LNK-01 | Run "Monitor links" over a session, with the small sessions drawer focused and with each modal element open; then press Escape, jump to attention and exit from the dialog. | It opens unless a modal element is open, as a modal full panel, and the session is not viewed while it shows; Escape closes it back to what it covered; the jump closes it first, then jumps; exit works. | Monitor |
| LNK-02 | Open the dialog with chrome on and off, on hosts with and without the colour replies, with relays in every state, with none, with more than fit, and with long and Unicode names, with key hints on and off; move the highlight past both ends. | A centred box, at most 92 cells wide and never over the band, its title in the top edge of a gray rounded line that never takes the session's colour, or no line and a bold heading on the tint with chrome off; everything behind it darkened where the host allows; bold headings; every state but `Linked` in its state's colour and style, `Relay full` as ST-19 and `Pair again` as ST-20; the highlighted row brightened, or reversed except its STATE where that cannot be drawn; no wrapping, the table scrolling with an eighth-block scroll bar; the detail strip, a message line only when needed, and always-shown buttons for the commands that apply (`[ P Pair again ]` for a relay showing `Pair again`) and `[ Esc Close ]`, their letters only while key hints are on; with no relays, what a relay is and how to get a PIN, with the Pair button below it; names cut with `…` as inert text. | Monitor |
| LNK-03 | With relays in each state, press each relay command's key in the dialog and run each from the palette opened over it, and from the palette with the dialog closed; rebind them in the key bindings screen; open the key bindings screen. | Each acts on the highlighted relay while the dialog is open, by key without the prefix or from the palette, which acts on the relay highlighted when it opened; chosen in the palette with the dialog closed, Pair opens it on its form, and Edit, Disconnect, Reconnect and Forget open it with the focus on that command's button, which stays on the command as Up and Down change relay and moves to Close if the button goes; those palette rows show `P in the dialog` and so on rather than unavailable; a command that does not apply has no button and its key does nothing; no dialog key reaches a session; disconnect and reconnect act at once with no confirmation; the key bindings screen lists them under `Links dialog`, and rebound keys act in the dialog and show on its buttons. | Monitor |
| LNK-04 | Pair with a PIN that is not 8 digits, with no address, with each of the three failures and successfully; keep and change the suggested name, take another relay's name, and type `local` in any letter case, also with spaces or characters that are not shown; pair with relays that suggest `local` and an empty name; type, press Escape and jump during a pairing; edit a relay's name and address. | Fields look like the annotations editor's, with the cursor shown in the focused field; the bad inputs are refused before anything is dialled; each failure names which happened and the form stays filled; the naming form shows `Paired. Suggested name: <name>.` and the fingerprint, a taken name and `local` are refused with the reason and ask for another, Escape keeps the suffixed name; a relay that suggests `local` or an empty name is shown and remembered as `relay`, or `relay-2` when another relay has that; during pairing every key but exit does nothing; edit writes only the changed fields and a changed address is dialled at once. | Monitor, Fault |
| LNK-05 | Forget a relay from the dialog: move the focus with Tab, Shift+Tab, Left and Right, press with Space and Enter, then cancel with Escape, with Cancel and with a click outside, and confirm. | `Forget <relay>?` shows over the dialog, darkening it again where the host allows, says what forgetting does and focuses `[ Cancel ]` before `[ Forget ]`, the focused button bold on the highlight fill; Escape, Cancel or a click outside leaves the relay; Forget removes it. | Monitor |
| LNK-06 | Click every relay row, every button, other cells of the dialog, outside it with and without a form open, and a toast over it; turn the wheel over the table, over a form, over the Forget confirmation and over the backdrop. | A row click only highlights it; a button click presses it; a click outside closes the dialog and does nothing else, but a form stays open; other clicks do nothing, except that a click on a toast dismisses it. Each wheel notch over the dialog moves the highlight one row, stopping at the ends and never acting, and the buttons follow the highlight; in a form, over the confirmation and over the backdrop the wheel does nothing. | Monitor |
| LNK-07 | Run with no relay remembered. With several remembered, select a session of this machine, one of each relay, and none; bring links down for each reason, the selected session's and others', and have the user disconnect one; damage the pairing store and make it unreadable; narrow the host; run with `tui.color = "never"`; click the slot, with and without a modal element open; turn chrome off. | The links slot shows only while a relay is remembered: this machine's mark, then one per relay in the links dialog's order. The one mark of the machine the selected session comes from is `●`, every other `○`, and that machine's name follows, `local` for this one; with no session selected every mark is `○` and no name follows. `changes not followed` comes after the name while the store notice holds. A relay whose link is down has its mark, filled or not, in the colour of the `Link lost` status; one its user disconnected does not, and without colour a down relay's mark looks like any other. A narrow host drops the name and `changes not followed` together, then the marks; a click opens the dialog unless a modal element is open; the status bar shows the slot in the same place. | Monitor, Fault |
| LNK-08 | Lose a linked relay's link for each reason; disconnect and forget a relay; have one mark this home as forgotten; make the store unreadable; restore a link and pair successfully; repeat a notice already queued. | A toast for each loss, its rounded border in the colour of its label's status (colour only, never bold, inverted or fill), naming the relay as a [machine chip](chrome.md#the-machine-chip) before the label; one for the `Pair again` mark in that label's colour; the store notice with the notice border; none rings the bell; none for a disconnect, a forget, a link coming back or a pairing; an identical notice is not queued again. | Monitor, Fault |
| LNK-09 | Select local and remote sessions, named and unnamed, with chrome on and off and on hosts too narrow for the label. | The label in the band and the status bar carries no machine for either; the links slot names the machine the selected session comes from (LNK-07); the hint goes first, then the error and the links slot, then the title, and the name last. | Monitor |
| LNK-10 | Bring a relay's link down for each reason with the small and large sessions drawer open. | Its rows read `Link lost`, `On hold`, `Relay full`, `Upgrade`, `Disconnected` or `Dialling` in both layouts, `Relay full` drawn as `On hold` is (ST-19). | Monitor, Fault |

## Settings and saved files (redesigned interface)

Sources: [configuration guide](../../guide/configuration.md#the-terminal-interface-tui),
[files the monitor saves](saved-files.md). Implemented. CFG-01
is [amended](#retired-and-amended-scenarios) to cover the `tui` section and
`tui.show_key_hints`.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| SET-01 | Give every `tui` setting its limits, one beyond and a wrong type, the new ones included (`small.min_width`, `tui.animation_ms.key_dropped` from 0 to 5000, the `fill` and `brighten` style keys and `tui.theme.machine`); load a file without any of the new keys; set `fill`, `brighten` and `inverted` together; start the monitor, `exec` and `attach`. | Limits pass; each fault exits 125 with the listed message naming the full path, the first error only; a file without the new keys loads and behaves as before; `inverted` wins over `fill`, and `inverted` is ignored while a `brighten` fill is drawn and used where it cannot be; `exec` checks `tui`, `attach` ignores it. | Monitor |
| SET-02 | Omit fields, add unknown statuses and a `tui.keys.bindings` table; run with `color` `"never"`, with `NO_COLOR` set, and with `NO_COLOR` and an invalid `color`. | Defaults apply and unknown names are ignored, the table included, whatever it holds; without colour no colour query is sent, every `color` and the tint are ignored, styles stay, edges and the reversed bar show; the invalid `color` still fails. | Monitor |
| SET-03 | Save keys in the saved key bindings file in mixed case and modifier order, `Ctrl+5`/`6`/`7`, `Shift`, `Alt`, `Alt+Shift`, `Ctrl+Shift` and `Ctrl+Alt` with letters, named keys, `Tab`, `Shift+Tab` and every key that cannot be bound with and without Shift; start on xterm with Alt-sends-Escape reset and exit by every path. | Spellings of one key are equal and shown Ctrl, Alt, Shift with upper-case letters; aliases show as `Ctrl+5`/`6`/`7`; an entry with a key that cannot be bound is ignored with its reason, `Tab` and `Shift+Tab` with `Tab moves between areas` and `Shift+Tab moves between areas`; `Alt+Shift+O` is one of them; on xterm the monitor sets mode 1036, `Alt` bindings fire, and every exit path resets it. | Monitor |
| SET-04 | Put a `tui.keys.bindings` table in `config.toml` that binds two commands to one key, a command to the prefix and `session.take_control`; save a default's key for another command; set the prefix to a default key. | The table is not read: the monitor and `exec` start and no command's keys change; the saved entry takes the key from the default; the default equal to the prefix is dropped. | Monitor |
| SET-05 | Set `client.take_control_key` to `t`, `T`, `Shift+T`, `Ctrl+T`, `Alt+T`, the prefix, `Ctrl+[` and a command's key; use it on the take control screen in the monitor and `c2 attach`. | Letters ignore case and `Shift+T` differs; `Alt+T`, the prefix and `Ctrl+[` fail; a command's key takes control on the take control screen and runs its command elsewhere; it cannot be turned off; it acts only on the take control screen. | Monitor |
| SET-06 | Change every preference, the collapsed sessions drawer included, and restart; then start with the preferences file missing, not TOML, without a valid `version`, unreadable, with bad fields, with a field this release does not know or has retired, without the newer fields (`sessions_drawer_collapsed` among them), and with `small_width` removed; after each file that counts as missing, save a choice, with and without earlier backups and with a backup that cannot be made; make the file unreadable before a start, and before a save only, save a choice, make it readable again and save another; on Windows, hold both files for less than a second and for longer. | Each choice survives; a broken file or field falls back to defaults with one notice toast; unknown, retired and absent fields give none; removing `small_width` brings back the setting, and a saved `small_width` under `small.min_width` is kept. A file that counts as missing is unchanged until the save, which keeps it as a new backup beside the new file and never overwrites an earlier one; without a backup the file is not replaced and the save fails with its notice. A file that could not be read at start-up is never replaced by that run, readable again or not: each choice holds for the run with a notice that it was not saved, and the next start reads the file as it was. One that only a save cannot read fails that save. On Windows a holder is waited for, up to one second for a start and one for a save. | Monitor, Fault |
| SET-07 | Edit both files by hand with comments and unknown keys; give each a higher `version` and unknown fields, the preferences file an unknown value in a known field, and the key bindings file an entry for an unknown command and one with a key this release cannot bind; change choices from two monitors on one home; make the home unwritable, then change a preference and a key on the key bindings screen. | Comments, layout and unknown keys survive; each file keeps its higher version and everything this release does not know, byte for byte outside the changed field or entry; each monitor changes only its own field or entry; files are user-only and replaced by rename; a failed write keeps the choice for the run; the preferences file's shows its notice toast, and the key bindings file's shows only on the key bindings screen, with no toast. | Monitor, Fault |
| SET-08 | Save a binding as a single key string; save bindings that are invalid, unbindable, shared between entries, the current prefix and for `session.take_control`; save one for an unknown or retired command, naming a key a known command has; reset one command, one whose entry is ignored, and every command; start with the file not TOML, without a valid `version` and unreadable, then change a key, with and without earlier backups and with a backup that cannot be made; make the file readable again and change another. | The single key string binds that one key; a file with bad entries shows one notice toast, each bad entry falls back, and the source column shows `default`; the prefix key is dropped. An unknown or retired command's entry gives no notice and takes no key. A reset removes only its command's entry, an ignored one included, and the notice is gone at the next start; resetting every command removes every known command's entry and keeps the unknown and retired ones. A file that counts as missing is kept as a backup as in SET-06; without a backup it is not replaced and the key bindings screen says why. A file that cannot be read is left alone as in SET-06, and the key bindings screen says why a key was not saved. | Monitor, Fault |

## Daemon activity and attention

Sources: [both state machines](../session-status.md#events-and-two-fsms),
[snapshot timing](../session-status.md#snapshot-sampling-and-the-inactivity-deadline),
[explicit status and fallback](../session-status.md#explicit-program-status-and-fallback),
[signal normalization](../../protocol/daemon-client/README.md#source-normalization),
[how the labels are drawn](../session-status.md#how-the-labels-are-drawn),
and [viewing/acknowledgement](../../protocol/daemon-client/README.md#viewing-acknowledgement-and-local-notifications).

Each transition table is covered, including stale/late/no-change cases.
Deterministic [FSM](../../protocol/TERMS.md#fsm) tests alone do not prove daemon-to-monitor
integration: representative signal/input/timer sequences must reach real
daemon reports, monitor ordering and notifications.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| STA-01 | Drive every activity/attention transition, repeated input, pending/acknowledged input, simultaneous input/timer work and final states. | Two-second user window re-arms; accepted real input clears both attention paths. Acknowledged attention re-arms on new request; pending requests coalesce. Input wins same-turn dispatch, stale deadlines are ignored, inactivity attention publishes atomically without transient idle. Final states reject late activity/input/attention. | Contract, Monitor |
| STA-02 | Sample characters/title, resize, identical/style/cursor-only redraws, screen swaps and initial/uninterrupted silence at controlled deadlines. | Fresh random 500-1500 ms scheduling clamps to a hardcoded 10000 ms monotonic deadline; content is checked before expiry. Resize resets baseline without manufacturing work; title changes count independently. No quiet toggling/zero-delay spin/per-output-byte copying or user-window activity inference. | Contract, Monitor, Measure |
| STA-03 | Send root/child OSC 7501 reports and queries, repeated attention-bearing reports, silent explicit working and accepted input. | Valid root-only detector effects; queries/children do not activate/aggregate activity. Explicit working can stay silent indefinitely; user-timer expiry restores remembered working only in the current explicit scope. done/error is not session completion. Malformed/unsupported reports follow upstream validation. | Contract, Monitor |
| STA-04 | Send error/clear/full/soft reset; change viewport/title/geometry during fallback; overlap user timer, fresh root reports, shell markers and final exit. | Separate 10000 ms fallback quiet deadline restarts/cancels correctly, no agent inference/extra attention on grace expiry. User deadline stays independent. Full/soft reset differences hold; no invented heartbeat when an app exits into a shell without lifecycle signals. | Contract, Monitor |
| STA-05 | Drive OSC 133 A/B/C/D, repeated boundaries, prompt rendering, retained done/error records and shell command results. | Retire detection scope and stale timers; exclude prompt rendering until B/C, preserve accepted input/explicit reports, refresh baselines and do not invent final session exit or attention. | Contract, Monitor |
| STA-06 | Emit OSC 9 text/progress/control, chunked OSC 99 complete/incomplete/auxiliary messages and OSC 777 notify/other commands. | Only recognized complete notifications request attention. Progress/current structured metadata reaches passive/background/revoked clients without core screen mirroring or raw host forwarding. No external actions/full desktop protocol/plugin/progress-UI promise. | Contract, Library, Monitor |
| STA-07 | Change hidden activity/detector states, effective status, episode IDs and UTC times; reconnect and reorder tied rows. | Only effective status changes update stored UTC time; both working states project to running. Atomic metadata/gap-free reports preserve episode/time identity. Exact status ranking/time/full-ID order holds; stale disconnection time is separate and no fabricated idle/clear/final value appears. | Contract, Library, Monitor |
| STA-08 | Explicitly select, focus, close/cancel menu, take over, type/paste, and separately reveal new pending attention by focus-in or toast dismissal. | Acknowledgement requires current controller/period/restoration/readiness/latest viewing; no-pending success is explicit no-change. Deferred intent cancels on target change. Accepted real input clears attention; shortcuts/query replies/Focus are not input. Mere visibility never acknowledges. | Contract, Library, Monitor, Fault |
| STA-09 | Show every state in the small and collapsed drawers, the sessions list, the band and bar, and the Delete confirmation, with the `tui.theme.status` defaults and with settings changing colour, bold, inverted, italic and `fill`; run on hosts with and without the colour replies and 24-bit colour, with `tui.color = "never"` and in monochrome; give the session a colour. | Only the label's cells take its state's colour and style, as the [state table](../session-status.md#how-the-labels-are-drawn) gives them or the settings change them, padded one space each side wherever drawn. By default only `Needs attention` is solid; `Running` is green on a quiet fill, its colour mixed 30% into the terminal's background where the host allows and plain green otherwise; `Idle`, both `Disconnected` labels (the session's and the link's), `Dialling` and `Pair again` are white and `Acknowledged` plain cyan. `inverted` wins over `fill`; there is no fill without the colour replies and 24-bit colour, with `"never"` or with `NO_COLOR`; in monochrome only `Needs attention` stands out. The session's colour never changes a status label. | Monitor |
| STA-10 | Remember a relay; give a local and a remote session names and titles that start with a remembered machine's name and `: `; show them in the sessions list, the small drawer, the band, toasts and the Delete confirmation, with `tui.theme.machine` at its default and set; search for the machine's name. | Only a remote session's machine is drawn as a chip, reversed in the default colours or as `tui.theme.machine` sets it and padded one space each side, in the sessions list, toasts, the Delete confirmation and link toasts; names and titles are plain text, never reversed in the chrome, so none looks like a chip; the small drawer shows the machine as plain bright black text; the search matches the machine's text. | Monitor |

## Recovery, removal and shutdown

Sources: [lifecycle and exit](lifecycle.md),
[Delete](selector.md#delete-terminate-and-remove),
[passive retry](operational-limits.md#passive-retry),
and [shutdown/error calls](../../protocol/monitor-client/README.md#errors-terminal-evidence-and-cleanup).

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| REC-01 | Lose transport, fail startup/missing library, contain a panic, repair installation, or permanently reject protocol/configuration. | Visible exponential passive retry with configured jitter/cap for safe recoverable failure; permanent rejection/final outcome stops it. Fresh attempts wait for previous objects/handles/workers/thread cleanup and join; never overlap or replay indeterminate work. Control is taken automatically only of the selected session, as its client opens, and not where another client took it from this monitor or the monitor dropped the client itself (owner decision, 2026-12-22, [taking control as a client opens](lifecycle.md#taking-control-as-a-client-opens)). | Library, Monitor, Fault |
| REC-02 | Inspect disconnected/final cache with full/short/no history, on a disconnected, a link-lost, a dialled and a proven-gone session and with recovery stopped; recover while selected or get revoked while connected. | Retained read-only cache says stale/known final/no cache truthfully in the [read-only history tab](chrome.md#read-only-history), and the control slot reads `Read-only`. The tab reads `Disconnected · Reconnecting... · read-only history`, `Link lost · Reconnecting... · read-only history` or `Dialling · Reconnecting... · read-only history` only during scheduled/active retry, `<label> · Not reconnecting: <why> · read-only history` once recovery stops, and `Session no longer exists` once proven gone and the line that marks discarded older history is unchanged. Reconnect removes the tab; the monitor then takes control (CTL-02), or the non-controller's take control screen shows where it does not; connected revoked cache has no inspection route. | Monitor, Fault |
| DEL-01 | Delete highlighted row; cancel, reorder, finish command during modal, press Delete repeatedly and send modal paste/keys. | Default Cancel and immutable identity; no request on cancel/no input leakage. Completed target may skip Kill, never retarget. Confirmed pending Kill is deduplicated; unrelated sessions remain usable. | Monitor, Fault |
| DEL-02 | Reject/lose Kill response, remove discovery metadata, later learn final outcome, and delay delivery release/thread join. | Keep row/error/uncertainty; only passive outcome recovery, never Kill replay. Definitive termination plus local cleanup/join precedes dismissal, including already-final rows. Run-local dismissal prevents rediscovery; fallback at old index/previous/empty takes control of the session it selects (owner decision, 2026-12-22) and never deletes unrelated data. | Library, Monitor, Fault |
| EXT-01 | Exit passive/attached/partially-started/failing clients with full ordinary queues and live deliveries; race promotion/Leave. | One concurrent shutdown path stops input/acquisition/discovery/retry, uses independent shutdown handles, drains/releases and attempts atomic required Leave. Accepted Leave, closure, final client outcome, worker cleanup, handle release and thread join are separately proved. | Library, Monitor, Fault |
| EXT-02 | Repeat prefix+x/signals; lose Leave response, stall workers/loaders/discovery or hold deliveries beyond budget. | Deadline is not restarted; unrelated cleanup progresses. Current unconfirmed required Leave or cleanup means failure. Bounded whole-process fail-stop attempts host restoration/clear and reports affected identities/unconfirmed work, never false join/detach or forced unload/thread kill. | Library, Monitor, Fault |
| EXT-03 | Exit orderly, send catchable SIGINT/SIGTERM/SIGHUP, type Ctrl+C, break host output and cause shared render failure. | Terminal modes/settings and root clear precede final diagnostics on clean exit. Ctrl+C is app input; signals use common cleanup and signal-style success status. Shared failure/cleanup/restore failure uses climon2 error code; broken output is explicit best effort, native crash/uncatchable signal has no cleanup promise. | Monitor, Fault |
| EXT-04 | Finish/fail a selected command or safely clean a local error, then cleanly exit; separately have prior uncertain transport loss. | Monitor does not inherit command exit code. Resolved local errors/old closed-and-cleaned uncertainty do not poison clean exit, nor retroactively become accepted Leave; uncertainty for a possibly active connection closed during this shutdown does fail exit. | Monitor, Fault |
| HDL-01 | Run `c2 exec --detached <command> [args...]`, fail creation, add/remove later attachments and finally complete/Kill. | Creation success only after daemon confirmation, no initial interactive client. Explicit [kept session](../../../../GLOSSARY.md#sessions) survives zero clients throughout lifetime, including later unexpected loss, until command completion/Kill. Existing CLI Kill works; ordinary leave policy remains unchanged, and CLI Kill does not dismiss another monitor's row. | Contract, Monitor |

## Limits and measured qualification

Sources: [operational limits](operational-limits.md),
[required implementation evidence](operational-limits.md#required-implementation-evidence),
and [native limits/resources](../../protocol/monitor-client/README.md#startup-limits-and-resources).

For each configurable/fixed numerical boundary, exercise exactly at and one
over the valid limit, with below-limit progress where meaningful. Include
zero/minimum/maximum, invalid combinations and arithmetic overflow. Inject near
exhaustion rather than waiting for billions of operations; identify the hook
and prove real rejection/progress at the boundary.
For timers/deadlines exercise just before, at and after expiry, stale timer
arms, intervening progress and scheduler lateness without treating simulated
time as a measured operating-system guarantee.

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| LIM-01 | Vary byte/record/delivery/operation/frame/text/parser/assembly/search/toast budgets and configurations, including UTF-8 boundaries and unsupported release limits. | Checked entry validation and explicit rejection before unsafe allocation. Honor peer frame ceilings, effective instance limits and progress reserves; no silent default raising, invented native frame limit or success-shaped fallback. | Contract, Library, Monitor, Fault |
| LIM-02 | Fill queues, drain without releasing, retain objects and trigger ownership-transfer/copy/staging peaks. | Account capacity/reservations as well as length; drain does not reclaim live delivery storage. Protected progress and shutdown remain serviceable; output that waits to be drained never makes submit refuse a request at the default limits, on a local or a relayed session; a Ready, Resize, Focus or Set viewing refused because the operations are full is submitted again once an answer frees room, as the latest value the session still needs and under the authority held then, while refused Input is shown and never submitted by itself; under every accepted set of limits the largest record fits an empty queue beside the outstanding outcomes; required traffic is not silently dropped, and delivery deadline failure reports undelivered records. | Library, Monitor, Fault |
| LIM-03 | Grow history/current/alternate/combining/auxiliary data across geometries, resize and replace restoration under pressure; include little/no received history. | Allocation-aware parser/model rejects before unsafe growth. Current state and protected newest captured page survive; shorten eligible unselected disconnected/final histories first, selected cache only later. Explicit truncation/staleness, no fabricated page/client eviction; staging peaks are accounted. | Contract, Monitor, Fault |
| LIM-04 | Exhaust aggregate/per-client identity, memory, stacks/workers/descriptors/shared releases and operating-system resources during partial starts/continuous arrivals. | Reserve before admission, count shared resources once and retain opened releases. Resource-blocked live rows stay visible and retry fairly without busy loops; mandatory identity exhaustion is explicit coordinated failure, never silent omission. | Library, Monitor, Fault |
| LIM-05 | Exhaust request/generation/delivery and session-wide authority/restoration/episode counters; submit rejected work around exhaustion. | No wrap/reuse or side effects needing a new exhausted ID. Rejection consumes no ID. Safe instance/connection replacement never resets daemon session-wide history; explicit resource failure preserves protected cache/known final evidence. | Contract, Library, Monitor, Fault |
| LIM-06 | Saturate retry/start/notification/discovery work and freeze newer starts/consumers while processing active input/selector/exit. | Configured quanta/deadlines/jitter/caps bound work and backlog; indivisible work is bounded too. Fair independent progress, non-overlapping retries/discovery and explicit stalled-stream results hold. | Monitor, Fault, Measure |
| PERF-01 | Run the declared workload matrix below with production candidate artifacts and equivalent standalone clients. | Report total and attributable costs, admission outcomes, sustained display/backlog and latency distributions; demonstrate configured allocation limits and disclose limitations, not presumed savings from fewer processes. | Measure |

Run the #69 evidence points: 1, 10 and 100 live sessions at 80x24 and 200x60;
one release and ten mixed releases where applicable. At the 500x200 boundary
geometry, run 1 and 10 sessions and the measured capacity instead of 100
(owner, 2026-11-15, [#166](https://github.com/jackgeek/climon2/issues/166)): at
the default 576 MiB about 35 sessions with history, 124 before any scroll
([ADR 0007](../../../adr/0007-daemon-owned-virtual-terminal.md#monitor-models-bounded-by-allocation-on-the-unchanged-engine)).
Cover passive idle, controlling background output, cold/warm loading,
restoration/switching, selected sustained output, reconnect storms, continuous
arrivals and stalled newer starts. Record snapshot comparison/allocation,
per-session/aggregate history/queues, threads and retained shared libraries.
Compare standalone clients doing equivalent work, not fewer active sessions.

Declare OS/architecture/hardware, configuration, workload/rate/duration and
sampling method. Report processor use, total process resident memory and
attributable components, daemon memory separately, cold/warm startup/readiness,
input/selector/attention/exit-initiation latency distributions and backlogs.
Tracked allocations/reservations are not a whole-process resident-memory cap.
If defaults cannot admit a scenario, record it and repeat with disclosed
sufficient configuration where supported; counts are evidence points, not caps
or arbitrary-hardware promises.

Preserve #69's supported-load targets of at most 100 ms at the 99th percentile
for input dispatch, selector/global actions and attention presentation.
A measured stall of 250 ms or more requires diagnosis. Missed targets require
diagnosis and an explicitly agreed disposition before release, not silent
success. These are declared-environment targets, not hard real-time guarantees.
Any additional processor/resident-memory regression threshold needs measurements
and separate agreement; this specification invents none.

The [measurement job](../../../../GLOSSARY.md#testing)
([#121](https://github.com/jackgeek/climon2/issues/121)) implements this
workload as `cargo xtask measure` on the exact candidate archive, through the
test-only [`climon2-measure`](../../../../crates/climon2-measure/README.md) harness,
and the [Measure workflow](../../../../.github/workflows/measure.yml) runs it on hosted
macos-15, macos-15-intel, ubuntu-24.04 and windows-2025
([#388](https://github.com/jackgeek/climon2/issues/388)) for release candidates and on manual
dispatch, never on pull requests (owner, 2026-11-16). Each scenario's window is
60 s at fixed output rates; the comparison is the
[standalone baseline](../../../../GLOSSARY.md#testing). A missed target, a stall or
defaults that cannot admit an exact population are recorded as a failed
Measure case needing the owner's written disposition, which
[#122](https://github.com/jackgeek/climon2/issues/122) requires before
qualification; they do not fail the job. The job measures `workers`,
`instance_descriptors` and `load_descriptors` and checks them against the
requirements embedded in the release, which stay in source, with 25% headroom.
Ten mixed releases are recorded as not run until a ten-release mixed-version
fixture exists. The job's reports are the Measure evidence; this document is
not.

## Documentation and evidence records

Sources: [protocol reference](../../protocol/README.md),
[native header](../../protocol/monitor-client/client-v1.h),
[examples](../../protocol/monitor-client/examples.c),
[declaration checks](../../protocol/monitor-client/check.py),
[runtime artifacts](../../architecture/runtime-artifacts.md) and [crate relationships](../../architecture/crate-relationships.md).

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| DOC-01 | Run existing reference/link/example/layout checks and compare every published operation with its implemented public interface. | Reachable per-message pages and valid links/examples; fields/tags/ownership/ordering/errors/limits match frozen schemas, on both declared native targets. Documentation compilation never substitutes for runtime compatibility. | Docs, Contract |
| DOC-02 | Review shipped artifacts, configuration/help/examples, diagrams and feature status against the candidate implementation and evidence manifest. | Implemented/planned/deferred claims are consistent; runtime/crate diagrams show actual consumption distinctly from plans and retain README links. No unexecuted monitor/library/plugin test is claimed as passing. | Docs |

For each scenario/case record: source revision, test selector, required layers,
artifact identity/provenance and hashes, architecture/environment/configuration,
setup/workload, expected/observed result, command and result, timing/diagnostic
evidence, and any substitute/manual limitation. Use explicit **not implemented**,
**not run**, **passed**, **failed** or **blocked** states. A skipped/unavailable
required fixture/architecture is blocked evidence, not a pass. A failed/blocked
mandatory scenario prevents unqualified conformance; any agreed disposition
must remain visible. Performance dispositions do not waive functional contracts.
Keep test transcripts synthetic and scoped to owned fixtures; production
diagnostics must not log session content.

This document is the specification, not the result manifest. No row is currently
claimed passed. Store execution records with candidate test/qualification
artifacts rather than editing a plan to imply tests ran.
`cargo xtask qualify` ([#122](https://github.com/jackgeek/climon2/issues/122))
writes one record per scenario case: each scenario's required layer on each
qualified platform, taking its tests from the crate READMEs' scenario-to-test
tables. The Release workflow runs it on the exact candidate archives, stores
the records as workflow artifacts and a release asset, and publishes only
when every case passed or has the owner's disposition recorded in
`qualification/dispositions.json`
([distribution](../../distribution.md#release-qualification)).

## Existing fixtures and missing capabilities

The following are reusable starting points, not monitor acceptance evidence:

| Existing source | Capability and boundary |
|---|---|
| [Terminal harness](../../../../crates/climon2-test-term/src/terminal.rs), especially modes at lines 94-154 and screen/history/query/host-signal handling at 156-240, with the [terminal oracle](../../../../GLOSSARY.md#testing)'s [cell and cursor views](../../../../crates/climon2-test-term/src/cell.rs), [host signals](../../../../crates/climon2-test-term/src/signals.rs) and [input injection](../../../../crates/climon2-test-term/src/input.rs) | Native PTY and emulated host with screen/history and mode/query assertions; useful for driving the actual monitor. Per-cell text, width (wide and combining characters), colours and rendition, and cursor position, visibility, shape and blink; OSC 7501 reports and BEL captured with exact bytes, in the order the host's parser acts on them; focus, SGR mouse (press, drag, release, wheel) and bracketed-paste injection only in the modes the application enabled. [Generic terminal](../../../../crates/climon2-fixtures/tests/terminal.rs) and TUI fixture tests prove these against independently specified expectations, and the packaged monitor tests apply them to the monitor. The host ignores blinking-text SGR, so neither it nor the oracle can show it. The oracle's cell, cursor and host-signal views use the same engine as production [`climon2-vt`](../../../../crates/climon2-vt/Cargo.toml), `alacritty_terminal` 0.26.0 with vte 0.15, so an interpretation that engine makes, such as a Unicode width, a wide character at the right margin or DECSCUSR 0 as a steady block, looks correct to both. Monitor TRM tests therefore keep literal, hand-written expectations and never take them from the oracle's view of a session's own output. The harness reader never calls vte's `stop_sync`, so the oracle applies a synchronized update only at its end (or after 2 MiB more output), not after vte's 150 ms timeout: a monitor that held an update open would pass where a real host would show the half-drawn frame, and while an update spans reads `host_signals()` runs ahead of `cells()` and `cursor()`. The monitor never writes a synchronized update to its host ([#112](https://github.com/jackgeek/climon2/issues/112)): while an application's update is open it keeps painting the canvas it painted before it, so the packaged TRM-01 case only shows an update spanning two writes arriving whole, and the hold itself is proven by the monitor's pure supplement. Three additions made for [#1455](https://github.com/jackgeek/climon2/issues/1455) ([#1470](https://github.com/jackgeek/climon2/issues/1470)) are each proven by the harness's own tests: host signals record OSC 2 titles and the title stack's push and pop (`CSI 22 ; 0 t`, `CSI 23 ; 0 t`) with exact bytes, for NOT-04; mouse reports carry Alt and Shift, for CLP-04's rectangles; and a double or triple click is sent as one write, so its outcome does not depend on real time between presses. |
| [Isolation](../../../../crates/climon2-test-term/src/isolation.rs), lines 149-252 | Per-test home/environment, owned processes and leak checks. Ordinary cleanup expectations must be adapted to the deliberately surviving kept and detached sessions owned by a test. |
| [TUI fixture tests](../../../../crates/climon2-fixtures/tests/tui.rs), lines 7-118 | Alternate screen, cursor queries, focus, mouse, paste and resize reports through a PTY, with the exact input bytes the fixture received. They currently test the fixture and harness, not the monitor. |
| [Packaged tests](../../../../crates/climon2-e2e/tests/packaged.rs), lines 11-43 and 68-180 | Real installer/launcher/CLI/daemon/client path and application-observed runtime/resize/log-privacy checks. The same route's public client-library and monitor cases are the other suites the [packaged-test README](../../../../crates/climon2-e2e/README.md) maps. |
| [Native documentation checks](../../protocol/monitor-client/check.py), lines 14-94 | C declaration/example compilation for both target layouts and reference reachability. No linked production library or runtime call evidence. |

The packaged monitor and public-library tests, the Library layer's
instrumented host, the deterministic daemon clock and exhaustion hooks and the
[measurement job](../../../../crates/climon2-measure/README.md) now supply the
other capabilities this list once named as missing; the crate READMEs map their
cases. Genuinely missing release evidence still includes independently packaged
private-dependency fixtures (the mixed-release fixture exists at the Library
layer, #97, and releases have no private dependencies) and a ten-release
mixed-version fixture for PERF-01. Reuse existing fixture capabilities
where suitable, but name necessary extensions before treating scenarios as runnable.
Throwaway selector/rendering prototypes are design sources only.

## Deferred scope

No current gate requires plugin implementation/configuration/interfaces/examples
or plugin test endpoints. Core title/status/activity/attention and monitor
notifications are required. Progress metadata is required where specified,
not a progress-bar interface. Remote forwarding/security, monitor support on
platforms other than macOS, Linux and Windows, user naming/renaming, persisted final archives, old-version cleanup and
selector creation remain deferred. Confirmed Delete and explicit CLI kept-session
creation are in scope. No new session-survival or native-crash isolation guarantee
is introduced.
