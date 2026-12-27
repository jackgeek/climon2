# Windows platform and lifecycle contract

This document says how climon2's processes start, run and end on Windows: the
daemon, the session's command, the hand-offs between climon2's own programs,
the client's console, and how a session is identified and cleaned up. It is
for contributors. All of it is built. It was built in these slices: the
launcher's hand-off ([#315](https://github.com/jackgeek/climon2/issues/315));
[identity and liveness](#identity-and-liveness)
([#316](https://github.com/jackgeek/climon2/issues/316));
[starting the daemon](#starting-the-daemon), its session job and
[the command](#starting-the-command) for `exec --detached`
([#317](https://github.com/jackgeek/climon2/issues/317)); `c2 kill`, which
hangs the session up through the client and its library
([#318](https://github.com/jackgeek/climon2/issues/318)); the CLI's
[hand-offs](#hand-offs) to the client for `exec`, `attach` and `kill`, and the
[client console](#client-console)
([#321](https://github.com/jackgeek/climon2/issues/321));
[command resolution, quoting](#command-resolution-and-arguments) and the
launch failure statuses ([#322](https://github.com/jackgeek/climon2/issues/322));
closing the host, the leave policy and the statuses clients exit with after a
[hang-up](#session-job-and-hang-up)
([#323](https://github.com/jackgeek/climon2/issues/323)); focus reports and the
dropped start-up sequences ([#325](https://github.com/jackgeek/climon2/issues/325));
the hand-off to the monitor
([#327](https://github.com/jackgeek/climon2/issues/327));
[Ctrl+C and Ctrl+Break](#ctrlc-and-ctrlbreak)
([#326](https://github.com/jackgeek/climon2/issues/326)); and the
[web monitor's console](#web-monitor-console), its statuses and its restart
([#1433](https://github.com/jackgeek/climon2/issues/1433),
[#1436](https://github.com/jackgeek/climon2/issues/1436),
[#1438](https://github.com/jackgeek/climon2/issues/1438)). It was
agreed in
[Define Windows platform support and lifecycle contract](https://github.com/jackgeek/climon2/issues/212),
using the VM measurements from
[Probe Windows lifecycle facts on a Windows 11 VM](https://github.com/jackgeek/climon2/issues/300),
and is the specification the Windows port implements.

Neighbouring decisions live elsewhere:

- I/O, transport, the runtime directory and the bundled ConPTY:
  [ADR 0003](../../adr/0003-platform-and-shell-seams.md#windows-io-and-transport).
- Which hosts, shells and scenarios qualify a release:
  [Windows host and shell qualification](qualification.md).
- The monitor and the client library:
  [Define Windows monitor library and specification integration](https://github.com/jackgeek/climon2/issues/216).
- Packaging, the installer and the launcher's `current` retry:
  [Define Windows packaging and upgrade contract](https://github.com/jackgeek/climon2/issues/215).

Linux and macOS behaviour does not change.

## Terms

- A **console** is the Windows object a command-line program reads keys from
  and writes text to. Processes that share one console all receive its
  **console control events**: `CTRL_C_EVENT`, `CTRL_BREAK_EVENT`, and
  `CTRL_CLOSE_EVENT` when the console goes away (logoff and shutdown have
  their own events). A process reacts to them through a **handler routine**
  registered with `SetConsoleCtrlHandler`; one that returns TRUE has handled
  the event, and the default handler ends the process.
- A **pseudoconsole** (ConPTY) is a console whose screen and keyboard are
  pipes, which is how the daemon hosts a session. It is Windows' counterpart
  of a [pseudo-terminal](../protocol/TERMS.md#pseudo-terminal-pty).
- A **job object** groups processes. A process started by a member joins the
  same job automatically, and `TerminateJobObject` ends every member at once.
  **Breakaway** is starting a child outside its parent's job, which the job
  must allow (`BREAKAWAY_OK`).

## Platform

x86_64 Windows 11, build 26100 or newer. The minimum is documented, not
checked at run time. CI qualifies on `windows-2025`, which shares build
26100's kernel and console stack. Windows 10 is not supported.

## Starting the daemon

`exec` starts the daemon with one raw `CreateProcessW`:

- `DETACHED_PROCESS`, plus `CREATE_BREAKAWAY_FROM_JOB` when the CLI is itself
  in a job. Never `CREATE_NEW_PROCESS_GROUP`, which would make the command
  ignore Ctrl+C, and never `CREATE_NEW_CONSOLE`, which Windows 11 can hand to
  Windows Terminal as a new window.
- Standard handles are null, which Rust treats as `NUL`: only the readiness
  pipe may be inherited, so there is no `NUL` handle to pass. The working
  directory is the daemon's own version folder. The environment is the
  session environment `exec` builds, as on Unix: the CLI's own, with the
  session's variables set and the client startup envelope dropped.
- Readiness comes back on an inheritable pipe, limited to the child by a
  one-entry `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, whose value is passed as an
  argument.
- The daemon starts suspended (`CREATE_SUSPENDED`) and runs only after the
  job check below, so a refused daemon never does anything.

A detached session must survive its host terminal closing. Breakaway only
leaves the innermost job, and an outer job can still hold the daemon, so the
CLI checks afterwards. If the spawn fails while the CLI is in a job, or
`IsProcessInJob(daemon, NULL)` is true after it, the CLI ends the daemon and
`exec` exits 125. There is no fallback route. This happens in a job that
refuses breakaway and under PowerShell's `Start-Process -Wait`. Windows
PowerShell 5.1 puts `c2` in that job only after `c2` starts, so a daemon `c2`
starts before then is in no job and its session starts. The probes
found no job around shells in Windows Terminal, VS Code terminals or VS Code
tasks.

## Starting the command

The daemon starts the command with one `CreateProcessW`, with no helper
process:

- Its attribute list holds `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`.
- The command starts suspended (`CREATE_SUSPENDED`). The daemon puts it in
  the session job with `AssignProcessToJobObject`, and only then lets it run
  with `ResumeThread`, so the command is in the job before its first
  instruction. If either call fails, the daemon ends the command before it
  runs and reports a command that cannot start.
- Handle inheritance is off and there is no handle list. Windows rejects an
  empty list (error 24), and with inheritance off nothing leaks.
- `STARTF_USESTDHANDLES` with null standard handles, so the command uses the
  pseudoconsole. Without it, the command takes the daemon's `NUL` handles,
  reads end-of-file and exits at once.
- Before the call, the daemon sets `CLIMON2_SESSION_TERMINAL` in its own
  environment, which already holds the session's variables (`TERM`,
  `COLORTERM`, `CLIMON2_SESSION_ID`) from `exec`, as on Unix, and
  calls `SetConsoleCtrlHandler(NULL, FALSE)`, so an inherited "ignore Ctrl+C"
  cannot reach the command. The command inherits that environment and gets
  the session's working directory.
- The first command-line token is the command as typed; the application name
  is the resolved absolute path (see
  [Command resolution and arguments](#command-resolution-and-arguments)). The
  program sees `argv[0]` as typed, as on Unix. A batch file's program is
  `cmd.exe`, which is given the script's resolved path.

The job is not given in the attribute list (`PROC_THREAD_ATTRIBUTE_JOB_LIST`),
because Windows refuses that for a Microsoft Store app, such as the Store
build of `pwsh` ([#393](https://github.com/jackgeek/climon2/issues/393)). A
Store app is started through its **app execution alias**, a file in
`%LOCALAPPDATA%\Microsoft\WindowsApps` that stands for the program inside the
app's package; `pwsh` on `PATH` resolves to it. The probes, on Windows 11
build 26200 with Store `pwsh` 7.7.0, started from a process that is not a
Store app itself:

| How the job is given | Through the alias | Through the package's own `pwsh.exe` |
| --- | --- | --- |
| In the attribute list | Refused: error 5, access denied | Refused: `0xC0070005` |
| Suspended start, then `AssignProcessToJobObject` | Starts in the job | Starts in the job |
| Not given | Starts in no job | Starts in no job |

The results were the same with the bundled pseudoconsole, Windows' own, or
none, and whether the starting process had a console or was detached as the
daemon is. A Store `pwsh` started suspended did not run until it was resumed.
A shell starts the alias with no job in its attribute list, and its child
inherits the shell's job, so `pwsh` typed at a session's shell always ran.

A working directory over 260 characters cannot be used: `CreateProcessW` fails
with error 267 under every long-path setting, as for a missing directory. The
daemon reports it as Unix reports an unusable working directory, and `exec`
exits 126 with "command cannot be executed". There is no separate pre-check.
Windows cannot start `c2` itself in such a directory either, so the scenario
gives the CLI that working directory through its `CLIMON2_CLI_CWD` test hook,
which only test builds contain.

## Session job and hang-up

Each session has one job object with `JOB_OBJECT_LIMIT_BREAKAWAY_OK` and
`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, never `SILENT_BREAKAWAY_OK`. Breakaway is
allowed so a nested `c2 exec` can start its own daemon outside the session.

The daemon learns that the command ended by waiting on the leader's process
handle, on a thread of its own that wakes the daemon's loop. It never polls the
job for emptiness. The end of the console's output is not the command's end: a
command may leave its console and go on, and the session goes on with it.

Hang-up, whether from the [leave policy](../../../GLOSSARY.md) or `c2 kill`:

1. `ConptyClosePseudoConsole`. Every process on the session's console gets
   `CTRL_CLOSE_EVENT`. In the probes every shell and app exited 5–30 ms later.
2. A full five-second grace, never shortened.
3. `TerminateJobObject(job, 0xC000013A)` for anything left in the job.
4. The leader's status, as it stands, is the session's status.

From the close on, the daemon reads no more of the session's output, and its
output thread drops what the pseudoconsole still writes. Otherwise a program
that writes as it ends on the close, as vim does, blocks on the full output
pipe until the job ends it
([#328](https://github.com/jackgeek/climon2/issues/328)).

The probes recorded the leader's status after a close as `0xC000013A` for
`pwsh`, `powershell` and `cmd.exe`, and `0x1` for vim. Edit ends in one of two
ways, whichever comes first: on its own with `0`, or ended by Windows with
`0xC000013A` ([#2179](https://github.com/jackgeek/climon2/issues/2179)). The
session reports the status the program ended with. Windows' own five-second
kill of console processes after `CTRL_CLOSE_EVENT` races the grace; either way
the processes are gone after about five seconds, and scenarios assert
outcomes, never which mechanism won.

When the host closes while a client is attached, the client, the CLI and the
launcher end with 129 (see [Hand-offs](#hand-offs)). The daemon is not on the
host's console, so it only loses the client, and the
[leave policy](../../../GLOSSARY.md) applies as on Unix: an ordinary session
whose last client is lost hangs up and ends, a kept one keeps running, and
a session already detached is untouched. An ordinary session that nobody
attaches to within five seconds of its start ends the same way. After
`c2 kill`, every attached client exits with the leader's status at its full
32 bits, which the CLI and the launcher pass on unchanged.

The Store build of `pwsh` is in the session job, whether it is the session's
command or started from the session's shell, but the processes it starts are
in no job. That holds even for a job that refuses breakaway, and for a
program it starts on the session's console. Those on the console still end at
step 1. A program it starts detached from the console (hidden, in its own
window, or a GUI app) can outlive the session. This is accepted rather than
hunting descendants by parent PID, which Windows reuses. Unix has a similar
gap for programs that detach with `setsid`. Running the Store build as the
session's command
([#393](https://github.com/jackgeek/climon2/issues/393)) does not widen the
gap: the same Store `pwsh`, started from a session's shell, already had it.

## Hand-offs

Windows cannot replace a running process, so each Unix `exec` hand-off becomes
spawn and wait:

| Parent | Child |
| --- | --- |
| `c2.exe` (the launcher) | `climon2-cli.exe` |
| `climon2-cli.exe` for `exec` and `attach` | `climon2-client.exe` |
| `climon2-cli.exe` for `monitor` | `climon2-monitor.exe` |
| `climon2-cli.exe` for `relay` | `climon2-relay.exe` |
| `climon2-cli.exe` for `web` | `climon2-web.exe` |
| `climon2-relay.exe` restarting for an upgrade | `c2.exe relay` with its original arguments, which runs the new version's relay |
| `climon2-web.exe` restarting for an upgrade | `c2.exe web` with its original arguments, which runs the new version's web monitor |

The daemon start above is one more, and its parent does not wait.

The relay's upgrade restart ([#551](https://github.com/jackgeek/climon2/issues/551);
[ADR 0013](../../adr/0013-windows-link-security.md), decision 5) hands the new
relay its open listening sockets and its home's lock, so the port never closes
and no second `c2 relay` can start in the home. Only the new relay gets them
([#1763](https://github.com/jackgeek/climon2/issues/1763)). On every platform
the promise is the same: no other program the old relay starts holds the lock
or a listener. On Windows no process inherits them at all:

- The old relay names itself (its process ID and start time) and its handles
  in `CLIMON2_RELAY_HANDOVER`. It starts the launcher through a handle list
  that names only the console's standard handles. Its handles to the sockets
  and the lock can never be inherited, so neither the launcher, the CLI, nor
  any other program it starts gets one.
- The new relay opens the process the variable names and checks that it
  started when the variable says. It copies each handle from it, and its
  copies cannot be inherited either. It checks that each copy is a listening
  TCP socket, or is open on its home's lock file while the lock is held, and
  then closes the old relay's handles.

The old relay then holds nothing. It waits as every parent below does, reading
no input and drawing nothing. The limits:

- The old relay must still be running when the new one takes over. If it has
  ended, the new relay refuses the hand-over and does not start; nothing falls
  back.
- A program running as the same user can open the old relay as the new relay
  does. Such a program is outside what
  [ADR 0013](../../adr/0013-windows-link-security.md) protects against.

Each upgrade
adds one more waiting relay; the owner accepted that chain on 2026-11-28.
A relay that gave up on a library load or a client before it restarted
([operational limits](../behaviour/monitor/operational-limits.md#the-relays-limits),
"Stopping") still holds it while it waits, until it is done or the relay ends.
A relay that gave up ends itself with `TerminateProcess`, so that it never
waits for the loader lock, which a load under way holds
([#1275](https://github.com/jackgeek/climon2/issues/1275)).

The web monitor's upgrade restart
([#1438](https://github.com/jackgeek/climon2/issues/1438);
[ADR 0025](../../adr/0025-web-monitor-windows-security.md), decision 6) goes
the same way, through the same code and with the same limits. It hands over
its two listening sockets and the web monitor's lock of its home. What it
remembers of control goes too, in a pipe that `CLIMON2_WEB_MEMO` names as
`CLIMON2_RELAY_HANDOVER` names the sockets. No program can inherit that pipe
either. Before it waits, the old web monitor ends the thread that sends
notifications.

Each waiting parent:

- exits with the child's raw `u32` status, so full-width codes such as
  `0xC000013A` pass through unchanged. The launcher ends itself with
  `TerminateProcess`, not `std::process::exit`: `exit` sets the status only
  after unloading the process's libraries, and a close event arriving
  meanwhile replaced it with `0xC000013A` in about one run in sixteen;
- registers a handler routine that returns TRUE for `CTRL_C_EVENT` and
  `CTRL_BREAK_EVENT`, never `SetConsoleCtrlHandler(NULL, TRUE)`, which children
  would inherit;
- on close, logoff or shutdown, waits up to three seconds for its child, then
  exits with the child's status, or 129 if the wait ran out.

Hosts deliver close events in different orders. Bundled ConPTY tells the
newest process first; a Windows Terminal tab tells the oldest first, so the
launcher's wait can run out before its child is told. Both end with 129.

The launcher contract must be right in the first Windows release, because an
old launcher can stay installed indefinitely
([#215](https://github.com/jackgeek/climon2/issues/215)).

## Client console

Raw mode clears `ENABLE_PROCESSED_INPUT`, `ENABLE_LINE_INPUT` and
`ENABLE_ECHO_INPUT`, and sets `ENABLE_VIRTUAL_TERMINAL_INPUT`,
`ENABLE_WINDOW_INPUT` and `ENABLE_EXTENDED_FLAGS` without quick edit. The
client reads key-down records only: key-up records are ignored. Resize
arrives as `WINDOW_BUFFER_SIZE_EVENT`. One read takes at most 128 records; one
that ends with an Escape goes on while the console holds more, so the Escape
of a key or a mouse report is not taken for a pressed one. Close, logoff and shutdown end the
client with 129. The monitor uses the same console rules.

The client holds an Escape, and the bytes after it while they could still
begin a paste marker (`ESC [ 2 0 0 ~`), until it knows which they are. On
Unix it holds them until the next byte. The session's pseudoconsole reads
an Escape and the byte after it, written together, as Alt with that byte, so
on Windows the client passes held bytes on by themselves once 50 ms pass
with no byte after them: a lone Escape, such as the one that leaves vim's
insert mode, reaches the session alone. 50 ms is longer than the gap
between the bytes of one sequence and shorter than the gap before a typed
next key ([#328](https://github.com/jackgeek/climon2/issues/328)).

With VT input on, the console turns the host's focus reports into the
typed bytes `CSI I` and `CSI O` once the program reading it turns focus
reporting on (`CSI ? 1004 h`), and drops them until then. It makes no focus
records in this mode; they come only with VT input off. So a session that
turns focus reporting on, and the monitor, which always does, read the
host's focus reports as on Unix, under both host models
([#325](https://github.com/jackgeek/climon2/issues/325)).

The session's pseudoconsole starts its output with its own negotiation with
a host: `ESC [ 1 t`, `ESC [ c`, `CSI ? 1004 h` and `CSI ? 9001 h`. The daemon
is no host, so it drops these from the start of the output, and neither its
clients nor the screen it restores for them ever see them. From the
command's first output on, everything passes unchanged. The pseudoconsole
takes the first device attributes answer it reads as its host's, so the
daemon writes one (`ESC [ ? 6 c`, the answer it gives commands) before any
input. Otherwise the pseudoconsole would take the answer to the command's
own first request, and a program that waits for it, such as Microsoft Edit,
would wait forever ([#328](https://github.com/jackgeek/climon2/issues/328)).

Output adds `ENABLE_VIRTUAL_TERMINAL_PROCESSING` and
`DISABLE_NEWLINE_AUTO_RETURN`, and both code pages are UTF-8 while the client
runs. Every exit path, a panic included, restores both modes and both code
pages. A Ctrl+C that reaches the client as `CTRL_C_EVENT`, as it does in kill
mode, where the console is not raw, ends the client with 130, as SIGINT does
on Unix; the CLI waiting for it then exits 130 too.

The client ends itself with `TerminateProcess` and its full 32-bit status,
for the reason the launcher does (see [Hand-offs](#hand-offs)).

## Relay console

The relay (#548) owns its console by the client's console rules above,
through the platform's bridged console, as the monitor does. Its console
events are its stops:

- closing its console, signing out and shutting down end it with 129;
- a Ctrl+C or Ctrl+Break console event ends it with 130. In raw mode a typed
  Ctrl+C is the byte `0x03`, which the relay ignores. The event comes from a
  host's Ctrl+Break key, or from a program on the console calling
  `GenerateConsoleCtrlEvent`.

There is no 143. After a close, sign-out or shutdown, Windows gives each
process on the console 5 seconds, then ends it (#545's close budget). The
relay's handler routine never returns, so the relay itself closes every
link with its reason, leaves every session and exits within that time; a
linked hub monitor hears the Close first. After an
[upgrade restart](#hand-offs) (#551) the relays that wait end with the one
that runs.

## Web monitor console

The [web monitor](../../../GLOSSARY.md#web-monitor), the program that `c2 web`
runs to show the user's sessions in their browsers, reads no keys. Its
console's events stop it, as they do the relay, and it needs no console to
print to: its output may go to a file or a pipe. A console takes no output
while its user selects text in it. The web monitor goes on serving meanwhile,
and does not wait for that console when it stops.

It ends with these statuses, which the CLI and the launcher pass on:

| Status | What ended it |
| --- | --- |
| 130 | A Ctrl+C or Ctrl+Break event |
| 129 | Its console closed, or the user signed out or shut Windows down |
| 125 | It could not start, or could not restart into a new version. Or a session did not answer as it stopped, which it names |
| 2 | Wrong arguments |
| 1 | `c2 web revoke --all` ended it, because it did not answer |

There is no 143, because Windows has no termination signal
([ADR 0025](../../adr/0025-web-monitor-windows-security.md), decision 7).

**Stopping.** On each of these events it closes every **web view**, a page
that shows its sessions, with the code that says it stopped (4002). It leaves
every session as the monitor does when it exits: ordinary and kept sessions
run on. It waits at most 2 seconds for web views that do not answer. After a
close, a sign-out or a shutdown, Windows ends each process 5 seconds after
telling it, so the web monitor does all this within that time and then ends
itself with 129. When a session's daemon does not answer, those 5 seconds can
run out first. Windows then ends the web monitor, whose status is
`0xC000013A`.

**After an [upgrade restart](#hand-offs)** the old web monitor waits, and so
do the launcher and the CLI that started it. Each upgrade adds one more
version's processes to those that wait. The new web monitor is the one that
serves:

- `c2 web status` and `c2 web revoke --all` act on it alone.
- A console event stops it, and every process that waits ends with its status:
  130 or 129. If another program ends it, they end with it too, and with its
  status.
- If the new version cannot start, nothing falls back: the web monitor has
  stopped, and the user starts it again.

The scenarios WLIFE-02-W and WLIFE-03-W of the
[web monitor's acceptance documents](../behaviour/web-monitor/acceptance.md#windows)
show this. No test signs out or shuts Windows down.

## Ctrl+C and Ctrl+Break

Ctrl+C arrives in the client as byte `0x03` and is forwarded as input, as on
Unix; the pseudoconsole turns it into `CTRL_C_EVENT` for the session.

Ctrl+Break has no VT byte. The client's handler routine receives
`CTRL_BREAK_EVENT` and asks the daemon to break: while it is the ready
controller and is not detaching, the client sends a Break request, which
needs the `break-v1` capability that only a Windows daemon advertises (see the
[Break request](../protocol/daemon-client/request-break.md)). A break the
client cannot send then is dropped, not kept for later. The daemon runs a
short-lived detached helper, its own executable with the private
`--break-console` argument and the leader's PID, that calls
`AttachConsole(leader PID)`, registers a TRUE-returning handler, calls
`GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0)` and exits. The helper starts
outside the session job, and the daemon does not wait for it. In the probes a
default-handler program ended with `0xC000013A` and the shell survived, with
the helper inside or outside the session job.

The leader joins its console only as it starts up, so a break can come before
it is there. `AttachConsole` then fails with `ERROR_GEN_FAILURE`, and the
helper looks again every 10 ms until the leader has joined
([#1788](https://github.com/jackgeek/climon2/issues/1788)). It gives up, with
exit status 125, when the leader ends first or has no console, as a program
with only windows of its own has none.

The [monitor](../behaviour/monitor/README.md) passes Ctrl+Break on to the
session taking input in the same way
([#2295](https://github.com/jackgeek/climon2/issues/2295)). It turns on the
kitty keyboard protocol, and Windows Terminal 1.25 then sends the key as
`CSI 3 ; 5 u` with no console event, so it reads both forms. Where the key is
a console event, Windows empties the console's unread input as it is pressed,
so a key typed in the same instant can be lost, as in any console program. The
event also reaches every other process on that console: a PowerShell that
started climon2 enters its own debugger once climon2 exits, and `c` there goes
on.

Windows Terminal also sends a key-up record carrying `0x03` with Ctrl+Break;
ignoring key-up records keeps it from arriving as Ctrl+C.

Injecting a win32-input-mode Ctrl+Break record into ConPTY input was set
aside, because it may hold back a later lone Esc.

The [web monitor](../behaviour/web-monitor/README.md) passes Ctrl+Break on to
the session that has the keyboard in its page
([#2373](https://github.com/jackgeek/climon2/issues/2373)). The browser tells
the page of the key, so it works from a browser on another system too, on a
keyboard that has the key.

The VS Code terminal delivers nothing for Ctrl+Break, neither an event nor a
record, so Ctrl+Break does not work there.

## Identity and liveness

A daemon is identified by its PID plus its creation time from
`GetProcessTimes`, as epoch microseconds in the frozen `daemon_start_time`
([ADR 0005](../../adr/0005-frozen-session-metadata-core.md)). The probes showed
creation time unchanged across clock steps.

Liveness opens the process with
`PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE` and waits on it with a zero
timeout. Only "no such process" (`ERROR_INVALID_PARAMETER`) means the daemon
is gone; any other error keeps the session. A wait that succeeds at once
means the process has exited while something still holds a handle to it, as
a Unix zombie awaits its parent, so that daemon is gone too.

A climon2 home belongs to one machine, which its `owner` file names by the
`MachineGuid` value under `HKLM\SOFTWARE\Microsoft\Cryptography`, which
survives reboots ([#133](https://github.com/jackgeek/climon2/issues/133)).
A home on a network share used from another machine is refused there before
any session is checked, because the PID means nothing on that machine. A
daemon also records the `MachineGuid` in its metadata, for diagnostics.

## Command resolution and arguments

climon2 resolves the command itself: each `PATH` directory in order, and in
each the extensions of `PATHEXT` in order. The current directory is not
searched, and neither is a relative `PATH` entry, such as `.` or an empty one,
which would name it. Rust std is not used for this: it ignores `PATHEXT` and
searches its own folder and the system folders first. The daemon resolves
with the session's `PATH` and `PATHEXT`, which it inherits from `exec`.

- A name that has an extension, such as `node.exe`, is tried as typed before
  the `PATHEXT` extensions are added. A name without one is never tried bare,
  so `npm` finds `npm.cmd`, not the extensionless shell script beside it.
- Quotes around a `PATH` entry are removed, as `cmd.exe` removes them.
- Without `PATHEXT`, or with an empty one, the extensions are `cmd.exe`'s
  own: `.COM;.EXE;.BAT;.CMD`.
- A command naming a folder or drive (holding `\`, `/` or `:`) is not looked
  up on `PATH`; it is found from the session's working directory, with the
  same extensions.
- Only a file counts; a folder with a matching name is passed over.

A command not found exits 127, as on Unix. A file that is found but cannot be
started, such as one that is not a program, exits 126 with "command cannot be
executed".

Arguments are quoted by the MSVC C runtime rules. `.bat` and `.cmd` commands
run through `cmd.exe /e:ON /v:OFF /d /c "…"`, with `cmd.exe` taken from the
system folder and the resolved script path in quotes, using Rust std 1.96.0's
batch escaping: an argument holding anything but letters, digits and
``#$*+-./:?@\_``, or ending in `\`, or empty, is quoted; inside it a quote
doubles, and `%` becomes `%%cd:~,%`, which `cmd.exe` expands back to `%`, so
no variable is expanded. std also refuses a script path containing `"` or
ending in `\`; a resolved file's path can do neither. An argument that
`cmd.exe` cannot pass unchanged (one holding CR, LF or NUL) is a usage error:
`exec` resolves the command as the daemon will and exits 2, without touching
the climon2 home or starting the daemon. Should the daemon still meet one, it
reports the command as one that cannot be executed (126), because the
readiness report carries only 125, 126 and 127.

## Self-attach and nested sessions

The daemon sets `CLIMON2_SESSION_ID` for the command, as on Unix. Every
program started from the session inherits it, so it proves nothing alone: an
editor started there passes it to every terminal it opens
([#681](https://github.com/jackgeek/climon2/issues/681)). A process is inside
the session only when it is attached to the session's own pseudoconsole.

A pseudoconsole has no name that a process on it can read. Instead the daemon
sets `CLIMON2_SESSION_TERMINAL` to its own PID and creation time, and the
process checks two things:

- the process with that PID and creation time still runs;
- a process that the daemon started is attached to this process's console:
  `GetConsoleProcessList` gives the attached processes, and a Toolhelp
  snapshot gives each one's parent.

The session's command is such a process, and it stays attached until the
session ends. Its limit: if the command itself leaves the console with
`FreeConsole` and runs on, whatever it left there counts as outside the
session.

Nested sessions work through breakaway from the session job.

## Sign-out and shutdown

Both end every process the user owns, so sessions end with them. No exit
status is promised. Stale metadata is cleaned up by the next `list` through
the identity check.

## Exceptions to the Unix contract

| # | Exception | Evidence |
| --- | --- | --- |
| 1 | Exit statuses are full-width `u32`, passed through every hand-off unchanged. climon2's own 2, 125, 126, 127 and 129 are unchanged. | Automated: `0xC000013A`, `259` and `0xFFFFFFFF` round-trip through every hand-off |
| 2 | There are no signal-derived statuses. Hang-up and kill report the command's close status (`0xC000013A`, or the program's own, such as vim's `0x1`); a process the session job ends reports `0xC000013A`. | Automated: the close-status scenarios in [Windows host and shell qualification](qualification.md#windows-only-scenarios) |
| 3 | `exec` exits 125 when the daemon cannot leave the caller's job: a job that refuses breakaway, or `Start-Process -Wait` (Windows PowerShell 5.1: unless the daemon started before `c2` joined the job). | Automated: the job-shape scenarios |
| 4 | Programs that Store `pwsh` starts are in no job, so those detached from the session's console can outlive the session. | Store `pwsh` itself in the session job: automated where it is installed, not on CI. Its programs: manual, an observation recorded with the checklist |
| 5 | A working directory over 260 characters makes `exec` exit 126. | Automated scenario |
| 6 | Ctrl+Break reaches the session in Windows Terminal through the attach helper; in VS Code it does nothing. | Automated: the Windows Terminal model scenario. The VS Code gap is documented only |
| 7 | Sessions end at sign-out and shutdown, with no status promised. | Documented only; it cannot be tested without ending the run |
| 8 | Windows 11 build 26100 or newer, documented and not checked at run time. | CI runs `windows-2025` |
| 9 | The relay has no 143: its console events stop it with 129 (close, sign-out, shutdown) or 130 (Ctrl+C, Ctrl+Break), and a closing console gives it 5 seconds to send each link's Close. | Automated: `relay_windows`, both host models |
| 10 | The relay's upgrade restart starts the new version's relay and waits for it, so each upgrade leaves one more waiting relay in the console, with no limit (owner, 2026-11-28); a console event or a close after the restart is the new relay's, and both end. | Automated: `upgrade_windows` (REV-08-W) and `handover_windows` |
| 11 | The web monitor has no 143: its console events stop it with 129 (close, sign-out, shutdown) or 130 (Ctrl+C, Ctrl+Break), and a closing console gives it 5 seconds to close its web views and leave its sessions. | Automated: `web_windows` and `web_stop` (WLIFE-02-W), but for a sign-out and a shutdown |
| 12 | The web monitor's upgrade restart starts the new version's web monitor and waits for it, so each upgrade leaves one more version's processes waiting in the console, with no limit. | Automated: `web_restart` (WLIFE-03-W) and `handover_windows` |

Self-attach refusal, nested sessions, 127 for a missing command, the
five-second grace and the leave policy keep their Unix behaviour.

## Limitations the user guide publishes

The user guide's [Windows limitations](../guide/terminals.md#windows-limitations)
publish:

- exceptions 4 to 7 above;
- that Windows Defender SmartScreen or Smart App Control may block the
  unsigned binaries, and that a browser-downloaded zip needs `Unblock-File`
  ([#215](https://github.com/jackgeek/climon2/issues/215));
- what the bundled ConPTY is observed to rewrite or drop: its start-up
  negotiation, which the daemon drops (see [Client console](#client-console)),
  and keys plain VT input cannot express, such as Shift+Enter, which arrives
  as Enter. The guide also notes the focus-reporting pair that the host's
  own pseudoconsole, not the bundled one, sends.

For the web monitor, the guide's
[command page](../guide/commands.md#the-web-monitor) says what stops it on Windows.
Exception 12, the processes that wait after each upgrade, is not in the guide
yet. It comes with the web monitor's own guide
([#1443](https://github.com/jackgeek/climon2/issues/1443)).
