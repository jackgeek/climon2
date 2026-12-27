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
runs a client for each session stream its hub monitor opens (#503). It
links one hub home at a time, and its user can cut the link and hold;
every deliberate close carries its reason (#506). Up to 8 monitors of that
hub home are linked at once, each over a connection of its own (#708), and
the screen counts them without telling one from another (#713). When the current version
changes it restarts itself into it in the same terminal (#509). Its screen
is the dashboard, with panes for sessions, remembered hub monitors and
events, and boxes to pair, forget and stop (#510). All of it runs within
`relay.limits` (#514). One transport plugin its user named can make it
reachable from elsewhere (#2408).

## What it does

- **Arguments.** One flag, `--listen <ip>:<port>`, which may be repeated,
  parsed by `climon2_core::relay`. The flags override the addresses the
  home's last relay listened on (`links/relay.listen`, written once every
  address is bound, and waited for as a key file is, #1259); with neither, the relay listens on `127.0.0.1:7222`. A
  `links/relay.listen` that is there and cannot be read is never replaced
  (#1279): that run uses the default, or the flags' addresses without
  remembering them, and says so in the events pane and with a warning in the
  log. An upgrade restart is handed its listeners and does not read it. A listen
  value is an IP literal and a port; a host name or a missing port is a usage
  error. Port 0 lets the system pick, and the screen shows the port bound.
  `--transport <name>|none` names the transport plugin for this run, in place
  of the `relay.transport` setting, and is never written (#2408). An upgrade
  restart hands both flags on.
- **Start.** In order, before the terminal changes: a usage error exits 2
  without touching the climon2 home. Then the relay opens its general log
  (`logs/general/relay-*.log`), needs a terminal, refuses to start inside a
  nested session (an environment that came through more than one session,
  whatever terminal it ended up in: `climon2-core`'s `inherited_depth`, #681),
  reads the configuration
  (`relay.limits`, logged on the "relay started" line),
  takes the home's relay lock (`links/relay.lock`, owner-only, in the
  owner-only `links/` folder), reads its pairing store (making its identity
  in `links/relay-identity.json` on its first start) and binds every
  listener once, all or none. Each failure is a
  start failure: status 125, with the reason and the log's name on stderr. A
  second relay in the same home is refused and names the running one. Once
  started, on macOS and Linux, it raises its own soft descriptor limit to
  what `relay.limits` needs, as far as the hard limit allows, and logs it
  (#1256). The upgrade restart puts the original limit back before the
  launcher replaces the relay, so the new relay starts from its user's limit.
- **Screen.** The dashboard (#408): a coloured status bar naming the state
  on the top row, its detail on the row under it, three panes always
  visible, and a key bar on the last row, which nothing covers. A hub
  monitor's name is at most 64 bytes (`climon2_link::display_name` cuts a
  longer one) (#1038). A row wider than its room ends in `…` (U+2026, one
  cell) in its last cell (#1049; [amendment on
  #408](https://github.com/jackgeek/climon2/issues/408#issuecomment-7683451522),
  RT15): the status bar, the detail row and the key bar within the
  terminal, and each pane's and box's title and lines within its borders,
  which keep their corners. A wide character is never split: one that
  would straddle the edge is left out whole.
  `Listening` (green) and `Pairing` (blue, while an invitation is live
  and nobody is linked) show the bound address and how many hub monitors
  are remembered. `Linked with <name>` (cyan) shows the hub monitor's key
  fingerprint, its source address marked unauthenticated, how long it has
  been linked and the release its Hello names. `Link lost, waiting for
  <name>` (red) shows how long ago it dropped and the address it listens
  on. `On hold` (yellow) says who was cut and how long ago (or that the
  hold was kept through an upgrade restart), that every hub
  monitor is refused and every pairing kept. `Incompatible: <address>
  (unauthenticated)` (yellow) names where a hub monitor that shares no link
  revision dialled from, with both ends' link revisions and the machine to
  upgrade (#508), until a hub monitor links or pairs; a live invitation
  stays and loses no attempt, and an event line records it once per list it
  offers. The *Sessions* pane says the relay is not looking at sessions
  until a hub monitor is linked, then lists every session served by ID and
  program, marking those open (◇) and controlled (◆) under a line that
  counts them, and says how many sessions are not served when the home holds
  more live sessions than the relay may advertise; it never shows arguments or content. The *Remembered hub
  monitors* pane shows each by the name it suggested, its state (linked,
  waiting, or the day it last linked) and its fingerprint. The *Events*
  pane keeps the newest 200 lines, each stamped as it is drawn in the
  relay machine's local time, with the date once it is from an earlier
  day; every event line is an INFO record in the relay's log too, whose
  time stays UTC (#515). The key bar is `p Pair  f Forget  s Stop`, with
  `c Cut the link` while linked, `a Accept links` in its place on hold and
  `i Sign in` while the transport plugin has a prompt waiting.
- **Records** (#515; resolution #479, R1-R18). Beside the event lines,
  the relay's general log records its start (release, address bound,
  link revisions, the effective `relay.limits` and the release constants,
  the 8 unauthenticated connections among them) and its stop with its cause; each
  mint; each link up with the hub monitor's name, fingerprint, source
  address, link revision and release; a remembered hub monitor's refusal
  and a stream violation, each once until the reason changes or it links,
  with the repeats told in its next line (`repeats.rs`); a Kill request,
  control gained and lost, and each stream's end with its reason, by
  session ID only; and one line of counters per ended link
  (`counters.rs`). Connections that fail before authentication are DEBUG
  lines only, summed up at most once a minute, and every 24 hours the
  relay says it is still running, with how many monitors are linked.
  The log tells the linked monitors of a hub home apart, which the screen
  never does (#714; resolution #689, `logs.rs`). Every record about one
  connection has `monitor`, the first 8 hexadecimal digits of the monitor
  instance ID its Hello stated: "relay link up", with `monitors`, the
  number linked now; "relay link ended", with `why` and the number still
  linked; "relay link counters"; the session records; and the record of
  an event line about one connection. A cut, a forget and a replacing
  pairing stay one record for the hub home, followed by one "relay link
  ended" for each connection closed, and "relay link lost" is written only
  when the last link is lost. Refusals are counted for the hub home and
  the reason, "relay full" among them, apart from violations. A log that reaches its 8 MiB cap is
  said once in the events pane. A connection whose thread sent nothing for 6
  seconds, or heard nothing for 7.5, leaves one DEBUG record when that
  silence ends: "relay link sent nothing for longer than the keepalive
  interval" or "relay link heard nothing for much longer than the keepalive
  interval", with `hub`, `monitor`, `gap_ms`, and `doing` and `took_ms`, the
  slowest thing that thread did meanwhile (#740). Names a hub monitor suggests are logged
  without control characters. In a test build the minute and the day run
  on a clock moved on by the milliseconds held in the file
  `CLIMON2_RELAY_CLOCK` names (`hooks.rs`). When that file holds `=` and a
  number, the minute, the day and every connection's link run on a clock
  that stands still instead: it reads that many milliseconds past its
  origin, which is what it read when the relay first found that form, and
  moves only when the file names another number, so `=0` written before
  the relay starts stops the clock from its first reading. A plain number
  never moves a connection's link. `CLIMON2_RELAY_LONG_CLOCK` names the
  minute and the day a file of their own, so that a day passes under links
  that stand still (#1883). On a clock that stands still the log
  says `test hook: link kept at N ms, last heard at H ms`, once for each
  reading and H, after a link's step at that reading left the link
  established, H being when the link last heard a unit (#807), and
  `test hook: long timers kept at N ms` once the relay has looked at the
  minute and the day at that reading and written what was due. Of a
  session stream whose events wait it says `test hook: session stream kept
  at N ms, waiting for credit since S ms`, or `for room`: a wait for room
  ends as the socket takes the link's bytes, and the next begins afresh, so
  a test moves the clock for a flood that is read only once it waits for
  credit (#2180). The file's forms
  are `climon2-platform`'s `hook_clock.rs`. In a test build
  `CLIMON2_RELAY_WALL`, a number of seconds since the Unix epoch, puts the
  relay's wall clock there for good: the event lines, the log's UTC times
  and the remembered hub monitors' days all read it, so a test knows the
  date and time of day it will see.
- **Boxes.** Pair, forget and stop open as boxes over the upper panes
  (`dashboard.rs` decides what each key does, `boxes.rs` draws them). The
  pair box shows the PIN, the listen address as a hint, the time and
  attempts left and the latest failed attempt's source address; `p` mints
  again, Escape cancels, and only stop works besides. The forget box lists
  the remembered hub monitors with their fingerprints, pairing days and last
  links, chosen with the arrows; Enter asks whether the user is sure, says
  what forgetting does, and has Cancel chosen. Stop asks the same way, only
  while a hub monitor is linked; with nobody linked it stops at once.
- **Transport plugin** (#2408, `transport.rs`). At most one
  [transport plugin](../../GLOSSARY.md#protocol-and-plugin-concepts), for
  every hub home. It starts once every listener is bound, through
  `climon2-plugin-host`, and is told the port they got and its own options
  file, and nothing of a link: no key, PIN, name or session. With several
  listen addresses it gets the port of the first that is loopback or
  unspecified, else of the first. The relay's loop gives it a turn on each
  pass, which never waits for it, on the clock the long timers run on.
  - **Shown.** While it is up with an address, the detail row of a relay that
    listens or pairs has `foo relay.example:7222` before the count of hub
    monitors, and the pair box an `Address … (a hint)` line for each address,
    then `Transport foo` if the plugin's `hello` reply has a hub end.
    Otherwise every detail row ends in ` · transport foo: <state>`. The status
    bar never changes for it. Each change is one event line, with the reason
    in the host's words. Changes that come fast are told slowly, ten at once
    and then one in five seconds, and always the newest.
  - **Failing.** A name with no usable plugin, or a word that can name none,
    is the event line `warning: transport foo not loaded: <why>` and a
    warning in the log. The relay goes on, as it does whatever the plugin
    does later.
  - **Ending.** When the relay stops or restarts, its links close first, so
    that one through the transport still hears why, and then the plugin is
    stopped, for at most the contract's five seconds. The restarted relay
    starts it again.
  - **Prompts** (#2409, `prompt.rs`). A prompt of the plugin's waits, with
    no deadline: one event line, `transport foo: it asks for you: press i to
    sign in`, and `i Sign in` in the key bar while it waits. The line holds
    nothing of the prompt and counts among the slowly told changes. `i` opens
    the box ` transport foo `, which begins with the host's line `From the
    transport plugin foo, not from climon2:`, then has the plugin's words as
    plain text, a message's address on rows of its own and `Code <code>`.
    Words that do not fit are scrolled with the up and down arrows under that
    line; a terminal with no room for the line and one row of them shows none
    of the prompt and takes only Escape. Enter dismisses a message or sends
    an answer of at most 4,096 characters, and Escape answers `cancelled`.
    Pasted text is marked by the terminal (bracketed paste) and is only ever
    text, without its control characters: on the dashboard it does nothing.
    An answer shows as it is typed, or as one `•` for each character when the
    question is hidden. The host's `PromptBox` lays the box out and holds the
    answer in its `Entry`, as for the monitor's box, until it is handed to the plugin that asked or dropped, and what the screen is drawn from never has a hidden
    one. While the box is open it takes every key. The keys that came in the
    same read as the one that opened or closed it do nothing. When the plugin
    withdraws a prompt or goes, a message's box closes; a question's stays,
    emptied, until Enter or Escape, so that what its user is typing does not
    work the dashboard. The relay goes on serving under an open box, and a
    signal or an upgrade restart does not wait for it. While the pair box is
    open `i` does nothing, as every key but its own.
- **Pairing.** `p` mints a link invitation (5 minutes, 3 attempts); minting
  again revokes the last one. Each failed attempt is an event line with its
  source address, marked unauthenticated, and the attempts left; a bare
  connection is not one. Success, expiry, exhaustion and cancellation close
  the box and leave an event line; a pairing's names the hub monitor and its
  key fingerprint, and the relay remembers it in `links/hub-monitors.json`
  before it sends its confirmation. A relay that already remembers 64 hub
  monitors answers one that proved the PIN as full, remembers nothing, keeps
  its invitation live with every attempt, and leaves the event line
  `refused a pairing: this relay remembers 64 hub monitors; forget one
  first` (#513, owner decision on PAIR-09).
- **Forgetting.** Forgetting a hub monitor deletes its record and closes its
  link now as "not paired", which its next dial gets too; the relay waits
  for it no more. A Hello is admitted under the same lock a forget holds,
  so a hub monitor forgotten part-way through its handshake, even one whose
  connection began before, gets "not paired" and never links (#507). A hub
  monitor that closes its link as "forgotten by the hub monitor" has its
  record deleted the same way, and an event line says so (#507).
- **Links.** Every connection gets a thread running the link code's relay
  end while fewer than 8 connections have yet to authenticate
  (`door.rs`); any further one is closed at once, sending nothing. A
  connection never waits for a hub monitor that reads nothing: what its
  socket does not take at once waits (`unsent.rs`), at most
  `memory.queue_bytes_total` bytes. A
  remembered hub monitor links with no prompt, and the relay records
  when, under the name its Hello suggests; any other key gets Close "not
  paired". Who may link is decided in one place (`authority.rs`), when a
  remembered hub monitor's Hello arrives: while another is linked it is
  refused as busy; on hold, as on hold; after a new pairing, every other
  is refused as replaced until the newly paired one's own monitor has
  linked or 30 seconds pass. The pairing command's first link, which it
  closes as "hub monitor disconnected", does not end that.
  A new link that states the monitor instance of one already linked
  supersedes that one, which closes as "superseded by your own new
  connection", so a half-dead link never locks it out. One that states
  another instance of the same hub home joins it, up to 8 linked monitors;
  a ninth is refused as "relay full" (`home.rs`, #708). The checks run in
  this order: not paired, on hold, busy, replaced, supersede, full. Each
  linked monitor has its own advertisement and session streams, and
  `relay.limits` is one budget for them all. The relay is linked while one
  monitor is: a connection that ends while others stay up leaves an event
  line, and the screen waits for the hub only once the last link is lost.
  With several linked, the screen counts them and never tells one from
  another (`counted.rs`, #713; resolution #688, V1-V8). The status bar and
  the hub's entry in the remembered pane add ` · <n> monitors`. The detail
  row shows the host they all connect from, or `<n> addresses`, with the
  span and the release of the monitor linked longest. The sessions pane
  lists the sessions any of them is served; a session is ◆ when any
  controls it, otherwise ◇ when any has it open, with a digit straight
  after the mark when more than one does. A further monitor's link is the
  event line `<name> linked from <address> (unauthenticated) · <n> monitors
  linked`, one that ends while others stay is `a link to <name> ended:
  <reason> · <n> monitors still linked`, and a ninth is `refused <name>
  from <address> (unauthenticated): relay full, 8 monitors linked`. The
  stop box says `<name> is linked by <n> monitors.` and that every link
  closes. With one linked monitor every text is as it was. A cut, a forget, a
  stop, an upgrade restart and a new pairing close every connection, and a
  new pairing's 30 seconds admit every monitor of the newly paired home. `c` cuts the link, closing it as cut, and holds
  the relay; `a` accepts links again. A new pairing lifts a hold and closes
  the current link as replaced. The hold is recorded in
  `links/hub-monitors.json`; a relay its user starts lifts it, and only the
  upgrade restart keeps it, starting on hold. A lost
  link sets no hold, lifts none and forgets nobody; the relay keeps
  listening and never dials. A stopping relay closes its link as "relay
  stopping".
- **Advertisement.** Once a link is established, discovery passes run over
  the relay's climon2 home on a thread of their own, one a second after the
  last, within `relay.limits`' discovery bounds. The first pass's live
  sessions are advertised, then Snapshot complete, then each session that
  appears or changes, at most one change per session while stream 0 still
  has records to send. A session longer than the hub monitor accepts is not
  advertised until it changes. A session is
  withdrawn once a probe proves it stale, or once a complete pass no longer
  lists it because its metadata went when it ended; an uncertain one is
  not. The relay's own session (the one `CLIMON2_SESSION_ID` names, even in
  another terminal, since a terminal program inside a session shows the
  relay's screen on that session's) is never advertised,
  and at most 128 are held. When the link ends discovery stops, so with no
  link the relay touches no session daemon.
- **Session streams.** Open stream for an advertised session loads that
  session's own release's client library, once per release, from the
  installation the relay runs from, and starts one client instance in the
  hub monitor's generation, with its startup limits from `relay.limits`.
  A release's first load runs on a thread of its own, one load at a time
  for each release and link (`streams/loading.rs`): the operating system may
  check a new library for longer than a link may stay silent, and the
  connection's thread also sends the link's keepalives (#740). The streams
  that need the release wait for that load, and a link that ends meanwhile
  waits for it too but starts no client. A load that panics refuses its
  streams, as one that no thread could start does. Later loads only share the library,
  on the connection's thread.
  The client logs to
  `logs/<session ID>/library-<stamp>-<pid>-<monitor>-<generation>.log`,
  where `<monitor>` is the first 8 hexadecimal digits of the connection's
  monitor instance ID: monitors of one hub home count their generations
  apart, so without it two that open one session in the same second would
  ask for one log, and the second stream would be refused (#746).
  First admission (`admit.rs`) reserves the release and the client within
  `memory.total_bytes` and the descriptor limit; a stream it cannot admit is
  refused as out of resources. Stream opened passes the
  library's capabilities on, and says the largest Input `relay.limits` allow
  its client, by which the hub monitor cuts its input (#1281). The client's
  chunk limit is lowered where a Display or a pulled copy's bytes would
  otherwise be longer than the hub monitor's Hello ceiling or the stream's
  first credit (`streams/fitting.rs`, #2203). A session that is not advertised, a missing
  version folder, a library that fails to load or a client that cannot be
  created refuses the stream with that cause. Each request is submitted as
  it arrives, a refusal answered Request refused with the library's code.
  Events go out in order while the stream's credit covers each and the
  link has room (`streams/turns.rs`): nothing it was given before still
  waits for the socket, which keeps at most 16 KiB unsent
  (`TCP_NOTSENT_LOWAT`), and at most 16 KiB of events go in one pass, the
  streams taking turns. The client is not drained while one waits. Other
  records need no room and go ahead. A stream that has waited, for credit
  or room, for three quarters of `deadlines.delivery_stall_ms` ends as
  fallen behind, after the Yield a client that controls its session owes
  (below),
  its Stream ended asking for a passive retry in place of the no retry its
  shut-down client reports, so the hub monitor reopens it;
  a session that floods its daemon's 16 MiB live queue first is restored
  again by its daemon once the client is drained, as the operational limits'
  "The relay's limits" records.
  Close stream, a stream violation
  and the link's end shut the client down; once its evidence is drained and
  run has returned, its handles are released and Stream ended carries its
  run report. Nothing is retried. However a link ends, every stream's
  client is shut down at once, which sends the daemon a deliberate Leave
  and waits at most `deadlines.leave_ms` for it, so no session ends because
  a link ended; its connection's thread waits until every stream's client
  is cleaned up and joined. On a link with the `yield-v1` link capability
  in use (#1312, ADR 0019), a client whose Open selected `yield-v1` and
  that controls its session, or has a Take control or Retake unanswered,
  is first sent a Yield, so the Leave promotes nobody
  (`streams/parting.rs`); it is shut down when that Yield is answered or
  refused, or `deadlines.operation_ms` later on the relay's clock. The
  clients are asked to part before the link's socket is given its time to
  send what waits (`links.rs`), so a Yield is never held up by a hub
  monitor that reads nothing. A stream that falls behind parts the same
  way (#2127, LIM-15): its client is sent the Yield it owes before it is
  shut down, while every other stream is served as before. From then on
  nothing more the hub monitor sends on that stream is submitted or
  answered, a Close stream does not cut the wait short, and a link that
  ends meanwhile asks for no second Yield. The
  relay's Hello lists the capability (`links.rs`), and the relay carries
  Yield, Retake, their answers and Last screen begin only as records: it
  decides nothing about any of them.
- **Upgrade restart** (#509; resolution #194, items 15-19). The relay
  reads its installation's `current` every half second (`upgrade.rs`). Once
  it names a version other than the one current at the start, the relay
  restarts into it at once, even with a hub monitor linked. While an
  invitation is live it waits until none is, at most 5 minutes from when it
  noticed, and the pair box says what it waits to restart into.
  To restart, the status bar reads `Restarting` (magenta) with the version
  under it, every link closes as "restarting for an upgrade" and every
  connection's thread ends, its clients left, before the listener comes
  back from the acceptor. The terminal is restored, the line `climon2: relay
  restarting into climon2 <version> for an upgrade` is left on the shell's
  screen, and the relay execs the launcher (`<executable home>/c2 relay`
  with its original arguments). The CLI on the way and the new relay keep
  the process's pid, so a general log either opens within the second the
  old one opened its own is named with `-2`, `-3` and so on before `.log`
  (`climon2_platform::logging`). The listener and the home's lock are handed
  over across the exec (`climon2_platform::handover`,
  `CLIMON2_RELAY_HANDOVER`), so the port never closes and no second relay
  can start in between; the new relay takes both over in place of locking
  and binding, keeps a recorded hold, and refuses a hand-over that is not
  both. A SIGTERM or SIGHUP that comes while the links close stops the
  relay with 143 or 129 instead. If the new version fails to start its
  error shows and its status ends the terminal: nothing falls back. A
  relay that runs from no installation never restarts.

- **Whether a session has a controller** (#505). Each discovery pass keeps,
  for every advertised session, whether its daemon's hello reply says it
  has a controller; one that states no session state counts as
  controlled. A stream's Stream opened carries what the latest pass found
  when the stream was opened, so a hub monitor takes control back after a
  reconnect only of a session nobody controls.
- **Stop.** `s` stops it with status 0, SIGTERM with 143, and a closing
  terminal (SIGHUP, or its input closing) with 129. Each stop restores the
  terminal and names no log. The listener and the lock go with the process.
- **A stop's limit** (#1275, `stop.rs`). A relay that stops or restarts
  waits at most 30 seconds, for all its links together, for their library
  loads to return and their clients to leave; longer only if `relay.limits`
  gives a client longer to end, counting its wait for a Yield's answer
  (`deadlines.operation_ms`), its Leave and its cleanup. It logs `relay waits for its links to end`,
  and, once it gives up, a warning with how many loads and clients had not
  ended. It joins none of their threads. A relay that gave up ends with
  `_exit` (`TerminateProcess` on Windows), as glibc's exit handlers wait for
  the lock that a load under way holds; an upgrade's exec needs no such care.
  A link that ends while the relay goes on is still waited for without a
  limit, as admission counts what it holds.

The relay keeps no platform file. What differs on Windows is the platform
crate's: how the upgrade restart hands the listener and the lock over
(`climon2_platform::handover`; on Windows the relay starts the new version
and waits for it), and whether the screen warns that a firewall may block
the listener (`link_socket::firewall_may_block`).

## Modules

| Module | What it does |
| --- | --- |
| `run` | `run`: parse, open the log, start, serve, record how the run ended, and restart for an upgrade through the hand-over seam. |
| `start` | Everything that can refuse the start, checked in order: the terminal, a nested session, the configuration, the home's lock, the pairing store and the listener. |
| `links` | The listener's connections, each run over the link code on a thread, the remembered hub monitors with their one writer, each established link's advertisement and its session streams. |
| `upgrade` | The watch on `current`: when a restart for an upgrade is due, and what the screen says of it. |
| `authority` | Who may link, and who is linked: the one decision of busy, hold, replaced, superseded and full, the closes it orders, and what the screen shows of the links. |
| `home` | The hub home that is linked and its linked monitors, told apart by monitor instance: who joins, whom a new connection supersedes, when the relay is full, and who is left when one ends. |
| `counters` | One link's counters, and the connections that fail before authentication with the daily record. |
| `logs` | The records about one connection of the hub home, each naming its monitor: link up, link ended, link lost, a silence that was too long, and an event line's record. |
| `repeats` | A refusal or a violation recorded once until its reason changes or a monitor of the hub home links. |
| `hooks` | Test builds only: the clock the long timers are moved on by. |
| `stop` | How long a relay that stops waits for its links, what it logs when it gives up, and how its process then ends. |
| `streams` | One link's session streams: a client instance per stream, its requests, its events within credit and its run report. |
| `records` | Each record a client delivers as the Event that carries it, and each Request as the native request it asks for. |
| `discover` | Discovery passes for one link, on a thread of their own, reporting each outcome and each pass's end. |
| `advertise` | Pure: what each discovery outcome and pass changes in one link's advertisement. |
| `desk` | The link invitation as the relay's user handles it: mint, cancel, what the pair box shows and how it ended. |
| `host` | The terminal while the relay owns it: raw mode, the alternate screen, signals, input and why the relay stopped. |
| `screen` | What the screen shows, drawn with Ratatui: the status bar, its detail and the key bar. |
| `panes` | The dashboard's three panes: sessions, remembered hub monitors and events. |
| `transport` | The transport plugin the relay owns: started, turned and ended, and what the dashboard shows and tells of it. |
| `prompt` | The transport plugin's prompt while its user has it open: what each stroke does to it and the rows of its box. |
| `boxes` | The pair, forget and stop boxes over the panes, and the drawing of the prompt's. |
| `dashboard` | Pure: what each key does, given the box open and what the screen shows. |
| `moments` | Spans of time, as the screen gives them, and days in UTC, as `climon2-core`'s `calendar` works them out; and event lines' local stamps. |
| `keys` | The terminal's reads as strokes, typed or pasted, and the relay's keys among them: one letter per action, and Escape, Enter and the arrows. |

## Rules

The architecture guard (`xtask/tests/architecture.rs`) allows the relay only
`climon2-core`, `climon2-platform`, `climon2-link`, `climon2-discovery`,
`climon2-embed` and `climon2-plugin-host` among workspace crates, so it never
depends on the monitor library (ADR 0011, rule 2) or on `climon2-vt`
(rule 4).

## Tests

- `tests/relay.rs` runs the executable in a real terminal with no CLI in
  front of it: what it binds and shows, each start failure and each stop,
  the dashboard and its boxes unlinked, failed pairing attempts, a pairing
  listed and forgotten by a stand-in hub monitor, and that nothing but its
  screen controls it.
- `tests/transport.rs` runs it with the
  [plugin stand-in](../climon2-plugin-stand-in/README.md) as its transport
  plugin, on a clock that stands still (Linux and macOS). The packaged relay
  with a hub monitor linked and an upgrade is in
  `climon2-e2e/tests/relay_transport.rs`.
- Unit tests in `transport.rs`, `start.rs`, `host.rs`, `keys.rs`, `screen.rs`, `panes.rs`,
  `prompt.rs`, `boxes.rs`, `dashboard.rs`, `moments.rs`, `desk.rs`, `run.rs`,
  `advertise.rs`, `discover.rs`, `records.rs`, `streams.rs`, `stop.rs`,
  `authority.rs`, `upgrade.rs` and `links.rs`. `links.rs` pairs and links real hub monitor ends of the link
  code with the relay over loopback, feeds each link's discovery to check
  what it advertises, opens and closes a session stream, supersedes one
  hub monitor's old link with its new one, refuses a second as busy, cuts,
  holds and accepts links, replaces the link on a new pairing, and
  restarts for an upgrade with a stream open. `links/tests/several.rs` and
  `streams/tests/several.rs` do the same with several monitors of one hub
  home linked, and `home.rs` has the pure rows (#708). `streams.rs`
  runs streams over a fake client library; `records.rs`
  checks every record kind and request against the protocol's layouts.
- The Pair layer's advertisement scenarios are in
  `climon2-e2e/tests/remote.rs`, its session-stream scenarios in
  `climon2-e2e/tests/streams.rs`, its link loss scenarios in
  `climon2-e2e/tests/loss.rs`, its authority scenarios in
  `climon2-e2e/tests/authority.rs`, its upgrade restart scenarios in
  `climon2-e2e/tests/upgrade.rs`, and its dashboard scenarios while
  linked in `climon2-e2e/tests/dashboard.rs`. `climon2-e2e/tests/relay_stop.rs`
  stops and restarts a relay whose library load never returns (Linux).
- The CLI's hand-off is tested in `climon2-cli/tests/relay.rs`.

## Relay-layer scenarios of monitor links

The Relay layer of the monitor link scenarios in
`docs/for-humans/behaviour/monitor-link/acceptance.md`: the relay
executable alone in a real terminal, or with a link peer stand-in in the
hub monitor's role (`tests/relay.rs` and `tests/records.rs`, both Unix, and
`tests/home.rs`, which runs on Windows too).
Where no such test exists the row names the unit test, marked (unit). The
Windows forms are `climon2-cli`'s `tests/relay_windows.rs`.

| Scenario | Named test |
|---|---|
| WLNK-03 Relay: a port another socket holds is a start failure, 125, on Windows as everywhere; the exclusive bind itself is `climon2-platform`'s Contract | `tests/relay.rs`: `a_port_in_use_is_a_start_failure` |
| RLY-01 Relay: the listener is bound at the start and shown; without a terminal, with a port in use or in a home another relay holds, the start fails | `the_relay_listens_shows_the_bound_address_and_stops_from_its_menu`, `the_relay_refuses_to_start_without_a_terminal`, `a_second_relay_in_one_home_fails_naming_the_first_and_two_homes_run_two`, `a_port_in_use_is_a_start_failure` |
| RLY-02 Relay: each stop and each start failure has its status, and a clean stop names no log | `sigterm_stops_the_relay_with_143`, `a_hangup_signal_stops_the_relay_with_129`, `closed_terminal_input_stops_the_relay_with_129`, `the_relay_refuses_to_start_without_a_terminal`, `a_usage_error_is_2_and_touches_no_home`, `a_port_in_use_is_a_start_failure`, `bad_configuration_is_a_start_failure`, `a_clean_stop_names_no_log_and_the_log_records_the_run` |
| RLY-03 Relay: the listen addresses from the flags, the remembered addresses or the default, IPv4 and IPv6 together, IPv6 literals included | `the_relay_listens_shows_the_bound_address_and_stops_from_its_menu`, `a_relay_with_no_flag_listens_where_the_last_one_did`, `a_relay_listens_on_an_ipv4_and_an_ipv6_address_together`, `the_default_listen_address_is_loopback_7222`, `an_ipv6_literal_is_listened_on`, `a_relay_says_that_addresses_it_could_not_read_are_left_alone` |
| RLY-04 Relay: an unlinked relay's dashboard | `rly_04_an_unlinked_relay_shows_its_dashboard_and_boxes` |
| RLY-05 Relay: the dashboard's boxes, pairing and forgetting | `rly_04_an_unlinked_relay_shows_its_dashboard_and_boxes`, `sto_07_a_paired_hub_monitor_is_listed_then_forgotten_once_sure` |
| RLY-06 Relay: a running relay has no control surface but its screen | `rly_06_a_running_relay_has_no_control_surface_but_its_screen` |
| PAIR-02 Relay: the pair key mints an invitation and the pair box shows it | `rly_04_an_unlinked_relay_shows_its_dashboard_and_boxes` |
| PAIR-03 Relay: each failed attempt is reported and the third uses the invitation up | `pair_03_each_failed_attempt_is_reported_and_the_third_uses_it_up` |
| SEC-05 Relay: eight unauthenticated connections and no more | `sec_05_the_relay_holds_eight_unauthenticated_connections_and_no_more` |
| REV-02 Relay: a hub monitor sharing no link revision is shown as incompatible | `rev_02_a_hub_monitor_sharing_no_link_revision_shows_incompatible` |
| LIM-08 Relay: `relay.limits` is read once at the start and logged, and invalid limits are a start failure | `lim_08_relay_limits_are_read_once_at_the_start_and_logged`, `lim_08_invalid_relay_limits_are_a_start_failure` |
| LOSS-01, the relay's part: a library slow to load does not silence the link, and a silence of the link is recorded once with what its thread was doing | `links::tests::slow::loss_01_a_slow_library_load_does_not_silence_the_link`, `links::tests::slow::a_silence_is_recorded_once_with_what_the_thread_was_doing`, the tests of `streams::tests::loading` (unit) |
| LOSS-03 Relay: when the link ends every client is asked to leave at once, so a slow one delays no other | `streams::tests::loss_03_a_slow_leave_delays_no_other` (unit) |
| LIM-15 Relay (#2127, ADR 0019): a controlled stream that falls behind is sent a Yield before its client is shut down, and leaves on the answer or `deadlines.operation_ms` later; another stream is served meanwhile; without the link capability, the family or control it leaves at once; nothing more the hub monitor asks on it is submitted; a link that ends meanwhile asks for no second Yield | `streams::tests::falling::lim_15_*` (unit); with a real session daemon in `climon2-e2e/tests/behind_yields.rs` |
| LOG-02 Relay: the events pane keeps 200 local lines and the log stays UTC; a line from an earlier day shows its date, which the unit tests prove because no packaged test can wait for a midnight | `log_02_the_events_pane_keeps_200_local_lines_and_the_log_stays_utc`; `links::tests::log_02_an_event_line_of_an_earlier_day_shows_its_date`, `authority::shown::tests::event_lines_are_stamped_in_local_time_when_shown`, `moments::tests::an_event_line_shows_its_local_time_and_its_date_once_a_day_has_passed` (unit) |
| LOG-04 Relay: unauthenticated connections are counted, not recorded | `log_04_unauthenticated_connections_are_counted_not_recorded` |
| #1275: one limit for a whole stop or restart, what the warning counts, and how a relay that gave up ends | `stop::tests`, `links::tests::slow::{a_load_that_never_returns_holds_up_no_stop, clients_that_never_leave_hold_up_no_restart, an_acceptor_that_never_stops_holds_up_no_restart}` (unit); `climon2-e2e`'s `relay_stop.rs` |
| LOG-05 Relay: the start, the daily record and the stop are logged | `log_05_the_start_the_daily_record_and_the_stop_are_logged` |
| HOME-04 Relay and Fault: 8 monitors of one hub home link, a ninth is refused as relay full until one leaves, a redial at 8 supersedes, and the checks run in order; a redial supersedes the connection an on-path proxy holds open and silent, which closes with reason 9 | `tests/home.rs`: `home_04_the_relay_links_eight_monitors_of_a_hub_home_and_refuses_a_ninth`, `home_04_a_redial_supersedes_the_connection_an_on_path_proxy_holds_open`; `home::tests` and `links::tests::several` (unit) |
| HOME-05, the relay's part: one `relay.limits` budget for every linked monitor, a refusal reaching its own monitor only, and each connection advertised its own 128 sessions | `streams::tests::several::home_05_one_budget_is_shared_and_a_refusal_reaches_its_monitor_only`, `links::tests::several::home_05_each_linked_monitor_is_advertised_its_own_128_sessions` (unit) |
| HOME-06 Relay: a cut, a hold, a forget, a stop and a new pairing reach every linked monitor, and the reservation admits the whole newly paired home | `tests/home.rs`: `home_06_a_cut_a_hold_and_a_forget_reach_every_linked_monitor`, `home_06_a_new_pairing_and_a_stop_reach_every_linked_monitor`; the upgrade restart in `links::tests::several::home_06_a_stop_and_an_upgrade_restart_close_every_linked_monitor` (unit) |
| HOME-07 Relay: with one, two and eight linked monitors the status bar, the detail row, the remembered pane, the event lines and the stop box count them as V1 to V8 specify; with one every text is unchanged, and the relay waits for its hub only when the last one ends. The session marks and their digit are proven on Windows against a packaged relay with a real session (`climon2-cli`'s `tests/authority_windows.rs`), and by the unit tests with the sessions gathered from every linked monitor | `tests/home.rs`: `home_07_one_linked_monitor_reads_as_it_always_did`, `home_07_two_linked_monitors_are_counted_and_the_last_to_end_is_waited_for`, `home_07_eight_linked_monitors_are_counted_down_to_the_last`; `counted::tests`, `panes::tests::home_07_several_linked_monitors_are_counted_in_the_panes`, `screen::tests::home_07_several_linked_monitors_are_counted_in_the_status_bar_and_detail` and `home::tests::home_07_event_lines_count_the_linked_monitors_and_name_none` (unit) |
| HOME-11 Relay: the log names each linked monitor by 8 digits of its instance on its link up, link ended, counters and session records, with the counts linked; a ninth monitor's refusals are recorded once for the hub home; a cut is one record and then one "link ended" for each connection; "relay link lost" waits for the last link; the daily record counts the monitors | `tests/home.rs`: `home_11_the_relays_log_tells_its_linked_monitors_apart`; `logs::tests::home_11_*`; `streams::tests::several::home_11_each_session_record_names_the_monitor_whose_stream_it_is` |
| LOG-07 Relay: a hostile hub monitor's name is logged and shown inert | `log_07_a_hostile_hub_monitors_name_is_logged_and_shown_inert` |
| STO-02 Relay: a damaged store refuses the start and is never replaced | `start::tests::a_damaged_store_refuses_the_start` (unit) |
| STO-02 Relay (#787): an unreadable store refuses the start with the operating system's error, naming the file, and is neither called damaged nor replaced | `start::tests::an_unreadable_store_refuses_the_start_and_is_not_damaged` (unit, every platform) |
| STO-09 Relay (#787): a refused link-up write keeps the link, with one event line and one warning; a refused write while pairing fails the pairing | `links::tests::refused::sto_09_a_refused_link_up_write_keeps_the_link_and_is_logged`, `links::tests::refused::sto_09_a_refused_write_while_pairing_fails_the_pairing` (unit) |
| STO-07 Relay: a paired hub monitor is listed, then forgotten once the user is sure | `sto_07_a_paired_hub_monitor_is_listed_then_forgotten_once_sure` |
| WLNK-05 Relay: the screen warns of the firewall only for a listener off loopback | `screen::tests::wlnk_05_a_listener_the_firewall_may_block_is_warned_of`, `climon2-platform`'s `link_socket::windows::tests::wlnk_05_only_a_listener_off_loopback_may_be_blocked` (unit, Windows) |

## Relay-layer scenarios of transport plugins

The Relay layer of the scenarios in
[the transport plugin acceptance criteria](../../docs/for-humans/behaviour/transport-plugin/acceptance.md),
in `tests/transport.rs` unless the row says otherwise.

| Scenario | Named test |
|---|---|
| TLK-12 Relay: the plugin gets the port bound, chosen or any; its address is in the detail row, the events pane and the pair box; `Transport <name>` only with a hub end; the status bar unchanged; it stops with the relay | `tlk_12_the_relays_transport_gets_its_port_and_shows_where_it_is_reached`, `tlk_12_whatever_becomes_of_the_transport_the_relay_listens_on`, `tlk_12_the_plugins_options_go_to_it_and_nowhere_else` |
| TLK-12: an upgrade starts it again with the relay; TLK-13, the relay end: a transport address is given beside the listen address, and a crash costs no link | `climon2-e2e/tests/relay_transport.rs`: `tlk_13_a_link_outlives_the_relays_transport_and_an_upgrade_starts_it_again` |
| PRM-03 Relay, the dashboard's half: a prompt is an event line and a key and opens nothing by itself; its box, climon2's line first; Enter and Escape; a withdrawn prompt; a hidden answer drawn, logged and kept nowhere (with PRM-06); an open box holds nothing up. The half without a terminal is open: the relay does not start without one (RLY-01) | `prm_03_a_prompt_waits_behind_its_key_and_opens_as_inert_text`, `prm_03_a_hidden_answer_goes_to_its_plugin_and_is_seen_nowhere`, `prm_03_escape_cancels_and_a_withdrawn_question_takes_no_answer`, `prm_03_an_open_box_holds_up_neither_a_restart_nor_a_stop` |
| PLG-02 Relay: off until named, the flag winning for one run, `--transport none`, and a name that cannot be used a warning | `plg_02_the_flag_wins_over_the_setting_for_one_run`, `plg_02_a_transport_that_cannot_be_used_is_a_warning` |
