# Windows host and shell qualification

This document says what must be shown before a Windows release of climon2 can
be published: which terminals and shells are tested, which scenarios run, and
what a person checks by hand. It is for contributors. Built: both
[host models](#host-models) and the job shapes, the
[shell profiles](#shell-profiles) of `pwsh`, `powershell` and `cmd.exe`, the
smoke test, nested sessions and self-attach, the
[full-screen apps](#full-screen-apps), the Windows forms of the
[session suites](#existing-scenarios)
([#328](https://github.com/jackgeek/climon2/issues/328)), the Windows-only
scenarios, the monitor's Windows scenarios, recording these scenarios and
the [manual checklist](#manual-checklist) in release qualification
([#330](https://github.com/jackgeek/climon2/issues/330)), and the
[web monitor's scenarios](#web-monitor-scenarios). Not built yet:
the monitor acceptance matrix's own suites on Windows. The sections below
say which parts are built. It was agreed in
[Define Windows host and shell qualification](https://github.com/jackgeek/climon2/issues/213)
and is the specification the Windows port implements.

The monitor and client-library scenarios, and checklist items 13 to 16, were
added by
[Define Windows monitor library and specification integration](https://github.com/jackgeek/climon2/issues/216).
Items 21 and 22 were added for the web monitor
([#1431](https://github.com/jackgeek/climon2/issues/1431)).
[Windows quality and CI qualification](quality.md) says which CI jobs
run these scenarios and how their results are stored.

## Terms

The [glossary](../../../GLOSSARY.md) defines the words used here. The ones that
matter most:

- A **host** is the terminal a user runs climon2 in. A **client** is the
  climon2 process in that terminal; it attaches to a **session daemon**, which
  runs the user's command and outlives the host.
- A **pseudoconsole** is the Windows object that lets one program act as the
  terminal of another. **ConPTY** is the Windows component that provides it. A
  host creates a pseudoconsole for the shell it shows, so the client always
  runs inside the host's pseudoconsole. Separately, the session daemon creates
  its own for the command, using the ConPTY files that ship with climon2
  ([ADR 0003](../../adr/0003-platform-and-shell-seams.md)).
- A **job object** is a Windows group of processes that can be ended together.
  A process **breaks away** when it is started outside the job its parent is
  in. The session daemon must break away from any job the host placed the
  shell in, or it would die with the host.
- The **terminal oracle** is the test harness's emulated host: what it shows
  stands for what a user would see.
- A **shell profile** is the harness's description of how to start one shell
  in a controlled way.
- A **host model** is the harness's description of how one qualified host
  creates, feeds and closes the pseudoconsole it gives a client.

## What is qualified

| Kind | Qualified | Unqualified, not blocked |
| --- | --- | --- |
| Host | Windows Terminal; the VS Code integrated terminal, default settings | Classic conhost; VS Code with `terminal.integrated.windowsUseConptyDll` off; SSH sessions |
| Shell | PowerShell 7 (`pwsh`), Windows PowerShell 5.1 (`powershell`), `cmd.exe` | Any other shell |
| Full-screen app | vim for Windows, Microsoft Edit | |

A qualified host has two kinds of evidence: automated scenarios run under its
host model, and a [manual checklist](#manual-checklist) run in the real
application before each release.

## Host models

The harness creates the pseudoconsole itself, by calling ConPTY directly, and
configures it as the real host does. It cannot use the `portable-pty` crate
for this, because that crate fixes the creation flags and can only end a
process abruptly.

| | Windows Terminal model | VS Code model |
| --- | --- | --- |
| Creation flags | `0x08` | `0` |
| Key input | win32-input-mode: the model honours ConPTY's `CSI ? 9001 h` and sends keys in that encoding, until a program turns the kitty keyboard protocol on | plain VT sequences, or the [kitty keyboard protocol](../protocol/TERMS.md#kitty-keyboard-protocol)'s once a program turns that on |
| Close | closes the pseudoconsole | waits 250 ms, closes the pseudoconsole, then ends the shell with `TerminateProcess(shell, 1)` |
| Job around the shell | none | none |
| What the shell's environment says of colour | `WT_SESSION` set, `COLORTERM` unset | `COLORTERM=truecolor`, `WT_SESSION` unset |

The VS Code model follows VS Code's default settings, which answer the kitty
keyboard protocol and leave win32-input-mode off
(`terminal.integrated.enableKittyKeyboardProtocol` and
`terminal.integrated.enableWin32InputMode`). The monitor turns the protocol on,
so VS Code sends it Escape as `CSI 27 u`. That matters because ConPTY drops a
plain Escape byte when a focus report is right behind it in one read
([#1853](https://github.com/jackgeek/climon2/issues/1853)).

Windows Terminal answers that protocol from version 1.25, released in 2026,
and so does its model. Until a program turns the protocol on, both send
win32-input-mode key records. From then on they send none: every key is a VT
sequence, those the protocol covers in its form, as
[measured in version 1.25.3551.0](../../research/windows-terminal-keys.md). So
one Escape closes the sessions list at once. A unit test holds the model to
every key recorded there.

A third model, the **older Windows Terminal model**, stands for versions before
1.25. It is the Windows Terminal model without the protocol, so an Escape in
the monitor takes effect after 20 ms. Three scenarios run under it as well: the
key table of an attached session, switching and typing in the monitor, and
every key of the sessions drawer.

All the models load the same pinned ConPTY package that climon2 ships: one
version and one hash for the product and the harness. The real hosts ship
their own ConPTY versions, which deliver close events in different orders, so
scenarios about closing assert outcomes only (exit status, the session
surviving, nothing left behind) and never the order of events. Differences
between real ConPTY versions are the manual checklist's job.

The pin is `pins/conpty.txt`: the version of Microsoft's
`Microsoft.Windows.Console.ConPTY` package, a stable release, and the SHA-256
of the package and of its x64 `conpty.dll` and `OpenConsole.exe`. The harness
downloads that version from the NuGet feed of Microsoft's package feed proxy,
`https://packagefeedproxy.microsoft.io/nuget/v3/index.json`, checks all three
hashes, and fails if any differs. It keeps the two files in
`target/conpty/<version>` and checks them again before each use.

Job shape is a separate harness setting, not part of a host model. Four
scenarios use it:

| Shape | Required result |
| --- | --- |
| The shell is in a job that allows breakaway | `exec` succeeds and the session survives the host |
| The shell is in a job that refuses breakaway | `exec` exits 125 |
| `c2` is run through `Start-Process -Wait` from `pwsh` | `exec` exits 125 |
| `c2` is run through `Start-Process -Wait` from Windows PowerShell 5.1 | `exec` exits 125, or exits 0 with the daemon in no job |

Built so far ([#320](https://github.com/jackgeek/climon2/issues/320)): the
Windows Terminal model and the job-shape setting, in `climon2-test-term`'s
Windows host. The VS Code model's creation flags, plain VT keys and close
were added for the monitor's scenarios
([#327](https://github.com/jackgeek/climon2/issues/327)), and its key table
and its scenarios with
[#325](https://github.com/jackgeek/climon2/issues/325) (see
[Windows-only scenarios](#windows-only-scenarios)). A real host's shell answers Ctrl+C, so
the harness clears any instruction to ignore Ctrl+C that the test process
inherited before it starts the shell; otherwise the shell would inherit it
too.

cargo runs every test inside a job of its own that refuses breakaway, so a
`c2 exec` started from a test would always exit 125. On the `windows-2025`
runner every process from `Runner.Listener` down, the step's shell included,
is also in a job of the runner's that refuses breakaway, so no process a test
can reach is outside every job. The harness therefore runs a program through
WMI's `Win32_Process.Create`, the one documented way out of the caller's job,
with `CREATE_BREAKAWAY_FROM_JOB` to leave WMI's own: it starts the test
executable again as a relay, which starts the program with captured output,
optionally inside jobs of the shapes above, outer job first
([#317](https://github.com/jackgeek/climon2/issues/317)). Detached `exec`'s
tests use it for every job shape.

Built so far ([#324](https://github.com/jackgeek/climon2/issues/324)): the
four job-shape scenarios, `WIN-03`, in
`crates/climon2-cli/tests/packaged_windows.rs`. Each runs again outside every
job through the relay, then hosts a shell under the Windows Terminal model and
types `c2 exec --detached` into it:

- In a job that allows breakaway, `exec` exits 0. The scenario then drops the
  host, which ends every process in its job, and checks that the session's
  daemon still runs and is in no job.
- In a job that refuses breakaway, `exec` exits 125, says the daemon cannot
  leave the job, and leaves no session.
- `Start-Process -Wait -NoNewWindow` from `pwsh` gives the same 125.
  `Start-Process` without `-Wait` starts the session, so the job comes from
  `-Wait`.
- Windows PowerShell 5.1's `Start-Process -Wait` lets `c2` run first and puts
  it in the job afterwards, where `pwsh` puts it in the job before it runs
  ([#1711](https://github.com/jackgeek/climon2/issues/1711)). So `exec` exits
  125 only when the job comes before `c2` starts the daemon. When it comes
  later, the daemon starts outside every job and `exec` exits 0. The scenario
  accepts either result and checks that no daemon is left in the job.

## Shell profiles

| Shell | Start-up | Prompt |
| --- | --- | --- |
| `pwsh` 7.x, the runner's MSI build | `-NoLogo -NoProfile` | a fixed `prompt` function |
| `powershell` 5.1 | `-NoLogo -NoProfile` | a fixed `prompt` function |
| `cmd.exe` | `/D` | the `PROMPT` variable |

PSReadLine, PowerShell's line editor, stays on, because users run with it.
Each shell is started by absolute path. A missing shell or a wrong major
version fails CI, and the exact version is recorded with the results.

The Store build of `pwsh` behaves differently around job objects and is not on
the CI runner. Where it is installed, `exec_windows.rs` starts it as a
session's command and checks that it runs in a job and that `c2 kill` ends it;
elsewhere that scenario prints `SKIP` and passes. Otherwise only the manual
checklist covers it.

Built so far ([#320](https://github.com/jackgeek/climon2/issues/320)): the
`pwsh` profile. `CLIMON2_TEST_PWSH` may name another absolute path for local
runs. The `powershell` and `cmd.exe` profiles are in the shell subset's test
([#328](https://github.com/jackgeek/climon2/issues/328); see
[Coverage](#coverage)).

## Full-screen apps

Neither app is on the CI runner, and Windows 11 25H2 ships an older `edit.exe`
that takes precedence on `PATH`. Both are therefore pinned downloads, verified
against a SHA-256 kept in the repository, and run by absolute path:

| App | Source | Controlled start-up |
| --- | --- | --- |
| vim for Windows | the `vim-win32-installer` release zip | `--clean` |
| Microsoft Edit | the Microsoft Edit 2.0.0 release zip | `APPDATA` set to an empty directory |

Each app's scenarios: enter it, edit, detach, reattach and see the screen
restored, resize, quit and see the main screen restored. Edit takes the place
`less` has on Unix.

Built so far ([#328](https://github.com/jackgeek/climon2/issues/328)): the
pins are `pins/vim.txt` (vim 9.2.1259) and `pins/edit.txt` (Edit 2.0.0). Each
names the zip's URL, the zip's SHA-256, the program in it and the SHA-256 of
each file the harness relies on: `vim.exe` and the `vim64.dll` it loads, or
`edit.exe`. `climon2-test-term`'s `App` downloads the zip, checks its hash,
unpacks it and checks each pinned file, and keeps it in `target/apps/<the
zip's hash>`, or under `CLIMON2_TEST_APP_CACHE`. It checks the pinned files
again before each use. A hash that differs fails.

The scenarios are in `crates/climon2-cli/tests/fullscreen_windows.rs`, under
both host models. From a session's `pwsh` each app opens a document, adds a
line, detaches, is attached again with its screen restored, sees the host's
new size after a resize, saves and quits, and leaves the shell's main screen
as it was. Both pass under both models.

vim leaves insert mode with a lone Escape. The client holds an Escape as the
possible start of a paste marker until the next byte arrives, and the
session's pseudoconsole reads an Escape and the byte after it, written
together, as Alt with that byte. So on Windows the client passes held bytes
on by themselves once 50 ms pass with no byte after them
([Windows platform and lifecycle contract](lifecycle.md#client-console)). Unix
keeps holding them until the next byte (owner decision on #328).

Edit could not start in a session until the daemon answered its
pseudoconsole's own device attributes request. The pseudoconsole takes the
first answer it reads as its host's. Edit asks for the device attributes
and waits for the answer, so it waited forever. The daemon now writes that
first answer itself, and the answer to the command's own request reaches the
command (`the_answer_to_a_commands_device_attributes_request_reaches_it` in
`crates/climon2-platform/tests/pty_windows.rs`).

## Automated scenarios

### Coverage

| Dimension | Full suite | Subset |
| --- | --- | --- |
| Host model | Windows Terminal model | VS Code model: key input, resize, close and hang-up, attach and restoration, full-screen apps |
| Shell | `pwsh` | `powershell` and `cmd.exe`: start and prompt, run a command and pass its exit status through, Ctrl+C, detach and reattach with restoration, close with its measured status |

In the shell subset, each shell is both the outer shell that runs `c2` and the
shell inside the session. The Windows
[smoke test](../../../GLOSSARY.md) is `pwsh` started from `pwsh`.

Built so far ([#328](https://github.com/jackgeek/climon2/issues/328)): the
shell subset, in `crates/climon2-cli/tests/shells_windows.rs`, under the
Windows Terminal model. From `powershell`, and from `cmd.exe`, `c2 exec`
starts the same shell, which shows its prompt and runs a command. A child's
exit status reaches it. Ctrl+C interrupts a running `ping` and the shell
takes input again. A detach gives the outer shell 0, and `c2 attach` restores
the session's screen. `exit 7` gives the outer shell 7. Then `c2 kill` of a
second session gives the outer shell `0xC000013A`, the measured close
status, which both shells show as `-1073741510`. The test waits for `ping`'s
English `Reply from` before Ctrl+C, as the CI runner is English. Keys typed
while an attaching client starts may not reach the session, so after
`c2 attach` it retypes a line until the session shows it.

### Existing scenarios

The session suites, `packaged.rs` and `continuity.rs` in
`crates/climon2-e2e/tests`, and the harness's own tests must pass on Windows.
Of their 34 scenarios, 27 keep their intent and are driven through `pwsh`
instead of bash. These change:

| Unix scenario | Windows form |
| --- | --- |
| bash smoke test, exit status 7 | `pwsh` from `pwsh`, exit status 7 |
| Nested bash sessions | Nested `pwsh` sessions, which rely on the session's job object allowing breakaway |
| Real vim edits and saves | vim for Windows |
| Real `less` navigates and resizes | Microsoft Edit navigates and resizes |
| A killed command returns 137 and its descendants are cleaned up | A command ended with `TerminateProcess(…, 1)` reports status 1, and the session's job object leaves no descendant |
| A killed client falls back to the daemon's [leave policy](../../../GLOSSARY.md) | The same, with the client ended by `TerminateProcess` |
| A killed daemon: logs are reported and `list` reclaims the stale session | The same, and the command dies with the job object |

One scenario is an exception: "the actual previous release remains live
across an install" cannot run for the first Windows release, which has no
predecessor. It is recorded as not applicable until the second.

Built so far ([#321](https://github.com/jackgeek/climon2/issues/321)): the
smoke test, in `crates/climon2-cli/tests/packaged_windows.rs` until
`climon2-e2e` builds on Windows. From `pwsh` it runs `c2 exec pwsh`, runs a
command, detaches, lists the session with `c2 list`, reattaches with
`c2 attach` and sees the session's screen restored, then ends the session with
`exit 7`, which reaches the outer shell. The Windows Test job runs it against
the zip the Dist job built
([Windows quality and CI qualification](quality.md#pull-request-jobs)).
The test unpacks the zip and writes the `current` file itself; the Archive
job tests installing with `install.ps1`
([#329](https://github.com/jackgeek/climon2/issues/329)). Like detached `exec`'s tests, it
runs again outside every job, through the harness's relay.

The same file holds the Windows forms of two more scenarios
([#324](https://github.com/jackgeek/climon2/issues/324)):

- **Nested `pwsh` sessions.** Inside a session, `c2 exec pwsh` shows the
  nesting warning and waits for Enter
  ([#139](https://github.com/jackgeek/climon2/issues/139)), then starts a second
  session at depth 2. Its daemon is in no job, so it has left the outer
  session's job. `exit 7` in the inner session reaches the outer session's
  shell, and `exit 9` in the outer one reaches the host's shell.
- **Self-attach.** `c2 attach $env:CLIMON2_SESSION_ID` inside a session exits
  125 with "cannot attach to the current session", and the session carries
  on. From another console that only inherited the session's variables, it
  attaches ([#681](https://github.com/jackgeek/climon2/issues/681)).

The refusal of a session attaching to itself keeps its Unix intent, because
on Windows too the daemon names the session and its console for the command
([Windows platform and lifecycle contract](lifecycle.md#self-attach-and-nested-sessions)).
Log privacy keeps its Unix intent, driven through `pwsh`: the environment,
argument and typed-input secrets appear in no log. On Windows it also asserts
that every log file, metadata file and managed folder the run produced carries
the private descriptor and is not a reparse point, as
[ADR 0003](../../adr/0003-platform-and-shell-seams.md#windows-io-and-transport)
specifies under "Private files and folders". No exception is recorded.

Built so far ([#328](https://github.com/jackgeek/climon2/issues/328)): the
three killed-process scenarios and log privacy, in
`crates/climon2-cli/tests/sessions_windows.rs`, under the Windows Terminal
model. In the killed scenarios the session's `pwsh` starts `ping` on a
console of its own with no window, so closing the session's console does not
reach it and only the session's job can end it:

- **Killed command.** `TerminateProcess(…, 1)` on the session's shell: the
  client, the CLI and the launcher exit 1, and the child ends.
- **Killed client.** `TerminateProcess` on the client: the CLI and the
  launcher exit with its status, and the leave policy hangs the ordinary
  session up. The child ends no sooner than the five-second grace after
  the kill, and `c2 list` shows no session.
- **Killed daemon.** The client says once that it lost the connection,
  naming the session's log folder, and exits 125. The shell and its child
  die with the job. The stale session stays until `c2 list` reclaims it.
- **Log privacy.** With `CLIMON2_LOG=trace`, an environment variable, an
  argument and a typed line each reach the session's `pwsh` and appear in
  no log. While the session runs and after it ends, every file and folder
  under `logs` and `sessions`, and the runtime directory with everything in
  it but its socket, carries the private descriptor and is no reparse point.

These run in the Windows Test job only. None is the only test covering a
Windows platform file, so they stay out of each mutant's test run
(owner decision on #328, 2026-11-22).

#### Scenarios with no Windows form

By the same decision, only the scenarios this document gives a Windows form
are ported. Each other Unix scenario is not applicable on Windows. Most
exercise shared code, which the Unix suites already test on every change;
the platform's own part is covered where the table says.

| Unix scenario | Why not applicable |
| --- | --- |
| The generic fixture keeps the exact arguments, working directory, environment and size | The fixture programs (`climon2-fixtures`) build only on Unix. Argument quoting is `WIN-07` and `command_windows.rs`; the terminal identity and size are in `exec_windows.rs`; log privacy is ported |
| The TUI fixture round-trips queries, mouse, paste and resize | The TUI fixture builds only on Unix. Keys and resize per host model are `WIN-04` and `WIN-08`; the rest is shared code |
| Debug-hook start-up panic and never-ready | Its faults come from hooked debug builds of the Unix package; start-up deadlines are shared code |
| Log headers, links and filters survive the `exec` hand-offs | Shared logging code; Windows log file creation is `private_windows.rs` and log privacy |
| Raw socket abuse and a pending hello | Shared connection admission; the Windows socket seam is `connection_windows.rs` |
| The previous release stays live across an install | No previous Windows release exists until the second one (owner decision) |
| A client missing after readiness | Already covered: an ordinary `exec` whose client is missing exits 125 and stops its daemon (`exec_windows.rs`) |
| Debug-hook crash in the middle of an install | It hooks the Unix installer; `install.ps1` has its own Archive job tests ([#329](https://github.com/jackgeek/climon2/issues/329)) |
| Controlled versions each route their own frozen client | Its synthetic versions are Unix scripts, and compatibility with an earlier Windows release is out of scope until the second one |
| Debug-hook client panic after `exec` | A hooked debug client; the leave policy after a lost client is the killed-client scenario |
| The outer shell's input stays below output restored after vim | Shared restoration code |
| Detach and reattach on an occupied host | Shared restoration code; detach and reattach run in the smoke test and `WIN-01` |
| An alternate-screen program is reattached and quitting it shows the normal screen | Shared restoration code; the full-screen apps' scenarios detach and reattach on Windows |
| Two clients share a session with exactly one controller | Shared control code; two attached clients run in `WIN-02` |
| `kill` ends detached and attached sessions | Already covered: `WIN-02` and `exec_windows.rs`'s `kill` of a kept session |
| An invalid config is refused before a session exists | Shared configuration code |
| The config rebinds the client's keys | Shared configuration and key code |
| `scrollback.max_rows` bounds restored history | Shared daemon code |
| The session answers queries without the host | Shared terminal code; ConPTY's own start-up queries are `WIN-08` |
| Titles are encoded and links are plain text | Shared terminal code |
| A detached session absorbs a large write | Shared daemon code; the Windows pseudoconsole's output is `pty_windows.rs` |
| The client releases the host on every ending | The Unix form checks the terminal's termios; Windows restores console modes and code pages, which `terminal_windows.rs` checks |
| An interrupted paste is closed once without a stale payload | Shared control and paste code |
| A large restoration is complete and ordered | Shared restoration code |
| A wide host presents the session's rectangle | Shared presentation code |
| A tall host scrolls the session's rectangle | Shared presentation code |

The [monitor's new look](https://github.com/jackgeek/climon2/issues/1455) has
37 scenarios of the [monitor acceptance matrix](../behaviour/monitor/acceptance.md)
that are shared code only, so their full tests run on Linux and macOS and not
on Windows (owner decision,
[#1509](https://github.com/jackgeek/climon2/issues/1509)). All but CHR-16 also
have tests inside the monitor's own crates, which run on Windows too. Where
one touches something Windows decides, the table names the scenario that
proves that part; [the look's Windows forms](#the-looks-windows-forms) are
below.

| Look scenarios | Why not applicable |
| --- | --- |
| CHR-01, CHR-02, CHR-13, CHR-14, CHR-15 | What the top band and the status bar hold, and at which width: shared layout |
| CHR-04, CHR-05 | Hiding and showing the band and frame, and notices as toasts: shared state; the saved choice is CHR-03's form |
| CHR-06 | Clicks on the band: shared; mouse reports are DRW-04's form |
| CHR-07, CHR-12, DRW-11 | Animations: shared frames |
| CHR-08, CHR-10, CHR-11 | Tints, plain colours, and what is dimmed or brightened: shared colour arithmetic; the host's answers are CHR-09's form, and the 24-bit look runs at each host model's defaults |
| CHR-16 | A bad `tui.status_bar.items` is refused: shared configuration code |
| DRW-01, DRW-02, DRW-09, DRW-12, DRW-13 | The sessions drawer's states, rows, widths and scroll marks: shared layout and state |
| DRW-08, DRW-10 | Deleting a session from the drawer, and the jump to one: shared; ending a session is `WIN-02` and `exec_windows.rs` |
| TST-01 to TST-06, TST-08 | Where toasts go, their queue, and a click to dismiss one: shared |
| TST-09 | Which tip shows and how often: shared; the saved count is TST-10's form |
| ANN-01, ANN-02, ANN-06, ANN-07, ANN-08 | The annotations editor's opening, layout, failed saves, changes from another monitor and read-only fields: shared |
| ANN-09, ANN-10 | The editor on a host that shrinks: shared; a resize by a size record is in `monitor_windows.rs` |

Five more run on Windows in part, and the rest of each is shared code:
STA-10 and DRW-06 in `monitor_links_windows.rs`, DRW-07 in that file and
`monitor_windows.rs`, and TST-07 and KEY-15 in `monitor_windows.rs`.

### Windows-only scenarios

| ID | Group | Required result | Layer |
| --- | --- | --- | --- |
| `WIN-01` | Close, per host model | The client exits 129, the leave policy applies, and a detached session survives and reattaches | Contract |
| `WIN-02` | Close status, per shell and app | The session reports the status its command ended with: `0xC000013A` for `pwsh`, `powershell` and `cmd.exe`, `0x1` for vim, and `0` or `0xC000013A` for Edit, whichever Windows recorded | Contract |
| `WIN-03` | Host jobs | The job-shape scenarios under [Host models](#host-models) | Contract |
| `WIN-04` | Key input, per host model | One key table (arrows, Home and End, function keys, Alt and Ctrl combinations, Ctrl+C as byte `0x03`), sent in that model's encoding, arrives in the session as the expected bytes | Contract |
| `WIN-05` | Console preflight | `exec` and `attach` refuse a redirected stdin or stdout as they refuse a missing terminal on Unix | Contract |
| `WIN-06` | ConPTY files | With `conpty.dll` or `OpenConsole.exe` missing, `exec` exits 125 | Contract |
| `WIN-07` | Command resolution | Commands resolve in `PATH` × `PATHEXT` order; a `.cmd` or `.bat` argument that `cmd.exe` cannot represent exits 2 | Contract |
| `WIN-08` | Start-up negotiation | ConPTY's own start-up sequences (`ESC [ 1 t`, `ESC [ c`, `CSI ? 1004 h`) never reach the host, and `CSI ? 9001` is never forwarded | Contract |
| `WIN-09` | Ctrl+Break, Windows Terminal model | A program using the default handler ends with `0xC000013A` and the shell survives; the key-up record that accompanies Ctrl+Break never reaches the session as `0x03` | Contract |
| `WIN-10` | Full-width statuses | `0xC000013A`, `259` and `0xFFFFFFFF` pass unchanged through the launcher, the CLI and the client | Contract |
| `WIN-11` | Long working directory | `exec` from a working directory over 260 characters exits 126 | Contract |
| `WIN-12` | vim and Edit in a session | Each edits, detaches, reattaches restored, follows a resize, saves and quits to the shell's restored main screen | Contract |
| `WIN-13` | Whole-run privacy sweep | No secret reaches a log, and every file and folder the run made carries exactly the private descriptor and is no reparse point | Contract |
| `WIN-14` | Hub monitor through a pseudoconsole | A hub monitor shows a real relayed session's content and its typing reaches the session (`STR-01`'s chain) | Contract |

`WIN-07`, `WIN-10` and `WIN-11` are built
([#322](https://github.com/jackgeek/climon2/issues/322)). `WIN-07` and
`WIN-11` run detached `exec` through the relay; `WIN-10` runs ordinary `exec`
through the launcher in the Windows Terminal model. `WIN-11` gives the CLI its
working directory through a test hook, because Windows cannot start a
program in a directory that long either.

Built so far ([#323](https://github.com/jackgeek/climon2/issues/323)):
`WIN-01` under the Windows Terminal model and `WIN-02` for the three shells,
in `crates/climon2-cli/tests/packaged_windows.rs` beside the smoke test.
`WIN-01` closes the host of an attached ordinary session (the client exits 129
and the session ends), of a client attached to a kept session (the session
keeps running and reattaches) and of a shell that a session was detached from
(the session survives and reattaches). `WIN-02` attaches two clients to a
session of each shell and runs `c2 kill`: both exit with `0xC000013A`. The
`powershell` and `cmd.exe` start-ups are the test file's own until the harness
has their profiles. vim and Edit join `WIN-02` with their pinned downloads
([#328](https://github.com/jackgeek/climon2/issues/328)), in
`fullscreen_windows.rs`: `c2 kill` of a session whose command is the app
ends its client with the status the app ended with: vim's `0x1`, or Edit's
`0` or `0xC000013A`. As its console closes, Edit's close handler wakes its
main thread, which ends the program with `0`, while Windows ends it with
`0xC000013A` once that handler returns. Either can come first
([#2179](https://github.com/jackgeek/climon2/issues/2179)), so the test
keeps a handle on the app and expects the client to report the very status
Windows recorded for it. vim's close handler
writes to the console as it ends. The daemon reads no output during the
grace, so until #328 ConPTY blocked on the full output pipe and vim with it,
and the session job ended vim with `0xC000013A`. The daemon's output thread
now drops what it reads once the pseudoconsole is closed
([Session job and hang-up](lifecycle.md#session-job-and-hang-up)). Where the MSI build
of `pwsh` is not installed, the local runs of `WIN-01` use `powershell` in its
place; CI requires the MSI build. In
`crates/climon2-cli/tests/attach_deadline_windows.rs`, an ordinary session
that nobody attaches to within five seconds ends, with `exec` held before it
starts the client. It is a test binary of its own because cargo runs test
binaries one at a time: running beside the kill tests, it made them miss
their ten-second deadline under the coverage build.

`WIN-09` is built ([#326](https://github.com/jackgeek/climon2/issues/326)),
in `crates/climon2-cli/tests/packaged_windows.rs`. It runs ordinary `exec` of
`cmd.exe` through the launcher in the Windows Terminal model and presses
Ctrl+Break twice. `ping -t` in the session reports Ctrl+Break and keeps
running, which it would not after Ctrl+C, so the key-up record never arrived
as `0x03`. `timeout`, which keeps the default handler, ends with
`0xC000013A`, and `cmd.exe` goes on to its next command.

`WIN-09` to `WIN-11` follow the
[Windows platform and lifecycle contract](lifecycle.md). Ctrl+Break
has no VS Code model scenario: that host delivers nothing for it, a documented
limitation.

Built so far ([#325](https://github.com/jackgeek/climon2/issues/325)):
`WIN-04`, `WIN-05`, `WIN-08` and the VS Code model's subset, in
`crates/climon2-cli/tests/host_models_windows.rs`. Its session program reads
its console as a full-screen program does, with VT input on and nothing
processed, and records every byte it reads.

- `WIN-04` presses the arrows, Home, End, F1, F4, F5, F12, Alt+x, Ctrl+Right,
  Ctrl+A and Ctrl+C under each model. Each arrives as the bytes xterm sends,
  Ctrl+C as `0x03`.
- Under each model, the host's focus reports reach a session once it turns
  focus reporting on, as `CSI O` and `CSI I`, and not before. The console
  never makes them focus records in VT input mode, so the client passes them
  on as typed bytes (see
  [Client console](lifecycle.md#client-console)).
- `WIN-08` runs a session under each model and finds none of ConPTY's
  start-up sequences in what the host received since `exec`. The host's own
  pseudoconsole passes on the client's "focus reporting off" and turns it
  straight back on for itself; the scenario leaves that pair out. The same
  run resizes the host and sees the new size in the session.
- `WIN-05` pipes into `exec` and `attach`, and sends their output to a file:
  each exits 125 with the error a missing terminal gives.
- The VS Code subset closes the host of an ordinary session's client, which
  ends the session; closes the host of a kept session's client, after
  which the session runs on and a new host's `attach` restores its screen;
  and detaches, reattaches and runs `c2 kill`, which ends the client.

`WIN-06` is `exec_exits_125_when_a_bundled_conpty_file_is_missing` in
`crates/climon2-cli/tests/exec_windows.rs`. The key table's encodings are
`climon2-test-term`'s, and its own tests check them against the
win32-input-mode specification and xterm.

### Monitor and client-library scenarios

Every scenario in the [monitor acceptance matrix](../behaviour/monitor/acceptance.md),
which covers the client library, the monitor and detached `exec` (about 210
scenarios in fifteen test files), belongs in the Windows Test job, except the
look's scenarios that
[have no Windows form](#scenarios-with-no-windows-form). The programs
inside its sessions run under `pwsh`; the shell subset above does not apply.

| Host model | Scenarios |
| --- | --- |
| Windows Terminal model | All of those |
| VS Code model | The terminal-facing monitor scenarios: rendering, input routing, resize, the selector, toasts, the bell and attention reports |

A scenario that cannot pass on Windows needs an explicit, documented decision,
as the exceptions above have.

Built so far ([#327](https://github.com/jackgeek/climon2/issues/327)): the
CLI's `tests/monitor_windows.rs` runs the monitor's Windows scenarios against
the packaged product: the console refusals, listing, switching and input
routing, resize, toasts with the bell and the host attention reports,
prefix+j, exit and console close leaving sessions running, a stalled
library load, and a host that stops reading the console's output
([#285](https://github.com/jackgeek/climon2/issues/285)). Each
terminal-facing one runs under both host models.

A console whose output nobody reads takes no input and starts no thread in
any process attached to it until its host reads again: ConPTY's console
host waits for its output pipe. So on Windows, unlike Unix, keys typed and
sessions started while the host reads nothing reach the monitor only once
it reads again; the monitor itself never waits in a write. The
Unix monitor, client-library and detached `exec` suites themselves do not
build on Windows yet.

### The monitor's look in the real hosts

The [new look](https://github.com/jackgeek/climon2/issues/1455) depends on
what the host terminal does with what the monitor writes, which neither host
model can show. [#1471](https://github.com/jackgeek/climon2/issues/1471)
measures it in Windows Terminal and in the VS Code integrated terminal, with
the probe in `probes/terminal-look`:

- whether the host answers OSC 10, 11 and 4, and draws 24-bit colour exactly;
- whether it keeps a title stack for `CSI 22 ; 0 t` and `CSI 23 ; 0 t`, and
  shows `🔗` in an OSC 2 title;
- whether SGR mouse reports carry Alt and Shift, whether a right-click
  reaches the monitor while it takes the mouse, and the host's own Shift-drag
  selection;
- whether a 64 KiB OSC 52 copy arrives whole;
- how the half and eighth blocks draw in the host's default font.

They were measured on 2026-12-23 in Windows Terminal 1.25 and VS Code 1.147,
both with default settings. The limits that follow:

- **Colour.** Both hosts answer the colour queries and draw 24-bit colour,
  so highlights are brightened and the screen behind a dialog is darkened,
  as on any host that does. Windows Terminal does not set `COLORTERM`, by
  which other hosts say that they draw 24-bit colour, so the monitor knows it
  by the `WT_SESSION` it sets. In VS Code, text whose colour has too little
  contrast with its background is drawn lighter than the monitor wrote it:
  VS Code's `terminal.integrated.minimumContrastRatio` is 4.5 by default.
  Backgrounds, frames and block characters keep their colour.
- **The title.** Windows Terminal shows `🔗 climon2` and the count in the
  tab and the window title. It keeps no title stack, so the monitor cannot
  restore the earlier title itself. Started from `cmd` or PowerShell, the
  tab shows the shell's own title again as soon as the monitor exits. VS
  Code shows no title, and so no count, unless
  `terminal.integrated.tabs.title` includes `${sequence}`; with that
  setting it behaves as Windows Terminal does.
- **The mouse.** Both hosts report Alt with a click or a drag. Neither
  reports Shift: Shift with the mouse makes the host's own selection, which
  Windows Terminal copies with Ctrl+C. In VS Code, Ctrl+C after such a
  selection was seen to reach the program running in the terminal and to
  copy nothing. A right-click reaches the monitor in
  both. **VS Code also pastes the clipboard into the terminal on a
  right-click**, as `terminal.integrated.rightClickBehavior` is `copyPaste`
  by default on Windows, so the monitor receives the clipboard's text
  between the right button's press and its release, as a bracketed paste.
  When that right-click copied, the monitor drops the paste, so it reaches
  neither the session nor a dialog and leaves Snapshot mode on
  ([#2048](https://github.com/jackgeek/climon2/issues/2048)); after a
  right-click that copied nothing, the paste goes to the session. The
  owner checked this by hand in VS Code 1.147.0 on Windows 11 on 23 December
  2026: a right-click that copied in a session, one that copied in Snapshot
  mode, and one that copied nothing each did as described.
- **Copying.** An OSC 52 copy of 64 KiB, the monitor's largest, reaches the
  clipboard whole in both hosts while the terminal has the focus.
- **Half and eighth blocks.** Both hosts draw them without gaps at their
  default font and size.

The measurements, what was expected of each host, and what is still open
are in `docs/research/windows-terminal-look.md`.

### The look's Windows forms

Most of the look's scenarios are shared code, which the Linux suites and the
monitor's own tests prove; they are
[listed above](#scenarios-with-no-windows-form). Windows can decide a scenario differently in three
places: what the monitor writes and reads crosses ConPTY, its input arrives
as console records, and its files live in the Windows home. The scenarios
that depend on one of those have a Windows form
([#1509](https://github.com/jackgeek/climon2/issues/1509)) in the CLI's
`tests/look_windows.rs`, which drives `c2 m` from `pwsh` under both host
models, with chrome on:

| Scenario | What its Windows form proves |
| --- | --- |
| CHR-09 | The monitor's OSC 4, 10 and 11 queries reach the host through ConPTY and the answers come back: the contrast check follows them |
| CHR-11, STA-09 | At each model's own environment the monitor draws 24-bit colour: Running's fill, the darkened screen behind the sessions list and the brightened highlight |
| CHR-03 | The frame's half blocks reach the host whole in the session's colour; Toggle chrome is saved in the Windows home and kept by a restart; a size record under 8 rows gives the bar and under 4 rows `Terminal too small` |
| DRW-05 | A program in a session's own pseudoconsole that turned focus reports on is told each time the keys leave it and return |
| CLP-04 | A drag selects and a right-click writes one OSC 52, which reaches the host; the paste VS Code puts between a right-click's press and its release is dropped when that click copied, and reaches the session otherwise; a press over a program that takes mouse reports reaches it at its own cell |
| CLP-05 | In Snapshot mode a right-click copies the whole screen, the host's paste within it is dropped and the mode stays on; a key ends it and reaches the session |
| DRW-04 | Clicks and wheel notches reach the small drawer, the session beside it and the sessions list as console input |
| DRW-03 | Every key of the drawer's table arrives as itself in the small drawer and in the sessions list, Delete and the page keys among them, and no session reads any |
| KEY-14 | Tab and Shift+Tab arrive apart: after the prefix each moves the keys between the session and the small drawer, which is saved as small; plain, they reach the program only while the session has the keys |
| INP-06 | On a host a size record made too short, a key record and a paste each flash `Terminal too small` for one beat and reach no program |
| INP-02 | A cursor key read a byte at a time, and 100 of them typed in one write, reach the program whole with no Escape of their own; an Escape alone then arrives with no key after it. Under Windows Terminal before 1.25, the one host model without the kitty keyboard protocol |
| INP-07 | Ctrl+Break in the monitor gives the session's console Ctrl+Break once and its program no `0x03`, as the kitty key of Windows Terminal 1.25 and as the console event of an older one |
| TST-10 | A tip's count is saved in the Windows home and kept by a restart with the count of an unknown tip; a broken file is replaced, with a backup beside it; with a file that cannot be read the monitor says so, shows no tip and leaves it alone |
| ANN-04 | Every key of the editor's table arrives as itself in the name and the note; `Ctrl+R` and a click on the Revert cue revert; clicks move the keys and save; the wheel scrolls the note |
| ANN-05 | A paste reaches the editor whole, line ends, tabs, control characters, wide characters and a character outside the basic plane among it, and is cut at a limit on whole characters |
| ANN-03 | The arrow keys and clicks on the swatches choose in the picker, and the colour being picked shows on the frame, the band and the heading |

Three things about these forms:

- **A file that cannot be read** is a folder at the file's name. Nothing
  opens it as a file, whatever privileges the reader has: the quality gate's
  runner is a service whose backup privilege is on, which opens a file past
  its access list.
- **INP-06 needs the interface's clock to stand still**, which only a test
  build offers, so it is not asked of the release zip. Every other form runs
  against both.
- **A click right after a resize can be lost.** While a resize restores a
  session, the monitor keeps typed keys for it and drops mouse reports
  ([#1919](https://github.com/jackgeek/climon2/issues/1919)). The forms that
  click on a program type a key first and wait until the program has it.

## Monitor link scenarios

Monitor links ([#488](https://github.com/jackgeek/climon2/issues/488)) run on
Windows as the [monitor-link acceptance document](../behaviour/monitor-link/acceptance.md)
lays out: its Relay and Pair scenarios, under the Windows Terminal model, in the
Windows Test job and, against the release zip, in its archive run. The relay's
own interface also runs under the VS Code model (`relay_windows.rs`), and the hub
monitor's terminal-facing scenarios run under both (`monitor_links_windows.rs`).
A scenario whose Windows behaviour differs is run as its Windows form instead:
`RLY-02-W`, `REV-06-W`, `REV-08-W` and `SEC-07-W`. The Windows-only scenarios
`WLNK-nn` are in the same document.

The Windows Test hooks job runs the scenario files that check more in a test
build than against the zip ([Windows quality](quality.md#pull-request-jobs),
[#1827](https://github.com/jackgeek/climon2/issues/1827)). To run the
Pair scenarios in a test build yourself, build the monitor and the relay with
their test hooks first, then run the CLI's test file:

```sh
cargo test --locked -p climon2-monitor-tui -p climon2-relay --no-run
cargo test --locked -p climon2-cli --test loss_windows
```

`cargo build -p climon2-monitor-tui -p climon2-relay` builds the same two
programs without test hooks, at the same path. The loss scenarios
(`loss_windows.rs`) set a clock through a test hook, so against those
programs they wait three minutes and fail, naming the first command above.
With `CLIMON2_E2E_ARCHIVE` set to a release zip the scenarios use no hook.

Release qualification reads that document itself (#553) and records for
`windows-x86_64` every scenario with a Relay or Pair layer, at those layers
only, the Windows forms in their scenarios' places. Pair is proven only by the
archive run, as Monitor is; Relay by either run. The scenarios' other layers
(Link, Contract, Monitor, Fault) are proven by the crates' own tests on every
platform. An ID defined in this document and in either acceptance document is
an error, so the documents' IDs stay distinct. `LIM-13` is not run on
Windows, as [`PERF-01`](../behaviour/monitor/acceptance.md) is not.

`WLNK-04`, the sign-out and shutdown console events, cannot be delivered to a
process by a test, so its Relay case is never passed by a run. Checklist item
`WINM-20` is its evidence: once `WINM-20` passes on a release candidate, the
owner records a disposition for `WLNK-04` Relay that cites it (owner,
2026-11-30). A closed console, which the relay handles the same way, is run
automatically.

No scenario pairs Windows with macOS or Linux: the content fixtures recorded on
each platform and replayed on every other (`WLNK-06`) and the checklist items
`WINM-17` to `WINM-20` below are the only evidence that they work together
(owner, 2026-11-28).

## Web monitor scenarios

The [web monitor](../../../GLOSSARY.md#web-monitor) is the program that
`c2 web` runs to show the user's sessions in their browsers. A Windows
release must pass its scenarios too
([#1300](https://github.com/jackgeek/climon2/issues/1300)). They are in the
[web monitor's acceptance documents](../behaviour/web-monitor/acceptance.md),
and their part on [Windows](../behaviour/web-monitor/acceptance.md#windows)
lists each scenario with the test file that shows it here. In short:

| What runs on Windows | Where | Which scenarios |
| --- | --- | --- |
| The **Web layer**: `c2 web` with real sessions, driven by a test program and no browser | The Test job, against the release zip; what needs a test hook, on a test build | Every one. Five run as a Windows form in the scenario's place: WREQ-01-W, WREV-07-W, WCMD-07-W, WLIFE-02-W and WLIFE-03-W |
| The **Windows set**, the smoke tests of the **Page layer**: the page in Chromium, with real sessions | The Windows page job, against the release zip | WSIGN-04, WTERM-01, WTERM-05, WLOSS-10 and WREV-01, in part |
| The manual checklist | The real terminals and a phone, once for each release candidate | [WINM-21 and WINM-22](#manual-checklist) |

The rest of the Page layer runs on Linux alone. It holds for Windows because
the Page equality job shows that the page built on Windows is the same, byte
for byte. The host models and the shell subset above do not apply: the user
of a web monitor sees sessions in a browser.
[Windows quality](quality.md#the-web-monitors-page) says how the jobs run
these tests.

The tests inside the web monitor's own package, `climon2-web`, run on Linux
and macOS and not on Windows. The package has no platform code
([ADR 0026](../../adr/0026-platform-files-are-tested-on-their-own-operating-system.md)).
The Windows code beneath it is tested on Windows, in `climon2-platform`
([its files](quality.md#the-web-monitors-windows-platform-files)).

**How a release is held to them.** The Release workflow runs these jobs for
its tag, and nothing is published unless they pass. Release qualification
does not yet write an evidence record for each web monitor scenario, on any
platform. It does for the two checklist items.

**What is not shown on Windows:**

- **Measurements.** WMEAS-01, WMEAS-02 and WMEAS-03, the web monitor's memory,
  typing delay and page load, are recorded as not run on Windows, by the
  owner's decision. Their measurements on Linux are open too
  ([#1430](https://github.com/jackgeek/climon2/issues/1430)).
- **A sign-out and a shutdown.** No test can deliver them. The web monitor
  handles both as it does a closed console, which WLIFE-02-W does deliver.

`cargo test -p xtask qualify` fails when this section leaves out a Windows
form, a scenario of the Windows set, a measurement or a checklist item of the
web monitor, or names another scenario.

## Manual checklist

The real applications cannot run in CI, so a person runs this checklist once
per release candidate. It is a [release gate](../../../GLOSSARY.md): a missing or
failed result blocks publication unless the owner records a
[disposition](../../../GLOSSARY.md).

**Environment.** A Windows 11 client (not Server) with the current stable
Windows Terminal and VS Code, and the exact candidate archive installed with
`install.ps1`. Unlike the harness, it uses what a user has: Store `pwsh` as
the default profile, the user's PowerShell profile loaded, default host
settings.

`WINM-21` and `WINM-22` are for the [web monitor](#web-monitor-scenarios).
A **dev tunnel** is Microsoft's
service that gives a program on this machine an address on the internet, and
a **public address** is that address. To **pair** a phone's browser is to
admit it once, by a code that `c2 web pair` also draws as a QR code. Both
items need a phone and a dev tunnel, and no second computer. They are the
only evidence that a real phone reaches a web monitor on Windows, and that
the QR code reads in each host. Like the web monitor's own
[check by hand](../behaviour/web-monitor/acceptance.md#the-check-by-hand),
they gate the first release that has a web monitor, and not the merge of the
web monitor into `main`. No release candidate has a web monitor yet, so
neither item has been run.

Run every item in Windows Terminal, then in the VS Code integrated terminal,
except `WINM-12`, which is for VS Code alone. Each item is a scenario in the
release's evidence records, in the Host manual layer, and passes only with a
passed record for every host its row names:

| ID | Check | Required result | Layer | Hosts |
| --- | --- | --- | --- | --- |
| `WINM-01` | Record the Windows build, the host's version and the `pwsh` build. Run the job probe, a PowerShell snippet that calls `IsProcessInJob` | Its result is recorded | Host manual | Windows Terminal, VS Code |
| `WINM-02` | `c2 exec pwsh`, run a command, detach, `c2 list`, reattach | The screen is restored | Host manual | Windows Terminal, VS Code |
| `WINM-03` | `exit 7` inside the session | The outer shell sees 7 | Host manual | Windows Terminal, VS Code |
| `WINM-04` | Start a kept session (`c2 exec --detached pwsh`) and attach to it. Close the tab or panel while attached | From a new one, the session is listed and reattaches | Host manual | Windows Terminal, VS Code |
| `WINM-05` | Attach to a kept session. Close the whole application while attached | From a new one, the session is listed and reattaches | Host manual | Windows Terminal, VS Code |
| `WINM-06` | Keys: arrows, Home and End, a function key and an Alt combination; Ctrl+C during a running command | Each key arrives; Ctrl+C interrupts the command | Host manual | Windows Terminal, VS Code |
| `WINM-07` | Paste several lines | They arrive once, in order | Host manual | Windows Terminal, VS Code |
| `WINM-08` | Resize the window with vim open | vim redraws to the new size | Host manual | Windows Terminal, VS Code |
| `WINM-09` | vim, then Edit: open, edit, detach, reattach, quit | The main screen returns | Host manual | Windows Terminal, VS Code |
| `WINM-10` | Show CJK text, emoji and box-drawing characters | They line up | Host manual | Windows Terminal, VS Code |
| `WINM-11` | A short pass in `cmd.exe` and in `powershell` 5.1: start, run a command | The exit status is the command's | Host manual | Windows Terminal, VS Code |
| `WINM-12` | From a task terminal, attach to a kept session (`c2 exec --detached`, then `c2 attach`), and run "Reload Window" | The session survives | Host manual | VS Code |
| `WINM-13` | With two sessions running, `c2 monitor` | It opens and lists both | Host manual | Windows Terminal, VS Code |
| `WINM-14` | Switch between them with the selector, and type | Typed input reaches only the selected session | Host manual | Windows Terminal, VS Code |
| `WINM-15` | Make a session need attention, then press the prefix followed by `j` | A toast is raised, and the prefix and `j` jump to the session | Host manual | Windows Terminal, VS Code |
| `WINM-16` | Resize the window, then exit the monitor | The monitor re-renders, and both sessions keep running | Host manual | Windows Terminal, VS Code |
| `WINM-17` | Start `c2 relay --listen` on the machine's LAN or Tailscale address, pair it from a hub monitor on macOS or Linux, and drive one of its sessions from there | The hub monitor lists the session, takes control and types into it | Host manual | Windows Terminal, VS Code |
| `WINM-18` | Pair this machine's hub monitor with a relay on macOS or Linux, and drive one of its sessions | The hub monitor lists the session, takes control and types into it | Host manual | Windows Terminal, VS Code |
| `WINM-19` | Close the Windows relay's tab or panel while a hub monitor is linked | The hub monitor shows why the link ended, and the relay's sessions keep running | Host manual | Windows Terminal, VS Code |
| `WINM-20` | Once per release candidate, with a hub monitor on macOS or Linux linked to a relay on this machine, sign out of Windows; if it is cheap to repeat, shut down instead (`WLNK-04`) | The hub monitor shows the link ended because the relay stopped, not as a lost connection | Host manual | Windows Terminal, VS Code |
| `WINM-21` | Once per release candidate, run `c2 web` with a public address that a dev tunnel serves, then `c2 web pair`. Scan the QR code with a phone, approve the pairing, and type into a session from the phone | The phone reads the code, pairs, shows the session, and what it types arrives | Host manual | Windows Terminal, VS Code |
| `WINM-22` | Once per release candidate, with that phone showing a session, install a newer version of climon2 | The web monitor restarts by itself. The page on the phone comes back by itself and shows the same session | Host manual | Windows Terminal, VS Code |

`WINM-04`, `WINM-05` and `WINM-12` use a kept session because closing the
host, or reloading a VS Code task terminal, ends the attached client as an
accident would, and an ordinary session then ends under the
[leave policy](../guide/commands.md#sessions); only a kept session keeps
running.

Signing out and shutting down are not checklist items for sessions: sessions
end with them and no status is promised. `WINM-20` checks only that a linked
relay leaves its hub monitor cleanly.

`WINM-17` to `WINM-20` need a second machine, macOS or Linux, on the same
network or tailnet; they and the content fixtures are the only evidence that
Windows and the other platforms link to each other.

**Observation, not an item.** When the relay first listens on a network
address, and again after an upgrade restart, record what Windows Defender
Firewall did: whether it prompted, and for which program. climon2 changes no
rule; an administrator may add the port-based allow rule the user guide
gives ([#545](https://github.com/jackgeek/climon2/issues/545)).

**Observation, not an item.** In Windows Terminal with the Store build of
`pwsh` as the session's shell, start a hidden program
(`Start-Process -WindowStyle Hidden`), kill the session, and record whether the
hidden program survived. The contract accepts that it can; the record is
evidence, not a gate.
