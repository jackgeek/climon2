# Workspace crate consumption

Two diagrams cover every climon2 workspace crate, including test tooling and
`xtask`, but exclude third-party crates. A third shows the dependencies that
are planned and not yet built. Arrows run from consumer to consumed
crate. Solid arrows are normal Cargo dependencies; dotted arrows labelled
`dev` are dev-dependencies used by tests. Runtime execution and communication
are shown separately in the [artifact diagram](runtime-artifacts.md).

## Shipped crates

Only the crates that ship, and the normal dependencies between them.

```mermaid
flowchart TB
    launcher["climon2-launcher"]
    cli["climon2-cli"]
    discovery["climon2-discovery"]
    client["climon2-client"]
    daemon["climon2-daemon"]
    install["climon2-install"]
    tui["climon2-monitor-tui"]
    look["climon2-tui-look"]
    monitor["climon2-monitor"]
    embed["climon2-embed"]
    relay["climon2-relay"]
    web["climon2-web"]
    platform["climon2-platform"]
    core["climon2-core"]
    config["climon2-config"]
    vt["climon2-vt"]
    link["climon2-link"]

    cli --> core
    cli --> config
    cli --> discovery
    cli --> platform
    discovery --> core
    discovery --> platform
    client --> core
    client --> platform
    daemon --> core
    daemon --> platform
    daemon --> vt
    install --> core
    embed --> core
    embed --> platform
    monitor --> config
    monitor --> core
    monitor --> discovery
    monitor --> embed
    monitor --> link
    monitor --> platform
    monitor --> vt
    relay --> core
    relay --> discovery
    relay --> embed
    relay --> link
    relay --> platform
    tui --> core
    tui --> monitor
    tui --> platform
    web --> config
    web --> core
    web --> monitor
    web --> platform
    tui --> look
    look --> core
    platform --> core
    config --> core
    config --> vt
```

| Crate | Purpose |
| --- | --- |
| `climon2-launcher` | The `c2` executable, the command users type. It reads the install home's `current` version and hands off to that version's `climon2-cli`. |
| `climon2-cli` | The `climon2-cli` executable behind every `c2` command: `exec`, `attach`, `kill`, `list` and `monitor`. It orchestrates startup and talks to other executables only through their contracts. |
| `climon2-client` | The version-matched, byte-transparent terminal [client](../../../GLOSSARY.md#sessions) that connects a terminal to one session daemon ([ADR 0001](../../adr/0001-version-matched-client-and-frozen-hello.md)), and the client library the monitor loads for each session. |
| `climon2-daemon` | The session daemon: it owns one session's PTY and output pump, so clients never own terminal handles. |
| `climon2-install` | The installer: it places a release into a climon2 executable home, atomically on macOS and Linux; on Windows it also adds that home to the user's `PATH`. |
| `climon2-platform` | The shared platform seams of [ADR 0003](../../adr/0003-platform-and-shell-seams.md): connections, processes, PTYs, terminals, the runtime directory and logging. |
| `climon2-core` | Platform-neutral session contracts, such as identity, configuration, the hello, metadata and exit status. It parses and applies policy, never performs platform I/O. |
| `climon2-config` | The checks of `config.toml` that need more than `climon2-core`: the monitor's limits must hold one session's terminal model, and a web monitor's one web view beside it, so it reads the model's sizes from `climon2-vt`. The monitor library checks its configuration through it, and so does `c2 config`, which keeps the CLI off the monitor library. |
| `climon2-vt` | The virtual terminal of the session daemon and of the monitor library's per-session models: a pure, platform-neutral adapter around upstream Alacritty that keeps every engine type private. |
| `climon2-discovery` | Session discovery shared by the CLI, which runs whole passes, and the [monitor](../../../GLOSSARY.md#sessions) and the relay, which run incremental, bounded passes. |
| `climon2-monitor-tui` | The monitor's terminal interface, with the `climon2-monitor` binary that `c2 monitor` starts: it owns the host terminal, decodes its input into the monitor library's actions and paints what the library offers with Ratatui. |
| `climon2-tui-look` | The TUI look: how climon2's own boxes, buttons, highlighted rows, titles and theme colours are drawn into a Ratatui buffer. It never touches a terminal: the terminal interface hands it the settings and the colours the host terminal reported. |
| `climon2-monitor` | The [monitor library](../../../GLOSSARY.md#sessions): a whole monitor with no interface of its own, which tracks every live session and decides what each action does. One consumer thread steps it; the terminal interface is its one consumer today. |
| `climon2-embed` | [Client embedding](../../../GLOSSARY.md#sessions): loading a release's client library and running one client instance for one session. The monitor uses it for local sessions, and the relay for each session stream. |
| `climon2-relay` | The [relay](../../../GLOSSARY.md#monitor-links) that `c2 relay` runs on macOS, Linux and Windows (#548), with a terminal interface of its own. It binds its listener, mints link invitations, pairs with hub monitors, accepts their links and, while linked, advertises its home's sessions and runs a client for each session stream its hub monitor opens. It never depends on the monitor library. |
| `climon2-web` | The [web monitor](../../../GLOSSARY.md#web-monitor) that `c2 web` runs on macOS, Linux and Windows. So far it checks `config.toml`, listens on the machine's loopback addresses, lets one run in a climon2 home at a time and serves its page, which draws the session its user selects; it checks every request and refuses what fails a check, pairs a browser that `c2 web pair`, the same binary, approves ([#1332](https://github.com/jackgeek/climon2/issues/1332)), lets a paired browser sign in on its WebSocket ([#1333](https://github.com/jackgeek/climon2/issues/1333)), tells it what the monitor library lists ([#1337](https://github.com/jackgeek/climon2/issues/1337)), and sends a web view the session its user selects ([#1339](https://github.com/jackgeek/climon2/issues/1339)). The crate holds the page's sources, and its build script builds them with Bun and compiles the result in ([#1329](https://github.com/jackgeek/climon2/issues/1329)). It checks the monitor's part of `config.toml` through `climon2-config`. |
| `climon2-link` | The link code of [monitor links](../../../GLOSSARY.md#monitor-links): what a hub monitor and a relay say to each other over a plain byte stream. It performs no input or output and takes the time and its randomness from its caller. It holds the opening exchange, the pinned-key handshake, framing and pairing, which the monitor library and the relay run over their TCP connections. |

## Planned dependencies

Only the dependencies that [ADR 0011](../../adr/0011-monitor-library-and-client-embedding.md)
plans between crates that exist today. The edge does not exist yet, so its
arrow is dashed. Every crate here is described under the first diagram,
which also holds the edges that exist.

```mermaid
flowchart TB
    link["climon2-link (exists)"]
    core["climon2-core (exists)"]

    link -.-> core
```

| Crate | Purpose |
| --- | --- |
| `climon2-link`, `climon2-core` | Exist today; described under the first diagram. |

The plan keeps Ratatui in `climon2-monitor-tui`, `climon2-tui-look` and
`climon2-relay` only, and
keeps `climon2-vt` to the session daemon and the monitor library, which
re-exports its read-only views; both hold for the crates built so far.
`climon2-web` does not depend on `climon2-vt`, Ratatui or `climon2-relay`,
and the architecture guard refuses each of those edges. It will forward
terminal bytes for the browser to interpret and keep no model of its own
([ADR 0012](../../adr/0012-browser-as-disposable-renderer.md)).

Building `climon2-web` needs Bun: a JavaScript runtime, package manager and
bundler in one program, which builds the page
([ADR 0021](../../adr/0021-web-view-runs-only-its-own-code-and-xterm-js.md)).
The crate's build script fetches the one release that `pins/bun.txt` names
and runs no Bun whose hash differs from the one pinned there. Bun installs
the page's three packages, xterm.js and its fit and unicode11 addons, at the
versions and hashes the crate locks. No crate depends on Bun or on those packages, so
neither is in the diagrams. [Development](../development.md#what-you-need)
says what the build needs from the machine.
Its browser tests, in `crates/climon2-e2e/browser`, run on Node and
Playwright, which no crate depends on and no release holds
([page tests](../development.md#page-tests)).

`climon2-web` may depend only on the third-party crates that
[ADR 0024](../../adr/0024-web-monitor-links-a-closed-list-of-crates.md)
records, and the architecture guard (`xtask/tests/architecture.rs`) holds
the list. Its own signatures and encryption will be done by RustCrypto's
crates, which are Rust. Its HTTPS client brings AWS-LC, a cryptography
library written in C and assembly that does TLS alone, so building
`climon2-web` will also need a C compiler.

## Development and test-only crates

Every edge that starts or ends at a development or test-only crate. Shipped
crates appear only where such an edge touches them; the edges between them are
in the diagram above and are not repeated here.

```mermaid
flowchart TB
    subgraph development["Development and test-only crates"]
        test_term["climon2-test-term"]
        test_net["climon2-test-net"]
        transport["climon2-transport-stand-in"]
        test_home["climon2-test-home"]
        link_peers["climon2-link-peers"]
        e2e["climon2-e2e"]
        fixtures["climon2-fixtures"]
        xtask["xtask"]
        second["climon2-second-release"]
        measure["climon2-measure"]
    end

    subgraph shipped["Shipped crates (edges between them above)"]
        cli["climon2-cli"]
        discovery["climon2-discovery"]
        client["climon2-client"]
        daemon["climon2-daemon"]
        install["climon2-install"]
        tui["climon2-monitor-tui"]
        monitor["climon2-monitor"]
        vt["climon2-vt"]
        embed["climon2-embed"]
        relay["climon2-relay"]
        web["climon2-web"]
        link["climon2-link"]
        platform["climon2-platform"]
        core["climon2-core"]
    end

    cli -.->|"dev"| test_term
    discovery -.->|"dev"| test_term
    client -.->|"dev"| test_term
    daemon -.->|"dev"| test_term
    test_term --> cli
    test_term --> client
    test_term --> core
    test_term --> daemon
    test_term --> install
    test_term --> tui
    test_term --> platform
    test_term --> relay
    test_term -->|"Unix"| web
    relay -.->|"dev, Unix"| test_term
    web -.->|"dev, Unix"| test_term
    test_term --> test_net
    test_term --> vt
    test_term --> test_home
    test_home --> core
    test_home --> platform
    monitor -.->|"dev"| test_home
    relay -.->|"dev"| test_home
    web -.->|"dev"| test_home
    monitor -.->|"dev"| test_net
    relay -.->|"dev"| test_net
    platform -.->|"dev"| test_net
    cli -.->|"dev, Windows"| test_net
    tui -.->|"dev"| test_net
    transport -.->|"dev"| test_term
    e2e -.->|"dev"| transport
    link_peers --> core
    link_peers --> embed
    link_peers --> link
    link_peers --> platform
    link_peers --> test_term
    cli -.->|"dev: the relay's Windows tests' stand-in hub monitor"| link_peers
    e2e -.->|"dev"| link_peers
    e2e -.->|"dev"| core
    e2e -.->|"dev"| embed
    e2e -.->|"dev"| fixtures
    e2e -.->|"dev"| install
    e2e -.->|"dev"| link
    e2e -.->|"dev"| test_term
    e2e -.->|"dev: the library's restoration on demand"| monitor
    e2e -.->|"dev"| vt
    fixtures --> core
    fixtures --> platform
    fixtures -.->|"dev"| test_term
    platform -.->|"dev"| fixtures
    platform -.->|"dev, Windows"| test_term
    client -.->|"dev, Unix"| fixtures
    embed -.->|"dev, Unix"| fixtures
    xtask --> core
    xtask -->|"Unix"| install
    xtask -.->|"dev, Windows"| install
    xtask -->|"Windows"| test_term
    xtask --> platform
    xtask -.->|"dev, Unix"| platform
    xtask -.->|"dev, Unix"| fixtures
    xtask -.->|"dev"| second
    e2e -.->|"dev"| second
    second --> core
    second --> daemon
    second --> install
    second --> platform
    measure --> core
    measure --> platform
    measure --> test_term
```

| Crate | Purpose |
| --- | --- |
| `climon2-test-term` | The real-terminal test harness. It runs shipped executables in isolated real terminals at the process boundary and proves which processes the test owns. It also holds the Web harness, which runs the web monitor in a test home with no terminal, lists what it listens on and sends it requests, and the blanket checks that end every scenario of the monitor links and of the web monitor. |
| `climon2-test-net` | Network stand-ins for tests: a loopback address that refuses every dial, held so no other test's listener can take it, and a port of a test's own, on which to check that a listener has closed. It also holds the readers that find the monitor's header, small sessions drawer and toasts in a screen's text, which the interface's own tests, the packaged suites and the measurement harness share. It depends on no workspace crate, so the monitor library's and its terminal interface's tests can use it, though `climon2-test-term` depends on them. |
| `climon2-test-home` | Temporary climon2 homes for tests, whose runtime directories, which the product keeps outside the home, are removed with them. `climon2-test-term` depends on the monitor, the relay and the web monitor, so their own tests use this crate directly. |
| `climon2-transport-stand-in` | The [transport stand-in](../../../GLOSSARY.md#testing): a local HTTPS front that gives a web monitor a public address, with a certificate that exists only in the test that opened it. It is the one crate that links a TLS library, and it depends on no workspace crate. |
| `climon2-link-peers` | The [link peer stand-in](../../../GLOSSARY.md#testing), a stand-in hub monitor, a hostile relay and the [on-path proxy](../../../GLOSSARY.md#testing), which speak or carry the monitor link's bytes on loopback on every platform. |
| `climon2-e2e` | Packaged acceptance: it builds and installs a release with the real installer, then drives it in a real terminal. |
| `climon2-fixtures` | Stand-in executables for tests: a terminal program, a full-screen TUI, a CLI, a session daemon, the library host and the client library stand-in; it also tells tests where Cargo leaves the second-release fixture. |
| `climon2-second-release` | The test-only [second-release fixture](../../../GLOSSARY.md#testing): a client library, session daemon and installer built as another release, for cross-release tests. |
| `climon2-measure` | The PERF-01 measurement harness that `cargo xtask measure` runs against an installed candidate archive. |
| `xtask` | Developer automation run as `cargo xtask`: the test and quality gates, mutation and coverage checks, release checks, distribution builds, local installs, the PERF-01 measurement run and release qualification. |

The shipped crates in this diagram are described under the first diagram.

`climon2-link-peers` builds on every platform, as `climon2-e2e` does not (on Windows only the
web monitor's four test files of it build, #1433), so
the Unix end-to-end suites and the Windows Pair suites drive monitor links
with the same peers (#549, #550). It consumes the link code, `core` for the
native codes a hostile relay's clients answer with, `platform` for the
operating system's generator, and `climon2-test-term` for the blanket checks.
No shipped crate's library depends on it, and none reaches the link code
through it: the CLI's tests use it, not the link code itself.

`climon2-transport-stand-in` is a crate of its own so that only the suites
that reach a web monitor through a transport build its TLS library. The web
monitor serves plain HTTP on loopback and serves no TLS
([ADR 0017](../../adr/0017-web-monitor-serves-plain-http-on-loopback.md)),
and no shipped crate may depend on the stand-in.

The launcher has no workspace crate dependencies. Cycles through
`climon2-test-term` are test-only: CLI, discovery, [client](../../../GLOSSARY.md#sessions)
and daemon tests consume the harness, which consumes their libraries and other
runtime libraries. It consumes `core` directly for the frozen framing of its
raw-socket hello peer.
Linux support adds platform files inside `climon2-platform` (ADR 0003), not another
workspace crate or runtime dependency edge. The third-party `portable-pty`,
which opens the Unix terminal pair a session's command runs on, is a Unix-only
dependency of `climon2-platform` alone (#1659): the daemon reaches the
terminal only through that crate's `pty` seam. Test crates use it too, to
open terminals of their own. The test harness consumes those
same Unix seams on Linux and macOS; Linux's ownership exec adapter is a
test-only executable of the existing harness crate. On Windows the harness
builds with `core`, the CLI and `platform`, which names the console a test's
command is hosted on (#681): its edges to the client, daemon, installer,
monitor terminal interface and relay are Unix-only. Its
Windows host (#320) is described in
[Windows host and shell qualification](../windows/qualification.md#host-models).
On Windows, `platform`'s tests consume the harness too, to host commands in
its pinned ConPTY (#317).

**Current (#490):** the [monitor](../../../GLOSSARY.md#sessions) is two shipped
crates, as [ADR 0011](../../adr/0011-monitor-library-and-client-embedding.md)
decides. `climon2-monitor` is the monitor library, with no binary. It consumes
`core`, `discovery` (#106), `embed` (#489), `platform` and `vt` (the only
exception to
[ADR 0004](../../adr/0004-crate-layout-and-dependency-direction.md)'s
daemon-only `climon2-vt` rule: the release baseline, and since #108 each
session's model and its read-only views, which it re-exports). Its
third-party dependencies are limited by the architecture guard to
`fuzzy-matcher`, `time`, `toml_edit` (to read and change the files the monitor
saves, #853, #974), `tracing` and `unicode-width`, so it links no terminal,
HTTP or WebSocket crate.
`climon2-monitor-tui` is the terminal interface and owns the `climon2-monitor`
binary. It consumes `core`, `platform`, the monitor library and, since #2333,
`climon2-tui-look`, and only its
tests also consume `vt`, to build the terminal models they show; that `dev`
edge joins two shipped crates, so no diagram draws it. Neither crate consumes
the CLI, client or daemon crates. `climon2-test-term` consumes the terminal
interface only to unify `test-hooks`, which it passes on to the library, into
the test build. Ratatui (with `ratatui-core`, enabled for underline colours)
is a dependency of the terminal interface, of `climon2-tui-look` and, since
#499, of `climon2-relay`; third-party crates are
deliberately excluded from these workspace-only diagrams. Before #490 the
monitor was one crate, `climon2-monitor`, with both the library and the
binary (#74).

**Current (#489):** [client embedding](../../../GLOSSARY.md#sessions) is its
own shipped crate, `climon2-embed`, the first of the crates
[ADR 0011](../../adr/0011-monitor-library-and-client-embedding.md) plans. It
holds what the monitor used to hold itself to run one client library instance:
the shared loader's use, the owner thread, requests and deliveries, the input
stream, backlog and stall accounting and admission's arithmetic. It consumes
only `core` and `platform`, and the monitor consumes it. Its tests consume
`climon2-fixtures` on Unix for the client library stand-in. Its only
third-party dependency is `tracing`: the architecture guard rejects any other,
so it links no terminal, HTTP or WebSocket crate. The monitor's behaviour is
unchanged.

**Current (#499):** the [relay](../../../GLOSSARY.md#monitor-links) is its own
shipped crate, `climon2-relay`, with a library and the `climon2-relay` binary.
It consumes `core`, `platform`, `climon2-link` (#501) and
`climon2-discovery` (#502), which finds the sessions it advertises while a
link is established; the architecture guard rejects any other workspace edge,
including one to `climon2-monitor`
([ADR 0011](../../adr/0011-monitor-library-and-client-embedding.md), rule 2)
and to `climon2-vt` (rule 4). Since #503 it also consumes `climon2-embed`, to
load each session's release and run a client instance for each session
stream. Its
real-terminal tests consume `climon2-test-term` on Unix, and the harness
consumes it only to unify `test-hooks` into the test build. Ratatui is a
dependency of this crate as well as of the monitor's terminal interface and
`climon2-tui-look`.

**Current (#2333):** `climon2-tui-look` holds the drawing code that was the
terminal interface's: the theme, the colour on and off rule, the boxes, the
backdrop, the buttons, the highlight and the titles. It consumes `core` alone.
The architecture guard rejects any other workspace edge, any third-party crate
but Ratatui and `unicode-width`, and any use of the process's terminal, so
that another terminal interface can use the look without the monitor library
or the link code. The state a status label shows and the cutting of text to
its cells, which the monitor library also uses, moved to `core` with it.

**Current (#1325):** `climon2-web` exists, with the `climon2-web` binary
that `c2 web` starts. It consumes `climon2-core` for the command's arguments,
the home's layout and the read of `config.toml`, `climon2-platform` for the
home, its lock, private files, signals, the loopback listener and, for
pairing (#1332), the command socket, its peer check, the terminal of
`c2 web pair` and random bytes, and
`climon2-config` for the check that the monitor's limits hold one session
and one web view.
The architecture guard allows it those three and the monitor library, and
rejects any other workspace edge: to `climon2-vt` and to `climon2-relay`,
in its tests too, and to any other program. No crate depends on it. Its
third-party crates so far are `httparse`, which reads a request's first line
and headers, `serde` and `serde_json` for JSON, `tracing` for its log and,
for pairing (#1332), `p256`, `sha2` and `base64`, and `tungstenite` for
the socket a browser signs in on (#1333), and `ureq` for the HTTPS request
that carries a notification (#1418), all from the list of
[ADR 0024](../../adr/0024-web-monitor-links-a-closed-list-of-crates.md); the
guard rejects any crate outside that list, Ratatui among them. Its
tests consume `climon2-test-term` for the give-up limit, the emulated
terminal and, on Unix, the Web harness and the browser stand-in. The harness
consumes it on Unix only to unify `test-hooks` into the test build, where
the feature marks the executable as a test build and compiles in the clock
a test moves and, through `climon2-platform`, the peer check's hook.

**Current (#1337):** `climon2-web` consumes `climon2-monitor`, as the
monitor's terminal interface does: one thread of its own owns the monitor
library, and one module of the crate names it.

**Current (#1329):** `climon2-web` holds the page: its sources are in the
crate's `page` folder, and the crate's build script builds them and writes
the table of built files that the crate includes. Nothing built is in the
repository. The build script uses `sha2`, from ADR 0024's list, to check the
pinned Bun and nothing else; the guard counts a build dependency as it counts
any other. The tests of the packaged page consume `brotli-decompressor` and
`flate2` from `climon2-e2e`, to decode what the web monitor serves with
decoders its build does not use.

**Current (#492, #495):** `climon2-link` exists, and depends on no
workspace crate. The workspace test that reads `cargo metadata` holds it
to an allowlist of dependencies, which holds only the third-party
cryptography of pairing today, and scans its sources so that it can
never gain a platform dependency, a per-platform condition, a clock or
randomness of its own
([crate README](../../../crates/climon2-link/README.md)). Its planned edge
to `core` is under [Planned dependencies](#planned-dependencies).

**Current (#501):** the monitor library and the relay each consume
`climon2-link`, the only two crates the architecture guard lets depend on
it: the library holds the hub monitor's side of pairing, which
`c2 monitor pair` runs, and of the links that bring each relay's
advertised sessions into its rows (#502), and the relay holds its own side. The terminal
interface and the CLI reach the link code only through them. The test-only
`climon2-e2e` consumes it as a dev-dependency for the
[link peer stand-in](../../../GLOSSARY.md#testing), which speaks the link's
bytes itself. It also consumes `climon2-embed` as a dev-dependency, for the
monitor Open families the content capture asks for as a hub monitor does
(#518), and to run an instance that yields and retakes a real session
(#1309).

**Current (#75):** the [client library](../../../GLOSSARY.md#sessions)'s `cdylib`,
`libclimon2_client.dylib` on macOS and `libclimon2_client.so` on Linux, is an
artifact of `climon2-client`, not another crate. The `#[repr(C)]` declarations
of its native interface live in `climon2-core`, so the client library, the
client executable and the monitor can share them without new edges; today the
library, the client executable (#100, #101), the monitor (#106), the library
host fixture and xtask's release checks consume them.

**Current (#77):** `climon2-discovery` holds the session discovery that
[Define monitor startup and session discovery](https://github.com/jackgeek/climon2/issues/59)
shares between the CLI and the monitor. It consumes only `core` and
`platform`; the CLI runs whole passes, and the monitor (#106) runs incremental,
bounded passes continuously.

**Current (#84):** the one validated loader for client libraries lives in
`climon2-platform`, as [ADR 0004](../../adr/0004-crate-layout-and-dependency-direction.md)
records. The monitor (#106), the library-host fixture, xtask release checks
and the client executable, for attach and kill (#100, #101), use it. Test-only
loader fixtures consume the platform crate as dev-dependencies, and the
client's tests consume `climon2-fixtures` for the client library stand-in.

**Current (#155):** the CLI, the client executable and the monitor share
their start-up and failure rules instead of copying them; no edge changes.
They return `climon2-core`'s `failure::Failure` and find the climon2 home and
their install layout through `climon2-platform`'s `home` module.

**Current (#97):** `climon2-second-release` is the test-only
[second-release fixture](../../../GLOSSARY.md#testing). Its library compiles
`climon2-client`'s library source as a package of its own version, so it
consumes what that source consumes, `core` and `platform`, and not
`climon2-client` itself. Its daemon binary runs the `climon2-daemon` library
behind a thin main with that version compiled in, and its installer binary,
on Unix only, runs the `climon2-install` library behind a thin main that
installs the release beside it as that version, or as the version its
`--as` option names (#1580, #1594). `climon2-e2e` and `xtask`
consume the package as dev-dependencies only so that Cargo builds its
`cdylib`; no code links it. Their tests find both artifacts through
`climon2-fixtures`' `second_release` module, a dev-dependency of each. The
developer accepted this package on 2026-11-15 ([decision on #97](https://github.com/jackgeek/climon2/issues/97#issuecomment-6892644920); [ADR 0004](../../adr/0004-crate-layout-and-dependency-direction.md)).

**Current (#1264):** `xtask` gains a `dev` edge to `platform`, on Unix only, to
build the `test-hooks` feature into it: the tests of the gate's runner include
the harness's `give_up.rs` as a file, and that names two of the feature's
variables. On Unix, the `xtask` that `cargo xtask` runs never has the feature: its
normal edge to `platform` does not turn it on.

**Current (#319):** `xtask` consumes `core` and `platform` on every platform.
Its edge to `install` and its `dev` edge to `climon2-fixtures`, whose
stand-ins are Unix programs, are Unix-only: the release checks and installs
need the Unix installer. Its edge to `climon2-test-term` is Windows-only:
Windows `cargo xtask dist` takes the pinned ConPTY files from the harness,
which fetches and verifies them for its own Windows host, so one piece of
code reads the pin. On Windows that edge brings no product crates, because
the harness builds there with `core` alone. From #314 until #319, `xtask`
built on Windows without any workspace crate, for the source check and the
Windows [quality gate](../windows/quality.md) only.

**Current (#329):** `climon2-install` builds on Windows, still consuming only
`core`; its Windows installer is a body of its own in the crate, not another
crate or edge. `xtask` gains a Windows-only `dev` edge to `install`: the
Windows dist's tests check that the zip's version folder holds exactly the
files the installer installs, so the two lists cannot drift apart. Its normal
edge to `install` stays Unix-only, because only the Unix release checks and
installs link the installer; Windows `cargo xtask dist` builds it with Cargo.

**Current (#316):** `climon2-cli`'s edge to `discovery` and its `dev` edge to
`climon2-test-term` hold on every platform; until #316 they were Unix-only.
On Windows the CLI answers help, version and usage errors and runs `list`,
whose discovery now builds there; every other subcommand fails until its
Windows seams exist. Its list tests drive the CLI in the harness's Windows
host. The launcher still has no dependencies on Windows: it declares the few
Windows calls it makes itself.

**Current (#318):** `climon2-client` builds on Windows, with its edges to
`core` and `platform` and its `dev` edge to `climon2-test-term`: its library
is `climon2_client.dll`, and its executable runs kill mode there. Its `dev`
edge to `climon2-fixtures`, whose stand-ins are Unix programs, is Unix-only,
as `platform`'s already was. The Windows loader, notifier and native path
encoding are bodies inside `climon2-platform`'s seams, not another crate or
edge.

**Current (#321):** the edges are unchanged. On Windows the CLI also runs
`exec` and `attach`, and the client attaches; its console handling, the
Windows wait and the CLI's spawn-and-wait hand-off are bodies inside
`climon2-platform`'s seams. The CLI's Windows smoke test drives the packaged
product in the harness's Windows host through its existing `dev` edge to
`climon2-test-term`.

**Current (#488, hook clock):** no edge between two crates changes.
`climon2-platform` gains a `test-hooks` feature, which the monitor library's
and the relay's `test-hooks` features turn on: it compiles the hook clock
that both read in a test build (`hook_clock.rs`), and release builds never
enable it. `climon2-platform` and `climon2-monitor-tui` each gain a `dev` edge
to themselves, which no diagram shows, as `climon2-cli` and `climon2-relay`
have: the platform's builds the hook clock for its own tests, and the
terminal interface's, on Windows only, builds `test-hooks` into the
`climon2-monitor` binary that `cargo test -p climon2-monitor-tui` leaves for
the CLI's Windows tests, whose loss scenarios move the links' clock.

**Current (#327):** the edges are unchanged. `climon2-monitor` builds on
Windows with its existing edges: its host input, notification waits, native
paths, preference file and fail-stop exit go through `climon2-platform`'s
seams, whose Windows bodies hold the Windows code. The CLI's Windows monitor
tests drive the packaged product through its existing `dev` edge to
`climon2-test-term`, whose Windows host gains the VS Code model.

**Current (#323):** the harness's edge to the CLI now holds on Windows too, so
the CLI's Windows tests build it with `test-hooks`, as Unix tests do: they hold
`exec` before it starts the client. With it, the CLI's own `dev` edge to itself from #322 is
no longer needed, but it is harmless and stays. No other edge changes. The client's
full-width exit status on Windows is a body inside `climon2-platform`'s
process seam.

**Current (#322):** `climon2-cli` has a Windows-only `dev` edge to itself,
which no diagram shows because it neither leaves a shipped crate nor touches a
development one. It exists only to build the CLI's `test-hooks` feature into
the CLI that its own Windows tests run, as `climon2-test-term` does on Unix,
where the harness consumes the CLI; on Windows the harness did not until
#323. Command
resolution and batch-file quoting are a body inside `climon2-platform`'s seams
that the CLI and the daemon already consume, not another crate or edge.

**Current (#121):** `climon2-measure` is the test-only PERF-01 measurement
harness that `cargo xtask measure` runs (by Cargo, not as a dependency, so
`xtask` gains no edge). It consumes `core` for session metadata,
`platform`'s shared loader to read the candidate library's embedded
requirements, and `climon2-test-term`'s emulated host terminals and browser
stand-in; it measures
an installed candidate archive's executables and never links them.

**Current (#106):** the monitor loads version-matched client libraries
in-process through the shared loader, with one owner thread per
[live session](../../../GLOSSARY.md#sessions)'s passive client. Dynamic loading is
shown in the artifact diagram, not as a Cargo dependency.

The [status/activity revision](../behaviour/session-status.md) also requires the monitor
to keep one `climon2-vt` terminal model per session across uncertain
disconnections, through its existing `vt` edge, which it does (#108, #116).
Daemon-core title detection and
activity/[attention](../../../GLOSSARY.md#status-and-attention) machines, terminal-signal interpretation, and structured
notification/progress relay do not require a plugin crate; plugin
implementation is deferred. The agreed detection modes and fallback policy
do not assign another workspace crate or change the current dependency edges.
The [agreed terminal contract](../protocol/terminal-integration.md) has the monitor
paint read-only Rust cell, cursor, mode and history views of these models, which
`climon2-vt` provides (#83) without exposing engine types; the monitor paints
from them (#108), and also uses the crate for the documented
normal-shell baseline and, at startup, the `Model`'s mandatory allocation, to
check that its limits hold one session's terminal model (#167).
Exact-release libraries carry terminal bytes, not a native cross-release cell
schema; the monitor parses at effective daemon geometry and paints locally.
Canonical monitor presentation and optional core Focus introduce no new crate.

The platform-neutral encoder and validator for
[daemon wire revision 1](../protocol/daemon-client/README.md) lives in
`climon2-core`, which the daemon and client already consume, so it adds no
crate or edge. Beside it, core's `protocol` module now holds only the frozen
hello; retiring the version-private post-hello message set
([#104](https://github.com/jackgeek/climon2/issues/104)) removed no crate or
edge either. Relays and browsers do not
consume the revision: a relay is an ordinary client of its own machine's
daemons, and a browser talks only to a web monitor. What is planned for the
web monitor's crate is under [Planned dependencies](#planned-dependencies). The wire
specification does not implement these relationships or a native library in a
browser. All current workspace crates above remain unchanged.

The [agreed lifecycle](../behaviour/monitor/lifecycle.md) specifies
concurrent per-instance shutdown/joins (implemented by #118) and exponential
passive recovery (implemented by #116). The sessions drawer's
Delete reuses Kill and dismisses a row/cache only after definitive termination
and local cleanup (implemented by #117). Implemented kept-session creation changes only an explicitly
kept session's zero-client lifetime. Its policy type lives in
`climon2-core`, which the CLI and daemon already consume; it does not select
another crate or alter a current Cargo edge. No new crate or consumption arrow
is introduced here.

The agreed [operational limits](../behaviour/monitor/operational-limits.md), implemented
as far as their status says (#119, #120), require allocation-aware terminal/parser updates and bounded discovery/queues/
thread resources. Monitor reuse of `climon2-vt` must qualify its combining and
auxiliary allocations; the narrow unchanged-engine/infallible-interface
assumptions are reopened, not silently treated as bounded. `climon2-vt`'s
allocation-bounded `Model` (#76, ADR 0007), with one `Parser` shared per
monitor (#166), qualifies them on the unchanged engine; the monitor keeps one
per session (#108) and checks their mandatory allocation at startup (#167). No replacement
engine, additional workspace crate or dependency edge is selected.

Current edges come from workspace `Cargo.toml` files. This is a consumption
index, not a replacement for the architecture decisions or their permitted
dependency rules.
