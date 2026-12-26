# climon2-measure

The test-only PERF-01 measurement harness
([#121](https://github.com/jackgeek/climon2/issues/121)), never shipped. It
measures how the monitor uses resources on the **exact candidate archive**,
against standalone clients doing equivalent work, and records each platform's
qualified library requirements. See the acceptance matrix's
[PERF-01](../../docs/for-humans/behaviour/monitor/acceptance.md) workload.
It also measures monitor links' LIM-13
([#519](https://github.com/jackgeek/climon2/issues/519); the
[monitor-link acceptance criteria](../../docs/for-humans/behaviour/monitor-link/acceptance.md)):
a relay flooded by remote sessions while its hub monitor reads slowly. See
[The relay flood](#the-relay-flood-lim-13). And it measures the TUI redo's
drawer fades (#860, [#946](https://github.com/jackgeek/climon2/issues/946)):
see [The drawer fades](#the-drawer-fades-chr-12). Last, it measures the web
monitor ([#1430](https://github.com/jackgeek/climon2/issues/1430), WMEAS-01 to
WMEAS-03 of the
[web monitor's acceptance criteria](../../docs/for-humans/behaviour/web-monitor/acceptance-commands.md#measurements)):
see [The web monitor](#the-web-monitor-wmeas).

The harness drives the monitor's
[large sessions drawer](../../docs/for-humans/behaviour/monitor/sessions-drawer.md),
which replaced the selector, and a hub monitor's links dialog. It finds them
on the host screen with the readers the packaged suites use
(`climon2-test-term`'s `drawer` and `dialog`). It finds the header, the small
drawer and toasts with `look`, which the monitor's own unit tests hold to the
frames they draw, so a change of the look fails a fast test and not a
measurement ([#1920](https://github.com/jackgeek/climon2/issues/1920)).

```sh
cargo xtask dist
cargo xtask measure --archive target/dist/climon2-0.1.0-linux-x86_64-gnu.tar.gz \
  --out target/measure/local --geometry 80x24
```

`cargo xtask measure` builds this package in release mode and runs
`climon2-measure run` with the same flags:

| Flag | Meaning |
|---|---|
| `--archive <file>` | The exact release archive for this host's platform, `.tar.gz` or, on Windows, `.zip`. It is installed by its own `install --dir` (`install.exe --dir --no-modify-path` on Windows); nothing is rebuilt or substituted. |
| `--out <dir>` | Where `report.json` (every sample) and `report.md` (the summary) are written, after every case. |
| `--seconds <1..=600>` | Each scenario's window, 60 by default: the owner's decision. **A shorter window is for local proof only**; the report's environment then says `REDUCED ... not qualification evidence`. |
| `--geometry <80x24\|200x60\|500x200>` | Only these geometries (repeatable; default all three). The workflow runs one per job. |
| `--only <text>` | Only cases whose ID contains the text, such as `/10/one-release/` or `LIM-13`. |
| `--with-browser` | Also measure the web monitor's page in Chromium. `cargo xtask measure` fetches the [page tests'](../../docs/for-humans/development.md#page-tests) pinned Node, Playwright and browsers the first time and gives the harness their folder as `--browser <dir>`. x86-64 GNU/Linux only. Without it those cases are recorded `not run`. |

Its exit status is 0 when every selected case ran, **whether or not targets were
met**: a missed target is a failed Measure case in the report, which needs the
owner's written disposition, and #122 blocks qualification until then (owner,
2026-11-16). A harness error (a client that never starts, typed input that
never echoes during setup, an archive that does not install) leaves that case
`not run` with the error and makes the exit status 1.

## Where it runs

The [Measure workflow](../../.github/workflows/measure.yml) runs on hosted
`macos-15`, `macos-15-intel`, `ubuntu-24.04` and `windows-2025`, one job per runner and
geometry, on release candidates (the Release workflow calls it for `-rc.N`
tags, without gating publication) and on manual dispatch, which builds the
candidate artifacts itself. It never runs on pull requests. Each job uploads
`measure-<runner>-<geometry>` and appends its `report.md` to the job summary.

## On Windows

The harness runs the same cases on Windows (#388), with these differences:

- **Outside every job.** A session daemon must leave the job its `c2 exec`
  runs in, and the `windows-2025` runner's job, like cargo's, refuses
  breakaway. A run that finds itself in a job starts itself again outside
  every job through WMI, as `climon2-test-term`'s Windows relay does for the
  tests, and passes on that run's output and status.
- **Each user** has its own short `LOCALAPPDATA` (`climon2-test-term`'s
  `local_app_data`), so its sessions' socket paths fit, and its own
  `CLIMON2_HOME` and `USERPROFILE`. Every `c2` it runs has a console no one
  sees.
- **Sampling** reads `GetProcessTimes`, the working set, the handle count
  and a Toolhelp process snapshot. Handles stand for descriptors: a client's
  connection adds three to its daemon. The first daemon to make a home's
  runtime folder holds more handles than those after it, so each daemon's
  own count before any client is its baseline there, and a daemon started
  later is judged by the mode. A child keeps its dead parent's process ID,
  which Windows then gives to a new process, so a process that started before
  the one its parent ID names is no descendant of it (#1213).
  The monitor's and a client's own counts are
  the last process of the chain the launcher starts and waits for: `c2.exe`,
  the CLI, then the monitor or the client.
- **Stopping** a daemon is `NtSuspendProcess`, resuming it
  `NtResumeProcess`; attention is asked through a named pipe in place of a
  FIFO.
- **Escape** is pressed as the host's key and followed by `z`: the monitor
  holds a lone Escape until the next key (INP-02), and the pseudoconsole
  drops the focus report that ends that wait on Unix. The global action is
  timed from the Escape, and the `z` reaches the session, which discards it.
- **A standalone client is ready** once its session's start line shows: a
  pseudoconsole does not show whether the client reads its input raw.
- **The environment** gives the Windows version and build as `ver` prints
  it, and the runner image as `ImageVersion`.

## The matrix

Cases (`matrix.rs`) are `PERF-01/<geometry>/<sessions>/<releases>/<scenario>`:
geometries 80x24, 200x60 and 500x200; 1, 10 and 100 sessions, except that at
500x200 the largest case offers 100 and records the admitted count as the
measured capacity (owner, 2026-11-15, #166); one release and ten mixed
releases; eight scenarios. Each case runs:

1. one `c2 monitor` at the default limits;
2. if the defaults admit fewer sessions than an exact population offers, the
   monitor again with the disclosed sufficient configuration
   `{"memory":{"total_bytes":2147483648}}` (the record keeps both);
3. the owner's baseline: one `c2 attach` per session, each in its own
   terminal of the same geometry.

Sessions run this package's `workload` command: titled `s001`..., reporting
OSC 7501 `working`, writing lowercase lines at the scenario's fixed rate (720
B/s per unselected session for background output, 262144 B/s from the selected
`s001` for sustained output, otherwise silent), discarding typed input. Typed
probe tokens are uppercase, so only the terminal's echo can show them.

| Scenario | What happens in the window (once a second unless stated) |
|---|---|
| passive-idle | Nothing; only sampling. |
| background-output | Input probe on `s001`; sessions list and Escape every 5 s; every 5 s the next unselected session that has not yet done so reports attention (toast shown, its text shown, toast gone), then works again: a monitor toasts each attention episode once. |
| cold-warm-loading | The client(s) start, until every session is connected, then exit (prefix+x) or detach, repeatedly; the first start is cold. |
| restoration-switching | Select the next session through the large sessions drawer's search and a click on its row, until the header names it and its restored start line shows; sessions list and Escape every 5 s. |
| selected-sustained-output | Sessions list and Escape; at the start a heuristic session `h001` arrives, titled, and falls silent, until its attention toast shows (STA-02). Typed input is not probed: its echo scrolls away between frames. |
| reconnect-storm | Every 15 s from the fifth: every daemon stopped for 3 s (sessions list probed meanwhile), then resumed, until typed input echoes (recovery); input probes otherwise. |
| continuous-arrivals | Every 2 s a new session `aNNN`, until a client is connected to it (standalone: a new attach for it); input probes. |
| stalled-newer-starts | A tenth more newer sessions (at least one) are stopped from the start; input probes; sessions list every 5 s. |

Limits that do not admit every session leave the rest listed as `Awaiting
resources`, labelled by their command lines and with nothing to show. Such a
run switches only among the admitted sessions and asks only those for
attention. A new session would not be admitted either, so its arrival and the
status sampler are not probed. `report.md` then says `not measured` with the
probes left out, in that run's outcome, whatever the case's outcome is: at
capacity, admitting fewer is expected and is no finding (#1220).

A switch can stop at the drawer opening, its search, the session's row, the
host sending the click, the status drawer naming the session, its start line
showing, or the drawer closing. Opening and finding the row are each given
5 s, the others 60 s: a switch slower than 5 s is a measured stall. The row to
click is read only from a whole frame, once the drawer's cursor shows: while a
frame is still arriving, the rows under its search are the frame before's
(#1228).
`report.md` says how many stopped at each step, and `report.json` keeps each
session and step under the run's `gaps`.

Ten mixed releases are recorded `not run`: no ten-release mixed-version
fixture exists yet (owner question on #121).

## The relay flood (LIM-13)

After each geometry's PERF-01 cases come two LIM-13 cases,
`LIM-13/<geometry>/<sessions>/relay-flood`, with 10 sessions and with the
geometry's largest PERF-01 population (100, or the 100 offered for capacity at
500x200), all of the candidate release. Half the sessions, rounded down, are
remote, in place of local ones:

1. The newer half, `r006`... for 10 sessions, run in a second isolated user's
   home and write 262144 B/s each, the sustained rate. The rest,
   `s001`..., are local and write at the background rate.
2. That user runs `c2 relay --listen 127.0.0.1:0` at the default
   `relay.limits`. The case's hub monitor pairs with it as `c2 monitor pair`
   does, with the PIN its pair box shows, and names it `r`: its chip then
   leaves the sessions drawer's rows room for the titles the harness finds
   sessions by, beside the widest status on 80 columns. The host name the
   relay suggests can be 64 bytes long and leave none (#1214).
3. The hub monitor dials a loopback forwarder in the harness rather than the
   relay. The forwarder carries the hub monitor's bytes at once and the
   relay's at 65536 B/s, a quarter of one remote session's output, with a
   burst of a tenth of a second's worth: the
   hub monitor reading slowly, as the relay sees it.
4. The monitor runs alone, at the default limits: a remote session has no
   standalone client to compare, and LIM-13 sets no target, so no repeat
   with a sufficient configuration runs.
5. A session daemon sends its display only to the client that controls the
   session, so passive streams carry little. The hub monitor therefore
   starts with the first remote session selected, and so controlled, and
   every fifth second selects the next remote one through the large
   sessions drawer (a switch probe). Two seconds after each, its links
   dialog opens and closes (a links-dialog probe). In the other seconds the
   sessions list opens and closes.
   Typed input is not probed: its echo scrolls away between frames.

A remote session counts as connected as a local one does: while its daemon
holds more descriptors than with no client. The relay's client holds them for
the hub monitor. So the run's offered, admitted and backlog totals, and its
daemon usage, count remote sessions as local ones.

The run also records the relay:

- its process tree's processor time, resident memory, threads and
  descriptors, sampled with the others;
- its `relay.limits.memory.total_bytes`, the default 268435456;
- the bytes the forwarder carried from the relay to the hub monitor;
- how many remote sessions had a client once the hub monitor was ready;
- from the relay's general log at the window's end, before the hub monitor
  leaves and so ends every stream, how many session streams opened, fell
  behind and ended. The log does not say why a stream that did not fall
  behind ended. Its daemon no longer ends one that left more than 16 MiB of
  output unread
  ([ADR 0027](../../docs/adr/0027-a-client-that-falls-behind-is-restored-not-dropped.md)).

A relay flood fails only when the relay's resident memory rises above its
memory total, or when no remote session had a client at all. Latency, the
admitted count and the stream counts are recorded with no target.
`report.md` gives each relay a row under "Relays", and `report.json` keeps
it under each run's `relay`.

LIM-13 runs on macOS and Linux. Windows skips it, as the owner decided: the
harness leaves the relay floods out of the matrix there, and `--only LIM-13`
selects no case.

## The drawer fades (CHR-12)

#860 asks that, at the frame cap, on a 500x200 host with 100 sessions,
drawer fades stay cheap, and that they are skipped when a frame overruns.
The monitor paints at most `monitor.limits.ui.fps` frames a second (the
frame cap). Since #911, once a frame takes longer than that interval while
a drawer change is under way, the change's fades are skipped until no change
runs; the monitor's log says `frame overran; fades skipped until the change
ends` once per change.

After 500x200's relay floods comes one case,
`CHR-12/500x200/capacity/drawer-fades`, of 100 sessions offered, each
writing at the background rate (`s001` too, so the cells the drawer covers
hold text). It runs the monitor three times:

1. on a host that answers the colour queries (grey 200 on black), at the
   default limits, 30 fps;
2. the same with the disclosed `{"ui":{"fps":120}}`, the highest cap;
3. on a host that answers none, at the default limits, where nothing fades:
   the baseline cost.

Each run selects `s001`, focuses the small drawer with `Ctrl+S`, then once a
second opens the large drawer with `/` and closes it with `Escape`: its text
fading out before it goes.
Each change is a `drawer-change` sample (a designed 100 ms, not a stall),
timed from its key until its end state shows with nothing faded: the large
drawer drawn whole, or the small drawer at its resting width. One host row,
a quarter of the way down, is watched for a faded cell (one drawn in a
direct colour), and after each change the monitor's log is read for an
overrun.

Only the first run sets a target: no change may overrun (fades not cheap),
and some change must show a faded cell. The other runs are recorded with no
target. `report.md` gives each run a row under "Drawer fades", and
`report.json` keeps it under each run's `fades`. The skip itself is proven by
the monitor's pure tests; a measurement from outside cannot see which frame
overran.

## The web monitor (WMEAS)

After 200x60's relay floods come four cases of one `c2 web` of the candidate at
the default limits:

```sh
cargo xtask measure --archive target/dist/climon2-<version>-linux-x86_64-gnu.tar.gz \
  --out target/measure/web --geometry 200x60 --only WMEAS --with-browser
```

`--only WMEAS-01`, `WMEAS-02` or `WMEAS-03` runs one of them. WMEAS-01 needs no
browser.

- **`WMEAS-01/200x60/16/web-views`**: 16 sessions write 12,000 lines and then
  262144 B/s each. 16 web views connect at once, each shows one of them and
  stays for the window. Pass mark: the process tree's resident memory never
  rises above `memory.total_bytes`, and all 16 still show their session at the
  end.
- **`WMEAS-01/200x60/100/web-room`**: the terminal monitor runs on 100 silent
  sessions. Then a web monitor is given three web views, and after them 100
  silent sessions. Pass mark: the web monitor admits at least 92
  sessions. The owner decided on 2026-12-26 that this is enough
  ([#1430](https://github.com/jackgeek/climon2/issues/1430)); the terminal
  monitor's number, 97 then, stands beside it in the report.
- **`WMEAS-02/200x60/2/web-typing`**: one key at a time is typed in a page for
  the window. Then a second browser shows a session that writes 262144 B/s, and
  the first page is typed in for another window. No pass mark.
- **`WMEAS-03/200x60/1/web-load`**: the page is loaded again and again for the
  window, with nothing in the browser's cache. Each load goes to the session
  shown last, which wrote 12,000 lines. No pass mark.

What the numbers mean:

- **The limit has no allowance.** Tracked memory is not resident memory, but no
  measurement of the monitor has set how much more a process may hold, and
  LIM-13 gives the relay nothing. A process above the limit is a finding for
  the owner. Do not add an allowance here to make it fit.
- **Full history** is all the monitor library keeps. 12,000 lines are more than
  its 10,000 rows, and at 200 columns
  `memory.history_bytes_per_session` cuts them to about 3,500 rows.
- **The web views of WMEAS-01** are browser stand-ins (`climon2-test-term`'s
  `browser_signin`). They acknowledge all they are sent at once and draw
  nothing.
- **The delays** are taken in the page, by the browser's own clock. A key's
  delay runs from the key event's time to the change of the row's text in the
  document, in the frame that draws it; a load's from the start of the
  navigation to the change that shows the session's last line. The screen's own
  delay is not in them. A key that shows nothing within 5 s, or a load within
  60 s, is counted as never completed.
- **The size sent** is what Chromium counts over the network: the page's files,
  compressed and with their headers, and the payloads of the socket's messages.
- **The load average** over a minute, before and after, stands beside each
  result. A delay measured on a busy machine is not a result.

Windows records all four as `not run`, as the acceptance criteria say. In the
workflow only the `ubuntu-24.04` job at 200x60 has the browser. The driver of
the browser is `src/harness/web/page.js`; it judges nothing, and no test covers
it but a run.

## What it records

`report.md` declares the environment (OS, architecture, hardware, runner,
candidate archive and its SHA-256, release, configuration and descriptor
limit, workload and rates, window, sampling and latency methods), then the
failed Measure cases with each finding, the qualified requirements, and one row
per run. `report.json` keeps every latency sample.

- **Processor and memory.** Every 250 ms (`sampler.rs`): processor time,
  resident memory, threads and descriptors of the client process trees (the
  monitor, or every attach client) and, separately, of every session daemon;
  procfs on Linux, `proc_pidinfo` on macOS, process queries on Windows
  ([On Windows](#on-windows)). Usage is processor time over wall
  time, and summed resident memory's mean and maximum.
- **Attributable components.** On Linux, the monitor's resident memory by
  mapping at the end of the window: its image, client library images, other
  libraries, anonymous memory (heap and stacks) and other files, and the
  number of client library files mapped (retained releases).
- **Admission and backlog.** A session counts as connected while its daemon
  holds more descriptors than with no client; the admitted count once no
  further client connects for 5 s, and the most sessions still waiting.
- **Latency** (`evaluate.rs`), from the probe's keys or trigger to the first
  host bytes or screen state that show the result on an emulated host terminal
  (`climon2-test-term`): input (echo round trip, an upper bound on dispatch),
  sessions list (Ctrl+G until the large drawer starts to slide in; its
  designed 150 ms slide is not latency), global action (Escape, until it
  starts to slide out), links dialog (Ctrl+L until it is drawn), attention
  (until the toast starts to show, its top-left corner drawn: the redesigned
  toast rings its bell only after its 400 ms border draw, so the bell no
  longer marks it), exit start (prefix+x until the host leaves the alternate
  screen), switch, readiness, arrival, recovery, toast text and toast gone
  (NOT-02), the status sampler (STA-02) and drawer changes (#860). Input,
  sessions list, global action, links dialog
  and attention are held to 100 ms at the 99th percentile; any sample of
  250 ms or more, and any try that never completed within 5 s, is a finding
  for diagnosis.
- **Display.** Bytes the host terminals received over the window.
- **Qualified requirements.** Before the cases, the monitor's descriptors and
  threads with 0, 1 and 11 connected sessions give `workers`,
  `instance_descriptors` and `load_descriptors` per session, checked against
  the values embedded in the candidate's library description (read through
  the shared loader) with 25% headroom: measured × 1.25 ≤ embedded (owner,
  2026-11-16). The requirements stay in source; a miss reports the least value
  to embed. Allocation and stack sizes cannot be observed outside the monitor
  process and are reported as not measured.

## Scenario-to-test map

| Case | Test |
|---|---|
| PERF-01 matrix: geometries, populations, capacity at 500x200, releases, scenarios, rates | `matrix::tests::the_matrix_runs_every_evidence_point_and_capacity_at_the_boundary`, `a_geometry_selects_only_its_own_cases`, `output_scenarios_write_at_their_fixed_rates_and_the_rest_are_silent` |
| PERF-01 targets: 100 ms p99 at the limit and one past; stalls of 250 ms; timeouts | `evaluate::tests::a_targeted_probe_misses_only_above_100_ms_at_the_99th_percentile`, `any_stall_of_250_ms_or_more_needs_diagnosis`, `tries_that_never_completed_are_reported`, `a_distribution_ranks_its_samples_by_nearest_rank` |
| PERF-01 qualified requirements: 25% headroom at the limit and one past | `evaluate::tests::a_requirement_needs_25_percent_headroom_below_the_embedded_value` |
| A session that does not start before the qualified requirements leaves none behind | `harness::qualify::tests::a_session_that_does_not_start_leaves_none_behind` |
| PERF-01 Measure case record: a miss is a failed case for disposition; defaults that cannot admit | `report::tests::a_missed_target_fails_the_case_and_standalone_runs_set_none`, `defaults_admitting_fewer_than_offered_are_a_finding_for_exact_populations_only`, `the_report_lists_failed_cases_for_disposition_and_every_run` |
| PERF-01 sampling and attributable components | `sample::tests::usage_sums_processor_time_and_each_ticks_resident_memory`, `a_stat_line_yields_processor_ticks_threads_and_resident_pages`, `smaps_attributes_resident_memory_to_its_components`, `the_running_process_samples_itself` |
| PERF-01 process trees: each process once, whatever the parent links; a reused parent ID on Windows | `sample::tests::a_loop_of_parent_links_is_walked_once`, `a_root_below_another_root_is_counted_once`, `a_process_older_than_its_parent_is_no_descendant`; `sample::platform::tests::only_the_older_process_can_be_the_parent` (Windows); `a_started_process_is_a_descendant_of_this_one` (`tests/binary.rs`) |
| PERF-01 workload rates; NOT-02 and STA-02 triggers | `workload::tests::*` |
| LIM-13 cases: two relay floods per geometry, half their sessions remote, at their fixed rates | `matrix::tests::each_geometry_floods_a_relay_from_10_sessions_and_its_largest_population`, `output_scenarios_write_at_their_fixed_rates_and_the_rest_are_silent` |
| LIM-13 outcome: the relay within its memory total and remote sessions measured; no latency or throughput target | `relay::tests::the_relay_is_held_to_its_memory_total_and_remote_sessions_are_measured`, `the_memory_total_is_read_from_the_relay_limits`, `report::tests::a_relay_flood_is_held_only_to_its_relay_staying_within_relay_limits` |
| LIM-13 record: the relay's row and JSON, and its streams from its log | `report::tests::the_report_shows_each_relay_beside_its_runs`, `relay::tests::the_relay_log_counts_streams_opened_fallen_behind_and_ended` |
| LIM-13 slow reading: the forwarder's pace and both directions; the relay's address and PIN read from its screen | `harness::forward::tests::*`, `harness::remote::tests::*` |
| Selecting a session by its title, even while a stalled session whose command line also matches the search is selected | `harness::drawer::tests::the_row_to_click_is_the_one_labelled_with_the_title`, `a_session_shows_once_the_header_names_it` |
| Clicking a session's row where the whole frame lists it, never where the frame before did (#1228) | `harness::drawer::tests::the_row_to_click_is_read_from_a_whole_frame` |
| Switching only among admitted sessions, and closing the drawer after a try that stopped | `harness::tests::only_admitted_sessions_are_probed`, `harness::drawer::tests::a_switch_that_stops_closes_the_drawer` |
| Probes left out, and switches that stopped, in the report | `report::tests::a_probe_left_out_at_capacity_is_reported_as_not_measured`, `gaps::tests::switches_that_stopped_are_summed_by_step` |
| Finding a remote session at 80 and 200 columns, however long the relay's host name | `harness::drawer::tests::a_relayed_session_is_found_whatever_the_relays_host_name` |
| #860's drawer fades (CHR-12 Measure): one case at 500x200 with 100 sessions; three runs; changes end at their end state with nothing faded | `matrix::tests::the_drawer_fades_run_once_at_the_boundary_geometry`, `harness::fades::tests::*` |
| #860's outcome: no overrun at the default frame cap with colour replies, and some fade shown; other runs recorded without target | `fades::tests::*`, `report::tests::a_fades_run_is_held_to_its_latencies_and_its_fades`, `the_report_shows_each_fades_run` |
| The monitor logs the first overrun of each drawer change | climon2-monitor-tui `screen::covering::tests::the_first_overrun_of_a_change_is_logged` |
| WMEAS-01 (supplement, #1430): its cases, and its limits at the memory total and a byte above it, a lost web view, and room for 92 sessions but not 91 | `matrix::tests::the_web_monitors_cases_run_once_at_200x60`, `web::tests::the_web_monitor_is_held_to_its_memory_total_with_every_web_view_shown`, `web::tests::web_views_leave_room_for_92_sessions`, `web::tests::a_viewer_acknowledges_what_it_is_sent` |
| WMEAS-02 and WMEAS-03 (supplement, #1430): not run on Windows or without a browser; no delay is a finding; the report and the lines of the browser's driver | `matrix::tests::a_case_that_cannot_be_measured_says_why`, `web::tests::a_delay_in_the_browser_is_recorded_and_never_a_finding`, `web::tests::the_report_shows_memory_beside_its_limit_and_delays_without_one`, `web::tests::the_drivers_lines_are_read` |
| Command line | `args::tests::*`; xtask `measure::tests::measure_runs_the_release_harness_with_the_given_flags` |
| Workflow placement (release candidates and dispatch, three runners, not on pull requests, not gating publication) | `xtask/tests/workflows.rs` |

The measurements themselves (NOT-02, STA-02, LIM-06 and PERF-01 Measure
cases, monitor links' LIM-13, CHR-12's drawer fades and WMEAS-01 to WMEAS-03) are the workflow's reports on the candidate
artifacts, not workspace tests.
