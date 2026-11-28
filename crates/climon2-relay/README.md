# climon2-relay

The `climon2-relay` executable: the relay of
[monitor links](../../GLOSSARY.md#monitor-links) (spec #488). A user starts it
with `c2 relay` or `c2 r`; the CLI hands it the arguments it was given and
runs it from its own version folder, as it runs the monitor (#194). It runs
in the foreground, owns its terminal until it stops, and its screen is the
only way to control it: there is no control socket and no stop or status
command.

So far it binds its listener, shows a minimal screen and stops cleanly
(#499). Its pair key mints a link invitation, a hub monitor pairs with it,
and it accepts links from the hub monitors it remembers (#501). While a link
is established it advertises the live sessions of its home (#502), and it
runs a client for each session stream its hub monitor opens (#503). When
the current version changes it restarts itself into it in the same terminal
(#509). The dashboard's panes and `relay.limits` come with later tickets.

## What it does

- **Arguments.** One flag, `--listen <ip>:<port>`, parsed by
  `climon2_core::relay`. The flag overrides the `relay.listen` setting, read
  once at start; with neither, the relay listens on `127.0.0.1:7222`. A listen
  value is an IP literal and a port; a host name or a missing port is a usage
  error. Port 0 lets the system pick, and the screen shows the port bound.
- **Start.** In order, before the terminal changes: a usage error exits 2
  without touching the climon2 home. Then the relay opens its general log
  (`logs/general/relay-*.log`), needs a terminal, refuses to start inside a
  nested session (`CLIMON2_SESSION_DEPTH` above 1), reads the configuration,
  takes the home's relay lock (`links/relay.lock`, owner-only, in the
  owner-only `links/` folder), reads its pairing store (making its identity
  in `links/relay-identity.json` on its first start) and binds its listener
  once. Each failure is a
  start failure: status 125, with the reason and the log's name on stderr. A
  second relay in the same home is refused and names the running one.
- **Screen.** A green status bar reading `Listening`, the bound address on
  the row under it, the link invitation under that, and a key bar on the
  last row: `p Pair  s Stop`. When a hub monitor dials, to pair or to link,
  sharing no link revision with the relay, the bar turns yellow and reads
  `Incompatible`, and three rows under the address name the address it
  dialled from, marked unauthenticated, both ends' link revisions and the
  machine to upgrade (#508). That lasts until a pairing or a link
  succeeds, and is logged once per change of the hub monitor's list. A
  live invitation stays on screen and loses no attempt.
- **Pairing.** `p` mints a link invitation (5 minutes, 3 attempts) and shows
  its PIN and the address to pair with; minting again revokes the last one.
  Once a hub monitor pairs, the screen shows its name and key fingerprint
  instead, and the relay remembers it in `links/hub-monitors.json` before it
  sends its confirmation. An expired or used-up invitation says so.
- **Links.** Every connection gets a thread running the link code's relay
  end, logging to the relay's general log as the main thread does. A remembered hub monitor links, and the relay records when, under
  the name its Hello suggests; any other key gets Close "not paired".
- **Advertisement.** Once a link is established, discovery passes run over
  the relay's climon2 home on a thread of their own, one a second after the
  last, with `monitor.limits`' default discovery bounds until `relay.limits`
  arrives. The first pass's live sessions are advertised, then Snapshot
  complete, then each session that appears or changes. A session is
  withdrawn once a probe proves it stale, or once a complete pass no longer
  lists it because its metadata went when it ended; an uncertain one is
  not. The relay's own session (`CLIMON2_SESSION_ID`) is never advertised,
  and at most 128 are held. When the link ends discovery stops, so with no
  link the relay touches no session daemon.
- **Session streams.** Open stream for an advertised session loads that
  session's own release's client library, once per release, from the
  installation the relay runs from, and starts one client instance in the
  hub monitor's generation; its startup limits are `monitor.limits`'
  defaults until `relay.limits` arrives (#514). Stream opened passes the
  library's capabilities on. A session that is not advertised, a missing
  version folder, a library that fails to load or a client that cannot be
  created refuses the stream with that cause. Each request is submitted as
  it arrives, a refusal answered Request refused with the library's code.
  Events go out in order while the stream's credit covers each, and the
  client is not drained while one waits. Close stream, a stream violation
  and the link's end shut the client down; once its evidence is drained and
  run has returned, its handles are released and Stream ended carries its
  run report. Nothing is retried. However a link ends, every stream's
  client is shut down at once, which sends the daemon a deliberate Leave
  and waits at most `deadlines.leave_ms` for it, so no session ends because
  a link ended; its connection's thread waits until every stream's client
  is cleaned up and joined.
- **Link loss** (#504). The relay's current link is the one established
  last (`current.rs`). A new link from the hub monitor that is already
  linked takes the place of its old one, which closes as "superseded by
  your own new connection", so a half-dead link never locks it out. The
  screen names the linked hub monitor under the invitation, and says "Link
  lost, waiting for" it once that link is lost; the relay keeps listening
  and never dials. A drop sets no hold, lifts none and forgets nobody.
- **Upgrade restart** (#509; resolution #194, items 15-19). The relay
  reads its installation's `current` every half second (`upgrade.rs`). Once
  it names a version other than the one current at the start, the relay
  restarts into it at once, even with a hub monitor linked. While an
  invitation is live it waits until none is, at most 5 minutes from when it
  noticed; the status bar reads `Restarting` in cyan, and the row under the
  address names the version, saying when it waits for the invitation. To
  restart, every link closes as "restarting for an upgrade" and every
  connection's thread ends, its clients left, before the listener comes
  back from the acceptor. The terminal is restored, the line `climon2: relay
  restarting into climon2 <version> for an upgrade` is left on the shell's
  screen, and the relay execs the launcher (`<executable home>/c2 relay`
  with its original arguments). The listener and the home's lock are handed
  over across the exec (`climon2_platform::handover`,
  `CLIMON2_RELAY_HANDOVER`), so the port never closes and no second relay
  can start in between; the new relay takes both over in place of locking
  and binding, and its start refuses a hand-over that is not both. If the
  new version fails to start its error shows and its status ends the
  terminal: nothing falls back. A hold recorded in the store is not lifted
  by the restart. A relay that runs from no installation never restarts.
- **Stop.** `s` stops it with status 0, SIGTERM with 143, and a closing
  terminal (SIGHUP, or its input closing) with 129. Each stop restores the
  terminal and names no log. The listener and the lock go with the process.

On Windows it refuses to start (`windows.rs`): monitor links are specified
for macOS and Linux only.

## Modules

| Module | What it does |
| --- | --- |
| `unix` | `run`: parse, open the log, start, serve, record how the run ended. |
| `start` | Everything that can refuse the start, checked in order: the terminal, a nested session, the configuration, the home's lock, the pairing store and the listener. |
| `links` | The listener's connections, each run over the link code on a thread, the remembered hub monitors with their one writer, each established link's advertisement and its session streams. |
| `upgrade` | The watch on `current`: when a restart for an upgrade is due, and what the screen says of it. |
| `current` | The relay's current link: which connection holds it, which one it supersedes, and what the screen says of it. |
| `streams` | One link's session streams: a client instance per stream, its requests, its events within credit and its run report. |
| `records` | Each record a client delivers as the Event that carries it, and each Request as the native request it asks for. |
| `discover` | Discovery passes for one link, on a thread of their own, reporting each outcome and each pass's end. |
| `advertise` | Pure: what each discovery outcome and pass changes in one link's advertisement. |
| `desk` | The link invitation as the relay's user handles it: mint, and what the screen shows of it. |
| `host` | The terminal while the relay owns it: raw mode, the alternate screen, signals, input and why the relay stopped. |
| `screen` | What the screen shows, drawn with Ratatui. |
| `keys` | The relay's keys: one letter per action. |
| `windows` | The refusal on Windows. |

## Rules

The architecture guard (`xtask/tests/architecture.rs`) allows the relay only
`climon2-core`, `climon2-platform`, `climon2-link`, `climon2-discovery` and
`climon2-embed` among workspace crates, so it never
depends on the monitor library (ADR 0011, rule 2) or on `climon2-vt`
(rule 4).

## Tests

- `tests/relay.rs` runs the executable in a real terminal with no CLI in
  front of it: what it binds and shows, each start failure and each stop.
- Unit tests in `start.rs`, `host.rs`, `keys.rs`, `screen.rs`, `desk.rs`,
  `unix.rs`, `advertise.rs`, `discover.rs`, `records.rs`, `streams.rs`,
  `current.rs`, `upgrade.rs` and `links.rs`. `links.rs` pairs and links real hub monitor ends of the link
  code with the relay over loopback, feeds each link's discovery to check
  what it advertises, opens and closes a session stream, and supersedes one
  hub monitor's old link with its new one, and restarts for an upgrade
  with a stream open. `streams.rs`
  runs streams over a fake client library (`streams/tests.rs`); `records.rs`
  checks every record kind and request against the protocol's layouts.
- The Pair layer's advertisement scenarios are in
  `climon2-e2e/tests/remote.rs`, its session-stream scenarios in
  `climon2-e2e/tests/streams.rs`, and its link loss scenarios in
  `climon2-e2e/tests/loss.rs`, and its upgrade restart scenarios in
  `climon2-e2e/tests/upgrade.rs`.
- `tests/windows.rs` checks the refusal on Windows.
- The CLI's hand-off is tested in `climon2-cli/tests/relay.rs`.
