# climon2-daemon

Real session daemon library with a thin executable on macOS, Linux and
Windows; no client implementation or descriptor passing. The daemon owns the
VT engine, bounded scrollback, terminal restoration and live presentation.

The daemon's `src/pty.rs` is one neutral file on every platform (#1659): the
PTY mechanism is `climon2-platform`'s `pty` seam (`pty::Hosted`), and the
daemon keeps its policy there: the fault hooks, the pacing of job looks, the
hang-up grace, the command's result as the wire carries it, and how a start
failure (`pty::StartFailure`, a status and a fixed message) ends the session.
The command inherits the daemon's environment, the session's that `exec`
built, and the seam adds only `CLIMON2_SESSION_TERMINAL` (`climon2-platform`'s
`enclosing::terminal`, #681). On Windows (#317) the command runs in a
pseudoconsole of the bundled ConPTY, `conpty.dll` loaded from the daemon's
own folder beside `OpenConsole.exe` (either missing fails startup with 125),
inside a session job. The command is resolved through the session's `PATH`
and `PATHEXT` (#322): one not found is 127, as on Unix, and one that cannot
start, a refused batch argument or an unusable working directory, such as
one over 260 characters, is 126; there is no exec helper or startup socket. The command's end comes from its leader's handle,
its status is kept in full and logged as `command exited status=0x...`, and
`--readiness-fd` is the inherited pipe's handle value. `tests/windows.rs`
checks the binary's own answers; `climon2-cli`'s `tests/exec_windows.rs`
runs it as `exec` does.

The library's `withhold(family)` leaves one family out of every hello the
process's daemon sends, so no Open selects it. The shipped daemon never
calls it. Only the test-only second-release fixture does, withholding
`annotations-v1` as a release from before that family would (#943, STR-10).

## CLI-to-daemon API

```text
climon2-daemon --session-id GUID --home CANONICAL_ABSOLUTE_HOME \
  --socket ABSOLUTE_SOCKET --version SEMVER --cli-pid PID \
  --lifetime ordinary|kept --readiness-fd FD --rows ROWS --cols COLS \
  --scrollback-max-rows ROWS --assembly-records COUNT --assembly-bytes BYTES \
  --assembly-ms MILLISECONDS --clipboard-kib KIB --cwd ABSOLUTE_CWD \
  [--log FILTER] -- COMMAND [ARG...]
```

Options are private, order-independent, unique and required except `--log`.
`--scrollback-max-rows` sets the VT engine's retained normal-screen history.
`--assembly-records`, `--assembly-bytes` and `--assembly-ms` are the
notification assembly limits (`payload.assembly_records`,
`payload.assembly_bytes` and `deadlines.assembly_ms` of `monitor.limits`)
that `exec` validated, each in its setting's range; they stay fixed for the
session's lifetime (#98).
`--clipboard-kib` is the largest clipboard copy the daemon holds, in units of
1,024 bytes: `payload.clipboard_kib` of `monitor.limits` as `exec` validated
it, 1 through 65,536. It too is fixed for the session's lifetime (ADR 0023,
#1273).
`--lifetime` is the session's startup policy, its
[lifetime policy](../../GLOSSARY.md#sessions): `ordinary` for `c2 exec`,
`kept` for `c2 exec --keep` and `c2 exec --detached` (see the leave policy below). Any other
value is an invalid invocation. Core's `lifetime::Lifetime` owns both spellings.
All tokens after `--` are untouched OS-string command arguments. The CLI
resolves home/socket/version, computes the session environment, and supplies
initial terminal dimensions. The daemon does not reconstruct runtime values
from display metadata or modify the inherited command environment, but for
`CLIMON2_SESSION_ANNOTATIONS`.

`CLIMON2_SESSION_ANNOTATIONS`, when set, holds the
[annotations](../../GLOSSARY.md#annotations) the session starts with, as the
JSON object of an Annotations changed (#600). It is in the environment and not
an option because other users of the machine can read a process's arguments.
The daemon takes it out of its environment before it starts any thread
(`startup::annotations`), so the command never sees it. A value that is not a
whole valid object fails startup with 125 and `cannot set the session's name,
colour or note`, before anything is created.

Use `platform::daemon::spawn(command, |command, fd| { ... })`. Append
`--readiness-fd FD`, then `-- COMMAND ARG...`, **inside that closure**: options
after `--` belong to the command. The inherited descriptor is adopted with
`ReadinessWriter::from_inherited` before PTY spawn and made close-on-exec.
`PendingDaemon::wait_ready(&[metadata_path, socket_path])` receives:

- `Readiness::Ready` only after successful command exec, usable PTY/socket,
  and atomic 0600 `<home>/sessions/<guid>.pty` publication under 0700 sessions.
- `Readiness::Failed { code, message }`: 127 not found, 126 cannot execute or
  inaccessible cwd, 125 daemon failure. Messages are useful, static,
  single-line diagnostics without command/argument/environment content.

`--log` is the CLI's already-read `CLIMON2_LOG` value. Unset means the shared
debug/release default; the daemon does not reread that environment variable.
The command still inherits its original `CLIMON2_LOG` unchanged. Shared
`LogFile::session`, dispatcher and capped stderr capture provide daemon logging.
The panic hook intentionally omits panic payloads, which may contain secrets.

### Exact environment and launch confirmation

portable-pty 0.9.0 unconditionally supplies `SHELL`, even after `env_clear`.
The daemon spawns its own private `--exec-command` entry point on the PTY
(the entry points and their arguments belong to `climon2-platform`'s
`pty::helper`),
passing the original OS strings, explicit cwd, and an exact copied environment.
That entry point removes `SHELL` **only when originally absent** and directly
execs the command. Empty and non-UTF8 inherited values remain unchanged.

On Windows there is no exec helper. The daemon instead starts its own private
`--break-console <leader PID>` entry point, detached, when a Break request
arrives ([#326](https://github.com/jackgeek/climon2/issues/326)): it attaches
to the command's console, once the command has joined it, generates
`CTRL_BREAK_EVENT` there and exits 0, or 125 when it could not. On Unix that
entry point is an invalid invocation.

A short-lived authenticated `<private runtime>/<guid>.exec` socket confirms the exec:
the helper sends an attempt marker, and successful exec closes its CLOEXEC
connection; failed exec sends 126/127. Its path comes from the shared bounded
runtime layout, not from home, executable, checkout or the supplied session
socket path. A valid 103-byte session socket must not grow when naming the
helper socket. The helper adds no environment variables.
Both sockets are bound under the shared private-directory/umask seam before
starting stderr's capture thread. The startup socket is removed on every
controlled startup path. The outer CLI readiness deadline remains five seconds.

## Ownership and lifecycle

One event loop owns the master, and reads output and writes input through one
owned duplicate of it. It never takes portable-pty's writer, whose drop types a
newline and the end-of-file key into the command's terminal.
`Session::read_pty` is the sole PTY reader, through `Pty::read_output`;
there are no other cloned readers or master handles, so closing the master and
that duplicate hangs the terminal up.
**ADR 0003 / #27 review rule:** reviewers must preserve this single-reader
call graph. A textual ownership assertion would not prove it, so no vacuous
architecture test is claimed.

The daemon owns the session's virtual terminal (`climon2-vt`, ADR 0007). Every
loop iteration reads at most 32 KiB from the PTY and feeds it to the VT,
whether or not any client is attached; a slow or absent client never stops the
command's output. Between iterations the loop sleeps until its next turn has
work (#1461): it waits, through the platform waiting seam and without reading,
on the PTY (output, and room while it takes none of the input it is owed), the
listener, each connection (frames while it receives, room while output is
queued) and the self-pipe that SIGTERM and SIGCHLD write. While work
is under way that it looks at every turn (the command's end, a synchronized
update, a restoration, input the PTY still takes, queued output, a connection
without its hello or closing, and a clipboard copy still on its way) the wait
lasts at most 2 ms; otherwise it lasts until the next deadline: the next job
look, the status detector's next sample or user-window end, the end of the
initial attach window, or the end of the five seconds that input left behind
may hold a client's up (#2251). The loop empties the self-pipe before a turn
looks for signals, so a signal that comes after that look, even just before the wait
begins, ends the wait. A session whose command prints nothing so wakes its
daemon about twice a second, not 500 times. On Linux a running command whose
terminal every process closed would end each wait at once; the platform then
holds the command's side open until the command ends, so its daemon sleeps too,
and what is printed once the terminal is opened again still arrives (#1909).
On Windows the platform's output thread and a thread that waits for the
command's end raise a socket that the same wait watches, so the loop sleeps
there too; the input thread raises it once a full queue has room again. A
command that left its console and goes on ends no wait (#1926, #1921). The VT's terminal replies go to the
PTY; its filtered live output goes to the controller only.

Authenticated connections use core's typed protocol messages and connection
states. Incremental nonblocking decoding enforces an absolute two-second hello
deadline and bounded frames, and reads no further than the frame it is
decoding. Up to 64 concurrent connections are admitted;
a further connection is closed unanswered. Each connection's outgoing queue
holds at most 16 MiB of records other than live output, each queued frame
charging its allocation and its place in the queue until it is written whole.
Restoration prefixes are produced incrementally, whenever less
than 1 MiB is queued, while live output waits behind them. A controller whose
waiting live output would exceed 16 MiB is behind
([ADR 0027](../../docs/adr/0027-a-client-that-falls-behind-is-restored-not-dropped.md),
`session/delivery.rs`): further output is skipped, and once less than 1 MiB
is queued and it has confirmed its last restoration, it gets a replacement
restoration in the same control period (`Control::redraw`). Its requests go
on under the restoration it was ready under until it confirms the new one
(`Controlling::open_since`). Any connection
that accepts none of its queued bytes for five seconds is treated as lost. A
controller that does not send `Ready` within 30 s plus one second per 4 MiB of
restoration prefix is also lost. Probes remain serviceable throughout.

### The frozen hello, then daemon wire revision 1

A connection's first frame must be a valid frozen hello of protocol 1
(`core::protocol::HelloRequest`) within two seconds of accept: a frame
length outside 1 to 1,048,576 bytes, any other type (refused as soon as its
type byte arrives), malformed JSON, another protocol or the deadline closes
the connection without a byte. Hello advertises the frozen tokens and
`state`, then `daemon-wire-v1`, `monitor-v1`, `title-v1`, `status-v1`,
`notification-v1`, `progress-v1`, `focus-v1`, `clipboard-v1`, `annotations-v1` and `yield-v1`, and `daemon_wire_v1` with 1,048,576-byte request and server
frame limits (`core::hello::advertise_revision1`). Every frame after hello is
[daemon wire revision 1](../../docs/for-humans/protocol/daemon-client/README.md), the
only protocol after hello since the version-private one was retired (#104):
a type revision 1 does not define, a second hello or a retired private type
included, is `unknown_message_type`. Every revision-1 frame
is read and written by core's `wire` codec: a frame its prefix declares
oversized is refused before its body arrives, request IDs must strictly
increase (a rejected request still consumes its ID), and a stream ending inside
a frame is `truncated_frame`. A connection-fatal failure queues a best-effort
Fatal error, replacing unsent output, and closes the connection; a stream
ending between frames just closes. Frames read before the end are still
served, so a peer may send Leave and half-close.

#### How a connection closes

A client should be able to read the last record it was sent, though it has
requests in flight that nobody will read. Linux and macOS keep that record
for it whatever happens. Windows discards it when the daemon closes with such
requests unread, or when the client writes to a connection already closed. So
there the daemon ends its own side first, discards what the client still
sends, and closes once the client closed its end (`SocketStream::may_close`,
[#2224](https://github.com/jackgeek/climon2/issues/2224),
[#2229](https://github.com/jackgeek/climon2/issues/2229)). These are all the
daemon's closes:

| Close | Waits for the client's end on Windows |
| --- | --- |
| After a Fatal error | Yes |
| After a rejected first role, an accepted Leave or a standalone Kill's answer | Yes |
| At the session's end | Yes, for a second after a client last took some output, and 30 seconds at most (the final flush) |
| Traffic that never completed a hello | Yes, as one rule covers every close the daemon chose, though nothing was written to lose |
| The client ended its side, or the transport failed | No wait: there is no more to come from the client |
| A 65th connection, or a peer of another user | No: nothing was written |
| A client that is lost: no progress for five seconds, more than 16 MiB of records unread, no Ready in time, or an attachment that can never control or be restored again | No: no record says why, records still queued are dropped too, and the end of the stream is the whole message |
| The daemon's own failure to go on | No: it ends at once, and nothing it could wait with is left |

A client that keeps its end open, or keeps sending, holds a closing
connection for five seconds after the daemon last wrote to it, on the turn
clock, and is then lost (`Connection::stalled`); the session's end does not
wait for that. A client that fell behind the session's output is not closed but
restored (ADR 0027), so none of this holds it. Until then the connection counts toward the 64, serves no
request and is given no session output, and what it sends is discarded 4 KiB
at a time and never held. The daemon takes a turn every 2 ms meanwhile. A
client that reads nothing within those five seconds can still lose the
record.

A monitor Open registers a **passive monitor connection**. It is not an
attachment: the leave policy and the hello `state` (so `c2 list`'s
STATE and CLIENTS) never count it, and registering never acquires control,
though the registration may inherit it (see below).
Open selects the requested families this daemon supports (required ones must
all be; unknown or unsupported optional ones are dropped) under a fresh
connection GUID. Its success Response is followed by one Initial metadata
record captured in the same loop step: the title by value when `title-v1` is
selected (unavailable otherwise), the stored effective status when
`status-v1` is selected (unavailable otherwise), the retained progress when
`progress-v1` is selected (unavailable otherwise), and the command's result
once the daemon knows it (null before). `notification-v1` is selected only
with `status-v1`: optional without it, it is dropped; required without it,
the Open is rejected with `unsupported_capability`.
The daemon holds the last OSC 52 clipboard write in the command's output, in
memory, for the session's life (ADR 0023, #1273): up to `--clipboard-kib`
units of 1,024 bytes, each held write replacing the one before it and taking
the next copy number. It tells every connection that selected `clipboard-v1`,
whatever its control, with a
[Clipboard](../../docs/for-humans/protocol/daemon-client/event-clipboard.md)
notice after the live output read with the write: the copy's number and
size, never its bytes, or that a write was too large, with the session's
limit, which leaves the held copy as it was. A connection that opens while a
copy is held gets a held notice after its Initial metadata, after the
Annotations changed where that follows. Reads, primary-only, empty and
invalid writes report nothing (`clipboard::copy`).
[Pull clipboard](../../docs/for-humans/protocol/daemon-client/request-pull-clipboard.md)
answers with the held copy's number and size, or with none, and then sends
that copy's bytes as chunks of at most 65,535 bytes and an end record. The
chunks come from one snapshot, so a copy made meanwhile does not change them.
A connection has one pull in flight: a second is `invalid_state`. Chunks are
queued only while the connection has less than 1 MiB waiting, so a pull
raises neither the frame ceiling nor the output queue's bound. The daemon
logs a copy's number and size, never its bytes.
The daemon holds the session's
[annotations](../../GLOSSARY.md#annotations), its name, colour and note, in
memory for the session's life (ADR 0015, #850), starting with any
`c2 exec` was given (#600). Every hello reply carries their current value. A connection that selected
`annotations-v1` gets an
[Annotations changed](../../docs/for-humans/protocol/daemon-client/event-annotations-changed.md)
with the current value right after its Initial metadata, before any grant,
and after every change, whatever its control. Set annotations from any such
connection is refused without the family (`unsupported_capability`), under
committed termination (`session_terminating`) and with no field or an
invalid one (`invalid_argument`, nothing changed); a change goes to every
subscriber, the sender first, before the sender's Response
(`session/wire/annotations.rs`). Annotation values are never logged.
Every later change of the application title that the VT reports
(`Fed::titles`, one per change, by value) goes as a Title changed to each
registration that selected `title-v1`, whatever the control state; titles are
inert text, never logged. A monitor Open is accepted during committed
termination too, since that rejects new interactive work only.

Leave removes the registration in the same step, before any later
departure can promote it, answers `left` with `attachment_detached: false`,
and closes the stream; nothing sent after it is served. Leave before any Open, and a later Open or Kill on a registered
connection, are `invalid_state` and the stream goes on. A rejected first role
(an unsupported revision, or an unknown or unsupported required family) has
no effects, carries the command's result as `known_final` once the daemon
knows it, and ends the stream. On a connection without an attachment, Input,
Resize and Ready are rejected without effects and the stream goes on, with
any registration kept: `invalid_state` before any Open, `not_attached` on a
registration or a standalone Kill's connection. Focus is
`unsupported_capability` unless the connection's Open selected `focus-v1`,
and Set viewing and Acknowledge unless it selected `status-v1`, then
`not_attached` on a registration. Acquire is `invalid_state` before any
Open or on a standalone Kill's connection, which leave nothing to convert.
Registrations share the
connection cap, the 16 MiB bound on records and the five-second no-progress loss.

A monitor Open may select `yield-v1` (ADR 0019, #1308); an interactive Open
never does: optional there it is dropped, and required it rejects the Open
with `unsupported_capability`. With it, a monitor
[yields](../../GLOSSARY.md#attachment-and-control) a session it stops
showing.
[Yield](../../docs/for-humans/protocol/daemon-client/request-yield.md) ends
the connection's attachment and keeps the connection, which is the newest
registration again: a controller gets its release, control is handed back
to the most recently controlling remaining attachment, and nobody is
promoted, so with no attachment left the session runs on with no
controller, ordinary or kept (`control::yielding::yield_control`). All of
it precedes the success, `yielded` with `changed: true`; a registration's
own Yield is a no-op (`changed: false`).
[Retake](../../docs/for-humans/protocol/daemon-client/request-retake.md)
names a control period. It is granted, as an Acquire by a registration is
but for reason `retake`, only while the session has no controller and that
period is the last one issued (`control::yielding::unclaimed`); otherwise
it is answered `retake_declined` with no effect. The daemon compares the
period alone, so Retake gives a client nothing its own Acquire would not.
Both are `unsupported_capability` unless the connection's Open selected
`yield-v1`, and `session_terminating` during committed termination; a
Retake that would be granted is `resource_limit` once the last period is
issued (`session/wire/yielding.rs`).

A session that ends sends its
[last screen](../../docs/for-humans/protocol/daemon-client/event-restoration-begin.md#last-screen)
(#1913) to the connection that yielded control last, once, as the command's
result becomes final and before that connection's Command final. It is owed
only while no control period has started since the yield and the connection
is still registered (`control::yielding::Yielder`, `Control::last_screen`).
It is a canonical restoration under a new restoration ID of the period
yielded, whose Restoration begin says `last_screen`, and it admits nothing:
the connection stays a passive monitor connection. It is queued whole in
one turn, so the daemon waits for no reader, and it is not sent when it
would take the connection's queue past 8 MiB, half the live queue limit, or
while a synchronized update is pending (`session/wire/yielding.rs`,
`session/delivery.rs`).

Every revision-1 connection shares these bounds (#90): it counts toward
the 64 connections, and a record that would take what is queued besides live
output past 16 MiB (each
queued frame charges its allocation and its 32-byte place in the queue
until it is written whole, so even empty frames are bounded), or a
queue that accepts nothing for five seconds, loses it at once: its stream
just closes, so a slow peer reads a gap-free prefix of its records and then
the end, while every other connection, the PTY and control go on. The
largest frame either way is the advertised 1,048,576 bytes
(`connection::frame_limit`), and titles are at most 4,096 bytes, so a
metadata record stays within 16,384 bytes. Request IDs, control periods and
restoration IDs never wrap: the last request ID,
18,446,744,073,709,551,615, can be served but no request follows it, and
once the last period or restoration ID is issued (`control::authority::Issued`, which
hands out a `Fresh` pair only while both can advance), work that needs a
new one is refused before its effects with `resource_limit`: an
interactive Open, an Acquire by anyone but the controller and a Resize
whose restoration would need a new ID. No registration is then promoted,
and a departing controller hands back to nobody: each remaining attachment
is explicitly failed (its connection closes), since the hello `state`
cannot describe attachments without a controller.

An interactive Open attaches an ordinary **interactive attachment**, under
the attachment, control and leave policy every attachment shares. Its success Response and Initial
metadata come first, then, in the same loop step, Control granted (`attach`)
and Restoration begin; the restoration's Display chunks and Restoration
complete follow as the connection drains, then live Display under the same
period and restoration ID. Grants and replacement restorations are reported
at once, before their snapshot, which waits for the pending size to apply
and for any synchronized update to end. A host dimension above 65,535 is
`invalid_geometry`, and an interactive Open during committed termination is
`session_terminating`; both end the stream. Input, Resize, Ready and Focus
are checked in the
[documented order](../../docs/for-humans/protocol/daemon-client/README.md#implemented-authority-checks):
family, role, attachment, termination, control, period, restoration, then
readiness, and finally their own arguments (empty Input is
`invalid_argument`, a geometry beyond 65,535 `invalid_geometry`). Display
carries restoration, live output and the release of the presentation, at
most 65,535 bytes per frame and never empty; Control revoked follows the
release, with `takeover` when another attachment takes control and
`session_ending` when the session ends while it controls. A ready
controller's applied resize reports Geometry when the session geometry
changed. Acquire by a non-controlling attachment takes control at once: its
Control granted (`acquire`) and Restoration begin precede the changed
success, and its restoration follows; the controller's own Acquire is a
no-op naming its current authority. Leave is an accepted detach: the
release, then hand-back (`hand_back`) to the most recently controlling
remaining attachment, then `left` with `attachment_detached: true`; during
committed termination it still removes the attachment after releasing a
presentation it has. Focus (`focus-v1`) remembers the controller's desired
focus for its control period: a change while the application has mode 1004
on queues `ESC [ I` or `ESC [ O` with the controller's input, in request
order (3 bytes accepted), nothing otherwise, and newly enabled reporting
(`Fed::focus_enabled`) queues the known state once with the daemon's
terminal replies.

A registration's Acquire converts it into an attachment that takes control
at once, of a starting or detached session too: any previous controller gets
its release and Control revoked (`takeover`), then the registration gets
Control granted (`acquire`) and Restoration begin before the changed success;
the hello `state` then counts it, and it stays an attachment when another
client takes over. **Succession:** when a controller departs, by Leave or
any loss, control is handed back (`hand_back`) to the most
recently controlling remaining attachment; when none remains, the newest
registration is promoted (`successor`): it becomes an attachment with a
grant and a restoration. Only then does the leave policy apply, so a
registered monitor keeps a session alive through its last attachment's
departure. Committed termination refuses Acquire (`session_terminating`)
and promotes nobody; a registration promoted before the termination
committed ends with it like any attachment. A Leave read after a promotion
is that attachment's accepted detach (`attachment_detached: true`).

A converted registration has **canonical presentation** (`Effect::Convert`,
`Delivery::canonical`): each of its grants keeps the session geometry, so
acquiring or inheriting resizes nothing, and each of its restorations is
`Vt::canonical`'s, serialized at the session geometry for a fresh terminal
of that size whatever host size anyone reported, with live output Direct.
A host change that keeps the geometry keeps its restoration; once ready, a
Resize that changes the geometry is followed, when applied, by Geometry and
at once a replacement Restoration begin at the new geometry within the same
period, before any Display at it, so its model is never reflowed in place.

Activity and attention (`src/status.rs`, #91 and #92) follow the
[session status mechanics](../../docs/for-humans/behaviour/session-status.md) in all three
detection modes: heuristic, explicit and fallback.
A pure detector holds both state machines; every event takes the turn's
clock reading, and its random source is injected. The loop reads the clock
once at the start of each turn, so accepted input (Input from the ready
controller) comes before that turn's timer
and sample work. After reading the PTY the loop polls the detector: a due
sample copies the active viewport's characters (`Vt::viewport_characters`), its size
and the application title, never per output byte. The first baseline is
taken before any command output. Each sampling delay is a fresh draw from
500 to 1,500 ms, clamped to the hardcoded 10,000 ms agent deadline; changed
characters at the same size or a changed title start agent work and restart
that deadline, a resize replaces the baseline (restarting an armed agent
deadline) without starting work, and content is compared before the
deadline expires, which ends agent work and requests attention in the same
event. Each accepted input re-arms a 2,000 ms user window, clears pending or
acknowledged attention, and suspends sampling; its end is idle with a fresh
baseline. Focus, the daemon's terminal replies and paste cleanup are not
input. Every effective change goes as Status changed to the `status-v1`
connections, before an Input's or Acknowledge's Response; only effective
changes replace the stored UTC change time. Episodes count from 1, coalesce
while pending, survive acknowledgement and are never wrapped: a request
that needs one after the last counter starts no episode, is logged, and
every later Acknowledge is `resource_limit`. Input holding only focus
reports (`ESC [ I`, `ESC [ O`), which an ordinary client forwards from its
terminal once the application turns focus reporting on, is not user input;
query replies never arrive, since the daemon alone answers queries. The published result
gives the final status, carried by Command final, and stops observation.
Set viewing records the controller's latest viewing for its control period;
Acknowledge needs it true.

The loop also feeds the command's output through `Vt::feed_observed`, and
`status::interpret` (`src/status/signals.rs`) parses each observed sequence
once, in stream order: an OSC 7501 capability query (`?`) is answered with
`status::QUERY_REPLY` among the daemon's terminal replies and drives
nothing; a valid root report (Program Status Protocol 0.4 validation; any
report with an `id` drives nothing, so no child record is kept), an OSC 133
`A`, `B`, `C` or `D`, and a full reset (`ESC c`) are `Signal`s for
`Detector::signal`, which samples the terminal as of the signal when it
needs a fresh baseline; their changes are reported after the read's live
output. Root `working` is agent work without a deadline, which a user
window's end restores while the explicit scope's root record says so; root
`idle`, `done`, `blocked` and `error` request attention; `error` and `clear`
start the 10,000 ms fallback quiet deadline, which changed characters, a
changed title or a resize restart (never agent work), which a fresh root
report or shell boundary ends, and whose expiry resumes heuristics without
attention. `A`, `C` and `D` retire the scope to idle heuristics with a fresh
baseline; `A` excludes prompt rendering from heuristics until `B` or `C`;
`B` only rebases. A full reset rebases heuristics and acts as `clear` in
explicit or fallback detection; a soft reset is not a signal. The VT strips
every OSC from host output.

Notifications and progress (#98) come from the same observed sequences
(`status::signals`): OSC 9 text (a numbered first parameter is a control
operation, OSC 9;4 progress included), OSC 777 `notify` and OSC 99 chunks
(`status::notifications`). `status::assembly` assembles OSC 99 chunks under
the exec-provided limits, discarding an assembly that passes a bound and
expiring one at its fixed lifetime with a logged diagnostic and nothing
completed, and makes text inert UTF-8 within the release-constant bounds
(titles 4,096 bytes, bodies 8,192, records 16,384), ignoring oversized
notifications. A completed notification requests attention through
`Detector::notify`, so its Status changed, if any, precedes its Notification,
which carries the pending episode. `status::progress` normalizes OSC 9;4
against the cached number and reports only changes. Notification and
Progress changed reach every connection that selected their family, in
stream order with the status changes and whatever the control state.

The daemon keeps the command's result as its wait status gives it
(`core::wire::CommandResult`): a normal exit's raw status, or a signal's
number, never folded together. It publishes the result
once, when it is final, so that no more of the command's output follows
Command final: for a command that exited by itself, when the PTY drain after
the reap ends (end of output, `PTY_DRAIN_IDLE` 100 ms without output, or
`PTY_DRAIN_CAP` 1 s after the reap), at the end of an output pass that
delivered the drained output, once nothing it produced is held back from a
connection, and before the exit report waits for `Ready` or the initial
attachment. Held back means a restoration in progress (its frames, then the
live backlog behind it), a controller that is behind and not yet restored
again, unless termination is committed, or a pending synchronized update (which holds a
derived update and every grant's snapshot); each ends within its own bound,
by completing or by the loss of a reader without progress for 5 s, and by
the 150 ms latch (#203). A grant after Command final still replays the
screen. A termination (`Kill`, final unexpected departure, authoritative
failure such as a failed PTY read, or initial deadline) that begins after the
reap does not cut that drain short: `begin_shutdown` first observes the
command, and if it has exited the hang-up waits until the drain ends and
Command final is published (owner decision on #88, 2026-11-14). A failed
read during the drain counts as idle, so the drain goes on and ends as usual.
After a hang-up of a running command, which stops PTY reads, the result is
published when the end of the command is learned at the end of the grace
(`HANGUP_GRACE`), with any result already reaped. Every passive monitor connection and interactive
attachment then receives Command final, with the final status when it
selected `status-v1` and a null one otherwise; the controller receives the command's last output
before it, then its release and Control revoked (`session_ending`). Later Opens get the result in their Initial metadata,
then their one Command final as the session ends, however it ends (#259),
and later first-role rejections carry it as
`known_final`. A hang-up the daemon cannot confirm publishes the result
only if the command was already reaped, and nothing otherwise.

A valid standalone Kill takes the Kill role (never an attachment) and
commits termination, and later kills join that one hang-up grace without
restarting it. It is
answered when the session ends: `termination` with the result and
`cleanup: complete` once the result was confirmed and cleanup completed,
even after an authoritative session failure; otherwise `failed` with
`cleanup_failed`, `cleanup: incomplete` and the result the daemon knew,
confirmed or not (null if it never learned it). The stream then ends. A
later Open or Kill on its connection is `invalid_state`, as are Leave and
Acquire; Input, Resize and Ready are `not_attached` and Focus
`unsupported_capability`. Standalone Kills wait in their own map, never
among the opened connections that receive core metadata.

Every PTY byte goes through one ordered write queue (`PtyWrites`): terminal
replies and the Focus report on newly enabled reporting ahead of queued input, which holds a controller's Input and Focus reports in
request order, and a partly written unit always completes before the next
starts, so sequences never interleave across partial writes. Input is admitted only from the
controller of the current control period after its `Ready`. When a takeover, a
loss or a termination ends its admission, its unwritten input is discarded. A
controller that yields or leaves has its input marked as left instead: it stays
in its place, belongs to no connection any more, and is dropped once a client's
input has waited five seconds behind it on the turn clock (#2251). Either way
the place where the admission ended is marked in the queue, and an application
paste open there while mode 2004 is set is closed. A PTY write
failure is an authoritative session failure.

Control is a pure state machine (`control.rs` and the modules under
`control/`): each attach, Acquire,
hand-back and promotion is granted at once under a new authority, a control
period with its first restoration ID (attaches in one iteration are each
granted and the last wins), the previous controller gets its release then
Control revoked, and a departing controller hands back to the most recently
controlling attachment still present, otherwise promotes the newest passive
registration, which it keeps in acceptance order. A yield is the one
departure that promotes nobody, and a retake the one grant that depends on
the periods issued so far. A host change before readiness replaces the restoration
within its period under a new restoration ID, and Ready needs the complete
current restoration. Only the controller's size drives the
PTY and VT; the session geometry is its host size clamped to 2..=500 columns
and 1..=200 rows, and a host larger than that gets Derived presentation.
Resizes are coalesced to one per iteration.

Early exits and PTY output remain available for the first attachment of an
ordinary session: the exit of a command that ends first is reported once that
attachment's restoration is confirmed, or after the five-second initial attach
window. However the session then ends, a revision-1 connection that
opened after the exit, and so learned the result only from its Initial
metadata, gets that result as Command final as it ends, so each opened
connection gets exactly one (#259). A kept session has no initial attach window, so its exit is reported
at once unless an attachment is restoring. SIGTERM after the command exited ends the
wait for a first client, with no hang-up: nothing is attached and the command is
gone (#1253). It takes nothing from an attached client, which still receives the
last output and may confirm Ready before the session ends. On Windows nothing
asks a session daemon to terminate: it listens for no console control event, so
there only an attachment, a Kill or the window's end ends that wait. Final status comes
exclusively from shared exact `waitpid`, never portable-pty waiting. After
reaping, drain ends at EOF/EIO, 100 ms of actual PTY idle, or one second.
Metadata and the socket are then removed while connections stay open, the
controller gets its release bytes, every attachment's control ends with
Control revoked (`session_ending`), and the final flush
(`src/session/final_flush.rs`) sends what is still queued. A connection is
closed once everything queued for it is written and the close loses nothing of
it (`SocketStream::may_close`): at once on Linux and macOS, and on Windows only
after the client closed its end
([#2224](https://github.com/jackgeek/climon2/issues/2224)). A client that is
far behind holds up only its own close. The flush ends once every connection is
closed, once no client took any of its output for one second, or after 30
seconds, so a client that is far behind but goes on reading still gets the end
of the output and the command's result
([#2136](https://github.com/jackgeek/climon2/issues/2136)). A receiver that
stops reading for that second, or needs longer than the 30, cannot be
guaranteed delivery.

The leave policy applies after succession: while another attachment remains,
or a passive registration is promoted, the session continues; after an
accepted final detach it keeps running with no idle timeout; a final
unexpected departure, `Kill`, daemon TERM, an authoritative failure or no
attachment within five seconds of readiness begins shutdown. The kept
startup policy (`--lifetime kept`) changes only the zero-attachment cases:
the session advertises `detached` whenever it has no attachment, from readiness
on (never `starting`), has no initial attach window, and stays `detached` after
a final unexpected departure. It therefore ends only on command completion,
`Kill`, daemon TERM or an authoritative failure. Daemon TERM begins shutdown only
while the command runs; after its exit it is as described above. Shutdown closes every master
handle without writing to it, then runs a real five-second hang-up grace as a loop
deadline: probes see `terminating`, attaches are refused, repeated kills join
without restarting it, and the grace is not shortened if the command exits
meanwhile. A command already reaped first finishes its PTY drain, so the
hang-up and its grace begin when the drain ends. Pending PTY writes and resizes are dropped after hang-up. When the
grace ends, the daemon SIGKILLs every process still in the command's terminal
session (all job-control process groups, per the #19/#27 owner decision) and
reaps the command. Only after metadata and socket removal does the controlling
attachment get its release then Control revoked (`session_ending`), and each standalone
Kill its `termination` answer; a failed cleanup never confirms a kill. If the loop
itself fails, the same hang-up, grace and kill run without serving connections.

Processes that started their own session are left alone. The PTY slave's device
is captured at spawn; candidates come only from that terminal's and the
session's recorded job groups' kernel process lists (see platform
`TerminalSession`). Because macOS detaches the terminal when the command exits,
the loop records job groups while the command runs: every 100 ms while the
terminal carried input or output within the last second, and every second once
it has been quiet (#1461), each counted from when the last look ended. Hangup
records them once more before closing the master. A job started and orphaned
within that interval before a natural exit can be missed. HUP/INT/PIPE are
ignored by the daemon. Natural exit also removes surviving session members
after drain. Cleanup always attempts metadata before the session socket;
runtime directories and logs remain.

## Behavioral evidence

```sh
cargo test -p climon2-daemon --features test-hooks
cargo clippy -p climon2-daemon --features test-hooks --all-targets -- -D warnings
cargo fmt -p climon2-daemon -- --check
```

`tests/lifecycle.rs` holds the harness and the owned generic terminal
fixtures that every daemon test shares, and its own startup and invocation
tests, which speak no post-hello protocol:

- `malformed_daemon_invocation_is_own_failure_with_no_stdout`,
  `invalid_cwd_missing_command_and_unsafe_sessions_are_startup_failures`:
  safe launch diagnostics and refused permissions.
- `startup_failure_reports_cleans_up_and_exits_with_the_reported_code`,
  `an_existing_session_file_fails_publication_and_is_left_in_place` (a session
  file already present is someone else's: only the daemon's own temporary is
  removed),
  `startup_confirmation_decides_the_reported_launch_failure`,
  `an_unconfirmed_launch_fails_at_the_startup_deadline` (no helper connection,
  or a silent one, ends startup at the four-second deadline; a command already
  started behind the silent one ignores SIGHUP, so only the failed daemon's kill
  ends it),
  `repeated_unknown_zero_pid_and_relative_options_are_invalid_invocations` and
  `unsupervised_controlled_panic_ends_the_daemon_without_readiness` own the
  readiness pipe instead of using `wait_ready` (which kills a failed daemon),
  so they observe the daemon's own exit status and cleanup. The confirmation
  and deadline tests hold the shared PTY allocation lock briefly so their
  connection is the first on the startup socket, or the socket is gone before
  the helper runs. Their wait for the startup socket ends by events alone: the
  socket appears, or the daemon ends without it; no test bound on time.
- `controlled_panic_is_captured_and_never_ready_ends_at_the_readiness_deadline`:
  hook-only startup faults; a never-ready daemon ends when the launcher's
  readiness wait times out (the wait's kind of failure shows it, not a
  stopwatch), a panic before that as a closed pipe. The CLI's
  `never_ready_daemon_is_killed_at_its_real_five_second_deadline` proves the five
  seconds.
- `exec_helper_confirms_launch_failure_codes_and_exits_with_them` drives the
  private `--exec-command` helper directly: 127 for a missing command in a
  usable cwd, otherwise 126.
- `an_unattached_session_ends_after_the_initial_deadline`: a command that
  ends before anything attaches keeps an ordinary session for the five-second
  initial attach window, then it ends.
- `issue133_a_daemon_records_its_origin`: a real daemon's metadata records
  `daemon_origin` as `origin::current()` reads it in the test
  ([#133](https://github.com/jackgeek/climon2/issues/133)). A daemon that
  cannot read its origin warns `session origin unavailable; the metadata
  records none` (`errno=`) and records none.
- `issue133_a_daemon_refuses_a_home_another_host_owns`: before anything
  else, a daemon checks the home owner (ADR 0014). In a home another machine
  or container owns it reports `this climon2 home belongs to another machine
  or container, or cannot be checked` with 125, logs the full refusal, and
  creates no session files. `issue133_a_forced_daemon_uses_a_home_another_host_owns`:
  with `--home-owner forced` (from `exec --force`; `forced` is its only value) it
  starts anyway and leaves the record as it was.

`tests/invocation.rs` holds the invocation test with no platform condition
(#317, #1626): `an_invalid_invocation_is_the_daemons_own_failure_in_its_own_words`
checks that an invalid invocation exits 125 with nothing on stdout and
exactly `climon2: error: invalid daemon invocation` on stderr.

Every other daemon test speaks daemon wire revision 1, in
`tests/revision1/`. The private-protocol tests, and the
`tests/revision1/coexistence.rs` tests of both protocols sharing one session
control, were deleted with that protocol
([#104](https://github.com/jackgeek/climon2/issues/104)); every behaviour
they proved is proven through revision-1 peers, as the next table shows.

### Daemon lifecycle over revision 1

The lifecycle evidence of
[#103](https://github.com/jackgeek/climon2/issues/103): each behaviour the
private-protocol tests proved before #104 deleted them, with the revision-1
tests that prove it in `tests/revision1/` (`startup.rs`, `ending.rs`,
`terminal.rs`, `kept.rs` and the scenario modules below).

| Behaviour | Revision-1 tests |
|---|---|
| Startup readiness: PID, start time and release in private (0600) metadata, then exact final bytes and exit, Command final last, and cleanup | `readiness_publishes_session_metadata_and_command_final_is_last` |
| Long home and executable paths and a 103-byte session socket | `long_paths_and_a_maximum_length_session_socket_serve_a_controller` |
| Exact argv, cwd and environment, absent/empty/non-UTF-8 SHELL, logging filter and log privacy | `runtime_argv_cwd_and_inherited_environment_are_exact_not_display_metadata` (test hooks) |
| Startup failures and invalid invocations | none needed: they speak no post-hello protocol (above) |
| The initial-attachment deadline | `an_unattached_session_ends_after_the_initial_deadline` (no post-hello protocol), `watching_does_not_stop_the_initial_attach_rule`; its test hook: `the_five_seconds_pass_only_when_the_clock_is_moved_past_them` (`../climon2-platform/src/daemon.hook.rs`) |
| HUP, INT and PIPE ignored by the daemon | `the_daemon_ignores_hup_int_and_pipe_and_its_controller_goes_on` |
| A quiet session's daemon sleeps between turns ([#1461](https://github.com/jackgeek/climon2/issues/1461)): watched by a monitor over a minute of 250 ms clock steps, each step costs exactly one turn, which ends in a sleep with nothing under way | `a_quiet_sessions_daemon_takes_one_turn_per_clock_step_and_none_between`; what comes between a turn's look and its wait still ends the wait: `sigterm_…`, `the_commands_end_…`, `a_client_…` and `a_clock_step_just_before_an_idle_wait_…` in `tests/revision1/idle.rs`; the unit tests `the_next_due_work_is_the_next_sample_or_the_user_windows_end` in `src/status.rs` and the job-look pacing tests in `src/pty.rs` |
| A command that closed its terminal and goes on leaves its daemon asleep ([#1909](https://github.com/jackgeek/climon2/issues/1909)): one turn per clock step, its end noticed at once with its status, and its output once it opens the terminal again | `a_command_that_closed_its_terminal_leaves_its_daemon_asleep_until_something_happens`, `a_command_that_opens_its_closed_terminal_again_is_heard` |
| Input that a command does not read keeps no daemon awake ([#2251](https://github.com/jackgeek/climon2/issues/2251)): once the terminal takes no more, each clock step costs one turn, and all of the input arrives once the command reads; with a client's input behind it, the daemon sleeps no longer than until the five seconds are over | `input_that_waits_for_the_command_leaves_the_daemon_asleep_until_it_reads` and `a_daemon_that_waits_for_the_command_sleeps_until_the_five_seconds_are_over` (`tests/revision1/leaving.rs`); `climon2-platform`'s `a_wait_for_room_ends_once_the_command_reads` (`tests/pty_hosted_unix.rs`) and the tests of `src/pty.input.windows.rs` |
| On Windows a quiet session's daemon sleeps between turns ([#1926](https://github.com/jackgeek/climon2/issues/1926)), and so does that of a command that left its console and goes on ([#1921](https://github.com/jackgeek/climon2/issues/1921)): over a minute of 250 ms clock steps each costs one turn, and the command's end is noticed at once | `climon2-cli`'s `tests/idle_windows.rs`; what comes between a look and the wait still ends the wait: `climon2-platform`'s `the_leaders_end_just_before_a_wait_ends_it` (`tests/pty_windows.rs`) and `output_queued_just_before_the_wait_sleeps_ends_it` (`src/pty.output.windows.rs`) |
| Concurrent probes, the absolute two-second hello deadline and a second attach | `probes_and_an_unfinished_hello_never_hold_a_revision1_controller` |
| Exact exit and signal delivery | `command_final_reports_each_exit_and_signal_once` |
| An early exit, delivered after restoration, the held result's Command final as the later attachment's Ready ends the session | `an_early_exit_reaches_a_later_attachment_through_its_restoration` |
| An early exit held until the session ends: the held result's Command final, exactly once, to connections opened before and after the exit, whether the initial-attachment deadline, a Kill or a later attachment's Ready ends it ([#259](https://github.com/jackgeek/climon2/issues/259)) | `the_initial_deadline_publishes_a_held_result_to_every_monitor_once`, `a_kill_during_the_hold_publishes_the_held_result_to_every_monitor_once`, `an_attachment_confirming_ready_publishes_a_held_result_to_every_connection_once` |
| SIGTERM after the command exited ([#1253](https://github.com/jackgeek/climon2/issues/1253)): it ends a session held for its first client at once, with no hang-up, also when the daemon had not yet seen the exit; an attached client still receives the last output and confirms Ready first | `sigterm_ends_at_once_a_session_held_for_its_first_client`, `sigterm_ends_at_once_a_session_whose_exit_the_daemon_had_not_seen`, `sigterm_after_the_exit_leaves_an_attached_client_the_last_output` |
| The session's end waits for the controller's Ready | `the_session_ends_only_after_its_controller_confirms_ready` |
| A client that sent requests nobody will read as the session ended, or sends one after it, still reads the command's result ([#2224](https://github.com/jackgeek/climon2/issues/2224)) | the unit test `a_connection_whose_session_is_over_closes_with_nothing_lost` in `src/connection.rs`; on Windows `climon2-cli`'s `a_client_that_writes_after_the_sessions_end_still_reads_the_commands_result` (`tests/idle_windows.rs`) |
| A client with requests in flight still reads the Fatal error, or the refusal, its connection ended with, and holds that connection for five seconds at most ([#2229](https://github.com/jackgeek/climon2/issues/2229)) | the unit tests `a_failed_connection_closes_with_its_fatal_error_kept`, `a_closing_connection_writes_what_is_queued_before_it_closes` and `a_closing_connection_is_held_for_five_seconds_at_most` in `src/connection.rs`; on Windows `climon2-cli`'s `a_client_with_requests_in_flight_still_reads_why_its_connection_ended` and `a_client_that_keeps_sending_holds_a_failed_connection_for_five_seconds_at_most` (`tests/idle_windows.rs`) |
| A controller that left does not hold the session's end, though its connection is still open ([#2229](https://github.com/jackgeek/climon2/issues/2229)) | `a_controller_that_left_unread_output_does_not_hold_the_sessions_end`; on Windows `climon2-cli`'s `a_controller_that_left_and_stays_connected_does_not_hold_the_sessions_end` (`tests/idle_windows.rs`) |
| The bounded final drain, leaving no descendants | `the_final_drain_is_bounded_and_leaves_no_descendants` |
| The final flush ([#2136](https://github.com/jackgeek/climon2/issues/2136)): a client far behind as the session ends that goes on reading gets the rest and the result, and holds up no other client's close; one that takes nothing holds the daemon up for one second, not a millisecond longer; 30 seconds at most | `a_client_behind_as_the_session_ends_that_goes_on_reading_gets_the_end`, `a_client_behind_as_the_session_ends_that_reads_in_time_gets_the_end`, `a_client_that_reads_nothing_holds_an_ended_session_for_one_second`, `a_client_behind_as_the_session_ends_holds_up_no_other_clients_end`; on Windows `climon2-cli`'s `a_client_far_behind_as_the_session_ends_still_reads_the_commands_result` (`tests/idle_windows.rs`); the unit tests of `src/session/final_flush.rs` |
| The hang-up grace after every unexpected departure (end of stream, connection-fatal error, repeated hello, SIGTERM, unread input), log privacy | `every_unexpected_departure_hangs_up_then_kills_after_the_real_grace` |
| Joined Kills during the grace, probes seeing `terminating`, attaches refused | `a_standalone_kill_is_answered_after_termination_and_cleanup_and_later_kills_join_it`, `committed_termination_rejects_new_interactive_work_and_leave_still_works`, `a_known_result_reaches_later_opens_and_rejected_first_roles` |
| Hanging up types nothing into the command's terminal (Linux GNU, ptrace) | `hanging_up_types_nothing_into_the_command_terminal` |
| Kill with an open application paste | `a_kill_with_an_open_application_paste_still_terminates` |
| Kill after an unreported exit | `a_kill_after_the_command_exited_confirms_its_result` |
| PTY write failure | `a_pty_write_failure_releases_then_ends_control_with_the_session`, `a_kill_succeeds_after_a_session_failure_once_termination_is_confirmed` |
| Job-control cleanup on natural exit and on the controller's loss | `natural_exit_kills_jobs_left_in_the_command_session`, `losing_the_controller_kills_every_job_of_the_command_session_but_not_new_sessions` |
| Malformed, unknown, oversized and out-of-state traffic | `traffic_instead_of_a_hello_closes_only_its_connection`, `revision1_traffic_that_breaks_the_rules_is_connection_fatal`, `a_request_at_the_frame_limit_is_served_and_one_byte_more_is_fatal`, `requests_that_need_an_attachment_are_refused_and_the_stream_goes_on`, `malformed_binary_input_is_connection_fatal` |
| The connection cap | `revision1_connections_share_the_cap_and_a_stalled_monitor_is_lost_after_five_seconds` |
| Real PTY sizes: the zero-size fallback and resize | `interactive_open_is_granted_at_the_requested_geometry_in_the_documented_order`, `a_ready_controllers_resize_reports_the_actual_geometry_after_its_acceptance` (zero dimensions cannot be written in revision 1) |
| Resize before Ready | `a_resize_before_ready_replaces_the_restoration_and_leaves_the_alternate_screen_once` |
| A resize burst is one PTY resize | `a_resize_burst_is_one_pty_resize_to_the_last_size` |
| Byte transparency | `binary_input_and_display_pass_unchanged` |
| An unfinished token still restores | `an_unfinished_token_still_restores_and_a_kill_confirms_the_result` |
| Retention with an unfinished restoration, and eviction | `retention_with_an_unconfirmed_restoration_keeps_only_the_newest_rows`, `identical_rows_evict_and_cleared_history_has_no_stale_notice` |
| Derived presentation of an oversized host | `a_ready_controllers_resize_reports_the_actual_geometry_after_its_acceptance`, `monitor_mode_restorations_are_canonical_at_the_effective_geometry_whatever_the_host` |
| A waiting alternate screen restored before input | `a_waiting_alternate_screen_is_restored_before_input_is_admitted` |
| Output after an attach scrolling only the rows the program chose, the last row kept still (#1892) | `output_after_an_attach_scrolls_the_rows_the_program_chose` |
| Detach (Leave) and reattachment | `leave_releases_then_reports_and_a_reattachment_resumes` |
| Takeover with release, taking control back | `takeover_releases_the_alternate_screen_and_the_exit_leaves_it` |
| Controller-driven size, input outside the control period | `the_controller_drives_the_size_and_a_hand_back_restores_the_remaining_size`, `stale_and_superseded_authority_is_rejected_and_never_re_enables_input` |
| Revoked paste closure across one-byte writes | `a_revoked_paste_is_closed_whole_across_one_byte_writes`, `bracketed_paste_is_exact_and_an_open_paste_is_closed_when_admission_ends` |
| A terminal reply never interleaves with input | `a_terminal_reply_never_interleaves_with_input_being_written` |
| Withheld Ready | `a_revision1_controller_withholding_ready_is_lost_at_the_restoration_deadline` |
| Repeated synchronized-update begins, and an open update's latch | `repeated_sync_begins_do_not_hold_a_grant`, `an_open_synchronized_update_is_not_released_before_its_deadline` |
| Stalled readers | `a_stalled_restoration_holds_command_final_only_until_its_reader_is_lost`, `revision1_connections_share_the_cap_and_a_stalled_monitor_is_lost_after_five_seconds` |
| Saturation | `saturation_backpressures_the_pty_without_blocking_probes_or_losing_bytes` |
| The kept policy of #78 | the HDL-01 rows of [Monitor acceptance scenarios](#monitor-acceptance-scenarios) |

The fixture reports any pixel size with its size, so every size assertion
also checks that none is reported.

A Kill of a fixture that reads its terminal is confirmed without checking
its result: the hang-up may end it by SIGHUP or by its own handling of the
failed read. Tests that check a hung-up command's result use fixtures that
sleep instead.

### Daemon wire revision 1: acceptance scenarios

`tests/revision1/` holds the Contract layer for revision 1 inside the same
test binary, so it shares the harness and fixtures above: raw-socket peers
that encode and decode with core's codec and check hand-written expectations
from the wire reference. The `script` fixture mode sets titles on command
(`title`, `title-empty`, `title-bytes`, `titles`, `reset`), prints `text`,
raw sequences (`print`, with `\e` for ESC) and fully coloured rows
(`colors`), and ends with `exit`, `exit N` or `signal N`;
its `long-titles A B` sets `t-A` through `t-B` each padded with `x` to 4,000
bytes; the `silent` mode runs `sleep 120`, which prints nothing at all (the
libtest fixture prints its harness lines); the `status-query-record` mode
records its input and, after the first read, prints an OSC 7501 capability
query and a device-attributes query; the `focus-record` mode records its input and turns focus reporting on and
off on command; the `close-terminal` mode closes its terminal, so the daemon
reads the end of its output, and runs on until `finish` appears, then exits
3.
Each test's doc comment cites the acceptance-matrix IDs it covers.

| Scenario | Named tests |
|---|---|
| COM-01 (Contract): hello advertises revision 1 beside the frozen tokens and `state`, exactly as the published complete reply does; Open selects only supported families; a peer that does not select an optional family receives nothing for it | `hello_advertises_revision1_beside_the_frozen_tokens_and_state`, `monitor_open_selects_supported_families_then_reports_initial_metadata`, `a_monitor_without_title_v1_receives_nothing_for_titles` |
| CLP-02 (Contract, #476, ADR 0023): each OSC 52 write is announced to every connection that selected `clipboard-v1`, in output order, by copy number and size and never by value, up to the session's limit; a larger one, or one too long to hold, is too large and names that limit; reads, primary-only, empty and invalid writes report nothing; none reaches the controller's host output or a connection without the family | `each_copy_is_announced_to_every_subscribed_connection_in_order`, and the pure `clipboard` tests |
| CLP-02 (Contract, ADR 0023, the pull): any connection that selected the family pulls the held copy, or learns there is none; one without it is `unsupported_capability`; a connection that opens later is told of the held copy after its Initial metadata and pulls it; a pull's bytes are one snapshot, in chunks of at most 65,535 bytes, and a second pull in flight is `invalid_state`; a copy larger than the daemon queues at once arrives whole | `any_subscribed_connection_pulls_the_held_copy`, `a_connection_that_opens_later_learns_of_the_held_copy_and_pulls_it`, `a_pull_carries_one_snapshot_and_a_connection_has_one_pull_in_flight`, `a_copy_larger_than_the_daemon_queues_at_once_is_pulled_whole` |
| Annotations (Contract, #850): the initial value follows Initial metadata, before any grant; each change reaches every subscriber, passive, controlling or revoked, with the whole value and before the sender's Response; partial sets, null and empty clearing, last write wins, no record for no change; none reaches a connection without the family | `annotations_follow_initial_metadata_and_each_change_reaches_every_subscriber` |
| Annotations (Contract, #850): a Set without the family or role is `unsupported_capability`, an empty or invalid one `invalid_argument` with nothing changed, a wrong type `invalid_record`, and one under committed termination `session_terminating` | `a_set_without_the_family_is_unsupported_capability`, `an_invalid_set_is_rejected_atomically`, `a_malformed_set_is_connection_fatal`, `committed_termination_rejects_a_set` |
| ANN-05 (supplement: the daemon's part, #2072): no text is trimmed; a name and note with spaces around them, and a name of spaces alone, are stored, reported and advertised exactly as sent | `ann_05_no_text_is_trimmed` |
| CLP-03 (Contract, #476, pass-through removed 2026-11-30): the daemon has no clipboard mode and refuses a `--clipboard` option; every write is stripped from the controller's output, as CLP-02 shows | `daemon_refuses_a_clipboard_mode`, `each_copy_is_announced_to_every_subscribed_connection_in_order` |
| COM-01 (Contract, interactive case): an interactive Open selects the supported families, `focus-v1` included | `interactive_open_selects_supported_families_and_rejects_without_effects` |
| COM-01 (Contract after retirement): the daemon speaks only the frozen hello and revision 1. Traffic that never completes a valid hello of protocol 1 (a revision-1 or retired private type instead, malformed JSON, another protocol, a zero or oversized length, or the two-second deadline) is closed without a byte, and a hello at the 1,048,576-byte limit is answered; after hello every frame is revision 1, the first one too, so a retired private type or a second hello is `unknown_message_type` and an oversized or zero length is refused from its prefix | `traffic_instead_of_a_hello_closes_only_its_connection`, `probes_and_an_unfinished_hello_never_hold_a_revision1_controller`, `a_hello_at_the_frozen_limit_is_answered`, `revision1_traffic_that_breaks_the_rules_is_connection_fatal` |
| COM-02 (Contract): broken framing, non-strict JSON or UTF-8, malformed binary Input headers, server, retired private and unknown types, non-increasing request IDs and truncation are connection-fatal with their exact codes; a frame at the 1,048,576-byte limit is served and one byte more refused from its prefix; fragmented and coalesced frames are each answered in order; a Fatal error replaces a stalled stream's unstarted backlog without splitting a frame; out-of-state requests are rejected, never fatal | `revision1_traffic_that_breaks_the_rules_is_connection_fatal`, `malformed_binary_input_is_connection_fatal`, `a_request_at_the_frame_limit_is_served_and_one_byte_more_is_fatal`, `coalesced_and_fragmented_revision1_frames_are_each_answered_in_order`, `a_fatal_error_replaces_a_backlog_without_splitting_a_frame`, `requests_that_need_an_attachment_are_refused_and_the_stream_goes_on`, `requests_on_an_interactive_attachment_get_their_documented_results` |
| COM-03 (Contract, passive cases): Open, Leave and the rejections of a first role, a later Open or Kill, an early Leave or Acquire and every request that needs an attachment have their documented outcomes and effects, including during committed termination; a registration's Acquire converts it into an attachment that takes control, and is `session_terminating` during committed termination | `monitor_open_selects_supported_families_then_reports_initial_metadata`, `passive_requests_get_their_documented_outcomes`, `a_monitor_registers_and_leaves_during_committed_termination`, `requests_that_need_an_attachment_are_refused_and_the_stream_goes_on`, `a_registration_takes_control_only_by_its_own_acquire`, `a_committed_kill_overrides_succession` |
| COM-03 (Contract, interactive cases): interactive Open, Input, Resize, Ready, Acquire, Focus and Leave have their documented results and rejections, without effects when rejected; a terminating session rejects new interactive work with `session_terminating` while Leave still works | `interactive_open_is_granted_at_the_requested_geometry_in_the_documented_order`, `interactive_open_selects_supported_families_and_rejects_without_effects`, `requests_on_an_interactive_attachment_get_their_documented_results`, `committed_termination_rejects_new_interactive_work_and_leave_still_works` |
| COM-03 (Contract, Kill cases): a standalone Kill is answered only after the real hang-up grace, with its session metadata and socket removed and the command gone; a standalone Kill sent during the grace joins it without restarting it; a Kill's connection rejects a later Open or Kill, Leave and Acquire (`invalid_state`), Input, Resize and Ready (`not_attached`) and Focus (`unsupported_capability`); a Kill succeeds after a session failure once termination is confirmed, and fails with a partial result, keeping the result it knew, when its termination or cleanup did not complete | `a_standalone_kill_is_answered_after_termination_and_cleanup_and_later_kills_join_it`, `a_session_ending_without_final_evidence_sends_no_command_final`, `a_failed_kill_keeps_the_result_the_daemon_knew`, `a_failed_cleanup_fails_the_kill_but_keeps_the_confirmed_result`, `a_kill_succeeds_after_a_session_failure_once_termination_is_confirmed` |
| COM-03 and STA-06 (Contract, family dependency): `notification-v1` needs `status-v1`: required without it the Open is `unsupported_capability`, optional without it it is not selected; with it, it is; Open with `progress-v1` reports progress none | `notification_v1_is_selected_only_with_status_v1`, `monitor_open_selects_supported_families_then_reports_initial_metadata` |
| COM-04 (Contract): binary Input and Display carry `00 ff 41`, NUL and invalid UTF-8 unchanged, across Input requests and Display chunks | `binary_input_and_display_pass_unchanged` |
| COM-05 (Contract, Initial metadata case): Initial metadata is captured atomically and title changes follow it gap-free, including around a burst; it carries a command result already known, and that connection's one Command final follows only as the session ends (#259) | `title_changes_follow_initial_metadata_by_value_whatever_the_control`, `a_title_burst_is_reported_gap_free_around_an_atomic_initial_metadata`, `a_known_result_reaches_later_opens_and_rejected_first_roles` |
| COM-05 (Contract, interactive order): Response, Initial metadata, grant, Restoration begin, matching Display chunks and Restoration complete arrive in order under fragmented and coalesced I/O; a large restoration is produced as it drains, and completes before Command final when the command's output drained during it, as does the restoration of a monitor promoted after the drain; Geometry follows a Resize's acceptance | `interactive_open_is_granted_at_the_requested_geometry_in_the_documented_order`, `a_restoration_in_progress_when_the_drain_ends_completes_before_command_final`, `a_stalled_restoration_holds_command_final_only_until_its_reader_is_lost`, `ready_needs_the_complete_current_restoration`, `a_ready_controllers_resize_reports_the_actual_geometry_after_its_acceptance` |
| COM-05 (Contract, monitor-mode geometry): once a monitor-mode controller is ready, each applied Resize that changes the effective geometry is followed by Geometry, then a Restoration begin at that geometry before any Display at it, then a canonical restoration needing a new Ready; a host change that keeps the geometry is followed by nothing, before readiness too | `monitor_mode_restorations_are_canonical_at_the_effective_geometry_whatever_the_host` |
| COM-06 (Contract): exit zero, an arbitrary nonzero exit (143) and a signal (15, and 9 after a kill) each reach every opened connection as exactly one Command final, after every Display and Title changed of the command's last output even when the daemon reaps the command before reading it or a Kill arrives before that output drained, after a restoration in progress (its Restoration complete included) and any open synchronized update, which holds a derived controller's update, and still once a stalled restoration's reader is lost, after the restoration of the monitor that loss promotes (`successor`), which then confirms Ready to end the session, exit kept apart from signal; a known result reaches later Opens' Initial metadata, then their one Command final as the session ends, and rejected first roles' `known_final`, and no connection gets it twice | `command_final_reports_each_exit_and_signal_once`, `command_final_follows_the_last_output_of_a_command_that_exits`, `command_final_follows_the_commands_last_output` (Linux), `a_kill_during_the_drain_lets_the_commands_last_output_through` (Linux), `a_restoration_in_progress_when_the_drain_ends_completes_before_command_final`, `a_synchronized_update_open_at_exit_reaches_a_derived_controller_before_command_final`, `a_held_synchronized_update_reaches_a_derived_controller_before_command_final` (Linux), `a_stalled_restoration_holds_command_final_only_until_its_reader_is_lost`, `a_standalone_kill_is_answered_after_termination_and_cleanup_and_later_kills_join_it`, `a_known_result_reaches_later_opens_and_rejected_first_roles` |
| COM-06 (Fault, test hooks and fixture): a session ending without final evidence (`end-hangup`) sends no Command final, its standalone Kill fails with no result; the end of the command's output while it runs publishes nothing; a Kill keeps the result the daemon knew when the final kill (`end-hangup`) or the cleanup (`cleanup`) fails; a session failure (`pty-write`) still lets a Kill succeed | `a_session_ending_without_final_evidence_sends_no_command_final`, `the_end_of_the_commands_output_while_it_runs_is_no_final_result`, `a_failed_kill_keeps_the_result_the_daemon_knew`, `a_failed_cleanup_fails_the_kill_but_keeps_the_confirmed_result`, `a_kill_succeeds_after_a_session_failure_once_termination_is_confirmed` |
| CTL-01 (Contract): a passive registration never acquires control, of a detached session or one controlled elsewhere, and is not an attachment: hello `state` and so `list` are unchanged; core metadata flows before control; only its own Acquire takes control, at the session's geometry, with no input | `a_passive_registration_never_acquires_control_and_is_not_an_attachment`, `a_monitor_registers_and_leaves_during_committed_termination`, `a_registration_takes_control_only_by_its_own_acquire` |
| CTL-01 (Contract, starting sessions): a registration's Acquire of a starting session makes it the first attachment, in control at the session's geometry; watching alone is not attaching, so a session only watched still ends at its five-second initial deadline, and the registration gets the Command final | `a_registration_acquires_a_starting_session`, `watching_does_not_stop_the_initial_attach_rule` |
| COM-06 and CTL-01 (Contract, a held early exit, [#259](https://github.com/jackgeek/climon2/issues/259)): an ordinary session whose command exits 43 while only passive monitor connections watch stays `starting`; the monitor open at the exit gets its Command final at once, one opened later learns the result from its Initial metadata (final `failed` status) and gets its Command final, with that status, when the initial-attachment deadline ends the session; neither gets a second, and both streams end. The same holds when a standalone Kill ends the held session (the Kill confirms exit 43), when an interactive attachment that opened after the exit confirms Ready (it gets its Command final before Control revoked, `session_ending`), and when a Kill ends a session whose controller withholds Ready | `the_initial_deadline_publishes_a_held_result_to_every_monitor_once`, `a_kill_during_the_hold_publishes_the_held_result_to_every_monitor_once`, `an_attachment_confirming_ready_publishes_a_held_result_to_every_connection_once`, `a_known_result_reaches_later_opens_and_rejected_first_roles` |
| CTL-01 and COM-06 (Contract, Acquire after the Command final): until the output drained and the controller confirmed Ready, a registration that received the Command final still acquires; the previous controller gets its Command final, then Control revoked (`takeover`), and nobody gets a second Command final | `a_registration_acquires_after_the_command_final_until_the_session_ends` |
| CTL-03 (Contract, title case): titles reach monitors by value, in order and whatever the control, a promoted monitor's background control included; unset, empty, a value and unavailable stay distinct; an oversized title is ignored, never truncated | `title_changes_follow_initial_metadata_by_value_whatever_the_control`, `a_monitor_without_title_v1_receives_nothing_for_titles`, `a_title_burst_is_reported_gap_free_around_an_atomic_initial_metadata`, `an_oversized_title_is_ignored_never_truncated`, `titles_reach_an_attachment_as_inert_text` |
| CTL-04 (Contract): a departing controller, by Leave or by loss, hands control back to the most recently controlling remaining attachment first, otherwise the newest registration is promoted (`successor`) at the session's geometry, with no resize or input; the leave policy applies only after succession, so a registered monitor keeps the session alive; the promotion's restoration is canonical at the effective geometry, while an ordinary attachment on an oversized host keeps its Derived restoration; a loss after the command exited still promotes, and its restoration precedes Command final | `departures_hand_control_back_first_then_promote_the_newest_registration`, `monitor_mode_restorations_are_canonical_at_the_effective_geometry_whatever_the_host`, `a_stalled_restoration_holds_command_final_only_until_its_reader_is_lost` |
| CTL-04 (Fault, races): a Leave read after a promotion detaches the promoted attachment (`attachment_detached: true`), and one read first removes the registration, which is then never promoted; a committed Kill overrides succession, and a registration promoted before the Kill ends with the session as an attachment | `leave_racing_a_promotion_removes_the_registration_or_the_attachment_atomically`, `a_committed_kill_overrides_succession`, `a_registration_promoted_before_a_kill_ends_as_an_attachment` |
| CTL-04 (Fault, `rejection-overflow` and `CLIMON2_DAEMON_HOLD` hooks): a connection lost to its own output queue's overflow departs at once, before anything the daemon reads later in the same pass. A registration lost in the pass that reads the final attachment's Leave is never promoted, and the session stays detached. A non-controlling attachment lost in the pass that reads the controller's Leave is never handed control: an ordinary session stays detached as if it had left first, and a registration behind it is promoted under the very next control period. A controller lost in the pass that reads a registration's Leave promotes that registration first, so it leaves as an attachment | `a_registration_lost_to_an_overflow_is_never_promoted`, `an_attachment_lost_to_an_overflow_never_inherits_control`, `an_attachment_lost_to_an_overflow_yields_to_the_next_registration`, `a_controller_lost_to_an_overflow_promotes_before_a_later_leave` |
| CTL-06 (Contract, `yield-v1`): a monitor's Yield ends its attachment and keeps its connection, a passive monitor connection again that receives no Display; a yielding controller hands control back to the most recently controlling remaining attachment (`hand_back`) and no registration is promoted; a non-controlling attachment's Yield changes nothing for the controller; with no attachment left an ordinary or kept session runs on detached, with no controller, and outlives the loss of every monitor; a registration's Yield is a no-op; Yield is `session_terminating` during committed termination, and once the counters are exhausted the remaining attachments are failed; input accepted before a Yield or Leave reaches the command ahead of the next controller's, which it holds up for five seconds at most | `a_yield_hands_control_back_and_promotes_nobody`, `a_yield_without_control_ends_only_the_attachment`, `a_yield_with_no_attachment_left_leaves_the_session_running_without_a_controller`, `committed_termination_refuses_a_yield_and_a_retake`, `keys_typed_right_before_a_deliberate_departure_reach_the_command`, `a_command_that_reads_late_gets_all_that_was_accepted_before_a_departure`, `a_command_that_never_reads_holds_the_next_controller_up_for_five_seconds`, `a_takeover_drops_only_the_input_of_the_controller_it_revokes`, and the unit tests in `control::yielding::tests` and `session::writes::tests` |
| CTL-07 (Contract, `yield-v1`): a Retake naming the control period last held is granted at once while the session has no controller and no period has started since: Control granted (`retake`), its restoration, and a success naming the new authority; it is declined with no effect while the session has a controller, once another client has controlled the session since, even after that control ended, and for a period never issued; `session_terminating` during committed termination, and `resource_limit` (LIM-05, `CLIMON2_DAEMON_ISSUED` hook) when it would be granted but the last period is issued | `a_retake_is_granted_only_while_nobody_has_controlled_the_session_since`, `committed_termination_refuses_a_yield_and_a_retake`, `a_retake_is_refused_once_the_last_control_period_is_issued`, and the unit tests in `control::yielding::tests` |
| CTL-09 (Contract, `yield-v1`, #1913): a session that ends while yielded sends its last screen, marked as such and under a new restoration of the period yielded, to the connection that yielded control last, before its Command final; that connection receives no Display while the session runs; a passive monitor connection that never controlled the session, a monitor whose yielded session another client controlled since, and every connection of a session that ends under a client's control receive the Command final alone; a monitor that reads nothing delays neither the Command final of another connection nor the daemon's end; a last screen over its bound, or of a screen not settled, is not sent | `tests/revision1/last_screen.rs`: `a_session_that_ends_while_yielded_sends_its_last_screen_to_who_yielded_it`, `a_monitor_whose_yielded_session_was_controlled_since_receives_no_last_screen`, `a_session_that_ends_under_another_clients_control_sends_no_last_screen`, `a_monitor_that_reads_nothing_delays_neither_the_end_nor_another_connection`, `a_last_screen_over_its_bound_is_not_sent`; the unit tests in `control::yielding::tests`, with `the_last_screen_is_not_sent_while_the_screen_is_not_settled`; `a_last_screen_fits_up_to_half_the_live_queue_limit` (`session/delivery.rs`) |
| COM-01 (Contract, `yield-v1` selection, and the `CLIMON2_DAEMON_WITHHOLD` hook): the hello advertises `yield-v1` and only a monitor-mode Open selects it; an interactive Open drops it when optional and is rejected when it requires it, as is a Kill requiring it; Yield and Retake are `unsupported_capability` without effects on a connection that did not select it or opened nothing. A session daemon that withholds the family does not advertise or select it and behaves as before: a monitor keeps the control it took, its Leave hands control back and the final attachment's Leave promotes the registration | `yield_and_retake_need_the_family_a_monitor_open_selected`, `a_session_daemon_without_the_family_behaves_as_before`, `hello_advertises_revision1_beside_the_frozen_tokens_and_state` |
| STA-01, NOT-01 and STA-07 (Contract, controllable clock): changed output is running at its sample; ten seconds of inactivity report needs_attention with no transient idle and nothing a millisecond earlier; accepted Input clears pending and acknowledged attention before its acceptance; repeated Input re-arms the two-second window, ending idle exactly then; pending requests coalesce with hidden activity and no new time, acknowledgement keeps the episode, a later request starts the next one, and viewing never acknowledges; tied and distinct change times are exact | `inactivity_requests_attention_atomically_and_input_clears_both_attention_paths`, `repeated_input_re_arms_the_two_second_user_window`, `requests_coalesce_while_pending_and_re_arm_after_acknowledgement` |
| STA-01 (Contract, final states): the final status rides Command final, never Status changed, and a later deadline, Set viewing or Acknowledge changes nothing | `a_final_status_rejects_late_deadlines_viewing_and_acknowledgement`, `interactive_open_selects_supported_families_and_rejects_without_effects` |
| STA-02 (Contract, controllable clock): restyled characters, cursor-only moves, identical redraws, an identical screen swap and a resize are no activity; a change at the deadline is checked first; a resize during agent work restarts it; the last sample is clamped to the deadline; uninterrupted silence reports nothing | `only_changed_characters_or_title_are_activity_at_controlled_deadlines` |
| STA-02 (Contract, controllable clock; #1231): characters printed between the same two samples as a resize, before it or after it, are no activity, so the session stays idle; at a steady size they are, and the attention then requested outlasts a resize | `characters_printed_between_the_same_two_samples_as_a_resize_are_not_activity` |
| STA-07, DSC-01 and CTL-03 (Contract, status case): Initial metadata reports the stored status and time, idle since initialization, not the connection's time; status reaches monitors without control, the controller and a revoked attachment, and nothing reaches a connection without `status-v1` | `monitor_open_selects_supported_families_then_reports_initial_metadata`, `status_reaches_every_status_v1_connection_whatever_the_control`, `requests_coalesce_while_pending_and_re_arm_after_acknowledgement` |
| STA-08 (Contract and Fault, raw peer): Set viewing and Acknowledge need `status-v1` first, then a role, attachment, no committed termination (`session_terminating`), control, the current period and restoration; viewing true and Acknowledge need readiness, viewing false does not; Acknowledge needs the latest viewing true, which revocation clears; nothing pending is `changed:false`; viewing, Focus and terminal-query replies never clear attention | `set_viewing_and_acknowledge_check_authority_readiness_and_viewing`, `requests_that_need_an_attachment_are_refused_and_the_stream_goes_on`, `requests_on_an_interactive_attachment_get_their_documented_results`, `committed_termination_rejects_new_interactive_work_and_leave_still_works` |
| LIM-05 (Contract and Fault, episode case, `CLIMON2_DAEMON_FIRST_EPISODE`): the last episode identifier is issued and acknowledged; a later request starts no episode rather than wrap, and Acknowledge is then `resource_limit` | `exhausted_attention_episodes_are_reported_and_never_wrap` |
| STA-01 and STA-02 (Contract, initial silence): a command silent from startup (`silent`, `sleep 120`) reports nothing at any sample through 15,000 ms and stays idle and cleared | `a_session_silent_from_startup_stays_idle_and_cleared` |
| STA-01 (Contract, same-turn dispatch, turn barrier): an Input received while the daemon is held and served in the turn whose clock ends the user window re-arms it first: no idle, then idle two seconds later | `input_comes_before_a_timer_due_in_the_same_turn` |
| STA-08 (Contract and Fault, revision-1 controller): Input holding only focus reports leaves pending attention while reaching the application; the application's queries never reach the controller's Display, so no reply can; typed bytes clear it | `focus_reports_and_terminal_queries_never_clear_attention` |
| STA-01, STA-02, STA-07 and LIM-05 (pure, injected clock and random source): every transition and dispatch rule of both machines, initial silence, the sampling delay range and focus-report input | the 14 heuristic `status::tests` unit tests in `src/status.rs` |
| STA-03 (Contract, controllable clock): a capability query and child reports neither activate explicit detection nor aggregate; root `working` stays running silently past 40 s; root `done`/`error`/`idle` request attention, repeats coalesce, acknowledgement re-arms, and `done` is no completion; observed sequences never reach host output | `root_reports_drive_explicit_detection_while_children_and_queries_do_not` |
| STA-03 and STA-05 (Contract, controllable clock): the user window's end restores remembered root `working` only in the current explicit scope; `D` retires it | `user_window_expiry_restores_explicit_working_only_in_its_scope` |
| STA-03 (Contract, `status-query-record`): the daemon answers an OSC 7501 capability query itself, with every state and kind, before the engine's device-attributes reply | `program_status_queries_are_answered_locally_in_order` |
| STA-04 (Contract, controllable clock): root `clear` and `error` start the 10,000 ms fallback quiet deadline; characters, title and resize each restart it a millisecond before it, never as agent work; it ends at exactly ten seconds of quiet without attention and heuristics resume; the user window stays independent | `error_and_clear_start_the_fallback_quiet_deadline` |
| STA-04 (Contract, controllable clock): a full reset rebases heuristics, keeping an agent deadline, and acts as `clear` in explicit detection; a soft reset changes nothing; a shell boundary and a fresh root report end the grace; the command's exit during it is completed | `resets_reports_markers_and_the_final_exit_end_or_keep_detection_as_specified` |
| STA-05 (Contract, controllable clock): `A`, `C` and `D` (with an exit status) retire the scope with no attention, final status or deadline left; prompt rendering after `A` is no activity while input and root reports still apply; `C` and `B` end the exclusion, `B` with a fresh baseline; observed sequences never reach host output | `shell_markers_retire_scopes_and_exclude_prompt_rendering` |
| STA-06 (Contract) and CTL-03 (Contract, notifications and progress): OSC 9 text, completed OSC 99 and OSC 777 `notify` request attention and arrive in order with the episode; OSC 9;4 progress, incomplete OSC 99, auxiliary data alone, queries and other commands do not; every record reaches a passive registration, an attachment revoked by takeover and a background controller; a later Open's Initial metadata reports the retained progress | `notifications_and_progress_reach_every_subscribed_role_in_order` |
| LIM-01 (Contract, exec-provided assembly limits, controllable clock): records, bytes (identifiers included) and lifetime limits from the daemon's arguments apply at the limit and one past | `exec_provided_assembly_limits_apply_at_the_limit_and_one_past` |
| LIM-01 (Contract, release-constant bounds) and STA-06 (Contract, inert text): a 4,096-byte title and an 8,192-byte body of multi-byte characters split across OSC 99 chunks arrive whole, one byte more is ignored; base64 split inside a four-character group decodes once joined, and base64 that does not decode reports nothing; invalid UTF-8 is replaced; observed sequences never reach host output | `notification_titles_and_bodies_are_bounded_and_inert` |
| STA-06 and LIM-01 (pure): OSC 9, OSC 777 and OSC 99 parsing; progress syntax and normalization against the cached number; assembly by identifier, auxiliary data, records, bytes (identifiers and base64 as received) and lifetime at the limit and one past; base64 joined and decoded once at completion; text and record bounds, in one OSC 99 chunk and after base64 decoding too; a notification requests attention and carries the pending episode | the `status::signals::tests` OSC 9, 777 and 99 tests, the 3 `status::progress::tests`, the 11 `status::assembly::tests` and the notification test of `status::tests` |
| LIM-01 (pure, exec-provided assembly limits): the three assembly arguments are required and range-checked | the assembly test of `args::tests` in `src/args.rs` |
| LIM-01 (pure, exec-provided clipboard limit, ADR 0023): `--clipboard-kib` is required and within 1 through 65,536 | `daemon_requires_a_valid_clipboard_limit` in `src/args.rs` |
| STA-03, STA-04 and STA-05 (pure, injected clock and random source): root-only report effects, coalescing and remembered working; the fallback grace's restarts, exact expiry, independence from input and its ends; full resets; shell boundaries, prompt exclusion and what they keep; no signal after the final status | 9 further `status::tests` unit tests and `a_final_result_stops_observation_and_rejects_late_events` in `src/status.rs` |
| STA-03 and STA-05 (pure, upstream validation): root reports of each state, queries, child reports, malformed pairs, unknown states, every limit at the bound and one past, base64 text values, and OSC 133 markers | the first 6 `status::signals::tests` unit tests in `src/status/signals.rs` |
| CTL-05 (Contract and Fault, stale authority from a raw peer): Input, Resize and Ready under an earlier period or a superseded restoration are `stale_period` or `stale_restoration`; Ready needs the complete current restoration; late authority never re-enables input | `stale_and_superseded_authority_is_rejected_and_never_re_enables_input`, `ready_needs_the_complete_current_restoration` |
| INP-03 (Contract): bracketed-paste bytes reach the application exactly; an open application paste is closed when admission ends; a focus report never lands inside a paste that earlier Input requests carry | `bracketed_paste_is_exact_and_an_open_paste_is_closed_when_admission_ends`, `focus_reports_follow_the_input_accepted_before_them` |
| TRM-02 (Contract): the daemon alone answers session queries; titles stay inert text and title-looking output stays text | `session_queries_are_answered_by_the_daemon_alone`, `titles_reach_an_attachment_as_inert_text` |
| LIM-01 (Contract, live output bound; #2114, ADR 0027): a controller more than 16 MiB behind keeps its connection, its session and its control period, and every key it sends arrives once; it gets the output queued before, then a new restoration, then the output after it; one within the bound is not restored; under a flood without end each restoration begins only after the last was confirmed; every other record arrives in order; Command final follows the restoration, and a Kill does not wait for it; one that reads nothing is lost after five seconds | `tests/revision1/behind.rs`; `session::delivery::tests`, `control::attachments::tests`, `connection::tests::output_queued_leaves_the_records_their_own_bound` (unit) |
| LIM-01 (Contract, queue bound): a monitor reading far slower than about 20 MB of titles arrive, though it makes progress throughout, is failed at its 16 MiB queue bound: its stream ends after a gap-free prefix, while another monitor receives every title, the fixture's output is read and a probe is answered; one behind by about 12 MB, within the bound, receives every title; unit cases: the queue holds exactly 16 MiB of frames and their per-frame overhead (524,288 empty frames) and refuses one byte more, and written or replaced frames release their charge | `a_monitor_falling_behind_beyond_its_queue_bound_is_failed_alone`, `a_monitor_behind_within_its_queue_bound_receives_every_title`, `connection::tests::the_output_queue_holds_sixteen_mebibytes_of_frames_and_their_overhead`, `connection::tests::written_and_replaced_frames_release_their_charge` (unit) |
| LIM-01 (Contract, existing bounds on revision 1): 64 revision-1 connections are served and a 65th is closed unanswered; a stalled monitor frees its slot only once the controllable clock is five seconds past its last progress, not a millisecond sooner; a revision-1 controller withholding Ready is still the controller a millisecond before the controllable clock reaches the 30 s restoration deadline, and is lost at it and promotes the registered monitor (the size-scaled part is the unit test `session::delivery::tests::the_deadline_allows_a_second_per_four_mebibytes_of_prefix`); a stalled restoration reader is lost after five seconds | `revision1_connections_share_the_cap_and_a_stalled_monitor_is_lost_after_five_seconds`, `a_revision1_controller_withholding_ready_is_lost_at_the_restoration_deadline`, `a_stalled_restoration_holds_command_final_only_until_its_reader_is_lost` |
| LIM-01 (Contract and Fault, frame and text bounds): a request at 1,048,576 bytes is served and one byte more refused; a 1,048,576-byte server frame is queued and one byte more never sent; a title of 4,096 bytes arrives whole and one past it is ignored, never truncated; the most escaped title fits a 16,384-byte metadata record as Title changed and Initial metadata | `a_request_at_the_frame_limit_is_served_and_one_byte_more_is_fatal`, `connection::tests::a_server_frame_over_the_limit_is_never_queued` (unit), `an_oversized_title_is_ignored_never_truncated`, `the_most_escaped_title_fits_a_metadata_record` |
| LIM-05 (Contract and Fault, `CLIMON2_DAEMON_ISSUED` hook): the last control period and restoration ID are issued, then an interactive Open (its stream ends) and an Acquire by a non-controlling attachment or a registration are refused with `resource_limit` without effects, while the controller's own Acquire is a no-op; its Leave hands back to nobody, so the other attachment's stream ends and the registration is not promoted; a monitor-mode Resize takes the last restoration ID and the next one needing a new ID is `resource_limit`, as is an interactive Open with periods left; the last request ID is served and nothing follows it, one past it is `invalid_request_id`; pure decisions for each refusal, hand-back and promotion | `the_last_control_period_is_issued_then_new_control_is_refused_without_effects`, `the_last_restoration_id_is_issued_then_a_resize_needing_another_is_refused`, `the_last_request_id_is_served_and_no_request_follows_it`, `control::authority::tests::the_last_counters_are_issued_then_an_attach_is_refused_without_effects` and the other exhaustion cases of `control::authority::tests` and `control::succession::tests` (unit) |
| FOC-01 (Contract): Focus emits no duplicates, newly enabled reporting receives the current state, and new readiness synchronizes the latest intent without replay; a focus report follows the Input accepted before it, however the requests were read | `focus_reaches_the_application_once_per_change_and_resynchronizes_on_new_readiness`, `focus_reports_follow_the_input_accepted_before_them` |

Every wait for a daemon is bounded: `Session::finish`, its drop and
`run_unsupervised` kill and reap a daemon still running 20 seconds after it
should have ended, so a wedged daemon fails its test instead of hanging it (and
with it a whole mutation run).

On macOS, session-leader exit may revoke the PTY immediately, so the final
drain fixture permits EOF/EIO before the idle/cap clocks expire; it does not
claim those clocks necessarily expire in that OS scenario. The command's last
close of its terminal waits for the daemon to read the queued output, but the
macOS kernel discards that output when no reader takes it within its close
timeout (0.6 s), and the session leader's exit then revokes the terminal. So
on macOS the daemon reads the command's output before it can reap the
command, and the tests that stop the daemon across the exit to reap first
(`command_final_follows_the_commands_last_output`,
`a_kill_during_the_drain_lets_the_commands_last_output_through`,
`a_held_synchronized_update_reaches_a_derived_controller_before_command_final`)
run on Linux only, where a closed terminal's unread output stays readable;
`command_final_follows_the_last_output_of_a_command_that_exits` and
`a_synchronized_update_open_at_exit_reaches_a_derived_controller_before_command_final`
cover the same orders on both. The restoration tests that stop the daemon
across the exit
(`a_restoration_in_progress_when_the_drain_ends_completes_before_command_final`,
`a_stalled_restoration_holds_command_final_only_until_its_reader_is_lost`)
run on both: the daemon has read all of the command's output before they
stop it, so nothing is left to discard.

On Unix `climon2-test-term` enables `test-hooks`; on Windows this package's
dev-dependency on itself does, so `cargo test -p climon2-daemon --test windows`
builds a hooked `climon2-daemon.exe` (#1827).
With `test-hooks` only, `CLIMON2_DAEMON_FAULT=panic|never-ready` injects named
pre-command startup faults. Their test checks capped panic capture, real
five-second startup timeout and absence of spawned command/files.
`CLIMON2_DAEMON_STARTUP_CLOCK=<file>` in the daemon's environment names the
hook clock (`climon2_platform::hook_clock`) that its launcher's five seconds
for it to become ready and its command's four to start run on (#1226).
`CLIMON2_DAEMON_ATTACH_CLOCK=<file>` there names the one an ordinary session's
five-second wait for its first client runs on (#1247); without it that wait
runs on the session's own clock (`CLIMON2_DAEMON_CLOCK`). It is a variable of
its own, so a test of one limit keeps the other standing still
(`src/limits.rs`). While one stands still, the log says at each reading that
its limit was checked and kept: "test hook: command start-up kept at 3999 ms
on a clock standing still", or "first attach". The harness's
`give_up::session_limits` names a clock standing still for both, for every
session the tests start but those that test the limits, so a slow start
fails no test of something else.
`CLIMON2_DAEMON_FAULT=pty-write` makes every PTY write fail, an authoritative
session failure: the controller receives the hung-up command's Command
final, its release bytes, then Control revoked (`session_ending`).
`CLIMON2_DAEMON_FAULT=pty-write-partial` makes every PTY write take at most one
byte after a 5 ms pause, forcing the partial writes the ordering tests need.
`CLIMON2_DAEMON_CLOCK=PATH` replaces the turn clock that the status detector,
the initial attach window, the five-second no-progress loss and the
restoration deadline read (every other daemon deadline stays real):
PATH holds
milliseconds, read as both the monotonic reading and the UTC time since the
Unix epoch, at the start of every turn, and once a turn that read a new
value ends, the daemon writes the value to `PATH.ack`, so a test knows that
turn's records are queued. While `PATH.hold` exists the daemon does not
start its next turn and writes `PATH.held`; whatever it receives meanwhile is
served in the turn that follows, at the clock set before `PATH.hold` is
removed. Just before `PATH.ack` the daemon writes `PATH.turns`: the turns
it has started and the sleeps it took with nothing under way, separated by a
space, and `PATH.rest`: how many milliseconds away the next deadline on this
clock was at the last of those sleeps. The daemon listens at `PATH.wake`; a test that connects to it whenever
it changes PATH or creates `PATH.hold` makes the daemon sleep, once idle, until
the next connection, as time moves only when the test sets it. Until its first
connection, or when it cannot listen there, the daemon reads PATH every 2 ms,
for tests that set the clock without waking it. The job looks run on the
timers clock (`CLIMON2_DAEMON_TIMERS_CLOCK`): one standing still gives an idle
daemon no deadline, so a test that moves it to a job look wakes the daemon too.
A failure to write these files is a session I/O failure.
`CLIMON2_DAEMON_FIRST_EPISODE=N` starts attention
episodes at counter N, to reach exhaustion.
`CLIMON2_DAEMON_FAULT=end-hangup` makes the end of every hang-up fail, as one
the daemon cannot confirm: no Command final unless the command was reaped
before, and a failed standalone Kill. `CLIMON2_DAEMON_FAULT=cleanup` makes the
in-loop removal of the session metadata and socket fail (the daemon's final
cleanup still removes them): a failed standalone Kill that keeps its
confirmed result.
`CLIMON2_DAEMON_FAULT=rejection-overflow` makes every rejection Response
overflow its connection's output queue, so the connection is lost inside the
pass that read its request. `CLIMON2_DAEMON_HOLD=<path>` makes
the session loop read no incoming frame while `<path>` exists, announcing each
held pass by creating `<path>` with its extension replaced by `.held`; a test
releases frames it wrote on several connections into one pass
(`a_held_session_loop_reads_no_frame_until_released` shows a held loop reads
nothing: a request stays unanswered through two held passes, then is answered
once the hold is removed). `CLIMON2_DAEMON_TICK_HOLD=<path>` makes every tick
of the session loop last an hour while `<path>` exists, so only output from the
command, its end or a termination signal starts the next turn, even one that
comes just before the wait; a client, or room in its connection, does not. The
saturation test's 8 MiB then arrive only if the loop reads again as soon as
output is waiting. With either hold hook set the loop waits only on the
command's output and the daemon's signals, up to 2 ms a time (or the hour), so
it sees the hook's file change, and it is not the wait a shipped daemon takes.
Once SIGTERM has closed the terminal, ticks are no longer held. On a timers
clock standing still any wait is cut to 20 ms, so the log
names the length the loop asked for, whenever it changes (`looks again after 2
ms`): the SIGTERM tests read it to see that the hold has ended.
`CLIMON2_DAEMON_ISSUED=<period>,<restoration>` starts the session as if
these were the control period and restoration ID issued last, so a test
reaches their exhaustion.
`CLIMON2_DAEMON_WITHHOLD=<family token>` makes the daemon withhold that
capability family, neither advertising nor selecting it, so a test meets a
session daemon without `yield-v1`.
These fault
branches and the extra generic fixture binary are absent from ordinary release
builds. The ignored libtest function is a subprocess fixture, not a skipped
requirement. Every controlled final path checks owned process/socket/metadata
cleanup; logs intentionally survive.

### Monitor acceptance scenarios

Contract-layer cases of the [acceptance matrix](../../docs/for-humans/behaviour/monitor/acceptance.md),
through the real daemon binary and raw-socket revision-1 peers in `tests/revision1/`,
supplemented by pure decisions in the control state machine and the session
loop. The [`climon2-e2e` README](../climon2-e2e/README.md#kept-sessions-spec-73-acceptance-matrix-hdl-01)
maps the rest of HDL-01's Contract layer: creation, `c2 kill` and another
monitor's row. Each test's doc comment cites its ID and case. A kept session's
fixture, like every fixture, ends itself once give-up code gives up, five
minutes after it started, so a test killed before it ends its session cannot
leave that session running forever.

| Scenario | Named test |
|---|---|
| HDL-01 (Contract), zero clients from startup: `detached` from readiness, outlives the initial attach window that ends an ordinary session started after it, exit reported to a later attachment | `a_kept_session_advertises_detached_and_outlives_the_initial_attach_window` |
| HDL-01 (Contract), command completion with zero clients and no initial attach hold: the kept session is gone while an ordinary reference session started before it still advertises `starting`, with the tests' five-minute window for both | `a_kept_session_ends_with_its_command_without_the_initial_attach_hold` |
| HDL-01 no initial attach hold, pure decision: only an unattached ordinary session keeps an early exit until its initial deadline | `session::tests::only_an_unattached_ordinary_session_holds_an_early_exit_until_its_initial_deadline` (unit) |
| HDL-01 (Contract), survives the deliberate Leave and the unexpected loss of its last attachment, then accepts another | `a_kept_session_survives_the_leave_and_the_loss_of_its_last_attachment` |
| HDL-01 and CTL-04 kept-session succession over revision-1 attachments: the last attachment's loss promotes a registered monitor (`successor`), and the promoted monitor's own loss leaves the session detached; its command still reaches a later attachment | `a_kept_session_promotes_a_monitor_and_outlives_its_loss` |
| HDL-01 pure decisions: `detached` from startup, the initial deadline ends nothing, the last attachment's detach or loss keeps it `detached`, Kill ends it | `control::succession::tests::a_new_kept_session_is_detached_and_outlives_its_initial_deadline`, `control::succession::tests::a_kept_session_survives_the_departure_of_its_last_attachment` (unit) |
| HDL-01 (Contract), Kill with zero clients, confirmed after cleanup | `kill_ends_a_kept_session_with_zero_clients` |
| HDL-01 (Contract), ordinary leave policy unchanged | `every_unexpected_departure_hangs_up_then_kills_after_the_real_grace`, `an_unattached_session_ends_after_the_initial_deadline` |
| Startup policy: a missing or unknown `--lifetime` is an invalid invocation | `repeated_unknown_zero_pid_and_relative_options_are_invalid_invocations`; `args::tests::daemon_requires_a_known_lifetime` (unit) |
| #600: a session starts with the annotations it is handed, in hello and after Initial metadata, and one that cannot use them fails its startup and leaves no file | `a_session_starts_with_the_annotations_it_is_handed_and_hello_reports_them`, `a_daemon_that_cannot_use_its_starting_annotations_fails_its_startup` |
