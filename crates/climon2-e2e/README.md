# climon2-e2e

The default macOS and GNU/Linux packaged acceptance tier (#38), using the public installer,
the PATH launcher, real sibling binaries and `climon2-test-term` PTYs.
On Windows only the test files of the packaged web monitor build
([#1433](https://github.com/jackgeek/climon2/issues/1433),
[#1435](https://github.com/jackgeek/climon2/issues/1435),
[#1436](https://github.com/jackgeek/climon2/issues/1436),
[#1437](https://github.com/jackgeek/climon2/issues/1437),
[#1439](https://github.com/jackgeek/climon2/issues/1439),
[#1440](https://github.com/jackgeek/climon2/issues/1440)): `web_windows.rs`,
`web_windows_notifications.rs`, and the files every platform runs that
[Windows quality](../../docs/for-humans/windows/quality.md#the-web-monitors-page)
lists. `tests/windows/mod.rs` gives them there what
`tests/support/mod.rs` gives them elsewhere, and a session that runs a few
lines of bash elsewhere runs a program of `tests/windows/programs.rs` there.
There are no nested Cargo builds, ignored packaged tests, test retries, or shortened
production deadlines. A client discards keys typed during a restoration, the detach
keys excepted (#2213), which every grant starts (a new attachment, take control or hand-back), and nothing on the screen
marks its end, so typed input is ordered by observed output:
before input that must reach the session, `type_until` retypes a harmless command
until its output (or echo) appears, and the input itself is then sent exactly once.
That orders the input; it does not retry an assertion. Where typing would only end
the command, the command instead waits for an acknowledgement file the test creates.
A command that cannot answer a harmless key, because it records every byte or any key
ends it, answers an acknowledgement file with output instead: created only once the
client shows restored output, the file's answer is live output, which a client writes
only after its restoration.
Each scenario has an isolated HOME and climon2 home;
normal completion checks owned processes, session metadata and runtime sockets.
Logs intentionally survive until the isolated home is dropped.

```sh
cargo test --workspace --locked
```

Cargo builds every workspace binary through its integration target. Tests find
siblings using `bin_path`; a missing binary fails rather than invoking Cargo.
Ordinary scenarios share only an immutable installer-built executable layout;
data homes and mutable installation scenarios never share state. Cleared child
environments preserve only the harness controls and inherited
`LLVM_PROFILE_FILE`, including for the installed instrumented executables.

Interactive shells are GNU bash 5.x only. `controlled_bash` uses
`CLIMON2_TEST_BASH`, else `/opt/homebrew/bin/bash`, else `/usr/local/bin/bash`,
or Linux `/bin/bash`, and never macOS `/bin/bash`; anything other than bash 5.x is rejected. A missing
bash 5 fails CI and is explicitly reported as a local skip. `/bin/bash` remains
on macOS only for non-interactive `-c` helpers and fixture scripts; `install.sh`
compatibility with `/bin/bash` 3.2 is tested in `xtask/tests/install_script.rs`.
Vim and less are the actual `/usr/bin` applications.

## Exact final archive

```sh
CLIMON2_E2E_ARCHIVE="$PWD/target/dist/climon2-0.1.0-macos-universal.tar.gz" \
  cargo test --workspace --locked
```

The value is an exact `.tar.gz` file, not a directory or download URL. Tests
validate its exact versioned payload, extract it, and execute **that archive's
`install --dir …`**. No archive binary is rebuilt or replaced with a Cargo
sibling. Fixtures remain test-only sibling binaries, not shipped programs.
The smoke scenario leaves `CLIMON2_LOG` unset and checks the actual installed
release's logs contain no DEBUG or TRACE records.

On Linux use `climon2-0.1.0-linux-x86_64-gnu.tar.gz` instead. Archive payload
validation requires the host platform's suffix; a Darwin archive cannot stand
in for Linux runtime qualification. See [distribution](../../docs/for-humans/distribution.md).

Internal-only fault injections (including the CLI's `CLIMON2_CLI_HOLD`, the
daemon's `pty-write` and `pty-write-partial`, and the monitor's
`CLIMON2_MONITOR_FAULT=draw`, `poll`, `discovery` and `release`) and the explicitly synthetic client-invocation
fixture are debug-sibling scenarios, not applicable to an unmodified no-hooks
archive. All black-box terminal, lifecycle, missing-client, privacy, logging and
raw-socket cases run against the archive. A removed client is restored by
renaming the same archive binary, never by rebuilding/substituting it.
The archive's session daemon has no controllable status clock
(`CLIMON2_DAEMON_CLOCK`), so the monitor's real-session status order case
returns early in archive mode, and its other real-session cases expect the
status the daemon's own heuristic settles on (a session whose title changed
needs attention ten quiet seconds later) instead of the frozen clock's Idle.
The monitor's real-session scenarios of #108-#110 and #266 do not depend on
that clock, so they run against the archive too: each of their sessions
reports a root OSC 7501 `working` at start, which holds its status at Running
on any clock (explicit detection; typed input's user work returns to it), a
session that must stay Idle reports `clear` instead, and a scenario with
several sessions starts the monitor empty, so the first session to appear
is the initial selection whatever the statuses. Only the restoration
scenario (`keys_and_resizes_during_a_restoration_reach_no_session`), which
holds the daemon with its `CLIMON2_DAEMON_HOLD` test hook, and the resize
scenario (`keys_and_a_prefix_typed_around_a_host_resize_reach_the_session`),
which holds the interface's clock, also return early in archive mode.

From release two, set `CLIMON2_E2E_PREVIOUS_ARCHIVE` to the actual published
previous release archive for that platform as well. The compatibility gate starts its real
client/session before installing the current archive into the same executable
home, then both CLIs list both versions and both clients deliver command exit
statuses. With no prior archive, the first-release gate explicitly reports that
no compatibility evidence was fabricated.

### Test hooks in archive mode

A test that sets a test hook must also say what it does against an archive,
whose binaries ignore every hook. `cargo test -p xtask --test test_hooks`
enforces this. It treats as a hook every `CLIMON2_*` name that crate code
under `crates/*/src` holds only behind the `test-hooks` feature. It then fails
on every test here that sets a hook (directly, or through a helper, constant
or shell line), unless the test or a helper on that route calls `archive()`
or reads `CLIMON2_E2E_ARCHIVE` itself. A helper that sets a hook only inside
`if let Some(..) = parameter` sets it only for callers that pass something
other than `None`. A test passes the guard by returning early or expecting
the archive's behaviour (LOSS-07, 5ce07dcc), or by getting the effect in a
way that works in both modes (PAIR-08 and AUTH-03 restart the hub monitor
instead of moving its clock, ef4a51d5). A helper whose hook only steadies a
value its callers do not depend on gives the hook only outside archive mode.

## Waiting on effects

Wait on the effect a step's assertion reads. Never wait on an earlier log
line, or on part of a frame that is still being drawn. A process logs a line
when it reaches a point, and may still write the store, the file or the rest
of the frame after that. A test that reads as soon as the line appears races
the writer and loses on a slow or loaded runner. Each of these cost a CI
failure:

- #572 (STO-03, `forget.rs`): the hub monitor logs how a "not paired" dial
  ended before it marks `forgotten_by_relay` in `relays.json`. The scenarios
  waited for that line, then read the mark as false. They now also wait for
  "not dialled again", which is logged once the mark is written.
- #576 (AUTH-03, `support/pair.rs`): the relay draws its key bar last in a
  frame. `press_stop` pressed `s` once the new link's detail row was drawn,
  read a key bar still being redrawn, and never confirmed Stop. It now waits
  for the stop box itself, or for the relay to leave its screen.
- #578 (LOSS-07, `loss.rs`): the test moved the links' clock as soon as the
  proxy accepted a dial, while that dial's opening, timed on the same clock,
  was still running. It now moves the clock only once the strip shows the
  monitor waiting ("next attempt in 55–60s").

Where the effect has no line of its own, poll the store or file itself until
it holds the value, within `TIMEOUT`.

## Library layer

`tests/library.rs` loads the installed client library,
`<executable home>/<version>/libclimon2_client.dylib` on macOS or
`libclimon2_client.so` on Linux, through the test-only `climon2-library-host`
fixture. Given an executable home and a version, the host loads through the
shared validated loader (`climon2_platform::library`, #84), which opens the
library with `dlopen` (`RTLD_NOW | RTLD_LOCAL`), and then calls only the
bootstrap and the returned function table, never Rust calls, static linking or
a mock table. The host prints its observations as JSON, including the loader's
refusal, whether a second load shared the first, every loaded file named like
the client library, and its environment; the tests decide what is correct.
Each host run is bounded; one that outlives its deadline is killed, reaped and
failed. In archive mode the same tests load the exact archive's library, so
the CI archive jobs exercise the arm64 macOS slice and the Linux library, and
release qualification exercises both macOS slices. The exported symbol set is a release check (`xtask`), not a
Library-layer test; the loader's Fault-layer cases are `climon2-platform`'s,
except the macOS decoy found through `DYLD_LIBRARY_PATH` without the bootstrap.

`tests/instance.rs` (#85) drives client instances through the same host's
scenarios (`climon2-library-host <home> <version> <scenario> <json>`), from the
threads the contract names: an owner thread creates, runs and destroys each
instance while the test's main thread shuts it down, drains and releases. The
host is the Library layer's instrumented host: caller startup memory is one
mapping it scrambles and unmaps as soon as `create` returns, an ownership
ledger shows how every handle and delivery was released, a timeline records
each call's thread, and probes compare the process's environment, working
directory, signals and standard streams and the notification descriptor.
On x86-64 GNU/Linux the host also counts the library's heap (#180): it
defines glibc's `malloc`, `calloc`, `realloc`, `free` and `posix_memalign`,
exported dynamically, so the loaded library binds to them. Each allocating
entry is a naked function that passes on its return address, and the host
records each block the library image's own code allocated until it is freed;
glibc's internal blocks are never the library's. macOS binds a library to its
system allocator directly, so there the tests check exact self-consistency
instead: each instance's own changes return exactly to their earlier values.
Expected values come from the native header and contract. Fault cases select
the hooked library's `CLIMON2_LIBRARY_FAULT` and return early in archive
mode, whose release library has no hooks; every other case runs against the
archive's library.

`tests/passive.rs`, `tests/passive_faults.rs` and `tests/passive_admission.rs`
(#93) drive passive monitor connections through the host's `script`
scenario, step by step from the threads the contract names: create, submit,
run, drain, observe, release, snapshot, shutdown and finish, each instance on
its own owner thread. Requests live in caller memory the host scrambles and
unmaps as soon as `submit` returns. `passive.rs` registers with real session
daemons started through the packaged CLI (`c2 exec` of the generic
fixture, held at points by its `await-file` action) and reads their hello
`state` to show that a passive connection never acquires control. The Fault
cases use the host's clearly labelled fake daemon peer, an adversarial
fixture that serves scripted hello and daemon wire revision 1 traffic
(malformed, slow, coalesced, oversized or truncated frames, lost or
late answers, a peer that closes mid-conversation) and records every frame
the library sent, so a replay or an early Open shows. Ordering uses trigger
files and observable completion, never sleeps; every peer wait is bounded and
an expired wait is recorded.

A host's libraries set and check their limits on a clock that stands still
(`library::host` names one of the host's own in `CLIMON2_CLIENT_CLOCK`,
#2167), so no limit, the two seconds for a daemon's hello among them, runs
out because the machine is slow. A scenario that needs a limit to run out
moves that clock from inside the host: the fake peer's `hold_past` lets a
limit pass once it holds what the library waits for, its `pause` sets a
time, and the script's `library_clock` step sets one and waits for the
library's log to say it kept a deadline there, which shows that the library
has set the limit when its daemon is a real one, stopped. A release archive's
library has no hook clock, so there no variable is set and those limits run
out in real time.

`tests/control.rs` and `tests/control_faults.rs` (#94) drive control and
display the same way: interactive Open, Acquire, Input, Resize, Ready and
Focus under the authority the host last drained, against real sessions
whose application (the fixture's `raw` and `echo-until` actions) writes
back every input byte unchanged, and against the fake peer for holds,
losses, mismatches and records out of authority.

`tests/status.rs` and `tests/status_faults.rs` (#95) drive status, Set
viewing and Acknowledge the same way. `status.rs` starts its real sessions
with the daemon's controllable status clock (`CLIMON2_DAEMON_CLOCK`, a test
hook): the host's `clock` step sets it and waits for the daemon to
acknowledge the turn that read it, so each status change happens at an
exact, hand-computed time. Release archives have no hooks, so those cases
return early in archive mode. The passive suites leave `status-v1` out of
their Opens, because a real daemon reports status on its own clock.
`status.rs` also watches ordinary `c2 attach` clients acknowledge
attention (#102): the host runs in a thread beside the test's terminals,
its `await_file` step waits for a file the test creates once a client has
attached or taken control, and its `touch` step tells the test when to act.

`tests/mixed.rs` (#97) runs two releases in one host process. Each test
installs, in its own executable home and with the real installer, the
[second-release fixture](../../GLOSSARY.md#testing) as release 0.0.97 in a
sibling version folder: this build's other executables with the test-only
`climon2-second-release` crate's library and session daemon. The library is
the client library source built with its own release identity and without
the `test-hooks` faults; it has the hook clock alone (`test-clock`), so the
host's still clock holds for both releases' libraries (#2167). The daemon is the daemon library behind a thin main that serves
only 0.0.97 and gives its session's command `CLIMON2_SECOND_RELEASE_DAEMON`;
each test session turns that into its title, so a library relays over
`title-v1` which release's daemon it is connected to. Each release's CLI
starts kept sessions served by its own folder's daemon. The host loads
both releases' libraries through the shared loader (`script` input
`releases`; each `create` step names its `release`) and runs instances of
both at the same time. Releases ship no private dependencies, so
release-relative private-dependency resolution (LIB-01) is not exercised.
The Fault case returns early in archive mode.

## Content fixtures

`examples/capture_content` is the capture command for the monitor link's
[content fixtures](../../GLOSSARY.md#testing) (#518). After `cargo build
--workspace`, `cargo run -p climon2-e2e --example capture_content` records,
for each script this operating system has no file for, a real session (the
generic terminal fixture, whose `print-hex` action writes bytes that are not
UTF-8, or the TUI fixture) behind a packaged relay, driven by a link peer
stand-in hub monitor that sends what a packaged hub monitor of 120 by 30
cells sends. It writes `crates/climon2-link/tests/content/<platform>/` and
never rewrites a file. It is an example, not a test, so no test run records
anything.

`tests/content.rs` replays every recording to a packaged hub monitor through
a link peer stand-in relay (`tests/support/replay.rs`) and checks its
terminal against expectations written by hand from each script. The
stand-in answers each request the recording holds next with what followed it
in the recording, under the hub monitor's own request ID, and any other
request with the plain answer of its kind.

## Session continuity scenarios

Detach and reattach, takeover and hand-back, the take control screen, kill, listing
state, restoration and release are packaged scenarios driven through controlled
bash 5 outer terminals (section 6.1 of
`docs/agents/session-continuity-plan.reviewed.gao.reviewed.md`). Each asserts
the actual exit statuses and ends with `assert_clean()`. Ordering uses
acknowledgement files and observable completion, never sleeps.

Since #101 the installed client executable attaches through its own release's
client library over daemon wire revision 1, the only protocol session daemons
speak after hello since #104 retired the version-private one. These
continuity scenarios and the packaged attach, kill, leave-policy and
termination scenarios run unchanged on it: together they are the COM-01
Monitor parity case and, after the retirement, the COM-01 Contract after
retirement case for `list`, `attach` and `kill`.

## The macOS smoke test and platform scenario

macOS keeps two end-to-end files of its own (#1588, #1660), each built only on
macOS and run against the final archive by the archive job:

- `tests/smoke_macos.rs`, the smoke test:
  `installer_built_bash_smoke_lists_one_session_and_preserves_exit_seven`.
- `tests/scenarios_macos.rs`, the one macOS platform scenario, Apple's vim
  and `less` in a session: `installed_real_vim_edits_and_saves` and
  `installed_real_less_navigates_and_resizes`.

They are all a pull request runs of this crate on macOS, unless it changes a
test file only macOS compiles. A push to `main`, a tag and a release also run
their twins in `tests/packaged.rs` there, with the rest of the crate's tests.

## Specification mapping

Each test also has a specification doc comment in `tests/packaged.rs`, for
session continuity (plan section 6.1) in `tests/continuity.rs`, or for kept
sessions in `tests/kept.rs`.

| Requirement | Named packaged test |
|---|---|
| #16/#21.6/#38 outer/inner controlled bash, arithmetic 42, second PTY list exactly one, outer status 7, empty list and leaks | `installer_built_bash_smoke_lists_one_session_and_preserves_exit_seven` |
| #16/#29 exact literal/empty argv, cwd, whole environment, real initial size/resize/status; #25 TRACE argv/input/environment privacy; continuity 6.1.15 `TERM`/`COLORTERM` overrides, otherwise inherited environment | `installed_generic_fixture_preserves_runtime_contract_and_log_privacy` |
| #16/#29 real nested bash, both GUIDs and depths, independent exit statuses; #139 the nested start waits for Enter with its warning on screen | `installed_nested_bash_sessions_are_both_listed_and_route_exit_status` |
| #16/#20 alternate screen, cursor query replies, SGR mouse, bracketed paste, resize redraw, fixture's final screen survives | `installed_tui_roundtrips_queries_mouse_paste_and_resize_without_reset` |
| #16/#21.10 real vim edits/saves | `installed_real_vim_edits_and_saves` |
| #16/#21.10 real less navigation/resize | `installed_real_less_navigates_and_resizes` |
| #19/#21.7 owned client SIGKILL, real five-second daemon grace/group kill | `killed_installed_client_uses_daemon_leave_policy_and_leaves_nothing` |
| #19/#20 owned command SIGKILL/status 137/descendants | `killed_installed_command_returns_137_and_cleans_descendants` |
| #19/#25/#26 owned daemon SIGKILL, lost-connection/log suffix, real list stale cleanup | `killed_installed_daemon_reports_logs_and_list_reclaims_stale_session` |
| #19/#21.7 named pre-command panic/never-ready, real five-second startup deadline | `debug_hook_startup_panic_and_never_ready_report_and_clean_up` |
| #25/#28 headers, general/session linking, CLI/client PID continuity, daemon parent PID, TRACE/WARN propagation | `installed_log_headers_links_and_filters_survive_exec_handoffs` |
| #20 unrelated malformed/oversized raw peers and pending hello do not starve installed client/list; COM-01 (Contract after retirement): the peer that never sends a hello is closed at its deadline without a byte | `installed_session_survives_raw_socket_abuse_and_pending_hello` |
| ADR 0001/#19/#25 missing version-matched client after Ready, version/log diagnostic, startup owner cleanup | `missing_installed_client_after_ready_is_diagnostic_and_cleans_command` |
| #21.17–20 crash mid-install/recovery while real client remains usable | `debug_hook_mid_install_crash_recovers_without_stranding_live_client` |
| ADRs 0001/0002/#28 controlled side-by-side versions, exact frozen client argv, home/filter environment, current handoff; each wrapper execs a real client kept as `climon2-client` in a folder of its session's release beside that release's library, the second-release fixture's 0.0.97 for the new version (#101) | `controlled_versions_route_their_own_frozen_client_across_current_handoff` |
| ADRs 0001/0002/0005/#26/#39 actual previous/current archive compatibility, no fabricated previous release | `actual_previous_release_remains_live_across_current_archive_install` |
| #19/#25 client panic after exec, diagnostic/log suffix, actual daemon leave policy | `debug_hook_client_panic_after_exec_logs_and_uses_daemon_leave_policy` |
| #25/#39 actual release default INFO-or-above | smoke's `assert_archive_default_levels` in archive mode |
| Test support: a private package installed while another test thread forks still runs at once; only `cp` writes its executable home (ETXTBSY) | `a_fork_during_a_private_installation_leaves_its_executables_runnable` |

### Library layer (`tests/library.rs`, #75, #84)

| Scenario | Named test |
|---|---|
| LIB-01 Library: absolute exact-release load; release text is the version folder name; one stable description; requirements present and within the default `monitor.limits` reservations; exactly the relayed families, every revision-1 family since #98; a second load of the version shares the first, and only that file is loaded | `installed_library_describes_revision_one_with_its_version_identity` |
| LIB-02 Fault (`worker`, `stall-cleanup` and `joined-worker` hooks, #1222): the description states the worker a fault starts, and none otherwise | `installed_library_states_the_worker_a_fault_starts` |
| LIM-04 (#1222): how many sessions the installed library's requirements let the default monitor and relay limits admit, and which limit the next one meets | `default_limits_admit_97_sessions_where_reserved_workers_admitted_55` |
| LIB-01 Library: with copies named by `current`, in the working directory and on ambient search paths (`LD_LIBRARY_PATH`, `DYLD_FALLBACK_LIBRARY_PATH`), the absolute path maps the requested file and only it (the system loader's lookup, which no library change can alter); the library answers from its own image with its own folder's release, not `current`'s | `installed_library_loads_by_absolute_version_path_whatever_current_cwd_and_search_paths` |
| LIB-02 Library: a version folder holding a copy that describes another release is refused as the wrong release, naming the compiled-in release; the copy stays loaded and the release it describes is not substituted; a folder without a library is a missing library and nothing loads | `installed_library_of_another_release_or_none_is_refused_without_substitution` |
| LIB-01 Library, Linux: with `LD_PRELOAD`, `LD_AUDIT`, `LD_LIBRARY_PATH` and `GLIBC_TUNABLES` set, the library loads and all four stay as they were | `installed_library_loads_under_the_users_loader_environment` |
| LIB-01 Library, macOS (#84 owner decision): a copy found through `DYLD_LIBRARY_PATH` is refused as a substituted image, naming both files, and stays loaded | `installed_library_substituted_through_dyld_library_path_is_refused` |
| LIB-01 Fault, macOS (#84 owner decision): an adversarial decoy without the bootstrap is refused, listing every loaded image of the library's file name in load order, the main executable included | `substitute_without_a_bootstrap_is_refused_naming_every_loaded_image_of_its_name` |
| LIB-02 Library: unsupported revisions rejected with a null description; null output storage | `installed_library_rejects_other_revisions_without_a_description` |
| DOC-01: all eleven table entries reject null handles and outputs by the frozen call rules, `submit`'s null request included | `installed_library_table_rejects_null_arguments` |

### Library layer: client instances (`tests/instance.rs`, #85)

| Scenario | Named test |
|---|---|
| LIB-03, LIB-04 and LIB-05 Library: create, run, shutdown, drain to terminal evidence, release, destroy and join; wrong-thread run and destroy, repeated run, busy destroy and release; terminal evidence apart from the cleanup report; every object released through the library | `installed_library_instance_runs_create_run_shutdown_drain_release_destroy_join` |
| LIB-03 Library: failed creates return no handles and leave no descriptor: null arguments, mismatched release, generation, native paths (non-UTF-8 kept, `PATH_MAX` bound) | `installed_library_create_rejects_invalid_identity_and_paths_without_handles` |
| LIB-03 Library: client keys, log path and `CLIMON2_LOG` filter | `installed_library_create_rejects_invalid_settings_and_diagnostics_without_handles` |
| LIB-03 Library: limits it cannot honour, each at its bound (`drain_payload_bytes` must hold a `metadata_record_bytes` record and a `chunk_bytes` Display), never raised or lowered; no descriptor left for the notification and waker descriptors or for the log file (`CM1_RESOURCE_LIMIT`, no log file), one more is enough | `installed_library_create_rejects_limits_it_cannot_honour_and_exhausted_descriptors` |
| LIB-03 and LIM-01 Library, Fault (`worker` hook, #1222): a `max_workers` below the one worker it needs refused, one at it accepted | `installed_library_create_refuses_fewer_workers_than_it_needs` |
| LIB-03 Library and Fault: copies survive unmapped caller memory; lossless native paths; two instances' homes, settings and logs stay their own | `installed_library_instances_keep_their_own_copies_paths_settings_and_logs` |
| LIB-03 Library and Fault: environment, working directory, signals and standard streams unchanged | `installed_library_leaves_environment_cwd_signals_and_streams_unchanged` |
| LIB-04 Library and Fault, Linux `eventfd`: borrowed descriptor, counted once; a scheduled race in which polling sees the stream end while the handle is used before shutdown and after the end, every call succeeding with the same descriptor | `installed_library_notification_descriptor_is_borrowed_and_safe_to_poll_racing_the_end` |
| LIB-04 Fault: allocator pairing, a delivery charged until released, the release returning exactly what the drain charged | `installed_library_charges_a_delivery_until_it_is_released` |
| LIM-02 and LIB-03 Library, x86-64 GNU/Linux: `snapshot`'s current and peak allocation equal the host's own count of the library's heap, after create and once ended, one call at a time after a warm-up lifecycle on the same threads, with logging on (its dispatcher included) and off, and with a `joined-worker` whose `chunk_bytes` block sets the peak (the peaks differ by more than nothing and at most one thread handle, which the standard library allocates outside every allocator) | `installed_library_snapshot_counts_every_allocation_its_instance_holds` |
| LIM-02 and LIB-03 Library, x86-64 GNU/Linux: an instance that opens a passive monitor connection to a fake daemon peer, shuts down after its Response and drains to terminal evidence keeping its deliveries: current allocation equals the host's count with both records unreleased, and the peak the connection set equals the host's, with logging on and off | `installed_library_snapshot_counts_a_passive_connections_allocation` |
| LIB-03 Library: while `a` lives, a whole lifecycle of `b` leaves `a`'s current and peak allocation exactly unchanged | `installed_library_instances_never_change_each_others_allocation` |
| LIB-03 Library: successive instances on one owner thread whose startups differ only in the home's length differ by exactly that many bytes, current and peak | `installed_library_charges_successive_instances_only_for_their_own_differences` |
| LIB-04 Fault: the failure diagnostic only within `event_bytes`, at and one under the bound | `installed_library_queues_the_failure_diagnostic_only_within_event_bytes` |
| LIB-05 Fault: injected panic at the bootstrap and `create` | `installed_library_contains_a_panic_at_the_bootstrap_or_create` |
| LIB-05, LIB-04 and REC-01 Fault: injected panic at `submit`, `notification`, `snapshot`, `drain`, `shutdown` and `run` stops the instance, with no retry from `shutdown` on; a delivery held past terminal evidence alone keeps communication and destroy busy | `installed_library_contains_a_panic_in_a_running_instance_and_stops_it` |
| LIB-04 and LIB-05 Fault: injected panic at `release_delivery`, `release_communication`, `release_control` and `destroy` keeps the object | `installed_library_contains_a_panic_in_a_release_and_keeps_the_object` |
| LIB-05 Fault (`worker` hook): worker completion apart from terminal evidence | `installed_library_reports_worker_completion_apart_from_terminal_evidence` |
| LIB-06 Fault (`stall-cleanup` hook): stalled worker cleanup incomplete, never complete or destroyed | `installed_library_reports_stalled_worker_cleanup_as_incomplete_and_never_destroys` |

LIB-06 names no Library layer: without the fault hook this release starts
no worker that could stall. Even Open
([#93](https://github.com/jackgeek/climon2/issues/93)) runs its connection on
the owner thread.

### Library layer: passive monitor connections (`tests/passive*.rs`, #93)

| Scenario | Named test |
|---|---|
| CTL-01 Library (controlled elsewhere: hello `state` unchanged throughout), CTL-03 Library (Response, atomic Initial metadata, gap-free titles by value, empty and unset distinct), COM-01 Library (optional families intersect), COM-03 Library (copied before return, charged until executed), LIB-04 Library (kept deliveries unchanged until released) and EXT-01 Library (shutdown with live deliveries: one confirmed Leave, closure, outcome, cleanup and handle release reported apart) | `installed_library_registers_passively_while_controlled_elsewhere_and_relays_titles` (`passive.rs`) |
| CTL-01 and CTL-03 Library, detached session: never acquired, nothing attached | `installed_library_registration_never_acquires_a_detached_session` (`passive.rs`) |
| COM-03 and EXT-01 Library: explicit Leave answered `left`, second Open `invalid_state`, stale generation `stale_generation`, submit closed afterwards, no further Leave | `installed_library_explicit_leave_departs_once_and_is_answered` (`passive.rs`) |
| EXT-02 Library: shutdown's Leave to a stopped real daemon is never answered: `timeout` after `leave_ms`, Leave indeterminate, failed, no retry | `installed_library_reports_a_lost_leave_to_a_stopped_daemon_as_unconfirmed` (`passive.rs`) |
| COM-01 Library: daemon frames one byte over `wire_frame_bytes` rejected before any role, for good | `installed_library_rejects_a_daemon_whose_frames_exceed_wire_frame_bytes` (`passive.rs`) |
| COM-01 and COM-02 Library: an Open naming no family registers passively and selects none, an empty selection being null and zero | `installed_library_opens_naming_no_family_and_selects_none` (`passive.rs`) |
| LIB-05 Library and Fault: an instance stalled by its fake daemon never stops another registering with a real daemon; `submit`, `drain`, `snapshot` and `release_delivery` return at once | `installed_library_instance_stalled_by_its_daemon_never_stops_another` (`passive.rs`) |
| COM-01 and REC-01 Fault: missing support (frozen tokens only, no `monitor-v1`, malformed limits, an unadvertised required family), another session, release or protocol in hello or metadata, an unserved or unreadable socket or metadata, a reply that is not a hello, or none within `start_ms`: rejected before any Open is sent, with retry permanent or passive | `installed_library_rejects_an_open_the_session_cannot_honour_before_any_role` (`passive_faults.rs`) |
| COM-01 Fault: optional families intersect three ways (`progress-v1` offered, unadvertised `title-v1` and unrequested `focus-v1` not); a selection the request does not allow fails | `installed_library_selects_only_families_both_sides_support` (`passive_faults.rs`) |
| COM-02 Fault: invalid JSON, wrong direction, unknown type, zero, oversized and truncated frames, uncorrelated or mismatched responses, out-of-order or unselected records, a title or record one byte over its limit, and a daemon Fatal each fail the connection with their origin and code; nothing after the failing frame is delivered, and nothing stays counted once run returns | `installed_library_fails_the_connection_on_traffic_revision_one_forbids` (`passive_faults.rs`) |
| COM-03 and REC-01 Fault: deadlines answer `timeout` (indeterminate); lost answers fabricate nothing and leave unanswered IDs to the caller's ledger; failed and indeterminate Leaves; refused and failed Opens with their retry (transport loss passive, missing support permanent); no retry once the caller's Leave is sent; a close after an Initial metadata that knew the final result a clean stop (stopped, no error, retry none); best-effort diagnostics; nothing replayed; nothing outstanding once run returns | `installed_library_reports_lost_and_late_answers_truthfully_without_replay` (`passive_faults.rs`) |
| COM-01 and COM-03 Fault: a known final result in a rejection, charged its copies, with retry none | `installed_library_reports_a_known_final_result_and_never_retries` (`passive_faults.rs`) |
| EXT-01 and EXT-02 Fault: shutdown's Leave lost, late or rejected; a rejected explicit Leave keeps the registration; shutdown during an Open, or during hello (the Open `cancelled`, never sent); Leave before any Open or while another is unanswered | `installed_library_shutdown_leaves_once_and_reports_unconfirmed_departures` (`passive_faults.rs`) |
| LIB-04 and LIB-05 Fault: a panic inside a running connection leaves no descriptor or operation counted | `installed_library_panic_in_a_connection_leaves_nothing_counted` (`passive_faults.rs`) |
| LIB-05 Fault: the library never raises `SIGPIPE` in an embedder that left it at its default | `installed_library_never_raises_sigpipe_in_its_embedder` (`passive_faults.rs`) |
| COM-02 Fault: titles at `title_bytes` and records at `metadata_record_bytes` accepted whole; a signal command result mapped | `installed_library_accepts_records_exactly_at_their_limits` (`passive_faults.rs`) |
| COM-02 Library (unknown tags, nonzero reserved fields, inactive storage ignored) and COM-03 Library (invalid and closed rejections synchronous, no ID consumed, no buffer retained, a Kill's required list checked as an Open's, `cancelled` for work shutdown never ran) | `installed_library_admits_only_valid_requests_and_rejections_cost_nothing` (`passive_admission.rs`) |
| COM-03 Library: `request_records`, `request_bytes`, `operations`, `event_records` and `event_bytes` at the limit and one past; full rejections consume no ID | `installed_library_bounds_requests_by_every_queue_limit` (`passive_admission.rs`) |
| LIB-04 Library: one delivery allowed, `queue_full` while it is outstanding, its records unchanged and charged until released | `installed_library_holds_each_delivery_until_released` (`passive_admission.rs`) |
| LIB-04 Fault: deliveries stop before `drain_payload_bytes`, which always holds a whole record | `installed_library_batches_records_within_drain_payload_bytes` (`passive_admission.rs`) |
| COM-02 and LIB-04 Fault: frames coalesced; daemon records wait while the event queue is full, never dropped or overrunning it | `installed_library_holds_daemon_records_while_the_event_queue_is_full` (`passive_admission.rs`) |
| COM-02 Fault: frames split anywhere, down to a byte at a read, are reassembled exactly | `frames_split_anywhere_or_coalesced_are_reassembled_exactly` (`climon2-client`'s `library/link.rs`) |
| LIB-04 Fault: each record charged its header twice (the `cm1_record` and the library's copy) and the bytes it owns once | `installed_library_charges_each_record_its_header_and_the_bytes_it_owns` (`passive_admission.rs`) |

### Library layer: control and display (`tests/control*.rs`, #94)

`control.rs` runs real session daemons through the packaged CLI;
`control_faults.rs` the host's fake daemon peer. A script names the
authority the host drained last (`$period`, `$restoration`) or the one
before it.

| Scenario | Named test |
|---|---|
| COM-04 Library (Input `00 ff 41`, NUL and invalid UTF-8 reach the raw application, whose echo returns as exact Display bytes), COM-05 Library (Response, Initial metadata, attach grant, Restoration begin, Display, complete under one authority), COM-02/COM-03 Library acceptance of interactive Open, Ready and Input, EXT-01 Library (attached shutdown: release Display, Leave confirmed, attachment detached); with `chunk_bytes` 16, every Display at most 16 bytes and the stream healthy | `installed_library_attaches_and_relays_binary_input_and_display_unchanged` (`control.rs`) |
| CTL-05 Library: superseded restoration (`stale_restoration`), revoked (`not_controller`) and stale period (`stale_period`), new restorations and periods `not_ready` until Ready, no rejected byte reaching the application; Resize accepted, Acquire by an attachment, `stale_generation` never sent | `installed_library_stale_authority_never_re_enables_input` (`control.rs`) |
| FOC-01 Library: no duplicate focus, `not_ready` before readiness, stale period rejected, the new period resynchronized after Ready | `installed_library_focus_has_no_duplicates_and_resynchronizes_on_new_readiness` (`control.rs`) |
| CTL-02 Library: Acquire, no-change re-acquisition, switching between monitors (takeover under the exact held authority), the last acquisition winning, background control kept until another client's takeover | `installed_library_acquisition_switches_and_takeover_keep_the_last_accepted` (`control.rs`) |
| COM-05 and COM-06 Library: a command that exits while an attached instance controls: `CM1_FINAL` (exit 0, status unavailable), then the release Display and Control revoked `session_ending`, then the close: a clean stop, no error, retry none, Leave not required | `installed_library_relays_the_command_final_before_the_release_and_session_ending` (`control.rs`) |
| CTL-04 and EXT-01 Library (Leave racing a promotion, real daemon): the promoted registration's one Leave delivers the successor grant, its restoration and the release, then Leave confirmed with the attachment detached; the session stays detached | `installed_library_leave_racing_a_promotion_leaves_as_the_attachment` (`control.rs`) |
| CTL-04 and COM-05 Library: the newest registration promoted with a background successor grant and canonical restoration, Ready without selection, the next promoted after it; fresh periods per grant | `installed_library_promotes_the_newest_registration_with_a_canonical_restoration` (`control.rs`) |
| COM-02/COM-03 Library control cases, local rejection: malformed control requests `invalid_argument` (generation zero inside an authority, Input over `chunk_bytes` included), Input at `chunk_bytes`, at and one past `request_bytes` | `installed_library_rejects_malformed_control_requests_locally` (`control_faults.rs`) |
| COM-02/COM-03 Library control cases, `cancelled`: every control request queued behind an Open is cancelled by shutdown, never sent | `installed_library_cancels_queued_control_requests_on_shutdown` (`control_faults.rs`) |
| COM-02/COM-03 Library control cases, stale generation and state: `stale_generation`, `unsupported_capability` without `focus-v1`, `invalid_state` while leaving, `unsupported_limit` over the request frame ceiling, none sent; interactive Open without `monitor-v1` | `installed_library_rejects_stale_and_unsupported_control_requests_locally` (`control_faults.rs`) |
| COM-02/COM-03 Library control cases, `timeout` and lost responses for every command and interactive Open, never replayed | `installed_library_times_out_or_loses_control_requests_without_replay` (`control_faults.rs`) |
| COM-02 Library control cases, answers: each success's own result, daemon rejections, mismatched, partial and known-final answers `invalid_record` | `installed_library_maps_control_answers_and_refuses_mismatched_results` (`control_faults.rs`) |
| COM-03 and CTL-05 Library and Fault: empty, unheld and late Display, early or second grant, foreign, repeated or older begin or Geometry, unheld complete or revocation `invalid_record`; a Display at `chunk_bytes` one record, one past it two (`chunk_bytes` and one byte), both streams healthy | `installed_library_refuses_presentation_records_out_of_authority` (`control_faults.rs`) |
| CTL-04 Library and Fault (Leave racing a promotion), COM-05 Library and Fault (Command final first, Geometry, `session_ending` revocation, then the close as a clean stop with retry none, a fresh instance seeing only its own records) | `installed_library_resolves_a_promotion_racing_leave_and_fresh_attempts_stand_alone` (`control_faults.rs`) |
| COM-03 Library and Fault, Command final (minimal, #94): `CM1_FINAL` exit or signal with its name, status unavailable, the close a clean stop with retry none (inside a frame still `truncated_frame`; meeting a Leave, indeterminate); second, after a known result (agreeing or contradicting), early or with a status `invalid_record` | `installed_library_relays_one_command_final_after_the_initial_metadata` (`control_faults.rs`) |
| COM-03 Library and Fault, backpressure: a Display waiting for `event_bytes` room stops `operation_ms`; `delivery_stall_ms` fails the connection `delivery_stalled`, retry passive, the held-back Ready unanswered | `installed_library_fails_a_stalled_delivery_without_timing_out_its_commands` (`control_faults.rs`) |
| COM-03 Library and Fault: once waiting records are queued no stall deadline remains, and a Ready times out at `operation_ms` | `installed_library_times_commands_out_again_once_waiting_records_are_queued` (`control_faults.rs`) |
| LIB-04 Fault, control and screen records: each charged its header twice and only a Display's bytes beside it; Control revoked (`session_ending`) delivered with its reserved field zero | `installed_library_charges_presentation_records_only_the_display_bytes_they_own` (`control_faults.rs`) |
| REC-01 Fault (#289, a final outcome outlives the connection): a Command final the daemon sent before closing, behind a Display waiting for event room, survives a Focus that cannot be written to the closed connection; once drained it is delivered once and the close is a clean stop, retry none | `installed_library_keeps_a_final_the_daemon_sent_before_a_write_failed` (`control_faults.rs`) |

### Library layer: termination (`tests/termination*.rs`, #96)

| Scenario | Named test |
|---|---|
| COM-06 Library (exit zero, exit 143 and signal 15 from real daemons: one Command final each, of its own kind, status unavailable) and REC-01 Library (the daemon's close after it a clean stop, retry none) | `installed_library_relays_each_real_command_final_apart_from_signals` (`termination.rs`) |
| COM-03 Kill and DEL-02 Library (a Kill alongside a passive Open and a Kill-only instance, each on its own connection, answered OK with SIGHUP and complete cleanup only after the hang-up grace, the metadata and socket gone; a second Kill while the first is pending `invalid_state`, never sent), COM-06 Library (exactly one Command final of the same result) and REC-01 Library (retry none) | `installed_library_kills_a_real_session_only_after_termination_and_cleanup` (`termination.rs`) |
| COM-03 Kill, DEL-02 and REC-01 Library: on an opened role, a Kill whose hello a stopped daemon never answers is rejected `timeout` within `kill_ms`, unsent, with no diagnostic; the role stays open and its Leave is confirmed after the daemon resumes; the session is never terminated | `installed_library_keeps_a_real_role_when_its_kill_cannot_reach_the_daemon` (`termination.rs`) |
| REC-01 Library: transport loss (the real daemon killed) fails the role with `io_error`, retry passive; startup naming another session than its real metadata is `invalid_configuration`, permanent; a contained panic (`panic:receive`, hooked library only) is `internal_error`, retry passive | `installed_library_classifies_real_failures_for_retry` (`termination.rs`) |
| REC-01 Library: a stopped daemon fails an Open with `timeout`, retry passive; destroy busy while handles are held; a fresh instance and generation open only after destroy and join | `installed_library_recovers_only_through_a_fresh_instance_after_join` (`termination.rs`) |
| COM-06 and REC-01 Fault (beside #94's Command final cases in `control_faults.rs`): exit 0 and exit 143 as Command final records of their raw values, then a clean stop; a contradictory second Command final `invalid_record` (retry none); a close without final evidence (failed, passive) or meeting the caller's Leave (indeterminate); a reset (the daemon closing on a request it never read, #292) after a Command final a clean stop, before one a failure (passive) | `installed_library_relays_each_command_final_once_and_closure_invents_nothing` (`termination_faults.rs`) |
| COM-03 Kill, DEL-02, COM-06 and REC-01 Fault: a Kill-only instance's Kill sent once (wire ID 1, revision 1), `monitor-v1` not needed; confirmed, known-final, partial (known and unknown result), revisionless, lost, late (`kill_ms`), mismatched, uncorrelated, non-answer and Fatal answers with their retry; refused unsent for an unadvertised family, an oversized frame, a lost or silent hello; a second pending Kill `invalid_state`; `cancelled` before execution or after a hello shutdown overtook; a Kill under way answered after shutdown; never replayed, nothing counted once run returns | `installed_library_reports_each_kill_outcome_truthfully_and_never_replays_it` (`termination_faults.rs`) |
| COM-06 and COM-03 Fault: a partial termination on a failed Open, Leave or Acquire `invalid_record`, the request unanswered (the Leave indeterminate, retry none; the others retry passive) | `installed_library_refuses_a_partial_termination_on_any_other_request` (`termination_faults.rs`) |
| COM-03 Kill, DEL-02, COM-06 and REC-01 Fault, Kill on an opened role (the fake daemon's second connection): lost (`io_error`) and late (`timeout`) answers indeterminate, a partial termination (failed) and a known final result (rejected) carried, an unadvertised family and a lost hello rejected unsent, a second pending Kill `invalid_state`; never a diagnostic, the role reading on to its own Command final and clean stop, or to a close without final evidence (retry passive, or none once the partial termination knew the result); the auxiliary connection carries one Kill at most | `installed_library_keeps_an_opened_role_through_each_kill_failure` (`termination_faults.rs`) |
| COM-03 Kill, DEL-02, COM-06 and REC-01 Fault, the stream ending while a Kill on an opened role is pending (#2191): after a Command final and close, shutdown's confirmed Leave, or a close without final evidence, the confirmed termination is still answered, and it stops the failure's retry, as shutdown after the failure does | `installed_library_answers_a_kill_whose_outcome_comes_after_the_streams_end` (`termination_order.rs`) |
| COM-03 Kill and REC-01 Fault: that wait ends at `kill_ms` exactly, `timeout`, retry passive (not against an archive) | `installed_library_ends_a_kills_wait_at_kill_ms_after_the_streams_end` (`termination_order.rs`) |

### Library layer: status, viewing and acknowledgement (`tests/status*.rs`, #95)

| Scenario | Named test |
|---|---|
| STA-07 Library (idle at the daemon's start in every Initial metadata, running at the first sample, needs_attention episode 1 ten seconds later; a fresh instance's Initial metadata keeps that episode and time; the final status only with Command final, completed, no Status after it), CTL-03 Library status case (the same status reaches a passive registration, an attachment revoked by takeover and a background controller) and STA-08 Library (viewing false from a background controller before Ready) | `installed_library_relays_status_to_every_role_and_keeps_its_identity_across_instances` (`status.rs`) |
| Derived client-executable scenario (#102), STA-08 ordinary-attach case against a real daemon: pending attention stays pending while the session's own ready client only shows it; an explicit `c2 attach` acknowledges it once ready (same episode); new agent work requests episode 2, which the viewing attached client does not acknowledge; the first client's take-control key acknowledges it once ready | `ordinary_attach_and_takeover_acknowledge_pending_attention_once_ready` (`status.rs`) |
| STA-08 Library: viewing true and Acknowledge `not_ready` before Ready, viewing false accepted during restoration; `not_viewing` until viewing true; viewing changed then unchanged; explicit no-change Acknowledge; Status acknowledged (same episode and time) before the changed success, then no change; viewing false leaves the status; `not_controller` after takeover; a new period starts not viewing; accepted Input clears acknowledged attention, its Status first. COM-03 Library: `stale_generation` locally | `installed_library_sets_viewing_and_acknowledges_attention_through_a_real_daemon` (`status.rs`) |
| COM-03 Library and Fault (viewing and acknowledgement cases): malformed requests `invalid_argument`, queued requests `cancelled` by shutdown; STA-08 Fault: `unsupported_capability` without `status-v1` and `stale_generation`, none sent | `installed_library_rejects_viewing_and_acknowledgement_it_cannot_send` (`status_faults.rs`) |
| STA-08 Library and Fault and COM-03 Library and Fault: wire bodies sent once; viewing and acknowledgement results mapped, no-change explicit, Status before a changed acknowledgement; daemon rejections (`stale_period`, `stale_restoration`, `not_ready`, `not_viewing`) kept; contradicting or mismatched results `invalid_record`; held answers `timeout` (indeterminate), closed connections no fabricated Response, nothing replayed | `installed_library_maps_viewing_and_acknowledgement_answers_without_replay` (`status_faults.rs`) |
| STA-07 Library and Fault, CTL-03 Fault: every state, episode and exact time mapped, the final status in `CM1_FINAL` (completed, failed) and in a knowing Initial metadata, a status record charged its record alone; early, unselected or post-final Status, availability against the selection, final status without the result or working status with it, Command final without status, final state or stray episode `invalid_record` | `installed_library_relays_status_records_by_the_reference_rules` (`status_faults.rs`) |

### Library layer: notifications and progress (`tests/notifications.rs`, #98)

| Scenario | Named test |
|---|---|
| STA-06 Library (a real daemon's OSC 9, OSC 99 and OSC 777 notifications as `CM1_NOTIFICATION` with source, identifier, title, body and episode, after the needs_attention Status; OSC 9;4 progress as `CM1_PROGRESS`, normal, indeterminate, then paused with the cached percentage, never requesting attention; progress in Initial metadata, none at first and retained for a later instance) and CTL-03 Library (notification and progress cases: the same records in the same order reach a passive registration, an attachment revoked by takeover and a background controller) | `installed_library_relays_notifications_and_progress_to_every_role` |
| STA-06 Library: exact native mapping, notification text exactly at `notification_title_bytes` and `notification_body_bytes` with multi-byte characters, a body alone, no episode; progress states and percentages, an unknown percentage absent; a queued notification charged its record and text, progress its record alone | `installed_library_maps_notifications_and_progress_exactly_at_their_bounds` |
| STA-06 Fault and LIM-01 Library: notification title or body one byte past its bound `resource_limit`, never truncated; a notification with neither title nor body, a notification or progress before the Initial metadata, progress without `progress-v1`, Initial metadata progress against the selection `invalid_record` | `installed_library_fails_the_connection_on_notification_and_progress_faults` |

### Library layer: clipboard copies (`tests/clipboard_library.rs`, #476, #1273)

| Scenario | Named test |
|---|---|
| CLP-02 Library: exact native mapping of wire Clipboard to `CM1_CLIPBOARD`: the copy held at opening, a new copy and a write too large as notices with numbers and sizes and no bytes; `CM1_PULL_CLIPBOARD` and its `CM1_CLIPBOARD_RESULT`; the pulled bytes as chunks, bytes that are not UTF-8 and a full 65,535-byte chunk included, and their end; a pull of a session with no copy; a chunk charged its record and bytes | `installed_library_maps_notices_and_a_pulled_copy_exactly` |
| CLP-02 Library (#1267): a pulled copy's bytes are cut to `chunk_bytes`, in order and exact | `installed_library_cuts_a_pulled_copys_bytes_to_the_chunk_limit` |
| CLP-02 Fault: unselected, early, empty, unknown-kind, zero, short and trailing records, and bytes or an end that answer no pull, `invalid_record` | `installed_library_fails_the_connection_on_clipboard_faults` |
| CLP-02 Fault: a pull's bytes past the size its answer named, or ended before it, `invalid_record` | `installed_library_fails_the_connection_when_a_pull_breaks_its_stated_size` |
| CLP-02 Library: `clipboard-v1` is requested whatever `drain_payload_bytes` is | `installed_library_offers_the_clipboard_family_whatever_a_delivery_holds` |

### Library layer: Yield and Retake (`tests/yielding_library.rs`, ADR 0019, #1309)

| Scenario | Named test |
|---|---|
| CTL-06 and CTL-07 Contract, through the client library against a real daemon: an Open asking for `yield-v1` selects it; the only attachment's Yield releases its presentation, answers `CM1_YIELDED` changed and leaves the session detached with no controller; a passive Yield answers changed 0; a Retake of the yielded period is granted, `CM1_RETAKE_CONTROL` in a new period with its restoration before `CM1_RETAKEN` naming that authority; a Retake while controlling is `CM1_RETAKE_DECLINED` | `installed_library_yields_and_retakes_by_the_period_it_held` |
| CTL-06 and CTL-07 Contract, hand-back: a Yield after taking control from the terminal client hands control back to it, so a Retake of the yielded period is declined and changes nothing | `installed_library_hands_back_on_a_yield_and_declines_a_later_retake` |
| CTL-06 and CTL-07 Fault, a daemon without `yield-v1`: the fake daemon peer is not offered the family, and Yield and Retake are rejected `unsupported_capability` by the library, never sent | `installed_library_never_sends_yield_or_retake_to_a_daemon_without_the_family` |
| CTL-06 and CTL-07 Contract, a real daemon withholding `yield-v1` by its test hook (test build only): the Open does not select it, and the library rejects Yield and Retake itself | `installed_library_rejects_yield_and_retake_when_the_daemon_withholds_the_family` |
| CTL-06 Fault, a Yield during a restoration (test build only): its success ends the restoration, so the connection outlives the stall and total deadlines, moved past on the library's clock | `installed_library_ends_a_restoration_with_a_yield` |

### Client embedding: Yield and Retake (`tests/yielding_embed.rs`, ADR 0019, #1309)

Each scenario starts the test program again as a consumer of `climon2-embed`,
which loads the installed library and drives a real daemon's session through
the `Instance` interface, as a monitor does.

| Scenario | Named test |
|---|---|
| CTL-06 and CTL-07 Contract: the monitor Open selects `yield-v1`; a Yield answers that the consumer was an attachment, a second one that it was not; a Retake of the period it held is granted in a new period; a Retake while it controls is declined | `an_embedding_consumer_yields_and_retakes_by_the_period_it_held` |
| CTL-07 Contract: once its Yield handed control back to the terminal client, the consumer learns that its Retake was declined | `an_embedding_consumer_learns_that_its_retake_was_declined` |
| CTL-06 and CTL-07 Contract, a daemon that withholds `yield-v1` by its test hook (test build only): Yield and Retake are refused as unsupported, and the consumer keeps its control | `an_embedding_consumer_keeps_its_control_without_the_family` |

### The monitor yields and takes control (`tests/yielding_monitor.rs`, ADR 0019, #1310)

Each scenario drives the packaged monitor through a terminal, with the
installed libraries and real session daemons. A session daemon's own
report of its attachments and controller (`c2 list`) is the proof that
control was given up or kept.

| Scenario | Named test |
|---|---|
| CTL-02 Monitor: choosing another session leaves the first with no attachment and no controller, and keys reach only the session shown; choosing it again takes control of it, and so does choosing a yielded session that another client controlled and left | `ctl_02_switching_away_yields_and_choosing_again_takes_control` |
| CTL-04 Monitor: a monitor promoted for a session it is not showing yields at once, the selection and the keys stay where they were, and choosing the session later takes control of it | `ctl_04_a_promotion_for_a_session_not_shown_is_yielded_at_once` |
| CTL-08 Monitor: an ordinary and a kept session, each left by the monitor that was its only attachment, run on with no controller; the row of the one left still follows its status; both outlive the monitor's exit and can be attached again | `ctl_08_a_session_left_with_no_attachment_runs_on_and_outlives_the_monitor` |
| CTL-09 Monitor: while another client controls a yielded session, choosing it takes control from that client, which shows that the session is viewed elsewhere | `ctl_09_choosing_a_session_another_client_controls_takes_control_of_it` |
| CTL-02 Monitor: a confirmed Delete of the session shown lets the selection fall to another session, which the monitor takes control of: one it yielded, and one another client controls, which then shows that the session is viewed elsewhere | `ctl_02_a_selection_that_falls_to_a_session_takes_control_of_it` |
| CTL-09 Monitor: two monitors show one session; the one whose user chose it last controls it, the other shows the take control screen and takes nothing back whatever is printed or typed, and its take-control key takes it again | `ctl_09_two_monitors_showing_one_session_settle` |
| CTL-09 Monitor and Fault, a switch away and back before the Yield is answered (the session daemon stopped meanwhile): the monitor shows none of the session's content and delivers no key until the daemon serves the Yield and then the Take control | `ctl_09_a_switch_away_and_back_before_the_yield_is_answered_takes_control` |
| CTL-09 Monitor and Fault, a switch away and back while the client has no room for the Yield (the session daemon stopped, keys typed until one is refused): the session shows as Acquiring, and once the daemon runs the Yield goes, then the Take control, and keys reach the session | `ctl_09_a_switch_away_and_back_with_no_room_for_the_yield_takes_control` |
| CTL-09 Monitor (#1913): a session that ends while yielded shows its outcome and its last screen, with what it printed after the yield; one the monitor never controlled shows its outcome and no terminal content | `ctl_09_a_session_that_ends_while_yielded_shows_its_outcome_and_last_screen` |
| CTL-10 Monitor and Fault, session daemons that withhold `yield-v1` by their test hook (test build only): switching keeps control in the background, a promotion stays controlled in the background, and choosing either again shows it | `ctl_10_a_daemon_without_the_family_keeps_control_in_the_background` |

### Clipboard copies (`tests/clipboard.rs`, #476, #1273)

Packaged, against real daemons, with no test hook, so each runs in a test
build and against a release archive. The host is the test terminal, which
records every clipboard store it is asked for.

| Scenario | Named packaged test |
|---|---|
| CLP-01 Monitor: toasts name the session and size, never the text; nothing stored before the copy command, which says a session has no copy when it has none; over the session list it pulls and stores the highlighted session's copy and says so; newer copies replace older ones per session; a write past the session's limit keeps the copy; each press pulls and stores again | `the_monitor_offers_each_copy_and_writes_one_only_on_the_copy_key` |
| CLP-02 Monitor: a monitor that starts after a copy was made raises no toast for it and still pulls it, whole, from the session's daemon; the next copy is announced | `a_monitor_that_starts_later_pulls_the_copy_the_daemon_holds` |
| CLP-02 Monitor, item 10: `c2 exec` and `c2 attach` strip every write, a long one included | `direct_attach_strips_every_clipboard_write` |
| CLP-03 Monitor: a config file still holding the removed `client.clipboard` `"passthrough"` is accepted; `c2 exec` strips every write, and the monitor toasts the session on screen's copy and another's, writing one only on the copy command | `a_retired_passthrough_setting_leaves_direct_attach_stripping_copies`, `a_retired_passthrough_setting_still_offers_the_session_on_screen` |
| CLP-04 and INP-05 Monitor (#1505), on a host that answers its colours and one that does not: a drag selects a run on the highlight's fill, or reversed, each cell keeping its colour, and an Alt-drag a rectangle; nothing is written until a right-click, which writes the text once, ends the text selection and says it was sent; soft wraps joined, hard breaks kept, trailing spaces trimmed at line ends, a concealed cell a space, a character that draws nothing left out; a press alone, a right-click with no text selection and a drag begun on the status bar do nothing; nothing reaches the session | `clp_04_a_drag_selects_text_and_a_right_click_copies_it` |
| CLP-04, DRW-09 and CHR-06 Monitor (#1505 with #1478 to #1481), chrome on: a drag begun on a drawer row, the drawer's edge, the session frame, its padding or a block of the collapsed drawer selects nothing, and a right-click after it copies nothing; one begun in the session beside either drawer selects | `clp_04_a_drag_begun_outside_the_sessions_area_selects_nothing` |
| CLP-04 Monitor (#1505, #1507): a text selection across history copies whole at 65,536 bytes, and one byte more writes nothing and says it is too large, for a right-click and for the Copy selection command | `clp_04_a_copy_over_64_kib_writes_nothing` |
| CLP-04 Monitor (#2048): a bracketed paste between a right-click's press that copied and its release never reaches the session, in the press's read or a later one and wherever the reads split it; a paste after the release, and one within a right-click that copied nothing, reach it whole | `clp_04_the_paste_a_host_makes_of_a_right_click_that_copied_is_dropped` |
| CLP-04 and KEY-11 Monitor (#1507): Copy selection has no key until the user gives it one; with no text selection its key does nothing and the palette lists it with `No text selected`; with one, run from the palette it copies what was selected before the palette opened, and its key copies too, each writing the text once, ending the text selection and saying it was sent; nothing reaches the session, which stays controlled | `clp_04_copy_selection_copies_from_the_palette_and_a_bound_key` |
| CLP-04 Monitor (#1508): a text selection that ends while the palette is open leaves Copy selection unavailable there with `No text selected`, and Enter on it writes nothing | `clp_04_copy_selection_is_unavailable_once_the_text_selection_ended_under_the_palette` |
| CLP-05, TST-06 and TST-07 Monitor (#1508), chrome off: the toggle shows its notice and freezes the screen over a program that takes mouse reports; later output is not drawn; attention rings the bell at once and its toast waits; a drag and a right-click, and Copy selection, copy from the picture, the whole screen with no text selection, without the notice; the wheel does nothing; a typed key ends the mode and reaches the session, no mouse report ever did, and the toast shows with no second bell | `clp_05_snapshot_mode_freezes_the_screen_and_copies_from_it` (`snapshot_mode.rs`) |
| CLP-05 Monitor (#2048): in Snapshot mode the paste between a right-click's press and its release neither ends the mode nor reaches the session, for a text selection's copy and the whole screen's; a paste after the release ends the mode and reaches it whole | `clp_05_the_paste_a_host_makes_of_a_right_click_leaves_snapshot_mode_on` (`snapshot_mode.rs`) |
| CLP-05 and CHR-01 Monitor (#1508), chrome on: the control slot reads `Snapshot`; a drag on the band copies its text as one on the session does; the palette opens over the picture and leaves the mode on; the toggle, a resize and the session ending each end the mode | `chr_01_the_control_slot_says_snapshot_and_the_mode_ends_with_its_session` (`snapshot_mode.rs`) |
| CLP-05 Monitor (#2030): with the drawers hidden, and with chrome off on the status bar's row, the marker ` Snapshot ` shows at the right end of the host's first row while the mode is on; what the session prints there does not show, a copy holds the text under it, and it goes with the mode | `clp_05_with_the_drawers_hidden_a_marker_says_snapshot`, `clp_05_with_chrome_off_a_marker_says_snapshot_on_the_status_bar` (`snapshot_mode.rs`) |
| INP-07 Monitor (#2295), on a kitty host, with a relay stand-in that records what its session hears: Ctrl+Break reaches the session taking input once, between the keys typed around it, and ends a text selection; with the command palette open it reaches nothing and the palette stays open; after the prefix it goes to the session and the prefix still waits for its key | `inp_07_ctrl_break_reaches_the_session_taking_input_and_nothing_else` (`tests/ctrl_break.rs`) |
| INP-05 and FOC-02 Monitor (#1505): a program that takes mouse reports gets every press, drag, release and right-click, with Alt or Shift held as without, and the monitor selects and copies nothing; once it takes none, a drag selects | `inp_05_a_program_that_takes_the_mouse_keeps_every_press` |
| CLP-04 Monitor (#1506): a double click selects a word, a path whole across a soft wrap, and a triple click the logical line; a drag after either extends by words or lines; a fourth click selects nothing | `clp_04_a_double_click_selects_a_word_and_a_triple_click_a_line` |
| CLP-04, TRM-04 and TRM-05 Monitor (#1506): the wheel, a command key and output that only scrolls keep a text selection on its lines, into history; a key that reaches the session, a rewritten selected cell, a left click, a resize, a switch of session and its lines leaving history end it, and a right-click after any of them writes nothing | `clp_04_a_text_selection_lasts_until_it_means_nothing` |
| CLP-04 and TRM-05 Monitor (#1506): a drag held past the top edge scrolls history back to its oldest row, and past the bottom edge forward to the live screen, so one text selection spans more than a screen; on the alternate screen it stays at the edge | `trm_05_a_drag_held_past_an_edge_scrolls_history` |
| CLP-04 and TRM-05 Monitor (#2029), chrome off and then the drawers hidden: a drag that reaches the session's first row scrolls history back to its oldest row, and one that reaches its last row scrolls forward to the live screen; a press on the first row and a drag along it scroll nothing | `trm_05_with_no_session_frame_a_drag_to_the_first_or_last_row_scrolls_history` |
| CLP-04 Monitor (#1506): read-only history selects and copies as a live view does | `clp_04_read_only_history_selects_as_a_live_view_does` |
| CLP-04 and DRW-04 Monitor (#1506): from the small sessions drawer a click on the session only moves the keys, a press with a drag moves them and selects, and a program that takes mouse reports gets nothing of that gesture | `drw_04_a_press_on_the_session_from_the_drawer_moves_the_keys_and_selects` |
| CLP-04, DRW-04, KEY-14 and DRW-13 Monitor (#1506 with #1499 and #1480): a press on the session takes the keys that prefix `Tab` gave the drawer, and selects in the same gesture, beside the small drawer and beside one a narrow host shows collapsed | `drw_04_a_press_on_the_session_takes_the_keys_prefix_tab_gave_the_drawer` |

### Library layer: limits and accounting (`tests/limits.rs`, #99)

| Scenario | Named test |
|---|---|
| LIM-05 and LIM-02 Library and Fault (`counters:` hook): each monotonic snapshot counter (accepted input, delivered display, drained records, released deliveries) reported at `u64::MAX`; one past it never wraps: later snapshots `CM1_RESOURCE_LIMIT`, output cleared, while submit, drain, release and shutdown go on | `installed_library_snapshot_counters_never_wrap_and_fail_explicitly` |
| LIM-02 Library: Input bytes counted at acceptance, a rejected Input not at all; Display bytes counted when drained, split at `chunk_bytes`; drained records and released deliveries exactly the host's count; wire IDs start at one | `installed_library_counts_accepted_input_and_delivered_display` |
| LIM-05 Library: public ID `u64::MAX` refused `queue_full` without being consumed, then accepted at the limit; every later ID `invalid_request_id` | `installed_library_public_request_ids_end_at_the_limit_without_wrapping` |
| LIM-05 Library and Fault (`wire-ids:` hook): the Open takes wire ID `u64::MAX`; a Ready and a Leave past it rejected `resource_limit`, unsent; shutdown's unsendable Leave fails the stream with Leave failed, no retry | `installed_library_refuses_requests_past_the_last_wire_id_unsent` |
| LIM-04 Library and Fault: no descriptor left at Open is library `resource_limit`, retry passive, nothing sent | `installed_library_reports_descriptor_exhaustion_explicitly` |
| LIM-01 Library: the progress reserve one under the event allowance accepted, equal to it `unsupported_limit`, in bytes and records; `client_bytes` at the instance, both queues and one frame accepted, one under refused | `installed_library_create_rejects_limits_it_cannot_honour_and_exhausted_descriptors` (`instance.rs`) |
| LIM-02 Library: submitted work's outcome room excludes the progress reserve: two Leaves at the limit, a third `queue_full` though the whole allowance holds it (records and bytes) | `installed_library_keeps_the_progress_reserve_from_submitted_work` |
| LIM-02 Library and Fault: a Display at the ordinary limit, then a Command final queued into the reserve with nothing drained, and the next Display, one past, waiting until a release, in order | `installed_library_serves_protected_records_from_the_progress_reserve` |
| LIM-02 Library and Fault (#1227): at the default limits undrained Displays fill their room to the byte and more wait; a Ready, a Resize, a Focus and Inputs are accepted up to `operations`, one past is `queue_full` with its ID not consumed, and every Display and answer then arrives in order; the room is the same after the first flood is released, with protected records queued | `installed_library_accepts_requests_while_display_fills_its_room`, `installed_library_keeps_the_room_of_requests_through_repeated_floods` |
| LIM-02 Fault (#1227, #1296), test builds only: a relayed session's flood fills its client on the relay while the link has no credit; sixteen Inputs sent then are all answered, none refused. The session daemon reads a controllable clock nothing advances (`CLIMON2_DAEMON_CLOCK`), so it never loses the relay's client, which reads nothing until the credit | `lim_02_a_relayed_flood_never_makes_the_relay_refuse_a_request` (`relay_limits.rs`) |
| LIM-02, CTL-05, FOC-01 Monitor and Fault (#1266): with the session's daemon stopped and its operations full of typing, opening the sessions drawer brings a Resize, Focus and Set viewing that find no room; once the daemon answers, the session is narrowed and gets the focus-out, and the typing refused never arrives | `lim_02_what_opening_the_drawer_brings_reaches_a_session_whose_operations_were_full` (`sessions_drawer.rs`) |
| LIM-02 Library and Fault (#1267): with a chunk or a metadata record as large as the event allowance outside the progress reserve, or one record outside it, a whole Display arrives before and after an Input's answer, split where it must be, and the connection detaches cleanly | `installed_library_delivers_the_largest_chunk_at_the_tightest_limits` |
| LIM-01 Library and Fault: Displays within `restoration_stall_ms` keep a restoration alive past it and it completes; a stop fails with library `timeout` at the stall deadline; a restoration within `restoration_total_ms` completes and one past it fails the same way though no gap stalls; retry passive; once complete or revoked, the connection outlives the stall deadline with no Display and detaches cleanly | `installed_library_bounds_a_restoration_by_its_stall_and_total_deadlines` |
| LIM-02 Fault: a delivery-deadline failure states the two records still undelivered | `installed_library_fails_a_stalled_delivery_without_timing_out_its_commands` (`control_faults.rs`) |
| LIM-01 and LIM-02 Library (earlier evidence): request, event, operation and delivery queues at the limit and one past; drains within `drain_payload_bytes`; daemon records wait, never dropped, while the event queue is full; drained-but-unreleased deliveries stay charged; frames and titles at and one past their limits; a stalled delivery fails `delivery_stalled`; shutdown stays callable with full queues | `installed_library_bounds_requests_by_every_queue_limit`, `installed_library_batches_records_within_drain_payload_bytes`, `installed_library_holds_daemon_records_while_the_event_queue_is_full`, `installed_library_holds_each_delivery_until_released` (`passive_admission.rs`), `installed_library_accepts_records_exactly_at_their_limits`, `installed_library_fails_the_connection_on_traffic_revision_one_forbids` (`passive_faults.rs`), `installed_library_fails_a_stalled_delivery_without_timing_out_its_commands` (`control_faults.rs`) |
| LIM-05 Library (earlier evidence): generation zero refused at create; requests naming another generation `stale_generation` | `installed_library_create_rejects_invalid_identity_and_paths_without_handles` (`instance.rs`), `installed_library_explicit_leave_departs_once_and_is_answered` (`passive.rs`) |

### Library layer: mixed releases (`tests/mixed.rs`, #97)

| Scenario | Named test |
|---|---|
| LIB-01 Library (exact-version lookup and one shared load; private-dependency resolution not exercised, releases ship none): both releases installed; with `current`, the working directory, `LD_LIBRARY_PATH` and `DYLD_FALLBACK_LIBRARY_PATH` naming the other release, one process loads each by its exact version folder, in both orders; two instances of each register passively with a session of their own release at the same time, relay the title only their own release's daemon produces, and leave; a second load of each release shares the first, and exactly the two files are loaded once each | `mixed_releases_load_by_exact_version_and_run_side_by_side_whatever_current_cwd_and_search_paths` |
| LIB-01 Library (exact-release pairing): the second-release fixture's daemon, with its release compiled in, starts no session for a CLI of another release (folder 0.0.98) | `second_release_daemon_serves_only_its_compiled_in_release` |
| LIB-03 Library, identity separation: beside registered instances of both releases, a create expecting the other release fails `CM1_RELEASE_MISMATCH` without handles, and an Open of the other release's session, served by the other release's daemon, is refused `release_mismatch`, permanently, before any role | `mixed_release_instances_keep_their_own_release_identity_side_by_side` |
| LIB-03 Library (#2167), test builds only: beside the other release, each release's library waits for a held hello by the clock the test moves: at 1,999 ms it still waits and the late answer opens the connection, at 2,000 ms the Open is rejected `timeout` | `a_held_hello_runs_out_only_on_the_clock_the_test_moves_in_either_release` |
| LIB-03 Fault, fault containment: `panic:receive`, once per hooked image, cannot reach the second-release fixture's instance, which opens and receives its Initial metadata before the hooked release's instance is submitted; that instance then fails (`internal_error`) and the second-release fixture's instance leaves | `a_fault_in_one_release_never_reaches_the_other_releases_instances` |

### Session continuity (plan section 6.1)

| Scenario | Named packaged test (`tests/continuity.rs` unless noted) |
|---|---|
| 6.1.1 detach, list `detached`, reattach on an occupied host, prior host content kept, termios restored | `installed_session_detaches_and_reattaches_on_an_occupied_host` |
| 6.1.2 alternate-screen restoration, quitting reveals normal content | `installed_alternate_screen_is_reattached_and_quitting_shows_normal_content` |
| #145 after real Vim quits in a nested session that then ends, the outer shell's input stays below the restored output | `installed_session_after_vim_keeps_outer_shell_input_below_restored_output` |
| 6.1.3 shared session, one controller, take-control, controller size drives the PTY | `installed_clients_share_a_session_with_exactly_one_controller` |
| 6.1.4 client SIGKILL uses the daemon leave policy | `killed_installed_client_uses_daemon_leave_policy_and_leaves_nothing` (`tests/packaged.rs`) |
| 6.1.5 kill of detached and attached sessions | `installed_kill_ends_detached_and_attached_sessions` |
| 6.1.6 self-attach refused without disturbing the session | `installed_self_attach_is_refused_without_disturbing_the_session` |
| #681 a terminal that only inherited a session's variables is outside it: the monitor lists it, `attach` attaches and `exec` is at depth 1 without a warning, while the relay still refuses | `tests/enclosing.rs` |
| 6.1.7 invalid configuration refused before a session exists; rebound keys | `installed_invalid_config_is_refused_before_a_session_exists`, `installed_config_rebinds_the_client_keys` |
| #134 `runtime.directory`: sessions started before and after a change stay reachable; two homes sharing a folder keep to their own sockets; an unsafe or too long folder is refused by `exec`, the monitor and the relay | `tests/runtime_directory.rs` |
| 6.1.8 `scrollback.max_rows` bounds restored history with a notice; CFG-01 (exec case) the monitor's `history.max_rows` never changes it | `installed_scrollback_max_rows_bounds_restored_history` |
| 6.1.9 detached queries answered by the session, never forwarded to the host | `installed_session_answers_queries_without_the_host` |
| 6.1.10 encoded titles, OSC 8 links as plain text | `installed_titles_are_encoded_and_links_are_plain_text` |
| 6.1.11 detached session absorbs an 8 MiB write | `installed_detached_session_absorbs_a_large_write` |
| 6.1.11 host released (modes, termios) on detach, takeover, exit and kill | `installed_client_releases_the_host_on_every_ending` |
| 6.1.12 interrupted paste closed once on takeover, socket loss and readiness change | `installed_interrupted_paste_is_closed_once_without_stale_payload` |
| #2114: the interrupt key typed into a session more than 16 MiB ahead of its client arrives once, and the client keeps the session and its control: the monitor library, the terminal monitor, which quits with status 0 while behind and after, a relayed session and `c2 attach`; an ordinary session goes on as its only client falls behind | `behind.rs` |
| #2213: `c2 attach` detaches with status 0 while it is more than 16 MiB behind; no key typed after the detach reaches the command, and the session goes on | `c2_attach_detaches_as_it_falls_behind` (`tests/behind.rs`) |
| COM-01 and #2213, test builds only: while a synchronized update keeps the restoration from starting, the detach keys end `c2 attach` with status 0 and no key typed with them reaches the command; the monitor's Exit works then too, also with its prefix pressed before the session is ready and its key after | `tests/detaching.rs` |
| #2136, test builds only: a session ends with exit 3 while the monitor library has 15 MiB of its output to read; the library goes on reading past the second a daemon waits for a client that reads nothing, and shows `Failed (exit 3)` and the last screen | `a_monitor_library_behind_as_its_session_ends_learns_how_it_ended` (`tests/behind.rs`) |
| 6.1.13 large restoration complete, live output once and in order | `installed_large_restoration_is_complete_and_ordered` |
| 6.1.14 wide and tall hosts present the session rectangle | `installed_wide_host_presents_the_session_rectangle`, `installed_tall_host_scrolls_the_session_rectangle` |
| 6.1.15 `TERM`/`COLORTERM` overrides | `installed_generic_fixture_preserves_runtime_contract_and_log_privacy` (`tests/packaged.rs`) |
| 6.1.17 previous-release compatibility | `actual_previous_release_remains_live_across_current_archive_install` (`tests/packaged.rs`) |

### A restoration on demand (`tests/restoration_library.rs`, #1317)

| Behaviour | Test |
|---|---|
| Story 61 Contract, with a real session daemon: copies made from restorations the monitor library gives before, while and after a session writes, each fed the presentation after it, paint what the library's own model paints after every step: Displays cut inside sequences and characters, a resize between that supersedes the copies, and the view frozen at the command's end | `copies_fed_restorations_and_then_the_presentation_paint_what_the_model_paints` |
| CTL-05 Contract, with a real session daemon (#1919): a key typed before the monitor hears of a resize's restoration, one typed while it is on its way and one typed once it takes input reach the session in order, each once | `keys_typed_around_a_resize_reach_the_session_in_order_and_once` |

### Several shown sessions at once (`tests/holders_library.rs`, #1314)

| Behaviour | Test |
|---|---|
| Contract, with real session daemons: two holders on two sessions, each session with its own view's size and keys; an automatic return to a session another holder shows takes nothing from it: the holder that came back gives up its own session and shows the take control screen that says the session is not controlled here (#1369) | `two_holders_show_two_sessions_and_a_return_takes_neither` |
| #1369 Contract, with real session daemons: a session goes back to the holder that held it before and still has it selected, when the holder that took it chooses another session and when it parts, among three holders in order, at that holder's size and in the control period the monitor already had; with no such holder it is given up | `a_session_goes_back_to_the_view_that_held_it_before_in_the_same_control_period` |
| #1368 Contract, with real session daemons: a choice takes the session another holder shows, at the choosing view's size and in the control period the monitor already had; the holder that lost it shows the take control screen that says it is viewed elsewhere, and what is typed there reaches no session; the session the choosing view showed before is given up; Take control takes it back the same way, once | `a_choice_takes_a_session_from_another_holder_in_the_same_control_period` |
| ADR 0019, #1137 Contract, with real session daemons: an automatic return takes back a session nobody controlled since, and leaves one another client controlled free, with the take control screen, until an explicit choice | `an_automatic_return_takes_back_only_what_nobody_controlled_since` |
| ADR 0019, #1314 Contract, with real session daemons: an automatic return while the client has no room for the Yield (the session daemon stopped, keys submitted until one is refused) controls the session once the daemon runs, and keys reach it | `an_automatic_return_with_no_room_for_the_yield_takes_the_session_back` |

### Monitor (#74, spec #73)

`tests/monitor.rs` drives the installed `c2 monitor`/`m` on macOS and Linux, from outer shells that title the host and record
termios around it. Each case checks the documented baseline, exact termios,
the untouched title, no OSC output and ordinary shell input afterwards. Cases
that depend on how keystrokes or pastes are read stop the monitor (SIGSTOP):
`wait_for_unread_input` shows when every byte sent has reached the terminal,
then, after SIGCONT, when the monitor has read them all in one read of their
own. The hang-up case completes its hang-up while the monitor is stopped.
A resize after such a read shows that the monitor acted on every byte, because
it handles each read before the next signal. Cases that do not test the key
introduction first save **Don't show again** in their climon2 home, as an
earlier run would, so they open on the empty state.

| Scenario | Named packaged test (`tests/monitor.rs`) |
|---|---|
| ENT-01 `c2 monitor` and `c2 m` open the same installed monitor through the launcher: top row, empty state, exact host modes, prefix+x exits 0 with the prefix read alone | `installed_monitor_and_m_open_the_same_monitor` |
| INP-01 configured prefix exits 0, null take-control key accepted; once read, Ctrl+C and the default prefix+x are not exits (SIGTERM then gives 143) | `installed_monitor_exits_with_the_configured_prefix` |
| INP-01 an escape prefix turned off and invalid keys refused before terminal changes | `installed_monitor_refuses_a_prefix_turned_off_and_invalid_keys` |
| INP-01 (takeover, #187) on the take control screen another client's attach leaves, the configured take-control key (Ctrl+B) takes control back; the default Ctrl+T is then an ordinary key | `the_configured_take_control_key_takes_control_back` |
| INP-02, CLP-04 and TRM-05 (#2316), test build only: with every read of host input ending after one byte, a drag, the wheel and a cursor key whose rest waits send the session no Escape, so the text selection and history stay and the key arrives once, whole; an Escape with nothing behind it reaches the session alone | `inp_02_a_read_cut_after_a_sequences_escape_sends_none` |
| INP-02, CLP-04 and TRM-05 (#2316): 2,000 wheel reports in one write, more than a host's terminal holds, scroll history and back with no Escape for the session, and the text selection stays | `inp_02_more_reports_than_a_terminal_holds_send_no_escape` |
| INP-02 (#2367): an Escape that ends 1,022 bytes read together reaches the session with no key after it | `inp_02_an_escape_that_ends_a_full_terminal_needs_no_key_after_it` |
| INP-06, INP-01 (unknown suffix), TRM-04 (typing while too small), SET-01 (`key_dropped`'s default, animations off): a key, a paste and the take-control key where it cannot act flash `Terminal too small`, the take control screen's text and the read-only history tab for one beat, moving nothing and ringing no bell, and a key during it does not lengthen it; the prefix then an unbound key goes silently to a session that takes input, and is otherwise one notice without a flash, over the palette too | `inp_06_a_dropped_key_flashes_the_reason_on_screen_for_one_beat` |
| INP-06: a key before a session connects flashes `No terminal content is available.` alone | `inp_06_a_dropped_key_flashes_that_a_session_has_no_content_yet` |
| CFG-01 and SET-01 unreadable and malformed TOML, wrong type, repeated key, overflow, out-of-range and inconsistent settings and bad `tui` settings: one diagnostic, 125, no terminal change | `installed_monitor_refuses_every_invalid_configuration_before_the_terminal_changes` |
| CFG-01 limits one byte short of the monitor's parser and one 500x200 session's documented current model and recent page (total), of the model and page (client budget) or recent page (history total, then per-session history budget): one diagnostic naming that limit, 125, no terminal change; at those limits the monitor opens and prefix+x exits 0 (#167) | `installed_monitor_refuses_limits_that_cannot_hold_the_largest_session_model` |
| CFG-01 `tui.show_key_hints` false shows no key hint, prefix+x still exits; unknown and unrelated settings ignored | `installed_monitor_without_key_hints_shows_none_and_still_exits` |
| CFG-01 no live reload: after an edit, a repaint keeps the started settings and the edited prefix, once read, does not exit (SIGTERM then gives 143) | `editing_the_configuration_while_the_monitor_runs_changes_nothing` |
| CFG-01 every effective setting in the monitor's general log | `installed_monitor_logs_its_effective_configuration` |
| INP-03 (empty monitor) pastes never exit, never complete a pending prefix and leave none pending | `pastes_never_exit_or_leave_a_pending_prefix` |
| Derived scenario: monitor argument refusal, usage and 2 | `installed_monitor_arguments_are_a_usage_error` |
| Derived scenario: monitor non-TTY stdin or stdout refusal | `installed_monitor_refuses_a_non_terminal_stdin_or_stdout` |
| Spec #73 entry: missing monitor fails with 125 naming the version | `missing_installed_monitor_fails_naming_its_version` |
| Spec #73 startup: no executable home outside a version folder | `a_monitor_outside_a_version_folder_refuses_to_start` |
| EXT-03 (Monitor, empty monitor) SIGINT/SIGTERM/SIGHUP give 130/143/129 | `signals_release_the_host_with_signal_style_status` |
| EXT-03 (Monitor, empty monitor) hung-up host input, read as its end or as EIO, releases the host before its one diagnostic, logged, 125 | `a_hung_up_host_input_releases_the_host_before_its_diagnostic`, `host_input_failing_with_eio_releases_the_host_before_its_diagnostic` |
| EXT-03 (Fault, empty monitor) render failure or failed wait for host input releases the host before its one diagnostic, 125 | `debug_hook_render_failure_restores_the_host_before_its_diagnostic`, `debug_hook_input_wait_failure_restores_the_host_before_its_diagnostic` |
| Spec #73 host terminal; TRM-04 (empty monitor): SIGWINCH repaints exactly at the new size without erasing or showing the cursor | `resizing_the_host_redraws_the_monitor_at_the_new_size` |
| Spec #73 exit: content-free monitor general log | `installed_monitor_logs_content_free_records_to_its_general_log` |
| KEY-10, SET-06 hints off or `first_run_hint_shown` saved show no first-run toast; Ctrl+B opens the key bindings screen regardless; a later version's preference file is honoured and kept | `no_first_run_toast_once_shown_or_without_hints_and_a_later_file_is_kept` |
| SET-04, SET-05 a choice saved per climon2 home: a new file of version 1 and every current value, 0600 under umask 000, by rename, nothing left behind, a file already under the temporary name replaced; restarts and another home | `preferences_are_saved_privately_and_atomically_per_home` |
| SET-05 (derived scenario: a save interrupted before its rename) saving first removes the temporary files of processes no longer running, keeping those of running processes and any other file | `saving_removes_temporary_files_that_ended_processes_left_behind` |
| SET-06 (derived scenario: unreadable or malformed preference file) a notice toast and the log name the problem, never rewritten implicitly | `an_unreadable_or_malformed_preference_file_is_a_notice_toast` |
| SET-07 (Fault) a save that cannot create its temporary file or replace the preference file is a notice toast and logged, saves nothing, leaves nothing; a later save replaces a broken file and keeps it as a backup, and one that cannot be read is not replaced (SET-06, #974, #1259) | `a_failing_save_is_a_notice_toast_and_saves_nothing` |
| KEY-03 (empty monitor) with Ctrl+[ as the prefix Escape cannot close the key bindings screen, prefix+x still exits | `with_escape_as_the_prefix_escape_cannot_close_the_key_bindings_and_prefix_x_still_exits` |
| KEY-10, TST-01, TST-07, TST-08, CHR-04, CHR-05, SET-06 the first-run toast at its spot with its margin and colour, once per home; Toggle bell's notice and saved choice; notices while hidden; a broken preferences file a notice toast | `key_10_the_first_run_toast_shows_once_at_its_spot`, `key_10_no_first_run_toast_with_key_hints_off_and_prefixed_names_the_prefix`, `tst_07_toggle_bell_says_and_saves_the_choice`, `chr_05_while_hidden_notices_are_toasts_and_a_broken_file_is_one` (`tests/toasts.rs`) |
| TST-05, TST-08, LNK-08 a named session's toast with its name in its colour; a lost relay's link toast in a rounded border of its label's colour alone, by default and as the label's setting changes it | `tst_05_a_named_sessions_toast_has_its_name_in_its_colour` (`tests/toasts.rs`), `tst_08_a_link_toasts_border_is_in_its_labels_colour_alone` (`tests/machine_chip.rs`) |
| TST-02 (#2070) on a shrinking host a toast's margin gives way, then its text, then it waits, too small a host included, and shows once there is room; the exit screen shows none | `tst_02_the_margin_shrinks_first_and_then_the_toast_waits`, `tst_02_the_exit_screen_shows_no_toast` (`tests/toast_places.rs`) |
| TST-03 (#2070) from all nine positions a toast keeps clear of a confirmation, the palette's query line, the capture prompt and the annotations editor's focused field, moving away from its edge, from the centre down and then up, or waits until they close | `tst_03_a_toast_never_covers_a_confirmation`, `tst_03_a_toast_never_covers_a_line_that_takes_keys` (`tests/toast_places.rs`) |
| TST-04 (#2070) a shown toast is whole at its new place in the first frame of the small drawer opening or closing, a confirmation coming or going and a resize, never drawn afresh; with no fit or clear row it is erased, then shown again ahead of a later one without a second bell | `tst_04_a_shown_toast_is_placed_again_at_once`, `tst_04_a_toast_with_no_room_is_shown_again_without_a_second_bell` (`tests/toast_places.rs`) |
| TST-11 (Fault, #2114) a session whose daemon is killed with a typed key unanswered has one toast, in red, that names it and says to check; one killed with every key answered has none | `tst_11_a_session_lost_with_a_key_unanswered_is_said_and_one_without_is_not` (`tests/lost_keys.rs`) |
| CTL-06 (supplement, #2251), through `c2 web` and through the terminal monitor: 64 KiB of numbered keys typed in a session whose program reads nothing until its user has gone to another session all reach that program, in order | `keys_typed_in_a_web_view_before_it_goes_to_another_session_all_arrive`, `keys_typed_in_the_monitor_before_it_goes_to_another_session_all_arrive` (`tests/last_keys.rs`) |
| KEY-10 (Fault, #2070) the first-run toast dismissed, or the monitor exited, before its title is drawn is not saved as shown and shows at the next start; during its hold it is saved and never shows again | `key_10_a_first_run_toast_dismissed_before_its_title_is_not_saved`, `key_10_an_exit_before_the_first_run_toasts_title_is_not_saved` (`tests/first_run_faults.rs`) |
| TST-09 (#2082) the start with the first-run toast shares no tip, each later one shares one until each has shown twice, then none; each tip's words at 120 and 80 columns in both key modes, at its spot in the hint colour with no bell; the key as bound, none without one, with key hints off or with `tui.show_tips` false; VS Code's only in its terminal, not in tmux, waiting on a host too narrow | `tst_09_each_start_shares_one_tip_and_none_a_third_time`, `tst_09_each_tip_shows_whole_at_120_and_80_columns`, `tst_09_a_tip_names_the_key_as_bound_and_follows_the_settings`, `tst_09_the_vs_code_tip_shows_only_there_and_only_whole` (`tests/tips.rs`) |
| TST-09 (Fault, #2082) a tip stays 8 seconds with `toast_hold` at 0, or until a click, and no other follows; a session's toast takes its place with its bell, for good | `tst_09_a_tip_holds_eight_seconds_or_until_a_click`, `tst_09_a_sessions_toast_takes_a_tips_place` (`tests/tips.rs`) |
| TST-10 (Monitor, Fault, #2082) a tip is counted once its full text is on the host, not while its border draws, across restarts and beside an unknown tip's count; a missing, broken or badly counted file reads as 0, and an unreadable one shares no tip and is left alone | `tst_10_a_tip_is_counted_once_its_full_text_is_on_the_host`, `tst_10_a_missing_or_broken_file_counts_none_and_an_unreadable_one_shares_no_tip` (`tests/tips.rs`) |
| INP-01, INP-02, TRM-02, COM-04 (typed), EXT-03 (Ctrl+C) typed bytes reach the selected session exactly, identically when split into ten reads; prefix rules, replies and reports applied; cursor and keypad keys follow the application's modes; a lone Escape reaches the session at once and its key's rest follows; keys read with prefix+x arrive before exit | `typed_bytes_reach_the_selected_session_exactly_however_reads_split` |
| INP-01 (live and too-small screens) global actions work; input that cannot reach the session is discarded, never buffered | `global_actions_work_from_live_and_too_small_screens_and_input_is_never_buffered` |
| INP-02 (Escape) a cursor key split after its introducer never closes the large sessions drawer or a dialog; a lone Escape closes it with no other key; Escape then a key in one read closes it and the key reaches the session (many frames: only the title itself is checked afterwards) | `a_lone_escape_closes_a_drawer_or_dialog_and_a_split_sequence_does_not` |
| Spec #73 exit (owner decisions on #109 and #118) a stuck session's unanswered key, read with prefix+x, holds exit no longer than the operation deadline inside the shutdown deadline; EXT-02 and EXT-04 its connection failing during shutdown, no Leave confirmed, exits 125 naming the session | `a_stuck_session_cannot_hold_exit_beyond_the_operation_deadline` |
| EXT-01, EXT-03 (orderly exit), EXT-04 (#118) prefix+x leaves a passive and a controlling client on one path, each kind of evidence logged alone; 0, host restored and root-cleared, nothing printed | `exit_leaves_every_client_and_records_each_kind_of_evidence_alone` |
| EXT-04 Fault (#2143; hooked library `hold-receive:`) the daemon drops a client and the monitor quits before the client has read that: 0, nothing printed, the Leave logged as not required, never as confirmed | `a_client_dropped_before_the_monitor_quits_does_not_fail_the_exit` |
| EXT-02, LIB-06 (#118) an unanswered Leave stalls past the deadline, which runs on a clock the test moves (#1224); `Exiting: waiting for 1 session`; repeated prefix+x and signals restart nothing and reach no shell; restored and cleared, then a 125 fail-stop naming what is unconfirmed | `a_stalled_leave_fail_stops_at_the_deadline_however_often_exit_is_repeated` |
| EXT-02, LIB-06 Fault, EXT-03 Fault (#118; hooked) unconfirmed worker cleanup and destroy, a discovery pass that never ends: 125 fail-stop naming them; a host release that never ends: 125 after `final_host_ms`, never restored | `unconfirmed_worker_cleanup_fail_stops_without_claiming_it`, `debug_hook_stalled_discovery_fail_stops_at_the_deadline`, `debug_hook_unfinished_host_restoration_fails_after_the_final_host_allowance` |
| LIB-06 Fault (#118; hooked library `abort:receive`) a native abort ends the whole disposable monitor, 134 | `a_native_abort_in_a_client_library_ends_the_whole_monitor` |
| COM-03 (queue full), COM-04 (chunks) a refusal is shown with the bytes not sent; only accepted input arrives | `a_full_input_queue_is_shown_and_only_accepted_input_arrives` |
| INP-03, COM-04 (paste) pastes reach the selected session exactly, with application markers only while it has bracketed paste on; a pending prefix as one literal before it, none after; markers split across reads | `pastes_reach_the_selected_session_exactly_with_markers_only_when_it_asks` |
| INP-03 (Fault; owner decision on #111), COM-04 (paste chunks) a paste refused partway shows `Paste truncated`, its rest is discarded, and the application gets the end marker before the next key | `a_paste_refused_partway_is_truncated_and_its_application_gets_the_end_marker` |
| COM-04 (Fault; #1281) with `chunk_bytes` as large as `request_bytes`, a paste of a full chunk is cut to fit with the request's cost: its first chunk arrives and the session stays open to typing | `a_paste_of_a_chunk_as_large_as_the_request_queue_is_cut_to_fit` |
| INP-04 (Fault) revocation, a new restoration and a too-small host in the middle of a paste, and revocation with a prefix pending, discard the rest and the prefix; after the restoration (once ready) and the too-small host (at once) the application gets the end marker (owner decision on #111) | `a_target_change_discards_the_rest_of_a_paste_and_a_pending_prefix` |
| INP-04 (Fault: disconnect) the selected session's daemon killed with a prefix pending discards the prefix; the next key is no exit and reaches no other session | `a_disconnect_discards_a_pending_prefix` |
| REC-01 (Fault: transport loss), REC-02 (Fault), COM-03, COM-05, DSC-05 (#116) a fake daemon's lost connection keeps its history read-only under the tab `Disconnected · Reconnecting... · read-only history` (#1483) while the retry is scheduled and while it runs; the reconnect shows the take control screen and the new client was sent nothing but its Leave | `a_lost_connection_keeps_its_history_read_only_while_its_retry_is_scheduled`, `a_lost_connection_keeps_its_history_read_only_until_the_reconnect_takes_control` |
| REC-02, REC-01, HDL-01, COM-06, DSC-05 (#116) a killed daemon's history read-only under its `Reconnecting...` tab, then the tab `Session no longer exists` (#1483) with retries stopped, the wheel scrolling it; `c2 kill` leaves a final row selectable read-only with no content, never retried; discovery continues | `killed_and_ended_sessions_stay_read_only_and_are_never_retried` |
| REC-01 (Fault: missing library, repaired installation, permanent rejection, backoff with jitter and cap), LIB-02, DSC-05 (Fault) (#116) | `failed_clients_retry_with_backoff_until_repaired_or_rejected_for_good` |
| REC-01 (Fault: contained panic), LIB-05 (#116; hooked only) | `a_contained_panic_is_retried_on_its_own_row` |
| REC-01 (Monitor, Fault: missing metadata, #293, #985, #1095; hooked only): a session that ends while the monitor's client is held before its Open (`hold-open:` hook) leaves the monitor connecting with nothing selected, is listed Unavailable and, selected, says `Session no longer exists`; no screen shows an outcome | `a_session_that_ends_while_the_monitor_connects_shows_as_gone` (`gone_at_connect.rs`) |
| LIM-03 (Monitor, Fault: rejected updates), LIM-01 (Monitor: the model's share of the client budget), REC-01, REC-02 (#119; owner decisions: passive retry, the budget split): at the largest session's mandatory client budget a fake session's model refuses more combining marks than its 16,966,087-byte share holds; the session becomes Unavailable with its accepted lines read-only under the tab `Unavailable · Reconnecting... · read-only history` (#1483) and the model's error in the top row, is retried passively to the take control screen, and another session's client goes on | `a_session_over_its_memory_limit_becomes_unavailable_read_only_and_is_retried` |
| LIM-03 (Monitor, #119): with the least `history_bytes_per_session`, 8,000 lines keep only the newest, under the truncation notice, the live page intact | `history_past_its_byte_budget_is_discarded_oldest_first_with_its_notice` |
| LIM-06 (Monitor: render cadence, #119): 5 fps under 50 lines a second, while the large sessions drawer opens and prefix+x exits | `rendering_keeps_to_its_frame_rate_while_input_the_large_drawer_and_exit_respond` |
| LIM-06 (Monitor: notification work), NOT-02 (#119): 200 attention episodes from eight fake sessions ring at most five toasts while the large sessions drawer and exit respond | `a_notification_storm_stays_within_the_toast_bound_while_input_responds` |
| LIM-06 (Monitor: a host that stops reading, #285): once the backed-up host reads again it receives the rest of the frame it had begun and then the newest, never a frame drawn while it was backed up and long overtaken | `a_backed_up_host_receives_only_the_newest_frame_once_it_drains` |
| LIM-06 (Monitor: a host that stops reading), EXT-01 (#285): past the operation and delivery-stall deadlines keys reach the selected session, another session's attention report is applied, a session started meanwhile gets its client, and prefix+x shuts every client down within the shutdown deadline while the host still reads nothing; once it reads, it hears the report and is released with 0 | `a_host_that_stops_reading_stalls_only_its_own_output` |
| LIM-05 (Monitor, Fault: generation exhaustion), REC-02 (#119; hooked only): from generation 2^64 - 2, a fake session lost twice is never attempted a third time; its restored line stays read-only under the tab `Unavailable · Not reconnecting: connection generations are exhausted · read-only history` (#1483) | `a_session_whose_generations_are_exhausted_keeps_its_cache_and_stops` |
| INP-05 (application, chrome and the large sessions drawer), INP-04 (a modal mid-gesture) mouse events translated below the top row, each gesture kept by its owner or discarded through its release | `mouse_events_reach_the_application_translated_and_keep_their_gesture` |
| INP-05 (owner decision on #111) the host mirrors the application's mouse tracking level (1003, 1000) and returns to the monitor's own (1002) while the application reports nothing, the large sessions drawer covers it or a takeover has it | `the_host_mirrors_the_application_mouse_tracking_level` |
| FOC-01 (application focus) focus follows menus, host focus and switching, once per change | `application_focus_follows_selection_menus_and_host_focus_once_each` |
| FOC-02 (owner decisions on #111) sessions stay usable on a host that never reports focus, and a session without `focus-v1` (the host's fake daemon) shows nothing about it | `without_focus_support_sessions_stay_usable_and_nothing_is_shown` |
| TRM-05 (owner decisions on #112), FOC-01 (history case) the wheel scrolls anchored history a row a notch with `History` in the control slot and the cursor hidden out of view; typing returns live without a focus change; eviction moves the view to the truncation notice above the oldest kept row; on the alternate screen the wheel sends nothing, then cursor keys with alternate scroll in the cursor mode; nothing in native scrollback | `the_wheel_scrolls_anchored_history_and_typing_returns_live` |
| TRM-06 (owner decision on #112) labels that fit exactly are whole, one cell longer truncated with `…`, wide and combining text cell-safe, an empty title keeping the latest, a status change moving nothing | `overflowing_titles_are_truncated_statically_with_an_ellipsis` |
| TRM-01 (#108's note on #112) underline styles, cursor shape, blink and visibility, the 1049 alternate screen and a synchronized update spanning two writes reach the host | `underline_styles_cursor_styles_screens_and_synchronized_updates_reach_the_host` |
| TRM-04 resizes to a narrower host, a too-small one and back under continuous output show only coherent frames, and the session gets every size sent and none while too small | `resizes_under_continuous_output_show_only_coherent_frames` |
| TRM-04 (Fault, #2069) of every frame written to the host, none shows a line of a restoration superseded or cut off by a lost connection, nor half of one still arriving: the last whole one stays until the next completes; scrolled through, the history is then the new restoration's lines alone | `trm_04_a_superseded_or_partial_restoration_is_never_drawn_and_history_is_replaced` (`monitor/under_fault.rs`) |
| DEL-01, DEL-02 (#117; Remove for a gone session, owner decision on #116) default Cancel, no leak, nothing sent on cancel; a confirmed Kill removes only its session after its daemon ended, logs kept; a fallback that takes control (owner decision, 2026-12-22); a gone session only removed and its stale metadata never listed again | `delete_terminates_or_removes_only_the_confirmed_session` |
| INP-01, NOT-03 (Delete-dialog cases, owner decision on #117) Ctrl+G and Ctrl+B inert, Ctrl+F cancels and jumps, prefix+x exits; cancelling Delete never acknowledges | `inside_the_delete_dialog_ctrl_f_cancels_and_jumps_and_prefix_x_exits` |
| DEL-01, DEL-02 (Fault, #117) a held Kill sent once, a repeated Delete opening nothing, other sessions usable; a refused Kill keeps its row with why | `a_held_kill_is_sent_once_and_a_refused_one_keeps_its_row_with_why` |
| DEL-02 (Fault, #117) a lost Kill never resent, the passive client learning the outcome, the row kept until the held Leave is answered, a fallback sent one Acquire, no rediscovery of a still-answering daemon | `a_lost_kill_is_never_sent_again_and_removal_waits_for_the_outcome_and_cleanup` |
| DEL-01, DEL-02 (Fault, #117) a session ending while asked offers Remove for the same session through a reorder; no Kill; removal after its held Leave | `a_session_ending_while_asked_is_only_removed_after_its_cleanup` |
| DRW-05 (Fault, #2069) a real session comes to need attention under the large sessions drawer and a host resize there starts a restoration whose completion a stand-in between the daemon and the monitor holds back; the drawer closed, the session stays `Restoring` and `Needs attention` and no Acknowledge is sent, and once the restoration completes it is acknowledged, after its Ready | `drw_05_closing_the_large_drawer_acknowledges_only_once_a_delayed_restoration_is_ready` (`monitor/under_fault.rs`) |
| DRW-08 (Fault, #2069) from the small and the collapsed drawer, for this machine's sessions and a relay's, with the target selected and another: Escape and a click outside the confirmation are Cancel and send no Kill; a held Kill shows `Terminating` or `T`, a second Delete opens nothing, and once it is refused the row has its status back and may be asked about again; a lost Kill, never resent, stays `Terminating` until the daemon's outcome and its Leave's answer; Delete on a finished session shows `Removing` or `X` until its Leave is answered; the keys go back to the drawer after each answer | `drw_08_a_held_refused_or_lost_kill_shows_in_the_small_drawer`, `drw_08_a_held_refused_or_lost_kill_shows_in_the_collapsed_drawer`, `drw_08_a_remote_sessions_held_refused_or_lost_kill_shows_in_the_small_drawer`, `drw_08_a_remote_sessions_held_refused_or_lost_kill_shows_in_the_collapsed_drawer` (`monitor/under_fault.rs`) |
| DEL-01 (Fault, #117) a dialog whose never-connected row discovery drops closes, retargeting nothing; EXT-02 (Monitor, Fault, #118) that row's client, still waiting for its Open at prefix+x, fail-stops at the deadline with 125 naming it | `a_dialog_whose_row_is_dropped_closes_without_retargeting` |
| LNK-01 (#2068) the links dialog does not open over another modal element; it opens over a session, not viewed meanwhile, and with the small drawer focused, Escape going back to each; the jump closes it first; exit works | `lnk_01_the_dialog_does_not_open_over_another_modal_element`, `lnk_01_escape_the_jump_and_exit_leave_the_dialog` (`tests/links_open.rs`) |
| LNK-04 (Fault, #2068) a PIN that is not 8 digits and a missing address refused before anything is dialled; only exit acts while a pairing runs; relays that suggest `local` or nothing are `relay` and `relay-2`, and Escape keeps the suffix | `lnk_04_a_bad_pin_or_no_address_is_refused_before_anything_is_dialled`, `lnk_04_only_exit_acts_while_a_pairing_runs`, `lnk_04_a_relay_that_suggests_local_or_nothing_is_named_relay` (`tests/link_pairing.rs`) |
| LNK-08 (Fault, #2068) one toast, in its label's colour, for each way a relay ends a link, and no other link toast and no bell; the store notice's toast, not queued twice | `lnk_08_each_loss_raises_one_toast_and_nothing_else_does`, `lnk_08_the_store_notice_is_a_toast_and_is_not_queued_twice` (`tests/link_toasts.rs`) |
| SET-08 (Fault, #2068) the key bindings screen says why a key was not saved: the file unreadable at the start or at the save, or no backup possible (Linux) | `set_08_the_screen_says_why_no_key_is_saved_after_an_unreadable_start`, `set_08_the_screen_says_why_a_key_was_not_saved`, `set_08_the_screen_says_a_backup_could_not_be_kept` (`tests/bindings_unsaved.rs`) |
| ANN-02 (#2068) a name and a note typed with letters outside ASCII are saved as typed | `ann_02_letters_outside_ascii_are_saved_as_typed` (`tests/annotations_editor.rs`) |

Not packaged, with lower-boundary evidence: resize before `Ready` (no hook
holds a packaged client between Control granted and `Ready`; daemon
`a_resize_before_ready_replaces_the_restoration_and_leaves_the_alternate_screen_once`)
and the ambiguous selector (random GUIDs; CLI
`a_selector_must_match_exactly_one_live_session`). Daemon raw-socket (6.2) and
client bridge (6.3) scenarios are mapped in those crates' test doc comments.

### Kept sessions (spec #73, acceptance matrix HDL-01)

Monitor-layer evidence through the packaged CLI on macOS and Linux, in
`tests/kept.rs` unless noted. The Contract-layer cases are mapped in the
daemon README, but for the row below that names that layer. Scripted runs have stdin from `/dev/null` and pipes for
output, so no terminal is involved; a CLI still running at its deadline is
killed and reaped and its test fails. Every run goes through `c2`, the installed launcher. Every
kept session command ends itself after two minutes, so even a test
killed before cleaning up cannot leave a session running forever.

| Scenario | Named packaged test |
|---|---|
| Confirmed scenario: from a script with no terminal, exactly the full lowercase GUID and a newline, status 0 only once the session is listed `detached` with no client, 80x24 start; HDL-01 command completion with zero clients | `installed_detached_exec_from_a_script_prints_only_the_guid_and_starts_at_80x24` |
| Confirmed scenario: a terminal on stdin sets the initial size, with stdout captured as in `id=$(c2 exec --detached …)`; HDL-01 existing `c2 kill` ends a kept session | `installed_detached_exec_from_a_terminal_starts_at_its_size_and_kill_ends_it` |
| HDL-01 failed creation: 127, 126 and 125 with exec's diagnostics, nothing on stdout, nothing left | `installed_detached_creation_failures_keep_exec_statuses_and_diagnostics` |
| HDL-01 failed creation and CFG-01 (exec case): an invalid `monitor` section, a wrong type or an out-of-range limit, refused with 125 before any session side effect: nothing on stdout, only the general log written, nothing left | `installed_detached_exec_rejects_an_invalid_monitor_section_before_any_session_side_effect` |
| HDL-01 creation with an unwritable stdout (owner decision of 2026-11-13): status 0, nothing on stderr, the session keeps running, listed `detached`, until its command completes | `installed_detached_exec_that_cannot_print_the_guid_leaves_the_session_running` |
| HDL-01 zero clients past the initial attach window (ordered, not slept: the next step follows the Kill of a reference session whose command ignores hang-up, which is confirmed only after the five-second hang-up grace), after a killed client and after a deliberate detach, then Kill | `installed_kept_session_survives_zero_clients_a_killed_client_and_a_detach` |
| HDL-01 ordinary leave policy unchanged | `killed_installed_client_uses_daemon_leave_policy_and_leaves_nothing` (`tests/packaged.rs`) |
| HDL-01 (Contract, what the [daemon's own tests](../climon2-daemon/README.md#monitor-acceptance-scenarios) cannot show, #2072): `c2 exec --detached` succeeds only once the session is listed `detached` with no client; a failed creation leaves nothing; `c2 kill` ends a kept session, and an independently running monitor keeps the killed session's row | `installed_detached_exec_from_a_script_prints_only_the_guid_and_starts_at_80x24`, `installed_detached_creation_failures_keep_exec_statuses_and_diagnostics`, `installed_detached_exec_from_a_terminal_starts_at_its_size_and_kill_ends_it`, `killed_and_ended_sessions_stay_read_only_and_are_never_retried` (`tests/monitor.rs`) |
| #423 `--keep`: attaches at once with no ID printed; once that client is killed the session runs on, `detached`, and a later client attaches; then Kill | `installed_keep_exec_attaches_at_once_and_the_session_outlives_its_lost_client` |
| #423 `--keep` needs a terminal (125, nothing created) unless `--detached` is given too, in either order, which is `--detached` alone | `installed_keep_exec_needs_a_terminal_unless_detached_too` |
| #423 nested `--keep` warns and waits as ordinary exec does; Ctrl+C leaves no session | `installed_nested_keep_exec_asks_before_it_starts` |
| #423 failed attach: the client cannot run, so `--keep` exits 125 with the error, `session <id> is still running; attach with: c2 attach <id>` on one line; the session runs on, `detached`, and attaches once the client can run | `installed_keep_exec_whose_attach_fails_reports_the_session_still_running` |

The HDL-01 cases that need a monitor discovering sessions wait for it: kept-session
rows appearing in the sessions drawer ([#106](https://github.com/jackgeek/climon2/issues/106))
and `c2 kill` leaving an independently running monitor's row in place
([#116](https://github.com/jackgeek/climon2/issues/116)).

### Pair layer: the Linux form of scenarios Windows also runs (#1626)

These scenarios had a whole-product run only in `climon2-cli`'s Windows
tests. Each test here is that test's platform-neutral half, on Linux and
macOS. The monitor-link scenarios are
`docs/for-humans/behaviour/monitor-link/acceptance.md`'s.

| Scenario | Named test |
|---|---|
| STO-01 Pair: each side keeps its pairing in its own files, with exactly the specified fields | `tests/security.rs`: `sto_01_each_side_keeps_its_pairing_in_its_own_files` |
| SEC-01 Pair: two links of one pairing share no key or ciphertext | `tests/security.rs`: `sec_01_two_links_of_one_pairing_share_no_key_or_ciphertext` |
| SEC-02 Pair: an altered transport unit ends the link and the hub monitor redials | `tests/security.rs`: `sec_02_an_altered_unit_ends_the_link_and_the_hub_monitor_redials` |
| SEC-06 Pair: only the pinned key links, wherever the relay is; an impostor at the remembered address changes nothing | `tests/security.rs`: `sec_06_only_the_pinned_key_links_wherever_the_relay_is` |
| ADV-02 Pair: each advertised session carries what it ran and nothing private, read by a stand-in hub monitor on a clock that stands still | `tests/advertisement.rs`: `adv_02_each_advertised_session_carries_what_it_ran_and_nothing_private` |
| LOSS-02 and AUTH-04 Pair: the upgrade restart leaves each session to its succession, and the hub monitor links again without a PIN | `tests/upgrade.rs`: `loss_02_the_upgrade_restart_leaves_each_session_to_its_succession` |
| LOSS-02 Pair and Fault (ADR 0019, #1312): a relay yields the session it controls for the hub monitor, once, before it leaves it at a lost link, and the session has no controller through the gap | `tests/loss.rs`: `loss_02_a_relay_yields_the_session_it_controls_before_it_leaves_it` |
| LOSS-02 Pair, the upgrade restart (ADR 0019, #1312): a session the hub monitor shows and controls at the restart is yielded and goes back to its local attachment, which keeps it until the hub monitor links again and takes it once more | `tests/upgrade.rs`: `loss_02_the_upgrade_restart_hands_the_session_shown_back_to_its_attachment`; Windows: `climon2-cli`'s `tests/upgrade_windows.rs`, the same name |
| STR-11 Pair (ADR 0019, #1312): the hub monitor yields a remote session it stops showing, keys reach only the session shown, and choosing it again takes control | `tests/yielding_link.rs`: `a_remote_session_the_hub_monitor_stops_showing_is_yielded` |
| STR-12 Pair (#1913, #1312): a remote session that ends while yielded shows its outcome and its last screen | `tests/yielding_link.rs`: `a_remote_session_that_ends_while_yielded_shows_its_last_screen` |
| STR-11 and LOSS-02 Relay (ADR 0019, #1312), a packaged relay, a real session daemon and stand-in hub monitors: without the link capability the relay sends no Yield; with it a Retake by the period held is granted, also after a link lost while controlling and while a local monitor holds a passive connection that a Leave alone would promote, and one by a period no longer the latest is declined | `tests/relay_limits.rs`: `a_retake_across_a_link_is_granted_only_while_no_period_started_since` |
| LIM-14 Pair (#2203): a session whose screen takes far more than 16,384 bytes to restore is shown whole by a hub monitor at the least record ceiling and event queue, and by one at the least event queue alone | `tests/streams.rs`: `lim_14_a_screen_longer_than_the_least_ceilings_is_shown_whole` |
| LIM-15 Pair and Fault (#2127, ADR 0019): the hub monitor controls a session whose stream falls behind while both it and a local monitor watching another session are stopped; the relay yields the session before it leaves it, so the local monitor's passive connection is not promoted and the session has no attachment and no controller, which a relay that only logged a Yield would not leave it in; resumed, the hub monitor reopens the stream and takes control again | `tests/behind_yields.rs`: `lim_15_a_controlled_stream_that_falls_behind_is_yielded_before_it_is_left` |
| LIM-15 Relay and Fault (#2127), a packaged relay, a real session daemon and stand-in hub monitors: without the link capability a stream that falls behind is only left; with it the session is yielded first, so a Retake by the period held is granted on the next stream though a local monitor held a passive connection, and declined once a local monitor took control meanwhile, which keeps it | `tests/behind_yields.rs`: `lim_15_a_retake_after_a_stream_fell_behind_is_granted_only_if_nobody_took_control` |
| LIM-15 Pair and Fault (#2139), a packaged relay, a real session daemon and the monitor library as the hub monitor in the test's process, its one holder a holder that retakes: the session it controls is yielded as its stream falls behind, and it controls it again once the stream is open again, with nobody asking; after a second fall, with a local monitor taking control meanwhile, its Retake is declined, the local monitor keeps control and the holder shows the take control screen | `tests/behind_yields.rs`: `lim_15_a_holder_that_retakes_has_its_session_back_unless_somebody_took_control` |
| PAIR-07 Pair: a hub monitor stopped by Ctrl+C before its first link never says paired and remembers nothing; the relay consumed the invitation and keeps it | `tests/pair.rs`: `pair_07_a_hub_monitor_stopped_before_its_first_link_is_kept_by_the_relay` |

### Deliberately reused preceding boundary evidence

This crate closes cross-component gaps rather than duplicating every existing
boundary test. The complete core/platform/daemon/client/CLI/installer mappings
remain in those crates' READMEs and test doc comments. In particular:

- Unsafe runtime directory refusal:
  `issue18_private_directory_refuses_symlink_file_and_permissive_mode_without_repair`
  in platform `tests/private_unix.rs`.
- Empty readiness pipe and absolute deadlines:
  `issue19_empty_readiness_kills_daemon_and_cleans_metadata_before_socket` and
  `issue19_readiness_uses_a_five_second_absolute_deadline` in platform
  `tests/daemon_unix.rs`. There is no public packaged empty-readiness hook.
- Actual stalled-producer/lossless 8 MiB backpressure:
  `saturation_backpressures_the_pty_without_blocking_probes_or_losing_bytes` in
  daemon `tests/revision1/terminal.rs`, and
  `bounded_output_backpressure_drains_every_byte_before_exit` /
  `input_backpressure_is_bounded_and_lossless` in client `tests/bridge.rs`.
  The public packaged PTY driver always drains, so this crate does not claim
  an additional end-to-end slow-reader proof.
- Exact signal/EOF/termios restoration and negative reset-sequence assertions
  remain the client's real-PTY boundary tests; the packaged TUI case additionally
  checks the fixture's final screen was not reset.

**Allowed ownership review rule (#27.4/#27.7c):** preserve the daemon's single
`Session::read_pty` → `Pty::read_output` call graph; no cloned PTY readers,
master transfer, descriptor passing, or second output pump. A textual search
would not prove ownership, so no vacuous architecture test is claimed.

## Validation and remaining release evidence

Local development runs use bash 5 (`CLIMON2_TEST_BASH`, Homebrew or
`/usr/local`, or Linux `/bin/bash`). The full architecture matrix, exact final native archive
execution and actual prior-release branch require their CI/release inputs. A successful debug
run is not evidence that those release gates passed. Packaged slow-reader,
unsafe-runtime and empty-readiness scenarios are not newly claimed here; their
preceding public-boundary evidence above remains required.
