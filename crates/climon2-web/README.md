# climon2-web

The `climon2-web` executable: the
[web monitor](../../GLOSSARY.md#web-monitor) of spec
[#1300](https://github.com/jackgeek/climon2/issues/1300). A user starts it
with `c2 web` or `c2 w`; the CLI runs it from its own version folder with
the arguments it was given, as it runs the relay. Nothing else starts it. It
runs in the foreground, with or without a terminal, until a signal stops it.

So far it starts, listens and stops
([#1325](https://github.com/jackgeek/climon2/issues/1325)), and keeps a log
with one kind of record
([#1327](https://github.com/jackgeek/climon2/issues/1327)). It serves
nothing: every request gets one fixed refusal. The page, pairing, sessions,
the rest of its records and its limits arrive with later tickets of the
specification.

## What it does

A start checks these in order, and the first that fails ends it:

1. **Arguments.** None: `climon2_core::web` parses them. Anything else is a
   usage error (status 2), before the climon2 home is touched.
2. **Configuration.** One read of `config.toml`, which checks every table,
   and the check that the monitor's limits hold one session
   (`climon2-config`). A mistake stops the start with the registry's
   message. The file is not read again.
3. **The home's lock.** `web/web.lock` in the climon2 home, in the
   owner-only folder `web`, held for the web monitor's whole life. It notes
   the process ID and the port at once, so a second start in the home fails
   naming the first, before it binds anything, and changes nothing.
4. **The listeners.** TCP on `127.0.0.1` and `::1`, on the port `web.port`
   sets, through the platform's loopback seam, which can name no other
   address. A port in use refuses the start, and no other port is tried. A
   machine that lacks one of the two addresses gets the other alone.
5. **The state file.** `web/state.json`, owner-only, written whole under a
   new name and renamed into place: one line of JSON with `pid`, `port`,
   `since` (seconds since the Unix epoch) and `version`. A clean stop
   removes it. A web monitor that is killed leaves it behind, so only the
   held lock says that one runs.

It then prints one line that names each address, and serves on one thread.
Nothing in the loop waits on one connection. A connection is read only when
it has bytes; once its request's first line and headers are whole
(`httparse`), it gets the fixed `404 Not Found` and the web monitor ends its
side. A request that is not HTTP, or whose first line and headers pass
32 KiB, gets no answer. At most 64 connections are held at once: the newest
takes the place of the oldest. One turn of the loop reads at most 64 KiB
from a connection and admits at most 64 new ones from a listener, so no
connection keeps the web monitor from the others or from its stop.

Each turn of the loop reads the clock once, at its start
(`src/clock.rs`), and does what is due at that time. So far that is the
"still running" record: one at the normal level for every 24 hours the web
monitor runs, naming the hours (`src/running.rs`). The records go to one
log for each run, under the `web` role, in the climon2 home's
`logs/general` folder, as the relay's go under `relay`. A log that cannot
be opened leaves the web monitor serving without one.

Ctrl+C, a termination signal or a hang-up stops it with 128 plus the
signal's number: 130, 143 or 129. Any other failure is the climon2 error
code, 125, with one line on stderr.

## What it promises, and what it does not

- It listens on loopback only, and no setting names another address.
- It gives the same answer to every request, and the answer repeats nothing
  the request held.
- The `web` folder and its files are readable by their owner alone.
- Any program on the machine can connect to a loopback port, whichever user
  runs it. Nothing here tells one from another yet.
- Whether a program that listens on every address at once also holds the
  loopback port is the operating system's rule. On Linux it does, and the
  start finds the port in use.
- The 64 connections are a bound on what the web monitor holds, not a
  defence against a program that keeps opening them. The specification's
  limits are a later ticket.

## On Windows

The crate compiles, and its executable only says that the web monitor is
not yet available on Windows, with status 125 (`src/run.rs`,
`tests/windows.rs`): `climon2_platform::loopback::served` says that climon2
serves nothing there yet, and the check comes before anything else. It is not
in the Windows release. The crate holds no platform code
([ADR 0003](../../docs/adr/0003-platform-and-shell-seams.md)).
[#1433](https://github.com/jackgeek/climon2/issues/1433) builds it there.

## Dependencies

Its third-party crates are the closed list of
[ADR 0024](../../docs/adr/0024-web-monitor-links-a-closed-list-of-crates.md):
`httparse`, `serde_json` and `tracing` so far. It never depends on the virtual terminal
crate, Ratatui or the relay. The architecture guard
(`xtask/tests/architecture.rs`) holds all of it.

## Tests

- Unit tests sit beside the code. They bind only ports the system picks,
  through the same loopback seam.
- `tests/web.rs` runs the executable in a test home: its arguments, its
  exit statuses and what it prints.
- The scenarios of the
  [acceptance documents](../../docs/for-humans/behaviour/web-monitor/README.md)
  run it through `c2 web` in a package: `crates/climon2-e2e/tests/web.rs`
  (WREQ-01, WLIFE-01, WCMD-08 for `c2 web`, and the "still running" record
  of WLOG-01).

Both use the Web harness, `climon2_test_term::web`: it starts the program,
waits for its state file, asks the operating system what it listens on,
sends it requests, moves its clock, reads its log and stops it. Every wait
there is for an effect.

A test build of the executable carries the `test-hooks` marker, as every
shipped executable's does, so the release checks can tell it from a release.
The feature also compiles in the clock hook, as the session daemon's
`CLIMON2_DAEMON_CLOCK` is compiled in. In a test build the clock reads the
file `CLIMON2_WEB_CLOCK` names, when that variable is set:

- The file holds the milliseconds the clock has moved since the web monitor
  started. The clock stands still between the values the test writes, and
  stands at 0 until the file says otherwise. The date moves as far, from the
  system's date at the start.
- Once a turn that read a new value ends, the web monitor writes that value
  to the file's `.ack` sibling. Whatever was due at that time has then been
  done and recorded.

`WebClock` and `WebMonitor::move_clock` in the harness write the file and
wait for the `.ack`, so a test moves the web monitor's time and waits for
the effect, never for time to pass. A release build reads no such file:
`cargo test -p xtask --test test_hooks` checks that the variable is named
only in code a test build compiles, and that a packaged test that sets it
says what it does against a release archive.

## Executed scenarios

The scenarios of the acceptance documents that tests run so far, each with
the layer its tests prove and the part they cover. A row starts with the
scenario's ID and its layers before the first colon, and names each test in
backticks: `cargo test -p xtask qualify::web` fails when a row names a
scenario the documents do not list, a layer the scenario does not require,
no layer, or a test no crate defines. A crate's own tests of part of a
scenario say `supplement` there instead of a layer.

| Scenario | Named test |
|---|---|
| WREQ-01 Web: `c2 web` listens on TCP loopback only, IPv4 and IPv6, and speaks plain HTTP, whatever the other `web` settings say | `wreq_01_c2_web_listens_on_tcp_loopback_only_and_speaks_plain_http` (`climon2-e2e/tests/web.rs`) |
| WREQ-01 Web: with the port taken on either loopback address, it refuses to start, says so, and tries no other port | `wreq_01_with_the_port_taken_c2_web_refuses_to_start_and_tries_no_other` (`climon2-e2e/tests/web.rs`) |
| WLIFE-01 Web: a second web monitor in a home, on the same port or another, fails with the climon2 error code naming the first's process and port, and changes nothing; two homes do not affect each other | `wlife_01_a_second_web_monitor_in_a_home_fails_naming_the_first` (`climon2-e2e/tests/web.rs`) |
| WCMD-08 Web, `c2 web`'s part: each end of each `web` setting's range is accepted; one past it, the wrong type and a wrong form stop it with the registry's message; a mistake in any table stops it; left out, `web.port` is 7280 | `wcmd_08_c2_web_takes_each_end_of_each_range_and_nothing_past_it`, `wcmd_08_c2_web_takes_each_end_of_the_port_range`, `wcmd_08_c2_web_checks_every_other_web_setting`, `wcmd_08_a_mistake_in_any_table_stops_c2_web`, `wcmd_08_with_no_config_file_c2_web_uses_port_7280` (`climon2-e2e/tests/web.rs`) |
| WLOG-01 Web, the "still running" record: the run's log gets one when 24 hours have passed on the test's clock, and none before | `wlog_01_a_still_running_record_comes_at_24_hours_and_not_before` (`climon2-e2e/tests/web.rs`) |
