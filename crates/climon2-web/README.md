# climon2-web

The `climon2-web` executable: the
[web monitor](../../GLOSSARY.md#web-monitor) of spec
[#1300](https://github.com/jackgeek/climon2/issues/1300). A user starts it
with `c2 web` or `c2 w`; the CLI runs it from its own version folder with
the arguments it was given, as it runs the relay. Nothing else starts it. It
runs in the foreground, with or without a terminal, until a signal stops it.

So far it starts, listens and stops
([#1325](https://github.com/jackgeek/climon2/issues/1325)), keeps a log
of its start, its stop and each day it runs
([#1326](https://github.com/jackgeek/climon2/issues/1326)), and serves the
files of its page, which are compiled into it
([#1329](https://github.com/jackgeek/climon2/issues/1329)). The page shows an
empty terminal. Every other request gets one fixed refusal. The request
checks and fixed headers, pairing, sessions, the rest of its records and its
limits arrive with later tickets of the specification.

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

It then records the start, prints one line that names each address
([Records](#records)), and serves on one thread.
Nothing in the loop waits on one connection. A connection is read only when
it has bytes; once its request's first line and headers are whole
(`httparse`), it gets a file of [the page](#the-page) or the fixed
`404 Not Found`, and the web monitor ends its side when the answer is
written. An answer is written only as fast as the connection takes it, and
its body is the compiled-in file itself, never a copy. A client that ends
its side once it has asked still gets its whole answer. A request that is not
HTTP, or whose first line and headers pass 32 KiB, gets no answer. At most
64 connections are held at once: the newest takes the place of the oldest.
One turn of the loop reads at most 64 KiB from a connection, writes at most
64 KiB to it, and admits at most 64 new ones from a listener, so no
connection keeps the web monitor from the others or from its stop.

Each turn of the loop reads the clock once, at its start
(`src/clock.rs`), and does what is due at that time. So far that is the
"still running" record: one at the normal level for every 24 hours the web
monitor runs, naming the hours (`src/running.rs`).

Ctrl+C, a termination signal or a hang-up stops it with 128 plus the
signal's number: 130, 143 or 129. Any other failure is the climon2 error
code, 125, with one line on stderr.

## Records

Every record of the log and every line on the terminal comes from one place,
`src/records.rs`. A later ticket adds its own there.

**The log** (`src/log.rs`) is one file for each run, under the `web` role, in
the climon2 home's `logs/general` folder, as the relay's go under `relay`. It
has the 8 MiB cap, the owner-only permission, the seven days and the UTC
times of every climon2 log. So far it holds, at the normal level:

| Record | Fields |
|---|---|
| `web monitor started` | `version`; `listen`, the addresses; `settings`; and the release's own limits: `visitors_most` and `request_head_bytes_most` |
| `web monitor still running` | `hours` |
| `web monitor stopped` | `status`, and `cause`: `Ctrl+C`, `a termination signal` or `its terminal closed` |

`settings` is one JSON object with the effective value of each setting that
the config registry hands to the web monitor, by its full path
(`src/settings.rs`). A new setting joins it by being handed over. It says
only whether `runtime.directory` is set, because its value is a path of the
user's. A start or a run that fails leaves an error record,
`web monitor failed`, instead of a stop record.

**The terminal** (`src/terminal.rs`) gets plain lines, each with the date and
time in local time: that it listens, and that it stopped and why. When the log
is full, cannot be written or could not be opened, one more line says so,
once for each run, and the web monitor keeps serving.

**Text that a browser supplied** goes through `src/supplied.rs` before it
reaches a record or a line. Control characters are removed, and it is cut to
64 bytes. It is shown in quotes, and a character that would not be seen is
written as an escape. Nothing uses it yet: the first such text comes with
pairing.

## The page

The page is the web view's own TypeScript, with xterm.js 6.0.0 and its fit
addon 0.11.0, unmodified
([ADR 0021](../../docs/adr/0021-web-view-runs-only-its-own-code-and-xterm-js.md)).
Its sources are in `page/`. The built page is eight files:

| Path | File | Stored by a browser |
|---|---|---|
| `/` | The document. It states the build in `data-build`. | Never (`no-store`) |
| `/manifest.webmanifest` | The web app manifest. | Never (`no-store`) |
| `/assets/main.<hash>.js` | The one script, with xterm.js bundled in. | One year, `immutable` |
| `/assets/main.<hash>.css` | The one stylesheet, with xterm.js's. | One year, `immutable` |
| `/assets/JetBrainsMono-Regular.<hash>.woff2`, `/assets/JetBrainsMono-Bold.<hash>.woff2` | The terminal's font, JetBrains Mono 2.304, unmodified. | One year, `immutable` |
| `/assets/icon-192.<hash>.png`, `/assets/icon-512.<hash>.png` | The icons. | One year, `immutable` |

`<hash>` is the first 16 hexadecimal digits of the file's SHA-256, so a
changed file has a new name. The **build** is 16 hexadecimal digits of a
SHA-256 over every built file: the same sources give the same build, and a
change to any file gives another. `climon2_web::BUILD` holds it.

`GET` and `HEAD` are answered, and only for a path that is one of these
byte for byte: no path is decoded, shortened or completed, and a path
followed by a query is refused. The document, the manifest, the script and
the stylesheet also have a Brotli and a gzip copy, made at build time. A request whose
`Accept-Encoding` names `br` or `gzip`, with a weight other than zero, gets
that copy, Brotli first. Nothing is compressed while serving.

### How it is built

Cargo builds the page when it builds this crate (`build.rs`, `builder/`). No
built file is in the repository.

1. **Bun.** The build runs one Bun: the release that `pins/bun.txt` names,
   with the SHA-256 of its archive and of the program inside for each
   platform. With no such program in the cache, the build downloads the
   archive with `curl`, checks it, unpacks it with `unzip`, checks the
   program, and keeps it in `climon2/bun` under the user's cache folder
   (`CLIMON2_BUN_CACHE` names another). `CLIMON2_BUN` names a program to
   use instead, and nothing is downloaded. The program's hash is checked
   before every use, wherever it came from, and one that differs is never
   run.
2. **A copy.** The page's sources are copied under Cargo's output folder,
   and everything happens there. The source tree is never written, and a
   `node_modules` folder beside the sources is never read.
3. **Packages.** `bun install` takes exactly the versions and hashes of
   `page/bun.lock`, and fails if the lockfile and `package.json` disagree.
   No package's install script runs.
4. **The bundle.** `page/build.ts` bundles the script and the stylesheet
   and minifies them. It fails unless every bundled file is one of the
   page's own sources or a file that `pins/xterm.txt` pins by SHA-256. The
   script and the stylesheet start with the licences of what they include.
   A source map is written beside the build, outside what is served.
5. **The table.** The build script writes each served file, its content
   type and its compressed copies into a table that `src/page.rs`
   includes. A file of a kind with no agreed content type fails the build.

Two builds of the same sources give the same files, byte for byte.

## What it promises, and what it does not

- It listens on loopback only, and no setting names another address.
- It answers with a file of its page or with one fixed refusal, and no
  answer repeats anything the request held.
- The page it serves is the one compiled into it. No argument, setting,
  environment variable or file makes it read a page file from disk.
- It serves no source map.
- The page's answers do not yet carry the fixed security headers, and the
  requests are not yet checked for their host or origin
  ([#1331](https://github.com/jackgeek/climon2/issues/1331)). The document
  does not yet state a hash of its script and stylesheet
  ([#1367](https://github.com/jackgeek/climon2/issues/1367)).
- The pins say which Bun and which package files a build uses. They do not
  say that those files are free of faults: that rests on their publishers,
  and on the review that each upgrade gets.
- The same Bun release is pinned for each platform, but nothing here
  proves that two platforms build the same bytes. A build is compared only
  with another on the same machine.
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
No page is built for a Windows target: `pins/bun.txt` pins no Bun for
Windows, and the table compiled in there is empty.
[#1433](https://github.com/jackgeek/climon2/issues/1433) builds it there.

## Dependencies

Its third-party crates are the closed list of
[ADR 0024](../../docs/adr/0024-web-monitor-links-a-closed-list-of-crates.md):
`httparse`, `serde_json` and `tracing` so far, and `sha2` for its build
script, which checks the pinned Bun with it. It never depends on the virtual terminal
crate, Ratatui or the relay. The architecture guard
(`xtask/tests/architecture.rs`) holds all of it.

The page's own packages are `@xterm/xterm` and `@xterm/addon-fit`, and
`page/package.json` lists nothing else. Their licences, and the font's, are
in `pins/THIRD-PARTY-NOTICES.txt`.

## Tests

- Unit tests sit beside the code. They bind only ports the system picks,
  through the same loopback seam.
- `tests/web.rs` runs the executable in a test home: its arguments, its
  exit statuses and what it prints.
- `tests/bun.rs` and `tests/page.rs` include the build script's own modules,
  so they test the code that `build.rs` runs. The first holds the pin: a
  program is fetched once, and one whose hash differs is refused wherever it
  came from. The second builds the page with the pinned Bun, for the
  Contract part of WREQ-18: two builds agree and a changed file gives
  another build and name; only xterm.js and its fit addon are bundled; a
  packaged file that is not the pinned one fails the build; no install
  script runs; the source map is built and not served; the notices hold the
  licences; and the running executable answers every file and compressed
  copy of a fresh build, byte for byte.
- The scenarios of the
  [acceptance documents](../../docs/for-humans/behaviour/web-monitor/README.md)
  run it through `c2 web` in a package: `crates/climon2-e2e/tests/web.rs`
  (WREQ-01, WLIFE-01, WCMD-08 for `c2 web`, the "still running" record of
  WLOG-01, and WLOG-06) and `crates/climon2-e2e/tests/web_page.rs` (WREQ-15, except
  the notification worker's script, which does not exist yet, and the Web
  part of WREQ-18).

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
| WLOG-06 Web: with the log full and its file then taken away, and with a log that the operating system refuses to write, the terminal says so once and the web monitor keeps serving | `wlog_06_a_full_log_is_told_once_and_c2_web_keeps_serving`, `wlog_06_an_unwritable_log_is_told_once_and_c2_web_keeps_serving` (`climon2-e2e/tests/web.rs`) |
