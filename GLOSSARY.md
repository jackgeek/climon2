# climon2

climon2 runs a terminal command inside a managed session that users' terminals attach to, detach from and reattach to, and can list and end the sessions that are running.

## Sessions

**Session**:
One run of a command inside a terminal that climon2 owns, identified by a GUID.
_Avoid_: Job, instance, terminal

**Session daemon**:
The detached background process that owns a session's terminal and the command running in it.
_Avoid_: Server, backend

**Host**:
The user's outer terminal that a client writes to.
_Avoid_: Local terminal, outer screen

**Client**:
The participant that connects the user's terminal or a monitor to a session daemon.
_Avoid_: Viewer, frontend, terminal

**Client executable**:
The standalone form of a client.
_Avoid_: Client library, monitor

**Client library**:
The reusable form of a client hosted by another program.
_Avoid_: Client executable, daemon library

**Client embedding**:
The running of client library instances inside another program, one for each session it is connected to, as a monitor and a relay both do.
_Avoid_: Session hosting, hosting (a host is the user's outer terminal)

**Monitor**:
A program that lets the user interact with one session at a time and switch between sessions through clients it owns.
_Avoid_: Dashboard, multiplexer, switcher

**Monitor library**:
The reusable form of a monitor, with no interface of its own, on which the monitor's terminal interface is built and the planned web monitor will be.
_Avoid_: Monitor core, monitor backend, engine

**Virtual terminal**:
A model of a session's screen, kept current from the session's output; the session daemon's is the source of truth, and a monitor's is a copy.
_Avoid_: Screen buffer, emulator, scrollback

**Read-only view**:
What a monitor paints a session from: its virtual terminal copy's cells, cursor, modes and normal history, which painting cannot change.
_Avoid_: Placeholder, snapshot, cell schema

**Hello handshake**:
The first exchange on every connection to a session daemon, in which the daemon identifies its session; frozen across all climon2 versions.
_Avoid_: Ping, version check

**Probe**:
A connection that completes the hello handshake without attaching, used to check whether a session is live.
_Avoid_: Health check, ping

**Session depth**:
How many sessions enclose a session, counting itself; 1 at top level.
_Avoid_: Nesting level, level

**Nested session**:
A session started from inside another session.
_Avoid_: Child session, sub-session

**Live session**:
A session whose daemon answers the hello handshake with the matching session ID.
_Avoid_: Running session, active session

**Detached session**:
A live session that keeps running with no attachments: an ordinary session after a deliberate detach, or a kept session whenever it has none.
_Avoid_: Disconnected session, completed session

**Kept session**:
A session explicitly created to remain alive with zero clients from creation on, however its last client leaves, until its command completes or it is killed; it may be attached at creation or start detached.
_Avoid_: Headless session, persistent session

**Ordinary session**:
A session created with an initial interactive client, which survives zero clients only after a deliberate detach, not before its first attachment or after an unexpected loss of its last.
_Avoid_: Normal session, regular session

**Lifetime policy**:
Whether a session is ordinary or kept, fixed when the session is created.
_Avoid_: Session mode, persistence

**Capabilities**:
The operations or extensions a climon2 participant explicitly advertises as supported; support is never inferred from release versions.
_Avoid_: Features, protocol version

**Startup envelope**:
The internal schema-1 JSON in `CLIMON2_CLIENT_STARTUP` that tells a version-matched client its operation and validated settings.
_Avoid_: Client config, startup arguments

**Stale metadata**:
Session metadata whose session is no longer live.
_Avoid_: Dead session, orphan

**Session metadata**:
The per-session record in climon2 home that describes a session and how to reach its daemon.
_Avoid_: Session file, PTY file

**Session origin**:
The machine, and on Linux the PID namespace, where a session daemon was created, recorded in its session metadata; a session whose origin is another host's is never cleaned up.
_Avoid_: Host, remote session, foreign session

**Discovery pass**:
One enumeration of the session metadata in a climon2 home, probing each session and classifying every entry as live, uncertain, stale or invalid.
_Avoid_: Scan, refresh, poll

**Runtime directory**:
The private, per-user directory holding the sockets that clients use to reach session daemons: one for each climon2 home, unless the user chooses one, which several homes may share.
_Avoid_: Socket dir, run dir, temp dir

**Session log**:
The diagnostic records climon2 keeps about its own processes in one session; never about the session's content.
_Avoid_: Transcript, history, session output

**General log**:
Diagnostic records from a climon2 process that are not tied to any session, such as `list` or `exec` before its session exists.
_Avoid_: Global log, main log

## Attachment and control

**Attachment**:
One client's accepted connection to a session for interactive use, whether or not that client currently controls it.
Probes, passive monitor connections and kill requests are not attachments.
_Avoid_: Session, control

**Passive monitor connection**:
A monitor's connection that receives the session's core metadata, such as its title and status, and is eligible to inherit control, but has not yet become an attachment.
_Avoid_: Observer-only attachment, read-only viewer

**Successor**:
A passive monitor connection eligible to become an attachment when the controller departs, other than by a yield, and control has no remaining attached recipient.
_Avoid_: Backup controller, observer

**Controller**:
The attached client whose input and terminal size drive the session; at most one client is the controller at a time.
_Avoid_: Controlling client, primary client, owner

**Grant**:
The session daemon's act of making an attachment the controller, which starts a new control period and sends a restoration.
_Avoid_: Handover, switch

**Revocation**:
The end of an attachment's current control, distinct from ending the attachment itself.
_Avoid_: Detach, session end, read-only mode

**Control period**:
One uninterrupted period in which a particular client controls a session, numbered in increasing order; every grant begins a new period, and input from an earlier period is discarded.
_Avoid_: Attachment, client identity

**Take control**:
A non-controlling client's request to become the controller; each accepted request, like each attach, is granted at once, so the last one wins.
_Avoid_: Steal, lock, request approval

**Hand-back**:
The grant that returns control, when the controller leaves, to the most recently controlling client still attached.
_Avoid_: Failover, fallback

**Promotion**:
The grant that makes the newest successor an attachment and the controller when the controller leaves, other than by a yield, and no other attachment remains.
_Avoid_: Automatic takeover, failover

**Shown session**:
A session a monitor presents to its user: the selected session of a monitor with a terminal interface, or a session that one of a web monitor's web views holds. A menu over it does not stop it being shown, which distinguishes it from viewing.
_Avoid_: Viewed session, active session, foreground session

**Yield**:
A monitor's deliberate giving up of a session it no longer shows: it stops being an attachment and stays a successor, and no successor is promoted in its place.
_Avoid_: Release, background, detach

**Retake**:
A monitor's taking back of control it yielded, granted only if nobody has controlled the session since.
_Avoid_: Automatic takeover, resume, reacquire

**Detach**:
End one client's attachment without ending the session or its command; it is deliberate only once the session daemon accepts the request.
_Avoid_: Exit the session, kill, stop

**Kill**:
A request, made with `c2 kill` or a monitor's confirmed Delete, to end a session whatever its attachments; it is confirmed only after the command has ended and the session is cleaned up.
_Avoid_: Stop, force-detach

**Hang-up grace**:
The five seconds a terminating session waits, after hanging up its terminal, before killing the jobs still in it.
_Avoid_: Kill timeout, reconnection grace

**Leave policy**:
What a session daemon does after a participant departs and any control succession is resolved.
_Avoid_: Disconnect handler, kill policy

**Client escape prefix**:
The key that begins a client-side action instead of being sent directly to the session's command.
_Avoid_: Hotkey, command prefix

**Take-control key**:
The configurable key a non-controlling client uses to take control of a session.
_Avoid_: Space-to-control, hotkey

**Take control screen**:
The screen a non-controlling client shows instead of session content. `c2 attach` always says the session is being viewed elsewhere; the monitor says so only once another client took control from it, and otherwise says the session is not controlled here.
_Avoid_: Placeholder (an empty field's text), viewer mode, read-only view (what a monitor paints session content from)

**Placeholder**:
The italic text an empty field of a monitor shows to say what the field is for, gone at the first character typed.
_Avoid_: Hint, prompt, take control screen (the screen a non-controlling client shows)

**Run-local dismissal**:
A monitor's record that a confirmed Delete removed a session's row, so that monitor never lists the session again until it exits; nothing is persisted and nothing else is deleted.
_Avoid_: Archive, hidden session, forgetting

## Monitor interface

**Chrome**:
Everything a monitor draws that is not the selected session's own content. **Chrome on** draws a line round the session and round each dialog; **chrome off** sets them apart by their background instead.
_Avoid_: Decoration, UI, frame (the session frame)

**Band**:
The top row of a monitor's chrome: the sessions drawer's heading and, beside it, the selected session's label, status, control and key mode. With chrome off it is drawn as the **status bar**.
_Avoid_: Status drawer, title bar, header (only its part about the session)

**Session frame**:
The line round the selected session with chrome on, in that session's colour.
_Avoid_: Border, window

**Sessions drawer**:
The panel on the left of a monitor that lists every session the monitor tracks: small or collapsed beside the session, which it narrows, large over it as the sessions list, or hidden.
_Avoid_: Sidebar, selector (the earlier interface)

**Sessions list**:
The sessions drawer at its large size: a dialog with a search and a pane about the highlighted session.
_Avoid_: Selector, session picker, switcher, session list window

**Row**:
One session's entry in the sessions drawer, whatever number of lines it takes.
_Avoid_: Item, line, card

**Highlighted row**:
The row the user has moved to while browsing, on which Enter and Delete act; it may not be the selected session's.
_Avoid_: Selected row, cursor, text selection

**Dialog**:
A box drawn over everything else that takes every key while it is open: the sessions list, the command palette, the key bindings screen, the links dialog and confirmations. The annotations editor is not one.
_Avoid_: Popup, modal, window, overlay

**Annotations editor**:
The part of a monitor's screen, below the session, where the user edits the selected session's name, colour and note.
_Avoid_: Annotations dialog, details pane

**Area**:
A part of a monitor's screen that can hold the keys: the session, the small sessions drawer (shown small or collapsed), or the annotations editor while it is open. Dialogs and the top row of chrome are not areas.
_Avoid_: Pane, panel, focus zone, region

**Machine chip**:
A machine's short name on a coloured ground, which marks a remote session wherever a monitor names it.
_Avoid_: Tag, badge, relay label

**Read-only history tab**:
The label over a session's kept history that says why the session cannot be used now.
_Avoid_: Overlay, banner, reconnecting message

**Key mode**:
Whether a command's key runs it alone (**Direct**) or only after the client escape prefix (**Prefixed**).
_Avoid_: Keyboard mode, prefix mode

**Toast**:
A small box a monitor shows for a few seconds over everything else, about an event or with a tip.
_Avoid_: Notification (what a session sends), popup, banner

**Tip**:
One short piece of advice about using climon2, shared in a toast when the monitor starts, each at most twice.
_Avoid_: Hint, key introduction, onboarding

**First-run toast**:
The toast at the first start in a climon2 home that names the command palette's key.
_Avoid_: Key introduction, splash screen, welcome screen, tip

## Status and attention

**Activity state**:
A session's record of being idle, working on its own, or responding to recent user input.
_Avoid_: Connection state, viewing state

**Attention state**:
A session's record of pending or acknowledged user attention and its final command outcome.
_Avoid_: Monitor state, activity state

**Attention episode**:
One request for user attention, including further requests coalesced while it remains pending.
_Avoid_: Notification payload, timestamp, task

**Session status**:
The effective state reported by a session, combining its activity and attention states.
_Avoid_: Lifecycle, connection status

**Viewing**:
A connected controller's unobstructed, ready presentation of its selected session to the user, distinct from retaining control in the background or under a menu.
_Avoid_: Attachment, control ownership

**Deferred acknowledgement**:
An explicit user action's acknowledgement of a session's pending attention (selecting it, jumping to it, or closing the sessions list back to it), held until the monitor views that session and dropped if the user moves on first.
_Avoid_: Auto-acknowledgement, acknowledgement on visibility

**Attention jump**:
`Ctrl+F` by default: moving to the connected session whose pending attention changed most recently, decided when the key is pressed, never the session a notification named.
_Avoid_: Next toast, notification target

**Clipboard copy**:
Text a session's command asked to put on the clipboard, which the session daemon holds instead of setting any clipboard; monitors are told that it changed and how large it is, never its content, and a monitor fetches it to the user's clipboard only when the user runs its copy command.
_Avoid_: Clipboard sync, clipboard offer, paste buffer, OSC 52 forwarding, clipboard pass-through

**Host attention**:
Whether any connected session needs attention, which a monitor reports to its host as its own program status and as the count in its own title, never by forwarding a session's.
_Avoid_: Forwarded status, aggregate session status

**Connection status**:
A monitor's record of whether its client is connected to a session daemon, distinct from the session's last reported status.
_Avoid_: Session status, daemon outcome

**Not-connected row labels**:
The status a monitor shows for a session row without a current daemon status: Starting while its client starts, Awaiting resources while it cannot be admitted, Unavailable when it cannot be reached or reports no status, and Disconnected once its connection is lost. The monitor's own enclosing session has no row at all. A row never seen connected is dropped, not shown Disconnected, once its session is proven gone; a row that was connected keeps Disconnected with its history.
_Avoid_: Error state, dead, offline, unknown status

**Resource-blocked**:
A session row the monitor has not yet given a client because the resources that client, or its release, would reserve cannot be admitted now; the row shows Awaiting resources and is reconsidered fairly. It is local availability, not a daemon status.
_Avoid_: Capped, omitted, queued, evicted

**Final outcome**:
A session command's authoritative result, its exact exit code or signal, which a monitor row shows as Succeeded for exit zero and Failed otherwise, and keeps after the connection ends.
_Avoid_: Completion status, exit status, disconnection

## Annotations

**Annotations**:
A session's name, colour and note, set by the user as the session starts or from any monitor, and held by its session daemon for the session's life; never part of session metadata.
_Avoid_: Details, labels, tags, metadata

**Session name**:
A user's short name for a session, shown before its title.
_Avoid_: Title (what the session's program sets), label (a row's title or command), alias

**Session colour**:
The colour a user gives a session, painting its name and, while it is the selected session, the frame round the session and its label in the band or status bar; never a dialog's frame.
_Avoid_: Tag, theme colour

**Session note**:
A user's free text about a session, edited in the annotations editor.
_Avoid_: Description, comment, memo

## Restoration and presentation

**Restoration**:
The bytes that bring a newly granted controller's terminal to the session's state: retained history, screen, cursor, modes and title, never raw historical output.
_Avoid_: Replay, catch-up, redraw

**Restoration prefix**:
The restoration as the leading part of an attachment's output stream, produced incrementally as the connection drains and followed by live output.
_Avoid_: Snapshot buffer, preamble

**Snapshot point**:
The virtual terminal state, after the last completed output token, that a restoration describes.
_Avoid_: Checkpoint, capture time

**Snapshot mode**:
A monitor's frozen picture of its whole screen, chrome included, in which every press selects text to copy; the session keeps running underneath. Unrelated to the snapshot point.
_Avoid_: Freeze, pause, copy mode, snapshot (the snapshot point)

**Text selection**:
A run or rectangle of a session's text, or of the screen in snapshot mode, that the user marked with the mouse to copy to the host's clipboard.
_Avoid_: Selection (the selected session), highlight, clipboard copy (what a session's command asked to copy). The command name **Copy selection** is the one exception: it copies the text selection.

**Retained history**:
The newest normal-screen history rows, at most `scrollback.max_rows`, that a session keeps for restoration; not a recording of every output byte or alternate-screen change.
_Avoid_: Session scrollback, transcript, session log

**Native scrollback**:
The outer terminal's own history, browsed with its normal scrolling, selection and copy features.
It can contain unrelated output and copies of retained history.
_Avoid_: Retained history, daemon history

**Truncation notice**:
The line `[climon2: older session scrollback was discarded]` that marks, without measuring, retained history lost before it could be restored; a monitor shows the same line above the oldest history row it kept once it discarded older ones.
_Avoid_: History gap, eviction marker

**Presentation**:
The session daemon's per-attachment record of what that attachment's output stream has put its terminal into, such as the alternate screen or an open synchronized update.
_Avoid_: Host state, client state

**Direct presentation**:
Live output forwarded to a controller as filtered tokens, used when its host is no larger than the session in either dimension.
_Avoid_: Raw mode, passthrough

**Derived presentation**:
Live output rendered from the virtual terminal's state, used when the controller's host is larger than the session in either dimension, which happens only beyond the maximum session size.
_Avoid_: Emulated mode, redraw mode

**Canonical presentation**:
A monitor's restorations and live output, serialized at the session's own size for a fresh terminal of exactly that size, whatever size the monitor's host has.
_Avoid_: Monitor presentation, normalized output

**Release**:
The bytes that return a terminal to the normal-shell baseline when an attachment's presentation ends.
_Avoid_: Reset, cleanup

## Monitor links

**Monitor link**:
A secured connection between a hub monitor and a relay on another machine, authenticated and encrypted by climon2 itself whatever carries it.
_Avoid_: Tunnel, remote connection, bridge

**Hub monitor**:
A monitor that also presents and drives remote sessions through monitor links.
_Avoid_: Master, primary monitor, server

**Relay**:
A program, separate from the monitor, that serves one machine's sessions to a hub monitor over a monitor link.
_Avoid_: Slave, relay monitor, agent, proxy

**Link invitation**:
What a relay produces and a hub monitor consumes to establish a monitor link for the first time.
_Avoid_: Connection string, token, pairing code

**Link hold**:
A relay's state, entered when its user cuts a monitor link, in which it refuses every remembered hub monitor until its user accepts links again.
_Avoid_: Pause, block, lockout

**Link revision**:
A numbered, frozen edition of everything two ends of a monitor link say to each other, from pairing to relayed records.
_Avoid_: Link version, protocol version

**Pairing**:
The remembered trust between a hub's climon2 home and one relay, saved in that home and used by every monitor of it. A link invitation creates it, and it ends when either side forgets the other.
_Avoid_: Trusted device, known host, bond

**Unreadable store**:
A pairing store file whose open or read failed; never damaged and never empty.
_Avoid_: Busy store, locked store, damaged store

**Hub home**:
A relay's remembered entry for one pairing: the climon2 home whose monitors may link with that relay, whatever number of them do.
_Avoid_: Hub, hub machine, remembered hub

**Linked monitor**:
One monitor of a hub home, as a relay sees it while that monitor's link with the relay is established.
_Avoid_: Connected monitor, hub connection, link holder

**Monitor instance ID**:
The random value that tells one running monitor apart from the other monitors of its climon2 home on a monitor link.
_Avoid_: Monitor ID, monitor number, process ID

**Key fingerprint**:
The short form of a static public key that each side of a pairing shows its user, so the users of both machines can compare their screens.
_Avoid_: Key hash, thumbprint, key ID

**Remote session**:
A session that a hub monitor reaches through a monitor link.
_Avoid_: Relayed session, foreign session

**Local session**:
A session whose session daemon runs on the same machine as the monitor presenting it.
_Avoid_: Native session, own session

**Session stream**:
The part of a monitor link that carries one client instance's requests and deliveries for one remote session.
_Avoid_: Channel, tunnel

## Web monitor

**Web monitor**:
A planned monitor without a terminal interface of its own, run by `c2 web`, that presents sessions to the user's browsers.
_Avoid_: Web server, web daemon, web client

**Web view**:
The browser side of a web monitor, where the user sees and drives sessions.
_Avoid_: Web client, frontend, web UI

**Holding web view**:
The one web view of a web monitor that presents a session's live terminal, sets its size and sends it input; other web views with that session selected show the take control screen.
Several web views can read a disconnected or finished session's retained history at once without holding the session.
_Avoid_: Controller, controlling web view, active web view

**Notification**:
A message the user's device shows outside the web view, sent by a web monitor through a push service to a paired browser whose web view is not in front. Distinct from a toast, which a monitor draws inside its own interface.
_Avoid_: Toast, alert, push

**Push service**:
The browser vendor's relay that delivers a web monitor's notifications to a device; the browser chooses it, and it can see when a notification is sent but not what it says.
_Avoid_: Push server, notification provider, transport provider

**Screen reader mode**:
A web view preference, off unless the user turns it on, under which the visible rows of the shown session are also given to assistive technology as a list of text rows. New output is not spoken in either state.
_Avoid_: Accessibility mode, accessible mode, screen reader support

**Web view connection**:
The one connection a web view keeps to its web monitor. Its loss is distinct from a session becoming Disconnected, which is the web monitor losing that session.
_Avoid_: Link, session connection, offline

**Browser ID**:
The short fixed value that tells one paired browser from another in the list of paired browsers and in a web monitor's records; a paired browser's name can change, and two can share a name.
_Avoid_: Key fingerprint, key ID, device ID

**Paired browser**:
A browser profile that holds a credential its web monitor accepts, at one address.
_Avoid_: Device, logged-in browser, trusted browser

**Pairing code**:
The one-time code that lets a new browser ask to be paired with a web monitor.
_Avoid_: PIN, link invitation, password

**Check number**:
The short number the new browser and the place that started a pairing both show, for the user to compare before approving.
_Avoid_: Verification code, pairing code, key fingerprint

**Public address**:
An address other than `localhost` at which a transport makes a web monitor reachable.
_Avoid_: URL, tunnel address, hostname

## Protocol and plugin concepts

**Session ID**:
The globally unique identifier (GUID) naming one climon2 session.
_Avoid_: Process ID, session number

**Restoration ID**:
The identifier distinguishing one restoration from others, including restorations in the same control period.
_Avoid_: Control period, snapshot point

**Readiness**:
The state in which a controlling client has completed restoration and may accept application input.
For a monitor, the current restoration must also have been applied to its presentation.
_Avoid_: Connected, granted, attached

**Protocol extension**:
An explicitly negotiated family of additional climon2 messages, identified by a namespaced name and revision.
_Avoid_: Unknown core message, capability

**Plugin**:
An optional extension, written apart from climon2 and chosen by the user, that adds behavior to it.
_Avoid_: Client, protocol extension

**Plugin kind**:
The sort of work a plugin does for climon2, which decides the contract it speaks; `transport` is the only one today.
_Avoid_: Plugin type, role

**Transport plugin**:
A plugin, run as a separate program, that helps a web monitor become reachable from a browser or helps a monitor reach a relay over a monitor link. It never carries session traffic.
_Avoid_: Rendezvous plugin, tunnel, transport

**Web role**:
The work of a transport plugin that makes a web monitor reachable from a browser on another device.
_Avoid_: Web mode, web plugin, server role

**Link role**:
The work of a transport plugin that helps a hub monitor reach a relay, done at one end of a monitor link: the hub end, beside the hub monitor, or the relay end, beside the relay.
_Avoid_: Link mode, relay plugin, client role

**Transport address**:
A name a relay's transport plugin reports for reaching that relay, which only the same plugin beside a hub monitor can turn into somewhere to dial. An address anyone can dial, a host and a port, is not one.
_Avoid_: Tunnel ID, endpoint, public address

**Options file**:
The user's own file in a climon2 home that holds the options of one plugin, for every use of that plugin in that home. climon2 reads it and never creates or changes it.
_Avoid_: Plugin settings, plugin config, metadata file

## Installation

**Launcher**:
The executable invoked as `c2` on PATH that hands off to the current version's CLI.
_Avoid_: Shim, wrapper, stub

**Current version**:
The installed version named by the `current` file in the install layout.
_Avoid_: Active version, default version

**Install layout**:
The packaged directory structure containing the launcher, `current`, and one folder per version.
_Avoid_: Install directory, bundle

**Climon2 executable home**:
The directory holding the install layout: the launcher, `current`, and the version folders.
_Avoid_: Install directory, exe dir, `CLIMON2_EXE`

**Climon2 home**:
The directory where climon2 keeps its data; `~/.climon2` unless `CLIMON2_HOME` overrides it.
_Avoid_: Data dir, state dir, config dir

**Home owner**:
The one host that a climon2 home belongs to, as the home's `owner` record names it: its stable machine ID, or on Linux without one its PID namespace. The first command claims a home without one, every other machine or container is refused, and `c2 home release` removes it.
_Avoid_: Home host, lock, lease

**Installer**:
The program shipped in a release archive that places that release's version into a climon2 executable home and makes it the current version.
_Avoid_: Setup, `c2 install`

**Release archive**:
The single downloadable file for one climon2 version, holding the installer, the launcher and that version's folder.
_Avoid_: Bundle, package, tarball

**Install script**:
The script published with each release that downloads, verifies and unpacks that release's archive and runs its installer.
_Avoid_: Installer, bootstrap, setup script

**Climon2 error code**:
The single exit code climon2 uses for its own failures, chosen by convention to be unlikely to be confused with the command's exit codes.
_Avoid_: Internal error code, failure code

## Configuration

**Setting**:
One named value climon2 reads from `config.toml`, identified by its full path, such as `scrollback.max_rows`. A theme style and the status bar's item list are each one setting.
_Avoid_: Option, config key, field

**Config registry**:
The one list of every setting, each with its type, its default, a one-line description, which reads check it and which artefacts are given it.
_Avoid_: Settings schema, config schema

**Retired setting**:
A setting climon2 no longer uses. `config.toml` may still set it: any value is accepted and ignored.
_Avoid_: Removed setting, deprecated setting

## Testing

**Generic terminal fixture**:
A climon2-owned test program that checks the session contract (args, cwd, environment, exit status, resize) without depending on any shell.
_Avoid_: Test shell, dummy command

**TUI fixture**:
A climon2-owned full-screen test program that exercises alternate screen, cursor queries, focus reporting, mouse, bracketed paste, and resize redraws.
_Avoid_: Fake app, mock TUI

**Client library stand-in**:
A clearly labelled, test-only client library that is exact or carries one deliberate defect, and is never shipped; carrying a defect, it is a faulty library.
_Avoid_: Mock library, fake library

**Link peer stand-in**:
A clearly labelled, test-only program that speaks the monitor link's bytes as a hub monitor or as a relay, exact or carrying one deliberate defect, and is never shipped.
_Avoid_: Mock relay, fake hub, malicious peer

**Plugin stand-in**:
A clearly labelled, test-only transport plugin, a separate program that speaks the plugin contract to its host, exact or carrying one deliberate defect, and never shipped; it stands for every third-party and every hostile plugin.
_Avoid_: Mock plugin, fake plugin, malicious plugin

**Provider stand-in**:
A clearly labelled, test-only program that takes the name of the command-line tool a transport plugin drives, plays one scripted run of it and records how it was called and stopped; it is never shipped.
_Avoid_: Mock provider, fake tailscale, stub

**Browser stand-in**:
A clearly labelled, test-only program that speaks a web monitor's protocol as a browser would, exact or carrying one deliberate defect, and is never shipped; it stands for every visitor and every faulty or hostile client.
_Avoid_: Mock browser, fake client, headless browser

**Transport stand-in**:
A clearly labelled, test-only HTTPS front on the same machine that gives a web monitor a public address and can drop, stall or alter what it carries; it is never shipped.
_Avoid_: Fake tunnel, mock ngrok, reverse proxy

**Push service stand-in**:
A clearly labelled, test-only program that receives a web monitor's notifications, decrypts them with its own code and answers as a push service may; it is never shipped.
_Avoid_: Mock push server, fake FCM

**Impostor stand-in**:
A clearly labelled, test-only program that answers at a web monitor's address while the web monitor is stopped, and serves the pages of hostile sites; it is never shipped.
_Avoid_: Fake server, attacker, evil server

**On-path proxy**:
A test-only TCP proxy placed between a hub monitor and a relay that can drop, delay, reorder, replay, edit and inject the bytes it carries; it stands for every attacker on the path of a monitor link.
_Avoid_: Man in the middle, network simulator

**Protocol transcript**:
The recorded bytes of one complete exchange in one link revision, or in one version of the transport plugin contract, that each side must reproduce exactly and that never changes once that revision or version ships.
_Avoid_: Golden file, wire capture

**Content fixture**:
A recording of one scripted real session, holding the client interface events it produced and the unencrypted link records they become, that every operating system's test run replays on both ends of a monitor link.
_Avoid_: Session capture, sample data

**Second-release fixture**:
A clearly labelled, test-only second release, installed beside the release under test in a sibling version folder: the client library source built with its own release identity and without test hooks but the hook clock, a session daemon with its release compiled in and a private behaviour of its own, and an installer that installs it as that release, so that a call or a connection crossing releases shows. Its daemon does not offer `annotations-v1`, as a release from before that family would. It is never shipped.
_Avoid_: Fake release, old version

**Terminal oracle**:
The test harness's emulated host, whose visible cells, cursor, modes, bells and status reports stand for what a user observes in their terminal.

**Shell profile**:
The test harness's description of how to start one shell in a controlled way and drive it in tests; the only place climon2 knows about specific shells.
_Avoid_: Shell config, shell adapter

**Host model**:
The test harness's description of how one qualified host terminal creates, feeds and closes the pseudoconsole it gives a client.
_Avoid_: Host profile, host emulation

**Smoke test**:
The one end-to-end check per operating system that a freshly installed climon2 can start a session of that system's shell from that shell, be listed, be reattached, exit with the command's status, and leave nothing behind.
_Avoid_: Sanity test, canary

**Platform seam**:
One platform-specific concern behind an interface that is the same on every platform.
_Avoid_: Piece, native module

**Platform file**:
A source file that holds the code for one operating system, or the code Linux and macOS share, named by its suffix.
_Avoid_: Native source, OS file

**Platform scenario**:
A whole-product scenario that only one operating system has, run on that system at release and whenever its platform files change.
_Avoid_: Native scenario, OS test

**Release gate**:
A check that must pass before a version can be released.
_Avoid_: Quality gate, CI check

**Release qualification**:
The release gate between building and publishing that runs the complete acceptance matrix on the exact candidate archives, natively on x86-64 GNU/Linux and both macOS architectures, and publishes only when every scenario case passed or has the owner's disposition.
_Avoid_: Release check, certification

**Evidence record**:
What release qualification stores for one scenario case, one required layer of one scenario on one platform: its state (not implemented, not run, passed, failed or blocked), the tests and artifacts behind it, and what was observed.
_Avoid_: Test report, result manifest

**Disposition**:
The owner's recorded decision to accept a scenario case that did not pass, which lets the release be published while staying visible in its evidence records; it names its exact scenario and layer, so a performance disposition never waives a functional case.
_Avoid_: Waiver, exemption

**Measurement job**:
The PERF-01 run of the test-only `climon2-measure` harness on a release candidate's exact archives, on hosted macOS arm64, macOS x86_64 and Ubuntu runners; a missed target is recorded as a failed Measure case needing the owner's written disposition, never as a failed build.
_Avoid_: Benchmark, perf test

**Standalone baseline**:
One `c2 attach` per session, each in its own terminal, doing the work a Measure case gives the monitor; the comparison every PERF-01 case reports.
_Avoid_: Control group, fewer-process savings

**Ticket gate**:
`cargo xtask check`: the local qualification for one change, which mutates only the functions it adds or changes and measures mutation load for one round.
_Avoid_: Fast gate, quick check

**Full gate**:
`cargo xtask check --full`: the local qualification run once before a feature branch merges to `main`, which mutates whole changed files and measures mutation load for five rounds.
_Avoid_: Slow gate, complete check

**Stage timeout**:
How long one earlier test stage of a mutant (library tests, or its crate's integration tests) may run before it counts as killing the mutant: 10 times that stage's unloaded run, at least 2 seconds. The full-workspace stage has none; the mutator's timeout for the whole run bounds it.
_Avoid_: Mutant timeout, lib timeout
