# Executables and dynamic libraries

This diagram covers the climon2 executables and dynamic libraries that run when
a user types `c2` followed by a command, and the artifacts those calls
ultimately invoke. It omits installation (the installer and install arrows)
and development or test-only executables: `xtask`, Cargo tooling, fixtures,
test harnesses, and stand-in or second-release libraries. Arrows run from
consumer to consumed artifact;
labels distinguish execution, communication, and loading.
Solid relationships exist today; dashed relationships are planned.
The current executable relationships apply on macOS and x86_64 GNU/Linux;
native archives are described in [distribution](../distribution.md).
The development host owns shared/Linux CRAP and mutation; CI qualifies only
macOS-exclusive source, while retaining native runtime/archive tests. This
[quality split](../distribution.md#release-gates) changes no artifact or
consumption relationship.

```mermaid
flowchart TB
    subgraph runtime["Shipped runtime"]
        launcher["c2<br/>launcher executable"]
        subgraph version["Installed version v; versions coexist"]
            cli["climon2-cli<br/>CLI executable"]
            client["climon2-client<br/>client executable"]
            daemon["climon2-daemon<br/>session daemon executable"]
            monitor["climon2-monitor<br/>monitor executable; Ratatui TUI"]
            relay["climon2-relay<br/>relay executable; Ratatui TUI; macOS and Linux"]
            web["climon2-web<br/>web monitor executable; no terminal interface"]
            library[["libclimon2_client.dylib / .so<br/>Rust cdylib; C ABI bootstrap"]]
        end
        command(["Session command<br/>external executable"])
        browser(["Browser with xterm.js<br/>external consumer"])

        launcher -->|"execs current version"| cli
        cli -->|"starts for every exec"| daemon
        cli -->|"exec (not --detached) / attach / kill: session version"| client
        cli -->|"hello probes for discovery"| daemon
        daemon -->|"runs on session PTY"| command
        cli -->|"monitor / m, and monitor pair: execs own version"| monitor
        monitor -->|"hello probes for discovery"| daemon
        monitor -->|"loads session-version library through the shared loader; one owner thread per live session's passive client"| library
        client -->|"attach and kill: loads its own version folder's library through the shared loader; C ABI; current"| library
        library -->|"daemon wire revision 1: passive monitor connections, interactive attachments and Kill; control and display of the selected session"| daemon
        monitor -->|"monitor pair: pairing and the first monitor link over TCP/IP"| relay
        monitor -->|"hub monitor: monitor links carrying advertisement over TCP/IP"| relay
        monitor -->|"hub monitor: session streams over monitor links, one per remote session's client"| relay
        web -->|"hub monitor: monitor links carrying advertisement over TCP/IP"| relay
        cli -->|"web / w: execs own version"| web
        cli -->|"relay / r: execs own version"| relay
        relay -->|"upgrade restart: execs the launcher, handing over its listener and lock"| launcher
        web -->|"hello probes for discovery"| daemon
        web -->|"loads session-version library, as the monitor does"| library
        relay -->|"hello probes for discovery on its own machine, only while linked"| daemon
        relay -->|"loads session-version library through the shared loader, on its own machine; one owner thread per session stream's client"| library
        browser -->|"web view over WebSocket"| web
    end

```

`v` represents a [session](../../../GLOSSARY.md#sessions)'s installed version, not necessarily the current
version selected by the launcher. The CLI starts a new session using its own
version; [attachment](../../../GLOSSARY.md#attachment-and-control) and termination use the existing session's version.
The launcher is installed as `c2`, the only command name (#303); there is no
`climon2` command.
The installer is a release-payload executable, not a `c2 install` command.
Installation relationships are outside this consumption diagram.

## Windows

This diagram shows only what Windows changes in the diagram above: how the
launcher reaches the CLI, how the CLI starts the daemon, how the daemon
reaches the session command through ConPTY, the Windows pseudoconsole, and
through `cmd.exe` when the command is a batch file, how the daemon starts its
own executable again as the Ctrl+Break helper, and how the client and the
monitor load the client library. How the CLI starts the
client and the monitor is omitted. Arrows run from consumer to
consumed artifact. Solid arrows exist: the launcher reaching the CLI
([#315](https://github.com/jackgeek/climon2/issues/315)), the CLI starting
the daemon, which hosts the session's command in the bundled ConPTY
([#317](https://github.com/jackgeek/climon2/issues/317)) and runs a batch file
through the system's `cmd.exe`
([#322](https://github.com/jackgeek/climon2/issues/322)) and starts itself as
the Ctrl+Break helper ([#326](https://github.com/jackgeek/climon2/issues/326)),
and the client loading
the library beside it to end a session for `c2 kill`
([#318](https://github.com/jackgeek/climon2/issues/318)) and to attach for
`c2 exec` and `c2 attach` ([#321](https://github.com/jackgeek/climon2/issues/321)), and the monitor
loading each session version's library
([#327](https://github.com/jackgeek/climon2/issues/327)). No arrow is planned
any more. How each process starts is in the
[Windows platform and lifecycle contract](../windows/lifecycle.md). The decisions are in
[ADR 0003](../../adr/0003-platform-and-shell-seams.md#windows-io-and-transport)
and, for the library,
[#216](https://github.com/jackgeek/climon2/issues/216).

```mermaid
flowchart TB
    subgraph winruntime["Windows runtime (x86_64 MSVC)"]
        wlauncher["c2.exe"]
        subgraph wversion["%LOCALAPPDATA%\climon2\&lt;version&gt;"]
            wcli["climon2-cli.exe<br/>described above"]
            wdaemon["climon2-daemon.exe<br/>described above"]
            wclient["climon2-client.exe<br/>described above"]
            wmonitor["climon2-monitor.exe<br/>described above"]
            wrelay["climon2-relay.exe<br/>described above"]
            wweb["climon2-web.exe<br/>described above"]
            wlibrary[["climon2_client.dll"]]
            conpty[["conpty.dll"]]
            openconsole["OpenConsole.exe"]
        end
        wcommand(["Session command"])
        wcmd(["System cmd.exe"])
        inbox(["Inbox conhost.exe"])

        wlauncher -->|"spawns and waits for current version; current"| wcli
        wcli -->|"starts detached, outside every job; reads readiness"| wdaemon
        wclient -->|"loads the copy beside itself by exact path; current"| wlibrary
        wmonitor -->|"loads each session version's copy by exact path; never frees it; current"| wlibrary
        wrelay -->|"loads each session version's copy by exact path; never frees it; current (#548)"| wlibrary
        wweb -->|"loads each session version's copy by exact path; never frees it; current (#1433)"| wlibrary
        wdaemon -->|"loads by full path from own folder"| conpty
        conpty -->|"starts from beside the DLL"| openconsole
        openconsole -->|"hosts the session pseudoconsole"| wcommand
        wdaemon -->|"creates in ConPTY and session job"| wcommand
        wdaemon -->|"creates in ConPTY and session job for a .bat or .cmd command"| wcmd
        wcmd -->|"runs the resolved script with escaped arguments"| wcommand
        wdaemon -->|"starts itself detached as the Ctrl+Break helper, which attaches to the command's console"| wdaemon
        conpty --x|"fallback refused: exec fails with 125"| inbox
    end
```

| Node | Purpose |
|---|---|
| `c2.exe` | The frozen launcher, the only command name. Windows cannot replace a process, so it starts the CLI and waits for it. |
| `climon2-cli.exe`, `climon2-daemon.exe`, `climon2-client.exe`, `climon2-monitor.exe`, `climon2-relay.exe`, `climon2-web.exe` | The same roles as on Unix. `climon2-cli.exe` runs `list`, `exec`, `attach` and `kill`; for `exec` without `--detached`, `attach` and `kill` it starts the session version's `climon2-client.exe` and waits for it. For `monitor` it starts its own version's `climon2-monitor.exe`, and for `relay` its own version's `climon2-relay.exe`, for `web` its own version's `climon2-web.exe`, and waits for it. The relay does not yet restart itself for an upgrade on Windows (#551). `climon2-daemon.exe` also runs as the short-lived Ctrl+Break helper, which it starts with `--break-console`. |
| `climon2_client.dll` | The client library, the Windows build of the Rust cdylib above. It links the C runtime statically, as every Windows build does, imports only Windows system DLLs and exports only its bootstrap symbol. The loader never frees it and refuses it when Windows loaded another file for its path. |
| `conpty.dll` | Microsoft's pinned ConPTY library, shipped in each version folder. Only the daemon loads it. |
| `OpenConsole.exe` | The console host that `conpty.dll` starts for each session, from the same pinned package. |
| Session command | The program the session runs, found through `PATH` and `PATHEXT` by the daemon, never in the current directory. It sees its first argument as typed. |
| System `cmd.exe` | Windows' command processor from the system folder. The daemon starts it with `/e:ON /v:OFF /d /c` to run a session command that is a `.bat` or `.cmd` file. |
| Inbox `conhost.exe` | Windows' own console host. It is never used: if `OpenConsole.exe` is missing, `conpty.dll` would fall back to it, so the daemon checks both files and `exec` fails with 125. |

**Current (#322):** the daemon resolves the session's command itself and
starts it by its resolved path. A `.bat` or `.cmd` command runs through the
system's `cmd.exe`, which is not part of the release
([Windows platform and lifecycle contract](../windows/lifecycle.md#command-resolution-and-arguments)).

**Current (#319, #329, #327, #1433):** the Windows release zip carries `c2.exe`,
`install.exe` and, in its version folder, `climon2-cli.exe`,
`climon2-daemon.exe`, `climon2-client.exe`, `climon2-monitor.exe`,
`climon2-relay.exe` (#548), `climon2-web.exe`, `climon2_client.dll`, `conpty.dll` and `OpenConsole.exe`.
`cargo xtask dist` checks that each file is x86-64 code of its kind and that
none imports the Visual C++ runtime
([Windows packaging](../windows/distribution.md#how-it-is-built)). The download
script `install.ps1` is published beside the zip. Both installation routes end
in `install.exe`, which copies the release into the executable home, replaces
`c2.exe` when it can and writes `current`. As on Unix, installation is outside
this consumption diagram, so packaging and installing add no relationship to
it.

**Current (#323):** closing the host, losing the last client and `c2 kill`
add no artifact or relationship. `climon2-client.exe` now exits with the
session's status at its full 32 bits, so after `c2 kill` an attached client,
the CLI waiting for it and `c2.exe` all exit with the command's close status,
such as `0xC000013A`
([Windows platform and lifecycle contract](../windows/lifecycle.md#session-job-and-hang-up)).

For workspace crate consumption, see the [crate diagram](crate-relationships.md).

`climon2-test-term` also builds `climon2-blanket` as test tooling, never as a
release payload. It makes the
[blanket checks](../behaviour/web-monitor/README.md) of the web monitor's
scenarios for the page tests, whose harness is not written in Rust, and
poses as a web monitor for the tests of those checks. It builds
`climon2-page-terminal` the same way: it runs a command such as
`c2 web pair` in the terminal of the Rust tests, for the page tests. And
`climon2-page-impostor`: the
[impostor stand-in](../../../GLOSSARY.md#testing) for the page tests, which
answers at loopback ports that a test names. And `climon2-page-model`: it
draws bytes into the monitor library's terminal model, with which the page
tests compare what the page draws. On Windows alone it builds
`climon2-page-session` too, which starts a session for the page tests that run
there and is the program in it.

`climon2-transport-stand-in` builds `climon2-page-transport` as test
tooling, never as a release payload. It runs the
[transport stand-in](../../../GLOSSARY.md#testing) for the page tests: a
front over HTTPS on this machine, which gives a test's web monitor a public
address and can change one byte of a file on its way to the browser.

`climon2-test-term` builds `climon2-test-owned` as test tooling on Linux and
macOS, never as a release payload. It opens one test-owned file descriptor
before execing the requested terminal root. Forked descendants inherit that
descriptor across environment clearing, new sessions and reparenting, so leak
checks (procfs on Linux, `libproc` on macOS) do not depend on a sample catching
short-lived parents. Process identity, sampled ancestry (macOS kernel
process/image ids), session membership and environment markers remain
additional ownership evidence. Commands that explicitly close inherited
descriptors keep only that additional evidence. The daemon is one: it keeps
only stdio and the pipe on which it tells its starter it is ready. On macOS a
descriptor gets close-on-exec only after it is made, so without this a
descriptor that another thread of the starter was making could live as long
as the daemon ([#158](https://github.com/jackgeek/climon2/issues/158)).

**Current (#121):** `climon2-measure` is test tooling, never a release
payload. `cargo xtask measure` runs it on an exact candidate archive: it
installs the archive with that archive's own installer, starts the measured
sessions through the installed `climon2` with itself (its `workload` command)
as their session command, measures the installed monitor against one
installed `c2 attach` per session on emulated host terminals, and loads
the candidate library through the shared loader only to read its embedded
requirements. It measures the installed `c2 web` too (#1430), with web views of its
own and, with `--with-browser`, in Chromium, which it drives with the page
tests' pinned Node and Playwright. The [measurement workflow](../../../.github/workflows/measure.yml)
runs it on release candidates and on manual dispatch.

**Current (#122):** `cargo xtask qualify` is release tooling, never a
release payload. `qualify run` runs the packaged tests against an exact
candidate archive and every workspace test through Cargo, reads the
measurement job's reports and the owner's records in `qualification/`, and
writes one platform's [evidence records](../../../GLOSSARY.md#testing);
`qualify verdict` judges every platform's records with the owner's
dispositions. The [Release workflow](../../../.github/workflows/release.yml)
publishes the records as workflow artifacts and as the release asset
`climon2-<version>-qualification.tar.gz`, beside the archives, install script
and `SHA256SUMS`; that asset is evidence, not something the installer reads.

**Current (#75, #85, #93, #94):** every release builds and ships the client library in
its version folder: `libclimon2_client.dylib` (universal arm64/x86_64) on macOS
and `libclimon2_client.so` on x86-64 GNU/Linux, both from one Rust cdylib
artifact of `climon2-client`. Each exports only the frozen
`climon2_client_get_interface` bootstrap and implements the bootstrap,
description and local instance lifecycle of
[native revision 1](../protocol/monitor-client/README.md), and its instances
open passive monitor connections or interactive attachments to session
daemons over [daemon wire revision 1](../protocol/daemon-client/README.md) and
relay control and display (#94). The library host fixture drives those instances
through the function table, with the test-hooks library's fault injection,
as the Library layer's instrumented host. It also serves a clearly labelled
fake daemon peer that the library under test connects to, and probes real
session daemons' hello state. On x86-64 GNU/Linux the host exports glibc's
allocation entry points, which the loaded library binds to, so it can count
the library's heap independently of the library's own allocation accounting
(#180). The `climon2-client` crate's `#[global_allocator]`, which measures
that accounting, replaces the allocator of every artifact that links the
crate: the client library, the client executable and the package's own test
binaries ([ADR 0004](../../adr/0004-crate-layout-and-dependency-direction.md)). The
Linux library links the GCC
unwinder statically, because no unwinding leaves it, so it needs only glibc's
libraries and has no soname, RPATH or RUNPATH, as the
[Linux decision](https://github.com/jackgeek/climon2/issues/125) requires for
release isolation; release checks enforce each rule. The monitor loads it
(#106), the client executable loads it for ordinary attach (#101) and kill
mode (#100), and test tooling loads it: the library host fixture, xtask's
release checks and `climon2-measure` (#121). Cargo's ordinary
`lib` targets, including `climon2-core`, `climon2-platform`,
`climon2-discovery` and `climon2-vt`, are not separately loaded dynamic
libraries; the CLI's and the monitor's hello probes for discovery come from
`climon2-discovery` linked into each executable. System and third-party libraries
and individual generated test harness names are outside this artifact inventory.

**Current (#106):** the [monitor](../../../GLOSSARY.md#sessions) loads
version-matched [client libraries](../../../GLOSSARY.md#sessions) directly into its
own process through the shared loader, one load per release on a worker
thread, sharing it for every session on that release. Each live session's
passive client has its own owner thread. Clients start eagerly, newest created
first, with bounded concurrent starts; continuous discovery adds clients for
new sessions, and background clients never take control. Native client crashes
can terminate the entire monitor. Ratatui draws the permanent top row, the
body and the [sessions drawer](../../../GLOSSARY.md#monitor-interface).

**Current (#108):** Enter acquires the selected session through its client,
which relays its control, restorations and display. The monitor parses them
into its own allocation-bounded `climon2-vt` model per session and paints the
selected one from `climon2-vt`'s read-only views, below the top row at the
session's effective geometry; it submits Ready and Resize through the client.
Session bytes never go directly to the host, and the daemon alone answers
session queries.

**Planned:** background clients relay negotiated plugin data.

**Current (#108 to #116):** the
[agreed terminal contract](../protocol/terminal-integration.md), implemented
by the monitor, selects exact ordered terminal
bytes/control/restoration through existing in-process record queues and
monitor-owned `climon2-vt` models, with read-only Rust views for Ratatui.
Monitor-mode daemon presentation uses
effective session geometry, not host/requested dimensions, including background
[promotion](../../../GLOSSARY.md#attachment-and-control); session daemons already
serialize it so. Optional core Focus is not
a plugin/artifact addition. No new dynamic library is chosen by this amendment.

The [status/activity revision](../behaviour/session-status.md) puts title detection and both
state machines and terminal-signal interpretation in
[daemon](../../../GLOSSARY.md#sessions) core, not plugins.
The client library carries core title/status reports, structured notification/
progress metadata, and explicit [viewing](../../../GLOSSARY.md#status-and-attention) information. Metadata is available
without control, not raw [OSC](../protocol/TERMS.md#osc) passthrough to host terminals. Root program status
and shell lifecycle choose explicit detection or heuristic fallback.
Plugin implementation, configuration, and interface examples are deferred; the earlier title-plugin
release prerequisite is superseded. No new plugin executable or dynamic library
is specified. The session daemon (#91, #92, #98), the client library (#95,
#98) and the monitor (#107, #114, #115) implement these mechanics; only
plugins remain deferred.

The monitor retains a `climon2-vt` model per session for disconnected terminal/
scrollback inspection and reconnects passively without automatic takeover.
Known completion stops retries. These relationships do not introduce a session
survival guarantee or a persisted archive of completed sessions.
The [agreed lifecycle](../behaviour/monitor/lifecycle.md), implemented by #116 to #118, adds exponential
passive recovery, read-only disconnected history under a tab such as
`Disconnected · Reconnecting... · read-only history`,
and coordinated concurrent shutdown. Local instance cleanup and joins precede
run-local dismissal of the row; stalled cleanup ends the whole monitor process,
never an individual thread or loaded library. Connected revoked sessions show
their take control screen, not cached history. Delete in the sessions drawer uses the existing Kill
semantics and adds confirmed termination/removal, not another runtime artifact.

The agreed [operational limits](../behaviour/monitor/operational-limits.md), implemented as
far as their status says (#119, #120), bound admission, queues, client threads/workers/descriptors and retained shared
release resources. Resource-blocked rows remain visible; history pressure
preserves a recent page. Unsafe growth/cleanup is explicit failure, not client
eviction or unloading. Allocation-aware terminal qualification reopens the
narrow unbounded-engine assumption; `climon2-vt`'s allocation-bounded `Model`
(#76), fed through one `Parser` shared per monitor (#166), provides it for
the monitor's per-session models (#108); at startup the monitor also reads
their mandatory allocation and the parser's size, to check that its limits
hold one session's model beside the parser (#167). It chooses no new executable/library or consumption arrow, and does
not sandbox trusted native code.

**Current (#100, #101, #102):** for ordinary attach and in kill mode the
client executable loads the library in its own version folder,
`<executable home>/<version>/`, through the shared loader, whatever
`current`, the working directory or search paths name, and drives one
instance through the C ABI: an interactive Open and the bridge's Input,
Resize, Acquire, Ready, Set viewing, Acknowledge and Leave for attach, or
one Kill; the library speaks
daemon wire revision 1 to the session daemon. The library instance writes
its diagnostics to a log file of its own in the session-log directory,
beside the client's,
`<climon2 home>/logs/<session-id>/library-<UTC second>-<pid>.log`, since
spec #73 places each instance's library log in its session's log. A missing,
other-release or faulty library fails before any connection. Session
daemons speak only the frozen hello and daemon wire revision 1: the
version-private post-hello protocol is retired
([#104](https://github.com/jackgeek/climon2/issues/104)), so no artifact
consumes it.

**Current (#84):** one validated loader for client libraries is part of
`climon2-platform`, not a separate artifact; the monitor (#106) and the client
executable (#100, #101) load through it. The library host and xtask's release
checks load the client library through it too, from a version folder of an
executable home. The [client library stand-in](../../../GLOSSARY.md#testing),
`crates/climon2-fixtures/stand-in/client-library.c`, is compiled by tests,
through `climon2_fixtures::stand_in`, into a test-only library, exact or with
one defect: xtask's release-check tests
load it through the same release checks as the real library, and
`climon2-platform`'s loader tests load it, as the faulty library, through the
loader. On Windows, MSVC's C compiler builds it as a DLL with the C runtime
linked statically, as the shipped library has it (#1627). The client
executable's tests put it beside the executable as the
faulty library, and, with its `RECORD_STARTUP` probe, to record the limits
the executable passes (#101). It is never shipped.

**Current (#97):** the [second-release fixture](../../../GLOSSARY.md#testing) is
three test-only artifacts of the `climon2-second-release` crate, all release
0.0.97: its library, the `cdylib` of `climon2-client`'s library source built
without test hooks, which Cargo leaves in `deps/`; its session daemon,
`climon2-second-release-daemon`, the `climon2-daemon` library behind a thin
main that serves only 0.0.97 and gives its session's command
`CLIMON2_SECOND_RELEASE_DAEMON`; and, on Unix, its installer,
`climon2-second-release-install`, the `climon2-install` library behind a thin
main that installs the release beside it as 0.0.97, or as the version its
`--as` option names (#1580, #1594). The mixed-release Library-layer tests package
both with this build's other executables as a 0.0.97 release and install it
in a sibling version folder with the fixture's installer, which runs the real
installer's library as a process of its own, so that folder's CLI
starts 0.0.97 sessions served by the fixture's daemon, and its client
executable, this build's, kills them through that folder's 0.0.97 library
(#100). One library host loads
both releases' libraries through the shared loader, and each release's
instances open passive monitor connections to their own release's daemons.
xtask's tests run the release checks on the library as 0.0.97's. The
packaged controlled-versions test runs this build's client executable from a
0.0.97 folder beside that library, so that it attaches to a 0.0.97 session
(#101), and installs that release over the live executable home with the
fixture's installer too. Every test that installs a release over a live
executable home does so through that separate process, so that no file it
installs is open for writing in the test's process while the test's other
threads fork (#1580, #1594). None is ever shipped. The developer accepted this fixture on 2026-11-15
([decision on #97](https://github.com/jackgeek/climon2/issues/97#issuecomment-6892644920); [ADR 0004](../../adr/0004-crate-layout-and-dependency-direction.md)).

**Current (#74):** every version folder ships the `climon2-monitor` executable,
on macOS and x86-64 GNU/Linux. `c2 monitor` and `c2 m` reach it through
the launcher and the current version's CLI, which
execs its own version's monitor exactly as it execs a version-matched client,
so the monitor is always the current version. That handoff between executables
of one release is not frozen. Since #106 it discovers sessions and loads their
libraries.

**Current (#490):** the `climon2-monitor` executable is built from the
monitor's terminal interface package, `climon2-monitor-tui`, which links the
[monitor library](../../../GLOSSARY.md#sessions) (`climon2-monitor`) statically
as an ordinary Rust crate. The executable, its name, its place in the version
folder and every arrow above are unchanged; no dynamic library is added
([ADR 0011](../../adr/0011-monitor-library-and-client-embedding.md)).

The agreed [embedding design](../protocol/library-embedding.md) loads
`<executable home>/<session version>/libclimon2_client.dylib` on macOS, or
`libclimon2_client.so` on x86-64 GNU/Linux, with no release fallback. It uses a versioned C interface, per-instance client threads,
release-private dependency resolution, and explicit memory ownership.
Every successfully opened library handle stays loaded until monitor exit,
including handles rejected by later validation. Such releases remain in use
until process exit; completed instance cleanup and joins do not unload them.
The monitor's loading is current (#106), as is the client executable's for attach and kill (#100, #101). Complete interface
declarations are specified in [native revision 1](../protocol/monitor-client/README.md),
with explicit startup/role, ownership, cleanup and fresh-instance recovery calls.
No new artifact or consumption arrow is added. Monitor-client communication is
agreed and implemented by the client library (#85 to #98) and the monitor
(#106 to #120).
[Daemon wire revision 1](../protocol/daemon-client/README.md) is agreed and
implemented: session daemons serve
[passive monitor connections](../../../GLOSSARY.md#attachment-and-control),
interactive [attachments](../../../GLOSSARY.md#attachment-and-control) and
standalone [Kill](../../../GLOSSARY.md#attachment-and-control) over it, with the
command's final result, and passive monitor connections that acquire or
inherit control with
[canonical presentation](../../../GLOSSARY.md#restoration-and-presentation), and
it is the only protocol they speak after hello. The client library consumes
it, as the diagram shows, and the monitor consumes it through that library
(#106).

The wire core is independent of the current private Unix socket carrier.
A [relay](../../../GLOSSARY.md#monitor-links) serves one machine's sessions to a
[hub monitor](../../../GLOSSARY.md#monitor-links) on another over a
[monitor link](../../../GLOSSARY.md#monitor-links) carried by
[TCP/IP](../protocol/TERMS.md#tcpip). The relay is an ordinary client of its
own machine's session daemons, so daemon wire revision 1 never crosses a
machine boundary
([ADR 0009](../../adr/0009-relay-terminates-daemon-wire.md)). The
[web monitor](../../../GLOSSARY.md#web-monitor) is a monitor without a
terminal interface that serves a web view to browsers over
[WebSocket](../protocol/TERMS.md#websocket), where xterm.js shows session
content. The page is compiled into the `climon2-web` executable, so it adds no
file to the version folder (#1329, below). The code that does its cryptography and its
TLS, and the list of certificate authorities it accepts when it contacts a
[push service](../../../GLOSSARY.md#web-monitor), are compiled in too, so it
takes none of them from the machine it runs on
([ADR 0024](../../adr/0024-web-monitor-links-a-closed-list-of-crates.md)).
The monitor and the web monitor are built on one monitor library, an
ordinary Rust crate linked into each, so it adds no dynamic library; the
monitor already is (#490). The
relay shares only the code that runs client library instances
([ADR 0011](../../adr/0011-monitor-library-and-client-embedding.md)). The
relay's executable and the monitor's are drawn in one version folder, as
each machine's install has both, although a hub monitor links to a relay
running on another machine, from that machine's own install.
Dashed arrows above point from consumer to provider, not in the direction
[bytes](../protocol/TERMS.md#byte) happen to flow.
No native client library is assumed inside a browser. How a browser signs in
and what it exchanges with the web monitor are agreed in
the [web view protocol](../protocol/web-view/README.md), and implemented
there as far as the list of sessions and the session a web view selects;
same-[UID](../protocol/TERMS.md#uid)/private-directory local checks do not define
them. Of the web monitor its start, its page's files, the checks on every
request, pairing, signing in and the list of sessions are built (#1325,
#1329, #1331, #1332, #1333 and #1337, below), and a web view is sent the
session its user selects (#1339), which its page draws (#1340).

**Current (#1325):** every version folder on macOS and x86-64 GNU/Linux ships
the `climon2-web` executable. `c2 web` and `c2 w` reach it through the
launcher and the current version's CLI, which execs its own version's web
monitor with the arguments it was given, as it execs the relay. Nothing else
starts it. It needs no terminal and runs in the foreground until a signal
stops it. At its start it checks every table of `config.toml`, takes the web
monitor lock of its climon2 home (`web/web.lock`) and listens on TCP at
`127.0.0.1` and `::1`, on the port `web.port` sets and on no other address. While it
runs, `web/state.json` in the home holds its process ID and when the system
created that process, its port, the public addresses it serves, when it
started and its version. The `web` folder and both files are readable by
their owner alone, and they are private to climon2: their form can change
with any version.

**Current (#1433):** the Windows version folder ships `climon2-web.exe`,
which does the same there. Windows cannot replace a process, so the launcher
and the CLI wait for it and end with its status. No other program can bind
either of its addresses at its port while it runs, and its folder and files
carry the
[private descriptor](../../adr/0025-web-monitor-windows-security.md). Ctrl+C
and Ctrl+Break stop it with 130; a console that closes, a sign-out and a
shutdown stop it with 129.

**Current (#1329):** the `climon2-web` executable holds its page: the
document, one script, one stylesheet, the terminal's font, two icons and the
web app manifest, with a compressed copy of each text file. It answers a
request for one of them from memory. Every request passes the same checks
first, and one that fails a check gets that check's fixed refusal (#1331). No file of the page is in the version folder or anywhere else
on disk, and the executable has no way to read one from there. The page is
built when the executable is: building `climon2-web` needs Bun, which the
crate's build script fetches and checks against the hashes in `pins/bun.txt`
([development](../development.md#what-you-need)). Bun is not in any release
and never runs on a user's machine. The page shows an empty terminal so far.

**Current (#1332):** while it runs, the web monitor listens on a command
socket too: a Unix domain socket, `web.sock`, in the private
[runtime directory](../../../GLOSSARY.md#sessions) of its climon2 home.
`web/state.json` names its path. Only the commands of `c2 web` connect to
it, and each end checks that the other is a process of the same user
before a byte is read. `c2 web pair` is the one command built: the same
`climon2-web` executable, run with `pair`, which shows a
[pairing code](../../../GLOSSARY.md#web-monitor) and asks its user to
approve the browser that entered it. A browser enters the code with an HTTP
request to the web monitor's own port. An approved browser's public key,
name and address are kept in `web/browsers.json` in the home, readable by
its owner alone and private to climon2 as the other files of the `web`
folder are. The web monitor holds no private key of a browser.

**Current (#1333):** a paired browser signs in on a
[WebSocket](../protocol/TERMS.md#websocket) at `/socket`, on the web
monitor's own port: the web monitor sends a challenge that is new for each
connection, and the browser answers with its public key and a signature
that only its private key can make. The web monitor reads
`web/browsers.json` for each answer, so a pairing lasts across a restart and
ends when the file no longer holds it. A connection that has not signed in
within 10 seconds is ended.

**Current (#1355):** `c2 web revoke <browser>` is the same executable run
with `revoke`. It removes the browser from `web/browsers.json` itself, and
then asks a running web monitor over the command socket to read the file
again; the web monitor closes that browser's web views before it answers. A
web view can ask for the same of any paired browser. Every change of the
file, the web monitor's own included, is made while holding
`web/browsers.lock`, an empty owner-only file, so that no two of them lose
each other's change.

**Current (#1413):** `c2 web status` is the same executable run with
`status`. It reads `web/state.json` for the command socket's path and asks
there: only a web monitor that answers, with the process ID and the start
that the file names, is running. A file that a killed web monitor left
behind therefore reads as not running. The command changes no file.

**Current (#1435):** `c2 web pair`, `status`, `list`, `edit` and `revoke` do
on Windows what they do on macOS and Linux. `c2 web revoke --all` may have to
stop a web monitor that does not answer, and Windows does not say which
process is at the other end of a socket. There the process is known by
`web/state.json`: its ID and the time the system created it. A process whose
creation time is another one is not stopped.

**Current (#1358):** `web/browsers.json` also holds when each browser was
last used: the last moment that a web view of it was connected. The web
monitor saves it when the browser connects, once an hour while it stays
and when its last web view leaves. A pairing that was not used for the
days of `web.pairing_days` is refused from then on, and the web monitor
takes it from the file.

**Current (#1370):** `web/browsers.json` also holds the session ID or
session reference of the session that each paired browser showed last, or
null. The web monitor saves it when a user of that browser selects a session
or takes control of one, and reads it when that browser's user opens the
page. It goes with the browser's entry.

**Current (#1361):** the same command, given a passkey ID, removes that
passkey from `web/passkeys.json`, and a web view can ask for the same. The
web monitor keeps no copy of that file and reads it whenever it is asked
about a passkey. Every change of it is made while holding
`web/passkeys.lock`, an empty owner-only file of its own.

**Current (#1357):** no process waits for either lock without a limit. A
command waits 5 seconds for a lock that another process holds, and a
running web monitor a tenth of a second. A process that does not have the
lock by then changes nothing in that file and reports a failure.
`c2 web revoke --all` alone removes the files whoever holds a lock.

**Current (#2565):** on Windows another program that has a file open can
refuse its replacement or removal. The web monitor and the `c2 web` commands
wait up to a second for such a program. The lock of the paired browsers is let
go of meanwhile when it is their own file that is waited for.

**Current (#1337):** the web monitor runs a whole monitor of its own, beside
any monitor in a terminal: it finds the sessions of its climon2 home, loads
the client library of each session's release from the executable home it was
started from, and dials the relays the home remembers. It therefore starts
only from a version folder. It takes control of no session. A web view that
signed in and said `hello` is told the monitor's rows and then what changes,
and each side gives the other up after 15 seconds of silence.

**Current (#1345):** the web monitor keeps the
[web view preferences](../behaviour/web-monitor/preferences.md), one set for
every web view, in `web-preferences.toml` at the root of the climon2 home. It
reads the file when it starts and replaces it when a web view changes a
choice, by the rules of the TUI monitor's saved files. A web view can change
only the listed preferences, each to a value it may have.

**Current (#499):** every version folder on macOS and x86-64 GNU/Linux ships
the `climon2-relay` executable. `c2 relay` and `c2 r` reach it through the
launcher and the current version's CLI, which execs its own version's relay
with the arguments it was given, as it execs the monitor. The relay binds its
TCP listener, shows its own screen and stops; since #502 it probes its
machine's daemons only while a hub monitor is linked, and since #503 it loads
each session's own version's client library through the shared loader to run
a client for each session stream its hub monitor opens. Each of those clients
writes its own log,
`<climon2 home>/logs/<session-id>/library-<UTC second>-<pid>-<monitor>-<generation>.log`,
where `<monitor>` is the first 8 hexadecimal digits of the monitor instance ID
of the monitor that opened the stream
([#746](https://github.com/jackgeek/climon2/issues/746)). The Windows release ships it as `climon2-relay.exe` (#548), and it runs
the same on Windows, with a firewall warning when it listens off loopback
([ADR 0013](../../adr/0013-windows-link-security.md)). Its upgrade restart is
not built on Windows yet ([#551](https://github.com/jackgeek/climon2/issues/551)).

**Current (#509):** a relay restarts itself when its installation's
`current` file names a new version. On macOS and Linux it closes its links,
gives its terminal back, and execs the launcher with `relay` and its original
arguments, so the launcher and the new version's CLI start the new version's
relay in the same process and terminal. The listening socket and the home's
relay lock stay open across the exec and the new relay takes them over, so the
port never closes. On every platform they are for the new relay alone: no
other program the old relay starts may hold the lock or a listener
([#1742](https://github.com/jackgeek/climon2/issues/1742) for macOS and Linux,
[#1763](https://github.com/jackgeek/climon2/issues/1763) for Windows). A library load or a client that does not end holds the
restart up for a limited time
([operational limits](../behaviour/monitor/operational-limits.md#the-relays-limits)),
and then ends with the exec. On Windows the old relay starts the new one and
waits for it, and the new relay takes the socket and the lock from it without
any process inheriting them
([Windows lifecycle, "Hand-offs"](../windows/lifecycle.md#hand-offs)).

**Current (#501):** `c2 monitor pair <host:port>`, or `c2 m p`, reaches the
current version's monitor executable as bare `c2 monitor` does, with the verb
and the address. That executable reads the PIN of the relay's
[link invitation](../../../GLOSSARY.md#monitor-links) and dials the relay over TCP twice: a pairing connection, then
the first monitor link, which it closes at once. Each machine's own
`links/` folder records the pairing. The relay accepts both on its
listener. On Windows the hub monitor runs the same pairing (#549).
The `links/` folder holds secrets: each end's private key and its remembered
pairings, in owner-only files. Copying a home, or its `links/` folder, copies
the keys, and the copy is the same identity as the original.

**Current (#513):** `c2 monitor list`, `edit`, `disconnect`, `reconnect` and
`forget` reach the same executable the same way. None of them dials: each
reads or changes the hub monitor's `links/relays.json` and returns, and every
process that changes that file holds the lock on `links/relays.lock` while it
does. The same holds on Windows (#549).

**Current (#709):** no monitor holds a home's links. Every monitor of a
climon2 home dials every relay `links/relays.json` remembers, with the home's
pairing, and reads that file again every quarter of a second for changes
that the commands and the other monitors make. `links/monitor.lock` is
retired: nothing makes, locks or reads it, and one left by an earlier build
is ignored. Nothing writes or reads `links/links-status.json` either, and
one left behind is ignored.

**Current (#787 to #791):** each monitor has one store reader. It reads
`links/relays.json` every 250 milliseconds and at once after its own writes,
and publishes each look as a whole snapshot that the monitor's link threads
read, so no link thread reads the store itself. A record has a `reconnects`
counter, which only a reconnect, by command or by the links dialog, raises
under the store's lock; a record written before it existed reads as zero. A
link thread writes a relay's `last_linked_at` only when its snapshot's value
is over a minute old or absent. A key or pairing file that exists has one of
three outcomes: read, damaged (opened and found wrong), or unreadable (the
open or read failed). A failed look keeps the last good snapshot. On Windows
a failed open, read or replace is retried for one second first.

**Current (#792):** each running monitor writes what each relay's link
thread last reported to an owner-only file of its own,
`links/status/<name>.json`, and holds the lock on `links/status/<name>.lock`
for as long as it runs. `<name>` is all 32 hexadecimal digits of the monitor
instance ID, so a status file matches the relay's log line for that monitor.
The `links/status/` folder is owner-only too. The monitor rewrites its file
on every change and otherwise every 5 seconds, so the file's modification
time says the monitor still answers. The operating system lets a lock go
when its holder ends, however it ends, so a file whose lock is free is
stale: a starting monitor deletes the stale files it finds, and a monitor
that exits cleanly removes its own file, then its lock. A monitor that
can't write its file runs on and tries again at every beat.

**Current (#793):** `c2 monitor list` reads `links/relays.json` and every
status file whose monitor runs, and gives one row per running monitor per
relay. It tests each lock with a shared try-lock, which no monitor can take
meanwhile and any number of `list` runs share, so it never takes a
monitor's lock and two runs never take each other for a monitor. It makes,
changes and deletes nothing in `links/status/`.

**Current (#503):** a hub monitor opens one session stream over the monitor
link for each remote session it starts a client for, and drives that session
through it as it drives a local one through its own client library. The relay
runs one client instance of the session's own version for each stream, on its
own machine, so the hub monitor loads none of the relay's releases.

`c2 exec --detached` returns after daemon-confirmed creation without
starting an interactive client: the CLI starts the daemon, passing the kept
policy as a private startup argument, and never execs the client. A
[kept session](../../../GLOSSARY.md#sessions) keeps its explicit zero-client
survival policy throughout its lifetime, including after later clients
unexpectedly leave; command completion or existing CLI Kill ends it. The
[lifecycle decision](../behaviour/monitor/lifecycle.md) agrees this narrow exception, not
universal persistence or a new executable/library. It is implemented and adds no
artifact or relationship; only the CLI's labels above name it.

The planned relationships are indexed by
[Chart the interactive monitor specification](https://github.com/jackgeek/climon2/issues/57);
the hosting and control decision lives in
[Define monitor client ownership and control](https://github.com/jackgeek/climon2/issues/58).
The diagram is a relationship index, not a second interface specification.
